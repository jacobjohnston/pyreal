//! The rooms half of RynthAi's `DungeonPathfinder`: routes laid on the real openings, rooms crossed
//! directly. Cells joined by a wide opening, or the pieces of one junction, are one room. The
//! patrol walks every doorway between the main route's rooms once and crosses each room in a
//! straight line where it can, string-pulled through the room's own cells where it can't. A narrow
//! opening gets an approach point centred in front of it and an exit point centred beyond it, both
//! marked as doorway points. A big room left close to where it was entered is looked into once a
//! lap. Every point keeps the wall distance where the room allows, keeps out of what the cells
//! place and has its legs walked round it.

use std::borrow::Cow;
use std::collections::{BTreeMap, VecDeque};
// ORDER-OK: lookup only, every set and map here is asked, never walked.
use std::collections::{HashMap, HashSet};

use pyreal_primitives::num::math::{cos, sin};

use super::geometry::{edge_key, Doorway, DungeonGeometry};
use super::graph::{is_drop_edge, Graph};
use super::holes::{walk_round_holes, HOLE_START_BAND};
use super::options::DungeonPatrolOptions;
use super::order::{fixed, NetMap, NetSet};
use super::pathfinder::{
    add_portal_waypoints, cell_at, nav_units, nav_world, rebuild_path, seg_dist_meters,
    with_hole_count, CellSet, Hazards, LaidRoute, PatrolLog, PatrolPoint,
};
use super::RouteShape;

/// Cells grouped into rooms, cells joined by wide openings (`DungeonRooms`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DungeonRooms {
    /// The room of each cell.
    pub room_of: BTreeMap<u32, usize>,
    /// The cells of each room, in id order.
    pub cells: Vec<Vec<u32>>,
}

// Approach and exit points stand this far in front of or beyond the opening's centre, shortened
// a step at a time down to the shortest until the point is on the room's floor and clear of walls
// (`DoorwayStandoffLongest`, `DoorwayStandoffShortest`, `DoorwayStandoffStep`).
const DOORWAY_STANDOFF_LONGEST: f64 = 4.0;
const DOORWAY_STANDOFF_SHORTEST: f64 = 1.0;
const DOORWAY_STANDOFF_STEP: f64 = 0.25;

/// The wall distance a walk to somewhere and a detour always keep (`WallClearance`).
/// The patrol's own default is 2.5 m since 2026-12-14 ([`DungeonPatrolOptions`]); this stays.
pub const WALL_CLEARANCE: f64 = 1.0;
// How far a point may be pushed off where its rule put it to get that clearance
// (`DoorwayPushMax`, `CornerPushMax`, `MiddlePushMax`).
const DOORWAY_PUSH_MAX: f64 = 2.0;
pub(crate) const CORNER_PUSH_MAX: f64 = 1.5;
const MIDDLE_PUSH_MAX: f64 = 4.5;
/// A crossing too tight for the wall distance keeps at least this either side
/// (`CrossingClearance`).
const CROSSING_CLEARANCE: f64 = 0.5;
/// A point closer than this to the one before it is dropped (`MinPointSpacing`).
const MIN_POINT_SPACING: f64 = 0.3;
/// A point this close to the straight line through its neighbours is dropped
/// (`CollinearTolerance`).
const COLLINEAR_TOLERANCE: f64 = 0.25;
/// Cells whose origins are this close on each axis are pieces of one junction (`SamePieceMeters`).
const SAME_PIECE_METERS: f64 = 1.0;
/// How far a point inside something placed may be pushed to get out (`ObjectPushMax`).
const OBJECT_PUSH_MAX: f64 = MIDDLE_PUSH_MAX;
// A leg passing a wall closer than this gets a corner put in (`LegMinClearance`, `LegEndSkip`,
// `LegCornerPushMax`, `LegCornerSearch`).
const LEG_MIN_CLEARANCE: f64 = 0.6;
const LEG_END_SKIP: f64 = 0.5;
const LEG_CORNER_PUSH_MAX: f64 = 2.5;
const LEG_CORNER_SEARCH: f64 = 4.0;
/// A big room left within this of where it was entered is looked into (`LookInMaxSkirtMeters`).
const LOOK_IN_MAX_SKIRT_METERS: f64 = 8.0;
/// Openings this close centre to centre are one run (`RunGapMeters`).
const RUN_GAP_METERS: f64 = 8.0;
/// Openings at right angles, a staircase, still continue a run (`RightAngleSlack`).
const RIGHT_ANGLE_SLACK: f64 = 0.05;
// A doorway point inside something placed slides along the opening's normal in these steps
// (`OutOfPlacedStep`, `OutOfPlacedSlide`, `OutOfPlacedNearest`, `FallbackFloorBand`).
const OUT_OF_PLACED_STEP: f64 = 0.25;
const OUT_OF_PLACED_SLIDE: f64 = 3.0;
const OUT_OF_PLACED_NEAREST: f64 = 0.5;
const FALLBACK_FLOOR_BAND: f64 = 2.0;

fn sq(v: f64) -> f64 {
    v * v
}

/// A new point, its rule noted (`Tag(WorldPoint(...))`).
fn tagged(log: &mut PatrolLog, x: f64, y: f64, z: f64, doorway: bool, kind: &str) -> PatrolPoint {
    let p = log.point(x, y, z, doorway);
    log.tag(p, kind)
}

// ── Rooms ────────────────────────────────────────────────────────────────────────────────────

/// Groups cells joined by wide walkable openings, or the pieces of one junction (cells with the
/// same origin), into rooms (`BuildRooms`). A cell of `excluded`, a hazard, stays a room of its
/// own. `merge_same_pieces` is false for a building, whose walled rooms share one origin.
#[must_use]
pub fn build_rooms(
    graph: &Graph,
    geo: &DungeonGeometry,
    excluded: Hazards<'_>,
    merge_same_pieces: bool,
) -> DungeonRooms {
    // ORDER-OK: lookup only, the rooms are numbered in id order below.
    let mut parent: HashMap<u32, u32> = graph.keys().map(|&c| (c, c)).collect();
    // ORDER-OK: lookup only.
    fn find(parent: &mut HashMap<u32, u32>, mut x: u32) -> u32 {
        while parent[&x] != x {
            let gp = parent[&parent[&x]];
            parent.insert(x, gp);
            x = gp;
        }
        x
    }
    let ex = |c: &u32| excluded.is_some_and(|h| h.contains(c));
    for node in graph.values() {
        if ex(&node.cell) {
            continue;
        }
        for &nb in &node.neighbors {
            let Some(other) = graph.get(&nb) else {
                continue;
            };
            if nb <= node.cell || ex(&nb) || is_drop_edge(node, other) {
                continue;
            }
            let wide = geo
                .try_get_doorway(node.cell, nb)
                .is_some_and(Doorway::is_wide);
            let same_piece = merge_same_pieces
                && (node.y - other.y).abs() < SAME_PIECE_METERS
                && (node.x - other.x).abs() < SAME_PIECE_METERS
                && f64::from((node.z - other.z).abs()) < SAME_PIECE_METERS;
            if !wide && !same_piece {
                continue;
            }
            let (ra, rb) = (find(&mut parent, node.cell), find(&mut parent, nb));
            if ra != rb {
                parent.insert(ra.max(rb), ra.min(rb));
            }
        }
    }
    let mut rooms = DungeonRooms::default();
    // ORDER-OK: lookup only.
    let mut index: HashMap<u32, usize> = HashMap::new();
    for &c in graph.keys() {
        let root = find(&mut parent, c);
        let r = *index.entry(root).or_insert_with(|| {
            rooms.cells.push(Vec::new());
            rooms.cells.len() - 1
        });
        rooms.cells[r].push(c);
        rooms.room_of.insert(c, r);
    }
    rooms
}

// ── The patrol over rooms ───────────────────────────────────────────────────────────────────

/// One doorway step from cell `from` in one room to cell `to` in `room` (`RoomEdge`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RoomEdge {
    pub room: usize,
    pub key: u64,
    pub from: u32,
    pub to: u32,
}

