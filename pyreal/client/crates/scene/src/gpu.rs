//! The presentation on the engine: the device and its window, the world drawn by `pyreal-engine`
//! from the runtime's world state ([`crate::bridge`]), the UI drawn into the engine's UI picture
//! ([`pyreal_engine::overlay`]), and the preview spaces ([`crate::previews`]).
//!
//! The world itself (what is loaded, the body, the objects and their motion) is the runtime's
//! [`pyreal_client_runtime::sim_present::SimPresentation`]: this presentation holds one, forwards the world's lifetime to it, and
//! draws the world state it builds. A frame is: `start_frame` (the UI's list begins),
//! `draw_scene` (the engine's scene is made to say what the world says, and the camera and the
//! light are taken), `draw_overlay` (the UI's triangles and previews), `end_frame` (the UI's
//! picture is drawn, the engine draws the world under it to the back buffer, which goes to the
//! window).

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use pyreal_client_contract::overlay::{
    GroundMarker, OverlayDepth, OverlayItem, OverlayReleased, OverlayTexture, PopoutPicture,
    PreviewSpace as PreviewId,
};
use pyreal_client_contract::window::WindowHandles;
use pyreal_client_runtime::present::{PresentError, Presentation, Scene, SceneMut};
use pyreal_client_runtime::render_prefs::RenderPreferences;
use pyreal_client_runtime::sim_present::SimPresentation;
use pyreal_client_runtime::world_state::WorldState;
use pyreal_dat::RetailDatStore;
use pyreal_engine::overlay::{Blend, Overlay, Sampling, Vertex};
pub use pyreal_engine::pack::EnginePack;
use pyreal_engine::world::AssetLoader;
use pyreal_engine::{Camera, Engine, Gpu, PoolSizes, SkyLight};
use pyreal_primitives::{DataId, Inset, ObjectId, Viewport};

use crate::bridge::{Bridge, Reach};
use crate::previews::Previews;

/// The projection [`SceneRenderer::screen_point`] gives a point's depth by: `z / w` from 0 at
/// `MARK_NEAR` metres to 1 at `MARK_FAR`.
const MARK_NEAR: f32 = 0.1;
const MARK_FAR: f32 = 2000.0;

/// A depth as [`SceneRenderer::screen_point`] gives it, as metres from the eye.
fn depth_metres(z: f32) -> f32 {
    MARK_FAR * MARK_NEAR / (MARK_FAR - z.clamp(0.0, 1.0) * (MARK_FAR - MARK_NEAR))
}

/// A half float's value.
fn half_to_f32(h: u16) -> f32 {
    let sign = if h & 0x8000 != 0 { -1.0 } else { 1.0 };
    let exp = i32::from((h >> 10) & 0x1F);
    let frac = f32::from(h & 0x3FF);
    sign * match exp {
        0 => frac * 2f32.powi(-24),
        31 => f32::INFINITY,
        e => (1.0 + frac / 1024.0) * 2f32.powi(e - 15),
    }
}

/// A linear value as an sRGB-encoded byte, clamped to SDR white.
fn srgb_byte(v: f32) -> u8 {
    let v = v.clamp(0.0, 1.0);
    let s = if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * pyreal_primitives::num::math::powf(v, 1.0 / 2.4) - 0.055
    };
    u8::try_from(pyreal_primitives::num::to_i32(s * 255.0 + 0.5).clamp(0, 255)).unwrap_or(255)
}

/// How many frames old a pick's answer may be and still be given.
const PICK_FRESH: u64 = 3;

/// How long the radar's renderer for the world from above is kept once nothing asks for it.
const ABOVE_KEPT: std::time::Duration = std::time::Duration::from_secs(60);

/// How soon the world from above is drawn again while the world about it is still loading.
const ABOVE_RELOAD: std::time::Duration = std::time::Duration::from_secs(1);
/// How often the world is drawn unseen behind portal space once the landing is placed.
const WARM_GAP: std::time::Duration = std::time::Duration::from_millis(250);

/// The key of the first-pixel picture in the overlay.
const FIRST_PIXEL_KEY: u64 = u64::MAX - 1;
/// One white texel, which the world's marks are drawn with.
const WHITE_KEY: u64 = u64::MAX - 2;
/// Preview spaces' pictures in the overlay, from here up.
const PREVIEW_KEYS: u64 = u64::MAX - 64;

/// Preview space `space`'s picture `view` laid into `rect` of a frame `size` big on `overlay`.
pub(crate) fn lay_preview(
    overlay: &mut Overlay,
    space: PreviewId,
    view: wgpu::TextureView,
    rect: Viewport,
    size: (u32, u32),
) {
    let key = PREVIEW_KEYS + space as u64;
    overlay.insert_view(key, view);
    let (w, h) = (size.0.max(1), size.1.max(1));
    #[allow(clippy::cast_precision_loss)]
    let ndc = |x: u32, y: u32| {
        [
            x as f32 / w as f32 * 2.0 - 1.0,
            1.0 - y as f32 / h as f32 * 2.0,
        ]
    };
    let (x0, y0) = (rect.x, rect.y);
    let (x1, y1) = (rect.x + rect.width, rect.y + rect.height);
    let v = |p: [f32; 2], u: f32, t: f32| Vertex {
        position: [p[0], p[1], 0.0],
        colour: 0xFFFF_FFFF,
        uv: [u, t],
        grey: 0.0,
    };
    let quad = [
        v(ndc(x0, y0), 0.0, 0.0),
        v(ndc(x1, y0), 1.0, 0.0),
        v(ndc(x1, y1), 1.0, 1.0),
        v(ndc(x0, y0), 0.0, 0.0),
        v(ndc(x1, y1), 1.0, 1.0),
        v(ndc(x0, y1), 0.0, 1.0),
    ];
    overlay.push(
        key,
        Blend::Premultiplied,
        Sampling {
            point: true,
            wrap_u: false,
            wrap_v: false,
        },
        &quad,
        None,
    );
}

/// A failure of the presentation's device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceError(pub String);

impl std::fmt::Display for DeviceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for DeviceError {}

/// Why the driver lost the device (a Windows TDR, a GPU reset), once it has.
static DEVICE_LOST: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// A frame's GPU time from which it is logged as slow, ms: a driver resets the GPU at about 2 s.
pub const SLOW_GPU_MS: f64 = 250.0;
/// The least time between two slow-frame lines.
const SLOW_GPU_QUIET: std::time::Duration = std::time::Duration::from_secs(10);

/// Whether the loss was logged and kept ([`SceneRenderer::end_frame`]).
static LOSS_REPORTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether the world is drawn unseen this frame behind portal space: once the landing is in and
/// all of it placed, every [`WARM_GAP`].
fn draws_unseen(
    state: Option<pyreal_client_contract::teleport::TeleportAnimState>,
    pending: usize,
    since_last: Option<std::time::Duration>,
) -> bool {
    use pyreal_client_contract::teleport::TeleportAnimState as S;
    matches!(state, Some(S::TunnelContinue | S::TunnelFadeOut))
        && pending == 0
        && since_last.is_none_or(|t| t >= WARM_GAP)
}

/// Why the graphics device was lost, when it was: the run ends at the frame that sees it.
#[must_use]
pub fn device_lost() -> Option<&'static str> {
    DEVICE_LOST.get().map(String::as_str)
}

/// Whether a panic's message is wgpu unwrapping its device lost: `hal::DeviceError::Lost`, as
/// `Result::unwrap` words it (wgpu-core 31's `PendingWrites::activate`, and its other unwraps of
/// a device call).
#[must_use]
pub fn is_device_lost_panic(message: &str) -> bool {
    message.ends_with("`Err` value: Lost")
}

impl From<pyreal_engine::EngineError> for DeviceError {
    fn from(e: pyreal_engine::EngineError) -> Self {
        Self(e.to_string())
    }
}

impl From<DeviceError> for PresentError {
    fn from(e: DeviceError) -> Self {
        PresentError(e.0)
    }
}

/// A pick's answer: the viewport point asked, the object there, the frame it was read in and how
/// far the drawn surface there is (`None` for the sky).
type PickAnswer = ((f32, f32), ObjectId, u64, Option<f32>);

/// The teleport aim at `hit`, metres from the world's south-west corner and the camera's distance
/// from it: its landblock and the spot in it. `None` off the world's 255 blocks a side.
#[must_use]
pub fn tele_aim_at(hit: (glam::Vec3, f32)) -> Option<pyreal_client_contract::overlay::TeleAim> {
    let (g, distance) = hit;
    let block = (g.truncate() / 192.0).floor();
    if !(0.0..255.0).contains(&block.x) || !(0.0..255.0).contains(&block.y) {
        return None;
    }
    let local = g.truncate() - block * 192.0;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // 0 to 254
    let (bx, by) = (block.x as u32, block.y as u32);
    Some(pyreal_client_contract::overlay::TeleAim {
        cell: bx << 24 | by << 16,
        x: local.x,
        y: local.y,
        z: g.z,
        distance,
    })
}

/// A colour packed `0xAARRGGBB` as the engine packs its highlights' (`0xAABBGGRR`).
#[must_use]
pub const fn packed_rgba(argb: u32) -> u32 {
    let (a, r, g, b) = (
        argb >> 24,
        (argb >> 16) & 0xFF,
        (argb >> 8) & 0xFF,
        argb & 0xFF,
    );
    r | g << 8 | b << 16 | a << 24
}

/// The engine's navigation mark for `mark`, laid at `at` in render space.
#[must_use]
pub fn nav_mark_draw(
    mark: &pyreal_client_contract::overlay::NavMark,
    at: glam::Vec3,
) -> pyreal_engine::renderer::NavMarkDraw {
    use pyreal_client_contract::overlay::NavGlyph;
    use pyreal_engine::renderer::nav_glyph;
    pyreal_engine::renderer::NavMarkDraw {
        at,
        radius: mark.radius,
        colour: packed_rgba(mark.colour),
        glyph: match mark.glyph {
            NavGlyph::Point => nav_glyph::POINT,
            NavGlyph::Pause => nav_glyph::PAUSE,
            NavGlyph::Portal => nav_glyph::PORTAL,
            NavGlyph::Recall => nav_glyph::RECALL,
            NavGlyph::Jump => nav_glyph::JUMP,
            NavGlyph::Use => nav_glyph::USE,
            NavGlyph::Chat => nav_glyph::CHAT,
        },
        heading: mark.heading,
        next: mark.next,
        joined: mark.joined,
        draped: mark.draped,
        along: mark.along,
        ring_weight: mark.ring_weight,
        trail_weight: mark.trail_weight,
    }
}

/// Where a navigation mark in `cell`, at `at` in render space, is laid ([`place_lift`]): up with
/// the drawn land, and over the water, as a route recorded wading lies at the feet under it. With the character in a dungeon (`sealed`) it stays,
/// as a route file names a dungeon's floor by the land cell over it, often the sea's.
#[must_use]
pub fn nav_mark_place(
    land: Option<&pyreal_engine::land::LandField>,
    cell: pyreal_primitives::CellId,
    at: glam::Vec3,
    sealed: bool,
) -> glam::Vec3 {
    at + glam::Vec3::Z * place_lift(land, cell, at, sealed)
}

/// How far above `at` in render space a mark on it in `cell` is drawn, metres: moved with Landscape
/// Smoothing's drawn land as a body there is, and on the water, whose surface stays where it is,
/// up to it. Nought for a dungeon's floor named by the land cell over it: with the character in a
/// dungeon (`sealed`), or well under dry land.
#[must_use]
pub fn place_lift(
    land: Option<&pyreal_engine::land::LandField>,
    cell: pyreal_primitives::CellId,
    at: glam::Vec3,
    sealed: bool,
) -> f32 {
    let Some(land) = land.filter(|_| cell.is_outdoor() && !sealed) else {
        return 0.0;
    };
    let p = at.truncate();
    if land.water_at(p).is_some_and(|(_, inside)| inside > 0.0) {
        return land.over_water(at).z - at.z;
    }
    match land.drawn_height(p) {
        // Never under the drawn land, the wet sand where a body stands sunk included.
        Some(ground) if land.height_at(p).is_some_and(|g| g - at.z <= UNDER_LAND) => {
            land.lift(at).max(ground - at.z)
        }
        _ => 0.0,
    }
}

/// How far under the land a place no longer stands on it, metres: deeper than retail's physics
/// sinks a body by the water.
const UNDER_LAND: f32 = 1.5;

/// Whether the character is in a room with no way to see outside: a dungeon.
fn in_sealed_room(ws: &WorldState) -> bool {
    ws.character.as_ref().is_some_and(|c| {
        let cell = c.position().cell;
        !cell.is_outdoor() && !ws.cell_seen_outside(cell)
    })
}

/// How far over the drawn land a navigation mark stands on something, metres.
const NAV_RAISED: f32 = 1.5;

/// Whether a navigation mark at `at` in render space stands over the land, on a bridge or a roof.
#[must_use]
pub fn nav_mark_raised(land: Option<&pyreal_engine::land::LandField>, at: glam::Vec3) -> bool {
    land.and_then(|l| l.drawn_height(at.truncate()))
        .is_some_and(|g| at.z - g > NAV_RAISED)
}

/// Keep the frame's own ambient light for the plugins, the room's in one sealed from the sky, and
/// lay the floor a plugin asked for under it.
fn floor_ambient(light: SkyLight, open_to_sky: bool, look: &Look) -> SkyLight {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // 0 to 255
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
    let a = pyreal_engine::renderer::world_ambient(&light, open_to_sky);
    look.world_ambient
        .set(Some(byte(a.x) << 16 | byte(a.y) << 8 | byte(a.z)));
    let floor = look.ambient_floor.get();
    #[allow(clippy::cast_precision_loss)] // a byte
    let channel = |shift: u32| ((floor >> shift) & 0xFF) as f32 / 255.0;
    light.floored(glam::Vec3::new(channel(16), channel(8), channel(0)))
}

/// What the scene views read beside the world state: the selection the runtime names, the pick
/// read off the last frame, the frame rate and the game viewport.
#[derive(Debug, Default)]
pub struct Look {
    selected: Cell<Option<ObjectId>>,
    /// The selection's number in the engine, as the last scene handed it over.
    selected_number: Cell<Option<u32>>,
    /// A frame has drawn a part of the selection since the runtime last asked.
    selected_drawn: Cell<bool>,
    /// The last pick's answer: the viewport point it was asked at and the object there.
    picked: Cell<Option<PickAnswer>>,
    /// The frames drawn, which an answer is dated by: one older than [`PICK_FRESH`] frames is not
    /// given.
    frame: Cell<u64>,
    /// A point the runtime asked about that the last pick did not answer: picked after the frame.
    wanted: Cell<Option<(f32, f32)>>,
    viewport: Cell<Option<Viewport>>,
    /// The render preferences in force, for the field of view.
    prefs: RefCell<RenderPreferences>,
    /// The weather's sound as the last drawn frame left it.
    weather_sound: Cell<pyreal_audio::WeatherSound>,
    /// Thunder due now, waiting for the sound's next drain.
    thunder: RefCell<Vec<pyreal_client_runtime::audio::SoundTrigger>>,
    /// The floor under the world's ambient light a plugin asked for, `0xRRGGBB` (0 for none).
    ambient_floor: Cell<u32>,
    /// The world's own ambient light the last frame drew, `0xRRGGBB`, before the floor.
    world_ambient: Cell<Option<u32>>,
}

impl Look {
    /// The last pick's object and drawn distance, when it was asked at `at` and is fresh.
    fn answer_at(&self, at: (f32, f32)) -> Option<(ObjectId, Option<f32>)> {
        let (p, id, when, distance) = self.picked.get()?;
        ((p.0 - at.0).abs() < 1.0
            && (p.1 - at.1).abs() < 1.0
            && self.frame.get().saturating_sub(when) <= PICK_FRESH)
            .then_some((id, distance))
    }

    /// The field of view the world is drawn with on a `width` x `height` back buffer: the game
    /// field of view over the game viewport's aspect, as the client's `view_params` takes it.
    #[must_use]
    pub fn fov_y(&self, width: u32, height: u32) -> f32 {
        let prefs = self.prefs.borrow();
        let vp = self.viewport.get().unwrap_or(Viewport {
            x: 0,
            y: 0,
            width,
            height,
        });
        #[allow(clippy::cast_precision_loss)]
        let (fw, fh) = (width.max(1) as f32, height.max(1) as f32);
        let display = prefs.aspect().display_aspect_ratio(fw, fh);
        #[allow(clippy::cast_precision_loss)]
        let aspect = pyreal_client_contract::camera::compute_aspect_for_viewport(
            vp.width.max(1) as f32,
            vp.height.max(1) as f32,
            display,
            false,
        );
        prefs.fov_y(aspect)
    }
}

/// The scene as the frame reads it: the runtime's world view, with the field of view, the
/// viewport, the frame rate, the selection and the pick this presentation knows.
struct View<'a, S: ?Sized> {
    inner: Box<S>,
    look: &'a Look,
    size: (u32, u32),
}

impl<S: ?Sized + Scene> std::fmt::Debug for View<'_, S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("View").finish_non_exhaustive()
    }
}

macro_rules! view_reads {
    ($inner:ty) => {
        impl Scene for View<'_, $inner> {
            fn world(&self) -> &WorldState {
                self.inner.world()
            }
            fn world_light(&self) -> Option<pyreal_client_runtime::frame_hook::WorldLight> {
                let own = self.look.world_ambient.get()?;
                Some(pyreal_client_runtime::frame_hook::WorldLight::floored(
                    own,
                    self.look.ambient_floor.get(),
                ))
            }
            fn character(&self) -> Option<&pyreal_client_runtime::character::Character> {
                self.inner.character()
            }
            fn census(&self) -> pyreal_client_runtime::present::SceneCensus {
                self.inner.census()
            }
            fn server_object_count(&self) -> usize {
                self.inner.server_object_count()
            }
            fn viewer_cell_id(&self) -> Option<pyreal_primitives::CellId> {
                self.inner.viewer_cell_id()
            }
            fn viewer_block(&self) -> Option<(i32, i32)> {
                self.inner.viewer_block()
            }
            fn loading_near_viewer(&self) -> bool {
                self.inner.loading_near_viewer()
            }
            fn blocks_pending(&self) -> usize {
                self.inner.blocks_pending()
            }
            fn interior_batches(&self) -> usize {
                self.inner.interior_batches()
            }
            fn game_date_time(&self) -> Option<(String, String)> {
                self.inner.game_date_time()
            }
            fn render_preferences(&self) -> RenderPreferences {
                *self.look.prefs.borrow()
            }
            fn server_object_frame(&self, id: ObjectId) -> Option<pyreal_primitives::Frame> {
                self.inner.server_object_frame(id)
            }
            fn effective_viewport(&self, width: u32, height: u32) -> Viewport {
                self.look.viewport.get().unwrap_or(Viewport {
                    x: 0,
                    y: 0,
                    width,
                    height,
                })
            }
            fn view_params(
                &self,
                width: u32,
                height: u32,
            ) -> pyreal_client_contract::camera::ViewParams {
                pyreal_client_contract::camera::ViewParams {
                    viewport: self.effective_viewport(width, height),
                    fov_y_rad: self.look.fov_y(width, height),
                    ..pyreal_client_contract::camera::ViewParams::default()
                }
            }
            fn as_pick_scene(&self) -> &dyn pyreal_client_runtime::pick::PickScene {
                self
            }
            fn take_selected_part_drawn(&self) -> bool {
                self.look.selected_drawn.replace(false)
            }
            fn set_selected_object_id(&self, id: Option<ObjectId>) {
                self.look.selected.set(id);
            }
            fn listener(&self) -> pyreal_audio::Listener {
                self.inner.listener()
            }
            fn terrain_neighbourhood(&self) -> pyreal_audio::TerrainNeighbourhood {
                self.inner.terrain_neighbourhood()
            }
            fn character_sound_table(&self) -> Option<DataId> {
                self.inner.character_sound_table()
            }
            fn weather_sound(&self) -> pyreal_audio::WeatherSound {
                self.look.weather_sound.get()
            }
            fn sound_room(&self) -> pyreal_audio::Room {
                self.inner.sound_room()
            }
            fn region(&self) -> &pyreal_assets::Region {
                self.inner.region()
            }
        }

        impl pyreal_client_runtime::pick::PickScene for View<'_, $inner> {
            fn viewer(&self) -> pyreal_primitives::Frame {
                self.inner.as_pick_scene().viewer()
            }
            fn object_frame(&self, id: ObjectId) -> Option<pyreal_primitives::Frame> {
                self.inner.as_pick_scene().object_frame(id)
            }
            fn fov_y_rad(&self, screen: (u32, u32)) -> f32 {
                self.look.fov_y(screen.0, screen.1)
            }
            fn local_body(&self) -> Option<pyreal_client_runtime::pick::LocalBody> {
                self.inner.as_pick_scene().local_body()
            }
            fn object_part_frames(&self, id: ObjectId) -> Option<Vec<pyreal_primitives::Frame>> {
                self.inner.as_pick_scene().object_part_frames(id)
            }
            fn picked(&self, at: (f32, f32)) -> Option<ObjectId> {
                let _ = self.size;
                // Asked again whatever the answer, so it stays a frame or two old.
                self.look.wanted.set(Some(at));
                self.look.answer_at(at).map(|a| a.0)
            }
            fn drawn_distance(&self, at: (f32, f32)) -> Option<f32> {
                self.look.answer_at(at).and_then(|a| a.1)
            }
            fn picture_coming(&self) -> bool {
                true
            }
        }
    };
}

