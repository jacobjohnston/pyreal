//! RynthAi's dungeon explore on the retail dungeons, from its own tests: the Tiny Hive walked room
//! by room out of the Surface Portal (`DunExploreTests.TinyHiveRealDats`), the boss's dead end of
//! Thread 0x00B5 walked into and waited at (`Real00B5BossRoom`), the pits of Thread 0x039B walked
//! round (`HoleTests`), the walks of 0x00ED and 0x0278 straightened (`StraightenTests`), the step
//! of 0x0278 no route walk can take (`StackedStepTests`), the webs of 0x5456 and its stacked
//! doorways (`BlockedDoorwayTests`, `StuckOpeningTests`) and the ledges of 0x0192
//! (`LedgeTests`), and the counts of the Matron hive's explore. RynthAi's world metres are written
//! here in the landblock's own.

use std::collections::{BTreeSet, HashSet};
use std::time::Instant;

use pyreal_navigation::dungeon::explore::{
    build_explore_route, door_openings, doorway_at, opening_key, stacked_step_openings, ExplorePlan,
};
use pyreal_navigation::dungeon::holes::leg_on_floor;
use pyreal_navigation::dungeon::options::{DungeonPatrolOptions, PatrolCoverage};
use pyreal_navigation::dungeon::pathfinder::cell_at_xyz;
use pyreal_navigation::dungeon::portals::{nearest_approach, without_openings};
use pyreal_navigation::dungeon::rooms::room_middle;
use pyreal_navigation::dungeon::{
    build_patrol_route, dungeon_map, find_ledges, find_path, opening_pairs, DungeonMap, Graph,
    LaidRoute, PatrolLog, PatrolPoint, PatrolPortal,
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

fn map_of(src: &(impl NavSource + ?Sized), block: u16) -> DungeonMap {
    dungeon_map(src, block).expect("the dungeon's map")
}

fn cell(block: u16, low: u16) -> u32 {
    (u32::from(block) << 16) | u32::from(low)
}

/// The explore with the original's defaults.
fn explore(
    map: &DungeonMap,
    graph: &Graph,
    start: u32,
    portals: &[PatrolPortal],
    start_at: Option<(f64, f64, f64)>,
    log: &mut PatrolLog,
) -> (LaidRoute, ExplorePlan) {
    explore_walls(map, graph, start, portals, start_at, log, None)
}

/// The walls these cases were recorded at, before the floor map's 2.5 m (2026-12-18). There the walk
/// as laid, a safeguard off, still makes the mistake the safeguard is for; 2.5 m off the walls
/// often keeps it clear by itself, so the "as laid" half of a case has nothing to show.
const WALLS_AS_RECORDED: f64 = 1.0;

fn explore_walls(
    map: &DungeonMap,
    graph: &Graph,
    start: u32,
    portals: &[PatrolPortal],
    start_at: Option<(f64, f64, f64)>,
    log: &mut PatrolLog,
    walls: Option<f64>,
) -> (LaidRoute, ExplorePlan) {
    let options = walls.map(|w| DungeonPatrolOptions {
        wall_clearance: w,
        ..DungeonPatrolOptions::DEFAULT
    });
    build_explore_route(
        graph,
        start,
        None,
        Some(&map.geometry),
        options.as_ref(),
        portals,
        start_at,
        None,
        None,
        log,
    )
}

fn origin(map: &DungeonMap, c: u32) -> (f64, f64, f64) {
    let n = &map.graph[&c];
    (n.x, n.y, f64::from(n.z))
}

/// The rooms the walk's legs pass through, each looked at every half metre.
fn rooms_walked(pts: &[PatrolPoint], map: &DungeonMap, plan: &ExplorePlan) -> BTreeSet<usize> {
    let mut rooms = BTreeSet::new();
    for i in 0..pts.len() {
        let a = pts[i];
        let b = if i + 1 < pts.len() { pts[i + 1] } else { a };
        let len = ((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt();
        let n = (len / 0.5).ceil().max(1.0);
        let mut k = 0.0;
        while k <= n {
            let t = k / n;
            let c = cell_at_xyz(
                &map.graph,
                Some(&map.geometry),
                a.x + (b.x - a.x) * t,
                a.y + (b.y - a.y) * t,
                a.z + (b.z - a.z) * t,
            );
            if let Some(r) = plan.room_of(c) {
                rooms.insert(r);
            }
            k += 1.0;
        }
    }
    rooms
}

fn length(pts: &[PatrolPoint], closed: bool) -> f64 {
    let n = pts.len();
    let legs = if closed { n } else { n.saturating_sub(1) };
    (0..legs)
        .map(|i| {
            let (a, b) = (pts[i], pts[(i + 1) % n]);
            ((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt()
        })
        .sum()
}

// DunExploreTests.TinyHiveRealDats.
#[test]
fn tiny_hive_explore_walks_every_room_and_keeps_out_of_the_surface_portal() {
    const BLOCK: u16 = 0x0289;
    let (start, nook) = (cell(BLOCK, 0x02A5), cell(BLOCK, 0x02BA));
    let map = map_of(&cells_source(), BLOCK);
    assert!(
        map.graph.len() > 400,
        "Tiny Hive loaded ({} cells)",
        map.graph.len()
    );
    let mut p = PatrolPortal::new(0x7028_905D, "Surface Portal", 110.0, -3.77927, -23.995);
    p.cell = nook;
    let at = origin(&map, start);
    let clock = Instant::now();
    let mut log = PatrolLog::new();
    let (route, plan) = explore(
        &map,
        &map.graph,
        start,
        std::slice::from_ref(&p),
        Some(at),
        &mut log,
    );
    let ms = clock.elapsed().as_secs_f64() * 1000.0;
    let walked = rooms_walked(&route.points, &map, &plan);
    let missed: Vec<usize> = plan
        .plan_rooms
        .iter()
        .filter(|r| !walked.contains(r))
        .collect();
    let mut o = DungeonPatrolOptions::DEFAULT;
    o.coverage = PatrolCoverage::Everything;
    let lap = build_patrol_route(
        &map.graph,
        start,
        None,
        Some(&map.geometry),
        Some(&o),
        std::slice::from_ref(&p),
        Some(at),
        &mut PatrolLog::new(),
    );
    println!(
        "0289 explore: {} rooms, {} points, {:.0} m, laid in {ms:.0} ms; the patrol's Everything lap: {} points, {:.0} m; rooms the legs miss: {}; {}",
        plan.plan_rooms.len(),
        route.points.len(),
        length(&route.points, false),
        lap.points.len(),
        length(&lap.points, true),
        missed.len(),
        log.main_route_note.as_deref().unwrap_or("")
    );
    assert!(
        plan.by_room && plan.plan_rooms.len() > 10,
        "rooms ({})",
        plan.plan_rooms.len()
    );
    assert_eq!(
        plan.order.len(),
        plan.plan_rooms.len() - 1,
        "each room but the start in the order"
    );
    assert!(
        missed.is_empty(),
        "every room walked into, missed: {:?}",
        missed
            .iter()
            .map(|&r| format!("{:08X}", plan.rooms.cells[r][0]))
            .collect::<Vec<_>>()
    );
    let near = nearest_approach(&route.points, false, &p);
    assert!(
        near >= p.radius - 0.05,
        "keeps out of the Surface Portal ({near:.1} m)"
    );
}

// The counts of the Matron hive's explore, from its first cell, as the patrol's summary is printed.
#[test]
fn matron_hive_explore_counts() {
    const BLOCK: u16 = 0x6146;
    let map = map_of(&cells_source(), BLOCK);
    let start = *map.graph.keys().next().expect("cells");
    let mut log = PatrolLog::new();
    let (route, plan) = explore(
        &map,
        &map.graph,
        start,
        &[],
        Some(origin(&map, start)),
        &mut log,
    );
    let walked = rooms_walked(&route.points, &map, &plan);
    let missed = plan
        .plan_rooms
        .iter()
        .filter(|r| !walked.contains(r))
        .count();
    println!(
        "6146 explore from {start:08X}: {} rooms, {} points, {} waits, {:.0} m, rooms the legs miss: {missed}; {}",
        plan.plan_rooms.len(),
        route.points.len(),
        plan.scan_waits.len(),
        length(&route.points, false),
        log.main_route_note.as_deref().unwrap_or("")
    );
    assert!(plan.by_room, "laid on the map's rooms");
    assert_eq!(plan.order.len(), plan.plan_rooms.len() - 1);
    assert!(route.points.len() > 20, "an explore");
}

// DunExploreTests.Real00B5BossRoom.
#[test]
fn thread_00b5_explore_goes_into_the_bosss_dead_end_and_waits_at_its_middle() {
    const BLOCK: u16 = 0x00B5;
    let map = map_of(&cells_source(), BLOCK);
    let mut log = PatrolLog::new();
    let (route, plan) = explore(&map, &map.graph, cell(BLOCK, 0x01FF), &[], None, &mut log);
    let boss = plan.room_of(cell(BLOCK, 0x012A)).expect("the boss room");
    let cells = &plan.rooms.cells[boss];
    let (mid, _) = room_middle(
        &map.graph,
        &map.geometry,
        cells,
        DungeonPatrolOptions::DEFAULT.wall_clearance,
        &mut PatrolLog::new(),
    )
    .expect("a middle");
    let pts = &route.points;
    let at = pts
        .iter()
        .position(|p| (p.y - mid.y).abs() < 0.3 && (p.x - mid.x).abs() < 0.3);
    println!(
        "00B5: {} points, {} waits; the boss room ({} cells) middle at {at:?}; {}",
        pts.len(),
        plan.scan_waits.len(),
        cells.len(),
        log.main_route_note.as_deref().unwrap_or("")
    );
    let at = at.expect("the walk goes to the middle of the boss's dead end");
    assert!(plan.waits_after(&pts[at]), "and waits there");
}

// HoleTests.Real039B.
#[test]
fn thread_039b_explore_walks_round_the_walkways_two_pits() {
    const BLOCK: u16 = 0x039B;
    let map = map_of(&cells_source(), BLOCK);
    let geo = &map.geometry;
    let ledges = find_ledges(&map.graph, geo);
    println!(
        "039B: {} ledge(s) left open; {}",
        ledges.len(),
        map.ledge_note.as_deref().unwrap_or("")
    );
    assert!(
        ledges
            .iter()
            .any(|l| (l.high & 0xFFFF) == 0x014F && (l.low & 0xFFFF) == 0x0143)
            || map
                .ledge_note
                .as_deref()
                .is_some_and(|n| n.contains("014F") || n.contains("0143")),
        "the corridor's 6 m ledge into the round room is seen"
    );
    let mut exit = PatrolPortal::new(0x7039_B3EB, "Thread Exit", 89.9, -70.3, -6.1);
    exit.cell = cell(BLOCK, 0x015E);
    // At the walls it was recorded at, off then on; then on at today's default.
    for (holes, walls) in [
        (false, Some(WALLS_AS_RECORDED)),
        (true, Some(WALLS_AS_RECORDED)),
        (true, None),
    ] {
        let mut log = PatrolLog::new();
        log.holes_enabled = holes;
        let (route, _) = explore_walls(
            &map,
            &map.graph,
            cell(BLOCK, 0x0177),
            std::slice::from_ref(&exit),
            Some((30.0, -40.0, 6.0)),
            &mut log,
            walls,
        );
        let pts = &route.points;
        let mut over = 0;
        for w in pts.windows(2) {
            let (a, b) = (w[0], w[1]);
            // Legs along the walkway at 6 m, not down its ramp.
            if a.z < 4.0 || b.z < 4.0 {
                continue;
            }
            let len = ((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt();
            let n = (len / 0.5).ceil().max(1.0);
            let mut s = 1.0;
            while s < n {
                let t = s / n;
                if geo
                    .try_floor_height(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t, 6.0, 1.0)
                    .is_none()
                {
                    over += 1;
                    break;
                }
                s += 1.0;
            }
        }
        println!(
            "  holes {}, walls {walls:?}: {} points, {over} walkway leg(s) over missing floor; {}",
            if holes { "on" } else { "off" },
            pts.len(),
            log.main_route_note.as_deref().unwrap_or("")
        );
        if holes {
            assert_eq!(over, 0, "no walkway leg over a pit");
        } else {
            assert!(over >= 2, "as laid, the walk went over both pits ({over})");
        }
    }
}

/// The rooms the walk crosses following the floor, sampled every half metre, as
/// `StraightenTests.Real00ED` counts them.
fn crossed(pts: &[PatrolPoint], map: &DungeonMap, plan: &ExplorePlan) -> BTreeSet<usize> {
    let geo = &map.geometry;
    let mut out = BTreeSet::new();
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let len = ((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt();
        let steps = (len / 0.5).ceil().max(1.0);
        let mut zf = a.z;
        let mut s = 0.0;
        while s <= steps {
            let t = s / steps;
            let (x, y) = (a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
            if let Some(h) = geo.try_floor_height(x, y, zf, 0.6) {
                zf = h;
            }
            if let Some(n) = map
                .graph
                .values()
                .find(|n| geo.on_cell_floor(n.cell, x, y, zf))
            {
                if let Some(r) = plan.room_of(n.cell) {
                    out.insert(r);
                }
            }
            s += 1.0;
        }
    }
    out
}

// StraightenTests.Real00ED.
#[test]
fn thread_00ed_explore_is_straightened_every_leg_walkable_every_room_still_crossed() {
    const BLOCK: u16 = 0x00ED;
    let map = map_of(&cells_source(), BLOCK);
    let start = cell(BLOCK, 0x0350);
    let mut exit = PatrolPortal::new(0x700E_D032, "Thread Exit", 180.0, -344.0, -0.1);
    exit.cell = cell(BLOCK, 0x0351);
    let at = Some((180.0, -330.0, 0.0));
    // At the walls it was recorded at, then at today's default: there the walk as laid is already
    // much straighter, so only "still straightened" is asked of it.
    for walls in [Some(WALLS_AS_RECORDED), None] {
        let mut log = PatrolLog::new();
        log.straighten_enabled = false;
        let (laid, _) = explore_walls(
            &map,
            &map.graph,
            start,
            std::slice::from_ref(&exit),
            at,
            &mut log,
            walls,
        );
        let mut log = PatrolLog::new();
        let (route, plan) = explore_walls(
            &map,
            &map.graph,
            start,
            std::slice::from_ref(&exit),
            at,
            &mut log,
            walls,
        );
        let pts = &route.points;
        println!(
            "00ED, walls {walls:?}: {} points straightened, {} as laid, {} rooms in order; {}",
            pts.len(),
            laid.points.len(),
            plan.order.len(),
            log.main_route_note.as_deref().unwrap_or("")
        );
        #[allow(clippy::cast_precision_loss)]
        let fewer = if walls.is_some() {
            (pts.len() as f64) < laid.points.len() as f64 * 0.85
        } else {
            pts.len() < laid.points.len()
        };
        assert!(
            pts.len() > 50 && fewer,
            "far fewer points ({}, {} as laid, walls {walls:?})",
            pts.len(),
            laid.points.len()
        );
        let geo = &map.geometry;
        let bad = pts
            .windows(2)
            .filter(|w| {
                let (a, b) = (w[0], w[1]);
                geo.leg_clearance(a.x, a.y, a.z, b.x, b.y, b.z, 1.0, 0.5).0 < 0.2
            })
            .count();
        assert_eq!(bad, 0, "every leg on walkable floor, off the walls");
        let before = crossed(&laid.points, &map, &plan);
        let after = crossed(pts, &map, &plan);
        let laid_missed = plan.order.iter().filter(|r| !before.contains(r)).count();
        let missed: Vec<usize> = plan
            .order
            .iter()
            .copied()
            .filter(|r| !after.contains(r) && before.contains(r))
            .collect();
        println!("  as laid, rooms not crossed {laid_missed}");
        assert!(
            missed.is_empty(),
            "no room the laid walk crossed is left out: {missed:?}"
        );
    }
}

fn key(a: &PatrolPoint, b: &PatrolPoint) -> String {
    format!(
        "{:.4},{:.4},{:.4}>{:.4},{:.4},{:.4}",
        a.x, a.y, a.z, b.x, b.y, b.z
    )
}

// StraightenTests.Real0278.
#[test]
fn thread_0278s_ramp_u_turn_is_never_cut_by_a_leg_off_the_floor() {
    const BLOCK: u16 = 0x0278;
    let map = map_of(&cells_source(), BLOCK);
    let geo = &map.geometry;
    let mut log = PatrolLog::new();
    let mut w = |x: f64, y: f64, z: f64| log.point(x, y, z, false);
    let (a, b) = (w(210.0, -166.0, -36.0), w(210.0, -112.5, -24.0));
    let c = w(210.0, -159.0, -30.0);
    assert!(
        !leg_on_floor(geo, &a, &b),
        "the leg walked in game leaves the floor"
    );
    assert!(
        leg_on_floor(geo, &c, &b),
        "the corridor's own leg up to room 72 stays on it"
    );
    for start in [0x0278_0369, 0x0278_015E, 0x0278_0164] {
        let mut off = PatrolLog::new();
        off.straighten_enabled = false;
        let (laid, _) = explore(&map, &map.graph, start, &[], None, &mut off);
        let (route, _) = explore(&map, &map.graph, start, &[], None, &mut PatrolLog::new());
        let laid_off: HashSet<String> = laid
            .points
            .windows(2)
            .filter(|w| !leg_on_floor(geo, &w[0], &w[1]))
            .map(|w| key(&w[0], &w[1]))
            .collect();
        let new_off: Vec<String> = route
            .points
            .windows(2)
            .filter(|w| !leg_on_floor(geo, &w[0], &w[1]) && !laid_off.contains(&key(&w[0], &w[1])))
            .map(|w| key(&w[0], &w[1]))
            .collect();
        println!(
            "0278 from {start:08X}: {} points straightened, {} as laid ({} legs laid off the floor)",
            route.points.len(),
            laid.points.len(),
            laid_off.len()
        );
        assert!(
            route.points.len() < laid.points.len(),
            "from {start:08X}: still straightened"
        );
        assert!(
            new_off.is_empty(),
            "from {start:08X}: no straightened leg off the floor: {:?}",
            &new_off[..new_off.len().min(4)]
        );
    }
}

// StackedStepTests.RealDats, with the cells' placed objects.
#[test]
fn thread_0278s_step_6_m_up_in_1_m_is_closed_and_the_stairs_of_00b5_and_0185_kept() {
    const BLOCK: u16 = 0x0278;
    let d = load(&[BLOCK], false, NavConfig::default());
    let map = map_of(d.nav.source(), BLOCK);
    let geo = &map.geometry;
    let start = cell(BLOCK, 0x0369);
    let mut log = PatrolLog::new();
    log.close_stacked_steps = false;
    let walls = Some(WALLS_AS_RECORDED);
    let (old, old_plan) = explore_walls(&map, &map.graph, start, &[], None, &mut log, walls);
    let (keys, old_stacked) = stacked_step_openings(&old.points, &map.graph, geo);
    let mut log = PatrolLog::new();
    let (route, plan) = explore_walls(&map, &map.graph, start, &[], None, &mut log, walls);
    // Today's default walls: no step 6 m up either.
    let (now, _) = explore(&map, &map.graph, start, &[], None, &mut PatrolLog::new());
    assert_eq!(
        stacked_step_openings(&now.points, &map.graph, geo).1,
        0,
        "at the default walls, none either"
    );
    let note = log.main_route_note.clone().unwrap_or_default();
    println!(
        "0278: as laid {} points, {old_stacked} stacked, {} rooms; now {} points, {} rooms; {note}",
        old.points.len(),
        old_plan.order.len(),
        route.points.len(),
        plan.order.len()
    );
    assert!(
        old_stacked >= 1,
        "as laid, the walk has the step 6 m up in 1 m"
    );
    assert_eq!(
        stacked_step_openings(&route.points, &map.graph, geo).1,
        0,
        "now it has none"
    );
    assert!(note.contains("stacked steps:"), "and says so: {note}");
    #[allow(clippy::cast_precision_loss)]
    let kept = plan.order.len() as f64 >= old_plan.order.len() as f64 * 0.9;
    assert!(kept, "the rooms still walked");
    assert!(
        keys.contains(&opening_key(0x0278_012C, 0x0278_0155))
            && keys.contains(&opening_key(0x0278_012C, 0x0278_0156)),
        "the doorway closed is the one at its foot, both cell pairs"
    );
    for block in [0x00B5u16, 0x0185] {
        let d = load(&[block], false, NavConfig::default());
        let map = map_of(d.nav.source(), block);
        let first = *map.graph.keys().next().expect("cells");
        let mut log = PatrolLog::new();
        explore(&map, &map.graph, first, &[], None, &mut log);
        let n = log.main_route_note.unwrap_or_default();
        assert!(
            !n.contains("stacked steps:"),
            "{block:04X}: its stairs are walkable steps: {n}"
        );
    }
}

const C014F: u32 = 0x5456_014F;
const C0150: u32 = 0x5456_0150;
const C0148: u32 = 0x5456_0148;
const C0147: u32 = 0x5456_0147;

// BlockedDoorwayTests.RealDats, the explore's part: the webs placed in 0x5456's doorways.
#[test]
fn thread_5456_explore_takes_no_step_through_a_webs_doorway() {
    const BLOCK: u16 = 0x5456;
    let d = load(&[BLOCK], false, NavConfig::default());
    let map = map_of(d.nav.source(), BLOCK);
    println!("5456: {}", map.blocked_note.as_deref().unwrap_or(""));
    let webs: HashSet<u64> = [
        (C014F, C0148),
        (C0150, C0148),
        (0x5456_0158, 0x5456_0157),
        (0x5456_0159, 0x5456_0157),
        (0x5456_0173, 0x5456_0177),
        (0x5456_0174, 0x5456_0177),
    ]
    .iter()
    .map(|&(a, b)| opening_key(a, b))
    .collect();
    let (route, _) = explore(
        &map,
        &map.graph,
        0x5456_02A0,
        &[],
        Some((111.0, -20.0, 0.0)),
        &mut PatrolLog::new(),
    );
    let at = |p: &PatrolPoint| cell_at_xyz(&map.graph, Some(&map.geometry), p.x, p.y, p.z);
    let through = route
        .points
        .windows(2)
        .filter(|w| {
            let (c0, c1) = (at(&w[0]), at(&w[1]));
            c0 != 0 && c1 != 0 && webs.contains(&opening_key(c0, c1))
        })
        .count();
    println!(
        "  explore from 02A0: {} points, {through} step(s) through a web",
        route.points.len()
    );
    assert_eq!(
        through, 0,
        "the explore walk takes no step through a web's doorway"
    );
}

// StuckOpeningTests.RealDats: the stacked doorways of 0x5456 and the walk laid round one.
#[test]
fn thread_5456_a_doorway_closed_whole_keeps_the_walk_out_of_the_rooms_behind_it() {
    const BLOCK: u16 = 0x5456;
    let map = map_of(&cells_source(), BLOCK);
    let geo = &map.geometry;
    let set = |v: Vec<u64>| v.into_iter().collect::<BTreeSet<u64>>();
    let west = set(opening_pairs(&map.graph, Some(geo), C014F, C0148));
    assert_eq!(
        west,
        BTreeSet::from([opening_key(C014F, C0148), opening_key(C0150, C0148)]),
        "the west doorway is 014F>0148 and 0150>0148"
    );
    let east = set(opening_pairs(
        &map.graph,
        Some(geo),
        0x5456_0158,
        0x5456_0157,
    ));
    let (web, door) = doorway_at(&map.graph, geo, 20.0, -5.4, -24.0, 1.5);
    assert_eq!(
        set(web),
        east,
        "a web at (16148, 16506.6) stands in the doorway into 0157 ({door:?})"
    );
    assert!(
        doorway_at(&map.graph, geo, 22.0, -42.0, -24.0, 1.5)
            .0
            .is_empty(),
        "one in the big room's middle stands in no doorway"
    );
    for whole in [false, true] {
        let closed: HashSet<u64> = if whole {
            west.iter().copied().collect()
        } else {
            HashSet::from([opening_key(C014F, C0148)])
        };
        let g = without_openings(&map.graph, &closed, C014F);
        let (route, _) = explore(
            &map,
            &g,
            C014F,
            &[],
            Some((9.0, -20.0, -24.0)),
            &mut PatrolLog::new(),
        );
        let behind = route
            .points
            .iter()
            .filter(|p| {
                let c = cell_at_xyz(&map.graph, Some(geo), p.x, p.y, p.z);
                c == C0148 || c == C0147
            })
            .count();
        println!(
            "5456 {} closed: {} points, {behind} behind the doorway",
            if whole {
                "whole doorway"
            } else {
                "014F>0148 only"
            },
            route.points.len()
        );
        if whole {
            assert_eq!(behind, 0, "the doorway closed whole: the walk keeps out");
        } else {
            assert!(
                behind > 0,
                "as it was, the walk went back through the same doorway"
            );
        }
    }
}

// LedgeTests.Real0192: the map closes the ledges of 0x0192, the bridges' ledges into the pits'
// air cells too (the near-side floor fix of 2026-12-05).
#[test]
fn thread_0192_map_closes_the_bridges_ledges_into_the_pits_air() {
    const BLOCK: u16 = 0x0192;
    let map = map_of(&cells_source(), BLOCK);
    let note = map.ledge_note.as_deref().unwrap_or("");
    println!("0192: {note}");
    assert!(
        note.starts_with("24 ledge(s)") && note.contains("23 closed"),
        "24 ledges, 23 closed: {note}"
    );
    let n = &map.graph[&cell(BLOCK, 0x01C4)].neighbors;
    assert!(
        !n.contains(&cell(BLOCK, 0x01C6)),
        "019201C4 -> 019201C6 (the report's) closed"
    );
    assert!(
        !n.contains(&cell(BLOCK, 0x01C3)) && !n.contains(&cell(BLOCK, 0x01C5)),
        "019201C4 -> the pit's air cells 01C3 and 01C5 closed"
    );
    let foot = find_path(cell(BLOCK, 0x01C4), cell(BLOCK, 0x01C6), &map.graph, None);
    assert!(
        foot.len() > 6
            && !foot.contains(&cell(BLOCK, 0x01C3))
            && !foot.contains(&cell(BLOCK, 0x01C5)),
        "01C4 to the pit floor 01C6 on foot goes round by the stairs ({} cells)",
        foot.len()
    );
}

// LedgeTests: the explore's walk never steps from one side of a ledge of 0x0192 to the other.
#[test]
fn thread_0192_explore_never_steps_over_a_ledge() {
    const BLOCK: u16 = 0x0192;
    let map = map_of(&cells_source(), BLOCK);
    let start = cell(BLOCK, 0x01A8);
    let ledge_cells: HashSet<(u32, u32)> = [
        (0x0192_0133, 0x0192_0135),
        (0x0192_0133, 0x0192_0136),
        (0x0192_013B, 0x0192_013D),
        (0x0192_013B, 0x0192_013E),
        (0x0192_0143, 0x0192_0145),
        (0x0192_0143, 0x0192_0146),
        (0x0192_01C4, 0x0192_01C6),
        (0x0192_01C4, 0x0192_01C7),
        (0x0192_01CA, 0x0192_01CC),
        (0x0192_01CA, 0x0192_01CD),
        (0x0192_01D0, 0x0192_01D2),
        (0x0192_01D0, 0x0192_01D3),
        (0x0192_01C4, 0x0192_01C3),
        (0x0192_01C4, 0x0192_01C5),
    ]
    .into_iter()
    .collect();
    let (route, _) = explore(
        &map,
        &map.graph,
        start,
        &[],
        Some(origin(&map, start)),
        &mut PatrolLog::new(),
    );
    assert!(
        route.points.len() > 50,
        "an explore ({} points)",
        route.points.len()
    );
    let at = |p: &PatrolPoint| cell_at_xyz(&map.graph, Some(&map.geometry), p.x, p.y, p.z);
    let over = route
        .points
        .windows(2)
        .filter(|w| {
            let (a, b) = (at(&w[0]), at(&w[1]));
            ledge_cells.contains(&(a, b)) || ledge_cells.contains(&(b, a))
        })
        .count();
    assert_eq!(over, 0, "no leg steps over a ledge");
}

#[test]
fn the_door_across_a_hall_of_0182_closes_the_way_behind_it() {
    // Door 0x70182043. The side doorway to 0160 is 2.6 m from it, the way on to 0161 is 3 m.
    let map = map_of(&cells_source(), 0x0182);
    let hall = cell(0x0182, 0x015F);
    let closed = |facing| {
        door_openings(
            &map.graph,
            Some(&map.geometry),
            hall,
            (20.0, -52.0, -6.0),
            facing,
        )
    };
    assert_eq!(closed(None), [opening_key(hall, cell(0x0182, 0x0160))]);
    assert_eq!(
        closed(Some((0.0, 1.0))),
        [opening_key(hall, cell(0x0182, 0x0161))]
    );
}
