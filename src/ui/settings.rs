//! Settings window.

use gpui::{
    App, Context, Entity, IntoElement, ParentElement, Render, SharedString, Styled, Subscription, Window, div,
};
use gpui_component::{
    ActiveTheme, StyledExt,
    button::{Button, ButtonVariants},
    switch::Switch,
};

use crate::controller::Controller;
use crate::settings::Settings;

pub struct SettingsView {
    controller: Entity<Controller>,
    _subscription: Subscription,
}

impl SettingsView {
    pub fn new(controller: Entity<Controller>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        crate::ffi::apply_glass(window, 0.0);
        let subscription = cx.observe(&controller, |_, _, cx| cx.notify());
        Self { controller, _subscription: subscription }
    }

    fn toggle(
        &self,
        id: &'static str,
        title: &'static str,
        description: &'static str,
        checked: bool,
        apply: impl Fn(&mut Settings, bool) + 'static,
        cx: &App,
    ) -> impl IntoElement {
        let controller = self.controller.clone();
        div()
            .h_flex()
            .items_start()
            .gap_3()
            .py_2()
            .child(
                div()
                    .v_flex()
                    .flex_1()
                    .gap_0p5()
                    .child(div().text_sm().font_medium().child(title))
                    .child(div().text_xs().text_color(cx.theme().muted_foreground).child(description)),
            )
            .child(Switch::new(id).checked(checked).on_click(move |on, _, cx| {
                let on = *on;
                controller.update(cx, |c, cx| c.update_settings(|s| apply(s, on), cx));
            }))
    }
}

impl Render for SettingsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let (settings, accessibility, keys_active, login_item) = {
            let c = self.controller.read(cx);
            (c.settings.clone(), c.accessibility, c.keys_active, c.login_item)
        };
        let login_controller = self.controller.clone();
        let ax_controller = self.controller.clone();

        let ax_status: SharedString = if accessibility && keys_active {
            "Accessibility access granted — media keys are active.".into()
        } else if accessibility {
            "Accessibility access granted.".into()
        } else {
            "Media keys need Accessibility access.".into()
        };

        let cli_path = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default();

        div()
            .size_full()
            .text_color(theme.foreground)
            .v_flex()
            .gap_1()
            .px_5()
            .pb_5()
            .pt_10()
            .child(div().text_lg().font_semibold().child("BettererDisplay"))
            .child(div().text_xs().text_color(theme.muted_foreground).pb_2().child(format!("Version {}", env!("CARGO_PKG_VERSION"))))
            .child(
                div()
                    .h_flex()
                    .items_start()
                    .gap_3()
                    .py_2()
                    .child(
                        div()
                            .v_flex()
                            .flex_1()
                            .gap_0p5()
                            .child(div().text_sm().font_medium().child("Launch at login"))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child("Start BettererDisplay when you log in (works from the installed app)."),
                            ),
                    )
                    .child(Switch::new("login").checked(login_item).on_click(move |on, _, cx| {
                        let on = *on;
                        login_controller.update(cx, |c, cx| c.set_login_item(on, cx));
                    })),
            )
            .child(self.toggle(
                "media-keys",
                "Brightness keys control external displays",
                "The brightness keys adjust the display under the mouse pointer.",
                settings.media_keys,
                |s, on| s.media_keys = on,
                cx,
            ))
            .child(self.toggle(
                "volume-keys",
                "Volume keys control monitor speakers",
                "Only for monitors that report DDC volume support.",
                settings.volume_keys,
                |s, on| s.volume_keys = on,
                cx,
            ))
            .child(self.toggle(
                "all-displays",
                "Keys adjust all displays together",
                "Instead of only the display under the pointer.",
                settings.keys_all_displays,
                |s, on| s.keys_all_displays = on,
                cx,
            ))
            .child(self.toggle(
                "sync",
                "Sync with built-in display",
                "External displays follow the MacBook's brightness, including auto-brightness.",
                settings.sync_builtin,
                |s, on| s.sync_builtin = on,
                cx,
            ))
            .child(self.toggle(
                "hotkeys",
                "Keyboard shortcuts",
                "⌃⌥⌘↑ / ⌃⌥⌘↓ brightness of the display under the pointer, ⌃⌥⌘1–9 apply presets.",
                settings.hotkeys,
                |s, on| s.hotkeys = on,
                cx,
            ))
            .child(
                div()
                    .h_flex()
                    .items_center()
                    .gap_3()
                    .mt_2()
                    .p_3()
                    .rounded_lg()
                    .bg(theme.foreground.opacity(0.06))
                    .child(div().flex_1().text_xs().child(ax_status))
                    .when_not(accessibility, |el| {
                        el.child(Button::new("ax").primary().label("Grant Access").on_click(move |_, _, cx| {
                            ax_controller.update(cx, |c, cx| c.request_accessibility(cx));
                        }))
                    }),
            )
            .child(
                div()
                    .mt_3()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(format!("Command line: {cli_path} help")),
            )
    }
}

trait WhenNot: Sized {
    fn when_not(self, condition: bool, f: impl FnOnce(Self) -> Self) -> Self;
}

impl<T: Sized> WhenNot for T {
    fn when_not(self, condition: bool, f: impl FnOnce(Self) -> Self) -> Self {
        if condition { self } else { f(self) }
    }
}
