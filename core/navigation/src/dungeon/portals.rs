//! RynthAi's patrol keeping out of portals (`DungeonPathfinder.Portals`). A portal takes the
//! character the moment it touches it, so each portal is a circle the patrol keeps out of: the
//! touch distance and some slack, on the portal's level. Each room the circle reaches is split by
//! it, and a doorway that only reaches a part the patrol doesn't keep is closed. The route laid, a
//! point inside a circle is moved out or dropped, and a leg through one is bent round it on a
//! slightly bigger circle. Where no bend gets round, the cell there is cut off and the patrol laid
//! again, up to four times. A character standing in a circle walks out of it first, and round any
//! circle between it and the first point.

use std::borrow::Cow;
use std::collections::VecDeque;
// ORDER-OK: lookup only, every set and map here is asked, never walked.
use std::collections::{HashMap, HashSet};
use std::time::Instant;

use pyreal_primitives::num::math::{acos, atan2, cos, sin};
use pyreal_primitives::num::to_i32_f64;

use super::geometry::{edge_key, DungeonGeometry};
use super::graph::{is_drop_edge, Graph, Node};
use super::holes::walk_round_holes;
use super::options::DungeonPatrolOptions;
use super::order::{fixed, ieee_remainder, net_cmp, net_sort_by};
use super::pathfinder::{
    build_patrol_route, cell_at_xyz, leg_meets_placed, Hazards, LaidRoute, PatrolLog, PatrolPoint,
};
use super::rooms::{build_rooms, DungeonRooms};

/// The character touches a portal this far from its centre (`PortalTouchMeters`).
pub const PORTAL_TOUCH_METERS: f64 = 1.9;
/// The least room past the touch distance (`PortalSlackMeters`).
pub const PORTAL_SLACK_METERS: f64 = 1.6;
/// The keep-out radius at the default reach of a route point (`PortalKeepOutDefault`).
pub const PORTAL_KEEP_OUT_DEFAULT: f64 = PORTAL_TOUCH_METERS + PORTAL_SLACK_METERS;
/// A point or leg counts against a portal within this of its base's height (`PortalLevelBand`).
pub const PORTAL_LEVEL_BAND: f64 = 3.0;
/// How many times the patrol is laid again with more cut off (`PortalMaxRounds`).
pub const PORTAL_MAX_ROUNDS: i32 = 4;

// A point moved out goes this far past the circle's edge, and at most this far from where it was
// (`PortalPointOut`, `PortalMoveMax`).
const PORTAL_POINT_OUT: f64 = 0.4;
const PORTAL_MOVE_MAX: f64 = 2.5;
// Bend corners stand on circles this much bigger, the bigger first, at most this many degrees
// apart (`PortalBendOut`, `PortalBendStepDeg`).
const PORTAL_BEND_OUT: [f64; 2] = [0.75, 0.3];
const PORTAL_BEND_STEP_DEG: f64 = 40.0;
/// A character passes an opening this far in from either side (`OpeningSideMargin`).
const OPENING_SIDE_MARGIN: f64 = 0.5;
// Corners and moved points keep this from walls, new legs this (`PortalCornerClearMin`,
// `PortalLegWalkMin`).
const PORTAL_CORNER_CLEAR_MIN: f64 = 0.5;
pub(crate) const PORTAL_LEG_WALK_MIN: f64 = 0.25;
const PORTAL_EPS: f64 = 0.01;
/// A trap is a wall within this of its keep-out once the patrol never crosses traps: the walk's
/// sway past it.
const TRAP_WALL_OUT: f64 = 0.3;
/// The floor round a trap is looked at this far past its keep-out, and in squares this wide.
const TRAP_SEAL_LOOK: f64 = 3.0;
const TRAP_SEAL_STEP: f64 = 0.25;
/// The free floor is this much bigger than the keep-out (`PortalFreeOut`).
const PORTAL_FREE_OUT: f64 = 0.3;
/// A body this wide fits on a free spot (`PortalBodyMeters`).
const PORTAL_BODY_METERS: f64 = 0.45;
/// Doorway spots are tried this far into the room (`PortalDoorInset`).
const PORTAL_DOOR_INSET: f64 = 0.6;
/// Walk-out headings are tried this many degrees apart (`WalkOutStepDeg`).
pub const WALK_OUT_STEP_DEG: f64 = 15.0;
/// A character this close to a portal's centre stands on it (`WalkOutOnTopMeters`).
pub const WALK_OUT_ON_TOP_METERS: f64 = 0.75;
/// Past the edge by the point's distance out, then this much further (`WalkOutExtra`).
const WALK_OUT_EXTRA: [f64; 3] = [0.0, 0.6, 1.2];

/// A portal the patrol keeps out of, a circle round it on its level (`PatrolPortal`).
#[derive(Debug, Clone, PartialEq)]
pub struct PatrolPortal {
    pub id: u32,
    pub name: String,
    /// The cell it stands in, 0 for the cell under it.
    pub cell: u32,
    /// Its base, in metres in the landblock's space.
    pub x: f64,
    pub y: f64,
    pub z: f64,
    /// Points and legs stay at least this far away, level.
    pub radius: f64,
    /// A trap the server places ([`super::known_hazards::spots`]), not a portal.
    pub trap: bool,
}

impl PatrolPortal {
    /// A portal at `(x, y, z)` with the default radius.
    #[must_use]
    pub fn new(id: u32, name: &str, x: f64, y: f64, z: f64) -> Self {
        Self {
            id,
            name: name.to_owned(),
            cell: 0,
            x,
            y,
            z,
            radius: PORTAL_KEEP_OUT_DEFAULT,
            trap: false,
        }
    }
}

/// What the patrol build did about one portal, its log line (`PortalAvoidance`).
#[derive(Debug, Clone, PartialEq)]
pub struct PortalAvoidance {
    pub portal: PatrolPortal,
    /// The openings closed because the circle covers them.
    pub closed: Vec<(u32, u32)>,
    /// The cells cut off because a leg could not be bent round the portal there.
    pub cut_cells: Vec<u32>,
    pub moved: i32,
    pub dropped: i32,
    pub bent: i32,
    /// The character stood inside the circle and was led out first.
    pub start_inside: bool,
    /// It stood inside and no spot was found to walk out to.
    pub no_walk_out: bool,
    /// The route's nearest point or leg on the portal's level in metres, infinite for none.
    pub nearest: f64,
    /// How many times the patrol was laid, and how long the build and its room splitting took.
    pub laid: i32,
    pub build_ms: f64,
    pub split_ms: f64,
}

impl PortalAvoidance {
    /// A report of nothing done yet about `portal`.
    #[must_use]
    pub const fn new(portal: PatrolPortal) -> Self {
        Self {
            portal,
            closed: Vec::new(),
            cut_cells: Vec::new(),
            moved: 0,
            dropped: 0,
            bent: 0,
            start_inside: false,
            no_walk_out: false,
            nearest: f64::INFINITY,
            laid: 0,
            build_ms: 0.0,
            split_ms: 0.0,
        }
    }

    /// The route keeps out of the circle (`Clear`).
    #[must_use]
    pub fn clear(&self) -> bool {
        self.nearest >= self.portal.radius - 0.05
    }

