use pyreal_primitives::Position;

use super::{file_name, step_words, At, End, Kind, Picked, RouteEdit, Step, PORTAL_CLASS};
use crate::places;

fn at(ns: f64, ew: f64) -> Position {
    places::from_coords(ns, ew, 0.0).expect("a place on the land")
}

/// A metre north of 42N 33E, `n` times over, in map units.
fn north(n: f64) -> f64 {
    42.0 + n / places::UNIT
}

fn kinds(r: &RouteEdit) -> Vec<Kind> {
    r.points().iter().map(Kind::of).collect()
}

#[test]
fn steps_are_added_where_asked_and_keep_their_numbers_through_moves_and_deletes() {
    let mut r = RouteEdit::default();
    let a = r.add(&Step::Point, &at(north(0.0), 33.0), At::End).unwrap();
    let c = r
        .add(&Step::Point, &at(north(20.0), 33.0), At::End)
        .unwrap();
    let b = r
        .add(&Step::Pause(3000), &at(north(10.0), 33.0), At::Before(c))
        .unwrap();
    let d = r
        .add(
            &Step::Chat("/say hi".into()),
            &at(north(20.0), 33.0),
            At::After(c),
        )
        .unwrap();
    assert_eq!(r.ids(), &[a, b, c, d]);
    assert_eq!(
        kinds(&r),
        [Kind::Point, Kind::Pause, Kind::Point, Kind::Chat]
    );
    assert!(r.dirty);

    r.move_by(&[d], -2);
    assert_eq!(r.ids(), &[a, d, b, c]);
    r.move_by(&[a, d], -1); // already at the top: nothing moves
    assert_eq!(r.ids(), &[a, d, b, c]);
    r.move_by(&[a, d], 1);
    assert_eq!(r.ids(), &[b, a, d, c]);

    r.duplicate(&[a]);
    assert_eq!(r.points().len(), 5);
    assert_eq!(r.ids()[..2], [b, a]);
    assert_eq!(r.points()[2], r.points()[1]);

    r.remove(&[a, c]);
    assert_eq!(r.points().len(), 3);
    assert!(r.index_of(a).is_none() && r.index_of(c).is_none());
    assert!(r.can_undo());
    r.undo();
    assert_eq!(r.points().len(), 5);
    assert_eq!(r.index_of(c), Some(4));
}

#[test]
fn a_steps_fields_are_edited_in_place() {
    let mut r = RouteEdit::default();
    let w = r.add(&Step::Pause(1000), &at(42.0, 33.0), At::End).unwrap();
    let c = r
        .add(&Step::Chat("/say a".into()), &at(42.0, 33.0), At::End)
        .unwrap();
    let j = r
        .add(
            &Step::Jump {
                heading: 10.0,
                ms: 300,
                shift: false,
            },
            &at(42.0, 33.0),
            At::End,
        )
        .unwrap();
    let p = r.add(&Step::Point, &at(42.0, 33.0), At::End).unwrap();
    r.set_pause(w, 5000);
    r.set_chat(c, "  /say b \n");
    r.set_jump(j, -90.0, 2000, true);
    r.move_to(p, &at(43.0, 34.0));
    let pts = r.points();
    assert_eq!(pts[0].get("ms").as_i64(), Some(5000));
    assert_eq!(pts[1].get("text").as_str(), Some("/say b"));
    assert_eq!(pts[2].get("heading").as_f64(), Some(270.0));
    assert_eq!(pts[2].get("ms").as_f64(), Some(1000.0));
    assert_eq!(pts[2].get("shift").as_bool(), Some(true));
    let (ns, ew) = super::coords_of(&pts[3]).unwrap();
    assert!((ns - 43.0).abs() < 1e-6 && (ew - 34.0).abs() < 1e-6);
    assert_eq!(step_words(&pts[0]), ("Wait".into(), "5 seconds".into()));
    assert!(step_words(&pts[2]).1.contains("270"));
}

