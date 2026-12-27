//! RynthAi's dungeon explore, ported from its `DungeonPathfinder.Explore.cs`: one walk through every
//! room of the dungeon, then stop. It is a route walked once over the same rooms as the patrol with
//! coverage Everything, laid by the patrol's own pieces, doorways taken straight on, rooms crossed
//! directly, big rooms and dead ends looked into, lava, acid and drops left out and portals kept
//! out of. What is new is the order. From the room the character is in the next room is one next
//! door not yet entered, the one with the fewest new rooms beyond it first, so a closet is never
//! walked back to from far away. With none next door it takes the fewest doorways to the nearest
//! room not entered, and it ends in the middle of the last new room. Rooms already entered count as
//! done, so a walk laid again goes through the rest only. Rooms behind a door that just opened are
//! walked first, since it shuts again on its own. A step that rises more than 4.5 m within 2.5 m is
//! no stair the route walk can take, so its doorway is closed and the walk laid again. The walk
//! waits at each room middle it walks to, so the room's monsters arrive before it walks on.

use std::borrow::Cow;
use std::collections::BTreeSet;
// ORDER-OK: lookup only, every std set here is asked, never walked.
use std::collections::HashSet;

use super::blocked::opening_pairs;
use super::geometry::{edge_key, Doorway, DungeonGeometry};
use super::graph::Graph;
use super::holes::walk_round_holes;
use super::options::{DungeonPatrolOptions, PatrolCoverage};
use super::order::{net_cmp, NetMap, NetSet};
use super::pathfinder::{
    add_portal_waypoints, get_main_route_nodes, nav_units, reachable_and_core, simplify_route,
    CellSet, Hazards, LaidRoute, PatrolLog, PatrolPoint,
};
use super::portals::{lay_around_portals, without_openings, PatrolPortal};
use super::rooms::{
    append, build_rooms, emit_steps, point_meters, room_bfs, room_edges, room_middle, DungeonRooms,
    RoomEdge, Step,
};
use super::straighten::straighten_walk;
use super::RouteShape;

/// A step rising or dropping more than this many metres (`StackedRiseMeters`) within this many
/// level metres (`StackedFlatMeters`) is no stair. A stair's steps are 3 m up over 2 m.
pub const STACKED_RISE_METERS: f64 = 4.5;
pub const STACKED_FLAT_METERS: f64 = 2.5;
/// How many times the walk is laid again round such steps (`StackedRetries`).
const STACKED_RETRIES: usize = 4;
/// The explore's wait at a room middle unless the log says otherwise (`ExploreScanMs`).
pub const EXPLORE_SCAN_MS: i32 = 2000;

/// The rooms an explore walk was laid over, numbered as its `rooms` (`ExplorePlan`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ExplorePlan {
    /// Every cell of the graph in a room, the map's rooms or one cell each without the map.
    pub rooms: DungeonRooms,
    /// The rooms the walk is meant to enter, every room the character can walk to from where it
    /// stood, in the order the original's set holds them.
    pub plan_rooms: NetSet<usize>,
    /// Of those, the ones entered before this walk was laid.
    pub done_rooms: BTreeSet<usize>,
    /// The rooms the walk goes into, in order, the start room left out.
    pub order: Vec<usize>,
    /// Laid on the dungeon map's rooms, false for the cell walk.
    pub by_room: bool,
    /// The room middles the walk goes to, where it waits, as they were laid and moved.
    pub scan_middles: Vec<PatrolPoint>,
    /// The numbers of the route points the walk waits after, each for the log's
    /// `explore_scan_ms`. The original puts a pause point in the route there.
    pub scan_waits: Vec<u32>,
}

impl ExplorePlan {
    /// The room of `cell`, `None` for a cell in none (`RoomOf`, -1 there).
    #[must_use]
    pub fn room_of(&self, cell: u32) -> Option<usize> {
        self.rooms.room_of.get(&cell).copied()
    }

