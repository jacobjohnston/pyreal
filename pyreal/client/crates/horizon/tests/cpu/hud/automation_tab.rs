//! The log window's Automation tab: it comes with the first feature switched on and goes with the
//! last, stays to say why after a stop until it is read, keeps its glyph in the chip's place
//! running or paused at any width and scale, keeps its sentence while running, shows only
//! automation's lines with their tags, counts them unread, and Enter on it goes to the tab last
//! talked from. Old HUD layouts naming the strip that was removed load without it.

use pyreal_client_contract::chat::mainchat::ChatFocusView;
use pyreal_horizon::chat_tabs::AUTOMATION;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::chat::automation_tab::{
    self, GLYPH, GO, GO_LABEL, GO_TIP, HELD_AWAY, HELD_CONTROLS, HOLD, PAUSED, PAUSE_TIP,
    RESUME_TIP, RUNNING, STOPPED, STOPPED_TIP,
};
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::input::vk;
use pyreal_horizon::ui::panels::automation::{FeatureView, LogKind, LogLine, RunState};
use pyreal_plugin_api::BotFeature;

use crate::Harness;

fn in_world() -> GameState {
    let mut focus = ChatFocusView {
        focus: 1,
        ..ChatFocusView::default()
    };
    for f in [1, 3, 8] {
        focus.enabled[f] = true;
        focus.selectable[f] = true;
    }
    GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        chat_focus: focus,
        ..GameState::default()
    }
}

fn line(n: u64, kind: LogKind, text: &str) -> LogLine {
    LogLine {
        at: 1_800_000_000 + n,
        kind,
        routine: false,
        text: text.into(),
    }
}

/// Auto-Buff switched on, or off.
fn buff(h: &mut Harness, on: bool) {
    let v = &mut h.ui.windows.automation.view;
    v.features.clear();
    if on {
        v.features.insert(
            BotFeature::SelfBuff,
            FeatureView {
                on: true,
                ..FeatureView::default()
            },
        );
    }
}

/// The run at `run`, its features on while it is anything but off or stopped.
fn set_run(h: &mut Harness, run: RunState) {
    buff(h, run.is_on() && run != RunState::Stopped);
    h.ui.windows.automation.view.run = run;
}

fn control(h: &Harness, name: &str) -> Option<Rect> {
    h.ui.hud.log.control(name)
}

fn click(h: &mut Harness, state: &GameState, r: Rect) {
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.frame(state);
    h.press();
    h.frame(state);
    h.release();
    h.frame(state);
    h.move_to(0.0, 0.0);
    h.frame(state);
}

fn show(h: &mut Harness, state: &GameState, tab: &str) {
    let r = control(h, tab).unwrap_or_else(|| panic!("no {tab} tab"));
    click(h, state, r);
}

/// The docked window's tab names, in order, and where its new-tab button stands.
fn docked_row(h: &Harness) -> Vec<String> {
    let tabs = &h.ui.hud.log.tabs;
    tabs.in_window(0)
        .into_iter()
        .filter_map(|id| tabs.tab(id).map(pyreal_horizon::chat_tabs::Tab::title))
        .collect()
}

fn sentence(h: &Harness) -> Option<String> {
    h.ui.hud
        .log
        .automation_shown()
        .last()
        .map(|(s, _)| s.clone())
}

#[test]
fn the_tab_comes_with_the_first_feature_and_goes_with_the_last() {
    let state = in_world();
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    assert!(h.ui.hud.log.tabs.automation().is_none());
    assert!(control(&h, AUTOMATION).is_none());
    set_run(&mut h, RunState::Running);
    h.frame(&state);
    let row = docked_row(&h);
    assert_eq!(row.last().map(String::as_str), Some(AUTOMATION), "{row:?}");
    let tab = control(&h, AUTOMATION).expect("drawn");
    let add = control(&h, "Add Tab").expect("the new-tab button");
    assert!(tab.right() <= add.x + 1.0, "before the new-tab button");
    // A paused or held run keeps it.
    for run in [
        RunState::Paused,
        RunState::HeldByControls,
        RunState::HeldAway,
    ] {
        set_run(&mut h, run);
        h.frame(&state);
        assert!(h.ui.hud.log.tabs.automation().is_some(), "{run:?}");
    }
    // A tab added stays before it.
    set_run(&mut h, RunState::Running);
    h.frame(&state);
    let add = control(&h, "Add Tab").expect("the new-tab button");
    click(&mut h, &state, add);
    h.input.keys.push(vk::ESCAPE);
    h.frame(&state);
    let row = docked_row(&h);
    assert_eq!(row.len(), 7, "{row:?}");
    assert_eq!(row.last().map(String::as_str), Some(AUTOMATION), "{row:?}");
    // The last feature switched off: it goes, and the settings never named it.
    set_run(&mut h, RunState::Off);
    let out = h.frame(&state);
    assert!(h.ui.hud.log.tabs.automation().is_none());
    assert!(control(&h, AUTOMATION).is_none());
    assert!(out
        .settings
        .iter()
        .all(|(_, v)| !v.split(',').any(|w| w == AUTOMATION)));
    assert!(!h
        .ui
        .hud
        .log
        .tabs
        .entries()
        .iter()
        .any(|(_, v)| v == AUTOMATION));
}

