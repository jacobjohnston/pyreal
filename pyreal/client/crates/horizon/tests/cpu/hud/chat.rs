//! The log window's input line is the game's chat entry: it opens on the game's draft, tells the
//! game every edit, sends to the destination the game holds, steps through the destinations the
//! game lets the player use, and takes the game's replies and recalled lines.

use pyreal_client_contract::chat::entry::{EntryAction, EntryUpdate};
use pyreal_client_contract::chat::interface::window::MAIN;
use pyreal_client_contract::chat::mainchat::ChatFocusView;
use pyreal_client_contract::UiRequest;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::input::vk;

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
        name: "Tester".into(),
        chat_focus: focus,
        chat_draft: "half a line".into(),
        ..GameState::default()
    }
}

/// A harness whose chat input is the original game's.
fn classic() -> Harness {
    Harness::new(pyreal_horizon::options::HorizonOptions {
        chat_style: pyreal_horizon::ui::chat::ChatStyle::Classic,
        ..Default::default()
    })
}

fn type_text(h: &mut Harness, text: &str) {
    h.input.chars = text.chars().collect();
}

/// The text of each line sent in `out`.
fn sent(out: &pyreal_horizon::ui::Outcome) -> Vec<String> {
    out.requests
        .iter()
        .filter_map(|r| match r {
            UiRequest::ChatLine { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

/// The last draft `out` told the game.
fn draft(out: &pyreal_horizon::ui::Outcome) -> Option<String> {
    out.requests.iter().rev().find_map(|r| match r {
        UiRequest::ChatEntry {
            text,
            action: EntryAction::Draft,
            ..
        } => Some(text.clone()),
        _ => None,
    })
}

/// In the world with an empty draft, the line opened.
fn opened(state: &mut GameState) -> Harness {
    state.chat_draft.clear();
    let mut h = Harness::new(Default::default());
    h.frame(state);
    open_line(&mut h);
    h.frame(state);
    h
}

fn key(h: &mut Harness, key: usize) {
    h.input.keys.push(key);
}

/// Enter pressed as the key map binds it: the key, and the game's enter-chat action.
fn open_line(h: &mut Harness) {
    h.input.keys.push(vk::ENTER);
    h.input
        .actions
        .push(pyreal_client_contract::actions::chat_entry::BEGIN_CHAT_MODE.0);
}

#[test]
fn enter_opens_the_line_on_the_game_s_draft_and_each_edit_is_told_to_the_game() {
    let state = in_world();
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    open_line(&mut h);
    let opened = h.frame(&state);
    assert!(h.ui.hud.log.typing());
    assert!(
        opened.requests.is_empty(),
        "opening on the draft changes nothing: {:?}",
        opened.requests
    );
    h.input.chars = vec!['!'];
    let typed = h.frame(&state);
    assert_eq!(
        typed.requests,
        [UiRequest::ChatEntry {
            window: MAIN,
            text: "half a line!".into(),
            action: EntryAction::Draft,
        }]
    );
}

#[test]
fn enter_sends_the_line_to_the_main_window_for_the_game_to_route_by_its_destination() {
    let state = in_world();
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    open_line(&mut h);
    h.frame(&state);
    key(&mut h, vk::ENTER);
    let sent = h.frame(&state);
    assert_eq!(
        sent.requests,
        [UiRequest::ChatLine {
            text: "half a line".into(),
            window: MAIN,
        }]
    );
    assert!(!h.ui.hud.log.typing());
}

#[test]
fn tab_asks_for_the_next_destination_and_up_asks_the_game_for_the_line_before() {
    let state = in_world();
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    open_line(&mut h);
    h.frame(&state);
    key(&mut h, vk::TAB);
    key(&mut h, vk::UP);
    let out = h.frame(&state);
    // After All in the game's menu order come Vassals, Fellowship (3), ...
    assert!(out.requests.contains(&UiRequest::SetTalkFocus { focus: 3 }));
    assert!(out.requests.contains(&UiRequest::ChatEntry {
        window: MAIN,
        text: "half a line".into(),
        action: EntryAction::Previous,
    }));
}

#[test]
fn a_reply_the_game_begins_opens_the_line_with_its_text_in_classic() {
    let mut state = in_world();
    let mut h = classic();
    h.frame(&state);
    state.chat_entry = vec![EntryUpdate {
        window: MAIN,
        text: "@tell Borin, ".into(),
        cursor: 13,
        focus: true,
    }];
    h.frame(&state);
    state.chat_entry.clear();
    assert!(h.ui.hud.log.typing());
    key(&mut h, vk::ENTER);
    let sent = h.frame(&state);
    assert_eq!(
        sent.requests,
        [UiRequest::ChatLine {
            text: "@tell Borin, ".into(),
            window: MAIN,
        }]
    );
}

#[test]
fn escape_closes_the_line_and_leaves_the_draft_with_the_game() {
    let state = in_world();
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    open_line(&mut h);
    h.frame(&state);
    key(&mut h, vk::ESCAPE);
    let out = h.frame(&state);
    assert!(!h.ui.hud.log.typing());
    assert!(
        !out.requests
            .iter()
            .any(|r| matches!(r, UiRequest::ChatLine { .. })),
        "nothing is sent"
    );
}

#[test]
fn the_line_s_caret_moves_with_the_arrows_and_typing_goes_in_at_it() {
    let state = in_world();
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    open_line(&mut h);
    h.frame(&state);
    key(&mut h, vk::HOME);
    h.frame(&state);
    h.input.chars = "a ".chars().collect();
    let typed = h.frame(&state);
    assert_eq!(
        typed.requests,
        [UiRequest::ChatEntry {
            window: MAIN,
            text: "a half a line".into(),
            action: EntryAction::Draft,
        }]
    );
}

#[test]
fn a_mac_arrow_key_reaches_the_line_as_a_key_and_types_nothing() {
    use pyreal_input::host::HostEvent;
    use pyreal_input::keys::Key;
    let mut front = pyreal_horizon::runtime::HorizonFrontEnd::new(
        std::sync::Arc::new(pyreal_horizon::art::Art::empty()),
        Default::default(),
        None,
    );
    // macOS sends Left and Right with private-use text, U+F702 and U+F703.
    for (key, text) in [
        (Key::new(0x25, 0xE04B), "\u{F702}"),
        (Key::new(0x27, 0xE04D), "\u{F703}"),
    ] {
        front.host_event(
            &HostEvent::KeyboardInput {
                key,
                pressed: true,
                text: Some(text.into()),
            },
            0,
        );
    }
    assert_eq!(front.frame_input.keys, [vk::LEFT, vk::RIGHT]);
    assert!(front.frame_input.chars.is_empty());
}

#[test]
fn control_a_then_c_copies_the_whole_line_and_control_v_pastes_over_it() {
    let state = in_world();
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    open_line(&mut h);
    h.frame(&state);
    h.input.ctrl = true;
    key(&mut h, 0x41);
    key(&mut h, 0x43);
    h.frame(&state);
    assert_eq!(h.input.copied.take().as_deref(), Some("half a line"));
    h.input.paste = Some("a whole line".into());
    key(&mut h, 0x56);
    let pasted = h.frame(&state);
    assert_eq!(
        pasted.requests,
        [UiRequest::ChatEntry {
            window: MAIN,
            text: "a whole line".into(),
            action: EntryAction::Draft,
        }]
    );
}

#[test]
fn a_drag_over_the_log_selects_its_lines_and_control_c_copies_them() {
    use pyreal_horizon::ui::game::ChatLine;
    let mut state = in_world();
    state.new_chat = vec![
        ChatLine {
            chat_type: 0,
            text: "You say, \"hello\"".into(),
            window: MAIN,
        },
        ChatLine {
            chat_type: 0,
            text: "Cora Vell says, \"well met\"".into(),
            window: MAIN,
        },
    ];
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    state.new_chat.clear();
    let dock = h.ui.hud.log.dock;
    // Pressed above the lines (they sit at the bottom of the log) and dragged below the window.
    h.input.mouse = (dock.x + 20.0, dock.y + 10.0);
    h.input.down[0] = true;
    h.input.pressed[0] = true;
    h.frame(&state);
    h.input.mouse = (dock.x + 20.0, dock.bottom() + 40.0);
    h.frame(&state);
    h.input.down[0] = false;
    h.input.released[0] = true;
    h.frame(&state);
    h.input.ctrl = true;
    key(&mut h, 0x43);
    h.frame(&state);
    assert_eq!(
        h.input.copied.take().as_deref(),
        Some("You say, \"hello\"\nCora Vell says, \"well met\"")
    );
    // While the lines hold a selection, Control-C is the interface's: the game's C key (the
    // character window) never sees it. Without Control, C goes on to the game.
    {
        use pyreal_input::host::HostEvent;
        use pyreal_input::keys::Key;
        let mut front = pyreal_horizon::runtime::HorizonFrontEnd::new(
            std::sync::Arc::new(pyreal_horizon::art::Art::empty()),
            Default::default(),
            None,
        );
        std::mem::swap(&mut front.ui, &mut h.ui);
        let key = |vk, scan, pressed| HostEvent::KeyboardInput {
            key: Key::new(vk, scan),
            pressed,
            text: None,
        };
        assert!(front.host_event(&key(0x43, 0x2E, true), 0).forward);
        front.host_event(&key(0x11, 0x1D, true), 0);
        assert!(!front.host_event(&key(0x43, 0x2E, true), 0).forward);
        std::mem::swap(&mut front.ui, &mut h.ui);
    }
    // A click that is not dragged lets the selection go.
    h.input.ctrl = false;
    h.input.mouse = (dock.x + 20.0, dock.y + 10.0);
    h.input.down[0] = true;
    h.input.pressed[0] = true;
    h.frame(&state);
    h.input.down[0] = false;
    h.frame(&state);
    h.input.ctrl = true;
    key(&mut h, 0x43);
    h.frame(&state);
    assert!(h.input.copied.is_none());
}

/// The interface with the pieces and fonts the client carries, so its text has its widths.
fn with_fonts() -> Harness {
    styled_with_fonts(pyreal_horizon::ui::chat::ChatStyle::Modern)
}

/// [`with_fonts`], its chat input of `style`.
fn styled_with_fonts(style: pyreal_horizon::ui::chat::ChatStyle) -> Harness {
    use std::sync::Arc;
    let art = Arc::new(pyreal_horizon::art::Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    let options = pyreal_horizon::options::HorizonOptions {
        chat_style: style,
        ..Default::default()
    };
    Harness {
        ui: pyreal_horizon::ui::HorizonUi::new(art, options),
        list: Default::default(),
        input: Default::default(),
        screen: (1920.0, 1080.0),
    }
}

#[test]
fn a_web_address_in_a_line_is_a_link_and_a_click_on_it_asks_to_open_it() {
    use pyreal_horizon::ui::game::ChatLine;
    const URL: &str = "https://example.com/a?b=c";
    let mut state = in_world();
    state.new_chat = vec![ChatLine {
        chat_type: 0,
        text: format!(
            r#"<Tell:IIDString:1342177281:Ana>Ana<\Tell> says, "see {URL}." and https://example.org"#
        ),
        window: MAIN,
    }];
    let mut h = with_fonts();
    h.frame(&state);
    state.new_chat.clear();
    let link = h.ui.hud.log.control(URL).expect("the link is drawn");
    assert!(
        h.ui.hud.log.control("https://example.org").is_some(),
        "and the second"
    );
    // A press on the link, let go: the game is asked to open it, and nothing else happens.
    h.input.mouse = (link.x + link.w - 1.0, link.y + link.h / 2.0);
    h.input.down[0] = true;
    h.input.pressed[0] = true;
    let clicked = h.frame(&state);
    h.input.down[0] = false;
    h.input.released[0] = true;
    let released = h.frame(&state);
    assert_eq!(
        clicked.requests,
        [UiRequest::ChatLinkClicked(URL.into())],
        "the whole address, without the full stop"
    );
    assert!(released.requests.is_empty(), "{:?}", released.requests);
    assert!(
        !h.ui.hud.log.has_selection(),
        "a click on a link selects nothing"
    );
    // Beside it, a press is the log's own: it starts a selection and asks nothing.
    h.input.released[0] = false;
    h.input.mouse = (link.x + link.w + 40.0, link.y + link.h / 2.0);
    h.input.down[0] = true;
    h.input.pressed[0] = true;
    let beside = h.frame(&state);
    assert!(
        !beside
            .requests
            .iter()
            .any(|r| matches!(r, UiRequest::ChatLinkClicked(_))),
        "{:?}",
        beside.requests
    );
}

#[test]
fn a_line_with_a_link_copies_as_its_plain_text() {
    use pyreal_horizon::ui::game::ChatLine;
    let mut state = in_world();
    state.new_chat = vec![ChatLine {
        chat_type: 0,
        text: "Cora says, \"https://example.com/x\"".into(),
        window: MAIN,
    }];
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    state.new_chat.clear();
    let dock = h.ui.hud.log.dock;
    h.input.mouse = (dock.x + 20.0, dock.y + 10.0);
    h.input.down[0] = true;
    h.input.pressed[0] = true;
    h.frame(&state);
    h.input.mouse = (dock.x + 20.0, dock.bottom() + 40.0);
    h.frame(&state);
    h.input.down[0] = false;
    h.input.released[0] = true;
    h.frame(&state);
    h.input.ctrl = true;
    key(&mut h, 0x43);
    h.frame(&state);
    assert_eq!(
        h.input.copied.take().as_deref(),
        Some("Cora says, \"https://example.com/x\"")
    );
}

/// A blank line in a message leaves the rows after it at their own characters: a link below it
/// is drawn where it is and a click on it asks to open it.
#[test]
fn a_link_after_a_blank_line_in_a_message_is_still_a_link() {
    use pyreal_horizon::ui::game::ChatLine;
    const URL: &str = "https://example.com/z";
    let mut state = in_world();
    state.new_chat = vec![ChatLine {
        chat_type: 0,
        text: format!("Cora says, \"first\n\nsee {URL} there\""),
        window: MAIN,
    }];
    let mut h = with_fonts();
    h.frame(&state);
    state.new_chat.clear();
    let link = h.ui.hud.log.control(URL).expect("the link is drawn");
    h.input.mouse = (link.x + link.w / 2.0, link.y + link.h / 2.0);
    h.input.down[0] = true;
    h.input.pressed[0] = true;
    let clicked = h.frame(&state);
    assert_eq!(clicked.requests, [UiRequest::ChatLinkClicked(URL.into())]);
}

#[test]
fn tab_in_a_tells_name_asks_the_game_for_a_name_from_the_selection_and_players_nearby() {
    use pyreal_horizon::ui::game::{Blip, BlipKind, Relation, Target};
    use pyreal_primitives::ObjectId;
    let blip = |id, dx: f32, kind, name: &str| Blip {
        id: ObjectId(id),
        dx,
        dy: 0.0,
        kind,
        colour: 0,
        shape: 0,
        name: name.into(),
    };
    let mut state = in_world();
    state.chat_draft = "/t".into();
    state.player_id = Some(ObjectId(0x5000_0001));
    state.target = Some(Target {
        id: ObjectId(0x5000_0002),
        name: "Gale".into(),
        relation: Relation::Player,
        ..Target::default()
    });
    state.targets = vec![
        blip(0x5000_0003, 30.0, BlipKind::Player, "Far"),
        blip(0x8000_0004, 1.0, BlipKind::Creature, "Drudge"),
        blip(0x5000_0005, 5.0, BlipKind::Fellow, "Near"),
        blip(0x5000_0001, 0.0, BlipKind::Player, "Tester"),
    ];
    state.friends = vec![("Online".into(), true), ("Away".into(), false)];
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    open_line(&mut h);
    h.frame(&state);
    h.input.shift = true;
    key(&mut h, vk::TAB);
    let out = h.frame(&state);
    let Some(UiRequest::ChatEntry {
        text,
        action: EntryAction::Complete { names, back },
        ..
    }) = out.requests.first()
    else {
        panic!("{:?}", out.requests);
    };
    assert_eq!(text, "/t");
    assert!(back, "Shift+Tab goes back");
    assert_eq!(names.me.as_deref(), Some("Tester"));
    assert_eq!(names.selected.as_deref(), Some("Gale"));
    assert_eq!(names.nearby, ["Near", "Far"]);
    assert_eq!(names.friends, ["Online"]);
    assert!(
        !out.requests
            .iter()
            .any(|r| matches!(r, UiRequest::SetTalkFocus { .. })),
        "a tell's Tab does not change the channel"
    );
}

#[test]
fn the_typed_line_takes_the_colour_of_the_channel_it_goes_to() {
    use pyreal_horizon::ui::chat::{channel_label, focus_colour};
    let say = ("Say", focus_colour(1));
    assert_eq!(say.1, 0xFFFF_FFFF);
    for (text, label, colour) in [
        ("/t Alba, hi", "Tell", 0xFFFF_80FF),
        ("/r hi", "Tell", 0xFFFF_80FF),
        ("/f ready", "Fellowship", 0xFFAA_AAFF),
        ("/a hello", "Allegiance", 0xFF40_FF40),
        ("/p hi", "Allegiance", 0xFF40_C040),
        ("/cg lfg", "General", 0xFFFF_C0C0),
        ("/e waves", "Emote", 0xFFFF_8040),
        ("@loc", "Command", 0xFFCC_CCCC),
        ("hello", "Say", 0xFFFF_FFFF),
    ] {
        assert_eq!(
            channel_label(text, say),
            (label.to_owned(), colour),
            "{text}"
        );
    }
    assert_eq!(focus_colour(3), 0xFFAA_AAFF, "fellowship");
    assert_eq!(focus_colour(7), 0xFF40_FF40, "allegiance");
    assert_eq!(focus_colour(8), 0xFFFF_C0C0, "general");
}

#[test]
fn a_tell_s_comma_turns_its_name_into_the_chip_and_the_line_keeps_the_message() {
    let mut state = in_world();
    let mut h = opened(&mut state);
    type_text(&mut h, "/t Alba,");
    let out = h.frame(&state);
    assert_eq!(draft(&out).as_deref(), Some("@tell Alba, "));
    type_text(&mut h, "hi there");
    let out = h.frame(&state);
    assert_eq!(draft(&out).as_deref(), Some("@tell Alba, hi there"));
    key(&mut h, vk::ENTER);
    assert_eq!(sent(&h.frame(&state)), ["@tell Alba, hi there"]);
}

#[test]
fn a_tell_stays_after_sending_and_escape_until_another_channel_is_chosen() {
    let mut state = in_world();
    let mut h = opened(&mut state);
    type_text(&mut h, "/t Alba, one");
    h.frame(&state);
    key(&mut h, vk::ENTER);
    assert_eq!(sent(&h.frame(&state)), ["@tell Alba, one"]);
    open_line(&mut h);
    h.frame(&state);
    key(&mut h, vk::ESCAPE);
    h.frame(&state);
    assert!(!h.ui.hud.log.typing());
    open_line(&mut h);
    h.frame(&state);
    type_text(&mut h, "two");
    h.frame(&state);
    key(&mut h, vk::ENTER);
    assert_eq!(sent(&h.frame(&state)), ["@tell Alba, two"]);
    open_line(&mut h);
    h.frame(&state);
    type_text(&mut h, "/f ");
    let out = h.frame(&state);
    assert!(out.requests.contains(&UiRequest::SetTalkFocus { focus: 3 }));
    type_text(&mut h, "three");
    h.frame(&state);
    key(&mut h, vk::ENTER);
    assert_eq!(
        sent(&h.frame(&state)),
        ["three"],
        "the channel's, not a tell"
    );
}

#[test]
fn backspace_on_an_empty_tell_turns_the_chip_back_into_its_text() {
    let mut state = in_world();
    let mut h = opened(&mut state);
    type_text(&mut h, "/t Sir Fenn,");
    h.frame(&state);
    key(&mut h, vk::BACK);
    let out = h.frame(&state);
    assert_eq!(draft(&out).as_deref(), Some("/t Sir Fenn"));
    key(&mut h, vk::BACK);
    let out = h.frame(&state);
    assert_eq!(
        draft(&out).as_deref(),
        Some("/t Sir Fen"),
        "then it is text"
    );
}

#[test]
fn a_reply_command_s_space_names_the_last_teller_and_tab_steps_through_recent_partners() {
    let mut state = in_world();
    state.reply_targets.last_teller = Some("Bex".into());
    state.reply_targets.recent = vec!["Bex".into(), "Alba".into(), "Cato".into()];
    let mut h = opened(&mut state);
    type_text(&mut h, "/r ");
    let out = h.frame(&state);
    assert_eq!(draft(&out).as_deref(), Some("@tell Bex, "));
    key(&mut h, vk::TAB);
    let out = h.frame(&state);
    assert_eq!(draft(&out).as_deref(), Some("@tell Alba, "));
    assert!(
        !out.requests
            .iter()
            .any(|r| matches!(r, UiRequest::SetTalkFocus { .. })),
        "Tab on the chip does not change the channel"
    );
    h.input.shift = true;
    key(&mut h, vk::TAB);
    let out = h.frame(&state);
    h.input.shift = false;
    assert_eq!(
        draft(&out).as_deref(),
        Some("@tell Bex, "),
        "Shift+Tab goes back"
    );
}

#[test]
fn a_reply_the_game_begins_opens_the_chip_and_an_empty_message_sends_nothing() {
    let mut state = in_world();
    let mut h = opened(&mut state);
    state.chat_entry = vec![EntryUpdate {
        window: MAIN,
        text: "@tell Borin, ".into(),
        cursor: 13,
        focus: true,
    }];
    h.frame(&state);
    state.chat_entry.clear();
    key(&mut h, vk::ENTER);
    assert!(sent(&h.frame(&state)).is_empty());
    open_line(&mut h);
    h.frame(&state);
    type_text(&mut h, "hello");
    h.frame(&state);
    key(&mut h, vk::ENTER);
    assert_eq!(sent(&h.frame(&state)), ["@tell Borin, hello"]);
}

#[test]
fn a_command_typed_in_a_tell_is_sent_as_a_command() {
    let mut state = in_world();
    let mut h = opened(&mut state);
    type_text(&mut h, "/t Alba,/loc");
    h.frame(&state);
    key(&mut h, vk::ENTER);
    assert_eq!(sent(&h.frame(&state)), ["/loc"]);
}

#[test]
fn a_tell_sent_with_only_its_name_turns_the_line_to_that_person() {
    let mut state = in_world();
    let mut h = opened(&mut state);
    type_text(&mut h, "/t Alba");
    h.frame(&state);
    key(&mut h, vk::ENTER);
    let out = h.frame(&state);
    assert!(sent(&out).is_empty());
    assert_eq!(draft(&out).as_deref(), Some("@tell Alba, "));
    assert!(h.ui.hud.log.typing(), "the line stays open");
}

#[test]
fn classic_keeps_a_tell_as_its_typed_text() {
    let mut state = in_world();
    state.chat_draft.clear();
    let mut h = classic();
    h.frame(&state);
    open_line(&mut h);
    h.frame(&state);
    type_text(&mut h, "/t Alba,");
    let out = h.frame(&state);
    assert_eq!(draft(&out).as_deref(), Some("/t Alba,"));
    type_text(&mut h, " hi");
    h.frame(&state);
    key(&mut h, vk::ENTER);
    assert_eq!(sent(&h.frame(&state)), ["/t Alba, hi"]);
    open_line(&mut h);
    h.frame(&state);
    type_text(&mut h, "again");
    h.frame(&state);
    key(&mut h, vk::ENTER);
    assert_eq!(sent(&h.frame(&state)), ["again"], "a tell does not stay");
}

/// In the world with an empty draft, with a line of `chat_type` for each of `lines` taken.
fn with_lines(lines: &[(u8, &str)]) -> (Harness, GameState) {
    use pyreal_horizon::ui::game::ChatLine;
    let mut state = in_world();
    state.chat_draft.clear();
    state.chat_windows = pyreal_horizon::ui::chat::WINDOWS
        .iter()
        .map(|id| pyreal_horizon::ui::game::ChatWindow {
            id: *id,
            filter: pyreal_horizon::ui::chat::default_filter(*id),
            title: None,
        })
        .collect();
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    state.new_chat = lines
        .iter()
        .map(|(chat_type, text)| ChatLine {
            chat_type: *chat_type,
            text: (*text).into(),
            window: 0,
        })
        .collect();
    h.frame(&state);
    state.new_chat.clear();
    h.frame(&state);
    (h, state)
}

#[test]
fn a_tell_opens_no_tab_of_its_own_and_the_log_keeps_the_game_s_five() {
    let (h, _) = with_lines(&[(3, "Alba tells you, \"hi\""), (4, "You tell Bex, \"yo\"")]);
    for name in ["Alba", "Bex", "Tells"] {
        assert!(h.ui.hud.log.control(name).is_none(), "no {name} tab");
    }
    for name in ["Main", "Combat", "Allegiance", "Fellowship", "Global"] {
        assert!(h.ui.hud.log.control(name).is_some(), "{name}");
    }
    assert!(
        h.ui.hud.log.control("Close Tab").is_none() && h.ui.hud.log.control("Close Alba").is_none()
    );
}

#[test]
fn a_name_in_a_tell_to_the_player_is_a_link_without_the_game_s_tag() {
    let (h, _) = with_lines(&[(3, "Alba tells you, \"hi\"")]);
    assert!(h.ui.hud.log.control("Name: Alba").is_some());
}

#[test]
fn an_unread_count_stands_in_a_circle_and_each_tab_can_leave_it_off() {
    let (mut h, state) = with_lines(&[(21, "You hit the drudge for 12 points of damage!")]);
    let badge = h.ui.hud.log.control("Unread Combat").expect("the count");
    assert_eq!(badge.w, badge.h, "one figure is a circle: {badge:?}");
    assert!(
        h.ui.hud.log.control("Unread Main").is_none(),
        "the tab shown has none"
    );
    h.ui.options.chat.set_unread(2, false);
    h.frame(&state);
    assert!(h.ui.hud.log.control("Unread Combat").is_none());
}

/// The input line's bar as this frame drew it.
fn input_bar(h: &Harness) -> pyreal_horizon::draw::Rect {
    h.list
        .quads
        .iter()
        .find(|q| q.tex.is_none() && q.colour == 0xE020_1C14)
        .expect("the input bar")
        .dst
}

/// The top and bottom of the letters drawn in the bar between `x0` and `x1`, their dark edges
/// included.
fn letters(h: &Harness, bar: pyreal_horizon::draw::Rect, x0: f32, x1: f32) -> (f32, f32) {
    h.list
        .quads
        .iter()
        .filter(|q| {
            q.tex.is_some()
                && q.dst.x >= x0
                && q.dst.right() <= x1
                && q.dst.y >= bar.y - 4.0
                && q.dst.bottom() <= bar.bottom() + 4.0
        })
        .fold((f32::MAX, f32::MIN), |(t, b), q| {
            (t.min(q.dst.y), b.max(q.dst.bottom()))
        })
}

#[test]
fn the_tell_chip_stands_in_the_middle_of_the_input_bar_with_the_text_on_its_line() {
    let mut state = in_world();
    state.chat_draft.clear();
    let mut h = with_fonts();
    h.frame(&state);
    open_line(&mut h);
    h.frame(&state);
    type_text(&mut h, "/t Alba,");
    h.frame(&state);
    type_text(&mut h, "Tell");
    h.frame(&state);
    let bar = input_bar(&h);
    let chip = h.ui.hud.log.control("Chat Destination").expect("the chip");
    // As much room above it, under the bar's top line, as below it.
    let (above, below) = (chip.y - (bar.y + 1.0), bar.bottom() - chip.bottom());
    assert!(
        (above - below).abs() < 0.5,
        "{above} above the chip, {below} below"
    );
    assert!(above >= 4.0, "the chip has room around it: {above}");
    // Its name and the typed text on one line, their letters in the chip's middle.
    let name = letters(&h, bar, chip.x, chip.right());
    let typed = letters(&h, bar, chip.right(), bar.right());
    assert!((name.0 - typed.0).abs() < 0.5 && (name.1 - typed.1).abs() < 0.5);
    let middle = (typed.0 + typed.1) / 2.0;
    assert!(
        (middle - (chip.y + chip.h / 2.0)).abs() < 1.5,
        "the letters' middle {middle} against the chip's {}",
        chip.y + chip.h / 2.0
    );
}

#[test]
fn classic_s_line_is_in_the_middle_of_the_input_bar() {
    let mut state = in_world();
    state.chat_draft.clear();
    let mut h = styled_with_fonts(pyreal_horizon::ui::chat::ChatStyle::Classic);
    h.frame(&state);
    open_line(&mut h);
    h.frame(&state);
    type_text(&mut h, "Tell");
    h.frame(&state);
    let bar = input_bar(&h);
    let label = h.ui.hud.log.control("Chat Destination").expect("the label");
    let name = letters(&h, bar, label.x, label.right());
    let typed = letters(&h, bar, label.right(), bar.right());
    assert!(
        (name.0 - typed.0).abs() < 1.0,
        "the label and the text share a line"
    );
    let (above, below) = (typed.0 - (bar.y + 1.0), bar.bottom() - typed.1);
    assert!(
        above.min(below) >= 5.0,
        "room around the line: {above} above, {below} below"
    );
    let middle = (typed.0 + typed.1) / 2.0;
    let inside = bar.y + 1.0 + (bar.h - 1.0) / 2.0;
    assert!(
        (middle - inside).abs() < 1.5,
        "the letters' middle {middle} against the bar's {inside}"
    );
}

#[test]
fn the_input_bar_shows_while_the_line_is_closed_and_a_click_on_it_opens_the_line() {
    let state = in_world();
    let mut h = with_fonts();
    h.frame(&state);
    h.frame(&state);
    assert!(!h.ui.hud.log.typing());
    let bar = input_bar(&h);
    let line = h.ui.hud.log.control("Chat Line").expect("the closed line");
    let label =
        h.ui.hud
            .log
            .control("Chat Destination")
            .expect("its destination");
    // The game's draft shows in it, after where it goes.
    let draft = letters(&h, bar, label.right(), bar.right());
    assert!(draft.0 < draft.1, "the draft is drawn");
    // The window stands the same, open or closed.
    let corner = h.ui.hud.log.control("Resize 1").unwrap();
    h.input.mouse = (line.right() - 20.0, line.y + line.h / 2.0);
    h.input.pressed[0] = true;
    h.frame(&state);
    h.input.mouse = (5.0, 5.0);
    h.frame(&state);
    assert!(h.ui.hud.log.typing(), "the click opened the line");
    assert_eq!(h.ui.hud.log.control("Resize 1"), Some(corner));
    type_text(&mut h, " more");
    h.frame(&state);
    key(&mut h, vk::ENTER);
    assert_eq!(sent(&h.frame(&state)), ["half a line more"]);
}

#[test]
fn a_click_on_the_closed_line_s_destination_opens_its_list() {
    let state = in_world();
    let mut h = with_fonts();
    h.frame(&state);
    h.frame(&state);
    let label =
        h.ui.hud
            .log
            .control("Chat Destination")
            .expect("its destination");
    h.input.mouse = (label.x + label.w / 2.0, label.y + label.h / 2.0);
    h.input.pressed[0] = true;
    h.frame(&state);
    assert!(h.ui.hud.log.wants_escape(), "the list is open");
    assert!(!h.ui.hud.log.typing(), "the line stays closed");
}

#[test]
fn a_closed_tell_shows_its_person_in_the_chip_and_its_message() {
    let mut state = in_world();
    state.chat_draft.clear();
    let mut h = with_fonts();
    h.frame(&state);
    open_line(&mut h);
    h.frame(&state);
    type_text(&mut h, "/t Alba,");
    h.frame(&state);
    key(&mut h, vk::ESCAPE);
    h.frame(&state);
    state.chat_draft = "@tell Alba, see you".into();
    h.frame(&state);
    assert!(!h.ui.hud.log.typing());
    let chip = h.ui.hud.log.control("Chat Destination").expect("the chip");
    assert!(chip.w > 40.0, "the chip names Alba: {chip:?}");
    let line = h.ui.hud.log.control("Chat Line").unwrap();
    h.input.mouse = (line.right() - 20.0, line.y + line.h / 2.0);
    h.input.pressed[0] = true;
    h.frame(&state);
    type_text(&mut h, " soon");
    h.frame(&state);
    key(&mut h, vk::ENTER);
    assert_eq!(sent(&h.frame(&state)), ["@tell Alba, see you soon"]);
}

/// The character's options the frame asked to turn on.
fn turned_on(out: &pyreal_horizon::ui::Outcome) -> Vec<pyreal_client_contract::view::PlayerOption> {
    out.requests
        .iter()
        .filter_map(|r| match r {
            UiRequest::SetPlayerOption(o, true) => Some(*o),
            _ => None,
        })
        .collect()
}

#[test]
fn every_channel_stays_subscribed_all_session_and_one_that_goes_off_is_asked_back_on() {
    use pyreal_client_contract::view::PlayerOption as O;
    let all_on = || {
        pyreal_horizon::ui::chat::LISTENING
            .iter()
            .map(|o| (*o, true))
            .collect::<Vec<_>>()
    };
    let mut state = in_world();
    state.options = vec![(O::HearGeneralChat, true)];
    let mut h = Harness::new(Default::default());
    assert!(
        turned_on(&h.frame(&state)).is_empty(),
        "nothing is asked before the world sends the character's options"
    );
    state.options_known = true;
    let asked = turned_on(&h.frame(&state));
    for o in [
        O::HearAllegianceChat,
        O::HearTradeChat,
        O::HearLFGChat,
        O::HearRoleplayChat,
        O::HearSocietyChat,
        O::HearPKDeaths,
        O::DisplayAllegianceLogonNotifications,
    ] {
        assert!(asked.contains(&o), "{o:?} is asked for");
    }
    assert!(!asked.contains(&O::HearGeneralChat), "one it hears is left");
    assert!(
        turned_on(&h.frame(&state)).is_empty(),
        "not asked again while the first ask is on its way"
    );
    // Every one on: nothing to ask. Then General goes off mid-session (a /leave the game ran,
    // another client on the account): it is asked back on at once.
    state.options = all_on();
    assert!(turned_on(&h.frame(&state)).is_empty());
    state.options.retain(|(o, _)| *o != O::HearGeneralChat);
    assert_eq!(turned_on(&h.frame(&state)), [O::HearGeneralChat]);
    // Still off a while later, it is asked again.
    for _ in 0..200 {
        assert!(turned_on(&h.frame(&state)).is_empty());
    }
    let mut again = Vec::new();
    for _ in 0..200 {
        again.extend(turned_on(&h.frame(&state)));
    }
    assert_eq!(again, [O::HearGeneralChat]);
    // A world on the 1999 protocol has none of them.
    let mut state = in_world();
    state.wire_1999 = true;
    state.options_known = true;
    let mut h = Harness::new(Default::default());
    assert!(turned_on(&h.frame(&state)).is_empty());
}

#[test]
fn a_plugin_that_hides_the_chat_leaves_every_channel_listened_to() {
    use pyreal_client_contract::view::PlayerOption as O;
    let mut state = in_world();
    state.options_known = true;
    let mut h = Harness::new(Default::default());
    h.ui.hud.retail_hidden.insert("chat");
    let asked = turned_on(&h.frame(&state));
    assert!(asked.contains(&O::HearGeneralChat), "{asked:?}");
    assert!(asked.contains(&O::HearTradeChat), "{asked:?}");
}

/// The input line opened, `text` typed and sent with Enter; what the frame that sent it asked.
fn say(h: &mut Harness, state: &GameState, text: &str) -> pyreal_horizon::ui::Outcome {
    open_line(h);
    h.frame(state);
    type_text(h, text);
    h.frame(state);
    key(h, vk::ENTER);
    h.frame(state)
}

/// What `out` put in the chat itself.
fn shown(out: &pyreal_horizon::ui::Outcome) -> Vec<String> {
    out.requests
        .iter()
        .filter_map(|r| match r {
            UiRequest::DisplayChatText { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn ra_mobwhere_is_answered_here_from_the_journals_spawns_and_sent_nowhere() {
    let mut state = in_world();
    state.chat_draft.clear();
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    let out = say(&mut h, &state, "/ra mobwhere Drudge Prowler");
    assert!(sent(&out).is_empty(), "nothing reaches the world");
    assert_eq!(shown(&out), ["No places are noted for Drudge Prowler yet."]);
}

#[test]
fn ra_ginv_and_ra_translate_are_answered_here_and_sent_nowhere() {
    let mut state = in_world();
    state.chat_draft.clear();
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    let out = say(&mut h, &state, "/ra ginv gold ring");
    assert!(sent(&out).is_empty(), "nothing reaches the world");
    assert_eq!(shown(&out), ["Searching Global Inventory for gold ring."]);
    assert_eq!(h.ui.windows.global_inventory.search, "gold ring");
    let out = say(&mut h, &state, "/ra translate send fr");
    assert!(sent(&out).is_empty());
    assert_eq!(shown(&out).len(), 1);
    assert!(shown(&out)[0].contains("Send: fr"), "{:?}", shown(&out));
}

#[test]
fn a_typed_line_goes_to_chat_translate_only_while_it_translates_what_is_typed() {
    let mut state = in_world();
    state.chat_draft.clear();
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    let out = say(&mut h, &state, "/f hello");
    assert_eq!(sent(&out).len(), 1, "said at once while it is off");
    // The game took the fellowship as the talk focus.
    state.chat_focus.focus = 3;
    let t = &mut h.ui.windows.translate;
    t.settings.enabled = true;
    t.settings.outbound = true;
    t.settings.key = "k".into();
    t.settings.send |= pyreal_horizon::ui::panels::translate::channels::Channel::Fellowship.bit();
    h.ui.options.rynthsuite = false;
    h.ui.windows.rynthsuite = false;
    h.frame(&state);
    let out = say(&mut h, &state, "/f hello");
    assert_eq!(sent(&out).len(), 1, "said at once while RynthSuite is off");
    h.ui.options.rynthsuite = true;
    h.ui.windows.rynthsuite = true;
    h.frame(&state);
    let out = say(&mut h, &state, "/f hello");
    assert!(sent(&out).is_empty(), "held for its translation");
    // Chat Translate takes it up at the next frame's start.
    h.frame(&state);
    assert_eq!(h.ui.windows.translate.engine.outbox.len(), 1);
}

#[test]
fn ra_xp_is_answered_here_from_the_experience_trackers_session_and_sent_nowhere() {
    let mut state = in_world();
    state.chat_draft.clear();
    state.level = 10;
    state.total_xp = 50_000;
    state.level_totals = (0..20_u64).map(|l| l * 10_000).collect::<Vec<_>>().into();
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    let out = say(&mut h, &state, "/ra xp");
    assert!(sent(&out).is_empty(), "nothing reaches the world");
    let said = shown(&out);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(
        said[0].starts_with("You earned 0 XP in 00:00:")
            && said[0].ends_with("XP needed for level 11: 60,000."),
        "{said:?}"
    );
    let out = say(&mut h, &state, "/ub xp 15");
    assert!(shown(&out)[0].ends_with("XP needed for level 15: 100,000."));
    let out = say(&mut h, &state, "/ra xp soon");
    assert_eq!(
        shown(&out),
        ["Enter /ra xp followed by a level from 2 to 2000. Omit the level to use the next level."]
    );
}

#[test]
fn leave_and_join_hide_and_show_a_channel_here_and_send_nothing_to_the_world() {
    use pyreal_horizon::ui::channels::Channel;
    use pyreal_horizon::ui::game::ChatLine;
    let mut state = in_world();
    state.chat_draft.clear();
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    let out = say(&mut h, &state, "/leave general");
    assert!(sent(&out).is_empty(), "no unsubscribe reaches the world");
    assert_eq!(
        shown(&out),
        ["You have left the General channel. Its lines are hidden until you type /join General."]
    );
    assert!(out
        .settings
        .contains(&("chat-left".to_owned(), "General".to_owned())));
    assert!(h.ui.hud.log.left.contains(&Channel::General));
    // Its lines are hidden in every tab; others show.
    state.new_chat = vec![
        ChatLine {
            chat_type: 27,
            text: "[General] Borin says, \"wts keys\"".into(),
            window: 0,
        },
        ChatLine {
            chat_type: 28,
            text: "[Trade] Alba says, \"wtb keys\"".into(),
            window: 0,
        },
    ];
    h.frame(&state);
    state.new_chat.clear();
    assert_eq!(copy_all(&mut h, &state), "[Trade] Alba says, \"wtb keys\"");
    // Talk on it is refused, in the original game's words.
    state.chat_focus.focus = Channel::General.focus();
    let out = say(&mut h, &state, "anyone?");
    assert!(sent(&out).is_empty());
    assert_eq!(
        shown(&out),
        ["You are not listening to the General channel!"]
    );
    // Joining shows it again, the lines already kept too.
    let out = say(&mut h, &state, "/join General");
    assert!(sent(&out).is_empty());
    assert_eq!(shown(&out), ["You have entered the General channel."]);
    assert!(h.ui.hud.log.left.is_empty());
    h.frame(&state);
    assert!(copy_all(&mut h, &state).starts_with("[General] Borin"));
    let out = say(&mut h, &state, "anyone?");
    assert_eq!(sent(&out), ["anyone?"]);
    // The allegiance's own words for it do the same.
    let out = say(&mut h, &state, "/allegiance chat off");
    assert!(sent(&out).is_empty());
    assert!(h.ui.hud.log.left.contains(&Channel::Allegiance));
}

/// Every line the docked window shows, copied by a drag over them all and Control-C.
fn copy_all(h: &mut Harness, state: &GameState) -> String {
    let dock = h.ui.hud.log.dock;
    h.input.mouse = (dock.x + 20.0, dock.y + 10.0);
    h.input.down[0] = true;
    h.input.pressed[0] = true;
    h.frame(state);
    h.input.mouse = (dock.x + 20.0, dock.bottom() + 40.0);
    h.frame(state);
    h.input.down[0] = false;
    h.input.released[0] = true;
    h.frame(state);
    h.input.ctrl = true;
    key(h, 0x43);
    h.frame(state);
    h.input.ctrl = false;
    h.input.copied.take().unwrap_or_default()
}

/// In the world at 14:05:32 local time, with `options`, a say line and a fellow's line taken.
fn at_five_past_two(options: pyreal_horizon::options::HorizonOptions) -> (Harness, GameState) {
    use pyreal_horizon::ui::game::ChatLine;
    let mut state = in_world();
    state.wall = 20_781 * 86_400 + 14 * 3600 + 5 * 60 + 32 - 3600;
    state.utc_offset = 3600;
    let mut h = Harness::new(options);
    h.frame(&state);
    state.new_chat = vec![
        ChatLine {
            chat_type: 2,
            text: "Borin says, \"Anyone up for drudges?\"".into(),
            window: 0,
        },
        ChatLine {
            chat_type: 19,
            text: "[Fellowship] Mira says, \"tester, need a heal?\"".into(),
            window: 0,
        },
    ];
    h.frame(&state);
    state.new_chat.clear();
    h.frame(&state);
    (h, state)
}

#[test]
fn timestamps_stand_before_each_line_as_chosen_and_never_the_game_s_own() {
    use pyreal_horizon::chat_settings::Timestamps;
    let (mut h, state) = at_five_past_two(Default::default());
    assert_eq!(
        copy_all(&mut h, &state),
        "Borin says, \"Anyone up for drudges?\"\n[Fellowship] Mira says, \"tester, need a heal?\""
    );
    let mut options = pyreal_horizon::options::HorizonOptions::default();
    options.chat_look.timestamps = Timestamps::Minutes;
    let (mut h, state) = at_five_past_two(options.clone());
    assert!(copy_all(&mut h, &state).starts_with("14:05 Borin says"));
    options.chat_look.timestamps = Timestamps::TwelveHour;
    let (mut h, state) = at_five_past_two(options);
    assert!(copy_all(&mut h, &state).starts_with("2:05 PM Borin says"));
    // The game's own stamp is left off the line.
    let line = pyreal_horizon::ui::game::ChatLine::from_message(
        pyreal_client_contract::chat::interface::ChatMessage {
            feedback: Default::default(),
            ty: 2,
            body: "hi".into(),
            prefix: Some("14:05:32 ".into()),
            window: 0,
            spell_words: false,
        },
    );
    assert_eq!(line.text, "hi");
}

#[test]
fn a_line_that_mentions_the_player_lights_its_tab_s_count_and_one_they_send_does_not() {
    let (h, _) = at_five_past_two(Default::default());
    let badge = h.ui.hud.log.control("Unread Fellowship").expect("a count");
    let gold = pyreal_horizon::chat_settings::Highlight::Gold.argb();
    assert!(
        h.list
            .quads
            .iter()
            .any(|q| q.colour == gold && (q.dst.x - badge.x).abs() < 1.0),
        "the count is in the highlight colour"
    );
    // A band behind the line in the docked window, where Main shows fellowship.
    let band = pyreal_horizon::draw::with_alpha(gold, 0.2);
    assert!(h.list.quads.iter().any(|q| q.colour == band));
    // Turned off, nothing is lit.
    let mut options = pyreal_horizon::options::HorizonOptions::default();
    options.chat_look.highlight_name = false;
    let (h, _) = at_five_past_two(options);
    assert!(!h.list.quads.iter().any(|q| q.colour == band));
}

#[test]
fn a_larger_text_size_makes_the_log_s_lines_taller() {
    let mut h = with_fonts();
    let mut state = in_world();
    state.new_chat = vec![pyreal_horizon::ui::game::ChatLine {
        chat_type: 2,
        text: "Borin says, \"hello\"".into(),
        window: 0,
    }];
    h.frame(&state);
    state.new_chat.clear();
    h.frame(&state);
    let small = h.list.quads.len();
    h.ui.options.chat_look.text_size = 20.0;
    h.frame(&state);
    let big = h.list.quads.len();
    // The same glyphs, larger: drawn over a taller stretch at the foot of the lines.
    let height = |h: &Harness| {
        let dock = h.ui.hud.log.dock;
        h.list
            .quads
            .iter()
            .filter(|q| {
                q.tex.is_some() && dock.contains(q.dst.x, q.dst.y) && q.dst.x < dock.x + 60.0
            })
            .map(|q| q.dst.h)
            .fold(0.0_f32, f32::max)
    };
    assert!(small > 0 && big > 0);
    let tall = height(&h);
    h.ui.options.chat_look.text_size = 12.0;
    h.frame(&state);
    assert!(tall > height(&h), "{tall} against {}", height(&h));
}

#[test]
fn the_chat_is_saved_a_file_a_day_hidden_lines_too_and_bad_language_follows_the_setting() {
    let dir = std::env::temp_dir().join(format!("pyreal-chat-log-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut options = pyreal_horizon::options::HorizonOptions::default();
    options.chat_look.save_log = true;
    options.chat_look.hide_bad_language = true;
    let mut h = Harness::new(options);
    h.ui.hud.log.settings_dir = Some(dir.clone());
    let mut state = in_world();
    state.world = Some("Leafcull".into());
    state.wall = 20_781 * 86_400 + 600;
    state.options_known = true;
    let out = h.frame(&state);
    assert!(out.requests.contains(&UiRequest::SetLanguageFilter(true)));
    state.new_chat = vec![pyreal_horizon::ui::game::ChatLine {
        chat_type: 2,
        text: "<Tell:IIDString:1:Borin>Borin<\\Tell> says, \"hello\"".into(),
        window: 0,
    }];
    let out = h.frame(&state);
    assert!(
        !out.requests.contains(&UiRequest::SetLanguageFilter(true)),
        "told once"
    );
    let file = dir.join("logs/chat/Leafcull/Tester/2026-11-24.txt");
    let text = std::fs::read_to_string(&file).expect("the day's file");
    assert_eq!(text, "[00:10:00] Borin says, \"hello\"\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_world_that_turns_the_chat_settings_off_reads_as_before_them() {
    let mut options = pyreal_horizon::options::HorizonOptions::default();
    options.chat_look.timestamps = pyreal_horizon::chat_settings::Timestamps::Minutes;
    let mut h = Harness::new(options);
    let mut state = in_world();
    let mut policy = pyreal_plugin_api::WorldPolicy::unpublished();
    policy.features.insert(
        "chat_settings".to_owned(),
        pyreal_plugin_api::FeatureRule::Deny,
    );
    state.world_policy = std::sync::Arc::new(policy);
    state.wall = 20_781 * 86_400;
    h.frame(&state);
    state.new_chat = vec![pyreal_horizon::ui::game::ChatLine {
        chat_type: 2,
        text: "Borin says, \"hello\"".into(),
        window: 0,
    }];
    h.frame(&state);
    state.new_chat.clear();
    assert_eq!(copy_all(&mut h, &state), "Borin says, \"hello\"");
}

/// In the world with `options` and `target` selected, a frame of combat and a say line taken.
fn fighting(
    options: pyreal_horizon::options::HorizonOptions,
    target: Option<&str>,
    lines: &[&str],
) -> (Harness, GameState) {
    use pyreal_horizon::ui::game::{ChatLine, Target};
    let mut state = in_world();
    state.chat_draft.clear();
    state.target = target.map(|name| Target {
        name: name.into(),
        ..Target::default()
    });
    let mut h = Harness::new(options);
    h.frame(&state);
    state.new_chat = lines
        .iter()
        .map(|text| ChatLine {
            chat_type: 0,
            text: (*text).into(),
            window: 0,
        })
        .chain([ChatLine {
            chat_type: 2,
            text: "Borin says, \"hello\"".into(),
            window: 0,
        }])
        .collect();
    h.frame(&state);
    state.new_chat.clear();
    h.frame(&state);
    (h, state)
}

/// The text of each line the log draws a rule under.
fn ruled(h: &Harness) -> Vec<String> {
    h.ui.hud.log.ruled_lines().map(|l| l.text.clone()).collect()
}

#[test]
fn a_line_is_drawn_after_the_selected_target_s_death_and_after_no_other() {
    use pyreal_horizon::ui::chat::TARGET_DEATH_RULE;
    let combat = [
        "Kael has been slain by a Drudge Prowler.",
        "You killed Mosswart!",
        "You split Drudge Prowler apart!",
    ];
    let mut options = pyreal_horizon::options::HorizonOptions::default();
    let (h, _) = fighting(options.clone(), Some("Drudge Prowler"), &combat);
    assert!(ruled(&h).is_empty(), "off until the player turns it on");
    assert!(h.ui.hud.log.control(TARGET_DEATH_RULE).is_none());
    options.chat_look.target_death_line = true;
    let (mut h, state) = fighting(options.clone(), Some("Drudge Prowler"), &combat);
    assert_eq!(ruled(&h), ["You split Drudge Prowler apart!"]);
    // The kill lines show with combat, so the rule is drawn there and not left in Main.
    assert!(h.ui.hud.log.control(TARGET_DEATH_RULE).is_none());
    assert_eq!(
        copy_all(&mut h, &state),
        "Kael has been slain by a Drudge Prowler.\nBorin says, \"hello\""
    );
    click_chat_control(&mut h, &state, "Combat");
    h.frame(&state);
    assert!(h.ui.hud.log.control(TARGET_DEATH_RULE).is_some());
    // The rule is not a line: copying the log gives the lines alone.
    assert_eq!(
        copy_all(&mut h, &state),
        "You killed Mosswart!\nYou split Drudge Prowler apart!"
    );
    // A kill with nothing selected is the player's fight too.
    let (h, _) = fighting(options.clone(), None, &["You killed Mosswart!"]);
    assert_eq!(ruled(&h), ["You killed Mosswart!"]);
    // Selected or not, another's death is never the player's kill.
    let (h, _) = fighting(options.clone(), None, &combat[..1]);
    assert!(ruled(&h).is_empty());
    // A target cleared as its kill line came still counts, and only it.
    let (mut h, mut state) = fighting(options, Some("Mosswart"), &[]);
    state.target = None;
    state.new_chat = [
        "You killed Drudge Prowler!",
        "You beat the Mosswart to a lifeless pulp!",
    ]
    .map(|text| pyreal_horizon::ui::game::ChatLine {
        chat_type: 0,
        text: text.into(),
        window: 0,
    })
    .to_vec();
    h.frame(&state);
    state.new_chat.clear();
    h.frame(&state);
    assert_eq!(ruled(&h), ["You beat the Mosswart to a lifeless pulp!"]);
}

/// The lines of the game's deaths, and others it sends as the same chat type, as they arrive.
const DEATHS: [&str; 7] = [
    "You split Drudge Prowler apart!",
    "Drudge Prowler splits Kael apart!",
    "Kael was killed by Drudge Prowler!",
    "Drudge Prowler splits you apart!",
    "You died!",
    "Borin is logged in.",
    "Kael died!",
];

/// The lines the tab captioned `tab` shows, as copying them all gives them.
fn tab_lines(h: &mut Harness, state: &GameState, tab: &str) -> String {
    click_chat_control(h, state, tab);
    h.frame(state);
    copy_all(h, state)
}

#[test]
fn kill_and_death_lines_show_in_the_combat_tab_and_not_in_main_by_default() {
    let lines: Vec<(u8, &str)> = DEATHS.iter().map(|t| (0, *t)).collect();
    let (mut h, state) = with_lines(&lines);
    // The player's own death and the game's other messages stay in Main.
    assert_eq!(
        tab_lines(&mut h, &state, "Main"),
        "Drudge Prowler splits you apart!\nYou died!\nBorin is logged in."
    );
    assert_eq!(
        tab_lines(&mut h, &state, "Combat"),
        "You split Drudge Prowler apart!\nDrudge Prowler splits Kael apart!\n\
         Kael was killed by Drudge Prowler!\nKael died!"
    );
}

#[test]
fn a_main_window_the_player_gave_combat_keeps_the_kill_and_death_lines() {
    use pyreal_client_contract::options::sheet::MAIN_WINDOW_DEFAULT_FILTER;
    use pyreal_horizon::ui::game::ChatLine;
    let mut state = in_world();
    state.chat_draft.clear();
    // Main as the player set it: the game's starting filter, combat among it, less experience.
    state.chat_filters = vec![(MAIN, MAIN_WINDOW_DEFAULT_FILTER & !(1 << 13))];
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    state.new_chat = DEATHS[..3]
        .iter()
        .map(|text| ChatLine {
            chat_type: 0,
            text: (*text).into(),
            window: 0,
        })
        .collect();
    h.frame(&state);
    state.new_chat.clear();
    h.frame(&state);
    assert_eq!(
        tab_lines(&mut h, &state, "Main"),
        "You split Drudge Prowler apart!\nDrudge Prowler splits Kael apart!\n\
         Kael was killed by Drudge Prowler!"
    );
}

/// In the world with `options`, a salvage line and a say line taken.
fn salvaging(options: pyreal_horizon::options::HorizonOptions) -> (Harness, GameState) {
    use pyreal_horizon::ui::game::ChatLine;
    let mut state = in_world();
    state.chat_draft.clear();
    let mut h = Harness::new(options);
    h.frame(&state);
    state.new_chat = vec![
        ChatLine {
            chat_type: 0,
            text: "You obtain 12 granite (workmanship 7.00) using your knowledge of Salvaging."
                .into(),
            window: 0,
        },
        ChatLine {
            chat_type: 2,
            text: "Borin says, \"hello\"".into(),
            window: 0,
        },
    ];
    h.frame(&state);
    state.new_chat.clear();
    h.frame(&state);
    (h, state)
}

/// A rule moving lines that start with `You obtain` to tab `tab`.
fn salvage_rule(tab: u32) -> pyreal_horizon::chat_rules::Rule {
    use pyreal_horizon::chat_rules::{Find, Rule, Then};
    Rule {
        find: Find::StartsWith,
        text: "You obtain".into(),
        then: Then::MoveTo,
        tab: Some(tab),
        ..Rule::new(0)
    }
}

#[test]
fn a_rule_moves_lines_to_its_tab_and_out_of_the_tabs_their_channels_would_put_them_in() {
    let (mut h, state) = salvaging(Default::default());
    assert!(copy_all(&mut h, &state).starts_with("You obtain 12 granite"));
    // A rule added later sorts the lines the log already keeps.
    h.ui.options.chat_rules.add(salvage_rule(3));
    h.frame(&state);
    assert_eq!(copy_all(&mut h, &state), "Borin says, \"hello\"");
    assert!(h.ui.hud.log.control("Unread Allegiance").is_some());
    let tab = h.ui.hud.log.control("Allegiance").unwrap();
    h.input.mouse = (tab.x + tab.w / 2.0, tab.y + tab.h / 2.0);
    h.input.pressed[0] = true;
    h.input.down[0] = true;
    h.frame(&state);
    h.input.down[0] = false;
    h.input.released[0] = true;
    h.frame(&state);
    assert_eq!(h.ui.hud.log.shown_tab(), 3);
    assert!(copy_all(&mut h, &state).starts_with("You obtain 12 granite"));
    assert_eq!(h.ui.hud.log.rule_counts.get(&1), Some(&1));
}

#[test]
fn a_world_that_turns_chat_rules_off_shows_lines_by_their_channels() {
    let mut options = pyreal_horizon::options::HorizonOptions::default();
    options.chat_rules.add(salvage_rule(3));
    let mut state = in_world();
    let mut policy = pyreal_plugin_api::WorldPolicy::unpublished();
    policy.features.insert(
        "chat_rules".to_owned(),
        pyreal_plugin_api::FeatureRule::Deny,
    );
    state.world_policy = std::sync::Arc::new(policy);
    let mut h = Harness::new(options);
    h.frame(&state);
    state.new_chat = vec![pyreal_horizon::ui::game::ChatLine {
        chat_type: 0,
        text: "You obtain 3 iron.".into(),
        window: 0,
    }];
    h.frame(&state);
    state.new_chat.clear();
    assert_eq!(copy_all(&mut h, &state), "You obtain 3 iron.");
    // Its line menu offers no rule.
    let dock = h.ui.hud.log.dock;
    h.input.mouse = (dock.right() - 30.0, dock.bottom() - 60.0);
    h.input.pressed[1] = true;
    h.frame(&state);
    h.input.pressed[1] = false;
    h.frame(&state);
    assert!(h.ui.hud.log.control("Copy Line").is_some());
    assert!(h.ui.hud.log.control("Hide Them").is_none());
}

#[test]
fn a_right_click_on_a_line_makes_a_rule_for_lines_like_it() {
    let (mut h, state) = salvaging(Default::default());
    // The salvage line, the first of the two at the foot of the lines.
    let dock = h.ui.hud.log.dock;
    let lh = 17.0;
    let mut opened = false;
    for dy in [40.0, 50.0, 60.0, 70.0, 80.0] {
        h.input.mouse = (dock.right() - 30.0, dock.bottom() - dy - lh);
        h.input.pressed[1] = true;
        h.frame(&state);
        h.input.pressed[1] = false;
        h.input.released[1] = true;
        h.frame(&state);
        h.input.released[1] = false;
        if h.ui.hud.log.control("Copy Line").is_some() {
            opened = true;
            break;
        }
    }
    assert!(opened, "the line's menu opened");
    let r = h.ui.hud.log.control("Hide Them").expect("Hide Them");
    h.input.mouse = (r.x + 10.0, r.y + r.h / 2.0);
    h.input.pressed[0] = true;
    h.input.down[0] = true;
    let mut out = h.frame(&state);
    h.input.down[0] = false;
    h.input.released[0] = true;
    out.settings.extend(h.frame(&state).settings);
    assert!(out
        .settings
        .contains(&("chat-rule-order".to_owned(), "1".to_owned())));
    assert!(out
        .settings
        .contains(&("chat-rule-1-then".to_owned(), "hide".to_owned())));
    h.frame(&state);
    assert_eq!(h.ui.hud.log.rules.rules.len(), 1);
    let left = copy_all(&mut h, &state);
    assert_eq!(
        left.lines().count(),
        1,
        "one of the two lines is hidden: {left:?}"
    );
}

/// The Journal's Ask the World answered with `answer`, the frames after it for the answer to
/// settle; the lines the log kept.
fn ask_the_world(state: &mut GameState, answer: &[(u8, &str)]) -> (Harness, String) {
    use pyreal_horizon::ui::game::ChatLine;
    let mut h = Harness::new(Default::default());
    h.frame(state);
    h.ui.windows.ask_quests = true;
    let out = h.frame(state);
    assert!(out.requests.contains(&UiRequest::ChatLine {
        text: "/myquests".into(),
        window: MAIN,
    }));
    assert!(h.ui.windows.asking_quests);
    state.new_chat = answer
        .iter()
        .map(|(ty, text)| ChatLine {
            chat_type: *ty,
            text: (*text).into(),
            window: 0,
        })
        .collect();
    h.frame(state);
    state.new_chat.clear();
    for _ in 0..80 {
        h.frame(state);
    }
    let kept = copy_all(&mut h, state);
    (h, kept)
}

#[test]
fn ask_the_world_takes_the_quests_quietly_and_the_journal_lists_their_timers() {
    let mut state = in_world();
    state.wall = 1_764_000_000;
    state.clock = 5_000.0;
    let (h, kept) = ask_the_world(
        &mut state,
        &[
            (2, "Borin says, \"hello\""),
            (
                0,
                "stipendtimer_0812 - 4 solves (1763990000)\"Stipend\" -1 604800",
            ),
            (0, "pathwardenfound - 1 solves (1763000000)\"\" 1 0"),
        ],
    );
    assert_eq!(
        kept, "Borin says, \"hello\"",
        "only the answer stayed out of the chat"
    );
    assert!(!h.ui.windows.asking_quests);
    let quests = &h.ui.windows.asked_quests;
    assert_eq!(quests.len(), 2);
    assert_eq!(quests[0].title, "Stipend");
    assert_eq!(quests[0].ready_at, Some(5_000.0 - 10_000.0 + 604_800.0));
    let rows = pyreal_horizon::ui::panels::timer_rows_with(&state, quests);
    assert_eq!(rows.len(), 1, "the one with a timer");
    assert!(h
        .ui
        .windows
        .asked_note
        .as_deref()
        .is_some_and(|n| n.contains("Nothing was added to your chat")));
}

#[test]
fn a_world_that_keeps_quiet_replies_off_shows_the_answer_and_one_that_refuses_says_so() {
    let mut state = in_world();
    let mut policy = pyreal_plugin_api::WorldPolicy::unpublished();
    policy.features.insert(
        "quiet_replies".to_owned(),
        pyreal_plugin_api::FeatureRule::Deny,
    );
    state.world_policy = std::sync::Arc::new(policy);
    let (h, kept) = ask_the_world(&mut state, &[(0, "Quest list is empty.")]);
    assert_eq!(kept, "Quest list is empty.");
    assert!(h
        .ui
        .windows
        .asked_note
        .as_deref()
        .is_some_and(|n| n.contains("in your chat")));
    let mut state = in_world();
    let (h, kept) = ask_the_world(
        &mut state,
        &[(
            0,
            "The command \"myquests\" is not currently enabled on this server.",
        )],
    );
    assert!(kept.is_empty());
    assert_eq!(
        h.ui.windows.asked_note.as_deref(),
        Some("This server does not respond to quest queries.")
    );
}

/// In the world at `address` with a body, the portal of the sign-in still up.
fn signing_in(address: &str) -> GameState {
    let mut state = in_world();
    state.player_id = Some(pyreal_primitives::ObjectId(0x5000_0001));
    state.address = address.into();
    state.wall = 1_764_000_000;
    state.clock = 5_000.0;
    state.teleporting = true;
    state.chat_draft.clear();
    state
}

/// How many times `frames` frames of `state` sent `/myquests`.
fn quest_asks(h: &mut Harness, state: &GameState, frames: usize) -> usize {
    asks_with(h, state, frames, "/myquests")
}

/// How many times `frames` frames of `state` sent `command`.
fn asks_with(h: &mut Harness, state: &GameState, frames: usize, command: &str) -> usize {
    (0..frames)
        .map(|_| {
            sent(&h.frame(state))
                .iter()
                .filter(|t| *t == command)
                .count()
        })
        .sum()
}

/// One frame of the world's `lines`.
fn world_says(h: &mut Harness, state: &mut GameState, lines: &[(u8, &str)]) {
    state.new_chat = lines
        .iter()
        .map(|(ty, text)| pyreal_horizon::ui::game::ChatLine {
            chat_type: *ty,
            text: (*text).into(),
            window: 0,
        })
        .collect();
    h.frame(state);
    state.new_chat.clear();
}

const STIPEND: &str = "stipendtimer_0812 - 4 solves (1763990000)\"Stipend\" -1 604800";

#[test]
fn signing_in_reads_the_quest_timers_once_quietly_and_again_at_the_next_sign_in() {
    let mut h = Harness::new(Default::default());
    let mut state = signing_in("127.0.0.1:9000");
    assert_eq!(quest_asks(&mut h, &state, 120), 0, "not from the portal");
    state.teleporting = false;
    assert_eq!(
        quest_asks(&mut h, &state, 30),
        0,
        "not before the world settles"
    );
    assert_eq!(quest_asks(&mut h, &state, 60), 1, "asked once it has");
    world_says(
        &mut h,
        &mut state,
        &[(2, "Borin says, \"hello\""), (0, STIPEND)],
    );
    assert_eq!(quest_asks(&mut h, &state, 600), 0, "once a sign-in");
    assert_eq!(h.ui.windows.asked_quests.len(), 1);
    assert_eq!(h.ui.windows.asked_quests[0].title, "Stipend");
    // The world's lines fill the journal's quests as well: the timer is listed once.
    let mut read = state.clone();
    read.journal.quests = h.ui.windows.asked_quests.clone();
    let rows = pyreal_horizon::ui::panels::timer_rows_with(&read, &h.ui.windows.asked_quests);
    assert_eq!(rows.len(), 1);
    assert_eq!(
        copy_all(&mut h, &state),
        "Borin says, \"hello\"",
        "the answer stayed out of the chat"
    );

    // A character switch and a log-in again after a lost connection are sign-ins of their own;
    // the last character's quests are not the next one's. The player's own /myquests while the
    // ask is open shows the answer.
    for typed in [true, false] {
        state.in_world = false;
        h.frame(&state);
        assert!(h.ui.windows.asked_quests.is_empty());
        state.in_world = true;
        state.teleporting = true;
        assert_eq!(quest_asks(&mut h, &state, 60), 0);
        state.teleporting = false;
        assert_eq!(quest_asks(&mut h, &state, 90), 1);
        if typed {
            state.chat_draft = "/myquests".into();
            open_line(&mut h);
            h.frame(&state);
            key(&mut h, vk::ENTER);
            assert_eq!(sent(&h.frame(&state)), ["/myquests"]);
            state.chat_draft.clear();
            world_says(&mut h, &mut state, &[(0, STIPEND)]);
            assert!(copy_all(&mut h, &state).contains("stipendtimer_0812"));
        } else {
            world_says(&mut h, &mut state, &[(0, "Quest list is empty.")]);
            assert!(!copy_all(&mut h, &state).contains("Quest list is empty."));
        }
        assert_eq!(quest_asks(&mut h, &state, 120), 0);
    }
}

#[test]
fn hollowtide_is_asked_for_its_quest_log_and_its_marked_lines_stay_out_of_the_chat() {
    let mut h = Harness::new(Default::default());
    let mut state = signing_in("hollowtide.org:9000");
    state.server_id = Some("hollowtide".into());
    state.teleporting = false;
    assert_eq!(asks_with(&mut h, &state, 90, "@questlog"), 1);
    world_says(
        &mut h,
        &mut state,
        &[
            (0, "\u{7}QL|stipendtimer|4|1763990000|-1|604800|Stipend"),
            (0, "\u{7}QL|END"),
        ],
    );
    h.frame(&state);
    assert_eq!(h.ui.windows.asked_quests.len(), 1);
    assert_eq!(h.ui.windows.asked_quests[0].title, "Stipend");
    assert!(copy_all(&mut h, &state).is_empty());
    assert_eq!(quest_asks(&mut h, &state, 120), 0, "never /myquests");
}

#[test]
fn a_server_that_was_not_ready_for_the_sign_in_s_ask_is_asked_again_out_of_the_chat() {
    let early = "To prevent abuse, you can only issue this player command every 3 seconds.";
    let mut h = Harness::new(Default::default());
    let mut state = signing_in("play.jawntide.com:9000");
    state.server_id = Some("jawntide".into());
    state.teleporting = false;
    assert_eq!(quest_asks(&mut h, &state, 90), 1);
    world_says(&mut h, &mut state, &[(0, early)]);
    assert!(copy_all(&mut h, &state).is_empty(), "kept out of the chat");
    assert_eq!(quest_asks(&mut h, &state, 150), 0, "not before its wait");
    assert_eq!(quest_asks(&mut h, &state, 180), 1, "and then once");
    world_says(&mut h, &mut state, &[(0, STIPEND)]);
    assert_eq!(quest_asks(&mut h, &state, 600), 0);
    assert_eq!(h.ui.windows.asked_quests.len(), 1);
    // The same words for a command of the player's own stay in the chat.
    world_says(&mut h, &mut state, &[(0, early)]);
    assert_eq!(copy_all(&mut h, &state), early);
}

#[test]
fn a_world_that_cannot_answer_is_not_asked_at_sign_in_and_one_that_refuses_is_asked_once() {
    let settled = |h: &mut Harness, state: &mut GameState| {
        state.teleporting = false;
        quest_asks(h, state, 120)
    };
    // A 1999 world, a world that sends the timers itself, and one that keeps quiet replies off.
    let mut wire_1999 = signing_in("127.0.0.1:9030");
    wire_1999.wire_1999 = true;
    let mut sent_itself = signing_in("127.0.0.1:9000");
    sent_itself.journal.quests_sent = true;
    let mut loud = signing_in("127.0.0.1:9000");
    let mut policy = pyreal_plugin_api::WorldPolicy::unpublished();
    policy.features.insert(
        "quiet_replies".to_owned(),
        pyreal_plugin_api::FeatureRule::Deny,
    );
    loud.world_policy = std::sync::Arc::new(policy);
    for mut state in [wire_1999, sent_itself, loud] {
        let mut h = Harness::new(Default::default());
        assert_eq!(settled(&mut h, &mut state), 0, "{}", state.address);
    }

    // A world without the command refuses it out of the chat, and is not asked again this run.
    let mut h = Harness::new(Default::default());
    let mut state = signing_in("127.0.0.1:9100");
    assert_eq!(settled(&mut h, &mut state), 1);
    world_says(&mut h, &mut state, &[(1, "Unknown command!")]);
    assert!(
        copy_all(&mut h, &state).is_empty(),
        "the refusal stayed out"
    );
    state.in_world = false;
    h.frame(&state);
    state.in_world = true;
    assert_eq!(settled(&mut h, &mut state), 0, "refused before");
    // Another world is.
    state.in_world = false;
    h.frame(&state);
    let mut other = signing_in("127.0.0.1:9000");
    assert_eq!(settled(&mut h, &mut other), 1);
}

/// How many chimes the lines `lines` called for this frame.
fn alerts(h: &mut Harness, state: &mut GameState, lines: &[(u8, &str)]) -> usize {
    state.new_chat = lines
        .iter()
        .map(|(ty, text)| pyreal_horizon::ui::game::ChatLine {
            chat_type: *ty,
            text: (*text).into(),
            window: 0,
        })
        .collect();
    let out = h.frame(state);
    state.new_chat.clear();
    out.requests
        .iter()
        .filter(|r| matches!(r, UiRequest::ChatAlert))
        .count()
}

#[test]
fn a_line_mentions_the_player_by_name_or_a_listed_word_as_a_whole_word_and_never_their_own() {
    use pyreal_horizon::chat_settings::AlertFor;
    let mut options = pyreal_horizon::options::HorizonOptions::default();
    options.chat_look.also_highlight = "buffs, Kael".into();
    options.chat_look.alert_sound = AlertFor::TellsAndMentions;
    let mut h = Harness::new(options);
    let mut state = in_world();
    h.frame(&state);
    let mut heard = |h: &mut Harness, ty: u8, text: &str| {
        h.ui.time += 10.0;
        alerts(h, &mut state, &[(ty, text)]) > 0
    };
    assert!(
        heard(&mut h, 2, "Borin says, \"TESTER, over here\""),
        "the name, any case"
    );
    assert!(
        heard(&mut h, 19, "[Fellowship] Mira says, \"anyone have Buffs?\""),
        "a listed word"
    );
    assert!(
        heard(&mut h, 8, "[General] Ilse says, \"Kael's back\""),
        "a word before an apostrophe"
    );
    assert!(
        !heard(&mut h, 2, "Borin says, \"the protesters are here\""),
        "inside a word"
    );
    assert!(
        !heard(&mut h, 2, "Borin says, \"testers wanted\""),
        "a longer word"
    );
    assert!(
        !heard(&mut h, 2, "You say, \"Tester here, buffs?\""),
        "the player's own line"
    );
    assert!(
        !heard(&mut h, 4, "You tell Kael, \"buffs\""),
        "the player's own tell"
    );
    assert!(
        !heard(&mut h, 0, "Tester has entered the game."),
        "not a player speaking"
    );
    // With the name's highlight off, the name alone no longer calls.
    h.ui.options.chat_look.highlight_name = false;
    h.frame(&GameState::default());
    assert!(!heard(&mut h, 2, "Borin says, \"Tester, over here\""));
}

#[test]
fn a_tell_calls_for_the_alert_and_another_waits_three_seconds() {
    use pyreal_horizon::chat_settings::AlertFor;
    use pyreal_horizon::ui::chat::ALERT_GAP;
    let mut h = Harness::new(Default::default());
    let mut state = in_world();
    h.frame(&state);
    let borin = player_tell(PLAYER, "Borin", "are you there?");
    let tell = (3, borin.as_str());
    // By default a tell calls for the chime and a mention does not.
    assert_eq!(alerts(&mut h, &mut state, &[tell]), 1);
    h.ui.time += ALERT_GAP + 1.0;
    assert_eq!(
        alerts(&mut h, &mut state, &[(2, "Borin says, \"Tester!\"")]),
        0
    );
    // Two tells in one frame are one alert, and one soon after is none.
    assert_eq!(alerts(&mut h, &mut state, &[tell, tell]), 1);
    h.ui.time += ALERT_GAP * 0.5;
    assert_eq!(alerts(&mut h, &mut state, &[tell]), 0);
    h.ui.time += ALERT_GAP;
    assert_eq!(alerts(&mut h, &mut state, &[tell]), 1);
    // Off, nothing calls.
    h.ui.options.chat_look.alert_sound = AlertFor::Off;
    h.ui.time += ALERT_GAP + 1.0;
    assert_eq!(alerts(&mut h, &mut state, &[tell]), 0);
}

/// A player's id, and two NPCs' from the capture corpus: the Sparring Golem's and an Academy
/// Researcher's.
const PLAYER: u32 = 0x5000_0002;
const GOLEM: u32 = 0x8000_0DE9;
const RESEARCHER: u32 = 0x77F0_0012;

/// A tell to the player as the game composes it from `sender`'s id.
fn player_tell(sender: u32, name: &str, message: &str) -> String {
    pyreal_client_model::chat::composition::hear_direct_speech_line(
        sender,
        0x5000_0001,
        Some(0x5000_0001),
        name,
        message,
    )
    .expect("a tell to the player")
}

#[test]
fn an_npc_s_tell_gives_no_alert_and_a_player_s_does() {
    use pyreal_horizon::chat_settings::AlertFor;
    use pyreal_horizon::ui::chat::ALERT_GAP;
    let mut options = pyreal_horizon::options::HorizonOptions::default();
    options.chat_look.alert_sound = AlertFor::TellsAndMentions;
    let mut h = Harness::new(options);
    let mut state = in_world();
    h.frame(&state);
    let mut heard = |h: &mut Harness, ty: u8, text: &str| {
        h.ui.time += ALERT_GAP + 1.0;
        alerts(h, &mut state, &[(ty, text)]) > 0
    };
    let golem = player_tell(GOLEM, "Sparring Golem", "Strike me, Tester!");
    let researcher = player_tell(RESEARCHER, "Academy Researcher", "Well done.");
    let borin = player_tell(PLAYER, "Borin", "are you there?");
    assert!(!heard(&mut h, 3, &golem), "an NPC, even naming the player");
    assert!(
        !heard(&mut h, 3, &researcher),
        "an NPC below the dynamic range"
    );
    assert!(heard(&mut h, 3, &borin), "a player");
    assert!(
        heard(&mut h, 0x1F, &player_tell(PLAYER, "+Admin", "hello")),
        "an admin"
    );
    // A tell line with no sender the game named as a player, such as one in a language the
    // player can't read, gives none.
    assert!(!heard(&mut h, 3, "Borin tells you, \"are you there?\""));
    assert!(!heard(&mut h, 3, "Borin Tsk tsk tsk"));
    // The NPC's tell still shows, highlighted where it names the player.
    let line = h.ui.hud.log.lines().iter().find(|l| l.text == golem);
    assert!(line.is_some(), "the NPC's tell is in the log");
}

/// A click on the control captioned `label` in the chat log, the open menu's row of that caption
/// first, and the requests of the frame it lands in and the next.
fn click_chat_control(h: &mut Harness, state: &GameState, label: &str) -> Vec<UiRequest> {
    let log = &h.ui.hud.log;
    let r = log
        .menu_control(label)
        .or_else(|| log.control(label))
        .unwrap_or_else(|| panic!("{label} is drawn"));
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.press();
    let mut requests = h.frame(state).requests;
    h.release();
    requests.extend(h.frame(state).requests);
    requests
}

/// The line open, `typed` typed into it, then the Fellowship chosen from the destination menu:
/// whether the line is still open, the last draft told the game, and every request.
fn fellowship_chosen_after_typing(typed: &str) -> (bool, Option<String>, Vec<UiRequest>) {
    let mut state = in_world();
    let mut h = opened(&mut state);
    type_text(&mut h, typed);
    h.frame(&state);
    click_chat_control(&mut h, &state, "Chat Destination");
    let requests = click_chat_control(&mut h, &state, "Fellowship");
    let last_draft = requests.iter().rev().find_map(|r| match r {
        UiRequest::ChatEntry {
            text,
            action: EntryAction::Draft,
            ..
        } => Some(text.clone()),
        _ => None,
    });
    (h.ui.hud.log.typing(), last_draft, requests)
}

#[test]
fn choosing_a_destination_empties_a_tell_s_command_typed_alone_and_keeps_the_line_open() {
    let (open, last_draft, requests) = fellowship_chosen_after_typing("/tell");
    assert!(
        requests.contains(&UiRequest::SetTalkFocus { focus: 3 }),
        "{requests:?}"
    );
    assert!(open, "a row chosen from the menu keeps the line open");
    assert_eq!(last_draft.as_deref(), Some(""), "the line is emptied");
}

#[test]
fn choosing_a_destination_keeps_a_tell_that_names_someone() {
    let (open, last_draft, _) = fellowship_chosen_after_typing("/tell Bob, hi");
    assert!(open);
    assert_ne!(last_draft.as_deref(), Some(""), "the tell is kept");
}

/// The destinations' menu opened with `name` selected in `style`: the menu, the selected
/// creature's row, and the scale.
fn menu_with_selected(
    style: pyreal_horizon::ui::chat::ChatStyle,
    name: &str,
) -> (Harness, GameState, Rect, Rect, f32) {
    use pyreal_client_contract::chat::mainchat::SpeakableTarget;
    let mut state = in_world();
    state.chat_draft.clear();
    state.chat_focus.enabled[2] = true;
    state.chat_focus.selectable[2] = true;
    state.chat_focus.target = Some(SpeakableTarget {
        id: 0x8000_0123,
        name: name.into(),
        talkable: true,
        squelched: false,
    });
    let mut h = styled_with_fonts(style);
    h.frame(&state);
    click_chat_control(&mut h, &state, "Chat Destination");
    let log = &h.ui.hud.log;
    let menu = log.menu_rect().expect("the menu is open");
    let row = log
        .menu_control(&format!("Selected: {name}"))
        .or_else(|| log.menu_control(&format!("Tell: {name}")))
        .expect("the selected creature's row");
    let k = h.ui.layout_scale(h.screen);
    (h, state, menu, row, k)
}

/// The text quads drawn in `colour` across `row`.
fn glyphs_in(h: &Harness, row: Rect, colour: u32) -> Vec<Rect> {
    h.list
        .quads
        .iter()
        .filter(|q| q.tex.is_some() && q.colour == colour)
        .map(|q| q.dst)
        .filter(|d| d.y + d.h / 2.0 > row.y && d.y + d.h / 2.0 < row.bottom())
        .collect()
}

#[test]
fn a_long_selected_name_widens_the_destinations_menu_and_stays_inside_its_frame() {
    use pyreal_horizon::ui::chat::{focus_colour, ChatStyle};
    for style in [ChatStyle::Modern, ChatStyle::Classic] {
        let (mut h, state, menu, row, k) = menu_with_selected(style, "Professor of Creature Magic");
        assert!(
            menu.w > 200.0 * k && menu.w <= 320.0 * k + 0.5,
            "{style:?}: the menu grew to the name, {}",
            menu.w
        );
        // The pointer on the row: its highlight and its text stay inside the frame.
        h.move_to(row.x + 30.0 * k, row.y + row.h / 2.0);
        h.frame(&state);
        let glyphs = glyphs_in(&h, row, focus_colour(2));
        assert!(!glyphs.is_empty(), "{style:?}: the name is drawn");
        for g in &glyphs {
            assert!(
                g.right() <= menu.right() - 8.0 * k,
                "{style:?}: a letter at {g:?} runs past the menu {menu:?}"
            );
        }
        let lit: Vec<Rect> = h
            .list
            .quads
            .iter()
            .filter(|q| q.tex.is_none() && q.colour == 0x40FF_FFFF)
            .map(|q| q.dst)
            .filter(|d| (d.y - row.y).abs() < 0.5)
            .collect();
        assert!(
            !lit.is_empty(),
            "{style:?}: the row under the pointer is lit"
        );
        for l in &lit {
            // The frame's gold bar reaches 8 in from each side.
            assert!(
                l.x >= menu.x + 8.0 * k - 0.5 && l.right() <= menu.right() - 8.0 * k + 0.5,
                "{style:?}: the highlight {l:?} lies over the frame of {menu:?}"
            );
        }
    }
}

#[test]
fn a_selected_name_too_long_for_the_destinations_menu_is_cut_and_shown_whole_on_hover() {
    use pyreal_horizon::ui::chat::{focus_colour, ChatStyle};
    const NAME: &str = "Archmage Ulgrim the Unnamed, Keeper of the Lost Tomes of Fenmalain";
    for style in [ChatStyle::Modern, ChatStyle::Classic] {
        let (mut h, state, menu, row, k) = menu_with_selected(style, NAME);
        assert!(
            (menu.w - 320.0 * k).abs() < 0.5,
            "{style:?}: the menu stops at its widest, {}",
            menu.w
        );
        for g in glyphs_in(&h, row, focus_colour(2)) {
            assert!(g.right() <= menu.right() - 8.0 * k, "{style:?}: {g:?}");
        }
        // The pointer on the cut row shows the whole name, running past the menu; on Chat, not.
        let past = |h: &Harness| {
            h.list
                .quads
                .iter()
                .filter(|q| q.tex.is_some() && q.dst.x > menu.right())
                .count()
        };
        let chat = h.ui.hud.log.menu_control("Chat").expect("the Chat row");
        h.move_to(chat.x + 30.0 * k, chat.y + chat.h / 2.0);
        h.frame(&state);
        let without = past(&h);
        h.move_to(row.x + 30.0 * k, row.y + row.h / 2.0);
        h.frame(&state);
        assert!(
            past(&h) > without + 10,
            "{style:?}: the whole name is shown beside the pointer"
        );
    }
}

/// `n` lines of the Main tab, numbered from `from`: names, an address and a word that mentions the
/// player among them, long enough to wrap.
fn full_log(from: usize, n: usize) -> Vec<pyreal_horizon::ui::game::ChatLine> {
    (from..from + n)
        .map(|i| pyreal_horizon::ui::game::ChatLine {
            chat_type: [0, 2, 3, 27][i % 4],
            text: match i % 4 {
                0 => format!("The {i} salvaged gems lie at 33.5N 56.8E, a long walk from the town and its gates"),
                1 => format!("Bex says, \"Tester, line {i} of a log that is long enough to wrap in its window\""),
                2 => format!("Alba tells you, \"see https://example.com/{i}\""),
                _ => format!("[General] Bex says, \"line {i}\""),
            },
            window: 0,
        })
        .collect()
}

/// The chat arriving in `parts`, a frame each and a still one after.
fn told(h: &mut Harness, state: &mut GameState, parts: &[Vec<pyreal_horizon::ui::game::ChatLine>]) {
    for part in parts {
        state.new_chat.clone_from(part);
        h.frame(state);
        state.new_chat.clear();
        h.frame(state);
    }
}

/// Wrapping the whole log every frame once cost more the fuller it was.
#[test]
fn a_log_line_is_laid_out_once_and_not_every_frame() {
    let mut state = in_world();
    let mut h = Harness::with_built_in_art();
    told(&mut h, &mut state, &[full_log(0, 200)]);
    let laid = h.ui.hud.log.laid_out;
    assert!(laid > 0);
    for _ in 0..10 {
        h.frame(&state);
    }
    assert_eq!(h.ui.hud.log.laid_out, laid, "nothing new came");
    told(&mut h, &mut state, &[full_log(200, 1)]);
    assert_eq!(h.ui.hud.log.laid_out, laid + 1, "only the new line");
}

#[test]
fn a_log_kept_from_frame_to_frame_draws_as_one_laid_out_afresh() {
    type Change = fn(&mut Harness);
    let changes: [(&str, Change); 7] = [
        ("more lines than are kept", |h| {
            h.ui.options.chat_look.lines_kept = 400;
        }),
        ("text size", |h| h.ui.options.chat_look.text_size = 18.0),
        ("mentions", |h| {
            h.ui.options.chat_look.also_highlight = "log".into();
        }),
        ("mentions off", |h| {
            h.ui.options.chat_look.highlight_name = false;
        }),
        ("a rule", |h| {
            h.ui.options.chat_rules.add(salvage_rule(3));
        }),
        ("the window's size", |h| h.screen = (1100.0, 800.0)),
        ("nothing", |_| ()),
    ];
    let mut h = Harness::with_built_in_art();
    let mut state = in_world();
    told(&mut h, &mut state, &[full_log(0, 390)]);
    for (n, (what, change)) in changes.iter().enumerate() {
        change(&mut h);
        told(
            &mut h,
            &mut state,
            &[full_log(390 + n * 20, 13), full_log(403 + n * 20, 7)],
        );
        h.frame(&state);
        let kept = h.list.quads.clone();
        // Another text size and back lays every line out again.
        let laid = h.ui.hud.log.laid_out;
        let size = h.ui.options.chat_look.text_size;
        h.ui.options.chat_look.text_size = size + 3.0;
        h.frame(&state);
        h.ui.options.chat_look.text_size = size;
        h.frame(&state);
        h.frame(&state);
        assert!(h.ui.hud.log.laid_out > laid + 500, "{what}");
        assert!(kept == h.list.quads, "{what}");
    }
}
