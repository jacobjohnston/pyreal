//! A presentation with no device that still builds and drives the world: the local body, its
//! physics, the streaming window, the server's objects and the calendar, with nothing drawn.
//!
//! [`crate::present::NullPresentation`] leaves the world empty, which is what a run that wants no
//! world asks for. `SimPresentation` is the same device (it draws nothing and counts what it was
//! asked to do) with the world builder behind the world methods: loading builds the world and
//! attaches the body ([`crate::world_build::load`]), streaming builds the blocks the window
//! wants, object dispatch is [`crate::world_objects`] with no appearance, and the scene's update
//! is [`crate::world_step::update`]. So an action a script or a front end injects reaches a body
//! that moves.
//!
//! A presentation that draws can wrap this one and draw the world state it holds.

use std::sync::Arc;

use pyreal_dat::RetailDatStore;
use pyreal_primitives::{CellId, DataId, Frame, ObjectId, Viewport};

use crate::present::{NullPresentation, PresentError, Presentation, Scene, SceneCensus, SceneMut};
use crate::scene::SceneConfig;
use crate::world_build::BlockResidency;
use crate::world_objects::{NoAppearance, ObjectCounters};
use crate::world_state::WorldState;
use crate::world_step::StepCounters;

/// The device-free presentation that builds a world. See the module header.
#[derive(Debug)]
pub struct SimPresentation {
    device: NullPresentation,
    world: Option<SimWorld>,
    /// Milliseconds of landblocks built a frame, while a teleport's destination loads behind portal
    /// space; everything at once otherwise.
    pub stream_budget: Option<f64>,
    /// What the frame simulation and object dispatch counted, over the whole run.
    pub steps: StepCounters,
    pub objects: ObjectCounters,
    /// The engine's placing of a jump behind portal space ([`SimPresentation::place_jumps_over`]).
    jump: SimJump,
}

/// A device that places a jump's destination a few milliseconds a drawn frame, as the engine
/// does behind portal space: only frames that draw the world place any of it.
#[derive(Debug, Default)]
struct SimJump {
    /// Drawn frames a jump takes; 0 places it at once.
    draws: u32,
    /// Drawn frames left of the jump being placed.
    left: u32,
    /// Whether portal space shows.
    portal: bool,
    /// The viewer's block when the world was last drawn.
    drawn_at: Option<(i32, i32)>,
}

/// The half of a device-free world the presentation holds beside the application's `WorldState`:
/// the configuration it was loaded with and its resident blocks.
#[derive(Debug)]
struct SimWorld {
    cfg: SceneConfig,
    residency: BlockResidency,
    /// Whether the window's queued blocks are kept waiting ([`SimPresentation::hold_streaming`]).
    held: bool,
}

impl SimPresentation {
    /// A presentation whose back buffer is `width` x `height`, with no world until one is loaded.
    #[must_use]
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            device: NullPresentation::new(width, height),
            world: None,
            stream_budget: None,
            steps: StepCounters::default(),
            objects: ObjectCounters::default(),
            jump: SimJump::default(),
        }
    }

    /// Place a jump behind portal space over `draws` frames that draw the world, as a device does
    /// a few milliseconds a frame; 0 places it at once.
    pub fn place_jumps_over(&mut self, draws: u32) {
        self.jump.draws = draws;
    }

    /// Keep the window's queued blocks waiting, unbuilt, while `held`, as a device that takes
    /// seconds to build them keeps them; with no world, nothing.
    pub fn hold_streaming(&mut self, held: bool) {
        if let Some(w) = self.world.as_mut() {
            w.held = held;
        }
    }

    /// Build the queued block of `landblock` now, the others kept waiting while held: as a device
    /// that builds the player's own block first and the blocks round it after.
    pub fn stream_block(
        &mut self,
        ws: &mut WorldState,
        store: &RetailDatStore,
        landblock: pyreal_primitives::LandblockId,
    ) {
        if let Some(sim) = self.world.as_mut() {
            let wanted = (i32::from(landblock.x()), i32::from(landblock.y()));
            sim.residency
                .stream_where(ws, store, &sim.cfg, |block| block == wanted);
        }
    }

    /// The device half, and what it was asked to do.
    #[must_use]
    pub fn device(&self) -> &NullPresentation {
        &self.device
    }

    /// The device counters, for a front end that also submits UI operations.
    pub fn counts_mut(&mut self) -> &mut crate::present::NullPresentationCounts {
        self.device.counts_mut()
    }

    /// The configuration the world was loaded with, when one is loaded: a presentation that
    /// draws it reads its render preferences, and applies the ones the player changes.
    #[must_use]
    pub fn config(&self) -> Option<&SceneConfig> {
        self.world.as_ref().map(|w| &w.cfg)
    }

    /// …writable.
    pub fn config_mut(&mut self) -> Option<&mut SceneConfig> {
        self.world.as_mut().map(|w| &mut w.cfg)
    }

    /// The resident blocks, when a world is loaded.
    pub fn resident_blocks(&self) -> impl Iterator<Item = (i32, i32)> + '_ {
        self.world.iter().flat_map(|w| w.residency.resident())
    }
}

