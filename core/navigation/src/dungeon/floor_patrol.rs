//! The patrol on the floor map, ported from RynthAi's `DungeonPathfinder.FloorPatrol.cs`
//! (2026-12-15).
//!
//! What to look at is planned as before: the coverage setting, dead ends left out, the sweep's
//! stops and its tour, or every doorway once. Where the walk goes is the floor map's
//! ([`FloorMap`]): the cells that can be walked to from where the character stands, which of them
//! really join, and the walk between one stop and the next, down the middle of corridors and wide
//! round corners, up and down whatever floor there is. Portals, lava and openings it couldn't get
//! through are kept out of the same walk. So a point is always on floor the character gets to, and
//! the leg to the next one can always be walked.

use std::borrow::Cow;
use std::collections::VecDeque;
use std::sync::Arc;

// ORDER-OK: lookup only, the closed openings and the rooms looked into are asked, never walked.
use std::collections::HashSet;

use super::floor_map::{Avoid, CellFloor, FloorMap};
use super::geometry::{edge_key, DungeonGeometry};
use super::graph::{Graph, Node};
use super::known_hazards::FLOOR_BERTH;
use super::options::{DungeonPatrolOptions, PatrolCoverage};
use super::order::{net_cmp, net_sort_by, NetMap, NetSet};
use super::pathfinder::{
    get_main_route_nodes, reachable_and_core, CellSet, Hazards, LaidRoute, PatrolLog, PatrolPoint,
};
use super::portals::{nearest_approach, PatrolPortal, PortalAvoidance, PORTAL_KEEP_OUT_DEFAULT};
use super::rooms::{
    append, build_rooms, drop_collinear, room_spread_meters, room_walk, DungeonRooms,
};
use super::sweep::{sweep_tour, Pos};
use super::RouteShape;

/// A point with less room than this round it is gone to exactly, no corner cut there
/// (`TightClear`, `NavPoint.Doorway`).
const TIGHT_CLEAR: f64 = 1.2;

/// The floor reached from the character: the map, what is kept out of, and the cells on it
/// (`FloorWalk`).
struct FloorWalk<'a> {
    map: Arc<FloorMap>,
    /// What is kept out of, each trap by the least berth ([`FLOOR_BERTH`]).
    avoid: Avoid<'a>,
    /// Which of [`Self::avoid`]'s circles are traps.
    trap: Vec<bool>,
    /// [`Self::avoid`] with the wider berth round the traps, the way taken where there is room.
    wide: Option<Avoid<'a>>,
    /// With traps crossed where there is no way round ([`DungeonPatrolOptions::traverse_traps`]):
    /// [`Self::avoid`] without the traps' circles, the way taken where that one has none. The
    /// cells' lap bends its legs round a trap where it can and crosses it where it can't (Pyreal
    /// 0.5.3, the Tusker Tunnels' plate pair); the floor map has no cost, so it asks twice.
    soft: Option<Avoid<'a>>,
    start: usize,
    cells: NetMap<u32, CellFloor>,
    /// The cells that can be walked to, joined where the floor joins them.
    graph: Graph,
    wall: f64,
}

impl<'a> FloorWalk<'a> {
    /// The way from spot `a` to `b` keeping out of everything, wide of the traps where there is
    /// room, else (traps crossed) over the traps it has no way round and round the rest; with
    /// what it kept out of, for the pull.
    fn path(&self, a: usize, b: usize, wall: f64) -> Option<(Vec<usize>, Cow<'_, Avoid<'a>>)> {
        for v in self.wide.iter().chain([&self.avoid]) {
            if let Some(p) = self.map.path(a, b, wall, Some(v)) {
                return Some((p, Cow::Borrowed(v)));
            }
        }
        let soft = self.soft.as_ref()?;
        let over = self.map.path(a, b, wall, Some(soft))?;
        let crossed = |c: &(f64, f64, f64, f64)| {
            over.iter().any(|&k| {
                let (x, y, z) = self.map.at(k);
                (z - c.2).abs() <= Avoid::LEVEL_BAND
                    && (x - c.0) * (x - c.0) + (y - c.1) * (y - c.1) < c.3 * c.3
            })
        };
        let mut rest = self.avoid.clone();
        rest.circles = self
            .avoid
            .circles
            .iter()
            .zip(&self.trap)
            .filter(|(c, trap)| !(**trap && crossed(c)))
            .map(|(c, _)| *c)
            .collect();
        if rest.circles.len() > soft.circles.len() {
            if let Some(p) = self.map.path(a, b, wall, Some(&rest)) {
                return Some((p, Cow::Owned(rest)));
            }
        }
        Some((over, Cow::Borrowed(soft)))
    }
}

