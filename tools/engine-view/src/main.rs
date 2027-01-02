//! Draws a place with the engine, headless to a PNG or in a window with a free camera, and
//! reports each pass's GPU time and what was drawn.
//!
//! **Depends on** `pyreal-engine` (everything it draws), `pyreal-dat` (opening the dats),
//! `pyreal-primitives` (the ids of objects a report names), `pyreal-world-data` (the region and
//! the animation assets), `pyreal-world-render` (retail's own sky), `pyreal-animation` (motion commands), `pyreal-chargen` with
//! `pyreal-assets` (a character dressed as creation dresses one), `pyreal-navigation` (the
//! passable land overlay), `pyreal-protocol` with `pyreal-client-runtime` (a creature's object
//! description, read as the client reads it) and `pyreal-machine-lock` (a headless run's heavy hold on the machine). **Used by** nothing; people run it to work on the
//! engine.
//!
//! **Must never** be depended on by the client: it is a development viewer.
//!
//! ```text
//! engine-view --dat-dir <dir> [--later-dat-dir <dir>] [--overlay <dir>] [--snow-region all|TYPE,...] [--block 0xA9B4 --at X,Y[,Z] --heading DEG --pitch DEG]
//!             [--report "<report line>" | --library <file> --name <place>]
//!             [--objects SETUP,BLOCK,X,Y[,Z];...] [--statics]
//!             [--time 0.5] [--size 1280x720] [--radius 4] [--fov DEG] [--exposure 1.0]
//!             [--ev STOPS] [--retail] [--no-bloom] [--bloom 0-3] [--rain] [--storm] [--rained SECONDS] [--dried SECONDS] [--snow] [--blizzard] [--no-shadows] [--shadow-distance M] [--no-lamps] [--no-ao] [--clouds 0-3]
//!             [--no-bounce] [--no-lamp-rays] [--god-rays 0-3] [--no-water] [--water-detail 0-2] [--no-cover] [--cover-reach 1.0] [--light-reach 1.5] [--tone neutral|aces|agx]
//!             [--no-surfaces] [--no-relief] [--relief 0-3] [--no-height-blend] [--no-triplanar] [--no-detail]
//!             [--no-macro] [--no-distant] [--fog-density 0.4] [--smoothing 0-3] [--land-shade terrain|subtle|mesh]
//!             [--day-group N] [--clock SECONDS] [--frames 8] [--fps 60] [--warm SECONDS] [--out place.png] [--window]
//!             [--studio] [--grey-studio] [--roles] [--walk] [--no-cut] [--no-hiz] [--lod-bias 1.0] [--lod-pixels 0] [--no-caster-cull] [--one-at-a-time] [--every-shadow-draw] [--particles-every-pixel] [--cards-from 1.0] [--far BLOCKS] [--fog-end METRES]
//!             [--landmarks off|landmarks|buildings] [--flurries] [--day-name NAME] [--day-fog NEAR,FAR,RRGGBB]
//!             [--object SETUP[/MOTION_TABLE][*SCALE][@X,Y[,Z]][;KEY=VALUE]...] [--character male|female[@X,Y[,Z]][;KEY=VALUE]...]
//!             [--stance HandCombat] [--motion WalkForward] [--time-in-anim SECONDS] [--facing DEG]
//!             [--dress CLOTHING,TEMPLATE,SHADE[,PALETTE]]... [--wear CLOTHING,TEMPLATE,SHADE]... [--translucency T] [--wake dull|SECONDS|glowing]
//!             [--no-aa] [--upscaler metalfx|dlss|fsr|temporal|spatial|plain] [--render-scale 1.0]
//!             [--budget MS] [--ui overlay.png] [--ui-grounds FILE] [--ui-layers FILE] [--ui-flat] [--ui-finish-runs N] [--select X,Y] [--hover X,Y] [--tele X,Y] [--waypoint DEG[,RADIUS]] [--range-rings METRES[,METRES]] [--markers AHEAD,RIGHT;...]
//!             [--nav AHEAD,RIGHT;...] [--beacon AHEAD,RIGHT] [--beacon-spiral] [--nav-guide AHEAD,RIGHT] [--nav-crumbs AHEAD,RIGHT;...] [--nav-sink METRES]
//!             [--no-particles] [--no-flames] [--no-face-detail] [--no-weather] [--oit] [--script SCRIPT@X,Y[,Z]] [--police-box X,Y@SECONDS[,LASTS]] [--body-script SCRIPT@SECONDS] [--no-webs] [--no-wear] [--ambience FILE] [--no-volumes] [--effects original|enhanced|volumetric] [--diagnose DIR] [--retail-portals] [--retail-distances] [--retail-sky] [--retail-rain] [--tunnel SECONDS] [--retail-beacons] [--retail-beams] [--retail-falls] [--retail-fountains] [--retail-magma] [--retail-armor] [--retail-spells] [--body-intensity I] [--body-mark N] [--no-wind] [--stride VX,VY]
//!             [--turn DEG] [--advance M] [--orbit DEG] [--eyes] [--save-every N] [--exposure-trace] [--no-appear] [--whole-shader] [--set-time FRAME:TIME] [--change SECONDS:WEATHER:GROUP] [--day-speed RATE] [--moon-phase REZ,ALB] [--date YYYY-MM-DD]
//! ```
//!
//! Scripted objects run their default scripts, and their emitters' particles are drawn;
//! `--warm` runs them that long before the first frame with the bodies held, so a fall's cards are out;
//! `--fps` sets how far apart the headless frames are (60 a second when not given);
//! `--day-speed` runs the sun's time of day on from frame to frame, that many times the game's speed;
//! `--script` plays a script (a spell's effect) at a block-local place, `--body-script` on the
//! asked-for bodies that far into the clip (at `--body-intensity`, as a server names a spell's
//! level, and marked `--body-mark` as the client marks a spell it knows); `--oit` draws the
//! translucent surfaces and particles order-independently rather than sorted.
//!
//! The world is drawn at `--render-scale` of the output (or at what holds `--budget` ms of GPU
//! time a frame) and rebuilt at the output's size by the first upscaler that runs from
//! `--upscaler` on; `--ui` lays a picture over the output as the UI, the world blurred under the
//! grounds `--ui-grounds` lists; `--ui-layers` draws the UI's layers (`ui_shots`' `PYREAL_UI_LAYERS`)
//! through the engine's overlay, each ground blurring what was drawn before it (`--ui-flat`: the
//! world alone; `--ui-finish-runs` times drawing them that many times, flat and layered).
//! `--select` and `--hover`
//! pick the object under an output pixel after the first frame and highlight it, a body with its
//! target ring; `--tele` marks the surface under one as an administrator's teleport aims at it.
//! `--waypoint` rings the first body with the waypoint's ring, its arrow pointing to
//! a compass heading. `--nav` lays a navigation route on the ground at points ahead of and right
//! of the camera, metres, the first walked to next; `--nav-guide` draws the guide line to it from
//! another such point and `--nav-crumbs` a breadcrumb trail; `--markers` lays world markers.
//! `--nav-sink` lays them so far under retail's ground, as a route recorded wading does (0.9 in
//! deep water).
//!
//! The place is a landblock and a block-local position (the height defaults to the ground plus
//! two metres), a compass heading and a pitch, or a report line's camera (the format of
//! `pyreal/client/tests/gpu/report-library.txt`), with the cell it names: a room or a dungeon's
//! cell puts the eye inside, where the portal walk starts. A library place's objects (its `doors`
//! or `setup,block,x,y` entries, the ones a server would make) are placed on the ground. The dats are a folder of end-of-retail files or
//! of the older `portal.dat` and `cell.dat`. In a window, WASD and Q/E move, the right mouse
//! button looks, Shift is faster, and a left click selects what is under the cursor. A headless
//! run takes a heavy hold on the machine lock (`pyreal-machine-lock`), which never waits; for pass
//! timings worth reading, run it under `cargo xtask lock --quiet --`, which has the machine to
//! itself. `PYREAL_MACHINE_LOCK=off` skips the lock.
//!
//! For finding what hangs a card: a run stops with an error once the graphics device is lost.
//! `PYREAL_DX12_REMOVAL_RECORD=1` has Direct3D 12 say where it stopped (slower), `--diagnose` reads
//! the switches in a folder's `diagnose.txt` (`pyreal_engine::diagnose`), and
//! `ENGINE_VIEW_TRACE=1` prints how long each headless frame took to finish.
//! `ENGINE_VIEW_PAD=COUNT:SIDE` adds that many unused pictures to the texture table, and prints the
//! frame's GPU time and how much of it no pass covers; `ENGINE_VIEW_STREAM=N` places N each
//! frame, and `ENGINE_VIEW_BURST=N` N at once at frame 20.
//!
//! Bodies are animated: a library place's setups, each `--object` (a setup, with the motion table
//! it moves by when not its own and the scale its weenie gives it) and each `--character` (an Aluvian dressed as character creation
//! dresses one, at its sex's scale) stand where they are put, block-local in the view's block, or in a row in front
//! of the camera, facing it (or `--facing`, a compass heading), in `--stance` doing `--motion`,
//! `--time-in-anim` seconds into it; `--dress` (repeated, each worn over the last), `--wear` (the
//! items it wears, which cover its own dress and leave the setup's own parts elsewhere, or go over a
//! character's creation dress) and
//! `--translucency` describe them as a server describes a creature. A body's own `;KEY=VALUE`
//! settings (`stance`, `motion`, `facing`, `pitch` (degrees tipped back before it is turned), `time`, `stride`, `swing` (RADIUS,DEG_PER_SECOND: swung
//! round where it was put, its length pointing out, as a weapon in a swing), `dress`, `wear`, `script`,
//! `translucency`, `state` (the weenie's state word, hex: without lighting on, 0x800, its lights are off), `placement` (the description's, 103 for an item on a house hook), `lift`, metres over the ground it keeps as it walks, `fall`, metres a second it climbs beside its stride, facing along its flight, `table` (its weenie's script table), `launch` (its Launch script's intensity, played as it is made) and `preroll` (seconds its default script runs first)) win over those flags
//! for it alone; `base` (a palette), `sub` (PALETTE:OFFSET:LENGTH) and `part` (INDEX:MODEL), the last
//! two repeated, are a creature's own palette and part rows, sent through the object description's
//! wire form and printed part by part; `fade` fades every part as the close camera fades the player; `appear` and
//! `vanish` (seconds into the clip) have it come into view and be deleted as a server object is;
//! `hit` has it stop there, hidden as a spell's impact hides it, and play its Explode script.
//! `--wake` (or a body's own `wake`) says how far a pack model that wakes has: `dull` (the default),
//! that many seconds after it was woken, at the last frame drawn, or `glowing`.
//! `hidden=1` marks its weenie hidden from the interface, so `--select` and `--hover` pass it by.
//! `--eyes` puts the camera at the first asked-for body's eyes, looking its way and tilted by
//! `--pitch`, the body drawn only as its shadow, as the game's view from the character's eyes is.

mod bodies;
mod passing;
mod retail_sky;

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Instant;

use glam::Vec3;
use pyreal_dat::RetailDatStore;
use pyreal_engine::body::Body;
use pyreal_engine::cells::OUTSIDE;
use pyreal_engine::renderer::{Calibration, Exposure, ToneCurve};
use pyreal_engine::world::{
    ground_height, load_area_smoothed, load_far, load_far_trees, Area, AssetLoader,
};
use pyreal_engine::{Camera, Engine, Gpu, PoolSizes, SkyLight};
use pyreal_primitives::DataId;

/// A block-local place: x, y and the height (the ground's when not given).
type Place = (f32, f32, Option<f32>);

/// `--retail-distances`: the blocks of land laid, retail's highest Landscape Draw Distance
/// (Extreme).
const RETAIL_FAR: i32 = 25;
/// `--retail-rain`: the size the curtain drawn over everything is stood at.
const RAIN_NEAR: f32 = 0.01;

#[derive(Debug, Clone)]
struct Args {
    dat_dir: PathBuf,
    /// End of retail's files beside an older world's `dat_dir`, as the client opens them.
    later_dat_dir: Option<PathBuf>,
    /// A world's overlay folder laid over the dats.
    overlay: Option<PathBuf>,
    /// Terrain types laid with Snow's ground (rock with Ice's) as a winter region does; `all`
    /// for every land type.
    snow_region: Option<String>,
    block: u16,
    at: (f32, f32, Option<f32>),
    heading_deg: f32,
    pitch_deg: f32,
    time: f32,
    size: (u32, u32),
    radius: i32,
    fov_deg: f32,
    /// A fixed exposure, in place of the eye's adaptation.
    exposure: Option<f32>,
    /// Stops over the auto-exposure's key.
    ev: f32,
    /// The client's own light, for comparing brightness.
    retail: bool,
    /// Which far statics are drawn past the loaded square; none with `--retail` unless named.
    landmarks: Option<pyreal_engine::landmarks::Rule>,
    /// The Bloom level, 0 (off) to 3.
    bloom: u32,
    /// Rain falling.
    rain: bool,
    /// Rain in a storm.
    storm: bool,
    /// Seconds the rain has fallen on dry ground before the first frame, then seconds since it
    /// stopped (0: the weather starts with the first frame).
    rained: f64,
    dried: f64,
    /// Rain or snow by the land under it, and the same in a storm (a blizzard).
    snow: bool,
    blizzard: bool,
    /// Light snow by the land under it, as a cloudy day's flurries.
    flurries: bool,
    /// The day group drawn renamed, so it is drawn as that weather ("Blizzard").
    day_name: Option<String>,
    /// The day group's fog drawn no farther than `(near, far)` metres, and its daytime fog this
    /// colour (`0xRRGGBB`): a snowy day's white, as a server's Region may give it.
    day_fog: Option<(f32, f32, u32)>,
    no_shadows: bool,
    /// How far the sun's shadows reach, metres; the renderer's own when `None`.
    shadow_distance: Option<f32>,
    /// Retail's water picture rather than the water pass.
    no_water: bool,
    /// Water Detail's stored level (0 Low, 1 Medium, 2 High).
    water_detail: u32,
    /// No ground cover; and the share of its reach.
    no_cover: bool,
    /// The surfaces' depth (5h), each part on or off.
    surfaces: pyreal_engine::renderer::Surfaces,
    fog_density: Option<f32>,
    smoothing: u8,
    /// The land's passability coloured round the place: with the walkable ground, and as Subtle.
    land_shade: Option<(bool, bool)>,
    cover_reach: f32,
    /// How far lamps are lit, as a multiple of the renderer's distance (Light Draw Distance).
    light_reach: Option<f32>,
    light_floor: Vec3,
    no_lamps: bool,
    no_ao: bool,
    /// Cloud Detail: 0 the dats' flat deck, 1 to 3 the volumetric clouds.
    clouds: u32,
    no_bounce: bool,
    /// The nearest lamps' shadows left untraced.
    no_lamp_rays: bool,
    /// The God Rays level, 0 (off) to 3.
    god_rays: u32,
    tone: ToneCurve,
    frames: usize,
    /// Seconds the particles run before the first frame, the bodies held.
    warm: f64,
    out: Option<PathBuf>,
    window: bool,
    /// Whether the clouds' first dome is laid over frames, as a window's is.
    clouds_over_frames: bool,
    /// A report line's yaw, in the client's radians, which wins over the heading.
    yaw: Option<f32>,
    /// A report's horizontal field of view, which wins over the vertical one unless `--fov` names it.
    hfov_deg: Option<f32>,
    /// The game clock in seconds, which names the time of day and the day group.
    clock: Option<f64>,
    time_given: Option<f32>,
    group_given: Option<usize>,
    /// The dat cell a report's camera stood in.
    cell: Option<u32>,
    /// Objects to place: setup, block and block-local x and y.
    objects: Vec<Placed>,
    /// The Police Box: block-local x and y, the seconds since it began to come at the last frame,
    /// and how long its visit lasts.
    police_box: Option<(f32, f32, f32, f32)>,
    /// Print every cell the portal walk saw, with its screen rectangle.
    walk: bool,
    /// Leave the ground whole inside rooms.
    no_cut: bool,
    /// Cull without the ground's depth pyramid.
    no_hiz: bool,
    /// Draws the original level of a picture `client_highres.dat` has a sharper one of.
    no_high_res: bool,
    /// Ground Coloring: Throne of Destiny's colours rather than Classic.
    tod_ground: bool,
    /// How far each degrade level is kept, as a multiple of the dats' distances (0: never degrade).
    lod_bias: f32,
    /// The drawn pixels a level's mean triangle edge must cover (the renderer's own when `None`).
    lod_pixels: Option<f32>,
    /// Every caster drawn into every cascade, whether or not its shadow can reach the view.
    no_caster_cull: bool,
    one_at_a_time: bool,
    every_shadow_draw: bool,
    /// Blended particles lit at every pixel, as before they were lit once a particle.
    particles_every_pixel: bool,
    /// Where the pack's levels of pictures take over (`AssetLoader::cards_from`); zero for never.
    cards_from: Option<f32>,
    /// Blocks out the far terrain reaches; zero for none.
    far: i32,
    /// Where the fog is whole, in place of the region's (to look at distant ground).
    fog_end: Option<f32>,
    /// Animated bodies to place.
    bodies: Vec<bodies::Spec>,
    stance: Option<pyreal_animation::MotionCommand>,
    motion: Option<pyreal_animation::MotionCommand>,
    /// Seconds into the motion the bodies are drawn at.
    time_in_anim: f64,
    /// The bodies' compass heading, in place of facing the camera.
    facing_deg: Option<f32>,
    /// The asked-for setups' dress, as a server describes a creature, each layer over the last.
    dress: Vec<bodies::Dress>,
    /// The asked-for setups' worn items, as a server dresses a creature in its equipment.
    worn: Vec<bodies::Dress>,
    /// The asked-for bodies' physics-description translucency (a shadow's 0.5).
    translucency: Option<f32>,
    /// How far the pack models that wake have, those that do not say it themselves.
    wake: bodies::Wake,
    /// The art pack drawn over the dats.
    art_pack: Option<PathBuf>,
    /// The base pack the art pack is drawn over, as the client draws its built-in one.
    base_pack: Option<PathBuf>,
    /// The temporal anti-aliasing off.
    no_aa: bool,
    /// No particles; translucency drawn order-independently.
    no_particles: bool,
    /// Objects' fire drawn as their retail particles, not drawn flames.
    no_flames: bool,
    /// Cobwebs drawn as the dats' cards, not silk.
    no_webs: bool,
    /// Dungeons and buildings drawn clean, without Wear Patterns' stains (as `--retail` draws them).
    no_wear: bool,
    /// A file of ambiences drawn ahead of the pack's.
    ambience: Option<PathBuf>,
    /// Smoke, mist and creatures' liquid, vapour, glow, frost and lightning drawn as their
    /// particles' cards, as retail draws them.
    no_volumes: bool,
    /// How vapour, fire, liquid and clouds are drawn (Effects Method); the engine's own when unset.
    effects: Option<pyreal_engine::effects::Method>,
    /// Portals drawn as retail draws their swirl, not as a vortex drawing in dust.
    retail_portals: bool,
    /// Armour spells as retail's shields and glints.
    retail_armor: bool,
    /// Spells as retail's pictures: no glow, frost, force or haze on bolts, no drawn rings.
    retail_spells: bool,
    /// The intensity `--body-script` scripts play at, as a server sends with a spell's effect.
    body_intensity: Option<f32>,
    /// The client's mark on them (1: a Bludgeoning spell).
    body_mark: u8,
    /// The lighthouses' beacons drawn as retail's added pictures, not a magical white light.
    retail_beacons: bool,
    retail_beams: bool,
    /// Retail's waterfall cards, not the falling sheets.
    retail_falls: bool,
    /// Land, objects and their degrade levels as far as retail drew them.
    retail_distances: bool,
    /// Retail's own sky behind the land.
    retail_sky: bool,
    /// The rain retail's sky hangs round the eye on a rainy day group, the far curtain in
    /// `--retail-sky`'s picture.
    retail_rain: bool,
    /// Fall models to draw (`--fall-model FILE`, repeatable), and one to bake from the loaded
    /// land's falls in `bake_blocks` (`--bake-falls OUT --bake-blocks 0xF418,0xF518`), or in every
    /// landblock a fall starts in when none is named.
    fall_models: Vec<PathBuf>,
    bake_falls: Option<PathBuf>,
    bake_blocks: Vec<(u8, u8)>,
    /// Retail's fountains: their basins' picture and their bubbles.
    retail_fountains: bool,
    /// The acid and lava drawn as their pictures (Animated Magma & Acid off).
    retail_magma: bool,
    /// No wind: the grass, shrubs and trees stand still.
    no_wind: bool,
    /// `--objects` setups placed as the world places its statics, not stood up as bodies.
    statics: bool,
    /// A neutral stage: no world, a flat grey floor and a low grey sun over the camera's left shoulder.
    studio: bool,
    /// The studio walled in grey, with a 1 m grid on its floor.
    grey_studio: bool,
    /// Print each body's emitters with the role each is drawn by.
    roles: bool,
    /// Every body walked at this velocity, metres a second east and north.
    stride: Option<(f32, f32)>,
    /// Seconds between the headless frames its bodies are drawn through (`--fps`), a sixtieth.
    step: f64,
    /// The camera turned this many degrees a frame, clockwise.
    turn: f32,
    /// How far the camera goes on over the land a frame, metres, the way it faces.
    advance: f32,
    /// The camera carried round the first body this many degrees a frame, anticlockwise, turning
    /// as it goes so the body stays where it was in view.
    orbit: f32,
    /// The camera at the first asked-for body's eyes, looking its way, the body drawn only as its
    /// shadow.
    eyes: bool,
    /// Seconds into portal space to draw in place of the view, in the first portal's colour.
    tunnel: Option<f32>,
    /// The bodies drawn alone as character creation's preview draws them.
    preview: bool,
    /// Faces given their detail off the frame, as the game gives it, frame by frame.
    faces_async: bool,
    /// The frame at which a sweep frees what nothing draws, as the game's pools past their budget.
    evict_at: Option<usize>,
    /// Players' heads drawn as the dats draw them, with no face detail or modelled hair.
    no_face_detail: bool,
    /// Pyreal's weather off (Weather Effects): its rain and snow, fresh snow cover and footprints.
    no_weather: bool,
    /// How much of Rez'arel's and Alb'arel's faces are lit, 0 new to 1 full.
    moon_phase: Option<(f32, f32)>,
    /// Every this many frames written beside `--out`, numbered.
    save_every: usize,
    /// Each frame's exposure, its target and the mean light printed as it is drawn.
    exposure_trace: bool,
    /// Bodies show whole when they appear and go at once when they vanish, as retail's do.
    no_appear: bool,
    /// Every object by the whole object shader, to compare the leaner ones with.
    whole_shader: bool,
    /// The day the pack's dated stand-ins go by (today in UTC unless named).
    date: Option<(i32, u8, u8)>,
    /// A frame at which the time of day is set, as `@tod` sets it, and the time.
    set_time: Option<(usize, f32)>,
    /// The weather and the day group that come in so many seconds after the first frame.
    changes: Vec<(f64, pyreal_engine::weather::Downfall, usize)>,
    /// How many times the game's speed the sun's time of day runs on at; 0 holds it.
    day_speed: f32,
    oit: bool,
    /// Scripts played where they are put (a spell's effect): script and block-local place.
    scripts: Vec<(u32, Place)>,
    /// Scripts played on the asked-for bodies (a spell's cast): script and the clip's second.
    body_scripts: Vec<(u32, f64)>,
    /// The upscaler tried first.
    upscaler: Option<pyreal_engine::temporal::Upscaler>,
    /// The share of the output's size the world is drawn at.
    render_scale: f32,
    /// A GPU frame budget, ms, held by the dynamic resolution.
    budget: Option<f64>,
    /// A picture laid over the output as the UI.
    ui: Option<PathBuf>,
    /// The UI's see-through grounds, one `x y w h strength` a line, blurred under (UI Blur).
    ui_grounds: Option<PathBuf>,
    /// The UI's layers and their grounds, drawn through the overlay; with `ui_flat`, every ground
    /// blurring the world alone.
    ui_layers: Option<PathBuf>,
    ui_flat: bool,
    ui_finish_runs: usize,
    /// Output pixels whose object is selected, and hovered, after the first frame.
    select: Option<(u32, u32)>,
    hover: Option<(u32, u32)>,
    tele: Option<(u32, u32)>,
    /// The waypoint's ring round the first body: the compass way to it and its radius.
    waypoint: Option<(f32, f32)>,
    /// The range rings' radii round the camera, metres.
    range_rings: Option<[f32; 2]>,
    /// A navigation route's points, the guide line's start and the breadcrumb trail, each metres
    /// ahead of and right of the camera on the ground.
    nav: Vec<(f32, f32)>,
    nav_guide: Option<(f32, f32)>,
    /// Where the waypoint's beacon stands: metres ahead of and right of the camera.
    beacon: Option<(f32, f32)>,
    beacon_spiral: bool,
    nav_crumbs: Vec<(f32, f32)>,
    /// World markers, metres ahead and right of the camera.
    markers: Vec<(f32, f32)>,
    /// How far under retail's ground they are recorded, metres.
    nav_sink: Option<f32>,
}

