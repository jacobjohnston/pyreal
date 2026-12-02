//! Connect Claude in each state: no key, a key pasted and not tested, testing, working, refused,
//! a test that could not tell, a paste that isn't a key, a key kept, and a client that can't reach
//! Claude. Its buttons ask once each (Remove only on a second press), its pickers ask their
//! values, closing it forgets a key pasted and not saved, and every line keeps to the text rules.

use pyreal_client_contract::UiRequest;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::panels::connect_claude::{
    ConnectRequest, ConnectView, TestShown, CONSOLE_NOTE, CONSOLE_URL, DISCLOSURE, INTRO,
    KEPT_LINE, NO_KEY, NO_REACH, TOLD_NOTE,
};
use pyreal_horizon::ui::panels::WindowId;

use super::automation::{breaks_text_rules, in_world};
use crate::Harness;

const SHOWN: &str = "sk-ant-\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}Q7fA";

pub(crate) fn view() -> ConnectView {
    ConnectView {
        reach: true,
        model: 0,
        daily_cents: 100,
        per_player_hour: 10,
        today: "4 cents on 38 replies".into(),
        month: "1 dollar 10 cents".into(),
        ..ConnectView::default()
    }
}

fn open_with(v: ConnectView) -> (Harness, GameState) {
    let state = in_world();
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    h.ui.windows.open(WindowId::ConnectClaude, 0.0);
    h.ui.windows.connect_claude.view = v;
    h.frame(&state);
    h.frame(&state);
    assert!(h.ui.windows.is_open(WindowId::ConnectClaude));
    (h, state)
}

fn texts(h: &Harness) -> Vec<String> {
    h.ui.windows.connect_claude.texts.clone()
}

fn labels(h: &Harness) -> Vec<String> {
    h.ui.windows
        .connect_claude
        .controls
        .iter()
        .map(|(l, _)| l.clone())
        .collect()
}

fn has(t: &[String], want: &str) {
    assert!(t.iter().any(|l| l == want), "{want:?} in {t:#?}");
}

fn control(h: &Harness, label: &str) -> Rect {
    h.ui.windows
        .connect_claude
        .controls
        .iter()
        .find(|(l, _)| l == label)
        .unwrap_or_else(|| panic!("no {label:?}"))
        .1
}

/// Click `label`; the window's requests and the game's.
fn click(h: &mut Harness, state: &GameState, label: &str) -> (Vec<ConnectRequest>, Vec<UiRequest>) {
    h.ui.windows.connect_claude.requests.clear();
    let r = control(h, label);
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    let mut out = h.frame(state).requests;
    h.press();
    out.extend(h.frame(state).requests);
    h.release();
    out.extend(h.frame(state).requests);
    out.extend(h.frame(state).requests);
    (
        std::mem::take(&mut h.ui.windows.connect_claude.requests),
        out,
    )
}

fn all_follow_the_text_rules(t: &[String]) {
    for l in t {
        assert!(breaks_text_rules(l).is_none(), "{l}");
    }
}

#[test]
fn with_no_key_it_says_how_to_get_one_and_what_players_are_told() {
    let (mut h, state) = open_with(view());
    let t = texts(&h);
    for w in [
        INTRO,
        NO_KEY,
        KEPT_LINE,
        "Model",
        "Claude Haiku 5.5, the cheapest",
        "Daily limit",
        "1 dollar",
        "Replies per player",
        "10 an hour",
        "Spent today: 4 cents on 38 replies. This month: 1 dollar 10 cents.",
        CONSOLE_NOTE,
        "What Players Are Told",
        &format!("\"{DISCLOSURE}\""),
        TOLD_NOTE,
    ] {
        has(&t, w);
    }
    all_follow_the_text_rules(&t);
    // Nothing to test, save or remove yet: those ask nothing.
    for b in ["Test", "Save", "Remove Key"] {
        assert!(click(&mut h, &state, b).0.is_empty(), "{b}");
    }
    assert_eq!(click(&mut h, &state, "Paste").0, [ConnectRequest::Paste]);
    let (asked, game) = click(&mut h, &state, "Get a Key at platform.claude.com");
    assert!(asked.is_empty());
    assert!(game.contains(&UiRequest::ChatLinkClicked(CONSOLE_URL.to_owned())));
}

