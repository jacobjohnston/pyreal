//! RynthSuite's Global Inventory: every character's file merged into one search, its totals and an
//! item's details, the Characters tab and Forget, and `/ra ginv` from the chat box.

use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::{GameState, Item};
use pyreal_horizon::ui::panels::global_inventory::record::{ItemRecord, Snapshot};
use pyreal_horizon::ui::panels::global_inventory::store;
use pyreal_horizon::ui::panels::WindowId;
use pyreal_primitives::ObjectId;

use super::common::wheel_to_end;
use crate::Harness;

fn in_world() -> GameState {
    GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        address: "127.0.0.1:9000".into(),
        world: Some("Thistledown".into()),
        wall: 1_000_000,
        pack: vec![Item {
            id: ObjectId(0x8000_0001),
            name: "Pyreal".into(),
            stack: Some(25),
            ..Item::default()
        }],
        ..GameState::default()
    }
}

fn dir(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("pyreal-ginv-window-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

/// Another character's file: an Alt on the same server with pyreals and a ring.
fn alt(dir: &std::path::Path) -> std::path::PathBuf {
    let s = Snapshot {
        server: "Thistledown".into(),
        character: "Alt".into(),
        scanned: 999_000,
        items: vec![
            ItemRecord {
                id: 1,
                name: "Pyreal".into(),
                stack: 75,
                path: vec!["Main pack".into()],
                ..ItemRecord::default()
            },
            ItemRecord {
                id: 2,
                name: "Gold Ring".into(),
                stack: 1,
                ratings: vec![(374, 3)],
                identified: true,
                path: vec!["Main pack".into(), "Sack".into()],
                ..ItemRecord::default()
            },
        ],
        ..Snapshot::default()
    };
    let path = dir.join(store::file_name("127.0.0.1:9000", "Alt"));
    store::save(&path, &s).unwrap();
    path
}

fn control(h: &Harness, label: &str) -> Rect {
    let g = &h.ui.windows.global_inventory;
    g.controls
        .iter()
        .find(|(l, _)| l == label)
        .unwrap_or_else(|| {
            panic!(
                "no {label:?} in {:?}",
                g.controls.iter().map(|c| &c.0).collect::<Vec<_>>()
            )
        })
        .1
}

fn click(h: &mut Harness, state: &GameState, label: &str) {
    let r = control(h, label);
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.frame(state);
    h.press();
    h.frame(state);
    h.release();
    h.frame(state);
}

fn shows(h: &Harness, text: &str) -> bool {
    h.ui.windows
        .global_inventory
        .texts
        .iter()
        .any(|t| t.contains(text))
}

fn opened(state: &GameState, d: &std::path::Path) -> Harness {
    let mut h = Harness::with_built_in_art();
    h.ui.hud.settings_dir = Some(d.to_path_buf());
    h.frame(state);
    h.ui.windows.open(WindowId::GlobalInventory, 0.0);
    h.frame(state);
    h.frame(state);
    assert!(h.ui.windows.is_open(WindowId::GlobalInventory));
    h
}

#[test]
fn a_search_finds_every_characters_items_with_their_total_and_details() {
    let d = dir("search");
    alt(&d);
    let state = in_world();
    let mut h = opened(&state, &d);
    // The character in the world is recorded within a few seconds of login.
    for _ in 0..600 {
        h.frame(&state);
    }
    click(&mut h, &state, "search");
    h.input.chars = "pyreal".chars().collect();
    h.frame(&state);
    h.frame(&state);
    assert!(
        shows(&h, "Pyreal: 100 across 2 characters"),
        "{:?}",
        h.ui.windows.global_inventory.texts
    );
    // A rating word finds the ring, and its details say where it is.
    h.ui.windows.global_inventory.set_search("cd3");
    h.frame(&state);
    h.frame(&state);
    click(&mut h, &state, "row 0");
    assert!(
        shows(&h, "Alt on Thistledown: Main pack > Sack"),
        "{:?}",
        h.ui.windows.global_inventory.texts
    );
    assert!(shows(&h, "Ratings: CD 3"));
    // Its own file was written beside the other.
    assert!(d
        .join(store::file_name("127.0.0.1:9000", "Tester"))
        .exists());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_character_forgotten_has_its_file_moved_aside() {
    let d = dir("forget");
    let file = alt(&d);
    let state = in_world();
    let mut h = opened(&state, &d);
    let tab =
        h.ui.windows
            .global_inventory
            .controls
            .iter()
            .find(|(l, _)| l.starts_with("tab Characters"))
            .unwrap()
            .0
            .clone();
    click(&mut h, &state, &tab);
    assert!(
        shows(&h, "Alt: 2 items"),
        "{:?}",
        h.ui.windows.global_inventory.texts
    );
    click(&mut h, &state, "forget 0");
    click(&mut h, &state, "forget yes 0");
    assert!(!file.exists());
    assert!(d
        .join(store::FORGOTTEN)
        .join(file.file_name().unwrap())
        .exists());
    h.frame(&state);
    assert!(!shows(&h, "Alt: 2 items"));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn ra_ginv_opens_the_window_on_a_search_and_answers_status() {
    let d = dir("ra");
    alt(&d);
    let state = in_world();
    let mut h = Harness::with_built_in_art();
    h.ui.hud.settings_dir = Some(d.clone());
    h.frame(&state);
    let said =
        h.ui.windows
            .global_inventory_asked("gold ring", &state, 0.0);
    assert!(h.ui.windows.is_open(WindowId::GlobalInventory));
    assert_eq!(h.ui.windows.global_inventory.search, "gold ring");
    assert!(matches!(
        said,
        Some(pyreal_client_contract::UiRequest::DisplayChatText { text, .. })
            if text == "Searching Global Inventory for gold ring."
    ));
    assert!(h
        .ui
        .windows
        .global_inventory_asked("status", &state, 0.0)
        .is_some());
    let _ = std::fs::remove_dir_all(&d);
}

/// The same words sent from a button, a key or a meta reach the windows through the chat log.
#[test]
fn a_windows_word_sent_from_elsewhere_is_answered_as_a_typed_one() {
    let state = in_world();
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    assert!(!h.ui.hud.log.window_word("/ra start"));
    assert!(h.ui.hud.log.window_word("/ra ginv ring"));
    h.frame(&state);
    assert!(h.ui.windows.is_open(WindowId::GlobalInventory));
    assert!(h.ui.hud.log.window_word("/ra find follow"));
    h.frame(&state);
    assert!(h.ui.windows.is_open(WindowId::FindFeature));
    assert!(h.ui.hud.log.window_word("/ra why"));
    let said = format!("{:?}", h.frame(&state).requests);
    assert!(said.contains("RynthAi: nothing is running."), "{said}");
}

#[test]
fn results_longer_than_the_window_start_at_the_first_and_scroll_to_the_last() {
    let mut state = in_world();
    state.pack = (0..60)
        .map(|n| Item {
            id: ObjectId(0x8000_0100 + n),
            name: format!("Thing {n:02}"),
            ..Item::default()
        })
        .collect();
    let d = dir("scroll");
    let mut h = opened(&state, &d);
    for _ in 0..600 {
        h.frame(&state);
    }
    h.ui.windows.global_inventory.set_search("thing");
    h.frame(&state);
    h.frame(&state);
    let bar = control(&h, "results");
    assert_eq!(control(&h, "row 0").y, bar.y);
    wheel_to_end(&mut h, &state, bar);
    assert!((control(&h, "row 59").bottom() - bar.bottom()).abs() < 1.0);
    let _ = std::fs::remove_dir_all(&d);
}
