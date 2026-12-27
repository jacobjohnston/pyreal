//! Hunting a route, an area and a dungeon's rooms through the real client over a scripted world:
//! a route file followed with fights on the way, roaming inside its radius, a patrol of a
//! dungeon's rooms found by the travel, a monster behind a wall left to the hunt's walk, a door opened by
//! its lever, Test Mode, the world's rules, Keep Hunting with a route over a death, and the route
//! recorder.

use std::collections::BTreeSet;

use pyreal_automation::Phase;
use pyreal_plugin_api::BotFeature;
use pyreal_plugin_host::automation::hunt::WhereToHunt;
use pyreal_plugin_host::automation::Ask;
use pyreal_primitives::{CellId, Frame, Position, Quat, Vec3};
use pyreal_rules::weenie::{bitfield, item_type};
use pyreal_testkit::plugins::{PluginRun, ScriptedDoor, ScriptedObject, SCRIPTED_PLAYER};
use pyreal_testkit::scripted_fights::ScriptedFights;

/// Where the hunt is.
const HERE: (f64, f64) = (42.10, 33.60);
/// A tenth of a map unit, 24 metres.
const STEP: f64 = 0.1;
const SWORD: u32 = 0x5000_0301;
const MELEE: u32 = 0x0010_0000;

fn monster(id: u32, at: (f64, f64)) -> ScriptedObject {
    ScriptedObject {
        id,
        name: "Drudge Skulker".into(),
        obj_type: item_type::CREATURE,
        bitfield: bitfield::ATTACKABLE,
        place: Some(at),
        health: Some((60, 60)),
        ..ScriptedObject::default()
    }
}

fn sword() -> ScriptedObject {
    ScriptedObject {
        id: SWORD,
        name: "Jagged Sword".into(),
        obj_type: item_type::MELEE_WEAPON,
        container: Some(SCRIPTED_PLAYER),
        locations: Some(MELEE),
        worn: true,
        value: 50,
        ..ScriptedObject::default()
    }
}

/// A route file of `points` (each `(ns, ew)`), of VTank's `kind` (1 circular, 4 once).
fn nav(kind: u32, points: &[(f64, f64)]) -> String {
    let mut out = format!("uTank2 NAV 1.2\n{kind}\n{}\n", points.len());
    for (ns, ew) in points {
        out.push_str(&format!("0\n{ew}\n{ns}\n0\n0\n"));
    }
    out
}

/// The square route round the hunt, its corners 24 metres out.
fn square() -> Vec<(f64, f64)> {
    vec![
        (HERE.0, HERE.1 + STEP),
        (HERE.0 + STEP, HERE.1 + STEP),
        (HERE.0 + STEP, HERE.1 - STEP),
        (HERE.0, HERE.1 - STEP),
    ]
}

/// The scripted character at the hunt among `objects`, its settings folder holding `routes`.
fn rig(
    name: &str,
    routes: &[(&str, String)],
    objects: Vec<ScriptedObject>,
) -> (PluginRun, pyreal_dat::testing::ScratchDir) {
    let dir = pyreal_dat::testing::ScratchDir::new(name).expect("a scratch folder");
    let folder = dir.path().join("automation").join("routes");
    std::fs::create_dir_all(&folder).expect("the routes folder");
    for (file, text) in routes {
        std::fs::write(folder.join(file), text).expect("a route file");
    }
    // The scenes are laid out for a 20 metre range.
    std::fs::write(
        dir.path().join("automation").join("auto-combat.toml"),
        "range = 20\n",
    )
    .expect("the combat settings");
    let mut run = PluginRun::new().with_fights(ScriptedFights::new(30));
    run.host().set_automation_dir(Some(dir.path().to_owned()));
    run.host().set_automation_wall(Some(1_796_076_000_000));
    // The engine reads the frame time alone, so the machine's load never moves its clock.
    run.host().set_automation_steady(true);
    let mut all = vec![sword()];
    all.extend(objects);
    run.scripted_world("Alba", all);
    run.place_player(HERE.0, HERE.1);
    run.set_vitals((400, 400), (400, 400), (400, 400));
    run.advance(0.5);
    (run, dir)
}

fn choose(run: &mut PluginRun, w: WhereToHunt) {
    run.host().set_where_to_hunt(w);
}

fn switch(run: &mut PluginRun, f: BotFeature, on: bool) {
    run.host().ask_automation(Ask::Switch(f, on));
    run.advance(0.2);
}

fn log(run: &mut PluginRun) -> Vec<String> {
    run.host()
        .automation()
        .expect("an engine for the character")
        .engine
        .log()
        .lines()
        .map(|l| l.text.clone())
        .collect()
}

fn has(run: &mut PluginRun, text: &str) -> bool {
    log(run).iter().any(|l| l.contains(text))
}

fn is_on(run: &mut PluginRun, f: BotFeature) -> bool {
    run.host().automation().is_some_and(|n| n.engine.is_on(f))
}

/// The dead monsters leave the world; how many have died so far.
fn bury(run: &mut PluginRun, alive: &mut Vec<u32>) -> usize {
    let dead: Vec<u32> = alive
        .iter()
        .copied()
        .filter(|id| {
            run.fights()
                .and_then(|f| f.hp(*id))
                .is_some_and(|(h, _)| h <= 0)
        })
        .collect();
    for id in &dead {
        alive.retain(|a| a != id);
        run.remove(*id);
    }
    dead.len()
}

