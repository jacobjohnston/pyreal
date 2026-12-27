use super::super::route_edit::{PlannedStep, Spot};
use super::{LeaveOut, Stands, Trip};
use pyreal_navigation::{hubs::Hub, Recall};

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
                sender: false,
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
            "Arwic Portal led to an unexpected destination.".into(),
            None
        ))
    );
    // Its time ran out: the route went on with the next point near, or stopped.
    for ended in [false, true] {
        assert_eq!(
            from_portal(101.0, ended),
            Some((
                "Arwic Portal did not transport your character.".into(),
                Some(LeaveOut::Portal(at(100.0, 0.0)))
            ))
        );
    }
    let mut t = trip();
    t.look(Some(2), false, Some(at(5000.0, 0.0)), None);
    assert_eq!(
        t.look(Some(3), false, Some(at(5000.0, 0.0)), None),
        Some(("The recall led to an unexpected destination.".into(), None))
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
            "Arwic Portal denied entry. You must complete a quest to interact with that portal."
                .into(),
            None
        ))
    );
    assert_eq!(t.look(Some(1), true, None, no), None, "over already");
}

/// A gem or a command that takes the character nowhere is left out, each apart from the other.
#[test]
fn a_gem_or_a_command_that_did_nothing_is_left_out_of_the_next_plan() {
    let town = Recall::Hub(Hub::TownNetwork);
    let hall = at(9000.0, 0.0);
    let gem = PlannedStep::Item {
        name: "Stamped Town Network Gem".into(),
        recall: town,
        lands: hall,
    };
    let look = |steps: &[(PlannedStep, Spot)], step: usize, here: Spot| {
        let mut t = Trip::default();
        t.planned(steps);
        t.look(Some(step), false, Some(at(0.0, 0.0)), None);
        t.look(Some(step + 1), false, Some(here), None)
    };
    let by_gem = [(gem, at(0.0, 0.0)), (PlannedStep::Point, hall)];
    let by_command = [
        (PlannedStep::Chat("/tn".into()), at(0.0, 0.0)),
        (PlannedStep::Pause(20_000), hall),
        (PlannedStep::Point, hall),
    ];
    let out = |why: &str, item: bool| {
        let recall = town;
        Some((why.to_owned(), Some(LeaveOut::Recall { recall, item })))
    };
    let stayed = at(1.0, 0.0);
    assert_eq!(
        look(&by_gem, 0, stayed),
        out("The Stamped Town Network Gem did not work.", true)
    );
    assert_eq!(
        look(&by_command, 1, stayed),
        out("/tn did not work.", false)
    );
    assert_eq!(look(&by_gem, 0, hall), None);
    assert_eq!(look(&by_command, 1, hall), None);
}

/// A person who sends the character on is talked to once: with no teleport in the wait, or nobody
/// of the name standing there, the trip is planned again without them.
#[test]
fn a_person_who_does_not_send_the_character_on_is_left_out_of_the_next_plan() {
    let gate = at(100.0, 0.0);
    let trip = || {
        let mut t = Trip::default();
        let keeper = PlannedStep::Portal {
            name: "Aun Firanauri the Gate Keeper".into(),
            exit: at(150.0, 0.0),
            sender: true,
        };
        t.planned(&[(PlannedStep::Point, at(94.0, 0.0)), (keeper, gate)]);
        t
    };
    let mut t = trip();
    let near = Some(at(94.0, 0.0));
    assert_eq!(t.person(Some(0), near), None, "a walk");
    assert_eq!(t.person(Some(1), Some(at(0.0, 0.0))), None, "too far");
    let (name, stands) = t.person(Some(1), near).expect("the person");
    let who = (name.to_owned(), stands);
    let out = Some(LeaveOut::Portal(gate));
    // Talked to at 10 s: their speech has its time, and a pause begins it again.
    for (waits, now) in [(false, 0.0), (true, 10.0), (true, 39.0), (false, 40.0)] {
        assert_eq!(
            t.person_step(who.clone(), Stands::There, waits, now),
            None,
            "{now}"
        );
    }
    assert_eq!(t.person_step(who.clone(), Stands::There, true, 41.0), None);
    assert_eq!(
        t.person_step(who.clone(), Stands::There, true, 72.0),
        Some((
            "Aun Firanauri the Gate Keeper did not send your character on. Their reply in chat may explain why."
                .into(),
            out
        ))
    );
    // Not there: a moment to come into sight.
    let not_found = Some(("Aun Firanauri the Gate Keeper was not found.".into(), out));
    let mut t = trip();
    assert_eq!(t.person_step(who.clone(), Stands::Unseen, false, 0.0), None);
    assert_eq!(t.person_step(who.clone(), Stands::There, false, 3.0), None);
    assert_eq!(t.person_step(who.clone(), Stands::Unseen, false, 4.0), None);
    assert_eq!(
        t.person_step(who.clone(), Stands::Unseen, false, 10.0),
        not_found
    );
    // Someone else of the name is not talked to.
    assert_eq!(
        trip().person_step(who, Stands::Elsewhere, false, 0.0),
        not_found
    );
}
