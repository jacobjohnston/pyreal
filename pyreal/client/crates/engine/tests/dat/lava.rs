//! Retail's lava drawn live ([`pyreal_engine::lava`]): its sheets, its glowing ground and its
//! boiling magma, in each era's files.

use pyreal_assets::{GfxObj, Setup, Surface};
use pyreal_dat::{DbType, RetailDatStore};
use pyreal_engine::asset::material::is_lava_sheet;
use pyreal_primitives::DataId;
use pyreal_world_data::landblock::load_region;

use super::decode;

/// Whether every surface of `setup`'s parts is a lava sheet's.
fn all_lava(store: &RetailDatStore, setup: u32) -> bool {
    let print = |t| pyreal_art_pack::fingerprint::of_record(store, t);
    let s: Setup = decode(store, DbType::Setup, DataId(setup)).expect("setup");
    s.parts.iter().all(|p| {
        let g: GfxObj = decode(store, DbType::GfxObj, *p).expect("part");
        g.surfaces.iter().all(|id| {
            let surf: Surface = decode(store, DbType::Surface, *id).expect("surface");
            is_lava_sheet(&surf, &print)
        })
    })
}

/// End of retail's lava sheets (the server's Mag-Ma! floors and the dungeons' own) are lava; the
/// vent on Aerlinthe and the boiling magma's marker are not.
#[test]
fn end_of_retails_lava_sheets_are_lava() {
    let store = pyreal_dat::testing::open_store_or_fail();
    for setup in [
        0x0200_068F,
        0x0200_0DA8,
        0x0200_0E68,
        0x0200_172B,
        0x0200_1A78,
        0x0200_1A7B,
    ] {
        assert!(all_lava(&store, setup), "{setup:#X}");
    }
    for setup in [0x0200_0840, 0x0200_0485] {
        assert!(!all_lava(&store, setup), "{setup:#X}");
    }
}

/// The 2005 and 1999 files draw the same sheets with the same picture in their own palette; 2005's
/// unlit vent parts stay plain molten rock.
#[test]
fn the_older_eras_lava_sheets_are_lava() {
    let store = pyreal_dat::testing::open_classic_store_or_fail();
    for setup in [0x0200_068F, 0x0200_0DA8, 0x0200_0E68] {
        assert!(all_lava(&store, setup), "{setup:#X}");
    }
    assert!(!all_lava(&store, 0x0200_0840));
    let launch = pyreal_dat::testing::open_launch_store_or_fail();
    assert!(all_lava(&launch, 0x0200_068F));
}

/// Volcano1 is the glowing ground in every era; Volcano2 (ash, or red rock in 1999) is not.
#[test]
fn volcano_ground_glows_in_every_era() {
    for store in [
        pyreal_dat::testing::open_store_or_fail(),
        pyreal_dat::testing::open_classic_store_or_fail(),
        pyreal_dat::testing::open_launch_store_or_fail(),
    ] {
        let region = load_region(&store).expect("region");
        let glowing = pyreal_engine::lava::glowing_types(&region);
        assert_eq!(region.terrain_types[25].terrain_name, "Volcano1");
        assert_eq!(glowing, 1 << 25, "{glowing:#b}");
    }
}

/// The boiling magma's setups play the scripts [`pyreal_engine::lava::BOILING`] names, and a
/// brazier's do not.
#[test]
fn the_boiling_magmas_scripts_are_named() {
    let store = pyreal_dat::testing::open_store_or_fail();
    let script = |id: u32| {
        let s: Setup = decode(&store, DbType::Setup, DataId(id)).expect("setup");
        s.default_script_id.0
    };
    for setup in [
        0x0200_0485,
        0x0200_06A4,
        0x0200_06A5,
        0x0200_06A7,
        0x0200_06A8,
        0x0200_06A9,
        0x0200_06AA,
    ] {
        assert!(
            pyreal_engine::lava::BOILING.contains(&script(setup)),
            "{setup:#X}"
        );
    }
    for setup in [0x0200_0344, 0x0200_034D] {
        assert!(
            !pyreal_engine::lava::BOILING.contains(&script(setup)),
            "{setup:#X}"
        );
    }
}
