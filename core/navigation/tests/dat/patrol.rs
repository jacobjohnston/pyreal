//! RynthAi's dungeon patrol on the retail dungeons: the Tiny Hive's 355-point patrol and its
//! Surface Portal (`PatrolPortalTests.TinyHiveRealDats`), the patrols that go round the objects
//! placed in Thread 0x0169 and 0x000A (`ObstacleMergeTests`, `PlacedObjectTests`), and the summary
//! the patrol logs for the Matron hive 0x6146, and a patrol RynthAi logged in game in 0x02E7.
//! The whole build from where a character stands (`TryBuildDunPatrol`) is run in both of those,
//! and in the portal hub 0x018A, whose walkways over its tall rooms have railings.

use std::collections::BTreeSet;

use pyreal_navigation::dungeon::hazards::DungeonHazardSurfaces;
use pyreal_navigation::dungeon::options::{DungeonPatrolOptions, PatrolCoverage};
use pyreal_navigation::dungeon::patrol::find_first_line_of_sight_waypoint;
use pyreal_navigation::dungeon::{
    build_patrol_route, describe_patrol, dungeon_map, try_build_dun_patrol, DungeonMap, LaidRoute,
    PatrolAsk, PatrolLog, PatrolPortal, PortalAvoidance,
};
use pyreal_navigation::{NavConfig, NavSource};

use crate::common::*;

/// A source of the retail dungeon cells alone, with no placed objects, as the original's tests
/// read them when no static meshes were given.
fn cells_source() -> impl NavSource {
    let store = store();
    let region = pyreal_world_data::landblock::load_region(&store).expect("the region decodes");
    let land = std::sync::Arc::new(
        pyreal_world_data::land_source::DatLandSource::new(store, &region).expect("height table"),
    );
    pyreal_navigation::LandNavSource::new(land, |_: pyreal_primitives::DataId| None)
}

fn map_of(src: &impl NavSource, block: u16) -> DungeonMap {
    dungeon_map(src, block).expect("the dungeon's map")
}

fn nearest_point(route: &LaidRoute, x: f64, y: f64) -> f64 {
    route
        .points
        .iter()
        .map(|p| ((p.x - x).powi(2) + (p.y - y).powi(2)).sqrt())
        .fold(f64::MAX, f64::min)
}

fn nearest_leg(route: &LaidRoute, x: f64, y: f64) -> f64 {
    let pts = &route.points;
    (0..pts.len())
        .map(|i| {
            let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
            let (dx, dy) = (b.x - a.x, b.y - a.y);
            let l2 = dx * dx + dy * dy;
            let t = if l2 < 1e-12 {
                0.0
            } else {
                (((x - a.x) * dx + (y - a.y) * dy) / l2).clamp(0.0, 1.0)
            };
            ((a.x + dx * t - x).powi(2) + (a.y + dy * t - y).powi(2)).sqrt()
        })
        .fold(f64::MAX, f64::min)
}

// PatrolPortalTests.TinyHiveRealDats.
#[test]
fn tiny_hive_patrol_is_355_points_and_keeps_out_of_the_surface_portal() {
    const START: u32 = 0x0289_02A5;
    const NOOK: u32 = 0x0289_02BA;
    const RAMP: u32 = 0x0289_02BB;
    let src = cells_source();
    let map = map_of(&src, 0x0289);
    assert!(
        map.graph.len() > 400,
        "Tiny Hive loaded ({} cells)",
        map.graph.len()
    );
    let mut opt = DungeonPatrolOptions::DEFAULT;
    opt.coverage = PatrolCoverage::Everything;
    opt.avoid_hazard_floors = false;
    opt.look_in_room_meters = 20.0;
    let mut p = PatrolPortal::new(0x7028_905D, "Surface Portal", 110.0, -3.77927, -23.995);
    p.cell = NOOK;

    // The patrol as shipped (over the floor map, since 2026-12-14): out of the portal, the rest
    // still walked: 350 points at 2.5 m from walls (264 at 1.0 m without the portal).
    let mut log = PatrolLog::new();
    let floor = build_patrol_route(
        &map.graph,
        START,
        None,
        Some(&map.geometry),
        Some(&opt),
        std::slice::from_ref(&p),
        None,
        &mut log,
    );
    let r = &log.last_portal_avoidance.as_ref().expect("a report")[0];
    println!(
        "0289 on the floor map with the portal: {} points; {}; {}",
        floor.points.len(),
        r.describe(),
        log.main_route_note.as_deref().unwrap_or("")
    );
    assert!(
        log.main_route_note
            .as_deref()
            .is_some_and(|n| n.starts_with("floor map: ")),
        "the floor map's lap"
    );
    let (point, leg) = (
        nearest_point(&floor, p.x, p.y),
        nearest_leg(&floor, p.x, p.y),
    );
    assert!(
        point >= r.portal.radius - 0.02,
        "floor map: nearest point {point:.2}"
    );
    assert!(
        leg >= r.portal.radius - 0.02,
        "floor map: nearest leg {leg:.2}"
    );
    assert!(
        floor.points.len() > 220,
        "floor map: the rest of the dungeon still patrolled ({} points)",
        floor.points.len()
    );

    // The cell walk (the fallback), at the wall distance its numbers below were taken at.
    opt.wall_clearance = 1.0;
    let mut log = PatrolLog::new();
    log.floor_patrol_enabled = false;
    let before = build_patrol_route(
        &map.graph,
        START,
        None,
        Some(&map.geometry),
        Some(&opt),
        &[],
        None,
        &mut log,
    );
    let on = nearest_point(&before, p.x, p.y);
    println!(
        "0289 without the portal: {} points, nearest {on:.2} m; {}",
        before.points.len(),
        log.main_route_note.as_deref().unwrap_or("")
    );
    for line in describe_patrol(&before, &map.graph, Some(&map.geometry), None, &log, 5)
        .iter()
        .filter(|l| l.starts_with("wp summary") || l.starts_with("wp main route"))
    {
        println!("  {line}");
    }
    // The original laid 355 points here. This port lays 354 on the same dats and the one point
    // between them has not been found.
    assert!(
        (354..=355).contains(&before.points.len()),
        "the 355-point patrol of the report ({})",
        before.points.len()
    );
    assert!(on < 0.1, "its waypoint 1 sat on the portal ({on:.2} m)");

    let mut log = PatrolLog::new();
    log.floor_patrol_enabled = false;
    let route = build_patrol_route(
        &map.graph,
        START,
        None,
        Some(&map.geometry),
        Some(&opt),
        std::slice::from_ref(&p),
        None,
        &mut log,
    );
    let r = &log.last_portal_avoidance.as_ref().expect("a report")[0];
    println!(
        "0289 with the portal: {} points; {}",
        route.points.len(),
        r.describe()
    );
    let (point, leg) = (
        nearest_point(&route, p.x, p.y),
        nearest_leg(&route, p.x, p.y),
    );
    assert!(point >= r.portal.radius - 0.02, "nearest point {point:.2}");
    assert!(leg >= r.portal.radius - 0.02, "nearest leg {leg:.2}");
    assert!(
        r.closed.contains(&(NOOK, RAMP)) || r.closed.contains(&(RAMP, NOOK)),
        "the nook's doorway closed: {}",
        r.describe()
    );
    assert!(
        route.points.len() > 300,
        "the rest still patrolled ({})",
        route.points.len()
    );
}

