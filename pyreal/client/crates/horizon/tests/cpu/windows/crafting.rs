//! RynthSuite's Crafting window: Auto-confirm crafting, Make Kits and Make Kits When Low, every
//! change asked of the run controller as a `/ra autoconfirm` or `/ra kits` word.

use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::panels::automation::{AutomationRequest, CraftingView, KitRow};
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
        .crafting_controls
        .iter()
        .map(|(l, _)| l.clone())
        .collect()
}

fn control(h: &Harness, label: &str) -> Rect {
    h.ui.windows
        .crafting_controls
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

fn view() -> CraftingView {
    CraftingView {
        percent: 100,
        floor: 90,
        kits: vec![KitRow {
            name: "Plentiful Healing Kit".into(),
            can_make: 2,
            parts: "Treated Mandrake 2, Treated Hyssop 2, Combined Hyssop and Mandrake 0, Soft \
                    Bandages 3"
                .into(),
            chances: vec![
                ("Combine the herbs 100%".into(), false),
                ("Pack the kit 95%".into(), false),
            ],
            blocked: String::new(),
        }],
        status: "Idle.".into(),
        below: 2,
        up_to: 5,
        auto_status: "Off.".into(),
        ..CraftingView::default()
    }
}

/// The window open on `v`.
fn opened(state: &GameState, v: CraftingView) -> Harness {
    let mut h = Harness::with_built_in_art();
    h.ui.windows.automation.view.crafting = Some(v);
    h.frame(state);
    h.ui.windows.open(WindowId::Crafting, 0.0);
    h.frame(state);
    h.frame(state);
    assert!(h.ui.windows.is_open(WindowId::Crafting));
    let _ = asked(&mut h);
    h
}

#[test]
fn the_switches_ask_for_their_words_and_make_kits_asks_once_more_first() {
    let state = in_world();
    let mut h = opened(&state, view());
    click(&mut h, &state, "auto confirm");
    assert_eq!(asked(&mut h), [words("autoconfirm on")]);
    click(&mut h, &state, "kits when low");
    assert_eq!(asked(&mut h), [words("kits auto on")]);
    // The first press asks; Cancel takes it back, and Make Them starts the run.
    click(&mut h, &state, "make 0");
    assert!(asked(&mut h).is_empty());
    assert!(h.ui.windows.crafting_confirm);
    click(&mut h, &state, "make no");
    assert!(!h.ui.windows.crafting_confirm && asked(&mut h).is_empty());
    click(&mut h, &state, "make 0");
    click(&mut h, &state, "make yes");
    assert_eq!(asked(&mut h), [words("kits make")]);
    // Nothing is running, so Stop asks nothing.
    click(&mut h, &state, "kits stop");
    assert!(asked(&mut h).is_empty());
}

#[test]
fn a_number_typed_into_a_box_is_asked_for_as_it_is_typed() {
    let state = in_world();
    let mut h = opened(&state, view());
    click(&mut h, &state, "kit count");
    let _ = asked(&mut h);
    h.input.chars = "5".chars().collect();
    h.frame(&state);
    let set = asked(&mut h);
    assert_eq!(set.len(), 1, "{set:?}");
    assert_eq!(set[0][..2], words("kits count")[..]);
    assert!(set[0][2].contains('5') && set[0][2].len() == 2, "{set:?}");
}

#[test]
fn make_kits_waits_while_the_run_is_going_and_stop_stops_a_run() {
    let state = in_world();
    let mut h = opened(
        &state,
        CraftingView {
            run_on: true,
            ..view()
        },
    );
    click(&mut h, &state, "make 0");
    assert!(!h.ui.windows.crafting_confirm && asked(&mut h).is_empty());
    let mut h = opened(
        &state,
        CraftingView {
            running: true,
            ..view()
        },
    );
    click(&mut h, &state, "kits stop");
    assert_eq!(asked(&mut h), [words("kits stop")]);
}
