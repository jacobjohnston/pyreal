//! A strike spell's projectile, made high over its target and sent down at it, falls to it.
//! Fixture: flat land, a one-sphere projectile with the server's projectile state.

use std::sync::Arc;

use pyreal_physics::geom::Sphere;
use pyreal_physics::{math, PhysHandle, PhysicsState, PhysicsWorld, SetupGeometry, V3};
use pyreal_primitives::{Frame, LandblockId, LocalTime, ObjectId, Position, Quat, Vec3};

use crate::common::physics_fixture::flat_world;

/// `INELASTIC | SCRIPTED_COLLISION | LIGHTING_ON | PATHCLIPPED | ALIGNPATH | MISSILE |
/// REPORT_COLLISIONS`, a spell projectile's state as the server sends it.
const PROJECTILE: u32 = 0x0002_8B48;

fn projectile(w: &mut PhysicsWorld, from: Vec3, to: Vec3, speed: f32) -> PhysHandle {
    let g = Arc::new(SetupGeometry {
        spheres: vec![Sphere::new(Vec3::ZERO, 0.2)],
        sorting_sphere: Sphere::new(Vec3::ZERO, 0.2),
        radius: 0.283,
        height: 0.4,
        allow_free_heading: true,
        ..SetupGeometry::default()
    });
    let h = w.create(ObjectId(9), g, true);
    let mut cell = LandblockId::new(0xA9, 0xB4).cell(1);
    let mut origin = from;
    pyreal_physics::landdefs::adjust_to_outside(&mut cell, &mut origin);
    w.enter_cell(h, cell);
    let dir = to.sub(from).normalize();
    let mut frame = Frame::new(from, Quat::IDENTITY);
    math::set_vector_heading(&mut frame, dir);
    {
        let o = w.get_mut(h).expect("live");
        o.state = PhysicsState(PROJECTILE);
        o.position = Position::new(cell, frame);
        o.update_time = 0.0;
        o.set_velocity(dir.mul(speed), 0.0);
    }
    w.calc_cross_cells(h, false);
    h
}

fn run(w: &mut PhysicsWorld, h: PhysHandle, seconds: f64) -> Vec<Vec3> {
    let mut t = 0.0;
    let mut path = Vec::new();
    while t < seconds {
        t += 1.0 / 30.0;
        w.use_time(LocalTime(t), false);
        path.push(w.get(h).expect("live").position.frame.origin);
    }
    path
}

#[test]
fn a_strike_falls_from_high_over_its_target() {
    let mut w = flat_world();
    let target = Vec3::new(100.0, 100.0, 21.0);
    let from = Vec3::new(100.0, 95.0, 55.0);
    let h = projectile(&mut w, from, target, 18.0);
    let path = run(&mut w, h, 1.0);
    let end = *path.last().expect("steps");
    assert!(end.z < 45.0, "the strike hangs in the sky: {end:?}");
}

#[test]
fn a_bolt_flies_level_to_its_target() {
    let mut w = flat_world();
    let h = projectile(
        &mut w,
        Vec3::new(100.0, 80.0, 21.0),
        Vec3::new(100.0, 100.0, 21.0),
        18.0,
    );
    let end = *run(&mut w, h, 0.5).last().expect("steps");
    assert!(end.y > 85.0, "the bolt hangs where it was made: {end:?}");
}
