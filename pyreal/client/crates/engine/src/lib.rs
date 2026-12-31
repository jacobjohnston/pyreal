//! The new renderer's engine: dat assets converted into GPU-resident pools and a bindless material
//! table, culled and drawn by the GPU through a frame graph of deferred passes.
//!
//! **Depends on** `pyreal-primitives`, `pyreal-dat` and `pyreal-assets` (the records),
//! `pyreal-terrain` and `pyreal-world-data` (the landscape's meshes, scenery, landblock ids and rooms),
//! `pyreal-landscape` (how far land joins its neighbours), `pyreal-world-render` (the sky's
//! time-of-day light), `pyreal-animation` (a part's detail level,
//! and the motion driver that poses a body), `pyreal-codecs` (the texture codecs) and
//! `pyreal-art-pack` (the art pack, opened by the client's own reader). **Used by** the client's
//! drawn world (`pyreal-scene`, whose bridge hands it the runtime's world) and the engine viewer
//! (`pyreal-engine-view`).
//!
//! **Must never** reach the client runtime (`cargo xtask seams`, `seam: client crates`): it takes
//! the world as records (dat ids, transforms, object numbers, the client's own motion drivers),
//! not as the runtime's types.
//!
//! | Module | What it owns |
//! |---|---|
//! | [`asset`] | dat records to meshes, pictures and material descriptions, with no device |
//! | [`pool`], [`scene`] | the shared vertex, index and instance pools; the bucket layout |
//! | [`materials`] | the bindless texture array, the material records and ground pictures' companions |
//! | [`pack`] | the art pack: its materials' maps, its models in place of retail objects, its ground |
//! | [`terrain`], [`world`] | the ground's cells and layers; loading an area of landblocks |
//! | [`drawn`] | Landscape Smoothing: the drawn ground's offset, the scenery moved by it |
//! | [`cells`] | rooms' volumes and portals, the portal walk, the ground's cut-outs |
//! | [`far`] | the far terrain: CDLOD rings past the exact cells |
//! | [`graph`] | the frame graph: declared passes, run in order, timed per pass |
//! | [`renderer`] | the ground's depth pyramid, the cull pass, G-buffer, deferred lighting, translucency and tone map |
//! | [`post`] | auto-exposure, bloom and the light's calibration (physical or the client's) |
//! | [`body`] | animated bodies: parts posed by the client's animation code, as dynamic instances |
//! | [`camera`], [`sky`] | the view and the light of a time of day |
//! | [`rt`] | the world's ray-tracing structures, for the lamps' shadows and the bounce light's probes |
//! | [`gpu_reset`] | a device the driver reset, remembered so the next start leaves ray queries off |
//! | [`lamps`] | the lamps from the dats' light data and the pack's, chosen per frame for the clusters |
//! | [`shadows`] | the sun's cascades: their splits and stable fit |
//! | [`atmosphere`], [`heavens`] | the sky's tables and the air; the moons and clouds from the sky objects |
//! | [`land`], [`water`] | the land field the GPU reads beside the ground; the water's surface, looks and ripples |
//! | [`wind`] | the breeze that bends growth and drives the water |
//! | [`webs`] | cobweb cards traced into fine silk, stirred by the bodies moving near |
//! | [`leaf_cards`] | the pack's leaf cards, each drawn as one triangle in place of two |
//! | [`light_vapour`] | dust and whirls without the march: summed whole, dust's grains laid over |
//! | [`cover`] | the pack's ground cover, placed on the GPU round the eye and drawn by a few draws |
//! | [`particles`] | scripted objects' emitters, stepped by the client's own code, drawn as instanced cards |
//! | [`falls`] | waterfalls: their emitters' water drawn as sheets down to the pool, with foam and mist |
//! | [`fountains`] | fountains and basins: their water still and mirroring, their jets drawn as streams |
//! | [`bolts`] | lightning in a creature's cloud: grown channels, their lines of light and lamps |
//! | [`glow`] | creatures' light: their balls of light and lens stars drawn as light, and the lamp each carries |
//! | [`temporal`], [`metalfx`], [`dlss`], [`fsr`], [`vendor_scale`] | the render scale (fixed or dynamic), the jitter, the temporal resolve and upscalers, the UI composite |
//! | [`overlay`] | a client's interface drawn as textured triangles into the UI's picture |
//! | [`portal`] | portal space: the tunnel flown through, drawn and shown on a thread of its own |
//! | [`portal_light`] | portal space's tunnel as a mesh of rings, drawn without a march |
//! | [`preview`] | small scenes of pool meshes with their own camera and light, for the UI |
//! | [`waypoint_beacon`] | the waypoint's beacon: a pillar or spiral of light at the place a player set, drawn by the tone map |
//! | [`above`] | the world from straight above with nothing that moves, for the radar |

