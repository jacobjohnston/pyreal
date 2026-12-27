//! A corpse is unopened until its contents arrive, then has as many items as were last seen in it,
//! then is empty; closing it, and the client tidying its items away, change nothing.
//! Fixture: synthetic objects in a bare model.

use crate::common::model_replay::*;
use pyreal_client_contract::view::CorpseLoot;
use pyreal_client_model::objects::ObjectInventory;
use pyreal_client_model::qualities::{StatKey, StatType, StatValue};
use pyreal_client_model::{RecordingRequests, RecordingSink};
use pyreal_primitives::ServerTime;
use pyreal_protocol::types::{ContentProfile, PublicWeenieDesc};
use pyreal_rules::weenie::bitfield;

const ME: ObjectId = ObjectId(0x5000_0001);
const CORPSE: ObjectId = ObjectId(0x8000_0010);
const CHEST: ObjectId = ObjectId(0x8000_0020);
const SWORD: ObjectId = ObjectId(0x8000_0030);
const GEM: ObjectId = ObjectId(0x8000_0031);
const PACK: ObjectId = ObjectId(0x8000_0032);

/// A character beside a corpse and a chest, with nothing opened yet.
fn beside_a_corpse() -> World {
    let mut w = World::new();
    w.player = Some(ME);
    w.maintenance_active = true;
    for (id, bits) in [
        (ME, 0),
        (CORPSE, bitfield::CORPSE | bitfield::OPENABLE),
        (CHEST, bitfield::OPENABLE),
    ] {
        let mut it = pyreal_client_model::Weenie::new(id);
        it.valid = true;
        it.pwd.bitfield = bits;
        w.tables.weenies.insert(id, it);
    }
    w.tables.inventories.insert(ME, ObjectInventory::new(ME));
    w
}

fn ask_to_open(w: &mut World, id: ObjectId, now: f64) {
    let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
    w.set_ground_object(&mut req, &mut out, Some(id), true, ServerTime(now));
}

/// The server's list of what is in `id`; a pack is a container.
fn contents(w: &mut World, id: ObjectId, items: &[ObjectId], now: f64) {
    for item in items {
        let mut it = pyreal_client_model::Weenie::new(*item);
        it.valid = true;
        it.pwd.container_id = Some(id);
        w.tables.weenies.insert(*item, it);
    }
    let profiles: Vec<ContentProfile> = items
        .iter()
        .map(|i| ContentProfile {
            iid: *i,
            container_properties: u32::from(*i == PACK),
        })
        .collect();
    w.on_view_contents(
        id,
        &profiles,
        &mut RecordingSink::default(),
        ServerTime(now),
    );
}

fn open(w: &mut World, id: ObjectId, items: &[ObjectId], now: f64) {
    ask_to_open(w, id, now);
    contents(w, id, items, now);
}

fn close(w: &mut World, now: f64) {
    let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
    w.set_ground_object(&mut req, &mut out, None, true, ServerTime(now));
}

fn take(w: &mut World, item: ObjectId) {
    w.server_says_move_item(
        item,
        ME,
        0,
        ObjectId(0),
        0,
        true,
        &mut RecordingSink::default(),
    );
}

#[test]
fn a_corpse_goes_from_unopened_to_its_items_to_empty_as_it_is_looted() {
    let mut w = beside_a_corpse();
    assert_eq!(w.corpse_loot(CORPSE), Some(CorpseLoot::Unopened));
    open(&mut w, CORPSE, &[SWORD, GEM, PACK], 1.0);
    assert_eq!(w.corpse_loot(CORPSE), Some(CorpseLoot::Items(3)));
    take(&mut w, SWORD);
    assert_eq!(w.corpse_loot(CORPSE), Some(CorpseLoot::Items(2)));
    take(&mut w, PACK);
    assert_eq!(w.corpse_loot(CORPSE), Some(CorpseLoot::Items(1)));
    // One worn straight from the corpse has left it too.
    w.server_says_move_item(
        GEM,
        ObjectId(0),
        0,
        ME,
        1,
        true,
        &mut RecordingSink::default(),
    );
    assert_eq!(w.corpse_loot(CORPSE), Some(CorpseLoot::Empty));
}

#[test]
fn a_corpse_with_nothing_in_it_is_empty_once_opened_and_a_chest_has_no_state() {
    let mut w = beside_a_corpse();
    open(&mut w, CORPSE, &[], 1.0);
    assert_eq!(w.corpse_loot(CORPSE), Some(CorpseLoot::Empty));
    open(&mut w, CHEST, &[SWORD], 2.0);
    assert_eq!(w.corpse_loot(CHEST), None);
    assert_eq!(w.corpse_loot(ME), None);
}

#[test]
fn a_corpse_the_server_does_not_open_stays_unopened() {
    let mut w = beside_a_corpse();
    ask_to_open(&mut w, CORPSE, 1.0);
    assert!(w.has_corpse_been_opened(CORPSE), "retail counts the asking");
    assert_eq!(w.corpse_loot(CORPSE), Some(CorpseLoot::Unopened));
}

