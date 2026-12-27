//! The world seen from straight above, for the radar: the ground, the water, the buildings and
//! the scenery, with no creature, player or other dynamic object, no particle, fog or cloud. Past
//! the exact cells the ground is a far terrain of its own ([`Engine::above_land`]). A
//! small renderer of its own draws it, so the main view's history and sizes are never touched,
//! and the picture is read back without waiting, a frame or so later.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use glam::Vec3;

use crate::{Camera, Engine, EngineError, Renderer, SkyLight};

/// The picture's format: tightly packed RGBA rows once read back.
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

/// The field of view looked down through, degrees: narrow, so walls lean little.
const FOV_DEGREES: f32 = 30.0;

/// How far over and under the middle things are kept, metres, and the least share of the metres
/// across: a wider picture takes in higher hills.
const DEPTH_REACH: f32 = 250.0;
const DEPTH_SHARE: f32 = 0.25;

/// How far from the middle a picture reaches with the exact cells alone, metres; past it
/// [`crate::stream::Stream::land_above`] is asked for the ground beyond them.
pub const EXACT_REACH: f32 = 500.0;

/// What to draw: the point straight under the middle (render space), the metres across the
/// square picture and its side in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AboveView {
    pub centre: Vec3,
    pub across: f32,
    pub size: u32,
}

impl AboveView {
    /// The camera that sees it: high over the middle, looking down with north up the picture.
    #[must_use]
    pub fn camera(&self) -> Camera {
        let half = (FOV_DEGREES / 2.0).to_radians();
        let height = self.across / 2.0 / pyreal_primitives::num::math::tanf(half);
        let depth = DEPTH_REACH.max(self.across * DEPTH_SHARE);
        Camera {
            position: self.centre + Vec3::Z * height,
            yaw: 0.0,
            pitch: -89.9f32.to_radians(),
            fov_y: FOV_DEGREES.to_radians(),
            near: (height - depth).max(1.0),
            far: height + depth,
            cell: None,
        }
    }
}

/// A picture on its way back.
#[derive(Debug)]
struct Pending {
    view: AboveView,
    buffer: wgpu::Buffer,
    padded: u32,
    ready: Arc<AtomicBool>,
}

/// The renderer and its target.
#[derive(Debug)]
pub struct Above {
    renderer: Renderer,
    target: Option<wgpu::Texture>,
    pending: Option<Pending>,
    /// The land field it was given, by [`Engine::land_serial`].
    land_given: Option<u64>,
}

