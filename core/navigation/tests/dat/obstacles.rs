//!
//! The static objects baked into a dungeon's cells are what a route goes around: a planner told
//! to ignore them routes straight through pillars and furniture, and the body walking that route
//! is stopped by them. Doors and other placed objects gate the places they stand on: a closed door
//! is passed with an instruction to open it, a locked one and a solid object are not passed. A low
//! object is stepped over where that is shortest, and a creature standing in the way is walked
//! round once the route knows of it. A closed house's barrier is kept clear of. Fixtures: the
//! rooms of pillars and furniture of block `0x0106` and other dungeons, Holtburg's streets
//! (`0xA9B4`) and the land the Unified Heart Villas portal sets a body down on (`0x9390`), from
//! the retail dats.

use std::sync::Arc;

use pyreal_navigation::dungeon::known_hazards;
use pyreal_navigation::{
    DoorState, NavConfig, NoPath, Obstacle, ObstacleKind, SegmentCheck, WaypointAction,
};
use pyreal_physics::{CylSphere, PhysicsNotice, SetupGeometry};
use pyreal_primitives::{Frame, ObjectId, Position, Quat, Vec3};

use crate::common::*;

/// Which objects a crossing is over.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Over {
    /// Too tall to step onto: blocked whatever the step allowance.
    Tall,
    /// Low enough to step over or onto: blocked when the body may only step 0.3 m, and walkable
    /// with its whole step height.
    Low,
}

/// The configuration that only steps 0.3 m and climbs 0.45 m between places.
fn short_steps() -> NavConfig {
    NavConfig {
        step_allowance: 0.3,
        max_rise: 0.45,
        max_drop: 0.45,
        ..NavConfig::default()
    }
}

/// Places of the region blocked by a static object (as `over` says), on one grid row, with clear
/// floor of the largest walkable set either side: the object stands across the straight line
/// between the two ends.
fn crossings(block: u16, want: usize, over: Over) -> Vec<(Position, Position)> {
    let mut d = dungeon(block);
    let mut short = dungeon_with(block, short_steps());
    let first = d.first_cell();
    let region = d.nav.region(first).expect("loaded");
    let (label, biggest) = largest_component(region);
    // The same floors sampled the same way: the two regions' places correspond one to one.
    let low = short.nav.region(first).expect("loaded");
    assert_eq!(low.place_count(), region.place_count());
    let solid = |j: u32| match over {
        Over::Tall => region.place(j).blocked_by_static,
        Over::Low => low.place(j).blocked_by_static,
    };
    let end = |j: u32| {
        region.place(j).clear
            && label.get(&j) == Some(&biggest)
            && (over == Over::Tall || low.place(j).clear)
    };
    let near = |ix: i32, iy: i32, z: f32| -> Option<u32> {
        region
            .column(ix, iy)
            .find(|j| (region.place(*j).z - z).abs() < 0.3)
    };
    let mut out = Vec::new();
    let mut used = std::collections::HashSet::new();
    for i in region.places() {
        let n = region.place(i);
        if out.len() >= want || !solid(i) || used.contains(&(n.ix / 24, n.iy / 24)) {
            continue;
        }
        // Along each grid axis: the line runs through the object's middle, not past a corner
        // (half a metre either side of it is object too: a sphere passing a corner by less than
        // its radius slides by), and walking either way off the object reaches the ends' floor.
        for (ax, ay) in [(1, 0), (0, 1)] {
            let deep = [-2, 2]
                .iter()
                .all(|k| near(n.ix + ay * k, n.iy + ax * k, n.z).is_some_and(solid));
            if !deep {
                continue;
            }
            let run = |dir: i32| -> Option<(u32, i32)> {
                let mut k = 1;
                loop {
                    let j = near(n.ix + dir * k * ax, n.iy + dir * k * ay, n.z)?;
                    if end(j) {
                        return Some((j, k));
                    }
                    if !solid(j) || k > 24 {
                        return None;
                    }
                    k += 1;
                }
            };
            let (Some((a, kw)), Some((b, ke))) = (run(-1), run(1)) else {
                continue;
            };
            // At least a metre of object on the line.
            if kw + ke < 5 {
                continue;
            }
            used.insert((n.ix / 24, n.iy / 24));
            out.push((at(region, a), at(region, b)));
            break;
        }
    }
    out
}

#[test]
fn a_low_object_across_the_way_is_stepped_over_when_that_is_shortest_and_the_body_walks_it() {
    let mut stepped = 0;
    for block in [0x0106, 0x8602, 0x00D1, 0x01EE, 0x7E03, 0x8704] {
        let pairs = crossings(block, 8, Over::Low);
        let mut d = dungeon(block);
        let mut short = dungeon_with(block, short_steps());
        for (from, to) in &pairs {
            // With its whole step height: straight over the object, and the body takes it.
            let mut w = pyreal_navigation::PhysicsWalker::new(
                &mut d.world,
                Arc::clone(&d.player),
                pyreal_navigation::WalkerConfig::default(),
            );
            w.keep_trail = true;
            let (route, report) = d.nav.plan_checked(from, to, &mut w, 4);
            let trail = std::mem::take(&mut w.trail);
            drop(w);
            let route = route.expect("a route over the object");
            assert!(report.walked, "{report:?}");
            // Stepping 0.3 m at most: the long way round, or none.
            let round = short.nav.plan(from, to).map(|p| p.length());
            println!(
                "{block:04X}: over {:.1} m in {} legs ({report:?}); round {round:?}",
                route.length(),
                route.waypoints.len() - 1
            );
            // Up onto the object: the body stood higher than the floor at both ends.
            let floor = from.frame.origin.z.max(to.frame.origin.z);
            let top = trail
                .iter()
                .map(|p| p.frame.origin.z)
                .fold(f32::MIN, f32::max);
            println!("  climbs {:.2} m", top - floor);
            if report.failed_legs == 0
                && top - floor > 0.2
                && round
                    .as_ref()
                    .ok()
                    .is_none_or(|r| *r > route.length() + 0.1)
            {
                stepped += 1;
            }
        }
    }
    assert!(stepped >= 3, "only {stepped} low objects were stepped over");
}

