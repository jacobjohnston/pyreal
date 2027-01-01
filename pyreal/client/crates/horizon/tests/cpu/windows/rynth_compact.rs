//! The dashboard minimized to its compact view, and its side buttons and bars in both views:
//! RynthAi's rules for them (RynthSuite `d3364ada`, `InstrumentDashboard.DrawSide`, `DrawerPanel`
//! and `Bars`), with the side buttons centred on the dashboard.

use pyreal_horizon::draw::Rect;

use pyreal_horizon::ui::game::{GameState, Relation, Target, Vital};
use pyreal_horizon::ui::panels::automation::{AutomationRequest, RechargeAsk};
use pyreal_horizon::ui::panels::WindowId;
use pyreal_horizon::ui::scheme::ColourScheme;
use pyreal_rynthai_panel::{Drawer, Popup, Prefs};

use super::common::in_world;
use super::rynthai::{
    click, control, harness_and_art, has, open_at, recharge_view, run_at, running,
};
use crate::Harness;

const LEFT: [&str; 4] = ["ranges", "files", "patrol", "remote"];
const RIGHT: [&str; 2] = ["recharge", "quick"];

/// The dashboard in the full or the compact view, left at `at`, at `size` percent on an interface
/// at `scale`.
fn dashboard(
    state: &GameState,
    compact: bool,
    at: (i32, i32),
    scale: f32,
    size: u32,
) -> (Harness, std::sync::Arc<pyreal_horizon::art::Art>) {
    let (mut h, art) = harness_and_art(ColourScheme::Horizon);
    h.ui.options.scale = Some(scale);
    running(&mut h);
    h.ui.windows.automation.view.recharge = Some(recharge_view());
    h.ui.windows.rynthai.state.prefs.minimized = compact;
    h.ui.windows.rynthai.state.prefs.size = size;
    let _ = open_at(&mut h, state, Some(at), None);
    (h, art)
}

fn frames(h: &mut Harness, state: &GameState, n: usize) {
    for _ in 0..n {
        h.frame(state);
    }
}

/// A left-click on the control `name`, then the drawers at rest.
fn press(h: &mut Harness, state: &GameState, name: &str) {
    let r = control(h, name);
    click(h, state, r);
    frames(h, state, 30);
}

/// The dashboard dragged by its header, `by` pixels.
fn drag(h: &mut Harness, state: &GameState, by: (f32, f32)) {
    let head = control(h, "header");
    let from = (head.x + 5.0, head.y + head.h / 2.0);
    h.move_to(from.0, from.1);
    h.frame(state);
    h.press();
    h.frame(state);
    h.move_to(from.0 + by.0, from.1 + by.1);
    frames(h, state, 2);
    h.release();
    frames(h, state, 2);
}

/// Dragged against the bottom of the screen.
fn to_the_foot(h: &mut Harness, state: &GameState) {
    let far = h.screen.1 * 2.0;
    drag(h, state, (0.0, far));
}

/// The dashboard, its tabs and its open drawers, on the screen.
fn parts(h: &Harness) -> Vec<Rect> {
    h.ui.windows
        .covers(1.0)
        .into_iter()
        .filter(|(id, _)| *id == WindowId::RynthAi)
        .map(|(_, r)| r)
        .collect()
}

/// Each side's tabs stand with their middle at the dashboard's.
fn centred(h: &Harness, what: &str) {
    let dash = parts(h)[0];
    for tabs in h.ui.windows.rynthai.state.tab_areas {
        let tabs = tabs.expect("tabs on each side");
        let off = (tabs.y + tabs.h / 2.0) - (dash.y + dash.h / 2.0);
        assert!(off.abs() <= 1.0, "{what}: {tabs:?} beside {dash:?}");
    }
}

fn down_the_screen(h: &Harness, r: Rect) -> bool {
    r.y >= -0.5 && r.bottom() <= h.screen.1 + 0.5
}

