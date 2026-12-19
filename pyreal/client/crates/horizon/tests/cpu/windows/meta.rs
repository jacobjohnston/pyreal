//! RynthSuite's Meta panel, RynthCore's MetaFace: its List, Editor, Source and Schedule views, the
//! commands each control sends, the editor's saving and the Edit Meta Rule window.

use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::input::vk;
use pyreal_horizon::ui::panels::automation::{
    AutomationRequest, MetaCmd, MetaEditView, MetaRequest, MetaResult, MetaRuleDto,
    MetaScheduleCmd, MetaScheduleRule, MetaScheduleView, MetasView,
};
use pyreal_horizon::ui::panels::WindowId;

use super::common::in_world;
use crate::Harness;

/// Frames in the editor's 0.75 s wait before a change saves, at 60 frames a second.
const AUTOSAVE_FRAMES: usize = 45;

fn rule(state: &str, condition: i32, data: &str, action: i32, action_data: &str) -> MetaRuleDto {
    MetaRuleDto {
        state: state.into(),
        condition,
        condition_data: data.into(),
        action,
        action_data: action_data.into(),
        ..MetaRuleDto::default()
    }
}

/// A meta of three rules in Hunt and Sell, Hunt current, with a Meta Manager rule.
fn edit_view() -> MetaEditView {
    MetaEditView {
        current_state: "Hunt".into(),
        current_path: "C:\\Metas\\hunt.af".into(),
        rules: vec![
            rule("Hunt", 5, "3", 2, "Sell"),
            rule("Hunt", 1, "", 1, "/say hunting"),
            rule("Sell", 8, "", 2, "Hunt"),
        ],
        files: vec![
            (String::new(), "-- None --".into()),
            ("hunt.af".into(), "[af]  hunt".into()),
            ("sell.af".into(), "[af]  sell".into()),
        ],
        states: vec!["Default".into(), "Hunt".into(), "Sell".into()],
        source_text: String::new(),
        schedule: Some(MetaScheduleView {
            poll_minutes: 5,
            max_wait_seconds: 60,
            min_gap_seconds: 30,
            rules: vec![MetaScheduleRule {
                enabled: true,
                trigger: 2,
                minutes: "15".into(),
                meta: "sell.af".into(),
                repeat: true,
                ..MetaScheduleRule::default()
            }],
            ..MetaScheduleView::default()
        }),
        ..MetaEditView::default()
    }
}

fn metas() -> MetasView {
    MetasView {
        on: true,
        edit: Some(edit_view()),
        ..MetasView::default()
    }
}

/// The interface with RynthSuite on, the meta above and the Meta window open.
fn opened() -> (Harness, GameState) {
    let state = in_world();
    let mut h = Harness::with_built_in_art();
    h.ui.windows.automation.view.metas = Some(metas());
    h.frame(&state);
    h.ui.windows.open_by_name("meta");
    for _ in 0..5 {
        h.frame(&state);
    }
    let _ = h.ui.windows.automation.take_requests();
    (h, state)
}

fn names(h: &Harness) -> Vec<String> {
    h.ui.windows
        .meta_controls
        .iter()
        .map(|(n, _)| n.clone())
        .collect()
}

fn find(controls: &[(String, Rect)], name: &str) -> Option<Rect> {
    controls.iter().find(|(n, _)| n == name).map(|(_, r)| *r)
}

fn control(h: &Harness, name: &str) -> Rect {
    find(&h.ui.windows.meta_controls, name)
        .unwrap_or_else(|| panic!("no control {name} in {:?}", names(h)))
}

fn rule_control(h: &Harness, name: &str) -> Rect {
    find(&h.ui.windows.meta_rule_controls, name)
        .unwrap_or_else(|| panic!("no control {name} in {:?}", h.ui.windows.meta_rule_controls))
}

fn click(h: &mut Harness, state: &GameState, r: Rect) {
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.frame(state);
    h.press();
    h.frame(state);
    h.release();
    h.frame(state);
}

fn click_named(h: &mut Harness, state: &GameState, name: &str) {
    let r = control(h, name);
    click(h, state, r);
}

/// A click on a rule row, which opens the editor as the button is let go, and the editor's first
/// frame.
fn open_rule(h: &mut Harness, state: &GameState, index: usize) {
    click_named(h, state, &format!("rule {index}"));
    h.frame(state);
}