    /// Whether the walk waits after point `p` (a pause point after it in the original).
    #[must_use]
    pub fn waits_after(&self, p: &PatrolPoint) -> bool {
        self.scan_waits.contains(&p.id)
    }
}

/// Adds `part` to the log's main route note after a semicolon.
fn add_note(log: &mut PatrolLog, part: &str) {
    log.main_route_note = Some(match log.main_route_note.take() {
        Some(n) => format!("{n}; {part}"),
        None => part.to_owned(),
    });
}

/// A route walked once from `start_cell` through every room the character can walk to and has not
/// entered yet, `visited_cells` being the cells it has stood in, ending in the middle of the last
/// one (`BuildExploreRoute`). The options apply but for the coverage, always Everything. The rooms
/// behind `prefer_cells` are walked first. Empty when there is nothing left to walk to. The plan
/// says which rooms it was laid over and where it waits.
#[allow(clippy::too_many_arguments)]
pub fn build_explore_route(
    graph: &Graph,
    start_cell: u32,
    hazards: Hazards<'_>,
    geo: Option<&DungeonGeometry>,
    options: Option<&DungeonPatrolOptions>,
    portals: &[PatrolPortal],
    start_at: Option<(f64, f64, f64)>,
    visited_cells: Option<&BTreeSet<u32>>,
    prefer_cells: Option<&BTreeSet<u32>>,
    log: &mut PatrolLog,
) -> (LaidRoute, ExplorePlan) {
    // The note's "no way round" counts every walk round of this one build.
    log.begin_holes();
    log.last_portal_avoidance = None;
    let mut o = options.copied().unwrap_or(DungeonPatrolOptions::DEFAULT);
    o.coverage = PatrolCoverage::Everything;
    let o = o.clamped();
    let (route, mut plan) = if portals.is_empty() {
        lay_explore(
            graph,
            start_cell,
            hazards,
            geo,
            &o,
            visited_cells,
            prefer_cells,
            log,
        )
    } else {
        let mut last: Option<ExplorePlan> = None;
        let route = lay_around_portals(
            graph,
            start_cell,
            hazards,
            geo,
            portals,
            start_at,
            o.wall_clearance,
            false,
            !o.traverse_traps,
            log,
            &mut |g, log| {
                let (r, p) = lay_explore(
                    g,
                    start_cell,
                    hazards,
                    geo,
                    &o,
                    visited_cells,
                    prefer_cells,
                    log,
                );
                last = Some(p);
                r
            },
        );
        (route, last.unwrap_or_default())
    };
    // The waits go in last, on the finished walk. The portal step moves points in place, and a
    // middle it moved is waited at where it went.
    refresh_middles(&mut plan.scan_middles, &route.points);
    let ms = log.explore_scan_ms;
    let scans = if ms > 0 && !plan.scan_middles.is_empty() {
        add_scan_pauses(&route.points, &plan.scan_middles, &mut plan.scan_waits)
    } else {
        0
    };
    if scans > 0 {
        add_note(
            log,
            &format!(
                "scans: {scans} room middle(s) waited at {} s",
                seconds(f64::from(ms) / 1000.0)
            ),
        );
    }
    log.end_holes();
    (route, plan)
}

/// A number of seconds as `0.#` writes it.
fn seconds(s: f64) -> String {
    let t = super::order::fixed(s, 1);
    if let Some(whole) = t.strip_suffix(".0") {
        return whole.to_owned();
    }
    t
}

/// Each middle where its point is now in `pts`, found by its number. One no longer in the walk
/// keeps where it was.
fn refresh_middles(middles: &mut [PatrolPoint], pts: &[PatrolPoint]) {
    for m in middles {
        if let Some(p) = pts.iter().find(|p| p.id == m.id) {
            *m = *p;
        }
    }
}

