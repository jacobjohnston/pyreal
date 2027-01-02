//! The Loot Editor window, RynthAi's Loot Editor over Auto-Loot's loot profiles: it opens by its
//! name and from the dashboard's entry, lists a profile's rules, switches, moves, copies and
//! removes them, edits a rule's action, Keep # count and requirements by typing and from lists,
//! keeps what it can't edit as it is, asks for its files to be read and written, asks before it
//! writes over a change or a file, tries the profile on the items carried, and follows the text
//! rules. An instrument draws it into PNG files for a person to look at.

use std::sync::Arc;

use pyreal_horizon::art::Art;
use pyreal_horizon::draw::{DrawList, Rect};
use pyreal_horizon::options::HorizonOptions;
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::input::{vk, InputFrame};
use pyreal_horizon::ui::panels::automation::{
    AutomationRequest, LootAsk, LootView, NamedAct, NamedKind,
};
use pyreal_horizon::ui::panels::loot_editor::{
    FocusLine, LootBlock, LootDoc, LootEditAnswer, LootEditRequest, LootReq, LootRule,
    LootTestView, Page, TestedLine, Verdict,
};
use pyreal_horizon::ui::panels::WindowId;
use pyreal_horizon::ui::scheme::ColourScheme;
use pyreal_horizon::ui::HorizonUi;
use pyreal_rynthai_panel::theme::Custom;

use super::common::{breaks_text_rules, click_rect, in_world};
use crate::Harness;

const FILE: &str = "Mine.utl";

fn req(ty: i64, lines: &[&str]) -> LootReq {
    LootReq {
        ty,
        lines: lines.iter().map(|l| (*l).to_owned()).collect(),
    }
}

fn rule(name: &str, action: i64, reqs: Vec<LootReq>) -> LootRule {
    LootRule {
        name: name.into(),
        expr: Some(String::new()),
        priority: 0,
        action,
        keep_count: None,
        per_day: None,
        reqs,
    }
}

/// A profile of five rules: a class, a material with a value, a colour the editor can't edit, a
/// Keep # and a rule switched off; and a block after them.
fn doc() -> LootDoc {
    LootDoc {
        version: 1,
        rules: vec![
            rule("Trade notes", 1, vec![req(7, &["15"])]),
            rule(
                "Iron salvage",
                2,
                vec![req(12, &["61", "131"]), req(3, &["1000", "19"])],
            ),
            rule(
                "Green robes",
                3,
                vec![req(14, &["1", "2", "3", "4", "5"]), req(9999, &["false"])],
            ),
            LootRule {
                keep_count: Some(5),
                ..rule("Healing kits", 10, vec![req(7, &["29"])])
            },
            rule(
                "Pyreal motes",
                1,
                vec![req(1, &["Pyreal Mote", "1"]), req(9999, &["true"])],
            ),
        ],
        blocks: vec![LootBlock {
            name: "SalvageCombine".into(),
            lines: vec!["1".into(), "2".into()],
        }],
    }
}

fn harness_and_art(scheme: ColourScheme) -> (Harness, Arc<Art>) {
    harness_coloured(scheme, None)
}

/// The harness in `scheme`, or in the player's Custom colours where `custom` gives them.
fn harness_coloured(scheme: ColourScheme, custom: Option<Custom>) -> (Harness, Arc<Art>) {
    let pieces = pyreal_horizon::pieces::Pieces::built_in();
    let art = Arc::new(Art::new(Arc::new(pieces)).with_scheme(scheme.scheme()));
    let options = HorizonOptions {
        colour_scheme: scheme,
        rynthsuite: true,
        rynth_colours: pyreal_horizon::rynth_colours::Settings {
            custom: custom.is_some(),
            colours: custom,
        },
        ..HorizonOptions::default()
    };
    let h = Harness {
        ui: HorizonUi::new(Arc::clone(&art), options),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (1920.0, 1080.0),
    };
    (h, art)
}

fn loot_view(in_use: Option<&str>) -> LootView {
    LootView {
        profiles: vec![FILE.into(), "Other.utl".into()],
        profile: in_use.map(str::to_owned),
        ..LootView::default()
    }
}

/// The requests of the window but its tests.
fn files(h: &mut Harness) -> Vec<LootEditRequest> {
    h.ui.windows
        .loot_editor
        .take_requests()
        .into_iter()
        .filter(|r| !matches!(r, LootEditRequest::Test { .. }))
        .collect()
}

fn frames(h: &mut Harness, state: &GameState, n: usize) {
    for _ in 0..n {
        h.frame(state);
    }
}

/// The window open on the profile Auto-Loot uses, as read.
fn opened_with(scheme: ColourScheme, state: &GameState) -> (Harness, Arc<Art>) {
    opened_coloured(scheme, None, state)
}

