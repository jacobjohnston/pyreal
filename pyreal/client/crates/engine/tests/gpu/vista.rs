//! A room seen through a pane: what stands in it keeps its own place as the eye moves, and the
//! pane shows its own flat picture where a pack names no room.

use std::sync::Arc;

use glam::{Affine3A, Vec3};
use pyreal_art_pack::vista::{Cover, Room, Solid, Tile, Vista};
use pyreal_art_pack::{ArtPack, Image, PackLod, PackMaterial, PackModel, PackVista};
use pyreal_engine::renderer::Exposure;
use pyreal_engine::world::AssetLoader;
use pyreal_engine::{Camera, SkyLight};
use pyreal_primitives::DataId;

use super::engine;
use super::glow_map::square;

/// The pane, a metre square facing south from the origin, seen from 1.5 m off and `x` along it:
/// a red room with a green block two metres in behind its middle, or its own blue picture.
fn seen(x: f32, vista: bool) -> Vec<[u8; 4]> {
    let red = Cover {
        tile: 0,
        tint: [1.0, 0.0, 0.0],
    };
    let room = Vista {
        pane: [-0.5, 0.0, 1.0, 1.0],
        tiles: vec![Tile {
            rect: [0.0, 0.0, 1.0, 1.0],
            size: [1.0, 1.0],
        }],
        room: Room {
            width: 6.0,
            depth: 4.0,
            floor: -2.0,
            eaves: 3.0,
            ceiling: 3.0,
            ridge: 6.0,
            walls: red,
            ground: red,
        },
        solids: vec![Solid {
            at: [0.0, -2.0, 2.1],
            size: [0.4, 5.0, 0.2],
            taper: 1.0,
            turn: 0.0,
            cover: Cover {
                tile: 0,
                tint: [0.0, 1.0, 0.0],
            },
            crystal: false,
        }],
        lights: Vec::new(),
        ambient: [1.0; 3],
        brightness: 1.0,
    };
    let picture = |colour: [u8; 4]| Image {
        width: 4,
        height: 4,
        srgb: false,
        levels: vec![Arc::new(colour.repeat(16))],
        format: None,
    };
    let material = PackMaterial {
        base_color: [1.0; 4],
        base_color_image: Some(0),
        normal_image: None,
        normal_scale: 1.0,
        metal_rough_image: None,
        metallic: 0.0,
        roughness: 1.0,
        occlusion_image: None,
        occlusion_strength: 1.0,
        alpha_cutoff: None,
        double_sided: false,
        emissive: 1.0,
        emissive_image: None,
        brew: None,
        blink: None,
        scroll: None,
        pool: false,
        retail: None,
        height_image: None,
        coverage: false,
        mirror: None,
        vista: vista.then_some(PackVista {
            scene: 0,
            picture: Some(1),
            normal: None,
        }),
    };
    let id = DataId(0x0200_FFF2);
    let pack = ArtPack {
        models: vec![PackModel {
            id,
            foliage: false,
            wind: 0.0,
            trunk: false,
            far: true,
            lods: vec![PackLod {
                distance: f32::INFINITY,
                primitives: vec![square(0.0, material)],
                views: None,
                shadows_only: false,
            }],
            bounds: ([0.5, 0.0, 0.5], 1.0),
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
        images: vec![picture([0, 0, 255, 255]), picture([255; 4])].into(),
        vistas: vec![room],
        ..Default::default()
    };
    let store = pyreal_dat::testing::open_store_or_fail();
    let mut e = engine();
    e.renderer.exposure = Exposure::Manual(0.3);
    e.renderer.bounce = false;
    e.renderer.ambient_occlusion = false;
    e.renderer.bloom = 0.0;
    let mut loader = AssetLoader::with_pack(pyreal_engine::pack::EnginePack::new(Arc::new(pack)));
    assert_eq!(
        loader.place_object(&mut e, &store, id, Affine3A::IDENTITY, false),
        1
    );
    let camera = Camera {
        position: Vec3::new(0.5 + x, -1.5, 0.5),
        far: 50.0,
        ..Camera::default()
    };
    let light = SkyLight::default();
    let _ = e.render_to_rgba(&camera, &light, (256, 192));
    let frame = e
        .render_to_rgba(&camera, &light, (256, 192))
        .expect("a frame");
    frame.as_chunks::<4>().0.to_vec()
}

/// Where the middle of the pixels `f` picks lies along the frame, and how many there are.
fn middle(frame: &[[u8; 4]], f: impl Fn([i32; 3]) -> bool) -> (f32, usize) {
    let picked: Vec<usize> = frame
        .iter()
        .enumerate()
        .filter(|(_, p)| f([p[0], p[1], p[2]].map(i32::from)))
        .map(|(i, _)| i % 256)
        .collect();
    #[allow(clippy::cast_precision_loss)]
    let at = picked.iter().sum::<usize>() as f32 / picked.len().max(1) as f32;
    (at, picked.len())
}

fn red([r, g, b]: [i32; 3]) -> bool {
    r > g + 40 && r > b + 40
}

fn green([r, g, b]: [i32; 3]) -> bool {
    g > r + 40 && g > b + 40
}

#[test]
fn a_block_in_a_vista_stands_behind_its_pane() {
    // From the middle the block is in the middle of the pane; from the side it is over toward the
    // eye's own side of it, as a thing two metres in behind it is and one painted on it is not.
    for (x, toward) in [(0.0, 0.0), (0.5, 1.0), (-0.5, -1.0)] {
        let frame = seen(x, true);
        let (block, n) = middle(&frame, green);
        let (pane, whole) = middle(&frame, |p| red(p) || green(p));
        assert!(n > 100 && whole > 3 * n, "{n} green of {whole} at {x}");
        // The pane is `across` pixels broad, and the block 0.29 m along it.
        #[allow(clippy::cast_precision_loss)]
        let across = (whole as f32).sqrt();
        let along = (block - pane) / across;
        assert!((along - 0.29 * toward).abs() < 0.05, "{along} at {x}");
    }
}

#[test]
fn a_pane_without_its_room_shows_its_own_picture() {
    let frame = seen(0.0, false);
    assert_eq!(middle(&frame, |p| red(p) || green(p)).1, 0);
    let frame = seen(0.0, true);
    // The middle of the frame is the pane's, and none of its flat picture shows there.
    assert!(!(frame[96 * 256 + 128][2] > frame[96 * 256 + 128][1]));
}