/// Metres between map coordinates.
fn metres(a: (f64, f64), b: (f64, f64)) -> f64 {
    ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt() * 240.0
}

/// Run `secs` a quarter second at a time, burying the dead; the places stood at, and the monsters
/// killed.
fn hunt_for(run: &mut PluginRun, secs: u32, alive: &mut Vec<u32>) -> (Vec<(f64, f64)>, usize) {
    let mut trail = Vec::new();
    let mut killed = 0;
    for _ in 0..secs * 4 {
        run.advance(0.25);
        killed += bury(run, alive);
        if let Some((ns, ew, _)) = run.player_place() {
            trail.push((ns, ew));
        }
    }
    (trail, killed)
}

#[test]
fn a_route_file_is_followed_through_the_client_and_fights_on_the_way() {
    let drudges = vec![
        monster(0x8000_0701, (HERE.0 + STEP + 0.02, HERE.1 + STEP)),
        monster(0x8000_0702, (HERE.0 + STEP / 2.0, HERE.1 - STEP - 0.02)),
    ];
    let (mut run, mut dir) = rig("hunt-route", &[("Square.nav", nav(1, &square()))], drudges);
    choose(
        &mut run,
        WhereToHunt {
            route: Some("Square.nav".into()),
            ..WhereToHunt::default()
        },
    );
    switch(&mut run, BotFeature::Combat, true);
    switch(&mut run, BotFeature::CombatRoute, true);
    assert!(is_on(&mut run, BotFeature::CombatRoute));
    let mut alive = vec![0x8000_0701, 0x8000_0702];
    let (trail, killed) = hunt_for(&mut run, 150, &mut alive);
    assert_eq!(killed, 2, "both drudges on the way: {:#?}", log(&mut run));
    for (i, p) in square().into_iter().enumerate() {
        assert!(
            trail.iter().any(|t| metres(*t, p) <= 4.0),
            "point {} never reached: {:#?}",
            i + 1,
            log(&mut run)
        );
    }
    assert!(has(&mut run, "Following Square from point 1 of 4."));
    assert!(has(&mut run, "Hunting a route gave way to Auto-Combat."));
    // In the open every line is clear: each walk went straight, none by the travel's route.
    assert!(
        !run.moves().iter().any(|m| m.starts_with("travel")),
        "{:?}",
        run.moves()
    );
    assert!(has(&mut run, "Finished a lap of Square."));
    let p = run.host().automation().expect("an engine").hunt.progress();
    assert!(p.rounds >= 1, "{p:?}");
    dir.cleanup().expect("cleaned up");
}

#[test]
fn a_routes_leg_round_a_wall_tells_the_way_it_is_walked_and_a_clear_one_goes_straight() {
    use pyreal_plugin_host::overlay::Walk;
    let (mut run, mut dir) = rig("hunt-way", &[("Square.nav", nav(1, &square()))], Vec::new());
    // A wall across the leg from the second point to the third.
    let across = (HERE.0, HERE.1 + STEP);
    run.wall((HERE.0, across.1 - 0.035), (HERE.0, across.1 + 0.035));
    choose(
        &mut run,
        WhereToHunt {
            route: Some("Square.nav".into()),
            ..WhereToHunt::default()
        },
    );
    switch(&mut run, BotFeature::CombatRoute, true);
    let (mut straight, mut round) = (false, false);
    for _ in 0..240 {
        run.advance(0.25);
        match run.host().overlays().walk.clone() {
            Some(Walk::Straight(_)) => straight = true,
            // The scripted walks tell no corners, only where the walk ends.
            Some(Walk::Round { way, goal }) => round |= way.last() == Some(&goal),
            None => {}
        }
    }
    assert!(straight, "{:#?}", log(&mut run));
    assert!(round, "{:?}", run.moves());
    switch(&mut run, BotFeature::CombatRoute, false);
    run.advance(1.0);
    assert_eq!(run.host().overlays().walk, None, "stopped");
    dir.cleanup().expect("cleaned up");
}

#[test]
fn roaming_stays_inside_its_radius_through_the_client_and_leaves_what_is_outside() {
    let inside = monster(0x8000_0711, (HERE.0 + 0.05, HERE.1 + 0.03));
    // Sixty metres out, beyond a 30 metre area and its margin.
    let outside = monster(0x8000_0712, (HERE.0, HERE.1 + 0.25));
    let (mut run, mut dir) = rig("hunt-area", &[], vec![inside, outside]);
    let centre = run
        .player_position()
        .map(|p| pyreal_plugin_host::automation::inventory::place_of(&p));
    choose(
        &mut run,
        WhereToHunt {
            centre,
            radius: 30,
            ..WhereToHunt::default()
        },
    );
    switch(&mut run, BotFeature::Combat, true);
    switch(&mut run, BotFeature::CombatRoam, true);
    let mut alive = vec![0x8000_0711, 0x8000_0712];
    let (trail, killed) = hunt_for(&mut run, 300, &mut alive);
    assert_eq!(killed, 1);
    assert_eq!(alive, [0x8000_0712], "the one outside lives");
    let far = trail
        .iter()
        .map(|t| metres(*t, HERE))
        .fold(0.0_f64, f64::max);
    assert!(far <= 31.0, "went {far} metres from the middle");
    let spread = trail.iter().filter(|t| metres(**t, HERE) > 8.0).count();
    assert!(
        spread > 30,
        "it roamed: {spread} seconds away from the middle"
    );
    dir.cleanup().expect("cleaned up");
}

