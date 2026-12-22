//! The cell-graph half of RynthAi's `DungeonPathfinder`: the shortest path between two cells, the
//! cells a patrol walks and the dead ends it leaves out, the patrol's entry point and its old cell
//! walk, and the walk to somewhere along a path. The rooms, the sweep, the portals and the holes
//! have their own files. RynthAi keeps notes of a build in statics (which rule laid each point,
//! the main route's sizes, what was done about each portal), and here they go in a [`PatrolLog`]
//! handed to every build. A point keeps a number of its own while it is laid, which stands in for
//! RynthAi's point being an object, so the log follows it as it is moved, dropped or walked round.

use std::collections::{BTreeMap, VecDeque};
// ORDER-OK: lookup only, every set and map here is asked, never walked.
use std::collections::{HashMap, HashSet};

use super::floor_patrol::{build_floor_patrol, route_z};
use super::geometry::{edge_key, DungeonGeometry};
use super::graph::{is_drop_edge, nearest_cell, Graph, Node};
use super::holes::{HOLE_SAMPLE, HOLE_START_BAND, HOLE_STEP};
use super::options::{DungeonPatrolOptions, PatrolCoverage};
use super::order::{NetMap, NetSet};
use super::portals::{build_patrol_route_around_portals, PatrolPortal, PortalAvoidance};
use super::rooms::{
    build_room_patrol, build_rooms, keep_points_out_of_objects, push_off_walls, room_spread_meters,
    walk_round_objects_of, DungeonRooms, CORNER_PUSH_MAX,
};
use super::sweep::build_sweep_patrol;
use super::{NavPoint, NavRoute, RouteShape};
use pyreal_primitives::num::to_i32_f64;

/// The hazard cells a build keeps out of.
pub type Hazards<'a> = Option<&'a std::collections::BTreeSet<u32>>;

/// A set of cells walked in RynthAi's order.
pub type CellSet = NetSet<u32>;

/// One point of a route being laid (`NavPoint`), with the number that says which point it is while
/// it is moved, dropped or has points put in round it. Metres in the landblock's space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PatrolPoint {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    /// Centred in front of or beyond a narrow opening (`Doorway`).
    pub doorway: bool,
    /// Which point this is, from [`PatrolLog::point`].
    pub id: u32,
}

impl PatrolPoint {
    /// The point as the route walk takes it.
    #[must_use]
    pub const fn nav(&self) -> NavPoint {
        NavPoint {
            x: self.x,
            y: self.y,
            z: self.z,
            doorway: self.doorway,
        }
    }

    /// Its position.
    #[must_use]
    pub const fn xyz(&self) -> (f64, f64, f64) {
        (self.x, self.y, self.z)
    }
}

/// A route as it was laid, each point with its number (`NavRouteParser`).
#[derive(Debug, Clone, PartialEq)]
pub struct LaidRoute {
    pub shape: RouteShape,
    pub points: Vec<PatrolPoint>,
}

impl LaidRoute {
    #[must_use]
    pub const fn new(shape: RouteShape) -> Self {
        Self {
            shape,
            points: Vec::new(),
        }
    }

    /// The route for the route walk.
    #[must_use]
    pub fn nav_route(&self) -> NavRoute {
        NavRoute {
            shape: self.shape,
            points: self.points.iter().map(PatrolPoint::nav).collect(),
        }
    }
}

/// Why one patrol point is where it is (`PatrolPointInfo`), for the log only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatrolPointInfo {
    /// The rule that laid it: approach, exit, run-opening, pull-opening and so on.
    pub kind: String,
    /// The cell the rule put it in, 0 when not known.
    pub cell: u32,
    /// The opening it belongs to, for points of a doorway.
    pub open_from: u32,
    pub open_to: u32,
    /// The room being crossed, -1 for a point not laid crossing one.
    pub room: i32,
    /// The doorway, crossing or look-in reason.
    pub why: String,
}

impl Default for PatrolPointInfo {
    fn default() -> Self {
        Self {
            kind: String::new(),
            cell: 0,
            open_from: 0,
            open_to: 0,
            room: -1,
            why: String::new(),
        }
    }
}

/// What a build noted, which RynthAi keeps in statics round a build: why each point was laid
/// (`PointLog`), the main route's sizes (`MainRouteNote`), what was done about each portal
/// (`LastPortalAvoidance`), the legs walked round objects and holes (`HolesWalkedRound`,
/// `HolesLeft`), the sweep's stops (`LastSweepStops` and the rest) and the room middles an explore
/// pauses at (`ScanMiddles`). It also numbers the points.
#[derive(Debug, Clone)]
pub struct PatrolLog {
    next_id: u32,
    infos: BTreeMap<u32, PatrolPointInfo>,
    pub main_route_note: Option<String>,
    pub last_portal_avoidance: Option<Vec<PortalAvoidance>>,
    pub holes_walked_round: i32,
    pub holes_left: i32,
    hole_depth: i32,
    /// Off, the walk as laid, for tests that compare the two (`HolesEnabled`).
    pub holes_enabled: bool,
    pub last_sweep_stops: usize,
    pub last_sweep_cells: usize,
    pub last_sweep_seen: usize,
    /// While some, each room middle a crossing looks in at is added as it was laid.
    pub scan_middles: Option<Vec<PatrolPoint>>,
    /// Off, the explore's walk as laid without straightening, for tests that compare the two
    /// (`StraightenEnabled`).
    pub straighten_enabled: bool,
    /// Off, the explore's walk keeps the steps nav can't walk, for tests that compare the two
    /// (`CloseStackedSteps`).
    pub close_stacked_steps: bool,
    /// How long the explore waits at a room middle it walks to, 0 for no waits (`ExploreScanMs`).
    pub explore_scan_ms: i32,
    /// Off, the patrol and the walks to somewhere are laid on the cells and their openings as
    /// before the floor map, for tests that compare the two (`FloorPatrolEnabled`).
    pub floor_patrol_enabled: bool,
}

impl Default for PatrolLog {
    fn default() -> Self {
        Self::new()
    }
}