fn opened_coloured(
    scheme: ColourScheme,
    custom: Option<Custom>,
    state: &GameState,
) -> (Harness, Arc<Art>) {
    let (mut h, art) = harness_coloured(scheme, custom);
    h.frame(state);
    h.ui.windows.automation.view.loot = Some(loot_view(Some(FILE)));
    h.ui.windows.open_by_name("loot-editor");
    frames(&mut h, state, 3);
    assert_eq!(files(&mut h), vec![LootEditRequest::Open(FILE.into())]);
    h.ui.windows.loot_editor.answer(LootEditAnswer {
        file: Some((FILE.into(), doc())),
        said: "Opened Mine.utl.".into(),
        ..LootEditAnswer::default()
    });
    frames(&mut h, state, 3);
    let _ = h.ui.windows.loot_editor.take_requests();
    let _ = h.ui.windows.automation.take_requests();
    (h, art)
}

fn opened(state: &GameState) -> Harness {
    opened_with(ColourScheme::Horizon, state).0
}

fn find(h: &Harness, name: &str) -> Option<Rect> {
    h.ui.windows
        .loot_editor
        .controls
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, r)| *r)
}

fn control(h: &Harness, name: &str) -> Rect {
    find(h, name).unwrap_or_else(|| {
        let all: Vec<&String> =
            h.ui.windows
                .loot_editor
                .controls
                .iter()
                .map(|(n, _)| n)
                .collect();
        panic!("no control {name:?} in {all:?}")
    })
}

fn click(h: &mut Harness, state: &GameState, name: &str) {
    let r = control(h, name);
    click_rect(h, state, r);
}

/// Clicks the box `name`, types `words` and presses `key`.
fn type_into(h: &mut Harness, state: &GameState, name: &str, words: &str, key: usize) {
    click(h, state, name);
    h.input.chars = words.chars().collect();
    h.frame(state);
    h.input.keys.push(key);
    h.frame(state);
    h.frame(state);
}

/// Types `words` into the box with the keyboard and presses Enter.
fn type_keys(h: &mut Harness, state: &GameState, words: &str) {
    h.input.chars = words.chars().collect();
    h.frame(state);
    h.input.keys.push(vk::ENTER);
    h.frame(state);
    h.frame(state);
}

fn edited(h: &Harness) -> LootDoc {
    h.ui.windows
        .loot_editor
        .doc
        .clone()
        .expect("a profile open")
}

fn shows(h: &Harness, text: &str) -> bool {
    h.ui.windows.loot_editor.texts.iter().any(|t| t == text)
}

fn shows_part(h: &Harness, part: &str) -> bool {
    h.ui.windows
        .loot_editor
        .texts
        .iter()
        .any(|t| t.contains(part))
}

/// Saves, and the one profile the Save asked to write.
fn saved(h: &mut Harness, state: &GameState) -> LootDoc {
    click(h, state, "save");
    let mut all = files(h);
    assert_eq!(all.len(), 1, "{all:?}");
    match all.remove(0) {
        LootEditRequest::Save { name, doc, force } => {
            assert_eq!(name, FILE);
            assert!(!force);
            doc
        }
        other => panic!("not a save: {other:?}"),
    }
}

#[test]
fn it_opens_by_its_name_and_from_the_dashboards_entry_on_a_profile() {
    let state = in_world();
    let (mut h, _) = harness_and_art(ColourScheme::Horizon);
    h.frame(&state);
    assert_eq!(
        WindowId::from_name("loot-editor"),
        Some(WindowId::LootEditor)
    );
    assert_eq!(
        WindowId::from_name("loot-rules"),
        Some(WindowId::LootEditor)
    );
    h.ui.windows.automation.view.loot = Some(loot_view(None));
    h.ui.windows.open_loot_editor(Some("Other.utl"));
    frames(&mut h, &state, 3);
    assert!(h.ui.windows.is_open(WindowId::LootEditor));
    assert_eq!(
        files(&mut h),
        vec![LootEditRequest::Open("Other.utl".into())]
    );
}

#[test]
fn with_no_profile_in_use_nothing_is_read_and_save_says_why_it_is_greyed() {
    let state = in_world();
    let (mut h, _) = harness_and_art(ColourScheme::Horizon);
    h.frame(&state);
    h.ui.windows.automation.view.loot = Some(loot_view(None));
    h.ui.windows.open_by_name("loot-editor");
    frames(&mut h, &state, 3);
    assert!(files(&mut h).is_empty());
    click(&mut h, &state, "save");
    assert!(files(&mut h).is_empty(), "Save is greyed with nothing open");
    assert!(shows(&h, "Choose a profile"));
}

#[test]
fn it_lists_the_profiles_rules_with_their_actions_and_requirements_in_words() {
    let state = in_world();
    let h = opened(&state);
    for name in [
        "Trade notes",
        "Iron salvage",
        "Green robes",
        "Healing kits",
        "Pyreal motes",
    ] {
        assert!(shows(&h, name), "{name}");
    }
    assert!(shows(&h, "Keep 5"));
    assert!(shows(&h, "Salvage"));
    assert!(shows(&h, "class Trade Note."));
    assert!(shows(&h, "Material is Iron; Value at least 1000."));
    assert!(shows_part(&h, "color (armor group) (never matches)"));
    assert!(shows(&h, &format!("{FILE}   (in use)")));
}

