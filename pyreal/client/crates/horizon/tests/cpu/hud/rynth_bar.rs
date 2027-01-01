//! RynthCore's bar on the HUD: its icons open and close RynthSuite's windows, its grip carries it and
//! opens its menu, its arrow folds it, and `/ra bar` and RynthCore's own commands change it.

use pyreal_client_contract::UiRequest;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::hotkeys::{HotkeyBinding, KeyCombo, COMMAND};
use pyreal_horizon::ui::input::vk::ESCAPE;
use pyreal_horizon::ui::panels::rynth_bar::{ELEMENT, ICONS, TITLE};
use pyreal_horizon::ui::panels::WindowId;

use crate::Harness;

fn world() -> GameState {
    GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        address: "127.0.0.1:9000".into(),
        ..GameState::default()
    }
}

fn started(dir: Option<&std::path::Path>, state: &GameState) -> Harness {
    let mut h = Harness::with_built_in_art();
    h.ui.hud.settings_dir = dir.map(Into::into);
    h.frame(state);
    h.frame(state);
    h
}

fn shown(state: &GameState) -> Harness {
    let mut h = started(None, state);
    h.ui.windows.show_rynth_bar(true);
    h.frame(state);
    h.frame(state);
    h
}

/// Where the bar stands, while it shows.
fn bar(h: &Harness) -> Option<Rect> {
    let mut outlines = h.ui.hud.layout.outlines.iter();
    outlines.find(|(n, _)| n == ELEMENT).map(|(_, r)| *r)
}

/// A part of the bar where the layout shows it.
fn on_screen(h: &Harness, r: Rect) -> Rect {
    let k = h.ui.layout_scale(h.screen);
    h.ui.hud.layout.map_rect(ELEMENT, r, k)
}

fn grip(h: &Harness) -> Rect {
    on_screen(h, h.ui.windows.rynth_bar.grip.expect("the grip"))
}

fn arrow(h: &Harness) -> Rect {
    on_screen(h, h.ui.windows.rynth_bar.arrow.expect("the arrow"))
}

fn icon(h: &Harness, id: WindowId) -> Rect {
    let icons = &h.ui.windows.rynth_bar.icons;
    let found = icons.iter().find(|(w, _)| *w == id);
    on_screen(h, found.expect("its icon").1)
}

