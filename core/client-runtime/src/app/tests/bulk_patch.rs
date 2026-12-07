//! The patch stream as the frame loop applies it (CD-044): its records wait for the world's
//! manifest, and a frame applies only its share of them; a stream whose manifest never comes is
//! declined a minute after it has brought all it can. A manifest overtaken by the start of the
//! patch still deletes what it names, whichever way the records come.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use pyreal_client_contract::pregame::DddEvent as UiDdd;
use pyreal_client_net::client_session::{DddEvent, SessionEvent};
use pyreal_dat::RetailDatStore;
use pyreal_primitives::DataId;
use pyreal_protocol::admin::{
    DddBeginDdd, DddBulkDecline, DddData, DddDataPart, DddEndDdd, DddInterrogation,
    DddOverlayManifest, OverlayFileManifest, OverlayRecord, PatchRevision,
};
use pyreal_protocol::Message;

use super::*;

/// The most one wait may take: a guard against a hang, never the expected time.
const GUARD: Duration = Duration::from_secs(60);
/// The first of the pictures the tests' world adds.
const FIRST: u32 = 0x0600_E000;

fn retail_store() -> Arc<RetailDatStore> {
    Arc::new(pyreal_dat::testing::open_store().unwrap_or_else(|| {
        panic!(
            "the retail dats are this test's oracle and they are not under {}",
            pyreal_dat::testing::dat_dir().display()
        )
    }))
}

/// A scripted run with no interface, keeping the world's records in an overlay at `folder`.
fn app(store: &Arc<RetailDatStore>, settings: &Path, folder: PathBuf) -> App<NullShell> {
    let cfg = Config {
        headless: true,
        frames: None,
        connect: false,
        sound: false,
        host: "127.0.0.1".into(),
        port: 9000,
        account: "builder".into(),
        vg_password: "password".into(),
        enter_world: true,
        start_char: "Builder".into(),
        preferences_file: settings.join("UserPreferences.ini"),
        dat_dir: PathBuf::from("a directory that does not exist"),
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
    let net = crate::net::ClientNetwork::new("127.0.0.1", 9000, "builder", "password", 1)
        .expect("an endpoint");
    assert!(app.attach_replay_network(net).is_ok());
    if let Some(link) = app.link.as_mut() {
        link.net.session.keep_sent(true);
    }
    app
}

/// What the client sent since the last look, each `[opcode][body]`.
fn sent(app: &mut App<NullShell>) -> Vec<Vec<u8>> {
    app.link
        .as_mut()
        .map(|l| l.net.session.take_sent())
        .unwrap_or_default()
}

fn opcode(blob: &[u8]) -> u32 {
    u32::from_le_bytes(blob[..4].try_into().unwrap())
}

/// The client's sends that are `0xF7EA`.
fn ends(sent: &[Vec<u8>]) -> usize {
    sent.iter()
        .filter(|b| opcode(b) == DddEndDdd::OPCODE.0)
        .count()
}

/// The stream declines among `sent`.
fn declines(sent: &[Vec<u8>]) -> Vec<DddBulkDecline> {
    sent.iter()
        .filter(|b| opcode(b) == DddBulkDecline::OPCODE.0)
        .map(|b| pyreal_protocol::read_body(&b[4..]).expect("a decline"))
        .collect()
}

/// One frame of the server's `events`.
fn frame(app: &mut App<NullShell>, events: Vec<DddEvent>) {
    let events = events.into_iter().map(SessionEvent::Ddd).collect();
    app.process_logon_event_queue(&mut NullShell, events);
    // Every `0xF7E2` record waiting is applied, over as many frames' shares as it takes.
    while !app.waiting_records.is_empty() {
        app.apply_waiting_records();
    }
}

/// The world the tests' server patches: `n` pictures after [`FIRST`], over the player's portal.
fn world(store: &RetailDatStore, n: u32) -> (DddOverlayManifest, DddBeginDdd, Vec<DddData>) {
    let records: Vec<DddData> = (0..n)
        .map(|i| {
            let data = vec![u8::try_from(i % 251).unwrap(); 64 + i as usize];
            DddData {
                dat_file_type: 0,
                dat_file_id: 1,
                resource_type: 6,
                resource_id: FIRST + i,
                iteration: 1,
                compressed: 0,
                version: 1,
                data_size: u32::try_from(data.len() + 4).unwrap(),
                data,
            }
        })
        .collect();
    let manifest = DddOverlayManifest {
        world_key: "a streamed world".into(),
        total_bytes: 0,
        files: vec![OverlayFileManifest {
            dat_file_type: 0,
            dat_file_id: 1,
            base_name: "client_portal.dat".into(),
            base_fingerprint: pyreal_dat::overlay::fingerprint(store.portal()),
            base_records: None,
            base_iterations: 0,
            exact_iterations: false,
            revisions: Vec::new(),
            records: records
                .iter()
                .map(|d| OverlayRecord {
                    id: d.resource_id,
                    iteration: 1,
                    size: u32::try_from(d.data.len()).unwrap(),
                    sha256: pyreal_dat::overlay::record_hash(&d.data),
                })
                .collect(),
            tombstones: Vec::new(),
        }],
        part: None,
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
            ids_to_download: records.iter().map(|d| d.resource_id).collect(),
            ids_to_purge: Vec::new(),
        }],
    };
    (manifest, begin, records)
}

