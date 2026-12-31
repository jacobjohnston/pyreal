//! RynthVision in the world: the radar range ring and the markers are drawn on its ground,
//! the dungeon light is under the world's, and with RynthSuite off none of them is.
//! Fixture: a headless `App` standing a character on the retail land with no server.

#![cfg(gpu)]

use pyreal_client::app::App;
use pyreal_client_runtime::config::Config;
use pyreal_horizon::ui::HorizonUi;
use pyreal_plugin_api::HostCapability;
use pyreal_plugin_host::trail::moved;
use pyreal_plugin_host::{HostConfig, MemoryStorage, PluginHook, PluginHost, StaticSource};

use super::plugin_windows::capture;
use crate::common::app::{app_in_gameplay_with, frames};
use crate::common::gpu_lock;

fn ui(app: &mut App) -> &mut HorizonUi {
    &mut app.shell_mut().horizon_mut().expect("the interface").ui
}

/// On the retail land with a plugin host, RynthSuite on and the hour noon.
fn in_world() -> App {
    let mut app = app_in_gameplay_with(4, |cfg| {
        App::new(Config {
            character: true,
            width: 1280,
            height: 800,
            land_radius: 2,
            time_of_day: Some(0.5),
            ..cfg
        })
    });
    let config = HostConfig::new("dereth-desktop", vec![HostCapability::Core]);
    let host = PluginHost::new(
        config,
        Box::new(pyreal_plugin_lua::LuauEngine),
        Box::new(StaticSource { packages: vec![] }),
        Box::new(MemoryStorage::default()),
    );
    app.install_frame_hook(Box::new(PluginHook { host }));
    let options = &mut ui(&mut app).options;
    options.rynthsuite = true;
    // From far enough back that the character and the hilltop hide little of the near ring.
    options.orbit.distance = 18.0;
    frames(&mut app, 60);
    app
}

/// The ambient light the last frame was drawn with.
fn drawn_light(app: &mut App) -> pyreal_client_runtime::frame_hook::WorldLight {
    app.frame_hook_mut()
        .and_then(|h| h.as_any_mut().downcast_mut::<PluginHook>())
        .and_then(|h| h.host.world_light())
        .expect("a world is drawn")
}

/// How many pixels two frames differ in, more than the weather and a body at rest change them.
fn changed(a: &(u32, u32, Vec<u8>), b: &(u32, u32, Vec<u8>)) -> usize {
    let pairs = a.2.as_chunks::<4>().0.iter().zip(b.2.as_chunks::<4>().0);
    pairs
        .filter(|(a, b)| (0..3).any(|i| a[i].abs_diff(b[i]) > 24))
        .count()
}

/// How many pixels change over the few frames in which RynthVision's `key` goes to `on`.
fn turned(app: &mut App, key: &str, on: bool, name: &str) -> usize {
    let before = capture(app, "vision-before");
    ui(app).options.vision.set(key, &on.to_string());
    frames(app, 3);
    changed(&before, &capture(app, name))
}

#[test]
fn the_ring_and_a_marker_are_drawn_in_the_world_and_go_with_rynthsuite() {
    const RING: &str = "rynth-vision-ring";
    const MARKERS: &str = "rynth-vision-markers";
    let _gpu = gpu_lock();
    let mut app = in_world();
    let here = crate::common::app::position(&app);
    let vision = &mut ui(&mut app).windows.vision;
    let server = vision.server.clone();
    let now = std::time::SystemTime::now();
    for (name, x, y) in [("Lookout", 2.2, 1.5), ("Camp", -2.2, 1.5)] {
        let at = moved(&here, pyreal_primitives::Vec3::new(x, y, 0.0));
        vision.markers.add(&server, name, &at, now);
    }
    ui(&mut app).options.awareness.set("radar-rings", "10-20");
    turned(&mut app, MARKERS, false, "vision-off");
    let still = turned(&mut app, MARKERS, false, "vision-off");
    let ring = turned(&mut app, RING, true, "vision-ring");
    assert!(ring > still + 1_000, "{ring} over {still}");
    let marked = turned(&mut app, MARKERS, true, "vision-marker");
    assert!(marked > still + 1_000, "{marked} over {still}");

    let light = &mut ui(&mut app).options.vision.light;
    (light.on, light.strength) = (true, 100);
    light.scope = pyreal_horizon::rynth_vision::light::Scope::Everywhere;
    frames(&mut app, 3);
    let lit = drawn_light(&mut app);
    assert_ne!(
        lit.ambient, lit.without_floor,
        "the light is under the world's"
    );

    ui(&mut app).options.rynthsuite = false;
    // The eye settles on the light gone.
    frames(&mut app, 60);
    let lit = drawn_light(&mut app);
    assert_eq!(lit.ambient, lit.without_floor);
    let ring = turned(&mut app, RING, false, "vision-suite-off");
    let marked = turned(&mut app, MARKERS, false, "vision-suite-off");
    assert!(
        ring.max(marked) < still + 1_000,
        "{ring} and {marked} over {still}"
    );
}
