//! An answer must be neither stale nor missing where the client was told enough to know better.
//! Each test is one order of messages the server really sends.

use super::*;
use pyreal_protocol::objects::ObjectCreatePayload;

/// The whole description of the sword as the server sends it, held in `container`.
fn described(desc: PublicWeenieDesc, instance: u16) -> ObjectCreatePayload {
    let mut p = ObjectCreatePayload {
        id: SWORD,
        objdesc: pyreal_protocol::types::ObjDesc::default(),
        physicsdesc: pyreal_protocol::types::PhysicsDesc::default(),
        wdesc: desc,
    };
    p.physicsdesc.timestamps.instance = instance;
    p
}

/// An answer that says the sword was tinkered `times`.
pub(super) fn tinkered(times: i32) -> AppraisalProfile {
    let mut p = full_answer();
    p.spell_book = Some(vec![2101]);
    p.weapon_enchantment = Some(0);
    let ints = p.tables.ints.as_mut().expect("the answer has numbers");
    ints.entries.push((171, times));
    p
}

/// The server's word that it holds no such object where it looked.
fn no_such_object() -> AppraisalProfile {
    AppraisalProfile::default()
}

fn int(p: &AppraisalProfile, key: u32) -> Option<i32> {
    crate::appraisal_model::inq::int(p, key)
}

fn asks_again(w: &World) -> bool {
    w.appraisal
        .origin(SWORD)
        .is_some_and(|o| o.changed || o.ask_again)
}

/// Tinkering an item raises its armor or damage, which its public description does not hold: the
/// server sends the description again, the same as before.
#[test]
fn an_item_described_anew_after_tinkering_is_asked_about_again() {
    let mut w = assessed_in(PLAYER);
    answer(&mut w, SWORD, tinkered(0));
    let same = w.weenie(SWORD).unwrap().pwd.clone();
    let mut out = crate::RecordingSink::default();
    w.recreate(&described(same, 0), NOW, &mut out).unwrap();
    assert!(
        changed(&w),
        "the answer from before the tinkering is not trusted"
    );
    assert!(
        !w.appraisal.kept.entries.contains_key(&SWORD),
        "nor kept for the next log-in"
    );
    answer(&mut w, SWORD, tinkered(1));
    assert!(!asks_again(&w));
    assert_eq!(int(w.appraisal.get(SWORD).unwrap(), 171), Some(1));
    assert!(w.appraisal.kept.entries.contains_key(&SWORD));
}

/// Handed to a tinkerer and handed back: what was done to it meanwhile was told to nobody here.
#[test]
fn an_item_back_from_another_character_is_asked_about_again() {
    let mut w = assessed_in(PLAYER);
    let mut out = crate::RecordingSink::default();
    w.server_says_move_item(
        SWORD,
        ObjectId(0),
        0,
        ObjectId(0x5000_0009),
        1,
        true,
        &mut out,
    );
    assert!(w.appraisal.get(SWORD).is_some(), "still shown meanwhile");
    w.server_says_move_item(SWORD, PLAYER, 0, ObjectId(0), 0, true, &mut out);
    assert!(asks_again(&w));

    // The server may take it away altogether, and describe it anew when it comes back.
    let mut w = assessed_in(PLAYER);
    let same = w.weenie(SWORD).unwrap().pwd.clone();
    w.server_says_remove(SWORD, NOW, &mut out);
    w.delete_object_with_dispatch(SWORD, NOW, &mut |_, _| {});
    assert!(w.weenie(SWORD).is_none());
    w.create_or_merge(&described(same, 0), NOW, &mut out)
        .unwrap();
    assert!(asks_again(&w));
    answer(&mut w, SWORD, tinkered(1));
    assert!(!asks_again(&w), "one answer settles it");
}

/// Moving an item between the character's own packs, or wearing it, changes nothing about it.
#[test]
fn an_item_moved_within_the_inventory_is_not_asked_about_again() {
    let pack = ObjectId(0x8000_0400);
    let mut w = assessed_in(PLAYER);
    let mut desc = sword_desc(PLAYER);
    desc.name = "Sack".into();
    add(&mut w, pack, desc);
    let mut out = crate::RecordingSink::default();
    w.server_says_move_item(SWORD, pack, 0, ObjectId(0), 0, true, &mut out);
    w.server_says_move_item(SWORD, ObjectId(0), 0, PLAYER, 0x0010_0000, true, &mut out);
    w.server_says_move_item(SWORD, PLAYER, 0, ObjectId(0), 0, true, &mut out);
    assert!(!asks_again(&w));
    assert!(w.appraisal.kept.entries.contains_key(&SWORD));
}

