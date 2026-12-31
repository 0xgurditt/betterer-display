//! The menu bar panel.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    Animation, AnimationExt, App, Context, DispatchPhase, ElementId, Entity, FocusHandle, Hsla, InteractiveElement,
    IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Render,
    ScrollEvent, SharedString, StatefulInteractiveElement, Styled, Subscription, Window, canvas, div,
    linear_color_stop, linear_gradient, prelude::FluentBuilder, px, radians, relative, rgb, size,
};
use gpui_component::{
    ActiveTheme, Icon, Sizable, StyledExt,
    button::{Button, ButtonVariants},
    native_menu::NativeMenu,
    switch::Switch,
};
use gpui_kit_assets::IconName;

use crate::app::{self, Command, RunCommand, Shell};
use crate::controller::{BrightnessSource, Controller, DisplayState, Kind};
use crate::ddc;
use crate::ffi;
use crate::updates::{self, Action as UpdateAction, Status as UpdateStatus};

pub const PANEL_WIDTH: f32 = 360.0;
const CORNER_RADIUS: f64 = 18.0;
const SLIDER_HEIGHT: f32 = 26.0;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Control {
    Brightness,
    Contrast,
    Volume,
}

type SliderKey = (u32, Control);

#[derive(Default)]
struct SliderDrag(Cell<Option<SliderKey>>);

impl SliderDrag {
    fn begin(
        &self,
        key: SliderKey,
        track: gpui::Bounds<gpui::Pixels>,
        position: gpui::Point<gpui::Pixels>,
    ) -> Option<f32> {
        if !track.contains(&position) || track.size.width <= px(0.0) {
            return None;
        }
        self.0.set(Some(key));
        self.value(key, track, position.x)
    }

    fn value(&self, key: SliderKey, track: gpui::Bounds<gpui::Pixels>, x: gpui::Pixels) -> Option<f32> {
        (self.0.get() == Some(key) && track.size.width > px(0.0))
            .then(|| ((x - track.origin.x).as_f32() / track.size.width.as_f32()).clamp(0.0, 1.0))
    }

    fn release(&self, key: SliderKey) {
        if self.0.get() == Some(key) {
            self.0.set(None);
        }
    }
}

pub struct Panel {
    controller: Entity<Controller>,
    max_height: f32,
    focus: FocusHandle,
    /// Slider currently being dragged.
    dragging: Rc<SliderDrag>,
    /// Displays whose card shows the full list of options.
    expanded: HashSet<u32>,
    /// Installed color profiles, loaded the first time a card is expanded.
    profiles: RefCell<Option<Rc<Vec<ffi::ColorProfile>>>>,
    _subscriptions: Vec<Subscription>,
}

fn eid(prefix: &str, id: u32) -> ElementId {
    ElementId::Name(SharedString::from(format!("{prefix}-{id}")))
}

/// Translucent colors that sit well on Liquid Glass in light and dark mode.
#[derive(Clone, Copy)]
struct Palette {
    fg: Hsla,
    muted: Hsla,
    card: Hsla,
    card_border: Hsla,
    hover: Hsla,
    track: Hsla,
    fill: Hsla,
    on_fill: Hsla,
}

impl Palette {
    fn new(cx: &App) -> Self {
        let theme = cx.theme();
        let fg = theme.foreground;
        Self {
            fg,
            muted: theme.muted_foreground,
            card: fg.opacity(0.055),
            card_border: fg.opacity(0.08),
            hover: fg.opacity(0.08),
            track: fg.opacity(0.12),
            fill: fg.opacity(0.92),
            on_fill: theme.background,
        }
    }
}

/// Gradient badge colors per display kind.
fn badge_colors(kind: Kind) -> (u32, u32) {
    match kind {
        Kind::Builtin => (0x3B82F6, 0x22D3EE),
        Kind::External => (0x8B5CF6, 0xEC4899),
        Kind::Virtual => (0x14B8A6, 0x84CC16),
    }
}

fn badge(icon: IconName, colors: (u32, u32), size_px: f32) -> impl IntoElement {
    div()
        .size(px(size_px))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(size_px * 0.3))
        .bg(linear_gradient(135.0, linear_color_stop(rgb(colors.0), 0.0), linear_color_stop(rgb(colors.1), 1.0)))
        .child(Icon::new(icon).small().text_color(gpui::white()))
}

/// Collects native menu items together with the closures they run.
struct MenuBuilder {
    commands: Vec<Command>,
}

impl MenuBuilder {
    fn new() -> Self {
        Self { commands: Vec::new() }
    }

    fn action(&mut self, f: impl Fn(&mut App) + 'static) -> Box<RunCommand> {
        self.commands.push(Box::new(f));
        Box::new(RunCommand { index: self.commands.len() - 1 })
    }

    fn item(&mut self, menu: NativeMenu, label: impl Into<SharedString>, f: impl Fn(&mut App) + 'static) -> NativeMenu {
        let action = self.action(f);
        menu.menu(label, action)
    }

    fn check(
        &mut self,
        menu: NativeMenu,
        label: impl Into<SharedString>,
        checked: bool,
        f: impl Fn(&mut App) + 'static,
    ) -> NativeMenu {
        let action = self.action(f);
        menu.menu_with_check(label, checked, action)
    }

    fn disabled(&mut self, menu: NativeMenu, label: impl Into<SharedString>) -> NativeMenu {
        let action = self.action(|_| {});
        menu.menu_with_disabled(label, true, action)
    }

    fn item_enabled(
        &mut self,
        menu: NativeMenu,
        label: impl Into<SharedString>,
        enabled: bool,
        f: impl Fn(&mut App) + 'static,
    ) -> NativeMenu {
        let action = self.action(f);
        menu.menu_with_disabled(label, !enabled, action)
    }

