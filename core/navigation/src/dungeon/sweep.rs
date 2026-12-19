//! RynthAi's sweep coverage (`DungeonPathfinder.Sweep`). Whole dungeon walks every doorway
//! between rooms once, and a pillar hall is all doorways, so its patrol walked every lane. The
//! sweep walks the same cells only near enough that each is seen. A cell sees another when their
//! floor centres are within the sight distance on about the same level with no wall between. In
//! the walking order each cell not yet seen gets a stop, the cell it sees that sees most of what
//! is still unseen. The stops are toured nearest first from the start, improved by 2-opt, and the
//! tour's cells are laid as doorway steps as every other patrol is. With one stop or none, or no
//! doorway on the tour, there is no sweep and the room patrol is laid instead.

// ORDER-OK: lookup only, every set and map here is asked, never walked.
use std::collections::{HashMap, HashSet};

use super::geometry::{edge_key, DungeonGeometry};
use super::graph::{is_drop_edge, Graph};
use super::options::{decimals, DungeonPatrolOptions};
use super::order::{net_cmp, net_sort_by, NetHeap, NetMap, NetSet};
use super::pathfinder::{CellSet, Hazards, LaidRoute, PatrolLog};
use super::rooms::{build_rooms, emit_steps, Step};
use super::RouteShape;
use pyreal_primitives::num::to_i32_f64;

/// Cells whose floors differ more than this are on different levels (`SweepMaxRise`).
pub const SWEEP_MAX_RISE: f64 = 3.0;

pub(crate) type Pos = (f64, f64, f64);

fn dist(a: Pos, b: Pos) -> f64 {
    let (dx, dy) = (a.0 - b.0, a.1 - b.1);
    (dx * dx + dy * dy).sqrt()
}

