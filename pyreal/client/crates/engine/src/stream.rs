//! The land streamed block by block as the eye moves, with no reload.
//!
//! The exact land is a square of blocks round a centre block: each block's rooms, ground,
//! statics, buildings and scenery, placed by [`crate::world`]'s per-block steps; past it the far
//! terrain and, out to [`crate::world::far_tree_rings`] more, the art pack's trees as cards,
//! thinned past [`crate::world::FAR_TREE_BLOCKS`].
//!
//! - **Planning** (decoding the landblock, its information and rooms, generating its scenery, the
//!   far terrain's field and the land field) runs on worker threads, with no device.
//! - **Placing** (meshes, pictures and instances into the pools) runs on the frame's thread, a
//!   step at a time (rooms, ground, statics, scenery in runs a couple of milliseconds long) within
//!   a budget of milliseconds a frame, nearest block first; more of it as the eye nears the drawn
//!   square's edge.
//! - When the eye goes past the centre block (and a cell beyond, so walking along a block line
//!   does not swing it back and forth), the square round the eye's block is loaded (a block or two
//!   further on the way a fast eye flies): its new blocks are placed while the old square is still
//!   drawn (their ground waits), and once they and the land field are ready, the switch is made
//!   at once: the ground of the new square drawn, the blocks left behind taken out, the land field
//!   swapped and the far terrain's hole moved to the new square. A far field takes long to make at
//!   a long reach, so the drawn one serves the square wherever it goes; a new one is asked for
//!   (one at a time) once the square has gone a little way, and drawn when it comes. Only a jump
//!   with no far terrain drawn waits for one.
//!   Then, past the [`crate::evict::Budget`], what nothing draws any more is freed.
//! - The far trees are asked for nearest first, [`TREE_JOBS`] at a time, behind the square's own
//!   work; those for blocks flown past are taken back before a planner starts them.
//! - **Render space** is metres from an origin block's south-west corner. It stays put while the
//!   eye travels, until the square's centre is [`REBASE`] blocks from it; then the origin moves to
//!   the centre and everything placed moves with it (instances, rooms and their cut volumes,
//!   lamps, particles, the far terrain and the land field), with nothing loaded again, so no
//!   position is ever more than a few kilometres from the origin and f32 keeps millimetres.
//! - Only the player's block is planned with its dungeon: the rest leave out the rooms sealed off
//!   from outdoors. A player found in a room left out has the square loaded again round them.
//! - A jump past the square (a teleport, a portal, a dungeon) loads the square round the new
//!   place at once, its blocks planned on every worker, beside the drawn far terrain (a new one
//!   drawn when it comes); the far trees follow over the next frames.
//!   With [`Stream::staged`] set (portal space covers the screen), the jump is placed a step at a
//!   time instead, nearest block first, and drawn once the whole square is in.
//! - The far landmarks ([`crate::landmarks`]) are gathered per block out to the far terrain's
//!   reach, placed when their block is in range and outside the placed square, judged again when
//!   the square moves, and taken out when their block leaves or its own statics are placed.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Instant;

use glam::{Affine3A, Vec2, Vec3};
use pyreal_dat::RetailDatStore;
use pyreal_primitives::DataId;

use crate::evict::{Budget, PoolUse};
use crate::far::FarField;
use crate::land::LandField;
use crate::landmarks::{Landmark, Rule};
use crate::world::{self, Area, AssetLoader, BlockPlan, PlacedGround, Planner, Prefetch, Region};
use crate::Engine;

/// Blocks the square's centre may be from render space's origin before the origin moves to it.
pub const REBASE: i32 = 8;
/// How far past the centre block's edge the eye goes before the square follows it, metres.
pub const MARGIN: f32 = 24.0;
/// Blocks short of the square's edge the eye may go before a square being placed is given up for
/// one round the eye.
const KEEP_SLACK: i32 = 2;
/// How much nearer than the square's edge the trees reach their cards, metres: the eye stands a
/// little off the body the square follows.
const CARD_SLACK: f32 = 16.0;
/// Blocks the land for the picture from above is made past what the picture shows, so a walk goes
/// on a while before it is made again.
const ABOVE_SLACK: i32 = 4;
/// Scenery objects placed in one step.
const SCENERY_RUN: usize = 48;
/// A step of statics, scenery or far trees stops once it has taken this long, ms: one heavy
/// building or a grove of new trees is a step's worth alone.
const STEP_MS: f32 = 2.0;
/// Far blocks' trees asked of the planners at once, nearest first; more as they come back.
const TREE_JOBS: usize = 64;
/// Far blocks' landmarks asked of the planners at once, nearest first.
const MARK_JOBS: usize = 256;
/// Blocks a second the eye flies at before the square is placed ahead of it.
const LEAD_SPEED: f32 = 1.5;
/// Metres a second past which the eye jumped rather than flew.
const MOST_EYE_SPEED: f32 = 4000.0;
/// Updates in a row the eye must fly fast for before the square leads it: a jump is one.
const LEAD_UPDATES: u32 = 8;
/// The least time between evictions asked for by bodies dressed in place.
pub const DRESSED_EVICT_EVERY: std::time::Duration = std::time::Duration::from_secs(2);
/// Worker threads planning blocks.
const WORKERS: usize = 3;

type Block = (i32, i32);
/// A block's scenery: each object and where it stands in the block.
type Scenery = Vec<(DataId, Affine3A)>;
/// The planners' queues (the square's, the far trees') and their wake-up.
type Queues = (Mutex<(VecDeque<Job>, VecDeque<Job>)>, Condvar);

/// What the streaming has done, for the report and the tests.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct StreamStats {
    /// Squares loaded at once (the first, a teleport's).
    pub full_loads: u64,
    /// Switches to a new square streamed in.
    pub switches: u64,
    pub rebases: u64,
    pub blocks_placed: u64,
    pub blocks_removed: u64,
    pub tree_blocks: usize,
    /// Far landmarks drawn, and the far blocks holding them.
    pub landmarks: usize,
    pub landmark_blocks: usize,
    /// The last full load and the last switch, ms.
    pub full_load_ms: f64,
    pub switch_ms: f64,
    /// This frame's placing, ms, and the longest single step ever.
    pub frame_ms: f64,
    pub worst_step_ms: f64,
    /// What the longest step was, and its block.
    pub worst_step: (&'static str, (i32, i32)),
    /// What the last step was.
    step: (&'static str, (i32, i32)),
    pub evictions: u64,
    pub evicted: crate::evict::Evicted,
    /// Blocks waiting for their plans or to be placed.
    pub pending: usize,
    /// Far blocks whose trees are asked for and planned, not yet placed.
    pub trees_asked: usize,
    pub trees_planned: usize,
    /// Blocks asked of the planners and not yet back, plans back and not yet placed, and jobs
    /// waiting in the planners' queues.
    pub asked: usize,
    pub planned: usize,
    pub queued: usize,
    /// This frame's work, ms: choosing a new square, a load at once (and the part of it spent
    /// waiting on the planners), placing, the switch and freeing; and the steps taken.
    pub frame_retarget_ms: f32,
    pub frame_load_ms: f32,
    pub frame_wait_ms: f32,
    pub frame_place_ms: f32,
    pub frame_switch_ms: f32,
    pub frame_evict_ms: f32,
    pub frame_steps: u32,
}

impl StreamStats {
    /// What the last step of placing was.
    #[must_use]
    pub fn last_step(&self) -> &'static str {
        self.step.0
    }
}

enum Job {
    /// A block of the square, its pictures decoded ahead (not for a square loaded at once, which
    /// waits for its plans), and then whether it is planned whole, its dungeon with it.
    Block(u64, Block, bool, bool),
    /// A far block's trees, their feet on the far terrain's levels about it.
    Trees(u64, Block, std::ops::RangeInclusive<u32>),
    /// A far block's landmarks under the rule.
    Marks(u64, Block, Rule),
    /// The far field round a block, out so far, its landmarks under the rule standing on their
    /// ground with the finest level drawn to the range given.
    Far(u64, Area, Block, i32, Rule, f32),
    /// The ground round a block, out so far, for the picture from above.
    Above(u64, Area, Block, i32),
    Land(u64, Vec<crate::land::BlockLand>, Block, usize, Vec2, Block),
}

enum Done {
    Block(u64, Box<BlockPlan>),
    Trees(u64, Block, Vec<(DataId, Affine3A)>),
    Marks(u64, Block, Vec<Landmark>),
    /// A far field round a block, planned in render space round the origin block given.
    Far(u64, Block, u16, Box<FarField>),
    /// The same for the picture from above, with how far out it was asked for.
    Above(u64, (Block, i32), u16, Box<FarField>),
    Land(u64, Block, Box<LandField>),
}

/// The planning threads: two queues (the square's blocks and fields first, the far trees after),
/// answers by channel.
struct Workers {
    queues: Arc<Queues>,
    stop: Arc<AtomicBool>,
    /// Landscape Smoothing's strength (0 off): the planners work out each block's drawn offset.
    smooth: Arc<AtomicU8>,
    /// Ground Landscape Smoothing leaves as retail has it besides ([`Planner::keeping`]).
    kept: Arc<Mutex<Arc<Vec<pyreal_terrain::land::drawn::Pin>>>>,
    done: mpsc::Receiver<Done>,
    threads: Vec<std::thread::JoinHandle<()>>,
}

