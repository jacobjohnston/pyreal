//! RynthSuite's Find a Feature window: the search box, the count line, the results with Copy and
//! Open, and the features by group with nothing typed.

use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::panels::WindowId;

use crate::Harness;

fn in_world() -> GameState {
    GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        address: "127.0.0.1:9000".into(),
        ..GameState::default()
    }
}

fn labels(h: &Harness) -> Vec<String> {
    h.ui.windows
        .find_feature
        .controls
        .iter()
        .map(|(l, _)| l.clone())
        .collect()
}

fn control(h: &Harness, label: &str) -> Rect {
    h.ui.windows
        .find_feature
        .controls
        .iter()
        .find(|(l, _)| l == label)
        .unwrap_or_else(|| panic!("no {label:?} in {:?}", labels(h)))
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

fn opened(state: &GameState) -> Harness {
    let mut h = Harness::with_built_in_art();
    h.frame(state);
    h.ui.windows.open(WindowId::FindFeature, 0.0);
    h.frame(state);
    h.frame(state);
    assert!(h.ui.windows.is_open(WindowId::FindFeature));
    h
}

#[test]
fn with_nothing_typed_the_features_show_by_group_and_a_header_folds_open() {
    let state = in_world();
    let mut h = opened(&state);
    assert!(
        labels(&h).iter().any(|l| l == "group Help"),
        "{:?}",
        labels(&h)
    );
    assert!(!labels(&h).iter().any(|l| l.starts_with("copy ")));
    click(&mut h, &state, "group Help");
    assert!(h.ui.windows.find_feature.open_groups.contains("Help"));
    assert!(
        labels(&h)
            .iter()
            .any(|l| l.starts_with("copy ") || l.starts_with("open ")),
        "{:?}",
        labels(&h)
    );
}

#[test]
fn typed_words_list_the_matches_and_copy_puts_the_command_on_the_clipboard() {
    let state = in_world();
    let mut h = opened(&state);
    h.ui.windows.find_feature.set_query("find a feature");
    h.frame(&state);
    h.frame(&state);
    assert!(!labels(&h).iter().any(|l| l.starts_with("group ")));
    click(&mut h, &state, "copy ai.find-a-feature");
    assert_eq!(
        h.ui.windows.find_feature.copied.as_deref(),
        Some("ai.find-a-feature")
    );
    // Clear empties the box, and the groups are back.
    click(&mut h, &state, "clear");
    assert!(h.ui.windows.find_feature.query.is_empty());
    assert!(labels(&h).iter().any(|l| l == "group Help"));
}

#[test]
fn open_targets_a_window_a_settings_tab_or_a_row() {
    let state = in_world();
    let mut h = opened(&state);
    h.ui.windows.feature_open("window:crafting", 1.0);
    assert!(h.ui.windows.is_open(WindowId::Crafting));
    h.ui.windows
        .feature_open("rsettings:looting/top/loot-nearby-chests", 1.0);
    assert!(h.ui.windows.is_open(WindowId::RynthSettings));
    let tab = h.ui.windows.rynth_settings.tab;
    assert_eq!(
        pyreal_horizon::ui::panels::rynth_settings::tabs()[tab].name,
        "Looting"
    );
    h.ui.windows.feature_open("settings:Chat", 1.0);
    assert!(h.ui.windows.is_open(WindowId::Options));
    assert_eq!(h.ui.windows.options_page.tab, 1);
}

#[test]
fn the_first_group_sits_below_the_count_line_until_the_list_is_scrolled() {
    let state = in_world();
    let mut h = opened(&state);
    let list_top = control(&h, "scroll").y;
    assert!(control(&h, "group Help").y >= list_top - 0.5);
    // The wheel over the list moves the rows up.
    let first = control(&h, "group Windows");
    h.move_to(first.x + 20.0, first.y + first.h / 2.0);
    h.input.wheel = -1.0;
    h.frame(&state);
    h.frame(&state);
    assert!(control(&h, "group Windows").y < first.y);
}

/// DreamWeave's options are found only while the Interface tab shows them.
#[test]
fn a_server_s_own_options_are_found_only_where_they_show() {
    let dreamweave = GameState {
        server_id: Some("dreamweave".into()),
        ..in_world()
    };
    let mut h = opened(&dreamweave);
    let mut found = |state: &GameState, shown: bool, words: &str| -> Vec<String> {
        h.ui.options.server_interfaces = shown;
        h.ui.windows.find_feature.set_query(words);
        h.frame(state);
        h.frame(state);
        let ids = labels(&h).into_iter();
        ids.filter_map(|l| l.strip_prefix("open ").map(str::to_owned))
            .collect()
    };
    let (root, quests, debuffs) = (
        "Show DreamWeave Interface",
        "Show Quest Markers on NPCs",
        "Show Debuffs on All Monsters",
    );
    let has = |ids: Vec<String>, id: &str| ids.iter().any(|i| i == id);
    for (words, id, nested) in [
        (root, "core.server-picker", false),
        (quests, "py.dreamweave-quest-markers", true),
        (debuffs, "py.dreamweave-all-debuffs", true),
    ] {
        assert!(has(found(&dreamweave, true, words), id), "{words}");
        assert_eq!(
            has(found(&dreamweave, false, words), id),
            !nested,
            "{words}"
        );
        assert!(!has(found(&in_world(), true, words), id), "{words}");
    }
}

/// A player looking for the game's salvage setting finds where it is.
#[test]
fn the_salvage_setting_s_words_find_it() {
    use pyreal_horizon::ui::panels::find_feature::catalog::{search, CATALOG};
    for words in [
        "salvage multiple",
        "salvage multiple types",
        "salvage multiple materials at once",
    ] {
        let hits = search(&CATALOG, words);
        assert_eq!(
            hits.first().map(|(e, _)| e.id.as_str()),
            Some("py.salvage-multiple"),
            "{words}"
        );
    }
}
