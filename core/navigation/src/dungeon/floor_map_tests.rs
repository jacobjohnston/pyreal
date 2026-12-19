//! The floor map on a small dungeon made here, ported from RynthAi's `FloorPatrolTests.cs`, and a
//! few of its rules each on a dungeon of its own:
//!
//! - cell 1, a room x 0..10, y 0..10, floor at 0
//! - cell 2, a ramp x 10..20, y 3..7, up from 0 to 5 (27 degrees)
//! - cell 3, a room x 20..30, y 0..10, floor at 5
//! - cell 4, a room x 0..10, y 10..20, floor at -6: an opening from cell 1 over a 6 m drop

// ORDER-OK: lookup only.
use std::collections::HashSet;

use pyreal_primitives::Vec3;

use super::{Avoid, FloorMap, BODY_RADIUS};
use crate::dungeon::geometry::edge_key;

#[allow(clippy::cast_possible_truncation)]
fn v(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x as f32, y as f32, z as f32)
}

/// A floor from `(x0, y0)` to `(x1, y1)`, at `z0` along x0 rising to `z1` along x1.
pub(crate) fn floor(x0: f64, y0: f64, x1: f64, y1: f64, z0: f64, z1: f64) -> Vec<Vec3> {
    vec![v(x0, y0, z0), v(x1, y0, z1), v(x1, y1, z1), v(x0, y1, z0)]
}

/// An upright wall from `(x0, y0)` to `(x1, y1)`, from `z0` up to `z1`.
pub(crate) fn wall(x0: f64, y0: f64, x1: f64, y1: f64, z0: f64, z1: f64) -> Vec<Vec3> {
    vec![v(x0, y0, z0), v(x1, y1, z0), v(x1, y1, z1), v(x0, y0, z1)]
}

/// The four cells' polygons, `more` in cell 1.
pub(crate) fn dungeon_polys(more: &[Vec<Vec3>]) -> Vec<(u32, Vec<Vec3>)> {
    let mut polys = vec![
        (1, floor(0.0, 0.0, 10.0, 10.0, 0.0, 0.0)),
        (2, floor(10.0, 3.0, 20.0, 7.0, 0.0, 5.0)),
        (3, floor(20.0, 0.0, 30.0, 10.0, 5.0, 5.0)),
        (4, floor(0.0, 10.0, 10.0, 20.0, -6.0, -6.0)),
        (1, wall(10.0, 0.0, 10.0, 3.0, 0.0, 4.0)),
        (1, wall(10.0, 7.0, 10.0, 10.0, 0.0, 4.0)),
        (2, wall(10.0, 3.0, 20.0, 3.0, 0.0, 9.0)),
        (2, wall(10.0, 7.0, 20.0, 7.0, 0.0, 9.0)),
        (3, wall(20.0, 0.0, 20.0, 3.0, 5.0, 9.0)),
        (3, wall(20.0, 7.0, 20.0, 10.0, 5.0, 9.0)),
    ];
    polys.extend(more.iter().map(|p| (1, p.clone())));
    polys
}

pub(crate) const OPENINGS: [(u32, u32); 3] = [(1, 2), (2, 3), (1, 4)];

pub(crate) fn dungeon(more: &[Vec<Vec3>]) -> FloorMap {
    let polys = dungeon_polys(more);
    FloorMap::build(
        polys.iter().map(|(c, v)| (*c, v.as_slice())),
        std::iter::empty(),
        OPENINGS,
    )
    .expect("the dungeon has floor")
}

fn stand(m: &FloorMap, x: f64, y: f64, z: f64) -> usize {
    m.stand(x, y, z, 2.0, 1.5).expect("a place to stand")
}

fn shut(a: u32, b: u32) -> Avoid<'static> {
    Avoid {
        openings: Some(HashSet::from([edge_key(a, b)])),
        ..Avoid::default()
    }
}

// ── FloorPatrolTests ────────────────────────────────────────────────────────────────────────

