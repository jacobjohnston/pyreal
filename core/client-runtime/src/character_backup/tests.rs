use std::collections::BTreeMap;

use pyreal_client_model::objects::{InventoryPlacement, ObjectInventory};
use pyreal_client_model::qualities::Qualities;
use pyreal_client_model::weenie::Weenie;
use pyreal_client_model::World;
use pyreal_primitives::ObjectId;
use pyreal_protocol::archive::PackedHash;
use pyreal_protocol::types::qualities::{Attribute, AttributeCache, SecondaryAttribute, Skill};
use pyreal_protocol::types::{AppraisalProfile, PublicWeenieDesc};
use serde_json::Value;

use super::*;

mod gathering;
pub(crate) mod large;

const PLAYER: ObjectId = ObjectId(0x5000_0001);
const SWORD: ObjectId = ObjectId(0x8000_0010);
const GEM: ObjectId = ObjectId(0x8000_0011);
const SACK: ObjectId = ObjectId(0x8000_0012);
const SCROLL: ObjectId = ObjectId(0x8000_0013);
const COAT: ObjectId = ObjectId(0x8000_0014);

fn add(world: &mut World, id: ObjectId, name: &str, wcid: u32, container: Option<ObjectId>) {
    let mut w = Weenie::new(id);
    w.valid = true;
    w.pwd = PublicWeenieDesc {
        name: name.into(),
        wcid,
        container_id: container,
        value: Some(100),
        burden: Some(50),
        ..PublicWeenieDesc::default()
    };
    world.tables.weenies.insert(id, w);
}

fn attribute(init: u32, raised: u32) -> Option<Attribute> {
    Some(Attribute {
        init_level: init,
        level_from_cp: raised,
        cp_spent: raised * 100,
    })
}

/// A character with stats, a worn coat, a sword and a sack in the main pack, and a gem and a
/// scroll in the sack. The sword is assessed; the rest have only their descriptions.
fn character() -> World {
    let mut world = World::new();
    add(&mut world, PLAYER, "Ardent", 1, None);
    let mut q = Qualities::new();
    q.weenie_type = 10;
    q.ints = Some(BTreeMap::from([(25, 42), (24, 3)]));
    q.int64s = Some(BTreeMap::from([(1, 1_234_567), (2, 890)]));
    q.strings = Some(BTreeMap::from([(1, "Ardent".to_owned())]));
    q.attributes = Some(AttributeCache {
        flags: 0x1FF,
        strength: attribute(100, 50),
        endurance: attribute(60, 10),
        quickness: attribute(50, 0),
        coordination: attribute(40, 0),
        focus: attribute(30, 0),
        self_: attribute(10, 0),
        health: Some(SecondaryAttribute {
            attribute: Attribute {
                init_level: 0,
                level_from_cp: 20,
                cp_spent: 500,
            },
            current_level: 95,
        }),
        stamina: None,
        mana: None,
    });
    q.skills = Some(BTreeMap::from([(
        6,
        Skill {
            sac: 3,
            init_level: 10,
            level_from_pp: 120,
            pp: 4000,
            ..Skill::default()
        },
    )]));
    world.tables.weenies.get_mut(PLAYER).unwrap().qualities = Some(q);
    world.player = Some(PLAYER);

    add(&mut world, COAT, "Leather Coat", 25, None);
    world.tables.weenies.get_mut(COAT).unwrap().pwd.wielder_id = Some(PLAYER);
    add(&mut world, SWORD, "Silver Sword", 351, Some(PLAYER));
    add(&mut world, SACK, "Sack", 166, Some(PLAYER));
    add(&mut world, GEM, "Amber", 2413, Some(SACK));
    add(&mut world, SCROLL, "Scroll of Heal Self", 1000, Some(SACK));
    world.tables.inventories.insert(
        PLAYER,
        ObjectInventory {
            container: PLAYER,
            items: vec![SWORD],
            containers: vec![SACK],
            placements: vec![InventoryPlacement {
                iid: COAT,
                loc: 0x200,
                priority: 0,
            }],
        },
    );
    world.tables.inventories.insert(
        SACK,
        ObjectInventory {
            container: SACK,
            items: vec![GEM, SCROLL],
            containers: Vec::new(),
            placements: Vec::new(),
        },
    );
    let answer = AppraisalProfile {
        success_flag: 1,
        tables: pyreal_protocol::types::qualities::PropertyTables {
            ints: Some(PackedHash {
                table_size: 16,
                entries: vec![(105, 8), (160, 50)],
            }),
            ..Default::default()
        },
        ..AppraisalProfile::default()
    };
    let mut sink = pyreal_client_model::RecordingSink::default();
    world.set_appraise_info(SWORD, answer, &mut sink);
    world
}

fn about() -> About {
    About {
        world: "Test World".into(),
        host: "127.0.0.1".into(),
        port: 9000,
        era: "eor".into(),
        wire: "later".into(),
        account: "tester".into(),
        client_version: "0.0.0".into(),
    }
}

