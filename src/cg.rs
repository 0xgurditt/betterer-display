//! Minimal CoreGraphics display bindings (public API only).

use std::ffi::c_void;

use anyhow::{Result, bail};

pub type DisplayId = u32;
type CFTypeRef = *const c_void;
type ModePtr = *mut c_void;
type ConfigRef = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Size {
    pub width: f64,
    pub height: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub origin: Point,
    pub size: Size,
}

pub type ReconfigCallback = extern "C" fn(display: u32, flags: u32, user: *mut c_void);

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGGetOnlineDisplayList(max: u32, displays: *mut u32, count: *mut u32) -> i32;
    fn CGMainDisplayID() -> u32;
    fn CGDisplayIsBuiltin(d: u32) -> u32;
    fn CGDisplayIsMain(d: u32) -> u32;
    fn CGDisplayIsActive(d: u32) -> u32;
    fn CGDisplayIsAsleep(d: u32) -> u32;
    fn CGDisplayMirrorsDisplay(d: u32) -> u32;
    fn CGDisplayBounds(d: u32) -> Rect;
    fn CGDisplayVendorNumber(d: u32) -> u32;
    fn CGDisplayModelNumber(d: u32) -> u32;
    fn CGDisplaySerialNumber(d: u32) -> u32;
    fn CGDisplayScreenSize(d: u32) -> Size;
    fn CGDisplayCopyDisplayMode(d: u32) -> ModePtr;
    fn CGDisplayCopyAllDisplayModes(d: u32, options: CFTypeRef) -> CFTypeRef;
    fn CGDisplayModeGetWidth(m: ModePtr) -> usize;
    fn CGDisplayModeGetHeight(m: ModePtr) -> usize;
    fn CGDisplayModeGetPixelWidth(m: ModePtr) -> usize;
    fn CGDisplayModeGetPixelHeight(m: ModePtr) -> usize;
    fn CGDisplayModeGetRefreshRate(m: ModePtr) -> f64;
    fn CGDisplayModeGetIOFlags(m: ModePtr) -> u32;
    fn CGDisplayModeGetIODisplayModeID(m: ModePtr) -> i32;
    fn CGDisplayModeIsUsableForDesktopGUI(m: ModePtr) -> bool;
    fn CGDisplayModeRetain(m: ModePtr) -> ModePtr;
    fn CGDisplayModeRelease(m: ModePtr);
    fn CGBeginDisplayConfiguration(config: *mut ConfigRef) -> i32;
    fn CGConfigureDisplayWithDisplayMode(config: ConfigRef, d: u32, mode: ModePtr, options: CFTypeRef) -> i32;
    fn CGConfigureDisplayMirrorOfDisplay(config: ConfigRef, d: u32, master: u32) -> i32;
    fn CGConfigureDisplayOrigin(config: ConfigRef, d: u32, x: i32, y: i32) -> i32;
    fn CGCompleteDisplayConfiguration(config: ConfigRef, option: u32) -> i32;
    fn CGCancelDisplayConfiguration(config: ConfigRef) -> i32;
    fn CGDisplayRegisterReconfigurationCallback(cb: ReconfigCallback, user: *mut c_void) -> i32;
    static kCGDisplayShowDuplicateLowResolutionModes: CFTypeRef;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFArrayGetCount(array: CFTypeRef) -> isize;
    fn CFArrayGetValueAtIndex(array: CFTypeRef, index: isize) -> CFTypeRef;
    fn CFRelease(object: CFTypeRef);
    fn CFDictionaryCreate(
        allocator: CFTypeRef,
        keys: *const CFTypeRef,
        values: *const CFTypeRef,
        count: isize,
        key_callbacks: *const c_void,
        value_callbacks: *const c_void,
    ) -> CFTypeRef;
    static kCFBooleanTrue: CFTypeRef;
    static kCFTypeDictionaryKeyCallBacks: c_void;
    static kCFTypeDictionaryValueCallBacks: c_void;
}

const CONFIGURE_FOR_SESSION: u32 = 1;
const CONFIGURE_PERMANENTLY: u32 = 2;
const MODE_NATIVE_FLAG: u32 = 0x0200_0000;
const MODE_DEFAULT_FLAG: u32 = 0x0000_0004;

