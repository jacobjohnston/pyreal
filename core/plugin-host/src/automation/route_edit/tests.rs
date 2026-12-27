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

    // RynthAi's Move goes one place, whatever the count asked.
    r.move_by(&[d], -2);
    assert_eq!(r.ids(), &[a, b, d, c]);
    r.move_by(&[a, d], -1); // a is at the top and stays; d goes up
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
    r.frame(&at(north(18.5), 33.0), now + 0.6, false, None);
    assert_eq!(r.points().len(), 4, "held for 1.2 seconds at least");
    // Landed: the height has held still half a second, and the landing spot is taken at once.
    r.frame(&at(north(19.0), 33.0), now + 1.3, false, None);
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
    // RynthAi keeps the portal's own place, where the route uses it from.
    let exit = portal.get("exit");
    assert!((exit.get("ns").as_f64().unwrap() - north(20.0)).abs() < 1e-6);
    assert_eq!(
        r.points()[k.len() - 2].get("ms").as_i64(),
        Some(i64::from(super::PORTAL_PAUSE_MS))
    );
    assert!(r.told.iter().any(|l| l.contains("Portal to Yaraq")));

    // A recall with no portal selected leaves just the point, and a hint in chat.
    let before = r.points().len();
    r.frame(&at(10.0, 10.0), now + 10.0, false, None);
    assert_eq!(r.points().len(), before + 1);
    assert!(r.told.last().unwrap().contains("teleport"));
    r.record(false);
    assert!(r.recording().is_none());
    assert!(r.told.last().unwrap().starts_with("Recording stopped"));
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
    r.simplify(1.0, None);
    assert_eq!(
        kinds(&r),
        [Kind::Point, Kind::Point, Kind::Pause, Kind::Point],
        "the two points between 0 and 15 metres are gone"
    );
    r.undo();
    assert_eq!(r.points().len(), 6);
    assert_eq!(r.said.as_deref(), Some("2 steps are back."));
    // The step walked to next stays.
    let second = r.ids()[1];
    r.simplify(1.0, Some(second));
    assert_eq!(r.points().len(), 5);
    assert!(r.index_of(second).is_some());
}

#[test]
fn simplify_keeps_a_bend_wider_than_its_tolerance_and_its_tolerance_is_clamped() {
    // RynthAi's NavMapEditTests: a 3 metre bend survives 1 metre and goes at 5.
    let mut r = RouteEdit::default();
    for (n, e) in [(0.0, 0.0), (10.0, 3.0), (20.0, 0.0)] {
        r.add(
            &Step::Point,
            &at(north(n), 33.0 + e / places::UNIT),
            At::End,
        )
        .unwrap();
    }
    r.simplify(1.0, None);
    assert_eq!(r.points().len(), 3);
    r.simplify(5.0, None);
    assert_eq!(r.points().len(), 2);
    r.undo();
    r.simplify(100.0, None);
    assert_eq!(
        r.said.as_deref(),
        Some("Simplify at 10 meters took out 1 point.")
    );
}

#[test]
fn snap_to_path_puts_the_spot_on_the_nearest_leg_and_refuses_one_on_a_waypoint() {
    // RynthAi's TrySnapInsert: the spot itself is on the line, between the leg's ends.
    let mut r = RouteEdit::default();
    r.add(&Step::Point, &at(north(0.0), 33.0), At::End).unwrap();
    r.add(&Step::Point, &at(north(10.0), 33.0), At::End)
        .unwrap();
    let id = r.fit(&at(north(4.0), 33.0 + 2.0 / places::UNIT)).unwrap();
    assert_eq!(r.index_of(id), Some(1));
    let (ns, ew) = super::coords_of(&r.points()[1]).unwrap();
    assert!((ns - north(4.0)).abs() < 1e-9 && (ew - 33.0).abs() < 1e-9);
    let why = r
        .fit(&at(north(10.2), 33.0 + 3.0 / places::UNIT))
        .unwrap_err();
    assert!(why.contains("step 3"), "{why}");
    let mut lone = RouteEdit::default();
    lone.add(&Step::Point, &at(north(0.0), 33.0), At::End)
        .unwrap();
    assert!(lone.fit(&at(north(1.0), 33.0)).is_err());
}

#[test]
fn duplicate_puts_each_copy_after_its_own_step() {
    let mut r = RouteEdit::default();
    let a = r.add(&Step::Point, &at(north(0.0), 33.0), At::End).unwrap();
    let b = r
        .add(&Step::Pause(1000), &at(north(0.0), 33.0), At::End)
        .unwrap();
    let c = r.add(&Step::Point, &at(north(5.0), 33.0), At::End).unwrap();
    r.duplicate(&[a, c]);
    assert_eq!(
        kinds(&r),
        [
            Kind::Point,
            Kind::Point,
            Kind::Pause,
            Kind::Point,
            Kind::Point
        ]
    );
    assert_eq!(r.ids()[0], a);
    assert_eq!(r.ids()[2], b);
    assert_eq!(r.ids()[3], c);
}

