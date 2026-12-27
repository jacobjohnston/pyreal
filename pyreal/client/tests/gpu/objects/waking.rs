//! An object whose pack model wakes (an Exploration Marker) is dull until the interface says this
//! character has woken what stands there, wakes once where that is seen to happen, and glows from
//! the first when it was woken before; its light comes on with it whatever its state word says.
//! Fixture: the retail dats, a graphics device, and a pack with a small waking model for the
//! marker's setup.

use std::time::{Duration, Instant};

use pyreal_art_pack::waking::State;
use pyreal_client::app::App;
use pyreal_client_contract::overlay::AwakePlace;
use pyreal_client_net::client_session::SessionEvent;
use pyreal_client_runtime::config::Config;
use pyreal_client_runtime::scene::SceneConfig;
use pyreal_engine::lamps::LampKind;
use pyreal_primitives::{LocalTime, ObjectId, Quat, Vec3};
use pyreal_protocol::objects::{ItemCreateObject, ItemDeleteObject, ObjectCreatePayload};
use pyreal_protocol::types::physicsdesc::flags;
use pyreal_protocol::Message;

use crate::common::gpu_lock;

/// The Exploration Markers' setup, and their weenies' state word, whose lights are off, and item
/// type, a creature's.
const MARKER: u32 = 0x0200_187F;
const MARKER_STATE: u32 = 0x0060_041C;
const MARKER_TYPE: u32 = 0x10;
const THING: ObjectId = ObjectId(0x7000_0042);

/// A pack in a scratch folder: a triangle that stands still, one that rises as it wakes over
/// half a second, and a blue light.
fn pack() -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("pyreal-waking-objects-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a pack folder");
    let floats: [f32; 17] = [
        0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, // the triangle
        0.0, 0.5, // seconds
        0.0, 1.0, 0.0, 0.0, 2.0, 0.0,
    ];
    let bin: Vec<u8> = floats.iter().flat_map(|f| f.to_le_bytes()).collect();
    std::fs::write(dir.join("a.bin"), bin).expect("the buffer");
    std::fs::write(
        dir.join("a.gltf"),
        r#"{"asset": {"version": "2.0"}, "scenes": [{"nodes": [0]}],
            "nodes": [{"mesh": 0, "children": [1]},
                {"name": "globe", "mesh": 0, "translation": [0, 2, 0]}],
            "meshes": [{"primitives": [{"attributes": {"POSITION": 0}}]}],
            "buffers": [{"uri": "a.bin", "byteLength": 68}],
            "bufferViews": [{"buffer": 0, "byteLength": 68}],
            "accessors": [
                {"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"},
                {"bufferView": 0, "byteOffset": 36, "componentType": 5126, "count": 2, "type": "SCALAR"},
                {"bufferView": 0, "byteOffset": 44, "componentType": 5126, "count": 2, "type": "VEC3"}],
            "animations": [{"name": "waking",
                "samplers": [{"input": 1, "output": 2}],
                "channels": [{"sampler": 0, "target": {"node": 1, "path": "translation"}}]}]}"#,
    )
    .expect("the model");
    std::fs::write(
        dir.join("manifest.toml"),
        "[pack]\nname = \"marker\"\nformat = 1\n\n[[model]]\nid = \"0x0200187F\"\n\
         author = \"a\"\ntool = \"t\"\nlicense = \"CC0-1.0\"\n\n[[model.lod]]\nfile = \"a.gltf\"\n\n\
         [[variant.light]]\nobject = \"0x0200187F\"\nwhere = \"both\"\noffset = [0.0, 0.0, 1.5]\n\
         kelvin = 6500\ncolour = [0.3, 0.62, 1]\nbrightness = 40\nsize = 0.3\nreach = 4.5\n\
         flicker = \"steady\"\nhaze = 0.5\npresence = 1.0\nshadows = false\n\
         author = \"a\"\ntool = \"t\"\nlicense = \"CC0-1.0\"\n",
    )
    .expect("the manifest");
    dir
}

fn app(pack: &std::path::Path) -> App {
    let mut app = App::new(Config {
        headless: true,
        width: 320,
        height: 240,
        sound: false,
        ui: false,
        dat_dir: pyreal_dat::testing::dat_dir(),
        base_pack: Some(pack.to_path_buf()),
        ..Default::default()
    })
    .expect("a headless App over the retail dats");
    app.load_static_scene(SceneConfig {
        character: true,
        land_radius: 1,
        scenery_radius: 0,
        ..Default::default()
    })
    .expect("real terrain and a body");
    frames(&mut app, 4);
    app
}

fn frames(app: &mut App, n: usize) {
    for _ in 0..n {
        assert!(app.frame());
    }
}