view_reads!(dyn Scene + '_);
view_reads!(dyn SceneMut + '_);

impl SceneMut for View<'_, dyn SceneMut + '_> {
    fn world_mut(&mut self) -> &mut WorldState {
        self.inner.world_mut()
    }
    fn set_ambient_floor(&mut self, floor: u32) {
        self.look.ambient_floor.set(floor & 0x00FF_FFFF);
    }
    fn take_sound_events(&mut self) -> Vec<pyreal_client_runtime::audio::SoundTrigger> {
        let mut v = self.inner.take_sound_events();
        v.append(&mut self.look.thunder.borrow_mut());
        v
    }
    fn update(
        &mut self,
        input: pyreal_client_runtime::camera::CameraInput,
        character: pyreal_client_runtime::character::CharacterInput,
        now: pyreal_primitives::LocalTime,
        dt: f32,
    ) {
        self.inner.update(input, character, now, dt);
    }
    fn apply_camera_translucency(&mut self) {
        self.inner.apply_camera_translucency();
    }
    fn release_landscape_for_teleport(&mut self, destination: pyreal_primitives::LandblockId) {
        self.inner.release_landscape_for_teleport(destination);
    }
    /// The body's particle manager emptied and the script played on it, as the barber's Apply
    /// does for a special heritage.
    fn replace_player_particle_script(&mut self, script: DataId) -> bool {
        let Some(character) = self.inner.world().character.as_ref() else {
            return false;
        };
        let mut driver = character.driver_mut();
        driver.particles = pyreal_animation::ParticleManager::default();
        // Heritage 10's two no-crown scripts are zero: the old manager still goes.
        script.0 == 0 || driver.play_script_id(script)
    }
    fn set_environment_override_state(
        &mut self,
        state: pyreal_client_runtime::environment::EnvironmentOverrideState,
    ) {
        self.inner.set_environment_override_state(state);
    }
    fn sync_environment_override_flags(&mut self) {
        self.inner.sync_environment_override_flags();
    }
    fn set_always_daylight(&mut self, on: bool) -> bool {
        self.inner.set_always_daylight(on)
    }
}

/// What the last frames took, for the report and the meter.
#[derive(Debug, Clone, Default)]
pub struct FrameTimes {
    /// The processor's time from `draw_scene` to the frame's submission, ms.
    pub cpu_ms: f64,
    /// The engine's GPU span of the last timed frame, ms.
    pub gpu_ms: f64,
    pub frames: u64,
    /// Each frame's period (from one frame's start to the next's) and the GPU span read then, the
    /// newest [`Self::KEPT`] at most; the first is row `dropped` of the run.
    pub history: Vec<(f64, f64)>,
    /// Rows let go from the front of `history`.
    pub dropped: usize,
    last_start: Option<std::time::Instant>,
}

impl FrameTimes {
    /// The most rows `history` keeps; half are let go when it fills.
    pub const KEPT: usize = 200_000;

    /// Adds a frame's row, letting the oldest half go when `history` is full.
    pub fn record(&mut self, period_ms: f64, gpu_ms: f64) {
        if self.history.len() >= Self::KEPT {
            self.history.drain(..Self::KEPT / 2);
            self.dropped += Self::KEPT / 2;
        }
        self.history.push((period_ms, gpu_ms));
    }

    /// Rows recorded in the run so far.
    #[must_use]
    pub fn recorded(&self) -> usize {
        self.dropped + self.history.len()
    }

    /// The rows from row `from` of the run on, those still kept.
    #[must_use]
    pub fn rows_since(&self, from: usize) -> &[(f64, f64)] {
        self.history
            .get(from.saturating_sub(self.dropped)..)
            .unwrap_or_default()
    }

    /// The median frame period and the median and 95th percentile GPU span, ms, of the frames
    /// after the first `skip` of the run; and how many frames that is.
    #[must_use]
    pub fn summary(&self, skip: usize) -> Option<(usize, f64, f64, f64)> {
        let rows = self.history.get(skip.saturating_sub(self.dropped)..)?;
        if rows.is_empty() {
            return None;
        }
        let pick = |mut v: Vec<f64>, p: f64| {
            v.sort_by(f64::total_cmp);
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                clippy::cast_precision_loss
            )]
            let i = ((v.len() - 1) as f64 * p).round() as usize;
            v[i]
        };
        let period: Vec<f64> = rows.iter().map(|r| r.0).collect();
        let gpu: Vec<f64> = rows.iter().map(|r| r.1).filter(|g| *g > 0.0).collect();
        let (g50, g95) = if gpu.is_empty() {
            (0.0, 0.0)
        } else {
            (pick(gpu.clone(), 0.5), pick(gpu, 0.95))
        };
        Some((rows.len(), pick(period, 0.5), g50, g95))
    }

    /// Every frame's period and GPU span, ms, a row a frame under a header, for `--frame-times`.
    #[must_use]
    pub fn table(&self) -> String {
        use std::fmt::Write as _;
        let mut out = String::from("frame\tperiod_ms\tgpu_ms\n");
        for (i, (period, gpu)) in self.history.iter().enumerate() {
            let _ = writeln!(out, "{}\t{period:.3}\t{gpu:.3}", self.dropped + i + 1);
        }
        out
    }
}

/// The presentation: see the module header.
pub struct SceneRenderer {
    pub gpu: Gpu,
    surface: Option<Arc<wgpu::Surface<'static>>>,
    /// Android: the window the surface was made on (see `follow_android_window`).
    #[cfg(target_os = "android")]
    android_window: Option<std::ptr::NonNull<std::ffi::c_void>>,
    /// Held by whoever puts a frame on the window or configures it: this thread, or the portal
    /// thread while portal space is up.
    presenting: Arc<std::sync::Mutex<()>>,
    config: Option<wgpu::SurfaceConfiguration>,
    format: wgpu::TextureFormat,
    /// Boxed, as is this renderer: start-up's frames on the main thread would hold copies of it.
    pub engine: Box<Engine>,
    /// Bumped whenever the engine is made again (another set of dats), which the preview spaces'
    /// meshes are made in.
    generation: u64,
    /// The engine is the least one, kept while Low-Power draws nothing of the world.
    resting: bool,
    preview_pass: pyreal_engine::preview::PreviewPass,
    /// The world, built and stepped by the runtime.
    pub sim: SimPresentation,
    store: Option<Arc<RetailDatStore>>,
    pub loader: AssetLoader,
    pack: Option<Arc<EnginePack>>,
    /// The base pack built into the client, drawn alone when no pack is chosen.
    base: Option<Arc<EnginePack>>,
    /// The pack chosen to draw over the base, kept while Enhanced Assets is off.
    chosen: Option<Arc<EnginePack>>,
    /// Enhanced Assets: whether any pack is drawn, and the loader's polish.
    assets: bool,
    /// Surface capabilities a headless renderer stands in for a window's, for tests.
    offered_caps: Option<wgpu::SurfaceCapabilities>,
    /// The start-up packs opening on their own thread, joined before anything reads a pack.
    opening: Option<std::thread::JoinHandle<Opened>>,
    pub bridge: Option<Bridge>,
    overlay: Overlay,
    /// The popped-out windows' surfaces, drawn as each frame ends.
    popouts: crate::popout::Popouts,
    // ORDER-OK: looked up by key.
    overlay_keys: BTreeMap<OverlayTexture, u64>,
    next_key: u64,
    pub previews: Previews,
    size: (u32, u32),
    back: Option<wgpu::Texture>,
    /// The camera and the light `draw_scene` took for this frame, when it draws the world.
    frame: Option<(Camera, SkyLight)>,
    world_hidden: bool,
    pub view_distance: Option<f32>,
    /// The teleport's moment while it runs.
    portal_look: Option<pyreal_client_contract::teleport::PortalLook>,
    /// When the runtime handed over `portal_look`, which the portal thread carries on from.
    portal_look_at: std::time::Instant,
    /// Trips through portal space so far, numbering each.
    portal_trips: u32,
    /// The colour of the portal stepped through, taken as the trip began.
    portal_colour: Option<glam::Vec3>,
    /// Portal space drawn by the engine (the tunnel flown through) in place of the swirl.
    pub portal_enhanced: bool,
    portal: Arc<std::sync::Mutex<pyreal_engine::portal::PortalSpace>>,
    /// Portal space drawn and shown on a thread of its own, with a window.
    portal_thread: Option<pyreal_engine::portal::PortalThread>,
    /// When the last frame ended while the portal thread had the screen, to pace this thread.
    paced: Option<std::time::Instant>,
    /// The world was on screen as the teleport began.
    portal_from_world: bool,
    world_drawn_last: bool,
    /// When the world was last drawn unseen behind portal space.
    warmed: Option<std::time::Instant>,
    warm_frames: u32,
    /// This frame's world is drawn to `unseen_target`, not the screen.
    unseen: bool,
    unseen_target: Option<wgpu::Texture>,
    /// The portal lights behind the screens before the world, while they ask for it, and its clock.
    backdrop: bool,
    /// The world list is up: the engine rests there ([`Self::set_world_list`]).
    world_list: bool,
    drift: Option<pyreal_engine::drift::Drift>,
    drift_clock: f64,
    drift_last: Option<std::time::Instant>,
    inset: Option<Inset>,
    first_pixel: bool,
    pub world_marks: Vec<crate::marks::WorldMark>,
    /// The filled triangles drawn in the world this frame, after the marks.
    pub world_fills: Vec<crate::marks::WorldFill>,
    ground_markers: Vec<GroundMarker>,
    /// The pictures laid on the ground at places (a journey's end), drawn each frame.
    ground_marks: Vec<pyreal_client_contract::overlay::GroundMark>,
    /// The bands drawn through the world (a plugin's path, a journey's trail), over the marks.
    world_bands: Vec<pyreal_client_contract::overlay::WorldBand>,
    waypoint_ring: Option<pyreal_client_contract::overlay::WaypointRing>,
    beacon: crate::beacon::BeaconState,
    /// The places [`Self::set_awake`] gave.
    awake: Vec<pyreal_client_contract::overlay::AwakePlace>,
    /// The navigation marks asked for, laid on the ground each frame.
    nav_marks: Vec<pyreal_client_contract::overlay::NavMark>,
    /// The land's passability asked for, coloured on the ground each frame.
    land_shade: Box<crate::land_shade::LandShadeState>,
    pub look: Look,
    /// Thunder on its way: when it is heard (the engine's clock), which peal and how loud.
    thunder_due: Vec<(f64, u32, f32)>,
    /// The last frame's lightning, so a strike is heard once.
    last_strike: Option<u64>,
    /// The pick asked for after the last frame, at that viewport point, and what turns its
    /// render-space point into metres from the world's south-west corner (added).
    pick_at: Option<(f32, f32)>,
    pick_base: glam::Vec2,
    /// The window pixel an administrator's teleport aims at, and the place drawn there, metres
    /// from the world's south-west corner, with its distance.
    tele_aim: Option<(f32, f32)>,
    tele_hit: Option<(glam::Vec3, f32)>,
    /// The radar's ask for the world from above, the ask last drawn, this frame's drawing and the
    /// newest picture.
    above_ask: Option<pyreal_client_contract::overlay::AboveAsk>,
    above_drawn: Option<pyreal_client_contract::overlay::AboveAsk>,
    /// How much of the world was loaded when the last picture was drawn, and when.
    above_world: Option<((u64, u32), std::time::Instant)>,
    above_job: Option<(
        pyreal_client_contract::overlay::AboveAsk,
        pyreal_engine::above::AboveView,
        pyreal_engine::SkyLight,
        (u64, u32),
    )>,
    above_picture: Option<std::sync::Arc<pyreal_client_contract::overlay::AbovePicture>>,
    above_idle: Option<std::time::Instant>,
    sync: (bool, bool),
    hidden: bool,
    /// When the surface last turned hidden, for the log.
    hidden_since: Option<std::time::Instant>,
    /// The surface was made again because it said it was suboptimal.
    remade_for_suboptimal: bool,
    pub times: FrameTimes,
    frame_started: Option<std::time::Instant>,
    /// The settings the render preferences were last applied as.
    applied: Option<crate::settings::Settings>,
    /// Where the eye was last frame, in the engine's space.
    last_eye: Option<glam::Vec3>,
    /// How far that was over the client's own camera.
    eye_lift: glam::Vec3,
    /// When the world was last drawn, for the engine's clock.
    last_render: Option<std::time::Instant>,
    /// `PYREAL_FRAME_LOG`: a line a frame (times, where the eye is, what is loaded), for a run's
    /// traversal measured offline.
    frame_log: Option<std::io::BufWriter<std::fs::File>>,
    /// Last timed frame's UI Blur passes and composite, ms on the device.
    ui_blur_ms: (f64, f64),
    /// Where the eye stood this frame, its block and the loaded world, for the frame log.
    frame_note: String,
    /// What the frame did besides its passes, for the hitch reports.
    work: pyreal_client_runtime::report::PresentWork,
    /// When a slow GPU frame was last logged, and the slow frames not logged since.
    slow_logged: Option<std::time::Instant>,
    slow_unlogged: u32,
    /// `PYREAL_FLY=vx,vy,lift`: the eye carried at a steady speed (metres a second of the
    /// engine's clock) and lifted, for a run's traversal measured offline.
    fly: Option<glam::Vec3>,
    /// `PYREAL_UNSETTLED=1`: with no window, each frame streams and dresses as the windowed
    /// client's do, for a played run measured offline.
    unsettled: bool,
    /// The ray-tracing builders' warm-up ([`pyreal_engine::rt::warm_up`]), run on a thread of its
    /// own from the start: when it began, and whether it is done.
    warm_up: Option<(std::time::Instant, Arc<std::sync::atomic::AtomicBool>)>,
}

/// How long the shaders' preparation runs before the screens say so: a warm driver cache is done
/// well within it, so a player only ever sees the note when the wait is real.
pub const PREPARING_NOTE_AFTER: std::time::Duration = std::time::Duration::from_millis(1500);

impl Drop for SceneRenderer {
    /// What the run added to the pipeline cache (pipelines made as the world first needed them) is
    /// kept for the next.
    fn drop(&mut self) {
        if self.gpu.cache.is_some() {
            log_cache_save(self.gpu.save_pipeline_cache());
        }
    }
}

impl std::fmt::Debug for SceneRenderer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SceneRenderer")
            .field("size", &self.size)
            .field("bridge", &self.bridge)
            .finish_non_exhaustive()
    }
}

/// The start-up packs a thread opened: the base, and the one chosen over it.
#[derive(Default)]
struct Opened {
    base: Option<Arc<EnginePack>>,
    chosen: Option<Arc<EnginePack>>,
}

/// Opens the pack at `path`, over `base` when given, logged under `what`.
fn open_pack(
    what: &str,
    path: &Path,
    base: Option<&EnginePack>,
    added: bool,
) -> Option<Arc<EnginePack>> {
    let started = std::time::Instant::now();
    match EnginePack::open_over(path, base.map(|b| &*b.pack), added) {
        Ok(p) => {
            tracing::info!(
                "{what} {} ({}) opened in {:.0} ms",
                p.pack.name,
                p.pack.hash,
                started.elapsed().as_secs_f64() * 1e3
            );
            match &p.sharing {
                Ok(Some(s)) => tracing::info!(
                    "{what}: its models' arrays, {} MiB, {} {}, shared with other clients",
                    s.bytes >> 20,
                    if s.written { "written to" } else { "read from" },
                    s.file.display()
                ),
                Ok(None) => {}
                Err(e) => tracing::warn!("{what}: its models' arrays are this client's alone: {e}"),
            }
            Some(Arc::new(p))
        }
        Err(e) => {
            tracing::warn!("the {what} {} would not open: {e}", path.display());
            None
        }
    }
}

/// What the start-up packs' thread opened; nothing when it panicked.
fn join_opening(h: std::thread::JoinHandle<Opened>) -> Opened {
    h.join().unwrap_or_else(|_| {
        tracing::warn!("the art packs' thread failed: drawn without them");
        Opened::default()
    })
}

/// The pipeline cache's save, logged.
fn log_cache_save(saved: Option<(std::path::PathBuf, std::io::Result<usize>)>) {
    match saved {
        Some((file, Ok(bytes))) if bytes > 0 => {
            tracing::debug!(
                "pipeline cache, {bytes} bytes, written to {}",
                file.display()
            );
        }
        Some((file, Err(e))) => {
            tracing::warn!(
                "the pipeline cache could not be written to {}: {e}",
                file.display()
            );
        }
        _ => {}
    }
}

/// Keep the art packs' shared model arrays in `dir`, one copy for every client that opens a pack
/// ([`pyreal_art_pack::shared`]). Set before a pack opens.
pub fn keep_pack_arrays_in(dir: impl Into<std::path::PathBuf>) {
    crate::art_pack::shared::keep_in(dir);
}

/// Keep the device's pipeline cache in `dir` between runs, for this build (`version`: anything
/// that changes with a build). Set before the renderer is made; see
/// [`pyreal_engine::pipeline_cache`].
pub fn keep_pipeline_cache_in(dir: impl Into<std::path::PathBuf>, version: &str) {
    pyreal_engine::pipeline_cache::set_dir(dir, version);
}

/// Reads a device loss the last run kept in the settings folder `dir`
/// ([`pyreal_engine::gpu_reset`]). Set before the renderer is made.
pub fn watch_for_resets_in(dir: impl Into<std::path::PathBuf>) -> pyreal_engine::gpu_reset::Start {
    let s = pyreal_engine::gpu_reset::start(dir);
    if s.last_lost {
        tracing::warn!("the last run's graphics device was reset");
    }
    if s.watching {
        tracing::info!(
            "a graphics device was reset this week: Direct3D 12 keeps its removal record, and \
             objects are drawn one at a time"
        );
    }
    let asked = pyreal_engine::diagnose::get().words();
    if !asked.is_empty() {
        tracing::warn!("diagnose.txt asks for: {}", asked.join(" "));
    }
    s
}

/// What start-up made on this thread or is making on another.
enum Made<'s, T> {
    #[cfg_attr(windows, allow(dead_code))]
    Here(T),
    #[cfg_attr(not(windows), allow(dead_code))]
    There(std::thread::ScopedJoinHandle<'s, T>),
}

impl<T> Made<'_, T> {
    fn is_finished(&self) -> bool {
        match self {
            Self::Here(_) => true,
            Self::There(h) => h.is_finished(),
        }
    }

    fn join(self) -> T {
        match self {
            Self::Here(t) => t,
            Self::There(h) => h.join().unwrap_or_else(|p| std::panic::resume_unwind(p)),
        }
    }
}

fn engine_on(
    gpu: &Gpu,
    format: wgpu::TextureFormat,
    sizes: PoolSizes,
) -> Result<Box<Engine>, DeviceError> {
    let mut engine = Box::new(Engine::new(gpu.clone(), sizes, format)?);
    if engine.renderer.bulk_draws {
        tracing::info!("objects are drawn in bulk");
    } else {
        tracing::warn!(
            "objects are drawn one at a time: diagnose.txt, a recent reset or a failed check"
        );
    }
    // Only server objects are picked on their translucent surfaces; a static's leaves the pick
    // to what is behind it, as retail's ray never tests one.
    engine.renderer.pick_from = crate::bridge::SERVER_NUMBERS;
    if let Some(e) = fixed_exposure() {
        engine.renderer.exposure = pyreal_engine::renderer::Exposure::Manual(e);
    }
    Ok(engine)
}

/// The pools for `gpu`'s kind of adapter ([`PoolSizes::for_device`]).
fn device_pools(gpu: &Gpu) -> PoolSizes {
    let kind = gpu.adapter.get_info().device_type;
    if kind == wgpu::DeviceType::IntegratedGpu {
        tracing::info!("integrated GPU: a 512 MiB picture budget");
    }
    PoolSizes::for_device(kind)
}

/// `PYREAL_EXPOSURE`: a fixed exposure in place of the eye's adaptation, for screenshots.
fn fixed_exposure() -> Option<f32> {
    std::env::var("PYREAL_EXPOSURE")
        .ok()
        .and_then(|v| v.trim().parse::<f32>().ok())
        .filter(|e| e.is_finite() && *e > 0.0)
}

/// The window's format: a float one in extended linear sRGB for HDR Output, an sRGB one otherwise.
#[must_use]
pub(crate) fn output_format(caps: &wgpu::SurfaceCapabilities, hdr: bool) -> wgpu::TextureFormat {
    let float = wgpu::TextureFormat::Rgba16Float;
    if hdr
        && caps
            .color_spaces(float)
            .contains(wgpu::SurfaceColorSpaces::EXTENDED_SRGB_LINEAR)
    {
        return float;
    }
    caps.formats
        .iter()
        .copied()
        .find(wgpu::TextureFormat::has_srgb_suffix)
        .unwrap_or(wgpu::TextureFormat::Bgra8UnormSrgb)
}

/// The window's configuration: `format` at `size`, waiting on the display when `vsync`.
pub(crate) fn surface_configuration(
    caps: &wgpu::SurfaceCapabilities,
    format: wgpu::TextureFormat,
    size: (u32, u32),
    vsync: bool,
) -> wgpu::SurfaceConfiguration {
    wgpu::SurfaceConfiguration {
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | (caps.usages & wgpu::TextureUsages::COPY_DST),
        format,
        width: size.0,
        height: size.1,
        present_mode: if vsync {
            wgpu::PresentMode::AutoVsync
        } else {
            wgpu::PresentMode::AutoNoVsync
        },
        desired_maximum_frame_latency: 2,
        alpha_mode: alpha_mode(caps),
        view_formats: vec![],
        // A float output is extended linear sRGB: EDR on the Mac.
        color_space: if format == wgpu::TextureFormat::Rgba16Float {
            wgpu::SurfaceColorSpace::ExtendedSrgbLinear
        } else {
            wgpu::SurfaceColorSpace::Auto
        },
    }
}

/// The window's alpha: opaque when offered, the first offered otherwise.
#[must_use]
fn alpha_mode(caps: &wgpu::SurfaceCapabilities) -> wgpu::CompositeAlphaMode {
    let opaque = wgpu::CompositeAlphaMode::Opaque;
    if caps.alpha_modes.contains(&opaque) {
        return opaque;
    }
    caps.alpha_modes
        .first()
        .copied()
        .unwrap_or(wgpu::CompositeAlphaMode::Auto)
}

impl SceneRenderer {
    /// The device, drawing to `window` when there is one and to an offscreen back buffer
    /// otherwise, `width` by `height`.
    ///
    /// # Errors
    /// No device that can draw the engine.
    pub fn new(
        window: Option<WindowHandles>,
        width: u32,
        height: u32,
    ) -> Result<Box<Self>, DeviceError> {
        Self::new_waiting(window, width, height, None, None)
    }