/// A stand-in stream server: on the client's hello it sends each of `records` and the end.
fn serve(records: &[DddData]) -> (SocketAddr, std::thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let frames: Vec<Vec<u8>> = records
        .iter()
        .map(|d| {
            let body = pyreal_protocol::write_body(d).unwrap();
            let mut f = u32::try_from(body.len()).unwrap().to_le_bytes().to_vec();
            f.extend_from_slice(&body);
            f
        })
        .collect();
    let server = std::thread::spawn(move || {
        let (mut s, _) = listener.accept().unwrap();
        let mut hello = [0u8; 24];
        s.read_exact(&mut hello).unwrap();
        for f in &frames {
            s.write_all(f).unwrap();
        }
        s.write_all(&0u32.to_le_bytes()).unwrap();
    });
    (addr, server)
}

/// Open the stream to `records`' server, and wait until it has read every one of them.
fn streamed(app: &mut App<NullShell>, records: &[DddData]) {
    let (addr, server) = serve(records);
    app.bulk = Some(crate::bulk_patch::BulkDownload::start(addr, [5; 16]).expect("the stream"));
    server.join().unwrap();
    let bytes: usize = records.iter().map(|d| d.data.len()).sum();
    let since = Instant::now();
    while app.bulk.as_ref().is_some_and(|b| b.queued() < bytes) {
        assert!(since.elapsed() < GUARD, "the stream brings its records");
        std::thread::yield_now();
    }
}

/// The records the patch screen was told of since the last look.
fn downloaded(app: &mut App<NullShell>) -> usize {
    std::mem::take(&mut app.pending_ddd)
        .iter()
        .filter(|e| matches!(e, UiDdd::DataDownloaded { .. }))
        .count()
}

