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
    // Tells are private, so they are heard once the player ticks them.
    h.ui.windows.translate.settings.listen |= Channel::Tell.bit();
    // The player's key typed in the Settings tab: the next line heard goes to the service.
    click(&mut h, &state, "tab Settings");
    click(&mut h, &state, "key");
    h.input.chars = "my-own-key".chars().collect();
    h.frame(&state);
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
    click(&mut h, &state, "tab Settings");
    click(&mut h, &state, "provider DeepL");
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
    click(&mut h, &state, "tab Settings");
    click(&mut h, &state, "key");
    h.input.chars = "my-own".chars().collect();
    h.frame(&state);
    h.input.chars = "-key".chars().collect();
    h.frame(&state);
    let t = &mut h.ui.windows.translate;
    assert!(t.key_asks.is_empty(), "still being typed");
    click(&mut h, &state, "tab Channels");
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
    h.ui.windows.translate.settings.key.clear();
    h.frame(&state);
    h.frame(&state);
    let t = &mut h.ui.windows.translate;
    assert_eq!(
        std::mem::take(&mut t.key_asks),
        [KeyAsk::Keep(String::new())]
    );
    t.key_answer(KeyAnswer::Kept(String::new(), Ok(())));
    assert!(!t.settings.has_credentials());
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
