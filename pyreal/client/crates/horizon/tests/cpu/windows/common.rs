//! Helpers the windows' tests share: a character in the world, a world's published automation
//! rules, a click, and the interface's text rules.

use std::sync::Arc;

use pyreal_client_contract::UiRequest;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::GameState;
use pyreal_plugin_api::{BotFeature, BotRule, PolicyOrigin, PolicySource, WorldPolicy};

use crate::Harness;

const WALL: u64 = 1_800_000_000;
const NOTE: &str = "Automation is fine while you are at the keyboard. One character at a time.";
const RULES_URL: &str = "https://thistledown.example/rules";

pub(crate) fn in_world() -> GameState {
    GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        address: "127.0.0.1:9000".into(),
        world: Some("Thistledown".into()),
        wall: WALL,
        ..GameState::default()
    }
}

/// A world whose `[bots]` table gives each of `rules`, its words and its link, read from its
/// server a minute ago. It has no `[automation]` table or `[bots]` default, so a feature it does
/// not name reads Unknown.
pub(crate) fn ruled(rules: &[(BotFeature, BotRule)]) -> GameState {
    let mut policy = WorldPolicy::unpublished();
    policy.published = true;
    for (f, r) in rules {
        policy.bots.rules.insert(f.key().to_owned(), *r);
    }
    policy.notes = Some(NOTE.into());
    policy.notes_url = Some(RULES_URL.into());
    GameState {
        world_policy: Arc::new(policy),
        policy_origin: Arc::new(PolicyOrigin::new(
            PolicySource::Server,
            None,
            Some(WALL - 60),
        )),
        ..in_world()
    }
}

/// Click the middle of `r`; the game's requests the click and the frames after it made.
pub(crate) fn click_rect(h: &mut Harness, state: &GameState, r: Rect) -> Vec<UiRequest> {
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    let mut requests = h.frame(state).requests;
    h.press();
    requests.extend(h.frame(state).requests);
    h.release();
    requests.extend(h.frame(state).requests);
    requests.extend(h.frame(state).requests);
    requests
}

/// Turn the wheel over the list whose scroll bar is `bar` until it stands at its end.
pub(crate) fn wheel_to_end(h: &mut Harness, state: &GameState, bar: Rect) {
    h.move_to(bar.x - 30.0, bar.y + bar.h / 2.0);
    for _ in 0..80 {
        h.input.wheel = -1.0;
        h.frame(state);
    }
}

/// Why `text` breaks the interface's text rules: an em-dash or en-dash, contrast framing, or a
/// thing named by its unit alone.
pub(crate) fn breaks_text_rules(text: &str) -> Option<&'static str> {
    let lower = format!(" {} ", text.to_lowercase());
    if text.contains('\u{2014}') || text.contains('\u{2013}') || text.contains(" - ") {
        return Some("a dash");
    }
    for frame in [", not ", " rather than ", " instead of ", " but not "] {
        if lower.contains(frame) {
            return Some("contrast framing");
        }
    }
    for unit in [
        "(m)", "(s)", "(%)", "(min)", "(sec)", "(h)", "%", " min ", " mins ", " sec ", " secs ",
        " hr ", " hrs ", " ms ", " m.", " s.",
    ] {
        if lower.contains(unit) {
            return Some("a unit for a name");
        }
    }
    None
}

/// The tab RynthSuite Settings shows.
pub(crate) fn settings_tab(h: &Harness) -> &'static str {
    let tab = h.ui.windows.rynth_settings.tab;
    pyreal_horizon::ui::panels::rynth_settings::tabs()[tab].name
}
