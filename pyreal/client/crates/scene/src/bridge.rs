//! The world handed to the engine: the runtime's world state ([`pyreal_client_runtime::world_state::WorldState`]) is the truth, and
//! each frame the bridge makes the engine's scene say what it says.
//!
//! - **The land** is the engine's own, streamed from the dats block by block round the viewer's
//!   block as it moves ([`pyreal_engine::stream`]: ground, statics, buildings, scenery, rooms, far
//!   terrain and trees), within a few milliseconds a frame; a jump past the loaded square (a
//!   teleport, a portal, a dungeon) loads the square round the new place at once. The client's
//!   render space is relative to the viewer's landblock and the engine's to the stream's origin
//!   block, so every position crosses by one offset.
//! - **Server objects and the player** are posed by the runtime's own motion drivers; their parts
//!   become dynamic instances, dressed as the part array says (graphics object, texture changes,
//!   palettes), each carrying the object's number, which maps back to its GUID for picking.
//! - **An art pack's body** ([`pyreal_engine::skin`]) is drawn in place of the parts it names,
//!   for the objects whose setup and look the pack has one for, unless the pack keeps them.
//! - **Their particles** are the drivers' own emitters, gathered each frame; **their lamps** move
//!   with them.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use std::sync::Arc;

use glam::{Affine3A, Vec3};
use pyreal_dat::RetailDatStore;
use pyreal_engine::appear::{Kind, Show};
use pyreal_engine::body::part_affine;
use pyreal_engine::cells::OUTSIDE;
use pyreal_engine::scene::Instance;
use pyreal_engine::stream::Stream;
use pyreal_engine::waking::Woken;
use pyreal_engine::world::{AssetLoader, Dress, HeadLevel};
use pyreal_engine::{Camera, Engine, SkyLight};
use pyreal_primitives::{CellId, DataId, Frame, ObjectId};

use pyreal_client_contract::overlay::AwakePlace;
use pyreal_client_runtime::world_state::WorldState;

/// Object numbers from here on are server objects' (and the player's); below are the dats'
/// statics, which the engine numbers itself.
pub const SERVER_NUMBERS: u32 = 0x8000_0000;

/// The time a frame gives to dressing objects first seen, nearest first; the rest wait for the
/// next frame. A dungeon's next rooms bring dozens of dressed people at once.
pub const DRESS_BUDGET: std::time::Duration = std::time::Duration::from_millis(3);

/// The time a frame gives to uploading the pictures decoded off the frame for new objects
/// ([`AssetLoader::defer_pictures`]), and the longest a new object waits unseen for its pictures
/// before the rest are made at once.
pub const PICTURE_UPLOAD: std::time::Duration = std::time::Duration::from_millis(4);
pub const PICTURE_WAIT_MOST: f32 = 1.0;

/// How far the loaded world reaches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reach {
    /// Blocks of exact ground, statics and scenery each way round the centre.
    pub radius: i32,
    /// Blocks of far terrain each way; no further than `radius` for none.
    pub far: i32,
    /// Which far statics are drawn past `radius` ([`pyreal_engine::landmarks`]).
    pub landmarks: pyreal_engine::landmarks::Rule,
}

impl Default for Reach {
    fn default() -> Self {
        Self {
            radius: 4,
            far: 12,
            landmarks: pyreal_engine::landmarks::Rule::default(),
        }
    }
}

/// How far, in metres, what this character has woken may stand from its [`AwakePlace`]: a marker the
/// interface doesn't list is kept by where the character stood on using it.
const AWAKE_REACH: f32 = 20.0;
/// How near the eye a server's Police Box is first seen for it to have just been made, metres: one
/// that is walked up to comes into view farther off, and stands there already.
const BOX_COMES_WITHIN: f32 = 80.0;

/// One drawn object: its number and, per part, what it was dressed as and its instance; or the
/// art pack's model drawn in place of all its parts, and that model's instance.
#[derive(Debug)]
struct Drawn {
    number: u32,
    /// Each part as drawn: its model, its dress, and a player's head's level of detail.
    parts: Vec<Option<(DataId, Dress, Option<HeadLevel>)>>,
    instances: Vec<Option<u32>>,
    whole: Option<(DataId, u32)>,
    /// How far that model has woken, where it is one that wakes, and its pieces.
    woken: Option<Woken>,
    /// The art pack's body drawn in place of its parts, if any.
    skinned: Option<pyreal_engine::skin::SkinnedBody>,
    /// Its setup, where an older world draws its parts from End of Retail's files
    /// ([`AssetLoader::later_part`]); none for a creature, a corpse or a dressed thing.
    later: Option<DataId>,
    /// The pack matter its parts are made of and its own translucency, which the matter stands for.
    matter: Option<(usize, f32)>,
    /// How it is coming into view or going ([`pyreal_engine::appear`]).
    show: Show,
    /// A missile's driver while it is in flight ([`in_flight`]) or once a quiet impact has hidden
    /// it, kept to draw it as a ghost after its delete.
    missile: Option<Rc<RefCell<pyreal_animation::MotionDriver>>>,
    /// Drawn as a missile last frame: its state word says missile and nothing hides it.
    flying: bool,
    /// Hidden by an impact with no effect of its own ([`pyreal_engine::appear::has_impact`]).
    quiet: bool,
    /// The picture slots it waits for, unseen, and for how long it has waited, seconds.
    waiting: Vec<u32>,
    waited: f32,
    /// A creature, drawn with the built-in pack's models alone.
    creature: bool,
    /// Its setup and that setup's one part at rest, for a whole model that follows the part.
    rest: Option<(DataId, Option<Affine3A>)>,
    /// Where it was last drawn: its frame, the offset into engine space and its cell slot.
    last: (Frame, Vec3, u32),
    /// How far it is faded out of the view, its shadow kept: the player's body and what they hold
    /// while the camera is at their eyes.
    fade: f32,
    /// The landblock it stands in, where the pack's local stand-ins for its parts are drawn; none
    /// for a player or a held thing.
    block: Option<u16>,
    /// Its part lights on: its state word's `LIGHTING_ON_PS`.
    lit: bool,
}

impl Drawn {
    fn new(number: u32) -> Self {
        Self {
            number,
            parts: Vec::new(),
            instances: Vec::new(),
            whole: None,
            woken: None,
            skinned: None,
            later: None,
            matter: None,
            show: Show::Whole,
            missile: None,
            flying: false,
            quiet: false,
            waiting: Vec::new(),
            waited: 0.0,
            creature: false,
            rest: None,
            last: (Frame::default(), Vec3::ZERO, OUTSIDE),
            fade: 0.0,
            block: None,
            lit: true,
        }
    }

    /// Writes how much of it is left out into its instances' sway words.
    fn show_in(&self, engine: &mut Engine) {
        let left = self.show.left_out();
        let glow = self.woken.as_ref().map_or(1.0, Woken::glow);
        for i in self.own_instances() {
            engine
                .scene
                .set_sway(i, pyreal_engine::appear::show_word(left, glow));
        }
        if let Some(i) = self.skinned.as_ref().and_then(|b| b.instance) {
            let sway = pyreal_engine::appear::sway_word(pyreal_engine::scene::SKINNED, left);
            engine.scene.set_sway(i, sway);
        }
    }

    /// Every instance it has in the scene but its body's.
    fn all_instances(&self) -> impl Iterator<Item = u32> + '_ {
        self.own_instances()
            .chain(self.woken.iter().flat_map(Woken::instances))
    }

    /// Those of its parts and its whole model, less the pieces that model wakes by.
    fn own_instances(&self) -> impl Iterator<Item = u32> + '_ {
        self.instances
            .iter()
            .flatten()
            .copied()
            .chain(self.whole.map(|(_, i)| i))
    }

    /// Takes everything it drew out of the engine.
    fn remove(self, engine: &mut Engine) {
        for i in self.all_instances() {
            engine.scene.remove_instance(i);
        }
        if let Some(b) = self.skinned {
            b.remove(engine);
        }
    }
}

/// A missile the server deleted, drawn on until its effects are done: no collision (the
/// world has let it go) and no pick (its number is let go). Without a driver, the model of a
/// spell piece a quiet impact hid, dissolving where it was.
struct Ghost {
    drawn: Drawn,
    driver: Option<Rc<RefCell<pyreal_animation::MotionDriver>>>,
    setup: Option<DataId>,
    /// The viewer's block it was drawn round; it goes when that moves.
    viewer: (i32, i32),
}

/// A Police Box a server made.
struct ServerBox {
    at: pyreal_primitives::Position,
    /// How far it has come or gone, once it has been in a frame.
    called: Option<pyreal_engine::police_box::Called>,
    /// Its object number, 0 before it is drawn.
    number: u32,
    drawn: pyreal_engine::police_box::PoliceBox,
}

impl ServerBox {
    fn at(at: pyreal_primitives::Position) -> Self {
        Self {
            at,
            called: None,
            number: 0,
            drawn: pyreal_engine::police_box::PoliceBox::default(),
        }
    }
}

/// What the last sync said about the frame.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SyncCounts {
    pub objects: usize,
    pub instances: usize,
    /// Server objects drawn whole as the art pack's model of their setup.
    pub packed: usize,
    /// Squares of land loaded at once (the first, and after each jump).
    pub reloads: u64,
    /// How long the last such load took, ms.
    pub reload_ms: f64,
    /// How long this frame's [`Bridge::prepare`] took, ms.
    pub prepare_ms: f64,
}

/// The engine's view of one loaded world.
pub struct Bridge {
    pub store: Arc<RetailDatStore>,
    pub region: Arc<pyreal_engine::world::Region>,
    pub reach: Reach,
    /// The land, once anything is loaded.
    pub stream: Option<Stream>,
    /// The block the client's render space is round this frame.
    viewer: (i32, i32),
    heavens: bool,
    // ORDER-OK: looked up by id; the instances are removed in any order.
    objects: HashMap<ObjectId, Drawn>,
    player: Option<Drawn>,
    // ORDER-OK: looked up by number.
    numbers: HashMap<u32, ObjectId>,
    next_number: u32,
    /// The engine's own lamps (the dats' statics'), before the moving objects' are added.
    static_lamps: usize,
    /// Whether the log has said the instance pool refused a static.
    pool_full_said: bool,
    /// Each server object's setup, as its create named it, for its lamps.
    // ORDER-OK: looked up by id.
    pub setups: HashMap<ObjectId, DataId>,
    /// Each setup's ground clearing at scale one, as worked out.
    // ORDER-OK: a memo, looked up by id.
    grounds: HashMap<u32, Option<f32>>,
    pub counts: SyncCounts,
    /// Blocks the eye is carried from the viewer's block (`PYREAL_FLY`, a measured traversal).
    pub nudge: (i32, i32),
    /// Every frame places all the land wanted before it is drawn (a headless capture).
    pub settle: bool,
    /// Portal space covers the world: a jump is placed over several frames.
    pub staged: bool,
    /// [`DRESS_BUDGET`]; none dresses every new object at once (as a capture and an arrival do).
    pub dress_budget: Option<std::time::Duration>,
    /// Landscape Smoothing's strength (0 off): the ground drawn smoothed and what stands on it
    /// moved with it.
    pub smoothing: u8,
    /// The objects that have held a launcher, for an art pack that keeps them as they are.
    // ORDER-OK: looked up by id.
    held_launchers: std::collections::HashSet<ObjectId>,
    /// When the last sync ran, for how far bodies' clips step.
    last_sync: Option<std::time::Instant>,
    /// When the land last loaded at once, for what comes with it.
    arrivals: pyreal_engine::appear::Arrivals,
    ghosts: Vec<Ghost>,
    /// The Police Box, while it is on a visit near.
    police_box: pyreal_engine::police_box::PoliceBox,
    /// Those a server made, by their objects.
    boxes: BTreeMap<ObjectId, ServerBox>,
    /// A visit made here for a test, and when it began (`PYREAL_POLICE_BOX`).
    box_test: Option<(pyreal_primitives::Position, f64)>,
    /// The places where what this character has woken stands: an object there whose pack model
    /// wakes glows, and one anywhere else is dull.
    pub awake: Vec<AwakePlace>,
}

