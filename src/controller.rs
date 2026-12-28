//! Application state and every display action. Lives in a GPUI entity on
//! the main thread; native callbacks reach it through `events::Event`.

use std::collections::HashMap;
use std::time::Duration;

use gpui::{Context, Task};

use crate::cg::{self, DisplayFacts, Mode};
use crate::ddc::{self, ReadResult, vcp};
use crate::edid::Edid;
use crate::events::{self, Event, KeyRouting};
use crate::ffi::{self, OsdKind};
use crate::media_keys::{MediaKeys, PermissionPoll};
use crate::settings::{DisabledDisplay, ModeSpec, Preset, PresetDisplay, Settings, VirtualConfig};
use crate::virtual_display::{self, VirtualScreen};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Builtin,
    External,
    Virtual,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrightnessSource {
    /// DisplayServices (built-in and Apple displays).
    Native,
    /// DDC/CI hardware brightness.
    Ddc,
    /// Gamma-table dimming.
    Software,
    None,
}

#[derive(Clone)]
pub struct DisplayState {
    pub id: u32,
    pub name: String,
    pub kind: Kind,
    pub facts: DisplayFacts,
    pub key: String,
    /// Modes offered in the resolution menu (from the HiDPI helper when active).
    pub modes: Vec<Mode>,
    pub current: Option<Mode>,
    pub source: BrightnessSource,
    pub brightness: f32,
    /// The app applied a black gamma table at DDC brightness zero.
    ddc_blackout: bool,
    pub contrast: Option<f32>,
    pub volume: Option<f32>,
    pub muted: Option<bool>,
    pub input: Option<u16>,
    pub ddc_max: HashMap<u8, u16>,
    pub ddc_handle: Option<u64>,
    pub rotation: Option<i32>,
    pub hdr: Option<bool>,
    /// File path of the current ColorSync profile.
    pub color_profile: Option<String>,
    pub edid: Option<Edid>,
    /// Virtual display this physical display mirrors to get HiDPI modes.
    pub hidpi_helper: Option<u32>,
    /// Standalone virtual screen config id.
    pub virtual_config: Option<u32>,
    /// Internal helper displays are not shown.
    pub hidden: bool,
    /// DDC brightness answered at least once.
    pub ddc_confirmed: bool,
}

fn can_disconnect(displays: &[DisplayState], id: u32) -> bool {
    displays.iter().any(|d| d.id != id && d.facts.mirror_of.is_none() && d.kind != Kind::Virtual)
}

fn reconnect_display(disabled: &mut Vec<DisabledDisplay>, id: u32, enable: impl FnOnce(u32, bool) -> bool) -> bool {
    if !enable(id, true) {
        return false;
    }
    disabled.retain(|d| d.id != id);
    true
}

fn preset_displays(displays: &[DisplayState]) -> Vec<PresetDisplay> {
    displays
        .iter()
        .filter(|d| !d.hidden && d.kind != Kind::Virtual)
        .map(|d| PresetDisplay {
            key: d.key.clone(),
            name: d.name.clone(),
            mode: d.current.as_ref().map(|m| ModeSpec {
                width: m.width,
                height: m.height,
                hidpi: m.hidpi(),
                refresh: m.refresh_hz(),
            }),
            brightness: (d.source != BrightnessSource::None).then_some(d.brightness),
            contrast: d.contrast,
            main: d.facts.main,
        })
        .collect()
}

fn preset_target<'a>(displays: &'a [DisplayState], entry: &PresetDisplay) -> Option<&'a DisplayState> {
    displays.iter().find(|d| d.key == entry.key && !d.hidden)
}

impl DisplayState {
    fn new(facts: DisplayFacts, kind: Kind, name: String, key: String) -> Self {
        Self {
            id: facts.id,
            name,
            kind,
            facts,
            key,
            modes: Vec::new(),
            current: None,
            source: BrightnessSource::None,
            brightness: 1.0,
            ddc_blackout: false,
            contrast: None,
            volume: None,
            muted: None,
            input: None,
            ddc_max: HashMap::new(),
            ddc_handle: None,
            rotation: None,
            hdr: None,
            color_profile: None,
            edid: None,
            hidpi_helper: None,
            virtual_config: None,
            hidden: false,
            ddc_confirmed: false,
        }
    }

    fn ddc_level(&mut self, value: f32, blackout: impl FnOnce() -> bool, restore: impl FnOnce() -> bool) -> u16 {
        if value == 0.0 && !self.ddc_blackout {
            self.ddc_blackout = blackout();
        } else if value > 0.0 && self.ddc_blackout && restore() {
            self.ddc_blackout = false;
        }
        let max = self.ddc_max.get(&vcp::BRIGHTNESS).copied().unwrap_or(100);
        (value * max as f32).round() as u16
    }