#[test]
fn without_the_static_objects_a_route_runs_through_them_and_the_body_collides() {
    let mut crossed = 0;
    let mut collided = 0;
    for block in [0x0106, 0x8602, 0x00D1] {
        let pairs = crossings(block, 3, Over::Tall);
        let mut blind = dungeon_with(
            block,
            NavConfig {
                statics: false,
                ..NavConfig::default()
            },
        );
        let mut seeing = dungeon(block);
        for (from, to) in &pairs {
            crossed += 1;
            // Blind to the objects: one straight leg through the object, which the body walking
            // it collides with: stopped, or pushed off the line.
            let path = blind
                .nav
                .plan(from, to)
                .expect("the floor is open without the objects");
            assert_eq!(path.waypoints.len(), 2, "a straight line across open floor");
            let mut w = blind.walker();
            w.keep_trail = true;
            assert!(w.place(from));
            w.trail.clear();
            let reached = w.walk(to).reached;
            let off = deviation(&w.trail, from.frame.origin, to.frame.origin);
            println!("{block:04X}: blind walk reached {reached}, pushed {off:.2} m off the line");
            if !reached || off > 0.25 {
                collided += 1;
            }
            drop(w);
            // Seeing them: a route around, walked end to end.
            let mut w = pyreal_navigation::PhysicsWalker::new(
                &mut seeing.world,
                Arc::clone(&seeing.player),
                pyreal_navigation::WalkerConfig::default(),
            );
            let (route, report) = seeing.nav.plan_checked(from, to, &mut w, 4);
            let route = route.expect("a way around");
            assert!(report.walked, "{report:?}");
            assert!(
                route.waypoints.len() > 2,
                "the route bends around the object"
            );
        }
    }
    assert!(
        crossed >= 5,
        "only {crossed} tall objects stand free across a line"
    );
    assert_eq!(
        collided, crossed,
        "every object stops the body or pushes it aside"
    );
}

/// How far across, at most, the body strayed from the straight line `a`..`b`.
fn deviation(trail: &[Position], a: Vec3, b: Vec3) -> f32 {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let l = pyreal_primitives::num::math::hypotf(dx, dy).max(1e-6);
    trail
        .iter()
        .map(|p| ((p.frame.origin.x - a.x) * dy - (p.frame.origin.y - a.y) * dx).abs() / l)
        .fold(0.0, f32::max)
}

/// A closed, locked, open or solid object standing across the middle of a long route.
fn gate(kind: ObstacleKind) -> (Result<pyreal_navigation::NavPath, NoPath>, Vec3) {
    let mut d = dungeon(0x0106);
    let first = d.first_cell();
    let (from, to) = {
        let region = d.nav.region(first).expect("loaded");
        let (a, b) = far_pair(region);
        (at(region, a), at(region, b))
    };
    let open = d
        .nav
        .plan(&from, &to)
        .expect("a route with nothing in the way");
    let places: Vec<Position> = open.legs.iter().flatten().copied().collect();
    let middle = places[places.len() / 2];
    // A post as wide as any corridor here, standing on the route's halfway place.
    let setup = Arc::new(SetupGeometry {
        cyl_spheres: vec![CylSphere {
            low_pt: Vec3::new(0.0, 0.0, 0.0),
            radius: 3.0,
            height: 3.0,
        }],
        ..SetupGeometry::default()
    });
    d.nav.set_obstacle(Obstacle {
        id: ObjectId(0x7A00_0001),
        position: Position::new(middle.cell, Frame::new(middle.frame.origin, Quat::IDENTITY)),
        setup,
        scale: 1.0,
        kind,
    });
    (d.nav.plan(&from, &to), middle.frame.origin)
}

fn passes(path: &pyreal_navigation::NavPath, p: Vec3, within: f32) -> bool {
    path.legs.iter().flatten().any(|q| {
        pyreal_primitives::num::math::hypotf(q.frame.origin.x - p.x, q.frame.origin.y - p.y)
            < within
    })
}

#[test]
fn a_closed_door_is_passed_with_an_instruction_to_open_it() {
    let (path, door) = gate(ObstacleKind::Door(DoorState::Closed));
    let path = path.expect("a route through the door");
    let opens: Vec<_> = path.waypoints.iter().filter_map(|w| w.action).collect();
    assert_eq!(opens, vec![WaypointAction::OpenDoor(ObjectId(0x7A00_0001))]);
    assert!(passes(&path, door, 1.0));
}

#[test]
fn an_open_door_is_walked_through_with_nothing_to_do() {
    let (path, door) = gate(ObstacleKind::Door(DoorState::Open));
    let path = path.expect("a route through the door");
    assert!(path.waypoints.iter().all(|w| w.action.is_none()));
    assert!(passes(&path, door, 1.0));
}