impl std::fmt::Debug for Bridge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Bridge")
            .field("centre", &self.centre())
            .field("objects", &self.objects.len())
            .field("counts", &self.counts)
            .finish_non_exhaustive()
    }
}

/// A block's id from its grid coordinates.
fn block_id((x, y): (i32, i32)) -> u16 {
    u16::try_from(((x & 0xFF) << 8) | (y & 0xFF)).unwrap_or(0)
}

impl Bridge {
    #[must_use]
    pub fn new(
        store: Arc<RetailDatStore>,
        region: pyreal_engine::world::Region,
        reach: Reach,
    ) -> Self {
        Self::new_with(store, Arc::new(region), reach)
    }

    fn new_with(
        store: Arc<RetailDatStore>,
        region: Arc<pyreal_engine::world::Region>,
        reach: Reach,
    ) -> Self {
        Self {
            store,
            region,
            reach,
            stream: None,
            viewer: (0, 0),
            heavens: false,
            objects: HashMap::new(),
            player: None,
            numbers: HashMap::new(),
            next_number: SERVER_NUMBERS,
            static_lamps: 0,
            pool_full_said: false,
            setups: HashMap::new(),
            grounds: HashMap::new(),
            counts: SyncCounts::default(),
            nudge: (0, 0),
            settle: false,
            staged: false,
            dress_budget: Some(DRESS_BUDGET),
            smoothing: 0,
            held_launchers: std::collections::HashSet::new(),
            last_sync: None,
            arrivals: pyreal_engine::appear::Arrivals::default(),
            ghosts: Vec::new(),
            police_box: pyreal_engine::police_box::PoliceBox::default(),
            boxes: BTreeMap::new(),
            box_test: None,
            awake: Vec::new(),
        }
    }

    /// The same world, nothing of it placed: what a new engine loads it into.
    #[must_use]
    pub fn again(&self) -> Self {
        Self {
            setups: self.setups.clone(),
            nudge: self.nudge,
            settle: self.settle,
            staged: self.staged,
            dress_budget: self.dress_budget,
            smoothing: self.smoothing,
            awake: self.awake.clone(),
            boxes: self
                .boxes
                .iter()
                .filter(|(_, b)| !b.called.is_some_and(|c| c.going()))
                .map(|(&id, b)| (id, ServerBox::at(b.at)))
                .collect(),
            ..Self::new_with(
                Arc::clone(&self.store),
                Arc::clone(&self.region),
                self.reach,
            )
        }
    }

    /// The block the loaded square is round.
    #[must_use]
    pub fn centre(&self) -> Option<(i32, i32)> {
        self.stream.as_ref()?.centre()
    }

    /// The block the client's render space is round this frame.
    #[must_use]
    pub fn viewer(&self) -> (i32, i32) {
        self.viewer
    }

    /// The client's render space to the engine's: add this.
    #[must_use]
    pub fn offset(&self) -> Vec3 {
        let (cx, cy) = self
            .stream
            .as_ref()
            .filter(|s| s.centre().is_some())
            .map_or(self.viewer, Stream::origin);
        #[allow(clippy::cast_precision_loss)]
        Vec3::new(
            ((self.viewer.0 - cx) * 192) as f32,
            ((self.viewer.1 - cy) * 192) as f32,
            0.0,
        )
    }

    /// Render space for outdoor place `at`, as the world's objects are placed.
    #[must_use]
    pub fn point_of(&self, at: &pyreal_primitives::Position, ws: &WorldState) -> Vec3 {
        let viewer = ws.viewer_block().unwrap_or(self.viewer);
        let block = at.cell.landblock();
        #[allow(clippy::cast_precision_loss)] // a block index difference, at most 255
        let (dx, dy) = (
            ((i32::from(block.x()) - viewer.0) * 192) as f32,
            ((i32::from(block.y()) - viewer.1) * 192) as f32,
        );
        Vec3::new(
            at.frame.origin.x + dx,
            at.frame.origin.y + dy,
            at.frame.origin.z,
        ) + self.offset()
    }

    /// The server object (or the player) drawn with object number `n`.
    #[must_use]
    pub fn object_of(&self, n: u32) -> Option<ObjectId> {
        self.numbers.get(&n).copied()
    }

    /// Object `id`'s number, when it is drawn.
    #[must_use]
    pub fn number_of(&self, id: ObjectId) -> Option<u32> {
        if let Some(d) = self.objects.get(&id) {
            return Some(d.number);
        }
        let going = |b: &&ServerBox| b.called.is_some_and(|c| c.going());
        if let Some(b) = self.boxes.get(&id).filter(|b| b.number != 0 && !going(b)) {
            return Some(b.number);
        }
        self.player
            .as_ref()
            .filter(|p| self.numbers.get(&p.number) == Some(&id))
            .map(|p| p.number)
    }

    /// How far object `id` was last drawn above where the world has it; nought when it is not drawn.
    #[must_use]
    pub fn lift_of(&self, id: ObjectId) -> Vec3 {
        let player = || {
            let p = self.player.as_ref()?;
            (self.numbers.get(&p.number) == Some(&id)).then_some(p)
        };
        self.objects
            .get(&id)
            .or_else(player)
            .map_or(Vec3::ZERO, |d| Vec3::Z * d.last.1.z)
    }

    /// The player's feet as this frame draws them, in engine space: between physics ticks and up on
    /// the drawn ground. What is laid round the body goes here, or it shakes as the body runs.
    #[must_use]
    pub fn player_feet(&self, ws: &WorldState) -> Option<Vec3> {
        let c = ws.character.as_ref()?;
        Some(frame_point(&c.drawn_frame()) + self.offset() + self.lift_of(c.object_id()))
    }

    /// Object `id`'s feet as this frame draws them, in engine space ([`Self::player_feet`]); `None`
    /// when it is not drawn.
    #[must_use]
    pub fn feet_of(&self, ws: &WorldState, id: ObjectId) -> Option<Vec3> {
        if ws.player_object == Some(id) {
            return self.player_feet(ws);
        }
        let o = ws.objects.get(&id).filter(|o| o.drawn)?;
        Some(frame_point(&o.frame) + self.offset() + self.lift_of(id))
    }

    /// Every drawn object's parts taken out, to be placed again at the next sync with the meshes
    /// they take now (Detailed Faces changed).
    pub fn redress(&mut self, engine: &mut Engine) {
        for d in self.objects.values_mut().chain(self.player.as_mut()) {
            for i in d.instances.drain(..).flatten() {
                engine.scene.remove_instance(i);
            }
            d.parts.clear();
        }
    }

    /// Forces the world to be loaded again at the next sync (a change of reach, another pack).
    pub fn reload(&mut self) {
        self.stream = None;
    }

    /// Takes the block the client's render space is round this frame (`fallback` before its
    /// window has one) and the eye's place in it (`eye`, metres from its south-west corner), and
    /// streams the land round it: after this, [`Self::offset`] is the frame's.
    pub fn prepare(
        &mut self,
        engine: &mut Engine,
        loader: &mut AssetLoader,
        ws: &WorldState,
        fallback: (i32, i32),
        eye: glam::Vec2,
    ) {
        let started = std::time::Instant::now();
        let v = ws.viewer_block().unwrap_or(fallback);
        self.viewer = (v.0 + self.nudge.0, v.1 + self.nudge.1);
        // The statics' lamps are the stream's; the moving objects' are added again by the sync.
        engine.lamps.truncate(self.static_lamps);
        let (store, region, reach) = (&self.store, &self.region, self.reach);
        let smoothing = self.smoothing;
        let kind = engine.gpu.adapter.get_info().device_type;
        if self.stream.is_none() {
            // The pack's waterfalls modelled ahead of time, and the ground they keep as retail's.
            engine.fall_models = loader
                .pack()
                .map_or_else(Vec::new, pyreal_engine::pack::EnginePack::fall_models);
        }
        let kept: Vec<_> = engine
            .fall_models
            .iter()
            .flat_map(pyreal_engine::falls::FallModel::pins)
            .collect();
        let stream = self.stream.get_or_insert_with(|| {
            let mut s = Stream::new(
                Arc::clone(store),
                Arc::clone(region),
                reach.radius,
                reach.far,
                loader,
            );
            s.set_smoothing(smoothing);
            s.keep_ground(kept);
            s.landmarks = reach.landmarks;
            s.budget = pyreal_engine::evict::Budget::for_device(kind);
            // `PYREAL_POOL_BUDGET=<share>`: a smaller share of the pools before eviction, for a
            // journey measured offline.
            if let Some(share) = std::env::var("PYREAL_POOL_BUDGET")
                .ok()
                .and_then(|v| v.parse::<f32>().ok())
            {
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let bytes = (f64::from(share) * f64::from(3u32 << 30)) as u64;
                s.budget = pyreal_engine::evict::Budget::share(share, bytes);
            }
            s
        });
        stream.staged = self.staged;
        stream.player_cell = ws.character.as_ref().map(|c| c.position().cell.0);
        let was_jumping = stream.jumping();
        let changed = if self.settle {
            stream.finish(engine, loader, self.viewer, eye)
        } else {
            stream.update(engine, loader, self.viewer, eye)
        };
        if changed.loaded {
            // The engine's world was cleared: every object's instances with it, and the pack
            // bodies' meshes are let go.
            for mut d in self
                .objects
                .drain()
                .map(|(_, d)| d)
                .chain(self.player.take())
                .chain(self.ghosts.drain(..).map(|g| g.drawn))
            {
                if let Some(mut b) = d.skinned.take() {
                    b.instance = None;
                    b.remove(engine);
                }
            }
            self.police_box = pyreal_engine::police_box::PoliceBox::default();
            for b in self.boxes.values_mut() {
                b.drawn = pyreal_engine::police_box::PoliceBox::default();
                b.number = 0;
            }
            self.numbers.clear();
            self.counts.reloads += 1;
            self.counts.reload_ms = stream.stats.full_load_ms;
        }
        // What comes with land loaded at once, or behind portal space, is drawn at once.
        if changed.loaded || stream.jumping() || self.staged {
            self.arrivals.arriving();
        }
        if engine.scene.refused() > 0 && !self.pool_full_said {
            self.pool_full_said = true;
            tracing::warn!(
                "the instance pool is full: {} statics left out round {:#06X}, with {} instances and far trees in {} blocks",
                engine.scene.refused(),
                block_id(self.viewer),
                engine.scene.instance_count(),
                stream.stats.tree_blocks
            );
        }
        if was_jumping && !stream.jumping() {
            tracing::info!(
                "the engine placed {} blocks round {:#06X} behind portal space in {:.0} ms",
                stream.blocks().count(),
                block_id(self.viewer),
                stream.stats.full_load_ms
            );
        }
        if changed.loaded && !stream.jumping() {
            tracing::info!(
                "the engine loaded {} blocks round {:#06X} in {:.0} ms",
                stream.blocks().count(),
                block_id(self.viewer),
                self.counts.reload_ms
            );
        }
        if changed.loaded && !self.heavens {
            let h =
                pyreal_engine::heavens::Heavens::load(engine, loader, &self.store, &self.region);
            engine.heavens = Some(h);
            self.heavens = true;
        }
        if changed.loaded {
            let zones = loader
                .pack()
                .map(|p| p.pack.ambiences.clone())
                .unwrap_or_default();
            if engine.ambience.zones != zones {
                engine.set_ambiences(zones, &self.store);
            }
        }
        self.static_lamps = engine.lamps.len();
        self.counts.prepare_ms = started.elapsed().as_secs_f64() * 1e3;
    }

