//! DLSS's and FSR's pieces without a device: the SDK's layouts, the quality modes' ranges and
//! the jitter and motion they are handed.

use std::mem::{offset_of, size_of};

use pyreal_engine::dlss::{mode_for, ModeRange, MODES};
use pyreal_engine::fsr::ffi;
use pyreal_engine::vendor_scale::{motion_scale, pixel_jitter};

/// The FSR SDK's structures are laid out as its 64-bit Windows build lays them out (sizes and
/// offsets from AMD's headers, compiled for x86_64-pc-windows-msvc).
#[test]
fn the_fsr_structures_match_the_sdks_layout() {
    assert_eq!(size_of::<ffi::ResourceDescription>(), 32);
    assert_eq!(size_of::<ffi::Resource>(), 48);
    assert_eq!(size_of::<ffi::CreateUpscale>(), 48);
    assert_eq!(size_of::<ffi::BackendDx12>(), 24);
    assert_eq!(size_of::<ffi::QueryProviderVersion>(), 32);
    assert_eq!(size_of::<ffi::DispatchUpscale>(), 432);
    assert_eq!(offset_of!(ffi::DispatchUpscale, command_list), 16);
    assert_eq!(offset_of!(ffi::DispatchUpscale, color), 24);
    assert_eq!(offset_of!(ffi::DispatchUpscale, output), 312);
    assert_eq!(offset_of!(ffi::DispatchUpscale, jitter_offset), 360);
    assert_eq!(offset_of!(ffi::DispatchUpscale, enable_sharpening), 392);
    assert_eq!(offset_of!(ffi::DispatchUpscale, reset), 408);
    assert_eq!(offset_of!(ffi::DispatchUpscale, camera_near), 412);
    assert_eq!(offset_of!(ffi::DispatchUpscale, flags), 428);
    assert_eq!(ffi::CREATE_UPSCALE, 65536);
    assert_eq!(ffi::DISPATCH_UPSCALE, 65537);
}

/// A drawn size goes to the first quality mode whose range holds it, nearest native first, and
/// stays in the mode in use while that one still holds it.
#[test]
fn a_drawn_size_takes_the_dlss_mode_that_holds_it() {
    let out = (2560, 1440);
    let r = |mode, lo: f32, hi: f32| {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let at = |s: f32| ((out.0 as f32 * s) as u32, (out.1 as f32 * s) as u32);
        ModeRange {
            mode,
            smallest: at(lo),
            largest: at(hi),
        }
    };
    let ranges = [r(0, 1.0, 1.0), r(1, 0.5, 0.75), r(3, 0.4, 0.6)];
    assert_eq!(MODES[0].0, "DLAA");
    assert_eq!(mode_for(&ranges, out, None), Some(0));
    assert_eq!(mode_for(&ranges, (1600, 900), None), Some(1));
    assert_eq!(mode_for(&ranges, (1280, 720), None), Some(1));
    assert_eq!(mode_for(&ranges, (1280, 720), Some(3)), Some(3));
    assert_eq!(mode_for(&ranges, (1100, 619), None), Some(3));
    assert_eq!(mode_for(&ranges, (2300, 1294), None), None);
    assert_eq!(mode_for(&ranges, (2300, 1294), Some(0)), None);
}

/// The jitter is handed over in the drawn picture's pixels, right and down, and the motion's scale
/// turns a texel into pixels toward last frame, as MetalFX takes them.
#[test]
fn the_vendors_take_the_jitter_and_motion_in_pixels() {
    let size = (1280, 720);
    let ndc = glam::Vec2::new(2.0 * 0.25 / 1280.0, -2.0 * 0.125 / 720.0);
    let [x, y] = pixel_jitter(ndc, size);
    assert!(
        (x - 0.25).abs() < 1e-6 && (y - 0.125).abs() < 1e-6,
        "{x} {y}"
    );
    assert_eq!(motion_scale(size), [-1280.0, -720.0]);
}