#[test]
fn a_stop_with_nothing_left_on_keeps_the_tab_until_it_is_read_and_left() {
    let state = in_world();
    let mut h = Harness::with_built_in_art();
    set_run(&mut h, RunState::Running);
    h.frame(&state);
    set_run(&mut h, RunState::Stopped);
    h.ui.windows.automation.view.log = vec![line(
        1,
        LogKind::Refusal,
        "This server no longer allows Auto-Combat. It has stopped.",
    )];
    for _ in 0..30 {
        h.frame(&state);
    }
    assert!(h.ui.hud.log.tabs.automation().is_some(), "unread, it stays");
    assert!(control(&h, &format!("Unread {AUTOMATION}")).is_some());
    show(&mut h, &state, AUTOMATION);
    assert_eq!(sentence(&h).as_deref(), Some(STOPPED));
    let glyph = control(&h, GLYPH).expect("the glyph");
    h.move_to(glyph.x + glyph.w / 2.0, glyph.y + glyph.h / 2.0);
    h.frame(&state);
    assert_eq!(h.ui.hud.log.glyph_tip(), Some(STOPPED_TIP));
    h.move_to(0.0, 0.0);
    let shown = h.ui.hud.log.automation_shown();
    let (text, colour) = &shown[0];
    assert_eq!(
        text,
        "[Automation] This server no longer allows Auto-Combat. It has stopped."
    );
    assert_eq!(*colour, pyreal_horizon::ui::panels::automation::NO, "red");
    for _ in 0..30 {
        h.frame(&state);
    }
    assert!(h.ui.hud.log.tabs.automation().is_some(), "while it is read");
    show(&mut h, &state, "Main");
    h.frame(&state);
    assert!(h.ui.hud.log.tabs.automation().is_none(), "read and left");
    // A feature switched on again brings it back.
    set_run(&mut h, RunState::Running);
    h.frame(&state);
    assert!(h.ui.hud.log.tabs.automation().is_some());
}

#[test]
fn the_glyph_stands_where_the_chip_does_running_or_paused_at_every_width_and_scale() {
    let state = in_world();
    for scale in [0.75, 1.0, 1.5, 2.0] {
        for width in [320.0, 480.0, 700.0] {
            let mut h = Harness::with_built_in_art();
            h.screen = (2560.0, 1440.0);
            h.ui.options.scale = Some(scale);
            h.ui.hud.log.tabs.place_mut(0).size = Some((width, 230.0));
            h.frame(&state);
            // The chip on the Main tab, then the glyph on the Automation tab.
            let chip = control(&h, "Chat Destination").expect("the chip");
            set_run(&mut h, RunState::Running);
            h.frame(&state);
            show(&mut h, &state, AUTOMATION);
            let at = |h: &mut Harness, run| {
                set_run(h, run);
                h.frame(&state);
                h.frame(&state);
                control(h, GLYPH).expect("the glyph")
            };
            let running = at(&mut h, RunState::Running);
            let at_ = format!("{scale} {width}");
            for run in [
                RunState::Paused,
                RunState::HeldByControls,
                RunState::HeldAway,
                RunState::Stopped,
                RunState::Running,
            ] {
                assert_eq!(at(&mut h, run), running, "{run:?} at {at_}");
            }
            assert!(
                (running.x - chip.x).abs() <= 0.5,
                "{running:?} {chip:?} {at_}"
            );
            assert!(
                (running.y - chip.y).abs() <= 0.5,
                "{running:?} {chip:?} {at_}"
            );
            assert!(
                (running.h - chip.h).abs() <= 1.0,
                "{running:?} {chip:?} {at_}"
            );
        }
    }
}