/// A retained `CGDisplayModeRef`.
pub struct ModeRef(ModePtr);

impl Clone for ModeRef {
    fn clone(&self) -> Self {
        Self(unsafe { CGDisplayModeRetain(self.0) })
    }
}

impl Drop for ModeRef {
    fn drop(&mut self) {
        unsafe { CGDisplayModeRelease(self.0) }
    }
}

#[derive(Clone)]
pub struct Mode {
    pub width: u32,
    pub height: u32,
    pub pixel_width: u32,
    pub pixel_height: u32,
    pub refresh: f64,
    pub native: bool,
    pub default: bool,
    pub id: i32,
    pub raw: ModeRef,
}

impl std::fmt::Debug for Mode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.describe())
    }
}

impl Mode {
    /// Takes ownership of a +1 retained mode pointer.
    fn from_owned(ptr: ModePtr) -> Self {
        unsafe {
            let flags = CGDisplayModeGetIOFlags(ptr);
            Mode {
                width: CGDisplayModeGetWidth(ptr) as u32,
                height: CGDisplayModeGetHeight(ptr) as u32,
                pixel_width: CGDisplayModeGetPixelWidth(ptr) as u32,
                pixel_height: CGDisplayModeGetPixelHeight(ptr) as u32,
                refresh: CGDisplayModeGetRefreshRate(ptr),
                native: flags & MODE_NATIVE_FLAG != 0,
                default: flags & MODE_DEFAULT_FLAG != 0,
                id: CGDisplayModeGetIODisplayModeID(ptr),
                raw: ModeRef(ptr),
            }
        }
    }

    pub fn hidpi(&self) -> bool {
        self.pixel_width > self.width
    }

    pub fn refresh_hz(&self) -> u32 {
        self.refresh.round() as u32
    }

    pub fn resolution_label(&self) -> String {
        format!("{} × {}", self.width, self.height)
    }

    pub fn same_resolution(&self, other: &Mode) -> bool {
        self.width == other.width && self.height == other.height && self.pixel_width == other.pixel_width
    }

    pub fn same_mode(&self, other: &Mode) -> bool {
        self.same_resolution(other) && self.refresh_hz() == other.refresh_hz()
    }

    pub fn describe(&self) -> String {
        let mut s = self.resolution_label();
        if self.hidpi() {
            s.push_str(" HiDPI");
        }
        if self.refresh > 0.0 {
            s.push_str(&format!(" @ {} Hz", self.refresh_hz()));
        }
        s
    }
}

#[derive(Clone, Debug, Default)]
pub struct DisplayFacts {
    pub id: DisplayId,
    pub builtin: bool,
    pub main: bool,
    pub active: bool,
    pub asleep: bool,
    pub mirror_of: Option<DisplayId>,
    pub bounds: Rect,
    pub vendor: u32,
    pub model: u32,
    pub serial: u32,
    pub size_mm: Size,
}

pub fn online_displays() -> Vec<DisplayId> {
    let mut ids = [0u32; 32];
    let mut count = 0u32;
    unsafe { CGGetOnlineDisplayList(ids.len() as u32, ids.as_mut_ptr(), &mut count) };
    ids[..count as usize].to_vec()
}

pub fn main_display() -> DisplayId {
    unsafe { CGMainDisplayID() }
}

pub fn facts(id: DisplayId) -> DisplayFacts {
    unsafe {
        let mirror = CGDisplayMirrorsDisplay(id);
        DisplayFacts {
            id,
            builtin: CGDisplayIsBuiltin(id) != 0,
            main: CGDisplayIsMain(id) != 0,
            active: CGDisplayIsActive(id) != 0,
            asleep: CGDisplayIsAsleep(id) != 0,
            mirror_of: (mirror != 0).then_some(mirror),
            bounds: CGDisplayBounds(id),
            vendor: CGDisplayVendorNumber(id),
            model: CGDisplayModelNumber(id),
            serial: CGDisplaySerialNumber(id),
            size_mm: CGDisplayScreenSize(id),
        }
    }
}

pub fn current_mode(id: DisplayId) -> Option<Mode> {
    let ptr = unsafe { CGDisplayCopyDisplayMode(id) };
    (!ptr.is_null()).then(|| Mode::from_owned(ptr))
}