/// The pointer on control `name` for a frame, which shows what shows under it.
fn hover(h: &mut Harness, state: &GameState, name: &str) {
    let r = control(h, name);
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.frame(state);
}

/// What the panel asked of the meta since last asked.
fn asks(h: &mut Harness) -> Vec<MetaRequest> {
    h.ui.windows
        .automation
        .take_requests()
        .into_iter()
        .filter_map(|a| match a {
            AutomationRequest::Meta(m) => Some(m),
            _ => None,
        })
        .collect()
}

fn frames(h: &mut Harness, state: &GameState, n: usize) {
    for _ in 0..n {
        h.frame(state);
    }
}

#[test]
fn the_list_shows_the_file_bar_the_mode_row_and_the_rules_by_state() {
    let (h, _) = opened();
    let names = names(&h);
    for want in [
        "file",
        "refresh",
        "reload",
        "save as",
        "save indicator Saved",
        "mode visual",
        "mode source",
        "mode schedule",
        "meta on",
        "meta debug",
        "filter",
        "compact",
        "collapse all",
        "state Hunt",
        "state Sell",
        "rule 0",
        "rule 1",
        "rule 2",
        "enable 0",
        "current state",
        "show current state",
        "new rule",
    ] {
        assert!(names.iter().any(|n| n == want), "{want} in {names:?}");
    }
    // Hunt's rules come before Sell's, in the meta's order.
    assert!(control(&h, "rule 1").y < control(&h, "rule 2").y);
    assert!(control(&h, "state Hunt").y < control(&h, "state Sell").y);
}

#[test]
fn the_meta_switch_debug_and_the_file_picker_send_their_commands() {
    let (mut h, state) = opened();
    click_named(&mut h, &state, "meta on");
    assert_eq!(asks(&mut h), [MetaRequest::Switch(false)]);
    click_named(&mut h, &state, "meta debug");
    assert_eq!(asks(&mut h), [MetaRequest::Cmd(MetaCmd::SetDebug(true))]);
    // A pick in the file list loads that file. The reload button loads the meta's own again.
    click_named(&mut h, &state, "file");
    click_named(&mut h, &state, "file item [af]  sell");
    h.frame(&state);
    assert_eq!(
        asks(&mut h),
        [MetaRequest::Cmd(MetaCmd::LoadFile("sell.af".into()))]
    );
    click_named(&mut h, &state, "reload");
    assert_eq!(
        asks(&mut h),
        [MetaRequest::Cmd(MetaCmd::LoadFile("hunt.af".into()))]
    );
    // Refresh only reads the folder again, which the host does every second.
    click_named(&mut h, &state, "refresh");
    assert!(asks(&mut h).is_empty());
}

#[test]
fn save_as_names_an_af_file_in_the_folder() {
    let (mut h, state) = opened();
    click_named(&mut h, &state, "save as");
    assert!(
        h.ui.windows.has_text_focus(),
        "the name box has the keyboard"
    );
    h.input.chars = "farm".chars().collect();
    h.frame(&state);
    h.input.keys.push(vk::ENTER);
    h.frame(&state);
    assert_eq!(
        asks(&mut h),
        [MetaRequest::Cmd(MetaCmd::SaveFile("farm.af".into()))]
    );
}

#[test]
fn a_rule_row_s_box_and_tools_send_their_commands() {
    let (mut h, state) = opened();
    click_named(&mut h, &state, "enable 1");
    assert_eq!(
        asks(&mut h),
        [MetaRequest::Cmd(MetaCmd::SetRuleEnabled(1, false))]
    );
    // The tools show on the row under the pointer.
    hover(&mut h, &state, "rule 0");
    click_named(&mut h, &state, "down 0");
    assert_eq!(asks(&mut h), [MetaRequest::Cmd(MetaCmd::MoveDown(0))]);
    // The rule moved: it is the second of Hunt now.
    hover(&mut h, &state, "rule 1");
    click_named(&mut h, &state, "duplicate 1");
    let asked = asks(&mut h);
    assert!(
        matches!(
            asked.as_slice(),
            [MetaRequest::Cmd(MetaCmd::DuplicateRule { index: 1, .. })]
        ),
        "{asked:?}"
    );
}

