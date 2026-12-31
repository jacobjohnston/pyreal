//! The device the engine draws with: the features the design is built on (measured by `pyreal-gpu-probe`),
//! asked for by name, and the adapter's limits.

use std::sync::Arc;

use crate::EngineError;

/// What the engine cannot run without: bindless textures, the instance index carrying a draw's
/// identity, and the dats' DXT blocks uploaded as they are.
pub const REQUIRED: wgpu::Features = wgpu::Features::TEXTURE_BINDING_ARRAY
    .union(wgpu::Features::SAMPLED_TEXTURE_AND_STORAGE_BUFFER_ARRAY_NON_UNIFORM_INDEXING)
    .union(wgpu::Features::PARTIALLY_BOUND_BINDING_ARRAY)
    .union(wgpu::Features::INDIRECT_FIRST_INSTANCE)
    .union(wgpu::Features::TEXTURE_COMPRESSION_BC);

/// Used where present: pass timings read zero without it; the lamps' shadows are ray traced
/// with ray queries (the desktop tier), and drawn without shadows elsewhere; the liquid balls
/// behind others are left out before they are marched, not after.
pub const OPTIONAL: wgpu::Features = wgpu::Features::TIMESTAMP_QUERY
    .union(wgpu::Features::EXPERIMENTAL_RAY_QUERY)
    .union(wgpu::Features::SHADER_EARLY_DEPTH_TEST);

/// `PYREAL_NO_RAY_QUERIES=1` leaves ray queries off for a driver that mishandles them: lamps cast
/// no shadows and light no bounce, as on a device without them.
#[must_use]
pub fn ray_queries_turned_off() -> bool {
    std::env::var_os("PYREAL_NO_RAY_QUERIES").is_some_and(|v| !v.is_empty() && v != "0")
}

/// Whether [`keep_removal_record`] was called: the translucent draws are labelled for it.
static LABELLED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether draws are labelled for the removal record: after a reset this week, or asked.
#[must_use]
pub fn labelled() -> bool {
    LABELLED.load(std::sync::atomic::Ordering::Relaxed)
}

/// Has Direct3D 12 keep its record of where a removed device's work stopped, for devices made
/// from now on (`PYREAL_DX12_REMOVAL_RECORD=1` asks for it too), and labels the translucent draws.
pub fn keep_removal_record() {
    LABELLED.store(true, std::sync::atomic::Ordering::Relaxed);
    #[cfg(windows)]
    wgpu::hal::dx12::removal::set_enabled(true);
}

/// Why Direct3D 12 removed `device` and, with [`keep_removal_record`], where its work stopped.
/// `None` for a device that is fine or not on Direct3D 12.
#[must_use]
pub fn removal_report(device: &wgpu::Device) -> Option<String> {
    #[cfg(windows)]
    {
        // SAFETY: the hal device is only read, and wgpu's own use of it is not disturbed.
        #[allow(unsafe_code)]
        let hal = unsafe { device.as_hal::<wgpu::hal::api::Dx12>() }?;
        hal.removal_report()
    }
    #[cfg(not(windows))]
    {
        let _ = device;
        None
    }
}

/// Why an adapter offering `features` and `limits` cannot run the engine, when it cannot: a
/// [`REQUIRED`] feature missing, or too few textures in a binding array for the material table.
#[must_use]
pub fn unfit(features: wgpu::Features, limits: &wgpu::Limits) -> Option<String> {
    let missing = REQUIRED - features;
    if !missing.is_empty() {
        return Some(format!("it lacks {missing:?}"));
    }
    let room = limits.max_binding_array_elements_per_shader_stage;
    if room < crate::materials::MAX_TEXTURES {
        return Some(format!(
            "it binds {room} textures in an array where the engine needs {}",
            crate::materials::MAX_TEXTURES
        ));
    }
    None
}

/// The adapter, its device and queue.
#[derive(Debug, Clone)]
pub struct Gpu {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub features: wgpu::Features,
    pub limits: wgpu::Limits,
    /// The pipelines' cache, where the device keeps one ([`crate::pipeline_cache`]), and the file
    /// it is kept in between runs.
    pub cache: Option<wgpu::PipelineCache>,
    cache_file: Option<Arc<std::path::PathBuf>>,
    /// How the cache started: read from its file, empty, or its file refused.
    pub cache_start: crate::pipeline_cache::Start,
    /// Why the backends tried first gave no device, when they did not.
    pub passed_over: Option<String>,
    /// What [`crate::bulk::draws_right`] found, once asked.
    bulk_right: Arc<std::sync::OnceLock<bool>>,
}

