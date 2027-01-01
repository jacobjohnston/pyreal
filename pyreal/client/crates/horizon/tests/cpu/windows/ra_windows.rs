//! RynthAi's `/ra` words that open or close a window, or do what a window's button does.

use pyreal_client_contract::UiRequest;
use pyreal_horizon::ui::corpse::Corpse;
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::panels::WindowId;
use pyreal_horizon::ui::Outcome;
use pyreal_rynthai_panel::Drawer;

use crate::Harness;

fn opened() -> (Harness, GameState) {
    let state = GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        ..GameState::default()
    };
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    (h, state)
}

fn say(h: &mut Harness, state: &GameState, line: &str) -> Outcome {
    assert!(h.ui.hud.log.window_word(line), "{line}");
    h.frame(state)
}

fn said(out: &Outcome) -> Vec<String> {
    out.requests
        .iter()
        .filter_map(|r| match r {
            UiRequest::DisplayChatText { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_windows_word_shows_hides_and_toggles_it() {
    let (mut h, state) = opened();
    for (word, id) in [
        ("buttons", WindowId::CommandButtons),
        ("spells", WindowId::Actions),
        ("quests", WindowId::Journal),
    ] {
        for (how, open) in [
            ("", true),
            ("show", true),
            ("hide", false),
            ("toggle", true),
        ] {
            let out = say(&mut h, &state, &format!("/ra {word} {how}"));
            assert_eq!(h.ui.windows.is_open(id), open, "{word} {how}");
            assert!(said(&out).is_empty(), "{word} {how}");
        }
        h.ui.windows.close(id);
    }
    let out = say(&mut h, &state, "/ra buttons press 1");
    assert_eq!(said(&out), ["/ra buttons takes show, hide or toggle."]);
}

#[test]
fn the_atlas_words_open_it_and_look_for_what_follows_them() {
    let (mut h, state) = opened();
    for word in ["atlas", "acmaps"] {
        say(&mut h, &state, &format!("/ra {word}"));
        assert!(h.ui.windows.is_open(WindowId::DungeonAtlas), "{word}");
        say(&mut h, &state, &format!("/ra {word} hide"));
        assert!(!h.ui.windows.is_open(WindowId::DungeonAtlas), "{word}");
    }
    say(&mut h, &state, "/ra atlas mite maze");
    assert!(h.ui.windows.is_open(WindowId::DungeonAtlas));
    assert_eq!(h.ui.windows.dungeon_atlas.find, "mite maze");
}

#[test]
fn mini_remote_opens_its_drawer_on_the_dashboard() {
    let (mut h, state) = opened();
    let shown = |h: &Harness| {
        let p = &h.ui.windows.rynthai.state.prefs;
        [p.left, p.right].contains(&Some(Drawer::Remote))
    };
    say(&mut h, &state, "/ra miniremote show");
    assert!(h.ui.windows.is_open(WindowId::RynthAi) && shown(&h));
    say(&mut h, &state, "/ra miniremote hide");
    assert!(h.ui.windows.is_open(WindowId::RynthAi) && !shown(&h));
}

#[test]
fn clear_busy_item_counts_and_the_settings_tabs_are_asked_for() {
    let (mut h, state) = opened();
    let out = say(&mut h, &state, "/ra clearbusy");
    assert!(out
        .requests
        .iter()
        .any(|r| matches!(r, UiRequest::ClearBusy)));
    let out = say(&mut h, &state, "/ra itemhud show");
    assert!(out
        .settings
        .contains(&("item-counts".to_owned(), "true".to_owned())));
    say(&mut h, &state, "/ra buffitems open");
    assert!(h.ui.windows.is_open(WindowId::RynthSettings));
    say(&mut h, &state, "/ra dfheight window");
    assert!(h.ui.windows.is_open(WindowId::DirtyFighting));
}

#[test]
fn own_corpse_says_where_it_is_and_goes_only_with_one_on_record() {
    let (mut h, state) = opened();
    let none = "No outdoor corpse location is available for this character.";
    for line in ["/ra owncorpse", "/ra owncorpse go"] {
        assert_eq!(said(&say(&mut h, &state, line)), [none], "{line}");
    }
    h.ui.windows.waypoints.corpse.mark(
        Corpse {
            ns: 40.4,
            ew: 34.5,
            in_dungeon: false,
            cell: None,
            z: None,
        },
        0.0,
    );
    let out = say(&mut h, &state, "/ra mycorpse");
    assert_eq!(said(&out), ["Your corpse is at 40.4N 34.5E."]);
}
