//! How long finding a dungeon's rooms takes, as a patrol asks: the region built round the start,
//! its drops worked out and the rooms built over it.

use pyreal_assets::Decode;
use pyreal_dat::DbType;

use crate::common::{dungeon, store, Dungeon};
use crate::sightlines::start_of;

/// Large End of Retail dungeons: Glenden Wood, the many-level one, Grievous Vault, the landblock
/// with the most cells, and the next largest.
const LARGE: [u16; 5] = [0x01E3, 0x01EE, 0x0189, 0x00D1, 0x7E03];

/// The whole search for `d`'s rooms from its patrol start: the rooms, and the milliseconds of the
/// region, of the drops, of the rooms and of all three.
fn search(d: &mut Dungeon) -> (usize, [f64; 4]) {
    let first = d.first_cell();
    let all = std::time::Instant::now();
    let t = std::time::Instant::now();
    let start = start_of(d.nav.region(first).expect("the first cell is loaded"));
    let region_ms = t.elapsed().as_secs_f64() * 1000.0;
    let t = std::time::Instant::now();
    let mut build = d.nav.room_build(&start).expect("a dungeon has rooms");
    let drops_ms = t.elapsed().as_secs_f64() * 1000.0;
    let t = std::time::Instant::now();
    let region = d.nav.region(first).expect("built");
    // A slice at a time, as the planning builds them.
    let g = loop {
        let mut budget = 1024;
        if let Some(g) = build.advance(region, &mut budget) {
            break g;
        }
    };
    let build_ms = t.elapsed().as_secs_f64() * 1000.0;
    let all_ms = all.elapsed().as_secs_f64() * 1000.0;
    (g.len(), [region_ms, drops_ms, build_ms, all_ms])
}

#[test]
#[ignore = "instrument: times the rooms search in large dungeons; run in release under the quiet lock"]
fn timing_the_rooms_search_in_large_dungeons() {
    for block in LARGE {
        let mut d = dungeon(block);
        let (rooms, [region, drops, build, all]) = search(&mut d);
        println!(
            "{block:04X}: {rooms} rooms in {all:.0} ms (region {region:.0}, drops {drops:.0}, \
             rooms {build:.0})"
        );
        assert!(rooms > 50, "{block:04X}: {rooms} rooms");
    }
}

#[test]
#[ignore = "instrument: lists the End of Retail landblocks with the most interior cells"]
fn list_the_largest_dungeons() {
    let store = store();
    let mut blocks = Vec::new();
    for block in 0..=u16::MAX {
        let id = pyreal_world_data::landblock::lbi_did(block);
        let Ok(bytes) = store.read_typed(DbType::Lbi, id) else {
            continue;
        };
        let Ok(lbi) =
            pyreal_assets::world::LandblockInfo::decode_payload_in(store.era_of(id), id, &bytes)
        else {
            continue;
        };
        if lbi.buildings.is_empty() && lbi.num_cells > 0 {
            blocks.push((lbi.num_cells, block));
        }
    }
    blocks.sort_unstable_by(|a, b| b.cmp(a));
    for (cells, block) in blocks.iter().take(20) {
        println!("{block:04X}: {cells} cells");
    }
}
