//! Doorways a placed object stands across, ported from RynthAi's `DungeonPathfinder.Blocked.cs`.
//! A dungeon's cells can place things in a doorway, a spider web for one, and the cells' walls know
//! nothing of them. The map closes each doorway a placed object stands across, both ways as a wall,
//! before the ledges are looked at, so every walk laid on it goes round. A doorway is blocked when
//! lanes 0.25 m apart walked straight through it, each a body's walk from free floor on either side
//! stepping up at most 0.6 m at a time, meet an object in the body's band and leave no free gap of
//! a metre. RynthAi's building maps take their furniture here too, its stairs left out; a dungeon
//! has no buildings, so that half is not ported.

use std::collections::HashSet;

use super::geometry::{
    edge_key, solid::round_even, Doorway, DungeonGeometry, PlacedClass, PlacedShape,
    PLACED_BAND_HIGH, PLACED_BAND_LOW, STEP_OVER_TOP,
};
use super::graph::Graph;
use super::ledges::{close_ledges_of, remove_links};
use super::map::StaticMesh;

/// A doorway with no free gap this wide left at body height is blocked (`BlockedGapMeters`).
pub const BLOCKED_GAP_METERS: f64 = 1.0;
/// Lanes are this far apart across the doorway (`BlockedLaneStep`) ...
const BLOCKED_LANE_STEP: f64 = 0.25;
/// ... none nearer its sides than this (`BlockedEdgeMargin`) ...
const BLOCKED_EDGE_MARGIN: f64 = 0.4;
/// ... each walked from this far before the doorway to this far past it (`BlockedNear`) ...
const BLOCKED_NEAR: f64 = 1.2;
/// ... a sample every this far, half a column of the solid models (`BlockedAlong`) ...
const BLOCKED_ALONG: f64 = 0.05;
/// ... starting on free floor looked for up to this much further out, the foot of a ramp up to
/// the doorway (`BlockedRunUp`).
const BLOCKED_RUN_UP: f64 = 2.0;
/// Another cell pair's portal is in the same opening when its centre is this near
/// (`SameOpeningMeters`, from `DungeonPathfinder.Explore.cs`) ...
pub const SAME_OPENING_METERS: f64 = 1.0;
/// ... and this near in height (`SameOpeningRise`).
pub const SAME_OPENING_RISE: f64 = 3.5;

/// A doorway closed for the placed objects standing across it: its two cells and the objects'
/// model ids (one entry of `FindBlockedDoorways`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockedDoorway {
    pub a: u32,
    pub b: u32,
    pub setups: Vec<u32>,
}

/// Every cell pair whose portal is in the one opening `a` to `b` is, its key first
/// (`OpeningPairs`, from `DungeonPathfinder.Explore.cs`). A cell stacked on another at a room's
/// edge, each with its own portal in the doorway, gives the doorway a second pair. The keys are
/// kept in the order they were found.
#[must_use]
pub fn opening_pairs(graph: &Graph, geo: Option<&DungeonGeometry>, a: u32, b: u32) -> Vec<u64> {
    let mut keys = vec![edge_key(a, b)];
    let Some(geo) = geo else {
        return keys;
    };
    let Some(d) = geo.try_get_doorway(a, b) else {
        return keys;
    };
    for o in geo.doorways_near(d.x, d.y, d.z, SAME_OPENING_METERS, SAME_OPENING_RISE) {
        if o.cell_a != a && o.cell_a != b && o.cell_b != a && o.cell_b != b {
            continue; // another opening's
        }
        if (o.nx * d.nx + o.ny * d.ny).abs() < 0.9 {
            continue; // across it, not through it
        }
        if !graph
            .get(&o.cell_a)
            .is_some_and(|na| na.neighbors.contains(&o.cell_b))
        {
            continue;
        }
        let k = edge_key(o.cell_a, o.cell_b);
        if !keys.contains(&k) {
            keys.push(k);
        }
    }
    keys
}

