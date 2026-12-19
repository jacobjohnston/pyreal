//! The original's hazard tests that need no data files, from `HazardFloorTests`, the hazard part
//! of `PatrolSettingsTests` and `WorldCacheTypedTests`, with a few of this port's own for the
//! turned cells, the cached answers and the kept cells.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use pyreal_physics::source::{EnvCellGeometry, SetupGeometry};
use pyreal_physics::{DrawnPolygon, DungeonCell};
use pyreal_primitives::{CellId, DataId, Frame, Quat, Vec3};

use super::*;
use crate::dungeon::graph::Node;
use crate::dungeon::options::DungeonPatrolOptions;

fn v(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3::new(x, y, z)
}

/// A 2 by 2 square at height `z`, counter-clockwise seen from above, so facing up.
fn floor_square(z: f32) -> Vec<Vec3> {
    vec![
        v(0.0, 0.0, z),
        v(2.0, 0.0, z),
        v(2.0, 2.0, z),
        v(0.0, 2.0, z),
    ]
}

/// The same square wound the other way, facing down.
fn ceiling_square() -> Vec<Vec3> {
    let mut s = floor_square(3.0);
    s.reverse();
    s
}

/// Upright, facing south.
fn wall_square() -> Vec<Vec3> {
    vec![
        v(0.0, 0.0, 0.0),
        v(0.0, 0.0, 3.0),
        v(2.0, 0.0, 3.0),
        v(2.0, 0.0, 0.0),
    ]
}

/// A ramp rising east at `degrees` from level, facing up.
fn ramp(degrees: f32) -> Vec<Vec3> {
    let rise = 2.0 * pyreal_primitives::num::math::tanf(degrees.to_radians());
    vec![
        v(0.0, 0.0, 0.0),
        v(2.0, 0.0, rise),
        v(2.0, 2.0, rise),
        v(0.0, 2.0, 0.0),
    ]
}

fn p(vertices: Vec<Vec3>, surface: Option<u32>) -> DrawnPolygon {
    DrawnPolygon {
        vertices,
        portal: false,
        surface,
    }
}

fn portal(vertices: Vec<Vec3>, surface: Option<u32>) -> DrawnPolygon {
    DrawnPolygon {
        vertices,
        portal: true,
        surface,
    }
}

#[test]
fn a_polygon_facing_up_at_floor_z_or_more_is_floor() {
    assert!(is_walkable_floor(&floor_square(0.0)), "flat floor");
    assert!(!is_walkable_floor(&ceiling_square()), "ceiling");
    assert!(!is_walkable_floor(&wall_square()), "upright wall");
    assert!(is_walkable_floor(&ramp(30.0)), "30 degree ramp");
    assert!(is_walkable_floor(&ramp(45.0)), "45 degree ramp");
    assert!(!is_walkable_floor(&ramp(50.0)), "50 degree slope");
    assert!(
        !is_walkable_floor(&[v(0.0, 0.0, 0.0), v(1.0, 1.0, 0.0)]),
        "two points"
    );
    assert!(
        !is_walkable_floor(&[v(0.0, 0.0, 0.0), v(1.0, 1.0, 0.0), v(2.0, 2.0, 0.0)]),
        "points in a line"
    );
    assert!((f64::from(FLOOR_Z) - 0.66417).abs() < 1e-5);
}

const S_WALL: u32 = 0x0800_04C7;
const S_FLOOR: u32 = 0x0800_0112;
const S_CEIL: u32 = 0x0800_0113;
const S_PORTAL: u32 = 0x0800_0034;