#[test]
fn a_rule_switched_off_is_saved_with_every_other_rule_as_it_was() {
    let state = in_world();
    let mut h = opened(&state);
    click(&mut h, &state, "on 0");
    assert!(h.ui.windows.loot_editor.dirty());
    assert!(shows(&h, "Unsaved changes"));
    let d = saved(&mut h, &state);
    assert!(!d.rules[0].enabled());
    assert_eq!(d.rules[0].reqs[1], req(9999, &["true"]));
    assert_eq!(d.rules[1..], doc().rules[1..]);
    assert_eq!(d.blocks, doc().blocks);
    // And on again: the switch's line, not a second one.
    click(&mut h, &state, "on 4");
    assert_eq!(
        edited(&h).rules[4].reqs,
        vec![req(1, &["Pyreal Mote", "1"]), req(9999, &["false"])]
    );
}

#[test]
fn rules_move_by_a_typed_place_and_by_their_arrows_and_are_copied_and_removed() {
    let state = in_world();
    let mut h = opened(&state);
    type_into(&mut h, &state, "at 0", "3", vk::ENTER);
    let names: Vec<String> = edited(&h).rules.iter().map(|r| r.name.clone()).collect();
    assert_eq!(
        names,
        [
            "Iron salvage",
            "Green robes",
            "Trade notes",
            "Healing kits",
            "Pyreal motes"
        ]
    );
    click(&mut h, &state, "down 3");
    assert_eq!(edited(&h).rules[4].name, "Healing kits");
    click(&mut h, &state, "up 1");
    assert_eq!(edited(&h).rules[0].name, "Green robes");
    click(&mut h, &state, "copy 0");
    assert_eq!(edited(&h).rules[1].name, "Green robes (copy)");
    assert_eq!(edited(&h).rules[1].reqs, edited(&h).rules[0].reqs);
    click(&mut h, &state, "remove 1");
    assert_eq!(edited(&h).rules.len(), 5);
    assert!(edited(&h).rules.iter().all(|r| !r.name.contains("copy")));
    // A place that isn't a number is refused, and says so.
    type_into(&mut h, &state, "at 0", "first", vk::ENTER);
    assert_eq!(edited(&h).rules[0].name, "Green robes");
    assert!(h.ui.windows.loot_editor.said.contains("Type the place"));
}

#[test]
fn while_searching_or_filtering_the_list_narrows_and_moving_is_greyed() {
    let state = in_world();
    let mut h = opened(&state);
    click(&mut h, &state, "search");
    type_keys(&mut h, &state, "iron");
    frames(&mut h, &state, 2);
    assert!(find(&h, "rule 1").is_some());
    assert!(find(&h, "rule 0").is_none());
    click(&mut h, &state, "up 1");
    assert_eq!(
        edited(&h).rules[1].name,
        "Iron salvage",
        "moving is greyed while searching"
    );
    h.ui.windows.loot_editor.search.clear();
    frames(&mut h, &state, 2);
    click(&mut h, &state, "filter Keep");
    assert!(find(&h, "rule 0").is_some());
    assert!(find(&h, "rule 4").is_some());
    assert!(find(&h, "rule 1").is_none());
    assert!(find(&h, "rule 3").is_none(), "Keep # is its own filter");
    click(&mut h, &state, "filter Keep #");
    assert!(find(&h, "rule 3").is_some());
}

#[test]
fn the_search_has_a_clear_button_while_it_holds_words_and_escape_clears_it_too() {
    let state = in_world();
    let mut h = opened(&state);
    assert!(find(&h, "search clear").is_none(), "no button while empty");
    click(&mut h, &state, "search");
    h.input.chars = "iron".chars().collect();
    frames(&mut h, &state, 2);
    assert!(find(&h, "rule 0").is_none());
    click(&mut h, &state, "search clear");
    assert!(h.ui.windows.loot_editor.search.is_empty());
    assert!(find(&h, "rule 0").is_some(), "the whole list is back");
    assert!(find(&h, "search clear").is_none());
    click(&mut h, &state, "search");
    h.input.chars = "iron".chars().collect();
    frames(&mut h, &state, 2);
    h.input.keys.push(vk::ESCAPE);
    frames(&mut h, &state, 2);
    assert!(h.ui.windows.loot_editor.search.is_empty());
    assert!(h.ui.windows.is_open(WindowId::LootEditor));
}

/// An instrument: the search empty and holding words, into
/// `<PYREAL_UI_SHOTS>/filter-loot-editor-*.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_loot_editors_search_for_a_person_to_look_at() {
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let state = in_world();
    let (mut h, art) = opened_with(ColourScheme::Horizon, &state);
    let window = |h: &Harness| {
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(w, _)| *w == WindowId::LootEditor)
            .map(|(_, r)| r)
    };
    h.move_to(0.0, 0.0);
    frames(&mut h, &state, 2);
    let path = dir.join("filter-loot-editor-empty.png");
    crate::ui_shots::write_part(&path, &h, &art, window(&h));
    click(&mut h, &state, "search");
    h.input.chars = "iron".chars().collect();
    frames(&mut h, &state, 2);
    h.input.keys.push(vk::ENTER);
    h.move_to(0.0, 0.0);
    frames(&mut h, &state, 2);
    let path = dir.join("filter-loot-editor-iron.png");
    crate::ui_shots::write_part(&path, &h, &art, window(&h));
}

