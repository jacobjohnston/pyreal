//! The character's backup: the log-in record once the character has settled in the world, one every
//! minute it stays, the log-out record as it leaves, and nothing with the switch off.

use pyreal_client_model::weenie::Weenie;
use pyreal_primitives::ObjectId;
use pyreal_protocol::types::PublicWeenieDesc;

use super::*;

const PLAYER: ObjectId = ObjectId(0x5000_0001);
const SWORD: ObjectId = ObjectId(0x8000_0200);

fn enter(app: &mut App<NullShell>) {
    app.host_state.entered_character = Some("Ardent".to_owned());
    app.host_state.world_name = Some("Test World".to_owned());
    let world = &mut app.objects.world;
    let mut me = Weenie::new(PLAYER);
    me.pwd.name = "Ardent".into();
    world.tables.weenies.insert(PLAYER, me);
    let mut w = Weenie::new(SWORD);
    w.pwd = PublicWeenieDesc {
        name: "Silver Sword".into(),
        wcid: 351,
        container_id: Some(PLAYER),
        ..PublicWeenieDesc::default()
    };
    world.tables.weenies.insert(SWORD, w);
    world.player = Some(PLAYER);
}

/// The occasion of the record in `world`'s folder, `None` with none there.
fn occasion(world: &std::path::Path) -> Option<String> {
    let path = crate::character_backup::record_path(world, "Ardent");
    let zip = std::fs::read(path).ok()?;
    let (_, json) = crate::character_backup::zip::read_one(&zip);
    let r: serde_json::Value = serde_json::from_slice(&json).unwrap();
    assert_eq!(r["character"]["name"], "Ardent");
    assert_eq!(r["items"][0]["name"], "Silver Sword");
    Some(r["occasion"]["kind"].as_str()?.to_owned())
}

/// Frames at `at` until no record is being copied, and the writing waited for. Whether one was
/// made.
fn settle(app: &mut App<NullShell>, at: f64) -> bool {
    app.timer.cur_time = at;
    app.service_character_backup(true);
    let made = app.objects.backup.gathering();
    while app.objects.backup.gathering() {
        app.service_character_backup(true);
    }
    while app.objects.backup.writing() {
        std::thread::yield_now();
    }
    made
}

#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn a_character_is_recorded_once_settled_in_the_world_and_again_as_it_leaves() {
    use crate::character_backup::{FOLDER, SETTLE};
    let folder = std::env::temp_dir().join(format!("character-backup-app-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let mut app = app_over_profile(&folder.join("UserPreferences.ini"));
    let host = format!("Test World ({} {})", app.cfg.host, app.cfg.port);
    let world = folder.join(FOLDER).join(host);

    // Off: nothing at all.
    enter(&mut app);
    app.timer.cur_time = 100.0;
    app.service_character_backup(false);
    app.timer.cur_time = 100.0 + SETTLE * 2.0;
    app.service_character_backup(false);
    app.objects.end_session();
    app.objects.backup.finish();
    assert_eq!(occasion(&world), None);

    // On: the log-in record only once the character has settled.
    enter(&mut app);
    app.timer.cur_time = 200.0;
    app.service_character_backup(true);
    app.timer.cur_time = 200.0 + SETTLE / 2.0;
    app.service_character_backup(true);
    app.objects.backup.finish();
    assert_eq!(occasion(&world), None);
    assert!(settle(&mut app, 200.0 + SETTLE));
    assert_eq!(occasion(&world).as_deref(), Some("log-in"));

    // Leaving writes over it before the world goes.
    app.objects.end_session();
    app.objects.backup.finish();
    assert_eq!(occasion(&world).as_deref(), Some("log-out"));

    // The same character straight back in is a new session with a log-in record of its own.
    enter(&mut app);
    app.timer.cur_time = 300.0;
    app.service_character_backup(true);
    assert!(settle(&mut app, 300.0 + SETTLE));
    assert_eq!(occasion(&world).as_deref(), Some("log-in"));
    assert_eq!(std::fs::read_dir(&world).unwrap().count(), 1);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn a_character_that_stays_is_recorded_every_minute() {
    use crate::character_backup::{CALM, FOLDER, PERIOD, SETTLE, STAGGER};
    use pyreal_client_contract::teleport::TeleportAnimState;
    let folder =
        std::env::temp_dir().join(format!("character-backup-minute-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let mut app = app_over_profile(&folder.join("UserPreferences.ini"));
    let host = format!("Test World ({} {})", app.cfg.host, app.cfg.port);
    let world = folder.join(FOLDER).join(host);

    enter(&mut app);
    app.timer.cur_time = 100.0;
    app.service_character_backup(true);
    assert!(settle(&mut app, 100.0 + SETTLE));

    // The first comes a little sooner, by the character's id, and each after a minute on.
    let mut at = 100.0 + SETTLE + PERIOD - f64::from(PLAYER.0 % STAGGER);
    assert!((PERIOD - 60.0).abs() < f64::EPSILON);
    for n in 1..4 {
        assert!(!settle(&mut app, at - 1.0), "early");
        assert!(settle(&mut app, at), "record {n}");
        assert!(!settle(&mut app, at + 1.0), "once");
        at += PERIOD;
    }
    // Those said nothing new, so the log-in record was left.
    assert_eq!(occasion(&world).as_deref(), Some("log-in"));
    app.objects.world.player_system.spell_filters += 1;
    assert!(settle(&mut app, at));
    assert_eq!(occasion(&world).as_deref(), Some("periodic"));
    at += PERIOD;

    // Not on the way through a portal, nor in the first moments after it.
    app.teleport.anim.state = TeleportAnimState::Tunnel;
    assert!(!settle(&mut app, at));
    app.teleport.anim.state = TeleportAnimState::Off;
    assert!(!settle(&mut app, at + CALM / 2.0));
    assert!(settle(&mut app, at + CALM));
    at += CALM + PERIOD;

    // Switched off, one being copied goes no further and none is made.
    app.timer.cur_time = at;
    app.service_character_backup(true);
    assert!(app.objects.backup.gathering());
    app.service_character_backup(false);
    assert!(!app.objects.backup.gathering());
    app.timer.cur_time = at + 2.0 * PERIOD;
    app.service_character_backup(false);
    assert!(!app.objects.backup.gathering());
    // On again, the character is as one just come in.
    assert!(!settle(&mut app, at + 2.0 * PERIOD));
    at += 2.0 * PERIOD + SETTLE;
    assert!(settle(&mut app, at));
    assert_eq!(occasion(&world).as_deref(), Some("log-in"));

    // Another character comes in during one: it is dropped, the first keeps its log-out record,
    // and the other has a log-in record of its own.
    app.timer.cur_time = at + PERIOD;
    app.service_character_backup(true);
    app.service_character_backup(true);
    assert!(app.objects.backup.gathering());
    app.objects.end_session();
    assert!(!app.objects.backup.gathering());
    enter(&mut app);
    app.host_state.entered_character = Some("Brannoc".to_owned());
    let me = app.objects.world.tables.weenies.get_mut(PLAYER).unwrap();
    me.pwd.name = "Brannoc".into();
    assert!(
        !settle(&mut app, at + PERIOD + 1.0),
        "not on the frame it comes in"
    );
    assert!(settle(&mut app, at + PERIOD + 1.0 + SETTLE));
    assert_eq!(occasion(&world).as_deref(), Some("log-out"));
    assert!(crate::character_backup::record_path(&world, "Brannoc").exists());
    let _ = std::fs::remove_dir_all(&folder);
}