#[test]
fn the_breadcrumb_trail_since_the_last_teleport_becomes_a_route_either_way() {
    let mut r = RouteEdit::default();
    assert!(!r.crumbs_on, "the trail starts off");
    r.frame(&at(10.0, 10.0), 0.0, false, None);
    r.frame(&at(north(5.0), 33.0), 1.0, false, None);
    assert!(r.crumbs().is_empty(), "nothing is laid while it is off");
    r.set_crumbs(true);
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
    r.new_route_of(&back, End::Once);
    assert_eq!(r.points().len(), back.len());
    assert_eq!(r.end(), End::Once);
    assert!(r.file.is_none() && r.dirty, "a new route, not saved");
    // Off, the trail stays as it is; Clear empties it.
    r.set_crumbs(false);
    assert!(!r.crumbs().is_empty());
    r.clear_crumbs();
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
    // An edit to a saved route writes its file, as RynthAi's TryAutoSaveNav does.
    assert!(!n.route_edit.dirty);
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
        Some("The RynthSuite folder is missing. Route operations are unavailable.")
    );
}

#[test]
fn a_chat_step_is_added_with_no_line_and_given_one_after() {
    use super::{NavAsk, NewStep};
    let mut n = crate::automation::Native::open(None, "Thistledown", "Mira");
    stand(&mut n, &at(42.0, 33.0));
    n.nav_ask(NavAsk::Add(NewStep::Chat(String::new()), At::End));
    assert_eq!(kinds(&n.route_edit), [Kind::Chat]);
    let id = n.route_edit.ids()[0];
    n.nav_ask(NavAsk::Chat(id, "/say hello".into()));
    assert_eq!(
        n.route_edit.points()[0].get("text").as_str(),
        Some("/say hello")
    );
}

#[test]
fn a_waypoint_picked_on_the_map_is_added_and_moved_there_and_can_be_undone() {
    let mut r = RouteEdit::default();
    let a = r.add(&Step::Point, &at(north(0.0), 33.0), At::End).unwrap();
    let w = r
        .add(&Step::Pause(3000), &at(north(10.0), 33.0), At::End)
        .unwrap();
    let b = r.add_on_map(&at(north(5.0), 33.0), At::After(a)).unwrap();
    assert_eq!(r.ids(), &[a, b, w]);
    assert_eq!(kinds(&r), [Kind::Point, Kind::Point, Kind::Pause]);
    r.undo();
    assert_eq!(r.ids(), &[a, w]);

    // A step moved keeps everything else it holds.
    let before = r.points()[1].clone();
    r.move_on_map(w, &at(north(30.0), 33.0));
    assert_eq!(r.said.as_deref(), Some("Step 2 moved."));
    assert_eq!(r.points()[1].get("ms"), before.get("ms"));
    assert_ne!(r.points()[1].get("position"), before.get("position"));
    r.undo();
    assert_eq!(r.points()[1], before);

    // Undo goes by the edit: a step added after the one on the map stays when that is undone.
    let m = r.add_on_map(&at(north(5.0), 33.0), At::End).unwrap();
    let later = r
        .add(&Step::Point, &at(north(40.0), 33.0), At::End)
        .unwrap();
    assert!(r.can_undo());
    r.undo();
    assert_eq!(r.points().len(), 3);
    assert!(r.index_of(m).is_none() && r.index_of(later).is_some());
    assert!(!r.can_undo());
}

#[test]
fn save_as_leaves_another_route_alone_until_replace_is_chosen() {
    use super::{NavAsk, NewStep};
    let s = Scratch::new("over");
    let mut n = crate::automation::Native::open(Some(&s.0), "Thistledown", "Mira");
    stand(&mut n, &at(north(0.0), 33.0));
    n.nav_ask(NavAsk::Add(NewStep::Point, At::End));
    n.nav_ask(NavAsk::SaveAs("Keep me".into()));
    let file = routes(&s).join("Keep me.nav");
    let kept = std::fs::read_to_string(&file).expect("the first route");

    n.nav_ask(NavAsk::New);
    for m in [10.0, 20.0] {
        let (east, north, up) = places::global(&at(north(m), 33.0));
        n.nav_ask(NavAsk::AddOnMap(
            super::Spot {
                east,
                north,
                up,
                cell: None,
            },
            At::End,
        ));
    }
    assert_eq!(n.route_edit.points().len(), 2);
    n.nav_ask(NavAsk::SaveAs("keep ME".into()));
    assert_eq!(
        n.route_edit.said.as_deref(),
        Some("There is already a route Keep me. Choose Replace to write over it.")
    );
    assert_eq!(std::fs::read_to_string(&file).unwrap(), kept);
    assert!(n.route_edit.file.is_none() && n.route_edit.dirty);

    n.nav_ask(NavAsk::SaveOver("keep ME".into()));
    assert_eq!(n.route_edit.file.as_deref(), Some("Keep me.nav"));
    assert_ne!(std::fs::read_to_string(&file).unwrap(), kept);
    let old: Vec<_> = std::fs::read_dir(routes(&s).join("Deleted"))
        .expect("the Deleted folder")
        .map(|e| std::fs::read_to_string(e.unwrap().path()).unwrap())
        .collect();
    assert_eq!(old, [kept]);

    // Its own name again is a plain save.
    n.nav_ask(NavAsk::SaveAs("Keep me".into()));
    assert_eq!(
        n.route_edit.said.as_deref(),
        Some("Saved 2 waypoints to Keep me.nav.")
    );
}