#[test]
fn a_rules_action_comes_from_its_list_and_keep_hash_counts_are_typed_and_stepped() {
    let state = in_world();
    let mut h = opened(&state);
    click(&mut h, &state, "action 0");
    click(&mut h, &state, "pick Sell");
    assert_eq!(edited(&h).rules[0].action, 3);
    click(&mut h, &state, "rule 3");
    assert_eq!(h.ui.windows.loot_editor.page, Page::Rule(3));
    type_into(&mut h, &state, "keep count", "12", vk::ENTER);
    assert_eq!(edited(&h).rules[3].keep_count, Some(12));
    click(&mut h, &state, "keep count up");
    assert_eq!(edited(&h).rules[3].keep_count, Some(13));
    // Keep # chosen for a rule gives it a count; another action takes it away.
    click(&mut h, &state, "rule action");
    click(&mut h, &state, "pick Keep");
    assert_eq!(edited(&h).rules[3].keep_count, None);
    let d = saved(&mut h, &state);
    assert_eq!(d.rules[1..3], doc().rules[1..3]);
    assert_eq!(d.rules[4], doc().rules[4]);
}

#[test]
fn a_keep_hash_rule_counts_per_day_over_hours_typed_and_another_action_drops_it() {
    let state = in_world();
    let mut h = opened(&state);
    click(&mut h, &state, "rule 3");
    click(&mut h, &state, "rule per day");
    assert_eq!(edited(&h).rules[3].per_day, Some(24));
    type_into(&mut h, &state, "per day hours", "48", vk::ENTER);
    assert_eq!(edited(&h).rules[3].per_day, Some(48));
    click(&mut h, &state, "rule action");
    click(&mut h, &state, "pick Keep");
    assert_eq!(edited(&h).rules[3].per_day, None);
}

#[test]
fn a_requirements_number_is_typed_and_its_property_chosen_from_a_list_typed_to_filter() {
    let state = in_world();
    let mut h = opened(&state);
    click(&mut h, &state, "rule 1");
    type_into(&mut h, &state, "req 1 line 0", "2500", vk::ENTER);
    assert_eq!(edited(&h).rules[1].reqs[1], req(3, &["2500", "19"]));
    type_into(&mut h, &state, "req 1 line 0", "lots", vk::ENTER);
    assert_eq!(edited(&h).rules[1].reqs[1].lines[0], "2500");
    assert!(h.ui.windows.loot_editor.said.contains("whole number"));
    // The material from its list, typed to filter.
    click(&mut h, &state, "req 0 line 0");
    assert!(
        find(&h, "list filter").is_some(),
        "a long list has a box to filter it"
    );
    type_keys(&mut h, &state, "gold");
    assert_eq!(edited(&h).rules[1].reqs[0], req(12, &["60", "131"]));
    // A number no list names can be typed into the list.
    click(&mut h, &state, "req 1 line 1");
    type_keys(&mut h, &state, "218103835");
    assert_eq!(edited(&h).rules[1].reqs[1].lines[1], "218103835");
    let d = saved(&mut h, &state);
    assert_eq!(d.rules[0], doc().rules[0]);
    assert_eq!(d.rules[2..], doc().rules[2..]);
}

#[test]
fn escape_closes_a_list_while_its_filter_has_the_keyboard_and_then_leaves_the_rule() {
    let state = in_world();
    let mut h = opened(&state);
    click(&mut h, &state, "rule 1");
    click(&mut h, &state, "req 0 line 0");
    h.input.chars = "ir".chars().collect();
    frames(&mut h, &state, 2);
    assert!(find(&h, "list filter").is_some());
    h.input.keys.push(vk::ESCAPE);
    frames(&mut h, &state, 2);
    assert!(find(&h, "list filter").is_none(), "the list closed");
    assert!(!h.ui.windows.loot_editor.typing());
    assert_eq!(edited(&h), doc(), "nothing was chosen");
    assert!(h.ui.windows.is_open(WindowId::LootEditor));
    h.input.keys.push(vk::ESCAPE);
    frames(&mut h, &state, 2);
    assert_eq!(h.ui.windows.loot_editor.page, Page::Rules);
    assert!(h.ui.windows.is_open(WindowId::LootEditor));
}

#[test]
fn requirements_are_added_from_ready_made_ones_moved_and_removed() {
    let state = in_world();
    let mut h = opened(&state);
    click(&mut h, &state, "rule 2");
    click(&mut h, &state, "add requirement");
    click(&mut h, &state, "pick Workmanship at least");
    let reqs = edited(&h).rules[2].reqs.clone();
    assert_eq!(reqs.len(), 3);
    assert_eq!(
        reqs[1],
        req(3, &["6", "105"]),
        "added before the rule's switch"
    );
    assert_eq!(reqs[2].ty, 9999, "the switch stays last");
    click(&mut h, &state, "req up 1");
    assert_eq!(edited(&h).rules[2].reqs[0].ty, 3);
    click(&mut h, &state, "req remove 0");
    assert_eq!(edited(&h).rules[2].reqs, doc().rules[2].reqs);
    assert!(!h.ui.windows.loot_editor.dirty());
}

