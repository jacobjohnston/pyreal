//! Hunting a route, an area and a dungeon's rooms, over the scripted beat.

use std::sync::Arc;
use std::time::Duration;

use pyreal_plugin_api::{AutoDomain, BotFeature, BotRule, DomainRule};

use crate::away::AwaySettings;
use crate::combat::CombatSettings;
use crate::hunt::{Area, HuntSettings, RoomSpot, Rooms, Route, RouteKind, Waypoint};
use crate::sample_combat::HERE;
use crate::sample_hunt::{Beat, Door, Portal, LIFESTONE, LOCKPICK};
use crate::{Clock, Command, InputKind, Place};

/// A square route 40 metres on a side round where the character stands, its first corner 20 m
/// east.
fn square(kind: RouteKind) -> Arc<Route> {
    Arc::new(Route {
        name: "Square".into(),
        kind,
        points: vec![
            Waypoint::Walk(Beat::off(20.0, 0.0)),
            Waypoint::Walk(Beat::off(20.0, 40.0)),
            Waypoint::Walk(Beat::off(-20.0, 40.0)),
            Waypoint::Walk(Beat::off(-20.0, 0.0)),
        ],
    })
}

/// Which of `points` each walk went to, by index.
fn visited(walks: &[Place], points: &[Place]) -> Vec<usize> {
    let mut out: Vec<usize> = Vec::new();
    for w in walks {
        if let Some(i) = points.iter().position(|p| p.distance(w) < 0.5) {
            if out.last() != Some(&i) {
                out.push(i);
            }
        }
    }
    out
}

fn places(r: &Route) -> Vec<Place> {
    r.points.iter().filter_map(|p| p.place().copied()).collect()
}

fn route_on(b: &mut Beat, r: Arc<Route>) {
    b.hunt.set_route(Some(r));
    b.switch(BotFeature::CombatRoute, true).expect("allowed");
}

fn struck(b: &Beat) -> Vec<u32> {
    b.fight.struck()
}

#[test]
fn a_circular_route_is_followed_point_by_point_from_the_nearest_and_starts_over() {
    let mut b = Beat::new(vec![]);
    let r = square(RouteKind::Circular);
    route_on(&mut b, Arc::clone(&r));
    assert!(
        b.fight.engine.is_on(BotFeature::Combat),
        "hunting turns Auto-Combat on"
    );
    b.run_for(200.0);
    let order = visited(&b.walks(), &places(&r));
    assert!(order.len() >= 8, "{order:?}");
    assert_eq!(order[..8], [0, 1, 2, 3, 0, 1, 2, 3], "{order:?}");
    assert!(b.hunt.progress().rounds >= 1);
    assert!(
        b.log()
            .iter()
            .any(|l| l.contains("Following Square from point 1 of 4.")),
        "{:?}",
        b.log()
    );
    assert!(b
        .log()
        .iter()
        .any(|l| l.contains("Finished a lap of Square.")));
    // Every corner was stood at, within the arrival distance.
    for p in places(&r) {
        assert!(
            b.trail.iter().any(|t| t.across(&p) <= 3.5),
            "never came to {p:?}"
        );
    }
}

#[test]
fn a_linear_route_turns_back_at_each_end_and_one_walked_once_ends() {
    let mut b = Beat::new(vec![]);
    let r = square(RouteKind::Linear);
    route_on(&mut b, Arc::clone(&r));
    b.run_for(200.0);
    let order = visited(&b.walks(), &places(&r));
    assert_eq!(order[..7], [0, 1, 2, 3, 2, 1, 0], "{order:?}");

    let mut b = Beat::new(vec![]);
    let r = square(RouteKind::Once);
    route_on(&mut b, Arc::clone(&r));
    b.run_for(200.0);
    let order = visited(&b.walks(), &places(&r));
    assert_eq!(order, [0, 1, 2, 3], "{order:?}");
    assert!(b
        .log()
        .iter()
        .any(|l| l.contains("Came to the end of Square.")));
    let walks = b.walks().len();
    b.run_for(60.0);
    assert_eq!(b.walks().len(), walks, "nothing more is walked");
}

