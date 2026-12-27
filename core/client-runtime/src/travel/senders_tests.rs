//! People who send a character on when talked to, on a journey and talked to by hand.
use pyreal_navigation::{Journey, Leg, PortalWorld, Requirement};
use pyreal_primitives::{Frame, Quat, Vec3};

use super::*;

const KEEPER: &str = "Aun Firanauri the Gate Keeper";
const ID: ObjectId = ObjectId(0x7000_0042);

fn at(cell: u32, x: f32, y: f32, z: f32) -> Position {
    Position::new(CellId(cell), Frame::new(Vec3::new(x, y, z), Quat::IDENTITY))
}

/// Beside the Gate Keeper, at the foot of the small plateau of Timaru.
fn beside() -> Position {
    at(0x1DB6_0016, 75.0, 134.0, 90.0)
}

/// Aun Mareura the Collector, on the plateau.
fn collector() -> Position {
    at(0x1DB6_0033, 154.257, 66.701, 120.005)
}

fn keeper(t: &Travel) -> pyreal_navigation::PortalEdge {
    let near = t.senders_near(&beside());
    let e = near.iter().find(|e| e.name == KEEPER);
    (*e.expect("the Gate Keeper")).clone()
}

fn seen(e: &pyreal_navigation::PortalEdge) -> PortalSeen {
    PortalSeen {
        id: ID,
        no_recall: true,
        sender: true,
        sighting: PortalSighting {
            wcid: e.wcid,
            name: e.name.clone(),
            position: e.from,
        },
    }
}

fn eor() -> Travel {
    let mut t = Travel::new(StoreFiles::default());
    t.planning = Some(Planning::held());
    t.note_server(Some(PortalWorld::Eor));
    t
}

/// A journey to Aun Mareura at its talk with the Gate Keeper.
fn at_the_keeper() -> Travel {
    let mut t = eor();
    let edge = keeper(&t);
    let target = TravelTarget::Place(collector());
    let mut trip = Trip::new(1, Purpose::Go, target, TravelAllow::default(), 0.0, 0.0);
    trip.goal = Some(collector());
    trip.journey = Some(Journey {
        legs: vec![
            Leg::Portal { edge: edge.clone() },
            Leg::Walk { to: collector() },
        ],
        seconds: 30.0,
    });
    trip.step = Some(Step::Approach { portal: edge.from });
    t.trip = Some(trip);
    t
}

/// Frames twice a second until `until`, the body at `p`: how often the Gate Keeper is talked to.
fn frames(t: &mut Travel, p: &Position, until: f64) -> usize {
    let mut out = Vec::new();
    while t.wall < until {
        t.wall += 0.5;
        t.trip_frame(p, true, &mut out);
    }
    out.iter()
        .filter(|c| matches!(c, TravelCommand::Use(id) if *id == ID))
        .count()
}

fn retired(t: &Travel) -> Vec<&str> {
    let edges = t.portals.portals().iter();
    edges
        .filter(|e| e.source == EdgeSource::Hint)
        .filter_map(|e| e.retired.as_deref())
        .collect()
}

#[test]
fn a_person_is_known_beside_a_servers_own_table_and_named_when_they_refused() {
    let mut t = eor();
    let table = "dereth-navigation-store\t1\nworld\tW\n\
        portal\tpublished\t2068\tDrudge Hideout\t0xA9B30002 5.4 29.5 94.0\t0x019E0114 10.0 -40.0 0.0\t0\t0\t0\t-\t-\t-\n";
    assert_eq!(t.set_published(table), Ok(1));
    let edge = keeper(&t);
    assert!(t
        .portals
        .routable(Some(1))
        .iter()
        .any(|e| e.name == KEEPER && e.is_sender()));
    let mut refused = edge;
    refused.retired = Some("no".into());
    assert_eq!(
        t.no_way_told(Some(NoWay::Refused(Box::new(refused.clone())))),
        format!("no_path:refused:not sent on:{KEEPER}")
    );
    refused.requires = vec![Requirement::Closed];
    assert_eq!(
        t.no_way_told(Some(NoWay::Refused(Box::new(refused)))),
        format!("no_path:refused:closed:{KEEPER}")
    );
}