/// All desktop-usable modes, including the hidden low-resolution HiDPI ones,
/// sorted largest first.
pub fn all_modes(id: DisplayId) -> Vec<Mode> {
    let mut modes: Vec<Mode> = Vec::new();
    unsafe {
        let keys = [kCGDisplayShowDuplicateLowResolutionModes];
        let values = [kCFBooleanTrue];
        let options = CFDictionaryCreate(
            std::ptr::null(),
            keys.as_ptr(),
            values.as_ptr(),
            1,
            &raw const kCFTypeDictionaryKeyCallBacks,
            &raw const kCFTypeDictionaryValueCallBacks,
        );
        let array = CGDisplayCopyAllDisplayModes(id, options);
        if !options.is_null() {
            CFRelease(options);
        }
        if array.is_null() {
            return modes;
        }
        for i in 0..CFArrayGetCount(array) {
            let ptr = CFArrayGetValueAtIndex(array, i) as ModePtr;
            if !CGDisplayModeIsUsableForDesktopGUI(ptr) {
                continue;
            }
            let mode = Mode::from_owned(CGDisplayModeRetain(ptr));
            if !modes.iter().any(|m| m.same_mode(&mode)) {
                modes.push(mode);
            }
        }
        CFRelease(array);
    }
    modes.sort_by(|a, b| {
        (b.width, b.height, b.hidpi(), b.refresh_hz()).cmp(&(a.width, a.height, a.hidpi(), a.refresh_hz()))
    });
    modes
}

fn configure(f: impl FnOnce(ConfigRef) -> i32) -> Result<()> {
    configure_with(CONFIGURE_PERMANENTLY, f)
}

fn configure_with(option: u32, f: impl FnOnce(ConfigRef) -> i32) -> Result<()> {
    unsafe {
        let mut config: ConfigRef = std::ptr::null_mut();
        let err = CGBeginDisplayConfiguration(&mut config);
        if err != 0 {
            bail!("CGBeginDisplayConfiguration failed ({err})");
        }
        let err = f(config);
        if err != 0 {
            CGCancelDisplayConfiguration(config);
            bail!("display configuration failed ({err})");
        }
        let err = CGCompleteDisplayConfiguration(config, option);
        if err != 0 {
            bail!("CGCompleteDisplayConfiguration failed ({err})");
        }
    }
    Ok(())
}

pub fn set_mode(id: DisplayId, mode: &Mode) -> Result<()> {
    configure(|c| unsafe { CGConfigureDisplayWithDisplayMode(c, id, mode.raw.0, std::ptr::null()) })
}

/// Makes `id` mirror `master`, or stops mirroring when `master` is `None`.
pub fn set_mirror(id: DisplayId, master: Option<DisplayId>) -> Result<()> {
    configure(|c| unsafe { CGConfigureDisplayMirrorOfDisplay(c, id, master.unwrap_or(0)) })
}

/// Mirrors `id` onto `master` and moves `master` to `id`'s old position.
pub fn mirror_into(id: DisplayId, master: DisplayId) -> Result<()> {
    let origin = facts(id).bounds.origin;
    // Session only: if the helper disappears, a logout restores everything.
    configure_with(CONFIGURE_FOR_SESSION, |c| unsafe {
        let err = CGConfigureDisplayOrigin(c, master, origin.x as i32, origin.y as i32);
        if err != 0 {
            return err;
        }
        CGConfigureDisplayMirrorOfDisplay(c, id, master)
    })
}

/// Makes `id` the main display by shifting every display so it sits at 0,0.
pub fn set_main(id: DisplayId) -> Result<()> {
    let target = facts(id).bounds.origin;
    let displays: Vec<DisplayFacts> =
        online_displays().into_iter().map(facts).filter(|f| f.mirror_of.is_none()).collect();
    configure(|c| {
        for f in &displays {
            let x = (f.bounds.origin.x - target.x) as i32;
            let y = (f.bounds.origin.y - target.y) as i32;
            let err = unsafe { CGConfigureDisplayOrigin(c, f.id, x, y) };
            if err != 0 {
                return err;
            }
        }
        0
    })
}

pub fn register_reconfiguration_callback(cb: ReconfigCallback) {
    unsafe { CGDisplayRegisterReconfigurationCallback(cb, std::ptr::null_mut()) };
}
