//! The surfaces' depth: relief only where a material has a height, the ground's
//! depth never moved by it, the road's relief following depth mapping, steep ground stood up past
//! the slope threshold.

use std::sync::Arc;

use glam::{Affine3A, Vec3};
use pyreal_art_pack::{ArtPack, Ground, Image, PackGround};
use pyreal_engine::asset::material::{flags, MaterialRecord, TextureKey, NO_TEXTURE};
use pyreal_engine::asset::mesh::{MeshData, Sides, SubMesh, Vertex};
use pyreal_engine::asset::texture::{PixelLayout, TexturePixels};
use pyreal_engine::ground_tint;
use pyreal_engine::renderer::{Exposure, Surfaces, RELIEF_HIGH, TRIPLANAR_FROM, TRIPLANAR_WHOLE};
use pyreal_engine::scene::{Instance, PipelineKind};
use pyreal_engine::world::{ground_height, load_area, load_far, Area, AssetLoader};
use pyreal_engine::{Camera, Engine, SkyLight};
#[cfg(feature = "natural-edges")]
use pyreal_primitives::DataId;
use pyreal_terrain::consts::ROAD_TERRAIN_TYPE;
use pyreal_terrain::land::merge::get_terrain_tex;

use super::{engine, words};

/// A picture `side` texels square, each texel's RGBA from `f(x, y)`.
fn picture(side: u32, f: impl Fn(u32, u32) -> [u8; 4]) -> TexturePixels {
    let mut texels = Vec::with_capacity((side * side * 4) as usize);
    for y in 0..side {
        for x in 0..side {
            texels.extend(f(x, y));
        }
    }
    TexturePixels {
        width: side,
        height: side,
        layout: PixelLayout::Rgba8 { srgb: false },
        levels: vec![texels],
    }
}

/// White and black stripes down the picture, eight texels each.
fn striped(x: u32) -> bool {
    (x / 8).is_multiple_of(2)
}

/// A wall four metres square in the plane y = 0, facing south (the eye), its picture twice across
/// it, drawn with material `material`.
fn wall(engine: &mut Engine, material: u32) {
    let corners = [(-2.0, 0.0), (2.0, 0.0), (2.0, 4.0), (-2.0, 4.0)];
    let mut mesh = MeshData::default();
    for (x, z) in corners {
        mesh.vertices.push(Vertex {
            position: [x, 0.0, z],
            normal: [0.0, -1.0, 0.0],
            uv: [(x + 2.0) / 2.0, (4.0 - z) / 2.0],
            extra: [0, 0],
        });
    }
    mesh.indices = vec![0, 1, 2, 0, 2, 3];
    mesh.submeshes.push(SubMesh {
        surface_index: 0,
        surface: None,
        sides: Sides::One,
        first_index: 0,
        index_count: 6,
    });
    mesh.fit_bounds();
    let id = engine
        .scene
        .add_mesh(&engine.gpu, &mesh, |_| {
            Some((material, PipelineKind::Opaque))
        })
        .expect("the wall");
    engine
        .scene
        .add_instance(Instance::at(id, Affine3A::IDENTITY, 1, 0))
        .expect("its instance");
}

/// The wall seen from the south-west, two metres off and a metre and a half up, its picture striped and, when
/// `height` says, its white stripes standing above its black ones: the frame with relief on and
/// with it off, and which pixels are the wall's.
fn wall_frames(height: bool) -> (Vec<u8>, Vec<u8>, Vec<bool>) {
    let mut e = engine();
    e.renderer.exposure = Exposure::Manual(0.3);
    e.renderer.bounce = false;
    // The occlusion gathers over the frames, so no two frames would match.
    e.renderer.ambient_occlusion = false;
    let stripes = picture(64, |x, _| {
        let v = if striped(x) { 230 } else { 20 };
        [v, v, v, 255]
    });
    let base = e.materials.add_texture(&e.gpu, &stripes).expect("a slot");
    let mut textures = [
        base, NO_TEXTURE, NO_TEXTURE, NO_TEXTURE, NO_TEXTURE, NO_TEXTURE,
    ];
    let mut bits = flags::HAS_BASE;
    if height {
        textures[2] = base;
        bits |= flags::HAS_HEIGHT;
    }
    let material = e
        .materials
        .add_material(MaterialRecord {
            base_color: [1.0; 4],
            textures,
            flags: bits,
            roughness: 0.8,
            alpha_cutoff: 0.5,
            ..Default::default()
        })
        .expect("a record");
    wall(&mut e, material);
    let camera = Camera {
        position: Vec3::new(-1.2, -1.5, 1.5),
        yaw: -0.7,
        pitch: 0.05,
        far: 50.0,
        ..Camera::default()
    };
    let light = SkyLight::default();
    let mut frame = |surfaces: Surfaces| {
        e.renderer.surfaces = surfaces;
        e.render_to_rgba(&camera, &light, (512, 384))
            .expect("a frame")
    };
    // The first frame has nothing of a last frame's to go on.
    frame(Surfaces::NONE);
    let on = frame(Surfaces::ALL);
    let off = frame(Surfaces::NONE);
    // The wall is all there is: what has depth is the wall.
    let wall: Vec<bool> = words(&e, e.renderer.depth_texture())
        .iter()
        .map(|&d| d != 0)
        .collect();
    (on, off, wall)
}