    /// The log line (`Describe`).
    #[must_use]
    pub fn describe(&self) -> String {
        let p = &self.portal;
        let closed = if self.closed.is_empty() {
            "none".to_owned()
        } else {
            self.closed
                .iter()
                .map(|(a, b)| format!("{a:08X}/{b:08X}"))
                .collect::<Vec<_>>()
                .join(" ")
        };
        let cut = if self.cut_cells.is_empty() {
            String::new()
        } else {
            "; cells cut off ".to_owned()
                + &self
                    .cut_cells
                    .iter()
                    .map(|c| format!("{c:08X}"))
                    .collect::<Vec<_>>()
                    .join(" ")
        };
        let near = if self.nearest == f64::INFINITY {
            "nothing on its level".to_owned()
        } else {
            format!("{} m", fixed(self.nearest, 1))
        };
        let start = match (self.start_inside, self.no_walk_out) {
            (false, _) => "",
            (true, true) => "; start inside it: no clear spot to walk out to",
            (true, false) => "; start inside it: walked out first",
        };
        format!(
            "portal 0x{:08X} '{}' ({},{},{}) cell {:08X}, kept {} m out: openings closed {closed}{cut}; points moved {}, dropped {}; legs bent {}{start}; nearest {near}{} [patrol laid {}x, {} ms, of it {} ms splitting rooms]",
            p.id,
            p.name,
            fixed(p.x, 1),
            fixed(p.y, 1),
            fixed(p.z, 1),
            p.cell,
            fixed(p.radius, 1),
            self.moved,
            self.dropped,
            self.bent,
            if self.clear() {
                ""
            } else {
                " (STILL INSIDE: no path around found)"
            },
            self.laid,
            fixed(self.build_ms, 0),
            fixed(self.split_ms, 0),
        )
    }
}

/// The keep-out radius for a route point reach or corner rounding of `cut_meters`: the touch
/// distance and that much, at least the slack (`PortalKeepOutRadius`).
#[must_use]
pub fn portal_keep_out_radius(cut_meters: f64) -> f64 {
    let cut = if cut_meters.is_finite() {
        cut_meters
    } else {
        0.0
    };
    PORTAL_TOUCH_METERS + PORTAL_SLACK_METERS.max(cut + 0.1)
}

// ── The build ───────────────────────────────────────────────────────────────────────────────

/// The patrol laid round `portals` (`BuildPatrolRouteAroundPortals`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_patrol_route_around_portals(
    graph: &Graph,
    start: u32,
    hazards: Hazards<'_>,
    geo: Option<&DungeonGeometry>,
    o: &DungeonPatrolOptions,
    portals: &[PatrolPortal],
    start_at: Option<(f64, f64, f64)>,
    log: &mut PatrolLog,
) -> LaidRoute {
    let o = *o;
    lay_around_portals(
        graph,
        start,
        hazards,
        geo,
        portals,
        start_at,
        o.wall_clearance,
        true,
        !o.traverse_traps,
        log,
        &mut |g, log| build_patrol_route(g, start, hazards, geo, Some(&o), &[], None, log),
    )
}

/// Lays a walk with `lay` round `portals` (`LayAroundPortals`): the openings the portals close are
/// left out of the graph `lay` is given, the laid points and legs kept out of the circles, and the
/// cells where a leg could not be bent round cut off for another round. `loop_` is a patrol, a
/// walk that goes round. The reports go in the log. The portals are taken as copies, their radius
/// and cell filled in where not given. With `trap_walls`, a trap no leg is bent round cuts the
/// walk only where it and the traps beside it close the floor from side to side, and then the
/// openings past its cell too; elsewhere the leg is left for the walk to go round it.
#[allow(clippy::too_many_arguments)]
pub fn lay_around_portals(
    graph: &Graph,
    start_cell: u32,
    hazards: Hazards<'_>,
    geo: Option<&DungeonGeometry>,
    portals: &[PatrolPortal],
    start_at: Option<(f64, f64, f64)>,
    wall: f64,
    loop_: bool,
    trap_walls: bool,
    log: &mut PatrolLog,
    lay: &mut dyn FnMut(&Graph, &mut PatrolLog) -> LaidRoute,
) -> LaidRoute {
    let portals: Vec<PatrolPortal> = portals
        .iter()
        .map(|p| {
            let mut p = p.clone();
            if p.radius <= 0.0 || !p.radius.is_finite() {
                p.radius = PORTAL_KEEP_OUT_DEFAULT;
            }
            if p.cell == 0 || !graph.contains_key(&p.cell) {
                p.cell = cell_at_xyz(graph, geo, p.x, p.y, p.z);
            }
            p
        })
        .collect();
    let clock = Instant::now();
    let mut reports: Vec<PortalAvoidance> =
        portals.iter().cloned().map(PortalAvoidance::new).collect();
    let mut closed = portal_closed_openings(
        graph,
        geo,
        hazards,
        &portals,
        start_cell,
        start_at,
        Some(&mut reports),
    );
    let split_ms = clock.elapsed().as_secs_f64() * 1000.0;
    let mut laid = 0;
    // The walk-round counts are the last laying's, each round laying the whole walk again.
    log.begin_holes();
    let (walked0, left0) = (log.holes_walked_round, log.holes_left);
    let mut round = 0;
    let route = loop {
        log.holes_walked_round = walked0;
        log.holes_left = left0;
        let g = without_openings(graph, &closed, start_cell);
        let mut route = lay(&g, log);
        laid += 1;
        for r in &mut reports {
            r.moved = 0;
            r.dropped = 0;
            r.bent = 0;
        }
        let as_laid = geo
            .filter(|g| g.placed_count() > 0)
            .map(|_| legs_of(&route.points, loop_));
        let unresolved = keep_out_of_portals(
            &mut route.points,
            loop_,
            &g,
            geo,
            &portals,
            Some(&mut reports),
            wall,
            log,
        );
        if let (Some(as_laid), Some(geo)) = (&as_laid, geo) {
            walk_portal_legs_round_objects(&mut route.points, loop_, geo, &portals, as_laid, log);
        }
        if unresolved.is_empty() || round >= PORTAL_MAX_ROUNDS {
            break route;
        }
        // Legs no bend gets round: the cell there cut off, never the start, and laid again.
        let mut more = false;
        for (k, cell) in unresolved {
            let cut = if cell != 0 && cell != start_cell {
                cell
            } else if portals[k].cell != 0 && portals[k].cell != start_cell {
                portals[k].cell
            } else {
                0
            };
            let walled = trap_walls && portals[k].trap;
            if walled && !geo.is_some_and(|g| trap_seals(g, &portals, k)) {
                continue;
            }
            let Some(node) = graph.get(&cut).filter(|_| cut != 0) else {
                continue;
            };
            let mut any = false;
            for &nb in &node.neighbors {
                any |= closed.insert(edge_key(cut, nb));
            }
            // A trap closing the way: the cells round its cell that open into each other past it
            // are parted too.
            if walled {
                for &a in &node.neighbors {
                    for &b in graph.get(&a).map_or(&[][..], |n| &n.neighbors[..]) {
                        if b != cut && node.neighbors.contains(&b) && a != start_cell {
                            any |= closed.insert(edge_key(a, b));
                        }
                    }
                }
            }
            if any && !reports[k].cut_cells.contains(&cut) {
                reports[k].cut_cells.push(cut);
            }
            more |= any;
        }
        if !more {
            break route;
        }
        round += 1;
    };
    for r in &mut reports {
        r.nearest = nearest_approach(&route.points, loop_, &r.portal);
        r.laid = laid;
        r.build_ms = clock.elapsed().as_secs_f64() * 1000.0;
        r.split_ms = split_ms;
    }
    log.last_portal_avoidance = Some(reports);
    log.end_holes();
    route
}

