//! The travel's planning, off the frame.
//!
//! Building a region of standing places, searching it for a route and planning a journey take
//! from a few milliseconds to a few seconds, far longer than a frame. They are done here, out of
//! the frame's way: on a thread of their own where the platform has threads, and a slice of a
//! few milliseconds each frame where it has none (the web). The frame asks with a
//! [`Job`](crate::planning::Job) and hears back with an [`Answer`](crate::planning::Answer) some
//! frames later; it never waits.
//!
//! The planner reads the data files through the land source the world shares with physics, and
//! decodes a landblock's cells the first time a plan needs them, here, not in the frame.

use std::collections::VecDeque;
use std::sync::Arc;

use pyreal_dat::RetailDatStore;
use pyreal_navigation::dungeon::hazards::DungeonHazardSurfaces;
use pyreal_navigation::dungeon::{
    dungeon_map, try_build_dun_patrol, DunBuildRefusal, DungeonMap, PatrolAsk, PatrolOutcome,
};
use pyreal_navigation::{
    plan_journey_or_drop, Done, FallCost, HandBack, Journey, JourneyConfig, LandAreas, NavPath,
    NoPath, Obstacle, PortalEdge, Realm, RoomBuild, RoomGraph, Task, Teleport,
};
use pyreal_primitives::{CellId, ObjectId, Position};
use pyreal_world_data::land_source::DatLandSource;

use crate::travel::{blocks_round, middle, planner, Planner};

/// Where a route or a journey goes, as the frame knows it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Goal {
    /// A place.
    Place(Position),
    /// A cell: an interior cell's middle, or a land cell's middle on the ground.
    Cell(CellId),
}

/// What the frame asks of the planning.
#[derive(Debug)]
pub enum Job {
    /// Build the region round `at`, ahead of any need for it.
    Prepare(Position),
    /// A walking route from `from` as far toward `to` as one window holds: within `reach` of it
    /// when given, and with `snap`, to the nearest place to stand within that far of it first;
    /// with `from_snap`, from the nearest place to stand within that far of `from`.
    Route {
        id: u64,
        from: Position,
        to: Goal,
        reach: Option<f32>,
        snap: Option<f32>,
        from_snap: Option<f32>,
        /// In a dungeon with a floor map, planned on it first, and as before where it has no
        /// way (RynthAi's `PlanOnFloor`): the engine's ways back to its route.
        floor: bool,
    },
    /// What a walk on a dungeon's floor map keeps out of besides the floors known to hurt: the
    /// cells of landblock `block` a hazard covers and the smaller spots, each a circle
    /// `(x, y, z, radius)`, and the openings the dungeon patrol keeps shut (RynthAi's
    /// `ShutOpenings`), replacing the last.
    FloorHazards {
        block: u16,
        cells: std::collections::BTreeSet<u32>,
        circles: Vec<(f64, f64, f64, f64)>,
        openings: std::collections::BTreeSet<u64>,
    },
    /// A journey from `from` to `to` over walking and these portals, teleports and hand-backs:
    /// `to` taken to the nearest place to stand first, and the first walk's route planned too,
    /// ending within `reach` of `to` when the journey is one walk and `reach` is given.
    Journey {
        id: u64,
        from: Position,
        to: Goal,
        portals: Vec<PortalEdge>,
        teleports: Vec<Teleport>,
        hand_backs: Vec<HandBack>,
        reach: Option<f32>,
        /// The highest drop off a ledge the journey may take, metres: one the character lands
        /// from unhurt, or that costs it no more than the share of its health allowed; `0.0` for
        /// none. A journey takes a drop only where nothing else reaches the goal.
        highest_drop: f32,
        /// What the journey's drops cost the character in health, and the most they may cost
        /// together.
        falls: Option<FallCost>,
        /// The character's player-killer status, when known.
        pk: Option<pyreal_navigation::PkStatus>,
        /// Which copy of the world `from` is in ([`JourneyConfig::copy`]).
        copy: u32,
        /// For a route someone else walks, step by step: where to stand at each of its portals and
        /// at a goal on one ([`Stands`]), or, with these portals no route uses, why there
        /// is no journey ([`NoWay`]). `None` for neither.
        route: Option<Vec<PortalEdge>>,
    },
    /// The objects in the world now (doors, other solid objects, creatures), replacing the last.
    Obstacles(Vec<Obstacle>),
    /// The cells a house's barrier keeps the character out of now, replacing the last.
    Fences(Vec<CellId>),
    /// Whether the known traps are walls where they fire from now on, or costs.
    TrapsBlock(bool),
    /// The cells the server's list floors with lava or acid now, replacing the last.
    Pools(Vec<u32>),
    /// Take out the places just ahead of where a walk stopped.
    Block { at: Position, toward: Position },
    /// Put back every place a stopped walk took out.
    Unblock,
    /// The floor at this interior place hurt the character (lava, acid): the planner learns its
    /// surfaces and keeps the cells floored with them out of routes.
    Hazard(Position),
    /// The rooms of the dungeon `at` stands in, a patrol starting there.
    Rooms { id: u64, at: Position },
    /// RynthAi's dungeon patrol laid from where the character stands, as `ask` says
    /// ([`pyreal_navigation::dungeon::patrol`]).
    DungeonPatrol { id: u64, ask: Box<PatrolAsk> },
    /// Where a body standing at `at` can walk: its realm, as a journey reads it (`nav.where`).
    Where { id: u64, at: Position },
    /// The cells of the dungeon or building `at` is in, and the ways between them (`nav.rooms`).
    Cells { id: u64, at: Position },
}

/// What the planning answers.
#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    /// A [`Job::Route`]'s route, the place it went to (after taking it to a place to stand), and
    /// the milliseconds it took to plan.
    Route {
        id: u64,
        to: Option<Position>,
        route: Result<(NavPath, bool), NoPath>,
        ms: f64,
    },
    /// A [`Job::Journey`]'s goal as a place to stand (`None` when there is no such place), the
    /// journey with the milliseconds it took to plan, and its first walk's route.
    Journey {
        id: u64,
        to: Option<Position>,
        journey: Option<(Journey, f64)>,
        first: Option<Result<(NavPath, bool), NoPath>>,
        /// Where to stand at its portals, when asked for a route.
        stands: Stands,
        /// Why there is no journey, when asked for a route and it can be told.
        no_way: Option<NoWay>,
    },
    /// A [`Job::Unblock`]: how many places were put back.
    Unblocked(usize),
    /// A [`Job::Rooms`]'s rooms, or why there are none (`outdoors`, `no_place`), and the
    /// milliseconds they took.
    Rooms {
        id: u64,
        rooms: Result<RoomGraph, String>,
        ms: f64,
    },
    /// A [`Job::DungeonPatrol`]'s patrol or why there is none, with the lines the build writes
    /// to the log, and the milliseconds it took.
    DungeonPatrol {
        id: u64,
        outcome: Box<PatrolOutcome>,
        ms: f64,
    },
    /// A [`Job::Where`]'s realm; `None` where the cells cannot be read.
    Where {
        id: u64,
        realm: Option<pyreal_navigation::Realm>,
    },
    /// A [`Job::Cells`]'s cells; `None` where they cannot be read.
    Cells {
        id: u64,
        cells: Option<pyreal_navigation::cells::Rooms>,
    },
}

/// Where to stand to use a portal: a few metres short of it, with a clear walk on to it. By the
/// journey's legs, `None` for a leg that is no portal, one the journey lands at, and one no such
/// spot was found for.
pub type Stands = Vec<Option<Position>>;

/// Why there is no journey.
#[derive(Debug, Clone, PartialEq)]
pub enum NoWay {
    /// The way there goes through this portal, which the character can't use.
    Refused(Box<PortalEdge>),
    /// No portal known leads out of where the character is.
    Out,
    /// No portal known leads to where the goal is.
    In,
}

/// How far from a portal a route stands to use it, metres, the best first: out of its touch.
const STAND_OFF: [f32; 2] = [6.0, 4.5];
/// The least a stand is off its portal once taken to a place to stand, metres.
const STAND_LEAST: f32 = 3.5;
/// How far a stand is taken to a place to stand, metres.
const STAND_SNAP: f32 = 1.5;
/// How much longer than the straight line the walk on from a stand may be, and metres over that.
const STAND_CLEAR: (f32, f32) = (1.15, 0.7);
/// How near a portal, metres, the goal is on it.
const ON_PORTAL: f32 = 3.0;

/// The spots to try to stand at round `portal`, for a walk that comes from `from`: those on its
/// side first.
fn stand_spots(portal: &Position, from: &Position) -> Vec<Position> {
    use pyreal_primitives::num::math;
    let (p, f) = (
        pyreal_navigation::global(portal),
        pyreal_navigation::global(from),
    );
    let toward = math::atan2(f64::from(f.y - p.y), f64::from(f.x - p.x));
    let mut out = Vec::new();
    for off in STAND_OFF {
        for eighths in [0, 1, -1, 2, -2, 3, -3, 4] {
            let a = toward + f64::from(eighths) * std::f64::consts::FRAC_PI_4;
            let mut at = *portal;
            #[allow(clippy::cast_possible_truncation)] // LINT-OK: a few metres.
            {
                at.frame.origin.x += (math::cos(a) * f64::from(off)) as f32;
                at.frame.origin.y += (math::sin(a) * f64::from(off)) as f32;
            }
            if at.cell.0 & 0xFFFF < 0x0100 {
                pyreal_physics::landdefs::adjust_to_outside(&mut at.cell, &mut at.frame.origin);
            }
            out.push(at);
        }
    }
    out
}