/// A floor's height as a route point carries it (`RouteZ`). Exactly 0 there means "not recorded"
/// to RynthAi's nav and is read as the character's own level, and 0 is the main floor of a great
/// many dungeons: from a landing 6 m over it the nav went for the landing. So that floor is
/// written a centimetre up.
#[must_use]
pub fn route_z(z: f64) -> f64 {
    if z.abs() < 0.01 {
        0.01
    } else {
        z
    }
}

/// Where the character stands on the map, and what is kept out of (`WalkStart`).
#[allow(clippy::too_many_arguments)]
fn walk_start<'a>(
    graph: &Graph,
    start_cell: u32,
    hazards: Hazards<'a>,
    geo: &DungeonGeometry,
    wall: f64,
    portals: &[PatrolPortal],
    start_at: Option<(f64, f64, f64)>,
    traverse_traps: bool,
) -> Option<FloorWalk<'a>> {
    let map = geo.floor_map()?;
    let mut avoid = Avoid {
        cells: hazards.filter(|h| !h.is_empty()),
        circles: Vec::new(),
        openings: openings_closed_in(graph, geo),
    };
    // A trap's berth never takes in where the character stands: the way out of it is walked.
    let radius = |p: &PatrolPortal, berth: f64| {
        let r = if p.radius > 0.0 && p.radius.is_finite() {
            p.radius
        } else {
            PORTAL_KEEP_OUT_DEFAULT
        };
        let from = start_at
            .filter(|s| (s.2 - p.z).abs() <= Avoid::LEVEL_BAND)
            .map_or(f64::MAX, |s| {
                ((s.0 - p.x).powi(2) + (s.1 - p.y).powi(2)).sqrt()
            });
        let wide = (r + berth).min((from - 0.1).max(r));
        (p.x, p.y, p.z, if p.trap { wide } else { r })
    };
    avoid.circles = portals.iter().map(|p| radius(p, FLOOR_BERTH[1])).collect();
    let trap: Vec<bool> = portals.iter().map(|p| p.trap).collect();
    let wide = trap.contains(&true).then(|| Avoid {
        cells: avoid.cells,
        circles: portals.iter().map(|p| radius(p, FLOOR_BERTH[0])).collect(),
        openings: avoid.openings.clone(),
    });
    let soft = (traverse_traps && portals.iter().any(|p| p.trap)).then(|| Avoid {
        cells: avoid.cells,
        circles: avoid
            .circles
            .iter()
            .zip(portals)
            .filter(|(_, p)| !p.trap)
            .map(|(c, _)| *c)
            .collect(),
        openings: avoid.openings.clone(),
    });
    let mut start = start_at.and_then(|(x, y, z)| map.stand(x, y, z, 3.0, 2.0));
    if start.is_none() {
        if let Some((x, y, z)) = geo.try_cell_floor_centre(start_cell) {
            start = map.stand(x, y, z, 4.0, 3.0);
        }
    }
    if start.is_none() {
        if let Some(n) = graph.get(&start_cell) {
            start = map.stand(n.x, n.y, f64::from(n.z), 5.0, 4.0);
        }
    }
    Some(FloorWalk {
        map,
        avoid,
        trap,
        wide,
        soft,
        start: start?,
        cells: NetMap::new(),
        graph: Graph::new(),
        wall,
    })
}

/// [`walk_start`], with the cells walked to and the graph of how their floors join (`WalkFrom`).
/// The graph is in cell order where RynthAi's is in the order the floor map reached the cells;
/// each cell's neighbours are in the floor map's order.
#[allow(clippy::too_many_arguments)]
fn walk_from<'a>(
    graph: &Graph,
    start_cell: u32,
    hazards: Hazards<'a>,
    geo: &DungeonGeometry,
    wall: f64,
    portals: &[PatrolPortal],
    start_at: Option<(f64, f64, f64)>,
    traverse_traps: bool,
) -> Option<FloorWalk<'a>> {
    let mut w = walk_start(
        graph,
        start_cell,
        hazards,
        geo,
        wall,
        portals,
        start_at,
        traverse_traps,
    )?;
    // What lies past a trap with no way round is on the lap when traps are crossed.
    let reach = w.soft.as_ref().unwrap_or(&w.avoid);
    let reached = w.map.reach(w.start, Some(reach));
    let (cells, joins) = w.map.cells_of(&reached, Some(reach));
    let mut g = Graph::new();
    for c in cells.keys() {
        let Some(n) = graph.get(&c) else {
            continue;
        };
        g.insert(
            c,
            Node {
                cell: c,
                x: n.x,
                y: n.y,
                z: n.z,
                neighbors: Vec::new(),
                visible: n.visible.clone(),
                on_floor: true,
            },
        );
    }
    for (c, to) in joins.iter() {
        if !g.contains_key(&c) {
            continue;
        }
        let nbs: Vec<u32> = to.iter().filter(|b| g.contains_key(b)).collect();
        if let Some(n) = g.get_mut(&c) {
            n.neighbors.extend(nbs);
        }
    }
    w.cells = cells;
    w.graph = g;
    Some(w)
}