/// Whether trap `k`, with the traps beside it, closes the floor round it from side to side: the
/// free floor in a square round it, each place clear of every trap's keep-out and sway and a body's
/// width from a wall, falls into two or more parts that reach the square's edge.
fn trap_seals(geo: &DungeonGeometry, portals: &[PatrolPortal], k: usize) -> bool {
    let p = &portals[k];
    let half = p.radius + TRAP_SEAL_LOOK;
    let n = to_i32_f64((2.0 * half / TRAP_SEAL_STEP).ceil()).max(1);
    let size = usize::try_from(n).unwrap_or(1);
    let near: Vec<&PatrolPortal> = portals
        .iter()
        .filter(|q| q.trap && (q.z - p.z).abs() < PORTAL_LEVEL_BAND)
        .collect();
    let at = |i: i32, j: i32| {
        (
            p.x - half + (f64::from(i) + 0.5) * TRAP_SEAL_STEP,
            p.y - half + (f64::from(j) + 0.5) * TRAP_SEAL_STEP,
        )
    };
    let floor = |x: f64, y: f64| geo.try_floor_height(x, y, p.z, 1.0).is_some();
    let free = |x: f64, y: f64| {
        near.iter()
            .all(|q| dist(x, y, q.x, q.y) >= q.radius + TRAP_WALL_OUT)
            && floor(x, y)
            && (0..8).all(|d| {
                let a = f64::from(d) * std::f64::consts::FRAC_PI_4;
                floor(
                    x + PORTAL_BODY_METERS * cos(a),
                    y + PORTAL_BODY_METERS * sin(a),
                )
            })
    };
    let mut open = vec![false; size * size];
    for j in 0..n {
        for i in 0..n {
            let (x, y) = at(i, j);
            open[usize::try_from(j * n + i).unwrap_or(0)] = free(x, y);
        }
    }
    let mut part = vec![0u32; size * size];
    let mut parts = 0;
    for start in 0..size * size {
        if !open[start] || part[start] != 0 {
            continue;
        }
        let label = u32::try_from(start + 1).unwrap_or(u32::MAX);
        part[start] = label;
        let mut edge = false;
        let mut queue = VecDeque::from([start]);
        while let Some(c) = queue.pop_front() {
            let (i, j) = (c % size, c / size);
            edge |= i == 0 || j == 0 || i + 1 == size || j + 1 == size;
            let steps = [
                (i > 0).then(|| c - 1),
                (i + 1 < size).then(|| c + 1),
                (j > 0).then(|| c - size),
                (j + 1 < size).then(|| c + size),
            ];
            for m in steps.into_iter().flatten() {
                if open[m] && part[m] == 0 {
                    part[m] = label;
                    queue.push_back(m);
                }
            }
        }
        parts += usize::from(edge);
    }
    parts >= 2
}

/// The doorways the walk must not use because of the portals (`PortalClosedOpenings`). Each room a
/// circle reaches is split by it and a doorway that only reaches a part not kept, or none, is
/// closed. Without the map, or for a room without floor data, a doorway the circle covers is.
// ORDER-OK: the closed doorways are looked up only.
pub fn portal_closed_openings(
    graph: &Graph,
    geo: Option<&DungeonGeometry>,
    hazards: Hazards<'_>,
    portals: &[PatrolPortal],
    start_cell: u32,
    start_at: Option<(f64, f64, f64)>,
    mut reports: Option<&mut Vec<PortalAvoidance>>,
) -> HashSet<u64> {
    // ORDER-OK: lookup only.
    let mut closed: HashSet<u64> = HashSet::new();
    let mut close = |k: usize, a: u32, b: u32| {
        if closed.insert(edge_key(a, b)) {
            if let Some(r) = reports.as_deref_mut().and_then(|r| r.get_mut(k)) {
                r.closed.push((a, b));
            }
        }
    };
    let Some(geo) = geo.filter(|g| g.doorway_count() > 0) else {
        for node in graph.values() {
            for &nb in &node.neighbors {
                let Some(other) = graph.get(&nb) else {
                    continue;
                };
                if nb <= node.cell || is_drop_edge(node, other) {
                    continue;
                }
                for (k, p) in portals.iter().enumerate() {
                    if opening_covered(geo, node, other, p) {
                        close(k, node.cell, nb);
                    }
                }
            }
        }
        return closed;
    };
    let rooms = build_rooms(graph, geo, hazards, true);
    for (k, p) in portals.iter().enumerate() {
        let reach = p.radius + PORTAL_FREE_OUT;
        for r in 0..rooms.cells.len() {
            let mut near = false;
            for c in &rooms.cells[r] {
                if let Some((x0, y0, x1, y1)) = geo.try_cell_floor_bounds(*c) {
                    near = p.x > x0 - reach
                        && p.x < x1 + reach
                        && p.y > y0 - reach
                        && p.y < y1 + reach;
                } else if let Some(n) = graph.get(c) {
                    near = dist(n.x, n.y, p.x, p.y) < reach + 8.0;
                }
                if near {
                    break;
                }
            }
            if near {
                split_room_by_portal(
                    graph,
                    geo,
                    &rooms,
                    r,
                    p,
                    start_cell,
                    start_at,
                    &mut |a, b| {
                        close(k, a, b);
                    },
                );
            }
        }
    }
    closed
}

