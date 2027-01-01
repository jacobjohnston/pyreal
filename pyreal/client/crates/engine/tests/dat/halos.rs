//! Which of the dats' glows retail holds even ([`pyreal_engine::glow::even`]), and which of those
//! are lamps' halos ([`pyreal_engine::glow::halo`]).

use std::collections::BTreeSet;
use std::sync::Arc;

use pyreal_animation::data::AnimAssets;
use pyreal_animation::MotionDriver;
use pyreal_dat::{DbType, RetailDatStore};
use pyreal_engine::glow::{even, glow_of, halo, lamp};
use pyreal_engine::particles::sprite_of;
use pyreal_primitives::{DataId, Frame, Quat, ServerTime, Vec3};
use pyreal_world_data::anim_assets::DatAnimAssets;

/// Retail's halos of firelight, a brazier's yellow and a chandelier's orange.
const HALOS: [u32; 2] = [0x0100_16FD, 0x0100_192B];

/// The pictures of `store`'s halos.
fn pictures(store: &Arc<RetailDatStore>) -> BTreeSet<u32> {
    let assets = DatAnimAssets::new(Arc::clone(store));
    store
        .ids_of(DbType::ParticleEmitter)
        .into_iter()
        .filter_map(|id| assets.emitter_info(id))
        .filter(|e| halo(glow_of(store, sprite_of(e)).as_ref(), e))
        .map(|e| sprite_of(&e).0)
        .collect()
}

/// A lamp's halo is one of retail's two of firelight, and nothing else held still is: not a blue,
/// green, red or magenta lamp's, a weapon's or a blinking light's. The older worlds' are the same two.
#[test]
fn only_firelights_halos_sway() {
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    assert_eq!(pictures(&store), BTreeSet::from(HALOS));
    for older in [
        pyreal_dat::testing::open_classic_store_or_fail(),
        pyreal_dat::testing::open_launch_store_or_fail(),
    ] {
        assert_eq!(pictures(&Arc::new(older)), BTreeSet::from(HALOS));
    }
    let assets = DatAnimAssets::new(Arc::clone(&store));
    let is = |id: u32| {
        let e = assets.emitter_info(DataId(id)).expect("the emitter");
        halo(glow_of(&store, sprite_of(&e)).as_ref(), &e)
    };
    for id in [0x3200_03FD, 0x3200_039A, 0x3200_0829, 0x3200_0385] {
        assert!(is(id), "{id:#X} is a lamp's");
    }
    // A blue, a green, a magenta and a red lamp, a weapon, a quick shimmer and a red blink.
    for id in [
        0x3200_03A5,
        0x3200_03A4,
        0x3200_0400,
        0x3200_0408,
        0x3200_046D,
        0x3200_068D,
        0x3200_08C4,
    ] {
        assert!(!is(id), "{id:#X} keeps its own look");
    }
}

/// A chandelier and a brazier are lamps; a column of magic stars, whose siblings glow red and
/// blue, is not, though it holds a halo of firelight.
#[test]
fn a_column_of_stars_is_no_lamp() {
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let assets: Arc<dyn AnimAssets> = Arc::new(DatAnimAssets::new(Arc::clone(&store)));
    for (setup, want) in [
        (0x0200_069D, true),
        (0x0200_0624, true),
        (0x0200_169E, false),
        (0x0200_169F, false),
    ] {
        let mut d = MotionDriver::new(Arc::clone(&assets));
        assert!(d.set_setup(assets.setup(DataId(setup)).expect("the setup")));
        d.env.in_cell = true;
        let frame = Frame::new(Vec3::new(1.0, 1.0, 1.0), Quat::IDENTITY);
        for k in 0..10 {
            d.cur_time = ServerTime(1000.0 + f64::from(k) / 30.0);
            d.update_parts(&frame);
            d.update_scripts();
            d.update_particles(true);
        }
        assert!(!d.particles.is_empty(), "{setup:#X} glows");
        let is = lamp(&d, |e| glow_of(&store, sprite_of(e)));
        assert_eq!(is, want, "{setup:#X}");
    }
}

/// A lamp's glow is even, whatever its colour, and a wisp's trail and a spell's burst fade.
#[test]
fn a_lamps_glow_is_even_and_a_trails_fades() {
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let assets = DatAnimAssets::new(store);
    let is = |id: u32| even(&assets.emitter_info(DataId(id)).expect("the emitter"));
    // A chandelier, a brazier, and a green, a blue and a magenta lamp.
    for id in [
        0x3200_03FD,
        0x3200_039A,
        0x3200_03A4,
        0x3200_03A5,
        0x3200_0400,
    ] {
        assert!(is(id), "{id:#X} is held even");
    }
    for id in [0x3200_0402, 0x3200_04FC, 0x3200_092D, 0x3200_01E7] {
        assert!(!is(id), "{id:#X} fades");
    }
}
