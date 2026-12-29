//! RynthLua's window: its Scripts and Editor tabs, what each control asks, the question before a
//! script's first run and what a script may do.

use std::sync::Arc;

use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::input::vk;
use pyreal_horizon::ui::panels::lua_window::{
    LuaAuto, LuaConsole, LuaQuestion, LuaRequest, LuaRow, LuaView, ScriptStripView,
};
use pyreal_horizon::ui::panels::WindowId;

use super::common::in_world;
use crate::Harness;

fn row(name: &str, running: bool) -> LuaRow {
    LuaRow {
        name: name.into(),
        file: true,
        running,
        ..LuaRow::default()
    }
}

fn console(name: &str, lines: &[&str]) -> Option<Arc<LuaConsole>> {
    Some(Arc::new(LuaConsole {
        name: name.into(),
        seq: lines.len() as u64,
        lines: lines.iter().map(|l| (*l).to_owned()).collect(),
    }))
}

pub(crate) fn view() -> LuaView {
    LuaView {
        rows: vec![
            row("Example - Hello", false),
            LuaRow {
                auto: LuaAuto::Character,
                ..row("Example - Tells", true)
            },
            LuaRow {
                folder: true,
                description: "Keeps a list of the portals you use".into(),
                error: Some("portal-log:5: attempt to index nil with number".into()),
                ended: Some("finished".into()),
                denied: vec!["talk"],
                ..row("portal-log", false)
            },
            row("xp-tracker", true),
        ],
        abilities: vec![
            ("act", "Act for you: move, fight, cast and use items"),
            ("talk", "Talk to other players"),
            ("logout", "Log out"),
        ],
        character: true,
        ..LuaView::default()
    }
}

fn opened() -> (Harness, GameState) {
    let state = in_world();
    let mut h = Harness::with_built_in_art();
    h.ui.windows.lua.view = view();
    h.frame(&state);
    h.ui.windows.open_by_name("lua");
    frames(&mut h, &state, 5);
    let _ = h.ui.windows.lua.take_requests();
    (h, state)
}

fn frames(h: &mut Harness, state: &GameState, n: usize) {
    for _ in 0..n {
        h.frame(state);
    }
}

fn control(h: &Harness, name: &str) -> Rect {
    let of = &h.ui.windows.lua.controls;
    of.iter()
        .find(|(n, _)| n == name)
        .map(|(_, r)| *r)
        .unwrap_or_else(|| panic!("no control {name} in {of:?}"))
}

fn has(h: &Harness, name: &str) -> bool {
    h.ui.windows.lua.controls.iter().any(|(n, _)| n == name)
}

/// Click control `name`; what the window asked for.
fn click(h: &mut Harness, state: &GameState, name: &str) -> Vec<LuaRequest> {
    let r = control(h, name);
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.frame(state);
    h.press();
    h.frame(state);
    h.release();
    h.frame(state);
    h.ui.windows.lua.take_requests()
}

fn typed(h: &mut Harness, state: &GameState, text: &str) {
    h.input.chars = text.chars().collect();
    h.frame(state);
}

fn key(h: &mut Harness, state: &GameState, k: usize) {
    h.input.keys.push(k);
    h.frame(state);
}

#[test]
fn a_rows_keys_ask_for_their_script() {
    let (mut h, state) = opened();
    let name = || "Example - Hello".to_owned();
    assert_eq!(
        click(&mut h, &state, "run Example - Hello"),
        [LuaRequest::Start(name())]
    );
    assert_eq!(h.ui.windows.lua.wanted_console(), "Example - Hello");
    assert_eq!(
        click(&mut h, &state, "stop xp-tracker"),
        [LuaRequest::Stop("xp-tracker".into())]
    );
    assert_eq!(
        click(&mut h, &state, "restart xp-tracker"),
        [LuaRequest::Start("xp-tracker".into())]
    );
    assert!(
        click(&mut h, &state, "restart Example - Hello").is_empty(),
        "not running"
    );
    assert_eq!(click(&mut h, &state, "Stop all"), [LuaRequest::StopAll]);
    assert_eq!(click(&mut h, &state, "folder"), [LuaRequest::Folder]);
    // One script running: no Stop all.
    h.ui.windows.lua.view.rows[3].running = false;
    h.frame(&state);
    assert!(!has(&h, "Stop all"));
}