/// The patrol over rooms (`BuildRoomPatrol`): a closed walk taking every doorway between the main
/// route's rooms once, greedy, going back over ground only to reach the nearest doorway not yet
/// taken, each room crossed directly. `None` when there is nothing to walk.
pub(crate) fn build_room_patrol(
    graph: &Graph,
    start_cell: u32,
    main_route: &CellSet,
    hazards: Hazards<'_>,
    geo: &DungeonGeometry,
    o: &DungeonPatrolOptions,
    log: &mut PatrolLog,
) -> Option<LaidRoute> {
    let rooms = build_rooms(graph, geo, hazards, true);
    let walk = room_walk(graph, start_cell, main_route, hazards, &rooms)?;
    let steps: Vec<Step> = walk
        .iter()
        .map(|e| Step {
            from: e.from,
            to: e.to,
            key: e.key,
        })
        .collect();
    let mut route = LaidRoute::new(RouteShape::Circular);
    let (pts, _) = emit_steps(
        graph, geo, &rooms, steps, true, None, 0, None, 0, o, false, log,
    );
    route.points = pts;
    Some(route)
}

/// The closed walk over `rooms` taking every doorway between the main route's rooms once, as
/// doorway steps (`RoomWalk`); `None` when there is nothing to walk.
pub(crate) fn room_walk(
    graph: &Graph,
    start_cell: u32,
    main_route: &CellSet,
    hazards: Hazards<'_>,
    rooms: &DungeonRooms,
) -> Option<Vec<RoomEdge>> {
    let mut patrol_rooms: NetSet<usize> = NetSet::new();
    for c in main_route.iter() {
        if let Some(&r) = rooms.room_of.get(&c) {
            patrol_rooms.insert(r);
        }
    }
    // ORDER-OK: the doorways are counted and looked up only.
    let (adj, edges): (NetMap<usize, Vec<RoomEdge>>, HashSet<u64>) =
        room_edges(graph, rooms, &patrol_rooms, hazards);
    if edges.is_empty() {
        return None;
    }

    // The player's room when it has a doorway on the patrol, else the nearest that has.
    let mut start_room = rooms
        .room_of
        .get(&start_cell)
        .copied()
        .filter(|r| adj.contains_key(r));
    if start_room.is_none() {
        if let Some(s) = graph.get(&start_cell) {
            let mut best_d = f64::MAX;
            for r in adj.keys() {
                for c in &rooms.cells[r] {
                    let Some(n) = graph.get(c) else {
                        continue;
                    };
                    let ((n_ns, n_ew), (s_ns, s_ew)) = (nav_units(n), nav_units(s));
                    let d = sq(n_ns - s_ns) + sq(n_ew - s_ew);
                    if d < best_d {
                        best_d = d;
                        start_room = Some(r);
                    }
                }
            }
        }
    }
    let start_room = start_room?;

    let mut walk: Vec<RoomEdge> = Vec::new();
    let mut remaining = edges.clone();
    let mut cur = start_room;
    let mut guard = edges.len() * 4 + rooms.cells.len() + 16;
    while !remaining.is_empty() {
        if guard == 0 {
            break;
        }
        guard -= 1;
        let next = adj
            .get(&cur)
            .and_then(|l| l.iter().copied().find(|e| remaining.contains(&e.key)));
        if let Some(step) = next {
            remaining.remove(&step.key);
            walk.push(step);
            cur = step.room;
        } else {
            let c = cur;
            let Some(hop) = room_bfs(&adj, cur, |r| r != c && has_unused(&adj, r, &remaining))
            else {
                break;
            };
            cur = hop[hop.len() - 1].room;
            walk.extend(hop);
        }
    }
    if cur != start_room {
        if let Some(back) = room_bfs(&adj, cur, |r| r == start_room) {
            walk.extend(back);
        }
    }
    (!walk.is_empty()).then_some(walk)
}

/// The doorways between `among`'s rooms both ways round, none into or out of a hazard and none
/// down a drop, and every doorway once (`RoomAdjacency`, the patrol's one).
// ORDER-OK: the doorways are looked up only.
pub(crate) fn room_edges(
    graph: &Graph,
    rooms: &DungeonRooms,
    among: &NetSet<usize>,
    hazards: Hazards<'_>,
) -> (NetMap<usize, Vec<RoomEdge>>, HashSet<u64>) {
    let hz = |c: &u32| hazards.is_some_and(|h| h.contains(c));
    let mut adj: NetMap<usize, Vec<RoomEdge>> = NetMap::new();
    // ORDER-OK: lookup only.
    let mut edges: HashSet<u64> = HashSet::new();
    for r in among.iter() {
        for &c in &rooms.cells[r] {
            if hz(&c) {
                continue;
            }
            let Some(cn) = graph.get(&c) else {
                continue;
            };
            for &nb in &cn.neighbors {
                let Some(&rn) = rooms.room_of.get(&nb) else {
                    continue;
                };
                if rn == r || !among.contains(&rn) || hz(&nb) {
                    continue;
                }
                let Some(nbn) = graph.get(&nb) else {
                    continue;
                };
                if is_drop_edge(cn, nbn) {
                    continue;
                }
                adj.get_or_insert_with(r, Vec::new).push(RoomEdge {
                    room: rn,
                    key: edge_key(c, nb),
                    from: c,
                    to: nb,
                });
                edges.insert(edge_key(c, nb));
            }
        }
    }
    (adj, edges)
}

// ORDER-OK: lookup only.
fn has_unused(adj: &NetMap<usize, Vec<RoomEdge>>, room: usize, remaining: &HashSet<u64>) -> bool {
    adj.get(&room)
        .is_some_and(|l| l.iter().any(|e| remaining.contains(&e.key)))
}

/// The fewest doorway steps from `src` to the first room `goal` takes (`RoomBfs`).
pub(crate) fn room_bfs(
    adj: &NetMap<usize, Vec<RoomEdge>>,
    src: usize,
    goal: impl Fn(usize) -> bool,
) -> Option<Vec<RoomEdge>> {
    // ORDER-OK: lookup only.
    let mut prev: HashMap<usize, (usize, RoomEdge)> = HashMap::new();
    // ORDER-OK: lookup only.
    let mut seen: HashSet<usize> = HashSet::from([src]);
    let mut q = VecDeque::from([src]);
    while let Some(c) = q.pop_front() {
        if c != src && goal(c) {
            let mut path = Vec::new();
            let mut at = c;
            while at != src {
                let (from, step) = prev[&at];
                path.push(step);
                at = from;
            }
            path.reverse();
            return Some(path);
        }
        let Some(list) = adj.get(&c) else {
            continue;
        };
        for e in list {
            if !seen.insert(e.room) {
                continue;
            }
            prev.insert(e.room, (c, *e));
            q.push_back(e.room);
        }
    }
    None
}

// ── Paths over rooms ────────────────────────────────────────────────────────────────────────

/// The points for walking `cell_path` from `start` to `dest`, the destination left out
/// (`BuildPathPoints`): straight on through every narrow opening and straight across rooms.
/// Without the map, the old points between cell origins. Also how many narrow openings were given
/// approach and exit points.
#[allow(clippy::too_many_arguments)]
pub fn build_path_points(
    cell_path: &[u32],
    graph: &Graph,
    geo: Option<&DungeonGeometry>,
    hazards: Hazards<'_>,
    start: (f64, f64, f64),
    dest: (f64, f64, f64),
    merge_same_pieces: bool,
    log: &mut PatrolLog,
) -> (Vec<PatrolPoint>, i32) {
    with_hole_count(log, |log| {
        let Some(geo) = geo else {
            let mut pts = Vec::new();
            for w in cell_path.windows(2) {
                if let (Some(a), Some(b)) = (graph.get(&w[0]), graph.get(&w[1])) {
                    add_portal_waypoints(&mut pts, a, b, log);
                }
            }
            return (pts, 0);
        };
        let rooms = build_rooms(graph, geo, hazards, merge_same_pieces);
        let mut steps = Vec::new();
        for w in cell_path.windows(2) {
            let (a, b) = (w[0], w[1]);
            match (rooms.room_of.get(&a), rooms.room_of.get(&b)) {
                (Some(ra), Some(rb)) if ra != rb => steps.push(Step {
                    from: a,
                    to: b,
                    key: edge_key(a, b),
                }),
                _ => {}
            }
        }
        let (Some(&first), Some(&last)) = (cell_path.first(), cell_path.last()) else {
            return (Vec::new(), 0);
        };
        let s = log.point(start.0, start.1, start.2, false);
        let d = log.point(dest.0, dest.1, dest.2, false);
        emit_steps(
            graph,
            geo,
            &rooms,
            steps,
            false,
            Some(s),
            first,
            Some(d),
            last,
            &DungeonPatrolOptions::DEFAULT,
            false,
            log,
        )
    })
}