#[test]
fn a_route_starts_at_its_point_nearest_the_character() {
    let mut b = Beat::new(vec![]);
    b.stand(Beat::off(-15.0, 36.0));
    let r = square(RouteKind::Circular);
    route_on(&mut b, Arc::clone(&r));
    b.run_for(60.0);
    let order = visited(&b.walks(), &places(&r));
    assert_eq!(order[..2], [2, 3], "{order:?}");
}

#[test]
fn a_fight_on_the_route_stops_the_walk_and_the_walk_goes_on_to_the_same_point_after() {
    // A drudge stands by the way to the second corner.
    let drudge = Beat::at(0x8000_0001, "Drudge Skulker", Beat::off(22.0, 20.0));
    let mut b = Beat::new(vec![drudge]);
    let r = square(RouteKind::Circular);
    route_on(&mut b, Arc::clone(&r));
    assert!(
        b.run_until(120.0, |b| b.fight.hp(0x8000_0001) <= 0),
        "the drudge was fought and killed"
    );
    assert!(struck(&b).contains(&0x8000_0001));
    assert!(
        b.log()
            .iter()
            .any(|l| l == "Hunting a route gave way to Auto-Combat."),
        "{:?}",
        b.log()
    );
    b.run_for(120.0);
    let order = visited(&b.walks(), &places(&r));
    assert_eq!(
        order[..4],
        [0, 1, 2, 3],
        "the route went on where it was: {order:?}"
    );
}

#[test]
fn pauses_wait_portals_are_used_and_other_points_are_passed_over_and_said() {
    let far = Place {
        cell: 0xA8B2_0021,
        x: 84.0,
        y: 7.0,
        z: 94.0,
    };
    let route = Arc::new(Route {
        name: "Through".into(),
        kind: RouteKind::Once,
        points: vec![
            Waypoint::Walk(Beat::off(10.0, 0.0)),
            Waypoint::Pause(Duration::from_secs(5)),
            Waypoint::Other {
                at: Some(Beat::off(10.0, 0.0)),
                what: "chat".into(),
            },
            Waypoint::Portal {
                at: Beat::off(20.0, 0.0),
                name: "Portal to the Hills".into(),
            },
            Waypoint::Walk(far.offset(10.0, 0.0)),
        ],
    });
    let mut b = Beat::new(vec![]);
    b.portals.push(Portal {
        id: 0x7100_0001,
        name: "Portal to the Hills".into(),
        at: Beat::off(21.0, 0.0),
        to: far,
    });
    route_on(&mut b, route);
    assert!(b.run_until(30.0, |b| b.here().across(&Beat::off(10.0, 0.0)) < 3.0));
    let came = b.fight.clock.now();
    assert!(b.run_until(30.0, |b| b.commands().contains(&Command::Use(0x7100_0001))));
    let waited = b.fight.clock.now().saturating_sub(came);
    assert!(waited >= Duration::from_secs(5), "waited {waited:?}");
    assert!(
        b.log()
            .iter()
            .any(|l| l.contains("Point 3 is a chat point, which Hunting a route passes over.")),
        "{:?}",
        b.log()
    );
    assert!(
        b.run_until(60.0, |b| b.here().across(&far.offset(10.0, 0.0)) <= 3.0),
        "came out and walked on"
    );
    assert!(b
        .log()
        .iter()
        .any(|l| l.contains("Went through Portal to the Hills.")));
}

#[test]
fn a_point_that_cant_be_reached_is_passed_over_after_two_tries() {
    let mut b = Beat::new(vec![]);
    let r = square(RouteKind::Circular);
    // The second corner stands where no walk gets in.
    b.stuck.push((Beat::off(20.0, 40.0), 6.0));
    route_on(&mut b, Arc::clone(&r));
    b.run_for(240.0);
    let order = visited(&b.walks(), &places(&r));
    assert!(
        order.windows(2).any(|w| w == [1, 2]),
        "went on past it: {order:?}"
    );
    assert!(
        b.log()
            .iter()
            .any(|l| l.contains("Point 2 of 4 could not be reached")),
        "{:?}",
        b.log()
    );
}

