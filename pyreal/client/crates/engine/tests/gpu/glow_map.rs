//! A glow map: a material glows past its lit picture only where its map is white, and draws as
//! the same material without the map where it is black. A pack model's `emissiveTexture` is one.

use glam::{Affine3A, Vec3};
use pyreal_engine::asset::material::{flags, MaterialRecord, NO_TEXTURE, VIEWS_GLOW_MAP};
use pyreal_engine::asset::mesh::{MeshData, Sides, SubMesh, Vertex};
use pyreal_engine::asset::texture::{PixelLayout, TexturePixels};
use pyreal_engine::renderer::Exposure;
use pyreal_engine::scene::{Instance, PipelineKind};
use pyreal_engine::{Camera, SkyLight};

use super::engine;

/// A picture 64 texels square, each column's RGBA from `f(x)`.
fn columns(f: impl Fn(u32) -> [u8; 4]) -> TexturePixels {
    let mut texels = Vec::with_capacity(64 * 64 * 4);
    for _ in 0..64 {
        for x in 0..64 {
            texels.extend(f(x));
        }
    }
    TexturePixels {
        width: 64,
        height: 64,
        layout: PixelLayout::Rgba8 { srgb: false },
        levels: vec![texels],
    }
}

/// White in stripes eight texels wide, black between.
fn striped(x: u32) -> bool {
    (x / 8).is_multiple_of(2)
}

/// A wall four metres square facing the eye, its picture twice across it, drawn with `material`:
/// the frame seen head on, and which pixels are the wall's.
fn wall_frame(material: impl Fn(&mut pyreal_engine::Engine) -> MaterialRecord) -> Vec<u8> {
    let mut e = engine();
    e.renderer.exposure = Exposure::Manual(0.3);
    e.renderer.bounce = false;
    e.renderer.ambient_occlusion = false;
    // The bloom would spread a stripe's glow over its neighbours.
    e.renderer.bloom = 0.0;
    let record = material(&mut e);
    let material = e.materials.add_material(record).expect("a record");
    let mut mesh = MeshData::default();
    for (x, z) in [(-2.0, 0.0), (2.0, 0.0), (2.0, 4.0), (-2.0, 4.0)] {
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
    let id = e
        .scene
        .add_mesh(&e.gpu, &mesh, |_| Some((material, PipelineKind::Opaque)))
        .expect("the wall");
    e.scene
        .add_instance(Instance::at(id, Affine3A::IDENTITY, 1, 0))
        .expect("its instance");
    let camera = Camera {
        position: Vec3::new(0.0, -3.0, 2.0),
        far: 50.0,
        ..Camera::default()
    };
    let light = SkyLight::default();
    // The first frame has nothing of a last frame's to go on.
    let _ = e.render_to_rgba(&camera, &light, (256, 192));
    e.render_to_rgba(&camera, &light, (256, 192))
        .expect("a frame")
}

/// A dull red wall's record: its picture in slot 0, `glow` in the metal map's slot if any.
fn red_wall(e: &mut pyreal_engine::Engine, picture: [u8; 4], glow: Option<u32>) -> MaterialRecord {
    let base = e
        .materials
        .add_texture(&e.gpu, &columns(|_| picture))
        .expect("a slot");
    let map = glow.map(|_| {
        let stripes = columns(|x| {
            if striped(x) {
                [255, 0, 0, 255]
            } else {
                [0, 0, 0, 255]
            }
        });
        e.materials.add_texture(&e.gpu, &stripes).expect("a slot")
    });
    MaterialRecord {
        base_color: [1.0; 4],
        // A full texel's glow; none without the map.
        emissive: [if map.is_some() { 1.0 } else { 0.0 }, 0.0, 0.0, 1.0],
        textures: [
            base,
            NO_TEXTURE,
            NO_TEXTURE,
            NO_TEXTURE,
            NO_TEXTURE,
            map.unwrap_or(NO_TEXTURE),
        ],
        flags: flags::HAS_BASE,
        roughness: 0.8,
        alpha_cutoff: 0.5,
        pad: if map.is_some() { VIEWS_GLOW_MAP } else { 0 },
        ..Default::default()
    }
}

/// Where the map is black the wall is drawn exactly as without it; where it is white the wall's
/// red glows far brighter than its lit picture.
#[test]
fn a_glow_mapped_material_glows_only_where_its_map_says() {
    let red = [150, 30, 30, 255];
    let glowing = wall_frame(|e| red_wall(e, red, Some(0)));
    let plain = wall_frame(|e| red_wall(e, red, None));
    // The stripes themselves as the picture, to tell which pixels are which.
    let marks = wall_frame(|e| {
        let mut r = red_wall(e, red, None);
        let stripes = columns(|x| if striped(x) { [255; 4] } else { [0, 0, 0, 255] });
        r.textures[0] = e.materials.add_texture(&e.gpu, &stripes).expect("a slot");
        r
    });
    let px = |f: &[u8]| f.as_chunks::<4>().0.to_vec();
    let (glowing, plain, marks) = (px(&glowing), px(&plain), px(&marks));
    let (mut white, mut black, mut brighter) = (0, 0, 0);
    for ((g, p), m) in glowing.iter().zip(&plain).zip(&marks) {
        // The sky round the wall is blue.
        if p[0] <= p[2] {
            continue;
        }
        // Lit white reads about 100; a pixel the stripes' edge crosses is neither.
        if m[1] > 80 {
            white += 1;
            if i32::from(g[0]) > i32::from(p[0]) + 40 && g[0] > 200 {
                brighter += 1;
            }
        } else if m[1] == 0 {
            black += 1;
            assert_eq!(g, p, "a black texel of the map changed the wall");
        }
    }
    assert!(
        white > 2000 && black > 2000,
        "{white} white, {black} black pixels"
    );
    assert!(
        brighter * 10 > white * 9,
        "{brighter} of {white} white pixels glow"
    );
}

/// A pack model's part `k`, a square a metre across facing south, made of `material`.
pub fn square(k: f32, material: pyreal_art_pack::PackMaterial) -> pyreal_art_pack::PackPrimitive {
    let mut vertices = Vec::new();
    for (x, z) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
        vertices.extend([
            k + x,
            0.0,
            z,
            0.0,
            -1.0,
            0.0,
            1.0,
            0.0,
            0.0,
            1.0,
            x,
            1.0 - z,
            1.0,
            1.0,
            1.0,
            1.0,
        ]);
    }
    pyreal_art_pack::PackPrimitive {
        vertices: vertices.into(),
        indices: vec![0, 1, 2, 0, 2, 3].into(),
        material,
        piece: None,
    }
}