pub mod above;
pub mod acid_cards;
pub mod air;
pub mod air_light;
pub mod ambience;
pub mod appear;
pub mod asset;
pub mod atmosphere;
pub mod beacons;
pub mod beams;
pub mod blobs_light;
pub mod body;
pub mod body_fire;
pub mod bolts;
pub mod bulk;
pub mod camera;
pub mod cells;
pub mod cloud_dome;
pub mod clouds;
pub mod cover;
pub mod crowding;
pub mod diagnose;
pub mod dlss;
pub mod drawn;
pub mod drift;
pub mod effects;
pub mod evict;
pub mod eye_glow;
pub mod face_detail;
pub mod faces;
pub mod falls;
pub mod far;
pub mod fire_cards;
pub mod flames;
pub mod fogs;
pub mod fountains;
pub mod frame_work;
pub mod frost;
pub mod fsr;
pub mod gates;
pub mod glow;
pub mod gpu;
pub mod gpu_reset;
pub mod graph;
pub mod ground_bake;
pub mod ground_blend;
pub mod ground_tint;
pub mod heavens;
pub mod jobs;
pub mod lamps;
pub mod land;
pub mod landmarks;
pub mod later_models;
pub mod later_rooms;
pub mod lava;
pub mod leaf_cards;
pub mod light_vapour;
pub mod lobes;
pub mod materials;
pub mod memory;
pub mod metalfx;
pub mod model_ground;
mod models_ahead;
pub mod object_shaders;
pub mod ooze;
pub mod overlay;
pub mod pack;
pub mod particles;
pub mod pillar_glow;
pub mod pipeline_cache;
pub mod pool;
pub mod portal;
pub mod portal_light;
pub mod post;
pub mod preview;
pub mod puff_cards;
pub mod puffs;
pub mod renderer;
pub mod rime;
pub mod roles;
pub mod rolling_death;
pub mod rt;
pub mod scene;
pub mod shadows;
pub mod shore;
pub mod skin;
pub mod sky;
pub mod sky_bolts;
pub mod smoke_cards;
pub mod snow;
pub mod snowed;
pub mod sparks;
pub mod spell_acid;
pub mod spell_armor;
pub mod spell_blade;
pub mod spell_fire;
pub mod spell_force;
pub mod spell_frost;
pub mod spell_haze;
pub mod spell_lightning;
pub mod spell_marks;
pub mod spell_ring;
pub mod spell_sigil;
pub mod stream;
pub mod surge;
pub mod syrup;
pub mod tablet;
pub mod temporal;
pub mod terrain;
pub mod turning;
pub mod vapour;
pub mod vendor_scale;
pub mod waking;
pub mod water;
pub mod waypoint_beacon;
pub mod wear_patterns;
pub mod weather;
pub mod webs;
pub mod wind;
pub mod world;

pub use camera::Camera;
pub use gpu::Gpu;
pub use renderer::Renderer;
pub use scene::{PoolSizes, Scene};
pub use sky::SkyLight;

use glam::Vec4;

/// Anything the engine can refuse.
#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[error("graphics device: {0}")]
    Device(String),
    #[error("the {0} is full ({1} more wanted)")]
    PoolFull(&'static str, u64),
    #[error("frame graph: {0}")]
    Graph(graph::GraphError),
}

/// The engine: the device, the retained scene, the material table and the passes.
#[derive(Debug)]
pub struct Engine {
    pub gpu: Gpu,
    pub scene: Scene,
    pub materials: materials::MaterialTable,
    pub renderer: Renderer,
    /// The rooms and their portals.
    pub cells: cells::CellGraph,
    /// What the portal walk saw last frame.
    pub visibility: cells::Visibility,
    /// The far terrain, when loaded.
    pub far: Option<far::FarTerrain>,
    /// The far terrain the picture from above draws past the exact cells ([`above`]), when it
    /// reaches past them: its own, so the Landscape Draw Distance never cuts it short.
    pub above_land: Option<far::FarTerrain>,
    /// The region's sky objects, when loaded.
    pub heavens: Option<heavens::Heavens>,
    /// The sky turning from one day's weather to another's.
    pub turning: turning::Turning,
    /// The art pack's ambiences, and the one the eye stands in.
    pub ambience: ambience::Ambience,
    /// The room volumes the ground is cut by.
    pub(crate) cuts: Vec<world::Cut>,
    /// Every placed object's lamps.
    pub lamps: Vec<lamps::Lamp>,
    /// Where the client's viewer light stands (two metres over the player), render space; the
    /// camera's position with none. The retail calibration lights rooms with it.
    pub viewer: Option<glam::Vec3>,
    /// Where the bodies near the eye stand this frame (their feet, render space): they stir the
    /// water and push the grass aside.
    pub bodies: Vec<glam::Vec3>,
    /// Where the shadows stand this frame (their feet, render space): each pools darkness.
    pub umbrae: Vec<glam::Vec3>,
    /// The placed models' waters the pack names as water ground: the ripples take them for water.
    pub model_water: Vec<water::ModelWater>,
    /// The placed models' faces the pack names as land grounds, and the grid of them round the
    /// eye the cover grows on (where it was laid and how many faces it took; none to lay again).
    pub model_ground: Vec<model_ground::GroundTri>,
    model_ground_grid: (Option<(glam::Vec2, usize)>, Vec<f32>, u64),
    /// What the solid objects standing on the land clear of cover this frame: each one's foot
    /// (x, y, render space) and radius ([`cover::clearing_radius`]).
    pub clearings: Vec<glam::Vec3>,
    /// The loaded area's land field, when an area is loaded.
    pub land: Option<land::LandField>,
    /// The acid's and lava's bodies' lips ([`ooze::update`]).
    pub bodies_of_sheets: ooze::Bodies,
    /// Where the snowy land's share was last worked out, what it was, and whether the land held
    /// any snow.
    snow_share_at: Option<(glam::Vec3, u32, f32, bool)>,
    /// The scripted objects and their particles.
    pub particles: particles::Particles,
    /// The flames drawn where objects burn.
    pub flames: flames::Flames,
    /// The waterfalls' paths down, walked once ([`falls::Paths`]).
    fall_paths: falls::Paths,
    /// The falls of retail's emitters the last frame laid, heard as the land's are.
    pub loud_falls: Vec<falls::Loud>,
    /// The falls modelled ahead of time (the art pack's), drawn where the land is theirs.
    pub fall_models: Vec<falls::FallModel>,
    /// The world from straight above, for the radar ([`above`]), once asked for.
    above: Option<above::Above>,
    /// Counts the land fields put on the GPU, so the radar's renderer takes each new one.
    pub land_serial: u64,
}