/// A dungeon of five rooms in a row along a corridor, 20 metres apart, in Glenden Wood
/// Dungeon's landblock, the character in the middle one.
fn row_of_rooms() -> (pyreal_navigation::RoomGraph, Vec<Position>) {
    let at = |i: u32| {
        Position::new(
            CellId(0x01E3_0100 + i),
            Frame::new(
                Vec3::new(
                    20.0 + 20.0 * f32::from(u16::try_from(i).expect("small")),
                    -20.0,
                    0.0,
                ),
                Quat::IDENTITY,
            ),
        )
    };
    let centres: Vec<Position> = (0..5).map(at).collect();
    let rooms = (0..5_u32)
        .map(|i| pyreal_navigation::Room {
            centre: at(i),
            cells: vec![CellId(0x01E3_0100 + i)],
            area: 100.0,
            rise: 0.0,
            neighbours: [i.checked_sub(1), (i < 4).then_some(i + 1)]
                .into_iter()
                .flatten()
                .collect(),
        })
        .collect();
    (pyreal_navigation::RoomGraph { rooms, start: 2 }, centres)
}

#[test]
fn a_dungeon_patrol_through_the_client_visits_every_room_and_comes_back() {
    let (mut run, mut dir) = rig("hunt-rooms", &[], vec![]);
    let (graph, centres) = row_of_rooms();
    run.scripted_rooms(Ok(graph));
    run.place_player_at(centres[2]);
    choose(&mut run, WhereToHunt::default());
    switch(&mut run, BotFeature::CombatRoam, true);
    let mut seen: BTreeSet<usize> = BTreeSet::new();
    let mut back_at = None;
    let mut ended_at = None;
    for second in 0..200 {
        run.advance(1.0);
        let here = run.player_position().expect("in the world");
        for (i, c) in centres.iter().enumerate() {
            if pyreal_plugin_host::places::ground_distance(&here, c) <= 3.5 {
                seen.insert(i);
            }
        }
        let p = run.host().automation().expect("an engine").hunt.progress();
        if p.rounds >= 1 && back_at.is_none() {
            back_at = Some(second);
            ended_at = Some(here);
        }
    }
    assert!(
        run.moves().iter().any(|m| m == "travel rooms"),
        "the rooms came from the client's travel"
    );
    assert_eq!(seen.len(), 5, "every room: {seen:?} {:#?}", log(&mut run));
    assert!(back_at.is_some(), "a round: {:#?}", log(&mut run));
    // The round ends where it began, and the next goes out at once: within a second's run of it.
    let here = ended_at.expect("a round ended");
    assert!(
        pyreal_plugin_host::places::ground_distance(&here, &centres[2]) <= 8.0,
        "came back to where the patrol began: {:.1} m at {back_at:?} s, {:#?}",
        pyreal_plugin_host::places::ground_distance(&here, &centres[2]),
        log(&mut run)
    );
    assert!(has(&mut run, "This dungeon has 5 rooms to patrol."));
    assert!(has(&mut run, "Visited all 5 rooms and came back in"));
    // The character never left the dungeon's cells.
    assert!(here.cell.0 & 0xFFFF >= 0x0100);
    dir.cleanup().expect("cleaned up");
}

/// Whether the client printed a line holding `text`.
fn printed(run: &PluginRun, text: &str) -> bool {
    run.printed().iter().any(|l| l.contains(text))
}

#[test]
fn the_hunt_key_in_a_dungeon_starts_the_dungeon_patrol_through_the_client() {
    use pyreal_plugin_host::automation::hunt::HUNT_KEY_PATROLS;
    use pyreal_testkit::rynth_sim::press_hunt_key;
    let (mut run, mut dir) = rig("hunt-key-dungeon", &[], vec![]);
    let (graph, centres) = row_of_rooms();
    run.scripted_rooms(Ok(graph));
    run.place_player_at(centres[2]);
    run.advance(0.2);
    let said = press_hunt_key(run.host());
    assert!(
        said.contains("pressed on, for the Dungeon Patrol"),
        "{said}"
    );
    run.advance(1.0);
    // The Dungeon Patrol was asked of the client's travel, and no area is hunted.
    assert!(
        run.moves().iter().any(|m| m == "travel patrol"),
        "the patrol came from the client's travel: {:?}",
        run.moves()
    );
    assert!(!is_on(&mut run, BotFeature::CombatRoam));
    assert!(
        !has(&mut run, "rooms to patrol"),
        "the hunt's own rounds of the rooms did not start: {:#?}",
        log(&mut run)
    );
    assert!(printed(&run, HUNT_KEY_PATROLS), "{:?}", run.printed());
    dir.cleanup().expect("cleaned up");
}

#[test]
fn the_hunt_key_outdoors_switches_hunting_an_area_through_the_client() {
    use pyreal_plugin_host::automation::hunt::HUNT_KEY_PATROLS;
    use pyreal_testkit::rynth_sim::press_hunt_key;
    let (mut run, mut dir) = rig("hunt-key-outdoors", &[], vec![]);
    area_here(&mut run);
    let said = press_hunt_key(run.host());
    assert_eq!(said, "the Hunt key showed off: pressed on");
    run.advance(1.0);
    assert!(is_on(&mut run, BotFeature::CombatRoam));
    assert!(!run.moves().iter().any(|m| m == "travel patrol"));
    assert!(!printed(&run, HUNT_KEY_PATROLS));
    let said = press_hunt_key(run.host());
    assert_eq!(said, "the Hunt key showed on: pressed off");
    run.advance(0.5);
    assert!(!is_on(&mut run, BotFeature::CombatRoam));
    dir.cleanup().expect("cleaned up");
}