impl Workers {
    fn new(store: &Arc<RetailDatStore>, region: &Arc<Region>, prefetch: &Arc<Prefetch>) -> Self {
        let queues = Arc::new((
            Mutex::new((VecDeque::new(), VecDeque::new())),
            Condvar::new(),
        ));
        let stop = Arc::new(AtomicBool::new(false));
        let smooth = Arc::new(AtomicU8::new(0));
        let kept = Arc::new(Mutex::new(Arc::default()));
        let (tx, done) = mpsc::channel();
        let threads = (0..WORKERS)
            .filter_map(|k| {
                let (queues, stop, tx) = (Arc::clone(&queues), Arc::clone(&stop), tx.clone());
                let (store, region) = (Arc::clone(store), Arc::clone(region));
                let (prefetch, smooth) = (Arc::clone(prefetch), Arc::clone(&smooth));
                let kept = Arc::clone(&kept);
                std::thread::Builder::new()
                    .name(format!("land planner {k}"))
                    .spawn(move || {
                        work(
                            &queues, &stop, &smooth, &kept, &tx, &store, &region, &prefetch,
                        );
                    })
                    .ok()
            })
            .collect();
        Self {
            queues,
            stop,
            smooth,
            kept,
            done,
            threads,
        }
    }

    fn ask(&self, job: Job, urgent: bool) {
        let (lock, wake) = &*self.queues;
        if let Ok(mut q) = lock.lock() {
            if urgent {
                q.0.push_back(job);
            } else {
                q.1.push_back(job);
            }
            wake.notify_one();
        }
    }

    /// Takes the far trees' jobs not yet started whose blocks `keep` no longer wants out of the
    /// queue; their blocks.
    fn drop_trees(&self, keep: impl Fn(Block) -> bool) -> Vec<Block> {
        let mut gone = Vec::new();
        if let Ok(mut q) = self.queues.0.lock() {
            q.1.retain(|j| match j {
                Job::Trees(_, b, _) if !keep(*b) => {
                    gone.push(*b);
                    false
                }
                _ => true,
            });
        }
        gone
    }

    /// Jobs waiting to be started.
    fn queued(&self) -> usize {
        self.queues.0.lock().map_or(0, |q| q.0.len() + q.1.len())
    }

    /// Drops every job not yet started.
    fn clear(&self) {
        if let Ok(mut q) = self.queues.0.lock() {
            q.0.clear();
            q.1.clear();
        }
    }
}

impl Drop for Workers {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.clear();
        self.queues.1.notify_all();
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn work(
    queues: &Queues,
    stop: &AtomicBool,
    smooth: &AtomicU8,
    kept: &Mutex<Arc<Vec<pyreal_terrain::land::drawn::Pin>>>,
    tx: &mpsc::Sender<Done>,
    store: &RetailDatStore,
    region: &Region,
    prefetch: &Prefetch,
) {
    let mut planner = Planner::new(region);
    let mut smoothing = 0;
    let mut pins: Arc<Vec<pyreal_terrain::land::drawn::Pin>> = Arc::default();
    // ORDER-OK: a memo, looked up only.
    let mut seen = HashSet::new();
    // ORDER-OK: a memo, looked up only.
    let mut sizes = HashMap::new();
    let mut scenery: Option<crate::landmarks::Scenery> = None;
    loop {
        let job = {
            let Ok(mut q) = queues.0.lock() else {
                return;
            };
            loop {
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                if let Some(j) = q.0.pop_front().or_else(|| q.1.pop_front()) {
                    break j;
                }
                q = match queues.1.wait(q) {
                    Ok(q) => q,
                    Err(_) => return,
                };
            }
        };
        let level = smooth.load(Ordering::Relaxed);
        let now = kept
            .lock()
            .map_or_else(|_| Arc::clone(&pins), |k| Arc::clone(&k));
        if level != smoothing || !Arc::ptr_eq(&now, &pins) {
            smoothing = level;
            pins = now;
            planner = Planner::new(region)
                .smoothing(level)
                .keeping(Arc::clone(&pins));
        }
        let done = match job {
            Job::Block(g, b, ahead, whole) => {
                let plan = planner.block_for(store, region, b, whole);
                // Its pictures decoded here, before it is handed over to be placed.
                if ahead {
                    prefetch.block(store, &plan, &mut seen);
                }
                Done::Block(g, Box::new(plan))
            }
            Job::Trees(g, b, levels) => {
                Done::Trees(g, b, planner.far_trees(store, region, b, levels))
            }
            Job::Marks(g, b, rule) => {
                let scenery = scenery.get_or_insert_with(|| crate::landmarks::Scenery::of(store));
                Done::Marks(
                    g,
                    b,
                    crate::landmarks::gather(store, b, rule, scenery, &mut sizes),
                )
            }
            Job::Far(g, area, centre, radius, rule, first) => {
                let mut field = world::far_field_round(store, region, area, centre, radius);
                field.smooth = smoothing > 0;
                if rule != Rule::Off {
                    let scenery =
                        scenery.get_or_insert_with(|| crate::landmarks::Scenery::of(store));
                    let marks = world::landmark_footings(
                        store, area, centre, radius, rule, scenery, &mut sizes,
                    );
                    field.pin_landmarks(marks, first);
                }
                field.prepare();
                Done::Far(g, centre, area.center, Box::new(field))
            }
            Job::Above(g, area, centre, radius) => {
                let mut field = world::far_field_round(store, region, area, centre, radius);
                field.smooth = smoothing > 0;
                field.prepare();
                Done::Above(g, (centre, radius), area.center, Box::new(field))
            }
            Job::Land(g, lands, first, blocks, origin, centre) => {
                let refs: Vec<&crate::land::BlockLand> = lands.iter().collect();
                Done::Land(
                    g,
                    centre,
                    Box::new(world::land_field(&refs, first, blocks, origin)),
                )
            }
        };
        if tx.send(done).is_err() {
            return;
        }
    }
}

/// One placed block of the square: what to take out again.
#[derive(Debug, Default)]
struct Near {
    rooms: Vec<u32>,
    instances: Vec<u32>,
    /// The runs of object numbers its placements took, `lo..hi` each.
    objects: Vec<(u32, u32)>,
    ground: Option<PlacedGround>,
    /// Its ground's instance, once drawn.
    ground_instance: Option<u32>,
}

/// One far block's trees.
#[derive(Debug, Default)]
struct Trees {
    instances: Vec<u32>,
}

/// One far block's landmarks: each one's instances while it is drawn, and the centre block they
/// were judged for.
#[derive(Debug)]
struct Marks {
    placed: Vec<Option<Vec<u32>>>,
    judged: Block,
}

/// A block being placed, a step at a time.
struct Loading {
    block: Block,
    plan: Arc<BlockPlan>,
    stage: Stage,
    near: Near,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Rooms(usize),
    Ground,
    Statics(usize),
    Scenery(usize),
}

/// Rooms and statics placed in one step: each may bring meshes and pictures new to the journey.
const ROOM_RUN: usize = 16;
const STATIC_RUN: usize = 8;

/// What an update changed beyond the land itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Changed {
    /// The square was loaded at once: the engine's world was cleared first (every instance,
    /// the moving objects' too).
    pub loaded: bool,
    /// Render space's origin moved; everything placed moved with it.
    pub rebased: bool,
}

/// The streamed land: see the module header.
pub struct Stream {
    store: Arc<RetailDatStore>,
    region: Arc<Region>,
    /// Blocks of exact land each way round the centre, and of far terrain.
    pub radius: i32,
    pub far: i32,
    /// Which far statics are drawn past the square ([`crate::landmarks`]); set before the first
    /// update.
    pub landmarks: Rule,
    /// Milliseconds of placing a frame.
    pub budget_ms: f64,
    /// Whether a jump is placed within the budget over several frames rather than at once.
    pub staged: bool,
    /// The cell the player is in, when there is a player; set before each update.
    pub player_cell: Option<u32>,
    /// When the jump being placed a step at a time began.
    jump_started: Option<Instant>,
    /// How full the pools grow before what nothing draws is freed.
    pub budget: Budget,
    /// Render space's origin block.
    origin: Block,
    /// The square drawn, round this block.
    centre: Option<Block>,
    /// The square being loaded, round this block.
    target: Option<Block>,
    near: HashMap<Block, Near>,
    trees: HashMap<Block, Trees>,
    plans: HashMap<Block, Arc<BlockPlan>>,
    tree_plans: HashMap<Block, Vec<(DataId, Affine3A)>>,
    asked: HashSet<Block>,
    asked_trees: HashSet<Block>,
    /// The far blocks' landmarks drawn, those planned (with any), the blocks answered (with or
    /// without), those asked for, and the centre they are being asked for round with the next
    /// ring to ask.
    marks: HashMap<Block, Marks>,
    mark_plans: HashMap<Block, Arc<Vec<Landmark>>>,
    marks_known: HashSet<Block>,
    asked_marks: HashSet<Block>,
    marks_scan: Option<(Block, i32)>,
    loading: Option<Loading>,
    /// A far field come back and not yet drawn, the one asked for and not back, and the block the
    /// drawn far terrain was made round.
    far_field: Option<(Block, FarField)>,
    far_asked: Option<Block>,
    far_centre: Option<Block>,
    /// The same for the picture from above ([`Self::land_above`]), each with how far out it goes.
    above_field: Option<((Block, i32), FarField)>,
    above_asked: Option<(Block, i32)>,
    above_made: Option<(Block, i32)>,
    /// The eye's velocity over the ground, metres a second, and where it was last, metres from
    /// the world's corner, and when.
    velocity: Vec2,
    eye_was: Option<(Vec2, Instant)>,
    /// Updates in a row the eye has flown fast.
    fast_updates: u32,
    land: Option<(Block, LandField)>,
    land_asked: Option<Block>,
    workers: Workers,
    generation: u64,
    /// The far block being given its trees, a run at a time, and where the next run starts.
    tree_run: Option<(Block, Scenery, usize)>,
    /// What nothing draws is to be freed at the next step.
    evict_due: bool,
    /// The loader's dressed variants counted at the last check, and when it was.
    dressed_seen: (u64, Option<Instant>),
    pub stats: StreamStats,
}

