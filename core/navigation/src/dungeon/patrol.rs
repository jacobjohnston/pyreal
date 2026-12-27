//! RynthAi's dungeon patrol laid from where the character stands (`TryBuildDunPatrol` with
//! `TryGetDunWorld`, in `RynthAiCommands`). The live game RynthAi reads there comes in a
//! [`PatrolAsk`]: the character's cell and place, the hazard cells known, the portals in sight and
//! where it got stuck. The dungeon's map and its lava and acid floor cells come from the caller,
//! who builds them once per landblock. The build keeps out of hazards and portals, walks out of a
//! hazard or a portal's circle first, starts at the first point in sight, and writes RynthAi's
//! log lines without its `[RynthAi]` prefix. Places are metres in the landblock's own space.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
// ORDER-OK: lookup only, the closed openings are asked, never walked.
use std::collections::HashSet;

use pyreal_primitives::Vec3;

use super::explore::{build_explore_route, door_openings, ExplorePlan};
use super::explore_run::ExploreDoor;
use super::explore_travel::{explore_outcome, BlockerCandidate, DoorCandidate, ExploreAnswer};
use super::geometry::{inside_polygon_2d, DungeonGeometry, PlacedClass};
use super::graph::{nearest_cell, Graph};
use super::hazards::{hazard_floors_shut_in, nearest_safe_cell, patrol_hazards};
use super::map::DungeonMap;
use super::options::DungeonPatrolOptions;
use super::order::{fixed, net_cmp, net_sort_by};
use super::pathfinder::{
    build_patrol_route, cell_at, find_path, single, straight_walk_clear, Hazards, LaidRoute,
    PatrolLog, PatrolPoint,
};
use super::portals::{
    inside_portal, keep_out_of_portals, nearest_approach, portal_lead_in, portal_leg_clear,
    portal_walk_out, without_openings, PatrolPortal, PortalAvoidance,
};
use super::rooms::{build_path_points, describe_patrol};
use super::stuck::{try_find_stuck_opening, DoorwayThing, StuckOpening};

/// What a server's owners asked for in a Thread on DreamWeave (`ServerPolicy.PatrolOffMessage`).
pub const PATROL_OFF_MESSAGE: &str =
    "The dungeon patrol is turned off in Threads on DreamWeave (its owners asked for that).";

/// The explore starts at the first of this many points in sight, where the patrol looks along
/// its whole lap (`ExploreSightLookahead`).
pub const EXPLORE_SIGHT_LOOKAHEAD: usize = 4;

/// The waypoints the start on foot compares by the walk there, the nearest by distance
/// (`PatrolStartWalkCandidates`).
pub const PATROL_START_WALK_CANDIDATES: usize = 6;

/// The sight lines either side of the middle one, this far out (`RayLateralOffset`).
const RAY_LATERAL_OFFSET: f64 = 0.35;

/// A waypoint farther than this from the middle of the cell it is placed in is in no room of the
/// dungeon (`DungeonCellReachYd`).
const DUNGEON_CELL_REACH: f64 = 30.0;

/// A waypoint inside something placed is moved out to this much room, at most this far
/// (`InRoomTargetClearance`, `InRoomTargetPushMax`).
const IN_ROOM_TARGET_CLEARANCE: f64 = 1.0;
const IN_ROOM_TARGET_PUSH_MAX: f64 = 8.0;

/// Why a walk in one room gets no plan when nothing placed is in the way
/// (`StraightWalkClearWhy`).
const STRAIGHT_WALK_CLEAR_WHY: &str =
    "the straight walk is clear on the map (the snag isn't on it)";

/// An empty graph, for a landblock with no map.
static NO_GRAPH: Graph = Graph::new();

/// What an explore adds to the ask (`DunExploreRun`). The openings it got stuck in and the spots
/// it walks round are the ask's own.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ExploreAsk {
    /// The cells the character has stood in on this explore, left out of a walk laid again.
    pub visited_cells: BTreeSet<u32>,
    /// The cells behind a door that just opened, walked first.
    pub prefer_cells: BTreeSet<u32>,
    /// The openings something the map lacks stands in, a spider web, closed for the walk.
    pub blocked_edges: BTreeSet<u64>,
    /// The openings of the shut doors a lever opens, closed for the walk.
    pub door_edges: BTreeSet<u64>,
    /// The shut doors known, for the rooms behind each (`Doors`).
    pub doors: Vec<ExploreDoor>,
    /// Doors seen shut since, to be placed in their openings (`ScanShutDoorsInto`).
    pub door_candidates: Vec<DoorCandidate>,
    /// Things seen that may stand in a doorway (`ScanBlockersInto`).
    pub blocker_candidates: Vec<BlockerCandidate>,
    /// A walk to this spot instead of the explore's walk: to a lever, or to a monster left.
    pub target: Option<(f64, f64, f64)>,
}

/// What the build reads from the live game (`TryGetDunWorld`'s reads, and the plugin's state the
/// build takes).
#[derive(Debug, Clone, PartialEq)]
pub struct PatrolAsk {
    /// The cell the client puts the character in.
    pub player_cell: u32,
    /// The character, metres in the landblock's space.
    pub x: f64,
    pub y: f64,
    pub z: f64,
    /// The Dungeon Patrol settings (`PatrolOptionsFrom`).
    pub options: DungeonPatrolOptions,
    /// The hazard cells known now, every landblock's (`GetHazardCells`).
    pub live_hazards: BTreeSet<u32>,
    /// The cells kept for this landblock from earlier visits (`DungeonHazardStore.Load`).
    pub stored_hazards: BTreeSet<u32>,
    /// The floor pictures that mark lava and acid (`HazardTextures`), which the caller turns into
    /// the landblock's floor hazard cells.
    pub hazard_textures: Vec<u32>,
    /// The cells a lava or acid sheet was sighted in or the server's list puts one in
    /// ([`super::known_hazards`]), every landblock's, walked as the floor hazard cells are.
    /// Pyreal's own.
    pub sheet_cells: BTreeSet<u32>,
    /// The server's smaller harmful spots and spell traps here, walked round like a portal's
    /// circle ([`super::known_hazards::spots`]). Pyreal's own.
    pub hazard_spots: Vec<PatrolPortal>,
    /// Every portal the client knows in this dungeon, by id, each with its keep-out radius
    /// (`PatrolPortalsIn`).
    pub portals: Vec<PatrolPortal>,
    /// The openings the walk got stuck in for good in this landblock, closed for it. The caller
    /// forgets them in another landblock.
    pub stuck_edges: BTreeSet<u64>,
    /// The spots in a room the walk got stuck at for good, walked round like a portal's circle.
    pub stuck_spots: Vec<PatrolPortal>,
    /// The shut doors the lap keeps out of (RynthAi's `_dunPatrolShutDoors`, 2026-12-15): one the
    /// door opener gave up on (locked, no key) or one only a lever opens. Their openings are found
    /// on the map and closed, as [`Self::stuck_edges`] are.
    pub shut_doors: Vec<super::explore_run::DoorSighting>,
    /// An explore instead of the patrol.
    pub explore: Option<ExploreAsk>,
    /// The server's owners asked for no dungeon patrol here (`ServerPolicy.PatrolOff`).
    pub patrol_off: bool,
    /// The walk got stuck for good: the opening or spot it was stuck at is found on the map and
    /// closed before the patrol is laid (`TryFindStuckOpening` in `TickDunPatrolHazardReroute`).
    pub stuck: Option<StuckAsk>,
    /// The patrol follows the character into another landblock, which must be a dungeon's and no
    /// building's on the landscape (`IsDungeonLandblock`). The caller that reads the cells says.
    pub follow: bool,
    /// One of the route maker's requests instead of the patrol ([`super::route_maker`]).
    pub route: Option<super::route_maker::RouteAsk>,
}