#[test]
fn a_route_written_after_edits_keeps_every_field_it_did_not_edit() {
    let text = "uTank2 NAV 1.2\r\n1\r\n4\r\n\
                1\r\n95.4\r\n2.3\r\n0\r\n0\r\n2137530392\r\n\
                6\r\n-41.45\r\n87.3\r\n0\r\n0\r\nPortal to Mayoi\r\n14\r\nTrue\r\n-41.46\r\n87.31\r\n0\r\n\
                7\r\n-41.4\r\n87.2\r\n0\r\n0\r\nTown Crier\r\n37\r\nFalse\r\n-41.41\r\n87.21\r\n0\r\n\
                0\r\n-41.3\r\n87.1\r\n0\r\n0\r\n";
    let mut r = RouteEdit::default();
    r.open_text("Mayoi.nav", text).unwrap();
    assert_eq!(r.end(), End::Loop);
    assert_eq!(
        r.text().unwrap(),
        text,
        "opened and written untouched, it is the same file"
    );
    let last = r.ids()[3];
    r.add(&Step::Recall(2931), &at(42.0, 33.0), At::Before(last))
        .unwrap();
    r.set_end(End::Once);
    let again = crate::navfile::parse(&r.text().unwrap()).unwrap();
    let pts = again.get("points").as_list().unwrap();
    assert_eq!(again.get("kind").as_str(), Some("once"));
    assert_eq!(pts[0].get("id").as_i64(), Some(2_137_530_392));
    assert_eq!(pts[1].get("tie").as_bool(), Some(true));
    assert_eq!(pts[1].get("exit").get("ew").as_f64(), Some(-41.46));
    assert_eq!(pts[2].get("class").as_i64(), Some(37));
    assert_eq!(pts[3].get("spell").as_i64(), Some(2931));
    assert_eq!(pts[4].get("kind").as_str(), Some("point"));
}

#[test]
fn recording_takes_a_point_each_spacing_and_a_portal_step_for_a_portal_gone_through() {
    let mut r = RouteEdit::default();
    r.set_spacing(5.0);
    r.record(true);
    let mut now = 0.0;
    for m in 0..=12 {
        r.frame(&at(north(f64::from(m)), 33.0), now, false, None);
        now += 0.5;
    }
    // 0, 5 and 10 metres.
    assert_eq!(r.recording(), Some(3));

    // A jump added: nothing is taken while it is in the air.
    r.add(
        &Step::Jump {
            heading: 0.0,
            ms: 300,
            shift: false,
        },
        &at(north(12.0), 33.0),
        At::End,
    )
    .unwrap();
    r.frame(&at(north(18.0), 33.0), now, false, None);
    assert_eq!(r.points().len(), 4);
    r.frame(&at(north(19.0), 33.0), now + 2.0, false, None);
    assert_eq!(r.points().len(), 5);
    now += 3.0;

    // A portal stands by; the character goes through and comes out far away.
    let gate = Picked {
        id: 7,
        name: "Portal to Yaraq".into(),
        class: PORTAL_CLASS,
        at: Some(at(north(20.0), 33.0)),
    };
    r.frame(&at(north(20.0), 33.0), now, false, Some(gate));
    r.frame(&at(north(20.0), 33.0), now + 0.1, true, None);
    r.frame(&at(-21.0, -1.0), now + 3.0, false, None);
    let k = kinds(&r);
    assert_eq!(&k[k.len() - 3..], [Kind::Portal, Kind::Pause, Kind::Point]);
    let portal = &r.points()[k.len() - 3];
    assert_eq!(portal.get("name").as_str(), Some("Portal to Yaraq"));
    let exit = portal.get("exit");
    assert!((exit.get("ns").as_f64().unwrap() + 21.0).abs() < 1e-6);

    // A recall with no portal near leaves just the point.
    let before = r.points().len();
    r.frame(&at(10.0, 10.0), now + 10.0, false, None);
    assert_eq!(r.points().len(), before + 1);
    r.record(false);
    assert!(r.recording().is_none());
}