#[test]
fn delete_on_a_row_asks_for_a_second_click() {
    let (mut h, state) = opened();
    hover(&mut h, &state, "rule 2");
    click_named(&mut h, &state, "delete 2");
    assert!(asks(&mut h).is_empty(), "the first click only asks");
    click_named(&mut h, &state, "delete 2");
    assert_eq!(asks(&mut h), [MetaRequest::Cmd(MetaCmd::DeleteRule(2))]);
    assert!(!names(&h).iter().any(|n| n == "rule 2"));
}

#[test]
fn the_filter_keeps_the_matching_rules_and_escape_clears_it() {
    let (mut h, state) = opened();
    click_named(&mut h, &state, "filter");
    h.input.chars = "hunting".chars().collect();
    h.frame(&state);
    h.frame(&state);
    let shown = names(&h);
    assert!(shown.iter().any(|n| n == "rule 1"), "{shown:?}");
    assert!(!shown.iter().any(|n| n == "rule 0" || n == "rule 2"));
    // Escape in the box is the panel's: the filter clears and the window stays.
    assert!(h.ui.windows.keeps_escape(WindowId::Meta));
    h.input.keys.push(vk::ESCAPE);
    h.frame(&state);
    h.frame(&state);
    assert!(h.ui.windows.is_open(WindowId::Meta));
    assert!(names(&h).iter().any(|n| n == "rule 0"));
}

#[test]
fn a_state_header_folds_its_rules_and_its_menu_makes_it_current() {
    let (mut h, state) = opened();
    click_named(&mut h, &state, "state Sell");
    assert!(!names(&h).iter().any(|n| n == "rule 2"), "Sell folded");
    click_named(&mut h, &state, "state Sell");
    assert!(names(&h).iter().any(|n| n == "rule 2"), "Sell open again");
    let r = control(&h, "state Sell");
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.frame(&state);
    h.input.pressed[1] = true;
    h.frame(&state);
    h.input.pressed[1] = false;
    h.frame(&state);
    click_named(&mut h, &state, "state menu Make current state");
    assert_eq!(
        asks(&mut h),
        [MetaRequest::Cmd(MetaCmd::SetState("Sell".into()))]
    );
}

#[test]
fn a_dragged_rule_moves_within_its_state() {
    let (mut h, state) = opened();
    let from = control(&h, "rule 0");
    let to = control(&h, "rule 1");
    h.move_to(from.x + from.w / 3.0, from.y + from.h / 2.0);
    h.frame(&state);
    h.press();
    h.frame(&state);
    h.input.pressed[0] = false;
    for step in 1..=10 {
        #[allow(clippy::cast_precision_loss)]
        let y = from.y + from.h / 2.0 + (to.bottom() - from.y - from.h / 2.0) * step as f32 / 10.0;
        h.move_to(from.x + from.w / 3.0, y - 1.0);
        h.frame(&state);
    }
    assert!(asks(&mut h).is_empty(), "nothing moves until let go");
    h.release();
    h.frame(&state);
    h.frame(&state);
    assert_eq!(asks(&mut h), [MetaRequest::Cmd(MetaCmd::MoveDown(0))]);
    assert!(
        !h.ui.windows.meta_controls.iter().any(|(n, _)| n == "back"),
        "a drag opens no editor"
    );
}

#[test]
fn a_click_on_a_rule_opens_the_editor_on_it() {
    let (mut h, state) = opened();
    open_rule(&mut h, &state, 1);
    let names = names(&h);
    for want in [
        "back",
        "rule state",
        "rule name",
        "condition",
        "action",
        "conditions add",
        "actions add",
        "action data",
        "delete rule",
        "save indicator Saved",
    ] {
        assert!(names.iter().any(|n| n == want), "{want} in {names:?}");
    }
    assert!(asks(&mut h).is_empty(), "opening saves nothing");
}

