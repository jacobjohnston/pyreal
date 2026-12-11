//! The character's backup: the log-in record once the character has settled in the world, the
//! log-out record as it leaves, and nothing with the switch off.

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
    app.timer.cur_time = 200.0 + SETTLE;
    app.service_character_backup(true);
    app.service_character_backup(true);
    app.objects.backup.finish();
    assert_eq!(occasion(&world).as_deref(), Some("log-in"));

    // Leaving writes over it before the world goes.
    app.objects.end_session();
    app.objects.backup.finish();
    assert_eq!(occasion(&world).as_deref(), Some("log-out"));

    // The same character straight back in is a new session with a log-in record of its own.
    enter(&mut app);
    app.timer.cur_time = 300.0;
    app.service_character_backup(true);
    app.timer.cur_time = 300.0 + SETTLE;
    app.service_character_backup(true);
    app.objects.backup.finish();
    assert_eq!(occasion(&world).as_deref(), Some("log-in"));
    assert_eq!(std::fs::read_dir(&world).unwrap().count(), 1);
    let _ = std::fs::remove_dir_all(&folder);
}
