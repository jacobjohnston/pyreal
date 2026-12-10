//! The explore's walk straightened, ported from RynthAi's `DungeonPathfinder.Straighten.cs`. The
//! walk is laid room by room, so a corridor the dungeon map cuts into many small rooms gets a point
//! at every room boundary and the character turns every few metres. Once the walk is laid, each
//! point is joined to the farthest point ahead, at most 16 on, that a straight leg reaches on
//! walkable floor with the walk's wall distance or as much as the legs it replaces had, through the
//! room of every point it skips and on the floor all the way a step at a time. A room middle the
//! explore walks into is never skipped. The waits are put in after this, so every point here is a
//! plain one.

use std::collections::BTreeSet;
// ORDER-OK: lookup only.
use std::collections::HashSet;

use super::geometry::DungeonGeometry;
use super::graph::Graph;
use super::holes::leg_on_floor;
use super::order::NetSet;
use super::pathfinder::{cell_at, cell_at_xyz, PatrolLog, PatrolPoint};
use super::portals::PORTAL_LEG_WALK_MIN;
use super::rooms::{leg_least, DungeonRooms};
use pyreal_primitives::num::to_i32_f64;

/// How many points ahead a straightened leg may reach (`StraightenLookAhead`).
pub const STRAIGHTEN_LOOK_AHEAD: usize = 16;
/// Samples along a leg for the rooms it passes through, in metres (`StraightenSampleMeters`).
const STRAIGHTEN_SAMPLE_METERS: f64 = 0.5;

/// Straightens `pts` in place (`StraightenWalk`) and returns how many points were taken out. The
/// points of `keep_points` are never skipped, known by their numbers. With the log's switch off the
/// walk stays as laid.
pub fn straighten_walk(
    pts: &mut Vec<PatrolPoint>,
    graph: &Graph,
    geo: &DungeonGeometry,
    rooms: &DungeonRooms,
    wall: f64,
    keep_points: Option<&[PatrolPoint]>,
    log: &PatrolLog,
) -> i32 {
    // ORDER-OK: lookup only.
    let keep_set: Option<HashSet<u32>> = keep_points
        .filter(|k| !k.is_empty())
        .map(|k| k.iter().map(|p| p.id).collect());
    if pts.len() < 3 || !log.straighten_enabled {
        return 0;
    }
    let cells: Vec<u32> = pts.iter().map(|p| cell_at(graph, Some(geo), p)).collect();
    // The clearance of each leg as laid, leg k joining point k and k + 1.
    let leg_clear: Vec<f64> = pts
        .windows(2)
        .map(|w| leg_least(geo, &w[0], &w[1], wall).0)
        .collect();
    // The rooms each leg as laid passes through, by either way of judging it.
    let leg_rooms: Vec<BTreeSet<usize>> = (0..pts.len() - 1)
        .map(|k| {
            rooms_along(
                &pts[k],
                &pts[k + 1],
                &near_cells(&cells, k, k + 1, graph),
                geo,
                rooms,
                graph,
                false,
            )
        })
        .collect();

    let mut keep = Vec::with_capacity(pts.len());
    keep.push(pts[0]);
    let (mut i, mut removed) = (0usize, 0usize);
    while i < pts.len() - 1 {
        let mut best = i + 1;
        let mut least = leg_clear[i];
        let mut j = i + 2;
        while j < pts.len() && j <= i + STRAIGHTEN_LOOK_AHEAD {
            // A room middle the explore walks into is never skipped.
            if keep_set
                .as_ref()
                .is_some_and(|k| k.contains(&pts[j - 1].id))
            {
                break;
            }
            least = least.min(leg_clear[j - 1]);
            let need = PORTAL_LEG_WALK_MIN.max(wall.min(least));
            if can_straighten(pts, &cells, &leg_rooms, i, j, graph, geo, rooms, need, wall) {
                best = j;
            }
            j += 1;
        }
        removed += best - i - 1;
        keep.push(pts[best]);
        i = best;
    }
    if removed > 0 {
        *pts = keep;
    }
    i32::try_from(removed).unwrap_or(i32::MAX)
}

