//! Enter opens the chat line whenever no other text box has the keyboard: after a window that
//! had it closes, after a click on the world lets it go, and after a question is answered.

use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::{GameState, Prompt};
use pyreal_horizon::ui::input::vk;
use pyreal_horizon::ui::kit::BODY_TOP;
use pyreal_horizon::ui::panels::WindowId;

use crate::Harness;

fn in_world() -> GameState {
    GameState {
        in_world: true,
        name: "Tester".into(),
        ..GameState::default()
    }
}

/// Enter pressed as the key map binds it: the key, and the game's enter-chat action.
fn press_enter(h: &mut Harness) {
    h.input.keys.push(vk::ENTER);
    h.input
        .actions
        .push(pyreal_client_contract::actions::chat_entry::BEGIN_CHAT_MODE.0);
}

/// The Spellbook's search box, as the window was last laid out.
fn spell_search(h: &Harness) -> Rect {
    let (x, y) =
        h.ui.windows
            .state(WindowId::Actions)
            .pos
            .expect("the window was drawn");
    let ((w, _), _) = WindowId::Actions.geometry();
    Rect::new(x + 12.0, y + BODY_TOP + 32.0, w - 24.0, 34.0)
}

/// The Spellbook open with its search box holding the keyboard.
fn searching(state: &GameState) -> Harness {
    let mut h = Harness::new(Default::default());
    h.frame(state);
    h.ui.windows.open(WindowId::Actions, 0.0);
    for _ in 0..12 {
        h.frame(state);
    }
    let s = spell_search(&h);
    h.move_to(s.x + 20.0, s.y + s.h / 2.0);
    h.press();
    h.frame(state);
    h.release();
    h.frame(state);
    assert!(
        h.ui.windows.has_text_focus(),
        "premise: the search box has the keyboard"
    );
    h
}

#[test]
fn enter_opens_the_chat_line_after_the_window_whose_box_had_the_keyboard_closes() {
    let state = in_world();
    let mut h = searching(&state);
    h.ui.windows.close(WindowId::Actions);
    h.frame(&state);
    press_enter(&mut h);
    h.frame(&state);
    assert!(h.ui.hud.log.typing(), "Enter did not open the chat line");
}

#[test]
fn enter_opens_the_chat_line_after_a_click_on_the_world_lets_a_box_go() {
    let state = in_world();
    let mut h = searching(&state);
    h.move_to(1500.0, 300.0);
    h.press();
    h.frame(&state);
    h.release();
    h.frame(&state);
    press_enter(&mut h);
    h.frame(&state);
    assert!(h.ui.hud.log.typing(), "Enter did not open the chat line");
}

#[test]
fn enter_on_a_question_answers_it_and_leaves_the_chat_line_shut() {
    let mut state = in_world();
    state.prompts = vec![Prompt {
        id: 7,
        text: "Do you want to leave?".into(),
        question: true,
        modal: true,
        waiting: 0,
        offer: None,
    }];
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    press_enter(&mut h);
    let out = h.frame(&state);
    assert!(out.answers.contains(&(7, true)), "{:?}", out.answers);
    assert!(
        !h.ui.hud.log.typing(),
        "the Enter that answered the question also opened the chat line"
    );
    state.prompts.clear();
    h.frame(&state);
    press_enter(&mut h);
    h.frame(&state);
    assert!(h.ui.hud.log.typing(), "Enter did not open the chat line");
}

/// The docked window's tab called `name`.
fn tab_named(h: &Harness, name: &str) -> u32 {
    let tabs = &h.ui.hud.log.tabs;
    tabs.in_window(0)
        .into_iter()
        .find(|id| tabs.tab(*id).is_some_and(|t| t.title() == name))
        .unwrap_or_else(|| panic!("no {name} tab"))
}

#[test]
fn enter_opens_the_chat_line_with_the_keys_after_a_click_in_a_pulled_out_tab() {
    let state = in_world();
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    let id = tab_named(&h, "Main");
    let mut out = pyreal_horizon::ui::Outcome::default();
    let w =
        h.ui.hud
            .log
            .move_tab(id, None, &mut out)
            .expect("a window of its own");
    h.frame(&state);
    h.frame(&state);
    let (x, y) = h.ui.hud.log.popped_at(w).expect("its window is drawn");
    h.move_to(x + 60.0, y + 80.0);
    h.press();
    h.frame(&state);
    h.release();
    h.frame(&state);
    h.move_to(1500.0, 300.0);
    press_enter(&mut h);
    h.frame(&state);
    h.frame(&state);
    assert!(h.ui.hud.log.typing(), "Enter did not open the chat line");
    assert!(h.ui.text_focus, "the open line does not have the keys");
}

