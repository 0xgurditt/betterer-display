//! Virtual screens built on CGVirtualDisplay.

use crate::ffi::{BdSize, VirtualDisplayHandle};

/// Vendor id stamped on our virtual displays ("BD").
pub const VENDOR: u32 = 0x4244;
/// Product id for standalone virtual screens.
pub const PRODUCT_STANDALONE: u32 = 0x0001;
/// Product id for HiDPI mirror helpers.
pub const PRODUCT_HIDPI: u32 = 0x0002;

pub struct VirtualScreen {
    pub handle: VirtualDisplayHandle,
    pub display_id: u32,
}

/// Scales used to offer a range of "looks like" sizes below the maximum.
const SCALES: &[f64] = &[1.0, 0.9, 0.8, 0.75, 2.0 / 3.0, 0.6, 0.5];

fn even(v: f64) -> u32 {
    ((v / 2.0).round() * 2.0) as u32
}

/// Mode list (in pixels) for a virtual screen whose largest "looks like"
/// size is `width × height`. macOS only offers a HiDPI variant of a size
/// when both its 2× and 1× pixel modes exist, so HiDPI screens get both.
pub fn mode_sizes(width: u32, height: u32, hidpi: bool) -> Vec<BdSize> {
    let factors: &[f64] = if hidpi { &[2.0, 1.0] } else { &[1.0] };
    let mut sizes: Vec<BdSize> = Vec::new();
    for scale in SCALES {
        let (base_w, base_h) = (even(width as f64 * scale), even(height as f64 * scale));
        for factor in factors {
            let size = BdSize {
                width: (base_w as f64 * factor) as u32,
                height: (base_h as f64 * factor) as u32,
            };
            if size.width >= 640 && !sizes.contains(&size) {
                sizes.push(size);
            }
        }
    }
    sizes
}

/// Physical size so macOS computes a sensible DPI (~110 points per inch).
pub fn size_mm(width: u32, height: u32) -> (f64, f64) {
    let mm = |points: u32| points as f64 / 110.0 * 25.4;
    (mm(width), mm(height))
}

#[allow(clippy::too_many_arguments)]
pub fn create(
    name: &str,
    width: u32,
    height: u32,
    hidpi: bool,
    refresh: f64,
    product: u32,
    serial: u32,
    size_mm: (f64, f64),
) -> Option<VirtualScreen> {
    let factor = if hidpi { 2 } else { 1 };
    let handle = VirtualDisplayHandle::create(
        name,
        width * factor,
        height * factor,
        size_mm,
        VENDOR,
        product,
        serial,
    )?;
    let modes = mode_sizes(width, height, hidpi);
    if !handle.apply(&modes, refresh, hidpi) {
        return None;
    }
    let display_id = handle.display_id();
    (display_id != 0).then_some(VirtualScreen { handle, display_id })
}
