//! Command Buttons, a RynthSuite window: each button sends its one chat line on a click, the
//! three lists show in order (this character, this world, every character), the edit view adds,
//! changes, moves and removes buttons, and the key and the `command-buttons` name open the
//! window. A button takes a colour from the palette, shown as a tile with its first letter, and
//! can stand in a shortcut bar slot, kept with the character.

use pyreal_client_contract::actions::pyreal::TOGGLE_COMMAND_BUTTONS;
use pyreal_client_contract::view::DropTarget;
use pyreal_client_contract::UiRequest;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::{GameState, Shortcut};
use pyreal_horizon::ui::panels::command_buttons::{self, CommandButton, Scope, PALETTE};
use pyreal_horizon::ui::panels::WindowId;
use pyreal_horizon::ui::Outcome;
use pyreal_primitives::ObjectId;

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
        .buttons_controls
        .iter()
        .map(|(l, _)| l.clone())
        .collect()
}

fn control(h: &Harness, label: &str) -> Rect {
    h.ui.windows
        .buttons_controls
        .iter()
        .find(|(l, _)| l == label)
        .unwrap_or_else(|| panic!("no {label:?} in {:?}", labels(h)))
        .1
}

/// Each button's label and line.
fn said(list: &[CommandButton]) -> Vec<(&str, &str)> {
    list.iter()
        .map(|b| (b.label.as_str(), b.line.as_str()))
        .collect()
}

/// Click `label` and say what chat lines the press and the frames after it sent.
fn click(h: &mut Harness, state: &GameState, label: &str) -> Vec<String> {
    let r = control(h, label);
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    let mut chat = h.frame(state).chat;
    h.press();
    chat.extend(h.frame(state).chat);
    h.release();
    chat.extend(h.frame(state).chat);
    chat.extend(h.frame(state).chat);
    chat
}

fn type_into(h: &mut Harness, state: &GameState, label: &str, text: &str) {
    click(h, state, label);
    h.input.chars = text.chars().collect();
    h.frame(state);
}

/// Whether the Command Buttons window is open.
fn shown(h: &Harness) -> bool {
    h.ui.windows.is_open(WindowId::CommandButtons)
}

/// The window opened by its key and drawn.
fn opened(state: &GameState) -> Harness {
    let mut h = Harness::with_built_in_art();
    h.frame(state);
    h.input.actions.push(TOGGLE_COMMAND_BUTTONS.0);
    h.frame(state);
    h.frame(state);
    assert!(shown(&h));
    h
}

/// The window's place on screen.
fn window_rect(h: &Harness) -> Rect {
    h.ui.windows
        .rects(1.0)
        .into_iter()
        .find(|(w, _)| *w == WindowId::CommandButtons)
        .map(|(_, r)| r)
        .expect("the window is open")
}

#[test]
fn the_key_and_the_name_open_the_command_buttons_window_and_settings_has_no_tab_for_it() {
    let state = in_world();
    // The key opens the window, and shuts it.
    let mut h = opened(&state);
    assert!(!h.ui.windows.is_open(WindowId::Options));
    assert!(labels(&h).contains(&"Edit".to_owned()));
    h.input.actions.push(TOGGLE_COMMAND_BUTTONS.0);
    h.frame(&state);
    assert!(!shown(&h));
    // `--horizon-open command-buttons` and `buttons`.
    for name in ["command-buttons", "buttons"] {
        let mut h = Harness::with_built_in_art();
        h.frame(&state);
        h.ui.windows.open_by_name(name);
        h.frame(&state);
        h.frame(&state);
        assert!(shown(&h), "{name}");
        assert!(!h.ui.windows.is_open(WindowId::Options), "{name}");
    }
    // The Settings window keeps seven tabs, Key Bindings the last.
    h.ui.windows.open(WindowId::Options, 0.0);
    h.frame(&state);
    h.frame(&state);
    assert!(h.ui.windows.options_page.control("Key Bindings").is_some());
    assert!(h
        .ui
        .windows
        .options_page
        .control("Command Buttons")
        .is_none());
}

