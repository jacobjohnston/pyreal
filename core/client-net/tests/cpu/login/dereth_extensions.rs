//! Contracts for Dereth's extensions handshake (`0xF7F8`).
//! Fixture: synthetic messages; the bytes are the server's own encoding (`pyreal_protocol::extensions`).

use crate::common::session_fixture::*;
use pyreal_client_net::client_session::testing::MockTransport;
use pyreal_client_net::client_session::Session;
use pyreal_protocol::extensions::{
    AutomationStatus, CharacterLook, CharacterLooks, DerethExtensions, ADVOCATE_OFFERS, AI_FELLOWS,
    AUTOMATION_STATUS, CHARACTER_LOOKS, QUEST_TIMERS,
};

fn character_select(s: &mut Session<MockTransport>) {
    s.transport
        .deliver_blob(NetQueue::UiQueue, &write_blob(&character_set()).unwrap());
    s.tick(t(0.0));
    s.transport
        .deliver_blob(NetQueue::UiQueue, &write_blob(&character_set()).unwrap());
    s.tick(t(1.0));
}

#[test]
fn a_session_offering_extensions_names_them_once_on_queue_5_before_entering() {
    let mut s = session();
    s.offer_extensions(true);
    character_select(&mut s);
    assert_eq!(
        s.transport.sent_opcodes(),
        vec![0xF7F8],
        "once a connection"
    );
    assert_eq!(s.transport.sent[0].queue, NetQueue::ClientCache);
    assert!(!s.transport.sent[0].ordered);
    let hello: DerethExtensions =
        pyreal_protocol::read_body(&s.transport.sent[0].payload[4..]).unwrap();
    assert_eq!(
        hello.names,
        [
            AI_FELLOWS,
            ADVOCATE_OFFERS,
            QUEST_TIMERS,
            AUTOMATION_STATUS,
            CHARACTER_LOOKS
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
fn the_world_s_answer_keeps_the_extensions_this_client_knows() {
    let mut s = session();
    s.offer_extensions(true);
    character_select(&mut s);
    assert!(s.extensions().is_empty(), "nothing until the world answers");
    let answer = DerethExtensions {
        names: vec!["someone_elses".into(), AI_FELLOWS.into()],
    };
    s.transport
        .deliver_blob(NetQueue::UiQueue, &write_blob(&answer).unwrap());
    s.tick(t(2.0));
    assert_eq!(s.extensions(), [AI_FELLOWS]);
    assert!(s
        .drain_events()
        .any(|e| matches!(e, SessionEvent::Extensions(ref n) if n == &[AI_FELLOWS])));
}

fn answer(s: &mut Session<MockTransport>, names: &[&str], at: f64) {
    let answer = DerethExtensions {
        names: names.iter().map(|n| (*n).to_owned()).collect(),
    };
    s.transport
        .deliver_blob(NetQueue::UiQueue, &write_blob(&answer).unwrap());
    s.tick(t(at));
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
    // An Empyrean from before the message: it answers with the others only.
    answer(&mut s, &[AI_FELLOWS, ADVOCATE_OFFERS], 2.0);
    assert!(!s.send_automation_status(&buffing()));
    assert_eq!(s.transport.sent_opcodes(), vec![0xF7F8]);
    answer(&mut s, &[AI_FELLOWS, AUTOMATION_STATUS], 3.0);
    assert!(s.send_automation_status(&buffing()));
    assert_eq!(s.transport.sent_opcodes(), vec![0xF7F8, 0xF7FD]);
    let sent = &s.transport.sent[1];
    assert_eq!(sent.queue, NetQueue::ClientCache);
    assert!(!sent.ordered);
    assert_eq!(sent.payload, write_blob(&buffing()).unwrap());
}

#[test]
fn a_connection_that_never_asked_ignores_an_extensions_answer_and_sends_no_status() {
    let mut s = session();
    character_select(&mut s);
    answer(&mut s, &[AUTOMATION_STATUS], 2.0);
    assert!(s.extensions().is_empty(), "not asked, so not taken");
    assert!(!s.send_automation_status(&buffing()));
    assert!(s.transport.sent_opcodes().is_empty());
}

#[test]
fn a_status_an_honest_client_would_not_send_is_not_sent() {
    let mut s = session();
    s.offer_extensions(true);
    character_select(&mut s);
    answer(&mut s, &[AUTOMATION_STATUS], 2.0);
    let twice = AutomationStatus {
        at_keyboard: false,
        features: vec!["loot".to_owned(), "loot".to_owned()],
    };
    assert!(!s.send_automation_status(&twice));
    assert_eq!(s.transport.sent_opcodes(), vec![0xF7F8]);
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
    s.offer_extensions(true);
    character_select(&mut s);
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
    s.offer_extensions(true);
    character_select(&mut s);
    answer(&mut s, &[AI_FELLOWS], 2.0);
    s.transport
        .deliver_blob(NetQueue::UiQueue, &write_blob(&looks()).unwrap());
    s.tick(t(3.0));
    assert!(looks_events(&mut s).is_empty());
}