#[test]
fn auto_offers_this_character_only_in_the_world() {
    let (mut h, state) = opened();
    assert!(click(&mut h, &state, "auto xp-tracker").is_empty());
    assert_eq!(
        click(&mut h, &state, "auto This character"),
        [LuaRequest::Autostart(
            "xp-tracker".into(),
            LuaAuto::Character
        )]
    );
    assert!(!has(&h, "auto Off"), "closed by the choice");
    h.ui.windows.lua.view.character = false;
    click(&mut h, &state, "auto xp-tracker");
    assert!(has(&h, "auto Every character (global)") && !has(&h, "auto This character"));
    key(&mut h, &state, vk::ESCAPE);
    h.frame(&state);
    assert!(!has(&h, "auto Off"));
    assert!(h.ui.windows.is_open(WindowId::Lua));
}

#[test]
fn a_line_runs_inside_the_running_script_chosen() {
    let (mut h, state) = opened();
    click(&mut h, &state, "script Example - Hello");
    click(&mut h, &state, "exec");
    typed(&mut h, &state, "print(1)");
    key(&mut h, &state, vk::ENTER);
    assert!(
        h.ui.windows.lua.take_requests().is_empty(),
        "it isn't running"
    );
    click(&mut h, &state, "script xp-tracker");
    click(&mut h, &state, "exec");
    key(&mut h, &state, vk::ENTER);
    let asked = LuaRequest::Exec {
        name: "xp-tracker".into(),
        code: "print(1)".into(),
    };
    assert_eq!(h.ui.windows.lua.take_requests(), [asked]);
    assert!(h.ui.windows.lua.typing(), "ready for the next line");
}

#[test]
fn an_error_opens_the_editor_at_its_line() {
    let (mut h, state) = opened();
    click(&mut h, &state, "script portal-log");
    h.ui.windows.lua.view.console = console(
        "portal-log",
        &[
            "--- running portal-log ---",
            "error: portal-log:3: no",
            "--- finished ---",
        ],
    );
    h.frame(&state);
    assert_eq!(
        click(&mut h, &state, "open line 3"),
        [LuaRequest::Open("portal-log".into())]
    );
    let text = "one = 1\ntwo = 2\nthree = 3\n";
    h.ui.windows.lua.loaded("portal-log", Some(text.into()));
    frames(&mut h, &state, 2);
    // Typed at the start of line 3.
    typed(&mut h, &state, "x");
    let asked = click(&mut h, &state, "run");
    let code = "one = 1\ntwo = 2\nxthree = 3\n".to_owned();
    let name = "portal-log".to_owned();
    assert_eq!(asked, [LuaRequest::Run { name, code }]);
}

#[test]
fn the_editor_saves_by_name_and_keeps_text_not_saved() {
    let (mut h, state) = opened();
    click(&mut h, &state, "Editor");
    click(&mut h, &state, "code");
    typed(&mut h, &state, "zz = 1");
    assert!(
        click(&mut h, &state, "save").is_empty(),
        "it has no name yet"
    );
    click(&mut h, &state, "name");
    typed(&mut h, &state, "mine");
    let save = LuaRequest::Save {
        name: "mine".into(),
        code: "zz = 1".into(),
    };
    assert_eq!(click(&mut h, &state, "save"), [save]);
    // Changed again: another script opens only when asked for twice.
    click(&mut h, &state, "code");
    typed(&mut h, &state, "2");
    click(&mut h, &state, "Scripts");
    click(&mut h, &state, "script xp-tracker");
    assert!(click(&mut h, &state, "open").is_empty());
    click(&mut h, &state, "Scripts");
    assert_eq!(
        click(&mut h, &state, "open"),
        [LuaRequest::Open("xp-tracker".into())]
    );
    // A folder's script is not deleted here.
    h.ui.windows.lua.loaded("xp-tracker", Some("a = 1".into()));
    h.frame(&state);
    assert_eq!(
        click(&mut h, &state, "delete"),
        [LuaRequest::Delete("xp-tracker".into())]
    );
    h.ui.windows.lua.view.rows[3].folder = true;
    h.frame(&state);
    assert!(click(&mut h, &state, "delete").is_empty());
}