#[test]
fn a_locked_door_and_a_solid_object_are_never_passed() {
    for kind in [ObstacleKind::Door(DoorState::Locked), ObstacleKind::Solid] {
        let (path, door) = gate(kind);
        match path {
            // No walk past it; a drop elsewhere is no route either.
            Err(NoPath::Unreachable | NoPath::OnlyByDrop { .. }) => {}
            Ok(p) => assert!(!passes(&p, door, 3.0), "{kind:?}: the route goes through"),
            Err(e) => panic!("{kind:?}: {e}"),
        }
    }
}

/// Creatures standing on the straight line between two places: a planner that does not know
/// them sends the body into them; told of them, it goes round, and the body walks it.
#[test]
fn a_creature_standing_in_the_way_is_walked_round_when_the_route_knows_it() {
    // Holtburg's open streets: long straight legs.
    let mut d = outdoors(0xA9B4, 1);
    let ground = |d: &Dungeon, x: f32, y: f32| {
        let z = d
            .nav
            .source()
            .land
            .ground_height(pyreal_primitives::LandblockId(0xA9B4), x, y)
            .expect("terrain");
        let mut c = pyreal_primitives::CellId(0xA9B4_0001);
        let mut o = Vec3::new(x, y, z);
        assert!(pyreal_physics::landdefs::adjust_to_outside(&mut c, &mut o));
        Position::new(c, Frame::new(o, Quat::IDENTITY))
    };
    let (from, to) = (ground(&d, 20.0, 20.0), ground(&d, 170.0, 170.0));
    // The long straight legs of the route, each with a creature standing at its middle.
    let route = d.nav.plan(&from, &to).expect("a route");
    let legs: Vec<(Position, Position)> = route
        .waypoints
        .windows(2)
        .map(|w| (w[0].position, w[1].position))
        .filter(|(a, b)| pyreal_navigation::global_distance(a, b) > 8.0)
        .take(4)
        .collect();
    assert!(legs.len() >= 3, "the route has long straight legs");
    let mut bumped = 0;
    for (k, (a, b)) in legs.iter().enumerate() {
        let id = ObjectId(0x8000_1000 + u32::try_from(k).expect("small"));
        // Halfway along the leg, on the ground.
        let (ga, gb) = (pyreal_navigation::global(a), pyreal_navigation::global(b));
        let standing = ground(
            &d,
            (ga.x + gb.x) * 0.5 - f32::from(0xA9_u8) * 192.0,
            (ga.y + gb.y) * 0.5 - f32::from(0xB4_u8) * 192.0,
        );
        // The creature's body in the world: a human, standing still.
        let creature = d.world.create(id, Arc::clone(&d.player), true);
        assert!(
            d.world.set_position(creature, &standing),
            "the creature stands there"
        );
        // Not told: straight at it.
        let mut w = d.walker();
        assert!(w.place(a));
        let straight = w.walk(b);
        drop(w);
        let blocked =
            !straight.reached || straight.distance > pyreal_navigation::global_distance(a, b) + 0.5;
        // Told: round it.
        d.nav.set_obstacle(Obstacle {
            id,
            position: standing,
            setup: Arc::clone(&d.player),
            scale: 1.0,
            kind: ObstacleKind::Creature,
        });
        let mut w = pyreal_navigation::PhysicsWalker::new(
            &mut d.world,
            Arc::clone(&d.player),
            pyreal_navigation::WalkerConfig::default(),
        );
        let (round, report) = d.nav.plan_checked(a, b, &mut w, 4);
        drop(w);
        let round = round.expect("a way round the creature");
        println!(
            "leg {k}: straight reached {} in {:.1} m; round {:.1} m in {} legs, {report:?}",
            straight.reached,
            straight.distance,
            round.length(),
            round.waypoints.len() - 1
        );
        assert!(report.walked && report.failed_legs == 0, "{report:?}");
        let clear_of = round.legs.iter().flatten().all(|q| {
            let (g, m) = (
                pyreal_navigation::global(q),
                pyreal_navigation::global(&standing),
            );
            pyreal_primitives::num::math::hypotf(g.x - m.x, g.y - m.y) > 0.9
        });
        assert!(clear_of, "the route keeps clear of the creature");
        if blocked {
            bumped += 1;
        }
        d.nav.remove_obstacle(id);
        d.world.destroy(creature);
    }
    assert_eq!(
        bumped,
        legs.len(),
        "every creature is in the way of a body walking straight"
    );
}

