//! Writes the places the Police Box may come to, `core/client-runtime/src/police_box/spots.tsv`:
//! level, dry ground a player can walk to, well away from the towns, with nothing standing on it, in every era.
//!
//! ```text
//! police_box_spots <out.tsv> <end of retail dats> <2005 dats> <1999 dats>
//! ```
//!
//! A spot is the middle of a land cell whose corners are at one height in all three eras, with
//! gentle ground, no road and no water in the cells round it. The towns and what else
//! stands about are the map's own lists (`pyreal/client/crates/horizon/pieces/map-places-*.tsv`).

// Land cells and blocks: every number is under 65536 but the marks' and tallies', far under 2^24.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::Path;
use std::sync::Arc;

use pyreal_client_runtime::world_build::{land_content, read_landblock};
use pyreal_dat::RetailDatStore;
use pyreal_navigation::LandAreas;
use pyreal_primitives::{CellId, Frame, LandblockId, Position, Vec3};
use pyreal_terrain::land::mesh::{generate_landblock_with_table, height_table, Direction};
use pyreal_world_data::land_source::DatLandSource;

/// How many spots are written.
const WANTED: usize = 3000;
/// The least distance from a town's middle, from anything lived in or sold from, and from a
/// portal, a drop or a landmark, metres.
const FROM_TOWN: f32 = 1200.0;
const FROM_HOMES: f32 = 350.0;
const FROM_OTHERS: f32 = 60.0;
/// The least distance between two spots, and from a tree, a rock or a building, metres.
const APART: f32 = 150.0;
const CLEAR: f32 = 9.0;
const CLEAR_OF_BUILDING: f32 = 60.0;
/// The most the ground may rise or fall over the next land cell, metres.
const GENTLE: f32 = 5.0;

const PLACES: [&str; 3] = [
    include_str!("../../../pyreal/client/crates/horizon/pieces/map-places-eor.tsv"),
    include_str!("../../../pyreal/client/crates/horizon/pieces/map-places-infiltration.tsv"),
    include_str!("../../../pyreal/client/crates/horizon/pieces/map-places-launch.tsv"),
];

fn apart(a: (f32, f32), b: (f32, f32)) -> f32 {
    let (x, y) = (a.0 - b.0, a.1 - b.1);
    (x * x + y * y).sqrt()
}

/// A mark out of doors on the map: where, how far to keep from it, and whether it is a town.
struct Mark {
    at: (f32, f32),
    keep: f32,
    town: Option<Position>,
}

fn marks(list: &str) -> Vec<Mark> {
    list.lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            let (kind, at) = (*f.get(1)?, *f.get(3)?);
            if f[0] != "mark" {
                return None;
            }
            let mut n = at.split(' ');
            let cell = u32::from_str_radix(n.next()?.strip_prefix("0x")?, 16).ok()?;
            let mut n = n.map(|v| v.parse::<f32>().unwrap_or(0.0));
            let (x, y, z) = (n.next()?, n.next()?, n.next()?);
            let keep = match kind {
                "town" => FROM_TOWN,
                "portal" | "drop" | "dungeon" | "landmark" | "spawn" => FROM_OTHERS,
                _ => FROM_HOMES,
            };
            let block = LandblockId((cell >> 16) as u16);
            Some(Mark {
                at: world(block, x, y),
                keep,
                town: (kind == "town").then(|| Position {
                    cell: CellId(cell),
                    frame: Frame {
                        origin: Vec3::new(x, y, z),
                        ..Frame::default()
                    },
                }),
            })
        })
        .collect()
}

fn world(b: LandblockId, x: f32, y: f32) -> (f32, f32) {
    (
        f32::from(b.0 >> 8) * 192.0 + x,
        f32::from(b.0 & 0xFF) * 192.0 + y,
    )
}

