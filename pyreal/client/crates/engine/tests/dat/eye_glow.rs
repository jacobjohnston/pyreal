//! An Empyrean's, an Umbraen's and a Penumbraen's eyes glow by themselves, in their own colour, and
//! the Empyrean's lose retail's balls alone.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use pyreal_animation::data::AnimAssets;
use pyreal_animation::MotionDriver;
use pyreal_assets::hook::HookData;
use pyreal_assets::material::Palette;
use pyreal_assets::{CharGen, PhysicsScript, Setup};
use pyreal_dat::{DbType, RetailDatStore};
use pyreal_engine::asset::texture::{PaletteSwap, TexturePixels};
use pyreal_engine::eye_glow::{colour, glow_map, lights, lit, stands_for, EyeLight};
use pyreal_primitives::num::math::powf;
use pyreal_primitives::{CellId, DataId, Frame, Position, Quat, ServerTime, Vec3};
use pyreal_world_data::anim_assets::DatAnimAssets;

const EMPYREAN: u32 = 9;
const UMBRAEN: u32 = 5;
const PENUMBRAEN: u32 = 10;
/// The balls' emitter and picture, and the body the dats give no player.
const BALLS: u32 = 0x3200_09E3;
const BALL: u32 = 0x0100_1101;
const UNSCALED: u32 = 0x0200_1A17;

fn creation(store: &RetailDatStore) -> CharGen {
    super::decode(store, DbType::CharGen, DataId(0x0E00_0002)).expect("the creation table")
}

/// How a heritage's eyes are to glow.
fn light_of(heritage: u32) -> Option<EyeLight> {
    match heritage {
        EMPYREAN => Some(EyeLight::Radiant),
        UMBRAEN | PENUMBRAEN => Some(EyeLight::Ember),
        _ => None,
    }
}

/// Every setup whose default script hangs the balls.
fn hung(store: &RetailDatStore) -> BTreeSet<u32> {
    let scripts: BTreeSet<u32> = store
        .ids_of(DbType::PhysicsScript)
        .into_iter()
        .filter(|&id| {
            super::decode::<PhysicsScript>(store, DbType::PhysicsScript, id).is_some_and(|s| {
                s.script_data.iter().any(|d| {
                    matches!(&d.hook.data, HookData::CreateParticle(c) if c.emitter_info_id.0 == BALLS)
                })
            })
        })
        .map(|id| id.0)
        .collect();
    store
        .ids_of(DbType::Setup)
        .into_iter()
        .filter(|&id| {
            super::decode::<Setup>(store, DbType::Setup, id)
                .is_some_and(|s| scripts.contains(&s.default_script_id.0))
        })
        .map(|id| id.0)
        .collect()
}

/// The eyes that glow are those three heritages' alone. The balls hang on the Empyrean bodies: every
/// ball goes and nothing else a body gives off does.
#[test]
fn an_empyreans_eyes_glow_in_place_of_retails_balls() {
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let assets: Arc<dyn AnimAssets> = Arc::new(DatAnimAssets::new(Arc::clone(&store)));
    let mut glowing = BTreeMap::from([(UNSCALED, EyeLight::Radiant)]);
    for (&heritage, group) in &creation(&store).heritage_groups {
        for sex in group.sexes.values() {
            let setup = assets.setup(sex.setup);
            assert_eq!(lit(setup.as_deref()), light_of(heritage), "{}", sex.setup);
            if let Some(light) = light_of(heritage) {
                glowing.insert(sex.setup.0, light);
            }
        }
    }
    assert_eq!(glowing.len(), 7);
    let balled = |light: &EyeLight| *light == EyeLight::Radiant;
    let bodies: BTreeSet<u32> = glowing
        .iter()
        .filter(|b| balled(b.1))
        .map(|b| *b.0)
        .collect();
    assert_eq!(hung(&store), bodies);
    for id in store.ids_of(DbType::Setup) {
        let setup = assets.setup(id);
        assert_eq!(lit(setup.as_deref()), glowing.get(&id.0).copied(), "{id}");
    }
    for (id, light) in glowing {
        let setup = assets.setup(DataId(id)).expect("the setup");
        assert_eq!(
            lights(&store, Some(&setup), DataId(0x0100_005A)),
            Some(light)
        );
        assert_eq!(
            lights(&store, Some(&setup), setup.parts[0]),
            None,
            "{id:#X}"
        );
        let mut d = MotionDriver::new(Arc::clone(&assets));
        assert!(d.set_setup(setup));
        let frame = Frame::new(Vec3::new(30.0, 40.0, 12.0), Quat::IDENTITY);
        d.env.in_cell = true;
        d.env.position = Position::new(CellId(0), frame);
        d.update_parts(&frame);
        for k in 0..30 {
            d.cur_time = ServerTime(1000.0 + f64::from(k) / 30.0);
            d.update_parts(&frame);
            d.update_scripts();
            d.update_particles(true);
        }
        let balls = d
            .particles
            .iter()
            .filter(|e| e.info.hw_gfxobj_id.0 == BALL)
            .count();
        assert!(d.particles.iter().count() >= 2, "{id:#X}");
        assert_eq!(balls, if balled(&light) { 2 } else { 0 }, "{id:#X}");
        for e in d.particles.iter() {
            assert_eq!(stands_for(&d, e), e.info.hw_gfxobj_id.0 == BALL, "{id:#X}");
        }
    }
}

