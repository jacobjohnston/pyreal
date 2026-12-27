//! With Landscape Smoothing on, the target reticule, the selection's marks and the name over an
//! object stand on it as it is drawn, whichever of it and the player the drawn ground raises
//! more, and so do marks and labels at places on the land and the water. Fixture: the retail dats and a graphics device.

use glam::Vec3 as V;
use pyreal_client::app::App;
use pyreal_client_contract::target::Projection;
use pyreal_client_runtime::app::PlaceMark;
use pyreal_primitives::{Frame, Position, Quat, Vec3};

use super::held_lift::{body, lift, shore, stand, CELL, CREATURE, PLAYER, SHORE};
use crate::common::gpu_lock;

const WIDTH: u32 = 640;
const HEIGHT: u32 = 480;

/// Where render-space `at` stands on screen, raised by `up`, through the camera the last frame was
/// drawn with.
#[allow(clippy::cast_precision_loss)]
fn drawn_at(app: &App, at: V, up: f32) -> glam::Vec2 {
    let (w, h) = (WIDTH as f32, HEIGHT as f32);
    let r = app.renderer();
    let offset = r.bridge.as_ref().expect("a bridge").offset();
    let ws = app.world_state().expect("a world");
    let fov = r.look.fov_y(WIDTH, HEIGHT);
    let mut camera = pyreal_scene::bridge::camera(&ws.camera.frame(), offset, fov, 1000.0, None);
    camera.position = r.eye().expect("a frame drawn");
    let q = camera
        .view_projection(w / h)
        .project_point3(at + offset + V::Z * up);
    glam::Vec2::new((q.x + 1.0) * 0.5 * w, (1.0 - q.y) * 0.5 * h)
}

/// The player stands at `me` and the target at `it`: each mark on the target is where its body is
/// drawn. The two bodies' lifts.
fn marks_stand_on_the_target(me: Vec3, it: Vec3) -> (f32, f32) {
    let mut app = shore(WIDTH, HEIGHT);
    body(&mut app, CREATURE, 1.0, it);
    stand(&mut app, me);
    let up = lift(&app, CREATURE);
    let ws = app.world_state().expect("a world");
    let o = &ws.objects[&CREATURE];
    let centre = o
        .sim
        .driver
        .borrow()
        .part_array
        .setup
        .as_ref()
        .expect("a setup")
        .selection_sphere
        .center;
    let feet = V::new(o.frame.origin.x, o.frame.origin.y, o.frame.origin.z);
    let r = app.renderer();

    let body = drawn_at(&app, feet + V::Z * centre.z, up);
    let (x, y) = r.target_origin(CREATURE, Some(ws)).expect("in view");
    #[allow(clippy::cast_precision_loss)]
    let origin = glam::Vec2::new(x as f32, y as f32);

    let sphere = drawn_at(&app, feet + V::new(centre.x, centre.y, centre.z), up);
    let Some(Projection::OnScreen((l, t, rt, b))) = r.target_projection(CREATURE, Some(ws)) else {
        panic!("the target is on screen");
    };
    #[allow(clippy::cast_precision_loss)]
    let reticule = glam::Vec2::new((l + rt) as f32, (t + b) as f32) * 0.5;

    let top = ws.name_top(CREATURE).expect("a name's place");
    let head = drawn_at(&app, V::new(top.x, top.y, top.z), up);
    let (x, y, _) = r.target_top(CREATURE, Some(ws)).expect("in view");
    let name = glam::Vec2::new(x, y);

    let marks = [
        ("the reticule", reticule, sphere),
        ("the selection's origin", origin, body),
        ("the name", name, head),
    ];
    let mine = lift(&app, PLAYER);
    for (what, at, drawn) in marks {
        eprintln!(
            "player up {mine:.3} m, target up {up:.3} m: {what} at {at:.1}, drawn {drawn:.1}"
        );
    }
    for (what, at, drawn) in marks {
        assert!(
            at.distance(drawn) < 2.0,
            "{what} is at {at} and the target's own place is drawn at {drawn}"
        );
    }
    (mine, up)
}

/// Dry ground a few steps along from [`SHORE`], barely raised.
const BANK: Vec3 = Vec3::new(SHORE.x, SHORE.y + 5.0, 0.0);

#[test]
fn the_reticule_and_the_name_stand_on_a_target_the_drawn_ground_raises_less_than_the_player() {
    let _gpu = gpu_lock();
    let (me, it) = marks_stand_on_the_target(SHORE, BANK);
    assert!(
        me - it > 0.2,
        "the player is raised {me} m, the target {it} m"
    );
}

#[test]
fn the_reticule_and_the_name_stand_on_a_target_the_drawn_ground_raises_more_than_the_player() {
    let _gpu = gpu_lock();
    let away = Vec3::new(SHORE.x, SHORE.y - 5.0, 0.0);
    let (me, it) = marks_stand_on_the_target(away, SHORE);
    assert!(
        it - me > 0.2,
        "the player is raised {me} m, the target {it} m"
    );
}

/// A label at a place, or over a creature, falls on the screen where what is there is drawn, from a
/// player the drawn ground raises: on the bank, on the wet sand retail sinks a body into, on the
/// water over a wading body's feet, and over the creature's head.
#[test]
fn a_mark_at_a_place_stands_on_the_ground_and_the_water_as_drawn() {
    let _gpu = gpu_lock();
    let mut app = shore(WIDTH, HEIGHT);
    let near = Vec3::new(SHORE.x, SHORE.y + 3.0, SHORE.z);
    body(&mut app, CREATURE, 1.0, near);
    stand(&mut app, SHORE);
    let up = app.renderer().eye_lift();
    assert!(up > 0.2, "the camera is raised {up} m with the player");
    let place = |at: Vec3| Position {
        cell: CELL,
        frame: Frame::new(at, Quat::IDENTITY),
    };
    let head = Vec3::new(near.x, near.y, near.z + 2.2);
    let wading = Vec3::new(SHORE.x - 6.0, SHORE.y + 5.0, -0.45);
    let marks = [
        ("the bank", BANK, None, 0.0),
        ("the wet sand", near, None, 0.445),
        ("the water", wading, None, 0.45),
        ("the creature", head, Some(CREATURE), lift(&app, CREATURE)),
    ];
    for (what, at, of, up) in marks {
        let drawn = drawn_at(&app, V::new(at.x, at.y, at.z), up);
        let (x, y) = app
            .screen_point(&PlaceMark::on(&place(at), of))
            .expect("in view");
        eprintln!("{what}: at ({x:.1}, {y:.1}), drawn {drawn:.1}");
        assert!(
            glam::Vec2::new(x, y).distance(drawn) < 2.0,
            "{what}: the mark is at ({x}, {y}) and its place is drawn at {drawn}"
        );
    }
}
