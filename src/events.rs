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
    let consume = match key {
        KEY_BRIGHTNESS_UP | KEY_BRIGHTNESS_DOWN => {
            routing.brightness_enabled
                && if routing.all_displays {
                    !routing.brightness.is_empty()
                } else {
                    routing.brightness.contains(&display)
                }
        }
        KEY_VOLUME_UP | KEY_VOLUME_DOWN | KEY_MUTE => {
            routing.volume_enabled
                && if routing.all_displays {
                    !routing.volume.is_empty()
                } else {
                    routing.volume.contains(&display)
                }
        }
        _ => false,
    };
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