#[test]
fn a_hunt_begun_outdoors_stops_when_a_portal_takes_it_into_a_dungeon() {
    use pyreal_plugin_host::automation::hunt::HUNT_WENT_INTO_DUNGEON;
    let (mut run, mut dir) = rig("hunt-into-dungeon", &[], vec![]);
    let (graph, centres) = row_of_rooms();
    run.scripted_rooms(Ok(graph));
    area_here(&mut run);
    switch(&mut run, BotFeature::Combat, true);
    switch(&mut run, BotFeature::CombatRoam, true);
    run.advance(2.0);
    assert!(is_on(&mut run, BotFeature::CombatRoam));
    run.teleport_to(centres[2]);
    run.advance(10.0);
    assert!(
        !is_on(&mut run, BotFeature::CombatRoam),
        "the hunt ended in the dungeon: {:#?}",
        log(&mut run)
    );
    assert!(is_on(&mut run, BotFeature::Combat), "Auto-Combat stays on");
    assert!(printed(&run, HUNT_WENT_INTO_DUNGEON), "{:?}", run.printed());
    // Switched on in the dungeon, it patrols the rooms as before.
    switch(&mut run, BotFeature::CombatRoam, true);
    run.advance(10.0);
    assert!(is_on(&mut run, BotFeature::CombatRoam));
    assert!(has(&mut run, "This dungeon has 5 rooms to patrol."));
    dir.cleanup().expect("cleaned up");
}

/// The area round the character, 30 metres across, chosen for Hunting an area.
fn area_here(run: &mut PluginRun) {
    let centre = run
        .player_position()
        .map(|p| pyreal_plugin_host::automation::inventory::place_of(&p));
    choose(
        run,
        WhereToHunt {
            centre,
            radius: 30,
            ..WhereToHunt::default()
        },
    );
}

#[test]
fn a_monster_behind_a_wall_is_left_by_auto_combat_and_walked_round_to_by_the_hunt() {
    // A drudge 10 metres north, a wall between from 8 metres west to 8 east.
    let behind = monster(0x8000_0721, (HERE.0 + 0.042, HERE.1));
    let (mut run, mut dir) = rig("hunt-sight", &[], vec![behind]);
    run.wall(
        (HERE.0 + 0.02, HERE.1 - 0.035),
        (HERE.0 + 0.02, HERE.1 + 0.035),
    );
    switch(&mut run, BotFeature::Combat, true);
    run.advance(1.0);
    let seen = run.host().automation().and_then(|n| {
        n.field()
            .and_then(|f| f.monster(0x8000_0721).map(|m| m.in_sight))
    });
    assert_eq!(
        seen,
        Some(Some(false)),
        "the client swept the line and found the wall"
    );
    // Auto-Combat alone leaves it behind its wall, as RynthAi does: no walk, no attack.
    let mut alive = vec![0x8000_0721];
    let (trail, killed) = hunt_for(&mut run, 30, &mut alive);
    assert_eq!(killed, 0, "{:#?}", log(&mut run));
    assert!(
        trail.iter().all(|t| metres(*t, HERE) < 0.5),
        "it stayed where it stood: {trail:?}"
    );
    assert!(run.moves().is_empty(), "{:?}", run.moves());
    // The hunt walks round an end of the wall, never through it, and the fight takes it there.
    area_here(&mut run);
    switch(&mut run, BotFeature::CombatRoam, true);
    let (trail, killed) = hunt_for(&mut run, 90, &mut alive);
    assert_eq!(killed, 1, "{:#?}", log(&mut run));
    assert!(has(
        &mut run,
        "Hunting an area: walking to the Drudge Skulker"
    ));
    assert!(!has(&mut run, "going round to"));
    let past = trail
        .iter()
        .position(|t| t.0 > HERE.0 + 0.02)
        .expect("past the wall");
    assert!(
        trail[..past]
            .iter()
            .any(|t| (t.1 - HERE.1).abs() * 240.0 >= 8.0),
        "round an end: {trail:?}"
    );
    dir.cleanup().expect("cleaned up");
}

/// The hunt's way round passes within 4 metres of the monster with the wall still between,
/// where melee counts it in sight: Auto-Combat takes it from there, as RynthAi's Melee through
/// walls does.
#[test]
fn the_hunts_walk_round_a_wall_ends_where_melee_reaches_the_monster_through_it() {
    // A drudge 5.5 metres east and a metre behind a wall from 8 metres west to 8 east.
    let wall = HERE.0 + 0.02;
    let behind = monster(0x8000_0722, (wall + 0.0042, HERE.1 + 0.023));
    let (mut run, mut dir) = rig("hunt-through", &[], vec![behind]);
    run.wall((wall, HERE.1 - 0.035), (wall, HERE.1 + 0.035));
    switch(&mut run, BotFeature::Combat, true);
    let mut alive = vec![0x8000_0722];
    let (_, killed) = hunt_for(&mut run, 20, &mut alive);
    assert_eq!(killed, 0, "{:#?}", log(&mut run));
    area_here(&mut run);
    switch(&mut run, BotFeature::CombatRoam, true);
    let (_, killed) = hunt_for(&mut run, 90, &mut alive);
    assert_eq!(killed, 1, "{:#?}", log(&mut run));
    assert!(!has(&mut run, "going round to"));
    dir.cleanup().expect("cleaned up");
}