/// Where and how the walk got stuck for good, for [`try_find_stuck_opening`].
#[derive(Debug, Clone, PartialEq)]
pub struct StuckAsk {
    /// The patrol's route as it was laid.
    pub route: LaidRoute,
    /// The point of the route the walk was heading to (`ActiveNavIndex`).
    pub active_idx: usize,
    /// The character's cell and place, metres in the landblock's space.
    pub cell: u32,
    pub at: (f64, f64, f64),
    /// The openings and spots closed before in this landblock.
    pub count: usize,
    /// What the client knows of the things that could stand in a doorway.
    pub things: Vec<DoorwayThing>,
    /// What the walk said of the stuck (`LastStuckNote`).
    pub note: String,
}

impl PatrolAsk {
    /// An ask of the patrol at `(x, y, z)` in `player_cell` with nothing else known.
    #[must_use]
    pub fn new(player_cell: u32, x: f64, y: f64, z: f64) -> Self {
        Self {
            player_cell,
            x,
            y,
            z,
            options: DungeonPatrolOptions::DEFAULT,
            live_hazards: BTreeSet::new(),
            stored_hazards: BTreeSet::new(),
            hazard_textures: Vec::new(),
            sheet_cells: BTreeSet::new(),
            hazard_spots: Vec::new(),
            portals: Vec::new(),
            stuck_edges: BTreeSet::new(),
            stuck_spots: Vec::new(),
            shut_doors: Vec::new(),
            explore: None,
            patrol_off: false,
            stuck: None,
            follow: false,
            route: None,
        }
    }

    /// The landblock of the character's cell.
    #[must_use]
    pub fn landblock(&self) -> u16 {
        u16::try_from(self.player_cell >> 16).unwrap_or(0)
    }
}

/// Why nothing was built (`DunBuildRefusal`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DunBuildRefusal {
    /// An empty graph, no start cell.
    Other,
    /// A server's owners asked for the patrol to be off here.
    Policy,
    /// The client isn't ready: no world to read the dungeon from.
    NotReady,
    /// Not in a dungeon, so a running patrol stands down.
    NotInDungeon,
    /// No walkable patrol from here, so a running patrol stands down.
    EmptyRoute,
    /// A follow into a building's cells on the landscape, no dungeon (`IsDungeonLandblock`), so
    /// the patrol does nothing there.
    Building,
}

/// Where the character is, for the patrol (`DunRouteWorld`, the part the patrol reads).
#[derive(Debug)]
pub struct DunRouteWorld<'a> {
    pub landblock: u16,
    /// The client's cell for the character.
    pub player_cell: u32,
    /// The character's cell when the map has it, else the nearest.
    pub start_cell: u32,
    /// The character, metres in the landblock's space.
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub graph: &'a Graph,
    pub geo: Option<&'a DungeonGeometry>,
    /// The hazard cells the patrol keeps out of.
    pub hazards: Option<BTreeSet<u32>>,
    /// Every hazard cell known, with the kept ones and the floor ones seeded in
    /// (`GetHazardCells` after `SeedHazardsFromStore` and `SeedSurfaceHazards`).
    pub all_hazards: BTreeSet<u32>,
    pub portals: Vec<PatrolPortal>,
    pub wall: f64,
    /// A trap with no way round is walked over ([`DungeonPatrolOptions::traverse_traps`]).
    pub traverse_traps: bool,
}

/// A patrol laid from where the character stands (`DunPatrolBuild`). The route is walked from
/// `start_idx` with its lead-in points, and `lap` is the lap alone from the waypoint the patrol
/// starts at, without the walk out of a hazard or a portal's reach.
#[derive(Debug, Clone, PartialEq)]
pub struct DunPatrolBuild {
    pub landblock: u16,
    pub player_cell: u32,
    pub start_cell: u32,
    /// The settings it was laid with, in range.
    pub options: DungeonPatrolOptions,
    pub route: LaidRoute,
    /// The lap (`Loop`).
    pub lap: Vec<PatrolPoint>,
    pub start_idx: usize,
    /// It started on a hazard and walks out of it first.
    pub evacuated: bool,
    /// The spot it walks to out of a portal's circle first.
    pub walk_out: Option<PatrolPoint>,
    /// What was done about each portal and stuck spot.
    pub portal_report: Option<Vec<PortalAvoidance>>,
    /// The portals it was laid round, its stuck spots left out (`World.Portals`).
    pub portals: Vec<PatrolPortal>,
    /// The hazard cells it keeps out of (`World.Hazards`).
    pub hazards: Option<BTreeSet<u32>>,
    /// The lava and acid floor cells, for the caller's hazard set (`SeedSurfaceHazards`).
    pub surface_hazards: BTreeSet<u32>,
    /// How many cells the dungeon's graph has.
    pub cells: usize,
    /// Whether the dungeon map's geometry was there.
    pub mapped: bool,
    /// The explore's plan of rooms, with an explore (`Plan`).
    pub plan: Option<ExplorePlan>,
    /// The openings of [`PatrolAsk::shut_doors`] found on the map and closed for it, for the
    /// ways back on the floor map (RynthAi's `PatrolShutOpenings`).
    pub shut_openings: BTreeSet<u64>,
}