#[test]
fn the_sentence_and_the_tooltip_say_where_the_run_stands_and_never_change_while_it_runs() {
    let state = in_world();
    let mut h = Harness::with_built_in_art();
    set_run(&mut h, RunState::Running);
    h.frame(&state);
    show(&mut h, &state, AUTOMATION);
    let what = [
        "Auto-Buff: casting Strength Self VII, waiting for the server.",
        "Auto-Combat: attacking Lv38 Drudge Prowler, high at 85 percent power and still going.",
        "Idle: Nothing else to do.",
    ];
    for (n, text) in what.iter().enumerate() {
        h.ui.windows
            .automation
            .view
            .log
            .push(line(n as u64, LogKind::Plain, text));
        h.ui.windows.automation.view.run_line = (*text).to_owned();
        for _ in 0..5 {
            h.frame(&state);
            assert_eq!(sentence(&h).as_deref(), Some(RUNNING));
        }
    }
    for (run, said) in [
        (RunState::HeldByControls, HELD_CONTROLS),
        (RunState::HeldAway, HELD_AWAY),
        (RunState::Paused, PAUSED),
        (RunState::Running, RUNNING),
    ] {
        set_run(&mut h, run);
        h.frame(&state);
        assert_eq!(sentence(&h).as_deref(), Some(said), "{run:?}");
        assert_eq!(automation_tab::sentence(run), said);
    }
    let glyph = control(&h, GLYPH).expect("the glyph");
    h.move_to(glyph.x + glyph.w / 2.0, glyph.y + glyph.h / 2.0);
    h.frame(&state);
    assert_eq!(h.ui.hud.log.glyph_tip(), Some(PAUSE_TIP));
    set_run(&mut h, RunState::Paused);
    h.frame(&state);
    assert_eq!(h.ui.hud.log.glyph_tip(), Some(RESUME_TIP));
}

#[test]
fn the_held_bar_drains_to_the_end_of_the_hold_and_fills_again_with_each_action() {
    use std::time::Duration;
    let state = in_world();
    let mut h = Harness::with_built_in_art();
    set_run(&mut h, RunState::Running);
    h.frame(&state);
    show(&mut h, &state, AUTOMATION);
    assert!(control(&h, HOLD).is_none(), "no line while it runs");
    set_run(&mut h, RunState::HeldByControls);
    h.ui.windows.automation.view.held_since = Some(Duration::from_secs(100));
    h.frame(&state);
    let line = control(&h, HOLD).expect("the line");
    let full = line.w;
    let bar = control(&h, "Automation Sentence").expect("the sentence");
    assert!(
        (line.right() - bar.right()).abs() <= 1.0,
        "full across the bar at first: {line:?} {bar:?}"
    );
    // Three seconds on, the same action: three tenths gone.
    for _ in 0..180 {
        h.frame(&state);
    }
    let later = control(&h, HOLD).expect("the line").w;
    assert!(
        (later / full - 0.7).abs() < 0.03,
        "{later} of {full} after 3 s"
    );
    assert_eq!(sentence(&h).as_deref(), Some(HELD_CONTROLS));
    // The player acts again: full once more.
    h.ui.windows.automation.view.held_since = Some(Duration::from_secs(103));
    h.frame(&state);
    let again = control(&h, HOLD).expect("the line").w;
    assert!((again - full).abs() <= 1.0, "{again} of {full}");
    // The hold over, the line goes.
    set_run(&mut h, RunState::Running);
    h.ui.windows.automation.view.held_since = None;
    h.frame(&state);
    assert!(control(&h, HOLD).is_none());
    assert_eq!(automation_tab::held_left(10.0), 1.0);
    assert_eq!(automation_tab::held_left(5.0), 0.5);
    assert_eq!(automation_tab::held_left(-2.0), 0.0);
}

#[test]
fn the_held_bar_shows_the_engines_time_left_whenever_it_is_told() {
    use std::time::Duration;
    let state = in_world();
    let mut h = Harness::with_built_in_art();
    set_run(&mut h, RunState::Running);
    h.frame(&state);
    show(&mut h, &state, AUTOMATION);
    set_run(&mut h, RunState::HeldByControls);
    let v = &mut h.ui.windows.automation.view;
    v.held_since = Some(Duration::from_secs(100));
    v.held_left = Some(Duration::from_secs(10));
    h.frame(&state);
    let full = control(&h, HOLD).expect("the line").w;
    // The engine says four seconds are left, with the same last action: four tenths.
    h.ui.windows.automation.view.held_left = Some(Duration::from_secs(4));
    h.frame(&state);
    let w = control(&h, HOLD).expect("the line").w;
    assert!((w / full - 0.4).abs() < 0.02, "{w} of {full}");
    // Told again a moment later, it follows the engine and not its own clock.
    h.ui.windows.automation.view.held_left = Some(Duration::from_millis(3500));
    h.frame(&state);
    let w = control(&h, HOLD).expect("the line").w;
    assert!((w / full - 0.35).abs() < 0.02, "{w} of {full}");
}