fn middle(r: Rect) -> (f32, f32) {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

fn click(h: &mut Harness, state: &GameState, r: Rect) {
    let (x, y) = middle(r);
    h.move_to(x, y);
    h.frame(state);
    h.press();
    h.frame(state);
    h.release();
    h.frame(state);
}

fn right_click(h: &mut Harness, state: &GameState, r: Rect) {
    let (x, y) = middle(r);
    h.move_to(x, y);
    h.frame(state);
    h.input.down[1] = true;
    h.input.pressed[1] = true;
    h.frame(state);
    h.input.down[1] = false;
    h.input.released[1] = true;
    h.frame(state);
}

/// Click the grip's menu's control `name`.
fn choose(h: &mut Harness, state: &GameState, name: &str) {
    let controls = &h.ui.windows.rynth_bar.controls;
    let found = controls.iter().find(|(n, _)| n == name).map(|(_, r)| *r);
    let r = found.unwrap_or_else(|| panic!("{name} in {controls:?}"));
    click(h, state, r);
}

/// What typing `line` says in chat.
fn say(h: &mut Harness, state: &GameState, line: &str) -> Vec<String> {
    let mut said = Vec::new();
    if line.starts_with("/ra") {
        assert!(h.ui.hud.log.window_word(line), "{line}");
    } else {
        let hotkey = HotkeyBinding::new(KeyCombo::default(), COMMAND, line);
        h.ui.windows.hotkeys.fired.push(hotkey);
    }
    for _ in 0..3 {
        let out = h.frame(state);
        said.extend(out.requests.iter().filter_map(|r| match r {
            UiRequest::DisplayChatText { text, .. } => Some(text.clone()),
            _ => None,
        }));
    }
    said
}

#[test]
fn an_icon_opens_and_closes_its_window() {
    let state = world();
    let mut h = started(None, &state);
    assert_eq!(bar(&h), None, "off at first");
    h.ui.windows.show_rynth_bar(true);
    h.frame(&state);
    h.frame(&state);
    let names: Vec<WindowId> = h.ui.windows.rynth_bar.icons.iter().map(|i| i.0).collect();
    assert_eq!(names, ICONS.map(|(id, _)| id));
    for (id, _) in ICONS {
        let r = icon(&h, id);
        let was = h.ui.windows.is_open(id);
        click(&mut h, &state, r);
        assert_ne!(h.ui.windows.is_open(id), was, "{id:?}");
        // A window open over the bar would keep the pointer from it.
        if !was {
            h.ui.windows.close(id);
            h.frame(&state);
        }
    }
    let r = icon(&h, WindowId::ActiveGear);
    click(&mut h, &state, r);
    assert!(h.ui.windows.is_open(WindowId::ActiveGear));
    h.move_to(1_900.0, 700.0);
    h.frame(&state);
    let r = icon(&h, WindowId::ActiveGear);
    click(&mut h, &state, r);
    assert!(!h.ui.windows.is_open(WindowId::ActiveGear));
    let (title, _) = h.ui.hud.shown_tip().expect("its name");
    assert_eq!(title, "Active Gear");
}

#[test]
fn the_bar_is_carried_by_its_grip_and_its_place_and_layout_last_a_restart() {
    let dir = std::env::temp_dir().join(format!("pyreal-rynth-bar-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let state = world();
    let mut h = started(Some(&dir), &state);
    say(&mut h, &state, "/ra bar show");
    say(&mut h, &state, "/ra bar rows 2");
    let was = bar(&h).unwrap();
    let (x, y) = middle(grip(&h));
    h.move_to(x, y);
    h.frame(&state);
    h.press();
    h.frame(&state);
    h.move_to(x + 300.0, y + 200.0);
    h.frame(&state);
    h.frame(&state);
    h.release();
    h.frame(&state);
    h.move_to(5.0, 900.0);
    h.frame(&state);
    let put = bar(&h).unwrap();
    assert!((put.x - was.x - 300.0).abs() < 1.0 && (put.y - was.y - 200.0).abs() < 1.0);

    let again = started(Some(&dir), &state);
    let back = bar(&again).expect("still shown");
    assert!((back.x - put.x).abs() < 1.0 && (back.h - put.h).abs() < 1.0);

    assert_eq!(
        say(&mut h, &state, "/ra bar reset"),
        ["The RynthCore bar is back at the top left of the screen."]
    );
    let home = bar(&h).unwrap();
    assert!((home.x - was.x).abs() < 1.0 && (home.y - was.y).abs() < 1.0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_bar_that_grows_past_the_edge_is_drawn_on_the_screen_and_goes_back() {
    let state = world();
    let mut h = shown(&state);
    say(&mut h, &state, "/ra bar fold");
    let (x, y) = middle(grip(&h));
    h.move_to(x, y);
    h.frame(&state);
    h.press();
    h.frame(&state);
    h.move_to(h.screen.0, 300.0);
    h.frame(&state);
    h.frame(&state);
    h.release();
    h.frame(&state);
    let folded = bar(&h).unwrap();
    assert!((folded.right() - h.screen.0).abs() < 1.0);
    let r = arrow(&h);
    click(&mut h, &state, r);
    let full = bar(&h).unwrap();
    assert!(full.x < folded.x && full.right() <= h.screen.0 + 0.5);
    let r = arrow(&h);
    click(&mut h, &state, r);
    assert!((bar(&h).unwrap().x - folded.x).abs() < 1.0);
}

#[test]
fn the_grips_menu_changes_the_bar() {
    let state = world();
    let mut h = shown(&state);
    let one = bar(&h).unwrap();
    let r = grip(&h);
    right_click(&mut h, &state, r);
    assert!(h.ui.windows.rynth_bar.menu);
    choose(&mut h, &state, "Rows up");
    let two = bar(&h).unwrap();
    assert!(two.h > one.h && two.w < one.w, "{one:?} to {two:?}");
    choose(&mut h, &state, "Icons per Row down");
    assert_eq!(h.ui.windows.rynthai.state.prefs.bar.most(), Some(5));
    choose(&mut h, &state, "bar vertical");
    let upright = bar(&h).unwrap();
    assert!(upright.h > upright.w);
    choose(&mut h, &state, "Bar Size up");
    h.frame(&state);
    h.frame(&state);
    let bigger = bar(&h).unwrap();
    assert!((bigger.w - upright.w * 1.1).abs() < 1.5);
    choose(&mut h, &state, "bar size reset");
    h.frame(&state);
    assert!((bar(&h).unwrap().w - upright.w).abs() < 1.0);

    // Escape and a press elsewhere close it, and Escape asks nothing else.
    h.input.keys.push(ESCAPE);
    h.frame(&state);
    assert!(!h.ui.windows.rynth_bar.menu);
    assert!(!h.ui.hud.log_out_asked());
    let r = grip(&h);
    right_click(&mut h, &state, r);
    assert!(h.ui.windows.rynth_bar.menu);
    click(&mut h, &state, Rect::new(900.0, 500.0, 2.0, 2.0));
    assert!(!h.ui.windows.rynth_bar.menu);
    let r = grip(&h);
    right_click(&mut h, &state, r);
    choose(&mut h, &state, "bar hide");
    assert_eq!(bar(&h), None);
}

#[test]
fn ctrl_and_the_wheel_size_it_and_the_grip_says_how() {
    let state = world();
    let mut h = shown(&state);
    let was = bar(&h).unwrap();
    let (x, y) = middle(grip(&h));
    h.move_to(x, y);
    h.input.wheel = 1.0;
    h.frame(&state);
    h.frame(&state);
    assert!((bar(&h).unwrap().w - was.w).abs() < 0.5);
    assert_eq!(h.ui.hud.shown_tip().expect("a tooltip").0, TITLE);
    h.input.ctrl = true;
    h.input.wheel = 1.0;
    h.frame(&state);
    h.input.ctrl = false;
    h.frame(&state);
    assert!((bar(&h).unwrap().w - was.w * 1.1).abs() < 1.5);
}

#[test]
fn its_commands_and_rynthcores_change_it_and_say_so() {
    let state = world();
    let mut h = started(None, &state);
    for (line, says) in [
        ("/ra bar", "RynthCore bar shown."),
        ("/ra bar", "RynthCore bar hidden."),
        ("/ra bar show", "RynthCore bar shown."),
        ("/ra bar fold", "The RynthCore bar is folded to its grip."),
        ("/ra bar unfold", "The RynthCore bar shows its icons."),
        (
            "/ra bar rows 3",
            "The RynthCore bar is horizontal, with 3 rows. Icons in a row: no limit.",
        ),
        (
            "/rc ui baricons 5",
            "The RynthCore bar is horizontal, with 3 rows. Icons in a row: 5.",
        ),
        (
            "/rc ui barlayout vertical",
            "The RynthCore bar is vertical, with 3 columns. Icons in a column: 5.",
        ),
        (
            "/rc ui barrows",
            "The RynthCore bar is vertical, with 3 columns. Icons in a column: 5.",
        ),
        ("/ra bar size 150", "The RynthCore bar's size is 150%."),
        ("/ra bar size", "The RynthCore bar's size is 150%."),
        (
            "/rc resetbar",
            "The RynthCore bar is back at the top left of the screen.",
        ),
    ] {
        assert_eq!(say(&mut h, &state, line), [says], "{line}");
    }
    for line in ["/ra bar rows 9", "/ra bar size 20", "/ra bar sideways"] {
        let said = say(&mut h, &state, line);
        assert!(said[0].starts_with("/ra bar takes show, hide"), "{line}");
    }
    assert_eq!(h.ui.windows.rynthai.state.prefs.bar.rows(), 3);
}

#[test]
fn it_goes_with_rynthsuite() {
    let state = world();
    let mut h = shown(&state);
    assert!(bar(&h).is_some());
    h.ui.options.rynthsuite = false;
    h.frame(&state);
    h.frame(&state);
    assert_eq!(bar(&h), None);
}

#[test]
fn the_bar_shows_the_first_time_rynthsuite_opens_and_stays_hidden_once_hidden() {
    let dir = std::env::temp_dir().join(format!("pyreal-rynth-bar-first-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a folder of the test's own");
    let state = world();
    let mut h = started(Some(&dir), &state);
    assert_eq!(bar(&h), None, "hidden at login");
    h.ui.windows.open(WindowId::Monsters, h.ui.time);
    h.frame(&state);
    assert_eq!(bar(&h), None, "RynthSuite's other windows leave it");
    h.ui.windows.toggle(WindowId::RynthAi, h.ui.time);
    h.frame(&state);
    h.frame(&state);
    assert!(bar(&h).is_some(), "shown with the dashboard");
    h.ui.windows.close(WindowId::RynthAi);
    h.frame(&state);
    assert!(bar(&h).is_some(), "it stays when the dashboard closes");

    let mut h = started(Some(&dir), &state);
    assert!(bar(&h).is_some(), "and at the next login");
    h.ui.windows.show_rynth_bar(false);
    h.ui.windows.open(WindowId::RynthAi, h.ui.time);
    h.frame(&state);
    assert_eq!(bar(&h), None, "hidden, it stays hidden");

    // A layout named before the bar was met leaves it as it is.
    let unsaid = std::collections::BTreeMap::from([("bar".to_owned(), String::new())]);
    h.ui.windows.rynthai.set_prefs_lines(&unsaid);
    h.ui.windows.toggle(WindowId::RynthAi, h.ui.time);
    h.ui.windows.toggle(WindowId::RynthAi, h.ui.time);
    h.frame(&state);
    assert_eq!(bar(&h), None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_bar_hidden_before_rynthsuite_opens_stays_hidden() {
    let state = world();
    let mut h = started(None, &state);
    say(&mut h, &state, "/ra bar hide");
    h.ui.windows.open(WindowId::RynthAi, h.ui.time);
    h.frame(&state);
    assert_eq!(bar(&h), None);
}
