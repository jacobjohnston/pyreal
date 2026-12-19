//! The way back to a route on the floor map, and the straight walk on it, ported from RynthAi's
//! `NavRecovery` (`PlanOnFloor`, `WalkOnFloor`, 2026-12-15).
//!
//! Where a dungeon has a floor map, the way back to the route after a fight and the stuck ladder's
//! detours are planned on it: down the middle of corridors and wide round corners, up and down
//! whatever floor there is, and never under or over the point it goes to. A character standing
//! beside the floor a body fits on (a metre past a corner, along the wall: Crystalline's door on
//! Mattekar) steps back onto it first. Where the map has no way, the caller plans as before.

use super::floor_map::{Avoid, FloorMap};
use super::floor_patrol::route_z;

/// A straight walk keeps the body's width off walls; a drop's edge may be nearer
/// (`StraightWalkRoom`).
pub const STRAIGHT_WALK_ROOM: f64 = 0.34;
/// The floor a walk ends on is the point's own when it is this near its height, metres
/// (`SameFloorM`).
pub const SAME_FLOOR: f64 = 1.0;
/// A way back keeps this far from walls where there is room, metres (`WayBackRoom`).
pub const WAY_BACK_ROOM: f64 = 1.5;
/// A point with less room than this round it is gone to exactly, no corner cut there
/// (`NavPoint.Doorway`).
pub const DOORWAY_CLEAR: f64 = 1.2;

/// One corner of a way on the floor: where, the cell its floor is in, and whether it is tight
/// enough to be gone to exactly.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FloorStep {
    pub x: f64,
    pub y: f64,
    /// The floor's height as a route point carries it ([`route_z`]).
    pub z: f64,
    pub cell: u32,
    pub doorway: bool,
}

/// What the floor map says of the way from the character to a point.
#[derive(Debug, Clone, PartialEq)]
pub enum FloorWay {
    /// The straight walk is clear: no way need be planned.
    Straight,
    /// The corners of the walk, the point itself left out.
    Way(Vec<FloorStep>),
}

/// Whether the straight walk from `from` to `to` keeps to the floor map (`WalkOnFloor`): every
/// step on floor, a body's width clear, and ending on the point's own floor, not under or over
/// it. A `to` height of exactly 0 is not recorded, and any floor will do. `None` when the
/// character isn't on the map's floor.
#[must_use]
#[allow(clippy::float_cmp)] // exactly 0 is "not recorded"
pub fn walk_on_floor(map: &FloorMap, from: (f64, f64, f64), to: (f64, f64, f64)) -> Option<bool> {
    let (px, py, pz) = from;
    map.stand(px, py, pz, 1.0, 1.5)?;
    let end = map.straight_walk(px, py, pz, to.0, to.1, STRAIGHT_WALK_ROOM, None);
    Some(end.is_some_and(|z| to.2 == 0.0 || (z - to.2).abs() <= SAME_FLOOR))
}

