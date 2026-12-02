//! The menu bar panel.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    App, Context, DispatchPhase, ElementId, Entity, FocusHandle, Hsla, InteractiveElement, IntoElement,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Render, ScrollWheelEvent,
    SharedString, StatefulInteractiveElement, Styled, Subscription, Window, canvas, div, linear_color_stop,
    linear_gradient, prelude::FluentBuilder, px, relative, rgb, size,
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

pub const PANEL_WIDTH: f32 = 360.0;
const CORNER_RADIUS: f64 = 18.0;
const SLIDER_HEIGHT: f32 = 26.0;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Control {
    Brightness,
    Contrast,
    Volume,
}

pub struct Panel {
    controller: Entity<Controller>,
    max_height: f32,
    focus: FocusHandle,
    /// Slider currently being dragged.
    dragging: Rc<Cell<Option<(u32, Control)>>>,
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

    fn icon_item(
        &mut self,
        menu: NativeMenu,
        label: impl Into<SharedString>,
        icon: IconName,
        enabled: bool,
        f: impl Fn(&mut App) + 'static,
    ) -> NativeMenu {
        let action = self.action(f);
        menu.menu_with_icon_disabled(label, icon, !enabled, action)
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
        Self { controller, max_height, focus, dragging: Rc::new(Cell::new(None)), _subscriptions: subscriptions }
    }

    fn control_value(d: &DisplayState, control: Control) -> Option<f32> {
        match control {
            Control::Brightness => (d.source != BrightnessSource::None).then_some(d.brightness),
            Control::Contrast => d.contrast,
            Control::Volume => d.volume,
        }
    }

    // ----- Menus ------------------------------------------------------------