/// The stream's records that arrive before the world's manifest are not applied: they wait,
/// however many frames go by, and are applied once it is in. The patch then completes with every
/// record in the world's overlay and nothing refused.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn a_streamed_patch_whose_manifest_comes_after_the_stream_waits_for_it_and_is_kept() {
    let store = retail_store();
    let scratch = pyreal_dat::testing::ScratchDir::new("bulk-late-manifest").expect("scratch");
    let (manifest, begin, records) = world(&store, 40);
    let settings = scratch.path().join("settings");
    std::fs::create_dir_all(&settings).unwrap();
    let mut app = app(&store, &settings, scratch.path().join("overlay"));
    frame(
        &mut app,
        vec![DddEvent::Interrogation(DddInterrogation::default())],
    );
    // The begin and the stream come; the manifest, sent ahead of them, is still on its way.
    frame(&mut app, vec![DddEvent::Begin(begin)]);
    let _ = downloaded(&mut app);
    streamed(&mut app, &records);
    for _ in 0..5 {
        app.apply_bulk_records();
        assert_eq!(
            downloaded(&mut app),
            0,
            "nothing is applied before the manifest"
        );
    }

    frame(
        &mut app,
        vec![DddEvent::OverlayManifest(Box::new(manifest))],
    );
    let mut applied = 0;
    let since = Instant::now();
    while app.bulk.is_some() {
        assert!(since.elapsed() < GUARD, "the stream is applied");
        app.apply_bulk_records();
        applied += downloaded(&mut app);
    }
    assert_eq!(applied, records.len());
    assert_eq!(app.ddd().pending(), 0, "every record is applied");
    frame(&mut app, vec![DddEvent::End]);
    assert!(app.host_state().patch_finished);
    assert_eq!(app.world_refused(), None, "{:?}", app.ddd().notices());
    for d in &records {
        assert_eq!(
            app.store.read_portal(DataId(d.resource_id)).unwrap(),
            d.data,
            "{:#010X}",
            d.resource_id
        );
    }
}

/// The client with the world's manifest and the patch's start in, its patch clock moving a
/// millisecond at each look and its share of a frame `share_ms`.
fn begun(
    store: &Arc<RetailDatStore>,
    scratch: &Path,
    name: &str,
    manifest: &DddOverlayManifest,
    begin: &DddBeginDdd,
    share_ms: u64,
) -> App<NullShell> {
    let settings = scratch.join(format!("{name}-settings"));
    std::fs::create_dir_all(&settings).unwrap();
    let mut app = app(store, &settings, scratch.join(name));
    let ticks = Arc::new(AtomicU64::new(0));
    app.patch_clock = crate::bulk_patch::WorkClock::new(move || {
        Duration::from_millis(ticks.fetch_add(1, Ordering::Relaxed))
    });
    app.patch_share = Duration::from_millis(share_ms);
    frame(
        &mut app,
        vec![DddEvent::Interrogation(DddInterrogation::default())],
    );
    frame(
        &mut app,
        vec![
            DddEvent::OverlayManifest(Box::new(manifest.clone())),
            DddEvent::Begin(begin.clone()),
        ],
    );
    let _ = downloaded(&mut app);
    let _ = sent(&mut app);
    app
}

/// Behaviour: net.dat-patch.records-that-come-one-at-a-time-are-applied-a-frame-share-at-a-time
/// Records that come as `0xF7E2`s wait for the frame's share of the patch: ten taken in at once
/// are applied three a frame with a 3 ms share and a clock that moves a millisecond at each look,
/// each told to the patch screen, and the end request goes once, after the last. Another of the
/// patch's messages that comes while records wait (the server's end, here) has them all applied
/// first, as each was when it came.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn records_that_come_one_at_a_time_are_applied_a_frames_share_at_a_time() {
    let store = retail_store();
    let scratch = pyreal_dat::testing::ScratchDir::new("records-frame-share").expect("scratch");
    let (manifest, begin, records) = world(&store, 10);
    // The client takes in `records`, all in one batch of the frame's messages, and `then`.
    let taken_in = |name: &str, then: Vec<DddEvent>| {
        let mut app = begun(&store, scratch.path(), name, &manifest, &begin, 3);
        let events = records
            .iter()
            .map(|r| DddEvent::Data(Box::new(r.clone())))
            .chain(then)
            .map(SessionEvent::Ddd)
            .collect();
        app.process_logon_event_queue(&mut NullShell, events);
        app
    };
    let ends = |app: &mut App<NullShell>| {
        sent(app)
            .iter()
            .filter(|b| opcode(b) == DddEndDdd::OPCODE.0)
            .count()
    };

    let mut app = taken_in("a-backlog", Vec::new());
    assert_eq!(
        app.waiting_records.len(),
        10,
        "nothing is applied as they come"
    );
    assert_eq!(app.ddd().pending(), 10);
    let mut per_frame = Vec::new();
    let mut ended = Vec::new();
    while !app.waiting_records.is_empty() {
        app.apply_waiting_records();
        per_frame.push(downloaded(&mut app));
        ended.push(ends(&mut app));
    }
    assert_eq!(
        per_frame,
        [3, 3, 3, 1],
        "three a frame, the last frame what is left"
    );
    assert_eq!(
        ended,
        [0, 0, 0, 1],
        "the end request goes after the last record"
    );
    assert_eq!(app.ddd().pending(), 0, "every record is applied");

    // The server's end behind them: they are applied before it.
    let mut app = taken_in("an-end-behind", vec![DddEvent::End]);
    assert!(app.waiting_records.is_empty());
    assert_eq!(app.ddd().pending(), 0);
    assert_eq!(downloaded(&mut app), 10);
}

