//! Whose movement it is: the player's own movement of the character or the camera is noted where
//! it happens, and automation's, nav's and the server's never are.

use super::*;
use crate::frame_hook::{CameraMove, NavKey, NavRequest, PlayerControl};
use pyreal_client_contract::actions::{camera as cam, movement as m, Action};

/// What one frame told the hook of the player: `player_input`, `player_moving`, `player_control`.
type Told = (bool, bool, Option<PlayerControl>);

/// A frame hook that asks for the movement the test sets, and keeps what each frame said of the
/// player.
#[derive(Debug, Default)]
struct Steering {
    next: Vec<NavRequest>,
    seen: Vec<Told>,
}

impl crate::frame_hook::FrameHook for Steering {
    fn step(&mut self, frame: &mut crate::frame_hook::HookFrame<'_>) {
        self.seen.push((
            frame.player_input,
            frame.player_moving,
            frame.player_control,
        ));
        for r in std::mem::take(&mut self.next) {
            frame.nav(r);
        }
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

fn steering(app: &mut App<NullShell>) -> &mut Steering {
    app.frame_hook_mut()
        .and_then(|h| h.as_any_mut().downcast_mut::<Steering>())
        .expect("the steering hook")
}

/// The character in the world at 60 frames a second, under the orbit camera with `orbit`
/// movement or the game's own camera, with the steering hook installed.
fn steered(orbit: Option<crate::orbit::MovementMode>) -> (App<NullShell>, NullShell) {
    let store = std::sync::Arc::new(pyreal_dat::testing::open_store().expect("retail dats"));
    let mut app = App::<NullShell>::bring_up_with_store(
        Config {
            headless: true,
            frames: None,
            connect: false,
            sound: false,
            dat_dir: std::path::PathBuf::from("a directory that does not exist"),
            ..Config::default()
        },
        Some(store),
        |_| {
            let mut p = Platform::headless(64, 64);
            p.clock = Box::new(crate::platform::clock::FixedStepClock::new(1.0 / 60.0));
            Ok(p)
        },
        |_, _, _, _| Ok(Box::new(crate::sim_present::SimPresentation::new(64, 64))),
    )
    .expect("bring-up");
    let mut shell = NullShell;
    app.start_shell(&mut shell).expect("the shell starts");
    app.load_static_scene(crate::scene::SceneConfig {
        landblock: 0xA9B4,
        character: true,
        ..crate::scene::SceneConfig::default()
    })
    .expect("the world loads");
    app.orbit = orbit.map(crate::orbit::OrbitSettings::defaults);
    app.install_frame_hook(Box::new(Steering::default()));
    for _ in 0..10 {
        assert!(app.frame(&mut shell));
    }
    (app, shell)
}

/// `n` frames, and what the hook was told over them.
fn run(app: &mut App<NullShell>, shell: &mut NullShell, n: usize) -> Vec<Told> {
    let from = steering(app).seen.len();
    for _ in 0..n {
        assert!(app.frame(shell));
    }
    steering(app).seen[from..].to_vec()
}

/// What the player's control was over some frames, each told once in order.
fn controls(seen: &[Told]) -> Vec<PlayerControl> {
    let mut out: Vec<PlayerControl> = Vec::new();
    for c in seen.iter().filter_map(|t| t.2) {
        if out.last() != Some(&c) {
            out.push(c);
        }
    }
    out
}

fn body_at(app: &App<NullShell>) -> pyreal_primitives::Vec3 {
    app.world
        .as_ref()
        .and_then(|w| w.character.as_ref())
        .map(crate::character::Character::position)
        .expect("a body")
        .frame
        .origin
}

fn moved(from: pyreal_primitives::Vec3, to: pyreal_primitives::Vec3) -> f32 {
    pyreal_primitives::num::math::hypotf(to.x - from.x, to.y - from.y)
}

/// Automation walking the character while the player has walking on is not the player moving:
/// no frame tells the hook of the player's input, movement or control, and nothing is left held.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn automation_steering_is_not_the_players_movement() {
    let (mut app, mut shell) = steered(Some(crate::orbit::MovementMode::Character));
    // The player turns walking on, as a pad's walk button does: the walk key moves nothing.
    crate::ui_context::UiContext::new(&mut app).orbit_toggle_walk();
    let walk = run(&mut app, &mut shell, 10);
    assert!(app.player_held.is_empty(), "walking is not held movement");
    assert!(walk.iter().all(|t| *t == (false, false, None)), "{walk:?}");
    // Automation holds Forward for 60 frames, then lets go.
    steering(&mut app).next = vec![NavRequest::Hold(NavKey::Forward, true)];
    let mut walked = false;
    for _ in 0..60 {
        assert!(app.frame(&mut shell));
        walked |= app.char_input.forward;
        assert!(
            !app.player_moving(),
            "automation's walk read as the player's"
        );
    }
    steering(&mut app).next = vec![NavRequest::Hold(NavKey::Forward, false)];
    let _ = run(&mut app, &mut shell, 5);
    assert!(walked, "automation's walk never reached the movement input");
    let seen = &steering(&mut app).seen[10..];
    assert!(
        seen.iter().all(|t| *t == (false, false, None)),
        "a frame told the hook the player moved: {seen:?}"
    );
    // The player holds a turn, the right button re-keys it into a sidestep, and both are let go:
    // nothing is left held.
    crate::ui_context::UiContext::new(&mut app).orbit_toggle_walk();
    app.inject_action(Action::begin(m::TURN_LEFT));
    assert!(app.frame(&mut shell));
    assert_eq!(app.player_held, [m::TURN_LEFT]);
    crate::ui_context::UiContext::new(&mut app).orbit_button(true, true);
    assert!(app.frame(&mut shell));
    assert_eq!(
        app.player_held,
        [m::STRAFE_LEFT],
        "the turn went on as a sidestep"
    );
    app.inject_action(Action::end(m::TURN_LEFT));
    assert!(app.frame(&mut shell));
    crate::ui_context::UiContext::new(&mut app).orbit_button(true, false);
    let _ = run(&mut app, &mut shell, 5);
    assert!(
        app.player_held.is_empty(),
        "left held: {:?}",
        app.player_held
    );
    assert!(!app.player_moving());
}

/// The walk key held alone moves nothing, so it is not the player's movement.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn holding_the_walk_key_alone_is_not_the_players_movement() {
    let (mut app, mut shell) = steered(None);
    app.inject_action(Action::begin(m::TOGGLE_RUN_WALK));
    let mut seen = run(&mut app, &mut shell, 60);
    app.inject_action(Action::end(m::TOGGLE_RUN_WALK));
    seen.extend(run(&mut app, &mut shell, 5));
    assert!(controls(&seen).is_empty(), "{seen:?}");
    assert!(app.player_held.is_empty());
}