    /// [`Self::new`], with the window kept alive while the pipelines are made: the `splash` (a
    /// PNG, [`crate::splash`]) drawn as soon as there is a device, and `wait` called every frame
    /// or so until the pipelines and the ray-tracing builders' warm-up are ready -- the window
    /// system's messages let through, and the window's client size back, the splash drawn again
    /// at a new one once nothing holds the device's presents. Without `wait` the splash is drawn
    /// once, the warm-up is left running behind the first screens and the window waits for the
    /// pipelines as it always did. Only Windows takes the splash and `wait`; elsewhere start-up
    /// is as [`Self::new`].
    ///
    /// # Errors
    /// As [`Self::new`].
    pub fn new_waiting(
        window: Option<WindowHandles>,
        width: u32,
        height: u32,
        splash: Option<&[u8]>,
        wait: Option<&dyn Fn() -> (u32, u32)>,
    ) -> Result<Box<Self>, DeviceError> {
        #[cfg(not(windows))]
        let (splash, wait) = {
            let _ = (splash, wait);
            (None::<&[u8]>, None::<&dyn Fn() -> (u32, u32)>)
        };
        let (gpu, surface) = match window {
            Some(w) => {
                let (gpu, surface) = Gpu::for_window(w.display, w.window)?;
                // A window's device logs what wgpu rejects rather than panicking.
                gpu.device.on_uncaptured_error(Arc::new(|e| {
                    tracing::error!("the GPU rejected a call: {e}");
                }));
                (gpu, Some(Arc::new(surface)))
            }
            None => (Gpu::headless()?, None),
        };
        if let Some(why) = &gpu.passed_over {
            tracing::warn!("no device on the first graphics backend tried ({why})");
        }
        if pyreal_engine::gpu::ray_queries_turned_off() {
            tracing::warn!("ray queries are off (PYREAL_NO_RAY_QUERIES): lamps cast no shadows");
        }
        gpu.device.set_device_lost_callback(|reason, message| {
            if reason == wgpu::DeviceLostReason::Unknown {
                tracing::error!("the graphics device was lost: {message}");
                let _ = DEVICE_LOST.set(message);
            }
        });
        let format = surface
            .as_ref()
            .map_or(wgpu::TextureFormat::Rgba8UnormSrgb, |s| {
                output_format(&s.get_capabilities(&gpu.adapter), false)
            });
        match &gpu.cache_start {
            pyreal_engine::pipeline_cache::Start::None => {}
            pyreal_engine::pipeline_cache::Start::Empty => {
                tracing::info!("pipeline cache: none kept yet; starting an empty one");
            }
            pyreal_engine::pipeline_cache::Start::Read(f) => {
                tracing::info!("pipeline cache read from {}", f.display());
            }
            pyreal_engine::pipeline_cache::Start::Refused(f, why) => {
                tracing::info!(
                    "pipeline cache {} not used ({why}); starting an empty one",
                    f.display()
                );
            }
        }
        // The splash, before anything slow: one small pipeline, drawn while the rest are made.
        let splash = splash
            .filter(|_| surface.is_some())
            .and_then(|png| crate::splash::Splash::new(&gpu, format, png));
        // Drawn once at each size the window takes while it waits (and again until a draw takes:
        // a window being made or minimised gives no frame to draw to).
        let mut splashed = None;
        let mut configured = None;
        let mut show_splash = |size: (u32, u32)| {
            let (Some(splash), Some(surface)) = (splash.as_ref(), surface.as_ref()) else {
                return;
            };
            if size.0 == 0 || size.1 == 0 || splashed == Some(size) {
                return;
            }
            if configured != Some(size) {
                let caps = surface.get_capabilities(&gpu.adapter);
                surface.configure(
                    &gpu.device,
                    &surface_configuration(&caps, format, size, true),
                );
                configured = Some(size);
            }
            if splash.draw(&gpu, surface, size) {
                splashed = Some(size);
            } else {
                tracing::debug!("the splash could not be drawn at {}x{}", size.0, size.1);
            }
        };
        // A window made hidden (on Windows) is shown first: what is presented to a hidden window
        // is never seen.
        show_splash(wait.map_or((width, height), |wait| wait()));
        // The ray-tracing builders compiled on a thread of their own, so the world's first frame
        // finds them ready. Nothing is presented to the window while they compile (see
        // [`pyreal_engine::rt::warm_up`]), so a window's splash stays up until they are done.
        let mut warm_thread = None;
        let warm_up = gpu.rays().then(|| {
            let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let (g, flag) = (gpu.clone(), Arc::clone(&done));
            let began = std::time::Instant::now();
            let spawned = std::thread::Builder::new()
                .name("ray warm-up".into())
                .spawn(move || {
                    pyreal_engine::rt::warm_up(&g);
                    flag.store(true, std::sync::atomic::Ordering::Release);
                    tracing::info!(
                        "ray-tracing builders ready in {} ms",
                        began.elapsed().as_millis()
                    );
                });
            match spawned {
                Ok(thread) => warm_thread = Some(thread),
                Err(_) => done.store(true, std::sync::atomic::Ordering::Release),
            }
            (began, done)
        });
        // Its thread's end, not its flag: a warm-up that panicked is as finished as one that ran.
        let warming = || warm_thread.as_ref().is_some_and(|t| !t.is_finished());
        // The engine's pipelines, the interface's and portal space's, made side by side (the
        // engine's own on a pool of threads), so a cold driver compiles them on every core. This
        // thread keeps the window: it lets the window system's messages through while it waits, so
        // the window is never "not responding", and draws the splash again when its size changes.
        let began = std::time::Instant::now();
        let (made, overlay, portal) = std::thread::scope(|s| {
            let overlay = s.spawn(|| Overlay::new(&gpu));
            // Portal space is built here, so a trip's first frame waits on no pipeline.
            let portal = s.spawn(|| {
                let mut portal = pyreal_engine::portal::PortalSpace::new(&gpu);
                portal.prepare(&gpu, format);
                portal
            });
            let make = || {
                engine_on(&gpu, format, device_pools(&gpu)).map(|engine| {
                    let preview = pyreal_engine::preview::PreviewPass::new(&gpu, &engine.materials);
                    (engine, preview)
                })
            };
            // Only Windows makes the engine on another thread, while its window is kept answering.
            #[cfg(not(windows))]
            let engine = Made::Here(make());
            #[cfg(windows)]
            let engine = Made::There(s.spawn(make));
            if let Some(wait) = wait {
                while warming()
                    || !(engine.is_finished() && overlay.is_finished() && portal.is_finished())
                {
                    let size = wait();
                    // A present waits for the warm-up's recording, the messages with it: the
                    // window keeps the splash it has, stretched, until the warm-up is done.
                    if !warming() {
                        show_splash(size);
                    }
                    std::thread::sleep(std::time::Duration::from_millis(15));
                }
            }
            (
                engine.join(),
                overlay
                    .join()
                    .unwrap_or_else(|p| std::panic::resume_unwind(p)),
                portal
                    .join()
                    .unwrap_or_else(|p| std::panic::resume_unwind(p)),
            )
        });
        let (engine, preview_pass) = made?;
        tracing::info!(
            "pipelines made in {} ms{}",
            began.elapsed().as_millis(),
            if pyreal_engine::jobs::serial_asked() {
                " (one at a time: PYREAL_SERIAL_PIPELINES)"
            } else {
                ""
            }
        );
        if let Some((read, compiled)) = pyreal_engine::pipeline_cache::dxil_counts() {
            if gpu.adapter.get_info().backend == wgpu::Backend::Dx12 {
                tracing::info!("shaders: {read} read from the DXIL cache, {compiled} compiled");
            }
        }
        // What the device compiled, kept for the next run, written off the frame's thread.
        if gpu.cache.is_some() {
            let g = gpu.clone();
            let _ = std::thread::Builder::new()
                .name("pipeline cache".into())
                .spawn(move || log_cache_save(g.save_pipeline_cache()));
        }
        let portal = Arc::new(std::sync::Mutex::new(portal));
        let presenting = Arc::default();
        // Android: no portal thread, since the window's surface is made again when
        // Android hands back the window, and the thread would keep the old one.
        let portal_thread = surface
            .as_ref()
            .filter(|_| !cfg!(target_os = "android"))
            .and_then(|s| {
                pyreal_engine::portal::PortalThread::spawn(
                    gpu.clone(),
                    Arc::clone(s),
                    Arc::clone(&presenting),
                    Arc::clone(&portal),
                )
                .map_err(|e| tracing::warn!("portal space keeps the frame's thread: {e}"))
                .ok()
            });
        let mut r = Box::new(Self {
            gpu,
            surface,
            #[cfg(target_os = "android")]
            android_window: pyreal_engine::gpu::android_window(),
            presenting,
            portal_thread,
            paced: None,
            config: None,
            format,
            engine,
            generation: 0,
            resting: false,
            preview_pass,
            sim: SimPresentation::new(width, height),
            store: None,
            loader: AssetLoader::default(),
            pack: None,
            base: None,
            chosen: None,
            assets: true,
            offered_caps: None,
            opening: None,
            bridge: None,
            overlay,
            popouts: crate::popout::Popouts::default(),
            overlay_keys: BTreeMap::new(),
            next_key: 1,
            previews: Previews::default(),
            size: (width.max(1), height.max(1)),
            back: None,
            frame: None,
            world_hidden: false,
            view_distance: None,
            portal_look: None,
            portal_look_at: std::time::Instant::now(),
            portal_trips: 0,
            portal_colour: None,
            portal_enhanced: true,
            portal,
            portal_from_world: false,
            world_drawn_last: false,
            warmed: None,
            warm_frames: 0,
            unseen: false,
            unseen_target: None,
            backdrop: false,
            world_list: false,
            drift: None,
            drift_clock: 0.0,
            drift_last: None,
            inset: None,
            first_pixel: false,
            world_marks: Vec::new(),
            world_fills: Vec::new(),
            ground_markers: Vec::new(),
            ground_marks: Vec::new(),
            world_bands: Vec::new(),
            waypoint_ring: None,
            beacon: crate::beacon::BeaconState::default(),
            awake: Vec::new(),
            nav_marks: Vec::new(),
            land_shade: Box::default(),
            look: Look::default(),
            thunder_due: Vec::new(),
            last_strike: None,
            pick_at: None,
            pick_base: glam::Vec2::ZERO,
            tele_aim: None,
            tele_hit: None,
            above_ask: None,
            above_drawn: None,
            above_world: None,
            above_job: None,
            above_picture: None,
            above_idle: None,
            sync: (false, true),
            hidden: false,
            hidden_since: None,
            remade_for_suboptimal: false,
            times: FrameTimes::default(),
            frame_started: None,
            applied: None,
            last_eye: None,
            eye_lift: glam::Vec3::ZERO,
            last_render: None,
            ui_blur_ms: (0.0, 0.0),
            frame_log: std::env::var_os("PYREAL_FRAME_LOG")
                .and_then(|p| std::fs::File::create(p).ok())
                .map(std::io::BufWriter::new),
            frame_note: String::new(),
            work: pyreal_client_runtime::report::PresentWork::default(),
            slow_logged: None,
            slow_unlogged: 0,
            fly: std::env::var("PYREAL_FLY").ok().and_then(|v| {
                let p: Vec<f32> = v.split(',').filter_map(|x| x.trim().parse().ok()).collect();
                (p.len() == 3).then(|| glam::Vec3::new(p[0], p[1], p[2]))
            }),
            unsettled: std::env::var_os("PYREAL_UNSETTLED").is_some_and(|v| v == "1"),
            warm_up,
        });
        r.configure();
        r.apply_settings();
        if r.surface.is_none() {
            // Headless frames are a sixtieth of a second apart, whatever they take to draw.
            r.engine.renderer.frame_seconds = Some(1.0 / 60.0);
        }
        Ok(r)
    }

    /// The adapter's name.
    #[must_use]
    pub fn adapter_name(&self) -> String {
        self.gpu.adapter.get_info().name
    }

    /// The adapter drawing to the window, for the quality preset chosen for it; `None` offscreen.
    #[must_use]
    pub fn graphics_adapter(
        &self,
    ) -> Option<pyreal_client_contract::options::auto_quality::Adapter> {
        use pyreal_client_contract::options::auto_quality::{Adapter, Kind};
        self.surface.as_ref()?;
        let info = self.gpu.adapter.get_info();
        Some(Adapter {
            name: info.name,
            vendor: info.vendor,
            kind: match info.device_type {
                wgpu::DeviceType::IntegratedGpu => Kind::Integrated,
                wgpu::DeviceType::DiscreteGpu => Kind::Discrete,
                wgpu::DeviceType::VirtualGpu => Kind::Virtual,
                wgpu::DeviceType::Cpu => Kind::Software,
                wgpu::DeviceType::Other => Kind::Other,
            },
        })
    }

    /// Whether the shaders are still being prepared, [`PREPARING_NOTE_AFTER`] or more after the
    /// start: the screens before the world then say so. A warm driver is done long before, and a
    /// device without ray tracing has nothing to prepare.
    #[must_use]
    pub fn preparing_shaders(&self) -> bool {
        self.warm_up.as_ref().is_some_and(|(began, done)| {
            !done.load(std::sync::atomic::Ordering::Acquire)
                && began.elapsed() >= PREPARING_NOTE_AFTER
        })
    }

    /// The graphics driver's name and version, as the device reports them; empty where it
    /// doesn't.
    #[must_use]
    pub fn driver(&self) -> String {
        let info = self.gpu.adapter.get_info();
        format!("{} {}", info.driver, info.driver_info)
            .trim()
            .to_owned()
    }

    /// The graphics API the device draws through (`Vulkan`, `Dx12`, `Metal`).
    #[must_use]
    pub fn backend(&self) -> String {
        format!("{:?}", self.gpu.adapter.get_info().backend)
    }

    fn configure(&mut self) {
        let Some(surface) = self.surface.as_ref() else {
            return;
        };
        let caps = surface.get_capabilities(&self.gpu.adapter);
        let config = surface_configuration(&caps, self.format, self.size, self.sync.1);
        {
            let _held = self
                .presenting
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            surface.configure(&self.gpu.device, &config);
        }
        self.config = Some(config);
    }

    /// The engine and the loader for `store`: kept when it is the store they were made for,
    /// made again otherwise (the meshes and pictures of other dats mean nothing here).
    fn use_store(&mut self, store: &Arc<RetailDatStore>) {
        if self.store.as_ref().is_some_and(|s| Arc::ptr_eq(s, store)) {
            return;
        }
        if self.store.is_some() {
            self.remake_engine();
            self.beacon.forget();
        }
        // High-Res Textures is fixed for a dat set before any of its textures is made: a change
        // takes effect with the next one, as the engine is made anew for it.
        let prefs = self
            .sim
            .config()
            .map_or_else(|| *self.look.prefs.borrow(), |c| c.render);
        pyreal_engine::asset::texture::set_high_res_textures(
            crate::settings::Settings::from_preferences(&prefs).high_res,
        );
        self.store = Some(Arc::clone(store));
        self.fresh_loader();
        self.apply_settings();
    }

    /// The engine made anew: nothing it holds is drawn again.
    fn remake_engine(&mut self) {
        self.remake_engine_with(device_pools(&self.gpu));
    }

    /// [`Self::remake_engine`] with pools of `sizes`.
    fn remake_engine_with(&mut self, sizes: PoolSizes) {
        match engine_on(&self.gpu, self.format, sizes) {
            Ok(e) => {
                self.engine = e;
                self.resting = false;
                if self.surface.is_none() {
                    self.engine.renderer.frame_seconds = Some(1.0 / 60.0);
                }
                self.preview_pass =
                    pyreal_engine::preview::PreviewPass::new(&self.gpu, &self.engine.materials);
                self.generation += 1;
                self.applied = None;
            }
            Err(e) => tracing::warn!("the engine could not be made again: {e}"),
        }
    }

    /// A loader for the store and the pack drawn, with empty caches.
    fn fresh_loader(&mut self) {
        self.loader = match self.pack.as_ref() {
            Some(p) => AssetLoader::with_shared_pack(Arc::clone(p)),
            None => AssetLoader::default(),
        };
        // Without Enhanced Assets the dats' models are drawn as they are.
        self.loader.polish = self.assets;
        self.loader.round_rings = self.assets;
        self.loader.lit_hearths = self.assets;
        // The pack's dated stand-ins go by the computer's own calendar.
        self.loader.today = pyreal_client_runtime::platform::clock::local_date();
        // The pack's bare-land looks go by the region's snowy ground.
        self.loader.snowy_types = self
            .bridge
            .as_ref()
            .map(|b| pyreal_engine::weather::snowy_types(&b.region));
        // The player collides with the pack's trees as they are drawn as well as retail's shapes.
        pyreal_world_data::env_cells::set_drawn_trunks(
            self.pack
                .as_ref()
                .map(|p| Arc::new(pyreal_engine::pack::drawn_trunks(&p.pack))),
        );
        // The camera stops at the caps the pack draws.
        pyreal_world_data::camera_caps::set_drawn_pieces(
            self.pack
                .as_ref()
                .map(|p| Arc::new(pyreal_engine::pack::drawn_pieces(&p.pack))),
        );
        if let Some(store) = self.store.as_ref() {
            self.engine.particles.assets = Some(Arc::new(
                pyreal_world_data::anim_assets::DatAnimAssets::new(Arc::clone(store)),
            ));
        }
    }

    /// The render preferences in force: the world's, or the defaults before one.
    #[must_use]
    pub fn render_preferences(&self) -> RenderPreferences {
        *self.look.prefs.borrow()
    }

    /// The engine's switches from the render preferences, when they changed.
    fn apply_settings(&mut self) {
        let prefs = self
            .sim
            .config()
            .map_or_else(|| *self.look.prefs.borrow(), |c| c.render);
        *self.look.prefs.borrow_mut() = prefs;
        // Ground Coloring: the land is laid again in the other colours.
        let coloring = if pyreal_client_contract::options::ground_coloring::classic() {
            pyreal_engine::ground_tint::GroundColoring::Classic
        } else {
            pyreal_engine::ground_tint::GroundColoring::ThroneOfDestiny
        };
        if self.loader.set_ground_coloring(coloring) {
            if let Some(b) = self.bridge.as_mut() {
                b.reload();
            }
        }
        // Portal Style: portals in the world whirl as the vortex, or as the original swirl.
        self.engine.particles.portals = pyreal_client_contract::options::portal_style::enhanced();
        // Detailed Faces: every head is taken again, plain or shaped, and the previews' with it.
        let faces = pyreal_client_contract::options::face_detail::on();
        if self.loader.set_face_detail(self.store.as_deref(), faces) {
            if let Some(b) = self.bridge.as_mut() {
                b.redress(&mut self.engine);
            }
            self.generation += 1;
        }
        let settings = crate::settings::Settings::from_preferences(&prefs)
            .with_effects(pyreal_client_contract::options::effects_method::method());
        // Enhanced Assets: the packs drawn or not, the engine made again and the world reloaded.
        if settings.assets != self.assets {
            self.assets = settings.assets;
            self.finish_opening();
            if self.draw_wanted_pack() {
                return;
            }
        }
        if self.applied.as_ref() == Some(&settings) {
            return;
        }
        self.choose_output(settings.hdr);
        settings.apply(&mut self.engine);
        // A window's clouds fade in over their first frames; a headless frame's are whole.
        self.engine.renderer.clouds_over_frames = self.surface.is_some();
        if let Some(b) = self.bridge.as_mut() {
            if b.reach != settings.reach || b.smoothing != settings.smoothing {
                b.reach = settings.reach;
                b.smoothing = settings.smoothing;
                b.reload();
            }
        }
        if self.sync.1 != settings.vsync {
            self.sync.1 = settings.vsync;
            self.configure();
        }
        self.applied = Some(settings);
    }

    /// HDR Output: a window whose display can show past SDR white takes a float surface in
    /// extended linear sRGB (EDR on the Mac), the engine's tone curve reaching the display's
    /// headroom. A change makes the engine again on the new format and loads the world again.
    fn choose_output(&mut self, hdr: bool) {
        let want = match (self.surface.as_ref(), self.offered_caps.as_ref()) {
            (Some(surface), _) => output_format(&surface.get_capabilities(&self.gpu.adapter), hdr),
            (None, Some(caps)) => output_format(caps, hdr),
            (None, None) => return,
        };
        if want == self.format {
            return;
        }
        match engine_on(&self.gpu, want, device_pools(&self.gpu)) {
            Ok(e) => {
                self.engine = e;
                self.resting = false;
                if self.surface.is_none() {
                    self.engine.renderer.frame_seconds = Some(1.0 / 60.0);
                }
                self.preview_pass =
                    pyreal_engine::preview::PreviewPass::new(&self.gpu, &self.engine.materials);
                self.generation += 1;
                self.format = want;
                self.back = None;
                self.applied = None;
                self.configure();
                if self.store.is_some() {
                    self.fresh_loader();
                }
                if let Some(b) = self.bridge.as_ref() {
                    self.bridge = Some(b.again());
                }
                tracing::info!("the window draws to {want:?}");
            }
            Err(e) => tracing::warn!("the engine could not draw to {want:?}: {e}"),
        }
    }

    /// The player's saved render preferences, before any world is loaded (a world brings its own).
    pub fn use_saved_render_preferences(&mut self, prefs: RenderPreferences) {
        if self.sim.config().is_none() {
            *self.look.prefs.borrow_mut() = prefs;
            self.apply_settings();
        }
    }

    /// The format the window (or the back buffer) is drawn to.
    #[must_use]
    pub fn output_format_in_use(&self) -> wgpu::TextureFormat {
        self.format
    }

    /// A headless renderer's stand-in for a window's surface capabilities, for tests.
    #[cfg(feature = "test-support")]
    pub fn offer_surface_capabilities(&mut self, caps: wgpu::SurfaceCapabilities) {
        self.offered_caps = Some(caps);
    }

    /// The display's headroom over SDR white, for an EDR output (1 otherwise), read now and then.
    fn track_headroom(&mut self) {
        if self.format != wgpu::TextureFormat::Rgba16Float || !self.times.frames.is_multiple_of(30)
        {
            return;
        }
        let Some(surface) = self.surface.as_ref() else {
            return;
        };
        let h = surface
            .display_hdr_info(&self.gpu.adapter)
            .headroom
            .and_then(|h| h.current)
            .unwrap_or(1.0);
        self.engine.renderer.headroom = h.clamp(1.0, 16.0);
    }

