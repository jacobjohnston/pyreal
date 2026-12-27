//! Command Suggestions over the chat line: what is typed picks them, Tab and a click fill them in,
//! and on DreamWeave the server's own are asked for once and listed.

use pyreal_client_contract::UiRequest;
use pyreal_client_model::server_feed::FeedMessage;
use pyreal_horizon::options::HorizonOptions;
use pyreal_horizon::ui::command_suggestions::{ask, ASK, REPLY};
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::input::vk;
use pyreal_primitives::ObjectId;

use crate::Harness;

fn in_world() -> GameState {
    GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        player_id: Some(ObjectId(0x5000_0001)),
        ..GameState::default()
    }
}

/// `state` on DreamWeave, with its answer.
fn on_dreamweave() -> GameState {
    let json = r#"{"v":1,"commands":[
        {"name":"bank","usage":"d|w|t [amount]","description":"Deposits, withdraws and moves money."},
        {"name":"bonus","usage":"","description":"Shows your experience bonuses."},
        {"name":"bounty","usage":"list|take <number>","description":"Lists and takes bounties."}]}"#;
    let mut body = vec![1, 0, 0, 0];
    body.extend(u32::try_from(json.len()).unwrap().to_le_bytes());
    body.extend(json.as_bytes());
    GameState {
        world: Some("DreamWeave".into()),
        server_id: Some("dreamweave".into()),
        dreamweave_feed: vec![FeedMessage {
            seq: 1,
            opcode: REPLY,
            body: body.into(),
        }],
        ..in_world()
    }
}

/// The line opened and `text` typed on it.
fn typed(h: &mut Harness, state: &GameState, text: &str) {
    h.frame(state);
    h.input.keys.push(vk::ENTER);
    h.input
        .actions
        .push(pyreal_client_contract::actions::chat_entry::BEGIN_CHAT_MODE.0);
    h.frame(state);
    more(h, state, text);
}

fn more(h: &mut Harness, state: &GameState, text: &str) {
    h.input.chars = text.chars().collect();
    h.frame(state);
}

/// What Enter sends.
fn sent(h: &mut Harness, state: &GameState) -> Vec<String> {
    h.input.keys.push(vk::ENTER);
    let lines = h.frame(state).requests.into_iter().filter_map(|r| match r {
        UiRequest::ChatLine { text, .. } => Some(text),
        _ => None,
    });
    lines.collect()
}

fn tab(h: &mut Harness, state: &GameState) {
    h.input.keys.push(vk::TAB);
    h.frame(state);
}

#[test]
fn the_server_s_commands_are_asked_for_once_and_not_while_the_option_is_off() {
    let state = on_dreamweave();
    let asks = |mut h: Harness| -> usize {
        let sent = (0..4).flat_map(|_| h.frame(&state).requests);
        sent.filter(|r| matches!(r, UiRequest::DreamWeaveMessage(b) if *b == ask()))
            .count()
    };
    assert_eq!(ask()[..4], ASK.to_le_bytes());
    assert_eq!(asks(Harness::new(HorizonOptions::default())), 1);
    let mut off = HorizonOptions::default();
    off.chat_look.command_suggestions = false;
    assert_eq!(asks(Harness::new(off)), 0);
}

#[test]
fn tab_fills_in_each_command_suggested_in_turn() {
    let state = on_dreamweave();
    let mut h = Harness::new(HorizonOptions::default());
    typed(&mut h, &state, "/bo");
    assert_eq!(h.ui.hud.log.suggested_names(), ["bonus", "bounty"]);
    tab(&mut h, &state);
    tab(&mut h, &state);
    assert_eq!(h.ui.hud.log.suggested_names(), ["bonus", "bounty"]);
    more(&mut h, &state, "list");
    assert_eq!(h.ui.hud.log.suggested_names(), ["bounty"], "its usage");
    assert_eq!(sent(&mut h, &state), ["/bounty list"]);
    h.frame(&state);
    assert!(h.ui.hud.log.suggested_rect().is_none());
}

#[test]
fn a_click_fills_in_the_command_and_leaves_the_line_open() {
    let state = on_dreamweave();
    let mut h = Harness::new(HorizonOptions::default());
    typed(&mut h, &state, "/bo");
    let r = h.ui.hud.log.suggested_rect().expect("the list");
    h.move_to(r.x + r.w / 2.0, r.bottom() - 10.0);
    h.frame(&state);
    h.press();
    h.frame(&state);
    h.release();
    h.frame(&state);
    assert!(h.ui.hud.log.typing());
    assert_eq!(sent(&mut h, &state), ["/bounty"]);
}

#[test]
fn elsewhere_the_client_s_own_are_suggested_and_talk_and_tells_have_none() {
    let state = in_world();
    let mut h = Harness::new(HorizonOptions::default());
    typed(&mut h, &state, "/weat");
    assert_eq!(h.ui.hud.log.suggested_names(), ["weather"]);
    for line in ["hello", "/t Bor"] {
        let mut h = Harness::new(HorizonOptions::default());
        typed(&mut h, &state, line);
        assert!(h.ui.hud.log.suggested_names().is_empty(), "{line}");
    }
    let mut off = HorizonOptions::default();
    off.chat_look.command_suggestions = false;
    let mut h = Harness::new(off);
    typed(&mut h, &state, "/weat");
    assert!(h.ui.hud.log.suggested_names().is_empty());
}

/// Not a claim: the list over the line, into `<PYREAL_UI_SHOTS>/command-suggestions.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_command_suggestions_for_a_person_to_look_at() {
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let state = on_dreamweave();
    let mut h = Harness::with_built_in_art();
    let art = h.ui.art.clone();
    typed(&mut h, &state, "/b");
    tab(&mut h, &state);
    h.frame(&state);
    crate::ui_shots::write(&dir.join("command-suggestions.png"), &h, &art);
}