/// The player's run is told once the character runs, as long as the key is held, and once more
/// when it is let go; then nothing.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn the_players_run_is_told_where_the_character_moves_and_while_the_key_is_held() {
    for orbit in [
        None,
        Some(crate::orbit::MovementMode::Camera),
        Some(crate::orbit::MovementMode::Character),
    ] {
        let (mut app, mut shell) = steered(orbit);
        let from = body_at(&app);
        app.inject_action(Action::begin(m::MOVE_FORWARD));
        let held = run(&mut app, &mut shell, 60);
        assert!(app.char_input.forward, "{orbit:?}: running");
        assert!(moved(from, body_at(&app)) > 1.0, "{orbit:?}: the body ran");
        assert_eq!(
            controls(&held),
            [
                PlayerControl::Moved(m::MOVE_FORWARD, true),
                PlayerControl::Held(m::MOVE_FORWARD)
            ],
            "{orbit:?}"
        );
        assert!(
            held.iter().skip(2).all(|t| t.1),
            "{orbit:?}: moving while held"
        );
        app.inject_action(Action::end(m::MOVE_FORWARD));
        let after = run(&mut app, &mut shell, 10);
        assert_eq!(
            controls(&after),
            [
                PlayerControl::Held(m::MOVE_FORWARD),
                PlayerControl::Moved(m::MOVE_FORWARD, false)
            ],
            "{orbit:?}: held until the key is let go at the movement stage"
        );
        assert_eq!(after.last(), Some(&(false, false, None)), "{orbit:?}");
    }
}