/// A build and the lines it writes to the log, each starting with `DunNav-Patrol` or
/// `DunNav-Explore` as RynthAi's do.
#[derive(Debug, Clone, PartialEq)]
pub struct PatrolOutcome {
    /// The patrol, or why there is none and the line to show.
    pub result: Result<DunPatrolBuild, (DunBuildRefusal, String)>,
    pub log: Vec<String>,
    /// The cell each point of the built route stands in, in the route's order, so the walk to it
    /// is planned in the right cell (`CellAt`).
    pub cells: Vec<u32>,
    /// What was closed for a walk stuck for good. `None` with a stuck ask means nothing was found
    /// to close, and then nothing was built either.
    pub stuck: Option<StuckOpening>,
    /// What an explore's ask asked of the map besides the walk.
    pub explore: Option<ExploreAnswer>,
    /// The route maker's answer to a route ask, `None` when its world could not be read (then
    /// `result` says why).
    pub route: Option<Box<super::route_maker::RouteAnswer>>,
}

impl PatrolOutcome {
    /// No patrol, for `why`, with `line` to show and nothing logged.
    #[must_use]
    pub fn refused(why: DunBuildRefusal, line: &str) -> Self {
        Self {
            result: Err((why, line.to_owned())),
            log: Vec::new(),
            cells: Vec::new(),
            stuck: None,
            explore: None,
            route: None,
        }
    }
}

// ── The world ───────────────────────────────────────────────────────────────────────────────

/// Where the character is, for the patrol (`TryGetDunWorld`). `map` is the dungeon's map and
/// `surface_hazards` its lava and acid floor cells (`ComputeHazardCells`), `None` where the floor
/// pictures can't be read. `who` names the command in the line for a character outdoors and
/// `label` starts the others. Notes go in `log`.
///
/// # Errors
/// Why there is no world, and the line to show.
pub fn try_get_dun_world<'a>(
    ask: &PatrolAsk,
    map: Option<&'a DungeonMap>,
    surface_hazards: Option<&BTreeSet<u32>>,
    who: &str,
    label: &str,
    log: &mut Vec<String>,
) -> Result<DunRouteWorld<'a>, (DunBuildRefusal, String)> {
    let options = ask.options.clamped();
    let player_cell = ask.player_cell;
    let landblock = ask.landblock();
    if player_cell & 0xFFFF < 0x0100 {
        return Err((
            DunBuildRefusal::NotInDungeon,
            format!("{who} requires you to be inside a dungeon (cell >= 0x0100)."),
        ));
    }
    let graph = map.map_or(&NO_GRAPH, |m| &m.graph);
    if graph.is_empty() {
        return Err((
            DunBuildRefusal::Other,
            format!("{label}: dungeon graph is empty."),
        ));
    }
    // The client's own cell before the nearest one: a character hugging a wall corner is nearer
    // a cell origin across the wall.
    let start_cell = if graph.contains_key(&player_cell) {
        player_cell
    } else {
        match nearest_cell(graph, ask.x, ask.y, Some(single(ask.z))) {
            Some(c) if c != 0 => c,
            _ => {
                return Err((
                    DunBuildRefusal::Other,
                    format!("{label}: cannot find starting cell."),
                ));
            }
        }
    };

    // The cells kept from earlier visits and the floor cells go in with the live ones, so the
    // patrol keeps out of them from its first point.
    let mut all = ask.live_hazards.clone();
    all.extend(ask.stored_hazards.iter().copied());
    if let Some(s) = surface_hazards {
        all.extend(s.iter().copied().filter(|&c| c != 0));
    }
    let stored = &ask.stored_hazards;
    // With the floors walked by the settings, the cells sighted or marked by hand are still kept
    // out of.
    let mut hazards = patrol_hazards(
        Some(&all),
        surface_hazards,
        (!options.avoid_hazard_floors).then_some(stored),
        Some(&options),
    );
    // The floors are walked this time where keeping out of them shuts the patrol in.
    if options.avoid_hazard_floors {
        if let Some(surface) = surface_hazards {
            let (shut, reachable, joined) =
                hazard_floors_shut_in(graph, start_cell, hazards.as_ref(), Some(surface));
            if shut {
                let mut walked = options;
                walked.avoid_hazard_floors = false;
                hazards = patrol_hazards(Some(&all), Some(surface), Some(stored), Some(&walked));
                let why = if surface.contains(&start_cell) {
                    "can't start (it stands on one)".to_owned()
                } else {
                    format!("leaves {reachable} of {joined} cells reachable")
                };
                log.push(format!(
                    "{label}: dungeon {landblock:04X}: keeping out of its {} lava/acid floor cell(s) {why}: walked this time (pools sighted or marked by hand still avoided).",
                    surface.len()
                ));
            }
        }
    }

    if let Some(m) = map {
        if let Some(note) = &m.ledge_note {
            log.push(format!("{label}: dungeon {landblock:04X}: {note}"));
        }
        if let Some(note) = &m.blocked_note {
            log.push(format!("{label}: dungeon {landblock:04X}: {note}"));
        }
    }

    Ok(DunRouteWorld {
        landblock,
        player_cell,
        start_cell,
        x: ask.x,
        y: ask.y,
        z: ask.z,
        graph,
        geo: map.map(|m| &m.geometry),
        hazards,
        all_hazards: all,
        portals: ask.portals.clone(),
        wall: options.wall_clearance,
        traverse_traps: options.traverse_traps,
    })
}

// ── The build ───────────────────────────────────────────────────────────────────────────────