#[test]
fn a_requirement_it_cannot_edit_is_shown_read_only_with_why_and_kept() {
    let state = in_world();
    let mut h = opened(&state);
    click(&mut h, &state, "rule 2");
    assert!(find(&h, "kept 0").is_some());
    assert!(shows(&h, "Kept as it is: 1 | 2 | 3 | 4 | 5"));
    assert!(find(&h, "req 0 line 0").is_none(), "no box to type into");
    click(&mut h, &state, "rule on");
    let d = saved(&mut h, &state);
    assert_eq!(d.rules[2].reqs[0], req(14, &["1", "2", "3", "4", "5"]));
    assert!(!d.rules[2].enabled());
}

#[test]
fn revert_puts_a_rule_back_as_its_page_found_it() {
    let state = in_world();
    let mut h = opened(&state);
    click(&mut h, &state, "rule 0");
    type_into(&mut h, &state, "rule name", "Notes", vk::ENTER);
    assert_eq!(edited(&h).rules[0].name, "Notes");
    click(&mut h, &state, "revert");
    assert_eq!(edited(&h).rules[0], doc().rules[0]);
    click(&mut h, &state, "next");
    assert_eq!(h.ui.windows.loot_editor.page, Page::Rule(1));
    h.input.keys.push(vk::ESCAPE);
    frames(&mut h, &state, 2);
    assert_eq!(h.ui.windows.loot_editor.page, Page::Rules);
}

#[test]
fn a_rules_page_lights_the_rules_tab_which_goes_back_to_the_list() {
    let state = in_world();
    let mut h = opened(&state);
    click(&mut h, &state, "rule 2");
    assert_eq!(h.ui.windows.loot_editor.page, Page::Rule(2));
    click(&mut h, &state, "page rules");
    assert_eq!(h.ui.windows.loot_editor.page, Page::Rules);
}

#[test]
fn a_save_over_a_change_on_disk_asks_first_and_saves_anyway_when_told() {
    let state = in_world();
    let mut h = opened(&state);
    click(&mut h, &state, "on 0");
    let _ = saved(&mut h, &state);
    h.ui.windows.loot_editor.answer(LootEditAnswer {
        said: "Mine.utl changed on disk since you opened it.".into(),
        failed: true,
        conflict: true,
        ..LootEditAnswer::default()
    });
    frames(&mut h, &state, 2);
    assert!(shows(&h, "Save anyway"));
    click(&mut h, &state, "confirm yes");
    match files(&mut h).as_slice() {
        [LootEditRequest::Save {
            force: true, doc, ..
        }] => assert!(!doc.rules[0].enabled()),
        other => panic!("{other:?}"),
    }
    // Reload reads it again.
    h.ui.windows.loot_editor.answer(LootEditAnswer {
        conflict: true,
        failed: true,
        ..LootEditAnswer::default()
    });
    frames(&mut h, &state, 2);
    click(&mut h, &state, "confirm reload");
    assert_eq!(files(&mut h), vec![LootEditRequest::Open(FILE.into())]);
}

#[test]
fn save_as_asks_before_it_replaces_a_file_and_new_rename_and_delete_ask_for_theirs() {
    let state = in_world();
    let mut h = opened(&state);
    click(&mut h, &state, "file menu");
    click(&mut h, &state, "pick Save As...");
    assert!(find(&h, "name box").is_some());
    h.ui.windows.loot_editor.answer(LootEditAnswer::default());
    let _ = files(&mut h);
    // The box comes with the profile's name, all of it selected: typing replaces it.
    type_keys(&mut h, &state, "Copy");
    match files(&mut h).as_slice() {
        [LootEditRequest::SaveAs {
            name,
            replace: false,
            doc: d,
        }] => {
            assert_eq!(name, "Copy");
            assert_eq!(*d, doc());
        }
        other => panic!("{other:?}"),
    }
    h.ui.windows.loot_editor.answer(LootEditAnswer {
        said: "Copy.utl is already there.".into(),
        failed: true,
        exists: true,
        ..LootEditAnswer::default()
    });
    frames(&mut h, &state, 2);
    assert!(shows(&h, "Replace"));
    click(&mut h, &state, "confirm yes");
    assert!(matches!(
        files(&mut h).as_slice(),
        [LootEditRequest::SaveAs { replace: true, .. }]
    ));
    h.ui.windows.loot_editor.answer(LootEditAnswer {
        file: Some(("Copy.utl".into(), doc())),
        said: "Saved as Copy.utl.".into(),
        ..LootEditAnswer::default()
    });
    frames(&mut h, &state, 2);
    assert_eq!(h.ui.windows.loot_editor.file.as_deref(), Some("Copy.utl"));
    // Rename.
    click(&mut h, &state, "file menu");
    click(&mut h, &state, "pick Rename...");
    type_keys(&mut h, &state, "Better");
    assert_eq!(
        files(&mut h),
        vec![LootEditRequest::Rename {
            from: "Copy.utl".into(),
            to: "Better".into()
        }]
    );
    h.ui.windows.loot_editor.answer(LootEditAnswer::default());
    // Move to Deleted asks first.
    click(&mut h, &state, "file menu");
    click(&mut h, &state, "pick Move to Deleted...");
    assert!(files(&mut h).is_empty());
    assert!(shows(&h, "Move to Deleted"));
    click(&mut h, &state, "confirm yes");
    assert_eq!(
        files(&mut h),
        vec![LootEditRequest::Delete("Copy.utl".into())]
    );
    h.ui.windows.loot_editor.answer(LootEditAnswer {
        gone: Some("Copy.utl".into()),
        said: "Moved Copy.utl to Deleted.".into(),
        ..LootEditAnswer::default()
    });
    frames(&mut h, &state, 2);
    assert!(h.ui.windows.loot_editor.doc.is_none());
    // New, with edits waiting, asks to drop them first.
    h.ui.windows.loot_editor.answer(LootEditAnswer {
        file: Some((FILE.into(), doc())),
        ..LootEditAnswer::default()
    });
    frames(&mut h, &state, 2);
    click(&mut h, &state, "on 0");
    click(&mut h, &state, "file menu");
    click(&mut h, &state, "pick New...");
    assert!(shows(&h, "Drop changes"));
    click(&mut h, &state, "confirm yes");
    type_keys(&mut h, &state, "Fresh");
    assert_eq!(files(&mut h), vec![LootEditRequest::New("Fresh".into())]);
}