#[test]
fn a_locked_door_on_the_route_is_opened_by_its_lever_through_the_client() {
    let door = ScriptedObject {
        id: 0x7A00_0001,
        name: "Iron Door".into(),
        door: Some(ScriptedDoor { locked: true }),
        place: Some((HERE.0, HERE.1 + 0.04)),
        ..ScriptedObject::default()
    };
    let lever = ScriptedObject {
        id: 0x7A00_0002,
        name: "Lever".into(),
        obj_type: item_type::MISC,
        opens: Some(0x7A00_0001),
        place: Some((HERE.0 + 0.01, HERE.1 + 0.03)),
        ..ScriptedObject::default()
    };
    let beyond = (HERE.0, HERE.1 + 0.08);
    let route = nav(4, &[(HERE.0, HERE.1 + 0.01), beyond]);
    let (mut run, mut dir) = rig("hunt-door", &[("Door.nav", route)], vec![door, lever]);
    // Walls either side of the doorway, so the only way on is through it.
    run.wall(
        (HERE.0 - 0.2, HERE.1 + 0.04),
        (HERE.0 - 0.004, HERE.1 + 0.04),
    );
    run.wall(
        (HERE.0 + 0.004, HERE.1 + 0.04),
        (HERE.0 + 0.2, HERE.1 + 0.04),
    );
    choose(
        &mut run,
        WhereToHunt {
            route: Some("Door.nav".into()),
            ..WhereToHunt::default()
        },
    );
    switch(&mut run, BotFeature::CombatRoute, true);
    let mut alive = Vec::new();
    let (trail, _) = hunt_for(&mut run, 90, &mut alive);
    assert!(
        trail.iter().any(|t| metres(*t, beyond) <= 4.0),
        "came through: {:#?} {:?}",
        log(&mut run),
        run.moves()
    );
    assert!(
        has(&mut run, "pulling the lever by the Iron Door"),
        "{:#?}",
        log(&mut run)
    );
    // The lever by the door across the way is pulled before the walk meets the door.
    assert!(
        !run.moves().iter().any(|m| m == "travel failed door_shut"),
        "{:?}",
        run.moves()
    );
    dir.cleanup().expect("cleaned up");
}

#[test]
fn a_world_that_refuses_routes_or_areas_leaves_them_off_and_says_why() {
    let (mut run, mut dir) = rig("hunt-refused", &[("Square.nav", nav(1, &square()))], vec![]);
    let mut p = pyreal_plugin_api::WorldPolicy::published(std::collections::BTreeMap::new());
    p.default = pyreal_plugin_api::DomainRule::Allow;
    for (k, r) in [
        ("combat", pyreal_plugin_api::BotRule::Allow),
        ("combat_route", pyreal_plugin_api::BotRule::Deny),
        ("combat_roam", pyreal_plugin_api::BotRule::Deny),
    ] {
        p.bots.rules.insert(k.into(), r);
    }
    run.host().set_world_policy(p);
    run.advance(0.2);
    for f in [BotFeature::CombatRoute, BotFeature::CombatRoam] {
        switch(&mut run, f, true);
        assert!(!is_on(&mut run, f));
        assert!(
            has(
                &mut run,
                &format!(
                    "{} was not turned on. This server blocks {}.",
                    f.name(),
                    f.name()
                )
            ),
            "{:#?}",
            log(&mut run)
        );
    }
    let before = run.player_place();
    run.advance(10.0);
    assert_eq!(run.player_place(), before, "it walked nowhere");
    assert!(!matches!(
        run.host().automation().expect("an engine").engine.phase(),
        Phase::Stopped(_)
    ));
    dir.cleanup().expect("cleaned up");
}

#[test]
fn keep_hunting_with_a_route_through_the_client_goes_back_to_the_route_after_a_death() {
    let (mut run, mut dir) = rig("hunt-away", &[("Square.nav", nav(1, &square()))], vec![]);
    choose(
        &mut run,
        WhereToHunt {
            route: Some("Square.nav".into()),
            ..WhereToHunt::default()
        },
    );
    run.host()
        .ask_automation(Ask::Switch(BotFeature::CombatUnattended, true));
    switch(&mut run, BotFeature::CombatRoute, true);
    assert!(is_on(&mut run, BotFeature::CombatUnattended));
    run.advance(60.0);
    let left_off = run
        .host()
        .automation()
        .and_then(|n| *n.hunt.resume().borrow())
        .expect("a point reached");
    run.killed_by("Drudge Skulker", vec![]);
    run.advance(8.0);
    run.come_back(41.60, 33.60, 0.95);
    let mut back = false;
    for _ in 0..200 {
        run.advance(1.0);
        if has(&mut run, "Back where the hunt left off") {
            back = true;
            break;
        }
    }
    assert!(back, "{:#?}", log(&mut run));
    let here = run.player_position().expect("in the world");
    let at = pyreal_plugin_host::automation::inventory::position_of(&left_off);
    assert!(pyreal_plugin_host::places::ground_distance(&here, &at) <= 21.0);
    // And the route goes on.
    let laps = run
        .host()
        .automation()
        .expect("an engine")
        .hunt
        .progress()
        .rounds;
    run.advance(120.0);
    let after = run
        .host()
        .automation()
        .expect("an engine")
        .hunt
        .progress()
        .rounds;
    assert!(after > laps, "{laps} then {after}");
    dir.cleanup().expect("cleaned up");
}