impl Presentation for SimPresentation {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }

    fn prepare_graphics_device(&mut self) {
        self.device.prepare_graphics_device();
    }
    fn start_frame(&mut self) -> Result<(), PresentError> {
        self.device.start_frame()
    }
    fn set_game_viewport(&mut self, viewport: Option<Viewport>) {
        self.device.set_game_viewport(viewport);
    }
    fn draw_scene(&mut self, world: Option<&WorldState>) -> Result<(), PresentError> {
        let at = world.and_then(WorldState::viewer_block);
        let j = &mut self.jump;
        if j.portal && at != j.drawn_at && j.drawn_at.is_some() {
            j.left = j.draws;
        } else {
            j.left = j.left.saturating_sub(1);
        }
        j.drawn_at = at;
        self.device.draw_scene(world)
    }
    fn end_frame(&mut self) -> Result<(), PresentError> {
        self.device.end_frame()
    }
    fn wait_idle(&mut self) -> Result<(), PresentError> {
        self.device.wait_idle()
    }

    fn size(&self) -> (u32, u32) {
        self.device.size()
    }
    fn resize(&mut self, width: u32, height: u32) -> Result<(), PresentError> {
        self.device.resize(width, height)
    }
    fn set_presentation_sync(&mut self, full_screen: bool, sync_to_refresh: bool) {
        self.device
            .set_presentation_sync(full_screen, sync_to_refresh);
    }
    fn capture_png(&mut self, path: &std::path::Path) -> Result<(), PresentError> {
        self.device.capture_png(path)
    }

    fn apply_device_preference_requests(
        &mut self,
        requests: Vec<pyreal_client_contract::UiRequest>,
    ) -> Vec<pyreal_client_contract::UiRequest> {
        self.device.apply_device_preference_requests(requests)
    }
    fn apply_render_preference_requests(
        &mut self,
        requests: Vec<pyreal_client_contract::UiRequest>,
    ) -> Vec<pyreal_client_contract::UiRequest> {
        self.device.apply_render_preference_requests(requests)
    }

    fn load_first_pixel_scene(
        &mut self,
        assets: &dyn pyreal_primitives::AssetSource,
        id: DataId,
    ) -> Result<(), PresentError> {
        self.device.load_first_pixel_scene(assets, id)
    }

    /// The world, built with no device, with a body when the configuration asks for one.
    fn load_world(
        &mut self,
        store: &Arc<RetailDatStore>,
        cfg: SceneConfig,
        world: &mut Option<WorldState>,
    ) -> Result<(), pyreal_world_data::landblock::WorldError> {
        let _ = self.device.load_world(store, cfg, world);
        let (ws, residency) = crate::world_build::load(store, &cfg)?;
        *world = Some(ws);
        self.world = Some(SimWorld {
            cfg,
            residency,
            held: false,
        });
        Ok(())
    }

    fn release_world(&mut self, world: &mut Option<WorldState>) -> u32 {
        let _ = self.device.release_world(world);
        self.world = None;
        *world = None;
        0
    }

    fn stream_world(
        &mut self,
        store: &RetailDatStore,
        world: Option<&mut WorldState>,
    ) -> Result<(), pyreal_world_data::landblock::WorldError> {
        let _ = self.device.stream_world(store, None);
        if let (Some(ws), Some(sim)) = (world, self.world.as_mut()) {
            if !sim.held {
                sim.residency
                    .stream_within(ws, store, &sim.cfg, self.stream_budget);
            }
        }
        Ok(())
    }

    fn sync_objects(
        &mut self,
        store: &Arc<RetailDatStore>,
        stream: &mut crate::objects::ObjectStream,
        world: Option<&mut WorldState>,
    ) -> Result<(), pyreal_world_data::landblock::WorldError> {
        let _ = self.device.sync_objects(store, stream, None);
        if let (Some(ws), Some(sim)) = (world, self.world.as_ref()) {
            let Ok(()) = crate::world_objects::sync_objects(
                ws,
                store,
                &sim.cfg,
                stream,
                &mut self.objects,
                &mut NoAppearance,
            );
        }
        Ok(())
    }

    fn prepare_object_dispatch(
        &mut self,
        store: &Arc<RetailDatStore>,
        stream: &mut crate::objects::ObjectStream,
        world: Option<&mut WorldState>,
    ) -> Result<(), pyreal_world_data::landblock::WorldError> {
        let _ = self.device.prepare_object_dispatch(store, stream, None);
        if let (Some(ws), Some(sim)) = (world, self.world.as_ref()) {
            let Ok(()) = crate::world_objects::prepare_object_dispatch(
                ws,
                store,
                &sim.cfg,
                stream,
                &mut self.objects,
                &mut NoAppearance,
            );
        }
        Ok(())
    }

    fn update_render_preferences(
        &mut self,
        store: &RetailDatStore,
        _world: Option<&mut WorldState>,
    ) -> Result<(), pyreal_world_data::landblock::WorldError> {
        self.device.update_render_preferences(store, None)
    }

    fn set_world_view_state(&mut self, hidden: bool, view_distance: Option<f32>) {
        self.device.set_world_view_state(hidden, view_distance);
    }

    fn set_portal_look(&mut self, look: Option<pyreal_client_contract::teleport::PortalLook>) {
        self.jump.portal = look.is_some();
    }

    fn loading_destination(&self) -> bool {
        self.jump.portal && self.jump.left > 0
    }

    fn overlay_upload(
        &mut self,
        texture: pyreal_client_contract::overlay::OverlayTexture,
        data: &pyreal_primitives::TextureData,
    ) -> Result<(), PresentError> {
        self.device.overlay_upload(texture, data)
    }
    fn set_popout_pictures(
        &mut self,
        pictures: Vec<pyreal_client_contract::overlay::PopoutPicture>,
    ) {
        self.device.set_popout_pictures(pictures);
    }
    fn take_popout_failures(&mut self) -> Vec<u32> {
        self.device.take_popout_failures()
    }
    fn draws_popouts(&self) -> bool {
        self.device.draws_popouts()
    }
    fn overlay_release(
        &mut self,
        texture: pyreal_client_contract::overlay::OverlayTexture,
    ) -> pyreal_client_contract::overlay::OverlayReleased {
        self.device.overlay_release(texture)
    }
    fn draw_overlay(
        &mut self,
        items: &[pyreal_client_contract::overlay::OverlayItem],
    ) -> Result<(), PresentError> {
        self.device.draw_overlay(items)
    }
    fn set_ground_markers(&mut self, markers: &[pyreal_client_contract::overlay::GroundMarker]) {
        self.device.set_ground_markers(markers);
    }
    fn set_selection_marked(&mut self, marked: bool) {
        self.device.set_selection_marked(marked);
    }
    fn set_ground_marks(&mut self, marks: &[pyreal_client_contract::overlay::GroundMark]) {
        self.device.set_ground_marks(marks);
    }
    fn set_world_bands(&mut self, bands: &[pyreal_client_contract::overlay::WorldBand]) {
        self.device.set_world_bands(bands);
    }
    fn set_waypoint_ring(&mut self, ring: Option<pyreal_client_contract::overlay::WaypointRing>) {
        self.device.set_waypoint_ring(ring);
    }
    fn set_range_rings(&mut self, rings: Option<pyreal_client_contract::overlay::RangeRings>) {
        self.device.set_range_rings(rings);
    }
    fn set_waypoint_beacon(
        &mut self,
        beacon: Option<pyreal_client_contract::overlay::WaypointBeacon>,
    ) {
        self.device.set_waypoint_beacon(beacon);
    }
    fn set_awake(&mut self, places: &[pyreal_client_contract::overlay::AwakePlace]) {
        self.device.set_awake(places);
    }
    fn set_nav_marks(&mut self, marks: &[pyreal_client_contract::overlay::NavMark]) {
        self.device.set_nav_marks(marks);
    }
    fn set_land_shade(&mut self, shade: Option<pyreal_client_contract::overlay::LandShade>) {
        self.device.set_land_shade(shade);
    }

    fn preview_ensure(
        &mut self,
        id: pyreal_client_contract::overlay::PreviewSpace,
        assets: &std::sync::Arc<pyreal_world_data::anim_assets::DatAnimAssets>,
    ) -> bool {
        self.device.preview_ensure(id, assets)
    }
    fn preview_set_light(
        &mut self,
        id: pyreal_client_contract::overlay::PreviewSpace,
        light: pyreal_client_contract::overlay::PreviewLight,
        intensity: f32,
        direction: pyreal_primitives::Vec3,
    ) {
        self.device
            .preview_set_light(id, light, intensity, direction)
    }
    fn preview_use_world_fov(&mut self, id: pyreal_client_contract::overlay::PreviewSpace) {
        self.device.preview_use_world_fov(id)
    }
    fn preview_set_fov(&mut self, id: pyreal_client_contract::overlay::PreviewSpace, radians: f32) {
        self.device.preview_set_fov(id, radians)
    }
    fn preview_set_camera_position(
        &mut self,
        id: pyreal_client_contract::overlay::PreviewSpace,
        position: pyreal_primitives::Vec3,
    ) {
        self.device.preview_set_camera_position(id, position)
    }
    fn preview_set_camera_direction(
        &mut self,
        id: pyreal_client_contract::overlay::PreviewSpace,
        direction: pyreal_primitives::Vec3,
    ) {
        self.device.preview_set_camera_direction(id, direction)
    }
    fn preview_set_camera_direction_degrees(
        &mut self,
        id: pyreal_client_contract::overlay::PreviewSpace,
        degrees: pyreal_primitives::Vec3,
    ) {
        self.device
            .preview_set_camera_direction_degrees(id, degrees)
    }
    fn preview_remove_all_objects(&mut self, id: pyreal_client_contract::overlay::PreviewSpace) {
        self.device.preview_remove_all_objects(id)
    }
    fn preview_add_object(
        &mut self,
        id: pyreal_client_contract::overlay::PreviewSpace,
        store: &pyreal_dat::RetailDatStore,
        setup: DataId,
    ) -> Result<Option<usize>, PresentError> {
        self.device.preview_add_object(id, store, setup)
    }
    fn preview_add_object_dressed(
        &mut self,
        id: pyreal_client_contract::overlay::PreviewSpace,
        store: &pyreal_dat::RetailDatStore,
        setup: DataId,
        objdesc: Option<&pyreal_animation::parts::ObjDesc>,
    ) -> Result<Option<usize>, PresentError> {
        self.device
            .preview_add_object_dressed(id, store, setup, objdesc)
    }
    fn preview_set_heading(
        &mut self,
        id: pyreal_client_contract::overlay::PreviewSpace,
        index: usize,
        degrees: f32,
    ) {
        self.device.preview_set_heading(id, index, degrees)
    }
    fn preview_set_scale(
        &mut self,
        id: pyreal_client_contract::overlay::PreviewSpace,
        index: usize,
        scale: f32,
    ) {
        self.device.preview_set_scale(id, index, scale)
    }
    fn preview_reach(
        &mut self,
        id: pyreal_client_contract::overlay::PreviewSpace,
        index: usize,
        store: &pyreal_dat::RetailDatStore,
    ) -> Option<pyreal_client_contract::overlay::PreviewReach> {
        self.device.preview_reach(id, index, store)
    }
    fn preview_set_sequence_animation(
        &mut self,
        id: pyreal_client_contract::overlay::PreviewSpace,
        index: usize,
        animation: DataId,
        clear: bool,
        low_frame: i32,
        framerate: f32,
    ) -> bool {
        self.device
            .preview_set_sequence_animation(id, index, animation, clear, low_frame, framerate)
    }
    fn preview_clear_sequence_anims(
        &mut self,
        id: pyreal_client_contract::overlay::PreviewSpace,
        index: usize,
    ) {
        self.device.preview_clear_sequence_anims(id, index)
    }
    fn preview_has_anims(
        &self,
        id: pyreal_client_contract::overlay::PreviewSpace,
        index: usize,
    ) -> bool {
        self.device.preview_has_anims(id, index)
    }
    fn preview_use_time(&mut self, id: pyreal_client_contract::overlay::PreviewSpace, dt: f64) {
        self.device.preview_use_time(id, dt)
    }
    fn preview_curr_frame_number(
        &self,
        id: pyreal_client_contract::overlay::PreviewSpace,
        index: usize,
    ) -> Option<u32> {
        self.device.preview_curr_frame_number(id, index)
    }

    fn scene<'a>(&'a self, world: Option<&'a WorldState>) -> Option<Box<dyn Scene + 'a>> {
        Some(Box::new(SimScene {
            ws: world?,
            sim: self.world.as_ref()?,
        }))
    }

    fn scene_mut<'a>(
        &'a mut self,
        world: Option<&'a mut WorldState>,
    ) -> Option<Box<dyn SceneMut + 'a>> {
        let Self {
            world: sim, steps, ..
        } = self;
        Some(Box::new(SimSceneMut {
            ws: world?,
            sim: sim.as_mut()?,
            steps,
        }))
    }
}

