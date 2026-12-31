use std::ffi::{CStr, c_char, c_int};
use std::sync::OnceLock;

use crate::events::{self, Event};

#[derive(Debug)]
pub enum Status {
    Unavailable,
    Idle,
    Checking,
    Current,
    Available(String),
    Downloading,
    Installing,
    CheckFailed,
    InstallFailed(String),
}

impl gpui::Global for Status {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Check,
    Install,
}

impl Action {
    pub fn run(self) {
        #[cfg(feature = "verify-ui")]
        if crate::verify::record_update_action(self) {
            return;
        }

        unsafe {
            match self {
                Self::Check => bd_update_check(),
                Self::Install => bd_update_install(),
            }
        }
    }
}

unsafe extern "C" {
    fn bd_installed_version() -> *const c_char;
    fn bd_update_start(callback: extern "C" fn(c_int, *const c_char));
    fn bd_update_check();
    fn bd_update_install();
}

pub fn installed_version() -> &'static str {
    static VERSION: OnceLock<String> = OnceLock::new();
    VERSION.get_or_init(|| unsafe {
        let version = bd_installed_version();
        if version.is_null() {
            env!("CARGO_PKG_VERSION").to_owned()
        } else {
            CStr::from_ptr(version).to_string_lossy().into_owned()
        }
    })
}

pub fn start() {
    unsafe { bd_update_start(report) };
}

extern "C" fn report(status: c_int, version: *const c_char) {
    let version = || {
        if version.is_null() {
            String::new()
        } else {
            unsafe { CStr::from_ptr(version) }.to_string_lossy().into_owned()
        }
    };

    // Values match BDUpdateStatus in native/bridge.h.
    let status = match status {
        0 => Status::Unavailable,
        1 => Status::Idle,
        2 => Status::Checking,
        3 => Status::Current,
        4 => Status::Available(version()),
        5 => Status::Downloading,
        6 => Status::Installing,
        7 => Status::CheckFailed,
        8 => Status::InstallFailed(version()),
        _ => return,
    };
    events::send(Event::Update(status));
}