    fn apply_read(
        &mut self,
        code: u8,
        result: ReadResult,
        software_brightness: f32,
        restore_gamma: impl FnOnce() -> bool,
    ) {
        let fraction = |cur: u16, max: u16| if max == 0 { 0.0 } else { cur as f32 / max as f32 };
        match (code, result) {
            (vcp::BRIGHTNESS, ReadResult::Value(cur, max)) => {
                self.ddc_max.insert(code, max);
                if !self.ddc_blackout {
                    self.brightness = fraction(cur, max);
                }
                self.source = BrightnessSource::Ddc;
                self.ddc_confirmed = true;
            }
            (vcp::BRIGHTNESS, _) if !self.ddc_confirmed => {
                // Monitor ignores DDC brightness: fall back to gamma dimming.
                if self.ddc_blackout && restore_gamma() {
                    self.ddc_blackout = false;
                }
                self.source = BrightnessSource::Software;
                self.brightness = software_brightness;
            }
            (vcp::CONTRAST, ReadResult::Value(cur, max)) => {
                self.ddc_max.insert(code, max);
                self.contrast = Some(fraction(cur, max));
            }
            (vcp::VOLUME, ReadResult::Value(cur, max)) => {
                self.ddc_max.insert(code, max);
                self.volume = Some(fraction(cur, max));
            }
            (vcp::MUTE, ReadResult::Value(cur, _)) => self.muted = Some(cur == 1),
            (vcp::INPUT_SOURCE, ReadResult::Value(cur, _)) => self.input = Some(cur),
            _ => {}
        }
    }

    /// Display whose mode the resolution menu changes.
    pub fn mode_target(&self) -> u32 {
        self.hidpi_helper.unwrap_or(self.id)
    }

    pub fn has_ddc(&self) -> bool {
        self.ddc_handle.is_some()
    }

    pub fn subtitle(&self) -> String {
        let mut parts = Vec::new();
        if let Some(m) = &self.current {
            parts.push(format!("{} × {}", m.width, m.height));
            if m.hidpi() {
                parts.push("HiDPI".into());
            }
            if m.refresh > 0.0 {
                parts.push(format!("{} Hz", m.refresh_hz()));
            }
        }
        if self.facts.main {
            parts.push("Main".into());
        }
        parts.join(" · ")
    }
}

pub struct Controller {
    pub displays: Vec<DisplayState>,
    pub settings: Settings,
    pub media_keys: MediaKeys,
    accessibility: bool,
    #[cfg(feature = "verify-ui")]
    pub simulated_prompts: Option<usize>,
    pub login_item: bool,
    workers: HashMap<u32, (u64, ddc::Worker)>,
    virtuals: HashMap<u32, VirtualScreen>,
    hidpi_helpers: HashMap<String, VirtualScreen>,
    last_builtin_brightness: Option<f32>,
    refresh_task: Option<Task<()>>,
    save_task: Option<Task<()>>,
    _tick: Option<Task<()>>,
}

fn display_key(f: &DisplayFacts) -> String {
    format!("{:04x}-{:04x}-{:08x}", f.vendor, f.model, f.serial)
}

fn key_serial(key: &str) -> u32 {
    key.bytes().fold(0x811C_9DC5u32, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193))
}

impl Controller {
    fn empty(settings: Settings, accessibility: bool, login_item: bool) -> Self {
        Self {
            displays: Vec::new(),
            settings,
            media_keys: MediaKeys::Disabled,
            accessibility,
            #[cfg(feature = "verify-ui")]
            simulated_prompts: None,
            login_item,
            workers: HashMap::new(),
            virtuals: HashMap::new(),
            hidpi_helpers: HashMap::new(),
            last_builtin_brightness: None,
            refresh_task: None,
            save_task: None,
            _tick: None,
        }
    }

    #[cfg(feature = "verify-ui")]
    pub fn verification_fixture() -> Self {
        let mut c = Self::empty(Settings::default(), false, false);
        // No DDC workers, native hooks, refresh loop, or saved settings.
        let mut display =
            DisplayState::new(DisplayFacts::default(), Kind::External, "Test display".into(), "fixture".into());
        display.source = BrightnessSource::Ddc;
        display.brightness = 0.4;
        display.volume = Some(0.3);
        display.contrast = Some(0.5);
        c.displays.push(display);
        c.simulated_prompts = Some(0);
        c
    }

    /// Read the current session without restoring gamma, virtual displays or saved modes.
    pub fn live_snapshot() -> Self {
        let mut controller =
            Self::empty(Settings::load(), ffi::accessibility_trusted(false), ffi::login_item_enabled());
        for id in cg::online_displays() {
            let facts = cg::facts(id);
            let kind = if facts.builtin {
                Kind::Builtin
            } else if facts.vendor == virtual_display::VENDOR {
                Kind::Virtual
            } else {
                Kind::External
            };
            let key = display_key(&facts);
            controller.displays.push(DisplayState::new(facts, kind, format!("Display {id}"), key));
        }
        // This process never installs key routing, so the tap passes every event through.
        controller.refresh_media_keys();
        controller
    }

