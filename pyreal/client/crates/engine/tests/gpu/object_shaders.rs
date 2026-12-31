//! Every object draws alike by the shader it is sorted to and by the whole one: a wall of tiles,
//! each with a flag, kind, views bit or polygon mark of its own or several at once.

use glam::{Affine3A, Vec3};
use pyreal_engine::asset::material::{flags, MaterialRecord, SurfaceKind, NO_TEXTURE, VIEWS_VOID};
use pyreal_engine::asset::mesh::{self, MeshData, Sides, SubMesh, Vertex};
use pyreal_engine::asset::texture::{PixelLayout, TexturePixels};
use pyreal_engine::object_shaders::{marks, needs, Effect, Effects, ObjectShader, FLAGS, VIEWS};
use pyreal_engine::renderer::Exposure;
use pyreal_engine::scene::{Instance, PipelineKind};
use pyreal_engine::{ground_blend, pack, Camera, Engine, SkyLight};

use super::engine;

/// Tiles to a row, a tile's pixels and the picture's sides.
const ACROSS: usize = 12;
const TILE: usize = 40;
const SIDE: usize = ACROSS * TILE;

/// One tile: its material and its polygons' marks.
#[derive(Clone, Copy, Debug)]
struct Tile {
    material: MaterialRecord,
    word: u32,
}

/// A picture of bands and spots, none of its four channels the same.
fn picture() -> TexturePixels {
    let mut texels = Vec::with_capacity(64 * 64 * 4);
    for y in 0..64u32 {
        for x in 0..64u32 {
            let spot = (x % 16) * (y % 16);
            let k = |v: u32| u8::try_from(v.min(255)).unwrap_or(255);
            texels.extend([k(60 + spot), k(255 - 3 * x), k(90 + 2 * y), k(130 + spot)]);
        }
    }
    TexturePixels {
        width: 64,
        height: 64,
        layout: PixelLayout::Rgba8 { srgb: false },
        levels: vec![texels],
    }
}

/// The tiles, their pictures in slot `slot`.
fn tiles(slot: u32) -> Vec<Tile> {
    let plain = MaterialRecord {
        base_color: [1.0; 4],
        emissive: [0.4, 0.7, 0.3, 0.6],
        textures: [slot; 6],
        flags: flags::HAS_BASE | flags::HAS_NORMAL,
        roughness: 0.5,
        alpha_cutoff: 0.5,
        ..Default::default()
    };
    let record = |bits: u32, kind: SurfaceKind, views: u32| {
        let mut m = MaterialRecord {
            flags: plain.flags | bits,
            kind: kind.index(),
            pad: views,
            ..plain
        };
        // The words a face and a far picture hold in place of marks.
        if bits & flags::FACE != 0 {
            m.pad = slot | (slot << 16);
        } else if bits & flags::IMPOSTOR != 0 {
            m.pad = 4 | (2 << 8);
        } else if views & VIEWS_VOID != 0 {
            m.textures[5] = 0xFF80_4000;
        }
        m
    };
    let still = |material| Tile { material, word: 0 };
    let mut out = vec![still(plain)];
    out.extend(FLAGS.map(|f| still(record(f.0, SurfaceKind::Plain, 0))));
    out.extend(VIEWS.map(|v| still(record(0, SurfaceKind::Plain, v.0))));
    out.extend(SurfaceKind::ALL.map(|k| still(record(0, k, 0))));
    let share = 140 << 8;
    let words = [
        pack::COVERAGE | share,
        ground_blend::COPY | share,
        ground_blend::COPY | ground_blend::FLIP | share,
        mesh::WEAR_DUNGEON,
        mesh::WEAR_INSIDE,
        mesh::WEAR_OUTSIDE,
    ];
    out.extend(words.map(|word| Tile {
        material: plain,
        word,
    }));
    // Several at once, by a fixed run of numbers. A void's slot is no picture, so it keeps alone.
    let mut n = 1u32;
    let mut next = |most: usize| {
        n = n.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (n >> 8) as usize % most
    };
    while out.len() < ACROSS * ACROSS {
        let bits = FLAGS[next(32)].0 | FLAGS[next(32)].0 | FLAGS[next(32)].0;
        let views = VIEWS[next(6)].0 & !VIEWS_VOID;
        out.push(Tile {
            material: record(bits, SurfaceKind::ALL[next(15)], views),
            word: words[next(6)] | (u32::from(next(2) == 0) * mesh::WEAR_INSIDE),
        });
    }
    out
}