/// A corpse closed while its items were being asked about: the server no longer finds them. Opened
/// again, they are described anew, and nothing is known of them.
#[test]
fn an_answer_with_nothing_in_it_is_no_answer_once_the_item_is_described_again() {
    let mut w = world_at(1000 * DAY, None);
    add(&mut w, SWORD, sword_desc(CORPSE));
    answer(&mut w, SWORD, no_such_object());
    assert!(w.appraisal.get(SWORD).is_some(), "said so for now");
    w.follow_appraisal_desc(SWORD);
    assert!(
        w.appraisal.get(SWORD).is_none(),
        "not taken for an appraised item with no properties"
    );
    assert_eq!(
        w.appraisal.asked_ago(SWORD),
        None,
        "and asked at the next look"
    );
}

#[test]
fn an_answer_with_nothing_in_it_never_replaces_a_good_one() {
    let mut w = assessed_in(CORPSE);
    let before = w.appraisal.delivery(SWORD);
    answer(&mut w, SWORD, no_such_object());
    assert_eq!(w.appraisal.get(SWORD), Some(&full_answer()));
    assert!(w.appraisal.delivery(SWORD) > before, "a wait for it ends");
    assert!(asks_again(&w), "and it is asked about at the next look");
    // An assess that failed says something of the item, and is shown.
    let failed = AppraisalProfile {
        success_flag: 0,
        ..full_answer()
    };
    answer(&mut w, SWORD, failed.clone());
    assert_eq!(w.appraisal.get(SWORD), Some(&failed));
}

/// Servers give a gone object's id to another after some hours, within one long session.
#[test]
fn a_reused_id_shows_nothing_of_the_thing_it_named_before_in_one_session() {
    for (what, desc) in [
        ("another class", (352, 0x1, 0x2A)),
        ("another type", (351, 0x2, 0x2A)),
        ("another material", (351, 0x1, 0x2B)),
    ] {
        let mut w = assessed_in(CORPSE);
        let mut out = crate::RecordingSink::default();
        w.delete_object_with_dispatch(SWORD, NOW, &mut |_, _| {});
        let mut d = sword_desc(CORPSE);
        (d.wcid, d.obj_type, d.material_type) = (desc.0, desc.1, Some(desc.2));
        w.create_or_merge(&described(d, 0), NOW, &mut out).unwrap();
        assert!(w.appraisal.get(SWORD).is_none(), "{what}");
        assert_eq!(w.appraisal.delivery(SWORD), 0, "{what}");
        assert!(!w.appraisal.kept.entries.contains_key(&SWORD), "{what}");
    }
}

/// An item asked about while a spell is being cast at it is answered for as it was before.
#[test]
fn an_answer_that_came_during_a_cast_at_the_item_is_out_of_date_once_the_spell_lands() {
    let mut w = assessed_in(PLAYER);
    let mut req = crate::RecordingRequests::default();
    w.free_hands_and_cast(&mut req, 2101, Some(SWORD));
    answer(&mut w, SWORD, tinkered(0));
    assert!(!changed(&w), "the answer is right until the spell lands");
    w.use_done(0);
    assert!(changed(&w));
    assert!(!w.appraisal.kept.entries.contains_key(&SWORD));
    // The end of any other action says nothing of it.
    answer(&mut w, SWORD, tinkered(0));
    w.use_done(0);
    assert!(!changed(&w));
}

/// Mana and lifespan updates carry the new value, so the answer needs no new request.
#[test]
fn an_item_s_mana_and_lifespan_follow_the_updates_the_server_sends() {
    let mut w = assessed_in(PLAYER);
    let mut out = crate::RecordingSink::default();
    for (key, before, after) in [(0x6B, Some(900), 120), (0x10C, None, 3600)] {
        assert_eq!(int(w.appraisal.get(SWORD).unwrap(), key), before);
        let stat = StatKey::new(StatType::Int, key);
        assert!(w.apply_stat_update(SWORD, stat, StatValue::Int(after), 1, &mut out));
        assert_eq!(int(w.appraisal.get(SWORD).unwrap(), key), Some(after));
        let kept = &w.appraisal.kept.entries[&SWORD].profile;
        assert_eq!(int(kept, key), Some(after), "and for the next log-in");
    }
    assert!(!asks_again(&w));
}

