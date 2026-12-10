//! Contracts for the Py handshake (`0x59500000`: `Py_Version`, then `Py_Extensions`).
//! Fixture: synthetic messages; the bytes are the server's own encoding (`pyreal_protocol::extensions`).

use crate::common::session_fixture::*;
use pyreal_client_net::client_session::testing::MockTransport;
use pyreal_client_net::client_session::{DropReason, Session};
use pyreal_protocol::extensions::{
    py_sub, AiFellows, AutomationStatus, CharacterLook, CharacterLooks, DamageDealt, HealthWatch,
    Healths, LootAll, LootAllResult, PyExtensions, PyVersion, ADVOCATE_OFFERS, AI_FELLOWS,
    AUTOMATION_STATUS, CHARACTER_LOOKS, DAMAGE_DEALT, HEALTH_BARS, LOOT_ALL, PY_OLDEST, PY_VERSION,
    QUEST_TIMERS,
};
use pyreal_protocol::PySub;

const PY: u32 = 0x5950_0000;

fn character_select(s: &mut Session<MockTransport>) {
    s.transport
        .deliver_blob(NetQueue::UiQueue, &write_blob(&character_set()).unwrap());
    s.tick(t(0.0));
    s.transport
        .deliver_blob(NetQueue::UiQueue, &write_blob(&character_set()).unwrap());
    s.tick(t(1.0));
}

/// The sub-opcodes of what the session sent, in order.
fn sent_subs(s: &Session<MockTransport>) -> Vec<u16> {
    s.transport
        .sent
        .iter()
        .map(|m| py_sub(&m.payload).expect("a Py message").0)
        .collect()
}

/// The world answers the handshake's version.
fn world_version(s: &mut Session<MockTransport>, version: u32, oldest: u32, at: f64) {
    s.transport.deliver_blob(
        NetQueue::UiQueue,
        &write_blob(&PyVersion { version, oldest }).unwrap(),
    );
    s.tick(t(at));
}

fn answer(s: &mut Session<MockTransport>, names: &[&str], at: f64) {
    let answer = PyExtensions {
        names: names.iter().map(|n| (*n).to_owned()).collect(),
    };
    s.transport
        .deliver_blob(NetQueue::UiQueue, &write_blob(&answer).unwrap());
    s.tick(t(at));
}

/// Character select with a world of this build's Py version answering.
fn agreed(s: &mut Session<MockTransport>) {
    s.offer_extensions(true);
    character_select(s);
    world_version(s, PY_VERSION, PY_OLDEST, 1.5);
}

#[test]
fn a_session_offering_extensions_sends_its_version_then_names_them_once_on_queue_5() {
    let mut s = session();
    s.offer_extensions(true);
    character_select(&mut s);
    assert_eq!(
        s.transport.sent_opcodes(),
        vec![PY, PY],
        "once a connection"
    );
    assert_eq!(sent_subs(&s), vec![0x0000, 0x0001]);
    for sent in &s.transport.sent {
        assert_eq!(sent.queue, NetQueue::ClientCache);
        assert!(!sent.ordered);
    }
    let version: PyVersion = pyreal_protocol::read_checked(&s.transport.sent[0].payload).unwrap();
    assert_eq!(version, PyVersion::OURS);
    assert_eq!((version.version, version.oldest), (1, 1));
    let hello: PyExtensions = pyreal_protocol::read_checked(&s.transport.sent[1].payload).unwrap();
    assert_eq!(
        hello.names,
        [
            AI_FELLOWS,
            ADVOCATE_OFFERS,
            QUEST_TIMERS,
            AUTOMATION_STATUS,
            CHARACTER_LOOKS,
            HEALTH_BARS,
            DAMAGE_DEALT,
            LOOT_ALL
        ]
    );
}

#[test]
fn a_session_not_offering_them_sends_what_retail_sends() {
    let mut s = session();
    character_select(&mut s);
    assert!(s.transport.sent_opcodes().is_empty());
}

#[test]
fn the_world_s_version_and_answer_keep_the_extensions_this_client_knows() {
    let mut s = session();
    agreed(&mut s);
    assert!(s.extensions().is_empty(), "nothing until the world answers");
    answer(&mut s, &["someone_elses", AI_FELLOWS], 2.0);
    assert_eq!(s.extensions(), [AI_FELLOWS]);
    let events: Vec<_> = s.drain_events().collect();
    assert!(events
        .iter()
        .any(|e| matches!(e, SessionEvent::Extensions(ref n) if n == &[AI_FELLOWS])));
    assert!(!events
        .iter()
        .any(|e| matches!(e, SessionEvent::NewerPyrealNeeded)));
}

#[test]
fn a_later_world_that_still_speaks_this_version_is_agreed_with() {
    let mut s = session();
    s.offer_extensions(true);
    character_select(&mut s);
    world_version(&mut s, PY_VERSION + 2, PY_VERSION, 1.5);
    answer(&mut s, &[AI_FELLOWS], 2.0);
    assert_eq!(s.extensions(), [AI_FELLOWS]);
}

