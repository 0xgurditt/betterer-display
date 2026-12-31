//! Bridge from native callbacks (any context) into the GPUI main loop.

use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};

use crate::ddc::ReadResult;

pub const KEY_VOLUME_UP: i32 = 0;
pub const KEY_VOLUME_DOWN: i32 = 1;
pub const KEY_BRIGHTNESS_UP: i32 = 2;
pub const KEY_BRIGHTNESS_DOWN: i32 = 3;
pub const KEY_MUTE: i32 = 7;

const MOD_SHIFT: u64 = 1 << 17;
const MOD_OPTION: u64 = 1 << 19;

#[derive(Debug)]
pub enum Event {
    StatusClicked { display: u32, x: f64, y: f64, w: f64, h: f64 },
    Key { key: i32, display: u32, fine: bool },
    Hotkey(i32),
    Reconfigured,
    DdcRead { display: u32, code: u8, result: ReadResult },
    OutsideClick,
    Update(crate::updates::Status),
}

static SENDER: OnceLock<async_channel::Sender<Event>> = OnceLock::new();

pub fn init() -> async_channel::Receiver<Event> {
    let (tx, rx) = async_channel::unbounded();
    let _ = SENDER.set(tx);
    rx
}

pub fn send(event: Event) {
    if let Some(tx) = SENDER.get() {
        let _ = tx.try_send(event);
    }
}

/// Which displays the media keys should be intercepted for. Kept outside
/// GPUI so the event tap can decide synchronously whether to swallow a key.
#[derive(Default, Clone)]
pub struct KeyRouting {
    pub brightness_enabled: bool,
    pub volume_enabled: bool,
    pub all_displays: bool,
    /// Displays whose brightness we control (DDC or software).
    pub brightness: HashSet<u32>,
    /// Displays with DDC volume.
    pub volume: HashSet<u32>,
}

impl KeyRouting {
    fn consumes(&self, key: i32, display: u32) -> bool {
        match key {
            KEY_BRIGHTNESS_UP | KEY_BRIGHTNESS_DOWN => {
                self.brightness_enabled
                    && if self.all_displays { !self.brightness.is_empty() } else { self.brightness.contains(&display) }
            }
            KEY_VOLUME_UP | KEY_VOLUME_DOWN | KEY_MUTE => {
                self.volume_enabled
                    && if self.all_displays { !self.volume.is_empty() } else { self.volume.contains(&display) }
            }
            _ => false,
        }
    }
}

pub static KEY_ROUTING: Mutex<Option<KeyRouting>> = Mutex::new(None);

pub fn set_key_routing(routing: KeyRouting) {
    *KEY_ROUTING.lock().unwrap() = Some(routing);
}

pub extern "C" fn status_callback(display: u32, x: f64, y: f64, w: f64, h: f64) {
    send(Event::StatusClicked { display, x, y, w, h });
}

pub extern "C" fn key_callback(key: i32, _repeat: bool, flags: u64, display: u32) -> bool {
    let guard = KEY_ROUTING.lock().unwrap();
    let Some(routing) = guard.as_ref() else { return false };
    let consume = routing.consumes(key, display);
    if consume {
        let fine = flags & MOD_SHIFT != 0 && flags & MOD_OPTION != 0;
        send(Event::Key { key, display, fine });
    }
    consume
}

pub extern "C" fn hotkey_callback(id: i32) {
    send(Event::Hotkey(id));
}

pub extern "C" fn reconfiguration_callback(_display: u32, flags: u32, _user: *mut std::ffi::c_void) {
    const BEGIN_CONFIGURATION: u32 = 1;
    if flags & BEGIN_CONFIGURATION == 0 {
        send(Event::Reconfigured);
    }
}

pub extern "C" fn outside_click_callback() {
    send(Event::OutsideClick);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn routing() -> KeyRouting {
        KeyRouting {
            brightness_enabled: true,
            volume_enabled: true,
            brightness: [10, 11].into(),
            volume: [11].into(),
            ..Default::default()
        }
    }

    #[test]
    fn leave_keys_to_macos_when_display_lacks_the_control() {
        let keys = routing();
        assert!(keys.consumes(KEY_BRIGHTNESS_UP, 10));
        assert!(!keys.consumes(KEY_BRIGHTNESS_DOWN, 12));
        assert!(!keys.consumes(KEY_VOLUME_DOWN, 10));
        assert!(!keys.consumes(KEY_MUTE, 10));
        assert!(keys.consumes(KEY_MUTE, 11));
    }

    #[test]
    fn disabling_one_control_does_not_disable_the_other() {
        let mut keys = routing();
        keys.brightness_enabled = false;
        assert!(!keys.consumes(KEY_BRIGHTNESS_DOWN, 11));
        assert!(keys.consumes(KEY_VOLUME_UP, 11));
        keys.brightness_enabled = true;
        keys.volume_enabled = false;
        assert!(keys.consumes(KEY_BRIGHTNESS_DOWN, 11));
        assert!(!keys.consumes(KEY_MUTE, 11));
    }

    #[test]
    fn all_displays_mode_releases_keys_when_last_eligible_monitor_disappears() {
        let mut keys = routing();
        keys.all_displays = true;
        assert!(keys.consumes(KEY_VOLUME_UP, 12));
        keys.volume.clear();
        assert!(!keys.consumes(KEY_VOLUME_UP, 12));
        assert!(keys.consumes(KEY_BRIGHTNESS_UP, 12));
        keys.brightness.clear();
        assert!(!keys.consumes(KEY_BRIGHTNESS_UP, 12));
    }
}