/// The sweep patrol over `main_route` (`BuildSweepPatrol`), `None` when there is none. Notes the
/// stops, cells and cells seen in the log.
pub(crate) fn build_sweep_patrol(
    graph: &Graph,
    start_cell: u32,
    main_route: &CellSet,
    hazards: Hazards<'_>,
    geo: &DungeonGeometry,
    o: &DungeonPatrolOptions,
    log: &mut PatrolLog,
) -> Option<LaidRoute> {
    log.last_sweep_stops = 0;
    log.last_sweep_cells = 0;
    log.last_sweep_seen = 0;
    let sight = o.sight_meters;

    // Floor centres, and the walkable neighbours within the patrol's cells.
    let mut pos: NetMap<u32, Pos> = NetMap::new();
    for c in main_route.iter() {
        let Some(n) = graph.get(&c) else {
            continue;
        };
        let p = geo
            .try_cell_floor_centre(c)
            .unwrap_or((n.x, n.y, f64::from(n.z)));
        pos.insert(c, p);
    }
    if pos.len() < 2 {
        return None;
    }
    let start = if pos.contains_key(&start_cell) {
        start_cell
    } else {
        nearest_of(&pos, graph, start_cell)
    };
    if start == 0 {
        return None;
    }
    let tour = sweep_tour(graph, &pos, start, geo, sight, true, log)?;
    let adj = sweep_joins(graph, &pos);
    let mut path = vec![start];
    for k in 0..tour.len() {
        let (from, to) = (tour[k], tour[(k + 1) % tour.len()]);
        if from == to {
            continue;
        }
        let Some(leg) = walk_to_nearest(&adj, &pos, from, to) else {
            continue;
        };
        path.extend_from_slice(&leg[1..]);
    }

    // 4. Points, through every doorway the tour takes.
    let rooms = build_rooms(graph, geo, hazards, true);
    let mut steps = Vec::new();
    for w in path.windows(2) {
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
    if steps.is_empty() {
        return None;
    }
    let note = format!(
        "; sweep: {} stops see {} of {} cells within {} m, tour {} cells, {} doorway steps",
        log.last_sweep_stops,
        log.last_sweep_seen,
        log.last_sweep_cells,
        decimals(sight, 0, 1),
        path.len(),
        steps.len()
    );
    log.main_route_note = Some(log.main_route_note.take().unwrap_or_default() + &note);
    let mut route = LaidRoute::new(RouteShape::Circular);
    route.points = emit_steps(
        graph, geo, &rooms, steps, true, None, 0, None, 0, o, false, log,
    )
    .0;
    Some(route)
}

/// The walkable neighbours within the patrol's cells, the nearest first (`SweepJoins`).
// ORDER-OK: lookup only.
fn sweep_joins(graph: &Graph, pos: &NetMap<u32, Pos>) -> HashMap<u32, Vec<u32>> {
    let at = |c: &u32| pos.get(c).copied().unwrap_or((0.0, 0.0, 0.0));
    // ORDER-OK: lookup only.
    let mut adj: HashMap<u32, Vec<u32>> = HashMap::new();
    for c in pos.keys() {
        let mut list = Vec::new();
        if let Some(cn) = graph.get(&c) {
            for &nb in &cn.neighbors {
                if !pos.contains_key(&nb) {
                    continue;
                }
                let Some(nbn) = graph.get(&nb) else {
                    continue;
                };
                if !is_drop_edge(cn, nbn) {
                    list.push(nb);
                }
            }
        }
        let pc = at(&c);
        net_sort_by(&mut list, &|a: &u32, b: &u32| {
            net_cmp(dist(pc, at(a)), dist(pc, at(b)))
        });
        adj.insert(c, list);
    }
    adj
}

/// The sweep's stops over the cells of `pos` (where each is stood in), in the order they are
/// walked (steps 1 to 3), from `start`, a stop of its own when `with_start` (`SweepTour`). `None`
/// with fewer than two stops. Notes the stops, cells and cells seen in the log.
#[allow(clippy::too_many_lines)]
pub(crate) fn sweep_tour(
    graph: &Graph,
    pos: &NetMap<u32, Pos>,
    start: u32,
    geo: &DungeonGeometry,
    sight: f64,
    with_start: bool,
    log: &mut PatrolLog,
) -> Option<Vec<u32>> {
    log.last_sweep_stops = 0;
    log.last_sweep_cells = 0;
    log.last_sweep_seen = 0;
    let at = |c: &u32| pos.get(c).copied().unwrap_or((0.0, 0.0, 0.0));
    let adj = sweep_joins(graph, pos);

    // 1. Sight, worked out on demand, the cells in buckets of the sight distance.
    let bucket = |v: f64| to_i32_f64((v / sight).floor());
    let mut buckets: NetMap<(i32, i32), Vec<u32>> = NetMap::new();
    for (c, p) in pos.iter() {
        buckets
            .get_or_insert_with((bucket(p.0), bucket(p.1)), Vec::new)
            .push(c);
    }
    // ORDER-OK: lookup only.
    let mut seen_from: HashMap<u32, Vec<u32>> = HashMap::new();
    let mut sees = |c: u32| -> Vec<u32> {
        if let Some(l) = seen_from.get(&c) {
            return l.clone();
        }
        let mut list = vec![c];
        let p = at(&c);
        let (bx, by) = (bucket(p.0), bucket(p.1));
        for gx in bx - 1..=bx + 1 {
            for gy in by - 1..=by + 1 {
                let Some(b) = buckets.get(&(gx, gy)) else {
                    continue;
                };
                for &v in b {
                    if v == c {
                        continue;
                    }
                    let q = at(&v);
                    if (q.2 - p.2).abs() > SWEEP_MAX_RISE || dist(p, q) > sight {
                        continue;
                    }
                    if geo.sight_clear(p.0, p.1, p.2, q.0, q.1, q.2) {
                        list.push(v);
                    }
                }
            }
        }
        seen_from.insert(c, list.clone());
        list
    };

    // 2. Stops, in the walking order: depth first from the start, the nearest neighbour first.
    let mut order = Vec::new();
    // ORDER-OK: lookup only.
    let mut visited: HashSet<u32> = HashSet::from([start]);
    let mut stack = vec![start];
    while let Some(c) = stack.pop() {
        order.push(c);
        if let Some(nbs) = adj.get(&c) {
            for &nb in nbs.iter().rev() {
                if visited.insert(nb) {
                    stack.push(nb);
                }
            }
        }
    }
    // ORDER-OK: lookup and count only.
    let mut covered: HashSet<u32> = HashSet::new();
    let mut stops = Vec::new();
    for &u in &order {
        if covered.contains(&u) {
            continue;
        }
        let mut best = u;
        let mut best_gain = -1;
        for v in sees(u) {
            let gain = sees(v).iter().filter(|w| !covered.contains(w)).count();
            let gain = i64::try_from(gain).unwrap_or(i64::MAX);
            if gain > best_gain {
                best_gain = gain;
                best = v;
            }
        }
        stops.push(best);
        for w in sees(best) {
            covered.insert(w);
        }
        // u sees best, so best sees u.
        covered.insert(u);
    }
    log.last_sweep_stops = stops.len();
    log.last_sweep_cells = order.len();
    log.last_sweep_seen = covered.len();
    if stops.len() < 2 {
        return None;
    }

    // 3. The tour: the start, then the nearest stop not yet visited by walking distance, then
    //    2-opt, each leg the shortest walk.
    let mut tour_cells = Vec::with_capacity(stops.len() + 1);
    if with_start || stops.contains(&start) {
        tour_cells.push(start);
    }
    tour_cells.extend(stops.iter().copied().filter(|&s| s != start));
    let stop_count = tour_cells.len();
    let mut walk = vec![vec![f64::INFINITY; stop_count]; stop_count];
    for (i, row) in walk.iter_mut().enumerate() {
        let d = walk_distances(&adj, pos, tour_cells[i]);
        for (j, v) in row.iter_mut().enumerate() {
            *v = d.get(&tour_cells[j]).copied().unwrap_or(f64::INFINITY);
        }
    }
    let mut tour = vec![0usize];
    // Unreachable stops are dropped.
    let mut left: NetSet<usize> = (1..stop_count)
        .filter(|&i| walk[0][i] != f64::INFINITY)
        .collect();
    while !left.is_empty() {
        let last = tour[tour.len() - 1];
        let mut next: Option<usize> = None;
        for j in left.iter() {
            if next.is_none_or(|n| walk[last][j] < walk[last][n]) {
                next = Some(j);
            }
        }
        let Some(next) = next else {
            break;
        };
        tour.push(next);
        left.remove(&next);
    }
    two_opt(&mut tour, &walk);
    Some(tour.iter().map(|&i| tour_cells[i]).collect())
}

/// The patrol cell nearest `cell`'s origin, a difference in height counting as distance
/// (`NearestOf`). 0 when `cell` is not in the graph.
fn nearest_of(pos: &NetMap<u32, Pos>, graph: &Graph, cell: u32) -> u32 {
    let Some(n) = graph.get(&cell) else {
        return 0;
    };
    let nz = f64::from(n.z);
    let p = (n.x, n.y, nz);
    let mut best = 0;
    let mut best_d = f64::MAX;
    for (c, q) in pos.iter() {
        let d = dist(p, *q) + (q.2 - nz).abs();
        if d < best_d {
            best_d = d;
            best = c;
        }
    }
    best
}

/// The walking distance from `src` to every cell it reaches, by Dijkstra (`WalkDistances`).
// ORDER-OK: lookup only.
fn walk_distances(
    adj: &HashMap<u32, Vec<u32>>,
    pos: &NetMap<u32, Pos>,
    src: u32,
) -> HashMap<u32, f64> {
    let at = |c: &u32| pos.get(c).copied().unwrap_or((0.0, 0.0, 0.0));
    // ORDER-OK: lookup only.
    let mut dist_to: HashMap<u32, f64> = HashMap::from([(src, 0.0)]);
    let mut pq = NetHeap::new();
    pq.enqueue(src, 0.0);
    while let Some((c, d)) = pq.dequeue() {
        if d > dist_to[&c] {
            continue;
        }
        let pc = at(&c);
        for &nb in adj.get(&c).map_or(&[][..], Vec::as_slice) {
            let pn = at(&nb);
            let nd = d + dist(pc, pn) + (pc.2 - pn.2).abs();
            if dist_to.get(&nb).is_some_and(|&old| old <= nd) {
                continue;
            }
            dist_to.insert(nb, nd);
            pq.enqueue(nb, nd);
        }
    }
    dist_to
}

/// 2-opt over a closed tour whose first stop stays first: any stretch whose reversal shortens the
/// tour is reversed, for at most 50 passes (`TwoOpt`).
pub(crate) fn two_opt(tour: &mut [usize], walk: &[Vec<f64>]) {
    let n = tour.len();
    if n < 4 {
        return;
    }
    for _ in 0..50 {
        let mut improved = false;
        for i in 1..n - 1 {
            for j in i + 1..n {
                let before = walk[tour[i - 1]][tour[i]] + walk[tour[j]][tour[(j + 1) % n]];
                let after = walk[tour[i - 1]][tour[j]] + walk[tour[i]][tour[(j + 1) % n]];
                if after + 1e-6 >= before {
                    continue;
                }
                tour[i..=j].reverse();
                improved = true;
            }
        }
        if !improved {
            break;
        }
    }
}

/// The shortest walk from `src` to `goal` by the distance between floor centres, `src` first
/// (`WalkToNearest`).
fn walk_to_nearest(
    adj: &HashMap<u32, Vec<u32>>,
    pos: &NetMap<u32, Pos>,
    src: u32,
    goal: u32,
) -> Option<Vec<u32>> {
    let at = |c: &u32| pos.get(c).copied().unwrap_or((0.0, 0.0, 0.0));
    // ORDER-OK: lookup only.
    let mut dist_to: HashMap<u32, f64> = HashMap::from([(src, 0.0)]);
    // ORDER-OK: lookup only.
    let mut prev: HashMap<u32, u32> = HashMap::new();
    let mut pq = NetHeap::new();
    pq.enqueue(src, 0.0);
    while let Some((c, d)) = pq.dequeue() {
        if d > dist_to[&c] {
            continue;
        }
        if c != src && c == goal {
            let mut path = vec![c];
            let mut cur = c;
            while cur != src {
                cur = prev[&cur];
                path.push(cur);
            }
            path.reverse();
            return Some(path);
        }
        let pc = at(&c);
        for &nb in adj.get(&c).map_or(&[][..], Vec::as_slice) {
            let pn = at(&nb);
            let nd = d + dist(pc, pn) + (pc.2 - pn.2).abs();
            if dist_to.get(&nb).is_some_and(|&old| old <= nd) {
                continue;
            }
            dist_to.insert(nb, nd);
            prev.insert(nb, c);
            pq.enqueue(nb, nd);
        }
    }
    None
}