#[test]
fn roaming_stays_inside_its_radius_and_fights_only_what_is_inside() {
    let inside = Beat::at(0x8000_0001, "Drudge Skulker", Beat::off(12.0, 8.0));
    // Just past the area's edge and its 5 metre margin, within reach of a fight from inside.
    let outside = Beat::at(0x8000_0002, "Drudge Skulker", Beat::off(46.0, 0.0));
    let mut b = Beat::with(
        CombatSettings {
            range: 25.0,
            ..CombatSettings::default()
        },
        HuntSettings::default(),
        vec![inside, outside],
    );
    b.hunt.set_area(Area {
        centre: Some(HERE),
        radius: 40.0,
    });
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    b.run_for(900.0);
    assert!(struck(&b).contains(&0x8000_0001));
    assert!(
        !struck(&b).contains(&0x8000_0002),
        "the one outside was left"
    );
    let near = b
        .trail
        .iter()
        .map(|p| p.across(&Beat::off(46.0, 0.0)))
        .fold(f32::MAX, f32::min);
    assert!(
        near <= 25.0,
        "it came within fighting range of the one outside: {near}"
    );
    let far = b
        .trail
        .iter()
        .map(|p| p.across(&HERE))
        .fold(0.0_f32, f32::max);
    assert!(far <= 40.0, "it went {far} metres from the middle");
    let spread: std::collections::BTreeSet<i32> = b
        .walks()
        .iter()
        .map(|p| {
            let (dx, dy) = (
                p.global().0 - HERE.global().0,
                p.global().1 - HERE.global().1,
            );
            pyreal_primitives_quadrant(dx, dy)
        })
        .collect();
    assert_eq!(spread.len(), 4, "it roamed every side of the area");
    assert!(b.walks().len() >= 15, "{} places", b.walks().len());
}

/// Which quarter of the area a place lies in.
fn pyreal_primitives_quadrant(dx: f32, dy: f32) -> i32 {
    i32::from(dx >= 0.0) * 2 + i32::from(dy >= 0.0)
}

#[test]
fn roaming_begins_where_the_character_stands_when_no_middle_is_set() {
    let mut b = Beat::new(vec![]);
    b.stand(Beat::off(30.0, 30.0));
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    b.run_for(300.0);
    let middle = Beat::off(30.0, 30.0);
    assert_eq!(
        b.hunt.area().centre.map(|c| c.across(&middle) < 0.1),
        Some(true)
    );
    let far = b
        .trail
        .iter()
        .map(|p| p.across(&middle))
        .fold(0.0_f32, f32::max);
    assert!(far <= 60.0, "{far}");
    let ok = b
        .log()
        .iter()
        .any(|l| l.starts_with("Hunting an area: Hunting within 60 metres of "));
    assert!(ok, "{:?}", b.log());
}

/// A dungeon of six rooms in a ring of corridors, 30 metres apart, the patrol starting in the
/// first: 0-1-2-3-4-5-0.
fn ring() -> (Rooms, Place) {
    let cell = |i: u32| 0x01E3_0100 + i;
    let at = |i: u32| {
        let x = [10.0, 40.0, 70.0, 70.0, 40.0, 10.0][i as usize];
        let y = [-10.0, -10.0, -10.0, -40.0, -40.0, -40.0][i as usize];
        Place {
            cell: cell(i),
            x,
            y,
            z: 0.0,
        }
    };
    let rooms = (0..6_u32)
        .map(|i| RoomSpot {
            centre: at(i),
            cells: vec![cell(i)],
            neighbours: vec![(i + 1) % 6, (i + 5) % 6],
        })
        .collect();
    (
        Rooms {
            dungeon: 0x01E3,
            rooms,
            start: 0,
        },
        at(0),
    )
}

fn patrol(settings: HuntSettings) -> Beat {
    let (rooms, start) = ring();
    let mut b = Beat::with(CombatSettings::default(), settings, vec![]);
    b.rooms = Ok(rooms);
    b.stand(start);
    b
}