/// The patrol laid from where the character stands, or the explore's walk with an explore in the
/// ask (`TryBuildDunPatrol`). Kept out of the hazards and the portals, out of a hazard or a
/// portal's circle first, started at the first point in sight and led round any portal on the
/// way to it. An empty explore walk is answered, where an empty patrol is refused. With a stuck
/// ask, the opening or spot the walk got stuck at is closed first, and nothing is built when
/// there is none to close. Each point of the route is given the cell it stands in.
///
/// A patrol going round the sheets and spots of [`PatrolAsk::sheet_cells`] and
/// [`PatrolAsk::hazard_spots`] that keeps under three quarters of the points it has without them
/// is laid again round the sheets alone, then round neither, and the log says so. A spot in a
/// narrow passage leaves no way past it, and walking over it beats patrolling two rooms. With
/// [`DungeonPatrolOptions::traverse_traps`] off neither is ever walked over, and a patrol they
/// cut short stays short.
#[must_use]
pub fn try_build_dun_patrol(
    ask: &PatrolAsk,
    map: Option<&DungeonMap>,
    surface_hazards: Option<&BTreeSet<u32>>,
) -> PatrolOutcome {
    let block = u32::from(ask.landblock());
    let sheets = ask.sheet_cells.iter().any(|&c| c >> 16 == block);
    let spots = !ask.hazard_spots.is_empty();
    if ask.route.is_some() || ask.explore.is_some() || !(sheets || spots) {
        return build_dun_patrol_once(ask, map, surface_hazards);
    }
    let full = build_dun_patrol_once(ask, map, surface_hazards);
    if !ask.options.traverse_traps {
        return full;
    }
    let mut bare = ask.clone();
    bare.sheet_cells.clear();
    bare.hazard_spots.clear();
    let base = build_dun_patrol_once(&bare, map, surface_hazards);
    let points = |o: &PatrolOutcome| o.result.as_ref().map_or(0, |b| b.route.points.len());
    let enough = |o: &PatrolOutcome| points(o) * 4 >= points(&base) * 3;
    if enough(&full) {
        return full;
    }
    let mut chosen = None;
    if spots && sheets {
        let mut floors = ask.clone();
        floors.hazard_spots.clear();
        let f = build_dun_patrol_once(&floors, map, surface_hazards);
        if enough(&f) {
            chosen = Some((f, "its harmful spots"));
        }
    }
    let (mut out, what) = chosen.unwrap_or((base, "its harmful spots and sheets"));
    out.log.push(format!(
        "DunNav-Patrol: dungeon {block:04X}: going round {what} leaves {} of {} points: walked over them this time.",
        points(&full),
        points(&out)
    ));
    out
}

/// One build of [`try_build_dun_patrol`], with what the ask holds.
fn build_dun_patrol_once(
    ask: &PatrolAsk,
    map: Option<&DungeonMap>,
    surface_hazards: Option<&BTreeSet<u32>>,
) -> PatrolOutcome {
    // The sheets sighted in this landblock join its floor hazard cells.
    let block = u32::from(ask.landblock());
    let mut sheets = ask
        .sheet_cells
        .iter()
        .filter(|&&c| c >> 16 == block)
        .peekable();
    let merged: Option<BTreeSet<u32>> = sheets.peek().is_some().then(|| {
        surface_hazards
            .into_iter()
            .flatten()
            .chain(sheets)
            .copied()
            .collect()
    });
    let surface_hazards = merged.as_ref().or(surface_hazards);
    if let Some(route) = &ask.route {
        return super::route_maker::route_outcome(ask, route, map, surface_hazards);
    }
    if ask.explore.is_some() {
        return explore_outcome(ask, map, surface_hazards);
    }
    let mut log = Vec::new();
    let mut stuck = None;
    let mut closed;
    let ask = match &ask.stuck {
        None => ask,
        Some(s) => {
            let found = try_find_stuck_opening(
                &s.route,
                map,
                &ask.stuck_edges,
                s.count,
                s.active_idx,
                s.cell,
                s.at,
                "DunNav-Patrol",
                &s.things,
                &s.note,
                &mut log,
            );
            let Some(found) = found else {
                return PatrolOutcome {
                    result: Err((DunBuildRefusal::Other, String::new())),
                    log,
                    cells: Vec::new(),
                    stuck: None,
                    explore: None,
                    route: None,
                };
            };
            closed = ask.clone();
            closed.stuck = None;
            match &found.spot {
                Some(spot) => closed.stuck_spots.push(spot.clone()),
                None => closed.stuck_edges.extend(found.keys.iter().copied()),
            }
            stuck = Some(found);
            &closed
        }
    };
    let result = build_dun_patrol(ask, map, surface_hazards, &mut log);
    let cells = route_cells(&result, map);
    PatrolOutcome {
        result,
        log,
        cells,
        stuck,
        explore: None,
        route: None,
    }
}

/// The cell each point of a built route stands in (`CellAt`).
pub(super) fn route_cells(
    result: &Result<DunPatrolBuild, (DunBuildRefusal, String)>,
    map: Option<&DungeonMap>,
) -> Vec<u32> {
    match (result, map) {
        (Ok(b), Some(m)) => b
            .route
            .points
            .iter()
            .map(|p| cell_at(&m.graph, Some(&m.geometry), p))
            .collect(),
        _ => Vec::new(),
    }
}

/// The graph with `edges` closed, the start keeping its way out (`WithoutOpenings`).
fn closed<'a>(graph: Cow<'a, Graph>, edges: &BTreeSet<u64>, start: u32) -> Cow<'a, Graph> {
    if edges.is_empty() {
        return graph;
    }
    // ORDER-OK: lookup only.
    let set: HashSet<u64> = edges.iter().copied().collect();
    let g = without_openings(&graph, &set, start).into_owned();
    Cow::Owned(g)
}