#[test]
fn a_pasted_key_shows_only_its_last_four_and_can_be_tested_and_saved() {
    let (mut h, state) = open_with(ConnectView {
        shown: Some(SHOWN.into()),
        pasted: true,
        ..view()
    });
    let t = texts(&h);
    has(&t, SHOWN);
    assert!(t.iter().all(|l| !l.contains("api03")));
    assert_eq!(click(&mut h, &state, "Test").0, [ConnectRequest::Test]);
    assert_eq!(click(&mut h, &state, "Save").0, [ConnectRequest::Save]);
}

#[test]
fn each_test_result_is_said_beside_the_key_with_why() {
    for (tested, word, why) in [
        (TestShown::Testing, "Testing...", None),
        (TestShown::Works, "Works", None),
        (
            TestShown::Refused("Anthropic refused this key.".into()),
            "Refused",
            Some("Anthropic refused this key."),
        ),
        (
            TestShown::Failed("Anthropic is busy. Try again in a moment.".into()),
            "Not tested",
            Some("Anthropic is busy. Try again in a moment."),
        ),
    ] {
        let (h, _) = open_with(ConnectView {
            shown: Some(SHOWN.into()),
            kept: true,
            tested,
            ..view()
        });
        let t = texts(&h);
        has(&t, word);
        if let Some(w) = why {
            has(&t, w);
        }
        all_follow_the_text_rules(&t);
    }
}

#[test]
fn a_paste_that_is_not_a_key_and_a_client_that_cannot_reach_claude_say_so() {
    let bad = "That doesn't look like a Claude API key. Keys start with sk-ant-.";
    let (h, _) = open_with(ConnectView {
        problem: Some(bad.into()),
        ..view()
    });
    has(&texts(&h), bad);
    let (mut h, state) = open_with(ConnectView {
        reach: false,
        ..view()
    });
    has(&texts(&h), NO_REACH);
    assert!(
        click(&mut h, &state, "Paste").0.is_empty(),
        "Paste does nothing"
    );
    all_follow_the_text_rules(&texts(&h));
}

#[test]
fn a_kept_key_is_removed_only_on_a_second_press() {
    let (mut h, state) = open_with(ConnectView {
        shown: Some(SHOWN.into()),
        kept: true,
        tested: TestShown::Works,
        ..view()
    });
    assert!(click(&mut h, &state, "Remove Key").0.is_empty());
    has(&labels(&h), "Press Again to Remove");
    assert_eq!(
        click(&mut h, &state, "Press Again to Remove").0,
        [ConnectRequest::Remove]
    );
    has(&labels(&h), "Remove Key");
    // Save is for a pasted key: nothing to save.
    assert!(click(&mut h, &state, "Save").0.is_empty());
}

#[test]
fn the_pickers_ask_the_model_the_daily_limit_and_the_replies_per_player() {
    let (mut h, state) = open_with(view());
    let step = |h: &mut Harness, label: &str| {
        let r = control(h, label);
        h.ui.windows.connect_claude.requests.clear();
        // The stepper's right arrow.
        h.move_to(r.right() - 6.0, r.y + r.h / 2.0);
        h.frame(&state);
        h.press();
        h.frame(&state);
        h.release();
        h.frame(&state);
        std::mem::take(&mut h.ui.windows.connect_claude.requests)
    };
    assert_eq!(step(&mut h, "Model"), [ConnectRequest::Model(1)]);
    has(&texts(&h), "Claude Sonnet 5.5");
    assert_eq!(
        step(&mut h, "Daily limit"),
        [ConnectRequest::DailyCents(200)]
    );
    has(&texts(&h), "2 dollars");
    assert_eq!(
        step(&mut h, "Replies per player"),
        [ConnectRequest::PerPlayerHour(15)]
    );
    has(&texts(&h), "15 an hour");
    all_follow_the_text_rules(&texts(&h));
}

#[test]
fn closing_the_window_forgets_a_key_pasted_and_not_saved() {
    let (mut h, state) = open_with(ConnectView {
        shown: Some(SHOWN.into()),
        pasted: true,
        ..view()
    });
    h.ui.windows.connect_claude.requests.clear();
    h.ui.windows.close(WindowId::ConnectClaude);
    h.frame(&state);
    assert_eq!(
        h.ui.windows.connect_claude.requests,
        [ConnectRequest::Closed]
    );
}