/// How many of the wall's pixels are its white stripes: brighter than its mean.
fn white(rgba: &[u8], wall: &[bool]) -> usize {
    let px = rgba.as_chunks::<4>().0;
    let on_wall = || {
        px.iter()
            .zip(wall)
            .filter(|(_, &w)| w)
            .map(|(p, _)| u32::from(p[1]))
    };
    let n = u32::try_from(on_wall().count()).unwrap_or(1).max(1);
    let mean = on_wall().sum::<u32>() / n;
    on_wall().filter(|&g| g > mean).count()
}

/// The wall drawn with `pixels`, uploaded from the frame's thread or made on another beside it.
fn pictured(pixels: &TexturePixels, beside: bool) -> Vec<u8> {
    let mut e = engine();
    e.renderer.exposure = Exposure::Manual(0.3);
    e.renderer.bounce = false;
    e.renderer.ambient_occlusion = false;
    let slot = e.materials.reserve_texture().expect("a slot");
    if beside {
        let device = e.gpu.device.clone();
        let made = std::thread::scope(|s| {
            s.spawn(|| pyreal_engine::materials::MadeTexture::new(&device, pixels))
                .join()
        });
        let made = made.expect("the thread").expect("the picture");
        e.materials.place_textures(&e.gpu, vec![(slot, made)]);
    } else {
        e.materials.fill_texture(&e.gpu, slot, pixels);
    }
    assert_eq!(e.materials.texture_bytes(), pixels.byte_size() as u64 + 4);
    let material = e
        .materials
        .add_material(MaterialRecord {
            base_color: [1.0; 4],
            textures: [
                slot, NO_TEXTURE, NO_TEXTURE, NO_TEXTURE, NO_TEXTURE, NO_TEXTURE,
            ],
            flags: flags::HAS_BASE,
            roughness: 0.8,
            alpha_cutoff: 0.5,
            ..Default::default()
        })
        .expect("a record");
    wall(&mut e, material);
    // Near at one edge and far at the other, so every level shows.
    let camera = Camera {
        position: Vec3::new(-2.6, -0.3, 1.5),
        yaw: -1.3,
        far: 50.0,
        ..Camera::default()
    };
    e.render_to_rgba(&camera, &SkyLight::default(), (512, 384))
        .expect("a frame")
}

/// A picture made on another thread draws as one uploaded from the frame's: plain texels and
/// blocks, with rows shorter than a copy's alignment and levels smaller than a block.
#[test]
fn a_picture_made_beside_the_frame_draws_as_one_uploaded_from_it() {
    let noise = |n: u32| (n.wrapping_mul(2_654_435_761) >> 24) as u8;
    let levels = |layout: PixelLayout, (width, height): (u32, u32)| {
        let block = if layout.is_block() { 4 } else { 1 };
        let levels = (0..=width.max(height).ilog2())
            .map(|k| {
                let across = (width >> k).max(1).div_ceil(block);
                let rows = (height >> k).max(1).div_ceil(block);
                (0..across * rows * layout.block_bytes())
                    .map(|n| noise(n + k * 7919))
                    .collect()
            })
            .collect();
        TexturePixels {
            width,
            height,
            layout,
            levels,
        }
    };
    let blank = pictured(&TexturePixels::solid([255; 4]), false);
    for pixels in [
        levels(PixelLayout::Rgba8 { srgb: true }, (40, 24)),
        levels(PixelLayout::Bgra8, (128, 64)),
        levels(PixelLayout::Bc1, (32, 64)),
        levels(PixelLayout::Bc7 { srgb: true }, (64, 64)),
    ] {
        let (frame, beside) = (pictured(&pixels, false), pictured(&pixels, true));
        assert!(frame != blank, "{:?} shows", pixels.layout);
        assert!(frame == beside, "{:?} differs", pixels.layout);
    }
}