#[test]
fn up_a_ramp_to_the_next_floor_the_heights_the_ramps_own_not_over_a_6_m_drop() {
    let m = dungeon(&[]);
    let (from, top, low) = (
        stand(&m, 5.0, 5.0, 0.0),
        stand(&m, 25.0, 5.0, 5.0),
        stand(&m, 5.0, 15.0, -6.0),
    );
    let reach = m.reach(from, None);
    assert!(reach[top], "the upper room is walked to");
    assert!(!reach[low], "the room under the drop isn't");
    let path = m.path(from, top, 1.0, None).expect("a way up");
    for s in path {
        let (x, y, z) = m.at(s);
        let floor = if x <= 10.0 {
            0.0
        } else if x >= 20.0 {
            5.0
        } else {
            (x - 10.0) / 2.0
        };
        assert!(
            (z - floor).abs() <= 0.05,
            "the height at ({x:.1},{y:.1}) is the floor's: {z} against {floor}"
        );
    }
    assert!(
        m.path(from, low, 1.0, None).is_none(),
        "no way to the room under the drop"
    );
}

#[test]
fn a_straight_walk_follows_the_floor_and_ends_on_its_level_not_under_or_over_it() {
    let m = dungeon(&[]);
    let z = m
        .straight_walk(5.0, 5.0, 0.0, 25.0, 5.0, 0.5, None)
        .expect("straight up the ramp");
    assert!((z - 5.0).abs() <= 0.05, "ends on the upper floor: {z}");
    assert!(
        m.straight_walk(5.0, 5.0, 0.0, 5.0, 15.0, 0.5, None)
            .is_none(),
        "not over the drop"
    );
}

#[test]
fn an_opening_closed_is_not_walked_through_and_is_again_once_open() {
    let m = dungeon(&[]);
    let (from, top) = (stand(&m, 5.0, 5.0, 0.0), stand(&m, 25.0, 5.0, 5.0));
    let shut = shut(2, 1);
    assert!(
        m.path(from, top, 1.0, Some(&shut)).is_none(),
        "no way through the shut opening"
    );
    assert!(
        !m.reach(from, Some(&shut))[top],
        "nor is the far side reached"
    );
    assert!(
        m.straight_walk(5.0, 5.0, 0.0, 25.0, 5.0, 0.5, Some(&shut))
            .is_none(),
        "nor walked straight to"
    );
    assert!(
        m.path(from, top, 1.0, None).is_some(),
        "open again: the way is back"
    );
}

#[test]
fn a_wall_across_a_room_is_walked_round_not_through() {
    // 3 m left to go round.
    let m = dungeon(&[wall(5.0, 0.0, 5.0, 7.0, 0.0, 4.0)]);
    assert!(
        m.straight_walk(2.0, 2.0, 0.0, 8.0, 2.0, 0.5, None)
            .is_none(),
        "not straight through"
    );
    let path = m
        .path(
            stand(&m, 2.0, 2.0, 0.0),
            stand(&m, 8.0, 2.0, 0.0),
            1.0,
            None,
        )
        .expect("a way round");
    for s in path {
        let (x, y, _) = m.at(s);
        assert!(
            (x - 5.0).abs() > 0.3 || y > 7.3,
            "({x:.1},{y:.1}) isn't in the wall"
        );
    }
}

#[test]
fn a_route_point_on_the_floor_at_height_0_carries_a_height() {
    use crate::dungeon::floor_patrol::route_z;
    // 0 means not recorded to the nav.
    assert!(
        route_z(0.0) != 0.0 && route_z(0.0).abs() < 0.05,
        "0: written just over it"
    );
    assert!((route_z(-6.0) - -6.0).abs() < 1e-12, "any other: as it is");
}

#[test]
fn a_run_along_a_wall_closer_than_a_body_fits_is_no_straight_walk() {
    // The ramp's side wall at y = 3.
    let m = dungeon(&[]);
    assert!(
        m.straight_walk(8.0, 4.2, 0.0, 22.0, 4.2, 0.34, None)
            .is_some(),
        "1.2 m off it: clear"
    );
    assert!(
        m.straight_walk(8.0, 3.3, 0.0, 22.0, 3.3, 0.2, None)
            .is_none(),
        "0.3 m off it: not, whatever room is asked for"
    );
}

#[test]
fn a_walls_corner_standing_out_between_two_spots_blocks_the_straight_walk_with_a_step_aside() {
    // Its end at (5, 5).
    let m = dungeon(&[wall(5.0, 0.0, 5.0, 5.0, 0.0, 4.0)]);
    assert!(
        m.straight_walk(3.0, 5.3, 0.0, 7.0, 5.3, 0.0, None)
            .is_none(),
        "0.3 m past its end: a body doesn't fit"
    );
    assert!(
        m.straight_walk(3.0, 6.2, 0.0, 7.0, 6.2, 0.0, None)
            .is_some(),
        "1.2 m past it: it does"
    );
    let aside = m
        .step_aside(4.4, 5.2, 0.0, 8.0, 4.0, None)
        .expect("a step aside from beside it");
    let (x, y, _) = m.at(aside);
    assert!(
        m.straight_walk(x, y, 0.0, 8.0, 4.0, 0.0, None).is_some(),
        "the walk on from ({x:.1},{y:.1}) is clear"
    );
}

