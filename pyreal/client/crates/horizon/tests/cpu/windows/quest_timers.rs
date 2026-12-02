//! The Journal's Timers tab on a world without the quest-timers extension: Refresh sends
//! `/myquests` at most once a minute, and a world that turns quest timers off has no Refresh.

use std::sync::Arc;

use pyreal_horizon::art::{Art, Family};
use pyreal_horizon::draw::{DrawList, Rect};
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::paint::{Painter, TextStyle};
use pyreal_horizon::ui::panels::{JournalTab, WindowId};
use pyreal_plugin_api::{FeatureRule, WorldPolicy};

use crate::Harness;

fn on_timers(state: &GameState) -> Harness {
    let mut h = Harness::with_built_in_art();
    h.ui.windows.open(WindowId::Journal, 0.0);
    h.ui.windows.show_journal_tab(JournalTab::Timers);
    h.frame(state);
    h.frame(state);
    h
}

/// Press at Refresh's place, at the right of the tab's top, and what was typed.
fn press_refresh(h: &mut Harness, state: &GameState) -> Vec<String> {
    let r =
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(w, _)| *w == WindowId::Journal)
            .map(|(_, r)| r)
            .expect("the Journal is open");
    h.move_to(r.right() - 58.0, r.y + 78.0);
    h.frame(state);
    h.press();
    let out = h.frame(state);
    h.release();
    h.frame(state);
    out.chat
}

fn world() -> GameState {
    GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        ..GameState::default()
    }
}

#[test]
fn refresh_sends_my_quests_and_then_waits_a_minute() {
    let state = world();
    let mut h = on_timers(&state);
    assert_eq!(press_refresh(&mut h, &state), ["/myquests"]);
    assert!(
        press_refresh(&mut h, &state).is_empty(),
        "not again within the minute"
    );
}

#[test]
fn a_world_that_turns_quest_timers_off_has_no_refresh() {
    let mut state = world();
    let mut policy = WorldPolicy::published(std::collections::BTreeMap::new());
    policy
        .features
        .insert("quest_timers".into(), FeatureRule::Deny);
    state.world_policy = std::sync::Arc::new(policy);
    let mut h = on_timers(&state);
    assert!(press_refresh(&mut h, &state).is_empty());
}

/// The Journal's place on screen.
fn journal_rect(h: &Harness) -> Rect {
    let k = h.ui.layout_scale(h.screen);
    h.ui.windows
        .rects(k)
        .into_iter()
        .find(|(w, _)| *w == WindowId::Journal)
        .map(|(_, r)| r)
        .expect("the Journal is open")
}

#[test]
fn a_long_name_is_cut_at_its_end_and_a_short_one_is_kept_whole() {
    let art = Art::new(Arc::new(pyreal_horizon::pieces::Pieces::built_in()));
    let mut list = DrawList::default();
    let p = Painter {
        list: &mut list,
        art: &art,
        scale: 1.0,
        screen: (1920.0, 1080.0),
        fade: 1.0,
    };
    let style = TextStyle::new(Family::Body, 13.0, 0xFFFF_FFFF);
    let (shown, cut) = pyreal_ui_kit::widgets::end_ellipsis(&p, &style, LONG_NAME, 260.0);
    assert!(cut);
    assert!(
        shown.starts_with("Picked Up Broken Green Mire") && shown.ends_with('\u{2026}'),
        "{shown}"
    );
    assert!(p.measure(&style, &shown) <= 260.0);
    let short = "Picked Up Broken Green Mire Yari";
    assert_eq!(
        pyreal_ui_kit::widgets::end_ellipsis(&p, &style, short, 260.0),
        (short.to_owned(), false)
    );
}

#[test]
fn only_a_cut_timer_name_shows_whole_in_a_tooltip() {
    let state = like_the_report();
    let mut h = on_timers(&state);
    let r = journal_rect(&h);
    let mut tips = Vec::new();
    // Down the Timer column, over every row.
    let mut y = r.y + 100.0;
    while y < r.bottom() - 60.0 {
        h.move_to(r.x + 60.0, y);
        h.frame(&state);
        if let Some((title, _)) = h.ui.windows.tip() {
            tips.push(title.clone());
        }
        y += 4.0;
    }
    assert!(!tips.is_empty(), "the cut name has a tooltip");
    assert!(tips.iter().all(|t| t == LONG_NAME), "{tips:?}");
}

/// Each screen the tests try: a short one, which shrinks the interface, and one for each step of
/// the interface scale.
const SCREENS: [((f32, f32), Option<f32>); 5] = [
    ((1440.0, 810.0), None),
    ((1920.0, 1080.0), Some(1.0)),
    ((2560.0, 1440.0), Some(1.5)),
    ((2880.0, 1800.0), Some(2.0)),
    ((4320.0, 2700.0), Some(3.0)),
];

