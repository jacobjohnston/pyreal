//! RynthAi's own tests of the dungeon geometry, ported from `PlacedObjectTests.cs`,
//! `PlacedBandTests.cs`, the solids of `StaticCollisionTests.cs` and the geometry half of
//! `PatrolDoorwayTests.cs`, on the same made-up rooms. The tests that read the retail data files,
//! or walk a patrol over the map, are left to the ports of those parts.

use pyreal_primitives::Vec3;

use super::*;
use crate::dungeon::graph::Node;

fn v(x: f64, y: f64, z: f64) -> Vec3 {
    #[allow(clippy::cast_possible_truncation)]
    Vec3::new(x as f32, y as f32, z as f32)
}

fn near(a: f64, b: f64, tol: f64, what: &str) {
    assert!(
        (a - b).abs() <= tol,
        "{what}: {a} is not within {tol} of {b}"
    );
}

/// A closed box as 12 triangles (`PlacedObjectTests.Box`).
pub(crate) fn boxed(x0: f64, y0: f64, z0: f64, x1: f64, y1: f64, z1: f64) -> Vec<Vec3> {
    let c = [
        v(x0, y0, z0),
        v(x1, y0, z0),
        v(x1, y1, z0),
        v(x0, y1, z0),
        v(x0, y0, z1),
        v(x1, y0, z1),
        v(x1, y1, z1),
        v(x0, y1, z1),
    ];
    let f = [
        0, 2, 1, 0, 3, 2, 4, 5, 6, 4, 6, 7, 0, 1, 5, 0, 5, 4, 1, 2, 6, 1, 6, 5, 2, 3, 7, 2, 7, 6,
        3, 0, 4, 3, 4, 7,
    ];
    f.iter().map(|&i| c[i]).collect()
}

pub(crate) fn rect(x0: f64, y0: f64, x1: f64, y1: f64, z: f64) -> Vec<Vec3> {
    vec![v(x0, y0, z), v(x1, y0, z), v(x1, y1, z), v(x0, y1, z)]
}

