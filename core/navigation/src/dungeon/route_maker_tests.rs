//! RynthAi's tests of the dungeon route maker (`DunRouteTests`), on its made-up dungeon: a 3 by 3
//! hall, a corridor north to a nook with the Surface Portal, east to a side room with the Portal
//! to the Depths, and west to a room. Metres in the landblock's space, floors at 0.

use std::collections::BTreeSet;

use pyreal_primitives::Vec3;

use super::super::geometry::DungeonGeometry;
use super::super::graph::{Graph, Node};
use super::super::map::DungeonMap;
use super::super::portals::PatrolPortal;
use super::super::rooms::WALL_CLEARANCE;
use super::*;

const LB: u32 = 0x7E7E;
const SURFACE_ID: u32 = 0x7E7E_9001;
const DEPTHS_ID: u32 = 0x7E7E_9002;

fn v(x: f64, y: f64, z: f64) -> Vec3 {
    #[allow(clippy::cast_possible_truncation)]
    Vec3::new(x as f32, y as f32, z as f32)
}

fn rect(x0: f64, y0: f64, x1: f64, y1: f64, z: f64) -> Vec<Vec3> {
    vec![v(x0, y0, z), v(x1, y0, z), v(x1, y1, z), v(x0, y1, z)]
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
    c1: u32,
    c2: u32,
    nook: u32,
    side: u32,
    w1: u32,
    west: u32,
}