#[test]
fn each_side_button_works_the_same_in_the_full_and_the_compact_view() {
    let state = in_world();
    for compact in [false, true] {
        let (mut h, _) = dashboard(&state, compact, (700, 300), 1.0, 100);
        assert_eq!(has(&h, "launcher Settings"), !compact, "the full view's");
        let at = run_at(&h);
        for (names, left) in [(&LEFT[..], true), (&RIGHT[..], false)] {
            for name in names {
                let what = format!("{name}, compact {compact}");
                let tab = control(&h, &format!("tab {name}"));
                h.move_to(tab.x + tab.w / 2.0, tab.y + tab.h / 2.0);
                frames(&mut h, &state, 2);
                let tip = h.ui.windows.tip().map(|t| t.0.clone());
                assert!(tip.is_some_and(|t| t.contains("slide it out")), "{what}");
                press(&mut h, &state, &format!("tab {name}"));
                let close = control(&h, &format!("close {name}"));
                let beside = if left {
                    close.right() < tab.x
                } else {
                    close.x > tab.right()
                };
                assert!(beside, "{what}: the drawer's close at {close:?}");
                assert_eq!(control(&h, &format!("tab {name}")), tab, "{what}");
                let tip = h.ui.windows.tip().map(|t| t.0.clone());
                assert_eq!(tip.as_deref(), Some("Hide the drawer."), "{what}");
                // The other view and back: the drawer stays out, and nothing moves.
                for _ in 0..2 {
                    press(&mut h, &state, "minimize");
                    assert_eq!(control(&h, &format!("close {name}")), close, "{what}");
                    centred(&h, &what);
                }
                assert_eq!(control(&h, &format!("tab {name}")), tab, "{what}");
                // To the other edge and back by its right-click, open all the while.
                for _ in 0..2 {
                    let tab = control(&h, &format!("tab {name}"));
                    h.move_to(tab.x + tab.w / 2.0, tab.y + tab.h / 2.0);
                    h.input.pressed[1] = true;
                    h.frame(&state);
                    h.input.pressed[1] = false;
                    h.frame(&state);
                    let popup = h.ui.windows.rynthai.state.popup;
                    assert!(matches!(popup, Some((Popup::Side(_), _))), "{what}");
                    let to = if has(&h, "menu Move to the left edge") {
                        "menu Move to the left edge"
                    } else {
                        "menu Move to the right edge"
                    };
                    let right = to.contains("right");
                    press(&mut h, &state, to);
                    let tab = control(&h, &format!("tab {name}"));
                    let close = control(&h, &format!("close {name}"));
                    assert_eq!(tab.x > run_at(&h).0, right, "{what}: moved");
                    assert_eq!(close.x > tab.x, right, "{what}: open where it moved");
                }
                press(&mut h, &state, &format!("tab {name}"));
                assert!(!has(&h, &format!("close {name}")), "{what}: put away");
                assert_eq!(run_at(&h), at, "{what}: the dashboard stays");
            }
        }
    }
}

/// At the very foot of the screen the compact view's lower buttons were off it, and each drawer
/// opened down past it.
#[test]
fn at_the_foot_of_the_screen_the_side_buttons_and_drawers_stay_on_it() {
    let state = in_world();
    for (scale, size) in [(1.0, 100), (1.5, 100), (1.0, 50), (1.0, 200), (1.5, 50)] {
        for compact in [false, true] {
            let (mut h, _) = dashboard(&state, compact, (700, 300), scale, size);
            to_the_foot(&mut h, &state);
            let what = format!("compact {compact}, {scale} and {size}%");
            let foot = parts(&h)[0].bottom();
            assert!((foot - h.screen.1).abs() < 1.0, "{what}: at the foot");
            centred(&h, &what);
            for name in LEFT.iter().chain(&RIGHT) {
                let tab = control(&h, &format!("tab {name}"));
                assert!(down_the_screen(&h, tab), "{what}: {name} at {tab:?}");
                press(&mut h, &state, &format!("tab {name}"));
                let close = control(&h, &format!("close {name}"));
                assert!(down_the_screen(&h, close), "{what}: {name}, {close:?}");
                // A drawer taller than the screen starts at its top.
                for r in parts(&h) {
                    assert!(
                        down_the_screen(&h, r) || (r.y.abs() < 0.5 && r.h > h.screen.1),
                        "{what}: {name}, {r:?}"
                    );
                }
                press(&mut h, &state, &format!("tab {name}"));
            }
        }
    }
}

