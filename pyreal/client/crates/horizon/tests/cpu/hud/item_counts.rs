//! Item Counts: items the player chose, with how many are carried, under the Quest Tracker. A
//! right click takes a row off, the list lasts across a restart, and a world that turns the
//! feature off hides it.

use pyreal_horizon::draw::Rect;
use pyreal_horizon::options::HorizonOptions;
use pyreal_horizon::ui::game::{GameState, Item};

use crate::Harness;

fn settings_folder(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "pyreal-horizon-counts-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn world() -> GameState {
    GameState {
        in_world: true,
        name: "Tester".into(),
        address: "127.0.0.1:9000".into(),
        item_counts: vec![("Healing Kit".into(), 3), ("Mana Potion".into(), 0)],
        ..GameState::default()
    }
}

fn named(name: &str) -> Item {
    Item {
        name: name.into(),
        ..Item::default()
    }
}

fn in_folder(dir: &std::path::Path, state: &GameState) -> Harness {
    let mut h = Harness::new(HorizonOptions {
        item_counts: true,
        ..HorizonOptions::default()
    });
    h.ui.hud.settings_dir = Some(dir.to_owned());
    h.frame(state);
    h.frame(state);
    h
}

/// The rows Item Counts drew: 238 wide and 24 high, top to bottom.
fn rows(h: &Harness) -> Vec<Rect> {
    let mut rows: Vec<Rect> = h
        .input
        .nav
        .last
        .targets
        .iter()
        .map(|t| t.rect)
        .filter(|r| (r.w - 238.0).abs() < 0.5 && (r.h - 24.0).abs() < 0.5)
        .collect();
    rows.sort_by(|a, b| a.y.partial_cmp(&b.y).unwrap());
    rows
}

#[test]
fn counted_items_show_on_the_hud_and_a_right_click_takes_one_off() {
    let dir = settings_folder("rows");
    let state = world();
    let mut h = in_folder(&dir, &state);
    assert!(rows(&h).is_empty(), "nothing counted, nothing drawn");
    assert!(h.ui.windows.item_counts.add(&named("Healing Kit")));
    assert!(h.ui.windows.item_counts.add(&named("Mana Potion")));
    assert!(
        !h.ui.windows.item_counts.add(&named("healing kit")),
        "a name is counted once"
    );
    h.frame(&state);
    let drawn = rows(&h);
    assert_eq!(drawn.len(), 2);
    // Under the radar, where the Quest Tracker would stand.
    assert!(drawn[0].x > 1500.0 && drawn[0].y > 300.0, "{drawn:?}");
    let r = drawn[1];
    h.move_to(r.x + 20.0, r.y + 10.0);
    h.input.down[1] = true;
    h.input.pressed[1] = true;
    h.frame(&state);
    h.input.down[1] = false;
    h.input.released[1] = true;
    h.frame(&state);
    let names: Vec<&str> = h.ui.windows.item_counts.names().collect();
    assert_eq!(names, ["Healing Kit"]);
}

#[test]
fn the_list_lasts_across_a_restart() {
    let dir = settings_folder("restart");
    let state = world();
    let mut h = in_folder(&dir, &state);
    h.ui.windows.item_counts.add(&named("Mana Potion"));
    let again = in_folder(&dir, &state);
    let names: Vec<&str> = again.ui.windows.item_counts.names().collect();
    assert_eq!(names, ["Mana Potion"]);
}

#[test]
fn a_world_that_turns_it_off_hides_it_and_the_setting_hides_it_too() {
    let dir = settings_folder("off");
    let mut state = world();
    let mut h = in_folder(&dir, &state);
    h.ui.windows.item_counts.add(&named("Healing Kit"));
    h.frame(&state);
    assert_eq!(rows(&h).len(), 1);
    let mut policy = pyreal_plugin_api::WorldPolicy::unpublished();
    policy
        .features
        .insert("item_counts".into(), pyreal_plugin_api::FeatureRule::Deny);
    state.world_policy = std::sync::Arc::new(policy);
    h.frame(&state);
    assert!(rows(&h).is_empty());
    let state = world();
    h.ui.options.item_counts = false;
    h.frame(&state);
    h.frame(&state);
    assert!(rows(&h).is_empty());
}