// ── Its rules one at a time ─────────────────────────────────────────────────────────────────

/// Two floors side by side, cell 1 at 0 and cell 2 `rise` higher, joined.
fn step(rise: f64) -> FloorMap {
    let polys = [
        (1, floor(0.0, 0.0, 5.0, 5.0, 0.0, 0.0)),
        (2, floor(5.0, 0.0, 10.0, 5.0, rise, rise)),
    ];
    FloorMap::build(
        polys.iter().map(|(c, v)| (*c, v.as_slice())),
        std::iter::empty(),
        [(1, 2)],
    )
    .expect("floor")
}

#[test]
fn a_step_up_to_0_6_m_is_walked_both_ways_and_a_higher_one_is_not() {
    for (rise, walked) in [(0.3, true), (0.6, true), (0.7, false), (1.5, false)] {
        let m = step(rise);
        let (low, high) = (stand(&m, 2.0, 2.0, 0.0), stand(&m, 8.0, 2.0, rise));
        assert_eq!(m.reach(low, None)[high], walked, "up {rise} m");
        assert_eq!(m.reach(high, None)[low], walked, "down {rise} m");
        assert_eq!(
            m.path(low, high, 1.0, None).is_some(),
            walked,
            "path up {rise} m"
        );
    }
}

#[test]
fn the_spots_beside_a_drop_are_stood_on_at_its_edge_and_a_body_keeps_off_it() {
    let m = step(2.0);
    // The column at x 4.75 is the last of the low floor, beside the 2 m wall of the high one:
    // no wall polygon, so it is a drop's edge.
    let edge = stand(&m, 4.75, 2.25, 0.0);
    assert!((m.at(edge).0 - 4.75).abs() < 1e-9);
    assert!(
        (m.clear_of(edge) - 0.35).abs() < 1e-6,
        "the edge's own clearance: {}",
        m.clear_of(edge)
    );
    let inner = m.spot_near(3.75, 2.25, 0.0).expect("a spot");
    assert!(
        (m.clear_of(inner) - 1.35).abs() < 1e-4,
        "two spots in, two steps more: {}",
        m.clear_of(inner)
    );
}

#[test]
fn floor_with_more_floor_just_over_it_is_nowhere_to_be() {
    // A dais 1 m up over the middle of a room, in the same cell.
    let polys = [
        (1, floor(0.0, 0.0, 10.0, 10.0, 0.0, 0.0)),
        (1, floor(4.0, 4.0, 6.0, 6.0, 1.0, 1.0)),
    ];
    let m = FloorMap::build(
        polys.iter().map(|(c, v)| (*c, v.as_slice())),
        std::iter::empty(),
        [],
    )
    .expect("floor");
    let on = m.spot_near(5.25, 5.25, 0.0).expect("the dais");
    assert!(
        (m.at(on).2 - 1.0).abs() < 1e-6,
        "the floor under the dais isn't a spot to be on: {:?}",
        m.at(on)
    );
    assert!(m.stand(5.25, 5.25, 0.0, 0.1, 0.5).is_none(), "nor stood on");
    // And the room round it is.
    assert!(m.stand(1.25, 1.25, 0.0, 0.1, 0.5).is_some());
}

