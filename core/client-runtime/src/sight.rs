//! Lines of sight: whether a straight line between two places is clear, as a bolt or an arrow
//! flies it; and whether a body walks it.
//!
//! A small sphere is swept from one end toward the other through the collision the body walks in,
//! the camera's own sweep: the cells' walls and floors, the ground, buildings, and the objects that
//! stop a body (a closed door, a tree, a rock), creatures aside. The line is clear when the sphere
//! reaches the far end. Water stops it no more than it stops a missile: the ground under water is
//! met where a body stands on it, up to 0.9 m down, not at the surface the camera keeps above.
//!
//! A straight walk ([`Sight::walkable`](crate::sight::Sight::walkable)) is judged as the planner
//! judges a place to stand: a sphere nearly the body's width swept at its knees and at its head,
//! which meets the walls, a low table or an altar the body cannot step onto, and anything placed in
//! the way; and the floor looked for under the line every [`FLOOR_STEP`]
//! metres, each no more than a step above or below the last, so a walk that would step off a ledge
//! or into a pit is not straight. Outdoors the floor must also be land the server walks: no
//! triangle too steep to stand on and no landblock of water.

use std::cell::RefCell;

use pyreal_physics::{PhysHandle, PhysicsWorld, Sphere};
use pyreal_primitives::{ObjectId, Position, Vec3};

use crate::frame_hook::{RayHit, RayWhat, SightAsk, SightSeen, WalkSeen, WalkWhy};

use crate::flight::{Flight, Path, ARC_SPELL_AIM, ARC_SPELL_CLOSE, FLAT, GRAVITY, MISSILE_FROM};

/// The radius of the sphere swept along a line of sight, metres: about a bolt's.
pub const SIGHT_RADIUS: f32 = 0.15;

/// How near the far end the sphere must come for the line to be clear, metres.
const REACH: f32 = 0.1;

/// The sphere a straight walk is swept with: a little narrower than the body's 0.48 m, so a body
/// standing against a wall can walk away along it.
pub const BODY_RADIUS: f32 = 0.42;

/// The heights above the feet a straight walk is swept at: the knees, as high as the body steps
/// over (its 0.6 m step up plus the sphere), and the head.
pub const BODY_HEIGHTS: [f32; 2] = [1.02, 1.4];

/// How far apart the floor is looked for along a straight walk, metres.
pub const FLOOR_STEP: f32 = 0.3;

/// The most the floor may rise or fall from one look to the next, metres: the body's step.
pub const FLOOR_RISE: f32 = 0.6;

/// How far the floor at the walk's end may be from the end's own height, metres.
const END_RISE: f32 = 1.0;

/// The world a line of sight is swept through, for one frame, whose bodies the frame also reads.
pub struct Sight<'w> {
    world: RefCell<&'w mut PhysicsWorld>,
    mover: PhysHandle,
}

impl std::fmt::Debug for Sight<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sight").finish_non_exhaustive()
    }
}

/// An arc spell to judge ([`Sight::arc_lands`]): its speed over the ground, the room its path is
/// given above its middle, and the radius it is swept at.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ArcShot {
    pub speed: f32,
    pub room: f32,
    pub radius: f32,
}

/// A missile to judge ([`Sight::missile_lands`]): its launch speed, how high up its target's body it
/// is aimed as a share of the body's height, the room its path is given above its middle, and the
/// radius it is swept at.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MissileShot {
    pub speed: f32,
    pub aim: f32,
    pub room: f32,
    pub radius: f32,
}

/// A shot on its way: the target's feet in the shooter's space and its radius and height, the
/// shooter's height, how far ahead of and above the shooter's feet it starts, how far above them it
/// comes down, and how it flies.
struct Flown {
    feet: Vec3,
    head: f32,
    its: (f32, f32),
    ahead: f32,
    up: f32,
    falls: f32,
    flight: Flight,
    radius: f32,
}

/// The radius the server reads of a body: its first cylinder's, else its first sphere's.
fn body_radius(o: &pyreal_physics::PhysicsObj) -> f32 {
    let g = &o.geometry;
    let cylinder = g.cyl_spheres.first().map(|c| c.radius);
    cylinder
        .or_else(|| g.spheres.first().map(|s| s.radius))
        .unwrap_or(0.0)
        * o.scale
}

impl<'w> Sight<'w> {
    /// Lines of sight through `world`, swept on behalf of `mover` (the player's body, which the
    /// sweep does not collide with).
    pub fn new(world: &'w mut PhysicsWorld, mover: PhysHandle) -> Self {
        Self {
            world: RefCell::new(world),
            mover,
        }
    }

    /// Whether object `id`'s body lets everything pass (ethereal) as the client simulates it: a
    /// door's own animation opens and shuts its body. `None` where the client holds no body for it.
    #[must_use]
    pub fn ethereal(&self, id: pyreal_primitives::ObjectId) -> Option<bool> {
        let world = self.world.try_borrow().ok()?;
        let body = world.by_object_id(id)?;
        world.get(body).map(|o| o.state.is_ethereal())
    }

    /// Whether `cell` is an interior with no view of the sky; `None` for a land cell or one the
    /// world does not hold.
    #[must_use]
    pub fn sealed(&self, cell: pyreal_primitives::CellId) -> Option<bool> {
        let world = self.world.try_borrow().ok()?;
        world.land().env_cell(cell).map(|g| !g.seen_outside)
    }