/// Splits room `room` by portal `p` and closes the doorways that don't reach the part kept
/// (`SplitRoomByPortal`). The floor, on a grid of 0.4 m or coarser, less the circle and less a
/// body's width along its edges, falls into parts. The part kept is the character's own, else the
/// one most doorways reach, then the biggest.
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn split_room_by_portal(
    graph: &Graph,
    geo: &DungeonGeometry,
    rooms: &DungeonRooms,
    room: usize,
    p: &PatrolPortal,
    start_cell: u32,
    start_at: Option<(f64, f64, f64)>,
    close: &mut dyn FnMut(u32, u32),
) {
    let cells = &rooms.cells[room];
    let mut doors: Vec<(u32, u32)> = Vec::new();
    for &c in cells {
        let Some(n) = graph.get(&c) else {
            continue;
        };
        for &nb in &n.neighbors {
            if let (Some(o), Some(&rn)) = (graph.get(&nb), rooms.room_of.get(&nb)) {
                if rn != room && !is_drop_edge(n, o) {
                    doors.push((c, nb));
                }
            }
        }
    }
    if doors.is_empty() {
        return;
    }
    let covered = |c: u32, nb: u32| match (graph.get(&c), graph.get(&nb)) {
        (Some(a), Some(b)) => opening_covered(Some(geo), a, b, p),
        _ => false,
    };

    // The floor grid.
    let mut floored = Vec::new();
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for &c in cells {
        let Some((x0, y0, x1, y1)) = geo.try_cell_floor_bounds(c) else {
            continue;
        };
        floored.push((c, x0, y0, x1, y1));
        min_x = min_x.min(x0);
        min_y = min_y.min(y0);
        max_x = max_x.max(x1);
        max_y = max_y.max(y1);
    }
    if floored.is_empty() {
        for &(c, nb) in &doors {
            if covered(c, nb) {
                close(c, nb);
            }
        }
        return;
    }
    let mut step = 0.4;
    while (max_x - min_x) / step * ((max_y - min_y) / step) > 90_000.0 {
        step *= 1.25;
    }
    let nx = to_i32_f64(((max_x - min_x) / step).ceil()) + 1;
    let ny = to_i32_f64(((max_y - min_y) / step).ceil()) + 1;
    let (Ok(nxu), Ok(nyu)) = (usize::try_from(nx), usize::try_from(ny)) else {
        return;
    };
    // Per spot: off the floor, a body doesn't fit, inside the circle, or free.
    const OFF: u8 = 0;
    const TIGHT: u8 = 1;
    const IN_CIRCLE: u8 = 2;
    const FREE: u8 = 3;
    let mut spot = vec![OFF; nxu * nyu];
    let rf = p.radius + PORTAL_FREE_OUT;
    let mut any_in_circle = false;
    let coord = |i: usize| f64::from(u32::try_from(i).unwrap_or(0));
    for iy in 0..nyu {
        for ix in 0..nxu {
            let (x, y) = (min_x + coord(ix) * step, min_y + coord(iy) * step);
            let mut on = false;
            let (mut h, mut best) = (0.0, f64::MAX);
            for &(c, x0, y0, x1, y1) in &floored {
                if x < x0 || x > x1 || y < y0 || y > y1 {
                    continue;
                }
                if let Some(fh) = geo.try_cell_floor_height(c, x, y, p.z) {
                    if (fh - p.z).abs() < best {
                        best = (fh - p.z).abs();
                        h = fh;
                        on = true;
                    }
                }
            }
            let idx = iy * nxu + ix;
            if !on {
                spot[idx] = OFF;
                continue;
            }
            let body = geo.on_walkable_floor(x + PORTAL_BODY_METERS, y, h)
                && geo.on_walkable_floor(x - PORTAL_BODY_METERS, y, h)
                && geo.on_walkable_floor(x, y + PORTAL_BODY_METERS, h)
                && geo.on_walkable_floor(x, y - PORTAL_BODY_METERS, h);
            if !body {
                spot[idx] = TIGHT;
                continue;
            }
            let in_circle = same_level(p, h) && dist(x, y, p.x, p.y) < rf;
            any_in_circle |= in_circle;
            spot[idx] = if in_circle { IN_CIRCLE } else { FREE };
        }
    }
    // The circle takes nothing a body could stand on here.
    if !any_in_circle {
        return;
    }

    // The parts, with the circle cut out and, to tell what the portal does from what the room is
    // anyway, without.
    let parts_of = |cut: bool| -> (Vec<i32>, usize, Vec<usize>) {
        const UNSEEN: i32 = i32::MAX;
        let mut part: Vec<i32> = spot
            .iter()
            .map(|&s| {
                if s == FREE || (!cut && s == IN_CIRCLE) {
                    UNSEEN
                } else {
                    -1
                }
            })
            .collect();
        let mut sizes = Vec::new();
        let mut queue = VecDeque::new();
        for s in 0..part.len() {
            if part[s] != UNSEEN {
                continue;
            }
            let id = i32::try_from(sizes.len()).unwrap_or(i32::MAX - 1);
            let mut n = 0;
            part[s] = id;
            queue.push_back(s);
            while let Some(q) = queue.pop_front() {
                n += 1;
                let (qx, qy) = (q % nxu, q / nxu);
                let visit = |t: usize, part: &mut Vec<i32>, queue: &mut VecDeque<usize>| {
                    if part[t] == UNSEEN {
                        part[t] = id;
                        queue.push_back(t);
                    }
                };
                if qx > 0 {
                    visit(q - 1, &mut part, &mut queue);
                }
                if qx + 1 < nxu {
                    visit(q + 1, &mut part, &mut queue);
                }
                if qy > 0 {
                    visit(q - nxu, &mut part, &mut queue);
                }
                if qy + 1 < nyu {
                    visit(q + nxu, &mut part, &mut queue);
                }
            }
            sizes.push(n);
        }
        let count = sizes.len();
        (part, count, sizes)
    };
    let (cut_parts, parts, size) = parts_of(true);
    let (whole_parts, _, _) = parts_of(false);
    let part_ix = |v: i32| usize::try_from(v).ok();

    // Which parts each doorway reaches, with and without the circle, none for no floor data at its
    // spots. The sets are counted and asked only.
    // ORDER-OK: lookup and count only.
    let mut reach: Vec<Option<HashSet<i32>>> = Vec::with_capacity(doors.len());
    // ORDER-OK: lookup and count only.
    let mut reach_whole: Vec<HashSet<i32>> = Vec::with_capacity(doors.len());
    for &(c, nb) in &doors {
        let mut spots = Vec::new();
        if let Some(d) = geo.try_get_doorway(c, nb) {
            // Out of the room.
            let (ox, oy) = d.normal_from(c);
            let half = (d.width / 2.0 - OPENING_SIDE_MARGIN).max(0.0);
            let n = to_i32_f64((half / 0.3).ceil()).max(1);
            for i in -n..=n {
                let s = half * f64::from(i) / f64::from(n);
                spots.push((
                    d.x - ox * PORTAL_DOOR_INSET - oy * s,
                    d.y - oy * PORTAL_DOOR_INSET + ox * s,
                ));
            }
        } else if let (Some(a), Some(b)) = (graph.get(&c), graph.get(&nb)) {
            let (ax, ay) = (a.x, a.y);
            let (mx, my) = ((ax + b.x) * 0.5, (ay + b.y) * 0.5);
            let dl = dist(ax, ay, mx, my);
            spots.push(if dl > PORTAL_DOOR_INSET {
                (
                    mx + (ax - mx) / dl * PORTAL_DOOR_INSET,
                    my + (ay - my) / dl * PORTAL_DOOR_INSET,
                )
            } else {
                (ax, ay)
            });
        }
        // ORDER-OK: lookup and count only.
        let mut got: Option<HashSet<i32>> = None;
        // ORDER-OK: lookup and count only.
        let mut whole: HashSet<i32> = HashSet::new();
        for (sx, sy) in spots {
            let cx = to_i32_f64(((sx - min_x) / step).round_ties_even());
            let cy = to_i32_f64(((sy - min_y) / step).round_ties_even());
            for ddy in -1..=1 {
                for ddx in -1..=1 {
                    let (gx, gy) = (cx + ddx, cy + ddy);
                    if gx < 0 || gy < 0 || gx >= nx || gy >= ny {
                        continue;
                    }
                    let Ok(at) = usize::try_from(gy * nx + gx) else {
                        continue;
                    };
                    if spot[at] == OFF {
                        continue;
                    }
                    let g = got.get_or_insert_with(HashSet::new);
                    if cut_parts[at] >= 0 {
                        g.insert(cut_parts[at]);
                    }
                    if whole_parts[at] >= 0 {
                        whole.insert(whole_parts[at]);
                    }
                }
            }
        }
        reach.push(got);
        reach_whole.push(whole);
    }

    // The part kept.
    let start_here = cells.contains(&start_cell);
    let mut kept: i32 = -1;
    if let (true, Some(st)) = (start_here, start_at) {
        let mut best = f64::MAX;
        for (q, &cp) in cut_parts.iter().enumerate() {
            if cp < 0 {
                continue;
            }
            let dq = dist(
                min_x + coord(q % nxu) * step,
                min_y + coord(q / nxu) * step,
                st.0,
                st.1,
            );
            if dq < best {
                best = dq;
                kept = cp;
            }
        }
    }
    if kept < 0 {
        let mut doors_of = vec![0; parts];
        for got in reach.iter().flatten() {
            for &v in got {
                if let Some(i) = part_ix(v) {
                    doors_of[i] += 1;
                }
            }
        }
        let mut k: Option<usize> = None;
        for v in 0..parts {
            if k.is_none_or(|k| {
                doors_of[v] > doors_of[k] || (doors_of[v] == doors_of[k] && size[v] > size[k])
            }) {
                k = Some(v);
            }
        }
        kept = k.map_or(-1, |k| i32::try_from(k).unwrap_or(-1));
    }
    // The character's own part with no doorway, boxed in by the portal: only what the circle
    // covers is closed, it has to get out somehow.
    if start_here
        && kept >= 0
        && !reach
            .iter()
            .any(|g| g.as_ref().is_some_and(|g| g.contains(&kept)))
    {
        kept = -1;
    }
    let mut kept_whole = -1;
    if kept >= 0 {
        if let Some(q) = cut_parts.iter().position(|&cp| cp == kept) {
            kept_whole = whole_parts[q];
        }
    }

    for (i, &(c, nb)) in doors.iter().enumerate() {
        let shut = match &reach[i] {
            None => covered(c, nb),
            // Every spot it has is inside the circle.
            Some(got) if got.is_empty() => !reach_whole[i].is_empty(),
            // Cut off from the part kept by the circle.
            Some(got) if kept >= 0 => !got.contains(&kept) && reach_whole[i].contains(&kept_whole),
            // Nothing of the room is left to keep.
            Some(_) => !start_here,
        };
        if shut {
            close(c, nb);
        }
    }
}