/// A portal standing in the middle of a long straight leg on Holtburg's streets, which the walk is
/// not taking, is walked round with a metre more to spare than a solid post of the same size:
/// touching it would take the body away.
#[test]
fn a_portal_the_walk_is_not_taking_is_walked_round_further_off_than_a_solid() {
    let mut d = outdoors(0xA9B4, 1);
    let ground = |d: &Dungeon, x: f32, y: f32| {
        let z = d
            .nav
            .source()
            .land
            .ground_height(pyreal_primitives::LandblockId(0xA9B4), x, y)
            .expect("terrain");
        let mut c = pyreal_primitives::CellId(0xA9B4_0001);
        let mut o = Vec3::new(x, y, z);
        assert!(pyreal_physics::landdefs::adjust_to_outside(&mut c, &mut o));
        Position::new(c, Frame::new(o, Quat::IDENTITY))
    };
    let (from, to) = (ground(&d, 20.0, 20.0), ground(&d, 170.0, 170.0));
    let route = d.nav.plan(&from, &to).expect("a route");
    let (a, b) = route
        .waypoints
        .windows(2)
        .map(|w| (w[0].position, w[1].position))
        .find(|(a, b)| pyreal_navigation::global_distance(a, b) > 12.0)
        .expect("a long straight leg");
    let (ga, gb) = (pyreal_navigation::global(&a), pyreal_navigation::global(&b));
    let middle = ground(
        &d,
        (ga.x + gb.x) * 0.5 - f32::from(0xA9_u8) * 192.0,
        (ga.y + gb.y) * 0.5 - f32::from(0xB4_u8) * 192.0,
    );
    // A body a metre round, as a portal's touch reaches.
    let setup = Arc::new(SetupGeometry {
        cyl_spheres: vec![CylSphere {
            low_pt: Vec3::new(0.0, 0.0, 0.0),
            radius: 1.0,
            height: 2.0,
        }],
        ..SetupGeometry::default()
    });
    let nearest = |d: &mut Dungeon, kind: ObstacleKind| {
        let id = ObjectId(0x7A00_0042);
        d.nav.set_obstacle(Obstacle {
            id,
            position: middle,
            setup: Arc::clone(&setup),
            scale: 1.0,
            kind,
        });
        let round = d.nav.plan(&a, &b).expect("a way round");
        d.nav.remove_obstacle(id);
        let m = pyreal_navigation::global(&middle);
        round
            .legs
            .iter()
            .flatten()
            .map(|q| {
                let g = pyreal_navigation::global(q);
                pyreal_primitives::num::math::hypotf(g.x - m.x, g.y - m.y)
            })
            .fold(f32::MAX, f32::min)
    };
    let solid = nearest(&mut d, ObstacleKind::Solid);
    let portal = nearest(&mut d, ObstacleKind::Portal);
    assert!(solid > 1.0, "the solid post is walked round: {solid:.2} m");
    assert!(
        portal >= solid + 0.75,
        "the portal is kept a metre further off: {portal:.2} m against {solid:.2} m"
    );
}

/// A body standing in the ring a portal it is not taking keeps a walk out of (just over half a
/// metre off it, in Holtburg's fields, farther in than the nearest place to stand is looked for)
/// walks out of it first and keeps off it after; and a walk whose
/// end lies in such a ring ends outside it, the nearest way along the ground.
#[test]
fn a_walk_starting_or_ending_in_a_portals_ring_walks_out_of_it_and_keeps_off_it() {
    let mut d = outdoors(0xA9B4, 1);
    let ground = |d: &Dungeon, x: f32, y: f32| {
        let z = d
            .nav
            .source()
            .land
            .ground_height(pyreal_primitives::LandblockId(0xA9B4), x, y)
            .expect("terrain");
        let mut c = pyreal_primitives::CellId(0xA9B4_0001);
        let mut o = Vec3::new(x, y, z);
        assert!(pyreal_physics::landdefs::adjust_to_outside(&mut c, &mut o));
        Position::new(c, Frame::new(o, Quat::IDENTITY))
    };
    let setup = Arc::new(SetupGeometry {
        cyl_spheres: vec![CylSphere {
            low_pt: Vec3::new(0.0, 0.0, 0.0),
            radius: 1.0,
            height: 2.0,
        }],
        ..SetupGeometry::default()
    });
    let (from, to) = (ground(&d, 60.0, 60.0), ground(&d, 90.0, 90.0));
    for (portal, end) in [
        (ground(&d, 60.5, 59.7), "start"),
        (ground(&d, 89.5, 90.3), "end"),
    ] {
        let id = ObjectId(0x7A00_0043);
        d.nav.set_obstacle(Obstacle {
            id,
            position: portal,
            setup: Arc::clone(&setup),
            scale: 1.0,
            kind: ObstacleKind::Portal,
        });
        let route = d.nav.plan(&from, &to);
        d.nav.remove_obstacle(id);
        let route = route.unwrap_or_else(|e| panic!("a route with the portal at the {end}: {e:?}"));
        let m = pyreal_navigation::global(&portal);
        let off = |q: &Position| {
            let g = pyreal_navigation::global(q);
            pyreal_primitives::num::math::hypotf(g.x - m.x, g.y - m.y)
        };
        // Past where the body stands, its first waypoint.
        let nearest = route
            .waypoints
            .iter()
            .skip(1)
            .map(|w| &w.position)
            .chain(route.legs.iter().flatten())
            .map(off)
            .fold(f32::MAX, f32::min);
        assert!(
            nearest >= 2.4,
            "with the portal at the {end}, the route keeps off it: {nearest:.2} m"
        );
        let last = route.waypoints.last().expect("an end").position;
        assert!(
            pyreal_navigation::global_distance(&last, &to) < 4.0,
            "with the portal at the {end}, the route ends by the goal"
        );
    }
}

