//! Floors that hurt, told by the surfaces they are drawn with: each dungeon cell's floor surfaces
//! as the planner reads them from the retail data, and a surface learned from a hurt kept to the
//! few cells that use it. RynthAi's floor pictures are read here too, as its patrol marks the
//! Olthoi hives' acid floors with the pictures of the player's `HazardTextures.txt`.

use std::collections::BTreeSet;

use pyreal_navigation::dungeon::hazards::{
    hazard_floors_shut_in, DungeonHazardSurfaces, RARE_FRACTION_MAX,
};
use pyreal_navigation::NavSource;
use pyreal_primitives::CellId;

use crate::common::*;
use crate::sightlines::{dungeons_of, start_of};

/// The surfaces each of `d`'s cells' floors are drawn with, for the cells its region holds.
fn floors(d: &mut Dungeon) -> Vec<(CellId, Vec<u32>)> {
    let cells: Vec<CellId> = d
        .nav
        .region(d.first_cell())
        .expect("built")
        .cells()
        .collect();
    cells
        .into_iter()
        .map(|c| (c, d.nav.source().floor_surfaces(c)))
        .collect()
}

#[test]
fn most_dungeon_cells_have_their_floor_surfaces_in_each_era() {
    for era in Era::ALL {
        for &block in dungeons_of(era) {
            let mut d = dungeon_of(era, block);
            let f = floors(&mut d);
            let with = f.iter().filter(|(_, s)| !s.is_empty()).count();
            assert!(
                with * 100 >= f.len() * 85,
                "{} {block:04X}: {with} of {} cells with a floor surface",
                era.name(),
                f.len()
            );
            assert!(
                f.iter().all(|(_, s)| s.iter().all(|x| x >> 24 == 0x08)),
                "{} {block:04X}: surfaces are 0x08 ids",
                era.name()
            );
        }
    }
}

#[test]
fn a_hurt_on_a_dungeons_common_floor_marks_nothing_in_each_era() {
    for era in Era::ALL {
        for &block in dungeons_of(era) {
            let mut d = dungeon_of(era, block);
            let start = {
                let region = d.nav.region(d.first_cell()).expect("built");
                start_of(region)
            };
            // The cell the patrol starts in is floored as most of the dungeon is.
            let common = floors(&mut d).iter().filter(|(_, s)| !s.is_empty()).count();
            if common < 8 {
                continue;
            }
            let learned = d.nav.learn_hazard(&start);
            let shared = {
                let own = d.nav.source().floor_surfaces(start.cell);
                let f = floors(&mut d);
                own.iter()
                    .filter(|s| f.iter().filter(|(_, x)| x.contains(s)).count() * 4 <= f.len())
                    .count()
            };
            assert_eq!(
                learned.len(),
                shared,
                "{} {block:04X}: only the start cell's rare surfaces are marked",
                era.name()
            );
        }
    }
}

/// A source of the retail dungeon cells and surfaces alone, read on asking.
fn cells_source() -> impl NavSource {
    let store = store();
    let region = pyreal_world_data::landblock::load_region(&store).expect("the region decodes");
    let land = std::sync::Arc::new(
        pyreal_world_data::land_source::DatLandSource::new(store, &region).expect("height table"),
    );
    pyreal_navigation::LandNavSource::new(land, |_: pyreal_primitives::DataId| None)
}

/// The two pictures of the player's `HazardTextures.txt`, the Olthoi hive's acid floor and its
/// wall.
const HIVE_FLOOR: u32 = 0x0500_279C;
const HIVE_WALL: u32 = 0x0500_279D;

fn lows(cells: &BTreeSet<u32>) -> String {
    cells
        .iter()
        .map(|c| format!("{:04X}", c & 0xFFFF))
        .collect::<Vec<_>>()
        .join(",")
}

// HazardFloorTests.TinyHiveRealDats, the original's own answer on the same data.
#[test]
fn tiny_hive_marks_its_acid_floors_and_never_for_a_wall_picture() {
    const TINY_HIVE: u16 = 0x0289;
    let src = cells_source();
    let mut hz = DungeonHazardSurfaces::default();
    let floors = hz.get_floor_textures(TINY_HIVE, &src);
    assert!(
        floors.len() > 300,
        "floor pictures for most of its 450 cells ({})",
        floors.len()
    );
    assert!(
        !floors.values().any(|s| s.contains(&HIVE_WALL)),
        "the wall picture is on no floor"
    );

    hz.add_hazard_texture(HIVE_WALL);
    assert!(
        hz.compute_hazard_cells(TINY_HIVE, &src).is_empty(),
        "the wall picture marks nothing"
    );
    hz.add_hazard_texture(HIVE_FLOOR);
    let marked = hz.compute_hazard_cells(TINY_HIVE, &src);
    assert_eq!(
        lows(&marked),
        "02A2,02A3,02A4,02A7,02AA,02AB,02AE,02AF,02B0"
    );
    assert!(!marked.contains(&0x0289_02A5), "the entrance is no hazard");

    let mut fresh = DungeonHazardSurfaces::default();
    assert!(
        fresh
            .learn_from_cell(0x0289_02A6, &src, RARE_FRACTION_MAX)
            .is_empty(),
        "standing in 02A6, its walls of hive picture, learns nothing"
    );
}