#[test]
fn a_patrol_visits_every_room_comes_back_and_goes_out_again_after_the_revisit_time() {
    let mut b = patrol(HuntSettings {
        revisit: Duration::from_secs(240),
        ..HuntSettings::default()
    });
    let (rooms, start) = ring();
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    assert!(
        b.run_until(20.0, |b| b.fight.world.obs.rooms.is_some()),
        "the rooms were asked for"
    );
    assert!(b.commands().contains(&Command::FindRooms));
    assert!(b
        .log()
        .iter()
        .any(|l| l.contains("This dungeon has 6 rooms to patrol.")));
    assert!(
        b.run_until(200.0, |b| b.hunt.progress().rounds == 1),
        "a round: {:?}",
        b.log()
    );
    let centres: Vec<Place> = rooms.rooms.iter().map(|r| r.centre).collect();
    let order = visited(&b.walks(), &centres);
    // Out along one side of the ring and back the shortest way.
    assert_eq!(order[0], 1, "{order:?}");
    let seen: std::collections::BTreeSet<usize> = order.iter().copied().collect();
    assert_eq!(seen.len(), 6, "every room: {order:?}");
    assert_eq!(*order.last().expect("walked"), 0, "came back: {order:?}");
    assert!(b.here().across(&start) <= 3.5);
    assert!(
        b.log()
            .iter()
            .any(|l| l.contains("Visited all 6 rooms and came back in")),
        "{:?}",
        b.log()
    );
    // It rests until the oldest room is due, then goes out again.
    let walks = b.walks().len();
    b.run_for(30.0);
    assert_eq!(b.walks().len(), walks, "rests between rounds");
    let rested_from = b.fight.clock.now();
    assert!(b.run_until(400.0, |b| b.walks().len() > walks), "out again");
    let rested = b.fight.clock.now().saturating_sub(rested_from);
    assert!(rested >= Duration::from_secs(120), "rested {rested:?}");
    // Resting is not being stuck: the watchdog never stepped in.
    assert!(
        !b.log().iter().any(|l| l.contains("made no progress")),
        "{:?}",
        b.log()
    );
    assert!(!b.fight.world.calls.contains(&"unstick"));
    assert!(
        b.run_until(400.0, |b| b.hunt.progress().rounds == 2),
        "a second round"
    );
    assert!(b.walks().len() > walks + 5);
}

#[test]
fn a_dungeon_whose_rooms_are_not_found_says_why_and_asks_again_a_minute_later() {
    let mut b = patrol(HuntSettings::default());
    b.rooms = Err("no_place".into());
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    b.run_for(10.0);
    let asked = |b: &Beat| {
        b.commands()
            .iter()
            .filter(|c| **c == Command::FindRooms)
            .count()
    };
    assert_eq!(asked(&b), 1);
    assert!(
        b.log()
            .iter()
            .any(|l| l.contains("The rooms of this dungeon were not found (no_place).")),
        "{:?}",
        b.log()
    );
    b.run_for(30.0);
    assert_eq!(asked(&b), 1, "not asked again at once");
    b.run_for(40.0);
    assert_eq!(asked(&b), 2, "asked again after a minute");
}

/// A route through a doorway 10 m east, its door shut.
fn through_a_door(lever: bool, picks: Option<u32>) -> Beat {
    let mut b = Beat::new(vec![]);
    b.doors.push(Door {
        id: 0x7200_0001,
        name: "Iron Door".into(),
        across: (Beat::off(10.0, -3.0), Beat::off(10.0, 3.0)),
        open: false,
        lever: lever.then(|| (0x7200_0002, Beat::off(8.0, 5.0))),
        picks,
    });
    let r = Arc::new(Route {
        name: "Door".into(),
        kind: RouteKind::Once,
        points: vec![
            Waypoint::Walk(Beat::off(5.0, 0.0)),
            Waypoint::Walk(Beat::off(20.0, 0.0)),
        ],
    });
    route_on(&mut b, r);
    b
}

#[test]
fn a_door_that_wont_open_is_opened_by_its_lever_else_picked_else_passed_over() {
    let beyond = Beat::off(20.0, 0.0);
    let mut b = through_a_door(true, None);
    assert!(
        b.run_until(60.0, |b| b.here().across(&beyond) <= 3.0),
        "{:?}",
        b.log()
    );
    assert!(
        b.commands().contains(&Command::Use(0x7200_0002)),
        "the lever"
    );
    assert!(
        b.log().iter().any(|l| l.contains("Iron Door is open")),
        "{:?}",
        b.log()
    );

    let mut b = through_a_door(false, Some(2));
    b.give_lockpick();
    assert!(
        b.run_until(60.0, |b| b.here().across(&beyond) <= 3.0),
        "{:?}",
        b.log()
    );
    let picks = b
        .commands()
        .iter()
        .filter(|c| {
            **c == Command::UseOn {
                item: LOCKPICK,
                target: 0x7200_0001,
            }
        })
        .count();
    assert_eq!(picks, 2);

    let mut b = through_a_door(false, None);
    b.run_for(60.0);
    assert!(b.here().across(&beyond) > 3.0);
    let said =
        "The Iron Door would not open: there is no lever by it and no lockpick to pick it with.";
    assert!(b.log().iter().any(|l| l.contains(said)), "{:?}", b.log());
    assert!(
        b.log()
            .iter()
            .any(|l| l.contains("Point 2 of 2 could not be reached")),
        "{:?}",
        b.log()
    );
}

