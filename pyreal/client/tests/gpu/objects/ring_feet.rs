//! The rings on the ground keep with the body they are laid round as it is drawn: the selection's
//! round the player and round a creature, the waypoint's and the place the radar's rings are laid
//! round, running at a frame rate well over the physics ticks', on land Landscape Smoothing raises.
//! Fixture: the retail dats and a graphics device.

use glam::Vec3 as V;
use pyreal_client::app::App;
use pyreal_client_contract::actions::{names, Action};
use pyreal_client_contract::overlay::{GroundMarker, OverlaySpace, OverlayTexture, WaypointRing};
use pyreal_client_runtime::orbit::{MovementMode, OrbitSettings};
use pyreal_client_runtime::platform::clock::FixedStepClock;
use pyreal_primitives::{ObjectId, Vec3};

use super::held_lift::{body, shore, stand, CREATURE, PLAYER, SHORE};
use crate::common::gpu_lock;

/// Frames a second, against physics' thirty ticks.
const FPS: f64 = 240.0;

/// The ring's picture is not read here.
fn select(app: &mut App, object: ObjectId) {
    app.renderer_mut().set_ground_markers(&[GroundMarker {
        object,
        texture: OverlayTexture {
            space: OverlaySpace::Local,
            key: 1,
        },
        uv: [0.0, 0.0, 1.0, 1.0],
        tint: u32::MAX,
        scale: 1.25,
        turn: 0.0,
    }]);
}

/// Where `id`'s root part's instance is drawn less where the root part stands over the feet: the
/// feet as drawn, whatever the animation does.
fn drawn_feet(app: &App, id: ObjectId) -> V {
    let ws = app.world_state().expect("a world");
    let bridge = app.renderer().bridge.as_ref().expect("a bridge");
    let number = bridge.number_of(id).expect("it is drawn");
    let (root, feet) = match ws.character.as_ref().filter(|_| id == PLAYER) {
        Some(c) => {
            let f = c.render_frame().origin;
            let d = c.drawn_offset();
            let feet = V::new(f.x + d.x, f.y + d.y, f.z + d.z);
            (c.driver().part_array.parts[0].pos.origin, feet)
        }
        None => {
            let f = ws.objects[&id].frame.origin;
            let parts = ws.server_object_part_frames(id).expect("its parts");
            (parts[0].origin, V::new(f.x, f.y, f.z))
        }
    };
    let root = V::new(root.x, root.y, root.z);
    let over = root - feet;
    let at = app
        .renderer()
        .engine
        .scene
        .instances()
        .filter(|(_, i)| i.object == number)
        .map(|(_, i)| V::from(i.transform.translation))
        .min_by(|a, b| {
            let off = |p: &V| (*p - root - bridge.offset()).truncate().length();
            off(a).total_cmp(&off(b))
        })
        .expect("a drawn part");
    at - over
}

/// A second of frames, and the farthest each of the rings asked for is from the feet of the body
/// it is laid round, as drawn: the selection's, the waypoint's and the radar's (the place they are
/// laid round, as the interface is not up to ask for them).
fn farthest(app: &mut App, selected: ObjectId) -> [f32; 3] {
    let mut most = [0.0_f32; 3];
    let (mut first, mut last) = (None, V::ZERO);
    for _ in 0..240 {
        assert!(app.frame());
        let (it, me) = (drawn_feet(app, selected), drawn_feet(app, PLAYER));
        first.get_or_insert(it);
        last = it;
        let bridge = app.renderer().bridge.as_ref().expect("a bridge");
        let r = &app.renderer().engine.renderer;
        let (ring, _) = r.selection.ring.expect("the selection is ringed");
        let waypoint = r.waypoint.expect("the waypoint's ring").at;
        let range = bridge
            .player_feet(app.world_state().expect("a world"))
            .expect("a body");
        for (m, d) in
            most.iter_mut()
                .zip([ring.distance(it), waypoint.distance(me), range.distance(me)])
        {
            *m = m.max(d);
        }
    }
    let ran = last.distance(first.expect("frames"));
    assert!(ran > 2.0, "it ran {ran} m");
    most
}

#[test]
fn the_rings_keep_with_a_running_body_as_it_is_drawn() {
    let _gpu = gpu_lock();
    let mut app = shore(320, 240);
    app.start_shell().expect("the input shell starts");
    body(
        &mut app,
        CREATURE,
        1.0,
        Vec3::new(SHORE.x - 3.0, SHORE.y, 0.0),
    );
    stand(&mut app, SHORE);
    app.clock = Box::new(FixedStepClock::new(1.0 / FPS));
    app.orbit = Some(OrbitSettings::defaults(MovementMode::ALL[0]));
    let r = app.renderer_mut();
    r.set_waypoint_ring(Some(WaypointRing {
        bearing: 0.0,
        radius: 1.6,
        camera_height: None,
    }));

    let forward = names::action_for_enum_name("MovementForward").expect("a shipped name");
    app.inject_action(Action::begin(forward));
    select(&mut app, PLAYER);
    for _ in 0..60 {
        assert!(app.frame());
    }
    let own = farthest(&mut app, PLAYER);
    eprintln!("the player's own rings are at most {own:.4?} m from their drawn feet");

    app.probe_mut().world_state_mut().expect("a world").objects[&CREATURE]
        .sim
        .driver
        .borrow_mut()
        .move_to_interpreted_state(
            &pyreal_animation::motion::interp::InterpretedMotionState {
                forward_command: pyreal_animation::MotionCommand::RUN_FORWARD,
                forward_speed: 2.5,
                ..Default::default()
            },
            false,
        );
    select(&mut app, CREATURE);
    for _ in 0..60 {
        assert!(app.frame());
    }
    let other = farthest(&mut app, CREATURE);
    eprintln!(
        "the creature's ring is at most {:.4} m from its drawn feet",
        other[0]
    );

    for (what, d) in [
        ("the selection's ring round the player", own[0]),
        ("the waypoint's ring", own[1]),
        ("the radar's rings", own[2]),
        ("the selection's ring round a creature", other[0]),
    ] {
        assert!(d < 0.002, "{what} is up to {d} m from the feet as drawn");
    }

    // Selection Highlight's answer reaches the frame, and the next one puts the marks back.
    for marked in [false, true] {
        app.renderer_mut().set_selection_marked(marked);
        assert!(app.frame());
        let selection = app.renderer().engine.renderer.selection;
        assert_eq!(selection.unmarked, !marked);
        assert!(selection.selected.is_some(), "it stays selected");
    }
}