#[test]
fn with_rynthsuite_off_neither_the_key_nor_the_name_opens_the_window() {
    let state = in_world();
    let mut h = Harness::new(pyreal_horizon::options::HorizonOptions {
        rynthsuite: false,
        ..Default::default()
    });
    assert!(!h.ui.options.rynthsuite, "the player turned it off");
    h.frame(&state);
    h.input.actions.push(TOGGLE_COMMAND_BUTTONS.0);
    h.frame(&state);
    h.frame(&state);
    assert!(!shown(&h));
    h.ui.windows.open_by_name("command-buttons");
    h.frame(&state);
    assert!(!shown(&h));
}

#[test]
fn the_window_is_drawn_in_rynthsuite_s_look_and_its_controls_fit_it() {
    let state = in_world();
    let mut h = opened(&state);
    // RynthSuite's frame: its title strip's close and pop out, no interface title bar.
    assert_eq!(
        pyreal_horizon::ui::panels::rynthai::flat_glyph(WindowId::CommandButtons),
        Some(pyreal_rynthai_panel::glyphs::Glyph::SquaresFour)
    );
    let window = window_rect(&h);
    click(&mut h, &state, "Edit");
    h.ui.windows
        .command_buttons
        .add(Scope::Character, CommandButton::new("Home", "@home"));
    h.frame(&state);
    for l in [
        "Add Button",
        "Done",
        "color 0",
        "label 0",
        "line 0",
        "shown for 0",
        "up 0",
        "remove 0",
    ] {
        let r = control(&h, l);
        assert!(
            r.x >= window.x && r.right() <= window.right() && r.bottom() <= window.bottom(),
            "{l} {r:?} in {window:?}"
        );
    }
    // It follows the RynthAi panel's Size.
    h.ui.windows.rynthai.state.prefs.size = 150;
    h.frame(&state);
    h.frame(&state);
    let big = window_rect(&h);
    assert!(
        (big.w / window.w - 1.5).abs() < 0.01,
        "{window:?} then {big:?}"
    );
    let done = control(&h, "Done");
    assert!(done.right() <= big.right() && done.bottom() <= big.bottom());
}

#[test]
fn with_no_buttons_the_window_says_how_to_add_one_and_sends_nothing() {
    let state = in_world();
    let mut h = opened(&state);
    let shown = labels(&h);
    assert_eq!(
        shown,
        ["No buttons yet. Click Edit to add one.", "Edit"],
        "{shown:?}"
    );
    assert!(h.frame(&state).chat.is_empty());
    let chat = click(&mut h, &state, "Edit");
    assert!(chat.is_empty());
    assert!(labels(&h).contains(&"Add Button".to_owned()));
    assert!(labels(&h).contains(&"Done".to_owned()));
}

#[test]
fn a_click_sends_its_one_line_and_the_lists_show_character_then_world_then_everyone() {
    let state = in_world();
    let mut h = opened(&state);
    let b = &mut h.ui.windows.command_buttons;
    b.add(Scope::Everyone, CommandButton::new("Home", "@home"));
    b.add(Scope::World, CommandButton::new("Start", "/ra start"));
    b.add(Scope::Character, CommandButton::new("Snow", "*snow angel*"));
    b.add(Scope::Character, CommandButton::new("", "/fixcombat"));
    h.frame(&state);
    let buttons: Vec<(String, Rect)> =
        h.ui.windows
            .buttons_controls
            .iter()
            .filter(|(l, _)| l.starts_with("button "))
            .cloned()
            .collect();
    let names: Vec<&str> = buttons.iter().map(|(l, _)| l.as_str()).collect();
    assert_eq!(
        names,
        [
            "button Snow",
            "button /fixcombat",
            "button Start",
            "button Home"
        ]
    );
    // This character's two share a row; each other list starts a row below.
    assert_eq!(buttons[0].1.y, buttons[1].1.y);
    assert!(buttons[2].1.y > buttons[1].1.y);
    assert!(buttons[3].1.y > buttons[2].1.y);
    assert_eq!(click(&mut h, &state, "button Snow"), ["*snow angel*"]);
    assert_eq!(click(&mut h, &state, "button Start"), ["/ra start"]);
    // Nothing repeats.
    for _ in 0..120 {
        assert!(h.frame(&state).chat.is_empty());
    }
    // Out of the world a button sends nothing.
    let away = GameState {
        connected: false,
        ..in_world()
    };
    h.frame(&away);
    assert!(click(&mut h, &away, "button Home").is_empty());
}