/// One doorway step, cell `from` in one room to cell `to` in the next (`Step`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Step {
    pub from: u32,
    pub to: u32,
    pub key: u64,
}

/// The points for a row of doorway steps (`EmitSteps`). Openings close together in a row are one
/// run, an approach point before the first and an exit point after the last, with the openings'
/// centres between only where the run turns. Between runs the room is crossed. `closed` is a loop,
/// its last exit crossing back to its first approach; otherwise `start` and `dest` begin and end
/// it, neither in the points. Also how many runs went through narrow openings. `look_in` is the
/// explore's walk, which looks into rooms as the patrol does and enters every dead end.
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(crate) fn emit_steps(
    graph: &Graph,
    geo: &DungeonGeometry,
    rooms: &DungeonRooms,
    mut steps: Vec<Step>,
    closed: bool,
    start: Option<PatrolPoint>,
    start_cell: u32,
    dest: Option<PatrolPoint>,
    dest_cell: u32,
    o: &DungeonPatrolOptions,
    look_in: bool,
    log: &mut PatrolLog,
) -> (Vec<PatrolPoint>, i32) {
    let mut doorways = 0;
    let mut pts: Vec<PatrolPoint> = Vec::new();
    let wall = o.wall_clearance;

    if steps.is_empty() {
        if let (Some(s), Some(d), Some(&r0)) = (start, dest, rooms.room_of.get(&start_cell)) {
            cross_room(
                &mut pts, graph, geo, rooms, r0, &s, start_cell, &d, dest_cell, false, wall, None,
                log,
            );
        }
        // One room, start to destination: the walk across it goes round what the cells place too.
        keep_points_out_of_objects(geo, &mut pts, false, wall, Some(graph), Some(rooms), log);
        walk_round_objects_of(geo, &mut pts, false, start.as_ref(), dest.as_ref(), log);
        return (pts, doorways);
    }

    // A loop starts where a run starts.
    if closed && steps.len() > 1 {
        let n = steps.len();
        let mut k = 0;
        while k < n && continues(geo, &steps[(k + n - 1) % n], &steps[k]) {
            k += 1;
        }
        if k > 0 && k < n {
            steps.rotate_left(k);
        }
    }

    let mut prev = start;
    let mut prev_cell = start_cell;
    let mut first_approach: Option<PatrolPoint> = None;
    // ORDER-OK: lookup only.
    let mut looked_into: HashSet<usize> = HashSet::new();
    let mut i = 0;
    while i < steps.len() {
        let mut j = i;
        while j + 1 < steps.len() && continues(geo, &steps[j], &steps[j + 1]) {
            j += 1;
        }
        let (approach, middle, exit, narrow) =
            run_points(graph, geo, rooms, &steps, i, j, wall, log);
        if narrow {
            doorways += 1;
        }
        if let Some(pv) = prev {
            // Only the patrol and the explore look into rooms, a walk to somewhere doesn't.
            let mut why: Option<String> = None;
            let revisit = i > 0
                && if closed || look_in {
                    let (r, w) = looks_in(
                        graph,
                        rooms,
                        &mut looked_into,
                        &steps[i - 1],
                        &steps[i],
                        &pv,
                        &approach,
                        o.look_in_room_meters,
                        look_in && !closed,
                    );
                    why = Some(w);
                    r
                } else {
                    steps[i - 1].key == steps[i].key
                };
            if let Some(&room) = rooms.room_of.get(&steps[i].from) {
                cross_room(
                    &mut pts,
                    graph,
                    geo,
                    rooms,
                    room,
                    &pv,
                    prev_cell,
                    &approach,
                    steps[i].from,
                    revisit,
                    wall,
                    why.as_deref(),
                    log,
                );
            }
        } else {
            first_approach = Some(approach);
        }
        append(&mut pts, approach);
        for m in middle {
            append(&mut pts, m);
        }
        append(&mut pts, exit);
        prev = Some(exit);
        prev_cell = steps[j].to;
        i = j + 1;
    }

    if let (true, Some(fa), Some(pv)) = (closed, first_approach, prev) {
        let n = steps.len();
        let (revisit, why) = looks_in(
            graph,
            rooms,
            &mut looked_into,
            &steps[n - 1],
            &steps[0],
            &pv,
            &fa,
            o.look_in_room_meters,
            false,
        );
        if let Some(&room) = rooms.room_of.get(&steps[0].from) {
            cross_room(
                &mut pts,
                graph,
                geo,
                rooms,
                room,
                &pv,
                prev_cell,
                &fa,
                steps[0].from,
                revisit,
                wall,
                Some(&why),
                log,
            );
        }
    }
    if !closed {
        if let (Some(d), Some(pv), Some(&rd)) = (dest, prev, rooms.room_of.get(&dest_cell)) {
            cross_room(
                &mut pts, graph, geo, rooms, rd, &pv, prev_cell, &d, dest_cell, false, wall, None,
                log,
            );
        }
    }

    drop_collinear(&mut pts, closed);
    keep_legs_off_walls(geo, &mut pts, closed, wall, log);
    // A point laid inside something the cells place goes out of it, or goes, before the legs are
    // walked round.
    keep_points_out_of_objects(geo, &mut pts, closed, wall, Some(graph), Some(rooms), log);
    walk_round_objects_of(geo, &mut pts, closed, start.as_ref(), dest.as_ref(), log);
    (pts, doorways)
}

/// Walks round what the cells place every leg of `pts` that goes through it, the closing leg of a
/// loop too (`WalkRoundObjectsOf`). A walk that ends has its start and destination walked round as
/// well, then left off again. The corners put in are noted as object-round.
pub(crate) fn walk_round_objects_of(
    geo: &DungeonGeometry,
    pts: &mut Vec<PatrolPoint>,
    closed: bool,
    start: Option<&PatrolPoint>,
    dest: Option<&PatrolPoint>,
    log: &mut PatrolLog,
) {
    if geo.placed_count() == 0 {
        return;
    }
    // ORDER-OK: lookup only.
    let laid: HashSet<u32> = pts.iter().map(|p| p.id).collect();
    if closed {
        if pts.len() < 2 {
            return;
        }
        pts.push(pts[0]);
        walk_round_holes(pts, geo, true, None, log);
        pts.pop();
    } else {
        let mut walk: Vec<PatrolPoint> = Vec::with_capacity(pts.len() + 2);
        walk.extend(start.copied());
        walk.extend_from_slice(pts);
        walk.extend(dest.copied());
        if walk.len() < 2 || walk_round_holes(&mut walk, geo, true, None, log) == 0 {
            return;
        }
        // The walk round keeps the first and the last point, so the ends come off as they went on.
        let from = usize::from(start.is_some());
        let to = walk.len() - usize::from(dest.is_some());
        pts.clear();
        pts.extend_from_slice(&walk[from..to]);
    }
    for p in pts.iter() {
        if !laid.contains(&p.id) {
            log.tag(*p, "object-round");
        }
    }
}