/// Navigate's plan becomes a new route walked once and not saved: its points, a portal with its
/// name and exit, a recall with its spell, in order; the route that was open keeps its file.
#[test]
fn a_planned_route_opens_unsaved_with_each_step_in_order() {
    use super::{NavAsk, NewStep, PlannedStep, Spot};
    let s = Scratch::new("planned");
    let mut n = crate::automation::Native::open(Some(&s.0), "Thistledown", "Mira");
    stand(&mut n, &at(north(0.0), 33.0));
    n.nav_ask(NavAsk::Add(NewStep::Point, At::End));
    n.nav_ask(NavAsk::SaveAs("Mine".into()));
    let kept = std::fs::read_to_string(routes(&s).join("Mine.nav")).expect("the saved route");

    let spot = |ns: f64, ew: f64| {
        let (east, north, up) = places::global(&at(ns, ew));
        Spot {
            east,
            north,
            up,
            cell: None,
        }
    };
    let steps = vec![
        (
            PlannedStep::Recall {
                spell: 1635,
                lands: None,
            },
            spot(north(0.0), 33.0),
        ),
        (PlannedStep::Point, spot(north(30.0), 33.0)),
        (
            PlannedStep::Portal {
                name: "Portal to Yaraq".into(),
                exit: spot(-21.5, 1.8),
                sender: false,
            },
            spot(north(30.0), 33.0),
        ),
        (PlannedStep::Point, spot(-21.0, 2.0)),
    ];
    n.nav_ask(NavAsk::NewRoute {
        steps,
        said: "Route to Yaraq: 4 steps, not saved.".into(),
        to_waypoint: false,
    });
    let r = &n.route_edit;
    assert_eq!(
        r.said.as_deref(),
        Some("Route to Yaraq: 4 steps, not saved.")
    );
    assert!(r.file.is_none() && r.dirty, "a new route, not saved");
    assert_eq!(End::of(r.value()), End::Once);
    assert_eq!(
        kinds(r),
        [Kind::Recall, Kind::Point, Kind::Portal, Kind::Point]
    );
    assert_eq!(r.points()[0].get("spell").as_i64(), Some(1635));
    assert_eq!(r.points()[2].get("name").as_str(), Some("Portal to Yaraq"));
    assert_eq!(
        r.points()[2].get("class").as_i64(),
        Some(i64::from(PORTAL_CLASS))
    );
    let exit = r.points()[2].get("exit");
    assert!((exit.get("ns").as_f64().unwrap() + 21.5).abs() < 1e-3);
    assert_eq!(
        std::fs::read_to_string(routes(&s).join("Mine.nav")).unwrap(),
        kept
    );

    // A plan with nothing in it leaves the route open alone.
    n.nav_ask(NavAsk::NewRoute {
        steps: Vec::new(),
        said: String::new(),
        to_waypoint: false,
    });
    assert_eq!(n.route_edit.points().len(), 4);
    assert_eq!(
        n.route_edit.said.as_deref(),
        Some("The route has no steps.")
    );
}

/// The route to the waypoint is followed by Hunting a route with no file, in place of Where to
/// Hunt's route, and has nothing to save; saved under a name it becomes that file's route.
#[test]
fn the_route_to_the_waypoint_is_followed_unsaved_until_saved() {
    use super::{NavAsk, NewStep, PlannedStep, Spot, TO_WAYPOINT};
    let s = Scratch::new("to-waypoint");
    let mut n = crate::automation::Native::open(Some(&s.0), "Thistledown", "Mira");
    stand(&mut n, &at(north(0.0), 33.0));
    n.nav_ask(NavAsk::Add(NewStep::Point, At::End));
    n.nav_ask(NavAsk::SaveAs("Mine".into()));
    assert_eq!(n.where_to_hunt.route.as_deref(), Some("Mine.nav"));

    let spot = |ns: f64, ew: f64| {
        let (east, north, up) = places::global(&at(ns, ew));
        Spot {
            east,
            north,
            up,
            cell: None,
        }
    };
    n.nav_ask(NavAsk::NewRoute {
        steps: vec![
            (PlannedStep::Point, spot(north(20.0), 33.0)),
            (PlannedStep::Point, spot(north(40.0), 33.0)),
        ],
        said: "To Waypoint: 2 steps.".into(),
        to_waypoint: true,
    });
    let r = &n.route_edit;
    assert_eq!(r.name(), TO_WAYPOINT);
    assert!(r.file.is_none() && !r.dirty, "nothing to save");
    assert_eq!(
        n.where_to_hunt.route, None,
        "in place of Where to Hunt's route"
    );
    assert!(n.nav_is_hunts());
    let followed = n.hunt.route().expect("Hunting a route follows it");
    assert_eq!(followed.points.len(), 2);

    // An edit reaches the hunt at once and writes no file.
    n.nav_ask(NavAsk::AddOnMap(spot(north(60.0), 33.0), At::End));
    assert_eq!(n.hunt.route().expect("still followed").points.len(), 3);
    assert!(!routes(&s).join("To Waypoint.nav").exists());

    // Saved under a name, it is that file's route.
    n.nav_ask(NavAsk::SaveAs("Up north".into()));
    assert!(!n.route_edit.to_waypoint);
    assert_eq!(n.route_edit.name(), "Up north");
    assert_eq!(n.where_to_hunt.route.as_deref(), Some("Up north.nav"));
    assert!(n.nav_is_hunts());
}

