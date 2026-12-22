//! The main menu's tooltips name the player's key for what they open: "Journal (J)". The Journal
//! button opens the Journal at once and System's menu lists its entries in order.

use pyreal_client_contract::actions::pyreal::TOGGLE_SENSE;
use pyreal_horizon::ui::game::{GameState, KeyBindingsView, KeyRow};
use pyreal_horizon::ui::hud::{window_key_action, with_shortcut};
use pyreal_horizon::ui::panels::WindowId;

use crate::Harness;

fn keys_for(window: WindowId, keys: &[&str]) -> KeyBindingsView {
    KeyBindingsView {
        rows: vec![KeyRow {
            map: 0,
            action: window_key_action(window).expect("the window has a key"),
            group: 0,
            caption: String::new(),
            keys: keys.iter().map(|k| (*k).to_owned()).collect(),
            changed: false,
        }],
        ..KeyBindingsView::default()
    }
}

/// The height of the middle of the menu bar's buttons.
const BAR_Y: f32 = 1080.0 - 14.0 - 24.0;

/// Every tooltip title the menu bar's buttons show, found by passing the pointer along the bar.
fn bar_tips(state: &GameState) -> Vec<String> {
    let mut h = Harness::with_built_in_art();
    bar_tips_at(&mut h, state)
        .into_iter()
        .map(|(_, t)| t)
        .collect()
}

/// Each tooltip title along the bar with where it first shows.
fn bar_tips_at(h: &mut Harness, state: &GameState) -> Vec<(f32, String)> {
    let mut seen: Vec<(f32, String)> = Vec::new();
    let mut x = 1500.0;
    while x < 1910.0 {
        h.move_to(x, BAR_Y);
        h.frame(state);
        h.frame(state);
        if let Some((title, _)) = h.ui.hud.shown_tip() {
            if !seen.iter().any(|(_, t)| t == title) {
                seen.push((x, title.to_owned()));
            }
        }
        x += 4.0;
    }
    seen
}

/// Clicks the bar's button named `button` and returns the harness with its menu open and the
/// menu's rows, top to bottom, as their tooltips name them, each with where it shows.
fn open_menu(state: &GameState, button: &str) -> (Harness, Vec<(f32, f32, String)>) {
    let mut h = Harness::with_built_in_art();
    h.ui.options.rynthsuite = true;
    h.frame(state);
    open_menu_in(h, state, button)
}

/// [`open_menu`] on the interface `h`.
fn open_menu_in(
    mut h: Harness,
    state: &GameState,
    button: &str,
) -> (Harness, Vec<(f32, f32, String)>) {
    let x = bar_tips_at(&mut h, state)
        .into_iter()
        .find(|(_, t)| t == button || t.starts_with(&format!("{button} (")))
        .map(|(x, _)| x + 8.0)
        .unwrap_or_else(|| panic!("no {button} button on the bar"));
    h.move_to(x, BAR_Y);
    h.press();
    h.frame(state);
    h.release();
    h.frame(state);
    let mut rows: Vec<(f32, f32, String)> = Vec::new();
    let mut y = 600.0;
    while y < BAR_Y - 30.0 {
        h.move_to(x, y);
        h.frame(state);
        h.frame(state);
        if let Some((title, _)) = h.ui.hud.shown_tip() {
            if !rows.iter().any(|(_, _, t)| t == title) {
                rows.push((x, y + 4.0, title.to_owned()));
            }
        }
        y += 4.0;
    }
    (h, rows)
}

fn titles(rows: &[(f32, f32, String)]) -> Vec<&str> {
    rows.iter().map(|(_, _, t)| t.as_str()).collect()
}

fn world(keys: KeyBindingsView) -> GameState {
    GameState {
        in_world: true,
        name: "Tester".into(),
        key_bindings: Some(keys),
        ..GameState::default()
    }
}

#[test]
fn a_bound_item_names_its_key() {
    let keys = keys_for(WindowId::Journal, &["J"]);
    assert_eq!(
        with_shortcut(
            "Journal",
            Some(&keys),
            [window_key_action(WindowId::Journal)]
        ),
        "Journal (J)"
    );
    assert!(bar_tips(&world(keys)).contains(&"Journal (J)".to_owned()));
}

#[test]
fn a_rebound_item_names_the_new_key() {
    let keys = keys_for(WindowId::Journal, &["Shift+J"]);
    assert_eq!(
        with_shortcut(
            "Journal",
            Some(&keys),
            [window_key_action(WindowId::Journal)]
        ),
        "Journal (Shift+J)"
    );
    let tips = bar_tips(&world(keys));
    assert!(tips.contains(&"Journal (Shift+J)".to_owned()));
    assert!(!tips.contains(&"Journal (J)".to_owned()));
}

