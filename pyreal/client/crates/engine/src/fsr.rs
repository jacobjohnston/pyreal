//! AMD FidelityFX Super Resolution through AMD's FidelityFX SDK on Direct3D 12: the SDK's loader
//! picks FSR 4 on the Radeons that have it and FSR 3.1 on any other graphics card. Each frame it
//! takes the same inputs as MetalFX ([`crate::metalfx::ScaleInputs`]), recorded into a command list
//! of `wgpu`'s ([`crate::vendor_scale`]).
//!
//! Nothing of the SDK is built in: its loader, `amd_fidelityfx_loader_dx12.dll`, is opened at run
//! time from beside the game, and it opens `amd_fidelityfx_upscaler_dx12.dll` (AMD's signed
//! binaries, shipped with the Windows release). Without them, or off Direct3D 12, no scaler is
//! made ([`Scaler::new`]) and the engine's own temporal resolve takes its place.

use crate::metalfx::{within, ScaleInputs};

/// The most it enlarges by: FSR's own range reaches three times; the render scale's ends at half.
pub const MOST_SCALE: f32 = 3.0;

/// The SDK's C interface (`ffx_api.h`, `ffx_api_types.h`, `ffx_upscale.h`, `ffx_api_dx12.h`,
/// MIT-licensed), as far as the upscaler needs it. Laid out as the SDK's 64-bit Windows build lays
/// it out; `tests/cpu/vendor_scale.rs` holds the sizes and offsets.
pub mod ffi {
    use std::ffi::{c_char, c_void};

    /// `ffxContext`.
    pub type Context = *mut c_void;
    /// `ffxReturnCode_t`'s success.
    pub const RETURN_OK: u32 = 0;

    /// `FFX_API_CREATE_CONTEXT_DESC_TYPE_UPSCALE`.
    pub const CREATE_UPSCALE: u64 = 0x0001_0000;
    /// `FFX_API_DISPATCH_DESC_TYPE_UPSCALE`.
    pub const DISPATCH_UPSCALE: u64 = 0x0001_0001;
    /// `FFX_API_CREATE_CONTEXT_DESC_TYPE_BACKEND_DX12`.
    pub const BACKEND_DX12: u64 = 0x0000_0002;
    /// `FFX_API_QUERY_DESC_TYPE_GET_PROVIDER_VERSION`.
    pub const QUERY_PROVIDER_VERSION: u64 = 6;

    /// `FFX_UPSCALE_ENABLE_DEPTH_INVERTED`.
    pub const DEPTH_INVERTED: u32 = 1 << 3;
    /// `FFX_UPSCALE_ENABLE_AUTO_EXPOSURE`.
    pub const AUTO_EXPOSURE: u32 = 1 << 5;
    /// `FFX_UPSCALE_ENABLE_DYNAMIC_RESOLUTION`.
    pub const DYNAMIC_RESOLUTION: u32 = 1 << 6;

    /// `FFX_API_RESOURCE_TYPE_TEXTURE2D`.
    pub const TEXTURE_2D: u32 = 2;
    /// `FfxApiSurfaceFormat`'s values for the formats handed over.
    pub const FORMAT_RGBA16_FLOAT: u32 = 4;
    pub const FORMAT_RG16_FLOAT: u32 = 18;
    pub const FORMAT_R8_UNORM: u32 = 25;
    pub const FORMAT_R32_FLOAT: u32 = 28;
    /// `FfxApiResourceUsage`.
    pub const USAGE_READ_ONLY: u32 = 0;
    pub const USAGE_RENDER_TARGET: u32 = 1 << 0;
    pub const USAGE_UAV: u32 = 1 << 1;
    pub const USAGE_DEPTH_TARGET: u32 = 1 << 2;
    /// `FfxApiResourceState`: unordered access, and readable by pixel and compute shaders.
    pub const STATE_UNORDERED_ACCESS: u32 = 1 << 1;
    pub const STATE_PIXEL_COMPUTE_READ: u32 = (1 << 2) | (1 << 3);