/// Each of their eye colours is one colour throughout its palette, and the glow is that colour.
#[test]
fn glowing_eyes_take_the_characters_eye_colour() {
    let store = pyreal_dat::testing::open_store_or_fail();
    let cg = creation(&store);
    let mut seen = 0;
    let sexes = [EMPYREAN, UMBRAEN, PENUMBRAEN].map(|h| cg.heritage_groups[&h].sexes.values());
    for sex in sexes.into_iter().flatten() {
        let strip = sex.eye_strips[0].objdesc.texture_changes[0].2;
        for &palette in &sex.eye_colors {
            let p: Palette =
                super::decode(&store, DbType::Palette, DataId(palette)).expect("the palette");
            let whole = p.colors_argb[256] & 0x00FF_FFFF;
            assert!(
                p.colors_argb[256..320]
                    .iter()
                    .all(|c| c & 0x00FF_FFFF == whole),
                "{palette:#X}"
            );
            let swap = PaletteSwap {
                base: DataId(sex.base_palette.0),
                ranges: vec![(DataId(palette), 32, 8)],
                wire: true,
            };
            let glow = colour(&store, strip, Some(&swap)).expect("a glow");
            for (k, g) in glow.into_iter().enumerate() {
                let c = f32::from(whole.to_be_bytes()[k + 1]) / 255.0;
                let shown = if g <= 0.003_130_8 {
                    12.92 * g
                } else {
                    1.055 * powf(g, 1.0 / 2.4) - 0.055
                };
                assert!((shown - c).abs() < 0.01, "{palette:#X}: {glow:?}");
            }
            seen += 1;
        }
    }
    assert_eq!(seen, 34);
}

/// The eye strips of `heritage` that show an open eye.
fn strips(store: &RetailDatStore, heritage: u32) -> BTreeSet<u32> {
    creation(store).heritage_groups[&heritage]
        .sexes
        .values()
        .flat_map(|s| &s.eye_strips)
        .flat_map(|e| [&e.objdesc, &e.objdesc_bald])
        .flat_map(|o| o.texture_changes.iter().map(|c| c.2 .0))
        .filter(|&t| {
            glow_map(store, DataId(t), EyeLight::Radiant)
                .is_some_and(|m| m.levels[0].iter().step_by(4).any(|&r| r > 0))
        })
        .collect()
}

/// Every eye strip glows in its eye alone, dark at the picture's border, and evenly in its middle
/// whatever the strip paints there (no iris, no pupil). An Empyrean's is its own colour in the
/// middle and white at the lids; an ember is its own colour throughout and dim at the lids.
#[test]
fn an_eyes_glow_runs_from_its_middle_to_its_lids() {
    let store = pyreal_dat::testing::open_store_or_fail();
    for heritage in [EMPYREAN, UMBRAEN, PENUMBRAEN] {
        let strips = strips(&store, heritage);
        assert!(strips.len() >= 5, "{strips:X?}");
        for t in strips {
            let radiant = glow_map(&store, DataId(t), EyeLight::Radiant).expect("a map");
            let ember = glow_map(&store, DataId(t), EyeLight::Ember).expect("a map");
            let (w, h) = (radiant.width as usize, radiant.height as usize);
            let brightest = |m: &TexturePixels| {
                u32::from(*m.levels[0].iter().step_by(4).max().expect("a picture"))
            };
            let (full, hot) = (brightest(&radiant), brightest(&ember));
            let (mut own, mut white, mut dim) = (0, 0, 0);
            let texels = radiant.levels[0].chunks(4).zip(ember.levels[0].chunks(4));
            for (i, (r, e)) in texels.enumerate() {
                let (x, y) = (i % w, i / w);
                let (glow, pale) = (u32::from(r[0]), u32::from(r[1]));
                let coal = u32::from(e[0]);
                assert!(pale <= glow && e[1] == 0, "{t:#X} at {x},{y}");
                if x == 0 || y == 0 || x == w - 1 || y == h - 1 {
                    assert_eq!((glow, coal), (0, 0), "{t:#X} at {x},{y}");
                }
                own += usize::from(glow > 60 && pale * 4 < glow);
                white += usize::from(glow > 20 && pale * 4 > 3 * glow);
                dim += usize::from(coal > 0 && coal * 5 < hot * 2);
                if glow > 60 && pale == 0 {
                    let even = glow * 10 >= full * 9 && coal * 4 >= hot * 3;
                    assert!(even, "{t:#X} at {x},{y}: {glow}, {coal}");
                }
            }
            let who = format!("{t:#X}: {own} own, {white} white, {dim} dim");
            assert!(own > 20 && white >= 5 && dim >= 5, "{who}");
        }
    }
}

/// The dats before Throne of Destiny have none of the three, and nothing in them glows so.
#[test]
fn no_older_bodys_eyes_glow() {
    for store in [
        pyreal_dat::testing::open_classic_store_or_fail(),
        pyreal_dat::testing::open_launch_store_or_fail(),
    ] {
        let store = Arc::new(store);
        let assets = DatAnimAssets::new(Arc::clone(&store));
        let groups = creation(&store).heritage_groups;
        assert!(groups.keys().all(|&h| light_of(h).is_none()));
        assert!(hung(&store).is_empty());
        for id in store.ids_of(DbType::Setup) {
            assert_eq!(lit(assets.setup(id).as_deref()), None, "{id}");
        }
    }
}
