//! RynthSuite's Chat Translate: nothing goes to the service until the player turns it on and gives
//! their key; then a line heard is sent, its translation shown in its channel, and a line typed
//! on a channel sent on is held until it is translated. The switches say where lines go.

use pyreal_client_contract::UiRequest;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::{ChatLine, GameState};
use pyreal_horizon::ui::panels::translate::channels::Channel;
use pyreal_horizon::ui::panels::translate::engine::Answer;
use pyreal_horizon::ui::panels::translate::{KeyAnswer, KeyAsk};
use pyreal_horizon::ui::panels::WindowId;

use pyreal_horizon::ui::panels::rynth_settings::Val;
use pyreal_horizon::ui::Outcome;

use super::common::settings_tab;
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

fn dir(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!(
        "pyreal-translate-window-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&d);
    d
}

fn control(h: &Harness, label: &str) -> Rect {
    let t = &h.ui.windows.translate;
    t.controls
        .iter()
        .find(|(l, _)| l == label)
        .unwrap_or_else(|| {
            panic!(
                "no {label:?} in {:?}",
                t.controls.iter().map(|c| &c.0).collect::<Vec<_>>()
            )
        })
        .1
}

fn click(h: &mut Harness, state: &GameState, label: &str) {
    let r = control(h, label);
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.frame(state);
    h.press();
    h.frame(state);
    h.release();
    h.frame(state);
}

/// Sets the row `id` of RynthSuite Settings, and draws a frame.
fn set(h: &mut Harness, state: &GameState, id: &str, val: &Val) {
    let w = &mut h.ui.windows;
    w.rynth_write(state, id, val, 1.0, &mut Outcome::default());
    h.frame(state);
}

fn opened(state: &GameState, d: &std::path::Path) -> Harness {
    let mut h = Harness::with_built_in_art();
    h.ui.hud.settings_dir = Some(d.to_path_buf());
    h.frame(state);
    h.ui.windows.open(WindowId::Translate, 0.0);
    h.frame(state);
    h.frame(state);
    assert!(h.ui.windows.is_open(WindowId::Translate));
    h
}

fn tell() -> ChatLine {
    ChatLine {
        chat_type: 3,
        text: "<Tell:IIDString:1342177281:Bob>Bob<\\Tell> tells you, \"hola amigo\"".into(),
        window: 0,
    }
}

#[test]
fn nothing_is_sent_until_it_is_turned_on_and_given_a_key() {
    let d = dir("gate");
    let mut state = in_world();
    let mut h = opened(&state, &d);
    assert!(!h.ui.windows.translate.settings.enabled, "off by default");
    assert!(
        h.ui.windows.translate.settings.key.is_empty(),
        "no key shipped"
    );
    state.new_chat = vec![tell()];
    for _ in 0..10 {
        h.frame(&state);
    }
    assert!(h.ui.windows.translate.engine.outbox.is_empty());
    // On, but with no key, still nothing.
    click(&mut h, &state, "enabled");
    assert!(h.ui.windows.translate.settings.enabled);
    for _ in 0..10 {
        h.frame(&state);
    }
    assert!(h.ui.windows.translate.engine.outbox.is_empty());
    state.new_chat.clear();
    // Tells are private, so they are heard once the player ticks them.
    h.ui.windows.translate.settings.listen |= Channel::Tell.bit();
    // The player's key given on RynthSuite Settings' Service tab, which the gear opens: the next
    // line heard goes to the service.
    click(&mut h, &state, "settings");
    assert!(h.ui.windows.is_open(WindowId::RynthSettings));
    assert_eq!(settings_tab(&h), "Service");
    set(
        &mut h,
        &state,
        "service/translation-service/api-key",
        &Val::Text("my-own-key".into()),
    );
    assert_eq!(h.ui.windows.translate.settings.key, "my-own-key");
    state.new_chat = vec![ChatLine {
        text: "<Tell:IIDString:1342177281:Bob>Bob<\\Tell> tells you, \"buenos dias\"".into(),
        ..tell()
    }];
    for _ in 0..60 {
        h.frame(&state);
    }
    let calls = std::mem::take(&mut h.ui.windows.translate.engine.outbox);
    assert_eq!(calls.len(), 1, "{calls:?}");
    assert!(!calls[0].url.contains("my-own-key") && calls[0].body.contains("buenos dias"));
    assert!(calls[0].headers.iter().any(|(_, v)| v == "my-own-key"));
    // Its answer is shown in the tell's own channel.
    state.new_chat.clear();
    let body = r#"{"data":{"translations":[{"translatedText":"good morning","detectedSourceLanguage":"es"}]}}"#;
    h.ui.windows.translate.answer(
        Answer {
            id: calls[0].id,
            result: Ok((200, body.into())),
        },
        1.0,
    );
    let out = h.frame(&state);
    assert!(out.requests.iter().any(|r| matches!(
        r,
        UiRequest::DisplayChatText { channel: 3, text, .. } if text == "[Translate] [Tell] Bob (es): good morning"
    )), "{:?}", out.requests);
    // The settings were kept for every character, without the key.
    let file = d.join(pyreal_horizon::ui::panels::translate::settings::FILE);
    assert!(!std::fs::read_to_string(file)
        .unwrap()
        .contains("my-own-key"));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_switches_say_where_translated_lines_are_sent() {
    let d = dir("tips");
    let state = in_world();
    let mut h = opened(&state, &d);
    for (name, provider) in [
        ("enabled", "Google Cloud Translation"),
        ("incoming", "Google Cloud Translation"),
    ] {
        let r = control(&h, name);
        h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
        for _ in 0..40 {
            h.frame(&state);
        }
        let tip =
            h.ui.windows
                .tip()
                .map(|(_, l)| l.join(" "))
                .unwrap_or_default();
        assert!(
            tip.contains(&format!("Messages are sent to {provider} for translation.")),
            "{name}: {tip}"
        );
    }
    // Another service is named once chosen.
    set(
        &mut h,
        &state,
        "service/translation-service/service",
        &Val::Pick(1),
    );
    assert!(h.ui.windows.translate.sent_to().contains("DeepL"));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_line_typed_on_a_channel_sent_on_waits_for_its_translation() {
    let d = dir("typed");
    let state = in_world();
    let mut h = opened(&state, &d);
    let t = &mut h.ui.windows.translate;
    t.settings.enabled = true;
    t.settings.outbound = true;
    t.settings.key = "k".into();
    t.settings.send |= Channel::Fellowship.bit();
    h.frame(&state);
    assert!(
        h.ui.hud.log.take_speech,
        "the chat box hands typed lines over"
    );
    h.ui.hud
        .log
        .speech_taken
        .push(("/f good morning".into(), 1));
    let out = h.frame(&state);
    assert!(!out.requests.iter().any(|r| matches!(
        r,
        UiRequest::ChatLine { .. } | UiRequest::ChatLineOnBehalf { .. }
    )));
    let calls = std::mem::take(&mut h.ui.windows.translate.engine.outbox);
    assert_eq!(calls.len(), 1);
    let body = r#"{"data":{"translations":[{"translatedText":"buenos días","detectedSourceLanguage":"en"}]}}"#;
    h.ui.windows.translate.answer(
        Answer {
            id: calls[0].id,
            result: Ok((200, body.into())),
        },
        1.0,
    );
    let out = h.frame(&state);
    assert!(
        out.requests.iter().any(|r| matches!(
            r,
            UiRequest::ChatLineOnBehalf { text, .. } if text == "/f buenos días"
        )),
        "{:?}",
        out.requests
    );
    // Turned off, the chat box says what is typed itself.
    h.ui.windows.translate.settings.enabled = false;
    h.frame(&state);
    assert!(!h.ui.hud.log.take_speech);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_key_goes_to_the_secret_store_once_typed_and_is_read_back_only_when_needed() {
    let d = dir("key");
    let state = in_world();
    let mut h = opened(&state, &d);
    let row = "service/translation-service/api-key";
    set(&mut h, &state, row, &Val::Text(" my-own-key ".into()));
    // The row never gives the key back.
    let shown = h.ui.windows.rynth_live(&state)[row].clone();
    assert_eq!(shown, Val::Text(String::new()));
    h.frame(&state);
    let t = &mut h.ui.windows.translate;
    assert_eq!(
        std::mem::take(&mut t.key_asks),
        [KeyAsk::Keep("my-own-key".into())]
    );
    t.key_answer(KeyAnswer::Kept("my-own-key".into(), Ok(())));
    assert!(!t.key_waiting());

    // The next start: not read while Chat Translate is off, and read once when it is turned on.
    let mut h = opened(&state, &d);
    let t = &mut h.ui.windows.translate;
    assert!(t.settings.key_kept && t.settings.key.is_empty());
    assert!(t.key_asks.is_empty());
    click(&mut h, &state, "enabled");
    h.frame(&state);
    let t = &mut h.ui.windows.translate;
    assert_eq!(std::mem::take(&mut t.key_asks), [KeyAsk::Read]);
    assert!(!t.settings.ready());
    t.key_answer(KeyAnswer::Read(Ok(Some("my-own-key".into()))));
    assert!(t.settings.ready());
    h.frame(&state);
    assert!(h.ui.windows.translate.key_asks.is_empty());

    // Cleared: forgotten in the store too, and never read back on the way.
    let clear = "service/translation-service/saved-key";
    set(&mut h, &state, clear, &Val::Bool(true));
    h.frame(&state);
    let t = &mut h.ui.windows.translate;
    assert_eq!(
        std::mem::take(&mut t.key_asks),
        [KeyAsk::Keep(String::new())]
    );
    t.key_answer(KeyAnswer::Kept(String::new(), Ok(())));
    assert!(!t.settings.has_credentials());

    // One saved but not read yet is forgotten too, and an answer on its way does not bring it back.
    t.settings.key_kept = true;
    h.frame(&state);
    assert_eq!(
        std::mem::take(&mut h.ui.windows.translate.key_asks),
        [KeyAsk::Read]
    );
    set(&mut h, &state, clear, &Val::Bool(true));
    let t = &mut h.ui.windows.translate;
    t.key_answer(KeyAnswer::Read(Ok(Some("my-own-key".into()))));
    assert!(t.settings.key.is_empty() && !t.settings.has_credentials());
    h.frame(&state);
    assert_eq!(
        std::mem::take(&mut h.ui.windows.translate.key_asks),
        [KeyAsk::Keep(String::new())]
    );
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_key_an_earlier_version_wrote_to_the_file_leaves_it_once_the_store_has_it() {
    let d = dir("old-key");
    std::fs::create_dir_all(&d).unwrap();
    let file = d.join(pyreal_horizon::ui::panels::translate::settings::FILE);
    std::fs::write(&file, r#"{"key":"old-key"}"#).unwrap();
    let state = in_world();
    let mut h = opened(&state, &d);
    let t = &mut h.ui.windows.translate;
    let keep = [KeyAsk::Keep("old-key".into())];
    assert_eq!(std::mem::take(&mut t.key_asks), keep);
    // The store refused: the file still has it.
    t.key_answer(KeyAnswer::Kept("old-key".into(), Err("Not saved.".into())));
    assert!(std::fs::read_to_string(&file).unwrap().contains("old-key"));
    t.key_answer(KeyAnswer::Kept("old-key".into(), Ok(())));
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(
        !text.contains("old-key") && text.contains("\"key_kept\": true"),
        "{text}"
    );
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn its_rows_set_the_channels_languages_and_the_rest_and_the_test_waits_for_what_it_needs() {
    let d = dir("rows");
    let state = in_world();
    let mut h = opened(&state, &d);
    let listen = "channels/channels/listen-on";
    set(&mut h, &state, listen, &Val::Text("Tell,LFG".into()));
    let s = &h.ui.windows.translate.settings;
    assert_eq!(s.listen, Channel::Tell.bit() | Channel::Lfg.bit());
    let send = s.send;
    let defaults = "channels/channels/default-channels";
    set(&mut h, &state, defaults, &Val::Bool(true));
    let live = h.ui.windows.rynth_live(&state);
    assert_eq!(
        live[listen],
        Val::Text("General,Trade,LFG,Roleplay,Society,Olthoi".into())
    );
    assert_eq!(h.ui.windows.translate.settings.send, send);
    // French is third of the languages to translate into, and fourth after Auto-detect.
    set(
        &mut h,
        &state,
        "languages/incoming/receive-language",
        &Val::Pick(2),
    );
    set(
        &mut h,
        &state,
        "languages/incoming/incoming-source-language",
        &Val::Pick(3),
    );
    set(
        &mut h,
        &state,
        "translation/messages/translation-bypass-prefix",
        &Val::Text("toolong".into()),
    );
    set(
        &mut h,
        &state,
        "service/translation-service/minimum-request-interval",
        &Val::Num(10.0),
    );
    let s = &h.ui.windows.translate.settings;
    assert_eq!(
        (s.receive.as_str(), s.inbound_source.as_str()),
        ("fr", "fr")
    );
    assert_eq!((s.raw_prefix.as_str(), s.min_interval_ms), ("tool", 250));
    let live = h.ui.windows.rynth_live(&state);
    assert_eq!(live["languages/incoming/receive-language"], Val::Pick(2));
    // Test waits for a key, the switch and a message.
    let test = "service/test/test";
    assert!(h.ui.windows.rynth_held(&state)[test].contains("API key"));
    set(
        &mut h,
        &state,
        "service/translation-service/api-key",
        &Val::Text("k".into()),
    );
    set(
        &mut h,
        &state,
        "translation/chat-translate/translate-chat",
        &Val::Bool(true),
    );
    assert!(h.ui.windows.rynth_held(&state)[test].contains("test message"));
    set(
        &mut h,
        &state,
        "service/test/test-message",
        &Val::Text("good day".into()),
    );
    assert!(!h.ui.windows.rynth_held(&state).contains_key(test));
    set(&mut h, &state, test, &Val::Bool(true));
    let calls = std::mem::take(&mut h.ui.windows.translate.engine.outbox);
    assert!(
        calls.len() == 1 && calls[0].body.contains("good day"),
        "{calls:?}"
    );
    let _ = std::fs::remove_dir_all(&d);
}