#[test]
fn the_matron_hive_marks_acid_floors_and_only_floors() {
    const MATRON_HIVE: u16 = 0x6146;
    let src = cells_source();
    let cells = src.dungeon_cells(MATRON_HIVE);
    let mut hz = DungeonHazardSurfaces::new([HIVE_FLOOR, HIVE_WALL]);
    let floors = hz.get_floor_textures(MATRON_HIVE, &src);
    let marked = hz.compute_hazard_cells(MATRON_HIVE, &src);
    println!(
        "{MATRON_HIVE:04X}: {} cells, {} floored, {} marked: {}",
        cells.len(),
        floors.len(),
        marked.len(),
        lows(&marked)
    );
    assert!(!marked.is_empty(), "the hive has acid floors");
    assert!(
        marked.len() * 4 < floors.len(),
        "most of the hive is walkable"
    );
    for c in &marked {
        assert!(
            floors[c].contains(&HIVE_FLOOR),
            "{c:08X} is marked for its floor"
        );
    }
    assert!(
        !floors.values().any(|s| s.contains(&HIVE_WALL)),
        "the wall picture is on no floor"
    );
    // Every marked cell has the acid on a polygon facing up, as the cell lies.
    let walls_too = cells
        .iter()
        .filter(|c| {
            c.drawn.iter().any(|p| {
                p.surface
                    .is_some_and(|s| src.surface_texture(s) == Some(HIVE_WALL))
            })
        })
        .count();
    assert!(
        walls_too > marked.len(),
        "the wall picture is on more cells than are marked ({walls_too})"
    );
    // The graph's start is never shut in by them.
    let graph = pyreal_navigation::dungeon::build_graph(MATRON_HIVE, &cells);
    let start = *graph.keys().next().expect("cells");
    let (shut, reachable, joined) =
        hazard_floors_shut_in(&graph, start, Some(&marked), Some(&marked));
    println!("from {start:08X}: {reachable} of {joined} cells reached round the acid");
    assert!(!shut);
}

/// The acid pool of landblock 0x5774, four cells the End of Retail's list covers whole, is laid as
/// four boxes round their floors that meet edge to edge, so the overlay draws one zone.
#[test]
fn a_pools_cells_are_boxes_round_their_floors_that_meet() {
    use pyreal_navigation::dungeon::known_hazards::{floor_boxes, floor_cells, HazardWorld};
    const POOL: u16 = 0x5774;
    let store = store();
    let region = pyreal_world_data::landblock::load_region(&store).expect("the region decodes");
    let land = pyreal_world_data::land_source::DatLandSource::new(store, &region).expect("heights");
    let src = pyreal_navigation::LandNavSource::new(&land, |_: pyreal_primitives::DataId| None);
    assert!(
        floor_boxes(HazardWorld::Eor, &[], POOL, |c| src.env_cell(c)).is_none(),
        "nothing until its cells are loaded"
    );
    land.load_block_cells(pyreal_primitives::LandblockId(POOL));
    let boxes = floor_boxes(HazardWorld::Eor, &[], POOL, |c| src.env_cell(c)).expect("loaded");
    let cells: BTreeSet<u32> = boxes.iter().map(|b| b.cell).collect();
    assert_eq!(cells, floor_cells(HazardWorld::Eor, &[], POOL));
    // Each a 10 m cell's floor at the pool's bottom, the four together 20 m across.
    for b in &boxes {
        let (w, d) = (b.high.x - b.low.x, b.high.y - b.low.y);
        assert!((w - 10.0).abs() < 0.01 && (d - 10.0).abs() < 0.01, "{b:?}");
        assert!(
            (b.low.z + 6.0).abs() < 0.01 && (b.high.z + 6.0).abs() < 0.01,
            "{b:?}"
        );
    }
    let side = |f: fn(&pyreal_navigation::dungeon::known_hazards::FloorBox) -> (f32, f32)| {
        let (lo, hi) = boxes
            .iter()
            .map(f)
            .fold((f32::MAX, f32::MIN), |(lo, hi), (a, b)| {
                (lo.min(a), hi.max(b))
            });
        hi - lo
    };
    assert!((side(|b| (b.low.x, b.high.x)) - 20.0).abs() < 0.01);
    assert!((side(|b| (b.low.y, b.high.y)) - 20.0).abs() < 0.01);
}
