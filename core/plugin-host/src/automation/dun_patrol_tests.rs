//! The dungeon patrol's decisions over a scripted world: the follow, the name of what took its
//! place, its settings, the route it walks, and what lays it again or ends it.

use std::cell::RefCell;
use std::collections::BTreeSet;

use pyreal_navigation::dungeon::{PatrolPoint, RouteShape, StuckOpening};

use super::*;

const PATROL_CELL: u32 = 0x5756_0124;
const OTHER_DUNGEON_CELL: u32 = 0x0083_0188;
const OUTDOOR_CELL: u32 = 0xC4B6_0002;

/// What the client knows, as a test sets it.
#[derive(Debug, Default)]
struct Scripted {
    portals: RefCell<Vec<PatrolPortal>>,
    doors: RefCell<Vec<DoorSighting>>,
    textures: Vec<u32>,
    hazard_world: HazardWorld,
}

impl PatrolWorld for Scripted {
    fn portals(&self) -> Vec<PatrolPortal> {
        self.portals.borrow().clone()
    }
    fn things(&self, _landblock: u16) -> Vec<DoorwayThing> {
        Vec::new()
    }
    fn textures(&self) -> Vec<u32> {
        self.textures.clone()
    }
    fn doors(&self) -> Vec<DoorSighting> {
        self.doors.borrow().clone()
    }
    fn hazard_world(&self) -> HazardWorld {
        self.hazard_world
    }
}

/// A store that remembers in memory.
#[derive(Debug, Default)]
struct Kept(RefCell<Vec<u32>>);

impl HazardStore for Kept {
    fn load(&self, block: u16) -> Vec<u32> {
        self.0
            .borrow()
            .iter()
            .copied()
            .filter(|c| landblock_of(*c) == block)
            .collect()
    }
    fn append(&self, _block: u16, cell: u32) {
        self.0.borrow_mut().push(cell);
    }
    fn remove_cell(&self, _block: u16, cell: u32) {
        self.0.borrow_mut().retain(|c| *c != cell);
    }
}

fn at(cell: u32) -> Place {
    Place {
        cell,
        x: 70.0,
        y: -80.0,
        z: 0.0,
    }
}

/// A running patrol's frame in its own dungeon, the run and the route walk on.
fn facts<'a>(world: &'a Scripted, now_ms: i64, route: Option<&Arc<Route>>) -> Facts<'a> {
    Facts {
        now_ms,
        here: Some(at(PATROL_CELL)),
        portaling: false,
        running: true,
        route_on: true,
        flag: true,
        hunt_route: route.cloned(),
        nav_path: String::new(),
        options: DungeonPatrolOptions::DEFAULT,
        portal_radius: 3.0,
        deaths: 0,
        keep_after_death: false,
        unlock_doors: false,
        given_up: Vec::new(),
        world,
    }
}

fn point(x: f64, doorway: bool, id: u32) -> PatrolPoint {
    PatrolPoint {
        x,
        y: -80.0,
        z: 0.0,
        doorway,
        id,
    }
}

/// A patrol of four points, two of them on doorways, started at point 2.
fn build(landblock: u16, portals: Vec<PatrolPortal>) -> DunPatrolBuild {
    let points = vec![
        point(60.0, false, 1),
        point(65.0, true, 2),
        point(70.0, false, 3),
        point(75.0, true, 4),
    ];
    let cell = (u32::from(landblock) << 16) | 0x0124;
    DunPatrolBuild {
        landblock,
        player_cell: cell,
        start_cell: cell,
        options: DungeonPatrolOptions::DEFAULT,
        route: LaidRoute {
            shape: RouteShape::Circular,
            points: points.clone(),
        },
        lap: points,
        start_idx: 2,
        evacuated: false,
        walk_out: None,
        portal_report: None,
        portals,
        hazards: Some(BTreeSet::from([cell + 1])),
        surface_hazards: BTreeSet::new(),
        cells: 3,
        mapped: true,
        plan: None,
        shut_openings: BTreeSet::new(),
    }
}

fn built(b: DunPatrolBuild) -> PatrolOutcome {
    let cell = b.start_cell;
    PatrolOutcome {
        result: Ok(b),
        log: Vec::new(),
        cells: vec![cell, cell + 1, 0, cell + 3],
        stuck: None,
        explore: None,
        route: None,
    }
}

fn asks(dos: &[Do]) -> Vec<&PatrolAsk> {
    dos.iter()
        .filter_map(|d| match d {
            Do::Ask(a) => Some(&**a),
            _ => None,
        })
        .collect()
}

fn said(dos: &[Do]) -> Vec<String> {
    dos.iter()
        .filter_map(|d| match d {
            Do::Say(l) => Some(l.clone()),
            _ => None,
        })
        .collect()
}

fn installed(dos: &[Do]) -> Option<(Arc<Route>, usize)> {
    dos.iter().find_map(|d| match d {
        Do::Install { route, start } => Some((Arc::clone(route), *start)),
        _ => None,
    })
}

/// A patrol started with the Patrol key and answered: the patrol and its route.
fn running(world: &Scripted, store: &Kept) -> (DunPatrol, Arc<Route>) {
    let mut p = DunPatrol::default();
    p.want_start();
    let dos = p.tick(&facts(world, 0, None), store);
    assert_eq!(asks(&dos).len(), 1, "{dos:?}");
    p.asked_as(7);
    let dos = p.answered(
        7,
        &built(build(0x5756, Vec::new())),
        &facts(world, 10, None),
    );
    let (route, start) = installed(&dos).expect("installed");
    assert_eq!(start, 2);
    assert!(p.is_active());
    (p, route)
}

#[test]
fn the_patrol_follows_into_another_dungeon_only_through_a_portal_taken_while_it_runs() {
    use PatrolFollow as P;
    let lb = landblock_of(PATROL_CELL);
    let d = |cell, dungeon, portaling, tried, death, running| {
        decide_patrol_follow(lb, cell, dungeon, portaling, tried, death, running, false)
    };
    let other = Some(landblock_of(OTHER_DUNGEON_CELL));
    assert_eq!(
        d(OTHER_DUNGEON_CELL, true, false, None, None, true),
        P::Follow
    );
    assert_eq!(
        d(OTHER_DUNGEON_CELL, true, false, None, None, false),
        P::CameWhileStopped
    );
    assert_eq!(d(PATROL_CELL + 5, true, false, None, None, true), P::None);
    assert_eq!(d(OUTDOOR_CELL, false, false, None, None, true), P::None);
    assert_eq!(d(0xC4B6_0105, false, false, None, None, true), P::None);
    assert_eq!(d(OTHER_DUNGEON_CELL, true, true, None, None, true), P::None);
    assert_eq!(
        d(OTHER_DUNGEON_CELL, true, false, other, None, true),
        P::None
    );
    assert_eq!(
        d(OTHER_DUNGEON_CELL, true, false, None, Some(30_000), true),
        P::AfterDeath
    );
    assert_eq!(
        d(
            OTHER_DUNGEON_CELL,
            true,
            false,
            None,
            Some(PATROL_FOLLOW_DEATH_MS + 1),
            true
        ),
        P::Follow
    );
    assert_eq!(d(0, true, false, None, None, true), P::None);
    // Keep Hunting After Death: the patrol is the mode through a death too.
    let k = |cell, dungeon, portaling| {
        decide_patrol_follow(lb, cell, dungeon, portaling, None, Some(30_000), true, true)
    };
    assert_eq!(k(OTHER_DUNGEON_CELL, true, false), P::Follow);
    assert_eq!(k(OUTDOOR_CELL, false, false), P::None);
    assert_eq!(k(OTHER_DUNGEON_CELL, true, true), P::None);
}