/// The way on the floor map from the character at `from` to the point at `to` (`PlanOnFloor`),
/// keeping [`WAY_BACK_ROOM`] from walls where there is room and out of what `avoid` keeps out of
/// (lava, acid, portals). [`FloorWay::Straight`] when the walk there is straight and the character
/// stands where a body fits. `Err` says why there is none.
pub fn way_on_floor(
    map: &FloorMap,
    from: (f64, f64, f64),
    to: (f64, f64, f64),
    avoid: &Avoid<'_>,
) -> Result<FloorWay, &'static str> {
    let start = map
        .stand(from.0, from.1, from.2, 3.0, 2.5)
        .ok_or("you aren't on the dungeon's floor map")?;
    let goal = map
        .stand(to.0, to.1, to.2, 3.0, 2.5)
        .ok_or("nobody can stand at the waypoint on the dungeon's floor map")?;
    let path = map
        .path(start, goal, WAY_BACK_ROOM, Some(avoid))
        .ok_or("no walkable way on the dungeon's floor map")?;
    let mut pulled = map.pull(&path, WAY_BACK_ROOM, Some(avoid));
    // The character beside the floor a body fits on: back onto it first.
    let beside = walk_on_floor(map, from, to) == Some(false);
    if pulled.len() <= 2 && !beside {
        return Ok(FloorWay::Straight);
    }
    let first = if beside && pulled.len() > 1 {
        let (nx, ny, _) = map.at(pulled[1]);
        if let Some(aside) = map.step_aside(from.0, from.1, from.2, nx, ny, Some(avoid)) {
            pulled[0] = aside;
        }
        0
    } else {
        1
    };
    let last = pulled.len().saturating_sub(1);
    let mut spots = pulled.get(first..last).unwrap_or(&[]).to_vec();
    // The step aside may be the first corner itself: one point there, not two.
    spots.dedup();
    Ok(FloorWay::Way(
        spots
            .iter()
            .map(|&k| {
                let (x, y, z) = map.at(k);
                FloorStep {
                    x,
                    y,
                    z: route_z(z),
                    cell: map.cell_of(k),
                    doorway: map.clear_of(k) < DOORWAY_CLEAR,
                }
            })
            .collect(),
    ))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::{walk_on_floor, way_on_floor, FloorWay};
    use crate::dungeon::floor_map::tests::dungeon;
    use crate::dungeon::floor_map::Avoid;

    /// The test dungeon of `floor_map_tests`: room 1 at 0, a ramp (cell 2) up to room 3 at 5, and
    /// room 4 under a 6 m drop off room 1.
    #[test]
    fn the_straight_walk_on_the_floor_ends_on_the_points_own_level() {
        let m = dungeon(&[]);
        assert_eq!(
            walk_on_floor(&m, (5.0, 5.0, 0.0), (25.0, 5.0, 5.0)),
            Some(true)
        );
        // Its height not recorded: any floor the walk ends on.
        assert_eq!(
            walk_on_floor(&m, (5.0, 5.0, 0.0), (25.0, 5.0, 0.0)),
            Some(true)
        );
        // Recorded on another floor than the walk ends on.
        assert_eq!(
            walk_on_floor(&m, (5.0, 5.0, 0.0), (25.0, 5.0, 9.0)),
            Some(false)
        );
        // Over the drop.
        assert_eq!(
            walk_on_floor(&m, (5.0, 5.0, 0.0), (5.0, 15.0, -6.0)),
            Some(false)
        );
        // Off the map.
        assert_eq!(walk_on_floor(&m, (50.0, 50.0, 0.0), (5.0, 5.0, 0.0)), None);
    }

    #[test]
    fn the_way_back_goes_round_the_wall_up_the_ramp_and_never_over_the_drop() {
        let m = dungeon(&[]);
        let avoid = Avoid::default();
        assert_eq!(
            way_on_floor(&m, (4.0, 5.0, 0.0), (7.0, 5.0, 0.0), &avoid),
            Ok(FloorWay::Straight)
        );
        // From the corner behind the wall beside the ramp's mouth to the upper room: round it.
        let Ok(FloorWay::Way(steps)) = way_on_floor(&m, (8.5, 9.0, 0.0), (25.0, 5.0, 5.0), &avoid)
        else {
            panic!("a way round");
        };
        assert!(!steps.is_empty());
        for s in &steps {
            assert!(
                m.stand(s.x, s.y, s.z, 0.6, 0.6).is_some(),
                "on the floor: {s:?}"
            );
            assert!(s.z != 0.0, "a floor at 0 is written a centimetre up");
        }
        // The room under the drop has no way to it.
        assert!(way_on_floor(&m, (5.0, 5.0, 0.0), (5.0, 15.0, -6.0), &avoid).is_err());
        // Nor the upper room, with the ramp's floor lava.
        let lava = BTreeSet::from([2]);
        let hot = Avoid {
            cells: Some(&lava),
            ..Avoid::default()
        };
        assert!(way_on_floor(&m, (5.0, 5.0, 0.0), (25.0, 5.0, 5.0), &hot).is_err());
        // Nor from off the map.
        assert!(way_on_floor(&m, (50.0, 50.0, 0.0), (5.0, 5.0, 0.0), &avoid).is_err());
    }
}