    /// Opens the base pack built into the client on a thread, drawn under the pack chosen and
    /// alone without one; every world loaded after draws it.
    pub fn open_base_pack(&mut self, path: &Path) {
        if !path.exists() {
            tracing::info!("no base art pack at {}: drawn without", path.display());
            return;
        }
        self.finish_opening();
        let path = path.to_path_buf();
        self.spawn_opening(move || Opened {
            base: open_pack("base art pack", &path, None, false),
            chosen: None,
        });
    }

    /// Whether the start-up packs are still opening on their thread.
    #[must_use]
    pub fn packs_opening(&self) -> bool {
        self.opening.as_ref().is_some_and(|h| !h.is_finished())
    }

    /// The base pack built into the client, which a pack chosen is drawn over.
    pub fn base_pack(&mut self) -> Option<Arc<pyreal_engine::pack::ArtPack>> {
        self.finish_opening();
        self.base.as_ref().map(|b| Arc::clone(&b.pack))
    }

    /// Opens the art pack chosen at start-up over the base pack, on the base's thread when it
    /// is still opening; every world loaded after draws it.
    pub fn open_art_pack(&mut self, path: &Path) {
        if !path.exists() {
            tracing::info!("no art pack at {}: drawn without", path.display());
            return;
        }
        let path = path.to_path_buf();
        let before = self.opening.take();
        let base = self.base.clone();
        self.spawn_opening(move || {
            let mut opened = before.map_or_else(|| Opened { base, chosen: None }, join_opening);
            opened.chosen = match crate::art_pack::packed::added_pack_problem(&path) {
                Some(e) => {
                    tracing::warn!("the art pack would not open: {e}");
                    None
                }
                None => open_pack("art pack", &path, opened.base.as_deref(), true),
            };
            opened
        });
    }

    /// Runs `open` on the start-up packs' thread, or on this one when no thread starts.
    fn spawn_opening(&mut self, open: impl FnOnce() -> Opened + Send + 'static) {
        let job = Arc::new(std::sync::Mutex::new(Some(open)));
        let theirs = Arc::clone(&job);
        let spawned = std::thread::Builder::new()
            .name("art-pack-open".into())
            .spawn(move || {
                let open = theirs.lock().ok().and_then(|mut j| j.take());
                open.map(|f| f()).unwrap_or_default()
            });
        match spawned {
            Ok(h) => self.opening = Some(h),
            Err(e) => {
                tracing::warn!("the art packs open on the frame's thread: {e}");
                let open = job.lock().ok().and_then(|mut j| j.take());
                if let Some(f) = open {
                    self.install_opened(f());
                }
            }
        }
    }

    /// The start-up packs, drawn from now on once their thread has opened them (waited for).
    fn finish_opening(&mut self) {
        if let Some(h) = self.opening.take() {
            self.install_opened(join_opening(h));
        }
    }

    /// The start-up packs opened: the base kept, and the one chosen drawn (the base without one).
    /// Nothing has been drawn through the loader before (each reader joins first), so the engine
    /// is kept.
    fn install_opened(&mut self, opened: Opened) {
        if let Some(base) = opened.base {
            self.base = Some(base);
        }
        if opened.chosen.is_some() {
            self.chosen = opened.chosen;
        }
        let pack = self.wanted_pack();
        if self.pack.is_none() && pack.is_some() {
            self.pack = pack;
            self.fresh_loader();
            self.apply_settings();
        }
    }

    /// Draws `pack` from now on, or the base pack alone (the dats alone without one): with a
    /// world loaded, the engine is made again and the world loaded again round the eye, so
    /// nothing of the last pack stays.
    pub fn use_art_pack(&mut self, pack: Option<Arc<EnginePack>>) {
        self.finish_opening();
        self.chosen = pack;
        self.draw_wanted_pack();
    }

    /// The pack to draw: the one chosen, else the base; none without Enhanced Assets.
    fn wanted_pack(&self) -> Option<Arc<EnginePack>> {
        if !self.assets {
            return None;
        }
        self.chosen.clone().or_else(|| self.base.clone())
    }

    /// Draws [`Self::wanted_pack`] from now on, the world loaded again round the eye; whether it
    /// changed.
    fn draw_wanted_pack(&mut self) -> bool {
        let pack = self.wanted_pack();
        let same = match (&self.pack, &pack) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if same && self.loader.polish == self.assets {
            return false;
        }
        self.pack = pack;
        if self.store.is_some() {
            self.remake_engine();
        }
        self.fresh_loader();
        if let Some(b) = self.bridge.as_ref() {
            self.bridge = Some(b.again());
        }
        self.apply_settings();
        true
    }

    /// The art pack drawn: its name and hash.
    #[must_use]
    pub fn art_pack(&self) -> Option<(String, String)> {
        self.pack
            .as_ref()
            .map(|p| (p.pack.name.clone(), p.pack.hash.clone()))
    }

    // -------------------------------------------------------------------------------------------
    // the frame
    // -------------------------------------------------------------------------------------------

    pub fn start_frame(&mut self) {
        if self
            .opening
            .as_ref()
            .is_some_and(std::thread::JoinHandle::is_finished)
        {
            self.finish_opening();
        }
        self.track_headroom();
        self.overlay.begin();
        self.frame = None;
        let now = std::time::Instant::now();
        if let Some(last) = self.times.last_start.replace(now) {
            let gpu_ms = self.times.gpu_ms;
            self.times
                .record(now.duration_since(last).as_secs_f64() * 1e3, gpu_ms);
        }
        self.frame_started = Some(now);
        self.work = pyreal_client_runtime::report::PresentWork::default();
    }

    pub fn set_game_viewport(&mut self, viewport: Option<Viewport>) {
        self.look.viewport.set(viewport);
        self.sim.set_game_viewport(viewport);
    }

    /// The engine's scene made to say what `ws` says, and the frame's camera and light taken.
    /// Low-Power's rest: the engine made again at its least ([`PoolSizes::resting`], no world,
    /// no screen targets and no shadow atlas) and the loader's caches let go, so the world's
    /// pools, pictures and frames are given back while nothing of it is drawn. The next world
    /// drawn wakes it ([`Self::wake`]), loading the land again round the viewer.
    pub fn rest(&mut self) {
        if self.resting || self.store.is_none() {
            return;
        }
        let before = self.graphics_memory();
        self.remake_engine_with(PoolSizes::resting());
        self.resting = true;
        self.fresh_loader();
        if let Some(b) = self.bridge.as_ref() {
            self.bridge = Some(b.again());
        }
        // The old engine's last writes hold its buffers until a submission takes them.
        self.gpu.queue.submit([]);
        self.gpu.wait();
        tracing::info!(
            "Low-Power: the engine rests, graphics memory {} to {}",
            before,
            self.graphics_memory()
        );
    }

    /// The graphics memory held now, for the log: the device's figure where it gives one, else
    /// the engine's own count.
    fn graphics_memory(&self) -> String {
        let mib = |b: u64| b / (1 << 20);
        match pyreal_engine::memory::device_memory(&self.gpu) {
            Some(d) => format!("{} MiB ({})", mib(d.used), d.api),
            None => format!(
                "{} MiB (the engine's count)",
                mib(self.engine.memory_use(&self.loader).total())
            ),
        }
    }

    /// The engine made in full again after [`Self::rest`], its settings applied.
    fn wake(&mut self) {
        if !self.resting {
            return;
        }
        let at = std::time::Instant::now();
        self.remake_engine();
        self.fresh_loader();
        if let Some(b) = self.bridge.as_ref() {
            self.bridge = Some(b.again());
        }
        self.apply_settings();
        tracing::info!(
            "Low-Power: the engine woke in {} ms, graphics memory {}; the land loads again",
            at.elapsed().as_millis(),
            self.graphics_memory()
        );
    }

    /// Whether the engine rests ([`Self::rest`]).
    #[must_use]
    pub fn resting(&self) -> bool {
        self.resting
    }

    pub fn draw_scene(&mut self, ws: Option<&WorldState>) {
        if !self.world_list {
            self.wake();
        }
        self.frame = None;
        self.look.frame.set(self.look.frame.get() + 1);
        // What DLSS and FSR said last frame: which one runs, or why one cannot.
        for line in pyreal_engine::vendor_scale::take_notes() {
            tracing::info!("upscaler: {line}");
        }
        // The last pick's answer, once it is back.
        if let Some(answer) = self.engine.renderer.take_pick(&self.gpu) {
            if let Some(at) = self.pick_at.take() {
                if self.tele_aim.is_some() {
                    self.tele_hit = answer
                        .point
                        .zip(answer.distance)
                        .map(|(p, d)| (p + self.pick_base.extend(0.0), d));
                }
                let id = answer
                    .object
                    .and_then(|n| self.bridge.as_ref()?.object_of(n))
                    .unwrap_or(ObjectId(0));
                self.look
                    .picked
                    .set(Some((at, id, self.look.frame.get(), answer.distance)));
            }
        }
        // The screens before the world show the portal lights, not a world kept from the game.
        if self.backdrop && self.portal_frame().is_none() {
            return;
        }
        // Behind portal space the land and objects still stream, so the destination loads while
        // the tunnel or the swirl plays; nothing of it is drawn.
        let behind_portal = self.world_hidden;
        if behind_portal && self.portal_look.is_none() {
            return;
        }
        let (Some(ws), Some(bridge)) = (ws, self.bridge.as_mut()) else {
            if self.first_pixel {
                self.push_first_pixel();
            }
            return;
        };
        // Once the landing is in, the world is drawn now and then where no one sees it, so its
        // first frame in sight builds nothing.
        let warm = behind_portal
            && draws_unseen(
                self.portal_look.map(|l| l.state),
                bridge.stream_stats().pending,
                self.warmed.map(|t| t.elapsed()),
            );
        let fallback = self.sim.config().map_or((0, 0), |c| {
            pyreal_world_data::landblock::block_xy(c.landblock)
        });
        let (w, h) = self.size;
        let mut fov = self.look.fov_y(w, h);
        if let Some(d) = self.view_distance {
            fov = pyreal_client_contract::camera::set_vdst(d).0;
        }
        // The fade back in opens from the collapsed view to the game's: both are drawn unseen.
        if warm {
            self.warm_frames = self.warm_frames.wrapping_add(1);
            if self.warm_frames % 2 == 1 {
                let d = pyreal_client_contract::teleport::timing::COLLAPSED_VIEW_DISTANCE;
                fov = pyreal_client_contract::camera::set_vdst(d).0;
            } else {
                fov = self.look.fov_y(w, h);
            }
        }
        let mut eye = ws.camera.frame();
        if let Some(v) = self.fly {
            #[allow(clippy::cast_possible_truncation)]
            let t = self.engine.renderer.clock as f32;
            let at = glam::Vec2::new(eye.origin.x, eye.origin.y) + v.truncate() * t;
            let block = (at / 192.0).floor();
            bridge.nudge = (
                pyreal_primitives::num::floor_to_i32(block.x),
                pyreal_primitives::num::floor_to_i32(block.y),
            );
            let local = at - block * 192.0;
            eye.origin.x = local.x;
            eye.origin.y = local.y;
            eye.origin.z += v.z;
        }
        bridge.staged = self.portal_look.is_some();
        let t = std::time::Instant::now();
        bridge.prepare(
            &mut self.engine,
            &mut self.loader,
            ws,
            fallback,
            glam::Vec2::new(eye.origin.x, eye.origin.y),
        );
        self.work.stream_ms += pyreal_engine::frame_work::ms_since(t);
        note_stream(&mut self.work, bridge);
        let offset = bridge.offset();
        #[allow(clippy::cast_precision_loss)]
        let far = (bridge.reach.radius.max(bridge.reach.far) as f32 + 0.5) * 192.0;
        let mut camera = crate::bridge::camera(&eye, offset, fov, far, ws.viewer_cell());
        let unlifted = camera.position;
        if camera.cell.is_none() {
            let feet = ws
                .character
                .as_ref()
                .filter(|c| pyreal_physics::landdefs::is_outdoors(c.position().cell))
                .map(|c| crate::bridge::frame_point(&c.render_frame()) + offset);
            if let Some(land) = self.engine.land.as_ref() {
                camera.position += crate::bridge::camera_lift(land, camera.position, feet);
            }
            let surface = self
                .engine
                .water_surface_at(camera.position.truncate(), camera.position);
            camera.position += crate::bridge::water_lift(camera.position, surface);
        }
        self.eye_lift = camera.position - unlifted;
        let t = std::time::Instant::now();
        // Faces made off the frame taken on, and detail no near player drew let go.
        self.loader.tick_faces(&mut self.engine, &bridge.store);
        self.loader.tick_sparks(&mut self.engine, &bridge.store);
        if bridge.awake != self.awake {
            bridge.awake.clone_from(&self.awake);
        }
        bridge.sync(&mut self.engine, &mut self.loader, ws, camera.position);
        self.work.sync_ms += pyreal_engine::frame_work::ms_since(t);
        let retail =
            self.engine.renderer.calibration == pyreal_engine::renderer::Calibration::Retail;
        let open_to_sky = ws.viewer_cell().is_none_or(|c| {
            self.engine.cells.slot_of(c.0).map_or_else(
                || ws.cell_seen_outside(c),
                |slot| self.engine.room_open_to_sky(slot),
            )
        });
        let light = crate::bridge::light(&bridge.region, ws, retail);
        let light = floor_ambient(light, open_to_sky, &self.look);
        let downfall = crate::bridge::fall(ws);
        hear_weather(
            &self.engine.renderer.weather,
            self.engine.renderer.clock,
            pyreal_client_runtime::world_build::BlockResidency::sound_room(ws),
            [
                self.engine
                    .land
                    .as_ref()
                    .map_or_else(Default::default, |l| {
                        let (sin, cos) = pyreal_primitives::num::math::sin_cosf(camera.yaw);
                        let right = glam::Vec2::new(cos, sin);
                        pyreal_engine::falls::heard(
                            &l.brinks,
                            &self.engine.loud_falls,
                            camera.position,
                            right,
                        )
                    }),
                {
                    let (sin, cos) = pyreal_primitives::num::math::sin_cosf(camera.yaw);
                    pyreal_engine::fountains::heard(
                        &self.engine.particles,
                        camera.position,
                        glam::Vec2::new(cos, sin),
                    )
                },
            ],
            &mut self.thunder_due,
            &mut self.last_strike,
            &self.look,
        );
        let weather = &mut self.engine.renderer.weather;
        weather.sends(downfall);
        weather.snowy_types = pyreal_engine::weather::snowy_types(&bridge.region);
        self.loader.snowy_types = Some(weather.snowy_types);
        weather.soft_types = pyreal_engine::weather::soft_types(&bridge.region);
        weather.hard_types = pyreal_engine::weather::hard_types(&bridge.region);
        weather.glowing_types = pyreal_engine::lava::glowing_types(&bridge.region);
        self.engine.renderer.atmosphere.cloud_knobs = crate::bridge::cloud_knobs(&ws.clouds);
        let (year, day, time_of_day) = ws.game_time();
        self.engine.renderer.atmosphere.moon_phases = crate::bridge::moon_phases(
            &ws.moons,
            pyreal_client_runtime::moon::calendar_days(year, day, time_of_day),
        );
        if self.times.frames.is_multiple_of(600) {
            tracing::debug!(
                "the engine's camera at {:.2} (centre {:?}), yaw {:.3}, pitch {:.3}, vertical field of view {:.1} degrees, cell {:?}",
                camera.position,
                bridge.centre(),
                camera.yaw,
                camera.pitch,
                camera.fov_y.to_degrees(),
                camera.cell
            );
        }
        // The selection, the hover and the ring.
        let selected = self.look.selected.get();
        let number = selected.and_then(|id| bridge.number_of(id));
        self.look.selected_number.set(number);
        // The ring is the interface's ground marker (the last one, the outer ring): under its
        // object, as wide as the marker asks of the object's selection radius, in its tint.
        let marker = self.ground_markers.last().copied();
        let ring = marker.and_then(|m| {
            let (frame, parts_radius) = if Some(m.object) == ws.player_object {
                let c = ws.character.as_ref()?;
                let r = c
                    .driver()
                    .part_array
                    .setup
                    .as_ref()
                    .map(|s| s.selection_sphere.radius);
                (c.render_frame(), r)
            } else {
                let o = ws.objects.get(&m.object).filter(|o| o.drawn)?;
                let driver = o.sim.driver.borrow();
                let parts = &driver.part_array;
                let r = parts
                    .setup
                    .as_ref()
                    .map(|s| s.selection_sphere.radius * parts.scale.z);
                (o.frame, r)
            };
            let r = parts_radius.filter(|r| *r > 0.05).unwrap_or(0.5) * m.scale;
            Some((
                crate::bridge::frame_point(&frame) + offset,
                r.clamp(0.2, 8.0),
            ))
        });
        let colour = marker.map_or(0, |m| packed_rgba(m.tint));
        let hovered = self
            .look
            .picked
            .get()
            .filter(|(_, _, when, _)| self.look.frame.get().saturating_sub(*when) <= PICK_FRESH)
            .map(|(_, id, _, _)| id)
            .filter(|id| ws.shows_hover(*id))
            .and_then(|id| bridge.number_of(id));
        // While a teleport aims, the pointer's pick is its, and nothing is hovered.
        let hovered = hovered.filter(|_| self.tele_aim.is_none());
        self.engine.renderer.tele =
            self.tele_hit
                .filter(|_| self.tele_aim.is_some())
                .map(|(g, _)| {
                    let (vx, vy) = bridge.viewer();
                    #[allow(clippy::cast_precision_loss)]
                    let corner = glam::Vec3::new((vx * 192) as f32, (vy * 192) as f32, 0.0);
                    pyreal_engine::renderer::TeleMark {
                        at: g - corner + offset,
                    }
                });
        self.engine.renderer.selection = pyreal_engine::renderer::Selection {
            selected: number.or_else(|| marker.and_then(|m| bridge.number_of(m.object))),
            hovered: hovered.filter(|h| Some(*h) != number),
            ring,
            colour,
        };
        // The waypoint's ring round the player's feet, or with no player on the ground under the
        // camera, its arrow the way to the waypoint.
        self.engine.renderer.waypoint = self.waypoint_ring.and_then(|w| {
            let (at, around) = match (&ws.character, w.camera_height) {
                (Some(c), _) => (
                    crate::bridge::frame_point(&c.render_frame()) + offset,
                    ws.player_object.and_then(|id| bridge.number_of(id)),
                ),
                (None, Some(h)) => (camera.position - glam::Vec3::Z * h, None),
                (None, None) => return None,
            };
            let (sin, cos) = (
                pyreal_primitives::num::math::sinf(w.bearing),
                pyreal_primitives::num::math::cosf(w.bearing),
            );
            Some(pyreal_engine::renderer::WaypointMark {
                at,
                radius: w.radius,
                way: glam::Vec2::new(sin, cos),
                around,
            })
        });
        // The waypoint's beacon, on the land where the waypoint is.
        let (vx, vy) = bridge.viewer();
        #[allow(clippy::cast_precision_loss)]
        let corner = offset.truncate() - glam::Vec2::new((vx * 192) as f32, (vy * 192) as f32);
        self.engine.renderer.beacon = self.beacon.frame(
            &bridge.store,
            &bridge.region,
            self.engine.land.as_ref(),
            corner,
            self.engine.renderer.clock,
        );
        // The land's passability round the character, from the original land.
        self.engine.renderer.land_shade = self.land_shade.frame(ws.character.as_ref(), offset);
        // The navigation marks, where the character's own frame puts their places.
        self.engine.renderer.nav.clear();
        let sealed = in_sealed_room(ws);
        // Whether the mark before lies on the land, and whether it stands over it.
        let mut before = (false, false);
        for m in &self.nav_marks {
            let at = ws.character.as_ref().map_or_else(
                || bridge.point_of(&m.at, ws),
                |c| crate::bridge::frame_point(&c.render_frame_of(m.at)) + offset,
            );
            let land = self.engine.land.as_ref();
            let raised = m.draped && nav_mark_raised(land, at);
            let mut draw = nav_mark_draw(m, nav_mark_place(land, m.at.cell, at, sealed));
            // Over a bridge or a roof, and on a dungeon's floor, the trail runs from mark to mark.
            draw.draped &= !sealed && !(before.0 && (before.1 || raised));
            before = (m.draped, raised);
            if !self.engine.renderer.nav.push(draw) {
                break;
            }
        }
        // The client's viewer light, two metres over the player.
        self.engine.viewer = ws
            .character
            .as_ref()
            .map(|c| crate::bridge::frame_point(&c.render_frame()) + offset + glam::Vec3::Z * 2.0);
        // A camera that jumps (a teleport, a portal, a recentred world) starts the temporal
        // history again rather than smearing the last place into the new one.
        let jumped = self
            .last_eye
            .is_none_or(|p| p.distance(camera.position) > 30.0);
        if jumped {
            self.engine.renderer.temporal.reset();
        }
        self.last_eye = Some(camera.position);
        if self.frame_log.is_some() {
            let c = &bridge.counts;
            let s = bridge.stream_stats();
            self.frame_note = format!(
                "{:?} {:.1} {:.1} {:.1} reloads {} ({:.1} ms) prepare {:.2} ms switches {} ({:.1} ms) rebases {} pending {} trees {} ({} {} worst {:.1} {:?}) evictions {} placed {} removed {}",
                bridge.centre(),
                camera.position.x,
                camera.position.y,
                camera.position.z,
                c.reloads,
                c.reload_ms,
                c.prepare_ms,
                s.switches,
                s.switch_ms,
                s.rebases,
                s.pending,
                s.tree_blocks,
                s.trees_asked,
                s.trees_planned,
                s.worst_step_ms,
                s.worst_step,
                s.evictions,
                s.blocks_placed,
                s.blocks_removed,
            );
        }
        if behind_portal && !warm {
            // The sync's particles are for a frame that isn't drawn.
            self.engine.particles.forget_gathered();
            return;
        }
        if warm {
            self.warmed = Some(std::time::Instant::now());
            self.unseen = true;
        }
        // A new ask, or the same once more of the world has loaded since it was drawn.
        let world = self.bridge.as_ref().map_or((0, 0), |b| {
            let s = b.stream_stats();
            (
                self.engine.land_serial + s.blocks_placed + s.blocks_removed,
                self.engine.scene.cull_range().static_count,
            )
        });
        let loaded = self
            .above_world
            .is_some_and(|(was, at)| was != world && at.elapsed() >= ABOVE_RELOAD);
        let due = self
            .above_ask
            .filter(|a| self.above_drawn != Some(*a) || loaded);
        // A wide one waits for the ground past the exact cells.
        let (engine, loader) = (&mut self.engine, &mut self.loader);
        let due = due.filter(|a| {
            a.across / 2.0 <= pyreal_engine::above::EXACT_REACH
                || self
                    .bridge
                    .as_mut()
                    .is_some_and(|b| b.land_above(engine, loader, a))
        });
        self.above_job = due.zip(self.bridge.as_ref()).map(|(a, b)| {
            let view = pyreal_engine::above::AboveView {
                centre: b.point_of(&a.at, ws),
                across: a.across,
                size: a.size,
            };
            (a, view, crate::bridge::noon(&b.region, ws), world)
        });
        self.frame = Some((camera, light));
        self.push_marks(ws);
    }

