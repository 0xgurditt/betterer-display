//! Scripted, isolated GPUI journeys. Only compiled with the verify-ui feature.
use std::{cell::RefCell, collections::BTreeMap, path::Path, sync::Arc};

use crate::ui::settings::{SETTINGS_HEIGHT, SETTINGS_WIDTH};
use crate::{
    controller::Controller,
    ui::panel::{PANEL_WIDTH, Panel},
    updates::{Action as UpdateAction, Status as UpdateStatus},
};
use anyhow::{Context, Result, ensure};
use gpui::{
    AnyWindowHandle, AppContext, Bounds, Entity, HeadlessAppContext, InputEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, ScrollDelta, ScrollEvent, point, px, size,
};
use gpui_component::Root;

// Capture actual layout on every frame. HeadlessAppContext doesn't expose
// VisualTestContext's debug_bounds, and fixed coordinates break as rows move.
thread_local! {
    static CONTROLS: RefCell<BTreeMap<String, Bounds<Pixels>>> = RefCell::default();
    static UPDATE_ACTIONS: RefCell<Option<Vec<UpdateAction>>> = const { RefCell::new(None) };
}

pub fn record(name: &str, bounds: Bounds<Pixels>) {
    CONTROLS.with_borrow_mut(|controls| controls.insert(name.to_owned(), bounds));
}

pub fn record_update_action(action: UpdateAction) -> bool {
    UPDATE_ACTIONS.with_borrow_mut(|capture| {
        if let Some(actions) = capture {
            actions.push(action);
            true
        } else {
            false
        }
    })
}

fn find(name: &str) -> Option<Bounds<Pixels>> {
    CONTROLS.with_borrow(|controls| controls.get(name).copied())
}

fn at(name: &str, fraction: f32) -> Result<Point<Pixels>> {
    let b = find(name).with_context(|| format!("missing control {name}"))?;
    ensure!(b.size.width > px(0.) && b.size.height > px(0.), "{name} has no area");
    Ok(point(b.origin.x + b.size.width * fraction, b.center().y))
}

struct Journey<'a> {
    cx: HeadlessAppContext,
    window: AnyWindowHandle,
    controller: Entity<Controller>,
    out: &'a Path,
    images: bool,
}