    /// Whether the straight line from `from` to `to` is clear; `None` when the sweep cannot be
    /// made (no place to start it from).
    #[must_use]
    pub fn clear(&self, from: &Position, to: &Position) -> Option<bool> {
        let mut world = self.world.try_borrow_mut().ok()?;
        // The cell the raised start stands in: indoors, the interior cell holding the point (a
        // metre up may be another room's); outdoors, its land cell.
        let start_cell = world
            .adjust_position(from, Vec3::ZERO)
            .and_then(|(_, c)| c)
            .unwrap_or(from.cell);
        let start = Position::new(start_cell, from.frame);
        // The far end in the start's own space, across landblocks.
        let mut end = *to;
        end.frame.origin = pyreal_physics::math::pos_localtoglobal(&start, to, Vec3::ZERO);
        let end = Position::new(start_cell, end.frame);
        let t = world.sweep_sight(
            self.mover,
            pyreal_physics::globals::VIEWER_OBJECT_INFO_STATE,
            Sphere::new(Vec3::ZERO, SIGHT_RADIUS),
            start_cell,
            &start,
            &end,
        )?;
        Some(pyreal_physics::math::distance(&t.sphere_path.curr_pos, &end) <= REACH)
    }

    /// Whether the straight line from `from` to `to` is clear of the bodies of the creatures `solid`
    /// too, which [`Self::clear`] passes: a server's walls that are creatures.
    #[must_use]
    pub fn clear_of(&self, from: &Position, to: &Position, solid: &[ObjectId]) -> Option<bool> {
        let creatures = |on: bool, bodies: &[PhysHandle]| {
            let mut world = self.world.try_borrow_mut().ok()?;
            for h in bodies {
                if let Some(w) = world.get_mut(*h).and_then(|o| o.weenie.as_mut()) {
                    w.is_creature = on;
                }
            }
            Some(())
        };
        let bodies: Vec<PhysHandle> = {
            let world = self.world.try_borrow().ok()?;
            let creature = |h: &PhysHandle| {
                let weenie = world.get(*h).and_then(|o| o.weenie.as_ref());
                weenie.is_some_and(|w| w.is_creature)
            };
            let found = solid.iter().filter_map(|id| world.by_object_id(*id));
            found.filter(creature).collect()
        };
        // A line of sight stops at any body but a creature's.
        creatures(false, &bodies)?;
        let clear = self.clear(from, to);
        creatures(true, &bodies)?;
        clear
    }

    /// Whether what is sent from `from` flies to `to` as `flight` does: along the straight line
    /// where its path hardly rises above that, else along the path itself, swept a straight piece
    /// at a time. `Some(false)` where it meets something or cannot reach so far; `None` where the
    /// sweep cannot be made.
    #[must_use]
    pub fn flies(&self, from: &Position, to: &Position, flight: Flight) -> Option<bool> {
        let (start, end) = {
            let world = self.world.try_borrow_mut().ok()?;
            let cell = world
                .adjust_position(from, Vec3::ZERO)
                .and_then(|(_, c)| c)
                .unwrap_or(from.cell);
            let start = Position::new(cell, from.frame);
            (
                start,
                pyreal_physics::math::pos_localtoglobal(&start, to, Vec3::ZERO),
            )
        };
        let a = start.frame.origin;
        let run = ((end.x - a.x).powi(2) + (end.y - a.y).powi(2)).sqrt();
        if run < 0.05 {
            return self.clear(from, to);
        }
        let Some(path) = flight.path(run, end.z - a.z) else {
            return Some(false);
        };
        if path.sag() < FLAT {
            return self.clear(from, to);
        }
        let mut world = self.world.try_borrow_mut().ok()?;
        self.follow(&mut world, &start, end, &path, 1.0, SIGHT_RADIUS)
    }

    /// Whether an arc spell cast from `from` at the body of `target`, whose feet are at `to`,
    /// lands on it, by the path the server gives it: from the caster's own height, a little ahead
    /// of the caster, to [`ARC_SPELL_AIM`] of the target's height, going `speed` metres a second
    /// over the ground, with `room` above its middle, till a sphere of `radius` touches the body.
    /// The server also bursts it at once where a wall is between its start and the caster's head.
    /// `None` where the client holds no body for either or the sweep cannot be made.
    #[must_use]
    pub fn arc_lands(
        &self,
        from: &Position,
        to: &Position,
        target: ObjectId,
        shot: ArcShot,
    ) -> Option<bool> {
        let mut world = self.world.try_borrow_mut().ok()?;
        let me = world.get(self.mover)?;
        let (my_radius, my_height) = (body_radius(me), me.height());
        let them = world.get(world.by_object_id(target)?)?;
        let (its_radius, its_height) = (body_radius(them), them.height());
        if my_height <= 0.0 || its_height <= 0.0 {
            return None;
        }
        let r = shot.radius;
        let feet = pyreal_physics::math::pos_localtoglobal(from, to, Vec3::ZERO);
        let a = from.frame.origin;
        let (dx, dy, dz) = (feet.x - a.x, feet.y - a.y, feet.z - a.z);
        let run = (dx * dx + dy * dy).sqrt();
        let aim = dz + its_height * ARC_SPELL_AIM;
        // Where the server puts it: ahead by both radii twice, once at a body this near, and
        // moved along the slope from the head to the aim.
        let both = my_radius + r;
        let apart = pyreal_primitives::position::cylinder_distance(
            my_radius, my_height, from, its_radius, its_height, to,
        );
        let ahead = if apart < ARC_SPELL_CLOSE {
            both
        } else {
            both * 2.0
        };
        let slope = (run * run + (aim - my_height).powi(2)).sqrt().max(0.01);
        let ahead = ahead + (run / slope - 1.0) * both;
        let up = my_height + (aim - my_height) / slope * both;
        // No object goes faster than the server's limit: an arc sent up or down a steep slope is
        // slowed to it, and falls short of where it was aimed.
        let left = (run - ahead).max(0.01);
        let secs = left / shot.speed;
        let climb = (aim - up) / secs + GRAVITY * secs / 2.0;
        let fast = (shot.speed * shot.speed + climb * climb).sqrt();
        let slowed = (pyreal_physics::globals::MAX_VELOCITY / fast).min(1.0);
        let secs = secs / slowed;
        let falls = up + climb * slowed * secs - GRAVITY * secs * secs / 2.0;
        let flight = Flight::Lob {
            speed: shot.speed * slowed,
            room: shot.room,
        };
        let flown = Flown {
            feet,
            head: my_height,
            its: (its_radius, its_height),
            ahead,
            up,
            falls,
            flight,
            radius: r,
        };
        self.lands(&mut world, from, &flown)
    }