impl PatrolLog {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            next_id: 1,
            infos: BTreeMap::new(),
            main_route_note: None,
            last_portal_avoidance: None,
            holes_walked_round: 0,
            holes_left: 0,
            hole_depth: 0,
            holes_enabled: true,
            last_sweep_stops: 0,
            last_sweep_cells: 0,
            last_sweep_seen: 0,
            scan_middles: None,
            straighten_enabled: true,
            close_stacked_steps: true,
            explore_scan_ms: 2000,
            floor_patrol_enabled: true,
        }
    }

    /// A new point (`WorldPoint`, `new NavPoint`).
    pub fn point(&mut self, x: f64, y: f64, z: f64, doorway: bool) -> PatrolPoint {
        let id = self.next_id;
        self.next_id += 1;
        PatrolPoint {
            x,
            y,
            z,
            doorway,
            id,
        }
    }

    /// What was noted of `p`, `None` for a point nothing was noted of.
    #[must_use]
    pub fn info(&self, p: &PatrolPoint) -> Option<&PatrolPointInfo> {
        self.infos.get(&p.id)
    }

    /// What was noted of each of `points`, by index, a default for a point nothing was noted of.
    #[must_use]
    pub fn infos_of(&self, points: &[PatrolPoint]) -> Vec<PatrolPointInfo> {
        points
            .iter()
            .map(|p| self.info(p).cloned().unwrap_or_default())
            .collect()
    }

    /// The note of `p`, made when there is none (`Info`).
    pub(crate) fn info_mut(&mut self, p: &PatrolPoint) -> &mut PatrolPointInfo {
        self.infos.entry(p.id).or_default()
    }

    /// Notes the rule that laid `p` (`Tag`).
    pub(crate) fn tag(&mut self, p: PatrolPoint, kind: &str) -> PatrolPoint {
        self.info_mut(&p).kind = kind.to_owned();
        p
    }

    /// Notes the cell and opening `p` was laid for (`Note`).
    pub(crate) fn note(
        &mut self,
        p: PatrolPoint,
        cell: u32,
        open_from: u32,
        open_to: u32,
        why: Option<&str>,
    ) -> PatrolPoint {
        let info = self.info_mut(&p);
        info.cell = cell;
        if open_from != 0 {
            info.open_from = open_from;
            info.open_to = open_to;
        }
        if let Some(w) = why {
            info.why = w.to_owned();
        }
        p
    }

    /// The points of `pts` from index `from` on were laid crossing `room` for `why`
    /// (`NoteCrossing`).
    pub(crate) fn note_crossing(
        &mut self,
        pts: &[PatrolPoint],
        from: usize,
        room: usize,
        why: &str,
    ) {
        for p in pts.iter().skip(from) {
            let info = self.info_mut(p);
            if info.room < 0 {
                info.room = i32::try_from(room).unwrap_or(i32::MAX);
                info.why = why.to_owned();
            }
        }
    }

    /// Adds `why` to the reasons of `p` (`NotePortal`).
    pub(crate) fn note_why(&mut self, p: &PatrolPoint, why: &str) {
        let info = self.info_mut(p);
        if info.why.is_empty() {
            info.why = why.to_owned();
        } else {
            info.why = format!("{},{why}", info.why);
        }
    }

    /// Begins a build's count of legs walked round (`CountHoles`), the outermost setting both
    /// counts to 0.
    pub(crate) fn begin_holes(&mut self) {
        if self.hole_depth == 0 {
            self.holes_walked_round = 0;
            self.holes_left = 0;
        }
        self.hole_depth += 1;
    }

    /// Ends the count begun last (`HoleCount.Dispose`).
    pub(crate) fn end_holes(&mut self) {
        if self.hole_depth > 0 {
            self.hole_depth -= 1;
        }
    }

    /// How deep in builds the count is.
    pub(crate) const fn hole_depth(&self) -> i32 {
        self.hole_depth
    }
}

/// Runs `f` inside one count of legs walked round (`using var holes = CountHoles()`).
pub(crate) fn with_hole_count<R>(log: &mut PatrolLog, f: impl FnOnce(&mut PatrolLog) -> R) -> R {
    log.begin_holes();
    let r = f(log);
    log.end_holes();
    r
}

/// `v` narrowed to single precision, as RynthAi narrows a height for `NearestCell`.
pub(crate) fn single(v: f64) -> f32 {
    #[allow(clippy::cast_possible_truncation)]
    {
        v as f32
    }
}

/// A room number as the pocket walk keys it.
pub(crate) fn room_key(r: usize) -> u32 {
    u32::try_from(r).unwrap_or(u32::MAX)
}

fn hypot2(dx: f64, dy: f64) -> f64 {
    (dx * dx + dy * dy).sqrt()
}

/// A cell origin in RynthAi's nav units, north then east, worked out as its graph loader works
/// them out (`GetGraph`), the landblock's corner and the local position added in single
/// precision first. Lengths between cell origins on the 10 m grid tie exactly in metres and come
/// out a hair apart in these units, so the paths and nearest cells the original picks among equal
/// ones are measured in them.
pub(crate) fn nav_units(n: &Node) -> (f64, f64) {
    let block = n.cell >> 16;
    let corner = |i: u32| single(f64::from(i & 0xFF) * 192.0);
    let unit = |local: f64, corner: f32| (f64::from(single(local) + corner) / 24.0 - 1019.5) / 10.0;
    (unit(n.y, corner(block)), unit(n.x, corner(block >> 8)))
}

/// A cell origin in the original's world metres (`NavToWorld` of its nav units), east then north.
pub(crate) fn nav_world(n: &Node) -> (f64, f64) {
    let (ns, ew) = nav_units(n);
    ((ew * 10.0 + 1019.5) * 24.0, (ns * 10.0 + 1019.5) * 24.0)
}

/// The distance between two cell origins in nav units, as the A* measures it.
fn nav_length(a: &Node, b: &Node) -> f64 {
    let (an, ae) = nav_units(a);
    let (bn, be) = nav_units(b);
    let (d_ns, d_ew) = (an - bn, ae - be);
    (d_ns * d_ns + d_ew * d_ew).sqrt()
}

// ── A* ───────────────────────────────────────────────────────────────────────────────────────