    fn display_menu(&self, d: &DisplayState, all: &[DisplayState], window: &mut Window, cx: &mut App) {
        let controller = &self.controller;
        let id = d.id;
        let mut b = MenuBuilder::new();
        let mut menu = NativeMenu::new();

        menu = b.icon_item(
            menu,
            "Set as Main Display",
            IconName::Star,
            !d.facts.main,
            with_controller(controller, move |c, cx| c.set_main(id, cx)),
        );

        if d.kind != Kind::Virtual || d.virtual_config.is_some() {
            let mut mirror = NativeMenu::new();
            for other in all.iter().filter(|o| o.id != id) {
                let master = other.id;
                mirror = b.check(
                    mirror,
                    format!("Mirror {}", other.name),
                    d.facts.mirror_of == Some(master) && d.hidpi_helper.is_none(),
                    with_controller(controller, move |c, cx| c.set_mirror(id, Some(master), cx)),
                );
            }
            mirror = mirror.separator();
            mirror = b.item_enabled(
                mirror,
                "Stop Mirroring",
                d.facts.mirror_of.is_some() && d.hidpi_helper.is_none(),
                with_controller(controller, move |c, cx| c.set_mirror(id, None, cx)),
            );
            menu = menu.submenu("Mirroring", mirror);
        }

        if let Some(rotation) = d.rotation {
            let mut rotate = NativeMenu::new();
            for (degrees, label) in [(0, "Standard"), (90, "90°"), (180, "180°"), (270, "270°")] {
                rotate = b.check(
                    rotate,
                    label,
                    rotation == degrees,
                    with_controller(controller, move |c, cx| c.set_rotation(id, degrees, cx)),
                );
            }
            menu = menu.submenu("Rotation", rotate);
        }

        if let Some(hdr) = d.hdr {
            menu = b.check(menu, "High Dynamic Range", hdr, with_controller(controller, move |c, cx| c.set_hdr(id, !hdr, cx)));
        }

        if d.kind == Kind::External {
            let enabled = self.controller.read(cx).hidpi_enabled(id);
            menu = b.check(menu, "HiDPI Scaling", enabled, with_controller(controller, move |c, cx| c.set_hidpi(id, !enabled, cx)));
        }

        menu = menu.separator();
        menu = b.icon_item(
            menu,
            "Picture in Picture",
            IconName::PictureInPicture2,
            true,
            with_controller(controller, move |c, _| c.open_pip(id)),
        );
        if d.has_ddc() {
            menu = b.icon_item(
                menu,
                "Put Monitor to Sleep",
                IconName::Moon,
                true,
                with_controller(controller, move |c, _| c.sleep_monitor(id)),
            );
        }
        if let Some(config) = d.virtual_config {
            menu = b.item(menu, "Remove Virtual Screen", with_controller(controller, move |c, cx| c.remove_virtual(config, cx)));
        } else {
            let can = self.controller.read(cx).can_disconnect(id);
            menu = b.icon_item(
                menu,
                "Disconnect Display",
                IconName::Unplug,
                can,
                with_controller(controller, move |c, cx| c.disconnect(id, cx)),
            );
        }

        let mut info = NativeMenu::new();
        info = b.disabled(info, format!("Display ID {id}"));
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
        menu = menu.separator().submenu("Info", info);

        b.show(menu, window, cx);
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
                menu = b.check(menu, label, checked, with_controller(&self.controller, move |c, cx| c.set_mode(id, &mode, cx)));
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
            menu = b.check(menu, label, checked, with_controller(&self.controller, move |c, cx| c.set_mode(id, &m, cx)));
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
            menu = b.check(menu, *name, current == Some(value), with_controller(&self.controller, move |c, cx| c.set_input(id, value, cx)));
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
            menu = b.item(menu, format!("{w} × {h}   {ratio}"), with_controller(&self.controller, move |c, cx| c.add_virtual(w, h, true, cx)));
        }
        menu = menu.separator();
        menu = b.disabled(menu, "Standard");
        for (w, h, ratio) in sizes.iter().take(3) {
            let (w, h) = (*w, *h);
            menu = b.item(menu, format!("{w} × {h}   {ratio}"), with_controller(&self.controller, move |c, cx| c.add_virtual(w, h, false, cx)));
        }
        b.show(menu, window, cx);
    }

    // ----- Controls -------------------------------------------------------------

    /// A Control Center style capsule slider.
    fn capsule_slider(&self, d: &DisplayState, control: Control, icon: IconName, value: f32, p: Palette) -> impl IntoElement {
        let id = d.id;
        let key = (id, control);
        let controller = self.controller.clone();
        let apply: Rc<dyn Fn(f32, &mut App)> = Rc::new(move |v: f32, cx: &mut App| {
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
                                let to_value = move |x: gpui::Pixels| {
                                    ((x - bounds.origin.x).as_f32() / bounds.size.width.as_f32()).clamp(0.0, 1.0)
                                };
                                {
                                    let dragging = dragging.clone();
                                    let apply = apply.clone();
                                    window.on_mouse_event(move |e: &MouseDownEvent, phase, _, cx| {
                                        if phase == DispatchPhase::Bubble
                                            && e.button == MouseButton::Left
                                            && bounds.contains(&e.position)
                                        {
                                            dragging.set(Some(key));
                                            apply(to_value(e.position.x), cx);
                                        }
                                    });
                                }
                                {
                                    let dragging = dragging.clone();
                                    let apply = apply.clone();
                                    window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                                        if phase == DispatchPhase::Bubble
                                            && dragging.get() == Some(key)
                                            && e.pressed_button == Some(MouseButton::Left)
                                        {
                                            apply(to_value(e.position.x), cx);
                                        }
                                    });
                                }
                                {
                                    let dragging = dragging.clone();
                                    window.on_mouse_event(move |_: &MouseUpEvent, phase, _, _| {
                                        if phase == DispatchPhase::Bubble && dragging.get() == Some(key) {
                                            dragging.set(None);
                                        }
                                    });
                                }
                                {
                                    let apply = apply.clone();
                                    window.on_mouse_event(move |e: &ScrollWheelEvent, phase, _, cx| {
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
    fn option_row(id: ElementId, label: &'static str, value: impl Into<SharedString>, p: Palette) -> gpui::Stateful<gpui::Div> {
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
            .child(div().text_xs().text_color(p.muted).child(label))
            .child(div().flex_1())
            .child(div().text_xs().font_medium().text_color(p.fg).child(value.into()))
            .child(Icon::new(IconName::ChevronsUpDown).xsmall().text_color(p.muted))
    }

    fn display_card(&self, d: &DisplayState, all: Rc<Vec<DisplayState>>, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let icon = match d.kind {
            Kind::Builtin => IconName::Laptop,
            Kind::External => IconName::Monitor,
            Kind::Virtual => IconName::Layers,
        };
        let id = d.id;
        let mirror_note = d.facts.mirror_of.filter(|_| d.hidpi_helper.is_none()).map(|master| {
            let name = all
                .iter()
                .find(|o| o.id == master)
                .map(|o| o.name.clone())
                .unwrap_or_else(|| format!("display {master}"));
            format!("Mirroring {name}")
        });

        let menu_display = d.clone();
        let menu_all = all.clone();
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
                    .child(div().text_xs().text_color(p.muted).truncate().child(mirror_note.unwrap_or_else(|| d.subtitle()))),
            )
            .when(d.hidpi_helper.is_some(), |el| {
                el.child(
                    div()
                        .text_xs()
                        .font_medium()
                        .px_2()
                        .py_0p5()
                        .rounded_full()
                        .bg(p.track)
                        .child("HiDPI"),
                )
            })
            .child(
                Button::new(eid("menu", id))
                    .ghost()
                    .small()
                    .icon(IconName::Ellipsis)
                    .tooltip("Display options")
                    .on_click(cx.listener(move |this, _, window, cx| this.display_menu(&menu_display, &menu_all, window, cx))),
            );

        let mut sliders = div().v_flex().gap_2();
        if let Some(v) = Self::control_value(d, Control::Brightness) {
            sliders = sliders.child(self.capsule_slider(d, Control::Brightness, IconName::Sun, v, p));
        }
        if let Some(v) = d.contrast {
            sliders = sliders.child(self.capsule_slider(d, Control::Contrast, IconName::Contrast, v, p));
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
        div()
            .v_flex()
            .p_1()
            .rounded(px(14.0))
            .border_1()
            .border_color(p.card_border)
            .bg(p.card)
    }

    fn list_row(id: ElementId, p: Palette) -> gpui::Stateful<gpui::Div> {
        div()
            .id(id)
            .h_flex()
            .items_center()
            .gap_2p5()
            .px_2()
            .py_1p5()
            .rounded(px(10.0))
            .hover(move |s| s.bg(p.hover))
    }
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::new(cx);
        let (displays, settings, keys_blocked, disabled, virtual_configs) = {
            let c = self.controller.read(cx);
            let displays: Vec<DisplayState> = c.displays.iter().filter(|d| !d.hidden).cloned().collect();
            let blocked = (c.settings.media_keys || c.settings.volume_keys) && !c.accessibility;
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
                div()
                    .v_flex()
                    .flex_1()
                    .child(div().text_sm().font_semibold().child("BettererDisplay"))
                    .child(div().text_xs().text_color(p.muted).child(format!(
                        "{count} display{}",
                        if count == 1 { "" } else { "s" }
                    ))),
            )
            .child(
                Button::new("settings")
                    .ghost()
                    .small()
                    .icon(IconName::Settings)
                    .tooltip("Settings")
                    .on_click(|_, _, cx| app::open_settings(cx)),
            )
            .child(Button::new("quit").ghost().small().icon(IconName::Power).tooltip("Quit").on_click(|_, _, cx| app::quit(cx)));

        let mut content = div().v_flex().w(px(PANEL_WIDTH)).gap_2p5().p_3().relative().child(header);

        if keys_blocked {
            let controller = self.controller.clone();
            content = content.child(
                div()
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
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .child("Allow Accessibility access so the brightness keys can control your monitor."),
                    )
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
            list = list.child(
                Self::list_row(eid("virtual", id), p)
                    .child(badge(IconName::Layers, badge_colors(Kind::Virtual), 24.0))
                    .child(
                        div()
                            .v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(div().text_sm().truncate().child(config.name.clone()))
                            .child(div().text_xs().text_color(p.muted).child(if config.hidpi { "HiDPI" } else { "Standard" })),
                    )
                    .child(
                        Button::new(eid("virtual-rm", id))
                            .ghost()
                            .xsmall()
                            .icon(IconName::Trash)
                            .tooltip("Remove")
                            .on_click(move |_, _, cx| remove.update(cx, |c, cx| c.remove_virtual(id, cx))),
                    )
                    .child(
                        Switch::new(eid("virtual-on", id))
                            .checked(running)
                            .on_click(move |on, _, cx| toggle.update(cx, |c, cx| c.set_virtual_enabled(id, *on, cx))),
                    ),
            );
        }
        content = content.child(list);

        // Presets.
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

        // Footer: explicit quit, like other menu bar apps.
        content = content.child(
            div().h_flex().items_center().pt_1().border_t_1().border_color(p.card_border).child(
                Self::list_row("quit-row".into(), p)
                    .flex_1()
                    .cursor_pointer()
                    .on_click(|_, _, cx| app::quit(cx))
                    .child(Icon::new(IconName::Power).small().text_color(p.muted))
                    .child(div().flex_1().text_sm().child("Quit BettererDisplay"))
                    .child(div().text_xs().text_color(p.muted).child("⌘Q")),
            ),
        );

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