/// The backends tried in turn: `WGPU_BACKEND`'s when set; on Windows otherwise Direct3D 12 (an
/// integrated GPU's Vulkan device memory is only its small reserved part), then every backend.
#[must_use]
pub fn backend_order() -> Vec<Option<wgpu::Backends>> {
    if cfg!(windows) && wgpu::Backends::from_env().is_none() {
        vec![Some(wgpu::Backends::DX12), None]
    } else {
        vec![None]
    }
}

/// `wgsl` with its constant arrays as private variables, for Vulkan. naga writes a constant array
/// read at a varying index into a temporary for every read, all of it, which took the ground
/// cover's pass from 0.9 ms to 13 on an Intel Arc 140V; a private variable is read where it lies.
#[must_use]
pub fn tables_by_reference(wgsl: &str) -> String {
    let mut out = String::with_capacity(wgsl.len() + 256);
    for line in wgsl.split_inclusive('\n') {
        let table = line.strip_prefix("const ").filter(|rest| {
            let kind = |s: &str| s.trim_start().starts_with("array<");
            let name_end = rest.find([':', '=']);
            name_end.is_some_and(|k| kind(&rest[k + 1..]))
        });
        if let Some(rest) = table {
            out.push_str("var<private> ");
            out.push_str(rest);
        } else {
            out.push_str(line);
        }
    }
    out
}

/// What [`Gpu::first_of`] makes: a device, or a device and its window's surface.
trait AsGpu {
    fn gpu(&mut self) -> &mut Gpu;
}

impl AsGpu for Gpu {
    fn gpu(&mut self) -> &mut Gpu {
        self
    }
}

impl AsGpu for (Gpu, wgpu::Surface<'static>) {
    fn gpu(&mut self) -> &mut Gpu {
        &mut self.0
    }
}

impl Gpu {
    /// The high-performance adapter with the engine's features, for drawing to `surface` when
    /// one is given and offscreen otherwise; when that one is [`unfit`], the first other adapter
    /// that can draw there and is fit, a discrete one before an integrated one.
    ///
    /// # Errors
    /// No adapter, or none fit.
    pub fn new(
        instance: wgpu::Instance,
        surface: Option<&wgpu::Surface<'_>>,
    ) -> Result<Self, EngineError> {
        Self::pick(instance, surface, false)
    }