#[test]
fn a_world_that_needs_a_newer_client_says_so_once_and_no_extension_is_used() {
    let mut s = session();
    s.offer_extensions(true);
    character_select(&mut s);
    world_version(&mut s, PY_VERSION + 1, PY_VERSION + 1, 1.5);
    // A later version, again: the player is told once.
    world_version(&mut s, PY_VERSION + 1, PY_VERSION + 1, 1.7);
    answer(&mut s, &[AI_FELLOWS, AUTOMATION_STATUS], 2.0);
    let told = s
        .drain_events()
        .filter(|e| matches!(e, SessionEvent::NewerPyrealNeeded))
        .count();
    assert_eq!(told, 1);
    assert!(s.extensions().is_empty());
    assert!(!s.send_automation_status(&buffing()));
}

#[test]
fn a_world_older_than_this_client_speaks_uses_no_extension_and_says_nothing() {
    let mut s = session();
    s.offer_extensions(true);
    character_select(&mut s);
    world_version(&mut s, PY_OLDEST - 1, 0, 1.5);
    answer(&mut s, &[AI_FELLOWS], 2.0);
    assert!(s.extensions().is_empty());
    assert!(!s.drain_events().any(|e| matches!(
        e,
        SessionEvent::NewerPyrealNeeded | SessionEvent::Extensions(_)
    )));
}

#[test]
fn an_answer_without_a_version_first_is_not_taken() {
    let mut s = session();
    s.offer_extensions(true);
    character_select(&mut s);
    answer(&mut s, &[AI_FELLOWS], 2.0);
    assert!(s.extensions().is_empty());
}

#[test]
fn a_sub_opcode_this_client_does_not_know_is_dropped() {
    let mut s = session();
    agreed(&mut s);
    answer(&mut s, &[AI_FELLOWS], 2.0);
    s.drain_events().for_each(drop);
    let mut unknown = PY.to_le_bytes().to_vec();
    unknown.extend([0x34, 0x12, 0, 0, 1, 2, 3, 4]);
    s.transport.deliver_blob(NetQueue::UiQueue, &unknown);
    s.tick(t(3.0));
    let events: Vec<_> = s.drain_events().collect();
    assert!(
        events
            .iter()
            .all(|e| !matches!(e, SessionEvent::UiEvent { .. })),
        "{events:?}"
    );
    assert!(events.iter().any(|e| matches!(
        e,
        SessionEvent::Dropped {
            reason: DropReason::NoHandler,
            ..
        }
    )));
    // A known one goes on to the game layer.
    s.transport.deliver_blob(
        NetQueue::UiQueue,
        &write_blob(&AiFellows::default()).unwrap(),
    );
    s.tick(t(4.0));
    assert!(s.drain_events().any(|e| matches!(
        e,
        SessionEvent::UiEvent { ref blob, .. } if py_sub(blob) == Some(PySub::AI_FELLOWS)
    )));
}

fn buffing() -> AutomationStatus {
    AutomationStatus {
        at_keyboard: true,
        features: vec!["self_buff".to_owned(), "loot".to_owned()],
    }
}

#[test]
fn the_automation_status_goes_on_queue_5_only_to_a_world_that_agreed_to_it() {
    let mut s = session();
    s.offer_extensions(true);
    character_select(&mut s);
    // Asked, and no answer yet: what an ACE world (which drops the handshake) leaves.
    assert!(!s.send_automation_status(&buffing()));
    world_version(&mut s, PY_VERSION, PY_OLDEST, 1.5);
    // An Empyrean from before the message: it answers with the others only.
    answer(&mut s, &[AI_FELLOWS, ADVOCATE_OFFERS], 2.0);
    assert!(!s.send_automation_status(&buffing()));
    assert_eq!(sent_subs(&s), vec![0x0000, 0x0001]);
    answer(&mut s, &[AI_FELLOWS, AUTOMATION_STATUS], 3.0);
    assert!(s.send_automation_status(&buffing()));
    assert_eq!(sent_subs(&s), vec![0x0000, 0x0001, 0x0006]);
    let sent = &s.transport.sent[2];
    assert_eq!(sent.queue, NetQueue::ClientCache);
    assert!(!sent.ordered);
    assert_eq!(sent.payload, write_blob(&buffing()).unwrap());
}

#[test]
fn a_connection_that_never_asked_ignores_an_answer_and_sends_no_status() {
    let mut s = session();
    character_select(&mut s);
    world_version(&mut s, PY_VERSION, PY_OLDEST, 1.5);
    answer(&mut s, &[AUTOMATION_STATUS], 2.0);
    assert!(s.extensions().is_empty(), "not asked, so not taken");
    assert!(!s.send_automation_status(&buffing()));
    assert!(s.transport.sent_opcodes().is_empty());
}