/// Behaviour: net.dat-patch.records-that-come-one-at-a-time-are-applied-a-frame-share-at-a-time
/// A record joined from parts waits its turn with the others: between two records that come
/// whole, its parts join it in the waiting records in the order it came, one is applied a frame
/// with a share that lasts one look, and the patch screen is told its bytes once, part by part as
/// the parts came, never again when it is applied.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn a_record_joined_from_parts_waits_its_turn_with_the_others() {
    let store = retail_store();
    let scratch = pyreal_dat::testing::ScratchDir::new("parts-wait-their-turn").expect("scratch");
    let (manifest, begin, records) = world(&store, 3);
    let mut app = begun(&store, scratch.path(), "overlay", &manifest, &begin, 1);
    let _ = std::mem::take(&mut app.pending_ddd);
    // The middle record in two parts, between the other two whole.
    let body = pyreal_protocol::write_body(&records[1]).unwrap();
    let half = body.len() / 2;
    let halves = [&body[..half], &body[half..]];
    let parts = halves.iter().zip(0u32..).map(|(bytes, index)| {
        DddEvent::DataPart(Box::new(DddDataPart {
            dat_file_type: 0,
            dat_file_id: 1,
            resource_id: records[1].resource_id,
            index,
            count: 2,
            bytes: bytes.to_vec(),
        }))
    });
    let events = std::iter::once(DddEvent::Data(Box::new(records[0].clone())))
        .chain(parts)
        .chain(std::iter::once(DddEvent::Data(Box::new(
            records[2].clone(),
        ))))
        .map(SessionEvent::Ddd)
        .collect();
    app.process_logon_event_queue(&mut NullShell, events);
    let told = |app: &mut App<NullShell>| -> Vec<u64> {
        std::mem::take(&mut app.pending_ddd)
            .into_iter()
            .filter_map(|e| match e {
                UiDdd::DataDownloaded { bytes } => Some(bytes),
                _ => None,
            })
            .collect()
    };
    assert_eq!(
        app.waiting_records
            .iter()
            .map(|w| (w.record.resource_id, w.joined))
            .collect::<Vec<_>>(),
        records
            .iter()
            .zip([false, true, false])
            .map(|(r, joined)| (r.resource_id, joined))
            .collect::<Vec<_>>(),
        "in the order they came"
    );
    let as_parts = told(&mut app);
    assert_eq!(as_parts, [half as u64, (body.len() - half) as u64]);
    let mut pending = Vec::new();
    let mut applied = Vec::new();
    while !app.waiting_records.is_empty() {
        app.apply_waiting_records();
        pending.push(app.ddd().pending());
        applied.push(told(&mut app));
    }
    assert_eq!(pending, [2, 1, 0], "one a frame");
    assert_eq!(
        applied,
        [
            vec![records[0].data.len() as u64],
            vec![],
            vec![records[2].data.len() as u64]
        ],
        "the joined record's bytes are told once, by its parts"
    );
}