/// The shortest path of cells from `start` to `goal` through the openings, no drop taken and no
/// cell of `hazards` entered but the goal itself (`FindPath`). Empty when there is none. The open
/// list is .NET's heap, so equal costs come out as RynthAi's do.
#[must_use]
pub fn find_path(start: u32, goal: u32, graph: &Graph, hazards: Hazards<'_>) -> Vec<u32> {
    let (Some(start_node), Some(goal_node)) = (graph.get(&start), graph.get(&goal)) else {
        return Vec::new();
    };
    if start == goal {
        return vec![start];
    }
    // ORDER-OK: lookup only.
    let mut g_score: HashMap<u32, f64> = HashMap::from([(start, 0.0)]);
    // ORDER-OK: lookup only.
    let mut came_from: HashMap<u32, u32> = HashMap::new();
    // ORDER-OK: lookup only.
    let mut closed: HashSet<u32> = HashSet::new();
    let mut open = super::order::NetHeap::new();
    open.enqueue(start, h(start_node, goal_node));
    while let Some((current, _)) = open.dequeue() {
        if !closed.insert(current) {
            continue;
        }
        if current == goal {
            return reconstruct(&came_from, current);
        }
        let Some(cur) = graph.get(&current) else {
            continue;
        };
        let g_cur = g_score.get(&current).copied().unwrap_or(f64::MAX);
        for &nb in &cur.neighbors {
            if closed.contains(&nb) {
                continue;
            }
            let Some(nb_node) = graph.get(&nb) else {
                continue;
            };
            if is_drop_edge(cur, nb_node) {
                continue;
            }
            // The goal may be a hazard: the player asked to go there.
            if nb != goal && hazards.is_some_and(|hz| hz.contains(&nb)) {
                continue;
            }
            let tent = g_cur + nav_length(cur, nb_node);
            if tent < g_score.get(&nb).copied().unwrap_or(f64::MAX) {
                came_from.insert(nb, current);
                g_score.insert(nb, tent);
                open.enqueue(nb, tent + h(nb_node, goal_node));
            }
        }
    }
    Vec::new()
}

fn h(a: &Node, b: &Node) -> f64 {
    nav_length(a, b)
}

// ORDER-OK: lookup only.
fn reconstruct(came_from: &HashMap<u32, u32>, goal: u32) -> Vec<u32> {
    let mut path = vec![goal];
    let mut cur = goal;
    while let Some(&p) = came_from.get(&cur) {
        path.push(p);
        cur = p;
    }
    path.reverse();
    path
}

// ── A walk along a path ───────────────────────────────────────────────────────────────────────

/// The walk along `cell_path` to `(dest_x, dest_y)`, once to its end (`BuildNavRoute`). With the
/// map it goes straight on through doorways and straight across rooms from `start` (the first
/// cell's origin when `None`), the destination last at `dest_z`. Without, two points between
/// each two cells' origins and the destination, simplified.
#[allow(clippy::too_many_arguments)]
pub fn build_nav_route(
    cell_path: &[u32],
    graph: &Graph,
    dest_x: f64,
    dest_y: f64,
    geo: Option<&DungeonGeometry>,
    hazards: Hazards<'_>,
    start: Option<(f64, f64)>,
    start_z: f64,
    dest_z: f64,
    log: &mut PatrolLog,
) -> LaidRoute {
    with_hole_count(log, |log| {
        let mut route = LaidRoute::new(RouteShape::Once);
        if let Some(geo) = geo.filter(|g| g.doorway_count() > 0) {
            if let Some(s0) = cell_path.first().and_then(|c| graph.get(c)) {
                let (sx, sy) = start.unwrap_or((s0.x, s0.y));
                let (pts, _) = super::rooms::build_path_points(
                    cell_path,
                    graph,
                    Some(geo),
                    hazards,
                    (sx, sy, start_z),
                    (dest_x, dest_y, dest_z),
                    true,
                    log,
                );
                route.points.extend(pts);
                let end = log.point(dest_x, dest_y, dest_z, false);
                route.points.push(end);
                return route;
            }
        }
        for w in cell_path.windows(2) {
            let (Some(a), Some(b)) = (graph.get(&w[0]), graph.get(&w[1])) else {
                continue;
            };
            add_portal_waypoints(&mut route.points, a, b, log);
        }
        // The destination without a height, as the old walk had it.
        let end = log.point(dest_x, dest_y, 0.0, false);
        route.points.push(end);
        simplify_route(&mut route.points, 1.5);
        route
    })
}

/// A point 30% of the way from `a` to `b` and one at the middle, the old walk's two points per
/// step from cell to cell (`AddPortalWaypoints`).
pub(crate) fn add_portal_waypoints(
    pts: &mut Vec<PatrolPoint>,
    a: &Node,
    b: &Node,
    log: &mut PatrolLog,
) {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let dz = f64::from(b.z - a.z);
    let az = f64::from(a.z);
    let p = log.point(a.x + dx * 0.3, a.y + dy * 0.3, az + dz * 0.3, false);
    pts.push(p);
    let q = log.point(a.x + dx * 0.5, a.y + dy * 0.5, az + dz * 0.5, false);
    pts.push(q);
}

/// Drops every point within `threshold` metres of the straight line through its neighbours, over
/// and over until none goes (`SimplifyRoute`).
pub(crate) fn simplify_route(pts: &mut Vec<PatrolPoint>, threshold: f64) {
    let mut changed = true;
    while changed {
        changed = false;
        let mut i = 1;
        while i + 1 < pts.len() {
            if seg_dist_meters(&pts[i - 1], &pts[i + 1], &pts[i]) < threshold {
                pts.remove(i);
                changed = true;
            } else {
                i += 1;
            }
        }
    }
}

/// How far `p` is from the line through `a` and `b`, level (`SegDistYards`).
pub(crate) fn seg_dist_meters(a: &PatrolPoint, b: &PatrolPoint, p: &PatrolPoint) -> f64 {
    let (acx, acy) = (b.x - a.x, b.y - a.y);
    let len = hypot2(acx, acy);
    if len < 1e-9 * 240.0 {
        return hypot2(p.x - a.x, p.y - a.y);
    }
    let (abx, aby) = (p.x - a.x, p.y - a.y);
    (aby * acx - abx * acy).abs() / len
}

// ── The cells a patrol walks ──────────────────────────────────────────────────────────────────