    /// How server object `id` is drawn now: whole, coming into view or (as a ghost) going.
    #[must_use]
    pub fn showing(&self, id: ObjectId) -> Option<Show> {
        self.objects.get(&id).map(|d| d.show)
    }

    /// Whether what is first seen now comes with the land, drawn at once.
    #[must_use]
    pub fn arriving(&self) -> bool {
        self.arrivals.quiet()
    }

    /// How far server object `id`'s pack model has woken, where it is one that wakes.
    #[must_use]
    pub fn woken(&self, id: ObjectId) -> Option<pyreal_art_pack::waking::State> {
        Some(self.objects.get(&id)?.woken.as_ref()?.state)
    }

    /// Whether what stands at `at` has been woken by this character, and if so whether just now.
    fn awake_at(&self, at: &pyreal_primitives::Position) -> Option<bool> {
        let o = at.frame.origin;
        let here = world_metres(at.cell.0, (o.x, o.y, o.z));
        self.awake
            .iter()
            .map(|p| (p.fresh, world_metres(p.cell, p.at).distance(here)))
            .filter(|(_, d)| *d <= AWAKE_REACH)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(fresh, _)| fresh)
    }

    /// How many deleted missiles are drawn on as ghosts.
    #[must_use]
    pub fn ghosts(&self) -> usize {
        self.ghosts.len()
    }

    /// Whether a jump is being placed behind portal space.
    #[must_use]
    pub fn jumping(&self) -> bool {
        self.stream.as_ref().is_some_and(Stream::jumping)
    }

    /// What the land's streaming has done.
    #[must_use]
    pub fn stream_stats(&self) -> pyreal_engine::stream::StreamStats {
        self.stream.as_ref().map(|s| s.stats).unwrap_or_default()
    }

    /// Makes the engine's scene say what `ws` says, for an eye at `eye` (engine space); after
    /// [`Self::prepare`].
    pub fn sync(
        &mut self,
        engine: &mut Engine,
        loader: &mut AssetLoader,
        ws: &WorldState,
        eye: Vec3,
    ) {
        let offset = self.offset();
        // Lamps of objects that move are placed again each frame.
        engine
            .lamps
            .truncate(self.static_lamps.min(engine.lamps.len()));
        engine.bodies.clear();
        engine.umbrae.clear();
        engine.clearings.clear();
        let now = std::time::Instant::now();
        #[allow(clippy::cast_possible_truncation)]
        let dt = self.last_sync.map_or(0.0, |t| {
            now.duration_since(t).as_secs_f64().min(0.25) as f32
        });
        self.last_sync = Some(now);
        self.arrivals.tick(f64::from(dt));
        // The player's body and what they hold fade out of the view as the camera goes to their eyes.
        let eyes_fade = ws.character.as_ref().map_or(0.0, |c| c.camera.body_fade());
        let player = ws.player_object_id();
        // Who holds a launcher now.
        for o in ws.objects.values().filter(|o| o.launcher) {
            if let Some((holder, _)) = o.sim.parent {
                self.held_launchers.insert(holder);
            }
        }
        // Server objects: those drawn already, then those first seen, holders before what they
        // hold and nearest first, within the frame's budget unless they come with the land.
        let budget = self
            .dress_budget
            .filter(|_| !self.settle && !self.arrivals.quiet());
        // The pictures decoded off the frame for new objects: those ready uploaded within their
        // time; all of them when what comes is drawn at once.
        loader.pump_pictures(engine, budget.map(|_| PICTURE_UPLOAD));
        let uploading = now.elapsed();
        let mut order: Vec<ObjectId> = ws
            .objects
            .iter()
            .filter(|(_, o)| o.drawn)
            .map(|(&id, _)| id)
            .collect();
        if budget.is_some() {
            let mut keyed: Vec<(ObjectId, Option<(bool, f32)>)> = order
                .iter()
                .map(|id| {
                    let o = &ws.objects[id];
                    let at = frame_point(&o.frame) + offset;
                    let new = !self.objects.contains_key(id);
                    (*id, new.then(|| (o.sim.parent.is_some(), at.distance(eye))))
                })
                .collect();
            keyed.sort_by(|(_, a), (_, b)| match (a, b) {
                (Some(a), Some(b)) => a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)),
                _ => a.is_some().cmp(&b.is_some()),
            });
            order = keyed.into_iter().map(|(id, _)| id).collect();
        }
        // A server's Police Box is drawn as one, where the pack has its model.
        if !self.boxes.is_empty() {
            let setup = pyreal_engine::police_box::SETUP;
            if loader
                .pack_object(engine, &self.store, setup, 0, None)
                .is_some()
            {
                order.retain(|id| !self.boxes.contains_key(id));
            }
        }
        let mut dressing = std::time::Duration::ZERO;
        let mut seen: Vec<ObjectId> = Vec::with_capacity(order.len());
        for id in order {
            let o = &ws.objects[&id];
            let first = !self.objects.contains_key(&id);
            // One is dressed each frame, whatever the pictures took.
            let over = |b| dressing > std::time::Duration::ZERO && uploading + dressing > b;
            if first && budget.is_some_and(over) {
                // Its parts are read meanwhile.
                let setup = self.setups.get(&id).copied();
                let driver = o.sim.driver.borrow();
                loader.parts_ready(&self.store, setup, parts_of(&driver));
                continue;
            }
            // What it holds waits for its holder.
            if first && budget.is_some() {
                if let Some((holder, _)) = o.sim.parent {
                    let waits = ws.player_object_id() != Some(holder)
                        && ws.objects.contains_key(&holder)
                        && !self.objects.contains_key(&holder);
                    if waits {
                        continue;
                    }
                }
                let setup = self.setups.get(&id).copied();
                let driver = o.sim.driver.borrow();
                if !loader.parts_ready(&self.store, setup, parts_of(&driver)) {
                    continue;
                }
            }
            let began = first.then(std::time::Instant::now);
            seen.push(id);
            let cell = ws
                .object_draw_cell(o)
                .map_or(OUTSIDE, |c| self.cell_slot(engine, c));
            let lift = lift(engine, cell, stance(ws, o) + offset);
            let at = frame_point(&o.frame) + offset + lift;
            let offset = offset + lift;
            // The particle half of the object's tick (a portal's swirl), which the runtime's step
            // leaves to the presentation.
            {
                let mut d = o.sim.driver.borrow_mut();
                engine.particles.step_object(&mut d, at, eye);
            }
            let driver = o.sim.driver.borrow();
            let number = match self.objects.get(&id) {
                Some(d) => d.number,
                None => {
                    let n = self.new_number(id);
                    let mut d = Drawn::new(n);
                    d.show = self.coming(ws, o, &driver);
                    self.objects.insert(id, d);
                    n
                }
            };
            let mut drawn = self.objects.remove(&id).expect("inserted above");
            drawn.fade = if o.sim.parent.is_some_and(|(h, _)| Some(h) == player) {
                eyes_fade
            } else {
                0.0
            };
            // A spell piece hidden by an impact with no effect of its own: its model dissolves
            // out where it was, as a ghost of its own.
            if drawn.flying && o.sim.state.is_nodraw() {
                drawn.quiet = !pyreal_engine::appear::has_impact(&driver);
                if drawn.quiet {
                    // Its number goes with the shell, let go, so nothing picks it.
                    let mut shell = Drawn::new(drawn.number);
                    self.numbers.remove(&drawn.number);
                    drawn.number = self.new_number(id);
                    shell.instances = std::mem::take(&mut drawn.instances);
                    shell.whole = drawn.whole.take();
                    shell.woken = drawn.woken.take();
                    shell.parts = std::mem::take(&mut drawn.parts);
                    shell.last = drawn.last;
                    shell.show = Show::Going { age: 0.0 };
                    self.ghosts.push(Ghost {
                        drawn: shell,
                        driver: None,
                        setup: None,
                        viewer: self.viewer,
                    });
                }
            }
            // A new object coming into view while playing has its pictures decoded off the frame,
            // and waits unseen for them.
            let defer = budget.is_some()
                && (first || !drawn.waiting.is_empty())
                && matches!(drawn.show, Show::Coming { age, .. } if age == 0.0);
            if defer {
                loader.defer_pictures(Some(Arc::clone(&self.store)));
            }
            let smoke = pyreal_engine::body::shadow_parts(engine, loader, &self.store, &driver);
            let kept = loader.keeps(o.wcid, self.held_launchers.contains(&id));
            let setup = self.setups.get(&id).copied();
            let skip = Self::take_skin(
                engine,
                loader,
                &self.store,
                &mut drawn,
                setup.filter(|_| !kept),
                &driver,
                o.wcid,
            );
            // A thing the pack has a model for (no body, not the player, nor held) is drawn as
            // that model; a creature (retail's crafting forges and trees are) by the built-in
            // pack's alone. In a landblock where the pack has a local stand-in for it, that.
            drawn.creature = o.is_creature;
            let block = o.sim.position.as_ref().map(|p| p.cell.landblock().0);
            drawn.block = block.filter(|_| !o.is_player && o.sim.parent.is_none());
            // Hidden as its parts are: a spell piece's model goes at its impact, and an Acid
            // Stream's glob gives way to its head of liquid.
            let glob = engine.particles.acid_bolts() && pyreal_engine::spell_acid::is_glob(&driver);
            let whole = setup
                .filter(|_| drawn.skinned.is_none() && !o.is_player && o.sim.parent.is_none())
                .filter(|_| !glob && !pyreal_engine::body::whole_hidden(&driver))
                .and_then(|s| {
                    let mesh = loader.pack_object_for(
                        engine,
                        &self.store,
                        s,
                        id.0,
                        block,
                        o.is_creature,
                    )?;
                    Some((s, mesh))
                });
            // A model that wakes is drawn as what of it stands still, and the pieces that move (the
            // Exploration Markers' item type is a creature's).
            let wakes =
                whole.and_then(|(s, _)| loader.pack_waking(engine, &self.store, s, id.0, block));
            let whole = whole.map(|(s, m)| (s, wakes.as_ref().map_or(m, |w| w.still)));
            match &wakes {
                Some(w) => {
                    let awake = o.sim.position.as_ref().and_then(|p| self.awake_at(p));
                    drawn
                        .woken
                        .get_or_insert_with(|| Woken::new(awake.is_some()))
                        .follow(&w.model, awake.is_some(), awake == Some(true), dt);
                }
                None => {
                    if let Some(mut w) = drawn.woken.take() {
                        w.remove(engine);
                    }
                }
            }
            let glow = drawn.woken.as_ref().map(Woken::glow);
            // A pack model may be drawn larger than the server's scale for the object.
            let scale = whole.map_or(driver.scale, |(s, _)| {
                driver
                    .scale
                    .max(loader.pack_least_scale(&self.store, s, id.0, block))
            });
            // A one-part object's model follows its part as its motion table turns it.
            let follows = whole.and_then(|(s, _)| {
                if drawn.rest.map(|r| r.0) != Some(s) {
                    drawn.rest = Some((s, pyreal_engine::body::resting_part(&self.store, s)));
                }
                let rest = drawn.rest.and_then(|r| r.1)?;
                pyreal_engine::body::whole_with_part(&driver, rest, scale)
            });
            let frame = Affine3A::from_translation(offset)
                * follows.unwrap_or_else(|| {
                    pyreal_engine::asset::object::frame_affine(&o.frame)
                        * Affine3A::from_scale(Vec3::splat(scale))
                });
            let word = pyreal_engine::scene::faded(cell, 0.0);
            Self::pose_whole(engine, &mut drawn, whole, frame, word);
            // A brew turning through the rainbow colours its smoke, fire and light with it.
            let colour = whole
                .and_then(|(s, _)| loader.pack()?.rainbow(s))
                .map(|p| pyreal_engine::pack::brew_colour(engine.renderer.clock, p));
            let later = setup
                .filter(|&s| pyreal_engine::later_models::listed(s) == Some(false))
                .filter(|_| !o.is_creature && !o.is_corpse && !dressed(&driver.part_array));
            if drawn.later != later {
                // Every part is made again from the other files.
                drawn.later = later;
                drawn.parts.clear();
            }
            drawn.matter = setup
                .filter(|_| !kept)
                .and_then(|s| loader.matter_for(s, o.wcid))
                .map(|k| (k, driver.translucency_original));
            if whole.is_none() {
                let parts = &driver.part_array;
                self.pose(
                    engine,
                    loader,
                    &mut drawn,
                    parts,
                    smoke.as_deref(),
                    &skip,
                    offset,
                    cell,
                    eye,
                );
                // A swirl worn as a body gives way to its portal ([`pyreal_engine::gates::DISCS`]).
                let disc = engine.particles.disc(&driver).map(|d| d.part);
                engine.scene.pick_only(&drawn.instances, disc);
            } else {
                for i in drawn.instances.drain(..).flatten() {
                    engine.scene.remove_instance(i);
                }
                drawn.parts.clear();
            }
            Self::draw_skin(
                engine, loader, &mut drawn, &driver, &o.frame, offset, cell, dt,
            );
            // Retail's own fade (a spawn's Create script) takes over from the easing in, once
            // nothing is waited for.
            if !defer && pyreal_engine::appear::own_fade(&driver) {
                drawn.show = Show::Whole;
            }
            drawn.show_in(engine);
            if let (Some(woken), Some(w)) = (drawn.woken.as_mut(), &wakes) {
                woken.draw(
                    engine,
                    w,
                    frame,
                    (drawn.number, word, drawn.show.left_out()),
                );
                for i in woken.instances() {
                    seen_where_it_reaches(engine, i, word);
                }
            }
            drawn.missile = (in_flight(ws, o) || drawn.quiet).then(|| Rc::clone(&o.sim.driver));
            let s = o.sim.state;
            let loose = o.sim.parent.is_none();
            drawn.flying = loose && s.is_missile() && !s.is_nodraw() && !s.is_hidden();
            // A model that wakes has its lights on by its glow, whatever the state word says.
            drawn.lit = glow.map_or(s.is_lighting_on(), |g| g > 0.0);
            drawn.last = (o.frame, offset, cell);
            let held = o.sim.parent.is_some();
            engine.particles.show = drawn.show;
            engine.particles.colour = colour;
            let own_lights = whole.is_some()
                && drawn.lit
                && setup.is_some_and(|s| loader.pack().is_some_and(|p| p.lights(s)));
            engine.particles.own_lights = own_lights;
            // What the player holds shows no effects of its own from their eyes; its light stays.
            engine.particles.unseen = drawn.fade >= 0.5;
            engine.particles.object = drawn.number;
            engine.particles.glow = glow.unwrap_or(1.0);
            if glow != Some(0.0) {
                self.gather(
                    engine,
                    loader,
                    &driver,
                    setup,
                    cell,
                    offset,
                    eye,
                    smoke.is_some(),
                    held,
                );
            }
            engine.particles.glow = 1.0;
            engine.particles.show = Show::Whole;
            engine.particles.colour = None;
            engine.particles.own_lights = false;
            engine.particles.unseen = false;
            engine.particles.object = 0;
            if defer {
                loader.defer_pictures(None);
                drawn.waiting.extend(loader.take_ticket());
            }
            drawn.waiting.retain(|&s| loader.picture_waiting(s));
            if !drawn.waiting.is_empty() {
                drawn.waited += dt;
                if drawn.waited > PICTURE_WAIT_MOST {
                    loader.finish_pictures(engine, &drawn.waiting);
                    drawn.waiting.clear();
                }
            }
            let waiting = !drawn.waiting.is_empty();
            if at.distance(eye) < 40.0 {
                engine.bodies.push(at);
            }
            if smoke.is_some() {
                engine.umbrae.push(at);
            }
            let foot = frame_point(&o.frame) + offset - lift;
            if let Some(r) = self.clearing(engine, id, o, cell, foot, driver.scale) {
                engine.clearings.push(at.truncate().extend(r));
            }
            // Its setup's lamps, less those its emitters' own lamps stand for (its fire's, its glow's).
            if let Some(&setup) = self.setups.get(&id) {
                // A whole model that follows its part carries its lamps with it.
                let t = follows.map_or_else(
                    || {
                        Affine3A::from_translation(offset)
                            * pyreal_engine::asset::object::frame_affine(&o.frame)
                    },
                    |w| Affine3A::from_translation(offset) * w,
                );
                let mut lamps = loader.lamps_at(
                    &self.store,
                    setup,
                    &t,
                    cell,
                    number,
                    o.is_creature,
                    drawn.lit,
                );
                if let Some(c) = colour {
                    for l in &mut lamps {
                        l.colour = c;
                    }
                }
                let shown = drawn.show.light() * glow.unwrap_or(1.0);
                // The pack's own lights stand for its emitters' fire and glow.
                let lamps = if own_lights {
                    lamps
                } else {
                    engine.particles.setup_lamps(&driver, lamps)
                };
                engine.lamps.extend(lamps.into_iter().map(|mut l| {
                    pyreal_engine::appear::dim(&mut l, shown);
                    l
                }));
            }
            drop(driver);
            if !waiting {
                drawn.show.step(dt);
            }
            self.objects.insert(id, drawn);
            if let Some(t) = began {
                loader.parts_drawn(parts_of(&o.sim.driver.borrow()));
                dressing += t.elapsed();
            }
        }
        // Objects gone from the world; those waiting to be dressed were never drawn.
        seen.sort_unstable();
        let gone: Vec<ObjectId> = self
            .objects
            .keys()
            .filter(|id| seen.binary_search(id).is_err())
            .copied()
            .collect();
        for id in gone {
            if let Some(mut d) = self.objects.remove(&id) {
                self.numbers.remove(&d.number);
                self.held_launchers.remove(&id);
                // A missile goes as a ghost, its effects finishing; so does a quiet impact's.
                match d.missile.take() {
                    Some(driver) => {
                        pyreal_engine::appear::let_go(&mut driver.borrow_mut());
                        d.show = Show::Going { age: 0.0 };
                        let setup = self.setups.get(&id).copied();
                        let viewer = self.viewer;
                        self.ghosts.push(Ghost {
                            drawn: d,
                            driver: Some(driver),
                            setup,
                            viewer,
                        });
                    }
                    None => d.remove(engine),
                }
            }
        }
        self.draw_ghosts(engine, loader, eye, dt);
        self.draw_police_box(engine, loader, ws, eye);
        self.draw_server_boxes(engine, loader, ws, eye, dt);
        // The player.
        match ws.character.as_ref() {
            Some(c) => {
                let id = c.object_id();
                let number = match self.player.as_ref() {
                    Some(p) if self.numbers.get(&p.number) == Some(&id) => p.number,
                    _ => {
                        if let Some(old) = self.player.take() {
                            self.numbers.remove(&old.number);
                            old.remove(engine);
                        }
                        let n = self.new_number(id);
                        self.player = Some(Drawn::new(n));
                        n
                    }
                };
                let _ = number;
                let cell = self.cell_slot(engine, c.position().cell);
                let offset = offset + lift(engine, cell, frame_point(&c.render_frame()) + offset);
                // The body's particles (a level-up's sparks) on the clock its step stamped.
                {
                    let at = frame_point(&c.render_frame()) + offset;
                    let mut d = c.driver_mut();
                    engine.particles.step_object(&mut d, at, eye);
                }
                let driver = c.driver();
                let mut drawn = self.player.take().expect("made above");
                drawn.fade = eyes_fade;
                let kept = loader.keeps(0, self.held_launchers.contains(&id));
                let setup = (!kept).then(|| c.setup_id());
                let skip =
                    Self::take_skin(engine, loader, &self.store, &mut drawn, setup, &driver, 0);
                self.pose(
                    engine,
                    loader,
                    &mut drawn,
                    &driver.part_array,
                    None,
                    &skip,
                    offset,
                    cell,
                    eye,
                );
                let frame = c.render_frame();
                Self::draw_skin(
                    engine, loader, &mut drawn, &driver, &frame, offset, cell, dt,
                );
                let own = Some(c.setup_id());
                self.gather(
                    engine, loader, &driver, own, cell, offset, eye, false, false,
                );
                drop(driver);
                drawn.last = (frame, offset, cell);
                self.player = Some(drawn);
                engine.bodies.push(frame_point(&c.render_frame()) + offset);
            }
            None => {
                if let Some(old) = self.player.take() {
                    self.numbers.remove(&old.number);
                    old.remove(engine);
                }
            }
        }
        // The nearest shadows pool their darkness.
        engine
            .umbrae
            .sort_by(|a, b| a.distance(eye).total_cmp(&b.distance(eye)));
        self.counts.objects = self.objects.len() + usize::from(self.player.is_some());
        self.counts.packed = self.objects.values().filter(|d| d.whole.is_some()).count();
        self.counts.instances = self
            .objects
            .values()
            .chain(self.player.iter())
            .map(|d| d.all_instances().count())
            .sum();
    }

    /// How server object `o`, first seen now, comes into view: at once with the land at log-in
    /// or a teleport's arrival, as its holder does when it is held, else eased in by its kind.
    fn coming(
        &self,
        ws: &WorldState,
        o: &pyreal_client_runtime::world_state::WorldObject,
        driver: &pyreal_animation::MotionDriver,
    ) -> Show {
        if self.arrivals.quiet() || o.is_player {
            return Show::Whole;
        }
        let Some((holder, _)) = o.sim.parent else {
            return Show::coming(Kind::of(driver, o.is_creature));
        };
        match (self.objects.get(&holder), ws.objects.get(&holder)) {
            (Some(h), _) => match h.show {
                c @ Show::Coming { .. } => c,
                _ => Show::Whole,
            },
            // Its holder is new this frame too.
            (None, Some(h)) if h.drawn && !h.is_player => h
                .sim
                .driver
                .try_borrow()
                .map_or(Show::Whole, |d| Show::coming(Kind::of(&d, h.is_creature))),
            _ => Show::Whole,
        }
    }

    /// The Police Box where its visit under way puts it, while the land there is drawn.
    fn draw_police_box(
        &mut self,
        engine: &mut Engine,
        loader: &mut AssetLoader,
        ws: &WorldState,
        eye: Vec3,
    ) {
        let now = pyreal_client_runtime::platform::clock::system_unix_time()
            .map_or(0.0, |t| t.as_secs_f64());
        let visit = self
            .test_visit(ws, now)
            .or_else(|| pyreal_client_runtime::police_box::visit(now));
        let stood = visit.and_then(|v| {
            let at = self.point_of(&v.at, ws);
            let ground = engine.land.as_ref()?.height_at(at.truncate())?;
            let foot = at.with_z(ground);
            let foot = foot + lift(engine, OUTSIDE, foot);
            #[allow(clippy::cast_possible_truncation)] // under six minutes
            let (age, left) = (
                v.age as f32,
                (pyreal_client_runtime::police_box::LASTS - v.age) as f32,
            );
            Some(pyreal_engine::police_box::Stood {
                at: Affine3A::from_translation(foot)
                    * Affine3A::from_rotation_z(-v.heading.to_radians()),
                cell: OUTSIDE,
                number: 0,
                age,
                left,
            })
        });
        self.police_box
            .draw(engine, loader, &self.store, stood, eye);
    }

    /// Notes object `id` of `setup` as the server has it at `at`, or gone: a Police Box comes as
    /// it is made and goes as it is deleted.
    pub fn note_box(
        &mut self,
        id: ObjectId,
        setup: Option<DataId>,
        at: Option<pyreal_primitives::Position>,
    ) {
        let at = at.filter(|_| setup == Some(pyreal_engine::police_box::SETUP));
        match (self.boxes.get_mut(&id), at) {
            (Some(b), Some(at)) if !b.called.is_some_and(|c| c.going()) => b.at = at,
            (_, Some(at)) => {
                if let Some(old) = self.boxes.insert(id, ServerBox::at(at)) {
                    // Made again while it went: the same box, drawn on.
                    let new = self.boxes.get_mut(&id).expect("inserted above");
                    (new.drawn, new.number) = (old.drawn, old.number);
                    if old.number != 0 {
                        self.numbers.insert(old.number, id);
                    }
                }
            }
            (Some(b), None) => b
                .called
                .get_or_insert(pyreal_engine::police_box::Called::new(false))
                .let_go(),
            (None, None) => {}
        }
    }

    /// How server object `id` looks as a Police Box, while it is drawn as one.
    #[must_use]
    pub fn box_look(&self, id: ObjectId) -> Option<pyreal_engine::police_box::Look> {
        let (age, left) = self.boxes.get(&id)?.called?.times();
        Some(pyreal_engine::police_box::look(age, left))
    }

    /// Every box whose object is `gone` goes.
    pub fn let_go_boxes(&mut self, gone: impl Fn(ObjectId) -> bool) {
        let ids: Vec<ObjectId> = self.boxes.keys().copied().filter(|&id| gone(id)).collect();
        for id in ids {
            self.note_box(id, None, None);
        }
    }

    /// The boxes a server made, `dt` seconds on, each where its object stands.
    fn draw_server_boxes(
        &mut self,
        engine: &mut Engine,
        loader: &mut AssetLoader,
        ws: &WorldState,
        eye: Vec3,
        dt: f32,
    ) {
        for (id, mut b) in std::mem::take(&mut self.boxes) {
            let at = self.point_of(&b.at, ws);
            let cell = self.cell_slot(engine, b.at.cell);
            let at = at + lift(engine, cell, at);
            // One first seen far off, or with the land, was there before.
            let stands = self.arrivals.quiet() || at.distance(eye) > BOX_COMES_WITHIN;
            let called = b
                .called
                .get_or_insert(pyreal_engine::police_box::Called::new(stands));
            let (age, left) = called.times();
            let lasts = called.step(dt);
            if called.going() {
                // What is going is no object to pick.
                self.numbers.remove(&b.number);
            } else if b.number == 0 {
                b.number = self.new_number(id);
            }
            if !lasts {
                b.drawn.remove(engine);
                continue;
            }
            let frame = Frame {
                origin: pyreal_primitives::Vec3::new(at.x, at.y, at.z),
                ..b.at.frame
            };
            let stood = pyreal_engine::police_box::Stood {
                at: pyreal_engine::asset::object::frame_affine(&frame),
                cell,
                number: b.number,
                age,
                left,
            };
            b.drawn.draw(engine, loader, &self.store, Some(stood), eye);
            self.boxes.insert(id, b);
        }
    }

    /// A visit beside the player for a test, beginning `PYREAL_POLICE_BOX` seconds after they are
    /// first seen outdoors and again each time it is over.
    fn test_visit(
        &mut self,
        ws: &WorldState,
        now: f64,
    ) -> Option<pyreal_client_runtime::police_box::Visit> {
        use pyreal_client_runtime::police_box::{Visit, LASTS};
        static WAIT: std::sync::OnceLock<Option<f64>> = std::sync::OnceLock::new();
        let wait = (*WAIT.get_or_init(|| {
            let v = std::env::var("PYREAL_POLICE_BOX").ok()?;
            v.parse().ok().filter(|s: &f64| *s >= 0.0)
        }))?;
        if self.box_test.is_none_or(|(_, from)| now >= from + LASTS) {
            let mut at = ws.character.as_ref()?.position();
            if !pyreal_physics::landdefs::is_outdoors(at.cell) {
                return None;
            }
            at.frame.origin.y += 8.0;
            self.box_test = Some((at, now + wait));
        }
        let (at, from) = self.box_test?;
        (now >= from).then_some(Visit {
            at,
            heading: 0.0,
            age: now - from,
        })
    }

    /// The ghosts `dt` seconds on: their models dissolving out where they were, their particles
    /// finishing their lives; each let go once done, or when the viewer's block moves.
    fn draw_ghosts(&mut self, engine: &mut Engine, loader: &mut AssetLoader, eye: Vec3, dt: f32) {
        for mut g in std::mem::take(&mut self.ghosts) {
            g.drawn.show.step(dt);
            let particles = g
                .driver
                .as_ref()
                .is_some_and(|d| !d.borrow().particles.is_empty());
            if g.viewer != self.viewer || g.drawn.show.gone(particles) {
                g.drawn.remove(engine);
                continue;
            }
            let Some(driver) = g.driver.clone() else {
                g.drawn.show_in(engine);
                self.ghosts.push(g);
                continue;
            };
            let (frame, offset, cell) = g.drawn.last;
            {
                let mut d = driver.borrow_mut();
                d.cur_time = pyreal_primitives::ServerTime(d.cur_time.0 + f64::from(dt));
                engine
                    .particles
                    .step_object(&mut d, frame_point(&frame) + offset, eye);
            }
            g.drawn.show_in(engine);
            let driver = driver.borrow();
            engine.particles.show = g.drawn.show;
            self.gather(
                engine, loader, &driver, g.setup, cell, offset, eye, false, false,
            );
            engine.particles.show = Show::Whole;
            if let Some(setup) = g.setup {
                let t = Affine3A::from_translation(offset)
                    * pyreal_engine::asset::object::frame_affine(&frame);
                let lamps = loader.lamps_at(
                    &self.store,
                    setup,
                    &t,
                    cell,
                    g.drawn.number,
                    false,
                    g.drawn.lit,
                );
                let shown = g.drawn.show.light();
                engine.lamps.extend(
                    engine
                        .particles
                        .setup_lamps(&driver, lamps)
                        .into_iter()
                        .map(|mut l| {
                            pyreal_engine::appear::dim(&mut l, shown);
                            l
                        }),
                );
            }
            drop(driver);
            self.ghosts.push(g);
        }
    }

    /// The ground server object `o` clears of cover (its radius) when it is a solid thing standing
    /// on the land outdoors, its foot at `foot`: not a creature, the player or held, nor too small
    /// or too large ([`pyreal_engine::cover::clearing_radius`]).
    fn clearing(
        &mut self,
        engine: &Engine,
        id: ObjectId,
        o: &pyreal_client_runtime::world_state::WorldObject,
        cell: u32,
        foot: Vec3,
        scale: f32,
    ) -> Option<f32> {
        use pyreal_engine::cover::{CLEARING_GROUND, CLEARING_LEAST, CLEARING_MOST};
        let s = o.sim.state;
        if cell != OUTSIDE
            || o.is_player
            || o.is_creature
            || o.sim.parent.is_some()
            || s.is_ethereal()
            || s.is_missile()
            || s.is_hidden()
            || s.is_nodraw()
        {
            return None;
        }
        let ground = engine.land.as_ref()?.height_at(foot.truncate())?;
        if (foot.z - ground).abs() > CLEARING_GROUND {
            return None;
        }
        let setup = *self.setups.get(&id)?;
        let store = &self.store;
        let r = (*self
            .grounds
            .entry(setup.0)
            .or_insert_with(|| pyreal_engine::world::ground_radius(store, setup)))?
            * scale;
        (CLEARING_LEAST..=CLEARING_MOST).contains(&r).then_some(r)
    }

    fn new_number(&mut self, id: ObjectId) -> u32 {
        let n = self.next_number;
        self.next_number = self.next_number.wrapping_add(1).max(SERVER_NUMBERS);
        self.numbers.insert(n, id);
        n
    }

    /// The engine's cell slot for client cell `cell`: its room's when it is a room the engine has,
    /// the outdoors' otherwise.
    fn cell_slot(&self, engine: &Engine, cell: CellId) -> u32 {
        if pyreal_physics::landdefs::is_outdoors(cell) {
            return OUTSIDE;
        }
        engine.cells.slot_of(cell.0).unwrap_or(OUTSIDE)
    }

    /// Makes or lets go of `drawn`'s pack body for `setup` (none for an object the pack keeps)
    /// and `driver`'s look; each part it is drawn in place of.
    fn take_skin(
        engine: &mut Engine,
        loader: &mut AssetLoader,
        store: &RetailDatStore,
        drawn: &mut Drawn,
        setup: Option<DataId>,
        driver: &pyreal_animation::MotionDriver,
        wcid: u32,
    ) -> Vec<bool> {
        let want = setup.and_then(|s| {
            let palettes = pyreal_engine::skin::palettes_of(driver);
            loader
                .skin_for(Some(store), s, &palettes, wcid)
                .map(|(k, _)| k)
        });
        if drawn.skinned.as_ref().map(|b| b.skin) != want {
            if let Some(old) = drawn.skinned.take() {
                old.remove(engine);
            }
            drawn.skinned = want.and_then(|k| {
                pyreal_engine::skin::SkinnedBody::new(engine, loader, k, Some(store))
            });
        }
        let named = drawn
            .skinned
            .as_ref()
            .and_then(|b| loader.pack()?.pack.skins.get(b.skin))
            .map(|k| k.model.rig.parts())
            .unwrap_or_default();
        // A Syrup Elemental's boulders give way to its liquid ([`pyreal_engine::syrup`]).
        let syrup = engine.particles.smoke && pyreal_engine::syrup::is_syrup(driver);
        // An Acid Stream's glob gives way to its head of liquid ([`pyreal_engine::spell_acid`]).
        let glob = engine.particles.acid_bolts() && pyreal_engine::spell_acid::is_glob(driver);
        (0..driver.part_array.parts.len())
            .map(|k| syrup || glob || u16::try_from(k).is_ok_and(|k| named.contains(&k)))
            .collect()
    }

    /// Poses `drawn`'s pack body, if it has one, where `frame` (render space) and `offset` put
    /// the object, `dt` seconds on.
    #[allow(clippy::too_many_arguments)]
    fn draw_skin(
        engine: &mut Engine,
        loader: &AssetLoader,
        drawn: &mut Drawn,
        driver: &pyreal_animation::MotionDriver,
        frame: &Frame,
        offset: Vec3,
        cell: u32,
        dt: f32,
    ) {
        let cell = pyreal_engine::scene::fade_more(cell, drawn.fade);
        let Some(body) = drawn.skinned.as_mut() else {
            return;
        };
        let Some(skin) = loader.pack().and_then(|p| p.pack.skins.get(body.skin)) else {
            return;
        };
        let lift = Affine3A::from_translation(offset);
        let parts: Vec<Affine3A> = pyreal_engine::skin::part_frames(driver)
            .into_iter()
            .map(|p| lift * p)
            .collect();
        let scale = Affine3A::from_scale(Vec3::splat(driver.scale.max(1e-4)));
        let root = lift * pyreal_engine::asset::object::frame_affine(frame) * scale;
        body.update(engine, skin, root, &parts, driver, dt, drawn.number, cell);
        if let Some(i) = body.instance {
            seen_where_it_reaches(engine, i, cell);
        }
    }

    /// The pack's model `whole` (the setup it stands for, its mesh) as `drawn`'s one instance at
    /// `frame`, made again when the model changes; taken away with none.
    fn pose_whole(
        engine: &mut Engine,
        drawn: &mut Drawn,
        whole: Option<(DataId, pyreal_engine::scene::MeshId)>,
        frame: Affine3A,
        word: u32,
    ) {
        match (drawn.whole, whole) {
            (Some((was, i)), Some((s, _))) if was == s => {
                engine.scene.set_transform(i, frame);
                engine.scene.set_cell(i, word);
            }
            (old, new) => {
                if let Some((_, i)) = old {
                    engine.scene.remove_instance(i);
                }
                drawn.whole = new.and_then(|(s, mesh)| {
                    let i = engine
                        .scene
                        .add_dynamic(Instance::at(mesh, frame, drawn.number, word))
                        .ok()?;
                    Some((s, i))
                });
            }
        }
        if let Some((_, i)) = drawn.whole {
            seen_where_it_reaches(engine, i, word);
        }
    }

    /// The parts of `parts` as dynamic instances of `drawn`: rebuilt where a part's dress
    /// changed, moved where it did not; those `smoke` marks drawn as a shadow's smoke, and those
    /// `skip` marks (a pack body's) not at all. A part the pack has a model for is drawn as that
    /// model.
    #[allow(clippy::too_many_arguments)]
    fn pose(
        &mut self,
        engine: &mut Engine,
        loader: &mut AssetLoader,
        drawn: &mut Drawn,
        parts: &pyreal_animation::parts::PartArray,
        smoke: Option<&[bool]>,
        skip: &[bool],
        offset: Vec3,
        cell: u32,
        eye: Vec3,
    ) {
        let n = parts.parts.len();
        if drawn.parts.len() != n {
            for i in drawn.instances.drain(..).flatten() {
                engine.scene.remove_instance(i);
            }
            drawn.parts = vec![None; n];
            drawn.instances = vec![None; n];
        }
        // A part with several looks in the pack takes one by the server's id for the object.
        let pick = self
            .numbers
            .get(&drawn.number)
            .map_or(drawn.number, |o| o.0);
        let creature = drawn.creature;
        let block = drawn.block;
        for (k, p) in parts.parts.iter().enumerate() {
            let hidden =
                pyreal_engine::body::part_hidden(p) || skip.get(k).copied().unwrap_or(false);
            let mut at = part_affine(&p.pos, p.gfxobj_scale);
            at.translation += glam::Vec3A::from(offset);
            // A player's head: its detail by how near it stands (`AssetLoader::head_mesh`).
            // A capped or hooded head keeps the mesh it is worn as, its face given detail near.
            let was_near = matches!(drawn.parts[k], Some((_, _, Some(HeadLevel::Near))));
            let face_at = pyreal_engine::face_detail::is_player_head(&self.store, p.gfxobj_id)
                .then(|| (Vec3::from(at.translation) - eye).length());
            let mut head = None;
            let want = (!hidden).then(|| {
                let mut dress = Dress::of(p.surface_overrides.as_ref());
                dress.smoke = smoke.and_then(|s| s.get(k)).copied().unwrap_or(false);
                dress.matter = drawn.matter.map(|m| m.0);
                dress.eyes = pyreal_engine::eye_glow::lights(
                    &self.store,
                    parts.setup.as_deref(),
                    p.gfxobj_id,
                );
                if let (Some(d), true) = (
                    face_at,
                    pyreal_engine::face_detail::is_bare_head(&self.store, p.gfxobj_id),
                ) {
                    let own = parts.setup.as_ref().and_then(|s| s.parts.get(k)).copied();
                    head = loader.head_mesh(
                        engine,
                        &self.store,
                        p.gfxobj_id,
                        own,
                        &dress,
                        d,
                        was_near,
                    );
                }
                (p.gfxobj_id, dress, head.map(|h| h.1))
            });
            let word = match drawn.matter {
                Some((_, own)) => pyreal_engine::body::part_cell_made(p, cell, own),
                None => pyreal_engine::body::part_cell(p, cell),
            };
            let word = pyreal_engine::scene::fade_more(word, drawn.fade);
            if want != drawn.parts[k] {
                if let Some(i) = drawn.instances[k].take() {
                    engine.scene.remove_instance(i);
                }
                if let Some((gfx, dress, _)) = &want {
                    let mesh = head
                        .map(|h| h.0)
                        .or_else(|| {
                            // Worn in the object's own palette and pictures, as its retail part.
                            let m = loader.pack_object_for(
                                engine,
                                &self.store,
                                *gfx,
                                pick,
                                block,
                                creature,
                            )?;
                            Some(loader.pack_dressed(engine, &self.store, m, dress))
                        })
                        .or_else(|| {
                            let setup = drawn.later?;
                            loader.later_part(engine, &self.store, setup, *gfx)
                        })
                        .or_else(|| {
                            let g = loader.near_of(&self.store, *gfx)?;
                            let own = parts.setup.as_ref().and_then(|s| s.parts.get(k)).copied();
                            let m = loader.mesh_worn(engine, &self.store, g, own, dress)?;
                            loader.link_degrades_dressed(engine, &self.store, m, g, false, dress);
                            Some(m)
                        });
                    drawn.instances[k] = mesh.and_then(|m| {
                        engine
                            .scene
                            .add_dynamic(Instance::at(m, at, drawn.number, word))
                            .ok()
                    });
                }
                drawn.parts[k] = want;
            } else if let Some(i) = drawn.instances[k] {
                engine.scene.set_transform(i, at);
            }
            if let Some(i) = drawn.instances[k] {
                seen_where_it_reaches(engine, i, word);
            }
            if let (Some(d), None, Some(i)) = (face_at, head, drawn.instances[k]) {
                if d < pyreal_engine::world::FACE_REACH {
                    if let Some(m) = engine.scene.instance(i).map(|x| x.mesh) {
                        loader.want_faces(engine, &self.store, m);
                    }
                }
            }
        }
    }

    /// `driver`'s live particles into the next frame's, their pictures made ready first; a
    /// `shadow`'s eyes glow, and a `held` thing's light lights as a held thing's. A fountain's
    /// jets (`setup`'s basin water) are drawn as water.
    #[allow(clippy::too_many_arguments)]
    fn gather(
        &mut self,
        engine: &mut Engine,
        loader: &mut AssetLoader,
        driver: &pyreal_animation::MotionDriver,
        setup: Option<DataId>,
        cell: u32,
        offset: Vec3,
        eye: Vec3,
        shadow: bool,
        held: bool,
    ) {
        // A Rolling Death ball has no emitters, only what it sheds.
        let rolling = pyreal_engine::rolling_death::element(driver).is_some();
        // Nor does a swirl worn as a body.
        let bare = !rolling && engine.particles.disc(driver).is_none();
        if driver.particles.is_empty() && bare || !engine.particles.on {
            return;
        }
        for g in engine.particles.missing_sprites(driver) {
            pyreal_engine::particles::prepare_sprite(engine, loader, &self.store, g);
        }
        for g in engine.particles.missing_boxes(driver) {
            pyreal_engine::particles::prepare_box(&mut engine.particles, &self.store, g);
        }
        if let Some(p) = engine.particles.missing_tint(driver) {
            pyreal_engine::particles::prepare_tint(engine, &self.store, p);
        }
        let none = pyreal_engine::fountains::Pools::default();
        let pools = match setup {
            Some(s) => loader.pools_of(&self.store, s),
            None => &none,
        };
        engine
            .particles
            .gather(driver, cell, offset, eye, shadow, held, pools);
    }
}