/// The straight leg from point `i` to point `j` is clear enough and goes through every room the
/// legs it replaces went through, the rooms of the points between included (`CanStraighten`).
#[allow(clippy::too_many_arguments)]
fn can_straighten(
    pts: &[PatrolPoint],
    cells: &[u32],
    leg_rooms: &[BTreeSet<usize>],
    i: usize,
    j: usize,
    graph: &Graph,
    geo: &DungeonGeometry,
    rooms: &DungeonRooms,
    need_clear: f64,
    wall: f64,
) -> bool {
    if leg_least(geo, &pts[i], &pts[j], wall).0 < need_clear - 0.01 {
        return false;
    }
    if !leg_on_floor(geo, &pts[i], &pts[j]) {
        return false;
    }
    let mut must: BTreeSet<usize> = BTreeSet::new();
    for r in &leg_rooms[i..j] {
        must.extend(r.iter().copied());
    }
    for &c in &cells[i + 1..j] {
        let Some(&r) = rooms.room_of.get(&c).filter(|_| c != 0) else {
            return false;
        };
        must.insert(r);
    }
    if must.is_empty() {
        return true;
    }
    let along = rooms_along(
        &pts[i],
        &pts[j],
        &near_cells(cells, i, j, graph),
        geo,
        rooms,
        graph,
        true,
    );
    must.retain(|r| !along.contains(r));
    must.is_empty()
}

/// The cells of points `from` to `to` and their neighbours and theirs, where a leg among them can
/// be (`NearCells`), in the order the original's set holds them.
fn near_cells(cells: &[u32], from: usize, to: usize, graph: &Graph) -> NetSet<u32> {
    let mut near = NetSet::new();
    for &c in &cells[from..=to] {
        if c == 0 {
            continue;
        }
        near.insert(c);
        let Some(n) = graph.get(&c) else {
            continue;
        };
        for &nb in &n.neighbors {
            near.insert(nb);
            if let Some(m) = graph.get(&nb) {
                for &nb2 in &m.neighbors {
                    near.insert(nb2);
                }
            }
        }
    }
    near
}

/// The rooms the straight walk `a` to `b` passes through, sampled every half metre and judged two
/// ways (`RoomsAlong`): following the floor, and by the cell at the leg's straight height. With
/// `both` a room must be crossed by both ways, otherwise by either.
fn rooms_along(
    a: &PatrolPoint,
    b: &PatrolPoint,
    near: &NetSet<u32>,
    geo: &DungeonGeometry,
    rooms: &DungeonRooms,
    graph: &Graph,
    both: bool,
) -> BTreeSet<usize> {
    let floor = rooms_along_floor(a, b, near, geo, rooms);
    let mut flat = BTreeSet::new();
    let len = ((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt();
    let n = to_i32_f64((len / STRAIGHTEN_SAMPLE_METERS).ceil()).max(1);
    for k in 0..=n {
        let t = f64::from(k) / f64::from(n);
        let c = cell_at_xyz(
            graph,
            Some(geo),
            a.x + (b.x - a.x) * t,
            a.y + (b.y - a.y) * t,
            a.z + (b.z - a.z) * t,
        );
        if let Some(&r) = rooms.room_of.get(&c).filter(|_| c != 0) {
            flat.insert(r);
        }
    }
    if both {
        floor.intersection(&flat).copied().collect()
    } else {
        floor.union(&flat).copied().collect()
    }
}

/// The rooms of the cells whose floor the straight walk `a` to `b` follows, a step at a time
/// (`RoomsAlongFloor`). Of `near` the first cell with that floor is taken.
fn rooms_along_floor(
    a: &PatrolPoint,
    b: &PatrolPoint,
    near: &NetSet<u32>,
    geo: &DungeonGeometry,
    rooms: &DungeonRooms,
) -> BTreeSet<usize> {
    let mut found = BTreeSet::new();
    let (x0, y0, z0, x1, y1, z1) = (a.x, a.y, a.z, b.x, b.y, b.z);
    let len = ((x1 - x0) * (x1 - x0) + (y1 - y0) * (y1 - y0)).sqrt();
    let steps = to_i32_f64((len / STRAIGHTEN_SAMPLE_METERS).ceil()).max(1);
    let mut zf = z0;
    for s in 0..=steps {
        let t = f64::from(s) / f64::from(steps);
        let (x, y, zl) = (x0 + (x1 - x0) * t, y0 + (y1 - y0) * t, z0 + (z1 - z0) * t);
        zf = geo
            .try_floor_height(x, y, zf, 0.6)
            .or_else(|| geo.try_floor_height(x, y, zl, 0.6))
            .unwrap_or(zl);
        if let Some(c) = near.iter().find(|&c| geo.on_cell_floor(c, x, y, zf)) {
            if let Some(&r) = rooms.room_of.get(&c) {
                found.insert(r);
            }
        }
    }
    found
}
