use super::super::route_edit::{PlannedStep, Spot};
use super::Trip;

fn at(east: f64, north: f64) -> Spot {
    Spot {
        east,
        north,
        up: 0.0,
        cell: None,
    }
}

/// A walk to a portal, the portal to `(5000, 0)`, a recall to `(9000, 0)`, a portal whose way out
/// is not known, and the last walk.
fn trip() -> Trip {
    let portal = |name: &str, from: Spot, exit: Spot| {
        (
            PlannedStep::Portal {
                name: name.into(),
                exit,
            },
            from,
        )
    };
    let mut t = Trip::default();
    t.planned(&[
        (PlannedStep::Point, at(94.0, 0.0)),
        portal("Arwic Portal", at(100.0, 0.0), at(5000.0, 0.0)),
        (
            PlannedStep::Recall {
                spell: 2645,
                lands: Some(at(9000.0, 0.0)),
            },
            at(5000.0, 0.0),
        ),
        portal("Unknown Portal", at(9000.0, 0.0), at(9000.0, 0.0)),
        (PlannedStep::Point, at(9100.0, 0.0)),
    ]);
    t
}

/// RynthNav's `LandedWherePlanned`: a landing within 120 of the planned spot goes on, and one
/// farther off plans the trip again; `DriveIntoPortal`'s give-up leaves the portal out.
#[test]
fn a_trip_goes_on_from_the_planned_landing_and_is_planned_again_from_any_other() {
    let mut t = trip();
    let ok = [(0, 90.0), (1, 95.0), (2, 5110.0), (3, 9050.0), (4, 400.0)];
    for (step, east) in ok {
        let seen = t.look(Some(step), false, Some(at(east, 0.0)), None);
        assert_eq!(seen, None, "step {step}");
    }
    assert_eq!(t.look(Some(4), true, Some(at(9100.0, 0.0)), None), None);

    let from_portal = |east: f64, ended: bool| {
        let mut t = trip();
        t.look(Some(1), false, Some(at(100.0, 0.0)), None);
        let next = if ended { 1 } else { 2 };
        t.look(Some(next), ended, Some(at(east, 0.0)), None)
    };
    assert_eq!(
        from_portal(5130.0, false),
        Some((
            "Arwic Portal took you somewhere else than expected.".into(),
            None
        ))
    );
    // Its time ran out: the route went on with the next point near, or stopped.
    for ended in [false, true] {
        assert_eq!(
            from_portal(101.0, ended),
            Some((
                "Arwic Portal did not take you anywhere.".into(),
                Some(at(100.0, 0.0))
            ))
        );
    }
    let mut t = trip();
    t.look(Some(2), false, Some(at(5000.0, 0.0)), None);
    assert_eq!(
        t.look(Some(3), false, Some(at(5000.0, 0.0)), None),
        Some(("The recall did not take you where expected.".into(), None))
    );
}

/// RynthNav's `OnPortalRefused`: the server's refusal at a portal, and only at one.
#[test]
fn a_portal_that_refuses_the_character_has_the_trip_planned_again_at_once() {
    let mut t = trip();
    let no = Some("You must complete a quest to interact with that portal.");
    assert_eq!(t.look(Some(0), false, None, no), None);
    assert_eq!(
        t.look(Some(1), false, None, no),
        Some((
            "Arwic Portal turned you away. You must complete a quest to interact with that portal."
                .into(),
            None
        ))
    );
    assert_eq!(t.look(Some(1), true, None, no), None, "over already");
}