/// The cells walkable on the floor map from where the character stands, joined where their
/// floors join (each [`Node::on_floor`], with its visible-cell list), and the cell the
/// character's floor spot is in: [`walk_from`]'s graph, for the dungeon hunt's walking distances
/// (RynthAi's hunt walks its cell graph; the floor's joins count stairs and ramps the cells'
/// portals don't show). `None` without a map or a floor under the character.
#[allow(clippy::too_many_arguments)]
pub(crate) fn floor_graph(
    graph: &Graph,
    start_cell: u32,
    hazards: Hazards<'_>,
    geo: &DungeonGeometry,
    wall: f64,
    portals: &[PatrolPortal],
    start_at: Option<(f64, f64, f64)>,
    traverse_traps: bool,
) -> Option<(Graph, u32)> {
    let w = walk_from(
        graph,
        start_cell,
        hazards,
        geo,
        wall,
        portals,
        start_at,
        traverse_traps,
    )?;
    let at = w.map.cell_of(w.start);
    let g = w.graph;
    g.contains_key(&at).then_some((g, at))
}

/// The openings `graph` has closed that the dungeon's own has: a door it couldn't open,
/// something in the way it couldn't get through (`OpeningsClosedIn`). `None` when there are
/// none, or the dungeon's own graph isn't known.
// ORDER-OK: lookup only.
fn openings_closed_in(graph: &Graph, geo: &DungeonGeometry) -> Option<HashSet<u64>> {
    let whole = geo.whole_neighbors();
    // ORDER-OK: lookup only.
    let mut closed: Option<HashSet<u64>> = None;
    for (&cell, nbs) in whole {
        let Some(now) = graph.get(&cell) else {
            continue;
        };
        if now.neighbors.len() == nbs.len() {
            continue;
        }
        for &nb in nbs {
            if !now.neighbors.contains(&nb) {
                closed
                    .get_or_insert_with(HashSet::new)
                    .insert(edge_key(cell, nb));
            }
        }
    }
    closed
}

/// The patrol laid on the floor map (`BuildFloorPatrol`); `None` when it is turned off, there is
/// no map, or the floor the character stands on leads nowhere on it: the caller lays it on the
/// cells then (0x02AB's start room is left by a gap the size of a body, too fine for the map).
/// A route with no points when there is nothing on the map to go round.
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_floor_patrol(
    graph: &Graph,
    start_cell: u32,
    hazards: Hazards<'_>,
    geo: &DungeonGeometry,
    o: &DungeonPatrolOptions,
    portals: &[PatrolPortal],
    start_at: Option<(f64, f64, f64)>,
    log: &mut PatrolLog,
) -> Option<LaidRoute> {
    if !log.floor_patrol_enabled {
        return None;
    }
    let w = walk_from(
        graph,
        start_cell,
        hazards,
        geo,
        o.wall_clearance,
        portals,
        start_at,
        o.traverse_traps,
    )?;
    if w.cells.len() < 2 {
        return None;
    }
    let at = w.map.cell_of(w.start);
    if !w.graph.contains_key(&at) {
        return None;
    }
    let mut route = LaidRoute::new(RouteShape::Circular);

    // Dead ends are judged from the part of the dungeon that goes round, not from where the
    // character happens to stand: arriving in a closet doesn't make the closet part of every lap.
    let root = lap_root(&w.graph, at);
    let rooms = build_rooms(&w.graph, geo, None, true);
    let main_route = get_main_route_nodes(&w.graph, root, None, Some(o), Some(&rooms), log);

    let mut visits = if o.coverage == PatrolCoverage::Sweep {
        sweep_visits(&w, root, &main_route, geo, o.sight_meters, log)
    } else {
        None
    };
    if visits.is_none() {
        visits = doorway_visits(&w, root, &main_route, &rooms, o);
    }
    if visits.is_none() {
        // One hall, all in sight: round its cells.
        visits = sweep_visits(&w, root, &main_route, geo, 1.0, log);
    }
    let Some(mut visits) = visits.filter(|v| v.len() >= 2) else {
        return Some(route);
    };

    lay_on_floor(&w, &mut visits, &mut route.points, log);
    if route.points.len() < 2 {
        route.points.clear();
        return Some(route);
    }
    start_nearest(&w, &mut route.points);
    log.main_route_note = Some(format!(
        "floor map: {} spots, {} of {} cells can be walked to; {}; {} stops",
        w.map.count(),
        w.cells.len(),
        graph.len(),
        log.main_route_note.as_deref().unwrap_or(""),
        visits.len()
    ));
    if !portals.is_empty() {
        let reports = portals
            .iter()
            .map(|p| {
                let mut r = PortalAvoidance::new(p.clone());
                r.laid = 1;
                r.nearest = nearest_approach(&route.points, true, p);
                r
            })
            .collect();
        log.last_portal_avoidance = Some(reports);
    }
    Some(route)
}

