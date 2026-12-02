//! What NVIDIA's and AMD's upscalers share on Direct3D 12 ([`crate::dlss`], [`crate::fsr`]): the
//! frame's textures as Direct3D 12 resources, put in the states both read and write, and one of
//! `wgpu`'s command lists to record into.
//!
//! `wgpu` does not allow raw commands and its own in one encoder, and records its own only when
//! an encoder is finished. So the states are set by one encoder and the vendor records into a
//! second, both submitted together after everything drawn before them, as MetalFX's scale is
//! ([`crate::metalfx`]). The vendor must leave each resource in the state it was given: inputs
//! readable by any shader, the output in unordered access.

use crate::metalfx::ScaleInputs;

/// The state each input is handed over in: readable by pixel and compute shaders.
pub const INPUT_STATE: wgpu::TextureUses = wgpu::TextureUses::RESOURCE;
/// The state the output is handed over in: unordered access.
pub const OUTPUT_STATE: wgpu::TextureUses = wgpu::TextureUses::STORAGE_READ_WRITE;

/// One frame's Direct3D 12 objects, raw COM pointers alive for the call.
#[derive(Debug, Clone, Copy)]
pub struct Raw {
    /// The `ID3D12GraphicsCommandList` to record into.
    pub list: *mut std::ffi::c_void,
    /// Each `ID3D12Resource`.
    pub colour: *mut std::ffi::c_void,
    pub depth: *mut std::ffi::c_void,
    pub motion: *mut std::ffi::c_void,
    pub reactive: *mut std::ffi::c_void,
    pub output: *mut std::ffi::c_void,
}

/// The device's `ID3D12Device`, raw, alive while `device` is; `None` off Direct3D 12.
#[cfg(windows)]
#[allow(unsafe_code)]
#[must_use]
pub fn raw_device(device: &wgpu::Device) -> Option<*mut std::ffi::c_void> {
    use windows_core::Interface;
    // SAFETY: the device is only read here; `wgpu` keeps owning it, and it outlives the pointer's
    // use, which is bounded by `device`'s.
    let hal = unsafe { device.as_hal::<wgpu::hal::api::Dx12>() }?;
    Some(hal.raw_device().as_raw())
}

/// There is no Direct3D 12 here.
#[cfg(not(windows))]
#[must_use]
pub fn raw_device(_device: &wgpu::Device) -> Option<*mut std::ffi::c_void> {
    None
}

/// Puts `inputs`' textures in the vendors' states, then has `f` record into a command list of its
/// own, submitted with them after everything already submitted. False when a texture or the list
/// is not Direct3D 12's or `f` recorded nothing usable; the states are set either way.
#[cfg(windows)]
#[allow(unsafe_code)]
pub fn record(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    inputs: &ScaleInputs<'_>,
    f: impl FnOnce(&Raw) -> bool,
) -> bool {
    use wgpu::hal::api::Dx12;
    use windows_core::Interface;
    // A reference of our own to each resource, so no `wgpu` guard is held while it submits.
    let own = |t: &wgpu::Texture| {
        // SAFETY: the resource is only read and cloned (a reference added, released on drop);
        // `wgpu` keeps owning its own reference, and the texture is alive for the call.
        let hal = unsafe { t.as_hal::<Dx12>() }?;
        // SAFETY: as above.
        Some(unsafe { hal.raw_resource() }.clone())
    };
    let (Some(colour), Some(depth), Some(motion), Some(reactive), Some(output)) = (
        own(inputs.colour),
        own(inputs.depth),
        own(inputs.motion),
        own(inputs.reactive),
        own(inputs.output),
    ) else {
        return false;
    };
    let mut states = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("upscale states"),
    });
    let read = |texture| wgpu::TextureTransition {
        texture,
        selector: None,
        state: INPUT_STATE,
    };
    states.transition_resources(
        std::iter::empty(),
        [
            read(inputs.colour),
            read(inputs.depth),
            read(inputs.motion),
            read(inputs.reactive),
            wgpu::TextureTransition {
                texture: inputs.output,
                selector: None,
                state: OUTPUT_STATE,
            },
        ]
        .into_iter(),
    );
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("vendor upscale"),
    });
    // SAFETY: this encoder records nothing through `wgpu`, and the list is neither closed nor
    // released here. Each resource was last written by a submission before this one and is
    // held for the call; the vendor leaves every one in the state it was given, which is the
    // state `states` leaves it in, so `wgpu`'s tracking still holds after it.
    let recorded = unsafe {
        encoder.as_hal_mut::<Dx12, _, _>(|hal| {
            let Some(list) = hal.and_then(|h| h.raw_list()) else {
                return false;
            };
            f(&Raw {
                list: list.as_raw(),
                colour: colour.as_raw(),
                depth: depth.as_raw(),
                motion: motion.as_raw(),
                reactive: reactive.as_raw(),
                output: output.as_raw(),
            })
        })
    };
    queue.submit([states.finish(), encoder.finish()]);
    recorded
}

/// There is no Direct3D 12 here: nothing is recorded.
#[cfg(not(windows))]
pub fn record(
    _device: &wgpu::Device,
    _queue: &wgpu::Queue,
    _inputs: &ScaleInputs<'_>,
    _f: impl FnOnce(&Raw) -> bool,
) -> bool {
    false
}

/// What the vendors' upscalers had to say (which one loaded, why one could not), for the log.
static NOTES: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// Keeps a line for the host's log.
pub fn note(line: impl Into<String>) {
    if let Ok(mut n) = NOTES.lock() {
        if n.len() < 64 {
            n.push(line.into());
        }
    }
}

/// The lines kept since the last call.
#[must_use]
pub fn take_notes() -> Vec<String> {
    NOTES
        .lock()
        .map(|mut n| std::mem::take(&mut *n))
        .unwrap_or_default()
}

/// Waits for the GPU to finish what was submitted, before a vendor's object is released.
pub fn settle(device: &wgpu::Device) {
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
}

/// The jitter a vendor takes, in the drawn picture's pixels, right and down, from the engine's
/// in normalised device coordinates ([`crate::temporal::jitter`]); MetalFX takes the same.
#[must_use]
pub fn pixel_jitter(jitter: glam::Vec2, size: (u32, u32)) -> [f32; 2] {
    #[allow(clippy::cast_precision_loss)]
    let (w, h) = (size.0.max(1) as f32, size.1.max(1) as f32);
    [jitter.x * w * 0.5, -jitter.y * h * 0.5]
}

/// What turns a motion texel into the drawn picture's pixels toward where the surface last stood;
/// MetalFX takes the same.
#[must_use]
pub fn motion_scale(size: (u32, u32)) -> [f32; 2] {
    #[allow(clippy::cast_precision_loss)]
    let (w, h) = (size.0.max(1) as f32, size.1.max(1) as f32);
    [-w, -h]
}