/// Land cells of `store`'s world that will do, `block << 8 | cell x * 8 + cell y`.
fn level(store: &Arc<RetailDatStore>, marks: &[Mark], towns: &[Position]) -> BTreeSet<u32> {
    let region = pyreal_world_data::landblock::load_region(store).expect("the region");
    let land = DatLandSource::new(Arc::clone(store), &region).expect("the height table");
    let heights = height_table(&region);
    let areas = LandAreas::build(&mut |id| land.landblock_unkept(id), false);
    let lived: BTreeSet<u32> = towns.iter().filter_map(|p| areas.area_at(p)).collect();
    let mut out = BTreeSet::new();
    let mut tally = [0u32; 4];
    for bx in 1..254 {
        for by in 1..254 {
            let Some(lb) = read_landblock(store, bx, by) else {
                continue;
            };
            let block = LandblockId(((bx as u16) << 8) | by as u16);
            let flat: Vec<(usize, usize)> = (1..7usize)
                .flat_map(|x| (1..7usize).map(move |y| (x, y)))
                .filter(|&(x, y)| {
                    let high = |i: usize, j: usize| heights[usize::from(lb.height[i * 9 + j])];
                    let h = high(x, y);
                    (x - 1..=x + 2).all(|i| {
                        (y - 1..=y + 2).all(|j| {
                            let w = lb.terrain[i * 9 + j];
                            let own = (x..=x + 1).contains(&i) && (y..=y + 1).contains(&j);
                            (high(i, j) - h).abs() <= if own { 0.01 } else { GENTLE }
                                && w & 3 == 0
                                && !matches!((w >> 2) & 0x1F, 16..=20 | 22)
                        })
                    })
                })
                .collect();
            if flat.is_empty() {
                continue;
            }
            tally[0] += flat.len() as u32;
            let Some(ground) = land.landblock_unkept(block) else {
                continue;
            };
            let mesh = generate_landblock_with_table(
                &lb,
                &region,
                &heights,
                bx,
                by,
                1,
                Direction::InViewerBlock,
            );
            let content = land_content(store, &region, &lb, &mesh, bx, by, false);
            for (x, y) in flat {
                let (px, py) = (x as f32 * 24.0 + 12.0, y as f32 * 24.0 + 12.0);
                let at = world(block, px, py);
                let far = |a: (f32, f32), r: f32| apart(a, at) >= r;
                if !marks.iter().all(|m| far(m.at, m.keep)) {
                    continue;
                }
                tally[1] += 1;
                let here = |f: &Frame| world(block, f.origin.x, f.origin.y);
                let free = content
                    .land_statics
                    .iter()
                    .all(|s| far(here(&s.frame), CLEAR))
                    && content
                        .lbi
                        .iter()
                        .flat_map(|l| &l.buildings)
                        .all(|b| far(here(&b.frame), CLEAR_OF_BUILDING));
                if !free {
                    continue;
                }
                tally[2] += 1;
                let z = ground.max_zval;
                let p = Position {
                    cell: CellId(u32::from(block.0) << 16 | (x * 8 + y + 1) as u32),
                    frame: Frame {
                        origin: Vec3::new(px, py, z),
                        ..Frame::default()
                    },
                };
                if !areas.area_at(&p).is_some_and(|a| lived.contains(&a)) {
                    continue;
                }
                tally[3] += 1;
                out.insert(u32::from(block.0) << 8 | (x * 8 + y) as u32);
            }
        }
    }
    eprintln!(
        "level {}, far enough {}, clear {}, walked to {}",
        tally[0], tally[1], tally[2], tally[3]
    );
    out
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [out, eor, feb, launch] = &args[..] else {
        eprintln!("usage: police_box_spots <out.tsv> <end of retail dats> <2005 dats> <1999 dats>");
        std::process::exit(2);
    };
    let all: Vec<Mark> = PLACES.iter().flat_map(|l| marks(l)).collect();
    let stores = [
        Arc::new(RetailDatStore::open_dir(Path::new(eor)).expect("the end of retail's files")),
        Arc::new(RetailDatStore::open_classic_dir(Path::new(feb)).expect("2005's files")),
        Arc::new(RetailDatStore::open_classic_dir(Path::new(launch)).expect("1999's files")),
    ];
    let found: Vec<BTreeSet<u32>> = std::thread::scope(|s| {
        let runs: Vec<_> = stores
            .iter()
            .zip(PLACES)
            .map(|(store, list)| {
                let all = &all;
                s.spawn(move || {
                    let towns: Vec<Position> =
                        marks(list).into_iter().filter_map(|m| m.town).collect();
                    level(store, all, &towns)
                })
            })
            .collect();
        runs.into_iter()
            .map(|r| r.join().expect("an era's land"))
            .collect()
    });
    let mut every: Vec<u32> = found[0]
        .iter()
        .filter(|c| found[1].contains(c) && found[2].contains(c))
        .copied()
        .collect();
    eprintln!(
        "{:?} in each era, {} in all three",
        found.iter().map(BTreeSet::len).collect::<Vec<_>>(),
        every.len()
    );
    // Taken in a scattered order that never changes, each apart from those before it.
    every.sort_by_key(|c| {
        c.wrapping_mul(0x9E37_79B9)
            .rotate_left(13)
            .wrapping_mul(0x85EB_CA6B)
    });
    let at = |c: u32| {
        let k = c & 0xFF;
        world(
            LandblockId((c >> 8) as u16),
            (k / 8) as f32 * 24.0 + 12.0,
            (k % 8) as f32 * 24.0 + 12.0,
        )
    };
    let mut kept: Vec<u32> = Vec::new();
    for c in every {
        let p = at(c);
        if kept.len() < WANTED && kept.iter().all(|&k| apart(at(k), p) >= APART) {
            kept.push(c);
        }
    }
    eprintln!("{} kept", kept.len());
    kept.sort_unstable();
    let mut text = String::from(
        "# Where the Police Box may come: level, dry, open ground a player can walk to, far from the towns, in every era.\n\
         # Written by tools/engine-view/examples/police_box_spots.rs; do not edit.\n# cell\tx\ty\n",
    );
    for c in kept {
        let k = c & 0xFF;
        let _ = writeln!(
            text,
            "0x{:08X}\t{}\t{}",
            (c >> 8) << 16 | (k + 1),
            (k / 8) * 24 + 12,
            (k % 8) * 24 + 12
        );
    }
    std::fs::write(out, text).expect("the list");
}
