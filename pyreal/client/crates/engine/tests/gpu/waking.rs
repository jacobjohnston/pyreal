//! A pack model that wakes: its pieces stand where its state puts them, its materials glow by how
//! far it has woken, and a pack's light of its own colour keeps it outdoors and dims with it.

use glam::{Affine3A, Vec3};
use pyreal_art_pack::{ArtPack, Image};
use pyreal_engine::appear::show_word;
use pyreal_engine::renderer::Exposure;
use pyreal_engine::scene::Instance;
use pyreal_engine::waking::{State, WakingMeshes, Woken};
use pyreal_engine::world::AssetLoader;
use pyreal_engine::{Camera, Engine, SkyLight};
use pyreal_primitives::num::math::powf;
use pyreal_primitives::DataId;
use std::sync::Arc;

use super::engine;

const MARKER: DataId = DataId(0x0200_187F);
const PAINT: [f32; 3] = [0.4, 0.1, 0.1];

/// A square a metre across stands still, one rests 2 m over it and wakes from 1 m up in two
/// seconds, and a third, a child of that and a metre along, shows by the glow alone. All are
/// painted `paint` (linear) and glow, `emissive` of the way, by a map that is `map` all over.
fn pack(paint: [f32; 3], emissive: f32, map: u8) -> ArtPack {
    let floats: [f32; 32] = [
        0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 0.0, // the corners
        0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, // facing south
        0.0, 2.0, // seconds
        0.0, 1.0, 0.0, 0.0, 2.0, 0.0,
    ];
    let mut bin: Vec<u8> = floats.iter().flat_map(|f| f.to_le_bytes()).collect();
    bin.extend([0u16, 1, 2, 0, 2, 3].iter().flat_map(|i| i.to_le_bytes()));
    let gltf = r#"{"asset": {"version": "2.0"}, "scenes": [{"nodes": [0]}],
        "nodes": [{"mesh": 0, "children": [1]},
            {"name": "globe", "mesh": 0, "translation": [0, 2, 0], "children": [2]},
            {"name": "runes", "mesh": 0, "translation": [1, 0, 0], "extras": {"glows": true}}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0, "NORMAL": 1}, "indices": 4}]}],
        "buffers": [{"uri": "a.bin", "byteLength": 140}],
        "bufferViews": [{"buffer": 0, "byteLength": 140}],
        "accessors": [
            {"bufferView": 0, "componentType": 5126, "count": 4, "type": "VEC3"},
            {"bufferView": 0, "byteOffset": 48, "componentType": 5126, "count": 4, "type": "VEC3"},
            {"bufferView": 0, "byteOffset": 96, "componentType": 5126, "count": 2, "type": "SCALAR"},
            {"bufferView": 0, "byteOffset": 104, "componentType": 5126, "count": 2, "type": "VEC3"},
            {"bufferView": 0, "byteOffset": 128, "componentType": 5123, "count": 6, "type": "SCALAR"}],
        "animations": [{"name": "waking",
            "samplers": [{"input": 2, "output": 3}],
            "channels": [{"sampler": 0, "target": {"node": 1, "path": "translation"}}]}]}"#;
    let manifest = "[pack]\nname = \"m\"\nformat = 1\n\n[[model]]\nid = \"0x0200187F\"\n\
        author = \"a\"\ntool = \"t\"\nlicense = \"CC0-1.0\"\n[[model.lod]]\nfile = \"a.gltf\"\n";
    let mut pack = ArtPack::open(manifest, &mut |p| {
        Ok(if p == "a.bin" {
            bin.clone()
        } else {
            gltf.into()
        })
    })
    .expect("a pack");
    assert!(pack.problems.is_empty(), "{:?}", pack.problems);
    pack.images = vec![Image {
        width: 4,
        height: 4,
        srgb: false,
        levels: vec![Arc::new(vec![map; 64])],
        format: None,
    }]
    .into();
    for p in &mut pack.models[0].lods[0].primitives {
        p.material.base_color = [paint[0], paint[1], paint[2], 1.0];
        p.material.emissive = emissive;
        p.material.emissive_image = (emissive > 0.0).then_some(0);
    }
    pack
}

