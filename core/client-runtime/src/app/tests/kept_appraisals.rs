//! The kept assessments' file: written when the character leaves, read when it comes back, and
//! one file per world and character.

use pyreal_client_model::weenie::Weenie;
use pyreal_primitives::ObjectId;
use pyreal_protocol::types::{AppraisalProfile, PublicWeenieDesc};

use super::*;

const PLAYER: ObjectId = ObjectId(0x5000_0001);
const SWORD: ObjectId = ObjectId(0x8000_0200);

fn enter(app: &mut App<NullShell>, character: &str, sword: bool) {
    app.host_state.entered_character = Some(character.to_owned());
    let world = &mut app.objects.world;
    world.tables.weenies.insert(PLAYER, Weenie::new(PLAYER));
    world.player = Some(PLAYER);
    if sword {
        let mut w = Weenie::new(SWORD);
        w.pwd = PublicWeenieDesc {
            name: "Silver Sword".into(),
            wcid: 351,
            obj_type: 0x1,
            container_id: Some(PLAYER),
            ..PublicWeenieDesc::default()
        };
        world.tables.weenies.insert(SWORD, w);
    }
}

#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn an_assessed_item_is_known_at_once_when_the_character_comes_back() {
    let folder = std::env::temp_dir().join(format!("kept-appraisals-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let mut app = app_over_profile(&folder.join("UserPreferences.ini"));
    enter(&mut app, "Ardent", true);
    app.service_kept_appraisals(false);
    let answer = AppraisalProfile {
        success_flag: 1,
        ..AppraisalProfile::default()
    };
    let mut out = pyreal_client_model::RecordingSink::default();
    app.objects
        .world
        .set_appraise_info(SWORD, answer.clone(), &mut out);
    let first = app.objects.world.appraisal.delivery(SWORD);
    app.objects.end_session();
    app.service_kept_appraisals(false);
    app.kept_saves.finish();
    let files: Vec<String> = std::fs::read_dir(&folder)
        .unwrap()
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| n.starts_with("assessments-"))
        .collect();
    assert_eq!(files.len(), 1, "{files:?}");
    assert!(files[0].ends_with("-Ardent.bin"), "{files:?}");

    // Another character on the same world knows nothing of it.
    enter(&mut app, "Bram", true);
    app.service_kept_appraisals(false);
    assert!(app.objects.world.appraisal.get(SWORD).is_none());
    app.objects.end_session();
    app.service_kept_appraisals(false);

    // The same character, the next session.
    enter(&mut app, "Ardent", true);
    app.service_kept_appraisals(false);
    assert_eq!(app.objects.world.appraisal.get(SWORD), Some(&answer));
    assert!(
        app.objects
            .world
            .appraisal
            .origin(SWORD)
            .unwrap()
            .remembered
    );
    assert!(
        app.objects.world.appraisal.delivery(SWORD) > first,
        "deliveries count on across characters, so the interface never takes it for an old one"
    );
    let _ = std::fs::remove_dir_all(&folder);
}