/// Taken out of the account's storage, tinkered, assessed and put back: the newer answer is kept,
/// and one the item changed after is not.
#[test]
fn the_account_s_storage_keeps_the_newest_answer_and_no_changed_one() {
    let mut w = with_account(1000 * DAY, None);
    add(&mut w, SWORD, sword_desc(ObjectId(0)));
    open_storage(&mut w, &[SWORD]);
    answer(&mut w, SWORD, tinkered(0));
    w.set_account_storage(None);
    (w.appraisal.kept.wall, w.appraisal.account.wall) = (1001 * DAY, 1001 * DAY);
    answer(&mut w, SWORD, tinkered(1));
    w.appraisal.account.wall = 1002 * DAY;
    open_storage(&mut w, &[SWORD]);
    let k = &w.appraisal.account.entries[&SWORD];
    assert_eq!(int(&k.profile, 171), Some(1), "the newer answer");
    assert_eq!(k.assessed, 1001 * DAY, "with when it really came");

    w.set_account_storage(None);
    w.appraised_object_changed(SWORD);
    open_storage(&mut w, &[SWORD]);
    assert!(
        !w.appraisal.account.entries.contains_key(&SWORD),
        "an answer the item changed since is not kept as a new one"
    );
}

/// A file cut off anywhere, or with any byte damaged, is read without a panic, and what is read
/// whole from a cut file is what was written.
#[test]
fn a_damaged_file_loses_answers_and_never_makes_them_up() {
    let mut s = AppraisalStore {
        file: Some("f".into()),
        wall: 5,
        ..AppraisalStore::default()
    };
    for i in 1..=3 {
        let stamp = Stamp::of(&sword_desc(PLAYER));
        s.keep(ObjectId(i), stamp, Place::Carried, &full_answer());
    }
    let bytes = to_bytes(&s.entries);
    let whole = AppraisalStore::parse(&bytes);
    assert_eq!(whole.len(), 3);
    for cut in 0..bytes.len() {
        let read = AppraisalStore::parse(&bytes[..cut]);
        assert!(read.len() < 3, "cut at {cut}");
        assert!(read.iter().all(|(id, k)| whole.get(id) == Some(k)));
    }
    for at in 0..bytes.len() {
        let mut bad = bytes.clone();
        bad[at] ^= 0xFF;
        assert!(AppraisalStore::parse(&bad).len() <= 3, "damaged at {at}");
    }
}

/// The sword worn and assessed, and the same with a ring in the pack that holds no mana.
fn wearing() -> World {
    let mut w = assessed_in(PLAYER);
    let pwd = &mut w.tables.weenies.get_mut(SWORD).unwrap().pwd;
    pwd.wielder_id = Some(PLAYER);
    pwd.location = Some(0x0010_0000);
    pwd.valid_locations = Some(0x0010_0000);
    add(&mut w, GEM, named_desc("Gold Ring"));
    let mut p = full_answer();
    p.tables.ints = None;
    answer(&mut w, GEM, p);
    w
}

fn named_desc(name: &str) -> PublicWeenieDesc {
    PublicWeenieDesc {
        name: name.into(),
        ..sword_desc(PLAYER)
    }
}

fn gem_changed(w: &World) -> bool {
    w.appraisal.origin(GEM).is_some_and(|o| o.changed)
}

/// Spells landing on and running out on gear, and its mana, come only as a line of chat.
#[test]
fn an_item_the_chat_says_was_changed_is_asked_about_again() {
    for line in [
        "The spell Blood Drinker VI on Silver Sword has expired.",
        "Drudge Sneaker cast Blood Loather II on your Silver Sword",
        "You cast Swift Killer VI on Silver Sword, refreshing Swift Killer VI",
        "You cast Swift Killer VI on Mahogany Silver Sword",
        "Your Silver Sword is out of Mana.",
        "The Mana Stone gives 1,921 points of mana to the following items: Silver Sword.\nYour items are fully charged.",
    ] {
        let mut w = wearing();
        w.follow_item_line(line);
        assert!(changed(&w), "{line}");
        assert!(!gem_changed(&w), "{line}");
    }
    let mut w = wearing();
    w.follow_item_line("The spell Blood Drinker VI on Silver Swordfish has expired.");
    w.follow_item_line("You cast Strength Self VI on yourself");
    assert!(!changed(&w) && !gem_changed(&w));
}