/// How far apart two places are across the ground, metres.
fn across(a: &Position, b: &Position) -> f32 {
    let (a, b) = (pyreal_navigation::global(a), pyreal_navigation::global(b));
    pyreal_primitives::num::math::hypotf(a.x - b.x, a.y - b.y)
}

/// Whether `p` stands on a portal at `portal`.
fn on_portal(p: &Position, portal: &Position) -> bool {
    let rise = pyreal_navigation::global(p).z - pyreal_navigation::global(portal).z;
    across(p, portal) <= ON_PORTAL && rise.abs() <= ON_PORTAL
}

/// How many units of work (a place sampled, decided or settled) a slice is spent in: about a
/// millisecond's.
const SLICE: u64 = 1024;

/// How near the start of a patrol a place to stand is looked for, metres.
const ROOMS_REACH: f32 = 4.0;

/// What a walk on a dungeon's floor map keeps out of besides the floors known to hurt: the
/// landblock, the cells a known hazard covers, the smaller spots, each `(x, y, z, radius)`, and
/// the openings the dungeon patrol keeps shut.
pub type FloorHazards = (
    u16,
    std::collections::BTreeSet<u32>,
    Vec<(f64, f64, f64, f64)>,
    std::collections::BTreeSet<u64>,
);

/// How far a walk on a dungeon's floor map keeps from a portal it isn't taking, metres: its
/// touch and room to spare (`PortalKeepOutDefault`).
const FLOOR_PORTAL_KEEP: f64 = pyreal_navigation::dungeon::portals::PORTAL_KEEP_OUT_DEFAULT;
/// A shut door or something solid this near a way on the floor map, metres across and within
/// [`FLOOR_LEVEL_BAND`] of its height, stands in it.
const FLOOR_DOOR_NEAR: f64 = 1.5;
/// How much further than where a trap fires a way on the floor map goes round it, metres.
const FLOOR_BERTH: [f64; 2] = pyreal_navigation::dungeon::known_hazards::FLOOR_BERTH;
const FLOOR_LEVEL_BAND: f64 = 3.0;

/// The least distance from `p` to the segment `a`-`b`.
fn off_segment(a: (f64, f64), b: (f64, f64), p: (f64, f64)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    let t = if len2 < 1e-12 {
        0.0
    } else {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0)
    };
    ((a.0 + dx * t - p.0).powi(2) + (a.1 + dy * t - p.1).powi(2)).sqrt()
}

/// The milliseconds of a frame the planning takes where it shares the frame's thread.
const FRAME_SHARE_MS: f64 = 4.0;

/// A job under way.
#[derive(Debug)]
enum Running {
    /// A region built ahead of need.
    Prepare(Box<Task>),
    /// A route.
    Route {
        id: u64,
        task: Box<Task>,
        clock: std::time::Instant,
    },
    /// A route's start taken to a place to stand, before the route is planned from there.
    Start {
        id: u64,
        task: Box<Task>,
        to: Position,
        reach: Option<f32>,
        snap: Option<f32>,
        clock: std::time::Instant,
    },
    /// A journey's goal taken to a place to stand.
    Goal { id: u64, task: Box<Task>, ask: Ask },
    /// The region round a patrol's start built, for its rooms.
    RoomsRegion {
        id: u64,
        task: Box<Task>,
        at: Position,
        clock: std::time::Instant,
    },
    /// A dungeon's rooms built over its region.
    Rooms {
        id: u64,
        build: Box<RoomBuild>,
        at: Position,
        clock: std::time::Instant,
    },
    /// A journey's first walk planned.
    First {
        id: u64,
        task: Box<Task>,
        to: Position,
        journey: (Journey, f64),
        ask: Ask,
    },
    /// A journey's portals looked round for where to stand.
    Stands(Box<StandSearch>),
}

/// The search for where to stand at a journey's portals, and at its goal when that is on one.
#[derive(Debug)]
struct StandSearch {
    id: u64,
    to: Position,
    journey: (Journey, f64),
    first: Option<Result<(NavPath, bool), NoPath>>,
    stands: Stands,
    /// The portals still to look round, the one under way last.
    todo: Vec<Around>,
    trying: Option<Trying>,
}

/// A portal to look round for where to stand.
#[derive(Debug)]
struct Around {
    /// The leg it is, `None` for the goal's.
    leg: Option<usize>,
    portal: Position,
    /// The spots round it still to try, the next last.
    spots: Vec<Position>,
    /// The cells of the buildings and the dungeon there are at hand.
    loaded: bool,
}

/// A spot being tried: taken to a place to stand, then walked from to the portal.
#[derive(Debug)]
enum Trying {
    Place(Box<Task>),
    Walk(Position, Box<Task>),
}

impl StandSearch {
    fn new(
        id: u64,
        to: Position,
        journey: (Journey, f64),
        first: Option<Result<(NavPath, bool), NoPath>>,
        ask: &Ask,
    ) -> Self {
        use pyreal_navigation::Leg;
        let legs = &journey.0.legs;
        let mut todo = Vec::new();
        let mut look = |leg, portal: Position, from: &Position| {
            let mut spots = stand_spots(&portal, from);
            spots.reverse();
            todo.push(Around {
                leg,
                portal,
                spots,
                loaded: false,
            });
        };
        // Where the last walk set out from, while the leg before was a walk.
        let mut at = ask.from;
        let mut walked = None;
        for (i, leg) in legs.iter().enumerate() {
            let before = walked.take();
            match leg {
                Leg::Walk { to } => {
                    walked = Some(at);
                    at = *to;
                }
                Leg::Portal { edge } => {
                    if let Some(from) = before {
                        look(Some(i), edge.from, &from);
                    }
                    at = edge.to.unwrap_or(at);
                }
                Leg::Teleport { teleport } => at = teleport.to,
                Leg::HandBack { hand_back } => at = hand_back.to,
                Leg::Drop { drop } => at = drop.land,
            }
        }
        let mut standing = ask.portals.iter().chain(ask.route.iter().flatten());
        if let Some(p) = standing.find(|e| on_portal(&to, &e.from)) {
            look(None, p.from, &walked.unwrap_or(at));
        }
        Self {
            id,
            to,
            stands: vec![None; legs.len()],
            journey,
            first,
            todo,
            trying: None,
        }
    }

    /// The spot tried was clear: that portal is done.
    fn found(&mut self, stand: Position) {
        match self.todo.pop().map(|a| a.leg) {
            Some(Some(leg)) => self.stands[leg] = Some(stand),
            Some(None) => {
                if let Some(pyreal_navigation::Leg::Walk { to }) = self.journey.0.legs.last_mut() {
                    *to = stand;
                }
                self.to = stand;
            }
            None => {}
        }
    }

    fn answer(self) -> Answer {
        Answer::Journey {
            id: self.id,
            to: Some(self.to),
            journey: Some(self.journey),
            first: self.first,
            stands: self.stands,
            no_way: None,
        }
    }
}

/// The task a route from `from` to `to` is planned by: ending within `reach` of it when given,
/// `to` first taken to the nearest place to stand within `snap` of it.
const fn route_task(from: Position, to: Position, reach: Option<f32>, snap: Option<f32>) -> Task {
    match reach {
        Some(r) => Task::approach(from, to, r, snap),
        None => Task::route(from, to, snap),
    }
}

/// What a journey was asked over.
#[derive(Debug)]
struct Ask {
    from: Position,
    portals: Vec<PortalEdge>,
    teleports: Vec<Teleport>,
    hand_backs: Vec<HandBack>,
    reach: Option<f32>,
    highest_drop: f32,
    falls: Option<FallCost>,
    pk: Option<pyreal_navigation::PkStatus>,
    copy: u32,
    route: Option<Vec<PortalEdge>>,
}

/// The planner and its jobs, wherever they run.
struct Worker {
    land: Arc<DatLandSource>,
    nav: Planner,
    queue: VecDeque<Job>,
    /// The landblocks whose cells the next job reads, still to decode, one a slice, each with
    /// whether it holds one of the job's ends (only those are loaded with their dungeons); and
    /// the job.
    loading: VecDeque<(pyreal_primitives::LandblockId, bool)>,
    loaded_for: Option<Job>,
    running: Option<Running>,
    /// The objects in the world last set.
    obstacles: Vec<ObjectId>,
    /// The dungeon map last built, and its landblock: a patrol is laid again and again in one
    /// dungeon, and RynthAi keeps the last one's map as this does.
    dungeon_map: Option<(u16, Option<DungeonMap>)>,
    /// The lava and acid floor pictures last asked about, and the floor cells they mark, kept for
    /// the last landblock.
    hazard_surfaces: Option<(Vec<u32>, DungeonHazardSurfaces)>,
    /// The land's areas, while they are being worked out on a thread of their own.
    areas: Option<std::sync::mpsc::Receiver<Arc<LandAreas>>>,
    /// The hazards a walk on a dungeon's floor map keeps out of ([`Job::FloorHazards`]).
    floor_hazards: Option<FloorHazards>,
}

impl Worker {
    fn new(land: Arc<DatLandSource>, store: &Arc<RetailDatStore>) -> Result<Self, String> {
        let nav = planner(&land, store)?;
        Ok(Self {
            areas: None,
            land,
            nav,
            queue: VecDeque::new(),
            loading: VecDeque::new(),
            loaded_for: None,
            running: None,
            obstacles: Vec::new(),
            dungeon_map: None,
            hazard_surfaces: None,
            floor_hazards: None,
        })
    }

