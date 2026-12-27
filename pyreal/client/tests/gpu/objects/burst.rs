//! A burst of dressed people the server sends at once (a dungeon's next rooms coming into the
//! server's view: its Wardens, shopkeepers and players) is dressed over several frames, nearest
//! first, so no frame stalls on it, their models read and their pictures decoded off the frame
//! while they wait unseen.
//! Fixture: the retail dats, a graphics device and the recorded sessions' object creates.

use std::time::{Duration, Instant};

use pyreal_client::app::App;
use pyreal_client_net::client_session::SessionEvent;
use pyreal_client_runtime::config::Config;
use pyreal_client_runtime::scene::SceneConfig;
use pyreal_engine::appear::Show;
use pyreal_primitives::{LocalTime, ObjectId, Quat, Vec3};
use pyreal_protocol::objects::{ItemCreateObject, ObjectCreatePayload};
use pyreal_protocol::Message;

use crate::common::gpu_lock;

/// `ItemType`'s creature bit.
const CREATURE: u32 = 0x10;

/// Every distinct dressed creature the recorded sessions' creates carry: a setup, a position in
/// the world and a dress of its own (palettes or pictures).
pub(super) fn dressed_bodies() -> Vec<ObjectCreatePayload> {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/message-corpus");
    let mut dirs: Vec<_> = std::fs::read_dir(&root)
        .unwrap_or_else(|e| panic!("{}: {e}", root.display()))
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.join("blobs.jsonl").is_file())
        .collect();
    dirs.sort();
    let mut out: Vec<ObjectCreatePayload> = Vec::new();
    for d in dirs {
        let text = std::fs::read_to_string(d.join("blobs.jsonl")).expect("a recording's messages");
        for line in text.lines() {
            let v: serde_json::Value = serde_json::from_str(line).expect("a message line");
            if v["dir"] != "s2c"
                || v["opcode"].as_u64() != Some(u64::from(ItemCreateObject::OPCODE.0))
            {
                continue;
            }
            let hex = v["payload_hex"].as_str().expect("its bytes");
            let bytes: Vec<u8> = (0..hex.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).expect("hex"))
                .collect();
            let Ok(ItemCreateObject(p)) =
                pyreal_protocol::read_body_padded::<ItemCreateObject>(&bytes[4..])
            else {
                continue;
            };
            let o = &p.objdesc;
            let dressed = !o.subpalettes.is_empty() || !o.texture_changes.is_empty();
            let creature = p.wdesc.obj_type & CREATURE != 0;
            if !dressed
                || !creature
                || p.physicsdesc.setup_id.is_none()
                || p.physicsdesc.position.is_none()
            {
                continue;
            }
            if out
                .iter()
                .any(|q| q.objdesc == p.objdesc && q.physicsdesc.setup_id == p.physicsdesc.setup_id)
            {
                continue;
            }
            out.push(p);
        }
    }
    out
}