/// End Navigation sets the route list to none, which drops To Waypoint from the hunt.
#[test]
fn no_route_chosen_drops_the_route_to_the_waypoint() {
    use super::{NavAsk, PlannedStep, Spot};
    let s = Scratch::new("drop-to-waypoint");
    let mut n = crate::automation::Native::open(Some(&s.0), "Thistledown", "Mira");
    stand(&mut n, &at(north(0.0), 33.0));
    let spot = |ns: f64, ew: f64| {
        let (east, north, up) = places::global(&at(ns, ew));
        Spot {
            east,
            north,
            up,
            cell: None,
        }
    };
    let to_waypoint = |n: &mut crate::automation::Native| {
        n.nav_ask(NavAsk::NewRoute {
            steps: vec![(PlannedStep::Point, spot(north(20.0), 33.0))],
            said: "To Waypoint: 1 step.".into(),
            to_waypoint: true,
        });
    };
    to_waypoint(&mut n);
    assert!(n.hunt.route().is_some());
    n.drop_route();
    assert!(n.hunt.route().is_none(), "nothing followed");
    assert!(!n.nav_is_hunts());
    assert!(
        n.route_edit.points().is_empty(),
        "the window's route emptied"
    );

    // Changed, it stays open as a new route to save.
    to_waypoint(&mut n);
    n.nav_ask(NavAsk::AddOnMap(spot(north(40.0), 33.0), At::End));
    n.drop_route();
    assert!(n.hunt.route().is_none());
    assert_eq!(n.route_edit.name(), "New route");
    assert!(n.route_edit.dirty);
}

/// The developer's journey of 2026-12-18 to 46.2S 71.8W: the server refused the Obsidian Rim
/// Portal at step 10 of 11, and Navigate asked again from the Northwest Direlands drop. The new
/// plan, the portal and then the walk, starts at the portal, not at the old plan's step 10.
#[test]
fn a_new_plan_to_the_waypoint_starts_at_its_first_step_not_where_the_last_one_was() {
    use super::{NavAsk, PlannedStep, Spot};
    use pyreal_automation::hunt::Waypoint;
    let s = Scratch::new("to-waypoint-again");
    let mut n = crate::automation::Native::open(Some(&s.0), "DreamWeave", "Ethangar");
    let land = |ns: f64, ew: f64| {
        let (east, north, up) = places::global(&at(ns, ew));
        Spot {
            east,
            north,
            up,
            cell: None,
        }
    };
    let network = |x: f64, y: f64, cell: u32| Spot {
        east: x,
        north: 7.0 * 192.0 + y,
        up: 0.005,
        cell: Some(cell),
    };
    let portal = |name: &str, exit: Spot| PlannedStep::Portal {
        name: name.into(),
        exit,
        sender: false,
    };
    let (drop, rim, waypoint) = (land(5.53, -87.51), land(5.5, -87.52), land(-46.2, -71.8));
    let obsidian_rim = || portal("Obsidian Rim Portal", land(-48.0, -65.0));
    stand(&mut n, &at(-41.87, 15.81));
    let stonehold = network(79.939, -3.349, 0x0007_0150);
    n.nav_ask(NavAsk::NewRoute {
        steps: vec![
            (PlannedStep::Point, land(-41.87, 15.81)),
            (
                portal("Portal to Town Network", network(60.0, -70.0, 0x0007_0133)),
                land(-41.87, 15.81),
            ),
            (PlannedStep::Point, stonehold),
            (portal("Stonehold Portal", land(68.66, -21.83)), stonehold),
            (PlannedStep::Point, land(69.7, -20.2)),
            (
                portal("Dires' Door Estates Portal", land(78.1, -16.89)),
                land(69.7, -20.2),
            ),
            (PlannedStep::Point, land(79.93, -15.22)),
            (
                portal("Northwest Direlands Portal", drop),
                land(79.93, -15.22),
            ),
            (PlannedStep::Point, rim),
            (obsidian_rim(), rim),
            (PlannedStep::Point, waypoint),
        ],
        said: "To 46.2S 71.8W: 11 steps.".into(),
        to_waypoint: true,
    });
    // Out at the drop, the hunt is on step 10 when the server refuses the portal.
    stand(&mut n, &at(5.53, -87.51));
    n.hunt.set_next(Some(9));
    assert_eq!(n.hunt.next_point(), Some(9));

    n.nav_ask(NavAsk::NewRoute {
        steps: vec![(obsidian_rim(), rim), (PlannedStep::Point, waypoint)],
        said: "To 46.2S 71.8W: 2 steps.".into(),
        to_waypoint: true,
    });
    let route = n
        .hunt
        .route()
        .expect("Hunting a route follows the new plan");
    assert_eq!(route.points.len(), 2);
    assert!(
        matches!(&route.points[0], Waypoint::Portal { name, .. } if name == "Obsidian Rim Portal"),
        "{:?}",
        route.points[0]
    );
    // No step kept: a route walked once starts at its first point, the portal.
    assert_eq!(n.hunt.next_point(), None, "not the old plan's step 10");
}

