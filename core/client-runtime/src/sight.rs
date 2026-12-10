//! Lines of sight: whether a straight line between two places is clear, as a bolt or an arrow
//! flies it; and whether a body walks it.
//!
//! A small sphere is swept from one end toward the other through the collision the body walks in,
//! the camera's own sweep: the cells' walls and floors, the ground, buildings, and the objects that
//! stop a body (a closed door, a tree, a rock), creatures aside. The line is clear when the sphere
//! reaches the far end.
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
use pyreal_primitives::{Position, Vec3};

use crate::flight::{Flight, FLAT};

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

/// The world a line of sight is swept through, for one frame.
pub struct Sight<'w> {
    world: RefCell<&'w mut PhysicsWorld>,
    mover: PhysHandle,
}

impl std::fmt::Debug for Sight<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sight").finish_non_exhaustive()
    }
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
        let t = world.sweep_sphere(
            self.mover,
            pyreal_physics::globals::VIEWER_OBJECT_INFO_STATE,
            Sphere::new(Vec3::ZERO, SIGHT_RADIUS),
            start_cell,
            &start,
            &end,
        )?;
        Some(pyreal_physics::math::distance(&t.sphere_path.curr_pos, &end) <= REACH)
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
        let pieces = path.pieces();
        let mut here = start;
        for k in 1..=pieces {
            #[allow(clippy::cast_precision_loss)]
            let t = k as f32 / pieces as f32;
            // The point in the start's space, then in that of the cell the flight has reached.
            let mut aim = start;
            aim.frame.origin = Vec3::new(
                a.x + (end.x - a.x) * t,
                a.y + (end.y - a.y) * t,
                a.z + path.height(t),
            );
            let mut next = here;
            next.frame.origin = pyreal_physics::math::pos_localtoglobal(&here, &aim, Vec3::ZERO);
            let swept = world.sweep_sphere(
                self.mover,
                pyreal_physics::globals::VIEWER_OBJECT_INFO_STATE,
                Sphere::new(Vec3::ZERO, SIGHT_RADIUS),
                here.cell,
                &here,
                &next,
            )?;
            if pyreal_physics::math::distance(&swept.sphere_path.curr_pos, &next) > REACH {
                return Some(false);
            }
            here = swept.sphere_path.curr_pos;
        }
        Some(true)
    }

    /// Whether a body standing at `from` walks straight to `to`, both on the floor: the line is
    /// clear at its knees and its head, and there is floor under it the whole way (see the module
    /// documentation). `None` when it cannot be told (no cell to start from).
    #[must_use]
    pub fn walkable(&self, from: &Position, to: &Position) -> Option<bool> {
        self.straight(from, to).map(|r| r.is_ok())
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
