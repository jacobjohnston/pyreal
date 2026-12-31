//! Hunting a route, an area and a dungeon's rooms, over the scripted beat.

use std::sync::Arc;
use std::time::Duration;

use pyreal_plugin_api::{AutoDomain, BotFeature, BotRule, DomainRule};

use crate::away::AwaySettings;
use crate::combat::CombatSettings;
use crate::hunt::{
    Area, Coverage, Fence, HuntSettings, Landblock, RoomSpot, Rooms, Route, RouteKind, Walked,
    Waypoint,
};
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
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoute, true).expect("allowed");
}

fn struck(b: &Beat) -> Vec<u32> {
    b.fight.struck()
}

/// A route's line that pauses or stops automation is sent once: the route goes on after it.
#[test]
fn a_line_that_stops_automation_is_not_sent_again_when_it_goes_on() {
    let route = Arc::new(Route {
        name: "Stops".into(),
        kind: RouteKind::Circular,
        points: vec![
            Waypoint::Walk(Beat::off(5.0, 0.0)),
            Waypoint::Chat("/ra stop".into()),
            Waypoint::Walk(Beat::off(30.0, 0.0)),
        ],
    });
    for stop in [false, true] {
        let mut b = Beat::new(vec![]);
        route_on(&mut b, Arc::clone(&route));
        // The line runs before its answer comes, so the stop does too.
        loop {
            b.after(0.1);
            if b.commands()
                .iter()
                .any(|c| matches!(c, Command::BotLine(_)))
            {
                break;
            }
            b.serve();
        }
        if stop {
            b.fight.engine.stop_all(&mut b.fight.world);
        } else {
            b.fight.engine.pause(&mut b.fight.world);
        }
        b.run_for(3.0);
        b.fight.engine.resume();
        b.switch(BotFeature::CombatRoute, true).expect("allowed");
        assert!(
            b.run_until(20.0, |b| b.here().across(&Beat::off(30.0, 0.0)) <= 3.0),
            "{:?}",
            b.log()
        );
        assert_eq!(b.commanded.len(), 1, "stop: {stop}");
    }
}

/// A patrol laid anew round a shut door: the walk to the point behind it stops at once, as a
/// route's walk never gives up by itself. One laid anew with the same point next walks on.
#[test]
fn a_new_route_lets_the_walk_to_the_old_ones_point_go() {
    let once = |to: Place| {
        Arc::new(Route {
            name: "Laid".into(),
            kind: RouteKind::Once,
            points: vec![Waypoint::Walk(to), Waypoint::Walk(Beat::off(0.0, -60.0))],
        })
    };
    let mut b = Beat::new(vec![]);
    let (behind, round) = (Beat::off(60.0, 0.0), Beat::off(-60.0, 0.0));
    b.hunt.set_route(Some(once(behind)));
    b.hunt.set_next(Some(0));
    route_on(&mut b, once(behind));
    b.run_for(2.0);
    let again = Arc::new(Route {
        name: "Laid again".into(),
        ..(*once(behind)).clone()
    });
    b.hunt.install_route(again);
    b.hunt.set_next(Some(0));
    b.run_for(1.0);
    assert_eq!(b.walks().len(), 1, "the same point next: the walk goes on");
    b.hunt.install_route(once(round));
    b.hunt.set_next(Some(0));
    b.run_for(1.0);
    let walks = b.walks();
    assert_eq!(walks.len(), 2, "{walks:?}");
    assert!(walks[1].distance(&round) < 0.5, "{walks:?}");
}

/// A route laid again with the same points is taken as the very route handed in, the walk
/// going on where it was; other points start it over.
#[test]
fn a_route_laid_again_with_the_same_points_is_the_one_handed_in() {
    let b = Beat::new(vec![]);
    let r = square(RouteKind::Circular);
    b.hunt.set_route(Some(Arc::clone(&r)));
    b.hunt.set_next(Some(2));
    let again = Arc::new((*r).clone());
    b.hunt.set_route(Some(Arc::clone(&again)));
    let held = b.hunt.route().expect("a route");
    assert!(Arc::ptr_eq(&held, &r), "set_route keeps the old one");
    b.hunt.install_route(Arc::clone(&again));
    let held = b.hunt.route().expect("a route");
    assert!(Arc::ptr_eq(&held, &again));
    assert_eq!(b.hunt.next_point(), Some(2), "the walk goes on");
    let other = square(RouteKind::Linear);
    b.hunt.install_route(Arc::clone(&other));
    assert!(Arc::ptr_eq(&b.hunt.route().expect("a route"), &other));
    assert_eq!(b.hunt.next_point(), None, "another route starts over");
}

/// `/vt reverseroute` turns the route round from the point walked to, and the same route given
/// again keeps the way it is walked.
#[test]
fn a_route_turned_round_goes_back_from_the_point_it_had_come_to() {
    let mut b = Beat::new(vec![]);
    let places = [20.0, 40.0, 60.0].map(|n| Beat::off(n, 0.0));
    let route = Arc::new(Route {
        name: "Out".into(),
        kind: RouteKind::Once,
        points: places.iter().map(|p| Waypoint::Walk(*p)).collect(),
    });
    assert!(!b.hunt.reverse(true), "no route yet");
    b.hunt.set_route(Some(Arc::clone(&route)));
    b.hunt.set_next(Some(1));
    route_on(&mut b, Arc::clone(&route));
    b.run_for(1.0);
    assert!(b.hunt.reverse(true) && b.hunt.reversed());
    assert_eq!(b.hunt.next_point(), Some(1), "the same step of the file");
    b.hunt.set_route(Some(Arc::clone(&route)));
    assert!(b.hunt.reversed(), "a setting changed keeps the way round");
    assert!(
        b.run_until(60.0, |b| b.hunt.route_finished()),
        "{:?}",
        b.log()
    );
    let walks = b.walks();
    assert!(
        walks.last().expect("walks").distance(&places[0]) < 0.5,
        "{walks:?}"
    );
    b.hunt.restart();
    assert_eq!(
        b.hunt.next_point(),
        Some(2),
        "its first step now is the file's last"
    );
    b.hunt.load_route(route);
    assert!(!b.hunt.reversed(), "a route loaded is its own way round");
}

