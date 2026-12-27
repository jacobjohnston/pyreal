//! RynthAi's own tests of the explore, ported from the made-up dungeon parts of
//! `DunExploreTests.cs`, and the rules of the explore's run state its plugin tests go through. The
//! dungeon is `DunRouteTests.Sample`: a 3 by 3 hall of 10 m cells, a corridor north to a nook with
//! the Surface Portal, east to a side room with the Portal to the Depths, and west to a room. Metres
//! in the landblock's space, floors at 0.

use std::collections::BTreeSet;

use pyreal_primitives::Vec3;

use super::explore::{build_explore_route, door_openings, doorway_at, ExplorePlan};
use super::explore_run::{
    dun_explore_info_json, dun_explore_status, is_door_object, lever_name, lever_position,
    lever_walk, lever_watch, named_like_web, parse_lever_args, rebuild_why, resume_check,
    shut_door_why, took, try_parse_id, DoorSight, DoorSighting, DunExploreRun, DunExploreState,
    ExploreDoor, ExploreDoors, ExploreObjectClass, LeverArgs, LeverArgsError, LeverPhase,
    LeverWalk, LeverWatch, ResumeCheck, LEVER_ERRAND_MAX_MS,
};
use super::geometry::{edge_key, DungeonGeometry};
use super::graph::{Graph, Node};
use super::pathfinder::{cell_at_xyz, PatrolLog, PatrolPoint};
use super::portals::{nearest_approach, without_openings, PatrolPortal};
use super::RouteShape;

const LB: u32 = 0x7E7E;
const SURFACE_ID: u32 = 0x7E7E_9001;
const DEPTHS_ID: u32 = 0x7E7E_9002;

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

fn f(i: usize) -> f64 {
    f64::from(u32::try_from(i).unwrap())
}

/// `DunRouteTests.Sample`.
struct Sample {
    graph: Graph,
    portals: Vec<(u32, Vec<Vec3>)>,
    floors: Vec<(u32, Vec<Vec3>)>,
    next: u32,
    hall: [[u32; 3]; 3],
    c1: u32,
    nook: u32,
    e1: u32,
    side: u32,
    w1: u32,
    west: u32,
}