    /// Whether a missile shot from `from` at the body of `target`, whose feet are at `to`, lands on
    /// it, by the path the server gives it: from [`MISSILE_FROM`] of the shooter's height, ahead of
    /// both bodies along the way it is aimed, on the low arc to `aim` of the target's height, with
    /// `room` above its middle, till a sphere of `radius` touches the body. `None` where the client
    /// holds no body for either or the sweep cannot be made.
    #[must_use]
    pub fn missile_lands(
        &self,
        from: &Position,
        to: &Position,
        target: ObjectId,
        shot: MissileShot,
    ) -> Option<bool> {
        let mut world = self.world.try_borrow_mut().ok()?;
        let me = world.get(self.mover)?;
        let (my_radius, my_height) = (body_radius(me), me.height());
        let them = world.get(world.by_object_id(target)?)?;
        let its = (body_radius(them), them.height());
        if my_height <= 0.0 || its.1 <= 0.0 {
            return None;
        }
        let feet = pyreal_physics::math::pos_localtoglobal(from, to, Vec3::ZERO);
        let a = from.frame.origin;
        let run = ((feet.x - a.x).powi(2) + (feet.y - a.y).powi(2)).sqrt();
        let (eye, aim) = (
            my_height * MISSILE_FROM,
            feet.z - a.z + its.1 * shot.aim.clamp(0.0, 1.0),
        );
        let flown = |room| Flight::Missile {
            speed: shot.speed,
            room,
        };
        // The way it is aimed, in the steps of 15 degrees the server has a motion for.
        let Some(path) = flown(0.0).path(run.max(0.05), aim - eye) else {
            return Some(false);
        };
        let slope = path.leaves();
        let level = (slope / (1.0 + slope * slope).sqrt() * 6.0).round() * 15.0;
        let (rise, level) = pyreal_primitives::num::math::sin_cosf(level.to_radians());
        let ahead = (my_radius + shot.radius) * 2.0;
        // A short, flat shot needs no room.
        let room = if path.sag() < FLAT { 0.0 } else { shot.room };
        let flown = Flown {
            feet,
            head: my_height,
            its,
            ahead: ahead * level,
            up: eye + ahead * rise,
            falls: aim,
            flight: flown(room),
            radius: shot.radius,
        };
        self.lands(&mut world, from, &flown)
    }

    /// The heights of the mover's body and of object `target`'s, metres; `None` where the client
    /// holds no body with a height for either.
    #[must_use]
    pub fn heights(&self, target: ObjectId) -> Option<(f32, f32)> {
        let world = self.world.try_borrow().ok()?;
        let mine = world.get(self.mover)?.height();
        let its = world.get(world.by_object_id(target)?)?.height();
        (mine > 0.0 && its > 0.0).then_some((mine, its))
    }

    /// Whether `flown`, sent from a body whose feet are at `from`, touches the body it is sent at.
    fn lands(&self, world: &mut PhysicsWorld, from: &Position, flown: &Flown) -> Option<bool> {
        let Flown {
            feet, ahead, up, ..
        } = *flown;
        let (r, (its_radius, its_height)) = (flown.radius, flown.its);
        let a = from.frame.origin;
        let (dx, dy, dz) = (feet.x - a.x, feet.y - a.y, feet.z - a.z);
        let run = (dx * dx + dy * dy).sqrt();
        let (ux, uy) = if run < 0.05 {
            (0.0, 0.0)
        } else {
            (dx / run, dy / run)
        };
        // Its start, looked at from the head, which stands clear of the walls.
        let head = Self::placed(world, &raised(from, flown.head - 2.0 * r));
        let mut spawn = *from;
        spawn.frame.origin = Vec3::new(a.x + ux * ahead, a.y + uy * ahead, a.z + up);
        let mut first = head;
        first.frame.origin = pyreal_physics::math::pos_localtoglobal(&head, &spawn, Vec3::ZERO);
        let swept = self.sweep(world, &head, &first, r)?;
        if pyreal_physics::math::distance(&swept, &first) > REACH {
            return Some(false);
        }
        let left = run - ahead;
        let touch = its_radius + r;
        if left <= touch {
            return Some(true);
        }
        let falls = flown.falls;
        let Some(path) = flown.flight.path(left, falls - up) else {
            return Some(false);
        };
        let share = (left - touch) / left;
        // Between the body's edge and its middle it has to pass the body's height.
        let edge = up + path.height(share);
        if edge.min(falls) > dz + its_height + r || edge.max(falls) < dz - r {
            return Some(false);
        }
        let mut end = *from;
        end.frame.origin = Vec3::new(feet.x, feet.y, a.z + falls);
        let end = pyreal_physics::math::pos_localtoglobal(&swept, &end, Vec3::ZERO);
        self.follow(world, &swept, end, &path, share, r)
    }