#[test]
fn an_unbound_item_shows_only_its_name() {
    // A row with no keys, a missing row and no key map at all.
    let unbound = keys_for(WindowId::Journal, &[]);
    let action = window_key_action(WindowId::Journal);
    assert_eq!(
        with_shortcut("Journal", Some(&unbound), [action]),
        "Journal"
    );
    assert_eq!(
        with_shortcut("Journal", Some(&KeyBindingsView::default()), [action]),
        "Journal"
    );
    assert_eq!(with_shortcut("Journal", None, [action]), "Journal");
    let tips = bar_tips(&world(unbound));
    assert!(tips.contains(&"Journal".to_owned()));
    assert!(!tips.iter().any(|t| t.starts_with("Journal (")));
}

/// The keys of each window in `rows`, in one key map.
fn keys_of(rows: &[(WindowId, &[&str])]) -> KeyBindingsView {
    let mut keys = KeyBindingsView::default();
    for (window, k) in rows {
        keys.rows.extend(keys_for(*window, k).rows);
    }
    keys
}

/// A world where the player may use the Admin window, so System's first entry has a key.
fn admin_world(keys: KeyBindingsView) -> GameState {
    GameState {
        is_admin: true,
        ..world(keys)
    }
}

#[test]
fn a_sub_menu_button_names_the_key_of_its_main_entry() {
    // Travel names Map's key even with House bound, and no key with Map unbound.
    let keys = keys_of(&[(WindowId::Map, &["M"]), (WindowId::House, &["H"])]);
    assert!(bar_tips(&world(keys)).contains(&"Travel (M)".to_owned()));
    let tips = bar_tips(&world(keys_of(&[
        (WindowId::Map, &[]),
        (WindowId::House, &["H"]),
    ])));
    assert!(tips.contains(&"Travel".to_owned()));
    assert!(!tips.iter().any(|t| t.starts_with("Travel (")));
    // Character names Character's key, not Inventory's.
    let keys = keys_of(&[(WindowId::Character, &["C"]), (WindowId::Inventory, &["I"])]);
    assert!(bar_tips(&world(keys)).contains(&"Character (C)".to_owned()));
}

#[test]
fn the_character_menu_lists_rynthai_after_inventory() {
    let (_, rows) = open_menu(&world(KeyBindingsView::default()), "Character");
    assert_eq!(titles(&rows), ["Character", "Inventory", "RynthSuite"]);
}

/// A key map binding each action of `rows` to its keys.
fn action_keys(rows: &[(u32, &[&str])]) -> KeyBindingsView {
    KeyBindingsView {
        rows: rows
            .iter()
            .map(|(action, keys)| KeyRow {
                map: 0,
                action: *action,
                group: 0,
                caption: String::new(),
                keys: keys.iter().map(|k| (*k).to_owned()).collect(),
                changed: false,
            })
            .collect(),
        ..KeyBindingsView::default()
    }
}

fn shown(h: &Harness) -> Vec<(&str, Option<&str>)> {
    h.ui.hud
        .shown_menu()
        .iter()
        .map(|(l, k)| (l.as_str(), k.as_deref()))
        .collect()
}

#[test]
fn each_sub_menu_entry_shows_its_bound_key_beside_it() {
    let window = |w| window_key_action(w).expect("the window has a key");
    // A rebound key shows as rebound, and an unbound entry shows none.
    let keys = action_keys(&[
        (window(WindowId::Character), &["C"]),
        (window(WindowId::Inventory), &["Shift+I"]),
    ]);
    let (h, _) = open_menu(&world(keys), "Character");
    assert_eq!(
        shown(&h),
        [
            ("Character", Some("C")),
            ("Inventory", Some("Shift+I")),
            ("RynthSuite", None),
        ]
    );
    // RynthSuite's own key, Ctrl+R by default.
    let keys = action_keys(&[(window(WindowId::RynthAi), &["Ctrl+R"])]);
    let (h, _) = open_menu(&world(keys), "Character");
    assert_eq!(shown(&h)[2], ("RynthSuite", Some("Ctrl+R")));
    // On DreamWeave, its window's key, Ctrl+D by default.
    let keys = action_keys(&[(window(WindowId::DreamWeave), &["Ctrl+D"])]);
    let state = GameState {
        server_id: Some("dreamweave".into()),
        ..world(keys)
    };
    let (h, _) = open_menu(&state, "Character");
    assert_eq!(shown(&h)[3], ("DreamWeave", Some("Ctrl+D")));
    let keys = action_keys(&[(window(WindowId::Map), &["M"])]);
    let (h, _) = open_menu(&world(keys), "Travel");
    assert_eq!(shown(&h)[0], ("Map", Some("M")));
}