/// A cell of the part that goes round (a loop, or between two junctions), the nearest to the
/// start; the start when nothing does (`LapRoot`).
fn lap_root(g: &Graph, start: u32) -> u32 {
    let (_, core) = reachable_and_core(g, start, None);
    let mut seen: NetSet<u32> = NetSet::new();
    seen.insert(start);
    let mut queue = VecDeque::from([start]);
    while let Some(c) = queue.pop_front() {
        let Some(n) = g.get(&c) else {
            continue;
        };
        let in_core = n.neighbors.iter().filter(|nb| core.contains(nb)).count();
        if core.contains(&c) && in_core >= 2 {
            return c;
        }
        for &nb in &n.neighbors {
            if seen.insert(nb) {
                queue.push_back(nb);
            }
        }
    }
    start
}

/// The sweep's stops in the order of its tour, each the best spot to stand in its cell
/// (`SweepVisits`).
fn sweep_visits(
    w: &FloorWalk<'_>,
    start: u32,
    main_route: &CellSet,
    geo: &DungeonGeometry,
    sight: f64,
    log: &mut PatrolLog,
) -> Option<Vec<usize>> {
    let mut pos: NetMap<u32, Pos> = NetMap::new();
    for c in main_route.iter() {
        if let Some(f) = w.cells.get(&c) {
            pos.insert(c, w.map.at(f.spot));
        }
    }
    if pos.len() < 2 || !pos.contains_key(&start) {
        return None;
    }
    let tour = sweep_tour(&w.graph, &pos, start, geo, sight, false, log)?;
    Some(
        tour.iter()
            .filter_map(|c| w.cells.get(c).map(|f| f.spot))
            .collect(),
    )
}

/// Every doorway between rooms once (the other coverages): the cells of the room patrol's walk,
/// a big room's middle once (`DoorwayVisits`).
fn doorway_visits(
    w: &FloorWalk<'_>,
    start: u32,
    main_route: &CellSet,
    rooms: &DungeonRooms,
    o: &DungeonPatrolOptions,
) -> Option<Vec<usize>> {
    let walk = room_walk(&w.graph, start, main_route, None, rooms)?;
    let mut visits = Vec::new();
    // ORDER-OK: lookup only.
    let mut looked: HashSet<usize> = HashSet::new();
    for e in &walk {
        if let Some(f) = w.cells.get(&e.to) {
            visits.push(f.spot);
        }
        let cells = &rooms.cells[e.room];
        if !looked.insert(e.room) || room_spread_meters(&w.graph, cells) < o.look_in_room_meters {
            continue;
        }
        // The cell nearest the room's middle.
        let (mut sx, mut sy, mut n) = (0.0, 0.0, 0.0);
        for c in cells {
            if let Some(cf) = w.cells.get(c) {
                let p = w.map.at(cf.spot);
                sx += p.0;
                sy += p.1;
                n += 1.0;
            }
        }
        let mut mid = None;
        let mut best = f64::MAX;
        for c in cells {
            if let Some(cf) = w.cells.get(c) {
                let p = w.map.at(cf.spot);
                let d = (p.0 - sx / n) * (p.0 - sx / n) + (p.1 - sy / n) * (p.1 - sy / n);
                if d < best {
                    best = d;
                    mid = Some(cf.spot);
                }
            }
        }
        if let Some(m) = mid {
            visits.push(m);
        }
    }
    (visits.len() >= 2).then_some(visits)
}

