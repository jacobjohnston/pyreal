//! The font of energy 0x02000C27 (the Power Forges' white columns): told from steam, and drawn as
//! bursts of arcs with the enhanced looks.

use std::sync::Arc;

use pyreal_animation::data::AnimAssets;
use pyreal_engine::cells::OUTSIDE;
use pyreal_engine::particles::{Look, Particles};
use pyreal_engine::puffs::{placed_kind, steam_of, Stream, STEAM};
use pyreal_engine::surge::{is_picture, is_surge, LIGHT, PICTURES, SPARKS};
use pyreal_primitives::{DataId, Frame, Quat, Vec3};
use pyreal_world_data::anim_assets::DatAnimAssets;

/// The font, its script's emitter and its picture.
const FONT: u32 = 0x0200_0C27;
const EMITTER: u32 = 0x3200_06A8;
const PICTURE: u32 = 0x0100_28B5;

/// The font's emitter throws white jagged tendrils, grey and added, endless and swelling, which
/// steam's rule alone would take for steam: it is no volume, at the end of retail and in February
/// 2005 (the Power Forges came in December 2004). The same picture drawn in (0x320006AA) and the
/// font's blue and purple kin are retail's pictures as they were, and a vent's steam is steam.
#[test]
fn the_power_forges_font_is_no_steam() {
    for (era, store) in [
        ("end of retail", pyreal_dat::testing::open_store_or_fail()),
        ("2005", pyreal_dat::testing::open_classic_store_or_fail()),
    ] {
        let store = Arc::new(store);
        let assets = DatAnimAssets::new(Arc::clone(&store));
        let setup = assets.setup(DataId(FONT)).expect("the font");
        assert!(setup.default_script.is_some(), "{era}");
        let emitter = |id: u32| assets.emitter_info(DataId(id)).expect("the emitter");
        let font = emitter(EMITTER);
        assert_eq!(font.hw_gfxobj_id, DataId(PICTURE), "{era}");
        assert!(is_picture(PICTURE) && is_surge(&font), "{era}");
        // What steam's rule alone says of it.
        let tone = pyreal_engine::lamps::tone(&store, DataId(PICTURE));
        assert!(tone.grey && !tone.flat, "{era}: {tone:?}");
        assert_eq!(steam_of(tone, true, &Stream::of(&font)), Some(STEAM));
        assert_eq!(placed_kind(&store, DataId(PICTURE), &font), None, "{era}");
        // Drawn in, it never swelled: retail's picture.
        let drawn_in = emitter(0x3200_06AA);
        assert!(!is_surge(&drawn_in), "{era}");
        assert_eq!(placed_kind(&store, DataId(PICTURE), &drawn_in), None);
        // Its blue and purple kin, and a vent's steam.
        for (id, picture) in [(0x3200_06A4, 0x0100_28B0), (0x3200_0363, 0x0100_168C)] {
            assert!(!is_picture(picture));
            assert_eq!(placed_kind(&store, DataId(picture), &emitter(id)), None);
        }
        assert_eq!(
            placed_kind(&store, DataId(0x0100_0FC3), &emitter(0x3200_01AE)),
            Some(STEAM),
            "{era}: a vent's steam"
        );
    }
}

/// The 1999 dats hold no font: its purple forebear 0x02000593 alone.
#[test]
fn the_launch_dats_have_no_font() {
    let store = Arc::new(pyreal_dat::testing::open_launch_store_or_fail());
    let assets = DatAnimAssets::new(Arc::clone(&store));
    assert!(assets.setup(DataId(FONT)).is_none());
    assert!(assets.emitter_info(DataId(EMITTER)).is_none());
    assert!(assets.setup(DataId(0x0200_0593)).is_some());
}