fn entry(list: &Value, id: u32) -> &Value {
    list.as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == id)
        .unwrap_or_else(|| panic!("no {id} in {list}"))
}

#[test]
fn a_record_has_the_character_s_stats_and_every_item_it_carries_in_every_pack() {
    let world = character();
    let r = record::record(
        &world,
        &about(),
        Occasion::LogIn,
        1_765_000_000,
        0.0,
        &mut || {},
    )
    .unwrap();
    assert_eq!(r["format"], record::FORMAT);
    assert_eq!(r["format_version"], record::FORMAT_VERSION);
    assert_eq!(r["world"]["name"], "Test World");
    assert_eq!(r["occasion"]["kind"], "log-in");

    let c = &r["character"];
    assert_eq!(c["name"], "Ardent");
    assert_eq!(c["summary"]["level"], 42);
    assert_eq!(c["summary"]["total_experience"], 1_234_567);
    let strength = entry(&c["attributes"], 1);
    assert_eq!(strength["name"], "Strength");
    assert_eq!(strength["base"], 150);
    let health = entry(&c["vitals"], 1);
    assert_eq!(health["name"], "MaxHealth");
    assert_eq!(health["current_level"], 95);
    let melee = entry(&c["skills"], 6);
    assert_eq!(melee["name"], "MeleeDefense");
    assert_eq!(melee["training"], "Specialized");
    let level = entry(&c["properties"]["int"], 25);
    assert_eq!(level["name"], "Level");
    assert_eq!(level["value"], 42);

    // Worn, the main pack, the side pack and what is in it: every one, once.
    let items = r["items"].as_array().unwrap();
    let ids: Vec<u64> = items.iter().map(|i| i["id"].as_u64().unwrap()).collect();
    assert_eq!(
        ids,
        [COAT, SWORD, SACK, GEM, SCROLL].map(|i| u64::from(i.0)),
        "{ids:x?}"
    );
    let gem = entry(&r["items"], GEM.0);
    assert_eq!(gem["place"], "in_side_pack");
    assert_eq!(gem["container"], SACK.0);
    assert_eq!(gem["placement"], 0);
    assert_eq!(entry(&r["items"], SCROLL.0)["placement"], 1);
    assert_eq!(entry(&r["items"], COAT.0)["place"], "equipped");

    // The assessed sword has everything; the gem, never assessed, its name and place alone.
    let sword = entry(&r["items"], SWORD.0);
    assert_eq!(sword["assessment"]["state"], "full");
    let workmanship = entry(&sword["properties"]["int"], 105);
    assert_eq!(workmanship["name"], "ItemWorkmanship");
    assert_eq!(workmanship["value"], 8);
    assert_eq!(entry(&sword["properties"]["int"], 19)["value"], 100);
    assert_eq!(sword["weenie_class_id"], 351);
    assert_eq!(gem["assessment"]["state"], "none");
    assert_eq!(gem["name"], "Amber");
    for detail in ["properties", "description", "weenie_class_id"] {
        assert!(gem.get(detail).is_none(), "{detail} in {gem}");
    }
    assert_eq!(r["counts"]["items"], 5);
    assert_eq!(r["counts"]["assessed"], 1);
    assert_eq!(r["counts"]["name_only"], 4);
}