    fn show(self, menu: NativeMenu, window: &mut Window, cx: &mut App) {
        cx.global_mut::<Shell>().commands = self.commands;
        let position = window.mouse_position();
        menu.show(position, window, cx);
    }
}

fn with_controller(
    controller: &Entity<Controller>,
    f: impl Fn(&mut Controller, &mut Context<Controller>) + 'static,
) -> impl Fn(&mut App) + 'static {
    let controller = controller.clone();
    move |cx: &mut App| controller.update(cx, |c, cx| f(c, cx))
}

impl Panel {
    pub fn new(controller: Entity<Controller>, max_height: f32, window: &mut Window, cx: &mut Context<Self>) -> Self {
        ffi::apply_glass(window, CORNER_RADIUS);
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let subscriptions = vec![
            cx.observe(&controller, |_, _, cx| cx.notify()),
            cx.observe_window_activation(window, |_, window, cx| {
                if !window.is_window_active() {
                    app::close_panel(cx);
                }
            }),
        ];
        Self {
            controller,
            max_height,
            focus,
            dragging: Rc::default(),
            expanded: HashSet::new(),
            profiles: RefCell::new(None),
            _subscriptions: subscriptions,
        }
    }

    fn control_value(d: &DisplayState, control: Control) -> Option<f32> {
        match control {
            Control::Brightness => (d.source != BrightnessSource::None).then_some(d.brightness),
            Control::Contrast => d.contrast,
            Control::Volume => d.volume,
        }
    }

    // ----- Menus ------------------------------------------------------------

    fn color_profiles(&self) -> Rc<Vec<ffi::ColorProfile>> {
        self.profiles.borrow_mut().get_or_insert_with(|| Rc::new(ffi::color_profiles())).clone()
    }