#[test]
fn log_out_shows_escape_which_asks_to_log_out() {
    let (h, rows) = open_menu(&admin_world(KeyBindingsView::default()), "System");
    assert!(
        shown(&h).contains(&("Log Out", Some("Esc"))),
        "{:?}",
        shown(&h)
    );
    assert!(
        titles(&rows).contains(&"Log Out (Esc)"),
        "{:?}",
        titles(&rows)
    );
    assert!(!shown(&h)
        .iter()
        .any(|(l, k)| *l != "Log Out" && *k == Some("Esc")));
}

#[test]
fn a_closed_menu_shows_no_rows() {
    let (mut h, rows) = open_menu(&world(KeyBindingsView::default()), "Character");
    assert!(!shown(&h).is_empty());
    let (x, y, _) = rows[0].clone();
    h.move_to(x - 600.0, y);
    h.press();
    h.frame(&world(KeyBindingsView::default()));
    h.release();
    h.frame(&world(KeyBindingsView::default()));
    assert!(shown(&h).is_empty());
}

#[test]
fn with_rynthsuite_off_rynthai_is_left_off_the_menu_and_its_window_stays_shut() {
    let state = world(KeyBindingsView::default());
    let mut h = Harness::with_built_in_art();
    h.ui.options.rynthsuite = false;
    h.frame(&state);
    let (mut h, rows) = open_menu_in(h, &state, "Character");
    assert_eq!(titles(&rows), ["Character", "Inventory"]);
    h.ui.windows.open(WindowId::RynthAi, 0.0);
    h.frame(&state);
    assert!(!h.ui.windows.is_open(WindowId::RynthAi));
}

#[test]
fn system_names_the_settings_key() {
    let keys = keys_of(&[
        (WindowId::Admin, &["Cmd+Shift+A"]),
        (WindowId::Options, &["K"]),
    ]);
    let tips = bar_tips(&admin_world(keys));
    assert!(tips.contains(&"System (K)".to_owned()), "{tips:?}");
    assert!(!tips.iter().any(|t| t.contains("Cmd+Shift+A")));
}

#[test]
fn system_names_a_rebound_settings_key() {
    let keys = keys_of(&[
        (WindowId::Admin, &["Cmd+Shift+A"]),
        (WindowId::Options, &["Shift+K"]),
    ]);
    let tips = bar_tips(&admin_world(keys));
    assert!(tips.contains(&"System (Shift+K)".to_owned()), "{tips:?}");
}

#[test]
fn system_with_settings_unbound_names_no_key() {
    let keys = keys_of(&[
        (WindowId::Admin, &["Cmd+Shift+A"]),
        (WindowId::Options, &[]),
    ]);
    let tips = bar_tips(&admin_world(keys));
    assert!(tips.contains(&"System".to_owned()), "{tips:?}");
    assert!(!tips.iter().any(|t| t.starts_with("System (")));
}

#[test]
fn the_journal_button_opens_the_journal_at_once() {
    let state = world(KeyBindingsView::default());
    let (h, rows) = open_menu(&state, "Journal");
    assert!(rows.is_empty(), "{rows:?}");
    assert!(h.ui.windows.is_open(WindowId::Journal));
}

#[test]
fn the_journal_button_names_the_journal_key_and_not_the_sense_key() {
    let mut keys = keys_of(&[(WindowId::Journal, &["J"])]);
    keys.rows.push(KeyRow {
        map: 0,
        action: TOGGLE_SENSE.0,
        group: 0,
        caption: String::new(),
        keys: vec!["Shift+S".to_owned()],
        changed: false,
    });
    let tips = bar_tips(&world(keys));
    assert!(tips.contains(&"Journal (J)".to_owned()), "{tips:?}");
    assert!(!tips.iter().any(|t| t.contains("Shift+S")), "{tips:?}");
}

#[test]
fn the_system_menu_does_not_list_sense() {
    let (_, rows) = open_menu(&admin_world(KeyBindingsView::default()), "System");
    assert_eq!(
        titles(&rows),
        [
            "Admin",
            "Settings",
            "HUD Layout",
            "Report a Bug",
            "Log Out (Esc)",
            "Exit Game"
        ]
    );
}