    /// The world's marks (a front end's lines and dots), laid over the world under the interface:
    /// each point where it stands on the screen, a line a strip of its width between them, a dot a
    /// square. Each is hidden wherever the world stands in front of it, unless it asks to stay on
    /// top.
    fn push_marks(&mut self, ws: &WorldState) {
        self.push_bands(ws);
        if self.world_marks.is_empty() && self.world_fills.is_empty() {
            return;
        }
        if !self.overlay.contains(WHITE_KEY) {
            self.overlay
                .upload(&self.gpu, WHITE_KEY, 1, 1, &[vec![255, 255, 255, 255]]);
        }
        let (w, h) = self.size;
        #[allow(clippy::cast_precision_loss)]
        let (fw, fh) = (w.max(1) as f32, h.max(1) as f32);
        let ndc = |x: f32, y: f32, d: f32| [x / fw * 2.0 - 1.0, 1.0 - y / fh * 2.0, d];
        let (mut in_world, mut on_top) = (Vec::new(), Vec::new());
        for mark in &self.world_marks {
            // Where each point stands on the screen, and how far from the eye (metres).
            let screen: Vec<(glam::Vec2, f32)> = mark
                .points
                .iter()
                .filter_map(|p| self.screen_point(ws, glam::Vec3::from(*p)))
                .map(|(x, y, z)| (glam::Vec2::new(x, y), depth_metres(z)))
                .collect();
            let half = mark.width.max(1.0) * 0.5;
            let out = if mark.on_top {
                &mut on_top
            } else {
                &mut in_world
            };
            let mut quad = |c: [(glam::Vec2, f32); 4]| {
                for i in [0, 1, 2, 0, 2, 3] {
                    let (p, d) = c[i];
                    out.push(Vertex {
                        position: ndc(p.x, p.y, d),
                        colour: mark.color,
                        uv: [0.5, 0.5],
                        grey: 0.0,
                    });
                }
            };
            if let [(p, d)] = screen.as_slice() {
                let e = glam::Vec2::splat(half);
                quad([
                    (*p - e, *d),
                    (*p + glam::Vec2::new(e.x, -e.y), *d),
                    (*p + e, *d),
                    (*p + glam::Vec2::new(-e.x, e.y), *d),
                ]);
            }
            for pair in screen.windows(2) {
                let ((a, da), (b, db)) = (pair[0], pair[1]);
                let n = (b - a).perp().normalize_or_zero() * half;
                quad([(a - n, da), (b - n, db), (b + n, db), (a + n, da)]);
            }
        }
        // The filled triangles, after the marks: a triangle with a corner behind the eye is left
        // out.
        for fill in &self.world_fills {
            let out = if fill.on_top {
                &mut on_top
            } else {
                &mut in_world
            };
            for tri in fill.vertices.as_chunks::<3>().0 {
                let corners: Vec<Vertex> = tri
                    .iter()
                    .filter_map(|(p, colour)| {
                        let (x, y, z) = self.screen_point(ws, glam::Vec3::from(*p))?;
                        Some(Vertex {
                            position: ndc(x, y, depth_metres(z)),
                            colour: *colour,
                            uv: [0.5, 0.5],
                            grey: 0.0,
                        })
                    })
                    .collect();
                if corners.len() == 3 {
                    out.extend(corners);
                }
            }
        }
        for v in &mut on_top {
            v.position[2] = 0.0;
        }
        let white = Sampling::default();
        self.overlay
            .push_world(WHITE_KEY, Blend::Image, white, &in_world, None);
        self.overlay
            .push(WHITE_KEY, Blend::Image, white, &on_top, None);
    }

    /// The ground marks and the bands, laid over the world under the marks: each mark on the
    /// ground at its place, each band held over the ground under each of its points (over its own
    /// place where that is higher, as on a bridge) and turned to face the camera. Outdoors the
    /// ground is the land as it is drawn; indoors a place's own height. Hidden wherever the world
    /// stands in front, writing no depth.
    fn push_bands(&mut self, ws: &WorldState) {
        use crate::bands::{band_corners, mark_corners, Held};
        if self.ground_marks.is_empty() && self.world_bands.is_empty() {
            return;
        }
        let Some(bridge) = self.bridge.as_ref() else {
            return;
        };
        let offset = bridge.offset();
        let land = self.engine.land.as_ref();
        let render = |p: &pyreal_primitives::Position| bridge.point_of(p, ws) - offset;
        // The drawn ground's height at render-space `at`, for a place outdoors.
        let ground = |p: &pyreal_primitives::Position, at: glam::Vec3| {
            pyreal_physics::landdefs::is_outdoors(p.cell)
                .then(|| land?.drawn_height(at.truncate() + offset.truncate()))
                .flatten()
        };
        let (w, h) = self.size;
        let fov = self.look.fov_y(w, h);
        let eye =
            crate::bridge::camera(&ws.camera.frame(), self.eye_lift, fov, 1000.0, None).position;
        let mut batches = Vec::new();
        for mark in &self.ground_marks {
            let Some(&key) = self.overlay_keys.get(&mark.texture) else {
                continue;
            };
            let centre = render(&mark.at);
            let under = |dx: f32, dy: f32| {
                ground(&mark.at, centre + glam::Vec3::new(dx, dy, 0.0)).map(|g| g - centre.z)
            };
            let corners = mark_corners(centre, mark.radius, mark.turn, mark.uv, mark.tint, &under);
            batches.push((key, corners));
        }
        for band in &self.world_bands {
            let Some(&key) = self.overlay_keys.get(&band.texture) else {
                continue;
            };
            let held: Vec<Held> = band
                .points
                .iter()
                .map(|p| {
                    let c = render(&p.at);
                    let z = ground(&p.at, c).map_or(c.z, |g| g.max(c.z));
                    Held {
                        at: glam::Vec3::new(c.x, c.y, z + p.lift),
                        half_width: p.half_width,
                        tint: p.tint,
                        u: p.u,
                    }
                })
                .collect();
            batches.push((key, band_corners(&held, eye)));
        }
        #[allow(clippy::cast_precision_loss)] // window pixels
        let (fw, fh) = (w.max(1) as f32, h.max(1) as f32);
        let ndc = |x: f32, y: f32, d: f32| [x / fw * 2.0 - 1.0, 1.0 - y / fh * 2.0, d];
        let sampling = Sampling {
            point: false,
            wrap_u: false,
            wrap_v: false,
        };
        for (key, corners) in batches {
            // A triangle with a corner behind the eye is left out.
            let mut out = Vec::with_capacity(corners.len());
            for tri in corners.as_chunks::<3>().0 {
                let v: Vec<Vertex> = tri
                    .iter()
                    .filter_map(|c| {
                        let (x, y, z) = self.screen_point(ws, c.position)?;
                        Some(Vertex {
                            position: ndc(x, y, depth_metres(z)),
                            colour: c.tint,
                            uv: c.uv,
                            grey: 0.0,
                        })
                    })
                    .collect();
                if v.len() == 3 {
                    out.extend(v);
                }
            }
            self.overlay
                .push_world(key, Blend::Image, sampling, &out, None);
        }
    }

    /// The first-pixel picture over the whole frame, while no world is drawn.
    fn push_first_pixel(&mut self) {
        let v = |x: f32, y: f32, u: f32, w: f32| Vertex {
            position: [x, y, 0.0],
            colour: 0xFFFF_FFFF,
            uv: [u, w],
            grey: 0.0,
        };
        let quad = [
            v(-1.0, 1.0, 0.0, 0.0),
            v(1.0, 1.0, 1.0, 0.0),
            v(1.0, -1.0, 1.0, 1.0),
            v(-1.0, 1.0, 0.0, 0.0),
            v(1.0, -1.0, 1.0, 1.0),
            v(-1.0, -1.0, 0.0, 1.0),
        ];
        self.overlay.push(
            FIRST_PIXEL_KEY,
            Blend::Image,
            Sampling::default(),
            &quad,
            None,
        );
    }

    /// The UI's list: its triangles and preview spaces, in order.
    pub fn draw_overlay(&mut self, items: &[OverlayItem]) {
        for item in items {
            match item {
                OverlayItem::Triangles {
                    material,
                    texture,
                    sampler,
                    depth,
                    vertices,
                    clip,
                } => {
                    let Some(&key) = self.overlay_keys.get(texture) else {
                        continue;
                    };
                    let blend = crate::popout::blend_of(*material);
                    // A batch standing in the world carries each vertex's depth as the world's
                    // projection gives it ([`Self::screen_point`]'s): as metres, it is drawn
                    // against the engine's own depth.
                    let world = *depth == OverlayDepth::World;
                    let verts: Vec<Vertex> = vertices
                        .iter()
                        .map(|v| Vertex {
                            position: [
                                v.position[0],
                                v.position[1],
                                if world {
                                    depth_metres(v.position[2])
                                } else {
                                    0.0
                                },
                            ],
                            colour: v.color,
                            uv: v.uv,
                            grey: v.grey,
                        })
                        .collect();
                    let sampling = Sampling {
                        point: sampler.point,
                        wrap_u: sampler.wrap_u,
                        wrap_v: sampler.wrap_v,
                    };
                    let clip = clip.map(|c| (c.x, c.y, c.width, c.height));
                    if world {
                        self.overlay.push_world(key, blend, sampling, &verts, clip);
                    } else {
                        self.overlay.push(key, blend, sampling, &verts, clip);
                    }
                }
                OverlayItem::Preview { space, rect } => self.draw_preview(*space, *rect),
                OverlayItem::Backdrop {
                    rect,
                    strength,
                    surface,
                } => {
                    if pyreal_client_contract::options::ui_effects::blur_on() {
                        let r = (rect.x, rect.y, rect.width, rect.height);
                        self.overlay.push_backdrop(r, *strength, *surface);
                    }
                }
            }
        }
    }

    fn draw_preview(&mut self, space: PreviewId, rect: Viewport) {
        // Drawn once the start-up packs have opened: the frame does not wait for them.
        if self.packs_opening() {
            return;
        }
        self.finish_opening();
        let Some(store) = self.store.clone() else {
            return;
        };
        let prefs = *self.look.prefs.borrow();
        if self.bridge.is_none() {
            self.loader.tick_faces(&mut self.engine, &store);
        }
        let Some(view) = self.previews.draw(
            space,
            &mut self.engine,
            &mut self.preview_pass,
            &mut self.loader,
            &store,
            self.generation,
            (rect.width, rect.height),
            &prefs,
            self.view_distance,
        ) else {
            return;
        };
        lay_preview(&mut self.overlay, space, view, rect, self.size);
    }