/// Pictures waiting to be placed hold no commands: wgpu never frees an encoder's memory, and Metal
/// loses the device at 4096 command buffers not yet submitted. Only Metal fails on a breach.
#[test]
fn pictures_waiting_to_be_placed_hold_no_commands() {
    let mut e = engine();
    let pixels = TexturePixels::solid([255; 4]);
    let slot = e.materials.reserve_texture().expect("a slot");
    let mut made: Vec<_> = (0..4200)
        .map(|k| {
            pyreal_engine::materials::MadeTexture::new(&e.gpu.device, &pixels)
                .unwrap_or_else(|| panic!("the device is lost at picture {k}"))
        })
        .collect();
    let last = made.pop().expect("a picture");
    e.materials.place_textures(&e.gpu, vec![(slot, last)]);
    assert_eq!(e.materials.texture_bytes(), 8);
}

/// A surface with no height map draws exactly alike with relief on and off.
#[test]
fn a_surface_without_a_height_map_draws_alike_with_relief_on_and_off() {
    let (on, off, wall) = wall_frames(false);
    assert!(
        wall.iter().filter(|&&w| w).count() > 5000,
        "the wall is in view"
    );
    assert!(on == off, "relief changed a surface with no height");
}

/// A surface with a height map seen at a slant shows its relief: the raised white stripes hide
/// part of the sunken black ones beside them, so more of the wall is white.
#[test]
fn a_height_mapped_surface_shows_parallax() {
    let (on, off, wall) = wall_frames(true);
    let (lit_on, lit_off) = (white(&on, &wall), white(&off, &wall));
    assert!(lit_off > 2000, "the wall is in view");
    assert!(
        lit_on as f32 > lit_off as f32 * 1.01,
        "{lit_on} white pixels with relief, {lit_off} without"
    );
}

/// On Holtburg's road the depth drawn is the same with every part of the surfaces' depth on and
/// off: relief bends the light and moves where pictures are read, never the surface, so a body
/// stands where it is drawn standing.
#[test]
fn the_surfaces_depth_never_moves_the_ground() {
    let store = pyreal_dat::testing::open_store_or_fail();
    let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
    let mut e = engine();
    let mut loader = AssetLoader::default();
    load_area(
        &mut e,
        &mut loader,
        &store,
        &region,
        Area {
            center: 0xA9B4,
            radius: 1,
        },
    );
    let z = ground_height(&store, &region, 0xA9B4, 26.0, 78.0).expect("the road") + 1.7;
    let camera = Camera {
        position: Vec3::new(26.0, 78.0, z),
        pitch: -0.6,
        far: 300.0,
        ..Camera::default()
    };
    let light = SkyLight::at(&region, 0, 0.5);
    let mut depth = |surfaces: Surfaces| {
        e.renderer.surfaces = surfaces;
        e.render_to_rgba(&camera, &light, (320, 180))
            .expect("a frame");
        words(&e, e.renderer.depth_texture())
    };
    let on = depth(Surfaces::ALL);
    let off = depth(Surfaces::NONE);
    assert!(on.iter().filter(|&&d| d != 0).count() > on.len() / 2);
    assert!(on == off, "the depth moved");
}

/// A pack whose road is magenta stones in stripes eight texels wide, each standing above the dark
/// joints between them (its height in the picture's alpha), and, where `lean`, its normal leaning
/// east and west by turns.
fn road_pack(lean: bool) -> ArtPack {
    let side = 64;
    let image = |srgb: bool, f: &dyn Fn(u32) -> [u8; 4]| Image {
        width: side,
        height: side,
        srgb,
        levels: vec![Arc::new(
            (0..side * side)
                .flat_map(|i| f(i % side))
                .collect::<Vec<u8>>(),
        )],
        format: None,
    };
    ArtPack {
        grounds: vec![PackGround {
            grounds: vec![Ground::Road],
            albedo: image(true, &|x| {
                if striped(x) {
                    [220, 40, 220, 255]
                } else {
                    [70, 10, 70, 0]
                }
            }),
            normal: image(false, &|x| {
                let east = match (lean, (x / 4) % 2) {
                    (false, _) => 128,
                    (true, 0) => 240,
                    (true, _) => 16,
                };
                [east, 128, 0, 255]
            }),
            surface: image(false, &|_| [200, 255, 0, 255]),
            size: 2.0,
            normal_scale: 1.0,
            steep: false,
            fingerprint: None,
            detail: None,
            detail_size: 1.0,
            detail_strength: 1.0,
            pebbles: true,
            credit: Default::default(),
        }],
        ..Default::default()
    }
}

