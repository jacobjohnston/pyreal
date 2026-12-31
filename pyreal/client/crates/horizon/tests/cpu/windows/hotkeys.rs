//! The player's hotkeys, ported from RynthCore's: a bound key fires once in the world and the
//! game never gets it, typing holds it back except for the F keys, the Settings window's Hotkeys
//! tab adds, edits, switches off and removes them with the key captured from the keyboard, and
//! `/rc hotkey` answers in the chat.

use pyreal_client_contract::chat::mainchat::ChatFocusView;
use pyreal_client_contract::UiRequest;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::runtime::HorizonFrontEnd;
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::hotkeys::{self, HotkeyBinding, HotkeyFile, KeyCombo};
use pyreal_horizon::ui::input::vk;
use pyreal_horizon::ui::panels::rynth_settings;
use pyreal_horizon::ui::panels::WindowId;
use pyreal_horizon::ui::Outcome;
use pyreal_input::host::HostEvent;
use pyreal_input::keys::Key;

use super::common::{breaks_text_rules, click_rect, in_world};
use crate::Harness;

const F4: (usize, u16) = (0x73, 0x3E);
const F5: (usize, u16) = (0x74, 0x3F);
const F6: (usize, u16) = (0x75, 0x40);
const F7: (usize, u16) = (0x76, 0x41);
const G: (usize, u16) = (0x47, 0x22);
const Q: (usize, u16) = (0x51, 0x10);
const CTRL: (usize, u16) = (0x11, 0x1D);
const ESC: (usize, u16) = (0x1B, 0x01);

/// A character in the world whose chat line can be typed into and sent.
fn world() -> GameState {
    let mut focus = ChatFocusView {
        focus: 1,
        ..ChatFocusView::default()
    };
    focus.enabled[1] = true;
    focus.selectable[1] = true;
    GameState {
        chat_focus: focus,
        ..in_world()
    }
}

fn combo(text: &str) -> KeyCombo {
    hotkeys::parse(text).expect("a combo")
}

/// The interface with RynthSuite on and its art, a few frames into the world.
fn in_game(state: &GameState) -> Harness {
    let mut h = Harness::with_built_in_art();
    for _ in 0..3 {
        h.frame(state);
    }
    h
}

/// Keys from the host, `(key, pressed)` each, through the front end with the harness's
/// interface; whether each went on to the game.
fn keys(h: &mut Harness, events: &[((usize, u16), bool)]) -> Vec<bool> {
    let mut front = HorizonFrontEnd::new(
        std::sync::Arc::new(pyreal_horizon::art::Art::empty()),
        Default::default(),
        None,
    );
    std::mem::swap(&mut front.ui, &mut h.ui);
    let forwarded = events
        .iter()
        .map(|((vk, scan), pressed)| {
            let event = HostEvent::KeyboardInput {
                key: Key::new(*vk, *scan),
                pressed: *pressed,
                text: None,
            };
            front.host_event(&event, 0).forward
        })
        .collect();
    std::mem::swap(&mut front.ui, &mut h.ui);
    forwarded
}

fn tap(h: &mut Harness, key: (usize, u16)) -> bool {
    let went = keys(h, &[(key, true)])[0];
    keys(h, &[(key, false)]);
    went
}