#[test]
fn a_closed_corpse_keeps_its_count_when_its_items_leave_the_client() {
    let mut w = beside_a_corpse();
    open(&mut w, CORPSE, &[SWORD, GEM], 1.0);
    close(&mut w, 2.0);
    assert_eq!(w.corpse_loot(CORPSE), Some(CorpseLoot::Items(2)));
    // Past the 25 seconds the client keeps a closed container's things.
    w.use_time(
        ServerTime(40.0),
        &mut RecordingSink::default(),
        &mut pyreal_client_model::NullRequests,
    );
    assert!(w.weenie(SWORD).is_none(), "the premise");
    assert_eq!(w.corpse_loot(CORPSE), Some(CorpseLoot::Items(2)));
    // Opened again, it has what the server lists now: somebody else took one.
    open(&mut w, CORPSE, &[GEM], 50.0);
    assert_eq!(w.corpse_loot(CORPSE), Some(CorpseLoot::Items(1)));
}

#[test]
fn an_item_whose_pickup_is_answered_after_the_corpse_closed_is_counted_out() {
    let mut w = beside_a_corpse();
    open(&mut w, CORPSE, &[SWORD, GEM], 1.0);
    close(&mut w, 2.0);
    // The server's own closing drops the list as well.
    w.stop_viewing_object_contents(CORPSE, &mut RecordingSink::default());
    take(&mut w, SWORD);
    assert_eq!(w.corpse_loot(CORPSE), Some(CorpseLoot::Items(1)));
    take(&mut w, GEM);
    assert_eq!(w.corpse_loot(CORPSE), Some(CorpseLoot::Empty));
}

#[test]
fn a_corpse_out_of_sight_for_a_while_is_remembered_until_the_server_deletes_it() {
    let mut w = beside_a_corpse();
    open(&mut w, CORPSE, &[SWORD], 1.0);
    close(&mut w, 2.0);
    // The client drops what is out of range, and is sent it again later.
    w.delete_object_with_dispatch(CORPSE, ServerTime(30.0), &mut |_, _| {});
    assert_eq!(w.corpse_loot(CORPSE), None);
    let mut again = pyreal_client_model::Weenie::new(CORPSE);
    again.valid = true;
    again.pwd.bitfield = bitfield::CORPSE | bitfield::OPENABLE;
    w.tables.weenies.insert(CORPSE, again);
    assert_eq!(w.corpse_loot(CORPSE), Some(CorpseLoot::Items(1)));
    w.note_corpse_loot_deleted(CORPSE);
    assert_eq!(w.corpse_loot(CORPSE), Some(CorpseLoot::Unopened));
}

/// The server says `item` is in `to` by its Container property, as it does for each item of a
/// Loot All, and then by the move itself.
fn take_unasked(w: &mut World, item: ObjectId, to: ObjectId) {
    let container = StatKey::new(StatType::Iid, 2);
    let mut out = RecordingSink::default();
    assert!(w.apply_stat_update(item, container, StatValue::Iid(to), 1, &mut out));
    w.server_says_move_item(item, to, 0, ObjectId(0), 0, true, &mut out);
}

#[test]
fn items_the_server_moves_without_a_request_for_each_are_counted_out() {
    let mut w = beside_a_corpse();
    open(&mut w, CORPSE, &[SWORD, GEM, PACK], 1.0);
    take_unasked(&mut w, SWORD, ME);
    assert_eq!(w.corpse_loot(CORPSE), Some(CorpseLoot::Items(2)));
    take_unasked(&mut w, GEM, ME);
    take_unasked(&mut w, PACK, ME);
    assert_eq!(w.corpse_loot(CORPSE), Some(CorpseLoot::Empty));
    // The same after the corpse closed.
    open(&mut w, CORPSE, &[SWORD, GEM], 2.0);
    close(&mut w, 3.0);
    let container = StatKey::new(StatType::Iid, 2);
    let mut out = RecordingSink::default();
    assert!(w.apply_stat_update(SWORD, container, StatValue::Iid(ME), 2, &mut out));
    assert_eq!(w.corpse_loot(CORPSE), Some(CorpseLoot::Items(1)));
}

#[test]
fn a_stack_merged_into_a_carried_one_is_counted_out_after_the_corpse_closed() {
    let mut w = beside_a_corpse();
    open(&mut w, CORPSE, &[SWORD, GEM], 1.0);
    // A merge that takes the whole stack removes it, open or closed.
    w.server_says_remove(SWORD, ServerTime(1.5), &mut RecordingSink::default());
    assert_eq!(w.corpse_loot(CORPSE), Some(CorpseLoot::Items(1)));
    close(&mut w, 2.0);
    w.server_says_remove(GEM, ServerTime(2.5), &mut RecordingSink::default());
    assert_eq!(w.corpse_loot(CORPSE), Some(CorpseLoot::Empty));
}

