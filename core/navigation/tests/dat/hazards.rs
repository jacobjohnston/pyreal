//! Floors that hurt, told by the surfaces they are drawn with: each dungeon cell's floor surfaces
//! as the planner reads them from the retail data, and a surface learned from a hurt kept to the
//! few cells that use it.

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
