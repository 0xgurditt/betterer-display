//! Raw bindings to `native/bridge.m` plus small safe wrappers.

use std::ffi::{CStr, CString, c_char};

#[repr(C)]
#[derive(Clone, Copy)]
pub struct AvServiceInfo {
    pub handle: u64,
    pub vendor: u32,
    pub product: u32,
    pub serial: u32,
    pub name: [c_char; 64],
    pub alnum_serial: [c_char; 32],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BdSize {
    pub width: u32,
    pub height: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ColorProfileInfo {
    pub name: [c_char; 128],
    pub path: [c_char; 1024],
}

pub type StatusCallback = extern "C" fn(display: u32, x: f64, y: f64, w: f64, h: f64);
pub type KeyCallback = extern "C" fn(key: i32, is_repeat: bool, flags: u64, display: u32) -> bool;
pub type HotkeyCallback = extern "C" fn(id: i32);

unsafe extern "C" {
    fn bd_av_services_refresh(out: *mut AvServiceInfo, max: i32) -> i32;
    fn bd_av_write_i2c(handle: u64, chip: u32, offset: u32, buf: *const u8, len: u32) -> bool;
    fn bd_av_read_i2c(handle: u64, chip: u32, offset: u32, buf: *mut u8, len: u32) -> bool;
    fn bd_av_copy_edid(handle: u64, buf: *mut u8, max: i32) -> i32;

    fn bd_ds_can_change(display: u32) -> bool;
    fn bd_ds_get(display: u32, value: *mut f32) -> bool;
    fn bd_ds_set(display: u32, value: f32) -> bool;

    fn bd_gamma_set_factor(display: u32, factor: f32) -> bool;

    fn bd_set_display_enabled(display: u32, enabled: bool) -> bool;
    fn bd_can_rotate(display: u32) -> bool;
    fn bd_get_rotation(display: u32) -> i32;
    fn bd_set_rotation(display: u32, degrees: i32) -> bool;
    fn bd_has_hdr(display: u32) -> bool;
    fn bd_get_hdr(display: u32) -> bool;
    fn bd_set_hdr(display: u32, enabled: bool) -> bool;
    fn bd_display_name(display: u32, buf: *mut c_char, max: i32) -> bool;
    fn bd_color_profiles(out: *mut ColorProfileInfo, max: i32) -> i32;
    fn bd_display_profile(display: u32, path: *mut c_char, max: i32) -> bool;
    fn bd_profile_name(path: *const c_char, buf: *mut c_char, max: i32) -> bool;
    fn bd_set_display_profile(display: u32, path: *const c_char) -> bool;

    fn bd_vd_create(
        name: *const c_char,
        max_w: u32,
        max_h: u32,
        mm_w: f64,
        mm_h: f64,
        vendor: u32,
        product: u32,
        serial: u32,
    ) -> u64;
    fn bd_vd_display_id(handle: u64) -> u32;
    fn bd_vd_apply(handle: u64, modes: *const BdSize, count: i32, refresh: f64, hidpi: bool) -> bool;
    fn bd_vd_destroy(handle: u64);

    fn bd_status_item_install(cb: StatusCallback);
    fn bd_media_keys_start(cb: KeyCallback) -> bool;
    fn bd_media_keys_stop();
    fn bd_privacy_changed() -> bool;
    fn bd_accessibility_trusted(prompt: bool) -> bool;
    fn bd_hotkey_register(id: i32, key_code: u32, modifiers: u32, cb: HotkeyCallback) -> bool;
    fn bd_hotkeys_clear();
    fn bd_osd_show(display: u32, kind: i32, value: f32);
    fn bd_login_item_enabled() -> bool;
    fn bd_login_item_set(enabled: bool) -> bool;
    fn bd_pip_open(display: u32);
    fn bd_display_under_cursor() -> u32;
    fn bd_window_apply_glass(ns_view: *mut std::ffi::c_void, corner_radius: f64);
    fn bd_outside_click_monitor_start(cb: extern "C" fn());
    fn bd_outside_click_monitor_stop();
}

fn c_string(buf: &[c_char]) -> String {
    unsafe { CStr::from_ptr(buf.as_ptr()) }.to_string_lossy().into_owned()
}

// ----- DDC transport ---------------------------------------------------------

#[derive(Clone, Debug)]
pub struct AvService {
    pub handle: u64,
    pub vendor: u32,
    pub product: u32,
    pub serial: u32,
    pub name: String,
    pub alnum_serial: String,
}

pub fn av_services() -> Vec<AvService> {
    let mut raw = [AvServiceInfo {
        handle: 0,
        vendor: 0,
        product: 0,
        serial: 0,
        name: [0; 64],
        alnum_serial: [0; 32],
    }; 16];
    let count = unsafe { bd_av_services_refresh(raw.as_mut_ptr(), raw.len() as i32) }.max(0) as usize;
    raw[..count]
        .iter()
        .map(|info| AvService {
            handle: info.handle,
            vendor: info.vendor,
            product: info.product,
            serial: info.serial,
            name: c_string(&info.name),
            alnum_serial: c_string(&info.alnum_serial),
        })
        .collect()
}

pub fn av_write(handle: u64, chip: u32, offset: u32, data: &[u8]) -> bool {
    unsafe { bd_av_write_i2c(handle, chip, offset, data.as_ptr(), data.len() as u32) }
}

pub fn av_read(handle: u64, chip: u32, offset: u32, data: &mut [u8]) -> bool {
    unsafe { bd_av_read_i2c(handle, chip, offset, data.as_mut_ptr(), data.len() as u32) }
}

pub fn av_edid(handle: u64) -> Option<Vec<u8>> {
    let mut buf = vec![0u8; 1024];
    let len = unsafe { bd_av_copy_edid(handle, buf.as_mut_ptr(), buf.len() as i32) };
    (len > 0).then(|| {
        buf.truncate(len as usize);
        buf
    })
}

// ----- Brightness / gamma ----------------------------------------------------

pub fn native_brightness_supported(display: u32) -> bool {
    unsafe { bd_ds_can_change(display) }
}

pub fn native_brightness(display: u32) -> Option<f32> {
    let mut value = 0f32;
    unsafe { bd_ds_get(display, &mut value) }.then_some(value)
}

pub fn set_native_brightness(display: u32, value: f32) -> bool {
    unsafe { bd_ds_set(display, value.clamp(0.0, 1.0)) }
}

pub fn set_gamma_factor(display: u32, factor: f32) -> bool {
    unsafe { bd_gamma_set_factor(display, factor.max(0.05)) }
}

pub fn set_gamma_blackout(display: u32) -> bool {
    unsafe { bd_gamma_set_factor(display, 0.0) }
}

// ----- Display configuration -------------------------------------------------

pub fn set_display_enabled(display: u32, enabled: bool) -> bool {
    unsafe { bd_set_display_enabled(display, enabled) }
}

pub fn rotation(display: u32) -> Option<i32> {
    unsafe { bd_can_rotate(display).then(|| bd_get_rotation(display)) }
}

pub fn set_rotation(display: u32, degrees: i32) -> bool {
    unsafe { bd_set_rotation(display, degrees) }
}

pub fn hdr(display: u32) -> Option<bool> {
    unsafe { bd_has_hdr(display).then(|| bd_get_hdr(display)) }
}

pub fn set_hdr(display: u32, enabled: bool) -> bool {
    unsafe { bd_set_hdr(display, enabled) }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ColorProfile {
    pub name: String,
    pub path: String,
}

/// Installed display color profiles, sorted by name.
pub fn color_profiles() -> Vec<ColorProfile> {
    let mut raw = vec![ColorProfileInfo { name: [0; 128], path: [0; 1024] }; 128];
    let count = unsafe { bd_color_profiles(raw.as_mut_ptr(), raw.len() as i32) }.max(0) as usize;
    raw[..count]
        .iter()
        .map(|p| ColorProfile { name: c_string(&p.name), path: c_string(&p.path) })
        .collect()
}

/// File path of the display's current color profile.
pub fn display_profile(display: u32) -> Option<String> {
    let mut buf = [0 as c_char; 1024];
    unsafe { bd_display_profile(display, buf.as_mut_ptr(), buf.len() as i32) }.then(|| c_string(&buf))
}

/// Description stored inside the profile file.
pub fn profile_name(path: &str) -> Option<String> {
    let path = CString::new(path).ok()?;
    let mut buf = [0 as c_char; 256];
    unsafe { bd_profile_name(path.as_ptr(), buf.as_mut_ptr(), buf.len() as i32) }.then(|| c_string(&buf))
}

pub fn set_display_profile(display: u32, path: &str) -> bool {
    let Ok(path) = CString::new(path) else { return false };
    unsafe { bd_set_display_profile(display, path.as_ptr()) }
}

pub fn display_name(display: u32) -> Option<String> {
    let mut buf = [0 as c_char; 256];
    unsafe { bd_display_name(display, buf.as_mut_ptr(), buf.len() as i32) }.then(|| c_string(&buf))
}

pub fn display_under_cursor() -> u32 {
    unsafe { bd_display_under_cursor() }
}

// ----- Virtual displays ------------------------------------------------------

pub struct VirtualDisplayHandle(u64);

impl VirtualDisplayHandle {
    #[allow(clippy::too_many_arguments)]
    pub fn create(
        name: &str,
        max_w: u32,
        max_h: u32,
        size_mm: (f64, f64),
        vendor: u32,
        product: u32,
        serial: u32,
    ) -> Option<Self> {
        let name = CString::new(name).ok()?;
        let handle =
            unsafe { bd_vd_create(name.as_ptr(), max_w, max_h, size_mm.0, size_mm.1, vendor, product, serial) };
        (handle != 0).then_some(Self(handle))
    }

    pub fn display_id(&self) -> u32 {
        unsafe { bd_vd_display_id(self.0) }
    }

    pub fn apply(&self, modes: &[BdSize], refresh: f64, hidpi: bool) -> bool {
        unsafe { bd_vd_apply(self.0, modes.as_ptr(), modes.len() as i32, refresh, hidpi) }
    }
}

impl Drop for VirtualDisplayHandle {
    fn drop(&mut self) {
        unsafe { bd_vd_destroy(self.0) }
    }
}

// ----- App shell -------------------------------------------------------------

pub fn install_status_item(cb: StatusCallback) {
    unsafe { bd_status_item_install(cb) }
}

pub fn start_media_keys(cb: KeyCallback) -> bool {
    unsafe { bd_media_keys_start(cb) }
}

pub fn stop_media_keys() {
    unsafe { bd_media_keys_stop() }
}

pub fn privacy_changed() -> bool {
    unsafe { bd_privacy_changed() }
}

pub fn accessibility_trusted(prompt: bool) -> bool {
    unsafe { bd_accessibility_trusted(prompt) }
}

pub fn register_hotkey(id: i32, key_code: u32, modifiers: u32, cb: HotkeyCallback) -> bool {
    unsafe { bd_hotkey_register(id, key_code, modifiers, cb) }
}

pub fn clear_hotkeys() {
    unsafe { bd_hotkeys_clear() }
}

#[derive(Clone, Copy)]
pub enum OsdKind {
    Brightness = 0,
    Volume = 1,
    Muted = 2,
    Contrast = 3,
}

pub fn show_osd(display: u32, kind: OsdKind, value: f32) {
    unsafe { bd_osd_show(display, kind as i32, value) }
}

pub fn login_item_enabled() -> bool {
    unsafe { bd_login_item_enabled() }
}

pub fn set_login_item(enabled: bool) -> bool {
    unsafe { bd_login_item_set(enabled) }
}

pub fn open_pip(display: u32) {
    unsafe { bd_pip_open(display) }
}

// ----- Window chrome -----------------------------------------------------------

/// Adds a Liquid Glass background behind a GPUI window.
pub fn apply_glass(window: &gpui::Window, corner_radius: f64) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    if let Ok(handle) = HasWindowHandle::window_handle(window) {
        if let RawWindowHandle::AppKit(appkit) = handle.as_raw() {
            unsafe { bd_window_apply_glass(appkit.ns_view.as_ptr(), corner_radius) };
        }
    }
}

pub fn start_outside_click_monitor(cb: extern "C" fn()) {
    unsafe { bd_outside_click_monitor_start(cb) }
}

pub fn stop_outside_click_monitor() {
    unsafe { bd_outside_click_monitor_stop() }
}