/// Holtburg's road laid with [`road_pack`], seen from on it at each depth mapping level, Off to
/// High, and which pixels are the road's (magenta).
fn road_frames(lean: bool) -> (Vec<Vec<u8>>, Vec<bool>) {
    let store = pyreal_dat::testing::open_store_or_fail();
    let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
    let mut e = engine();
    e.renderer.exposure = Exposure::Manual(0.3);
    e.renderer.bounce = false;
    let mut loader = AssetLoader::with_pack(pyreal_engine::pack::EnginePack::new(Arc::new(
        road_pack(lean),
    )));
    load_area(
        &mut e,
        &mut loader,
        &store,
        &region,
        Area {
            center: 0xA9B4,
            radius: 1,
        },
    );
    let z = ground_height(&store, &region, 0xA9B4, 26.0, 78.0).expect("the road") + 1.7;
    let camera = Camera {
        position: Vec3::new(26.0, 78.0, z),
        pitch: -0.6,
        far: 300.0,
        ..Camera::default()
    };
    let light = SkyLight::at(&region, 0, 0.5);
    let mut frame = |relief: u8| {
        e.renderer.surfaces = Surfaces {
            relief,
            ..Surfaces::ALL
        };
        e.render_to_rgba(&camera, &light, (320, 180))
            .expect("a frame")
    };
    frame(0);
    let frames: Vec<Vec<u8>> = (0..=RELIEF_HIGH).map(&mut frame).collect();
    let road = frames[0]
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| {
            let [r, g, b] = [p[0], p[1], p[2]].map(u32::from);
            r > 12 && 2 * r > 3 * g && 2 * b > 3 * g
        })
        .collect();
    (frames, road)
}

/// How many road pixels there are, and how many of them differ between `a` and `b`.
fn road_changed(a: &[u8], b: &[u8], road: &[bool]) -> (usize, usize) {
    let (a, b) = (a.as_chunks::<4>().0, b.as_chunks::<4>().0);
    let n = road.iter().filter(|&&r| r).count();
    let moved = (0..road.len())
        .filter(|&k| road[k] && a[k][..3] != b[k][..3])
        .count();
    (n, moved)
}

/// The road's stones bend the light by depth mapping's level: none with it off, more at each
/// level up.
#[test]
fn the_roads_bends_follow_depth_mapping() {
    let (frames, road) = road_frames(true);
    for level in 1..frames.len() {
        let (n, moved) = road_changed(&frames[level - 1], &frames[level], &road);
        assert!(n > 2000, "{n} road pixels in view");
        assert!(
            moved * 2 > n,
            "{moved} of {n} road pixels changed from level {} to {level}",
            level - 1
        );
    }
}

/// The road's height shows as relief from Medium up and not before: its raised stones hide part
/// of the sunken joints beside them, so more of it is stone.
#[test]
fn the_roads_height_shows_from_medium() {
    let (frames, road) = road_frames(false);
    let n = road.iter().filter(|&&r| r).count();
    assert!(n > 2000, "{n} road pixels in view");
    let stone = |rgba: &[u8]| {
        let red = rgba.as_chunks::<4>().0.iter().map(|p| p[0]);
        let mean = red
            .clone()
            .zip(&road)
            .filter(|(_, &r)| r)
            .map(|(v, _)| u32::from(v))
            .sum::<u32>()
            / u32::try_from(n).unwrap_or(1).max(1);
        red.zip(&road)
            .filter(|(v, &r)| r && u32::from(*v) > mean)
            .count()
    };
    let [off, low, _, high] = [0, 1, 2, 3].map(|l| stone(&frames[l]) as f32);
    assert!(
        (low - off).abs() < off * 0.005,
        "{low} stone pixels at Low, {off} with it off"
    );
    assert!(
        high > off * 1.02,
        "{high} stone pixels at High, {off} with it off"
    );
}

/// The meadow west of Holtburg, its grasses laid with [`road_pack`]'s level stones and, where
/// `cover`, under the grass pack's cover: the frame at Low and at High, and which pixels are the
/// stones' (magenta).
fn meadow_frames(cover: bool) -> ([Vec<u8>; 2], Vec<bool>) {
    let store = pyreal_dat::testing::open_store_or_fail();
    let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
    let mut pack = super::cover::grass_pack();
    let mut ground = road_pack(false).grounds.remove(0);
    ground.grounds = [1, 3, 9].map(Ground::Type).to_vec();
    pack.grounds = vec![ground];
    let mut e = engine();
    e.renderer.exposure = Exposure::Manual(0.3);
    e.renderer.bounce = false;
    e.renderer.cover_on = cover;
    let mut loader = AssetLoader::with_pack(pyreal_engine::pack::EnginePack::new(Arc::new(pack)));
    load_area(
        &mut e,
        &mut loader,
        &store,
        &region,
        Area {
            center: 0xA9B3,
            radius: 1,
        },
    );
    let z = ground_height(&store, &region, 0xA9B3, 96.0, 96.0).expect("the meadow") + 1.7;
    let camera = Camera {
        position: Vec3::new(96.0, 96.0, z),
        pitch: -0.7,
        far: 300.0,
        ..Camera::default()
    };
    let light = SkyLight::at(&region, 0, 0.5);
    let mut frame = |relief: u8| {
        e.renderer.surfaces = Surfaces {
            relief,
            ..Surfaces::ALL
        };
        e.render_to_rgba(&camera, &light, (320, 180))
            .expect("a frame")
    };
    frame(1);
    let frames = [frame(1), frame(RELIEF_HIGH)];
    let stones = frames[0]
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| {
            let [r, g, b] = [p[0], p[1], p[2]].map(u32::from);
            r > 12 && 2 * r > 3 * g && 2 * b > 3 * g
        })
        .collect();
    (frames, stones)
}