#[test]
fn nothing_at_the_top_or_foot_of_the_timers_tab_overlaps_at_any_scale() {
    use pyreal_client_contract::journal::QuestTimerView;
    let mut state = like_the_report();
    // Counts as long as the views' captions get.
    state
        .journal
        .quests
        .extend((0..9_945).map(|n| QuestTimerView {
            name: format!("killtask{n}"),
            title: format!("Kill Task {n}"),
            ..QuestTimerView::default()
        }));
    for (screen, scale) in SCREENS {
        let mut h = Harness::with_built_in_art();
        h.ui = pyreal_horizon::ui::HorizonUi::new(
            Arc::new(Art::new(Arc::new(
                pyreal_horizon::pieces::Pieces::built_in(),
            ))),
            pyreal_horizon::options::HorizonOptions {
                scale,
                ..Default::default()
            },
        );
        h.screen = screen;
        h.ui.windows.open(WindowId::Journal, 0.0);
        h.ui.windows.show_journal_tab(JournalTab::Timers);
        h.frame(&state);
        h.frame(&state);
        let k = h.ui.layout_scale(screen);
        let r = journal_rect(&h);
        h.move_to(r.right() - 58.0 * k, r.y + 78.0 * k);
        h.frame(&state);
        h.press();
        let out = h.frame(&state);
        h.release();
        h.frame(&state);
        assert_eq!(out.chat, ["/myquests"], "Refresh at {screen:?}");
        let parts = h.ui.windows.timers_parts.clone();
        let names: Vec<&str> = parts.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(
            names,
            [
                "Running and ready",
                "Every quest (9999)",
                "Kill tasks (9953)",
                "Refresh",
                "Alert me when quest timers are ready",
                "Status"
            ],
            "at {screen:?}"
        );
        for (i, (a, ra)) in parts.iter().enumerate() {
            assert!(
                ra.x >= r.x && ra.right() <= r.right(),
                "{a} {ra:?} outside the window {r:?} at {screen:?}"
            );
            for (b, rb) in &parts[i + 1..] {
                let apart = ra.right() <= rb.x
                    || rb.right() <= ra.x
                    || ra.bottom() <= rb.y
                    || rb.bottom() <= ra.y;
                assert!(apart, "{a} {ra:?} overlaps {b} {rb:?} at {screen:?}");
            }
        }
        // The countdown is shown whole, and on Refresh's tooltip.
        let status = parts.last().expect("the status").1;
        h.move_to(status.x + 2.0, status.y + status.h / 2.0);
        h.frame(&state);
        assert!(
            h.ui.windows.tip().is_none(),
            "the status is cut at {screen:?}"
        );
        let refresh = parts[3].1;
        h.move_to(refresh.x + refresh.w / 2.0, refresh.y + refresh.h / 2.0);
        h.frame(&state);
        let tip = h.ui.windows.tip().expect("Refresh's tooltip");
        assert!(
            tip.1
                .iter()
                .any(|l| l.starts_with("Refresh works again in")),
            "{tip:?}"
        );
    }
}

/// The long notebook page name in [`like_the_report`].
pub(crate) const LONG_NAME: &str =
    "Picked Up Broken Green Mire Yoroi Cuirass Quest from Green Mire Yoroi Cuirass";

/// A world without the quest-timers extension, its quests read with `/myquests`, as in the
/// developer's report: 54 quests, 8 of them kill tasks, and notebook pages with long names.
pub(crate) fn like_the_report() -> GameState {
    use pyreal_client_contract::journal::{JournalPage, JournalView, QuestTimerView};
    let clock = 10_000.0;
    let wall = 1_763_380_800;
    let running = |name: &str, title: &str, solves: u32, minutes: f64| QuestTimerView {
        name: name.into(),
        title: title.into(),
        solves,
        max_solves: -1,
        min_delta: 72_000,
        ready_at: Some(clock + minutes * 60.0),
    };
    let mut quests = vec![
        running("lilithabow", "Gave Lilitha's Bow to Eldrista.", 1, 296.0),
        running("fledgemastertusk", "Fledge Master's Tusk Quest", 1, 299.0),
        running("shoushidrifttrophy", "Shoushidrifttrophy", 5, 1166.0),
        running("yaraqunbiddendoor", "Yaraqunbiddendoor", 5, 1170.0),
        running("sanamardrifttrophy", "Sanamardrifttrophy", 5, 1172.0),
    ];
    quests.extend((0..8).map(|n| QuestTimerView {
        name: format!("killtask{n}"),
        title: format!("Kill Task {n}"),
        solves: 12,
        max_solves: 50,
        ..QuestTimerView::default()
    }));
    quests.extend((0..41).map(|n| QuestTimerView {
        name: format!("flag{n}"),
        title: format!("Flag {n}"),
        solves: 1,
        max_solves: 1,
        ..QuestTimerView::default()
    }));
    let page = |n: u32, title: &str| JournalPage {
        title: title.into(),
        page_number: n,
        timer_running: true,
        timer_stamp: clock - 60.0,
        ..JournalPage::default()
    };
    GameState {
        clock,
        wall,
        journal: JournalView {
            pages: vec![
                page(1, "Holtburgunbiddendoor"),
                page(2, LONG_NAME),
                page(3, "Picked Up Broken Green Mire Yari"),
            ],
            loaded: true,
            quests,
            quests_known: true,
            quests_read: Some(wall - 120),
            ..JournalView::default()
        },
        ..world()
    }
}
