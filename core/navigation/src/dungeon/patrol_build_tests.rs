//! RynthAi's tests of the patrol laid from where the character stands and of what a stuck
//! character closes (`DunExploreTests`' stuck tests, `PatrolPortalTests`' starts, `DunRouteTests`'
//! patrol), on `DunRouteTests`' made-up dungeon: a 3 by 3 hall, a corridor north to a nook, east
//! to a side room and west to a room. Metres in the landblock's space, floors at 0.

use std::collections::BTreeSet;

use pyreal_primitives::Vec3;

use super::super::geometry::{edge_key, DungeonGeometry};
use super::super::graph::{Graph, Node};
use super::super::map::DungeonMap;
use super::super::options::PatrolCoverage;
use super::super::order::fixed;
use super::super::pathfinder::{cell_at, LaidRoute, PatrolPoint};
use super::super::portals::{PatrolPortal, PORTAL_KEEP_OUT_DEFAULT};
use super::super::stuck::{try_find_stuck_opening, DoorwayThing, STUCK_AT_DOORWAY_METERS};
use super::super::RouteShape;
use super::*;

const LB: u32 = 0x7E7E;

fn v(x: f64, y: f64, z: f64) -> Vec3 {
    #[allow(clippy::cast_possible_truncation)]
    Vec3::new(x as f32, y as f32, z as f32)
}

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<Vec3> {
    vec![
        v(x0, y0, 0.0),
        v(x1, y0, 0.0),
        v(x1, y1, 0.0),
        v(x0, y1, 0.0),
    ]
}