/// The wall of tiles, a metre each, drawn by `only` or as sorted.
fn frame(only: Option<ObjectShader>) -> (Vec<u8>, Vec<Tile>) {
    let mut e: Engine = engine();
    e.renderer.only_object_shader = only;
    e.renderer.exposure = Exposure::Manual(0.3);
    e.renderer.bounce = false;
    e.renderer.ambient_occlusion = false;
    e.renderer.bloom = 0.0;
    let slot = e.materials.add_texture(&e.gpu, &picture()).expect("a slot");
    assert_ne!(slot, NO_TEXTURE);
    // Wear Patterns on, its stains cut from the same picture.
    e.renderer.weathering = [(slot | (slot << 16), 0.8, 1.0, 0); 4];
    let tiles = tiles(slot);
    for (k, t) in tiles.iter().enumerate() {
        let material = e.materials.add_material(t.material).expect("a record");
        #[allow(clippy::cast_precision_loss)] // a few tiles
        let (x, z) = ((k % ACROSS) as f32, (k / ACROSS) as f32);
        let mut m = MeshData::default();
        for (u, v) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
            m.vertices.push(Vertex {
                position: [x + u, 0.0, z + v],
                normal: [0.0, -1.0, 0.0],
                uv: [u, 1.0 - v],
                extra: [0, t.word],
            });
        }
        m.indices = vec![0, 1, 2, 0, 2, 3];
        m.submeshes.push(SubMesh {
            surface_index: 0,
            surface: None,
            sides: Sides::One,
            first_index: 0,
            index_count: 6,
        });
        m.fit_bounds();
        let id = e
            .scene
            .add_mesh(&e.gpu, &m, |_| Some((material, PipelineKind::Opaque)))
            .expect("a tile");
        e.scene
            .add_instance(Instance::at(id, Affine3A::IDENTITY, 1, 0))
            .expect("its instance");
    }
    #[allow(clippy::cast_precision_loss)]
    let half = ACROSS as f32 / 2.0;
    let camera = Camera {
        position: Vec3::new(half, -half, half),
        fov_y: std::f32::consts::FRAC_PI_2,
        far: 50.0,
        ..Camera::default()
    };
    let side = u32::try_from(SIDE).expect("small");
    let light = SkyLight::default();
    let _ = e.render_to_rgba(&camera, &light, (side, side));
    let seen = e
        .render_to_rgba(&camera, &light, (side, side))
        .expect("a frame");
    (seen, tiles)
}

/// How many pixels of tile `k` differ between `a` and `b`, a texel in from its edge.
fn differing(a: &[u8], b: &[u8], k: usize) -> usize {
    let (left, top) = ((k % ACROSS) * TILE, (ACROSS - 1 - k / ACROSS) * TILE);
    let (a, b) = (a.as_chunks::<4>().0, b.as_chunks::<4>().0);
    (top + 2..top + TILE - 2)
        .flat_map(|y| (left + 2..left + TILE - 2).map(move |x| y * SIDE + x))
        .filter(|&i| a[i] != b[i])
        .count()
}

#[test]
fn every_object_draws_alike_by_its_own_shader_and_the_whole_one() {
    let (sorted, tiles) = frame(None);
    let (whole, _) = frame(Some(ObjectShader::Whole));
    let (plain, _) = frame(Some(ObjectShader::Plain));
    let mut wrong = Vec::new();
    let mut shown = Effects::NONE;
    for (k, t) in tiles.iter().enumerate() {
        let asked = needs(&t.material).and(marks(t.word));
        let n = differing(&sorted, &whole, k);
        if n > 0 {
            let by = ObjectShader::for_needs(asked);
            wrong.push(format!("{n} pixels of tile {k}, by {by:?}: {t:?}"));
        }
        if differing(&plain, &whole, k) > 0 {
            shown = shown.and(asked);
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    // The tiles do show their effects, so a gate wrongly shut would be seen. A cobweb hides only
    // while its silk is drawn, and a lip only while the acid is not live.
    for e in Effect::ALL {
        let unseen = matches!(e, Effect::WebCard | Effect::Lip);
        // A tile has no outside corner to round.
        #[cfg(feature = "natural-edges")]
        let unseen = unseen || e == Effect::Corner;
        assert!(shown.has(e) || unseen, "no tile shows {e:?}");
    }
}