#[test]
fn a_button_that_asks_sends_its_line_only_after_send() {
    use pyreal_ui_kit::input::vk;
    let state = in_world();
    let mut h = opened(&state);
    let asks = CommandButton {
        ask: true,
        ..CommandButton::new("Die", "/die")
    };
    h.ui.windows.command_buttons.add(Scope::Character, asks);
    h.frame(&state);
    assert!(click(&mut h, &state, "button Die").is_empty());
    assert_eq!(h.ui.windows.button_asked.as_deref(), Some("/die"));
    h.input.keys.push(vk::ESCAPE);
    assert!(h.frame(&state).chat.is_empty(), "Cancel sends nothing");
    assert!(h.ui.windows.button_asked.is_none());
    click(&mut h, &state, "button Die");
    h.input.keys.push(vk::ENTER);
    assert_eq!(h.frame(&state).chat, ["/die"]);
    assert!(h.ui.windows.button_asked.is_none());
}

#[test]
fn editing_adds_changes_moves_and_removes_buttons() {
    let state = in_world();
    let mut h = opened(&state);
    click(&mut h, &state, "Edit");
    click(&mut h, &state, "Add Button");
    // The new row's label has the keyboard.
    h.input.chars = "Home".chars().collect();
    h.frame(&state);
    type_into(&mut h, &state, "line 0", "@home");
    click(&mut h, &state, "Add Button");
    h.input.chars = "Angel".chars().collect();
    h.frame(&state);
    type_into(&mut h, &state, "line 1", "*snow angel*");
    assert_eq!(
        said(h.ui.windows.command_buttons.list(Scope::Character)),
        [("Home", "@home"), ("Angel", "*snow angel*")]
    );
    // Up moves the second ahead of the first.
    click(&mut h, &state, "up 1");
    let first = &h.ui.windows.command_buttons.list(Scope::Character)[0];
    assert_eq!(first.label, "Angel");
    // Shown For moves Home to every character's list.
    click(&mut h, &state, "shown for 1");
    let list = control(&h, "list");
    let row = list.h / 3.0;
    h.move_to(list.x + list.w / 2.0, list.y + row * 2.5);
    h.frame(&state);
    h.press();
    h.frame(&state);
    h.release();
    h.frame(&state);
    let b = &h.ui.windows.command_buttons;
    assert_eq!(b.list(Scope::Character).len(), 1);
    assert_eq!(said(b.list(Scope::Everyone)), [("Home", "@home")]);
    // Remove takes Angel away; Done shows Home's button, which sends its line.
    click(&mut h, &state, "remove 0");
    assert!(h
        .ui
        .windows
        .command_buttons
        .list(Scope::Character)
        .is_empty());
    click(&mut h, &state, "Done");
    assert_eq!(click(&mut h, &state, "button Home"), ["@home"]);
}