/// An engine, the pieces of [`pack`]'s model in it, and its still part's instance.
fn made(paint: [f32; 3], emissive: f32, map: u8) -> (Engine, WakingMeshes, u32) {
    let store = pyreal_dat::testing::open_store_or_fail();
    let mut e = engine();
    e.renderer.exposure = Exposure::Manual(0.3);
    e.renderer.bounce = false;
    e.renderer.ambient_occlusion = false;
    e.renderer.bloom = 0.0;
    let pack = pyreal_engine::pack::EnginePack::new(Arc::new(pack(paint, emissive, map)));
    let mut loader = AssetLoader::with_pack(pack);
    let meshes = loader
        .pack_waking(&mut e, &store, MARKER, 0, None)
        .expect("a model that wakes");
    let still = Instance::at(meshes.still, Affine3A::IDENTITY, 1, 0);
    let still = e.scene.add_dynamic(still).expect("its still part");
    (e, meshes, still)
}

fn put(e: &mut Engine, m: &WakingMeshes, still: u32, woken: &mut Woken, state: State) {
    woken.set(&m.model, state);
    woken.draw(e, m, Affine3A::IDENTITY, (1, 0, 0.0));
    e.scene.set_sway(still, show_word(0.0, woken.glow()));
}

#[test]
fn a_waking_models_pieces_stand_where_its_state_puts_them() {
    let (mut e, m, still) = made(PAINT, 0.5, 255);
    let mut woken = Woken::new(false);
    let mut centres = |state| {
        put(&mut e, &m, still, &mut woken, state);
        let of = |i| e.scene.instance_sphere(i).expect("its sphere").0;
        woken.instances().map(|i| of(i).z).collect::<Vec<f32>>()
    };
    let near = |got: Vec<f32>, want: &[f32]| {
        assert!(
            got.len() == want.len() && got.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-3),
            "{got:?} is not {want:?}"
        );
    };
    // The runes are not drawn while it is dull.
    near(centres(State::Dull), &[1.5]);
    near(centres(State::Waking(1.0)), &[2.0, 2.0]);
    near(centres(State::Glowing(5.0)), &[2.5, 2.5]);
    near(centres(State::Dull), &[1.5]);
    woken.remove(&mut e);
    assert_eq!(woken.instances().count(), 0);
}

/// Dull, it is drawn as the same model that does not glow, the paint its map lights darkened and
/// greyed and the rest as it is; half woken, it glows less than once woken.
#[test]
fn a_waking_model_glows_by_how_far_it_has_woken() {
    let camera = Camera {
        position: Vec3::new(0.5, -4.0, 1.5),
        far: 50.0,
        ..Camera::default()
    };
    // The still square's middle, which no piece covers.
    let frame = |paint, emissive: f32, map, state| {
        let (mut e, m, still) = made(paint, emissive, map);
        put(&mut e, &m, still, &mut Woken::new(false), state);
        let _ = e.render_to_rgba(&camera, &SkyLight::default(), (256, 256));
        e.render_to_rgba(&camera, &SkyLight::default(), (256, 256))
            .expect("a frame")
    };
    let middle = |rgba: &[u8]| rgba.as_chunks::<4>().0[200 * 256 + 128];
    let unlit = frame(PAINT, 0.0, 0, State::Dull);
    assert_eq!(
        frame(PAINT, 0.5, 0, State::Dull),
        unlit,
        "dull is not unlit"
    );
    // `PAINT` at 38% of its lightness and 35% of its saturation, over its sRGB.
    let s = PAINT.map(|c| powf(c, 1.0 / 2.2));
    let l = 0.5 * (s[0] + s[1]);
    let darker = s.map(|c| powf(0.38 * (l + 0.35 * (c - l)), 2.2));
    let (dull, want) = (
        middle(&frame(PAINT, 0.5, 255, State::Dull)),
        middle(&frame(darker, 0.0, 0, State::Dull)),
    );
    assert!(
        dull.iter().zip(want).all(|(a, b)| a.abs_diff(b) < 3),
        "{dull:?} is not {want:?}"
    );
    assert!(dull[0] + 10 < middle(&unlit)[0], "{dull:?} is not darkened");
    let [dull, half, whole] = [
        dull[0],
        middle(&frame(PAINT, 0.5, 255, State::Waking(1.0)))[0],
        middle(&frame(PAINT, 0.5, 255, State::Glowing(0.0)))[0],
    ];
    assert!(
        dull + 10 < half && half + 10 < whole,
        "{dull}, {half} and {whole}"
    );
}

