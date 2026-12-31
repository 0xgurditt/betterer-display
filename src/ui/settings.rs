//! Settings window.

use gpui::{
    App, Context, Entity, InteractiveElement, IntoElement, ParentElement, Render, StatefulInteractiveElement, Styled,
    Subscription, Window, div, prelude::FluentBuilder,
};
use gpui_component::{
    ActiveTheme, StyledExt,
    button::{Button, ButtonVariants},
    switch::Switch,
};

use crate::controller::Controller;
use crate::media_keys::MediaKeys;
use crate::settings::Settings;
use crate::updates;

pub const SETTINGS_WIDTH: f32 = 480.;
pub const SETTINGS_HEIGHT: f32 = 620.;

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
        let toggle = div();
        #[cfg(feature = "verify-ui")]
        let toggle = toggle.on_children_prepainted(move |children, _, _| {
            if let Some(bounds) = children.get(1) {
                crate::verify::record(id, *bounds);
            }
        });
        toggle
            .h_flex()
            .items_start()
            .gap_3()
            .py_1()
            .child(
                div()
                    .v_flex()
                    .flex_1()
                    .min_w_0()
                    .whitespace_normal()
                    .gap_0p5()
                    .child(div().text_sm().font_medium().child(title))
                    .child(div().text_xs().text_color(cx.theme().muted_foreground).child(description)),
            )
            .child(div().flex_shrink_0().child(Switch::new(id).checked(checked).on_click(move |on, _, cx| {
                let on = *on;
                controller.update(cx, |c, cx| c.update_settings(|s| apply(s, on), cx));
            })))
    }
}

impl Render for SettingsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::live::rendered(cx, false);
        let theme = cx.theme().clone();
        let (settings, media_keys, login_item) = {
            let c = self.controller.read(cx);
            (c.settings.clone(), c.media_keys, c.login_item)
        };
        let login_controller = self.controller.clone();
        let ax_controller = self.controller.clone();

        let ax_status = match media_keys {
            MediaKeys::Disabled => None,
            MediaKeys::NeedsAccess => Some("Enable BettererDisplay in Privacy & Security → Accessibility."),
            MediaKeys::Active => Some("Accessibility access granted — media keys are active."),
            MediaKeys::Unavailable => Some("Accessibility access granted. Retrying media keys…"),
        };

        let cli_path = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default();
        let cli = div();
        #[cfg(feature = "verify-ui")]
        let cli = cli.on_children_prepainted(|children, _, _| {
            if let Some(bounds) = children.first() {
                crate::verify::record("Command line", *bounds);
            }
        });

        let content = div()
            .w_full()
            .text_color(theme.foreground)
            .v_flex()
            .gap_1()
            .px_5()
            .pb_5()
            .pt_10()
            .child(div().text_lg().font_semibold().child("BettererDisplay"))
            .child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .pb_2()
                    .child(format!("Version {}", updates::installed_version())),
            )
            .child(
                div()
                    .h_flex()
                    .items_start()
                    .gap_3()
                    .py_1()
                    .child(
                        div()
                            .v_flex()
                            .flex_1()
                            .min_w_0()
                            .whitespace_normal()
                            .gap_0p5()
                            .child(div().text_sm().font_medium().child("Launch at login"))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child("Start BettererDisplay when you log in (works from the installed app)."),
                            ),
                    )
                    .child(div().flex_shrink_0().child(Switch::new("login").checked(login_item).on_click(
                        move |on, _, cx| {
                            let on = *on;
                            login_controller.update(cx, |c, cx| c.set_login_item(on, cx));
                        },
                    ))),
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
                "Match external displays to the built-in display’s brightness.",
                settings.sync_builtin,
                |s, on| s.sync_builtin = on,
                cx,
            ))
            .child(self.toggle(
                "hotkeys",
                "Keyboard shortcuts",
                "⌃⌥⌘↑/↓ adjusts brightness. ⌃⌥⌘1–9 applies presets.",
                settings.hotkeys,
                |s, on| s.hotkeys = on,
                cx,
            ))
            .when_some(ax_status, |el, ax_status| {
                let row = div();
                let row = row.on_children_prepainted(|children, window, cx| {
                    if let Some(bounds) = children.get(1) {
                        crate::live::observe_button(cx, window, *bounds, false);
                        #[cfg(feature = "verify-ui")]
                        crate::verify::record("Grant Access", *bounds);
                    }
                });
                el.child(
                    row.h_flex()
                        .items_center()
                        .gap_3()
                        .mt_2()
                        .p_3()
                        .rounded_lg()
                        .bg(theme.foreground.opacity(0.06))
                        .child(div().flex_1().min_w_0().whitespace_normal().text_xs().child(ax_status))
                        .when(media_keys.needs_access(), |el| {
                            el.child(div().flex_shrink_0().child(
                                Button::new("ax").primary().label("Grant Access").on_click(move |_, _, cx| {
                                    ax_controller.update(cx, |c, cx| c.request_accessibility(cx));
                                }),
                            ))
                        }),
                )
            })
            .child(
                cli.mt_3().child(
                    div()
                        .text_xs()
                        .whitespace_normal()
                        .text_color(theme.muted_foreground)
                        .child(format!("Command line: {cli_path} help")),
                ),
            );

        div().id("settings-scroll").size_full().overflow_y_scroll().child(content)
    }
}