/// Every doorway narrower than a room's own openings that a placed object stands across: one entry
/// a cell pair, with the objects' model ids, and then the other cell pairs of each blocked opening
/// (`FindBlockedDoorways`).
#[must_use]
pub fn find_blocked_doorways(
    graph: &Graph,
    geo: &DungeonGeometry,
    statics: &[StaticMesh],
) -> Vec<BlockedDoorway> {
    let mut list: Vec<BlockedDoorway> = Vec::new();
    if statics.is_empty() {
        return list;
    }
    // ORDER-OK: lookup only.
    let mut seen = HashSet::new();
    // Each object's model, placed once.
    let mut shapes: Vec<Option<Option<PlacedShape>>> = vec![None; statics.len()];
    for n in graph.values() {
        for &nb in &n.neighbors {
            if !graph.contains_key(&nb) || !seen.insert(edge_key(n.cell, nb)) {
                continue;
            }
            let Some(d) = geo.try_get_doorway(n.cell, nb) else {
                continue;
            };
            if d.is_wide() {
                continue;
            }
            let mut near: Vec<(u32, PlacedShape)> = Vec::new();
            for (i, s) in statics.iter().enumerate() {
                if s.triangles.len() < 3 {
                    continue;
                }
                let (min, max) = (s.min, s.max);
                if f64::from(max.x) < d.x - 4.0
                    || f64::from(min.x) > d.x + 4.0
                    || f64::from(max.y) < d.y - 4.0
                    || f64::from(min.y) > d.y + 4.0
                    || f64::from(max.z) < d.z
                    || f64::from(min.z) > d.z + 2.5
                {
                    continue;
                }
                let shape =
                    shapes[i].get_or_insert_with(|| geo.place_solid(s.setup_id, &s.triangles));
                if let Some(shape) = shape {
                    near.push((s.setup_id, shape.clone()));
                }
            }
            if near.is_empty() {
                continue;
            }
            if let Some(by) = doorway_blocked(d, &near) {
                list.push(BlockedDoorway {
                    a: d.cell_a,
                    b: d.cell_b,
                    setups: by,
                });
            }
        }
    }
    // The other cell pairs of each blocked opening: a portal higher up in it, a stacked cell's.
    // ORDER-OK: lookup only.
    let mut have: HashSet<u64> = list.iter().map(|x| edge_key(x.a, x.b)).collect();
    let first = list.clone();
    for x in &first {
        for k in opening_pairs(graph, Some(geo), x.a, x.b) {
            if have.insert(k) {
                #[allow(clippy::cast_possible_truncation)] // the key's two halves
                list.push(BlockedDoorway {
                    a: (k >> 32) as u32,
                    b: k as u32,
                    setups: x.setups.clone(),
                });
            }
        }
    }
    list
}

/// The objects standing across the doorway when it is blocked, in the order they were met
/// (`DoorwayBlocked`).
fn doorway_blocked(d: &Doorway, near: &[(u32, PlacedShape)]) -> Option<Vec<u32>> {
    let mut setups: Vec<u32> = Vec::new();
    let half = d.width / 2.0 - BLOCKED_EDGE_MARGIN;
    let (mut run, mut best_run) = (0.0_f64, 0.0_f64);
    let reach = BLOCKED_NEAR + BLOCKED_RUN_UP;
    let mut on_lane: Vec<(u32, PlacedShape)> = Vec::new();
    let mut o = -half;
    while o <= half + 1e-6 {
        // The objects whose box the lane, with its run-ups, crosses.
        let (lx, ly) = (d.x - d.ny * o, d.y + d.nx * o);
        let x0 = (lx - d.nx * reach).min(lx + d.nx * reach) - 0.2;
        let x1 = (lx - d.nx * reach).max(lx + d.nx * reach) + 0.2;
        let y0 = (ly - d.ny * reach).min(ly + d.ny * reach) - 0.2;
        let y1 = (ly - d.ny * reach).max(ly + d.ny * reach) + 0.2;
        on_lane.clear();
        for s in near {
            if s.1.max_x >= x0 && s.1.min_x <= x1 && s.1.max_y >= y0 && s.1.min_y <= y1 {
                on_lane.push(s.clone());
            }
        }
        // Open when a body gets through either way.
        let open = on_lane.is_empty()
            || lane_walk(d, o, &on_lane, 1.0, &mut setups)
            || lane_walk(d, o, &on_lane, -1.0, &mut setups);
        if open {
            run += BLOCKED_LANE_STEP;
            best_run = best_run.max(run);
        } else {
            run = 0.0;
        }
        o += BLOCKED_LANE_STEP;
    }
    (best_run < BLOCKED_GAP_METERS && !setups.is_empty()).then_some(setups)
}