/// The player's run lock is theirs while it is on; automation's never is.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn the_players_run_lock_is_theirs_and_automations_is_not() {
    let (mut app, mut shell) = steered(Some(crate::orbit::MovementMode::Camera));
    // The run lock is a toggle: each press turns it over.
    app.inject_action(Action::begin(m::AUTORUN));
    let on = run(&mut app, &mut shell, 30);
    assert!(app.char_input.auto_run);
    assert_eq!(
        controls(&on),
        [
            PlayerControl::Moved(m::AUTORUN, true),
            PlayerControl::RunLock
        ]
    );
    app.inject_action(Action::begin(m::AUTORUN));
    let off = run(&mut app, &mut shell, 10);
    assert!(!app.char_input.auto_run);
    assert_eq!(
        controls(&off),
        [
            PlayerControl::RunLock,
            PlayerControl::Moved(m::AUTORUN, false)
        ]
    );
    assert_eq!(off.last(), Some(&(false, false, None)));
    // Automation's run lock, on and off.
    steering(&mut app).next = vec![NavRequest::Autorun(true)];
    let mut seen = run(&mut app, &mut shell, 30);
    assert!(app.char_input.auto_run, "automation's run lock is on");
    steering(&mut app).next = vec![NavRequest::Autorun(false)];
    seen.extend(run(&mut app, &mut shell, 10));
    assert!(!app.char_input.auto_run);
    assert!(seen.iter().all(|t| *t == (false, false, None)), "{seen:?}");
}

/// Automation walks, turns, sidesteps, jumps and runs for a minute with no input from the player:
/// no frame tells the hook of the player.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn a_minute_of_automations_walking_turning_and_jumping_is_never_the_players() {
    let (mut app, mut shell) = steered(Some(crate::orbit::MovementMode::Camera));
    let from = body_at(&app);
    let steps: [&[NavRequest]; 10] = [
        &[NavRequest::Hold(NavKey::Forward, true)],
        &[NavRequest::Face(90.0)],
        &[
            NavRequest::Hold(NavKey::Forward, false),
            NavRequest::Hold(NavKey::TurnLeft, true),
        ],
        &[
            NavRequest::Hold(NavKey::TurnLeft, false),
            NavRequest::Hold(NavKey::Jump, true),
        ],
        &[
            NavRequest::Hold(NavKey::Jump, false),
            NavRequest::Heading(200.0),
        ],
        &[
            NavRequest::Hold(NavKey::StrafeRight, true),
            NavRequest::Hold(NavKey::Walk, true),
        ],
        &[
            NavRequest::Hold(NavKey::StrafeRight, false),
            NavRequest::Hold(NavKey::Walk, false),
        ],
        &[NavRequest::Autorun(true)],
        &[NavRequest::Hold(NavKey::Jump, true)],
        &[
            NavRequest::Hold(NavKey::Jump, false),
            NavRequest::Autorun(false),
        ],
    ];
    let mut seen = Vec::new();
    for second in 0..60 {
        if second % 2 == 0 {
            steering(&mut app).next = steps[(second / 2) % steps.len()].to_vec();
        }
        seen.extend(run(&mut app, &mut shell, 60));
    }
    assert!(
        moved(from, body_at(&app)) > 5.0,
        "automation moved the body"
    );
    assert_eq!(seen.len(), 3600);
    assert!(
        seen.iter().all(|t| *t == (false, false, None)),
        "told of the player: {:?}",
        seen.iter().find(|t| **t != (false, false, None))
    );
    assert!(app.player_held.is_empty());
}