#[test]
fn a_cells_floor_surfaces_are_its_floor_polygons_only() {
    let polys = vec![
        p(wall_square(), Some(S_WALL)),
        p(wall_square(), Some(S_WALL)),
        p(floor_square(0.0), Some(S_FLOOR)),
        p(ramp(30.0), Some(S_FLOOR)),
        p(ceiling_square(), Some(S_CEIL)),
        // A portal at floor level, a shaft, is an opening.
        portal(floor_square(0.0), Some(S_PORTAL)),
        // No front surface, or an index past the cell's list.
        p(floor_square(0.0), None),
    ];
    assert_eq!(floor_surface_ids(&polys), vec![S_FLOOR]);
    // A cap cell, a ceiling and portals only, has no floor.
    assert!(floor_surface_ids(&[
        p(ceiling_square(), Some(S_CEIL)),
        portal(floor_square(0.0), Some(S_PORTAL))
    ])
    .is_empty());
}

#[test]
fn a_cell_is_floored_as_it_lies_in_the_world() {
    let cell = |id: u32, rotation: Quat| DungeonCell {
        id: CellId(id),
        frame: Frame::new(v(100.0, 50.0, -12.0), rotation),
        drawn: vec![p(floor_square(0.0), Some(S_FLOOR))],
        ..DungeonCell::default()
    };
    // Half a turn about the x axis puts the cell's floor overhead.
    let upside_down = Quat {
        w: 0.0,
        x: 1.0,
        y: 0.0,
        z: 0.0,
    };
    // A quarter turn about z leaves a floor a floor.
    let h = std::f32::consts::FRAC_1_SQRT_2;
    let turned = Quat {
        w: h,
        x: 0.0,
        y: 0.0,
        z: h,
    };
    let floors = get_cell_floor_surfaces(&[
        cell(0x6146_0100, Quat::default()),
        cell(0x6146_0101, upside_down),
        cell(0x6146_0102, turned),
    ]);
    assert_eq!(
        floors.keys().copied().collect::<Vec<_>>(),
        vec![0x6146_0100, 0x6146_0102]
    );
}

const T_LAVA: u32 = 0x0500_AAA1;
const T_STONE: u32 = 0x0500_AAA2;
const T_WALL_RARE: u32 = 0x0500_AAA3;
const T_CEIL: u32 = 0x0500_AAA4;

/// The pictures on the floor of a cell drawn with `polys`, the surfaces read through `surf_tex`.
fn textures(polys: &[DrawnPolygon], surf_tex: &BTreeMap<u32, u32>) -> BTreeSet<u32> {
    floor_surface_ids(polys)
        .iter()
        .map(|s| surf_tex[s])
        .collect()
}

#[test]
fn a_hazard_picture_on_a_wall_marks_nothing_and_on_a_floor_marks_the_cell() {
    const S_HZ: u32 = 0x0800_0700;
    const S_STONE: u32 = 0x0800_0701;
    let surf_tex = BTreeMap::from([(S_HZ, T_LAVA), (S_STONE, T_STONE)]);
    let floors = BTreeMap::from([
        // A has the hazard picture on the walls and a stone floor.
        (
            0xA,
            textures(
                &[
                    p(wall_square(), Some(S_HZ)),
                    p(floor_square(0.0), Some(S_STONE)),
                ],
                &surf_tex,
            ),
        ),
        // B has stone walls and the hazard picture on the floor.
        (
            0xB,
            textures(
                &[
                    p(wall_square(), Some(S_STONE)),
                    p(floor_square(0.0), Some(S_HZ)),
                ],
                &surf_tex,
            ),
        ),
        // C has the hazard picture on the ceiling only.
        (
            0xC,
            textures(
                &[
                    p(ceiling_square(), Some(S_HZ)),
                    p(floor_square(0.0), Some(S_STONE)),
                ],
                &surf_tex,
            ),
        ),
        // D is a pool in a stone room.
        (
            0xD,
            textures(
                &[
                    p(floor_square(0.0), Some(S_STONE)),
                    p(floor_square(0.0), Some(S_HZ)),
                ],
                &surf_tex,
            ),
        ),
    ]);
    let mut hz = DungeonHazardSurfaces::default();
    assert!(hz.add_hazard_texture(T_LAVA), "listed");
    assert!(!hz.add_hazard_texture(T_LAVA), "once");
    assert!(!hz.add_hazard_texture(0), "never 0");
    let cells = hz.hazard_cells_from(&floors);
    assert_eq!(cells, BTreeSet::from([0xB, 0xD]));
}