    /// The world drawn where it isn't shown, behind portal space.
    fn draw_unseen(
        &mut self,
        camera: &Camera,
        light: &SkyLight,
        size: (u32, u32),
    ) -> Result<(), DeviceError> {
        let target = match self.unseen_target.as_ref() {
            Some(t) if (t.width(), t.height()) == size => t.clone(),
            _ => {
                let t = self.gpu.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("unseen world"),
                    size: wgpu::Extent3d {
                        width: size.0,
                        height: size.1,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: self.format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                });
                self.unseen_target = Some(t.clone());
                t
            }
        };
        let step = self
            .last_render
            .map_or(0.0, |t| t.elapsed().as_secs_f64().min(0.25));
        self.last_render = Some(std::time::Instant::now());
        self.engine.renderer.clock += self.engine.renderer.frame_seconds.map_or(step, f64::from);
        self.engine.renderer.ui = None;
        let t = std::time::Instant::now();
        let view = target.create_view(&Default::default());
        self.engine.render_with(camera, light, &view, size, None)?;
        self.work.render_ms += pyreal_engine::frame_work::ms_since(t);
        if self.surface.is_none() {
            let t = std::time::Instant::now();
            self.gpu.wait();
            self.work.gpu_wait_ms += pyreal_engine::frame_work::ms_since(t);
        }
        let _ = self
            .engine
            .renderer
            .collect_timings(&self.gpu, self.surface.is_none());
        Ok(())
    }

    fn back_buffer(&mut self) -> wgpu::Texture {
        let size = self.size;
        if let Some(t) = self.back.as_ref() {
            if (t.width(), t.height()) == size {
                return t.clone();
            }
        }
        let t = self.gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("back buffer"),
            size: wgpu::Extent3d {
                width: size.0,
                height: size.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        self.back = Some(t.clone());
        t
    }

    /// A frame panicked with `message`: whether it was wgpu meeting the device lost, now kept and
    /// reported as the loss [`end_frame`](Self::end_frame) would have seen. A driver reset first met
    /// by a buffer write is unwrapped inside wgpu-core (`PendingWrites::activate` opening its
    /// command list) before the device-lost callback has run, and so never reaches that check.
    pub fn lost_in_panic(&mut self, message: &str) -> bool {
        if !is_device_lost_panic(message) {
            return false;
        }
        tracing::error!("the graphics device was lost: wgpu panicked with {message:?}");
        let _ = DEVICE_LOST.set("Device is lost (met inside wgpu, which panicked)".to_owned());
        if let Some(why) = device_lost() {
            if !LOSS_REPORTED.swap(true, std::sync::atomic::Ordering::Relaxed) {
                self.report_loss(why);
            }
        }
        true
    }

    /// The UI's picture drawn, the world under it, and the frame to the window.
    ///
    /// # Errors
    /// The engine's own, or the device lost.
    pub fn end_frame(&mut self) -> Result<(), DeviceError> {
        if let Some(why) = device_lost() {
            if !LOSS_REPORTED.swap(true, std::sync::atomic::Ordering::Relaxed) {
                self.report_loss(why);
            }
            return Err(DeviceError(format!("the graphics device was lost: {why}")));
        }
        let size = self.size;
        // With the world, a ground over another surface's UI is blurred over it too.
        let layered = self.frame.is_some();
        let ui = (!self.overlay.is_empty())
            .then(|| self.overlay.finish_layered(&self.gpu, size, layered));
        let back = self.back_buffer();
        let view = back.create_view(&Default::default());
        let portal = self.portal_frame();
        let mut frame = self.frame.take();
        if std::mem::take(&mut self.unseen) {
            if let Some((camera, light)) = frame.take() {
                self.draw_unseen(&camera, &light, size)?;
            }
        } else if frame.is_some() {
            self.unseen_target = None;
        }
        self.world_drawn_last = frame.is_some();
        match frame {
            Some((camera, light)) => {
                // The engine's clock (wind, water, clouds, the dats' own emitters): a sixtieth of
                // a second a frame with no window, as a headless run's frames are; the wall clock's
                // time otherwise.
                let step = match self.engine.renderer.frame_seconds {
                    Some(s) => f64::from(s),
                    None => self
                        .last_render
                        .map_or(0.0, |t| t.elapsed().as_secs_f64().min(0.25)),
                };
                self.last_render = Some(std::time::Instant::now());
                self.engine.renderer.clock += step;
                self.engine.renderer.ui = ui.clone();
                let t = std::time::Instant::now();
                self.engine
                    .render_with(&camera, &light, &view, size, Some(&self.overlay))?;
                // The selection was in view: the range watch keeps it however far it is.
                let r = &self.engine.renderer;
                if r.selected_drawn
                    && r.selection.selected.is_some()
                    && r.selection.selected == self.look.selected_number.get()
                {
                    self.look.selected_drawn.set(true);
                }
                self.step_above();
                self.work.render_ms += pyreal_engine::frame_work::ms_since(t);
                // With no window nothing paces the frames: each waits for the device, so a
                // headless run's frames, and their times, are the device's own one by one. So
                // are those whose passes are timed apart.
                let alone = self.surface.is_none() || self.engine.renderer.passes_apart;
                let t = std::time::Instant::now();
                if alone {
                    self.gpu.wait();
                }
                let timings = self.engine.renderer.collect_timings(&self.gpu, alone);
                if alone {
                    self.work.gpu_wait_ms += pyreal_engine::frame_work::ms_since(t);
                }
                // UI Blur's passes and the composite, for the frame log.
                let sum = |f: &dyn Fn(&str) -> bool| {
                    timings
                        .iter()
                        .filter(|t| f(t.name))
                        .map(|t| t.ms)
                        .sum::<f64>()
                };
                self.ui_blur_ms = (
                    sum(&|n| n.starts_with("ui blur")),
                    sum(&|n| n == "composite"),
                );
                let passes: Vec<(&'static str, f64)> =
                    timings.iter().map(|t| (t.name, t.ms)).collect();
                self.times.gpu_ms = self.engine.renderer.frame_span_ms();
                if self.times.gpu_ms >= SLOW_GPU_MS {
                    self.log_slow_gpu(passes);
                }
            }
            None if portal.is_none() && self.backdrop => {
                // A sixtieth of a second a frame with no window, as the world's clock steps.
                let step = match self.engine.renderer.frame_seconds {
                    Some(s) => f64::from(s),
                    None => self
                        .drift_last
                        .map_or(0.0, |t| t.elapsed().as_secs_f64().min(0.25)),
                };
                self.drift_last = Some(std::time::Instant::now());
                self.drift_clock += step;
                let drift = self
                    .drift
                    .get_or_insert_with(|| pyreal_engine::drift::Drift::new(&self.gpu));
                drift.render(
                    &self.gpu,
                    self.drift_clock,
                    ui.as_ref(),
                    &view,
                    self.format,
                    size,
                );
            }
            None if portal.is_none() => {
                self.overlay
                    .lay_over(&self.gpu, &view, self.format, ui.as_ref());
            }
            None => {}
        }
        // Portal space on its own thread, which then has the screen; drawn here otherwise.
        let threaded = portal.is_some() && self.inset.is_none() && self.portal_thread.is_some();
        if let Some(f) = portal {
            // On the way in, the world's last picture is swallowed.
            let last = pyreal_engine::portal::Flight::swallowing(&f)
                .then(|| self.engine.renderer.world_picture())
                .flatten()
                .map(|t| t.create_view(&Default::default()));
            let show = pyreal_engine::portal::Show {
                frame: f,
                at: self.portal_look_at,
                world: last,
                ui: ui.clone(),
                format: self.format,
                collapse: self.portal_collapse(),
            };
            match self.portal_thread.as_ref().filter(|_| threaded) {
                Some(thread) => thread.show(show),
                None => {
                    let mut space = self
                        .portal
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    space.fov_y = show.fov_at(&f);
                    space.render(
                        &self.gpu,
                        &f,
                        show.world.as_ref(),
                        ui.as_ref(),
                        &view,
                        self.format,
                        size,
                    );
                    drop(space);
                    // Headless frames wait for the device, the portal's as the world's.
                    if self.surface.is_none() {
                        self.gpu.wait();
                    }
                }
            }
        }
        if !threaded {
            if let Some(thread) = self.portal_thread.as_ref() {
                thread.hide();
            }
        }
        // The pick the runtime asked about, read off this frame once the last one is back; while
        // a teleport aims, the pointer's.
        let vp = self.look.viewport.get();
        let (ox, oy) = vp.map_or((0.0, 0.0), |v| {
            #[allow(clippy::cast_precision_loss)]
            (v.x as f32, v.y as f32)
        });
        if let Some((x, y)) = self.tele_aim.filter(|_| self.look.wanted.get().is_none()) {
            self.look.wanted.set(Some((x - ox, y - oy)));
        }
        if let Some(at) = self
            .look
            .wanted
            .get()
            .filter(|_| !self.engine.renderer.pick_in_flight())
        {
            self.look.wanted.set(None);
            self.pick_base = self.bridge.as_ref().map_or(glam::Vec2::ZERO, |b| {
                let (vx, vy) = b.viewer();
                #[allow(clippy::cast_precision_loss)]
                let corner = glam::Vec2::new((vx * 192) as f32, (vy * 192) as f32);
                corner - b.offset().truncate()
            });
            let px = pyreal_primitives::num::to_i32(at.0 + ox).max(0);
            let py = pyreal_primitives::num::to_i32(at.1 + oy).max(0);
            self.engine.renderer.request_pick(
                &self.gpu,
                (
                    u32::try_from(px).unwrap_or(0),
                    u32::try_from(py).unwrap_or(0),
                ),
            );
            self.pick_at = Some(at);
        }
        if threaded {
            if self
                .portal_thread
                .as_ref()
                .is_some_and(|t| t.take_outdated())
            {
                self.configure();
            }
            // Nothing here waits for the display now: a short rest keeps the loop from spinning,
            // and the loading behind portal space takes the rest.
            const LEAST: std::time::Duration = std::time::Duration::from_millis(4);
            if let Some(gone) = self.paced.map(|t| t.elapsed()) {
                if gone < LEAST {
                    std::thread::sleep(LEAST - gone);
                }
            }
            self.paced = Some(std::time::Instant::now());
        } else {
            self.paced = None;
            self.present(&back);
        }
        // After the game window's picture is done with the overlay's list.
        self.draw_popouts();
        if let Some(t) = self.frame_started.take() {
            self.times.cpu_ms = t.elapsed().as_secs_f64() * 1e3;
        }
        let w = pyreal_engine::frame_work::take();
        let work = &mut self.work;
        work.textures = w.textures;
        work.texture_kb = u32::try_from(w.texture_bytes >> 10).unwrap_or(u32::MAX);
        work.meshes = w.meshes;
        work.pipelines = w.pipelines + w.shaders;
        work.pipeline_ms = w.pipeline_ms;
        work.blas = w.blas;
        work.tlas = w.tlas;
        work.rays_ms = w.rays_ms;
        work.bind_groups = w.bind_groups;
        work.upload_ms = w.upload_ms;
        if let Some(log) = self.frame_log.as_mut() {
            use std::io::Write;
            let s = self.engine.scene.counts();
            let _ = writeln!(
                log,
                "{} period {:.2} cpu {:.2} gpu {:.2} ui_blur {:.3} composite {:.3} {} instances {} meshes {} vertices {} indices {} textures {} materials {} texture_mb {} largest_vertex_run {} work render {:.1} wait {:.1} pipelines {} ({:.1} ms) blas {} rays {:.1} ms pictures {} meshes {} bind_groups {} upload {:.1} ms",
                self.times.frames,
                self.times.history.last().map_or(0.0, |h| h.0),
                self.times.cpu_ms,
                self.times.gpu_ms,
                self.ui_blur_ms.0,
                self.ui_blur_ms.1,
                self.frame_note,
                s.instances,
                s.meshes,
                s.vertices_used,
                s.indices_used,
                self.engine.materials.live_textures(),
                self.engine.materials.live_materials(),
                self.engine.materials.texture_bytes() >> 20,
                self.engine.scene.vertices.largest_free(),
                self.work.render_ms,
                self.work.gpu_wait_ms,
                self.work.pipelines,
                self.work.pipeline_ms,
                self.work.blas,
                self.work.rays_ms,
                self.work.textures,
                self.work.meshes,
                self.work.bind_groups,
                self.work.upload_ms,
            );
        }
        self.times.frames += 1;
        Ok(())
    }

    /// Logs a frame whose GPU time passed [`SLOW_GPU_MS`] with its slowest passes, one line at
    /// most each [`SLOW_GPU_QUIET`], with the count of those not logged.
    fn log_slow_gpu(&mut self, mut passes: Vec<(&'static str, f64)>) {
        if self
            .slow_logged
            .is_some_and(|t| t.elapsed() < SLOW_GPU_QUIET)
        {
            self.slow_unlogged += 1;
            return;
        }
        self.slow_logged = Some(std::time::Instant::now());
        passes.sort_by(|a, b| b.1.total_cmp(&a.1));
        let worst: Vec<String> = passes
            .iter()
            .take(3)
            .map(|(n, ms)| format!("{n} {ms:.0} ms"))
            .collect();
        let line = format!(
            "slow frame on the GPU: {:.0} ms at frame {}, drawn at {}x{}; slowest passes {}; \
             {} ray instances, {} bottom and {} top ray structures built; {} slow frames since \
             the last line",
            self.times.gpu_ms,
            self.times.frames,
            self.engine.renderer.internal.0,
            self.engine.renderer.internal.1,
            worst.join(", "),
            self.engine.renderer.rays.instances,
            self.work.blas,
            self.work.tlas,
            self.slow_unlogged,
        );
        self.slow_unlogged = 0;
        tracing::warn!("{line}");
        crate::trail::note(format!(
            "slow GPU frame {:.0} ms, slowest {}",
            self.times.gpu_ms,
            worst.first().map_or("", String::as_str)
        ));
    }

    /// The device memory wgpu has allocated and reserved, bytes; `None` where the backend
    /// doesn't say (Metal).
    #[must_use]
    pub fn gpu_memory(&self) -> Option<(u64, u64)> {
        let r = self.gpu.device.generate_allocator_report()?;
        Some((r.total_allocated_bytes, r.total_reserved_bytes))
    }

    /// Logs the device's loss with the last frame's work and Direct3D's record, and keeps it for
    /// the next start ([`pyreal_engine::gpu_reset`]).
    fn report_loss(&self, why: &str) {
        let w = &self.work;
        let mut report = format!(
            "the graphics device was lost at frame {}: {why}\n  the last frame drew {}x{} with \
             {} ray instances, built {} bottom and {} top ray structures, and made {} textures \
             and {} meshes",
            self.times.frames,
            self.size.0,
            self.size.1,
            self.engine.renderer.rays.instances,
            w.blas,
            w.tlas,
            w.textures,
            w.meshes,
        );
        let r = &self.engine.renderer;
        report.push_str(&format!(
            "\n  the world was drawn at {}x{} and rebuilt by {}; ray queries {}",
            r.internal.0,
            r.internal.1,
            r.temporal
                .used
                .map_or_else(|| "nothing yet".to_owned(), |u| format!("{u:?}")),
            if pyreal_engine::gpu::ray_queries_turned_off() {
                "off"
            } else {
                "on"
            },
        ));
        let bodies = self.engine.particles.recent_vapour_bodies();
        if !bodies.is_empty() {
            let list: Vec<String> = bodies
                .iter()
                .take(12)
                .map(|(kind, sprite, n)| format!("{kind} {sprite:#010X} x{n}"))
                .collect();
            report.push_str(&format!(
                "\n  marched vapor balls drawn in the last {} frames: {}",
                self.engine.particles.recent_vapour.len(),
                list.join(", ")
            ));
        }
        let asked = pyreal_engine::diagnose::get().words();
        if !asked.is_empty() {
            report.push_str(&format!("\n  diagnose.txt: {}", asked.join(" ")));
        }
        if let Some(r) = pyreal_engine::gpu::removal_report(&self.gpu.device) {
            report.push('\n');
            report.push_str(&r);
        }
        if let Some(t) = crate::trail::block() {
            report.push('\n');
            report.push_str(&t);
        }
        tracing::error!("{report}");
        if let Err(e) = pyreal_engine::gpu_reset::record(&report) {
            tracing::warn!("the device loss couldn't be kept for the next start: {e}");
        }
    }

    /// Android: whether there is a window to show the frame on. Android takes the
    /// window away while the app is out of sight (the screen off, another app) and hands back a
    /// new one; the surface is made again on it.
    #[cfg(target_os = "android")]
    fn follow_android_window(&mut self) -> bool {
        let now = pyreal_engine::gpu::android_window();
        if now == self.android_window {
            return now.is_some();
        }
        let Some(window) = now else {
            self.android_window = None;
            tracing::info!("Android took the window away: nothing is shown until it is back");
            return false;
        };
        match self.gpu.surface_for_android_window(window) {
            Ok(surface) => {
                self.android_window = now;
                self.surface = Some(Arc::new(surface));
                self.configure();
                tracing::info!("Android gave the window back: its surface is made again");
                true
            }
            Err(e) => {
                // Asked again the next frame, and said once.
                if self.surface.take().is_some() {
                    tracing::warn!("Android gave the window back, but {e}");
                }
                false
            }
        }
    }

    fn present(&mut self, back: &wgpu::Texture) {
        #[cfg(target_os = "android")]
        {
            // With no window the frames rest, as for a minimized one.
            self.hidden = !self.follow_android_window();
            if self.hidden {
                return;
            }
        }
        let Some(surface) = self.surface.clone() else {
            return;
        };
        let presenting = Arc::clone(&self.presenting);
        let held = presenting
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let t = std::time::Instant::now();
        let got = surface.get_current_texture();
        self.work.gpu_wait_ms += pyreal_engine::frame_work::ms_since(t);
        let t = std::time::Instant::now();
        let (frame, suboptimal) = match got {
            wgpu::CurrentSurfaceTexture::Success(f) => (f, false),
            wgpu::CurrentSurfaceTexture::Suboptimal(f) => (f, true),
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                // `configure` takes the presenting lock itself.
                drop(held);
                self.configure();
                return;
            }
            _ => {
                if !self.hidden {
                    tracing::info!("the window can't be seen: frames are drawn but not shown");
                    self.hidden_since = Some(std::time::Instant::now());
                }
                self.hidden = true;
                return;
            }
        };
        if let Some(since) = self.hidden_since.take() {
            tracing::info!(
                "the window can be seen again after {} ms",
                since.elapsed().as_millis()
            );
        }
        self.hidden = false;
        let mut enc = self
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("present"),
            });
        let to = &frame.texture;
        if (to.width(), to.height()) == (back.width(), back.height())
            && to.usage().contains(wgpu::TextureUsages::COPY_DST)
        {
            enc.copy_texture_to_texture(back.as_image_copy(), to.as_image_copy(), back.size());
            self.gpu.queue.submit([enc.finish()]);
        } else {
            drop(enc);
            let view = to.create_view(&Default::default());
            self.overlay.blit(&self.gpu, back, &view, self.format);
        }
        self.gpu.queue.present(frame);
        self.work.present_ms += pyreal_engine::frame_work::ms_since(t);
        // A suboptimal surface shows its image, then the chain is made again, once: a chain made
        // for that reason that says so too is kept (Dereth 84839e588).
        if suboptimal && !self.remade_for_suboptimal {
            drop(held);
            self.configure();
        }
        self.remade_for_suboptimal = suboptimal;
    }

    pub fn window_hidden(&self) -> bool {
        self.hidden
    }

    #[must_use]
    pub fn size(&self) -> (u32, u32) {
        self.inset.map_or(self.size, |i| i.extent)
    }

    /// # Errors
    /// A zero extent.
    pub fn resize(&mut self, width: u32, height: u32) -> Result<(), DeviceError> {
        if width == 0 || height == 0 {
            return Err(DeviceError(format!(
                "bad dimensions {width}x{height}: a presentation must have a non-zero extent"
            )));
        }
        if let Some(region) = self.inset {
            self.inset = Some(Inset {
                extent: (width, height),
                ..region
            });
            return Ok(());
        }
        self.size = (width, height);
        self.configure();
        Ok(())
    }

    pub fn set_inset(&mut self, region: Option<Inset>) {
        self.inset = region;
    }

    #[must_use]
    pub fn inset(&self) -> Option<Inset> {
        self.inset
    }

    pub fn set_presentation_sync(&mut self, full_screen: bool, sync_to_refresh: bool) {
        let vsync = sync_to_refresh || !full_screen;
        if self.sync != (full_screen, vsync) {
            self.sync = (full_screen, vsync);
            self.configure();
        }
    }

    pub fn wait_idle(&mut self) {
        self.gpu.wait();
    }

    /// The last frame's pixels, tightly packed RGBA rows.
    #[must_use]
    pub fn capture_rgba(&mut self) -> Option<(u32, u32, Vec<u8>)> {
        let back = self.back.as_ref()?;
        if self.format == wgpu::TextureFormat::Rgba16Float {
            // An EDR frame: SDR white and past it as white, sRGB-encoded.
            let half = pyreal_engine::read_texture(&self.gpu, back, 8);
            let px = half
                .as_chunks::<2>()
                .0
                .iter()
                .enumerate()
                .map(|(i, h)| {
                    let v = half_to_f32(u16::from_le_bytes(*h));
                    if i % 4 == 3 {
                        255
                    } else {
                        srgb_byte(v)
                    }
                })
                .collect();
            return Some((back.width(), back.height(), px));
        }
        let mut px = pyreal_engine::read_texture(&self.gpu, back, 4);
        if matches!(
            self.format,
            wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb
        ) {
            for p in px.as_chunks_mut::<4>().0 {
                p.swap(0, 2);
            }
        }
        Some((back.width(), back.height(), px))
    }

    /// The last frame's pixels as BGRA rows, for a test that compares two frames.
    #[must_use]
    pub fn capture_bgra(&mut self) -> Option<(u32, u32, Vec<u8>)> {
        let (w, h, mut px) = self.capture_rgba()?;
        for p in px.as_chunks_mut::<4>().0 {
            p.swap(0, 2);
        }
        Some((w, h, px))
    }

    /// Makes preview space `id` if it is not there; whether this made it.
    pub fn ensure_preview(
        &mut self,
        id: PreviewId,
        assets: &Arc<pyreal_world_data::anim_assets::DatAnimAssets>,
    ) -> bool {
        self.previews.ensure(id, assets)
    }

    /// Adds setup `setup` to preview space `id`; its index.
    ///
    /// # Errors
    /// None today: a setup that will not load is `Ok(None)`.
    pub fn add_preview_object(
        &mut self,
        id: PreviewId,
        _store: &RetailDatStore,
        setup: DataId,
    ) -> Result<Option<usize>, DeviceError> {
        Ok(self
            .previews
            .get_mut(id)
            .and_then(|s| s.add_object(setup, None)))
    }

    #[must_use]
    pub fn preview(&self, id: PreviewId) -> Option<&crate::previews::Space> {
        self.previews.get(id)
    }

    pub fn preview_mut(&mut self, id: PreviewId) -> Option<&mut crate::previews::Space> {
        self.previews.get_mut(id)
    }

    /// The last frame as a PNG at `path`.
    ///
    /// # Errors
    /// No frame drawn yet, or the file.
    pub fn capture_png(&mut self, path: &Path) -> Result<(), DeviceError> {
        let (w, h, rgba) = self
            .capture_rgba()
            .ok_or_else(|| DeviceError("no frame has been drawn".into()))?;
        let io = |e: std::io::Error| DeviceError(format!("{}: {e}", path.display()));
        let file = std::fs::File::create(path).map_err(io)?;
        let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut out = enc
            .write_header()
            .map_err(|e| DeviceError(format!("png header: {e}")))?;
        out.write_image_data(&rgba)
            .map_err(|e| DeviceError(format!("png data: {e}")))?;
        Ok(())
    }

    // -------------------------------------------------------------------------------------------
    // the world's lifetime
    // -------------------------------------------------------------------------------------------

    /// Builds the world (the runtime's) and the engine's view of it.
    ///
    /// # Errors
    /// The world's own.
    pub fn load_world(
        &mut self,
        store: &Arc<RetailDatStore>,
        cfg: pyreal_client_runtime::scene::SceneConfig,
        world: &mut Option<WorldState>,
    ) -> Result<(), pyreal_world_data::landblock::WorldError> {
        // No world is drawn without the start-up packs.
        self.finish_opening();
        self.sim.load_world(store, cfg, world)?;
        self.use_store(store);
        let region = pyreal_world_data::landblock::load_region(store)?;
        self.apply_settings();
        let reach = self
            .applied
            .as_ref()
            .map_or_else(Reach::default, |s| s.reach);
        let mut bridge = Bridge::new(Arc::clone(store), region, reach);
        bridge.smoothing = self.applied.as_ref().map_or(
            pyreal_client_contract::options::landscape_smoothing::DEFAULT_STRENGTH,
            |s| s.smoothing,
        );
        // With no window (a capture), each frame waits for its land; a measured flight or played
        // run does not.
        bridge.settle = self.surface.is_none() && self.fly.is_none() && !self.unsettled;
        // The first land placed takes the bare-land looks too, before a frame's weather sets them.
        self.loader.snowy_types = Some(pyreal_engine::weather::snowy_types(&bridge.region));
        self.bridge = Some(bridge);
        self.first_pixel = false;
        Ok(())
    }

    pub fn release_world(&mut self, world: &mut Option<WorldState>) -> u32 {
        if self.bridge.take().is_some() {
            self.engine.clear_world(&mut self.loader);
        }
        self.sim.release_world(world)
    }

    /// The data files the preview spaces draw from while no world is built.
    pub fn use_data_files(&mut self, store: &Arc<RetailDatStore>) {
        self.use_store(store);
    }

    /// Whether the world list is up, each frame. Nothing of the world or a character is drawn
    /// there, so the engine rests ([`Self::rest`]) until the screen after it draws.
    pub fn set_world_list(&mut self, on: bool) {
        self.world_list = on;
        if on {
            self.rest();
        }
    }

    /// Whether the portal lights are drawn behind the screens before the world, each frame.
    pub fn set_backdrop(&mut self, on: bool) {
        if !on {
            self.drift_last = None;
        }
        self.backdrop = on;
    }

    /// The teleport's moment, each frame.
    pub fn set_portal_look(&mut self, look: Option<pyreal_client_contract::teleport::PortalLook>) {
        // Behind portal space the landblocks are built a few milliseconds a frame.
        self.sim.stream_budget = (look.is_some() && self.windowed()).then_some(4.0);
        if look.is_some() && self.portal_look.is_none() {
            self.portal_trips = self.portal_trips.wrapping_add(1);
            self.portal_from_world = self.world_drawn_last;
            self.portal_colour = look
                .and_then(|l| l.portal_setup)
                .and_then(|setup| self.engine.particles.portal_colour(setup));
        }
        self.portal_look = look;
        self.portal_look_at = std::time::Instant::now();
    }

    /// Whether the device draws to a window.
    #[must_use]
    pub fn windowed(&self) -> bool {
        self.surface.is_some()
    }

    /// Whether the destination of a jump is still being placed behind portal space.
    #[must_use]
    pub fn loading_destination(&self) -> bool {
        self.portal_look.is_some()
            && self
                .bridge
                .as_ref()
                .is_some_and(crate::bridge::Bridge::jumping)
    }

    /// Whether the engine draws portal space here.
    #[must_use]
    pub fn draws_portal_space(&self) -> bool {
        self.portal_enhanced && pyreal_client_contract::options::portal_style::enhanced()
    }

    /// The tunnel's field of view over its last second, degrees: the teleport's own collapse, from
    /// the game's view to the collapsed one on the animation's ease, never narrower than the
    /// tunnel's.
    fn portal_collapse(&self) -> [f32; pyreal_engine::portal::COLLAPSE_SAMPLES] {
        use pyreal_client_contract::teleport::timing;
        let (w, h) = self.size;
        let game = pyreal_client_contract::camera::view_distance_from_fov(self.look.fov_y(w, h));
        let levels = pyreal_client_contract::media::level_array();
        std::array::from_fn(|i| {
            #[allow(clippy::cast_precision_loss)]
            let t = i as f32 / (pyreal_engine::portal::COLLAPSE_SAMPLES - 1) as f32;
            let a = f32::from(pyreal_client_contract::media::anim_level(&levels, t)) / 1024.0;
            let d = (timing::COLLAPSED_VIEW_DISTANCE - game) * a + game;
            pyreal_client_contract::camera::set_vdst(d)
                .0
                .to_degrees()
                .max(pyreal_engine::portal::FOV_Y)
        })
    }

    /// The moment portal space draws, while the engine draws it.
    fn portal_frame(&self) -> Option<pyreal_engine::portal::PortalFrame> {
        use pyreal_client_contract::teleport::TeleportAnimState as S;
        use pyreal_engine::portal::{Leg, Palette, PortalFrame};
        if !self.draws_portal_space() {
            return None;
        }
        let look = self.portal_look?;
        let leg = match look.state {
            // The world folds away and opens out again as the original's does.
            S::Off | S::WorldFadeOut | S::WorldFadeIn => return None,
            S::TunnelFadeIn => Leg::TunnelIn,
            S::Tunnel => Leg::Tunnel,
            S::TunnelContinue => Leg::Continue,
            S::TunnelFadeOut => Leg::TunnelOut,
        };
        #[allow(clippy::cast_possible_truncation)]
        Some(PortalFrame {
            leg,
            phase: look.phase as f32,
            travelled: look.travelled as f32,
            seed: look.seed,
            trip: self.portal_trips,
            palette: {
                use pyreal_client_contract::teleport::PortalSource as Src;
                match look.source {
                    Src::Portal => self
                        .portal_colour
                        .map_or(Palette::PORTAL, |c| Palette::PORTAL.toward(c)),
                    Src::Login => Palette::LOGIN,
                    Src::Lifestone => Palette::LIFESTONE,
                    Src::House => Palette::HOUSE,
                    Src::Recall => Palette::RECALL,
                    Src::LogOff => Palette::LOGOFF,
                }
            },
            from_world: self.portal_from_world,
        })
    }

    pub fn set_world_view_state(&mut self, hidden: bool, view_distance: Option<f32>) {
        self.world_hidden = hidden;
        self.view_distance = view_distance;
        self.sim.set_world_view_state(hidden, view_distance);
    }

    /// The setups of the objects the stream holds, for their lamps.
    pub fn note_objects(&mut self, stream: &pyreal_client_runtime::objects::ObjectStream) {
        let Some(b) = self.bridge.as_mut() else {
            return;
        };
        if let Some(ids) = stream.touched_since_sync() {
            for &id in ids {
                match stream.presence(id) {
                    Some(p) => {
                        if let Some(setup) = p.setup_id {
                            b.setups.entry(id).or_insert(setup);
                        }
                    }
                    None => drop(b.setups.remove(&id)),
                }
            }
            return;
        }
        let mut held = 0;
        for (id, p) in stream.presences() {
            held += 1;
            if let Some(setup) = p.setup_id {
                b.setups.entry(id).or_insert(setup);
            }
        }
        // Objects the stream no longer holds are let go.
        if b.setups.len() > held {
            b.setups.retain(|id, _| stream.presence(*id).is_some());
        }
    }

    // -------------------------------------------------------------------------------------------
    // the overlay's pictures
    // -------------------------------------------------------------------------------------------

    /// Uploads an overlay picture: a resident `Image` or `Glyphs` key is a hit, a `Local` one is
    /// replaced.
    pub fn overlay_upload(
        &mut self,
        texture: OverlayTexture,
        data: &pyreal_primitives::TextureData,
    ) {
        use pyreal_client_contract::overlay::OverlaySpace;
        if let Some(&key) = self.overlay_keys.get(&texture) {
            if texture.space != OverlaySpace::Local && self.overlay.contains(key) {
                return;
            }
        }
        // A one-byte white picture (a glyph page) is kept so: the overlay draws it white.
        let white_alpha = data.format == pyreal_primitives::TextureFormat::WhiteAlpha8;
        let levels = if white_alpha {
            Vec::new()
        } else if let Some(levels) = rgba_levels(data) {
            levels
        } else {
            tracing::warn!("an overlay picture of {:?} would not decode", data.format);
            return;
        };
        let key = match self.overlay_keys.get(&texture) {
            Some(&k) => k,
            None => {
                let k = self.next_key;
                self.next_key += 1;
                self.overlay_keys.insert(texture, k);
                k
            }
        };
        if white_alpha {
            self.overlay
                .upload_white_alpha(&self.gpu, key, data.width, data.height, &data.levels);
        } else {
            self.overlay
                .upload(&self.gpu, key, data.width, data.height, &levels);
        }
    }

    pub fn overlay_release(&mut self, texture: OverlayTexture) -> OverlayReleased {
        match self.overlay_keys.remove(&texture) {
            Some(k) if self.overlay.release(k) => OverlayReleased::Freed,
            Some(_) => OverlayReleased::Unknown,
            None => OverlayReleased::Absent,
        }
    }

    /// Each popped-out window that is due drawn and presented, with the preview spaces they show.
    fn draw_popouts(&mut self) {
        let store = self.store.clone();
        let prefs = *self.look.prefs.borrow();
        let (generation, view_distance) = (self.generation, self.view_distance);
        let (previews, engine, preview_pass, loader) = (
            &mut self.previews,
            &mut self.engine,
            &mut self.preview_pass,
            &mut self.loader,
        );
        self.popouts.draw(
            &self.gpu,
            &mut self.overlay,
            &self.overlay_keys,
            &self.presenting,
            &mut |space, size| {
                previews.draw(
                    space,
                    engine,
                    preview_pass,
                    loader,
                    store.as_ref()?,
                    generation,
                    size,
                    &prefs,
                    view_distance,
                )
            },
        );
    }

    /// The popped-out windows, by id, that no surface could be made for since the last call.
    pub fn take_popout_failures(&mut self) -> Vec<u32> {
        self.popouts.take_failures()
    }

    /// What each popped-out window shows from this frame on, drawn as the frame ends
    /// ([`crate::popout`]); a window left out has its surface dropped now.
    pub fn set_popout_pictures(&mut self, pictures: Vec<PopoutPicture>) {
        self.popouts.set(&self.gpu, pictures);
    }

    /// Whether any popped-out window is there to be drawn on.
    #[must_use]
    pub fn draws_popouts(&self) -> bool {
        self.popouts.drawing()
    }

    /// Whether popped-out window `id` has had a frame presented since its surface was made.
    #[must_use]
    pub fn popout_presented(&self, id: u32) -> bool {
        self.popouts.presented(id)
    }

    /// What a popped-out window `size` big showing `items` would hold, as RGBA rows: drawn
    /// offscreen with the pictures uploaded so far, for a test or a capture. Not inside the frame
    /// bracket: it uses up the overlay's list.
    #[must_use]
    pub fn capture_popout(&mut self, size: (u32, u32), items: &[OverlayItem]) -> Vec<u8> {
        let format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let to = self.gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("popped-out window capture"),
            size: wgpu::Extent3d {
                width: size.0.max(1),
                height: size.1.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = to.create_view(&Default::default());
        crate::popout::draw_picture(
            &self.gpu,
            &mut self.overlay,
            &self.overlay_keys,
            (items, size),
            &mut pyreal_engine::overlay::Target::default(),
            (&view, format),
            &mut |_, _| None,
        );
        pyreal_engine::read_texture(&self.gpu, &to, 4)
    }

    pub fn set_ground_markers(&mut self, markers: &[GroundMarker]) {
        self.ground_markers = markers.to_vec();
    }

    /// Lay `marks` on the ground at their places from the next frame on, a later one over an
    /// earlier one, until the next call; none takes them away. A mark whose texture is not
    /// uploaded is not drawn.
    pub fn set_ground_marks(&mut self, marks: &[pyreal_client_contract::overlay::GroundMark]) {
        self.ground_marks = marks.to_vec();
    }

    /// Draw `bands` through the world from the next frame on, over the ground marks and in that
    /// order, until the next call; none takes them away. A band whose texture is not uploaded is
    /// not drawn.
    pub fn set_world_bands(&mut self, bands: &[pyreal_client_contract::overlay::WorldBand]) {
        self.world_bands = bands.to_vec();
    }

    /// The waypoint's ring round the player for the frames until the next call; `None` takes it
    /// away.
    pub fn set_waypoint_ring(
        &mut self,
        ring: Option<pyreal_client_contract::overlay::WaypointRing>,
    ) {
        self.waypoint_ring = ring;
    }

    /// The waypoint's beacon for the frames until the next call; `None` lets it fade out.
    pub fn set_waypoint_beacon(
        &mut self,
        beacon: Option<pyreal_client_contract::overlay::WaypointBeacon>,
    ) {
        self.beacon.set(beacon);
    }

    /// The places where what this character has woken stands, until the next call.
    pub fn set_awake(&mut self, places: &[pyreal_client_contract::overlay::AwakePlace]) {
        if self.awake != places {
            self.awake = places.to_vec();
        }
    }

    /// The navigation marks laid on the ground for the frames until the next call, in the route's
    /// order; none takes them away.
    pub fn set_nav_marks(&mut self, marks: &[pyreal_client_contract::overlay::NavMark]) {
        self.nav_marks.clear();
        self.nav_marks.extend_from_slice(marks);
    }

    /// The land's passability coloured on the ground round the character for the frames until
    /// the next call; `None` takes it away.
    pub fn set_land_shade(&mut self, shade: Option<pyreal_client_contract::overlay::LandShade>) {
        self.land_shade.set(shade);
    }

    /// Aim an administrator's teleport at window pixel `at` for the frames until the next call;
    /// `None` takes the aim and its mark away.
    pub fn set_tele_aim(&mut self, at: Option<(f32, f32)>) {
        if at.is_none() {
            self.tele_hit = None;
        }
        self.tele_aim = at;
    }

    /// Draw the world from straight above as `ask` says, a frame or so later; `None` lets its
    /// picture go, and the radar's renderer a minute later.
    pub fn ask_above(&mut self, ask: Option<pyreal_client_contract::overlay::AboveAsk>) {
        if ask.is_none() && self.above_ask.is_some() {
            self.above_drawn = None;
            self.above_world = None;
            self.above_job = None;
            self.above_picture = None;
            self.above_idle = Some(std::time::Instant::now());
        }
        if ask.is_some() {
            self.above_idle = None;
        }
        self.above_ask = ask;
    }

    /// The newest picture drawn for [`Self::ask_above`].
    #[must_use]
    pub fn above(&self) -> Option<std::sync::Arc<pyreal_client_contract::overlay::AbovePicture>> {
        self.above_ask?;
        self.above_picture.clone()
    }

    /// Takes the picture back once it is read, and starts this frame's drawing, if any.
    fn step_above(&mut self) {
        if let Some((_, rgba)) = self.engine.take_above() {
            if let Some(ask) = self.above_drawn {
                let mut bgra = rgba;
                for px in bgra.as_chunks_mut::<4>().0 {
                    px.swap(0, 2);
                }
                self.above_picture = Some(std::sync::Arc::new(
                    pyreal_client_contract::overlay::AbovePicture {
                        ask,
                        drawn: self.above_picture.as_ref().map_or(1, |p| p.drawn + 1),
                        bgra,
                    },
                ));
            }
        }
        if self
            .above_idle
            .is_some_and(|t| t.elapsed() > ABOVE_KEPT && self.engine.above_made())
        {
            self.engine.drop_above();
        }
        let Some((ask, view, light, world)) = self.above_job.take() else {
            return;
        };
        match self.engine.draw_above(view, &light) {
            Ok(true) => {
                self.above_drawn = Some(ask);
                self.above_world = Some((world, std::time::Instant::now()));
            }
            Ok(false) => {}
            Err(e) => {
                tracing::warn!("the radar's view from above would not draw: {e}");
                self.above_ask = None;
            }
        }
    }

    /// Where the teleport aims now: the surface drawn under the pointer a frame or two ago.
    #[must_use]
    pub fn tele_aimed(&self) -> Option<pyreal_client_contract::overlay::TeleAim> {
        self.tele_aim?;
        tele_aim_at(self.tele_hit?)
    }

    /// Decodes retail surface `id` and shows it over the whole frame while no world is drawn.
    ///
    /// # Errors
    /// The surface is missing or will not decode.
    pub fn load_first_pixel_scene(
        &mut self,
        assets: &dyn pyreal_primitives::AssetSource,
        id: DataId,
    ) -> Result<(), DeviceError> {
        let (w, h, rgba) = crate::first_pixel::decode(assets, id).map_err(DeviceError)?;
        self.overlay
            .upload(&self.gpu, FIRST_PIXEL_KEY, w, h, &[rgba]);
        self.first_pixel = true;
        Ok(())
    }

    // -------------------------------------------------------------------------------------------
    // what the interface asks of the world as drawn
    // -------------------------------------------------------------------------------------------

    /// Where the camera stood in the last frame drawn (engine space).
    #[must_use]
    pub fn eye(&self) -> Option<glam::Vec3> {
        self.last_eye
    }

    /// How far over the client's own camera the last frame was drawn from, metres.
    #[must_use]
    pub fn eye_lift(&self) -> f32 {
        self.eye_lift.z
    }

    /// How far above `at` what is there is drawn, metres: object `of` where it is drawn, else a
    /// mark on the place ([`place_lift`]).
    #[must_use]
    pub fn drawn_lift(
        &self,
        ws: &WorldState,
        at: &pyreal_primitives::Position,
        of: Option<ObjectId>,
    ) -> f32 {
        let Some(bridge) = self.bridge.as_ref() else {
            return 0.0;
        };
        if let Some(id) = of.filter(|&id| bridge.number_of(id).is_some()) {
            return bridge.lift_of(id).z;
        }
        let p = ws.character.as_ref().map_or_else(
            || bridge.point_of(at, ws),
            |c| crate::bridge::frame_point(&c.render_frame_of(*at)) + bridge.offset(),
        );
        place_lift(self.engine.land.as_ref(), at.cell, p, in_sealed_room(ws))
    }

    /// Where render-space point `p` (the client's), as it is drawn, stands on screen and its depth
    /// (0 near, 1 far, as `z / w`); `None` behind the camera.
    fn screen_point(&self, ws: &WorldState, p: glam::Vec3) -> Option<(f32, f32, f32)> {
        let (w, h) = self.size;
        #[allow(clippy::cast_precision_loss)]
        let (fw, fh) = (w as f32, h as f32);
        let fov = self.look.fov_y(w, h);
        let f = ws.camera.frame();
        let cam = crate::bridge::camera(&f, self.eye_lift, fov, 1000.0, None);
        let view = cam.view();
        let proj = glam::Mat4::perspective_rh(fov, fw / fh.max(1.0), MARK_NEAR, MARK_FAR);
        let q = proj * view * p.extend(1.0);
        if q.w < 0.0002 {
            return None;
        }
        Some((
            (q.x / q.w) * fw * 0.5 + fw * 0.5,
            fh * 0.5 - (q.y / q.w) * fh * 0.5,
            q.z / q.w,
        ))
    }

    /// How far object `id` is drawn above where the world has it ([`Bridge::lift_of`]).
    fn lift_of(&self, id: ObjectId) -> glam::Vec3 {
        self.bridge
            .as_ref()
            .map_or(glam::Vec3::ZERO, |b| b.lift_of(id))
    }

    /// Where an object's selection sphere stands on screen, for the target reticule.
    #[must_use]
    pub fn target_projection(
        &self,
        id: ObjectId,
        ws: Option<&WorldState>,
    ) -> Option<pyreal_client_contract::target::Projection> {
        use pyreal_client_contract::target::Projection;
        if self.world_hidden {
            return None;
        }
        let ws = ws?;
        let object = ws.objects.get(&id).filter(|o| o.drawn)?;
        let (center, radius) = {
            let driver = object.sim.driver.borrow();
            let parts = &driver.part_array;
            parts
                .setup
                .as_ref()
                .map_or((glam::Vec3::new(0.0, 0.0, 0.1), 0.1), |s| {
                    let c = s.selection_sphere.center;
                    (
                        glam::Vec3::new(
                            c.x * parts.scale.x,
                            c.y * parts.scale.y,
                            c.z * parts.scale.z,
                        ),
                        s.selection_sphere.radius * parts.scale.z,
                    )
                })
        };
        let at = pyreal_engine::asset::object::frame_affine(&object.frame);
        let world_center = at.transform_point3(center) + self.lift_of(id);
        let f = ws.camera.frame();
        let cam = crate::bridge::camera(&f, self.eye_lift, 1.0, 1000.0, None);
        let right = cam.right();
        let up = right.cross(cam.forward()).normalize_or(glam::Vec3::Z);
        let a = world_center - right * radius + up * radius;
        let b = world_center + right * radius - up * radius;
        let to = world_center - cam.position;
        if to.dot(cam.forward()) > radius {
            if let (Some(a), Some(b)) = (self.screen_point(ws, a), self.screen_point(ws, b)) {
                let px = |v: f32| pyreal_primitives::num::to_i32(v);
                return Some(Projection::OnScreen((px(a.0), px(a.1), px(b.0), px(b.1))));
            }
        }
        // Off screen: the bearing in the camera's own frame.
        let local = glam::Vec3::new(to.dot(right), to.dot(cam.forward()), to.dot(up));
        let z = if local.y <= 0.0 { 0.0 } else { local.z };
        let degrees = 450.0 - pyreal_primitives::num::math::atan2f(z, local.x).to_degrees();
        Some(Projection::OffScreen(degrees % 360.0))
    }

    /// Where an object's own origin stands on screen, at its selection sphere's height.
    #[must_use]
    pub fn target_origin(&self, id: ObjectId, ws: Option<&WorldState>) -> Option<(i32, i32)> {
        if self.world_hidden {
            return None;
        }
        let ws = ws?;
        let object = ws.objects.get(&id)?;
        let height = {
            let driver = object.sim.driver.borrow();
            let parts = &driver.part_array;
            parts
                .setup
                .as_ref()
                .map_or(0.1, |s| s.selection_sphere.center.z * parts.scale.z)
        };
        let at = pyreal_engine::asset::object::frame_affine(&object.frame);
        let p = at.transform_point3(glam::Vec3::new(0.0, 0.0, height)) + self.lift_of(id);
        let (x, y, _) = self.screen_point(ws, p)?;
        Some((
            pyreal_primitives::num::to_i32(x),
            pyreal_primitives::num::to_i32(y),
        ))
    }

    /// Where the point a name over an object stands on screen; no depth (the engine's is its own).
    #[must_use]
    pub fn target_top(
        &self,
        id: ObjectId,
        ws: Option<&WorldState>,
    ) -> Option<(f32, f32, Option<f32>)> {
        if self.world_hidden {
            return None;
        }
        let ws = ws?;
        let top = ws.name_top(id)?;
        let top = glam::Vec3::new(top.x, top.y, top.z) + self.lift_of(id);
        let (x, y, depth) = self.screen_point(ws, top)?;
        // The name stands at its top's depth: hidden where a wall or a hill stands nearer.
        Some((x, y, Some(depth)))
    }

    // -------------------------------------------------------------------------------------------
    // the report
    // -------------------------------------------------------------------------------------------

    /// How the frame is drawn, for `@report`.
    #[must_use]
    pub fn render_context(
        &self,
        ws: Option<&WorldState>,
    ) -> pyreal_client_runtime::report::RenderContext {
        let _ = ws;
        let info = self.gpu.adapter.get_info();
        let prefs = self.render_preferences();
        pyreal_client_runtime::report::RenderContext {
            renderer: "engine".into(),
            adapter: info.name,
            driver: info.driver,
            present_mode: self
                .config
                .as_ref()
                .map_or_else(|| "offscreen".into(), |c| format!("{:?}", c.present_mode)),
            better_lighting: true,
            effects: crate::settings::effects_text(
                &prefs.fidelity,
                pyreal_client_contract::options::effects_method::method(),
            ),
            art_pack: self.art_pack(),
            render_scale: u32::try_from(pyreal_primitives::num::to_i32(
                self.engine.renderer.render_scale * 100.0,
            ))
            .unwrap_or(100),
            knobs_hash: None,
            changed_knobs: Vec::new(),
            drawn_eye: None,
        }
    }

    /// What the last frame's passes took on the GPU.
    #[must_use]
    pub fn present_costs(&self) -> Option<pyreal_client_runtime::report::PresentCosts> {
        let w = &self.work;
        let ran = || self.engine.renderer.timings().iter().filter(|t| t.ms > 0.0);
        #[allow(clippy::cast_possible_truncation)]
        Some(pyreal_client_runtime::report::PresentCosts {
            better_lighting: self.times.cpu_ms as f32,
            steps: vec![
                ("stream", w.stream_ms),
                ("sync", w.sync_ms),
                ("render", w.render_ms),
                ("upload", w.upload_ms),
                ("rays", w.rays_ms),
                ("pipelines", w.pipeline_ms),
                ("gpu_wait", w.gpu_wait_ms),
                ("present", w.present_ms),
            ],
            gpu: ran().map(|t| (t.name, t.ms as f32)).collect(),
            gpu_starts: ran().map(|t| (t.name, t.start_ms as f32)).collect(),
            gpu_span: ran().map(|t| t.start_ms + t.ms).fold(0.0, f64::max) as f32,
            render_scale: self.render_scale_in_use(),
            work: Some(self.work),
            ..pyreal_client_runtime::report::PresentCosts::default()
        })
    }

    /// The video memory the game holds: the device's figure where it gives one, and the
    /// engine's count of its big owners.
    #[must_use]
    pub fn video_memory(&self) -> Option<pyreal_client_runtime::perf::VideoMemory> {
        let device = pyreal_engine::memory::device_memory(&self.gpu).map(|d| {
            pyreal_client_runtime::perf::DeviceFigure {
                api: d.api,
                used: d.used,
                budget: d.budget,
            }
        });
        Some(pyreal_client_runtime::perf::VideoMemory {
            device,
            parts: self.engine.memory_use(&self.loader).parts().to_vec(),
        })
    }

    /// The graphics memory the device says the game holds, bytes, where it gives a figure.
    #[must_use]
    pub fn device_memory_used(&self) -> Option<u64> {
        pyreal_engine::memory::device_memory(&self.gpu).map(|d| d.used)
    }

    /// The share of the frame's pixels the world is drawn at, percent.
    #[must_use]
    pub fn render_scale_in_use(&self) -> Option<u32> {
        let (iw, _) = self.engine.renderer.internal;
        let (ow, _) = self.engine.renderer.output_size;
        (ow > 0).then(|| iw * 100 / ow)
    }

    /// The scene as one read-only view.
    pub fn scene<'a>(&'a self, world: Option<&'a WorldState>) -> Option<Box<dyn Scene + 'a>> {
        let inner = self.sim.scene(world)?;
        Some(Box::new(View::<dyn Scene + 'a> {
            inner,
            look: &self.look,
            size: self.size,
        }))
    }

    /// …and writable.
    pub fn scene_mut<'a>(
        &'a mut self,
        world: Option<&'a mut WorldState>,
    ) -> Option<Box<dyn SceneMut + 'a>> {
        let size = self.size;
        let Self { sim, look, .. } = self;
        let inner = sim.scene_mut(world)?;
        Some(Box::new(View::<dyn SceneMut + 'a> { inner, look, size }))
    }

    /// The device-owned preferences: the screen's brightness, taken as the exposure's
    /// compensation.
    pub fn apply_device_preference_requests(
        &mut self,
        requests: Vec<pyreal_client_contract::UiRequest>,
    ) -> Vec<pyreal_client_contract::UiRequest> {
        use pyreal_client_contract::{PrefValue, UiRequest};
        requests
            .into_iter()
            .filter(|r| match r {
                UiRequest::SetPreference(name, PrefValue::Float(v))
                    if name.eq_ignore_ascii_case(
                        pyreal_client_runtime::render_prefs::SCREEN_BRIGHTNESS,
                    ) =>
                {
                    self.set_brightness(*v);
                    false
                }
                _ => true,
            })
            .collect()
    }

    /// The screen's brightness, `-0.2` to `1`: stops over the exposure's key.
    pub fn set_brightness(&mut self, brightness: f32) {
        if let Some(e) = fixed_exposure() {
            self.engine.renderer.exposure = pyreal_engine::renderer::Exposure::Manual(e);
            return;
        }
        let b = brightness.clamp(-0.2, 1.0);
        self.engine.renderer.exposure = pyreal_engine::renderer::Exposure::Auto {
            compensation: b * 1.5,
        };
    }

    /// The device's and the world's preferences, applied.
    pub fn apply_render_preference_requests(
        &mut self,
        requests: Vec<pyreal_client_contract::UiRequest>,
    ) -> Vec<pyreal_client_contract::UiRequest> {
        let rest = self.apply_device_preference_requests(requests);
        let rest = match self.sim.config_mut() {
            Some(cfg) => {
                crate::render_prefs::apply_scene_preference_requests(&mut cfg.render, rest)
            }
            None => crate::render_prefs::apply_scene_preference_requests(
                &mut self.look.prefs.borrow_mut(),
                rest,
            ),
        };
        self.apply_settings();
        rest
    }

    /// The preferences polled each frame.
    pub fn update_render_preferences(&mut self) {
        self.apply_settings();
    }
}