#[test]
fn stuck_on_each_way_of_hunting_the_watchdog_unsticks_the_character() {
    for way in ["route", "area", "rooms"] {
        let mut b = match way {
            "rooms" => patrol(HuntSettings::default()),
            _ => Beat::new(vec![]),
        };
        // No walk moves it.
        b.frozen = true;
        match way {
            "route" => route_on(&mut b, square(RouteKind::Circular)),
            "area" => {
                b.hunt.set_area(Area {
                    centre: Some(HERE),
                    radius: 40.0,
                });
                b.switch(BotFeature::CombatRoam, true).expect("allowed");
            }
            _ => b.switch(BotFeature::CombatRoam, true).expect("allowed"),
        }
        b.run_for(240.0);
        let unstuck = b
            .fight
            .world
            .calls
            .iter()
            .filter(|c| **c == "unstick")
            .count();
        assert!(
            unstuck >= 1,
            "{way}: {:?} {:?}",
            b.fight.world.calls,
            b.log()
        );
        assert!(
            b.log().iter().any(|l| l.contains("made no progress")),
            "{way}: {:?}",
            b.log()
        );
    }
}

#[test]
fn route_and_area_are_gated_refused_at_the_keyboard_and_unknown() {
    // Refused by its own rule, with Auto-Combat allowed.
    let mut b = Beat::new(vec![]);
    let mut w = crate::tests::ScriptedWorld::new();
    w.set_policy(&[(BotFeature::CombatRoute, BotRule::Deny)], &[]);
    b.fight.world.policy = w.policy;
    b.hunt.set_route(Some(square(RouteKind::Circular)));
    let why = b
        .switch(BotFeature::CombatRoute, true)
        .expect_err("refused");
    assert_eq!(why, "This server does not allow Hunting a route.");
    assert!(!b.fight.engine.is_on(BotFeature::CombatRoute));
    assert!(
        b.switch(BotFeature::CombatRoam, true).is_ok(),
        "the area is its own rule"
    );

    // Refused because Auto-Combat is.
    let mut b = Beat::new(vec![]);
    let mut w = crate::tests::ScriptedWorld::new();
    w.set_policy(&[(BotFeature::Combat, BotRule::Deny)], &[]);
    b.fight.world.policy = w.policy;
    assert!(b.switch(BotFeature::CombatRoam, true).is_err());
    assert!(!b.fight.engine.is_on(BotFeature::Combat));

    // Refused because moving is.
    let mut b = Beat::new(vec![]);
    let mut w = crate::tests::ScriptedWorld::new();
    w.set_policy(&[], &[(AutoDomain::Nav, DomainRule::Deny)]);
    b.fight.world.policy = w.policy;
    assert!(b.switch(BotFeature::CombatRoute, true).is_err());

    // At the keyboard: it walks while the player is about, waits once they are away.
    let mut b = Beat::new(vec![]);
    let mut w = crate::tests::ScriptedWorld::new();
    w.set_policy(
        &[
            (BotFeature::Combat, BotRule::Attended),
            (BotFeature::CombatRoute, BotRule::Attended),
        ],
        &[],
    );
    w.policy.bots.attended_minutes = 10;
    b.fight.world.policy = w.policy;
    route_on(&mut b, square(RouteKind::Circular));
    b.run_for(540.0);
    let walks = b.walks().len();
    assert!(walks > 10);
    b.run_for(120.0);
    let away = b.walks().len();
    b.run_for(60.0);
    assert_eq!(b.walks().len(), away, "waits with no input for 10 minutes");
    b.fight.engine.note_input(InputKind::Camera);
    b.run_for(30.0);
    assert!(b.walks().len() > away, "goes on at a key");

    // No rule at all: allowed, and shown Unknown.
    let mut b = Beat::new(vec![]);
    route_on(&mut b, square(RouteKind::Circular));
    assert!(b.fight.engine.is_on(BotFeature::CombatRoute));
    assert!(!pyreal_plugin_api::published_rule(
        &b.fight.world.policy,
        BotFeature::CombatRoute
    ));
    assert!(!pyreal_plugin_api::published_rule(
        &b.fight.world.policy,
        BotFeature::CombatRoam
    ));
}

