//! The menu bar panel.

use std::collections::HashMap;
use std::rc::Rc;

use gpui::{
    App, AppContext, Context, ElementId, Entity, InteractiveElement, IntoElement, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, Subscription, Window, canvas, div, prelude::FluentBuilder, px, size,
};
use gpui_component::{
    ActiveTheme, Icon, Sizable, StyledExt,
    button::{Button, ButtonVariants},
    native_menu::NativeMenu,
    slider::{Slider, SliderEvent, SliderState},
    switch::Switch,
};

use gpui_kit_assets::IconName;

use crate::app::{self, Command, RunCommand, Shell};
use crate::controller::{BrightnessSource, Controller, DisplayState, Kind};
use crate::ddc;

pub const PANEL_WIDTH: f32 = 380.0;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Control {
    Brightness,
    Contrast,
    Volume,
}

pub struct Panel {
    controller: Entity<Controller>,
    sliders: HashMap<(u32, Control), Entity<SliderState>>,
    max_height: f32,
    _subscriptions: Vec<Subscription>,
}

fn eid(prefix: &str, id: u32) -> ElementId {
    ElementId::Name(SharedString::from(format!("{prefix}-{id}")))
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

fn with_controller(controller: &Entity<Controller>, f: impl Fn(&mut Controller, &mut Context<Controller>) + 'static) -> impl Fn(&mut App) + 'static {
    let controller = controller.clone();
    move |cx: &mut App| controller.update(cx, |c, cx| f(c, cx))
}

impl Panel {
    pub fn new(controller: Entity<Controller>, max_height: f32, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let subscriptions = vec![
            cx.observe_in(&controller, window, |this, _, window, cx| {
                this.sync_sliders(window, cx);
                cx.notify();
            }),
            cx.observe_window_activation(window, |_, window, cx| {
                if !window.is_window_active() {
                    app::close_panel(cx);
                }
            }),
        ];
        Self { controller, sliders: HashMap::new(), max_height, _subscriptions: subscriptions }
    }

    fn control_value(d: &DisplayState, control: Control) -> Option<f32> {
        match control {
            Control::Brightness => (d.source != BrightnessSource::None).then_some(d.brightness),
            Control::Contrast => d.contrast,
            Control::Volume => d.volume,
        }
    }

    fn sync_sliders(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let controller = self.controller.read(cx);
        let updates: Vec<(Entity<SliderState>, f32)> = self
            .sliders
            .iter()
            .filter_map(|((id, control), state)| {
                let value = controller.display(*id).and_then(|d| Self::control_value(d, *control))? * 100.0;
                let current = state.read(cx).value().start();
                ((current - value).abs() > 0.5).then(|| (state.clone(), value))
            })
            .collect();
        for (state, value) in updates {
            state.update(cx, |s, cx| s.set_value(value, window, cx));
        }
    }

    fn slider(&mut self, id: u32, control: Control, value: f32, window: &mut Window, cx: &mut Context<Self>) -> Entity<SliderState> {
        if let Some(state) = self.sliders.get(&(id, control)) {
            return state.clone();
        }
        let state = cx.new(|_| SliderState::new().min(0.0).max(100.0).step(1.0).default_value(value * 100.0));
        let controller = self.controller.clone();
        self._subscriptions.push(cx.subscribe_in(&state, window, move |_, _, event: &SliderEvent, _, cx| {
            if let SliderEvent::Change(v) = event {
                let v = v.start() / 100.0;
                controller.update(cx, |c, cx| match control {
                    Control::Brightness => c.set_brightness(id, v, false, cx),
                    Control::Contrast => c.set_contrast(id, v, cx),
                    Control::Volume => c.set_volume(id, v, false, cx),
                });
            }
        }));
        self.sliders.insert((id, control), state.clone());
        state
    }

    // ----- Menus ------------------------------------------------------------

    fn display_menu(&self, d: &DisplayState, all: &[DisplayState], window: &mut Window, cx: &mut App) {
        let controller = &self.controller;
        let id = d.id;
        let mut b = MenuBuilder::new();
        let mut menu = NativeMenu::new();

        menu = b.item_enabled(menu, "Set as Main Display", !d.facts.main, with_controller(controller, move |c, cx| c.set_main(id, cx)));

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
                rotate = b.check(rotate, label, rotation == degrees, with_controller(controller, move |c, cx| c.set_rotation(id, degrees, cx)));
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
        menu = b.item(menu, "Picture in Picture", with_controller(controller, move |c, _| c.open_pip(id)));
        if d.has_ddc() {
            menu = b.item(menu, "Put Monitor to Sleep", with_controller(controller, move |c, _| c.sleep_monitor(id)));
        }
        if let Some(config) = d.virtual_config {
            menu = b.item(menu, "Remove Virtual Screen", with_controller(controller, move |c, cx| c.remove_virtual(config, cx)));
        } else {
            let can = self.controller.read(cx).can_disconnect(id);
            menu = b.item_enabled(menu, "Disconnect Display", can, with_controller(controller, move |c, cx| c.disconnect(id, cx)));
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
        let mut seen: Vec<(u32, u32, bool)> = Vec::new();
        let mut hidpi_section = true;
        let has_hidpi = d.modes.iter().any(|m| m.hidpi());
        if has_hidpi {
            menu = b.disabled(menu, "HiDPI");
        }
        for pass in [true, false] {
            if has_hidpi && !pass && hidpi_section {
                menu = menu.separator();
                menu = b.disabled(menu, "Standard");
                hidpi_section = false;
            }
            for m in d.modes.iter().filter(|m| m.hidpi() == pass) {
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
                    label.push_str("  (native)");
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
        for (w, h, ratio) in sizes {
            menu = b.item(menu, format!("{w} × {h} HiDPI  ({ratio})"), with_controller(&self.controller, move |c, cx| c.add_virtual(w, h, true, cx)));
        }
        menu = menu.separator();
        for (w, h, ratio) in sizes.iter().take(3) {
            let (w, h) = (*w, *h);
            menu = b.item(menu, format!("{w} × {h}  ({ratio}, standard)"), with_controller(&self.controller, move |c, cx| c.add_virtual(w, h, false, cx)));
        }
        b.show(menu, window, cx);
    }

    // ----- Rendering ----------------------------------------------------------

    fn slider_row(
        &mut self,
        d: &DisplayState,
        control: Control,
        icon: IconName,
        value: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let state = self.slider(d.id, control, value, window, cx);
        let muted = cx.theme().muted_foreground;
        let id = d.id;
        let is_volume = control == Control::Volume;
        let muted_now = d.muted == Some(true);
        let controller = self.controller.clone();
        let icon_el = if is_volume {
            Button::new(eid("mute", id))
                .ghost()
                .xsmall()
                .icon(if muted_now { IconName::VolumeX } else { IconName::Volume2 })
                .tooltip(if muted_now { "Unmute" } else { "Mute" })
                .on_click(move |_, _, cx| controller.update(cx, |c, cx| c.set_muted(id, !muted_now, false, cx)))
                .into_any_element()
        } else {
            div()
                .w(px(22.0))
                .flex()
                .justify_center()
                .child(Icon::new(icon).small().text_color(muted))
                .into_any_element()
        };
        div()
            .h_flex()
            .gap_2()
            .items_center()
            .child(icon_el)
            .child(div().flex_1().child(Slider::new(&state)))
            .child(
                div()
                    .w(px(34.0))
                    .text_xs()
                    .text_right()
                    .text_color(muted)
                    .child(format!("{}", (value * 100.0).round() as i32)),
            )
    }

    fn picker_button(id: ElementId, label: impl Into<SharedString>, tooltip: &'static str) -> Button {
        Button::new(id).outline().xsmall().label(label).icon(IconName::ChevronDown).tooltip(tooltip)
    }

    fn display_card(&mut self, d: &DisplayState, all: Rc<Vec<DisplayState>>, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let icon = match d.kind {
            Kind::Builtin => IconName::Laptop,
            Kind::External => IconName::Monitor,
            Kind::Virtual => IconName::Layers,
        };
        let id = d.id;

        let mirror_note = d.facts.mirror_of.filter(|_| d.hidpi_helper.is_none()).map(|master| {
            let name = all.iter().find(|o| o.id == master).map(|o| o.name.clone()).unwrap_or_else(|| format!("display {master}"));
            format!("Mirroring {name}")
        });

        let menu_display = d.clone();
        let menu_all = all.clone();
        let header = div()
            .h_flex()
            .gap_2()
            .items_center()
            .child(Icon::new(icon).text_color(theme.muted_foreground))
            .child(
                div()
                    .v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_sm().font_semibold().truncate().child(d.name.clone()))
                    .child(div().text_xs().text_color(theme.muted_foreground).truncate().child(mirror_note.unwrap_or_else(|| d.subtitle()))),
            )
            .when(d.hidpi_helper.is_some(), |el| {
                el.child(div().text_xs().px_1p5().py_0p5().rounded_md().bg(theme.accent).text_color(theme.accent_foreground).child("HiDPI"))
            })
            .child(
                Button::new(eid("menu", id))
                    .ghost()
                    .xsmall()
                    .icon(IconName::Ellipsis)
                    .tooltip("Display options")
                    .on_click(cx.listener(move |this, _, window, cx| this.display_menu(&menu_display, &menu_all, window, cx))),
            );

        let mut body = div().v_flex().gap_1p5();
        if let Some(v) = Self::control_value(d, Control::Brightness) {
            let row = self.slider_row(d, Control::Brightness, IconName::Sun, v, window, cx);
            body = body.child(row);
        }
        if let Some(v) = d.contrast {
            let row = self.slider_row(d, Control::Contrast, IconName::Contrast, v, window, cx);
            body = body.child(row);
        }
        if let Some(v) = d.volume {
            let row = self.slider_row(d, Control::Volume, IconName::Volume2, v, window, cx);
            body = body.child(row);
        }

        let mut pickers = div().h_flex().gap_1p5().flex_wrap();
        if let Some(current) = &d.current {
            let res_display = d.clone();
            let mut label = current.resolution_label();
            if current.hidpi() {
                label.push_str(" HiDPI");
            }
            pickers = pickers.child(
                Self::picker_button(eid("res", id), label, "Resolution")
                    .on_click(cx.listener(move |this, _, window, cx| this.resolution_menu(&res_display, window, cx))),
            );
            let rates = d.modes.iter().filter(|m| m.same_resolution(current)).count();
            if rates > 1 {
                let hz_display = d.clone();
                pickers = pickers.child(
                    Self::picker_button(eid("hz", id), format!("{} Hz", current.refresh_hz()), "Refresh rate")
                        .on_click(cx.listener(move |this, _, window, cx| this.refresh_menu(&hz_display, window, cx))),
                );
            }
        }
        if let Some(input) = d.input {
            let input_display = d.clone();
            pickers = pickers.child(
                Self::picker_button(eid("input", id), ddc::input_name(input), "Input source")
                    .on_click(cx.listener(move |this, _, window, cx| this.input_menu(&input_display, window, cx))),
            );
        }

        div()
            .v_flex()
            .gap_2()
            .p_3()
            .rounded_lg()
            .border_1()
            .border_color(theme.border)
            .bg(theme.secondary)
            .child(header)
            .child(body)
            .child(pickers)
    }

    fn section_header(title: &'static str, cx: &App) -> gpui::Div {
        div()
            .h_flex()
            .items_center()
            .justify_between()
            .pt_1()
            .child(div().text_xs().font_semibold().text_color(cx.theme().muted_foreground).child(title))
    }
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let (displays, settings, keys_blocked, disabled, virtual_configs) = {
            let c = self.controller.read(cx);
            let displays: Vec<DisplayState> = c.displays.iter().filter(|d| !d.hidden).cloned().collect();
            let blocked = (c.settings.media_keys || c.settings.volume_keys) && !c.accessibility;
            let virtuals: Vec<(crate::settings::VirtualConfig, bool)> =
                c.settings.virtual_screens.iter().map(|v| (v.clone(), c.virtual_running(v.id))).collect();
            (displays, c.settings.clone(), blocked, c.settings.disabled.clone(), virtuals)
        };
        let all = Rc::new(displays.clone());

        let header = div()
            .h_flex()
            .items_center()
            .gap_1()
            .child(Icon::new(IconName::Sun).text_color(theme.primary))
            .child(div().flex_1().text_sm().font_semibold().child("BettererDisplay"))
            .child(
                Button::new("settings")
                    .ghost()
                    .xsmall()
                    .icon(IconName::Settings)
                    .tooltip("Settings")
                    .on_click(|_, _, cx| app::open_settings(cx)),
            )
            .child(Button::new("quit").ghost().xsmall().icon(IconName::Power).tooltip("Quit").on_click(|_, _, cx| app::quit(cx)));

        let mut content = div().v_flex().gap_2().p_3().relative().child(header);

        if keys_blocked {
            let controller = self.controller.clone();
            content = content.child(
                div()
                    .h_flex()
                    .gap_2()
                    .items_center()
                    .p_2()
                    .rounded_md()
                    .bg(theme.muted)
                    .child(Icon::new(IconName::Keyboard).small())
                    .child(div().flex_1().text_xs().child("Allow Accessibility access so brightness keys can control your monitor."))
                    .child(
                        Button::new("grant-ax")
                            .primary()
                            .xsmall()
                            .label("Allow")
                            .on_click(move |_, _, cx| controller.update(cx, |c, cx| c.request_accessibility(cx))),
                    ),
            );
        }

        for d in &displays {
            let card = self.display_card(d, all.clone(), window, cx);
            content = content.child(card);
        }

        if !disabled.is_empty() {
            content = content.child(Self::section_header("DISCONNECTED", cx));
            for entry in disabled {
                let controller = self.controller.clone();
                let id = entry.id;
                content = content.child(
                    div()
                        .h_flex()
                        .items_center()
                        .gap_2()
                        .px_1()
                        .child(Icon::new(IconName::Unplug).small().text_color(theme.muted_foreground))
                        .child(div().flex_1().text_sm().child(entry.name.clone()))
                        .child(
                            Button::new(eid("reconnect", id))
                                .outline()
                                .xsmall()
                                .label("Reconnect")
                                .on_click(move |_, _, cx| controller.update(cx, |c, cx| c.reconnect(id, cx))),
                        ),
                );
            }
        }

        // Virtual screens.
        content = content.child(Self::section_header("VIRTUAL SCREENS", cx).child(
            Button::new("add-virtual")
                .ghost()
                .xsmall()
                .icon(IconName::Plus)
                .tooltip("New virtual screen")
                .on_click(cx.listener(|this, _, window, cx| this.add_virtual_menu(window, cx))),
        ));
        if virtual_configs.is_empty() {
            content = content.child(
                div().px_1().text_xs().text_color(theme.muted_foreground).child("None. Use + to add a headless screen (handy for screen sharing or HiDPI tricks)."),
            );
        }
        for (config, running) in virtual_configs {
            let id = config.id;
            let toggle = self.controller.clone();
            let remove = self.controller.clone();
            content = content.child(
                div()
                    .h_flex()
                    .items_center()
                    .gap_2()
                    .px_1()
                    .child(Icon::new(IconName::Layers).small().text_color(theme.muted_foreground))
                    .child(
                        div()
                            .v_flex()
                            .flex_1()
                            .child(div().text_sm().child(config.name.clone()))
                            .child(div().text_xs().text_color(theme.muted_foreground).child(if config.hidpi { "HiDPI" } else { "Standard" })),
                    )
                    .child(
                        Switch::new(eid("virtual-on", id))
                            .checked(running)
                            .on_click(move |on, _, cx| toggle.update(cx, |c, cx| c.set_virtual_enabled(id, *on, cx))),
                    )
                    .child(
                        Button::new(eid("virtual-rm", id))
                            .ghost()
                            .xsmall()
                            .icon(IconName::Trash)
                            .tooltip("Remove")
                            .on_click(move |_, _, cx| remove.update(cx, |c, cx| c.remove_virtual(id, cx))),
                    ),
            );
        }

        // Presets.
        let save = self.controller.clone();
        content = content.child(Self::section_header("PRESETS", cx).child(
            Button::new("save-preset")
                .ghost()
                .xsmall()
                .icon(IconName::Plus)
                .tooltip("Save current setup as a preset")
                .on_click(move |_, _, cx| save.update(cx, |c, cx| c.save_preset(cx))),
        ));
        if settings.presets.is_empty() {
            content = content.child(
                div().px_1().text_xs().text_color(theme.muted_foreground).child("Save resolutions and brightness as a preset; apply with ⌃⌥⌘1–9."),
            );
        }
        for (index, preset) in settings.presets.iter().enumerate() {
            let apply = self.controller.clone();
            let delete = self.controller.clone();
            let shortcut = if index < 9 { format!("⌃⌥⌘{}", index + 1) } else { String::new() };
            content = content.child(
                div()
                    .id(eid("preset", index as u32))
                    .h_flex()
                    .items_center()
                    .gap_2()
                    .px_1()
                    .py_0p5()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.secondary_hover))
                    .on_click(move |_, _, cx| apply.update(cx, |c, cx| c.apply_preset(index, cx)))
                    .child(Icon::new(IconName::Bookmark).small().text_color(theme.muted_foreground))
                    .child(div().flex_1().text_sm().child(preset.name.clone()))
                    .child(div().text_xs().text_color(theme.muted_foreground).child(shortcut))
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

        // Measure the natural content height and size the window to fit.
        let max_height = self.max_height;
        content = content.child(
            canvas(
                move |bounds, window, _| {
                    let wanted = (bounds.size.height.as_f32() + 1.0).min(max_height);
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

        div()
            .id("panel")
            .size_full()
            .bg(theme.background)
            .text_color(theme.foreground)
            .overflow_y_scroll()
            .child(content)
    }
}