/// The circle covers every spot of the opening a character passes through, half a metre in from
/// its sides, or with no opening known the midpoint of the two cell origins (`OpeningCovered`).
fn opening_covered(geo: Option<&DungeonGeometry>, a: &Node, b: &Node, p: &PatrolPortal) -> bool {
    if let Some(d) = geo.and_then(|g| g.try_get_doorway(a.cell, b.cell)) {
        if !same_level(p, d.z) {
            return false;
        }
        let half = (d.width / 2.0 - OPENING_SIDE_MARGIN).max(0.0);
        // Along the opening.
        let (ux, uy) = (-d.ny, d.nx);
        let n = to_i32_f64((half / 0.25).ceil()).max(1);
        for i in -n..=n {
            let s = half * f64::from(i) / f64::from(n);
            if dist(d.x + ux * s, d.y + uy * s, p.x, p.y) >= p.radius {
                return false;
            }
        }
        return true;
    }
    let (mx, my) = ((a.x + b.x) * 0.5, (a.y + b.y) * 0.5);
    same_level(p, f64::from(a.z + b.z) * 0.5) && dist(mx, my, p.x, p.y) < p.radius
}

/// The graph without the `closed` edges, a copy where there are any (`WithoutOpenings`). The start
/// keeps its edges when closing them all would leave it no way out.
// ORDER-OK: the closed edges are looked up only.
#[must_use]
pub fn without_openings<'a>(
    graph: &'a Graph,
    closed: &HashSet<u64>,
    start_cell: u32,
) -> Cow<'a, Graph> {
    if closed.is_empty() {
        return Cow::Borrowed(graph);
    }
    let mut keep_start = false;
    if let Some(s) = graph.get(&start_cell) {
        let (mut open, mut any) = (0, 0);
        for &nb in &s.neighbors {
            let Some(o) = graph.get(&nb) else {
                continue;
            };
            if is_drop_edge(s, o) {
                continue;
            }
            any += 1;
            if !closed.contains(&edge_key(start_cell, nb)) {
                open += 1;
            }
        }
        keep_start = any > 0 && open == 0;
    }
    let is_closed = |a: u32, b: u32| {
        closed.contains(&edge_key(a, b)) && !(keep_start && (a == start_cell || b == start_cell))
    };
    Cow::Owned(cut(graph, is_closed))
}

/// The graph without the openings of the shut `doors`, the start's too: the character can't walk
/// through one it stands behind.
// ORDER-OK: the closed edges are looked up only.
#[must_use]
pub fn without_doors<'a>(graph: &'a Graph, doors: &HashSet<u64>) -> Cow<'a, Graph> {
    if doors.is_empty() {
        return Cow::Borrowed(graph);
    }
    Cow::Owned(cut(graph, |a, b| doors.contains(&edge_key(a, b))))
}

/// A copy of the graph without the edges `is_closed` names.
fn cut(graph: &Graph, is_closed: impl Fn(u32, u32) -> bool) -> Graph {
    let mut g = graph.clone();
    for (&id, n) in &mut g {
        if n.neighbors.iter().any(|&nb| is_closed(id, nb)) {
            n.neighbors.retain(|&nb| !is_closed(id, nb));
        }
    }
    g
}

// ── Points and legs ─────────────────────────────────────────────────────────────────────────

/// Keeps the points and legs of `pts`, a loop when `closed`, out of every portal's circle
/// (`KeepOutOfPortals`): a point inside is moved out past the edge or dropped, a leg through one
/// bent round it. Returns the legs it could not bend, each the portal's index and the cell the leg
/// passes it in.
#[allow(clippy::too_many_arguments)]
pub fn keep_out_of_portals(
    pts: &mut Vec<PatrolPoint>,
    closed: bool,
    graph: &Graph,
    geo: Option<&DungeonGeometry>,
    portals: &[PatrolPortal],
    mut reports: Option<&mut Vec<PortalAvoidance>>,
    wall: f64,
    log: &mut PatrolLog,
) -> Vec<(usize, u32)> {
    let mut unresolved = Vec::new();
    if portals.is_empty() || pts.is_empty() {
        return unresolved;
    }

    // Points inside a circle.
    for (k, p) in portals.iter().enumerate() {
        let mut i = 0;
        while i < pts.len() {
            let pt = pts[i];
            if !inside(p, &pt) {
                i += 1;
                continue;
            }
            let n = pts.len();
            let prev = (n > 1 && (i > 0 || closed)).then(|| pts[(i + n - 1) % n]);
            let next = (n > 1 && (i + 1 < n || closed)).then(|| pts[(i + 1) % n]);
            if let Some((mx, my, mz)) =
                try_move_out(geo, p, portals, &pt, prev.as_ref(), next.as_ref(), wall)
            {
                pts[i].x = mx;
                pts[i].y = my;
                pts[i].z = mz;
                log.note_why(&pt, "moved-out-of-portal");
                if let Some(r) = reports.as_deref_mut().and_then(|r| r.get_mut(k)) {
                    r.moved += 1;
                }
                i += 1;
            } else {
                pts.remove(i);
                if let Some(r) = reports.as_deref_mut().and_then(|r| r.get_mut(k)) {
                    r.dropped += 1;
                }
                if pts.is_empty() {
                    return unresolved;
                }
            }
        }
    }

    // Legs through a circle. A leg is known by its two points and the portal.
    // ORDER-OK: lookup only.
    let mut failed: HashSet<(u32, u32, usize)> = HashSet::new();
    let mut budget = 8 * i64::try_from(pts.len()).unwrap_or(0) + 64;
    let mut at = 0;
    while pts.len() >= 2 && at < if closed { pts.len() } else { pts.len() - 1 } {
        let a = pts[at];
        let b = pts[(at + 1) % pts.len()];
        let mut worst: Option<usize> = None;
        let (mut worst_d, mut worst_t) = (f64::MAX, 0.0);
        for (k, p) in portals.iter().enumerate() {
            let (d, t) = leg_distance(p, &a, &b);
            if d < p.radius - PORTAL_EPS && d < worst_d && !failed.contains(&(a.id, b.id, k)) {
                worst = Some(k);
                worst_d = d;
                worst_t = t;
            }
        }
        let Some(worst) = worst else {
            at += 1;
            continue;
        };
        let can = budget > 0;
        budget -= 1;
        if can {
            if let Some(corners) = try_bend(geo, &a, &b, &portals[worst], portals, wall, log) {
                let rest = pts.split_off(at + 1);
                pts.extend(corners);
                pts.extend(rest);
                if let Some(r) = reports.as_deref_mut().and_then(|r| r.get_mut(worst)) {
                    r.bent += 1;
                }
                // The first new leg next: another portal may be in its way.
                continue;
            }
        }
        failed.insert((a.id, b.id, worst));
        let spot = (
            a.x + (b.x - a.x) * worst_t,
            a.y + (b.y - a.y) * worst_t,
            a.z + (b.z - a.z) * worst_t,
        );
        unresolved.push((worst, cell_at_xyz(graph, geo, spot.0, spot.1, spot.2)));
    }
    unresolved
}