#[test]
fn expanded_and_minimized_again_the_dashboard_is_back_where_it_was_put() {
    let state = in_world();
    let (mut h, _) = dashboard(&state, true, (700, 300), 1.0, 100);
    to_the_foot(&mut h, &state);
    let (put, saved) = (run_at(&h), h.ui.windows.rynthai.state.prefs.at);
    for _ in 0..3 {
        press(&mut h, &state, "minimize");
        assert!(run_at(&h).1 < put.1, "moved up to fit");
        assert!(down_the_screen(&h, parts(&h)[0]));
        assert_eq!(h.ui.windows.rynthai.state.prefs.at, saved, "its place kept");
        press(&mut h, &state, "minimize");
        assert_eq!(run_at(&h), put);
    }
    // Opened again, it is there from its first frame.
    let saved = saved.expect("a place");
    let (h, _) = dashboard(&state, true, saved, 1.0, 100);
    assert_eq!(run_at(&h), put);
    // Dragged while it stands higher than it was put, that is its place.
    let (mut h, _) = dashboard(&state, true, saved, 1.0, 100);
    press(&mut h, &state, "minimize");
    drag(&mut h, &state, (0.0, -100.0));
    let now = run_at(&h);
    press(&mut h, &state, "minimize");
    assert_eq!(run_at(&h), now);
}

#[test]
fn the_dashboard_takes_the_pointer_only_where_it_is_drawn() {
    let state = in_world();
    let (mut h, _) = dashboard(&state, true, (700, 300), 1.0, 100);
    press(&mut h, &state, "tab patrol");
    let parts = parts(&h);
    let (dash, drawer) = (parts[0], parts[2]);
    assert!(drawer.bottom() > dash.bottom() + 100.0, "{parts:?}");
    // On the drawer's own ground.
    h.move_to(drawer.x + 2.0, drawer.bottom() - 4.0);
    frames(&mut h, &state, 2);
    assert!(h.ui.pointer_over_ui, "the drawer's ground");
    // Beside the drawer, under the compact dashboard, is the world, or a window under it.
    let at = (dash.x + 100.0, dash.bottom() + 60.0);
    h.move_to(at.0, at.1);
    frames(&mut h, &state, 2);
    assert!(!h.ui.pointer_over_ui, "under the dashboard");
    h.ui.windows.open(WindowId::Vitae, 0.0);
    frames(&mut h, &state, 2);
    let vitae = |h: &Harness| {
        let at = h.ui.windows.covers(1.0);
        at.into_iter().find(|(id, _)| *id == WindowId::Vitae)
    };
    let r = vitae(&h).expect("open").1;
    // Its title bar taken from its own place to there, with the dashboard over it.
    h.move_to(r.x + 20.0, r.y + 10.0);
    h.frame(&state);
    h.press();
    h.frame(&state);
    h.move_to(at.0, at.1);
    frames(&mut h, &state, 2);
    h.release();
    h.frame(&state);
    let head = control(&h, "header");
    click(&mut h, &state, head);
    let top = |h: &Harness| h.ui.windows.covers(1.0).last().map(|(id, _)| *id);
    assert_eq!(top(&h), Some(WindowId::RynthAi));
    h.move_to(at.0, at.1);
    h.frame(&state);
    h.press();
    h.frame(&state);
    h.release();
    h.frame(&state);
    assert_eq!(top(&h), Some(WindowId::Vitae), "a press there is its own");
}