    /// Whether a sphere of `radius` flies `path` from `start` toward `end`, in `start`'s space,
    /// as far as `share` of the way over the ground, swept a straight piece at a time.
    fn follow(
        &self,
        world: &mut PhysicsWorld,
        start: &Position,
        end: Vec3,
        path: &Path,
        share: f32,
        radius: f32,
    ) -> Option<bool> {
        let a = start.frame.origin;
        let pieces = path.pieces();
        let mut here = *start;
        for k in 1..=pieces {
            #[allow(clippy::cast_precision_loss)]
            let t = share * k as f32 / pieces as f32;
            // The point in the start's space, then in that of the cell the flight has reached.
            let mut aim = *start;
            aim.frame.origin = Vec3::new(
                a.x + (end.x - a.x) * t,
                a.y + (end.y - a.y) * t,
                a.z + path.height(t),
            );
            let mut next = here;
            next.frame.origin = pyreal_physics::math::pos_localtoglobal(&here, &aim, Vec3::ZERO);
            let swept = self.sweep(world, &here, &next, radius)?;
            if pyreal_physics::math::distance(&swept, &next) > REACH {
                return Some(false);
            }
            here = swept;
        }
        Some(true)
    }

    /// Where a sphere of `radius` sent from `from` to `to`, in one cell's space, comes to rest.
    fn sweep(
        &self,
        world: &mut PhysicsWorld,
        from: &Position,
        to: &Position,
        radius: f32,
    ) -> Option<Position> {
        world
            .sweep_sight(
                self.mover,
                pyreal_physics::globals::VIEWER_OBJECT_INFO_STATE,
                Sphere::new(Vec3::ZERO, radius),
                from.cell,
                from,
                to,
            )
            .map(|t| t.sphere_path.curr_pos)
    }

    /// Whether a body standing at `from` walks straight to `to`, both on the floor: the line is
    /// clear at its knees and its head, and there is floor under it the whole way (see the module
    /// documentation). `None` when it cannot be told (no cell to start from).
    #[must_use]
    pub fn walkable(&self, from: &Position, to: &Position) -> Option<bool> {
        self.straight(from, to).map(|r| r.is_ok())
    }

    /// Whether a body running straight from `from` to `to` goes off a ledge on the way, before
    /// anything else stops it. `None` when it cannot be told, as for [`Self::walkable`].
    #[must_use]
    pub fn ledge(&self, from: &Position, to: &Position) -> Option<bool> {
        let off = |s: &Snag| match s {
            Snag::NoFloor { .. } => true,
            Snag::Step { rise, .. } => *rise < 0.0,
            _ => false,
        };
        match self.straight(from, to)? {
            // A wall further on: the floor as far as that.
            Err(Snag::Body { at: Some(at), .. }) => {
                let way = pyreal_physics::math::pos_localtoglobal(from, to, Vec3::ZERO);
                let a = from.frame.origin;
                let far = pyreal_primitives::num::math::hypotf(way.x - a.x, way.y - a.y);
                if at < BODY_RADIUS || far <= at {
                    return Some(false);
                }
                let k = at / far;
                let mut near = *from;
                near.frame.origin.x += (way.x - a.x) * k;
                near.frame.origin.y += (way.y - a.y) * k;
                near.frame.origin.z += (way.z - a.z) * k;
                Some(self.straight(from, &near)?.is_err_and(|s| off(&s)))
            }
            Err(s) => Some(off(&s)),
            Ok(()) => Some(false),
        }
    }