/// How many of the `ground` pixels are raised stone: redder than their mean.
fn raised(rgba: &[u8], ground: &[bool]) -> usize {
    let red = || {
        rgba.as_chunks::<4>()
            .0
            .iter()
            .zip(ground)
            .filter(|(_, &g)| g)
            .map(|(p, _)| u32::from(p[0]))
    };
    let n = u32::try_from(red().count()).unwrap_or(1).max(1);
    let mean = red().sum::<u32>() / n;
    red().filter(|&v| v > mean).count()
}

/// Ground the drawn cover grows on takes no depth from its height, the plants hiding it: its
/// stones show no more at High than at Low. With the cover off, the same ground does.
#[test]
fn covered_ground_takes_no_depth() {
    let ([low, high], ground) = meadow_frames(true);
    let n = ground.iter().filter(|&&g| g).count();
    assert!(n > 2000, "{n} ground pixels in view under the cover");
    let (low, high) = (raised(&low, &ground) as f32, raised(&high, &ground) as f32);
    assert!(
        (high - low).abs() < low * 0.005,
        "{high} stone pixels at High under the cover, {low} at Low"
    );
    let ([low, high], ground) = meadow_frames(false);
    let (low, high) = (raised(&low, &ground) as f32, raised(&high, &ground) as f32);
    assert!(
        high > low * 1.02,
        "{high} stone pixels at High with no cover, {low} at Low"
    );
}

/// Holtburg's road with no pack: its relief is worked out from its own picture, its normal and
/// height the picture's companions, and depth mapping changes how it draws.
#[test]
fn the_retail_road_takes_its_relief_from_its_own_picture() {
    let store = pyreal_dat::testing::open_store_or_fail();
    let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
    let mut e = engine();
    e.renderer.exposure = Exposure::Manual(0.3);
    e.renderer.bounce = false;
    let mut loader = AssetLoader::default();
    load_area(
        &mut e,
        &mut loader,
        &store,
        &region,
        Area {
            center: 0xA9B4,
            radius: 1,
        },
    );
    let tm = region
        .land_surf
        .tex_merge
        .as_ref()
        .expect("the land's pictures");
    let id = get_terrain_tex(tm, ROAD_TERRAIN_TYPE)
        .expect("the road's picture")
        .tex_gid;
    // Under Classic Ground Coloring (the default) the road is laid in its tint.
    let tint = ground_tint::tint_for(ground_tint::coloring(), ROAD_TERRAIN_TYPE);
    let key = match tint {
        Some(_) => TextureKey::ClassicGround {
            id,
            terrain_type: ROAD_TERRAIN_TYPE,
        },
        None => TextureKey::Dat {
            id,
            clip_map: false,
            swap: None,
        },
    };
    let slot = loader.texture(&mut e, &store, &key).expect("its slot");
    let c = e.materials.companions(slot).expect("its companions");
    assert!(c[0] != NO_TEXTURE && c[1] != NO_TEXTURE, "{c:?}");
    let z = ground_height(&store, &region, 0xA9B4, 26.0, 78.0).expect("the road") + 1.7;
    let camera = Camera {
        position: Vec3::new(26.0, 78.0, z),
        pitch: -0.6,
        far: 300.0,
        ..Camera::default()
    };
    let light = SkyLight::at(&region, 0, 0.5);
    let mut frame = |relief: u8| {
        e.renderer.surfaces = Surfaces {
            relief,
            ..Surfaces::ALL
        };
        e.render_to_rgba(&camera, &light, (320, 180))
            .expect("a frame")
    };
    frame(0);
    let off = frame(0);
    let high = frame(RELIEF_HIGH);
    let (off, high) = (off.as_chunks::<4>().0, high.as_chunks::<4>().0);
    let moved = off
        .iter()
        .zip(high)
        .filter(|(a, b)| a[..3] != b[..3])
        .count();
    assert!(
        moved * 10 > off.len(),
        "{moved} of {} pixels changed with depth mapping",
        off.len()
    );
}