impl Args {
    /// The vertical field of view in degrees: a report's horizontal one at this size's aspect,
    /// as the client draws it, else `--fov`.
    // Presentation only: the camera's angle, not anything the game computes.
    #[allow(clippy::disallowed_methods, clippy::cast_precision_loss)]
    fn vertical_fov(&self) -> f32 {
        let aspect = self.size.0 as f32 / self.size.1.max(1) as f32;
        self.hfov_deg.map_or(self.fov_deg, |h| {
            (2.0 * ((h.to_radians() * 0.5).tan() / aspect).atan()).to_degrees()
        })
    }
}

impl Default for Args {
    fn default() -> Self {
        Self {
            dat_dir: PathBuf::new(),
            later_dat_dir: None,
            overlay: None,
            snow_region: None,
            block: 0xA9B4,
            at: (96.0, 96.0, None),
            heading_deg: 0.0,
            pitch_deg: -10.0,
            time: 0.5,
            size: (1280, 720),
            radius: 4,
            fov_deg: 60.0,
            exposure: None,
            ev: 0.0,
            retail: false,
            landmarks: None,
            bloom: 2,
            rain: false,
            storm: false,
            snow: false,
            blizzard: false,
            no_shadows: false,
            shadow_distance: None,
            no_water: false,
            water_detail: 1,
            no_cover: false,
            surfaces: pyreal_engine::renderer::Surfaces::ALL,
            fog_density: None,
            smoothing: 0,
            land_shade: None,
            cover_reach: 1.0,
            light_reach: None,
            light_floor: Vec3::ZERO,
            no_lamps: false,
            no_ao: false,
            clouds: 2,
            no_bounce: false,
            no_lamp_rays: false,
            god_rays: 0,
            tone: ToneCurve::Neutral,
            frames: 8,
            warm: 0.0,
            rained: 0.0,
            dried: 0.0,
            out: None,
            window: false,
            clouds_over_frames: false,
            yaw: None,
            hfov_deg: None,
            clock: None,
            time_given: None,
            group_given: None,
            cell: None,
            objects: Vec::new(),
            police_box: None,
            walk: false,
            no_cut: false,
            no_hiz: false,
            no_high_res: false,
            tod_ground: false,
            lod_bias: 1.0,
            lod_pixels: None,
            no_caster_cull: false,
            one_at_a_time: false,
            every_shadow_draw: false,
            particles_every_pixel: false,
            cards_from: None,
            far: 24,
            fog_end: None,
            flurries: false,
            day_name: None,
            day_fog: None,
            bodies: Vec::new(),
            stance: None,
            motion: None,
            time_in_anim: 0.5,
            facing_deg: None,
            dress: Vec::new(),
            worn: Vec::new(),
            wake: bodies::Wake::Dull,
            translucency: None,
            art_pack: None,
            base_pack: None,
            no_aa: false,
            no_particles: false,
            no_flames: false,
            no_webs: false,
            no_wear: false,
            ambience: None,
            no_volumes: false,
            effects: None,
            retail_portals: false,
            retail_armor: false,
            retail_spells: false,
            body_intensity: None,
            body_mark: 0,
            retail_beacons: false,
            retail_beams: false,
            retail_falls: false,
            retail_distances: false,
            retail_sky: false,
            retail_rain: false,
            fall_models: Vec::new(),
            bake_falls: None,
            bake_blocks: Vec::new(),
            retail_fountains: false,
            retail_magma: false,
            no_wind: false,
            statics: false,
            studio: false,
            grey_studio: false,
            roles: false,
            stride: None,
            step: 1.0 / 60.0,
            turn: 0.0,
            advance: 0.0,
            orbit: 0.0,
            eyes: false,
            tunnel: None,
            preview: false,
            faces_async: false,
            evict_at: None,
            no_face_detail: false,
            no_weather: false,
            moon_phase: None,
            save_every: 0,
            exposure_trace: false,
            no_appear: false,
            whole_shader: false,
            date: None,
            set_time: None,
            changes: Vec::new(),
            day_speed: 0.0,
            oit: false,
            scripts: Vec::new(),
            body_scripts: Vec::new(),
            upscaler: None,
            render_scale: 1.0,
            budget: None,
            ui: None,
            ui_grounds: None,
            ui_layers: None,
            ui_flat: false,
            ui_finish_runs: 0,
            select: None,
            waypoint: None,
            range_rings: None,
            nav: Vec::new(),
            nav_guide: None,
            beacon: None,
            beacon_spiral: false,
            nav_crumbs: Vec::new(),
            markers: Vec::new(),
            nav_sink: None,
            hover: None,
            tele: None,
        }
    }
}

fn hex_u16(s: &str) -> Result<u16, String> {
    let t = s.trim().trim_start_matches("0x").trim_start_matches("0X");
    let t = &t[..t.len().min(4)];
    u16::from_str_radix(t, 16).map_err(|e| format!("{s}: {e}"))
}

fn pixel(s: &str) -> Result<(u32, u32), String> {
    let (x, y) = s.split_once(',').ok_or(format!("{s}: give X,Y"))?;
    let n = |v: &str| v.trim().parse::<u32>().map_err(|e| format!("{v}: {e}"));
    Ok((n(x)?, n(y)?))
}

fn hex_u32(s: &str) -> Result<u32, String> {
    let t = s.trim().trim_start_matches("0x").trim_start_matches("0X");
    u32::from_str_radix(t, 16).map_err(|e| format!("{s}: {e}"))
}

/// An object placed by `--objects`: its id, its block, where in it, and its height if given.
type Placed = (u32, u16, f32, f32, Option<f32>);

/// `setup,block,x,y[,z]` entries, `;` between them; with no height an object stands on the ground.
fn objects(spec: &str) -> Result<Vec<Placed>, String> {
    spec.split(';')
        .map(str::trim)
        .filter(|e| !e.is_empty())
        .map(|e| {
            let f: Vec<&str> = e.split(',').collect();
            if f.len() != 4 && f.len() != 5 {
                return Err(format!("{e}: an object is setup,block,x,y[,z]"));
            }
            let z = f.get(4).map(|z| num(z)).transpose()?;
            Ok((hex_u32(f[0])?, hex_u16(f[1])?, num(f[2])?, num(f[3])?, z))
        })
        .collect()
}

fn num(s: &str) -> Result<f32, String> {
    s.trim().parse::<f32>().map_err(|e| format!("{s}: {e}"))
}

/// Points as `AHEAD,RIGHT;AHEAD,RIGHT...`, metres.
fn ground_points(s: &str) -> Result<Vec<(f32, f32)>, String> {
    s.split(';')
        .filter(|p| !p.trim().is_empty())
        .map(|p| {
            let (f, r) = p.split_once(',').ok_or(format!("{p}: not AHEAD,RIGHT"))?;
            Ok((num(f)?, num(r)?))
        })
        .collect()
}

/// The camera, time and field of view of a report line, or of the report line in a pasted
/// `@report` with its objects on the lines after it.
fn apply_report(a: &mut Args, line: &str) -> Result<(), String> {
    let line = line
        .lines()
        .find(|l| l.contains("dereth report"))
        .unwrap_or(line);
    let cam = line
        .split(';')
        .map(str::trim)
        .find(|f| f.starts_with("camera "))
        .ok_or("the report line has no camera")?;
    let mut words = cam.split_whitespace().skip(1);
    a.block = hex_u16(words.next().ok_or("no block")?)?;
    let rest: Vec<&str> = words.collect();
    let joined = rest.join(" ");
    let open = joined.find('[').ok_or("no position")?;
    let close = joined.find(']').ok_or("no position")?;
    let p: Vec<f32> = joined[open + 1..close]
        .split_whitespace()
        .map(num)
        .collect::<Result<_, _>>()?;
    if p.len() != 3 {
        return Err("the position is not three numbers".into());
    }
    a.at = (p[0], p[1], Some(p[2]));
    let after: Vec<&str> = joined[close + 1..].split_whitespace().collect();
    for w in after.windows(2) {
        match w[0] {
            "yaw" => a.yaw = Some(num(w[1])?),
            "pitch" => a.pitch_deg = num(w[1])?.to_degrees(),
            "cell" => a.cell = Some(hex_u32(w[1])?),
            _ => {}
        }
    }
    for field in line.split(';').map(str::trim) {
        let w: Vec<&str> = field.split_whitespace().collect();
        match w.as_slice() {
            ["time", t, ..] => a.time = num(t)?,
            ["clock", c] => a.clock = Some(c.parse().map_err(|_| "the report's clock")?),
            ["fov", h, ..] => a.hfov_deg = Some(num(h)?),
            _ => {}
        }
    }
    Ok(())
}