    /// [`Self::walkable`], with what stops the walk.
    pub fn straight(&self, from: &Position, to: &Position) -> Option<Result<(), Snag>> {
        let mut world = self.world.try_borrow_mut().ok()?;
        let start_cell = world
            .adjust_position(&raised(from, BODY_HEIGHTS[0]), Vec3::ZERO)
            .and_then(|(_, c)| c)?;
        let start = Position::new(start_cell, from.frame);
        let mut end = *to;
        end.frame.origin = pyreal_physics::math::pos_localtoglobal(&start, to, Vec3::ZERO);
        let end = Position::new(start_cell, end.frame);
        let state = pyreal_physics::globals::VIEWER_OBJECT_INFO_STATE;
        for h in BODY_HEIGHTS {
            let (a, b) = (raised(&start, h), raised(&end, h));
            let t = world.sweep_sphere(
                self.mover,
                state,
                Sphere::new(Vec3::ZERO, BODY_RADIUS),
                start_cell,
                &a,
                &b,
            );
            let reached = t.as_ref().is_some_and(|t| {
                pyreal_physics::math::distance(&t.sphere_path.curr_pos, &b) <= REACH
            });
            if !reached {
                let at = t.map(|t| pyreal_physics::math::distance(&t.sphere_path.curr_pos, &a));
                return Some(Err(Snag::Body { height: h, at }));
            }
        }
        let (a, b) = (start.frame.origin, end.frame.origin);
        let length = ((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt();
        let steps = pyreal_primitives::num::floor_to_i32(length / FLOOR_STEP) + 1;
        let (mut floor, mut cell) = (a.z, start_cell);
        for k in 1..=steps {
            #[allow(clippy::cast_precision_loss)]
            let f = k as f32 / steps as f32;
            let at = length * f;
            let mut top = start;
            top.frame.origin = Vec3::new(
                a.x + (b.x - a.x) * f,
                a.y + (b.y - a.y) * f,
                floor + FLOOR_RISE + SIGHT_RADIUS + 0.05,
            );
            top.cell = cell;
            let Some((over, Some(c))) = world.adjust_position(&top, Vec3::ZERO) else {
                return Some(Err(Snag::NoCell { at }));
            };
            if let Some(snag @ Snag::Water { .. }) = land_snag(&world, &over, f32::NAN, at) {
                return Some(Err(snag));
            }
            cell = c;
            let top = Position::new(c, top.frame);
            let mut bottom = top;
            bottom.frame.origin.z = floor - FLOOR_RISE;
            let Some(t) = world.sweep_sphere(
                self.mover,
                state,
                Sphere::new(Vec3::ZERO, SIGHT_RADIUS),
                c,
                &top,
                &bottom,
            ) else {
                return Some(Err(Snag::NoCell { at }));
            };
            let stood = t.sphere_path.curr_pos.frame.origin.z - SIGHT_RADIUS;
            if pyreal_physics::math::distance(&t.sphere_path.curr_pos, &bottom) <= REACH {
                return Some(Err(Snag::NoFloor { at }));
            }
            if (stood - floor).abs() > FLOOR_RISE + 0.05 {
                return Some(Err(Snag::Step {
                    at,
                    rise: stood - floor,
                }));
            }
            if let Some(snag) = land_snag(&world, &t.sphere_path.curr_pos, stood, at) {
                return Some(Err(snag));
            }
            floor = stood;
        }
        if (floor - b.z).abs() > END_RISE {
            return Some(Err(Snag::Level { rise: floor - b.z }));
        }
        Some(Ok(()))
    }

    pub fn look(&self, from: &Position, to: &Position, ask: &SightAsk) -> Option<SightSeen> {
        let mut world = self.world.try_borrow_mut().ok()?;
        if !resident(&world, from) || !resident(&world, to) {
            return None;
        }
        let start_cell = world
            .adjust_position(from, Vec3::ZERO)
            .and_then(|(_, c)| c)
            .unwrap_or(from.cell);
        let start = Position::new(start_cell, from.frame);
        let mut end = *to;
        end.frame.origin = pyreal_physics::math::pos_localtoglobal(&start, to, Vec3::ZERO);
        let end = Position::new(start_cell, end.frame);
        let radius = SIGHT_RADIUS + ask.margin.clamp(0.0, MAX_MARGIN);
        let t = world.sweep_sight(
            self.mover,
            pyreal_physics::globals::VIEWER_OBJECT_INFO_STATE,
            Sphere::new(Vec3::ZERO, radius),
            start_cell,
            &start,
            &end,
        )?;
        // The first thing in the way: how far along the line, where, and which object.
        let mut first: Option<(f32, Position, Option<ObjectId>)> = None;
        if pyreal_physics::math::distance(&t.sphere_path.curr_pos, &end) > REACH {
            let at = t.sphere_path.curr_pos;
            let object = t
                .collision_info
                .last_collided_object
                .and_then(|h| world.get(h))
                .map(|o| o.id);
            first = Some((pyreal_physics::math::distance(&start, &at), at, object));
        }
        if ask.creatures {
            let (a, b) = (start.frame.origin, end.frame.origin);
            for (h, o) in world.objects() {
                let creature = o.weenie.as_ref().is_some_and(|w| w.is_creature);
                if h == self.mover || !creature || o.cell.is_none() || ask.except.contains(&o.id) {
                    continue;
                }
                let feet = pyreal_physics::math::pos_localtoglobal(&start, &o.position, Vec3::ZERO);
                let Some((along, near)) = column_meets(a, b, feet, o.height(), o.radius() + radius)
                else {
                    continue;
                };
                let metres = along * pyreal_physics::math::distance(&start, &end);
                if first.as_ref().is_none_or(|(m, ..)| metres < *m) {
                    let mut at = start;
                    at.frame.origin = near;
                    first = Some((metres, at, Some(o.id)));
                }
            }
        }
        Some(match first {
            None => SightSeen {
                clear: true,
                at: None,
                object: None,
            },
            Some((_, at, object)) => SightSeen {
                clear: false,
                at: Some(at),
                object,
            },
        })
    }
}

impl Sight<'_> {
    /// The cell `p` stands in, and `p` in it: indoors, the interior cell holding the point;
    /// outdoors, its land cell.
    fn placed(world: &mut PhysicsWorld, p: &Position) -> Position {
        let cell = world
            .adjust_position(p, Vec3::ZERO)
            .and_then(|(_, c)| c)
            .unwrap_or(p.cell);
        Position::new(cell, p.frame)
    }

    /// Where a sphere of `radius` swept from `from` to `to` first meets something, and what:
    /// `Some(None)` where it reaches `to`. `None` when the sweep cannot be made, or an end is on a
    /// landblock not loaded.
    #[must_use]
    pub fn ray(&self, from: &Position, to: &Position, radius: f32) -> Option<Option<RayHit>> {
        let mut world = self.world.try_borrow_mut().ok()?;
        if !resident(&world, from) || !resident(&world, to) {
            return None;
        }
        let start = Self::placed(&mut world, from);
        let mut end = *to;
        end.frame.origin = pyreal_physics::math::pos_localtoglobal(&start, to, Vec3::ZERO);
        let end = Position::new(start.cell, end.frame);
        let t = world.sweep_sphere(
            self.mover,
            pyreal_physics::globals::VIEWER_OBJECT_INFO_STATE,
            Sphere::new(Vec3::ZERO, radius.clamp(MIN_RAY_RADIUS, MAX_RAY_RADIUS)),
            start.cell,
            &start,
            &end,
        )?;
        if pyreal_physics::math::distance(&t.sphere_path.curr_pos, &end) <= REACH {
            return Some(None);
        }
        let ci = &t.collision_info;
        let normal = if ci.collision_normal_valid {
            Some(ci.collision_normal)
        } else if ci.contact_plane_valid {
            Some(ci.contact_plane.normal)
        } else {
            None
        };
        // Where the sphere touches: its center less its radius along the surface's normal.
        let mut at = t.sphere_path.curr_pos;
        if let Some(n) = normal {
            let r = radius.clamp(MIN_RAY_RADIUS, MAX_RAY_RADIUS);
            at.frame.origin = Vec3::new(
                at.frame.origin.x - n.x * r,
                at.frame.origin.y - n.y * r,
                at.frame.origin.z - n.z * r,
            );
        }
        let what = match ci.last_collided_object.and_then(|h| world.get(h)) {
            Some(o) => RayWhat::Object(o.id),
            None if terrain_z(&world, &at)
                .is_some_and(|z| (z - at.frame.origin.z).abs() < 0.05) =>
            {
                RayWhat::Ground
            }
            None => RayWhat::Wall,
        };
        Some(Some(RayHit { at, what, normal }))
    }

    /// Whether the body walking straight from `from` to `to` gets there: its own collision walk,
    /// with its step up and step down, and nothing moved. Where it stops short, where and why;
    /// where it gets there across the ground but the ground there lies more than a step below
    /// `to`, a drop. `None` when the walk cannot be made, or either end's landblock or room
    /// has no collision loaded.
    #[must_use]
    pub fn walk(&self, from: &Position, to: &Position) -> Option<WalkSeen> {
        let mut world = self.world.try_borrow_mut().ok()?;
        if !resident(&world, from) || !resident(&world, to) {
            return None;
        }
        let start = Self::placed(&mut world, from);
        let end = Self::placed(&mut world, to);
        // The planner knows the whole dungeon. The body only has the rooms in sight.
        // A missing room would look like a ledge on the way in and clear air on the way out.
        let cells = pyreal_physics::CellResolver::new(world.land());
        for p in [start, end] {
            if p.cell.index() >= 0x100 {
                cells.get_visible(p.cell)?;
            }
        }
        let mut t = world.transition(self.mover, &start, &end, false)?;
        if short_on_landing(&t, &start, &end) {
            t = world.transition(self.mover, &t.sphere_path.curr_pos, &end, false)?;
        }
        let at = t.sphere_path.curr_pos;
        let object = t
            .collision_info
            .last_collided_object
            .and_then(|h| world.get(h))
            .map(|o| o.id);
        // The ground under the way it went, every so often: where it falls away by more than a
        // step, the walk goes off a ledge there.
        let way = pyreal_physics::math::xy_distance(&start, &at);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // LINT-OK: a count
        let samples = (way / WALK_SAMPLE).ceil() as u32;
        let mut last = ground_below(&mut world, self.mover, &start, WALK_STEP);
        for k in 1..=samples {
            #[allow(clippy::cast_precision_loss)] // LINT-OK: a few dozen samples
            let f = (k as f32 / samples as f32).min(1.0);
            let mut p = start;
            p.frame.origin = Vec3::new(
                start.frame.origin.x + (at.frame.origin.x - start.frame.origin.x) * f,
                start.frame.origin.y + (at.frame.origin.y - start.frame.origin.y) * f,
                last.unwrap_or(start.frame.origin.z),
            );
            // The previous sample's height can be below the next room's
            // floor on an uphill ramp. If it is outside all visible rooms,
            // resolve the room at the top of the downward probe instead.
            let mut cell = world.adjust_position(&p, Vec3::ZERO).and_then(|(_, c)| c);
            if cell.is_none() && p.cell.index() >= 0x100 {
                let mut top = p;
                top.frame.origin.z += WALK_STEP + GROUND_RADIUS;
                cell = world.adjust_position(&top, Vec3::ZERO).and_then(|(_, c)| c);
            }
            p.cell = cell.unwrap_or(p.cell);
            let ground = ground_below(&mut world, self.mover, &p, WALK_STEP);
            match (last, ground) {
                (Some(a), Some(b)) if a - b <= WALK_STEP => last = Some(b),
                (Some(_), _) => {
                    // Off the edge: stop at the last place with ground under it.
                    #[allow(clippy::cast_precision_loss)] // LINT-OK: as above
                    let g = ((k - 1) as f32 / samples as f32).min(1.0);
                    let mut stop = start;
                    stop.frame.origin = Vec3::new(
                        start.frame.origin.x + (at.frame.origin.x - start.frame.origin.x) * g,
                        start.frame.origin.y + (at.frame.origin.y - start.frame.origin.y) * g,
                        last.unwrap_or(start.frame.origin.z),
                    );
                    return Some(WalkSeen {
                        clear: false,
                        stop: Some(stop),
                        why: Some(WalkWhy::Drop),
                    });
                }
                (None, g) => last = g,
            }
        }
        if pyreal_physics::math::xy_distance(&at, &end) <= WALK_REACH {
            return Some(WalkSeen {
                clear: true,
                stop: None,
                why: None,
            });
        }
        Some(WalkSeen {
            clear: false,
            stop: Some(at),
            why: Some(object.map_or(WalkWhy::Wall, WalkWhy::Object)),
        })
    }

    /// Where the body is put down to stand at `at`, as the client puts a body down: `Some(None)`
    /// where that is more than `within` metres off. `None` when the placement cannot be made, or
    /// `at` is on a landblock not loaded.
    #[must_use]
    pub fn stand(&self, at: &Position, within: f32) -> Option<Option<Position>> {
        let mut world = self.world.try_borrow_mut().ok()?;
        if !resident(&world, at) {
            return None;
        }
        let asked = Self::placed(&mut world, at);
        let Some(t) = world.placement_transition(self.mover, &asked) else {
            return Some(None);
        };
        let mut p = t.sphere_path.curr_pos;
        // On the ground under where the body is put: nothing within reach under it, no place.
        let Some(ground) = ground_below(&mut world, self.mover, &p, within) else {
            return Some(None);
        };
        p.frame.origin.z = ground;
        Some((pyreal_physics::math::distance(&p, at) <= within).then_some(p))
    }
}

/// What stops a straight walk.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Snag {
    /// Something in the body's way at this height above the feet, met this far along (`None`
    /// where the sweep could not be made).
    Body { height: f32, at: Option<f32> },
    /// No floor under the line this far along: a ledge or a pit.
    NoFloor { at: f32 },
    /// A rise or a fall too high to step this far along.
    Step { at: f32, rise: f32 },
    /// No cell holds the line this far along.
    NoCell { at: f32 },
    /// The floor at the end is on another level from the end.
    Level { rise: f32 },
    /// Land too steep to stand on this far along, as the server judges it.
    Steep { at: f32 },
    /// A landblock of water this far along, which stops a walking body.
    Water { at: f32 },
}