/// A pack model's material whose `emissiveTexture` names where it glows lays it as a glow map:
/// its record carries the picture and the glow-map bit, its `emissiveFactor` a full texel's glow,
/// and is not luminous over the whole of it. One without the picture glows whole as before, and
/// one whose factor is none glows nowhere.
#[test]
fn a_pack_models_emissive_texture_is_its_glow_map() {
    use pyreal_art_pack::{ArtPack, Image, PackLod, PackMaterial, PackModel};
    use pyreal_engine::world::AssetLoader;
    use pyreal_primitives::DataId;
    use std::sync::Arc;

    let store = pyreal_dat::testing::open_store_or_fail();
    let plain = PackMaterial {
        base_color: [1.0; 4],
        base_color_image: None,
        normal_image: None,
        normal_scale: 1.0,
        metal_rough_image: None,
        metallic: 0.0,
        roughness: 0.8,
        occlusion_image: None,
        occlusion_strength: 1.0,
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
    // Told apart by their red.
    let made = |red: f32, emissive: f32, map: bool| PackMaterial {
        base_color: [red, 1.0, 1.0, 1.0],
        emissive,
        emissive_image: map.then_some(0),
        ..plain
    };
    let chest = DataId(0x0200_FFF1);
    let pack = ArtPack {
        models: vec![PackModel {
            id: chest,
            foliage: false,
            wind: 0.0,
            trunk: true,
            far: true,
            lods: vec![PackLod {
                distance: f32::INFINITY,
                primitives: vec![
                    square(0.0, made(0.1, 0.5, true)),
                    square(1.0, made(0.2, 0.5, false)),
                    square(2.0, made(0.3, 0.0, true)),
                ],
                views: None,
                shadows_only: false,
            }],
            bounds: ([1.5, 0.0, 0.5], 2.0),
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
        images: vec![Image {
            width: 4,
            height: 4,
            srgb: false,
            levels: vec![Arc::new(vec![255; 64])],
            format: None,
        }]
        .into(),
        ..Default::default()
    };
    let mut e = engine();
    let mut loader = AssetLoader::with_pack(pyreal_engine::pack::EnginePack::new(Arc::new(pack)));
    let placed = loader.place_object(&mut e, &store, chest, glam::Affine3A::IDENTITY, false);
    assert_eq!(placed, 1);
    let record = |red: f32| {
        (0..4096)
            .filter_map(|i| e.materials.material(i))
            .find(|m| (m.base_color[0] - red).abs() < 1e-6)
            .copied()
            .expect("its record")
    };
    let mapped = record(0.1);
    assert_ne!(mapped.pad & VIEWS_GLOW_MAP, 0);
    assert_ne!(mapped.textures[5], NO_TEXTURE);
    assert_eq!(mapped.emissive[0], 0.5);
    assert_eq!(mapped.flags & flags::LUMINOUS, 0);
    let whole = record(0.2);
    assert_eq!(
        (whole.pad & VIEWS_GLOW_MAP, whole.textures[5]),
        (0, NO_TEXTURE)
    );
    assert_eq!(whole.emissive[0], 0.5);
    assert_ne!(whole.flags & flags::LUMINOUS, 0);
    let dark = record(0.3);
    assert_eq!(
        (dark.pad & VIEWS_GLOW_MAP, dark.textures[5]),
        (0, NO_TEXTURE)
    );
    assert_eq!((dark.emissive[0], dark.flags & flags::LUMINOUS), (0.0, 0));
}
