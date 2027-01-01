//! Degrade levels drawn as cards turned to the eye (the dats' `degrade_mode` 2 to 5).

use glam::{Affine3A, Vec3};
use pyreal_engine::world::AssetLoader;
use pyreal_engine::{Camera, Engine, SkyLight};
use pyreal_primitives::DataId;

use super::engine;

/// A plant whose level past 53 degrade metres is a card turned about its upright axis (mode 5).
const PLANT: DataId = DataId(0x0100_0044);

/// The plant, scaled up, seen at its card's distance from the south and from the east covers about as much
/// of the frame either way: the card turns to face the eye rather than showing its edge.
#[test]
fn a_card_level_turns_to_the_eye() {
    let store = pyreal_dat::testing::open_store_or_fail();
    let chain = pyreal_engine::asset::object::degrade_chain(&store, PLANT);
    assert_eq!(chain.first().map(|l| l.mode), Some(5), "{chain:?}");
    let mut engine = engine();
    // Forty times its size, 30 m away is 0.75 m over its scale; at a 75th of the dats'
    // distances that is 56 degrade metres, the card's, short of its fading out from 60.
    engine.renderer.lod_bias = 1.0 / 75.0;
    // A fixed exposure and no bloom: the frames differ only where the plant is.
    engine.renderer.exposure = pyreal_engine::renderer::Exposure::Manual(0.2);
    engine.renderer.bloom = 0.0;
    let at = Affine3A::from_scale(Vec3::splat(40.0));
    let mut loader = AssetLoader::default();
    let size = (240, 240);
    // The first frame has nothing of a last frame's to go on.
    engine
        .render_to_rgba(&Camera::default(), &SkyLight::default(), size)
        .expect("a frame");
    // The pixels the plant changes: the frame with it against the frame without it.
    let mut covered = |position: Vec3, yaw: f32| {
        let camera = Camera {
            position,
            yaw,
            fov_y: 58.7f32.to_radians(),
            far: 100.0,
            ..Camera::default()
        };
        let light = SkyLight::default();
        assert_eq!(loader.place_object(&mut engine, &store, PLANT, at, true), 1);
        let with = engine
            .render_to_rgba(&camera, &light, size)
            .expect("a frame");
        let stats = engine.renderer.read_cull_stats(&engine.gpu);
        assert_eq!(stats.degraded, 1, "drawn at its card: {stats:?}");
        let (id, _) = engine.scene.instances().next().expect("the plant");
        engine.scene.remove_instance(id);
        let without = engine
            .render_to_rgba(&camera, &light, size)
            .expect("a frame");
        with.as_chunks::<4>()
            .0
            .iter()
            .zip(without.as_chunks::<4>().0)
            .filter(|(a, b)| a != b)
            .count()
    };
    // From the south looking north, and from the east looking west.
    let south = covered(Vec3::new(0.0, -30.0, -2.5), 0.0);
    let east = covered(Vec3::new(30.0, 0.0, -2.5), std::f32::consts::FRAC_PI_2);
    assert!(south > 50 && east > 50, "{south} and {east} pixels");
    let ratio = south.max(east) as f32 / south.min(east) as f32;
    assert!(ratio < 1.5, "{south} against {east} pixels");
}

