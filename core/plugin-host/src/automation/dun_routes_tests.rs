//! RynthAi's tests of the route maker's words and files (`DunRouteTests`' `NameRules`,
//! `CommandWords` and the save): the name rules of every route file, the words of
//! `/ra dunroute`, never a file written over unless asked, and the saved route read back.

use std::path::PathBuf;

use pyreal_automation::Waypoint;
use pyreal_navigation::dungeon::pathfinder::PatrolLog;
use pyreal_navigation::dungeon::route_maker::PortalStep;
use pyreal_navigation::dungeon::{DunTargetKind, StepKind};

use super::*;

fn words(s: &str) -> Vec<String> {
    s.split_whitespace().map(str::to_owned).collect()
}

fn fresh(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("pyreal-dun-routes-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn the_name_rules_are_the_route_files() {
    assert_eq!(route_name("Hive exit"), Ok("Hive exit".into()));
    assert_eq!(
        route_name("  \"Hive exit.nav\" "),
        Ok("Hive exit".into()),
        "quotes, spaces and .nav dropped"
    );
    let long = "x".repeat(121);
    for bad in [
        "",
        "   ",
        "a/b",
        "a\\b",
        "..",
        "x..y",
        "a:b",
        "a*b",
        "a?b",
        "a<b",
        "a|b",
        "CON",
        "nul.txt",
        "LPT1",
        "trailing.",
        long.as_str(),
    ] {
        let why = route_name(bad).unwrap_err();
        assert!(why.contains("can't be a route name"), "'{bad}': {why}");
    }
    assert!(
        route_name(&"x".repeat(120)).is_ok(),
        "120 characters is fine"
    );
}

#[test]
fn the_command_words() {
    let p = |s: &str| parse_route_words(&words(s));
    assert_eq!(
        p("Hive exit to exit"),
        Ok(RouteCmd::To {
            name: "Hive exit".into(),
            target: DunTarget::Exit,
            overwrite: false
        })
    );
    match p("Way to the Hub to exit overwrite") {
        Ok(RouteCmd::To {
            name,
            target,
            overwrite,
        }) => {
            assert_eq!(name, "Way to the Hub", "a name holding 'to'");
            assert_eq!(target, DunTarget::Exit);
            assert!(overwrite);
        }
        other => panic!("{other:?}"),
    }
    match p("X to portal Portal to the Depths") {
        Ok(RouteCmd::To { name, target, .. }) => {
            assert_eq!(name, "X");
            assert_eq!(target, DunTarget::Portal("Portal to the Depths".into()));
        }
        other => panic!("{other:?}"),
    }
    match p("Spot to [110.5, -3.25, -24]") {
        Ok(RouteCmd::To { target, .. }) => {
            assert_eq!(target.kind(), DunTargetKind::Position);
            assert_eq!(target, DunTarget::Position(110.5, -3.25, -24.0));
        }
        other => panic!("{other:?}"),
    }
    assert!(matches!(
        p("R to room 3"),
        Ok(RouteCmd::To {
            target: DunTarget::Room(3),
            ..
        })
    ));
    assert!(matches!(
        p("F to FAR"),
        Ok(RouteCmd::To {
            target: DunTarget::Far,
            ..
        })
    ));
    assert!(p("Spot to 1 2").unwrap_err().contains("three numbers"));
    assert!(p("R to room -1").is_err());
    assert!(p("X to portal")
        .unwrap_err()
        .contains("needs the portal's name"));
    assert!(p("X to the moon").unwrap_err().contains("isn't a target"));
    assert!(p("No target here").unwrap_err().contains("no \"to\""));
    assert!(p("a/b to exit")
        .unwrap_err()
        .contains("can't be a route name"));

    assert_eq!(read_dun_route(&words("where")), Ok(RouteCmd::Where));
    assert_eq!(
        read_dun_route(&words("info Hive exit")),
        Ok(RouteCmd::Info {
            name: "Hive exit".into()
        })
    );
    assert!(
        matches!(
            read_dun_route(&words("info to exit")),
            Ok(RouteCmd::To { .. })
        ),
        "a route named info"
    );
    assert!(read_dun_route(&[]).unwrap_err().contains("targets:"));
    assert_eq!(
        read_dun_patrol_save(&words("Loop overwrite")),
        Ok(RouteCmd::PatrolSave {
            name: "Loop".into(),
            overwrite: true
        })
    );
    assert_eq!(
        read_dun_patrol_save(&words("overwrite")),
        Err(DUN_PATROL_SAVE_USAGE.into())
    );
}

#[test]
fn the_bot_words_read_the_route_makers_commands() {
    use crate::botwords::{read, Word};
    assert_eq!(
        read("ra", &words("dunroute Hive exit to exit")),
        Ok(Word::DunRoute {
            patrol_save: false,
            args: words("Hive exit to exit")
        })
    );
    assert_eq!(
        read("ra", &words("dunpatrol-save Loop")),
        Ok(Word::DunRoute {
            patrol_save: true,
            args: words("Loop")
        })
    );
    assert_eq!(
        read("ra", &words("dunnav-to 0x80123456 walkonly")),
        Ok(Word::DunNavTo {
            coords: false,
            args: words("0x80123456 walkonly")
        })
    );
    assert_eq!(
        read("ra", &words("nav load Hive exit")),
        Ok(Word::NavLoad("Hive exit".into()))
    );
}

/// A route to the exit as the route maker lays it, two of its points doorways.
fn exit_build() -> DunRouteBuild {
    let mut log = PatrolLog::new();
    let points = vec![
        log.point(15.0, 15.0, 0.0, false),
        log.point(15.0, 29.0, 0.0, true),
        log.point(15.0, 31.0, 0.0, true),
        log.point(15.0, 48.0, 0.0, false),
    ];
    DunRouteBuild {
        points,
        portal_step: Some(PortalStep {
            at: (15.0, 48.0, 0.0),
            name: "Surface Portal".into(),
            class: 14,
            portal: (15.0, 52.0, 0.0),
        }),
        kind: DunTargetKind::Exit,
        target_text: "the exit portal 'Surface Portal' (named like an exit)".into(),
        why: "named like an exit".into(),
        portal: None,
        room: None,
        start_cell: 0x7E7E_0104,
        goal_cell: 0x7E7E_010B,
        goal: (15.0, 52.0, 0.0),
        path_cells: 4,
        doorways: 2,
        meters: 33.0,
        left_out: Vec::new(),
        notes: Vec::new(),
    }
}

#[test]
fn a_saved_route_is_never_written_over_unless_asked_and_reads_back_with_its_doorways() {
    let dir = fresh("save");
    let b = exit_build();
    let value = route_value(&b);
    assert_eq!(doorways_of(&value), [1, 2]);
    let mut notes = Vec::new();
    assert_eq!(
        save_route(&dir, "Hive exit", &value, false, 0x7E7E, &mut notes),
        Ok(false)
    );
    assert!(notes.is_empty(), "{notes:?}");
    let before = std::fs::read(dir.join("Hive exit.nav")).unwrap();
    let text = String::from_utf8(before.clone()).unwrap();
    assert!(
        text.starts_with("uTank2 NAV 1.2\r\n4\r\n5\r\n"),
        "VTank's format, walked once, 5 points: {text}"
    );
    assert!(
        text.contains("Surface Portal\r\n14\r\nTrue"),
        "the portal step, object class 14, tied: {text}"
    );

    let err = save_route(
        &dir,
        "Hive exit",
        &route_value(&exit_build()),
        false,
        0x7E7E,
        &mut notes,
    )
    .unwrap_err();
    assert!(
        err.contains("already in the routes folder") && err.contains("overwrite"),
        "{err}"
    );
    assert_eq!(
        std::fs::read(dir.join("Hive exit.nav")).unwrap(),
        before,
        "untouched"
    );
    assert_eq!(
        save_route(&dir, "Hive exit.nav", &value, true, 0x7E7E, &mut notes),
        Ok(true),
        "replaced"
    );
    assert!(save_route(&dir, "../escape", &value, true, 0x7E7E, &mut notes).is_err());
    assert!(!dir.join("..").join("escape.nav").exists());

    // Loaded, as any route is: the doorway points come back from the list.
    let route = super::super::hunt::load_route(&dir, "Hive exit.nav").unwrap();
    let kinds: Vec<&str> = route
        .points
        .iter()
        .map(|p| match p {
            Waypoint::Walk(_) => "walk",
            Waypoint::Doorway(_) => "doorway",
            Waypoint::Portal { .. } => "portal",
            _ => "other",
        })
        .collect();
    assert_eq!(kinds, ["walk", "doorway", "doorway", "walk", "portal"]);

    // Described as info reads it: its points in metres from the world's corner.
    let v = crate::navfile::parse(&text).unwrap();
    let (points, circular, note) = info_points(&v);
    assert!(!circular && note.is_none());
    assert_eq!(points.len(), 5);
    assert_eq!(points[4].kind, StepKind::Portal);
    assert!(
        (points[0].x - (126.0 * 192.0 + 15.0)).abs() < 1e-3,
        "{}",
        points[0].x
    );
    assert!(
        (points[0].y - (126.0 * 192.0 + 15.0)).abs() < 1e-3,
        "{}",
        points[0].y
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_lap_is_a_loop_of_its_points() {
    let mut log = PatrolLog::new();
    let lap = [
        log.point(5.0, 5.0, 0.0, false),
        log.point(25.0, 5.0, 0.0, true),
        log.point(25.0, 25.0, 0.0, false),
    ];
    let v = lap_value(&lap, 0x7E7E_0104);
    assert_eq!(v.get("kind").as_str(), Some("circular"));
    assert_eq!(doorways_of(&v), [1]);
    assert_eq!(
        under(&["a".into(), "b".into()], &["c".into()]),
        ["left out: a; b", "note: c"]
    );
    assert_eq!(
        bare("DunNav-Patrol: dungeon graph is empty."),
        "dungeon graph is empty."
    );
}

#[test]
fn a_route_not_found_names_a_command_that_lists_them() {
    let line = no_route("Hive exit");
    let command = line
        .split_once("(/")
        .and_then(|(_, rest)| rest.split_once(" shows them"))
        .map(|(c, _)| words(c))
        .expect("names a command");
    assert!(
        crate::botwords::read(&command[0], &command[1..]).is_ok(),
        "{command:?}"
    );
}