#[test]
fn a_route_recorded_and_edited_in_the_navigation_window_is_followed_as_edited() {
    use pyreal_plugin_host::automation::route_edit::{At, End, NavAsk, NewStep};
    let (mut run, mut dir) = rig("hunt-nav-window", &[], vec![]);
    // Recorded by walking a square: A, B to the east, C to the north-east, D to the north.
    let corners = [(0.0, 0.0), (0.0, STEP), (STEP, STEP), (STEP, 0.0)];
    run.host().nav_ask(NavAsk::Record(true));
    for (ns, ew) in corners {
        run.place_player(HERE.0 + ns, HERE.1 + ew);
        run.advance(0.5);
    }
    run.host().nav_ask(NavAsk::Record(false));
    let ids = {
        let n = run.host().automation().expect("an engine");
        assert_eq!(n.route_edit.points().len(), 4, "{:?}", n.route_edit.value());
        n.route_edit.ids().to_vec()
    };
    // C taken out, a wait after B, walked once, saved under a name.
    run.host().nav_ask(NavAsk::Remove(vec![ids[2]]));
    run.host()
        .nav_ask(NavAsk::Add(NewStep::Pause(1000), At::After(ids[1])));
    run.host().nav_ask(NavAsk::End(End::Once));
    run.host().nav_ask(NavAsk::SaveAs("Edited".into()));
    let n = run.host().automation().expect("an engine");
    assert_eq!(n.where_to_hunt.route.as_deref(), Some("Edited.nav"));
    let route = n.hunt.route().expect("followed");
    assert_eq!(route.kind, pyreal_automation::RouteKind::Once);
    assert_eq!(route.points.len(), 4, "A, B, the wait and D: {route:?}");
    let text = std::fs::read_to_string(dir.path().join("RynthSuite/Conformance/Nav/Edited.nav"))
        .expect("the file");
    assert!(text.starts_with("uTank2 NAV 1.2\r\n4\r\n4\r\n"), "{text}");
    // Started at A and sent straight on to D: it walks there, past neither B nor C.
    run.place_player(HERE.0, HERE.1);
    run.advance(0.5);
    run.host().nav_ask(NavAsk::GoTo(ids[3]));
    assert_eq!(
        run.host().automation().and_then(|n| n.hunt.next_point()),
        Some(3)
    );
    switch(&mut run, BotFeature::CombatRoute, true);
    let (trail, _) = hunt_for(&mut run, 40, &mut Vec::new());
    let d = (HERE.0 + STEP, HERE.1);
    assert!(
        trail.iter().any(|t| metres(*t, d) <= 4.0),
        "D never reached: {:#?}",
        log(&mut run)
    );
    for (what, p) in [
        ("B", (HERE.0, HERE.1 + STEP)),
        ("C", (HERE.0 + STEP, HERE.1 + STEP)),
    ] {
        assert!(
            !trail.iter().any(|t| metres(*t, p) <= 6.0),
            "{what} was walked to: {:#?}",
            log(&mut run)
        );
    }
    dir.cleanup().expect("cleaned up");
}

/// Line chosen and walked to its end with Hunting a route on; the walks to its first point so far.
fn line_walked_once(name: &str) -> (PluginRun, pyreal_dat::testing::ScratchDir, [(f64, f64); 2]) {
    let line = [(HERE.0, HERE.1 + STEP), (HERE.0, HERE.1 + 2.0 * STEP)];
    let (mut run, dir) = rig(name, &[("Line.nav", nav(4, &line))], Vec::new());
    choose(
        &mut run,
        WhereToHunt {
            route: Some("Line.nav".into()),
            ..WhereToHunt::default()
        },
    );
    switch(&mut run, BotFeature::CombatRoute, true);
    hunt_for(&mut run, 60, &mut Vec::new());
    assert!(
        has(&mut run, "Came to the end of Line."),
        "{:#?}",
        log(&mut run)
    );
    assert_eq!(starts(&mut run), 1);
    (run, dir, line)
}

fn starts(run: &mut PluginRun) -> usize {
    log(run)
        .iter()
        .filter(|l| l.contains("walking to point 1 of 2"))
        .count()
}

/// Start on the Navigation window, as the shell carries it out.
fn start(run: &mut PluginRun) {
    run.host().start_navigation();
    run.advance(0.2);
}

fn walks_line_again(run: &mut PluginRun, line: &[(f64, f64); 2]) {
    let (trail, _) = hunt_for(run, 60, &mut Vec::new());
    assert!(
        trail.iter().any(|t| metres(*t, line[0]) <= 4.0),
        "the first point again: {:#?}",
        log(run)
    );
    assert!(
        trail.iter().any(|t| metres(*t, line[1]) <= 4.0),
        "and the last: {:#?}",
        log(run)
    );
    assert_eq!(starts(run), 2, "{:#?}", log(run));
}

/// A route walked once and finished walks again from its first point when Start is pressed
/// again; reaching the end leaves the route chosen.
#[test]
fn a_route_walked_once_walks_again_when_started_again() {
    let (mut run, mut dir, line) = line_walked_once("hunt-once-again");
    let n = run.host().automation().expect("an engine");
    assert_eq!(n.where_to_hunt.route.as_deref(), Some("Line.nav"));
    run.place_player(HERE.0, HERE.1);
    run.advance(0.5);
    start(&mut run);
    walks_line_again(&mut run, &line);
    dir.cleanup().expect("cleaned up");
}

