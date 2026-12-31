//! A face changed on the creation screen: the figure keeps its pose and is drawn in its last face
//! until the new one has its detail.
//! Fixture: an offline headless `App` over the retail dats with the creation screen up; no link.

#![cfg(gpu)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use pyreal_client::app::App;
use pyreal_client_contract::overlay::PreviewSpace;
use pyreal_client_runtime::config::Config;
use pyreal_engine::world::FACE_GRACE;
use pyreal_horizon::ui::creation::{Creation, Step};

use crate::common::gpu_lock;

/// Chooses one part of the face.
type Set = fn(&mut Creation, i32);

fn creation(app: &mut App) -> &mut Creation {
    app.shell_mut()
        .horizon_mut()
        .expect("the interface is up")
        .ui
        .pregame
        .creation
        .as_mut()
        .expect("creating")
}

/// The figure's animation frame, and whether it still wears its last face.
fn figure(app: &mut App) -> (u32, bool) {
    let space = app
        .renderer_mut()
        .preview_mut(PreviewSpace::CharGen)
        .expect("the figure's space");
    assert_eq!(space.object_count(), 1);
    (space.curr_frame_number(0), space.waits(0))
}

/// Draws until each face asked for has its detail and the figure wears the one last chosen. On a
/// slow machine the figure may wear it before it has its detail, so both are waited for.
fn settle(app: &mut App) {
    let began = Instant::now();
    loop {
        assert!(app.frame());
        if app.renderer().loader.faces_waiting() == 0 && !figure(app).1 {
            return;
        }
        // Past this the detail of faces out of sight is let go.
        assert!(
            began.elapsed().as_secs_f64() < FACE_GRACE,
            "the new face never came"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn a_new_face_is_shown_whole_and_the_figure_keeps_its_pose() {
    let _gpu = gpu_lock();
    let scratch = pyreal_dat::testing::ScratchDir::new("creation-face").expect("a folder");
    let mut app = App::new(Config {
        headless: true,
        width: 800,
        height: 500,
        sound: false,
        ui: true,
        dat_dir: pyreal_dat::testing::dat_dir(),
        overlay_dat_dir: Some(scratch.path().join("overlay")),
        preferences_file: scratch.path().join("prefs.ini"),
        ..Default::default()
    })
    .expect("a headless App over the retail dats");
    app.start_shell().expect("the shell starts");
    let source = pyreal_ui_logic::chargen::load(&Arc::clone(&app.store)).expect("creation tables");
    let mut c = Creation::new(
        std::rc::Rc::clone(&source.world),
        std::rc::Rc::new(source.texts.clone()),
        true,
        0,
    );
    c.step = Step::Appearance;
    let ui = &mut app.shell_mut().horizon_mut().expect("the interface").ui;
    ui.screen = pyreal_horizon::ui::Screen::Creation;
    ui.pregame.creation = Some(c);
    // The screen rolls a face of its own as it opens.
    assert!(app.frame());
    let state = &mut creation(&mut app).state;
    state.choose_heritage(&source.world, 1);
    state.choose_gender(&source.world, 1);
    (state.eyes_strip, state.nose_strip, state.mouth_strip) = (0, 0, 0);
    settle(&mut app);

    let strips: [(&str, Set); 3] = [
        ("mouth", |c, v| c.state.mouth_strip = v),
        ("eyes", |c, v| c.state.eyes_strip = v),
        ("nose", |c, v| c.state.nose_strip = v),
    ];
    for (name, set) in strips {
        // Well before the idle loops round.
        while !(5..20).contains(&figure(&mut app).0) {
            assert!(app.frame());
        }
        let (pose, waits) = figure(&mut app);
        assert!(!waits, "{name}: at rest");
        set(creation(&mut app), 5);
        assert!(app.frame());
        let (after, waits) = figure(&mut app);
        assert!(waits, "{name}: the last face until the new one is ready");
        assert!(
            after >= pose,
            "{name}: the pose went on ({pose} to {after})"
        );
        settle(&mut app);

        // Known now: back and forth at once.
        for v in [0, 5] {
            set(creation(&mut app), v);
            assert!(app.frame());
            assert!(!figure(&mut app).1, "{name} {v}: seen before");
        }

        // A quick run ends on the last one chosen.
        for v in 6..12 {
            set(creation(&mut app), v);
            assert!(app.frame());
        }
        settle(&mut app);
        set(creation(&mut app), 11);
        assert!(app.frame());
        assert!(!figure(&mut app).1, "{name}: the last one is worn");
    }
}