#[test]
fn suggestions_follow_what_is_typed() {
    let (mut h, state) = opened();
    click(&mut h, &state, "Editor");
    click(&mut h, &state, "code");
    typed(&mut h, &state, "game.Chara");
    h.frame(&state);
    assert!(has(&h, "offer Character"));
    key(&mut h, &state, vk::TAB);
    let asked = click(&mut h, &state, "run");
    let code = "game.Character".to_owned();
    let name = "editor".to_owned();
    assert_eq!(asked, [LuaRequest::Run { name, code }]);
    assert!(!has(&h, "offer Character"));
}

#[test]
fn the_question_starts_with_nothing_ticked_and_nothing_under_it_works() {
    let (mut h, state) = opened();
    h.ui.windows.lua.view.question = Some(LuaQuestion {
        name: "portal-log".into(),
        ..LuaQuestion::default()
    });
    let now = h.ui.time;
    h.ui.windows.show_lua_question(now);
    frames(&mut h, &state, 2);
    assert!(click(&mut h, &state, "script xp-tracker").is_empty());
    assert_eq!(h.ui.windows.lua.wanted_console(), "portal-log");
    assert_eq!(
        click(&mut h, &state, "Allow"),
        [LuaRequest::Allow(Vec::new())]
    );
    click(&mut h, &state, "may talk");
    click(&mut h, &state, "may act");
    click(&mut h, &state, "may act");
    assert_eq!(
        click(&mut h, &state, "Allow"),
        [LuaRequest::Allow(vec!["talk"])]
    );
    assert_eq!(click(&mut h, &state, "Not now"), [LuaRequest::Refuse]);
    // Another script's question doesn't take over these ticks.
    h.ui.windows.lua.view.question = Some(LuaQuestion {
        name: "other".into(),
        ..LuaQuestion::default()
    });
    h.frame(&state);
    assert_eq!(
        click(&mut h, &state, "Allow"),
        [LuaRequest::Allow(Vec::new())]
    );
}

#[test]
fn what_a_script_may_do_is_changed_later() {
    let (mut h, state) = opened();
    click(&mut h, &state, "script portal-log");
    click(&mut h, &state, "permits");
    let grant = LuaRequest::Grant {
        name: "portal-log".into(),
        key: "talk",
        on: true,
    };
    assert_eq!(click(&mut h, &state, "may talk"), [grant]);
    click(&mut h, &state, "Done");
    assert!(!has(&h, "may talk"));
}

#[test]
fn the_corner_makes_it_bigger_and_never_too_small() {
    let (mut h, state) = opened();
    let rect = |h: &Harness| {
        let of = h.ui.windows.rects(1.0);
        of.into_iter()
            .find(|(id, _)| *id == WindowId::Lua)
            .map(|(_, r)| r)
            .expect("open")
    };
    let was = rect(&h);
    h.move_to(was.right() - 3.0, was.bottom() - 3.0);
    h.frame(&state);
    h.press();
    h.frame(&state);
    h.move_to(was.right() + 47.0, was.bottom() + 17.0);
    h.frame(&state);
    h.frame(&state);
    let now = rect(&h);
    assert!(
        (now.w - was.w - 50.0).abs() < 1.5 && (now.h - was.h - 20.0).abs() < 1.5,
        "{now:?}"
    );
    h.move_to(was.x + 20.0, was.y + 20.0);
    h.frame(&state);
    h.release();
    h.frame(&state);
    assert_eq!(h.ui.windows.rynthai.state.prefs.lua, Some((380, 360)));
}