    /// Take the land's areas once they are worked out; with `wait`, wait for them. A journey waits:
    /// planned without them, it would walk up a cliff onto land no walk reaches.
    fn take_areas(&mut self, wait: bool) {
        let Some(rx) = &self.areas else { return };
        let got = if wait {
            rx.recv()
                .map_err(|_| std::sync::mpsc::TryRecvError::Disconnected)
        } else {
            rx.try_recv()
        };
        match got {
            Ok(areas) => {
                self.nav.set_land_areas(areas);
                self.areas = None;
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => self.areas = None,
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
        }
    }

    /// Where a body standing at `p` can walk: the stretch of floor a walk joins where the dungeon's
    /// places are built, else the realm its cell is in.
    fn realm_of(&self, p: &Position) -> Option<pyreal_navigation::Realm> {
        self.nav.walk_set(p).or_else(|| self.nav.realm(p))
    }

    /// Where a goal is, once its landblock's cells are decoded.
    fn place_of(&self, goal: Goal) -> Option<Position> {
        match goal {
            Goal::Place(p) => Some(p),
            Goal::Cell(c) => middle(&self.land, c),
        }
    }

    /// The landblocks whose cells `job` reads: round its two ends, as the client keeps them.
    fn blocks_of(job: &Job) -> Vec<(pyreal_primitives::LandblockId, bool)> {
        let cell = |g: &Goal| match g {
            Goal::Place(p) => p.cell,
            Goal::Cell(c) => *c,
        };
        let (blocks, ends) = match job {
            Job::Prepare(at)
            | Job::Rooms { at, .. }
            | Job::Where { at, .. }
            | Job::Cells { at, .. } => (blocks_round(at.cell, at.cell), vec![at.cell]),
            Job::Route { from, to, .. } => {
                (blocks_round(from.cell, cell(to)), vec![from.cell, cell(to)])
            }
            Job::Journey { from, to, .. } => {
                let mut v = blocks_round(from.cell, from.cell);
                v.extend(blocks_round(cell(to), cell(to)));
                (v, vec![from.cell, cell(to)])
            }
            // A dungeon's cells for its map are read off disk by the build itself.
            Job::Obstacles(_)
            | Job::Fences(_)
            | Job::TrapsBlock(_)
            | Job::Pools(_)
            | Job::Block { .. }
            | Job::Unblock
            | Job::Hazard(_)
            | Job::FloorHazards { .. }
            | Job::DungeonPatrol { .. } => (Vec::new(), Vec::new()),
        };
        blocks
            .into_iter()
            .map(|b| (b, ends.iter().any(|c| c.0 >> 16 == u32::from(b.0))))
            .collect()
    }

    /// Start the next job, or do a quick one whole.
    fn start(&mut self, job: Job, out: &mut Vec<Answer>) {
        match job {
            Job::Obstacles(list) => {
                for id in std::mem::take(&mut self.obstacles) {
                    self.nav.remove_obstacle(id);
                }
                for o in list {
                    self.obstacles.push(o.id);
                    self.nav.set_obstacle(o);
                }
            }
            Job::Fences(cells) => self.nav.set_fenced_cells(cells),
            Job::TrapsBlock(on) => self.nav.set_traps_block(on),
            Job::Pools(cells) => self.nav.set_pools(cells),
            Job::Hazard(at) => {
                let learned = self.nav.learn_hazard(&at);
                if !learned.is_empty() {
                    tracing::info!(
                        target: "travel",
                        "the floor at {:08X} hurts: surfaces {learned:08X?} kept out of routes",
                        at.cell.0
                    );
                }
            }
            Job::Block { at, toward } => {
                self.nav.block_ahead(&at, &toward);
            }
            Job::FloorHazards {
                block,
                cells,
                circles,
                openings,
            } => self.floor_hazards = Some((block, cells, circles, openings)),
            Job::Unblock => out.push(Answer::Unblocked(self.nav.unblock())),
            Job::Prepare(at) => {
                self.running = Some(Running::Prepare(Box::new(Task::place(at, 0.0))));
            }
            Job::DungeonPatrol { id, ask } => {
                let clock = std::time::Instant::now();
                let outcome = self.dungeon_patrol(&ask);
                out.push(Answer::DungeonPatrol {
                    id,
                    outcome: Box::new(outcome),
                    ms: clock.elapsed().as_secs_f64() * 1000.0,
                });
            }
            Job::Where { id, at } => {
                self.take_areas(true);
                out.push(Answer::Where {
                    id,
                    realm: self.realm_of(&at),
                });
            }
            Job::Cells { id, at } => out.push(Answer::Cells {
                id,
                cells: self.nav.cells(&at),
            }),
            Job::Rooms { id, at } => {
                if at.cell.0 & 0xFFFF < 0x0100 {
                    out.push(Answer::Rooms {
                        id,
                        rooms: Err("outdoors".into()),
                        ms: 0.0,
                    });
                    return;
                }
                self.running = Some(Running::RoomsRegion {
                    id,
                    task: Box::new(Task::place(at, ROOMS_REACH)),
                    at,
                    clock: std::time::Instant::now(),
                });
            }
            Job::Route {
                id,
                from,
                to,
                reach,
                snap,
                from_snap,
                floor,
            } => {
                let clock = std::time::Instant::now();
                let Some(to) = self.place_of(to) else {
                    out.push(Answer::Route {
                        id,
                        to: None,
                        route: Err(NoPath::NoStandingPlace(pyreal_navigation::End::Goal)),
                        ms: 0.0,
                    });
                    return;
                };
                if floor {
                    if let Some(path) = self.floor_route(&from, &to) {
                        out.push(Answer::Route {
                            id,
                            to: Some(to),
                            route: Ok((path, true)),
                            ms: clock.elapsed().as_secs_f64() * 1000.0,
                        });
                        return;
                    }
                }
                self.running = Some(match from_snap {
                    Some(r) => Running::Start {
                        id,
                        task: Box::new(Task::place(from, r)),
                        to,
                        reach,
                        snap,
                        clock,
                    },
                    None => Running::Route {
                        id,
                        task: Box::new(route_task(from, to, reach, snap)),
                        clock,
                    },
                });
            }
            Job::Journey {
                id,
                from,
                to,
                portals,
                teleports,
                hand_backs,
                reach,
                highest_drop,
                falls,
                pk,
                copy,
                route,
            } => {
                self.take_areas(true);
                let Some(mut to) = self.place_of(to) else {
                    out.push(Answer::Journey {
                        id,
                        to: None,
                        journey: None,
                        first: None,
                        stands: Vec::new(),
                        no_way: None,
                    });
                    return;
                };
                // A spot on the map with no height of its own is on the land there.
                if route.is_some() && to.frame.origin.z == 0.0 {
                    self.ground(&mut to);
                }
                self.running = Some(Running::Goal {
                    id,
                    task: Box::new(Task::place(to, 12.0)),
                    ask: Ask {
                        from,
                        portals,
                        teleports,
                        hand_backs,
                        reach,
                        highest_drop,
                        falls,
                        pk,
                        copy,
                        route,
                    },
                });
            }
        }
    }

    /// The patrol `ask` asks for, built whole: the dungeon's map and its lava and acid floor cells
    /// read from the planner's source, once for a landblock, and the patrol laid over them.
    fn dungeon_patrol(&mut self, ask: &PatrolAsk) -> PatrolOutcome {
        // A saved route described reads the cells of any landblock (`/ra dunroute info`).
        if let Some(pyreal_navigation::dungeon::RouteAsk::Info { points, circular }) = &ask.route {
            return pyreal_navigation::dungeon::route_maker::info_outcome(
                ask,
                points,
                *circular,
                self.nav.source(),
            );
        }
        let block = ask.landblock();
        let indoors = ask.player_cell & 0xFFFF >= 0x0100;
        // A patrol follows the character into a dungeon and never into a building's cells on the
        // landscape (`IsDungeonLandblock`), which open onto the land.
        if ask.follow && indoors {
            #[allow(clippy::cast_possible_truncation)]
            let at = Position::new(
                CellId(ask.player_cell),
                pyreal_primitives::Frame::new(
                    pyreal_primitives::Vec3::new(ask.x as f32, ask.y as f32, ask.z as f32),
                    pyreal_primitives::Quat::IDENTITY,
                ),
            );
            if self.nav.realm(&at).is_some_and(Realm::is_outdoors) {
                return PatrolOutcome::refused(DunBuildRefusal::Building, "a building");
            }
        }
        if indoors && self.dungeon_map.as_ref().is_none_or(|(b, _)| *b != block) {
            self.dungeon_map = Some((block, dungeon_map(self.nav.source(), block)));
        }
        let map = self
            .dungeon_map
            .as_ref()
            .filter(|(b, _)| indoors && *b == block)
            .and_then(|(_, m)| m.as_ref());
        let surface = (indoors && map.is_some()).then(|| {
            if self
                .hazard_surfaces
                .as_ref()
                .is_none_or(|(t, _)| *t != ask.hazard_textures)
            {
                self.hazard_surfaces = Some((
                    ask.hazard_textures.clone(),
                    DungeonHazardSurfaces::new(ask.hazard_textures.iter().copied()),
                ));
            }
            self.hazard_surfaces
                .as_mut()
                .map(|(_, h)| h.compute_hazard_cells(block, self.nav.source()))
                .unwrap_or_default()
        });
        try_build_dun_patrol(ask, map, surface.as_ref())
    }

    /// The walk from `from` to `to` on the floor map of the dungeon both stand in (RynthAi's
    /// `PlanOnFloor`, 2026-12-15): kept [`WAY_BACK_ROOM`](pyreal_navigation::dungeon::floor_way::WAY_BACK_ROOM)
    /// from walls where there is room, out of the floors that hurt, the hazards the host told
    /// ([`Job::FloorHazards`]) and the portals, and a character beside the floor a body fits on
    /// stepped back onto it first. `None` where it can't be planned so: outdoors, in a building,
    /// with no map or no way on it, or with a shut door or something solid by the way, which the
    /// floor map doesn't know and the regions' planner walks round or opens.
    fn floor_route(&mut self, from: &Position, to: &Position) -> Option<NavPath> {
        use pyreal_navigation::dungeon::{way_on_floor, Avoid, FloorWay};
        use pyreal_navigation::{DoorState, ObstacleKind};
        let indoors = |p: &Position| p.cell.0 & 0xFFFF >= 0x0100;
        if !indoors(from) || !indoors(to) || from.cell.0 >> 16 != to.cell.0 >> 16 {
            return None;
        }
        if self.nav.realm(from) == Some(Realm::Outdoors) {
            return None;
        }
        let block = u16::try_from(from.cell.0 >> 16).ok()?;
        if self.dungeon_map.as_ref().is_none_or(|(b, _)| *b != block) {
            self.dungeon_map = Some((block, dungeon_map(self.nav.source(), block)));
        }
        let dm = self.dungeon_map.as_ref().and_then(|(_, m)| m.as_ref())?;
        let map = dm.geometry.floor_map()?;
        let mut cells = self.nav.hurting_cells(block, dm.graph.keys().copied());
        let mut circles = Vec::new();
        // The traps and harmful spots, each where it fires.
        let mut spots = Vec::new();
        // ORDER-OK: lookup only.
        let mut openings = std::collections::HashSet::new();
        if let Some((_, c, told, shut)) = self.floor_hazards.as_ref().filter(|(b, ..)| *b == block)
        {
            cells.extend(c.iter().copied());
            spots.extend(told.iter().copied());
            openings.extend(shut.iter().copied());
        }
        // Pyreal's traps: with traps walls the listed pools are kept out of too. Where the floor
        // map leaves no way round a plate, the regions' planner walls it off or crosses at a cost.
        let (traps_block, _) = self.nav.trap_rule();
        if traps_block {
            cells.extend(self.nav.pools_in(block));
        }
        let mut shut = Vec::new();
        for (p, kind) in self.nav.obstacles_in(block) {
            let o = p.frame.origin;
            let at = (f64::from(o.x), f64::from(o.y), f64::from(o.z));
            match kind {
                ObstacleKind::Portal => circles.push((at.0, at.1, at.2, FLOOR_PORTAL_KEEP)),
                ObstacleKind::Trap(cm) => {
                    spots.push((
                        at.0,
                        at.1,
                        at.2,
                        f64::from(cm) / 100.0 + self.nav.trap_body(),
                    ));
                }
                ObstacleKind::Solid | ObstacleKind::Door(DoorState::Closed | DoorState::Locked) => {
                    shut.push(at);
                }
                _ => {}
            }
        }
        let xyz = |p: &Position| {
            let o = p.frame.origin;
            (f64::from(o.x), f64::from(o.y), f64::from(o.z))
        };
        // Wide of the traps where there is room, by the least berth where there is less.
        let berths = if spots.is_empty() {
            &FLOOR_BERTH[..1]
        } else {
            &FLOOR_BERTH[..]
        };
        let mut found = Err("no walkable way on the dungeon's floor map");
        for berth in berths {
            let mut round = circles.clone();
            // A berth never takes in where the character stands: the way out of it is walked.
            let me = xyz(from);
            round.extend(spots.iter().map(|&(x, y, z, r)| {
                let off = if (me.2 - z).abs() <= FLOOR_LEVEL_BAND {
                    pyreal_primitives::num::math::hypot(me.0 - x, me.1 - y)
                } else {
                    f64::MAX
                };
                (x, y, z, (r + berth).min((off - 0.1).max(r)))
            }));
            let avoid = Avoid {
                cells: (!cells.is_empty()).then_some(&cells),
                circles: round,
                openings: (!openings.is_empty()).then(|| openings.clone()),
            };
            found = way_on_floor(&map, xyz(from), xyz(to), &avoid);
            if found.is_ok() {
                break;
            }
        }
        let steps = match found {
            Ok(FloorWay::Straight) => Vec::new(),
            Ok(FloorWay::Way(steps)) => steps,
            Err(why) => {
                tracing::info!(target: "travel", "the floor map has no way back: {why}");
                return None;
            }
        };
        #[allow(clippy::cast_possible_truncation)]
        let corners: Vec<Position> = std::iter::once(*from)
            .chain(steps.iter().map(|s| {
                Position::new(
                    CellId(s.cell),
                    pyreal_primitives::Frame::new(
                        pyreal_primitives::Vec3::new(s.x as f32, s.y as f32, s.z as f32),
                        pyreal_primitives::Quat::IDENTITY,
                    ),
                )
            }))
            .chain(std::iter::once(*to))
            .collect();
        let by_the_way = corners.windows(2).any(|w| {
            let (a, b) = (xyz(&w[0]), xyz(&w[1]));
            shut.iter().any(|&p| {
                (p.2 - a.2).abs() < FLOOR_LEVEL_BAND
                    && off_segment((a.0, a.1), (b.0, b.1), (p.0, p.1)) < FLOOR_DOOR_NEAR
            })
        });
        if by_the_way {
            tracing::info!(
                target: "travel",
                "the floor map's way passes a shut door or something solid: planned as before"
            );
            return None;
        }
        tracing::info!(
            target: "travel",
            "the way on the dungeon's floor map: {} corners",
            steps.len()
        );
        let n = corners.len();
        Some(NavPath {
            waypoints: corners
                .into_iter()
                .map(|position| pyreal_navigation::Waypoint {
                    position,
                    action: None,
                })
                .collect(),
            legs: vec![Vec::new(); n - 1],
            goal_offset: 0.0,
            cuts: vec![0.0; n],
        })
    }

    /// Have the cells round a walk from `a` to `b` decoded before the running job goes on: a
    /// region built without the buildings there has none of their walls, and is kept.
    fn load_round(&mut self, a: CellId, b: CellId) {
        let end =
            |l: pyreal_primitives::LandblockId| [a, b].iter().any(|c| c.0 >> 16 == u32::from(l.0));
        self.loading
            .extend(blocks_round(a, b).into_iter().map(|l| (l, end(l))));
    }

    /// `p` put on the land, when it is outdoors.
    fn ground(&self, p: &mut Position) {
        if p.cell.0 & 0xFFFF < 0x0100 {
            let block = pyreal_primitives::LandblockId(u16::try_from(p.cell.0 >> 16).unwrap_or(0));
            let o = &mut p.frame.origin;
            o.z = self.land.ground_height(block, o.x, o.y).unwrap_or(o.z);
        }
    }

    /// The next step of the search for where to stand; its answer once every portal is done.
    fn stand_step(
        &mut self,
        mut s: Box<StandSearch>,
        budget: &mut u64,
    ) -> Result<Answer, Box<StandSearch>> {
        let Some(around) = s.todo.last_mut() else {
            return Ok(s.answer());
        };
        let portal = around.portal;
        if !std::mem::replace(&mut around.loaded, true) {
            self.load_round(portal.cell, portal.cell);
            return Err(s);
        }
        match s.trying.take() {
            None => match around.spots.pop() {
                Some(mut at) => {
                    self.ground(&mut at);
                    s.trying = Some(Trying::Place(Box::new(Task::place(at, STAND_SNAP))));
                }
                // No clear spot: the portal goes without.
                None => {
                    s.todo.pop();
                }
            },
            Some(Trying::Place(mut task)) => match self.nav.advance(&mut task, budget) {
                None => s.trying = Some(Trying::Place(task)),
                Some(Done::Place(Ok(p))) if across(&p, &portal) >= STAND_LEAST => {
                    let walk = Task::route(p, portal, Some(ON_PORTAL));
                    s.trying = Some(Trying::Walk(p, Box::new(walk)));
                }
                Some(_) => {}
            },
            Some(Trying::Walk(p, mut task)) => match self.nav.advance(&mut task, budget) {
                None => s.trying = Some(Trying::Walk(p, task)),
                Some(Done::Route(Ok((path, true))))
                    if path.length() <= across(&p, &portal) * STAND_CLEAR.0 + STAND_CLEAR.1 =>
                {
                    s.found(p);
                }
                Some(_) => {}
            },
        }
        Err(s)
    }

    /// Why no journey reaches `to`, with the portals the character can't use at hand.
    fn no_way(&self, ask: &Ask, to: &Position) -> Option<NoWay> {
        use pyreal_navigation::{Leg, Realm};
        let refused = ask.route.as_ref()?;
        if let Some((j, _)) = self.journey(ask, to, refused) {
            return j.legs.into_iter().find_map(|l| match l {
                Leg::Portal { edge } if refused.contains(&edge) => {
                    Some(NoWay::Refused(Box::new(edge)))
                }
                _ => None,
            });
        }
        let areas = self.nav.land_areas();
        let in_realm = |p: &Position, r: Option<Realm>| {
            let outdoors = p.cell.0 & 0xFFFF < 0x0100;
            match r {
                Some(Realm::Land(_)) if !outdoors => self.nav.realm(p) == r,
                Some(Realm::Land(a)) => areas.is_some_and(|x| x.area_at(p) == Some(a)),
                Some(Realm::Dungeon(b)) => !outdoors && p.cell.0 >> 16 == u32::from(b),
                Some(Realm::Part(c) | Realm::Set { part: c, .. }) => {
                    !outdoors && p.cell.0 >> 16 == c.0 >> 16
                }
                // Not known where it is: taken as there.
                Some(Realm::Outdoors) | None => true,
            }
        };
        let edges = || ask.portals.iter().chain(refused);
        let (here, there) = (self.realm_of(&ask.from), self.realm_of(to));
        if !edges().any(|e| e.to.as_ref().is_some_and(|t| in_realm(t, there))) {
            Some(NoWay::In)
        } else if !edges().any(|e| in_realm(&e.from, here)) {
            Some(NoWay::Out)
        } else {
            None
        }
    }

    /// The journey from `from` to `to`, over the portals of `more` too, and how long it took to
    /// plan.
    fn journey(&self, ask: &Ask, to: &Position, more: &[PortalEdge]) -> Option<(Journey, f64)> {
        let clock = std::time::Instant::now();
        let nav = &self.nav;
        // An interior cell of a landblock that is not loaded is taken for a dungeon, as nearly
        // every portal's far end is: loading every landblock a portal names would cost more than
        // the plan. The landblocks round the body and the goal are loaded, so a building's inside
        // there is told from a dungeon. Where the dungeon's places are built, the stretch of floor
        // a walk joins: a part's floors under holes in its upper ones are apart.
        let realm_off = |p: &Position, off: Option<(u32, u32)>| {
            let realm = nav.walk_set(p).or_else(|| nav.realm(p)).or_else(|| {
                (p.cell.0 & 0xFFFF >= 0x0100)
                    .then(|| Realm::Dungeon(u16::try_from(p.cell.0 >> 16).unwrap_or(0)))
            });
            match (realm, off) {
                (Some(Realm::Land(a)), Some((small, round))) if a == small => {
                    Some(Realm::Land(round))
                }
                _ => realm,
            }
        };
        let portals: Vec<&PortalEdge> = ask.portals.iter().chain(more).collect();
        // A drop off a ledge only where nothing else reaches the goal: one way, and only within
        // the highest drop asked for.
        let drops = || {
            if ask.highest_drop <= 0.0 {
                return Vec::new();
            }
            [&ask.from, to]
                .into_iter()
                .flat_map(|p| nav.drops(p, ask.highest_drop))
                .collect()
        };
        let plan_off = |copy: u32, off: Option<(u32, u32)>| {
            plan_journey_or_drop(
                &ask.from,
                to,
                &portals,
                &ask.teleports,
                &ask.hand_backs,
                drops,
                &|p: &Position| realm_off(p, off),
                // A walk in a dungeon goes the way its cells join, not the straight line.
                &|a: &Position, b: &Position| nav.dungeon_walk(a, b),
                &JourneyConfig {
                    falls: ask.falls,
                    pk: ask.pk,
                    copy,
                    ..JourneyConfig::default()
                },
            )
        };
        // Off a small plateau or ledge no portal leads from, down its side.
        let down = (ask.from.cell.0 & 0xFFFF < 0x0100)
            .then(|| nav.land_areas().and_then(|a| a.off_small(&ask.from)))
            .flatten();
        let plan = |copy: u32| {
            plan_off(copy, None).or_else(|| down.and_then(|off| plan_off(copy, Some(off))))
        };
        // Outside the hubs another copy has most of the ordinary world's portals too, and no list
        // says which: the quicker way with them or without.
        let same = (ask.copy != 0 && !pyreal_navigation::hubs::is_hub(ask.from.cell))
            .then(|| plan(0))
            .flatten();
        let j = [plan(ask.copy), same]
            .into_iter()
            .flatten()
            .min_by(|a, b| a.seconds.total_cmp(&b.seconds))?;
        Some((j, clock.elapsed().as_secs_f64() * 1000.0))
    }

    /// Work on the running job for a slice; its answer, and whether it is over.
    fn slice(&mut self, units: u64, out: &mut Vec<Answer>) {
        let Some(running) = self.running.take() else {
            return;
        };
        let mut budget = units;
        self.running = match running {
            Running::Prepare(mut task) => match self.nav.advance(&mut task, &mut budget) {
                Some(_) => None,
                None => Some(Running::Prepare(task)),
            },
            Running::RoomsRegion {
                id,
                mut task,
                at,
                clock,
            } => match self.nav.advance(&mut task, &mut budget) {
                Some(Done::Place(Ok(_)) | Done::Route(_)) => self.start_rooms(id, at, clock, out),
                Some(Done::Place(Err(_))) => {
                    out.push(Answer::Rooms {
                        id,
                        rooms: Err("no_place".into()),
                        ms: clock.elapsed().as_secs_f64() * 1000.0,
                    });
                    None
                }
                None => Some(Running::RoomsRegion {
                    id,
                    task,
                    at,
                    clock,
                }),
            },
            Running::Rooms {
                id,
                mut build,
                at,
                clock,
            } => match self.nav.region(at.cell) {
                // The region was built again meanwhile: the rooms start over on the new one.
                Ok(r) if r.serial() != build.serial() => self.start_rooms(id, at, clock, out),
                Ok(r) => match build.advance(r, &mut budget) {
                    Some(g) => {
                        out.push(Answer::Rooms {
                            id,
                            rooms: Ok(g),
                            ms: clock.elapsed().as_secs_f64() * 1000.0,
                        });
                        None
                    }
                    None => Some(Running::Rooms {
                        id,
                        build,
                        at,
                        clock,
                    }),
                },
                Err(_) => {
                    out.push(Answer::Rooms {
                        id,
                        rooms: Err("no_place".into()),
                        ms: clock.elapsed().as_secs_f64() * 1000.0,
                    });
                    None
                }
            },
            Running::Route {
                id,
                mut task,
                clock,
            } => match self.nav.advance(&mut task, &mut budget) {
                Some(Done::Route(route)) => {
                    out.push(Answer::Route {
                        id,
                        to: Some(task.destination()),
                        route,
                        ms: clock.elapsed().as_secs_f64() * 1000.0,
                    });
                    None
                }
                Some(Done::Place(_)) => None,
                None => Some(Running::Route { id, task, clock }),
            },
            Running::Start {
                id,
                mut task,
                to,
                reach,
                snap,
                clock,
            } => match self.nav.advance(&mut task, &mut budget) {
                Some(done) => {
                    let from = match done {
                        Done::Place(Ok(p)) => p,
                        _ => task.destination(),
                    };
                    Some(Running::Route {
                        id,
                        task: Box::new(route_task(from, to, reach, snap)),
                        clock,
                    })
                }
                None => Some(Running::Start {
                    id,
                    task,
                    to,
                    reach,
                    snap,
                    clock,
                }),
            },
            Running::Goal { id, mut task, ask } => match self.nav.advance(&mut task, &mut budget) {
                Some(done) => {
                    let to = match done {
                        Done::Place(Ok(p)) => p,
                        _ => task.destination(),
                    };
                    match self.journey(&ask, &to, &[]) {
                        Some(journey) => {
                            // The first walk's route, as the journey's first walk plans it.
                            let first = match journey.0.legs.first() {
                                Some(pyreal_navigation::Leg::Walk { to: end }) => {
                                    self.load_round(ask.from.cell, end.cell);
                                    let reach = ask.reach.filter(|_| journey.0.legs.len() == 1);
                                    Some(match reach {
                                        Some(r) => Task::approach(ask.from, *end, r, None),
                                        None => Task::route(ask.from, *end, None),
                                    })
                                }
                                _ => None,
                            };
                            match first {
                                Some(task) => Some(Running::First {
                                    id,
                                    task: Box::new(task),
                                    to,
                                    journey,
                                    ask,
                                }),
                                None => Self::planned(id, to, journey, None, &ask, out),
                            }
                        }
                        None => {
                            out.push(Answer::Journey {
                                id,
                                to: Some(to),
                                journey: None,
                                first: None,
                                stands: Vec::new(),
                                no_way: self.no_way(&ask, &to),
                            });
                            None
                        }
                    }
                }
                None => Some(Running::Goal { id, task, ask }),
            },
            Running::First {
                id,
                mut task,
                to,
                journey,
                ask,
            } => match self.nav.advance(&mut task, &mut budget) {
                Some(done) => {
                    let first = match done {
                        Done::Route(r) => r,
                        Done::Place(_) => Err(NoPath::Unreachable),
                    };
                    Self::planned(id, to, journey, Some(first), &ask, out)
                }
                None => Some(Running::First {
                    id,
                    task,
                    to,
                    journey,
                    ask,
                }),
            },
            Running::Stands(search) => match self.stand_step(search, &mut budget) {
                Ok(answer) => {
                    out.push(answer);
                    None
                }
                Err(search) => Some(Running::Stands(search)),
            },
        };
    }

    /// A journey planned with its first walk: answered, or for a route its portals looked round.
    fn planned(
        id: u64,
        to: Position,
        journey: (Journey, f64),
        first: Option<Result<(NavPath, bool), NoPath>>,
        ask: &Ask,
        out: &mut Vec<Answer>,
    ) -> Option<Running> {
        if ask.route.is_some() {
            return Some(Running::Stands(Box::new(StandSearch::new(
                id, to, journey, first, ask,
            ))));
        }
        out.push(Answer::Journey {
            id,
            to: Some(to),
            journey: Some(journey),
            first,
            stands: Vec::new(),
            no_way: None,
        });
        None
    }

    /// The rooms of the region `at` stands in, started over its built region.
    fn start_rooms(
        &mut self,
        id: u64,
        at: Position,
        clock: std::time::Instant,
        out: &mut Vec<Answer>,
    ) -> Option<Running> {
        let started = self
            .nav
            .region(at.cell)
            .map(|_| ())
            .map_err(|_| String::from("no_place"))
            .and_then(|()| self.nav.room_build(&at));
        match started {
            Ok(build) => Some(Running::Rooms {
                id,
                build: Box::new(build),
                at,
                clock,
            }),
            Err(why) => {
                out.push(Answer::Rooms {
                    id,
                    rooms: Err(why),
                    ms: clock.elapsed().as_secs_f64() * 1000.0,
                });
                None
            }
        }
    }

    /// Work through the jobs: all of them, or until `deadline` passes.
    fn work(&mut self, deadline: Option<std::time::Instant>) -> Vec<Answer> {
        let mut out = Vec::new();
        self.take_areas(false);
        loop {
            if let Some((block, end)) = self.loading.pop_front() {
                self.land.load_block_cells_for_planning(block, end);
            } else if let Some(job) = self.loaded_for.take() {
                self.start(job, &mut out);
                continue;
            } else if self.running.is_none() {
                let Some(job) = self.queue.pop_front() else {
                    break;
                };
                // A job that plans first has the cells it reads decoded, a landblock a slice.
                self.loading = Self::blocks_of(&job).into();
                self.loaded_for = Some(job);
                continue;
            } else {
                self.slice(if deadline.is_some() { SLICE } else { u64::MAX }, &mut out);
            }
            if deadline.is_some_and(|d| std::time::Instant::now() >= d) {
                break;
            }
        }
        out
    }
}

/// The land's areas, worked out from `land`'s data files on a thread of their own: what a journey
/// walks between outdoors.
///
/// # Errors
/// The thread does not start.
fn land_areas(
    land: &Arc<DatLandSource>,
) -> Result<std::sync::mpsc::Receiver<Arc<LandAreas>>, String> {
    let (tx, rx) = std::sync::mpsc::channel();
    let land = Arc::clone(land);
    std::thread::Builder::new()
        .name(String::from("land areas"))
        .spawn(move || {
            let clock = std::time::Instant::now();
            let wade = pyreal_navigation::NavConfig::default().wade;
            let areas = LandAreas::build(&mut |id| land.landblock_unkept(id), wade);
            tracing::info!(
                target: "travel",
                "the land's areas: {} in {:.0} ms",
                areas.count(),
                clock.elapsed().as_secs_f64() * 1000.0
            );
            let _ = tx.send(Arc::new(areas));
        })
        .map_err(|e| e.to_string())?;
    Ok(rx)
}

/// Where the planning runs.
enum Backend {
    /// On a thread of its own: jobs go to it and answers come back over channels.
    Thread {
        jobs: std::sync::mpsc::Sender<Job>,
        answers: std::sync::mpsc::Receiver<Answer>,
    },
    /// In the frame's own thread, a slice of each frame.
    Frame(Box<Worker>),
    /// Nothing is planned and nothing answers: for a test that answers the travel by hand.
    #[cfg(test)]
    Held(Option<Job>),
}

/// The travel's planning, off the frame.
pub struct Planning {
    backend: Backend,
    /// Jobs asked for and not yet answered, and answers not yet taken: whether it has work.
    asked: usize,
    /// Where it shares the frame's thread: whether each frame takes one step of its work (a
    /// landblock's cells read, or one slice of a search) rather than its share of the frame's time.
    one_step: bool,
}

impl std::fmt::Debug for Planning {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Planning")
            .field("asked", &self.asked)
            .finish_non_exhaustive()
    }
}