/// The walk's steps the route walk can't take as laid, a rise of more than 4.5 m within 2.5 m, and
/// the doorways at their ends with all their cell pairs (`StackedStepOpenings`). Also how many
/// such steps there were.
#[must_use]
pub fn stacked_step_openings(
    pts: &[PatrolPoint],
    graph: &Graph,
    geo: &DungeonGeometry,
) -> (BTreeSet<u64>, i32) {
    let mut keys = BTreeSet::new();
    let mut steps = 0;
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let rise = (b.z - a.z).abs();
        let flat = ((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt();
        if rise <= STACKED_RISE_METERS || flat >= STACKED_FLAT_METERS {
            continue;
        }
        steps += 1;
        let (mut at, _) = doorway_at(graph, geo, a.x, a.y, a.z, 1.5);
        if at.is_empty() {
            at = doorway_at(graph, geo, b.x, b.y, b.z, 1.5).0;
        }
        keys.extend(at);
    }
    (keys, steps)
}

/// The explore laid, then laid again with the doorway at each step it can't walk closed, at most
/// four times (`LayExplore`).
#[allow(clippy::too_many_arguments)]
fn lay_explore(
    graph: &Graph,
    start_cell: u32,
    hazards: Hazards<'_>,
    geo: Option<&DungeonGeometry>,
    o: &DungeonPatrolOptions,
    visited_cells: Option<&BTreeSet<u32>>,
    prefer_cells: Option<&BTreeSet<u32>>,
    log: &mut PatrolLog,
) -> (LaidRoute, ExplorePlan) {
    let note = log.main_route_note.clone();
    let (mut route, mut plan) = lay_explore_once(
        graph,
        start_cell,
        hazards,
        geo,
        o,
        visited_cells,
        prefer_cells,
        log,
    );
    let Some(geo) = geo.filter(|_| plan.by_room && log.close_stacked_steps) else {
        return (route, plan);
    };
    // ORDER-OK: the closed doorways are counted and looked up only.
    let mut cut: Option<HashSet<u64>> = None;
    let mut cur: Cow<'_, Graph> = Cow::Borrowed(graph);
    let mut stacked = 0;
    for _ in 0..STACKED_RETRIES {
        let (keys, steps) = stacked_step_openings(&route.points, &cur, geo);
        if steps == 0 {
            break;
        }
        stacked += steps;
        let c = cut.get_or_insert_with(HashSet::new);
        let before = c.len();
        c.extend(keys);
        // With no doorway to close the walk stays as it is.
        if c.len() == before {
            break;
        }
        cur = without_openings(graph, c, start_cell);
        let laid = log.main_route_note.take();
        log.main_route_note.clone_from(&note);
        let (again, p) = lay_explore_once(
            &cur,
            start_cell,
            hazards,
            Some(geo),
            o,
            visited_cells,
            prefer_cells,
            log,
        );
        if again.points.is_empty() {
            // With nothing left to walk the first is kept.
            log.main_route_note = laid;
            break;
        }
        route = again;
        plan = p;
    }
    if stacked > 0 {
        add_note(
            log,
            &format!(
                "stacked steps: {stacked} found, {} opening pair(s) closed for the walk",
                cut.as_ref().map_or(0, HashSet::len)
            ),
        );
    }
    (route, plan)
}

/// The explore laid once (`LayExploreOnce`).
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn lay_explore_once(
    graph: &Graph,
    start_cell: u32,
    hazards: Hazards<'_>,
    geo: Option<&DungeonGeometry>,
    o: &DungeonPatrolOptions,
    visited_cells: Option<&BTreeSet<u32>>,
    prefer_cells: Option<&BTreeSet<u32>>,
    log: &mut PatrolLog,
) -> (LaidRoute, ExplorePlan) {
    let mut route = LaidRoute::new(RouteShape::Once);
    let mapped = geo.filter(|g| g.doorway_count() > 0);
    let rooms = match mapped {
        Some(g) => build_rooms(graph, g, hazards, true),
        None => cell_rooms(graph),
    };
    let mut plan = ExplorePlan {
        rooms,
        by_room: mapped.is_some(),
        ..ExplorePlan::default()
    };

    // Coverage Everything takes every cell walkable to from the start, dead ends included.
    let cells = get_main_route_nodes(
        graph,
        start_cell,
        hazards,
        Some(o),
        mapped.map(|_| &plan.rooms),
        log,
    );
    for c in cells.iter() {
        if let Some(r) = plan.room_of(c) {
            plan.plan_rooms.insert(r);
        }
    }
    let Some(start_room) = plan
        .room_of(start_cell)
        .filter(|r| plan.plan_rooms.contains(r))
    else {
        return (route, plan);
    };

    let mut entered: BTreeSet<usize> = BTreeSet::from([start_room]);
    for &c in visited_cells.into_iter().flatten() {
        if let Some(vr) = plan.room_of(c).filter(|r| plan.plan_rooms.contains(r)) {
            entered.insert(vr);
        }
    }
    plan.done_rooms.clone_from(&entered);

    let (adj, _) = room_edges(graph, &plan.rooms, &plan.plan_rooms, hazards);
    let prefer: Option<BTreeSet<usize>> = prefer_cells.filter(|p| !p.is_empty()).map(|pc| {
        pc.iter()
            .filter_map(|&c| plan.room_of(c))
            .filter(|r| plan.plan_rooms.contains(r) && !entered.contains(r))
            .collect()
    });
    let walk = explore_walk(
        &adj,
        start_room,
        &mut entered,
        Some(&mut plan.order),
        prefer.as_ref(),
    );
    let Some(&last) = walk.last() else {
        return (route, plan);
    };

    let steps: Vec<Step> = walk
        .iter()
        .map(|e| Step {
            from: e.from,
            to: e.to,
            key: e.key,
        })
        .collect();
    if let Some(geo) = mapped {
        // Into the middle of the last room, so the walk ends inside it and not just past its
        // doorway.
        let mid = room_middle(
            graph,
            geo,
            &plan.rooms.cells[last.room],
            o.wall_clearance,
            log,
        );
        let (mid, mid_cell) = match mid {
            Some((m, c)) => (Some(m), if c == 0 { last.to } else { c }),
            None => (None, 0),
        };
        let outer = log.scan_middles.replace(Vec::new());
        let (mut pts, _) = emit_steps(
            graph,
            geo,
            &plan.rooms,
            steps,
            false,
            None,
            0,
            mid,
            mid_cell,
            o,
            true,
            log,
        );
        plan.scan_middles = std::mem::replace(&mut log.scan_middles, outer).unwrap_or_default();
        if let Some(m) = mid {
            let m = log.tag(m, "explore-end");
            append(&mut pts, m);
            plan.scan_middles.push(m);
        }
        // Round a hole in a cell's floor, not over it, before the straightening, so its legs keep
        // the clearance the walk round has.
        let holes = walk_round_holes(&mut pts, geo, false, None, log);
        if holes > 0 || log.holes_left > 0 {
            let mut n = format!("holes: {holes} walked round");
            if log.holes_left > 0 {
                n += &format!(", {} with no path around", log.holes_left);
            }
            add_note(log, &n);
        }
        refresh_middles(&mut plan.scan_middles, &pts);
        // Straight legs over the room boundaries a corridor of small rooms is cut
        // into take turns out, every room still walked through.
        let straightened = straighten_walk(
            &mut pts,
            graph,
            geo,
            &plan.rooms,
            o.wall_clearance,
            Some(&plan.scan_middles),
            log,
        );
        if straightened > 0 {
            add_note(
                log,
                &format!("straightened: {straightened} turn(s) taken out"),
            );
        }
        route.points.extend(pts);
    } else {
        for s in &steps {
            if let (Some(a), Some(b)) = (graph.get(&s.from), graph.get(&s.to)) {
                add_portal_waypoints(&mut route.points, a, b, log);
            }
        }
        if let Some(end) = steps.last().and_then(|s| graph.get(&s.to)) {
            let p = log.point(end.x, end.y, f64::from(end.z), false);
            route.points.push(p);
        }
        simplify_route(&mut route.points, 1.5);
    }
    (route, plan)
}

/// The doorway steps of the explore walk (`ExploreWalk`). From `start_room` it goes into a room
/// next door not yet `entered`, the one with the fewest new rooms beyond it first, else the fewest
/// doorways to the nearest room not entered, until every room it can reach is entered. The rooms
/// of `prefer` are gone to first. `entered` is added to as it goes and `order` gets each new room.
pub(crate) fn explore_walk(
    adj: &NetMap<usize, Vec<RoomEdge>>,
    start_room: usize,
    entered: &mut BTreeSet<usize>,
    mut order: Option<&mut Vec<usize>>,
    prefer: Option<&BTreeSet<usize>>,
) -> Vec<RoomEdge> {
    let mut walk = Vec::new();
    let mut cur = start_room;
    // Behind a door that just opened first, the nearest of those rooms, since it shuts again.
    if let Some(prefer) = prefer.filter(|p| !p.is_empty()) {
        let first = {
            let e: &BTreeSet<usize> = entered;
            room_bfs(adj, cur, |r| prefer.contains(&r) && !e.contains(&r))
        };
        if let Some(first) = first {
            for e in &first {
                walk.push(*e);
                if entered.insert(e.room) {
                    if let Some(o) = order.as_deref_mut() {
                        o.push(e.room);
                    }
                }
            }
            cur = first[first.len() - 1].room;
        }
    }
    // Every pass enters one new room or stops, so this bounds it.
    let mut guard = adj.len() + 16;
    while guard > 0 {
        guard -= 1;
        let mut next: Option<RoomEdge> = None;
        let mut fewest = usize::MAX;
        if let Some(doors) = adj.get(&cur) {
            for e in doors {
                if entered.contains(&e.room) {
                    continue;
                }
                let beyond = new_rooms_beyond(adj, e.room, cur, entered);
                if beyond < fewest {
                    fewest = beyond;
                    next = Some(*e);
                }
            }
        }
        if let Some(step) = next {
            walk.push(step);
            entered.insert(step.room);
            if let Some(o) = order.as_deref_mut() {
                o.push(step.room);
            }
            cur = step.room;
            continue;
        }
        let hop = {
            let e: &BTreeSet<usize> = entered;
            room_bfs(adj, cur, |r| !e.contains(&r))
        };
        // Every room it can reach is entered.
        let Some(hop) = hop else {
            break;
        };
        cur = hop[hop.len() - 1].room;
        walk.extend(hop);
        entered.insert(cur);
        if let Some(o) = order.as_deref_mut() {
            o.push(cur);
        }
    }
    walk
}

/// The rooms next to `room`, but `from`, not yet entered (`NewRoomsBeyond`).
fn new_rooms_beyond(
    adj: &NetMap<usize, Vec<RoomEdge>>,
    room: usize,
    from: usize,
    entered: &BTreeSet<usize>,
) -> usize {
    let Some(doors) = adj.get(&room) else {
        return 0;
    };
    let seen: BTreeSet<usize> = doors
        .iter()
        .map(|e| e.room)
        .filter(|&r| r != from && !entered.contains(&r))
        .collect();
    seen.len()
}

/// The key the graph's openings are closed by (`OpeningKey`).
#[must_use]
pub fn opening_key(a: u32, b: u32) -> u64 {
    edge_key(a, b)
}

/// After each point of `pts` still at one of `middles`, once a middle, a wait (`AddScanPauses`).
/// The points waited after go into `waits` by their numbers, and the count is returned.
fn add_scan_pauses(pts: &[PatrolPoint], middles: &[PatrolPoint], waits: &mut Vec<u32>) -> i32 {
    let mut added = 0;
    let mut left: Vec<PatrolPoint> = middles.to_vec();
    for p in pts {
        if left.is_empty() {
            break;
        }
        let Some(m) = left
            .iter()
            .position(|q| point_meters(q, p) < 0.3 && (q.z - p.z).abs() < 1.0)
        else {
            continue;
        };
        left.remove(m);
        waits.push(p.id);
        added += 1;
    }
    added
}

/// The doorway something at `(x, y, z)` stands in (`DoorwayAt`): the nearest opening narrower than
/// a room's own whose middle is within `within` of it level and 3 m in height, its cells joined in
/// the graph, as all its cell pairs. Empty and `None` when it stands in none.
#[must_use]
pub fn doorway_at(
    graph: &Graph,
    geo: &DungeonGeometry,
    x: f64,
    y: f64,
    z: f64,
    within: f64,
) -> (Vec<u64>, Option<Doorway>) {
    let mut doorway: Option<Doorway> = None;
    let mut best = f64::MAX;
    for d in geo.doorways_near(x, y, z, within, 3.0) {
        let joined = graph
            .get(&d.cell_a)
            .is_some_and(|na| graph.contains_key(&d.cell_b) && na.neighbors.contains(&d.cell_b));
        if d.is_wide() || !joined {
            continue;
        }
        let dist = (d.x - x) * (d.x - x) + (d.y - y) * (d.y - y);
        if dist < best {
            best = dist;
            doorway = Some(*d);
        }
    }
    match doorway {
        Some(d) => (opening_pairs(graph, Some(geo), d.cell_a, d.cell_b), Some(d)),
        None => (Vec::new(), None),
    }
}

/// Every cell walkable to from `start_cell`, no drops and no lava or acid (`ReachableCells`), what
/// the rooms behind a shut door are measured with.
#[must_use]
pub fn reachable_cells(graph: &Graph, start_cell: u32, hazards: Hazards<'_>) -> CellSet {
    reachable_and_core(graph, start_cell, hazards).0
}

/// The opening or openings a door at `(x, y, z)` in `cell` stands in (`DoorOpenings`): the map's
/// doorway nearest it within 3 m on its level, and any within 0.75 m more of that, a double door.
/// Without the map, the step from its cell to the neighbour whose shared midpoint is nearest it.
/// Empty when nothing is near enough. Not RynthAi's: where that leaves the way through the door
/// open, it is [`openings_past`] the door, by `facing`, the level way through it.
#[must_use]
pub fn door_openings(
    graph: &Graph,
    geo: Option<&DungeonGeometry>,
    cell: u32,
    at: (f64, f64, f64),
    facing: Option<(f64, f64)>,
) -> Vec<u64> {
    let near = openings_nearest(graph, geo, cell, at);
    geo.zip(facing)
        .and_then(|(g, f)| openings_past(graph, g, cell, at, f, &near))
        .unwrap_or(near)
}

/// The opening nearest a door, by [`door_openings`]' first rule.
fn openings_nearest(
    graph: &Graph,
    geo: Option<&DungeonGeometry>,
    cell: u32,
    (x, y, z): (f64, f64, f64),
) -> Vec<u64> {
    let mut edges: Vec<u64> = Vec::new();
    if let Some(geo) = geo.filter(|g| g.doorway_count() > 0) {
        let mut near: Vec<(&Doorway, f64)> = geo
            .doorways_near(x, y, z, 3.0, 2.0)
            .filter(|d| graph.contains_key(&d.cell_a) && graph.contains_key(&d.cell_b))
            .map(|d| (d, ((d.x - x) * (d.x - x) + (d.y - y) * (d.y - y)).sqrt()))
            .collect();
        near.sort_by(|a, b| net_cmp(a.1, b.1));
        if let Some(&(_, best)) = near.first() {
            for (d, dist) in near {
                let k = edge_key(d.cell_a, d.cell_b);
                if dist <= best + 0.75 && !edges.contains(&k) {
                    edges.push(k);
                }
            }
            return edges;
        }
    }
    let Some(n) = graph.get(&cell) else {
        return edges;
    };
    // Measured in the original's nav units, the door's world position from its landblock.
    let to_nav = |local: f64, corner: u32| {
        ((f64::from(corner & 0xFF) * 192.0 + local) / 24.0 - 1019.5) / 10.0
    };
    let (wx, wy) = (to_nav(x, cell >> 24), to_nav(y, cell >> 16));
    let (n_ns, n_ew) = nav_units(n);
    let mut pick = 0;
    let mut best_d = f64::MAX;
    for &nb in &n.neighbors {
        let Some(m) = graph.get(&nb) else {
            continue;
        };
        let (m_ns, m_ew) = nav_units(m);
        let (de, dn) = ((n_ew + m_ew) / 2.0 - wx, (n_ns + m_ns) / 2.0 - wy);
        let d = de * de + dn * dn;
        if d < best_d {
            best_d = d;
            pick = nb;
        }
    }
    if pick != 0 {
        edges.push(edge_key(cell, pick));
    }
    edges
}

/// A door this near an opening that faces its way stands in it, metres.
const IN_OPENING: f64 = 2.0;

/// The openings on one side of a door that stands across the middle of `cell`, where a side doorway
/// may be nearer it than the way through: the side with the fewer, or else the nearer ones. `None`
/// when `closed` has the opening it stands in or shuts one side already, or the cell is wider than
/// a door or goes on past it.
fn openings_past(
    graph: &Graph,
    geo: &DungeonGeometry,
    cell: u32,
    (x, y, z): (f64, f64, f64),
    (fx, fy): (f64, f64),
    closed: &[u64],
) -> Option<Vec<u64>> {
    // Each opening's distance through the door, and its cells' key.
    let (mut front, mut back) = (Vec::new(), Vec::new());
    for d in geo.doorways_near(x, y, z, f64::MAX.sqrt(), f64::MAX) {
        let (dx, dy) = (d.x - x, d.y - y);
        let (along, across) = (dx * fx + dy * fy, (dx * fy - dy * fx).abs());
        let square = (d.nx * fx + d.ny * fy).abs();
        let key = edge_key(d.cell_a, d.cell_b);
        if square > 0.9
            && along.abs() <= IN_OPENING
            && across <= d.width / 2.0 + 0.3
            && (d.z - z).abs() < 2.0
            && closed.contains(&key)
        {
            return None;
        }
        if (d.cell_a != cell && d.cell_b != cell)
            || !graph.contains_key(&d.cell_a)
            || !graph.contains_key(&d.cell_b)
        {
            continue;
        }
        if d.is_wide() {
            return None;
        }
        // An opening on both sides of the door: the way goes on past it.
        if along.abs() + 0.3 < d.width / 2.0 * (1.0 - square * square).max(0.0).sqrt() {
            return None;
        }
        let side = if along > 0.0 { &mut front } else { &mut back };
        side.push((along.abs(), key));
    }
    let shut = |s: &[(f64, u64)]| s.iter().all(|o| closed.contains(&o.1));
    if shut(&front) || shut(&back) {
        return None;
    }
    let nearest = |s: &[(f64, u64)]| s.iter().map(|o| o.0).fold(f64::MAX, f64::min);
    let past = match front.len().cmp(&back.len()) {
        std::cmp::Ordering::Less => front,
        std::cmp::Ordering::Greater => back,
        std::cmp::Ordering::Equal if nearest(&front) <= nearest(&back) => front,
        std::cmp::Ordering::Equal => back,
    };
    let mut edges: Vec<u64> = past.into_iter().map(|o| o.1).collect();
    edges.sort_unstable();
    edges.dedup();
    Some(edges)
}

/// Each cell its own room, in id order: the explore without the dungeon map (`CellRooms`).
fn cell_rooms(graph: &Graph) -> DungeonRooms {
    let mut rooms = DungeonRooms::default();
    for &c in graph.keys() {
        rooms.room_of.insert(c, rooms.cells.len());
        rooms.cells.push(vec![c]);
    }
    rooms
}
