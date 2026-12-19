//! The patrol and the walk to somewhere laid on the floor map, on the small dungeon of
//! [`super::super::floor_map`]'s tests: a room at 0, a ramp up to a room at 5, and a room 6 m
//! under the first, its opening a drop.

use std::collections::BTreeSet;

use super::{floor_way, route_z};
use crate::dungeon::floor_map::tests::{dungeon, dungeon_polys, OPENINGS};
use crate::dungeon::floor_map::FloorMap;
use crate::dungeon::geometry::DungeonGeometry;
use crate::dungeon::graph::{is_drop_edge, Graph, Node};
use crate::dungeon::pathfinder::{build_patrol_route, LaidRoute, PatrolLog, PatrolPoint};
use crate::dungeon::portals::PatrolPortal;

fn node(cell: u32, x: f64, y: f64, z: f32, neighbors: &[u32]) -> Node {
    Node {
        cell,
        x,
        y,
        z,
        neighbors: neighbors.to_vec(),
        visible: None,
        on_floor: false,
    }
}

/// The cells of the dungeon, joined as its openings say: 2's origin is `ramp_z` up.
fn cells(ramp_z: f32) -> Graph {
    [
        node(1, 5.0, 5.0, 0.0, &[2, 4]),
        node(2, 15.0, 5.0, ramp_z, &[1, 3]),
        node(3, 25.0, 5.0, 5.0, &[2]),
        node(4, 5.0, 15.0, -6.0, &[1]),
    ]
    .into_iter()
    .map(|n| (n.cell, n))
    .collect()
}

fn geo_of(graph: &Graph) -> DungeonGeometry {
    let mut geo = DungeonGeometry::default();
    geo.set_floor_map(Some(dungeon(&[])));
    geo.set_whole_graph(graph);
    geo
}

fn lap(
    graph: &Graph,
    geo: &DungeonGeometry,
    portals: &[PatrolPortal],
    log: &mut PatrolLog,
) -> LaidRoute {
    build_patrol_route(
        graph,
        1,
        None,
        Some(geo),
        None,
        portals,
        Some((5.0, 5.0, 0.0)),
        log,
    )
}

/// The floor's height at `x` along the dungeon's middle.
fn floor_at(x: f64) -> f64 {
    if x <= 10.0 {
        0.0
    } else if x >= 20.0 {
        5.0
    } else {
        (x - 10.0) / 2.0
    }
}

fn on_the_floor(p: &PatrolPoint) {
    assert!(
        (p.z - route_z(floor_at(p.x))).abs() < 0.05,
        "({:.2}, {:.2}, {:.2}) is on the floor",
        p.x,
        p.y,
        p.z
    );
    assert!(
        p.y < 10.0,
        "({:.2}, {:.2}) is never in the room under the drop",
        p.x,
        p.y
    );
}

#[test]
fn the_lap_is_laid_on_the_floor_up_the_ramp_and_never_over_the_drop() {
    let graph = cells(2.5);
    let geo = geo_of(&graph);
    let mut log = PatrolLog::new();
    let route = lap(&graph, &geo, &[], &mut log);
    let note = log.main_route_note.clone().unwrap_or_default();
    assert!(note.starts_with("floor map: "), "{note}");
    assert!(note.contains("3 of 4 cells can be walked to"), "{note}");
    assert!(route.points.len() >= 2, "{:?}", route.points);
    for p in &route.points {
        on_the_floor(p);
    }
    assert!(
        route.points.iter().any(|p| p.z > 4.9),
        "the upper room is gone to"
    );
    // Every leg, round to the first again, is a walk on the floor.
    let map = geo.floor_map().expect("the map");
    let n = route.points.len();
    for i in 0..n {
        let (a, b) = (route.points[i], route.points[(i + 1) % n]);
        let (sa, sb) = (
            map.stand(a.x, a.y, a.z, 1.0, 0.5).expect("a stood on"),
            map.stand(b.x, b.y, b.z, 1.0, 0.5).expect("b stood on"),
        );
        assert!(map.path(sa, sb, 1.0, None).is_some(), "{a:?} to {b:?}");
    }
    // The lap starts nearest the character, in its own room.
    assert!(route.points[0].x < 10.0, "{:?}", route.points[0]);
    // The stops and the corners between them are noted.
    let kinds: BTreeSet<String> = route
        .points
        .iter()
        .filter_map(|p| log.info(p).map(|i| i.kind.clone()))
        .collect();
    assert!(kinds.contains("stop"), "{kinds:?}");
}

#[test]
fn turned_off_the_lap_is_laid_on_the_cells_their_heights_the_floors() {
    // The ramp's origin a metre and a half over its floor, as a cell's origin can be.
    let graph = cells(4.0);
    let geo = geo_of(&graph);
    let mut log = PatrolLog::new();
    log.floor_patrol_enabled = false;
    let route = lap(&graph, &geo, &[], &mut log);
    let note = log.main_route_note.clone().unwrap_or_default();
    assert!(!note.starts_with("floor map"), "{note}");
    assert!(!route.points.is_empty());
    // The cells' lap goes down to the room under the drop too (its opening reads as a slope of
    // 31 degrees between the origins): the floor map's lap doesn't, above.
    for p in &route.points {
        let floor = if p.y >= 10.0 { -6.0 } else { floor_at(p.x) };
        assert!(
            (p.z - route_z(floor)).abs() < 0.3,
            "({:.2}, {:.2}, {:.2}) is put on the floor at {floor:.2}",
            p.x,
            p.y,
            p.z
        );
    }
}