/// The world as the frame reads it, with nothing drawn.
#[derive(Debug)]
struct SimScene<'a> {
    ws: &'a WorldState,
    sim: &'a SimWorld,
}

/// …and as it writes it.
#[derive(Debug)]
struct SimSceneMut<'a> {
    ws: &'a mut WorldState,
    sim: &'a mut SimWorld,
    steps: &'a mut StepCounters,
}

/// The reads both views answer the same way, from the world state and the configuration.
trait SimHalves {
    fn halves(&self) -> (&WorldState, &SimWorld);
}

impl SimHalves for SimScene<'_> {
    fn halves(&self) -> (&WorldState, &SimWorld) {
        (self.ws, self.sim)
    }
}

impl SimHalves for SimSceneMut<'_> {
    fn halves(&self) -> (&WorldState, &SimWorld) {
        (self.ws, self.sim)
    }
}

/// The census of a world with no drawing: only what the world state counts.
fn census(ws: &WorldState, sim: &SimWorld) -> SceneCensus {
    SceneCensus {
        blocks_meshed: sim.residency.resident().count(),
        server_objects_animated: ws.objects.values().filter(|o| o.sim.animated).count(),
        server_objects_held: ws
            .objects
            .values()
            .filter(|o| o.sim.parent.is_some() && o.drawn)
            .count(),
        ..SceneCensus::default()
    }
}

macro_rules! impl_sim_scene_reads {
    ($ty:ty) => {
        impl Scene for $ty {
            fn world(&self) -> &WorldState {
                self.halves().0
            }
            fn character(&self) -> Option<&crate::character::Character> {
                self.halves().0.character.as_ref()
            }
            fn census(&self) -> SceneCensus {
                let (ws, sim) = self.halves();
                census(ws, sim)
            }
            fn server_object_count(&self) -> usize {
                self.halves().0.server_object_count()
            }
            fn viewer_cell_id(&self) -> Option<CellId> {
                self.halves().0.viewer_cell_id()
            }
            fn viewer_block(&self) -> Option<(i32, i32)> {
                self.halves().0.viewer_block()
            }
            fn loading_near_viewer(&self) -> bool {
                let (ws, sim) = self.halves();
                sim.residency.loading_near_viewer(ws, &sim.cfg)
            }
            fn blocks_pending(&self) -> usize {
                usize::from(self.halves().1.residency.has_pending())
            }
            fn interior_batches(&self) -> usize {
                0
            }
            fn game_date_time(&self) -> Option<(String, String)> {
                self.halves().0.game_date_time()
            }
            fn day_clock(&self) -> Option<pyreal_client_contract::view::DayClock> {
                self.halves().0.day_clock()
            }
            fn render_preferences(&self) -> crate::render_prefs::RenderPreferences {
                self.halves().1.cfg.render
            }
            fn server_object_frame(&self, id: ObjectId) -> Option<Frame> {
                self.halves().0.server_object_frame(id)
            }
            fn effective_viewport(&self, width: u32, height: u32) -> Viewport {
                Viewport {
                    x: 0,
                    y: 0,
                    width,
                    height,
                }
            }
            fn view_params(
                &self,
                width: u32,
                height: u32,
            ) -> pyreal_client_contract::camera::ViewParams {
                pyreal_client_contract::camera::ViewParams {
                    viewport: self.effective_viewport(width, height),
                    fov_y_rad: self.halves().1.cfg.render.game_fov_rad(),
                    ..pyreal_client_contract::camera::ViewParams::default()
                }
            }
            fn as_pick_scene(&self) -> &dyn crate::pick::PickScene {
                self
            }
            fn take_selected_part_drawn(&self) -> bool {
                false
            }
            fn set_selected_object_id(&self, _id: Option<ObjectId>) {}
            fn listener(&self) -> pyreal_audio::Listener {
                self.halves().0.listener()
            }
            fn terrain_neighbourhood(&self) -> pyreal_audio::TerrainNeighbourhood {
                let (ws, sim) = self.halves();
                sim.residency.terrain_neighbourhood(ws)
            }
            fn character_sound_table(&self) -> Option<DataId> {
                self.halves().0.character_sound_table()
            }
            fn weather_sound(&self) -> pyreal_audio::WeatherSound {
                self.halves().0.weather_sound
            }
            fn sound_room(&self) -> pyreal_audio::Room {
                crate::world_build::BlockResidency::sound_room(self.halves().0)
            }
            fn region(&self) -> &pyreal_assets::Region {
                self.halves().1.residency.region()
            }
        }

        impl crate::pick::PickScene for $ty {
            fn viewer(&self) -> Frame {
                self.halves().0.camera.frame()
            }
            fn object_frame(&self, id: ObjectId) -> Option<Frame> {
                self.halves().0.server_object_frame(id)
            }
            fn fov_y_rad(&self, _screen: (u32, u32)) -> f32 {
                self.halves().1.cfg.render.game_fov_rad()
            }
            fn local_body(&self) -> Option<crate::pick::LocalBody> {
                let c = self.halves().0.character.as_ref()?;
                let d = c.driver();
                // Seen from its own eyes the body is not drawn, and offers nothing to a click.
                let eyes = c.camera.from_the_eyes();
                Some(crate::pick::LocalBody {
                    id: c.object_id(),
                    setup: c.setup_id(),
                    placement: crate::models::PLACEMENT_RESTING,
                    parts: d
                        .part_array
                        .parts
                        .iter()
                        .map(|p| crate::pick::LocalBodyPart {
                            pos: p.pos,
                            gfxobj_scale: p.gfxobj_scale,
                            no_draw: p.no_draw() || eyes,
                        })
                        .collect(),
                })
            }
            fn object_part_frames(&self, id: ObjectId) -> Option<Vec<Frame>> {
                self.halves().0.server_object_part_frames(id)
            }
        }
    };
}