/// Where the Unified Heart Villas portal sets a body down (`0x9390`), on the walk south-west
/// toward Sylsfear Dungeon: a fence of posts 8 m long that comes in sight across the planned way,
/// its middle 3.5 m off it (where it stands is more than 3 m from every place the way passes
/// through), is found in the way by its posts, and the walk planned again round it keeps a
/// body's width clear of every post.
#[test]
fn a_fence_across_the_walk_from_the_villas_portal_is_found_in_the_way_and_walked_round() {
    const BLOCK: u16 = 0x9390;
    let mut d = outdoors(BLOCK, 1);
    let ground = |d: &Dungeon, block: u16, x: f32, y: f32| {
        let z = d
            .nav
            .source()
            .land
            .ground_height(pyreal_primitives::LandblockId(block), x, y)
            .expect("terrain");
        let mut c = pyreal_primitives::CellId((u32::from(block) << 16) | 1);
        let mut o = Vec3::new(x, y, z);
        assert!(pyreal_physics::landdefs::adjust_to_outside(&mut c, &mut o));
        Position::new(c, Frame::new(o, Quat::IDENTITY))
    };
    // The portal's landing, and a place a landblock south-west, toward the dungeon.
    let (from, to) = (
        ground(&d, BLOCK, 123.574, 79.763),
        ground(&d, 0x928F, 120.0, 100.0),
    );
    let route = d.nav.plan(&from, &to).expect("a route");
    let (a, b) = route
        .waypoints
        .windows(2)
        .map(|w| (w[0].position, w[1].position))
        .find(|(a, b)| pyreal_navigation::global_distance(a, b) > 12.0)
        .expect("a long straight leg");
    let (ga, gb) = (pyreal_navigation::global(&a), pyreal_navigation::global(&b));
    // Across the leg's middle, posts a metre apart along the line square to it.
    let (dx, dy) = (gb.x - ga.x, gb.y - ga.y);
    let len = pyreal_primitives::num::math::hypotf(dx, dy);
    let (ax, ay) = (-dy / len, dx / len);
    let (mx, my) = ((ga.x + gb.x) * 0.5, (ga.y + gb.y) * 0.5);
    let (bx, by) = (
        f32::from(BLOCK >> 8) * 192.0,
        f32::from(BLOCK & 0xFF) * 192.0,
    );
    let middle = ground(&d, BLOCK, mx + ax * 3.5 - bx, my + ay * 3.5 - by);
    let setup = Arc::new(SetupGeometry {
        cyl_spheres: (0..9)
            .map(|i| CylSphere {
                low_pt: Vec3::new(ax * (i as f32 - 4.0), ay * (i as f32 - 4.0), -1.0),
                radius: 0.3,
                height: 3.0,
            })
            .collect(),
        ..SetupGeometry::default()
    });
    let fence = Obstacle {
        id: ObjectId(0x7A00_1235),
        position: middle,
        setup,
        scale: 1.0,
        kind: ObstacleKind::Solid,
    };
    let way: Vec<Position> = route.waypoints.iter().map(|w| w.position).collect();
    let m = pyreal_navigation::global(&middle);
    let nearest_to_middle = route
        .legs
        .iter()
        .flatten()
        .chain(&way)
        .map(|q| {
            let g = pyreal_navigation::global(q);
            pyreal_primitives::num::math::hypotf(g.x - m.x, g.y - m.y)
        })
        .fold(f32::MAX, f32::min);
    assert!(
        nearest_to_middle > 3.0,
        "where it stands is off the way: {nearest_to_middle:.2} m"
    );
    assert!(fence.near_way(&way, 1.0), "its posts are in the way");
    d.nav.set_obstacle(fence.clone());
    let round = d.nav.plan(&from, &to).expect("a way round");
    let round_way: Vec<Position> = round.waypoints.iter().map(|w| w.position).collect();
    assert!(
        !fence.near_way(&round_way, 0.48),
        "the way round keeps a body's width off every post: {:?}",
        round_way
            .iter()
            .map(pyreal_navigation::global)
            .collect::<Vec<_>>()
    );
}

/// The landblocks round the Unified Heart Villas portal's landing (`0x9390`), the landing first,
/// every villa there someone else's and shut.
fn the_shut_villas() -> (Dungeon, Vec<pyreal_primitives::CellId>) {
    let mut blocks = Vec::new();
    for x in 0x90_u16..=0x94 {
        for y in 0x8C_u16..=0x91 {
            blocks.push((x << 8) | y);
        }
    }
    blocks.sort_by_key(|b| u16::from(*b != 0x9390));
    let mut d = load(&blocks, true, NavConfig::default());
    let (houses, fenced) = shut_houses(&mut d, &blocks);
    assert_eq!(houses, 6, "the six villas");
    assert_eq!(fenced.len(), 6, "each villa's cell: {fenced:?}");
    (d, fenced)
}

/// The walk from the villas portal's landing to the land south of the villa beside it.
fn past_the_villa(d: &Dungeon) -> (Position, Position) {
    (
        ground(d, 0x9390, 123.574, 79.763),
        ground(d, 0x9390, 100.0, 10.0),
    )
}

/// From where the Unified Heart Villas portal sets a body down (`0x9390`) to the land south of
/// the villa beside it, with each villa there someone else's and shut: its barrier stands at the
/// edges of its land cell. A planner not told of the barriers cuts across the villa's cell
/// (`0x93900022`); told of them, the route keeps a body's width clear of every barrier, and the
/// body walks it at 60 and 20 frames a second without once being stopped by one.
#[test]
fn the_walk_past_the_villas_keeps_clear_of_the_shut_villas_barriers() {
    let (mut d, fenced) = the_shut_villas();
    let (from, to) = past_the_villa(&d);
    let radius = NavConfig::default().agent.radius;
    let villa = pyreal_primitives::CellId(0x9390_0022);
    let open = d.nav.plan(&from, &to).expect("a route, no barriers known");
    let open_way: Vec<Position> = open.waypoints.iter().map(|w| w.position).collect();
    assert!(
        pyreal_navigation::fence_near_way(villa, &open_way, radius),
        "without the barriers the way crosses the villa's cell"
    );
    d.nav.set_fenced_cells(fenced.iter().copied());

    let path = d.nav.plan(&from, &to).expect("a route");
    let way: Vec<Position> = path.waypoints.iter().map(|w| w.position).collect();
    for &cell in &fenced {
        assert!(
            !pyreal_navigation::fence_near_way(cell, &way, radius),
            "the way comes within a body's width of the barrier round {:08X}: {:?}",
            cell.0,
            way.iter()
                .map(pyreal_navigation::global)
                .collect::<Vec<_>>()
        );
    }
    for fps in [60.0, 20.0] {
        let _ = d.world.drain_notices().count();
        let player = Arc::clone(&d.player);
        let Dungeon { world, nav, .. } = &mut d;
        let mut replan = |p: &Position, _: &Position| nav.plan(p, &to).ok();
        let r = crate::drive::drive(world, &player, path.clone(), fps, &mut replan);
        let stopped = world
            .drain_notices()
            .filter(|n| matches!(n, PhysicsNotice::MoveRestricted { .. }))
            .count();
        assert!(r.arrived, "at {fps} frames a second: {r:?}");
        assert_eq!(
            stopped, 0,
            "at {fps} frames a second, stopped by a barrier: {r:?}"
        );
    }
}

