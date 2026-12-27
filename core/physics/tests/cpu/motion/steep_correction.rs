//! A creature that comes to rest against a surface a little short of vertical, and is then walked
//! back to the floor by the server or drawn after the target it sticks to, stays on the floor.
//! Turned down such a surface, a step of half a meter is one of three. Fixture: one room with a
//! floor and a wall leaning back over it by ten degrees, as the Tusker Freehold's are.

use std::sync::Arc;

use pyreal_physics::geom::bsp::{BspNode, BspNodeKind, BspTree};
use pyreal_physics::geom::{Plane, Polygon, Sphere};
use pyreal_physics::source::{CellPortal, EnvCellGeometry};
use pyreal_physics::{PhysHandle, PhysicsWorld, StaticLandSource};
use pyreal_primitives::motion::MotionSource;
use pyreal_primitives::{CellId, Frame, LocalTime, ObjectId, Position, Quat, Vec3};

use crate::common::physics_fixture::sphere_body;

const ROOM: CellId = CellId(0x5848_0171);
const HALF: f32 = 20.0;
/// The wall's lean: its normal's upright part, too steep to stand on and still ground to land on.
const LEAN: f32 = 0.172;

fn node(kind: BspNodeKind, children: Option<u32>, in_polys: Vec<u32>) -> BspNode {
    BspNode {
        sphere: Sphere::new(Vec3::ZERO, HALF * 4.0),
        splitting_plane: Plane {
            normal: Vec3::new(0.0, 0.0, 1.0),
            d: 1000.0,
        },
        pos_child: children,
        neg_child: children,
        kind,
        in_polys,
    }
}

fn leaf(in_polys: Vec<u32>) -> BspNode {
    let kind = BspNodeKind::Leaf {
        leaf_index: 0,
        solid: false,
    };
    node(kind, None, in_polys)
}

/// The room: its floor at z = 0, and a wall that meets it at y = 0 and leans away to the north.
fn room() -> PhysicsWorld {
    let run = 10.0 * LEAN / (1.0 - LEAN * LEAN).sqrt();
    let floor = Polygon::new(vec![
        Vec3::new(-HALF, -HALF, 0.0),
        Vec3::new(HALF, -HALF, 0.0),
        Vec3::new(HALF, HALF, 0.0),
        Vec3::new(-HALF, HALF, 0.0),
    ]);
    let wall = Polygon::new(vec![
        Vec3::new(-HALF, 0.0, 0.0),
        Vec3::new(HALF, 0.0, 0.0),
        Vec3::new(HALF, run, 10.0),
        Vec3::new(-HALF, run, 10.0),
    ]);
    assert!(
        (wall.plane.normal.z - LEAN).abs() < 1e-3,
        "{:?}",
        wall.plane
    );
    assert!(wall.plane.normal.y < 0.0, "{:?}", wall.plane);
    let mut land = StaticLandSource::linear();
    land.add_cell(EnvCellGeometry {
        id: ROOM,
        physics_bsp: Some(Arc::new(BspTree {
            nodes: vec![leaf(vec![0, 1])],
            polygons: vec![floor, wall],
        })),
        cell_bsp: Some(Arc::new(BspTree {
            nodes: vec![node(BspNodeKind::Node, Some(1), vec![]), leaf(vec![])],
            polygons: vec![],
        })),
        portals: vec![CellPortal {
            other_cell_id: 0xFFFF_FFFF,
            portal: Polygon::new(vec![
                Vec3::new(-HALF, -HALF, 0.0),
                Vec3::new(HALF, -HALF, 0.0),
                Vec3::new(HALF, -HALF, 2.0),
                Vec3::new(-HALF, -HALF, 2.0),
            ]),
            portal_side: true,
            other_portal_id: 0,
            exact_match: false,
        }],
        ..EnvCellGeometry::default()
    });
    PhysicsWorld::new(Arc::new(land))
}

fn at(y: f32, z: f32) -> Position {
    Position::new(ROOM, Frame::new(Vec3::new(0.0, y, z), Quat::IDENTITY))
}

/// A creature that runs, drawn `pull` meters south every sub-step while it sticks to a target.
#[derive(Debug)]
struct Runner {
    pull: f32,
}

impl MotionSource for Runner {
    fn adjust_position_offset(&mut self, offset: &mut Frame, _quantum: f64) {
        offset.origin.y -= self.pull;
    }
    fn advance(&mut self, _quantum: f64) -> Frame {
        Frame::default()
    }
    fn tick_movement(&mut self, _now: LocalTime) {}
    fn hit_ground(&mut self) {}
    fn leave_ground(&mut self) {}
    fn process_hooks(&mut self) {}
    fn has_collision_geometry(&self) -> bool {
        true
    }
    fn motion_max_speed(&self, _use_adjusted: bool) -> Option<f32> {
        Some(10.0)
    }
}

/// The creature's lowest height over two seconds after it leaps at the wall and `then` happens.
fn lowest(pull: f32, then: impl FnOnce(&mut PhysicsWorld, PhysHandle)) -> f32 {
    let mut w = room();
    let viewer = w.create(ObjectId(0x5000_0001), sphere_body(0.5, 0.3, 1.0), true);
    assert!(w.enter_world(viewer, &at(-8.0, 0.01)), "the viewer stands");
    w.set_player(viewer);
    let h = w.create(ObjectId(0x8000_00F6), sphere_body(0.9, 0.6, 1.8), true);
    assert!(w.enter_world(h, &at(-2.0, 0.01)), "the creature stands");
    let o = w.get_mut(h).expect("the creature");
    o.set_motion(Box::new(Runner { pull: 0.0 }));
    let mut now = 1.0;
    // Leaping at the wall, and against it.
    let mut landed = false;
    w.get_mut(h)
        .expect("the creature")
        .set_velocity(Vec3::new(0.0, 5.7, 3.0), now);
    for _ in 0..30 {
        now += 1.0 / 30.0;
        w.use_time(LocalTime(now), false);
        let o = w.get(h).expect("the creature");
        if o.transient_state.in_contact() && !o.transient_state.on_walkable() {
            landed = true;
            break;
        }
    }
    assert!(landed, "the creature comes to rest against the wall");
    let o = w.get_mut(h).expect("the creature");
    o.set_motion(Box::new(Runner { pull }));
    then(&mut w, h);
    let mut lowest = f32::MAX;
    for _ in 0..60 {
        now += 1.0 / 30.0;
        w.use_time(LocalTime(now), false);
        lowest = lowest.min(w.get(h).expect("the creature").position.frame.origin.z);
    }
    lowest
}

/// Behaviour: movement.correction.a-creature-walked-off-a-steep-wall-stays-on-the-floor
#[test]
fn a_creature_walked_off_a_steep_wall_stays_on_the_floor() {
    let z = lowest(0.0, |w, h| {
        let corrected = w.move_or_teleport(h, &at(-3.0, 0.01), false, true);
        assert!(
            matches!(
                corrected,
                pyreal_physics::MoveOrTeleport::Interpolated { .. }
            ),
            "{corrected:?}"
        );
    });
    assert!(z > -0.1, "it went {z} m down through the floor");
}

/// Behaviour: movement.stick.a-creature-drawn-off-a-steep-wall-stays-on-the-floor
#[test]
fn a_creature_drawn_off_a_steep_wall_stays_on_the_floor() {
    let z = lowest(0.5, |_, _| {});
    assert!(z > -0.1, "it went {z} m down through the floor");
}
