//! Each character's windows in the game's window, kept as Remember Open Windows and Positions keeps
//! them: where the player left each and which were open, opened again where they were when the
//! character next comes into the world.

use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::panels::{places, WindowId};

use super::popout::in_world;
use crate::Harness;

const ADDRESS: &str = "127.0.0.1:9000";

fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("pyreal-places-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a folder of the test's own");
    dir
}

/// A session of `state`'s character with its files under `dir`, a few frames in.
fn session(dir: &std::path::Path, remember: bool, state: &GameState) -> Harness {
    let mut h = Harness::with_built_in_art();
    h.ui.options.remember_windows = remember;
    h.ui.hud.settings_dir = Some(dir.to_owned());
    for _ in 0..4 {
        h.frame(state);
    }
    h
}

fn kept_file(dir: &std::path::Path, name: &str) -> std::path::PathBuf {
    dir.join(places::file_name(ADDRESS, name))
}

fn placed(h: &Harness, id: WindowId) -> Option<Rect> {
    let k = h.ui.layout_scale(h.screen);
    h.ui.windows
        .rects(k)
        .into_iter()
        .find(|(w, _)| *w == id)
        .map(|(_, r)| r)
}

/// Open window `id` and put its top-left corner at `at`.
fn put(h: &mut Harness, state: &GameState, id: WindowId, at: (f32, f32)) {
    h.ui.windows.open(id, h.ui.time - 1.0);
    let mut s = h.ui.windows.state(id);
    s.pos = Some(at);
    h.ui.windows.set_state(id, s);
    h.frame(state);
}

#[test]
fn windows_left_open_come_back_open_where_they_were() {
    let dir = scratch("come-back");
    let state = in_world();
    let mut h = session(&dir, true, &state);
    put(&mut h, &state, WindowId::Options, (40.0, 30.0));
    put(&mut h, &state, WindowId::Map, (90.0, 70.0));
    h.ui.windows.close(WindowId::Map);
    h.frame(&state);
    h.ui.windows.keep_places_now();
    assert!(kept_file(&dir, "Aldric").exists());

    let mut h = session(&dir, true, &state);
    assert!(h.ui.windows.is_open(WindowId::Options), "open again");
    let r = placed(&h, WindowId::Options).expect("drawn");
    assert_eq!((r.x, r.y), (40.0, 30.0));
    // Shut when it was left, it stays shut, and opens where it was.
    assert!(!h.ui.windows.is_open(WindowId::Map));
    h.ui.windows.open(WindowId::Map, h.ui.time - 1.0);
    h.frame(&state);
    let r = placed(&h, WindowId::Map).expect("drawn");
    assert_eq!((r.x, r.y), (90.0, 70.0));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn what_the_game_opens_is_put_back_in_its_place_but_not_opened_again() {
    let dir = scratch("game-opened");
    std::fs::write(
        kept_file(&dir, "Aldric"),
        "window\tloot\topen\t60\t50\nwindow\tshop\topen\nwindow\tjournal\topen\t20\t20\n",
    )
    .expect("written");
    let state = in_world();
    let mut h = session(&dir, true, &state);
    assert!(h.ui.windows.is_open(WindowId::Journal));
    assert!(!h.ui.windows.is_open(WindowId::Loot) && !h.ui.windows.is_open(WindowId::Vendor));
    assert_eq!(h.ui.windows.state(WindowId::Loot).pos, Some((60.0, 50.0)));
    h.ui.windows.open(WindowId::Loot, h.ui.time - 1.0);
    h.frame(&state);
    let r = placed(&h, WindowId::Loot).expect("drawn");
    assert_eq!((r.x, r.y), (60.0, 50.0));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn each_character_keeps_its_own_windows() {
    let dir = scratch("characters");
    let state = in_world();
    let mut h = session(&dir, true, &state);
    put(&mut h, &state, WindowId::Options, (40.0, 30.0));
    let other = GameState {
        name: "Brea".into(),
        ..in_world()
    };
    h.frame(&other);
    h.ui.windows.close(WindowId::Options);
    h.frame(&other);
    h.ui.windows.keep_places_now();

    let h = session(&dir, true, &state);
    assert!(
        h.ui.windows.is_open(WindowId::Options),
        "Aldric's stays open"
    );
    let h = session(&dir, true, &other);
    assert!(!h.ui.windows.is_open(WindowId::Options), "Brea's was shut");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_dashboard_left_open_comes_back_at_its_own_place() {
    let dir = scratch("dashboard");
    let file = "window\trynthai\topen\t300\t200\n";
    std::fs::write(kept_file(&dir, "Aldric"), file).expect("written");
    let state = in_world();
    let mut h = session(&dir, true, &state);
    assert!(h.ui.windows.is_open(WindowId::RynthAi), "open again");
    assert_ne!(
        h.ui.windows.state(WindowId::RynthAi).pos,
        Some((300.0, 200.0))
    );
    put(&mut h, &state, WindowId::RynthAi, (120.0, 80.0));
    put(&mut h, &state, WindowId::Map, (90.0, 70.0));
    h.ui.windows.keep_places_now();
    let text = std::fs::read_to_string(kept_file(&dir, "Aldric")).expect("kept");
    assert!(text.contains("window\tmap\topen\t90\t70"), "{text}");
    assert!(
        text.lines()
            .filter(|l| l.contains("rynthai"))
            .eq(["window\trynthai\topen"]),
        "{text}"
    );

    // Where it stood is its own prefs' to say, and shut it stays shut.
    let mut h = session(&dir, true, &state);
    let r = placed(&h, WindowId::RynthAi).expect("open again");
    assert_eq!((r.x, r.y), (120.0, 80.0));
    h.ui.windows.close(WindowId::RynthAi);
    h.frame(&state);
    h.ui.windows.keep_places_now();
    let h = session(&dir, true, &state);
    assert!(!h.ui.windows.is_open(WindowId::RynthAi), "left shut");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn with_the_switch_off_nothing_is_kept_or_opened_again() {
    let dir = scratch("off");
    let text = "window\tsettings\topen\t40\t30\n";
    std::fs::write(kept_file(&dir, "Aldric"), text).expect("written");
    let state = in_world();
    let mut h = session(&dir, false, &state);
    assert!(!h.ui.windows.is_open(WindowId::Options));
    put(&mut h, &state, WindowId::Map, (90.0, 70.0));
    h.ui.windows.keep_places_now();
    assert_eq!(
        std::fs::read_to_string(kept_file(&dir, "Aldric")).expect("still there"),
        text
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_switch_is_on_by_default_and_kept_in_the_settings() {
    let o = pyreal_horizon::options::HorizonOptions::default();
    assert!(o.remember_windows);
    let mut off = o.clone();
    off.remember_windows = false;
    let text = off.to_text();
    assert!(text.contains("remember-windows=false"), "{text}");
    assert!(!pyreal_horizon::options::HorizonOptions::parse(&text).remember_windows);
}