/// Moves each point laid inside something the cells place out of it, to the wall distance and at
/// most 4.5 m, or drops it where no push gets out (`KeepPointsOutOfObjects`). A loop keeps at
/// least three points. With `graph` the push stays on the floor of the point's room, or of its
/// cell and the cells next to it. Returns how many points were moved or dropped.
pub(crate) fn keep_points_out_of_objects(
    geo: &DungeonGeometry,
    pts: &mut Vec<PatrolPoint>,
    closed: bool,
    wall: f64,
    graph: Option<&Graph>,
    rooms: Option<&DungeonRooms>,
    log: &mut PatrolLog,
) -> i32 {
    if geo.placed_count() == 0 {
        return 0;
    }
    let mut changed = 0;
    let mut i = 0;
    while i < pts.len() {
        let p = pts[i];
        let (mut x, mut y) = (p.x, p.y);
        let Some(h) = geo.try_floor_height(x, y, p.z, HOLE_START_BAND) else {
            i += 1;
            continue;
        };
        if !geo.inside_placed(x, y, h) {
            i += 1;
            continue;
        }
        changed += 1;
        let mut cells: Option<Cow<'_, [u32]>> = None;
        if let Some(graph) = graph {
            let cell = cell_at(graph, Some(geo), &p);
            if let Some(rooms) = rooms.filter(|r| r.room_of.contains_key(&cell)) {
                cells = Some(room_cells(rooms, cell));
            } else if let Some(node) = graph.get(&cell) {
                let mut list = node.neighbors.clone();
                list.push(cell);
                cells = Some(Cow::Owned(list));
            }
        }
        geo.push_clear(&mut x, &mut y, h, wall, OBJECT_PUSH_MAX, cells.as_deref());
        if !geo.inside_placed(x, y, h) && geo.on_walkable_floor(x, y, h) {
            pts[i].x = x;
            pts[i].y = y;
            log.note_why(&p, "out-of-object");
            i += 1;
            continue;
        }
        if closed && pts.len() <= 3 {
            i += 1;
            continue;
        }
        pts.remove(i);
    }
    changed
}

/// Walks each leg and, where it passes a wall closer than 0.6 m, puts in a corner: the leg's
/// tightest spot pushed off the wall, or the centre of an opening near it, kept only when both new
/// legs are clearer (`KeepLegsOffWalls`). A jog round two corners gets two.
pub(crate) fn keep_legs_off_walls(
    geo: &DungeonGeometry,
    pts: &mut Vec<PatrolPoint>,
    closed: bool,
    wall: f64,
    log: &mut PatrolLog,
) {
    let mut budget = i64::try_from(pts.len() / 2 + 8).unwrap_or(i64::MAX);
    let mut per_leg = 0;
    let mut i = 0;
    loop {
        let limit = if closed {
            pts.len()
        } else {
            pts.len().saturating_sub(1)
        };
        if i >= limit || pts.len() < 2 {
            break;
        }
        let a = pts[i];
        let b = pts[(i + 1) % pts.len()];
        let (least, wx, wy, wz) = leg_least(geo, &a, &b, wall);
        let target = LEG_MIN_CLEARANCE
            .min(wall)
            .min(point_clearance(geo, &a, wall).min(point_clearance(geo, &b, wall)));
        if least >= target - 0.05 || budget <= 0 || per_leg >= 3 {
            i += 1;
            per_leg = 0;
            continue;
        }

        // The corner leaving both new legs clearest, if that is clearly better.
        if let Some((best, _)) = best_corner(geo, &a, &b, wx, wy, wz, least + 0.1, wall, log) {
            let best = log.tag(best, "leg-corner");
            pts.insert(i + 1, best);
            budget -= 1;
            per_leg += 1;
            continue;
        }
        // No one corner does it: a first corner the walk reaches clear, then the best for the rest.
        let mut two = false;
        for first in corner_candidates(geo, wx, wy, wz, wall, log) {
            if leg_least(geo, &a, &first, wall).0 < target - 0.05 || turns_back(&a, &first, &b) {
                continue;
            }
            let (rest, rx, ry, rz) = leg_least(geo, &first, &b, wall);
            let Some((second, m2)) = best_corner(
                geo,
                &first,
                &b,
                rx,
                ry,
                rz,
                rest.max(least) + 0.1,
                wall,
                log,
            ) else {
                continue;
            };
            if m2 <= least + 0.1 {
                continue;
            }
            let first = log.tag(first, "leg-corner");
            let second = log.tag(second, "leg-corner");
            pts.insert(i + 1, first);
            pts.insert(i + 2, second);
            budget -= 2;
            per_leg += 2;
            two = true;
            break;
        }
        if two {
            continue;
        }
        i += 1;
        per_leg = 0;
    }
}

/// The corners to try for a leg whose tightest spot is `(wx, wy, wz)`: that spot pushed off the
/// wall, then the centres of the openings near it (`CornerCandidates`).
fn corner_candidates(
    geo: &DungeonGeometry,
    wx: f64,
    wy: f64,
    wz: f64,
    wall: f64,
    log: &mut PatrolLog,
) -> Vec<PatrolPoint> {
    let (mut cx, mut cy) = (wx, wy);
    geo.push_clear(&mut cx, &mut cy, wz, wall, LEG_CORNER_PUSH_MAX, None);
    let mut list = vec![log.point(cx, cy, wz, false)];
    let near: Vec<(f64, f64, f64)> = geo
        .doorways_near(wx, wy, wz, LEG_CORNER_SEARCH, 2.0)
        .map(|d| (d.x, d.y, d.z))
        .collect();
    for (x, y, z) in near {
        list.push(log.point(x, y, z, false));
    }
    list
}

/// The candidate leaving both legs `a`-corner-`b` clearest, if better than `must_beat`, with
/// that clearance (`BestCorner`).
#[allow(clippy::too_many_arguments)]
fn best_corner(
    geo: &DungeonGeometry,
    a: &PatrolPoint,
    b: &PatrolPoint,
    wx: f64,
    wy: f64,
    wz: f64,
    must_beat: f64,
    wall: f64,
    log: &mut PatrolLog,
) -> Option<(PatrolPoint, f64)> {
    let mut best = None;
    let mut best_min = must_beat;
    for corner in corner_candidates(geo, wx, wy, wz, wall, log) {
        if point_clearance(geo, &corner, wall) <= must_beat || turns_back(a, &corner, b) {
            continue;
        }
        let m = leg_least(geo, a, &corner, wall)
            .0
            .min(leg_least(geo, &corner, b, wall).0);
        if m > best_min {
            best_min = m;
            best = Some(corner);
        }
    }
    best.map(|c| (c, best_min))
}

/// A corner that sends the walk back more than 120 degrees (`TurnsBack`).
fn turns_back(a: &PatrolPoint, corner: &PatrolPoint, b: &PatrolPoint) -> bool {
    let (ux, uy, vx, vy) = (
        corner.x - a.x,
        corner.y - a.y,
        b.x - corner.x,
        b.y - corner.y,
    );
    let (lu, lv) = ((ux * ux + uy * uy).sqrt(), (vx * vx + vy * vy).sqrt());
    if lu < 1e-12 || lv < 1e-12 {
        return false;
    }
    (ux * vx + uy * vy) / (lu * lv) < cos(120.0 * std::f64::consts::PI / 180.0)
}

/// The leg's least clearance and where it is (`LegLeast`).
pub(crate) fn leg_least(
    geo: &DungeonGeometry,
    a: &PatrolPoint,
    b: &PatrolPoint,
    wall: f64,
) -> (f64, f64, f64, f64) {
    geo.leg_clearance(a.x, a.y, a.z, b.x, b.y, b.z, wall, LEG_END_SKIP)
}

/// The point's own clearance (`PointClearance`).
fn point_clearance(geo: &DungeonGeometry, p: &PatrolPoint, wall: f64) -> f64 {
    geo.clearance_memo(p.x, p.y, p.z, wall + 0.5)
}

