//! DreamWeave is asked of the account's characters at each character list, and no other world is.
//! Its fellowship rules come with its world name.

use pyreal_client_net::client_session::SessionEvent;
use pyreal_primitives::ObjectId;
use pyreal_protocol::login::{CharacterIdentity, LoginCharacterSet};
use pyreal_protocol::Opcode;

use super::*;
use crate::dreamweave_characters::{ASK, REPLY};

fn list() -> SessionEvent {
    SessionEvent::CharacterSet(Box::new(LoginCharacterSet {
        characters: vec![CharacterIdentity {
            gid: ObjectId(7),
            name: "Cora".into(),
            seconds_greyed_out: 0,
        }],
        account: "builder".into(),
        ..LoginCharacterSet::default()
    }))
}

fn world(name: &str) -> SessionEvent {
    SessionEvent::WorldInfo {
        name: name.into(),
        connections: 0,
        max_connections: 0,
    }
}

fn reply() -> SessionEvent {
    let json = r#"{"v":1,"enabled":true,"characters":[{"guid":7,"level":47,"heritage":2,
        "town":"Shoushi","indoors":false,"last_played_unix":5,"look":null}]}"#;
    let mut blob: Vec<u8> = [REPLY, 1, u32::try_from(json.len()).unwrap()]
        .iter()
        .flat_map(|n| n.to_le_bytes())
        .collect();
    blob.extend(json.as_bytes());
    SessionEvent::UiEvent {
        opcode: Opcode(REPLY),
        blob,
    }
}

/// How often the characters were asked after in a frame of `events`.
fn asks(app: &mut App<NullShell>, events: Vec<SessionEvent>) -> usize {
    app.process_logon_event_queue(&mut NullShell, events);
    let sent = app.link.as_mut().unwrap().net.session.take_sent();
    let ask = ASK.to_le_bytes();
    sent.iter().filter(|b| b[..] == ask).count()
}

#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn dreamweave_is_asked_at_each_character_list_and_another_world_never() {
    let folder = pyreal_dat::testing::ScratchDir::new("dreamweave-characters").expect("scratch");
    let mut app = app_over_profile(&folder.path().join("UserPreferences.ini"));
    app.cfg.known_servers = vec![crate::known_servers::ServerIdentity {
        id: "dreamweave".into(),
        name: "DreamWeave".into(),
        hosts: Vec::new(),
        world_names: vec!["DreamWeave".into()],
    }];
    let net = crate::net::ClientNetwork::new("127.0.0.1", 9000, "builder", "password", 1)
        .expect("an endpoint");
    assert!(app.attach_replay_network(net).is_ok());
    app.link.as_mut().unwrap().net.session.keep_sent(true);

    assert_eq!(asks(&mut app, vec![list(), world("Elsewhere")]), 0);
    assert_eq!(asks(&mut app, vec![reply()]), 0);
    assert!(app.host_state.served_details.is_empty());
    // The list comes before the world's name, in one frame or two.
    assert_eq!(asks(&mut app, vec![list(), world("DreamWeave")]), 1);
    assert_eq!(asks(&mut app, vec![reply()]), 0);
    let d = &app.host_state.served_details[0];
    assert_eq!((d.id, d.level), (ObjectId(7), 47));
    assert_eq!(d.town.as_deref(), Some("Shoushi"));
    // And again at the list that follows a log-off.
    assert_eq!(asks(&mut app, vec![list()]), 1);
}

#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn dreamweave_s_fellowship_rules_come_with_its_world_name_and_stay_for_the_next_character() {
    use pyreal_rules::fellowship::Rules;
    let folder = pyreal_dat::testing::ScratchDir::new("dreamweave-fellowship").expect("scratch");
    let mut app = app_over_profile(&folder.path().join("UserPreferences.ini"));
    app.cfg.known_servers = vec![crate::known_servers::ServerIdentity {
        id: "dreamweave".into(),
        name: "DreamWeave".into(),
        hosts: Vec::new(),
        world_names: vec!["DreamWeave".into()],
    }];
    let net = crate::net::ClientNetwork::new("127.0.0.1", 9000, "builder", "password", 1)
        .expect("an endpoint");
    assert!(app.attach_replay_network(net).is_ok());
    app.process_logon_event_queue(&mut NullShell, vec![world("Elsewhere")]);
    assert_eq!(app.objects.world.fellowship_rules, Rules::RETAIL);
    app.process_logon_event_queue(&mut NullShell, vec![world("DreamWeave")]);
    let dreamweave = crate::known_servers::DREAMWEAVE_FELLOWSHIP;
    assert_eq!(app.objects.world.fellowship_rules, dreamweave);
    app.objects.end_session();
    assert_eq!(app.objects.world.fellowship_rules, dreamweave);
}