/// A frame applies the stream's records only for its share of the frame, by the clock it is
/// given, and at least one: with every record already read and a clock that moves a millisecond
/// at each look, a 3 ms share applies three records a frame until none are left.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn a_streamed_patch_is_applied_a_frames_share_at_a_time() {
    let store = retail_store();
    let scratch = pyreal_dat::testing::ScratchDir::new("bulk-frame-share").expect("scratch");
    let (manifest, begin, records) = world(&store, 10);
    let settings = scratch.path().join("settings");
    std::fs::create_dir_all(&settings).unwrap();
    let mut app = app(&store, &settings, scratch.path().join("overlay"));
    let ticks = Arc::new(AtomicU64::new(0));
    let clock = Arc::clone(&ticks);
    app.patch_clock = crate::bulk_patch::WorkClock::new(move || {
        Duration::from_millis(clock.fetch_add(1, Ordering::Relaxed))
    });
    app.patch_share = Duration::from_millis(3);
    frame(
        &mut app,
        vec![DddEvent::Interrogation(DddInterrogation::default())],
    );
    frame(
        &mut app,
        vec![
            DddEvent::OverlayManifest(Box::new(manifest)),
            DddEvent::Begin(begin),
        ],
    );
    let _ = downloaded(&mut app);
    streamed(&mut app, &records);
    let mut per_frame = Vec::new();
    let since = Instant::now();
    while app.bulk.is_some() {
        assert!(since.elapsed() < GUARD, "the stream is applied");
        app.apply_bulk_records();
        per_frame.push(downloaded(&mut app));
    }
    // A frame that found the stream's end not yet in applies none.
    per_frame.retain(|&n| n > 0);
    assert_eq!(
        per_frame,
        [3, 3, 3, 1],
        "three a frame, the last frame what is left"
    );
    assert_eq!(app.ddd().pending(), 0, "every record is applied");
}

/// A stream that has brought every record while the world's manifest has not come waits for it
/// for a minute by the patch's clock, applying nothing; then it is declined with every record
/// still pending, the server sends them as `0xF7E2`s, and the patch completes with them in the
/// world's overlay.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn a_streamed_patch_whose_manifest_never_comes_is_declined_a_minute_after_the_stream_has_all_it_can_bring(
) {
    let store = retail_store();
    let scratch = pyreal_dat::testing::ScratchDir::new("bulk-lost-manifest").expect("scratch");
    let (_manifest, begin, records) = world(&store, 12);
    let settings = scratch.path().join("settings");
    std::fs::create_dir_all(&settings).unwrap();
    let mut app = app(&store, &settings, scratch.path().join("overlay"));
    let millis = Arc::new(AtomicU64::new(0));
    let clock = Arc::clone(&millis);
    app.patch_clock = crate::bulk_patch::WorkClock::new(move || {
        Duration::from_millis(clock.load(Ordering::Relaxed))
    });
    frame(
        &mut app,
        vec![DddEvent::Interrogation(DddInterrogation::default())],
    );
    let _ = sent(&mut app);
    // The begin and the stream come; the manifest, sent ahead of them, never does.
    frame(&mut app, vec![DddEvent::Begin(begin)]);
    let _ = downloaded(&mut app);
    streamed(&mut app, &records);
    let since = Instant::now();
    while !app
        .bulk
        .as_ref()
        .is_some_and(crate::bulk_patch::BulkDownload::held_up)
    {
        assert!(
            since.elapsed() < GUARD,
            "the stream brings every record and ends"
        );
        std::thread::yield_now();
    }

    // A minute by the patch's clock, less a millisecond: still waiting, nothing applied or sent.
    for at in [0, 1_000, 30_000, 59_999] {
        millis.store(at, Ordering::Relaxed);
        app.apply_bulk_records();
        assert!(app.bulk.is_some(), "{at} ms: the stream waits");
        assert_eq!(downloaded(&mut app), 0, "{at} ms: nothing is applied");
        assert!(
            declines(&sent(&mut app)).is_empty(),
            "{at} ms: nothing is declined"
        );
    }

    // The minute is up: declined with every record, none of them applied.
    millis.store(60_000, Ordering::Relaxed);
    app.apply_bulk_records();
    assert!(app.bulk.is_none(), "the stream is done with");
    let mut named: Vec<(u32, u32, u32)> = declines(&sent(&mut app))
        .into_iter()
        .flat_map(|d| d.pending)
        .collect();
    named.sort_unstable();
    let want: Vec<(u32, u32, u32)> = records.iter().map(|d| (0, 1, d.resource_id)).collect();
    assert_eq!(named, want, "every record, once");
    assert_eq!(downloaded(&mut app), 0);

    // The server sends them the old way, and the patch completes.
    frame(
        &mut app,
        records
            .iter()
            .map(|d| DddEvent::Data(Box::new(d.clone())))
            .collect(),
    );
    assert_eq!(ends(&sent(&mut app)), 1, "the client ends the patch");
    frame(&mut app, vec![DddEvent::End]);
    assert!(app.host_state().patch_finished);
    assert_eq!(app.world_refused(), None, "{:?}", app.ddd().notices());
    for d in &records {
        assert_eq!(
            app.store.read_portal(DataId(d.resource_id)).unwrap(),
            d.data,
            "{:#010X}",
            d.resource_id
        );
    }
}