/// Open Loot Folder asks for the Loot row's folder, with a profile open or none, and its tooltip
/// says what to do with a downloaded profile.
#[test]
fn open_loot_folder_asks_for_the_loot_folder_with_a_profile_open_or_none() {
    const PICK: &str = "pick Open Loot Folder";
    let state = in_world();
    let folder = [AutomationRequest::Named(
        NamedKind::Loot,
        NamedAct::OpenFolder,
    )];
    // None open, as a player without a profile has it: the other rows but New are greyed.
    let (mut h, _) = harness_and_art(ColourScheme::Horizon);
    h.frame(&state);
    h.ui.windows.automation.view.loot = Some(LootView::default());
    h.ui.windows.open_by_name("loot-editor");
    frames(&mut h, &state, 3);
    let _ = h.ui.windows.automation.take_requests();
    click(&mut h, &state, "file menu");
    let r = control(&h, PICK);
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    frames(&mut h, &state, 2);
    let (title, lines) = h.ui.windows.tip().expect("a tooltip");
    assert_eq!(title, "Open Loot Folder");
    assert!(lines.iter().any(|l| l.contains(".utl")), "{lines:?}");
    click(&mut h, &state, PICK);
    assert_eq!(h.ui.windows.automation.take_requests(), folder);
    assert!(find(&h, PICK).is_none(), "the menu closes");
    frames(&mut h, &state, 3);
    assert!(h.ui.windows.automation.take_requests().is_empty(), "once");
    // One open with edits: they stay, and no file is read or written.
    let mut h = opened(&state);
    click(&mut h, &state, "on 0");
    click(&mut h, &state, "file menu");
    click(&mut h, &state, PICK);
    assert_eq!(h.ui.windows.automation.take_requests(), folder);
    assert!(h.ui.windows.loot_editor.dirty());
    assert!(files(&mut h).is_empty());
}

/// A rename moves the file as it is on disk: the edits not saved stay open under the new name.
#[test]
fn a_rename_keeps_the_edits_not_saved() {
    let state = in_world();
    let mut h = opened(&state);
    click(&mut h, &state, "remove 0");
    frames(&mut h, &state, 2);
    let edits = edited(&h);
    assert!(edits != doc() && h.ui.windows.loot_editor.dirty());
    h.ui.windows.loot_editor.answer(LootEditAnswer {
        file: Some(("Yours.utl".into(), doc())),
        said: "Renamed Mine.utl to Yours.utl.".into(),
        gone: Some(FILE.into()),
        ..LootEditAnswer::default()
    });
    frames(&mut h, &state, 2);
    assert!(edited(&h) == edits);
    assert!(h.ui.windows.loot_editor.dirty());
    assert!(shows_part(&h, "Yours.utl"));
}

#[test]
fn another_profile_is_opened_from_the_list_asking_first_when_there_are_edits() {
    let state = in_world();
    let mut h = opened(&state);
    click(&mut h, &state, "profile");
    click(&mut h, &state, "pick Other.utl");
    assert_eq!(
        files(&mut h),
        vec![LootEditRequest::Open("Other.utl".into())]
    );
    h.ui.windows.loot_editor.answer(LootEditAnswer::default());
    click(&mut h, &state, "on 1");
    click(&mut h, &state, "profile");
    click(&mut h, &state, "pick Other.utl");
    assert!(files(&mut h).is_empty());
    click(&mut h, &state, "confirm no");
    assert!(!edited(&h).rules[1].enabled(), "the edits stay");
}

