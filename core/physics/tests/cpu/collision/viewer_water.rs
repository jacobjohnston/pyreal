//! The camera's viewer sphere stays over the surface of deep water, and a line of sight passes
//! under it to the ground a body stands on there, as a missile does.
//! Fixture: synthetic state, geometry and reference vectors.

use std::sync::Arc;

use pyreal_physics::geom::Sphere;
use pyreal_physics::land::VERTEX_COUNT;
use pyreal_physics::transition::ObjectInfoState;
use pyreal_physics::{
    globals, LandblockCollision, PhysHandle, PhysicsWorld, StaticLandSource, Transition,
};
use pyreal_primitives::{Frame, LandblockId, ObjectId, Position, Quat, Vec3};

use crate::common::physics_fixture::player_geometry;

const BLOCK: LandblockId = LandblockId::new(0xA9, 0xB4);
/// The land's height, that of the index 10 in the linear table.
const SURFACE: f32 = 20.0;

/// A flat landblock of deep water with a dry eastern shore.
fn sea() -> PhysicsWorld {
    let mut table = [0.0_f32; globals::LAND_HEIGHT_TABLE_LEN];
    for (z, i) in table.iter_mut().zip(0_u16..) {
        *z = 2.0 * f32::from(i);
    }
    let mut terrain = [16_u16 << 2; VERTEX_COUNT];
    terrain[8 * 9..].fill(0);
    let block = LandblockCollision::build(
        BLOCK,
        Box::new([10; VERTEX_COUNT]),
        Box::new(terrain),
        false,
        8,
        &table,
    )
    .expect("a full-detail block");
    let mut land = StaticLandSource::linear();
    land.add_block(block);
    PhysicsWorld::new(Arc::new(land))
}

fn at(x: f32, z: f32) -> Position {
    let mut c = BLOCK.cell(1);
    let mut origin = Vec3::new(x, 60.0, z);
    pyreal_physics::landdefs::adjust_to_outside(&mut c, &mut origin);
    Position::new(c, Frame::new(origin, Quat::IDENTITY))
}

type Sweep = fn(
    &mut PhysicsWorld,
    PhysHandle,
    u32,
    Sphere,
    pyreal_primitives::CellId,
    &Position,
    &Position,
) -> Option<Transition>;

/// Whether a 0.15 m sphere swept across the water by `sweep`, `z` over its surface, gets across.
fn crosses(sweep: Sweep, state: u32, z: f32) -> bool {
    let mut w = sea();
    let mover = w.create(ObjectId(1), player_geometry(), true);
    let (from, to) = (at(30.0, SURFACE + z), at(60.0, SURFACE + z));
    let sphere = Sphere::new(Vec3::ZERO, 0.15);
    sweep(&mut w, mover, state, sphere, from.cell, &from, &to)
        .is_some_and(|t| pyreal_physics::math::distance(&t.sphere_path.curr_pos, &to) < 0.1)
}

#[test]
fn a_line_of_sight_passes_deep_water_as_a_missile_does_and_the_camera_does_not() {
    let viewer = globals::VIEWER_OBJECT_INFO_STATE;
    for (z, water, camera) in [
        // Well over the surface.
        (0.5, true, true),
        // An eye a metre over feet that stand 0.9 m down.
        (1.0 - globals::WATER_DEPTH_ENTIRELY, true, false),
        // Under the ground a body stands on.
        (-0.85, false, false),
    ] {
        assert_eq!(
            crosses(PhysicsWorld::sweep_sight, viewer, z),
            water,
            "a sight at {z}"
        );
        assert_eq!(
            crosses(PhysicsWorld::sweep_sphere, ObjectInfoState::PATH_CLIPPED, z),
            water,
            "a missile at {z}"
        );
        assert_eq!(
            crosses(PhysicsWorld::sweep_sphere, viewer, z),
            camera,
            "the camera at {z}"
        );
    }
}