/// `/vt reverseroute` and `/ra nav restart` typed: the route followed is turned and begun again,
/// and the one open in the window stays as it was.
#[test]
fn the_route_words_turn_the_route_round_and_begin_it_again() {
    use super::{NavAsk, PlannedStep, Spot};
    let s = Scratch::new("turned");
    let mut n = crate::automation::Native::open(Some(&s.0), "Thistledown", "Mira");
    assert!(n.reverse_route(None).is_err(), "no route");
    assert!(n.nav_word("nav", &["restart".into()]).is_err(), "no route");
    stand(&mut n, &at(42.0, 33.0));
    n.nav_ask(NavAsk::NewRoute {
        steps: (0..3)
            .map(|i| {
                let spot = Spot {
                    east: (33.0 + 101.95) * 240.0,
                    north: (42.0 + 101.95) * 240.0 + 20.0 * f64::from(i),
                    up: 0.0,
                    cell: None,
                };
                (PlannedStep::Point, spot)
            })
            .collect(),
        said: "To 42.1N 33.0E: 3 steps.".into(),
        to_waypoint: true,
    });
    let open = n.route_edit.points().to_vec();
    n.hunt.set_next(Some(1));
    assert_eq!(
        n.reverse_route(None).as_deref(),
        Ok("Route direction reversed.")
    );
    assert_eq!(n.hunt.next_point(), Some(1), "still the same step");
    assert!(n.hunt.reversed());
    assert!(n.nav_word("nav", &["restart".into()]).is_ok());
    assert_eq!(n.hunt.next_point(), Some(2), "its first step as walked now");
    assert_eq!(n.route_edit.points(), open, "the route open stays");
    assert_eq!(
        n.reverse_route(Some(false)).as_deref(),
        Ok("Original route direction restored.")
    );
    n.where_to_hunt.patrol = true;
    assert!(n.reverse_route(None).is_err(), "the patrol's");
}

/// Navigate's route through the Town Network: its points there are read in the dungeon's cell,
/// so the area check finds them where the character is, though their map coordinates fall in the
/// landblock beside it.
#[test]
fn the_route_to_the_waypoint_keeps_the_dungeon_cell_of_a_step_inside_one() {
    use super::{NavAsk, PlannedStep, Spot};
    use pyreal_automation::hunt::{classify_area, AreaCheck, Waypoint};
    let s = Scratch::new("to-waypoint-dungeon");
    let mut n = crate::automation::Native::open(Some(&s.0), "Thistledown", "Mira");
    stand(&mut n, &at(north(0.0), 33.0));
    let land = |ns: f64, ew: f64| {
        let (east, north, up) = places::global(&at(ns, ew));
        Spot {
            east,
            north,
            up,
            cell: None,
        }
    };
    // Cell 0x0007012D at (60, -3.482): 7 landblocks north of the corner, less 3.482 metres.
    let plateau = Spot {
        east: 60.0,
        north: 7.0 * 192.0 - 3.482,
        up: -0.063,
        cell: Some(0x0007_012D),
    };
    n.nav_ask(NavAsk::NewRoute {
        steps: vec![
            (
                PlannedStep::Portal {
                    name: "Portal to Town Network".into(),
                    exit: land(north(0.0), 33.0),
                    sender: false,
                },
                land(north(0.0), 33.0),
            ),
            (PlannedStep::Point, plateau),
            (
                PlannedStep::Portal {
                    name: "Plateau Portal".into(),
                    exit: land(45.3, -42.6),
                    sender: false,
                },
                plateau,
            ),
            (PlannedStep::Point, land(41.9, -11.1)),
        ],
        said: "To Waypoint: 4 steps.".into(),
        to_waypoint: true,
    });
    let route = n.hunt.route().expect("Hunting a route follows it");
    let Waypoint::Walk(walk) = route.points[1] else {
        panic!("{:?}", route.points[1]);
    };
    assert_eq!(walk.cell, 0x0007_012D);
    assert!(
        (walk.x - 60.0).abs() < 0.01 && (walk.y + 3.482).abs() < 0.01,
        "{walk:?}"
    );
    assert!(matches!(route.points[2], Waypoint::Portal { at, .. } if at.cell == 0x0007_012D));
    let Waypoint::Walk(last) = route.points[3] else {
        panic!("{:?}", route.points[3]);
    };
    assert!(last.cell & 0xFFFF < 0x0100, "on the land: {last:?}");
    // In the Town Network, with no cell of it known to be near, the point is still here.
    let check = |p| classify_area(0x0007_0156, p, |_| Some(true), |_, _| Some(false));
    assert_eq!(check(&walk), AreaCheck::Match);

    // Saved, the route file keeps the map coordinates alone, as route files do.
    n.nav_ask(NavAsk::SaveAs("Through the network".into()));
    let text = std::fs::read_to_string(routes(&s).join("Through the network.nav")).unwrap();
    assert!(
        !text.contains("0x0007012D") && !text.contains("458797"),
        "{text}"
    );
}