#[test]
fn a_change_in_the_editor_saves_three_quarters_of_a_second_after_it() {
    let (mut h, state) = opened();
    open_rule(&mut h, &state, 1);
    // The change is made on the press, a frame before the click ends.
    click_named(&mut h, &state, "conditions add");
    frames(&mut h, &state, AUTOSAVE_FRAMES - 2);
    assert!(asks(&mut h).is_empty(), "not before 0.75 s");
    let r = control(&h, "save indicator Saving...");
    assert!(r.w > 0.0);
    frames(&mut h, &state, 2);
    let asked = asks(&mut h);
    match asked.as_slice() {
        [MetaRequest::Cmd(MetaCmd::UpdateRule { index: 1, rule, .. })] => {
            // Always became an All of Always and a new Never.
            assert_eq!(rule.condition, 2);
            assert_eq!(rule.children.len(), 2);
        }
        other => panic!("{other:?}"),
    }
    // Saving until the host answers, then Saved.
    assert!(names(&h).iter().any(|n| n == "save indicator Saving..."));
    if let Some(edit) =
        h.ui.windows
            .automation
            .view
            .metas
            .as_mut()
            .and_then(|m| m.edit.as_mut())
    {
        edit.save = MetaResult {
            seq: 1,
            ok: true,
            text: "Saved hunt.af".into(),
            path: "C:\\Metas\\hunt.af".into(),
        };
    }
    h.frame(&state);
    h.frame(&state);
    assert!(
        names(&h).iter().any(|n| n == "save indicator Saved"),
        "{:?}",
        names(&h)
    );
}

#[test]
fn nothing_saves_while_a_box_is_typed_in_and_back_saves_at_once() {
    let (mut h, state) = opened();
    open_rule(&mut h, &state, 1);
    click_named(&mut h, &state, "rule name");
    h.input.chars = "Greet".chars().collect();
    h.frame(&state);
    frames(&mut h, &state, AUTOSAVE_FRAMES * 2);
    assert!(asks(&mut h).is_empty(), "the box still has the keyboard");
    assert!(names(&h).iter().any(|n| n == "save indicator Editing"));
    click_named(&mut h, &state, "back");
    let asked = asks(&mut h);
    match asked.as_slice() {
        [MetaRequest::Cmd(MetaCmd::UpdateRule { index: 1, rule, .. })] => {
            assert_eq!(rule.name, "Greet");
        }
        other => panic!("{other:?}"),
    }
    assert!(names(&h).iter().any(|n| n == "rule 0"), "back in the list");
}