    /// `ffxApiHeader`.
    #[repr(C)]
    #[derive(Debug)]
    pub struct Header {
        pub kind: u64,
        pub next: *mut Header,
    }

    /// `FfxApiDimensions2D`.
    #[repr(C)]
    #[derive(Debug, Clone, Copy, Default)]
    pub struct Dimensions {
        pub width: u32,
        pub height: u32,
    }

    /// `FfxApiFloatCoords2D`.
    #[repr(C)]
    #[derive(Debug, Clone, Copy, Default)]
    pub struct Coords {
        pub x: f32,
        pub y: f32,
    }

    /// `FfxApiResourceDescription`.
    #[repr(C)]
    #[derive(Debug, Clone, Copy, Default)]
    pub struct ResourceDescription {
        pub kind: u32,
        pub format: u32,
        pub width: u32,
        pub height: u32,
        pub depth: u32,
        pub mip_count: u32,
        pub flags: u32,
        pub usage: u32,
    }

    /// `FfxApiResource`.
    #[repr(C)]
    #[derive(Debug, Clone, Copy)]
    pub struct Resource {
        pub resource: *mut c_void,
        pub description: ResourceDescription,
        pub state: u32,
    }

    impl Resource {
        /// No resource.
        pub const NONE: Self = Self {
            resource: std::ptr::null_mut(),
            description: ResourceDescription {
                kind: 0,
                format: 0,
                width: 0,
                height: 0,
                depth: 0,
                mip_count: 0,
                flags: 0,
                usage: 0,
            },
            state: 0,
        };
    }

    /// `ffxApiMessage`.
    pub type Message = unsafe extern "C" fn(kind: u32, message: *const u16);

    /// `ffxCreateContextDescUpscale`.
    #[repr(C)]
    #[derive(Debug)]
    pub struct CreateUpscale {
        pub header: Header,
        pub flags: u32,
        pub max_render_size: Dimensions,
        pub max_upscale_size: Dimensions,
        pub message: Option<Message>,
    }

    /// `ffxCreateBackendDX12Desc`.
    #[repr(C)]
    #[derive(Debug)]
    pub struct BackendDx12 {
        pub header: Header,
        pub device: *mut c_void,
    }

    /// `ffxDispatchDescUpscale`.
    #[repr(C)]
    #[derive(Debug)]
    pub struct DispatchUpscale {
        pub header: Header,
        pub command_list: *mut c_void,
        pub color: Resource,
        pub depth: Resource,
        pub motion_vectors: Resource,
        pub exposure: Resource,
        pub reactive: Resource,
        pub transparency_and_composition: Resource,
        pub output: Resource,
        pub jitter_offset: Coords,
        pub motion_vector_scale: Coords,
        pub render_size: Dimensions,
        pub upscale_size: Dimensions,
        pub enable_sharpening: bool,
        pub sharpness: f32,
        pub frame_time_delta: f32,
        pub pre_exposure: f32,
        pub reset: bool,
        pub camera_near: f32,
        pub camera_far: f32,
        pub camera_fov_angle_vertical: f32,
        pub view_space_to_meters_factor: f32,
        pub flags: u32,
    }

    /// `ffxQueryGetProviderVersion`.
    #[repr(C)]
    #[derive(Debug)]
    pub struct QueryProviderVersion {
        pub header: Header,
        pub version_id: u64,
        pub version_name: *const c_char,
    }

    /// `ffxCreateContext`.
    pub type CreateContext =
        unsafe extern "C" fn(context: *mut Context, desc: *mut Header, mem: *const c_void) -> u32;
    /// `ffxDestroyContext`.
    pub type DestroyContext =
        unsafe extern "C" fn(context: *mut Context, mem: *const c_void) -> u32;
    /// `ffxQuery`.
    pub type Query = unsafe extern "C" fn(context: *mut Context, desc: *mut Header) -> u32;
    /// `ffxDispatch`.
    pub type Dispatch = unsafe extern "C" fn(context: *mut Context, desc: *const Header) -> u32;
}

