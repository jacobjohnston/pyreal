//! A 1999 world's data patch on the screens before the world: its server says how much is coming
//! before the first record, and the update bar fills once, as the records are written.

use std::path::PathBuf;
use std::sync::Arc;

use pyreal_client_contract::pregame::{DddEvent as UiDdd, GamePhase};
use pyreal_primitives::LocalTime;
use pyreal_wire1999::dats::{Begin, BEGIN, RECORD};
use pyreal_wire1999::strings::Writer;

use super::*;

/// The queue the server sends the push on.
const PUSH: u16 = 7;

/// A picture record as the server sends it, its stream in one stored block.
fn record(id: u32, data: &[u8]) -> Vec<u8> {
    let len = u16::try_from(data.len()).unwrap();
    let mut z = vec![0x78, 0x01, 0x01];
    z.extend_from_slice(&len.to_le_bytes());
    z.extend_from_slice(&(!len).to_le_bytes());
    z.extend_from_slice(data);
    z.extend_from_slice(&pyreal_dat::inflate::adler32(data).to_be_bytes());
    let mut w = Writer::new(RECORD);
    w.u32(id)
        .u32(6)
        .u32(u32::try_from(z.len()).unwrap())
        .u32(u32::from(len))
        .bytes(&z)
        .align();
    w.into_inner()
}

/// One frame of the server's `messages`: what the update bar hears, and the phase after it.
fn frame(app: &mut App<NullShell>, messages: &[Vec<u8>]) -> (Vec<UiDdd>, GamePhase) {
    let session = &mut app.link.as_mut().expect("a session").net.session;
    let link = session.transport.link1999_mut().expect("the 1999 wire");
    for m in messages {
        link.translate(PUSH, m);
    }
    session.tick(LocalTime(1.0));
    let events = session.drain_events().collect();
    app.process_logon_event_queue(&mut NullShell, events);
    while !app.waiting_records.is_empty() {
        app.apply_waiting_records();
    }
    app.build_host_state();
    (app.host_state().ddd.clone(), app.host_state().phase.clone())
}

#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn a_1999_patch_fills_the_update_bar_once_as_its_records_come() {
    let store = Arc::new(pyreal_dat::testing::open_store().unwrap_or_else(|| {
        panic!(
            "the retail dats are this test's oracle and they are not under {}",
            pyreal_dat::testing::dat_dir().display()
        )
    }));
    let scratch = pyreal_dat::testing::ScratchDir::new("patch-1999").expect("scratch");
    let mut app = App::<NullShell>::bring_up_with_store(
        Config {
            headless: true,
            frames: None,
            connect: false,
            sound: false,
            preferences_file: scratch.path().join("UserPreferences.ini"),
            dat_dir: PathBuf::from("a directory that does not exist"),
            overlay_dat_dir: Some(scratch.path().join("overlay")),
            ..Config::default()
        },
        Some(Arc::clone(&store)),
        |_| Ok(Platform::headless(64, 64)),
        |_, _, _, _| Ok(Box::new(crate::present::NullPresentation::new(64, 64))),
    )
    .expect("bring-up");
    let held = crate::net::login_iterations(&store);
    let net =
        crate::net::ClientNetwork::new_1999("127.0.0.1", 9030, "demo", "secret", held, "AC1999")
            .expect("an endpoint");
    assert!(app.attach_replay_network(net).is_ok());
    assert_eq!(frame(&mut app, &[]), (Vec::new(), GamePhase::Connecting));

    let begin = Begin {
        portal_iteration: held.0 + 1,
        portal_records: 2,
        cell_iteration: held.1,
        cell_records: 0,
        portal_bytes: 1000,
        cell_bytes: 0,
    }
    .write();
    assert_eq!(BEGIN.to_le_bytes(), begin[..4]);
    assert_eq!(
        frame(&mut app, &[begin.clone(), begin]),
        (
            vec![
                UiDdd::PatchtimeInterrogation,
                UiDdd::PatchtimeBegin { expected: 1000 }
            ],
            GamePhase::Patching
        ),
        "the bar opens before any record"
    );
    assert_eq!(
        frame(&mut app, &[record(0x0600_E000, &[7; 400])]),
        (
            vec![UiDdd::DataDownloaded { bytes: 400 }],
            GamePhase::Patching
        )
    );
    // The last record brings the later start of the patch, which starts no second bar.
    let (heard, _) = frame(&mut app, &[record(0x0600_E001, &[8; 600])]);
    assert_eq!(
        heard,
        [UiDdd::DataDownloaded { bytes: 600 }, UiDdd::PatchtimeEnd]
    );
    assert_eq!(app.world_refused(), None);
}