#[test]
fn a_new_rule_is_added_once_it_is_filled_in() {
    let (mut h, state) = opened();
    click_named(&mut h, &state, "new rule");
    click_named(&mut h, &state, "condition");
    click_named(&mut h, &state, "condition item Always");
    h.frame(&state);
    // A condition alone isn't enough: the action's line is empty.
    assert!(
        names(&h)
            .iter()
            .any(|n| n == "save indicator Not added yet"),
        "{:?}",
        names(&h)
    );
    click_named(&mut h, &state, "action data");
    h.input.chars = "/say hi".chars().collect();
    h.frame(&state);
    h.input.keys.push(vk::ENTER);
    h.frame(&state);
    frames(&mut h, &state, AUTOSAVE_FRAMES + 2);
    let asked = asks(&mut h);
    match asked.as_slice() {
        [MetaRequest::Cmd(MetaCmd::AddRule(rule))] => {
            assert_eq!(
                (rule.state.as_str(), rule.condition, rule.action),
                ("Hunt", 1, 1)
            );
            assert_eq!(rule.action_data, "/say hi");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn delete_rule_in_the_editor_asks_first() {
    let (mut h, state) = opened();
    open_rule(&mut h, &state, 2);
    click_named(&mut h, &state, "delete rule");
    assert!(asks(&mut h).is_empty());
    click_named(&mut h, &state, "delete rule yes");
    assert_eq!(asks(&mut h), [MetaRequest::Cmd(MetaCmd::DeleteRule(2))]);
    assert!(names(&h).iter().any(|n| n == "rule 0"), "back in the list");
}

#[test]
fn a_new_state_from_the_current_state_picker_gets_an_empty_first_rule() {
    let (mut h, state) = opened();
    click_named(&mut h, &state, "current state");
    click_named(&mut h, &state, "current state item + New state...");
    h.frame(&state);
    h.input.chars = "Bank".chars().collect();
    h.frame(&state);
    h.input.keys.push(vk::ENTER);
    h.frame(&state);
    let asked = asks(&mut h);
    match asked.as_slice() {
        [MetaRequest::Cmd(MetaCmd::AddRule(rule)), MetaRequest::Cmd(MetaCmd::SetState(s))] => {
            assert_eq!(rule.state, "Bank");
            assert_eq!((rule.condition, rule.action), (0, 0));
            assert_eq!(s, "Bank");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_source_view_applies_its_text_and_completes_what_is_typed() {
    let (mut h, state) = opened();
    click_named(&mut h, &state, "mode source");
    for want in ["source editor", "apply", "revert source"] {
        assert!(names(&h).iter().any(|n| n == want), "{want}");
    }
    click_named(&mut h, &state, "source editor");
    h.input.chars = "IF: ".chars().collect();
    h.frame(&state);
    h.frame(&state);
    // A colon and a space list what can follow.
    assert!(
        names(&h).iter().any(|n| n == "completion Always"),
        "{:?}",
        names(&h)
    );
    assert!(h.ui.windows.keeps_escape(WindowId::Meta));
    // Down and Enter take the second.
    h.input.keys.push(vk::DOWN);
    h.frame(&state);
    h.input.keys.push(vk::ENTER);
    h.frame(&state);
    assert!(!names(&h).iter().any(|n| n.starts_with("completion ")));
    click_named(&mut h, &state, "apply");
    assert_eq!(
        asks(&mut h),
        [MetaRequest::Cmd(MetaCmd::SetSource("IF: Always".into()))]
    );
}

#[test]
fn the_schedule_view_sends_the_meta_manager_s_commands() {
    let (mut h, state) = opened();
    click_named(&mut h, &state, "mode schedule");
    click_named(&mut h, &state, "manager");
    assert_eq!(
        asks(&mut h),
        [MetaRequest::Schedule(MetaScheduleCmd::Enabled(true))]
    );
    click_named(&mut h, &state, "schedule 0 enabled");
    assert_eq!(
        asks(&mut h),
        [MetaRequest::Schedule(MetaScheduleCmd::RuleEnabled(
            0, false
        ))]
    );
    // A click on the rule edits it and Save Rule sends it whole.
    click_named(&mut h, &state, "schedule 0 edit");
    click_named(&mut h, &state, "schedule save");
    let asked = asks(&mut h);
    assert!(
        matches!(
            asked.as_slice(),
            [MetaRequest::Schedule(MetaScheduleCmd::Update(0, r))] if r.meta == "sell.af"
        ),
        "{asked:?}"
    );
    click_named(&mut h, &state, "schedule 0 delete");
    assert_eq!(
        asks(&mut h),
        [MetaRequest::Schedule(MetaScheduleCmd::Delete(0))]
    );
}

#[test]
fn the_edit_meta_rule_window_edits_one_rule_and_shuts_on_close() {
    let (mut h, state) = opened();
    let r = edit_view().rules[1].clone();
    h.ui.windows.edit_meta_rule_in_window(1, r, 0.0);
    frames(&mut h, &state, 3);
    assert!(h.ui.windows.is_open(WindowId::MetaRule));
    assert!(
        h.ui.windows.is_open(WindowId::Meta),
        "the panel stays beside it"
    );
    let close = rule_control(&h, "back");
    let add = rule_control(&h, "actions add");
    click(&mut h, &state, add);
    click(&mut h, &state, close);
    h.frame(&state);
    let asked = asks(&mut h);
    assert!(
        matches!(
            asked.as_slice(),
            [MetaRequest::Cmd(MetaCmd::UpdateRule { index: 1, rule, .. })] if rule.action == 4
        ),
        "{asked:?}"
    );
    assert!(!h.ui.windows.is_open(WindowId::MetaRule));
}

#[test]
fn the_edit_meta_rule_window_shuts_when_the_meta_is_closed_under_it() {
    let (mut h, state) = opened();
    h.ui.windows.new_meta_rule_in_window("Sell", 0.0);
    frames(&mut h, &state, 3);
    assert!(h.ui.windows.is_open(WindowId::MetaRule));
    if let Some(edit) =
        h.ui.windows
            .automation
            .view
            .metas
            .as_mut()
            .and_then(|m| m.edit.as_mut())
    {
        edit.current_path = "C:\\Metas\\sell.af".into();
    }
    frames(&mut h, &state, 3);
    assert!(!h.ui.windows.is_open(WindowId::MetaRule));
    assert!(
        asks(&mut h).is_empty(),
        "nothing is saved into the other meta"
    );
}
