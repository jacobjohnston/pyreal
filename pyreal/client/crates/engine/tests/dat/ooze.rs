//! Retail's acid pools drawn as ooze ([`is_ooze`]).

use pyreal_assets::{GfxObj, Setup, Surface};
use pyreal_dat::{DbType, RetailDatStore};
use pyreal_engine::asset::material::{describe_surface, is_ooze, KindTable, PackMaps, SurfaceKind};
use pyreal_primitives::DataId;

use super::decode;

/// Whether every surface of `setup`'s parts is drawn as ooze.
fn all_ooze(store: &RetailDatStore, setup: u32) -> bool {
    let print = |t| pyreal_art_pack::fingerprint::of_record(store, t);
    let s: Setup = decode(store, DbType::Setup, DataId(setup)).expect("setup");
    s.parts.iter().all(|p| {
        let g: GfxObj = decode(store, DbType::GfxObj, *p).expect("part");
        g.surfaces.iter().all(|id| {
            let surf: Surface = decode(store, DbType::Surface, *id).expect("surface");
            is_ooze(&surf, &print)
        })
    })
}

/// End of retail's acid (Acid, wcid 6122, and the pools the dungeons place) is ooze; the unlit
/// weapon's part that shares the 2005 picture is not.
#[test]
fn end_of_retails_acid_pools_are_ooze() {
    let store = pyreal_dat::testing::open_store_or_fail();
    for setup in [
        0x0200_07A7,
        0x0200_0FB6,
        0x0200_0DA9,
        0x0200_1716,
        0x0200_172A,
    ] {
        assert!(all_ooze(&store, setup), "{setup:#X}");
    }
    let print = |t| pyreal_art_pack::fingerprint::of_record(&store, t);
    let weapon: Surface = decode(&store, DbType::Surface, DataId(0x0800_11AF)).expect("surface");
    assert!(!is_ooze(&weapon, &print));
    // A pack's kind for it gives way to the ooze's, as the world sets it.
    let acid: Surface = decode(&store, DbType::Surface, DataId(0x0800_09FB)).expect("surface");
    let pack = PackMaps {
        kind: Some(SurfaceKind::Ooze),
        ..PackMaps::default()
    };
    let d = describe_surface(&acid, false, None, &KindTable::default(), pack);
    assert_eq!(d.kind, SurfaceKind::Ooze);
    assert!(d.emissive > 0.7);
}

/// The 2005 files draw the same acid with their own picture and palette.
#[test]
fn the_2005_acid_pools_are_ooze() {
    let store = pyreal_dat::testing::open_classic_store_or_fail();
    for setup in [0x0200_07A7, 0x0200_0DA9] {
        assert!(all_ooze(&store, setup), "{setup:#X}");
    }
}

/// Retail's acid sheets take a lip down to the floor: the big pools' half-metre sheet and the small
/// puddle's (0x0100403A, ten centimetres up), each closing its whole edge.
#[test]
fn the_acid_sheets_take_a_lip_down_to_the_floor() {
    let store = pyreal_dat::testing::open_store_or_fail();
    for (part, height) in [(0x0100_1A8E, 0.5), (0x0100_2B71, 0.5), (0x0100_403A, 0.1)] {
        let g: GfxObj = decode(&store, DbType::GfxObj, DataId(part)).expect("part");
        let mesh = pyreal_engine::asset::mesh::gfxobj_mesh(&g);
        let (vertices, indices) = pyreal_engine::ooze::lip(&mesh, 0).expect("a lip");
        assert!(!indices.is_empty(), "{part:#X}");
        let top = vertices
            .iter()
            .map(|v| v.position[2])
            .fold(f32::MIN, f32::max);
        let low = vertices
            .iter()
            .map(|v| v.position[2])
            .fold(f32::MAX, f32::min);
        assert!(
            (top - pyreal_engine::ooze::top(height)).abs() < 1e-4,
            "{part:#X} {top}"
        );
        assert!(low < 0.0, "{part:#X} {low}");
    }
}