#[test]
fn tidy_takes_out_points_on_a_straight_line_and_keeps_corners_and_other_steps() {
    let mut r = RouteEdit::default();
    for m in [0.0, 5.0, 10.0, 15.0] {
        r.add(&Step::Point, &at(north(m), 33.0), At::End).unwrap();
    }
    r.add(&Step::Pause(1000), &at(north(15.0), 33.0), At::End)
        .unwrap();
    // A corner: east from the last point.
    r.add(
        &Step::Point,
        &at(north(15.0), 33.0 + 10.0 / places::UNIT),
        At::End,
    )
    .unwrap();
    r.tidy(1.0);
    assert_eq!(
        kinds(&r),
        [Kind::Point, Kind::Point, Kind::Pause, Kind::Point],
        "the two points between 0 and 15 metres are gone"
    );
    r.undo();
    assert_eq!(r.points().len(), 6);
}

#[test]
fn the_breadcrumb_trail_since_the_last_teleport_becomes_a_route_either_way() {
    let mut r = RouteEdit::default();
    r.frame(&at(10.0, 10.0), 0.0, false, None);
    for m in 0..=20 {
        r.frame(&at(north(f64::from(m)), 33.0), f64::from(m), false, None);
    }
    assert!(r.crumbs().len() > 3);
    let there = r.trail_places(false);
    let back = r.trail_places(true);
    assert!(there.len() >= 4, "{} places", there.len());
    assert!(
        places::distance(&there[0], &at(north(0.0), 33.0)) < 0.5,
        "starts after the teleport"
    );
    assert_eq!(back.first(), there.last());
    r.replace_with(&back, End::Once, "Made the way back");
    assert_eq!(r.points().len(), back.len());
    assert_eq!(r.end(), End::Once);
    r.set_crumbs(false);
    assert!(r.crumbs().is_empty());
}

#[test]
fn a_waypoint_fitted_in_goes_between_the_two_points_it_is_nearest_the_line_of() {
    let mut r = RouteEdit::default();
    let a = r.add(&Step::Point, &at(north(0.0), 33.0), At::End).unwrap();
    r.add(&Step::Point, &at(north(10.0), 33.0), At::End)
        .unwrap();
    r.add(
        &Step::Point,
        &at(north(10.0), 33.0 + 20.0 / places::UNIT),
        At::End,
    )
    .unwrap();
    let id = r.fit(&at(north(5.0), 33.0 + 1.0 / places::UNIT)).unwrap();
    assert_eq!(r.index_of(id), Some(1));
    assert_eq!(r.ids()[0], a);
}

#[test]
fn a_typed_name_becomes_a_file_name() {
    assert_eq!(file_name("Mayoi loop").unwrap(), "Mayoi loop.nav");
    assert_eq!(file_name(" ../x:y.nav ").unwrap(), "xy.nav");
    assert!(file_name(" .. ").is_err());
}

// ── The window's asks, carried out by the automation host ──

/// A folder of its own under the system's temporary folder, removed after.
struct Scratch(std::path::PathBuf);

