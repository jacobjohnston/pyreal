//! A world's published records land while the world is drawn: each batch is laid over the files,
//! and a world built before it is built again from them. The data patch's iterations and the
//! files it writes against are as they were.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use pyreal_dat::RetailDatStore;
use pyreal_physics::source::LandSource as _;
use pyreal_primitives::{DataId, LandblockId};

use super::*;
use crate::ac_overlay::address::Base;
use crate::ac_overlay::manifest::{body_hash, RecordHeader};
use crate::ac_overlay::sync::{FetchBody, Outcome};
use crate::app::published_records::PublishedRecords;

const BLOCK: u16 = 0xA9B4;
const LAND: DataId = DataId(0xA9B4_FFFF);

fn retail_store() -> Arc<RetailDatStore> {
    Arc::new(pyreal_dat::testing::open_store().unwrap_or_else(|| {
        panic!(
            "the retail dats are this test's oracle and they are not under {}",
            pyreal_dat::testing::dat_dir().display()
        )
    }))
}

fn before_a_world(overlay: &std::path::Path) -> App<NullShell> {
    let cfg = Config {
        headless: true,
        connect: false,
        sound: false,
        overlay_dat_dir: Some(overlay.to_path_buf()),
        ..Config::default()
    };
    App::<NullShell>::bring_up_with_store(
        cfg,
        Some(retail_store()),
        |_| Ok(Platform::headless(64, 64)),
        |_, _, _, _| Ok(Box::new(crate::sim_present::SimPresentation::new(64, 64))),
    )
    .expect("bring-up")
}

fn in_the_world(overlay: &std::path::Path) -> App<NullShell> {
    let mut app = before_a_world(overlay);
    app.defer_static_scene(crate::scene::SceneConfig {
        landblock: BLOCK,
        character: true,
        ..crate::scene::SceneConfig::default()
    });
    build_world(&mut app);
    app
}

fn build_world(app: &mut App<NullShell>) {
    let cfg = app.pending_scene.take().expect("a scene armed");
    let store = Arc::clone(&app.store);
    app.present
        .load_world(&store, cfg, &mut app.world)
        .expect("the world builds");
}

fn heights(app: &App<NullShell>) -> Vec<u8> {
    let c = app
        .world
        .as_ref()
        .and_then(|w| w.character.as_ref())
        .expect("a world with a body");
    c.land()
        .landblock(LandblockId(BLOCK))
        .expect("the block's land")
        .height
        .to_vec()
}

/// A fetcher answering with a manifest of `records` at `base`, and each record.
fn publishing(base: &Base, records: &[(DataId, Vec<u8>)]) -> FetchBody {
    let mut pages: HashMap<String, Vec<u8>> = HashMap::new();
    let mut text = String::from("AC-OVERLAY 1\n");
    for (id, payload) in records {
        let header = RecordHeader {
            version: 1,
            iteration: 2079,
        };
        let mut body = header.bytes().to_vec();
        body.extend_from_slice(payload);
        let hash = pyreal_dat::overlay::hex(&body_hash(header, payload));
        text.push_str(&format!(
            "{:08X} 1 2079 {} {hash}\n",
            id.raw(),
            payload.len()
        ));
        pages.insert(base.record_url(id.raw()), body);
    }
    text.push_str(&format!("END {}\n", records.len()));
    pages.insert(base.manifest_url(), text.into_bytes());
    let pages = Arc::new(Mutex::new(pages));
    Arc::new(move |url: &str, _most: u64| {
        pages
            .lock()
            .unwrap()
            .get(url)
            .cloned()
            .ok_or_else(|| "HTTP 404".to_owned())
    })
}

