//! A world's art pack past the size fetched silently: the player is asked once, a yes fetches it,
//! a no holds until Pyreal closes, and a box gone without an answer is asked again.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

use crate::served_pack::{PackState, ServedPack, WorldPack, SILENT};

use super::*;

fn app(settings: &std::path::Path) -> App<NullShell> {
    let store = Arc::new(pyreal_dat::testing::open_store().expect("the retail dats"));
    let cfg = Config {
        headless: true,
        frames: None,
        connect: false,
        sound: false,
        host: "127.0.0.1".into(),
        port: 9000,
        preferences_file: settings.join("UserPreferences.ini"),
        dat_dir: PathBuf::from("a directory that does not exist"),
        ..Config::default()
    };
    App::<NullShell>::bring_up_with_store(
        cfg,
        Some(store),
        |_| Ok(Platform::headless(64, 64)),
        |_, _, _, _| Ok(Box::new(crate::present::NullPresentation::new(64, 64))),
    )
    .expect("bring-up")
}

fn offer(sha256: &str) -> ServedPack {
    ServedPack {
        url: "https://play.example.org/art-pack".into(),
        bytes: SILENT + 1,
        sha256: sha256.repeat(64),
    }
}

fn offered(app: &App<NullShell>, sha256: &str) {
    *app.served_pack.lock().unwrap() = WorldPack {
        world: "w".into(),
        state: PackState::Offered(offer(sha256)),
    };
}

fn state(app: &App<NullShell>) -> PackState {
    app.served_pack.lock().unwrap().state.clone()
}

#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads retail dats: --features retail-dats"
)]
fn a_large_pack_is_fetched_only_after_a_yes_and_a_no_is_remembered() {
    let dir = std::env::temp_dir().join(format!("pyreal-pack-question-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut app = app(&dir);
    let fetched = Arc::new(AtomicU32::new(0));
    let count = Arc::clone(&fetched);
    app.fetch_bytes = Some(Arc::new(move |_, _, _| {
        count.fetch_add(1, Ordering::SeqCst);
        Err("no network here".to_owned())
    }));

    offered(&app, "a");
    app.step_art_pack_question();
    let (sha256, asked) = app.interaction.take_art_pack_question().expect("asked");
    assert!(asked.contains("513 MB"), "{asked}");
    app.step_art_pack_question();
    assert_eq!(app.interaction.take_art_pack_question(), None, "asked once");
    // The box went without an answer: asked again.
    app.interaction.answer_art_pack(sha256.clone(), None);
    app.step_art_pack_question();
    assert!(app.interaction.take_art_pack_question().is_some());
    // An answer about another pack is no answer to this one.
    app.interaction.answer_art_pack("other".into(), Some(true));
    app.step_art_pack_question();
    assert!(matches!(state(&app), PackState::Offered(_)));
    // A no: not fetched, and not asked again when the world offers it again.
    app.interaction.answer_art_pack(sha256, Some(false));
    app.step_art_pack_question();
    assert_eq!(state(&app), PackState::None);
    offered(&app, "a");
    app.step_art_pack_question();
    assert_eq!(state(&app), PackState::None);
    assert_eq!(app.interaction.take_art_pack_question(), None);
    assert_eq!(fetched.load(Ordering::SeqCst), 0);

    // A yes to another: fetched, and the player told when it fails.
    offered(&app, "b");
    app.step_art_pack_question();
    let (sha256, _) = app.interaction.take_art_pack_question().expect("asked");
    app.interaction.answer_art_pack(sha256, Some(true));
    app.step_art_pack_question();
    let began = std::time::Instant::now();
    while state(&app) == PackState::Fetching {
        assert!(began.elapsed().as_secs() < 60, "the fetch never ended");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(fetched.load(Ordering::SeqCst), 1);
    assert!(matches!(state(&app), PackState::Refused(_)));
    app.step_art_pack_question();
    let said = app.objects.world.scroll.pending();
    assert!(
        said.iter().any(|l| l.body.contains("no network here")),
        "the failure is said"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
