//! RynthAi's own tests of the patrol, ported from `PatrolPocketTests.cs`, `PatrolSettingsTests.cs`,
//! the patrol half of `PatrolDoorwayTests.cs` and `PatrolPortalTests.cs`, on the same made-up
//! dungeons. Metres, x east, y north, floors at 0 unless a test says otherwise.

use std::collections::BTreeSet;

use pyreal_primitives::Vec3;

use super::geometry::DungeonGeometry;
use super::graph::{Graph, Node};
use super::hazards::patrol_hazards;
use super::options::{DungeonPatrolOptions, PatrolCoverage};
use super::order::fixed;
use super::pathfinder::{
    build_patrol_route, get_main_route_nodes, trim_dead_end_pockets, CellSet, LaidRoute, PatrolLog,
    PatrolPoint, PATROL_MAX_DEAD_END_CELLS,
};
use super::portals::{
    portal_keep_out_radius, portal_lead_in, portal_walk_out, PatrolPortal, PortalAvoidance,
    PORTAL_KEEP_OUT_DEFAULT, PORTAL_TOUCH_METERS,
};
use super::rooms::{build_path_points, build_rooms, keep_legs_off_walls, DungeonRooms};
use super::RouteShape;

fn node(cell: u32, x: f64, y: f64, z: f32) -> Node {
    Node {
        cell,
        x,
        y,
        z,
        neighbors: Vec::new(),
        visible: None,
        on_floor: false,
    }
}

fn v(x: f64, y: f64, z: f64) -> Vec3 {
    #[allow(clippy::cast_possible_truncation)]
    Vec3::new(x as f32, y as f32, z as f32)
}

fn f(i: usize) -> f64 {
    f64::from(u32::try_from(i).unwrap())
}

fn ids(c: impl IntoIterator<Item = u32>) -> String {
    let s: BTreeSet<u32> = c.into_iter().collect();
    s.iter()
        .map(|x| format!("{x:X}"))
        .collect::<Vec<_>>()
        .join(",")
}

fn set(c: &CellSet) -> BTreeSet<u32> {
    c.iter().collect()
}

fn opts(f: impl FnOnce(&mut DungeonPatrolOptions)) -> DungeonPatrolOptions {
    let mut o = DungeonPatrolOptions::DEFAULT;
    f(&mut o);
    o
}

// ── Cell graphs ─────────────────────────────────────────────────────────────────────────────

/// A cell graph that remembers the order its cells were added in, as the C# dictionary does.
#[derive(Default)]
struct G {
    graph: Graph,
    order: Vec<u32>,
}

impl G {
    fn at(&mut self, c: u32, x: f64, y: f64) {
        if !self.graph.contains_key(&c) {
            self.order.push(c);
        }
        let n = self
            .graph
            .entry(c)
            .or_insert_with(|| node(c, 0.0, 0.0, 0.0));
        n.x = x;
        n.y = y;
    }

    fn link_with(&mut self, a: u32, b: u32, place: impl Fn(u32) -> (f64, f64)) {
        for c in [a, b] {
            if !self.graph.contains_key(&c) {
                let (x, y) = place(c);
                self.at(c, x, y);
            }
        }
        self.graph.get_mut(&a).unwrap().neighbors.push(b);
        self.graph.get_mut(&b).unwrap().neighbors.push(a);
    }

    /// Linked, a new cell placed as `PatrolPocketTests` places it.
    fn link(&mut self, a: u32, b: u32) {
        self.link_with(a, b, |c| {
            (f64::from(c & 0xF) * 10.0, f64::from(c >> 4) * 10.0)
        });
    }

    fn chain(&mut self, cells: &[u32]) {
        for w in cells.windows(2) {
            self.link(w[0], w[1]);
        }
    }

    fn clique(&mut self, cells: &[u32]) {
        for i in 0..cells.len() {
            for j in i + 1..cells.len() {
                self.link(cells[i], cells[j]);
            }
        }
    }

    fn all(&self) -> CellSet {
        self.order.iter().copied().collect()
    }
}

const LOOP12: [u32; 12] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];
const SMALL_ROOM_POCKET: [u32; 6] = [0x20, 0x21, 0x22, 0x23, 0x24, 0x25];
const HALL_CORRIDOR: [u32; 4] = [0x40, 0x41, 0x42, 0x43];
const OFF_HALL: [u32; 4] = [0x60, 0x61, 0x62, 0x63];

fn hall() -> Vec<u32> {
    (0x50..0x60).collect()
}

/// The pocket fixture: a 12-cell loop with a corridor into a small room, a closet, and a branch
/// to a 16-cell hall with a small dead end and a closet off it.
fn pockets() -> G {
    let mut g = G::default();
    for (i, &c) in LOOP12.iter().enumerate() {
        let a = 2.0 * std::f64::consts::PI * f(i) / 12.0;
        g.at(
            c,
            200.0 + 20.0 * pyreal_primitives::num::math::cos(a),
            200.0 + 20.0 * pyreal_primitives::num::math::sin(a),
        );
    }
    for i in 0..12 {
        g.link(LOOP12[i], LOOP12[(i + 1) % 12]);
    }
    g.chain(&[1, 0x20, 0x21, 0x22]);
    g.clique(&[0x22, 0x23, 0x24, 0x25]);
    g.link(4, 0x30);
    g.chain(&[7, 0x40, 0x41, 0x42, 0x43, 0x50]);
    for y in 0..4 {
        for x in 0..4 {
            let c = 0x50 + y * 4 + x;
            if x < 3 {
                g.link(c, c + 1);
            }
            if y < 3 {
                g.link(c, c + 4);
            }
        }
    }
    g.chain(&[0x5F, 0x60, 0x61]);
    g.clique(&[0x61, 0x62, 0x63]);
    g.link(0x41, 0x48);
    g
}

fn trim(g: &G, keep: u32, max: i32) -> CellSet {
    trim_dead_end_pockets(&g.graph, &g.all(), keep, max, None, 10.0)
}

#[test]
fn pockets_a_corridor_into_a_small_room_is_one_dead_end_left_out_whole() {
    let g = pockets();
    let kept = trim(&g, 6, 10);
    assert!(
        !kept.overlaps(SMALL_ROOM_POCKET),
        "corridor and room left out"
    );
    assert!(!kept.contains(&0x30), "the closet left out");
    assert!(kept.is_superset_of(LOOP12), "the loop walked");
    let at6 = trim(&g, 6, 6);
    assert!(
        at6.is_superset_of(LOOP12) && !at6.overlaps(SMALL_ROOM_POCKET),
        "at 6 too"
    );
    assert_eq!(trim(&g, 6, 0).len(), g.graph.len(), "0: nothing left out");
}

#[test]
fn pockets_a_branch_to_a_big_hall_is_walked_and_the_small_dead_ends_off_it_are_not() {
    let g = pockets();
    let kept = trim(&g, 6, 10);
    assert!(
        kept.is_superset_of(HALL_CORRIDOR) && kept.is_superset_of(hall()),
        "the corridor and the hall walked ({})",
        ids(kept.iter())
    );
    assert!(!kept.overlaps(OFF_HALL), "what is off the hall left out");
    assert!(
        !kept.contains(&0x48),
        "the closet off the corridor left out"
    );
    let at18 = trim(&g, 6, 18);
    assert!(
        at18.is_superset_of(hall()) && !at18.overlaps(OFF_HALL),
        "at 18 the hall is walked"
    );
    let at20 = trim(&g, 6, 20);
    assert!(
        at20.is_superset_of(HALL_CORRIDOR) && !at20.overlaps(hall()),
        "at 20 the hall is left out"
    );
    let at30 = trim(&g, 6, 30);
    assert!(
        !(at30.overlaps(hall()) || at30.overlaps(HALL_CORRIDOR)),
        "at 30 the whole branch"
    );
}

#[test]
fn pockets_in_a_long_dead_end_the_patrol_turns_round_where_only_n_cells_are_left() {
    let mut g = G::default();
    for i in 0..12 {
        g.link(LOOP12[i], LOOP12[(i + 1) % 12]);
    }
    let corridor: Vec<u32> = (0x70..0x7E).collect();
    let mut chain = vec![3];
    chain.extend(&corridor);
    g.chain(&chain);
    let kept = trim(&g, 9, 10);
    assert!(
        kept.is_superset_of(corridor[..4].iter().copied())
            && !kept.overlaps(corridor[4..].iter().copied()),
        "walked in until 10 cells are left ({})",
        ids(corridor.iter().copied().filter(|c| kept.contains(c)))
    );
}

