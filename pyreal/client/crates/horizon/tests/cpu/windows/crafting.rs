//! RynthSuite's Crafting window: Make Kits and the tinkering calculator, every change asked of the
//! run controller as a `/ra kits` or `/ra tinker` word, and the gear that opens its settings.

use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::panels::automation::{
    AutomationRequest, CraftingView, KitRow, TinkerItemRow, TinkerRow, TinkerStepRow, TinkerView,
};
use pyreal_horizon::ui::panels::WindowId;

use super::common::settings_tab;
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
fn make_kits_asks_once_more_first() {
    let state = in_world();
    let mut h = opened(&state, view());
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

/// The chances keep clear of Make Kits: as many pictures (letters) stand on the button with them
/// as without.
#[test]
fn no_chance_runs_under_make_kits() {
    let state = in_world();
    let on_button = |chances: Vec<(String, bool)>| {
        let mut v = view();
        v.kits[0].chances = chances;
        let h = opened(&state, v);
        let r = control(&h, "make 0");
        h.list
            .quads
            .iter()
            .filter(|q| q.tex.is_some())
            .filter(|q| {
                let d = q.dst;
                d.x < r.right() && d.right() > r.x && d.y < r.bottom() && d.bottom() > r.y
            })
            .count()
    };
    let bare = on_button(Vec::new());
    for under in [false, true] {
        let chances = vec![
            ("Combine the herbs 100%".into(), under),
            ("Pack the kit 95%".into(), under),
        ];
        assert_eq!(on_button(chances), bare, "under the floor: {under}");
    }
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

fn tinker() -> TinkerView {
    TinkerView {
        bench: 0,
        items: vec![
            TinkerItemRow {
                id: 7,
                name: "Steel Breastplate".into(),
                about: "Workmanship 7.00, 2 tinks.".into(),
                unassessed: false,
            },
            TinkerItemRow {
                id: 8,
                name: "Leather Cap".into(),
                about: "Workmanship 4.00, unassessed, estimated at 0 tinks.".into(),
                unassessed: true,
            },
        ],
        item: Some(0),
        rows: vec![
            TinkerRow {
                material: 34,
                name: "Peridot".into(),
                effect: "+1 Melee Defense".into(),
                imbue: true,
                ..TinkerRow::default()
            },
            TinkerRow {
                material: 64,
                name: "Steel".into(),
                effect: "+20 armor level".into(),
                tink: true,
                count: 2,
                bags: 3,
                ..TinkerRow::default()
            },
        ],
        steps: vec![
            TinkerStepRow {
                name: "Steel".into(),
                tinks: 2,
                bag: "8.00".into(),
                chance: "86%".into(),
                blocked: false,
                under: true,
            },
            TinkerStepRow {
                name: "Steel".into(),
                tinks: 3,
                bag: "-".into(),
                chance: "No full bag in your pack.".into(),
                blocked: true,
                under: false,
            },
        ],
        skills: "Armor Tinkering 250, Item Tinkering 120".into(),
        floor: 90,
        status: "Idle.".into(),
        ..TinkerView::default()
    }
}

#[test]
fn the_tinkering_page_asks_for_the_bench_the_item_the_counts_and_assessments() {
    let state = in_world();
    let mut h = opened(
        &state,
        CraftingView {
            tinker: tinker(),
            ..view()
        },
    );
    click(&mut h, &state, "page Tinkering");
    assert_eq!(h.ui.windows.crafting_tab, 1);
    assert!(asked(&mut h).is_empty());
    click(&mut h, &state, "bench Melee");
    assert_eq!(asked(&mut h), [words("tinker bench melee")]);
    click(&mut h, &state, "item next");
    assert_eq!(asked(&mut h), [words("tinker item 8")]);
    click(&mut h, &state, "more Steel");
    assert_eq!(asked(&mut h), [words("tinker count 64 3")]);
    click(&mut h, &state, "fewer Steel");
    assert_eq!(asked(&mut h), [words("tinker count 64 1")]);
    click(&mut h, &state, "apply Peridot");
    assert_eq!(asked(&mut h), [words("tinker count 34 1")]);
    click(&mut h, &state, "assess");
    assert_eq!(asked(&mut h), [words("tinker assess")]);
    // The Kits page is a tab away, as it was.
    click(&mut h, &state, "page Kits");
    assert_eq!(h.ui.windows.crafting_tab, 0);
    let _ = control(&h, "make 0");
}

#[test]
fn with_nothing_left_to_assess_the_key_asks_nothing() {
    let state = in_world();
    let mut v = tinker();
    v.items.truncate(1);
    let mut h = opened(
        &state,
        CraftingView {
            tinker: v,
            ..view()
        },
    );
    h.ui.windows.crafting_tab = 1;
    h.frame(&state);
    click(&mut h, &state, "assess");
    assert!(asked(&mut h).is_empty());
}

#[test]
fn apply_asks_once_more_and_waits_while_it_can_not_go() {
    let state = in_world();
    let mut v = tinker();
    v.apply_off = "Assess the item to determine its tink count.".into();
    let mut h = opened(
        &state,
        CraftingView {
            tinker: v.clone(),
            ..view()
        },
    );
    h.ui.windows.crafting_tab = 1;
    h.frame(&state);
    click(&mut h, &state, "tinker apply");
    assert!(!h.ui.windows.tinker_confirm && asked(&mut h).is_empty());
    v.apply_off.clear();
    h.ui.windows.automation.view.crafting = Some(CraftingView {
        tinker: v.clone(),
        ..view()
    });
    h.frame(&state);
    // The first press asks; Cancel takes it back, and Apply It starts.
    click(&mut h, &state, "tinker apply");
    assert!(h.ui.windows.tinker_confirm && asked(&mut h).is_empty());
    click(&mut h, &state, "tinker no");
    assert!(!h.ui.windows.tinker_confirm && asked(&mut h).is_empty());
    click(&mut h, &state, "tinker apply");
    click(&mut h, &state, "tinker yes");
    assert_eq!(asked(&mut h), [words("tinker apply")]);
    // Nothing runs, so Stop asks nothing; once it runs, Stop stops it.
    click(&mut h, &state, "tinker stop");
    assert!(asked(&mut h).is_empty());
    h.ui.windows.automation.view.crafting = Some(CraftingView {
        tinker: TinkerView { running: true, ..v },
        ..view()
    });
    h.frame(&state);
    click(&mut h, &state, "tinker stop");
    assert_eq!(asked(&mut h), [words("tinker stop")]);
}

#[test]
fn min_chance_typed_is_asked_for_as_it_is_typed() {
    let state = in_world();
    let mut h = opened(
        &state,
        CraftingView {
            tinker: TinkerView {
                floor: 0,
                ..tinker()
            },
            ..view()
        },
    );
    h.ui.windows.crafting_tab = 1;
    h.frame(&state);
    click(&mut h, &state, "tinker floor");
    let _ = asked(&mut h);
    h.input.chars = "5".chars().collect();
    h.frame(&state);
    let set = asked(&mut h);
    assert_eq!(set.len(), 1, "{set:?}");
    assert_eq!(set[0][..2], words("tinker floor")[..]);
    assert!(set[0][2].contains('5') && set[0][2].len() == 2, "{set:?}");
}

#[test]
fn the_gear_opens_the_crafting_tab_of_rynthsuite_settings() {
    let state = in_world();
    let mut h = opened(&state, view());
    click(&mut h, &state, "settings");
    assert!(h.ui.windows.is_open(WindowId::RynthSettings));
    assert_eq!(settings_tab(&h), "Crafting");
}