#[test]
fn a_route_and_an_area_run_one_at_a_time_and_auto_combat_off_turns_them_off() {
    let mut b = Beat::new(vec![]);
    route_on(&mut b, square(RouteKind::Circular));
    let why = b
        .switch(BotFeature::CombatRoam, true)
        .expect_err("one at a time");
    assert_eq!(
        why,
        "Hunting a route is running. A character hunts a route or an area, one at a time."
    );
    b.switch(BotFeature::Combat, false).expect("off");
    assert!(!b.fight.engine.is_on(BotFeature::CombatRoute));
    let walks = b.walks().len();
    b.run_for(30.0);
    assert_eq!(b.walks().len(), walks);
}

#[test]
fn a_route_with_none_chosen_says_so_and_walks_nowhere() {
    let mut b = Beat::new(vec![]);
    b.switch(BotFeature::CombatRoute, true).expect("allowed");
    b.run_for(10.0);
    assert!(b.walks().is_empty());
    let row = b
        .fight
        .engine
        .status()
        .features
        .into_iter()
        .find(|f| f.feature == BotFeature::CombatRoute)
        .expect("a row");
    assert_eq!(
        row.report.doing.as_deref(),
        Some("No route is chosen. Choose one under Where to Hunt.")
    );
}

#[test]
fn test_mode_walks_the_route_and_fights_nothing_saying_what_it_would_fight() {
    let drudge = Beat::at(0x8000_0001, "Drudge Skulker", Beat::off(22.0, 20.0));
    let mut b = Beat::new(vec![drudge]);
    let r = square(RouteKind::Circular);
    b.hunt.set_test(true);
    assert!(b.hunt.testing());
    route_on(&mut b, Arc::clone(&r));
    b.run_for(200.0);
    assert!(struck(&b).is_empty(), "nothing fought");
    assert!(!b.commands().iter().any(|c| matches!(
        c,
        Command::Cast { .. } | Command::Attack { .. } | Command::Fight(true) | Command::Ready
    )));
    assert!(
        b.log()
            .iter()
            .any(|l| l.contains("Test Mode: would fight Drudge Skulker (priority 1).")),
        "{:?}",
        b.log()
    );
    let order = visited(&b.walks(), &places(&r));
    assert_eq!(order[..5], [0, 1, 2, 3, 0], "{order:?}");
    // Out of Test Mode, it fights.
    b.hunt.set_test(false);
    assert!(b.run_until(200.0, |b| !struck(b).is_empty()));
}

#[test]
fn auto_combat_prefers_a_monster_in_sight_and_walks_round_to_one_behind_a_wall() {
    // Two drudges equally near: one behind a wall to the north, one in the open to the east.
    let hidden = Beat::at(1, "Drudge Skulker", Beat::off(0.0, 8.0));
    let open = Beat::at(2, "Drudge Skulker", Beat::off(8.5, 0.0));
    let mut b = Beat::new(vec![hidden, open]);
    b.walls.push((Beat::off(-5.0, 4.0), Beat::off(5.0, 4.0)));
    b.switch(BotFeature::Combat, true).expect("allowed");
    assert!(
        b.run_until(10.0, |b| !struck(b).is_empty()),
        "{:?}",
        b.log()
    );
    assert_eq!(
        struck(&b).first(),
        Some(&2),
        "the one in sight first, though farther"
    );
    assert!(b.run_until(60.0, |b| b.fight.hp(2) <= 0));
    // Then the one behind the wall: walked round to, not shot at through the wall.
    let before = b.commands().len();
    b.run_for(1.0);
    let after: Vec<Command> = b.commands()[before..].to_vec();
    assert!(
        after.iter().any(
            |c| matches!(c, Command::Walk { to, .. } if to.across(&Beat::off(0.0, 8.0)) < 0.1)
        ),
        "{after:?}"
    );
    assert!(!after
        .iter()
        .any(|c| matches!(c, Command::Attack { target: 1, .. })));
}

