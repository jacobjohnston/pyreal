//! A large character: hundreds of assessed items in full packs, every spell, long title and friend
//! lists and a stocked mule, in a world with thousands of other objects.

use pyreal_client_model::player::Friend;
use pyreal_protocol::types::qualities::{PropertyTables, SpellBookPage};

use super::*;

/// The main pack, eight side packs of 72, what is worn, and the mule's items.
pub const MAIN: u32 = 102;
pub const PACKS: u32 = 8;
pub const PER_PACK: u32 = 72;
pub const WORN: u32 = 28;
pub const MULE: u32 = 300;
/// The items and packs carried.
pub const CARRIED: u32 = MAIN + PACKS + PACKS * PER_PACK + WORN;
/// Everything else in the world: creatures, doors, other players and what they wear.
pub const OTHERS: u32 = 4000;

const ITEMS: u32 = 0x8001_0000;
const MULE_ITEMS: u32 = 0x8002_0000;

fn hash<V>(entries: Vec<(u32, V)>) -> Option<PackedHash<u32, V>> {
    Some(PackedHash {
        table_size: 32,
        entries,
    })
}

/// A full assessment of loot with a long description and ten spells.
fn assessment(n: u32) -> AppraisalProfile {
    AppraisalProfile {
        success_flag: 1,
        tables: PropertyTables {
            ints: hash((100..130).map(|k| (k, 7)).collect()),
            int64s: hash(vec![(4, 1_000_000), (5, 2_000_000)]),
            bools: hash((60..70).map(|k| (k, 1)).collect()),
            floats: hash((20..34).map(|k| (k, 0.125)).collect()),
            strings: hash(vec![
                (14, "Use this item to set it down.".to_owned()),
                (16, format!("Finely crafted item {n}, set with 3 Green Garnets, of a kind seldom seen outside the vaults of the south.")),
                (7, "To a good friend, from the smith.".to_owned()),
            ]),
            dids: hash(vec![(8, 0x0600_1234), (50, 0x0600_1235)]),
            ..PropertyTables::default()
        },
        spell_book: Some((1..=10).map(|s| s + n % 50).collect()),
        ..AppraisalProfile::default()
    }
}

fn spell(name: String) -> pyreal_assets::tables::SpellBase {
    pyreal_assets::tables::SpellBase {
        name,
        description: String::new(),
        school: 0,
        icon: 0,
        category: 0,
        bitfield: 0,
        base_mana: 0,
        base_range_constant: 0.0,
        base_range_mod: 0.0,
        power: 0,
        spell_economy_mod: 0.0,
        formula_version: 1,
        component_loss: 0.0,
        meta_spell_type: 1,
        meta_spell_id: 0,
        duration: None,
        portal_lifetime: None,
        raw_comps: [0; 8],
        comp_key: 0,
        comps: Vec::new(),
        caster_effect: 0,
        target_effect: 0,
        fizzle_effect: 0,
        recovery_interval: 0.0,
        recovery_amount: 0.0,
        display_order: 0,
        non_component_target_type: 0,
        mana_mod: 0,
    }
}

