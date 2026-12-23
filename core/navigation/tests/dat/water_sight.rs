//! Lines of sight between bodies standing in water, on real coasts: deep water stands a body 0.9 m
//! under the land's surface, so its line of sight runs just over that surface, or in it.

use std::sync::Arc;

use pyreal_client_runtime::sight::{Sight, SIGHT_RADIUS};
use pyreal_navigation::NavConfig;
use pyreal_physics::globals::{WATER_DEPTH_ENTIRELY, WATER_DEPTH_NONE};
use pyreal_physics::transition::ObjectInfoState;
use pyreal_physics::{LandSource, PhysHandle, Sphere};
use pyreal_primitives::{LandblockId, ObjectId, Position, Vec3};

use crate::common::*;

/// How high above the feet a line of sight is looked along, metres.
const EYE: f32 = 1.0;

/// A body's eye standing at `(x, y)` of `block`, and the depth of the water it stands in.
fn eye_at(d: &Dungeon, block: u16, x: f32, y: f32) -> (Position, f32) {
    let mut p = ground(d, block, x, y);
    let land = d.nav.source().land.landblock(LandblockId(block));
    let depth = land
        .expect("the block has terrain")
        .get_water_depth(p.cell, p.frame.origin);
    p.frame.origin.z += EYE - depth;
    (p, depth)
}

/// Whether a missile the size of a line of sight flies straight from `a` to `b`.
fn flown(d: &mut Dungeon, mover: PhysHandle, a: &Position, b: &Position) -> bool {
    let mut end = *a;
    end.frame.origin = pyreal_physics::math::pos_localtoglobal(a, b, Vec3::ZERO);
    let sphere = Sphere::new(Vec3::ZERO, SIGHT_RADIUS);
    d.world
        .sweep_sphere(
            mover,
            ObjectInfoState::PATH_CLIPPED,
            sphere,
            a.cell,
            a,
            &end,
        )
        .is_some_and(|t| pyreal_physics::math::distance(&t.sphere_path.curr_pos, &end) <= 0.1)
}

/// Two bodies in deep water, or one there and one on the shore, see each other wherever a missile
/// flies between them: on Dark Isle, which rose late in the game, and on coasts of every era.
#[test]
fn bodies_in_deep_water_see_each_other_wherever_a_missile_flies() {
    for (era, block) in [
        (Era::EndOfRetail, 0xC8E9), // Dark Isle, where its portal lands
        (Era::EndOfRetail, 0xC1F6), // Dark Isle, a spawn in the sea
        (Era::EndOfRetail, 0xBFEB),
        (Era::Feb2005, 0xBFEB),
        (Era::Launch1999, 0xC1E9),
    ] {
        let mut d = load_from(store_of(era), &[block], false, NavConfig::default());
        let mover = d
            .world
            .create(ObjectId(0x5000_0004), Arc::clone(&d.player), true);
        let steps = || (0..10_u8).map(|k| 10.0 + f32::from(k) * 19.0);
        let eyes: Vec<(Position, f32)> = steps()
            .flat_map(|x| steps().map(move |y| (x, y)))
            .map(|(x, y)| eye_at(&d, block, x, y))
            .collect();
        let (mut deep, mut shore) = (0, 0);
        for (i, (a, da)) in eyes.iter().enumerate() {
            for (b, db) in &eyes[i + 1..] {
                let one_deep = da.max(*db) == WATER_DEPTH_ENTIRELY;
                if !one_deep || pyreal_physics::math::distance(a, b) > 50.0 {
                    continue;
                }
                let flies = flown(&mut d, mover, a, b);
                let seen = Sight::new(&mut d.world, mover).clear(a, b) == Some(true);
                assert_eq!(seen, flies, "{} {block:04X}: {a:?} to {b:?}", era.name());
                deep += usize::from(seen && da == db);
                shore += usize::from(seen && da.min(*db) == WATER_DEPTH_NONE);
            }
        }
        println!(
            "{} {block:04X}: {deep} lines in deep water, {shore} to the shore",
            era.name()
        );
        assert!(deep > 100 && shore > 0, "{deep} deep, {shore} to the shore");
    }
}