#[test]
fn learning_takes_a_rare_floor_picture_and_never_a_wall_picture() {
    const S_STONE: u32 = 0x0800_0701;
    const S_WALL_RARE: u32 = 0x0800_0702;
    const S_LAVA: u32 = 0x0800_0703;
    const S_CEIL_S: u32 = 0x0800_0704;
    let surf_tex = BTreeMap::from([
        (S_STONE, T_STONE),
        (S_WALL_RARE, T_WALL_RARE),
        (S_LAVA, T_LAVA),
        (S_CEIL_S, T_CEIL),
    ]);
    let mut floors = BTreeMap::new();
    for c in 0x100..0x114 {
        floors.insert(
            c,
            textures(
                &[
                    p(floor_square(0.0), Some(S_STONE)),
                    p(wall_square(), Some(S_STONE)),
                    p(ceiling_square(), Some(S_CEIL_S)),
                ],
                &surf_tex,
            ),
        );
    }
    let rare_wall_room = 0x200;
    floors.insert(
        rare_wall_room,
        textures(
            &[
                p(floor_square(0.0), Some(S_STONE)),
                p(wall_square(), Some(S_WALL_RARE)),
            ],
            &surf_tex,
        ),
    );
    let lava_room = 0x201;
    floors.insert(
        lava_room,
        textures(
            &[
                p(floor_square(0.0), Some(S_LAVA)),
                p(wall_square(), Some(S_STONE)),
            ],
            &surf_tex,
        ),
    );
    assert!(rare_floor_textures(rare_wall_room, &floors, 0.25).is_empty());
    assert_eq!(rare_floor_textures(lava_room, &floors, 0.25), vec![T_LAVA]);
    assert!(
        rare_floor_textures(0x100, &floors, 0.25).is_empty(),
        "a common floor"
    );
    assert!(
        rare_floor_textures(0x999, &floors, 0.25).is_empty(),
        "no floor read"
    );
    assert!(!floors
        .values()
        .any(|s| s.contains(&T_WALL_RARE) || s.contains(&T_CEIL)));
}

/// A source of dungeon cells and surface pictures alone.
struct Cells {
    cells: Vec<DungeonCell>,
    surf_tex: BTreeMap<u32, u32>,
    reads: RefCell<usize>,
}

impl NavSource for Cells {
    fn env_cell(&self, _cell: CellId) -> Option<Arc<EnvCellGeometry>> {
        None
    }
    fn setup(&self, _id: DataId) -> Option<Arc<SetupGeometry>> {
        None
    }
    fn dungeon_cells(&self, block: u16) -> Vec<DungeonCell> {
        *self.reads.borrow_mut() += 1;
        self.cells
            .iter()
            .filter(|c| c.id.0 >> 16 == u32::from(block))
            .cloned()
            .collect()
    }
    fn surface_texture(&self, surface: u32) -> Option<u32> {
        self.surf_tex.get(&surface).copied()
    }
}

