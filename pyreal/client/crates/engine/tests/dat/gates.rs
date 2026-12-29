//! Portals in the world: which setups are drawn as a vortex, and their colours, in each era.

use std::sync::Arc;

use pyreal_animation::data::{AnimAssets, ParticleType};
use pyreal_animation::hooks::HookKind;
use pyreal_animation::MotionDriver;
use pyreal_dat::RetailDatStore;
use pyreal_engine::gates::{disc_of, is_portal, look_of, stacked, Worn, DISCS, SCRIPTS};
use pyreal_engine::particles::sprite_of;
use pyreal_primitives::DataId;
use pyreal_world_data::anim_assets::DatAnimAssets;

/// The setups an era's dats hold of the portals', each naming the script it is told by.
fn held(store: RetailDatStore) -> Vec<u32> {
    let assets = DatAnimAssets::new(Arc::new(store));
    SCRIPTS
        .iter()
        .filter_map(|&(script, setup, _)| {
            let s = assets.setup(DataId(setup))?;
            assert_eq!(s.default_script, Some(DataId(script)), "{setup:#X}");
            Some(setup)
        })
        .collect()
}

/// Every portal setup names its listed script wherever it is: all of them at the end of retail,
/// the seven colours and the shadow in February 2005, the seven colours in 1999.
#[test]
fn the_portal_setups_are_told_by_their_scripts_in_every_era() {
    assert_eq!(
        held(pyreal_dat::testing::open_store_or_fail()).len(),
        SCRIPTS.len()
    );
    assert!(held(pyreal_dat::testing::open_classic_store_or_fail()).len() >= 8);
    assert!(held(pyreal_dat::testing::open_launch_store_or_fail()).len() >= 7);
}

/// A portal is one; Dark Vapor (whose whirl is the shadow portal's) and a broken portal are not.
#[test]
fn only_the_portals_are_drawn_as_a_vortex() {
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let assets: Arc<dyn AnimAssets> = Arc::new(DatAnimAssets::new(store));
    let driver = |setup: u32| {
        let mut d = MotionDriver::new(Arc::clone(&assets));
        assert!(d.set_setup(assets.setup(DataId(setup)).expect("the setup")));
        d
    };
    assert!(is_portal(&driver(0x0200_01B3)));
    assert!(is_portal(&driver(0x0200_08FD)));
    assert!(!is_portal(&driver(0x0200_0FEF)));
    assert!(!is_portal(&driver(0x0200_0F2E)));
}

/// Each colour's glow picture is of its colour: the portals keep their own colours, read from
/// their pictures.
#[test]
fn each_portals_glow_is_its_own_colour() {
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let assets = DatAnimAssets::new(Arc::clone(&store));
    let glow = |setup: u32| {
        let script = assets.setup(DataId(setup)).and_then(|s| s.default_script);
        let steps = assets.script(script.expect("its script")).expect("decodes");
        let e = steps
            .steps
            .iter()
            .find_map(|s| match &s.hook.kind {
                HookKind::CreateParticle(c) => assets
                    .emitter_info(c.emitter_info_id)
                    .filter(|e| e.particle_type == ParticleType::ParabolicLvgagr),
                _ => None,
            })
            .expect("a glow");
        pyreal_engine::puffs::picture(&store, sprite_of(&e)).1
    };
    let purple = glow(0x0200_01B3);
    assert!(purple.z > purple.x && purple.x > purple.y * 4.0, "{purple}");
    let blue = glow(0x0200_05D2);
    assert!(blue.z > blue.x * 3.0 && blue.z > blue.y * 3.0, "{blue}");
    let green = glow(0x0200_05D3);
    assert!(
        green.y > green.x * 3.0 && green.y > green.z * 3.0,
        "{green}"
    );
    let orange = glow(0x0200_05D4);
    assert!(orange.x > orange.y * 2.0 && orange.y > orange.z, "{orange}");
    let red = glow(0x0200_05D5);
    assert!(red.x > red.y * 5.0 && red.x > red.z * 5.0, "{red}");
    let yellow = glow(0x0200_05D6);
    assert!(
        yellow.y > yellow.z * 5.0 && yellow.x > yellow.z * 5.0,
        "{yellow}"
    );
    let white = glow(0x0200_06F4);
    assert!(white.max_element() - white.min_element() < 0.05, "{white}");
}