    fn profile_name(&self, path: &str) -> String {
        self.color_profiles()
            .iter()
            .find(|p| p.path == path)
            .map(|p| p.name.clone())
            .or_else(|| ffi::profile_name(path))
            .unwrap_or_else(|| {
                std::path::Path::new(path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
            })
    }

    fn profile_menu(&self, d: &DisplayState, window: &mut Window, cx: &mut App) {
        let id = d.id;
        let mut b = MenuBuilder::new();
        let mut menu = NativeMenu::new();
        let profiles = self.color_profiles();
        // The display's own (factory) profile is often not in the installed list.
        if let Some(current) = d.color_profile.clone().filter(|c| !profiles.iter().any(|p| p.path == *c)) {
            menu = b.check(menu, self.profile_name(&current), true, |_| {});
            menu = menu.separator();
        }
        for profile in profiles.iter() {
            let path = profile.path.clone();
            menu = b.check(
                menu,
                profile.name.clone(),
                d.color_profile.as_deref() == Some(path.as_str()),
                with_controller(&self.controller, move |c, cx| c.set_color_profile(id, &path, cx)),
            );
        }
        b.show(menu, window, cx);
    }

    fn rotation_menu(&self, d: &DisplayState, window: &mut Window, cx: &mut App) {
        let id = d.id;
        let mut b = MenuBuilder::new();
        let mut menu = NativeMenu::new();
        for (degrees, label) in [(0, "Standard"), (90, "90°"), (180, "180°"), (270, "270°")] {
            menu = b.check(
                menu,
                label,
                d.rotation == Some(degrees),
                with_controller(&self.controller, move |c, cx| c.set_rotation(id, degrees, cx)),
            );
        }
        b.show(menu, window, cx);
    }

    fn mirror_menu(&self, d: &DisplayState, all: &[DisplayState], window: &mut Window, cx: &mut App) {
        let controller = &self.controller;
        let id = d.id;
        let mut b = MenuBuilder::new();
        let mut menu = NativeMenu::new();
        for other in all.iter().filter(|o| o.id != id) {
            let master = other.id;
            menu = b.check(
                menu,
                format!("Mirror {}", other.name),
                d.facts.mirror_of == Some(master) && d.hidpi_helper.is_none(),
                with_controller(controller, move |c, cx| c.set_mirror(id, Some(master), cx)),
            );
        }
        menu = menu.separator();
        menu = b.item_enabled(
            menu,
            "Stop Mirroring",
            d.facts.mirror_of.is_some() && d.hidpi_helper.is_none(),
            with_controller(controller, move |c, cx| c.set_mirror(id, None, cx)),
        );
        b.show(menu, window, cx);
    }

    fn info_menu(&self, d: &DisplayState, window: &mut Window, cx: &mut App) {
        let mut b = MenuBuilder::new();
        let mut info = NativeMenu::new();
        info = b.disabled(info, format!("Display ID {}", d.id));
        if let Some(e) = &d.edid {
            if let Some(name) = &e.name {
                info = b.disabled(info, format!("Model: {name}"));
            }
            info = b.disabled(info, format!("Manufacturer: {} (0x{:04X})", e.manufacturer, e.product_code));
            if let Some(serial) = &e.serial_text {
                info = b.disabled(info, format!("Serial: {serial}"));
            }
            info = b.disabled(info, format!("Made: week {}, {}", e.week, e.year));
            info = b.disabled(info, format!("Size: {} × {} cm", e.size_cm.0, e.size_cm.1));
            info = b.disabled(info, format!("EDID {}", e.version));
        }
        if let Some(m) = &d.current {
            info = b.disabled(info, format!("Framebuffer: {} × {} px", m.pixel_width, m.pixel_height));
        }
        let source = match d.source {
            BrightnessSource::Native => "Brightness: built-in control",
            BrightnessSource::Ddc => "Brightness: DDC/CI",
            BrightnessSource::Software => "Brightness: software dimming",
            BrightnessSource::None => "Brightness: not adjustable",
        };
        info = b.disabled(info, source);
        b.show(info, window, cx);
    }

    fn resolution_menu(&self, d: &DisplayState, window: &mut Window, cx: &mut App) {
        let id = d.id;
        let mut b = MenuBuilder::new();
        let mut menu = NativeMenu::new();
        let current_hz = d.current.as_ref().map(|m| m.refresh_hz()).unwrap_or(60);
        let has_hidpi = d.modes.iter().any(|m| m.hidpi());
        let mut seen: Vec<(u32, u32, bool)> = Vec::new();
        for hidpi in [true, false] {
            if !d.modes.iter().any(|m| m.hidpi() == hidpi) {
                continue;
            }
            if has_hidpi {
                if !hidpi {
                    menu = menu.separator();
                }
                menu = b.disabled(menu, if hidpi { "HiDPI (sharp)" } else { "Standard" });
            }
            for m in d.modes.iter().filter(|m| m.hidpi() == hidpi) {
                let key = (m.width, m.height, m.hidpi());
                if seen.contains(&key) {
                    continue;
                }
                seen.push(key);
                let mode = d
                    .modes
                    .iter()
                    .filter(|o| o.same_resolution(m))
                    .min_by_key(|o| (o.refresh_hz() as i64 - current_hz as i64).abs())
                    .cloned()
                    .unwrap_or_else(|| m.clone());
                let checked = d.current.as_ref().is_some_and(|c| c.same_resolution(m));
                let mut label = m.resolution_label();
                if m.native && !m.hidpi() {
                    label.push_str("  — native");
                }
                menu = b.check(
                    menu,
                    label,
                    checked,
                    with_controller(&self.controller, move |c, cx| c.set_mode(id, &mode, cx)),
                );
            }
        }
        b.show(menu, window, cx);
    }

    fn refresh_menu(&self, d: &DisplayState, window: &mut Window, cx: &mut App) {
        let Some(current) = d.current.clone() else { return };
        let id = d.id;
        let mut b = MenuBuilder::new();
        let mut menu = NativeMenu::new();
        let mut rates: Vec<_> = d.modes.iter().filter(|m| m.same_resolution(&current)).cloned().collect();
        rates.sort_by_key(|m| std::cmp::Reverse(m.refresh_hz()));
        for m in rates {
            let checked = m.refresh_hz() == current.refresh_hz();
            let label = format!("{} Hz", m.refresh_hz());
            menu =
                b.check(menu, label, checked, with_controller(&self.controller, move |c, cx| c.set_mode(id, &m, cx)));
        }
        b.show(menu, window, cx);
    }

    fn input_menu(&self, d: &DisplayState, window: &mut Window, cx: &mut App) {
        let id = d.id;
        let current = d.input.map(|v| v & 0xFF);
        let mut b = MenuBuilder::new();
        let mut menu = NativeMenu::new();
        menu = b.disabled(menu, "Switching away disconnects this Mac");
        menu = menu.separator();
        for (value, name) in ddc::INPUT_SOURCES {
            let value = *value;
            menu = b.check(
                menu,
                *name,
                current == Some(value),
                with_controller(&self.controller, move |c, cx| c.set_input(id, value, cx)),
            );
        }
        b.show(menu, window, cx);
    }

    fn add_virtual_menu(&self, window: &mut Window, cx: &mut App) {
        let mut b = MenuBuilder::new();
        let mut menu = NativeMenu::new();
        let sizes: [(u32, u32, &str); 8] = [
            (1920, 1080, "16:9"),
            (2560, 1440, "16:9"),
            (3840, 2160, "16:9"),
            (1440, 900, "16:10"),
            (1680, 1050, "16:10"),
            (2560, 1600, "16:10"),
            (3440, 1440, "21:9"),
            (1080, 1920, "portrait"),
        ];
        menu = b.disabled(menu, "HiDPI");
        for (w, h, ratio) in sizes {
            menu = b.item(
                menu,
                format!("{w} × {h}   {ratio}"),
                with_controller(&self.controller, move |c, cx| c.add_virtual(w, h, true, cx)),
            );
        }
        menu = menu.separator();
        menu = b.disabled(menu, "Standard");
        for (w, h, ratio) in sizes.iter().take(3) {
            let (w, h) = (*w, *h);
            menu = b.item(
                menu,
                format!("{w} × {h}   {ratio}"),
                with_controller(&self.controller, move |c, cx| c.add_virtual(w, h, false, cx)),
            );
        }
        b.show(menu, window, cx);
    }

    // ----- Controls -------------------------------------------------------------

    /// A Control Center style capsule slider.
    fn capsule_slider(
        &self,
        d: &DisplayState,
        control: Control,
        icon: IconName,
        value: f32,
        p: Palette,
    ) -> impl IntoElement {
        let id = d.id;
        let key = (id, control);
        let controller = self.controller.clone();
        let apply = Rc::new(move |v: f32, cx: &mut App| {
            let v = v.clamp(0.0, 1.0);
            controller.update(cx, |c, cx| match control {
                Control::Brightness => c.set_brightness(id, v, false, cx),
                Control::Contrast => c.set_contrast(id, v, cx),
                Control::Volume => c.set_volume(id, v, false, cx),
            });
        });
        let dragging = self.dragging.clone();
        let icon_color = if value > 0.1 { p.on_fill } else { p.fg.opacity(0.75) };

        div()
            .h_flex()
            .gap_2()
            .items_center()
            .child(
                div()
                    .relative()
                    .flex_1()
                    .h(px(SLIDER_HEIGHT))
                    .rounded_full()
                    .bg(p.track)
                    .overflow_hidden()
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .left_0()
                            .min_w(px(SLIDER_HEIGHT))
                            .w(relative(value.clamp(0.0, 1.0)))
                            .rounded_full()
                            .bg(p.fill),
                    )
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .left(px(7.0))
                            .flex()
                            .items_center()
                            .child(Icon::new(icon).xsmall().text_color(icon_color)),
                    )
                    .child(
                        canvas(
                            |_, _, _| {},
                            move |bounds, _, window, _| {
                                #[cfg(feature = "verify-ui")]
                                if id == 0 {
                                    crate::verify::record(&format!("{control:?}"), bounds);
                                }
                                {
                                    let dragging = dragging.clone();
                                    let apply = apply.clone();
                                    window.on_mouse_event(move |e: &MouseDownEvent, phase, _, cx| {
                                        if phase == DispatchPhase::Bubble
                                            && e.button == MouseButton::Left
                                            && let Some(v) = dragging.begin(key, bounds, e.position)
                                        {
                                            apply(v, cx);
                                        }
                                    });
                                }
                                {
                                    let dragging = dragging.clone();
                                    let apply = apply.clone();
                                    window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                                        if phase == DispatchPhase::Bubble
                                            && e.pressed_button == Some(MouseButton::Left)
                                            && let Some(v) = dragging.value(key, bounds, e.position.x)
                                        {
                                            apply(v, cx);
                                        }
                                    });
                                }
                                {
                                    let dragging = dragging.clone();
                                    window.on_mouse_event(move |_: &MouseUpEvent, phase, _, _| {
                                        if phase == DispatchPhase::Bubble {
                                            dragging.release(key);
                                        }
                                    });
                                }
                                {
                                    let apply = apply.clone();
                                    window.on_mouse_event(move |e: &ScrollEvent, phase, _, cx| {
                                        if phase == DispatchPhase::Bubble && bounds.contains(&e.position) {
                                            let delta = e.delta.pixel_delta(px(16.0));
                                            let step = (delta.x.as_f32() + delta.y.as_f32()) / 400.0;
                                            if step != 0.0 {
                                                apply(value + step, cx);
                                            }
                                        }
                                    });
                                }
                            },
                        )
                        .absolute()
                        .size_full(),
                    ),
            )
            .child(
                div()
                    .w(px(30.0))
                    .text_xs()
                    .text_right()
                    .text_color(p.muted)
                    .child(format!("{}", (value * 100.0).round() as i32)),
            )
    }

    /// A settings-style row: label on the left, value and chevrons on the right.
    fn option_row(
        id: ElementId,
        label: &'static str,
        value: impl Into<SharedString>,
        p: Palette,
    ) -> gpui::Stateful<gpui::Div> {
        div()
            .id(id)
            .h_flex()
            .items_center()
            .gap_1()
            .h(px(28.0))
            .px_2()
            .rounded_md()
            .cursor_pointer()
            .hover(move |s| s.bg(p.hover))
            .child(div().flex_none().text_xs().text_color(p.muted).child(label))
            .child(div().flex_1().min_w(px(12.0)))
            .child(div().min_w_0().text_xs().font_medium().text_color(p.fg).truncate().child(value.into()))
            .child(Icon::new(IconName::ChevronsUpDown).xsmall().text_color(p.muted))
    }

    /// A settings-style row with a switch on the right.
    fn switch_row(
        id: ElementId,
        label: &'static str,
        on: bool,
        p: Palette,
        f: impl Fn(bool, &mut App) + 'static,
    ) -> impl IntoElement {
        let switch_id = ElementId::Name(SharedString::from(format!("{id}-switch")));
        div()
            .id(id)
            .h_flex()
            .items_center()
            .gap_1()
            .h(px(28.0))
            .px_2()
            .rounded_md()
            .child(div().text_xs().text_color(p.muted).child(label))
            .child(div().flex_1())
            .child(Switch::new(switch_id).small().checked(on).on_click(move |on, _, cx| f(*on, cx)))
    }

    /// A compact action button shown in the expanded part of a display card.
    fn action_chip(id: ElementId, icon: IconName, label: &'static str, p: Palette) -> gpui::Stateful<gpui::Div> {
        div()
            .id(id)
            .h_flex()
            .items_center()
            .gap_1p5()
            .h(px(26.0))
            .px_2p5()
            .rounded_full()
            .bg(p.track)
            .cursor_pointer()
            .hover(move |s| s.bg(p.hover))
            .child(Icon::new(icon).xsmall().text_color(p.fg.opacity(0.8)))
            .child(div().text_xs().font_medium().child(label))
    }

    /// The arrow at the bottom of a display card that reveals more options.
    fn expand_toggle(&self, id: u32, expanded: bool, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let (from, to) = if expanded { (0.0, std::f32::consts::PI) } else { (std::f32::consts::PI, 0.0) };
        let chevron = Icon::new(IconName::ChevronDown).xsmall().text_color(p.fg.opacity(0.75)).with_animation(
            eid(if expanded { "chevron-open" } else { "chevron-closed" }, id),
            Animation::new(Duration::from_millis(220)).with_easing(gpui::ease_out_quint()),
            move |icon, delta| icon.rotate(radians(from + (to - from) * delta)),
        );
        let toggle = div();
        #[cfg(feature = "verify-ui")]
        let toggle = toggle.on_children_prepainted(|children, _, _| {
            if let Some(bounds) = children.first() {
                crate::verify::record("Expand", *bounds);
            }
        });
        toggle
            .id(eid("expand", id))
            .h_flex()
            .justify_center()
            .mt_neg_1()
            .mb_neg_1()
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.expanded.remove(&id) {
                    this.expanded.insert(id);
                }
                cx.notify();
            }))
            .child(
                div()
                    .id(eid("expand-pill", id))
                    .h_flex()
                    .items_center()
                    .justify_center()
                    .w(px(44.0))
                    .h(px(18.0))
                    .rounded_full()
                    .bg(p.track)
                    .hover(move |s| s.bg(p.hover))
                    .child(chevron),
            )
    }

    /// Everything that used to live in the ⋯ menu, shown inline.
    fn more_options(
        &self,
        d: &DisplayState,
        all: Rc<Vec<DisplayState>>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let id = d.id;
        let controller = self.controller.clone();
        let mut more = div().v_flex().gap_2().pt_1().border_t_1().border_color(p.card_border);

        if let Some(v) = d.contrast {
            more = more.child(self.capsule_slider(d, Control::Contrast, IconName::Contrast, v, p));
        }

        let mut rows = div().v_flex().mx_neg_2();
        if d.kind != Kind::Virtual {
            let value =
                d.color_profile.as_deref().map(|path| self.profile_name(path)).unwrap_or_else(|| "Default".into());
            let profile_display = d.clone();
            rows = rows.child(
                Self::option_row(eid("profile", id), "Color profile", value, p)
                    .on_click(cx.listener(move |this, _, window, cx| this.profile_menu(&profile_display, window, cx))),
            );
        }
        if let Some(rotation) = d.rotation {
            let label = if rotation == 0 { "Standard".to_string() } else { format!("{rotation}°") };
            let rotation_display = d.clone();
            rows =
                rows.child(Self::option_row(eid("rotation", id), "Rotation", label, p).on_click(
                    cx.listener(move |this, _, window, cx| this.rotation_menu(&rotation_display, window, cx)),
                ));
        }
        if (d.kind != Kind::Virtual || d.virtual_config.is_some()) && all.len() > 1 {
            let label = d
                .facts
                .mirror_of
                .filter(|_| d.hidpi_helper.is_none())
                .and_then(|master| all.iter().find(|o| o.id == master).map(|o| o.name.clone()))
                .unwrap_or_else(|| "Off".into());
            let mirror_display = d.clone();
            let mirror_all = all.clone();
            rows = rows.child(Self::option_row(eid("mirror", id), "Mirroring", label, p).on_click(
                cx.listener(move |this, _, window, cx| this.mirror_menu(&mirror_display, &mirror_all, window, cx)),
            ));
        }
        if let Some(hdr) = d.hdr {
            let c = controller.clone();
            rows = rows.child(Self::switch_row(eid("hdr", id), "High Dynamic Range", hdr, p, move |on, cx| {
                c.update(cx, |c, cx| c.set_hdr(id, on, cx))
            }));
        }
        if d.kind == Kind::External {
            let enabled = self.controller.read(cx).hidpi_enabled(id);
            let c = controller.clone();
            rows = rows.child(Self::switch_row(eid("hidpi", id), "HiDPI scaling", enabled, p, move |on, cx| {
                c.update(cx, |c, cx| c.set_hidpi(id, on, cx))
            }));
        }
        let info_display = d.clone();
        rows = rows.child(
            Self::option_row(eid("info", id), "Display info", "", p)
                .on_click(cx.listener(move |this, _, window, cx| this.info_menu(&info_display, window, cx))),
        );
        more = more.child(rows);

        let mut actions = div().h_flex().flex_wrap().gap_1p5();
        if !d.facts.main {
            let c = controller.clone();
            actions = actions.child(
                Self::action_chip(eid("main", id), IconName::Star, "Make main", p)
                    .on_click(move |_, _, cx| c.update(cx, |c, cx| c.set_main(id, cx))),
            );
        }
        {
            let c = controller.clone();
            actions = actions.child(
                Self::action_chip(eid("pip", id), IconName::PictureInPicture2, "Picture in Picture", p)
                    .on_click(move |_, _, cx| c.update(cx, |c, _| c.open_pip(id))),
            );
        }
        if d.has_ddc() {
            let c = controller.clone();
            actions = actions.child(
                Self::action_chip(eid("sleep", id), IconName::Moon, "Sleep", p)
                    .on_click(move |_, _, cx| c.update(cx, |c, _| c.sleep_monitor(id))),
            );
        }
        if let Some(config) = d.virtual_config {
            let c = controller.clone();
            actions = actions.child(
                Self::action_chip(eid("remove", id), IconName::Trash, "Remove", p)
                    .on_click(move |_, _, cx| c.update(cx, |c, cx| c.remove_virtual(config, cx))),
            );
        } else if self.controller.read(cx).can_disconnect(id) {
            let c = controller.clone();
            actions = actions.child(
                Self::action_chip(eid("disconnect", id), IconName::Unplug, "Disconnect", p)
                    .on_click(move |_, _, cx| c.update(cx, |c, cx| c.disconnect(id, cx))),
            );
        }
        more.child(actions).with_animation(
            eid("more-in", id),
            Animation::new(Duration::from_millis(180)).with_easing(gpui::ease_out_quint()),
            |el, delta| el.opacity(delta),
        )
    }

    fn display_card(
        &self,
        d: &DisplayState,
        all: Rc<Vec<DisplayState>>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let icon = match d.kind {
            Kind::Builtin => IconName::Laptop,
            Kind::External => IconName::Monitor,
            Kind::Virtual => IconName::Layers,
        };
        let id = d.id;
        let expanded = self.expanded.contains(&id);
        let mirror_note = d.facts.mirror_of.filter(|_| d.hidpi_helper.is_none()).map(|master| {
            let name = all
                .iter()
                .find(|o| o.id == master)
                .map(|o| o.name.clone())
                .unwrap_or_else(|| format!("display {master}"));
            format!("Mirroring {name}")
        });

        let header = div()
            .h_flex()
            .gap_2p5()
            .items_center()
            .child(badge(icon, badge_colors(d.kind), 30.0))
            .child(
                div()
                    .v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_sm().font_semibold().truncate().child(d.name.clone()))
                    .child(
                        div()
                            .text_xs()
                            .text_color(p.muted)
                            .truncate()
                            .child(mirror_note.unwrap_or_else(|| d.subtitle())),
                    ),
            )
            .when(d.hidpi_helper.is_some(), |el| {
                el.child(div().text_xs().font_medium().px_2().py_0p5().rounded_full().bg(p.track).child("HiDPI"))
            });

        let mut sliders = div().v_flex().gap_2();
        if let Some(v) = Self::control_value(d, Control::Brightness) {
            sliders = sliders.child(self.capsule_slider(d, Control::Brightness, IconName::Sun, v, p));
        }
        if let Some(v) = d.volume {
            let icon = if d.muted == Some(true) || v <= 0.001 { IconName::VolumeX } else { IconName::Volume2 };
            sliders = sliders.child(self.capsule_slider(d, Control::Volume, icon, v, p));
        }

        let mut rows = div().v_flex().mx_neg_2();
        if let Some(current) = &d.current {
            let res_display = d.clone();
            let mut label = current.resolution_label();
            if current.hidpi() {
                label.push_str(" · HiDPI");
            }
            rows = rows.child(
                Self::option_row(eid("res", id), "Resolution", label, p)
                    .on_click(cx.listener(move |this, _, window, cx| this.resolution_menu(&res_display, window, cx))),
            );
            if d.modes.iter().filter(|m| m.same_resolution(current)).count() > 1 {
                let hz_display = d.clone();
                rows = rows.child(
                    Self::option_row(eid("hz", id), "Refresh rate", format!("{} Hz", current.refresh_hz()), p)
                        .on_click(cx.listener(move |this, _, window, cx| this.refresh_menu(&hz_display, window, cx))),
                );
            }
        }
        if let Some(input) = d.input {
            let input_display = d.clone();
            rows = rows.child(
                Self::option_row(eid("input", id), "Input", ddc::input_name(input), p)
                    .on_click(cx.listener(move |this, _, window, cx| this.input_menu(&input_display, window, cx))),
            );
        }

        div()
            .v_flex()
            .gap_3()
            .p_3()
            .rounded(px(14.0))
            .border_1()
            .border_color(p.card_border)
            .bg(p.card)
            .child(header)
            .child(sliders)
            .child(rows)
            .when(expanded, |el| el.child(self.more_options(d, all.clone(), p, cx)))
            .child(self.expand_toggle(id, expanded, p, cx))
    }

    /// A footer row that turns an optional panel section on or off.
    fn section_toggle(
        id: &'static str,
        icon: IconName,
        label: &'static str,
        on: bool,
        p: Palette,
        f: impl Fn(bool, &mut App) + 'static,
    ) -> impl IntoElement {
        let f = Rc::new(f);
        let row_f = f.clone();
        Self::list_row(id.into(), p)
            .cursor_pointer()
            .on_click(move |_, _, cx| row_f(!on, cx))
            .child(Icon::new(icon).small().text_color(p.muted))
            .child(div().flex_1().text_sm().child(label))
            .child(
                Switch::new(SharedString::from(format!("{id}-switch")))
                    .small()
                    .checked(on)
                    .on_click(move |on, _, cx| f(*on, cx)),
            )
    }

    fn section(title: &'static str, action: Option<Button>, p: Palette) -> impl IntoElement {
        div()
            .h_flex()
            .items_center()
            .pt_1()
            .px_1()
            .child(div().flex_1().text_xs().font_semibold().text_color(p.muted).child(title))
            .when_some(action, |el, button| el.child(button))
    }

    fn list_card(p: Palette) -> gpui::Div {
        div().v_flex().p_1().rounded(px(14.0)).border_1().border_color(p.card_border).bg(p.card)
    }

    fn list_row(id: ElementId, p: Palette) -> gpui::Stateful<gpui::Div> {
        div().id(id).h_flex().items_center().gap_2p5().px_2().py_1p5().rounded(px(10.0)).hover(move |s| s.bg(p.hover))
    }
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::live::rendered(cx, true);
        let p = Palette::new(cx);
        let (displays, settings, keys_blocked, disabled, virtual_configs) = {
            let c = self.controller.read(cx);
            let displays: Vec<DisplayState> = c.displays.iter().filter(|d| !d.hidden).cloned().collect();
            let blocked = c.media_keys.needs_access();
            let virtuals: Vec<(crate::settings::VirtualConfig, bool)> =
                c.settings.virtual_screens.iter().map(|v| (v.clone(), c.virtual_running(v.id))).collect();
            (displays, c.settings.clone(), blocked, c.settings.disabled.clone(), virtuals)
        };
        let all = Rc::new(displays.clone());
        let count = displays.len();

        let header = div()
            .h_flex()
            .items_center()
            .gap_2p5()
            .px_1()
            .child(badge(IconName::Sun, (0xF59E0B, 0xEC4899), 28.0))
            .child(
                div().v_flex().flex_1().child(div().text_sm().font_semibold().child("BettererDisplay")).child(
                    div()
                        .text_xs()
                        .text_color(p.muted)
                        .child(format!("{count} display{}", if count == 1 { "" } else { "s" })),
                ),
            )
            .child(
                Button::new("settings")
                    .ghost()
                    .small()
                    .icon(IconName::Settings)
                    .tooltip("Settings")
                    .on_click(|_, _, cx| app::open_settings(cx)),
            );

        let mut content = div().v_flex().w(px(PANEL_WIDTH)).gap_2p5().p_3().relative().child(header);

        if keys_blocked {
            let controller = self.controller.clone();
            let banner = div();
            let banner = banner.on_children_prepainted(|children, window, cx| {
                if let Some(bounds) = children.get(2) {
                    crate::live::observe_button(cx, window, *bounds, true);
                    #[cfg(feature = "verify-ui")]
                    crate::verify::record("Allow", *bounds);
                }
            });
            content =
                content.child(
                    banner
                        .h_flex()
                        .gap_2p5()
                        .items_center()
                        .p_2p5()
                        .rounded(px(14.0))
                        .bg(linear_gradient(
                            135.0,
                            linear_color_stop(rgb(0x8B5CF6).opacity(0.25), 0.0),
                            linear_color_stop(rgb(0xEC4899).opacity(0.18), 1.0),
                        ))
                        .border_1()
                        .border_color(p.card_border)
                        .child(Icon::new(IconName::Keyboard).small().text_color(p.fg))
                        .child(div().flex_1().min_w_0().text_xs().child(
                            "Enable BettererDisplay in Accessibility settings to use brightness or volume keys.",
                        ))
                        .child(
                            Button::new("grant-ax")
                                .primary()
                                .small()
                                .rounded(px(999.0))
                                .label("Allow")
                                .on_click(move |_, _, cx| controller.update(cx, |c, cx| c.request_accessibility(cx))),
                        ),
                );
        }

        for d in &displays {
            content = content.child(self.display_card(d, all.clone(), p, cx));
        }

        if !disabled.is_empty() {
            content = content.child(Self::section("Disconnected", None, p));
            let mut list = Self::list_card(p);
            for entry in disabled {
                let controller = self.controller.clone();
                let id = entry.id;
                list = list.child(
                    Self::list_row(eid("disabled", id), p)
                        .child(badge(IconName::Unplug, (0x64748B, 0x94A3B8), 24.0))
                        .child(div().flex_1().min_w_0().text_sm().truncate().child(entry.name.clone()))
                        .child(
                            Button::new(eid("reconnect", id))
                                .ghost()
                                .small()
                                .label("Reconnect")
                                .on_click(move |_, _, cx| controller.update(cx, |c, cx| c.reconnect(id, cx))),
                        ),
                );
            }
            content = content.child(list);
        }

        // Virtual screens.
        if settings.show_virtual_screens {
            let add = Button::new("add-virtual")
                .ghost()
                .xsmall()
                .icon(IconName::Plus)
                .tooltip("New virtual screen")
                .on_click(cx.listener(|this, _, window, cx| this.add_virtual_menu(window, cx)));
            content = content.child(Self::section("Virtual Screens", Some(add), p));
            let mut list = Self::list_card(p);
            if virtual_configs.is_empty() {
                list = list.child(
                    div()
                        .px_2()
                        .py_1p5()
                        .text_xs()
                        .text_color(p.muted)
                        .child("Headless screens for screen sharing, recording or HiDPI tricks. Add one with +."),
                );
            }
            for (config, running) in virtual_configs {
                let id = config.id;
                let toggle = self.controller.clone();
                let remove = self.controller.clone();
                list =
                    list.child(
                        Self::list_row(eid("virtual", id), p)
                            .child(badge(IconName::Layers, badge_colors(Kind::Virtual), 24.0))
                            .child(
                                div()
                                    .v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .child(div().text_sm().truncate().child(config.name.clone()))
                                    .child(div().text_xs().text_color(p.muted).child(if config.hidpi {
                                        "HiDPI"
                                    } else {
                                        "Standard"
                                    })),
                            )
                            .child(
                                Button::new(eid("virtual-rm", id))
                                    .ghost()
                                    .xsmall()
                                    .icon(IconName::Trash)
                                    .tooltip("Remove")
                                    .on_click(move |_, _, cx| remove.update(cx, |c, cx| c.remove_virtual(id, cx))),
                            )
                            .child(Switch::new(eid("virtual-on", id)).checked(running).on_click(move |on, _, cx| {
                                toggle.update(cx, |c, cx| c.set_virtual_enabled(id, *on, cx))
                            })),
                    );
            }
            content = content.child(list);
        }

        // Presets.
        if settings.show_presets {
            let save = self.controller.clone();
            let save_button = Button::new("save-preset")
                .ghost()
                .xsmall()
                .icon(IconName::Plus)
                .tooltip("Save current setup as a preset")
                .on_click(move |_, _, cx| save.update(cx, |c, cx| c.save_preset(cx)));
            content = content.child(Self::section("Presets", Some(save_button), p));
            let mut list = Self::list_card(p);
            if settings.presets.is_empty() {
                list = list.child(
                    div()
                        .px_2()
                        .py_1p5()
                        .text_xs()
                        .text_color(p.muted)
                        .child("Save resolutions and brightness with +, then apply them with ⌃⌥⌘1–9."),
                );
            }
            for (index, preset) in settings.presets.iter().enumerate() {
                let apply = self.controller.clone();
                let delete = self.controller.clone();
                let shortcut = if index < 9 { format!("⌃⌥⌘{}", index + 1) } else { String::new() };
                list = list.child(
                    Self::list_row(eid("preset", index as u32), p)
                        .cursor_pointer()
                        .on_click(move |_, _, cx| apply.update(cx, |c, cx| c.apply_preset(index, cx)))
                        .child(badge(IconName::Bookmark, (0xF59E0B, 0xF97316), 24.0))
                        .child(div().flex_1().min_w_0().text_sm().truncate().child(preset.name.clone()))
                        .child(div().text_xs().text_color(p.muted).child(shortcut))
                        .child(
                            Button::new(eid("preset-rm", index as u32))
                                .ghost()
                                .xsmall()
                                .icon(IconName::X)
                                .tooltip("Delete preset")
                                .on_click(move |_, _, cx| delete.update(cx, |c, cx| c.delete_preset(index, cx))),
                        ),
                );
            }
            content = content.child(list);
        }

        // Footer: optional sections, then an explicit quit like other menu bar apps.
        let virtual_toggle = self.controller.clone();
        let presets_toggle = self.controller.clone();
        let update_status = cx.try_global::<UpdateStatus>().unwrap_or(&UpdateStatus::Unavailable);
        let (message, action) = match update_status {
            UpdateStatus::Unavailable => (None, None),
            UpdateStatus::Idle => (None, Some(UpdateAction::Check)),
            UpdateStatus::Checking => (Some("Checking for updates…".into()), None),
            UpdateStatus::Current => (Some("No update available".into()), Some(UpdateAction::Check)),
            UpdateStatus::Available(version) => {
                (Some(format!("Version {version} available")), Some(UpdateAction::Install))
            }
            UpdateStatus::Downloading => (Some("Downloading update…".into()), None),
            UpdateStatus::Installing => (Some("Installing and restarting…".into()), None),
            UpdateStatus::CheckFailed => (Some("Couldn’t check for updates".into()), Some(UpdateAction::Check)),
            UpdateStatus::InstallFailed(version) => {
                (Some(format!("Couldn’t install {version}")), Some(UpdateAction::Install))
            }
        };
        let version = format!("v{}", updates::installed_version());
        let details = div();
        #[cfg(feature = "verify-ui")]
        let details = details.on_children_prepainted({
            let version = version.clone();
            let message = message.clone();
            move |children, _, _| {
                if let Some(bounds) = children.first() {
                    crate::verify::record(&version, *bounds);
                }
                if let (Some(message), Some(bounds)) = (&message, children.get(1)) {
                    crate::verify::record(message, *bounds);
                }
            }
        });
        let update_row = div()
            .h_flex()
            .items_center()
            .justify_between()
            .gap_2()
            .px_1()
            .child(
                details
                    .v_flex()
                    .min_w_0()
                    .text_xs()
                    .text_color(p.muted)
                    .child(div().child(version))
                    .children(message.map(|text| div().child(text))),
            )
            .children(action.map(|action| {
                let (button, label) = match action {
                    UpdateAction::Install => (Button::new("install-update").primary(), "Update & Restart"),
                    UpdateAction::Check => (Button::new("check-updates").ghost(), "Check for Updates"),
                };
                let control = div();
                #[cfg(feature = "verify-ui")]
                let control = control.on_children_prepainted(move |children, _, _| {
                    if let Some(bounds) = children.first() {
                        crate::verify::record(label, *bounds);
                    }
                });
                control.child(button.small().label(label).on_click(move |_, _, _| action.run()))
            }));

        content = content.child(
            div()
                .v_flex()
                .pt_1()
                .border_t_1()
                .border_color(p.card_border)
                .child(Self::section_toggle(
                    "show-virtual",
                    IconName::Layers,
                    "Enable virtual screens",
                    settings.show_virtual_screens,
                    p,
                    move |on, cx| {
                        virtual_toggle.update(cx, |c, cx| c.update_settings(|s| s.show_virtual_screens = on, cx))
                    },
                ))
                .child(Self::section_toggle(
                    "show-presets",
                    IconName::Bookmark,
                    "Enable presets",
                    settings.show_presets,
                    p,
                    move |on, cx| presets_toggle.update(cx, |c, cx| c.update_settings(|s| s.show_presets = on, cx)),
                )),
        );
        content = content
            .child(
                div().h_flex().items_center().child(
                    Self::list_row("quit-row".into(), p)
                        .flex_1()
                        .cursor_pointer()
                        .on_click(|_, _, cx| app::quit(cx))
                        .child(Icon::new(IconName::Power).small().text_color(p.muted))
                        .child(div().flex_1().text_sm().child("Quit BettererDisplay"))
                        .child(div().text_xs().text_color(p.muted).child("⌘Q")),
                ),
            )
            .child(update_row);

        // Measure the natural content height and size the window to fit.
        let max_height = self.max_height;
        content = content.child(
            canvas(
                move |bounds, window, _| {
                    let wanted = bounds.size.height.as_f32().ceil().min(max_height);
                    let current = window.bounds().size.height.as_f32();
                    if (wanted - current).abs() > 1.0 {
                        window.on_next_frame(move |window, _| {
                            window.resize(size(px(PANEL_WIDTH), px(wanted)));
                        });
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        );

        let _ = window;
        div()
            .id("panel")
            .track_focus(&self.focus)
            .on_key_down(|event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    app::close_panel(cx);
                }
            })
            .size_full()
            .text_color(p.fg)
            .overflow_y_scroll()
            .child(content)
    }
}