/// The marker in front of the camera, made in its `instance`th life; where it stands.
fn create(app: &mut App, instance: u16) -> AwakePlace {
    let (block, camera) = {
        let w = app.world_state().expect("a world");
        (
            w.viewer_block().expect("the viewer block"),
            w.camera.frame(),
        )
    };
    let cell = (u32::try_from(block.0).expect("a block") << 24)
        | (u32::try_from(block.1).expect("a block") << 16)
        | 1;
    let at = pyreal_physics::math::localtoglobal(&camera, Vec3::new(0.0, 8.0, -1.0));
    let mut p = ObjectCreatePayload {
        id: THING,
        ..Default::default()
    };
    p.physicsdesc.bitfield |= flags::SETUP | flags::POSITION;
    p.physicsdesc.setup_id = Some(MARKER);
    p.physicsdesc.state = MARKER_STATE;
    p.physicsdesc.position = Some(pyreal_protocol::types::PositionWire {
        objcell_id: cell,
        frame: pyreal_protocol::types::Frame {
            origin: at.into(),
            orientation: Quat::IDENTITY.into(),
        },
    });
    p.physicsdesc.timestamps.instance = instance;
    p.wdesc.obj_type = MARKER_TYPE;
    app.probe_mut().objects_mut().apply_event(
        &SessionEvent::WorldObject {
            opcode: ItemCreateObject::OPCODE,
            body: pyreal_protocol::write_body(&ItemCreateObject(p)).expect("a create"),
        },
        LocalTime(f64::from(instance)),
    );
    AwakePlace {
        cell,
        at: (at.x, at.y, at.z),
        fresh: false,
    }
}

fn delete(app: &mut App, instance: u16) {
    let body = pyreal_protocol::write_body(&ItemDeleteObject {
        id: THING,
        instance_sequence: instance,
    })
    .expect("a delete");
    app.probe_mut().objects_mut().apply_event(
        &SessionEvent::WorldObject {
            opcode: ItemDeleteObject::OPCODE,
            body,
        },
        LocalTime(f64::from(instance) + 0.5),
    );
}

fn state(app: &App) -> Option<State> {
    app.renderer().bridge.as_ref()?.woken(THING)
}

/// How many lights the marker has lit, each one of the pack's.
fn lights(app: &App) -> usize {
    let at = app
        .renderer()
        .bridge
        .as_ref()
        .and_then(|b| b.number_of(THING));
    let lamps = app.renderer().engine.lamps.iter();
    let lit: Vec<_> = lamps
        .filter(|l| Some(l.object) == at && l.intensity > 0.0)
        .collect();
    assert!(lit.iter().all(|l| l.kind == LampKind::Pack), "{lit:?}");
    lit.len()
}

#[test]
fn a_marker_wakes_where_it_is_found_and_glows_where_it_was() {
    let _gpu = gpu_lock();
    let dir = pack();
    let mut app = app(&dir);
    let found = create(&mut app, 1);
    frames(&mut app, 8);
    assert_eq!(
        state(&app),
        Some(State::Dull),
        "not found by this character"
    );
    assert_eq!(lights(&app), 0);

    // Another marker found, too far off to be this one.
    let far = AwakePlace {
        at: (found.at.0 + 25.0, found.at.1, found.at.2),
        ..found
    };
    app.renderer_mut().set_awake(&[far]);
    frames(&mut app, 2);
    assert_eq!(state(&app), Some(State::Dull));

    // Used by the character: it wakes once, then glows.
    let used = AwakePlace {
        fresh: true,
        ..found
    };
    app.renderer_mut().set_awake(&[far, used]);
    frames(&mut app, 1);
    let first = state(&app);
    assert!(matches!(first, Some(State::Waking(_))), "{first:?}");
    let until = Instant::now() + Duration::from_secs(20);
    while !matches!(state(&app), Some(State::Glowing(_))) {
        assert!(Instant::now() < until, "never woke: {:?}", state(&app));
        frames(&mut app, 1);
    }
    assert_eq!(lights(&app), 1, "its state word has lighting off");

    // Out of view and back: glowing from the first.
    delete(&mut app, 1);
    frames(&mut app, 4);
    assert_eq!((state(&app), lights(&app)), (None, 0));
    create(&mut app, 2);
    let until = Instant::now() + Duration::from_secs(20);
    while state(&app).is_none() {
        assert!(Instant::now() < until, "never drawn again");
        frames(&mut app, 1);
    }
    let first = state(&app);
    assert!(matches!(first, Some(State::Glowing(_))), "{first:?}");

    // Another character, who has not found it.
    app.renderer_mut().set_awake(&[]);
    frames(&mut app, 2);
    assert_eq!((state(&app), lights(&app)), (Some(State::Dull), 0));

    // The world's answer that it was found before comes late: no waking.
    app.renderer_mut().set_awake(&[found]);
    frames(&mut app, 1);
    let first = state(&app);
    assert!(matches!(first, Some(State::Glowing(_))), "{first:?}");
    let _ = std::fs::remove_dir_all(&dir);
}