#[test]
fn a_circular_route_is_followed_point_by_point_from_the_nearest_and_starts_over() {
    let mut b = Beat::new(vec![]);
    let r = square(RouteKind::Circular);
    route_on(&mut b, Arc::clone(&r));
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
fn a_doorway_point_is_walked_to_tight_and_within_a_metre() {
    let mut b = Beat::new(vec![]);
    let door = Beat::off(10.0, 0.0);
    let r = Arc::new(Route {
        name: "the dungeon patrol".into(),
        kind: RouteKind::Circular,
        points: vec![
            Waypoint::Doorway(door),
            Waypoint::Walk(Beat::off(10.0, 20.0)),
        ],
    });
    route_on(&mut b, r);
    b.run_for(30.0);
    let legs: Vec<_> = b
        .commands()
        .into_iter()
        .filter_map(|c| match c {
            Command::Leg(l) => Some(l),
            _ => None,
        })
        .collect();
    let to_door = legs
        .iter()
        .find(|l| l.to.distance(&door) < 0.01)
        .expect("a leg to the doorway point");
    assert!(to_door.tight);
    assert!(to_door.within <= 1.0, "{}", to_door.within);
    assert!(legs.iter().any(|l| !l.tight), "the walk point is not tight");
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

/// `/vt reverseroute`: the route goes back the way it came from the point it was walking to, its
/// points still told by their places in the file; and `/ra nav restart` begins a finished one again.
#[test]
fn a_route_turned_round_goes_back_the_way_it_came_and_restarts_from_its_other_end() {
    let mut b = Beat::new(vec![]);
    assert!(!b.hunt.reverse(true), "no route");
    let r = square(RouteKind::Once);
    route_on(&mut b, Arc::clone(&r));
    b.hunt.set_next(Some(2));
    b.run_for(0.5);
    assert!(b.hunt.reverse(true) && b.hunt.reversed());
    assert_eq!(b.hunt.next_point(), Some(2), "the same point goes first");
    b.run_for(120.0);
    let order = visited(&b.walks(), &places(&r));
    assert_eq!(order, [2, 1, 0], "{order:?}");
    assert!(b.hunt.route_finished());
    let walks = b.walks().len();
    b.hunt.restart();
    b.run_for(120.0);
    let again = visited(&b.walks()[walks..], &places(&r));
    assert_eq!(again, [3, 2, 1, 0], "{again:?}");
    // Asked for the way it already goes, nothing changes; and back to the file's order.
    assert!(b.hunt.reverse(true) && b.hunt.reversed());
    assert!(b.hunt.reverse(false) && !b.hunt.reversed());
    assert_eq!(b.hunt.route(), Some(r));
}

#[test]
fn the_point_walked_to_next_can_be_chosen_and_given_back_to_the_nearest() {
    let mut b = Beat::new(vec![]);
    let r = square(RouteKind::Circular);
    route_on(&mut b, Arc::clone(&r));
    // Go Here Next before the first walk: the route begins at the third corner.
    b.hunt.set_next(Some(2));
    b.run_for(60.0);
    let order = visited(&b.walks(), &places(&r));
    assert_eq!(order[..2], [2, 3], "{order:?}");
    // Out of the route, it is left to the route's own start.
    b.hunt.set_next(Some(99));
    assert_eq!(b.hunt.next_point(), None);
    // Back to the nearest: standing nearest the second corner, that is where it goes on.
    b.stand(Beat::off(20.0, 30.0));
    b.hunt.set_next(None);
    let walks = b.walks().len();
    b.run_for(30.0);
    let after = visited(&b.walks()[walks..], &places(&r));
    assert_eq!(after.first(), Some(&1), "{after:?}");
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
                spot: None,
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
fn a_route_says_its_line_jumps_and_recalls_at_its_points() {
    let home = Place {
        cell: 0xA8B2_0021,
        x: 84.0,
        y: 7.0,
        z: 94.0,
    };
    let route = Arc::new(Route {
        name: "Points".into(),
        kind: RouteKind::Once,
        points: vec![
            Waypoint::Walk(Beat::off(10.0, 0.0)),
            Waypoint::Chat("Hello there".into()),
            Waypoint::Chat("/vt nav load Somewhere".into()),
            Waypoint::Jump {
                at: None,
                heading: 90.0,
                hold: 0.4,
                walk: false,
            },
            Waypoint::Recall {
                spell: 1635,
                at: None,
            },
            Waypoint::Walk(home.offset(10.0, 0.0)),
        ],
    });
    let mut b = Beat::new(vec![]);
    b.recalls.push((1635, home));
    // In the magic stance already, a caster in hand. The harness holds no wand to take the
    // stance up with again, so nothing is to put it away while idle.
    b.fight.character.caster = Some(0x5000_5001);
    b.fight.character.stance = crate::character::Stance::Magic;
    let mut fighting = b.fight.handle.settings();
    fighting.peace_when_idle = false;
    b.fight.handle.set_settings(fighting);
    route_on(&mut b, route);
    assert!(
        b.run_until(90.0, |b| b.here().across(&home.offset(10.0, 0.0)) <= 3.0),
        "{:?}",
        b.log()
    );
    assert_eq!(b.said, ["Hello there"], "a bot's command is not said");
    assert!(b
        .commands()
        .contains(&Command::BotLine("/vt nav load Somewhere".into())));
    assert!(b.commands().contains(&Command::Jump {
        heading: Some(90.0),
        hold: 0.4,
        walk: false
    }));
    assert!(b.commands().contains(&Command::Cast {
        spell: 1635,
        target: None
    }));
    assert!(
        b.log().iter().any(|l| l.contains("Recalled at point 5.")),
        "{:?}",
        b.log()
    );
}

#[test]
fn a_jump_point_is_walked_to_closely_before_the_jump() {
    // The jump stands 2.5 m past the point before it: nearer than an ordinary point is reached.
    let (a, ledge) = (Beat::off(10.0, 0.0), Beat::off(12.5, 0.0));
    let route = Arc::new(Route {
        name: "Ledge".into(),
        kind: RouteKind::Once,
        points: vec![
            Waypoint::Walk(a),
            Waypoint::Jump {
                at: Some(ledge),
                heading: 90.0,
                hold: 0.4,
                walk: false,
            },
        ],
    });
    let jump = Command::Jump {
        heading: Some(90.0),
        hold: 0.4,
        walk: false,
    };
    let mut b = Beat::new(vec![]);
    b.stand(a);
    route_on(&mut b, route);
    assert!(
        b.run_until(30.0, |b| b.commands().contains(&jump)),
        "{:?}",
        b.log()
    );
    assert!(
        b.here().across(&ledge) <= 1.0,
        "jumped {} m short",
        b.here().across(&ledge)
    );
    assert_eq!(visited(&b.walks(), &[ledge]), [0], "walked to the jump");
}

#[test]
fn a_jump_is_never_made_from_short_of_its_point() {
    // The walk to the ledge ends 3 m short, inside the reach a walk point would count.
    let (a, ledge) = (Beat::off(5.0, 0.0), Beat::off(12.5, 0.0));
    let route = Arc::new(Route {
        name: "Ledge".into(),
        kind: RouteKind::Once,
        points: vec![
            Waypoint::Walk(a),
            Waypoint::Jump {
                at: Some(ledge),
                heading: 90.0,
                hold: 0.4,
                walk: false,
            },
        ],
    });
    let mut b = Beat::new(vec![]);
    b.stand(a);
    b.short.push((ledge, 3.0));
    route_on(&mut b, route);
    b.run_for(30.0);
    assert!(
        !b.commands()
            .iter()
            .any(|c| matches!(c, Command::Jump { .. })),
        "jumped {} m short: {:?}",
        b.here().across(&ledge),
        b.log()
    );
}

#[test]
fn a_route_walked_once_starts_with_its_opening_steps_wherever_the_character_stands() {
    let home = Place {
        cell: 0xA8B2_0021,
        x: 84.0,
        y: 7.0,
        z: 94.0,
    };
    let (p, q) = (home.offset(10.0, 0.0), home.offset(40.0, 0.0));
    let route = Arc::new(Route {
        name: "Town run".into(),
        kind: RouteKind::Once,
        points: vec![
            Waypoint::Chat("Off to town".into()),
            Waypoint::Recall {
                spell: 1635,
                at: None,
            },
            Waypoint::Walk(p),
            Waypoint::Walk(q),
        ],
    });
    let mut b = Beat::new(vec![]);
    b.recalls.push((1635, home));
    b.fight.character.caster = Some(0x5000_5001);
    b.fight.character.stance = crate::character::Stance::Magic;
    // Standing by the last point, as when the route was walked before.
    b.stand(q);
    route_on(&mut b, route);
    assert!(
        b.run_until(90.0, |b| b
            .log()
            .iter()
            .any(|l| l.contains("Came to the end of Town run."))),
        "{:?}",
        b.log()
    );
    assert_eq!(b.said, ["Off to town"], "{:?}", b.log());
    assert!(
        b.commands().contains(&Command::Cast {
            spell: 1635,
            target: None
        }),
        "{:?}",
        b.log()
    );
    assert_eq!(visited(&b.walks(), &[p, q]), [0, 1]);
}

#[test]
fn a_route_that_goes_on_starts_at_the_nearest_point_to_walk_to_never_at_a_step() {
    for kind in [RouteKind::Circular, RouteKind::Linear] {
        let (far, near) = (Beat::off(30.0, 0.0), Beat::off(15.0, 0.0));
        let here = Beat::off(0.0, 0.0);
        let route = Arc::new(Route {
            name: "Steps".into(),
            kind,
            points: vec![
                Waypoint::Walk(far),
                Waypoint::Jump {
                    at: Some(here),
                    heading: 90.0,
                    hold: 0.4,
                    walk: false,
                },
                Waypoint::Portal {
                    at: here,
                    name: "Portal to the Hills".into(),
                    spot: None,
                },
                Waypoint::Walk(near),
            ],
        });
        let mut b = Beat::new(vec![]);
        route_on(&mut b, route);
        b.run_for(2.0);
        assert!(
            b.log()
                .iter()
                .any(|l| l.contains("Following Steps from point 4 of 4.")),
            "{kind:?}: {:?}",
            b.log()
        );
    }
}

#[test]
fn a_route_joins_again_at_its_nearest_point_and_a_route_walked_once_skips_no_step() {
    // RynthAi's RepickNearestWaypoint: a loop or a linear route looks over all of its plain
    // points, a route walked once only from the point it is on up to its next step.
    use crate::hunt::following::pick_nearest;
    let walk = |x: f32| Waypoint::Walk(Beat::off(x, 0.0));
    let route = Route {
        name: "Line".into(),
        kind: RouteKind::Circular,
        points: vec![
            walk(0.0),
            walk(20.0),
            walk(40.0),
            walk(60.0),
            Waypoint::Pause(Duration::from_secs(5)),
            walk(100.0),
        ],
    };
    let pick = |r: &Route, cur: usize, x: f32, y: f32| {
        pick_nearest(r, Some(cur), false, &Beat::off(x, y)).map(|(i, _)| i)
    };
    // Going to point 2 (20 m), taken off to beside point 4 (60 m): on from there.
    assert_eq!(pick(&route, 1, 61.0, 5.0), Some(3));
    // A loop goes on from its nearest point, wherever that is.
    assert_eq!(pick(&route, 1, 100.0, 5.0), Some(5));
    // Walked once, the pause is not skipped.
    let once = Route {
        kind: RouteKind::Once,
        ..route.clone()
    };
    assert_eq!(pick(&once, 1, 100.0, 5.0), Some(3));
    // A linear route looks over the whole route, as RynthAi's does: the pause is no bound.
    let linear = Route {
        kind: RouteKind::Linear,
        ..route.clone()
    };
    assert_eq!(pick(&linear, 1, 100.0, 5.0), Some(5));
    // Already past the nearest point toward the next: on to the next.
    assert_eq!(pick(&route, 1, 47.0, 0.0), Some(3));
    // Nearer the point it was going to: that one.
    assert_eq!(pick(&route, 1, 15.0, 5.0), Some(1));
    // Going to the pause itself: kept.
    assert_eq!(pick(&route, 4, 0.0, 0.0), None);
}

#[test]
fn a_route_started_with_resume_nearest_off_starts_at_its_first_point() {
    use crate::hunt::following::first_point;
    let r = square(RouteKind::Circular);
    let here = Beat::off(-15.0, 36.0);
    assert_eq!(first_point(&r, Some(&here), true), 2);
    assert_eq!(first_point(&r, Some(&here), false), 0);
    let once = square(RouteKind::Once);
    assert_eq!(first_point(&once, Some(&here), true), 0);
}

#[test]
fn turned_on_again_the_route_goes_on_from_its_nearest_point() {
    // RynthAi's macro start: the route picks its nearest point again, not the one it was
    // walking to when it was stopped; with Resume Nearest off it keeps that one.
    for (resume, first) in [(true, 3), (false, 1)] {
        let settings = HuntSettings {
            resume_nearest: resume,
            ..HuntSettings::default()
        };
        let mut b = Beat::with(crate::sample_combat::settings(), settings, vec![]);
        let r = square(RouteKind::Circular);
        b.stand(Beat::off(20.0, 30.0));
        route_on(&mut b, Arc::clone(&r));
        b.run(2);
        b.hunt.set_next(Some(1));
        b.run(2);
        b.switch(BotFeature::CombatRoute, false).expect("allowed");
        b.run(2);
        b.stand(Beat::off(-19.0, 5.0));
        b.switch(BotFeature::CombatRoute, true).expect("allowed");
        b.run(2);
        assert_eq!(b.hunt.next_point(), Some(first), "resume nearest {resume}");
    }
}

#[test]
fn the_point_after_the_nearest_is_taken_when_already_walked_past_it() {
    use crate::hunt::following::passed_toward;
    let r = square(RouteKind::Circular);
    // Just past the first corner on the way to the second.
    assert_eq!(passed_toward(&r, 0, false, &Beat::off(20.5, 3.0)), Some(1));
    // Short of it on the way in.
    assert_eq!(passed_toward(&r, 0, false, &Beat::off(17.0, 0.5)), None);
    // A linear route at its far end has no leg ahead the way it goes.
    let linear = square(RouteKind::Linear);
    assert_eq!(
        passed_toward(&linear, 3, false, &Beat::off(-20.0, -3.0)),
        None
    );
    assert_eq!(
        passed_toward(&linear, 3, true, &Beat::off(-17.0, 0.5)),
        Some(2)
    );
}

#[test]
fn the_route_in_sight_is_tried_cheapest_first_on_the_legs_into_the_point_and_out_of_it() {
    use crate::hunt::following::in_sight_spots;
    let walk = |x: f32, y: f32| Waypoint::Walk(Beat::off(x, y));
    let route = Route {
        name: "Hall".into(),
        kind: RouteKind::Circular,
        points: vec![
            walk(0.0, 0.0),
            walk(12.0, 0.0),
            walk(24.0, 0.0),
            walk(36.0, 0.0),
            walk(36.0, 30.0),
            walk(0.0, 30.0),
        ],
    };
    // Heading for point 3 (24 m), standing 5 m off the leg into it.
    let spots = in_sight_spots(&route, 2, false, &Beat::off(18.0, 5.0));
    assert!(!spots.is_empty());
    assert!(spots.windows(2).all(|w| w[0].cost <= w[1].cost));
    // The point itself is never one: its walk is the one that failed.
    assert!(spots
        .iter()
        .all(|s| s.spot.across(&Beat::off(24.0, 0.0)) > 0.01 || s.over > 0));
    // The cheapest is on the leg into it, between the character and the point: a spot nearer
    // the point costs less of the route walked again.
    let best = spots[0];
    assert_eq!((best.from, best.rejoin, best.over), (1, 2, 0));
    assert!(best.spot.across(&Beat::off(21.0, 0.0)) < 0.5, "{best:?}");
    // Spots ahead pass over the point and rejoin after it.
    assert!(spots
        .iter()
        .any(|s| s.over == 1 && s.from == 2 && s.rejoin == 3));
    // Never round the whole loop: no leg out of the point it heads for counts back past it.
    assert!(spots.iter().all(|s| s.from != s.rejoin));
}

#[test]
fn a_route_whose_points_are_all_here_stands_and_counts_no_laps() {
    let mut b = Beat::new(vec![]);
    let r = Arc::new(Route {
        name: "Camp".into(),
        kind: RouteKind::Circular,
        points: vec![Waypoint::Walk(Beat::off(0.5, 0.0))],
    });
    route_on(&mut b, r);
    b.run_for(30.0);
    assert!(b.hunt.progress().rounds <= 1, "{:?}", b.hunt.progress());
    assert!(
        b.log()
            .iter()
            .any(|l| l.contains("All of Camp's points are where you stand")),
        "{:?}",
        b.log()
    );
}

#[test]
fn points_already_within_reach_are_passed_over_in_one_go() {
    // RynthAi's dense-waypoint skip: in one tick, up to the first point to move toward.
    let mut b = Beat::new(vec![]);
    let r = Arc::new(Route {
        name: "Dense".into(),
        kind: RouteKind::Once,
        points: vec![
            Waypoint::Walk(Beat::off(0.2, 0.0)),
            Waypoint::Walk(Beat::off(0.4, 0.0)),
            Waypoint::Walk(Beat::off(0.6, 0.0)),
            Waypoint::Walk(Beat::off(30.0, 0.0)),
        ],
    });
    route_on(&mut b, Arc::clone(&r));
    b.run(1);
    assert_eq!(b.hunt.next_point(), Some(3));
}

#[test]
fn a_teleport_the_route_did_not_make_stands_it_a_moment_and_its_next_leg_turns_first() {
    // RynthAi's global teleport detection: a jump of over 50 m between two ticks, outside the
    // route's own portal and recall points, stands it for the post-portal delay.
    let mut b = Beat::new(vec![]);
    let far = Beat::off(200.0, 0.0);
    let r = Arc::new(Route {
        name: "Away".into(),
        kind: RouteKind::Once,
        points: vec![
            Waypoint::Pause(Duration::from_secs(1)),
            Waypoint::Walk(Beat::off(230.0, 0.0)),
        ],
    });
    route_on(&mut b, r);
    b.run(3);
    b.stand(far);
    b.run(30);
    let legs = |b: &Beat| -> Vec<crate::command::Leg> {
        b.commands()
            .into_iter()
            .filter_map(|c| match c {
                Command::Leg(l) => Some(*l),
                _ => None,
            })
            .collect()
    };
    assert!(legs(&b).is_empty(), "it stood after the teleport");
    b.run_for(3.0);
    let after = legs(&b);
    assert!(!after.is_empty(), "it walked on after the stand");
    assert!(
        after[0].turn_first,
        "the first leg after turns in place first"
    );
    assert!(after.iter().skip(1).all(|l| !l.turn_first));
}

/// Hunting a route waits while Follow has someone to follow, and goes on after it, as RynthAi's
/// Follow goes over the route loaded.
#[test]
fn a_route_waits_while_someone_is_followed() {
    use crate::follow::{follow_and_assist, FollowSettings};
    let mut b = Beat::new(vec![]);
    for a in follow_and_assist::<Command>(FollowSettings::default()) {
        b.fight.engine.add(a);
    }
    route_on(&mut b, square(RouteKind::Circular));
    let sent = |b: &Beat| b.commands().len();
    let set = |b: &mut Beat, leader: &str| {
        b.fight
            .engine
            .set_option(BotFeature::Follow, "leader", leader)
            .expect("a setting");
    };
    b.switch(BotFeature::Follow, true).expect("allowed");
    b.run_for(20.0);
    let walked = sent(&b);
    assert!(walked > 1, "no one to follow: the route is walked");
    set(&mut b, "Hamar");
    b.run_for(30.0);
    assert_eq!(sent(&b), walked, "someone is followed: the route waits");
    b.switch(BotFeature::Follow, false).expect("allowed");
    b.run_for(20.0);
    assert!(sent(&b) > walked, "and goes on");
}

#[test]
fn a_follow_route_follows_its_character_within_the_arrive_distance() {
    // RynthAi's follow-type route file: FollowTarget on the character it names.
    let leader = |id: u32| {
        Arc::new(Route {
            name: "Leader".into(),
            kind: RouteKind::Follow,
            points: vec![Waypoint::Follow {
                name: "Leader".into(),
                id,
            }],
        })
    };
    let follows = |id: u32| {
        let mut b = Beat::new(vec![]);
        route_on(&mut b, leader(id));
        b.run(3);
        b.commands()
            .into_iter()
            .filter_map(|c| match c {
                Command::Follow { object, range } => Some((object, range)),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let arrive = HuntSettings::default().arrive;
    assert_eq!(follows(77).first(), Some(&(77, arrive)));
    // No one by that name in view and no id to go by: it stands.
    assert!(follows(0).is_empty());
    // By name, whoever they are to the player; before the id, which may be of another session.
    let mut b = Beat::new(vec![]);
    b.fight.world.obs.people = vec![("Someone".into(), 5), ("leader".into(), 78)];
    route_on(&mut b, leader(77));
    b.run(3);
    assert!(b.commands().contains(&Command::Follow {
        object: 78,
        range: arrive
    }));
}

#[test]
fn a_shut_door_with_no_lever_is_tried_with_each_key_carried_until_one_fits() {
    let beyond = Beat::off(20.0, 0.0);
    let mut b = through_a_door(false, None);
    b.keys = vec![
        (0x5000_4001, "Bronze Key".into(), 0x7200_0099),
        (0x5000_4002, "Iron Key".into(), 0x7200_0001),
    ];
    assert!(
        b.run_until(60.0, |b| b.here().across(&beyond) <= 3.0),
        "{:?}",
        b.log()
    );
    let tried: Vec<u32> = b
        .commands()
        .iter()
        .filter_map(|c| match c {
            Command::UseOn { item, target } if *target == 0x7200_0001 => Some(*item),
            _ => None,
        })
        .collect();
    assert_eq!(tried, [0x5000_4001, 0x5000_4002], "each key once, in turn");
}

/// The walk to a point no walk gets to ends as near as it can: made again and again from there, it
/// is made less and less often, up to one in five seconds, and the log says once that it goes on.
#[test]
fn a_point_no_walk_gets_to_is_tried_at_a_rest_and_said_once() {
    let mut b = Beat::new(vec![]);
    let point = Beat::off(0.0, 40.0);
    b.short.push((point, 8.0));
    let r = Arc::new(Route {
        name: "the ledge".into(),
        kind: RouteKind::Circular,
        points: vec![Waypoint::Walk(point)],
    });
    route_on(&mut b, r);
    b.run_for(120.0);
    let walks = b
        .log()
        .iter()
        .filter(|l| l.contains("walking to point 1 of 1."))
        .count();
    assert!((20..=45).contains(&walks), "{walks} walks in two minutes");
    let said = b
        .log()
        .iter()
        .filter(|l| l.contains("No path to point 1 of 1 from the current location"))
        .count();
    assert_eq!(said, 1, "{:?}", b.log());
}

/// RynthAi never passes a point it walks to over: the walk there gets itself unstuck for as long
/// as it takes, and nothing is told to the client as passed over.
#[test]
fn a_point_that_cant_be_reached_is_never_passed_over() {
    let mut b = Beat::new(vec![]);
    let r = square(RouteKind::Circular);
    // The second corner stands where no walk gets in.
    b.stuck.push((Beat::off(20.0, 40.0), 6.0));
    route_on(&mut b, Arc::clone(&r));
    b.run_for(240.0);
    let order = visited(&b.walks(), &places(&r));
    assert_eq!(order.last(), Some(&1), "still walking to it: {order:?}");
    assert!(
        !order.windows(2).any(|w| w == [1, 2]),
        "went on past it: {order:?}"
    );
    assert!(
        !b.log().iter().any(|l| l.contains("could not be reached")),
        "{:?}",
        b.log()
    );
    assert!(b.hunt.take_given_up().is_empty());
}

#[test]
fn a_patrol_laid_with_doorway_points_is_walked_from_the_point_it_starts_at() {
    // RynthAi's patrol picks its own first point and the walk starts there, not at the nearest.
    let mut b = Beat::new(vec![]);
    let points = [
        Beat::off(20.0, 0.0),
        Beat::off(20.0, 40.0),
        Beat::off(-20.0, 40.0),
        Beat::off(-20.0, 0.0),
    ];
    let r = Arc::new(Route {
        name: "Dungeon patrol".into(),
        kind: RouteKind::Circular,
        points: vec![
            Waypoint::Doorway(points[0]),
            Waypoint::Walk(points[1]),
            Waypoint::Doorway(points[2]),
            Waypoint::Walk(points[3]),
        ],
    });
    b.hunt.set_route(Some(Arc::clone(&r)));
    b.hunt.set_next(Some(2));
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoute, true).expect("allowed");
    b.run_for(200.0);
    let order = visited(&b.walks(), &points);
    assert!(order.len() >= 5, "{order:?}");
    assert_eq!(order[..5], [2, 3, 0, 1, 2], "{order:?}");
    assert!(
        !b.log().iter().any(|l| l.contains("from point 1 of 4")),
        "{:?}",
        b.log()
    );
}

#[test]
fn roaming_stays_inside_its_radius_and_auto_combat_fights_what_comes_in_its_range() {
    let inside = Beat::at(0x8000_0001, "Drudge Skulker", Beat::off(12.0, 8.0));
    // Just past the area's edge, within reach of a fight from inside.
    let outside = Beat::at(0x8000_0002, "Drudge Skulker", Beat::off(46.0, 0.0));
    let mut b = Beat::with(
        CombatSettings {
            range: 25.0,
            ..crate::sample_combat::settings()
        },
        HuntSettings::default(),
        vec![inside, outside],
    );
    b.hunt.set_area(Area {
        centre: Some(HERE),
        radius: 40.0,
    });
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    b.run_for(900.0);
    assert!(struck(&b).contains(&0x8000_0001));
    // As RynthAi's Hunt Radius: the area leashes the hunt's walks, not Auto-Combat, which
    // fights the one outside once a roam brings it within range.
    assert!(
        struck(&b).contains(&0x8000_0002),
        "the one outside was fought once in range"
    );
    let far = b
        .walks()
        .iter()
        .map(|p| p.across(&HERE))
        .fold(0.0_f32, f32::max);
    assert!(far <= 40.0, "the hunt walked {far} metres from the middle");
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

/// An outdoor hunt over `monsters` within 60 m of [`HERE`], choosing by `pick`.
fn hunt_by(pick: crate::hunt::HuntPick, monsters: Vec<crate::combat::Monster>) -> Beat {
    let b = Beat::with(
        crate::sample_combat::settings(),
        HuntSettings {
            pick,
            ..HuntSettings::default()
        },
        monsters,
    );
    b.hunt.set_area(Area {
        centre: Some(HERE),
        radius: 60.0,
    });
    b
}

#[test]
fn an_outdoor_hunt_walks_to_the_nearest_monster_it_sees_beyond_auto_combats_reach() {
    let near = Beat::at(0x8000_0011, "Drudge Skulker", Beat::off(-35.0, 0.0));
    let far = Beat::at(0x8000_0012, "Drudge Skulker", Beat::off(45.0, 0.0));
    let mut b = hunt_by(crate::hunt::HuntPick::Nearest, vec![near, far]);
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    assert!(
        b.run_until(120.0, |b| b.fight.hp(0x8000_0011) <= 0),
        "{:?}",
        b.log()
    );
    assert!(b
        .log()
        .iter()
        .any(|l| l.contains("Hunting an area: walking to the Drudge Skulker")));
    let first = b.walks()[0];
    assert!(
        first.across(&Beat::off(-35.0, 0.0)) < 1.0,
        "the first walk is to the nearer: {first:?}"
    );
    assert!(
        b.run_until(240.0, |b| b.fight.hp(0x8000_0012) <= 0),
        "then the other: {:?}",
        b.log()
    );
}

#[test]
fn an_outdoor_hunt_leaves_a_monster_beside_a_portal_unless_it_is_selected() {
    let by_portal = Beat::at(0x8000_0011, "Drudge Skulker", Beat::off(-35.0, 0.0));
    let farther = Beat::at(0x8000_0012, "Drudge Skulker", Beat::off(45.0, 0.0));
    let mut b = hunt_by(crate::hunt::HuntPick::Nearest, vec![by_portal, farther]);
    b.portals.push(crate::sample_hunt::Portal {
        id: 0x7000_0001,
        name: "Portal to Holtburg".into(),
        at: Beat::off(-28.0, 0.0),
        to: Beat::off(500.0, 500.0),
    });
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    assert!(
        b.run_until(30.0, |b| !b.walks().is_empty()),
        "{:?}",
        b.log()
    );
    let first = b.walks()[0];
    assert!(
        first.across(&Beat::off(45.0, 0.0)) < 1.0,
        "the one away from the portal: {first:?}"
    );
    // Selected, it is walked to.
    let by_portal = Beat::at(0x8000_0011, "Drudge Skulker", Beat::off(-35.0, 0.0));
    let farther = Beat::at(0x8000_0012, "Drudge Skulker", Beat::off(45.0, 0.0));
    let mut b = hunt_by(crate::hunt::HuntPick::Nearest, vec![by_portal, farther]);
    b.portals.push(crate::sample_hunt::Portal {
        id: 0x7000_0001,
        name: "Portal to Holtburg".into(),
        at: Beat::off(-28.0, 0.0),
        to: Beat::off(500.0, 500.0),
    });
    b.fight.field.selected = Some(0x8000_0011);
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    assert!(
        b.run_until(30.0, |b| !b.walks().is_empty()),
        "{:?}",
        b.log()
    );
    let first = b.walks()[0];
    assert!(
        first.across(&Beat::off(-35.0, 0.0)) < 1.0,
        "the selected one: {first:?}"
    );
}

/// The portal is past the 30 metres doors and portals are listed within when the walk is chosen.
#[test]
fn an_outdoor_hunt_knows_a_portal_beside_a_monster_far_off() {
    let by_portal = Beat::at(0x8000_0011, "Drudge Skulker", Beat::off(-50.0, 0.0));
    let farther = Beat::at(0x8000_0012, "Drudge Skulker", Beat::off(55.0, 0.0));
    let mut b = hunt_by(crate::hunt::HuntPick::Nearest, vec![by_portal, farther]);
    b.portals.push(crate::sample_hunt::Portal {
        id: 0x7000_0001,
        name: "Portal to Holtburg".into(),
        at: Beat::off(-45.0, 0.0),
        to: Beat::off(500.0, 500.0),
    });
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    assert!(
        b.run_until(30.0, |b| !b.walks().is_empty()),
        "{:?}",
        b.log()
    );
    let first = b.walks()[0];
    assert!(
        first.across(&Beat::off(55.0, 0.0)) < 1.0,
        "the one away from the portal: {first:?}"
    );
}

#[test]
fn an_outdoor_hunt_by_pack_walks_to_the_biggest_group() {
    let lone = Beat::at(0x8000_0021, "Drudge Skulker", Beat::off(-30.0, 0.0));
    let pack = (0..3)
        .map(|i| {
            #[allow(clippy::cast_precision_loss)]
            let y = i as f32 * 3.0;
            Beat::at(0x8000_0022 + i, "Drudge Skulker", Beat::off(45.0, y))
        })
        .collect::<Vec<_>>();
    let mut b = hunt_by(
        crate::hunt::HuntPick::Pack,
        std::iter::once(lone).chain(pack).collect(),
    );
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    assert!(b.run_until(30.0, |b| !b.walks().is_empty()));
    let first = b.walks()[0];
    assert!(
        first.across(&Beat::off(45.0, 3.0)) < 4.0,
        "the first walk is to the pack: {first:?}"
    );
}

#[test]
fn an_outdoor_hunt_leaves_a_monster_on_another_floor_out_of_sight() {
    let mut up = Beat::off(-30.0, 0.0);
    up.z += 10.0;
    let above = Beat::at(0x8000_0031, "Drudge Skulker", up);
    let mut b = hunt_by(crate::hunt::HuntPick::Nearest, vec![above]);
    // Walled round, so it is never in sight.
    let corner = |x: f32, y: f32| Beat::off(-30.0 + x, y);
    for (a, c) in [
        (corner(-5.0, -5.0), corner(5.0, -5.0)),
        (corner(5.0, -5.0), corner(5.0, 5.0)),
        (corner(5.0, 5.0), corner(-5.0, 5.0)),
        (corner(-5.0, 5.0), corner(-5.0, -5.0)),
    ] {
        b.walls.push((a, c));
    }
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    b.run_for(30.0);
    // On another floor, the hunt never walks to it.
    assert!(
        !b.log()
            .iter()
            .any(|l| l.contains("Hunting an area: walking to the Drudge Skulker")),
        "{:?}",
        b.log()
    );
}

/// The monsters the hunt said it walked to, by name, in order.
fn walked_to(b: &Beat) -> Vec<String> {
    b.log()
        .iter()
        .filter_map(|l| l.split("Hunting an area: walking to the ").nth(1))
        .filter(|n| !n.contains(" did not work"))
        .map(|n| n.trim_end_matches('.').to_owned())
        .collect()
}

/// An outdoor hunt by the nearest over `monsters` within `radius` of [`HERE`], switched on.
fn hunting_within(radius: f32, monsters: Vec<crate::combat::Monster>) -> Beat {
    let mut b = hunt_by(crate::hunt::HuntPick::Nearest, monsters);
    b.hunt.set_area(Area {
        centre: Some(HERE),
        radius,
    });
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    b
}

/// West of [`HERE`] a drudge, and a banderling a little farther east.
fn two_sides(west: f32, east: f32) -> Vec<crate::combat::Monster> {
    vec![
        Beat::at(0x8000_0041, "Drudge Skulker", Beat::off(-west, 0.0)),
        Beat::at(0x8000_0042, "Banderling", Beat::off(east, 0.0)),
    ]
}

#[test]
fn an_outdoor_hunt_passes_a_near_monster_behind_a_long_wall_for_a_farther_one_in_the_open() {
    let mut b = hunting_within(60.0, two_sides(25.0, 45.0));
    // Between the character and the drudge: round either end is some 70 metres.
    b.walls
        .push((Beat::off(-18.0, -30.0), Beat::off(-18.0, 30.0)));
    assert!(
        b.run_until(10.0, |b| !b.walks().is_empty()),
        "{:?}",
        b.log()
    );
    assert_eq!(walked_to(&b), ["Banderling"], "{:?}", b.log());
}

#[test]
fn an_outdoor_hunt_waits_for_the_walks_before_it_sends_one() {
    let mut b = Beat::new(two_sides(30.0, 45.0));
    b.hunt.set_area(Area {
        centre: Some(HERE),
        radius: 60.0,
    });
    b.walks_take = Duration::from_secs(2);
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    b.run_for(1.5);
    assert!(b.walks().is_empty(), "{:?}", b.walks());
    assert!(b.run_until(5.0, |b| !b.walks().is_empty()), "{:?}", b.log());
    assert_eq!(b.walk_searches.len(), 1);
}

#[test]
fn an_outdoor_hunt_leaves_a_monster_whose_walk_is_far_longer_than_its_range() {
    let mut b = hunting_within(60.0, two_sides(25.0, 45.0));
    b.planned.push((
        0x8000_0041,
        Walked::Way {
            length: 400.0,
            end: Beat::off(-25.0, 0.0),
        },
    ));
    assert!(
        b.run_until(10.0, |b| !b.walks().is_empty()),
        "{:?}",
        b.log()
    );
    assert_eq!(walked_to(&b), ["Banderling"], "{:?}", b.log());
    assert!(
        b.log().iter().any(|l| l.contains(
            "Leaving the Drudge Skulker alone for two minutes: the walking distance to the monster is 400 m."
        )),
        "{:?}",
        b.log()
    );
}

#[test]
fn an_outdoor_hunt_leaves_a_monster_whose_walk_ends_under_it() {
    let mut b = hunting_within(60.0, two_sides(25.0, 45.0));
    let mut under = Beat::off(-25.0, 0.0);
    under.z -= 8.0;
    b.planned.push((
        0x8000_0041,
        Walked::Way {
            length: 25.0,
            end: under,
        },
    ));
    assert!(
        b.run_until(10.0, |b| !b.walks().is_empty()),
        "{:?}",
        b.log()
    );
    assert_eq!(walked_to(&b), ["Banderling"], "{:?}", b.log());
}

#[test]
fn an_outdoor_hunt_leaves_a_monster_no_walk_reaches_when_a_walk_reaches_another() {
    let mut b = hunting_within(60.0, two_sides(25.0, 45.0));
    b.planned.push((0x8000_0041, Walked::NoWay));
    assert!(
        b.run_until(10.0, |b| !b.walks().is_empty()),
        "{:?}",
        b.log()
    );
    assert_eq!(walked_to(&b), ["Banderling"], "{:?}", b.log());
    assert!(
        b.log()
            .iter()
            .any(|l| l
                .contains("Leaving the Drudge Skulker alone for two minutes: no walk reaches it.")),
        "{:?}",
        b.log()
    );
}

#[test]
fn an_outdoor_hunt_that_finds_no_walk_to_any_monster_picks_by_the_straight_line() {
    // Nothing found from here says nothing of the monsters: the character's own spot may be
    // one the planner can't start from.
    let mut b = hunting_within(60.0, two_sides(25.0, 45.0));
    b.planned.push((0x8000_0041, Walked::NoWay));
    b.planned.push((0x8000_0042, Walked::NoWay));
    assert!(
        b.run_until(10.0, |b| !b.walks().is_empty()),
        "{:?}",
        b.log()
    );
    assert_eq!(walked_to(&b), ["Drudge Skulker"], "{:?}", b.log());
    assert!(!b.log().iter().any(|l| l.contains("no walk reaches it")));
}

#[test]
fn an_outdoor_hunt_picks_by_the_straight_line_when_no_walks_are_answered() {
    let mut b = Beat::new(two_sides(25.0, 45.0));
    b.hunt.set_area(Area {
        centre: Some(HERE),
        radius: 60.0,
    });
    b.plans_walks = false;
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    b.run_for(4.0);
    assert!(b.walks().is_empty(), "it waits first: {:?}", b.walks());
    assert!(b.run_until(4.0, |b| !b.walks().is_empty()), "{:?}", b.log());
    assert_eq!(walked_to(&b), ["Drudge Skulker"], "{:?}", b.log());
}

#[test]
fn an_outdoor_hunt_has_the_walks_to_only_the_few_nearest_planned() {
    let monsters = (0..9u8)
        .map(|i| {
            let at = Beat::off(-24.0 - 3.0 * f32::from(i), 0.0);
            Beat::at(0x8000_0050 + u32::from(i), "Drudge Skulker", at)
        })
        .collect();
    let mut b = hunting_within(60.0, monsters);
    assert!(
        b.run_until(10.0, |b| !b.walks().is_empty()),
        "{:?}",
        b.log()
    );
    let asked: Vec<u32> = b.walk_searches[0].to.iter().map(|(id, _)| *id).collect();
    // RynthAi's six candidates.
    assert_eq!(
        asked,
        [
            0x8000_0050,
            0x8000_0051,
            0x8000_0052,
            0x8000_0053,
            0x8000_0054,
            0x8000_0055
        ]
    );
}

/// A hunt walking west to a drudge 35 metres off, a banderling 45 east. Some 10 metres into the
/// walk the drudge goes on to 70 metres west, and the banderling comes to `east` metres. The
/// monsters walked to over the next seconds, before any fight.
fn walks_with_the_banderling_at(east: f32) -> Vec<String> {
    let gone = |b: &Beat, metres: f32| b.here().across(&HERE) > metres;
    let mut b = hunting_within(80.0, two_sides(35.0, 45.0));
    b.sees = 100.0;
    assert!(b.run_until(20.0, |b| gone(b, 10.0)), "{:?}", b.log());
    assert_eq!(walked_to(&b), ["Drudge Skulker"], "{:?}", b.log());
    b.monsters[0].place = Some(Beat::off(-70.0, 0.0));
    b.monsters[1].place = Some(Beat::off(east, 0.0));
    b.run_for(2.5);
    assert!(
        struck(&b).is_empty(),
        "picked before any fight: {:?}",
        b.log()
    );
    walked_to(&b)
}

#[test]
fn an_outdoor_hunt_walks_on_to_where_the_monster_it_walks_to_has_gone() {
    // The drudge moved on 35 metres: the walk is sent again to where it stands, at once.
    let walks = walks_with_the_banderling_at(45.0);
    assert_eq!(walks, ["Drudge Skulker", "Drudge Skulker"]);
}

#[test]
fn an_outdoor_hunt_picks_again_each_second_and_keeps_its_monster_unless_another_is_clearly_nearer()
{
    // Some 60 metres on to the drudge: a banderling some 50 off is a little nearer, one some 30
    // off clearly nearer, and the walk turns to it.
    assert_eq!(
        walks_with_the_banderling_at(40.0),
        ["Drudge Skulker", "Drudge Skulker"]
    );
    assert_eq!(
        walks_with_the_banderling_at(20.0),
        ["Drudge Skulker", "Drudge Skulker", "Banderling"]
    );
}

#[test]
fn an_outdoor_hunt_keeps_the_monster_it_walks_to_out_past_its_range() {
    let mut b = Beat::new(vec![Beat::at(
        0x8000_0061,
        "Drudge Skulker",
        Beat::off(-170.0, 0.0),
    )]);
    b.sees = 400.0;
    b.hunt.set_area(Area {
        centre: Some(HERE),
        radius: 400.0,
    });
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    assert!(
        b.run_until(10.0, |b| !b.walks().is_empty()),
        "{:?}",
        b.log()
    );
    // It goes on to 340 metres west: some 180 from where the walk ends, past the range a new
    // pick is made within.
    b.monsters[0].place = Some(Beat::off(-340.0, 0.0));
    assert!(b.run_until(90.0, |b| b.walks().len() >= 2), "{:?}", b.log());
    let second = b.walks()[1];
    assert!(
        second.across(&Beat::off(-340.0, 0.0)) < 1.0,
        "the next walk is after it, not a roam: {second:?}"
    );
}

#[test]
fn an_outdoor_hunt_walks_no_more_past_a_spot_it_got_stuck_at() {
    // A drudge west past a spot no walk gets through, another farther on the same way, and a
    // banderling east, a little farther.
    let mut b = hunting_within(
        60.0,
        vec![
            Beat::at(0x8000_0071, "Drudge Skulker", Beat::off(-40.0, 0.0)),
            Beat::at(0x8000_0072, "Drudge Skulker", Beat::off(-55.0, 0.0)),
            Beat::at(0x8000_0073, "Banderling", Beat::off(57.0, 0.0)),
        ],
    );
    b.stuck.push((Beat::off(-6.0, 0.0), 2.0));
    assert!(
        b.run_until(60.0, |b| walked_to(b).len() >= 2),
        "{:?}",
        b.log()
    );
    assert_eq!(
        walked_to(&b)[..2],
        ["Drudge Skulker", "Banderling"],
        "{:?}",
        b.log()
    );
    let first_east = b
        .walks()
        .iter()
        .position(|p| p.across(&Beat::off(57.0, 0.0)) < 1.0)
        .expect("walked east");
    assert!(
        b.walks()[..first_east]
            .iter()
            .all(|p| p.across(&Beat::off(-55.0, 0.0)) > 1.0),
        "not on past the snag: {:?}",
        b.walks()
    );
}

#[test]
fn roaming_covers_the_area_square_by_square_before_it_comes_back() {
    let mut b = Beat::new(Vec::new());
    b.hunt.set_area(Area {
        centre: Some(HERE),
        radius: 60.0,
    });
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    assert!(
        b.run_until(400.0, |b| b.walks().len() >= 10),
        "{:?}",
        b.log()
    );
    let walks = b.walks();
    for (i, p) in walks[..10].iter().enumerate() {
        for q in &walks[..i] {
            assert!(
                p.across(q) > 10.0,
                "roamed back to {p:?} after {i} places: {walks:?}"
            );
        }
    }
}

#[test]
fn a_fence_keeps_the_hunts_picks_and_roaming_inside_it() {
    let mut b = hunting_within(
        60.0,
        vec![
            Beat::at(0x8000_0081, "Drudge Skulker", Beat::off(-30.0, 0.0)),
            Beat::at(0x8000_0082, "Banderling", Beat::off(40.0, 0.0)),
        ],
    );
    let (x, y, _) = Beat::off(25.0, 0.0).global();
    b.hunt.set_fence(Some(Fence {
        x,
        y,
        radius: 30.0,
        walk: 45.0,
    }));
    assert!(
        b.run_until(30.0, |b| !b.walks().is_empty()),
        "{:?}",
        b.log()
    );
    assert_eq!(walked_to(&b), ["Banderling"], "{:?}", b.log());
    assert!(
        b.log()
            .iter()
            .any(|l| l.contains("The hunt keeps inside a fence of 30 meters")),
        "{:?}",
        b.log()
    );
    b.run_for(240.0);
    let centre = Beat::off(25.0, 0.0);
    for p in b.walks() {
        assert!(p.across(&centre) <= 30.5, "walked outside the fence: {p:?}");
    }
    assert!(
        !struck(&b).contains(&0x8000_0081),
        "the drudge outside the fence was not fought"
    );
}

/// A script's fence left behind: from 300 metres past it the hunt goes on without it; and from
/// outside it a monster beside the character is fought.
#[test]
fn a_fence_for_another_place_is_lifted_and_one_beside_the_character_is_fought_outside_it() {
    let beside = vec![Beat::at(
        0x8000_0081,
        "Drudge Skulker",
        Beat::off(-8.0, 0.0),
    )];
    let fence = |east: f32| {
        let (x, y, _) = Beat::off(east, 0.0).global();
        Fence {
            x,
            y,
            radius: 30.0,
            walk: 45.0,
        }
    };
    let mut b = hunting_within(60.0, beside);
    b.hunt.set_fence(Some(fence(200.0)));
    b.run_for(20.0);
    assert!(struck(&b).contains(&0x8000_0081), "{:?}", b.log());
    assert!(b.hunt.fence().is_some(), "near enough to its place");
    let mut b = hunting_within(60.0, Vec::new());
    b.hunt.set_fence(Some(fence(400.0)));
    b.run_for(5.0);
    assert!(b.hunt.fence().is_none(), "{:?}", b.log());
    assert!(b
        .log()
        .iter()
        .any(|l| l
            .contains("The hunting boundary was removed because it applied to a different area.")));
}

#[test]
fn most_xp_walks_to_the_monster_whose_kills_gave_the_most_experience() {
    let monsters = vec![
        Beat::at(0x8000_0091, "Mosswart", Beat::off(-30.0, 0.0)),
        Beat::at(0x8000_0092, "Olthoi Soldier", Beat::off(45.0, 0.0)),
    ];
    let mut b = hunt_by(crate::hunt::HuntPick::Experience, monsters);
    b.hunt.teach_xp("Mosswart", 40);
    b.hunt.teach_xp("Olthoi Soldier", 900);
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    assert!(
        b.run_until(10.0, |b| !b.walks().is_empty()),
        "{:?}",
        b.log()
    );
    assert_eq!(walked_to(&b), ["Olthoi Soldier"], "{:?}", b.log());
}

#[test]
fn an_outdoor_hunt_learns_the_experience_each_kill_gives() {
    let mut b = hunting_within(
        60.0,
        vec![Beat::at(0x8000_00A1, "Mosswart", Beat::off(-30.0, 0.0))],
    );
    b.per_kill = 750;
    assert_eq!(b.hunt.learned_xp("Mosswart"), None);
    assert!(
        b.run_until(120.0, |b| b.fight.hp(0x8000_00A1) <= 0),
        "{:?}",
        b.log()
    );
    b.run_for(1.0);
    assert_eq!(b.hunt.learned_xp("Mosswart"), Some(750));
}

/// Which quarter of the area a place lies in.
fn pyreal_primitives_quadrant(dx: f32, dy: f32) -> i32 {
    i32::from(dx >= 0.0) * 2 + i32::from(dy >= 0.0)
}

#[test]
fn roaming_begins_where_the_character_stands_when_no_middle_is_set() {
    let mut b = Beat::new(vec![]);
    b.stand(Beat::off(30.0, 30.0));
    b.switch(BotFeature::Combat, true).expect("allowed");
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
        .any(|l| l.starts_with("Hunting an area: Hunting within 60 meters of "));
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
            span: 0.0,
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
    let mut b = Beat::with(crate::sample_combat::settings(), settings, vec![]);
    b.rooms = Ok(rooms);
    b.stand(start);
    b
}

#[test]
fn a_patrol_visits_every_room_smaller_branch_first_comes_back_and_goes_out_again_at_once() {
    let mut b = patrol(HuntSettings::default());
    let (rooms, start) = ring();
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    assert!(
        b.run_until(20.0, |b| b.fight.world.obs.rooms.is_some()),
        "the rooms were asked for"
    );
    assert_eq!(b.rooms_asked, 1);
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
    // Round the ring each way from the start, room 3 the far end of the larger side: the side of
    // two rooms first, then the side of three, then back.
    assert_eq!(visited(&b.walks(), &centres), [5, 4, 1, 2, 3, 0]);
    assert!(b.here().across(&start) <= 3.5);
    assert!(
        b.log()
            .iter()
            .any(|l| l.contains("Visited all 6 rooms and came back in")),
        "{:?}",
        b.log()
    );
    // No rest: out again at once.
    let walks = b.walks().len();
    assert!(
        b.run_until(5.0, |b| b.walks().len() > walks),
        "out again at once"
    );
    assert!(!b.fight.world.calls.contains(&"unstick"));
    assert!(
        b.run_until(200.0, |b| b.hunt.progress().rounds == 2),
        "a second round"
    );
}

/// A row of rooms 0-1-2-3 with a closet 4 off room 1 and a hall 5 off room 3, rooms 15 m apart.
fn branches() -> Rooms {
    let cell = |i: u32| 0x01E3_0100 + i;
    let at = |x: f32, y: f32, i: u32| Place {
        cell: cell(i),
        x,
        y,
        z: 0.0,
    };
    let spot = |i: u32, x: f32, y: f32, n: &[u32]| RoomSpot {
        centre: at(x, y, i),
        cells: vec![cell(i)],
        neighbours: n.to_vec(),
        span: 0.0,
    };
    Rooms {
        dungeon: 0x01E3,
        rooms: vec![
            spot(0, 0.0, 0.0, &[1]),
            spot(1, 15.0, 0.0, &[0, 2, 4]),
            spot(2, 30.0, 0.0, &[1, 3]),
            spot(3, 45.0, 0.0, &[2, 5]),
            spot(4, 15.0, 15.0, &[1]),
            spot(5, 45.0, 40.0, &[3]),
        ],
        start: 0,
    }
}

#[test]
fn a_round_takes_the_closet_before_the_way_on() {
    use crate::hunt::Coverage;
    let r = branches();
    let none = std::collections::BTreeSet::new();
    assert_eq!(r.tour(0, &none, Coverage::Patrol), [1, 4, 2, 3, 5]);
    assert_eq!(r.tour(0, &none, Coverage::Explore), [1, 4, 2, 3, 5]);
    // The join from 2 to 3 closed: 3 and the hall beyond it are left out, and 2 and the closet
    // are equal branches as near, taken by number.
    let closed = std::collections::BTreeSet::from([(2, 3)]);
    assert_eq!(r.tour(0, &closed, Coverage::Patrol), [1, 2, 4]);
}

#[test]
fn a_sweep_stops_only_where_it_sees_the_rest() {
    use crate::hunt::Coverage;
    let r = branches();
    let none = std::collections::BTreeSet::new();
    // From room 1 it sees 0, 2 and the closet; from 2, room 3; the hall, 40 m off, only from
    // where it stands.
    let stops = r.tour(0, &none, Coverage::Sweep);
    assert_eq!(stops, [1, 2, 5], "{stops:?}");
}

#[test]
fn an_explore_enters_every_room_once_then_stops() {
    let mut b = patrol(HuntSettings {
        coverage: crate::hunt::Coverage::Explore,
        ..HuntSettings::default()
    });
    let (rooms, _) = ring();
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    assert!(
        b.run_until(300.0, |b| b
            .log()
            .iter()
            .any(|l| l.contains("Explored all 6 rooms"))),
        "{:?}",
        b.log()
    );
    let centres: Vec<Place> = rooms.rooms.iter().map(|r| r.centre).collect();
    assert_eq!(
        visited(&b.walks(), &centres),
        [5, 4, 1, 2, 3],
        "no walk back"
    );
    let walks = b.walks().len();
    b.run_for(60.0);
    assert_eq!(b.walks().len(), walks, "it stops");
}

#[test]
fn a_round_ends_by_walking_to_a_monster_left_in_the_dungeon() {
    // A drudge 30 m south of room 4, out of Auto-Combat's reach from every room's middle.
    let drudge = Beat::at(
        0x8000_0077,
        "Drudge Skulker",
        Place {
            cell: 0x01E3_0104,
            x: 40.0,
            y: -70.0,
            z: 0.0,
        },
    );
    let (rooms, start) = ring();
    let mut b = Beat::with(
        crate::sample_combat::settings(),
        HuntSettings::default(),
        vec![drudge],
    );
    b.rooms = Ok(rooms);
    b.stand(start);
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    assert!(
        b.run_until(400.0, |b| b.fight.hp(0x8000_0077) <= 0),
        "{:?}",
        b.log()
    );
    assert!(
        b.log()
            .iter()
            .any(|l| l.contains("Walking to the Drudge Skulker left in the dungeon")),
        "{:?}",
        b.log()
    );
}

#[test]
fn a_monster_left_behind_a_door_that_wont_open_is_walked_to_once_a_round() {
    let drudge = Beat::at(
        0x8000_0077,
        "Drudge Skulker",
        Place {
            cell: 0x01E3_0104,
            x: 40.0,
            y: -70.0,
            z: 0.0,
        },
    );
    let (rooms, _) = ring();
    let start = rooms.rooms[1].centre;
    let mut b = Beat::with(
        crate::sample_combat::settings(),
        HuntSettings::default(),
        vec![drudge],
    );
    // Locked doors all along the south side, one by each room there.
    for (id, x) in [
        (0x7200_0001, 10.0),
        (0x7200_0003, 40.0),
        (0x7200_0005, 70.0),
    ] {
        b.doors.push(Door {
            id,
            name: "Iron Door".into(),
            across: (
                Place {
                    x: x - 15.0,
                    y: -48.0,
                    ..start
                },
                Place {
                    x: x + 15.0,
                    y: -48.0,
                    ..start
                },
            ),
            open: false,
            lever: None,
            picks: None,
            lever_only: None,
        });
    }
    b.rooms = Ok(rooms);
    b.stand(start);
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    b.run_until(600.0, |b| b.hunt.progress().rounds == 3);
    assert_eq!(b.hunt.progress().rounds, 3, "{:?}", b.log());
    let tries = b.walks().iter().filter(|w| w.y < -60.0).count();
    assert!((1..=6).contains(&tries), "{tries} walks to it");
}

/// The door's middle lies back past the character, so the line between the middles of the two
/// rooms puts the character behind the door.
#[test]
fn the_wrong_side_of_a_shut_door_is_found_out_at_the_second_walk_it_stops() {
    let cell = |i: u32| 0x01E3_0100 + i;
    let mid = |i: u32| match i {
        0 => (10.0, -10.0),
        8 => (10.0, -30.0),
        _ => (
            40.0,
            20.0 * f32::from(u16::try_from(i).expect("small")) - 30.0,
        ),
    };
    let at = |i: u32| Place {
        cell: cell(i),
        x: mid(i).0,
        y: mid(i).1,
        z: 0.0,
    };
    // Rooms 1 to 8 in a row, and room 9 beside room 1.
    let rooms = (0..9_u32)
        .map(|i| RoomSpot {
            centre: at(i),
            cells: vec![cell(i)],
            neighbours: match i {
                0 => vec![1, 8],
                7 => vec![6],
                8 => vec![0],
                _ => vec![i - 1, i + 1],
            },
            span: 0.0,
        })
        .collect();
    let mut b = Beat::new(vec![]);
    b.rooms = Ok(Rooms {
        dungeon: 0x01E3,
        rooms,
        start: 0,
    });
    // It crosses the way from room 1 to room 2 and has its middle behind room 1.
    let door_at = |x: f32, y: f32| Place {
        cell: cell(1),
        x,
        y,
        z: 0.0,
    };
    b.doors.push(Door {
        id: 0x7200_0021,
        name: "Iron Door".into(),
        across: (door_at(50.2, -19.6), door_at(-42.2, 15.6)),
        open: false,
        lever: None,
        picks: None,
        lever_only: None,
    });
    b.stops_before_doors = Some(1.0);
    b.stand(at(0));
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    assert!(
        b.run_until(400.0, |b| b.hunt.progress().rounds >= 1),
        "{:?}",
        b.log()
    );
    let log = b.log();
    let failed = log
        .iter()
        .filter(|l| l.contains("did not work. Door_shut"))
        .count();
    assert_eq!(failed, 2, "{log:#?}");
}

#[test]
fn monsters_left_in_rooms_behind_a_door_that_wont_open_are_not_each_walked_to() {
    let cell = |i: u32| 0x01E3_0100 + i;
    let at = |i: u32| Place {
        cell: cell(i),
        x: 10.0 + 40.0 * f32::from(u16::try_from(i).expect("small")),
        y: -10.0,
        z: 0.0,
    };
    let rooms = (0..8_u32)
        .map(|i| RoomSpot {
            centre: at(i),
            cells: vec![cell(i)],
            neighbours: [i.checked_sub(1), (i < 7).then_some(i + 1)]
                .into_iter()
                .flatten()
                .collect(),
            span: 0.0,
        })
        .collect();
    let left = (3..8)
        .map(|i| Beat::at(0x8000_0070 + i, "Drudge Skulker", at(i)))
        .collect();
    let mut b = Beat::with(
        crate::sample_combat::settings(),
        HuntSettings::default(),
        left,
    );
    b.rooms = Ok(Rooms {
        dungeon: 0x01E3,
        rooms,
        start: 0,
    });
    let door_at = |y: f32| Place {
        x: 70.0,
        y,
        ..at(1)
    };
    b.doors.push(Door {
        id: 0x7200_0021,
        name: "Iron Door".into(),
        across: (door_at(-14.0), door_at(-6.0)),
        open: false,
        lever: None,
        picks: None,
        lever_only: None,
    });
    b.stops_before_doors = Some(1.0);
    b.sees = 400.0;
    b.stand(at(0));
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    assert!(
        b.run_until(400.0, |b| b.hunt.progress().rounds >= 1),
        "{:?}",
        b.log()
    );
    let log = b.log();
    let failed = log
        .iter()
        .filter(|l| l.contains("did not work. Door_shut"))
        .count();
    assert_eq!(failed, 1, "{log:#?}");
}

/// In a dungeon of one room a round is over at once: it is not gone round again each moment.
#[test]
fn a_patrol_of_one_room_rests_between_its_rounds() {
    let start = Place {
        cell: 0x01E3_0100,
        x: 10.0,
        y: -10.0,
        z: 0.0,
    };
    let behind_the_wall = Beat::at(0x8000_0077, "Drudge Skulker", Place { x: 40.0, ..start });
    for monsters in [vec![], vec![behind_the_wall]] {
        let mut b = Beat::with(
            crate::sample_combat::settings(),
            HuntSettings::default(),
            monsters.clone(),
        );
        b.stand(start);
        b.stuck = vec![(Place { x: 40.0, ..start }, 25.0)];
        b.walls.push((
            Place {
                x: 20.0,
                y: -40.0,
                ..start
            },
            Place {
                x: 20.0,
                y: 20.0,
                ..start
            },
        ));
        b.rooms = Ok(Rooms {
            dungeon: 0x01E3,
            rooms: vec![RoomSpot {
                centre: start,
                cells: vec![start.cell],
                neighbours: vec![],
                span: 0.0,
            }],
            start: 0,
        });
        b.switch(BotFeature::Combat, true).expect("allowed");
        b.switch(BotFeature::CombatRoam, true).expect("allowed");
        b.run_until(120.0, |_| false);
        let rounds = b.hunt.progress().rounds;
        assert!(rounds <= 13, "{rounds} rounds: {:?}", b.log());
        if monsters.is_empty() {
            // Waiting for more to come is no fault.
            b.run_until(900.0, |_| false);
            assert!(
                !b.log().iter().any(|l| l.contains("stopped")),
                "{:?}",
                b.log()
            );
        }
    }
}

/// Shut in at the end of a corridor, the patrol rests between rounds: rooms given up on before
/// are no rooms reached.
#[test]
fn a_patrol_shut_in_a_room_tries_the_ways_out_only_now_and_then() {
    let rooms: Vec<RoomSpot> = (0..20_u32)
        .map(|i| RoomSpot {
            centre: Place {
                cell: 0x01E3_0100 + i,
                x: 10.0 * i as f32,
                y: -10.0,
                z: 0.0,
            },
            cells: vec![0x01E3_0100 + i],
            neighbours: [i.checked_sub(1), Some(i + 1).filter(|n| *n < 20)]
                .into_iter()
                .flatten()
                .collect(),
            span: 0.0,
        })
        .collect();
    let mut b = Beat::with(
        crate::sample_combat::settings(),
        HuntSettings::default(),
        vec![],
    );
    b.stand(rooms[0].centre);
    b.stuck = rooms[1..].iter().map(|r| (r.centre, 5.0)).collect();
    b.rooms = Ok(Rooms {
        dungeon: 0x01E3,
        rooms,
        start: 0,
    });
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    b.run_until(300.0, |_| false);
    let rounds = b.hunt.progress().rounds;
    assert!(rounds <= 3, "{rounds} rounds: {:?}", b.log());
}

#[test]
fn a_room_no_walk_reaches_closes_the_way_there_for_the_round() {
    let mut b = patrol(HuntSettings::default());
    let (rooms, _) = ring();
    // Room 4 can't be got into: a walk there stops short of half way from either side.
    b.stuck.push((rooms.rooms[4].centre, 16.0));
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    assert!(
        b.run_until(400.0, |b| b.hunt.progress().rounds == 1),
        "{:?}",
        b.log()
    );
    assert!(
        b.log()
            .iter()
            .any(|l| l.contains("Room 5 could not be reached")),
        "{:?}",
        b.log()
    );
    assert!(
        b.log()
            .iter()
            .any(|l| l.contains("is blocked, so the patrol goes round it")),
        "{:?}",
        b.log()
    );
}

#[test]
fn a_hunt_in_a_building_roams_it_rather_than_standing_still() {
    let mut b = Beat::new(vec![]);
    b.rooms = Err("outdoors".into());
    // A cottage's room in Holtburg's landblock.
    b.stand(Place {
        cell: 0xA9B4_0105,
        x: 40.0,
        y: 40.0,
        z: 0.0,
    });
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    assert!(
        b.run_until(30.0, |b| !b.walks().is_empty()),
        "it roams: {:?}",
        b.log()
    );
    assert!(
        b.log()
            .iter()
            .any(|l| l.contains("This is a building, not a dungeon")),
        "{:?}",
        b.log()
    );
    let asked = b.rooms_asked;
    b.run_for(120.0);
    assert_eq!(b.rooms_asked, asked, "the rooms are not asked for again");
}

#[test]
fn a_dungeon_whose_rooms_are_not_found_says_why_and_asks_again_a_minute_later() {
    let mut b = patrol(HuntSettings::default());
    b.rooms = Err("no_place".into());
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    b.run_for(10.0);
    assert_eq!(b.rooms_asked, 1);
    let said = |b: &Beat| {
        b.log()
            .iter()
            .filter(|l| l.contains("The rooms of this dungeon were not found (no_place)."))
            .count()
    };
    assert_eq!(said(&b), 1, "{:?}", b.log());
    b.run_for(30.0);
    assert_eq!(b.rooms_asked, 1, "not asked again at once");
    b.run_for(40.0);
    assert_eq!(b.rooms_asked, 2, "asked again after a minute");
    b.run_for(70.0);
    assert_eq!(b.rooms_asked, 3);
    assert_eq!(said(&b), 1, "said once: {:?}", b.log());
    assert!(b.walks().is_empty(), "it takes no turn meanwhile");
}

/// A stand-in for another activity's turn: it wants one while `on` holds and works without
/// sending anything.
struct Turn {
    id: &'static str,
    priority: crate::Priority,
    feature: BotFeature,
    on: std::rc::Rc<std::cell::Cell<bool>>,
}

impl crate::Activity<Command> for Turn {
    fn id(&self) -> &str {
        self.id
    }

    fn name(&self) -> &str {
        self.id
    }

    fn priority(&self) -> crate::Priority {
        self.priority
    }

    fn feature(&self) -> Option<BotFeature> {
        Some(self.feature)
    }

    fn want(&mut self, _: &crate::View<'_>) -> Option<crate::Want> {
        self.on.get().then(|| crate::Want::because("its turn"))
    }

    fn next(&mut self, _: &crate::View<'_>, _: &mut crate::Budget<'_>) -> crate::Step<Command> {
        crate::Step::Working
    }

    fn answered(&mut self, _: &crate::Answer, _: &crate::View<'_>) -> crate::After {
        crate::After::More
    }
}

fn turn(
    b: &mut Beat,
    id: &'static str,
    priority: crate::Priority,
    feature: BotFeature,
) -> std::rc::Rc<std::cell::Cell<bool>> {
    let on = std::rc::Rc::new(std::cell::Cell::new(false));
    b.fight.engine.add(Box::new(Turn {
        id,
        priority,
        feature,
        on: std::rc::Rc::clone(&on),
    }));
    b.switch(feature, true).expect("allowed");
    on
}

#[test]
fn the_rooms_search_goes_on_through_a_heal_a_loot_and_the_players_hold_and_the_patrol_starts_after()
{
    let mut b = patrol(HuntSettings::default());
    b.rooms_take = Duration::from_secs(12);
    let heal = turn(&mut b, "heal", crate::Priority::Vitals, BotFeature::Vitals);
    let loot = turn(&mut b, "loot", crate::Priority::Loot, BotFeature::Loot);
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    b.run_for(1.0);
    assert_eq!(b.rooms_asked, 1);
    assert!(b.hunt.rooms_wanted().is_some());
    heal.set(true);
    b.run_for(3.0);
    heal.set(false);
    loot.set(true);
    b.run_for(3.0);
    loot.set(false);
    b.fight.engine.note_input(InputKind::Movement);
    b.run_for(3.0);
    assert_eq!(b.rooms_asked, 1, "asked once: {:?}", b.log());
    assert!(b.hunt.rooms_wanted().is_some(), "still looked for");
    assert!(
        b.run_until(10.0, |b| b.hunt.progress().rooms.is_some()),
        "{:?}",
        b.log()
    );
    let log = b.log();
    assert!(
        log.iter()
            .any(|l| l.contains("Found this dungeon's 6 rooms in 12.")),
        "{log:?}"
    );
    assert!(!log.iter().any(|l| l.contains("were not found")), "{log:?}");
    let (rooms, _) = ring();
    let centres: Vec<Place> = rooms.rooms.iter().map(|r| r.centre).collect();
    assert!(
        b.run_until(120.0, |b| visited(&b.walks(), &centres).len() >= 2),
        "{:?}",
        b.log()
    );
    assert_eq!(b.rooms_asked, 1);
}

#[test]
fn rooms_found_during_a_fight_start_the_patrol_after_it_and_a_dungeon_entered_again_keeps_them() {
    let (rooms, start) = ring();
    let drudge = Beat::at(0x8000_0078, "Drudge Skulker", start.offset(4.0, 0.0));
    let mut b = Beat::with(
        crate::sample_combat::settings(),
        HuntSettings::default(),
        vec![drudge],
    );
    b.rooms = Ok(rooms.clone());
    b.rooms_take = Duration::from_secs(3);
    b.stand(start);
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    assert!(
        b.run_until(60.0, |b| b.fight.hp(0x8000_0078) <= 0),
        "{:?}",
        b.log()
    );
    let centres: Vec<Place> = rooms.rooms.iter().map(|r| r.centre).collect();
    assert!(
        b.run_until(120.0, |b| visited(&b.walks(), &centres).len() >= 2),
        "{:?}",
        b.log()
    );
    assert_eq!(b.rooms_asked, 1);
    // Out to the land and back in: the rooms kept are used, not looked for again.
    b.stand(HERE);
    b.run_for(5.0);
    b.stand(start);
    b.run_for(5.0);
    assert_eq!(b.rooms_asked, 1, "{:?}", b.log());
    assert!(b.hunt.progress().rooms.is_some());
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
        lever_only: None,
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
fn a_door_that_wont_open_is_opened_by_its_lever_else_picked_and_never_passed_over() {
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
    let said = "The Iron Door would not open: no nearby lever or lockpick.";
    assert!(b.log().iter().any(|l| l.contains(said)), "{:?}", b.log());
    // RynthAi never passes the point over: the walk keeps at it.
    assert!(
        !b.log().iter().any(|l| l.contains("could not be reached")),
        "{:?}",
        b.log()
    );
}

/// Hunting an area or rooms, the watchdog unsticks the character. A route's walk gets itself
/// unstuck as RynthAi's navigation does, so the watchdog leaves a route alone.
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
                b.switch(BotFeature::Combat, true).expect("allowed");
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
        if way == "route" {
            assert_eq!(unstuck, 0, "{:?}", b.log());
            continue;
        }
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
    assert_eq!(why, "This server blocks Hunting a route.");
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
fn a_route_and_an_area_run_one_at_a_time_and_a_route_walks_on_without_auto_combat() {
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
    assert!(b.fight.engine.is_on(BotFeature::CombatRoute));
    let walks = b.walks().len();
    b.run_for(30.0);
    assert!(b.walks().len() > walks, "the route is walked on");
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
        Some("No route is chosen. Open one in the Navigation window.")
    );
}

#[test]
fn auto_combat_fights_a_monster_in_sight_and_leaves_one_behind_a_wall() {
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
    // Then the one behind the wall is left there, as in RynthAi: no walk round, no shot at it.
    let before = b.commands().len();
    b.run_for(20.0);
    let after: Vec<Command> = b.commands()[before..].to_vec();
    assert!(
        !after
            .iter()
            .any(|c| matches!(c, Command::Walk { .. } | Command::Attack { target: 1, .. })),
        "{after:?}"
    );
}

/// What Auto-Combat leaves behind a wall the hunt walks round to, as RynthAi's hunt walks to a
/// monster with no line of sight needed, though it stands nearer than the hunt walks to one in
/// sight.
#[test]
fn an_outdoor_hunt_walks_round_to_a_monster_out_of_sight_close_by() {
    let hidden = Beat::at(1, "Drudge Skulker", Beat::off(0.0, 8.0));
    // Roaming off, so only a walk to the monster moves the character.
    let mut b = Beat::with(
        crate::sample_combat::settings(),
        HuntSettings {
            roam: false,
            ..HuntSettings::default()
        },
        vec![hidden],
    );
    b.hunt.set_area(Area {
        centre: Some(HERE),
        radius: 60.0,
    });
    b.walls.push((Beat::off(-5.0, 4.0), Beat::off(5.0, 4.0)));
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    assert!(
        b.run_until(60.0, |b| !struck(b).is_empty()),
        "{:?}",
        b.log()
    );
    assert_eq!(
        walked_to(&b).first().map(String::as_str),
        Some("Drudge Skulker")
    );
    assert!(
        !b.log()
            .iter()
            .any(|l| l.contains("Auto-Combat: going round")),
        "{:?}",
        b.log()
    );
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
                span: 0.0,
            }
        })
        .collect();
    let start = rooms[0].centre;
    let mut b = Beat::with(
        crate::sample_combat::settings(),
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
    b.switch(BotFeature::Combat, true).expect("allowed");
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
            span: 0.0,
        })
        .collect();
    let mut b = Beat::new(vec![]);
    b.rooms = Ok(Rooms {
        dungeon: 0x01E3,
        rooms,
        start: 2,
    });
    b.stand(at(2));
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    assert!(b.run_until(200.0, |b| b.hunt.progress().rounds == 1));
    let centres: Vec<Place> = (0..5).map(at).collect();
    assert_eq!(visited(&b.walks(), &centres), [1, 0, 3, 4, 2]);
}

#[test]
fn the_servers_line_for_lava_or_acid_is_read() {
    use crate::hazard::HazardHit;
    let hit = |l: &str| HazardHit::read(l);
    assert_eq!(
        hit("You suffer 12 points of damage from the lava!"),
        Some(HazardHit {
            amount: 12,
            what: "lava".into()
        })
    );
    assert_eq!(
        hit("You suffer 7 damage from acid."),
        Some(HazardHit {
            amount: 7,
            what: "acid".into()
        })
    );
    assert_eq!(
        hit("You suffer 1.5K points of damage from the lava!").map(|h| h.amount),
        Some(1_500)
    );
    assert_eq!(
        hit("The Drudge Skulker hits you for 12 points of damage."),
        None
    );
}

/// A trap plate going off is walked back out of as lava is, and the walk back ends off the plate:
/// standing on it, it goes off again each time it resets.
#[test]
fn a_trap_plate_set_off_is_walked_back_out_of() {
    let route = Arc::new(Route {
        name: "Plate".into(),
        kind: RouteKind::Once,
        points: vec![
            Waypoint::Walk(Beat::off(5.0, 0.0)),
            Waypoint::Walk(Beat::off(30.0, 0.0)),
        ],
    });
    let plate = Beat::off(15.0, 0.0);
    let mut b = Beat::new(vec![]);
    b.plates.push((plate, 1.9));
    route_on(&mut b, route);
    assert!(
        b.run_until(30.0, |b| b.log().iter().any(
            |l| l.contains("Set off the Tusker's Friend: walking back out of it.")
        )),
        "{:?}",
        b.log()
    );
    assert!(
        b.run_until(30.0, |b| b
            .log()
            .iter()
            .any(|l| l.contains("Out of the Tusker's Friend."))),
        "{:?}",
        b.log()
    );
    assert!(
        b.here().across(&plate) >= 1.9,
        "off the plate: {} m",
        b.here().across(&plate)
    );
}

#[test]
fn a_route_through_lava_walks_back_out_of_it_and_everything_else_waits() {
    // A pool 4 m across on the way to the route's second point.
    let route = Arc::new(Route {
        name: "Lava".into(),
        kind: RouteKind::Once,
        points: vec![
            Waypoint::Walk(Beat::off(5.0, 0.0)),
            Waypoint::Walk(Beat::off(30.0, 0.0)),
        ],
    });
    let pool = Beat::off(15.0, 0.0);
    let mut b = Beat::new(vec![]);
    b.lava.push((pool, 2.0));
    route_on(&mut b, route);
    assert!(
        b.run_until(30.0, |b| b.log().iter().any(
            |l| l.contains("Hurt by the lava for 12: walking back out of it.")
        )),
        "{:?}",
        b.log()
    );
    assert!(
        b.run_until(30.0, |b| b
            .log()
            .iter()
            .any(|l| l.contains("Out of the lava."))),
        "{:?}",
        b.log()
    );
    // The route waits: its next walk comes only after the walk back out.
    let log = b.log();
    let hurt = log
        .iter()
        .position(|l| l.contains("Hurt by the lava"))
        .expect("hurt");
    let back = log
        .iter()
        .position(|l| l.contains("Escape Hazards: walking back out of the lava"))
        .expect("walked back");
    let (lo, hi) = (hurt.min(back), hurt.max(back));
    assert!(
        !log[lo..hi]
            .iter()
            .any(|l| l.starts_with("Hunting a route: walking")),
        "{:?}",
        &log[lo..]
    );
    // It walked back the way it came, out of the pool.
    let back = b
        .trail
        .iter()
        .rev()
        .find(|p| p.across(&pool) > 2.0)
        .copied()
        .expect("out of it");
    assert!(back.x < pool.x, "back the way it came: {back:?}");
    assert!(b.commands().iter().any(|c| matches!(
        c,
        Command::Walk { within, .. } if (*within - 0.6).abs() < 1e-3
    )));
}

#[test]
fn hurt_again_on_the_way_out_of_a_wide_pool_it_never_turns_back_in() {
    let route = Arc::new(Route {
        name: "Acid".into(),
        kind: RouteKind::Once,
        points: vec![
            Waypoint::Walk(Beat::off(5.0, 0.0)),
            Waypoint::Walk(Beat::off(60.0, 0.0)),
        ],
    });
    let pool = Beat::off(30.0, 0.0);
    let mut b = Beat::new(vec![]);
    b.lava.push((pool, 12.0));
    b.lava_every = 3;
    route_on(&mut b, route);
    let hurt = |b: &Beat| b.log().iter().any(|l| l.contains("Hurt by the lava"));
    assert!(b.run_until(60.0, hurt), "{:?}", b.log());
    let from = b.trail.len();
    let out = |b: &Beat| b.log().iter().any(|l| l.contains("Out of the lava."));
    assert!(b.run_until(60.0, out), "{:?}", b.log());
    let mut least = f32::MAX;
    for p in &b.trail[from..] {
        assert!(p.x <= least + 0.5, "turned back in at {p:?}, from {least}");
        least = least.min(p.x);
    }
    assert!(b.here().across(&pool) > 12.0, "{:?}", b.here());
}

#[test]
fn rooms_passed_over_behind_a_shut_door_are_walked_to_once_it_stands_open() {
    // Four rooms in a row, 20 m apart, a door across the way between the second and the third
    // with no lever and no lock to pick.
    let cell = |i: u32| 0x01E3_0100 + i;
    let at = |i: u32| Place {
        cell: cell(i),
        x: 10.0 + 20.0 * f32::from(u16::try_from(i).expect("small")),
        y: -10.0,
        z: 0.0,
    };
    let rooms = (0..4_u32)
        .map(|i| RoomSpot {
            centre: at(i),
            cells: vec![cell(i)],
            neighbours: [i.checked_sub(1), (i < 3).then_some(i + 1)]
                .into_iter()
                .flatten()
                .collect(),
            span: 0.0,
        })
        .collect();
    let mut b = Beat::new(vec![]);
    b.rooms = Ok(Rooms {
        dungeon: 0x01E3,
        rooms,
        start: 0,
    });
    let door_at = |y: f32| Place {
        cell: cell(1),
        x: 40.0,
        y,
        z: 0.0,
    };
    b.doors.push(Door {
        id: 0x7200_0011,
        name: "Iron Door".into(),
        across: (door_at(-14.0), door_at(-6.0)),
        open: false,
        lever: None,
        picks: None,
        lever_only: None,
    });
    b.stand(at(0));
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    assert!(
        b.run_until(120.0, |b| b
            .log()
            .iter()
            .any(|l| l.contains("Room 3 could not be reached"))),
        "{:?}",
        b.log()
    );
    b.doors[0].open = true;
    assert!(
        b.run_until(120.0, |b| b.here().across(&at(3)) <= 3.0),
        "{:?}",
        b.log()
    );
}

/// Drakkon on 2026-12-09: acid hurt him in a fight beside a dungeon route, and the route then
/// went round that spot for 12 minutes, pressed into the corridor's wall. RynthAi's route walks
/// on past a spot that hurt and leaves the getting out to the escape.
#[test]
fn a_route_past_a_floor_that_hurt_walks_on_by_it_as_rynthai_does() {
    let end = Beat::off(40.0, 0.0);
    let route = Arc::new(Route {
        name: "Acid".into(),
        kind: RouteKind::Once,
        points: vec![Waypoint::Walk(Beat::off(5.0, 0.0)), Waypoint::Walk(end)],
    });
    let pool = Beat::off(20.0, 3.0);
    let mut b = Beat::new(vec![]);
    b.lava.push((pool, 1.5));
    b.stand(pool);
    b.switch(BotFeature::Combat, true).expect("allowed");
    assert!(
        b.run_until(60.0, |b| b
            .log()
            .iter()
            .any(|l| l.contains("Out of the lava"))),
        "{:?}",
        b.log()
    );
    route_on(&mut b, route);
    assert!(
        b.run_until(120.0, |b| b.here().across(&end) <= 3.0),
        "{:?}",
        b.log()
    );
    assert!(
        b.log().iter().any(|l| l.contains("Hurt by the lava")),
        "{:?}",
        b.log()
    );
    assert!(
        !b.log().iter().any(|l| l.contains("going round")),
        "{:?}",
        b.log()
    );
}

#[test]
fn a_patrol_walks_through_the_next_rooms_in_one_walk() {
    let mut b = patrol(HuntSettings::default());
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    assert!(
        b.run_until(200.0, |b| b.hunt.progress().rounds == 1),
        "{:?}",
        b.log()
    );
    let moves: Vec<Command> = b
        .commands()
        .into_iter()
        .filter(|c| matches!(c, Command::Walk { .. } | Command::WalkThrough(_)))
        .collect();
    assert!(
        moves
            .iter()
            .any(|c| matches!(c, Command::WalkThrough(p) if p.len() >= 2)),
        "{moves:?}"
    );
    // Six rooms and back home, in fewer walks.
    assert!(moves.len() < 6, "{} walks: {moves:?}", moves.len());
}

#[test]
fn a_door_ahead_with_a_lever_by_it_has_its_lever_pulled_before_the_walk_meets_it() {
    let beyond = Beat::off(20.0, 0.0);
    let mut b = through_a_door(true, None);
    assert!(
        b.run_until(60.0, |b| b.here().across(&beyond) <= 3.0),
        "{:?}",
        b.log()
    );
    assert!(
        b.log()
            .iter()
            .any(|l| l.contains("The Iron Door ahead opens by its lever")),
        "{:?}",
        b.log()
    );
    assert!(
        !b.log().iter().any(|l| l.contains("Door_shut")),
        "the walk never met the shut door: {:?}",
        b.log()
    );
}

#[test]
fn a_recall_point_takes_the_magic_stance_first_and_with_no_caster_is_passed_over() {
    let route = |spell: u32| {
        Arc::new(Route {
            name: "Recall".into(),
            kind: RouteKind::Once,
            points: vec![
                Waypoint::Walk(Beat::off(5.0, 0.0)),
                Waypoint::Recall { spell, at: None },
                Waypoint::Walk(Beat::off(10.0, 0.0)),
            ],
        })
    };
    // A caster in hand, in peace: the stance is asked for before any cast.
    let mut b = Beat::new(vec![]);
    b.fight.character.caster = Some(0x5000_5001);
    b.fight.character.stance = crate::character::Stance::Peace;
    route_on(&mut b, route(1635));
    b.run_for(20.0);
    let cmds = b.commands();
    let stance = cmds.iter().position(|c| *c == Command::Fight(true));
    assert!(stance.is_some(), "{cmds:?}");
    let cast = cmds
        .iter()
        .position(|c| matches!(c, Command::Cast { spell: 1635, .. }));
    assert!(cast.is_none_or(|c| Some(c) > stance), "{cmds:?}");
    // No caster at all: said, and the route waits at the point as RynthAi's does, then goes on
    // to the next point near by once the recall's minute is up.
    let mut b = Beat::new(vec![]);
    route_on(&mut b, route(1635));
    b.run_for(30.0);
    assert!(
        b.here().across(&Beat::off(10.0, 0.0)) > 3.0,
        "still waiting at the recall"
    );
    assert!(
        b.run_until(60.0, |b| b.here().across(&Beat::off(10.0, 0.0)) <= 3.0),
        "{:?}",
        b.log()
    );
    assert!(!b
        .commands()
        .iter()
        .any(|c| matches!(c, Command::Cast { .. })));
    assert!(b
        .log()
        .iter()
        .any(|l| l.contains("you need a wand, staff or orb to cast it")));
}

#[test]
fn a_recall_point_tries_the_next_wand_when_the_first_is_refused() {
    const WANDS: [u32; 2] = [0x5000_5001, 0x5000_5002];
    let mut b = Beat::new(vec![]);
    b.fight.character.stance = crate::character::Stance::Peace;
    b.fight.character.pack_casters = WANDS.to_vec();
    b.fight.refuse_wield = WANDS[..1].to_vec();
    route_on(
        &mut b,
        Arc::new(Route {
            name: "Recall".into(),
            kind: RouteKind::Once,
            points: vec![Waypoint::Recall {
                spell: 1635,
                at: None,
            }],
        }),
    );
    b.run_for(10.0);
    let wields: Vec<u32> = b
        .commands()
        .iter()
        .filter_map(|c| match c {
            Command::Wield(id) => Some(*id),
            _ => None,
        })
        .collect();
    assert_eq!(wields[..2], WANDS, "{:?}", b.log());
}

#[test]
fn the_servers_lever_only_flag_decides_a_door_ahead_and_the_lever_by_it_is_the_guess() {
    let pulled_first = |flag: Option<bool>| {
        let beyond = Beat::off(20.0, 0.0);
        let mut b = through_a_door(true, None);
        b.doors[0].lever_only = flag;
        b.run_until(60.0, |b| b.here().across(&beyond) <= 3.0);
        b.log()
            .iter()
            .any(|l| l.contains("The Iron Door ahead opens by its lever"))
    };
    assert!(
        pulled_first(Some(true)),
        "the server says its lever opens it"
    );
    assert!(
        !pulled_first(Some(false)),
        "the server says it is used itself, though a lever stands by"
    );
    assert!(
        pulled_first(None),
        "nothing said: the lever by it is the guess"
    );
}

#[test]
fn a_door_whose_lever_stands_far_off_is_opened_by_trying_the_levers_seen_in_turn() {
    let beyond = Beat::off(20.0, 0.0);
    let mut b = through_a_door(false, None);
    // Its own lever 25 m off; another door's lever right by it.
    b.doors[0].lever = Some((0x7200_0002, Beat::off(10.0, 25.0)));
    b.doors[0].lever_only = Some(true);
    b.doors.push(Door {
        id: 0x7200_0011,
        name: "Far Door".into(),
        across: (Beat::off(-60.0, -3.0), Beat::off(-60.0, 3.0)),
        open: false,
        lever: Some((0x7200_0012, Beat::off(12.0, 4.0))),
        picks: None,
        lever_only: Some(true),
    });
    assert!(
        b.run_until(120.0, |b| b.here().across(&beyond) <= 3.0),
        "{:?}",
        b.log()
    );
    let pulled: Vec<u32> = b
        .commands()
        .iter()
        .filter_map(|c| match c {
            Command::Use(id) => Some(*id),
            _ => None,
        })
        .collect();
    let (wrong, own) = (
        pulled.iter().position(|&i| i == 0x7200_0012),
        pulled.iter().position(|&i| i == 0x7200_0002),
    );
    assert!(own.is_some(), "its own lever was pulled: {pulled:?}");
    assert!(wrong < own, "the nearer, wrong one first: {pulled:?}");
    assert!(
        !b.log().iter().any(|l| l.contains("would not open")),
        "{:?}",
        b.log()
    );
}

#[test]
fn rooms_behind_a_door_given_up_on_are_left_out_of_a_round_together_not_one_a_round() {
    // Four rooms in a row, a door between the second and the third that nothing opens.
    let cell = |i: u32| 0x01E3_0100 + i;
    let at = |i: u32| Place {
        cell: cell(i),
        x: 10.0 + 20.0 * f32::from(u16::try_from(i).expect("small")),
        y: -10.0,
        z: 0.0,
    };
    let rooms = (0..4_u32)
        .map(|i| RoomSpot {
            centre: at(i),
            cells: vec![cell(i)],
            neighbours: [i.checked_sub(1), (i < 3).then_some(i + 1)]
                .into_iter()
                .flatten()
                .collect(),
            span: 0.0,
        })
        .collect();
    let mut b = Beat::new(vec![]);
    b.rooms = Ok(Rooms {
        dungeon: 0x01E3,
        rooms,
        start: 0,
    });
    let door_at = |y: f32| Place {
        cell: cell(1),
        x: 40.0,
        y,
        z: 0.0,
    };
    b.doors.push(Door {
        id: 0x7200_0021,
        name: "Iron Door".into(),
        across: (door_at(-14.0), door_at(-6.0)),
        open: false,
        lever: None,
        picks: None,
        lever_only: None,
    });
    b.stand(at(0));
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    assert!(
        b.run_until(400.0, |b| b.hunt.progress().rounds >= 4),
        "{:?}",
        b.log()
    );
    // Given up on once, the rooms behind it are left out of a round together, not one a round:
    // one walk a round fails at it.
    let log = b.log();
    let rounds = log
        .iter()
        .filter(|l| l.contains("A round of the rooms"))
        .count();
    let failed = log
        .iter()
        .filter(|l| l.contains("did not work. Door_shut"))
        .count();
    assert!(
        failed <= rounds + 1,
        "{failed} walks failed in {rounds} rounds: {log:?}"
    );
    let written_off = log
        .iter()
        .filter(|l| l.contains("could not be reached"))
        .count();
    assert!(
        written_off <= rounds + 1,
        "one room named a round, the rest left with it: {written_off} in {rounds} rounds"
    );
    assert!(
        log.iter()
            .any(|l| l.contains("stands between rooms 2 and 3")),
        "{log:?}"
    );
}

/// The room a door stands in can reach out past the door: standing before it, the character is
/// already in the room behind by its cell, and is still on the near side.
#[test]
fn rooms_behind_a_shut_door_inside_the_next_room_are_left_out_together_too() {
    let cell = |i: u32| 0x01E3_0100 + i;
    let at = |i: u32| Place {
        cell: cell(i),
        x: 10.0 + 20.0 * f32::from(u16::try_from(i).expect("small")),
        y: -10.0,
        z: 0.0,
    };
    let rooms = (0..8_u32)
        .map(|i| RoomSpot {
            centre: at(i),
            cells: vec![cell(i)],
            neighbours: [i.checked_sub(1), (i < 7).then_some(i + 1)]
                .into_iter()
                .flatten()
                .collect(),
            span: 0.0,
        })
        .collect();
    let mut b = Beat::new(vec![]);
    b.rooms = Ok(Rooms {
        dungeon: 0x01E3,
        rooms,
        start: 0,
    });
    let door_at = |y: f32| Place {
        cell: cell(2),
        x: 44.0,
        y,
        z: 0.0,
    };
    b.doors.push(Door {
        id: 0x7200_0021,
        name: "Iron Door".into(),
        across: (door_at(-14.0), door_at(-6.0)),
        open: false,
        lever: None,
        picks: None,
        lever_only: None,
    });
    b.stops_before_doors = Some(1.0);
    b.stand(at(0));
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    assert!(
        b.run_until(400.0, |b| b.hunt.progress().rounds >= 1),
        "{:?}",
        b.log()
    );
    let log = b.log();
    let failed = log
        .iter()
        .filter(|l| l.contains("did not work. Door_shut"))
        .count();
    assert!(failed <= 3, "{failed} walks failed: {log:?}");
}

/// A blow at the character from `name`, the server's word alone.
fn blow_from(name: &str, other: Option<u32>) -> pyreal_plugin_api::CombatEvent {
    pyreal_plugin_api::CombatEvent::Damage {
        side: pyreal_plugin_api::combat::Side::Taken,
        other,
        name: name.into(),
        amount: 10,
        damage_type: pyreal_plugin_api::combat::DamageType::Slash,
        critical: false,
        share: None,
        location: None,
        spell: None,
    }
}

#[test]
fn a_patrol_lets_go_of_its_walk_and_starts_none_while_a_monster_it_cannot_place_strikes() {
    let mut b = patrol(HuntSettings::default());
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    assert!(
        b.run_until(30.0, |b| !b.walks().is_empty()),
        "{:?}",
        b.log()
    );
    b.run_for(1.0);
    let walks = b.walks().len();
    // Struck every second for six seconds by a Tusker Slave the field doesn't hold.
    for i in 0..6 {
        b.fight
            .event(blow_from("Tusker Slave", (i % 2 == 0).then_some(0x7777)));
        b.run_for(1.0);
    }
    let log = b.log();
    assert!(
        log.iter()
            .any(|l| l.starts_with("Hunting an area let go of walking")),
        "{log:?}"
    );
    assert_eq!(b.walks().len(), walks, "{log:?}");
    assert!(log.iter().any(|l| {
        l
        == "Auto-Combat: Tusker Slave is hitting you but can't be seen, so automation stands still."
    }));
    // The blows stop: the patrol walks on.
    assert!(
        b.run_until(15.0, |b| b.walks().len() > walks),
        "{:?}",
        b.log()
    );
}

/// A place in a dungeon of another landblock, far from where the tests stand.
fn dungeon(x: f32) -> Place {
    Place {
        cell: 0x0285_0100,
        x,
        y: 20.0,
        z: 0.0,
    }
}

#[test]
fn a_named_portal_point_uses_no_other_portal_and_stops_when_the_route_goes_on_far_off() {
    let route = Arc::new(Route {
        name: "Down".into(),
        kind: RouteKind::Once,
        points: vec![
            Waypoint::Portal {
                at: Beat::off(5.0, 0.0),
                name: "Portal to the Mine".into(),
                spot: None,
            },
            Waypoint::Walk(dungeon(30.0)),
        ],
    });
    let mut b = Beat::new(vec![]);
    b.portals.push(Portal {
        id: 0x7100_0002,
        name: "Portal to Somewhere Else".into(),
        at: Beat::off(6.0, 0.0),
        to: dungeon(30.0),
    });
    route_on(&mut b, route);
    // Looked for by name for the minute RynthAi gives a portal, then stopped: the next point is
    // far off.
    b.run_for(75.0);
    assert!(!b.commands().contains(&Command::Use(0x7100_0002)));
    assert!(
        b.log().iter().any(|l| l.contains("so the route stopped")),
        "{:?}",
        b.log()
    );
    assert!(b.walks().iter().all(|p| p.cell >> 16 != 0x0285));
}

/// The game's data for the area check: landblock 0x0285 a dungeon with cells where
/// [`dungeon`] puts its places, and the land round [`HERE`](crate::sample_combat::HERE).
fn learn_blocks(b: &Beat) {
    b.hunt.learn_block(
        0x0285,
        Some(Landblock {
            dungeon: true,
            flat: true,
            cells: vec![dungeon(30.0), dungeon(60.0)],
        }),
    );
    for block in [0xA9B4, 0xA8B2] {
        b.hunt.learn_block(block, Some(Landblock::default()));
    }
}

/// Most of a large dungeon stands past its own landblock: a point there is the dungeon's too. A
/// character put outdoors by a death waits rather than walking across the world to it, and one
/// over real land is walked to.
#[test]
fn a_route_deep_in_a_large_dungeon_waits_for_a_character_put_outdoors() {
    // The Singularity Bore: its landblock is 0x0291, and this point of it falls in 0x028F.
    let deep = |x: f32| crate::Place {
        cell: 0x028F_0011,
        x,
        y: 183.75,
        z: -18.0,
    };
    let cell = crate::Place {
        cell: 0x0291_0154,
        x: 60.0,
        y: -200.0,
        z: -18.0,
    };
    for sea in [true, false] {
        let mut b = Beat::new(vec![]);
        let route = Route {
            name: "Bore".into(),
            kind: RouteKind::Circular,
            points: vec![Waypoint::Walk(deep(62.75)), Waypoint::Walk(deep(50.0))],
        };
        // The client asks from its first frame, and reads a few landblocks a frame, so the route
        // is on before any is known.
        assert!(b.hunt.blocks_wanted().is_empty());
        route_on(&mut b, Arc::new(route));
        for _ in 0..200 {
            b.run(1);
            for block in b.hunt.blocks_wanted().into_iter().take(8) {
                let bore = block == 0x0291;
                let land = Landblock {
                    dungeon: bore,
                    flat: sea || bore,
                    cells: if bore { vec![cell] } else { Vec::new() },
                };
                b.hunt.learn_block(block, Some(land));
            }
        }
        assert_eq!(b.walks().is_empty(), sea, "{:?}", b.log());
        let said = b.log().iter().any(|l| l.contains("dungeon 0x0291"));
        assert_eq!(said, sea, "{:?}", b.log());
    }
}

/// RynthAi holds a route whose point is in another area, looks along it for a point here and
/// carries on from it, else waits and says what to do (`AreaCarryOnIntoDungeon`,
/// `AreaNoneHereLandscape`). Pyreal stopped such a route for good.
#[test]
fn a_route_for_somewhere_else_goes_on_from_its_point_here_or_waits() {
    let here = Beat::off(10.0, 0.0);
    let route = Arc::new(Route {
        name: "Two places".into(),
        kind: RouteKind::Once,
        points: vec![Waypoint::Walk(dungeon(30.0)), Waypoint::Walk(here)],
    });
    let mut b = Beat::new(vec![]);
    learn_blocks(&b);
    route_on(&mut b, route);
    assert!(
        b.run_until(30.0, |b| b.here().across(&here) <= 1.5),
        "{:?}",
        b.log()
    );

    let away = Arc::new(Route {
        name: "Mine".into(),
        kind: RouteKind::Circular,
        points: vec![Waypoint::Walk(dungeon(30.0)), Waypoint::Walk(dungeon(60.0))],
    });
    let mut b = Beat::new(vec![]);
    learn_blocks(&b);
    route_on(&mut b, away);
    b.run_for(30.0);
    assert!(b.walks().is_empty(), "{:?}", b.walks());
    let said: Vec<String> = b
        .log()
        .into_iter()
        .filter(|l| l.contains("nothing ahead on it is where you are"))
        .collect();
    assert_eq!(said.len(), 1, "said once: {:?}", b.log());
    assert!(
        said[0].contains("dungeon 0x0285")
            && said[0].contains("load a route for here")
            && !said[0].contains("Patrol"),
        "{said:?}"
    );
    assert!(
        !b.hunt.area_hold_offers_patrol(),
        "no Patrol on the landscape"
    );
    assert!(
        !b.hunt.route_finished(),
        "the route waits rather than stopping"
    );
}

#[test]
fn boost_nav_priority_walks_the_route_past_a_monster_without_fighting_it() {
    for boost in [false, true] {
        let mut b = Beat::new(vec![Beat::at(0x8000_0001, "Drudge", Beat::off(8.0, 3.0))]);
        b.hunt.set_settings(HuntSettings {
            boost_nav: boost,
            ..HuntSettings::default()
        });
        let end = Beat::off(30.0, 0.0);
        let route = Arc::new(Route {
            name: "Past".into(),
            kind: RouteKind::Once,
            points: vec![Waypoint::Walk(Beat::off(15.0, 0.0)), Waypoint::Walk(end)],
        });
        route_on(&mut b, route);
        assert!(
            b.run_until(60.0, |b| b.here().across(&end) <= 1.5),
            "{:?}",
            b.log()
        );
        assert_eq!(struck(&b).is_empty(), boost, "{:?}", struck(&b));
        // The fight it skipped is said once, as RynthAi's notice (`NoteBoostNavSkip`).
        let said = b
            .fight
            .world
            .told
            .iter()
            .filter(|l| l.as_str() == crate::controller::BOOST_NAV_NOTICE)
            .count();
        assert_eq!(said, usize::from(boost), "{:?}", b.fight.world.told);
    }
}

/// A ring of four rooms (0 to 3), a closet off room 0 (4) and a passage of four rooms off room 2
/// (5 to 8), one dungeon cell to a room.
fn ring_with_dead_ends(last_span: f32) -> Rooms {
    let joins: [&[u32]; 9] = [
        &[1, 3, 4],
        &[0, 2],
        &[1, 3, 5],
        &[2, 0],
        &[0],
        &[2, 6],
        &[5, 7],
        &[6, 8],
        &[7],
    ];
    Rooms {
        dungeon: 0x01E3,
        rooms: (0..9_u32)
            .map(|i| RoomSpot {
                centre: Place {
                    cell: 0x01E3_0100 + i,
                    x: f32::from(u8::try_from(i).unwrap()) * 10.0,
                    y: 0.0,
                    z: 0.0,
                },
                cells: vec![0x01E3_0100 + i],
                neighbours: joins[i as usize].to_vec(),
                span: if i == 8 { last_span } else { 5.0 },
            })
            .collect(),
        start: 0,
    }
}

#[test]
fn a_patrol_leaves_out_small_dead_ends_as_rynthai_does() {
    let rooms = ring_with_dead_ends(5.0);
    let out = |coverage, cells, look_in| {
        rooms
            .left_out(coverage, cells, look_in)
            .into_iter()
            .collect::<Vec<_>>()
    };
    // The closet, and the end of the long passage once only two cells are left ahead.
    assert_eq!(out(Coverage::Patrol, 2, 10.0), [4, 7, 8]);
    assert_eq!(out(Coverage::Sweep, 2, 10.0), [4, 7, 8]);
    assert_eq!(out(Coverage::Patrol, 10, 10.0), [4, 5, 6, 7, 8]);
    assert!(out(Coverage::Patrol, 0, 10.0).is_empty());
    assert_eq!(out(Coverage::Loops, 0, 10.0), [4, 5, 6, 7, 8]);
    assert!(out(Coverage::Everything, 10, 10.0).is_empty());
    // A big room at the end keeps the whole way to it.
    let big = ring_with_dead_ends(20.0);
    assert_eq!(
        big.left_out(Coverage::Patrol, 10, 10.0)
            .into_iter()
            .collect::<Vec<_>>(),
        [4]
    );
    // The rooms left out are not in the round.
    let skip = rooms.left_out(Coverage::Patrol, 10, 10.0);
    let round = rooms.tour_but(
        0,
        &std::collections::BTreeSet::new(),
        Coverage::Patrol,
        20.0,
        &skip,
    );
    assert_eq!(round.len(), 3, "{round:?}");
}

#[test]
fn a_dungeon_with_no_loop_is_walked_along_its_longest_way() {
    // 0 - 1 - 2 - 3 - 4, with a closet (5) off room 2.
    let mut rooms = ring_with_dead_ends(5.0);
    rooms.rooms.truncate(6);
    for (i, joins) in [&[1][..], &[0, 2], &[1, 3, 5], &[2, 4], &[3], &[2]]
        .into_iter()
        .enumerate()
    {
        rooms.rooms[i].neighbours = joins.to_vec();
    }
    let out = rooms.left_out(Coverage::Patrol, 10, 10.0);
    assert_eq!(out.len(), 1, "{out:?}");
}

#[test]
fn with_auto_unlock_off_no_lockpick_is_used_on_a_door() {
    let mut b = through_a_door(false, Some(1));
    b.hunt.set_settings(HuntSettings {
        unlock: false,
        ..HuntSettings::default()
    });
    b.give_lockpick();
    b.run_for(60.0);
    assert!(
        !b.commands()
            .iter()
            .any(|c| matches!(c, Command::UseOn { .. })),
        "{:?}",
        b.commands()
    );
    let said = "it stayed shut and Auto-Unlock Doors is off";
    assert!(b.log().iter().any(|l| l.contains(said)), "{:?}", b.log());
}

#[test]
fn the_patrol_waits_outside_a_dungeon_instead_of_roaming() {
    let mut b = patrol(HuntSettings {
        patrol: true,
        ..HuntSettings::default()
    });
    b.stand(HERE);
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    b.run_for(60.0);
    assert!(b.walks().is_empty(), "{:?}", b.walks());
    assert!(
        b.log()
            .iter()
            .any(|l| l.contains("Enter a dungeon to resume patrol.")),
        "{:?}",
        b.log()
    );
}

#[test]
fn the_patrol_goes_round_a_portal_and_leaves_out_a_room_it_stands_in() {
    let mut b = patrol(HuntSettings {
        patrol: true,
        ..HuntSettings::default()
    });
    let (rooms, _) = ring();
    let portal = rooms.rooms[3].centre;
    b.portals.push(Portal {
        id: 0x8000_0099,
        name: "Surface".into(),
        at: portal,
        to: LIFESTONE,
    });
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    assert!(
        b.run_until(400.0, |b| b.hunt.progress().rounds >= 1),
        "a round: {:?}",
        b.log()
    );
    let before = b.walks().len();
    assert!(
        b.run_until(400.0, |b| b.hunt.progress().rounds >= 2),
        "two rounds: {:?}",
        b.log()
    );
    let here = b.fight.world.obs.position.expect("placed");
    assert_eq!(here.cell >> 16, 0x01E3, "still in the dungeon");
    let after = b.walks().split_off(before);
    assert!(
        !after.iter().any(|p| p.across(&portal) <= 2.5),
        "no walk ends at the portal: {after:?}"
    );
}

#[test]
fn a_patrol_leaves_the_way_round_a_portal_to_the_client() {
    // It plans the way round. A walk that ends beside the portal is one into it.
    let hunt = || {
        patrol(HuntSettings {
            patrol: true,
            ..HuntSettings::default()
        })
    };
    let mut b = hunt();
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    b.run_for(60.0);
    let (first, second) = (b.walks()[0], b.walks()[1]);
    let portal = Place {
        x: (first.x + second.x) / 2.0,
        y: (first.y + second.y) / 2.0,
        ..first
    };
    let mut b = hunt();
    b.portals.push(Portal {
        id: 0x8000_0099,
        name: "Surface".into(),
        at: portal,
        to: LIFESTONE,
    });
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    b.run_for(60.0);
    let (rooms, _) = ring();
    let walks = b.walks();
    assert!(
        walks
            .iter()
            .all(|p| rooms.rooms.iter().any(|r| r.centre.across(p) < 0.1)),
        "to the rooms alone: {walks:?}"
    );
    assert!(
        b.commands()
            .iter()
            .any(|c| matches!(c, Command::Walk { .. })),
        "past the portal by itself: {:?}",
        b.log()
    );
}

/// A place indoors on the landblock the tests stand on, `z` metres up.
fn inside(east: f32, z: f32) -> Place {
    Place {
        cell: 0xA9B4_0105,
        x: 60.0 + east,
        y: 60.0,
        z,
    }
}

#[test]
fn a_point_on_another_level_is_neither_passed_over_nor_reached_from_under_it() {
    // RynthAi's `OtherLevel` (Tusker Cave on Mattekar, 2026-12-14): the walk "arrived" at points
    // of the room overhead by standing under them.
    let r = Arc::new(Route {
        name: "Levels".into(),
        kind: RouteKind::Once,
        points: vec![
            Waypoint::Walk(inside(0.2, 0.5)),
            Waypoint::Walk(inside(0.4, 6.5)),
            Waypoint::Walk(inside(30.0, 0.5)),
        ],
    });
    let mut b = Beat::new(vec![]);
    b.stand(inside(0.0, 0.5));
    route_on(&mut b, Arc::clone(&r));
    assert!(b.run_until(5.0, |b| b.hunt.next_point().is_some_and(|i| i > 0)));
    assert_eq!(
        b.hunt.next_point(),
        Some(1),
        "the dense skip stops under it: {:?}",
        b.log()
    );
    // The walk there ends at once where it began, under the point: not reached.
    b.run(3);
    assert_eq!(b.hunt.next_point(), Some(1), "{:?}", b.log());
    // A point with no height recorded is judged across the ground, as before.
    let flat = Arc::new(Route {
        name: "Flat".into(),
        kind: RouteKind::Once,
        points: vec![
            Waypoint::Walk(inside(0.2, 0.5)),
            Waypoint::Walk(inside(0.4, 0.0)),
            Waypoint::Walk(inside(30.0, 0.5)),
        ],
    });
    let mut b = Beat::new(vec![]);
    b.stand(inside(0.0, 0.5));
    route_on(&mut b, flat);
    assert!(b.run_until(5.0, |b| b.hunt.next_point().is_some_and(|i| i > 0)));
    assert_eq!(b.hunt.next_point(), Some(2));
}

#[test]
fn the_patrols_point_passed_as_blocked_a_few_metres_off_counts_as_reached() {
    // RynthAi's `PatrolBlockedYd`: the host passes a patrol's walk point it is stuck within
    // 4 yards of; the hunt takes the walk's end there as the point reached.
    let blocked = |patrol: bool| {
        let settings = HuntSettings {
            arrive: 1.0,
            ..HuntSettings::default()
        };
        let mut b = Beat::with(crate::sample_combat::settings(), settings, vec![]);
        let point = Beat::off(20.0, 0.0);
        let r = Arc::new(Route {
            name: "the dungeon patrol".into(),
            kind: RouteKind::Once,
            points: vec![Waypoint::Walk(point), Waypoint::Walk(Beat::off(20.0, 30.0))],
        });
        b.short.push((point, 3.5));
        b.hunt.set_keep_point(patrol);
        route_on(&mut b, r);
        b.run_for(10.0);
        b.hunt.next_point()
    };
    assert_eq!(blocked(true), Some(1));
    assert_eq!(
        blocked(false),
        Some(0),
        "a player's route never passes it so"
    );
}

/// The cell a body is in can be one no room lists, right at a room's middle: walked through, the
/// room is visited all the same, and the walk there is not made again and again.
#[test]
fn a_room_walked_through_in_a_cell_no_room_lists_is_visited() {
    let mut b = patrol(HuntSettings::default());
    let (mut rooms, _) = ring();
    for r in &mut rooms.rooms[1..] {
        r.cells.clear();
    }
    b.rooms = Ok(rooms);
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    assert!(
        b.run_until(200.0, |b| b.hunt.progress().rounds == 1),
        "a round: {:?}",
        b.log()
    );
    let walks = b
        .log()
        .iter()
        .filter(|l| l.contains("walking through rooms") || l.contains("walking to room"))
        .count();
    assert!(walks <= 6, "{walks} walks: {:?}", b.log());
}

/// A walk through rooms that says it is there, short of the first, is not made for ever: the room
/// is given up on after Attempts and the round goes on.
#[test]
fn a_walk_through_rooms_that_never_comes_to_the_first_gives_it_up() {
    let mut b = patrol(HuntSettings::default());
    let (mut rooms, _) = ring();
    for r in &mut rooms.rooms[1..] {
        r.cells.clear();
        b.short.push((r.centre, 8.0));
    }
    b.rooms = Ok(rooms);
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    b.run_for(200.0);
    assert!(
        b.log().iter().any(|l| l.contains("could not be reached")),
        "{:?}",
        b.log()
    );
}

/// Rooms given up on wait out the revisit time: the rounds meanwhile say what they walked, and
/// for how long, without counting those rooms as visited.
#[test]
fn a_round_counts_no_room_given_up_on_as_visited() {
    let mut b = patrol(HuntSettings::default());
    // No walk gets to three of the rooms.
    let far = Place {
        x: 55.0,
        y: -25.0,
        ..ring().1
    };
    b.stuck = vec![(far, 25.0)];
    b.switch(BotFeature::Combat, true).expect("allowed");
    b.switch(BotFeature::CombatRoam, true).expect("allowed");
    b.run_for(600.0);
    let rounds: Vec<String> = b
        .log()
        .into_iter()
        .filter(|l| l.contains("rooms and came back"))
        .collect();
    assert!(rounds.len() >= 2, "{:?}", b.log());
    for l in &rounds {
        assert!(l.contains("Visited 3 of 6 rooms"), "{rounds:?}");
        assert!(l.contains("3 could not be reached"), "{rounds:?}");
    }
}