/// A placed font, stepped until its column stands: with the enhanced looks its particles are
/// records of bursts (a heart and sparks at its foot with them), none a picture or a ball of
/// vapour; without them they are retail's pictures. Either way its own violet light stands over
/// its foot.
#[test]
fn a_fonts_bursts_are_arcs_with_the_enhanced_looks_and_retails_pictures_without() {
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let assets: Arc<dyn AnimAssets> = Arc::new(DatAnimAssets::new(Arc::clone(&store)));
    let sprite = pyreal_engine::particles::Sprite {
        mesh: pyreal_engine::scene::MeshId(0),
        draws: Vec::new(),
        cards: Vec::new(),
        mode: 0,
        reach: 100.0,
        tone: pyreal_engine::lamps::tone(&store, DataId(PICTURE)),
        size: 1.5,
        colour: glam::Vec3::splat(0.1),
        slender: false,
        half: 0.75,
        bound: 1.0,
        fire: None,
        glow: None,
        soft: false,
        beam: None,
        spark: None,
    };
    let eye = glam::Vec3::new(30.0, 28.0, 13.0);
    let stood = |smoke: bool, picture: Option<u32>| {
        let mut p = Particles {
            assets: Some(Arc::clone(&assets)),
            smoke,
            ..Particles::default()
        };
        for id in PICTURES {
            p.sprites.insert(id, Some(sprite.clone()));
        }
        // The burst picture's slot, as `prepare_sprite` makes it ready.
        p.surges.picture = picture;
        let here = Frame::new(Vec3::new(30.0, 40.0, 12.0), Quat::IDENTITY);
        assert!(p.spawn(DataId(FONT), here, 1.0, OUTSIDE, 7));
        for k in 0..240 {
            p.step(1000.0 + f64::from(k) / 30.0, eye);
        }
        p.collect(eye, &[], |_| true);
        p
    };

    let p = stood(true, Some(9));
    assert!(p.drawn.is_empty(), "{:?}", p.drawn.first());
    assert!(p.instances[p.surges.range.0 as usize..]
        .iter()
        .all(|i| i.1 == 9));
    assert_eq!(p.surges.picture, Some(9), "kept from frame to frame");
    assert!(p.puff_runs.is_empty(), "no vapour");
    // Its bursts (retail holds up to twenty), its heart, and those of its sparks in the air.
    let (first, count) = p.surges.range;
    assert!(
        (16..=21 + SPARKS).contains(&count),
        "{count} records from {first}"
    );
    assert_eq!(first as usize + count as usize, p.instances.len());
    assert_eq!(p.records.len(), count as usize);
    let kinds: Vec<f32> = p.records.iter().map(|r| r.0[7]).collect();
    let of = |k: f32| kinds.iter().filter(|&&x| (x - k).abs() < 1e-6).count();
    assert!(of(0.0) >= 15 && of(1.0) == 1 && of(2.0) >= 1, "{kinds:?}");
    // The bursts climb from the foot and swell as they go.
    let bursts: Vec<&[f32; 12]> = p
        .records
        .iter()
        .map(|r| &r.0)
        .filter(|r| r[7] == 0.0)
        .collect();
    let high = bursts.iter().map(|r| r[2]).fold(f32::MIN, f32::max);
    assert!(high > 12.0 + 10.0, "the column's top at {high}");
    let (low, top) = bursts.iter().fold((&bursts[0], &bursts[0]), |(l, t), r| {
        (
            if r[2] < l[2] { r } else { l },
            if r[2] > t[2] { r } else { t },
        )
    });
    assert!(top[3] > low[3] * 4.0, "{} to {}", low[3], top[3]);
    let lit = |p: &Particles| {
        assert!(p.flashes.is_empty(), "no strike's lamp");
        assert_eq!(p.surges.lamps.len(), 1, "its light");
        let lamp = &p.surges.lamps[0];
        assert_eq!(lamp.colour, LIGHT);
        assert!(lamp.position.distance(glam::Vec3::new(30.0, 40.0, 12.0)) < 4.0);
        assert!(
            (80.0..=100.0).contains(&lamp.intensity),
            "{}",
            lamp.intensity
        );
    };
    lit(&p);

    // Without the enhanced looks, or until the burst picture is made.
    for p in [stood(false, Some(9)), stood(true, None)] {
        assert_eq!(p.surges.range.1, 0);
        assert!(p.drawn.len() >= 15, "{}", p.drawn.len());
        assert!(p
            .drawn
            .iter()
            .all(|d| d.look == Look::Picture && is_picture(d.sprite)));
        assert!(p.records.is_empty(), "no heart or sparks");
        lit(&p);
    }
}