/// The graphics objects `driver`'s parts are drawn as.
fn parts_of(driver: &pyreal_animation::MotionDriver) -> impl Iterator<Item = DataId> + '_ {
    driver.part_array.parts.iter().map(|p| p.gfxobj_id)
}

/// Moving instance `i` with cell word `word` seen through the rooms its sphere reaches past its
/// room as well as that room ([`pyreal_engine::cells::CellGraph::body_slot`]), so a head over a
/// bridge's room is not cut off where only the room above shows it.
fn seen_where_it_reaches(engine: &mut Engine, i: u32, word: u32) {
    let home = word & pyreal_engine::scene::CELL_BITS;
    let slot = engine
        .scene
        .instance_sphere(i)
        .map_or(home, |(c, r)| engine.cells.body_slot(home, c, r));
    engine
        .scene
        .set_cell(i, (word & !pyreal_engine::scene::CELL_BITS) | slot);
}

/// Metres `at` into the landblock of `cell`, over the whole world's grid of landblocks.
fn world_metres(cell: u32, at: (f32, f32, f32)) -> Vec3 {
    #[allow(clippy::cast_precision_loss)] // 0 to 255
    let block = |n: u32| (n & 0xFF) as f32 * 192.0;
    Vec3::new(block(cell >> 24) + at.0, block(cell >> 16) + at.1, at.2)
}

