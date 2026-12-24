//! RynthAi's `/ra dunnav-to` words and its walk-only trip's end (`DunNavToTests`).

use std::sync::Arc;

use pyreal_automation::{Route, RouteKind};

use super::*;

fn words(s: &str) -> Vec<String> {
    s.split_whitespace().map(str::to_owned).collect()
}

#[test]
fn the_words_an_object_or_a_cell_with_its_name() {
    assert_eq!(
        read_nav_to(&words("0x80123456")),
        Ok(NavToCmd {
            goal: NavToGoal::Object(0x8012_3456),
            walk_only: false,
            jump: false
        })
    );
    assert_eq!(
        read_nav_to(&words("12345")).map(|c| c.goal),
        Ok(NavToGoal::Object(12345))
    );
    assert_eq!(
        read_nav_to(&words("cell 009C0270 Big Bob walkonly")),
        Ok(NavToCmd {
            goal: NavToGoal::Cell(0x009C_0270, "Big Bob".into()),
            walk_only: true,
            jump: false
        })
    );
    assert_eq!(
        read_nav_to(&words("cell 0x009C0270 jump")).map(|c| (c.goal, c.jump)),
        Ok((NavToGoal::Cell(0x009C_0270, String::new()), true))
    );
    for bad in ["", "0", "nobody", "cell", "cell 009C0020", "cell 9C0270"] {
        assert_eq!(
            read_nav_to(&words(bad)),
            Err(DUN_NAV_TO_USAGE.into()),
            "'{bad}'"
        );
    }
}

#[test]
fn dunnav_takes_map_coordinates_north_then_east() {
    assert_eq!(
        read_nav_coords(&words("12.5, -34.2")).map(|c| c.goal),
        Ok(NavToGoal::Coords(12.5, -34.2))
    );
    for bad in ["", "12.5", "12.5N 34.2W", "cell 009C0270"] {
        assert_eq!(read_nav_coords(&words(bad)), Err(DUN_NAV_USAGE.into()));
    }
}

fn trip() -> WalkTrip {
    WalkTrip {
        route: Arc::new(Route {
            name: ROUTE_NAME.into(),
            kind: RouteKind::Once,
            points: Vec::new(),
        }),
        label: "'Big Bob'".into(),
        landblock: 0x009C,
        combat: true,
        looting: true,
        buffing: false,
        meta: false,
        run_was_on: false,
        begun: true,
    }
}

const GOING: TripFacts = TripFacts {
    ours: true,
    finished: false,
    running: true,
    route_on: true,
    landblock: Some(0x009C),
};

#[test]
fn the_trip_ends_arrived_stopped_turned_off_replaced_or_out_of_the_dungeon() {
    let t = trip();
    assert_eq!(trip_end(&t, GOING), None);
    assert_eq!(
        trip_end(
            &t,
            TripFacts {
                finished: true,
                ..GOING
            }
        ),
        Some("arrived")
    );
    assert_eq!(
        trip_end(
            &t,
            TripFacts {
                running: false,
                ..GOING
            }
        ),
        Some("the run was stopped")
    );
    assert_eq!(
        trip_end(
            &t,
            TripFacts {
                route_on: false,
                ..GOING
            }
        ),
        Some("Hunting a route was turned off")
    );
    assert_eq!(
        trip_end(
            &t,
            TripFacts {
                ours: false,
                ..GOING
            }
        ),
        Some("another route was loaded")
    );
    assert_eq!(
        trip_end(
            &t,
            TripFacts {
                landblock: Some(0x0289),
                ..GOING
            }
        ),
        Some("you left the dungeon")
    );
    assert_eq!(
        trip_end(
            &t,
            TripFacts {
                landblock: None,
                ..GOING
            }
        ),
        None,
        "no place known: it carries on"
    );

    // Before the walk is under way the run and the route walk are still being switched on.
    let fresh = WalkTrip {
        begun: false,
        ..trip()
    };
    assert_eq!(
        trip_end(
            &fresh,
            TripFacts {
                running: false,
                route_on: false,
                ..GOING
            }
        ),
        None
    );
    assert_eq!(
        trip_end(
            &fresh,
            TripFacts {
                ours: false,
                ..GOING
            }
        ),
        Some("another route was loaded")
    );

    assert_eq!(
        trip_start_line(&t),
        "Walk-only trip to 'Big Bob'. Combat on, looting on, buffing off, meta off and run off are remembered and all off for the walk."
    );
    assert_eq!(
        trip_end_line(&t, "arrived", true),
        "Walk-only trip to 'Big Bob' ended (arrived): combat on, looting on, buffing off, meta off as before, run stopped again."
    );
}

