//! A cell's walk passes over objects too far away to touch without placing their shapes, and every
//! outcome is the one it has when each object is tested in full.
//! Fixture: synthetic crowds from a fixed random sequence.

use std::sync::Arc;

use pyreal_physics::geom::{CylSphere, Sphere};
use pyreal_physics::obj::WeenieRestrictions;
use pyreal_physics::transition::collide::{
    find_obj_collisions_geom, ObjGeometry, ObjectCollisions,
};
use pyreal_physics::transition::TransitionCtx;
use pyreal_physics::{
    globals, landdefs, EnvCellGeometry, LandSource, LandblockCollision, PhysHandle, PhysicsState,
    PhysicsWorld, Plane, ScriptedMotion, SetupGeometry, Transition, TransitionState, V3,
};
use pyreal_primitives::num::math;
use pyreal_primitives::{CellId, Frame, LandblockId, LocalTime, ObjectId, Position, Quat, Vec3};

use crate::common::physics_fixture::flat_land;

/// The flat land with every candidate tested in full, as a world's own object test.
struct InFull(Arc<dyn LandSource>);

impl ObjectCollisions for InFull {
    fn find_obj_collisions(
        &self,
        ctx: &TransitionCtx<'_>,
        t: &mut Transition,
        other: PhysHandle,
    ) -> TransitionState {
        let o = ctx.objects.get(other).expect("live");
        let frames = o.part_frames.as_deref().map(Vec::as_slice);
        let geometry = ObjGeometry::Setup(&o.geometry, frames);
        find_obj_collisions_geom(ctx, t, other, o.state, geometry, o.scale, &o.position)
    }
}

impl LandSource for InFull {
    fn landblock(&self, id: LandblockId) -> Option<Arc<LandblockCollision>> {
        self.0.landblock(id)
    }
    fn height_table(&self) -> &[f32; globals::LAND_HEIGHT_TABLE_LEN] {
        self.0.height_table()
    }
    fn env_cell(&self, cell: CellId) -> Option<Arc<EnvCellGeometry>> {
        self.0.env_cell(cell)
    }
    fn object_collisions(&self) -> Option<&dyn ObjectCollisions> {
        Some(self)
    }
}

struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 >> 32
    }
    #[allow(clippy::cast_precision_loss)]
    fn within(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * (self.next() as f32 / u32::MAX as f32)
    }
    fn one_in(&mut self, n: u64) -> bool {
        self.next().is_multiple_of(n)
    }
    fn vec(&mut self, across: f32, up: f32) -> Vec3 {
        Vec3::new(
            self.within(-across, across),
            self.within(-across, across),
            self.within(-up, up),
        )
    }
    /// Any rotation, a few of them well off unit length.
    fn rotation(&mut self) -> Quat {
        let q = [(); 4].map(|()| self.within(-1.0, 1.0));
        let length = q.iter().map(|c| c * c).sum::<f32>().sqrt().max(0.01);
        let to = if self.one_in(6) {
            self.within(0.5, 1.6)
        } else {
            1.0
        };
        let [w, x, y, z] = q.map(|c| c / length * to);
        Quat::new(w, x, y, z)
    }
}

/// Beside the corner of four landblocks, so bodies and moves cross their edges.
fn at(offset: Vec3, rotation: Quat) -> Position {
    let mut cell = LandblockId::new(0xA9, 0xB4).cell(1);
    let mut origin = Vec3::new(offset.x + 190.0, offset.y + 190.0, offset.z + 20.0);
    assert!(landdefs::adjust_to_outside(&mut cell, &mut origin));
    Position::new(cell, Frame::new(origin, rotation))
}

fn shape(r: &mut Random) -> Arc<SetupGeometry> {
    let mut g = SetupGeometry {
        step_up_height: 0.6,
        step_down_height: 1.5,
        sorting_sphere: Sphere::new(Vec3::new(0.0, 0.0, 0.9), 0.9),
        ..SetupGeometry::default()
    };
    for _ in 0..1 + r.next() % 3 {
        let mut c = r.vec(0.8, 0.8);
        c.z += 0.9;
        g.spheres.push(Sphere::new(c, r.within(0.05, 0.7)));
    }
    if r.one_in(5) {
        g.cyl_spheres.push(CylSphere {
            low_pt: r.vec(0.3, 0.1),
            radius: r.within(0.1, 0.8),
            height: r.within(0.2, 2.5),
        });
    }
    if r.one_in(8) {
        g.camera_cyl_spheres.push(CylSphere {
            low_pt: r.vec(3.0, 1.0),
            radius: 1.0,
            height: 2.0,
        });
    }
    Arc::new(g)
}