#[test]
fn hazard_cells_come_from_the_source_and_are_kept_until_the_list_changes() {
    const S_LAVA: u32 = 0x0800_0703;
    const S_COLOUR: u32 = 0x0800_0705;
    let room = |lo: u32, s: u32| DungeonCell {
        id: CellId(0x6146_0000 | lo),
        drawn: vec![
            p(floor_square(0.0), Some(s)),
            p(wall_square(), Some(S_LAVA)),
        ],
        ..DungeonCell::default()
    };
    let src = Cells {
        cells: vec![
            room(0x100, S_FLOOR),
            room(0x101, S_LAVA),
            room(0x102, S_FLOOR),
            room(0x103, S_COLOUR),
            room(0x104, S_FLOOR),
            room(0x105, S_FLOOR),
        ],
        surf_tex: BTreeMap::from([(S_FLOOR, T_STONE), (S_LAVA, T_LAVA)]),
        reads: RefCell::new(0),
    };
    let mut hz = DungeonHazardSurfaces::new([]);
    assert!(
        hz.compute_hazard_cells(0x6146, &src).is_empty(),
        "an empty list marks nothing"
    );
    assert_eq!(*src.reads.borrow(), 0, "and reads nothing");
    let floors = hz.get_floor_textures(0x6146, &src);
    assert_eq!(floors.len(), 5, "a floor of one colour has no picture");
    assert_eq!(
        hz.learn_from_cell(0x6146_0101, &src, RARE_FRACTION_MAX),
        vec![T_LAVA]
    );
    assert_eq!(
        hz.compute_hazard_cells(0x6146, &src),
        BTreeSet::from([0x6146_0101])
    );
    assert_eq!(*src.reads.borrow(), 1, "the floors are read once");
    assert_eq!(
        hz.get_cell_floor_textures(0x6146_0102, &src),
        BTreeSet::from([T_STONE])
    );
    assert!(hz.remove_hazard_texture(T_LAVA));
    assert!(
        hz.compute_hazard_cells(0x6146, &src).is_empty(),
        "a shorter list marks less"
    );
    hz.reload([T_STONE]);
    assert_eq!(hz.list_hazard_textures(), vec![T_STONE]);
    assert_eq!(hz.compute_hazard_cells(0x6146, &src).len(), 4);
    // A landblock with nothing read keeps no answer.
    assert!(hz.compute_hazard_cells(0x0289, &src).is_empty());
    assert!(hz.compute_hazard_cells(0x0289, &src).is_empty());
    assert_eq!(*src.reads.borrow(), 3, "nothing read is asked for again");
}

/// A graph joined as `links` says, each cell's origin at `(cell, 0, 0)`.
fn graph(links: &[(u32, u32)]) -> Graph {
    let mut g = Graph::new();
    for &(a, b) in links {
        for c in [a, b] {
            g.entry(c).or_insert_with(|| Node {
                cell: c,
                x: f64::from(c),
                y: 0.0,
                z: 0.0,
                neighbors: Vec::new(),
                visible: None,
                on_floor: false,
            });
        }
        g.get_mut(&a).expect("added").neighbors.push(b);
        g.get_mut(&b).expect("added").neighbors.push(a);
    }
    g
}

// HazardFloorTests.ShutIn. A Thread arrived on lava, 14 of its cells reachable round 9 lava cells.
#[test]
fn hazard_floors_shut_the_walk_in_where_they_stand_or_block_most_of_it() {
    // A corridor 1-2-3-4-5-6, and a side room 7 off 2.
    let g = graph(&[(1, 2), (2, 3), (3, 4), (4, 5), (5, 6), (2, 7)]);
    let lava = BTreeSet::from([3]);
    let (shut, r, j) = hazard_floors_shut_in(&g, 1, Some(&lava), Some(&lava));
    assert!(shut, "lava across the corridor ({r} of {j})");
    assert_eq!((r, j), (3, 7));
    let under = BTreeSet::from([1]);
    assert!(
        hazard_floors_shut_in(&g, 1, Some(&under), Some(&under)).0,
        "standing on lava"
    );
    let side = BTreeSet::from([7]);
    let (shut, r, j) = hazard_floors_shut_in(&g, 1, Some(&side), Some(&side));
    assert!(!shut, "a pool in the side room is kept out of ({r} of {j})");
    assert_eq!(
        hazard_floors_shut_in(&g, 1, Some(&lava), None),
        (false, 0, 0),
        "no floor cells"
    );
}