/// The loader's file, beside the game.
pub const LOADER_DLL: &str = "amd_fidelityfx_loader_dx12.dll";

#[cfg(windows)]
pub use d3d12::Scaler;

#[cfg(windows)]
#[allow(unsafe_code)]
mod d3d12 {
    use std::sync::OnceLock;
    use std::time::Instant;

    use super::ffi::{self, Context, Header, Resource, ResourceDescription};
    use super::{within, ScaleInputs, LOADER_DLL, MOST_SCALE};
    use crate::vendor_scale;

    /// The loader's four entry points, from a library kept open for the process.
    #[derive(Debug)]
    struct Loader {
        _library: libloading::Library,
        create: ffi::CreateContext,
        destroy: ffi::DestroyContext,
        query: ffi::Query,
        dispatch: ffi::Dispatch,
    }

    /// The loader, opened once; `None` when it is not beside the game.
    fn loader() -> Option<&'static Loader> {
        static LOADER: OnceLock<Option<Loader>> = OnceLock::new();
        LOADER
            .get_or_init(|| {
                // SAFETY: AMD's signed loader, whose initialisation only registers its providers.
                let library = match unsafe { libloading::Library::new(LOADER_DLL) } {
                    Ok(l) => l,
                    Err(e) => {
                        vendor_scale::note(format!("FSR is unavailable: {LOADER_DLL} ({e})"));
                        return None;
                    }
                };
                // SAFETY: each symbol is the SDK's exported function of the type named, and the
                // library is kept with them for the process.
                let found = unsafe {
                    (
                        library
                            .get::<ffi::CreateContext>(b"ffxCreateContext\0")
                            .map(|s| *s),
                        library
                            .get::<ffi::DestroyContext>(b"ffxDestroyContext\0")
                            .map(|s| *s),
                        library.get::<ffi::Query>(b"ffxQuery\0").map(|s| *s),
                        library.get::<ffi::Dispatch>(b"ffxDispatch\0").map(|s| *s),
                    )
                };
                let (Ok(create), Ok(destroy), Ok(query), Ok(dispatch)) = found else {
                    vendor_scale::note(format!("FSR is unavailable: {LOADER_DLL} lacks the API"));
                    return None;
                };
                Some(Loader {
                    _library: library,
                    create,
                    destroy,
                    query,
                    dispatch,
                })
            })
            .as_ref()
    }

    /// The SDK's messages, for the host's log.
    unsafe extern "C" fn message(kind: u32, text: *const u16) {
        if text.is_null() {
            return;
        }
        // SAFETY: the SDK hands a terminated wide string, alive for the call.
        let len = (0..).take_while(|&i| unsafe { *text.add(i) } != 0).count();
        // SAFETY: as above, `len` units long.
        let units = unsafe { std::slice::from_raw_parts(text, len) };
        let what = if kind == 0 { "error" } else { "warning" };
        vendor_scale::note(format!("FSR {what}: {}", String::from_utf16_lossy(units)));
    }

    /// An FSR context for one output size, at any drawn size down to [`MOST_SCALE`] smaller.
    #[derive(Debug)]
    pub struct Scaler {
        context: Context,
        loader: &'static Loader,
        device: wgpu::Device,
        pub output: (u32, u32),
        /// The version the loader chose, such as "FSR 4.1.2" or "FSR 3.1.6".
        pub version: String,
        last: Option<Instant>,
    }

    // SAFETY: the context is used only through `&mut self` or `Drop`, one call at a time, and the
    // SDK's context is not tied to the thread that made it.
    unsafe impl Send for Scaler {}
    // SAFETY: as above; `&self` methods never touch the context.
    unsafe impl Sync for Scaler {}

    impl Scaler {
        /// A context for `output`; `None` off Direct3D 12, without the SDK, or when the SDK
        /// refuses the device.
        #[must_use]
        pub fn new(device: &wgpu::Device, output: (u32, u32)) -> Option<Self> {
            let loader = loader()?;
            let raw = vendor_scale::raw_device(device)?;
            let size = ffi::Dimensions {
                width: output.0,
                height: output.1,
            };
            let mut backend = ffi::BackendDx12 {
                header: Header {
                    kind: ffi::BACKEND_DX12,
                    next: std::ptr::null_mut(),
                },
                device: raw,
            };
            let mut desc = ffi::CreateUpscale {
                header: Header {
                    kind: ffi::CREATE_UPSCALE,
                    next: &raw mut backend.header,
                },
                // The picture is tone mapped already: the SDK's exposure of one when none is given.
                flags: ffi::DEPTH_INVERTED | ffi::DYNAMIC_RESOLUTION,
                max_render_size: size,
                max_upscale_size: size,
                message: Some(message),
            };
            let mut context: Context = std::ptr::null_mut();
            // SAFETY: the descriptions are alive for the call and chained as the SDK documents;
            // the device is `wgpu`'s, alive while `device` is, which the scaler keeps.
            let made = unsafe {
                (loader.create)(&raw mut context, &raw mut desc.header, std::ptr::null())
            };
            if made != ffi::RETURN_OK || context.is_null() {
                vendor_scale::note(format!(
                    "FSR is unavailable: the SDK refused the device ({made})"
                ));
                return None;
            }
            let mut query = ffi::QueryProviderVersion {
                header: Header {
                    kind: ffi::QUERY_PROVIDER_VERSION,
                    next: std::ptr::null_mut(),
                },
                version_id: 0,
                version_name: std::ptr::null(),
            };
            // SAFETY: a query on the context just made, with a description alive for the call.
            let asked = unsafe { (loader.query)(&raw mut context, &raw mut query.header) };
            let version = if asked == ffi::RETURN_OK && !query.version_name.is_null() {
                // SAFETY: the SDK's static, terminated name.
                unsafe { std::ffi::CStr::from_ptr(query.version_name) }
                    .to_string_lossy()
                    .into_owned()
            } else {
                "FSR".to_owned()
            };
            vendor_scale::note(format!(
                "FSR upscaling with {version} at {}x{}",
                output.0, output.1
            ));
            Some(Self {
                context,
                loader,
                device: device.clone(),
                output,
                version,
                last: None,
            })
        }

        /// Whether it scales a picture drawn at `input` to its output.
        #[must_use]
        pub fn accepts(&self, input: (u32, u32)) -> bool {
            within(input, self.output, MOST_SCALE)
        }

        /// Scales one frame, as a submission of its own after everything already submitted.
        /// False when a texture is not Direct3D 12's or the SDK refused the frame.
        #[must_use]
        pub fn encode(
            &mut self,
            device: &wgpu::Device,
            queue: &wgpu::Queue,
            inputs: &ScaleInputs<'_>,
        ) -> bool {
            let now = Instant::now();
            #[allow(clippy::cast_possible_truncation)]
            let frame_ms = self
                .last
                .map_or(16.7, |l| (now - l).as_secs_f64() * 1000.0)
                .clamp(1.0, 100.0) as f32;
            self.last = Some(now);
            let (w, h) = inputs.size;
            let (ow, oh) = self.output;
            let texture = |resource, format, width, height, usage, state| Resource {
                resource,
                description: ResourceDescription {
                    kind: ffi::TEXTURE_2D,
                    format,
                    width,
                    height,
                    depth: 1,
                    mip_count: 1,
                    flags: 0,
                    usage,
                },
                state,
            };
            let read = ffi::STATE_PIXEL_COMPUTE_READ;
            let target = ffi::USAGE_RENDER_TARGET;
            let context = &raw mut self.context;
            let loader = self.loader;
            vendor_scale::record(device, queue, inputs, |raw| {
                let desc = ffi::DispatchUpscale {
                    header: Header {
                        kind: ffi::DISPATCH_UPSCALE,
                        next: std::ptr::null_mut(),
                    },
                    command_list: raw.list,
                    color: texture(raw.colour, ffi::FORMAT_RGBA16_FLOAT, w, h, target, read),
                    depth: texture(
                        raw.depth,
                        ffi::FORMAT_R32_FLOAT,
                        w,
                        h,
                        ffi::USAGE_DEPTH_TARGET,
                        read,
                    ),
                    motion_vectors: texture(raw.motion, ffi::FORMAT_RG16_FLOAT, w, h, target, read),
                    exposure: Resource::NONE,
                    reactive: texture(raw.reactive, ffi::FORMAT_R8_UNORM, w, h, target, read),
                    transparency_and_composition: Resource::NONE,
                    output: texture(
                        raw.output,
                        ffi::FORMAT_RGBA16_FLOAT,
                        ow,
                        oh,
                        ffi::USAGE_UAV | target,
                        ffi::STATE_UNORDERED_ACCESS,
                    ),
                    jitter_offset: ffi::Coords {
                        x: inputs.jitter[0],
                        y: inputs.jitter[1],
                    },
                    motion_vector_scale: ffi::Coords {
                        x: inputs.motion_scale[0],
                        y: inputs.motion_scale[1],
                    },
                    render_size: ffi::Dimensions {
                        width: w,
                        height: h,
                    },
                    upscale_size: ffi::Dimensions {
                        width: ow,
                        height: oh,
                    },
                    // Sharpened after, with the engine's own RCAS.
                    enable_sharpening: false,
                    sharpness: 0.0,
                    frame_time_delta: frame_ms,
                    pre_exposure: 1.0,
                    reset: inputs.reset,
                    camera_near: inputs.near,
                    camera_far: inputs.far,
                    camera_fov_angle_vertical: inputs.fov_y,
                    view_space_to_meters_factor: 1.0,
                    flags: 0,
                };
                // SAFETY: the context is this scaler's; the description, the list and the
                // resources are alive for the call, in the states named, and the SDK leaves each
                // resource in the state it was given.
                let done = unsafe { (loader.dispatch)(context, &raw const desc.header) };
                if done != ffi::RETURN_OK {
                    vendor_scale::note(format!("FSR refused a frame ({done})"));
                }
                done == ffi::RETURN_OK
            })
        }
    }

    impl Drop for Scaler {
        fn drop(&mut self) {
            // The SDK's resources may still be in use by work in flight.
            vendor_scale::settle(&self.device);
            // SAFETY: the context is this scaler's, made by `create` and destroyed once, with
            // nothing of it still running on the GPU.
            unsafe { (self.loader.destroy)(&raw mut self.context, std::ptr::null()) };
        }
    }
}

/// A scaler only Windows can make.
#[cfg(not(windows))]
#[derive(Debug)]
pub struct Scaler {
    pub output: (u32, u32),
    pub version: String,
}

#[cfg(not(windows))]
impl Scaler {
    /// There is no FSR here.
    #[must_use]
    pub fn new(_device: &wgpu::Device, _output: (u32, u32)) -> Option<Self> {
        None
    }

    /// It scales nothing.
    #[must_use]
    pub fn accepts(&self, input: (u32, u32)) -> bool {
        let _ = within(input, self.output, MOST_SCALE);
        false
    }

    /// Nothing is scaled.
    #[must_use]
    pub fn encode(
        &mut self,
        _device: &wgpu::Device,
        _queue: &wgpu::Queue,
        _inputs: &ScaleInputs<'_>,
    ) -> bool {
        false
    }
}