impl Sample {
    fn cell(&mut self, x0: f64, y0: f64, x1: f64, y1: f64, z: f64) -> u32 {
        let id = (LB << 16) | (0x0100 + self.next);
        self.next += 1;
        #[allow(clippy::cast_possible_truncation)]
        self.graph.insert(
            id,
            Node {
                cell: id,
                x: (x0 + x1) / 2.0,
                y: (y0 + y1) / 2.0,
                z: z as f32,
                neighbors: Vec::new(),
                visible: None,
                on_floor: false,
            },
        );
        self.floors.push((id, rect(x0, y0, x1, y1, z)));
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

    fn new() -> Self {
        let mut d = Self::default();
        let f = |i: usize| f64::from(u32::try_from(i).unwrap()) * 10.0;
        for i in 0..3 {
            for j in 0..3 {
                d.hall[i][j] = d.cell(f(i), f(j), f(i) + 10.0, f(j) + 10.0, 0.0);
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
        d.c1 = d.cell(12.35, 30.0, 17.65, 40.0, 0.0);
        d.c2 = d.cell(12.35, 40.0, 17.65, 50.0, 0.0);
        d.nook = d.cell(12.35, 50.0, 17.65, 54.0, 0.0);
        let (h12, c1, c2, nook) = (d.hall[1][2], d.c1, d.c2, d.nook);
        d.open_y(h12, c1, 30.0, 12.35, 17.65);
        d.open_y(c1, c2, 40.0, 12.35, 17.65);
        d.open_y(c2, nook, 50.0, 12.35, 17.65);
        let e1 = d.cell(30.0, 2.35, 40.0, 7.65, 0.0);
        d.side = d.cell(40.0, -5.0, 50.0, 15.0, 0.0);
        let (h20, side) = (d.hall[2][0], d.side);
        d.open_x(h20, e1, 30.0, 2.35, 7.65);
        d.open_x(e1, side, 40.0, 2.35, 7.65);
        d.w1 = d.cell(-10.0, 22.35, 0.0, 27.65, 0.0);
        d.west = d.cell(-25.0, 15.0, -10.0, 35.0, 0.0);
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

    fn surface(&self, name: &str) -> PatrolPortal {
        let mut p = PatrolPortal::new(SURFACE_ID, name, 15.0, 52.0, 0.0);
        p.cell = self.nook;
        p
    }

    fn depths(&self, name: &str) -> PatrolPortal {
        let mut p = PatrolPortal::new(DEPTHS_ID, name, 45.0, 5.0, 0.0);
        p.cell = self.side;
        p
    }

    fn both(&self) -> Vec<PatrolPortal> {
        vec![
            self.surface("Surface Portal"),
            self.depths("Portal to the Depths"),
        ]
    }
}

/// The world with the character at (x, y) in `cell`, `geo` whether the map's geometry is there
/// (`Sample.World`).
fn world<'a>(
    m: &'a DungeonMap,
    cell: u32,
    x: f64,
    y: f64,
    geo: bool,
    portals: Vec<PatrolPortal>,
) -> RouteWorld<'a> {
    RouteWorld {
        w: DunRouteWorld {
            landblock: 0x7E7E,
            player_cell: cell,
            start_cell: cell,
            x,
            y,
            z: 0.0,
            graph: &m.graph,
            geo: geo.then_some(&m.geometry),
            hazards: None,
            all_hazards: BTreeSet::new(),
            portals,
            wall: WALL_CLEARANCE,
            traverse_traps: false,
        },
        extras: RouteExtras::default(),
    }
}

fn build(w: &RouteWorld<'_>, t: &DunTarget) -> DunRouteBuild {
    match try_build_route(w, t) {
        Ok(b) => b,
        Err(e) => panic!("{}: not built ({e})", t.words()),
    }
}

fn seg_dist(px: f64, py: f64, a: &PatrolPoint, b: &PatrolPoint) -> f64 {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let l2 = dx * dx + dy * dy;
    let t = if l2 < 1e-12 {
        0.0
    } else {
        (((px - a.x) * dx + (py - a.y) * dy) / l2).clamp(0.0, 1.0)
    };
    ((a.x + dx * t - px).powi(2) + (a.y + dy * t - py).powi(2)).sqrt()
}

/// The nearest any point and leg of a walk comes to (x, y) (`Nearest`).
fn nearest(pts: &[PatrolPoint], x: f64, y: f64) -> f64 {
    let mut best = f64::MAX;
    for (i, p) in pts.iter().enumerate() {
        best = best.min(((p.x - x).powi(2) + (p.y - y).powi(2)).sqrt());
        if let Some(q) = pts.get(i + 1) {
            best = best.min(seg_dist(x, y, p, q));
        }
    }
    best
}

fn pts(p: &[PatrolPoint]) -> String {
    p.iter()
        .map(|p| format!("({:.1},{:.1})", p.x, p.y))
        .collect::<Vec<_>>()
        .join(" ")
}

// ── Routes ──────────────────────────────────────────────────────────────────────────────────

#[test]
fn to_the_exit_stops_at_its_edge_and_a_portal_step_uses_it() {
    let d = Sample::new();
    let m = d.map();
    let w = world(&m, d.start(), 15.0, 15.0, true, d.both());
    let b = build(&w, &DunTarget::Exit);
    assert_eq!(
        b.portal.as_ref().map(|p| p.name.as_str()),
        Some("Surface Portal")
    );
    assert_eq!(b.why, "named like an exit");
    assert!((b.points[0].x - 15.0).abs() < 1e-6 && (b.points[0].y - 15.0).abs() < 1e-6);
    let step = b.portal_step.as_ref().expect("a portal step at the end");
    assert_eq!(step.name, "Surface Portal");
    assert_eq!(step.class, PORTAL_OBJECT_CLASS);
    assert_eq!(
        step.portal,
        (15.0, 52.0, 0.0),
        "the step keeps the portal's place"
    );
    let last = b.points[b.points.len() - 1];
    assert_eq!(
        (step.at.0, step.at.1),
        (last.x, last.y),
        "used from where the walk stops"
    );
    let r = d.surface("Surface Portal").radius;
    let end = ((last.x - 15.0).powi(2) + (last.y - 52.0).powi(2)).sqrt();
    assert!(
        end >= r - 0.05 && end <= r + 0.5,
        "the walk stops at the edge ({end:.2} m, keep-out {r} m)"
    );
    assert!(
        nearest(&b.points, 15.0, 52.0) >= r - 0.05,
        "nothing walked comes inside: {}",
        pts(&b.points)
    );
    assert!(
        b.points
            .iter()
            .any(|p| p.y > 30.0 && p.y < 50.0 && (p.x - 15.0).abs() < 1.0),
        "up the north corridor on its centre line: {}",
        pts(&b.points)
    );
    assert!(
        nearest(&b.points, 45.0, 5.0) >= d.depths("x").radius,
        "nowhere near the other portal"
    );
    assert_eq!(b.start_cell, d.start());
    assert_eq!(b.goal_cell, d.nook, "the nook the portal is in");
    assert!(
        b.doorways >= 2,
        "lined up on the corridor's doorways ({})",
        b.doorways
    );
    assert!(
        b.meters > 30.0 && b.meters < 45.0,
        "about the walk's length ({:.1} m)",
        b.meters
    );
    assert!(
        b.notes.iter().any(|n| n.contains("2 portals known")),
        "{:?}",
        b.notes
    );
    assert!(
        b.target_text.contains("the exit portal 'Surface Portal'"),
        "{}",
        b.target_text
    );
}

#[test]
fn the_exit_is_picked_by_its_destination_its_name_where_you_came_in_or_as_the_only_portal() {
    let d = Sample::new();
    let m = d.map();
    for name in [
        "Exit Portal",
        "Portal Out",
        "Leave the Hive",
        "Return to the Surface",
    ] {
        let w = world(
            &m,
            d.start(),
            15.0,
            15.0,
            true,
            vec![d.surface(name), d.depths("Portal to the Depths")],
        );
        assert_eq!(
            exit_candidates(&w)[0].0.name,
            name,
            "'{name}' is named like an exit"
        );
    }
    assert!(!exit_words("Portal to Outpost"), "'Outpost' isn't 'out'");
    assert!(!exit_words("Shoutout Portal"), "nor 'Shoutout'");

    let mut plain = world(
        &m,
        d.start(),
        15.0,
        15.0,
        true,
        vec![
            d.surface("Portal to the Hub"),
            d.depths("Portal to the Depths"),
        ],
    );
    assert!(
        exit_candidates(&plain).is_empty(),
        "no name, no arrival: no exit"
    );
    let err = try_build_route(&plain, &DunTarget::Exit).unwrap_err();
    assert!(
        err.contains("can't tell which portal is the exit")
            && err.contains("'Portal to the Hub'")
            && err.contains("'Portal to the Depths'"),
        "it lists the portals known: {err}"
    );
    plain.extras.arrival = Some((d.side, 43.0, 0.0, 0.0));
    let c = exit_candidates(&plain);
    assert_eq!(
        c[0].0.name, "Portal to the Depths",
        "came in by the side room"
    );
    assert_eq!(c[0].2, "the portal nearest where you came in");
    plain.extras.arrival = Some((d.west, -17.5, 25.0, 0.0));
    assert!(
        exit_candidates(&plain).is_empty(),
        "came in 42 m and 66 m from them: neither within 40 m"
    );

    let mut dest = world(
        &m,
        d.start(),
        15.0,
        15.0,
        true,
        vec![d.surface("Exit Portal"), d.depths("Portal to Holtburg")],
    );
    dest.extras
        .destinations
        .insert(DEPTHS_ID, "42.1N, 33.6E".into());
    let c = exit_candidates(&dest);
    assert_eq!(
        c[0].0.name, "Portal to Holtburg",
        "a destination on the landscape beats a name"
    );
    assert!(c[0].2.contains("42.1N, 33.6E"));

    let one = world(
        &m,
        d.start(),
        15.0,
        15.0,
        true,
        vec![d.depths("Portal to the Hub")],
    );
    assert_eq!(exit_candidates(&one)[0].2, "the only portal known here");
    let wreck = world(
        &m,
        d.start(),
        15.0,
        15.0,
        true,
        vec![d.depths("Destroyed Exit Portal")],
    );
    assert!(
        exit_candidates(&wreck).is_empty(),
        "a destroyed portal is never the exit"
    );
}

#[test]
fn to_a_portal_by_name_exact_else_contained_the_nearest_of_several() {
    let d = Sample::new();
    let m = d.map();
    let w = world(&m, d.start(), 15.0, 15.0, true, d.both());
    let b = build(&w, &DunTarget::Portal("depths".into()));
    assert_eq!(b.portal.as_ref().unwrap().name, "Portal to the Depths");
    assert_eq!(b.why, "its name has 'depths' in it");
    assert!(b.portal_step.is_some());
    assert_eq!(b.goal_cell, d.side);
    let last = b.points[b.points.len() - 1];
    let r = d.depths("x").radius;
    assert!(
        last.x < 45.0 - r + 0.1 && last.x > 38.0,
        "stops west of it, coming in by the doorway ({:.1}, {:.1})",
        last.x,
        last.y
    );
    assert!(
        nearest(&b.points, 15.0, 52.0) >= d.surface("x").radius,
        "the other portal kept out of"
    );

    let exact = build(&w, &DunTarget::Portal("SURFACE PORTAL".into()));
    assert_eq!(exact.portal.as_ref().unwrap().name, "Surface Portal");
    assert_eq!(exact.why, "", "nothing to explain");

    let two = world(
        &m,
        d.start(),
        15.0,
        15.0,
        true,
        vec![
            d.surface("Portal to the Depths"),
            d.depths("Portal to the Depths"),
        ],
    );
    let near = build(&two, &DunTarget::Portal("Portal to the Depths".into()));
    assert_eq!(
        near.portal.as_ref().unwrap().id,
        DEPTHS_ID,
        "two of that name: the nearer"
    );
    assert!(near.why.starts_with("2 portals match"), "{}", near.why);

    let err = try_build_route(&w, &DunTarget::Portal("Lifestone".into())).unwrap_err();
    assert!(
        err.contains("no portal named 'Lifestone'") && err.contains("'Surface Portal'"),
        "{err}"
    );
}

#[test]
fn to_a_spot_ends_on_it_and_a_spot_outside_is_refused() {
    let d = Sample::new();
    let m = d.map();
    let w = world(&m, d.start(), 15.0, 15.0, true, d.both());
    let b = build(&w, &DunTarget::Position(-17.5, 25.0, 0.0));
    let end = b.points[b.points.len() - 1];
    assert!(b.portal_step.is_none());
    assert!((end.x + 17.5).abs() < 1e-6 && (end.y - 25.0).abs() < 1e-6 && end.z.abs() < 1e-9);
    assert_eq!(b.goal_cell, d.west);
    let through = b.points.windows(2).any(|l| {
        let (ax, bx) = (l[0].x, l[1].x);
        if (ax + 5.0) * (bx + 5.0) > 0.0 || (bx - ax).abs() < 1e-9 {
            return false;
        }
        let y = l[0].y + (l[1].y - l[0].y) * (-5.0 - ax) / (bx - ax);
        (y - 25.0).abs() < 0.5
    });
    assert!(
        through,
        "through the west corridor on its centre line: {}",
        pts(&b.points)
    );
    assert!(
        b.target_text.contains("(-17.5, 25, 0)"),
        "{}",
        b.target_text
    );

    let err = try_build_route(&w, &DunTarget::Position(500.0, 500.0, 0.0)).unwrap_err();
    assert!(err.contains("isn't inside this dungeon"), "{err}");

    let here = build(&w, &DunTarget::Position(18.0, 12.0, 0.0));
    assert_eq!(
        here.points.len(),
        2,
        "its own cell: the straight walk: {}",
        pts(&here.points)
    );
}

#[test]
fn to_a_room_by_number_and_to_the_farthest_spot_on_foot() {
    let d = Sample::new();
    let m = d.map();
    let w = world(&m, d.start(), 15.0, 15.0, true, d.both());
    let rooms = build_rooms(&m.graph, &m.geometry, None, true);
    assert_eq!(
        rooms.cells[rooms.room_of[&d.start()]].len(),
        9,
        "the hall is one room"
    );
    let side = rooms.room_of[&d.side];
    let b = build(&w, &DunTarget::Room(side));
    assert_eq!(b.room, Some(side));
    assert_eq!(b.goal_cell, d.side);
    let end = b.points[b.points.len() - 1];
    let dd = ((end.x - 45.0).powi(2) + (end.y - 5.0).powi(2)).sqrt();
    assert!(
        dd >= d.depths("x").radius - 0.05,
        "the middle is in the portal's reach: the end moved out ({dd:.2} m)"
    );
    assert!(
        b.left_out
            .iter()
            .any(|l| l.contains("kept out of portal 'Portal to the Depths'")),
        "{:?}",
        b.left_out
    );
    let err = try_build_route(&w, &DunTarget::Room(rooms.cells.len())).unwrap_err();
    assert!(
        err.contains(&format!("rooms are 0 to {}", rooms.cells.len() - 1)),
        "{err}"
    );
    let no_map = world(&m, d.start(), 15.0, 15.0, false, d.both());
    let err = try_build_route(&no_map, &DunTarget::Room(0)).unwrap_err();
    assert!(err.contains("isn't loaded yet"), "{err}");

    let (far, walk) = farthest_cell(&m.graph, d.start(), None).unwrap();
    assert_eq!(
        far, d.west,
        "the west room is the farthest on foot ({walk:.1} m)"
    );
    assert!((walk - 42.5).abs() < 0.01, "10 + 10 + 10 + 12.5: {walk}");
    let f = build(&w, &DunTarget::Far);
    assert_eq!(f.goal_cell, d.west);
    assert!(
        f.target_text.contains("farthest spot on foot"),
        "{}",
        f.target_text
    );
    let lava = BTreeSet::from([d.w1]);
    assert_eq!(
        farthest_cell(&m.graph, d.start(), Some(&lava)).unwrap().0,
        d.side,
        "the west corridor lava: the side room"
    );
}

#[test]
fn lava_a_drop_no_portal_and_no_map_are_said_as_such() {
    let mut d = Sample::new();
    let m = d.map();
    let mut w = world(&m, d.start(), 15.0, 15.0, true, d.both());
    w.w.hazards = Some(BTreeSet::from([d.c1]));
    let err = try_build_route(&w, &DunTarget::Exit).unwrap_err();
    assert!(err.contains("through lava/acid cells"), "{err}");
    w.w.hazards = Some(BTreeSet::from([d.nook]));
    let into = build(&w, &DunTarget::Exit);
    assert_eq!(into.goal_cell, d.nook, "the goal itself may be one");
    assert!(
        into.left_out
            .iter()
            .any(|l| l.contains("1 lava/acid cell kept out of")),
        "{:?}",
        into.left_out
    );

    // A pit 10 m below the second corridor: reached only by a drop.
    let pit = d.cell(12.35, 42.0, 17.65, 48.0, -10.0);
    let c2 = d.c2;
    d.graph.get_mut(&c2).unwrap().neighbors.push(pit);
    d.graph.get_mut(&pit).unwrap().neighbors.push(c2);
    let pm = d.map();
    let dw = world(&pm, d.start(), 15.0, 15.0, true, d.both());
    let err = try_build_route(&dw, &DunTarget::Position(15.0, 45.0, -10.0)).unwrap_err();
    assert!(err.contains("only reached by a drop"), "{err}");

    let none = world(&m, d.start(), 15.0, 15.0, true, Vec::new());
    let err = try_build_route(&none, &DunTarget::Exit).unwrap_err();
    assert!(
        err.contains("no portal is known in this dungeon yet"),
        "{err}"
    );
    let err = try_build_route(&none, &DunTarget::Portal("x".into())).unwrap_err();
    assert!(err.contains("knows no portal"), "{err}");

    let no_map = build(
        &world(&m, d.start(), 15.0, 15.0, false, d.both()),
        &DunTarget::Exit,
    );
    assert!(
        no_map
            .notes
            .iter()
            .any(|n| n.contains("dungeon map isn't loaded yet")),
        "{:?}",
        no_map.notes
    );
    assert!(
        no_map.portal_step.is_some(),
        "still a portal step at the end"
    );
    assert!(
        nearest(&no_map.points, 15.0, 52.0) >= d.surface("x").radius - 0.05,
        "and still stops at the circle"
    );

    let mut explored = world(&m, d.start(), 15.0, 15.0, true, d.both());
    explored.extras.explored = Some(0.35);
    let e = build(&explored, &DunTarget::Far);
    assert!(
        e.notes
            .iter()
            .any(|n| n.contains("35% of this dungeon's floor explored")),
        "{:?}",
        e.notes
    );
}

#[test]
fn a_route_that_passes_another_portal_is_bent_round_it() {
    let d = Sample::new();
    let m = d.map();
    let w = world(&m, d.side, 49.0, 5.0, true, d.both());
    let b = build(&w, &DunTarget::Exit);
    let r = d.depths("x").radius;
    assert!(
        nearest(&b.points, 45.0, 5.0) >= r - 0.05,
        "bent round the Depths portal: {}",
        pts(&b.points)
    );
    assert!(
        b.left_out
            .iter()
            .any(|l| l.contains("kept out of portal 'Portal to the Depths'")),
        "{:?}",
        b.left_out
    );
    assert_eq!(
        b.portal_step.as_ref().unwrap().name,
        "Surface Portal",
        "and on to the exit"
    );
}

// ── Info ────────────────────────────────────────────────────────────────────────────────────

/// A route's points in metres from the world's corner, as a saved file holds them.
fn info_of(b: &DunRouteBuild) -> Vec<InfoPoint> {
    let (ox, oy) = (f64::from(0x7E_u32) * 192.0, f64::from(0x7E_u32) * 192.0);
    let mut v: Vec<InfoPoint> = b
        .points
        .iter()
        .map(|p| InfoPoint {
            kind: StepKind::Point,
            x: ox + p.x,
            y: oy + p.y,
            z: p.z,
        })
        .collect();
    if let Some(s) = &b.portal_step {
        v.push(InfoPoint {
            kind: StepKind::Portal,
            x: ox + s.at.0,
            y: oy + s.at.1,
            z: s.at.2,
        });
    }
    v
}

#[test]
fn info_says_points_length_cells_landblock_and_whether_it_is_this_dungeons() {
    let d = Sample::new();
    let m = d.map();
    let w = world(&m, d.start(), 15.0, 15.0, true, d.both());
    let exit = build(&w, &DunTarget::Exit);
    let points = info_of(&exit);
    let graph_of = |lb: u16| (u32::from(lb) == LB).then(|| m.graph.clone());
    let is_dungeon = |lb: u16| Some(u32::from(lb) == LB);
    let info = describe_route(&points, false, d.start(), graph_of, is_dungeon);
    assert_eq!(info.points, points.len());
    assert_eq!(
        info.waypoints,
        points.len() - 1,
        "all but the portal step are walked"
    );
    assert_eq!(info.steps["portal"], 1);
    assert!((info.meters - exit.meters).abs() < 1e-6, "its length");
    assert_eq!(info.landblock, Some(0x7E7E));
    assert_eq!(info.dungeon, Some(true));
    assert_eq!(info.for_this_dungeon, "yes");
    assert_eq!(info.points_here, info.waypoints);
    assert!(info.cells.unwrap() >= 2);
    assert_eq!(info.start_cell, d.start());
    assert_eq!(
        info.end_cell, d.c2,
        "the walk stops at the portal's reach, before the nook"
    );

    // From another dungeon, 7E7F, with its own cells: not this one's.
    let other: Graph = [(
        0x7E7F_0105,
        Node {
            cell: 0x7E7F_0105,
            x: 50.0,
            y: 100.0,
            z: 0.0,
            neighbors: Vec::new(),
            visible: None,
            on_floor: false,
        },
    )]
    .into_iter()
    .collect();
    let elsewhere = describe_route(
        &points,
        false,
        0x7E7F_0105,
        |lb| match lb {
            0x7E7F => Some(other.clone()),
            _ => graph_of(lb),
        },
        |lb| Some(matches!(lb, 0x7E7E | 0x7E7F)),
    );
    assert_eq!(elsewhere.for_this_dungeon, "no");
    assert_eq!(
        elsewhere.landblock,
        Some(0x7E7E),
        "and it says where it was made"
    );
    assert!(
        elsewhere
            .notes
            .iter()
            .any(|n| n.contains("made in landblock 7E7E; you are in 7E7F")),
        "{:?}",
        elsewhere.notes
    );

    let outside = describe_route(&points, false, 0xA9B4_0021, graph_of, is_dungeon);
    assert_eq!(outside.for_this_dungeon, "unknown");
    assert_eq!(
        outside.cells, info.cells,
        "its own landblock still described"
    );

    // Points outside their dungeon's own square: the west room is in 7D7E's.
    let west = build(&w, &DunTarget::Position(-17.5, 25.0, 0.0));
    let wi = describe_route(&info_of(&west), false, 0xA9B4_0021, graph_of, is_dungeon);
    assert!(wi.landblocks.contains(&0x7D7E), "{:04X?}", wi.landblocks);
    assert_eq!(wi.landblock, Some(0x7E7E), "but it is 7E7E's route");
    assert_eq!(wi.dungeon, Some(true));
    assert!(wi.cells.unwrap() >= 2 && wi.end_cell == d.west);

    // A lap: the closing leg counts.
    let mut log = PatrolLog::new();
    let lap = [
        log.point(5.0, 5.0, 0.0, false),
        log.point(25.0, 5.0, 0.0, false),
        log.point(25.0, 25.0, 0.0, false),
    ];
    assert!((route_meters(&lap, true) - (40.0 + 800.0_f64.sqrt())).abs() < 1e-6);
}

// ── Words ───────────────────────────────────────────────────────────────────────────────────

fn words(s: &str) -> Vec<String> {
    s.split_whitespace().map(str::to_owned).collect()
}

#[test]
fn the_target_words() {
    assert_eq!(DunTarget::parse_words(&words("exit")), Ok(DunTarget::Exit));
    assert_eq!(DunTarget::parse_words(&words("FAR")), Ok(DunTarget::Far));
    assert_eq!(
        DunTarget::parse_words(&words("portal Portal to the Depths")),
        Ok(DunTarget::Portal("Portal to the Depths".into()))
    );
    assert_eq!(
        DunTarget::parse_words(&words("110.5 -3.25 -24")),
        Ok(DunTarget::Position(110.5, -3.25, -24.0))
    );
    assert_eq!(
        DunTarget::parse_words(&words("[110.5, -3.25, -24]")),
        Ok(DunTarget::Position(110.5, -3.25, -24.0))
    );
    assert_eq!(
        DunTarget::parse_words(&words("room 3")),
        Ok(DunTarget::Room(3))
    );
    assert!(DunTarget::parse_words(&words("1 2"))
        .unwrap_err()
        .contains("three numbers"));
    assert!(DunTarget::parse_words(&words("room -1")).is_err());
    assert!(DunTarget::parse_words(&words("portal"))
        .unwrap_err()
        .contains("needs the portal's name"));
    assert!(DunTarget::parse_words(&words("the moon"))
        .unwrap_err()
        .contains("isn't a target"));
    assert_eq!(
        DunTarget::parse_words(&[]).unwrap_err(),
        "no target after \"to\""
    );
    assert_eq!(
        DunTarget::Position(110.5, -3.0, 0.25).words(),
        "110.5 -3 0.25"
    );
    assert!(landscape_coords("Destination: 42.1N, 33.6E"));
    assert!(landscape_coords("12S 7W"));
    assert!(!landscape_coords("Holtburg"));
}