/// The Object Detail scale moves where the plant gives way to its card: at a ninetieth of the
/// dats' distances (the scale 1) it is its card alone, at 2.5 times that its near level alone, and
/// at 1.5 times, inside the band before the switch, both, each through the other's screen door.
#[test]
fn object_detail_moves_the_switch_and_crossfades_the_levels_over_a_band() {
    let store = pyreal_dat::testing::open_store_or_fail();
    let mut engine = engine();
    engine.renderer.exposure = pyreal_engine::renderer::Exposure::Manual(0.2);
    let at = Affine3A::from_scale(Vec3::splat(40.0));
    let mut loader = AssetLoader::default();
    assert_eq!(loader.place_object(&mut engine, &store, PLANT, at, true), 1);
    let camera = Camera {
        position: Vec3::new(0.0, -30.0, -2.5),
        fov_y: 58.7f32.to_radians(),
        far: 100.0,
        ..Camera::default()
    };
    let mut at_scale = |scale: f32| {
        engine.renderer.lod_bias = scale / 90.0;
        engine
            .render_to_rgba(&camera, &SkyLight::default(), (160, 160))
            .expect("a frame");
        engine.renderer.read_cull_stats(&engine.gpu)
    };
    let card = at_scale(1.0);
    let near = at_scale(2.5);
    let both = at_scale(1.5);
    assert_eq!((card.visible_instances, card.degraded), (1, 1), "{card:?}");
    assert_eq!((near.visible_instances, near.degraded), (1, 0), "{near:?}");
    assert!(
        near.visible_triangles > card.visible_triangles,
        "{near:?} {card:?}"
    );
    assert_eq!(both.degraded, 0, "{both:?}");
    assert_eq!(
        both.visible_triangles,
        near.visible_triangles + card.visible_triangles,
        "both levels in the band: {both:?}"
    );
}