#[test]
fn the_lists_are_kept_per_character() {
    let dir = std::env::temp_dir().join(format!("pyreal-command-buttons-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a settings folder");
    let state = in_world();
    let [mine, world, everyone] = command_buttons::file_names(&state.address, &state.name);
    // A character's file from when Command Buttons was a window of its own, with its place.
    std::fs::write(
        dir.join(&mine),
        "place\t60\t540\nshown\tyes\nbutton\tOld\t/old\t\t00000007\n",
    )
    .expect("an old file");
    let mut h = Harness::with_built_in_art();
    h.ui.hud.settings_dir = Some(dir.clone());
    h.frame(&state);
    h.frame(&state);
    assert_eq!(
        said(h.ui.windows.command_buttons.list(Scope::Character)),
        [("Old", "/old")]
    );
    assert!(!shown(&h));
    h.ui.windows.show_command_buttons(0.0);
    h.frame(&state);
    let b = &mut h.ui.windows.command_buttons;
    b.remove(Scope::Character, 0);
    b.add(Scope::Character, CommandButton::new("Snow", "*snow angel*"));
    b.add(Scope::World, CommandButton::new("Start", "/ra start"));
    b.add(Scope::Everyone, CommandButton::new("Home", "@home"));
    h.frame(&state);
    h.frame(&state);
    let text = std::fs::read_to_string(dir.join(&mine)).expect("the character's file");
    assert!(text.contains("button\tSnow\t*snow angel*"), "{text}");
    assert!(!text.contains("place") && !text.contains("shown"), "{text}");
    assert!(dir.join(world).exists() && dir.join(everyone).exists());

    // The same character comes back to its buttons.
    let mut again = Harness::with_built_in_art();
    again.ui.hud.settings_dir = Some(dir.clone());
    again.frame(&state);
    again.frame(&state);
    assert_eq!(again.ui.windows.command_buttons.all().len(), 3);
    // Another character on the same world shares the world's and everyone's, not this one's.
    let other = GameState {
        name: "Someone Else".into(),
        ..in_world()
    };
    let mut theirs = Harness::with_built_in_art();
    theirs.ui.hud.settings_dir = Some(dir.clone());
    theirs.frame(&other);
    assert!(!shown(&theirs));
    let names: Vec<&str> = theirs
        .ui
        .windows
        .command_buttons
        .all()
        .iter()
        .map(|(_, _, b)| b.shown())
        .collect();
    assert_eq!(names, ["Start", "Home"]);
    let _ = std::fs::remove_dir_all(&dir);
}

const SWORD: ObjectId = ObjectId(0x8000_0042);

/// The screen rectangle of shortcut bar slot `slot`, as the HUD last laid it out.
fn slot_rect(h: &Harness, slot: u32) -> Rect {
    h.ui.hud
        .drop_slots
        .iter()
        .find(|(_, s)| *s == slot)
        .map(|(r, _)| *r)
        .expect("the slot is on screen")
}

fn centre(r: Rect) -> (f32, f32) {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

/// Drag from `from` to `to`; what each frame of it asked for, together.
fn drag(h: &mut Harness, state: &GameState, from: Rect, to: Rect) -> Outcome {
    let mut all = Outcome::default();
    let mut keep = |o: Outcome| {
        all.requests.extend(o.requests);
        all.chat.extend(o.chat);
    };
    let (x, y) = centre(from);
    h.move_to(x, y);
    keep(h.frame(state));
    h.press();
    keep(h.frame(state));
    let (tx, ty) = centre(to);
    h.move_to((x + tx) / 2.0, (y + ty) / 2.0);
    keep(h.frame(state));
    h.move_to(tx, ty);
    keep(h.frame(state));
    h.release();
    keep(h.frame(state));
    keep(h.frame(state));
    all
}

/// Press the key action `action` for one frame; the chat lines it sent.
fn key(h: &mut Harness, state: &GameState, action: u32) -> Vec<String> {
    h.input.actions.push(action);
    let mut chat = h.frame(state).chat;
    chat.extend(h.frame(state).chat);
    chat
}

/// The first shortcut bar slot's key action; slot `n` is this plus `n`.
const SLOT_KEY: u32 = 0x1000_0042;

/// Whether a quad of `colour` was drawn inside `r` this frame.
fn drawn_in(h: &Harness, r: Rect, colour: u32) -> bool {
    h.list.quads.iter().any(|q| {
        q.colour == colour
            && q.dst.x >= r.x - 0.5
            && q.dst.y >= r.y - 0.5
            && q.dst.right() <= r.right() + 0.5
            && q.dst.bottom() <= r.bottom() + 0.5
    })
}

#[test]
fn the_palette_gives_a_button_s_tile_its_colour_in_the_window_and_on_the_bar() {
    let state = in_world();
    let mut h = opened(&state);
    h.ui.windows
        .command_buttons
        .add(Scope::Character, CommandButton::new("Home", "@home"));
    let first = h.ui.windows.command_buttons.list(Scope::Character)[0].clone();
    assert_eq!(first.colour, 0, "a new button has its id's colour");
    assert_eq!(first.letter(), 'H');
    click(&mut h, &state, "Edit");
    click(&mut h, &state, "color 0");
    let shown: Vec<String> = labels(&h)
        .into_iter()
        .filter(|l| l.starts_with("color "))
        .collect();
    assert_eq!(shown.len(), PALETTE.len(), "{shown:?}");
    // Cancel changes nothing.
    click(&mut h, &state, "Cancel");
    assert!(h.ui.windows.buttons_picking.is_none());
    assert_eq!(
        h.ui.windows.command_buttons.list(Scope::Character)[0].colour,
        0
    );
    click(&mut h, &state, "color 0");
    click(&mut h, &state, "color Blue");
    let blue = PALETTE.iter().find(|(n, _)| *n == "Blue").expect("blue").1;
    let b = h.ui.windows.command_buttons.list(Scope::Character)[0].clone();
    assert_eq!((b.label.as_str(), b.colour), ("Home", blue));
    assert!(h.ui.windows.buttons_picking.is_none(), "back to the rows");
    assert!(labels(&h).contains(&"Add Button".to_owned()));
    // The tile is drawn in the row, in the window and in its bar slot.
    assert!(drawn_in(&h, control(&h, "color 0"), blue));
    click(&mut h, &state, "Done");
    assert!(drawn_in(&h, control(&h, "button Home"), blue));
    h.ui.windows.command_buttons.put_on_bar(3, b.id, None, None);
    h.frame(&state);
    assert!(drawn_in(&h, slot_rect(&h, 3), blue));
}

#[test]
fn a_button_dragged_to_the_shortcut_bar_sends_its_one_line_by_click_and_key() {
    let mut state = in_world();
    state.shortcuts = vec![Shortcut {
        index: 2,
        name: "Sword".into(),
        object: Some(SWORD),
        spell: None,
        ac_icon: None,
        cooldown: None,
        look: None,
    }];
    let mut h = opened(&state);
    h.ui.windows.command_buttons.add(
        Scope::Character,
        CommandButton::new("Home", "@home").with_colour(0xFF2E_4A9E),
    );
    h.frame(&state);
    // Dropped on the sword's slot: the sword's shortcut comes off, and nothing is sent.
    let from = control(&h, "button Home");
    let to = slot_rect(&h, 2);
    let out = drag(&mut h, &state, from, to);
    assert_eq!(out.requests, [UiRequest::RemoveShortcut(SWORD)]);
    assert!(out.chat.is_empty(), "a drag sends nothing: {:?}", out.chat);
    let held = h.ui.windows.command_buttons.on_bar(2).cloned();
    assert_eq!(held.map(|b| b.label), Some("Home".into()));
    // The server still listing the sword there does not take the slot back.
    h.frame(&state);
    assert!(h.ui.windows.command_buttons.on_bar(2).is_some());
    state.shortcuts.clear();
    h.frame(&state);
    // A click on the slot sends the line once; so does its key.
    let (x, y) = centre(slot_rect(&h, 2));
    h.move_to(x, y);
    h.frame(&state);
    h.press();
    let mut chat = h.frame(&state).chat;
    h.release();
    chat.extend(h.frame(&state).chat);
    assert_eq!(chat, ["@home"]);
    assert_eq!(key(&mut h, &state, SLOT_KEY + 2), ["@home"]);
    for _ in 0..120 {
        assert!(h.frame(&state).chat.is_empty(), "nothing repeats");
    }
    // An empty slot's key sends nothing, and out of the world the button's key sends nothing.
    assert!(key(&mut h, &state, SLOT_KEY + 3).is_empty());
    let away = GameState {
        connected: false,
        ..state.clone()
    };
    assert!(key(&mut h, &away, SLOT_KEY + 2).is_empty());
    // Dragged to another slot it moves there.
    let r0 = slot_rect(&h, 2);
    let r1 = slot_rect(&h, 6);
    let out = drag(&mut h, &state, r0, r1);
    assert!(out.requests.is_empty() && out.chat.is_empty());
    assert!(h.ui.windows.command_buttons.on_bar(2).is_none());
    assert!(h.ui.windows.command_buttons.on_bar(6).is_some());
    // An item the server then puts in that slot wins it; the button stays in the window.
    state.shortcuts = vec![Shortcut {
        index: 6,
        ..state_sword()
    }];
    h.frame(&state);
    assert!(h.ui.windows.command_buttons.on_bar(6).is_none());
    assert_eq!(h.ui.windows.command_buttons.all().len(), 1);
    assert_eq!(key(&mut h, &state, SLOT_KEY + 6), Vec::<String>::new());
    // Back on an empty slot, a drag off the bar onto the open screen takes it off.
    state.shortcuts.clear();
    let from = control(&h, "button Home");
    let r1 = slot_rect(&h, 9);
    drag(&mut h, &state, from, r1);
    assert!(h.ui.windows.command_buttons.on_bar(9).is_some());
    let r0 = slot_rect(&h, 9);
    drag(&mut h, &state, r0, Rect::new(900.0, 200.0, 10.0, 10.0));
    assert_eq!(h.ui.windows.command_buttons.held_slots(), 0);
}

fn state_sword() -> Shortcut {
    Shortcut {
        index: 0,
        name: "Sword".into(),
        object: Some(SWORD),
        spell: None,
        ac_icon: None,
        cooldown: None,
        look: None,
    }
}

#[test]
fn an_item_dropped_on_a_button_s_slot_takes_the_slot() {
    let state = in_world();
    let mut h = opened(&state);
    h.ui.windows
        .command_buttons
        .add(Scope::Character, CommandButton::new("Home", "@home"));
    h.frame(&state);
    let from = control(&h, "button Home");
    let r1 = slot_rect(&h, 4);
    drag(&mut h, &state, from, r1);
    assert!(h.ui.windows.command_buttons.on_bar(4).is_some());
    // An item shortcut dragged from slot 1 onto it: the button goes to slot 1.
    let with_sword = GameState {
        shortcuts: vec![Shortcut {
            index: 1,
            ..state_sword()
        }],
        ..state.clone()
    };
    h.frame(&with_sword);
    let (x, y) = centre(slot_rect(&h, 1));
    let (tx, ty) = centre(slot_rect(&h, 4));
    h.move_to(x, y);
    h.frame(&with_sword);
    h.press();
    h.frame(&with_sword);
    h.move_to(tx, ty);
    let lifted = h.frame(&with_sword);
    assert_eq!(lifted.requests, [UiRequest::RemoveShortcut(SWORD)]);
    // The runtime took the sword off at once; the drop asks for it in slot 4.
    h.release();
    let out = h.frame(&state);
    assert!(out.requests.contains(&UiRequest::DragDrop {
        item: SWORD,
        target: DropTarget::ShortcutAlias { slot: 4, from: 1 },
    }));
    let placed = GameState {
        shortcuts: vec![Shortcut {
            index: 4,
            ..state_sword()
        }],
        ..state.clone()
    };
    h.frame(&placed);
    assert!(h.ui.windows.command_buttons.on_bar(4).is_none());
    assert!(h.ui.windows.command_buttons.on_bar(1).is_some());
}

#[test]
fn with_rynthsuite_off_the_bar_s_buttons_leave_it_until_it_is_on_again() {
    let state = in_world();
    let mut h = opened(&state);
    h.ui.windows.command_buttons.add(
        Scope::Character,
        CommandButton::new("Home", "@home").with_colour(0xFF2E_4A9E),
    );
    let id = h.ui.windows.command_buttons.list(Scope::Character)[0].id;
    h.ui.windows.command_buttons.put_on_bar(4, id, None, None);
    h.frame(&state);
    assert!(drawn_in(&h, slot_rect(&h, 4), 0xFF2E_4A9E));
    assert_eq!(h.ui.windows.bar_button_slots(), 1 << 4);
    // Off: not drawn, its key sends nothing, and the slot is empty to the game.
    h.ui.options.rynthsuite = false;
    h.frame(&state);
    h.frame(&state);
    assert!(!drawn_in(&h, slot_rect(&h, 4), 0xFF2E_4A9E));
    assert!(key(&mut h, &state, SLOT_KEY + 4).is_empty());
    assert!(h.ui.windows.bar_button(4).is_none());
    assert_eq!(h.ui.windows.bar_button_slots(), 0);
    // On again: the button is back in its slot and sends its line.
    h.ui.options.rynthsuite = true;
    h.frame(&state);
    h.frame(&state);
    assert!(drawn_in(&h, slot_rect(&h, 4), 0xFF2E_4A9E));
    assert_eq!(key(&mut h, &state, SLOT_KEY + 4), ["@home"]);
    assert_eq!(h.ui.windows.command_buttons.all().len(), 1);
}

#[test]
fn a_button_in_the_third_row_sends_its_line_and_is_put_away_with_the_row() {
    use pyreal_client_contract::actions::pyreal::USE_SHORTCUT_19;
    let state = in_world();
    let mut h = opened(&state);
    h.ui.windows
        .command_buttons
        .add(Scope::Character, CommandButton::new("Home", "@home"));
    h.ui.options.action_rows = 3;
    h.frame(&state);
    h.frame(&state);
    let from = control(&h, "button Home");
    let to = slot_rect(&h, 26);
    drag(&mut h, &state, from, to);
    assert!(h.ui.windows.command_buttons.on_bar(26).is_some());
    assert_eq!(h.ui.windows.bar_button_slots(), 1 << 26);
    let third = USE_SHORTCUT_19.0 + (26 - 18);
    assert_eq!(key(&mut h, &state, third), ["@home"]);
    // With one row its key does nothing, and it is there again with three.
    h.ui.options.action_rows = 1;
    h.frame(&state);
    h.frame(&state);
    assert!(key(&mut h, &state, third).is_empty());
    h.ui.options.action_rows = 3;
    h.frame(&state);
    h.frame(&state);
    assert_eq!(key(&mut h, &state, third), ["@home"]);
}

#[test]
fn a_button_on_the_bar_comes_back_with_the_character() {
    let dir =
        std::env::temp_dir().join(format!("pyreal-command-button-bar-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a settings folder");
    let state = in_world();
    let mut h = Harness::with_built_in_art();
    h.ui.hud.settings_dir = Some(dir.clone());
    h.frame(&state);
    h.ui.windows.show_command_buttons(0.0);
    h.frame(&state);
    h.ui.windows.command_buttons.add(
        Scope::World,
        CommandButton::new("Start", "/ra start").with_colour(0xFF2E_4A9E),
    );
    h.frame(&state);
    let from = control(&h, "button Start");
    let r1 = slot_rect(&h, 5);
    drag(&mut h, &state, from, r1);
    let [mine, world, _] = command_buttons::file_names(&state.address, &state.name);
    let id = h.ui.windows.command_buttons.list(Scope::World)[0].id;
    let text = std::fs::read_to_string(dir.join(&mine)).expect("the character's file");
    assert!(text.contains(&format!("slot\t5\t{id:08X}")), "{text}");
    let text = std::fs::read_to_string(dir.join(world)).expect("the world's file");
    assert!(
        text.contains(&format!("button\tStart\t/ra start\t#2E4A9E\t{id:08X}")),
        "{text}"
    );

    // Logged in again: the slot holds the button and its key sends the line.
    let mut again = Harness::with_built_in_art();
    again.ui.hud.settings_dir = Some(dir.clone());
    again.frame(&state);
    again.frame(&state);
    let b = again.ui.windows.command_buttons.on_bar(5).cloned();
    assert_eq!(
        b.map(|b| (b.label, b.colour)),
        Some(("Start".into(), 0xFF2E_4A9E))
    );
    assert_eq!(key(&mut again, &state, SLOT_KEY + 5), ["/ra start"]);
    // Another character on the world has the button in its window, not on its bar.
    let other = GameState {
        name: "Someone Else".into(),
        ..in_world()
    };
    let mut theirs = Harness::with_built_in_art();
    theirs.ui.hud.settings_dir = Some(dir.clone());
    theirs.frame(&other);
    assert_eq!(theirs.ui.windows.command_buttons.all().len(), 1);
    assert_eq!(theirs.ui.windows.command_buttons.held_slots(), 0);
    let _ = std::fs::remove_dir_all(&dir);
}

/// An instrument: Command Buttons in Pyreal's two schemes and in Custom colours, into
/// `<PYREAL_UI_SHOTS>/command-buttons-<scheme>-*.png`: the buttons with a tooltip, the edit rows,
/// a Shown For list open and the colours.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_command_buttons_window_for_a_person_to_look_at() {
    use std::sync::Arc;

    use pyreal_horizon::art::Art;
    use pyreal_horizon::draw::DrawList;
    use pyreal_horizon::options::HorizonOptions;
    use pyreal_horizon::ui::input::InputFrame;
    use pyreal_horizon::ui::scheme::ColourScheme;
    use pyreal_horizon::ui::HorizonUi;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let state = in_world();
    let colour = |name: &str| PALETTE.iter().find(|(n, _)| *n == name).map_or(0, |c| c.1);
    for (scheme, name) in [
        (ColourScheme::Horizon, "horizon"),
        (ColourScheme::ThroneOfDestiny, "throne"),
        (ColourScheme::Horizon, "custom"),
    ] {
        let pieces = pyreal_horizon::pieces::Pieces::built_in();
        let art = Arc::new(Art::new(Arc::new(pieces)).with_scheme(scheme.scheme()));
        let options = HorizonOptions {
            colour_scheme: scheme,
            rynthsuite: true,
            ..HorizonOptions::default()
        };
        let mut h = Harness {
            ui: HorizonUi::new(Arc::clone(&art), options),
            list: DrawList::default(),
            input: InputFrame::default(),
            screen: (1920.0, 1080.0),
        };
        if name == "custom" {
            use pyreal_horizon::rynth_colours::{COLOUR_KEYS, THEME_KEY};
            h.ui.options.rynth_colours.set(THEME_KEY, "custom");
            for (key, c) in COLOUR_KEYS.iter().zip([
                "#5BD6C8", "#F0E070", "#141C24", "#0E141A", "#222E3A", "#3A4A5A", "#E6EEF4",
                "#8A9AA8",
            ]) {
                h.ui.options.rynth_colours.set(key, c);
            }
        }
        h.frame(&state);
        h.ui.windows.show_command_buttons(0.0);
        let b = &mut h.ui.windows.command_buttons;
        b.add(
            Scope::Character,
            CommandButton::new("Snow Angel", "*snow angel*").with_colour(colour("Sky")),
        );
        b.add(
            Scope::Character,
            CommandButton::new("", "/fixcombat").with_colour(colour("Teal")),
        );
        b.add(
            Scope::World,
            CommandButton::new("Start Bot", "/ra start").with_colour(colour("Green")),
        );
        b.add(
            Scope::World,
            CommandButton::new("Stop Bot", "/ra stop").with_colour(colour("Red")),
        );
        b.add(
            Scope::Everyone,
            CommandButton::new("Home", "@home").with_colour(colour("Gold")),
        );
        b.add(
            Scope::Everyone,
            CommandButton::new("Lifestone", "/lifestone").with_colour(colour("Plum")),
        );
        let settle = |h: &mut Harness| {
            for _ in 0..30 {
                h.frame(&state);
            }
        };
        // The window on top, with room round it for a tooltip or an open list.
        let part = |h: &Harness| {
            h.ui.windows
                .rects(1.0)
                .last()
                .map(|(_, r)| Rect::new(r.x - 16.0, r.y - 16.0, r.w + 200.0, r.h + 120.0))
        };
        let shot = |h: &mut Harness, what: &str| {
            h.frame(&state);
            crate::ui_shots::write_part(
                &dir.join(format!("command-buttons-{name}-{what}.png")),
                h,
                &art,
                part(h),
            );
        };
        settle(&mut h);
        let (x, y) = centre(control(&h, "button Start Bot"));
        h.move_to(x, y);
        settle(&mut h);
        shot(&mut h, "buttons");
        click(&mut h, &state, "Edit");
        h.move_to(0.0, 0.0);
        settle(&mut h);
        shot(&mut h, "editing");
        click(&mut h, &state, "shown for 2");
        h.move_to(0.0, 0.0);
        settle(&mut h);
        shot(&mut h, "shown-for");
        click(&mut h, &state, "shown for 2");
        click(&mut h, &state, "color 2");
        let (x, y) = centre(control(&h, "color Violet"));
        h.move_to(x, y);
        settle(&mut h);
        shot(&mut h, "colours");
    }
}

#[test]
fn buttons_past_the_window_s_foot_start_at_the_first_and_scroll_to_the_last() {
    let state = in_world();
    let mut h = opened(&state);
    for n in 0..120 {
        let b = CommandButton::new(&format!("Button {n}"), "@home");
        h.ui.windows.command_buttons.add(Scope::Character, b);
    }
    h.frame(&state);
    for (first, last) in [
        ("button Button 0", "button Button 119"),
        ("remove 0", "remove 119"),
    ] {
        if first == "remove 0" {
            click(&mut h, &state, "Edit");
        }
        let bar = control(&h, "scroll");
        assert!(control(&h, first).y >= bar.y);
        wheel_to_end(&mut h, &state, bar);
        let last = control(&h, last);
        assert!(last.y > bar.y && last.bottom() <= bar.bottom());
    }
}