// PatrolSettingsTests.HazardFloors, the hazard sets.
#[test]
fn walking_the_floors_keeps_out_of_sighted_and_marked_cells_still() {
    let floor = BTreeSet::from([0x31]);
    let marked = BTreeSet::from([0x07]);
    let live = BTreeSet::from([0x31, 0x07]);
    let on = DungeonPatrolOptions::default();
    let off = DungeonPatrolOptions {
        avoid_hazard_floors: false,
        ..on
    };
    assert_eq!(
        patrol_hazards(Some(&live), Some(&floor), Some(&marked), Some(&on)),
        Some(live.clone())
    );
    assert_eq!(
        patrol_hazards(Some(&live), Some(&floor), Some(&marked), None),
        Some(live.clone())
    );
    assert_eq!(
        patrol_hazards(Some(&live), Some(&floor), Some(&marked), Some(&off)),
        Some(BTreeSet::from([0x07]))
    );
    let both = BTreeSet::from([0x07, 0x31]);
    assert!(
        patrol_hazards(Some(&live), Some(&floor), Some(&both), Some(&off))
            .is_some_and(|h| h.contains(&0x31))
    );
    assert_eq!(
        patrol_hazards(None, Some(&floor), Some(&marked), Some(&off)),
        None
    );
    assert_eq!(
        patrol_hazards(Some(&live), None, None, Some(&off)),
        Some(live)
    );
}

#[test]
fn the_nearest_safe_cell_is_a_doorway_neighbour_before_any_other() {
    // 10 joins 11 and 30. 12 is nearer 10 than 30 is, and is joined to 13 alone.
    let mut g = graph(&[(10, 11), (10, 30), (12, 13)]);
    let hz = BTreeSet::from([10, 11]);
    assert_eq!(nearest_safe_cell(&g, 10, &hz, None), Some(30));
    // With the only safe neighbour a drop, the nearest anywhere.
    g.get_mut(&30).expect("there").z = 30.0;
    assert_eq!(nearest_safe_cell(&g, 10, &hz, None), Some(12));
    // The same level first when the height is given.
    assert_eq!(nearest_safe_cell(&g, 10, &hz, Some(30.0)), Some(30));
    assert_eq!(nearest_safe_cell(&g, 10, &hz, Some(2.0)), Some(12));
    assert_eq!(
        nearest_safe_cell(&g, 10, &hz, Some(100.0)),
        Some(12),
        "none on its level"
    );
    let all: BTreeSet<u32> = g.keys().copied().collect();
    assert_eq!(nearest_safe_cell(&g, 10, &all, None), None);
    assert_eq!(nearest_safe_cell(&g, 99, &hz, None), None);
}

#[test]
fn a_pool_is_known_by_its_name() {
    for n in [
        "Lava",
        "Pool of Acid",
        "acid pool",
        "Pool of Fire",
        "POOL OF COLD",
        "Cesspool",
        "Hot Spring",
        "Magma Flow",
    ] {
        assert!(is_hazard_name(n), "{n}");
    }
    for n in ["", "Pool", "Acid", "Spring", "Lav a"] {
        assert!(!is_hazard_name(n), "{n}");
    }
}

/// The server's acid sheets (wcid 6122 and kin) are named "Acid" alone, and its lava sheets
/// (wcid 5489, 6425, 30764, 35114) "Mag-Ma!" in quotes.
#[test]
fn the_servers_acid_and_lava_sheets_are_known_by_their_whole_name() {
    for n in [
        "Acid",
        "acid",
        " Acid ",
        "\"Mag-Ma!\"",
        "\"Mini Mag-Ma!\"",
        "Mag-Ma!",
    ] {
        assert!(is_hazard_sheet_name(n), "{n}");
    }
    for n in [
        "",
        "\"\"",
        "Acid Sceptre",
        "Acid Trap",
        "Acidic Tentacle",
        "Pool of Acid",
        "Boiling Magma",
    ] {
        assert!(!is_hazard_sheet_name(n), "{n}");
    }
}

#[test]
fn a_sheet_marks_its_cell_as_a_floor_and_is_never_kept() {
    const CELL: u32 = 0x6347_0139;
    let store = Kept::default();
    let mut s = HazardSet::new();
    assert!(s.note_sheet(CELL));
    assert!(!s.note_sheet(CELL), "once");
    assert!(!s.note_sheet(0x6347_0031), "outdoors");
    assert_eq!(s.hazard_version(), 1, "a running patrol is laid again");
    assert_eq!(s.sheet_cells(), BTreeSet::from([CELL]));
    assert!(
        !s.is_hazard_cell(CELL),
        "no hazard cell kept out of whatever"
    );
    assert!(store.load(0x6347).is_empty(), "never kept on disk");
    s.clear_live_hazards(0x6347);
    assert!(s.sheet_cells().is_empty());
}