impl Engine {
    /// Sets how vapour, fire, liquid and clouds are drawn, everywhere it is kept
    /// ([`effects::Method`]).
    pub fn set_effects(&mut self, method: effects::Method) {
        self.renderer.effects = method;
        self.renderer.atmosphere.method = method;
        self.particles.method = method;
        self.flames.method = method;
    }

    /// An engine on `gpu` with pools of `sizes`, drawing to `output_format`.
    ///
    /// # Errors
    /// A pool too large for the device, or a frame graph that does not validate.
    pub fn new(
        gpu: Gpu,
        sizes: PoolSizes,
        output_format: wgpu::TextureFormat,
    ) -> Result<Self, EngineError> {
        let scene = Scene::new(&gpu, sizes)?;
        let materials = materials::MaterialTable::new(&gpu);
        let renderer = Renderer::new(&gpu, &scene, &materials, output_format)?;
        Ok(Self {
            gpu,
            scene,
            materials,
            renderer,
            cells: cells::CellGraph::default(),
            visibility: cells::Visibility::everything(1),
            far: None,
            above_land: None,
            heavens: None,
            turning: turning::Turning::default(),
            ambience: ambience::Ambience::default(),
            cuts: Vec::new(),
            lamps: Vec::new(),
            viewer: None,
            bodies: Vec::new(),
            model_water: Vec::new(),
            model_ground: Vec::new(),
            model_ground_grid: (None, Vec::new(), 0),
            umbrae: Vec::new(),
            clearings: Vec::new(),
            land: None,
            bodies_of_sheets: ooze::Bodies::default(),
            snow_share_at: None,
            particles: particles::Particles::default(),
            flames: flames::Flames::default(),
            fall_paths: falls::Paths::default(),
            loud_falls: Vec::new(),
            fall_models: Vec::new(),
            above: None,
            land_serial: 0,
        })
    }

    /// Sets the art pack's ambiences, their shapes read from `store`, and stops drawing the
    /// emitters they stand in for.
    pub fn set_ambiences(
        &mut self,
        zones: Vec<pyreal_assets::art_pack::ManifestAmbience>,
        store: &pyreal_dat::RetailDatStore,
    ) {
        self.particles.replaced = zones
            .iter()
            .flat_map(|z| z.replaces.iter().copied())
            .collect();
        let places: Vec<Vec<glam::Vec2>> =
            zones.iter().map(|z| ambience::places(z, store)).collect();
        let outlines = zones
            .iter()
            .zip(&places)
            .map(|(z, p)| {
                if z.outline > 0.0 {
                    ambience::outline(p, z.outline)
                } else {
                    Vec::new()
                }
            })
            .collect();
        let eyes = zones.iter().map(|z| ambience::eye(z, store)).collect();
        self.ambience = ambience::Ambience {
            zones,
            places,
            outlines,
            eyes,
            now: None,
        };
    }

    /// Takes the placed world out (instances, ground, rooms, far terrain, lamps, land, models'
    /// water and ground, particles' hosts), keeping the meshes, pictures and materials loaded and
    /// the sky: an area is loaded again from nothing, round another centre, and finds its meshes
    /// there.
    pub fn clear_world(&mut self, loader: &mut world::AssetLoader) {
        self.scene.clear_world();
        loader.clear_world();
        self.cuts.clear();
        self.cells = cells::CellGraph::default();
        self.visibility = cells::Visibility::everything(1);
        self.far = None;
        self.above_land = None;
        self.lamps.clear();
        self.flames.placed.clear();
        self.flames.hearths.clear();
        self.bodies.clear();
        self.umbrae.clear();
        self.clearings.clear();
        self.model_water.clear();
        self.model_ground.clear();
        self.model_ground_grid.0 = None;
        self.land = None;
        for mesh in self.bodies_of_sheets.clear() {
            self.scene.free_mesh(mesh);
        }
        self.renderer.trails.clear();
        self.particles.hosts.clear();
        self.particles.external.clear();
        self.snow_share_at = None;
        self.renderer.shelter_kept = None;
        self.renderer.water.sim = water::Sim::default();
        self.renderer.water.area = None;
        self.renderer.temporal.reset();
    }