/// Under this many cells of 2-core, or this share of the reachable ones, the dungeon is linear
/// and the patrol walks all of it (`PatrolMinKeepNodes`, `PatrolMinKeepFraction`).
const PATROL_MIN_KEEP_NODES: usize = 8;
const PATROL_MIN_KEEP_FRACTION: f64 = 0.20;

/// Dead-end areas this small are left out by default (`PatrolMaxDeadEndCells`).
pub const PATROL_MAX_DEAD_END_CELLS: i32 = DungeonPatrolOptions::MAX_DEAD_END_CELLS_DEFAULT;

/// The cells the patrol walks by the options' coverage (`GetMainRouteNodes`). Whole dungeon is
/// every cell reached from `start` without drops or hazards but the dead-end areas of up to the
/// limit's cells, found room by room with `rooms`. Loops only is the 2-core, or as Whole dungeon
/// where the hazards cut the loops. Everything is every cell reached. A dungeon that is linear
/// without its hazards keeps every cell reached whatever the coverage. Notes the sizes in the log.
pub fn get_main_route_nodes(
    graph: &Graph,
    start: u32,
    hazards: Hazards<'_>,
    options: Option<&DungeonPatrolOptions>,
    rooms: Option<&DungeonRooms>,
    log: &mut PatrolLog,
) -> CellSet {
    let o = options.copied().unwrap_or(DungeonPatrolOptions::DEFAULT);
    let (reachable, pruned) = reachable_and_core(graph, start, hazards);
    let original = reachable.len();
    let linear_by = |core: usize, reach: usize| {
        core < PATROL_MIN_KEEP_NODES || (core as f64) < reach as f64 * PATROL_MIN_KEEP_FRACTION
    };
    // Linear is judged on the dungeon itself, not on what the hazards left of it.
    let collapsed = linear_by(pruned.len(), original);
    let mut linear = collapsed;
    if linear && hazards.is_some_and(|h| !h.is_empty()) {
        let (free_reach, free_core) = reachable_and_core(graph, start, None);
        linear = linear_by(free_core.len(), free_reach.len());
    }

    let core_count = pruned.len();
    let (result, how) = if o.coverage == PatrolCoverage::Everything {
        (
            reachable,
            format!("everything: all {original} reachable cells, dead ends included"),
        )
    } else if linear {
        (
            reachable,
            format!("linear: patrol uses all {original} reachable cells, dead ends included"),
        )
    } else if o.coverage == PatrolCoverage::LoopsOnly && !collapsed {
        (
            pruned,
            format!("loops only: the 2-core ({core_count} cells)"),
        )
    } else {
        let result = trim_dead_end_pockets(
            graph,
            &reachable,
            start,
            o.max_dead_end_cells,
            rooms,
            o.look_in_room_meters,
        );
        let lead = match o.coverage {
            PatrolCoverage::LoopsOnly => "loops only, but hazards cut the loops: ",
            PatrolCoverage::Sweep => "sweep, over ",
            _ => "",
        };
        let how = format!(
            "{lead}all reachable cells but dead-end areas of <= {} cells{} ({} kept)",
            o.max_dead_end_cells,
            if rooms.is_some() { " (by room)" } else { "" },
            result.len()
        );
        (result, how)
    };
    log.main_route_note = Some(format!(
        "main route from {start:08X}: {original} reachable cells, 2-core {core_count} ({} hazard cells) -> {how} [{}]",
        hazards.map_or(0, std::collections::BTreeSet::len),
        o.describe()
    ));
    result
}

/// `cells` without every dead-end area of at most `max_cells` cells, rooted at `keep`, the start
/// (`TrimDeadEndPockets`). A dead-end area is all that hangs off the rest by one cell, or with
/// `rooms` by one room, and is measured whole. Of what hangs off the start the biggest part always
/// stays. With `rooms` a room spreading `big_room_meters` or more is too big to leave out.
#[must_use]
pub fn trim_dead_end_pockets(
    graph: &Graph,
    cells: &CellSet,
    keep: u32,
    max_cells: i32,
    rooms: Option<&DungeonRooms>,
    big_room_meters: f64,
) -> CellSet {
    let mut result = cells.clone();
    if max_cells <= 0 || cells.is_empty() {
        return result;
    }
    let keep_room = rooms.and_then(|r| r.room_of.get(&keep).copied());
    let (Some(rooms), Some(keep_room)) = (rooms, keep_room) else {
        let adj = cell_adjacency(graph, cells);
        for c in dropped_pockets(&find_dead_end_pockets(&adj, |_| 1, keep), max_cells) {
            result.remove(&c);
        }
        return result;
    };
    let (adj, weight) = room_adjacency(graph, cells, rooms);
    let weight_of = |r: u32| {
        let big = usize::try_from(r)
            .ok()
            .and_then(|i| rooms.cells.get(i))
            .is_some_and(|c| room_spread_meters(graph, c) >= big_room_meters);
        if big {
            max_cells + 1
        } else {
            weight.get(&r).copied().unwrap_or(0)
        }
    };
    let dropped = dropped_pockets(
        &find_dead_end_pockets(&adj, weight_of, room_key(keep_room)),
        max_cells,
    );
    for c in cells.iter() {
        if let Some(&r) = rooms.room_of.get(&c) {
            if dropped.contains(&room_key(r)) {
                result.remove(&c);
            }
        }
    }
    result
}

/// The nodes of every pocket of at most `max_size` but the biggest hanging off each root of the
/// walk (`DroppedPockets`).
// ORDER-OK: lookup only.
fn dropped_pockets(p: &DeadEndPockets, max_size: i32) -> HashSet<u32> {
    // ORDER-OK: lookup only.
    let mut main: HashSet<u32> = HashSet::new();
    for &root in &p.roots {
        let mut best: Option<DeadEndPocket> = None;
        for q in &p.all {
            if q.attach == root && best.is_none_or(|b| q.size > b.size) {
                best = Some(*q);
            }
        }
        if let Some(b) = best {
            main.insert(b.root);
        }
    }
    // ORDER-OK: lookup only.
    let mut dropped: HashSet<u32> = HashSet::new();
    for q in &p.all {
        if q.size <= max_size && !main.contains(&q.root) && !dropped.contains(&q.root) {
            for c in p.nodes_of(q) {
                dropped.insert(c);
            }
        }
    }
    dropped
}