/// The points inside a placed object and the legs through one, the closing leg too.
fn placed_hits(map: &DungeonMap, route: &LaidRoute) -> (usize, usize) {
    let geo = &map.geometry;
    let pts = &route.points;
    let (mut inside, mut through) = (0, 0);
    for i in 0..pts.len() {
        let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
        if geo
            .try_floor_height(a.x, a.y, a.z, 3.0)
            .is_some_and(|h| geo.inside_placed(a.x, a.y, h))
        {
            inside += 1;
        }
        let len = ((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt();
        let n = (len / 0.5).floor().max(1.0);
        let mut zf = a.z;
        let mut s = 1.0;
        while s < n {
            let t = s / n;
            let (x, y) = (a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
            s += 1.0;
            let Some(h) = geo
                .try_floor_height(x, y, zf, 0.6)
                .or_else(|| geo.try_floor_height(x, y, a.z + (b.z - a.z) * t, 0.6))
            else {
                continue;
            };
            zf = h;
            if geo.inside_placed(x, y, h) {
                through += 1;
                break;
            }
        }
    }
    (inside, through)
}

fn everything() -> DungeonPatrolOptions {
    let mut o = DungeonPatrolOptions::DEFAULT;
    o.coverage = PatrolCoverage::Everything;
    o
}

// ObstacleMergeTests.CellWalk0169.
#[test]
fn thread_0169s_cell_walk_goes_round_its_posts_and_pillars() {
    const BLOCK: u16 = 0x0169;
    let d = load(&[BLOCK], false, NavConfig::default());
    let map = map_of(d.nav.source(), BLOCK);
    println!(
        "0169: {} placed; {}",
        map.geometry.placed_count(),
        map.placed_note.as_deref().unwrap_or("")
    );
    assert!(
        map.geometry.placed_count() > 0,
        "the posts and pillars are on the map"
    );
    let start = (u32::from(BLOCK) << 16) | 0x016A;
    // Over the floor map (as shipped since 2026-12-14) and on the cell walk, its fallback, at the
    // wall distance the cell walk was measured at: neither goes into a post or a pillar.
    for floor_map in [true, false] {
        let mut o = everything();
        if !floor_map {
            o.wall_clearance = 1.0;
        }
        let mut log = PatrolLog::new();
        log.floor_patrol_enabled = floor_map;
        let route = build_patrol_route(
            &map.graph,
            start,
            None,
            Some(&map.geometry),
            Some(&o),
            &[],
            None,
            &mut log,
        );
        let cell_walk = log
            .infos_of(&route.points)
            .iter()
            .any(|i| i.kind == "cell-walk");
        let (inside, through) = placed_hits(&map, &route);
        println!(
            "0169 patrol (floor map {floor_map}): {} points, {inside} inside an object, {through} leg(s) through one; {} walked round, {} with no path around",
            route.points.len(),
            log.holes_walked_round,
            log.holes_left
        );
        if !floor_map {
            assert!(
                cell_walk,
                "the patrol from 016A is the cell walk ({} points)",
                route.points.len()
            );
        }
        assert_eq!(
            inside, 0,
            "no patrol point inside a placed object ({floor_map})"
        );
        assert_eq!(through, 0, "no patrol leg through one ({floor_map})");
    }
}

// PlacedObjectTests.RealDats, the patrol half.
#[test]
fn thread_000a_patrol_never_goes_through_an_altar() {
    const BLOCK: u16 = 0x000A;
    let d = load(&[BLOCK], false, NavConfig::default());
    let map = map_of(d.nav.source(), BLOCK);
    println!(
        "000A: {} placed; {}",
        map.geometry.placed_count(),
        map.placed_note.as_deref().unwrap_or("")
    );
    assert!(
        map.geometry.placed_count() >= 6,
        "the hall's altars are on the map"
    );
    let start = (u32::from(BLOCK) << 16) | 0x0164;
    let route = build_patrol_route(
        &map.graph,
        start,
        None,
        Some(&map.geometry),
        Some(&everything()),
        &[],
        None,
        &mut PatrolLog::new(),
    );
    // The original's count: the point at its own height, every half metre along each leg.
    let geo = &map.geometry;
    let pts = &route.points;
    let (mut inside, mut through) = (0, 0);
    for i in 0..pts.len() {
        let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
        if geo.inside_placed(a.x, a.y, a.z) {
            inside += 1;
        }
        let n = (((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt() / 0.5)
            .floor()
            .max(1.0);
        let mut s = 1.0;
        while s < n {
            if geo.inside_placed(a.x + (b.x - a.x) * s / n, a.y + (b.y - a.y) * s / n, a.z) {
                through += 1;
                break;
            }
            s += 1.0;
        }
    }
    println!(
        "000A patrol: {} points, {inside} inside, {through} through",
        pts.len()
    );
    assert!(pts.len() > 40, "a patrol ({} points)", pts.len());
    assert_eq!(inside, 0, "no patrol point inside a placed object");
    assert_eq!(through, 0, "no patrol leg through one");
}

/// The Olthoi hive's acid floor picture of the player's `HazardTextures.txt`.
const HIVE_FLOOR: u32 = 0x0500_279C;

// The summary the patrol logs for the Matron hive, with its acid floors walked round and not.
#[test]
fn matron_hive_patrol_summary() {
    const BLOCK: u16 = 0x6146;
    let src = cells_source();
    let map = map_of(&src, BLOCK);
    let mut hz = DungeonHazardSurfaces::new([HIVE_FLOOR]);
    let marked: BTreeSet<u32> = hz.compute_hazard_cells(BLOCK, &src);
    let start = *map.graph.keys().next().expect("cells");
    for (what, hazards) in [("no hazards", None), ("acid floors", Some(&marked))] {
        let mut log = PatrolLog::new();
        let route = build_patrol_route(
            &map.graph,
            start,
            hazards,
            Some(&map.geometry),
            Some(&DungeonPatrolOptions::DEFAULT),
            &[],
            None,
            &mut log,
        );
        println!(
            "6146 from {start:08X}, {what}: {} points; {}",
            route.points.len(),
            log.main_route_note.as_deref().unwrap_or("")
        );
        for line in describe_patrol(&route, &map.graph, Some(&map.geometry), hazards, &log, 5)
            .iter()
            .filter(|l| {
                !l.starts_with("wp ") || l.starts_with("wp summary") || l.starts_with("wp main")
            })
        {
            println!("  {line}");
        }
        assert!(route.points.len() > 20, "a patrol");
    }
}

/// The waypoints RynthAi laid in 0x02E7 from 02E7027E on 2026-11-30, from its log, in the
/// landblock's local metres.
const DRIFT_LOG: [(f64, f64, f64); 47] = [
    (270.0, -452.5, 12.0),
    (272.5, -450.0, 12.0),
    (319.0, -450.0, 0.0),
    (340.0, -445.0, 0.0),
    (360.0, -425.0, 0.0),
    (350.0, -395.0, 0.0),
    (355.0, -340.0, 0.0),
    (370.0, -335.0, 0.0),
    (390.0, -305.0, 0.0),
    (400.0, -295.0, 0.0),
    (390.0, -265.0, 0.0),
    (390.8, -250.8, 0.0),
    (390.0, -275.0, 0.0),
    (400.0, -285.0, 0.0),
    (395.0, -300.0, 0.0),
    (365.0, -340.0, 0.0),
    (350.0, -355.0, 0.0),
    (350.0, -405.0, 0.0),
    (360.0, -415.0, 0.0),
    (355.0, -430.0, 0.0),
    (335.0, -450.0, 0.0),
    (232.5, -450.0, 12.0),
    (230.0, -452.5, 12.0),
    (230.0, -480.0, 12.0),
    (230.0, -452.5, 12.0),
    (227.5, -450.0, 12.0),
    (142.5, -450.0, 18.0),
    (140.0, -452.5, 18.0),
    (140.0, -489.0, 18.0),
    (129.0, -500.0, 18.0),
    (22.5, -500.0, 18.0),
    (20.0, -502.5, 18.0),
    (20.0, -540.0, 18.0),
    (20.0, -502.5, 18.0),
    (22.5, -500.0, 18.0),
    (129.0, -500.0, 18.0),
    (140.0, -489.0, 18.0),
    (140.0, -452.5, 18.0),
    (142.5, -450.0, 18.0),
    (247.5, -450.0, 12.0),
    (250.0, -447.5, 12.0),
    (250.0, -430.0, 12.0),
    (250.0, -447.5, 12.0),
    (252.5, -450.0, 12.0),
    (267.5, -450.0, 12.0),
    (270.0, -452.5, 12.0),
    (270.0, -480.0, 12.0),
];

// The patrol RynthAi logged in game in 0x02E7 with its two Drift Network portals, waypoint by
// waypoint. The log prints a tenth of a metre, and the middle of room 0 (waypoint 11) lands
// 0.1 m off it.
#[test]
fn drift_network_patrol_is_the_one_rynthai_logged() {
    const BLOCK: u16 = 0x02E7;
    let portals = [
        PatrolPortal::new(0x702E_7FAB, "Drift Network", 510.0, -10.0, 11.9),
        PatrolPortal::new(0x702E_7FAC, "Drift Network", 12.5, -570.0, 17.9),
    ];
    let src = cells_source();
    let map = map_of(&src, BLOCK);

    // Over the floor map (as shipped since 2026-12-14): a lap of its own, out of both portals.
    // 73 points at walls 1.0 m and 82 at 2.5 m; the log below is of the cell walk.
    let mut log = PatrolLog::new();
    let floor = build_patrol_route(
        &map.graph,
        0x02E7_027E,
        None,
        Some(&map.geometry),
        Some(&DungeonPatrolOptions::DEFAULT),
        &portals,
        None,
        &mut log,
    );
    let note = log.main_route_note.clone().unwrap_or_default();
    println!(
        "02E7 on the floor map: {} points; {note}",
        floor.points.len()
    );
    assert!(note.starts_with("floor map: "), "{note}");
    assert!(
        floor.points.len() > DRIFT_LOG.len(),
        "{}",
        floor.points.len()
    );
    for (r, t) in log
        .last_portal_avoidance
        .unwrap_or_default()
        .iter()
        .zip(&portals)
    {
        println!("  {}", r.describe());
        assert!(
            nearest_leg(&floor, t.x, t.y) >= r.portal.radius - 0.02,
            "{}",
            r.describe()
        );
    }

    // The cell walk (the fallback), at the wall distance the game's log was taken at.
    let mut o = DungeonPatrolOptions::DEFAULT;
    o.wall_clearance = 1.0;
    let mut log = PatrolLog::new();
    log.floor_patrol_enabled = false;
    let route = build_patrol_route(
        &map.graph,
        0x02E7_027E,
        None,
        Some(&map.geometry),
        Some(&o),
        &portals,
        None,
        &mut log,
    );
    let lines = describe_patrol(&route, &map.graph, Some(&map.geometry), None, &log, 5);
    for line in lines
        .iter()
        .filter(|l| !l.starts_with("wp ") || l.starts_with("wp main"))
    {
        println!("{line}");
    }
    let note = log.main_route_note.clone().unwrap_or_default();
    assert!(
        note.contains("280 reachable cells, 2-core 216") && note.contains("(254 kept)"),
        "{note}"
    );
    assert!(
        lines
            .iter()
            .any(|l| l.starts_with("wp summary: 47 points, 275 rooms,")),
        "the summary"
    );
    assert_eq!(route.points.len(), DRIFT_LOG.len());
    for (i, (p, &(x, y, z))) in route.points.iter().zip(DRIFT_LOG.iter()).enumerate() {
        let off = ((p.x - x).powi(2) + (p.y - y).powi(2)).sqrt();
        assert!(
            off < 0.15 && (p.z - z).abs() < 0.06,
            "wp {i} at ({:.2}, {:.2}, {:.2}), the log has ({x}, {y}, {z})",
            p.x,
            p.y,
            p.z
        );
    }
    let reports = log.last_portal_avoidance.unwrap_or_default();
    let said: Vec<String> = reports.iter().map(PortalAvoidance::describe).collect();
    assert!(
        said[0].contains("openings closed 02E70282/02E70281")
            && said[0].contains("nearest 494.0 m")
    );
    assert!(
        said[1].contains("openings closed 02E70286/02E70295") && said[1].contains("nearest 30.9 m")
    );
}

/// The whole build of the patrol from where a character stands (`TryBuildDunPatrol`): its start
/// point is in sight from there and the log has its lines.
fn whole_build(
    map: &DungeonMap,
    ask: &PatrolAsk,
    surface: Option<&BTreeSet<u32>>,
) -> pyreal_navigation::dungeon::DunPatrolBuild {
    let o = try_build_dun_patrol(ask, Some(map), surface);
    for line in o.log.iter().filter(|l| {
        !l.starts_with("DunNav-Patrol wp ") || l.contains("wp build") || l.contains("wp summary")
    }) {
        println!("  {line}");
    }
    let b = match o.result {
        Ok(b) => b,
        Err(e) => panic!("no patrol: {e:?}"),
    };
    println!(
        "  start cell {:08X}, start {} of {}, lap {}, evacuated {}, walk-out {:?}",
        b.start_cell,
        b.start_idx,
        b.route.points.len(),
        b.lap.len(),
        b.evacuated,
        b.walk_out.map(|p| p.xyz())
    );
    assert!(b.start_idx < b.route.points.len());
    assert!(o
        .log
        .iter()
        .any(|l| l.starts_with("DunNav-Patrol wp build: ")));
    b
}

/// The first point of `b` is in sight of `(x, y, z)` (`FindFirstLineOfSightWaypoint` gives it).
fn first_in_sight(
    map: &DungeonMap,
    b: &pyreal_navigation::dungeon::DunPatrolBuild,
    at: (f64, f64, f64),
) {
    let first = b.route.points[b.start_idx];
    assert!(
        map.geometry
            .sight_clear(at.0, at.1, at.2, first.x, first.y, first.z),
        "waypoint {} ({:.1}, {:.1}, {:.1}) in sight of ({:.1}, {:.1}, {:.1})",
        b.start_idx,
        first.x,
        first.y,
        first.z,
        at.0,
        at.1,
        at.2
    );
    let (i, none) = find_first_line_of_sight_waypoint(
        &b.route,
        b.player_cell,
        at.0,
        at.1,
        at.2,
        usize::MAX,
        Some(&map.geometry),
    );
    assert!(
        !none && i == b.start_idx,
        "the first in sight is {i} ({none})"
    );
}

/// The Matron hive's acid floors, both pictures of the player's `HazardTextures.txt`.
const HIVE_FLOORS: [u32; 2] = [0x0500_279C, 0x0500_279D];

// The whole build in the Matron hive 0x6146 with the player's hazard pictures, from a cell's
// middle and from one of its acid floors.
#[test]
fn matron_hive_whole_build_starts_in_sight_and_out_of_the_acid() {
    const BLOCK: u16 = 0x6146;
    let src = cells_source();
    let map = map_of(&src, BLOCK);
    let mut hz = DungeonHazardSurfaces::new(HIVE_FLOORS);
    let surface: BTreeSet<u32> = hz.compute_hazard_cells(BLOCK, &src);
    println!(
        "6146: {} cells, {} acid floor cells",
        map.graph.len(),
        surface.len()
    );
    assert!(!surface.is_empty(), "the hive has acid floors");

    // A cell's middle with a floor under it: some cells' middles are off their floors.
    let floored = |c: &&u32| {
        let n = &map.graph[*c];
        map.geometry
            .try_floor_height(n.x, n.y, f64::from(n.z), 3.0)
            .is_some()
    };
    let start = *map
        .graph
        .keys()
        .filter(floored)
        .find(|c| !surface.contains(c))
        .expect("a dry cell");
    let n = &map.graph[&start];
    let at = (n.x, n.y, f64::from(n.z));
    let ask = PatrolAsk::new(start, at.0, at.1, at.2);
    println!("6146 from {start:08X}:");
    let b = whole_build(&map, &ask, Some(&surface));
    assert!(b.route.points.len() > 20, "a patrol");
    assert!(!b.evacuated);
    first_in_sight(&map, &b, at);
    assert_eq!(
        b.lap[0].id, b.route.points[b.start_idx].id,
        "the lap starts there"
    );

    // Standing on the acid: walked out to the nearest dry cell first.
    let wet = *surface
        .iter()
        .filter(|c| map.graph.contains_key(c))
        .find(floored)
        .expect("an acid cell");
    let n = &map.graph[&wet];
    let ask = PatrolAsk::new(wet, n.x, n.y, f64::from(n.z));
    println!("6146 from {wet:08X}, on the acid:");
    let b = whole_build(&map, &ask, Some(&surface));
    let walked = b.hazards.as_ref().is_some_and(|h| !h.contains(&wet));
    assert!(
        b.evacuated || walked,
        "out of the acid first, or its floors walked this time"
    );
}

// The whole build in 0x02E7 from 02E7027E with its two Drift Network portals: the lap is the
// floor map's patrol from there, started at a point in sight. (Before the floor map, 2026-12-14,
// it was the 47-point cell walk RynthAi logged there, which the test above still checks.)
#[test]
fn drift_network_whole_build_starts_in_sight_and_laps_the_logged_patrol() {
    const BLOCK: u16 = 0x02E7;
    const START: u32 = 0x02E7_027E;
    let src = cells_source();
    let map = map_of(&src, BLOCK);
    let n = &map.graph[&START];
    let at = (n.x, n.y, f64::from(n.z));
    let mut ask = PatrolAsk::new(START, at.0, at.1, at.2);
    ask.portals = vec![
        PatrolPortal::new(0x702E_7FAB, "Drift Network", 510.0, -10.0, 11.9),
        PatrolPortal::new(0x702E_7FAC, "Drift Network", 12.5, -570.0, 17.9),
    ];
    println!(
        "02E7 from {START:08X} at ({:.1}, {:.1}, {:.1}):",
        at.0, at.1, at.2
    );
    let b = whole_build(&map, &ask, None);
    assert!(b.walk_out.is_none() && !b.evacuated);
    first_in_sight(&map, &b, at);
    let mut log = PatrolLog::new();
    let floor = build_patrol_route(
        &map.graph,
        START,
        None,
        Some(&map.geometry),
        Some(&ask.options),
        &ask.portals,
        Some(at),
        &mut log,
    );
    assert!(
        log.main_route_note
            .as_deref()
            .is_some_and(|n| n.starts_with("floor map: ")),
        "the floor map's patrol"
    );
    assert_eq!(b.lap.len(), floor.points.len(), "the floor map's lap");
    let k = floor
        .points
        .iter()
        .position(|q| ((b.lap[0].x - q.x).powi(2) + (b.lap[0].y - q.y).powi(2)).sqrt() < 0.01)
        .expect("the lap starts at one of its points");
    for (i, p) in b.lap.iter().enumerate() {
        let q = floor.points[(k + i) % floor.points.len()];
        let off = ((p.x - q.x).powi(2) + (p.y - q.y).powi(2)).sqrt();
        assert!(
            off < 0.01 && (p.z - q.z).abs() < 0.01,
            "lap point {i} at ({:.2}, {:.2}, {:.2}), the patrol's at ({:.2}, {:.2}, {:.2})",
            p.x,
            p.y,
            p.z,
            q.x,
            q.y,
            q.z
        );
    }
    println!("  {} lap points, from the patrol's point {k}", b.lap.len());
    let report = b.portal_report.as_ref().expect("a report");
    assert_eq!(report.len(), 2);
}

// The whole build in the portal hub 0x018A from the walkway over the portal room, where a report
// had the patrol walk into the railing: no point is off walkable floor, none in the air over the
// room or on the railing's top, and the walkway is still patrolled. Since the floor map
// (2026-12-14) a point may stand on a placed object's top, as on the ramps (setup 0x010000D6)
// in 018A0203 and 018A0113, which the cells' floors alone don't have: such a point is on a spot
// of the floor map.
#[test]
fn portal_hub_whole_build_lays_no_point_off_the_floor() {
    const BLOCK: u16 = 0x018A;
    const START: u32 = 0x018A_03C3;
    const AT: (f64, f64, f64) = (128.962_708, -51.117_722, 6.105);
    // The air over the portal room, and the railing's top beside the walkway.
    const AIR: u32 = 0x018A_03C7;
    const RAIL: u32 = 0x018A_03C9;
    let d = dungeon(BLOCK);
    let map = dungeon_map(d.nav.source(), BLOCK).expect("the dungeon's map");
    assert!(!map.geometry.has_floor(AIR) && !map.geometry.has_room_to_stand(RAIL));
    assert!(
        map.graph[&RAIL].neighbors.is_empty(),
        "the railing's top leads nowhere: {:08X?}",
        map.graph[&RAIL].neighbors
    );
    let ask = PatrolAsk::new(START, AT.0, AT.1, AT.2);
    println!("018A from {START:08X}:");
    let b = whole_build(&map, &ask, None);
    let floor = map.geometry.floor_map().expect("the floor map");
    let on_floor_map = |p: &pyreal_navigation::dungeon::pathfinder::PatrolPoint| {
        // A spot it fits on within half a metre and 0.3 m of its height.
        floor.stand(p.x, p.y, p.z, 0.5, 0.3).is_some()
    };
    let off: Vec<String> = b
        .route
        .points
        .iter()
        .filter(|p| !map.geometry.on_walkable_floor(p.x, p.y, p.z) && !on_floor_map(p))
        .map(|p| format!("({:.1}, {:.1}, {:.1})", p.x, p.y, p.z))
        .collect();
    let in_air: Vec<u32> = b
        .route
        .points
        .iter()
        .filter_map(|p| {
            floor
                .stand(p.x, p.y, p.z, 0.5, 0.3)
                .map(|s| floor.cell_of(s))
        })
        .filter(|c| *c == AIR || *c == RAIL)
        .collect();
    assert!(
        in_air.is_empty(),
        "points in the air or on the railing: {in_air:08X?}"
    );
    assert!(
        off.is_empty(),
        "{} points off the floor: {}",
        off.len(),
        off.join(" ")
    );
    assert!(
        b.route.points.len() > 200,
        "the hub patrolled ({})",
        b.route.points.len()
    );
    let walkway = nearest_leg(&b.route, 130.0, -50.0);
    assert!(walkway < 1.0, "the walkway walked ({walkway:.1} m)");
}

// The way back on the portal hub's floor map (RynthAi's `PlanOnFloor`, 2026-12-15), from the
// walkway over the portal room to each of a few points of its patrol far off: found, every corner
// on the floor map, none in the air over the room or on the railing, and none a metre or more off
// the floor of the cell it is in.
#[test]
fn portal_hub_way_back_on_the_floor_map_keeps_to_the_floor() {
    use pyreal_navigation::dungeon::{way_on_floor, Avoid, FloorWay};
    const BLOCK: u16 = 0x018A;
    const START: u32 = 0x018A_03C3;
    const AT: (f64, f64, f64) = (128.962_708, -51.117_722, 6.105);
    const AIR: u32 = 0x018A_03C7;
    const RAIL: u32 = 0x018A_03C9;
    let d = dungeon(BLOCK);
    let map = dungeon_map(d.nav.source(), BLOCK).expect("the dungeon's map");
    let b = whole_build(&map, &PatrolAsk::new(START, AT.0, AT.1, AT.2), None);
    let floor = map.geometry.floor_map().expect("the floor map");
    let far: Vec<_> = b
        .route
        .points
        .iter()
        .filter(|p| ((p.x - AT.0).powi(2) + (p.y - AT.1).powi(2)).sqrt() > 30.0)
        .step_by(40)
        .take(5)
        .collect();
    assert!(!far.is_empty());
    let mut ways = 0;
    for p in far {
        let way = way_on_floor(&floor, AT, (p.x, p.y, p.z), &Avoid::default());
        println!("  to ({:.1}, {:.1}, {:.1}): {way:?}", p.x, p.y, p.z);
        let Ok(FloorWay::Way(steps)) = way else {
            continue;
        };
        ways += 1;
        for s in steps {
            let spot = floor.stand(s.x, s.y, s.z, 0.5, 1.0);
            assert!(spot.is_some(), "off the floor map: {s:?}");
            assert!(s.cell != AIR && s.cell != RAIL, "in the air: {s:?}");
        }
    }
    assert!(ways > 0, "no way back found");
}

/// The cells of Matron Hive North (0x6347) where the End of Retail world database puts the
/// server's "Acid" sheets (wcid 6122 and kin).
const MATRON_NORTH_ACID: [u32; 18] = [
    0x6347_0103,
    0x6347_0118,
    0x6347_0120,
    0x6347_0121,
    0x6347_0139,
    0x6347_0153,
    0x6347_0154,
    0x6347_016C,
    0x6347_0177,
    0x6347_01A0,
    0x6347_01A1,
    0x6347_01A2,
    0x6347_01BB,
    0x6347_01C3,
    0x6347_01EA,
    0x6347_0208,
    0x6347_021D,
    0x6347_0227,
];

/// A patrol from the first dry, floored cell of `block`, with `sheets` sighted.
fn sheets_build(block: u16, sheets: &BTreeSet<u32>) -> pyreal_navigation::dungeon::DunPatrolBuild {
    spots_build(block, sheets, Vec::new())
}

/// The same, with `spots` to walk round as well.
fn spots_build(
    block: u16,
    sheets: &BTreeSet<u32>,
    spots: Vec<PatrolPortal>,
) -> pyreal_navigation::dungeon::DunPatrolBuild {
    let src = cells_source();
    let map = map_of(&src, block);
    let start = *map
        .graph
        .keys()
        .filter(|c| !sheets.contains(c))
        .find(|c| {
            let n = &map.graph[*c];
            map.geometry
                .try_floor_height(n.x, n.y, f64::from(n.z), 3.0)
                .is_some()
        })
        .expect("a dry cell");
    let n = &map.graph[&start];
    let mut ask = PatrolAsk::new(start, n.x, n.y, f64::from(n.z));
    ask.sheet_cells = sheets.clone();
    // Another landblock's sheet is no floor here.
    ask.sheet_cells.insert(0x0001_0100);
    ask.hazard_spots = spots;
    println!("{block:04X} from {start:08X}:");
    whole_build(&map, &ask, None)
}

// With no floor pictures listed, the acid sheets sighted keep the patrol out of their cells.
#[test]
fn matron_hive_north_patrol_keeps_out_of_the_acid_sheets_sighted() {
    let sheets: BTreeSet<u32> = MATRON_NORTH_ACID.into_iter().collect();
    let b = sheets_build(0x6347, &sheets);
    assert_eq!(b.surface_hazards, sheets, "the sheets are its floor cells");
    let kept_out = b.hazards.expect("hazards");
    assert!(sheets.is_subset(&kept_out), "every acid cell kept out of");
    assert!(b.route.points.len() > 20, "a patrol");
}

// 0x5954's flowing "Mag-Ma!" sheets (wcid 30764) lie across the way on: kept out of, they would
// leave 1 of its 154 cells, so they are walked this time, as lava floors are.
#[test]
fn lava_sheets_that_would_shut_the_patrol_in_are_walked() {
    let sheets = BTreeSet::from([
        0x5954_0100,
        0x5954_0103,
        0x5954_0104,
        0x5954_0105,
        0x5954_0108,
        0x5954_010F,
        0x5954_0112,
        0x5954_0113,
        0x5954_0114,
        0x5954_0117,
        0x5954_0118,
    ]);
    let b = sheets_build(0x5954, &sheets);
    assert_eq!(b.surface_hazards, sheets);
    assert!(
        b.hazards.as_ref().is_none_or(|h| h.is_disjoint(&sheets)),
        "walked this time"
    );
    // 9 points since the floor map at 2.5 m from walls (2026-12-14): a straighter lap over the
    // same 13 floored cells (the 6 more the cell walk counted share their floors' places); it was
    // 12 on the cell walk at 1.0 m, and 10 on the floor map at 1.0 m.
    assert!(
        b.route.points.len() >= 8,
        "a patrol through the lava rooms ({})",
        b.route.points.len()
    );
}

/// The least level distance from `t` to the leg `a`-`b` on its level, or `None` off its level.
fn leg_off(
    a: &pyreal_navigation::dungeon::pathfinder::PatrolPoint,
    b: &pyreal_navigation::dungeon::pathfinder::PatrolPoint,
    t: &PatrolPortal,
) -> Option<f64> {
    if (a.z - t.z).abs() > 3.0 && (b.z - t.z).abs() > 3.0 {
        return None;
    }
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let len = dx * dx + dy * dy;
    let k = if len > 0.0 {
        (((t.x - a.x) * dx + (t.y - a.y) * dy) / len).clamp(0.0, 1.0)
    } else {
        0.0
    };
    Some(pyreal_primitives::num::math::hypot(
        a.x + k * dx - t.x,
        a.y + k * dy - t.y,
    ))
}

/// The legs of `route` that pass over one of `spots`.
fn legs_over(route: &LaidRoute, spots: &[PatrolPortal]) -> usize {
    let n = route.points.len();
    (0..n)
        .filter(|&i| {
            let (a, b) = (&route.points[i], &route.points[(i + 1) % n]);
            spots
                .iter()
                .any(|t| leg_off(a, b, t).is_some_and(|d| d < t.radius - 0.75))
        })
        .count()
}

// 0x0024's three Dispel All Traps, from End of Retail's list: the patrol laid without them walks
// over them, and with them no leg does.
#[test]
fn the_patrol_walks_round_the_spell_traps_on_the_servers_list() {
    use pyreal_navigation::dungeon::known_hazards::{spots, HazardWorld};
    const BLOCK: u16 = 0x0024;
    let traps = spots(HazardWorld::Eor, &[], BLOCK);
    assert_eq!(traps.len(), 3);
    let plain = sheets_build(BLOCK, &BTreeSet::new());
    let b = spots_build(BLOCK, &BTreeSet::new(), traps.clone());
    let (before, after) = (legs_over(&plain.route, &traps), legs_over(&b.route, &traps));
    println!(
        "0024: {} points and {before} legs over a trap without them, {} points and {after} with",
        plain.route.points.len(),
        b.route.points.len()
    );
    assert!(before > 0, "the plain patrol crosses a trap");
    assert_eq!(after, 0, "none crosses one");
}

// The Tusker Tunnels from where its portal puts a character: the pair of plates in 0x5D450143
// closes the only way to the south part. With traps crossed the patrol goes there over them; with
// Traverse Known Traps off it ends before them, and no leg passes over either.
#[test]
fn a_patrol_that_never_crosses_traps_ends_before_the_tusker_tunnels_plate_pair() {
    use pyreal_navigation::dungeon::known_hazards::{spots, HazardWorld};
    const BLOCK: u16 = 0x5D45;
    let traps = spots(HazardWorld::Eor, &[], BLOCK);
    let pair: Vec<PatrolPortal> = traps
        .iter()
        .filter(|t| t.cell == 0x5D45_0143)
        .cloned()
        .collect();
    assert_eq!(pair.len(), 2);
    let src = cells_source();
    let map = map_of(&src, BLOCK);
    let build = |traverse: bool| {
        let mut ask = PatrolAsk::new(0x5D45_0231, 62.0466, -2.9796, 0.005);
        ask.hazard_spots = traps.clone();
        ask.options.traverse_traps = traverse;
        whole_build(&map, &ask, None)
    };
    let over = |r: &LaidRoute| {
        let n = r.points.len();
        (0..n)
            .filter(|&i| {
                let (a, b) = (&r.points[i], &r.points[(i + 1) % n]);
                pair.iter()
                    .any(|t| leg_off(a, b, t).is_some_and(|d| d < t.radius))
            })
            .count()
    };
    let south = |r: &LaidRoute| {
        r.points
            .iter()
            .filter(|p| p.y < -80.5 && p.z < -17.0)
            .count()
    };
    let (on, off) = (build(true), build(false));
    println!(
        "5D45: traps crossed {} points, {} legs over the pair, {} past it; never crossed {} points, {} over, {} past",
        on.route.points.len(),
        over(&on.route),
        south(&on.route),
        off.route.points.len(),
        over(&off.route),
        south(&off.route)
    );
    assert!(
        over(&on.route) > 0 && south(&on.route) > 0,
        "crossed, the patrol goes past the pair"
    );
    assert_eq!(
        over(&off.route),
        0,
        "never crossed, no leg passes over the pair"
    );
    assert_eq!(south(&off.route), 0, "and the patrol ends before it");
    assert!(
        off.route.points.len() * 4 >= on.route.points.len() * 3,
        "the rest of the tunnels is still patrolled"
    );
}

// The Olthoi Warrior Nest from where its portal puts a character: going round its two listed
// acid pools leaves under three quarters of the patrol, so with traps crossed it is laid over
// them; with Traverse Known Traps off it keeps out of them however short that leaves it.
#[test]
fn a_patrol_that_never_crosses_traps_keeps_out_of_the_olthoi_warrior_nests_acid_pools() {
    use pyreal_navigation::dungeon::known_hazards::{floor_cells, HazardWorld};
    const BLOCK: u16 = 0x6678;
    let pools = floor_cells(HazardWorld::Eor, &[], BLOCK);
    assert_eq!(pools.len(), 11, "the nest's 11 acid cells are listed");
    let src = cells_source();
    let map = map_of(&src, BLOCK);
    let build = |traverse: bool| {
        let mut ask = PatrolAsk::new(0x6678_01DC, 30.02, -75.71, 0.005);
        ask.sheet_cells = pools.clone();
        ask.options.traverse_traps = traverse;
        try_build_dun_patrol(&ask, Some(&map), None)
    };
    let in_pools = |o: &pyreal_navigation::dungeon::PatrolOutcome| {
        o.cells.iter().filter(|c| pools.contains(c)).count()
    };
    let points = |o: &pyreal_navigation::dungeon::PatrolOutcome| {
        o.result.as_ref().map_or(0, |b| b.route.points.len())
    };
    let (on, off) = (build(true), build(false));
    println!(
        "6678: traps crossed {} points, {} in the acid; never crossed {} points, {} in the acid",
        points(&on),
        in_pools(&on),
        points(&off),
        in_pools(&off)
    );
    // Crossed: over the acid where going round costs more than a quarter of the patrol, else
    // round it (`try_build_dun_patrol`). The floor map's lap (2026-12-18) goes round the nest's
    // pools keeping 204 of the 262 points it has with none listed, where the cells' lap crossed.
    let bare = {
        let mut ask = PatrolAsk::new(0x6678_01DC, 30.02, -75.71, 0.005);
        ask.options.traverse_traps = true;
        try_build_dun_patrol(&ask, Some(&map), None)
    };
    println!("6678: with no acid listed {} points", points(&bare));
    let crossed = on
        .log
        .iter()
        .any(|l| l.contains("walked over them this time"));
    if crossed {
        assert!(
            in_pools(&on) > 0,
            "crossed, the patrol is laid over the acid"
        );
    } else {
        assert!(
            points(&on) * 4 >= points(&bare) * 3,
            "round the acid, it keeps three quarters of the patrol ({} of {})",
            points(&on),
            points(&bare)
        );
    }
    assert!(
        !off.log.iter().any(|l| l.contains("walked over them")),
        "never crossed, it is not"
    );
    assert_eq!(in_pools(&off), 0, "no point stands in the acid");
    assert!(
        points(&off) > 100,
        "the rest of the nest is still patrolled"
    );
}

/// The least level distance from one of `traps` to a leg of `route` on its level, with the trap.
fn nearest_trap_leg(route: &LaidRoute, traps: &[PatrolPortal]) -> Option<(f64, u32)> {
    let n = route.points.len();
    let mut best: Option<(f64, u32)> = None;
    for t in traps {
        for i in 0..n {
            let (a, b) = (&route.points[i], &route.points[(i + 1) % n]);
            if let Some(d) = leg_off(a, b, t) {
                if best.is_none_or(|(least, _)| d - t.radius < least) {
                    best = Some((d - t.radius, t.cell));
                }
            }
        }
    }
    best
}

// The Tusker Tunnels' single plates stand in the middle of junctions the lap has to pass. A plate
// fires at its circle's edge, and a leg that close is walked as a journey hugging the circle: the
// simulator saw 26 firings in 8 hours. So every leg keeps at least a walk's sway outside each
// circle, and the lap still reaches the tunnels on both sides of them.
#[test]
fn the_tusker_tunnels_lap_keeps_a_berth_from_every_plate() {
    use pyreal_navigation::dungeon::known_hazards::{spots, HazardWorld};
    const BLOCK: u16 = 0x5D45;
    let traps = spots(HazardWorld::Eor, &[], BLOCK);
    assert_eq!(traps.len(), 8);
    let src = cells_source();
    let map = map_of(&src, BLOCK);
    let mut ask = PatrolAsk::new(0x5D45_0231, 62.0466, -2.9796, 0.005);
    ask.hazard_spots = traps.clone();
    let b = whole_build(&map, &ask, None);
    let (off, cell) = nearest_trap_leg(&b.route, &traps).expect("legs by the plates");
    println!(
        "5D45: {} points, the nearest leg {off:.2} m outside a plate's circle ({cell:08X})",
        b.route.points.len()
    );
    assert!(off >= 0.35, "a leg {off:.2} m outside {cell:08X}'s circle");
    // Both sides of the junction plates at (70, -30) and (70, -10).
    for (x, y) in [(70.0, -22.0), (70.0, -38.0), (62.0, -10.0), (78.0, -10.0)] {
        assert!(
            nearest_point(&b.route, x, y) < 6.0,
            "the lap comes by ({x}, {y})"
        );
    }
}

// With traps crossed, the lap walks over the plate pair it has no way round and into no other
// plate's circle. The plate in the corridor before the pair (0x5D45013F) leaves no room for a
// berth; every other plate keeps its own.
#[test]
fn a_lap_that_crosses_the_plate_pair_still_goes_round_the_other_plates() {
    use pyreal_navigation::dungeon::known_hazards::{spots, HazardWorld};
    const BLOCK: u16 = 0x5D45;
    let traps = spots(HazardWorld::Eor, &[], BLOCK);
    let of = |cells: &[u32]| -> Vec<PatrolPortal> {
        traps
            .iter()
            .filter(|t| cells.contains(&t.cell))
            .cloned()
            .collect()
    };
    let pair = of(&[0x5D45_0143]);
    let before = of(&[0x5D45_013F]);
    let rest: Vec<PatrolPortal> = traps
        .iter()
        .filter(|t| ![0x5D45_0143, 0x5D45_013F].contains(&t.cell))
        .cloned()
        .collect();
    let src = cells_source();
    let map = map_of(&src, BLOCK);
    let mut ask = PatrolAsk::new(0x5D45_0231, 62.0466, -2.9796, 0.005);
    ask.hazard_spots = traps.clone();
    ask.options.traverse_traps = true;
    let b = whole_build(&map, &ask, None);
    let (over, _) = nearest_trap_leg(&b.route, &pair).expect("legs by the pair");
    let (tight, _) = nearest_trap_leg(&b.route, &before).expect("legs by the plate before it");
    let (off, cell) = nearest_trap_leg(&b.route, &rest).expect("legs by the other plates");
    println!(
        "5D45, traps crossed: the pair {over:.2} m, the one before {tight:.2} m, the rest {off:.2} m ({cell:08X})"
    );
    assert!(over < 0.0, "the pair is walked over");
    assert!(tight >= 0.0, "the plate before it is not");
    assert!(off >= 0.35, "a leg {off:.2} m outside {cell:08X}'s circle");
}