/// Whether the server dressed any part of `parts`: another model, picture or palette than its setup's.
fn dressed(parts: &pyreal_animation::parts::PartArray) -> bool {
    let own = parts.setup.as_ref().map(|s| &s.parts);
    parts.parts.iter().enumerate().any(|(k, p)| {
        own.and_then(|o| o.get(k))
            .is_some_and(|&g| g != p.gfxobj_id)
            || !Dress::of(p.surface_overrides.as_ref()).is_plain()
    })
}

/// Whether server object `o` is a missile still in flight, which goes as a ghost if the server
/// deletes it: it is in no hand, its state word says missile and has not hidden it (a spell's
/// impact sets no-draw with its Explode script, and the delete comes five seconds later), and the
/// client's own body for it, where there is one, has touched nothing (contact ends a missile's
/// flight there, which tells an arrow the server deletes as it hits).
fn in_flight(ws: &WorldState, o: &pyreal_client_runtime::world_state::WorldObject) -> bool {
    let s = o.sim.state;
    if o.sim.parent.is_some() || !s.is_missile() || s.is_nodraw() || s.is_hidden() {
        return false;
    }
    ws.character
        .as_ref()
        .zip(o.sim.physics_handle)
        .and_then(|(c, h)| c.world.get(h))
        .is_none_or(|b| b.state.is_missile())
}

