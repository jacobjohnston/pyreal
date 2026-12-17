//! Low-Power's rest gives back the graphics memory drawing the world holds, as the device counts
//! it, and the wake takes back no more than the world held before, however often the two follow
//! each other. Fixture: the retail dats (`PYREAL_TEST_DAT_DIR`) and a graphics device; the
//! device's own figure is checked where it gives one (Metal, Direct3D 12, Vulkan with a budget).

#![cfg(gpu)]

use pyreal_client::app::App;
use pyreal_client_contract::options::fidelity::PRESETS;
use pyreal_client_contract::UiRequest;
use pyreal_client_runtime::config::Config;
use pyreal_client_runtime::present::Presentation as _;
use pyreal_client_shell::gpu::SceneRenderer;
use {pyreal_client_runtime::scene::SceneConfig, pyreal_world_data::landblock::DEFAULT_LANDBLOCK};

use crate::common::gpu_lock;

const MIB: f64 = (1 << 20) as f64;

/// Holtburg at `width` by `height` on the preset `preset` ([`PRESETS`]), `frames` drawn.
fn holtburg(width: u32, height: u32, preset: usize, frames: usize) -> App {
    let mut app = App::new(Config {
        headless: true,
        width,
        height,
        sound: false,
        ui: false,
        dat_dir: pyreal_dat::testing::dat_dir(),
        ..Default::default()
    })
    .expect("a headless App over the retail dats");
    app.start_shell().expect("the input shell starts");
    app.load_static_scene(SceneConfig {
        landblock: DEFAULT_LANDBLOCK,
        character: true,
        land_radius: 1,
        scenery_radius: 1,
        ..Default::default()
    })
    .expect("real terrain and a real body");
    let values = PRESETS[preset]
        .values()
        .into_iter()
        .map(|(name, v)| UiRequest::SetPreference(name, v))
        .collect();
    let _ = app.renderer_mut().apply_render_preference_requests(values);
    draw(&mut app, frames);
    app
}

fn draw(app: &mut App, frames: usize) {
    for _ in 0..frames {
        assert!(app.frame());
    }
}

/// What is held, MiB: the device's figure where it gives one, and the engine's own count. Taken
/// once the GPU is done with everything given it.
fn held(scene: &SceneRenderer) -> (Option<f64>, f64) {
    scene.gpu.queue.submit([]);
    scene.gpu.wait();
    let v = scene.video_memory().expect("the scene's memory");
    let engine = v.parts.iter().map(|(_, b)| *b).sum::<u64>() as f64 / MIB;
    (v.device.map(|d| d.used as f64 / MIB), engine)
}

/// Rest, then draw `frames` to wake: what is held at rest and after the wake.
fn rest_and_wake(app: &mut App, frames: usize) -> ((Option<f64>, f64), (Option<f64>, f64)) {
    let s: &mut SceneRenderer = app.renderer_mut();
    s.rest();
    assert!(s.resting());
    let rested = held(s);
    draw(app, frames);
    let s: &mut SceneRenderer = app.renderer_mut();
    assert!(!s.resting(), "drawing the world wakes it");
    (rested, held(s))
}

/// A rest gives back the world's pools, pictures, frames and shadow atlas; a wake takes back what
/// the world held before; and a second rest and wake hold no more than the first (each engine
/// made again once leaked MetalFX's scaler, a few hundred MiB a time).
#[test]
fn a_rest_gives_back_the_graphics_memory_and_each_wake_takes_back_no_more() {
    let _gpu = gpu_lock();
    let mut app = holtburg(1280, 720, 3, 20);
    let drawn = held(app.renderer_mut());
    let (rested, woke) = rest_and_wake(&mut app, 20);
    let (rested_again, woke_again) = rest_and_wake(&mut app, 20);
    eprintln!(
        "held (device, engine) MiB: drawn {drawn:?}, rested {rested:?}, woke {woke:?}, \
         rested again {rested_again:?}, woke again {woke_again:?}"
    );
    assert!(
        rested.1 < 16.0,
        "the resting engine holds next to nothing: {rested:?}"
    );
    assert!(
        woke.1 > drawn.1 * 0.75 && woke_again.1 > drawn.1 * 0.75,
        "each wake loads the world again: {drawn:?} then {woke:?} and {woke_again:?}"
    );
    if let (Some(d), Some(r), Some(r2), Some(w), Some(w2)) =
        (drawn.0, rested.0, rested_again.0, woke.0, woke_again.0)
    {
        assert!(
            d - r > (drawn.1 - rested.1) * 0.8,
            "the device gives back what the engine let go: {d:.0} to {r:.0} MiB"
        );
        assert!(
            r2 < r + 16.0,
            "a second rest holds no more than the first: {r:.0} then {r2:.0} MiB"
        );
        // What the world loads by the twentieth frame varies a little; what the device holds
        // beyond the engine's own count does not.
        let (beyond, beyond_again) = (w - woke.1, w2 - woke_again.1);
        assert!(
            beyond_again < beyond + 16.0,
            "a second wake holds no more beyond the engine than the first: {beyond:.0} then \
             {beyond_again:.0} MiB"
        );
    }
}

/// The figures through two rests and wakes at Holtburg on Ultra at 2560x1440, printed.
#[test]
#[ignore = "a measurement: run by name with --ignored --nocapture"]
fn graphics_memory_through_rests_at_ultra() {
    let _gpu = gpu_lock();
    let mut app = holtburg(2560, 1440, PRESETS.len() - 1, 30);
    let s: &mut SceneRenderer = app.renderer_mut();
    eprintln!("drawn: {:?}; {}", held(s), parts(s));
    for round in 1..=2 {
        let (rested, woke) = rest_and_wake(&mut app, 30);
        eprintln!("rest {round}: {rested:?}; woke: {woke:?}");
    }
    let s: &mut SceneRenderer = app.renderer_mut();
    s.rest();
    eprintln!("resting: {:?}; {}", held(s), parts(s));
}

/// The engine's own count by part, MiB.
fn parts(scene: &SceneRenderer) -> String {
    scene
        .video_memory()
        .map(|v| {
            v.parts
                .iter()
                .map(|(n, b)| format!("{n} {:.1}", *b as f64 / MIB))
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default()
}