fn app() -> App {
    let base_pack = std::env::var_os("PYREAL_BASE_PACK").map(std::path::PathBuf::from);
    let mut app = App::new(Config {
        headless: true,
        width: 640,
        height: 360,
        sound: false,
        ui: false,
        dat_dir: pyreal_dat::testing::dat_dir(),
        base_pack,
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
    // Played as the windowed client plays, not as a capture that waits for everything.
    app.renderer_mut().bridge.as_mut().expect("a bridge").settle = false;
    app
}

/// `bodies` made by the server at once, in rows of eight ahead of the camera and to its right,
/// each further than the one before, numbered from `first`.
fn create_all(app: &mut App, bodies: &[ObjectCreatePayload], first: u32, at: f64) {
    let (block, camera) = {
        let w = app.world_state().expect("a world");
        (
            w.viewer_block().expect("the viewer block"),
            w.camera.frame(),
        )
    };
    for (k, body) in bodies.iter().enumerate() {
        let mut p = body.clone();
        p.id = ObjectId(first + u32::try_from(k).expect("a few"));
        #[allow(clippy::cast_precision_loss)]
        let (x, y) = ((k % 8) as f32 * 1.5, 4.0 + (k / 8) as f32 * 2.0);
        p.physicsdesc.position = Some(pyreal_protocol::types::PositionWire {
            objcell_id: (u32::try_from(block.0).expect("a block") << 24)
                | (u32::try_from(block.1).expect("a block") << 16)
                | 1,
            frame: pyreal_protocol::types::Frame {
                origin: pyreal_physics::math::localtoglobal(&camera, Vec3::new(x, y, -1.0)).into(),
                orientation: Quat::IDENTITY.into(),
            },
        });
        p.physicsdesc.parent = None;
        p.physicsdesc.timestamps.instance = 1;
        app.probe_mut().objects_mut().apply_event(
            &SessionEvent::WorldObject {
                opcode: ItemCreateObject::OPCODE,
                body: pyreal_protocol::write_body(&ItemCreateObject(p)).expect("a create"),
            },
            LocalTime(at),
        );
    }
}

/// Frames until what is first seen no longer comes with the land.
fn play_past_arrival(app: &mut App) {
    let start = Instant::now();
    while app.renderer().bridge.as_ref().is_some_and(|b| b.arriving()) {
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "the arrival ends"
        );
        assert!(app.frame());
    }
}

fn showing(app: &App, id: u32) -> bool {
    app.renderer()
        .bridge
        .as_ref()
        .is_some_and(|b| b.showing(ObjectId(id)).is_some())
}

/// The bridge's dressing budget: none at all, so each frame dresses one new body.
fn one_a_frame(app: &mut App) {
    app.renderer_mut()
        .bridge
        .as_mut()
        .expect("a bridge")
        .dress_budget = Some(Duration::ZERO);
}

/// Waits for the models being read off the frame.
fn parts_read(app: &mut App) {
    let start = Instant::now();
    while app.renderer_mut().loader.parts_waiting() > 0 {
        assert!(start.elapsed() < Duration::from_secs(30), "the models come");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn a_burst_while_playing_is_dressed_over_frames_nearest_first() {
    let _gpu = gpu_lock();
    let bodies: Vec<_> = dressed_bodies().into_iter().take(6).collect();
    assert_eq!(bodies.len(), 6, "the recordings hold dressed people");
    let mut app = app();
    one_a_frame(&mut app);
    play_past_arrival(&mut app);
    create_all(&mut app, &bodies, 0x7100_0000, 10.0);
    assert!(app.frame());
    // The bodies by how far each stands from the eye (squared).
    let mut order: Vec<(f32, u32)> = {
        let w = app.world_state().expect("a world");
        let eye = w.camera.frame().origin;
        (0..6)
            .map(|k| {
                let p = w.objects[&ObjectId(0x7100_0000 + k)].frame.origin;
                let d = (p.x - eye.x).powi(2) + (p.y - eye.y).powi(2) + (p.z - eye.z).powi(2);
                (d, 0x7100_0000 + k)
            })
            .collect()
    };
    order.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert!(
        order.iter().all(|&(_, id)| !showing(&app, id)),
        "their models are read off the frame first"
    );
    parts_read(&mut app);
    for n in 0..order.len() {
        assert!(app.frame());
        let shown: Vec<bool> = order.iter().map(|&(_, id)| showing(&app, id)).collect();
        let want: Vec<bool> = (0..order.len()).map(|k| k <= n).collect();
        assert_eq!(
            shown, want,
            "frame {n}: one more body a frame, nearest first"
        );
    }
}

#[test]
fn a_burst_with_the_land_is_dressed_at_once() {
    let _gpu = gpu_lock();
    let bodies: Vec<_> = dressed_bodies().into_iter().take(6).collect();
    let mut app = app();
    one_a_frame(&mut app);
    assert!(app.frame());
    assert!(
        app.renderer().bridge.as_ref().is_some_and(|b| b.arriving()),
        "the land has just come"
    );
    create_all(&mut app, &bodies, 0x7100_0000, 1.0);
    assert!(app.frame());
    for k in 0..6 {
        assert!(
            showing(&app, 0x7100_0000 + k),
            "body {k} came with the land"
        );
    }
}

/// New people coming while playing have their models read and their pictures decoded off the frame:
/// the frame they come in makes none of them, they wait unseen until their pictures are uploaded
/// over the frames after, and then come into view.
#[test]
fn a_burst_while_playing_waits_unseen_for_pictures_made_off_the_frame() {
    let _gpu = gpu_lock();
    let bodies: Vec<_> = dressed_bodies().into_iter().take(6).collect();
    let mut app = app();
    app.renderer_mut()
        .bridge
        .as_mut()
        .expect("a bridge")
        .dress_budget = Some(Duration::from_secs(1));
    play_past_arrival(&mut app);
    create_all(&mut app, &bodies, 0x7100_0000, 10.0);
    let first = step(&mut app);
    assert_eq!(
        (first.pictures, first.meshes),
        (0, 0),
        "nothing is made in the frame they come"
    );
    parts_read(&mut app);
    let dressed = step(&mut app);
    assert!(dressed.meshes > 0, "their models are put in once read");
    assert_eq!(
        dressed.pictures, 0,
        "no picture is made in the frame they are dressed"
    );
    assert!(
        app.renderer().loader.pictures_waiting() > 0,
        "their pictures are being made off the frame"
    );
    let unseen = |app: &App, k: u32| {
        matches!(
            app.renderer()
                .bridge
                .as_ref()
                .and_then(|b| b.showing(ObjectId(0x7100_0000 + k))),
            Some(Show::Coming { age, .. }) if age == 0.0
        )
    };
    for k in 0..6 {
        assert!(unseen(&app, k), "body {k} waits unseen");
    }
    let start = Instant::now();
    let mut uploaded = 0;
    while app.renderer().loader.pictures_waiting() > 0 {
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "the pictures come"
        );
        uploaded += step(&mut app).pictures;
    }
    assert!(
        uploaded > 0,
        "their pictures are uploaded over the frames after"
    );
    for _ in 0..3 {
        assert!(app.frame());
    }
    for k in 0..6 {
        assert!(
            !unseen(&app, k),
            "body {k} comes into view once its pictures are in"
        );
    }
}

/// One frame's time and what its object step made.
struct Row {
    ms: f32,
    sync_ms: f32,
    pictures: u32,
    kb: u32,
    meshes: u32,
    drawn: usize,
}

fn step(app: &mut App) -> Row {
    let t = Instant::now();
    assert!(app.frame());
    #[allow(clippy::cast_possible_truncation)]
    let ms = (t.elapsed().as_secs_f64() * 1000.0) as f32;
    let w = app
        .renderer()
        .present_costs()
        .and_then(|c| c.work)
        .unwrap_or_default();
    let drawn = app
        .renderer()
        .bridge
        .as_ref()
        .map_or(0, |b| b.counts.objects);
    Row {
        ms,
        sync_ms: w.sync_ms,
        pictures: w.textures,
        kb: w.texture_kb,
        meshes: w.meshes,
        drawn,
    }
}

/// The burst's frames: their times and what each made, the worst and the 99th percentile.
/// `PYREAL_BASE_PACK` names the pack drawn (the test build's, to time what the developer plays).
#[test]
#[ignore = "a timing bench: run under the quiet machine lock"]
fn bench_a_burst_of_dressed_people() {
    let _gpu = gpu_lock();
    // `PYREAL_BURST_BODIES`: how many; 70 makes about as many pictures as the Facility Hub's.
    let most = std::env::var("PYREAL_BURST_BODIES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(70);
    let bodies: Vec<_> = dressed_bodies().into_iter().take(most).collect();
    let mut app = app();
    play_past_arrival(&mut app);
    for _ in 0..30 {
        step(&mut app);
    }
    create_all(&mut app, &bodies, 0x7100_0000, 10.0);
    let rows: Vec<Row> = (0..180).map(|_| step(&mut app)).collect();
    println!("{} dressed bodies at once", bodies.len());
    println!("frame,ms,objects_ms,pictures,picture_kb,meshes,drawn");
    for (k, r) in rows.iter().enumerate() {
        println!(
            "{k},{:.1},{:.1},{},{},{},{}",
            r.ms, r.sync_ms, r.pictures, r.kb, r.meshes, r.drawn
        );
    }
    let mut ms: Vec<f32> = rows.iter().map(|r| r.ms).collect();
    ms.sort_by(f32::total_cmp);
    let p99 = ms[(ms.len() * 99).div_ceil(100) - 1];
    let worst_sync = rows.iter().map(|r| r.sync_ms).fold(0.0, f32::max);
    println!(
        "worst frame {:.1} ms, p99 {p99:.1} ms, worst object step {worst_sync:.1} ms, median {:.1} ms",
        ms[ms.len() - 1],
        ms[ms.len() / 2]
    );
}