#[test]
fn go_stands_after_the_glyph_only_while_the_hold_counts_down_and_hands_the_controls_back() {
    use pyreal_horizon::ui::panels::automation::AutomationRequest;
    use std::time::Duration;
    let state = in_world();
    let mut h = Harness::with_built_in_art();
    set_run(&mut h, RunState::Running);
    h.frame(&state);
    show(&mut h, &state, AUTOMATION);
    assert!(control(&h, GO).is_none(), "not while it runs");
    set_run(&mut h, RunState::HeldByControls);
    h.ui.windows.automation.view.held_since = Some(Duration::from_secs(100));
    h.ui.windows.automation.view.held_left = Some(Duration::from_secs(7));
    h.frame(&state);
    let go = control(&h, GO).expect("Go while the hold counts down");
    let glyph = control(&h, GLYPH).expect("the glyph");
    let said = control(&h, "Automation Sentence").expect("the sentence");
    assert!(
        go.x >= glyph.right() && go.right() <= said.x,
        "{glyph:?} {go:?} {said:?}"
    );
    assert!((go.y - glyph.y).abs() < 0.5 && (go.h - glyph.h).abs() < 0.5);
    assert_eq!(GO_LABEL, "Go");
    h.move_to(go.x + go.w / 2.0, go.y + go.h / 2.0);
    h.frame(&state);
    assert_eq!(h.ui.hud.log.glyph_tip(), Some(GO_TIP));
    let _ = h.ui.windows.automation.take_requests();
    click(&mut h, &state, go);
    assert_eq!(
        h.ui.windows.automation.take_requests(),
        vec![AutomationRequest::HandBack]
    );
    // Held only until someone is back, or paused: no Go.
    for run in [RunState::HeldAway, RunState::Paused] {
        set_run(&mut h, run);
        h.frame(&state);
        assert!(control(&h, GO).is_none(), "{run:?}");
    }
}

#[test]
fn its_lines_are_tagged_by_feature_and_never_reach_another_tab() {
    let state = in_world();
    let mut h = Harness::with_built_in_art();
    set_run(&mut h, RunState::Running);
    h.frame(&state);
    h.ui.windows.automation.view.log = vec![
        line(0, LogKind::Plain, "Auto-Buff: cast Strength Self VII."),
        line(1, LogKind::Plain, "Auto-Buff was turned on."),
        line(2, LogKind::Stop, "Paused by you."),
        line(3, LogKind::Plain, "Keep Hunting While I Am Away: went on."),
    ];
    h.frame(&state);
    // On Main nothing of automation's is drawn, and its lines wait unread.
    assert!(h.ui.hud.log.automation_shown().is_empty());
    assert!(h.ui.hud.log.lines().is_empty(), "no chat line was made");
    assert!(control(&h, &format!("Unread {AUTOMATION}")).is_some());
    show(&mut h, &state, AUTOMATION);
    let shown: Vec<(String, u32)> = h.ui.hud.log.automation_shown().to_vec();
    let texts: Vec<&str> = shown.iter().map(|(t, _)| t.as_str()).collect();
    assert_eq!(
        texts,
        [
            "[Auto-Buff] Cast Strength Self VII.",
            "[Automation] Auto-Buff was turned on.",
            "[Automation] Paused by you.",
            "[Keep Hunting While I Am Away] Went on.",
            RUNNING,
        ]
    );
    assert_eq!(
        shown[2].1,
        pyreal_horizon::ui::panels::automation::AT,
        "amber"
    );
    assert_ne!(shown[0].1, shown[2].1);
    // Seen: back on Main, no count until a new line comes.
    show(&mut h, &state, "Main");
    assert!(control(&h, &format!("Unread {AUTOMATION}")).is_none());
    h.ui.windows.automation.view.log.push(line(
        4,
        LogKind::Plain,
        "Auto-Loot: looted a Drudge Prowler.",
    ));
    h.frame(&state);
    assert!(control(&h, &format!("Unread {AUTOMATION}")).is_some());
    // A right click on it opens no menu of channels, and Settings' chat page doesn't list it.
    let tab = control(&h, AUTOMATION).expect("the tab");
    h.move_to(tab.x + tab.w / 2.0, tab.y + tab.h / 2.0);
    h.input.pressed[1] = true;
    h.input.down[1] = true;
    h.frame(&state);
    h.input.down[1] = false;
    h.input.released[1] = true;
    h.frame(&state);
    assert!(!h.ui.hud.log.filters_open());
    assert!(h.ui.windows.options_page.chat.automation().is_none());
}