/// Whether the walk looks into the room between `in_step` and `out_step`, and why (`LooksIn`). A
/// big room left close to where it was entered is looked into, and any room left by the opening
/// it was entered by when it is big or one cell, or with `enter_dead_ends` whatever its size. Once
/// per room a lap.
#[allow(clippy::too_many_arguments)]
fn looks_in(
    graph: &Graph,
    rooms: &DungeonRooms,
    // ORDER-OK: lookup only.
    looked_into: &mut HashSet<usize>,
    in_step: &Step,
    out_step: &Step,
    entered: &PatrolPoint,
    leaving: &PatrolPoint,
    look_in_meters: f64,
    enter_dead_ends: bool,
) -> (bool, String) {
    let Some(&r) = rooms.room_of.get(&out_step.from) else {
        return (false, "cross".to_owned());
    };
    let spread = room_spread_meters(graph, &rooms.cells[r]);
    let big = spread >= look_in_meters;
    let same_door = in_step.key == out_step.key;
    let skirt = point_meters(entered, leaving);
    let one = rooms.cells[r].len() == 1;
    let look =
        (same_door && (big || one || enter_dead_ends)) || (big && skirt < LOOK_IN_MAX_SKIRT_METERS);
    let first = look && looked_into.insert(r);
    let what = if same_door && (big || one) {
        if big {
            "same-doorway,big".to_owned()
        } else {
            "same-doorway,1-cell".to_owned()
        }
    } else {
        format!("big,skirt{}m", fixed(skirt, 1))
    };
    let why = if !look {
        if same_door {
            "cross(same-doorway,small)".to_owned()
        } else {
            format!(
                "cross({}other-doorway)",
                if big { "big," } else { "small," }
            )
        }
    } else if first {
        format!("look-in({what},spread{}m)", fixed(spread, 0))
    } else {
        "cross(already-looked-in)".to_owned()
    };
    (first, why)
}

/// The diagonal of the box round a room's cell origins (`RoomSpreadMeters`): 0 for the pieces of
/// one junction, 28 m for a three by three room of 10 m cells. It is measured in nav units as
/// the original measures it.
#[must_use]
pub fn room_spread_meters(graph: &Graph, cells: &[u32]) -> f64 {
    let (mut min_n, mut max_n, mut min_e, mut max_e) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
    for c in cells {
        let Some(n) = graph.get(c) else {
            continue;
        };
        let (ns, ew) = nav_units(n);
        min_n = min_n.min(ns);
        max_n = max_n.max(ns);
        min_e = min_e.min(ew);
        max_e = max_e.max(ew);
    }
    if min_n > max_n {
        return 0.0;
    }
    (sq(max_n - min_n) + sq(max_e - min_e)).sqrt() * 240.0
}

/// Step `b` continues the run of step `a`: a different opening within 8 m and 2 m of height,
/// facing no more than about 90 degrees off (`Continues`).
fn continues(geo: &DungeonGeometry, a: &Step, b: &Step) -> bool {
    if a.key == b.key {
        return false;
    }
    let (Some(da), Some(db)) = (
        geo.try_get_doorway(a.from, a.to),
        geo.try_get_doorway(b.from, b.to),
    ) else {
        return false;
    };
    let (dx, dy) = (da.x - db.x, da.y - db.y);
    if dx * dx + dy * dy >= RUN_GAP_METERS * RUN_GAP_METERS || (da.z - db.z).abs() >= 2.0 {
        return false;
    }
    let (ax, ay) = da.normal_from(a.from);
    let (bx, by) = db.normal_from(b.from);
    ax * bx + ay * by > -RIGHT_ANGLE_SLACK
}

/// The approach point before `steps[i]`, the exit point after `steps[j]`, the openings' centres
/// between them when the run turns more than 25 degrees, and whether any opening is narrow
/// (`RunPoints`).
#[allow(clippy::too_many_arguments)]
fn run_points(
    graph: &Graph,
    geo: &DungeonGeometry,
    rooms: &DungeonRooms,
    steps: &[Step],
    i: usize,
    j: usize,
    wall: f64,
    log: &mut PatrolLog,
) -> (PatrolPoint, Vec<PatrolPoint>, PatrolPoint, bool) {
    let mut middle = Vec::new();
    if i == j {
        let (s, _) = (steps[i], ());
        let (known, mut approach, mut exit, narrow) =
            doorway_points(graph, geo, rooms, s.from, s.to, wall, log);
        let narrow = known && narrow;
        out_of_placed(geo, rooms, &mut approach, s.from, s.from, s.to);
        out_of_placed(geo, rooms, &mut exit, s.to, s.from, s.to);
        return (approach, middle, exit, narrow);
    }
    let (si, sj) = (steps[i], steps[j]);
    let (_, mut approach, _, n0) = doorway_points(graph, geo, rooms, si.from, si.to, wall, log);
    let (_, _, mut exit, n1) = doorway_points(graph, geo, rooms, sj.from, sj.to, wall, log);
    out_of_placed(geo, rooms, &mut approach, si.from, si.from, si.to);
    out_of_placed(geo, rooms, &mut exit, sj.to, sj.from, sj.to);
    let mut narrow = n0 || n1;
    let mut doors: Vec<(Doorway, u32, usize)> = Vec::new();
    for (k, s) in steps.iter().enumerate().take(j + 1).skip(i) {
        let Some(d) = geo.try_get_doorway(s.from, s.to) else {
            continue;
        };
        doors.push((*d, s.from, k));
        narrow |= !d.is_wide();
    }
    let mut turns = false;
    let mut k = 1;
    while k < doors.len() && !turns {
        let (ax, ay) = doors[k - 1].0.normal_from(doors[k - 1].1);
        let (bx, by) = doors[k].0.normal_from(doors[k].1);
        turns = ax * bx + ay * by < cos(25.0 * std::f64::consts::PI / 180.0);
        k += 1;
    }
    if turns {
        // The openings' centres, and between two of them the way through the room they share.
        let mut prev_m: Option<PatrolPoint> = None;
        let mut prev_step: Option<usize> = None;
        for &(d, _, k) in &doors {
            let m = tagged(log, d.x, d.y, d.z, !d.is_wide(), "run-opening");
            let m = log.note(
                m,
                steps[k].from,
                steps[k].from,
                steps[k].to,
                Some("doorway-run"),
            );
            if let (Some(pm), Some(ps)) = (prev_m, prev_step) {
                if k == ps + 1 {
                    let ra = rooms.room_of.get(&steps[ps].to);
                    let rb = rooms.room_of.get(&steps[k].from);
                    if let (Some(&ra), Some(&rb)) = (ra, rb) {
                        if ra == rb {
                            pull_through(
                                &mut middle,
                                graph,
                                geo,
                                rooms,
                                &rooms.cells[ra],
                                &pm,
                                steps[ps].to,
                                &m,
                                steps[k].from,
                                wall,
                                log,
                            );
                        }
                    }
                }
            }
            append(&mut middle, m);
            prev_m = Some(m);
            prev_step = Some(k);
        }
    }
    if narrow {
        approach.doorway = true;
        exit.doorway = true;
    }
    (approach, middle, exit, narrow)
}