/// The asks waiting for the next tick, carried out.
fn tick_asks(n: &mut crate::automation::Native) {
    for ask in std::mem::take(&mut n.asks) {
        n.carry_ask(ask);
    }
}

/// A saved route, followed by Hunting a route with Auto-Combat on, the run going.
fn walking_a_saved_route(s: &Scratch) -> crate::automation::Native {
    use super::{NavAsk, NewStep};
    use crate::automation::Ask;
    use pyreal_plugin_api::BotFeature;
    let mut n = crate::automation::Native::open(Some(&s.0), "Thistledown", "Mira");
    for m in [0.0, 10.0] {
        stand(&mut n, &at(north(m), 33.0));
        n.nav_ask(NavAsk::Add(NewStep::Point, At::End));
    }
    n.nav_ask(NavAsk::SaveAs("Loop".into()));
    n.ask(Ask::Switch(BotFeature::Combat, true));
    n.ask(Ask::Switch(BotFeature::CombatRoute, true));
    tick_asks(&mut n);
    assert!(n.engine.is_on(BotFeature::CombatRoute));
    assert_eq!(n.engine.phase(), pyreal_automation::Phase::Running);
    assert!(n.hunt.route().is_some());
    n
}

/// Stop on the Navigation window, the Nav switch, a typed switch and End Navigation all end
/// navigation: Hunting a route off, no route kept, and RynthSuite left running.
#[test]
fn stopping_nav_ends_navigation_and_leaves_rynthsuite_running() {
    use crate::automation::Ask;
    use pyreal_plugin_api::BotFeature;
    type Stop = fn(&mut crate::automation::Native);
    let stops: [(&str, Stop); 2] = [
        ("Stop or the Nav switch", |n| {
            n.ask(Ask::Switch(BotFeature::CombatRoute, false));
        }),
        ("End Navigation", |n| n.ask(Ask::EndNavigation)),
    ];
    for (what, stop) in stops {
        let s = Scratch::new("nav-stop");
        let mut n = walking_a_saved_route(&s);
        stop(&mut n);
        tick_asks(&mut n);
        assert!(!n.engine.is_on(BotFeature::CombatRoute), "{what}: Nav off");
        assert!(n.engine.is_on(BotFeature::Combat), "{what}: Auto-Combat on");
        assert_eq!(
            n.engine.phase(),
            pyreal_automation::Phase::Running,
            "{what}: RynthSuite runs"
        );
        assert!(n.where_to_hunt.route.is_none(), "{what}: no route chosen");
        assert!(n.hunt.route().is_none(), "{what}: nothing followed");
        assert!(!n.where_to_hunt.patrol, "{what}: no patrol");
        // The route stays open in the window for the next Start.
        assert_eq!(n.route_edit.file.as_deref(), Some("Loop.nav"), "{what}");
    }
}

/// `EnableNav` typed is RynthAi's switch: off keeps the route, and on goes on with it.
#[test]
fn enable_nav_typed_keeps_the_route_for_when_it_is_on_again() {
    use pyreal_plugin_api::BotFeature;
    let s = Scratch::new("nav-typed");
    let mut n = walking_a_saved_route(&s);
    for on in [false, true] {
        let w = crate::botwords::Word::Set(BotFeature::CombatRoute, on);
        n.answer_word("ra", w, false).expect("answered");
        tick_asks(&mut n);
        assert_eq!(n.engine.is_on(BotFeature::CombatRoute), on);
        assert_eq!(n.where_to_hunt.route.as_deref(), Some("Loop.nav"));
        assert!(n.hunt.route().is_some());
    }
}