#[test]
fn a_spots_clearance_is_its_distance_to_the_wall() {
    let polys = [
        (1, floor(0.0, 0.0, 10.0, 10.0, 0.0, 0.0)),
        (1, wall(0.0, 0.0, 0.0, 10.0, 0.0, 4.0)),
        (1, wall(10.0, 0.0, 10.0, 10.0, 0.0, 4.0)),
        (1, wall(0.0, 0.0, 10.0, 0.0, 0.0, 4.0)),
        (1, wall(0.0, 10.0, 10.0, 10.0, 0.0, 4.0)),
    ];
    let m = FloorMap::build(
        polys.iter().map(|(c, v)| (*c, v.as_slice())),
        std::iter::empty(),
        [],
    )
    .expect("floor");
    let at = |x: f64, y: f64| m.clear_of(m.spot_near(x, y, 0.0).expect("a spot"));
    assert!((at(0.25, 5.25) - 0.25).abs() < 0.01, "{}", at(0.25, 5.25));
    assert!((at(0.75, 5.25) - 0.75).abs() < 0.01, "{}", at(0.75, 5.25));
    // Past the exact reach, over the lattice.
    assert!((at(1.25, 5.25) - 1.25).abs() < 0.01, "{}", at(1.25, 5.25));
    assert!((at(3.25, 5.25) - 3.25).abs() < 0.01, "{}", at(3.25, 5.25));
    assert!(
        at(0.25, 5.25) < BODY_RADIUS,
        "too near the wall to stand on"
    );
    assert!(m.stand(0.25, 5.25, 0.0, 0.1, 0.5).is_none());
    // A low lip is walked over and stops nothing.
    let mut lip = polys.to_vec();
    lip.push((1, wall(5.0, 2.0, 5.0, 8.0, 0.0, 0.1)));
    let m = FloorMap::build(
        lip.iter().map(|(c, v)| (*c, v.as_slice())),
        std::iter::empty(),
        [],
    )
    .expect("floor");
    assert!(m
        .straight_walk(3.0, 5.0, 0.0, 7.0, 5.0, 0.5, None)
        .is_some());
}

#[test]
fn a_path_pulled_straight_is_its_ends_in_the_open_and_corners_round_a_wall() {
    let m = dungeon(&[]);
    let (a, b) = (stand(&m, 2.0, 2.0, 0.0), stand(&m, 8.0, 8.0, 0.0));
    let path = m.path(a, b, 1.0, None).expect("a way");
    assert!(path.len() > 2);
    assert_eq!(m.pull(&path, 1.0, None), vec![a, b], "straight across");

    let m = dungeon(&[wall(5.0, 0.0, 5.0, 7.0, 0.0, 4.0)]);
    let (a, b) = (stand(&m, 2.0, 2.0, 0.0), stand(&m, 8.0, 2.0, 0.0));
    let path = m.path(a, b, 1.0, None).expect("a way round");
    let pulled = m.pull(&path, 1.0, None);
    assert!(pulled.len() >= 3, "a corner or more round the wall");
    assert!(pulled.len() < path.len() / 2, "far fewer than the spots");
    assert_eq!((pulled[0], pulled[pulled.len() - 1]), (a, b));
    for w in pulled.windows(2) {
        let (p, q) = (m.at(w[0]), m.at(w[1]));
        assert!(
            m.straight_walk(p.0, p.1, p.2, q.0, q.1, 0.34, None)
                .is_some(),
            "{p:?} to {q:?} is a straight walk"
        );
    }
}

#[test]
fn the_cells_walked_to_and_which_join_come_from_the_floor() {
    let m = dungeon(&[]);
    let reached = m.reach(stand(&m, 5.0, 5.0, 0.0), None);
    let (cells, joins) = m.cells_of(&reached, None);
    let mut got: Vec<u32> = cells.keys().collect();
    got.sort_unstable();
    assert_eq!(
        got,
        vec![1, 2, 3],
        "the room under the drop isn't walked to"
    );
    let of = |c: u32| {
        let mut v: Vec<u32> = joins
            .get(&c)
            .map(|s| s.iter().collect())
            .unwrap_or_default();
        v.sort_unstable();
        v
    };
    assert_eq!(of(1), vec![2]);
    assert_eq!(of(2), vec![1, 3]);
    assert_eq!(of(3), vec![2]);
    for (c, f) in cells.iter() {
        assert_eq!(m.cell_of(f.spot), c);
        assert!(f.size > 0);
        assert!(
            m.clear_of(f.spot) >= BODY_RADIUS,
            "cell {c}'s best spot is stood on"
        );
    }
}

#[test]
fn a_circle_kept_out_of_is_only_on_its_own_level() {
    let m = dungeon(&[]);
    let (from, top) = (stand(&m, 5.0, 5.0, 0.0), stand(&m, 25.0, 5.0, 5.0));
    // Across the ramp's mouth, on the ramp's level: no way up.
    let near = Avoid {
        circles: vec![(12.0, 5.0, 1.0, 2.5)],
        ..Avoid::default()
    };
    assert!(m.path(from, top, 1.0, Some(&near)).is_none());
    // The same circle 10 m overhead keeps nothing.
    let over = Avoid {
        circles: vec![(12.0, 5.0, 11.0, 2.5)],
        ..Avoid::default()
    };
    assert!(m.path(from, top, 1.0, Some(&over)).is_some());
}