#[test]
fn enter_opens_the_chat_line_with_the_keys_after_a_drag() {
    let mut state = in_world();
    state.new_chat = (0..30)
        .map(|n| pyreal_horizon::ui::game::ChatLine {
            chat_type: 0,
            text: format!("line {n} of the log"),
            window: 0,
        })
        .collect();
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    state.new_chat.clear();
    h.ui.windows.open(WindowId::Actions, 0.0);
    for _ in 0..12 {
        h.frame(&state);
    }
    // A window moved by its title.
    let (x, y) =
        h.ui.windows
            .state(WindowId::Actions)
            .pos
            .expect("the window was drawn");
    let drag = |h: &mut Harness, from: (f32, f32), to: (f32, f32)| {
        h.move_to(from.0, from.1);
        h.press();
        h.frame(&state);
        for step in 1..=4 {
            let t = step as f32 / 4.0;
            h.move_to(from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t);
            h.frame(&state);
        }
        h.release();
        h.frame(&state);
    };
    drag(&mut h, (x + 80.0, y + 10.0), (x + 280.0, y + 110.0));
    // Lines of the log picked out.
    let main = h.ui.hud.log.control("Main").expect("the docked row");
    drag(
        &mut h,
        (main.x + 10.0, main.bottom() + 60.0),
        (main.x + 200.0, main.bottom() + 120.0),
    );
    h.move_to(1500.0, 300.0);
    press_enter(&mut h);
    h.frame(&state);
    h.frame(&state);
    assert!(h.ui.hud.log.typing(), "Enter did not open the chat line");
    assert!(h.ui.text_focus, "the open line does not have the keys");
}

#[test]
fn enter_opens_the_chat_line_after_a_click_in_another_window_lets_a_box_go() {
    let state = in_world();
    let mut h = searching(&state);
    for other in [WindowId::Character, WindowId::Social, WindowId::Map] {
        h.ui.windows.open(other, 0.0);
        for _ in 0..12 {
            h.frame(&state);
        }
        let (x, y) = h.ui.windows.state(other).pos.expect("the window was drawn");
        let search = spell_search(&h);
        let at = (x + 30.0, y + 200.0);
        if search.contains(at.0, at.1) {
            continue;
        }
        h.move_to(at.0, at.1);
        h.press();
        h.frame(&state);
        h.release();
        h.frame(&state);
        assert!(
            !h.ui.windows.has_text_focus(),
            "the search box kept the keyboard after a click in {other:?}"
        );
        h.ui.windows.close(other);
        h.frame(&state);
    }
}

/// The key map is told who has the keyboard from the frame before, so a line still holding it
/// once shut would make the next Enter the text box's and open nothing.
#[test]
fn the_line_gives_the_keyboard_back_on_the_frame_it_is_sent_or_shut() {
    let state = in_world();
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    for shut in [vk::ENTER, vk::ESCAPE] {
        press_enter(&mut h);
        h.frame(&state);
        assert!(h.ui.text_focus, "premise: the open line has the keyboard");
        h.input.chars = vec!['h'];
        h.frame(&state);
        h.input.keys.push(shut);
        h.frame(&state);
        assert!(!h.ui.hud.log.typing());
        assert!(
            !h.ui.text_focus,
            "the line shut by {shut:#x} still holds the keyboard"
        );
    }
}

#[test]
fn a_held_enter_s_repeats_neither_send_nor_open_the_line() {
    use pyreal_input::host::HostEvent;
    use pyreal_input::keys::Key;
    let enter = |pressed| HostEvent::KeyboardInput {
        key: Key::new(vk::ENTER, 0x1C),
        pressed,
        text: None,
    };
    let mut front = pyreal_horizon::runtime::HorizonFrontEnd::new(
        std::sync::Arc::new(pyreal_horizon::art::Art::empty()),
        Default::default(),
        None,
    );
    assert!(front.host_event(&enter(true), 0).forward, "the press");
    for _ in 0..3 {
        assert!(
            !front.host_event(&enter(true), 0).forward,
            "a repeat reaches the key map"
        );
    }
    assert_eq!(
        front.frame_input.keys,
        [vk::ENTER],
        "one Enter for the line"
    );
    front.host_event(&enter(false), 0);
    assert!(front.host_event(&enter(true), 0).forward, "the next press");
    assert_eq!(front.frame_input.keys, [vk::ENTER, vk::ENTER]);
}