#[test]
fn the_side_buttons_are_centred_on_the_dashboard_whatever_it_shows() {
    let state = in_world();
    for (scale, size) in [(1.0, 100), (1.5, 100), (1.0, 50), (1.0, 200)] {
        let (mut h, _) = dashboard(&state, false, (700, 300), scale, size);
        for shows in 0..16_u8 {
            let on = |bit: u8| shows >> bit & 1 == 0;
            let p = &mut h.ui.windows.rynthai.state.prefs;
            (p.minimized, p.show_activity) = (!on(3), on(2));
            (p.show_vitals, p.show_target) = (on(1), on(0));
            frames(&mut h, &state, 3);
            centred(&h, &format!("{shows:04b}, {scale} and {size}%"));
        }
        // The least of it is shorter than its side buttons: they work past its top and bottom.
        if (scale, size) == (1.0, 100) {
            let left = h.ui.windows.rynthai.state.tab_areas[0].expect("tabs");
            assert!(left.h > parts(&h)[0].h, "{left:?}");
            for name in [LEFT[0], LEFT[3]] {
                press(&mut h, &state, &format!("tab {name}"));
                assert!(has(&h, &format!("close {name}")), "{name}");
            }
        }
    }
}

/// A character hurt, tired and full of mana, with a drudge selected.
fn hurt() -> GameState {
    let vital = |current, max| Vital { current, max };
    GameState {
        health: vital(60, 346),
        stamina: vital(210, 300),
        mana: vital(412, 412),
        target: Some(Target {
            id: pyreal_primitives::ObjectId(7),
            name: "Drudge Ravener".into(),
            label: "Drudge Ravener".into(),
            relation: Relation::Hostile,
            health: Some(0.71),
            level: None,
            icon: None,
            look: None,
            loot: None,
        }),
        ..in_world()
    }
}

fn says(h: &Harness, text: &str) -> bool {
    let texts = &h.ui.windows.rynthai.state.texts;
    texts.iter().any(|t| t == text)
}

#[test]
fn the_bars_show_in_both_views_and_each_button_hides_its_own() {
    let state = hurt();
    for compact in [false, true] {
        let (mut h, _) = dashboard(&state, compact, (700, 300), 1.0, 100);
        let tall = |h: &Harness| parts(h)[0].h;
        let both = tall(&h);
        for t in ["HP", "60", "/346", "210", "/300", "412", "/412"] {
            assert!(says(&h, t), "{t}, compact {compact}");
        }
        assert!(says(&h, "DRUDGE RAVENER") && says(&h, "71%"));
        press(&mut h, &state, "vitals bars");
        assert!(!says(&h, "HP") && says(&h, "71%"));
        assert!(tall(&h) < both);
        press(&mut h, &state, "target bar");
        assert!(!says(&h, "HP") && !says(&h, "71%"));
        let kept = &h.ui.windows.rynthai.state.prefs;
        let kept = Prefs::from_text(&kept.to_text());
        assert!(!kept.show_vitals && !kept.show_target, "saved");
        press(&mut h, &state, "vitals bars");
        assert!(says(&h, "HP") && !says(&h, "71%"));
        press(&mut h, &state, "target bar");
        assert!((tall(&h) - both).abs() < 0.5);
    }
}

#[test]
fn the_target_bar_shows_the_monster_being_fought_before_the_selection() {
    let mut state = hurt();
    let (mut h, _) = dashboard(&state, true, (700, 300), 1.0, 100);
    h.ui.windows.automation.view.combat.fought = Some((9, "Olthoi Soldier".into(), Some(25)));
    h.frame(&state);
    assert!(says(&h, "OLTHOI SOLDIER") && says(&h, "25%"));
    assert!(!says(&h, "DRUDGE RAVENER"));
    // Selected too, its health is the selection's.
    h.ui.windows.automation.view.combat.fought = Some((7, "Drudge Ravener".into(), Some(90)));
    h.frame(&state);
    assert!(says(&h, "DRUDGE RAVENER") && says(&h, "71%"));
    // Not told its health, it has none to show.
    h.ui.windows.automation.view.combat.fought = Some((9, "Olthoi Soldier".into(), None));
    h.frame(&state);
    assert!(says(&h, "OLTHOI SOLDIER") && says(&h, "\u{2014}"));
    h.ui.windows.automation.view.combat.fought = None;
    state.target = None;
    h.frame(&state);
    assert!(says(&h, "NO TARGET") && says(&h, "\u{2014}"));
}