/// A half float's value.
fn half(bits: u16) -> f32 {
    let sign = if bits & 0x8000 != 0 { -1.0 } else { 1.0 };
    let exp = i32::from((bits >> 10) & 0x1F);
    let frac = f32::from(bits & 0x3FF);
    sign * match exp {
        0 => frac * 2f32.powi(-24),
        31 => f32::INFINITY,
        _ => (1.0 + frac / 1024.0) * 2f32.powi(exp - 15),
    }
}

/// An octahedral normal's height.
fn oct_up(x: f32, y: f32) -> f32 {
    let z = 1.0 - x.abs() - y.abs();
    let (x, y) = if z < 0.0 {
        ((1.0 - y.abs()) * x.signum(), (1.0 - x.abs()) * y.signum())
    } else {
        (x, y)
    };
    z / (x * x + y * y + z * z).sqrt()
}

/// The frame at `block`'s `x, y` (the eye two metres over the ground, looking toward compass
/// `heading` and `pitch` up) with the slope's projection off and on, and each pixel's normal's
/// height.
fn slope_frames(
    block: u16,
    x: f32,
    y: f32,
    heading: f32,
    pitch: f32,
) -> (Vec<u8>, Vec<u8>, Vec<f32>) {
    let store = pyreal_dat::testing::open_store_or_fail();
    let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
    let mut e = engine();
    e.renderer.exposure = Exposure::Manual(0.3);
    e.renderer.bounce = false;
    // The occlusion gathers over the frames, so no two frames would match.
    e.renderer.ambient_occlusion = false;
    let mut loader = AssetLoader::default();
    load_area(
        &mut e,
        &mut loader,
        &store,
        &region,
        Area {
            center: block,
            radius: 1,
        },
    );
    let z = ground_height(&store, &region, block, x, y).expect("the ground") + 2.0;
    let camera = Camera {
        position: Vec3::new(x, y, z),
        yaw: -heading.to_radians(),
        pitch: pitch.to_radians(),
        far: 300.0,
        ..Camera::default()
    };
    let light = SkyLight::at(&region, 0, 0.5);
    let mut frame = |surfaces: Surfaces| {
        e.renderer.surfaces = surfaces;
        e.render_to_rgba(&camera, &light, (320, 180))
            .expect("a frame")
    };
    frame(Surfaces::NONE);
    let off = frame(Surfaces::NONE);
    let on = frame(Surfaces {
        triplanar: true,
        ..Surfaces::NONE
    });
    let up = words(&e, e.renderer.normal_texture())
        .iter()
        .map(|n| oct_up(half((n & 0xFFFF) as u16), half((n >> 16) as u16)))
        .collect();
    (on, off, up)
}

/// How many pixels whose normal's height `keep` takes there are, and how many of them changed.
fn changed(on: &[u8], off: &[u8], up: &[f32], keep: impl Fn(f32) -> bool) -> (usize, usize) {
    let mut n = (0, 0);
    for (k, &u) in up.iter().enumerate() {
        if keep(u) {
            n.0 += 1;
            n.1 += usize::from(on[k * 4..k * 4 + 3] != off[k * 4..k * 4 + 3]);
        }
    }
    n
}

/// Under the cliff at 0xBBBE the ground's pictures stand up along the slope: the steep ground
/// changes. On Holtburg's gentle ground (the stored normal is the smoothed one, so a margin keeps
/// each triangle's own facing on its side of the threshold) nothing does.
#[test]
fn steep_ground_alone_is_stood_up() {
    let (on, off, up) = slope_frames(0xBBBE, 128.0, 60.0, 90.0, 6.0);
    let (steep, moved) = changed(&on, &off, &up, |u| u < TRIPLANAR_WHOLE - 0.15);
    assert!(steep > 1000, "{steep} steep pixels");
    assert!(
        moved * 10 > steep * 8,
        "{moved} of {steep} steep pixels changed"
    );
    let (on, off, up) = slope_frames(0xA9B4, 26.0, 78.0, 0.0, -20.0);
    let (gentle, moved) = changed(&on, &off, &up, |u| u > TRIPLANAR_FROM + 0.17);
    assert!(gentle > 10_000, "{gentle} gentle pixels");
    assert_eq!(moved, 0, "{moved} of {gentle} gentle pixels changed");
}