#[allow(clippy::too_many_lines)]
pub(super) fn build_dun_patrol(
    ask: &PatrolAsk,
    map: Option<&DungeonMap>,
    surface_hazards: Option<&BTreeSet<u32>>,
    log: &mut Vec<String>,
) -> Result<DunPatrolBuild, (DunBuildRefusal, String)> {
    // Where a server's owners asked for it to be off nothing is built.
    if ask.patrol_off {
        return Err((DunBuildRefusal::Policy, PATROL_OFF_MESSAGE.to_owned()));
    }
    let explore = ask.explore.as_ref();
    let (label, who) = if explore.is_some() {
        ("DunNav-Explore", "dunnav-explore")
    } else {
        ("DunNav-Patrol", "dunnav-patrol")
    };
    let options = ask.options.clamped();
    let w = try_get_dun_world(ask, map, surface_hazards, who, label, log)?;

    // Openings it couldn't get through, things in a doorway the map lacks and the explore's shut
    // doors are closed.
    let mut graph = closed(Cow::Borrowed(w.graph), &ask.stuck_edges, w.start_cell);
    // The doors the patrol keeps out of: each one's opening (RynthAi's `OpeningsOfDoor`).
    let shut_openings: BTreeSet<u64> = ask
        .shut_doors
        .iter()
        .flat_map(|d| door_openings(w.graph, w.geo, d.cell, (d.x, d.y, d.z), d.facing))
        .collect();
    if !shut_openings.is_empty() {
        log.push(format!(
            "{label}: {} opening(s) of {} shut door(s) closed",
            shut_openings.len(),
            ask.shut_doors.len()
        ));
    }
    graph = closed(graph, &shut_openings, w.start_cell);
    if let Some(e) = explore {
        graph = closed(graph, &e.blocked_edges, w.start_cell);
        graph = closed(graph, &e.door_edges, w.start_cell);
    }
    let graph: &Graph = &graph;
    let hazards = w.hazards.as_ref();
    let geo = w.geo;
    // The spots it got stuck at and the harmful spots are walked round like a portal's circle.
    let mut portals = w.portals.clone();
    portals.extend(ask.stuck_spots.iter().cloned());
    portals.extend(ask.hazard_spots.iter().cloned());
    let player_cell = w.player_cell;
    let mut start_cell = w.start_cell;
    let (px, py, pz) = (w.x, w.y, w.z);

    // Standing on a hazard, the patrol is laid from the nearest safe cell and a lead-in point
    // walks out to it first.
    let mut evacuate = None;
    if let Some(h) = hazards.filter(|h| h.contains(&start_cell)) {
        if let Some(safe) = nearest_safe_cell(graph, start_cell, h, Some(single(pz))) {
            if let Some(n) = graph.get(&safe) {
                evacuate = Some((n.x, n.y, f64::from(n.z)));
                start_cell = safe;
            }
        }
    }

    // Standing in a portal's circle, the character walks out first and the patrol is laid from
    // where it gets to.
    let mut plog = PatrolLog::new();
    let mut start_at = (px, py, pz);
    let mut walk_out = None;
    let mut los_cell = player_cell;
    let mut los = (px, py, pz);
    if !portals.is_empty() {
        walk_out = portal_walk_out(
            geo,
            &portals,
            px,
            py,
            pz,
            options.wall_clearance,
            None,
            Some(graph),
            start_cell,
            &mut plog,
        );
    }
    if let Some(out) = walk_out {
        start_at = out.xyz();
        let out_cell = cell_at(graph, geo, &out);
        if graph.contains_key(&out_cell) {
            if evacuate.is_none() && hazards.is_none_or(|h| !h.contains(&out_cell)) {
                start_cell = out_cell;
            }
            los_cell = out_cell;
            los = start_at;
        }
    }
    let mut plan = None;
    let mut route = match explore {
        Some(e) => {
            let (r, p) = build_explore_route(
                graph,
                start_cell,
                hazards,
                geo,
                Some(&options),
                &portals,
                Some(start_at),
                Some(&e.visited_cells),
                Some(&e.prefer_cells),
                &mut plog,
            );
            plan = Some(p);
            r
        }
        None => build_patrol_route(
            graph,
            start_cell,
            hazards,
            geo,
            Some(&options),
            &portals,
            Some(start_at),
            &mut plog,
        ),
    };
    let mut portal_report = plog.last_portal_avoidance.clone();
    // The lap, before any lead-in goes in front of it.
    let mut lap = route.points.clone();

    if let Some((ex, ey, ez)) = evacuate {
        let lead = plog.point(ex, ey, ez, false);
        route.points.insert(0, lead);
        let info = plog.info_mut(&lead);
        info.kind = "evacuate".to_owned();
        info.cell = start_cell;
        info.why = "start cell is a hazard".to_owned();
    }

    // The first waypoint in sight: the lap's first can be on the far side of a pillar. The
    // explore looks only a few points ahead, since starting farther in skips rooms.
    let lookahead = if explore.is_some() {
        EXPLORE_SIGHT_LOOKAHEAD
    } else {
        usize::MAX
    };
    let (mut start_idx, none_in_sight) =
        find_first_line_of_sight_waypoint(&route, los_cell, los.0, los.1, los.2, lookahead, geo);
    // Nothing of the lap in sight: the nearest waypoint on foot. Not for the explore, nor out of a
    // hazard or a portal's circle, whose walks start where they lead from.
    if none_in_sight && explore.is_none() && evacuate.is_none() && walk_out.is_none() {
        start_idx = patrol_start_on_foot(
            &route,
            start_idx,
            w.graph,
            geo,
            Some(&w.all_hazards),
            player_cell,
            (px, py, pz),
            log,
        );
    }
    // The way to that waypoint, out of a portal's circle first and round any portal between.
    if !portals.is_empty() && !route.points.is_empty() {
        start_idx = lead_patrol_past_portals(
            &mut route,
            graph,
            geo,
            &portals,
            portal_report.as_mut(),
            walk_out,
            (px, py, pz),
            start_idx,
            options.wall_clearance,
            explore.is_none(),
            &mut plog,
            log,
        );
    }
    log_patrol_waypoints(
        &route,
        graph,
        geo,
        hazards,
        &plog,
        player_cell,
        start_cell,
        log,
    );
    log_patrol_portals(portal_report.as_mut(), &portals, &route, log);

    // A hazard-locked start gives no waypoints, and a bot told to patrol would stand in it.
    if route.points.is_empty() && explore.is_none() {
        return Err((
            DunBuildRefusal::EmptyRoute,
            "DunNav-Patrol: no walkable route from here. You're standing in or surrounded by a hazard. Move to safe ground and retry.".to_owned(),
        ));
    }

    // RynthAi's lap holds the same point objects as the route, so a point the portals moved is
    // moved in the lap too.
    let now: BTreeMap<u32, PatrolPoint> = route.points.iter().map(|p| (p.id, *p)).collect();
    for p in &mut lap {
        if let Some(q) = now.get(&p.id) {
            *p = *q;
        }
    }
    // The lap from the waypoint the patrol starts at, the first of the lap at or after it.
    let in_lap: BTreeSet<u32> = lap.iter().map(|p| p.id).collect();
    let n = route.points.len();
    let mut lap_start = 0;
    for k in 0..n {
        let p = route.points[(start_idx + k) % n];
        if !in_lap.contains(&p.id) {
            continue;
        }
        lap_start = lap.iter().position(|q| q.id == p.id).unwrap_or(0);
        break;
    }
    if lap_start > 0 {
        lap.rotate_left(lap_start);
    }

    Ok(DunPatrolBuild {
        landblock: w.landblock,
        player_cell,
        start_cell,
        options,
        route,
        lap,
        start_idx,
        evacuated: evacuate.is_some(),
        walk_out,
        portal_report,
        portals: w.portals,
        hazards: w.hazards.clone(),
        surface_hazards: surface_hazards.cloned().unwrap_or_default(),
        cells: w.graph.len(),
        mapped: w.geo.is_some(),
        plan,
        shut_openings,
    })
}

