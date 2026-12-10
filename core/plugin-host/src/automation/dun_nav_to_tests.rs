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