/// A doorway point inside something placed slides along the opening's normal, nearest first, to
/// where it is on the room's floor and in nothing, else onto the opening's centre (`OutOfPlaced`).
/// A point of no known opening goes to the floor under it, else the nearest spot round it.
fn out_of_placed(
    geo: &DungeonGeometry,
    rooms: &DungeonRooms,
    p: &mut PatrolPoint,
    cell: u32,
    a: u32,
    b: u32,
) {
    if geo.placed_count() == 0 {
        return;
    }
    let (mut x, mut y, mut z) = (p.x, p.y, p.z);
    if !inside_placed_at(geo, x, y, z) {
        return;
    }
    let Some(d) = geo.try_get_doorway(a, b) else {
        if let Some(fh) = geo
            .try_floor_height(x, y, z, FALLBACK_FLOOR_BAND)
            .filter(|fh| (fh - z).abs() > 1.0)
        {
            z = fh;
            if !geo.inside_placed(x, y, fh) {
                p.z = fh;
                return;
            }
        }
        if nearest_out_of_placed(geo, &mut x, &mut y, z, OUT_OF_PLACED_SLIDE, None) {
            p.x = x;
            p.y = y;
            p.z = z;
        }
        return;
    };
    // Along the normal, on the point's own side of the opening, no nearer to it than half a metre.
    let (nx, ny) = d.normal_from(a);
    let side = if (x - d.x) * nx + (y - d.y) * ny < 0.0 {
        -1.0
    } else {
        1.0
    };
    let cells = room_cells(rooms, cell);
    let mut s = OUT_OF_PLACED_STEP;
    while s <= OUT_OF_PLACED_SLIDE + 1e-9 {
        for sign in [1.0, -1.0] {
            let (qx, qy) = (x + nx * s * sign, y + ny * s * sign);
            if ((qx - d.x) * nx + (qy - d.y) * ny) * side < OUT_OF_PLACED_NEAREST {
                continue;
            }
            if !geo.on_floor_of_any(&cells, qx, qy, z) || inside_placed_at(geo, qx, qy, z) {
                continue;
            }
            if geo.clearance_memo(qx, qy, z, 0.6) <= 0.05 {
                continue;
            }
            p.x = qx;
            p.y = qy;
            return;
        }
        s += OUT_OF_PLACED_STEP;
    }
    if inside_placed_at(geo, d.x, d.y, d.z) {
        return;
    }
    p.x = d.x;
    p.y = d.y;
    p.z = d.z;
}

/// Inside something placed, for a walker on the floor at or within a metre of `z`
/// (`InsidePlacedAt`).
#[must_use]
pub fn inside_placed_at(geo: &DungeonGeometry, x: f64, y: f64, z: f64) -> bool {
    geo.inside_placed(x, y, geo.try_floor_height(x, y, z, 1.0).unwrap_or(z))
}

/// Moves `(x, y)`, inside something placed, to the nearest spot round it on the floor (of `cells`
/// when given), in nothing and not against a wall: rings 0.25 m apart out to `max_r`, 16 ways, on
/// a ring the clearest (`NearestOutOfPlaced`). False, the point left, when there is none.
pub fn nearest_out_of_placed(
    geo: &DungeonGeometry,
    x: &mut f64,
    y: &mut f64,
    z: f64,
    max_r: f64,
    cells: Option<&[u32]>,
) -> bool {
    let mut r = OUT_OF_PLACED_STEP;
    while r <= max_r + 1e-9 {
        let (mut best_c, mut bx, mut by) = (0.05, 0.0, 0.0);
        for k in 0..16 {
            let a = f64::from(k) * std::f64::consts::PI / 8.0;
            let (qx, qy) = (*x + cos(a) * r, *y + sin(a) * r);
            let on = cells.map_or_else(
                || geo.on_walkable_floor(qx, qy, z),
                |c| geo.on_floor_of_any(c, qx, qy, z),
            );
            if !on || inside_placed_at(geo, qx, qy, z) {
                continue;
            }
            let h = geo.try_floor_height(qx, qy, z, 1.0).unwrap_or(z);
            let c = geo.clearance_memo(qx, qy, h, 1.0);
            if c > best_c {
                best_c = c;
                bx = qx;
                by = qy;
            }
        }
        if best_c > 0.05 {
            *x = bx;
            *y = by;
            return true;
        }
        r += OUT_OF_PLACED_STEP;
    }
    false
}

// ── Doorway points ──────────────────────────────────────────────────────────────────────────

/// The approach point in `a`, centred in front of the opening, and the exit point in `b`,
/// centred beyond it, for stepping from `a` into `b` (`DoorwayPoints`). The first value is whether
/// the opening is known, the last whether it is narrow. An unknown opening falls back to the old
/// points 30% and 50% of the way between the cells.
fn doorway_points(
    graph: &Graph,
    geo: &DungeonGeometry,
    rooms: &DungeonRooms,
    a: u32,
    b: u32,
    wall: f64,
    log: &mut PatrolLog,
) -> (bool, PatrolPoint, PatrolPoint, bool) {
    if let Some(d) = geo.try_get_doorway(a, b) {
        let d = *d;
        let (nx, ny) = d.normal_from(a);
        let narrow = !d.is_wide();
        let p = doorway_point(geo, rooms, a, &d, -nx, -ny, narrow, wall, log);
        let p = log.tag(p, "approach");
        let approach = log.note(p, a, a, b, Some("doorway"));
        let q = doorway_point(geo, rooms, b, &d, nx, ny, narrow, wall, log);
        let q = log.tag(q, "exit");
        let exit = log.note(q, b, a, b, Some("doorway"));
        return (true, approach, exit, narrow);
    }
    let (Some(na), Some(nb)) = (graph.get(&a), graph.get(&b)) else {
        let p = log.point(0.0, 0.0, 0.0, false);
        let q = log.point(0.0, 0.0, 0.0, false);
        return (false, p, q, false);
    };
    let (dy, dx) = (nb.y - na.y, nb.x - na.x);
    let dz = f64::from(nb.z - na.z);
    let az = f64::from(na.z);
    let mut approach = tagged(
        log,
        na.x + dx * 0.3,
        na.y + dy * 0.3,
        az + dz * 0.3,
        false,
        "cell-fallback",
    );
    let mut exit = tagged(
        log,
        na.x + dx * 0.5,
        na.y + dy * 0.5,
        az + dz * 0.5,
        false,
        "cell-fallback",
    );
    log.note(approach, a, a, b, Some("doorway(no-opening)"));
    log.note(exit, 0, a, b, Some("doorway(no-opening)"));
    let cells = room_cells(rooms, a);
    push_off_walls(geo, &mut approach, Some(&cells), CORNER_PUSH_MAX, wall);
    // On the line between the two rooms.
    push_off_walls(geo, &mut exit, None, CORNER_PUSH_MAX, wall);
    (false, approach, exit, false)
}

/// The doorway point on `cell`'s side of the opening, on its centre line at the longest standoff
/// that is on the room's floor and keeps the wall distance, else the clearest pushed off the walls
/// (`DoorwayPoint`).
#[allow(clippy::too_many_arguments)]
fn doorway_point(
    geo: &DungeonGeometry,
    rooms: &DungeonRooms,
    cell: u32,
    d: &Doorway,
    dir_x: f64,
    dir_y: f64,
    narrow: bool,
    wall: f64,
    log: &mut PatrolLog,
) -> PatrolPoint {
    let cells = room_cells(rooms, cell);
    let (s, clearance) = pick_standoff(geo, &cells, d, dir_x, dir_y, wall);
    let mut p = log.point(d.x + dir_x * s, d.y + dir_y * s, d.z, narrow);
    if clearance < wall {
        push_off_walls(geo, &mut p, Some(&cells), DOORWAY_PUSH_MAX, wall);
    }
    p
}

/// The cells of `cell`'s room, or the cell alone (`RoomCells`).
pub(crate) fn room_cells(rooms: &DungeonRooms, cell: u32) -> Cow<'_, [u32]> {
    rooms.room_of.get(&cell).map_or_else(
        || Cow::Owned(vec![cell]),
        |&r| Cow::Borrowed(&rooms.cells[r][..]),
    )
}

/// The longest standoff whose point is on the floor of the room with the wall distance, else the
/// one of most clearance, the longer of near ties, else the shortest, with its clearance
/// (`PickStandoff`).
#[must_use]
pub fn pick_standoff(
    geo: &DungeonGeometry,
    cells: &[u32],
    d: &Doorway,
    dir_x: f64,
    dir_y: f64,
    wall: f64,
) -> (f64, f64) {
    let mut best_s = -1.0;
    let mut clearance = 0.0;
    let mut s = DOORWAY_STANDOFF_LONGEST;
    while s >= DOORWAY_STANDOFF_SHORTEST - 1e-9 {
        let (px, py) = (d.x + dir_x * s, d.y + dir_y * s);
        if geo.on_floor_of_any(cells, px, py, d.z) {
            let c = geo.clearance_memo(px, py, d.z, wall + 0.5);
            if c >= wall {
                return (s, c);
            }
            if best_s < 0.0 || c > clearance + 0.05 {
                best_s = s;
                clearance = c;
            }
        }
        s -= DOORWAY_STANDOFF_STEP;
    }
    (
        if best_s > 0.0 {
            best_s
        } else {
            DOORWAY_STANDOFF_SHORTEST
        },
        clearance,
    )
}

