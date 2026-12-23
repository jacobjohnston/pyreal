//! A use sent while the player still holds something, let go once the server walks them there: the
//! walk goes on to the thing, as in retail. A movement key let go only leaves its list, and under
//! Horizon's camera a mouse button let go tells the server nothing, whatever the retail client's
//! `Input.UseMouseTurning` was left at: Empyrean and ACE cancel a use on a MoveToState. Fixture:
//! `far_pickup`'s, with a socket-free endpoint.

use super::far_pickup::{
    character, key, player_steered_with_item, press_pick_up, server_approach, walk_out,
};
use crate::common::sim_app::{frames, position};

use pyreal_client::app::App;
use pyreal_client_runtime::actions::movement::action;
use pyreal_client_runtime::orbit::{MovementMode, OrbitSettings};
use pyreal_primitives::{ObjectId, Position};

fn attach_endpoint(app: &mut App) {
    let mut net = pyreal_client_runtime::net::ClientNetwork::new(
        "127.0.0.1:19000",
        7304,
        "use-then-let-go",
        "unused",
        0,
    )
    .unwrap();
    net.session.transport.add_connection(
        0xB,
        0,
        1,
        0xDEAD_BEEF,
        0x1234_5678,
        Some("127.0.0.1:19000".parse().unwrap()),
    );
    app.attach_replay_network(net).expect("no link yet");
    frames(app, 10);
}

/// The player steers under `camera`, an item 15 m away, on a link that counts what is sent.
fn far_item(camera: Option<MovementMode>) -> (App, ObjectId, Position) {
    let (mut app, item, at) = player_steered_with_item(15.0);
    app.ui_context()
        .set_orbit_camera(camera.map(|movement| OrbitSettings {
            movement,
            ..OrbitSettings::default()
        }));
    attach_endpoint(&mut app);
    (app, item, at)
}

fn move_to_states(app: &App) -> u64 {
    app.probe().position_reporter_stats().movement_events
}

/// Uses `item`, whose use is its pickup, and has the server's walk to it begin.
fn use_and_be_walked(app: &mut App, item: ObjectId, at: Position) {
    press_pick_up(app, item);
    server_approach(app, item, at);
    frames(app, 3);
    assert!(character(app).is_moving_to(), "the server's walk began");
}

/// The walk goes on to the item with nothing sent since `sent`, and the body stays there.
fn arrives(app: &mut App, at: &Position, sent: u64, case: &str) {
    assert!(character(app).is_moving_to(), "the walk goes on: {case}");
    let left = walk_out(app, at);
    assert!(left < 1.5, "{left} m from the item: {case}");
    assert_eq!(move_to_states(app), sent, "MoveToStates: {case}");
    let there = position(app);
    frames(app, 60);
    let moved = pyreal_animation::motion::moveto::distance(&there, &position(app));
    assert!(moved < 0.05, "{moved} m on after the walk: {case}");
}

#[test]
fn a_movement_key_let_go_during_the_servers_walk_leaves_the_walk_going() {
    for camera in [
        None,
        Some(MovementMode::Camera),
        Some(MovementMode::Character),
    ] {
        for held in [
            action::MOVE_FORWARD,
            action::MOVE_BACKWARD,
            action::TURN_LEFT,
        ] {
            let case = format!("{held:?} under {camera:?}");
            let (mut app, item, at) = far_item(camera);
            key(&mut app, held, true);
            frames(&mut app, 10);
            use_and_be_walked(&mut app, item, at);
            let sent = move_to_states(&app);
            key(&mut app, held, false);
            frames(&mut app, 3);
            arrives(&mut app, &at, sent, &case);
            app.shutdown();
        }
    }
}

/// With the right button held to look, the left one's second press starts a run and sends the
/// use, and letting it go ends the run.
#[test]
fn a_double_click_with_the_right_button_held_leaves_the_walk_going() {
    for movement in [MovementMode::Camera, MovementMode::Character] {
        let (mut app, item, at) = far_item(Some(movement));
        app.ui_context().orbit_button(true, true);
        frames(&mut app, 10);
        app.ui_context().orbit_button(false, true);
        frames(&mut app, 1);
        use_and_be_walked(&mut app, item, at);
        let sent = move_to_states(&app);
        app.ui_context().orbit_button(false, false);
        frames(&mut app, 3);
        arrives(&mut app, &at, sent, &format!("{movement:?}"));
        app.shutdown();
    }
}

#[test]
fn a_mouse_button_let_go_after_a_use_tells_the_server_nothing_under_horizons_camera() {
    for during_the_walk in [false, true] {
        let (mut app, item, at) = far_item(Some(MovementMode::Camera));
        mouse_turning(&mut app);
        app.ui_context().orbit_button(false, true);
        let sent = move_to_states(&app);
        press_pick_up(&mut app, item);
        if !during_the_walk {
            app.ui_context().orbit_button(false, false);
            frames(&mut app, 3);
        }
        server_approach(&mut app, item, at);
        frames(&mut app, 3);
        if during_the_walk {
            app.ui_context().orbit_button(false, false);
            frames(&mut app, 3);
        }
        let case = format!("during the walk {during_the_walk}");
        arrives(&mut app, &at, sent, &case);
        app.shutdown();
    }
}

/// The game's own camera keeps its mouse turning: the end of it is told.
#[test]
fn the_games_own_camera_still_tells_the_end_of_mouse_turning() {
    let (mut app, _, _) = far_item(None);
    mouse_turning(&mut app);
    let sent = move_to_states(&app);
    app.mouse_look_button(true);
    frames(&mut app, 1);
    app.mouse_look_button(false);
    frames(&mut app, 1);
    assert_eq!(move_to_states(&app), sent + 1);
    app.shutdown();
}

fn mouse_turning(app: &mut App) {
    app.world
        .as_mut()
        .and_then(|w| w.character.as_mut())
        .unwrap()
        .camera
        .prefs
        .use_mouse_turning = true;
}
