//! Use When Passing on a route (RynthAi's `RynthAiPlugin.UseWhenPassing.cs`): a listed object
//! within reach of the walk is used once, the route waits for the use, then goes on; in a
//! dungeon one behind a wall is passed by.

use std::sync::Arc;

use pyreal_plugin_api::BotFeature;

use crate::hunt::{HuntSettings, Landblock, Route, RouteKind, Waypoint};
use crate::sample_hunt::Beat;
use crate::{Command, Place};

const CRYSTAL: u32 = 0x7A00_0001;
const LEVER: u32 = 0x7A00_0002;

fn beat(names: &[&str]) -> Beat {
    let settings = HuntSettings {
        use_names: names.iter().map(|n| (*n).to_owned()).collect(),
        ..HuntSettings::default()
    };
    Beat::with(Default::default(), settings, vec![])
}

fn run(b: &mut Beat, points: Vec<Place>) {
    b.hunt.set_route(Some(Arc::new(Route {
        name: "Passing".into(),
        kind: RouteKind::Once,
        points: points.into_iter().map(Waypoint::Walk).collect(),
    })));
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoute, true).expect("allowed");
}

fn uses_of(b: &Beat, id: u32) -> usize {
    b.commands()
        .iter()
        .filter(|c| matches!(c, Command::Use(x) if *x == id))
        .count()
}

/// The walk past a Crystal 2 m off its way stops, the Crystal is used once, and the route goes
/// on to its end.
#[test]
fn a_route_uses_a_listed_object_it_passes_once_and_goes_on() {
    let end = Beat::off(40.0, 0.0);
    let mut b = beat(&["crystal"]);
    b.listed
        .push((CRYSTAL, "Crystal".into(), Beat::off(20.0, 2.0)));
    run(&mut b, vec![Beat::off(5.0, 0.0), end]);
    assert!(
        b.run_until(60.0, |b| b.hunt.route_finished()),
        "{:?}",
        b.log()
    );
    assert_eq!(b.used, [CRYSTAL], "{:?}", b.log());
    assert_eq!(uses_of(&b, CRYSTAL), 1);
    assert!(b.here().across(&end) < 3.0, "went on to the end");
    assert!(
        b.log()
            .iter()
            .any(|l| l.contains("Using the Crystal along the route.")),
        "{:?}",
        b.log()
    );
}

/// With no names, the default, nothing is used; a name not listed is left alone.
#[test]
fn nothing_is_used_with_the_list_empty_or_naming_something_else() {
    for names in [&[][..], &["Switch"][..]] {
        let mut b = beat(names);
        b.listed
            .push((CRYSTAL, "Crystal".into(), Beat::off(20.0, 1.0)));
        run(&mut b, vec![Beat::off(5.0, 0.0), Beat::off(40.0, 0.0)]);
        assert!(b.run_until(60.0, |b| b.hunt.route_finished()));
        assert!(b.used.is_empty(), "{names:?}");
    }
}

/// Out of the 5 yards' reach (4.57 m) to the side, a Crystal is passed by; a longer reach
/// takes it.
#[test]
fn an_object_out_of_reach_is_passed_and_a_longer_reach_takes_it() {
    for (reach, used) in [(5.0, false), (8.0, true)] {
        let mut b = beat(&["Crystal"]);
        let mut s = b.hunt.settings();
        s.use_reach = reach;
        b.hunt.set_settings(s);
        b.listed
            .push((CRYSTAL, "Crystal".into(), Beat::off(20.0, 6.0)));
        run(&mut b, vec![Beat::off(5.0, 0.0), Beat::off(40.0, 0.0)]);
        assert!(b.run_until(60.0, |b| b.hunt.route_finished()));
        assert_eq!(!b.used.is_empty(), used, "reach {reach} yd: {:?}", b.log());
    }
}

/// Two listed objects on the way are each used once, in the order the walk comes to them.
#[test]
fn two_objects_on_the_way_are_each_used_once() {
    let mut b = beat(&["Crystal", "Lever"]);
    b.listed
        .push((CRYSTAL, "Crystal".into(), Beat::off(15.0, 1.0)));
    b.listed
        .push((LEVER, "Lever".into(), Beat::off(30.0, -1.0)));
    run(&mut b, vec![Beat::off(5.0, 0.0), Beat::off(45.0, 0.0)]);
    assert!(b.run_until(80.0, |b| b.hunt.route_finished()));
    assert_eq!(b.used, [CRYSTAL, LEVER], "{:?}", b.log());
}

fn indoors(x: f32, y: f32) -> Place {
    Place {
        cell: 0xA9B4_0150,
        x,
        y,
        z: 0.0,
    }
}

/// In a dungeon, a Crystal within reach behind a wall is not used (the server would walk the
/// character into the wall), and one in sight is.
#[test]
fn in_a_dungeon_one_behind_a_wall_is_passed_by() {
    for walled in [true, false] {
        let used = dungeon_walk(walled);
        let want: &[u32] = if walled { &[LEVER] } else { &[CRYSTAL, LEVER] };
        assert_eq!(used, want, "walled {walled}");
    }
}

/// The listed objects used on a dungeon walk past a Crystal 3.5 m off the way, with a wall
/// between or not, and another in sight further on.
fn dungeon_walk(walled: bool) -> Vec<u32> {
    let mut b = beat(&["Crystal"]);
    b.hunt.learn_block(
        0xA9B4,
        Some(Landblock {
            dungeon: true,
            flat: false,
            cells: vec![indoors(10.0, 10.0)],
        }),
    );
    b.stand(indoors(10.0, 10.0));
    // A wall along y 12 from x 15 to 25; the walk goes along y 10.
    if walled {
        b.walls.push((indoors(15.0, 12.0), indoors(25.0, 12.0)));
    }
    b.listed
        .push((CRYSTAL, "Crystal".into(), indoors(20.0, 13.5)));
    b.listed
        .push((LEVER, "Crystal".into(), indoors(35.0, 11.0)));
    run(&mut b, vec![indoors(12.0, 10.0), indoors(45.0, 10.0)]);
    assert!(
        b.run_until(80.0, |b| b.hunt.route_finished()),
        "{:?}",
        b.log()
    );
    b.used
}