#[test]
fn pockets_the_starts_own_dead_end_is_kept() {
    let g = pockets();
    let in_room = trim(&g, 0x23, 10);
    assert!(
        in_room.is_superset_of(SMALL_ROOM_POCKET),
        "the room and its corridor kept"
    );
    assert!(!in_room.contains(&0x30), "the closet still left out");
    assert!(in_room.is_superset_of(LOOP12) && in_room.is_superset_of(hall()));
    let in_closet = trim(&g, 0x30, 10);
    assert!(in_closet.contains(&0x30), "starting in the closet: kept");
    assert!(
        !in_closet.overlaps(SMALL_ROOM_POCKET),
        "the small room still left out"
    );
    let mut log = PatrolLog::new();
    let route = get_main_route_nodes(
        &g.graph,
        0x30,
        None,
        Some(&DungeonPatrolOptions::DEFAULT),
        None,
        &mut log,
    );
    assert!(route.contains(&0x30) && !route.overlaps(SMALL_ROOM_POCKET));
}

#[test]
fn pockets_a_linear_dungeon_is_walked_end_to_end() {
    let mut g = G::default();
    let corridor: Vec<u32> = (0x70..0x7C).collect();
    g.chain(&corridor);
    g.chain(&[0x74, 0x80, 0x81, 0x82]);
    g.chain(&[0x79, 0x90, 0x91]);
    for cov in PatrolCoverage::ALL {
        for n in [3, 10, 30] {
            let o = opts(|o| {
                o.coverage = cov;
                o.max_dead_end_cells = n;
            });
            let mut log = PatrolLog::new();
            let r = get_main_route_nodes(&g.graph, 0x76, None, Some(&o), None, &mut log);
            assert_eq!(r.len(), 17, "{cov:?}, dead ends {n}");
        }
    }
}

#[test]
fn pockets_by_room_a_junctions_arms_are_part_of_it_and_a_big_room_is_never_left_out() {
    let mut g = G::default();
    for arm in [0x90, 0x92, 0x93, 0x94] {
        g.link(0x91, arm);
    }
    let ring: Vec<u32> = (0xA0..0xAA).collect();
    let mut chain = vec![0x92];
    chain.extend(&ring);
    chain.push(0x90);
    g.chain(&chain);
    g.link(0xA5, 0xB0);
    g.clique(&[0xB1, 0xB2, 0xB3, 0xB4]);
    g.link(0xB0, 0xB1);
    g.at(0xB1, 500.0, 500.0);
    g.at(0xB2, 520.0, 500.0);
    g.at(0xB3, 500.0, 520.0);
    g.at(0xB4, 520.0, 520.0);

    let mut rooms = DungeonRooms::default();
    let mut room = |cells: &[u32]| {
        let r = rooms.cells.len();
        rooms.cells.push(cells.to_vec());
        for &c in cells {
            rooms.room_of.insert(c, r);
        }
    };
    room(&[0x90, 0x91, 0x92, 0x93, 0x94]);
    room(&[0xB1, 0xB2, 0xB3, 0xB4]);
    for &c in &g.order {
        if !rooms.room_of.contains_key(&c) {
            let r = rooms.cells.len();
            rooms.cells.push(vec![c]);
            rooms.room_of.insert(c, r);
        }
    }
    let all = g.all();
    let by_cell = trim_dead_end_pockets(&g.graph, &all, 0xA2, 10, None, 10.0);
    assert!(
        !(by_cell.contains(&0x93) || by_cell.contains(&0x94)),
        "cell by cell the arms go"
    );
    let by_room = trim_dead_end_pockets(&g.graph, &all, 0xA2, 10, Some(&rooms), 10.0);
    assert!(
        by_room.is_superset_of([0x90, 0x91, 0x92, 0x93, 0x94]),
        "the junction whole"
    );
    assert!(
        by_room.is_superset_of([0xB0, 0xB1, 0xB2, 0xB3, 0xB4]),
        "the big room walked"
    );
    let at40 = trim_dead_end_pockets(&g.graph, &all, 0xA2, 10, Some(&rooms), 40.0);
    assert!(
        !at40.overlaps([0xB0, 0xB1, 0xB2, 0xB3, 0xB4]),
        "from 40 m it is small"
    );
    assert!(!by_cell.overlaps([0xB0, 0xB1]), "cell by cell it goes too");
}

#[test]
fn pockets_the_main_route_log_says_dead_end_areas() {
    let g = pockets();
    let mut log = PatrolLog::new();
    get_main_route_nodes(
        &g.graph,
        6,
        None,
        Some(&DungeonPatrolOptions::DEFAULT),
        None,
        &mut log,
    );
    let note = log.main_route_note.unwrap_or_default();
    assert!(note.contains("dead-end areas of <= 10 cells"), "{note}");
}

// ── Settings ────────────────────────────────────────────────────────────────────────────────

const CLOSET: u32 = 0x10;
const SPUR3: [u32; 3] = [0x20, 0x21, 0x22];
const BRANCH5: [u32; 5] = [0x30, 0x31, 0x32, 0x33, 0x34];
const LOOP10: [u32; 10] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10];

/// The settings fixture: a 10-cell loop with a closet and a 3-cell spur off cell 1 and a 5-cell
/// branch off cell 2.
fn settings_fixture() -> Graph {
    let mut g = G::default();
    let place = |c: u32| (f64::from(c >> 4 & 0xF) * 2.4, f64::from(c & 0xF) * 2.4);
    for i in 0..10 {
        g.link_with(LOOP10[i], LOOP10[(i + 1) % 10], place);
    }
    g.link_with(1, CLOSET, place);
    g.link_with(1, SPUR3[0], place);
    g.link_with(SPUR3[0], SPUR3[1], place);
    g.link_with(SPUR3[1], SPUR3[2], place);
    g.link_with(2, BRANCH5[0], place);
    for w in BRANCH5.windows(2) {
        g.link_with(w[0], w[1], place);
    }
    g.graph
}

fn cells(o: Option<&DungeonPatrolOptions>, hazards: Option<&BTreeSet<u32>>) -> BTreeSet<u32> {
    let mut log = PatrolLog::new();
    set(&get_main_route_nodes(
        &settings_fixture(),
        5,
        hazards,
        o,
        None,
        &mut log,
    ))
}

fn loop_and(extra: &[u32]) -> BTreeSet<u32> {
    LOOP10.iter().chain(extra).copied().collect()
}

#[test]
fn settings_the_defaults_skip_dead_end_areas_of_up_to_10_cells() {
    assert_eq!(cells(None, None), loop_and(&[]), "no options: the loop");
    assert_eq!(
        cells(Some(&DungeonPatrolOptions::DEFAULT), None),
        loop_and(&[])
    );
    let g = settings_fixture();
    let a = build_patrol_route(&g, 5, None, None, None, &[], None, &mut PatrolLog::new());
    let b = build_patrol_route(
        &g,
        5,
        None,
        None,
        Some(&DungeonPatrolOptions::DEFAULT),
        &[],
        None,
        &mut PatrolLog::new(),
    );
    assert!(!a.points.is_empty(), "a patrol");
    assert_eq!(
        a.nav_route(),
        b.nav_route(),
        "the same points in the same order"
    );
}

#[test]
fn settings_loops_only_walks_the_2_core_and_everything_every_cell() {
    let lo = opts(|o| o.coverage = PatrolCoverage::LoopsOnly);
    assert_eq!(cells(Some(&lo), None), loop_and(&[]));
    let ev = opts(|o| o.coverage = PatrolCoverage::Everything);
    let all = cells(Some(&ev), None);
    assert_eq!(all.len(), 19);
    assert!(all.contains(&CLOSET) && SPUR3.iter().all(|c| all.contains(c)));
}

