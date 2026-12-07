//! NVIDIA DLSS Super Resolution on Direct3D 12, through NVIDIA's NGX: DLAA at a render scale of
//! one, and DLSS's quality modes below it, on GeForce RTX cards. Each frame it takes the same
//! inputs as MetalFX ([`crate::metalfx::ScaleInputs`]), recorded into a command list of `wgpu`'s
//! ([`crate::vendor_scale`]).
//!
//! NGX links in from NVIDIA's DLSS SDK, which the repository does not hold: the `dlss` feature
//! links `nvsdk_ngx_s.lib` (static CRT, the release) or `nvsdk_ngx_d.lib` from the folder `DLSS_SDK`
//! names (`build.rs`), and the release ships NVIDIA's `nvngx_dlss.dll` beside the game. Without the
//! feature, off Direct3D 12, or on a card or driver without DLSS, no scaler is made
//! ([`Scaler::new`]) and FSR or the engine's own temporal resolve takes its place.
//!
//! One DLSS feature covers a range of drawn sizes for its quality mode (DLSS's dynamic resolution);
//! a drawn size outside it makes the feature again in the mode whose range holds it.

use crate::metalfx::ScaleInputs;

/// The quality modes tried, the one nearest native first, with NGX's `PerfQuality` values.
pub const MODES: [(&str, i32); 5] = [
    ("DLAA", 5),
    ("Quality", 2),
    ("Balanced", 1),
    ("Performance", 0),
    ("Ultra Performance", 3),
];

/// The drawn sizes one of [`MODES`] takes for an output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModeRange {
    /// The mode's index in [`MODES`].
    pub mode: usize,
    pub smallest: (u32, u32),
    pub largest: (u32, u32),
}

impl ModeRange {
    /// Whether the mode takes a picture drawn at `input`.
    #[must_use]
    pub fn holds(&self, input: (u32, u32)) -> bool {
        (self.smallest.0..=self.largest.0).contains(&input.0)
            && (self.smallest.1..=self.largest.1).contains(&input.1)
    }
}

/// The first of `ranges` that holds `input`, `keep` first if it does.
#[must_use]
pub fn mode_for(ranges: &[ModeRange], input: (u32, u32), keep: Option<usize>) -> Option<usize> {
    if let Some(k) = keep {
        if ranges.iter().any(|r| r.mode == k && r.holds(input)) {
            return Some(k);
        }
    }
    ranges.iter().find(|r| r.holds(input)).map(|r| r.mode)
}

#[cfg(all(windows, feature = "dlss"))]
pub use ngx_scaler::Scaler;

/// NGX's C interface (`nvsdk_ngx.h`, `nvsdk_ngx_params.h`, `nvsdk_ngx_defs.h`), as far as Super
/// Resolution needs it.
#[cfg(all(windows, feature = "dlss"))]
#[allow(unsafe_code, non_snake_case)]
mod ngx {
    use std::ffi::{c_char, c_int, c_uint, c_void};

    /// `NVSDK_NGX_Parameter`.
    pub enum Parameter {}
    /// `NVSDK_NGX_Handle`.
    pub enum Handle {}

    /// `NVSDK_NGX_Version_API`.
    pub const VERSION_API: c_int = 0x15;
    /// `NVSDK_NGX_ENGINE_TYPE_CUSTOM`.
    pub const ENGINE_CUSTOM: c_int = 0;
    /// `NVSDK_NGX_Feature_SuperSampling`.
    pub const SUPER_SAMPLING: c_int = 1;
    /// `NVSDK_NGX_DLSS_Feature_Flags`: motion at the drawn size, reversed depth, exposure found.
    pub const MV_LOW_RES: c_int = 1 << 1;
    pub const DEPTH_INVERTED: c_int = 1 << 3;
    pub const AUTO_EXPOSURE: c_int = 1 << 6;

    /// Whether a `NVSDK_NGX_Result` is a success (`NVSDK_NGX_SUCCEED`).
    #[must_use]
    pub fn ok(r: u32) -> bool {
        r & 0xFFF0_0000 != 0xBAD0_0000
    }

