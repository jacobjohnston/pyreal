//! Explore mode: the world with no server and no body, flown through and left again.

use std::sync::Arc;

use super::*;
use crate::explore::{Ask, ExploreStart, Key};
use crate::scene::SceneConfig;
use crate::sim_present::SimPresentation;

/// Behaviour: none (Pyreal's own: explore mode)
/// Explore mode builds the world round its place with no body, flies the camera at the speed
/// chosen and keeps it above the ground, and its end leaves the scene the next session builds
/// as it was.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads retail dats: --features retail-dats"
)]
fn explore_flies_over_the_ground_and_its_end_leaves_the_next_sessions_scene() {
    let store = Arc::new(pyreal_dat::testing::open_store().expect("retail dats"));
    let dat_dir = pyreal_dat::testing::dat_dir();
    let mut app = App::<NullShell>::bring_up_with_store(
        Config {
            headless: true,
            connect: false,
            sound: false,
            dat_dir: dat_dir.clone(),
            ..Config::default()
        },
        Some(store),
        |_| Ok(Platform::headless(64, 64)),
        |_, _, _, _| Ok(Box::new(SimPresentation::new(64, 64))),
    )
    .expect("bring-up");
    let mut shell = NullShell;
    app.start_shell(&mut shell).expect("the shell starts");
    // As the screens before the world leave it: the next session's scene, with a body.
    let session_scene = SceneConfig {
        character: true,
        ..SceneConfig::default()
    };
    app.defer_static_scene(session_scene);

    let place = crate::explore::read_place("0xA9B40017 [84 7.1 94] 1 0 0 0").unwrap();
    app.begin_explore(
        &mut shell,
        &ExploreStart {
            dat_dir,
            classic_dat_dir: None,
            era: None,
            place,
        },
    )
    .expect("explore begins");
    assert!(app.exploring());
    let ws = app.world.as_ref().expect("a world");
    assert!(ws.character.is_none(), "no body");
    let start = crate::explore::camera_place(ws).expect("the camera's place");
    assert_eq!(start.cell.0 >> 16, 0xA9B4);

    // North at the fastest speed for three seconds, then down into the ground.
    app.explore_ask(Ask::Speed(10));
    app.explore_key(Key::Forward, true);
    for _ in 0..90 {
        app.frame(&mut shell);
    }
    app.explore_key(Key::Forward, false);
    app.explore_key(Key::Down, true);
    for _ in 0..60 {
        app.frame(&mut shell);
    }
    let view = app.explore_view().expect("the overlay's view");
    assert_eq!(view.speed, 1000.0);
    let ws = app.world.as_ref().expect("a world");
    let there = crate::explore::camera_place(ws).expect("the camera's place");
    assert!(
        (there.cell.0 >> 16) & 0xFF > 0xB4 + 10,
        "kilometres north: {:#010X}",
        there.cell.0
    );
    assert!(
        (view.height - crate::explore::ROOM).abs() < 0.01,
        "held at its room above the ground: {}",
        view.height
    );

    app.end_explore(&mut shell);
    assert!(!app.exploring());
    assert!(app.world.is_none(), "the world goes");
    assert_eq!(app.scene_config, Some(session_scene));
    assert_eq!(app.pending_scene, Some(session_scene));
}

/// Behaviour: none (Pyreal's own: explore mode's map)
/// A place picked on the map moves the camera there at the height it stood over the ground, and
/// the window follows it; the clouds asked for are the world's.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads retail dats: --features retail-dats"
)]
fn a_place_picked_on_the_map_moves_the_camera_there_and_the_clouds_follow_the_overlay() {
    let store = Arc::new(pyreal_dat::testing::open_store().expect("retail dats"));
    let dat_dir = pyreal_dat::testing::dat_dir();
    let mut app = App::<NullShell>::bring_up_with_store(
        Config {
            headless: true,
            connect: false,
            sound: false,
            dat_dir: dat_dir.clone(),
            ..Config::default()
        },
        Some(store),
        |_| Ok(Platform::headless(64, 64)),
        |_, _, _, _| Ok(Box::new(SimPresentation::new(64, 64))),
    )
    .expect("bring-up");
    let mut shell = NullShell;
    app.start_shell(&mut shell).expect("the shell starts");
    app.begin_explore(
        &mut shell,
        &ExploreStart {
            dat_dir,
            ..ExploreStart::default()
        },
    )
    .expect("explore begins");
    for _ in 0..3 {
        app.frame(&mut shell);
    }
    let before = app.explore_view().expect("the overlay's view");
    // Yaraq, 21.5S 1.8W.
    app.explore_ask(Ask::Go(-21.5, -1.8));
    for _ in 0..3 {
        app.frame(&mut shell);
    }
    let view = app.explore_view().expect("the overlay's view");
    let (ns, ew) = view.map_at.expect("on the map");
    assert!(
        (ns + 21.5).abs() < 0.01 && (ew + 1.8).abs() < 0.01,
        "at Yaraq: {ns} {ew}"
    );
    assert!(
        (view.height - before.height.max(crate::explore::EYES)).abs() < 0.5,
        "as high over the ground: {} then {}",
        before.height,
        view.height
    );
    let ws = app.world.as_ref().expect("a world");
    let place = crate::explore::camera_place(ws).expect("the camera's place");
    assert_eq!(
        Some(place.cell.landblock().0),
        ws.viewer_block().map(crate::report::block_id),
        "the window follows the camera"
    );
    app.explore_ask(Ask::Clouds(Some(0.0)));
    assert_eq!(app.explore_view().unwrap().clouds, Some(0.0));
    app.explore_ask(Ask::Clouds(None));
    assert_eq!(app.explore_view().unwrap().clouds, None);
}