impl Scratch {
    fn new(tag: &str) -> Self {
        let p = std::env::temp_dir().join(format!("pyreal-nav-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).expect("scratch folder");
        Self(p)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn stand(n: &mut crate::automation::Native, p: &Position) {
    n.world.obs.position = Some(pyreal_automation::Place {
        cell: p.cell.0,
        x: p.frame.origin.x,
        y: p.frame.origin.y,
        z: p.frame.origin.z,
    });
}

fn routes(s: &Scratch) -> std::path::PathBuf {
    s.0.join("RynthSuite/Thistledown/Nav")
}

#[test]
fn a_route_made_in_the_window_is_saved_followed_and_its_edits_reach_the_hunt() {
    use super::{NavAsk, NewStep};
    let s = Scratch::new("made");
    let mut n = crate::automation::Native::open(Some(&s.0), "Thistledown", "Mira");
    for m in [0.0, 10.0, 20.0] {
        stand(&mut n, &at(north(m), 33.0));
        n.nav_ask(NavAsk::Add(NewStep::Point, At::End));
    }
    assert_eq!(n.route_edit.points().len(), 3);
    // A new route steers nothing until it is saved.
    let first = n.route_edit.ids()[0];
    n.nav_ask(NavAsk::GoTo(first));
    assert!(n
        .route_edit
        .said
        .as_deref()
        .unwrap_or("")
        .starts_with("Save the route first"));
    assert!(n.hunt.route().is_none());

    n.nav_ask(NavAsk::SaveAs("Loop one".into()));
    let file = routes(&s).join("Loop one.nav");
    assert!(file.exists(), "saved in the Nav folder");
    assert_eq!(n.where_to_hunt.route.as_deref(), Some("Loop one.nav"));
    assert_eq!(n.hunt.route().map(|r| r.points.len()), Some(3));
    assert!(!n.route_edit.dirty);

    // Go here next, then an edit before it: the hunt keeps walking to the same step.
    let third = n.route_edit.ids()[2];
    n.nav_ask(NavAsk::GoTo(third));
    assert_eq!(n.hunt.next_point(), Some(2));
    n.nav_ask(NavAsk::Remove(vec![first]));
    assert_eq!(
        n.hunt.route().map(|r| r.points.len()),
        Some(2),
        "the edit reached the hunt"
    );
    assert_eq!(n.hunt.next_point(), Some(1), "still the same step");
    assert!(n.route_edit.dirty);
    n.nav_ask(NavAsk::Save);
    let text = std::fs::read_to_string(&file).expect("the file");
    assert_eq!(
        crate::navfile::parse(&text)
            .unwrap()
            .get("points")
            .as_list()
            .map(<[_]>::len),
        Some(2)
    );

    // Renamed, the hunt follows the new name; the next login opens it again.
    n.nav_ask(NavAsk::Rename("Loop two".into()));
    assert!(!file.exists() && routes(&s).join("Loop two.nav").exists());
    assert_eq!(n.where_to_hunt.route.as_deref(), Some("Loop two.nav"));
    drop(n);
    let mut n = crate::automation::Native::open(Some(&s.0), "Thistledown", "Mira");
    assert_eq!(n.route_edit.file.as_deref(), Some("Loop two.nav"));
    assert_eq!(n.route_edit.points().len(), 2);

    // Deleted, its steps stay open unsaved and nothing is hunted.
    n.nav_ask(NavAsk::Delete("Loop two.nav".into()));
    assert!(!routes(&s).join("Loop two.nav").exists());
    assert!(n.route_edit.file.is_none() && n.route_edit.dirty);
    assert_eq!(n.route_edit.points().len(), 2);
    assert!(n.where_to_hunt.route.is_none() && n.hunt.route().is_none());
}

#[test]
fn a_step_that_needs_an_object_says_what_to_select() {
    use super::{NavAsk, NewStep};
    let mut n = crate::automation::Native::open(None, "Thistledown", "Mira");
    n.nav_ask(NavAsk::Add(NewStep::Point, At::End));
    assert_eq!(
        n.route_edit.said.as_deref(),
        Some("Your character is not in the world.")
    );
    stand(&mut n, &at(42.0, 33.0));
    n.nav_ask(NavAsk::Add(NewStep::Portal, At::End));
    assert_eq!(
        n.route_edit.said.as_deref(),
        Some("Select the portal in the game first.")
    );
    n.nav_picked = Some(Picked {
        id: 9,
        name: "Portal to Yaraq".into(),
        class: PORTAL_CLASS,
        at: Some(at(42.0, 33.0)),
    });
    n.nav_ask(NavAsk::Add(NewStep::Portal, At::End));
    assert_eq!(kinds(&n.route_edit), [Kind::Portal]);
    n.nav_ask(NavAsk::Save);
    assert_eq!(
        n.route_edit.said.as_deref(),
        Some("There is no RynthSuite folder to keep routes in.")
    );
}