/// How far above the land's triangle a probe's floor may be and still be the land, metres: the
/// probe's sphere rides up to about this much over a steep face.
const ON_LAND: f32 = 0.5;

/// What the original land says of the floor a probe found at height `stood` over `p`, this far
/// `at`: steep where its triangle is too steep and the floor is that triangle, not a bridge
/// over it; water anywhere in a landblock of water. The drawn ground plays no part.
fn land_snag(world: &PhysicsWorld, p: &Position, stood: f32, at: f32) -> Option<Snag> {
    use pyreal_physics::Footing;
    if !p.cell.is_outdoor() {
        return None;
    }
    let land = world.land().landblock(p.cell.landblock())?;
    let (z, footing) = land.ground_at(p.frame.origin)?;
    match footing {
        Footing::Water => Some(Snag::Water { at }),
        Footing::Steep if (stood - z).abs() <= ON_LAND => Some(Snag::Steep { at }),
        _ => None,
    }
}

/// `p` raised `h` metres.
fn raised(p: &Position, h: f32) -> Position {
    let mut q = *p;
    q.frame.origin.z += h;
    q
}

/// A sweep projects its travel onto the slope under the body. Crossing
/// onto a flat landing can use up the sweep a little short of the goal.
/// Try the remaining step on that floor only if nothing blocked the walk.
fn short_on_landing(t: &pyreal_physics::Transition, start: &Position, end: &Position) -> bool {
    let at = &t.sphere_path.curr_pos;
    let hit = &t.collision_info;
    at.cell.index() >= 0x100
        && at.cell == end.cell
        && at.frame.origin.z > start.frame.origin.z + REACH
        && (at.frame.origin.z - end.frame.origin.z).abs() < REACH
        && hit.contact_plane_valid
        && !hit.collided_with_environment
        && !hit.collision_normal_valid
        && !hit.sliding_normal_valid
        && hit.last_collided_object.is_none()
        && (WALK_REACH..=WALK_SAMPLE).contains(&pyreal_physics::math::xy_distance(at, end))
}