/// A front end that keeps the waypoint commands it is handed.
#[derive(Debug, Default)]
struct Waypoints(Vec<pyreal_client_model::cmd::waypoint::WaypointCommand>);

impl Shell for Waypoints {
    type Hud = crate::shell::PlainHud;
    type Present = dyn crate::present::Presentation;
    fn waypoint_command(
        &mut self,
        command: pyreal_client_model::cmd::waypoint::WaypointCommand,
    ) -> Option<String> {
        self.0.push(command);
        Some(String::new())
    }
}

/// Behaviour: none (Pyreal's own: `@wp`)
/// A typed `@wp` and `@wp here` hand the interface a waypoint where the viewer stands, and
/// `@wp target` with nothing selected hands it nothing.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads retail dats: --features retail-dats"
)]
fn wp_hands_the_interface_a_waypoint_where_the_viewer_stands() {
    use pyreal_client_model::cmd::waypoint::WaypointCommand;
    let store = Arc::new(pyreal_dat::testing::open_store().expect("retail dats"));
    let dat_dir = pyreal_dat::testing::dat_dir();
    let mut app = App::<Waypoints>::bring_up_with_store(
        Config {
            headless: true,
            connect: false,
            sound: false,
            dat_dir: dat_dir.clone(),
            ..Config::default()
        },
        Some(store),
        |_| Ok(Platform::headless(64, 64)),
        |_, _, _, _| Ok(Box::new(SimPresentation::new(64, 64))),
    )
    .expect("bring-up");
    let mut shell = Waypoints::default();
    app.start_shell(&mut shell).expect("the shell starts");
    // Holtburg: 84 metres east and 7.1 north into 0xA9B4, 42.1N 33.6E.
    let place = crate::explore::read_place("0xA9B40017 [84 7.1 94] 1 0 0 0").unwrap();
    app.begin_explore(
        &mut shell,
        &ExploreStart {
            dat_dir,
            classic_dat_dir: None,
            era: None,
            place,
        },
    )
    .expect("explore begins");
    app.frame(&mut shell);
    let line = |text: &str| pyreal_client_contract::UiRequest::ChatLine {
        window: 1,
        text: text.into(),
    };
    app.submit_requests(vec![
        line("/wp"),
        line("@wp target"),
        line("@WP here The square"),
    ]);
    app.frame(&mut shell);
    let (ns, ew) = (42.05 + 7.1 / 240.0, 33.25 + 84.0 / 240.0);
    let names: Vec<_> = shell
        .0
        .iter()
        .map(|c| match c {
            WaypointCommand::Set { ns: n, ew: e, name } => {
                assert!((n - ns).abs() < 1e-3 && (e - ew).abs() < 1e-3, "{n} {e}");
                name.clone()
            }
            other => panic!("a set waypoint: {other:?}"),
        })
        .collect();
    assert_eq!(names, [None, Some("The square".to_owned())]);
}

/// Ported from Dereth f6487aaff.
/// The date and the time the map shows are in the HUD from the first frame with a world, read
/// from the clock the sky runs on, and follow the server's time from the frame after it arrives.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads retail dats: --features retail-dats"
)]
fn the_huds_date_and_time_are_the_worlds_clock_from_the_first_frame() {
    let store = Arc::new(pyreal_dat::testing::open_store().expect("retail dats"));
    let dat_dir = pyreal_dat::testing::dat_dir();
    let mut app = App::<NullShell>::bring_up_with_store(
        Config {
            headless: true,
            connect: false,
            sound: false,
            dat_dir: dat_dir.clone(),
            ..Config::default()
        },
        Some(store),
        |_| Ok(Platform::headless(64, 64)),
        |_, _, _, _| Ok(Box::new(SimPresentation::new(64, 64))),
    )
    .expect("bring-up");
    let mut shell = NullShell;
    app.start_shell(&mut shell).expect("the shell starts");
    let place = crate::explore::read_place("0xA9B40017 [84 7.1 94] 1 0 0 0").unwrap();
    app.begin_explore(
        &mut shell,
        &ExploreStart {
            dat_dir,
            classic_dat_dir: None,
            era: None,
            place,
        },
    )
    .expect("explore begins");
    assert_eq!(app.hud.game_date_time, None, "nothing has run a frame yet");
    app.frame(&mut shell);
    let clock = |app: &App<NullShell>| {
        app.world
            .as_ref()
            .and_then(crate::world_state::WorldState::game_date_time)
    };
    let first = clock(&app);
    assert!(first.is_some(), "the world's clock names a day and an hour");
    assert_eq!(app.hud.game_date_time, first);
    // The server's time arrives. The HUD syncs before the world steps its clock, so the frame
    // after shows it.
    app.timer.set_time(&*app.clock, 1.0e6);
    app.frame(&mut shell);
    app.frame(&mut shell);
    assert_ne!(app.hud.game_date_time, first, "the server's day");
    assert_eq!(app.hud.game_date_time, clock(&app));
    // Day or night and the time until it changes come off the same clock.
    let day = app
        .world
        .as_ref()
        .and_then(crate::world_state::WorldState::day_clock);
    assert!(day.is_some());
    assert_eq!(app.hud.day_clock, day);
}
