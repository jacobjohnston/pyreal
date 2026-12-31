//! A Police Box a server makes comes through its portal and goes the same way when the server
//! deletes it; one already there stands at once. Fixture: the February 2005 dats, which have the
//! box's setup, a graphics device, and a pack holding one triangle for the box.

use std::time::Duration;

use pyreal_client::app::App;
use pyreal_client_runtime::config::Config;
use pyreal_client_runtime::scene::SceneConfig;
use pyreal_engine::appear::ARRIVAL_QUIET;
use pyreal_engine::police_box::{Look, COMES, SETUP};
use pyreal_primitives::ObjectId;

use super::appear::{create, delete, frames_until};
use crate::common::gpu_lock;

fn look(app: &App, id: ObjectId) -> Option<Look> {
    app.renderer().bridge.as_ref()?.box_look(id)
}

fn number(app: &App, id: ObjectId) -> Option<u32> {
    app.renderer().bridge.as_ref()?.number_of(id)
}

#[test]
fn a_servers_box_comes_when_it_is_made_and_goes_when_it_is_deleted() {
    let _gpu = gpu_lock();
    let dir = super::pack_models::pack(SETUP.0);
    let mut app = App::new(Config {
        headless: true,
        width: 320,
        height: 240,
        sound: false,
        ui: false,
        dat_dir: pyreal_dat::testing::classic_dat_dir().expect("the February 2005 dats"),
        base_pack: Some(dir.clone()),
        ..Default::default()
    })
    .expect("a headless App over the 2005 dats");
    app.load_static_scene(SceneConfig {
        character: true,
        land_radius: 1,
        scenery_radius: 0,
        ..Default::default()
    })
    .expect("real terrain and a body");
    for _ in 0..4 {
        assert!(app.frame());
    }
    let whole = |l: Option<Look>| l.is_some_and(|l| l.wide >= 1.0 && l.open <= 0.0);

    // One there at log-in stands whole from its first frame.
    let early = ObjectId(0x7000_0070);
    create(&mut app, early, SETUP.0, None, 0, 12.0);
    assert!(app.frame());
    assert!(whole(look(&app, early)), "{:?}", look(&app, early));

    // One made while playing comes: unseen, then whole in its time, and can be picked.
    let quiet = Duration::from_secs_f64(ARRIVAL_QUIET + 0.3);
    let _ = frames_until(&mut app, quiet, |_| false);
    let made = ObjectId(0x7000_0071);
    create(&mut app, made, SETUP.0, None, 0, 8.0);
    assert!(app.frame());
    assert!(look(&app, made).is_some_and(|l| l.tall < 0.2));
    assert!(number(&app, made).is_some());
    let time = Duration::from_secs_f32(COMES * 3.0);
    assert!(frames_until(&mut app, time, |a| look(a, made)
        .is_some_and(|l| l.open > 0.9)));
    assert!(frames_until(&mut app, time, |a| whole(look(a, made))));

    // Deleted, it can no longer be picked, and goes through its portal before it is let go.
    delete(&mut app, made, 2.0);
    assert!(app.frame());
    assert!(number(&app, made).is_none() && look(&app, made).is_some());
    assert!(frames_until(&mut app, time, |a| look(a, made)
        .is_some_and(|l| l.open > 0.9)));
    assert!(frames_until(&mut app, time, |a| look(a, made).is_none()));
    assert!(whole(look(&app, early)), "the other still stands");
    let _ = std::fs::remove_dir_all(&dir);
}