impl Planning {
    /// The planning over `land`, its setups and outdoor placements read from `store`: on a
    /// thread of its own where the platform has threads.
    ///
    /// # Errors
    /// The region's data does not read.
    pub fn new(land: &Arc<DatLandSource>, store: &Arc<RetailDatStore>) -> Result<Self, String> {
        Self::threaded(land, store)
    }

    /// The planning on a thread of its own, and the land's areas worked out on another.
    fn threaded(land: &Arc<DatLandSource>, store: &Arc<RetailDatStore>) -> Result<Self, String> {
        let (jobs, inbox) = std::sync::mpsc::channel::<Job>();
        let (outbox, answers) = std::sync::mpsc::channel::<Answer>();
        let (ready, built) = std::sync::mpsc::channel::<Result<(), String>>();
        let areas = land_areas(land)?;
        let (land, store) = (Arc::clone(land), Arc::clone(store));
        std::thread::Builder::new()
            .name(String::from("travel planning"))
            .spawn(move || {
                let mut worker = match Worker::new(land, &store) {
                    Ok(mut w) => {
                        w.areas = Some(areas);
                        let _ = ready.send(Ok(()));
                        w
                    }
                    Err(e) => {
                        let _ = ready.send(Err(e));
                        return;
                    }
                };
                // Each job as it comes; what has queued meanwhile is taken in order before the
                // next, so the objects set are the latest when a plan starts.
                while let Ok(job) = inbox.recv() {
                    worker.queue.push_back(job);
                    worker.queue.extend(inbox.try_iter());
                    for a in worker.work(None) {
                        if outbox.send(a).is_err() {
                            return;
                        }
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        built
            .recv()
            .map_err(|_| String::from("the planning thread stopped"))??;
        Ok(Self {
            backend: Backend::Thread { jobs, answers },
            asked: 0,
            one_step: false,
        })
    }

    /// The planning in the frame's own thread, a slice of each frame. The land's areas are not
    /// worked out: every place outdoors is one realm.
    ///
    /// # Errors
    /// The region's data does not read.
    pub fn in_frame(
        land: &Arc<DatLandSource>,
        store: &Arc<RetailDatStore>,
    ) -> Result<Self, String> {
        Ok(Self {
            backend: Backend::Frame(Box::new(Worker::new(Arc::clone(land), store)?)),
            asked: 0,
            one_step: false,
        })
    }

    /// A planning that plans nothing: a test answers the travel by hand.
    #[cfg(test)]
    pub(crate) fn held() -> Self {
        Self {
            backend: Backend::Held(None),
            asked: 0,
            one_step: false,
        }
    }

    /// The last job a held planning was asked.
    #[cfg(test)]
    pub(crate) fn last_asked(&self) -> Option<&Job> {
        match &self.backend {
            Backend::Held(last) => last.as_ref(),
            _ => None,
        }
    }

    /// The same planning taking one step of its work each frame where it shares the frame's
    /// thread, whatever the clock says: the frames an answer takes are then counted in its work.
    #[cfg(test)]
    pub(crate) fn one_step_a_frame(mut self) -> Self {
        self.one_step = true;
        self
    }

    /// Ask for `job`; its answer comes from a later [`Self::answers`].
    pub fn ask(&mut self, job: Job) {
        let answered = matches!(
            job,
            Job::Route { .. }
                | Job::Journey { .. }
                | Job::Unblock
                | Job::Rooms { .. }
                | Job::DungeonPatrol { .. }
        );
        match &mut self.backend {
            Backend::Thread { jobs, .. } => {
                let _ = jobs.send(job);
            }
            Backend::Frame(w) => w.queue.push_back(job),
            #[cfg(test)]
            Backend::Held(last) => *last = Some(job),
        }
        if answered {
            self.asked += 1;
        }
    }

    /// Whether answers are still to come.
    #[must_use]
    pub const fn waiting(&self) -> bool {
        self.asked > 0
    }

    /// Every answer still to come, waited for: for a client stepped faster than the clock,
    /// whose frames would otherwise outrun their plans.
    pub fn answers_waited(&mut self) -> Vec<Answer> {
        let mut got = Vec::new();
        while got.len() < self.asked {
            match &mut self.backend {
                Backend::Thread { answers, .. } => match answers.recv() {
                    Ok(a) => got.push(a),
                    Err(_) => break,
                },
                Backend::Frame(w) => {
                    let more = w.work(None);
                    if more.is_empty() {
                        break;
                    }
                    got.extend(more);
                }
                #[cfg(test)]
                Backend::Held(_) => break,
            }
        }
        self.asked = self.asked.saturating_sub(got.len());
        got
    }

    /// The answers ready this frame. In the frame's own thread, this is where the frame's slice
    /// of planning is done.
    pub fn answers(&mut self) -> Vec<Answer> {
        let got: Vec<Answer> = match &mut self.backend {
            Backend::Thread { answers, .. } => answers.try_iter().collect(),
            Backend::Frame(w) => {
                let share = if self.one_step {
                    std::time::Duration::ZERO
                } else {
                    std::time::Duration::from_secs_f64(FRAME_SHARE_MS / 1000.0)
                };
                w.work(Some(std::time::Instant::now() + share))
            }
            #[cfg(test)]
            Backend::Held(_) => Vec::new(),
        };
        self.asked = self.asked.saturating_sub(got.len());
        got
    }
}

#[cfg(test)]
mod stand_tests {
    use super::*;
    use pyreal_navigation::{EdgeSource, Leg};
    use pyreal_primitives::{Frame, Quat, Vec3};

    fn at(cell: u32, x: f32, y: f32, z: f32) -> Position {
        Position::new(CellId(cell), Frame::new(Vec3::new(x, y, z), Quat::IDENTITY))
    }

    fn edge(
        name: &str,
        from: Position,
        to: Position,
        levels: (Option<i32>, Option<i32>),
    ) -> PortalEdge {
        PortalEdge {
            source: EdgeSource::Published,
            wcid: None,
            name: name.into(),
            from,
            to: Some(to),
            verified: 0,
            uses: 0,
            failures: 0,
            levels,
            retired: None,
            requires: Vec::new(),
            traits: Vec::new(),
        }
    }

    #[test]
    fn the_spots_round_a_portal_start_on_the_side_the_walk_comes_from() {
        let portal = at(0x977B_002F, 141.5, 148.75, 0.0);
        let spots = stand_spots(&portal, &at(0x977B_000C, 25.8, 148.75, 0.0));
        assert_eq!(spots.len(), 16);
        let first = spots[0].frame.origin;
        assert!((first.x - 135.5).abs() < 0.01 && (first.y - 148.75).abs() < 0.01);
        assert!(spots.iter().all(|p| across(p, &portal) > ON_PORTAL));
        // Across a landblock's edge the spot is in the next one.
        let edge = at(0x977B_0039, 190.0, 10.0, 0.0);
        let over = stand_spots(&edge, &at(0x987B_0001, 60.0, 10.0, 0.0))[0];
        assert_eq!(over.cell.0 >> 16, 0x987B);
        assert!((across(&over, &edge) - 6.0).abs() < 0.01);
    }

    /// Samsur's place on the list is its portal: a route to it ends beside it, out of its touch,
    /// and a plugin's journey ends on it as before. A route is told of a portal that turns the
    /// character away where nothing else leads.
    #[test]
    #[cfg_attr(
        not(feature = "retail-dats"),
        ignore = "reads the retail dats: --features retail-dats"
    )]
    fn a_route_to_a_portal_ends_beside_it_and_one_with_no_way_says_why() {
        let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
        let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
        let land = Arc::new(DatLandSource::new(Arc::clone(&store), &region).expect("the land"));
        let samsur = at(0x977B_002F, 141.5, 148.75, 0.0);
        let hub = at(0x0007_0143, 70.0, -60.0, 0.0);
        let mut planning = Planning::new(&land, &store).expect("a planner");
        let mut ask = |from, to, portals: Vec<PortalEdge>, route: Option<Vec<PortalEdge>>| {
            planning.ask(Job::Journey {
                id: 1,
                from,
                to: Goal::Place(to),
                portals,
                teleports: Vec::new(),
                hand_backs: Vec::new(),
                reach: None,
                highest_drop: 0.0,
                falls: None,
                pk: None,
                copy: 0,
                route,
            });
            planning.answers_waited().pop().expect("an answer")
        };
        let town = at(0x977B_000C, 25.8, 73.9, 0.0);
        let to_hub = edge("Portal to Town Network", samsur, hub, (None, None));
        let ends = |a: &Answer| match a {
            Answer::Journey {
                to: Some(to),
                journey: Some((j, _)),
                ..
            } => {
                assert!(matches!(j.legs.last(), Some(Leg::Walk { to: end }) if end == to));
                across(to, &samsur)
            }
            other => panic!("{other:?}"),
        };
        let off = ends(&ask(town, samsur, vec![to_hub.clone()], Some(Vec::new())));
        assert!((STAND_LEAST..8.0).contains(&off), "{off} m off");
        assert!(ends(&ask(town, samsur, vec![to_hub.clone()], None)) < 1.0);
        // On to the Town Network, the portal has a place to stand.
        match ask(town, hub, vec![to_hub.clone()], Some(Vec::new())) {
            Answer::Journey {
                journey: Some((j, _)),
                stands,
                ..
            } => {
                let i = j.legs.iter().position(|l| matches!(l, Leg::Portal { .. }));
                let stand = stands[i.expect("by the portal")].expect("a place to stand");
                assert!((STAND_LEAST..8.0).contains(&across(&stand, &samsur)));
            }
            other => panic!("{other:?}"),
        }
        let barred = edge("Portal to Town Network", samsur, hub, (Some(130), None));
        let why = |a: Answer| match a {
            Answer::Journey {
                journey: None,
                no_way,
                ..
            } => no_way,
            other => panic!("{other:?}"),
        };
        assert_eq!(
            why(ask(town, hub, Vec::new(), Some(vec![barred.clone()]))),
            Some(NoWay::Refused(Box::new(barred)))
        );
        assert_eq!(
            why(ask(town, hub, Vec::new(), Some(Vec::new()))),
            Some(NoWay::In)
        );
        assert_eq!(
            why(ask(
                hub,
                town,
                vec![edge("Out", samsur, town, (None, None))],
                Some(Vec::new())
            )),
            Some(NoWay::Out)
        );
        assert_eq!(why(ask(town, hub, Vec::new(), None)), None);
    }

    /// The portal by Bandit Castle has walls beside it, in a landblock at neither end of the
    /// journey: where to stand is looked for with them there, so a walk leads on from it.
    #[test]
    #[cfg_attr(
        not(feature = "retail-dats"),
        ignore = "reads the retail dats: --features retail-dats"
    )]
    fn the_place_to_stand_at_a_portal_on_the_way_is_on_its_side_of_the_walls() {
        let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
        let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
        let land = || Arc::new(DatLandSource::new(Arc::clone(&store), &region).expect("the land"));
        let hub = at(0x0007_0145, 70.0, -80.0, 0.0);
        let portal = at(0xBDD2_0033, 164.76, 58.76, 186.2);
        let mut planning = Planning::new(&land(), &store).expect("a planner");
        planning.ask(Job::Journey {
            id: 1,
            from: at(0xBDD0_0006, 16.9, 120.5, 115.1),
            to: Goal::Place(hub),
            portals: vec![edge("Portal to Town Network", portal, hub, (None, None))],
            teleports: Vec::new(),
            hand_backs: Vec::new(),
            reach: None,
            highest_drop: 0.0,
            falls: None,
            pk: None,
            copy: 0,
            route: Some(Vec::new()),
        });
        let stand = match planning.answers_waited().as_slice() {
            [Answer::Journey { stands, .. }] => stands.iter().flatten().next().copied(),
            other => panic!("{other:?}"),
        }
        .expect("a place to stand");
        // Asked of a planner of its own, which has the walls whatever the first did.
        let mut fresh = Planning::new(&land(), &store).expect("a planner");
        fresh.ask(Job::Route {
            id: 2,
            from: stand,
            to: Goal::Place(portal),
            reach: None,
            snap: Some(ON_PORTAL),
            from_snap: None,
            floor: false,
        });
        match fresh.answers_waited().as_slice() {
            [Answer::Route {
                route: Ok((path, true)),
                ..
            }] => assert!(path.length() < 8.0, "{} m", path.length()),
            other => panic!("{other:?}"),
        }
    }