#[test]
fn what_took_the_patrols_place_is_named_as_rynthai_names_it() {
    assert_eq!(
        patrol_replacement_name(r"C:\Games\RynthSuite\RynthAi\NavProfiles\ToSomewhere.nav"),
        "nav route 'ToSomewhere'"
    );
    assert_eq!(
        patrol_replacement_name("ToSomewhere.nav"),
        "nav route 'ToSomewhere'"
    );
    assert_eq!(
        patrol_replacement_name("<embedded:Hunt>"),
        "the meta's route 'Hunt'"
    );
    assert_eq!(patrol_replacement_name(""), "another route");
}

#[test]
fn where_to_hunts_settings_are_the_patrols_in_range_and_a_fresh_one_is_the_default() {
    use pyreal_automation::Coverage;
    let fresh = patrol_options_from(&WhereToHunt::default());
    assert_eq!(fresh, DungeonPatrolOptions::DEFAULT, "{}", fresh.describe());
    let w = WhereToHunt {
        coverage: Coverage::Loops,
        dead_ends: 99,
        look_in: 1.0,
        sight: 200.0,
        avoid_floors: false,
        wall_distance: 9.0,
        ..WhereToHunt::default()
    };
    let o = patrol_options_from(&w);
    assert_eq!(o.coverage, PatrolCoverage::LoopsOnly);
    assert_eq!(o.max_dead_end_cells, 30);
    assert!((o.look_in_room_meters - 3.0).abs() < 1e-9);
    assert!((o.sight_meters - 60.0).abs() < 1e-9);
    assert!(!o.avoid_hazard_floors, "floors off");
    // The most is 4 m since the floor map (2026-12-14); it was 2 m.
    assert!((o.wall_clearance - 4.0).abs() < 1e-9, "walls 9 to 4 m");
    // In range, every value passes through (`OptionsFromSettings`).
    let w = WhereToHunt {
        coverage: Coverage::Loops,
        dead_ends: 5,
        wall_distance: 1.5,
        look_in: 20.0,
        sight: 25.0,
        ..WhereToHunt::default()
    };
    let o = patrol_options_from(&w);
    assert!(
        o.coverage == PatrolCoverage::LoopsOnly
            && o.max_dead_end_cells == 5
            && o.avoid_hazard_floors
            && (o.wall_clearance - 1.5).abs() < 1e-9
            && (o.look_in_room_meters - 20.0).abs() < 1e-9
            && (o.sight_meters - 25.0).abs() < 1e-9,
        "{}",
        o.describe()
    );
    assert!(o.describe().contains("walls 1.5 m"), "{}", o.describe());
    let o = patrol_options_from(&WhereToHunt {
        wall_distance: 0.1,
        ..WhereToHunt::default()
    });
    assert!((o.wall_clearance - 0.5).abs() < 1e-9, "walls 0.1 to 0.5 m");
    for (c, want) in [
        (Coverage::Patrol, PatrolCoverage::WholeDungeon),
        (Coverage::Everything, PatrolCoverage::Everything),
        (Coverage::Sweep, PatrolCoverage::Sweep),
        (Coverage::Explore, PatrolCoverage::WholeDungeon),
    ] {
        let w = WhereToHunt {
            coverage: c,
            ..WhereToHunt::default()
        };
        assert_eq!(patrol_options_from(&w).coverage, want, "{c:?}");
    }
}