#[test]
fn a_status_an_honest_client_would_not_send_is_not_sent() {
    let mut s = session();
    agreed(&mut s);
    answer(&mut s, &[AUTOMATION_STATUS], 2.0);
    let twice = AutomationStatus {
        at_keyboard: false,
        features: vec!["loot".to_owned(), "loot".to_owned()],
    };
    assert!(!s.send_automation_status(&twice));
    assert_eq!(sent_subs(&s), vec![0x0000, 0x0001]);
}

fn looks() -> CharacterLooks {
    CharacterLooks {
        looks: vec![CharacterLook {
            guid: 0x5000_0001,
            setup: 0x0200_0001,
            motion_table: 0x0900_0001,
            heritage: 1,
            level: 12,
            scale: 1.0,
            desc: pyreal_protocol::types::ObjDesc::default(),
        }],
    }
}

fn looks_events(s: &mut Session<MockTransport>) -> Vec<CharacterLooks> {
    s.drain_events()
        .filter_map(|e| match e {
            SessionEvent::CharacterLooks(m) => Some(*m),
            _ => None,
        })
        .collect()
}

#[test]
fn a_world_that_agreed_to_character_looks_has_them_taken_at_character_select() {
    let mut s = session();
    agreed(&mut s);
    answer(&mut s, &[CHARACTER_LOOKS], 2.0);
    s.drain_events().for_each(drop);
    s.transport
        .deliver_blob(NetQueue::UiQueue, &write_blob(&looks()).unwrap());
    s.tick(t(3.0));
    assert_eq!(looks_events(&mut s), [looks()]);
}

#[test]
fn character_looks_from_a_world_that_did_not_agree_to_them_are_dropped() {
    let mut s = session();
    agreed(&mut s);
    answer(&mut s, &[AI_FELLOWS], 2.0);
    s.transport
        .deliver_blob(NetQueue::UiQueue, &write_blob(&looks()).unwrap());
    s.tick(t(3.0));
    assert!(looks_events(&mut s).is_empty());
}

#[test]
fn nothing_goes_out_at_the_old_opcodes() {
    let mut s = session();
    agreed(&mut s);
    answer(&mut s, &[AUTOMATION_STATUS], 2.0);
    assert!(s.send_automation_status(&buffing()));
    assert!(s
        .transport
        .sent_opcodes()
        .iter()
        .all(|op| !(0xF7F8..=0xF7FE).contains(op)));
}

#[test]
fn the_health_watch_and_loot_all_go_on_queue_5_only_to_a_world_that_agreed_to_each() {
    let mut s = session();
    agreed(&mut s);
    let off = HealthWatch { on: 0 };
    let loot = LootAll {
        request_id: 7,
        container: 0x8000_0100,
        flags: 0,
        items: Vec::new(),
    };
    // An Empyrean from before them: neither goes.
    answer(&mut s, &[AI_FELLOWS], 2.0);
    assert!(!s.send_py(HEALTH_BARS, &off));
    assert!(!s.send_py(LOOT_ALL, &loot));
    answer(&mut s, &[HEALTH_BARS], 3.0);
    assert!(s.send_py(HEALTH_BARS, &off));
    assert!(!s.send_py(LOOT_ALL, &loot), "not agreed");
    answer(&mut s, &[HEALTH_BARS, LOOT_ALL], 4.0);
    assert!(s.send_py(LOOT_ALL, &loot));
    assert_eq!(sent_subs(&s), vec![0x0000, 0x0001, 0x0009, 0x000B]);
    for sent in &s.transport.sent[2..] {
        assert_eq!(sent.queue, NetQueue::ClientCache);
        assert!(!sent.ordered);
    }
    // The fixture's bytes for a watch turned off and for everything in a corpse.
    assert_eq!(
        s.transport.sent[2].payload,
        [0, 0, 0x50, 0x59, 0x09, 0, 0, 0, 0, 0, 0, 0]
    );
    assert_eq!(s.transport.sent[3].payload, write_blob(&loot).unwrap());
}

#[test]
fn healths_damage_and_loot_answers_go_on_to_the_game_layer() {
    let mut s = session();
    agreed(&mut s);
    answer(&mut s, &[HEALTH_BARS, DAMAGE_DEALT, LOOT_ALL], 2.0);
    s.drain_events().for_each(drop);
    for blob in [
        write_blob(&Healths::default()).unwrap(),
        write_blob(&DamageDealt::default()).unwrap(),
        write_blob(&LootAllResult::default()).unwrap(),
    ] {
        s.transport.deliver_blob(NetQueue::UiQueue, &blob);
    }
    s.tick(t(3.0));
    let subs: Vec<_> = s
        .drain_events()
        .filter_map(|e| match e {
            SessionEvent::UiEvent { ref blob, .. } => py_sub(blob),
            _ => None,
        })
        .collect();
    assert_eq!(
        subs,
        [PySub::HEALTHS, PySub::DAMAGE_DEALT, PySub::LOOT_ALL_RESULT]
    );
}