#[test]
fn routine_detail_stays_in_the_window_s_log_and_off_the_tab() {
    let state = in_world();
    let mut h = Harness::with_built_in_art();
    set_run(&mut h, RunState::Running);
    h.frame(&state);
    let routine = |n: u64, text: &str| LogLine {
        routine: true,
        ..line(n, LogKind::Plain, text)
    };
    h.ui.windows.automation.view.log = vec![
        routine(0, "Chose Auto-Combat (combat): a drudge is near"),
        routine(
            1,
            "Auto-Combat: attacking Drudge Skulker high at 80 percent.",
        ),
        line(2, LogKind::Plain, "Auto-Combat: Killed Drudge Skulker."),
        routine(3, "Auto-Buff: reading the mana of Iron Sword."),
    ];
    h.frame(&state);
    let unread = control(&h, &format!("Unread {AUTOMATION}"));
    assert!(unread.is_some(), "the kill counts");
    show(&mut h, &state, AUTOMATION);
    let texts: Vec<String> =
        h.ui.hud
            .log
            .automation_shown()
            .iter()
            .map(|(t, _)| t.clone())
            .collect();
    assert_eq!(texts, ["[Auto-Combat] Killed Drudge Skulker.", RUNNING]);
    // More routine lines alone bring no count.
    show(&mut h, &state, "Main");
    h.ui.windows
        .automation
        .view
        .log
        .push(routine(4, "Chose Auto-Buff (buffs): a buff runs out soon"));
    h.frame(&state);
    assert!(control(&h, &format!("Unread {AUTOMATION}")).is_none());
}

#[test]
fn enter_on_the_automation_tab_goes_to_the_tab_last_talked_from_with_its_line_open() {
    let state = in_world();
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    // Talk from Allegiance.
    show(&mut h, &state, "Allegiance");
    let allegiance = h.ui.hud.log.shown_tab();
    let enter = |h: &mut Harness| {
        h.input.keys.push(vk::ENTER);
        h.input
            .actions
            .push(pyreal_client_contract::actions::chat_entry::BEGIN_CHAT_MODE.0);
        h.frame(&state);
    };
    enter(&mut h);
    assert!(h.ui.hud.log.typing());
    h.input.chars = "hello".chars().collect();
    h.frame(&state);
    h.input.keys.push(vk::ENTER);
    let out = h.frame(&state);
    assert!(out.requests.iter().any(|r| matches!(
        r,
        pyreal_client_contract::UiRequest::ChatLine { text, .. } if text == "hello"
    )));
    set_run(&mut h, RunState::Running);
    h.frame(&state);
    show(&mut h, &state, "Main");
    show(&mut h, &state, AUTOMATION);
    assert!(!h.ui.hud.log.typing());
    assert!(control(&h, GLYPH).is_some(), "the bar, not the line");
    enter(&mut h);
    h.frame(&state);
    assert_eq!(h.ui.hud.log.shown_tab(), allegiance);
    assert!(h.ui.hud.log.typing(), "its line open");
}

#[test]
fn a_layout_saved_with_the_strip_loads_without_it() {
    let dir = std::env::temp_dir().join(format!("pyreal-automation-tab-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a folder");
    let file = dir.join("horizon-hud-Tester.txt");
    for text in [
        "version 2\nautomation 0.0 40.0 1.30\nminimap -40.0 30.0 1.00\n",
        "automation 12.0 0.0 0.80\nminimap -40.0 30.0 1.00\n",
    ] {
        std::fs::write(&file, text).expect("the old layout");
        let state = in_world();
        let mut h = Harness::with_built_in_art();
        h.frame(&state);
        h.ui.hud.layout = pyreal_horizon::ui::layout::HudLayout::load(file.clone());
        set_run(&mut h, RunState::Running);
        h.frame(&state);
        h.frame(&state);
        let layout = &h.ui.hud.layout;
        assert!(!layout.placements.contains_key("automation"), "{text}");
        assert_eq!(layout.placements["minimap"].dx, -40.0, "{text}");
        assert!(!layout.outlines.iter().any(|(n, _)| n == "automation"));
        assert!(h.ui.hud.log.tabs.automation().is_some());
    }
    let _ = std::fs::remove_dir_all(&dir);
}
