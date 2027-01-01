//! Ground cover: placed on the GPU, the same on every visit.

use std::sync::Arc;

use glam::Vec3;
use pyreal_art_pack::{ArtPack, PackGroundCover, PackLod, PackMaterial, PackModel, PackPrimitive};
use pyreal_engine::world::{ground_height, load_area, Area, AssetLoader};
use pyreal_engine::{Camera, SkyLight};
use pyreal_primitives::DataId;

/// A meadow west of Holtburg, all grass.
const MEADOW: u16 = 0xA9B3;

/// A pack with one kind of cover on the grasses: a blade, a third of a metre high.
pub(super) fn grass_pack() -> ArtPack {
    let id = DataId(0xC000_0000);
    let v = |x: f32, z: f32| {
        [
            x,
            0.0,
            z,
            0.0,
            -1.0,
            0.0,
            1.0,
            0.0,
            0.0,
            1.0,
            0.5,
            1.0 - z * 3.0,
            1.0,
            1.0,
            1.0,
            1.0,
        ]
    };
    let vertices = [v(-0.05, 0.0), v(0.05, 0.0), v(0.0, 0.33)].concat();
    let lod = |distance: f32| PackLod {
        distance,
        primitives: vec![PackPrimitive {
            vertices: vertices.clone().into(),
            indices: vec![0, 1, 2].into(),
            material: PackMaterial {
                base_color: [0.2, 0.6, 0.1, 1.0],
                base_color_image: None,
                normal_image: None,
                normal_scale: 1.0,
                metal_rough_image: None,
                metallic: 0.0,
                roughness: 0.8,
                occlusion_image: None,
                occlusion_strength: 0.0,
                alpha_cutoff: None,
                double_sided: true,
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
            },
            piece: None,
        }],
        views: None,
        shadows_only: false,
    };
    ArtPack {
        models: vec![PackModel {
            id,
            foliage: true,
            wind: 1.0,
            trunk: true,
            far: true,
            lods: vec![lod(10.0), lod(20.0), lod(30.0)],
            bounds: ([0.0, 0.0, 0.17], 0.2),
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
        ground_cover: vec![PackGroundCover {
            id,
            grounds: (1 << 1) | (1 << 3) | (1 << 9),
            density: 2.0,
            scale: (0.8, 1.2),
            steepest: 40.0,
        }],
        ..Default::default()
    }
}

/// [`grass_pack`] with its blades cut out of a picture, as a real pack's plants are: their
/// distance card baked from the same picture.
fn pictured_pack() -> ArtPack {
    const SIDE: u32 = 64;
    let texels: Vec<u8> = (0..SIDE * SIDE)
        .flat_map(|i| {
            let blade = (i % SIDE) % 16 < 9;
            [50, 140, 30, if blade { 255 } else { 0 }]
        })
        .collect();
    let mut pack = grass_pack();
    pack.images = vec![pyreal_art_pack::Image {
        width: SIDE,
        height: SIDE,
        srgb: true,
        levels: vec![Arc::new(texels)],
        format: None,
    }]
    .into();
    for p in pack.models[0]
        .lods
        .iter_mut()
        .flat_map(|l| &mut l.primitives)
    {
        p.material.base_color_image = Some(0);
        p.material.alpha_cutoff = Some(0.5);
        // The picture laid right across the blade, so that some of it is cut away.
        let mut vertices = p.vertices.to_vec();
        for (v, u) in vertices
            .as_chunks_mut::<16>()
            .0
            .iter_mut()
            .zip([0.0, 1.0, 0.5])
        {
            v[10] = u;
        }
        p.vertices = vertices.into();
    }
    pack
}

/// Plants with a picture, from the eye's feet out to their distance cards, are drawn frame after
/// frame without the graphics device being lost. It can only fail on a card whose driver
/// mishandles their shader, as an RX 6800's did (`WGPU_BACKEND` `dx12` and `vulkan`) while a plant
/// and its card read their picture at a place each.
#[test]
fn cover_plants_do_not_lose_the_device() {
    let store = pyreal_dat::testing::open_store_or_fail();
    let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
    let mut engine = super::engine();
    let lost = Arc::new(std::sync::OnceLock::<String>::new());
    engine.gpu.device.set_device_lost_callback({
        let lost = Arc::clone(&lost);
        move |reason, message| {
            if reason == wgpu::DeviceLostReason::Unknown {
                let _ = lost.set(message);
            }
        }
    });
    let mut loader = AssetLoader::with_pack(pyreal_engine::pack::EnginePack::new(Arc::new(
        pictured_pack(),
    )));
    load_area(
        &mut engine,
        &mut loader,
        &store,
        &region,
        Area {
            center: MEADOW,
            radius: 1,
        },
    );
    let world = engine.renderer.world_origin;
    let z = ground_height(&store, &region, MEADOW, 90.0, 90.0).expect("the ground");
    let camera = Camera {
        position: Vec3::new(
            f32::from(MEADOW >> 8) * 192.0 + 90.0 - world.x,
            f32::from(MEADOW & 0xFF) * 192.0 + 90.0 - world.y,
            z + 2.0,
        ),
        pitch: -0.3,
        far: 300.0,
        ..Camera::default()
    };
    let target = engine.gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("output"),
        size: wgpu::Extent3d {
            width: 640,
            height: 360,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: engine.renderer.output_format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let view = target.create_view(&Default::default());
    for frame in 0..4 {
        engine
            .render(&camera, &SkyLight::default(), &view, (640, 360))
            .expect("a frame");
        let waited = engine.gpu.device.poll(wgpu::PollType::wait_indefinitely());
        assert!(
            lost.get().is_none() && waited.is_ok(),
            "the device was lost by frame {frame}: {:?}, {waited:?}",
            lost.get()
        );
    }
    let cover = engine.renderer.cover.as_ref().expect("the pack's cover");
    let drawn = cover.read_counts(&engine.gpu);
    assert!(
        drawn[0].iter().all(|n| *n > 0),
        "plants at every level, the cards too: {drawn:?}"
    );
}

/// The plants placed in the world square `[x0, x0 + 8) by [y0, y0 + 8)` (world metres), seen
/// straight down from 25 metres over it (`offset` metres east) with the area loaded round block
/// `center`: each one's world foot (to the millimetre) and scale, once. The cover reaches twice
/// the pack's, so no plant in the square is shrinking away with distance.
fn plants_in(center: u16, x0: f32, y0: f32, offset: f32) -> Vec<[i64; 4]> {
    let store = pyreal_dat::testing::open_store_or_fail();
    let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
    let mut engine = super::engine();
    engine.renderer.cover_reach = 2.0;
    let mut loader =
        AssetLoader::with_pack(pyreal_engine::pack::EnginePack::new(Arc::new(grass_pack())));
    load_area(
        &mut engine,
        &mut loader,
        &store,
        &region,
        Area { center, radius: 1 },
    );
    let world = engine.renderer.world_origin;
    let (bx, by) = (
        f32::from(MEADOW >> 8) * 192.0,
        f32::from(MEADOW & 0xFF) * 192.0,
    );
    let local = (x0 + 4.0 - bx, y0 + 4.0 - by);
    let z = ground_height(&store, &region, MEADOW, local.0, local.1).expect("the ground");
    let camera = Camera {
        position: Vec3::new(x0 + 4.0 + offset - world.x, y0 + 4.0 - world.y, z + 25.0),
        pitch: -1.5,
        far: 200.0,
        ..Camera::default()
    };
    engine
        .render_to_rgba(&camera, &SkyLight::default(), (256, 256))
        .expect("a frame");
    let cover = engine.renderer.cover.as_ref().expect("the pack's cover");
    let mut out: Vec<[i64; 4]> = cover
        .read_plants(&engine.gpu)
        .into_iter()
        .map(|(at, _, _, _)| (Vec3::new(at[0] + world.x, at[1] + world.y, at[2]), at[3]))
        .filter(|(p, _)| (x0..x0 + 8.0).contains(&p.x) && (y0..y0 + 8.0).contains(&p.y))
        .map(|(p, s)| {
            #[allow(clippy::cast_possible_truncation)]
            let mm = |v: f32| (v * 1000.0).round() as i64;
            [mm(p.x), mm(p.y), mm(p.z), mm(s)]
        })
        .collect();
    out.sort_unstable();
    // A plant in the band before its level's end is drawn at both levels.
    out.dedup();
    out
}

/// The same square of meadow grows the same plants seen from two places and with the area
/// loaded round two different blocks (render space moved by a block): where each stands, how
/// high and how large, to the millimetre.
#[test]
fn cover_placement_is_the_same_on_every_visit() {
    let (x0, y0) = (
        f32::from(MEADOW >> 8) * 192.0 + 90.0,
        f32::from(MEADOW & 0xFF) * 192.0 + 90.0,
    );
    let first = plants_in(MEADOW, x0, y0, 0.0);
    assert!(
        first.len() > 40,
        "{} plants in 64 square metres",
        first.len()
    );
    let moved = plants_in(MEADOW, x0, y0, 2.0);
    assert_eq!(first, moved, "seen from two metres east");
    let elsewhere = plants_in(MEADOW + 0x0100, x0, y0, 0.0);
    assert_eq!(
        first, elsewhere,
        "with the area loaded round the next block east"
    );
}

/// The cover keeps off a building's walls, not the 24-metre cell its frame stands in: round
/// 0xAAB3's pyramid no plant stands inside its walls, plants grow within three metres of them,
/// and the cell the building stands on (which the old rule left bare) holds plants.
#[test]
fn cover_grows_up_to_a_buildings_walls() {
    const BLOCK: u16 = 0xAAB3;
    let store = pyreal_dat::testing::open_store_or_fail();
    let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
    let mut engine = super::engine();
    let mut loader =
        AssetLoader::with_pack(pyreal_engine::pack::EnginePack::new(Arc::new(grass_pack())));
    load_area(
        &mut engine,
        &mut loader,
        &store,
        &region,
        Area {
            center: BLOCK,
            radius: 1,
        },
    );
    let info: pyreal_assets::LandblockInfo = {
        let id = DataId(u32::from(BLOCK) << 16 | 0xFFFE);
        let bytes = store
            .read_typed(pyreal_dat::DbType::Lbi, id)
            .expect("the block's information");
        pyreal_assets::Decode::decode_payload_in(store.era_of(id), id, &bytes).expect("decodes")
    };
    let b = info
        .buildings
        .iter()
        .find(|b| b.id == DataId(0x0100_14C3))
        .expect("the pyramid");
    let (low, high) = pyreal_engine::world::walls_of(&store, b.id).expect("its walls");
    let x = pyreal_engine::asset::object::object_affine(&b.frame, 1.0).x_axis;
    let world = engine.renderer.world_origin;
    let block = glam::Vec2::new(
        f32::from(BLOCK >> 8) * 192.0,
        f32::from(BLOCK & 0xFF) * 192.0,
    );
    let print = pyreal_engine::land::Footprint {
        at: glam::Vec2::new(b.frame.origin.x, b.frame.origin.y) + block - world,
        axis: glam::Vec2::new(x.x, x.y).normalize(),
        low,
        high,
    };
    let z = ground_height(&store, &region, BLOCK, b.frame.origin.x, b.frame.origin.y)
        .expect("the ground");
    // Near enough that the plants by the walls are not yet shrinking away with distance.
    let camera = Camera {
        position: print.at.extend(z + 30.0),
        pitch: -1.5,
        far: 300.0,
        ..Camera::default()
    };
    engine
        .render_to_rgba(&camera, &SkyLight::default(), (256, 256))
        .expect("a frame");
    let plants = engine
        .renderer
        .cover
        .as_ref()
        .expect("the pack's cover")
        .read_plants(&engine.gpu);
    let gaps: Vec<f32> = plants
        .iter()
        .map(|(at, _, _, _)| print.gap(glam::Vec2::new(at[0], at[1])))
        .collect();
    let inside = gaps.iter().filter(|g| **g <= 0.0).count();
    let close = gaps.iter().filter(|g| **g > 0.0 && **g < 3.0).count();
    eprintln!(
        "{} plants, {inside} inside the walls, {close} within 3 m",
        gaps.len()
    );
    assert_eq!(inside, 0, "no plant inside the walls");
    assert!(close > 10, "plants grow up to the walls: {close}");
    let cell = |v: f32| (v / 24.0).floor();
    let home = (cell(b.frame.origin.x), cell(b.frame.origin.y));
    let in_home = plants
        .iter()
        .filter(|(at, _, _, _)| {
            let p = glam::Vec2::new(at[0], at[1]) + world - block;
            (cell(p.x), cell(p.y)) == home
        })
        .count();
    assert!(in_home > 0, "the building's own cell grows plants");
}

/// The stones among the grass are drawn with a real picture, the land's bare rock: a live texture
/// other than white, kept through a sweep that frees what nothing draws.
#[test]
fn cover_stones_bind_the_land_s_rock_picture() {
    let store = pyreal_dat::testing::open_store_or_fail();
    let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
    let mut engine = super::engine();
    let mut loader =
        AssetLoader::with_pack(pyreal_engine::pack::EnginePack::new(Arc::new(grass_pack())));
    load_area(
        &mut engine,
        &mut loader,
        &store,
        &region,
        Area {
            center: MEADOW,
            radius: 1,
        },
    );
    let cover = engine.renderer.cover.as_ref().expect("the pack's cover");
    let (slot, per_m) = cover.stone_picture().expect("the stones' picture");
    assert_ne!(
        slot,
        pyreal_engine::materials::WHITE,
        "a picture, not white"
    );
    assert!(per_m > 0.0, "{per_m} repeats a metre");
    assert!(
        engine.materials.texture_live(slot),
        "slot {slot} holds a picture"
    );
    pyreal_engine::evict::evict(&mut engine, &mut loader, []);
    assert!(
        engine.materials.texture_live(slot),
        "slot {slot} kept when nothing draws it"
    );
}

/// A corpse lying in the grass is picked through the blades in front of it: the pixels that name
/// it with the cover drawn are those that name it without, though blades stand before some.
#[test]
fn a_corpse_in_the_grass_is_picked_through_it() {
    use pyreal_animation::MotionCommand;
    use pyreal_engine::body::Body;
    use pyreal_primitives::{Frame, Quat, Vec3 as DVec3};

    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
    let mut engine = super::engine();
    let mut loader =
        AssetLoader::with_pack(pyreal_engine::pack::EnginePack::new(Arc::new(grass_pack())));
    load_area(
        &mut engine,
        &mut loader,
        &store,
        &region,
        Area {
            center: MEADOW,
            radius: 1,
        },
    );
    let (x, y) = (90.0, 90.0);
    let z = ground_height(&store, &region, MEADOW, x, y).expect("the ground");
    let world = engine.renderer.world_origin;
    let at = glam::Vec2::new(
        f32::from(MEADOW >> 8) * 192.0 + x,
        f32::from(MEADOW & 0xFF) * 192.0 + y,
    ) - world;
    let mut body = Body::new(
        Arc::new(pyreal_world_data::anim_assets::DatAnimAssets::new(
            Arc::clone(&store),
        )),
        DataId(0x0200_07DD),
        None,
        Frame::new(DVec3::new(at.x, at.y, z), Quat::IDENTITY),
    )
    .expect("a drudge");
    assert!(body.driver.set_motion_table(DataId(0x0900_0008)));
    assert_eq!(body.command(MotionCommand::DEAD), 0);
    body.advance(4.0);
    body.driver.update_parts(&body.frame);
    assert!(body.place(&mut engine, &mut loader, &store) > 5);
    let camera = Camera {
        position: at.extend(z + 1.2) - Vec3::new(0.0, 3.0, 0.0),
        pitch: -0.35,
        far: 300.0,
        ..Camera::default()
    };
    let size = (160, 120);
    let look = |engine: &mut pyreal_engine::Engine| {
        engine
            .render_to_rgba(&camera, &SkyLight::default(), size)
            .expect("a frame");
        let depth: Vec<f32> = pyreal_engine::read_texture(
            &engine.gpu,
            engine.renderer.depth_texture().expect("the depth"),
            4,
        )
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect();
        let named: Vec<bool> = (0..size.1)
            .flat_map(|py| (0..size.0).map(move |px| (px, py)))
            .map(|p| engine.renderer.pick(&engine.gpu, p) == Some(body.object))
            .collect();
        (named, depth)
    };
    let (with_cover, grassy) = look(&mut engine);
    let cover = engine.renderer.cover.take();
    assert!(cover.is_some(), "the pack's cover");
    let (bare, plain) = look(&mut engine);
    let body_pixels = bare.iter().filter(|n| **n).count();
    // Reverse Z: a blade before the body is nearer, so deeper.
    let behind_blades = (0..bare.len())
        .filter(|&i| bare[i] && grassy[i] > plain[i] + 1e-6)
        .count();
    eprintln!("{body_pixels} pixels name the corpse, {behind_blades} behind blades");
    assert!(body_pixels > 100, "the corpse is in view");
    assert!(behind_blades > 10, "blades stand before the corpse");
    assert_eq!(with_cover, bare, "the same pixels name the corpse");
}