    /// `PFN_NVSDK_NGX_DLSS_GetOptimalSettingsCallback`.
    pub type OptimalSettings = unsafe extern "C" fn(params: *mut Parameter) -> u32;

    unsafe extern "C" {
        pub fn NVSDK_NGX_D3D12_Init_with_ProjectID(
            project_id: *const c_char,
            engine: c_int,
            engine_version: *const c_char,
            data_path: *const u16,
            device: *mut c_void,
            feature_info: *const c_void,
            version: c_int,
        ) -> u32;
        pub fn NVSDK_NGX_D3D12_Shutdown1(device: *mut c_void) -> u32;
        pub fn NVSDK_NGX_D3D12_GetCapabilityParameters(out: *mut *mut Parameter) -> u32;
        pub fn NVSDK_NGX_D3D12_AllocateParameters(out: *mut *mut Parameter) -> u32;
        pub fn NVSDK_NGX_D3D12_DestroyParameters(params: *mut Parameter) -> u32;
        pub fn NVSDK_NGX_D3D12_CreateFeature(
            list: *mut c_void,
            feature: c_int,
            params: *mut Parameter,
            out: *mut *mut Handle,
        ) -> u32;
        pub fn NVSDK_NGX_D3D12_ReleaseFeature(handle: *mut Handle) -> u32;
        pub fn NVSDK_NGX_D3D12_EvaluateFeature_C(
            list: *mut c_void,
            handle: *const Handle,
            params: *const Parameter,
            progress: *const c_void,
        ) -> u32;
        pub fn NVSDK_NGX_Parameter_SetUI(params: *mut Parameter, name: *const c_char, v: c_uint);
        pub fn NVSDK_NGX_Parameter_SetI(params: *mut Parameter, name: *const c_char, v: c_int);
        pub fn NVSDK_NGX_Parameter_SetF(params: *mut Parameter, name: *const c_char, v: f32);
        pub fn NVSDK_NGX_Parameter_SetD3d12Resource(
            params: *mut Parameter,
            name: *const c_char,
            v: *mut c_void,
        );
        pub fn NVSDK_NGX_Parameter_GetI(
            params: *mut Parameter,
            name: *const c_char,
            out: *mut c_int,
        ) -> u32;
        pub fn NVSDK_NGX_Parameter_GetUI(
            params: *mut Parameter,
            name: *const c_char,
            out: *mut c_uint,
        ) -> u32;
        pub fn NVSDK_NGX_Parameter_GetVoidPointer(
            params: *mut Parameter,
            name: *const c_char,
            out: *mut *mut c_void,
        ) -> u32;
    }
}

#[cfg(all(windows, feature = "dlss"))]
#[allow(unsafe_code)]
mod ngx_scaler {
    use std::ffi::{c_void, CStr};
    use std::sync::{Arc, Mutex, Weak};

    use super::ngx::{self, Handle, Parameter};
    use super::{mode_for, ModeRange, ScaleInputs, MODES};
    use crate::vendor_scale;

    /// Pyreal's NGX project id.
    const PROJECT_ID: &CStr = c"fae13c4b-c54e-466f-9a19-77000449deaa";

    /// NGX started on one device, with its capability parameters; shut down when the last scaler
    /// on it goes.
    #[derive(Debug)]
    struct Session {
        device: *mut c_void,
        caps: *mut Parameter,
    }

    // SAFETY: NGX's calls on a session are made one at a time, by the renderer's thread or under
    // the session lock; the pointers are only handed to NGX.
    unsafe impl Send for Session {}
    // SAFETY: as above.
    unsafe impl Sync for Session {}

    impl Drop for Session {
        fn drop(&mut self) {
            // SAFETY: the parameters and the device's NGX are this session's, released once, after
            // every scaler on it (each settles the GPU first).
            unsafe {
                ngx::NVSDK_NGX_D3D12_DestroyParameters(self.caps);
                ngx::NVSDK_NGX_D3D12_Shutdown1(self.device);
            }
        }
    }

