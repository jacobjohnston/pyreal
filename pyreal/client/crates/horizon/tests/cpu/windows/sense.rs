//! The Journal's Sense tab: its key opens the Journal at it, a click on a find selects it, a new
//! find is told in chat, and a world that turns Sense off has the tab say so and find nothing.

use pyreal_client_contract::actions::pyreal::TOGGLE_SENSE;
use pyreal_client_contract::UiRequest;
use pyreal_horizon::ui::game::{Blip, BlipKind, GameState};
use pyreal_horizon::ui::panels::{JournalTab, WindowId};
use pyreal_primitives::ObjectId;

use crate::Harness;

pub(crate) fn near_olthoi() -> GameState {
    let thing = |id: u32, name: &str, dy: f32| Blip {
        id: ObjectId(id),
        dx: 0.0,
        dy,
        kind: BlipKind::Creature,
        colour: 0,
        shape: 0,
        name: name.into(),
    };
    GameState {
        in_world: true,
        name: "Tester".into(),
        radar_range: 75.0,
        targets: vec![thing(1, "Olthoi Soldier", 160.0), thing(2, "Drudge", 10.0)],
        ..GameState::default()
    }
}

#[test]
fn the_sense_key_opens_the_journal_at_sense_and_a_click_on_a_find_selects_it() {
    let mut h = Harness::new(Default::default());
    let state = near_olthoi();
    h.frame(&state);
    assert!(pyreal_horizon::ui::takes_action(TOGGLE_SENSE.0));
    h.input.actions.push(TOGGLE_SENSE.0);
    h.frame(&state);
    assert!(h.ui.windows.is_open(WindowId::Journal));
    assert_eq!(h.ui.windows.journal_page(), JournalTab::Sense);
    h.ui.windows.sense.chat_alerts = true;
    assert!(h.ui.windows.sense.add("olthoi"));
    let out = h.frame(&state);
    // The find is told once, in chat.
    let told: Vec<String> = out
        .requests
        .iter()
        .filter_map(|r| match r {
            UiRequest::DisplayChatText { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        told,
        ["You sense the presence of Olthoi Soldier to the north."]
    );
    assert_eq!(h.ui.windows.sense.found(&state).len(), 1);
    // The find's row stands under the Found heading; a click on it selects the soldier.
    let rect =
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(id, _)| *id == WindowId::Journal)
            .map(|(_, r)| r)
            .expect("the window");
    let mut selected = None;
    let mut y = rect.y + 140.0;
    while y < rect.bottom() && selected.is_none() {
        h.move_to(rect.x + 120.0, y);
        h.frame(&state);
        h.press();
        let mut out = h.frame(&state);
        h.release();
        out.requests.extend(h.frame(&state).requests);
        selected = out.requests.iter().find_map(|r| match r {
            UiRequest::Select(id) => Some(*id),
            _ => None,
        });
        y += 6.0;
    }
    assert_eq!(selected, Some(ObjectId(1)));
}

#[test]
fn a_world_that_turns_sense_off_finds_nothing_and_tells_nothing() {
    use pyreal_plugin_api::{FeatureRule, WorldPolicy};
    let mut h = Harness::new(Default::default());
    let mut state = near_olthoi();
    let mut policy = WorldPolicy::published(std::collections::BTreeMap::new());
    policy.features.insert("sense".into(), FeatureRule::Deny);
    state.world_policy = std::sync::Arc::new(policy);
    h.frame(&state);
    h.ui.windows.sense.add("olthoi");
    h.ui.windows.toggle_sense(0.0);
    let out = h.frame(&state);
    assert!(h.ui.windows.sense.found(&state).is_empty());
    assert!(!out
        .requests
        .iter()
        .any(|r| matches!(r, UiRequest::DisplayChatText { .. })));
}

#[test]
fn the_sense_key_turns_an_open_journal_to_sense_and_then_shuts_it() {
    let mut h = Harness::new(Default::default());
    let state = near_olthoi();
    h.ui.windows.open(WindowId::Journal, 0.0);
    h.ui.windows.show_journal_tab(JournalTab::Notebook);
    h.frame(&state);
    h.input.actions.push(TOGGLE_SENSE.0);
    h.frame(&state);
    assert!(h.ui.windows.is_open(WindowId::Journal));
    assert_eq!(h.ui.windows.journal_page(), JournalTab::Sense);
    h.input.actions.push(TOGGLE_SENSE.0);
    h.frame(&state);
    assert!(!h.ui.windows.is_open(WindowId::Journal));
}

#[test]
fn sense_opens_by_name_at_the_journal_s_sense_tab() {
    let mut h = Harness::new(Default::default());
    h.ui.windows.open_by_name("sense");
    h.frame(&near_olthoi());
    h.frame(&near_olthoi());
    assert!(h.ui.windows.is_open(WindowId::Journal));
    assert_eq!(h.ui.windows.journal_page(), JournalTab::Sense);
}

#[test]
fn import_adds_a_picked_sense_list_to_the_names() {
    use pyreal_horizon::ui::panels::file_exchange::{FileRequest, Subject};
    let mut h = Harness::new(Default::default());
    let state = near_olthoi();
    h.ui.windows.exchange.can_browse = true;
    h.frame(&state);
    h.ui.windows.sense.add("Banderling");
    h.ui.windows.open(WindowId::Journal, 0.0);
    h.ui.windows.show_journal_tab(JournalTab::Sense);
    h.frame(&state);
    h.ui.windows.exchange.reply =
        Some((Subject::Sense, Ok("2\r\nOlthoi\r\nbanderling\r\n".into())));
    h.frame(&state);
    let names: Vec<&str> =
        h.ui.windows
            .sense
            .names
            .iter()
            .map(|(n, _)| n.as_str())
            .collect();
    assert_eq!(names, ["Banderling", "Olthoi"]);
    let now = h.ui.time;
    assert_eq!(
        h.ui.windows.exchange.note(Subject::Sense, now),
        Some("Imported 1 name.")
    );
    assert!(h.ui.windows.exchange.requests.is_empty());
    let _ = FileRequest::Import(Subject::Sense, &["txt"]);
}

#[test]
fn a_name_typed_in_chat_is_looked_for_at_once_and_none_opens_the_sense_tab() {
    let mut h = Harness::new(Default::default());
    let state = near_olthoi();
    h.frame(&state);
    assert_eq!(
        h.ui.windows.sense_command("Olthoi Soldier", None, 0.0),
        "Added Olthoi Soldier to your Sense list."
    );
    assert!(!h.ui.windows.is_open(WindowId::Journal));
    let told = h.frame(&state).requests;
    assert!(
        told.iter().any(|r| matches!(
            r,
            UiRequest::DisplayChatText { text, .. } if text.contains("Olthoi Soldier")
        )),
        "{told:?}"
    );
    // With no name the tab opens, and stays open when typed again.
    for _ in 0..2 {
        assert_eq!(h.ui.windows.sense_command("", None, 0.0), "");
        h.frame(&state);
        assert!(h.ui.windows.is_open(WindowId::Journal));
        assert_eq!(h.ui.windows.journal_page(), JournalTab::Sense);
    }
}

#[test]
fn a_name_typed_in_chat_is_refused_where_the_world_turns_sense_off() {
    use pyreal_plugin_api::{FeatureRule, WorldPolicy};
    let mut h = Harness::new(Default::default());
    let mut state = near_olthoi();
    let mut policy = WorldPolicy::published(std::collections::BTreeMap::new());
    policy.features.insert("sense".into(), FeatureRule::Deny);
    state.world_policy = std::sync::Arc::new(policy);
    h.frame(&state);
    let why = state.feature_refusal("sense");
    assert!(why.is_some());
    for typed in ["Olthoi", ""] {
        let said = h.ui.windows.sense_command(typed, why.clone(), 0.0);
        assert_eq!(Some(said), why, "{typed:?}");
    }
    assert!(h.ui.windows.sense.names.is_empty());
    assert!(!h.ui.windows.is_open(WindowId::Journal));
}