#[test]
fn a_journey_talks_to_a_person_once_and_goes_on_from_where_they_send_it() {
    let mut t = at_the_keeper();
    t.sighted = vec![seen(&keeper(&t))];
    // A speech longer than a portal's wait is heard out.
    assert_eq!(frames(&mut t, &beside(), PORTAL_WAIT + 10.0), 1);
    assert!(retired(&t).is_empty());
    let up = at(0x1DB6_0025, 98.5, 98.1, 120.0);
    frames(&mut t, &up, PORTAL_WAIT + 11.0);
    assert!(t.take_events().iter().any(|e| matches!(
        e,
        TravelEvent::Learned { what: Learned::Portal { name, .. }, .. } if name == KEEPER
    )));
    let trip = t.trip.as_ref().expect("the journey goes on");
    assert_eq!(trip.stats.portal_uses, 1);
    assert_eq!(trip.stats.refusals, 0);
}

#[test]
fn a_person_who_sends_nobody_on_is_remembered_and_another_way_is_asked_for() {
    let mut t = at_the_keeper();
    t.sighted = vec![seen(&keeper(&t))];
    assert_eq!(frames(&mut t, &beside(), SENDER_WAIT + 5.0), 1, "once");
    assert_eq!(retired(&t).len(), 1);
    match t.planning.as_ref().and_then(Planning::last_asked) {
        Some(Job::Journey { portals, .. }) => {
            assert!(!portals.is_empty() && portals.iter().all(|e| e.name != KEEPER));
        }
        other => panic!("planned again: {other:?}"),
    }
}

#[test]
fn nobody_else_standing_there_is_talked_to() {
    let mut t = at_the_keeper();
    // A portal beside the place, and no Gate Keeper.
    t.sighted = vec![PortalSeen {
        id: ID,
        no_recall: false,
        sender: false,
        sighting: PortalSighting {
            wcid: Some(1),
            name: "Another Portal".into(),
            position: beside(),
        },
    }];
    assert_eq!(frames(&mut t, &beside(), 1.0), 0);
    assert_eq!(retired(&t), [format!("{KEEPER} is not there")]);
    assert!(t.trip.is_some(), "another way is asked for");
}

#[test]
fn a_person_is_found_by_name_where_they_are_listed_whatever_their_number() {
    let t = eor();
    let near = t.senders_near(&beside());
    let named = |name: &str, p: &Position| sender_at(&near, name, p).map(|e| e.wcid);
    assert_eq!(named(&KEEPER.to_uppercase(), &beside()), Some(Some(11_406)));
    assert_eq!(named("Aun Mareura the Collector", &beside()), None);
    assert_eq!(
        named(KEEPER, &at(0x1DB6_0001, 5.0, 5.0, 90.0)),
        None,
        "elsewhere"
    );
}

#[test]
fn a_person_talked_to_by_hand_is_learned_only_where_they_are_known_to_send() {
    let talk = |landing: Position| {
        let mut t = eor();
        let e = keeper(&t);
        let s = seen(&e).sighting;
        t.portals.learn_refusal(&s, "no", 1);
        t.portal_used(seen(&e), "Tester", 1.0);
        t.watch_outside_use(Some(&beside()), true, 2.0);
        t.watch_outside_use(Some(&beside()), false, 6.0);
        t.watch_outside_use(Some(&landing), true, 9.0);
        retired(&t).is_empty()
    };
    assert!(talk(at(0x1DB6_0025, 98.5, 98.1, 120.0)), "open again");
    // They only talked, and a recall came after.
    assert!(!talk(at(0xA9B4_0011, 40.0, 20.0, 94.0)));
}