/// The journey to the waypoint is under way from Start, through a pause, to its end, where
/// Hunting a route stays on; a plan not started is none.
#[test]
fn the_journey_to_the_waypoint_is_under_way_from_start_to_its_end() {
    use pyreal_plugin_host::automation::route_edit::{NavAsk, PlannedStep, Spot};
    use pyreal_plugin_host::places;
    let (mut run, mut dir) = rig("hunt-to-waypoint", &[], Vec::new());
    let walks = |run: &mut PluginRun| {
        let n = run.host().automation().expect("an engine");
        n.nav_walks_to_waypoint()
    };
    let steps = [STEP, 2.0 * STEP]
        .map(|d| {
            let at = places::from_coords(HERE.0, HERE.1 + d, 0.0).expect("on the map");
            let (east, north, up) = places::global(&at);
            let cell = None;
            let spot = Spot {
                east,
                north,
                up,
                cell,
            };
            (PlannedStep::Point, spot)
        })
        .to_vec();
    run.host().nav_ask(NavAsk::NewRoute {
        steps,
        said: "To Waypoint: 2 steps.".into(),
        to_waypoint: true,
    });
    run.advance(0.5);
    assert!(!walks(&mut run), "planned, not started");
    start(&mut run);
    assert!(walks(&mut run), "started");
    run.host().ask_automation(Ask::Pause);
    run.advance(1.0);
    assert!(walks(&mut run), "paused");
    run.host().ask_automation(Ask::Resume);
    hunt_for(&mut run, 60, &mut Vec::new());
    assert!(
        has(&mut run, "Came to the end of To Waypoint."),
        "{:#?}",
        log(&mut run)
    );
    let n = run.host().automation().expect("an engine");
    assert!(n.engine.is_on(BotFeature::CombatRoute));
    assert!(!walks(&mut run), "at its end");
    dir.cleanup().expect("cleaned up");
}

/// Stop ends the navigation, and Start walks the route open in the window from its first point.
#[test]
fn a_route_walked_once_walks_again_when_stopped_and_started() {
    let (mut run, mut dir, line) = line_walked_once("hunt-stop-start");
    switch(&mut run, BotFeature::CombatRoute, false);
    let n = run.host().automation().expect("an engine");
    assert_eq!(n.where_to_hunt.route, None, "Stop ends the navigation");
    assert_eq!(n.route_edit.file.as_deref(), Some("Line.nav"));
    run.place_player(HERE.0, HERE.1);
    run.advance(0.5);
    start(&mut run);
    walks_line_again(&mut run, &line);
    dir.cleanup().expect("cleaned up");
}

/// A route at a portal standing at the last one's exit, Navigate's own and a RynthSuite route
/// file's alike: not used while the character is
/// still arriving nor for the server's delay after it, and used again when the server's own
/// message says it was too soon.
#[test]
fn a_routes_next_portal_waits_for_the_server_and_is_used_again_when_refused_as_too_soon() {
    for file in [true, false] {
        next_portal_waits(file);
    }
}

fn next_portal_waits(file: bool) {
    use pyreal_client_model::Request;
    use pyreal_plugin_host::automation::route_edit::{NavAsk, PlannedStep, Spot};
    const RIM: u32 = 0x8000_0902;
    let at = (HERE.0, HERE.1 + 6.0 / 240.0);
    let portal = ScriptedObject {
        id: RIM,
        name: "Obsidian Rim Portal".into(),
        obj_type: item_type::PORTAL,
        bitfield: bitfield::STUCK,
        place: Some(at),
        ..ScriptedObject::default()
    };
    let beyond = (HERE.0 + 10.0, HERE.1);
    let text = format!(
        "uTank2 NAV 1.2\n4\n2\n6\n{}\n{}\n0\n0\nObsidian Rim Portal\n14\nTrue\n{}\n{}\n0\n0\n{}\n{}\n0\n0\n",
        at.1, at.0, at.1, at.0, beyond.1, beyond.0
    );
    let (mut run, mut dir) = rig("route-portals", &[("Rim.nav", text)], vec![portal]);
    let spot = |(ns, ew): (f64, f64)| {
        let p = pyreal_plugin_host::places::from_coords(ns, ew, 0.0).expect("on the map");
        let (east, north, up) = pyreal_plugin_host::places::global(&p);
        Spot {
            east,
            north,
            up,
            cell: None,
        }
    };
    let exit = spot(beyond);
    let portal = PlannedStep::Portal {
        name: "Obsidian Rim Portal".into(),
        exit,
        sender: false,
    };
    if file {
        choose(
            &mut run,
            WhereToHunt {
                route: Some("Rim.nav".into()),
                ..WhereToHunt::default()
            },
        );
    } else {
        run.host().nav_ask(NavAsk::NewRoute {
            steps: vec![(portal, spot(at)), (PlannedStep::Point, exit)],
            said: "To Waypoint: 2 steps.".into(),
            to_waypoint: true,
        });
    }
    let uses = |run: &PluginRun| {
        run.requests()
            .iter()
            .filter(|r| matches!(r, Request::UseEvent(m) if m.object.0 == RIM))
            .count()
    };
    run.set_arriving(true);
    switch(&mut run, BotFeature::CombatRoute, true);
    run.advance(6.0);
    assert_eq!(uses(&run), 0, "still arriving: {:#?}", log(&mut run));
    run.set_arriving(false);
    run.advance(3.5);
    assert_eq!(uses(&run), 0, "the server's delay: {:#?}", log(&mut run));
    run.advance(1.0);
    assert_eq!(uses(&run), 1, "{:#?}", log(&mut run));
    run.server_says(&[pyreal_testkit::plugins::ui_event(
        &pyreal_protocol::comms::CommunicationWeenieError {
            error_type: pyreal_client_runtime::travel::TELEPORTED_TOO_RECENTLY,
        },
    )]);
    run.advance(3.0);
    assert_eq!(uses(&run), 1, "not at once: {:#?}", log(&mut run));
    run.advance(1.5);
    assert_eq!(uses(&run), 2, "used again: {:#?}", log(&mut run));
    dir.cleanup().expect("cleaned up");
}