impl Sample {
    fn cell(&mut self, x0: f64, y0: f64, x1: f64, y1: f64) -> u32 {
        let id = self.next;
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

    fn new() -> Self {
        let mut d = Self {
            graph: Graph::new(),
            portals: Vec::new(),
            floors: Vec::new(),
            next: (LB << 16) | 0x0100,
            hall: [[0; 3]; 3],
            c1: 0,
            nook: 0,
            e1: 0,
            side: 0,
            w1: 0,
            west: 0,
        };
        for i in 0..3 {
            for j in 0..3 {
                let (x, y) = (f(i) * 10.0, f(j) * 10.0);
                d.hall[i][j] = d.cell(x, y, x + 10.0, y + 10.0);
            }
        }
        for i in 0..3 {
            for j in 0..3 {
                let (x, y) = (f(i) * 10.0, f(j) * 10.0);
                if i < 2 {
                    d.open_x(d.hall[i][j], d.hall[i + 1][j], x + 10.0, y, y + 10.0);
                }
                if j < 2 {
                    d.open_y(d.hall[i][j], d.hall[i][j + 1], y + 10.0, x, x + 10.0);
                }
            }
        }
        d.c1 = d.cell(12.35, 30.0, 17.65, 40.0);
        let c2 = d.cell(12.35, 40.0, 17.65, 50.0);
        d.nook = d.cell(12.35, 50.0, 17.65, 54.0);
        d.open_y(d.hall[1][2], d.c1, 30.0, 12.35, 17.65);
        d.open_y(d.c1, c2, 40.0, 12.35, 17.65);
        d.open_y(c2, d.nook, 50.0, 12.35, 17.65);
        d.e1 = d.cell(30.0, 2.35, 40.0, 7.65);
        d.side = d.cell(40.0, -5.0, 50.0, 15.0);
        d.open_x(d.hall[2][0], d.e1, 30.0, 2.35, 7.65);
        d.open_x(d.e1, d.side, 40.0, 2.35, 7.65);
        d.w1 = d.cell(-10.0, 22.35, 0.0, 27.65);
        d.west = d.cell(-25.0, 15.0, -10.0, 35.0);
        d.open_x(d.w1, d.hall[0][2], 0.0, 22.35, 27.65);
        d.open_x(d.west, d.w1, -10.0, 22.35, 27.65);
        d
    }

    fn start(&self) -> u32 {
        self.hall[1][1]
    }

    fn geo(&self) -> DungeonGeometry {
        DungeonGeometry::build(&self.graph, &self.portals, &self.floors, &[])
    }

    fn mid(&self, cell: u32) -> (f64, f64, f64) {
        let n = &self.graph[&cell];
        (n.x, n.y, f64::from(n.z))
    }

    fn surface(&self) -> PatrolPortal {
        let mut p = PatrolPortal::new(SURFACE_ID, "Surface Portal", 15.0, 52.0, 0.0);
        p.cell = self.nook;
        p
    }

    fn depths(&self) -> PatrolPortal {
        let mut p = PatrolPortal::new(DEPTHS_ID, "Portal to the Depths", 45.0, 5.0, 0.0);
        p.cell = self.side;
        p
    }

    fn cell_of(&self, geo: &DungeonGeometry, p: &PatrolPoint) -> u32 {
        cell_at_xyz(&self.graph, Some(geo), p.x, p.y, p.z)
    }
}

/// The rooms the walk's legs pass through, each leg looked at every half metre.
fn rooms_walked(
    pts: &[PatrolPoint],
    graph: &Graph,
    geo: Option<&DungeonGeometry>,
    plan: &ExplorePlan,
) -> BTreeSet<usize> {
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
                graph,
                geo,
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

#[allow(clippy::too_many_arguments)]
fn explore(
    graph: &Graph,
    start: u32,
    geo: Option<&DungeonGeometry>,
    portals: &[PatrolPortal],
    start_at: Option<(f64, f64, f64)>,
    visited: Option<&BTreeSet<u32>>,
    prefer: Option<&BTreeSet<u32>>,
    log: &mut PatrolLog,
) -> (super::pathfinder::LaidRoute, ExplorePlan) {
    build_explore_route(
        graph, start, None, geo, None, portals, start_at, visited, prefer, log,
    )
}

#[test]
fn a_once_walk_into_every_room_once_ending_in_the_last_and_out_of_both_portals() {
    let d = Sample::new();
    let geo = d.geo();
    let portals = [d.surface(), d.depths()];
    let mut log = PatrolLog::new();
    let (route, plan) = explore(
        &d.graph,
        d.start(),
        Some(&geo),
        &portals,
        Some(d.mid(d.start())),
        None,
        None,
        &mut log,
    );
    assert_eq!(route.shape, RouteShape::Once, "a Once route");
    assert!(plan.by_room, "laid on the map's rooms");
    assert!(
        route.points.len() >= 6,
        "points laid ({})",
        route.points.len()
    );
    let hall = plan.room_of(d.start());
    assert!(
        d.hall.iter().flatten().all(|&c| plan.room_of(c) == hall),
        "the 3x3 hall is one room"
    );
    assert!(
        !plan.plan_rooms.contains(&plan.room_of(d.nook).unwrap()),
        "the nook behind the Surface Portal is left out"
    );
    for c in [d.c1, d.e1, d.side, d.w1, d.west] {
        assert!(
            plan.plan_rooms.contains(&plan.room_of(c).unwrap()),
            "room of cell {c:08X} is in the plan"
        );
    }
    let walked = rooms_walked(&route.points, &d.graph, Some(&geo), &plan);
    assert!(
        plan.plan_rooms.iter().all(|r| walked.contains(&r)),
        "every room is walked into: plan {:?}, walked {walked:?}",
        plan.plan_rooms.iter().collect::<Vec<_>>()
    );
    assert_eq!(
        plan.order.len(),
        plan.plan_rooms.len() - 1,
        "each room but the start once in the order"
    );
    let distinct: BTreeSet<usize> = plan.order.iter().copied().collect();
    assert_eq!(distinct.len(), plan.order.len(), "none twice");
    let last = route.points.last().unwrap();
    assert_eq!(
        plan.room_of(d.cell_of(&geo, last)),
        plan.order.last().copied(),
        "it ends in the last new room, not back at the start"
    );
    for p in &portals {
        let near = nearest_approach(&route.points, false, p);
        assert!(
            near >= p.radius - 0.05,
            "keeps out of {} ({near:.1} m, radius {:.1})",
            p.name,
            p.radius
        );
    }
    // The walk waits in the middle of the last room to scan it.
    assert!(
        plan.waits_after(last),
        "it waits at the end: {:?}",
        plan.scan_waits
    );
    assert!(
        log.main_route_note
            .as_deref()
            .is_some_and(|n| n.contains("scans: ") && n.contains("waited at 2 s")),
        "{:?}",
        log.main_route_note
    );
}

#[test]
fn rooms_already_entered_are_left_out_when_the_walk_is_laid_again() {
    let d = Sample::new();
    let geo = d.geo();
    let portals = [d.surface(), d.depths()];
    let visited = BTreeSet::from([d.start(), d.w1, d.west]);
    let (route, plan) = explore(
        &d.graph,
        d.start(),
        Some(&geo),
        &portals,
        Some(d.mid(d.start())),
        Some(&visited),
        None,
        &mut PatrolLog::new(),
    );
    let (west, w1) = (plan.room_of(d.west).unwrap(), plan.room_of(d.w1).unwrap());
    assert!(
        plan.done_rooms.contains(&west) && plan.done_rooms.contains(&w1),
        "the west rooms count as done"
    );
    assert!(
        !plan.order.contains(&west) && !plan.order.contains(&w1),
        "and aren't in the order: {:?}",
        plan.order
    );
    assert!(
        !rooms_walked(&route.points, &d.graph, Some(&geo), &plan).contains(&west),
        "the walk doesn't go into the west room"
    );
    assert!(
        plan.order.contains(&plan.room_of(d.side).unwrap())
            && plan.order.contains(&plan.room_of(d.c1).unwrap()),
        "the rest still is"
    );

    let all: BTreeSet<u32> = d.graph.keys().copied().collect();
    let (none, p2) = explore(
        &d.graph,
        d.start(),
        Some(&geo),
        &portals,
        Some(d.mid(d.start())),
        Some(&all),
        None,
        &mut PatrolLog::new(),
    );
    assert_eq!(none.points.len(), 0, "everything entered: nothing to walk");
    assert_eq!(p2.order.len(), 0, "and no rooms in the order");
}

#[test]
fn without_the_dungeon_map_the_walk_goes_cell_by_cell_every_cell_once() {
    let d = Sample::new();
    let (route, plan) = explore(
        &d.graph,
        d.start(),
        None,
        &[],
        None,
        None,
        None,
        &mut PatrolLog::new(),
    );
    assert!(!plan.by_room, "no map: cells");
    assert_eq!(route.shape, RouteShape::Once, "a Once route");
    assert_eq!(
        plan.plan_rooms.len(),
        d.graph.len(),
        "every cell, the nook too with no portals given"
    );
    assert_eq!(
        plan.order.len(),
        d.graph.len() - 1,
        "every cell but the start once"
    );
    assert!(!route.points.is_empty(), "points laid");
}

#[test]
fn a_closet_next_door_is_entered_before_moving_on() {
    // A hub H with a closet K, and a branch B1-B2-B3 off it, start in H.
    const H: u32 = 0x7E7E_0101;
    const K: u32 = 0x7E7E_0202;
    const B1: u32 = 0x7E7E_0303;
    const B2: u32 = 0x7E7E_0404;
    const B3: u32 = 0x7E7E_0505;
    let mut g = Graph::new();
    let mut link = |a: u32, b: u32| {
        for c in [a, b] {
            g.entry(c).or_insert_with(|| Node {
                cell: c,
                x: f64::from((c >> 8) & 0xFF) * 2.4,
                y: f64::from(c & 0xFF) * 2.4,
                z: 0.0,
                neighbors: Vec::new(),
                visible: None,
                on_floor: false,
            });
        }
        g.get_mut(&a).unwrap().neighbors.push(b);
        g.get_mut(&b).unwrap().neighbors.push(a);
    };
    link(H, B1);
    link(B1, B2);
    link(B2, B3);
    link(H, K);
    let (_, plan) = explore(&g, H, None, &[], None, None, None, &mut PatrolLog::new());
    let order: Vec<u32> = plan.order.iter().map(|&r| plan.rooms.cells[r][0]).collect();
    assert_eq!(
        order,
        vec![K, B1, B2, B3],
        "closet first, then the branch to its end, no walk back for the closet"
    );
}

#[test]
fn the_rooms_behind_a_door_that_opened_are_walked_first() {
    let d = Sample::new();
    let geo = d.geo();
    let prefer = BTreeSet::from([d.w1, d.west]);
    let (_, plan) = explore(
        &d.graph,
        d.start(),
        Some(&geo),
        &[d.surface(), d.depths()],
        Some(d.mid(d.start())),
        None,
        Some(&prefer),
        &mut PatrolLog::new(),
    );
    let first = plan.order.first().copied();
    assert!(
        first == plan.room_of(d.w1) || first == plan.room_of(d.west),
        "behind the door first: {:?}",
        plan.order
    );
}

// ── The run's rules ─────────────────────────────────────────────────────────────────────────

/// The shut door of the lever tests, in the doorway between the hall and the west corridor.
fn door_sighting(d: &Sample) -> DoorSighting {
    DoorSighting {
        id: 0x7E7E_9003,
        name: "Door".to_owned(),
        cell: d.hall[0][2],
        x: 0.3,
        y: 25.0,
        z: 0.0,
        facing: None,
        open: false,
        puzzle: false,
        usable: 0,
    }
}

fn run_in(d: &Sample, geo: &DungeonGeometry) -> DunExploreRun {
    let mut run = DunExploreRun::new(1000);
    run.landblock = LB;
    let (_, plan) = explore(
        &d.graph,
        d.start(),
        Some(geo),
        &[d.depths()],
        Some(d.mid(d.start())),
        None,
        None,
        &mut PatrolLog::new(),
    );
    run.take_plan(plan, LB, 0, [DEPTHS_ID], 1000, d.start());
    run
}

#[test]
fn a_door_you_cant_use_is_shut_its_rooms_behind_counted_and_walked_round() {
    let d = Sample::new();
    let geo = d.geo();
    let mut run = run_in(&d, &geo);
    let s = door_sighting(&d);
    let DoorSight::Candidate(why) = run.door_sighted(&s, LB, None) else {
        panic!("a shut door");
    };
    assert_eq!(why, "can't be used");
    assert!(
        run.shut_door_at(&s, &why, &d.graph, Some(&geo)),
        "in the opening"
    );
    assert_eq!(
        run.door_edges,
        BTreeSet::from([edge_key(d.hall[0][2], d.w1)]),
        "the hall to west corridor opening closed"
    );
    run.measure_doors_behind(&d.graph, d.start(), None);
    let door = run.doors.get(0x7E7E_9003).unwrap();
    assert_eq!(
        door.rooms_behind, 2,
        "two rooms behind it, the west corridor and room"
    );
    assert_eq!(door.cells_behind, BTreeSet::from([d.w1, d.west]));
    assert_eq!(run.rooms_behind_doors(), 2);
    assert!(
        !run.nothing_left_is_done(false, false),
        "with rooms behind a door an empty walk isn't done"
    );
    let json = dun_explore_info_json(Some(&run));
    assert!(
        json.contains(
            "\"id\":\"7E7E9003\",\"name\":\"Door\",\"why\":\"can't be used\",\"rooms\":2"
        ) && json.contains("\"x\":0.3,"),
        "{json}"
    );

    // The walk laid with the door's opening closed keeps out of the rooms behind it.
    // ORDER-OK: closed edges looked up only.
    let closed: std::collections::HashSet<u64> = run.door_edges.iter().copied().collect();
    let g = without_openings(&d.graph, &closed, d.start());
    let (route, _) = explore(
        &g,
        d.start(),
        Some(&geo),
        &[d.depths()],
        Some(d.mid(d.start())),
        None,
        None,
        &mut PatrolLog::new(),
    );
    assert!(
        !route.points.iter().any(|p| {
            let c = d.cell_of(&geo, p);
            c == d.w1 || c == d.west
        }),
        "the walk doesn't go through it"
    );

    // Seen again shut it is left alone, and seen open it is taken off.
    assert_eq!(run.door_sighted(&s, LB, None), DoorSight::Ignore);
    let mut open = s.clone();
    open.open = true;
    let DoorSight::Opened(was) = run.door_sighted(&open, LB, None) else {
        panic!("opened");
    };
    assert_eq!(was.rooms_behind, 2);
    assert!(
        run.doors.is_empty() && run.door_edges.is_empty(),
        "the opening open again"
    );
    run.prefer_behind(&[was]);
    assert_eq!(
        run.prefer_cells,
        BTreeSet::from([d.w1, d.west]),
        "behind it first"
    );
    run.enter(d.w1);
    assert!(
        run.prefer_cells.is_empty(),
        "through it: no longer preferred"
    );
}

#[test]
fn a_door_in_no_opening_is_left_alone_and_the_reasons_a_door_is_shut() {
    let d = Sample::new();
    let geo = d.geo();
    let mut run = run_in(&d, &geo);
    // In the hall's middle no doorway of the map is near, so the step to the nearest neighbour is taken.
    let mut s = door_sighting(&d);
    s.cell = d.start();
    s.x = 15.0;
    s.y = 15.0;
    assert_eq!(
        door_openings(&d.graph, Some(&geo), s.cell, (s.x, s.y, s.z), s.facing).len(),
        1
    );
    // A door in a cell the map doesn't have stands in no opening.
    s.cell = 0x7E7E_0999;
    assert!(!run.shut_door_at(&s, "can't be used", &d.graph, Some(&geo)));
    assert!(run.doors_nowhere.contains(&s.id));
    assert_eq!(
        run.door_sighted(&s, LB, None),
        DoorSight::Ignore,
        "left alone after"
    );

    assert_eq!(
        shut_door_why(true, 0x20, None).as_deref(),
        Some("a Thread puzzle gate")
    );
    assert_eq!(
        shut_door_why(false, 0x20, None),
        None,
        "used from where you stand"
    );
    assert_eq!(
        shut_door_why(false, -1, Some("locked")).as_deref(),
        Some("locked")
    );
    assert_eq!(
        shut_door_why(false, 0x08, Some("locked")).as_deref(),
        Some("can't be used")
    );
    assert!(is_door_object(0x7E7E_9003, true, Some(0x1000), ""));
    assert!(!is_door_object(0x7E7E_9003, true, None, "Door"));
    assert!(!is_door_object(0x8000_0001, false, None, "Door"));
    assert!(is_door_object(0x7E7E_9003, false, None, "Iron Portcullis"));

    // Without the map the step is to the neighbour whose shared midpoint is nearest.
    let e = door_openings(&d.graph, None, d.hall[0][2], (0.3, 25.0, 0.0), None);
    assert_eq!(e, vec![edge_key(d.hall[0][2], d.w1)]);
}

#[test]
fn a_door_across_a_hall_closes_the_way_through_it_and_not_the_side_doorway_nearer_it() {
    // Cell 0182015F of 0182, where the door stands 3 m short of the hall's far end.
    let mut d = Sample::new();
    let hall = d.cell(100.0, 100.0, 103.4, 110.0);
    let before = d.cell(100.0, 90.0, 103.4, 100.0);
    let behind = d.cell(100.0, 110.0, 103.4, 120.0);
    let side = d.cell(90.0, 103.3, 100.0, 106.7);
    d.open_y(before, hall, 100.0, 100.0, 103.4);
    d.open_y(hall, behind, 110.0, 100.0, 103.4);
    d.open_x(side, hall, 100.0, 103.3, 106.7);
    let geo = d.geo();
    let closed =
        |y: f64, facing| door_openings(&d.graph, Some(&geo), hall, (101.7, y, 0.0), facing);
    let (nearest, through) = (vec![edge_key(hall, side)], vec![edge_key(hall, behind)]);
    assert_eq!(closed(107.0, None), nearest, "RynthAi's");
    assert_eq!(closed(107.0, Some((0.0, 1.0))), through);
    assert_eq!(closed(107.0, Some((0.0, -1.0))), through);
    // One that stands in an opening, and one the hall goes on past, are as RynthAi has them.
    assert_eq!(closed(109.9, Some((0.0, 1.0))), through);
    assert_eq!(closed(107.0, Some((1.0, 0.0))), nearest);
}

#[test]
fn a_web_in_a_doorway_closes_it_and_one_in_the_open_is_left_alone() {
    let d = Sample::new();
    let geo = d.geo();
    let mut run = run_in(&d, &geo);
    assert!(named_like_web("Spider Web") && named_like_web("COBWEB"));
    assert!(run.blocker_candidate(1, "Spider Web", ExploreObjectClass::Other));
    assert!(!run.blocker_candidate(1, "Spider Web", ExploreObjectClass::Monster));
    assert!(!run.blocker_candidate(1, "Thick Strands", ExploreObjectClass::Other));
    let dw = run
        .note_blocker(&d.graph, &geo, 1, "Spider Web", 39.6, 5.2, 0.0)
        .expect("the web stands in the doorway e1 to the side room");
    assert_eq!(edge_key(dw.cell_a, dw.cell_b), edge_key(d.e1, d.side));
    assert!(run.blocked_edges.contains(&edge_key(d.e1, d.side)));
    assert!(run
        .note_blocker(&d.graph, &geo, 2, "Spider Web", 15.0, 15.0, 0.0)
        .is_none());
    assert!(
        run.blockers_nowhere.contains(&2),
        "the web in the open is left alone"
    );
    assert!(
        !run.blocker_candidate(1, "Spider Web", ExploreObjectClass::Other),
        "each once"
    );

    // Stuck in a doorway with something of another name in it, that name is learned in any case.
    let learned = run.note_stuck_opening(
        [edge_key(d.hall[0][2], d.w1)],
        "cells",
        &["Thick Strands".to_owned()],
    );
    assert_eq!(learned, vec!["Thick Strands".to_owned()]);
    assert!(run.blocker_candidate(3, "thick strands", ExploreObjectClass::Other));
    assert!(run
        .note_stuck_opening([], "again", &["THICK STRANDS".to_owned()])
        .is_empty());
    assert_eq!(run.stuck_closed().len(), 2);
    assert!(run.may_close_stuck());

    let (none, at) = doorway_at(&d.graph, &geo, 15.0, 15.0, 0.0, 1.5);
    assert!(none.is_empty() && at.is_none());
}

#[test]
fn rooms_entered_counted_the_sweep_back_for_missed_rooms_and_the_end() {
    let d = Sample::new();
    let geo = d.geo();
    let mut run = run_in(&d, &geo);
    run.note_start_cell(d.start(), false);
    run.recount();
    assert_eq!(
        dun_explore_status(Some(&run)),
        (1, run.rooms(), 1),
        "the start room counts"
    );
    assert!(run.rooms() >= 5);
    assert!(run.tick_cell(d.w1) && run.tick_cell(d.west));
    assert_eq!(run.entered(), 3, "w1 and the west room entered");
    assert!(!run.tick_cell(0xA9B4_002F), "out of the dungeon");

    assert!(DunExploreRun::walk_over(0, 0) && DunExploreRun::walk_over(5, 5));
    assert!(!DunExploreRun::walk_over(5, 4));
    let left = run.sweep_again().expect("rooms missed: gone back for");
    assert_eq!(left, run.rooms() - run.entered());
    assert_eq!(
        run.sweep_again(),
        None,
        "not again without a new room entered"
    );
    assert!(run.tick_cell(d.e1));
    assert!(run.sweep_again().is_some(), "a new room: once more");
    assert!(run.tick_cell(d.side));
    assert_eq!(run.sweep_again(), None, "at most twice");

    assert!(!run.set_running(true, false));
    assert_eq!(run.state, DunExploreState::Paused);
    assert!(run.set_running(true, true));
    assert!(run.check_due(5000) && !run.check_due(5500) && run.check_due(6000));
    assert_eq!(
        rebuild_why(false, true, true, false, false),
        Some("portal came into view")
    );
    assert_eq!(
        rebuild_why(true, true, true, true, true),
        Some("new hazard")
    );
    assert_eq!(
        rebuild_why(false, false, true, false, false),
        Some("dungeon map loaded")
    );
    assert_eq!(rebuild_why(false, false, false, false, false), None);

    assert!(run.end(DunExploreState::Done, "", 70_000));
    assert!(!run.end(DunExploreState::Done, "", 80_000), "once");
    assert_eq!(took(run.started_at, run.ended_at, 0), "1 min 9 s");
    assert_eq!(took(1000, 0, 4500), "3 s");
    assert_eq!(resume_check(Some(&run), LB), ResumeCheck::Resume);
    assert_eq!(resume_check(Some(&run), 0x1234), ResumeCheck::Nothing);
    assert_eq!(resume_check(None, LB), ResumeCheck::Nothing);
    run.state = DunExploreState::Paused;
    assert_eq!(resume_check(Some(&run), LB), ResumeCheck::AlreadyExploring);
}

#[test]
fn waiting_at_doors_is_said_once_per_set_of_doors() {
    let mut run = DunExploreRun::new(0);
    let mut a = ExploreDoor::named(0xA, "Door");
    a.rooms_behind = 1;
    let mut b = ExploreDoor::named(0xB, "Gate");
    b.rooms_behind = 3;
    run.shut(a);
    run.shut(b);
    let order: Vec<u32> = run.blocking_doors().iter().map(|d| d.id).collect();
    assert_eq!(order, vec![0xB, 0xA], "the most rooms first");
    assert!(run.wait_at_doors());
    assert_eq!(run.state, DunExploreState::AtDoors);
    assert_eq!(run.at_doors_said, "0000000B:3,0000000A:1");
    assert!(!run.wait_at_doors(), "the same doors: quiet");
}

#[test]
fn the_shut_doors_keep_the_original_dictionarys_order() {
    let mut doors = ExploreDoors::default();
    for id in [1, 2, 3] {
        doors.insert(ExploreDoor::named(id, "Door"));
    }
    doors.remove(2);
    doors.insert(ExploreDoor::named(4, "Door"));
    doors.insert(ExploreDoor::named(5, "Door"));
    let ids: Vec<u32> = doors.iter().map(|d| d.id).collect();
    assert_eq!(
        ids,
        vec![1, 4, 3, 5],
        "a door added after a removal takes its place"
    );
}

#[test]
fn lever_commands_and_their_errands() {
    assert_eq!(try_parse_id("0x7E7E9006"), Some(0x7E7E_9006));
    assert_eq!(try_parse_id(" 7e7e9006 "), Some(0x7E7E_9006));
    assert_eq!(try_parse_id("0"), None);
    assert_eq!(try_parse_id("+12"), None);
    assert_eq!(try_parse_id("zz"), None);
    assert_eq!(
        parse_lever_args(&["7E7E9006", "door", "7E7E9003", "at", "-17", "25", "0"]),
        Ok(LeverArgs {
            lever: 0x7E7E_9006,
            door: 0x7E7E_9003,
            plate: false,
            at: Some((-17.0, 25.0, 0.0)),
        })
    );
    assert_eq!(
        parse_lever_args(&["7E7E9005", "PLATE"]).map(|a| a.plate),
        Ok(true)
    );
    assert_eq!(parse_lever_args(&[]), Err(LeverArgsError::Usage));
    assert_eq!(
        parse_lever_args(&["7E7E9005", "door"]),
        Err(LeverArgsError::NotPart("door".to_owned()))
    );
    assert_eq!(
        parse_lever_args(&["7E7E9005", "at", "1", "2"]),
        Err(LeverArgsError::NotPart("at".to_owned()))
    );
    assert_eq!(
        lever_position(Some((0x7E7E_0102, 5.0, 25.0, 0.0)), LB, None),
        Some((5.0, 25.0, 0.0))
    );
    assert_eq!(
        lever_position(
            Some((0x1111_0102, 5.0, 25.0, 0.0)),
            LB,
            Some((1.0, 2.0, 3.0))
        ),
        Some((1.0, 2.0, 3.0))
    );
    assert_eq!(lever_position(None, LB, None), None);
    assert_eq!(lever_name(None, true), "Pressure Plate");
    assert_eq!(lever_name(Some(""), false), "Lever");
    assert_eq!(lever_name(Some("Button"), false), "Button");
}

#[test]
fn a_lever_walked_to_pulled_watched_and_the_door_it_opened() {
    let mut run = DunExploreRun::new(0);
    run.landblock = LB;
    run.state = DunExploreState::AtDoors;
    let mut door = ExploreDoor::named(0x7E7E_9003, "Door");
    door.edges.insert(7);
    door.cells_behind.insert(0x7E7E_0110);
    door.rooms_behind = 2;
    run.shut(door);
    let args = parse_lever_args(&["7E7E9004", "door", "7E7E9003"]).unwrap();
    run.begin_lever_errand(&args, "Lever", (5.0, 25.0, 0.0), 10_000);
    assert_eq!(run.state, DunExploreState::Lever);
    let json = dun_explore_info_json(Some(&run));
    assert!(
        json.contains(
            "\"errand\":{\"lever\":\"7E7E9004\",\"door\":\"7E7E9003\",\"plate\":false,\"phase\":\"walking\"}"
        ),
        "{json}"
    );

    let e = run.errand.as_mut().unwrap();
    assert_eq!(
        lever_walk(e, 11_000, 10.0, 0.0, true, false),
        LeverWalk::Walking
    );
    assert_eq!(
        lever_walk(e, 11_000, 0.1, 0.0, false, false),
        LeverWalk::Walking,
        "paused with the macro"
    );
    assert_eq!(
        lever_walk(e, 12_000, 2.0, 0.0, true, false),
        LeverWalk::Pull
    );
    assert_eq!(
        (e.phase, e.uses, e.phase_at),
        (LeverPhase::Waiting, 1, 12_000)
    );
    assert_eq!(
        lever_watch(e, 15_000, false),
        LeverWatch::Watching { pull_again: false }
    );
    assert_eq!(
        lever_watch(e, 20_001, false),
        LeverWatch::Watching { pull_again: true }
    );
    assert_eq!(e.uses, 2);
    assert_eq!(
        lever_watch(e, 24_001, false),
        LeverWatch::NotOpened { pull_again: false }
    );
    assert_eq!(
        lever_watch(e, 10_000 + LEVER_ERRAND_MAX_MS + 1, true),
        LeverWatch::TimedOut
    );

    assert!(run.opened_door(|_| false).is_none());
    let opened = run.opened_door(|id| id == 0x7E7E_9003).expect("the door");
    run.lever_opened(&opened);
    assert_eq!(run.last_lever, "opened 7E7E9003 7E7E9004");
    assert_eq!(run.state, DunExploreState::Exploring);
    assert!(run.doors.is_empty() && run.door_edges.is_empty());
    assert_eq!(run.prefer_cells, BTreeSet::from([0x7E7E_0110]));

    // A plate too far off once the walk is over, and a result that sends the run back to work.
    let plate = parse_lever_args(&["7E7E9005", "plate"]).unwrap();
    run.begin_lever_errand(&plate, "Pressure Plate", (25.0, 25.0, 0.0), 0);
    let e = run.errand.as_mut().unwrap();
    assert_eq!(
        lever_walk(e, 1000, 2.0, 0.0, true, true),
        LeverWalk::PlateTooFar(2.0)
    );
    assert!(run.lever_result("unreachable 7E7E9005 00000000"));
    assert_eq!(run.state, DunExploreState::Exploring);
    assert!(run.errand.is_none());
    assert!(
        !run.lever_result("notopened"),
        "exploring: nothing to lay again for"
    );
}

// ── The travel's share ──────────────────────────────────────────────────────────────────────

impl Sample {
    fn map(&self) -> super::map::DungeonMap {
        super::map::DungeonMap {
            graph: self.graph.clone(),
            geometry: self.geo(),
            placed_note: None,
            blocked_note: None,
            ledge_note: None,
        }
    }
}

/// An explore's ask from the middle of the hall, with `e` for the explore.
fn explore_ask(d: &Sample, e: super::patrol::ExploreAsk) -> super::patrol::PatrolAsk {
    let (x, y, z) = d.mid(d.start());
    let mut ask = super::patrol::PatrolAsk::new(d.start(), x, y, z);
    ask.portals = vec![d.depths()];
    ask.explore = Some(e);
    ask
}

#[test]
fn the_travel_places_a_seen_door_measures_it_and_lays_the_walk_round_it() {
    let d = Sample::new();
    let map = d.map();
    let s = door_sighting(&d);
    let web = super::explore_travel::BlockerCandidate {
        id: 1,
        name: "Spider Web".into(),
        class: "Misc".into(),
        cell: d.e1,
        x: 39.6,
        y: 5.2,
        z: 0.0,
    };
    let open_web = super::explore_travel::BlockerCandidate {
        id: 2,
        x: 15.0,
        y: 15.0,
        cell: d.start(),
        ..web.clone()
    };
    let ask = explore_ask(
        &d,
        super::patrol::ExploreAsk {
            door_candidates: vec![super::explore_travel::DoorCandidate {
                sighting: s.clone(),
                why: "can't be used".into(),
            }],
            blocker_candidates: vec![web, open_web],
            ..super::patrol::ExploreAsk::default()
        },
    );
    let o = super::explore_travel::explore_outcome(&ask, Some(&map), None);
    let a = o.explore.clone().expect("the explore's answer");
    assert!(a.map_read);
    assert_eq!(
        a.doors_placed,
        vec![(s.id, BTreeSet::from([edge_key(d.hall[0][2], d.w1)]))]
    );
    assert_eq!(a.blockers_placed.len(), 2);
    let dw = a.blockers_placed[0].1.clone().expect("in the doorway");
    assert!(dw.edges.contains(&edge_key(d.e1, d.side)));
    assert!(a.blockers_placed[1].1.is_none(), "in the open: left alone");
    let door = a.doors.iter().find(|x| x.id == s.id).expect("measured");
    assert_eq!(door.rooms_behind, 2);
    assert_eq!(door.cells_behind, BTreeSet::from([d.w1, d.west]));
    let built = o.result.expect("a walk");
    let geo = d.geo();
    assert!(
        !built.route.points.iter().any(|p| {
            let c = d.cell_of(&geo, p);
            c == d.w1 || c == d.west || c == d.side
        }),
        "the walk keeps out of the rooms behind the door and the web"
    );

    // Without the map nothing is placed.
    let o = super::explore_travel::explore_outcome(&ask, None, None);
    assert!(o
        .explore
        .is_none_or(|a| !a.map_read && a.doors_placed.is_empty()));
}

#[test]
fn a_walk_to_a_spot_goes_there_unless_a_shut_door_is_in_the_way() {
    let d = Sample::new();
    let map = d.map();
    let to = d.mid(d.west);
    let ask = explore_ask(
        &d,
        super::patrol::ExploreAsk {
            target: Some(to),
            ..super::patrol::ExploreAsk::default()
        },
    );
    let o = super::explore_travel::explore_outcome(&ask, Some(&map), None);
    let w = o
        .explore
        .and_then(|a| a.walk)
        .expect("a walk asked for")
        .expect("reachable");
    assert_eq!(w.cells.last(), Some(&d.west));
    assert_eq!(w.cells.first(), Some(&d.start()));
    assert!(w.metres > 20.0, "{}", w.metres);

    let mut ask = ask;
    if let Some(e) = ask.explore.as_mut() {
        e.door_edges = BTreeSet::from([edge_key(d.hall[0][2], d.w1)]);
    }
    let o = super::explore_travel::explore_outcome(&ask, Some(&map), None);
    let walk = o.explore.and_then(|a| a.walk).expect("a walk asked for");
    assert!(walk.is_err(), "behind the shut door: {walk:?}");

    let far = super::explore_travel::walk_to_spot(
        &d.graph,
        Some(&d.geo()),
        None,
        d.start(),
        d.mid(d.start()),
        (500.0, 500.0, 0.0),
    );
    let why = far.expect_err("outside the dungeon");
    assert!(why.contains("isn't inside this dungeon"), "{why}");
    assert!(why.ends_with(" m away"), "{why}");
}