/// The server walking the character (as it does to something used) is not the player's movement.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn the_servers_walk_is_not_the_players_movement() {
    let (mut app, mut shell) = steered(Some(crate::orbit::MovementMode::Camera));
    let from = body_at(&app);
    // The server walks the player forward in the peace stance, then stops them.
    let server_motion = |app: &mut App<NullShell>, stamp: u16, forward: u16| {
        let buf = pyreal_protocol::movement::MovementBuffer {
            movement_timestamp: stamp,
            server_control_timestamp: stamp,
            autonomous: false,
            body: pyreal_protocol::movement::MovementBody {
                movement_type: 0,
                motion_flags: 0,
                current_style: 61,
                interpreted: Some(pyreal_protocol::movement::InterpretedMotionState {
                    current_style: Some(61),
                    forward_command: Some(forward),
                    forward_speed: Some(1.0),
                    sidestep_command: None,
                    sidestep_speed: None,
                    turn_command: None,
                    turn_speed: None,
                    actions: Vec::new(),
                }),
                sticky_object: None,
                unhandled: Vec::new(),
            },
        };
        let objects = &app.objects;
        app.world
            .as_mut()
            .expect("a world")
            .dispatch_player_movement(&buf, objects);
    };
    server_motion(&mut app, 2, 5);
    let mut seen = run(&mut app, &mut shell, 120);
    assert!(
        moved(from, body_at(&app)) > 1.0,
        "the server walked the body"
    );
    server_motion(&mut app, 3, 3);
    seen.extend(run(&mut app, &mut shell, 30));
    assert!(controls(&seen).is_empty(), "{seen:?}");
    assert!(seen.iter().all(|t| !t.0 && !t.1), "{seen:?}");
}

/// The player's camera keys, zoom and mouse drag are theirs; a click with the look button, which
/// moves the pointer less than a drag, is not.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn the_players_camera_is_theirs_and_a_click_is_not() {
    for orbit in [None, Some(crate::orbit::MovementMode::Camera)] {
        let (mut app, mut shell) = steered(orbit);
        app.inject_action(Action::begin(cam::ROTATE_LEFT));
        let turning = run(&mut app, &mut shell, 30);
        app.inject_action(Action::end(cam::ROTATE_LEFT));
        let let_go = run(&mut app, &mut shell, 5);
        assert_eq!(
            controls(&turning),
            [PlayerControl::Camera(CameraMove::Turned)],
            "{orbit:?}: the camera key held"
        );
        assert_eq!(let_go.last(), Some(&(false, false, None)), "{orbit:?}");
        // The wheel's zoom is a press and a release of the zoom action.
        app.inject_action(Action::begin(cam::ZOOM_IN));
        app.inject_action(Action::end(cam::ZOOM_IN));
        let zoomed = run(&mut app, &mut shell, 5);
        assert_eq!(
            controls(&zoomed),
            [PlayerControl::Camera(CameraMove::Zoomed)],
            "{orbit:?}: the wheel"
        );
        // A click: the look button down, the pointer a pixel off, the button up.
        app.mouse_look_button(true);
        app.cursor_moved(30.0, 30.0);
        app.cursor_moved(31.0, 30.0);
        let clicked = run(&mut app, &mut shell, 3);
        app.mouse_look_button(false);
        assert!(controls(&clicked).is_empty(), "{orbit:?}: {clicked:?}");
        // A drag.
        app.mouse_look_button(true);
        app.cursor_moved(30.0, 30.0);
        for x in 1..=10 {
            app.cursor_moved(30.0 + f64::from(x) * 3.0, 30.0);
        }
        let dragged = run(&mut app, &mut shell, 3);
        app.mouse_look_button(false);
        assert_eq!(
            controls(&dragged),
            [PlayerControl::Camera(CameraMove::Turned)],
            "{orbit:?}: the drag"
        );
        let after = run(&mut app, &mut shell, 3);
        assert!(controls(&after).is_empty(), "{orbit:?}: {after:?}");
    }
}