/// The room graph of `cells`: a node per room with cells in the set, weighted by those cells, two
/// joined where two of their cells are walkable neighbours (`RoomAdjacency`, the pockets' one).
// ORDER-OK: the weights are looked up only.
#[must_use]
pub fn room_adjacency(
    graph: &Graph,
    cells: &CellSet,
    rooms: &DungeonRooms,
) -> (NetMap<u32, Vec<u32>>, HashMap<u32, i32>) {
    // ORDER-OK: lookup only.
    let mut weight: HashMap<u32, i32> = HashMap::new();
    let mut adj: NetMap<u32, Vec<u32>> = NetMap::new();
    for c in cells.iter() {
        if let Some(&r) = rooms.room_of.get(&c) {
            *weight.entry(room_key(r)).or_insert(0) += 1;
            adj.get_or_insert_with(room_key(r), Vec::new);
        }
    }
    for (c, nbs) in cell_adjacency(graph, cells).iter() {
        let Some(&ra) = rooms.room_of.get(&c) else {
            continue;
        };
        for nb in nbs {
            if let Some(&rb) = rooms.room_of.get(nb) {
                if ra != rb {
                    if let Some(list) = adj.get_mut(&room_key(ra)) {
                        if !list.contains(&room_key(rb)) {
                            list.push(room_key(rb));
                        }
                    }
                }
            }
        }
    }
    (adj, weight)
}

/// The walkable neighbours, no drops, of each cell inside `cells`, each once (`CellAdjacency`).
fn cell_adjacency(graph: &Graph, cells: &CellSet) -> NetMap<u32, Vec<u32>> {
    let mut adj = NetMap::new();
    for c in cells.iter() {
        let mut list = Vec::new();
        if let Some(n) = graph.get(&c) {
            for &nb in &n.neighbors {
                if nb != c && cells.contains(&nb) && !list.contains(&nb) {
                    if let Some(o) = graph.get(&nb) {
                        if !is_drop_edge(n, o) {
                            list.push(nb);
                        }
                    }
                }
            }
        }
        adj.insert(c, list);
    }
    adj
}

/// A dead-end area: `root` and all behind it hang off the rest by `attach` alone, weighing `size`
/// (`DeadEndPocket`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeadEndPocket {
    pub attach: u32,
    pub root: u32,
    pub size: i32,
}

/// Every dead-end area of a graph, nested ones too (`DeadEndPockets`).
#[derive(Debug, Clone, Default)]
pub struct DeadEndPockets {
    order: Vec<u32>,
    // ORDER-OK: lookup only.
    disc: HashMap<u32, usize>,
    // ORDER-OK: lookup only.
    count: HashMap<u32, usize>,
    /// Every pocket, outer ones first.
    pub all: Vec<DeadEndPocket>,
    /// Where the walk started: the start, then a node of each part not joined to it.
    pub roots: Vec<u32>,
}

impl DeadEndPockets {
    /// The pocket's nodes, its root's subtree (`NodesOf`).
    pub fn nodes_of(&self, p: &DeadEndPocket) -> impl Iterator<Item = u32> + '_ {
        let from = self.disc.get(&p.root).copied().unwrap_or(0);
        let n = self.count.get(&p.root).copied().unwrap_or(0);
        self.order.iter().skip(from).take(n).copied()
    }
}

/// The dead-end areas of a graph seen from `keep` (`FindDeadEndPockets`): a depth-first walk from
/// it finding cut vertices, where a child whose subtree has no way round its parent is a pocket
/// hanging off the parent. Nodes not joined to `keep` are walked from the lowest id up.
#[must_use]
pub fn find_dead_end_pockets(
    adj: &NetMap<u32, Vec<u32>>,
    weight: impl Fn(u32) -> i32,
    keep: u32,
) -> DeadEndPockets {
    let mut r = DeadEndPockets::default();
    // ORDER-OK: lookup only.
    let mut size: HashMap<u32, i32> = HashMap::new();
    // ORDER-OK: lookup only.
    let mut low: HashMap<u32, usize> = HashMap::new();
    // ORDER-OK: walked below, then sorted by the walk's own order.
    let mut parent: HashMap<u32, u32> = HashMap::new();
    let mut roots = Vec::new();
    if adj.contains_key(&keep) {
        roots.push(keep);
    }
    let mut rest: Vec<u32> = adj.keys().collect();
    rest.sort_unstable();
    roots.extend(rest);
    let mut stack: Vec<(u32, usize)> = Vec::new();
    for root in roots {
        if r.disc.contains_key(&root) {
            continue;
        }
        r.roots.push(root);
        r.disc.insert(root, r.order.len());
        low.insert(root, r.order.len());
        r.order.push(root);
        r.count.insert(root, 1);
        size.insert(root, weight(root));
        stack.push((root, 0));
        while let Some((v, i)) = stack.pop() {
            let nbs = adj.get(&v).map_or(&[][..], Vec::as_slice);
            if i < nbs.len() {
                stack.push((v, i + 1));
                let w = nbs[i];
                if !adj.contains_key(&w) {
                    continue;
                }
                if let Some(&dw) = r.disc.get(&w) {
                    if parent.get(&v) != Some(&w) {
                        let lv = low.get(&v).copied().unwrap_or(0);
                        low.insert(v, lv.min(dw));
                    }
                } else {
                    parent.insert(w, v);
                    r.disc.insert(w, r.order.len());
                    low.insert(w, r.order.len());
                    r.order.push(w);
                    r.count.insert(w, 1);
                    size.insert(w, weight(w));
                    stack.push((w, 0));
                }
                continue;
            }
            // v is done: its low-link, node count and weight go up to its parent.
            if let Some(&p) = parent.get(&v) {
                let (lv, cv, sv) = (low[&v], r.count[&v], size[&v]);
                if let Some(l) = low.get_mut(&p) {
                    *l = (*l).min(lv);
                }
                if let Some(c) = r.count.get_mut(&p) {
                    *c += cv;
                }
                if let Some(s) = size.get_mut(&p) {
                    *s += sv;
                }
            }
        }
    }
    for (&w, &v) in &parent {
        if low[&w] >= r.disc[&v] {
            r.all.push(DeadEndPocket {
                attach: v,
                root: w,
                size: size[&w],
            });
        }
    }
    let disc = &r.disc;
    r.all.sort_by_key(|p| disc[&p.root]);
    r
}