/// Moves a point to `wall` from walls and floor edges, at most `max_move`, staying on the floor of
/// `cells` when given (`PushOffWalls`).
pub(crate) fn push_off_walls(
    geo: &DungeonGeometry,
    p: &mut PatrolPoint,
    cells: Option<&[u32]>,
    max_move: f64,
    wall: f64,
) {
    let (mut x, mut y) = (p.x, p.y);
    geo.push_clear(&mut x, &mut y, p.z, wall, max_move, cells);
    p.x = x;
    p.y = y;
}

// ── Crossing a room ─────────────────────────────────────────────────────────────────────────

/// Adds the points for walking from `from` to `to` inside one room, neither end included
/// (`CrossRoom`): none when the straight line is clear, else the room's cells string-pulled. A
/// revisit first goes to the room's middle.
#[allow(clippy::too_many_arguments)]
fn cross_room(
    pts: &mut Vec<PatrolPoint>,
    graph: &Graph,
    geo: &DungeonGeometry,
    rooms: &DungeonRooms,
    room: usize,
    from: &PatrolPoint,
    from_cell: u32,
    to: &PatrolPoint,
    to_cell: u32,
    revisit: bool,
    wall: f64,
    why: Option<&str>,
    log: &mut PatrolLog,
) {
    let cells = &rooms.cells[room];
    if revisit {
        if let Some((mid, mid_cell)) = room_middle(graph, geo, cells, wall, log) {
            let before = pts.len();
            let mid = log.note(mid, mid_cell, 0, 0, None);
            pull_through(
                pts, graph, geo, rooms, cells, from, from_cell, &mid, mid_cell, wall, log,
            );
            append(pts, mid);
            if let Some(s) = log.scan_middles.as_mut() {
                s.push(mid);
            }
            pull_through(
                pts, graph, geo, rooms, cells, &mid, mid_cell, to, to_cell, wall, log,
            );
            log.note_crossing(pts, before, room, why.unwrap_or("look-in"));
            return;
        }
    }
    let start = pts.len();
    pull_through(
        pts, graph, geo, rooms, cells, from, from_cell, to, to_cell, wall, log,
    );
    log.note_crossing(pts, start, room, why.unwrap_or("cross"));
}

/// The legs across a room keep the wall distance either side where the room allows: the straight
/// line, else the room's cells string-pulled with every leg that clear, else as before at 0.5 m
/// (`PullThrough`).
#[allow(clippy::too_many_arguments)]
fn pull_through(
    pts: &mut Vec<PatrolPoint>,
    graph: &Graph,
    geo: &DungeonGeometry,
    rooms: &DungeonRooms,
    cells: &[u32],
    from: &PatrolPoint,
    from_cell: u32,
    to: &PatrolPoint,
    to_cell: u32,
    wall: f64,
    log: &mut PatrolLog,
) {
    if clear(geo, cells, from, to, wall) {
        return;
    }
    // Through the room's own cells: the openings between them, or cell-origin midpoints, pushed
    // off the walls like every other point.
    let cell_path = cell_bfs(graph, rooms, from_cell, to_cell);
    let mut corners = Vec::new();
    for w in cell_path.windows(2) {
        let (a, b) = (w[0], w[1]);
        let corner = if let Some(d) = geo.try_get_doorway(a, b) {
            let c = tagged(log, d.x, d.y, d.z, false, "pull-opening");
            log.note(c, a, a, b, None)
        } else {
            let (Some(na), Some(nb)) = (graph.get(&a), graph.get(&b)) else {
                continue;
            };
            let c = tagged(
                log,
                (na.x + nb.x) * 0.5,
                (na.y + nb.y) * 0.5,
                f64::from(na.z + nb.z) * 0.5,
                false,
                "pull-midpoint",
            );
            log.note(c, a, a, b, None)
        };
        let mut corner = corner;
        push_off_walls(geo, &mut corner, Some(cells), CORNER_PUSH_MAX, wall);
        corners.push(corner);
    }
    corners.push(*to);

    let mut strict = Vec::new();
    if string_pull(&mut strict, geo, cells, from, &corners, wall) {
        for p in strict {
            append(pts, p);
        }
        return;
    }
    let loosest = CROSSING_CLEARANCE.min(wall);
    if clear(geo, cells, from, to, loosest) {
        return;
    }
    let mut loose = Vec::new();
    string_pull(&mut loose, geo, cells, from, &corners, loosest);
    for p in loose {
        append(pts, p);
    }
}

/// From the anchor the farthest corner in a clear straight line, and on, the last corner, the
/// end, left out (`StringPull`). True when every leg is clear.
fn string_pull(
    out: &mut Vec<PatrolPoint>,
    geo: &DungeonGeometry,
    cells: &[u32],
    from: &PatrolPoint,
    corners: &[PatrolPoint],
    clearance: f64,
) -> bool {
    let to = corners[corners.len() - 1];
    if clear(geo, cells, from, &to, clearance) {
        return true;
    }
    let mut anchor = *from;
    let mut at = 0;
    let mut all_clear = true;
    let mut guard = corners.len() + 2;
    while at < corners.len() - 1 {
        if guard == 0 {
            break;
        }
        guard -= 1;
        let mut pick = None;
        for k in (at..corners.len()).rev() {
            if clear(geo, cells, &anchor, &corners[k], clearance) {
                pick = Some(k);
                break;
            }
        }
        // Always move on at least one corner.
        let pick = pick.unwrap_or_else(|| {
            all_clear = false;
            at
        });
        if pick == corners.len() - 1 {
            return all_clear;
        }
        out.push(corners[pick]);
        anchor = corners[pick];
        at = pick + 1;
        if clear(geo, cells, &anchor, &to, clearance) {
            return all_clear;
        }
    }
    all_clear && clear(geo, cells, &anchor, &to, clearance)
}

fn clear(geo: &DungeonGeometry, cells: &[u32], a: &PatrolPoint, b: &PatrolPoint, c: f64) -> bool {
    geo.segment_clear(cells, a.x, a.y, a.z, b.x, b.y, b.z, c)
}

/// The fewest cells from `from` to `to` inside one room, both included, or the two alone when
/// there is no way (`CellBfs`).
fn cell_bfs(graph: &Graph, rooms: &DungeonRooms, from: u32, to: u32) -> Vec<u32> {
    if from == to {
        return vec![from];
    }
    let room = rooms.room_of.get(&from).copied();
    // ORDER-OK: lookup only.
    let mut prev: HashMap<u32, u32> = HashMap::new();
    // ORDER-OK: lookup only.
    let mut seen: HashSet<u32> = HashSet::from([from]);
    let mut q = VecDeque::from([from]);
    while let Some(c) = q.pop_front() {
        if c == to {
            return rebuild_path(&prev, from, to);
        }
        let Some(n) = graph.get(&c) else {
            continue;
        };
        for &nb in &n.neighbors {
            if rooms.room_of.get(&nb).copied() != room || room.is_none() {
                continue;
            }
            if !seen.insert(nb) {
                continue;
            }
            prev.insert(nb, c);
            q.push_back(nb);
        }
    }
    vec![from, to]
}