fn vertical_quad(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<Vec3> {
    vec![
        v(x0, y0, 0.0),
        v(x1, y1, 0.0),
        v(x1, y1, 3.0),
        v(x0, y0, 3.0),
    ]
}

pub(crate) fn node(cell: u32, x: f64, y: f64, z: f32) -> Node {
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

/// The made-up dungeon of `PatrolDoorwayTests`: cells with rectangular floors at 0, openings 3 m
/// tall between them, walls 3 m tall.
#[derive(Default)]
struct Dungeon {
    graph: Graph,
    portals: Vec<(u32, Vec<Vec3>)>,
    floors: Vec<(u32, Vec<Vec3>)>,
    walls: Vec<(u32, Vec<Vec3>)>,
    next: u32,
}

impl Dungeon {
    fn new() -> Self {
        Self {
            next: 0x6346_0100,
            ..Self::default()
        }
    }

    /// A cell whose floor is the rectangle, its origin the middle.
    fn cell(&mut self, x0: f64, y0: f64, x1: f64, y1: f64) -> u32 {
        let id = self.next;
        self.next += 1;
        self.graph
            .insert(id, node(id, (x0 + x1) / 2.0, (y0 + y1) / 2.0, 0.0));
        self.floors.push((id, rect(x0, y0, x1, y1, 0.0)));
        id
    }

    fn open(&mut self, a: u32, b: u32, quad: Vec<Vec3>) {
        self.graph.get_mut(&a).unwrap().neighbors.push(b);
        self.graph.get_mut(&b).unwrap().neighbors.push(a);
        let mut rev = quad.clone();
        rev.reverse();
        self.portals.push((a, quad));
        self.portals.push((b, rev));
    }

    /// An opening between a and b on the line x, from y0 to y1.
    fn open_x(&mut self, a: u32, b: u32, x: f64, y0: f64, y1: f64) {
        self.open(a, b, vertical_quad(x, y0, x, y1));
    }

    /// An opening between a and b on the line y, from x0 to x1.
    fn open_y(&mut self, a: u32, b: u32, y: f64, x0: f64, x1: f64) {
        self.open(a, b, vertical_quad(x0, y, x1, y));
    }

    fn wall(&mut self, cell: u32, x0: f64, y0: f64, x1: f64, y1: f64) {
        self.walls.push((cell, vertical_quad(x0, y0, x1, y1)));
    }

    fn geo(&self) -> DungeonGeometry {
        DungeonGeometry::build(&self.graph, &self.portals, &self.floors, &self.walls)
    }
}

const CELL: u32 = 0x7E7E_0100;
const CELL_B: u32 = 0x7E7E_0101;
const UPPER: u32 = 0x7E7E_0102;
const LEDGE: u32 = 0x7E7E_0103;

/// A map of floors alone, every cell's origin at (10, 10) (`PlacedBandTests.Map`).
pub(crate) fn map(floors: &[(u32, Vec<Vec3>)]) -> DungeonGeometry {
    let mut graph = Graph::new();
    for (c, _) in floors {
        graph.entry(*c).or_insert_with(|| node(*c, 10.0, 10.0, 0.0));
    }
    DungeonGeometry::build(&graph, &[], floors, &[])
}

/// One 20 by 20 m room, floor at 0.
fn room() -> DungeonGeometry {
    map(&[(CELL, rect(0.0, 0.0, 20.0, 20.0, 0.0))])
}

fn add(geo: &mut DungeonGeometry, objs: &[(u32, u32, Vec<Vec3>)]) -> usize {
    geo.add_placed_objects(objs.iter().map(|(s, c, t)| (*s, *c, t.as_slice())), None)
}

fn info(geo: &DungeonGeometry, setup: u32) -> PlacedInfo {
    geo.placed_objects()
        .into_iter()
        .find(|p| p.setup == setup)
        .expect("listed")
}

fn concat(parts: &[Vec<Vec3>]) -> Vec<Vec3> {
    parts.iter().flatten().copied().collect()
}

#[test]
fn placed_objects_altar_arch_and_floating_slab() {
    let mut geo = room();
    near(
        geo.clearance(10.0, 13.0, 0.0, 3.0),
        3.0,
        0.01,
        "before, nothing within 3 m",
    );
    let added = add(
        &mut geo,
        &[
            (0x0200_0969, CELL, boxed(9.0, 9.4, 0.0, 11.0, 10.6, 1.0)), // an altar
            (
                0x0200_0001,
                CELL,
                concat(&[
                    boxed(3.0, 14.75, 0.0, 3.5, 15.25, 3.0), // an arch: two posts
                    boxed(6.0, 14.75, 0.0, 6.5, 15.25, 3.0),
                    boxed(3.0, 14.75, 2.5, 6.5, 15.25, 3.0), // and a beam over them
                ]),
            ),
            (0x0200_10E3, CELL, boxed(14.0, 4.0, 12.0, 16.0, 6.0, 12.3)), // a stone 12 m up
        ],
    );
    assert_eq!(
        added, 2,
        "the altar and the arch, the floating stone adds nothing"
    );
    assert!(
        geo.clearance(10.0, 10.0, 0.0, 3.0) == 0.0,
        "in the altar's middle no room"
    );
    assert!(geo.inside_placed(10.0, 10.0, 0.0) && geo.inside_placed(9.2, 9.6, 0.0));
    near(
        geo.clearance(10.0, 13.0, 0.0, 3.0),
        2.4,
        0.15,
        "2.4 m north of it",
    );
    near(
        geo.clearance(10.0, 11.6, 0.0, 3.0),
        1.0,
        0.15,
        "1 m north of it",
    );
    assert!(
        !geo.inside_placed(4.75, 15.0, 0.0),
        "under the arch between its posts"
    );
    assert!(
        geo.clearance(4.75, 15.0, 0.0, 3.0) >= 1.1,
        "room under the arch"
    );
    assert!(geo.inside_placed(3.25, 15.0, 0.0) && geo.clearance(3.25, 15.0, 0.0, 3.0) == 0.0);
    assert!(
        !geo.inside_placed(15.0, 5.0, 0.0),
        "under the floating stone"
    );
    assert!(
        !geo.inside_placed(10.0, 10.0, 6.0),
        "a floor 6 m up doesn't meet the altar"
    );
}

/// A table: its top 0.75 to 0.85 m on four 8 cm legs at its corners.
fn table(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<Vec3> {
    concat(&[
        boxed(x0, y0, 0.75, x1, y1, 0.85),
        boxed(x0, y0, 0.0, x0 + 0.08, y0 + 0.08, 0.75),
        boxed(x1 - 0.08, y0, 0.0, x1, y0 + 0.08, 0.75),
        boxed(x0, y1 - 0.08, 0.0, x0 + 0.08, y1, 0.75),
        boxed(x1 - 0.08, y1 - 0.08, 0.0, x1, y1, 0.75),
    ])
}

/// A ramp from x0 on the floor up to height h at x1, closed.
fn ramp(x0: f64, y0: f64, x1: f64, y1: f64, h: f64) -> Vec<Vec3> {
    let (a, b, c, d) = (
        v(x0, y0, 0.0),
        v(x1, y0, 0.0),
        v(x1, y1, 0.0),
        v(x0, y1, 0.0),
    );
    let (e, f) = (v(x1, y0, h), v(x1, y1, h));
    vec![
        a, c, b, a, d, c, // base, facing down
        a, e, f, a, f, d, // slope
        b, c, f, b, f, e, // high end
        a, b, e, d, f, c, // the two sides
    ]
}

#[test]
fn placed_band_heights() {
    let mut geo = room();
    let added = add(
        &mut geo,
        &[
            (0x7E7E_0011, CELL, table(4.0, 4.0, 5.6, 5.0)),
            (0x7E7E_0012, CELL, boxed(10.0, 4.0, 0.79, 12.0, 4.05, 0.92)), // a rail
            (0x7E7E_0013, CELL, boxed(14.0, 4.0, 1.6, 16.0, 4.3, 1.8)),    // a beam at 1.6
            (0x7E7E_0014, CELL, boxed(14.0, 8.0, 2.0, 16.0, 8.3, 2.2)),    // a beam at 2.0
            (0x7E7E_0015, CELL, boxed(4.0, 10.0, 0.0, 6.0, 10.5, 0.4)),    // a 0.4 m bench
            (0x7E7E_0016, CELL, boxed(10.0, 10.0, 0.0, 12.0, 12.0, 0.55)), // a 0.55 m dais
        ],
    );
    assert_eq!(added, 4, "the table, the rail, the low beam and the dais");
    assert_eq!(info(&geo, 0x7E7E_0011).class, PlacedClass::Obstacle);
    assert!(geo.inside_placed(4.8, 4.5, 0.0), "under the table's middle");
    assert!(geo.clearance(4.8, 4.5, 0.0, 3.0) == 0.0);
    near(
        info(&geo, 0x7E7E_0011).footprint_area,
        1.6,
        0.25,
        "the table's footprint is its top",
    );

    assert!(geo.inside_placed(11.0, 4.025, 0.0), "on the rail");
    assert!(!geo.segment_clear(&[CELL], 11.0, 2.0, 0.0, 11.0, 6.0, 0.0, 0.3));
    near(
        geo.clearance(11.0, 4.6, 0.0, 3.0),
        0.55,
        0.15,
        "half a metre off the rail",
    );

    assert!(
        geo.inside_placed(15.0, 4.15, 0.0),
        "under the beam at 1.6 m"
    );
    assert_eq!(info(&geo, 0x7E7E_0013).class, PlacedClass::Obstacle);
    assert!(
        !geo.inside_placed(15.0, 8.15, 0.0),
        "under the beam at 2.0 m"
    );
    assert_eq!(info(&geo, 0x7E7E_0014).class, PlacedClass::Overhead);
    assert!(geo.clearance(15.0, 8.15, 0.0, 3.0) > 1.0);

    assert_eq!(info(&geo, 0x7E7E_0015).class, PlacedClass::Low);
    assert!(!geo.inside_placed(5.0, 10.25, 0.0));
    let dais = info(&geo, 0x7E7E_0016);
    assert_eq!(dais.class, PlacedClass::StepOver);
    assert!(dais.on_map && geo.inside_placed(11.0, 11.0, 0.0));
}

#[test]
fn placed_band_fence_and_ramp() {
    let fence = vec![
        v(3.0, 12.0, 0.0),
        v(7.0, 16.0, 0.0),
        v(7.0, 16.0, 1.5),
        v(3.0, 12.0, 0.0),
        v(7.0, 16.0, 1.5),
        v(3.0, 12.0, 1.5),
    ];
    let objs = vec![
        (0x7E7E_0021, CELL, fence),
        (0x7E7E_0022, CELL, ramp(12.0, 14.0, 16.0, 16.0, 2.0)),
    ];
    let mut geo = room();
    add(&mut geo, &objs);
    assert!(geo.inside_placed(5.0, 14.0, 0.0), "on the fence's line");
    assert!(!geo.inside_placed(4.0, 15.0, 0.0) && !geo.inside_placed(6.0, 13.0, 0.0));
    assert!(
        geo.clearance(4.0, 15.0, 0.0, 3.0) >= 1.2,
        "its line a wall 1.4 m off"
    );
    let area = info(&geo, 0x7E7E_0021).footprint_area;
    assert!(
        area > 0.2 && area < 1.5,
        "its footprint is its line ({area})"
    );

    let r = info(&geo, 0x7E7E_0022);
    assert_eq!(r.class, PlacedClass::Connector, "the ramp");
    assert!(r.on_map && geo.inside_placed(15.0, 15.0, 0.0));
    near(r.floor, 0.0, 0.01, "its floor");

    let mut geo2 = room();
    let opts = PlacedObjectOptions {
        keep: Some(Box::new(|p: &PlacedInfo| p.class != PlacedClass::Connector)),
        source: None,
    };
    let n = geo2.add_placed_objects(
        objs.iter().map(|(s, c, t)| (*s, *c, t.as_slice())),
        Some(&opts),
    );
    assert_eq!(n, 1, "only the fence");
    assert!(!info(&geo2, 0x7E7E_0022).on_map && !geo2.inside_placed(15.0, 15.0, 0.0));
    assert_eq!(geo2.placed_objects().len(), 2);
}

#[test]
fn placed_band_floors() {
    let mut geo = map(&[
        (CELL, rect(0.0, 0.0, 20.0, 20.0, 0.0)),
        (UPPER, rect(0.0, 0.0, 8.0, 8.0, 4.0)),
        (LEDGE, rect(12.0, 0.0, 20.0, 8.0, 2.0)),
    ]);
    add(
        &mut geo,
        &[
            (0x7E7E_0031, UPPER, boxed(2.0, 2.0, 4.0, 3.0, 3.0, 5.0)),
            (0x7E7E_0032, LEDGE, boxed(14.0, 2.0, 2.0, 15.0, 3.0, 3.0)),
        ],
    );
    near(info(&geo, 0x7E7E_0031).floor, 4.0, 0.01, "on the balcony");
    assert!(geo.inside_placed(2.5, 2.5, 4.0) && !geo.inside_placed(2.5, 2.5, 0.0));
    near(info(&geo, 0x7E7E_0032).floor, 2.0, 0.01, "on the ledge");
    assert!(geo.inside_placed(14.5, 2.5, 2.0) && !geo.inside_placed(14.5, 2.5, 0.0));
    assert!(geo.clearance(14.5, 2.5, 0.0, 3.0) > 1.0 && geo.clearance(2.5, 2.5, 0.0, 3.0) > 1.0);

    let mut two = map(&[
        (CELL, rect(0.0, 0.0, 10.0, 10.0, 0.0)),
        (CELL_B, rect(10.0, 0.0, 20.0, 10.0, 0.0)),
    ]);
    add(
        &mut two,
        &[(0x7E7E_0033, CELL, boxed(8.0, 4.0, 0.0, 12.0, 6.0, 1.0))],
    );
    assert!(!two.segment_clear(&[CELL_B], 11.0, 1.0, 0.0, 11.0, 9.0, 0.0, 0.3));
    assert!(!two.segment_clear(&[CELL], 9.0, 1.0, 0.0, 9.0, 9.0, 0.0, 0.3));
    assert!(two.segment_clear(&[CELL_B], 15.0, 1.0, 0.0, 15.0, 9.0, 0.0, 0.3));
}

/// `p` turned by `deg` about `(ox, oy)` and moved by `(dx, dy)`.
fn turn(p: Vec3, ox: f64, oy: f64, deg: f64, dx: f64, dy: f64) -> Vec3 {
    let a = deg.to_radians();
    let (c, s) = (cos(a), sin(a));
    let (x, y) = (f64::from(p.x) - ox, f64::from(p.y) - oy);
    v(
        ox + dx + x * c - y * s,
        oy + dy + x * s + y * c,
        f64::from(p.z),
    )
}

#[test]
fn placed_band_copies_and_overlay() {
    let mut geo = room();
    let altar = boxed(3.0, 3.0, 0.0, 5.0, 3.6, 1.0);
    let turned: Vec<Vec3> = altar
        .iter()
        .map(|&p| turn(p, 3.0, 3.0, 30.0, 7.0, 7.0))
        .collect();
    add(
        &mut geo,
        &[(0x7E7E_0041, CELL, altar), (0x7E7E_0041, CELL, turned)],
    );
    assert_eq!(geo.cached_models(), 1, "one model for both copies");
    assert!(geo.inside_placed(4.0, 3.3, 0.0));
    let in_turned = turn(v(4.0, 3.3, 0.0), 3.0, 3.0, 30.0, 7.0, 7.0);
    let off_turned = turn(v(4.4, 2.5, 0.0), 3.0, 3.0, 30.0, 7.0, 7.0);
    assert!(geo.inside_placed(f64::from(in_turned.x), f64::from(in_turned.y), 0.0));
    assert!(!geo.inside_placed(f64::from(off_turned.x), f64::from(off_turned.y), 0.0));

    let mut room = room();
    near(
        room.clearance_memo(10.0, 11.6, 0.0, 3.0),
        3.0,
        0.01,
        "an empty room",
    );
    let obj = boxed(9.0, 9.4, 0.0, 11.0, 10.6, 1.0);
    let opts = PlacedObjectOptions {
        keep: None,
        source: Some("test".to_owned()),
    };
    let n = room.set_placed_overlay([(0x7E7E_0042, CELL, obj.as_slice())], Some(&opts));
    assert_eq!(n, 1);
    assert!(room.inside_placed(10.0, 10.0, 0.0) && room.placed_count() == 1);
    near(
        room.clearance_memo(10.0, 11.6, 0.0, 3.0),
        1.0,
        0.15,
        "its walls count",
    );
    assert_eq!(room.placed_objects()[0].source, "test");
    room.clear_placed_overlay();
    assert!(!room.inside_placed(10.0, 10.0, 0.0));
    near(
        room.clearance_memo(10.0, 11.6, 0.0, 3.0),
        3.0,
        0.01,
        "and its walls are gone",
    );
}

#[test]
fn solids_of_cylinders_and_spheres_on_the_map() {
    use crate::dungeon::map::{append_cylinder_solid, append_sphere_solid};
    let mut cyl = Vec::new();
    append_cylinder_solid(&mut cyl, v(5.0, 5.0, 1.0), 0.8, 2.0);
    assert_eq!(
        cyl.len() / 3,
        44,
        "24 side triangles and two 10-triangle caps"
    );
    let mut sph = Vec::new();
    append_sphere_solid(&mut sph, v(0.0, 0.0, 2.0), 1.0);
    assert_eq!(sph.len() / 3, 168, "12 slices by 8 stacks");
    let mut cup = Vec::new();
    append_sphere_solid(&mut cup, v(0.0, 0.0, 1.0), 0.1);
    assert_eq!(cup.len() / 3, 48, "a 0.1 m sphere is 8 by 4");

    let mut geo = room();
    let mut post = Vec::new();
    append_cylinder_solid(&mut post, v(5.0, 5.0, 0.0), 0.75, 3.75);
    let mut table = Vec::new();
    append_sphere_solid(&mut table, v(14.0, 14.0, 0.56), 0.56);
    let added = add(
        &mut geo,
        &[(0x0200_028D, CELL, post), (0x0200_00CE, CELL, table)],
    );
    assert_eq!(added, 2, "both stand in the way at body height");
    assert!(geo.inside_placed(5.0, 5.0, 0.0) && geo.inside_placed(5.6, 5.0, 0.0));
    assert!(
        !geo.inside_placed(5.9, 5.0, 0.0),
        "past the pillar's radius"
    );
    assert!(geo.inside_placed(14.0, 14.0, 0.0) && !geo.inside_placed(14.7, 14.0, 0.0));
    near(
        geo.clearance(7.0, 5.0, 0.0, 3.0),
        1.25,
        0.1,
        "2 m from the pillar's axis",
    );
}

fn room_and_corridor() -> (Dungeon, u32, u32) {
    let mut d = Dungeon::new();
    let room = d.cell(0.0, 0.0, 10.0, 10.0);
    let corr = d.cell(10.0, 2.35, 20.0, 7.65);
    d.open_x(room, corr, 10.0, 2.35, 7.65);
    (d, room, corr)
}

#[test]
fn doorway_from_portals() {
    let (d, room, corr) = room_and_corridor();
    let geo = d.geo();
    let door = *geo.try_get_doorway(room, corr).expect("matched");
    near(door.x, 10.0, 1e-4, "centre x");
    near(door.y, 5.0, 1e-4, "centre y");
    near(door.z, 0.0, 1e-4, "at floor level");
    near(door.width, 5.3, 1e-3, "width");
    assert!(!door.is_wide());
    let (nx, ny) = door.normal_from(room);
    near(nx, 1.0, 1e-6, "faces east");
    near(ny, 0.0, 1e-6, "due east");
    assert!(geo.try_get_doorway(corr, room).is_some());
    assert_eq!(geo.doorway_count(), 1);
}

#[test]
fn ceiling_is_not_floor() {
    assert!(is_upward_floor(&rect(0.0, 0.0, 10.0, 10.0, 0.0)));
    let mut ceiling = rect(0.0, 0.0, 10.0, 10.0, 4.0);
    ceiling.reverse();
    assert!(!is_upward_floor(&ceiling));

    let mut d = Dungeon::new();
    let a = d.cell(0.0, 0.0, 10.0, 10.0);
    d.floors.clear();
    let mut only = rect(0.0, 0.0, 10.0, 10.0, 3.8);
    only.reverse();
    d.floors.push((a, only));
    let geo = d.geo();
    assert!(!geo.has_floor(a), "only a ceiling known");
    assert!(
        geo.on_floor_of_any(&[a], 5.0, 5.0, 0.0),
        "nothing checked against it"
    );
}

#[test]
fn clearance_measure() {
    let mut d = Dungeon::new();
    let room = d.cell(0.0, 0.0, 10.0, 10.0);
    d.wall(room, 0.0, 0.0, 0.0, 10.0);
    d.floors.push((
        room,
        vec![
            v(10.0, 0.0, 0.0),
            v(11.6, 0.0, 2.0),
            v(11.6, 10.0, 2.0),
            v(10.0, 10.0, 0.0),
        ],
    ));
    d.walls.push((
        room,
        vec![
            v(0.0, 8.0, 2.5),
            v(10.0, 8.0, 2.5),
            v(10.0, 8.0, 4.0),
            v(0.0, 8.0, 4.0),
        ],
    ));
    let geo = d.geo();
    near(
        geo.clearance(0.4, 5.0, 0.0, 3.0),
        0.4,
        0.06,
        "0.4 m from the west wall",
    );
    near(
        geo.clearance(9.3, 5.0, 0.0, 3.0),
        0.7,
        0.06,
        "the steep slope bounds the floor",
    );
    near(
        geo.clearance(5.0, 5.0, 0.0, 3.0),
        3.0,
        1e-6,
        "the face 3 m north is 2.5 m up",
    );
    near(
        geo.clearance(5.0, 8.2, 0.0, 3.0),
        1.8,
        0.06,
        "under the high face",
    );
    assert!(
        geo.clearance(-0.5, 5.0, 0.0, 3.0) == 0.0,
        "past the floor's edge"
    );
    assert!(
        geo.clearance(10.8, 5.0, 1.0, 3.0) == 0.0,
        "on the steep slope"
    );
}

#[test]
fn pushed_off_wall() {
    let mut d = Dungeon::new();
    let room = d.cell(0.0, 0.0, 10.0, 10.0);
    d.wall(room, 0.0, 0.0, 0.0, 10.0);
    let geo = d.geo();
    let (mut x, mut y) = (0.3, 5.0);
    let c = geo.push_clear(&mut x, &mut y, 0.0, 1.0, 2.0, None);
    assert!(c >= 0.98, "pushed to 1 m ({c})");
    assert!(
        (0.98..=1.2).contains(&x),
        "straight out, no further than needed ({x})"
    );
    near(y, 5.0, 0.15, "along the wall's normal");

    let (mut x, mut y) = (5.0, 5.0);
    geo.push_clear(&mut x, &mut y, 0.0, 1.0, 2.0, None);
    assert!(
        x == 5.0 && y == 5.0,
        "a point with room enough is not moved"
    );
}

#[test]
fn narrow_corridor_centred() {
    let mut d = Dungeon::new();
    let corr = d.cell(0.0, 0.0, 20.0, 1.6);
    d.wall(corr, 0.0, 0.0, 20.0, 0.0);
    d.wall(corr, 0.0, 1.6, 20.0, 1.6);
    let geo = d.geo();
    let (mut x, mut y) = (10.0, 0.3);
    let c = geo.push_clear(&mut x, &mut y, 0.0, 1.0, 2.0, None);
    near(y, 0.8, 0.06, "on the middle line");
    near(c, 0.8, 0.06, "as clear as the corridor allows");
    near(x, 10.0, 0.5, "not moved along");
}

#[test]
fn l_shaped_room_straight_line_cuts_the_corner() {
    let mut d = Dungeon::new();
    let c00 = d.cell(0.0, 0.0, 10.0, 10.0);
    let c01 = d.cell(0.0, 10.0, 10.0, 20.0);
    let c10 = d.cell(10.0, 0.0, 20.0, 10.0);
    d.open_y(c00, c01, 10.0, 0.0, 10.0);
    d.open_x(c00, c10, 10.0, 0.0, 10.0);
    let geo = d.geo();
    let room = [c00, c01, c10];
    assert!(!geo.segment_clear(&room, 4.0, 15.0, 0.0, 16.0, 5.0, 0.0, 0.45));
    assert!(geo.segment_clear(&room, 4.0, 15.0, 0.0, 4.0, 5.0, 0.0, 0.45));
    assert!(geo.segment_clear(&room, 4.0, 5.0, 0.0, 16.0, 5.0, 0.0, 0.45));
    let door = geo.try_get_doorway(c00, c01).expect("wide opening");
    assert!(door.is_wide(), "a 10 m opening joins one room");
}

#[test]
fn leg_past_an_inside_corner() {
    let mut d = Dungeon::new();
    let down = d.cell(0.0, 3.33, 3.33, 13.33);
    let turn = d.cell(0.0, 0.0, 3.33, 3.33);
    let across = d.cell(3.33, 0.0, 13.33, 3.33);
    d.open_y(turn, down, 3.33, 0.0, 3.33);
    d.open_x(turn, across, 3.33, 0.0, 3.33);
    d.wall(down, 3.33, 3.33, 3.33, 13.33);
    d.wall(across, 3.33, 3.33, 13.33, 3.33);
    let geo = d.geo();
    let (least, ..) = geo.leg_clearance(1.67, 8.0, 0.0, 9.0, 1.67, 0.0, 1.0, 0.5);
    assert!(
        least < 0.3,
        "the straight leg passes the corner closer than 0.3 m ({least})"
    );
}

#[test]
fn floor_queries() {
    let (d, room, corr) = room_and_corridor();
    let geo = d.geo();
    assert_eq!(geo.floor_cell_count(), 2);
    assert!(geo.on_cell_floor(room, 5.0, 5.0, 0.5));
    assert!(!geo.on_cell_floor(room, 15.0, 5.0, 0.0));
    near(
        geo.try_cell_floor_height(corr, 15.0, 5.0, 0.0).unwrap(),
        0.0,
        1e-9,
        "height",
    );
    let (x, y, z) = geo.try_cell_floor_centre(room).unwrap();
    near(x, 5.0, 1e-9, "centre x");
    near(y, 5.0, 1e-9, "centre y");
    near(z, 0.0, 1e-9, "centre z");
    assert_eq!(geo.doorways_near(10.0, 5.0, 0.0, 1.0, 2.0).count(), 1);
    assert_eq!(geo.doorways_near(10.0, 5.0, 3.0, 1.0, 2.0).count(), 0);
    let o = try_opening(&vertical_quad(10.0, 2.35, 10.0, 7.65)).unwrap();
    near(o.top, 3.0, 1e-6, "the opening's top");
}