#[test]
fn a_portal_is_kept_out_of_on_its_level_and_reported() {
    let graph = cells(2.5);
    let geo = geo_of(&graph);
    let portal = PatrolPortal {
        id: 7,
        name: "a portal".to_owned(),
        cell: 3,
        x: 27.0,
        y: 5.0,
        z: 5.0,
        radius: 2.0,
        trap: false,
    };
    let mut log = PatrolLog::new();
    let route = lap(&graph, &geo, std::slice::from_ref(&portal), &mut log);
    assert!(
        route.points.iter().any(|p| p.z > 4.9),
        "the upper room is still gone to"
    );
    for p in &route.points {
        let d = ((p.x - portal.x).powi(2) + (p.y - portal.y).powi(2)).sqrt();
        assert!(
            d >= 2.0,
            "({:.2}, {:.2}) is {d:.2} m from the portal",
            p.x,
            p.y
        );
    }
    let reports = log.last_portal_avoidance.expect("a report");
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].laid, 1);
    assert!(reports[0].nearest >= 2.0, "{}", reports[0].nearest);
}

#[test]
fn an_opening_the_patrol_has_closed_is_kept_out_of_on_the_floor_too() {
    let whole = cells(2.5);
    let geo = geo_of(&whole);
    let mut graph = whole.clone();
    for (a, b) in [(2, 3), (3, 2)] {
        if let Some(n) = graph.get_mut(&a) {
            n.neighbors.retain(|&x| x != b);
        }
    }
    let mut log = PatrolLog::new();
    let route = lap(&graph, &geo, &[], &mut log);
    assert!(!route.points.is_empty());
    assert!(
        route.points.iter().all(|p| p.x < 20.0),
        "nothing past the closed opening: {:?}",
        route.points
    );
}

#[test]
fn without_a_floor_map_the_lap_is_as_before() {
    let graph = cells(2.5);
    let geo = DungeonGeometry::default();
    let mut on = PatrolLog::new();
    let mut off = PatrolLog::new();
    off.floor_patrol_enabled = false;
    let a = lap(&graph, &geo, &[], &mut on);
    let b = lap(&graph, &geo, &[], &mut off);
    let xyz = |r: &LaidRoute| r.points.iter().map(|p| (p.x, p.y, p.z)).collect::<Vec<_>>();
    assert_eq!(xyz(&a), xyz(&b));
    assert_eq!(on.main_route_note, off.main_route_note);
}

#[test]
fn the_walk_to_somewhere_goes_up_the_ramp_on_its_floor() {
    let graph = cells(2.5);
    let geo = geo_of(&graph);
    let mut log = PatrolLog::new();
    let way = floor_way(
        &graph,
        1,
        None,
        Some(&geo),
        1.0,
        &[],
        (2.0, 2.0, 0.0),
        (25.0, 8.0, 5.0),
        false,
        &mut log,
    )
    .expect("a way");
    assert!(!way.is_empty(), "round the ramp's mouth");
    for p in &way {
        on_the_floor(p);
    }
    // Not to the room under the drop, nor with no map.
    assert!(floor_way(
        &graph,
        1,
        None,
        Some(&geo),
        1.0,
        &[],
        (2.0, 2.0, 0.0),
        (5.0, 15.0, -6.0),
        false,
        &mut log
    )
    .is_none());
    assert!(floor_way(
        &graph,
        1,
        None,
        Some(&DungeonGeometry::default()),
        1.0,
        &[],
        (2.0, 2.0, 0.0),
        (25.0, 8.0, 5.0),
        false,
        &mut log
    )
    .is_none());
}

#[test]
fn two_cells_the_floor_map_joined_are_never_a_drop() {
    let mut a = node(1, 0.0, 0.0, 0.0, &[2]);
    let mut b = node(2, 0.5, 0.0, 3.0, &[1]);
    assert!(is_drop_edge(&a, &b), "3 m over half a metre");
    a.on_floor = true;
    assert!(is_drop_edge(&a, &b), "only one of them on the floor map");
    b.on_floor = true;
    assert!(!is_drop_edge(&a, &b), "both: the floor joins them");
}

#[test]
fn the_floor_map_is_built_when_first_asked_for() {
    use crate::dungeon::floor_map::FloorInput;
    let polys = dungeon_polys(&[]);
    let mut geo = DungeonGeometry::default();
    assert!(geo.floor_map().is_none(), "nothing to build it from");
    geo.set_floor_input(FloorInput {
        polys: polys.clone(),
        objects: Vec::new(),
        openings: OPENINGS.to_vec(),
    });
    let a = geo.floor_map().expect("built");
    let b = geo.floor_map().expect("kept");
    assert!(std::sync::Arc::ptr_eq(&a, &b), "built once");
    let direct = FloorMap::build(
        polys.iter().map(|(c, v)| (*c, v.as_slice())),
        std::iter::empty(),
        OPENINGS,
    )
    .expect("built");
    assert_eq!(a.count(), direct.count());
}