    /// A place with no height of its own is asked for on the land, and one given in a room upstairs
    /// is that room: Rithwic's cellar lies under its place.
    #[test]
    #[cfg_attr(
        not(feature = "retail-dats"),
        ignore = "reads the retail dats: --features retail-dats"
    )]
    fn a_route_to_a_place_given_no_height_ends_on_the_land_and_not_in_a_cellar() {
        let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
        let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
        let land = Arc::new(DatLandSource::new(Arc::clone(&store), &region).expect("the land"));
        let place = at(0xC88C_0016, 52.75, 120.0, 0.0);
        let mut planning = Planning::new(&land, &store).expect("a planner");
        planning.ask(Job::Journey {
            id: 1,
            from: at(0xC88C_0016, 60.0, 140.0, 22.0),
            to: Goal::Place(place),
            portals: Vec::new(),
            teleports: Vec::new(),
            hand_backs: Vec::new(),
            reach: None,
            highest_drop: 0.0,
            falls: None,
            pk: None,
            copy: 0,
            route: Some(Vec::new()),
        });
        match planning.answers_waited().as_slice() {
            [Answer::Journey { to: Some(to), .. }] => {
                assert!(to.frame.origin.z > 20.0, "{to:?} is the cellar");
            }
            other => panic!("{other:?}"),
        }
    }
}