    /// Moves everything placed by `delta` (render space's origin moved by `-delta`): instances,
    /// rooms and their cut volumes, lamps, particles, the far terrain and the land field. The
    /// histories that remember where things were (the temporal one, the probes, the water's
    /// ripples, the rays' top level) start again.
    pub fn translate(&mut self, delta: glam::Vec3) {
        self.scene.translate(delta);
        self.cells.translate(delta);
        world::translate_cuts(self, delta);
        for l in &mut self.lamps {
            // Its flicker's seed, taken from where it stood, stays its flame's.
            if l.seed == 0 {
                l.seed = flames::seed_of(l.position);
            }
            l.position += delta;
        }
        for f in &mut self.flames.placed {
            f.base += delta;
        }
        for p in self.flames.hearths.iter_mut().flat_map(|h| &mut h.points) {
            p.at += delta;
        }
        self.snow_share_at = None;
        self.renderer.shelter_kept = None;
        let by = pyreal_primitives::Vec3::new(delta.x, delta.y, delta.z);
        for h in &mut self.particles.hosts {
            h.frame.origin = pyreal_primitives::Vec3::new(
                h.frame.origin.x + delta.x,
                h.frame.origin.y + delta.y,
                h.frame.origin.z + delta.z,
            );
            h.driver.particles.translate(by);
        }
        for b in self.bodies.iter_mut().chain(&mut self.umbrae) {
            *b += delta;
        }
        for w in &mut self.model_water {
            w.min += delta.truncate();
            w.max += delta.truncate();
            w.level += delta.z;
        }
        for t in &mut self.model_ground {
            for p in &mut t.at {
                *p += delta;
            }
        }
        self.model_ground_grid.0 = None;
        for e in &mut self.particles.embers {
            e.at += delta;
        }
        self.renderer.trails.translate(delta);
        for c in &mut self.clearings {
            *c += delta.truncate().extend(0.0);
        }
        for f in self.far.iter_mut().chain(&mut self.above_land) {
            f.translate(&self.gpu, delta);
        }
        if let Some(l) = self.land.as_mut() {
            l.translate(delta.truncate());
            self.renderer.set_land(&self.gpu, l);
            self.land_serial += 1;
        }
        self.renderer.temporal.reset();
        self.renderer.probe_frames = 0;
        self.renderer.ao_frames = 0;
        self.renderer.water.sim = water::Sim::default();
        self.renderer.water.area = None;
        self.renderer.rays.invalidate();
    }

    /// The water's drawn surface at render-space `p` for an eye at `eye` (its level and its
    /// waves' height there), when the water is drawn as water and the land field holds it there.
    #[must_use]
    pub fn water_surface_at(&self, p: glam::Vec2, eye: glam::Vec3) -> Option<f32> {
        self.water_surface(p, eye, &std::cell::OnceCell::new())
    }

    /// [`Self::water_surface_at`], the frame's waves worked out into `waves` once for many places.
    fn water_surface(
        &self,
        p: glam::Vec2,
        eye: glam::Vec3,
        waves: &std::cell::OnceCell<[[f32; 4]; water::WAVE_COUNT]>,
    ) -> Option<f32> {
        let r = &self.renderer;
        if r.calibration != renderer::Calibration::Physical || !r.water_on {
            return None;
        }
        let land = self.land.as_ref()?;
        let waves = waves.get_or_init(|| water::wave_constants(r.clock, r.world_origin));
        let table = water::WaterTable::default();
        #[allow(clippy::cast_precision_loss)]
        let band = water::FINEST * (1u32 << r.water.finest.min(water::LEVELS - 1)) as f32;
        let at = water::HeightInputs {
            waves,
            shore: water::shore_phases(r.clock),
            table: &table,
            shore_table: &r.water.shore_table,
            gust: r.water.gust,
            eye,
            reach: water::height_reach(r.water.finest),
            band,
            global: r.world_origin,
        };
        water::height_at(land, &at, p)
    }

    /// How far the waves lift the water over its level where each body stands, for an eye at
    /// `eye` (its troughs held there): nought away from the water and past the ripples' reach.
    fn water_lifts(&self, eye: glam::Vec3) -> Vec<f32> {
        let waves = std::cell::OnceCell::new();
        self.bodies
            .iter()
            .map(|b| {
                let p = b.truncate();
                if (p - eye.truncate()).length() > 40.0 {
                    return 0.0;
                }
                let level = self.land.as_ref().and_then(|l| l.water_at(p)).map(|w| w.0);
                match (self.water_surface(p, eye, &waves), level) {
                    (Some(s), Some(l)) => (s - l).max(0.0),
                    _ => 0.0,
                }
            })
            .collect()
    }

    /// Uploads whatever changed since the last frame.
    ///
    /// # Errors
    /// The scene's layout does not fit its pools.
    pub fn upload(&mut self) -> Result<(), EngineError> {
        // The baked ground's pictures, given their slots once.
        #[cfg(target_os = "android")]
        if self.renderer.ground_bake.is_none() && self.renderer.ground_bake_pipeline.is_some() {
            self.renderer.ground_bake =
                crate::ground_bake::GroundBake::new(&self.gpu, &mut self.materials);
            if self.renderer.ground_bake.is_none() {
                self.renderer.ground_bake_pipeline = None;
            }
        }
        self.materials.upload(&self.gpu);
        self.scene.upload(&self.gpu)
    }