#[test]
fn the_built_route_walks_doorway_points_tight_each_in_the_cell_the_build_found() {
    let b = build(0x5756, Vec::new());
    let start = b.start_cell;
    let r = route_of_build(&b, &[start, start + 1, 0, start + 3]);
    assert_eq!(r.name, ROUTE_NAME);
    assert_eq!(r.kind, RouteKind::Circular);
    let kinds: Vec<(bool, u32)> = r
        .points
        .iter()
        .map(|p| match p {
            Waypoint::Doorway(at) => (true, at.cell),
            Waypoint::Walk(at) => (false, at.cell),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(
        kinds,
        [
            (false, start),
            (true, start + 1),
            (false, start),
            (true, start + 3)
        ],
        "a point the build found no cell for is in the start cell"
    );
    let p = r.points[1].place().expect("a place");
    assert!((p.x - 65.0).abs() < 1e-4 && (p.y + 80.0).abs() < 1e-4);
}

#[test]
fn the_patrol_key_lays_the_patrol_turns_on_what_walks_it_and_says_so() {
    let world = Scripted {
        textures: vec![0x0500_1234],
        ..Scripted::default()
    };
    // A portal in the dungeon, and one in another landblock left out.
    let mut near = PatrolPortal::new(0x7000_0002, "Surface Portal", 72.0, -70.0, 0.0);
    near.cell = PATROL_CELL;
    let mut far = PatrolPortal::new(0x7000_0001, "Elsewhere", 10.0, 10.0, 0.0);
    far.cell = OTHER_DUNGEON_CELL;
    world.portals.borrow_mut().extend([near, far]);
    let store = Kept::default();
    store.append(0x5756, PATROL_CELL + 9);
    let mut p = DunPatrol::default();
    p.want_start();
    assert!(p.is_starting());
    let dos = p.tick(&facts(&world, 0, None), &store);
    let a = asks(&dos);
    assert_eq!(a.len(), 1, "{dos:?}");
    assert_eq!(a[0].player_cell, PATROL_CELL);
    assert_eq!(a[0].stored_hazards, BTreeSet::from([PATROL_CELL + 9]));
    assert!(a[0].live_hazards.contains(&(PATROL_CELL + 9)), "seeded");
    assert_eq!(a[0].hazard_textures, [0x0500_1234]);
    let ids: Vec<u32> = a[0].portals.iter().map(|q| q.id).collect();
    assert_eq!(ids, [0x7000_0002]);
    assert!((a[0].portals[0].radius - 3.0).abs() < 1e-9);
    assert!(!a[0].follow && a[0].stuck.is_none());
    // Nothing more is decided until the travel answers.
    assert!(p.tick(&facts(&world, 5, None), &store).is_empty());
    p.asked_as(3);
    assert!(
        p.answered(
            4,
            &built(build(0x5756, Vec::new())),
            &facts(&world, 8, None)
        )
        .is_empty(),
        "another build's answer"
    );
    let mut f = facts(&world, 10, None);
    f.flag = false;
    let dos = p.answered(3, &built(build(0x5756, Vec::new())), &f);
    assert!(dos.contains(&Do::TurnOn), "{dos:?}");
    assert!(dos.contains(&Do::Flag(true)), "{dos:?}");
    assert_eq!(installed(&dos).map(|(_, s)| s), Some(2));
    assert_eq!(
        said(&dos),
        ["DunNav-Patrol: 3 cells, 4 waypoints, 2 of them lined up on doorways. Circular patrol started, skipped 2 blocked waypoint(s), 1 hazard cell(s) avoided"]
    );
    assert!(p.is_active() && !p.is_starting());
}

#[test]
fn outdoors_the_patrol_is_refused_with_rynthais_line_and_the_key_goes_off() {
    let world = Scripted::default();
    let store = Kept::default();
    let mut p = DunPatrol::default();
    p.want_start();
    let mut f = facts(&world, 0, None);
    f.here = Some(at(OUTDOOR_CELL));
    let dos = p.tick(&f, &store);
    assert!(asks(&dos).is_empty());
    assert_eq!(said(&dos), [NOT_IN_DUNGEON]);
    assert!(dos.contains(&Do::Flag(false)));
    assert!(!p.is_active());
}

#[test]
fn a_new_hazard_sighted_lays_the_patrol_again_round_it() {
    let world = Scripted::default();
    let store = Kept::default();
    let (mut p, route) = running(&world, &store);
    assert!(asks(&p.tick(&facts(&world, 100, Some(&route)), &store)).is_empty());
    p.hazards
        .maybe_register_hazard(0x7000_0009, "Pool of Lava", Some(PATROL_CELL + 2), &store);
    assert_eq!(
        store.load(0x5756),
        [PATROL_CELL + 2],
        "kept for later visits"
    );
    let dos = p.tick(&facts(&world, 200, Some(&route)), &store);
    let a = asks(&dos);
    assert_eq!(a.len(), 1);
    assert!(a[0].live_hazards.contains(&(PATROL_CELL + 2)));
    p.asked_as(9);
    let dos = p.answered(
        9,
        &built(build(0x5756, Vec::new())),
        &facts(&world, 300, Some(&route)),
    );
    assert!(!dos.contains(&Do::TurnOn), "a rebuild turns nothing on");
    assert_eq!(
        said(&dos),
        ["DunNav-Patrol: new hazard sighted. Rerouted around it (1 hazard cell(s) avoided)."]
    );
    let (route, _) = installed(&dos).expect("installed");
    assert!(asks(&p.tick(&facts(&world, 400, Some(&route)), &store)).is_empty());
}

#[test]
fn a_cell_marked_by_hand_or_a_floor_picture_listed_lays_the_patrol_again() {
    let world = Scripted::default();
    let store = Kept::default();
    let (mut p, route) = running(&world, &store);
    assert!(p.hazards.add_hazard_cell(PATROL_CELL + 3, &store));
    let dos = p.tick(&facts(&world, 100, Some(&route)), &store);
    let a = asks(&dos);
    assert_eq!(a.len(), 1, "{dos:?}");
    assert!(a[0].live_hazards.contains(&(PATROL_CELL + 3)));
    assert!(a[0].stored_hazards.contains(&(PATROL_CELL + 3)));
    p.asked_as(21);
    let dos = p.answered(
        21,
        &built(build(0x5756, Vec::new())),
        &facts(&world, 200, Some(&route)),
    );
    let (route, _) = installed(&dos).expect("installed");
    assert!(asks(&p.tick(&facts(&world, 300, Some(&route)), &store)).is_empty());
    // A picture put on the list (`/ra hazard texture add`) lays it again with the new list.
    p.hazards.hazard_textures_changed();
    assert_eq!(
        asks(&p.tick(&facts(&world, 400, Some(&route)), &store)).len(),
        1
    );
}

#[test]
fn changed_settings_lay_the_patrol_again_once_they_stay_put_for_a_second() {
    let world = Scripted::default();
    let store = Kept::default();
    let (mut p, route) = running(&world, &store);
    let changed = |now, route: &Arc<Route>| {
        let mut f = facts(&world, now, Some(route));
        f.options.coverage = PatrolCoverage::Everything;
        f
    };
    assert!(asks(&p.tick(&changed(1000, &route), &store)).is_empty());
    assert!(asks(&p.tick(&changed(1500, &route), &store)).is_empty());
    let dos = p.tick(&changed(2000, &route), &store);
    assert_eq!(asks(&dos).len(), 1, "{dos:?}");
    assert_eq!(asks(&dos)[0].options.coverage, PatrolCoverage::Everything);
    p.asked_as(11);
    let mut b = build(0x5756, Vec::new());
    b.options.coverage = PatrolCoverage::Everything;
    let dos = p.answered(11, &built(b), &changed(2100, &route));
    let line = said(&dos).join("|");
    assert!(
        line.starts_with(
            "DunNav-Patrol: patrol settings changed. Rebuilt from here, 4 waypoints (coverage"
        ),
        "{line}"
    );
    let (route, _) = installed(&dos).expect("installed");
    assert!(
        asks(&p.tick(&changed(5000, &route), &store)).is_empty(),
        "as built now"
    );
}

#[test]
fn turning_the_floors_off_or_moving_the_walls_lays_the_patrol_again_with_them() {
    let world = Scripted::default();
    let store = Kept::default();
    let (mut p, route) = running(&world, &store);
    // The settings as Where to Hunt holds them after the row's change.
    let w = WhereToHunt {
        avoid_floors: false,
        wall_distance: 1.75,
        ..WhereToHunt::default()
    };
    let changed = |now, route: &Arc<Route>| {
        let mut f = facts(&world, now, Some(route));
        f.options = patrol_options_from(&w);
        f
    };
    assert!(
        asks(&p.tick(&changed(1000, &route), &store)).is_empty(),
        "settling"
    );
    let dos = p.tick(&changed(2000, &route), &store);
    let a = asks(&dos);
    assert_eq!(a.len(), 1, "{dos:?}");
    assert!(!a[0].options.avoid_hazard_floors);
    assert!((a[0].options.wall_clearance - 1.75).abs() < 1e-9);
    p.asked_as(12);
    let mut b = build(0x5756, Vec::new());
    b.options = a[0].options;
    let dos = p.answered(12, &built(b), &changed(2100, &route));
    let line = said(&dos).join("|");
    assert!(
        line.contains("lava/acid floors walked, walls 1.75 m"),
        "{line}"
    );
    let (route, _) = installed(&dos).expect("installed");
    assert!(
        asks(&p.tick(&changed(5000, &route), &store)).is_empty(),
        "as built now"
    );
}

#[test]
fn a_portal_coming_into_view_lays_the_patrol_again_round_it() {
    let world = Scripted::default();
    let store = Kept::default();
    let (mut p, route) = running(&world, &store);
    // On the lap, between its points.
    let mut portal = PatrolPortal::new(0x7000_0005, "Summoned Portal", 72.0, -80.0, 0.0);
    portal.cell = PATROL_CELL;
    world.portals.borrow_mut().push(portal.clone());
    // Looked for once a second after the build.
    assert!(asks(&p.tick(&facts(&world, 500, Some(&route)), &store)).is_empty());
    let dos = p.tick(&facts(&world, 1100, Some(&route)), &store);
    assert_eq!(asks(&dos).len(), 1, "{dos:?}");
    assert!(dos
        .iter()
        .any(|d| matches!(d, Do::Log(l) if l.contains("came into view"))));
    p.asked_as(12);
    let dos = p.answered(
        12,
        &built(build(0x5756, vec![portal])),
        &facts(&world, 1200, Some(&route)),
    );
    assert_eq!(
        said(&dos),
        ["DunNav-Patrol: a portal came into view. Rerouted to keep out of it (1 portal(s) kept out of)."]
    );
    let (route, _) = installed(&dos).expect("installed");
    assert!(asks(&p.tick(&facts(&world, 2500, Some(&route)), &store)).is_empty());
    // Out of sight in another cell it is still known: no rebuild when it comes back.
    world.portals.borrow_mut().clear();
    let mut f = facts(&world, 3600, Some(&route));
    f.here = Some(at(PATROL_CELL + 1));
    assert!(asks(&p.tick(&f, &store)).is_empty());
}

#[test]
fn another_route_in_the_patrols_place_ends_it_and_says_what_took_it() {
    let world = Scripted::default();
    let store = Kept::default();
    let (mut p, _) = running(&world, &store);
    let file = Arc::new(Route {
        name: "ToSomewhere".into(),
        kind: RouteKind::Circular,
        points: vec![Waypoint::Walk(at(PATROL_CELL))],
    });
    let mut f = facts(&world, 100, Some(&file));
    f.nav_path = "ToSomewhere.nav".into();
    let dos = p.tick(&f, &store);
    assert_eq!(
        said(&dos),
        ["Dungeon Patrol ended: nav route 'ToSomewhere' is the route now. Press Patrol to patrol again."]
    );
    assert!(dos.iter().any(|d| matches!(
        d,
        Do::Log(l) if l == "DunNav-Patrol: ended - nav route 'ToSomewhere' is the route now."
    )));
    assert!(dos.contains(&Do::Flag(false)));
    assert!(!p.is_active() && p.route().is_none());
    assert!(p.tick(&f, &store).is_empty(), "ended once");
}

/// End Navigation, the Patrol key off or no route picked while the travel's patrol is the route:
/// Where to Hunt names no route, so the patrol's route is dropped and the patrol stands down.
#[test]
fn no_route_chosen_drops_the_patrols_route_and_ends_the_patrol() {
    let world = Scripted::default();
    let store = Kept::default();
    let (p, route) = running(&world, &store);
    let mut n = crate::automation::Native::open(None, "DreamWeave", "Mira");
    n.dun_patrol = p;
    n.hunt.set_route(Some(Arc::clone(&route)));
    n.set_patrol_flag(true);
    // Hunting a route turned off leaves the patrol waiting, still the route.
    let w = n.where_to_hunt.clone();
    n.set_where_to_hunt(w);
    assert!(n.hunt.route().is_some(), "no route was already chosen");
    n.drop_route();
    assert!(n.hunt.route().is_none(), "the patrol's route dropped");
    assert!(!n.dun_patrol.is_active() && n.dun_patrol.route().is_none());
    assert!(!n.where_to_hunt.patrol, "the Patrol key off");
    let mut f = facts(&world, 100, None);
    f.flag = false;
    assert!(n.dun_patrol.tick(&f, &store).is_empty(), "not laid again");

    // A walk's route with no file behind it is dropped too.
    let walk = Arc::new(Route {
        name: "Dungeon walk".into(),
        kind: RouteKind::Once,
        points: vec![Waypoint::Walk(at(PATROL_CELL))],
    });
    n.hunt.set_route(Some(walk));
    n.drop_route();
    assert!(n.hunt.route().is_none());
}

/// A re-lay with the very points walked (a hazard re-lay just after a portal one, the Patrol key
/// pressed again where the patrol stands) is still the patrol's route: it goes on, and the Patrol
/// key stays on so it can be turned off.
#[test]
fn a_relay_with_the_points_already_walked_stays_the_patrols_route() {
    let world = Scripted::default();
    let store = Kept::default();
    let (mut p, route) = running(&world, &store);
    let mut n = crate::automation::Native::open(None, "DreamWeave", "Mira");
    n.install_walk(Arc::clone(&route), 2);
    p.hazards
        .maybe_register_hazard(0x7000_0009, "Pool of Lava", Some(PATROL_CELL + 2), &store);
    assert_eq!(
        asks(&p.tick(&facts(&world, 100, Some(&route)), &store)).len(),
        1
    );
    p.asked_as(9);
    let dos = p.answered(
        9,
        &built(build(0x5756, Vec::new())),
        &facts(&world, 200, Some(&route)),
    );
    let (again, start) = installed(&dos).expect("installed");
    assert!(
        !Arc::ptr_eq(&again, &route) && *again == *route,
        "the same points"
    );
    n.install_walk(Arc::clone(&again), start);
    let held = n.hunt.route();
    assert!(held.as_ref().is_some_and(|r| Arc::ptr_eq(r, &again)));
    let dos = p.tick(&facts(&world, 300, held.as_ref()), &store);
    assert!(said(&dos).is_empty(), "{dos:?}");
    assert!(!dos.contains(&Do::Flag(false)), "{dos:?}");
    assert!(p.is_active());
}

/// The Patrol key turned off while the travel lays its start: the answer is not walked, and
/// nothing is turned back on.
#[test]
fn the_patrol_key_off_before_the_start_is_laid_drops_it() {
    let world = Scripted::default();
    let store = Kept::default();
    let mut n = crate::automation::Native::open(None, "DreamWeave", "Mira");
    // The lap's start: with Patrol Follows Monsters on the key starts the rounds instead
    // (`dun_hunt_tests`, the same rule).
    n.where_to_hunt.follows_monsters = false;
    let mut w = n.where_to_hunt.clone();
    w.patrol = true;
    n.set_where_to_hunt(w.clone());
    let dos = n.dun_patrol.tick(&facts(&world, 0, None), &store);
    assert_eq!(asks(&dos).len(), 1, "{dos:?}");
    n.dun_patrol.asked_as(7);
    w.patrol = false;
    n.set_where_to_hunt(w);
    let mut f = facts(&world, 10, None);
    f.flag = false;
    let dos = n
        .dun_patrol
        .answered(7, &built(build(0x5756, Vec::new())), &f);
    assert!(dos.is_empty(), "{dos:?}");
    assert!(!n.dun_patrol.is_active() && !n.dun_patrol.is_starting());
    assert!(n.dun_patrol.tick(&f, &store).is_empty(), "not asked again");
}

#[test]
fn with_the_run_or_the_route_walk_off_the_patrol_waits_and_goes_on_after() {
    let world = Scripted::default();
    let store = Kept::default();
    let (mut p, route) = running(&world, &store);
    p.hazards
        .maybe_register_hazard(1, "Lava", Some(PATROL_CELL + 2), &store);
    let mut f = facts(&world, 100, Some(&route));
    f.running = false;
    assert!(p.tick(&f, &store).is_empty());
    let mut f = facts(&world, 200, Some(&route));
    f.route_on = false;
    f.flag = false;
    assert!(p.tick(&f, &store).is_empty());
    assert!(p.is_active(), "still the mode");
    // On again: the Patrol key shows it, and the hazard is gone round.
    let mut f = facts(&world, 300, Some(&route));
    f.flag = false;
    let dos = p.tick(&f, &store);
    assert!(dos.contains(&Do::Flag(true)), "{dos:?}");
    assert_eq!(asks(&dos).len(), 1);
}

#[test]
fn a_rebuild_refused_for_no_dungeon_or_no_walkable_route_ends_the_patrol() {
    for refusal in [DunBuildRefusal::NotInDungeon, DunBuildRefusal::EmptyRoute] {
        let world = Scripted::default();
        let store = Kept::default();
        let (mut p, route) = running(&world, &store);
        p.hazards
            .maybe_register_hazard(1, "Lava", Some(PATROL_CELL + 2), &store);
        assert_eq!(
            asks(&p.tick(&facts(&world, 100, Some(&route)), &store)).len(),
            1
        );
        p.asked_as(20);
        let dos = p.answered(
            20,
            &PatrolOutcome::refused(refusal, "no"),
            &facts(&world, 200, Some(&route)),
        );
        assert!(said(&dos).is_empty(), "a rebuild says nothing");
        assert!(!p.is_active(), "{refusal:?}");
    }
    // Any other refusal keeps the old route, and isn't asked again until something changes.
    let world = Scripted::default();
    let store = Kept::default();
    let (mut p, route) = running(&world, &store);
    p.hazards
        .maybe_register_hazard(1, "Lava", Some(PATROL_CELL + 2), &store);
    assert_eq!(
        asks(&p.tick(&facts(&world, 100, Some(&route)), &store)).len(),
        1
    );
    p.asked_as(21);
    p.answered(
        21,
        &PatrolOutcome::refused(DunBuildRefusal::Other, "empty"),
        &facts(&world, 200, Some(&route)),
    );
    assert!(p.is_active());
    assert!(asks(&p.tick(&facts(&world, 300, Some(&route)), &store)).is_empty());
}

#[test]
fn into_another_dungeon_through_a_portal_the_patrol_is_laid_there() {
    let world = Scripted::default();
    let store = Kept::default();
    let (mut p, route) = running(&world, &store);
    assert!(p.tick(&facts(&world, 100, Some(&route)), &store).is_empty());
    let mut f = facts(&world, 200, Some(&route));
    f.here = Some(at(OTHER_DUNGEON_CELL));
    let dos = p.tick(&f, &store);
    let a = asks(&dos);
    assert_eq!(a.len(), 1, "{dos:?}");
    assert!(a[0].follow, "the travel tells a dungeon from a building");
    p.asked_as(30);
    let dos = p.answered(30, &built(build(0x0083, Vec::new())), &f);
    assert_eq!(
        said(&dos),
        ["DunNav-Patrol: followed you into dungeon 0x0083. 4 waypoints, patrolling here, 1 hazard cell(s) avoided. Turn Patrol off or load a route to end it."]
    );
    assert_eq!(p.landblock(), Some(0x0083));
}

#[test]
fn into_a_building_the_patrol_does_nothing() {
    let world = Scripted::default();
    let store = Kept::default();
    let (mut p, route) = running(&world, &store);
    assert!(p.tick(&facts(&world, 100, Some(&route)), &store).is_empty());
    let mut f = facts(&world, 200, Some(&route));
    f.here = Some(at(0xC4B6_0105));
    assert_eq!(asks(&p.tick(&f, &store)).len(), 1);
    p.asked_as(31);
    let dos = p.answered(
        31,
        &PatrolOutcome::refused(DunBuildRefusal::Building, "a building"),
        &f,
    );
    assert!(dos.is_empty(), "{dos:?}");
    assert_eq!(p.landblock(), Some(0x5756));
}

#[test]
fn sent_to_another_dungeon_by_a_death_the_patrol_says_so_unless_it_keeps_hunting() {
    for keep in [false, true] {
        let world = Scripted::default();
        let store = Kept::default();
        let (mut p, route) = running(&world, &store);
        assert!(p.tick(&facts(&world, 100, Some(&route)), &store).is_empty());
        let mut f = facts(&world, 30_000, Some(&route));
        f.deaths = 1;
        f.keep_after_death = keep;
        assert!(p.tick(&f, &store).is_empty());
        f.now_ms = 40_000;
        f.here = Some(at(OTHER_DUNGEON_CELL));
        let dos = p.tick(&f, &store);
        if keep {
            assert_eq!(asks(&dos).len(), 1, "{dos:?}");
            p.asked_as(40);
            let dos = p.answered(40, &built(build(0x0083, Vec::new())), &f);
            assert_eq!(
                said(&dos)[0],
                "Dungeon Patrol: in dungeon 0x0083 after the death; patrolling here (Keep Hunting After Death)."
            );
        } else {
            assert!(asks(&dos).is_empty());
            assert_eq!(
                said(&dos),
                ["Dungeon Patrol: you are in dungeon 0x0083 (after a death); the patrol was for dungeon 0x5756. Press Patrol to patrol here."]
            );
            // Once per dungeon.
            f.now_ms = 41_000;
            assert!(p.tick(&f, &store).is_empty());
        }
    }
}

#[test]
fn stuck_for_good_the_opening_is_closed_and_the_patrol_laid_round_it() {
    let world = Scripted::default();
    let store = Kept::default();
    let (mut p, route) = running(&world, &store);
    let mut f = facts(&world, 100, Some(&route));
    f.given_up = vec![(3, "stuck".into())];
    let dos = p.tick(&f, &store);
    let a = asks(&dos);
    assert_eq!(a.len(), 1, "{dos:?}");
    let s = a[0].stuck.as_ref().expect("a stuck ask");
    assert_eq!(s.active_idx, 3);
    assert_eq!(s.cell, PATROL_CELL);
    assert_eq!(s.route.points.len(), 4);
    assert_eq!(s.note, " (stuck)");
    p.asked_as(50);
    let mut out = built(build(0x5756, Vec::new()));
    out.stuck = Some(StuckOpening {
        keys: BTreeSet::from([0x0124_0125_u64]),
        note: "cells 0124 and 0125".into(),
        in_doorway: Vec::new(),
        spot: None,
    });
    let dos = p.answered(50, &out, &facts(&world, 200, Some(&route)));
    assert_eq!(
        said(&dos),
        ["DunNav-Patrol: couldn't get past something between cells 0124 and 0125 (not on the dungeon map). Patrolling round it."]
    );
    assert!(dos
        .iter()
        .any(|d| matches!(d, Do::Log(l) if l.contains("laid again round 1 opening(s)"))));
    let (route, _) = installed(&dos).expect("installed");
    // The opening stays closed for the next build in this dungeon.
    p.hazards
        .maybe_register_hazard(1, "Lava", Some(PATROL_CELL + 2), &store);
    let dos = p.tick(&facts(&world, 300, Some(&route)), &store);
    assert_eq!(asks(&dos)[0].stuck_edges, BTreeSet::from([0x0124_0125_u64]));
    p.asked_as(51);
    let dos = p.answered(
        51,
        &built(build(0x5756, Vec::new())),
        &facts(&world, 400, Some(&route)),
    );
    let (route, _) = installed(&dos).expect("installed");
    // Nothing found to close: the walk goes on as it is.
    let mut f = facts(&world, 500, Some(&route));
    f.given_up = vec![(1, String::new())];
    let dos = p.tick(&f, &store);
    assert_eq!(asks(&dos).len(), 1);
    p.asked_as(52);
    let dos = p.answered(
        52,
        &PatrolOutcome::refused(DunBuildRefusal::Other, ""),
        &facts(&world, 600, Some(&route)),
    );
    assert!(dos.is_empty(), "{dos:?}");
    assert!(p.is_active());
}

#[test]
fn a_start_the_map_was_not_ready_for_is_asked_again_and_said_only_when_given_up() {
    let world = Scripted::default();
    let store = Kept::default();
    let mut p = DunPatrol::default();
    p.want_start();
    let mut now = 0;
    for _ in 0..=START_RETRIES {
        let dos = p.tick(&facts(&world, now, None), &store);
        assert_eq!(asks(&dos).len(), 1, "at {now}: {dos:?}");
        p.asked_as(1);
        let dos = p.answered(
            1,
            &PatrolOutcome::refused(DunBuildRefusal::NotReady, "no_world"),
            &facts(&world, now, None),
        );
        if p.is_starting() {
            assert!(dos.is_empty(), "{dos:?}");
            assert!(p.tick(&facts(&world, now + 500, None), &store).is_empty());
        } else {
            assert_eq!(
                said(&dos),
                ["DunNav-Patrol: the dungeon map isn't loaded yet. Press Patrol to try again."]
            );
        }
        now += START_RETRY_MS;
    }
    assert!(!p.is_starting());
}

/// In 0x0024 the patrol is asked to keep out of End of Retail's sheets and to walk round its three
/// Dispel All Traps; with Avoid Lava/Acid Floors off it is given no circles.
#[test]
fn the_patrol_is_asked_round_the_servers_hazards_for_the_worlds_era() {
    const CELL: u32 = 0x0024_0100;
    let world = Scripted::default();
    let store = Kept::default();
    for avoid in [true, false] {
        let mut f = facts(&world, 0, None);
        f.here = Some(at(CELL));
        f.options.avoid_hazard_floors = avoid;
        let mut p = DunPatrol::default();
        p.want_start();
        let dos = p.tick(&f, &store);
        let a = asks(&dos);
        assert_eq!(a.len(), 1, "{dos:?}");
        let names: Vec<&str> = a[0].hazard_spots.iter().map(|s| s.name.as_str()).collect();
        if avoid {
            assert_eq!(names, ["Dispel All Trap"; 3]);
        } else {
            assert!(names.is_empty());
        }
    }
    // Matron Hive North's acid sheets are its floor cells.
    let mut f = facts(&world, 0, None);
    f.here = Some(at(0x6347_0104));
    let mut p = DunPatrol::default();
    p.want_start();
    let dos = p.tick(&f, &store);
    let a = asks(&dos);
    assert_eq!(a.len(), 1, "{dos:?}");
    assert!(a[0].sheet_cells.contains(&0x6347_0139));
    assert_eq!(a[0].sheet_cells.len(), 18);
}

/// 0x0138's cold air is AC1999's alone: Empyrean's launch world places none there.
#[test]
fn a_1999_protocol_world_is_asked_round_ac1999s_hazards() {
    let store = Kept::default();
    for (hazard_world, any) in [(HazardWorld::Ac1999, true), (HazardWorld::Launch, false)] {
        let world = Scripted {
            hazard_world,
            ..Scripted::default()
        };
        let mut f = facts(&world, 0, None);
        f.here = Some(at(0x0138_0104));
        let mut p = DunPatrol::default();
        p.want_start();
        let dos = p.tick(&f, &store);
        let a = asks(&dos);
        assert_eq!(a.len(), 1, "{dos:?}");
        assert_eq!(!a[0].hazard_spots.is_empty(), any, "{hazard_world:?}");
    }
}

/// A hot spot's hurt line keeps where the character stood in its world's own file, which the next
/// login reads back; another world's folder starts with none.
#[test]
fn a_hurt_is_learned_into_the_worlds_own_file() {
    use pyreal_automation::{Clock, FakeClock, Log, WallTime};
    use pyreal_client_contract::chat::interface::ChatMessage;
    use pyreal_client_contract::GameView;
    use pyreal_client_runtime::frame_hook::Places;
    use pyreal_primitives::{CellId, Frame, ObjectId, Position, Quat, Vec3};

    #[derive(Debug)]
    struct NoView;
    impl GameView for NoView {}
    struct At(Position);
    impl Places for At {
        fn player(&self) -> Option<Position> {
            Some(self.0)
        }
        fn object(&self, _id: ObjectId) -> Option<Position> {
            None
        }
        fn autorun(&self) -> bool {
            false
        }
    }

    let root = std::env::temp_dir().join(format!("pyreal-learned-hazards-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let login = |world: &str| {
        let clock: Arc<dyn Clock> = Arc::new(FakeClock::new(WallTime {
            unix_ms: 0,
            utc_offset_secs: 0,
        }));
        super::super::Native::with(
            clock,
            Log::in_memory(),
            "Mira",
            Some(super::super::files::layout::Files::new(
                &root, world, "Mira",
            )),
        )
    };
    let (view, model, table) = (
        NoView,
        pyreal_client_model::World::new(),
        pyreal_client_model::cmd::CommandInterp::new(),
    );
    let at = At(Position::new(
        CellId(0x0007_0105),
        Frame {
            origin: Vec3::new(10.0, -40.0, 0.0),
            rotation: Quat::IDENTITY,
        },
    ));
    let hurt = [ChatMessage {
        body: "You suffer 12 damage from the liquid magma!".to_owned(),
        ..ChatMessage::default()
    }];

    let mut n = login("Thistledown");
    let frame = HookFrame::new(&view, &model, &table, 1.0, 1.0, &hurt, &[]).with_places(&at);
    n.see_hazards(&frame, &NoStore);
    let text = std::fs::read_to_string(root.join("Thistledown").join(LEARNED_HAZARDS))
        .expect("the world's file");
    assert!(text.contains("0x00070105\t10.00\t-40.00"), "{text}");

    let quiet = HookFrame::new(&view, &model, &table, 1.0, 1.0, &[], &[]).with_places(&at);
    let mut again = login("Thistledown");
    again.see_hazards(&quiet, &NoStore);
    assert_eq!(again.dun_patrol.learned.rows().len(), 1);
    let mut elsewhere = login("Leafcull");
    elsewhere.see_hazards(&quiet, &NoStore);
    assert!(elsewhere.dun_patrol.learned.rows().is_empty());
    let _ = std::fs::remove_dir_all(&root);
}

/// A listed trap casting on the character standing by it is told to Escape Hazards as a hurt of
/// nothing; the same line far from the plate, or another caster's, is not.
#[test]
fn a_listed_trap_casting_on_the_character_by_it_is_a_hurt() {
    use pyreal_automation::{Clock, FakeClock, Log, WallTime};
    use pyreal_client_contract::chat::interface::ChatMessage;
    use pyreal_client_contract::GameView;
    use pyreal_client_runtime::frame_hook::Places;
    use pyreal_primitives::{CellId, Frame, ObjectId, Position, Quat, Vec3};

    #[derive(Debug)]
    struct NoView;
    impl GameView for NoView {}
    struct At(Position);
    impl Places for At {
        fn player(&self) -> Option<Position> {
            Some(self.0)
        }
        fn object(&self, _id: ObjectId) -> Option<Position> {
            None
        }
        fn autorun(&self) -> bool {
            false
        }
    }
    let clock: Arc<dyn Clock> = Arc::new(FakeClock::new(WallTime {
        unix_ms: 0,
        utc_offset_secs: 0,
    }));
    let n = super::super::Native::with(clock, Log::in_memory(), "Mira", None);
    let (view, model, table) = (
        NoView,
        pyreal_client_model::World::new(),
        pyreal_client_model::cmd::CommandInterp::new(),
    );
    // The Tusker Holding's corridor plate at (340.05, -70.59).
    let at = |y: f32| {
        At(Position::new(
            CellId(0x5B48_0388),
            Frame::new(Vec3::new(340.0, y, 0.0), Quat::IDENTITY),
        ))
    };
    let line = |body: &str| {
        [ChatMessage {
            body: body.to_owned(),
            ..ChatMessage::default()
        }]
    };
    let cast =
        line("Tusker's Friend casts Nullify All Magic Other on you and dispels: Focus Self VI");
    let by = at(-68.6);
    let frame = HookFrame::new(&view, &model, &table, 1.0, 1.0, &cast, &[]).with_places(&by);
    let hit = n.trap_fired(&frame).expect("a hurt");
    assert_eq!((hit.amount, hit.what.as_str()), (0, "Tusker's Friend"));
    let far = at(-50.0);
    let frame = HookFrame::new(&view, &model, &table, 1.0, 1.0, &cast, &[]).with_places(&far);
    assert!(n.trap_fired(&frame).is_none(), "20 m off");
    let other = line("Tusker Guard casts Vulnerability Other on you");
    let frame = HookFrame::new(&view, &model, &table, 1.0, 1.0, &other, &[]).with_places(&by);
    assert!(n.trap_fired(&frame).is_none(), "a monster's cast");
}

// RynthAiPlugin.PatrolPortals (Tusker Cave, 2026-12-15): a portal the lap as laid keeps clear of
// already is only noted, with no new lap, which may go round the other way from where it stands.
#[test]
fn a_portal_the_lap_keeps_clear_of_already_lays_nothing_again() {
    let world = Scripted::default();
    let store = Kept::default();
    let (mut p, route) = running(&world, &store);
    // 10 m past the lap's end, its radius 3 m.
    let mut portal = PatrolPortal::new(0x7000_0006, "Portal to Town", 85.0, -80.0, 0.0);
    portal.cell = PATROL_CELL;
    world.portals.borrow_mut().push(portal);
    let dos = p.tick(&facts(&world, 1100, Some(&route)), &store);
    assert!(asks(&dos).is_empty(), "{dos:?}");
    assert!(dos.iter().any(|d| matches!(d, Do::Log(l)
        if l.contains("0x70000006 'Portal to Town' came into view; the lap keeps clear of it already"))));
    // Noted: not said again.
    let dos = p.tick(&facts(&world, 2200, Some(&route)), &store);
    assert!(dos.is_empty(), "{dos:?}");
}

fn door(id: u32, x: f64, y: f64, usable: i32) -> DoorSighting {
    DoorSighting {
        id,
        name: "Iron Door".into(),
        cell: PATROL_CELL,
        x,
        y,
        z: 0.0,
        facing: None,
        open: false,
        puzzle: false,
        usable,
    }
}

// RynthAiPlugin.PatrolDoors (2026-12-15): a door the opener gives up on (locked, no key) had the
// patrol run at it every lap until it counted as stuck for good. Its openings are closed and the
// lap laid again at once; seen open, its way is back on the lap.
#[test]
fn a_door_the_opener_gives_up_on_is_patrolled_round_and_back_on_the_lap_once_seen_open() {
    let world = Scripted::default();
    let store = Kept::default();
    let (mut p, route) = running(&world, &store);
    world
        .doors
        .borrow_mut()
        .push(door(0x7A00_0001, 65.0, -80.0, 0x20));
    assert!(asks(&p.tick(&facts(&world, 100, Some(&route)), &store)).is_empty());
    p.note_door_refused(0x7A00_0001, "is locked");
    let dos = p.tick(&facts(&world, 200, Some(&route)), &store);
    let a = asks(&dos);
    assert_eq!(a.len(), 1, "laid again at once: {dos:?}");
    assert_eq!(
        a[0].shut_doors.iter().map(|d| d.id).collect::<Vec<_>>(),
        [0x7A00_0001]
    );
    assert_eq!(
        said(&dos),
        ["DunNav-Patrol: Iron Door is locked. Patrolling round it."]
    );
    p.asked_as(60);
    let mut b = build(0x5756, Vec::new());
    b.shut_openings = BTreeSet::from([0x0124_0125_u64]);
    let dos = p.answered(60, &built(b), &facts(&world, 300, Some(&route)));
    assert!(dos
        .iter()
        .any(|d| matches!(d, Do::Log(l) if l.contains("laid again round 1 shut door(s), 1 opening(s) closed"))));
    let (route, _) = installed(&dos).expect("installed");
    assert_eq!(
        p.shut_openings(0x5756),
        BTreeSet::from([0x0124_0125_u64]),
        "the ways back on the floor map keep out of it"
    );
    assert!(
        p.shut_openings(0x0083).is_empty(),
        "only in the patrol's dungeon"
    );
    // Given up on again: nothing more.
    p.note_door_refused(0x7A00_0001, "is locked");
    assert!(asks(&p.tick(&facts(&world, 400, Some(&route)), &store)).is_empty());
    // A door of another dungeon is nothing to this one.
    world.doors.borrow_mut().push(DoorSighting {
        cell: OTHER_DUNGEON_CELL,
        ..door(0x7A00_0002, 65.0, -80.0, 0x20)
    });
    p.note_door_refused(0x7A00_0002, "is locked");
    assert!(asks(&p.tick(&facts(&world, 500, Some(&route)), &store)).is_empty());
    // Seen open: its openings back on the lap.
    world.doors.borrow_mut()[0].open = true;
    let dos = p.tick(&facts(&world, 1600, Some(&route)), &store);
    let a = asks(&dos);
    assert_eq!(a.len(), 1, "{dos:?}");
    assert!(a[0].shut_doors.is_empty());
    assert!(dos
        .iter()
        .any(|d| matches!(d, Do::Log(l) if l.contains("Iron Door 0x7A000001 is open now"))));
    p.asked_as(61);
    let dos = p.answered(
        61,
        &built(build(0x5756, Vec::new())),
        &facts(&world, 1700, Some(&route)),
    );
    let (route, _) = installed(&dos).expect("installed");
    assert!(p.shut_openings(0x5756).is_empty());
    // The route walk's own give-up (its keys and lockpicks tried) counts once.
    world.doors.borrow_mut()[0].open = false;
    p.note_doors_given_up(&BTreeSet::from([0x7A00_0001]));
    let dos = p.tick(&facts(&world, 1800, Some(&route)), &store);
    assert_eq!(
        said(&dos),
        ["DunNav-Patrol: Iron Door won't open. Patrolling round it."]
    );
    p.asked_as(62);
    let _ = p.answered(
        62,
        &built(build(0x5756, Vec::new())),
        &facts(&world, 1900, Some(&route)),
    );
    p.note_doors_given_up(&BTreeSet::from([0x7A00_0001]));
    assert!(
        p.door_refused.is_empty(),
        "the same give-up is not noted twice"
    );
    // A new landblock forgets them with the other stuck openings.
    p.forget_stuck(0x0083);
    assert!(p.shut_doors.is_empty() && p.shut_openings.is_empty());
}

// RynthAiPlugin.PatrolDoors' LeverDoorOnTheLap: a shut door no one can use (a lever opens it) is
// closed for the lap as soon as it is seen; the lap is laid again only when it comes within 2 m.
#[test]
fn a_lever_door_is_closed_for_the_lap_and_laid_round_when_the_lap_comes_by_it() {
    let world = Scripted::default();
    let store = Kept::default();
    let (mut p, route) = running(&world, &store);
    // 10 m off the lap.
    world
        .doors
        .borrow_mut()
        .push(door(0x7A00_0003, 67.0, -70.0, 0x1));
    // A door used from afar is the opener's, not this.
    world
        .doors
        .borrow_mut()
        .push(door(0x7A00_0004, 68.0, -80.0, 0x20));
    assert!(asks(&p.tick(&facts(&world, 100, Some(&route)), &store)).is_empty());
    // On the lap.
    world
        .doors
        .borrow_mut()
        .push(door(0x7A00_0005, 68.0, -80.5, 0x1));
    assert!(
        asks(&p.tick(&facts(&world, 600, Some(&route)), &store)).is_empty(),
        "looked at once a second"
    );
    let dos = p.tick(&facts(&world, 1200, Some(&route)), &store);
    let a = asks(&dos);
    assert_eq!(a.len(), 1, "{dos:?}");
    assert_eq!(
        a[0].shut_doors.iter().map(|d| d.id).collect::<Vec<_>>(),
        [0x7A00_0003, 0x7A00_0005],
        "both lever doors closed, the one off the lap too"
    );
    assert_eq!(
        said(&dos),
        ["DunNav-Patrol: a door ahead opens only from elsewhere (a lever). Patrolling round it."]
    );
}

// The lap's follow into the next dungeon is armed only while the lap runs, and a running lap
// shows its key: there is no follow waiting behind a key that shows off.
#[test]
fn the_laps_follow_is_armed_only_while_its_key_shows_on() {
    let world = Scripted::default();
    let store = Kept::default();
    let (mut p, route) = running(&world, &store);
    let f = |now, cell, on: bool, flag| Facts {
        here: Some(at(cell)),
        running: on,
        route_on: on,
        flag,
        ..facts(&world, now, Some(&route))
    };
    assert!(p.tick(&f(100, PATROL_CELL, true, true), &store).is_empty());
    // Out on the landscape with the lap running: the key is shown on.
    let dos = p.tick(&f(200, OUTDOOR_CELL, true, false), &store);
    assert!(dos.contains(&Do::Flag(true)), "{dos:?}");
    // Stopped out there (the key off, Stop All): nothing is shown or asked, and the follow is
    // forgotten, so the next dungeon is not followed into.
    let dos = p.tick(&f(300, OUTDOOR_CELL, false, false), &store);
    assert!(dos.is_empty(), "{dos:?}");
    let dos = p.tick(&f(400, OTHER_DUNGEON_CELL, false, false), &store);
    assert!(dos.is_empty(), "{dos:?}");
    let dos = p.tick(&f(500, OTHER_DUNGEON_CELL, true, false), &store);
    assert!(asks(&dos).is_empty(), "not followed: {dos:?}");
    assert!(
        said(&dos)
            .iter()
            .any(|l| l.contains("Press Patrol to patrol here")),
        "{dos:?}"
    );
}

/// In a Thread on DreamWeave a lap running is stood down with the line, once, and the Patrol key
/// lays none.
#[test]
fn where_the_patrol_is_off_one_running_is_stood_down_and_none_starts() {
    let world = Scripted::default();
    let store = Kept::default();
    let (mut p, route) = running(&world, &store);
    p.patrol_off = true;
    let dos = p.tick(&facts(&world, 100, Some(&route)), &store);
    assert_eq!(said(&dos), vec![PATROL_OFF_MESSAGE.to_owned()]);
    assert!(dos.contains(&Do::Clear(Arc::clone(&route))) && dos.contains(&Do::Flag(false)));
    assert!(!p.is_active());
    assert!(p.tick(&facts(&world, 200, None), &store).is_empty(), "once");
    p.want_start();
    let dos = p.tick(&facts(&world, 300, None), &store);
    assert_eq!(said(&dos), vec![PATROL_OFF_MESSAGE.to_owned()]);
    assert!(asks(&dos).is_empty() && dos.contains(&Do::Flag(false)));
    assert!(!p.is_active() && !p.is_starting());
}

#[test]
fn a_doors_way_through_is_level_and_turns_with_it() {
    use pyreal_primitives::{frame::set_heading, Frame, Quat, Vec3};
    let mut at = Frame::new(Vec3::new(0.0, 0.0, 0.0), Quat::IDENTITY);
    let near = |a: Option<(f64, f64)>, b: (f64, f64)| {
        a.is_some_and(|a| (a.0 - b.0).abs() < 1e-3 && (a.1 - b.1).abs() < 1e-3)
    };
    assert!(near(super::way_through(&at), (0.0, 1.0)));
    set_heading(&mut at, 90.0);
    assert!(near(super::way_through(&at), (1.0, 0.0)));
}