/// What `--help` prints.
const USAGE: &str =
    "engine-view --dat-dir <dir> [--later-dat-dir <dir>] [--overlay <dir>] [--block 0xA9B4 --at X,Y[,Z] --heading DEG --pitch DEG]
            [--report \"<report line>\" | --library <file> --name <place>]
            [--objects SETUP,BLOCK,X,Y[,Z];...] [--statics] [--art-pack <file>] [--base-pack <file>]
            [--object SETUP[/MOTION_TABLE][*SCALE][@X,Y[,Z]][;KEY=VALUE]...] [--character male|female[@X,Y[,Z]][;KEY=VALUE]...]
            [--stance HandCombat] [--motion WalkForward] [--time-in-anim SECONDS] [--facing DEG]
            [--dress CLOTHING,TEMPLATE,SHADE[,PALETTE]]... [--wear CLOTHING,TEMPLATE,SHADE]... [--translucency T] [--wake dull|SECONDS|glowing]
            [--time 0.5] [--size 1280x720] [--radius 4] [--fov DEG] [--exposure 1.0]
            [--ev STOPS] [--retail] [--no-bloom] [--bloom 0-3] [--rain] [--storm] [--rained SECONDS] [--dried SECONDS] [--snow] [--blizzard] [--no-shadows] [--shadow-distance M] [--no-lamps] [--no-ao] [--clouds 0-3]
            [--no-bounce] [--no-lamp-rays] [--god-rays 0-3] [--no-water] [--water-detail 0-2] [--no-cover] [--cover-reach 1.0] [--light-reach 1.5] [--tone neutral|aces|agx] [--day-group N] [--clock SECONDS] [--frames 8] [--fps 60] [--warm SECONDS]
            [--no-surfaces] [--no-relief] [--relief 0-3] [--no-height-blend] [--no-triplanar] [--no-detail] [--no-macro]
            [--out place.png] [--window] [--studio] [--grey-studio] [--roles] [--walk] [--no-cut] [--no-hiz] [--no-high-res] [--ground-coloring classic|tod] [--lod-bias 1.0] [--lod-pixels 0] [--no-caster-cull] [--one-at-a-time] [--every-shadow-draw] [--particles-every-pixel] [--cards-from 1.0]
            [--far BLOCKS] [--fog-end METRES] [--landmarks off|landmarks|buildings]
            [--flurries] [--day-name NAME] [--day-fog NEAR,FAR,RRGGBB]
            [--no-aa] [--upscaler metalfx|dlss|fsr|temporal|spatial|plain] [--render-scale 1.0] [--budget MS]
            [--ui overlay.png] [--ui-grounds FILE] [--select X,Y] [--hover X,Y] [--tele X,Y] [--waypoint DEG[,RADIUS]] [--range-rings METRES[,METRES]] [--markers AHEAD,RIGHT;...] [--nav AHEAD,RIGHT;...] [--beacon AHEAD,RIGHT] [--beacon-spiral] [--nav-guide AHEAD,RIGHT] [--nav-crumbs AHEAD,RIGHT;...] [--nav-sink METRES] [--no-particles] [--no-flames] [--no-face-detail] [--no-weather] [--oit]
            [--script SCRIPT@X,Y[,Z]] [--police-box X,Y@SECONDS[,LASTS]] [--body-script SCRIPT@SECONDS] [--no-webs] [--no-wear] [--ambience FILE] [--no-volumes] [--effects original|enhanced|volumetric] [--diagnose DIR] [--retail-portals] [--retail-distances] [--retail-sky] [--retail-rain] [--tunnel SECONDS] [--retail-beacons] [--retail-beams] [--retail-falls] [--retail-armor] [--retail-spells] [--body-intensity I] [--body-mark N] [--no-wind] [--stride VX,VY]
            [--turn DEG] [--advance M] [--orbit DEG] [--save-every N] [--exposure-trace] [--no-appear] [--whole-shader] [--set-time FRAME:TIME] [--change SECONDS:WEATHER:GROUP] [--day-speed RATE] [--moon-phase REZ,ALB] [--date YYYY-MM-DD]
            [--faces-async] [--evict-at FRAME] [--clouds-over-frames]
  --diagnose DIR                  reads the switches in DIR/diagnose.txt, for finding what hangs a card
  PYREAL_DX12_REMOVAL_RECORD=1    has Direct3D 12 say where a lost device stopped
  ENGINE_VIEW_TRACE=1             prints how long each headless frame took to finish, and its clouds
  --clouds-over-frames            lays the clouds' first dome over frames, as a window does";

fn parse() -> Result<Args, String> {
    let mut a = Args::default();
    let mut it = std::env::args().skip(1);
    let mut library: Option<PathBuf> = None;
    let mut name: Option<String> = None;
    let (mut time, mut fov) = (None, None);
    while let Some(arg) = it.next() {
        let mut val = || it.next().ok_or(format!("{arg} needs a value"));
        match arg.as_str() {
            "--help" | "-h" => return Err(USAGE.to_owned()),
            "--dat-dir" => a.dat_dir = PathBuf::from(val()?),
            "--later-dat-dir" => a.later_dat_dir = Some(PathBuf::from(val()?)),
            "--overlay" => a.overlay = Some(PathBuf::from(val()?)),
            "--snow-region" => a.snow_region = Some(val()?),
            "--block" => a.block = hex_u16(&val()?)?,
            "--at" => {
                let v = val()?;
                let p: Vec<&str> = v.split(',').collect();
                if p.len() < 2 {
                    return Err("--at takes X,Y or X,Y,Z".into());
                }
                a.at = (
                    num(p[0])?,
                    num(p[1])?,
                    p.get(2).map(|z| num(z)).transpose()?,
                );
            }
            "--heading" => a.heading_deg = num(&val()?)?,
            "--pitch" => a.pitch_deg = num(&val()?)?,
            "--time" => time = Some(num(&val()?)?),
            "--size" => {
                let v = val()?;
                let (w, h) = v.split_once('x').ok_or("--size takes WxH")?;
                a.size = (
                    w.parse().map_err(|_| "--size width")?,
                    h.parse().map_err(|_| "--size height")?,
                );
            }
            "--radius" => a.radius = val()?.parse().map_err(|_| "--radius")?,
            "--fov" => fov = Some(num(&val()?)?),
            "--exposure" => a.exposure = Some(num(&val()?)?),
            "--ev" => a.ev = num(&val()?)?,
            "--retail" => a.retail = true,
            "--no-bloom" => a.bloom = 0,
            "--bloom" => a.bloom = val()?.parse().map_err(|_| "--bloom")?,
            "--rain" => a.rain = true,
            "--storm" => a.storm = true,
            "--rained" => a.rained = val()?.parse().map_err(|_| "--rained")?,
            "--dried" => a.dried = val()?.parse().map_err(|_| "--dried")?,
            "--snow" => a.snow = true,
            "--blizzard" => a.blizzard = true,
            "--no-shadows" => a.no_shadows = true,
            "--shadow-distance" => a.shadow_distance = Some(num(&val()?)?),
            "--no-water" => a.no_water = true,
            "--water-detail" => {
                a.water_detail = val()?
                    .parse()
                    .map_err(|_| "--water-detail takes 0, 1 or 2".to_owned())?;
            }
            "--no-cover" => a.no_cover = true,
            "--no-surfaces" => a.surfaces = pyreal_engine::renderer::Surfaces::NONE,
            "--no-relief" => a.surfaces.relief = 0,
            "--relief" => {
                a.surfaces.relief = val()?
                    .parse()
                    .ok()
                    .filter(|l| *l <= pyreal_engine::renderer::RELIEF_HIGH)
                    .ok_or("--relief takes 0, 1, 2 or 3")?;
            }
            #[cfg(feature = "natural-edges")]
            "--corners" => {
                a.surfaces.corners = val()?.parse().map_err(|_| "--corners takes millimetres")?;
            }
            #[cfg(feature = "natural-edges")]
            "--corner-light" => a.surfaces.corner_outline = false,
            "--no-height-blend" => a.surfaces.height_blend = false,
            "--no-triplanar" => a.surfaces.triplanar = false,
            "--no-detail" => a.surfaces.detail = false,
            "--no-macro" => a.surfaces.macro_variation = false,
            "--smoothing" => a.smoothing = val()?.parse().map_err(|_| "--smoothing")?,
            "--land-shade" => {
                a.land_shade = Some(match val()?.as_str() {
                    "terrain" => (false, false),
                    "subtle" => (false, true),
                    "mesh" => (true, false),
                    _ => return Err("--land-shade terrain|subtle|mesh".into()),
                });
            }
            "--fog-density" => a.fog_density = Some(num(&val()?)?),
            "--no-distant" => a.surfaces.distant = false,
            "--cover-reach" => a.cover_reach = num(&val()?)?,
            "--light-reach" => a.light_reach = Some(num(&val()?)?),
            "--light-floor" => {
                let v = u32::from_str_radix(val()?.trim_start_matches("0x"), 16)
                    .map_err(|_| "--light-floor")?;
                let [_, r, g, b] = v.to_be_bytes();
                a.light_floor = Vec3::from([r, g, b].map(|c| f32::from(c) / 255.0));
            }
            "--no-lamps" => a.no_lamps = true,
            "--no-ao" => a.no_ao = true,
            "--clouds" => a.clouds = val()?.parse().map_err(|_| "--clouds")?,
            "--no-bounce" => a.no_bounce = true,
            "--no-lamp-rays" => a.no_lamp_rays = true,
            "--god-rays" => a.god_rays = val()?.parse().map_err(|_| "--god-rays")?,
            "--tone" => {
                a.tone = match val()?.as_str() {
                    "neutral" => ToneCurve::Neutral,
                    "aces" => ToneCurve::Aces,
                    "agx" => ToneCurve::Agx,
                    other => return Err(format!("--tone takes neutral, aces or agx, not {other}")),
                }
            }
            "--day-group" => a.group_given = Some(val()?.parse().map_err(|_| "--day-group")?),
            "--clock" => a.clock = Some(val()?.parse().map_err(|_| "--clock")?),
            "--frames" => a.frames = val()?.parse().map_err(|_| "--frames")?,
            "--fps" => {
                let fps = num(&val()?)?;
                if fps < 1.0 {
                    return Err("--fps takes frames a second, 1 or more".to_owned());
                }
                a.step = 1.0 / f64::from(fps);
            }
            "--warm" => a.warm = val()?.parse().map_err(|_| "--warm")?,
            "--out" => a.out = Some(PathBuf::from(val()?)),
            "--window" => a.window = true,
            "--clouds-over-frames" => a.clouds_over_frames = true,
            "--walk" => a.walk = true,
            "--no-cut" => a.no_cut = true,
            "--no-hiz" => a.no_hiz = true,
            "--no-high-res" => a.no_high_res = true,
            "--ground-coloring" => {
                a.tod_ground = match val()?.to_ascii_lowercase().as_str() {
                    "classic" => false,
                    "tod" | "throne-of-destiny" => true,
                    other => return Err(format!("--ground-coloring {other}: classic or tod")),
                }
            }
            "--lod-bias" => a.lod_bias = num(&val()?)?,
            "--lod-pixels" => a.lod_pixels = Some(num(&val()?)?),
            "--no-caster-cull" => a.no_caster_cull = true,
            "--one-at-a-time" => a.one_at_a_time = true,
            "--every-shadow-draw" => a.every_shadow_draw = true,
            "--particles-every-pixel" => a.particles_every_pixel = true,
            "--cards-from" => a.cards_from = Some(num(&val()?)?),
            "--far" => a.far = val()?.parse().map_err(|_| "--far")?,
            "--landmarks" => {
                use pyreal_engine::landmarks::Rule;
                a.landmarks = Some(match val()?.as_str() {
                    "off" => Rule::Off,
                    "landmarks" => Rule::Landmarks,
                    "buildings" => Rule::Buildings,
                    other => {
                        return Err(format!("--landmarks {other}: off, landmarks or buildings"))
                    }
                });
            }
            "--fog-end" => a.fog_end = Some(num(&val()?)?),
            "--flurries" => a.flurries = true,
            "--day-name" => a.day_name = Some(val()?),
            "--day-fog" => {
                let v = val()?;
                let parts: Vec<&str> = v.split(',').collect();
                let [near, far, colour] = parts[..] else {
                    return Err(format!("--day-fog {v}: NEAR,FAR,RRGGBB"));
                };
                let colour = u32::from_str_radix(colour.trim().trim_start_matches("0x"), 16)
                    .map_err(|e| format!("--day-fog {v}: {e}"))?;
                a.day_fog = Some((num(near)?, num(far)?, colour));
            }
            "--report" => apply_report(&mut a, &val()?)?,
            "--library" => library = Some(PathBuf::from(val()?)),
            "--name" => name = Some(val()?),
            "--objects" => a.objects.extend(objects(&val()?)?),
            "--police-box" => {
                let v = val()?;
                let (at, age) = v.split_once('@').ok_or("--police-box X,Y@SECONDS")?;
                let (x, y) = at.split_once(',').ok_or("--police-box X,Y@SECONDS")?;
                let (age, lasts) = age.split_once(',').unwrap_or((age, "308"));
                let n = |s: &str| s.parse::<f32>().map_err(|_| "--police-box X,Y@SECONDS");
                a.police_box = Some((n(x)?, n(y)?, n(age)?, n(lasts)?));
            }
            "--object" => a.bodies.push(bodies::object(&val()?)?),
            "--character" => a.bodies.push(bodies::character(&val()?)?),
            "--stance" => a.stance = Some(bodies::command(&val()?)?),
            "--motion" => a.motion = Some(bodies::command(&val()?)?),
            "--time-in-anim" => {
                a.time_in_anim = val()?.parse().map_err(|_| "--time-in-anim")?;
            }
            "--facing" => a.facing_deg = Some(num(&val()?)?),
            "--dress" => a.dress.push(bodies::dress(&val()?)?),
            "--wear" => a.worn.push(bodies::dress(&val()?)?),
            "--wake" => a.wake = bodies::wake(&val()?)?,
            "--translucency" => a.translucency = Some(num(&val()?)?),
            "--art-pack" => a.art_pack = Some(PathBuf::from(val()?)),
            "--base-pack" => a.base_pack = Some(PathBuf::from(val()?)),
            "--no-aa" => a.no_aa = true,
            "--no-particles" => a.no_particles = true,
            "--no-flames" => a.no_flames = true,
            "--no-webs" => a.no_webs = true,
            "--no-wear" => a.no_wear = true,
            "--ambience" => a.ambience = Some(PathBuf::from(val()?)),
            "--no-volumes" => a.no_volumes = true,
            "--effects" => {
                a.effects = Some(
                    pyreal_engine::effects::Method::parse(&val()?)
                        .ok_or("--effects original|enhanced|volumetric")?,
                );
            }
            "--diagnose" => {
                // A folder holding a `diagnose.txt` (`pyreal_engine::diagnose`), read before the device.
                let dir = PathBuf::from(val()?);
                let file = dir.join(pyreal_engine::diagnose::FILE);
                std::fs::read_to_string(&file)
                    .map_err(|e| format!("--diagnose: {}: {e}", file.display()))?;
                pyreal_engine::diagnose::read_in(&dir);
            }
            "--retail-portals" => a.retail_portals = true,
            "--retail-armor" => a.retail_armor = true,
            "--retail-spells" => a.retail_spells = true,
            "--body-intensity" => a.body_intensity = Some(num(&val()?)?),
            "--body-mark" => a.body_mark = val()?.parse().map_err(|_| "--body-mark")?,
            "--retail-beacons" => a.retail_beacons = true,
            "--retail-beams" => a.retail_beams = true,
            "--retail-falls" => a.retail_falls = true,
            "--retail-sky" => a.retail_sky = true,
            "--retail-rain" => a.retail_rain = true,
            "--retail-distances" => {
                a.retail_distances = true;
                (a.radius, a.far) = (RETAIL_FAR, RETAIL_FAR);
            }
            "--fall-model" => a.fall_models.push(PathBuf::from(val()?)),
            "--bake-falls" => a.bake_falls = Some(PathBuf::from(val()?)),
            "--bake-blocks" => {
                for b in val()?.split(',') {
                    let id = u16::from_str_radix(b.trim().trim_start_matches("0x"), 16)
                        .map_err(|_| format!("--bake-blocks: {b} is not a landblock"))?;
                    a.bake_blocks.push(((id >> 8) as u8, (id & 0xFF) as u8));
                }
            }
            "--retail-fountains" => a.retail_fountains = true,
            "--retail-magma" => a.retail_magma = true,
            "--no-wind" => a.no_wind = true,
            "--statics" => a.statics = true,
            "--studio" => a.studio = true,
            "--grey-studio" => {
                a.studio = true;
                a.grey_studio = true;
            }
            "--roles" => a.roles = true,
            "--stride" => {
                let v = val()?;
                let (x, y) = v.split_once(',').ok_or("--stride takes VX,VY")?;
                a.stride = Some((num(x)?, num(y)?));
            }
            "--turn" => a.turn = num(&val()?)?,
            "--advance" => a.advance = num(&val()?)?,
            "--orbit" => a.orbit = num(&val()?)?,
            "--eyes" => a.eyes = true,
            "--tunnel" => a.tunnel = Some(num(&val()?)?),
            "--preview" => a.preview = true,
            "--faces-async" => a.faces_async = true,
            "--evict-at" => a.evict_at = Some(val()?.parse().map_err(|_| "--evict-at")?),
            "--no-face-detail" => a.no_face_detail = true,
            "--no-weather" => a.no_weather = true,
            "--moon-phase" => {
                let v = val()?;
                let (r, l) = v.split_once(',').ok_or("--moon-phase takes REZ,ALB")?;
                a.moon_phase = Some((num(r)?, num(l)?));
            }
            "--exposure-trace" => a.exposure_trace = true,
            "--save-every" => a.save_every = val()?.parse().map_err(|_| "--save-every")?,
            "--no-appear" => a.no_appear = true,
            "--whole-shader" => a.whole_shader = true,
            "--date" => {
                let v = val()?;
                let mut it = v.splitn(3, '-');
                let mut part = || it.next().map(str::trim);
                let day = (|| {
                    Some((
                        part()?.parse().ok()?,
                        part()?.parse().ok()?,
                        part()?.parse().ok()?,
                    ))
                })();
                a.date = Some(day.ok_or(format!("--date {v}: not YYYY-MM-DD"))?);
            }
            "--set-time" => {
                let v = val()?;
                let (f, t) = v.split_once(':').ok_or("--set-time takes FRAME:TIME")?;
                a.set_time = Some((f.parse().map_err(|_| "--set-time")?, num(t)?));
            }
            "--change" => {
                let v = val()?;
                let mut it = v.splitn(3, ':');
                let mut next = || it.next().ok_or("--change takes SECONDS:WEATHER:GROUP");
                let at = next()?.parse().map_err(|_| "--change")?;
                let sent = downfall_of(next()?)?;
                a.changes
                    .push((at, sent, next()?.parse().map_err(|_| "--change")?));
            }
            "--day-speed" => a.day_speed = num(&val()?)?,
            "--oit" => a.oit = true,
            "--script" => {
                let v = val()?;
                let (id, at) = v.split_once('@').ok_or("--script takes SCRIPT@X,Y[,Z]")?;
                let p: Vec<f32> = at
                    .split(',')
                    .map(|x| x.trim().parse::<f32>().map_err(|e| format!("{x}: {e}")))
                    .collect::<Result<_, _>>()?;
                let place = match p.as_slice() {
                    [x, y] => (*x, *y, None),
                    [x, y, z] => (*x, *y, Some(*z)),
                    _ => return Err("--script takes SCRIPT@X,Y[,Z]".into()),
                };
                a.scripts.push((hex_u32(id)?, place));
            }
            "--body-script" => {
                let v = val()?;
                let (id, at) = v
                    .split_once('@')
                    .ok_or("--body-script takes SCRIPT@SECONDS")?;
                a.body_scripts.push((hex_u32(id)?, f64::from(num(at)?)));
            }
            "--upscaler" => {
                let v = val()?;
                a.upscaler = Some(pyreal_engine::temporal::Upscaler::named(&v).ok_or(format!(
                    "--upscaler takes metalfx, dlss, fsr, temporal, spatial or plain, not {v}"
                ))?);
            }
            "--render-scale" => a.render_scale = num(&val()?)?,
            "--budget" => a.budget = Some(f64::from(num(&val()?)?)),
            "--ui" => a.ui = Some(PathBuf::from(val()?)),
            "--ui-grounds" => a.ui_grounds = Some(PathBuf::from(val()?)),
            "--ui-layers" => a.ui_layers = Some(PathBuf::from(val()?)),
            "--ui-flat" => a.ui_flat = true,
            "--ui-finish-runs" => a.ui_finish_runs = val()?.parse().map_err(|e| format!("{e}"))?,
            "--select" => a.select = Some(pixel(&val()?)?),
            "--range-rings" => {
                let v = val()?;
                let (near, far) = v.split_once(',').unwrap_or((&v, "0"));
                a.range_rings = Some([num(near)?, num(far)?]);
            }
            "--waypoint" => {
                let v = val()?;
                let (deg, radius) = v.split_once(',').unwrap_or((&v, "1.6"));
                a.waypoint = Some((num(deg)?, num(radius)?));
            }
            "--nav" => a.nav = ground_points(&val()?)?,
            "--beacon" => a.beacon = ground_points(&val()?)?.first().copied(),
            "--beacon-spiral" => a.beacon_spiral = true,
            "--nav-guide" => a.nav_guide = ground_points(&val()?)?.first().copied(),
            "--nav-crumbs" => a.nav_crumbs = ground_points(&val()?)?,
            "--markers" => a.markers = ground_points(&val()?)?,
            "--nav-sink" => a.nav_sink = Some(num(&val()?)?),
            "--hover" => a.hover = Some(pixel(&val()?)?),
            "--tele" => a.tele = Some(pixel(&val()?)?),
            other => return Err(format!("unknown argument {other}")),
        }
    }
    if let (Some(lib), Some(name)) = (library, name) {
        let text = std::fs::read_to_string(&lib).map_err(|e| format!("{}: {e}", lib.display()))?;
        let mut lines = text.lines();
        let heading = lines
            .by_ref()
            .find(|l| l.split('|').next().map(str::trim) == Some(name.as_str()))
            .ok_or(format!("no place named {name}"))?;
        let wanted = heading.split('|').nth(2).map_or("", str::trim);
        let spec = if wanted == "doors" {
            text.lines()
                .find_map(|l| l.strip_prefix("@doors "))
                .unwrap_or("")
        } else {
            wanted
        };
        a.objects.extend(objects(spec)?);
        let report = lines
            .find(|l| l.starts_with("dereth report"))
            .ok_or(format!("{name} has no report line"))?;
        apply_report(&mut a, report)?;
    }
    // What the command line names wins over the report.
    a.time_given = time;
    if let Some(t) = time {
        a.time = t;
    }
    if let Some(f) = fov {
        a.fov_deg = f;
        a.hfov_deg = None;
    }
    if a.dat_dir.as_os_str().is_empty() {
        return Err("--dat-dir is required".into());
    }
    if a.out.is_none() && !a.window {
        return Err("give --out, --window or both".into());
    }
    Ok(a)
}

fn open_store(
    dir: &std::path::Path,
    later: Option<&std::path::Path>,
) -> Result<RetailDatStore, String> {
    if !pyreal_dat::holds_modern_dats(dir) {
        return match later {
            Some(later) => RetailDatStore::open_classic_with_modern(dir, later),
            None => RetailDatStore::open_classic_dir(dir),
        }
        .map_err(|e| format!("{}: {e}", dir.display()));
    }
    let store = RetailDatStore::open_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    // As the client opens it: whenever it is installed.
    store
        .grant_highres()
        .map_err(|e| format!("client_highres.dat in {}: {e}", dir.display()))?;
    Ok(store)
}

/// Everything a view needs once the dats are open.
struct View {
    store: Arc<RetailDatStore>,
    region: pyreal_engine::world::Region,
    camera: Camera,
    light: SkyLight,
}

/// The sky's light at `time`, in bytes for the client's own light (`--retail`).
fn sky_light(a: &Args, region: &pyreal_engine::world::Region, group: usize, time: f32) -> SkyLight {
    let light = if a.retail {
        SkyLight::at_retail(region, group, time)
    } else {
        SkyLight::at(region, group, time)
    };
    light.floored(a.light_floor)
}

fn view(a: &Args) -> Result<View, String> {
    let mut store = open_store(&a.dat_dir, a.later_dat_dir.as_deref())?;
    if let Some(dir) = &a.overlay {
        let overlay = pyreal_dat::overlay::OverlayDir::new(dir).map_err(|e| e.to_string())?;
        store = store
            .with_overlay(&overlay, None)
            .map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let store = Arc::new(store);
    let mut region =
        pyreal_world_data::landblock::load_region(&store).map_err(|e| e.to_string())?;
    if let Some(spec) = &a.snow_region {
        let types = if spec == "all" {
            pyreal_engine::snowed::land_types(&region)
        } else {
            spec.split(',')
                .map(|t| {
                    t.trim()
                        .parse::<u32>()
                        .map_err(|e| format!("--snow-region {t}: {e}"))
                })
                .collect::<Result<Vec<_>, _>>()?
        };
        pyreal_engine::snowed::lay_snow(&mut region, &types);
        println!(
            "snow region: types {types:?} laid with snow's ground, {:#010X} snowed",
            pyreal_engine::snowed::snowed_types(&region)
        );
    }
    let (x, y, z) = a.at;
    let z = match z {
        Some(z) => z,
        None => ground_height(&store, &region, a.block, x, y).unwrap_or(0.0) + 2.0,
    };
    let camera = Camera {
        position: Vec3::new(x, y, z),
        yaw: a.yaw.unwrap_or(-a.heading_deg.to_radians()),
        pitch: a.pitch_deg.to_radians(),
        fov_y: a.vertical_fov().to_radians(),
        near: 0.02,
        #[allow(clippy::cast_precision_loss)]
        far: (a.radius.max(a.far) as f32 + 0.5) * 192.0,
        cell: a.cell,
    };
    let (time, group) = match a.clock {
        Some(c) => {
            let (t, g) = pyreal_engine::sky::calendar(&region, c);
            (a.time_given.unwrap_or(t), a.group_given.unwrap_or(g))
        }
        None => (a.time, a.group_given.unwrap_or(0)),
    };
    if let Some(g) = region
        .sky_info
        .as_mut()
        .and_then(|sky| sky.day_groups.get_mut(group))
    {
        if let Some(name) = &a.day_name {
            g.day_name.clone_from(name);
        }
        if let Some((near, far, colour)) = a.day_fog {
            for t in &mut g.sky_time {
                t.min_world_fog = t.min_world_fog.min(near);
                t.max_world_fog = t.max_world_fog.min(far);
                // The full day's times, as a server whitening its snowy days' fog picks them.
                if t.dir_bright >= 0.7 {
                    t.world_fog_color = 0xFF00_0000 | colour;
                }
            }
        }
    }
    let mut light = sky_light(a, &region, group, time);
    if let Some(end) = a.fog_end {
        light.fog_end = end;
    }
    if a.studio {
        light.sun_dir = studio_sun(&camera);
        // Neutral: each light grey at its own brightness, so pictures keep their colours.
        let grey = |c: Vec3| Vec3::splat(c.dot(Vec3::new(0.2126, 0.7152, 0.0722)));
        light.sun = grey(light.sun);
        light.ambient = grey(light.ambient);
        light.sun_light = grey(light.sun_light);
        light.sky_light = grey(light.sky_light);
        light.fog = grey(light.fog);
        light.fog_start = 1.0e5;
        light.fog_end = 2.0e5;
    }
    println!(
        "camera {:#06X} {:.2}, yaw {:.3}, pitch {:.3}, vertical field of view {:.1} degrees",
        a.block,
        camera.position,
        camera.yaw,
        camera.pitch,
        camera.fov_y.to_degrees()
    );
    println!(
        "time {time:.3} of a {:.0} s day, day group {group} ({:?}): sun toward {:.2} at {:.2}, ambient {:.2}, fog {:.2} from {:.0} to {:.0} m",
        region.game_time.day_length, light.weather, light.sun_dir, light.sun, light.ambient, light.fog, light.fog_start, light.fog_end
    );
    Ok(View {
        store,
        region,
        camera,
        light,
    })
}

/// The loader, the bodies, and each body's own walk and scripts.
type Loaded = (AssetLoader, Vec<Body>, Vec<bodies::Pose>);

fn load(engine: &mut Engine, v: &View, a: &Args) -> Loaded {
    let t = Instant::now();
    if !a.no_particles {
        engine.particles.assets = Some(Arc::new(
            pyreal_world_data::anim_assets::DatAnimAssets::new(Arc::clone(&v.store)),
        ));
    }
    let opened = match (&a.art_pack, &a.base_pack) {
        (Some(path), Some(base)) => Some((
            path,
            pyreal_engine::pack::ArtPack::open_path(base)
                .and_then(|b| pyreal_engine::pack::EnginePack::open_over(path, Some(&b), false)),
        )),
        (Some(path), None) | (None, Some(path)) => {
            Some((path, pyreal_engine::pack::EnginePack::open(path)))
        }
        (None, None) => None,
    };
    let mut loader = match opened {
        Some((path, opened)) => match opened {
            Ok(pack) => {
                let p = &pack.pack;
                println!(
                    "art pack {} ({}), opened in {:.0} ms: {} models, {} materials, {} grounds, {} pictures, {} lights, {} swaying, {} moons, {} kinds of cover; {} problems",
                    p.name,
                    p.hash,
                    t.elapsed().as_secs_f64() * 1e3,
                    p.models.len(),
                    p.materials.len(),
                    p.grounds.len(),
                    p.images.len(),
                    p.lights.len(),
                    p.sways.len(),
                    p.moons.len(),
                    p.ground_cover.len(),
                    p.problems.len()
                );
                AssetLoader::with_pack(pack)
            }
            Err(e) => {
                println!("art pack {}: {e}; drawing the dats alone", path.display());
                AssetLoader::default()
            }
        },
        None => AssetLoader::default(),
    };
    if let Some(c) = a.cards_from {
        loader.cards_from = c;
    }
    loader.today = a.date.or_else(utc_date);
    loader.snowy_types = Some(pyreal_engine::weather::snowy_types(&v.region));
    let area = Area {
        center: a.block,
        radius: a.radius,
    };
    // One view drawn at once: faces are given their detail on the spot, unless asked to wait as
    // the game does.
    loader.faces_now = !a.faces_async;
    loader.polish = !a.retail;
    loader.round_rings = !a.retail;
    loader.lit_hearths = !a.retail;
    #[cfg(feature = "natural-edges")]
    loader.set_round_corners(a.surfaces.corners > 0);
    loader.retail_reach = a.retail_distances;
    engine.scene.hard_switches = a.retail_distances;
    if a.no_face_detail {
        pyreal_engine::face_detail::set_enabled(false);
    }
    if let Some(p) = loader.pack() {
        engine.fall_models.extend(p.fall_models());
    }
    for path in &a.fall_models {
        match std::fs::read(path)
            .ok()
            .and_then(|b| pyreal_engine::falls::FallModel::decode(&b))
        {
            Some(m) => engine.fall_models.push(m),
            None => eprintln!("{} is not a fall model", path.display()),
        }
    }
    if a.studio {
        studio_floor(engine, v.camera.position, a.grey_studio);
    } else {
        load_area_smoothed(engine, &mut loader, &v.store, &v.region, area, a.smoothing);
        if let Some((floor, subtle)) = a.land_shade {
            let at = (a.block, (a.at.0, a.at.1));
            let shade = &mut engine.renderer.land_shade;
            match passing::lay(shade, &v.store, &v.region, area, at, 150.0, (floor, subtle)) {
                Ok(n) => println!("land shade: {n} triangles"),
                Err(e) => eprintln!("land shade: {e}"),
            }
        }
    }
    if let (Some(out), Some(land)) = (&a.bake_falls, engine.land.as_ref()) {
        if let Ok(probe) = std::env::var("PYREAL_PROBE") {
            // x0,x1,y0,y1 in world vertices: each vertex's kind (W water, F fall, . land), height, level, inside.
            let v: Vec<i32> = probe.split(',').filter_map(|n| n.parse().ok()).collect();
            if let [x0, x1, y0, y1] = v[..] {
                for y in (y0..=y1).rev() {
                    let row: Vec<String> = (x0..=x1)
                        .map(|x| match land.index(x, y) {
                            Some(i) => format!(
                                "{}{:4.0}/{:4.0}/{:5.1}",
                                if land.is_water(i) {
                                    'W'
                                } else if land.is_fall(i) {
                                    'F'
                                } else {
                                    '.'
                                },
                                land.height[i],
                                land.level[i],
                                land.inside[i]
                            ),
                            None => "?".into(),
                        })
                        .collect();
                    println!("probe {y}: {}", row.join("  "));
                }
            }
        }
        if std::env::var_os("PYREAL_BRINKS").is_some() {
            let world =
                glam::Vec2::new(land.first.0 as f32, land.first.1 as f32) * 24.0 - land.origin;
            for b in &land.brinks {
                let pts: Vec<String> = b
                    .line
                    .iter()
                    .map(|p| {
                        format!(
                            "({:.2}, {:.2})",
                            (p.x + world.x) / 24.0,
                            (p.y + world.y) / 24.0
                        )
                    })
                    .collect();
                println!(
                    "brink level {:.0} drop {:.0}: {}",
                    b.level,
                    b.drop,
                    pts.join(" ")
                );
            }
        }
        // With no landblocks named: every one a fall of the loaded land starts in.
        let mut blocks = a.bake_blocks.clone();
        if blocks.is_empty() {
            let world =
                glam::Vec2::new(land.first.0 as f32, land.first.1 as f32) * 24.0 - land.origin;
            for b in &land.brinks {
                // Its line and the face under it, a few metres out.
                let steps = (b.length() / 6.0).ceil().max(1.0);
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                // a few steps, block numbers
                for k in 0..=steps as usize {
                    let (p, dir) = b.along(b.length() * k as f32 / steps);
                    for out in [0.0, 6.0] {
                        let at = ((p + dir * out + world) / 192.0).floor();
                        let id = (at.x as u8, at.y as u8);
                        if !blocks.contains(&id) {
                            blocks.push(id);
                        }
                    }
                }
            }
            blocks.sort_unstable();
            let names: Vec<String> = blocks
                .iter()
                .map(|(x, y)| format!("0x{x:02X}{y:02X}"))
                .collect();
            println!("landblocks {}", names.join(","));
        }
        let model = pyreal_engine::falls::FallModel::bake(land, &blocks);
        println!(
            "pieces: {} modelled, {} as the land's own falls are drawn",
            model.pieces(),
            pyreal_engine::falls::FallModel::bake_as_drawn(land, &blocks).pieces()
        );
        let columns: usize = model.sheets.iter().map(|s| s.columns.len()).sum();
        let bytes = model.encode();
        println!(
            "baked {} sheets, {columns} columns, {} bytes to {}",
            model.sheets.len(),
            bytes.len(),
            out.display()
        );
        for (k, s) in model.sheets.iter().enumerate() {
            let (a, b) = (&s.columns[0], &s.columns[s.columns.len() - 1]);
            let tops = s.columns.iter().map(|c| c.at.z);
            println!(
                "  sheet {k}: {} columns{} from ({:.1}, {:.1}) to ({:.1}, {:.1}), lips at {:.0} to {:.0} m",
                s.columns.len(),
                if s.churned { ", churned" } else { "" },
                a.at.x / 24.0,
                a.at.y / 24.0,
                b.at.x / 24.0,
                b.at.y / 24.0,
                tops.clone().fold(f32::MAX, f32::min),
                tops.fold(f32::MIN, f32::max),
            );
        }
        if let Err(e) = std::fs::write(out, bytes) {
            eprintln!("could not write {}: {e}", out.display());
        }
    }
    let heavens = pyreal_engine::heavens::Heavens::load(engine, &mut loader, &v.store, &v.region);
    let (cards, decks, other, pack_moons) = heavens.counts();
    let now = heavens.at(v.light.group, v.light.time, a.clock.unwrap_or(0.0));
    println!(
        "heavens: {cards} cards, {decks} decks, {other} other sky objects, {pack_moons} pack moons; now moons toward {:.2?}{}",
        now.moons.iter().map(|m| m.dir).collect::<Vec<_>>(),
        if now.deck.is_some() { " and a cloud deck" } else { "" }
    );
    engine.heavens = Some(heavens);
    let mut zones = loader
        .pack()
        .map(|p| p.pack.ambiences.clone())
        .unwrap_or_default();
    if let Some(file) = &a.ambience {
        // A file of `[[variant.ambience]]` tables, ahead of the pack's and in place of its own
        // of the same name.
        let text = std::fs::read_to_string(file).unwrap_or_default();
        match pyreal_assets::art_pack::ArtPackManifest::parse(&format!(
            "[pack]\nname = \"ambience\"\nformat = 1\n{text}"
        )) {
            Ok(m) => {
                zones.retain(|z| m.ambiences.iter().all(|a| a.name != z.name));
                zones.splice(0..0, m.ambiences);
            }
            Err(e) => {
                eprintln!("{}: {}", file.display(), e.0);
                std::process::exit(2);
            }
        };
    }
    if !zones.is_empty() {
        println!(
            "ambiences: {}",
            zones
                .iter()
                .map(|z| z.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    engine.set_ambiences(zones, &v.store);
    for (z, p) in engine.ambience.zones.iter().zip(&engine.ambience.places) {
        if !z.around.is_empty() {
            println!("ambience {}: {} places to hold round", z.name, p.len());
        }
    }
    if a.far > a.radius && !a.studio {
        // The finest far level reaches past the near square's corners.
        #[allow(clippy::cast_precision_loss)]
        let first = (a.radius as f32 + 0.5) * 192.0 * 1.5 + 384.0;
        let rule = a.landmarks.unwrap_or(if a.retail {
            pyreal_engine::landmarks::Rule::Off
        } else {
            pyreal_engine::landmarks::Rule::default()
        });
        load_far(
            engine,
            &mut loader,
            &v.store,
            &v.region,
            area,
            a.far,
            first,
            a.smoothing > 0,
            rule,
        );
        let rings = pyreal_engine::world::far_tree_rings(a.radius, a.far);
        let t = std::time::Instant::now();
        let n = load_far_trees(engine, &mut loader, &v.store, &v.region, area, rings, first);
        if n > 0 {
            println!(
                "far trees: {n} cards on {rings} blocks past the loaded ones, in {:.0} ms",
                t.elapsed().as_secs_f64() * 1e3
            );
        }
        // Short of the loaded land's edge the trees are their cards, as the client draws them.
        engine.renderer.card_edge =
            pyreal_engine::stream::card_edge(a.radius, a.far, loader.pack().is_some());
        let t = std::time::Instant::now();
        let n = pyreal_engine::world::load_far_landmarks(
            engine,
            &mut loader,
            &v.store,
            area,
            a.far,
            rule,
        );
        println!(
            "far landmarks: {n} placed ({rule:?}) out to {} blocks, in {:.0} ms",
            a.far,
            t.elapsed().as_secs_f64() * 1e3
        );
    }
    // The bodies asked for, then a library place's objects: setups stand as bodies (as they rest,
    // doing nothing), anything else as it rests.
    let mut specs: Vec<(bodies::Spec, Vec3, bool)> = Vec::new();
    // Bodies with no place stand in a row in front of the camera.
    let row = a.bodies.iter().filter(|b| b.at.is_none()).count();
    let (fwd, right) = {
        let f = v.camera.forward();
        let f = Vec3::new(f.x, f.y, 0.0).normalize_or(Vec3::Y);
        (f, Vec3::new(f.y, -f.x, 0.0))
    };
    let mut k = 0usize;
    for spec in &a.bodies {
        let at = match spec.at {
            Some((x, y, z)) => {
                let z = z.unwrap_or_else(|| {
                    ground_height(&v.store, &v.region, a.block, x, y).unwrap_or(0.0)
                });
                Vec3::new(x, y, z)
            }
            None => {
                #[allow(clippy::cast_precision_loss)]
                let side = (k as f32 - (row as f32 - 1.0) * 0.5) * 2.5;
                k += 1;
                let p = v.camera.position + fwd * 7.0 + right * side;
                Vec3::new(p.x, p.y, render_ground(v, a, p).unwrap_or(p.z - 2.0))
            }
        };
        // On the drawn ground, as the client stands a creature.
        let drawn = spec.at.is_none_or(|(_, _, z)| z.is_none());
        let z = engine
            .land
            .as_ref()
            .and_then(|l| l.drawn_height(at.truncate()));
        let at = match z {
            Some(z) if drawn => Vec3::new(at.x, at.y, z),
            _ => at,
        };
        let at = at + Vec3::Z * spec.pose.lift.unwrap_or(0.0);
        specs.push((spec.clone(), at, true));
    }
    // A library place's objects: setups stand as bodies, anything else as it rests.
    for &(setup, block, x, y, z) in &a.objects {
        let (bx, by) = (i32::from(block >> 8), i32::from(block & 0xFF));
        let z = z.unwrap_or_else(|| ground_height(&v.store, &v.region, block, x, y).unwrap_or(0.0));
        let at = area.block_origin(bx, by) + Vec3::new(x, y, z);
        if setup >> 24 == 0x02 && !a.statics {
            let spec = bodies::Spec {
                kind: bodies::Kind::Setup(setup, None),
                at: None,
                scale: 1.0,
                pose: bodies::Pose::default(),
            };
            specs.push((spec, at, false));
            continue;
        }
        let cell = engine.cells.cell_at(at + Vec3::Z * 0.5).unwrap_or(OUTSIDE);
        loader.place_object_in(
            engine,
            &v.store,
            DataId(setup),
            glam::Affine3A::from_translation(at),
            false,
            cell,
        );
    }
    if a.retail_sky && a.retail {
        let (bx, by) = (i32::from(a.block >> 8), i32::from(a.block & 0xFF));
        let sky = retail_sky::paint(&retail_sky::Sight {
            store: &v.store,
            region: &v.region,
            light: &v.light,
            camera: &v.camera,
            eye: v.camera.position - area.block_origin(bx, by),
            clock: a.clock.unwrap_or(0.0),
            rain: a.retail_rain,
            size: a.size,
        });
        match engine.materials.add_texture(&engine.gpu, &sky) {
            Ok(slot) => {
                engine.materials.pin_texture(slot);
                engine.renderer.backdrop = Some(slot);
            }
            Err(e) => eprintln!("retail sky: {e}"),
        }
    }
    if a.retail_rain {
        let eye = v.camera.position;
        let foot = Vec3::new(eye.x, eye.y, pyreal_engine::heavens::RETAIL_RAIN_FLOOR);
        let rain = pyreal_engine::heavens::retail_rain(&v.region, v.light.group, v.light.time);
        println!("retail rain: {rain:?}");
        for (id, over) in rain {
            if !over && a.retail_sky {
                continue;
            }
            // Drawn over everything: shrunk toward the eye, where it looks the same.
            let k = if over { RAIN_NEAR } else { 1.0 };
            let at = glam::Affine3A::from_scale_rotation_translation(
                Vec3::splat(k),
                glam::Quat::IDENTITY,
                eye + (foot - eye) * k,
            );
            loader.place_object(engine, &v.store, id, at, false);
        }
    }
    let mut made = Vec::new();
    let mut made_setups = Vec::new();
    let mut poses = Vec::new();
    let named = a.bodies.len();
    for (spec, at, asked) in specs {
        let to_eye = v.camera.position - at;
        let yaw = match spec.pose.facing.or(a.facing_deg) {
            _ if !asked => 0.0,
            Some(h) => -h.to_radians(),
            None => pyreal_primitives::num::math::atan2f(-to_eye.x, to_eye.y),
        };
        let q = glam::Quat::from_rotation_z(yaw)
            * glam::Quat::from_rotation_x(spec.pose.pitch.unwrap_or(0.0).to_radians());
        let mut frame = pyreal_primitives::Frame::new(
            pyreal_primitives::Vec3::new(at.x, at.y, at.z),
            pyreal_primitives::Quat {
                w: q.w,
                x: q.x,
                y: q.y,
                z: q.z,
            },
        );
        // A projectile is made facing along its flight.
        if let (Some(z), Some((x, y))) = (spec.pose.fall, spec.pose.stride.or(a.stride)) {
            pyreal_primitives::frame::set_vector_heading(
                &mut frame,
                pyreal_primitives::Vec3::new(x, y, z),
            );
        }
        let own = &spec.pose;
        let (stance, motion) = if asked {
            (own.stance.or(a.stance), own.motion.or(a.motion))
        } else {
            (None, None)
        };
        let pick = |mine: &[bodies::Dress], all: &[bodies::Dress]| -> Vec<bodies::Dress> {
            match () {
                () if !asked => Vec::new(),
                () if !mine.is_empty() => mine.to_vec(),
                () => all.to_vec(),
            }
        };
        let dress = pick(&own.dress, &a.dress);
        let worn = pick(&own.wear, &a.worn);
        match bodies::make(&v.store, &spec, frame, stance, motion, &dress, &worn) {
            Ok(mut b) => {
                if let Some(t) = own.translucency.or(a.translucency).filter(|_| asked) {
                    b.driver.set_described_translucency(t);
                }
                if let Some(s) = own.state.filter(|_| asked) {
                    // LIGHTING_ON_PS.
                    b.lit = s & 0x800 != 0;
                }
                if let Some(t) = own.fade.filter(|_| asked) {
                    b.driver.set_translucency(t);
                }
                // Drawn through the headless frames, the last one at the time asked for.
                #[allow(clippy::cast_precision_loss)]
                let lead = (a.frames.max(1) - 1) as f64 * a.step;
                bodies::run(&mut b, (own.time.unwrap_or(a.time_in_anim) - lead).max(0.0));
                made_setups.push(match spec.kind {
                    bodies::Kind::Setup(s, _) => Some(DataId(s)),
                    bodies::Kind::Character(_) => None,
                });
                made.push(b);
                let mut pose = if asked {
                    own.clone()
                } else {
                    bodies::Pose::default()
                };
                pose.stride = pose.stride.or(a.stride);
                pose.keep_height =
                    asked && (pose.lift.is_some() || spec.at.is_some_and(|(_, _, z)| z.is_some()));
                if asked {
                    pose.scripts.extend_from_slice(&a.body_scripts);
                }
                pose.eyes = asked && a.eyes;
                poses.push(pose);
            }
            Err(e) => println!("body: {e}"),
        }
    }
    for k in 0..made.len() {
        bodies::hold(&mut made, &poses, k);
    }
    for (b, pose) in made.iter_mut().zip(&poses) {
        bodies::show(b, pose, 0.0, !a.no_appear);
    }
    #[allow(clippy::cast_precision_loss)]
    let lead = (a.frames.max(1) - 1) as f64 * a.step;
    let ids: Vec<_> = poses
        .iter()
        .map(|p| (p.id, p.wake.unwrap_or(a.wake).led(lead)))
        .collect();
    bodies::place_all(
        engine,
        &mut loader,
        &v.store,
        &mut made,
        &ids,
        named,
        a.block,
    );
    // A character has no setup lamps; a creature's are placed each frame ([`bodies::gather`]).
    for (b, s) in made.iter_mut().zip(&made_setups) {
        if s.is_none() {
            b.setup = DataId(0);
        }
    }
    bodies::stand(engine, &made);
    for &(script, (x, y, z)) in &a.scripts {
        let z = z.unwrap_or_else(|| {
            ground_height(&v.store, &v.region, a.block, x, y).unwrap_or(0.0) + 1.0
        });
        let at = Vec3::new(x, y, z);
        let sprites = engine
            .particles
            .assets
            .as_deref()
            .map_or_else(Vec::new, |s| {
                pyreal_engine::particles::script_sprites(s, DataId(script))
            });
        for g in sprites {
            pyreal_engine::particles::prepare_sprite(engine, &mut loader, &v.store, g);
        }
        let cell = engine.cells.cell_at(at + Vec3::Z * 0.5).unwrap_or(OUTSIDE);
        let frame = pyreal_primitives::Frame::new(
            pyreal_primitives::Vec3::new(at.x, at.y, at.z),
            pyreal_primitives::Quat::IDENTITY,
        );
        if !engine.particles.play(DataId(script), frame, cell) {
            println!("script {script:#010X}: will not play");
        }
    }
    let _ = engine.upload();
    engine.gpu.wait();
    println!(
        "loaded {} blocks in {:.0} ms: {:?}",
        loader.stats.blocks,
        t.elapsed().as_secs_f64() * 1e3,
        loader.stats
    );
    (loader, made, poses)
}

/// The navigation marks asked for, as the client lays a route with the guide line and the
/// breadcrumb trail on at the usual thickness (horizon's `nav_marks`): the trail first, then the
/// route's rings joined, the first the point walked to next, then the guide line to it.
fn lay_nav(engine: &mut Engine, v: &View, a: &Args) {
    use pyreal_engine::renderer::{nav_glyph, NavMarkDraw};
    // horizon's `colour::nav` NEXT, AHEAD, BREADCRUMB and MARKER, packed 0xAABBGGRR.
    const NEXT: u32 = 0xFFD2_F22E;
    const AHEAD: u32 = 0xFFA6_B41F;
    const CRUMB: u32 = 0xFF70_B0D8;
    const MARKER: u32 = 0xFF9C_DCF4;
    let f = v.camera.forward();
    let fwd = Vec3::new(f.x, f.y, 0.0).normalize_or(Vec3::Y);
    let right = Vec3::new(fwd.y, -fwd.x, 0.0);
    let at = |(ahead, side): (f32, f32)| {
        let p = v.camera.position + fwd * ahead + right * side;
        if let Some(sink) = a.nav_sink {
            let z = render_ground(v, a, p).unwrap_or(p.z - 2.0) - sink;
            let p = Vec3::new(p.x, p.y, z);
            return engine.land.as_ref().map_or(p, |l| l.over_water(p));
        }
        let z = engine
            .land
            .as_ref()
            .and_then(|l| l.drawn_height(p.truncate()))
            .or_else(|| render_ground(v, a, p))
            .unwrap_or(p.z - 2.0);
        Vec3::new(p.x, p.y, z)
    };
    let mark =
        |p: Vec3, radius: f32, colour: u32, next: bool, joined: bool, trail: f32| NavMarkDraw {
            at: p,
            radius,
            colour,
            glyph: nav_glyph::POINT,
            heading: 0.0,
            next,
            joined,
            draped: false,
            along: 0.0,
            ring_weight: 1.0,
            trail_weight: trail,
        };
    let mut laid = Vec::new();
    for (i, &p) in a.nav_crumbs.iter().enumerate() {
        laid.push(mark(at(p), 0.0, CRUMB, false, i > 0, 0.8));
    }
    for (i, &p) in a.nav.iter().enumerate() {
        let (radius, colour) = if i == 0 { (1.2, NEXT) } else { (0.9, AHEAD) };
        laid.push(mark(at(p), radius, colour, i == 0, i > 0, 1.0));
    }
    if let (Some(from), Some(&to)) = (a.nav_guide, a.nav.first()) {
        laid.push(mark(at(from), 0.0, NEXT, false, false, 1.0));
        // Outdoors the client lays the guide on the land.
        laid.push(NavMarkDraw {
            draped: true,
            ..mark(at(to), 0.0, NEXT, false, true, 1.0)
        });
    }
    for &p in &a.markers {
        laid.push(mark(at(p), 0.9, MARKER, false, false, 1.0));
    }
    engine.renderer.nav.clear();
    for m in laid {
        if !engine.renderer.nav.push(m) {
            break;
        }
    }
}

/// The waypoint's beacon standing `ahead` of the camera and `side` right of it, metres, on the land
/// or its water there.
fn beacon_at(
    engine: &Engine,
    v: &View,
    a: &Args,
    (ahead, side): (f32, f32),
) -> Option<pyreal_engine::waypoint_beacon::WaypointBeacon> {
    use pyreal_engine::waypoint_beacon::{ground, height_on, WaypointBeacon};
    let f = v.camera.forward();
    let fwd = Vec3::new(f.x, f.y, 0.0).normalize_or(Vec3::Y);
    let p = (v.camera.position + fwd * ahead + Vec3::new(fwd.y, -fwd.x, 0.0) * side).truncate();
    let near = engine.land.as_ref().and_then(|l| height_on(l, p));
    let z = near.or_else(|| {
        let (block, x, y) = block_under(a, p)?;
        ground(&v.store, &v.region, block, x, y)
    })?;
    Some(WaypointBeacon {
        at: p.extend(z),
        shown: 1.0,
        spiral: a.beacon_spiral,
    })
}

/// The landblock under render-space point `p`, and the metres into it.
fn block_under(a: &Args, p: glam::Vec2) -> Option<(u16, f32, f32)> {
    let (cx, cy) = (i32::from(a.block >> 8), i32::from(a.block & 0xFF));
    let floor = pyreal_primitives::num::floor_to_i32;
    let (dx, dy) = (floor(p.x / 192.0), floor(p.y / 192.0));
    let block = u16::try_from(((cx + dx) << 8) | (cy + dy)).ok()?;
    #[allow(clippy::cast_precision_loss)]
    let (x, y) = (p.x - dx as f32 * 192.0, p.y - dy as f32 * 192.0);
    Some((block, x, y))
}

/// The ground's height under render-space point `p`, in the view's area.
fn render_ground(v: &View, a: &Args, p: Vec3) -> Option<f32> {
    let (block, x, y) = block_under(a, p.truncate())?;
    ground_height(&v.store, &v.region, block, x, y)
}

fn report(engine: &mut Engine, timings: &[(String, Vec<f64>)], spans: &[f64]) {
    let c = engine.scene.counts();
    let cull = engine.renderer.read_cull_stats(&engine.gpu);
    let w = &engine.renderer.weather;
    if w.falling() || w.cover > 0.0 || w.lie > 0.0 || !engine.renderer.trails.prints.is_empty() {
        println!(
            "weather: {:?}, falling {:.2} (rain {:.2}, snow {:.2}), snowy land {:.2}, fresh snow {:.2}, lying snow {:.2}; {} prints, {} in the trail map",
            w.wanted,
            w.precip,
            w.rain,
            w.snow,
            w.snow_share,
            w.cover,
            w.lie,
            engine.renderer.trails.prints.len(),
            engine.renderer.trails.drawn_count(),
        );
    }
    let vis = &engine.visibility;
    println!(
        "portal walk: eye in {}, {} of {} rooms seen, outside {}",
        vis.eye_cell
            .and_then(|s| engine.cells.cell(s))
            .map_or_else(|| "the outdoors".to_owned(), |c| format!("{:#010X}", c.id)),
        engine.cells.rooms_seen(vis),
        engine.cells.cells().len(),
        if vis.outside() { "seen" } else { "not seen" }
    );
    println!("pass timings (GPU, median ms):");
    if std::env::var(pyreal_machine_lock::ENV).as_deref() == Ok("heavy") {
        println!("  (shared with other heavy work: `cargo xtask lock --quiet -- ...` times alone)");
    }
    let mut total = 0.0;
    for (name, v) in timings {
        let mut s = v.clone();
        s.sort_by(f64::total_cmp);
        let m = s.get(s.len() / 2).copied().unwrap_or(0.0);
        total += m;
        // The fastest frame beside the median: the steadier figure when the machine is shared.
        let least = s.first().copied().unwrap_or(0.0);
        println!("  {name:<12} {m:>7.3}  least {least:>7.3}");
    }
    println!("  {:<12} {total:>7.3}", "total");
    let mut s = spans.to_vec();
    s.sort_by(f64::total_cmp);
    // The quickest frame: what the frame costs when nothing else has the device.
    println!(
        "  {:<12} {:>7.3}",
        "least",
        s.first().copied().unwrap_or(0.0)
    );
    println!(
        "  {:<12} {:>7.3}  least {:>7.3}  (first pass's start to last pass's end; the passes overlap)",
        "frame",
        s.get(s.len() / 2).copied().unwrap_or(0.0),
        s.first().copied().unwrap_or(0.0)
    );
    let e = engine.renderer.post.read_state(&engine.gpu);
    println!(
        "exposure {:.4} (target {:.4}), the frame's mean light {:.3e} scene units",
        e.exposure,
        e.target,
        pyreal_primitives::num::math::powf(2.0, e.mean_log2)
    );
    println!(
        "translucent draws, sorted far to near: {}",
        engine.renderer.sorted_draws
    );
    let kinds =
        |k: pyreal_engine::lamps::LampKind| engine.lamps.iter().filter(|l| l.kind == k).count();
    println!(
        "lamps: {} placed ({} authored, {} flames, {} the pack's, {} glows), {} lit this frame; {} instances in the rays' top level",
        engine.lamps.len(),
        kinds(pyreal_engine::lamps::LampKind::Authored),
        kinds(pyreal_engine::lamps::LampKind::Flame),
        kinds(pyreal_engine::lamps::LampKind::Pack),
        kinds(pyreal_engine::lamps::LampKind::Glow),
        engine.renderer.lamps_lit,
        engine.renderer.rays.instances
    );
    let (counts, _) = engine.renderer.read_clusters(&engine.gpu);
    println!(
        "light clusters: {} hold lamps, the fullest {}, {} of them more than 48, {} lamps listed in all",
        counts.iter().filter(|&&n| n > 0).count(),
        counts.iter().max().unwrap_or(&0),
        counts.iter().filter(|&&n| n > 48).count(),
        counts.iter().map(|&n| u64::from(n)).sum::<u64>()
    );
    if let Some(f) = &engine.far {
        let (nodes, tris) = f.drawn();
        println!("far terrain: {nodes} nodes, {tris} triangles");
    }
    if let Some(c) = &engine.renderer.cover {
        let counts = c.read_counts(&engine.gpu);
        let mut levels = [0u32; pyreal_engine::cover::LEVELS];
        let mut triangles = 0u64;
        for (kind, n) in c.kinds.iter().zip(&counts) {
            for l in 0..levels.len() {
                levels[l] += n[l];
                let per: u64 = kind.draws[l].iter().map(|d| u64::from(d.1 / 3)).sum();
                triangles += per * u64::from(n[l]);
            }
        }
        println!(
            "cover: {} kinds in {} draws; plants drawn {} (levels {:?}), {} triangles",
            c.kinds.len(),
            c.draws.len(),
            levels.iter().sum::<u32>(),
            levels,
            triangles
        );
        use pyreal_engine::cover::{clump_corners, FAR_BLADES, MIDDLE_BLADES, NEAR_BLADES};
        let clumps = c.read_clumps(&engine.gpu);
        let triangles: u64 = clumps
            .iter()
            .zip([NEAR_BLADES, MIDDLE_BLADES, FAR_BLADES])
            .map(|(&n, b)| u64::from(n) * u64::from(clump_corners(b) / 3))
            .sum();
        let [near, middle, far] = clumps;
        println!("grass: {near} near clumps, {middle} middle, {far} far, {triangles} triangles");
        let (flowers, stones) = c.read_scatter(&engine.gpu);
        println!("scatter: {flowers} flowers, {stones} stones");
    }
    if let Some(land) = &engine.land {
        let looks = pyreal_engine::water::default_looks();
        let bodies: Vec<String> = land
            .bodies
            .iter()
            .filter(|b| b.vertices > 1)
            .map(|b| {
                format!(
                    "{} ({} vertices, {:.0} m)",
                    looks.get(b.look).map_or("?", |l| l.name),
                    b.vertices,
                    b.reach
                )
            })
            .collect();
        let (patches, triangles) = engine.renderer.water.drawn();
        println!(
            "water: {patches} patches, {triangles} triangles; bodies {}",
            bodies.join(", ")
        );
    }
    println!(
        "instances {} total, {} visible ({} at a coarser level), {} hidden by the ground; buckets {}; meshes {}; triangles {} total, {} visible",
        c.instances,
        cull.visible_instances,
        cull.degraded,
        cull.occluded,
        c.buckets,
        c.meshes,
        c.triangles,
        cull.visible_triangles
    );
    println!(
        "materials {}; textures {} ({:.1} MiB); vertices {} ; indices {}; visible list {}",
        engine.materials.material_count(),
        engine.materials.texture_count(),
        mib(engine.materials.texture_bytes()),
        c.vertices_used,
        c.indices_used,
        c.visible_entries
    );
    let (draws, calls) = engine.renderer.object_draws;
    println!("object draws {draws} in {calls} calls");
    for (shader, needs, draws, triangles) in
        pyreal_engine::object_shaders::tally(&engine.scene, &engine.materials)
    {
        let effects: Vec<String> = needs.iter().map(|e| format!("{e:?}")).collect();
        println!(
            "object shader {shader:?}: {draws} draws, room for {triangles} triangles, needing {}",
            if effects.is_empty() {
                "nothing".to_owned()
            } else {
                effects.join(" ")
            }
        );
    }
    let pools: Vec<String> = engine
        .scene
        .pool_bytes()
        .iter()
        .map(|(n, b)| format!("{n} {:.0} MiB", mib(*b)))
        .collect();
    println!("pools: {}", pools.join(", "));
}

#[allow(clippy::cast_precision_loss)]
fn mib(b: u64) -> f64 {
    b as f64 / f64::from(1u32 << 20)
}

/// Why `gpu`'s device was lost, once it is.
type Lost = Arc<std::sync::OnceLock<String>>;

/// Keeps why `gpu`'s device is lost, for the frame loop to stop at.
fn watch_lost(gpu: &Gpu) -> Lost {
    let lost = Lost::default();
    gpu.device.set_device_lost_callback({
        let lost = Arc::clone(&lost);
        move |reason, message| {
            if reason == wgpu::DeviceLostReason::Unknown {
                let _ = lost.set(message);
            }
        }
    });
    lost
}

/// `why` the device was lost, and Direct3D's record of where it stopped.
fn lost_report(gpu: &Gpu, why: &str) -> String {
    let record = pyreal_engine::gpu::removal_report(&gpu.device)
        .unwrap_or_else(|| "no record of where it stopped".to_owned());
    format!("{why}\n{record}")
}

/// Adds `ENGINE_VIEW_PAD`'s (`COUNT:SIDE`) unused pictures to the texture table.
fn pad_textures(engine: &mut Engine) -> Result<(), String> {
    let pad = std::env::var("ENGINE_VIEW_PAD").unwrap_or_else(|_| "0:1".to_owned());
    let (count, side) = pad.split_once(':').ok_or("ENGINE_VIEW_PAD")?;
    let count: usize = count.parse().map_err(|_| "ENGINE_VIEW_PAD")?;
    let side: u32 = side.parse().map_err(|_| "ENGINE_VIEW_PAD")?;
    let mut pixels = pyreal_engine::asset::texture::TexturePixels::solid([255; 4]);
    (pixels.width, pixels.height) = (side, side);
    pixels.levels = vec![vec![200; side as usize * side as usize * 4]];
    for k in 0..count {
        let slot = engine
            .materials
            .add_texture(&engine.gpu, &pixels)
            .map_err(|e| e.to_string())?;
        engine.materials.pin_texture(slot);
        if k % 64 == 63 {
            engine.gpu.queue.submit([]);
            engine.gpu.wait();
        }
    }
    println!(
        "PAD added {count} of {side}: {} textures, {} MB",
        engine.materials.live_textures(),
        engine.materials.texture_bytes() >> 20
    );
    Ok(())
}

/// How much of the frame's GPU span no timed pass covers, ms.
fn uncovered(timings: &[pyreal_engine::graph::PassTiming]) -> f64 {
    let mut runs: Vec<(f64, f64)> = timings
        .iter()
        .filter(|t| t.ms > 0.0)
        .map(|t| (t.start_ms, t.start_ms + t.ms))
        .collect();
    runs.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (mut end, mut idle) = (0.0_f64, 0.0);
    for (from, to) in runs {
        idle += (from - end).max(0.0);
        end = end.max(to);
    }
    idle
}

fn headless(a: &Args) -> Result<(), String> {
    // A render is heavy work; a timing run is wrapped in a quiet hold, which this one then skips.
    let _lock = pyreal_machine_lock::acquire(pyreal_machine_lock::Mode::Heavy, "engine-view")
        .map_err(|e| e.to_string())?;
    let v = view(a)?;
    let gpu = Gpu::headless().map_err(|e| e.to_string())?;
    let lost = watch_lost(&gpu);
    println!("adapter: {}", gpu.adapter.get_info().name);
    let mut engine = Engine::new(
        gpu,
        PoolSizes::default(),
        wgpu::TextureFormat::Rgba8UnormSrgb,
    )
    .map_err(|e| e.to_string())?;
    apply_light(&mut engine, a);
    engine.renderer.weather.snowy_types = pyreal_engine::weather::snowy_types(&v.region);
    engine.renderer.weather.soft_types = pyreal_engine::weather::soft_types(&v.region);
    engine.renderer.weather.hard_types = pyreal_engine::weather::hard_types(&v.region);
    engine.renderer.weather.glowing_types = pyreal_engine::lava::glowing_types(&v.region);
    settle_weather(&mut engine, a);
    // Headless frames are a sixtieth of a second apart (`--fps`), whatever they take to draw.
    #[allow(clippy::cast_possible_truncation)]
    {
        engine.renderer.frame_seconds = Some(a.step as f32);
    }
    engine.renderer.clouds_over_frames = a.clouds_over_frames || a.window;
    engine.renderer.cut_ground = !a.no_cut;
    engine.renderer.only_object_shader = a
        .whole_shader
        .then_some(pyreal_engine::object_shaders::ObjectShader::Whole);
    engine.renderer.webs.on = !a.no_webs;
    engine.particles.smoke &= !a.no_volumes;
    if let Some(method) = a.effects {
        engine.set_effects(method);
        engine.particles.smoke &= method.enhanced();
    }
    engine.particles.portals &= !a.retail_portals;
    engine.particles.armour &= !a.retail_armor;
    engine.particles.spells &= !a.retail_spells;
    engine.particles.hoops &= !a.retail_spells;
    engine.particles.beacons &= !a.retail_beacons;
    engine.particles.fade_out = !a.no_appear;
    engine.particles.beams &= !a.retail_beams;
    engine.particles.falls &= !a.retail_falls;
    engine.renderer.fountains_on = !a.retail_fountains;
    engine.renderer.magma_on = !a.retail_magma;
    if a.no_wind {
        engine.renderer.foliage_wind = 0.0;
    }
    engine.renderer.hiz = !a.no_hiz;
    // Retail judged a level by its distance alone, however wide the view.
    engine.renderer.lod_bias = if a.retail_distances {
        let half = |deg: f32| pyreal_primitives::num::math::tanf(deg.to_radians() * 0.5);
        half(a.vertical_fov()) / half(pyreal_engine::renderer::DEGRADE_FOV_Y)
    } else {
        a.lod_bias
    };
    if let Some(px) = a.lod_pixels {
        engine.renderer.lod_pixels = px;
    }
    engine.renderer.caster_cull = !a.no_caster_cull;
    engine.renderer.bulk_draws &= !a.one_at_a_time;
    engine.renderer.skip_empty = !a.every_shadow_draw;
    engine.renderer.particles_lit_once = !a.particles_every_pixel;
    pyreal_engine::wear_patterns::set(&mut engine, !a.retail && !a.no_wear);
    if let Ok(spec) = std::env::var("PYREAL_WEATHERING") {
        engine.renderer.weathering[0] = load_weathering(&mut engine, &spec)?;
    }
    if let Ok(spec) = std::env::var("PYREAL_WEAR") {
        wear_strengths(&mut engine, &spec)?;
    }
    let (mut loader, mut bodies, poses) = load(&mut engine, &v, a);
    let statics = engine.lamps.len();
    lay_nav(&mut engine, &v, a);
    engine.renderer.beacon = a.beacon.and_then(|p| beacon_at(&engine, &v, a, p));
    engine.renderer.cover_reach = a.cover_reach;
    if let Some(path) = &a.ui {
        let view = load_ui(&engine, path, a.size)?;
        engine.renderer.ui = Some(pyreal_engine::temporal::Ui {
            view,
            gamma: false,
            backdrops: match &a.ui_grounds {
                Some(g) => load_grounds(g)?,
                None => Vec::new(),
            },
            below: None,
        });
    }
    let mut layers = None;
    if let Some(path) = &a.ui_layers {
        let mut overlay = pyreal_engine::overlay::Overlay::new(&engine.gpu);
        load_layers(&engine.gpu, &mut overlay, path, a.size)?;
        // The UI's own drawing, the device waited on each time: flat, then layered.
        if a.ui_finish_runs > 0 {
            for layered in [false, true] {
                let mut ms: Vec<f64> = (0..a.ui_finish_runs)
                    .map(|_| {
                        let t = Instant::now();
                        let _ = overlay.finish_layered(&engine.gpu, a.size, layered);
                        engine.gpu.wait();
                        t.elapsed().as_secs_f64() * 1000.0
                    })
                    .collect();
                ms.sort_by(f64::total_cmp);
                println!(
                    "ui finish ({}): median {:.3} ms, min {:.3} over {}",
                    if layered { "layered" } else { "flat" },
                    ms[ms.len() / 2],
                    ms[0],
                    ms.len()
                );
            }
        }
        let ui = overlay.finish_layered(&engine.gpu, a.size, !a.ui_flat);
        let rounds = ui.backdrops.iter().map(|b| b.round + 1).max().unwrap_or(0);
        println!(
            "ui layers: {} grounds in {rounds} rounds",
            ui.backdrops.len()
        );
        engine.renderer.ui = Some(ui);
        layers = Some(overlay);
    }
    let _layers = layers;
    pad_textures(&mut engine)?;
    let mut idle = Vec::new();
    let mut upload_ms = Vec::new();
    let mut streamed = std::collections::VecDeque::new();
    let begun = Instant::now();
    let mut timings: Vec<(String, Vec<f64>)> = Vec::new();
    let mut spans = Vec::new();
    let mut cpu = Vec::new();
    // Each frame's stepping of the bodies and its gathering of their particles, ms.
    let mut body_ms = [Vec::new(), Vec::new()];
    let mut pixels = Vec::new();
    let mut camera = v.camera;
    let mut light = v.light;
    let eyes = |bodies: &mut [Body], camera: &mut Camera, engine: &mut Engine| {
        let first = bodies.iter_mut().zip(&poses).find(|(_, p)| p.eyes);
        if let Some((b, _)) = first {
            b.fade = 1.0;
            let _ = b.update(&mut engine.scene);
            if let Some((at, yaw)) = bodies::eyes(b) {
                camera.position = at;
                camera.yaw = yaw;
            }
        }
    };
    if a.eyes {
        eyes(&mut bodies, &mut camera, &mut engine);
        println!("eyes: camera at {:?}", camera.position);
    }
    // Frames drawn before the first, the particles running and the bodies held.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let warm = (a.warm.max(0.0) / a.step).round() as usize;
    // Where each body was put: a swung one goes round it.
    let centres: Vec<pyreal_primitives::Vec3> = bodies.iter().map(|b| b.frame.origin).collect();
    let mut police_box = pyreal_engine::police_box::PoliceBox::default();
    for step in 0..warm + a.frames.max(1) {
        let frame = step.saturating_sub(warm);
        if step > 0 && frame == 0 {
            engine.renderer.clock += a.step;
        }
        if let Some((at, time)) = a.set_time.filter(|&(at, _)| at == frame && step >= warm) {
            light = sky_light(a, &v.region, light.group, time);
            println!("frame {at}: the time of day set to {time:.3}");
        }
        for &(at, sent, group) in &a.changes {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let due = warm + (at / a.step).round() as usize;
            if step == due {
                engine.renderer.weather.sends(sent);
                light = sky_light(a, &v.region, group, light.time);
            }
        }
        if a.day_speed != 0.0 {
            #[allow(clippy::cast_precision_loss)]
            let gone = frame as f64 * a.step * f64::from(a.day_speed);
            let day = f64::from(v.region.game_time.day_length.max(1.0));
            #[allow(clippy::cast_possible_truncation)]
            let time = (f64::from(v.light.time) + gone / day) as f32;
            light = sky_light(a, &v.region, light.group, time);
        }
        if frame > 0 {
            #[allow(clippy::cast_possible_truncation)]
            let step = a.step as f32;
            #[allow(clippy::cast_precision_loss)]
            let now = frame as f64 * a.step;
            for ((b, pose), centre) in bodies.iter_mut().zip(&poses).zip(&centres) {
                if let Some((radius, rate)) = pose.swing {
                    // Round its place, its length (its z) pointing out along the radius.
                    #[allow(clippy::cast_possible_truncation)]
                    let turn = rate.to_radians() * now as f32;
                    let q = glam::Quat::from_rotation_z(turn)
                        * glam::Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
                    let (sin, cos) = (
                        pyreal_primitives::num::math::sinf(turn),
                        pyreal_primitives::num::math::cosf(turn),
                    );
                    b.frame.origin = pyreal_primitives::Vec3::new(
                        centre.x + radius * cos,
                        centre.y + radius * sin,
                        centre.z,
                    );
                    b.frame.rotation = pyreal_primitives::Quat {
                        w: q.w,
                        x: q.x,
                        y: q.y,
                        z: q.z,
                    };
                }
                // A deleted object moves no more, nor one that has hit.
                let stride = pose.stride.filter(|_| {
                    pose.vanish.is_none_or(|v| now < v) && pose.hit.is_none_or(|h| now < h)
                });
                if let Some((x, y)) = stride {
                    b.frame.origin.x += x * step;
                    b.frame.origin.y += y * step;
                }
                if let (Some((x, y)), Some(z)) = (stride, pose.fall) {
                    // A projectile's flight, its path and heading the velocity's.
                    b.frame.origin.z += z * step;
                    pyreal_primitives::frame::set_vector_heading(
                        &mut b.frame,
                        pyreal_primitives::Vec3::new(x, y, z),
                    );
                    let o = b.frame.origin;
                    b.cell = bodies::cell_at(&engine, Vec3::new(o.x, o.y, o.z + 0.5), a.block);
                } else if stride.is_some() {
                    // On the drawn ground, as the client stands a walker; indoors or flying at its height.
                    let at = glam::Vec2::new(b.frame.origin.x, b.frame.origin.y);
                    let lift = pose.lift.unwrap_or(0.0);
                    let land = engine.land.as_ref().filter(|_| {
                        b.cell == OUTSIDE && (pose.lift.is_some() || !pose.keep_height)
                    });
                    if let Some(z) = land.and_then(|l| l.drawn_height(at)) {
                        b.frame.origin.z = z + lift;
                    }
                    // The room it has walked into, for its particles.
                    let o = b.frame.origin;
                    b.cell = bodies::cell_at(&engine, Vec3::new(o.x, o.y, o.z + 0.5), a.block);
                }
            }
            #[allow(clippy::cast_precision_loss)]
            let t = frame as f64 * a.step;
            for (b, pose) in bodies.iter_mut().zip(&poses) {
                for &(script, at) in &pose.scripts {
                    if at <= t && at > t - a.step {
                        let id = pyreal_primitives::DataId(script);
                        if let Some(i) = a.body_intensity {
                            b.driver.mark_next_script(a.body_mark);
                            b.driver.note_intensity(id, i);
                        }
                        let _ = b.driver.play_script_internal(id);
                    }
                }
                if pose.hit.is_some_and(|at| at <= t && at > t - a.step) {
                    bodies::hit(b, !a.no_appear);
                }
                bodies::show(b, pose, t, !a.no_appear);
            }
            let began = Instant::now();
            bodies::advance(
                &mut engine,
                &mut loader,
                &v.store,
                &mut bodies,
                &poses,
                a.step,
            );
            body_ms[0].push(began.elapsed().as_secs_f64() * 1e3);
            if a.eyes {
                eyes(&mut bodies, &mut camera, &mut engine);
            }
            engine.renderer.clock += a.step;
            camera.yaw -= a.turn.to_radians();
            camera.position += a.advance
                * glam::Vec3::new(
                    -pyreal_primitives::num::math::sinf(camera.yaw),
                    pyreal_primitives::num::math::cosf(camera.yaw),
                    0.0,
                );
            // Presentation only: where the camera stands, not anything the game computes.
            #[allow(clippy::disallowed_methods)]
            if let Some(b) = bodies.first().filter(|_| a.orbit != 0.0) {
                let o = b.frame.origin;
                let (sin, cos) = a.orbit.to_radians().sin_cos();
                let p = camera.position - glam::Vec3::new(o.x, o.y, camera.position.z);
                camera.position.x = o.x + p.x * cos - p.y * sin;
                camera.position.y = o.y + p.x * sin + p.y * cos;
                camera.yaw += a.orbit.to_radians();
            }
        }
        if frame == 1 {
            select(&mut engine, a, &bodies, &poses);
        }
        engine.renderer.range = a
            .range_rings
            .map(|radii| pyreal_engine::renderer::RangeRings {
                at: camera.position,
                radii,
                strength: 1.0,
            });
        if let (Some((deg, radius)), Some(b)) = (a.waypoint, bodies.first()) {
            let way = deg.to_radians();
            let (sin, cos) = (
                pyreal_primitives::num::math::sinf(way),
                pyreal_primitives::num::math::cosf(way),
            );
            engine.renderer.waypoint = Some(pyreal_engine::renderer::WaypointMark {
                at: glam::Vec3::new(b.frame.origin.x, b.frame.origin.y, b.frame.origin.z),
                radius,
                way: glam::Vec2::new(sin, cos),
                around: Some(b.object),
            });
        }
        let began = Instant::now();
        bodies::gather(
            &mut engine,
            &mut loader,
            &v.store,
            &bodies,
            statics,
            camera.position,
        );
        if let Some((x, y, age, lasts)) = a.police_box {
            let at = glam::Vec3::new(x, y, 0.0);
            let z = engine
                .land
                .as_ref()
                .and_then(|l| l.height_at(at.truncate()));
            #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
            let age = age - ((warm + a.frames.max(1) - 1 - step) as f64 * a.step) as f32;
            let stood = pyreal_engine::police_box::Stood {
                at: glam::Affine3A::from_translation(at.with_z(z.unwrap_or(0.0))),
                cell: OUTSIDE,
                number: 0,
                age,
                left: lasts - age,
            };
            engine.clearings.clear();
            police_box.draw(
                &mut engine,
                &mut loader,
                &v.store,
                Some(stood),
                camera.position,
            );
        }
        body_ms[1].push(began.elapsed().as_secs_f64() * 1e3);
        loader.tick_sparks(&mut engine, &v.store);
        if a.evict_at == Some(frame) && step >= warm {
            let gone = pyreal_engine::evict::evict(&mut engine, &mut loader, []);
            println!("frame {frame}: evicted {gone:?}");
        }
        if a.faces_async {
            loader.tick_faces(&mut engine, &v.store);
            for b in &bodies {
                for i in b.instances().iter().flatten() {
                    if let Some(mesh) = engine.scene.instance(*i).map(|x| x.mesh) {
                        loader.want_faces(&mut engine, &v.store, mesh);
                    }
                }
            }
            let _ = engine.upload();
        }
        // The output and its read-back as `render_to_rgba`, with the render call timed alone.
        let target = engine.gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("output"),
            size: wgpu::Extent3d {
                width: a.size.0,
                height: a.size.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: engine.renderer.output_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = target.create_view(&Default::default());
        // Pictures placed each frame, or all at frame 20 as behind a portal: the texture table's
        // group is made again.
        let placed = |name: &str| {
            std::env::var(name)
                .ok()
                .and_then(|v| v.parse::<usize>().ok())
        };
        let burst = placed("ENGINE_VIEW_BURST").filter(|_| step == 20);
        if let Some(count) = burst.or_else(|| placed("ENGINE_VIEW_STREAM")) {
            let solid = pyreal_engine::asset::texture::TexturePixels::solid([128; 4]);
            for _ in 0..count {
                if let Ok(slot) = engine.materials.add_texture(&engine.gpu, &solid) {
                    streamed.push_back(slot);
                }
            }
            // The table stays one size: the oldest make room.
            while burst.is_none() && streamed.len() > count * 8 {
                if let Some(slot) = streamed.pop_front() {
                    engine.materials.free_texture(slot);
                }
            }
            let began = Instant::now();
            let _ = engine.upload();
            upload_ms.push(began.elapsed().as_secs_f64() * 1e3);
        }
        let started = Instant::now();
        engine
            .render(&camera, &light, &view, a.size)
            .map_err(|e| e.to_string())?;
        cpu.push(started.elapsed().as_secs_f64() * 1e3);
        if step == 0 && engine.gpu.rays() {
            let r = &engine.renderer.rays;
            println!(
                "rays, first frame: {} triangles of new bottom levels built, {} instances in the top level, {} waiting",
                r.new_triangles, r.instances, r.waiting
            );
        }
        // Read before the pixels, whose read-back needs a device. The loss may only show a frame
        // after the one that hung, whose wait can pass.
        let waited = engine.gpu.device.poll(wgpu::PollType::wait_indefinitely());
        let why = lost
            .get()
            .cloned()
            .or_else(|| waited.err().map(|e| e.to_string()));
        if let Some(why) = why {
            let before = step.checked_sub(1).map_or_else(String::new, |p| {
                format!(" (frame {p} may be the one that hung)")
            });
            return Err(format!(
                "the graphics device was found lost at frame {step}{before}, {:.0} ms after it was begun: {}",
                started.elapsed().as_secs_f64() * 1e3,
                lost_report(&engine.gpu, &why)
            ));
        }
        let trace = std::env::var_os("ENGINE_VIEW_TRACE").is_some();
        if trace {
            println!(
                "frame {step}: {:.1} ms to finish",
                started.elapsed().as_secs_f64() * 1e3
            );
        }
        pixels = pyreal_engine::read_texture(&engine.gpu, &target, 4);
        if a.exposure_trace && step >= warm {
            let e = engine.renderer.post.read_state(&engine.gpu);
            println!(
                "trace {frame:4} exposure {:.4} target {:.4} mean {:.3e}",
                e.exposure,
                e.target,
                pyreal_primitives::num::math::powf(2.0, e.mean_log2)
            );
        }
        if let (Some(out), true) = (
            &a.out,
            step >= warm && a.save_every > 0 && frame % a.save_every.max(1) == 0,
        ) {
            write_png(
                &out.with_extension(format!("{frame:03}.png")),
                a.size,
                &pixels,
            )?;
        }
        for t in engine.renderer.collect_timings(&engine.gpu, true) {
            if trace && t.name == "clouds" {
                println!("frame {step}: clouds {:.3} ms", t.ms);
            }
            match timings.iter_mut().find(|(n, _)| n == t.name) {
                Some((_, list)) => list.push(t.ms),
                None => timings.push((t.name.to_owned(), vec![t.ms])),
            }
        }
        spans.push(engine.renderer.frame_span_ms());
        idle.push(uncovered(engine.renderer.timings()));
        if std::env::var_os("ENGINE_VIEW_PAD").is_some() {
            println!(
                "PADFRAME {step} {:.0} {:.3} {:.3} {:.3}",
                begun.elapsed().as_secs_f64() * 1e3,
                spans.last().copied().unwrap_or(0.0),
                cpu.last().copied().unwrap_or(0.0),
                upload_ms.last().copied().unwrap_or(0.0)
            );
        }
        // Past the time wgpu-hal still marks a new picture in every pass.
        if step == 0 && std::env::var_os("ENGINE_VIEW_PAD").is_some() {
            std::thread::sleep(std::time::Duration::from_millis(2500));
        }
    }
    report(&mut engine, &timings, &spans);
    for (name, list) in [
        ("span", &spans),
        ("uncovered", &idle),
        ("render call", &cpu),
        ("upload", &upload_ms),
    ] {
        let mut v = list.get(warm.max(1)..).unwrap_or(&[]).to_vec();
        v.sort_by(f64::total_cmp);
        if let (Some(least), Some(most)) = (v.first(), v.last()) {
            println!(
                "PAD {name}: median {:.3} p10 {:.3} p90 {:.3} least {least:.3} most {most:.3} over {}",
                v[v.len() / 2],
                v[v.len() / 10],
                v[v.len() * 9 / 10],
                v.len()
            );
        }
    }
    // The first frame loads and uploads the area; the rest are the steady cost.
    let mut steady = cpu.get(1..).unwrap_or(&[]).to_vec();
    steady.sort_by(f64::total_cmp);
    println!(
        "cpu frame (render call, ms): first {:.2}, median {:.3}, min {:.3}, max {:.3} over {}",
        cpu.first().copied().unwrap_or(0.0),
        steady.get(steady.len() / 2).copied().unwrap_or(0.0),
        steady.first().copied().unwrap_or(0.0),
        steady.last().copied().unwrap_or(0.0),
        steady.len()
    );
    let [stepped, gathered] = body_ms.map(|mut ms| {
        ms.sort_by(f64::total_cmp);
        (
            ms.get(ms.len() / 2).copied().unwrap_or(0.0),
            ms.last().copied().unwrap_or(0.0),
        )
    });
    println!(
        "bodies on the CPU, ms: stepped median {:.3}, max {:.3}; gathered median {:.3}, max {:.3}",
        stepped.0, stepped.1, gathered.0, gathered.1
    );
    println!(
        "particles: {} hosts, {} live, {} drawn in {} draws; {:.2} ms on the CPU",
        engine.particles.hosts.len(),
        engine.particles.live,
        engine.renderer.particles_drawn,
        engine.renderer.particle_draws,
        engine.particles.cpu_ms
    );
    // Each vapour body drawn: its kind, its balls and its share of the screen.
    #[allow(clippy::cast_precision_loss)] // a picture's size
    let view_proj = camera.view_projection(a.size.0 as f32 / a.size.1 as f32);
    let vapour: Vec<String> = engine
        .particles
        .puff_runs
        .iter()
        .map(|&run| {
            let balls = engine.particles.run_balls(run);
            let share =
                pyreal_engine::puffs::screen_share(&balls, camera.position, view_proj) * 100.0;
            let kind = engine.particles.run_kind(run);
            let name = pyreal_engine::puffs::KIND_NAMES
                .get(usize::from(kind))
                .unwrap_or(&"?");
            format!("{name} {} {share:.0}%", balls.len())
        })
        .collect();
    println!("vapour bodies: {} [{}]", vapour.len(), vapour.join(", "));
    // Each ball as a card of its own (`pyreal_engine::light_vapour`): the screens they fill.
    let cards: f32 = engine
        .particles
        .puff_runs
        .iter()
        .flat_map(|&run| engine.particles.run_balls(run))
        .map(|b| pyreal_engine::puffs::screen_share(&[b], camera.position, view_proj))
        .sum();
    println!("vapour cards: {cards:.2} screens");
    if let Some(land) = engine.land.as_ref() {
        let (sin, cos) = pyreal_primitives::num::math::sin_cosf(camera.yaw);
        let h = pyreal_engine::falls::heard(
            &land.brinks,
            &engine.loud_falls,
            camera.position,
            glam::Vec2::new(cos, sin),
        );
        println!(
            "falls heard: level {:.3}, near {:.3}, pan {:.2}; {} emitter falls",
            h.level,
            h.near,
            h.pan,
            engine.loud_falls.len()
        );
    }
    println!(
        "drawn at {}x{} for {}x{} by {:?}",
        engine.renderer.internal.0,
        engine.renderer.internal.1,
        a.size.0,
        a.size.1,
        engine.renderer.temporal.used
    );
    if let Ok(at) = std::env::var("ENGINE_VIEW_PIXEL") {
        let xy: Vec<u32> = at.split(',').filter_map(|v| v.parse().ok()).collect();
        if let (Some(t), [x, y]) = (engine.renderer.ids_texture(), xy.as_slice()) {
            let ids = pyreal_engine::read_texture(&engine.gpu, t, 4);
            let i = ((y * a.size.0 + x) * 4) as usize;
            println!(
                "pixel {x},{y}: material {} (ground's {})",
                // Without the ids target's marks (common.wgsl's ID_MATERIAL).
                u32::from_le_bytes([ids[i], ids[i + 1], ids[i + 2], ids[i + 3]]) & 0x3FFF_FFFF,
                engine.renderer.terrain_material
            );
            if let Some(nt) = engine.renderer.normal_texture() {
                let ns = pyreal_engine::read_texture(&engine.gpu, nt, 4);
                let h = |o: usize| {
                    let b = u16::from_le_bytes([ns[i + o], ns[i + o + 1]]);
                    let e = i32::from((b >> 10) & 31);
                    let m = f32::from(b & 1023);
                    let v = if e == 0 {
                        m / 1024.0 * 2f32.powi(-14)
                    } else {
                        (1.0 + m / 1024.0) * 2f32.powi(e - 15)
                    };
                    if b & 0x8000 != 0 {
                        -v
                    } else {
                        v
                    }
                };
                println!("  normal oct {} {}", h(0), h(2));
            }
            if let Some(dt) = engine.renderer.depth_texture() {
                let ds = pyreal_engine::read_texture(&engine.gpu, dt, 4);
                let d = f32::from_le_bytes([ds[i], ds[i + 1], ds[i + 2], ds[i + 3]]);
                #[allow(clippy::cast_precision_loss)]
                let (w, h) = (a.size.0 as f32, a.size.1 as f32);
                #[allow(clippy::cast_precision_loss)]
                let ndc = glam::Vec4::new(
                    (*x as f32 + 0.5) / w * 2.0 - 1.0,
                    1.0 - (*y as f32 + 0.5) / h * 2.0,
                    d,
                    1.0,
                );
                let inv = v.camera.view_projection(w / h).inverse();
                let p = inv * ndc;
                let p = p.truncate() / p.w;
                println!(
                    "  depth {d}, world {p:?}, water {:?}",
                    engine.land.as_ref().and_then(|l| l.water_at(p.truncate()))
                );
            }
        }
    }
    if !bodies.is_empty() {
        println!(
            "{} bodies, {:.2} s into their motion",
            bodies.len(),
            bodies.first().map_or(0.0, Body::clock)
        );
    }
    if a.roles {
        for (i, b) in bodies.iter().enumerate() {
            let o = b.frame.origin;
            println!("body {i} at [{:.2}, {:.2}, {:.2}]", o.x, o.y, o.z);
            for (k, p) in b.driver.part_array.parts.iter().enumerate() {
                let q = p.pos.origin;
                println!(
                    "  part {k} at [{:.2} {:.2} {:.2}] from it",
                    q.x - o.x,
                    q.y - o.y,
                    q.z - o.z
                );
            }
            for e in b.driver.particles.iter() {
                let id = pyreal_engine::particles::sprite_of(&e.info).0;
                let look = engine
                    .particles
                    .sprites
                    .get(&id)
                    .and_then(Option::as_ref)
                    .map(|s| pyreal_engine::particles::look_of(s, &e.info, true));
                println!(
                    "body {i} emitter (type {}, scale {:.2}) picture {id:#010X}: {} live, role {:?}, look {look:?}",
                    e.info.emitter_type,
                    e.info.start_scale,
                    e.live().count(),
                    engine.particles.role_now(e)
                );
                let (n, sum) = e.live().fold((0.0f32, glam::Vec3::ZERO), |(n, s), p| {
                    let q = p.frame.origin;
                    (n + 1.0, s + glam::Vec3::new(q.x, q.y, q.z))
                });
                if n > 0.0 {
                    println!("  its particles' mean place {:.2}", sum / n);
                }
            }
        }
    }
    if a.walk {
        let held = engine
            .cells
            .cell_at(v.camera.position)
            .and_then(|s| engine.cells.cell(s))
            .map_or_else(|| "no room".to_owned(), |c| format!("{:#010X}", c.id));
        println!("the eye's point is in {held}");
        for (slot, r) in engine.visibility.rects.iter().enumerate() {
            if pyreal_engine::cells::is_empty(r) {
                continue;
            }
            let name = u32::try_from(slot)
                .ok()
                .and_then(|s| engine.cells.cell(s))
                .map_or_else(|| "outside".to_owned(), |c| format!("{:#010X}", c.id));
            println!(
                "  seen {name}: [{:.3} {:.3} {:.3} {:.3}]",
                r[0], r[1], r[2], r[3]
            );
        }
    }
    if let Some(t) = a.tunnel {
        pixels = tunnel(&engine, a, t);
    }
    if a.preview {
        pixels = preview(&mut engine, &mut loader, &v.store, &bodies, &camera, a.size);
    }
    if let Some(out) = &a.out {
        write_png(out, a.size, &pixels)?;
        println!("wrote {}", out.display());
    }
    Ok(())
}

/// The studio's light: over the camera's left shoulder, 25 degrees above the floor, so relief
/// rakes across what faces the camera.
fn studio_sun(camera: &Camera) -> Vec3 {
    let f = camera.forward();
    let f = Vec3::new(f.x, f.y, 0.0).normalize_or(Vec3::Y);
    let left = Vec3::new(-f.y, f.x, 0.0);
    let (s, c) = pyreal_primitives::num::math::sin_cosf(25f32.to_radians());
    ((-f * 0.6 + left * 0.8).normalize() * c + Vec3::Z * s).normalize()
}

/// The studio's floor: a level grey square 80 m across at height 0 under the camera, one plain
/// material and no picture. `grey` walls it in with grey lit as the floor is, so no sky shows,
/// and lays a darker 1 m grid on it.
fn studio_floor(engine: &mut Engine, under: Vec3, grey: bool) {
    use pyreal_engine::asset::material::{MaterialRecord, NO_TEXTURE};
    const HALF: f32 = 40.0;
    let plain = |shade: f32| MaterialRecord {
        base_color: [shade, shade, shade, 1.0],
        textures: [NO_TEXTURE; 6],
        roughness: 0.9,
        ..MaterialRecord::default()
    };
    // Each quad's four corners, every one facing up so walls take the floor's light.
    let mut room = vec![[
        Vec3::new(-HALF, -HALF, 0.0),
        Vec3::new(HALF, -HALF, 0.0),
        Vec3::new(HALF, HALF, 0.0),
        Vec3::new(-HALF, HALF, 0.0),
    ]];
    let mut grid = Vec::new();
    if grey {
        let c = [
            (-1.0, -1.0),
            (1.0, -1.0),
            (1.0, 1.0),
            (-1.0, 1.0),
            (-1.0, -1.0),
        ];
        for w in c.windows(2) {
            let (a, b) = (
                Vec3::new(w[0].0 * HALF, w[0].1 * HALF, 0.0),
                Vec3::new(w[1].0 * HALF, w[1].1 * HALF, 0.0),
            );
            room.push([b, a, a + Vec3::Z * HALF, b + Vec3::Z * HALF]);
        }
        const REACH: f32 = 16.0;
        const LINE: f32 = 0.015;
        for k in -16..=16i8 {
            let at = f32::from(k);
            grid.push([
                Vec3::new(at - LINE, -REACH, 0.002),
                Vec3::new(at + LINE, -REACH, 0.002),
                Vec3::new(at + LINE, REACH, 0.002),
                Vec3::new(at - LINE, REACH, 0.002),
            ]);
            grid.push([
                Vec3::new(-REACH, at - LINE, 0.002),
                Vec3::new(REACH, at - LINE, 0.002),
                Vec3::new(REACH, at + LINE, 0.002),
                Vec3::new(-REACH, at + LINE, 0.002),
            ]);
        }
    }
    // The grid on whole metres.
    let at = if grey {
        Vec3::new(under.x.round(), under.y.round(), 0.0)
    } else {
        Vec3::new(under.x, under.y, 0.0)
    };
    studio_quads(engine, &room, plain(0.18), at, "the floor");
    if !grid.is_empty() {
        studio_quads(engine, &grid, plain(0.1), at, "the grid");
    }
}

/// Quads drawn in one plain material at `at`, each facing up.
fn studio_quads(
    engine: &mut Engine,
    quads: &[[Vec3; 4]],
    record: pyreal_engine::asset::material::MaterialRecord,
    at: Vec3,
    what: &str,
) {
    use pyreal_engine::asset::mesh::{MeshData, Sides, SubMesh, Vertex};
    use pyreal_engine::scene::{Instance, PipelineKind};
    let Ok(material) = engine.materials.add_material(record) else {
        println!("studio: no room for {what}'s material");
        return;
    };
    engine.materials.pin_material(material);
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    let mut radius = 0.0f32;
    for q in quads {
        let first = u32::try_from(vertices.len()).unwrap_or(0);
        for (p, uv) in q
            .iter()
            .zip([[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]])
        {
            radius = radius.max(p.length());
            vertices.push(Vertex {
                position: p.to_array(),
                normal: [0.0, 0.0, 1.0],
                uv,
                extra: [0, 0],
            });
        }
        indices.extend([0, 1, 2, 0, 2, 3].map(|i| first + i));
    }
    let count = u32::try_from(indices.len()).unwrap_or(0);
    let mesh = MeshData {
        vertices,
        indices,
        submeshes: vec![SubMesh {
            surface_index: 0,
            surface: None,
            sides: Sides::One,
            first_index: 0,
            index_count: count,
        }],
        center: [0.0; 3],
        radius,
    };
    let at = glam::Affine3A::from_translation(at);
    let placed = engine
        .scene
        .add_mesh(&engine.gpu, &mesh, |_| {
            Some((material, PipelineKind::Opaque))
        })
        .and_then(|m| {
            engine.scene.add_instance(Instance {
                mesh: m,
                transform: at,
                previous: at,
                object: 0,
                cell: OUTSIDE,
                sway: 0,
            })
        });
    if let Err(e) = placed {
        println!("studio: {what}: {e}");
    }
}

/// The bodies' parts drawn by the preview pass from `camera`, lit as character creation lights its
/// figure: one light from above, in front and to the left, over an ambient.
fn preview(
    engine: &mut Engine,
    loader: &mut AssetLoader,
    store: &RetailDatStore,
    bodies: &[Body],
    camera: &Camera,
    size: (u32, u32),
) -> Vec<u8> {
    use pyreal_engine::preview::{PreviewDraw, PreviewPass, PreviewView};
    let mut draws = Vec::new();
    for b in bodies {
        let setup = b.driver.part_array.setup.clone();
        for (k, p) in b.driver.part_array.parts.iter().enumerate() {
            if p.no_draw() || p.gfxobj_id.0 == 0 {
                continue;
            }
            let mut dress = pyreal_engine::world::Dress::of(p.surface_overrides.as_ref());
            dress.eyes = pyreal_engine::eye_glow::lights(store, setup.as_deref(), p.gfxobj_id);
            // As the creation screen dresses its figure: a part worn over the setup's own model
            // shaded inside it.
            let own = setup.as_ref().and_then(|s| s.parts.get(k)).copied();
            let mesh = pyreal_engine::asset::object::near_mesh(store, p.gfxobj_id)
                .and_then(|g| loader.mesh_worn(engine, store, g, own, &dress));
            if let Some(mesh) = mesh {
                draws.push(PreviewDraw::part(
                    mesh,
                    pyreal_engine::body::part_affine(&p.pos, p.gfxobj_scale),
                ));
            }
        }
    }
    // Their particles after the parts, as the client's preview spaces draw them.
    let (mut fire, mut lamps, mut crown) = (Vec::new(), Vec::new(), Vec::new());
    for b in bodies {
        for g in engine.particles.missing_sprites(&b.driver) {
            pyreal_engine::particles::prepare_sprite(engine, loader, store, g);
        }
        for g in engine.particles.missing_boxes(&b.driver) {
            pyreal_engine::particles::prepare_box(&mut engine.particles, store, g);
        }
        let made =
            pyreal_engine::preview::particles(&mut engine.particles, &b.driver, camera.position);
        draws.extend(made.draws);
        fire.extend(made.fire);
        lamps.extend(made.lamps);
        crown.extend(made.crown);
    }
    let _ = engine.upload();
    #[allow(clippy::cast_precision_loss)]
    let aspect = size.0 as f32 / size.1 as f32;
    let back = -camera.forward();
    let light_dir = (back + Vec3::Z * 0.6 - camera.right() * 0.4).normalize();
    let view = PreviewView {
        view_proj: glam::Mat4::perspective_rh(camera.fov_y, aspect, 0.05, 500.0) * camera.view(),
        light_dir,
        light: Vec3::splat(1.0),
        ambient: Vec3::splat(0.35),
        // As far into the clock as the bodies' scripts were run.
        time: 3.0,
        lamps,
    };
    let target = engine.gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("preview"),
        size: wgpu::Extent3d {
            width: size.0,
            height: size.1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: pyreal_engine::overlay::FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let mut pass = PreviewPass::new(&engine.gpu, &engine.materials);
    pass.draw(
        &engine.gpu,
        &engine.scene,
        &engine.materials,
        &view,
        &draws,
        &fire,
        &crown,
        &target,
    );
    println!(
        "preview: {} parts, {} flames, {} crown balls",
        draws.len(),
        fire.len(),
        crown.len()
    );
    pyreal_engine::read_texture(&engine.gpu, &target, 4)
}

/// Portal space `seconds` in, in the colour of the first placed portal as the engine drew it, by
/// the style `--diagnose` asks for.
fn tunnel(engine: &Engine, a: &Args, seconds: f32) -> Vec<u8> {
    use pyreal_engine::portal::{Leg, Palette, PortalFrame, PortalSpace};
    let colour = a.bodies.iter().find_map(|b| match b.kind {
        bodies::Kind::Setup(setup, _) => engine.particles.portal_colour(setup),
        bodies::Kind::Character(_) => None,
    });
    println!("tunnel colour {colour:?}");
    let target = engine.gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("tunnel"),
        size: wgpu::Extent3d {
            width: a.size.0,
            height: a.size.1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: engine.renderer.output_format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let view = target.create_view(&Default::default());
    let mut space = PortalSpace::new(&engine.gpu);
    // With `--save-every`, a clip: `--frames` moments from there on, the flight carried between them.
    let moments = if a.save_every > 0 { a.frames.max(1) } else { 1 };
    let mut pixels = Vec::new();
    for i in 0..moments {
        #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)] // a clip's seconds
        let t = seconds + (i as f64 * a.step) as f32;
        let f = PortalFrame {
            leg: Leg::Tunnel,
            phase: t,
            travelled: t,
            seed: 7,
            trip: 0,
            palette: colour.map_or(Palette::PORTAL, |c| Palette::PORTAL.toward(c)),
            from_world: false,
        };
        space.render(
            &engine.gpu,
            &f,
            None,
            None,
            &view,
            engine.renderer.output_format,
            a.size,
        );
        let saved = a.save_every > 0 && i % a.save_every.max(1) == 0;
        if saved || i + 1 == moments {
            pixels = pyreal_engine::read_texture(&engine.gpu, &target, 4);
        }
        if let (Some(out), true) = (&a.out, saved) {
            if let Err(e) = write_png(&out.with_extension(format!("{i:03}.png")), a.size, &pixels) {
                eprintln!("{e}");
            }
        }
    }
    pixels
}

/// The light's options: its calibration, exposure, bloom and tone curve.
/// Highlights the objects under `--select` and `--hover`, a body's with its target ring; a body
/// marked `hidden` is refused as the client's object-found handler refuses it.
fn select(engine: &mut Engine, a: &Args, bodies: &[Body], poses: &[bodies::Pose]) {
    let gpu = &engine.gpu;
    let hidden = |o: &u32| {
        bodies
            .iter()
            .zip(poses)
            .any(|(b, p)| b.object == *o && p.hidden)
    };
    let picked = |at: Option<(u32, u32)>| {
        at.and_then(|p| engine.renderer.pick(gpu, p))
            .filter(|o| !hidden(o))
    };
    let selected = picked(a.select);
    let hovered = picked(a.hover);
    let ring = selected.and_then(|o| {
        let b = bodies.iter().find(|b| b.object == o)?;
        let p = b.frame.origin;
        let r = b
            .driver
            .part_array
            .setup
            .as_ref()
            .map_or(0.6, |s| s.radius.max(0.3) * 1.15);
        Some((glam::Vec3::new(p.x, p.y, p.z), r))
    });
    println!("selected {selected:?} (ring {ring:?}), hovered {hovered:?}");
    engine.renderer.tele = a.tele.and_then(|p| {
        let hit = engine.renderer.pick_texel(gpu, p);
        println!("teleport aimed at {:?}, {:?} away", hit.point, hit.distance);
        Some(pyreal_engine::renderer::TeleMark { at: hit.point? })
    });
    engine.renderer.selection = pyreal_engine::renderer::Selection {
        selected,
        hovered,
        ring,
        ..pyreal_engine::renderer::Selection::default()
    };
}

/// The UI's see-through grounds from a file of `x y w h strength` lines, in output pixels.
fn load_grounds(path: &std::path::Path) -> Result<Vec<pyreal_engine::frost::Backdrop>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            let v: Vec<f32> = l
                .split_whitespace()
                .map(|n| n.parse::<f32>().map_err(|e| format!("{l}: {e}")))
                .collect::<Result<_, _>>()?;
            let [x, y, w, h, strength] = v[..] else {
                return Err(format!("{l}: not x y w h strength"));
            };
            Ok(pyreal_engine::frost::Backdrop {
                rect: [x, y, x + w, y + h],
                strength,
                round: 0,
            })
        })
        .collect()
}

/// The dungeons' stain from `PYREAL_WEATHERING` (`picture.png,strength,metres[,upright][,show]`):
/// the picture's red as the stain's darkness, with its mips, and the renderer's setting; `show`
/// paints it red for review.
fn load_weathering(engine: &mut Engine, spec: &str) -> Result<(u32, f32, f32, u32), String> {
    let parts: Vec<&str> = spec.split(',').collect();
    let [path, strength, metres, flags @ ..] = parts.as_slice() else {
        return Err(format!(
            "PYREAL_WEATHERING {spec}: picture,strength,metres[,upright][,show]"
        ));
    };
    let mut bits = 0;
    for f in flags {
        bits |= match *f {
            "upright" => 1,
            "show" => 2,
            _ => {
                return Err(format!(
                    "PYREAL_WEATHERING {spec}: {f} is not upright or show"
                ))
            }
        };
    }
    let number = |t: &str| t.trim().parse::<f32>().map_err(|e| format!("{t}: {e}"));
    let (rgba, (w, h)) = read_rgba(std::path::Path::new(path))?;
    let pixels = pyreal_engine::wear_patterns::pixels(w, h, rgba);
    let slot = engine
        .materials
        .add_texture(&engine.gpu, &pixels)
        .map_err(|e| e.to_string())?;
    engine.materials.pin_texture(slot);
    Ok((slot, number(strength)?, number(metres)?, bits))
}

/// Wear Patterns' stains as `PYREAL_WEAR` sets them, for review: `kind=strength[/metres]` for
/// any of `dungeon`, `inside`, `outside` and `roofs`, comma-separated, and `show` to paint every
/// stain red as deep as it would darken.
fn wear_strengths(engine: &mut Engine, spec: &str) -> Result<(), String> {
    const KINDS: [&str; 4] = ["dungeon", "inside", "outside", "roofs"];
    for item in spec.split(',').map(str::trim).filter(|i| !i.is_empty()) {
        if item == "show" {
            for row in &mut engine.renderer.weathering {
                row.3 |= 2;
            }
            continue;
        }
        let err = || format!("PYREAL_WEAR {item}: kind=strength[/metres], kind one of {KINDS:?}");
        let (kind, value) = item.split_once('=').ok_or_else(err)?;
        let k = KINDS.iter().position(|n| *n == kind).ok_or_else(err)?;
        let (strength, metres) = value
            .split_once('/')
            .map_or((value, None), |(s, m)| (s, Some(m)));
        let row = &mut engine.renderer.weathering[k];
        row.1 = strength.parse().map_err(|_| err())?;
        if let Some(m) = metres {
            row.2 = m.parse().map_err(|_| err())?;
        }
    }
    Ok(())
}

/// A PNG's straight RGBA pixels and its size.
fn read_rgba(path: &std::path::Path) -> Result<(Vec<u8>, (u32, u32)), String> {
    let file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut dec = png::Decoder::new(std::io::BufReader::new(file));
    dec.set_transformations(
        png::Transformations::EXPAND | png::Transformations::ALPHA | png::Transformations::STRIP_16,
    );
    let mut reader = dec.read_info().map_err(|e| e.to_string())?;
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).map_err(|e| e.to_string())?;
    let channels = info.line_size / info.width.max(1) as usize;
    let rgba = buf[..info.buffer_size()]
        .chunks_exact(channels)
        .flat_map(|c| match channels {
            2 => [c[0], c[0], c[0], c[1]],
            4 => [c[0], c[1], c[2], c[3]],
            _ => [c[0], c[1], c[2], 255],
        })
        .collect();
    Ok((rgba, (info.width, info.height)))
}

/// The UI's layers `path` lists (`layer FILE`, then its grounds, `ground x y w h strength
/// surface`) pushed into `overlay` in order, each layer as squares where it draws anything.
fn load_layers(
    gpu: &Gpu,
    overlay: &mut pyreal_engine::overlay::Overlay,
    path: &std::path::Path,
    size: (u32, u32),
) -> Result<(), String> {
    use pyreal_engine::overlay::{Blend, Sampling, Vertex};
    const TILE: u32 = 32;
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let dir = path.parent().unwrap_or(std::path::Path::new("."));
    let mut layers: Vec<(PathBuf, Vec<[f32; 6]>)> = Vec::new();
    for l in text.lines() {
        let mut w = l.split_whitespace();
        match w.next() {
            Some("layer") => {
                let name = w.next().ok_or_else(|| format!("{l}: no file"))?;
                layers.push((dir.join(name), Vec::new()));
            }
            Some("ground") => {
                let v: Vec<f32> = w
                    .map(|n| n.parse::<f32>().map_err(|e| format!("{l}: {e}")))
                    .collect::<Result<_, _>>()?;
                let g: [f32; 6] = v[..].try_into().map_err(|_| format!("{l}: not a ground"))?;
                layers
                    .last_mut()
                    .ok_or_else(|| format!("{l}: a ground before any layer"))?
                    .1
                    .push(g);
            }
            _ => {}
        }
    }
    overlay.begin();
    #[allow(clippy::cast_precision_loss)]
    let (w, h) = (size.0 as f32, size.1 as f32);
    for (key, (file, grounds)) in layers.iter().enumerate() {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        for g in grounds {
            let px = |v: f32| v.max(0.0).round() as u32;
            overlay.push_backdrop((px(g[0]), px(g[1]), px(g[2]), px(g[3])), g[4], g[5] as u32);
        }
        let (rgba, dims) = read_rgba(file)?;
        if dims != size {
            return Err(format!(
                "{} is {}x{}, the output {}x{}",
                file.display(),
                dims.0,
                dims.1,
                size.0,
                size.1
            ));
        }
        let key = key as u64 + 1;
        overlay.upload(gpu, key, size.0, size.1, std::slice::from_ref(&rgba));
        let mut vertices = Vec::new();
        for ty in 0..size.1.div_ceil(TILE) {
            for tx in 0..size.0.div_ceil(TILE) {
                let (x0, y0) = (tx * TILE, ty * TILE);
                let (x1, y1) = ((x0 + TILE).min(size.0), (y0 + TILE).min(size.1));
                let any = (y0..y1)
                    .any(|y| (x0..x1).any(|x| rgba[((y * size.0 + x) * 4 + 3) as usize] > 0));
                if !any {
                    continue;
                }
                #[allow(clippy::cast_precision_loss)]
                let corner = |x: u32, y: u32| Vertex {
                    position: [x as f32 / w * 2.0 - 1.0, 1.0 - y as f32 / h * 2.0, 0.0],
                    colour: 0xFFFF_FFFF,
                    uv: [x as f32 / w, y as f32 / h],
                    grey: 0.0,
                };
                let (a, b, c, d) = (
                    corner(x0, y0),
                    corner(x1, y0),
                    corner(x1, y1),
                    corner(x0, y1),
                );
                vertices.extend_from_slice(&[a, b, c, a, c, d]);
            }
        }
        let point = Sampling {
            point: true,
            ..Sampling::default()
        };
        overlay.push(key, Blend::Image, point, &vertices, None);
    }
    Ok(())
}

/// A PNG as the UI's picture, the output's size, premultiplied as it is laid over.
fn load_ui(
    engine: &Engine,
    path: &std::path::Path,
    size: (u32, u32),
) -> Result<wgpu::TextureView, String> {
    let file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut dec = png::Decoder::new(std::io::BufReader::new(file));
    dec.set_transformations(
        png::Transformations::EXPAND | png::Transformations::ALPHA | png::Transformations::STRIP_16,
    );
    let mut reader = dec.read_info().map_err(|e| e.to_string())?;
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).map_err(|e| e.to_string())?;
    if (info.width, info.height) != size {
        return Err(format!(
            "--ui is {}x{}, the output {}x{}",
            info.width, info.height, size.0, size.1
        ));
    }
    let channels = info.line_size / info.width.max(1) as usize;
    let mut rgba: Vec<u8> = buf[..info.buffer_size()]
        .chunks_exact(channels)
        .flat_map(|c| match channels {
            2 => [c[0], c[0], c[0], c[1]],
            4 => [c[0], c[1], c[2], c[3]],
            _ => [c[0], c[1], c[2], 255],
        })
        .collect();
    // Premultiplied, in the picture's own (sRGB) encoding; the view decodes it.
    for p in rgba.as_chunks_mut::<4>().0 {
        let a = u16::from(p[3]);
        for c in &mut p[..3] {
            *c = u8::try_from(u16::from(*c) * a / 255).unwrap_or(255);
        }
    }
    let t = engine.gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("ui"),
        size: wgpu::Extent3d {
            width: size.0,
            height: size.1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    engine.gpu.queue.write_texture(
        t.as_image_copy(),
        &rgba,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(size.0 * 4),
            rows_per_image: Some(size.1),
        },
        t.size(),
    );
    Ok(t.create_view(&Default::default()))
}

fn apply_light(engine: &mut Engine, a: &Args) {
    engine.flames.on = !a.no_flames
        && a.effects
            .is_none_or(pyreal_engine::effects::Method::enhanced);
    let r = &mut engine.renderer;
    r.calibration = if a.retail {
        Calibration::Retail
    } else {
        Calibration::Physical
    };
    r.exposure = a
        .exposure
        .map_or(Exposure::Auto { compensation: a.ev }, Exposure::Manual);
    r.bloom = pyreal_engine::post::bloom_strength(a.bloom);
    if a.rain || a.storm {
        r.weather.falls(pyreal_engine::weather::Fall::Rain, a.storm);
    }
    if a.snow || a.blizzard {
        // The day's own weather: snow over snowy land, rain elsewhere.
        r.weather
            .falls(pyreal_engine::weather::Fall::ByLand, a.blizzard);
    }
    if a.flurries {
        r.weather.sends(pyreal_engine::weather::Downfall {
            amount: pyreal_engine::weather::FLURRIES,
            ..pyreal_engine::weather::Downfall::of(pyreal_engine::weather::Fall::ByLand, false)
        });
    }
    if a.no_weather {
        r.weather.on = false;
    }
    if let Some((rez, alb)) = a.moon_phase {
        use pyreal_engine::heavens::{ALBAREL, REZAREL};
        r.atmosphere.moon_phases = [(REZAREL, rez), (ALBAREL, alb)];
    }
    r.shadows = !a.no_shadows;
    if let Some(k) = a.light_reach {
        r.lamp_reach = pyreal_engine::lamps::LAMP_DISTANCE * k;
    }
    if let Some(d) = a.shadow_distance {
        r.shadow_distance = d;
    }
    r.water_on = !a.no_water && !a.studio;
    r.water.finest = pyreal_engine::water::finest_level(a.water_detail);
    r.cover_on = !a.no_cover;
    r.surfaces = a.surfaces;
    if let Some(d) = a.fog_density {
        r.atmosphere.fog_density = d;
    }
    r.lamps = !a.no_lamps;
    r.ambient_occlusion = !a.no_ao;
    r.atmosphere.cloud_detail = a.clouds.min(3);
    r.bounce = !a.no_bounce;
    r.lamp_rays = !a.no_lamp_rays;
    r.air.level = a.god_rays.min(3);
    r.tone = a.tone;
    r.anti_aliasing = !a.no_aa;
    r.oit = a.oit;
    if let Some(u) = a.upscaler {
        r.upscaler = u;
    }
    r.render_scale = a.render_scale;
    r.dynamic = a
        .budget
        .map(pyreal_engine::temporal::DynamicResolution::new);
    if let Some(c) = a.clock {
        r.clock = c;
    }
}

/// The weather `--change` names.
fn downfall_of(name: &str) -> Result<pyreal_engine::weather::Downfall, String> {
    use pyreal_engine::weather::{Downfall, Fall, FLURRIES};
    Ok(match name {
        "clear" => Downfall::of(Fall::Nothing, false),
        "rain" => Downfall::of(Fall::Rain, false),
        "storm" => Downfall::of(Fall::Rain, true),
        "snow" => Downfall::of(Fall::Snow, false),
        "blizzard" => Downfall {
            lightning: false,
            ..Downfall::of(Fall::Snow, true)
        },
        "flurries" => Downfall {
            amount: FLURRIES,
            ..Downfall::of(Fall::Snow, false)
        },
        _ => return Err(format!("--change: no weather {name}")),
    })
}

/// The weather run a second a step up to the first frame: dry, then `--rained` seconds of what
/// the day sends, then `--dried` seconds of nothing.
fn settle_weather(engine: &mut Engine, a: &Args) {
    if a.rained <= 0.0 && a.dried <= 0.0 {
        return;
    }
    let end = engine.renderer.clock;
    let w = &mut engine.renderer.weather;
    let sent = pyreal_engine::weather::Downfall {
        fall: w.wanted,
        storm: w.storm,
        amount: w.amount,
        lightning: w.lightning,
    };
    let mut t = end - a.rained.max(0.0) - a.dried.max(0.0);
    w.falls(pyreal_engine::weather::Fall::Nothing, false);
    w.step(t, glam::Vec3::ZERO);
    for (seconds, fall) in [
        (a.rained, sent.fall),
        (a.dried, pyreal_engine::weather::Fall::Nothing),
    ] {
        if seconds <= 0.0 {
            continue;
        }
        w.sends(pyreal_engine::weather::Downfall { fall, ..sent });
        let until = t + seconds;
        while t < until {
            t = (t + 1.0).min(until);
            w.step(t, glam::Vec3::ZERO);
        }
    }
    println!(
        "weather: {:.0} s of rain, {:.0} s dry; ground wet {:.2}, puddles {:.2}",
        a.rained, a.dried, w.wet, w.puddles
    );
}

fn write_png(path: &std::path::Path, (w, h): (u32, u32), rgba: &[u8]) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(rgba).map_err(|e| e.to_string())
}

mod window {
    //! The window: a surface the engine draws to each frame, and a free camera.

    use super::{
        bodies, load, lost_report, report, view, watch_lost, Arc, Args, Body, Instant, Lost,
    };
    use pyreal_engine::{Engine, Gpu, PoolSizes};
    use winit::application::ApplicationHandler;
    use winit::event::{DeviceEvent, ElementState, MouseButton, WindowEvent};
    use winit::event_loop::{ActiveEventLoop, EventLoop};
    use winit::keyboard::{KeyCode, PhysicalKey};
    use winit::window::{Window, WindowId};

    struct Running {
        window: Arc<Window>,
        surface: wgpu::Surface<'static>,
        config: wgpu::SurfaceConfiguration,
        engine: Engine,
        lost: Lost,
        loader: super::AssetLoader,
        view: super::View,
        bodies: Vec<Body>,
        poses: Vec<bodies::Pose>,
        /// The lamps that stand still, before the bodies'.
        statics: usize,
        held: Vec<KeyCode>,
        looking: bool,
        last: Instant,
        printed: Instant,
        timings: Vec<(String, Vec<f64>)>,
        /// Where the cursor is, window pixels.
        cursor: (f64, f64),
    }

    pub struct App {
        pub args: Args,
        running: Option<Running>,
        pub error: Option<String>,
    }

    impl App {
        pub fn new(args: Args) -> Self {
            Self {
                args,
                running: None,
                error: None,
            }
        }

        fn start(&mut self, el: &ActiveEventLoop) -> Result<Running, String> {
            let a = &self.args;
            let attrs = Window::default_attributes()
                .with_title("engine-view")
                .with_inner_size(winit::dpi::LogicalSize::new(a.size.0, a.size.1));
            let window = Arc::new(el.create_window(attrs).map_err(|e| e.to_string())?);
            let instance = wgpu::Instance::new(
                wgpu::InstanceDescriptor::new_without_display_handle_from_env(),
            );
            let surface = instance
                .create_surface(window.clone())
                .map_err(|e| e.to_string())?;
            let gpu = Gpu::new(instance, Some(&surface)).map_err(|e| e.to_string())?;
            let lost = watch_lost(&gpu);
            let caps = surface.get_capabilities(&gpu.adapter);
            let format = caps
                .formats
                .iter()
                .copied()
                .find(wgpu::TextureFormat::has_srgb_suffix)
                .unwrap_or(wgpu::TextureFormat::Bgra8UnormSrgb);
            let size = window.inner_size();
            let config = wgpu::SurfaceConfiguration {
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                format,
                width: size.width.max(1),
                height: size.height.max(1),
                present_mode: wgpu::PresentMode::AutoVsync,
                desired_maximum_frame_latency: 2,
                alpha_mode: caps
                    .alpha_modes
                    .first()
                    .copied()
                    .unwrap_or(wgpu::CompositeAlphaMode::Auto),
                view_formats: vec![],
                color_space: wgpu::SurfaceColorSpace::Auto,
            };
            surface.configure(&gpu.device, &config);
            let mut engine =
                Engine::new(gpu, PoolSizes::default(), format).map_err(|e| e.to_string())?;
            super::apply_light(&mut engine, a);
            let v = view(a)?;
            engine.renderer.weather.snowy_types = pyreal_engine::weather::snowy_types(&v.region);
            engine.renderer.weather.soft_types = pyreal_engine::weather::soft_types(&v.region);
            engine.renderer.weather.hard_types = pyreal_engine::weather::hard_types(&v.region);
            engine.renderer.weather.glowing_types = pyreal_engine::lava::glowing_types(&v.region);
            let (loader, bodies, poses) = load(&mut engine, &v, a);
            let statics = engine.lamps.len();
            Ok(Running {
                window,
                surface,
                config,
                engine,
                lost,
                loader,
                view: v,
                bodies,
                poses,
                statics,
                held: Vec::new(),
                looking: false,
                last: Instant::now(),
                printed: Instant::now(),
                timings: Vec::new(),
                cursor: (0.0, 0.0),
            })
        }
    }

    impl Running {
        /// Selects the object under the cursor (a body with its target ring), or nothing.
        fn select(&mut self) {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let at = (self.cursor.0.max(0.0) as u32, self.cursor.1.max(0.0) as u32);
            let picked = self.engine.renderer.pick(&self.engine.gpu, at);
            let ring = picked.and_then(|o| {
                let b = self.bodies.iter().find(|b| b.object == o)?;
                let p = b.frame.origin;
                let r = b
                    .driver
                    .part_array
                    .setup
                    .as_ref()
                    .map_or(0.6, |s| s.radius.max(0.3) * 1.15);
                Some((glam::Vec3::new(p.x, p.y, p.z), r))
            });
            println!("selected {picked:?}");
            self.engine.renderer.selection.selected = picked;
            self.engine.renderer.selection.ring = ring;
        }

        fn frame(&mut self) {
            let dt = self.last.elapsed().as_secs_f32().min(0.1);
            self.last = Instant::now();
            bodies::advance(
                &mut self.engine,
                &mut self.loader,
                &self.view.store,
                &mut self.bodies,
                &self.poses,
                f64::from(dt),
            );
            bodies::gather(
                &mut self.engine,
                &mut self.loader,
                &self.view.store,
                &self.bodies,
                self.statics,
                self.view.camera.position,
            );
            self.engine.renderer.clock += f64::from(dt);
            let c = &mut self.view.camera;
            let speed = if self.held.contains(&KeyCode::ShiftLeft) {
                60.0
            } else {
                12.0
            } * dt;
            let (f, r) = (c.forward(), c.right());
            for k in &self.held {
                match k {
                    KeyCode::KeyW => c.position += f * speed,
                    KeyCode::KeyS => c.position -= f * speed,
                    KeyCode::KeyD => c.position += r * speed,
                    KeyCode::KeyA => c.position -= r * speed,
                    KeyCode::KeyE => c.position.z += speed,
                    KeyCode::KeyQ => c.position.z -= speed,
                    _ => {}
                }
            }
            let out = match self.surface.get_current_texture() {
                wgpu::CurrentSurfaceTexture::Success(t)
                | wgpu::CurrentSurfaceTexture::Suboptimal(t) => t,
                other => {
                    if self.printed.elapsed().as_secs() >= 3 {
                        self.printed = Instant::now();
                        println!("no frame to draw to: {other:?}");
                    }
                    self.surface
                        .configure(&self.engine.gpu.device, &self.config);
                    return;
                }
            };
            let target = out.texture.create_view(&Default::default());
            let size = (self.config.width, self.config.height);
            if let Err(e) = self
                .engine
                .render(&self.view.camera, &self.view.light, &target, size)
            {
                eprintln!("{e}");
            }
            self.window.pre_present_notify();
            self.engine.gpu.queue.present(out);
            for t in self
                .engine
                .renderer
                .collect_timings(&self.engine.gpu, false)
            {
                match self.timings.iter_mut().find(|(n, _)| n == t.name) {
                    Some((_, list)) => list.push(t.ms),
                    None => self.timings.push((t.name.to_owned(), vec![t.ms])),
                }
            }
            if self.printed.elapsed().as_secs() >= 3 {
                self.printed = Instant::now();
                report(&mut self.engine, &self.timings, &[]);
                self.timings.clear();
            }
        }
    }

    impl ApplicationHandler for App {
        fn resumed(&mut self, el: &ActiveEventLoop) {
            if self.running.is_some() {
                return;
            }
            match self.start(el) {
                Ok(r) => {
                    r.window.request_redraw();
                    self.running = Some(r);
                }
                Err(e) => {
                    self.error = Some(e);
                    el.exit();
                }
            }
        }

        fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
            let Some(r) = self.running.as_mut() else {
                return;
            };
            match event {
                WindowEvent::CloseRequested => el.exit(),
                WindowEvent::Resized(s) => {
                    r.config.width = s.width.max(1);
                    r.config.height = s.height.max(1);
                    r.surface.configure(&r.engine.gpu.device, &r.config);
                }
                WindowEvent::KeyboardInput { event, .. } => {
                    if let PhysicalKey::Code(code) = event.physical_key {
                        if code == KeyCode::Escape {
                            el.exit();
                        }
                        r.held.retain(|k| *k != code);
                        if event.state == ElementState::Pressed {
                            r.held.push(code);
                        }
                    }
                }
                WindowEvent::MouseInput { state, button, .. } => {
                    if button == MouseButton::Right {
                        r.looking = state == ElementState::Pressed;
                    }
                    if button == MouseButton::Left && state == ElementState::Pressed {
                        r.select();
                    }
                }
                WindowEvent::CursorMoved { position, .. } => {
                    r.cursor = (position.x, position.y);
                }
                WindowEvent::RedrawRequested => {
                    // Before the frame too: a lost device's surface can't be set up again.
                    if r.lost.get().is_none() {
                        r.frame();
                    }
                    if let Some(why) = r.lost.get() {
                        self.error = Some(format!(
                            "the graphics device was lost: {}",
                            lost_report(&r.engine.gpu, why)
                        ));
                        el.exit();
                        return;
                    }
                    r.window.request_redraw();
                }
                _ => {}
            }
        }

        fn about_to_wait(&mut self, _el: &ActiveEventLoop) {
            if let Some(r) = self.running.as_ref() {
                r.window.request_redraw();
            }
        }

        fn device_event(
            &mut self,
            _el: &ActiveEventLoop,
            _id: winit::event::DeviceId,
            event: DeviceEvent,
        ) {
            let Some(r) = self.running.as_mut() else {
                return;
            };
            if let DeviceEvent::MouseMotion { delta } = event {
                if r.looking {
                    #[allow(clippy::cast_possible_truncation)]
                    let (dx, dy) = (delta.0 as f32, delta.1 as f32);
                    let c = &mut r.view.camera;
                    c.yaw -= dx * 0.003;
                    c.pitch = (c.pitch - dy * 0.003).clamp(-1.5, 1.5);
                }
            }
        }
    }

    pub fn run(args: Args) -> Result<(), String> {
        let el = EventLoop::new().map_err(|e| e.to_string())?;
        let mut app = App::new(args);
        el.run_app(&mut app).map_err(|e| e.to_string())?;
        app.error.map_or(Ok(()), Err)
    }
}

fn main() -> ExitCode {
    let args = match parse() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("engine-view: {e}");
            return ExitCode::from(2);
        }
    };
    // Direct3D's record of where a hang stopped, off unless asked for: it slows every pass.
    if std::env::var_os("PYREAL_DX12_REMOVAL_RECORD").is_some_and(|v| v == "1") {
        pyreal_engine::gpu::keep_removal_record();
    }
    pyreal_engine::asset::texture::set_high_res_textures(!args.no_high_res);
    pyreal_engine::ground_tint::set_coloring(if args.tod_ground {
        pyreal_engine::ground_tint::GroundColoring::ThroneOfDestiny
    } else {
        pyreal_engine::ground_tint::GroundColoring::Classic
    });
    let result = if args.out.is_some() {
        headless(&args)
    } else {
        Ok(())
    }
    .and_then(|()| {
        if args.window {
            window::run(args)
        } else {
            Ok(())
        }
    });
    // Which of DLSS and FSR ran, or why one could not.
    for line in pyreal_engine::vendor_scale::take_notes() {
        eprintln!("upscaler: {line}");
    }
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("engine-view: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Today in UTC: year, month and day.
fn utc_date() -> Option<(i32, u8, u8)> {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs();
    Some(pyreal_assets::art_pack::civil_from_days(
        i64::try_from(secs / 86_400).ok()?,
    ))
}

#[cfg(test)]
mod tests {
    use super::{apply_report, Args};

    #[test]
    fn a_pasted_report_with_its_objects_reads_as_its_line() {
        let line = "dereth report 1; loc 0xA9B4002A [100 100 10] 1 0 0 0; camera 0xA9B4 [96.5 98 12.25] \
                    yaw -1.5 pitch -0.25 cell 0xA9B4002A; fov 90 vertical 61.9 aspect 1.6; time 0.4 Midsong, \
                    server's clock; clock 1234.5; build x";
        let paste = format!(
            "{line}\nnearby objects 1 within 50 m, nearest first\n0x80000002 \"camera 0x0101 [1 2 3]\" \
             wcid 940 loc 0xA9B4002A [104 100 10] 1 0 0 0; time 0.9; 4.0 m; in view"
        );
        let mut alone = Args::default();
        apply_report(&mut alone, line).expect("the line reads");
        let mut pasted = Args::default();
        apply_report(&mut pasted, &paste).expect("the paste reads");
        assert_eq!(pasted.block, 0xA9B4);
        assert_eq!(pasted.at, (96.5, 98.0, Some(12.25)));
        assert_eq!(pasted.cell, Some(0xA9B4_002A));
        assert_eq!((pasted.time, pasted.clock), (alone.time, alone.clock));
        assert_eq!(pasted.hfov_deg, Some(90.0));
        assert!((pasted.time - 0.4).abs() < 1e-6, "{}", pasted.time);
    }

    #[test]
    fn a_minreport_line_draws_from_the_same_camera_as_the_full_report() {
        let min = "dereth report 1; loc 0xA9B4002A [100 100 10] 1 0 0 0; camera 0xA9B4 \
                   [96.5 98 12.25] yaw -1.5 pitch -0.25 cell 0xA9B4002A; fov 90 vertical 61.9 \
                   aspect 1; mode orbit; draw distance 8; window 1920x1080; viewport 0 0 1920 1080";
        let (place, view) = min.split_once("; draw distance ").unwrap();
        let full = format!(
            "{place}; time 0.4 Midsong, server's clock; clock 1234.5; draw distance {view}; build x"
        );
        let (mut a, mut b) = (Args::default(), Args::default());
        apply_report(&mut a, min).expect("the short line reads");
        apply_report(&mut b, &full).expect("the full line reads");
        assert_eq!((a.block, a.at, a.cell), (b.block, b.at, b.cell));
        assert_eq!(
            (a.yaw, a.pitch_deg, a.hfov_deg),
            (b.yaw, b.pitch_deg, b.hfov_deg)
        );
        assert_eq!(
            a.clock, None,
            "the short line leaves the clock to the command line"
        );
    }
}