impl_sim_scene_reads!(SimScene<'_>);
impl_sim_scene_reads!(SimSceneMut<'_>);

impl SceneMut for SimSceneMut<'_> {
    fn world_mut(&mut self) -> &mut WorldState {
        self.ws
    }

    fn take_sound_events(&mut self) -> Vec<crate::audio::SoundTrigger> {
        crate::world_step::process_hooks(self.ws, self.steps);
        std::mem::take(&mut self.ws.pending_sound)
    }

    fn update(
        &mut self,
        input: crate::camera::CameraInput,
        character: crate::character::CharacterInput,
        now: pyreal_primitives::LocalTime,
        dt: f32,
    ) {
        crate::world_step::update(
            self.ws,
            &mut self.sim.residency,
            &self.sim.cfg,
            input,
            character,
            now,
            dt,
            self.steps,
        );
    }

    fn apply_camera_translucency(&mut self) {
        crate::world_step::apply_camera_translucency(self.ws, &self.sim.cfg);
    }

    fn release_landscape_for_teleport(&mut self, destination: pyreal_primitives::LandblockId) {
        let SimWorld { cfg, residency, .. } = &mut *self.sim;
        let _ = residency.release_for_teleport(self.ws, cfg, destination);
    }

    /// No particles are simulated with no device, so there is no manager to replace.
    fn replace_player_particle_script(&mut self, _script: DataId) -> bool {
        false
    }

    fn set_environment_override_state(
        &mut self,
        state: crate::environment::EnvironmentOverrideState,
    ) {
        self.ws.environment_override = state;
    }

    /// The override's flags only switch sky passes, and there is no sky.
    fn sync_environment_override_flags(&mut self) {}

    fn set_always_daylight(&mut self, on: bool) -> bool {
        if self.ws.always_daylight == on {
            return false;
        }
        self.ws.always_daylight = on;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actions::{names, Action};
    use crate::app::{App, NullShell, Platform};
    use crate::config::Config;

    #[test]
    #[cfg_attr(
        not(feature = "retail-dats"),
        ignore = "reads retail dats: --features retail-dats"
    )]
    fn input_and_frame_motion_bridges_count_only_changed_facts_and_leave_absent_bodies_alone() {
        let store = Arc::new(pyreal_dat::testing::open_store().expect("retail dats"));
        let mut app = App::<NullShell>::bring_up_with_store(
            Config {
                headless: true,
                connect: false,
                sound: false,
                ..Config::default()
            },
            Some(Arc::clone(&store)),
            |_| Ok(Platform::headless(64, 64)),
            |_, _, _, _| Ok(Box::new(SimPresentation::new(64, 64))),
        )
        .expect("bring-up");
        app.load_static_scene(SceneConfig {
            landblock: 0xA9B4,
            character: true,
            ..SceneConfig::default()
        })
        .expect("world with body");
        let set_motion = |app: &App<NullShell>, style, forward| {
            let body = app.world.as_ref().unwrap().character.as_ref().unwrap();
            let mut driver = body.driver_mut();
            driver.movement.interp.interpreted_state.current_style =
                pyreal_animation::MotionCommand(style);
            driver.movement.interp.interpreted_state.forward_command =
                pyreal_animation::MotionCommand(forward);
        };
        let input = |app: &mut App<NullShell>| {
            app.interaction.prepare_ui_dispatch(
                app.world.as_ref().unwrap().character.as_ref(),
                &mut app.objects.world,
                (64, 64),
            );
        };
        let frame = |app: &mut App<NullShell>| {
            let scene = app.present.scene(app.world.as_ref());
            let _ = crate::interaction::draw_use_time_with_chat_focus(
                &mut app.interaction,
                &store,
                scene.as_deref(),
                &mut app.objects,
                None,
                Vec::new(),
                false,
                (64, 64),
                pyreal_primitives::LocalTime(1.0),
                &mut |_| {},
            );
        };
        set_motion(&app, 0x8000_0046, 0x4100_0003);
        input(&mut app);
        assert_eq!(app.interaction.stats.combat_style_bridges, 2);
        frame(&mut app);
        assert_eq!(app.interaction.stats.combat_style_bridges, 2);
        assert_eq!(app.objects.world.combat.current_style, 0x8000_0046);
        assert_eq!(app.objects.world.combat.forward_command, 0x4100_0003);
        set_motion(&app, 0x8000_003d, 0x4100_0003);
        frame(&mut app);
        assert_eq!(app.interaction.stats.combat_style_bridges, 3);
        assert_eq!(app.objects.world.combat.current_style, 0x8000_003d);
        set_motion(&app, 0x8000_003d, 0x4500_0005);
        input(&mut app);
        assert_eq!(app.interaction.stats.combat_style_bridges, 4);
        assert_eq!(app.objects.world.combat.forward_command, 0x4500_0005);
        frame(&mut app);
        assert_eq!(app.interaction.stats.combat_style_bridges, 4);
        app.world.as_mut().unwrap().character = None;
        input(&mut app);
        frame(&mut app);
        assert_eq!(app.interaction.stats.combat_style_bridges, 4);
        assert_eq!(app.objects.world.combat.current_style, 0x8000_003d);
        assert_eq!(app.objects.world.combat.forward_command, 0x4500_0005);
    }

    /// Backing up through a cast, under the orbit camera (`orbit`, character-based) or the game's
    /// own: how far the body goes while the server plays the cast's gesture for the player and
    /// brings them back to the ready.
    fn backed_up_through_a_cast(orbit: bool) -> f32 {
        let store = Arc::new(pyreal_dat::testing::open_store().expect("retail dats"));
        let mut app = App::<NullShell>::bring_up_with_store(
            Config {
                headless: true,
                frames: None,
                connect: false,
                sound: false,
                dat_dir: std::path::PathBuf::from("a directory that does not exist"),
                ..Config::default()
            },
            Some(store),
            |_| Ok(Platform::headless(64, 64)),
            |_, _, _, _| Ok(Box::new(SimPresentation::new(64, 64))),
        )
        .expect("bring-up");
        let mut shell = NullShell;
        app.start_shell(&mut shell).expect("the shell starts");
        app.load_static_scene(SceneConfig {
            landblock: 0xA9B4,
            character: true,
            ..SceneConfig::default()
        })
        .expect("the world loads");
        if orbit {
            app.orbit = Some(crate::orbit::OrbitSettings::defaults(
                crate::orbit::MovementMode::Character,
            ));
        }
        // The server's motion for the player in the magic stance, at `forward` (an index into
        // the command table: 3 is Ready, 51 a cast gesture).
        let server_motion = |app: &mut App<NullShell>, stamp: u16, forward: u16| {
            let buf = pyreal_protocol::movement::MovementBuffer {
                movement_timestamp: stamp,
                server_control_timestamp: stamp,
                autonomous: false,
                body: pyreal_protocol::movement::MovementBody {
                    movement_type: 0,
                    motion_flags: 0,
                    current_style: 73,
                    interpreted: Some(pyreal_protocol::movement::InterpretedMotionState {
                        current_style: Some(73),
                        forward_command: Some(forward),
                        forward_speed: Some(2.0),
                        sidestep_command: None,
                        sidestep_speed: None,
                        turn_command: None,
                        turn_speed: None,
                        actions: Vec::new(),
                    }),
                    sticky_object: None,
                    unhandled: Vec::new(),
                },
            };
            let objects = &app.objects;
            app.world
                .as_mut()
                .expect("a world")
                .dispatch_player_movement(&buf, objects);
        };
        let position = |app: &App<NullShell>| {
            app.world
                .as_ref()
                .and_then(|w| w.character.as_ref())
                .map(crate::character::Character::position)
                .expect("a body")
                .frame
                .origin
        };
        for _ in 0..10 {
            assert!(app.frame(&mut shell));
        }
        server_motion(&mut app, 2, 3);
        for _ in 0..60 {
            assert!(app.frame(&mut shell));
        }
        app.objects.world.magic.casting = true;
        let back = names::action_for_enum_name("MovementBackup").expect("a shipped name");
        app.inject_action(Action::begin(back));
        for _ in 0..5 {
            assert!(app.frame(&mut shell));
        }
        let start = position(&app);
        server_motion(&mut app, 3, 51);
        for _ in 0..14 {
            assert!(app.frame(&mut shell));
        }
        server_motion(&mut app, 4, 3);
        for _ in 0..25 {
            assert!(app.frame(&mut shell));
        }
        let end = position(&app);
        pyreal_primitives::num::math::hypotf(end.x - start.x, end.y - start.y)
    }

    #[test]
    #[cfg_attr(
        not(feature = "retail-dats"),
        ignore = "reads the retail dats: --features retail-dats"
    )]
    fn through_a_cast_the_orbit_camera_moves_the_body_exactly_as_the_game_s_camera_does() {
        // The server's motion for the player during a cast holds the body by the game's rule,
        // under either camera; moving through a long cast's windup comes from that same rule.
        let orbit = backed_up_through_a_cast(true);
        let game = backed_up_through_a_cast(false);
        assert!(
            (orbit - game).abs() < 0.05,
            "the orbit camera {orbit} m, the game's {game} m"
        );
    }

    /// What a body did through a cast under the Horizon camera (`movement`), or the original
    /// game's own camera and keys (`None`), with the cast key,
    /// S and A pressed and the cast's answers and motions arriving on the frames they did in a
    /// recorded session at 240 frames a second: the player casts, presses the cast key again
    /// every fifth of a second or so (each refused at once as too busy), presses S and A a
    /// little under a second in, goes on pressing the cast key with them held, and lets them go
    /// half a second later, the spell's windup still playing.
    struct SpammedCast {
        /// The heading when S and A were pressed and when they were let go.
        heading: (f32, f32),
        /// How far the body went back and left of the way it faced while they were held.
        back: f32,
        left: f32,
        /// Whether the facing was held on every frame they were.
        locked_throughout: bool,
    }

    /// What happens on a frame of a played cast ([`played_cast`]).
    #[derive(Clone, Copy)]
    enum CastEvent {
        Cast,
        TooBusy,
        /// S and A pressed, or let go.
        Keys(bool),
        Windup,
    }

    /// The body after each of `frames` frames at 240 a second, each of `events` happening on the
    /// frame beside it, and whether the facing was held then: under the Horizon camera
    /// (`movement`), or with the original game's own camera and keys (`None`).
    fn played_cast(
        movement: Option<crate::orbit::MovementMode>,
        events: &[(usize, CastEvent)],
        frames: usize,
    ) -> Vec<(pyreal_primitives::Frame, bool)> {
        use CastEvent::{Cast, Keys, TooBusy, Windup};
        let store = Arc::new(pyreal_dat::testing::open_store().expect("retail dats"));
        let mut hud = crate::hud::Hud::new();
        hud.load_tables(&store, &pyreal_client_model::World::new());
        let table = hud.spell_table.expect("the spell table");
        let spell = *table
            .spells
            .iter()
            .find(|(_, b)| b.bitfield & pyreal_client_model::magic::spell_index::SELF_TARGETED != 0)
            .expect("a spell cast on oneself")
            .0;
        let mut app = App::<NullShell>::bring_up_with_store(
            Config {
                headless: true,
                frames: None,
                connect: false,
                sound: false,
                dat_dir: std::path::PathBuf::from("a directory that does not exist"),
                ..Config::default()
            },
            Some(store),
            |_| {
                let mut p = Platform::headless(64, 64);
                p.clock = Box::new(crate::platform::clock::FixedStepClock::new(1.0 / 240.0));
                Ok(p)
            },
            |_, _, _, _| Ok(Box::new(SimPresentation::new(64, 64))),
        )
        .expect("bring-up");
        let mut shell = NullShell;
        app.start_shell(&mut shell).expect("the shell starts");
        app.load_static_scene(SceneConfig {
            landblock: 0xA9B4,
            character: true,
            ..SceneConfig::default()
        })
        .expect("the world loads");
        app.orbit = movement.map(crate::orbit::OrbitSettings::defaults);
        app.objects.world.magic.spell_table = Some(Arc::new(table));
        let server_motion = |app: &mut App<NullShell>, stamp: u16, forward: u16| {
            let buf = pyreal_protocol::movement::MovementBuffer {
                movement_timestamp: stamp,
                server_control_timestamp: stamp,
                autonomous: false,
                body: pyreal_protocol::movement::MovementBody {
                    movement_type: 0,
                    motion_flags: 0,
                    current_style: 73,
                    interpreted: Some(pyreal_protocol::movement::InterpretedMotionState {
                        current_style: Some(73),
                        forward_command: Some(forward),
                        forward_speed: Some(2.0),
                        sidestep_command: None,
                        sidestep_speed: None,
                        turn_command: None,
                        turn_speed: None,
                        actions: Vec::new(),
                    }),
                    sticky_object: None,
                    unhandled: Vec::new(),
                },
            };
            let objects = &app.objects;
            app.world
                .as_mut()
                .expect("a world")
                .dispatch_player_movement(&buf, objects);
        };
        let body = |app: &App<NullShell>| {
            app.world
                .as_ref()
                .and_then(|w| w.character.as_ref())
                .map(crate::character::Character::position)
                .expect("a body")
                .frame
        };
        for _ in 0..10 {
            assert!(app.frame(&mut shell));
        }
        server_motion(&mut app, 2, 3);
        for _ in 0..60 {
            assert!(app.frame(&mut shell));
        }
        let back = names::action_for_enum_name("MovementBackup").expect("a shipped name");
        let left = names::action_for_enum_name("MovementTurnLeft").expect("a shipped name");
        let mut out = Vec::with_capacity(frames);
        for f in 0..frames {
            for (_, e) in events.iter().filter(|(at, _)| *at == f) {
                match e {
                    Cast => app.interaction.queue(
                        Vec::new(),
                        vec![pyreal_client_contract::view::UiRequest::CastSpell {
                            spell_id: spell,
                        }],
                    ),
                    TooBusy => {
                        app.objects.world.use_done(0x1d);
                    }
                    Keys(down) => {
                        let make = if *down { Action::begin } else { Action::end };
                        app.inject_action(make(back));
                        app.inject_action(make(left));
                    }
                    Windup => server_motion(&mut app, 3, 120),
                }
            }
            assert!(app.frame(&mut shell));
            out.push((body(&app), app.orbit_keys.locked()));
        }
        out
    }

    fn spammed_cast(movement: Option<crate::orbit::MovementMode>) -> SpammedCast {
        use CastEvent::{Cast, Keys, TooBusy, Windup};
        // The frames, from the first cast, on which each thing happened.
        let events = [
            (0, Cast),
            (52, Cast),
            (57, TooBusy),
            (100, Cast),
            (102, TooBusy),
            (148, Cast),
            (150, TooBusy),
            (195, Cast),
            (199, TooBusy),
            (205, Keys(true)),
            (232, Windup),
            (249, Cast),
            (253, TooBusy),
            (299, Cast),
            (301, TooBusy),
        ];
        let played = played_cast(movement, &events, 328);
        let (start, end) = (played[205].0, played[327].0);
        let locked_throughout = played[205..].iter().all(|(_, locked)| *locked);
        let h0 = pyreal_animation::frame::get_heading(&start);
        let h = h0.to_radians();
        let (sin, cos) = (
            pyreal_primitives::num::math::sinf(h),
            pyreal_primitives::num::math::cosf(h),
        );
        let (dx, dy) = (end.origin.x - start.origin.x, end.origin.y - start.origin.y);
        SpammedCast {
            heading: (h0, pyreal_animation::frame::get_heading(&end)),
            back: -(dx * sin + dy * cos),
            left: -(dx * cos - dy * sin),
            locked_throughout,
        }
    }

    #[test]
    #[cfg_attr(
        not(feature = "retail-dats"),
        ignore = "reads the retail dats: --features retail-dats"
    )]
    fn s_and_a_back_up_and_step_left_through_a_cast_however_often_the_cast_key_is_pressed_again() {
        let r = spammed_cast(Some(crate::orbit::MovementMode::Camera));
        assert!(
            r.locked_throughout,
            "the facing is held while the spell is cast"
        );
        assert!(
            ((r.heading.1 - r.heading.0 + 540.0).rem_euclid(360.0) - 180.0).abs() < 0.5,
            "A steps rather than turning: {:?}",
            r.heading
        );
        assert!(
            r.back > 0.3 && r.left > 0.3,
            "it backed up and stepped left, the cast key pressed again on the way: {} back, {} left",
            r.back,
            r.left
        );
    }

    #[test]
    #[cfg_attr(
        not(feature = "retail-dats"),
        ignore = "reads the retail dats: --features retail-dats"
    )]
    fn under_character_based_movement_keys_move_the_body_through_a_cast_as_the_original_game_s_do()
    {
        use crate::orbit::MovementMode;
        let turned =
            |r: &SpammedCast| (r.heading.1 - r.heading.0 + 540.0).rem_euclid(360.0) - 180.0;
        let game = spammed_cast(None);
        assert!(
            turned(&game).abs() > 5.0,
            "the original game's A turns: {:?}",
            game.heading
        );
        for movement in [MovementMode::Classic, MovementMode::Character] {
            let r = spammed_cast(Some(movement));
            assert!(
                (turned(&r) - turned(&game)).abs() < 0.5
                    && (r.back - game.back).abs() < 0.02
                    && (r.left - game.left).abs() < 0.02,
                "{movement:?}: turned {} back {} left {}; the original game's {} {} {}",
                turned(&r),
                r.back,
                r.left,
                turned(&game),
                game.back,
                game.left
            );
        }
    }

    #[test]
    #[cfg_attr(
        not(feature = "retail-dats"),
        ignore = "reads the retail dats: --features retail-dats"
    )]
    fn a_second_cast_stops_a_slide_until_the_keys_are_pressed_again_except_by_the_camera() {
        use crate::orbit::MovementMode;
        use CastEvent::{Cast, Keys, TooBusy, Windup};
        // Keys pressed in the windup, the cast key again with them held, then let go and pressed.
        let events = [
            (0, Cast),
            (20, Windup),
            (60, Keys(true)),
            (180, Cast),
            (184, TooBusy),
            (300, Keys(false)),
            (310, Keys(true)),
        ];
        let game = played_cast(None, &events, 430);
        for movement in [
            None,
            Some(MovementMode::Classic),
            Some(MovementMode::Character),
            Some(MovementMode::Camera),
        ] {
            let played = played_cast(movement, &events, 430);
            // How far the body goes from one frame to another, and how far round it turns.
            let went = |a: &pyreal_primitives::Frame, b: &pyreal_primitives::Frame| {
                let heading = pyreal_animation::frame::get_heading;
                (
                    pyreal_primitives::num::math::hypotf(
                        b.origin.x - a.origin.x,
                        b.origin.y - a.origin.y,
                    ),
                    ((heading(b) - heading(a) + 540.0).rem_euclid(360.0) - 180.0).abs(),
                )
            };
            let moves = |from: usize, to: usize| {
                let (far, round) = went(&played[from].0, &played[to].0);
                far > 0.1 || round > 5.0
            };
            assert!(moves(100, 178), "{movement:?}: the keys move the body");
            assert!(moves(330, 428), "{movement:?}: and pressed again");
            let by_camera = movement == Some(MovementMode::Camera);
            let (far, round) = went(&played[200].0, &played[298].0);
            assert_eq!(
                far < 0.02 && round < 0.5,
                !by_camera,
                "{movement:?}: after the second cast: {far} m, {round} degrees"
            );
            if !by_camera {
                for (f, ((a, _), (b, _))) in game.iter().zip(&played).enumerate() {
                    let (far, round) = went(a, b);
                    assert!(
                        far < 0.02 && round < 0.5,
                        "{movement:?}: {far} m and {round} degrees off the original game at {f}"
                    );
                }
            }
        }
    }

    /// The whole application with no device: a headless `App` over a `SimPresentation` loads a
    /// world with a body, and a `MovementForward` injected into its action queue (as a script or
    /// a key would) walks the body forward.
    #[test]
    #[cfg_attr(
        not(feature = "retail-dats"),
        ignore = "reads the retail dats: --features retail-dats"
    )]
    fn movement_forward_walks_a_body_the_app_built_with_no_device() {
        let store = Arc::new(pyreal_dat::testing::open_store().unwrap_or_else(|| {
            panic!(
                "the retail dats are this test's oracle and they are not under {}",
                pyreal_dat::testing::dat_dir().display()
            )
        }));
        let cfg = Config {
            headless: true,
            frames: None,
            connect: false,
            sound: false,
            dat_dir: std::path::PathBuf::from("a directory that does not exist"),
            ..Config::default()
        };
        let mut app = App::<NullShell>::bring_up_with_store(
            cfg,
            Some(store),
            |_| Ok(Platform::headless(64, 64)),
            |_, _, _, _| Ok(Box::new(SimPresentation::new(64, 64))),
        )
        .expect("bring-up");
        let mut shell = NullShell;
        app.start_shell(&mut shell).expect("the shell starts");
        app.load_static_scene(SceneConfig {
            landblock: 0xA9B4,
            character: true,
            ..SceneConfig::default()
        })
        .expect("the world loads");
        let position = |app: &App<NullShell>| {
            app.world
                .as_ref()
                .and_then(|w| w.character.as_ref())
                .map(crate::character::Character::position)
                .expect("a body")
        };
        for _ in 0..10 {
            assert!(app.frame(&mut shell));
        }
        let start = position(&app);
        let forward = names::action_for_enum_name("MovementForward").expect("a shipped name");
        app.inject_action(Action::begin(forward));
        for _ in 0..60 {
            assert!(app.frame(&mut shell));
        }
        app.inject_action(Action::end(forward));
        assert!(app.frame(&mut shell));
        let end = position(&app);
        let moved = pyreal_primitives::num::math::hypotf(
            end.frame.origin.x - start.frame.origin.x,
            end.frame.origin.y - start.frame.origin.y,
        );
        assert!(moved > 2.0, "the body moved {moved} m");
    }

    /// A headless app at 60 frames a second under the Horizon camera with `movement`, its body
    /// standing in the world and the camera turned a quarter round to the right by the pointer
    /// and left there a second.
    fn camera_turned_off(movement: crate::orbit::MovementMode) -> (App<NullShell>, NullShell) {
        let store = Arc::new(pyreal_dat::testing::open_store().expect("retail dats"));
        let mut app = App::<NullShell>::bring_up_with_store(
            Config {
                headless: true,
                frames: None,
                connect: false,
                sound: false,
                dat_dir: std::path::PathBuf::from("a directory that does not exist"),
                ..Config::default()
            },
            Some(store),
            |_| {
                let mut p = Platform::headless(64, 64);
                p.clock = Box::new(crate::platform::clock::FixedStepClock::new(1.0 / 60.0));
                Ok(p)
            },
            |_, _, _, _| Ok(Box::new(SimPresentation::new(64, 64))),
        )
        .expect("bring-up");
        let mut shell = NullShell;
        app.start_shell(&mut shell).expect("the shell starts");
        app.load_static_scene(SceneConfig {
            landblock: 0xA9B4,
            character: true,
            ..SceneConfig::default()
        })
        .expect("the world loads");
        app.orbit = Some(crate::orbit::OrbitSettings::defaults(movement));
        for _ in 0..30 {
            assert!(app.frame(&mut shell));
        }
        let orbit = &mut app
            .world
            .as_mut()
            .and_then(|w| w.character.as_mut())
            .expect("a body")
            .camera
            .orbit;
        orbit.rotate(90_f32.to_radians() / orbit.settings.mouse_turn, 0.0);
        for _ in 0..60 {
            assert!(app.frame(&mut shell));
        }
        (app, shell)
    }

    /// The character stands a twelfth of the screen above its middle in every movement mode, clear
    /// of the bars along its foot, and the view from their eyes is not lifted. The camera itself
    /// is not turned.
    #[test]
    #[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
    fn every_movement_mode_shows_the_character_above_the_middle_of_the_screen() {
        use crate::orbit::{MovementMode, VIEW_LIFT};
        use pyreal_primitives::frame::V3 as _;
        for movement in MovementMode::ALL {
            let (mut app, mut shell) = camera_turned_off(movement);
            let world = app.world.as_ref().expect("a world");
            let c = world.character.as_ref().expect("a body");
            let (feet, d) = (c.render_frame_of(c.position()).origin, c.drawn_offset());
            let feet = pyreal_primitives::Vec3::new(feet.x + d.x, feet.y + d.y, feet.z + d.z);
            let view = world.camera.frame();
            let eye = c.camera_render_frame().expect("a view");
            assert_eq!(view.origin, eye.origin, "{movement:?}: the eye stays");
            let fov = app
                .present
                .scene(Some(world))
                .expect("a scene")
                .view_params(64, 64)
                .fov_y_rad;
            let at = c.camera.orbit.raised_pivot(feet).sub(view.origin);
            let (right, ahead, up) = crate::pick_geometry::viewer_axes(&view);
            let half = at.dot(ahead) * pyreal_primitives::num::math::tanf(fov * 0.5);
            let (x, y) = (at.dot(right) / half / 2.0, at.dot(up) / half / 2.0);
            assert!(
                x.abs() < 0.002 && (y - VIEW_LIFT).abs() < 0.002,
                "{movement:?}: {x} across and {y} up the screen from its middle"
            );
            let orbit = &mut app
                .world
                .as_mut()
                .and_then(|w| w.character.as_mut())
                .expect("a body")
                .camera
                .orbit;
            orbit.set_first_person(true);
            for _ in 0..90 {
                assert!(app.frame(&mut shell));
            }
            let world = app.world.as_ref().expect("a world");
            let c = world.character.as_ref().expect("a body");
            let own = crate::camera::FreeCamera::from_frame(&c.camera_render_frame().expect("one"));
            assert!(c.camera.from_the_eyes());
            assert!(
                (world.camera.pitch - own.pitch).abs() < 1e-5,
                "{movement:?}"
            );
        }
    }

    /// `n` frames, and after each how far, in degrees clockwise, the body is drawn facing from
    /// the way the camera as shown looks.
    fn body_off_the_camera(app: &mut App<NullShell>, shell: &mut NullShell, n: usize) -> Vec<f32> {
        (0..n)
            .map(|_| {
                assert!(app.frame(shell));
                let c = app
                    .world
                    .as_ref()
                    .and_then(|w| w.character.as_ref())
                    .expect("a body");
                let drawn =
                    pyreal_animation::frame::get_heading(&c.position().frame) + c.drawn_turn();
                (drawn - c.camera.orbit.facing_degrees() + 540.0).rem_euclid(360.0) - 180.0
            })
            .collect()
    }

    /// At the character's eyes a journey's or automation's own turn stands, and the view goes with
    /// it: the view used to turn the character straight back every frame, so automation that had
    /// to turn on the spot before it walked never set off.
    #[test]
    #[cfg_attr(
        not(feature = "retail-dats"),
        ignore = "reads the retail dats: --features retail-dats"
    )]
    fn at_the_eyes_the_clients_own_steering_turns_the_character_and_the_view_with_it() {
        use crate::orbit::MovementMode;
        for movement in MovementMode::ALL {
            let (mut app, mut shell) = camera_turned_off(movement);
            app.orbit.as_mut().expect("the camera").first_person = true;
            assert!(app.frame(&mut shell));
            let body = |app: &mut App<NullShell>| {
                app.world
                    .as_mut()
                    .and_then(|w| w.character.as_mut())
                    .map(|c| {
                        c.camera.orbit.set_first_person(true);
                        (
                            pyreal_animation::frame::get_heading(&c.position().frame),
                            c.camera.orbit.first_person,
                        )
                    })
                    .expect("a body")
            };
            let (start, _) = body(&mut app);
            for _ in 0..30 {
                assert!(app.frame(&mut shell));
            }
            assert!(body(&mut app).1, "at the eyes");
            let want = (start + 140.0).rem_euclid(360.0);
            // A turn a few degrees a frame from where the character faces, as a journey's is.
            for _ in 0..60 {
                let (now, _) = body(&mut app);
                let left = (want - now + 540.0).rem_euclid(360.0) - 180.0;
                app.steer_heading(now + left.clamp(-6.0, 6.0));
                assert!(app.frame(&mut shell));
            }
            // It stays so once the steering ends.
            for _ in 0..60 {
                assert!(app.frame(&mut shell));
            }
            let (now, _) = body(&mut app);
            let off = (want - now + 540.0).rem_euclid(360.0) - 180.0;
            assert!(
                off.abs() < 1.0,
                "{movement:?}: {off} degrees short of the turn"
            );
        }
    }

    /// The game's own turn on the spot, which a journey asks for before it walks, stands at the
    /// character's eyes too: the view, swinging round after them, used to be short of the way when
    /// the turn ended and turned them back to it, so the journey asked again and never set off.
    #[test]
    #[cfg_attr(
        not(feature = "retail-dats"),
        ignore = "reads the retail dats: --features retail-dats"
    )]
    fn at_the_eyes_a_turn_the_game_makes_is_not_turned_back_once_it_ends() {
        use crate::orbit::MovementMode;
        for movement in MovementMode::ALL {
            for by in [20.0_f32, 90.0, -140.0] {
                let (mut app, mut shell) = camera_turned_off(movement);
                app.orbit.as_mut().expect("the camera").first_person = true;
                assert!(app.frame(&mut shell));
                app.world
                    .as_mut()
                    .and_then(|w| w.character.as_mut())
                    .expect("a body")
                    .camera
                    .orbit
                    .set_first_person(true);
                for _ in 0..30 {
                    assert!(app.frame(&mut shell));
                }
                let body = |app: &mut App<NullShell>| {
                    let c = app.world.as_mut().and_then(|w| w.character.as_mut());
                    c.map(|c| pyreal_animation::frame::get_heading(&c.position().frame))
                        .expect("a body")
                };
                let want = (body(&mut app) + by).rem_euclid(360.0);
                app.world
                    .as_mut()
                    .and_then(|w| w.character.as_mut())
                    .expect("a body")
                    .turn_to_heading(want);
                for _ in 0..240 {
                    assert!(app.frame(&mut shell));
                }
                let off = (want - body(&mut app) + 540.0).rem_euclid(360.0) - 180.0;
                assert!(
                    off.abs() < 1.0,
                    "{movement:?}, by {by}: {off} degrees short of the turn"
                );
            }
        }
    }

    /// The turning key a journey holds for a wide turn turns the character at their eyes as well,
    /// the view with them: it is not the player's key, which carries the view round, and each
    /// frame's turn used to be undone.
    #[test]
    #[cfg_attr(
        not(feature = "retail-dats"),
        ignore = "reads the retail dats: --features retail-dats"
    )]
    fn at_the_eyes_the_turning_key_a_journey_holds_turns_the_character() {
        use crate::orbit::MovementMode;
        use pyreal_client_contract::actions::movement::{TURN_LEFT, TURN_RIGHT};
        for movement in MovementMode::ALL {
            for (key, way) in [(TURN_RIGHT, 1.0_f32), (TURN_LEFT, -1.0)] {
                let (mut app, mut shell) = camera_turned_off(movement);
                app.orbit.as_mut().expect("the camera").first_person = true;
                assert!(app.frame(&mut shell));
                app.world
                    .as_mut()
                    .and_then(|w| w.character.as_mut())
                    .expect("a body")
                    .camera
                    .orbit
                    .set_first_person(true);
                for _ in 0..30 {
                    assert!(app.frame(&mut shell));
                }
                let body = |app: &mut App<NullShell>| {
                    let c = app.world.as_mut().and_then(|w| w.character.as_mut());
                    c.map(|c| {
                        (
                            pyreal_animation::frame::get_heading(&c.position().frame),
                            c.camera.orbit.facing_degrees(),
                        )
                    })
                    .expect("a body")
                };
                let (start, _) = body(&mut app);
                app.actions.steer(Action::begin(key));
                for _ in 0..40 {
                    assert!(app.frame(&mut shell));
                }
                app.actions.steer(Action::end(key));
                for _ in 0..60 {
                    assert!(app.frame(&mut shell));
                }
                let (now, view) = body(&mut app);
                let turned = ((now - start + 540.0).rem_euclid(360.0) - 180.0) * way;
                assert!(turned > 30.0, "{movement:?}: turned {turned} degrees");
                let off = (view - now + 540.0).rem_euclid(360.0) - 180.0;
                assert!(
                    off.abs() < 1.0,
                    "{movement:?}: the view is {off} degrees off"
                );
            }
        }
    }

    /// A slide goes to its side while backing up with the facing kept, goes the other way when
    /// asked, and stops when let go: also begun or let go of within a cast, which changes how the
    /// movement keys are read.
    #[test]
    #[cfg_attr(
        not(feature = "retail-dats"),
        ignore = "reads the retail dats: --features retail-dats"
    )]
    fn a_slide_keeps_the_facing_and_stops_when_let_go_through_a_cast_too() {
        use crate::orbit::{MovementMode, StepBack};
        const LEFT: usize = 40;
        const RIGHT: usize = 90;
        const UP: usize = 160;
        for movement in [MovementMode::Camera, MovementMode::Character] {
            // No cast; one over before and one after the slide's end; one the slide begins before.
            for cast in [None, Some((10, 120)), Some((10, 200)), Some((60, 200))] {
                let (mut app, mut shell) = camera_turned_off(movement);
                let mut at = Vec::new();
                for frame in 0..320 {
                    if let Some((begins, ends)) = cast {
                        app.objects.world.magic.casting = (begins..ends).contains(&frame);
                    }
                    let step = match frame {
                        LEFT..RIGHT => Some(StepBack::Left),
                        RIGHT..UP => Some(StepBack::Right),
                        _ => None,
                    };
                    let asks = app.orbit_keys.step_back(step);
                    app.orbit_pending.extend(asks);
                    assert!(app.frame(&mut shell));
                    let c = app.world.as_ref().and_then(|w| w.character.as_ref());
                    let frame = &c.expect("a body").position().frame;
                    at.push((pyreal_animation::frame::get_heading(frame), frame.origin));
                }
                // How far right of the way it faces, and ahead, the body went between two frames.
                let went = |a: usize, b: usize| {
                    let (r, d) = (
                        at[a].0.to_radians(),
                        (at[b].1.x - at[a].1.x, at[b].1.y - at[a].1.y),
                    );
                    let (sin, cos) = (
                        pyreal_primitives::num::math::sinf(r),
                        pyreal_primitives::num::math::cosf(r),
                    );
                    (d.0 * cos - d.1 * sin, d.0 * sin + d.1 * cos)
                };
                let what = format!("{movement:?}, cast {cast:?}");
                let (left, right) = (went(LEFT, RIGHT), went(RIGHT + 10, UP));
                assert!(left.0 < -0.3 && left.1 < 0.0, "{what}: left {left:?}");
                assert!(right.0 > 0.3 && right.1 < 0.0, "{what}: right {right:?}");
                let after = went(250, 319);
                assert!(
                    after.0.abs() < 0.05 && after.1.abs() < 0.05,
                    "{what}: went on {after:?}, {:?}",
                    app.char_input
                );
                let turned = (at[319].0 - at[0].0 + 540.0).rem_euclid(360.0) - 180.0;
                assert!(turned.abs() < 0.5, "{what}: turned {turned}");
            }
        }
    }

    /// Whether, frame by frame at 60 a second, the camera came round within a degree of directly
    /// behind the body within a quarter of a second and stayed there, never passing it.
    fn came_round(off: &[f32]) -> bool {
        let n = off
            .iter()
            .rposition(|o| o.abs() >= 1.0)
            .map_or(0, |i| i + 1);
        n < 15 && off.iter().all(|o| *o < 0.05)
    }

    /// Whether it stayed the quarter round the pointer put it.
    fn stayed(off: &[f32]) -> bool {
        off.iter().all(|o| (o + 90.0).abs() < 1.0)
    }

    #[test]
    #[cfg_attr(
        not(feature = "retail-dats"),
        ignore = "reads the retail dats: --features retail-dats"
    )]
    fn under_character_based_movement_moving_ahead_swings_the_camera_behind_unless_it_is_held() {
        use crate::orbit::MovementMode;
        let key = |name: &str| names::action_for_enum_name(name).expect("a shipped name");
        // Standing, it stays where the pointer put it; moving ahead, straight, with a step to the
        // side or on the run lock, it comes round behind; backing up or stepping sideways alone,
        // it stays.
        for (keys, behind) in [
            (&[][..], false),
            (&["MovementForward"][..], true),
            (&["MovementForward", "MovementStrafeLeft"][..], true),
            (&["MovementRunLock"][..], true),
            (&["MovementBackup"][..], false),
            (&["MovementStrafeRight"][..], false),
        ] {
            let (mut app, mut shell) = camera_turned_off(MovementMode::Character);
            for k in keys {
                app.inject_action(Action::begin(key(k)));
            }
            let off = body_off_the_camera(&mut app, &mut shell, 60);
            assert!(
                if behind {
                    came_round(&off)
                } else {
                    stayed(&off)
                },
                "{keys:?}: behind {behind}: {off:?}"
            );
        }
        // A pad's movement stick pushed ahead stands in for Forward.
        let (mut app, mut shell) = camera_turned_off(MovementMode::Character);
        let settings = app.orbit.expect("the Horizon camera");
        let asks = app.orbit_keys.stick(Some((0.0, 1.0)), settings);
        app.orbit_pending.extend(asks);
        let off = body_off_the_camera(&mut app, &mut shell, 60);
        assert!(came_round(&off), "the movement stick: {off:?}");
        // Held by the left mouse button, or by the look stick pushed (only to tilt it), it stays
        // while the player runs; let go, it comes round.
        for stick in [false, true] {
            let (mut app, mut shell) = camera_turned_off(MovementMode::Character);
            if stick {
                app.orbit_look = (0.0, 0.5);
            } else {
                app.orbit_keys.buttons.0 = true;
            }
            app.inject_action(Action::begin(key("MovementForward")));
            let held = body_off_the_camera(&mut app, &mut shell, 60);
            assert!(stayed(&held), "held by the stick {stick}: {held:?}");
            app.orbit_look = (0.0, 0.0);
            app.orbit_keys.buttons.0 = false;
            let free = body_off_the_camera(&mut app, &mut shell, 60);
            assert!(came_round(&free), "let go, by the stick {stick}: {free:?}");
        }
        // Under camera-based movement the camera stays where the pointer put it, and the body
        // turns to run the way it looks.
        let (mut app, mut shell) = camera_turned_off(MovementMode::Camera);
        let yaw = |app: &App<NullShell>| {
            app.world
                .as_ref()
                .and_then(|w| w.character.as_ref())
                .expect("a body")
                .camera
                .orbit
                .yaw
        };
        let before = yaw(&app);
        app.inject_action(Action::begin(key("MovementForward")));
        let off = body_off_the_camera(&mut app, &mut shell, 60);
        assert!(
            (yaw(&app) - before).abs() < 1e-5,
            "camera-based: the camera kept its way: {before} to {}",
            yaw(&app)
        );
        assert!(
            off.last().is_some_and(|o| o.abs() < 1.0),
            "camera-based: the body faced the camera's way: {off:?}"
        );
    }

    #[test]
    #[cfg_attr(
        not(feature = "retail-dats"),
        ignore = "reads the retail dats: --features retail-dats"
    )]
    fn an_interface_zooms_the_orbit_camera_and_reads_the_players_movement_controls() {
        use crate::orbit::{MovementMode, ZOOM_STEP};
        let key = |name: &str| names::action_for_enum_name(name).expect("a shipped name");
        let (mut app, mut shell) = camera_turned_off(MovementMode::Camera);
        let distance = |app: &App<NullShell>| {
            app.world
                .as_ref()
                .and_then(|w| w.character.as_ref())
                .expect("a body")
                .camera
                .orbit
                .distance
        };
        let before = distance(&app);
        app.ui_context().orbit_zoom(1.0);
        let closer = distance(&app);
        assert!(
            (before - closer - ZOOM_STEP).abs() < 1e-4,
            "a notch closer: {before} to {closer}"
        );
        app.ui_context().orbit_zoom(-0.5);
        assert!(distance(&app) > closer, "a negative count takes it further");
        // Standing still, then running ahead, then on the run lock.
        let controls = |app: &mut App<NullShell>| app.ui_context().movement_controls();
        assert!(!controls(&mut app).forward);
        app.inject_action(Action::begin(key("MovementForward")));
        assert!(app.frame(&mut shell));
        let ahead = controls(&mut app);
        assert!(ahead.forward && !ahead.auto_run, "{ahead:?}");
        app.inject_action(Action::begin(key("MovementRunLock")));
        assert!(app.frame(&mut shell));
        assert!(controls(&mut app).auto_run);
        // Without the orbit camera nothing zooms it.
        app.orbit = None;
        let at = distance(&app);
        app.ui_context().orbit_zoom(3.0);
        assert!((distance(&app) - at).abs() < 1e-6);
    }
}