/// Automation waits for movement and not for the camera, so movement in the same frame as a
/// camera key is what the hook is told, pressed or held.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn movement_is_told_before_the_camera() {
    let (mut app, mut shell) = steered(None);
    app.inject_action(Action::begin(cam::ROTATE_LEFT));
    app.inject_action(Action::begin(m::MOVE_FORWARD));
    let seen = run(&mut app, &mut shell, 20);
    assert_eq!(
        controls(&seen),
        [
            PlayerControl::Moved(m::MOVE_FORWARD, true),
            PlayerControl::Held(m::MOVE_FORWARD)
        ]
    );
}

/// Turning the character with the mouse is the player's movement; turning only the camera is not.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn turning_the_character_with_the_mouse_is_the_players_movement() {
    for steers in [false, true] {
        let (mut app, mut shell) = steered(Some(crate::orbit::MovementMode::Character));
        // The right button steers the character; the left one only holds the camera.
        app.orbit_keys.buttons = (!steers, steers);
        app.mouse_look_button(true);
        app.cursor_moved(30.0, 30.0);
        let mut seen = Vec::new();
        for x in 1..=20 {
            app.cursor_moved(30.0 + f64::from(x) * 6.0, 30.0);
            seen.extend(run(&mut app, &mut shell, 1));
        }
        let told = controls(&seen);
        assert_eq!(
            told.contains(&PlayerControl::Steered),
            steers,
            "{steers}: {told:?}"
        );
        assert!(!told.is_empty(), "{steers}");
        // Steering is no movement a journey or a plugin gives way to.
        assert!(seen.iter().all(|t| !t.0 && !t.1), "{seen:?}");
    }
}

/// Under Classic the view comes round after a fast mouse: not far behind the character it turns with
/// the right button, and further when the left one sends it round them.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn classic_s_view_comes_after_the_mouse_and_stays_near_behind_a_character_it_turns() {
    use crate::orbit::MovementMode;
    let behind = |movement, steers: bool| {
        let (mut app, mut shell) = steered(Some(movement));
        app.orbit_keys.buttons = (!steers, steers);
        app.mouse_look_button(true);
        app.cursor_moved(30.0, 30.0);
        for x in 1..=20 {
            app.cursor_moved(30.0 + f64::from(x) * 20.0, 30.0);
            run(&mut app, &mut shell, 1);
        }
        let world = app.world.as_ref().expect("a world");
        let orbit = &world.character.as_ref().expect("a body").camera.orbit;
        ((orbit.movement_heading(false) - orbit.facing_degrees() + 540.0).rem_euclid(360.0) - 180.0)
            .abs()
    };
    let turning = behind(MovementMode::Classic, true);
    let round = behind(MovementMode::Classic, false);
    let quick = behind(MovementMode::Character, true);
    assert!((25.0..45.0).contains(&turning), "{turning}");
    assert!(round > turning + 10.0, "{round}, turning them {turning}");
    assert!(quick < 15.0, "{quick}");
}

/// Each control says what the player did, for automation's log.
#[test]
fn each_control_says_what_the_player_did() {
    assert_eq!(
        PlayerControl::Moved(m::MOVE_FORWARD, true).describe(),
        "you moved forward"
    );
    assert_eq!(
        PlayerControl::Moved(m::AUTORUN, true).describe(),
        "you turned the run lock on"
    );
    assert_eq!(
        PlayerControl::Held(m::STRAFE_LEFT).describe(),
        "you are holding Strafe Left"
    );
    assert_eq!(
        PlayerControl::Camera(CameraMove::Turned).describe(),
        "you turned the camera"
    );
    assert_eq!(
        PlayerControl::Steered.describe(),
        "you turned your character with the mouse"
    );
    assert!(!PlayerControl::Steered.is_camera());
}