    /// The session on `device`, started if none is.
    fn session(device: *mut c_void) -> Option<Arc<Session>> {
        static SESSION: Mutex<Weak<Session>> = Mutex::new(Weak::new());
        static REFUSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if REFUSED.load(std::sync::atomic::Ordering::Relaxed) {
            return None;
        }
        let mut held = SESSION.lock().ok()?;
        if let Some(s) = held.upgrade().filter(|s| s.device == device) {
            return Some(s);
        }
        let refuse = |why: String| {
            vendor_scale::note(format!("DLSS is unavailable: {why}"));
            REFUSED.store(true, std::sync::atomic::Ordering::Relaxed);
            None
        };
        let folder: Vec<u16> = std::env::temp_dir()
            .as_os_str()
            .to_string_lossy()
            .encode_utf16()
            .chain([0])
            .collect();
        let version = std::ffi::CString::new(env!("CARGO_PKG_VERSION")).unwrap_or_default();
        // SAFETY: the strings are terminated and alive for the call; the device is `wgpu`'s, alive
        // while its scalers are, which hold `wgpu::Device`.
        let started = unsafe {
            ngx::NVSDK_NGX_D3D12_Init_with_ProjectID(
                PROJECT_ID.as_ptr(),
                ngx::ENGINE_CUSTOM,
                version.as_ptr(),
                folder.as_ptr(),
                device,
                std::ptr::null(),
                ngx::VERSION_API,
            )
        };
        if !ngx::ok(started) {
            return refuse(format!("NGX did not start ({started:#x})"));
        }
        let mut caps = std::ptr::null_mut();
        // SAFETY: NGX started on this device just now; `caps` is written by the call.
        let got = unsafe { ngx::NVSDK_NGX_D3D12_GetCapabilityParameters(&raw mut caps) };
        if !ngx::ok(got) || caps.is_null() {
            // SAFETY: NGX started on this device just now and has nothing else of ours.
            unsafe { ngx::NVSDK_NGX_D3D12_Shutdown1(device) };
            return refuse(format!("no capability parameters ({got:#x})"));
        }
        let int = |name: &CStr| {
            let mut v = 0;
            // SAFETY: the capability parameters just got, a terminated name, an out value.
            let r = unsafe { ngx::NVSDK_NGX_Parameter_GetI(caps, name.as_ptr(), &raw mut v) };
            ngx::ok(r).then_some(v)
        };
        let session = Session { device, caps };
        if int(c"SuperSampling.NeedsUpdatedDriver").unwrap_or(0) != 0 {
            let major = int(c"SuperSampling.MinDriverVersionMajor").unwrap_or(0);
            let minor = int(c"SuperSampling.MinDriverVersionMinor").unwrap_or(0);
            return refuse(format!(
                "the graphics driver needs updating to {major}.{minor} or later"
            ));
        }
        if int(c"SuperSampling.Available").unwrap_or(0) != 1 {
            let why = int(c"SuperSampling.FeatureInitResult").unwrap_or(0);
            return refuse(format!("not on this graphics card ({why:#x})"));
        }
        let session = Arc::new(session);
        *held = Arc::downgrade(&session);
        Some(session)
    }

    /// A DLSS feature: its handle and the index in [`MODES`] it was made in.
    #[derive(Debug, Clone, Copy)]
    struct Feature {
        handle: *mut Handle,
        mode: usize,
    }

    /// DLSS for one output size, at any drawn size one of its quality modes takes.
    #[derive(Debug)]
    pub struct Scaler {
        /// Held so NGX stays started on the device while the scaler lives.
        _session: Arc<Session>,
        device: wgpu::Device,
        params: *mut Parameter,
        feature: Option<Feature>,
        /// The drawn sizes each mode takes.
        ranges: Vec<ModeRange>,
        pub output: (u32, u32),
    }