#[test]
fn keep_hunting_with_a_route_for_an_hour_dies_and_goes_back_where_it_left_off() {
    let mut drudges = Vec::new();
    for (i, (e, n)) in [(22.0, 10.0), (22.0, 30.0), (-22.0, 30.0), (-22.0, 10.0)]
        .iter()
        .enumerate()
    {
        drudges.push(Beat::at(
            0x8000_0001 + u32::try_from(i).expect("small"),
            "Drudge Skulker",
            Beat::off(*e, *n),
        ));
    }
    let mut b = Beat::new(drudges).with_away(AwaySettings {
        corpse: false,
        ..AwaySettings::default()
    });
    b.respawn = Some(Duration::from_secs(120));
    let r = square(RouteKind::Circular);
    b.hunt.set_route(Some(Arc::clone(&r)));
    b.switch(BotFeature::CombatUnattended, true)
        .expect("allowed");
    b.switch(BotFeature::CombatRoute, true).expect("allowed");
    // Twenty minutes, a death on the far side of the square, forty minutes more.
    b.run_for(1200.0);
    let laps = b.hunt.progress().rounds;
    assert!(laps >= 2, "{laps} laps");
    let left_off = (*b.hunt.resume().borrow()).expect("a point reached");
    b.die("Drudge Ravener");
    assert!(b.run_until(30.0, |b| b.here() == LIFESTONE));
    assert!(
        b.run_until(300.0, |b| b
            .log()
            .iter()
            .any(|l| l.contains("Back where the hunt left off"))),
        "{:?}",
        b.log()
    );
    let journeys: Vec<Place> = b
        .commands()
        .into_iter()
        .filter_map(|c| match c {
            Command::Journey(p) => Some(p),
            _ => None,
        })
        .collect();
    assert!(
        journeys
            .iter()
            .any(|p| places(&r).iter().any(|q| q.distance(p) < 0.5)),
        "went back to a point of the route: {journeys:?} (left off at {left_off:?})"
    );
    let experience = b.fight.world.obs.experience;
    b.run_for(2400.0);
    assert!(
        b.fight.engine.is_on(BotFeature::CombatUnattended),
        "{:?}",
        b.log()
    );
    assert!(
        b.hunt.progress().rounds > laps + 3,
        "the route went on after the death"
    );
    assert!(
        b.fight.world.obs.experience > experience,
        "and the fighting"
    );
    assert_eq!(b.fight.world.obs.deaths, 1);
}

/// Times of the ticks, as mean, 99th percentile and slowest, in microseconds.
fn spread(mut ticks: Vec<Duration>) -> (f64, f64, f64) {
    ticks.sort();
    let n = ticks.len().max(1);
    let mean = ticks.iter().sum::<Duration>() / u32::try_from(n).unwrap_or(1);
    (
        mean.as_secs_f64() * 1e6,
        ticks[n * 99 / 100].as_secs_f64() * 1e6,
        ticks[n - 1].as_secs_f64() * 1e6,
    )
}