/// Stop while Navigate walks to the waypoint drops the walk's route: a plain waypoint is left.
#[test]
fn stopping_nav_drops_the_route_to_the_waypoint() {
    use super::{NavAsk, PlannedStep, Spot};
    use crate::automation::Ask;
    use pyreal_plugin_api::BotFeature;
    let s = Scratch::new("nav-stop-waypoint");
    let mut n = crate::automation::Native::open(Some(&s.0), "Thistledown", "Mira");
    stand(&mut n, &at(north(0.0), 33.0));
    let (east, north_m, up) = places::global(&at(north(20.0), 33.0));
    n.nav_ask(NavAsk::NewRoute {
        steps: vec![(
            PlannedStep::Point,
            Spot {
                east,
                north: north_m,
                up,
                cell: None,
            },
        )],
        said: "To Waypoint: 1 step.".into(),
        to_waypoint: true,
    });
    n.ask(Ask::Switch(BotFeature::CombatRoute, true));
    tick_asks(&mut n);
    assert!(n.engine.is_on(BotFeature::CombatRoute) && n.hunt.route().is_some());
    n.ask(Ask::Switch(BotFeature::CombatRoute, false));
    tick_asks(&mut n);
    assert!(!n.engine.is_on(BotFeature::CombatRoute));
    assert!(n.hunt.route().is_none() && !n.nav_is_hunts());
    assert!(n.route_edit.points().is_empty(), "the walk's route gone");
}

/// Start on the Navigation window follows the route open there, turns Nav on in place of
/// Hunting an area, and ends a pause.
#[test]
fn start_follows_the_open_route_turns_nav_on_and_ends_a_pause() {
    use crate::automation::Ask;
    use pyreal_plugin_api::BotFeature;
    let s = Scratch::new("nav-start");
    let mut n = walking_a_saved_route(&s);
    n.ask(Ask::EndNavigation);
    n.ask(Ask::Switch(BotFeature::CombatRoam, true));
    n.ask(Ask::Pause);
    tick_asks(&mut n);
    assert!(n.where_to_hunt.route.is_none());
    assert!(matches!(
        n.engine.phase(),
        pyreal_automation::Phase::Paused { .. }
    ));

    n.start_navigation();
    tick_asks(&mut n);
    assert_eq!(n.where_to_hunt.route.as_deref(), Some("Loop.nav"));
    assert!(n.hunt.route().is_some() && n.nav_is_hunts());
    assert!(n.engine.is_on(BotFeature::CombatRoute));
    assert!(
        !n.engine.is_on(BotFeature::CombatRoam),
        "an area isn't hunted too"
    );
    assert_eq!(n.engine.phase(), pyreal_automation::Phase::Running);
}

/// Start with nothing on: Nav alone turned on, and the run going.
#[test]
fn start_with_rynthsuite_idle_starts_the_run() {
    use super::{NavAsk, NewStep};
    use pyreal_plugin_api::BotFeature;
    let s = Scratch::new("nav-start-idle");
    let mut n = crate::automation::Native::open(Some(&s.0), "Thistledown", "Mira");
    stand(&mut n, &at(north(0.0), 33.0));
    n.nav_ask(NavAsk::Add(NewStep::Point, At::End));
    n.nav_ask(NavAsk::SaveAs("One".into()));
    assert_eq!(n.engine.phase(), pyreal_automation::Phase::Off);
    n.start_navigation();
    tick_asks(&mut n);
    assert!(n.engine.is_on(BotFeature::CombatRoute));
    assert_eq!(n.engine.phase(), pyreal_automation::Phase::Running);
}

/// Points recorded since the last save are in the route's file once another route takes its place.
#[test]
fn a_recording_ended_by_another_route_keeps_its_last_points() {
    use super::{NavAsk, NewStep};
    let s = Scratch::new("recorded");
    let mut n = crate::automation::Native::open(Some(&s.0), "Thistledown", "Mira");
    let points = |file: &str| {
        let text = std::fs::read_to_string(routes(&s).join(file)).expect("the file");
        let route = crate::navfile::parse(&text).expect("a route");
        route.get("points").as_list().map_or(0, <[_]>::len)
    };
    for name in ["Other", "Walked"] {
        n.nav_ask(NavAsk::New);
        stand(&mut n, &at(north(0.0), 33.0));
        n.nav_ask(NavAsk::Add(NewStep::Point, At::End));
        n.nav_ask(NavAsk::SaveAs(name.into()));
    }
    let next = |i: usize| match i {
        0 => NavAsk::New,
        1 => NavAsk::Open("Other.nav".into()),
        _ => NavAsk::NewRoute {
            steps: vec![(
                super::PlannedStep::Point,
                super::Spot {
                    east: 1000.0,
                    north: 1000.0,
                    up: 0.0,
                    cell: None,
                },
            )],
            said: "Planned.".into(),
            to_waypoint: false,
        },
    };
    for i in 0..3 {
        n.nav_ask(NavAsk::Open("Walked.nav".into()));
        n.nav_ask(NavAsk::Record(true));
        for m in 1..=3 {
            n.route_edit
                .take_point(&Step::Point, &at(north(f64::from(m) * 10.0), 33.0));
        }
        n.nav_try(next(i)).expect("the other route");
        assert_eq!(points("Walked.nav"), 1 + 3 * (i + 1), "ask {i}");
        assert_eq!(points("Other.nav"), 1);
        assert!(!n.route_edit.save_due, "ask {i}");
    }
}