/// A mana stone used on oneself fills what is worn; the stone's own update says nothing of it.
#[test]
fn a_mana_stone_used_on_oneself_asks_again_about_what_is_worn() {
    const STONE: ObjectId = ObjectId(0x8000_0300);
    let mut w = wearing();
    add(
        &mut w,
        STONE,
        PublicWeenieDesc {
            obj_type: 0x0008_0000,
            ..named_desc("Mana Stone")
        },
    );
    let mut req = crate::RecordingRequests::default();
    w.attempt_use_with_target(&mut req, STONE, PLAYER);
    assert!(!changed(&w), "nothing has happened yet");
    w.use_done(0);
    assert!(changed(&w));
    assert!(!gem_changed(&w), "it holds no mana");
}

/// A use changes what it is used on, and an item whose own spell is cast spends its mana.
#[test]
fn an_item_used_or_used_on_is_asked_about_again_once_the_use_ends() {
    let mut req = crate::RecordingRequests::default();
    let mut w = wearing();
    w.attempt_use_with_target(&mut req, GEM, SWORD);
    w.use_done(0);
    assert!(changed(&w));
    assert!(!gem_changed(&w), "a tool with no mana is as it was");

    let mut w = wearing();
    w.attempt_use(&mut req, SWORD);
    assert!(!changed(&w));
    w.use_done(0);
    assert!(changed(&w), "its spell took some of its mana");

    // A second use still out keeps the item to be marked again when that one ends.
    let mut w = wearing();
    w.magic.busy_count = 2;
    w.attempt_use(&mut req, SWORD);
    w.use_done(0);
    answer(&mut w, SWORD, full_answer());
    assert!(!changed(&w));
    w.use_done(0);
    assert!(changed(&w));
}

/// The server answers nothing to an inscription.
#[test]
fn an_item_inscribed_is_asked_about_again() {
    let mut req = crate::RecordingRequests::default();
    let mut w = wearing();
    w.attempt_set_inscription(&mut req, SWORD, "For the vault");
    assert!(changed(&w));
}

fn asks_again_of(w: &World, id: ObjectId) -> bool {
    w.appraisal
        .origin(id)
        .is_some_and(|o| o.changed || o.ask_again)
}

/// The server adds the spells on the player to what it says of the weapon in hand, so the answer
/// changes as they come and go and as the weapon is wielded, with no message about the weapon.
#[test]
fn a_wielded_weapon_is_asked_about_again_as_the_player_s_auras_come_and_go() {
    use pyreal_protocol::types::qualities::{Enchantment, StatMod};
    let spell = |id, kind, key| Enchantment {
        id,
        duration: 1800.0,
        smod: StatMod {
            kind,
            key,
            value: 20.0,
        },
        ..Enchantment::default()
    };
    let now = pyreal_primitives::LocalTime(1.0);
    let mut out = crate::RecordingSink::default();
    let mut w = wearing();
    w.tables.weenies.get_mut(PLAYER).unwrap().qualities = Some(crate::qualities::Qualities::new());

    w.update_player_enchantment(&spell(1, 0x9001, 1), now);
    assert!(!asks_again_of(&w, SWORD), "strength is no part of a weapon");

    w.update_player_enchantment(&spell(2, 0x9004, 360), now);
    assert!(asks_again_of(&w, SWORD), "Blood Drinker came");
    assert!(!changed(&w), "the weapon itself is as it was");
    assert!(!asks_again_of(&w, GEM));

    answer(&mut w, SWORD, full_answer());
    w.server_says_move_item(SWORD, PLAYER, 0, ObjectId(0), 0, true, &mut out);
    assert!(asks_again_of(&w, SWORD), "put away, it has no aura");

    answer(&mut w, SWORD, full_answer());
    w.server_says_move_item(SWORD, ObjectId(0), 0, PLAYER, 0x0010_0000, true, &mut out);
    assert!(asks_again_of(&w, SWORD), "and wielded it has");

    answer(&mut w, SWORD, full_answer());
    w.remove_player_enchantment(1);
    assert!(!asks_again_of(&w, SWORD));
    w.remove_player_enchantment(2);
    assert!(asks_again_of(&w, SWORD), "Blood Drinker went");
}