/// Where object `o` takes its [`lift`] (client render space): its own place, or that of the body
/// holding it, through holders held in turn, so what is held stays in the hand.
fn stance(ws: &WorldState, o: &pyreal_client_runtime::world_state::WorldObject) -> Vec3 {
    let mut top = o;
    // No chain is longer than the objects there are, so a cycle ends.
    for _ in 0..=ws.objects.len() {
        let Some((holder, _)) = top.sim.parent else {
            return frame_point(&top.frame);
        };
        if ws.player_object_id() == Some(holder) {
            if let Some(c) = ws.character.as_ref() {
                return frame_point(&c.render_frame());
            }
        }
        match ws.objects.get(&holder) {
            Some(h) => top = h,
            None => break,
        }
    }
    frame_point(&o.frame)
}

/// How far a body at engine-space `at`, seen through cell slot `cell`, is drawn above where
/// physics puts it: onto Landscape Smoothing's drawn ground outdoors, nought elsewhere.
fn lift(engine: &Engine, cell: u32, at: Vec3) -> Vec3 {
    if cell != OUTSIDE {
        return Vec3::ZERO;
    }
    Vec3::Z * engine.land.as_ref().map_or(0.0, |l| l.lift(at))
}

/// How far the camera at engine-space `eye` is drawn from where it stands, `feet` (engine space,
/// where physics puts them) the player's it follows outdoors: it rises with the player's body,
/// or by the ground under it, and keeps a little room over the drawn ground.
#[must_use]
pub fn camera_lift(land: &pyreal_engine::land::LandField, eye: Vec3, feet: Option<Vec3>) -> Vec3 {
    if land.drawn.is_empty() {
        return Vec3::ZERO;
    }
    let p = eye.truncate();
    let rise = feet.map_or_else(|| land.drawn_offset(p), |f| land.lift(f));
    let mut z = eye.z + rise;
    if let Some(g) = land.drawn_height(p) {
        z = z.max(g + CAMERA_CLEARANCE);
    }
    Vec3::Z * (z - eye.z)
}