/// A client with no interface still opens, stamps and writes the kept assessments in its frame:
/// automation reads their ages.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn a_client_with_no_interface_keeps_its_assessments() {
    let folder = std::env::temp_dir().join(format!("kept-no-ui-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let mut app = app_over_profile(&folder.join("UserPreferences.ini"));
    let mut shell = NullShell;
    assert!(!shell.has_ui());
    enter(&mut app, "Ardent", true);
    assert!(app.frame(&mut shell));
    let kept = &app.objects.world.appraisal.kept;
    assert!(kept.file.is_some(), "the file was opened in the frame");
    assert!(kept.wall > 0, "the frame stamped the wall clock");

    let answer = AppraisalProfile {
        success_flag: 1,
        ..AppraisalProfile::default()
    };
    let mut out = pyreal_client_model::RecordingSink::default();
    app.objects.world.set_appraise_info(SWORD, answer, &mut out);
    app.objects.end_session();
    assert!(app.frame(&mut shell));
    app.kept_saves.finish();
    let written = std::fs::read_dir(&folder)
        .unwrap()
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .any(|n| n.starts_with("assessments-") && n.ends_with("-Ardent.bin"));
    assert!(written, "the frame wrote the file when the character left");
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn the_account_s_storage_s_answers_are_known_to_its_next_character() {
    const VAULT: ObjectId = ObjectId(0x800D_A672);
    let folder = std::env::temp_dir().join(format!("kept-account-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let mut app = app_over_profile(&folder.join("UserPreferences.ini"));
    app.cfg.account = "ethanacct".into();
    let stored = |app: &mut App<NullShell>| {
        enter(app, "Ardent", true);
        let world = &mut app.objects.world;
        if let Some(w) = world.tables.weenies.get_mut(SWORD) {
            w.pwd.container_id = None;
        }
        world.shop.vendor_id = Some(VAULT);
        world.shop.stock = vec![pyreal_client_model::vendor::ItemProfile {
            amount: 1,
            iid: SWORD,
            pwd: PublicWeenieDesc::default(),
        }];
    };
    // Nothing is kept for the account until an interface asks.
    stored(&mut app);
    app.service_kept_appraisals(false);
    assert!(app.objects.world.appraisal.account.file.is_none());
    let _ = app.run_request(
        pyreal_client_contract::UiRequest::AccountStorage {
            kept: true,
            open: Some(VAULT),
        },
        pyreal_primitives::LocalTime(0.0),
        &mut |_| {},
    );
    app.service_kept_appraisals(false);
    let answer = AppraisalProfile {
        success_flag: 1,
        ..AppraisalProfile::default()
    };
    let mut out = pyreal_client_model::RecordingSink::default();
    app.objects
        .world
        .set_appraise_info(SWORD, answer.clone(), &mut out);
    app.objects.end_session();
    app.service_kept_appraisals(false);
    app.kept_saves.finish();
    let file = folder.join(pyreal_client_model::appraisal_store::account_file_name(
        &format!("{}:{}", app.cfg.host, app.cfg.port),
        "ethanacct",
    ));
    assert!(file.exists(), "written as the character left");

    // The account's next character: the stored sword's answer is there as it is seen.
    stored(&mut app);
    app.host_state.entered_character = Some("Bram".to_owned());
    app.service_kept_appraisals(false);
    assert_eq!(app.objects.world.appraisal.get(SWORD), Some(&answer));
    let _ = std::fs::remove_dir_all(&folder);
}

/// About as many bytes as a real answer about loot takes in the file.
fn loot(n: u32) -> AppraisalProfile {
    use pyreal_protocol::archive::PackedHash;
    use pyreal_protocol::types::appraisal::flags;
    use pyreal_protocol::types::qualities::PropertyTables;
    let hash = |entries| PackedHash {
        table_size: 32,
        entries,
    };
    AppraisalProfile {
        flags: flags::INT | flags::FLOAT,
        success_flag: 1,
        tables: PropertyTables {
            ints: Some(hash((100..122).map(|k| (k, n.cast_signed())).collect())),
            floats: Some(PackedHash {
                table_size: 32,
                entries: (20..26).map(|k| (k, 0.125)).collect(),
            }),
            ..PropertyTables::default()
        },
        ..AppraisalProfile::default()
    }
}

/// `app` with a large character in a full world, its own file with 1350 answers and the account's
/// with 1950, each the size of a real one, and the account's storage open with 300 items.
fn enter_large(app: &mut App<NullShell>) {
    use pyreal_client_model::appraisal_store::{to_bytes, Kept, Place, Stamp};
    app.cfg.account = "vaultacct".into();
    app.host_state.entered_character = Some("Ardent".to_owned());
    app.objects.world = crate::character_backup::tests::large::large();
    let world = &mut app.objects.world;
    world.appraisal = pyreal_client_model::appraisal::AppraisalCache::default();
    let wall = app.clock.unix_time().map_or(0, |d| d.as_secs());
    let stored =
        |ids: &mut dyn Iterator<Item = u32>| -> std::collections::BTreeMap<ObjectId, Kept> {
            ids.map(|id| {
                let id = ObjectId(id);
                let stamp = world.weenie(id).map_or_else(
                    || Stamp {
                        name: "Opal Inlaid Ivory Crossbow".into(),
                        ..Stamp::default()
                    },
                    |w| Stamp::of(&w.pwd),
                );
                let kept = Kept {
                    stamp,
                    assessed: wall,
                    seen: wall,
                    place: Place::Kept,
                    profile: loot(id.0),
                };
                (id, kept)
            })
            .collect()
        };
    let own = stored(&mut (0x8001_0000..0x8001_0000 + 1350));
    let account = stored(&mut (0x8002_0000..0x8002_0000 + 1950));
    let (own, account) = (to_bytes(&own), to_bytes(&account));
    println!(
        "the character's file {} bytes, the account's {}",
        own.len(),
        account.len()
    );
    let world = &mut app.objects.world;
    for i in 0..300 {
        let mut w = Weenie::new(ObjectId(0x8002_0000 + i));
        w.pwd.name = "Opal Inlaid Ivory Crossbow".into();
        world.tables.weenies.insert(w.id, w);
    }
    world.shop.vendor_id = Some(ObjectId(0x800D_A672));
    world.shop.stock = (0..300)
        .map(|i| pyreal_client_model::vendor::ItemProfile {
            amount: 1,
            iid: ObjectId(0x8002_0000 + i),
            pwd: PublicWeenieDesc::default(),
        })
        .collect();
    world.appraisal.account_kept = true;
    world.appraisal.account_storage = world.shop.vendor_id;
    std::fs::write(app.kept_appraisals_file().unwrap(), own).unwrap();
    std::fs::write(app.account_appraisals_file().unwrap(), account).unwrap();
}

#[test]
#[ignore = "a timing run"]
fn time_the_kept_assessments() {
    let folder = std::env::temp_dir().join(format!("kept-timing-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let mut app = app_over_profile(&folder.join("UserPreferences.ini"));
    enter_large(&mut app);
    let ms = |t: std::time::Duration| t.as_secs_f64() * 1000.0;
    let frame = |app: &mut App<NullShell>| {
        // A frame's other work, which leaves none of this in the processor's cache.
        std::hint::black_box(vec![1u8; 16 << 20]);
        app.timer.local_time += 0.05;
        let at = std::time::Instant::now();
        app.service_kept_appraisals(false);
        ms(at.elapsed())
    };
    println!("loading both files: {:.3} ms", frame(&mut app));
    for (what, id) in [
        ("the character's", 0x8001_0004),
        ("the account's", 0x8002_0004),
    ] {
        for round in 0..5 {
            let mut out = pyreal_client_model::RecordingSink::default();
            let id = ObjectId(id);
            app.objects
                .world
                .set_appraise_info(id, loot(round), &mut out);
            // Each frame's time, with whether it did any of a save.
            let frames: Vec<(f64, bool)> = (0..240)
                .map(|_| {
                    std::thread::sleep(std::time::Duration::from_micros(500));
                    let saving = |app: &App<NullShell>| {
                        let a = &app.objects.world.appraisal;
                        a.kept.saving.is_some() || a.account.saving.is_some()
                    };
                    let before = saving(&app);
                    let took = frame(&mut app);
                    (took, before || saving(&app))
                })
                .collect();
            let worst = |of: bool| {
                let some = frames.iter().filter(|f| f.1 == of).map(|f| f.0);
                some.fold(0.0, f64::max)
            };
            let count = frames.iter().filter(|f| f.1).count();
            println!(
                "{what} file, round {round}: {count} frames of a save, worst {:.3} ms; worst of the others {:.3} ms",
                worst(true),
                worst(false),
            );
        }
    }
    let at = std::time::Instant::now();
    app.objects.end_session();
    app.service_kept_appraisals(false);
    println!("leaving: {:.3} ms", ms(at.elapsed()));
    let _ = std::fs::remove_dir_all(&folder);
}

/// Whole frames of the saves at `at`, until none is under way or being written.
fn settle(app: &mut App<NullShell>, at: f64) {
    app.timer.local_time = at;
    app.service_kept_appraisals(false);
    while app.objects.world.appraisal.kept.saving.is_some()
        || app.objects.world.appraisal.account.saving.is_some()
    {
        app.service_kept_appraisals(false);
    }
    app.kept_saves.finish();
}

fn assess(app: &mut App<NullShell>, id: ObjectId, n: u32) {
    let mut out = pyreal_client_model::RecordingSink::default();
    app.objects.world.set_appraise_info(id, loot(n), &mut out);
}

/// `id`'s answer in the file at `path`, whose every entry must read.
fn in_file(path: &std::path::Path, id: ObjectId) -> Option<AppraisalProfile> {
    use pyreal_client_model::appraisal_store::AppraisalStore;
    let bytes = std::fs::read(path).unwrap();
    let count = u32::from_le_bytes(bytes[8..12].try_into().unwrap());
    let mut read = AppraisalStore::parse(&bytes);
    assert_eq!(read.len(), count as usize, "a whole file");
    read.remove(&id).map(|k| k.profile)
}

const ITEM: ObjectId = ObjectId(0x8001_0004);
const STORED: ObjectId = ObjectId(0x8002_0004);

#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn a_change_is_saved_in_seconds_and_the_last_one_as_the_character_leaves_or_the_client_closes() {
    use pyreal_client_model::appraisal_store::SAVE_AFTER;
    let folder = std::env::temp_dir().join(format!("kept-saves-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let mut app = app_over_profile(&folder.join("UserPreferences.ini"));
    enter_large(&mut app);
    let own = app.kept_appraisals_file().unwrap();
    let account = app.account_appraisals_file().unwrap();
    settle(&mut app, 100.0);

    // Not at once, and both within seconds, though nobody leaves.
    assess(&mut app, ITEM, 1);
    assess(&mut app, STORED, 1);
    settle(&mut app, 100.0 + SAVE_AFTER - 0.1);
    assert_ne!(in_file(&own, ITEM), Some(loot(1)));
    settle(&mut app, 100.0 + SAVE_AFTER);
    assert_eq!(in_file(&own, ITEM), Some(loot(1)));
    settle(&mut app, 100.0 + SAVE_AFTER);
    assert_eq!(in_file(&account, STORED), Some(loot(1)));

    // The character leaves with one save being written and one half copied: the last answer is the
    // one left, and is there at once for the character straight back in.
    assess(&mut app, ITEM, 2);
    assess(&mut app, STORED, 2);
    app.timer.local_time = 110.0;
    app.service_kept_appraisals(false);
    while app.objects.world.appraisal.kept.saving.is_some() {
        app.service_kept_appraisals(false);
    }
    assess(&mut app, ITEM, 3);
    app.timer.local_time = 120.0;
    while app.kept_saves.busy() {
        std::thread::yield_now();
    }
    app.service_kept_appraisals(false);
    assert!(app.objects.world.appraisal.kept.saving.is_some());
    assess(&mut app, ITEM, 4);
    app.objects.end_session();
    app.service_kept_appraisals(false);
    app.host_state.entered_character = Some("Ardent".to_owned());
    app.objects.world.tables = crate::character_backup::tests::large::large().tables;
    app.objects.world.player = Some(PLAYER);
    app.service_kept_appraisals(false);
    assert_eq!(app.objects.world.appraisal.get(ITEM), Some(&loot(4)));
    assert_eq!(in_file(&own, ITEM), Some(loot(4)));
    assert_eq!(in_file(&account, STORED), Some(loot(2)));

    // The client closes: what is owed is written by the time that returns.
    assess(&mut app, ITEM, 5);
    app.service_kept_appraisals(true);
    assert!(!app.kept_saves.busy());
    assert_eq!(in_file(&own, ITEM), Some(loot(5)));
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn two_clients_of_an_account_leave_its_file_whole_with_the_last_one_s_answers() {
    use pyreal_client_model::appraisal_store::SAVE_AFTER;
    let folder = std::env::temp_dir().join(format!("kept-shared-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let mut apps = [(); 2].map(|()| {
        let mut app = app_over_profile(&folder.join("UserPreferences.ini"));
        enter_large(&mut app);
        settle(&mut app, 100.0);
        app
    });
    let account = apps[0].account_appraisals_file().unwrap();
    let other = ObjectId(STORED.0 + 1);
    // Both save at once: the file is one's, whole.
    assess(&mut apps[0], STORED, 1);
    assess(&mut apps[1], other, 1);
    for frame in 0..200 {
        for app in &mut apps {
            app.timer.local_time = 100.0 + SAVE_AFTER + f64::from(frame) * 0.01;
            app.service_kept_appraisals(false);
        }
    }
    for app in &mut apps {
        app.kept_saves.finish();
    }
    let has = [STORED, other].map(|id| in_file(&account, id) == Some(loot(1)));
    assert!(has[0] != has[1], "one client's or the other's: {has:?}");

    // Each still holds what it learned, and its next save has it again.
    assess(&mut apps[0], ObjectId(STORED.0 + 2), 1);
    settle(&mut apps[0], 200.0 + SAVE_AFTER);
    assert_eq!(in_file(&account, STORED), Some(loot(1)));
    let _ = std::fs::remove_dir_all(&folder);
}