/// The walk over the floor map from one spot to another, its corners only, neither end
/// (`FloorWay`). `None` when it is turned off, there is no map or no way on it. What `graph` has
/// closed, lava and the portals' circles are kept out of, and a trap is crossed only with
/// `traverse_traps` where there is no way round it.
#[allow(clippy::too_many_arguments)]
pub(crate) fn floor_way(
    graph: &Graph,
    start_cell: u32,
    hazards: Hazards<'_>,
    geo: Option<&DungeonGeometry>,
    wall: f64,
    portals: &[PatrolPortal],
    from: (f64, f64, f64),
    to: (f64, f64, f64),
    traverse_traps: bool,
    log: &mut PatrolLog,
) -> Option<Vec<PatrolPoint>> {
    if !log.floor_patrol_enabled {
        return None;
    }
    let geo = geo?;
    let w = walk_start(
        graph,
        start_cell,
        hazards,
        geo,
        wall,
        portals,
        Some(from),
        traverse_traps,
    )?;
    let goal = w.map.stand(to.0, to.1, to.2, 2.0, 1.5)?;
    let (path, avoid) = w.path(w.start, goal, wall)?;
    let pulled = w.map.pull(&path, wall, Some(avoid.as_ref()));
    let inner = pulled.get(1..pulled.len().saturating_sub(1)).unwrap_or(&[]);
    Some(inner.iter().map(|&k| floor_point(&w.map, k, log)).collect())
}

/// The point of a spot, a doorway's when the room round it is tight (`FloorPoint`).
fn floor_point(map: &FloorMap, spot: usize, log: &mut PatrolLog) -> PatrolPoint {
    let (x, y, z) = map.at(spot);
    log.point(x, y, route_z(z), map.clear_of(spot) < TIGHT_CLEAR)
}

/// The walk from stop to stop, round to the first again (`LayOnFloor`). A stop there turns out
/// to be no way to is left out, and the walk goes on to the next.
fn lay_on_floor(
    w: &FloorWalk<'_>,
    visits: &mut Vec<usize>,
    pts: &mut Vec<PatrolPoint>,
    log: &mut PatrolLog,
) {
    let mut i = 0;
    while i < visits.len() {
        let (a, b) = (visits[i], visits[(i + 1) % visits.len()]);
        if a == b {
            i += 1;
            continue;
        }
        let Some((path, avoid)) = w.path(a, b, w.wall) else {
            if visits.len() > 2 && i + 1 < visits.len() {
                visits.remove(i + 1);
            } else {
                i += 1;
            }
            continue;
        };
        let pulled = w.map.pull(&path, w.wall, Some(avoid.as_ref()));
        // The last one is the next leg's first.
        for (k, &spot) in pulled.iter().enumerate().take(pulled.len() - 1) {
            let p = floor_point(&w.map, spot, log);
            let p = log.tag(p, if k == 0 { "stop" } else { "floor-walk" });
            let p = log.note(p, w.map.cell_of(spot), 0, 0, None);
            append(pts, p);
        }
        i += 1;
    }
    drop_collinear(pts, true);
}

/// The lap starts at the point nearest the character on foot: of the six nearest, the one with
/// the shortest walk on the map (`StartNearest`).
fn start_nearest(w: &FloorWalk<'_>, pts: &mut [PatrolPoint]) {
    let s = w.map.at(w.start);
    let flat = |p: &PatrolPoint| {
        ((p.x - s.0) * (p.x - s.0) + (p.y - s.1) * (p.y - s.1)).sqrt() + (p.z - s.2).abs() * 2.0
    };
    let mut order: Vec<usize> = (0..pts.len()).collect();
    net_sort_by(&mut order, &|a: &usize, b: &usize| {
        net_cmp(flat(&pts[*a]), flat(&pts[*b]))
    });
    let mut best = 0;
    let mut least = usize::MAX;
    for &i in order.iter().take(6) {
        let p = pts[i];
        let Some(path) = w
            .map
            .stand(p.x, p.y, p.z, 1.0, 0.5)
            .and_then(|to| w.path(w.start, to, 1.0).map(|(p, _)| p))
        else {
            continue;
        };
        if path.len() >= least {
            continue;
        }
        least = path.len();
        best = i;
    }
    if best > 0 {
        pts.rotate_left(best);
    }
}

#[cfg(test)]
#[path = "floor_patrol_tests.rs"]
mod tests;
