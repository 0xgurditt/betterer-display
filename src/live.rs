//! Read-only diagnostic in the actual signed release, launched through LaunchServices.
use crate::{
    app::Shell,
    controller::Controller,
    ffi,
    media_keys::{self, MediaKeys},
    ui::{
        panel::{PANEL_WIDTH, Panel},
        settings::{SETTINGS_HEIGHT, SETTINGS_WIDTH, SettingsView},
    },
};
use anyhow::{Result, ensure};
use gpui::{
    ActivationPolicy, App, AppContext, Bounds, Global, Pixels, Window, WindowBounds, WindowOptions, point, px, size,
};
use gpui_component::{Root, Theme};
use serde_json::json;

#[derive(Default)]
struct Buttons {
    rendered: [bool; 2],
    panel: Option<bool>,
    settings: Option<bool>,
}
impl Global for Buttons {}

pub fn rendered(cx: &mut App, panel: bool) {
    if cx.has_global::<Buttons>() {
        cx.global_mut::<Buttons>().rendered[usize::from(panel)] = true;
    }
}

// A missing button and one clipped by the viewport are different failures.
pub fn observe_button(cx: &mut App, window: &Window, bounds: Bounds<Pixels>, panel: bool) {
    if !cx.has_global::<Buttons>() {
        return;
    }
    let buttons = cx.global_mut::<Buttons>();
    let visible = bounds.left() >= px(0.)
        && bounds.top() >= px(0.)
        && bounds.right() <= window.viewport_size().width
        && bounds.bottom() <= window.viewport_size().height
        && bounds.size.width > px(0.)
        && bounds.size.height > px(0.);
    if panel {
        buttons.panel = Some(visible);
    } else {
        buttons.settings = Some(visible);
    }
}

fn inspect(cx: &mut App) -> Result<serde_json::Value> {
    gpui_component::init(cx);
    cx.set_activation_policy(ActivationPolicy::Accessory);
    Theme::sync_system_appearance(None, cx);
    let fresh = media_keys::fresh_access();
    let controller = cx.new(|_| Controller::live_snapshot());
    let c = controller.read(cx);
    let enabled = c.settings.media_keys || c.settings.volume_keys;
    let state = c.media_keys;
    let displays = c.displays.len();
    if state == MediaKeys::Active {
        ffi::stop_media_keys();
    }
    cx.set_global(Buttons::default());
    cx.set_global(Shell {
        controller: controller.clone(),
        panel: None,
        settings_window: None,
        panel_closed_at: None,
        commands: Vec::new(),
    });
    for panel in [true, false] {
        let area = if panel { size(px(PANEL_WIDTH), px(600.)) } else { size(px(SETTINGS_WIDTH), px(SETTINGS_HEIGHT)) };
        let handle = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(point(px(0.), px(0.)), area))),
                focus: false,
                show: false,
                titlebar: None,
                ..Default::default()
            },
            |window, cx| {
                if panel {
                    let view = cx.new(|cx| Panel::new(controller.clone(), 600., window, cx));
                    cx.new(|cx| Root::new(view, window, cx))
                } else {
                    let view = cx.new(|cx| SettingsView::new(controller.clone(), window, cx));
                    cx.new(|cx| Root::new(view, window, cx))
                }
            },
        )?;
        let viewport = cx.update_window(handle.into(), |_, window, cx| {
            window.draw(cx).clear(cx);
            window.viewport_size()
        })?;
        ensure!(viewport.width > px(0.) && viewport.height > px(0.), "empty viewport");
    }
    let buttons = cx.global::<Buttons>();
    ensure!(buttons.rendered == [true, true], "missing view render");
    Ok(json!({
        "pid":std::process::id(), "executable":std::env::current_exe()?, "version":env!("CARGO_PKG_VERSION"),
        "displays":displays, "enabled":enabled, "fresh_trust":fresh, "local_trust":ffi::accessibility_trusted(false),
        "listener":format!("{state:?}"), "allow":buttons.panel, "grant_access":buttons.settings
    }))
}

pub fn run() {
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_secs(15));
        std::process::exit(2);
    });
    gpui_platform::application().with_assets(gpui_kit_assets::AllAssets).run(|cx| {
        match inspect(cx) {
            Ok(report) => println!("{report}"),
            Err(err) => eprintln!("Live verification failed: {err:#}"),
        }
        cx.quit();
    });
}
