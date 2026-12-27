//! A log-on asked for while a stock ACE server's patch is still arriving waits for the patch's end,
//! as retail's patch screen holds the player. ACE answers the client's `0xF7EA` only before world
//! entry, so a client that went in first would read what the patch wrote only at its next login.

use std::path::Path;
use std::sync::Arc;

use pyreal_client_contract::pregame::CharacterAction;
use pyreal_client_net::client_session::{DddEvent, SessionEvent};
use pyreal_dat::RetailDatStore;
use pyreal_primitives::{DataId, ObjectId};
use pyreal_protocol::admin::{DddBeginDdd, DddData, DddEndDdd, DddInterrogation, PatchRevision};
use pyreal_protocol::login::{CharacterIdentity, LoginCharacterSet};
use pyreal_protocol::Message;

use super::*;

/// The picture the server's patch adds, and the character the player goes in as.
const PICTURE: u32 = 0x0600_E000;
const GID: ObjectId = ObjectId(0x5000_0001);

fn retail_store() -> Arc<RetailDatStore> {
    Arc::new(pyreal_dat::testing::open_store().unwrap_or_else(|| {
        panic!(
            "the retail dats are this test's oracle and they are not under {}",
            pyreal_dat::testing::dat_dir().display()
        )
    }))
}

/// A client whose player logs in by hand, keeping the world's records in `folder`.
fn app(store: &Arc<RetailDatStore>, settings: &Path, folder: std::path::PathBuf) -> App<NullShell> {
    let cfg = Config {
        headless: true,
        frames: None,
        connect: false,
        sound: false,
        host: "127.0.0.1".into(),
        port: 9040,
        account: "builder".into(),
        vg_password: "password".into(),
        preferences_file: settings.join("UserPreferences.ini"),
        dat_dir: std::path::PathBuf::from("a directory that does not exist"),
        overlay_dat_dir: Some(folder),
        ..Config::default()
    };
    let mut app = App::<NullShell>::bring_up_with_store(
        cfg,
        Some(Arc::clone(store)),
        |_| Ok(Platform::headless(64, 64)),
        |_, _, _, _| Ok(Box::new(crate::present::NullPresentation::new(64, 64))),
    )
    .expect("bring-up");
    let net = crate::net::ClientNetwork::new("127.0.0.1", 9040, "builder", "password", 1)
        .expect("an endpoint");
    assert!(app.attach_replay_network(net).is_ok());
    if let Some(link) = app.link.as_mut() {
        link.net.session.keep_sent(true);
    }
    app
}

/// One frame of the server's `events`, with every record that came applied.
fn frame(app: &mut App<NullShell>, events: Vec<SessionEvent>) {
    app.process_logon_event_queue(&mut NullShell, events);
    while !app.waiting_records.is_empty() {
        app.apply_waiting_records();
    }
}

/// A stock ACE server as far as the end of the patch goes: it takes the client's `0xF7EA` only
/// while no character has asked to go in, and drops it silently after.
#[derive(Default)]
struct Ace {
    entered: bool,
}

impl Ace {
    /// Read what the client sent since the last look; whether a `0xF7EA` among it is answered.
    fn read(&mut self, app: &mut App<NullShell>) -> bool {
        let sent = app
            .link
            .as_mut()
            .map(|l| l.net.session.take_sent())
            .unwrap_or_default();
        let mut answered = false;
        for blob in sent {
            let op = u32::from_le_bytes(blob[..4].try_into().unwrap());
            if op == pyreal_protocol::login::LoginSendEnterWorldRequest::OPCODE.0 {
                self.entered = true;
            } else if op == DddEndDdd::OPCODE.0 && !self.entered {
                answered = true;
            }
        }
        answered
    }
}

#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn a_log_on_during_the_patch_waits_for_its_end_and_the_session_reads_the_patched_records() {
    let store = retail_store();
    let scratch = pyreal_dat::testing::ScratchDir::new("patch-before-entry").expect("scratch");
    let settings = scratch.path().join("settings");
    std::fs::create_dir_all(&settings).unwrap();
    let mut app = app(&store, &settings, scratch.path().join("overlay"));
    let data = vec![7u8; 96];
    let record = DddData {
        dat_file_type: 0,
        dat_file_id: 1,
        resource_type: 6,
        resource_id: PICTURE,
        iteration: 1,
        compressed: 0,
        version: 1,
        data_size: u32::try_from(data.len() + 4).unwrap(),
        data: data.clone(),
    };
    let next = pyreal_dat::overlay::base_iterations(store.portal())
        .last()
        .copied()
        .unwrap_or(0)
        + 1;
    let begin = DddBeginDdd {
        data_expected: 0,
        revisions: vec![PatchRevision {
            dat_file_type: 0,
            dat_file_id: 1,
            iteration: next,
            ids_to_download: vec![PICTURE],
            ids_to_purge: Vec::new(),
        }],
    };
    let set = LoginCharacterSet {
        characters: vec![CharacterIdentity {
            gid: GID,
            name: "Builder".into(),
            seconds_greyed_out: 0,
        }],
        account: "builder".into(),
        ..LoginCharacterSet::default()
    };
    // ACE sends the character list with its question, and its records some seconds after the
    // start of the patch.
    frame(
        &mut app,
        vec![
            SessionEvent::CharacterSet(Box::new(set)),
            SessionEvent::Ddd(DddEvent::Interrogation(DddInterrogation::default())),
            SessionEvent::Ddd(DddEvent::Begin(begin)),
        ],
    );
    let mut ace = Ace::default();
    ace.read(&mut app);
    assert_eq!(
        app.hook_session_facts().phase,
        crate::frame_hook::SessionPhase::Connecting,
        "plugins see no character list while the patch runs"
    );

    // The player asks to go in, as a click on the lobby's card or a plugin can.
    app.run_character_actions(vec![CharacterAction::LogOn(GID)]);
    frame(&mut app, Vec::new());
    ace.read(&mut app);
    assert!(!ace.entered, "the log-on waits for the patch");
    assert_eq!(app.host_state().entered_character, None);

    frame(
        &mut app,
        vec![SessionEvent::Ddd(DddEvent::Data(Box::new(record)))],
    );
    assert!(
        ace.read(&mut app),
        "the client's 0xF7EA comes before any entry, so the server answers it"
    );
    assert!(!ace.entered, "still waiting for the server's answer");

    let reopened = app.store_generation();
    frame(&mut app, vec![SessionEvent::Ddd(DddEvent::End)]);
    assert!(
        app.store_generation() > reopened,
        "the files are read again"
    );
    ace.read(&mut app);
    assert!(ace.entered, "the log-on goes out once the patch has ended");
    assert!(app.host_state().entered_character.is_some());
    assert_eq!(
        app.store.read_portal(DataId(PICTURE)).unwrap(),
        data,
        "the session reads the patched record"
    );
}