/// A pack weighs and is worth what it holds, and the server says nothing of the pack.
#[test]
fn a_pack_is_asked_about_again_when_what_it_holds_changes() {
    let mut w = wearing();
    let mut out = crate::RecordingSink::default();
    let pack = VAULT;
    add(
        &mut w,
        pack,
        PublicWeenieDesc {
            items_capacity: Some(24),
            ..named_desc("Pack")
        },
    );
    answer(&mut w, pack, full_answer());
    w.server_says_move_item(GEM, pack, 0, ObjectId(0), 0, true, &mut out);
    assert!(asks_again_of(&w, pack), "a ring went in");
    answer(&mut w, pack, full_answer());
    w.server_says_set_stack_size(GEM, 1, 1, 10, &mut out);
    assert!(asks_again_of(&w, pack), "a stack in it changed");
    answer(&mut w, pack, full_answer());
    w.server_says_remove(GEM, NOW, &mut out);
    assert!(asks_again_of(&w, pack), "the ring was used up");
}

/// Selecting an item asks for its mana, and the reply is newer than the answer in hand.
#[test]
fn the_reply_about_a_selected_item_s_mana_is_followed() {
    let mut w = assessed_in(PLAYER);
    let mut p = full_answer();
    p.tables.ints.as_mut().unwrap().entries.push((0x6C, 1000));
    answer(&mut w, SWORD, p);
    let mut req = crate::RecordingRequests::default();
    w.receive_item_mana(&mut req, SWORD, 0.25, true);
    assert_eq!(int(w.appraisal.get(SWORD).unwrap(), 0x6B), Some(250));
    w.receive_item_mana(&mut req, SWORD, 0.0, false);
    assert_eq!(int(w.appraisal.get(SWORD).unwrap(), 0x6B), Some(250));
}

/// What changed is offered to be asked about unprompted once its changes have settled.
#[test]
fn a_changed_item_is_worth_asking_about_unprompted_once_it_settles() {
    use crate::appraisal::SETTLE;
    let mut w = wearing();
    w.appraisal.clock = 10.0;
    assert!(w.items_to_ask_again().is_empty());
    w.follow_item_line("The spell Blood Drinker VI on Silver Sword has expired.");
    assert!(w.items_to_ask_again().is_empty(), "more may be coming");
    w.appraisal.clock = 12.0;
    w.follow_item_line("The spell Swift Killer VI on Silver Sword has expired.");
    w.appraisal.clock = 10.0 + SETTLE;
    assert!(w.items_to_ask_again().is_empty(), "and more came");
    w.appraisal.clock = 12.0 + SETTLE;
    assert_eq!(w.items_to_ask_again(), [SWORD]);
    answer(&mut w, SWORD, full_answer());
    assert!(w.items_to_ask_again().is_empty(), "the answer is new");

    // Off the character, it waits until it is looked at.
    w.appraised_object_changed(SWORD);
    w.appraisal.clock = 100.0;
    let pwd = &mut w.tables.weenies.get_mut(SWORD).unwrap().pwd;
    (pwd.container_id, pwd.wielder_id) = (Some(CORPSE), None);
    assert!(w.items_to_ask_again().is_empty());
}

/// Answers kept from an earlier session wait for a look, or a log-in would ask about them all.
#[test]
fn an_old_kept_answer_is_not_asked_about_unprompted_until_its_item_changes() {
    let kept = first_session();
    let mut w = world_at(1001 * DAY, Some(&kept));
    add(&mut w, SWORD, sword_desc(PLAYER));
    w.follow_appraisal_desc(SWORD);
    w.appraisal.doubt(SWORD);
    w.appraisal.clock = 100.0;
    assert!(w.appraisal.origin(SWORD).unwrap().remembered);
    assert!(w.items_to_ask_again().is_empty());
    w.appraised_object_changed(SWORD);
    w.appraisal.clock = 200.0;
    assert_eq!(w.items_to_ask_again(), [SWORD]);
}

/// Each kill sends a worn item's new experience, which its answer takes with nothing asked.
#[test]
fn an_item_s_experience_follows_the_updates_the_server_sends() {
    let mut w = assessed_in(PLAYER);
    let mut p = full_answer();
    p.tables.int64s = Some(PackedHash {
        table_size: 8,
        entries: vec![(4, 1_000), (5, 250_000)],
    });
    answer(&mut w, SWORD, p);
    let mut out = crate::RecordingSink::default();
    let total_xp = StatKey::new(StatType::Int64, 4);
    assert!(w.apply_stat_update(SWORD, total_xp, StatValue::Int64(9_000), 1, &mut out));
    let p = w.appraisal.get(SWORD).unwrap();
    assert_eq!(crate::appraisal_model::inq::int64(p, 4), Some(9_000));
    assert!(!asks_again(&w));
    // A level may change the rest.
    w.follow_item_line("Your Silver Sword has increased in power to level 3!");
    assert!(changed(&w));
}