#[cfg(test)]
mod drop_tests {
    use super::*;
    use pyreal_primitives::{Frame, Quat, Vec3};

    fn at(cell: u32, x: f32, y: f32, z: f32) -> Position {
        Position::new(CellId(cell), Frame::new(Vec3::new(x, y, z), Quat::IDENTITY))
    }

    /// From Colier Mine's entrance to its floor at -12 m, only a 12-metre drop down a hole leads,
    /// which costs a character jumping at 10 metres a second a point: the planning takes it with
    /// points to spend, and not with none, however high a drop it was told it may take.
    #[test]
    #[cfg_attr(
        not(feature = "retail-dats"),
        ignore = "reads the retail dats: --features retail-dats"
    )]
    fn a_journey_down_a_hole_that_hurts_is_planned_only_with_health_to_spend_on_it() {
        let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
        let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
        let land = Arc::new(DatLandSource::new(Arc::clone(&store), &region).expect("the land"));
        let entrance = at(0x01AE_032C, 76.59, -97.36, 0.0);
        let below = at(0x01AE_01FE, 97.99, -28.29, -11.99);
        let ask = |budget: f32| {
            let mut planning = Planning::in_frame(&land, &store).expect("a planner");
            planning.ask(Job::Journey {
                id: 1,
                from: entrance,
                to: Goal::Place(below),
                portals: Vec::new(),
                teleports: Vec::new(),
                hand_backs: Vec::new(),
                reach: None,
                highest_drop: 20.0,
                falls: Some(FallCost {
                    jump_speed: 10.0,
                    budget,
                    point_seconds: pyreal_navigation::FALL_POINT_SECONDS,
                }),
                pk: None,
                copy: 0,
                route: None,
            });
            match planning.answers_waited().as_slice() {
                [Answer::Journey { journey, .. }] => journey.as_ref().map(|(j, _)| j.clone()),
                other => panic!("{other:?}"),
            }
        };
        let j = ask(10.0).expect("down the hole, with points to spend");
        assert!(
            j.legs
                .iter()
                .any(|l| matches!(l, pyreal_navigation::Leg::Drop { .. })),
            "{j:?}"
        );
        assert!(ask(0.0).is_none(), "no point to spend on the fall");
    }

    /// A pit in dungeon 5B48 that only a six-metre drop leads into, with no way back up on foot:
    /// a journey that takes no drops does not go in. It still walks between floors by their ramps.
    #[test]
    #[cfg_attr(
        not(feature = "retail-dats"),
        ignore = "reads the retail dats: --features retail-dats"
    )]
    fn a_journey_that_takes_no_drops_stays_out_of_a_pit_and_still_walks_between_floors() {
        let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
        let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
        let land = Arc::new(DatLandSource::new(Arc::clone(&store), &region).expect("the land"));
        let above = at(0x5B48_0112, 130.25, -66.33, -11.995);
        let pit = at(0x5B48_011B, 125.75, -84.0, -17.995);
        // The Facility Hub: where its recall lands, and its lowest floor, 18 metres down by ramps.
        let hub = at(0x8A02_0212, 58.64, -89.92, 6.005);
        let lowest = at(0x8A02_0114, 60.6, -12.0, -11.995);
        let ask = |from: Position, to: Position, highest_drop: f32| {
            let mut planning = Planning::in_frame(&land, &store).expect("a planner");
            planning.ask(Job::Journey {
                id: 1,
                from,
                to: Goal::Place(to),
                portals: Vec::new(),
                teleports: Vec::new(),
                hand_backs: Vec::new(),
                reach: None,
                highest_drop,
                falls: Some(FallCost {
                    jump_speed: 15.0,
                    budget: 0.0,
                    point_seconds: pyreal_navigation::FALL_POINT_SECONDS,
                }),
                pk: None,
                copy: 0,
                route: None,
            });
            match planning.answers_waited().as_slice() {
                [Answer::Journey { journey, .. }] => journey.as_ref().map(|(j, _)| j.clone()),
                other => panic!("{other:?}"),
            }
        };
        let drops = |j: &Journey| {
            j.legs
                .iter()
                .any(|l| matches!(l, pyreal_navigation::Leg::Drop { .. }))
        };
        let down = ask(above, pit, 10.0).expect("into the pit, by the drop");
        assert!(drops(&down), "{down:?}");
        let none = ask(above, pit, 0.0);
        assert!(none.is_none(), "without a drop: {none:?}");
        let out = ask(pit, above, 10.0);
        assert!(out.is_none(), "and no way out: {out:?}");
        for (from, to) in [(hub, lowest), (lowest, hub)] {
            let floors = ask(from, to, 0.0).expect("between floors, on foot");
            assert!(!drops(&floors), "{floors:?}");
        }
    }

    /// Behaviour: plugins.nav.a-journey-never-walks-up-cliffs-onto-closed-land
    /// From the Crystalline Crag's foot to the Crystalline Portal on its top, closed by cliffs: the
    /// planning on its own thread, with the land's areas worked out beside it, finds no walk up,
    /// and takes a portal up where it knows one.
    #[test]
    #[cfg_attr(
        not(feature = "retail-dats"),
        ignore = "reads the retail dats: --features retail-dats"
    )]
    fn a_journey_onto_the_crystalline_crag_is_never_a_walk_up_its_cliffs() {
        let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
        let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
        let land = Arc::new(DatLandSource::new(Arc::clone(&store), &region).expect("the land"));
        // 14.6S 62.2W, where the Resonant Portal stands, and the Crystalline Portal.
        let foot = at(0x316D_002A, 132.0, 36.0, 258.0);
        let top = at(0x326A_0032, 164.486, 35.906, 299.937);
        let mut planning = Planning::new(&land, &store).expect("a planner");
        let mut ask = |portals: Vec<PortalEdge>| {
            planning.ask(Job::Journey {
                id: 1,
                from: foot,
                to: Goal::Place(top),
                portals,
                teleports: Vec::new(),
                hand_backs: Vec::new(),
                reach: None,
                highest_drop: 0.0,
                falls: None,
                pk: None,
                copy: 0,
                route: None,
            });
            match planning.answers_waited().as_slice() {
                [Answer::Journey { journey, .. }] => journey.as_ref().map(|(j, _)| j.clone()),
                other => panic!("{other:?}"),
            }
        };
        assert_eq!(ask(Vec::new()), None, "no walk up the cliffs");
        let up = PortalEdge {
            source: pyreal_navigation::EdgeSource::Published,
            wcid: None,
            name: String::from("Resonant Portal"),
            from: foot,
            to: Some(at(0x326A_0032, 150.0, 30.0, 300.0)),
            verified: 0,
            uses: 0,
            failures: 0,
            levels: (Some(50), None),
            retired: None,
            requires: Vec::new(),
            traits: Vec::new(),
        };
        let j = ask(vec![up]).expect("up by the portal");
        assert!(
            j.legs
                .iter()
                .any(|l| matches!(l, pyreal_navigation::Leg::Portal { .. })),
            "{j:?}"
        );
    }

    /// Behaviour: plugins.nav.rooms-of-a-dungeon-walked-into-are-on-the-land-its-way-in-opens-onto
    /// The dungeon in 0x2E6C goes on from a building's stairs under land in several areas no walk
    /// joins. A journey between two of its rooms is a walk, whichever areas lie over them.
    #[test]
    #[cfg_attr(
        not(feature = "retail-dats"),
        ignore = "reads the retail dats: --features retail-dats"
    )]
    fn a_journey_inside_a_dungeon_walked_into_is_a_walk_whatever_land_lies_over_it() {
        let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
        let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
        let land = Arc::new(DatLandSource::new(Arc::clone(&store), &region).expect("the land"));
        land.load_block_cells(pyreal_primitives::LandblockId(0x2E6C));
        let to = at(0x2E6C_02F1, -208.0, 136.0, -17.6);
        for from in [
            at(0x2E6C_016F, -205.6, 98.5, -35.6),
            at(0x2E6C_02EF, -207.5, 151.9, -17.6),
            at(0x2E6C_02EE, -208.5, 154.4, -18.9),
        ] {
            let mut planning = Planning::new(&land, &store).expect("a planner");
            planning.ask(Job::Journey {
                id: 1,
                from,
                to: Goal::Place(to),
                portals: Vec::new(),
                teleports: Vec::new(),
                hand_backs: Vec::new(),
                reach: None,
                highest_drop: 0.0,
                falls: None,
                pk: None,
                copy: 0,
                route: None,
            });
            match planning.answers_waited().as_slice() {
                [Answer::Journey {
                    journey: Some((j, _)),
                    ..
                }] => assert!(
                    matches!(j.legs.as_slice(), [pyreal_navigation::Leg::Walk { .. }]),
                    "{from:?}: {j:?}"
                ),
                other => panic!("{from:?}: {other:?}"),
            }
        }
    }

    /// Behaviour: plugins.nav.a-journey-never-walks-up-cliffs-onto-closed-land
    /// From the Base of the Timaru Plateau Portal's exit to Aun Mareura the Collector on the small
    /// plateau, closed by cliffs: Aun Firanauri the Gate Keeper sends the character up, and
    /// without them there is no way. Off the plateau with no portal the way is down its side.
    #[test]
    #[cfg_attr(
        not(feature = "retail-dats"),
        ignore = "reads the retail dats: --features retail-dats"
    )]
    fn a_journey_to_the_collector_of_timaru_goes_by_the_gate_keeper() {
        let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
        let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
        let land = Arc::new(DatLandSource::new(Arc::clone(&store), &region).expect("the land"));
        let foot = at(0x1DB6_0016, 71.387, 134.291, 90.005);
        let collector = at(0x1DB6_0033, 154.257, 66.701, 120.005);
        let mut planning = Planning::new(&land, &store).expect("a planner");
        let mut ask = |from: Position, to: Position, portals: Vec<PortalEdge>| {
            planning.ask(Job::Journey {
                id: 1,
                from,
                to: Goal::Place(to),
                portals,
                teleports: Vec::new(),
                hand_backs: Vec::new(),
                reach: None,
                highest_drop: 0.0,
                falls: None,
                pk: None,
                copy: 0,
                route: None,
            });
            match planning.answers_waited().as_slice() {
                [Answer::Journey { journey, .. }] => journey.as_ref().map(|(j, _)| j.clone()),
                other => panic!("{other:?}"),
            }
        };
        let senders = pyreal_navigation::sender_list(pyreal_navigation::PortalWorld::Eor);
        let j = ask(foot, collector, senders.to_vec()).expect("by the Gate Keeper");
        let by: Vec<&str> = j
            .legs
            .iter()
            .filter_map(|l| match l {
                pyreal_navigation::Leg::Portal { edge } => Some(edge.name.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(by, ["Aun Firanauri the Gate Keeper"], "{j:?}");
        assert_eq!(ask(foot, collector, Vec::new()), None, "no walk up");
        assert!(ask(collector, foot, Vec::new()).is_some(), "down its side");
    }
}