/// The point a patrol visits to look into a room, with its cell (`RoomMiddle`): the middle of the
/// cell origins when that is on the floor, else the cell origin nearest it, pushed off the walls.
/// `None` when it is still inside something the cells place.
pub fn room_middle(
    graph: &Graph,
    geo: &DungeonGeometry,
    cells: &[u32],
    wall: f64,
    log: &mut PatrolLog,
) -> Option<(PatrolPoint, u32)> {
    let (mut sx, mut sy, mut sz) = (0.0, 0.0, 0.0);
    // The middle in the original's world metres too, for the cell nearest it.
    let (mut wx, mut wy) = (0.0, 0.0);
    let mut n = 0u32;
    for c in cells {
        let Some(node) = graph.get(c) else {
            continue;
        };
        sx += node.x;
        sy += node.y;
        sz += f64::from(node.z);
        let (x, y) = nav_world(node);
        wx += x;
        wy += y;
        n += 1;
    }
    if n == 0 {
        return None;
    }
    let nf = f64::from(n);
    sx /= nf;
    sy /= nf;
    sz /= nf;
    wx /= nf;
    wy /= nf;
    let mut best = f64::MAX;
    let mut nearest = None;
    for c in cells {
        let Some(node) = graph.get(c) else {
            continue;
        };
        let (x, y) = nav_world(node);
        let d = sq(x - wx) + sq(y - wy);
        if d < best {
            best = d;
            nearest = Some(node);
        }
    }
    let nearest = nearest?;
    let mid_cell = nearest.cell;
    let on_middle = geo.on_cell_floor(nearest.cell, sx, sy, sz)
        || (geo.on_floor_of_any(cells, sx, sy, sz) && !geo.has_floor(nearest.cell));
    let mut mid = if on_middle {
        tagged(log, sx, sy, sz, false, "room-middle")
    } else {
        tagged(
            log,
            nearest.x,
            nearest.y,
            f64::from(nearest.z),
            false,
            "room-middle-cell",
        )
    };
    // A one-cell dead end's origin is inside its end cap, a big room's middle can be a pillar.
    push_off_walls(geo, &mut mid, Some(cells), MIDDLE_PUSH_MAX, wall);
    if geo.inside_placed(mid.x, mid.y, mid.z) {
        return None;
    }
    Some((mid, mid_cell))
}

/// One line per patrol point and the main route and summary lines, from the build's log
/// (`DescribePatrol`). Each point line gives its index, position, cell, room and its size, the
/// rule that laid it, the opening of a doorway point and why. Rooms are made as the build made
/// them. The lines carry no prefix.
#[must_use]
pub fn describe_patrol(
    route: &LaidRoute,
    graph: &Graph,
    geo: Option<&DungeonGeometry>,
    hazards: Hazards<'_>,
    log: &PatrolLog,
    tiny_max_cells: usize,
) -> Vec<String> {
    let mut lines = Vec::new();
    let rooms = geo.map(|g| build_rooms(graph, g, hazards, true));
    let (mut tiny, mut tiny_entered, mut tiny_looked) = (0, 0, 0);
    let mut tiny_rooms: BTreeMap<i64, (usize, i32, i32)> = BTreeMap::new();
    for (i, p) in route.points.iter().enumerate() {
        let info = log.info(p);
        let cell = match info {
            Some(inf) if inf.cell != 0 => inf.cell,
            _ => cell_at(graph, geo, p),
        };
        let room: i64 = rooms
            .as_ref()
            .and_then(|r| r.room_of.get(&cell))
            .map_or(-1, |&r| i64::try_from(r).unwrap_or(-1));
        let size = match (&rooms, usize::try_from(room)) {
            (Some(r), Ok(ri)) => r.cells[ri].len(),
            _ => 0,
        };
        let kind = info
            .map(|i| i.kind.as_str())
            .filter(|k| !k.is_empty())
            .unwrap_or("unlogged");
        let why = info.map_or("", |i| i.why.as_str());
        let mut open = String::new();
        if let Some(inf) = info.filter(|i| i.open_from != 0) {
            let w = geo
                .and_then(|g| g.try_get_doorway(inf.open_from, inf.open_to))
                .map_or_else(String::new, |d| {
                    format!(
                        "{}{}m",
                        if d.is_wide() { " wide " } else { " narrow " },
                        fixed(d.width, 1)
                    )
                });
            open = format!(" open {:08X}>{:08X}{w}", inf.open_from, inf.open_to);
        }
        let crossed = match (info, &rooms) {
            (Some(inf), Some(r)) if inf.room >= 0 && i64::from(inf.room) != room => {
                let n = usize::try_from(inf.room)
                    .ok()
                    .and_then(|x| r.cells.get(x))
                    .map_or(0, Vec::len);
                format!(" crossing room {} ({n})", inf.room)
            }
            _ => String::new(),
        };
        let haz = hazards.is_some_and(|h| h.contains(&cell));
        lines.push(format!(
            "wp {i} ({},{},{}) cell {cell:08X} room {room} ({size} cells){} {kind}{}{open}{crossed}{}",
            fixed(p.x, 1),
            fixed(p.y, 1),
            fixed(p.z, 1),
            if haz { " HAZARD" } else { "" },
            if p.doorway { " [door]" } else { "" },
            if why.is_empty() {
                String::new()
            } else {
                format!(" why={why}")
            },
        ));
        if room >= 0 && size <= tiny_max_cells {
            tiny += 1;
            let looked =
                why.starts_with("look-in") && info.is_some_and(|i| i64::from(i.room) == room);
            if looked {
                tiny_looked += 1;
            } else {
                tiny_entered += 1;
            }
            let t = tiny_rooms.entry(room).or_insert((size, 0, 0));
            t.0 = size;
            if looked {
                t.2 += 1;
            } else {
                t.1 += 1;
            }
        }
    }
    let room_list: Vec<String> = tiny_rooms
        .iter()
        .map(|(k, (c, e, l))| format!("{k}({c}c:{e}e/{l}l)"))
        .collect();
    if let Some(note) = &log.main_route_note {
        lines.push(format!("wp {note}"));
    }
    lines.push(format!(
        "wp summary: {} points, {} rooms, {} hazard cells; in rooms of <= {tiny_max_cells} cells: {tiny} (entered {tiny_entered}, looked into {tiny_looked}) in {} rooms: {}",
        route.points.len(),
        rooms.as_ref().map_or(0, |r| r.cells.len()),
        hazards.map_or(0, std::collections::BTreeSet::len),
        tiny_rooms.len(),
        room_list.join(" ")
    ));
    lines
}

/// Adds `p` unless it is on top of the last point, the last then keeping the doorway mark if
/// either has it (`Append`).
pub(crate) fn append(pts: &mut Vec<PatrolPoint>, p: PatrolPoint) {
    if let Some(last) = pts.last_mut() {
        if point_meters(last, &p) < MIN_POINT_SPACING {
            last.doorway |= p.doorway;
            return;
        }
    }
    pts.push(p);
}

/// Drops the points within 0.25 m of the straight line through their neighbours, over and over
/// (`DropCollinear`).
pub(crate) fn drop_collinear(pts: &mut Vec<PatrolPoint>, closed: bool) {
    let mut changed = true;
    while changed && pts.len() > 2 {
        changed = false;
        let mut i: isize = if closed { 0 } else { 1 };
        loop {
            let n = pts.len();
            let limit = if closed { n } else { n - 1 };
            let Ok(iu) = usize::try_from(i) else {
                break;
            };
            if iu >= limit || n <= 2 {
                break;
            }
            let a = pts[(iu + n - 1) % n];
            let p = pts[iu];
            let b = pts[(iu + 1) % n];
            if within_segment(&a, &b, &p) && seg_dist_meters(&a, &b, &p) < COLLINEAR_TOLERANCE {
                pts.remove(iu);
                i -= 1;
                changed = true;
            }
            i += 1;
        }
    }
}

/// `p` lies between `a` and `b` along their line (`WithinSegment`).
fn within_segment(a: &PatrolPoint, b: &PatrolPoint, p: &PatrolPoint) -> bool {
    let (ab_n, ab_e, ap_n, ap_e) = (b.y - a.y, b.x - a.x, p.y - a.y, p.x - a.x);
    let dot = ab_n * ap_n + ab_e * ap_e;
    let len2 = ab_n * ab_n + ab_e * ab_e;
    dot >= 0.0 && dot <= len2
}

/// The level distance between two points (`NavPointYd`).
pub(crate) fn point_meters(a: &PatrolPoint, b: &PatrolPoint) -> f64 {
    (sq(a.y - b.y) + sq(a.x - b.x)).sqrt()
}