/// Past about 50 m the distant ground keeps texture the pictures lose to their mean: from a
/// hillside over Holtburg's river (the developer's report, 0xA8B3), neighbouring pixels on the far
/// hills differ more with the distant ground on, and the ground at the eye's feet is as it was.
#[test]
fn the_distant_ground_keeps_its_texture_and_the_near_ground_is_unchanged() {
    let store = pyreal_dat::testing::open_store_or_fail();
    let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
    let mut e = engine();
    e.renderer.exposure = Exposure::Manual(1.0);
    let mut loader = AssetLoader::default();
    let area = Area {
        center: 0xA8B3,
        radius: 1,
    };
    load_area(&mut e, &mut loader, &store, &region, area);
    load_far(
        &mut e,
        &mut loader,
        &store,
        &region,
        area,
        6,
        672.0,
        false,
        pyreal_engine::landmarks::Rule::Off,
    );
    let camera = Camera {
        position: Vec3::new(193.7, 164.9, 95.3),
        yaw: -5.97,
        pitch: -0.13,
        fov_y: 60.7f32.to_radians(),
        far: 6.5 * 192.0,
        ..Camera::default()
    };
    let light = SkyLight::at(&region, 0, 0.33);
    let size = (320u32, 200u32);
    let mut frame = |distant: bool| {
        e.renderer.surfaces = Surfaces {
            distant,
            ..Surfaces::ALL
        };
        e.render_to_rgba(&camera, &light, size).expect("a frame")
    };
    frame(true);
    let (on, off) = (frame(true), frame(false));
    let (w, h) = (size.0 as usize, size.1 as usize);
    let luma = |f: &[u8], x: usize, y: usize| {
        let p = &f[(y * w + x) * 4..];
        0.2126 * f32::from(p[0]) + 0.7152 * f32::from(p[1]) + 0.0722 * f32::from(p[2])
    };
    // The far hills: the right half, between a third and a half of the way down.
    let contrast = |f: &[u8]| {
        let mut sum = 0.0;
        let mut n = 0.0;
        for y in h / 3..h / 2 {
            for x in w / 2..w - 1 {
                sum += (luma(f, x, y) - luma(f, x + 1, y)).abs();
                n += 1.0;
            }
        }
        sum / n
    };
    let (c_on, c_off) = (contrast(&on), contrast(&off));
    assert!(
        c_on > c_off * 1.15,
        "the far hills' texture: {c_on:.2} on, {c_off:.2} off"
    );
    // The ground a few metres off, along the bottom rows.
    let mut near = 0.0;
    let mut n = 0.0;
    for y in h - 8..h {
        for x in 0..w {
            near += (luma(&on, x, y) - luma(&off, x, y)).abs();
            n += 1.0;
        }
    }
    assert!(
        near / n < 0.5,
        "the near ground moved by {:.2} on average",
        near / n
    );
}