/// The least room the camera keeps over Landscape Smoothing's drawn ground and over the water's
/// waves, metres.
const CAMERA_CLEARANCE: f32 = 0.3;

/// How far the camera at engine-space `eye` is lifted to keep its room over the water's drawn
/// surface there, `surface` (none where no water is drawn). Presentation only: the camera's sweep
/// and the body's place stay retail's.
#[must_use]
pub fn water_lift(eye: Vec3, surface: Option<f32>) -> Vec3 {
    surface.map_or(Vec3::ZERO, |s| {
        Vec3::Z * (s + CAMERA_CLEARANCE - eye.z).max(0.0)
    })
}

/// A frame's origin as a point.
#[must_use]
pub fn frame_point(f: &Frame) -> Vec3 {
    Vec3::new(f.origin.x, f.origin.y, f.origin.z)
}

/// The engine's camera for a client camera `frame` (client render space) moved by `offset`, with
/// vertical field of view `fov_y`, standing in client cell `cell` when it is a room.
#[must_use]
pub fn camera(frame: &Frame, offset: Vec3, fov_y: f32, far: f32, cell: Option<CellId>) -> Camera {
    let q = glam::Quat::from_xyzw(
        frame.rotation.x,
        frame.rotation.y,
        frame.rotation.z,
        frame.rotation.w,
    );
    let q = if q.length_squared() > 0.0 {
        q.normalize()
    } else {
        glam::Quat::IDENTITY
    };
    let f = q * Vec3::Y;
    Camera {
        position: frame_point(frame) + offset,
        yaw: pyreal_primitives::num::math::atan2f(-f.x, f.y),
        pitch: pyreal_primitives::num::math::asinf(f.z.clamp(-1.0, 1.0)),
        fov_y,
        near: 0.05,
        far,
        cell: cell.map(|c| c.0),
    }
}

/// What falls from the sky for the world's weather: on the day's own rain or snow (a rainy day in
/// its sky's hours of rain, a snowy one, or flurries while its sky has them) rain over most land and snow
/// over snowy land, drop by drop, flurries lightly and a blizzard as a storm with no lightning;
/// rain or a storm asked for with `@weather`, rain everywhere; snow asked for, snow everywhere.
#[must_use]
pub fn fall(ws: &WorldState) -> pyreal_engine::weather::Downfall {
    use pyreal_client_runtime::weather::{days_fall, storms, DaysFall, Snowfall, Weather};
    use pyreal_engine::weather::{Downfall, Fall, FLURRIES};
    let form = match ws.weather {
        Weather::Auto => match days_fall(ws) {
            DaysFall::Rain | DaysFall::Storm | DaysFall::Snow(_) => Fall::ByLand,
            DaysFall::Clear | DaysFall::Cloudy => Fall::Nothing,
        },
        Weather::Clear => Fall::Nothing,
        Weather::Rain | Weather::Storm => Fall::Rain,
        Weather::Snow => Fall::Snow,
    };
    if form == Fall::Nothing {
        return Downfall::of(form, false);
    }
    let mut downfall = Downfall::of(form, storms(ws));
    if ws.weather == Weather::Auto {
        match days_fall(ws) {
            DaysFall::Snow(Snowfall::Flurries) => downfall.amount = FLURRIES,
            DaysFall::Snow(Snowfall::Blizzard) => downfall.lightning = false,
            DaysFall::Rain | DaysFall::Storm => downfall.amount = ws.clock.present_rain(),
            _ => {}
        }
    }
    downfall
}

/// The sky's light for the world's clock: the day's group (or the weather asked for) and the
/// time of day (noon while it is always day), its colours cut to bytes for the `retail` look.
#[must_use]
pub fn light(region: &pyreal_engine::world::Region, ws: &WorldState, retail: bool) -> SkyLight {
    let time = if ws.always_daylight {
        0.5
    } else {
        ws.clock.present_time_of_day
    };
    use pyreal_client_runtime::weather::{Snowfall, Weather};
    use pyreal_world_render::sky::DayKind;
    let asked = match ws.weather {
        Weather::Auto => None,
        Weather::Clear => Some(DayKind::Clear),
        // Snow asked for draws a snowy day where the region has one.
        Weather::Snow if has_day(region, DayKind::Snowy) => Some(DayKind::Snowy),
        _ => Some(DayKind::Rainy),
    };
    let group = region
        .sky_info
        .as_ref()
        .and_then(|sky| {
            let present = pyreal_world_render::sky::drawn_day_group(
                region,
                ws.clock.current_year,
                ws.clock.current_day,
                asked,
            )?;
            sky.day_groups.iter().position(|g| std::ptr::eq(g, present))
        })
        .unwrap_or(0);
    let mut light = if retail {
        SkyLight::at_retail(region, group, time)
    } else {
        SkyLight::at(region, group, time)
    };
    // A day its sky makes snowy whatever its name: a blizzard's haze and held fog, a snowy
    // day's grey.
    match ws.clock.day_snow(group).map(|s| s.fall) {
        Some(Snowfall::Blizzard) => light.weather = pyreal_engine::sky::Weather::Blizzard,
        Some(Snowfall::Snow) if light.weather != pyreal_engine::sky::Weather::Blizzard => {
            light.weather = pyreal_engine::sky::Weather::Rainy;
        }
        _ => {}
    }
    light
}

/// Whether `region` has a day group of `kind`.
fn has_day(region: &pyreal_engine::world::Region, kind: pyreal_world_render::sky::DayKind) -> bool {
    region
        .sky_info
        .as_ref()
        .is_some_and(|sky| sky.day_groups.iter().any(|g| kind.is(g)))
}

/// The volumetric clouds' knobs with what `@clouds` has asked for in place of their own.
#[must_use]
pub fn cloud_knobs(
    asked: &pyreal_client_runtime::clouds::Clouds,
) -> pyreal_engine::clouds::CloudKnobs {
    use pyreal_client_runtime::clouds::{CloudOption as O, OPTIONS};
    let mut k = pyreal_engine::clouds::CloudKnobs::default();
    for option in OPTIONS {
        let Some(v) = asked.get(option) else {
            continue;
        };
        let knob = match option {
            O::Cover => &mut k.cover,
            O::Speed => &mut k.speed,
            O::Height => &mut k.height,
            O::Depth => &mut k.depth,
            O::Size => &mut k.size,
            O::Detail => &mut k.detail,
            O::Light => &mut k.light,
            O::Shade => &mut k.shade,
            O::Shadows => &mut k.shadows,
        };
        *knob = v;
    }
    k
}

/// How much of each moon's face is drawn lit `days` into the calendar, by its graphics object:
/// what `@moon` forces, or the calendar's.
#[must_use]
pub fn moon_phases(asked: &pyreal_client_runtime::moon::Moons, days: f64) -> [(u32, f32); 2] {
    pyreal_client_runtime::moon::MOONS.map(|m| (m.gfx(), asked.phase(m, days)))
}

#[cfg(test)]
mod moon_tests {
    use pyreal_client_runtime::moon::{calendar_days, Moon, MoonCommand as C, Moons, MOONS};

    #[test]
    fn the_moons_are_drawn_at_the_phase_asked_for_or_the_calendars() {
        let days = calendar_days(12, 200, 0.25);
        let mut asked = Moons::default();
        let calendar = super::moon_phases(&asked, days);
        for (m, (gfx, lit)) in MOONS.iter().zip(calendar) {
            assert_eq!((gfx, lit), (m.gfx(), m.calendar_phase(days)));
        }
        assert_ne!(
            calendar[0].1, calendar[1].1,
            "each moon keeps its own month"
        );
        asked.obey(C::Set(Some(Moon::Albarel), 0.0));
        let forced = super::moon_phases(&asked, days);
        assert_eq!(forced[0], calendar[0], "Rez'arel keeps the calendar's");
        assert_eq!(forced[1], (Moon::Albarel.gfx(), 0.0));
        asked.obey(C::Unset(Moon::Albarel));
        assert_eq!(super::moon_phases(&asked, days), calendar);
    }
}

#[cfg(test)]
mod cloud_tests {
    use pyreal_client_runtime::clouds::{CloudOption as O, Clouds, CloudsCommand as C};

    #[test]
    fn the_clouds_asked_for_replace_the_knobs_and_reset_returns_to_them() {
        let own = pyreal_engine::clouds::CloudKnobs::default();
        let mut asked = Clouds::default();
        assert_eq!(super::cloud_knobs(&asked), own, "nothing asked for");
        asked.obey(C::Set(O::Cover, 0.0));
        asked.obey(C::Set(O::Size, 3.0));
        asked.obey(C::Set(O::Height, 2500.0));
        let k = super::cloud_knobs(&asked);
        assert_eq!((k.cover, k.size, k.height), (0.0, 3.0, 2500.0));
        assert_eq!(k.light, own.light, "what is not asked for stays the knob's");
        asked.obey(C::Reset);
        assert_eq!(super::cloud_knobs(&asked), own);
    }
}

#[cfg(test)]
mod snow_day_tests {
    use pyreal_assets::region::{DaySnow, SkyDayPreset, SkyInfo, SkyObject, SkyTime, Snowfall};
    use pyreal_client_runtime::weather::Weather;
    use pyreal_engine::sky::Weather as Sky;
    use pyreal_engine::weather::{Fall, FLURRIES};
    use pyreal_primitives::DataId;

    fn sky_object(gfx: u32, begin: f32, end: f32) -> SkyObject {
        SkyObject {
            begin_time: begin,
            end_time: end,
            begin_angle: 0.0,
            end_angle: 0.0,
            tex_velocity: (0.0, 0.0),
            default_gfx_object: DataId(gfx),
            default_pes_object: DataId(0),
            properties: 1,
        }
    }

    /// A region of `days` (name and sky objects), each lit by one white noon, a hundred
    /// seconds long.
    fn region_of(days: Vec<(&str, Vec<SkyObject>)>) -> pyreal_assets::Region {
        let mut region = pyreal_audio::testing::test_region();
        region.game_time.day_length = 100.0;
        region.game_time.days_per_year = 360;
        region.game_time.times_of_day = vec![pyreal_assets::region::TimeOfDay {
            begin: 0.0,
            is_night: 0,
            name: "Darktide".into(),
        }];
        let noon = SkyTime {
            begin: 0.0,
            dir_bright: 1.0,
            dir_heading: 0.0,
            dir_pitch: 60.0,
            dir_color: 0x00FF_FFFF,
            amb_bright: 0.5,
            amb_color: 0x00FF_FFFF,
            min_world_fog: 10.0,
            max_world_fog: 150.0,
            world_fog_color: 0x00DC_DFE6,
            world_fog: 1,
            sky_obj_replace: Vec::new(),
        };
        region.sky_info = Some(SkyInfo {
            tick_size: 1.0,
            light_tick_size: 1.0,
            day_groups: days
                .into_iter()
                .map(|(name, sky_objects)| SkyDayPreset {
                    chance_of_occur: 1.0,
                    day_name: name.into(),
                    sky_objects,
                    sky_time: vec![noon.clone()],
                })
                .collect(),
        });
        region
    }