/// A texture's levels as tightly packed RGBA8 rows.
pub(crate) fn rgba_levels(data: &pyreal_primitives::TextureData) -> Option<Vec<Vec<u8>>> {
    use pyreal_codecs::pixel_format::PixelFormatId as P;
    use pyreal_primitives::TextureFormat as F;
    // A one-byte white picture widened (the overlay keeps its own a byte a texel).
    if let Some(wide) = data.widened() {
        return Some(wide.levels);
    }
    let mut out = Vec::with_capacity(data.levels.len());
    for (k, level) in data.levels.iter().enumerate() {
        let k = u32::try_from(k).unwrap_or(0);
        let (w, h) = ((data.width >> k).max(1), (data.height >> k).max(1));
        let bgra = match data.format {
            F::Bgra8 => level.clone(),
            F::Bc1 => pyreal_codecs::dxt::decode(P::Dxt1, level, w, h).ok()?,
            F::Bc2 | F::Bc2Premultiplied => {
                pyreal_codecs::dxt::decode(P::Dxt3, level, w, h).ok()?
            }
            F::Bc3 | F::Bc3Premultiplied => {
                pyreal_codecs::dxt::decode(P::Dxt5, level, w, h).ok()?
            }
            _ => return None,
        };
        let mut rgba = bgra;
        for p in rgba.as_chunks_mut::<4>().0 {
            p.swap(0, 2);
        }
        out.push(rgba);
    }
    Some(out)
}