// ── The first point in sight ────────────────────────────────────────────────────────────────

/// The client's sight line from a body's chest at `(x0, y0, z0)` to one at `(x1, y1, z1)`, the
/// heights of the feet given, on the dungeon map. RynthAi casts five rays through the cells'
/// collision volumes (`RaycastEngine.IsLinearPathBlocked` with `multiRay`), the middle one, one
/// 0.35 m to either side and one 0.3 m above and below. Here the middle line and the two side
/// lines are looked along for a wall reaching knee to head height, which takes in the rays above
/// and below (`SightClear`). The map has walls only, so a floor rising across the line or a
/// ceiling coming down to it doesn't block it here, nor does an object, which the walk test
/// after it catches.
fn sight_line_clear(
    geo: &DungeonGeometry,
    x0: f64,
    y0: f64,
    z0: f64,
    x1: f64,
    y1: f64,
    z1: f64,
) -> bool {
    let (dx, dy, dz) = (x1 - x0, y1 - y0, z1 - z0);
    let len = (dx * dx + dy * dy + dz * dz).sqrt();
    if len < 1e-4 {
        return true;
    }
    if !geo.sight_clear(x0, y0, z0, x1, y1, z1) {
        return false;
    }
    // The side across the line, level: the line's heading turned a right angle.
    let flat = (dx * dx + dy * dy).sqrt() / len;
    let (lx, ly) = if flat < 1e-4 {
        (1.0, 0.0)
    } else {
        (dy / len / flat, -dx / len / flat)
    };
    let (ox, oy) = (lx * RAY_LATERAL_OFFSET, ly * RAY_LATERAL_OFFSET);
    geo.sight_clear(x0 - ox, y0 - oy, z0, x1 - ox, y1 - oy, z1)
        && geo.sight_clear(x0 + ox, y0 + oy, z0, x1 + ox, y1 + oy, z1)
}

/// The index of the first of the route's points, within `lookahead`, the character at
/// `(x, y, z)` in `player_cell` sees from its chest and can walk straight to, and whether none of
/// those looked at was (`FindFirstLineOfSightWaypoint`). 0 when nothing can be looked at, which
/// is no map here, with false. With the map under the character in a dungeon cell, a point in
/// sight is taken only when the straight walk to it is clear at a body's height too
/// (`StraightWalkClear`), since a later point in sight over an altar skipped the corners round it.
#[must_use]
pub fn find_first_line_of_sight_waypoint(
    route: &LaidRoute,
    player_cell: u32,
    x: f64,
    y: f64,
    z: f64,
    lookahead: usize,
    walk_map: Option<&DungeonGeometry>,
) -> (usize, bool) {
    if route.points.is_empty() {
        return (0, false);
    }
    let Some(geo) = walk_map else {
        return (0, false);
    };
    // The walk test only where the map has a floor under the character.
    let from = (player_cell & 0xFFFF >= 0x0100 && geo.try_floor_height(x, y, z, 3.0).is_some())
        .then_some(PatrolPoint {
            x,
            y,
            z,
            doorway: false,
            id: 0,
        });
    for (i, p) in route.points.iter().enumerate().take(lookahead) {
        if !sight_line_clear(geo, x, y, z, p.x, p.y, p.z) {
            continue;
        }
        if from.is_some_and(|f| !straight_walk_clear(geo, &f, p)) {
            continue;
        }
        return (i, false);
    }
    (0, true)
}

// ── The start on foot ───────────────────────────────────────────────────────────────────────

/// Of the route's points from `from` on, the one walked to soonest from `(x, y)` by `walk`: the
/// `candidates` nearest by distance and `cur` are compared (`NavigationEngine.NearestOnFoot`).
/// The index and its walk, `None` when `walk` gives no way to any of them. A route walked once
/// takes its points up to the first that is no plain waypoint, and every point laid here is one.
pub fn nearest_on_foot(
    route: &LaidRoute,
    from: usize,
    cur: usize,
    x: f64,
    y: f64,
    walk: &mut dyn FnMut(&PatrolPoint) -> Option<f64>,
    candidates: usize,
) -> Option<(usize, f64)> {
    let pts = &route.points;
    let mut near: Vec<(usize, f64)> = (from..pts.len())
        .map(|i| (i, (pts[i].x - x).powi(2) + (pts[i].y - y).powi(2)))
        .collect();
    net_sort_by(&mut near, &|a: &(usize, f64), b: &(usize, f64)| {
        net_cmp(a.1, b.1)
    });
    let mut list: Vec<usize> = near.iter().take(candidates).map(|&(i, _)| i).collect();
    if cur >= from && cur < pts.len() && !list.contains(&cur) {
        list.push(cur);
    }
    let mut best: Option<(usize, f64)> = None;
    for i in list {
        let Some(len) = walk(&pts[i]) else {
            continue;
        };
        if best.is_none_or(|(_, b)| len < b) {
            best = Some((i, len));
        }
    }
    best
}

/// The patrol's start when none of its points is in sight: the one nearest on foot of the few
/// nearest by distance and `fallback` (`PatrolStartOnFoot`). A portal coming into view laid the
/// patrol again mid-dungeon in 0x02E7, and its first point was 130 m away across the dungeon.
/// `graph`, `geo` and `hazards` are what the navigation planner walks, `at` the character.
#[allow(clippy::too_many_arguments)]
pub fn patrol_start_on_foot(
    route: &LaidRoute,
    fallback: usize,
    graph: &Graph,
    geo: Option<&DungeonGeometry>,
    hazards: Hazards<'_>,
    player_cell: u32,
    at: (f64, f64, f64),
    log: &mut Vec<String>,
) -> usize {
    if route.points.is_empty() {
        return fallback;
    }
    let (x, y, _) = at;
    let mut walk = |p: &PatrolPoint| walk_length(graph, geo, hazards, player_cell, at, p);
    let Some((best, walked)) = nearest_on_foot(
        route,
        0,
        fallback,
        x,
        y,
        &mut walk,
        PATROL_START_WALK_CANDIDATES,
    ) else {
        return fallback;
    };
    if best == fallback {
        return fallback;
    }
    let off = route
        .points
        .get(fallback)
        .map_or(0.0, |f| ((f.x - x).powi(2) + (f.y - y).powi(2)).sqrt());
    log.push(format!(
        "DunNav-Patrol: no waypoint in sight from here: starting at the nearest on foot, waypoint {best} ({} m walk), not {fallback} ({} m off)",
        fixed(walked, 0),
        fixed(off, 0)
    ));
    best
}