    // SAFETY: the parameters and the feature are used only through `&mut self` or `Drop`, one call
    // at a time; NGX's objects are not tied to the thread that made them.
    unsafe impl Send for Scaler {}
    // SAFETY: as above; `&self` methods read only `ranges` and `output`.
    unsafe impl Sync for Scaler {}

    /// A mode's smallest and largest drawn size for `output`, from NGX's optimal settings.
    fn range(
        caps: *mut Parameter,
        output: (u32, u32),
        quality: i32,
    ) -> Option<((u32, u32), (u32, u32))> {
        let mut callback: *mut c_void = std::ptr::null_mut();
        // SAFETY: the session's capability parameters, a terminated name, an out pointer.
        unsafe {
            ngx::NVSDK_NGX_Parameter_GetVoidPointer(
                caps,
                c"DLSSOptimalSettingsCallback".as_ptr(),
                &raw mut callback,
            );
        }
        if callback.is_null() {
            return None;
        }
        // SAFETY: NGX hands this callback under this name with this signature.
        let callback: ngx::OptimalSettings = unsafe { std::mem::transmute(callback) };
        let get = |name: &CStr| {
            let mut v = 0;
            // SAFETY: as above.
            let r = unsafe { ngx::NVSDK_NGX_Parameter_GetUI(caps, name.as_ptr(), &raw mut v) };
            ngx::ok(r).then_some(v)
        };
        // SAFETY: the capability parameters, written and read as NVIDIA's helper does.
        let asked = unsafe {
            ngx::NVSDK_NGX_Parameter_SetUI(caps, c"Width".as_ptr(), output.0);
            ngx::NVSDK_NGX_Parameter_SetUI(caps, c"Height".as_ptr(), output.1);
            ngx::NVSDK_NGX_Parameter_SetI(caps, c"PerfQualityValue".as_ptr(), quality);
            ngx::NVSDK_NGX_Parameter_SetI(caps, c"RTXValue".as_ptr(), 0);
            callback(caps)
        };
        if !ngx::ok(asked) {
            return None;
        }
        let optimal = (get(c"OutWidth")?, get(c"OutHeight")?);
        let hi = (
            get(c"DLSS.Get.Dynamic.Max.Render.Width").unwrap_or(optimal.0),
            get(c"DLSS.Get.Dynamic.Max.Render.Height").unwrap_or(optimal.1),
        );
        let lo = (
            get(c"DLSS.Get.Dynamic.Min.Render.Width").unwrap_or(optimal.0),
            get(c"DLSS.Get.Dynamic.Min.Render.Height").unwrap_or(optimal.1),
        );
        let hi = (hi.0.min(output.0), hi.1.min(output.1));
        (hi.0 > 0 && hi.1 > 0 && lo.0 <= hi.0 && lo.1 <= hi.1).then_some((lo, hi))
    }

    impl Scaler {
        /// DLSS for `output`; `None` off Direct3D 12, or where NGX or the card has no DLSS.
        #[must_use]
        pub fn new(device: &wgpu::Device, output: (u32, u32)) -> Option<Self> {
            let raw = vendor_scale::raw_device(device)?;
            let session = session(raw)?;
            let ranges: Vec<_> = MODES
                .iter()
                .enumerate()
                .filter_map(|(i, &(_, q))| {
                    let r = range(session.caps, output, q);
                    // DLAA draws at the output's size, whatever an older DLSS reports for it.
                    let r = r.or((i == 0).then_some((output, output)));
                    r.map(|(smallest, largest)| ModeRange {
                        mode: i,
                        smallest,
                        largest,
                    })
                })
                .collect();
            let mut params = std::ptr::null_mut();
            // SAFETY: NGX is started on this device; `params` is written by the call.
            let got = unsafe { ngx::NVSDK_NGX_D3D12_AllocateParameters(&raw mut params) };
            if !ngx::ok(got) || params.is_null() {
                vendor_scale::note(format!("DLSS is unavailable: no parameters ({got:#x})"));
                return None;
            }
            let modes: Vec<String> = ranges
                .iter()
                .map(|r| {
                    let (lo, hi) = (r.smallest, r.largest);
                    format!("{} {}x{}..{}x{}", MODES[r.mode].0, lo.0, lo.1, hi.0, hi.1)
                })
                .collect();
            vendor_scale::note(format!(
                "DLSS for {}x{}: {}",
                output.0,
                output.1,
                modes.join(", ")
            ));
            Some(Self {
                _session: session,
                device: device.clone(),
                params,
                feature: None,
                ranges,
                output,
            })
        }