/// An edit that changes nothing leaves a saved route saved.
#[test]
fn an_edit_that_changes_nothing_leaves_the_route_saved() {
    use super::{NavAsk, NewStep};
    let s = Scratch::new("same");
    let mut n = crate::automation::Native::open(Some(&s.0), "Thistledown", "Mira");
    stand(&mut n, &at(north(0.0), 33.0));
    n.nav_ask(NavAsk::Add(NewStep::Point, At::End));
    n.nav_ask(NavAsk::Add(NewStep::Pause(5000), At::End));
    n.nav_ask(NavAsk::SaveAs("Loop".into()));
    let ids = n.route_edit.ids().to_vec();
    for ask in [
        NavAsk::Move(vec![ids[0]], -1),
        NavAsk::Move(vec![ids[1]], 1),
        NavAsk::Pause(ids[1], 5000),
        NavAsk::MoveToMe(ids[0]),
    ] {
        n.nav_ask(ask);
        assert!(!n.route_edit.dirty, "{:?}", n.route_edit.said);
    }
}

/// Seeded edits to a saved route: its file holds what the window shows after each, each step has
/// its own number, and Undo puts the last removal back.
#[test]
fn seeded_edits_keep_the_file_and_the_steps_together() {
    use super::{NavAsk, NewStep};
    let s = Scratch::new("seeded");
    let mut n = crate::automation::Native::open(Some(&s.0), "Thistledown", "Mira");
    stand(&mut n, &at(north(0.0), 33.0));
    n.nav_ask(NavAsk::Add(NewStep::Point, At::End));
    n.nav_ask(NavAsk::SaveAs("Seeded".into()));
    let file = routes(&s).join("Seeded.nav");
    let mut seed = 7u64;
    let mut rnd = |n: usize| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        usize::try_from((seed >> 33) % n.max(1) as u64).unwrap_or(0)
    };
    for turn in 0..600 {
        let ids = n.route_edit.ids().to_vec();
        let a = ids.get(rnd(ids.len())).copied().unwrap_or(0);
        let b = ids.get(rnd(ids.len())).copied().unwrap_or(0);
        let m = u32::try_from(rnd(400)).unwrap_or(0);
        stand(
            &mut n,
            &at(north(f64::from(m)), 33.0 + f64::from(m % 7) / 100.0),
        );
        let place = [At::End, At::Before(a), At::After(b)][rnd(3)];
        let ask = match rnd(14) {
            0..=3 => NavAsk::Add(NewStep::Point, place),
            4 => NavAsk::Add(NewStep::Pause(m * 1000), place),
            5 => NavAsk::Add(NewStep::Chat(format!("/say {m}")), place),
            6 => NavAsk::Remove(vec![a, b]),
            7 => NavAsk::Move(vec![a, b], [-1, 1][rnd(2)]),
            8 => NavAsk::Duplicate(vec![b, a]),
            9 => NavAsk::MoveToMe(a),
            10 => NavAsk::Pause(a, m * 100),
            11 => NavAsk::Tidy(f32::from(u8::try_from(m % 20).unwrap_or(0))),
            12 => NavAsk::Reverse,
            _ => NavAsk::Undo,
        };
        let removes = matches!(ask, NavAsk::Remove(_) | NavAsk::Tidy(_));
        let was = n.route_edit.value().clone();
        n.nav_ask(ask);
        if removes && n.route_edit.value() != &was {
            let now = n.route_edit.value().clone();
            n.nav_ask(NavAsk::Undo);
            assert_eq!(n.route_edit.value(), &was, "turn {turn}");
            n.nav_ask(NavAsk::Undo);
            assert_eq!(n.route_edit.value(), &was, "turn {turn}");
            if now.get("points").as_list().is_some_and(|p| p.len() > 40) {
                n.nav_ask(NavAsk::Clear);
            }
        }
        let mut ids = n.route_edit.ids().to_vec();
        assert_eq!(ids.len(), n.route_edit.points().len(), "turn {turn}");
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), n.route_edit.points().len(), "turn {turn}");
        assert!(!n.route_edit.dirty, "turn {turn}: {:?}", n.route_edit.said);
        let text = std::fs::read_to_string(&file).expect("the file");
        assert_eq!(text, n.route_edit.text().expect("text"), "turn {turn}");
        let read = crate::navfile::parse(&text).expect("a route");
        assert_eq!(
            read.get("points").as_list().map(<[_]>::len),
            Some(n.route_edit.points().len()),
            "turn {turn}"
        );
    }
}