/// A body walking lane `o` of the doorway, `dir` 1 from `cell_a`'s side (`LaneWalk`). It starts on
/// free floor, nothing placed from the doorway's floor up to the body's top, at the lane's end or
/// up to 2 m further out. Its feet are on the doorway's floor or on the highest thing a step up at
/// most from them, and anything in its band over its feet stops it, that object's model going
/// into `by`.
fn lane_walk(
    d: &Doorway,
    o: f64,
    near: &[(u32, PlacedShape)],
    dir: f64,
    by: &mut Vec<u32>,
) -> bool {
    let (lx, ly) = (d.x - d.ny * o, d.y + d.nx * o);
    let mut start_a = -dir * BLOCKED_NEAR;
    let end_a = dir * BLOCKED_NEAR;
    let free = |a: f64| {
        let (x, y) = (lx + d.nx * a, ly + d.ny * a);
        !near
            .iter()
            .any(|s| s.1.solid_in(x, y, d.z + 0.05, d.z + PLACED_BAND_HIGH))
    };
    let mut ext = 0.0;
    while ext <= BLOCKED_RUN_UP + 1e-9 {
        if free(start_a - dir * ext) {
            start_a -= dir * ext;
            break;
        }
        ext += BLOCKED_ALONG;
    }
    let mut feet = d.z;
    let n = i32::try_from(round_even((end_a - start_a) * dir / BLOCKED_ALONG)).unwrap_or(0);
    for k in 0..=n {
        let a = start_a + dir * f64::from(k) * BLOCKED_ALONG;
        let (x, y) = (lx + d.nx * a, ly + d.ny * a);
        let mut stand = d.z;
        for s in near {
            stand = stand.max(s.1.top_at_most(x, y, feet + STEP_OVER_TOP));
        }
        feet = stand;
        for s in near {
            if s.1
                .solid_in(x, y, feet + PLACED_BAND_LOW, feet + PLACED_BAND_HIGH)
            {
                if !by.contains(&s.0) {
                    by.push(s.0);
                }
                return false;
            }
        }
    }
    true
}

/// The map's step that puts the objects the cells place on it by what they put in a body's way at
/// their floor, their outlines as walls, so every walk keeps clear of them
/// (`AddPlacedObjectsTo`). Returns the line for the build log, or `None` when there are none.
pub fn add_placed_objects_to(geo: &mut DungeonGeometry, statics: &[StaticMesh]) -> Option<String> {
    if statics.is_empty() {
        return None;
    }
    let added = geo.add_placed_objects(
        statics
            .iter()
            .filter(|s| s.triangles.len() >= 3)
            .map(|s| (s.setup_id, s.cell_id, s.triangles.as_slice())),
        None,
    );
    let mut classes: Vec<(PlacedClass, usize)> = Vec::new();
    for p in geo.placed_objects() {
        if let Some(e) = classes.iter_mut().find(|e| e.0 == p.class) {
            e.1 += 1;
        } else {
            classes.push((p.class, 1));
        }
    }
    classes.sort_by_key(|e| e.0);
    let classes: Vec<String> = classes
        .iter()
        .map(|(c, n)| format!("{} {n}", format!("{c:?}").to_lowercase()))
        .collect();
    Some(format!(
        "{added} of {} placed object(s) stand in the way at body height: walls on the map ({})",
        statics.len(),
        classes.join(", ")
    ))
}

/// The map's step that closes, in `graph`, the doorways placed objects stand across, both ways,
/// then its ledges (`CloseMapBlocksOf`). Returns the build log's lines for the two.
pub fn close_map_blocks_of(
    graph: &mut Graph,
    geo: &DungeonGeometry,
    statics: &[StaticMesh],
) -> (Option<String>, Option<String>) {
    let blocked = close_blocked_doorways_of(graph, geo, statics);
    let ledges = close_ledges_of(graph, geo);
    (blocked, ledges)
}

/// Closes the doorways placed objects stand across, returning the line for the build log, or
/// `None` when nothing was closed (`CloseBlockedDoorwaysOf`).
pub fn close_blocked_doorways_of(
    graph: &mut Graph,
    geo: &DungeonGeometry,
    statics: &[StaticMesh],
) -> Option<String> {
    if statics.is_empty() {
        return None;
    }
    let blocked = find_blocked_doorways(graph, geo, statics);
    if blocked.is_empty() {
        return None;
    }
    for x in &blocked {
        remove_links(graph, x.a, x.b);
        remove_links(graph, x.b, x.a);
    }
    let mut models: Vec<u32> = Vec::new();
    for s in blocked.iter().flat_map(|x| x.setups.iter()) {
        if !models.contains(s) {
            models.push(*s);
        }
    }
    let models: Vec<String> = models.iter().map(|m| format!("0x{m:08X}")).collect();
    let pairs: Vec<String> = blocked
        .iter()
        .take(8)
        .map(|x| format!("{:08X}>{:08X}", x.a, x.b))
        .collect();
    Some(format!(
        "{} doorway cell pair(s) closed: something the cells place stands across them (model {}), walked round: {}{}",
        blocked.len(),
        models.join(", "),
        pairs.join(", "),
        if blocked.len() > 8 { ", ..." } else { "" }
    ))
}

#[cfg(test)]
mod tests {
    //! RynthAi tests this file only on the retail data (`BlockedDoorwayTests.cs`). These made-up
    //! rooms check the same rule: a web across a 2.4 m doorway closes it, a post at one side of it
    //! leaves the metre and more a body needs.

    use pyreal_primitives::Vec3;

    use super::*;
    use crate::dungeon::graph::Node;