/// The height of the ground under `p`: a small sphere swept down from `above` metres over it to
/// as far below it as a building's floors reach; `None` where it meets nothing.
fn ground_below(
    world: &mut PhysicsWorld,
    mover: PhysHandle,
    p: &Position,
    above: f32,
) -> Option<f32> {
    let mut top = *p;
    top.frame.origin.z += above + GROUND_RADIUS;
    let mut bottom = *p;
    bottom.frame.origin.z -= GROUND_DEPTH;
    let t = world.sweep_sphere(
        mover,
        pyreal_physics::globals::VIEWER_OBJECT_INFO_STATE,
        Sphere::new(Vec3::ZERO, GROUND_RADIUS),
        p.cell,
        &top,
        &bottom,
    )?;
    (pyreal_physics::math::distance(&t.sphere_path.curr_pos, &bottom) > REACH)
        .then_some(t.sphere_path.curr_pos.frame.origin.z - GROUND_RADIUS)
}

/// The height of the land's own terrain under `p`, outdoors; `None` indoors, or where the land is
/// not at hand.
fn terrain_z(world: &PhysicsWorld, p: &Position) -> Option<f32> {
    let index = u16::try_from(p.cell.0 & 0xFFFF).ok()?;
    if index >= 0x100 {
        return None;
    }
    #[allow(clippy::cast_possible_truncation)] // LINT-OK: a cell id's top half is its landblock
    let land = world
        .land()
        .landblock(pyreal_primitives::LandblockId((p.cell.0 >> 16) as u16))?;
    let o = p.frame.origin;
    let poly = land.find_terrain_poly(index, o)?;
    let n = poly.plane.normal;
    (n.z.abs() > f32::EPSILON).then(|| -(poly.plane.d + n.x * o.x + n.y * o.y) / n.z)
}