#[test]
fn a_vitals_label_is_its_replenish_switch_and_its_right_click_all_three() {
    let state = hurt();
    let (mut h, _) = dashboard(&state, true, (700, 300), 1.0, 100);
    let _ = h.ui.windows.automation.take_requests();
    let hold = |k, v| [AutomationRequest::Recharge(RechargeAsk::Hold(k, v))];
    for (name, key) in [
        ("vital health", "health"),
        ("vital stamina", "stamina"),
        ("vital mana", "mana"),
    ] {
        for held in [true, false] {
            press(&mut h, &state, name);
            assert_eq!(h.ui.windows.automation.take_requests(), hold(key, held));
        }
    }
    for held in [true, false] {
        let r = control(&h, "vital stamina");
        h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
        h.input.pressed[1] = true;
        h.frame(&state);
        h.input.pressed[1] = false;
        h.frame(&state);
        assert_eq!(h.ui.windows.automation.take_requests(), hold("all", held));
    }
}

#[test]
fn report_is_the_last_button_on_the_right_and_opens_report_a_bug() {
    let state = in_world();
    for compact in [false, true] {
        let (mut h, _) = dashboard(&state, compact, (700, 300), 1.0, 100);
        let report = control(&h, "tab report");
        for name in RIGHT {
            let tab = control(&h, &format!("tab {name}"));
            assert!((tab.x - report.x).abs() < 0.5 && tab.bottom() < report.y);
        }
        press(&mut h, &state, "tab recharge");
        press(&mut h, &state, "tab report");
        assert!(h.ui.windows.is_open(WindowId::BugReport));
        assert!(has(&h, "close recharge"), "the drawer stays");
        h.ui.windows.close(WindowId::BugReport);
        // Its right-click moves it, as it does the others.
        h.ui.windows.rynthai.state.popup = Some((Popup::Side(Drawer::Report), (900.0, 400.0)));
        frames(&mut h, &state, 2);
        press(&mut h, &state, "menu Move to the left edge");
        assert!(control(&h, "tab report").x < run_at(&h).0);
        press(&mut h, &state, "options");
        for gone in ["Report a Problem or Feature", "Show Report Button"] {
            assert!(!has(&h, &format!("menu {gone}")), "{gone}");
        }
    }
}

#[test]
fn the_options_menu_is_in_rynthais_groups() {
    let state = in_world();
    let (mut h, _) = dashboard(&state, false, (700, 100), 1.0, 100);
    let knobs = &mut h.ui.windows.automation.view.knobs;
    knobs.insert("combat.dirty_fighting", "yes".to_owned());
    press(&mut h, &state, "options");
    let spans = &h.ui.windows.rynthai.state.text_spans;
    let at = |t: &str| {
        let found = spans.iter().find(|(s, _)| s == t);
        found.unwrap_or_else(|| panic!("{t} is not drawn")).1.y
    };
    let order = [
        "OPACITY",
        "SIZE",
        "LOOK",
        "Pop Out",
        "FIGHT",
        "Fight Selected Monster First",
        "Replenish Vitals",
        "Dirty Fighting Heights",
        "WINDOWS",
        "Active Gear",
        "Trade Shop",
        "WHEN STUCK",
        "Clear Busy",
        "SHOW",
        "Show FPS and Timers",
    ];
    for pair in order.windows(2) {
        assert!(at(pair[0]) < at(pair[1]), "{pair:?}");
    }
    for (row, command) in [
        ("Dirty Fighting Heights", "ON"),
        ("Find a Feature", "/ra find"),
        ("Timed Commands", "/ra timed"),
        ("Command Buttons", "/ra buttons"),
        ("Day/Night Timer", "/ra daynight"),
        ("RynthCore Bar", "/ra bar"),
        ("Trade Shop", "/ra tradeshop"),
        ("Why Is It Doing That?", "/ra why"),
        ("Clear Busy", "/ra clearbusy"),
    ] {
        let beside = |(t, r): &(String, Rect)| t == command && (r.y - at(row)).abs() < 1.0;
        assert!(spans.iter().any(beside), "{row}");
    }
    let menu = h.ui.windows.rynthai.state.popup_rect.expect("open");
    let last = control(&h, "menu Show FPS and Timers");
    assert!((menu.bottom() - last.bottom() - 5.0).abs() < 1.0);
}

