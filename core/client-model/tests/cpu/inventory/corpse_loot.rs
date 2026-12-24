//! A corpse is unopened until its contents arrive, then has as many items as were last seen in it,
//! then is empty; closing it, and the client tidying its items away, change nothing.
//! Fixture: synthetic objects in a bare model.

use crate::common::model_replay::*;
use pyreal_client_contract::view::CorpseLoot;
use pyreal_client_model::objects::ObjectInventory;
use pyreal_client_model::{RecordingRequests, RecordingSink};
use pyreal_primitives::ServerTime;
use pyreal_protocol::types::ContentProfile;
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
    w.forget_corpse_loot(CORPSE);
    assert_eq!(w.corpse_loot(CORPSE), Some(CorpseLoot::Unopened));
}