impl Engine {
    /// Starts drawing `view` in `light`, unless a picture is still on its way: whether it started.
    /// The renderer is made on the first call.
    ///
    /// # Errors
    /// The renderer will not build, or the scene does not fit its pools.
    pub fn draw_above(&mut self, view: AboveView, light: &SkyLight) -> Result<bool, EngineError> {
        if self.above.as_ref().is_some_and(|a| a.pending.is_some()) || view.size == 0 {
            return Ok(false);
        }
        self.upload()?;
        if self.above.is_none() {
            let renderer = Renderer::new(&self.gpu, &self.scene, &self.materials, FORMAT)?;
            self.above = Some(Above {
                renderer,
                target: None,
                pending: None,
                land_given: None,
            });
        }
        let Some(above) = self.above.as_mut() else {
            return Ok(false);
        };
        let main = &self.renderer;
        let r = &mut above.renderer;
        // The main view's look of the world, without what moves or hides it.
        r.calibration = main.calibration;
        r.tone = main.tone;
        r.surfaces = main.surfaces;
        r.bloom = 0.0;
        r.card_edge = main.card_edge;
        r.terrain_material = main.terrain_material;
        r.world_origin = main.world_origin;
        r.bed = main.bed;
        r.cliff_rock = main.cliff_rock;
        r.weathering = main.weathering;
        r.water_on = main.water_on;
        r.magma_on = main.magma_on;
        r.cut_ground = main.cut_ground;
        // Every near level, wherever it stands: from this high the game's distances drop it all.
        r.lod_bias = 0.0;
        r.lod_pixels = main.lod_pixels;
        r.oit = main.oit;
        r.clock = main.clock;
        r.statics_only = true;
        r.anti_aliasing = false;
        r.dynamic = None;
        r.render_scale = 1.0;
        r.fountains_on = false;
        r.cover_on = false;
        r.lamps = false;
        r.lamp_rays = false;
        r.bounce = false;
        r.ambient_occlusion = false;
        r.weather.on = false;
        r.atmosphere.fog_density = 0.0;
        r.atmosphere.cloud_detail = 0;
        r.air.level = 0;
        r.shadows = main.shadows;
        r.post.snap = true;
        if above.land_given != Some(self.land_serial) {
            if let Some(land) = self.land.as_ref() {
                r.set_land(&self.gpu, land);
                above.land_given = Some(self.land_serial);
            }
        }
        let wide = view.across / 2.0 > EXACT_REACH;
        let camera = view.camera();
        r.shadow_distance = camera.far;
        let target = match above.target.take() {
            Some(t) if t.width() == view.size => t,
            _ => self.gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("above"),
                size: wgpu::Extent3d {
                    width: view.size,
                    height: view.size,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
                texture_binding_view_dimension: None,
            }),
        };
        let lod = crate::renderer::room_scale(&camera, r.lod_bias);
        let seen = self.cells.visibility(
            &camera.view_projection(1.0),
            camera.position,
            None,
            camera.far,
            lod,
        );
        self.scene.write_cell_rects(&self.gpu.queue, &seen.rects);
        // The finest far land, as the exact cells' ground is: from this high the rings are coarse.
        if let Some(f) = self.above_land.as_mut().filter(|_| wide) {
            f.update_finest(&self.gpu, camera.position, &camera.frustum(1.0));
        }
        let output = target.create_view(&Default::default());
        r.render(
            &self.gpu,
            &self.scene,
            &self.materials,
            &crate::renderer::View {
                camera: &camera,
                light,
                outside: true,
                indoor: glam::Vec3::ZERO,
                indoor_physical: glam::Vec3::ZERO,
                lamps_lit: true,
                sealed: false,
                far: self.above_land.as_ref().filter(|_| wide),
                rects: &seen.rects,
                heavens: None,
                lamps: &[],
                lamp_rooms: &[],
                room_boxes: &[],
                probe_lamps: &[],
                flames: &[],
                falls: &[],
                fall_distances: &[],
                fall_room: 0,
                jets: &[],
                bodies: &[],
                body_water: &[],
                model_water: &[],
                model_ground: (0, &[]),
                umbrae: &[],
                clearings: &[],
                particles: None,
                overlay: None,
                eye_room: None,
            },
            &output,
            (view.size, view.size),
        )?;
        above.pending = Some(read_back(&self.gpu, &target, view));
        above.target = Some(target);
        Ok(true)
    }

    /// The last picture [`Self::draw_above`] started, once it is back: what it shows and its
    /// RGBA rows. `None` while it is on its way or none was started.
    pub fn take_above(&mut self) -> Option<(AboveView, Vec<u8>)> {
        let above = self.above.as_mut()?;
        let ready = Arc::clone(&above.pending.as_ref()?.ready);
        if !ready.load(Ordering::Acquire) {
            let _ = self.gpu.device.poll(wgpu::PollType::Poll);
        }
        if !ready.load(Ordering::Acquire) {
            return None;
        }
        let p = above.pending.take()?;
        let row = p.view.size * 4;
        let mut out = Vec::with_capacity((row * p.view.size) as usize);
        if let Ok(bytes) = p.buffer.slice(..).get_mapped_range() {
            for y in 0..p.view.size as usize {
                let start = y * p.padded as usize;
                out.extend_from_slice(&bytes[start..start + row as usize]);
            }
        }
        p.buffer.unmap();
        Some((p.view, out))
    }

    /// Lets the renderer, its pictures and its far land go, while nothing above is wanted.
    pub fn drop_above(&mut self) {
        self.above = None;
        self.above_land = None;
    }

    /// Whether the renderer for [`Self::draw_above`] is made.
    #[must_use]
    pub fn above_made(&self) -> bool {
        self.above.is_some()
    }
}

/// Copies `texture` to a buffer mapped once the copy is done.
fn read_back(gpu: &crate::Gpu, texture: &wgpu::Texture, view: AboveView) -> Pending {
    let padded = (view.size * 4).div_ceil(256) * 256;
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("above readback"),
        size: u64::from(padded) * u64::from(view.size),
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut enc = gpu.device.create_command_encoder(&Default::default());
    enc.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(view.size),
            },
        },
        texture.size(),
    );
    gpu.queue.submit([enc.finish()]);
    let ready = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&ready);
    buffer.slice(..).map_async(wgpu::MapMode::Read, move |r| {
        if r.is_ok() {
            flag.store(true, Ordering::Release);
        }
    });
    Pending {
        view,
        buffer,
        padded,
        ready,
    }
}