fn quad(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<Vec3> {
    vec![
        v(x0, y0, 0.0),
        v(x1, y1, 0.0),
        v(x1, y1, 3.0),
        v(x0, y0, 3.0),
    ]
}

/// Cells with rectangular floors and openings 3 m tall (`DunRouteTests.Sample`).
#[derive(Default)]
struct Sample {
    graph: Graph,
    portals: Vec<(u32, Vec<Vec3>)>,
    floors: Vec<(u32, Vec<Vec3>)>,
    walls: Vec<(u32, Vec<Vec3>)>,
    next: u32,
    hall: [[u32; 3]; 3],
    e1: u32,
    side: u32,
    w1: u32,
    west: u32,
}

impl Sample {
    fn cell(&mut self, x0: f64, y0: f64, x1: f64, y1: f64) -> u32 {
        let id = (LB << 16) | (0x0100 + self.next);
        self.next += 1;
        self.graph.insert(
            id,
            Node {
                cell: id,
                x: (x0 + x1) / 2.0,
                y: (y0 + y1) / 2.0,
                z: 0.0,
                neighbors: Vec::new(),
                visible: None,
                on_floor: false,
            },
        );
        self.floors.push((id, rect(x0, y0, x1, y1)));
        id
    }

    fn open(&mut self, a: u32, b: u32, q: Vec<Vec3>) {
        self.graph.get_mut(&a).unwrap().neighbors.push(b);
        self.graph.get_mut(&b).unwrap().neighbors.push(a);
        let mut rev = q.clone();
        rev.reverse();
        self.portals.push((a, q));
        self.portals.push((b, rev));
    }

    fn open_x(&mut self, a: u32, b: u32, x: f64, y0: f64, y1: f64) {
        self.open(a, b, quad(x, y0, x, y1));
    }

    fn open_y(&mut self, a: u32, b: u32, y: f64, x0: f64, x1: f64) {
        self.open(a, b, quad(x0, y, x1, y));
    }

    //   nook (12.35..17.65, 50..54), c2 (.., 40..50), c1 (.., 30..40)
    //   hall (0..30, 0..30): 3x3 cells of 10 m, the start in its middle (15, 15)
    //   west room (-25..-10, 15..35) - w1 (-10..0, y 22.35..27.65) - hall - e1 (30..40,
    //   y 2.35..7.65) - side room (40..50, -5..15)
    fn new() -> Self {
        let mut d = Self::default();
        let f = |i: usize| f64::from(u32::try_from(i).unwrap()) * 10.0;
        for i in 0..3 {
            for j in 0..3 {
                d.hall[i][j] = d.cell(f(i), f(j), f(i) + 10.0, f(j) + 10.0);
            }
        }
        for i in 0..3 {
            for j in 0..3 {
                if i < 2 {
                    let (a, b) = (d.hall[i][j], d.hall[i + 1][j]);
                    d.open_x(a, b, f(i) + 10.0, f(j), f(j) + 10.0);
                }
                if j < 2 {
                    let (a, b) = (d.hall[i][j], d.hall[i][j + 1]);
                    d.open_y(a, b, f(j) + 10.0, f(i), f(i) + 10.0);
                }
            }
        }
        let c1 = d.cell(12.35, 30.0, 17.65, 40.0);
        let c2 = d.cell(12.35, 40.0, 17.65, 50.0);
        let nook = d.cell(12.35, 50.0, 17.65, 54.0);
        let h12 = d.hall[1][2];
        d.open_y(h12, c1, 30.0, 12.35, 17.65);
        d.open_y(c1, c2, 40.0, 12.35, 17.65);
        d.open_y(c2, nook, 50.0, 12.35, 17.65);
        d.e1 = d.cell(30.0, 2.35, 40.0, 7.65);
        d.side = d.cell(40.0, -5.0, 50.0, 15.0);
        let (h20, e1, side) = (d.hall[2][0], d.e1, d.side);
        d.open_x(h20, e1, 30.0, 2.35, 7.65);
        d.open_x(e1, side, 40.0, 2.35, 7.65);
        d.w1 = d.cell(-10.0, 22.35, 0.0, 27.65);
        d.west = d.cell(-25.0, 15.0, -10.0, 35.0);
        let (w1, west, h02) = (d.w1, d.west, d.hall[0][2]);
        d.open_x(w1, h02, 0.0, 22.35, 27.65);
        d.open_x(west, w1, -10.0, 22.35, 27.65);
        d
    }

    fn start(&self) -> u32 {
        self.hall[1][1]
    }

    fn map(&self) -> DungeonMap {
        DungeonMap {
            graph: self.graph.clone(),
            geometry: DungeonGeometry::build(&self.graph, &self.portals, &self.floors, &self.walls),
            placed_note: None,
            blocked_note: None,
            ledge_note: None,
        }
    }

    /// The Portal to the Depths in the side room's middle.
    fn depths(&self) -> PatrolPortal {
        let mut p = PatrolPortal::new(0x7E7E_9002, "Portal to the Depths", 45.0, 5.0, 0.0);
        p.cell = self.side;
        p
    }
}

fn everything() -> DungeonPatrolOptions {
    let mut o = DungeonPatrolOptions::DEFAULT;
    o.coverage = PatrolCoverage::Everything;
    o
}

fn ask_at(cell: u32, x: f64, y: f64) -> PatrolAsk {
    let mut a = PatrolAsk::new(cell, x, y, 0.0);
    a.options = everything();
    a
}

fn built(o: &PatrolOutcome) -> &DunPatrolBuild {
    match &o.result {
        Ok(b) => b,
        Err(e) => panic!("no patrol: {e:?}; {}", o.log.join(" | ")),
    }
}

fn in_cell(map: &DungeonMap, p: &PatrolPoint, cell: u32) -> bool {
    cell_at(&map.graph, Some(&map.geometry), p) == cell
}

// ── The build ───────────────────────────────────────────────────────────────────────────────

#[test]
fn a_patrol_from_the_halls_middle_starts_at_a_point_in_sight_and_its_lap_starts_there() {
    let d = Sample::new();
    let map = d.map();
    let o = try_build_dun_patrol(&ask_at(d.start(), 15.0, 15.0), Some(&map), None);
    let b = built(&o);
    assert_eq!(b.route.shape, RouteShape::Circular);
    assert_eq!(b.start_cell, d.start(), "the character's own cell");
    assert!(
        b.route.points.len() > 4,
        "a patrol: {}",
        b.route.points.len()
    );
    assert!(!b.evacuated && b.walk_out.is_none());
    let first = b.route.points[b.start_idx];
    assert!(
        map.geometry
            .sight_clear(15.0, 15.0, 0.0, first.x, first.y, first.z),
        "the first point is in sight"
    );
    assert_eq!(b.lap.len(), b.route.points.len(), "no lead-in");
    assert_eq!(
        b.lap[0].id, first.id,
        "the lap starts at the point the patrol starts at"
    );
    assert!(
        b.route.points.iter().any(|p| in_cell(&map, p, d.side)),
        "coverage Everything walks the side room"
    );
    assert!(
        o.log[0].starts_with(&format!(
            "DunNav-Patrol wp build: player cell {:08X}, start cell {:08X}, {} points, geometry on",
            d.start(),
            d.start(),
            b.route.points.len()
        )),
        "{}",
        o.log[0]
    );
    assert!(o
        .log
        .iter()
        .any(|l| l.starts_with("DunNav-Patrol wp summary:")));
    assert_eq!(b.cells, d.graph.len());
    assert!(b.mapped);
}

#[test]
fn the_servers_word_outdoors_and_no_map_build_nothing() {
    let d = Sample::new();
    let map = d.map();
    let mut ask = ask_at(d.start(), 15.0, 15.0);
    ask.patrol_off = true;
    let o = try_build_dun_patrol(&ask, Some(&map), None);
    assert_eq!(
        o.result,
        Err((DunBuildRefusal::Policy, PATROL_OFF_MESSAGE.to_owned()))
    );
    let o = try_build_dun_patrol(&ask_at(0x7E7E_0021, 15.0, 15.0), Some(&map), None);
    assert_eq!(
        o.result.unwrap_err(),
        (
            DunBuildRefusal::NotInDungeon,
            "dunnav-patrol requires you to be inside a dungeon (cell >= 0x0100).".to_owned()
        )
    );
    let o = try_build_dun_patrol(&ask_at(d.start(), 15.0, 15.0), None, None);
    assert_eq!(
        o.result.unwrap_err(),
        (
            DunBuildRefusal::Other,
            "DunNav-Patrol: dungeon graph is empty.".to_owned()
        )
    );
}

#[test]
fn a_start_on_a_hazard_walks_out_to_the_nearest_safe_cell_first() {
    let d = Sample::new();
    let map = d.map();
    let mut ask = ask_at(d.start(), 15.0, 15.0);
    ask.live_hazards.insert(d.start());
    let o = try_build_dun_patrol(&ask, Some(&map), None);
    let b = built(&o);
    assert!(b.evacuated);
    assert_ne!(b.start_cell, d.start(), "laid from a safe cell");
    let safe = &d.graph[&b.start_cell];
    let lead = b.route.points[0];
    assert!(
        (lead.x - safe.x).abs() < 1e-9 && (lead.y - safe.y).abs() < 1e-9,
        "the lead-in is that cell's middle"
    );
    assert!(
        b.lap.iter().all(|p| p.id != lead.id),
        "the lap is laid without it"
    );
    assert_eq!(b.lap.len() + 1, b.route.points.len());
    assert!(
        o.log
            .iter()
            .any(|l| l.contains(" evacuate ") && l.contains("why=start cell is a hazard")),
        "{}",
        o.log.join("\n")
    );
    assert!(o.log[0].contains(", hazards 0104"), "{}", o.log[0]);
}

#[test]
fn a_start_in_a_portals_circle_walks_out_first_and_the_lap_is_laid_without_it() {
    let d = Sample::new();
    let map = d.map();
    let mut ask = ask_at(d.side, 45.0, 6.5);
    ask.portals.push(d.depths());
    let o = try_build_dun_patrol(&ask, Some(&map), None);
    let b = built(&o);
    let out = b.walk_out.expect("a spot out of the circle");
    let p = d.depths();
    assert!(((out.x - p.x).powi(2) + (out.y - p.y).powi(2)).sqrt() >= p.radius);
    assert_eq!(
        b.route.points[b.start_idx].id, out.id,
        "the walk starts with the walk out"
    );
    assert!(b.lap.iter().all(|q| q.id != out.id), "the lap without it");
    let report = b.portal_report.as_ref().expect("a report");
    assert!(report[0].start_inside, "{}", report[0].describe());
    assert!(
        o.log
            .iter()
            .any(|l| l.starts_with("DunNav-Patrol portal 0x7E7E9002 'Portal to the Depths'")),
        "{}",
        o.log.join("\n")
    );
    for q in &b.route.points {
        let dist = ((q.x - p.x).powi(2) + (q.y - p.y).powi(2)).sqrt();
        assert!(
            dist >= PORTAL_KEEP_OUT_DEFAULT - 0.05,
            "a point {dist:.2} m from it"
        );
    }
}

#[test]
fn known_portals_none_reached_say_so() {
    let d = Sample::new();
    let map = d.map();
    let mut ask = ask_at(d.start(), 15.0, 15.0);
    // On a floor 20 m up: it changes nothing, and the build still reports it.
    let mut up = d.depths();
    up.z = 20.0;
    ask.portals.push(up);
    let o = try_build_dun_patrol(&ask, Some(&map), None);
    let b = built(&o);
    assert_eq!(b.portals.len(), 1);
    let line = o
        .log
        .iter()
        .find(|l| l.starts_with("DunNav-Patrol portal"))
        .expect("the portal's line");
    assert!(line.contains("nearest nothing on its level"), "{line}");
}

#[test]
fn lava_floors_that_shut_the_patrol_in_are_walked_this_time() {
    let d = Sample::new();
    let map = d.map();
    // Every hall cell but the start is floored with lava.
    let surface: BTreeSet<u32> = d
        .hall
        .iter()
        .flatten()
        .copied()
        .filter(|&c| c != d.start())
        .collect();
    let o = try_build_dun_patrol(&ask_at(d.start(), 15.0, 15.0), Some(&map), Some(&surface));
    let b = built(&o);
    assert!(
        o.log.iter().any(|l| l
            == &format!("DunNav-Patrol: dungeon 7E7E: keeping out of its 8 lava/acid floor cell(s) leaves 1 of {} cells reachable: walked this time (pools sighted or marked by hand still avoided).", d.graph.len())),
        "{}",
        o.log.join("\n")
    );
    assert!(b.hazards.as_ref().is_some_and(BTreeSet::is_empty), "walked");
    assert_eq!(b.surface_hazards, surface);

    // One sighted by hand is still kept out of.
    let mut ask = ask_at(d.start(), 15.0, 15.0);
    ask.stored_hazards.insert(d.hall[2][0]);
    let o = try_build_dun_patrol(&ask, Some(&map), Some(&surface));
    let b = built(&o);
    assert_eq!(
        b.hazards
            .as_ref()
            .map(|h| h.iter().copied().collect::<Vec<_>>()),
        Some(vec![d.hall[2][0]])
    );
    assert!(
        !b.route.points.iter().any(|p| in_cell(&map, p, d.side)),
        "the side room is only through the marked cell"
    );
}

// ── Stuck ───────────────────────────────────────────────────────────────────────────────────

/// In cell `a`, a metre short of its doorway into `b`.
fn at_doorway(map: &DungeonMap, a: u32, b: u32) -> (f64, f64, f64) {
    let dw = map.geometry.try_get_doorway(a, b).expect("a doorway");
    let (nx, ny) = dw.normal_from(a);
    (dw.x - nx, dw.y - ny, 0.0)
}

fn first_in(route: &LaidRoute, map: &DungeonMap, cell: u32) -> usize {
    route
        .points
        .iter()
        .position(|p| cell_at(&map.graph, Some(&map.geometry), p) == cell)
        .expect("the walk goes in there")
}

// DunExploreTests.PatrolStuckOpening: a web in the doorway into the side room.
#[test]
fn stuck_for_good_in_an_opening_closes_it_and_the_patrol_is_laid_round_it() {
    let d = Sample::new();
    let map = d.map();
    let o = try_build_dun_patrol(&ask_at(d.start(), 15.0, 15.0), Some(&map), None);
    let before = &built(&o).route;
    let to_side = first_in(before, &map, d.side);
    let at = at_doorway(&map, d.e1, d.side);
    let mut log = Vec::new();
    let things = [DoorwayThing {
        id: 0x80E0_E004,
        name: "Thick Strands".to_owned(),
        class: "Misc".to_owned(),
        x: 39.6,
        y: 5.2,
        z: 0.0,
    }];
    let found = try_find_stuck_opening(
        before,
        Some(&map),
        &BTreeSet::new(),
        0,
        to_side,
        d.e1,
        at,
        "DunNav-Patrol",
        &things,
        "",
        &mut log,
    )
    .expect("an opening to close");
    assert!(found.spot.is_none());
    assert_eq!(found.note, format!("cells {:08X} and {:08X}", d.e1, d.side));
    assert!(found.keys.contains(&edge_key(d.e1, d.side)));
    assert_eq!(found.in_doorway, vec!["Thick Strands".to_owned()]);
    assert!(
        log[0].contains("closing the opening between")
            && log[0].contains(
                "(1 closed); in it: 0x80E0E004 'Thick Strands' (Misc) 0.4 m from its middle"
            ),
        "{}",
        log[0]
    );

    let mut ask = ask_at(d.start(), 15.0, 15.0);
    ask.stuck_edges = found.keys;
    let o = try_build_dun_patrol(&ask, Some(&map), None);
    let after = built(&o);
    assert_eq!(after.route.shape, RouteShape::Circular);
    assert!(
        !after.route.points.iter().any(|p| in_cell(&map, p, d.side)),
        "its lap keeps out of the side room"
    );
}

// RynthAiPlugin.PatrolDoors (2026-12-15): a door the patrol can't open, standing in the doorway
// into the side room, has its opening closed and the lap laid round it.
#[test]
fn a_shut_door_closes_its_opening_and_the_lap_is_laid_round_it() {
    let d = Sample::new();
    let map = d.map();
    let o = try_build_dun_patrol(&ask_at(d.start(), 15.0, 15.0), Some(&map), None);
    assert!(
        built(&o).shut_openings.is_empty(),
        "no door, nothing closed"
    );
    let dw = map
        .geometry
        .try_get_doorway(d.e1, d.side)
        .expect("a doorway");
    let mut ask = ask_at(d.start(), 15.0, 15.0);
    ask.shut_doors = vec![super::super::explore_run::DoorSighting {
        id: 0x7A00_0001,
        name: "Door".to_owned(),
        cell: d.e1,
        x: dw.x,
        y: dw.y,
        z: 0.0,
        facing: None,
        open: false,
        puzzle: false,
        usable: -1,
    }];
    let o = try_build_dun_patrol(&ask, Some(&map), None);
    let after = built(&o);
    assert!(after.shut_openings.contains(&edge_key(d.e1, d.side)));
    assert!(
        !after.route.points.iter().any(|p| in_cell(&map, p, d.side)),
        "its lap keeps out of the side room"
    );
    assert!(
        o.log.iter().any(|l| l.contains("of 1 shut door(s) closed")),
        "{:?}",
        o.log
    );
}

// DunExploreTests.PluginStuckSpot: stuck in the middle of a cell, away from the doorway.
#[test]
fn stuck_for_good_away_from_the_doorway_walks_round_the_spot_ahead() {
    let d = Sample::new();
    let map = d.map();
    let o = try_build_dun_patrol(&ask_at(d.start(), 15.0, 15.0), Some(&map), None);
    let before = &built(&o).route;
    let to_side = first_in(before, &map, d.side);
    let mid = (35.0, 5.0, 0.0);
    let dw = map
        .geometry
        .try_get_doorway(d.e1, d.side)
        .expect("a doorway");
    assert!(((dw.x - mid.0).powi(2) + (dw.y - mid.1).powi(2)).sqrt() > STUCK_AT_DOORWAY_METERS);
    let mut log = Vec::new();
    let found = try_find_stuck_opening(
        before,
        Some(&map),
        &BTreeSet::new(),
        0,
        to_side,
        d.e1,
        mid,
        "DunNav-Explore",
        &[],
        "",
        &mut log,
    )
    .expect("a spot");
    let spot = found.spot.expect("a spot, no opening");
    assert!(found.keys.is_empty());
    assert_eq!(found.note, format!("a spot in cell {:08X}", d.e1));
    assert!((spot.radius - 1.0).abs() < 1e-12);
    assert!(
        log[0].contains("from the doorway on its way: walking round the spot"),
        "{}",
        log[0]
    );

    let mut ask = ask_at(d.start(), 15.0, 15.0);
    ask.stuck_spots.push(spot.clone());
    let o = try_build_dun_patrol(&ask, Some(&map), None);
    let after = built(&o);
    let pts = &after.route.points;
    for i in 0..pts.len() {
        let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
        for k in 0..=20 {
            let t = f64::from(k) / 20.0;
            let (x, y) = (a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
            let dist = ((x - spot.x).powi(2) + (y - spot.y).powi(2)).sqrt();
            assert!(
                dist >= spot.radius - 0.05,
                "the walk keeps out of the spot ({dist:.2} m)"
            );
        }
    }
    assert!(
        pts.iter().any(|p| in_cell(&map, p, d.side)),
        "and still goes into the side room"
    );
    assert!(
        after.portals.is_empty(),
        "the spot is no portal of the build"
    );
}

#[test]
fn stuck_with_the_next_points_in_its_own_cell_and_nothing_ahead_closes_nothing() {
    let mut route = LaidRoute::new(RouteShape::Once);
    let mut plog = super::super::pathfinder::PatrolLog::new();
    route.points.push(plog.point(15.0, 15.2, 0.0, false));
    let d = Sample::new();
    let map = d.map();
    let mut log = Vec::new();
    let found = try_find_stuck_opening(
        &route,
        Some(&map),
        &BTreeSet::new(),
        2,
        0,
        d.start(),
        (15.0, 15.0, 0.0),
        "DunNav-Explore",
        &[],
        " (note)",
        &mut log,
    );
    assert!(found.is_none());
    assert_eq!(
        log,
        vec![format!(
            "DunNav-Explore: stuck in cell {:08X} with the next 8 points in it too: nothing to close (note)",
            d.start()
        )]
    );
}

// ── Sight and the start on foot ────────────────────────────────────────────────────────────

/// Two 10 m rooms side by side, a 2 m doorway between them at y 4..6 in a wall at x 10.
fn two_rooms() -> (Sample, u32, u32) {
    let mut d = Sample::default();
    let a = d.cell(0.0, 0.0, 10.0, 10.0);
    let b = d.cell(10.0, 0.0, 20.0, 10.0);
    d.open_x(a, b, 10.0, 4.0, 6.0);
    d.walls.push((a, quad(10.0, 0.0, 10.0, 4.0)));
    d.walls.push((a, quad(10.0, 6.0, 10.0, 10.0)));
    (d, a, b)
}

fn route_of(points: &[(f64, f64)]) -> LaidRoute {
    let mut plog = super::super::pathfinder::PatrolLog::new();
    let mut r = LaidRoute::new(RouteShape::Circular);
    for &(x, y) in points {
        r.points.push(plog.point(x, y, 0.0, false));
    }
    r
}

#[test]
fn the_first_point_in_sight_skips_those_behind_a_wall() {
    let (d, a, _) = two_rooms();
    let map = d.map();
    let route = route_of(&[(18.0, 2.0), (12.0, 5.5), (15.0, 8.0)]);
    let geo = Some(&map.geometry);
    assert_eq!(
        find_first_line_of_sight_waypoint(&route, a, 2.0, 2.0, 0.0, usize::MAX, geo),
        (1, false)
    );
    assert_eq!(
        find_first_line_of_sight_waypoint(&route, a, 2.0, 2.0, 0.0, 1, geo),
        (0, true),
        "looking one point ahead"
    );
    assert_eq!(
        find_first_line_of_sight_waypoint(&route, a, 2.0, 2.0, 0.0, usize::MAX, None),
        (0, false),
        "no map: no look"
    );
}

#[test]
fn nothing_in_sight_starts_at_the_nearest_on_foot() {
    let (d, a, b) = two_rooms();
    let map = d.map();
    let route = route_of(&[(18.0, 2.0), (15.0, 1.0), (12.0, 1.0)]);
    let geo = Some(&map.geometry);
    assert_eq!(
        find_first_line_of_sight_waypoint(&route, a, 2.0, 2.0, 0.0, usize::MAX, geo),
        (0, true)
    );
    let walks: Vec<f64> = route
        .points
        .iter()
        .map(|p| {
            walk_length(&map.graph, geo, None, a, (2.0, 2.0, 0.0), p)
                .expect("a walk through the doorway")
        })
        .collect();
    assert!(walks.iter().all(|&w| w > 12.0 && w < 25.0), "{walks:?}");
    let same_room = walk_length(&map.graph, geo, None, b, (12.0, 8.0, 0.0), &route.points[2])
        .expect("in one room: the straight line");
    assert!((same_room - 7.0).abs() < 1e-9, "{same_room}");
    let (best, near) = walks
        .iter()
        .copied()
        .enumerate()
        .fold((0, f64::MAX), |b, (i, w)| if w < b.1 { (i, w) } else { b });
    assert_ne!(best, 0, "{walks:?}");
    let mut log = Vec::new();
    let start = patrol_start_on_foot(
        &route,
        0,
        &map.graph,
        geo,
        None,
        a,
        (2.0, 2.0, 0.0),
        &mut log,
    );
    assert_eq!(start, best);
    assert!(
        log[0]
            == format!(
                "DunNav-Patrol: no waypoint in sight from here: starting at the nearest on foot, waypoint {best} ({} m walk), not 0 (16 m off)",
                fixed(near, 0)
            ),
        "{}",
        log[0]
    );
}

#[test]
fn nearest_on_foot_compares_the_nearest_and_the_current_point() {
    let route = route_of(&[(0.0, 0.0), (1.0, 0.0), (2.0, 0.0), (30.0, 0.0)]);
    // Only the three nearest and the current one are walked.
    let mut asked = Vec::new();
    let mut walk = |p: &PatrolPoint| {
        asked.push(p.x);
        Some(100.0 - p.x)
    };
    let best = nearest_on_foot(&route, 0, 3, 0.0, 0.0, &mut walk, 3);
    assert_eq!(best, Some((3, 70.0)));
    assert_eq!(asked, vec![0.0, 1.0, 2.0, 30.0]);
    let mut none = |_: &PatrolPoint| None;
    assert_eq!(nearest_on_foot(&route, 0, 0, 0.0, 0.0, &mut none, 6), None);
}
