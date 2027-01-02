//! RynthSuite's Timed Commands window: its lists as tabs, a row a command, and every edit asked of
//! the run controller as a `/ra timed` word.

use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::panels::automation::{AutomationRequest, TimedRow};
use pyreal_horizon::ui::panels::WindowId;

use super::common::wheel_to_end;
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
        .timed_controls
        .iter()
        .map(|(l, _)| l.clone())
        .collect()
}

fn control(h: &Harness, label: &str) -> Rect {
    h.ui.windows
        .timed_controls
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

/// The words asked since the last call.
fn asked(h: &mut Harness) -> Vec<Vec<String>> {
    h.ui.windows
        .automation
        .take_requests()
        .into_iter()
        .filter_map(|r| match r {
            AutomationRequest::Word(w) => Some(w),
            _ => None,
        })
        .collect()
}

fn words(s: &str) -> Vec<String> {
    s.split_whitespace().map(str::to_owned).collect()
}

/// The window open with one command in this character's list.
fn opened(state: &GameState) -> Harness {
    let mut h = Harness::with_built_in_art();
    h.ui.windows.automation.view.timed[0] = vec![TimedRow {
        command: "/say hello".into(),
        seconds: 30,
        first_after: 0,
        enabled: true,
        macro_only: false,
        next: "in 0:20".into(),
    }];
    h.frame(state);
    h.ui.windows.open(WindowId::TimedCommands, 0.0);
    h.frame(state);
    h.frame(state);
    assert!(h.ui.windows.is_open(WindowId::TimedCommands));
    let _ = asked(&mut h);
    h
}

#[test]
fn each_control_of_a_row_asks_for_its_ra_timed_word() {
    let state = in_world();
    let mut h = opened(&state);
    for name in [
        "command 0",
        "seconds 0",
        "first 0",
        "on 0",
        "macro 0",
        "run 0",
        "remove 0",
    ] {
        assert!(
            labels(&h).iter().any(|l| l == name),
            "{name} in {:?}",
            labels(&h)
        );
    }
    click(&mut h, &state, "on 0");
    assert_eq!(asked(&mut h), [words("timed char off 1")]);
    click(&mut h, &state, "macro 0");
    assert_eq!(asked(&mut h), [words("timed char set 1 macro on")]);
    click(&mut h, &state, "run 0");
    assert_eq!(asked(&mut h), [words("timed char run 1")]);
    // Typing into the seconds box sets it as it is typed.
    click(&mut h, &state, "seconds 0");
    let _ = asked(&mut h);
    h.input.chars = "5".chars().collect();
    h.frame(&state);
    let set = asked(&mut h);
    assert_eq!(set.len(), 1, "{set:?}");
    assert_eq!(set[0][..5], words("timed char set 1 seconds")[..]);
    assert!(set[0][5].contains('5') && set[0][5].len() == 3, "{set:?}");
    // Leaving the box starts the interval again, once.
    let typed = set[0][5].clone();
    click(&mut h, &state, "command 0");
    assert_eq!(
        asked(&mut h),
        [words(&format!("timed char set 1 every {typed}"))]
    );
    click(&mut h, &state, "seconds 0");
    click(&mut h, &state, "command 0");
    assert!(asked(&mut h).is_empty(), "left as it was");
    click(&mut h, &state, "remove 0");
    assert_eq!(asked(&mut h), [words("timed char remove 1")]);
}

#[test]
fn add_command_asks_for_a_blank_row_in_the_list_shown() {
    let state = in_world();
    let mut h = opened(&state);
    click(&mut h, &state, "list This server");
    assert_eq!(h.ui.windows.timed_tab, 1);
    assert!(
        !labels(&h).iter().any(|l| l == "command 0"),
        "the server's list is empty"
    );
    click(&mut h, &state, "Add Command");
    assert_eq!(asked(&mut h), [words("timed server blank")]);
}

#[test]
fn a_list_longer_than_the_window_starts_at_its_first_row_and_scrolls_to_its_last() {
    let state = in_world();
    let mut h = opened(&state);
    let list = &mut h.ui.windows.automation.view.timed[0];
    *list = (0..40).map(|_| list[0].clone()).collect();
    h.frame(&state);
    let bar = control(&h, "scroll");
    assert!(control(&h, "on 0").y >= bar.y);
    wheel_to_end(&mut h, &state, bar);
    let last = control(&h, "on 39");
    assert!(last.y > bar.y && last.bottom() <= bar.bottom());
}