#[test]
fn settings_skip_dead_ends_limits() {
    let spurs = |n| cells(Some(&opts(|o| o.max_dead_end_cells = n)), None);
    assert_eq!(spurs(0).len(), 19, "0: every dead end entered");
    assert_eq!(
        spurs(3),
        loop_and(&BRANCH5[..2]),
        "3: 2 cells into the branch"
    );
    assert_eq!(spurs(4), loop_and(&BRANCH5[..1]), "4: 1 cell into it");
    assert_eq!(spurs(5), loop_and(&[]), "5");
    assert_eq!(spurs(10), loop_and(&[]), "10");
    let one = spurs(1);
    assert!(
        !one.contains(&CLOSET)
            && !one.contains(&SPUR3[2])
            && one.contains(&SPUR3[0])
            && one.contains(&SPUR3[1])
            && !one.contains(&BRANCH5[4]),
        "1: the closet and the last cell of each dead end skipped ({})",
        ids(one.iter().copied())
    );
}

#[test]
fn settings_a_linear_dungeon_walks_everything_whatever_the_coverage() {
    let mut g = Graph::new();
    for i in 1..=12u32 {
        g.insert(i, node(i, 0.0, f64::from(i) * 2.4, 0.0));
    }
    for i in 1..12u32 {
        g.get_mut(&i).unwrap().neighbors.push(i + 1);
        g.get_mut(&(i + 1)).unwrap().neighbors.push(i);
    }
    for cov in PatrolCoverage::ALL {
        let o = opts(|o| o.coverage = cov);
        let r = get_main_route_nodes(&g, 6, None, Some(&o), None, &mut PatrolLog::new());
        assert_eq!(r.len(), 12, "{cov:?}");
    }
}

#[test]
fn settings_hazard_floors_off_walks_the_floor_cells_and_still_avoids_marked_ones() {
    let floor: BTreeSet<u32> = [0x31].into();
    let marked: BTreeSet<u32> = [0x07].into();
    let live: BTreeSet<u32> = [0x31, 0x07].into();
    let on = DungeonPatrolOptions::DEFAULT;
    let off = opts(|o| o.avoid_hazard_floors = false);
    let hz_on = patrol_hazards(Some(&live), Some(&floor), Some(&marked), Some(&on)).unwrap();
    assert_eq!(hz_on, live);
    let c_on = cells(Some(&on), Some(&hz_on));
    assert!(!(c_on.contains(&0x31) || c_on.contains(&0x32)));
    let hz_off = patrol_hazards(Some(&live), Some(&floor), Some(&marked), Some(&off)).unwrap();
    assert_eq!(hz_off, [0x07].into());
    let mut ev = off;
    ev.coverage = PatrolCoverage::Everything;
    let c_off = cells(Some(&ev), Some(&hz_off));
    assert!(BRANCH5.iter().all(|c| c_off.contains(c)) && !c_off.contains(&0x07));
}

// ── Made-up dungeons with a map ─────────────────────────────────────────────────────────────

/// Cells with rectangular floors, openings 3 m tall between them, walls 3 m tall
/// (`PatrolDoorwayTests.Dungeon`, `PatrolPortalTests.Dungeon`).
struct Dungeon {
    graph: Graph,
    portals: Vec<(u32, Vec<Vec3>)>,
    floors: Vec<(u32, Vec<Vec3>)>,
    walls: Vec<(u32, Vec<Vec3>)>,
    next: u32,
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

impl Dungeon {
    fn new(first: u32) -> Self {
        Self {
            graph: Graph::new(),
            portals: Vec::new(),
            floors: Vec::new(),
            walls: Vec::new(),
            next: first,
        }
    }

    fn doorways() -> Self {
        Self::new(0x6346_0100)
    }

    fn cell(&mut self, x0: f64, y0: f64, x1: f64, y1: f64) -> u32 {
        let id = self.next;
        self.next += 1;
        self.graph
            .insert(id, node(id, (x0 + x1) / 2.0, (y0 + y1) / 2.0, 0.0));
        self.floors.push((id, rect(x0, y0, x1, y1, 0.0)));
        id
    }