/// The cells reached from `start` without drops or hazards, the start always among them, and
/// their 2-core (`ReachableAndCore`).
pub(crate) fn reachable_and_core(
    graph: &Graph,
    start: u32,
    hazards: Hazards<'_>,
) -> (CellSet, CellSet) {
    let mut reachable = CellSet::new();
    if graph.contains_key(&start) {
        let mut queue = VecDeque::from([start]);
        reachable.insert(start);
        while let Some(cur) = queue.pop_front() {
            let Some(node) = graph.get(&cur) else {
                continue;
            };
            for &nb in &node.neighbors {
                if reachable.contains(&nb) {
                    continue;
                }
                let Some(other) = graph.get(&nb) else {
                    continue;
                };
                if is_drop_edge(node, other) || hazards.is_some_and(|h| h.contains(&nb)) {
                    continue;
                }
                reachable.insert(nb);
                queue.push_back(nb);
            }
        }
    }
    let mut pruned = reachable.clone();
    // Peel every cell of one walkable neighbour or none until none is left: the 2-core.
    loop {
        let mut to_remove = Vec::new();
        for id in pruned.iter() {
            if id == start {
                continue;
            }
            let Some(node) = graph.get(&id) else {
                continue;
            };
            let mut deg = 0;
            for nb in &node.neighbors {
                if pruned.contains(nb) && graph.get(nb).is_some_and(|o| !is_drop_edge(node, o)) {
                    deg += 1;
                    if deg > 1 {
                        break;
                    }
                }
            }
            if deg <= 1 {
                to_remove.push(id);
            }
        }
        if to_remove.is_empty() {
            break;
        }
        for id in to_remove {
            pruned.remove(&id);
        }
    }
    (reachable, pruned)
}

// ── The patrol ────────────────────────────────────────────────────────────────────────────────