/// The barriers a planner is told of are built into the outdoor window they reach: the same
/// barriers told again build nothing, a barrier that comes or goes within the window or across
/// its edge builds it again, and one whose cell's edges reach none of its landblocks does not.
#[test]
fn a_barrier_that_comes_or_goes_builds_again_only_the_windows_it_reaches() {
    let (mut d, fenced) = the_shut_villas();
    let (from, to) = past_the_villa(&d);
    let serial = |d: &mut Dungeon| {
        d.nav.plan(&from, &to).expect("a route");
        d.nav
            .region_between(&from, &to)
            .expect("the window")
            .serial()
    };
    d.nav.set_fenced_cells(fenced.iter().copied());
    let first = serial(&mut d);
    let window = d
        .nav
        .region_between(&from, &to)
        .expect("the window")
        .window();
    assert_eq!(
        window,
        Some((0x92, 0x8F, 0x94, 0x91)),
        "the window round the villas"
    );

    d.nav.set_fenced_cells(fenced.iter().copied());
    assert_eq!(serial(&mut d), first, "the same barriers build nothing");

    let villa = pyreal_primitives::CellId(0x9390_0022);
    let without: Vec<_> = fenced.iter().copied().filter(|&c| c != villa).collect();
    d.nav.set_fenced_cells(without.iter().copied());
    let opened = serial(&mut d);
    assert_ne!(opened, first, "the villa opened builds the window again");

    // A land cell on the west edge of the landblock east of the window reaches into it; one in
    // the middle of that landblock, and one on its east edge, do not.
    let beside = |index: u32| pyreal_primitives::CellId(0x9590_0000 | index);
    let far = [beside(0x1C), beside(0x3C)];
    d.nav.set_fenced_cells(without.iter().copied().chain(far));
    assert_eq!(
        serial(&mut d),
        opened,
        "barriers out of reach build nothing"
    );
    d.nav
        .set_fenced_cells(without.iter().copied().chain(far).chain([beside(0x04)]));
    assert_ne!(
        serial(&mut d),
        opened,
        "a barrier across the window's edge builds it again"
    );
}

/// The planar distance from `p` to the plate at `plate`, metres.
fn off_plate(p: &Position, plate: &Position) -> f32 {
    let (g, m) = (
        pyreal_navigation::global(p),
        pyreal_navigation::global(plate),
    );
    pyreal_primitives::num::math::hypotf(g.x - m.x, g.y - m.y)
}

/// How close the route's legs pass `plate`, metres level.
fn nearest_pass(route: &[Position], plate: &Position) -> f32 {
    let m = pyreal_navigation::global(plate);
    let flat = |q: &Position| {
        let g = pyreal_navigation::global(q);
        (g.x - m.x, g.y - m.y)
    };
    let mut best = route.first().map_or(f32::MAX, |q| off_plate(q, plate));
    for w in route.windows(2) {
        let ((ax, ay), (bx, by)) = (flat(&w[0]), flat(&w[1]));
        let (dx, dy) = (bx - ax, by - ay);
        let len = dx * dx + dy * dy;
        let t = if len > 0.0 {
            (-(ax * dx + ay * dy) / len).clamp(0.0, 1.0)
        } else {
            0.0
        };
        best = best.min(pyreal_primitives::num::math::hypotf(
            ax + dx * t,
            ay + dy * t,
        ));
    }
    best
}

/// The plates the end of retail's server places in landblock `block`, as trap obstacles.
fn listed_traps(block: u16) -> Vec<Obstacle> {
    use pyreal_navigation::dungeon::known_hazards::{spots, HazardWorld};
    spots(HazardWorld::Eor, &[], block)
        .into_iter()
        .zip(0u32..)
        .map(|(s, i)| {
            #[allow(clippy::cast_possible_truncation)]
            let place = Vec3::new(s.x as f32, s.y as f32, s.z as f32);
            // As the client gives them: where the body's middle sets it off, less its clearance.
            let nav = pyreal_navigation::NavConfig::default();
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let reach =
                ((s.radius - f64::from(nav.agent.radius + nav.margin)) * 100.0).round() as u16;
            Obstacle {
                id: ObjectId(0xFE00_0000 + i),
                position: Position::new(
                    pyreal_primitives::CellId(s.cell),
                    Frame::new(place, Quat::IDENTITY),
                ),
                setup: Arc::new(SetupGeometry::default()),
                scale: 1.0,
                kind: ObstacleKind::Trap(reach),
            }
        })
        .collect()
}