        /// Whether it scales a picture drawn at `input` to its output.
        #[must_use]
        pub fn accepts(&self, input: (u32, u32)) -> bool {
            input.0 <= self.output.0
                && input.1 <= self.output.1
                && mode_for(&self.ranges, input, None).is_some()
        }

        /// The quality mode in use, for the host.
        #[must_use]
        pub fn mode(&self) -> Option<&'static str> {
            self.feature.map(|f| MODES[f.mode].0)
        }

        fn release(&mut self) {
            if let Some(f) = self.feature.take() {
                vendor_scale::settle(&self.device);
                // SAFETY: the feature is this scaler's, released once, with nothing of it left
                // running on the GPU.
                unsafe { ngx::NVSDK_NGX_D3D12_ReleaseFeature(f.handle) };
            }
        }

        /// Scales one frame, as a submission of its own after everything already submitted.
        /// False when a texture is not Direct3D 12's or NGX refused the frame.
        #[must_use]
        pub fn encode(
            &mut self,
            device: &wgpu::Device,
            queue: &wgpu::Queue,
            inputs: &ScaleInputs<'_>,
        ) -> bool {
            let keep = self.feature.map(|f| f.mode);
            let Some(mode) = mode_for(&self.ranges, inputs.size, keep) else {
                return false;
            };
            if keep != Some(mode) {
                self.release();
            }
            let make = self
                .feature
                .is_none()
                .then(|| {
                    self.ranges
                        .iter()
                        .find(|r| r.mode == mode)
                        .map(|r| r.largest)
                })
                .flatten();
            let params = self.params;
            let output = self.output;
            let mut made = None;
            let existing = self.feature.map(|f| f.handle);
            let reset = inputs.reset || make.is_some();
            let done = vendor_scale::record(device, queue, inputs, |raw| {
                let set_ui = |name: &CStr, v: u32| {
                    // SAFETY: this scaler's parameters and a terminated name.
                    unsafe { ngx::NVSDK_NGX_Parameter_SetUI(params, name.as_ptr(), v) }
                };
                let set_i = |name: &CStr, v: i32| {
                    // SAFETY: as above.
                    unsafe { ngx::NVSDK_NGX_Parameter_SetI(params, name.as_ptr(), v) }
                };
                let set_f = |name: &CStr, v: f32| {
                    // SAFETY: as above.
                    unsafe { ngx::NVSDK_NGX_Parameter_SetF(params, name.as_ptr(), v) }
                };
                let set_res = |name: &CStr, v: *mut c_void| {
                    // SAFETY: as above; the resource is alive for the call.
                    unsafe { ngx::NVSDK_NGX_Parameter_SetD3d12Resource(params, name.as_ptr(), v) }
                };
                let handle = if let Some(most) = make {
                    set_ui(c"CreationNodeMask", 1);
                    set_ui(c"VisibilityNodeMask", 1);
                    set_ui(c"Width", most.0);
                    set_ui(c"Height", most.1);
                    set_ui(c"OutWidth", output.0);
                    set_ui(c"OutHeight", output.1);
                    set_i(c"PerfQualityValue", MODES[mode].1);
                    set_i(
                        c"DLSS.Feature.Create.Flags",
                        ngx::MV_LOW_RES | ngx::DEPTH_INVERTED | ngx::AUTO_EXPOSURE,
                    );
                    set_i(c"DLSS.Enable.Output.Subrects", 0);
                    let mut handle = std::ptr::null_mut();
                    // SAFETY: the open list and this scaler's parameters; `handle` is written.
                    let r = unsafe {
                        ngx::NVSDK_NGX_D3D12_CreateFeature(
                            raw.list,
                            ngx::SUPER_SAMPLING,
                            params,
                            &raw mut handle,
                        )
                    };
                    if !ngx::ok(r) || handle.is_null() {
                        vendor_scale::note(format!("DLSS could not start ({r:#x})"));
                        return false;
                    }
                    made = Some(handle);
                    handle
                } else if let Some(h) = existing {
                    h
                } else {
                    return false;
                };
                set_res(c"Color", raw.colour);
                set_res(c"Output", raw.output);
                set_res(c"Depth", raw.depth);
                set_res(c"MotionVectors", raw.motion);
                set_res(c"DLSS.Input.Bias.Current.Color.Mask", raw.reactive);
                set_res(c"ExposureTexture", std::ptr::null_mut());
                set_f(c"Jitter.Offset.X", inputs.jitter[0]);
                set_f(c"Jitter.Offset.Y", inputs.jitter[1]);
                set_f(c"MV.Scale.X", inputs.motion_scale[0]);
                set_f(c"MV.Scale.Y", inputs.motion_scale[1]);
                set_f(c"Sharpness", 0.0);
                set_f(c"DLSS.Pre.Exposure", 1.0);
                set_f(c"DLSS.Exposure.Scale", 1.0);
                set_i(c"Reset", i32::from(reset));
                for base in [
                    c"DLSS.Input.Color.Subrect.Base.X",
                    c"DLSS.Input.Color.Subrect.Base.Y",
                    c"DLSS.Input.Depth.Subrect.Base.X",
                    c"DLSS.Input.Depth.Subrect.Base.Y",
                    c"DLSS.Input.MV.Subrect.Base.X",
                    c"DLSS.Input.MV.Subrect.Base.Y",
                    c"DLSS.Input.Bias.Current.Color.Subrect.Base.X",
                    c"DLSS.Input.Bias.Current.Color.Subrect.Base.Y",
                    c"DLSS.Output.Subrect.Base.X",
                    c"DLSS.Output.Subrect.Base.Y",
                ] {
                    set_ui(base, 0);
                }
                set_ui(c"DLSS.Render.Subrect.Dimensions.Width", inputs.size.0);
                set_ui(c"DLSS.Render.Subrect.Dimensions.Height", inputs.size.1);
                // SAFETY: the open list, this scaler's feature and parameters, every resource
                // alive for the call and in the states DLSS reads and writes.
                let r = unsafe {
                    ngx::NVSDK_NGX_D3D12_EvaluateFeature_C(
                        raw.list,
                        handle,
                        params,
                        std::ptr::null(),
                    )
                };
                if !ngx::ok(r) {
                    vendor_scale::note(format!("DLSS refused a frame ({r:#x})"));
                }
                ngx::ok(r)
            });
            if let Some(handle) = made {
                self.feature = Some(Feature { handle, mode });
            }
            done
        }
    }

    impl Drop for Scaler {
        fn drop(&mut self) {
            self.release();
            // SAFETY: this scaler's parameters, destroyed once; the session outlives the call.
            unsafe { ngx::NVSDK_NGX_D3D12_DestroyParameters(self.params) };
        }
    }
}

/// A scaler only a Windows build with the `dlss` feature can make.
#[cfg(not(all(windows, feature = "dlss")))]
#[derive(Debug)]
pub struct Scaler {
    pub output: (u32, u32),
}

#[cfg(not(all(windows, feature = "dlss")))]
impl Scaler {
    /// There is no DLSS in this build.
    #[must_use]
    pub fn new(_device: &wgpu::Device, _output: (u32, u32)) -> Option<Self> {
        None
    }

    /// It scales nothing.
    #[must_use]
    pub fn accepts(&self, _input: (u32, u32)) -> bool {
        false
    }

    /// No mode is in use.
    #[must_use]
    pub fn mode(&self) -> Option<&'static str> {
        None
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