/// The legs of the walk as laid, known by their two points, each with its ends' positions
/// (`LegsOf`).
// ORDER-OK: lookup only.
type Legs = HashMap<(u32, u32), [f64; 6]>;

fn legs_of(pts: &[PatrolPoint], loop_: bool) -> Legs {
    // ORDER-OK: lookup only.
    let mut legs: Legs = HashMap::new();
    for i in 0..pts.len() {
        if i + 1 >= pts.len() && !loop_ {
            break;
        }
        let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
        legs.insert((a.id, b.id), [a.x, a.y, a.z, b.x, b.y, b.z]);
    }
    legs
}

/// Walks round what the cells place each leg of `pts` that is not as it was laid, every new leg
/// kept out of the circles (`WalkPortalLegsRoundObjects`). A leg with no such way round stays.
/// Returns how many legs were walked round.
fn walk_portal_legs_round_objects(
    pts: &mut Vec<PatrolPoint>,
    loop_: bool,
    geo: &DungeonGeometry,
    portals: &[PatrolPortal],
    as_laid: &Legs,
    log: &mut PatrolLog,
) -> i32 {
    if geo.placed_count() == 0 || pts.len() < 2 {
        return 0;
    }
    let mut walked = 0;
    let keeps = |p: &PatrolPoint, q: &PatrolPoint| portal_leg_clear(None, portals, p, q);
    let mut i = 0;
    while i < pts.len() {
        if i + 1 >= pts.len() && !loop_ {
            break;
        }
        let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
        if as_laid
            .get(&(a.id, b.id))
            .is_some_and(|w| *w == [a.x, a.y, a.z, b.x, b.y, b.z])
        {
            i += 1;
            continue;
        }
        if !leg_meets_placed(geo, a.x, a.y, a.z, b.x, b.y, b.z) {
            i += 1;
            continue;
        }
        let mut leg = vec![a, b];
        if walk_round_holes(&mut leg, geo, true, Some(&keeps), log) == 0 {
            i += 1;
            continue;
        }
        let corners: Vec<PatrolPoint> = leg[1..leg.len() - 1].to_vec();
        for c in &corners {
            log.tag(*c, "object-round");
            log.note_why(c, "round-object-by-portal");
        }
        let n = corners.len();
        let rest = pts.split_off(i + 1);
        pts.extend(corners);
        pts.extend(rest);
        i += n + 1;
        walked += 1;
    }
    walked
}

/// Where a character standing at `(px, py, pz)` inside a portal's circle walks first: just past
/// the edge on walkable floor with some clearance, a straight walk through no wall, out of every
/// circle (`PortalWalkOut`). `None` when it stands in none or no such spot is found. One standing
/// on the portal itself heads for the doorways of `start_cell`.
#[allow(clippy::too_many_arguments)]
pub fn portal_walk_out(
    geo: Option<&DungeonGeometry>,
    portals: &[PatrolPortal],
    px: f64,
    py: f64,
    pz: f64,
    wall: f64,
    mut reports: Option<&mut Vec<PortalAvoidance>>,
    graph: Option<&Graph>,
    start_cell: u32,
    log: &mut PatrolLog,
) -> Option<PatrolPoint> {
    let mut here = log.point(px, py, pz, false);
    let mut result = None;
    // Out of one circle can be into the next, portals side by side.
    for pass in 0..3 {
        let Some(k) = portals.iter().position(|p| inside(p, &here)) else {
            break;
        };
        if let Some(r) = reports.as_deref_mut().and_then(|r| r.get_mut(k)) {
            r.start_inside = true;
        }
        let p = &portals[k];
        let spot = walk_out_spot(
            geo,
            portals,
            p,
            here.x,
            here.y,
            here.z,
            wall,
            graph,
            if pass == 0 { start_cell } else { 0 },
        );
        let Some((sx, sy, sz)) = spot else {
            // No checked spot: built from here rather than walk into a wall.
            if let Some(r) = reports.as_deref_mut().and_then(|r| r.get_mut(k)) {
                r.no_walk_out = true;
            }
            break;
        };
        let q = log.point(sx, sy, sz, false);
        here = log.tag(q, "portal-lead");
        log.note_why(&here, "out-of-portal");
        result = Some(here);
    }
    result
}

/// The spot a walk out of portal `p` goes to, or `None` (`WalkOutSpot`).
#[allow(clippy::too_many_arguments)]
fn walk_out_spot(
    geo: Option<&DungeonGeometry>,
    portals: &[PatrolPortal],
    p: &PatrolPortal,
    hx: f64,
    hy: f64,
    hz: f64,
    wall: f64,
    graph: Option<&Graph>,
    start_cell: u32,
) -> Option<(f64, f64, f64)> {
    let d = dist(hx, hy, p.x, p.y);
    let away = if d > 0.05 {
        atan2(hy - p.y, hx - p.x)
    } else {
        0.0
    };
    // The headings that matter, best first: away from the portal, or standing on it the start's
    // doorways.
    let mut prefer = Vec::new();
    if let (true, Some(geo), Some(node)) = (
        d < WALK_OUT_ON_TOP_METERS && start_cell != 0,
        geo,
        graph.and_then(|g| g.get(&start_cell)),
    ) {
        for &nb in &node.neighbors {
            if let Some(door) = geo.try_get_doorway(start_cell, nb) {
                if same_level(p, door.z) && dist(door.x, door.y, p.x, p.y) > 0.05 {
                    prefer.push(atan2(door.y - p.y, door.x - p.x));
                }
            }
        }
    }
    if prefer.is_empty() {
        prefer.push(away);
    }
    let steps = to_i32_f64((360.0 / WALK_OUT_STEP_DEG).round_ties_even());
    let mut headings: Vec<(f64, f64)> = Vec::new();
    for i in 0..steps {
        let ang = f64::from(i) * WALK_OUT_STEP_DEG * std::f64::consts::PI / 180.0;
        let mut off = f64::MAX;
        for &pr in &prefer {
            off = off.min(ieee_remainder(ang - pr, 2.0 * std::f64::consts::PI).abs());
        }
        headings.push((ang, off));
    }
    // Each preferred heading exactly, too.
    for &pr in &prefer {
        headings.push((pr, 0.0));
    }
    net_sort_by(&mut headings, &|a: &(f64, f64), b: &(f64, f64)| {
        net_cmp(a.1, b.1)
    });

    for clear_min in [wall.min(PORTAL_CORNER_CLEAR_MIN), PORTAL_LEG_WALK_MIN] {
        for &(ang, _) in &headings {
            for extra in WALK_OUT_EXTRA {
                let want = p.radius + PORTAL_POINT_OUT + extra;
                let (cx, cy) = (p.x + cos(ang) * want, p.y + sin(ang) * want);
                let mut cz = hz;
                if let Some(geo) = geo {
                    if let Some(h) = geo.try_floor_height(cx, cy, hz, 1.5) {
                        cz = h;
                    }
                    if !geo.on_walkable_floor(cx, cy, cz)
                        || geo.clearance_memo(cx, cy, cz, wall + 0.5) < clear_min
                    {
                        continue;
                    }
                    // Through a wall.
                    if geo.leg_clearance(hx, hy, hz, cx, cy, cz, 1.0, 0.3).0 < 0.1 {
                        continue;
                    }
                }
                if inside_any(portals, cx, cy, cz) {
                    continue;
                }
                return Some((cx, cy, cz));
            }
        }
    }
    None
}