impl Journey<'_> {
    fn draw(&mut self) -> Result<()> {
        self.cx.run_until_parked();
        CONTROLS.with_borrow_mut(|c| c.clear());
        self.cx.update_window(self.window, |_, window, app| {
            window.draw(app).clear(app);
        })
    }

    fn event(&mut self, event: impl InputEvent) -> Result<()> {
        self.cx.update_window(self.window, |_, window, app| {
            window.dispatch_event(event.to_platform_input(), app);
        })?;
        self.draw()
    }

    fn click(&mut self, name: &str, fraction: f32) -> Result<()> {
        let position = at(name, fraction)?;
        println!("click {name} at {position:?}");
        self.event(MouseMoveEvent { position, ..Default::default() })?;
        self.event(MouseDownEvent { position, button: MouseButton::Left, click_count: 1, ..Default::default() })?;
        self.event(MouseUpEvent { position, button: MouseButton::Left, click_count: 1, ..Default::default() })
    }

    fn check(&mut self, label: &str, expected: [f32; 3], allow: bool, expanded: bool) -> Result<()> {
        let values = self.cx.update(|app| {
            let d = &self.controller.read(app).displays[0];
            [d.brightness, d.volume.unwrap(), d.contrast.unwrap()]
        });
        println!(
            "{label}: brightness/volume/contrast={values:?} controls={:?}",
            CONTROLS.with_borrow(|m| m.keys().cloned().collect::<Vec<_>>())
        );
        if self.images {
            self.cx.capture_screenshot(self.window)?.save(self.out.join(format!("{label}.png")))?;
        }
        ensure!(
            values.iter().zip(expected).all(|(v, e)| (v - e).abs() < 0.005),
            "{label}: expected {expected:?}, got {values:?}"
        );
        ensure!(find("Allow").is_some() == allow, "{label}: wrong Allow visibility");
        ensure!(find("Contrast").is_some() == expanded, "{label}: wrong expansion state");
        ensure!(find("Brightness").is_some() && find("Volume").is_some(), "{label}: missing sliders");
        Ok(())
    }

    fn permission(&mut self, granted: bool) -> Result<()> {
        println!("simulate macOS permission granted={granted}");
        self.controller.update(&mut self.cx, |c, cx| {
            c.media_keys.refresh(true, granted, || true, || {});
            cx.notify();
        });
        self.draw()
    }

    fn updates(&mut self) -> Result<()> {
        use UpdateAction::{Check, Install};
        use UpdateStatus::*;

        let available_version = "9.0.0";
        let cases = [
            ("unavailable", Unavailable, None, None),
            ("idle", Idle, None, Some(Check)),
            ("checking", Checking, Some("Checking for updates…"), None),
            ("current", Current, Some("No update available"), Some(Check)),
            (
                "12-update-available",
                Available(available_version.into()),
                Some("Version 9.0.0 available"),
                Some(Install),
            ),
            ("downloading", Downloading, Some("Downloading update…"), None),
            ("installing", Installing, Some("Installing and restarting…"), None),
            ("13-update-check-failed", CheckFailed, Some("Couldn’t check for updates"), Some(Check)),
            ("install-failed", InstallFailed(available_version.into()), Some("Couldn’t install 9.0.0"), Some(Install)),
        ];
        let installed_version = format!("v{}", env!("CARGO_PKG_VERSION"));
        for (name, status, message, action) in cases {
            self.cx.update(|cx| cx.set_global(status));
            self.draw()?;
            println!("updater {name}: expected action {action:?}");
            at(&installed_version, 0.5).with_context(|| format!("{name}: installed version"))?;
            if let Some(message) = message {
                at(message, 0.5).with_context(|| format!("{name}: update message"))?;
            }
            for (button, label) in [(Check, "Check for Updates"), (Install, "Update & Restart")] {
                ensure!(find(label).is_some() == (action == Some(button)), "{name}: wrong visibility for {label}");
                if action == Some(button) {
                    UPDATE_ACTIONS.with_borrow_mut(|capture| *capture = Some(Vec::new()));
                    let result = self.click(label, 0.5);
                    let actions = UPDATE_ACTIONS.with_borrow_mut(Option::take);
                    result?;
                    ensure!(actions.as_deref() == Some(&[button]), "{name}: {label} sent {actions:?}");
                }
            }
            if self.images && matches!(name, "12-update-available" | "13-update-check-failed") {
                self.cx.capture_screenshot(self.window)?.save(self.out.join(format!("{name}.png")))?;
            }
        }
        Ok(())
    }
}