/// The corner's mark lights under the pointer and while it is held, as the chat's does, and no
/// key is under it at the smallest size.
#[test]
fn the_corner_lights_under_the_pointer_and_while_held() {
    let (mut h, state) = opened();
    h.ui.windows.rynthai.state.prefs.lua = Some((380, 360));
    let whole = |h: &Harness| {
        let of = h.ui.windows.rects(1.0);
        let of = of.into_iter().find(|(id, _)| *id == WindowId::Lua);
        of.expect("open").1
    };
    // The mark's lower line, the last thing drawn there.
    let mark = |h: &Harness| {
        let r = whole(h);
        let (x, y) = (r.right() - 10.0, r.bottom() - 4.0);
        let over = |q: &&pyreal_ui_kit::draw::Quad| q.dst.contains(x, y) && q.dst.h < 3.0;
        h.list.quads.iter().rev().find(over).expect("a mark").colour
    };
    h.move_to(5.0, 5.0);
    frames(&mut h, &state, 2);
    let plain = mark(&h);
    let r = whole(&h);
    h.move_to(r.right() - 18.0, r.bottom() - 6.0);
    frames(&mut h, &state, 2);
    let lit = mark(&h);
    assert_ne!(lit, plain);
    h.press();
    h.frame(&state);
    // Held at the smallest, the pointer is away from the corner.
    h.move_to(r.x + 20.0, r.y + 40.0);
    h.frame(&state);
    assert_eq!(mark(&h), lit);
    h.release();
    frames(&mut h, &state, 2);
    assert_eq!(mark(&h), plain);
    for tab in ["Scripts", "Editor"] {
        click(&mut h, &state, tab);
        for (name, c) in &h.ui.windows.lua.controls {
            let clear = c.right() <= r.right() - 7.5 && c.bottom() <= r.bottom() - 7.5;
            assert!(clear, "{name} {c:?} is under the corner of {r:?}");
        }
    }
}

pub(crate) fn strip() -> ScriptStripView {
    ScriptStripView {
        rect: Rect::new(100.0, 80.0, 240.0, 22.0),
        close: Rect::new(318.0, 80.0, 22.0, 22.0),
        over_close: false,
        pop: Some(Rect::new(296.0, 80.0, 22.0, 22.0)),
        over_pop: false,
        out: false,
        name: "XP Tracker".into(),
        script: "xp-tracker".into(),
    }
}

#[test]
fn a_strip_is_drawn_by_itself_and_inside_its_place() {
    let (mut h, state) = opened();
    h.ui.windows.lua.strips = vec![strip()];
    h.frame(&state);
    let lists = std::mem::take(&mut h.ui.windows.lua.strip_lists);
    assert_eq!(lists.len(), 1);
    let r = strip().rect;
    assert!(lists[0].quads.len() > 10, "its names and its close button");
    for q in &lists[0].quads {
        let d = q.dst;
        assert!(
            d.x >= r.x - 1.0 && d.right() <= r.right() + 1.0 && d.y >= r.y - 1.0,
            "{d:?}"
        );
    }
    h.frame(&state);
    assert!(h.ui.windows.lua.strip_lists.is_empty(), "none left over");
}

#[test]
fn a_question_is_told_so_that_no_script_draws_over_it() {
    let (mut h, state) = opened();
    h.frame(&state);
    assert!(!h.ui.asks_player);
    click(&mut h, &state, "script portal-log");
    click(&mut h, &state, "permits");
    h.frame(&state);
    assert!(h.ui.asks_player);
    click(&mut h, &state, "Done");
    h.frame(&state);
    assert!(!h.ui.asks_player);
}

/// Everything stays inside the window at its smallest, with a long name and a long console.
#[test]
fn nothing_leaves_the_window_at_its_smallest() {
    let (mut h, state) = opened();
    let long = "a script whose name goes on ".repeat(4);
    h.ui.windows.lua.view.rows[0].name.clone_from(&long);
    h.ui.windows.lua.view.console = console(&long, &["word ".repeat(200).as_str(); 40]);
    h.ui.windows.rynthai.state.prefs.lua = Some((380, 360));
    frames(&mut h, &state, 3);
    let whole =
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(id, _)| *id == WindowId::Lua)
            .map(|(_, r)| r)
            .expect("open");
    for (name, r) in &h.ui.windows.lua.controls {
        if name.starts_with("script ") || name.contains(" script") || name.contains('-') {
            continue;
        }
        assert!(
            r.x >= whole.x && r.right() <= whole.right() && r.bottom() <= whole.bottom() + 0.5,
            "{name} {r:?} out of {whole:?}"
        );
    }
}