#[test]
fn an_answer_that_comes_after_the_client_tidied_the_item_away_is_counted_out() {
    let mut w = beside_a_corpse();
    open(&mut w, CORPSE, &[SWORD, GEM], 1.0);
    close(&mut w, 2.0);
    w.use_time(
        ServerTime(40.0),
        &mut RecordingSink::default(),
        &mut pyreal_client_model::NullRequests,
    );
    assert!(w.weenie(SWORD).is_none(), "the premise");
    w.server_says_contain_id(ME, SWORD, 0, 0);
    assert_eq!(w.corpse_loot(CORPSE), Some(CorpseLoot::Items(1)));
    w.server_says_remove(GEM, ServerTime(41.0), &mut RecordingSink::default());
    assert_eq!(w.corpse_loot(CORPSE), Some(CorpseLoot::Empty));
}

#[test]
fn an_item_taken_while_the_corpse_is_asked_for_again_is_counted_out() {
    let mut w = beside_a_corpse();
    open(&mut w, CORPSE, &[SWORD, GEM], 1.0);
    close(&mut w, 2.0);
    w.stop_viewing_object_contents(CORPSE, &mut RecordingSink::default());
    // Asked for again, and never listed: somebody else has it open.
    ask_to_open(&mut w, CORPSE, 3.0);
    take(&mut w, SWORD);
    assert_eq!(w.corpse_loot(CORPSE), Some(CorpseLoot::Items(1)));
}

#[test]
fn an_item_the_server_describes_elsewhere_has_left_the_corpse() {
    let mut w = beside_a_corpse();
    open(&mut w, CORPSE, &[SWORD, GEM], 1.0);
    close(&mut w, 2.0);
    let someone = ObjectId(0x5000_0002);
    let worn = PublicWeenieDesc {
        wielder_id: Some(someone),
        location: Some(0x0010_0000),
        ..PublicWeenieDesc::default()
    };
    w.set_weenie_desc(
        SWORD,
        worn,
        false,
        ServerTime(3.0),
        &mut RecordingSink::default(),
    );
    assert_eq!(w.corpse_loot(CORPSE), Some(CorpseLoot::Items(1)));
}

#[test]
fn an_item_put_in_an_open_corpse_is_counted_in() {
    let mut w = beside_a_corpse();
    open(&mut w, CORPSE, &[SWORD], 1.0);
    let mut gem = pyreal_client_model::Weenie::new(GEM);
    gem.valid = true;
    w.tables.weenies.insert(GEM, gem);
    // Described as new and in the corpse, with no list or move to say so.
    let inside = PublicWeenieDesc {
        container_id: Some(CORPSE),
        ..PublicWeenieDesc::default()
    };
    w.set_weenie_desc(
        GEM,
        inside,
        false,
        ServerTime(1.5),
        &mut RecordingSink::default(),
    );
    assert_eq!(w.corpse_loot(CORPSE), Some(CorpseLoot::Items(2)));
}

#[test]
fn a_refused_pickup_and_a_stack_taken_in_part_leave_the_count() {
    let mut w = beside_a_corpse();
    open(&mut w, CORPSE, &[SWORD, GEM], 1.0);
    w.server_says_attempt_failed(SWORD, 0, &mut RecordingSink::default());
    assert_eq!(w.corpse_loot(CORPSE), Some(CorpseLoot::Items(2)));
    let gem = w.tables.weenies.get_mut(GEM).unwrap();
    gem.pwd.stack_size = Some(10);
    gem.pwd.max_stack_size = Some(100);
    assert!(w.server_says_set_stack_size(GEM, 1, 4, 4, &mut RecordingSink::default()));
    assert_eq!(w.corpse_loot(CORPSE), Some(CorpseLoot::Items(2)));
}

#[test]
fn a_pack_in_a_corpse_counts_once_whatever_is_taken_out_of_it() {
    let mut w = beside_a_corpse();
    open(&mut w, CORPSE, &[SWORD, PACK], 1.0);
    contents(&mut w, PACK, &[GEM], 1.0);
    assert_eq!(w.corpse_loot(CORPSE), Some(CorpseLoot::Items(2)));
    take(&mut w, GEM);
    assert_eq!(w.corpse_loot(CORPSE), Some(CorpseLoot::Items(2)));
    take(&mut w, PACK);
    assert_eq!(w.corpse_loot(CORPSE), Some(CorpseLoot::Items(1)));
}

#[test]
fn an_item_the_server_deletes_leaves_an_open_corpse_and_stays_in_a_closed_one() {
    let mut w = beside_a_corpse();
    open(&mut w, CORPSE, &[SWORD, GEM], 1.0);
    w.note_corpse_loot_deleted(SWORD);
    assert_eq!(w.corpse_loot(CORPSE), Some(CorpseLoot::Items(1)));
    close(&mut w, 2.0);
    w.note_corpse_loot_deleted(GEM);
    assert_eq!(w.corpse_loot(CORPSE), Some(CorpseLoot::Items(1)));
}