/// The circular patrol over the dungeon's main route from `start` (`BuildPatrolRoute`). With the
/// map it walks rooms, or sweeps for the sweep coverage; without, it walks every corridor of the
/// cell graph once. `portals` are kept out of, and `start_at`, where the character stands, says
/// which part of a room a portal splits is its own. Notes go in `log`, the objects and holes walked
/// round with them.
#[allow(clippy::too_many_arguments)]
pub fn build_patrol_route(
    graph: &Graph,
    start: u32,
    hazards: Hazards<'_>,
    geo: Option<&DungeonGeometry>,
    options: Option<&DungeonPatrolOptions>,
    portals: &[PatrolPortal],
    start_at: Option<(f64, f64, f64)>,
    log: &mut PatrolLog,
) -> LaidRoute {
    // One build: every walk round of it counts, and the notes say so.
    log.begin_holes();
    let outermost = log.hole_depth() == 1;
    // On the floor map ([`super::floor_patrol`]); on the cells and their openings, below, only
    // without one.
    if let Some(g) = geo.filter(|_| outermost) {
        log.last_portal_avoidance = None;
        let o = options
            .copied()
            .unwrap_or(DungeonPatrolOptions::DEFAULT)
            .clamped();
        if let Some(route) =
            build_floor_patrol(graph, start, hazards, g, &o, portals, start_at, log)
        {
            log.end_holes();
            return route;
        }
    }
    let mut route =
        build_patrol_route_core(graph, start, hazards, geo, options, portals, start_at, log);
    // The cells' heights are guesses, halfway between two origins, and a point off its level is
    // never reached: the floor's own height under each.
    if let Some(floor) = geo
        .filter(|_| outermost)
        .and_then(DungeonGeometry::floor_map)
    {
        for p in &mut route.points {
            if let Some(spot) = floor.spot_near(p.x, p.y, p.z) {
                p.z = route_z(floor.at(spot).2);
            }
        }
    }
    if outermost && (log.holes_walked_round > 0 || log.holes_left > 0) {
        let mut note = log
            .main_route_note
            .take()
            .map_or_else(String::new, |n| n + "; ");
        note += &format!(
            "objects and holes: {} leg(s) walked round",
            log.holes_walked_round
        );
        if log.holes_left > 0 {
            note += &format!(", {} with no path around", log.holes_left);
        }
        log.main_route_note = Some(note);
    }
    log.end_holes();
    route
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn build_patrol_route_core(
    graph: &Graph,
    start: u32,
    hazards: Hazards<'_>,
    geo: Option<&DungeonGeometry>,
    options: Option<&DungeonPatrolOptions>,
    portals: &[PatrolPortal],
    start_at: Option<(f64, f64, f64)>,
    log: &mut PatrolLog,
) -> LaidRoute {
    log.last_portal_avoidance = None;
    let o = options
        .copied()
        .unwrap_or(DungeonPatrolOptions::DEFAULT)
        .clamped();
    if !portals.is_empty() {
        return build_patrol_route_around_portals(
            graph, start, hazards, geo, &o, portals, start_at, log,
        );
    }
    // Dead ends are judged room by room when the rooms can be made.
    let mapped = geo.filter(|g| g.doorway_count() > 0);
    let rooms = mapped.map(|g| build_rooms(graph, g, hazards, true));
    let main_route = get_main_route_nodes(graph, start, hazards, Some(&o), rooms.as_ref(), log);

    if o.coverage == PatrolCoverage::Sweep {
        if let Some(g) = mapped {
            if let Some(sweep) = build_sweep_patrol(graph, start, &main_route, hazards, g, &o, log)
            {
                if !sweep.points.is_empty() {
                    return sweep;
                }
            }
        }
    }
    if let Some(g) = mapped {
        if let Some(by_room) = build_room_patrol(graph, start, &main_route, hazards, g, &o, log) {
            if !by_room.points.is_empty() {
                return by_room;
            }
        }
    }

    // The cell walk: the walkable subgraph over the main route.
    let mut adj: NetMap<u32, Vec<u32>> = NetMap::new();
    // ORDER-OK: lookup only.
    let mut edges: HashSet<u64> = HashSet::new();
    for c in main_route.iter() {
        let Some(cn) = graph.get(&c) else {
            continue;
        };
        for &nb in &cn.neighbors {
            if !main_route.contains(&nb) {
                continue;
            }
            let Some(nbn) = graph.get(&nb) else {
                continue;
            };
            if is_drop_edge(cn, nbn) {
                continue;
            }
            adj.get_or_insert_with(c, Vec::new).push(nb);
            edges.insert(edge_key(c, nb));
        }
    }

    let mut route = LaidRoute::new(RouteShape::Circular);
    let walk_start = if adj.get(&start).is_some_and(|l| !l.is_empty()) {
        start
    } else {
        nearest_cell_with_edges(graph, &adj, start)
    };
    if walk_start == 0 || edges.is_empty() {
        return route;
    }

    // A greedy closed walk taking every edge.
    let mut walk = vec![walk_start];
    let mut remaining = edges.clone();
    let mut cur = walk_start;
    let mut guard = edges.len() * 4 + main_route.len() + 16;
    while !remaining.is_empty() {
        if guard == 0 {
            break;
        }
        guard -= 1;
        let next = adj.get(&cur).and_then(|nbrs| {
            nbrs.iter()
                .copied()
                .find(|&nb| remaining.contains(&edge_key(cur, nb)))
        });
        if let Some(next) = next {
            remaining.remove(&edge_key(cur, next));
            walk.push(next);
            cur = next;
        } else {
            // Out of fresh corridors here: the shortest way to the nearest cell that has one.
            let Some(path) = bfs_to_unused_edge(&adj, cur, &remaining) else {
                break;
            };
            walk.extend_from_slice(&path[1..]);
            cur = path[path.len() - 1];
        }
    }
    // Closed back to the start.
    if cur != walk_start {
        if let Some(back) = bfs_path(&adj, cur, walk_start) {
            walk.extend_from_slice(&back[1..]);
        }
    }
    for w in walk.windows(2) {
        let (Some(a), Some(b)) = (graph.get(&w[0]), graph.get(&w[1])) else {
            continue;
        };
        add_portal_waypoints(&mut route.points, a, b, log);
    }
    simplify_route(&mut route.points, 1.5);
    // With the map but no room patrol (the start is cut off from every doorway), the cell walk's
    // points still keep off the walls and out of what the cells place, and go round it.
    if let Some(geo) = geo {
        for p in &mut route.points {
            log.tag(*p, "cell-walk");
            push_off_walls(geo, p, None, CORNER_PUSH_MAX, o.wall_clearance);
        }
        keep_points_out_of_objects(
            geo,
            &mut route.points,
            true,
            o.wall_clearance,
            Some(graph),
            None,
            log,
        );
        walk_round_objects_of(geo, &mut route.points, true, None, None, log);
    }
    route
}

/// The straight walk `a` to `b` at a body's height on the map: on the floor all the way and
/// through nothing the cells place (`StraightWalkClear`). An end up on something placed is judged
/// from where the leg leaves it, and an end the map can't place clear of what is there leaves the
/// walk to the sight line (true).
#[must_use]
pub fn straight_walk_clear(geo: &DungeonGeometry, a: &PatrolPoint, b: &PatrolPoint) -> bool {
    let (mut ea, mut eb) = (a.xyz(), b.xyz());
    if geo.placed_count() > 0 {
        let a_ok = from_where_it_stands(geo, &mut ea, b.xyz());
        if !(a_ok && from_where_it_stands(geo, &mut eb, a.xyz())) {
            return true;
        }
    }
    super::holes::on_floor_all(geo, ea.0, ea.1, ea.2, eb.0, eb.1, eb.2)
        && !leg_meets_placed(geo, ea.0, ea.1, ea.2, eb.0, eb.1, eb.2)
}

/// Moves one end of the walk test up on something placed along the leg to where it leaves what
/// is under it (`FromWhereItStands`). False when the end is inside something at its own height,
/// or the leg never leaves what it stands on.
fn from_where_it_stands(
    geo: &DungeonGeometry,
    end: &mut (f64, f64, f64),
    other: (f64, f64, f64),
) -> bool {
    let (ex, ey, ez) = *end;
    let mut zf = geo
        .try_floor_height(ex, ey, ez, HOLE_START_BAND)
        .unwrap_or(ez);
    if !geo.inside_placed(ex, ey, zf) {
        return true;
    }
    if !geo.on_top_of_placed(ex, ey, ez, zf) {
        return false;
    }
    let (ox, oy, oz) = other;
    let (dx, dy) = (ox - ex, oy - ey);
    let len = hypot2(dx, dy);
    let n = to_i32_f64((len / PLACED_FINE_STEP).ceil());
    for s in 1..=n {
        let t = f64::from(s) / f64::from(n);
        let (x, y) = (ex + dx * t, ey + dy * t);
        if let Some(h) = geo
            .try_floor_height(x, y, zf, HOLE_STEP)
            .or_else(|| geo.try_floor_height(x, y, ez + (oz - ez) * t, HOLE_STEP))
        {
            zf = h;
        }
        if geo.inside_placed(x, y, zf) {
            continue;
        }
        *end = (x, y, zf);
        return true;
    }
    false
}

/// The straight walk goes through something the cells place on the floor it follows, at the
/// half-metre samples or between them (`LegMeetsPlaced`).
#[must_use]
pub fn leg_meets_placed(
    geo: &DungeonGeometry,
    ax: f64,
    ay: f64,
    az: f64,
    bx: f64,
    by: f64,
    bz: f64,
) -> bool {
    super::holes::through_placed(geo, ax, ay, az, bx, by, bz)
        || crosses_placed(geo, ax, ay, az, bx, by, bz)
}

/// The spacing of the solid models, at which a thin rail is still seen (`PlacedFineStep`).
const PLACED_FINE_STEP: f64 = 0.1;

/// The straight walk crosses something placed between the half-metre samples, looked at every
/// 0.1 m on the last floor found (`CrossesPlaced`).
#[must_use]
pub fn crosses_placed(
    geo: &DungeonGeometry,
    ax: f64,
    ay: f64,
    az: f64,
    bx: f64,
    by: f64,
    bz: f64,
) -> bool {
    if geo.placed_count() == 0 {
        return false;
    }
    let (dx, dy) = (bx - ax, by - ay);
    let len = hypot2(dx, dy);
    if len < 2.0 * PLACED_FINE_STEP {
        return false;
    }
    let mut zf = geo
        .try_floor_height(ax, ay, az, HOLE_START_BAND)
        .unwrap_or(az);
    let n = to_i32_f64((len / PLACED_FINE_STEP).ceil());
    let mut floor = true;
    let mut next_floor_at = 0.0;
    for s in 1..n {
        let t = f64::from(s) / f64::from(n);
        let (d, x, y) = (t * len, ax + dx * t, ay + dy * t);
        if d >= next_floor_at {
            let h = geo
                .try_floor_height(x, y, zf, HOLE_STEP)
                .or_else(|| geo.try_floor_height(x, y, az + (bz - az) * t, HOLE_STEP));
            floor = h.is_some();
            if let Some(h) = h {
                zf = h;
            }
            next_floor_at = d + HOLE_SAMPLE;
        }
        if floor && geo.inside_placed(x, y, zf) {
            return true;
        }
    }
    false
}

/// The cell of the walk's subgraph nearest `from` that has an edge (`NearestCellWithEdges`), 0
/// when none has.
fn nearest_cell_with_edges(graph: &Graph, adj: &NetMap<u32, Vec<u32>>, from: u32) -> u32 {
    let Some(f) = graph.get(&from) else {
        return adj
            .iter()
            .find(|(_, l)| !l.is_empty())
            .map_or(0, |(k, _)| k);
    };
    let mut best = 0;
    let mut best_d = f64::MAX;
    for (k, l) in adj.iter() {
        if l.is_empty() {
            continue;
        }
        let Some(n) = graph.get(&k) else {
            continue;
        };
        let ((n_ns, n_ew), (f_ns, f_ew)) = (nav_units(n), nav_units(f));
        let (d_n, d_e) = (n_ns - f_ns, n_ew - f_ew);
        let d = d_n * d_n + d_e * d_e;
        if d < best_d {
            best_d = d;
            best = k;
        }
    }
    best
}

/// The fewest steps from `src` to `dst` over the subgraph, both ends in (`BfsPath`).
fn bfs_path(adj: &NetMap<u32, Vec<u32>>, src: u32, dst: u32) -> Option<Vec<u32>> {
    if src == dst {
        return Some(vec![src]);
    }
    // ORDER-OK: lookup only.
    let mut prev: HashMap<u32, u32> = HashMap::new();
    // ORDER-OK: lookup only.
    let mut seen: HashSet<u32> = HashSet::from([src]);
    let mut q = VecDeque::from([src]);
    while let Some(c) = q.pop_front() {
        let Some(ns) = adj.get(&c) else {
            continue;
        };
        for &nb in ns {
            if !seen.insert(nb) {
                continue;
            }
            prev.insert(nb, c);
            if nb == dst {
                return Some(rebuild_path(&prev, src, dst));
            }
            q.push_back(nb);
        }
    }
    None
}

/// The fewest steps from `src` to the nearest cell that still has an edge to walk
/// (`BfsToUnusedEdge`).
// ORDER-OK: the edges are looked up only.
fn bfs_to_unused_edge(
    adj: &NetMap<u32, Vec<u32>>,
    src: u32,
    remaining: &HashSet<u64>,
) -> Option<Vec<u32>> {
    // ORDER-OK: lookup only.
    let mut prev: HashMap<u32, u32> = HashMap::new();
    // ORDER-OK: lookup only.
    let mut seen: HashSet<u32> = HashSet::from([src]);
    let mut q = VecDeque::from([src]);
    while let Some(c) = q.pop_front() {
        if c != src && has_unused_edge(adj, c, remaining) {
            return Some(rebuild_path(&prev, src, c));
        }
        let Some(ns) = adj.get(&c) else {
            continue;
        };
        for &nb in ns {
            if !seen.insert(nb) {
                continue;
            }
            prev.insert(nb, c);
            q.push_back(nb);
        }
    }
    None
}

// ORDER-OK: the edges are looked up only.
fn has_unused_edge(adj: &NetMap<u32, Vec<u32>>, cell: u32, remaining: &HashSet<u64>) -> bool {
    adj.get(&cell)
        .is_some_and(|ns| ns.iter().any(|&nb| remaining.contains(&edge_key(cell, nb))))
}

/// The path from `src` to `dst` the walk's links give back (`RebuildPath`).
// ORDER-OK: lookup only.
pub(crate) fn rebuild_path(prev: &HashMap<u32, u32>, src: u32, dst: u32) -> Vec<u32> {
    let mut path = vec![dst];
    let mut c = dst;
    while c != src {
        let Some(&p) = prev.get(&c) else {
            break;
        };
        path.push(p);
        c = p;
    }
    path.reverse();
    path
}

/// The cell whose floor is under `(x, y, z)`, the one nearest its height of several, else the
/// nearest cell origin (`CellAt`). 0 for an empty graph.
#[must_use]
pub fn cell_at_xyz(graph: &Graph, geo: Option<&DungeonGeometry>, x: f64, y: f64, z: f64) -> u32 {
    if let Some(geo) = geo {
        let mut best = 0;
        let mut best_d = f64::MAX;
        for n in graph.values() {
            if !geo.on_cell_floor(n.cell, x, y, z) {
                continue;
            }
            let d = (f64::from(n.z) - z).abs();
            if d < best_d {
                best_d = d;
                best = n.cell;
            }
        }
        if best != 0 {
            return best;
        }
    }
    nearest_cell(graph, x, y, Some(single(z))).unwrap_or(0)
}

/// [`cell_at_xyz`] of a point (`CellAt`).
#[must_use]
pub fn cell_at(graph: &Graph, geo: Option<&DungeonGeometry>, p: &PatrolPoint) -> u32 {
    cell_at_xyz(graph, geo, p.x, p.y, p.z)
}

/// What was done about each portal by the last build, from the log (`LastPortalAvoidance`).
#[must_use]
pub fn last_portal_avoidance(log: &PatrolLog) -> Option<&[PortalAvoidance]> {
    log.last_portal_avoidance.as_deref()
}