#[test]
fn use_for_auto_loot_asks_the_automation_engine_and_lets_go_when_in_use() {
    let state = in_world();
    let mut h = opened(&state);
    assert!(shows(&h, "Auto-Loot uses it"));
    click(&mut h, &state, "use");
    assert_eq!(
        h.ui.windows.automation.take_requests(),
        vec![AutomationRequest::Loot(LootAsk::Profile(None))]
    );
    frames(&mut h, &state, 2);
    assert!(shows(&h, "Use for Auto-Loot"));
    click(&mut h, &state, "use");
    assert_eq!(
        h.ui.windows.automation.take_requests(),
        vec![AutomationRequest::Loot(LootAsk::Profile(Some(FILE.into())))]
    );
}

#[test]
fn the_profile_as_edited_is_tried_on_the_items_and_each_rule_shows_what_it_decides() {
    let state = in_world();
    let mut h = opened(&state);
    frames(&mut h, &state, 2);
    let tests: Vec<LootEditRequest> =
        h.ui.windows
            .loot_editor
            .take_requests()
            .into_iter()
            .filter(|r| matches!(r, LootEditRequest::Test { .. }))
            .collect();
    click(&mut h, &state, "on 0");
    let asked = h.ui.windows.loot_editor.take_requests();
    assert!(
        asked
            .iter()
            .any(|r| matches!(r, LootEditRequest::Test { doc, .. } if !doc.rules[0].enabled())),
        "an edit is tried at once: {asked:?} after {tests:?}"
    );
    h.ui.windows.loot_editor.set_tested(LootTestView {
        items: vec![
            TestedLine {
                id: 5,
                name: "Trade Note (250,000)".into(),
                place: "Main pack".into(),
                verdict: Verdict::Rule(0),
            },
            TestedLine {
                id: 6,
                name: "Iron Salvage".into(),
                place: "Corpse of Drudge".into(),
                verdict: Verdict::Rule(1),
            },
            TestedLine {
                id: 7,
                name: "Amuli Coat".into(),
                place: "Main pack".into(),
                verdict: Verdict::Appraise,
            },
            TestedLine {
                id: 8,
                name: "Stick".into(),
                place: "Side pack 1".into(),
                verdict: Verdict::Nothing,
            },
        ],
        focus: Some(FocusLine {
            id: 6,
            name: "Iron Salvage".into(),
            appraised: true,
            verdict: Verdict::Rule(1),
            reqs: vec![
                vec![Some(false)],
                vec![Some(true), Some(false)],
                vec![Some(false), Some(true)],
                vec![Some(false)],
                vec![Some(false), Some(true)],
            ],
        }),
        error: None,
    });
    frames(&mut h, &state, 2);
    click(&mut h, &state, "page items");
    assert!(shows(
        &h,
        "Keep 1 | Salvage 1 | Needs appraisal 1 | Not looted 1"
    ));
    assert!(shows(&h, "Salvage: rule 2, Iron salvage"));
    click(&mut h, &state, "item 6");
    assert_eq!(h.ui.windows.loot_editor.page, Page::Rule(1));
    assert_eq!(h.ui.windows.loot_editor.focus_item, Some(6));
    assert!(shows(&h, "Tried on Iron Salvage: this rule decides it."));
    assert!(shows(&h, "Met"));
    assert!(shows(&h, "Not met"));
}

#[test]
fn its_controls_are_big_enough_to_hit() {
    let state = in_world();
    let mut h = opened(&state);
    let check = |h: &Harness, page: &str| {
        // A list's scroll bar is a thin line, as the dashboard's; the wheel scrolls it too.
        for (name, r) in
            h.ui.windows
                .loot_editor
                .controls
                .iter()
                .filter(|(n, _)| !n.ends_with(" scroll"))
        {
            assert!(
                r.w >= 20.0 && r.h >= 20.0,
                "{page}: {name} is {}x{}",
                r.w,
                r.h
            );
        }
    };
    check(&h, "rules");
    click(&mut h, &state, "rule 1");
    check(&h, "a rule");
    click(&mut h, &state, "req 0 line 0");
    check(&h, "a list");
}

#[test]
fn its_insides_follow_the_dashboards_size() {
    let state = in_world();
    let mut h = opened(&state);
    let at_100 = control(&h, "save");
    h.ui.windows.rynthai.state.prefs.size = 150;
    frames(&mut h, &state, 2);
    let at_150 = control(&h, "save");
    assert!(
        (at_150.h - at_100.h * 1.5).abs() < 0.5,
        "{at_100:?} at 100%, {at_150:?} at 150%"
    );
    click(&mut h, &state, "on 0");
    assert!(!edited(&h).rules[0].enabled(), "it still takes clicks");
}