    /// AC1999's Sudden Season sky, the snowfall setups read as its sky reader reads them. The
    /// last day's name says nothing; its sky says blizzard.
    fn sudden_season() -> (
        pyreal_assets::Region,
        pyreal_client_runtime::world_state::WorldState,
    ) {
        let region = region_of(vec![
            ("Sunny", Vec::new()),
            ("Cloudy", vec![sky_object(0x0200_FE02, 0.3, 0.6)]),
            ("Snowy", vec![sky_object(0x0200_FE01, 0.0, 0.0)]),
            ("Blizzard", vec![sky_object(0x0200_FE03, 0.0, 0.0)]),
            ("Whiteout", vec![sky_object(0x0200_FE03, 0.0, 0.0)]),
        ]);
        let mut ws = pyreal_client_runtime::world_state::WorldState::new(
            &region,
            &pyreal_client_runtime::scene::SceneConfig::default(),
        );
        let sky = |id: DataId| match id.0 {
            0x0200_FE01 => Some(Snowfall::Snow),
            0x0200_FE02 => Some(Snowfall::Flurries),
            0x0200_FE03 => Some(Snowfall::Blizzard),
            _ => None,
        };
        ws.clock.see_sky_snow(
            region
                .sky_info
                .as_ref()
                .unwrap()
                .day_groups
                .iter()
                .map(|g| DaySnow::of(g, sky))
                .collect(),
        );
        (region, ws)
    }

    /// The world's clock set to the first day named `name`, at `time` of it, on a calendar of
    /// hundred-second days.
    fn on_day(ws: &mut pyreal_client_runtime::world_state::WorldState, name: &str, time: f64) {
        on_day_of(ws, name, time, 100.0);
    }

    /// [`on_day`] on a calendar of `day`-second days.
    fn on_day_of(
        ws: &mut pyreal_client_runtime::world_state::WorldState,
        name: &str,
        time: f64,
        day: f64,
    ) {
        for d in 0..360 {
            ws.clock.use_time(1_000_000.0 + (f64::from(d) + time) * day);
            if ws.clock.present_day_name() == Some(name) {
                return;
            }
        }
        panic!("no {name} day in a year");
    }

    #[test]
    fn a_snowy_day_snows_by_land_and_a_blizzard_storms_without_lightning() {
        let (region, mut ws) = sudden_season();
        on_day(&mut ws, "Snowy", 0.5);
        let snowy = super::fall(&ws);
        assert_eq!(
            (snowy.fall, snowy.storm, snowy.amount),
            (Fall::ByLand, false, 1.0)
        );
        assert_eq!(super::light(&region, &ws, false).weather, Sky::Rainy);
        for blizzard in ["Blizzard", "Whiteout"] {
            on_day(&mut ws, blizzard, 0.5);
            let d = super::fall(&ws);
            assert_eq!(
                (d.fall, d.storm, d.lightning),
                (Fall::ByLand, true, false),
                "{blizzard}"
            );
            let light = super::light(&region, &ws, false);
            assert_eq!(light.weather, Sky::Blizzard, "{blizzard}");
            assert_eq!((light.fog_start, light.fog_end), (10.0, 150.0));
        }
        on_day(&mut ws, "Sunny", 0.5);
        assert_eq!(super::fall(&ws).fall, Fall::Nothing);
    }

    #[test]
    fn a_cloudy_day_has_light_flurries_only_in_its_skys_window() {
        let (region, mut ws) = sudden_season();
        on_day(&mut ws, "Cloudy", 0.45);
        let flurries = super::fall(&ws);
        assert_eq!(
            (flurries.fall, flurries.storm, flurries.amount),
            (Fall::ByLand, false, FLURRIES)
        );
        assert_eq!(super::light(&region, &ws, false).weather, Sky::Cloudy);
        for outside in [0.1, 0.8] {
            on_day(&mut ws, "Cloudy", outside);
            assert_eq!(super::fall(&ws).fall, Fall::Nothing, "{outside}");
        }
    }

    #[test]
    fn snow_asked_for_draws_a_snowy_day_where_the_region_has_one() {
        let (region, mut ws) = sudden_season();
        on_day(&mut ws, "Sunny", 0.5);
        ws.weather = Weather::Snow;
        let light = super::light(&region, &ws, false);
        let groups = &region.sky_info.as_ref().unwrap().day_groups;
        assert_eq!(groups[light.group].day_name, "Snowy");
        assert_eq!(super::fall(&ws).fall, Fall::Snow);
    }

    #[test]
    fn the_shipped_days_fall_and_light_as_before() {
        let region = region_of(vec![
            ("Sunny", Vec::new()),
            ("Clear", Vec::new()),
            ("Cloudy", Vec::new()),
            ("Rainy", Vec::new()),
        ]);
        let mut ws = pyreal_client_runtime::world_state::WorldState::new(
            &region,
            &pyreal_client_runtime::scene::SceneConfig::default(),
        );
        for (name, falls) in [
            ("Sunny", Fall::Nothing),
            ("Clear", Fall::Nothing),
            ("Cloudy", Fall::Nothing),
            ("Rainy", Fall::ByLand),
        ] {
            on_day(&mut ws, name, 0.5);
            let d = super::fall(&ws);
            assert_eq!(
                (d.fall, d.amount, d.lightning),
                (falls, 1.0, true),
                "{name}"
            );
            assert_eq!(
                super::light(&region, &ws, false).weather,
                Sky::of(name),
                "{name}"
            );
        }
        // Snow asked for on a region with no snowy day draws its rainy one, as before.
        ws.weather = Weather::Snow;
        let light = super::light(&region, &ws, false);
        assert_eq!(
            region.sky_info.as_ref().unwrap().day_groups[light.group].day_name,
            "Rainy"
        );
    }

    // Oracle: each era's own Region. `get_sky` gives the curtains of rain retail shows, and the
    // hours below were read from the records by hand (day group, time, whether it rains, whether
    // it thunders).
    #[test]
    #[cfg_attr(
        not(feature = "retail-dats"),
        ignore = "reads the retail dats: --features retail-dats"
    )]
    fn rain_and_thunder_keep_retails_days_and_hours_in_every_era() {
        type Open = fn() -> pyreal_dat::RetailDatStore;
        type Hours = &'static [(usize, f32, bool, bool)];
        let eras: [(&str, Open, usize, Hours); 3] = [
            (
                "End of Retail",
                pyreal_dat::testing::open_store_or_fail,
                8,
                &[
                    (3, 0.1, true, true),
                    (3, 0.5, true, false),
                    (3, 0.45, true, true),
                    (3, 0.75, true, false),
                    (18, 0.1, true, true),
                    (18, 0.5, false, false),
                    (18, 0.95, true, true),
                ],
            ),
            (
                "2005",
                pyreal_dat::testing::open_classic_store_or_fail,
                8,
                &[
                    (3, 0.1, true, true),
                    (3, 0.25, false, false),
                    (3, 0.5, true, false),
                    (3, 0.75, false, false),
                    (18, 0.5, false, false),
                    (18, 0.95, true, true),
                ],
            ),
            (
                "1999",
                pyreal_dat::testing::open_launch_store_or_fail,
                3,
                &[
                    (4, 0.1, true, true),
                    (4, 0.5, false, false),
                    (5, 0.5, false, false),
                    (5, 0.75, true, false),
                    (6, 0.1, false, false),
                    (6, 0.9, true, true),
                ],
            ),
        ];
        for (set, open, rainy, by_hand) in eras {
            let region = pyreal_world_data::landblock::load_region(&open()).expect("the region");
            let groups = &region.sky_info.as_ref().expect("a sky").day_groups;
            let named = groups.iter().filter(|g| g.day_name.contains("Rain"));
            assert_eq!(named.count(), rainy, "{set}: rainy day groups");
            let shown = |group: usize, time: f32| {
                pyreal_world_render::sky::get_sky(&groups[group], time)
                    .iter()
                    .filter(|p| p.gfx_id.0 != 0 && p.tex_velocity.1.abs() >= 1.0)
                    .map(|p| 1.0 - p.transparent / 100.0)
                    .fold(0.0f32, f32::max)
            };
            let thunders = |group: usize, time: f32| {
                pyreal_world_render::sky::get_sky(&groups[group], time)
                    .iter()
                    .any(|p| matches!(p.gfx_id.0, 0x0200_0BA6 | 0x0200_058B))
            };
            for &(group, time, rains, storms) in by_hand {
                assert_eq!(
                    thunders(group, time),
                    storms,
                    "{set}: thunder, {group} at {time}"
                );
                assert_eq!(
                    shown(group, time) > 0.0,
                    rains,
                    "{set}: group {group} at {time}"
                );
            }
            let mut ws = pyreal_client_runtime::world_state::WorldState::new(
                &region,
                &pyreal_client_runtime::scene::SceneConfig::default(),
            );
            let length = f64::from(region.game_time.day_length);
            for step in 0..360 * 48 {
                ws.clock
                    .use_time(1_000_000.0 + f64::from(step) * length / 48.0);
                let group = pyreal_assets::region::calc_present_day_group(
                    ws.clock.current_year,
                    region.game_time.days_per_year,
                    ws.clock.current_day,
                    groups.len(),
                );
                let time = ws.clock.present_time_of_day;
                let want = shown(group, time);
                let d = super::fall(&ws);
                let falls = if d.fall == Fall::Nothing {
                    0.0
                } else {
                    d.amount
                };
                assert!(
                    (falls - want).abs() < 1e-4,
                    "{set}: group {group} at {time}: {falls} for retail's {want}"
                );
                assert_eq!(
                    d.storm,
                    thunders(group, time),
                    "{set}: a storm, group {group} at {time}"
                );
            }
        }
    }

    // Oracle: each era's own Region, with a server's winter laid over it: every land type on
    // snow's ground (as winter-from-region reads it) and the rainy days renamed snow days.
    #[test]
    #[cfg_attr(
        not(feature = "retail-dats"),
        ignore = "reads the retail dats: --features retail-dats"
    )]
    fn a_winter_regions_snow_days_fall_as_snow_over_its_land() {
        use pyreal_engine::weather::{snowy_types, Downfall};
        type Open = fn() -> pyreal_dat::RetailDatStore;
        let eras: [(&str, Open); 3] = [
            ("End of Retail", pyreal_dat::testing::open_store_or_fail),
            ("2005", pyreal_dat::testing::open_classic_store_or_fail),
            ("1999", pyreal_dat::testing::open_launch_store_or_fail),
        ];
        for (set, open) in eras {
            let mut region =
                pyreal_world_data::landblock::load_region(&open()).expect("the region");
            let land = pyreal_engine::snowed::land_types(&region);
            pyreal_engine::snowed::lay_snow(&mut region, &land);
            let groups = &mut region.sky_info.as_mut().expect("a sky").day_groups;
            let rainy: Vec<usize> = (0..groups.len())
                .filter(|&i| groups[i].day_name.contains("Rain"))
                .collect();
            for (k, &i) in rainy.iter().enumerate() {
                let blizzard = k + 1 == rainy.len();
                groups[i].day_name = if blizzard { "Blizzard" } else { "Snowy" }.into();
            }
            let mask = snowy_types(&region);
            for t in &land {
                assert!(mask & (1 << t) != 0, "{set}: land type {t} is snowy");
            }
            let mut ws = pyreal_client_runtime::world_state::WorldState::new(
                &region,
                &pyreal_client_runtime::scene::SceneConfig::default(),
            );
            let length = f64::from(region.game_time.day_length);
            for (day, storm) in [("Snowy", false), ("Blizzard", true)] {
                on_day_of(&mut ws, day, 0.5, length);
                let d = super::fall(&ws);
                assert_eq!(
                    (d.fall, d.storm, d.lightning),
                    (Fall::ByLand, storm, !storm),
                    "{set}: {day}"
                );
                // Over the snowed land the share round the eye is whole: all of it snow.
                assert_eq!(d.target(true, 1.0), (1.0, 1.0), "{set}: {day}");
                assert_ne!(d, Downfall::of(Fall::Nothing, false), "{set}: {day}");
            }
        }
    }
}