/// Run frames' shares of the sync until it ends.
fn sync_to_the_end(app: &mut App<NullShell>) -> Outcome {
    app.start_published_sync();
    let began = std::time::Instant::now();
    loop {
        assert!(began.elapsed().as_secs() < 60, "the sync hung");
        app.drive_published_records();
        if let Some(outcome) = app.published.as_ref().and_then(|p| p.outcome.clone()) {
            return outcome;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn a_world_drawn_before_its_published_land_arrives_is_built_again_from_it() {
    let scratch = pyreal_dat::testing::ScratchDir::new("published-rebuild").expect("a folder");
    let mut app = in_the_world(&scratch.path().join("overlay"));
    let before = heights(&app);
    let iterations = crate::net::login_iterations(&app.store);
    let generation = app.store_generation();

    // The block's land, every height a step up, published where a retail record is.
    let mut land = app.store.cell().read(LAND).expect("the land record");
    let at = land
        .windows(before.len())
        .position(|w| w == before.as_slice())
        .expect("the record holds the heights the world read");
    for h in &mut land[at..at + before.len()] {
        *h = h.wrapping_add(1);
    }
    let want: Vec<u8> = before.iter().map(|h| h.wrapping_add(1)).collect();
    let base = Base::parse("https://files.example.org/overlay").expect("a base");
    app.fetch_body = Some(publishing(&base, &[(LAND, land.clone())]));
    app.published = Some(PublishedRecords::kept_in(
        base.clone(),
        scratch.path().join("published"),
    ));

    let outcome = sync_to_the_end(&mut app);
    assert_eq!(
        outcome,
        Outcome::Synced {
            fetched: 1,
            dropped: 0,
            failed: 0
        }
    );
    assert!(app.store.has_published());
    assert!(
        app.store_generation() > generation,
        "the readers read again"
    );
    assert_eq!(
        app.published_lays(),
        app.store_generation() - generation,
        "each reopening is told as a batch laid over the same files"
    );
    assert!(
        app.world.is_none(),
        "the world drawn from the old land is let go"
    );
    build_world(&mut app);
    assert_eq!(heights(&app), want, "the world reads the published land");
    // What the client tells a server of its files, and what a data patch is written against,
    // know nothing of it.
    assert_eq!(crate::net::login_iterations(&app.store), iterations);
    assert_ne!(app.store.cell().base().read(LAND).expect("retail's"), land);

    // The files opened again after a data patch still carry it.
    let (reopened, refused) = app.reopen_store_noting();
    assert!(refused.is_none());
    assert_eq!(
        reopened.cell().read(LAND).expect("the published land"),
        land
    );

    // The next session finds it kept and fetches nothing.
    app.published = Some(PublishedRecords::kept_in(
        base,
        scratch.path().join("published"),
    ));
    assert_eq!(sync_to_the_end(&mut app), Outcome::UpToDate);
}

#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn records_another_client_is_writing_are_laid_once_it_has_let_go_of_the_folder() {
    use crate::ac_overlay::sync::{Event, Job, Syncing};
    use std::sync::atomic::{AtomicBool, Ordering};

    let scratch = pyreal_dat::testing::ScratchDir::new("published-shared").expect("a folder");
    let mut app = in_the_world(&scratch.path().join("overlay"));
    let mut land = app.store.cell().read(LAND).expect("the land record");
    *land.last_mut().expect("bytes") ^= 1;
    let base = Base::parse("https://files.example.org/overlay").expect("a base");
    let root = scratch.path().join("published");
    let fetch = publishing(&base, &[(LAND, land.clone())]);

    // Another client on the world is in the middle of its download.
    let open = Arc::new(AtomicBool::new(false));
    let (inner, gate) = (Arc::clone(&fetch), Arc::clone(&open));
    let slow: FetchBody = Arc::new(move |url: &str, most: u64| {
        while url.contains("/rec/") && !gate.load(Ordering::Relaxed) {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        inner(url, most)
    });
    let mut other = Syncing::start(
        Job {
            base: base.clone(),
            root: root.clone(),
            store: (*app.store).clone(),
            fetch: slow,
            hello: None,
        },
        std::time::Duration::ZERO,
    )
    .expect("a sync");
    while !matches!(other.poll(), Some(Event::Planned { .. })) {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }

    // This one logs in: it lays nothing of a folder being written, and its sync waits.
    app.fetch_body = Some(fetch);
    app.published = Some(PublishedRecords::kept_in(base, root));
    assert!(!app.with_published((*app.store).clone()).has_published());
    app.start_published_sync();
    for _ in 0..100 {
        app.drive_published_records();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!(app.published.as_ref().expect("records").outcome.is_none());
    assert!(!app.store.has_published());

    open.store(true, Ordering::Relaxed);
    loop {
        match other.poll() {
            Some(Event::Finished(outcome)) => {
                assert!(matches!(outcome, Outcome::Synced { fetched: 1, .. }));
                break;
            }
            Some(Event::Landed { .. }) => other.laid(),
            _ => std::thread::sleep(std::time::Duration::from_millis(1)),
        }
    }
    // It finds the records kept, asks for none, and lays them.
    assert_eq!(sync_to_the_end(&mut app), Outcome::UpToDate);
    assert!(app.store.has_published());
    assert_eq!(app.store.cell().read(LAND).expect("the land"), land);
}

#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn explore_after_a_session_reads_the_files_without_its_published_records() {
    let scratch = pyreal_dat::testing::ScratchDir::new("published-explore").expect("a folder");
    let mut app = in_the_world(&scratch.path().join("overlay"));
    app.cfg.dat_dir = pyreal_dat::testing::dat_dir();
    let retail = app.store.cell().read(LAND).expect("the land record");
    let mut land = retail.clone();
    *land.last_mut().expect("bytes") ^= 1;
    let base = Base::parse("https://files.example.org/overlay").expect("a base");
    app.fetch_body = Some(publishing(&base, &[(LAND, land.clone())]));
    app.published = Some(PublishedRecords::kept_in(
        base,
        scratch.path().join("published"),
    ));
    assert!(matches!(
        sync_to_the_end(&mut app),
        Outcome::Synced { fetched: 1, .. }
    ));
    assert_eq!(app.store.cell().read(LAND).expect("the land"), land);

    // The session is over, and the same files are explored.
    let mut shell = NullShell;
    app.begin_explore(
        &mut shell,
        &crate::explore::ExploreStart {
            dat_dir: app.cfg.dat_dir.clone(),
            classic_dat_dir: app.cfg.classic_dat_dir.clone(),
            era: None,
            place: None,
        },
    )
    .expect("explore begins");
    assert!(!app.store.has_published(), "the files as installed");
    assert_eq!(app.store.cell().read(LAND).expect("the land"), retail);
    // And files opened again while exploring carry none either.
    assert!(!app.reopen_store_noting().0.has_published());
}

/// The land record of [`BLOCK`] and its neighbours to the north, each with its last byte changed.
fn changed_land(app: &App<NullShell>, n: u32) -> Vec<(DataId, Vec<u8>)> {
    (0..n)
        .map(|k| {
            let id = DataId(LAND.raw() + (k << 16));
            let mut land = app.store.cell().read(id).expect("the land record");
            *land.last_mut().expect("bytes") ^= 1;
            (id, land)
        })
        .collect()
}

#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn records_that_come_while_a_character_is_made_are_laid_once_it_is_done_with() {
    let scratch = pyreal_dat::testing::ScratchDir::new("published-creation").expect("a folder");
    let mut app = before_a_world(&scratch.path().join("overlay"));
    let records = changed_land(&app, 1);
    let base = Base::parse("https://files.example.org/overlay").expect("a base");
    app.fetch_body = Some(publishing(&base, &records));
    app.published = Some(PublishedRecords::kept_in(
        base,
        scratch.path().join("published"),
    ));
    let store = Arc::clone(&app.store);

    app.duties.creating_character = true;
    assert!(matches!(
        sync_to_the_end(&mut app),
        Outcome::Synced { fetched: 1, .. }
    ));
    for _ in 0..3 {
        app.drive_published_records();
    }
    assert_eq!(app.published_lays(), 0, "nothing is laid over the files");
    assert!(
        Arc::ptr_eq(&store, &app.store),
        "the engine keeps its files"
    );
    assert!(app.published.as_ref().expect("records").held());

    app.duties.creating_character = false;
    for _ in 0..3 {
        app.drive_published_records();
    }
    assert_eq!(app.published_lays(), 1, "what was held is laid once");
    assert!(!app.published.as_ref().expect("records").held());
    assert_eq!(
        app.store.cell().read(records[0].0).expect("the land"),
        records[0].1
    );
}

#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn leaving_character_creation_in_the_middle_of_a_sync_lays_what_was_held_with_the_next_record() {
    use crate::app::published_records::BEFORE_WORLD_PACE;
    use std::sync::atomic::{AtomicBool, Ordering};

    let scratch = pyreal_dat::testing::ScratchDir::new("published-leaving").expect("a folder");
    let mut app = before_a_world(&scratch.path().join("overlay"));
    let records = changed_land(&app, 3);
    let base = Base::parse("https://files.example.org/overlay").expect("a base");
    // The first record comes once a batch is due, the others when they are let go.
    let gates: [Arc<AtomicBool>; 2] = Default::default();
    let inner = publishing(&base, &records);
    let urls: Vec<String> = records
        .iter()
        .map(|(id, _)| base.record_url(id.raw()))
        .collect();
    let waits = gates.clone();
    app.fetch_body = Some(Arc::new(move |url: &str, most: u64| {
        match urls.iter().position(|u| u == url) {
            Some(0) => std::thread::sleep(BEFORE_WORLD_PACE + std::time::Duration::from_millis(50)),
            Some(n) => {
                while !waits[n - 1].load(Ordering::Relaxed) {
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
            }
            None => {}
        }
        inner(url, most)
    }));
    app.published = Some(PublishedRecords::kept_in(
        base,
        scratch.path().join("published"),
    ));
    let drive_until = |app: &mut App<NullShell>, done: &dyn Fn(&App<NullShell>) -> bool| {
        let began = std::time::Instant::now();
        while !done(app) {
            assert!(began.elapsed().as_secs() < 60, "the sync hung");
            app.drive_published_records();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    };

    app.duties.creating_character = true;
    app.start_published_sync();
    drive_until(&mut app, &|a| {
        a.published.as_ref().is_some_and(PublishedRecords::held)
    });
    assert_eq!(app.published_lays(), 0);

    app.duties.creating_character = false;
    app.drive_published_records();
    gates[0].store(true, Ordering::Relaxed);
    drive_until(&mut app, &|a| a.published_lays() > 0);
    assert!(app.published.as_ref().expect("records").syncing());
    for (id, land) in &records[..2] {
        assert_eq!(&app.store.cell().read(*id).expect("the land"), land);
    }

    gates[1].store(true, Ordering::Relaxed);
    drive_until(&mut app, &|a| {
        a.published.as_ref().is_some_and(|p| p.outcome.is_some())
    });
    assert_eq!(
        app.store.cell().read(records[2].0).expect("the land"),
        records[2].1
    );
}

/// A server on the signed list hears that its records are shown before it hears of a log-on, and
/// one whose web address does not answer is logged on to all the same.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn the_log_on_waits_until_the_server_knows_its_records_are_shown() {
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

    let scratch = pyreal_dat::testing::ScratchDir::new("published-hello").expect("a folder");
    world_refusal::keep_cache_in(&scratch.path().join("cache"));
    let mut app = in_the_world(&scratch.path().join("overlay"));
    app.world = None;
    let mut shell = NullShell;
    let start = SessionStart {
        host: "144.217.84.148".into(),
        port: 9020,
        account: "builder".into(),
        password: "password".into(),
        dat_dir: pyreal_dat::testing::dat_dir(),
        classic_dat_dir: None,
        world: Vec::new(),
        plugin_policy: None,
        plugin_policy_source: None,
    };
    // Socket-free: what the link would send stays in it.
    let net = || {
        crate::net::ClientNetwork::new("144.217.84.148", 9020, "builder", "password", 1)
            .expect("an endpoint")
    };
    let sent = |app: &mut App<NullShell>| {
        let link = app.link.as_mut().expect("a link");
        !link.net.take_outgoing().is_empty()
    };
    let base = Base::parse("https://aelrynth.com/overlay").expect("a base");
    let pages = publishing(&base, &[(LAND, vec![1; 8])]);
    let (open, hellos) = (
        Arc::new(AtomicBool::new(false)),
        Arc::new(AtomicU32::new(0)),
    );
    let (gate, count) = (Arc::clone(&open), Arc::clone(&hellos));
    app.fetch_body = Some(Arc::new(move |url: &str, most: u64| {
        if url != "http://144.217.84.148:9020/ac-overlay/hello" {
            return pages(url, most);
        }
        count.fetch_add(1, Ordering::Relaxed);
        while !gate.load(Ordering::Relaxed) {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        Ok(b"OK".to_vec())
    }));

    app.begin_session_on(&mut shell, &start, net())
        .expect("the session");
    let began = std::time::Instant::now();
    while hellos.load(Ordering::Relaxed) == 0 {
        assert!(began.elapsed().as_secs() < 30, "no hello");
        app.frame(&mut shell);
        assert!(!sent(&mut app), "a log-on before the hello");
    }
    app.frame(&mut shell);
    assert!(!sent(&mut app), "a log-on before the server answered");
    open.store(true, Ordering::Relaxed);
    while !sent(&mut app) {
        assert!(began.elapsed().as_secs() < 30, "no log-on");
        app.frame(&mut shell);
    }
    assert_eq!(hellos.load(Ordering::Relaxed), 1);

    // Its web address is down: nothing is said of its records, and the log-on goes.
    app.end_session(&mut shell);
    app.fetch_body = Some(Arc::new(|_: &str, _: u64| Err("down".to_owned())));
    app.begin_session_on(&mut shell, &start, net())
        .expect("the next session");
    let began = std::time::Instant::now();
    while !sent(&mut app) {
        assert!(began.elapsed().as_secs() < 5, "no log-on");
        app.frame(&mut shell);
    }
}