/// A patch that only deletes, whose manifest is overtaken by its `0xF7E7`: sent in parts on either
/// side of it, the client's `0xF7EA` waits for the last part, and the records it names read no
/// more once the patch ends; sent whole after the patch's end, the records go when it comes, and
/// the files are read again.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn a_manifest_that_comes_after_the_start_of_the_patch_still_deletes_what_it_names() {
    use pyreal_protocol::admin::{ManifestPart, OverlayTombstone};
    let store = retail_store();
    let scratch = pyreal_dat::testing::ScratchDir::new("late-manifest-deletions").expect("scratch");
    let (mut manifest, begin, _) = world(&store, 0);
    let iteration = begin.revisions[0].iteration;
    let gone: Vec<DataId> = store
        .portal()
        .iter_ids()
        .filter(|id| id.raw() >> 24 == 0x06)
        .take(2)
        .collect();
    let tombstone = |id: DataId| OverlayTombstone {
        id: id.raw(),
        mask: 0,
        iteration,
    };
    manifest.files[0].revisions = vec![iteration];
    manifest.files[0].tombstones = gone.iter().copied().map(tombstone).collect();
    let mut parts = [manifest.clone(), manifest.clone()];
    parts[0].files[0].tombstones.truncate(1);
    parts[1].files[0].revisions.clear();
    parts[1].files[0].tombstones.remove(0);
    for (index, p) in (0..).zip(&mut parts) {
        p.part = Some(ManifestPart { index, count: 2 });
    }
    let readable = |app: &App<NullShell>| -> Vec<bool> {
        gone.iter()
            .map(|id| app.store.read_portal(*id).is_ok())
            .collect()
    };
    let of = |m: &DddOverlayManifest| DddEvent::OverlayManifest(Box::new(m.clone()));

    for late in [false, true] {
        let tag = if late { "after-the-end" } else { "in-parts" };
        let settings = scratch.path().join(format!("{tag}-settings"));
        std::fs::create_dir_all(&settings).unwrap();
        let mut app = app(&store, &settings, scratch.path().join(tag));
        frame(
            &mut app,
            vec![DddEvent::Interrogation(DddInterrogation::default())],
        );
        sent(&mut app);
        assert_eq!(readable(&app), [true, true], "{tag}: the base holds both");
        if late {
            frame(&mut app, vec![DddEvent::Begin(begin.clone())]);
            assert_eq!(ends(&sent(&mut app)), 1, "{tag}: nothing to download");
            frame(&mut app, vec![DddEvent::End]);
            assert!(app.host_state().patch_finished, "{tag}");
            assert_eq!(readable(&app), [true, true], "{tag}: before the manifest");
            frame(&mut app, vec![of(&manifest)]);
        } else {
            frame(
                &mut app,
                vec![of(&parts[1]), DddEvent::Begin(begin.clone())],
            );
            assert_eq!(ends(&sent(&mut app)), 0, "{tag}: the 0xF7EA waits");
            frame(&mut app, vec![of(&parts[0])]);
            assert_eq!(ends(&sent(&mut app)), 1, "{tag}: the last part sends it");
            frame(&mut app, vec![DddEvent::End]);
            assert!(app.host_state().patch_finished, "{tag}");
        }
        assert_eq!(
            app.world_refused(),
            None,
            "{tag}: {:?}",
            app.ddd().notices()
        );
        assert_eq!(readable(&app), [false, false], "{tag}: both are deleted");
    }
}