/// Two stone walls round an outside corner at the origin, seen from straight before it: the frame
/// and its depths, its corners `corners` millimetres round. `shades`: each wall's own; `laid`:
/// whether each corner knows the other wall's picture.
#[cfg(feature = "natural-edges")]
fn corner_frame(corners: u16, sun: Vec3, shades: [f32; 2], laid: bool) -> (Vec<u8>, Vec<f32>) {
    use pyreal_engine::asset::corners;
    let mut e = engine();
    e.renderer.exposure = Exposure::Manual(0.3);
    e.renderer.bounce = false;
    e.renderer.ambient_occlusion = false;
    let white = e
        .materials
        .add_texture(&e.gpu, &TexturePixels::solid([255; 4]))
        .expect("a slot");
    let materials = shades.map(|s| {
        e.materials
            .add_material(MaterialRecord {
                base_color: [s, s, s, 1.0],
                textures: [white, NO_TEXTURE, white, NO_TEXTURE, NO_TEXTURE, NO_TEXTURE],
                flags: flags::HAS_BASE | flags::HAS_HEIGHT | flags::PACKED_SURFACE,
                roughness: 0.8,
                alpha_cutoff: 0.5,
                ..Default::default()
            })
            .expect("a record")
    });
    let mut mesh = MeshData::default();
    let up = Vec3::Z * 4.0;
    for (k, (a, b)) in [(Vec3::X * -2.0, Vec3::ZERO), (Vec3::ZERO, Vec3::Y * 2.0)]
        .into_iter()
        .enumerate()
    {
        let first = u32::try_from(mesh.vertices.len()).expect("few");
        let normal = (b - a).cross(up).normalize().to_array();
        for (p, uv) in [
            (a, [0.0, 2.0]),
            (b, [1.0, 2.0]),
            (b + up, [1.0, 0.0]),
            (a + up, [0.0, 0.0]),
        ] {
            mesh.vertices.push(Vertex {
                position: p.to_array(),
                normal,
                uv,
                extra: [0, 0],
            });
        }
        mesh.indices
            .extend([0, 1, 2, 0, 2, 3].map(|i: u32| first + i));
        mesh.submeshes.push(SubMesh {
            surface_index: u16::try_from(k).expect("few"),
            surface: Some(DataId(u32::try_from(k).expect("few"))),
            sides: Sides::One,
            first_index: u32::try_from(6 * k).expect("few"),
            index_count: 6,
        });
    }
    let edges = corners::edges(&mesh, &|_| true, &[]);
    assert_eq!(edges.len(), 2);
    let pictures = corners::round(&mut mesh, &|_| true, &edges);
    if laid {
        corners::lay(&mut mesh, &pictures, |s| {
            materials.get(s.0 as usize).copied()
        });
    }
    mesh.fit_bounds();
    let id = e
        .scene
        .add_mesh(&e.gpu, &mesh, |k| {
            Some((materials[k], PipelineKind::Opaque))
        })
        .expect("the walls");
    e.scene
        .add_instance(Instance::at(id, Affine3A::IDENTITY, 1, 0))
        .expect("their instance");
    let camera = Camera {
        position: Vec3::new(1.2, -1.2, 1.5),
        yaw: std::f32::consts::FRAC_PI_4,
        far: 50.0,
        ..Camera::default()
    };
    let light = SkyLight {
        sun_dir: sun.normalize(),
        ..SkyLight::default()
    };
    e.renderer.surfaces = Surfaces {
        corners,
        ..Surfaces::ALL
    };
    let mut frame = Vec::new();
    for _ in 0..2 {
        frame = e
            .render_to_rgba(&camera, &light, (513, 385))
            .expect("a frame");
    }
    let depths = words(&e, e.renderer.depth_texture())
        .into_iter()
        .map(f32::from_bits)
        .collect();
    (frame, depths)
}

/// A rounded corner's arc is as far off as it looks, and nothing comes nearer.
#[cfg(feature = "natural-edges")]
#[test]
fn a_rounded_corner_writes_its_arcs_own_depth() {
    let sun = Vec3::new(1.0, -1.0, 1.0);
    let ((_, square), (_, round)) = (
        corner_frame(0, sun, [0.5; 2], true),
        corner_frame(100, sun, [0.5; 2], true),
    );
    let middle = 192 * 513 + 256;
    let gone = square[middle] / round[middle] - 1.0;
    // The corner's cut, 100 mm by the root of two less one, over the 1.7 m to it.
    let want = 0.1 * (2f32.sqrt() - 1.0) / (1.2 * 2f32.sqrt());
    assert!((gone / want - 1.0).abs() < 0.15, "{gone} for {want}");
    for (s, r) in square.iter().zip(&round) {
        assert!(*r <= *s * 1.0001, "{r} is nearer than {s}");
    }
    let whole = 192 * 513 + 150;
    assert!(square[whole] > 0.0, "the wall is there");
    assert!(
        (square[whole] / round[whole] - 1.0).abs() < 1e-3,
        "the flat"
    );
}

/// The flat faces that stand before the arc throw no shadow on it.
#[cfg(feature = "natural-edges")]
#[test]
fn a_rounded_corner_is_not_in_its_own_flat_faces_shadow() {
    let (frame, _) = corner_frame(100, Vec3::new(1.0, -1.0, 0.6), [0.5; 2], true);
    let row = |x: usize| u32::from(frame[(192 * 513 + x) * 4 + 1]);
    let flat = row(150).min(row(362));
    for x in 236..=276 {
        assert!(row(x) + 4 >= flat, "{} at {x}, {flat} beside it", row(x));
    }
}

/// Two walls' pictures run into each other round their corner, with no line down its middle.
#[cfg(feature = "natural-edges")]
#[test]
fn a_rounded_corner_blends_its_walls_pictures() {
    let steepest = |laid| {
        let (frame, _) = corner_frame(100, Vec3::new(1.0, -1.0, 0.6), [0.7, 0.1], laid);
        let row = |x: usize| i32::from(frame[(192 * 513 + x) * 4 + 1]);
        let step = (200..312).map(|x| (row(x) - row(x + 1)).abs()).max();
        (step.expect("pixels"), (row(150) - row(362)).abs())
    };
    let ((line, _), (blended, whole)) = (steepest(false), steepest(true));
    assert!(whole > 40, "the walls differ by {whole}");
    assert!(line * 2 > whole, "{line} of {whole} at once unlaid");
    assert!(blended * 5 < whole, "{blended} of {whole} at once");
}