/// Alba on a walk-only trip under way, begun over fighting and looting, the run on or paused.
fn on_a_trip(paused: bool) -> super::super::Native {
    use super::super::Ask;
    let clock: Arc<dyn pyreal_automation::Clock> = Arc::new(pyreal_automation::FakeClock::new(
        pyreal_automation::WallTime {
            unix_ms: 1_796_040_000_000,
            utc_offset_secs: 0,
        },
    ));
    let mut n =
        super::super::Native::with(clock, pyreal_automation::Log::in_memory(), "Alba", None);
    n.carry_ask(Ask::Switch(BotFeature::Combat, true));
    n.carry_ask(Ask::Switch(BotFeature::Loot, true));
    if paused {
        n.carry_ask(Ask::Pause);
    }
    let t = trip();
    n.begin_walk_trip(t.route, t.landblock, t.label);
    n.asks.push(Ask::Switch(BotFeature::CombatRoute, true));
    n.asks.push(Ask::Resume);
    carry(&mut n);
    assert!(!n.engine.is_on(BotFeature::Combat) && !n.engine.is_on(BotFeature::Loot));
    n.trip_step(GOING);
    n
}

fn carry(n: &mut super::super::Native) {
    for a in std::mem::take(&mut n.asks) {
        n.carry_ask(a);
    }
}

#[test]
fn a_stop_in_the_middle_of_a_walk_only_trip_starts_nothing_again() {
    use super::super::Ask;
    type Stop = fn(&mut super::super::Native);
    let stops: [(&str, Stop); 3] = [
        ("Stop All", |n| n.carry_ask(Ask::StopAll)),
        ("the panic key", |n| n.carry_ask(Ask::Panic)),
        ("RynthSuite off", |n| {
            n.set_allowed(false);
            n.set_allowed(true);
        }),
    ];
    for (what, stop) in stops {
        for ours in [true, false] {
            let mut n = on_a_trip(false);
            stop(&mut n);
            n.trip_step(TripFacts {
                ours,
                running: false,
                route_on: false,
                ..GOING
            });
            carry(&mut n);
            assert!(!n.engine.any_on(), "{what}");
            assert!(n.kept.on.is_empty(), "{what}: {:?}", n.kept.on);
            assert!(!n.dun_nav_to.on_trip(), "{what}");
        }
    }
}

#[test]
fn a_logout_or_a_profile_in_the_middle_of_a_walk_only_trip_puts_the_switches_back() {
    for paused in [false, true] {
        let mut n = on_a_trip(paused);
        n.keep_automation();
        for f in [BotFeature::Combat, BotFeature::Loot] {
            assert!(n.kept_written.on.contains(&f), "{f:?} at the next login");
        }
        assert_eq!(n.kept_written.paused, paused, "the run as it was");
        let mut next = on_a_trip(false);
        next.carry_ask(super::super::Ask::StopAll);
        next.dun_nav_to = DunNavTo::default();
        next.go_on_from(&mut n);
        carry(&mut next);
        assert_eq!(next.kept.paused, paused, "the run as it was");
        for f in [BotFeature::Combat, BotFeature::Loot] {
            assert!(next.engine.is_on(f), "{f:?} with the new settings");
        }
    }
}

#[test]
fn a_walk_still_being_laid_is_dropped_when_everything_is_stopped() {
    use super::super::Ask;
    use pyreal_navigation::dungeon::{DunBuildRefusal, LaidRoute, RouteShape};
    for stop in [None, Some(Ask::StopAll), Some(Ask::Panic)] {
        let mut n = on_a_trip(false);
        n.dun_nav_to = DunNavTo::default();
        n.dun_nav_to.sent = Some(Sent {
            id: 7,
            cmd: read_nav_to(&words("cell 009C0105")).expect("read"),
            what: "'cell 009C0105'".into(),
            name: "cell 009C0105".into(),
            goal_cell: 0x009C_0105,
            landblock: 0x009C,
        });
        let stopped = stop.is_some();
        if let Some(a) = stop {
            n.carry_ask(a);
        }
        let mut outcome = PatrolOutcome::refused(DunBuildRefusal::NotReady, "");
        outcome.route = Some(Box::new(RouteAnswer::NavTo(NavToAnswer::Laid {
            route: LaidRoute::new(RouteShape::Once),
            cells: Vec::new(),
            start: 0x009C_0100,
            goal: 0x009C_0105,
            path_cells: 2,
        })));
        n.dun_nav_to_answered(7, &outcome);
        carry(&mut n);
        assert_eq!(n.engine.is_on(BotFeature::CombatRoute), !stopped);
    }
}