    fn v(x: f64, y: f64, z: f64) -> Vec3 {
        #[allow(clippy::cast_possible_truncation)]
        Vec3::new(x as f32, y as f32, z as f32)
    }

    fn boxed(x0: f64, y0: f64, z0: f64, x1: f64, y1: f64, z1: f64) -> Vec<Vec3> {
        let c = [
            v(x0, y0, z0),
            v(x1, y0, z0),
            v(x1, y1, z0),
            v(x0, y1, z0),
            v(x0, y0, z1),
            v(x1, y0, z1),
            v(x1, y1, z1),
            v(x0, y1, z1),
        ];
        let f = [
            0, 2, 1, 0, 3, 2, 4, 5, 6, 4, 6, 7, 0, 1, 5, 0, 5, 4, 1, 2, 6, 1, 6, 5, 2, 3, 7, 2, 7,
            6, 3, 0, 4, 3, 4, 7,
        ];
        f.iter().map(|&i| c[i]).collect()
    }

    fn mesh(setup_id: u32, cell_id: u32, triangles: Vec<Vec3>) -> StaticMesh {
        let mut min = Vec3::new(f32::MAX, f32::MAX, f32::MAX);
        let mut max = Vec3::new(f32::MIN, f32::MIN, f32::MIN);
        for t in &triangles {
            min = Vec3::new(min.x.min(t.x), min.y.min(t.y), min.z.min(t.z));
            max = Vec3::new(max.x.max(t.x), max.y.max(t.y), max.z.max(t.z));
        }
        StaticMesh {
            setup_id,
            cell_id,
            triangles,
            min,
            max,
            round: false,
        }
    }

    const ROOM: u32 = 0x7E7E_0100;
    const CORR: u32 = 0x7E7E_0101;

    /// A 10 m room and a corridor east of it through a 2.4 m doorway at x 10.
    fn rooms() -> (Graph, DungeonGeometry) {
        let mut graph = Graph::new();
        for (c, x) in [(ROOM, 5.0), (CORR, 15.0)] {
            graph.insert(
                c,
                Node {
                    cell: c,
                    x,
                    y: 5.0,
                    z: 0.0,
                    neighbors: vec![if c == ROOM { CORR } else { ROOM }],
                    visible: None,
                    on_floor: false,
                },
            );
        }
        let quad = vec![
            v(10.0, 3.8, 0.0),
            v(10.0, 6.2, 0.0),
            v(10.0, 6.2, 3.0),
            v(10.0, 3.8, 3.0),
        ];
        let mut rev = quad.clone();
        rev.reverse();
        let floors = vec![
            (
                ROOM,
                vec![
                    v(0.0, 0.0, 0.0),
                    v(10.0, 0.0, 0.0),
                    v(10.0, 10.0, 0.0),
                    v(0.0, 10.0, 0.0),
                ],
            ),
            (
                CORR,
                vec![
                    v(10.0, 3.8, 0.0),
                    v(20.0, 3.8, 0.0),
                    v(20.0, 6.2, 0.0),
                    v(10.0, 6.2, 0.0),
                ],
            ),
        ];
        let geo = DungeonGeometry::build(&graph, &[(ROOM, quad), (CORR, rev)], &floors, &[]);
        (graph, geo)
    }

    #[test]
    fn a_web_across_the_doorway_closes_it() {
        let (mut graph, mut geo) = rooms();
        let statics = vec![mesh(
            0x0200_0D34,
            CORR,
            boxed(10.1, 3.8, 0.0, 10.3, 6.2, 2.5),
        )];
        let blocked = find_blocked_doorways(&graph, &geo, &statics);
        assert_eq!(blocked.len(), 1);
        assert_eq!(blocked[0].setups, vec![0x0200_0D34]);
        assert!(add_placed_objects_to(&mut geo, &statics).is_some());
        let (note, ledges) = close_map_blocks_of(&mut graph, &geo, &statics);
        let note = note.expect("closed");
        assert!(
            note.starts_with("1 doorway cell pair(s) closed") && note.contains("0x02000D34"),
            "{note}"
        );
        assert!(ledges.is_none());
        assert!(graph[&ROOM].neighbors.is_empty() && graph[&CORR].neighbors.is_empty());
    }

    #[test]
    fn a_post_at_one_side_leaves_it_open() {
        let (graph, geo) = rooms();
        let statics = vec![mesh(
            0x0200_0001,
            CORR,
            boxed(10.1, 3.8, 0.0, 10.5, 4.3, 2.5),
        )];
        assert!(find_blocked_doorways(&graph, &geo, &statics).is_empty());
    }

    #[test]
    fn opening_pairs_of_one_doorway() {
        let (graph, geo) = rooms();
        assert_eq!(
            opening_pairs(&graph, Some(&geo), ROOM, CORR),
            vec![edge_key(ROOM, CORR)]
        );
    }
}