pub fn run(args: &[String]) -> Result<()> {
    ensure!(args.len() == 1, "expected an empty evidence directory");
    let out = Path::new(&args[0]);
    ensure!(out.is_dir() && out.read_dir()?.next().is_none(), "use a new empty evidence directory");
    let images = std::env::var_os("BD_VERIFY_NO_IMAGES").is_none();
    let platform = gpui_platform::current_platform(true);
    let mut cx =
        HeadlessAppContext::with_platform(platform.text_system(), Arc::new(gpui_kit_assets::AllAssets), move || {
            if images { gpui_platform::current_headless_renderer() } else { Ok(None) }
        });
    cx.update(gpui_component::init);
    let controller = cx.new(|_| Controller::verification_fixture());
    let handle = cx.open_window(size(px(PANEL_WIDTH), px(650.)), |window, cx| {
        let panel = cx.new(|cx| Panel::new(controller.clone(), 650., window, cx));
        cx.new(|cx| Root::new(panel, window, cx))
    })?;
    let mut ui = Journey { cx, window: handle.into(), controller, out, images };
    ui.draw()?;
    ui.check("01-denied", [0.4, 0.3, 0.5], true, false)?;
    ui.permission(true)?;
    ui.check("02-granted", [0.4, 0.3, 0.5], false, false)?;
    ui.click("Brightness", 0.65)?;
    ui.check("03-click", [0.65, 0.3, 0.5], false, false)?;
    let start = at("Brightness", 0.65)?;
    let end = at("Brightness", 0.25)?;
    println!("drag brightness {start:?} -> {end:?}, release outside");
    ui.event(MouseDownEvent { position: start, button: MouseButton::Left, click_count: 1, ..Default::default() })?;
    ui.event(MouseMoveEvent { position: end, pressed_button: Some(MouseButton::Left), ..Default::default() })?;
    ui.event(MouseUpEvent {
        position: point(px(2.), px(2.)),
        button: MouseButton::Left,
        click_count: 1,
        ..Default::default()
    })?;
    ui.event(MouseMoveEvent { position: start, pressed_button: Some(MouseButton::Left), ..Default::default() })?;
    ui.check("04-drag", [0.25, 0.3, 0.5], false, false)?;
    println!("scroll volume +40px");
    ui.event(ScrollEvent {
        position: at("Volume", 0.3)?,
        delta: ScrollDelta::Pixels(point(px(0.), px(40.))),
        ..Default::default()
    })?;
    ui.check("05-scroll", [0.25, 0.4, 0.5], false, false)?;
    ui.click("Expand", 0.5)?;
    // Settle the 180 ms fade and 220 ms chevron rotation before capturing.
    ui.cx.advance_clock(std::time::Duration::from_millis(250));
    ui.draw()?;
    ui.check("06-expanded", [0.25, 0.4, 0.5], false, true)?;
    ui.click("Contrast", 0.75)?;
    ui.check("07-contrast", [0.25, 0.4, 0.75], false, true)?;
    ui.click("Expand", 0.5)?;
    ui.permission(false)?;
    ui.check("08-revoked", [0.25, 0.4, 0.75], true, false)?;
    ui.updates()?;
    let settings = ui.cx.open_window(size(px(SETTINGS_WIDTH), px(SETTINGS_HEIGHT)), |window, cx| {
        let view = cx.new(|cx| crate::ui::settings::SettingsView::new(ui.controller.clone(), window, cx));
        cx.new(|cx| Root::new(view, window, cx))
    })?;
    ui.window = settings.into();
    for (label, granted) in [("09-settings-denied", false), ("10-settings-granted", true)] {
        ui.permission(granted)?;
        let visible = find("Grant Access").is_some();
        println!("{label}: Grant Access visible={visible}");
        if images {
            ui.cx.capture_screenshot(ui.window)?.save(out.join(format!("{label}.png")))?;
        }
        for name in ["sync", "hotkeys", "media-keys", "volume-keys", "all-displays", "Grant Access"] {
            if granted && name == "Grant Access" {
                continue;
            }
            let b = find(name).with_context(|| format!("missing {name}"))?;
            ensure!(
                b.left() >= px(0.)
                    && b.top() >= px(0.)
                    && b.right() <= px(SETTINGS_WIDTH)
                    && b.bottom() <= px(SETTINGS_HEIGHT)
                    && b.size.width > px(0.)
                    && b.size.height > px(0.),
                "{name} clipped: {b:?}"
            );
        }
        ensure!(visible != granted, "{label}: unexpected Grant Access visibility");
    }
    let compact_height = px(360.);
    let compact_settings = ui.cx.open_window(size(px(SETTINGS_WIDTH), compact_height), |window, cx| {
        let view = cx.new(|cx| crate::ui::settings::SettingsView::new(ui.controller.clone(), window, cx));
        cx.new(|cx| Root::new(view, window, cx))
    })?;
    ui.window = compact_settings.into();
    ui.permission(false)?;
    let position = at("sync", 0.5)?;
    ui.event(MouseMoveEvent { position, ..Default::default() })?;
    ui.event(ScrollEvent { position, delta: ScrollDelta::Pixels(point(px(0.), px(-500.))), ..Default::default() })?;
    for name in ["Grant Access", "Command line"] {
        let bounds = find(name).with_context(|| format!("missing {name} after scrolling"))?;
        ensure!(
            bounds.top() >= px(0.) && bounds.bottom() <= compact_height,
            "{name} clipped after scrolling: {bounds:?}"
        );
    }
    if images {
        ui.cx.capture_screenshot(ui.window)?.save(out.join("11-settings-scrolled.png"))?;
    }
    Ok(())
}