    /// A cell whose origin is `(ox, oy)` and whose floor is the polygon.
    fn cell_poly(&mut self, ox: f64, oy: f64, floor: &[(f64, f64, f64)]) -> u32 {
        let id = self.next;
        self.next += 1;
        self.graph.insert(id, node(id, ox, oy, 0.0));
        self.floors
            .push((id, floor.iter().map(|&(x, y, z)| v(x, y, z)).collect()));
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

    fn wall(&mut self, cell: u32, x0: f64, y0: f64, x1: f64, y1: f64) {
        self.walls.push((cell, quad(x0, y0, x1, y1)));
    }

    fn geo(&self) -> DungeonGeometry {
        DungeonGeometry::build(&self.graph, &self.portals, &self.floors, &self.walls)
    }

    fn unlink(&mut self, a: u32, b: u32) {
        self.graph
            .get_mut(&a)
            .unwrap()
            .neighbors
            .retain(|&n| n != b);
        self.graph
            .get_mut(&b)
            .unwrap()
            .neighbors
            .retain(|&n| n != a);
    }
}

fn near(a: f64, b: f64, tol: f64, what: &str) {
    assert!(
        (a - b).abs() <= tol,
        "{what}: {a} is not within {tol} of {b}"
    );
}

fn seg_dist(px: f64, py: f64, ax: f64, ay: f64, bx: f64, by: f64) -> f64 {
    let (dx, dy) = (bx - ax, by - ay);
    let l2 = dx * dx + dy * dy;
    let t = if l2 < 1e-12 {
        0.0
    } else {
        (((px - ax) * dx + (py - ay) * dy) / l2).clamp(0.0, 1.0)
    };
    let (cx, cy) = (ax + dx * t - px, ay + dy * t - py);
    (cx * cx + cy * cy).sqrt()
}

fn pts_text(pts: &[PatrolPoint]) -> String {
    pts.iter()
        .map(|p| format!("({},{})", fixed(p.x, 1), fixed(p.y, 1)))
        .collect::<Vec<_>>()
        .join(" ")
}

fn path(
    d: &Dungeon,
    geo: Option<&DungeonGeometry>,
    s: (f64, f64),
    e: (f64, f64),
    cells: &[u32],
) -> Vec<PatrolPoint> {
    build_path_points(
        cells,
        &d.graph,
        geo,
        None,
        (s.0, s.1, 0.0),
        (e.0, e.1, 0.0),
        true,
        &mut PatrolLog::new(),
    )
    .0
}

/// Every leg, start to points to destination, on the floor of `cells` and clear of walls.
fn legs_clear(
    geo: &DungeonGeometry,
    cells: &[u32],
    s: (f64, f64),
    pts: &[PatrolPoint],
    d: (f64, f64),
) -> bool {
    let mut xs = vec![s];
    xs.extend(pts.iter().map(|p| (p.x, p.y)));
    xs.push(d);
    xs.windows(2)
        .all(|w| geo.segment_clear(cells, w[0].0, w[0].1, 0.0, w[1].0, w[1].1, 0.0, 0.45))
}

fn patrol(
    d: &Dungeon,
    start: u32,
    geo: Option<&DungeonGeometry>,
    o: Option<&DungeonPatrolOptions>,
) -> LaidRoute {
    build_patrol_route(
        &d.graph,
        start,
        None,
        geo,
        o,
        &[],
        None,
        &mut PatrolLog::new(),
    )
}

fn clear_at(geo: &DungeonGeometry, p: &PatrolPoint) -> f64 {
    geo.clearance(p.x, p.y, p.z, 3.0)
}

#[test]
fn doorways_dead_ends_of_up_to_3_cells_trimmed_and_a_longer_one_walked_until_3_are_left() {
    let mut g = G::default();
    let place = |c: u32| (f64::from(c >> 8 & 0xFF) * 2.4, f64::from(c & 0xFF) * 2.4);
    for (a, b) in [
        (1, 2),
        (2, 3),
        (3, 4),
        (4, 1),
        (1, 0x10),
        (1, 0x20),
        (0x20, 0x21),
        (0x21, 0x22),
        (2, 0x30),
        (0x30, 0x31),
        (0x31, 0x32),
        (0x32, 0x33),
        (0x33, 0x34),
    ] {
        g.link_with(a, b, place);
    }
    let all = g.all();
    let kept = trim_dead_end_pockets(&g.graph, &all, 3, 3, None, 10.0);
    assert!(!kept.contains(&0x10));
    assert!(!kept.overlaps([0x20, 0x21, 0x22]));
    assert!(kept.is_superset_of([0x30, 0x31]) && !kept.overlaps([0x32, 0x33, 0x34]));
    assert!(kept.is_superset_of([1, 2, 3, 4]));
    let keep_start =
        trim_dead_end_pockets(&g.graph, &all, 0x10, PATROL_MAX_DEAD_END_CELLS, None, 10.0);
    assert!(
        keep_start.contains(&0x10),
        "the start cell is never trimmed"
    );
}

fn room_and_corridor() -> (Dungeon, u32, u32) {
    let mut d = Dungeon::doorways();
    let room = d.cell(0.0, 0.0, 10.0, 10.0);
    let corr = d.cell(10.0, 2.35, 20.0, 7.65);
    d.open_x(room, corr, 10.0, 2.35, 7.65);
    (d, room, corr)
}

#[test]
fn doorways_approach_and_exit_points_centred_on_the_opening_and_marked() {
    let (d, room, corr) = room_and_corridor();
    let geo = d.geo();
    let pts = path(&d, Some(&geo), (1.0, 9.0), (18.0, 5.0), &[room, corr]);
    assert_eq!(pts.len(), 2, "an approach and an exit: {}", pts_text(&pts));
    near(pts[0].x, 6.0, 1e-3, "approach 4 m in front");
    near(pts[0].y, 5.0, 1e-3, "approach centred");
    near(pts[1].x, 14.0, 1e-3, "exit 4 m beyond");
    near(pts[1].y, 5.0, 1e-3, "exit centred");
    assert!(pts.iter().all(|p| p.doorway), "both marked");
    let old = path(&d, None, (1.0, 9.0), (18.0, 5.0), &[room, corr]);
    assert!(!old.iter().any(|p| p.doorway), "without the map, unmarked");

    let mut d2 = Dungeon::doorways();
    let big = d2.cell(0.0, 0.0, 10.0, 20.0);
    let side = d2.cell(10.0, 13.0, 20.0, 18.0);
    d2.open_x(big, side, 10.0, 13.0, 18.0);
    let g2 = d2.geo();
    let p2 = path(&d2, Some(&g2), (2.0, 2.0), (18.0, 15.5), &[big, side]);
    near(p2[0].y, 15.5, 1e-3, "approach on the opening's centre line");
    near(p2[1].y, 15.5, 1e-3, "exit on it too");
}

#[test]
fn doorways_openings_close_together_are_one_run() {
    let mut d = Dungeon::doorways();
    let room = d.cell(0.0, 0.0, 10.0, 10.0);
    let j1 = d.cell(10.0, 2.35, 10.7, 7.65);
    let j2 = d.cell(10.7, 2.35, 11.4, 7.65);
    let corr = d.cell(11.4, 2.35, 21.4, 7.65);
    d.open_x(room, j1, 10.0, 2.35, 7.65);
    d.open_x(j1, j2, 10.7, 2.35, 7.65);
    d.open_x(j2, corr, 11.4, 2.35, 7.65);
    let geo = d.geo();
    let pts = path(
        &d,
        Some(&geo),
        (2.0, 5.0),
        (20.0, 5.0),
        &[room, j1, j2, corr],
    );
    let xs: Vec<f64> = pts.iter().map(|p| p.x).collect();
    assert!(
        xs.windows(2).all(|w| w[1] > w[0]),
        "x only increases: {xs:?}"
    );
    assert_eq!(xs.iter().filter(|&&x| x > 9.9 && x < 11.5).count(), 0);
    near(xs[0], 6.0, 1e-3, "one approach");
    near(xs[xs.len() - 1], 15.4, 1e-3, "one exit");
    assert!(pts.iter().all(|p| (p.y - 5.0).abs() < 1e-3));
}

/// A 3 by 3 room of 10 m cells joined by wide openings.
fn big_room_in(d: &mut Dungeon, y_off: f64) -> [[u32; 3]; 3] {
    let mut c = [[0u32; 3]; 3];
    for (i, col) in c.iter_mut().enumerate() {
        for (j, cell) in col.iter_mut().enumerate() {
            let (x, y) = (10.0 * f(i), y_off + 10.0 * f(j));
            *cell = d.cell(x, y, x + 10.0, y + 10.0);
        }
    }
    for i in 0..3 {
        for j in 0..3 {
            let (x, y) = (10.0 * f(i), y_off + 10.0 * f(j));
            if i < 2 {
                d.open_x(c[i][j], c[i + 1][j], x + 10.0, y, y + 10.0);
            }
            if j < 2 {
                d.open_y(c[i][j], c[i][j + 1], y + 10.0, x, x + 10.0);
            }
        }
    }
    c
}

#[test]
fn rooms_wide_openings_and_one_origin_make_one_room_and_hazards_never_merge() {
    let mut d = Dungeon::doorways();
    let c = big_room_in(&mut d, 0.0);
    let west = d.cell(-10.0, 22.35, 0.0, 27.65);
    d.open_x(west, c[0][2], 0.0, 22.35, 27.65);
    let geo = d.geo();
    let rooms = build_rooms(&d.graph, &geo, None, true);
    let r = rooms.room_of[&c[1][1]];
    assert_eq!(rooms.cells[r].len(), 9);
    assert_ne!(rooms.room_of[&west], r);
    let hz: BTreeSet<u32> = [c[1][1]].into();
    let wh = build_rooms(&d.graph, &geo, Some(&hz), true);
    assert_eq!(wh.cells[wh.room_of[&c[1][1]]].len(), 1);
    assert_eq!(wh.cells[wh.room_of[&c[0][0]]].len(), 8);

    let mut j = Dungeon::doorways();
    let p1 = j.cell(0.0, 0.0, 10.0, 10.0);
    let p2 = j.cell(2.0, 2.0, 8.0, 8.0);
    let off = j.cell(10.0, 2.35, 20.0, 7.65);
    j.open_x(p1, off, 10.0, 2.35, 7.65);
    j.open_y(p1, p2, 2.0, 2.35, 7.65);
    let jr = build_rooms(&j.graph, &j.geo(), None, true);
    assert_eq!(jr.room_of[&p1], jr.room_of[&p2]);
    assert_ne!(jr.room_of[&off], jr.room_of[&p1]);
}

fn big_room_with_doors(d: &mut Dungeon) -> ([[u32; 3]; 3], u32, u32) {
    let c = big_room_in(d, 0.0);
    let west = d.cell(-10.0, 22.35, 0.0, 27.65);
    let east = d.cell(30.0, 2.35, 40.0, 7.65);
    d.open_x(west, c[0][2], 0.0, 22.35, 27.65);
    d.open_x(c[2][0], east, 30.0, 2.35, 7.65);
    (c, west, east)
}

#[test]
fn rooms_a_big_room_is_crossed_straight_from_door_to_door() {
    let mut d = Dungeon::doorways();
    let (c, west, east) = big_room_with_doors(&mut d);
    let geo = d.geo();
    let cells = [west, c[0][2], c[1][2], c[1][1], c[2][1], c[2][0], east];
    let pts = path(&d, Some(&geo), (-8.0, 25.0), (38.0, 5.0), &cells);
    assert_eq!(pts.len(), 4, "{}", pts_text(&pts));
    near(pts[1].x, 4.0, 1e-3, "in through the west doorway");
    near(
        pts[2].x,
        26.0,
        1e-3,
        "straight to the east doorway's approach",
    );
    near(pts[2].y, 5.0, 1e-3, "centred on it");
    assert_eq!(
        path(&d, None, (-8.0, 25.0), (38.0, 5.0), &cells).len(),
        12,
        "the old walk"
    );
}

#[test]
fn rooms_an_l_shaped_rooms_crossing_goes_round_the_corner() {
    let mut d = Dungeon::doorways();
    let c00 = d.cell(0.0, 0.0, 10.0, 10.0);
    let c01 = d.cell(0.0, 10.0, 10.0, 20.0);
    let c10 = d.cell(10.0, 0.0, 20.0, 10.0);
    d.open_y(c00, c01, 10.0, 0.0, 10.0);
    d.open_x(c00, c10, 10.0, 0.0, 10.0);
    let west = d.cell(-10.0, 12.35, 0.0, 17.65);
    let east = d.cell(20.0, 2.35, 30.0, 7.65);
    d.open_x(west, c01, 0.0, 12.35, 17.65);
    d.open_x(c10, east, 20.0, 2.35, 7.65);
    let geo = d.geo();
    let pts = path(
        &d,
        Some(&geo),
        (-8.0, 15.0),
        (28.0, 5.0),
        &[west, c01, c00, c10, east],
    );
    let room = [c00, c01, c10];
    let turns: Vec<PatrolPoint> = pts.iter().filter(|p| !p.doorway).copied().collect();
    assert_eq!(turns.len(), 1, "{}", pts_text(&pts));
    assert!(legs_clear(&geo, &room, (4.0, 15.0), &turns, (16.0, 5.0)));
    assert!(!geo.segment_clear(&room, 4.0, 15.0, 0.0, 16.0, 5.0, 0.0, 0.45));
    near(pts[pts.len() - 1].y, 5.0, 1e-3, "out through the east door");
}

#[test]
fn rooms_a_pillar_in_the_way_bends_the_crossing_round_it() {
    let mut d = Dungeon::doorways();
    let (c, west, east) = big_room_with_doors(&mut d);
    d.wall(c[1][1], 11.0, 19.0, 19.0, 11.0);
    let geo = d.geo();
    let room: Vec<u32> = (0..9).map(|k| c[k / 3][k % 3]).collect();
    let pts = path(
        &d,
        Some(&geo),
        (-8.0, 25.0),
        (38.0, 5.0),
        &[west, c[0][2], c[1][2], c[1][1], c[2][1], c[2][0], east],
    );
    let turns: Vec<PatrolPoint> = pts.iter().filter(|p| !p.doorway).copied().collect();
    assert!(!turns.is_empty());
    assert!(!geo.segment_clear(&room, 4.0, 25.0, 0.0, 26.0, 5.0, 0.0, 0.45));
    assert!(legs_clear(&geo, &room, (4.0, 25.0), &turns, (26.0, 5.0)));
}

/// The big room with doors and a corridor loop round its north side.
fn loop_dungeon_in(mut d: Dungeon) -> (Dungeon, [[u32; 3]; 3], u32, u32, u32) {
    let (c, west, east) = big_room_with_doors(&mut d);
    let up1 = d.cell(-10.0, 27.65, -4.7, 37.65);
    d.open_y(west, up1, 27.65, -10.0, -4.7);
    let top1 = d.cell(-10.0, 37.65, 10.0, 42.95);
    d.open_y(up1, top1, 37.65, -10.0, -4.7);
    let top2 = d.cell(10.0, 37.65, 30.0, 42.95);
    d.open_x(top1, top2, 10.0, 37.65, 42.95);
    let top3 = d.cell(30.0, 37.65, 45.3, 42.95);
    d.open_x(top2, top3, 30.0, 37.65, 42.95);
    let down1 = d.cell(40.0, 7.65, 45.3, 37.65);
    d.open_y(down1, top3, 37.65, 40.0, 45.3);
    let corner = d.cell(40.0, 2.35, 45.3, 7.65);
    d.open_y(corner, down1, 7.65, 40.0, 45.3);
    d.open_x(east, corner, 40.0, 2.35, 7.65);
    (d, c, west, top2, east)
}

fn loop_dungeon() -> (Dungeon, [[u32; 3]; 3], u32, u32, u32) {
    loop_dungeon_in(Dungeon::doorways())
}

/// Every narrow opening of the dungeon passed within `tol` of its centre.
fn every_doorway_walked(d: &Dungeon, geo: &DungeonGeometry, pts: &[PatrolPoint], tol: f64) {
    for n in d.graph.values() {
        for &m in &n.neighbors {
            if n.cell >= m {
                continue;
            }
            let Some(door) = geo.try_get_doorway(n.cell, m).filter(|d| !d.is_wide()) else {
                continue;
            };
            let best = (0..pts.len())
                .map(|i| {
                    let (p, q) = (pts[i], pts[(i + 1) % pts.len()]);
                    seg_dist(door.x, door.y, p.x, p.y, q.x, q.y)
                })
                .fold(f64::MAX, f64::min);
            assert!(
                best < tol,
                "through ({:.1}, {:.1}): {best:.2}",
                door.x,
                door.y
            );
        }
    }
}

#[test]
fn patrol_a_loop_through_a_big_room_has_no_points_inside_and_takes_every_doorway() {
    let (d, _, west, _, _) = loop_dungeon();
    let geo = d.geo();
    let route = patrol(&d, west, Some(&geo), None);
    assert!(!route.points.is_empty());
    assert_eq!(route.shape, RouteShape::Circular);
    let inside = route
        .points
        .iter()
        .filter(|p| p.x > 4.5 && p.x < 25.5 && p.y > 4.5 && p.y < 25.5)
        .count();
    assert_eq!(inside, 0, "{}", pts_text(&route.points));
    every_doorway_walked(&d, &geo, &route.points, 0.3);
    let old = patrol(&d, west, None, None);
    let old_inside = old
        .points
        .iter()
        .filter(|p| p.x > 3.0 && p.x < 27.0 && p.y > 3.0 && p.y < 27.0)
        .count();
    assert!(
        old_inside >= 4,
        "the old walk wandered through the room ({old_inside})"
    );
}

#[test]
fn patrol_a_big_dead_end_room_is_looked_into() {
    let (mut d, c, west, top2, east) = loop_dungeon();
    d.unlink(east, c[2][0]);
    let ring_a = d.cell(15.0, 42.95, 20.3, 52.95);
    let ring_b = d.cell(15.0, 52.95, 30.0, 58.25);
    let ring_c = d.cell(24.7, 42.95, 30.0, 52.95);
    d.open_y(top2, ring_a, 42.95, 15.0, 20.3);
    d.open_y(ring_a, ring_b, 52.95, 15.0, 20.3);
    d.open_y(ring_c, ring_b, 52.95, 24.7, 30.0);
    d.open_y(top2, ring_c, 42.95, 24.7, 30.0);
    let geo = d.geo();
    let middle = |r: &LaidRoute| {
        r.points
            .iter()
            .any(|p| p.x > 10.0 && p.x < 20.0 && p.y > 10.0 && p.y < 20.0)
    };
    assert!(
        middle(&patrol(&d, west, Some(&geo), None)),
        "into the dead-end room"
    );
    let at40 = opts(|o| o.look_in_room_meters = 40.0);
    assert!(
        !middle(&patrol(&d, west, Some(&geo), Some(&at40))),
        "not from 40 m"
    );
    let at20 = opts(|o| o.look_in_room_meters = 20.0);
    assert!(
        middle(&patrol(&d, west, Some(&geo), Some(&at20))),
        "from 20 m it is"
    );
}

#[test]
fn patrol_distance_from_walls_is_kept_by_every_point() {
    let (d, _, west, _, _) = loop_dungeon();
    let geo = d.geo();
    let least = |wall: f64| {
        let o = opts(|o| o.wall_clearance = wall);
        let r = patrol(&d, west, Some(&geo), Some(&o));
        assert!(!r.points.is_empty());
        r.points
            .iter()
            .map(|p| clear_at(&geo, p))
            .fold(f64::MAX, f64::min)
    };
    for wall in [0.5, 1.0, 1.5, 2.0] {
        let l = least(wall);
        assert!(l >= wall - 0.02, "{wall} m: least {l:.2}");
    }
    assert!(least(2.0) > least(0.5) + 0.5);
}

#[test]
fn doorways_a_doorway_point_near_a_far_wall_moves_back_along_the_centre_line() {
    let mut d = Dungeon::doorways();
    let room = d.cell(0.0, 0.0, 10.0, 10.0);
    let corr = d.cell(10.0, -10.0, 14.6, 20.0);
    d.open_x(room, corr, 10.0, 2.35, 7.65);
    d.wall(corr, 14.6, -10.0, 14.6, 20.0);
    let geo = d.geo();
    let pts = path(&d, Some(&geo), (2.0, 5.0), (12.3, -8.0), &[room, corr]);
    let exit = *pts.iter().find(|p| p.x > 10.0).unwrap();
    near(exit.y, 5.0, 1e-3, "on the centre line");
    // 2026-12-14: with the wall distance at 2.5 m (it was 1) a corridor narrower than twice it
    // gets its middle (x 12.0 here), not a point 1 m off the far wall (x 13.5, as before).
    assert!(
        (11.8..=12.8).contains(&exit.x),
        "in the corridor's middle, not by its far wall (x {:.2})",
        exit.x
    );
    let clear = clear_at(&geo, &exit);
    assert!(clear >= 1.95, "2 m or more from the walls ({clear:.2})");
    assert!(exit.doorway);
    near(pts[0].x, 6.0, 1e-3, "the approach keeps its 4 m");
}

#[test]
fn doorways_in_a_chamfered_bend_the_points_come_off_the_outer_wall() {
    let mut d = Dungeon::doorways();
    let west = d.cell(-10.0, 0.0, 0.0, 3.33);
    let corner = d.cell_poly(
        2.5,
        4.2,
        &[
            (0.0, 0.0, 0.0),
            (6.67, 6.67, 0.0),
            (3.33, 6.67, 0.0),
            (0.0, 3.33, 0.0),
        ],
    );
    let north = d.cell(3.33, 6.67, 6.67, 16.67);
    d.open_x(west, corner, 0.0, 0.0, 3.33);
    d.open_y(corner, north, 6.67, 3.33, 6.67);
    d.wall(corner, 0.0, 0.0, 6.67, 6.67);
    d.wall(corner, 0.0, 3.33, 3.33, 6.67);
    d.wall(west, -10.0, 0.0, 0.0, 0.0);
    d.wall(west, -10.0, 3.33, 0.0, 3.33);
    d.wall(north, 3.33, 6.67, 3.33, 16.67);
    d.wall(north, 6.67, 6.67, 6.67, 16.67);
    let geo = d.geo();
    let pts = path(
        &d,
        Some(&geo),
        (-8.0, 1.67),
        (5.0, 15.0),
        &[west, corner, north],
    );
    let text = pts_text(&pts);
    assert!(
        pts.iter().any(|p| p.x >= -0.01 && p.y < 6.67)
            && pts.iter().any(|p| p.x > 0.0 && p.y <= 6.68),
        "{text}"
    );
    assert!(pts.len() <= 5, "{text}");
    for p in &pts {
        assert!(clear_at(&geo, p) >= 0.98, "({:.2}, {:.2}) {text}", p.x, p.y);
    }
    assert!(legs_clear(
        &geo,
        &[west, corner, north],
        (-8.0, 1.67),
        &pts,
        (5.0, 15.0)
    ));
}

#[test]
fn patrol_a_dead_ends_look_in_point_comes_out_of_the_end_cap() {
    let (mut d, _, _, _, _) = loop_dungeon();
    let corner = d
        .graph
        .values()
        .find(|n| (n.x - 42.65).abs() < 0.01 && (n.y - 5.0).abs() < 0.01)
        .unwrap()
        .cell;
    let dead = d.cell_poly(
        55.8,
        5.0,
        &[
            (45.3, 2.35, 0.0),
            (53.7, 2.35, 0.0),
            (53.7, 7.65, 0.0),
            (45.3, 7.65, 0.0),
        ],
    );
    d.floors.push((
        dead,
        vec![v(53.7, 7.65, 0.0), v(53.7, 2.35, 0.0), v(55.3, 5.0, 2.0)],
    ));
    d.open_x(corner, dead, 45.3, 2.35, 7.65);
    let geo = d.geo();
    let route = patrol(&d, dead, Some(&geo), None);
    let look_in: Vec<&PatrolPoint> = route
        .points
        .iter()
        .filter(|p| p.x > 46.0 && (p.y - 5.0).abs() < 1.0)
        .collect();
    assert!(!look_in.is_empty(), "{}", pts_text(&route.points));
    assert!(!route.points.iter().any(|p| p.x > 53.7));
    for p in look_in {
        assert!(clear_at(&geo, p) >= 0.98, "({:.2}, {:.2})", p.x, p.y);
    }
}

#[test]
fn legs_a_leg_cutting_an_inside_corner_gets_a_corner() {
    let mut d = Dungeon::doorways();
    let down = d.cell(0.0, 3.33, 3.33, 13.33);
    let turn = d.cell(0.0, 0.0, 3.33, 3.33);
    let across = d.cell(3.33, 0.0, 13.33, 3.33);
    d.open_y(turn, down, 3.33, 0.0, 3.33);
    d.open_x(turn, across, 3.33, 0.0, 3.33);
    d.wall(down, 3.33, 3.33, 3.33, 13.33);
    d.wall(across, 3.33, 3.33, 13.33, 3.33);
    let geo = d.geo();
    let mut log = PatrolLog::new();
    let mut pts = vec![
        log.point(1.67, 8.0, 0.0, false),
        log.point(9.0, 1.67, 0.0, false),
    ];
    assert!(
        geo.leg_clearance(1.67, 8.0, 0.0, 9.0, 1.67, 0.0, 1.0, 0.5)
            .0
            < 0.3
    );
    keep_legs_off_walls(&geo, &mut pts, false, 1.0, &mut log);
    assert!(pts.len() >= 3, "a corner put in");
    for w in pts.windows(2) {
        let least = geo
            .leg_clearance(w[0].x, w[0].y, 0.0, w[1].x, w[1].y, 0.0, 1.0, 0.5)
            .0;
        assert!(least >= 0.6, "{least:.2}");
    }
}

// ── Sweep ───────────────────────────────────────────────────────────────────────────────────

fn pillar_hall() -> (Dungeon, Vec<Vec<u32>>) {
    let (n, size) = (10usize, 5.0);
    let mut d = Dungeon::doorways();
    let mut c = vec![vec![0u32; n]; n];
    for (i, col) in c.iter_mut().enumerate() {
        for (j, cell) in col.iter_mut().enumerate() {
            *cell = d.cell(f(i) * size, f(j) * size, f(i + 1) * size, f(j + 1) * size);
        }
    }
    for i in 0..n {
        for j in 0..n {
            let (x0, y0) = (f(i) * size, f(j) * size);
            if i + 1 < n {
                d.open_x(c[i][j], c[i + 1][j], x0 + size, y0 + 1.0, y0 + 4.0);
            }
            if j + 1 < n {
                d.open_y(c[i][j], c[i][j + 1], y0 + size, x0 + 1.0, x0 + 4.0);
            }
        }
    }
    (d, c)
}

fn sweep_opts(sight: f64) -> DungeonPatrolOptions {
    opts(|o| {
        o.coverage = PatrolCoverage::Sweep;
        o.sight_meters = sight;
    })
}

#[test]
fn sweep_a_pillar_hall_is_walked_in_lanes_with_far_fewer_points() {
    let (d, c) = pillar_hall();
    let geo = d.geo();
    let whole = patrol(&d, c[0][0], Some(&geo), None);
    let o = sweep_opts(15.0);
    let mut log = PatrolLog::new();
    let sweep = build_patrol_route(
        &d.graph,
        c[0][0],
        None,
        Some(&geo),
        Some(&o),
        &[],
        None,
        &mut log,
    );
    assert!(
        !sweep.points.is_empty() && sweep.points.len() * 2 < whole.points.len(),
        "sweep {} points, whole {}",
        sweep.points.len(),
        whole.points.len()
    );
    assert_eq!(log.last_sweep_seen, log.last_sweep_cells, "every cell seen");
    assert!(
        log.last_sweep_stops > 1 && log.last_sweep_stops < 40,
        "{} stops",
        log.last_sweep_stops
    );
    let mut worst: f64 = 0.0;
    let pts = &sweep.points;
    for n in d.graph.values() {
        let best = (0..pts.len())
            .map(|i| {
                let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
                seg_dist(n.x, n.y, a.x, a.y, b.x, b.y)
            })
            .fold(f64::MAX, f64::min);
        worst = worst.max(best);
    }
    assert!(
        worst <= 17.5,
        "the farthest cell is {worst:.1} m from the route"
    );
    let stops15 = log.last_sweep_stops;
    let o30 = sweep_opts(30.0);
    let mut log30 = PatrolLog::new();
    build_patrol_route(
        &d.graph,
        c[0][0],
        None,
        Some(&geo),
        Some(&o30),
        &[],
        None,
        &mut log30,
    );
    assert!(
        log30.last_sweep_stops < stops15,
        "{} vs {stops15}",
        log30.last_sweep_stops
    );
}

#[test]
fn sweep_a_wall_blocks_sight_so_two_corridors_side_by_side_are_both_walked() {
    let mut d = Dungeon::doorways();
    let (mut a, mut b) = ([0u32; 8], [0u32; 8]);
    for i in 0..8 {
        a[i] = d.cell(f(i) * 5.0, 0.0, f(i) * 5.0 + 5.0, 5.0);
        b[i] = d.cell(f(i) * 5.0, 5.0, f(i) * 5.0 + 5.0, 10.0);
    }
    for i in 0..7 {
        d.open_x(a[i], a[i + 1], f(i) * 5.0 + 5.0, 1.0, 4.0);
        d.open_x(b[i], b[i + 1], f(i) * 5.0 + 5.0, 6.0, 9.0);
    }
    d.open_y(a[0], b[0], 5.0, 1.0, 4.0);
    d.open_y(a[7], b[7], 5.0, 36.0, 39.0);
    for i in 1..7 {
        d.wall(a[i], f(i) * 5.0, 5.0, f(i) * 5.0 + 5.0, 5.0);
        d.wall(b[i], f(i) * 5.0, 5.0, f(i) * 5.0 + 5.0, 5.0);
    }
    let geo = d.geo();
    let o = sweep_opts(15.0);
    let mut log = PatrolLog::new();
    let sweep = build_patrol_route(
        &d.graph,
        a[0],
        None,
        Some(&geo),
        Some(&o),
        &[],
        None,
        &mut log,
    );
    assert_eq!(log.last_sweep_seen, log.last_sweep_cells);
    let leg = |side: &dyn Fn(f64) -> bool| {
        let p = &sweep.points;
        (0..p.len()).any(|i| {
            let (s, t) = (p[i], p[(i + 1) % p.len()]);
            s.x.min(t.x) < 20.0 && s.x.max(t.x) > 20.0 && side(s.y) && side(t.y)
        })
    };
    assert!(
        leg(&|y| y < 5.0) && leg(&|y| y > 5.0),
        "{}",
        pts_text(&sweep.points)
    );
}

// ── Portals ─────────────────────────────────────────────────────────────────────────────────

fn portal_at(x: f64, y: f64, z: f64, r: f64) -> PatrolPortal {
    let mut p = PatrolPortal::new(0x7E7E_9001, "Test Portal", x, y, z);
    p.radius = r;
    p
}

fn portal(x: f64, y: f64) -> PatrolPortal {
    portal_at(x, y, 0.0, PORTAL_KEEP_OUT_DEFAULT)
}

fn nearest(pts: &[PatrolPoint], px: f64, py: f64, closed: bool) -> (f64, f64) {
    let (mut point, mut leg) = (f64::MAX, f64::MAX);
    for i in 0..pts.len() {
        point = point.min(((pts[i].x - px).powi(2) + (pts[i].y - py).powi(2)).sqrt());
        if i + 1 < pts.len() || (closed && pts.len() > 1) {
            let b = pts[(i + 1) % pts.len()];
            leg = leg.min(seg_dist(px, py, pts[i].x, pts[i].y, b.x, b.y));
        }
    }
    (point, leg)
}

fn kept_out(route: &LaidRoute, p: &PatrolPortal, what: &str) {
    let (point, leg) = nearest(&route.points, p.x, p.y, true);
    assert!(route.points.len() >= 2, "{what}: a patrol");
    assert!(
        point >= p.radius - 0.02,
        "{what}: nearest point {point:.2}: {}",
        pts_text(&route.points)
    );
    assert!(leg >= p.radius - 0.02, "{what}: nearest leg {leg:.2}");
}

fn portal_patrol(
    d: &Dungeon,
    start: u32,
    geo: Option<&DungeonGeometry>,
    o: Option<&DungeonPatrolOptions>,
    portals: &[PatrolPortal],
    start_at: Option<(f64, f64, f64)>,
) -> (LaidRoute, Vec<PortalAvoidance>) {
    let mut log = PatrolLog::new();
    let r = build_patrol_route(&d.graph, start, None, geo, o, portals, start_at, &mut log);
    (r, log.last_portal_avoidance.unwrap_or_default())
}

#[test]
fn portals_a_patrol_through_a_room_with_a_portal_keeps_out_and_walks_every_doorway() {
    let (d, _, west, _, _) = loop_dungeon_in(Dungeon::new(0x7E7E_0100));
    let geo = d.geo();
    let p = portal(15.0, 15.0);
    let before = patrol(&d, west, Some(&geo), None);
    assert!(
        nearest(&before.points, p.x, p.y, true).1 < 1.0,
        "it ran through the middle"
    );
    let (route, report) = portal_patrol(&d, west, Some(&geo), None, std::slice::from_ref(&p), None);
    kept_out(&route, &p, "portal in the room");
    assert_eq!(report.len(), 1);
    assert!(report[0].bent >= 1, "{}", report[0].describe());
    assert!(report[0].closed.is_empty() && report[0].cut_cells.is_empty());
    assert!(report[0].clear(), "{}", report[0].describe());
    every_doorway_walked(&d, &geo, &route.points, 0.3);
    for q in &route.points {
        assert!(
            geo.on_walkable_floor(q.x, q.y, q.z),
            "({:.1}, {:.1})",
            q.x,
            q.y
        );
    }
    let far = portal_at(15.0, 15.0, 0.0, portal_keep_out_radius(3.0));
    near(far.radius, 5.0, 1e-9, "1.9 + 3.1 m");
    let (r2, _) = portal_patrol(&d, west, Some(&geo), None, std::slice::from_ref(&far), None);
    kept_out(&r2, &far, "a bigger keep-out");
}

fn nook_dungeon() -> (Dungeon, u32, u32, u32, PatrolPortal) {
    let mut d = Dungeon::new(0x7E7E_0100);
    let c = big_room_in(&mut d, -30.0);
    let start = d.cell(12.35, 0.0, 17.65, 10.0);
    let corridor = d.cell(12.35, 10.0, 17.65, 20.0);
    let nook = d.cell(12.35, 20.0, 17.65, 24.0);
    d.open_y(c[1][2], start, 0.0, 12.35, 17.65);
    d.open_y(start, corridor, 10.0, 12.35, 17.65);
    d.open_y(corridor, nook, 20.0, 12.35, 17.65);
    (d, start, corridor, nook, portal(15.0, 21.5))
}

fn everything() -> DungeonPatrolOptions {
    opts(|o| {
        o.coverage = PatrolCoverage::Everything;
        o.look_in_room_meters = 20.0;
    })
}

#[test]
fn portals_a_portal_in_a_dead_end_nook_is_turned_round_before() {
    let (d, start, corridor, nook, p) = nook_dungeon();
    let geo = d.geo();
    let ev = everything();
    let before = patrol(&d, start, Some(&geo), Some(&ev));
    let bp = nearest(&before.points, p.x, p.y, true).0;
    assert!(
        bp < PORTAL_TOUCH_METERS,
        "without it a point touches it ({bp:.2}): {}",
        pts_text(&before.points)
    );
    let (route, report) = portal_patrol(
        &d,
        start,
        Some(&geo),
        Some(&ev),
        std::slice::from_ref(&p),
        None,
    );
    kept_out(&route, &p, "portal in the nook");
    let r = &report[0];
    assert!(
        r.closed
            .iter()
            .any(|&(a, b)| (a == corridor && b == nook) || (a == nook && b == corridor)),
        "{}",
        r.describe()
    );
    let north = route.points.iter().map(|q| q.y).fold(f64::MIN, f64::max);
    assert!(
        north > 10.0 && north < p.y - p.radius,
        "northmost {north:.1}"
    );
    assert!(r.nearest < p.radius + 4.0, "{:.1}", r.nearest);
    assert!(route.points.iter().any(|q| q.y < -5.0));
}

#[test]
fn portals_the_cell_walk_without_the_map_keeps_out_too() {
    let (d, start, corridor, _, _) = nook_dungeon();
    let p = portal(15.0, 11.5);
    let ev = everything();
    let before = patrol(&d, start, None, Some(&ev));
    assert!(nearest(&before.points, p.x, p.y, true).0 < PORTAL_TOUCH_METERS);
    let (route, report) = portal_patrol(&d, start, None, Some(&ev), std::slice::from_ref(&p), None);
    kept_out(&route, &p, "cell walk");
    let r = &report[0];
    assert!(
        r.closed.contains(&(start, corridor)) || r.closed.contains(&(corridor, start)),
        "{}",
        r.describe()
    );
}

#[test]
fn portals_a_start_next_to_a_portal_walks_away_from_it_first_then_round_it() {
    let mut d = Dungeon::new(0x7E7E_0100);
    let room = d.cell(0.0, 0.0, 20.0, 20.0);
    let w = d.cell(-10.0, 7.35, 0.0, 12.65);
    let e = d.cell(20.0, 7.35, 30.0, 12.65);
    d.open_x(w, room, 0.0, 7.35, 12.65);
    d.open_x(room, e, 20.0, 7.35, 12.65);
    let wn = d.cell(-10.0, 12.65, -4.7, 30.0);
    let top = d.cell(-10.0, 30.0, 30.0, 35.3);
    let en = d.cell(24.7, 12.65, 30.0, 30.0);
    d.open_y(w, wn, 12.65, -10.0, -4.7);
    d.open_y(wn, top, 30.0, -10.0, -4.7);
    d.open_y(en, top, 30.0, 24.7, 30.0);
    d.open_y(e, en, 12.65, 24.7, 30.0);
    let geo = d.geo();
    let p = portal(10.0, 10.0);
    let (px, py) = (10.0, 12.0);
    let portals = [p.clone()];
    let mut log = PatrolLog::new();
    let walk = portal_walk_out(
        Some(&geo),
        &portals,
        px,
        py,
        0.0,
        1.0,
        None,
        None,
        0,
        &mut log,
    )
    .expect("a spot to walk out to");
    let wd = ((walk.x - p.x).powi(2) + (walk.y - p.y).powi(2)).sqrt();
    assert!(wd >= p.radius, "{wd:.2}");
    assert!(
        (walk.x - px) * (px - p.x) + (walk.y - py) * (py - p.y) > 0.0,
        "straight away"
    );
    for i in 0..=20 {
        let t = f64::from(i) / 20.0;
        let (x, y) = (px + (walk.x - px) * t, py + (walk.y - py) * t);
        assert!(((x - p.x).powi(2) + (y - p.y).powi(2)).sqrt() >= 2.0 - 1e-6);
    }
    let outside = portal_walk_out(
        Some(&geo),
        &portals,
        3.0,
        3.0,
        0.0,
        1.0,
        None,
        None,
        0,
        &mut log,
    );
    assert!(outside.is_none());
    let (route, _) = portal_patrol(
        &d,
        room,
        Some(&geo),
        None,
        &portals,
        Some((walk.x, walk.y, 0.0)),
    );
    kept_out(&route, &p, "start next to a portal");
    let first = log.point(10.0, 3.0, 0.0, false);
    let lead = portal_lead_in(
        &d.graph,
        Some(&geo),
        &portals,
        &walk,
        &first,
        1.0,
        None,
        &mut log,
    );
    assert!(!lead.is_empty(), "corners round it");
    let mut way = vec![walk];
    way.extend(&lead);
    way.push(first);
    let leg = nearest(&way, p.x, p.y, false).1;
    assert!(leg >= p.radius - 0.02, "{leg:.2}: {}", pts_text(&way));
    let a = log.point(3.0, 3.0, 0.0, false);
    let b = log.point(3.0, 17.0, 0.0, false);
    assert!(portal_lead_in(&d.graph, Some(&geo), &portals, &a, &b, 1.0, None, &mut log).is_empty());
}

#[test]
fn portals_a_start_on_a_portal_walks_out_towards_the_rooms_doorway() {
    let mut d = Dungeon::new(0x7E7E_0100);
    let room = d.cell(0.0, 0.0, 4.0, 8.0);
    let corr = d.cell(0.5, 8.0, 3.5, 20.0);
    d.open_y(room, corr, 8.0, 0.5, 3.5);
    let geo = d.geo();
    let p = portal(2.0, 2.0);
    let portals = [p.clone()];
    let (px, py) = (2.05, 1.95);
    let mut report = vec![PortalAvoidance::new(p.clone())];
    let mut log = PatrolLog::new();
    let walk = portal_walk_out(
        Some(&geo),
        &portals,
        px,
        py,
        0.0,
        1.0,
        Some(&mut report),
        Some(&d.graph),
        room,
        &mut log,
    )
    .expect("a spot");
    assert!(geo.on_walkable_floor(walk.x, walk.y, 0.0));
    assert!(walk.y > p.y + 3.0, "north: ({:.2}, {:.2})", walk.x, walk.y);
    assert!(((walk.x - p.x).powi(2) + (walk.y - p.y).powi(2)).sqrt() >= p.radius);
    assert!(
        geo.leg_clearance(px, py, 0.0, walk.x, walk.y, 0.0, 1.0, 0.3)
            .0
            >= 0.1
    );
    assert!(report[0].start_inside && !report[0].no_walk_out);
    assert!(
        report[0].describe().contains("walked out first"),
        "{}",
        report[0].describe()
    );
    let (route, _) = portal_patrol(
        &d,
        room,
        Some(&geo),
        None,
        &portals,
        Some((walk.x, walk.y, 0.0)),
    );
    kept_out(&route, &p, "start on a portal");
}

#[test]
fn portals_a_start_in_a_portal_with_no_spot_round_it_walks_nowhere() {
    let mut d = Dungeon::new(0x7E7E_0100);
    let room = d.cell(0.0, 0.0, 3.0, 3.0);
    let geo = d.geo();
    let p = portal(1.5, 1.5);
    let mut report = vec![PortalAvoidance::new(p.clone())];
    let walk = portal_walk_out(
        Some(&geo),
        &[p],
        1.5,
        1.6,
        0.0,
        1.0,
        Some(&mut report),
        Some(&d.graph),
        room,
        &mut PatrolLog::new(),
    );
    assert!(walk.is_none());
    assert!(report[0].start_inside && report[0].no_walk_out);
    assert!(report[0]
        .describe()
        .contains("no clear spot to walk out to"));
}

#[test]
fn portals_a_portal_across_the_starts_corridor_leaves_the_patrol_the_characters_side() {
    let mut d = Dungeon::new(0x7E7E_0100);
    let south = d.cell(-5.0, -10.0, 10.3, 0.0);
    let corr = d.cell(0.0, 0.0, 5.3, 20.0);
    let north = d.cell(-5.0, 20.0, 10.3, 30.0);
    let sw = d.cell(-15.0, -7.65, -5.0, -2.35);
    let nw = d.cell(-15.0, 22.35, -5.0, 27.65);
    d.open_y(south, corr, 0.0, 0.0, 5.3);
    d.open_y(corr, north, 20.0, 0.0, 5.3);
    d.open_x(sw, south, -5.0, -7.65, -2.35);
    d.open_x(nw, north, -5.0, 22.35, 27.65);
    let geo = d.geo();
    let p = portal(2.65, 10.0);
    let portals = [p.clone()];
    let ev = everything();
    let (n, _) = portal_patrol(
        &d,
        corr,
        Some(&geo),
        Some(&ev),
        &portals,
        Some((2.65, 16.0, 0.0)),
    );
    kept_out(&n, &p, "north of it");
    assert!(
        n.points.iter().all(|q| q.y > p.y),
        "{}",
        pts_text(&n.points)
    );
    assert!(n.points.iter().any(|q| q.y > 20.0));
    let (s, _) = portal_patrol(
        &d,
        corr,
        Some(&geo),
        Some(&ev),
        &portals,
        Some((2.65, 4.0, 0.0)),
    );
    kept_out(&s, &p, "south of it");
    assert!(
        s.points.iter().all(|q| q.y < p.y),
        "{}",
        pts_text(&s.points)
    );
    assert!(s.points.iter().any(|q| q.y < 0.0));
}

#[test]
fn portals_a_portal_on_another_level_changes_nothing() {
    let (d, _, west, _, _) = loop_dungeon_in(Dungeon::new(0x7E7E_0100));
    let geo = d.geo();
    let plain = patrol(&d, west, Some(&geo), None);
    let up = portal_at(15.0, 15.0, 6.0, PORTAL_KEEP_OUT_DEFAULT);
    let (route, report) = portal_patrol(&d, west, Some(&geo), None, &[up], None);
    assert_eq!(pts_text(&route.points), pts_text(&plain.points));
    let r = &report[0];
    assert!(
        r.nearest == f64::INFINITY && r.closed.is_empty() && r.bent == 0,
        "{}",
        r.describe()
    );
}