/// A pack's blue light outdoors at night lights a white floor blue, half as much at half its glow
/// and less at fewer lumens; its warm one lights it as lamplight.
#[test]
fn a_packs_coloured_light_keeps_its_colour_outdoors_and_dims() {
    use pyreal_assets::art_pack::{LightFlicker, LightPlace, ManifestLight};
    use pyreal_engine::asset::material::MaterialRecord;
    use pyreal_engine::asset::mesh::{MeshData, Sides, SubMesh, Vertex};
    use pyreal_engine::lamps::{pack_source, place};
    use pyreal_engine::scene::PipelineKind;
    let store = pyreal_dat::testing::open_store_or_fail();
    let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
    let mut e = engine();
    e.renderer.exposure = Exposure::Manual(40.0);
    e.renderer.bounce = false;
    e.renderer.bloom = 0.0;
    let white = MaterialRecord {
        base_color: [0.5, 0.5, 0.5, 1.0],
        roughness: 1.0,
        ..Default::default()
    };
    let white = e.materials.add_material(white).expect("a record");
    let mut mesh = MeshData::default();
    for (x, y) in [(-9.0, -9.0), (9.0, -9.0), (9.0, 9.0), (-9.0, 9.0)] {
        mesh.vertices.push(Vertex {
            position: [x, y, 0.0],
            normal: [0.0, 0.0, 1.0],
            uv: [0.0; 2],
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
    let floor = e
        .scene
        .add_mesh(&e.gpu, &mesh, |_| Some((white, PipelineKind::Opaque)))
        .expect("the floor");
    e.scene
        .add_instance(Instance::at(floor, Affine3A::IDENTITY, 1, 0))
        .expect("its instance");
    let camera = Camera {
        position: Vec3::new(0.0, -3.0, 3.0),
        pitch: -0.785,
        far: 50.0,
        ..Camera::default()
    };
    let night = SkyLight::at(&region, 0, 0.0);
    let mut lit = |light: Option<([f32; 3], f32, f32)>| {
        e.lamps.clear();
        if let Some((colour, brightness, glow)) = light {
            let source = pack_source(
                &ManifestLight {
                    object: MARKER,
                    place: LightPlace::Both,
                    offset: [0.0, 0.0, 1.5],
                    kelvin: 3000.0,
                    colour: Some(colour),
                    brightness,
                    size: 0.3,
                    reach: 4.5,
                    shadows: false,
                    flicker: LightFlicker::Steady,
                    haze: 0.0,
                    presence: 1.0,
                    gather: 0.0,
                    several: true,
                    credit: Default::default(),
                },
                Vec3::ZERO,
            );
            let mut lamp = place(&source, &Affine3A::IDENTITY, 0, 2);
            pyreal_engine::appear::dim(&mut lamp, glow);
            e.lamps.push(lamp);
        }
        let _ = e.render_to_rgba(&camera, &night, (128, 128));
        let rgba = e
            .render_to_rgba(&camera, &night, (128, 128))
            .expect("a frame");
        let p = rgba.as_chunks::<4>().0[64 * 128 + 64];
        [0, 1, 2].map(|k| i32::from(p[k]))
    };
    const BLUE: [f32; 3] = [0.3, 0.62, 1.0];
    let dark = lit(None);
    let added = |p: [i32; 3]| [p[0] - dark[0], p[1] - dark[1], p[2] - dark[2]];
    let whole = added(lit(Some((BLUE, 40.0, 1.0))));
    let half = added(lit(Some((BLUE, 40.0, 0.5))));
    let faint = added(lit(Some((BLUE, 8.0, 1.0))));
    let warm = added(lit(Some(([1.0, 0.6, 0.3], 40.0, 1.0))));
    assert!(whole[2] > whole[0] + 10 && whole[2] > 30, "{whole:?}");
    assert!(
        half[2] < whole[2] - 10 && half[2] > 5,
        "{half:?} of {whole:?}"
    );
    assert!(faint[2] < half[2], "{faint:?} of {whole:?}");
    assert!(warm[0] > warm[2], "{warm:?}");
}