/// A portal's colour as drawn is found again by its setup, for the portal space it leads into.
#[test]
fn a_portals_colour_is_found_by_its_setup() {
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let mut particles = pyreal_engine::particles::Particles {
        assets: Some(Arc::new(DatAnimAssets::new(store))),
        ..Default::default()
    };
    for (i, &(script, _, _)) in SCRIPTS.iter().enumerate() {
        #[allow(clippy::cast_precision_loss)]
        let c = glam::Vec3::new(i as f32, 0.5, 1.0);
        particles.portal_colours.insert(script, c);
    }
    for (i, &(_, setup, name)) in SCRIPTS.iter().enumerate() {
        #[allow(clippy::cast_precision_loss)]
        let want = glam::Vec3::new(i as f32, 0.5, 1.0);
        assert_eq!(particles.portal_colour(setup), Some(want), "{name}");
    }
    assert_eq!(particles.portal_colour(0x0200_0FEF), None);
}

/// Each portal's colour as drawn is its swirl's hue (the picture retail draws), so the blue portal
/// is blue and not violet and the orange one orange and not red; each is as wide as its swirl's
/// picture as it starts (5 times its 0.725 m half width, the great purple's 7 times).
#[test]
fn each_portal_is_drawn_in_its_swirls_hue_and_size() {
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let assets = DatAnimAssets::new(Arc::clone(&store));
    let look = |setup: u32| {
        let script = assets.setup(DataId(setup)).and_then(|s| s.default_script);
        pyreal_engine::gates::look_of(&assets, script.expect("its script"), |id| {
            let colour = pyreal_engine::puffs::picture(&store, DataId(id)).1;
            Some(Some((
                colour,
                pyreal_engine::puffs::picture_half(&store, DataId(id)),
            )))
        })
        .expect("a look")
    };
    let blue = look(0x0200_05D2).colour;
    assert!(blue.z > 0.9 && blue.y >= blue.x, "{blue}");
    let orange = look(0x0200_05D4).colour;
    assert!(orange.y > orange.x * 0.15, "{orange}");
    let yellow = look(0x0200_05D6).colour;
    assert!(yellow.y > yellow.x * 0.7, "{yellow}");
    for &(_, setup, name) in &SCRIPTS[..10] {
        assert!((look(setup).reach - 3.625).abs() < 1e-3, "{name}");
    }
    assert!((look(0x0200_167E).reach - 5.075).abs() < 1e-3);
}

/// Each swirl worn as a flat model is its portal's own: it wears the picture its script's swirl does,
/// 1.45 m wide. No setup of any era wears one, so only a server's own scenery is drawn by them.
#[test]
fn the_swirls_worn_as_bodies_are_the_portals_own_and_no_setups() {
    use crate::decode;
    use pyreal_assets::{GfxObj, Setup};
    use pyreal_dat::DbType;
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let assets = DatAnimAssets::new(Arc::clone(&store));
    let surfaces = |id: DataId| {
        let g: GfxObj = decode(&store, DbType::GfxObj, id).expect("a model");
        g.surfaces
    };
    for (gfx, script) in DISCS {
        let gfx = DataId(gfx);
        let steps = assets.script(DataId(script)).expect("a portal's script");
        let worn = surfaces(gfx);
        assert!(
            steps.steps.iter().any(|s| match &s.hook.kind {
                HookKind::CreateParticle(c) => assets
                    .emitter_info(c.emitter_info_id)
                    .is_some_and(|e| surfaces(sprite_of(&e)) == worn),
                _ => false,
            }),
            "{gfx}: its portal's picture"
        );
        let half = pyreal_engine::puffs::picture_half(&store, gfx);
        assert!((half - 0.725).abs() < 1e-3, "{gfx}: {half}");
    }
    for store in [
        pyreal_dat::testing::open_store_or_fail(),
        pyreal_dat::testing::open_classic_store_or_fail(),
        pyreal_dat::testing::open_launch_store_or_fail(),
    ] {
        let setups = store.ids_of(DbType::Setup);
        assert!(!setups.is_empty());
        for id in setups {
            if let Some(s) = decode::<Setup>(&store, DbType::Setup, id) {
                assert!(
                    !s.parts.iter().any(|p| DISCS.iter().any(|d| d.0 == p.0)),
                    "{id}"
                );
            }
        }
    }
}