/// The corners to walk from `from`, the character or where it walked out to, to the route's first
/// point `first` so the way keeps out of the portals (`PortalLeadIn`). Empty when the straight walk
/// is clear.
#[allow(clippy::too_many_arguments)]
pub fn portal_lead_in(
    graph: &Graph,
    geo: Option<&DungeonGeometry>,
    portals: &[PatrolPortal],
    from: &PatrolPoint,
    first: &PatrolPoint,
    wall: f64,
    reports: Option<&mut Vec<PortalAvoidance>>,
    log: &mut PatrolLog,
) -> Vec<PatrolPoint> {
    let mut legs = vec![*from, *first];
    keep_out_of_portals(&mut legs, false, graph, geo, portals, reports, wall, log);
    let mut lead = Vec::new();
    for p in legs {
        if p.id == from.id || p.id == first.id {
            continue;
        }
        lead.push(log.tag(p, "portal-lead"));
    }
    lead
}

/// The least level distance from the portal to the route's points and legs on its level,
/// infinite when none is (`NearestApproach`).
#[must_use]
pub fn nearest_approach(pts: &[PatrolPoint], closed: bool, p: &PatrolPortal) -> f64 {
    let mut best = f64::INFINITY;
    for i in 0..pts.len() {
        if same_level(p, pts[i].z) {
            best = best.min(dist(pts[i].x, pts[i].y, p.x, p.y));
        }
        if i + 1 < pts.len() || (closed && pts.len() > 1) {
            best = best.min(leg_distance(p, &pts[i], &pts[(i + 1) % pts.len()]).0);
        }
    }
    best
}

/// A point inside the circle moved out past its edge (`TryMoveOut`): straight away from the
/// portal, else turned up to 90 degrees either way, on walkable floor with some clearance, out of
/// every circle, the legs to its neighbours walkable, at most 2.5 m from where it was. Too deep in
/// for that, back along a leg to where it leaves the circle.
#[allow(clippy::too_many_arguments)]
fn try_move_out(
    geo: Option<&DungeonGeometry>,
    p: &PatrolPortal,
    all: &[PatrolPortal],
    pt: &PatrolPoint,
    prev: Option<&PatrolPoint>,
    next: Option<&PatrolPoint>,
    wall: f64,
) -> Option<(f64, f64, f64)> {
    let (x0, y0, z0) = (pt.x, pt.y, pt.z);
    let d = dist(x0, y0, p.x, p.y);
    let (ux, uy) = if d > 0.05 {
        ((x0 - p.x) / d, (y0 - p.y) / d)
    } else {
        let toward = prev.or(next);
        let (mut tx, mut ty) = toward.map_or((1.0, 0.0), |t| (t.x - p.x, t.y - p.y));
        let mut tl = (tx * tx + ty * ty).sqrt();
        if tl < 0.05 {
            tx = 1.0;
            ty = 0.0;
            tl = 1.0;
        }
        (tx / tl, ty / tl)
    };
    let want = p.radius + PORTAL_POINT_OUT;
    for deg in [0.0, 20.0, -20.0, 40.0, -40.0, 60.0, -60.0, 90.0, -90.0] {
        let a = deg * std::f64::consts::PI / 180.0;
        let (c, s) = (cos(a), sin(a));
        let (vx, vy) = (ux * c - uy * s, ux * s + uy * c);
        let (cx, cy) = (p.x + vx * want, p.y + vy * want);
        let mut cz = z0;
        if dist(cx, cy, x0, y0) > PORTAL_MOVE_MAX {
            continue;
        }
        if let Some(geo) = geo {
            if let Some(h) = geo.try_floor_height(cx, cy, z0, 1.5) {
                cz = h;
            }
            if !geo.on_walkable_floor(cx, cy, cz)
                || geo.clearance_memo(cx, cy, cz, wall + 0.5) < wall.min(PORTAL_CORNER_CLEAR_MIN)
            {
                continue;
            }
        }
        if inside_any(all, cx, cy, cz) {
            continue;
        }
        if let Some(geo) = geo {
            let cand = PatrolPoint {
                x: cx,
                y: cy,
                z: cz,
                doorway: false,
                id: 0,
            };
            if prev.is_some_and(|pv| !leg_walkable(geo, pv, &cand))
                || next.is_some_and(|nx| !leg_walkable(geo, &cand, nx))
            {
                continue;
            }
        }
        return Some((cx, cy, cz));
    }

    // Too deep in for that: back along a leg to a neighbour, to where it leaves the circle, the
    // nearer of the two.
    let mut best_move = f64::MAX;
    let mut found = None;
    for nb in [prev, next].into_iter().flatten() {
        let (bx, by, bz) = (nb.x, nb.y, nb.z);
        let (dx, dy) = (bx - x0, by - y0);
        let len = (dx * dx + dy * dy).sqrt();
        // The neighbour inside too goes as well.
        if len < 1e-6 || dist(bx, by, p.x, p.y) < want {
            continue;
        }
        // The first t along pt to nb at `want` from the portal.
        let (fx, fy, ex, ey) = (x0 - p.x, y0 - p.y, dx / len, dy / len);
        let bq = fx * ex + fy * ey;
        let cq = fx * fx + fy * fy - want * want;
        let disc = bq * bq - cq;
        if disc < 0.0 {
            continue;
        }
        let t = -bq + disc.sqrt();
        if t <= 0.0 || t > len {
            continue;
        }
        let (cx, cy) = (x0 + ex * t, y0 + ey * t);
        let mut cz = z0 + (bz - z0) * (t / len);
        if let Some(h) = geo.and_then(|g| g.try_floor_height(cx, cy, cz, 1.5)) {
            cz = h;
        }
        if inside_any(all, cx, cy, cz) || t >= best_move {
            continue;
        }
        best_move = t;
        found = Some((cx, cy, cz));
    }
    found
}