/// Of the upward floors, the cell of the one under `(x, y)` nearest below a body at `z`, a floor
/// at most 1 m above and 4 m below it; 0 when none is (`PickContainingCell` over
/// `ContainingCell`'s floors).
#[must_use]
pub fn pick_containing_cell<'a>(
    floors: impl IntoIterator<Item = (u32, &'a [Vec3])>,
    x: f64,
    y: f64,
    z: f32,
) -> u32 {
    let mut best = 0;
    let mut best_dz = f32::MAX;
    for (cell, v) in floors {
        if v.len() < 3 || !inside_polygon_2d(v, x, y) {
            continue;
        }
        let mut avg = 0.0_f32;
        for p in v {
            avg += p.z;
        }
        #[allow(clippy::cast_precision_loss)]
        {
            avg /= v.len() as f32;
        }
        let dz = z - avg;
        if !z.is_nan() && !(-1.0..=4.0).contains(&dz) {
            continue;
        }
        let score = if z.is_nan() { 0.0 } else { dz.abs() };
        if score < best_dz {
            best_dz = score;
            best = cell;
        }
    }
    best
}

/// The length of the walk from `(fx, fy)` through `pts` to `(tx, ty)`, level (`PathLengthYd`).
fn path_length(fx: f64, fy: f64, pts: &[PatrolPoint], tx: f64, ty: f64) -> f64 {
    let (mut len, mut x, mut y) = (0.0, fx, fy);
    for p in pts {
        len += ((p.x - x).powi(2) + (p.y - y).powi(2)).sqrt();
        x = p.x;
        y = p.y;
    }
    len + ((tx - x).powi(2) + (ty - y).powi(2)).sqrt()
}

/// How far the character at `at` in `player_cell` walks to `target` on the dungeon map, `None`
/// when the map has no way there (`NavRecoveryPlanner.WalkLengthYd` in a dungeon). The walk is
/// over the cell path laid as the dungeon walk lays it (`PlanIndoor`), or within one room round
/// what is placed there (`PlanInRoom`), the straight line when nothing is. A target at height 0
/// counts as at the character's height, as a route waypoint with no height recorded does.
#[must_use]
pub fn walk_length(
    graph: &Graph,
    geo: Option<&DungeonGeometry>,
    hazards: Hazards<'_>,
    player_cell: u32,
    at: (f64, f64, f64),
    target: &PatrolPoint,
) -> Option<f64> {
    let (px, py, pz) = at;
    let tz = if target.z == 0.0 { pz } else { target.z };
    if player_cell & 0xFFFF < 0x0100 || graph.is_empty() {
        return None;
    }
    let (tx, ty) = (target.x, target.y);
    // The waypoint's room is the cell whose floor it is on, the nearest cell origin failing that.
    let mut goal = geo.map_or(0, |g| {
        pick_containing_cell(g.floor_polygons(), tx, ty, single(tz))
    });
    if goal == 0 || !graph.contains_key(&goal) {
        goal = nearest_cell(graph, tx, ty, Some(single(tz))).unwrap_or(0);
    }
    let goal_node = graph.get(&goal)?;
    if ((goal_node.x - tx).powi(2) + (goal_node.y - ty).powi(2)).sqrt() > DUNGEON_CELL_REACH {
        return None;
    }
    let start = if graph.contains_key(&player_cell) {
        player_cell
    } else {
        nearest_cell(graph, px, py, Some(single(pz)))?
    };
    let mut log = PatrolLog::new();
    if start == goal {
        // The same cell: the map walks round what is placed in it.
        if let Some(g) = geo {
            match plan_in_room(g, (px, py, pz), (tx, ty, tz), &mut log) {
                Ok(len) => return Some(len),
                Err(why) if why == STRAIGHT_WALK_CLEAR_WHY => {}
                Err(_) => return None,
            }
        }
        return Some(((tx - px).powi(2) + (ty - py).powi(2)).sqrt());
    }
    let path = find_path(start, goal, graph, hazards);
    if path.len() < 2 {
        return None;
    }
    let (pts, _) = build_path_points(
        &path,
        graph,
        geo,
        hazards,
        (px, py, pz),
        (tx, ty, tz),
        true,
        &mut log,
    );
    if pts.is_empty() {
        return None;
    }
    Some(path_length(px, py, &pts, tx, ty))
}

/// The walk from `p` to `t` within one room on the dungeon map, and its length (`PlanInRoom`). A
/// waypoint inside something placed is moved out of it first, then the straight walk goes round
/// what is placed on the floor. Why there is no plan when there is none, the straight walk being
/// clear one reason.
fn plan_in_room(
    geo: &DungeonGeometry,
    p: (f64, f64, f64),
    t: (f64, f64, f64),
    log: &mut PatrolLog,
) -> Result<f64, &'static str> {
    let (px, py, pz) = p;
    let (mut tx, mut ty, tz) = t;
    let ph = geo.try_floor_height(px, py, pz, 3.0).unwrap_or(pz);
    let th = geo.try_floor_height(tx, ty, tz, 3.0).unwrap_or(tz);
    let mut moved = false;
    if geo.inside_placed(tx, ty, th) {
        // A waypoint up on something placed, or in a step or a ramp, is left to the escapes.
        if geo.on_top_of_placed(tx, ty, tz, th) {
            return Err("the waypoint is up on something placed (the map has no floor on its top)");
        }
        if geo.inside_placed_which(tx, ty, th.max(tz), &|c: PlacedClass| {
            matches!(c, PlacedClass::StepOver | PlacedClass::Connector)
        }) {
            return Err("the waypoint is in a step or a ramp placed there, which is climbed");
        }
        let (ox, oy) = (tx, ty);
        geo.push_clear(
            &mut tx,
            &mut ty,
            th,
            IN_ROOM_TARGET_CLEARANCE,
            IN_ROOM_TARGET_PUSH_MAX,
            None,
        );
        if geo.inside_placed(tx, ty, th) || !geo.on_walkable_floor(tx, ty, th) {
            return Err(
                "the waypoint is inside something placed, with no floor clear of it within 8 m",
            );
        }
        moved = (tx - ox).abs() > 1e-6 || (ty - oy).abs() > 1e-6;
    }
    let a = log.point(px, py, ph, false);
    let b = log.point(tx, ty, th, false);
    let mut pts = vec![a, b];
    log.begin_holes();
    let left0 = log.holes_left;
    let round = super::holes::walk_round_holes(&mut pts, geo, true, None, log);
    let left = log.holes_left;
    log.end_holes();
    if round == 0 && left > left0 {
        return Err("no path around what is placed there");
    }
    if round == 0 && !moved {
        return Err(STRAIGHT_WALK_CLEAR_WHY);
    }
    // The character's own spot is not walked to, and the waypoint is the walk's own unless it
    // was moved.
    let n = pts.len();
    let plan: Vec<PatrolPoint> = pts
        .iter()
        .enumerate()
        .skip(1)
        .filter(|&(i, _)| i + 1 < n || moved)
        .map(|(_, q)| *q)
        .collect();
    Ok(path_length(px, py, &plan, t.0, t.1))
}