/// A trunk two metres across and ten high, as pack vertices (sixteen floats each) and indices.
fn trunk() -> (Vec<f32>, Vec<u32>) {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    let sides = [
        ([1.0f32, 0.0], [1.0f32, 0.0, 0.0]),
        ([0.0, 1.0], [0.0, 1.0, 0.0]),
        ([-1.0, 0.0], [-1.0, 0.0, 0.0]),
        ([0.0, -1.0], [0.0, -1.0, 0.0]),
    ];
    for (k, (d, n)) in sides.into_iter().enumerate() {
        let a = [d[0] - d[1], d[1] + d[0]];
        let b = [d[0] + d[1], d[1] - d[0]];
        for (p, z) in [(b, 0.0), (a, 0.0), (a, 10.0), (b, 10.0)] {
            vertices.extend([
                p[0], p[1], z, n[0], n[1], n[2], 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0,
            ]);
        }
        let base = u32::try_from(k * 4).unwrap_or(0);
        indices.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    (vertices, indices)
}

/// A pack whose model for retail object `tree` is a trunk ten metres high, its one level of shape
/// drawn to the end, then its card (a level of pictures baked from it).
pub(super) fn tree_pack(tree: DataId) -> pyreal_art_pack::ArtPack {
    use pyreal_art_pack::cards::{bake_parts, Part};
    use pyreal_art_pack::{ArtPack, PackLod, PackMaterial, PackModel, PackPrimitive};

    let (vertices, indices) = trunk();
    let material = PackMaterial {
        base_color: [0.2, 0.5, 0.2, 1.0],
        base_color_image: None,
        normal_image: None,
        normal_scale: 1.0,
        metal_rough_image: None,
        metallic: 0.0,
        roughness: 0.8,
        occlusion_image: None,
        occlusion_strength: 0.0,
        alpha_cutoff: None,
        double_sided: false,
        emissive: 0.0,
        emissive_image: None,
        brew: None,
        blink: None,
        scroll: None,
        pool: false,
        retail: None,
        height_image: None,
        coverage: false,
        mirror: None,
        vista: None,
    };
    let card = bake_parts(
        &[Part {
            vertices: &vertices,
            indices: &indices,
            picture: None,
            base_color: material.base_color,
            cut: None,
            double_sided: false,
            roughness: 0.8,
        }],
        true,
        pyreal_art_pack::images::Blocks::Nearest,
    )
    .expect("the trunk's card");
    let mut card_lod = card.lod;
    for p in &mut card_lod.primitives {
        p.material.base_color_image = Some(0);
        p.material.normal_image = Some(1);
    }
    let shape = PackLod {
        distance: f32::INFINITY,
        primitives: vec![PackPrimitive {
            vertices: vertices.into(),
            indices: indices.into(),
            material,
            piece: None,
        }],
        views: None,
        shadows_only: false,
    };
    ArtPack {
        models: vec![PackModel {
            id: tree,
            foliage: true,
            wind: 0.0,
            trunk: true,
            far: true,
            lods: vec![shape, card_lod],
            bounds: ([0.0, 0.0, 5.0], 5.2),
            fingerprint: None,
            draws_on: Default::default(),
            alike: false,
            least_scale: 0.0,
            dated: None,
            bare: false,
            blocks: Vec::new(),
            lights: Vec::new(),
            fountain: None,
            waking: None,
            credit: Default::default(),
        }],
        images: vec![card.colour, card.normal].into(),
        ..Default::default()
    }
}

/// A pack tree past its last level of shape draws as its card (its level of pictures, turned to
/// the eye): seen from 200 metres its pixels are the card's material, from 20 metres its shape's.
#[test]
fn a_pack_tree_past_its_last_shape_draws_as_a_card() {
    use pyreal_engine::asset::material::flags;
    use std::sync::Arc;

    let store = pyreal_dat::testing::open_store_or_fail();
    let tree = DataId(0x0200_FFF0);
    let pack = tree_pack(tree);
    let mut engine = engine();
    engine.renderer.exposure = pyreal_engine::renderer::Exposure::Manual(0.2);
    let pack = pyreal_engine::pack::EnginePack::new(Arc::new(pack));
    let mut loader = AssetLoader::with_pack(pack);
    let placed = loader.place_object(&mut engine, &store, tree, Affine3A::IDENTITY, true);
    assert_eq!(placed, 1);
    let size = (160, 160);
    // Whether the frame's pixels are drawn with an impostor's material, and with another's.
    let mut seen = |distance: f32| -> (bool, bool) {
        let camera = Camera {
            position: Vec3::new(0.0, -distance, 5.0),
            fov_y: 30f32.to_radians(),
            far: 1000.0,
            ..Camera::default()
        };
        engine
            .render_to_rgba(&camera, &SkyLight::default(), size)
            .expect("a frame");
        let ids = engine.renderer.ids_texture().expect("the ids");
        let ids = pyreal_engine::read_texture(&engine.gpu, ids, 4);
        let depth = engine.renderer.depth_texture().expect("the depth");
        let depth = pyreal_engine::read_texture(&engine.gpu, depth, 4);
        let (mut card, mut shape) = (false, false);
        let drawn = ids.as_chunks::<4>().0.iter().zip(depth.as_chunks::<4>().0);
        for (c, _) in drawn.filter(|(_, d)| f32::from_le_bytes(**d) > 0.0) {
            if let Some(m) = engine.materials.material(u32::from_le_bytes(*c)) {
                if m.flags & flags::IMPOSTOR != 0 {
                    card = true;
                } else if m.flags & flags::TERRAIN == 0 {
                    shape = true;
                }
            }
        }
        (card, shape)
    };
    assert_eq!(seen(20.0), (false, true), "near, its shape");
    assert_eq!(seen(200.0), (true, false), "far, its card");
}

/// A pack model's card in a room is lit as its shape there is, never by the sun outside: at noon
/// both are as bright from the same place.
#[test]
fn a_card_in_a_room_is_lit_as_its_shape() {
    use pyreal_engine::cells::{Cell, Volume};
    use std::sync::Arc;

    let store = pyreal_dat::testing::open_store_or_fail();
    let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
    let tree = DataId(0x0200_FFF0);
    let mut engine = engine();
    // Bright enough to see the room's own light.
    engine.renderer.exposure = pyreal_engine::renderer::Exposure::Manual(20.0);
    engine.renderer.bloom = 0.0;
    let half = Vec3::splat(500.0);
    let room = engine.cells.add(Cell {
        id: 0x0007_0100,
        portals: Vec::new(),
        volume: Some(Volume {
            planes: Vec::new(),
            min: -half,
            max: half,
            center: Vec3::ZERO,
        }),
        seen_outside: false,
        cellar: false,
        reach: f32::MAX,
        lit_above: 0.0,
    });
    let pack = pyreal_engine::pack::EnginePack::new(Arc::new(tree_pack(tree)));
    let mut loader = AssetLoader::with_pack(pack);
    let at = Affine3A::IDENTITY;
    let placed = loader.place_object_in(&mut engine, &store, tree, at, false, room);
    assert_eq!(placed, 1);
    let camera = Camera {
        position: Vec3::new(0.0, -200.0, 5.0),
        fov_y: 5f32.to_radians(),
        far: 1000.0,
        ..Camera::default()
    };
    let noon = SkyLight::at(&region, 0, 0.5);
    // The mean brightness of what is drawn, and how many instances are at a coarser level.
    let mut seen = |bias: f32| {
        engine.renderer.lod_bias = bias;
        let frame = engine
            .render_to_rgba(&camera, &noon, (160, 160))
            .expect("a frame");
        let depth = engine.renderer.depth_texture().expect("the depth");
        let depth = pyreal_engine::read_texture(&engine.gpu, depth, 4);
        let drawn: Vec<u8> = frame
            .as_chunks::<4>()
            .0
            .iter()
            .zip(depth.as_chunks::<4>().0)
            .filter(|(_, d)| f32::from_le_bytes(**d) > 0.0)
            .flat_map(|(c, _)| *c)
            .collect();
        assert!(drawn.len() > 400, "{} bytes drawn", drawn.len());
        let stats = engine.renderer.read_cull_stats(&engine.gpu);
        (super::light::mean(&drawn), stats.degraded)
    };
    let (shape, near) = seen(0.0);
    let (card, far) = seen(0.05);
    assert_eq!((near, far), (0, 1), "the shape, then the card");
    assert!(shape > 10.0, "the room's light shows: {shape}");
    assert!((card / shape - 1.0).abs() < 0.15, "{card} against {shape}");
}

/// A pack model drawn with a retail surface keeps its shape however far: its card was baked
/// without that surface's picture, so it would show blank.
#[test]
fn a_model_in_a_retail_surface_never_draws_as_its_blank_card() {
    use pyreal_art_pack::gltf::{RetailSurface, SkinMatter};
    use std::sync::Arc;

    let store = pyreal_dat::testing::open_store_or_fail();
    let keg = DataId(0x0200_FFF0);
    let degraded = |retail: Option<RetailSurface>| {
        let mut pack = tree_pack(keg);
        for p in &mut pack.models[0].lods[0].primitives {
            p.material.retail = retail;
        }
        let mut engine = engine();
        let pack = pyreal_engine::pack::EnginePack::new(Arc::new(pack));
        let mut loader = AssetLoader::with_pack(pack);
        let placed = loader.place_object(&mut engine, &store, keg, Affine3A::IDENTITY, false);
        assert_eq!(placed, 1);
        let camera = Camera {
            position: Vec3::new(0.0, -200.0, 5.0),
            fov_y: 30f32.to_radians(),
            far: 1000.0,
            ..Camera::default()
        };
        engine
            .render_to_rgba(&camera, &SkyLight::default(), (160, 160))
            .expect("a frame");
        let stats = engine.renderer.read_cull_stats(&engine.gpu);
        (stats.visible_instances, stats.degraded)
    };
    let surface = RetailSurface {
        part: 0,
        surface: 0,
        id: Some(0x0800_03F9),
        matter: SkinMatter::default(),
    };
    assert_eq!(degraded(None), (1, 1), "its own pictures: its card");
    assert_eq!(degraded(Some(surface)), (1, 0), "retail's: its shape");
}

/// A tree's solid shape for the shadows alone casts the shadows of a tree far off, and is never
/// seen: with one twice as wide the ground darkens more there, nothing changes near the eye, and
/// the view draws the same triangles.
#[test]
fn a_shape_for_the_shadows_alone_casts_only_far_off() {
    use pyreal_engine::renderer::Exposure;
    use std::sync::Arc;

    let store = pyreal_dat::testing::open_store_or_fail();
    let (tree, floor) = (DataId(0x0200_FFF0), DataId(0x0200_FFF1));
    // The frame of a tree on a wide floor from `distance` metres, and the triangles seen.
    let frame = |wide: bool, distance: f32| {
        let mut pack = tree_pack(tree);
        let mut ground = pack.models[0].clone();
        ground.id = floor;
        ground.lods.truncate(1);
        let mut flat = Vec::new();
        for (x, y) in [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            flat.extend([x * 80.0, y * 80.0, 0.0, 0.0, 0.0, 1.0]);
            flat.extend([1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0]);
        }
        ground.lods[0].primitives[0].vertices = flat.into();
        ground.lods[0].primitives[0].indices = vec![0, 1, 2, 0, 2, 3].into();
        pack.models.push(ground);
        if wide {
            let mut shape = pack.models[0].lods[0].clone();
            let mut vertices = shape.primitives[0].vertices.to_vec();
            for v in vertices.as_chunks_mut::<16>().0 {
                v[0] *= 2.0;
                v[1] *= 2.0;
            }
            shape.primitives[0].vertices = vertices.into();
            shape.shadows_only = true;
            pack.models[0].lods.insert(1, shape);
        }
        let mut engine = engine();
        engine.renderer.exposure = Exposure::Manual(0.2);
        engine.renderer.bloom = 0.0;
        let pack = pyreal_engine::pack::EnginePack::new(Arc::new(pack));
        let mut loader = AssetLoader::with_pack(pack);
        for id in [tree, floor] {
            assert_eq!(
                loader.place_object(&mut engine, &store, id, Affine3A::IDENTITY, true),
                1
            );
        }
        let camera = Camera {
            position: Vec3::new(0.0, -distance, 0.6 * distance),
            pitch: -0.55,
            fov_y: 45f32.to_radians(),
            far: 1000.0,
            ..Camera::default()
        };
        let light = SkyLight::default();
        let mut drawn = Vec::new();
        for _ in 0..2 {
            drawn = engine
                .render_to_rgba(&camera, &light, (200, 200))
                .expect("a frame");
        }
        assert!(engine.renderer.cascades.is_some(), "the sun casts");
        let stats = engine.renderer.read_cull_stats(&engine.gpu);
        (drawn, stats.visible_triangles)
    };
    // How many pixels the wide shape's shadow darkens, and how many it lights.
    let changed = |distance: f32| {
        let ((own, seen), (wide, with)) = (frame(false, distance), frame(true, distance));
        assert_eq!(seen, with, "seen from {distance} m");
        let sum = |p: &[u8; 4]| p.iter().map(|&c| i32::from(c)).sum::<i32>();
        let mut out = (0, 0);
        for (a, b) in own.as_chunks::<4>().0.iter().zip(wide.as_chunks::<4>().0) {
            out.0 += usize::from(sum(b) < sum(a) - 9);
            out.1 += usize::from(sum(b) > sum(a) + 9);
        }
        out
    };
    assert_eq!(changed(20.0), (0, 0), "near, its own shape casts");
    let (darker, lighter) = changed(90.0);
    assert!(
        darker > 40 && lighter * 10 < darker,
        "far off, the wide shape casts: {darker} pixels darker, {lighter} lighter"
    );
}

/// Particles on the cards kept in their buffer look as those on their pictures' own meshes: light
/// and smoke of many pictures over one another.
#[test]
fn particles_on_kept_cards_look_as_on_their_meshes() {
    use pyreal_engine::particles::{prepare_sprite, Drawn, Look};
    let store = std::sync::Arc::new(pyreal_dat::testing::open_store_or_fail());
    let mut engine = engine();
    engine.renderer.anti_aliasing = false;
    engine.renderer.exposure = pyreal_engine::renderer::Exposure::Manual(0.2);
    engine.renderer.frame_seconds = Some(0.0);
    engine.particles.assets = Some(std::sync::Arc::new(
        pyreal_world_data::anim_assets::DatAnimAssets::new(std::sync::Arc::clone(&store)),
    ));
    let mut loader = AssetLoader::default();
    // Every picture the particles of the first bodies use.
    let mut pictures: Vec<DataId> = (0x0200_0001..0x0200_1A00)
        .flat_map(|s| engine.particles.setup_sprites(DataId(s)))
        .collect();
    pictures.sort_unstable_by_key(|g| g.0);
    pictures.dedup();
    for &g in &pictures {
        prepare_sprite(&mut engine, &mut loader, &store, g);
    }
    let sprites = &engine.particles.sprites;
    let made: Vec<_> = pictures
        .iter()
        .filter(|g| sprites[&g.0].is_some())
        .collect();
    let pieces: Vec<u32> = made
        .iter()
        .flat_map(|g| sprites[&g.0].iter().flat_map(|s| s.cards.iter().flatten()))
        .map(|c| c.1)
        .collect();
    assert!(pieces.contains(&1) && pieces.iter().any(|n| *n > 1));
    let looks = [Look::Picture, Look::Smoke, Look::Glow(1), Look::Fire];
    let list: Vec<Drawn> = (0u8..)
        .zip(made.iter().cycle().take(looks.len() * made.len().min(60)))
        .map(|(k, g)| {
            let at = Vec3::new(
                f32::from(k % 16) - 7.5,
                12.0 + f32::from(k) * 0.02,
                f32::from(k / 16) - 7.5,
            );
            Drawn {
                sprite: g.0,
                transform: Affine3A::from_scale_rotation_translation(
                    Vec3::splat(1.5),
                    glam::Quat::IDENTITY,
                    at,
                ),
                alpha: 0.6,
                cell: u32::from(k % 5 == 0),
                distance: at.length(),
                light: false,
                look: looks[usize::from(k) % looks.len()],
                age: 0.4,
                seed: u32::from(k),
                group: 1,
            }
        })
        .collect();
    let frame = |engine: &mut Engine| {
        let mut seen = Vec::new();
        for _ in 0..3 {
            engine.particles.external.clone_from(&list);
            seen = engine
                .render_to_rgba(&Camera::default(), &SkyLight::default(), (320, 240))
                .expect("a frame");
        }
        (seen, engine.renderer.particle_draws)
    };
    for oit in [false, true] {
        engine.renderer.oit = oit;
        let (kept, few) = frame(&mut engine);
        let cards = engine.particles.sprites.clone();
        for s in engine.particles.sprites.values_mut().flatten() {
            s.cards.fill(None);
        }
        let (meshes, many) = frame(&mut engine);
        engine.particles.sprites.clear();
        let (none, _) = frame(&mut engine);
        engine.particles.sprites = cards;
        let most = |a: &[u8], b: &[u8]| a.iter().zip(b).map(|(x, y)| x.abs_diff(*y)).max();
        let seen = none
            .iter()
            .zip(&kept)
            .filter(|(a, b)| a.abs_diff(**b) > 16)
            .count();
        println!(
            "oit {oit}: {few} draws for {many}, {seen} of {} channels lit",
            kept.len()
        );
        assert!(
            few * 2 < many,
            "{few} draws on the cards, {many} on the meshes"
        );
        assert!(seen * 20 > kept.len(), "only {seen} channels show them");
        assert!(
            most(&kept, &meshes) <= Some(2),
            "{:?}",
            most(&kept, &meshes)
        );
    }
}

/// Past the loaded blocks a pack tree stands as its card, and one too low to see there does not.
#[test]
fn low_growth_has_no_far_tree() {
    use pyreal_engine::world::{place_far_trees, FAR_TREE_LEAST};
    let pack = pyreal_engine::pack::EnginePack::new(std::sync::Arc::new(tree_pack(PLANT)));
    let mut loader = AssetLoader::with_pack(pack);
    let mut engine = engine();
    let mut placed = |scale: f32| {
        let at = Affine3A::from_scale(Vec3::splat(scale));
        place_far_trees(&mut engine, &mut loader, &[(PLANT, at)], Vec3::ZERO, 1.0)
    };
    assert_eq!(placed(1.0), 1, "a tree");
    assert_eq!(placed(FAR_TREE_LEAST * 0.01), 0, "a flower");
}