impl std::fmt::Debug for Stream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Stream")
            .field("origin", &self.origin)
            .field("centre", &self.centre)
            .field("target", &self.target)
            .field("near", &self.near.len())
            .field("stats", &self.stats)
            .finish_non_exhaustive()
    }
}

/// How far from the eye a tree of a square of `radius` blocks, with far terrain to `far`, is its
/// card, as the far rings draw it: short of the square's edge; 0 (nowhere) with no far trees.
#[must_use]
pub fn card_edge(radius: i32, far: i32, pack: bool) -> f32 {
    #[allow(clippy::cast_precision_loss)]
    let edge = radius as f32 * 192.0 - MARGIN - CARD_SLACK;
    if crate::world::far_tree_rings(radius, far) > 0 && pack {
        edge.max(0.0)
    } else {
        0.0
    }
}

fn block_id((x, y): Block) -> u16 {
    u16::try_from(((x & 0xFF) << 8) | (y & 0xFF)).unwrap_or(0)
}

fn in_world((x, y): Block) -> bool {
    (0..=0xFE).contains(&x) && (0..=0xFE).contains(&y)
}

/// Moves a field not yet drawn by `d`, as render space moves.
fn move_field(f: &mut FarField, d: Vec2) {
    f.origin += d;
    f.near_min += d;
    f.near_max += d;
}

fn chebyshev(a: Block, b: Block) -> i32 {
    (a.0 - b.0).abs().max((a.1 - b.1).abs())
}

impl Stream {
    /// Streams the land of `store`'s `region`, `radius` blocks round the eye and far terrain to
    /// `far`, its pictures decoded ahead into `loader`'s prefetch.
    #[must_use]
    pub fn new(
        store: Arc<RetailDatStore>,
        region: Arc<Region>,
        radius: i32,
        far: i32,
        loader: &AssetLoader,
    ) -> Self {
        let workers = Workers::new(&store, &region, &loader.prefetch);
        Self {
            store,
            region,
            radius,
            far,
            landmarks: Rule::default(),
            budget_ms: 3.0,
            staged: false,
            player_cell: None,
            jump_started: None,
            budget: Budget::default(),
            origin: (0, 0),
            centre: None,
            target: None,
            near: HashMap::new(),
            trees: HashMap::new(),
            plans: HashMap::new(),
            tree_plans: HashMap::new(),
            asked: HashSet::new(),
            asked_trees: HashSet::new(),
            marks: HashMap::new(),
            mark_plans: HashMap::new(),
            marks_known: HashSet::new(),
            asked_marks: HashSet::new(),
            marks_scan: None,
            loading: None,
            far_field: None,
            far_asked: None,
            far_centre: None,
            above_field: None,
            above_asked: None,
            above_made: None,
            velocity: Vec2::ZERO,
            eye_was: None,
            fast_updates: 0,
            land: None,
            land_asked: None,
            workers,
            generation: 0,
            tree_run: None,
            evict_due: false,
            dressed_seen: (0, None),
            stats: StreamStats::default(),
        }
    }

    /// Landscape Smoothing at strength `level` (0 off, 1 Low, 2 Medium, 3 High): the ground drawn
    /// at the drawn offset ([`crate::drawn`]), and the scenery moved by it. Set before the first
    /// update; a change takes the blocks planned after it.
    pub fn set_smoothing(&mut self, level: u8) {
        self.workers.smooth.store(level, Ordering::Relaxed);
    }

    /// The ground Landscape Smoothing leaves as retail has it besides the buildings' and the
    /// water's: under the falls modelled ahead of time. Set before the first update.
    pub fn keep_ground(&mut self, pins: Vec<pyreal_terrain::land::drawn::Pin>) {
        if let Ok(mut k) = self.workers.kept.lock() {
            *k = Arc::new(pins);
        }
    }

    /// Landscape Smoothing's strength asked for, 0 off.
    #[must_use]
    pub fn smoothing(&self) -> u8 {
        self.workers.smooth.load(Ordering::Relaxed)
    }

    /// Render space's origin block: its south-west corner is render space's `(0, 0)`.
    #[must_use]
    pub fn origin(&self) -> Block {
        self.origin
    }

    /// The block the drawn square is round.
    #[must_use]
    pub fn centre(&self) -> Option<Block> {
        self.centre
    }

    /// The block the drawn far terrain was made round.
    #[must_use]
    pub fn far_centre(&self) -> Option<Block> {
        self.far_centre
    }

    /// The block a far field is being made round, while one is.
    #[must_use]
    pub fn far_asked(&self) -> Option<Block> {
        self.far_asked
    }

    /// The block the square being placed is round, while one is.
    #[must_use]
    pub fn target(&self) -> Option<Block> {
        self.target
    }

    /// Whether a jump is being placed a step at a time.
    #[must_use]
    pub fn jumping(&self) -> bool {
        self.jump_started.is_some()
    }

    /// Whether the square drawn is the one wanted, wholly placed.
    #[must_use]
    pub fn settled(&self) -> bool {
        self.centre.is_some()
            && self.target.is_none()
            && self.loading.is_none()
            && !self.evict_due
            && self.far_asked.is_none()
            && self.far_field.is_none()
    }