/// The weather's sound from the weather the engine drew last, as heard from `room` ([`weather_heard`]).
fn hear_weather(
    w: &pyreal_engine::weather::Weather,
    clock: f64,
    room: pyreal_audio::Room,
    falls: [pyreal_engine::falls::Heard; 2],
    due: &mut Vec<(f64, u32, f32)>,
    last_strike: &mut Option<u64>,
    look: &Look,
) {
    let sky = Sky {
        rain: if w.on { w.rain.clamp(0.0, 1.0) } else { 0.0 },
        storm: w.storminess(),
        gust: w.gust(),
        strike: w.strike,
    };
    let (sound, peals) = weather_heard(sky, clock, room, falls, due, last_strike);
    look.weather_sound.set(sound);
    let mut heard = look.thunder.borrow_mut();
    heard.extend(peals.into_iter().map(|(peal, volume)| {
        pyreal_client_runtime::audio::SoundTrigger::Thunder { peal, volume }
    }));
}

/// The weather this frame as the sound takes it: the rain falling, the storm, its gust (-1 to 1)
/// and the lightning striking now.
#[derive(Debug, Clone, Copy, Default)]
struct Sky {
    rain: f32,
    storm: f32,
    gust: f32,
    strike: Option<pyreal_engine::sky_bolts::Strike>,
}

/// How loud the weather is heard through a building's walls, rain and thunder alike.
const WALLED: f32 = 0.6;

/// The weather's sound from `sky` as heard from `room`, with the waterfalls and fountains, and the
/// peals of thunder due now. Each strike of lightning is heard as one peal, as long after it as
/// sound takes from where it struck. Rain and thunder share one rule: heard outdoors, muffled in a
/// building, and not at all in a dungeon, where a peal due is dropped.
fn weather_heard(
    sky: Sky,
    clock: f64,
    room: pyreal_audio::Room,
    [falls, fountains]: [pyreal_engine::falls::Heard; 2],
    due: &mut Vec<(f64, u32, f32)>,
    last_strike: &mut Option<u64>,
) -> (pyreal_audio::WeatherSound, Vec<(u32, f32)>) {
    use pyreal_audio::Room;
    let (open, walled) = match room {
        Room::Outdoors => (1.0, 0.0),
        Room::Building => (1.0, 1.0),
        Room::Dungeon => (0.0, 1.0),
    };
    let storm = sky.storm;
    let sound = pyreal_audio::WeatherSound {
        rain: sky.rain * open,
        storm: storm * open,
        gust: (sky.gust * 0.5 + 0.5) * storm * open,
        indoors: walled,
        gain: 0.0,
        falls: pyreal_audio::FallSound {
            level: falls.level,
            pan: falls.pan,
            near: falls.near,
            gain: 0.0,
        },
        fountains: pyreal_audio::FountainSound {
            level: fountains.level,
            pan: fountains.pan,
            near: fountains.near,
            gain: 0.0,
        },
    };
    if let Some(s) = sky.strike.filter(|s| *last_strike != Some(s.number)) {
        *last_strike = Some(s.number);
        let thunder = s.thunder();
        let at = clock + f64::from(thunder.delay - s.age);
        due.push((at, thunder.peal, thunder.volume * storm.min(1.0)));
    }
    let through = open * (1.0 + (WALLED - 1.0) * walled);
    let mut peals = Vec::new();
    due.retain(|&(at, peal, volume)| {
        if at > clock {
            return true;
        }
        if through > 0.0 {
            peals.push((peal, volume * through));
        }
        false
    });
    (sound, peals)
}

/// The land's streaming as `bridge` has it after this frame's prepare, into `work`.
fn note_stream(
    work: &mut pyreal_client_runtime::report::PresentWork,
    bridge: &crate::bridge::Bridge,
) {
    let Some(stream) = bridge.stream.as_ref() else {
        return;
    };
    let s = &stream.stats;
    let n = |v: usize| u32::try_from(v).unwrap_or(u32::MAX);
    work.retarget_ms = s.frame_retarget_ms;
    work.load_ms = s.frame_load_ms;
    work.load_wait_ms = s.frame_wait_ms;
    work.place_ms = s.frame_place_ms;
    work.switch_ms = s.frame_switch_ms;
    work.evict_ms = s.frame_evict_ms;
    work.steps = s.frame_steps;
    work.centre = stream.centre();
    work.target = stream.target();
    work.far_centre = stream.far_centre();
    work.far_asked = stream.far_asked();
    work.blocks = n(stream.blocks().count());
    work.pending = n(s.pending);
    work.asked = n(s.asked);
    work.planned = n(s.planned);
    work.queued = n(s.queued);
    work.trees_asked = n(s.trees_asked);
    work.full_loads = s.full_loads;
    work.switches = s.switches;
    work.rebases = s.rebases;
    work.evictions = s.evictions;
    work.blocks_placed = s.blocks_placed;
    work.blocks_removed = s.blocks_removed;
    work.last_step = s.last_step();
    #[allow(clippy::cast_possible_truncation)]
    {
        work.worst_step_ms = s.worst_step_ms as f32;
    }
}

#[cfg(test)]
mod tests {
    use super::{alpha_mode, draws_unseen, output_format, tele_aim_at, FrameTimes, WARM_GAP};
    use wgpu::{
        SurfaceCapabilities, SurfaceColorSpaces as Cs, SurfaceFormatCapabilities,
        TextureFormat as F,
    };

    /// `@report`'s frame cost names a part of the picture for every pass, so none goes uncounted.
    #[test]
    fn every_pass_is_a_part_of_the_frame_cost() {
        for p in pyreal_engine::renderer::graph_decl().passes {
            let part = pyreal_client_runtime::frame_cost::part_of(p.name);
            assert!(part.is_some(), "{}", p.name);
        }
    }

    /// wgpu-core's unwrap of a lost device is known as the loss; no other panic is.
    #[test]
    fn only_wgpu_unwrapping_a_lost_device_is_a_loss() {
        use super::is_device_lost_panic as lost;
        // The panic a Radeon RX 6800's reset at the Castle of Baron Nuvillus ended the run with.
        assert!(lost("called `Result::unwrap()` on an `Err` value: Lost"));
        assert!(!lost(
            "called `Result::unwrap()` on an `Err` value: OutOfMemory"
        ));
        assert!(!lost("called `Option::unwrap()` on a `None` value"));
        assert!(!lost(
            "index out of bounds: the len is 3 but the index is 5"
        ));
        assert!(!lost(""));
    }

    /// The world is drawn unseen only once the landing is in and placed, and only now and then.
    #[test]
    fn the_world_is_drawn_unseen_behind_portal_space_only_once_the_landing_is_in() {
        use pyreal_client_contract::teleport::TeleportAnimState as S;
        let gap = Some(WARM_GAP);
        for state in [
            S::TunnelFadeIn,
            S::Tunnel,
            S::WorldFadeIn,
            S::WorldFadeOut,
            S::Off,
        ] {
            assert!(!draws_unseen(Some(state), 0, gap), "{state:?}");
        }
        assert!(!draws_unseen(None, 0, gap));
        for state in [S::TunnelContinue, S::TunnelFadeOut] {
            assert!(draws_unseen(Some(state), 0, gap), "{state:?}");
            assert!(draws_unseen(Some(state), 0, None), "{state:?}");
            assert!(
                !draws_unseen(Some(state), 3, gap),
                "{state:?} with blocks to place"
            );
            let soon = Some(WARM_GAP / 2);
            assert!(
                !draws_unseen(Some(state), 0, soon),
                "{state:?} drawn just now"
            );
        }
    }

    /// A navigation mark reaches the engine in its colour packed as the selection's, with its
    /// picture's code and its flags.
    #[test]
    fn a_navigation_mark_reaches_the_engine_as_asked() {
        use pyreal_client_contract::overlay::{NavGlyph, NavMark};
        use pyreal_engine::renderer::nav_glyph;
        let mark = NavMark {
            at: pyreal_primitives::Position {
                cell: pyreal_primitives::CellId(0xA9B4_0001),
                frame: pyreal_primitives::Frame::default(),
            },
            radius: 1.1,
            colour: 0xFF11_2233,
            glyph: NavGlyph::Jump,
            heading: 0.5,
            next: true,
            joined: true,
            draped: true,
            along: 3.0,
            ring_weight: 1.5,
            trail_weight: 0.5,
        };
        let at = glam::Vec3::new(1.0, 2.0, 3.0);
        let d = super::nav_mark_draw(&mark, at);
        assert_eq!(d.at, at);
        assert_eq!(d.colour, 0xFF33_2211);
        assert_eq!(d.glyph, nav_glyph::JUMP);
        assert!(d.next && d.joined && d.draped && (d.radius - 1.1).abs() < 1e-6);
        assert_eq!(super::packed_rgba(0x8040_2010), 0x8010_2040);
        for (g, code) in [
            (NavGlyph::Point, nav_glyph::POINT),
            (NavGlyph::Pause, nav_glyph::PAUSE),
            (NavGlyph::Portal, nav_glyph::PORTAL),
            (NavGlyph::Recall, nav_glyph::RECALL),
            (NavGlyph::Use, nav_glyph::USE),
            (NavGlyph::Chat, nav_glyph::CHAT),
        ] {
            assert_eq!(
                super::nav_mark_draw(&NavMark { glyph: g, ..mark }, at).glyph,
                code
            );
        }
    }

    /// A route file's point on a dungeon's floor under the sea stays on the floor, and one recorded
    /// wading lies on the water.
    #[test]
    fn a_dungeon_routes_marks_stay_on_its_floor_under_the_sea() {
        use pyreal_engine::land::{BlockLand, LandField};
        let mut sea = LandField::new((0, 0xAD), (1, 1), glam::Vec2::ZERO);
        sea.add_block(&BlockLand {
            block: (0, 0xAD),
            heights: [0.0; 81],
            // Standing water (type 17) at every vertex.
            terrain: [17 << 2; 81],
            buildings: Vec::new(),
            footprints: Vec::new(),
            clearings: Vec::new(),
            drawn: None,
        });
        sea.finish(&pyreal_engine::water::WaterTable::default());
        let land_cell = pyreal_primitives::CellId(0x00AD_0015);
        let height = |z: f32, sealed: bool| {
            let at = glam::Vec3::new(72.0, 114.0, z);
            super::nav_mark_place(Some(&sea), land_cell, at, sealed).z
        };
        assert!((height(-12.0, true) + 12.0).abs() < 1e-5);
        assert!(height(-0.9, false).abs() < 1e-5);
        assert!((height(3.0, false) - 3.0).abs() < 1e-5);
        let raised = |z: f32| super::nav_mark_raised(Some(&sea), glam::Vec3::new(72.0, 114.0, z));
        assert!(
            raised(3.0) && !raised(0.5) && !raised(-3.0),
            "on a bridge alone"
        );
    }

    /// A mark goes up with the drawn land where it is dry, lies on the water whatever the bed under
    /// it does, and stays on a dungeon's floor.
    #[test]
    fn a_mark_goes_up_with_the_drawn_land_and_lies_on_the_water() {
        use pyreal_engine::drawn::BLOCK_SIDE;
        use pyreal_engine::land::{BlockLand, LandField};
        // The land drawn 0.75 m up all over, `word` at every vertex.
        let land = |word: u16| {
            let mut f = LandField::new((0, 0xAD), (1, 1), glam::Vec2::ZERO);
            f.add_block(&BlockLand {
                block: (0, 0xAD),
                heights: [0.0; 81],
                terrain: [word; 81],
                buildings: Vec::new(),
                footprints: Vec::new(),
                clearings: Vec::new(),
                drawn: Some(std::sync::Arc::new(vec![0.75; BLOCK_SIDE * BLOCK_SIDE])),
            });
            f.finish(&pyreal_engine::water::WaterTable::default());
            f
        };
        let (dry, sea) = (land(1 << 2), land(17 << 2));
        let lift = |land: &LandField, cell: u32, z: f32, sealed: bool| {
            let (cell, at) = (
                pyreal_primitives::CellId(cell),
                glam::Vec3::new(72.0, 114.0, z),
            );
            let laid = super::nav_mark_place(Some(land), cell, at, sealed).z;
            let lift = super::place_lift(Some(land), cell, at, sealed);
            assert!(
                (laid - z - lift).abs() < 1e-5,
                "a route's mark as any other"
            );
            lift
        };
        let close = |a: f32, b: f32| (a - b).abs() < 1e-5;
        assert!(close(lift(&dry, 0x00AD_0015, 0.0, false), 0.75));
        // Sunk by retail's physics beside the water, up onto the drawn land.
        assert!(close(lift(&dry, 0x00AD_0015, -0.45, false), 1.2));
        // On the water: its surface, however deep the place, and over it on a bridge as it is.
        for z in [-0.45, -0.9, -5.0] {
            assert!(close(lift(&sea, 0x00AD_0015, z, false), -z), "{z}");
        }
        assert!(close(lift(&sea, 0x00AD_0015, 0.5, false), 0.0));
        // A dungeon's floor under the land or the sea, from inside it and from the land over it.
        for land in [&dry, &sea] {
            assert!(close(lift(land, 0x00AD_0015, -12.0, true), 0.0));
            assert!(close(lift(land, 0x00AD_0100, -12.0, false), 0.0));
        }
        assert!(close(lift(&dry, 0x00AD_0015, -12.0, false), 0.0));
    }

    /// Capabilities listing `formats`, each with its colour spaces.
    fn caps(formats: &[(F, Cs)]) -> SurfaceCapabilities {
        SurfaceCapabilities {
            formats: formats.iter().map(|f| f.0).collect(),
            format_capabilities: formats
                .iter()
                .map(|&(format, color_spaces)| SurfaceFormatCapabilities {
                    format,
                    color_spaces,
                })
                .collect(),
            ..SurfaceCapabilities::default()
        }
    }

    /// A one-byte white picture (a glyph page) decodes to white, its byte the alpha.
    #[test]
    fn a_one_byte_white_picture_decodes_to_white_with_its_alpha() {
        let page = pyreal_primitives::TextureData {
            width: 3,
            height: 1,
            format: pyreal_primitives::TextureFormat::WhiteAlpha8,
            levels: vec![vec![0, 128, 255]],
        };
        assert_eq!(
            super::rgba_levels(&page),
            Some(vec![vec![
                255, 255, 255, 0, 255, 255, 255, 128, 255, 255, 255, 255
            ]])
        );
    }

    /// A storm's thunder is heard only where its rain is: outdoors as it always was, through a
    /// building's walls with the rain muffled, and not at all in a dungeon, where the rain is
    /// silent too and a peal already on its way is dropped.
    #[test]
    fn thunder_is_heard_only_where_the_rain_is() {
        use pyreal_audio::Room;
        let storm = super::Sky {
            rain: 1.0,
            storm: 1.0,
            gust: 0.0,
            strike: None,
        };
        let strike = super::Sky {
            strike: Some(pyreal_engine::sky_bolts::Strike {
                number: 7,
                seed: 3,
                age: 0.0,
                flash: 1.0,
                origin: glam::Vec2::new(0.0, pyreal_engine::sky_bolts::REACH.0),
                ground: true,
            }),
            ..storm
        };
        let hear = |room| {
            let (mut due, mut last) = (Vec::new(), None);
            let heard = |sky, clock, due: &mut _, last: &mut _| {
                super::weather_heard(sky, clock, room, Default::default(), due, last)
            };
            // A strike lit over two frames is one peal.
            heard(strike, 100.0, &mut due, &mut last);
            heard(strike, 100.1, &mut due, &mut last);
            assert!(due.len() <= 1, "{room:?}");
            let (sound, peals) = heard(storm, 106.0, &mut due, &mut last);
            assert!(due.is_empty(), "{room:?}: the peal is no longer due");
            (sound, peals)
        };
        let (out, out_peals) = hear(Room::Outdoors);
        assert_eq!((out.rain, out.storm, out.indoors), (1.0, 1.0, 0.0));
        assert_eq!(out_peals.len(), 1, "a strike outdoors is heard");
        assert!((out_peals[0].1 - 1.0).abs() < 1e-6, "at its full loudness");

        let (inside, inside_peals) = hear(Room::Building);
        assert_eq!(
            (inside.rain, inside.indoors),
            (1.0, 1.0),
            "the rain muffled"
        );
        assert_eq!(inside_peals.len(), 1, "a strike is heard from a building");
        assert!(inside_peals[0].1 < out_peals[0].1, "through the walls");

        let (below, below_peals) = hear(Room::Dungeon);
        assert_eq!((below.rain, below.storm, below.gust), (0.0, 0.0, 0.0));
        assert!(below_peals.is_empty(), "no thunder in a dungeon");

        // A peal due as the eye goes below is not heard there.
        let (mut due, mut last) = (Vec::new(), None);
        super::weather_heard(
            strike,
            100.0,
            Room::Outdoors,
            Default::default(),
            &mut due,
            &mut last,
        );
        let (_, late) = super::weather_heard(
            storm,
            106.0,
            Room::Dungeon,
            Default::default(),
            &mut due,
            &mut last,
        );
        assert!(late.is_empty() && due.is_empty());
    }

    #[test]
    fn the_frame_times_table_has_a_row_for_each_frame() {
        let times = FrameTimes {
            history: vec![(16.25, 0.0), (8.5, 7.125)],
            ..FrameTimes::default()
        };
        assert_eq!(
            times.table(),
            "frame\tperiod_ms\tgpu_ms\n1\t16.250\t0.000\n2\t8.500\t7.125\n"
        );
    }

    #[test]
    fn a_long_run_keeps_counting_frames_past_the_history_it_keeps() {
        let mut times = FrameTimes::default();
        for _ in 0..FrameTimes::KEPT {
            times.record(20.0, 0.0);
        }
        let beat = times.recorded();
        for _ in 0..3000 {
            times.record(19.0, 0.0);
        }
        // The minute after a full history still has its frames (a player's log read 0).
        assert_eq!(times.rows_since(beat).len(), 3000);
        assert_eq!(times.recorded(), FrameTimes::KEPT + 3000);
        assert!(times.history.len() <= FrameTimes::KEPT);
        assert!(times.rows_since(beat).iter().all(|r| r.0 == 19.0));
        let table = times.table();
        assert!(table.ends_with(&format!("{}\t19.000\t0.000\n", FrameTimes::KEPT + 3000)));
    }

    #[test]
    fn a_teleport_aim_names_its_landblock_and_the_spot_in_it() {
        let a = tele_aim_at((
            glam::Vec3::new(
                0xA9 as f32 * 192.0 + 20.5,
                0xB4 as f32 * 192.0 + 191.0,
                64.0,
            ),
            900.0,
        ))
        .expect("in the world");
        assert_eq!(a.cell, 0xA9B4_0000);
        assert!((a.x - 20.5).abs() < 1e-3 && (a.y - 191.0).abs() < 1e-3);
        assert_eq!((a.z, a.distance), (64.0, 900.0));
        assert_eq!(tele_aim_at((glam::Vec3::new(-1.0, 50.0, 0.0), 10.0)), None);
        assert_eq!(
            tele_aim_at((glam::Vec3::new(50.0, 255.0 * 192.0, 0.0), 10.0)),
            None
        );
    }

    #[test]
    fn hdr_takes_the_float_format_in_extended_linear_srgb() {
        let c = caps(&[
            (F::Bgra8UnormSrgb, Cs::SRGB),
            (F::Rgba16Float, Cs::SRGB | Cs::EXTENDED_SRGB_LINEAR),
        ]);
        assert_eq!(output_format(&c, true), F::Rgba16Float);
        assert_eq!(output_format(&c, false), F::Bgra8UnormSrgb);
    }

    /// Vulkan lists fp16 where only sRGB is supported for it (system HDR off): drawn as SDR.
    #[test]
    fn hdr_without_extended_linear_srgb_takes_the_srgb_format() {
        let c = caps(&[(F::Bgra8UnormSrgb, Cs::SRGB), (F::Rgba16Float, Cs::SRGB)]);
        assert_eq!(output_format(&c, true), F::Bgra8UnormSrgb);
    }

    #[test]
    fn hdr_without_a_float_format_takes_the_srgb_format() {
        let c = caps(&[(F::Bgra8Unorm, Cs::SRGB), (F::Rgba8UnormSrgb, Cs::SRGB)]);
        assert_eq!(output_format(&c, true), F::Rgba8UnormSrgb);
    }

    #[test]
    fn alpha_is_opaque_when_offered_and_the_first_offered_otherwise() {
        use wgpu::CompositeAlphaMode as A;
        let with = |modes: &[A]| SurfaceCapabilities {
            alpha_modes: modes.to_vec(),
            ..SurfaceCapabilities::default()
        };
        assert_eq!(
            alpha_mode(&with(&[A::PostMultiplied, A::Opaque])),
            A::Opaque
        );
        assert_eq!(
            alpha_mode(&with(&[A::Inherit, A::PreMultiplied])),
            A::Inherit
        );
        assert_eq!(alpha_mode(&with(&[])), A::Auto);
    }

    /// Plugins read a sealed room's own 20% white, not the sky's light, and the floor over either.
    #[test]
    fn plugins_read_the_light_of_the_room_they_are_in() {
        use super::{floor_ambient, Look, SkyLight};
        use pyreal_client_runtime::frame_hook::WorldLight;
        let look = Look::default();
        look.ambient_floor.set(0x60_6060);
        let sky = SkyLight::default();
        let read = |open_to_sky| {
            let drawn = floor_ambient(sky, open_to_sky, &look);
            assert_eq!(drawn.floor, glam::Vec3::splat(96.0 / 255.0));
            let own = look.world_ambient.get().expect("a frame's light");
            WorldLight::floored(own, look.ambient_floor.get())
        };
        let light = |ambient, without_floor| WorldLight {
            ambient,
            without_floor,
        };
        assert_eq!(read(false), light(0x60_6060, 0x33_3333));
        assert_eq!(read(true), light(0x60_6060, 0x4D_4D4D));
    }
}