/// Navigate's route at a person who sends the character on: talked to once and waited for, and
/// with nothing come of it the trip is stopped, says so and is planned again. Someone of the name
/// standing elsewhere is not walked to.
#[test]
fn a_person_navigate_talks_to_who_does_not_send_the_character_on_stops_the_trip() {
    for (off, uses_wanted, why) in [
        (
            6.0,
            1,
            "Aun Firanauri the Gate Keeper did not send your character on. Their reply in chat may explain why.",
        ),
        (40.0, 0, "Aun Firanauri the Gate Keeper was not found."),
    ] {
        person_step(off, uses_wanted, why);
    }
}

fn person_step(off: f64, uses_wanted: usize, why: &str) {
    use pyreal_client_model::Request;
    use pyreal_plugin_host::automation::route_edit::{NavAsk, PlannedStep, Spot};
    const KEEPER: u32 = 0x8000_0903;
    let listed = (HERE.0, HERE.1 + 6.0 / 240.0);
    let person = ScriptedObject {
        id: KEEPER,
        name: "Aun Firanauri the Gate Keeper".into(),
        obj_type: item_type::CREATURE,
        bitfield: bitfield::STUCK,
        place: Some((HERE.0, HERE.1 + off / 240.0)),
        ..ScriptedObject::default()
    };
    let (mut run, mut dir) = rig("route-person", &[], vec![person]);
    let spot = |(ns, ew): (f64, f64)| {
        let p = pyreal_plugin_host::places::from_coords(ns, ew, 0.0).expect("on the map");
        let (east, north, up) = pyreal_plugin_host::places::global(&p);
        Spot {
            east,
            north,
            up,
            cell: None,
        }
    };
    let exit = spot((HERE.0 + 10.0, HERE.1));
    let talk = PlannedStep::Portal {
        name: "Aun Firanauri the Gate Keeper".into(),
        exit,
        sender: true,
    };
    run.host().nav_ask(NavAsk::NewRoute {
        steps: vec![(talk, spot(listed)), (PlannedStep::Point, exit)],
        said: "To Waypoint: 2 steps.".into(),
        to_waypoint: true,
    });
    switch(&mut run, BotFeature::CombatRoute, true);
    let uses = |run: &PluginRun| {
        run.requests()
            .iter()
            .filter(|r| matches!(r, Request::UseEvent(m) if m.object.0 == KEEPER))
            .count()
    };
    let again = |run: &mut PluginRun| {
        let n = run.host().automation().expect("an engine");
        let (times, why) = n.nav_trip_again();
        (times, why.to_owned())
    };
    if uses_wanted > 0 {
        run.advance(25.0);
        assert_eq!(uses(&run), 1, "{:#?}", log(&mut run));
        assert_eq!(again(&mut run).0, 0, "a long speech is heard out");
    }
    run.advance(12.0);
    assert_eq!(uses(&run), uses_wanted, "{:#?}", log(&mut run));
    assert_eq!(again(&mut run), (1, why.to_owned()), "{:#?}", log(&mut run));
    dir.cleanup().expect("cleaned up");
}

#[test]
fn a_route_point_beside_a_portal_is_walked_to_straight_and_reached() {
    // The Town Network's routes stop a few metres short of the portal they take next. RynthAi
    // walks a route's leg straight at its point whatever portals stand by, so this one does too.
    let end = (HERE.0, HERE.1 + STEP);
    let portal = ScriptedObject {
        id: 0x8000_0901,
        name: "Portal to Nanto".into(),
        obj_type: item_type::PORTAL,
        bitfield: bitfield::STUCK,
        place: Some((end.0 + 3.0 / 240.0, end.1)),
        ..ScriptedObject::default()
    };
    let points = [(HERE.0, HERE.1 + STEP / 2.0), end];
    let (mut run, mut dir) = rig(
        "hunt-route-portal",
        &[("Net.nav", nav(4, &points))],
        vec![portal],
    );
    choose(
        &mut run,
        WhereToHunt {
            route: Some("Net.nav".into()),
            ..WhereToHunt::default()
        },
    );
    switch(&mut run, BotFeature::CombatRoute, true);
    let mut alive = Vec::new();
    let (trail, _) = hunt_for(&mut run, 30, &mut alive);
    assert!(
        trail.iter().any(|t| metres(*t, end) <= 4.0),
        "the point beside the portal was never reached: {:#?}",
        log(&mut run)
    );
    assert!(
        !run.moves().iter().any(|m| m.starts_with("travel")),
        "a leg went round the portal: {:?}",
        run.moves()
    );
    dir.cleanup().expect("cleaned up");
}