/// Not a claim: an instrument. With `PYREAL_UI_SHOTS` set, draws the full and the compact dashboard
/// at interface sizes 100% and 150% and at the dashboard's Sizes 50% and 200%, mid-screen and at
/// the foot of the screen with drawers out, into `<PYREAL_UI_SHOTS>/compact-*.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_full_and_the_compact_dashboard_for_a_person_to_look_at() {
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let state = hurt();
    for (scale, size) in [(1.0, 100), (1.5, 100), (1.0, 50), (1.0, 200)] {
        for (compact, view) in [(false, "full"), (true, "compact")] {
            for foot in [false, true] {
                let (mut h, art) = dashboard(&state, compact, (700, 300), scale, size);
                if foot {
                    to_the_foot(&mut h, &state);
                }
                if !foot {
                    for (bars, on) in [("bars", true), ("nobars", false)] {
                        let p = &mut h.ui.windows.rynthai.state.prefs;
                        (p.show_vitals, p.show_target) = (on, on);
                        h.move_to(1900.0, 20.0);
                        frames(&mut h, &state, 2);
                        let ui = if scale > 1.0 { 150 } else { 100 };
                        let name = format!("{bars}-{view}-ui{ui}-size{size}.png");
                        crate::ui_shots::write(&dir.join(name), &h, &art);
                    }
                    let p = &mut h.ui.windows.rynthai.state.prefs;
                    (p.show_vitals, p.show_target) = (true, true);
                }
                for drawer in [None, Some("patrol"), Some("remote")] {
                    if let Some(d) = drawer {
                        press(&mut h, &state, &format!("tab {d}"));
                    }
                    // The pointer away, so no tooltip covers a drawer.
                    h.move_to(1900.0, 20.0);
                    frames(&mut h, &state, 2);
                    let name = format!(
                        "compact-{view}-ui{}-size{size}-{}-{}.png",
                        if scale > 1.0 { 150 } else { 100 },
                        if foot { "foot" } else { "mid" },
                        drawer.unwrap_or("shut"),
                    );
                    crate::ui_shots::write(&dir.join(name), &h, &art);
                }
            }
        }
    }
}

/// Not a claim: an instrument. With `PYREAL_UI_SHOTS` set, draws the options menu, the bars with a
/// fight on and two vitals not replenished, and both in a silver scheme, into
/// `<PYREAL_UI_SHOTS>/dash-*.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_options_menu_and_a_fight_for_a_person_to_look_at() {
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let state = hurt();
    for scheme in ColourScheme::ALL {
        let (mut h, art) = harness_and_art(scheme);
        running(&mut h);
        let mut recharge = recharge_view();
        recharge.held = [false, true, true];
        h.ui.windows.automation.view.recharge = Some(recharge);
        h.ui.windows.automation.view.combat.fought = Some((9, "Olthoi Soldier".into(), Some(25)));
        let _ = open_at(&mut h, &state, Some((700, 100)), None);
        h.move_to(1900.0, 20.0);
        frames(&mut h, &state, 2);
        crate::ui_shots::write(&dir.join(format!("dash-fight-{scheme:?}.png")), &h, &art);
        press(&mut h, &state, "options");
        h.move_to(1900.0, 20.0);
        frames(&mut h, &state, 2);
        crate::ui_shots::write(&dir.join(format!("dash-options-{scheme:?}.png")), &h, &art);
    }
}