/// A patch whose manifest was sent in parts and one never comes: the client's `0xF7EA` waits for
/// it a minute by the patch's clock, then goes, and the patch ends without the deletions the
/// manifest names, so the player is not left on the patch screen.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn a_patch_whose_manifest_part_never_comes_ends_a_minute_later() {
    use pyreal_protocol::admin::{ManifestPart, OverlayTombstone};
    let store = retail_store();
    let scratch = pyreal_dat::testing::ScratchDir::new("stalled-manifest-parts").expect("scratch");
    let (mut manifest, begin, _) = world(&store, 0);
    let iteration = begin.revisions[0].iteration;
    let gone = store
        .portal()
        .iter_ids()
        .find(|id| id.raw() >> 24 == 0x06)
        .expect("a picture");
    manifest.files[0].revisions = vec![iteration];
    manifest.files[0].tombstones = vec![OverlayTombstone {
        id: gone.raw(),
        mask: 0,
        iteration,
    }];
    // The second of two parts; the first never comes.
    manifest.part = Some(ManifestPart { index: 1, count: 2 });
    let settings = scratch.path().join("settings");
    std::fs::create_dir_all(&settings).unwrap();
    let mut app = app(&store, &settings, scratch.path().join("overlay"));
    let millis = Arc::new(AtomicU64::new(0));
    let clock = Arc::clone(&millis);
    app.patch_clock = crate::bulk_patch::WorkClock::new(move || {
        Duration::from_millis(clock.load(Ordering::Relaxed))
    });
    frame(
        &mut app,
        vec![DddEvent::Interrogation(DddInterrogation::default())],
    );
    sent(&mut app);
    frame(
        &mut app,
        vec![
            DddEvent::OverlayManifest(Box::new(manifest)),
            DddEvent::Begin(begin),
        ],
    );
    for at in [0, 30_000, 59_999] {
        millis.store(at, Ordering::Relaxed);
        app.end_patch_whose_manifest_stalls();
        assert_eq!(ends(&sent(&mut app)), 0, "{at} ms: the 0xF7EA waits");
    }
    millis.store(60_000, Ordering::Relaxed);
    app.end_patch_whose_manifest_stalls();
    assert_eq!(ends(&sent(&mut app)), 1, "a minute: the 0xF7EA goes");
    millis.store(120_000, Ordering::Relaxed);
    app.end_patch_whose_manifest_stalls();
    assert_eq!(ends(&sent(&mut app)), 0, "once");
    frame(&mut app, vec![DddEvent::End]);
    assert!(app.host_state().patch_finished);
    assert_eq!(app.world_refused(), None, "{:?}", app.ddd().notices());
    assert!(
        app.store.read_portal(gone).is_ok(),
        "the missing part's deletion is not made"
    );
}