/// [`character`] with everything a character can have a lot of.
pub fn large() -> World {
    let mut world = character();
    let mut sink = pyreal_client_model::RecordingSink::default();
    let table = pyreal_assets::tables::SpellTable {
        spells: (1..=6000)
            .map(|id| (id, spell(format!("Incantation of Something Long {id}"))))
            .collect(),
        id: pyreal_primitives::DataId(0x0E00_000E),
        spell_buckets: 0,
        spellset_bucket_index: 0,
        spellsets: BTreeMap::new(),
    };
    world.magic.spell_table = Some(std::sync::Arc::new(table));
    for i in 0..OTHERS {
        let id = ObjectId(0x7000_0000 + i * 7);
        let holder = (i % 3 == 0).then(|| ObjectId(0x7000_0000 + (i + 1) * 7));
        add(&mut world, id, "Drudge Prowler", 7, holder);
    }
    let q = world.tables.weenies.get_mut(PLAYER).unwrap();
    let q = q.qualities.as_mut().unwrap();
    let page = SpellBookPage {
        casting_likelihood: 1.0,
        legacy: None,
    };
    q.spell_book = Some((1..=4000).map(|id| (id, page)).collect());
    let social = &mut world.player_system.social;
    social.titles = (1..=800).collect();
    social.friends = (0..400)
        .map(|i| Friend {
            id: ObjectId(0x5000_1000 + i),
            name: format!("Friend Number {i}"),
            online: false,
            appear_offline: false,
        })
        .collect();

    let mut next = ITEMS;
    let mut item = |world: &mut World, container: Option<ObjectId>| {
        let id = ObjectId(next);
        next += 1;
        add(world, id, "Opal Inlaid Ivory Crossbow", 363, container);
        world.set_appraise_info(id, assessment(id.0), &mut sink);
        id
    };
    let worn: Vec<ObjectId> = (0..WORN).map(|_| item(&mut world, None)).collect();
    let main: Vec<ObjectId> = (0..MAIN).map(|_| item(&mut world, Some(PLAYER))).collect();
    let packs: Vec<ObjectId> = (0..PACKS).map(|_| item(&mut world, Some(PLAYER))).collect();
    for pack in &packs {
        let items = (0..PER_PACK)
            .map(|_| item(&mut world, Some(*pack)))
            .collect();
        let inventory = ObjectInventory {
            container: *pack,
            items,
            containers: Vec::new(),
            placements: Vec::new(),
        };
        world.tables.inventories.insert(*pack, inventory);
    }
    for id in &worn {
        world.tables.weenies.get_mut(*id).unwrap().pwd.wielder_id = Some(PLAYER);
    }
    // The small character's own things are left behind.
    for id in [COAT, SWORD, SACK, GEM, SCROLL] {
        world.tables.weenies.remove(id);
    }
    world.tables.inventories.remove(SACK);
    let placements = worn
        .iter()
        .map(|iid| InventoryPlacement {
            iid: *iid,
            loc: 1,
            priority: 0,
        })
        .collect();
    let inventory = ObjectInventory {
        container: PLAYER,
        items: main,
        containers: packs,
        placements,
    };
    world.tables.inventories.insert(PLAYER, inventory);
    for i in 0..MULE {
        let kept = pyreal_client_model::appraisal_store::Kept {
            stamp: pyreal_client_model::appraisal_store::Stamp::default(),
            assessed: 1_700_000_000,
            seen: 1_700_000_000,
            place: pyreal_client_model::appraisal_store::Place::Kept,
            profile: assessment(i),
        };
        let id = ObjectId(MULE_ITEMS + i);
        world.appraisal.account.entries.insert(id, kept);
    }
    world
}

/// The mule's part, as the DreamWeave window sends it.
pub fn mule() -> String {
    let items: Vec<String> = (0..MULE)
        .map(|i| {
            format!(
                r#"{{"id":{},"name":"Ancient Relic {i}","plural_name":"Ancient Relics","count":3,"icon":100,"obj_type":1,"wcid":9}}"#,
                MULE_ITEMS + i
            )
        })
        .collect();
    format!(r#"{{"used":300,"items":[{}]}}"#, items.join(","))
}

#[test]
#[ignore = "a timing run"]
fn time_a_large_record() {
    let dir = temp("time-large");
    let world = large();
    let mut writer = Writer {
        target: Some(target(&dir)),
        ..Writer::default()
    };
    writer.set_part("dreamweave_mule", &mule());
    println!("{CARRIED} carried, {MULE} on the mule, {OTHERS} other objects");
    let ms = |t: std::time::Duration| t.as_secs_f64() * 1000.0;
    for round in 0..6u8 {
        let at = std::time::Instant::now();
        assert!(writer.write(&world, Occasion::LogOut(Left::Exit)));
        let leaving = at.elapsed();
        let mut frames = Vec::new();
        while writer.writing() {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let written = at.elapsed();
        let at = std::time::Instant::now();
        assert!(writer.begin(&world, Occasion::LogIn));
        frames.push(at.elapsed());
        while writer.gathering() {
            // A frame's other work, which leaves none of this in the processor's cache.
            std::hint::black_box(vec![round; 16 << 20]);
            let at = std::time::Instant::now();
            writer.step(&world);
            frames.push(at.elapsed());
        }
        let (worst, longest) = frames.iter().enumerate().max_by_key(|(_, t)| **t).unwrap();
        let all: std::time::Duration = frames.iter().sum();
        println!(
            "round {round}: leaving {:.3} ms, written after {:.1} ms; in play {} frames, worst {:.3} ms (frame {worst}), first {:.3} ms, all {:.3} ms",
            ms(leaving), ms(written), frames.len(), ms(*longest), ms(frames[0]), ms(all),
        );
        writer.finish();
    }
    let zip = std::fs::read(record_path(&dir, "Ardent")).unwrap();
    let json = zip::read_one(&zip).1;
    println!("{} bytes of JSON, {} zipped", json.len(), zip.len());
    let _ = std::fs::remove_dir_all(&dir);
}