// ── Round the portals ───────────────────────────────────────────────────────────────────────

/// Leads the character from where it stands at `at`, or from `walk_out` out of a portal's
/// circle, to the route's point `start_idx` without passing a portal
/// (`LeadPatrolPastPortals`). The walk-out spot and the corners round a circle in the way go in
/// front of that point, and the legs joining them to the rest, a loop when `closed`, are kept
/// out too. Answers the index to start at.
#[allow(clippy::too_many_arguments)]
pub fn lead_patrol_past_portals(
    route: &mut LaidRoute,
    graph: &Graph,
    geo: Option<&DungeonGeometry>,
    portals: &[PatrolPortal],
    mut report: Option<&mut Vec<PortalAvoidance>>,
    walk_out: Option<PatrolPoint>,
    at: (f64, f64, f64),
    start_idx: usize,
    wall: f64,
    closed: bool,
    plog: &mut PatrolLog,
    log: &mut Vec<String>,
) -> usize {
    if portals.is_empty() || route.points.is_empty() {
        return start_idx;
    }
    let (px, py, pz) = at;
    if let Some(r) = report.as_deref_mut() {
        for a in r.iter_mut() {
            if inside_portal(&a.portal, px, py, pz) {
                a.start_inside = true;
            }
        }
    }
    let mut start_idx = start_idx.min(route.points.len() - 1);
    let from = walk_out.unwrap_or_else(|| plog.point(px, py, pz, false));
    let first = route.points[start_idx];
    let mut corners = portal_lead_in(
        graph,
        geo,
        portals,
        &from,
        &first,
        wall,
        report.as_deref_mut(),
        plog,
    );
    let mut way = vec![from];
    way.extend(corners.iter().copied());
    way.push(first);
    let clear = way
        .windows(2)
        .all(|w| portal_leg_clear(None, portals, &w[0], &w[1]));
    if !clear {
        // No way round to that one: the nearest point the walk to keeps out and can be walked.
        let mut best = None;
        let mut best_d = f64::MAX;
        for (i, q) in route.points.iter().enumerate() {
            let d = ((q.x - from.x).powi(2) + (q.y - from.y).powi(2)).sqrt();
            if d < best_d && portal_leg_clear(geo, portals, &from, q) {
                best_d = d;
                best = Some(i);
            }
        }
        if let Some(b) = best {
            start_idx = b;
            corners.clear();
            log.push(format!("DunNav-Patrol: no path around a portal to the first waypoint in sight; starting at waypoint {b} instead"));
        } else {
            log.push(
                "DunNav-Patrol: no way to the patrol from here that keeps out of the portal(s)"
                    .to_owned(),
            );
        }
    }
    let mut lead = Vec::new();
    lead.extend(walk_out);
    lead.extend(corners);
    let Some(lead_first) = lead.first().map(|p| p.id) else {
        return start_idx;
    };
    route.points.splice(start_idx..start_idx, lead);
    keep_out_of_portals(
        &mut route.points,
        closed,
        graph,
        geo,
        portals,
        report,
        wall,
        plog,
    );
    route
        .points
        .iter()
        .position(|p| p.id == lead_first)
        .unwrap_or_else(|| start_idx.min(route.points.len().saturating_sub(1)))
}

// ── The log ─────────────────────────────────────────────────────────────────────────────────

/// One log line per patrol point and a summary, for which rule put each point where it is
/// (`LogPatrolWaypoints`).
#[allow(clippy::too_many_arguments)]
pub fn log_patrol_waypoints(
    route: &LaidRoute,
    graph: &Graph,
    geo: Option<&DungeonGeometry>,
    hazards: Hazards<'_>,
    plog: &PatrolLog,
    player_cell: u32,
    start_cell: u32,
    log: &mut Vec<String>,
) {
    let mut head = format!(
        "DunNav-Patrol wp build: player cell {player_cell:08X}, start cell {start_cell:08X}, {} points, geometry {}",
        route.points.len(),
        if geo.is_some() { "on" } else { "off" }
    );
    if let Some(h) = hazards.filter(|h| !h.is_empty()) {
        let here: Vec<String> = h
            .iter()
            .filter(|&&c| c >> 16 == start_cell >> 16)
            .map(|c| format!("{:04X}", c & 0xFFFF))
            .collect();
        head += &format!(", hazards {}", here.join(","));
    }
    log.push(head);
    for line in describe_patrol(route, graph, geo, hazards, plog, 5) {
        log.push(format!("DunNav-Patrol {line}"));
    }
}

/// One log line per portal the patrol was laid round (`LogPatrolPortals`), each with the
/// route's nearest approach to it worked out on the route as laid.
pub fn log_patrol_portals(
    report: Option<&mut Vec<PortalAvoidance>>,
    portals: &[PatrolPortal],
    route: &LaidRoute,
    log: &mut Vec<String>,
) {
    if portals.is_empty() {
        return;
    }
    let Some(report) = report else {
        log.push(format!(
            "DunNav-Patrol: {} portal(s) known, none reached by the patrol's dungeon",
            portals.len()
        ));
        return;
    };
    for r in report.iter_mut() {
        r.nearest = nearest_approach(&route.points, true, &r.portal);
        log.push(format!("DunNav-Patrol {}", r.describe()));
    }
}

#[cfg(test)]
#[path = "patrol_build_tests.rs"]
mod tests;