#[cfg(test)]
mod slider_tests {
    use super::*;
    use gpui::{Bounds, Pixels, point};

    const BRIGHTNESS: SliderKey = (1, Control::Brightness);

    fn track() -> Bounds<Pixels> {
        Bounds::new(point(px(40.), px(20.)), size(px(200.), px(SLIDER_HEIGHT)))
    }

    #[test]
    fn click_uses_offset_and_width_of_actual_track() {
        let drag = SliderDrag::default();
        assert_eq!(drag.begin(BRIGHTNESS, track(), point(px(90.), px(32.))), Some(0.25));
    }

    #[test]
    fn clicking_outside_does_not_capture_a_later_move() {
        let drag = SliderDrag::default();
        assert_eq!(drag.begin(BRIGHTNESS, track(), point(px(80.), px(19.))), None);
        assert_eq!(drag.value(BRIGHTNESS, track(), px(80.)), None);
    }

    #[test]
    fn drag_reaches_both_limits_and_stops_after_release_outside() {
        let drag = SliderDrag::default();
        drag.begin(BRIGHTNESS, track(), point(px(100.), px(32.)));
        assert_eq!(drag.value(BRIGHTNESS, track(), px(-30.)), Some(0.));
        assert_eq!(drag.value(BRIGHTNESS, track(), px(300.)), Some(1.));
        drag.release(BRIGHTNESS);
        assert_eq!(drag.value(BRIGHTNESS, track(), px(140.)), None);
    }

    #[test]
    fn dragging_cannot_change_another_monitor_or_control() {
        let drag = SliderDrag::default();
        drag.begin(BRIGHTNESS, track(), point(px(100.), px(32.)));
        for other in [(2, Control::Brightness), (1, Control::Contrast), (1, Control::Volume)] {
            assert_eq!(drag.value(other, track(), px(140.)), None);
            drag.release(other);
        }
        assert_eq!(drag.value(BRIGHTNESS, track(), px(140.)), Some(0.5));
    }
}
