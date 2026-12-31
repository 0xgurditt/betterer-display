//! GPUI application shell: status item, panel window, settings window and
//! the loop that feeds native events into the controller.

use std::time::{Duration, Instant};

use gpui::{
    Action, ActivationPolicy, AnyWindowHandle, App, AppContext, AsyncApp, Bounds, DisplayId, Entity, Global,
    KeyBinding, TitlebarOptions, WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions, point, px, size,
};
use gpui_component::{Root, Theme};

use crate::cg;
use crate::controller::Controller;
use crate::events::{self, Event};
use crate::ffi;
use crate::ui::panel::{PANEL_WIDTH, Panel};
use crate::ui::settings::{SETTINGS_HEIGHT, SETTINGS_WIDTH, SettingsView};
use crate::updates;

/// A deferred menu command; native menu items dispatch [`RunCommand`] with
/// an index into [`Shell::commands`].
pub type Command = Box<dyn Fn(&mut App)>;

#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = bettererdisplay, no_json)]
pub struct RunCommand {
    pub index: usize,
}

/// Quits the app. Bound to ⌘Q: an accessory (menu bar) app has no main menu,
/// so macOS doesn't provide the shortcut for us.
#[derive(Clone, PartialEq, Debug, Default, Action)]
#[action(namespace = bettererdisplay, no_json)]
pub struct Quit;

pub struct Shell {
    pub controller: Entity<Controller>,
    pub panel: Option<AnyWindowHandle>,
    pub settings_window: Option<AnyWindowHandle>,
    pub panel_closed_at: Option<Instant>,
    pub commands: Vec<Command>,
}

impl Global for Shell {}

pub fn run() {
    let events = events::init();
    gpui_platform::application().with_assets(gpui_kit_assets::AllAssets).run(move |cx: &mut App| {
        gpui_component::init(cx);
        cx.set_activation_policy(ActivationPolicy::Accessory);
        Theme::sync_system_appearance(None, cx);

        let controller = cx.new(Controller::new);
        cx.set_global(Shell {
            controller: controller.clone(),
            panel: None,
            settings_window: None,
            panel_closed_at: None,
            commands: Vec::new(),
        });

        cx.on_action(|action: &RunCommand, cx: &mut App| {
            let commands = std::mem::take(&mut cx.global_mut::<Shell>().commands);
            if let Some(command) = commands.get(action.index) {
                command(cx);
            }
            // Keep the table so a reopened menu can't index stale commands.
            cx.global_mut::<Shell>().commands = commands;
        });

        // Global binding: fires whenever one of our windows (panel or
        // settings) is key, i.e. while the app is active.
        cx.bind_keys([KeyBinding::new("cmd-q", Quit, None)]);
        cx.on_action(|_: &Quit, cx: &mut App| quit(cx));

        let quit_controller = controller.clone();
        cx.on_app_quit(move |cx| {
            quit_controller.update(cx, |c, _| c.shutdown());
            async {}
        })
        .detach();

        cg::register_reconfiguration_callback(events::reconfiguration_callback);
        ffi::install_status_item(events::status_callback);
        updates::start();

        if std::env::var_os("BD_OPEN_PANEL").is_some() {
            // Development aid: open the panel without clicking the status item.
            let display = cg::main_display();
            let width = cg::facts(display).bounds.size.width;
            events::send(Event::StatusClicked { display, x: width - 300.0, y: 0.0, w: 24.0, h: 24.0 });
        }

        cx.spawn(async move |cx: &mut AsyncApp| {
            while let Ok(event) = events.recv().await {
                cx.update(|cx| dispatch(event, cx));
            }
        })
        .detach();
    });
}

fn dispatch(event: Event, cx: &mut App) {
    match event {
        Event::StatusClicked { display, x, y, w, h } => toggle_panel(display, x, y, w, h, cx),
        Event::OutsideClick => close_panel(cx),
        Event::Update(status) => {
            cx.set_global(status);
            cx.refresh_windows();
        }
        other => {
            let controller = cx.global::<Shell>().controller.clone();
            controller.update(cx, |c, cx| c.handle_event(other, cx));
        }
    }
}

pub fn close_panel(cx: &mut App) {
    let shell = cx.global_mut::<Shell>();
    if let Some(handle) = shell.panel.take() {
        shell.panel_closed_at = Some(Instant::now());
        ffi::stop_outside_click_monitor();
        // Deferred: this often runs while the panel window itself is updating.
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, _| window.remove_window());
        });
    }
}

fn toggle_panel(display: u32, x: f64, y: f64, w: f64, h: f64, cx: &mut App) {
    if cx.global::<Shell>().panel.is_some() {
        close_panel(cx);
        return;
    }
    // The click that deactivated (and closed) the panel shouldn't reopen it.
    if cx.global::<Shell>().panel_closed_at.is_some_and(|t| t.elapsed() < Duration::from_millis(300)) {
        return;
    }

    let screen = cg::facts(display).bounds.size;
    let top = y + h + 6.0;
    let max_height = (screen.height - top - 16.0).max(240.0);
    let width = PANEL_WIDTH as f64;
    let left = (x + w / 2.0 - width / 2.0).clamp(8.0, (screen.width - width - 8.0).max(8.0));
    let bounds = Bounds::new(point(px(left as f32), px(top as f32)), size(px(width as f32), px(420.0)));

    let controller = cx.global::<Shell>().controller.clone();
    controller.update(cx, |c, cx| c.refresh_values(cx));
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: None,
        focus: true,
        show: true,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        display_id: Some(DisplayId::new(display as u64)),
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    };
    let handle = cx.open_window(options, |window, cx| {
        let panel = cx.new(|cx| Panel::new(controller, max_height as f32, window, cx));
        cx.new(|cx| Root::new(panel, window, cx))
    });
    match handle {
        Ok(handle) => {
            cx.global_mut::<Shell>().panel = Some(handle.into());
            ffi::start_outside_click_monitor(events::outside_click_callback);
            cx.activate(true);
        }
        Err(err) => eprintln!("failed to open panel: {err:#}"),
    }
}

pub fn open_settings(cx: &mut App) {
    close_panel(cx);
    if let Some(handle) = cx.global::<Shell>().settings_window
        && handle.update(cx, |_, window, _| window.activate_window()).is_ok()
    {
        cx.activate(true);
        return;
    }
    let controller = cx.global::<Shell>().controller.clone();
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::centered(None, size(px(SETTINGS_WIDTH), px(SETTINGS_HEIGHT)), cx)),
        titlebar: Some(TitlebarOptions {
            title: Some("BettererDisplay Settings".into()),
            appears_transparent: true,
            ..Default::default()
        }),
        window_background: WindowBackgroundAppearance::Transparent,
        focus: true,
        show: true,
        kind: WindowKind::Normal,
        is_resizable: false,
        ..Default::default()
    };
    let handle = cx.open_window(options, |window, cx| {
        let view = cx.new(|cx| SettingsView::new(controller, window, cx));
        cx.new(|cx| Root::new(view, window, cx))
    });
    if let Ok(handle) = handle {
        cx.global_mut::<Shell>().settings_window = Some(handle.into());
        cx.activate(true);
    }
}

pub fn quit(cx: &mut App) {
    let controller = cx.global::<Shell>().controller.clone();
    controller.update(cx, |c, _| c.shutdown());
    cx.quit();
}