/// A store in memory, counting its writes.
#[derive(Default)]
struct Kept {
    files: RefCell<BTreeMap<u16, Vec<u32>>>,
}

impl HazardStore for Kept {
    fn load(&self, block: u16) -> Vec<u32> {
        self.files.borrow().get(&block).cloned().unwrap_or_default()
    }
    fn append(&self, block: u16, cell: u32) {
        let mut f = self.files.borrow_mut();
        let l = f.entry(block).or_default();
        if !l.contains(&cell) {
            l.push(cell);
        }
    }
    fn remove_cell(&self, block: u16, cell: u32) {
        if let Some(l) = self.files.borrow_mut().get_mut(&block) {
            l.retain(|&c| c != cell);
        }
    }
}

// WorldCacheTypedTests.Hazards, and the live set round it.
#[test]
fn the_live_set_adds_keeps_and_seeds_cells() {
    const DUNGEON: u32 = 0x0199_0110;
    let store = Kept::default();
    let mut s = HazardSet::new();
    s.maybe_register_hazard(0x8000_0001, "Lava", Some(DUNGEON), &store);
    s.maybe_register_hazard(0x7000_0002, "Pool of Acid", Some(DUNGEON + 1), &store);
    s.maybe_register_hazard(0x7000_0003, "Magma", None, &store);
    s.maybe_register_hazard(0x7000_0004, "Statue", Some(DUNGEON + 4), &store);
    assert!(s.is_hazard_cell(DUNGEON) && s.is_hazard_cell(DUNGEON + 1));
    assert!(!s.is_hazard_cell(DUNGEON + 4));
    assert_eq!(s.hazard_version(), 2);
    assert_eq!(
        store.load(0x0199),
        vec![DUNGEON, DUNGEON + 1],
        "kept for later visits"
    );
    assert_eq!(s.take_log().len(), 2);

    assert!(
        !s.register_damage_hazard_cell(0x0199_0031, "fire", &store),
        "outdoors"
    );
    assert!(s.register_damage_hazard_cell(DUNGEON + 2, "acid", &store));
    assert!(
        !s.register_damage_hazard_cell(DUNGEON + 2, "acid", &store),
        "once"
    );
    assert!(s.add_hazard_cell(DUNGEON + 3, &store));
    assert!(!s.add_hazard_cell(0, &store));
    assert_eq!(s.get_hazard_cells_for_landblock(0x0199).len(), 4);
    assert!(s.remove_hazard_cell(DUNGEON + 3, &store));
    assert!(!store.load(0x0199).contains(&(DUNGEON + 3)));

    // Floor cells are never kept.
    let v = s.hazard_version();
    s.seed_surface_hazards([0x0199_0200, 0, DUNGEON]);
    assert_eq!(s.hazard_version(), v + 1);
    assert!(!store.load(0x0199).contains(&0x0199_0200));

    // A fresh session merges the kept cells in once.
    let mut fresh = HazardSet::new();
    fresh.seed_hazards_from_store(0x0199, &store);
    assert_eq!(fresh.hazard_cell_count(), 3);
    let v = fresh.hazard_version();
    fresh.seed_hazards_from_store(0x0199, &store);
    assert_eq!(fresh.hazard_version(), v, "once per landblock");
    fresh.clear_live_hazards(0x0199);
    assert_eq!(fresh.hazard_cell_count(), 0);
    fresh.seed_hazards_from_store(0x0199, &store);
    assert_eq!(
        fresh.hazard_cell_count(),
        3,
        "seeded again after a clearing"
    );
    fresh.clear_all_live_hazards();
    assert!(fresh.get_hazard_cells().is_empty());
}