#[test]
fn every_line_the_window_shows_follows_the_text_rules() {
    let state = in_world();
    let mut h = opened(&state);
    let mut all: Vec<String> = h.ui.windows.loot_editor.texts.clone();
    for at in ["rule 0", "rule 1", "rule 2", "rule 3", "rule 4"] {
        click(&mut h, &state, at);
        all.extend(h.ui.windows.loot_editor.texts.iter().cloned());
        click(&mut h, &state, "back");
    }
    click(&mut h, &state, "file menu");
    all.extend(h.ui.windows.loot_editor.texts.iter().cloned());
    // A button's one-character mark (the steppers' - and +) is not a sentence.
    for t in all.iter().filter(|t| t.chars().count() > 1) {
        if let Some(why) = breaks_text_rules(t) {
            panic!("{t:?} breaks the text rules: {why}");
        }
    }
}

/// An instrument: the window as a character would have it, its rules, a rule's page with the
/// item selected tried, and the items page, in Pyreal's two schemes and in Custom colours, and the
/// rules at the dashboard's Size 150, into `<PYREAL_UI_SHOTS>/loot-editor-*.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_loot_editor_for_a_person_to_look_at() {
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let state = in_world();
    let custom = Custom::from_all([
        0xFF5B_D6C8,
        0xFFF0_E070,
        0xFF14_1C24,
        0xFF0E_141A,
        0xFF22_2E3A,
        0xFF3A_4A5A,
        0xFFE6_EEF4,
        0xFF8A_9AA8,
    ]);
    for (scheme, custom, name) in [
        (ColourScheme::Horizon, None, "horizon"),
        (ColourScheme::ThroneOfDestiny, None, "throne"),
        (ColourScheme::Horizon, Some(custom), "custom"),
    ] {
        let (mut h, art) = opened_coloured(scheme, custom, &state);
        let tested = LootTestView {
            items: vec![
                TestedLine {
                    id: 5,
                    name: "Trade Note (250,000)".into(),
                    place: "Main pack".into(),
                    verdict: Verdict::Rule(0),
                },
                TestedLine {
                    id: 6,
                    name: "Salvaged Iron".into(),
                    place: "Corpse of Drudge Skulker".into(),
                    verdict: Verdict::Rule(1),
                },
                TestedLine {
                    id: 9,
                    name: "Healing Kit".into(),
                    place: "Side pack 1".into(),
                    verdict: Verdict::Rule(3),
                },
                TestedLine {
                    id: 7,
                    name: "Amuli Shadow Coat".into(),
                    place: "Main pack".into(),
                    verdict: Verdict::Appraise,
                },
                TestedLine {
                    id: 8,
                    name: "Stick".into(),
                    place: "Side pack 1".into(),
                    verdict: Verdict::Nothing,
                },
            ],
            focus: Some(FocusLine {
                id: 6,
                name: "Salvaged Iron".into(),
                appraised: true,
                verdict: Verdict::Rule(1),
                reqs: vec![
                    vec![Some(false)],
                    vec![Some(true), Some(true)],
                    vec![Some(false), Some(true)],
                    vec![Some(false)],
                    vec![Some(false), Some(true)],
                ],
            }),
            error: None,
        };
        h.ui.windows.loot_editor.set_tested(tested.clone());
        click(&mut h, &state, "on 4");
        h.move_to(0.0, 0.0);
        frames(&mut h, &state, 2);
        crate::ui_shots::write(&dir.join(format!("loot-editor-{name}-rules.png")), &h, &art);
        click(&mut h, &state, "file menu");
        let r = control(&h, "pick Open Loot Folder");
        h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
        frames(&mut h, &state, 60);
        crate::ui_shots::write(&dir.join(format!("loot-editor-{name}-menu.png")), &h, &art);
        h.input.keys.push(vk::ESCAPE);
        frames(&mut h, &state, 2);
        h.ui.windows.loot_editor.focus_item = Some(6);
        click(&mut h, &state, "rule 1");
        h.ui.windows.loot_editor.set_tested(tested.clone());
        h.move_to(0.0, 0.0);
        frames(&mut h, &state, 2);
        crate::ui_shots::write(&dir.join(format!("loot-editor-{name}-rule.png")), &h, &art);
        click(&mut h, &state, "req 0 line 0");
        h.input.chars = "ir".chars().collect();
        frames(&mut h, &state, 2);
        crate::ui_shots::write(&dir.join(format!("loot-editor-{name}-list.png")), &h, &art);
        h.input.keys.push(vk::ESCAPE);
        frames(&mut h, &state, 2);
        h.input.keys.push(vk::ESCAPE);
        frames(&mut h, &state, 2);
        click(&mut h, &state, "page items");
        h.ui.windows.loot_editor.set_tested(tested);
        h.move_to(0.0, 0.0);
        frames(&mut h, &state, 2);
        crate::ui_shots::write(&dir.join(format!("loot-editor-{name}-items.png")), &h, &art);
    }
    // The dashboard at Size 150: the insides grow with it, the frame keeps the interface's scale.
    let (mut h, art) = opened_with(ColourScheme::Horizon, &state);
    h.ui.windows.rynthai.state.prefs.size = 150;
    h.move_to(0.0, 0.0);
    frames(&mut h, &state, 2);
    crate::ui_shots::write(&dir.join("loot-editor-horizon-size150-rules.png"), &h, &art);
}