    /// The placed blocks of the square.
    pub fn blocks(&self) -> impl Iterator<Item = Block> + '_ {
        self.near.keys().copied()
    }

    /// The far blocks with their trees placed.
    pub fn tree_blocks(&self) -> impl Iterator<Item = Block> + '_ {
        self.trees.keys().copied()
    }

    /// The far blocks with landmarks placed, and how many of them each draws (a card with no pack
    /// draws nothing).
    pub fn landmark_blocks(&self) -> impl Iterator<Item = (Block, usize)> + '_ {
        self.marks.iter().map(|(b, m)| {
            let drawn = m.placed.iter().flatten().filter(|i| !i.is_empty()).count();
            (*b, drawn)
        })
    }

    /// Render space as an [`Area`]: its centre is the origin block.
    #[must_use]
    pub fn area(&self) -> Area {
        Area {
            center: block_id(self.origin),
            radius: self.radius,
        }
    }

    /// Where block `b`'s south-west corner lies in render space.
    #[must_use]
    pub fn block_origin(&self, b: Block) -> Vec3 {
        self.area().block_origin(b.0, b.1)
    }

    /// The square round `centre`, nearest `near` first.
    fn square(&self, centre: Block, near: Block) -> Vec<Block> {
        let r = self.radius;
        let mut out: Vec<Block> = (centre.0 - r..=centre.0 + r)
            .flat_map(|x| (centre.1 - r..=centre.1 + r).map(move |y| (x, y)))
            .filter(|b| in_world(*b))
            .collect();
        out.sort_by_key(|b| {
            (
                chebyshev(*b, near),
                (b.0 - near.0).abs() + (b.1 - near.1).abs(),
            )
        });
        out
    }

    /// Whether `b` is within the square round `c`.
    fn within(&self, b: Block, c: Block) -> bool {
        chebyshev(b, c) <= self.radius
    }

    /// Forgets everything placed (the engine's world is cleared by the caller), so the next
    /// [`Self::update`] loads the square round the eye at once.
    pub fn reset(&mut self) {
        self.generation += 1;
        self.workers.clear();
        self.centre = None;
        self.jump_started = None;
        self.target = None;
        self.near.clear();
        self.trees.clear();
        self.plans.clear();
        self.tree_plans.clear();
        self.asked.clear();
        self.asked_trees.clear();
        self.marks.clear();
        self.mark_plans.clear();
        self.marks_known.clear();
        self.asked_marks.clear();
        self.marks_scan = None;
        self.loading = None;
        self.far_field = None;
        self.far_asked = None;
        self.far_centre = None;
        self.above_field = None;
        self.above_asked = None;
        self.above_made = None;
        self.land = None;
        self.land_asked = None;
        self.tree_run = None;
        self.evict_due = false;
    }

    /// Brings the land up to date for an eye standing in block `viewer`, `eye` metres into it
    /// from its south-west corner.
    pub fn update(
        &mut self,
        engine: &mut Engine,
        loader: &mut AssetLoader,
        viewer: Block,
        eye: Vec2,
    ) -> Changed {
        let started = Instant::now();
        let mut changed = Changed::default();
        self.follow_eye(viewer, eye, started);
        self.stats.frame_retarget_ms = 0.0;
        self.stats.frame_load_ms = 0.0;
        self.stats.frame_wait_ms = 0.0;
        self.stats.frame_place_ms = 0.0;
        self.stats.frame_switch_ms = 0.0;
        self.stats.frame_evict_ms = 0.0;
        self.stats.frame_steps = 0;
        self.receive();
        // A teleport within the square is no jump, so a player may arrive in a room their block
        // was planned without: that is a jump after all.
        let left_out = self.player_cell.is_some_and(|c| {
            self.plans
                .get(&viewer)
                .is_some_and(|p| p.sealed.binary_search_by_key(&c, |s| s.0).is_ok())
        });
        if left_out {
            self.centre = None;
            self.target = None;
            self.jump_started = None;
        }
        match self.centre {
            Some(c) if chebyshev(viewer, c) <= self.radius => {
                // Past the centre block by a margin, the square follows the eye's block.
                #[allow(clippy::cast_precision_loss)]
                let p = Vec2::new(
                    ((viewer.0 - c.0) * 192) as f32,
                    ((viewer.1 - c.1) * 192) as f32,
                ) + eye;
                let outside = p.cmplt(Vec2::splat(-MARGIN)).any()
                    || p.cmpgt(Vec2::splat(192.0 + MARGIN)).any();
                let want = if outside { self.ahead(viewer) } else { c };
                // A square being placed is kept while the eye stays well inside it: a fast eye
                // would otherwise start it over at every block and never switch.
                let placing = self.target.is_some_and(|t| {
                    want != c && chebyshev(viewer, t) <= (self.radius - KEEP_SLACK).max(0)
                });
                if !placing && want != self.target.unwrap_or(c) {
                    let t = Instant::now();
                    changed.rebased = self.retarget(engine, loader, want, c);
                    self.stats.frame_retarget_ms += crate::frame_work::ms_since(t);
                }
            }
            None if self.jumping()
                && self
                    .target
                    .is_some_and(|t| chebyshev(viewer, t) <= self.radius) =>
            {
                if !self.staged {
                    self.complete_jump(engine, loader, viewer);
                }
            }
            _ => {
                let t = Instant::now();
                if self.staged {
                    self.begin_jump(engine, loader, viewer);
                } else {
                    self.full_load(engine, loader, viewer);
                }
                self.stats.frame_load_ms += crate::frame_work::ms_since(t);
                changed.loaded = true;
            }
        }
        self.ask_land();
        self.ask_trees(loader);
        self.ask_marks();
        engine.renderer.card_edge = card_edge(self.radius, self.far, loader.pack().is_some());
        self.note_dressing(loader);
        // Placing, within the budget: more of it as the eye nears the drawn square's edge, where
        // the square would be loaded again at once.
        let behind = self
            .centre
            .map_or(0, |c| chebyshev(viewer, c) - (self.radius - KEEP_SLACK));
        let budget = self.budget_ms * f64::from(1u8 << behind.clamp(0, 2));
        loop {
            let step = Instant::now();
            if !self.step(engine, loader, viewer) {
                break;
            }
            let ms = step.elapsed().as_secs_f64() * 1e3;
            #[allow(clippy::cast_possible_truncation)]
            let shown = ms as f32;
            match self.stats.step.0 {
                "switch" => self.stats.frame_switch_ms += shown,
                "evict" => self.stats.frame_evict_ms += shown,
                _ => self.stats.frame_place_ms += shown,
            }
            self.stats.frame_steps += 1;
            if ms > self.stats.worst_step_ms {
                self.stats.worst_step_ms = ms;
                self.stats.worst_step = self.stats.step;
            }
            if started.elapsed().as_secs_f64() * 1e3 >= budget {
                break;
            }
        }
        self.stats.pending = self.target.map_or(0, |t| {
            self.square(t, t)
                .iter()
                .filter(|b| !self.near.contains_key(b))
                .count()
        });
        self.stats.tree_blocks = self.trees.len();
        self.stats.landmark_blocks = self.marks.len();
        self.stats.landmarks = self.landmark_blocks().map(|(_, n)| n).sum();
        self.stats.trees_asked = self.asked_trees.len();
        self.stats.trees_planned = self.tree_plans.len();
        self.stats.asked = self
            .asked
            .iter()
            .filter(|b| !self.plans.contains_key(b))
            .count();
        self.stats.planned = self
            .plans
            .keys()
            .filter(|b| !self.near.contains_key(b))
            .count();
        self.stats.queued = self.workers.queued();
        self.stats.frame_ms = started.elapsed().as_secs_f64() * 1e3;
        changed
    }

    /// Whether nothing is left to place round the eye: the square settled and the far trees in.
    #[must_use]
    pub fn idle(&self) -> bool {
        self.settled()
            && self.asked_trees.is_empty()
            && self.tree_run.is_none()
            && self.asked_marks.is_empty()
            && self.marks_due().is_none()
    }

    /// [`Self::update`], then waits on the workers and places everything wanted, the far trees
    /// too, with no budget: a headless capture's frames then never depend on the workers' pace.
    pub fn finish(
        &mut self,
        engine: &mut Engine,
        loader: &mut AssetLoader,
        viewer: Block,
        eye: Vec2,
    ) -> Changed {
        let budget = std::mem::replace(&mut self.budget_ms, f64::INFINITY);
        let started = Instant::now();
        let mut changed = Changed::default();
        loop {
            let c = self.update(engine, loader, viewer, eye);
            changed.loaded |= c.loaded;
            changed.rebased |= c.rebased;
            if self.idle() || started.elapsed().as_secs() >= 60 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        self.budget_ms = budget;
        changed
    }

    /// Takes in the workers' answers of this generation.
    fn receive(&mut self) {
        while let Ok(done) = self.workers.done.try_recv() {
            match done {
                Done::Block(g, plan) if g == self.generation => {
                    self.plans.insert(plan.block, Arc::from(plan));
                }
                Done::Trees(g, b, s) if g == self.generation => {
                    self.asked_trees.remove(&b);
                    self.tree_plans.insert(b, s);
                }
                Done::Marks(g, b, m) if g == self.generation => self.take_marks(b, m),
                Done::Far(g, c, from, mut f)
                    if g == self.generation && self.far_asked == Some(c) =>
                {
                    // Planned before render space moved on: moved with it.
                    move_field(&mut f, self.since(from));
                    self.far_asked = None;
                    self.far_field = Some((c, *f));
                }
                Done::Above(g, of, from, mut f)
                    if g == self.generation && self.above_asked == Some(of) =>
                {
                    move_field(&mut f, self.since(from));
                    self.above_asked = None;
                    self.above_field = Some((of, *f));
                }
                Done::Land(g, c, l) if g == self.generation && self.land_asked == Some(c) => {
                    self.land = Some((c, *l));
                }
                _ => {}
            }
        }
    }

    /// How far render space's origin has moved since it was block `from` (as an id).
    fn since(&self, from: u16) -> Vec2 {
        let from = (i32::from(from >> 8), i32::from(from & 0xFF));
        #[allow(clippy::cast_precision_loss)]
        let d = Vec2::new(
            ((from.0 - self.origin.0) * 192) as f32,
            ((from.1 - self.origin.1) * 192) as f32,
        );
        d
    }

    /// The far terrain's first range for this reach.
    fn first_range(&self) -> f32 {
        #[allow(clippy::cast_precision_loss)]
        let r = (self.radius as f32 + 0.5) * 192.0 * 1.5 + 384.0;
        r
    }

    /// Starts loading the square round `want` (the drawn one is round `centre`); whether render
    /// space's origin moved first.
    fn retarget(
        &mut self,
        engine: &mut Engine,
        loader: &mut AssetLoader,
        want: Block,
        centre: Block,
    ) -> bool {
        let mut moved = false;
        if want == centre {
            // Back where it was: the square drawn is the one wanted.
            self.target = None;
        } else {
            if chebyshev(want, self.origin) > REBASE {
                self.rebase(engine, want);
                moved = true;
            }
            self.target = Some(want);
            for b in self.square(want, want) {
                if !self.near.contains_key(&b)
                    && !self.plans.contains_key(&b)
                    && self.asked.insert(b)
                {
                    self.workers
                        .ask(Job::Block(self.generation, b, true, false), true);
                }
            }
            self.ask_far(want);
            self.land = None;
            self.land_asked = None;
        }
        // Blocks placed for a square no longer wanted are taken out (one half placed with them).
        let keep = self.target.unwrap_or(centre);
        let wanted = |s: &Self, b: Block| s.within(b, keep) || s.within(b, centre);
        if self
            .loading
            .as_ref()
            .is_some_and(|l| !wanted(self, l.block))
        {
            if let Some(l) = self.loading.take() {
                let mut near = l.near;
                near.instances.extend(loader.take_placed());
                if let Some(run) = near.objects.first_mut() {
                    run.1 = loader.object_mark();
                }
                self.unplace(engine, loader, l.block, near);
            }
        }
        let gone: Vec<Block> = self
            .near
            .keys()
            .copied()
            .filter(|b| !wanted(self, *b))
            .collect();
        for &b in &gone {
            if let Some(n) = self.near.remove(&b) {
                self.unplace(engine, loader, b, n);
            }
        }
        self.restore_marks(engine, loader, &gone, centre);
        moved
    }

    /// Keeps the eye's velocity over the ground, smoothed over a few frames: where it is now,
    /// `eye` metres into block `viewer`, against where it was. A jump is not a velocity.
    fn follow_eye(&mut self, viewer: Block, eye: Vec2, now: Instant) {
        #[allow(clippy::cast_precision_loss)]
        let at = Vec2::new(viewer.0 as f32, viewer.1 as f32) * 192.0 + eye;
        if let Some((was, then)) = self.eye_was {
            let dt = now.duration_since(then).as_secs_f32();
            let v = (at - was) / dt.max(1e-6);
            if dt > 0.0 && v.length() < MOST_EYE_SPEED {
                self.velocity = self.velocity.lerp(v, (dt * 8.0).min(1.0));
            } else {
                self.velocity = Vec2::ZERO;
            }
            self.fast_updates = if v.length() > LEAD_SPEED * 192.0 {
                self.fast_updates.saturating_add(1)
            } else {
                0
            };
        }
        self.eye_was = Some((at, now));
    }

    /// The block to centre the square on for an eye in `viewer`: further on the way it flies when
    /// it flies fast, so the square is placed before the eye gets there.
    fn ahead(&self, viewer: Block) -> Block {
        let blocks_a_second = self.velocity / 192.0;
        let speed = blocks_a_second.length();
        if speed < LEAD_SPEED || self.fast_updates < LEAD_UPDATES {
            return viewer;
        }
        // Half a second on, at most two blocks; a way mostly along one axis leads along it alone.
        let lead = pyreal_primitives::num::to_i32((speed * 0.5).round().clamp(1.0, 2.0));
        let step = |v: f32| {
            if v.abs() < speed * 0.38 {
                0
            } else if v > 0.0 {
                lead
            } else {
                -lead
            }
        };
        (
            viewer.0 + step(blocks_a_second.x),
            viewer.1 + step(blocks_a_second.y),
        )
    }

    /// Blocks the square may move from where the drawn far terrain was made before a new one is
    /// asked for: a far field takes long to make at a long reach, so the drawn one serves the
    /// squares near it, its hole moved to each.
    fn far_refresh(&self) -> i32 {
        (self.far / 8).max(1)
    }

    /// Asks for a far field round `want`, unless one is being made, or the drawn one or the one
    /// waiting is near enough.
    fn ask_far(&mut self, want: Block) {
        let near = |c: Option<Block>| c.is_some_and(|c| chebyshev(c, want) < self.far_refresh());
        if self.far <= self.radius
            || self.far_asked.is_some()
            || near(self.far_centre)
            || near(self.far_field.as_ref().map(|(c, _)| *c))
        {
            return;
        }
        self.far_asked = Some(want);
        self.workers.ask(
            Job::Far(
                self.generation,
                self.area(),
                want,
                self.far,
                self.landmarks,
                self.first_range(),
            ),
            true,
        );
    }

    /// Whether the square round `target` has far terrain to draw beside it: one come back, or
    /// the drawn one, however far it was made from (a late field is never waited on while one is
    /// drawn).
    fn far_ready(&self, engine: &Engine) -> bool {
        self.far <= self.radius || self.far_field.is_some() || engine.far.is_some()
    }

    /// The square round `centre` in render space, where the far terrain leaves the ground to the
    /// exact cells.
    fn near_rect(&self, centre: Block) -> (Vec2, Vec2) {
        let (x, y) = (
            crate::far::near_blocks(centre.0, self.radius),
            crate::far::near_blocks(centre.1, self.radius),
        );
        (
            self.block_origin((x.0, y.0)).truncate(),
            self.block_origin((x.1, y.1)).truncate(),
        )
    }

    /// The far terrain drawn beside the square round `centre`: the field come back when it was
    /// made nearer than the drawn one, else the drawn one with its hole moved there.
    fn place_far(&mut self, engine: &mut Engine, loader: &mut AssetLoader, centre: Block) {
        let (min, max) = self.near_rect(centre);
        let drawn = self
            .far_centre
            .filter(|_| engine.far.is_some())
            .map_or(i32::MAX, |c| chebyshev(c, centre));
        match self.far_field.take() {
            Some((c, mut f)) if chebyshev(c, centre) <= drawn => {
                f.near_min = min;
                f.near_max = max;
                world::set_far(
                    engine,
                    loader,
                    &self.store,
                    &self.region,
                    f,
                    self.first_range(),
                );
                self.far_centre = Some(c);
            }
            _ => {
                if let Some(far) = engine.far.as_mut() {
                    far.set_near(&engine.gpu, min, max);
                }
            }
        }
    }

    /// The ground past the exact cells ([`Engine::above_land`]) for a picture from above reaching
    /// `half` metres round a place in block `at`: asked for when what is made falls short, and put
    /// beside the drawn square. Whether it is there to draw.
    pub fn land_above(
        &mut self,
        engine: &mut Engine,
        loader: &mut AssetLoader,
        at: Block,
        half: f32,
    ) -> bool {
        let Some(centre) = self.centre else {
            return false;
        };
        let reach = pyreal_primitives::num::to_i32((half / 192.0).ceil()) + 1;
        let holds = |(c, r): (Block, i32)| chebyshev(c, at) + reach <= r;
        if let Some((of, f)) = self.above_field.take() {
            let first = self.first_range();
            engine.above_land = Some(world::far_terrain(
                engine,
                loader,
                &self.store,
                &self.region,
                f,
                first,
            ));
            self.above_made = Some(of);
        }
        let there = self.above_made.is_some_and(holds);
        let (min, max) = self.near_rect(centre);
        match engine.above_land.as_mut() {
            Some(land) if there => {
                land.set_near(&engine.gpu, min, max);
                true
            }
            _ => {
                if self.above_asked.is_none() {
                    let of = (at, reach + ABOVE_SLACK);
                    self.above_asked = Some(of);
                    let job = Job::Above(self.generation, self.area(), of.0, of.1);
                    self.workers.ask(job, true);
                }
                false
            }
        }
    }

    /// One step of placing; whether there was one to take.
    fn step(&mut self, engine: &mut Engine, loader: &mut AssetLoader, viewer: Block) -> bool {
        if std::mem::take(&mut self.evict_due) {
            self.stats.step = ("evict", viewer);
            self.evict_if_over(engine, loader);
            return true;
        }
        if let Some(l) = self.loading.take() {
            self.advance(engine, loader, l);
            return true;
        }
        let Some(target) = self.target else {
            // A far field come back while the square stays put is drawn now.
            if let (Some(c), true) = (self.centre, self.far_field.is_some()) {
                self.stats.step = ("far", c);
                self.place_far(engine, loader, c);
                return true;
            }
            return self.step_marks(engine, loader) || self.step_trees(engine, loader);
        };
        // The next block of the wanted square, nearest the eye first.
        let next = self
            .square(target, viewer)
            .into_iter()
            .find(|b| !self.near.contains_key(b) && self.plans.contains_key(b));
        if let Some(b) = next {
            let plan = Arc::clone(&self.plans[&b]);
            self.loading = Some(Loading {
                block: b,
                plan,
                stage: Stage::Rooms(0),
                near: Near {
                    objects: vec![(loader.object_mark(), loader.object_mark())],
                    ..Near::default()
                },
            });
            return true;
        }
        let missing = self
            .square(target, target)
            .into_iter()
            .any(|b| !self.near.contains_key(&b));
        if missing {
            return self.step_marks(engine, loader) || self.step_trees(engine, loader);
        }
        // The whole square is placed: its land field, then the switch.
        if self.ask_land() {
            return true;
        }
        if self.far_ready(engine) && self.land.is_some() {
            self.switch(engine, loader, target);
            return true;
        }
        self.step_marks(engine, loader) || self.step_trees(engine, loader)
    }

    /// Asks for the wanted square's land field once every block of it is planned, so it is made
    /// while the blocks are placed; whether it was asked now.
    fn ask_land(&mut self) -> bool {
        let Some(target) = self.target else {
            return false;
        };
        if self.land_asked == Some(target) {
            return false;
        }
        let square = self.square(target, target);
        if !square.iter().all(|b| self.plans.contains_key(b)) {
            return false;
        }
        let r = self.radius;
        let lands: Vec<crate::land::BlockLand> = square
            .iter()
            .filter_map(|b| self.plans.get(b)?.land.clone())
            .collect();
        let first = (target.0 - r, target.1 - r);
        let blocks = usize::try_from(2 * r + 1).unwrap_or(1);
        let origin = self.block_origin(first).truncate();
        self.land_asked = Some(target);
        self.workers.ask(
            Job::Land(self.generation, lands, first, blocks, origin, target),
            true,
        );
        true
    }

    /// Advances block `l`'s placing by one stage (or one run of scenery).
    fn advance(&mut self, engine: &mut Engine, loader: &mut AssetLoader, mut l: Loading) {
        let origin = self.block_origin(l.block);
        self.stats.step = (
            match l.stage {
                Stage::Rooms(_) => "rooms",
                Stage::Ground => "ground",
                Stage::Statics(_) => "statics",
                Stage::Scenery(_) => "scenery",
            },
            l.block,
        );
        match l.stage {
            Stage::Rooms(from) => {
                let to = (from + ROOM_RUN).min(l.plan.cells.len());
                world::place_rooms_run(
                    engine,
                    loader,
                    &self.store,
                    &l.plan,
                    origin,
                    from..to,
                    &mut l.near.rooms,
                );
                if to < l.plan.cells.len() {
                    l.stage = Stage::Rooms(to);
                } else {
                    // Rooms reaching over the neighbours' ground cut it too.
                    let boxes: Vec<(Vec3, Vec3)> = l
                        .near
                        .rooms
                        .iter()
                        .filter_map(|&s| {
                            engine
                                .cells
                                .cell(s)?
                                .volume
                                .as_ref()
                                .map(|v| (v.min, v.max))
                        })
                        .collect();
                    self.recut_round(engine, loader, l.block, &boxes);
                    l.stage = Stage::Ground;
                }
            }
            Stage::Ground => {
                l.near.ground =
                    world::place_ground(engine, loader, &self.store, &self.region, &l.plan, origin);
                l.stage = Stage::Statics(0);
            }
            Stage::Statics(from) => {
                let end = (from + STATIC_RUN).min(l.plan.statics());
                let started = Instant::now();
                let mut to = from;
                while to < end {
                    world::place_statics_run(
                        engine,
                        loader,
                        &self.store,
                        &l.plan,
                        origin,
                        to..to + 1,
                    );
                    to += 1;
                    if crate::frame_work::ms_since(started) >= STEP_MS {
                        break;
                    }
                }
                l.stage = if to < l.plan.statics() {
                    Stage::Statics(to)
                } else {
                    Stage::Scenery(0)
                };
            }
            Stage::Scenery(from) => {
                let to = (from + SCENERY_RUN).min(l.plan.scenery.len());
                // A block's own scenery takes the place of its far trees.
                if from == 0 {
                    if let Some(t) = self.trees.remove(&l.block) {
                        for i in t.instances {
                            engine.scene.remove_instance(i);
                        }
                    }
                }
                let started = Instant::now();
                let mut at = from;
                while at < to {
                    let next = (at + 8).min(to);
                    world::place_scenery(engine, loader, &self.store, &l.plan, origin, at..next);
                    at = next;
                    if crate::frame_work::ms_since(started) >= STEP_MS {
                        break;
                    }
                }
                let to = at;
                if to < l.plan.scenery.len() {
                    l.stage = Stage::Scenery(to);
                } else {
                    l.near.instances.extend(loader.take_placed());
                    if let Some(run) = l.near.objects.first_mut() {
                        run.1 = loader.object_mark();
                    }
                    self.stats.blocks_placed += 1;
                    // Drawn at once only when the square it belongs to is the one drawn.
                    if self.target.is_none() && self.centre.is_some_and(|c| self.within(l.block, c))
                    {
                        if let Some(g) = l.near.ground.as_ref() {
                            l.near.ground_instance = engine.scene.add_instance(g.instance()).ok();
                        }
                    }
                    self.near.insert(l.block, l.near);
                    // Its own statics take the place of its landmarks.
                    self.drop_marks(engine, l.block);
                    return;
                }
            }
        }
        l.near.instances.extend(loader.take_placed());
        self.loading = Some(l);
    }

    /// Cuts again the ground of the placed blocks round `block` that any of `boxes` reaches over.
    fn recut_round(
        &mut self,
        engine: &mut Engine,
        loader: &mut AssetLoader,
        block: Block,
        boxes: &[(Vec3, Vec3)],
    ) {
        if boxes.is_empty() {
            return;
        }
        for dx in -1..=1 {
            for dy in -1..=1 {
                let Some(n) = self.near.get_mut(&(block.0 + dx, block.1 + dy)) else {
                    continue;
                };
                let Some(g) = n.ground.as_mut() else {
                    continue;
                };
                let (lo, hi) = g.bounds();
                let over = boxes
                    .iter()
                    .any(|(a, b)| a.cmple(hi + 0.1).all() && b.cmpge(lo - 0.1).all());
                if over {
                    world::cut_ground(engine, loader, g);
                }
            }
        }
    }

    /// Takes block `b`'s placings out.
    fn unplace(&mut self, engine: &mut Engine, loader: &mut AssetLoader, b: Block, near: Near) {
        for i in near.instances.iter().chain(near.ground_instance.iter()) {
            engine.scene.remove_instance(*i);
        }
        if let Some(g) = near.ground.as_ref() {
            g.free(engine);
        }
        let boxes = world::remove_rooms(engine, &near.rooms);
        let runs: Vec<(u32, u32)> = near
            .objects
            .iter()
            .copied()
            .filter(|(lo, hi)| hi > lo)
            .collect();
        if !runs.is_empty() {
            let mine = |o: u32| runs.iter().any(|(lo, hi)| (*lo..*hi).contains(&o));
            engine.lamps.retain(|l| !mine(l.object));
            engine.flames.placed.retain(|f| !mine(f.object));
            engine.flames.hearths.retain(|f| !mine(f.object));
            engine.particles.hosts.retain(|h| !mine(h.object));
            engine.model_water.retain(|w| !mine(w.object));
            engine.model_ground.retain(|t| !mine(t.object));
        }
        self.recut_round(engine, loader, b, &boxes);
        self.stats.blocks_removed += 1;
    }

    /// The square round `target` is placed, and its far terrain and land field ready: drawn at
    /// once in place of the old one.
    fn switch(&mut self, engine: &mut Engine, loader: &mut AssetLoader, target: Block) {
        let started = Instant::now();
        self.stats.step = ("switch", target);
        let gone: Vec<Block> = self
            .near
            .keys()
            .copied()
            .filter(|b| !self.within(*b, target))
            .collect();
        for &b in &gone {
            if let Some(n) = self.near.remove(&b) {
                self.unplace(engine, loader, b, n);
            }
            self.plans.remove(&b);
            self.asked.remove(&b);
        }
        // The blocks left behind draw their landmarks in the same frame.
        self.restore_marks(engine, loader, &gone, target);
        for n in self.near.values_mut() {
            if n.ground_instance.is_none() {
                if let Some(g) = n.ground.as_ref() {
                    n.ground_instance = engine.scene.add_instance(g.instance()).ok();
                }
            }
        }
        self.place_far(engine, loader, target);
        if let Some((_, l)) = self.land.take() {
            world::set_land(engine, l);
        }
        self.centre = Some(target);
        self.target = None;
        self.land_asked = None;
        if let Some(t) = self.jump_started.take() {
            if engine.renderer.cover.is_none() {
                world::load_cover(engine, loader, &self.store, &self.region);
            }
            if let Some(m) = loader.terrain_material(engine) {
                engine.renderer.terrain_material = m;
            }
            world::set_bed_picture(engine, loader, &self.store, &self.region);
            self.stats.full_loads += 1;
            self.stats.full_load_ms = t.elapsed().as_secs_f64() * 1e3;
        } else {
            self.stats.switches += 1;
        }
        loader.prefetch.drop_unused();
        // Plans of blocks a block or more past the new square are dropped (asked again if wanted).
        let r = self.radius + 1;
        self.plans.retain(|b, _| chebyshev(*b, target) <= r);
        self.asked.retain(|b| chebyshev(*b, target) <= r);
        // Freeing what the blocks left behind drew is a step of its own.
        self.evict_due = true;
        self.stats.switch_ms = started.elapsed().as_secs_f64() * 1e3;
    }

    /// Frees what nothing draws, oldest first, when the pools are past the budget
    /// ([`crate::evict::evict_oldest`]).
    pub fn evict_if_over(&mut self, engine: &mut Engine, loader: &mut AssetLoader) {
        if !PoolUse::of(engine).over(engine, &self.budget) {
            return;
        }
        let ground = self
            .near
            .values()
            .chain(self.loading.as_ref().map(|l| &l.near))
            .filter_map(|n| n.ground.as_ref());
        let target = self.budget.scaled(crate::evict::EVICT_TO);
        self.stats.evicted = crate::evict::evict_oldest(engine, loader, ground, &target);
        self.stats.evictions += 1;
    }

    /// Bodies dressed since the last check (each a mesh, materials and pictures) are let free
    /// what nothing draws when over the budget, at most once each [`DRESSED_EVICT_EVERY`]: a busy
    /// place fills the texture slots without crossing a block.
    fn note_dressing(&mut self, loader: &AssetLoader) {
        let (seen, at) = self.dressed_seen;
        if loader.dressed_made == seen || at.is_some_and(|t| t.elapsed() < DRESSED_EVICT_EVERY) {
            return;
        }
        self.dressed_seen = (loader.dressed_made, Some(Instant::now()));
        self.evict_due = true;
    }

    /// Frees what nothing draws.
    pub fn evict(&mut self, engine: &mut Engine, loader: &mut AssetLoader) {
        let ground = self
            .near
            .values()
            .chain(self.loading.as_ref().map(|l| &l.near))
            .filter_map(|n| n.ground.as_ref());
        self.stats.evicted = crate::evict::evict(engine, loader, ground);
        self.stats.evictions += 1;
    }

    /// The far trees wanted round the drawn square: asked for, and those no longer wanted taken
    /// out.
    fn ask_trees(&mut self, loader: &AssetLoader) {
        let Some(c) = self.centre else {
            return;
        };
        if loader.pack().is_none() {
            return;
        }
        let rings = crate::world::far_tree_rings(self.radius, self.far);
        if rings <= 0 {
            return;
        }
        let outer = self.radius + rings;
        // Blocks flown past are not planned: their jobs are taken back.
        let r = self.radius;
        for b in self.workers.drop_trees(|b| {
            let d = chebyshev(b, c);
            d > r && d <= outer
        }) {
            self.asked_trees.remove(&b);
        }
        if self.asked_trees.len() >= TREE_JOBS {
            return;
        }
        let mut wanted: Vec<Block> = (c.0 - outer..=c.0 + outer)
            .flat_map(|x| (c.1 - outer..=c.1 + outer).map(move |y| (x, y)))
            .filter(|b| in_world(*b) && !self.within(*b, c))
            .collect();
        wanted.sort_by_key(|b| chebyshev(*b, c));
        for b in wanted {
            if self.asked_trees.len() >= TREE_JOBS {
                break;
            }
            if !self.trees.contains_key(&b)
                && !self.tree_plans.contains_key(&b)
                && self.asked_trees.insert(b)
            {
                #[allow(clippy::cast_precision_loss)]
                let d = Vec2::new((b.0 - c.0) as f32, (b.1 - c.1) as f32).length() * 192.0;
                // The eye may stand anywhere in the centre block and a cell past it.
                let levels = crate::far::levels_near(self.first_range(), d, 96.0 + MARGIN);
                self.workers
                    .ask(Job::Trees(self.generation, b, levels), false);
            }
        }
    }

    /// One far block's trees placed or taken out; whether there was one.
    fn step_trees(&mut self, engine: &mut Engine, loader: &mut AssetLoader) -> bool {
        let Some(c) = self.centre else {
            return false;
        };
        self.stats.step = ("trees", c);
        if self.tree_run.is_some() {
            self.place_tree_run(engine, loader);
            return true;
        }
        let rings = crate::world::far_tree_rings(self.radius, self.far);
        let outer = self.radius + rings.max(0);
        let (r, target) = (self.radius, self.target);
        let loading = self.loading.as_ref().map(|l| l.block);
        let near = &self.near;
        // A block keeps its far trees while it is in the rings, or in the square being loaded
        // until its own scenery takes their place; never once it is placed.
        let keep = |b: Block| {
            let ring = chebyshev(b, c) > r && chebyshev(b, c) <= outer;
            let awaiting = target.is_some_and(|t| chebyshev(b, t) <= r);
            (ring || awaiting) && !near.contains_key(&b) && loading != Some(b)
        };
        let stale: Vec<Block> = self.trees.keys().copied().filter(|b| !keep(*b)).collect();
        for b in stale {
            if let Some(t) = self.trees.remove(&b) {
                for i in t.instances {
                    engine.scene.remove_instance(i);
                }
            }
            self.asked_trees.remove(&b);
        }
        self.tree_plans.retain(|b, _| chebyshev(*b, c) <= outer + 1);
        self.asked_trees.retain(|b| chebyshev(*b, c) <= outer + 1);
        // New trees only where no block is about to be placed.
        let next = self
            .tree_plans
            .keys()
            .copied()
            .filter(|b| {
                keep(*b)
                    && !self.trees.contains_key(b)
                    && !target.is_some_and(|t| chebyshev(*b, t) <= r)
            })
            .min_by_key(|b| (chebyshev(*b, c), b.0, b.1));
        let Some(b) = next else {
            return false;
        };
        let scenery = self.tree_plans.remove(&b).unwrap_or_default();
        self.trees.insert(b, Trees::default());
        self.tree_run = Some((b, scenery, 0));
        self.place_tree_run(engine, loader);
        true
    }

    /// Places the next run of the far block being given its trees.
    fn place_tree_run(&mut self, engine: &mut Engine, loader: &mut AssetLoader) {
        let Some((b, scenery, from)) = self.tree_run.take() else {
            return;
        };
        let end = (from + SCENERY_RUN * 2).min(scenery.len());
        let ring = self.centre.map_or(0, |c| chebyshev(b, c) - self.radius);
        let started = Instant::now();
        let mut to = from;
        while to < end {
            let next = (to + 16).min(end);
            world::place_far_trees(
                engine,
                loader,
                &scenery[to..next],
                self.block_origin(b),
                world::far_tree_keep(ring),
            );
            to = next;
            if crate::frame_work::ms_since(started) >= STEP_MS {
                break;
            }
        }
        let placed = loader.take_placed();
        match self.trees.get_mut(&b) {
            Some(t) => t.instances.extend(placed),
            None => placed
                .into_iter()
                .for_each(|i| engine.scene.remove_instance(i)),
        }
        if to < scenery.len() && self.trees.contains_key(&b) {
            self.tree_run = Some((b, scenery, to));
        }
    }

    /// Takes in far block `b`'s landmarks, come back from a planner.
    fn take_marks(&mut self, b: Block, marks: Vec<Landmark>) {
        self.asked_marks.remove(&b);
        self.marks_known.insert(b);
        if !marks.is_empty() {
            self.mark_plans.insert(b, Arc::new(marks));
        }
    }

    /// The far landmarks wanted round the drawn square asked for, nearest block first; those far
    /// past it forgotten.
    fn ask_marks(&mut self) {
        let Some(c) = self.centre else {
            return;
        };
        if self.landmarks == Rule::Off || self.far <= self.radius {
            return;
        }
        let far = self.far;
        let from = match self.marks_scan {
            Some((at, ring)) if at == c => ring,
            _ => {
                self.marks_known.retain(|b| chebyshev(*b, c) <= far + 1);
                self.mark_plans.retain(|b, _| chebyshev(*b, c) <= far + 1);
                0
            }
        };
        // Ring by ring outward, stopping once enough are asked for.
        for d in from..=far {
            if self.asked_marks.len() >= MARK_JOBS {
                self.marks_scan = Some((c, d));
                return;
            }
            let ring = (-d..=d).flat_map(|i| {
                [
                    (c.0 + i, c.1 - d),
                    (c.0 + i, c.1 + d),
                    (c.0 - d, c.1 + i),
                    (c.0 + d, c.1 + i),
                ]
            });
            for b in ring {
                if in_world(b) && !self.marks_known.contains(&b) && self.asked_marks.insert(b) {
                    self.workers
                        .ask(Job::Marks(self.generation, b, self.landmarks), false);
                }
            }
        }
        self.marks_scan = Some((c, far + 1));
    }

    /// Whether far block `b`'s landmarks are drawn round centre `c`: in the far terrain's reach,
    /// its own statics not placed (they are kept while those are being placed).
    fn keeps_marks(&self, b: Block, c: Block) -> bool {
        chebyshev(b, c) <= self.far && !self.near.contains_key(&b)
    }

    /// The next far block whose landmarks are to be placed, taken out or judged again.
    fn marks_due(&self) -> Option<Block> {
        let c = self.centre?;
        let stale = self.marks.keys().find(|b| !self.keeps_marks(**b, c));
        let judge = || {
            self.marks
                .iter()
                .find(|(_, m)| m.judged != c)
                .map(|(b, _)| b)
        };
        let new = || {
            self.mark_plans
                .keys()
                .filter(|b| {
                    !self.marks.contains_key(b)
                        && self.keeps_marks(**b, c)
                        && self.loading.as_ref().is_none_or(|l| l.block != **b)
                })
                .min_by_key(|b| (chebyshev(**b, c), b.0, b.1))
        };
        stale.or_else(judge).or_else(new).copied()
    }

    /// One far block's landmarks placed, taken out or judged again; whether there was one.
    fn step_marks(&mut self, engine: &mut Engine, loader: &mut AssetLoader) -> bool {
        let (Some(c), Some(b)) = (self.centre, self.marks_due()) else {
            return false;
        };
        self.stats.step = ("landmarks", b);
        if self.keeps_marks(b, c) {
            self.judge_marks(engine, loader, b, c);
        } else {
            self.drop_marks(engine, b);
        }
        true
    }

    /// Far block `b`'s landmarks drawn as the square round `c` sees them: each placed within its
    /// reach of `c`'s middle and taken out past it.
    fn judge_marks(&mut self, engine: &mut Engine, loader: &mut AssetLoader, b: Block, c: Block) {
        let Some(plan) = self.mark_plans.get(&b).map(Arc::clone) else {
            self.drop_marks(engine, b);
            return;
        };
        let origin = self.block_origin(b);
        let middle = self.block_origin(c).truncate() + Vec2::splat(96.0);
        let far = self.far;
        let trees = crate::landmarks::tree_reach(self.radius, far);
        let marks = self.marks.entry(b).or_insert_with(|| Marks {
            placed: vec![None; plan.len()],
            judged: c,
        });
        marks.judged = c;
        for (m, placed) in plan.iter().zip(marks.placed.iter_mut()) {
            let at = origin.truncate() + m.at.translation.truncate();
            let seen = crate::landmarks::seen(m, at.distance(middle), far, trees);
            match (seen, placed.is_some()) {
                (true, false) => {
                    *placed = Some(world::place_landmark(
                        engine,
                        loader,
                        &self.store,
                        b,
                        origin,
                        m,
                    ));
                }
                (false, true) => {
                    for i in placed.take().unwrap_or_default() {
                        engine.scene.remove_instance(i);
                    }
                }
                _ => {}
            }
        }
    }

    /// Takes far block `b`'s landmarks out.
    fn drop_marks(&mut self, engine: &mut Engine, b: Block) {
        if let Some(m) = self.marks.remove(&b) {
            for i in m.placed.into_iter().flatten().flatten() {
                engine.scene.remove_instance(i);
            }
        }
    }

    /// The landmarks of `blocks`, just taken out of the square, drawn again at once round `c`.
    fn restore_marks(
        &mut self,
        engine: &mut Engine,
        loader: &mut AssetLoader,
        blocks: &[Block],
        c: Block,
    ) {
        if self.landmarks == Rule::Off {
            return;
        }
        for &b in blocks {
            if self.mark_plans.contains_key(&b) && chebyshev(b, c) <= self.far {
                self.judge_marks(engine, loader, b, c);
            }
        }
    }

    /// Starts a jump to the square round `viewer`: the world cleared and every block asked for,
    /// to be placed within the budget and drawn when the whole square is in.
    fn begin_jump(&mut self, engine: &mut Engine, loader: &mut AssetLoader, viewer: Block) {
        engine.clear_world(loader);
        self.reset();
        self.origin = viewer;
        self.target = Some(viewer);
        for b in self.square(viewer, viewer) {
            self.asked.insert(b);
            self.workers
                .ask(Job::Block(self.generation, b, true, b == viewer), true);
        }
        if self.far > self.radius {
            self.far_asked = Some(viewer);
            self.workers.ask(
                Job::Far(
                    self.generation,
                    self.area(),
                    viewer,
                    self.far,
                    self.landmarks,
                    self.first_range(),
                ),
                true,
            );
        }
        engine.renderer.world_origin = self.area().world_origin();
        self.jump_started = Some(Instant::now());
    }

    /// Places the rest of the jump at once, waiting on the workers.
    fn complete_jump(&mut self, engine: &mut Engine, loader: &mut AssetLoader, viewer: Block) {
        let started = Instant::now();
        while self.jumping() && started.elapsed().as_secs() < 30 {
            self.receive();
            if !self.step(engine, loader, viewer) {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        }
    }

    /// Loads the square round `viewer` at once (the first, or after a jump): every block planned
    /// on the workers, then placed; the far trees follow.
    fn full_load(&mut self, engine: &mut Engine, loader: &mut AssetLoader, viewer: Block) {
        let started = Instant::now();
        // The far terrain drawn is kept, and a new one asked for if it is far, so the load waits
        // on its blocks alone.
        let kept = engine.far.take().zip(self.far_centre);
        let was = self.origin;
        engine.clear_world(loader);
        self.reset();
        self.origin = viewer;
        if let Some((mut far, c)) = kept {
            #[allow(clippy::cast_precision_loss)]
            let delta = Vec3::new(
                ((was.0 - viewer.0) * 192) as f32,
                ((was.1 - viewer.1) * 192) as f32,
                0.0,
            );
            far.translate(&engine.gpu, delta);
            let (min, max) = self.near_rect(viewer);
            far.set_near(&engine.gpu, min, max);
            engine.far = Some(far);
            self.far_centre = Some(c);
        }
        let blocks = self.square(viewer, viewer);
        for &b in &blocks {
            self.asked.insert(b);
            self.workers
                .ask(Job::Block(self.generation, b, false, b == viewer), true);
        }
        self.ask_far(viewer);
        // Wait for the plans (and the far field) to come back.
        let waiting = Instant::now();
        while blocks.iter().any(|b| !self.plans.contains_key(b)) {
            match self
                .workers
                .done
                .recv_timeout(std::time::Duration::from_secs(30))
            {
                Ok(done) => match done {
                    Done::Block(g, plan) if g == self.generation => {
                        self.plans.insert(plan.block, Arc::from(plan));
                    }
                    Done::Far(g, c, _, f) if g == self.generation && self.far_asked == Some(c) => {
                        self.far_asked = None;
                        self.far_field = Some((c, *f));
                    }
                    _ => {}
                },
                Err(_) => break,
            }
        }
        self.stats.frame_wait_ms += crate::frame_work::ms_since(waiting);
        // Placed in the order the whole area is: every block's rooms, then each one's ground,
        // statics and scenery.
        let plans: Vec<Arc<BlockPlan>> = blocks
            .iter()
            .filter_map(|b| self.plans.get(b).cloned())
            .collect();
        let mut placed: Vec<(Block, Near)> = Vec::with_capacity(plans.len());
        for p in &plans {
            let first = loader.object_mark();
            let rooms =
                world::place_rooms(engine, loader, &self.store, p, self.block_origin(p.block));
            placed.push((
                p.block,
                Near {
                    rooms,
                    instances: loader.take_placed(),
                    objects: vec![(first, loader.object_mark())],
                    ..Near::default()
                },
            ));
        }
        for (p, (_, near)) in plans.iter().zip(placed.iter_mut()) {
            let origin = self.block_origin(p.block);
            near.ground = world::place_ground(engine, loader, &self.store, &self.region, p, origin);
            if let Some(g) = near.ground.as_ref() {
                near.ground_instance = engine.scene.add_instance(g.instance()).ok();
            }
            let first = loader.object_mark();
            world::place_statics(engine, loader, &self.store, p, origin);
            world::place_scenery(engine, loader, &self.store, p, origin, 0..p.scenery.len());
            near.instances.extend(loader.take_placed());
            // Its rooms' numbers came with every block's rooms; its own follow here.
            near.objects.push((first, loader.object_mark()));
        }
        for (b, near) in placed {
            self.stats.blocks_placed += 1;
            self.near.insert(b, near);
        }
        engine.renderer.world_origin = self.area().world_origin();
        if engine.renderer.cover.is_none() {
            world::load_cover(engine, loader, &self.store, &self.region);
        }
        world::set_bed_picture(engine, loader, &self.store, &self.region);
        let r = self.radius;
        let lands: Vec<&crate::land::BlockLand> =
            plans.iter().filter_map(|p| p.land.as_ref()).collect();
        let first = (viewer.0 - r, viewer.1 - r);
        let land = world::land_field(
            &lands,
            first,
            usize::try_from(2 * r + 1).unwrap_or(1),
            self.block_origin(first).truncate(),
        );
        world::set_land(engine, land);
        if let Some(m) = loader.terrain_material(engine) {
            engine.renderer.terrain_material = m;
        }
        if self.far_field.is_some() {
            self.place_far(engine, loader, viewer);
        }
        self.centre = Some(viewer);
        self.stats.full_loads += 1;
        self.evict_if_over(engine, loader);
        self.stats.full_load_ms = started.elapsed().as_secs_f64() * 1e3;
    }

    /// Moves render space's origin to block `to`: everything placed moves the other way.
    fn rebase(&mut self, engine: &mut Engine, to: Block) {
        #[allow(clippy::cast_precision_loss)]
        let delta = Vec3::new(
            ((self.origin.0 - to.0) * 192) as f32,
            ((self.origin.1 - to.1) * 192) as f32,
            0.0,
        );
        self.origin = to;
        engine.translate(delta);
        for n in self.near.values_mut() {
            if let Some(g) = n.ground.as_mut() {
                g.translate(delta);
            }
        }
        if let Some(l) = self.loading.as_mut() {
            if let Some(g) = l.near.ground.as_mut() {
                g.translate(delta);
            }
        }
        engine.renderer.world_origin = self.area().world_origin();
        // A far field waiting moves with the rest (one being made is moved when it comes back); a
        // land field asked for in the old space is asked for again.
        if let Some((_, f)) = self.far_field.as_mut() {
            move_field(f, delta.truncate());
        }
        if let Some((_, f)) = self.above_field.as_mut() {
            move_field(f, delta.truncate());
        }
        self.land = None;
        self.land_asked = None;
        self.stats.rebases += 1;
    }
}