/// Places of `plate`'s floor 3.5 to 5.5 m from it, in pairs on opposite sides whose plain route
/// passes over it.
fn pairs_over(d: &mut Dungeon, plate: &Position, reach: f32) -> Vec<(Position, Position)> {
    let region = d
        .nav
        .region(plate.cell)
        .expect("the plate's cell is loaded");
    let p = pyreal_navigation::global(plate);
    let ring: Vec<Position> = region
        .places()
        .map(|i| region.position(i))
        .filter(|q| {
            let g = pyreal_navigation::global(q);
            (g.z - p.z).abs() < 1.0 && (3.5..5.5).contains(&off_plate(q, plate))
        })
        .step_by(7)
        .collect();
    let mut out = Vec::new();
    for (i, a) in ring.iter().enumerate() {
        for b in &ring[i + 1..] {
            let (ga, gb) = (pyreal_navigation::global(a), pyreal_navigation::global(b));
            let opposite = (ga.x - p.x) * (gb.x - p.x) + (ga.y - p.y) * (gb.y - p.y)
                < -0.9 * off_plate(a, plate) * off_plate(b, plate);
            if !opposite {
                continue;
            }
            let Ok(route) = d.nav.plan(a, b) else {
                continue;
            };
            let legs: Vec<Position> = route.legs.iter().flatten().copied().collect();
            if nearest_pass(&legs, plate) < reach {
                out.push((*a, *b));
            }
            if out.len() >= 6 {
                return out;
            }
        }
    }
    out
}

/// In the Tusker Holding, a route past one of the "Tusker's Friend" plates the server places (and
/// never shows) walks over it while the planner does not know it, and round it once it is a trap:
/// any way round up to the trap's cost is taken, along the edge of a corridor too. Where a row of
/// them fills the way, the route still crosses.
#[test]
fn a_listed_trap_plate_is_walked_round_and_crossed_only_where_there_is_no_way_round() {
    let mut d = dungeon(0x5B48);
    let traps = listed_traps(0x5B48);
    assert_eq!(traps.len(), 18, "the Tusker Holding's 18 plates are listed");
    // The lone plate at (283.29, -69.61), which plates fired most in the simulator's runs.
    let lone = traps
        .iter()
        .find(|t| t.position.cell.0 == 0x5B48_0369)
        .expect("the lone plate")
        .clone();
    // The plate fires when the body's middle comes within its listed radius and the body's
    // clearance (the simulator saw it fire 1.86 m off, and never further).
    #[allow(clippy::cast_possible_truncation)]
    let reach =
        (known_hazards::spots(known_hazards::HazardWorld::Eor, &[], 0x5B48)[0].radius) as f32;
    let pairs = pairs_over(&mut d, &lone.position, reach);
    assert!(!pairs.is_empty(), "some plain routes pass over the plate");
    for t in &traps {
        d.nav.set_obstacle(t.clone());
    }
    for (a, b) in &pairs {
        let route = d.nav.plan(a, b).expect("a route with the plates known");
        let legs: Vec<Position> = route.legs.iter().flatten().copied().collect();
        let near = nearest_pass(&legs, &lone.position);
        // Walls 2 m off to its north and south-west leave no more room than this.
        assert!(
            near >= reach + 0.05,
            "every route goes round the lone plate as far off as it can: {near:.2} m"
        );
    }
    // The plate in the middle of the 4.4 m corridor 0x5B480388: passed along its edge.
    for t in &traps {
        d.nav.remove_obstacle(t.id);
    }
    let corridor = traps
        .iter()
        .find(|t| t.position.cell.0 == 0x5B48_0388)
        .expect("the corridor's plate")
        .clone();
    let pairs = pairs_over(&mut d, &corridor.position, reach);
    assert!(!pairs.is_empty(), "plain routes walk the corridor's middle");
    for t in &traps {
        d.nav.set_obstacle(t.clone());
    }
    for (a, b) in &pairs {
        let route = d.nav.plan(a, b).expect("a route along the corridor");
        let legs: Vec<Position> = route.legs.iter().flatten().copied().collect();
        let near = nearest_pass(&legs, &corridor.position);
        assert!(
            near >= reach - 0.1,
            "the corridor's plate is passed along its edge: {near:.2} m"
        );
    }
    // The row of six plates in cell 0x5B480351: a route across them still exists.
    let row: Vec<&Obstacle> = traps
        .iter()
        .filter(|t| t.position.cell.0 == 0x5B48_0351)
        .collect();
    assert_eq!(row.len(), 6);
    let region = d
        .nav
        .region(row[0].position.cell)
        .expect("the row's cell is loaded");
    let cells: Vec<Position> = region
        .places()
        .map(|i| region.position(i))
        .filter(|q| q.cell.0 == 0x5B48_0351)
        .collect();
    let (first, last) = (cells.first().copied(), cells.last().copied());
    if let (Some(a), Some(b)) = (first, last) {
        assert!(
            d.nav.plan(&a, &b).is_ok(),
            "the plates price a way, they never close it"
        );
    }
}