    /// Draws one frame to `output`.
    ///
    /// # Errors
    /// As [`Self::upload`].
    pub fn render(
        &mut self,
        camera: &Camera,
        light: &SkyLight,
        output: &wgpu::TextureView,
        size: (u32, u32),
    ) -> Result<(), EngineError> {
        self.render_with(camera, light, output, size, None)
    }

    /// Whether the room in cell slot `slot` is lit by the sky: a cellar is not, but in the Retail
    /// Look, which goes by the dat's word alone.
    #[must_use]
    pub fn room_open_to_sky(&self, slot: u32) -> bool {
        let retail = self.renderer.calibration == renderer::Calibration::Retail;
        self.cells
            .cell(slot)
            .is_some_and(|c| c.open_to_sky() || retail && c.seen_outside)
    }

    /// [`Self::render`] with the interface's picture `overlay` (already finished as
    /// [`Renderer::ui`]), whose triangles standing in the world are drawn against its depth.
    ///
    /// # Errors
    /// As [`Self::upload`].
    pub fn render_with(
        &mut self,
        camera: &Camera,
        light: &SkyLight,
        output: &wgpu::TextureView,
        size: (u32, u32),
        overlay: Option<&overlay::Overlay>,
    ) -> Result<(), EngineError> {
        // The sky turns to a new day's weather in its own time, but as retail's in its look.
        let turns = self.renderer.calibration == renderer::Calibration::Physical;
        // The flat deck has no sheet to hide it.
        let closing = self.renderer.atmosphere.clouds() > 0 && self.renderer.weather.closing();
        let (turned, jumped) = self
            .turning
            .step(light, self.renderer.clock, turns, closing);
        self.renderer.deck_overcast = self.turning.overcast();
        if jumped {
            self.renderer.weather.settle();
        }
        let light = &turned;
        let t = std::time::Instant::now();
        self.particles.lava =
            self.renderer.calibration == renderer::Calibration::Physical && self.renderer.magma_on;
        ooze::update(self);
        self.upload()?;
        let ms = frame_work::ms_since(t);
        frame_work::note(|w| w.upload_ms += ms);
        #[allow(clippy::cast_precision_loss)]
        let aspect = size.0 as f32 / size.1.max(1) as f32;
        self.visibility = self.cells.visibility(
            &camera.view_projection(aspect),
            camera.position,
            camera.cell,
            camera.far,
            crate::renderer::room_scale(camera, self.renderer.lod_bias),
        );
        self.scene
            .write_cell_rects(&self.gpu.queue, &self.visibility.rects);
        if let Some(f) = self.far.as_mut() {
            if self.visibility.outside() {
                f.update(&self.gpu, camera.position, &camera.frustum(aspect));
            } else {
                // Unseen outdoors: a plane with nothing in front of it picks no node.
                f.update(
                    &self.gpu,
                    camera.position,
                    &[Vec4::new(0.0, 0.0, 0.0, -1.0)],
                );
            }
        }
        // A room cuts the ground, to its building's reach, only while a portal shows it or the eye
        // stands in it: the ground over a hall no portal shows stays whole, as retail draws the
        // land over one that rises out of a hillside.
        {
            let rects = std::mem::take(&mut self.visibility.rects);
            let graph = std::mem::take(&mut self.cells);
            world::write_cut_reaches(self, |slot| {
                let Some(cell) = graph.cell(slot) else {
                    return 0.0;
                };
                let shown = rects
                    .get(slot as usize)
                    .is_some_and(|r| !cells::is_empty(r));
                let in_it = cell
                    .volume
                    .as_ref()
                    .is_some_and(|v| v.contains(camera.position, 0.5));
                if shown || in_it {
                    cell.reach.min(f32::MAX)
                } else {
                    0.0
                }
            });
            self.cells = graph;
            self.visibility.rects = rects;
        }
        let open_to_sky = self
            .visibility
            .eye_cell
            .is_none_or(|s| self.room_open_to_sky(s));
        // The ambience the eye stands in, outdoors or seeing out: its light and its fog.
        let now = self.land.as_ref().filter(|_| open_to_sky).and_then(|l| {
            #[allow(clippy::cast_precision_loss)] // world vertex coordinates
            let first = glam::Vec2::new(l.first.0 as f32, l.first.1 as f32) * 24.0;
            let at = first + camera.position.truncate() - l.origin;
            self.ambience.weigh(at)
        });
        if now.is_none() {
            self.ambience.now = None;
        }
        // How the rooms round the eye are lit, sealed ones too: by the land under it, or its room's
        // landblock where there is no land.
        let rooms = {
            #[allow(clippy::cast_precision_loss)] // world vertex coordinates
            let at = self.land.as_ref().map(|l| {
                glam::Vec2::new(l.first.0 as f32, l.first.1 as f32) * 24.0
                    + camera.position.truncate()
                    - l.origin
            });
            let block = self
                .visibility
                .eye_cell
                .and_then(|s| self.cells.cell(s))
                .and_then(|c| u16::try_from(c.id >> 16).ok());
            self.ambience.rooms(at, block)
        };
        self.renderer.rooms = rooms;
        let shaded = now.map(|n| ambience::apply(light, &n));
        let light = shaded.as_ref().unwrap_or(light);
        self.renderer.ambience = now;
        self.renderer.mist_floor = self
            .land
            .as_ref()
            .and_then(|l| l.height_at(camera.position.truncate()))
            .unwrap_or(camera.position.z - 2.0);
        // Whether cell slot `cell` is seen this frame (nought: the outdoors).
        let rects = &self.visibility.rects;
        let outside = self.visibility.outside();
        let seen = |cell: u32| {
            if cell == 0 {
                outside
            } else {
                rects
                    .get(cell as usize)
                    .is_some_and(|r| !crate::cells::is_empty(r))
            }
        };
        // The bodies of fire gathered since the last frame: their flames and their lamps.
        let mut fires = std::mem::take(&mut self.particles.fires);
        let fire_on = self.flames.on && self.renderer.lamps;
        self.particles.fire_bodies = fire_on;
        self.particles.lamps_lit = self.renderer.lamps;
        fires.extend(self.flames.hearths.iter().cloned());
        let (fire_flames, fire_lamps) = if fire_on {
            crate::body_fire::frame_by(
                &fires,
                &camera.frustum(aspect),
                camera.position,
                seen,
                crate::flames::MAX_FRAME_FLAMES / 2,
                Some(crate::fire_cards::march(self.flames.method)),
            )
        } else {
            (Vec::new(), Vec::new())
        };
        // A glow lights the physical calibration only. The creatures' lamps move with their light.
        let glow = |l: &lamps::Lamp| l.kind == lamps::LampKind::Glow;
        let carried = std::mem::take(&mut self.particles.glow_lamps);
        let physical = self.renderer.calibration == renderer::Calibration::Physical;
        let mut kept: std::borrow::Cow<'_, [lamps::Lamp]> = if physical && !carried.is_empty() {
            self.lamps.iter().chain(&carried).copied().collect()
        } else if physical || !self.lamps.iter().any(glow) {
            std::borrow::Cow::Borrowed(&self.lamps)
        } else {
            self.lamps.iter().filter(|l| !glow(l)).copied().collect()
        };
        if !fire_lamps.is_empty() {
            kept.to_mut().extend(fire_lamps);
        }
        // The volcano ground's flares light the ground round them while the lava is drawn live.
        if physical && self.renderer.magma_on {
            if let Some(land) = &self.land {
                let flares = lava::flare_lamps(
                    land,
                    self.renderer.weather.glowing_types,
                    camera.position,
                    self.renderer.clock,
                );
                if !flares.is_empty() {
                    kept.to_mut().extend(flares);
                }
            }
        }
        // The client lights from the dats' own places, not the flames a light is drawn at; the
        // physical look does so in rooms, where the flame is on the wall, unless that place is
        // past the room's walls (a torch's stand-in place behind it): there its flame lights.
        if kept
            .iter()
            .any(|l| l.client.is_some() && (!physical || l.cell != 0))
        {
            let cells = &self.cells;
            for l in kept.to_mut() {
                if physical && l.cell == 0 {
                    continue;
                }
                if let Some(at) = l.client.take() {
                    let room = if physical {
                        cells.room_near(l.cell, at)
                    } else {
                        Some(cells.cell_near(l.cell, at))
                    };
                    let Some(room) = room else { continue };
                    // Its flicker's seed stays its flame's.
                    if l.seed == 0 {
                        l.seed = flames::seed_of(l.position);
                    }
                    l.position = at;
                    l.cell = room;
                }
            }
        }
        // The client's viewer light, in the room it stands in.
        if !physical && self.renderer.lamps {
            let at = self.viewer.unwrap_or(camera.position);
            if let Some(cell) = self.cells.cell_at(at).or(self.visibility.eye_cell) {
                kept.to_mut().push(lamps::viewer_lamp(at, cell));
            }
        }
        // Where an ambience lights the rooms by their lamps, a room with none keeps its dim floor
        // under the physical light, not the lamps' stand-in.
        let lamps_lit = self.renderer.lamps && (!kept.is_empty() || physical && rooms.is_some());
        let indoor_physical = crate::renderer::indoor_physical(light, open_to_sky, lamps_lit);
        // The rooms seen this frame, by their boxes: a lamp in a room not seen whose reach touches
        // one is a candidate (a torch on the far side of a doorway); walls are held below.
        let seen_rooms: Vec<(glam::Vec3, glam::Vec3)> = rects
            .iter()
            .enumerate()
            .filter(|(_, r)| !crate::cells::is_empty(r))
            .filter_map(|(k, _)| {
                let v = self.cells.cell(u32::try_from(k).ok()?)?.volume.as_ref()?;
                Some((v.min, v.max))
            })
            .collect();
        let mut frame_lamps = crate::lamps::merge_copies(crate::lamps::frame_lamps_reaching(
            &kept,
            &camera.frustum(aspect),
            camera.position,
            seen,
            &seen_rooms,
            self.renderer.lamp_reach,
        ));
        // The probes' lamps: the same, wherever the eye looks, so turning it does not relight them.
        let mut probe_lamps = crate::lamps::probe_lamps(
            crate::lamps::merge_copies(crate::lamps::frame_lamps_reaching(
                &kept,
                &[],
                camera.position,
                seen,
                &seen_rooms,
                self.renderer.lamp_reach,
            )),
            camera.position,
        );
        // Flame Flicker off: every flame's light holds steady.
        if !self.renderer.flicker {
            for l in &mut frame_lamps {
                l.flicker = crate::lamps::Flicker::Steady;
            }
        }
        let mut frame_flames = if self.flames.on && self.renderer.lamps {
            crate::flames::frame_flames(
                &self.flames.placed,
                &camera.frustum(aspect),
                camera.position,
                seen,
                crate::flames::FLAME_DISTANCE * self.renderer.effect_detail(),
            )
        } else {
            Vec::new()
        };
        frame_flames.truncate(crate::flames::MAX_FRAME_FLAMES - fire_flames.len());
        frame_flames.extend(fire_flames);
        self.particles.skip_flamed = self.flames.on && self.renderer.lamps;
        self.particles.wind = crate::wind::wind(light.time, self.renderer.clock);
        let w = &self.renderer.weather;
        self.particles.air = crate::gates::Air {
            rain: if w.on { w.rain } else { 0.0 },
            snow: if w.on { w.snow } else { 0.0 },
            snowy: w.snow_share,
        };
        self.particles.detail = self.renderer.effect_detail();
        self.particles.fountains = self.renderer.fountains_drawn();
        let heavens = self
            .heavens
            .as_ref()
            .map(|h| h.turning(&self.turning, light.time, self.renderer.clock));
        if self.particles.on {
            self.particles.step(self.renderer.clock, camera.position);
            self.particles.pose(&mut self.scene);
            crate::rolling_death::rehome(&mut self.particles.rolling, &self.cells);
            self.particles.crowd_view = self
                .renderer
                .sums_vapour()
                .then(|| camera.view_projection(aspect));
            self.particles
                .collect(camera.position, &camera.frustum(aspect), seen);
            crate::rolling_death::place(
                &mut self.particles.rolling,
                &mut self.scene,
                &mut self.cells,
                self.renderer.clock,
            );
            if let Some(l) = &self.land {
                self.particles.lay_beams(|p| l.drawn_offset(p));
            }
            // A strike of lightning lights its surroundings for a moment.
            frame_lamps.extend(self.particles.flashes.iter().copied());
            // A font of energy's own light ([`surge::lamp`]).
            if physical {
                frame_lamps.extend(self.particles.surges.lamps.iter().copied());
            }
            frame_lamps.truncate(crate::lamps::MAX_FRAME_LAMPS);
        } else {
            self.particles.drawn.clear();
            self.particles.batches.clear();
            self.particles.external.clear();
            self.particles.blobs = (0, 0);
            self.particles.hazes = (0, 0);
            self.particles.puffs = (0, 0);
        }
        // The waterfalls, down to the land or the pool under them.
        let ground = |p: glam::Vec2| {
            let l = self.land.as_ref()?;
            let h = l.height_at(p)?;
            Some((h, l.pool_at(p)))
        };
        let painted = |p: glam::Vec2| {
            self.land
                .as_ref()
                .is_some_and(|l| l.fall_ground_at(p) || l.water_at(p).is_some_and(|w| w.1 > 0.5))
        };
        let placed: Vec<crate::falls::Placed<'_>> = self.land.as_ref().map_or_else(Vec::new, |l| {
            #[allow(clippy::cast_precision_loss)] // vertex counts
            let offset = l.origin - glam::Vec2::new(l.first.0 as f32, l.first.1 as f32) * 24.0;
            self.fall_models
                .iter()
                .filter(|m| m.fits(l))
                .map(|model| crate::falls::Placed { model, offset })
                .collect()
        });
        // Room for every piece of every loaded model at once, and the land's own falls.
        let fall_room = crate::falls::fall_room(&self.fall_models);
        // The falling water reaches as far as the degrade distances, its far curtains' too.
        self.particles.fall_scale =
            crate::falls::reach_scale(crate::renderer::lod_scale(camera, self.renderer.lod_bias));
        let mut frame_falls = if self.particles.on {
            crate::falls::frame_falls(
                &mut self.fall_paths,
                &self.particles,
                camera.position,
                &camera.frustum(aspect),
                seen,
                &ground,
                &painted,
                self.land.as_ref().map_or(&[][..], |l| &l.brinks),
                &placed,
                crate::falls::bow_of(light, {
                    let w = &self.renderer.weather;
                    if w.on {
                        w.rain.max(w.snow)
                    } else {
                        0.0
                    }
                }),
                fall_room,
            )
        } else {
            crate::falls::Framed::default()
        };
        self.loud_falls = std::mem::take(&mut frame_falls.loud);
        // The fountains' jets, into their basins.
        let frame_jets = crate::fountains::frame_jets(
            &self.particles,
            camera.position,
            &camera.frustum(aspect),
            seen,
            self.renderer.clock,
        );
        self.particles.body_jets.clear();
        // Walls hold a lamp's light: each lights only the rooms its light reaches through
        // openings, and one that reaches no room seen is left out.
        let mut room_boxes: Vec<(glam::Vec3, glam::Vec3)> = Vec::new();
        let mut lamp_rooms: Vec<(u32, u32)> = Vec::with_capacity(frame_lamps.len());
        frame_lamps.retain(|l| {
            let Some(rooms) =
                self.cells
                    .lamp_rooms(l.cell, l.position, l.reach(), lamps::ROOMS_PER_LAMP)
            else {
                lamp_rooms.push((0, 0));
                return true;
            };
            if !rooms.iter().any(|&r| seen(r)) {
                return false;
            }
            let boxes: Vec<_> = rooms
                .iter()
                .filter_map(|&r| {
                    let c = self.cells.cell(r)?;
                    let v = c.volume.as_ref()?;
                    Some((v.min, v.max + glam::Vec3::Z * c.lit_above))
                })
                .collect();
            let first = u32::try_from(room_boxes.len()).unwrap_or(u32::MAX);
            if boxes.is_empty() || room_boxes.len() + boxes.len() > lamps::MAX_ROOM_BOXES {
                lamp_rooms.push((0, 0));
            } else {
                lamp_rooms.push((first, u32::try_from(boxes.len()).unwrap_or(0)));
                room_boxes.extend(boxes);
            }
            true
        });
        // The ambience's glow on the lamps, and on the candles' and torches' flames.
        if let Some(now) = now {
            for l in frame_lamps
                .iter_mut()
                .chain(probe_lamps.iter_mut())
                .filter(|l| !l.flash)
            {
                now.lamp(l);
            }
            let tint = now.flame_colour();
            if tint != 0 {
                for f in frame_flames.iter_mut().filter(|f| {
                    f.colour == 0
                        && matches!(f.kind, flames::FlameKind::Candle | flames::FlameKind::Torch)
                }) {
                    f.colour = tint;
                }
            }
        }
        let body_water = self.water_lifts(camera.position);
        // The models' ground round the eye, laid again as the eye moves on or what stands changes.
        let eye = camera.position.truncate();
        let laid = self.model_ground_grid.0;
        if laid.is_none_or(|(at, n)| {
            n != self.model_ground.len() || at.distance(eye) > model_ground::MOVE
        }) {
            self.model_ground_grid = (
                Some((eye, self.model_ground.len())),
                model_ground::grid(&self.model_ground, eye),
                self.model_ground_grid.2 + 1,
            );
        }
        // The snowy land round the eye, worked out again as the eye moves; the bodies' prints.
        let w = &mut self.renderer.weather;
        (w.snow_share, w.snowy_land) = match self.land.as_ref() {
            Some(l) if w.snowy_types != 0 => {
                weather::share_near(l, camera.position, w.snowy_types, &mut self.snow_share_at)
            }
            _ => (0.0, false),
        };
        let snowfall = w.snowfall;
        let clock = self.renderer.clock;
        self.renderer
            .trails
            .step(clock, &self.bodies, self.land.as_ref(), snowfall);
        self.renderer.render(
            &self.gpu,
            &self.scene,
            &self.materials,
            &crate::renderer::View {
                camera,
                light,
                outside: self.visibility.outside(),
                indoor: crate::renderer::indoor_light(light, open_to_sky, lamps_lit),
                indoor_physical,
                lamps_lit,
                sealed: !open_to_sky,
                far: self.far.as_ref(),
                rects: &self.visibility.rects,
                heavens: heavens.as_ref(),
                lamps: &frame_lamps,
                lamp_rooms: &lamp_rooms,
                room_boxes: &room_boxes,
                probe_lamps: &probe_lamps,
                flames: &frame_flames,
                falls: &frame_falls.bytes,
                fall_distances: &frame_falls.distances,
                fall_room,
                jets: &frame_jets,
                bodies: &self.bodies,
                body_water: &body_water,
                model_water: &self.model_water,
                model_ground: (self.model_ground_grid.2, &self.model_ground_grid.1),
                umbrae: &self.umbrae,
                clearings: &self.clearings,
                particles: Some(&self.particles),
                overlay,
                eye_room: self
                    .visibility
                    .eye_cell
                    .and_then(|s| self.cells.cell(s)?.volume.as_ref()),
            },
            output,
            size,
        )?;
        self.scene.settle();
        Ok(())
    }

    /// Draws one frame offscreen and reads it back as tightly packed RGBA8 rows. The output
    /// format must be [`wgpu::TextureFormat::Rgba8UnormSrgb`].
    ///
    /// # Errors
    /// As [`Self::render`].
    pub fn render_to_rgba(
        &mut self,
        camera: &Camera,
        light: &SkyLight,
        (width, height): (u32, u32),
    ) -> Result<Vec<u8>, EngineError> {
        let target = self.gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("output"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.renderer.output_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = target.create_view(&Default::default());
        self.render(camera, light, &view, (width, height))?;
        Ok(read_texture(&self.gpu, &target, 4))
    }
}

/// A texture's first level read back as tightly packed rows of `bytes_per_texel`.
#[must_use]
pub fn read_texture(gpu: &Gpu, texture: &wgpu::Texture, bytes_per_texel: u32) -> Vec<u8> {
    let (w, h) = (texture.width(), texture.height());
    let row = w * bytes_per_texel;
    let padded = row.div_ceil(256) * 256;
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("texture readback"),
        size: u64::from(padded) * u64::from(h),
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
                rows_per_image: Some(h),
            },
        },
        texture.size(),
    );
    gpu.queue.submit([enc.finish()]);
    let slice = buffer.slice(..);
    slice.map_async(wgpu::MapMode::Read, |_| {});
    gpu.wait();
    let mut out = Vec::with_capacity((row * h) as usize);
    if let Ok(view) = slice.get_mapped_range() {
        for y in 0..h as usize {
            let start = y * padded as usize;
            out.extend_from_slice(&view[start..start + row as usize]);
        }
    }
    buffer.unmap();
    out
}