#[test]
fn an_item_the_pack_lists_have_not_reached_is_still_recorded() {
    let mut world = character();
    let ring = ObjectId(0x8000_0020);
    add(&mut world, ring, "Ring", 30, Some(SACK));
    let r = record::record(&world, &about(), Occasion::LogIn, 0, 0.0, &mut || {}).unwrap();
    assert_eq!(entry(&r["items"], ring.0)["container"], SACK.0);
    assert_eq!(r["counts"]["items"], 6);
}

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("character-backup-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// The record in `<dir>/Ardent.zip`, and the name of the file inside.
fn read_record(dir: &Path) -> (String, Value) {
    let (name, json) = zip::read_one(&std::fs::read(record_path(dir, "Ardent")).unwrap());
    (name, serde_json::from_slice(&json).unwrap())
}

fn target(dir: &Path) -> Target {
    Target {
        folder: dir.to_path_buf(),
        file: "Ardent".into(),
        about: about(),
    }
}

#[test]
fn the_log_out_record_is_written_zipped_as_the_world_is_cleared() {
    use pyreal_client_net::client_session::SessionEvent;
    let dir = temp("leave");
    let mut objects = crate::objects::ObjectStream::new();
    objects.world = character();
    objects.backup.target = Some(target(&dir));
    assert!(objects.backup.write(&objects.world, Occasion::LogIn));
    let _ = objects.apply_event(&SessionEvent::LoggedOff, pyreal_primitives::LocalTime(1.0));
    assert!(objects.world.player.is_none(), "the world was cleared");
    assert!(
        objects.backup.target.is_none(),
        "nothing more is written for it"
    );
    objects.backup.finish();

    // One file, the newest record.
    let files: Vec<_> = std::fs::read_dir(&dir).unwrap().collect();
    assert_eq!(files.len(), 1);
    let (name, out) = read_record(&dir);
    assert_eq!(name, "Ardent.json");
    assert_eq!(out["occasion"]["left_by"], "logged-off");
    assert_eq!(out["character"]["summary"]["level"], 42);
    assert_eq!(out["counts"]["items"], 5);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_zipped_record_is_a_small_part_of_its_json() {
    let r = record::record(&character(), &about(), Occasion::LogIn, 0, 0.0, &mut || {}).unwrap();
    let json = serde_json::to_vec_pretty(&r).unwrap();
    let zipped = zip::one_file("Ardent.json", &json, 1_765_000_000, &mut || {}).unwrap();
    assert!(
        zipped.len() * 3 < json.len(),
        "{} of {}",
        zipped.len(),
        json.len()
    );
    assert_eq!(zip::read_one(&zipped), ("Ardent.json".to_owned(), json));
}

#[test]
fn a_folder_name_has_nothing_a_file_system_refuses() {
    assert_eq!(
        folder_name("Test World (127.0.0.1 9000)"),
        "Test World (127.0.0.1 9000)"
    );
    assert_eq!(folder_name("a/b:c*d"), "a_b_c_d");
    assert_eq!(folder_name(" ..+Warden. "), "+Warden");
    assert_eq!(folder_name(".."), "_");
}

#[test]
fn every_name_table_is_in_order() {
    for table in [
        names::INT,
        names::INT64,
        names::BOOL,
        names::FLOAT,
        names::STRING,
        names::DID,
        names::IID,
        names::POSITION,
        names::SKILL,
    ] {
        assert!(table.windows(2).all(|w| w[0].0 < w[1].0));
    }
    assert_eq!(names::name(names::STRING, 13), Some(concat!("Key", "Code")));
}

#[test]
fn a_server_window_s_part_goes_in_the_record_with_what_is_known_of_its_items() {
    const STORED: ObjectId = ObjectId(0x8000_0099);
    const GONE: ObjectId = ObjectId(0x8000_00AA);
    let dir = temp("part");
    let mut world = character();
    add(&mut world, STORED, "Shadow Pearl", 9000, None);
    let mut writer = Writer {
        target: Some(target(&dir)),
        ..Writer::default()
    };
    // Nothing kept: no `server_data` at all.
    assert!(writer.write(&world, Occasion::LogIn));
    writer.finish();
    assert!(read_record(&dir).1.get("server_data").is_none());

    // A part names items by id: the one in the world is recorded as a carried item is, the
    // assessed sword with its properties, and one the client no longer holds by name only.
    let part = format!(
        r#"{{"used":72,"items":[{{"id":{},"name":"Shadow Pearl","count":20}},{{"id":{},"name":"Silver Sword","count":1}},{{"id":{},"name":"Gone","count":1}}]}}"#,
        STORED.0, SWORD.0, GONE.0
    );
    writer.set_part("dreamweave_mule", &part);
    // A stored item out of view has the answer kept for the account's storage.
    const KEPT: ObjectId = ObjectId(0x8000_00BB);
    let answer = world.appraisal.get(SWORD).cloned().unwrap();
    world.appraisal.account.entries.insert(
        KEPT,
        pyreal_client_model::appraisal_store::Kept {
            stamp: pyreal_client_model::appraisal_store::Stamp::default(),
            assessed: 1_700_000_000,
            seen: 1_700_000_000,
            place: pyreal_client_model::appraisal_store::Place::Carried,
            profile: answer,
        },
    );
    let part = part.replace(
        r#"]}"#,
        &format!(r#",{{"id":{},"name":"Kept Sword","count":1}}]}}"#, KEPT.0),
    );
    writer.set_part("dreamweave_mule", &part);
    assert!(writer.write(&world, Occasion::LogIn));
    writer.finish();
    let out = read_record(&dir).1;
    let mule = &out["server_data"]["dreamweave_mule"];
    assert_eq!(mule["used"], 72);
    let pearl = entry(&mule["items"], STORED.0);
    assert_eq!(
        (pearl["count"].as_u64(), pearl["name"].as_str()),
        (Some(20), Some("Shadow Pearl"))
    );
    assert_eq!(pearl["assessment"]["state"], "none");
    let sword = entry(&mule["items"], SWORD.0);
    assert_eq!(sword["assessment"]["state"], "full");
    assert_eq!(sword["weenie_class_id"], 351);
    assert_eq!(entry(&mule["items"], GONE.0)["assessment"]["state"], "none");
    let kept = entry(&mule["items"], KEPT.0);
    assert_eq!(kept["assessment"]["state"], "full");
    assert_eq!(kept["assessment"]["from_earlier_visit"], true);
    assert!(kept["properties"].is_object() && kept.get("description").is_none());
    // The carried items are as they were.
    assert_eq!(out["counts"]["items"], 5);

    // Taken out, and gone when the character leaves.
    writer.set_part("dreamweave_mule", "");
    assert!(writer.parts.is_empty());
    writer.set_part("dreamweave_mule", &part);
    writer.leave(&world, Left::LoggedOff);
    writer.finish();
    assert!(writer.parts.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}