    pub fn new(cx: &mut Context<Self>) -> Self {
        let mut settings = Settings::load();
        // Displays disabled in an earlier session that are back online were
        // re-enabled by macOS (replug or reboot).
        let online = cg::online_displays();
        settings.disabled.retain(|d| !online.contains(&d.id));

        let trusted = settings.media_keys_enabled() && ffi::accessibility_trusted(false);
        let mut controller = Self::empty(settings, trusted, ffi::login_item_enabled());

        for config in controller.settings.virtual_screens.clone() {
            if config.enabled {
                controller.start_virtual(&config);
            }
        }
        controller.refresh(cx);
        controller.apply_input_settings();
        let mut poll = PermissionPoll::new(controller.accessibility);
        controller._tick = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(700)).await;
                let Ok(enabled) = this.read_with(cx, |c, _| c.settings.media_keys_enabled()) else { break };
                let permission = if enabled {
                    let local = ffi::accessibility_trusted(false);
                    let fresh = if poll.needs_fresh_read(ffi::privacy_changed()) {
                        cx.background_executor().spawn(async { crate::media_keys::fresh_access() }).await
                    } else {
                        None
                    };
                    poll.resolve(local, fresh)
                } else {
                    poll = PermissionPoll::new(false);
                    None
                };
                if this.update(cx, |c, cx| c.tick(permission, cx)).is_err() {
                    break;
                }
            }
        }));
        controller
    }

    // ----- Events ---------------------------------------------------------

    pub fn handle_event(&mut self, event: Event, cx: &mut Context<Self>) {
        match event {
            Event::Reconfigured => self.schedule_refresh(cx),
            Event::DdcRead { display, code, result } => self.on_ddc_read(display, code, result, cx),
            Event::Key { key, display, fine } => self.on_media_key(key, display, fine, cx),
            Event::Hotkey(id) => self.on_hotkey(id, cx),
            Event::StatusClicked { .. } | Event::OutsideClick => {}
        }
    }

    fn tick(&mut self, permission: Option<bool>, cx: &mut Context<Self>) {
        let mut changed = false;
        let mut builtin_value = None;
        for d in self.displays.iter_mut().filter(|d| d.source == BrightnessSource::Native) {
            if let Some(v) = ffi::native_brightness(d.id) {
                if (v - d.brightness).abs() > 0.004 {
                    d.brightness = v;
                    changed = true;
                }
                if d.kind == Kind::Builtin {
                    builtin_value = Some(v);
                }
            }
        }

        if self.settings.sync_builtin
            && let Some(v) = builtin_value
        {
            let previous = self.last_builtin_brightness.replace(v);
            if previous.is_none_or(|p| (p - v).abs() > 0.004) {
                let targets: Vec<u32> = self
                    .displays
                    .iter()
                    .filter(|d| matches!(d.source, BrightnessSource::Ddc | BrightnessSource::Software))
                    .map(|d| d.id)
                    .collect();
                for id in targets {
                    self.set_brightness(id, v, false, cx);
                }
            }
        }

        if let Some(trusted) = permission {
            self.accessibility = trusted;
        }
        changed |= self.refresh_media_keys();
        if changed {
            cx.notify();
        }
    }

    // ----- Display discovery ---------------------------------------------

    pub fn schedule_refresh(&mut self, cx: &mut Context<Self>) {
        self.refresh_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(350)).await;
            let _ = this.update(cx, |c, cx| c.refresh(cx));
        }));
    }

    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let services = ffi::av_services();
        let ids = cg::online_displays();
        let facts: Vec<DisplayFacts> = ids.iter().map(|id| cg::facts(*id)).collect();
        let helper_ids: HashMap<u32, String> =
            self.hidpi_helpers.iter().map(|(k, v)| (v.display_id, k.clone())).collect();
        let standalone_ids: HashMap<u32, u32> = self.virtuals.iter().map(|(cfg, v)| (v.display_id, *cfg)).collect();
        let physical_externals = facts.iter().filter(|f| !f.builtin && f.vendor != virtual_display::VENDOR).count();

        let mut previous: HashMap<u32, DisplayState> = self.displays.drain(..).map(|d| (d.id, d)).collect();
        let mut displays = Vec::new();

        for f in facts {
            let id = f.id;
            let prev = previous.remove(&id);
            let is_virtual =
                f.vendor == virtual_display::VENDOR || helper_ids.contains_key(&id) || standalone_ids.contains_key(&id);
            let kind = if f.builtin {
                Kind::Builtin
            } else if is_virtual {
                Kind::Virtual
            } else {
                Kind::External
            };
            let key = display_key(&f);

            let ddc_handle = (kind == Kind::External)
                .then(|| {
                    services
                        .iter()
                        .find(|s| s.vendor == f.vendor && s.product == f.model && s.serial == f.serial)
                        .or_else(|| services.iter().find(|s| s.vendor == f.vendor && s.product == f.model))
                        .or_else(|| (services.len() == 1 && physical_externals == 1).then(|| &services[0]))
                        .map(|s| s.handle)
                })
                .flatten();

            let name = ffi::display_name(id)
                .or_else(|| prev.as_ref().map(|p| p.name.clone()))
                .unwrap_or_else(|| format!("Display {id}"));

            let hidpi_helper = self.hidpi_helpers.get(&key).map(|v| v.display_id).filter(|_| kind == Kind::External);
            let mode_target = hidpi_helper.unwrap_or(id);

            let native = kind != Kind::Virtual && ffi::native_brightness_supported(id);
            let mut state = match prev {
                Some(mut p) => {
                    p.facts = f.clone();
                    p.name = name;
                    p.kind = kind;
                    p
                }
                None => DisplayState::new(f.clone(), kind, name, key.clone()),
            };
            state.key = key.clone();
            state.modes = cg::all_modes(mode_target);
            state.current = cg::current_mode(mode_target);
            state.hidpi_helper = hidpi_helper;
            state.virtual_config = standalone_ids.get(&id).copied();
            state.hidden = helper_ids.contains_key(&id);
            if kind != Kind::Virtual {
                state.rotation = ffi::rotation(id);
                state.hdr = ffi::hdr(id);
                state.color_profile = ffi::display_profile(id);
            }

            // Brightness source.
            if native {
                state.source = BrightnessSource::Native;
                state.brightness = ffi::native_brightness(id).unwrap_or(state.brightness);
            } else if let Some(handle) = ddc_handle {
                let fresh_connection = state.ddc_handle != Some(handle);
                state.ddc_handle = Some(handle);
                if fresh_connection || !self.workers.contains_key(&id) {
                    let worker = ddc::Worker::spawn(handle, move |code, result| {
                        events::send(Event::DdcRead { display: id, code, result });
                    });
                    for code in [vcp::BRIGHTNESS, vcp::CONTRAST, vcp::VOLUME, vcp::MUTE, vcp::INPUT_SOURCE] {
                        worker.read(code);
                    }
                    self.workers.insert(id, (handle, worker));
                    if state.source != BrightnessSource::Software {
                        state.source = BrightnessSource::Ddc;
                    }
                    if state.edid.is_none() {
                        state.edid = ffi::av_edid(handle).and_then(|data| Edid::parse(&data));
                    }
                }
            } else if kind == Kind::External {
                state.source = BrightnessSource::Software;
                state.brightness = self.settings.software_brightness.get(&key).copied().unwrap_or(1.0);
            } else {
                state.source = BrightnessSource::None;
            }
            // Reconfiguration can reset the gamma table.
            if state.ddc_blackout {
                if state.source == BrightnessSource::Ddc {
                    ffi::set_gamma_blackout(id);
                } else if ffi::set_gamma_factor(id, 1.0) {
                    state.ddc_blackout = false;
                }
            }
            if state.source == BrightnessSource::Software && state.brightness < 0.999 {
                ffi::set_gamma_factor(id, state.brightness);
            }
            displays.push(state);
        }

        // Workers for displays that went away stop when dropped.
        self.workers.retain(|id, _| displays.iter().any(|d| d.id == *id));

        displays.sort_by_key(|d| {
            let order = match d.kind {
                Kind::Builtin => 1,
                Kind::External => 2,
                Kind::Virtual => 3,
            };
            (!d.facts.main as u8, order, d.id)
        });
        self.displays = displays;

        // Bring up HiDPI helpers for displays that should have one.
        let pending: Vec<u32> = self
            .displays
            .iter()
            .filter(|d| d.kind == Kind::External)
            .filter(|d| self.settings.hidpi_displays.contains(&d.key) && !self.hidpi_helpers.contains_key(&d.key))
            .map(|d| d.id)
            .collect();
        for id in pending {
            self.start_hidpi(id, cx);
        }

        self.update_key_routing();
        cx.notify();
    }

    fn on_ddc_read(&mut self, display: u32, code: u8, result: ReadResult, cx: &mut Context<Self>) {
        let Some(d) = self.displays.iter_mut().find(|d| d.id == display) else { return };
        let software = self.settings.software_brightness.get(&d.key).copied().unwrap_or(1.0);
        d.apply_read(code, result, software, || ffi::set_gamma_factor(display, 1.0));
        self.update_key_routing();
        cx.notify();
    }

    fn update_key_routing(&self) {
        events::set_key_routing(KeyRouting {
            brightness_enabled: self.settings.media_keys,
            volume_enabled: self.settings.volume_keys,
            all_displays: self.settings.keys_all_displays,
            brightness: self
                .displays
                .iter()
                .filter(|d| matches!(d.source, BrightnessSource::Ddc | BrightnessSource::Software))
                .map(|d| d.id)
                .collect(),
            volume: self.displays.iter().filter(|d| d.volume.is_some()).map(|d| d.id).collect(),
        });
    }

    pub fn display(&self, id: u32) -> Option<&DisplayState> {
        self.displays.iter().find(|d| d.id == id)
    }

    fn display_mut(&mut self, id: u32) -> Option<&mut DisplayState> {
        self.displays.iter_mut().find(|d| d.id == id)
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        self.save_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(400)).await;
            let _ = this.update(cx, |c, _| c.settings.save());
        }));
    }

    /// Re-read values that can change outside the app (monitor buttons).
    pub fn refresh_values(&mut self, cx: &mut Context<Self>) {
        for (_, worker) in self.workers.values() {
            for code in [vcp::BRIGHTNESS, vcp::CONTRAST, vcp::VOLUME, vcp::MUTE, vcp::INPUT_SOURCE] {
                worker.read(code);
            }
        }
        for d in self.displays.iter_mut().filter(|d| d.source == BrightnessSource::Native) {
            if let Some(v) = ffi::native_brightness(d.id) {
                d.brightness = v;
            }
        }
        cx.notify();
    }

    // ----- Controls -------------------------------------------------------

    pub fn set_brightness(&mut self, id: u32, value: f32, osd: bool, cx: &mut Context<Self>) {
        let value = value.clamp(0.0, 1.0);
        let Some(d) = self.displays.iter_mut().find(|d| d.id == id) else { return };
        d.brightness = value;
        match d.source {
            BrightnessSource::Native => {
                ffi::set_native_brightness(id, value);
            }
            BrightnessSource::Ddc => {
                let level = d.ddc_level(value, || ffi::set_gamma_blackout(id), || ffi::set_gamma_factor(id, 1.0));
                if let Some((_, worker)) = self.workers.get(&id) {
                    worker.write(vcp::BRIGHTNESS, level);
                }
            }
            BrightnessSource::Software => {
                ffi::set_gamma_factor(id, value);
                let key = d.key.clone();
                self.settings.software_brightness.insert(key, value);
                self.save(cx);
            }
            BrightnessSource::None => return,
        }
        if osd {
            ffi::show_osd(id, OsdKind::Brightness, value);
        }
        cx.notify();
    }

    fn write_ddc_fraction(&mut self, id: u32, code: u8, value: f32) {
        let Some(d) = self.display(id) else { return };
        let max = d.ddc_max.get(&code).copied().unwrap_or(100);
        if let Some((_, worker)) = self.workers.get(&id) {
            worker.write(code, (value.clamp(0.0, 1.0) * max as f32).round() as u16);
        }
    }

    pub fn set_contrast(&mut self, id: u32, value: f32, cx: &mut Context<Self>) {
        if let Some(d) = self.display_mut(id) {
            d.contrast = Some(value.clamp(0.0, 1.0));
        }
        self.write_ddc_fraction(id, vcp::CONTRAST, value);
        cx.notify();
    }

    pub fn set_volume(&mut self, id: u32, value: f32, osd: bool, cx: &mut Context<Self>) {
        let value = value.clamp(0.0, 1.0);
        let was_muted = self.display(id).and_then(|d| d.muted) == Some(true);
        if let Some(d) = self.display_mut(id) {
            d.volume = Some(value);
        }
        self.write_ddc_fraction(id, vcp::VOLUME, value);
        if was_muted {
            self.set_muted(id, false, false, cx);
        }
        if osd {
            ffi::show_osd(id, OsdKind::Volume, value);
        }
        cx.notify();
    }

    pub fn set_muted(&mut self, id: u32, muted: bool, osd: bool, cx: &mut Context<Self>) {
        let volume = self.display(id).and_then(|d| d.volume).unwrap_or(0.0);
        if let Some(d) = self.display_mut(id) {
            d.muted = Some(muted);
        }
        if let Some((_, worker)) = self.workers.get(&id) {
            worker.write(vcp::MUTE, if muted { 1 } else { 2 });
        }
        if osd {
            if muted {
                ffi::show_osd(id, OsdKind::Muted, 0.0);
            } else {
                ffi::show_osd(id, OsdKind::Volume, volume);
            }
        }
        cx.notify();
    }

    pub fn set_input(&mut self, id: u32, input: u16, cx: &mut Context<Self>) {
        if let Some(d) = self.display_mut(id) {
            d.input = Some(input);
        }
        if let Some((_, worker)) = self.workers.get(&id) {
            worker.write(vcp::INPUT_SOURCE, input);
        }
        cx.notify();
    }

    pub fn sleep_monitor(&mut self, id: u32) {
        if let Some((_, worker)) = self.workers.get(&id) {
            worker.write(vcp::POWER_MODE, 0x04);
        }
    }

    fn on_media_key(&mut self, key: i32, display: u32, fine: bool, cx: &mut Context<Self>) {
        let step = if fine { 1.0 / 64.0 } else { 1.0 / 16.0 };
        let all = self.settings.keys_all_displays;
        match key {
            events::KEY_BRIGHTNESS_UP | events::KEY_BRIGHTNESS_DOWN => {
                let delta = if key == events::KEY_BRIGHTNESS_UP { step } else { -step };
                let targets: Vec<(u32, f32)> = self
                    .displays
                    .iter()
                    .filter(|d| d.source != BrightnessSource::None && !d.hidden)
                    .filter(|d| if all { true } else { d.id == display })
                    .map(|d| (d.id, d.brightness))
                    .collect();
                for (id, current) in targets {
                    self.set_brightness(id, current + delta, true, cx);
                }
            }
            events::KEY_VOLUME_UP | events::KEY_VOLUME_DOWN => {
                let delta = if key == events::KEY_VOLUME_UP { step } else { -step };
                let targets: Vec<(u32, f32)> = self
                    .displays
                    .iter()
                    .filter(|d| all || d.id == display)
                    .filter_map(|d| d.volume.map(|v| (d.id, v)))
                    .collect();
                for (id, current) in targets {
                    self.set_volume(id, current + delta, true, cx);
                }
            }
            events::KEY_MUTE => {
                let targets: Vec<(u32, bool)> = self
                    .displays
                    .iter()
                    .filter(|d| (all || d.id == display) && d.volume.is_some())
                    .map(|d| (d.id, d.muted.unwrap_or(false)))
                    .collect();
                for (id, muted) in targets {
                    self.set_muted(id, !muted, true, cx);
                }
            }
            _ => {}
        }
    }

    fn on_hotkey(&mut self, id: i32, cx: &mut Context<Self>) {
        match id {
            HOTKEY_BRIGHTNESS_UP | HOTKEY_BRIGHTNESS_DOWN => {
                let display = ffi::display_under_cursor();
                let delta = if id == HOTKEY_BRIGHTNESS_UP { 1.0 / 16.0 } else { -1.0 / 16.0 };
                if let Some(current) = self.display(display).map(|d| d.brightness) {
                    self.set_brightness(display, current + delta, true, cx);
                }
            }
            n if (HOTKEY_PRESET_BASE..HOTKEY_PRESET_BASE + 9).contains(&n) => {
                self.apply_preset((n - HOTKEY_PRESET_BASE) as usize, cx);
            }
            _ => {}
        }
    }

    // ----- Configuration --------------------------------------------------

    pub fn set_mode(&mut self, id: u32, mode: &Mode, cx: &mut Context<Self>) {
        let target = self.display(id).map(|d| d.mode_target()).unwrap_or(id);
        if let Err(err) = cg::set_mode(target, mode) {
            eprintln!("set mode failed: {err:#}");
        }
        self.schedule_refresh(cx);
    }

    pub fn set_main(&mut self, id: u32, cx: &mut Context<Self>) {
        let target = self.display(id).map(|d| d.mode_target()).unwrap_or(id);
        if let Err(err) = cg::set_main(target) {
            eprintln!("set main failed: {err:#}");
        }
        self.schedule_refresh(cx);
    }

    pub fn set_mirror(&mut self, id: u32, master: Option<u32>, cx: &mut Context<Self>) {
        if let Err(err) = cg::set_mirror(id, master) {
            eprintln!("mirror failed: {err:#}");
        }
        self.schedule_refresh(cx);
    }

    pub fn set_rotation(&mut self, id: u32, degrees: i32, cx: &mut Context<Self>) {
        ffi::set_rotation(id, degrees);
        self.schedule_refresh(cx);
    }

    pub fn set_hdr(&mut self, id: u32, enabled: bool, cx: &mut Context<Self>) {
        ffi::set_hdr(id, enabled);
        self.schedule_refresh(cx);
    }

    pub fn set_color_profile(&mut self, id: u32, path: &str, cx: &mut Context<Self>) {
        if ffi::set_display_profile(id, path) {
            if let Some(d) = self.displays.iter_mut().find(|d| d.id == id) {
                d.color_profile = Some(path.to_string());
            }
            cx.notify();
        }
        self.schedule_refresh(cx);
    }

    pub fn can_disconnect(&self, id: u32) -> bool {
        can_disconnect(&self.displays, id)
    }

    pub fn disconnect(&mut self, id: u32, cx: &mut Context<Self>) {
        if !self.can_disconnect(id) {
            return;
        }
        let name = self.display(id).map(|d| d.name.clone()).unwrap_or_default();
        if ffi::set_display_enabled(id, false) {
            self.settings.disabled.retain(|d| d.id != id);
            self.settings.disabled.push(DisabledDisplay { id, name });
            self.save(cx);
        }
        self.schedule_refresh(cx);
    }

    pub fn reconnect(&mut self, id: u32, cx: &mut Context<Self>) {
        if reconnect_display(&mut self.settings.disabled, id, ffi::set_display_enabled) {
            self.save(cx);
        }
        self.schedule_refresh(cx);
    }

    pub fn open_pip(&self, id: u32) {
        ffi::open_pip(id);
    }

    // ----- HiDPI ------------------------------------------------------------

    pub fn hidpi_enabled(&self, id: u32) -> bool {
        self.display(id).is_some_and(|d| self.settings.hidpi_displays.contains(&d.key))
    }

    pub fn set_hidpi(&mut self, id: u32, enabled: bool, cx: &mut Context<Self>) {
        let Some(key) = self.display(id).map(|d| d.key.clone()) else { return };
        self.settings.hidpi_displays.retain(|k| *k != key);
        if enabled {
            self.settings.hidpi_displays.push(key);
            self.start_hidpi(id, cx);
        } else {
            self.stop_hidpi(&key, cx);
        }
        self.save(cx);
    }

    fn start_hidpi(&mut self, id: u32, cx: &mut Context<Self>) {
        let Some(d) = self.display(id) else { return };
        if self.hidpi_helpers.contains_key(&d.key) {
            return;
        }
        let modes = cg::all_modes(id);
        let Some(native) =
            modes.iter().filter(|m| !m.hidpi()).max_by_key(|m| (m.native, m.pixel_width * m.pixel_height)).cloned()
        else {
            return;
        };
        let current = d.current.clone();
        let refresh = current.as_ref().map(|m| m.refresh).filter(|r| *r > 0.0).unwrap_or(60.0);
        let size_mm = if d.facts.size_mm.width > 0.0 {
            (d.facts.size_mm.width, d.facts.size_mm.height)
        } else {
            virtual_display::size_mm(native.pixel_width, native.pixel_height)
        };
        let Some(helper) = virtual_display::create(
            &format!("{} (HiDPI)", d.name),
            native.pixel_width,
            native.pixel_height,
            true,
            refresh,
            virtual_display::PRODUCT_HIDPI,
            key_serial(&d.key),
            size_mm,
        ) else {
            eprintln!("could not create HiDPI helper for {}", d.name);
            return;
        };
        let helper_id = helper.display_id;
        let want_width = current.map(|m| m.width).unwrap_or(native.pixel_width / 2);
        self.hidpi_helpers.insert(d.key.clone(), helper);

        cx.spawn(async move |this, cx| {
            // Give the window server time to bring the virtual display online.
            cx.background_executor().timer(Duration::from_millis(1200)).await;
            let _ = this.update(cx, |c, cx| {
                if let Err(err) = cg::mirror_into(id, helper_id) {
                    eprintln!("HiDPI mirror failed: {err:#}");
                }
                let modes = cg::all_modes(helper_id);
                let best =
                    modes.iter().filter(|m| m.hidpi()).min_by_key(|m| (m.width as i64 - want_width as i64).abs());
                if let Some(mode) = best {
                    let _ = cg::set_mode(helper_id, mode);
                }
                c.schedule_refresh(cx);
            });
        })
        .detach();
    }

    fn stop_hidpi(&mut self, key: &str, cx: &mut Context<Self>) {
        if let Some(helper) = self.hidpi_helpers.remove(key) {
            let physical: Vec<u32> =
                self.displays.iter().filter(|d| d.key == key && d.kind == Kind::External).map(|d| d.id).collect();
            for id in physical {
                let _ = cg::set_mirror(id, None);
            }
            drop(helper);
        }
        self.schedule_refresh(cx);
    }

    // ----- Virtual screens --------------------------------------------------

    fn start_virtual(&mut self, config: &VirtualConfig) {
        if self.virtuals.contains_key(&config.id) {
            return;
        }
        match virtual_display::create(
            &config.name,
            config.width,
            config.height,
            config.hidpi,
            config.refresh,
            virtual_display::PRODUCT_STANDALONE,
            config.id,
            virtual_display::size_mm(config.width, config.height),
        ) {
            Some(screen) => {
                self.virtuals.insert(config.id, screen);
            }
            None => eprintln!("could not create virtual screen {}", config.name),
        }
    }

    pub fn add_virtual(&mut self, width: u32, height: u32, hidpi: bool, cx: &mut Context<Self>) {
        let id = self.settings.next_virtual_id.max(1);
        self.settings.next_virtual_id = id + 1;
        let config = VirtualConfig {
            id,
            name: format!("Virtual {width}×{height}"),
            width,
            height,
            hidpi,
            refresh: 60.0,
            enabled: true,
        };
        self.start_virtual(&config);
        self.settings.virtual_screens.push(config);
        self.save(cx);
        self.schedule_refresh(cx);
    }

    pub fn set_virtual_enabled(&mut self, config_id: u32, enabled: bool, cx: &mut Context<Self>) {
        let Some(config) = self.settings.virtual_screens.iter_mut().find(|c| c.id == config_id) else { return };
        config.enabled = enabled;
        let config = config.clone();
        if enabled {
            self.start_virtual(&config);
        } else {
            self.virtuals.remove(&config_id);
        }
        self.save(cx);
        self.schedule_refresh(cx);
    }

    pub fn remove_virtual(&mut self, config_id: u32, cx: &mut Context<Self>) {
        self.virtuals.remove(&config_id);
        self.settings.virtual_screens.retain(|c| c.id != config_id);
        self.save(cx);
        self.schedule_refresh(cx);
    }

    pub fn virtual_running(&self, config_id: u32) -> bool {
        self.virtuals.contains_key(&config_id)
    }

    // ----- Presets ----------------------------------------------------------

    pub fn save_preset(&mut self, cx: &mut Context<Self>) {
        let displays = preset_displays(&self.displays);
        let name = format!("Preset {}", self.settings.presets.len() + 1);
        self.settings.presets.push(Preset { name, displays });
        self.save(cx);
        cx.notify();
    }

    pub fn apply_preset(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(preset) = self.settings.presets.get(index).cloned() else { return };
        let mut main = None;
        for entry in &preset.displays {
            let Some(d) = preset_target(&self.displays, entry) else { continue };
            let id = d.id;
            if let Some(spec) = &entry.mode {
                let mode = d
                    .modes
                    .iter()
                    .find(|m| {
                        m.width == spec.width
                            && m.height == spec.height
                            && m.hidpi() == spec.hidpi
                            && m.refresh_hz() == spec.refresh
                    })
                    .cloned();
                let unchanged = d.current.as_ref().zip(mode.as_ref()).is_some_and(|(c, m)| c.same_mode(m));
                if let (Some(mode), false) = (mode, unchanged) {
                    let _ = cg::set_mode(d.mode_target(), &mode);
                }
            }
            if let Some(b) = entry.brightness {
                self.set_brightness(id, b, false, cx);
            }
            if let Some(c) = entry.contrast {
                self.set_contrast(id, c, cx);
            }
            if entry.main {
                main = Some(id);
            }
        }
        if let Some(id) = main.filter(|id| self.display(*id).is_some_and(|d| !d.facts.main)) {
            self.set_main(id, cx);
        }
        self.schedule_refresh(cx);
    }

    pub fn delete_preset(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.settings.presets.len() {
            self.settings.presets.remove(index);
            self.save(cx);
            cx.notify();
        }
    }

    // ----- Settings ----------------------------------------------------------

    pub fn update_settings(&mut self, f: impl FnOnce(&mut Settings), cx: &mut Context<Self>) {
        let was_enabled = self.settings.media_keys_enabled();
        f(&mut self.settings);
        let enabled = self.settings.media_keys_enabled();
        let opted_in = enabled && !was_enabled;
        #[cfg(feature = "verify-ui")]
        if let Some(prompts) = &mut self.simulated_prompts {
            if opted_in && !self.accessibility {
                *prompts += 1;
            }
            self.refresh_media_keys();
            cx.notify();
            return;
        }
        if opted_in {
            // macOS only prompts when access is missing. Settings provides a retry after denial.
            self.accessibility = ffi::accessibility_trusted(true);
        }
        self.apply_input_settings();
        self.update_key_routing();
        self.save(cx);
        cx.notify();
    }

    #[cfg(feature = "verify-ui")]
    pub fn simulate_access(&mut self, trusted: bool) {
        self.accessibility = trusted;
        self.refresh_media_keys();
    }

    fn refresh_media_keys(&mut self) -> bool {
        #[cfg(feature = "verify-ui")]
        if self.simulated_prompts.is_some() {
            return self.media_keys.refresh(self.settings.media_keys_enabled(), self.accessibility, || true, || {});
        }
        self.media_keys.refresh(
            self.settings.media_keys_enabled(),
            self.accessibility,
            || ffi::start_media_keys(events::key_callback),
            ffi::stop_media_keys,
        )
    }

    fn apply_input_settings(&mut self) {
        self.refresh_media_keys();
        ffi::clear_hotkeys();
        if self.settings.hotkeys {
            const CTRL_OPT_CMD: u32 = 0x1000 | 0x0800 | 0x0100;
            ffi::register_hotkey(HOTKEY_BRIGHTNESS_UP, 0x7E, CTRL_OPT_CMD, events::hotkey_callback);
            ffi::register_hotkey(HOTKEY_BRIGHTNESS_DOWN, 0x7D, CTRL_OPT_CMD, events::hotkey_callback);
            const DIGITS: [u32; 9] = [0x12, 0x13, 0x14, 0x15, 0x17, 0x16, 0x1A, 0x1C, 0x19];
            for (i, code) in DIGITS.iter().enumerate() {
                ffi::register_hotkey(HOTKEY_PRESET_BASE + i as i32, *code, CTRL_OPT_CMD, events::hotkey_callback);
            }
        }
    }

    pub fn request_accessibility(&mut self, cx: &mut Context<Self>) {
        // The prompt is asynchronous and may be suppressed after a denial.
        // Open the pane as well so a repeat click always leads somewhere.
        ffi::accessibility_trusted(true);
        cx.open_url("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility");
    }

    pub fn set_login_item(&mut self, enabled: bool, cx: &mut Context<Self>) {
        ffi::set_login_item(enabled);
        self.login_item = ffi::login_item_enabled();
        cx.notify();
    }

    /// Restore gamma tables and tear down virtual displays before quitting.
    pub fn shutdown(&mut self) {
        for d in &self.displays {
            if d.source == BrightnessSource::Software || d.ddc_blackout {
                ffi::set_gamma_factor(d.id, 1.0);
            }
        }
        for key in self.hidpi_helpers.keys().cloned().collect::<Vec<_>>() {
            for d in self.displays.iter().filter(|d| d.key == key && d.kind == Kind::External) {
                let _ = cg::set_mirror(d.id, None);
            }
        }
        self.hidpi_helpers.clear();
        self.virtuals.clear();
        self.settings.save();
    }
}

pub const HOTKEY_BRIGHTNESS_UP: i32 = 1;
pub const HOTKEY_BRIGHTNESS_DOWN: i32 = 2;
pub const HOTKEY_PRESET_BASE: i32 = 11;

#[cfg(test)]
mod tests;