    /// [`Self::new`]; with `only_preferred`, an unfit high-performance adapter is an error rather
    /// than passed over for another of the instance's.
    fn pick(
        instance: wgpu::Instance,
        surface: Option<&wgpu::Surface<'_>>,
        only_preferred: bool,
    ) -> Result<Self, EngineError> {
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            force_fallback_adapter: false,
            compatible_surface: surface,
            apply_limit_buckets: false,
        }))
        .map_err(|e| EngineError::Device(format!("no GPU adapter: {e}")))?;
        let adapter = match unfit(adapter.features(), &adapter.limits()) {
            None => adapter,
            Some(why) if only_preferred => {
                return Err(EngineError::Device(format!(
                    "the adapter {} cannot run the engine ({why})",
                    adapter.get_info().name
                )));
            }
            Some(why) => {
                let rank = |a: &wgpu::Adapter| match a.get_info().device_type {
                    wgpu::DeviceType::DiscreteGpu => 0,
                    wgpu::DeviceType::IntegratedGpu => 1,
                    _ => 2,
                };
                let mut others: Vec<wgpu::Adapter> =
                    pollster::block_on(instance.enumerate_adapters(wgpu::Backends::all()))
                        .into_iter()
                        .filter(|a| unfit(a.features(), &a.limits()).is_none())
                        .filter(|a| surface.is_none_or(|s| a.is_surface_supported(s)))
                        .collect();
                others.sort_by_key(rank);
                others.into_iter().next().ok_or_else(|| {
                    EngineError::Device(format!(
                        "the adapter {} cannot run the engine ({why}), nor can any other",
                        adapter.get_info().name
                    ))
                })?
            }
        };
        let offered = adapter.features();
        let optional = if ray_queries_turned_off() {
            OPTIONAL - wgpu::Features::EXPERIMENTAL_RAY_QUERY
        } else {
            OPTIONAL
        };
        // Vulkan keeps a pipeline cache the engine can hand back between runs.
        let features = REQUIRED | (optional & offered) | (wgpu::Features::PIPELINE_CACHE & offered);
        let limits = adapter.limits();
        let experimental = if features.contains(wgpu::Features::EXPERIMENTAL_RAY_QUERY) {
            // SAFETY: the token only lets the device be asked for the adapter's experimental ray
            // queries; the engine uses them through wgpu's own validated API.
            #[allow(unsafe_code)]
            unsafe {
                wgpu::ExperimentalFeatures::enabled()
            }
        } else {
            wgpu::ExperimentalFeatures::default()
        };
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("engine"),
            required_features: features,
            required_limits: limits.clone(),
            experimental_features: experimental,
            ..Default::default()
        }))
        .map_err(|e| EngineError::Device(format!("no GPU device: {e}")))?;
        let (made, cache_start) = crate::pipeline_cache::make(&adapter, &device);
        let (cache, cache_file) = match made {
            Some((c, f)) => (Some(c), f.map(Arc::new)),
            None => (None, None),
        };
        Ok(Self {
            instance,
            adapter,
            device,
            queue,
            features,
            limits,
            cache,
            cache_file,
            cache_start,
            passed_over: None,
            bulk_right: Arc::default(),
        })
    }

    /// Whether the card draws runs right ([`crate::bulk::draws_right`]), checked at the first call.
    #[must_use]
    pub fn bulk_right(&self) -> bool {
        *self
            .bulk_right
            .get_or_init(|| crate::bulk::draws_right(self))
    }

    /// Writes the pipelines' cache to its file, when there is both: the file and how many bytes,
    /// or why it could not be written; `None` when there is nothing to write to. Cheap to call
    /// again: the device gives back what it holds now.
    #[must_use]
    pub fn save_pipeline_cache(&self) -> Option<(std::path::PathBuf, std::io::Result<usize>)> {
        let (cache, file) = (self.cache.as_ref()?, self.cache_file.as_ref()?);
        Some((
            file.as_ref().clone(),
            crate::pipeline_cache::save(cache, file),
        ))
    }

    /// A render pipeline from `desc`, made through the pipelines' cache when there is one.
    pub fn render_pipeline<'a>(
        &'a self,
        mut desc: wgpu::RenderPipelineDescriptor<'a>,
    ) -> wgpu::RenderPipeline {
        desc.cache = self.cache.as_ref();
        let t = std::time::Instant::now();
        let p = self.device.create_render_pipeline(&desc);
        let ms = crate::frame_work::ms_since(t);
        crate::frame_work::note(|w| {
            w.pipelines += 1;
            w.pipeline_ms += ms;
        });
        p
    }

    /// A compute pipeline from `desc`, made through the pipelines' cache when there is one.
    pub fn compute_pipeline<'a>(
        &'a self,
        mut desc: wgpu::ComputePipelineDescriptor<'a>,
    ) -> wgpu::ComputePipeline {
        desc.cache = self.cache.as_ref();
        let t = std::time::Instant::now();
        let p = self.device.create_compute_pipeline(&desc);
        let ms = crate::frame_work::ms_since(t);
        crate::frame_work::note(|w| {
            w.pipelines += 1;
            w.pipeline_ms += ms;
        });
        p
    }

    /// A device drawing to the window `display`/`window` names, and the window's surface (not
    /// yet configured), on the first of [`backend_order`] that gives one.
    ///
    /// # Errors
    /// No surface for the window, or as [`Self::new`].
    pub fn for_window(
        display: wgpu::rwh::RawDisplayHandle,
        window: wgpu::rwh::RawWindowHandle,
    ) -> Result<(Self, wgpu::Surface<'static>), EngineError> {
        Self::first_of(|instance, only_preferred| {
            // SAFETY: the handles are the live window's, and the window outlives the surface: the
            // client drops its presentation before the window it was made from.
            #[allow(unsafe_code)]
            let surface = unsafe {
                instance.create_surface_unsafe(wgpu::SurfaceTargetUnsafe::RawHandle {
                    raw_display_handle: Some(display),
                    raw_window_handle: window,
                })
            }
            .map_err(|e| EngineError::Device(format!("no surface: {e}")))?;
            let gpu = Self::pick(instance, Some(&surface), only_preferred)?;
            Ok((gpu, surface))
        })
    }

    /// Android: a surface on the app's window `window` (an `ANativeWindow`), not yet
    /// configured. Android takes the window away while the app is out of sight and hands back a
    /// new one, so the presentation makes its surface again ([`android_window`]).
    ///
    /// # Errors
    /// No surface for the window.
    #[cfg(target_os = "android")]
    pub fn surface_for_android_window(
        &self,
        window: std::ptr::NonNull<std::ffi::c_void>,
    ) -> Result<wgpu::Surface<'static>, EngineError> {
        // SAFETY: the window is the app's live one: Android keeps it until this thread (the app's)
        // has taken the news of its end, and the surface holds a reference of its own to it.
        #[allow(unsafe_code)]
        unsafe {
            self.instance
                .create_surface_unsafe(wgpu::SurfaceTargetUnsafe::RawHandle {
                    raw_display_handle: Some(wgpu::rwh::RawDisplayHandle::Android(
                        wgpu::rwh::AndroidDisplayHandle::new(),
                    )),
                    raw_window_handle: wgpu::rwh::RawWindowHandle::AndroidNdk(
                        wgpu::rwh::AndroidNdkWindowHandle::new(window),
                    ),
                })
        }
        .map_err(|e| EngineError::Device(format!("no surface: {e}")))
    }

    /// Another surface for this device, on `window` (a window popped out of the game's), not yet
    /// configured. The surface holds the window, so the window outlasts it.
    ///
    /// # Errors
    /// No surface for the window, or one this device's adapter cannot present to.
    pub fn surface_for(
        &self,
        window: impl Into<wgpu::SurfaceTarget<'static>>,
    ) -> Result<wgpu::Surface<'static>, EngineError> {
        let surface = self
            .instance
            .create_surface(window)
            .map_err(|e| EngineError::Device(format!("no surface: {e}")))?;
        if !self.adapter.is_surface_supported(&surface) {
            return Err(EngineError::Device(
                "the graphics card cannot draw to that window".into(),
            ));
        }
        Ok(surface)
    }

    /// An offscreen device, from an instance configured by the `WGPU_*` environment, on the first
    /// of [`backend_order`] that gives one.
    ///
    /// # Errors
    /// As [`Self::new`].
    pub fn headless() -> Result<Self, EngineError> {
        Self::first_of(|instance, only_preferred| Self::pick(instance, None, only_preferred))
    }

    /// `make` on each of [`backend_order`]'s instances in turn, until one gives a device; a
    /// later one is told why the earlier failed ([`Self::passed_over`]).
    fn first_of<T: AsGpu>(
        mut make: impl FnMut(wgpu::Instance, bool) -> Result<T, EngineError>,
    ) -> Result<T, EngineError> {
        let order = backend_order();
        let mut passed_over = None;
        for (k, backends) in order.iter().enumerate() {
            let mut desc = wgpu::InstanceDescriptor::new_without_display_handle_from_env();
            if let Some(b) = backends {
                desc.backends = *b;
            }
            let last = k + 1 == order.len();
            match make(wgpu::Instance::new(desc), !last) {
                Ok(mut made) => {
                    made.gpu().passed_over = passed_over;
                    return Ok(made);
                }
                Err(e) if !last => {
                    let tried =
                        backends.map_or_else(|| "every backend".into(), |b| format!("{b:?}"));
                    passed_over = Some(format!("{tried}: {e}"));
                }
                Err(e) => return Err(e),
            }
        }
        Err(EngineError::Device("no graphics backend to try".into()))
    }

    pub fn has(&self, f: wgpu::Features) -> bool {
        self.features.contains(f)
    }

    /// Whether the device traces rays in shaders (ray queries).
    #[must_use]
    pub fn rays(&self) -> bool {
        self.has(wgpu::Features::EXPERIMENTAL_RAY_QUERY)
    }

    /// Blocks until the GPU has finished everything submitted.
    pub fn wait(&self) {
        let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
    }

    /// A buffer's bytes, copied back once the GPU is done with it.
    pub fn read_buffer(&self, src: &wgpu::Buffer, offset: u64, size: u64) -> Vec<u8> {
        let staging = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut enc = self.device.create_command_encoder(&Default::default());
        enc.copy_buffer_to_buffer(src, offset, &staging, 0, size);
        self.queue.submit([enc.finish()]);
        let slice = staging.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        self.wait();
        let out = slice
            .get_mapped_range()
            .map(|v| v.to_vec())
            .unwrap_or_default();
        staging.unmap();
        out
    }

    /// A shader module from WGSL text.
    pub fn shader(&self, label: &str, wgsl: &str) -> wgpu::ShaderModule {
        let t = std::time::Instant::now();
        let wgsl = match self.adapter.get_info().backend {
            wgpu::Backend::Vulkan => tables_by_reference(wgsl).into(),
            _ => std::borrow::Cow::Borrowed(wgsl),
        };
        let m = self
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(label),
                source: wgpu::ShaderSource::Wgsl(wgsl),
            });
        let ms = crate::frame_work::ms_since(t);
        crate::frame_work::note(|w| {
            w.shaders += 1;
            w.pipeline_ms += ms;
        });
        m
    }
}

/// Android: where the app's window is now (`None` while Android has taken it away),
/// as the app's start-up told [`ANDROID_WINDOW`].
#[cfg(target_os = "android")]
#[must_use]
pub fn android_window() -> Option<std::ptr::NonNull<std::ffi::c_void>> {
    ANDROID_WINDOW.get().and_then(|f| f())
}

/// Android: the app's start-up sets how to find its window now.
#[cfg(target_os = "android")]
pub static ANDROID_WINDOW: std::sync::OnceLock<
    Box<dyn Fn() -> Option<std::ptr::NonNull<std::ffi::c_void>> + Send + Sync>,
> = std::sync::OnceLock::new();