/// The leg `a`-`b` bent round the circle (`TryBend`): corners on a slightly bigger circle, each
/// leg a tangent of it, the shorter way round first, every corner on walkable floor with some
/// clearance and out of every circle, every new leg walkable.
fn try_bend(
    geo: Option<&DungeonGeometry>,
    a: &PatrolPoint,
    b: &PatrolPoint,
    p: &PatrolPortal,
    all: &[PatrolPortal],
    wall: f64,
    log: &mut PatrolLog,
) -> Option<Vec<PatrolPoint>> {
    let (ax, ay, az, bx, by, bz) = (a.x, a.y, a.z, b.x, b.y, b.z);
    let (da, db) = (dist(ax, ay, p.x, p.y), dist(bx, by, p.x, p.y));
    // An end inside is not a bend's job.
    if da < p.radius - PORTAL_EPS || db < p.radius - PORTAL_EPS {
        return None;
    }
    let (ang_a, ang_b) = (atan2(ay - p.y, ax - p.x), atan2(by - p.y, bx - p.x));
    let pi = std::f64::consts::PI;
    for extra in PORTAL_BEND_OUT {
        let rb = p.radius + extra;
        let off_a = if da > rb { acos(rb / da) } else { 0.0 };
        let off_b = if db > rb { acos(rb / db) } else { 0.0 };
        let mut ways: Vec<(f64, f64, f64)> = Vec::with_capacity(2);
        for side in [1.0, -1.0] {
            let start = ang_a + side * off_a;
            let end = ang_b - side * off_b;
            let sweep = if side > 0.0 {
                wrap_2pi(end - start)
            } else {
                wrap_2pi(start - end)
            };
            // All the way round is never the way.
            if sweep > 1.5 * pi {
                continue;
            }
            ways.push((side, start, sweep));
        }
        net_sort_by(&mut ways, &|u: &(f64, f64, f64), v: &(f64, f64, f64)| {
            net_cmp(u.2, v.2)
        });
        for (side, start, sweep) in ways {
            let n = to_i32_f64((sweep / (PORTAL_BEND_STEP_DEG * pi / 180.0) - 1e-9).ceil()).max(1);
            let step = sweep / f64::from(n);
            let r = rb / cos(step / 2.0);
            let mut list: Vec<(f64, f64, f64)> = Vec::new();
            let mut ok = true;
            for j in 0..n {
                let ang = start + side * step * (f64::from(j) + 0.5);
                let (cx, cy) = (p.x + cos(ang) * r, p.y + sin(ang) * r);
                let z_ref = az + (bz - az) * along(ax, ay, bx, by, cx, cy);
                let mut cz = z_ref;
                if let Some(geo) = geo {
                    if let Some(h) = geo.try_floor_height(cx, cy, z_ref, 1.5) {
                        cz = h;
                    }
                    ok = geo.on_walkable_floor(cx, cy, cz)
                        && geo.clearance_memo(cx, cy, cz, wall + 0.5)
                            >= wall.min(PORTAL_CORNER_CLEAR_MIN);
                }
                ok = ok && !inside_any(all, cx, cy, cz);
                if !ok {
                    break;
                }
                list.push((cx, cy, cz));
            }
            if !ok {
                continue;
            }
            let as_point = |(x, y, z): (f64, f64, f64)| PatrolPoint {
                x,
                y,
                z,
                doorway: false,
                id: 0,
            };
            let mut from = *a;
            for c in list
                .iter()
                .copied()
                .map(as_point)
                .chain(std::iter::once(*b))
            {
                if leg_distance(p, &from, &c).0 < p.radius - PORTAL_EPS
                    || geo.is_some_and(|g| !leg_walkable(g, &from, &c))
                {
                    ok = false;
                    break;
                }
                from = c;
            }
            if !ok {
                continue;
            }
            let corners = list
                .into_iter()
                .map(|(x, y, z)| {
                    let c = log.point(x, y, z, false);
                    let c = log.tag(c, "portal-bend");
                    log.note_why(&c, "round-portal");
                    c
                })
                .collect();
            return Some(corners);
        }
    }
    None
}

// ── Helpers ─────────────────────────────────────────────────────────────────────────────────

fn same_level(p: &PatrolPortal, z: f64) -> bool {
    (z - p.z).abs() <= PORTAL_LEVEL_BAND
}

fn inside(p: &PatrolPortal, pt: &PatrolPoint) -> bool {
    same_level(p, pt.z) && dist(pt.x, pt.y, p.x, p.y) < p.radius - PORTAL_EPS
}

/// The straight walk `a`-`b` keeps out of every portal's circle and, with the map, is walkable
/// (`PortalLegClear`).
#[must_use]
pub fn portal_leg_clear(
    geo: Option<&DungeonGeometry>,
    portals: &[PatrolPortal],
    a: &PatrolPoint,
    b: &PatrolPoint,
) -> bool {
    portals
        .iter()
        .all(|p| leg_distance(p, a, b).0 >= p.radius - PORTAL_EPS)
        && geo.is_none_or(|g| leg_walkable(g, a, b))
}

/// `(x, y, z)` is inside the portal's circle on its level (`InsidePortal`).
#[must_use]
pub fn inside_portal(p: &PatrolPortal, x: f64, y: f64, z: f64) -> bool {
    same_level(p, z) && dist(x, y, p.x, p.y) < p.radius - PORTAL_EPS
}

fn inside_any(all: &[PatrolPortal], x: f64, y: f64, z: f64) -> bool {
    all.iter().any(|q| inside_portal(q, x, y, z))
}

/// The least level distance from the portal to the leg `a`-`b` over the part of the leg on its
/// level, infinite when none is, and where along the leg (`LegDistance`).
#[must_use]
pub fn leg_distance(p: &PatrolPortal, a: &PatrolPoint, b: &PatrolPoint) -> (f64, f64) {
    let (ax, ay, az, bx, by, bz) = (a.x, a.y, a.z, b.x, b.y, b.z);
    let (dx, dy) = (bx - ax, by - ay);
    let l2 = dx * dx + dy * dy;
    let t = if l2 < 1e-12 {
        0.0
    } else {
        (((p.x - ax) * dx + (p.y - ay) * dy) / l2).clamp(0.0, 1.0)
    };
    let d = dist(ax + dx * t, ay + dy * t, p.x, p.y);
    if same_level(p, az + (bz - az) * t) {
        return (d, t);
    }
    // All of it above or below.
    if same_level(p, az) == same_level(p, bz) && !same_level(p, az) && (az - p.z) * (bz - p.z) > 0.0
    {
        return (f64::INFINITY, t);
    }
    // Off its level at the nearest spot: the nearest spot of the leg that is on it, a ramp.
    let n = to_i32_f64((l2.sqrt() / 0.5).ceil()).clamp(8, 200);
    let (mut best, mut best_t) = (f64::INFINITY, t);
    for i in 0..=n {
        let s = f64::from(i) / f64::from(n);
        if !same_level(p, az + (bz - az) * s) {
            continue;
        }
        let ds = dist(ax + dx * s, ay + dy * s, p.x, p.y);
        if ds < best {
            best = ds;
            best_t = s;
        }
    }
    (best, best_t)
}

/// On the floor and through no wall, the leg's least clearance at least a quarter metre
/// (`LegWalkable`).
fn leg_walkable(geo: &DungeonGeometry, a: &PatrolPoint, b: &PatrolPoint) -> bool {
    geo.leg_clearance(a.x, a.y, a.z, b.x, b.y, b.z, 1.0, 0.3).0 >= PORTAL_LEG_WALK_MIN
}

/// Where `(x, y)` projects onto the segment `a`-`b`, 0 to 1 (`Along`).
fn along(ax: f64, ay: f64, bx: f64, by: f64, x: f64, y: f64) -> f64 {
    let (dx, dy) = (bx - ax, by - ay);
    let l2 = dx * dx + dy * dy;
    if l2 < 1e-12 {
        0.0
    } else {
        (((x - ax) * dx + (y - ay) * dy) / l2).clamp(0.0, 1.0)
    }
}

fn wrap_2pi(a: f64) -> f64 {
    let two_pi = 2.0 * std::f64::consts::PI;
    let a = a % two_pi;
    if a < 0.0 {
        a + two_pi
    } else {
        a
    }
}

fn dist(ax: f64, ay: f64, bx: f64, by: f64) -> f64 {
    ((ax - bx) * (ax - bx) + (ay - by) * (ay - by)).sqrt()
}