/// Radius of the downward ground probe, metres.
const GROUND_RADIUS: f32 = 0.05;

/// How far under a place a floor is looked for, metres.
const GROUND_DEPTH: f32 = 60.0;

/// How often a straight walk's ground is looked at, metres.
const WALK_SAMPLE: f32 = 1.5;

/// The narrowest and the widest ray, metres.
pub const MIN_RAY_RADIUS: f32 = 0.05;
pub const MAX_RAY_RADIUS: f32 = 0.5;

/// How near its end, across, a straight walk comes to count as getting there, metres.
const WALK_REACH: f32 = 0.3;

/// The most the ground may fall from one look to the next along a straight walk before it is a
/// drop, metres.
const WALK_STEP: f32 = 1.5;

/// Whether the landblock `p` stands in is loaded: a line with an end where none is cannot be told.
fn resident(world: &PhysicsWorld, p: &Position) -> bool {
    #[allow(clippy::cast_possible_truncation)] // LINT-OK: a cell id's top half is its landblock
    let block = pyreal_primitives::LandblockId((p.cell.0 >> 16) as u16);
    world.land().landblock_resident(block)
}

/// The widest margin a line of sight keeps, metres.
pub const MAX_MARGIN: f32 = 0.5;

/// Where the segment `a`–`b` comes within `reach` of a column standing at `feet`, `height` tall:
/// how far along the segment (0 to 1) it comes nearest, and that point; `None` where it never
/// comes that near.
fn column_meets(a: Vec3, b: Vec3, feet: Vec3, height: f32, reach: f32) -> Option<(f32, Vec3)> {
    // The closest points of the segment and the column's axis, by the usual clamped solve.
    let d1 = [b.x - a.x, b.y - a.y, b.z - a.z];
    let d2 = [0.0, 0.0, height.max(0.0)];
    let r = [a.x - feet.x, a.y - feet.y, a.z - feet.z];
    let dot = |u: [f32; 3], v: [f32; 3]| u[0] * v[0] + u[1] * v[1] + u[2] * v[2];
    let (aa, ee, f) = (dot(d1, d1), dot(d2, d2), dot(d2, r));
    let (mut s, mut t);
    if aa <= f32::EPSILON {
        s = 0.0;
        t = if ee <= f32::EPSILON {
            0.0
        } else {
            (f / ee).clamp(0.0, 1.0)
        };
    } else {
        let c = dot(d1, r);
        if ee <= f32::EPSILON {
            t = 0.0;
            s = (-c / aa).clamp(0.0, 1.0);
        } else {
            let bb = dot(d1, d2);
            let denom = aa * ee - bb * bb;
            s = if denom > f32::EPSILON {
                ((bb * f - c * ee) / denom).clamp(0.0, 1.0)
            } else {
                0.0
            };
            t = (bb * s + f) / ee;
            if t < 0.0 {
                t = 0.0;
                s = (-c / aa).clamp(0.0, 1.0);
            } else if t > 1.0 {
                t = 1.0;
                s = ((bb - c) / aa).clamp(0.0, 1.0);
            }
        }
    }
    let p = Vec3::new(a.x + d1[0] * s, a.y + d1[1] * s, a.z + d1[2] * s);
    let q = Vec3::new(feet.x, feet.y, feet.z + d2[2] * t);
    let gap = Vec3::new(p.x - q.x, p.y - q.y, p.z - q.z).magnitude();
    (gap < reach).then_some((s, p))
}

#[cfg(test)]
mod tests {
    use super::column_meets;
    use pyreal_primitives::Vec3;

    /// A line passing a column within its reach meets it at the nearest point; one passing above
    /// its top, or wide of it, does not.
    #[test]
    fn a_line_meets_a_column_only_within_its_reach_and_height() {
        let (a, b) = (Vec3::new(0.0, 0.0, 1.0), Vec3::new(10.0, 0.0, 1.0));
        let (along, at) = column_meets(a, b, Vec3::new(4.0, 0.3, 0.0), 2.0, 0.5).expect("it meets");
        assert!((along - 0.4).abs() < 1e-5 && (at.x - 4.0).abs() < 1e-5);
        assert!(
            column_meets(a, b, Vec3::new(4.0, 0.6, 0.0), 2.0, 0.5).is_none(),
            "wide of it"
        );
        assert!(
            column_meets(a, b, Vec3::new(4.0, 0.0, -2.0), 0.5, 0.5).is_none(),
            "under it"
        );
    }
}