/// One crowd, the same for the same `seed`: bodies standing, walking, ethereal and still, with
/// missiles going through them.
fn crowd(land: Arc<dyn LandSource>, seed: u64) -> (PhysicsWorld, Vec<PhysHandle>) {
    let mut w = PhysicsWorld::new(land);
    let r = &mut Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let across = r.within(1.5, 9.0);
    let bodies = (0..26_u32).map(|i| {
        let missile = i >= 18;
        let g = shape(r);
        let h = w.create(ObjectId(0x5000_0000 + i), g, true);
        let mut offset = r.vec(across, 0.0);
        offset.z = if missile { r.within(0.1, 3.0) } else { 0.0 };
        let turn = r.within(-3.0, 3.0);
        let pos = at(
            offset,
            if r.one_in(2) {
                r.rotation()
            } else {
                Quat::new(math::cosf(turn), 0.0, 0.0, math::sinf(turn))
            },
        );
        w.enter_cell(h, pos.cell);
        w.set_weenie_restrictions(
            h,
            (!r.one_in(4)).then(|| WeenieRestrictions {
                is_creature: !r.one_in(4),
                is_player: r.one_in(3),
                is_pk: r.one_in(2),
                ..WeenieRestrictions::default()
            }),
        );
        let mut state = PhysicsState::DEFAULT.0;
        let o = w.get_mut(h).expect("live");
        o.position = pos;
        o.scale = if r.one_in(3) { r.within(0.1, 4.0) } else { 1.0 };
        if missile {
            state |= 0x340;
            o.velocity_vector = r.vec(40.0, 8.0);
        } else {
            if r.one_in(6) {
                state |= 0x4;
            }
            let step = Frame::new(r.vec(0.3, 0.0), Quat::IDENTITY);
            o.set_motion(Box::new(ScriptedMotion::new(vec![step; 64], true)));
            if r.one_in(5) {
                o.velocity_vector = r.vec(4.0, 9.0);
            } else {
                o.contact_plane = Plane {
                    normal: Vec3::new(0.0, 0.0, 1.0),
                    d: -20.0,
                };
                o.contact_plane_cell_id = pos.cell;
                o.transient_state.set_contact(true);
                o.set_on_walkable(true);
            }
        }
        o.state = PhysicsState(state);
        o.calc_acceleration();
        o.transient_state.set_active_bit(true);
        o.update_time = 0.0;
        w.calc_cross_cells(h, false);
        h
    });
    let bodies = bodies.collect();
    (w, bodies)
}

/// A transition as text to the last bit, without its counters, and how many objects it passed over.
fn told(t: Option<Transition>) -> (String, u32) {
    let Some(mut t) = t else {
        return ("refused".to_owned(), 0);
    };
    let passed = std::mem::take(&mut t.counters).objects_out_of_reach;
    (format!("{t:?}"), passed)
}

#[test]
fn a_crowd_steps_as_it_does_when_every_object_is_tested_in_full() {
    let mut touched = 0;
    for seed in 1..=250 {
        let (mut quick, bodies) = crowd(flat_land(), seed);
        let (mut full, same) = crowd(Arc::new(InFull(flat_land())), seed);
        assert_eq!(bodies, same);
        for tick in 1..=12 {
            let now = LocalTime(f64::from(tick) / 30.0);
            assert_eq!(quick.use_time(now, false), full.use_time(now, false));
            for &h in &bodies {
                assert_eq!(
                    format!("{:?}", quick.get(h)),
                    format!("{:?}", full.get(h)),
                    "crowd {seed}, tick {tick}"
                );
            }
            let notices: Vec<_> = quick.drain_notices().collect();
            touched += notices.len();
            assert_eq!(
                format!("{notices:?}"),
                format!("{:?}", full.drain_notices().collect::<Vec<_>>())
            );
        }
    }
    assert!(touched > 1000, "the crowds meet each other: {touched}");
}

#[test]
fn a_sweep_a_placement_and_a_look_come_out_as_when_tested_in_full() {
    let (mut passed, mut hit) = (0, 0);
    for seed in 1..=250 {
        let (mut quick, bodies) = crowd(flat_land(), seed);
        let (mut full, _) = crowd(Arc::new(InFull(flat_land())), seed);
        let r = &mut Random(seed | 1 << 40);
        for &h in &bodies {
            let from = quick.get(h).expect("live").position;
            let mut to = from;
            to.frame.origin = to.frame.origin.add(r.vec(5.0, 1.5));
            let eye = Sphere::new(Vec3::ZERO, 0.3);
            let each = |w: &mut PhysicsWorld| {
                [
                    told(w.transition(h, &from, &to, false)),
                    told(w.placement_transition(h, &to)),
                    told(w.sweep_sight(h, 0x5C, eye, from.cell, &from, &to)),
                    told(w.sweep_camera(h, 0x5C, eye, from.cell, &from, &to)),
                ]
            };
            for ((a, near), (b, none)) in each(&mut quick).into_iter().zip(each(&mut full)) {
                assert_eq!(a, b, "crowd {seed}");
                assert_eq!(none, 0);
                passed += near;
                hit += u32::from(!a.contains("last_collided_object: None"));
            }
        }
    }
    assert!(passed > 100_000, "far objects are passed over: {passed}");
    assert!(hit > 1000, "and near ones met: {hit}");
}