/// A world event's portal: five swirls on carriers tipped upright, one before the other, are one
/// portal where the widest stands and as wide; tipped back into the sky they keep retail's look.
#[test]
fn a_servers_stack_of_swirls_is_one_portal_when_it_stands() {
    use pyreal_primitives::num::math::{cosf, sinf};
    use pyreal_primitives::{Frame, Quat, Vec3};
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let assets: Arc<dyn AnimAssets> = Arc::new(DatAnimAssets::new(Arc::clone(&store)));
    let layer = |gfx: u32, scale: f32, north: f32, pitch: f32| {
        let mut d = MotionDriver::new(Arc::clone(&assets));
        assert!(d.set_setup(assets.setup(DataId(0x0200_1871)).expect("the carrier")));
        d.part_array.parts[0].gfxobj_id = DataId(gfx);
        d.scale = scale;
        d.part_array
            .set_scale_internal(Vec3::new(scale, scale, scale));
        let half = pitch.to_radians() * 0.5;
        d.update_parts(&Frame::new(
            Vec3::new(10.0, 20.0 + north, 5.0),
            Quat {
                w: cosf(half),
                x: sinf(half),
                y: 0.0,
                z: 0.0,
            },
        ));
        d
    };
    let look = |script: u32| {
        look_of(&*assets, DataId(script), |id| {
            let colour = pyreal_engine::puffs::picture(&store, DataId(id)).1;
            let half = pyreal_engine::puffs::picture_half(&store, DataId(id));
            Some(Some((colour, half)))
        })
        .expect("a look")
    };
    let (purple, yellow) = (0x0100_1BD5, 0x0100_1CED);
    let layers = [
        (purple, 6.9),
        (yellow, 5.5),
        (purple, 4.1),
        (yellow, 2.8),
        (purple, 1.7),
    ];
    let mut worn = Vec::new();
    let mut north = 0.0;
    for (gfx, scale) in layers {
        let standing = disc_of(&layer(gfx, scale, north, 90.0)).expect("a swirl standing");
        assert!((standing.half - 0.725 * scale).abs() < 1e-3);
        assert!(standing.axis.y.abs() > 0.999, "{standing:?}");
        assert_eq!(disc_of(&layer(gfx, scale, north, 0.0)), None);
        assert_eq!(disc_of(&layer(gfx, scale, north, 185.0)), None);
        worn.push(Worn {
            disc: standing,
            look: look(standing.script),
            cell: 0,
            width: 1.0,
            shown: 1.0,
            light: 1.0,
        });
        north -= 0.2;
    }
    let one = stacked(worn);
    let [(g, _)] = one.as_slice() else {
        panic!("{one:?}")
    };
    assert!(g.centre.distance(glam::Vec3::new(10.0, 20.0, 5.0)) < 0.1);
    // Its opening shows to 0.77 of its radius, retail's swirl to 0.84 of its picture's half width.
    let (seen, was) = (g.radius * 0.77, 0.725 * 6.9 * 0.84);
    assert!((seen / was - 1.0).abs() < 0.05, "{seen} m, {was} m");
    assert_eq!(g.colour, look(0x3300_067A).colour);
    assert_eq!(g.heart, look(0x3300_06FE).colour);
    // Half see-through it shows half; with another picture it keeps retail's look.
    let mut faint = layer(purple, 6.9, 0.0, 90.0);
    faint.part_array.parts[0].set_translucency(0.5, false);
    let seen = disc_of(&faint).expect("a faint swirl").seen;
    assert!((seen - 0.5).abs() < 1e-6, "{seen}");
    let mut repainted = layer(purple, 6.9, 0.0, 90.0);
    repainted.part_array.parts[0].surface_overrides =
        Some(pyreal_animation::parts::SurfaceOverrides {
            texture_maps: vec![(DataId(0x0500_16E7), DataId(0x0500_126F))],
            ..Default::default()
        });
    assert_eq!(disc_of(&repainted), None);
    // An ordinary portal's own model is none of them.
    let mut portal = MotionDriver::new(Arc::clone(&assets));
    assert!(portal.set_setup(assets.setup(DataId(0x0200_01B3)).expect("a portal")));
    assert_eq!(disc_of(&portal), None);
}