/// In the Tusker Tunnels two "Tusker's Friend" plates side by side fill the corridor
/// 0x5D450143, the only way to the tunnels' south part. Priced, a route south crosses them; with
/// traps walls there is none. The lone plate in the junction above is gone round by every route,
/// to half its sway.
#[test]
fn traps_as_walls_close_the_tusker_tunnels_plate_pair_and_are_gone_round_where_there_is_room() {
    let mut d = dungeon(0x5D45);
    let traps = listed_traps(0x5D45);
    assert_eq!(traps.len(), 8, "the Tusker Tunnels' 8 plates are listed");
    #[allow(clippy::cast_possible_truncation)]
    let reach =
        (known_hazards::spots(known_hazards::HazardWorld::Eor, &[], 0x5D45)[0].radius) as f32;
    let pair: Vec<Position> = traps
        .iter()
        .filter(|t| t.position.cell.0 == 0x5D45_0143)
        .map(|t| t.position)
        .collect();
    assert_eq!(pair.len(), 2);
    let region = d
        .nav
        .region(pair[0].cell)
        .expect("the pair's cell is loaded");
    let mid = pyreal_navigation::global(&pair[0]);
    // A place on the corridor's floor level, 4 m to the north or south of the pair's middle.
    let place = |dy: f32| {
        region
            .places()
            .map(|i| region.position(i))
            .min_by(|a, b| {
                let off = |q: &Position| {
                    let g = pyreal_navigation::global(q);
                    (g.x - mid.x - 1.14).abs() + (g.y - mid.y - dy).abs() + (g.z - mid.z).abs()
                };
                off(a).total_cmp(&off(b))
            })
            .expect("a place by the pair")
    };
    let (north, south) = (place(4.0), place(-4.5));
    for t in &traps {
        d.nav.set_obstacle(t.clone());
    }
    let route = d
        .nav
        .plan(&north, &south)
        .expect("a route over the priced pair");
    let legs: Vec<Position> = route.legs.iter().flatten().copied().collect();
    assert!(
        pair.iter().any(|p| nearest_pass(&legs, p) < reach),
        "priced, the route south crosses the pair"
    );
    d.nav.set_traps_block(true);
    assert!(
        d.nav.plan(&north, &south).is_err(),
        "with traps walls, nothing gets past the pair"
    );
    let lone = traps
        .iter()
        .find(|t| t.position.cell.0 == 0x5D45_013F)
        .expect("the junction's plate")
        .position;
    d.nav.set_traps_block(false);
    for t in &traps {
        d.nav.remove_obstacle(t.id);
    }
    let pairs = pairs_over(&mut d, &lone, reach);
    assert!(!pairs.is_empty(), "plain routes cross the junction's plate");
    for t in &traps {
        d.nav.set_obstacle(t.clone());
    }
    d.nav.set_traps_block(true);
    let mut planned = 0;
    for (a, b) in &pairs {
        let Ok(route) = d.nav.plan(a, b) else {
            continue;
        };
        planned += 1;
        let legs: Vec<Position> = route.legs.iter().flatten().copied().collect();
        let near = nearest_pass(&legs, &lone);
        assert!(
            near >= reach + 0.25,
            "every route goes round the junction's plate: {near:.2} m"
        );
    }
    assert!(planned > 0, "routes past the junction's plate are found");
}

/// In the Olthoi Warrior Nest, a route from one side of the west acid pool to the other crosses
/// it while traps are costs, and there is none once traps and the listed pools are walls.
#[test]
fn traps_as_walls_keep_routes_out_of_the_olthoi_warrior_nests_listed_acid() {
    use known_hazards::{floor_cells, HazardWorld};
    let mut d = dungeon(0x6678);
    let pools = floor_cells(HazardWorld::Eor, &[], 0x6678);
    let region = d
        .nav
        .region(pyreal_primitives::CellId(0x6678_0114))
        .expect("the pool's cell is loaded");
    // In the landblock's own metres.
    let local = |q: &Position| {
        let g = pyreal_navigation::global(q);
        Vec3::new(g.x - 102.0 * 192.0, g.y - 120.0 * 192.0, g.z)
    };
    let near = |x: f32, y: f32| {
        region
            .places()
            .map(|i| region.position(i))
            .filter(|q| !pools.contains(&q.cell.0))
            .min_by(|a, b| {
                let off = |q: &Position| {
                    let g = local(q);
                    (g.x - x).abs() + (g.y - y).abs() + (g.z + 12.0).abs()
                };
                off(a).total_cmp(&off(b))
            })
            .expect("a dry place")
    };
    // Due west of the pool and due east of it, on its floor.
    let (west, east) = (near(20.0, -95.0), near(50.0, -95.0));
    // The metres of the route over the west pool's four cells (x 25 to 45, y -85 to -105).
    let wet = |r: &pyreal_navigation::NavPath| {
        let pts: Vec<Vec3> = r.legs.iter().flatten().map(local).collect();
        let mut over = 0.0f32;
        for w in pts.windows(2) {
            for k in 0..20 {
                #[allow(clippy::cast_precision_loss)]
                let t = (k as f32 + 0.5) / 20.0;
                let (x, y) = (
                    w[0].x + (w[1].x - w[0].x) * t,
                    w[0].y + (w[1].y - w[0].y) * t,
                );
                if (25.5..44.5).contains(&x) && (-104.5..-85.5).contains(&y) {
                    over += pyreal_primitives::num::math::hypotf(w[1].x - w[0].x, w[1].y - w[0].y)
                        / 20.0;
                }
            }
        }
        over
    };
    let plain = d.nav.plan(&west, &east).expect("a route across the pool");
    assert!(
        wet(&plain) > 5.0,
        "with nothing told, the route crosses the acid"
    );
    d.nav.set_pools(pools.iter().copied());
    let costs = d.nav.plan(&west, &east).expect("the same route");
    assert!(
        wet(&costs) > 5.0,
        "the pools are kept off only while traps are walls"
    );
    d.nav.set_traps_block(true);
    assert!(
        d.nav.plan(&west, &east).is_err(),
        "with the pool a wall, nothing crosses it, and there is no other way on its floor"
    );
}