/// The lines Pyreal put in the chat.
fn shown(out: &Outcome) -> Vec<String> {
    out.requests
        .iter()
        .filter_map(|r| match r {
            UiRequest::DisplayChatText { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

/// The lines sent on to the game.
fn sent(out: &Outcome) -> Vec<String> {
    let mut lines: Vec<String> = out
        .requests
        .iter()
        .filter_map(|r| match r {
            UiRequest::ChatLine { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect();
    lines.extend(out.chat.iter().cloned());
    lines
}

fn add(h: &mut Harness, text: &str, action: &str, command: &str) {
    h.ui.windows
        .hotkeys
        .add(HotkeyBinding::new(combo(text), action, command));
}

#[test]
fn a_bound_key_fires_once_and_the_game_gets_neither_the_press_nor_its_repeats() {
    let state = world();
    let mut h = in_game(&state);
    add(&mut h, "F5", "panel:Inventory", "");
    add(&mut h, "Ctrl+F6", hotkeys::COMMAND, "/ra start");
    assert!(!h.ui.windows.is_open(WindowId::Inventory));
    // The press and its repeats are the hotkey's, the release goes on.
    assert_eq!(
        keys(&mut h, &[(F5, true), (F5, true), (F5, true)]),
        [false, false, false]
    );
    let out = h.frame(&state);
    assert!(h.ui.windows.is_open(WindowId::Inventory), "fired");
    assert!(shown(&out).is_empty(), "{:?}", shown(&out));
    keys(&mut h, &[(F5, false)]);
    h.frame(&state);
    assert!(
        h.ui.windows.is_open(WindowId::Inventory),
        "the repeats fired nothing more"
    );
    // Its exact modifiers only: F6 alone is the game's, Ctrl+F6 sends its line.
    assert!(tap(&mut h, F6), "F6 without Control goes on");
    assert!(sent(&h.frame(&state)).is_empty());
    assert_eq!(
        keys(
            &mut h,
            &[(CTRL, true), (F6, true), (F6, false), (CTRL, false)]
        ),
        [true, false, true, true]
    );
    assert_eq!(sent(&h.frame(&state)), ["/ra start"]);
    // A key with no hotkey goes on.
    assert!(tap(&mut h, F7));
    // Switched off, the hotkeys keep to themselves.
    h.ui.windows.hotkeys.set_enabled(false);
    assert!(tap(&mut h, F5));
    h.frame(&state);
    assert!(h.ui.windows.is_open(WindowId::Inventory));
}

#[test]
fn typing_holds_a_hotkey_back_but_an_f_key_and_nothing_fires_while_the_hud_is_laid_out() {
    let state = world();
    let mut h = in_game(&state);
    add(&mut h, "Q", hotkeys::COMMAND, "/ra start");
    add(&mut h, "F4", hotkeys::COMMAND, "/ra stop");
    // A text box has the keyboard: Q is typed into it, F4 fires.
    h.ui.text_focus = true;
    tap(&mut h, Q);
    assert!(h.ui.windows.hotkeys.fired.is_empty(), "Q is typed");
    tap(&mut h, F4);
    assert_eq!(
        h.ui.windows.hotkeys.fired.len(),
        1,
        "an F key fires while typing"
    );
    assert_eq!(sent(&h.frame(&state)), ["/ra stop"]);
    h.ui.text_focus = false;
    h.frame(&state);
    assert!(!tap(&mut h, Q));
    assert_eq!(sent(&h.frame(&state)), ["/ra start"]);
    // While the HUD is laid out, every key is the layout's.
    h.ui.windows.open(WindowId::Layout, 0.0);
    h.frame(&state);
    tap(&mut h, F4);
    assert!(h.ui.windows.hotkeys.fired.is_empty());
    assert!(sent(&h.frame(&state)).is_empty());
}

#[test]
fn nothing_fires_while_rynthsuite_is_off() {
    let state = world();
    let mut h = in_game(&state);
    add(&mut h, "F4", hotkeys::COMMAND, "/ra stop");
    h.ui.options.rynthsuite = false;
    assert!(tap(&mut h, F4), "F4 goes on to the game");
    assert!(h.ui.windows.hotkeys.fired.is_empty());
    assert!(sent(&h.frame(&state)).is_empty());
    h.ui.options.rynthsuite = true;
    assert!(!tap(&mut h, F4));
    assert_eq!(sent(&h.frame(&state)), ["/ra stop"]);
}

#[test]
fn nothing_fires_outside_the_world() {
    let state = GameState::default();
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    add(&mut h, "F4", hotkeys::COMMAND, "/ra stop");
    assert!(tap(&mut h, F4));
    assert!(sent(&h.frame(&state)).is_empty());
}

// ── The Settings window's Hotkeys tab ───────────────────────────────────

fn find(h: &Harness, name: &str) -> Option<Rect> {
    h.ui.windows
        .rynth_settings
        .controls
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, r)| *r)
}

fn control(h: &Harness, name: &str) -> Rect {
    find(h, name).unwrap_or_else(|| {
        let all: Vec<&String> =
            h.ui.windows
                .rynth_settings
                .controls
                .iter()
                .map(|(n, _)| n)
                .collect();
        panic!("no control {name:?} in {all:?}")
    })
}

fn press(h: &mut Harness, state: &GameState, name: &str) {
    let r = control(h, name);
    click_rect(h, state, r);
}

fn shows(h: &Harness, text: &str) -> bool {
    h.ui.windows.rynth_settings.texts.iter().any(|t| t == text)
}

/// The Settings window open on its Hotkeys tab, the hotkeys kept in a file of a folder of the
/// test's own.
fn on_the_tab(name: &str) -> (Harness, GameState, std::path::PathBuf) {
    let state = world();
    let mut h = in_game(&state);
    let dir = std::env::temp_dir().join(format!("pyreal-hotkeys-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a folder");
    let path = dir.join(hotkeys::FILE_NAME);
    h.ui.windows.hotkeys.load(Some(path.clone()));
    h.ui.windows.open_by_name("rynth-settings");
    h.ui.windows
        .rynth_settings
        .show_tab(rynth_settings::HOTKEYS_TAB);
    for _ in 0..3 {
        h.frame(&state);
    }
    (h, state, path)
}

fn kept(path: &std::path::Path) -> HotkeyFile {
    hotkeys::parse_file(&std::fs::read_to_string(path).expect("the file is written"))
}

#[test]
fn a_hotkey_is_added_with_its_key_captured_and_its_action_picked_switched_off_and_removed() {
    let (mut h, state, path) = on_the_tab("editor");
    assert!(shows(&h, "Hotkeys On"));
    assert!(shows(&h, "Choose Add hotkey to assign a key and action."));
    press(&mut h, &state, "add hotkey");
    assert!(
        h.ui.windows.hotkeys.capturing(),
        "Add hotkey waits for the key"
    );
    assert!(shows(&h, "Press a key... (Esc cancels)"));
    // Control and G pressed: the capture takes them, and the game gets neither G nor its release.
    assert_eq!(
        keys(
            &mut h,
            &[(CTRL, true), (G, true), (G, false), (CTRL, false)]
        ),
        [true, false, true, true]
    );
    h.frame(&state);
    h.frame(&state);
    assert!(!h.ui.windows.hotkeys.capturing());
    assert!(
        shows(&h, "Ctrl+G"),
        "{:?}",
        h.ui.windows.rynth_settings.texts
    );
    assert!(h.ui.windows.hotkeys.fired.is_empty());
    // The action, from the list: the More macro actions have their own heading.
    press(&mut h, &state, "hotkey action");
    assert!(shows(&h, "More macro actions"));
    assert!(
        find(&h, "hotkey action reload").is_none(),
        "Pyreal can't reload the engine"
    );
    assert!(
        find(&h, "hotkey action heal").is_some(),
        "the one-touch heal is offered"
    );
    press(&mut h, &state, "hotkey action looting");
    assert!(shows(&h, "Toggle Looting"));
    press(&mut h, &state, "hotkey save");
    let want = HotkeyBinding::new(combo("Ctrl+G"), "looting", "");
    assert_eq!(h.ui.windows.hotkeys.bindings(), std::slice::from_ref(&want));
    assert_eq!(kept(&path).bindings, [want], "written at once");
    assert!(
        h.ui.windows.hotkeys.editor.is_none(),
        "Save closes the editor"
    );
    // The hotkey's own box switches it off, and Hotkeys On all of them.
    press(&mut h, &state, "hotkey 0 on");
    assert!(!h.ui.windows.hotkeys.bindings()[0].enabled);
    assert!(!kept(&path).bindings[0].enabled);
    press(&mut h, &state, "hotkeys/top/hotkeys");
    assert!(!h.ui.windows.hotkeys.enabled());
    assert!(!kept(&path).enabled);
    press(&mut h, &state, "hotkey 0 remove");
    assert!(h.ui.windows.hotkeys.bindings().is_empty());
    assert!(kept(&path).bindings.is_empty());
    for t in &h.ui.windows.rynth_settings.texts {
        assert_eq!(breaks_text_rules(t), None, "{t}");
    }
    let _ = std::fs::remove_dir_all(path.parent().expect("its folder"));
}

#[test]
fn esc_cancels_the_capture_and_leaves_the_window_open() {
    let (mut h, state, path) = on_the_tab("esc");
    press(&mut h, &state, "add hotkey");
    assert!(h.ui.windows.hotkeys.capturing());
    assert_eq!(keys(&mut h, &[(ESC, true), (ESC, false)]), [false, true]);
    h.frame(&state);
    h.frame(&state);
    assert!(!h.ui.windows.hotkeys.capturing());
    assert!(h.ui.windows.is_open(WindowId::RynthSettings));
    assert!(shows(&h, "Click to set"));
    // Saving wants a key.
    press(&mut h, &state, "hotkey save");
    assert!(h.ui.windows.hotkeys.bindings().is_empty());
    press(&mut h, &state, "hotkey cancel");
    assert!(h.ui.windows.hotkeys.editor.is_none());
    let _ = std::fs::remove_dir_all(path.parent().expect("its folder"));
}

#[test]
fn a_chat_command_and_a_meta_state_are_typed_and_a_binding_pyreal_cant_do_is_kept_and_said() {
    let (mut h, state, path) = on_the_tab("typed");
    // RynthCore's engine reload, from a copy of its file: kept, shown, never fired.
    h.ui.windows
        .hotkeys
        .add(HotkeyBinding::new(combo("F6"), "reload", ""));
    h.frame(&state);
    assert!(
        h.ui.windows
            .rynth_settings
            .texts
            .iter()
            .any(|t| t.starts_with("Pyreal can't do this, so it is kept and never fires.")),
        "{:?}",
        h.ui.windows.rynth_settings.texts
    );
    assert!(tap(&mut h, F6), "it never fires");
    // A chat command, typed.
    press(&mut h, &state, "add hotkey");
    keys(&mut h, &[(F7, true), (F7, false)]);
    h.frame(&state);
    press(&mut h, &state, "hotkey action");
    press(&mut h, &state, "hotkey action command");
    press(&mut h, &state, "hotkey command");
    h.input.chars = "/ra start".chars().collect();
    h.frame(&state);
    h.input.keys.push(vk::ENTER);
    h.frame(&state);
    h.frame(&state);
    press(&mut h, &state, "hotkey save");
    assert_eq!(
        h.ui.windows.hotkeys.bindings()[1],
        HotkeyBinding::new(combo("F7"), hotkeys::COMMAND, "/ra start")
    );
    assert_eq!(kept(&path).bindings.len(), 2);
    assert!(shows(&h, "Chat command /ra start"));
    let _ = std::fs::remove_dir_all(path.parent().expect("its folder"));
}

// ── /rc hotkey ──────────────────────────────────────────────────────────

/// `text` typed on the chat line and sent; the frame that sent it.
fn say(h: &mut Harness, state: &GameState, text: &str) -> Outcome {
    h.input.keys.push(vk::ENTER);
    h.input
        .actions
        .push(pyreal_client_contract::actions::chat_entry::BEGIN_CHAT_MODE.0);
    h.frame(state);
    h.input.chars = text.chars().collect();
    h.frame(state);
    h.input.keys.push(vk::ENTER);
    h.frame(state)
}

#[test]
fn rc_hotkey_is_answered_by_pyreal_and_never_sent_on() {
    let state = world();
    let mut h = in_game(&state);
    let out = say(&mut h, &state, "/rc hotkey add F5 combat");
    assert_eq!(shown(&out), ["Hotkey added. F5 runs Toggle Combat."]);
    assert!(sent(&out).is_empty(), "{:?}", sent(&out));
    assert_eq!(
        h.ui.windows.hotkeys.bindings(),
        [HotkeyBinding::new(combo("F5"), "combat", "")]
    );
    let out = say(&mut h, &state, "/rc hotkey list");
    assert_eq!(
        shown(&out),
        ["Your hotkeys, which are on.", "  F5 runs Toggle Combat"]
    );
    let out = say(&mut h, &state, "/rc hotkey off");
    assert!(shown(&out)[0].starts_with("Hotkeys disabled."));
    assert!(!h.ui.windows.hotkeys.enabled());
    let out = say(&mut h, &state, "/rc hotkey add F6 reload");
    assert!(shown(&out)[0].starts_with("Pyreal can't do Reload the engine."));
    let out = say(&mut h, &state, "/rc hotkey");
    assert_eq!(shown(&out), [hotkeys::USAGE]);
    for line in shown(&out) {
        assert_eq!(breaks_text_rules(&line), None, "{line}");
    }
    // /rc hotkeys opens Settings on the Hotkeys tab.
    let out = say(&mut h, &state, "/rc hotkeys");
    assert!(sent(&out).is_empty());
    h.frame(&state);
    assert!(h.ui.windows.is_open(WindowId::RynthSettings));
    assert_eq!(
        rynth_settings::tabs()[h.ui.windows.rynth_settings.tab].name,
        rynth_settings::HOTKEYS_TAB
    );
    // Any other line goes on as it is.
    let out = say(&mut h, &state, "/rcx hotkey list");
    assert_eq!(sent(&out), ["/rcx hotkey list"]);
}

#[test]
fn the_hotkeys_words_follow_the_text_rules() {
    let mut texts: Vec<String> = vec![hotkeys::USAGE.into(), hotkeys::KEY_LIST.into()];
    for a in hotkeys::built_ins() {
        texts.push(a.name.into());
        texts.push(a.tip.into());
        if let Err(why) = a.does {
            texts.push(why.into());
        }
    }
    for g in [hotkeys::Gate::NotInWorld, hotkeys::Gate::Typing] {
        texts.push(g.says().into());
    }
    for bad in ["", "Ctrl", "Ctrl+Banana", "Esc"] {
        texts.push(hotkeys::parse(bad).expect_err("refused"));
    }
    for t in texts {
        assert_eq!(breaks_text_rules(&t), None, "{t}");
    }
}

#[test]
fn the_auto_sort_hotkey_switches_rynthsorts_auto_sort() {
    use pyreal_automation::rynth_sort::screen::ScreenAsk;
    use pyreal_horizon::ui::panels::automation::AutomationRequest;
    let state = world();
    let mut h = in_game(&state);
    add(&mut h, "F5", "autosort", "");
    let _ = h.ui.windows.automation.take_requests();
    tap(&mut h, F5);
    let out = h.frame(&state);
    let asked = h.ui.windows.automation.take_requests();
    assert!(
        asked.contains(&AutomationRequest::Sort(ScreenAsk::Auto(true))),
        "{asked:?}"
    );
    assert!(!out.settings.iter().any(|(k, _)| k == "sort-loot"));
}

#[test]
fn the_meta_editor_hotkey_opens_and_shuts_the_meta_window() {
    let state = world();
    let mut h = in_game(&state);
    add(&mut h, "F4", "panel:Meta", "");
    assert!(!h.ui.windows.is_open(WindowId::Meta));
    assert!(!tap(&mut h, F4), "the hotkey's press");
    h.frame(&state);
    assert!(h.ui.windows.is_open(WindowId::Meta));
    tap(&mut h, F4);
    h.frame(&state);
    assert!(!h.ui.windows.is_open(WindowId::Meta));
}