/// An hour of Keep Hunting along a route with eight drudges that come back, a death half way,
/// each tick timed.
#[test]
#[ignore = "an instrument: run in release under the quiet lock"]
fn timing_an_hour_hunting_a_route() {
    use std::time::Instant;
    let mut drudges = Vec::new();
    for i in 0..8_u32 {
        let (e, n) = if i % 2 == 0 {
            (22.0, 5.0 * f32::from(u16::try_from(i).expect("small")))
        } else {
            (-22.0, 5.0 * f32::from(u16::try_from(i).expect("small")))
        };
        drudges.push(Beat::at(0x8000_0001 + i, "Drudge Skulker", Beat::off(e, n)));
    }
    let mut b = Beat::new(drudges).with_away(AwaySettings {
        corpse: false,
        ..AwaySettings::default()
    });
    b.respawn = Some(Duration::from_secs(90));
    b.hunt.set_route(Some(square(RouteKind::Circular)));
    b.switch(BotFeature::CombatUnattended, true)
        .expect("allowed");
    b.switch(BotFeature::CombatRoute, true).expect("allowed");
    let mut ticks = Vec::with_capacity(36_000);
    for i in 0..36_000_u32 {
        if i == 18_000 {
            b.die("Drudge Ravener");
        }
        let t = Instant::now();
        b.after(0.1);
        ticks.push(t.elapsed());
        b.serve();
    }
    let (mean, p99, slowest) = spread(ticks);
    println!(
        "an hour on a route: 36000 ticks, mean {mean:.1} us, p99 {p99:.1} us, slowest {slowest:.1} us; {} laps, {} experience, {} lines",
        b.hunt.progress().rounds,
        b.fight.world.obs.experience,
        b.log().len()
    );
    assert!(b.fight.engine.is_on(BotFeature::CombatRoute));
}

/// A patrol of 300 rooms in a grid of corridors for an hour, each tick timed: the next room is
/// chosen from every room each time one is reached.
#[test]
#[ignore = "an instrument: run in release under the quiet lock"]
fn timing_an_hour_patrolling_three_hundred_rooms() {
    use std::time::Instant;
    let (w, h) = (20_u32, 15_u32);
    let cell = |i: u32| 0x01E3_0100 + i;
    let rooms: Vec<RoomSpot> = (0..w * h)
        .map(|i| {
            let (x, y) = (i % w, i / w);
            let mut n = Vec::new();
            if x > 0 {
                n.push(i - 1);
            }
            if x + 1 < w {
                n.push(i + 1);
            }
            if y > 0 {
                n.push(i - w);
            }
            if y + 1 < h {
                n.push(i + w);
            }
            RoomSpot {
                centre: Place {
                    cell: cell(i),
                    x: 10.0 * f32::from(u16::try_from(x).expect("small")),
                    y: -10.0 * f32::from(u16::try_from(y).expect("small")),
                    z: 0.0,
                },
                cells: vec![cell(i)],
                neighbours: n,
            }
        })
        .collect();
    let start = rooms[0].centre;
    let mut b = Beat::with(
        CombatSettings::default(),
        HuntSettings {
            linger: Duration::from_secs(1),
            ..HuntSettings::default()
        },
        vec![],
    );
    b.pace = 8.0;
    b.rooms = Ok(Rooms {
        dungeon: 0x01E3,
        rooms,
        start: 0,
    });
    b.stand(start);
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    let mut ticks = Vec::with_capacity(36_000);
    for _ in 0..36_000_u32 {
        let t = Instant::now();
        b.after(0.1);
        ticks.push(t.elapsed());
        b.serve();
    }
    let (mean, p99, slowest) = spread(ticks);
    let p = b.hunt.progress();
    println!(
        "an hour patrolling 300 rooms: mean {mean:.1} us, p99 {p99:.1} us, slowest {slowest:.1} us; {} rounds, {:?} rooms this round",
        p.rounds, p.rooms
    );
    assert!(p.rounds >= 1);
}

#[test]
fn a_patrol_goes_to_the_room_fewest_steps_away_and_not_by_number() {
    // Five rooms in a row, the patrol starting in the middle one.
    let cell = |i: u32| 0x01E3_0100 + i;
    let at = |i: u32| Place {
        cell: cell(i),
        x: 10.0 + 25.0 * f32::from(u16::try_from(i).expect("small")),
        y: -10.0,
        z: 0.0,
    };
    let rooms = (0..5_u32)
        .map(|i| RoomSpot {
            centre: at(i),
            cells: vec![cell(i)],
            neighbours: [i.checked_sub(1), (i < 4).then_some(i + 1)]
                .into_iter()
                .flatten()
                .collect(),
        })
        .collect();
    let mut b = Beat::new(vec![]);
    b.rooms = Ok(Rooms {
        dungeon: 0x01E3,
        rooms,
        start: 2,
    });
    b.stand(at(2));
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    assert!(b.run_until(200.0, |b| b.hunt.progress().rounds == 1));
    let centres: Vec<Place> = (0..5).map(at).collect();
    assert_eq!(visited(&b.walks(), &centres), [1, 0, 3, 4, 2]);
}
