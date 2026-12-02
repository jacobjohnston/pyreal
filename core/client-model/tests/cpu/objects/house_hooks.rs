//! Contracts for house hooks.
//! Fixture: shared recorded messages.

use crate::common::model_replay::*;

/// Wall, floor, ceiling, yard and roof hooks.
const HOOK_WCIDS: [u32; 5] = [9686, 11697, 11698, 12679, 12678];

#[test]
fn every_recorded_house_hook_holds_one_item_and_no_pack() {
    let mut hooks = std::collections::BTreeSet::new();
    for (name, blobs) in corpus::load_all() {
        for b in blobs.iter().filter(|b| b.dir == Dir::S2c) {
            if b.opcode() != OP_ITEM_CREATE_OBJECT {
                continue;
            }
            let m = read_body::<pyreal_protocol::objects::ItemCreateObject>(b.body())
                .unwrap_or_else(|e| panic!("{name}: 0xF745 at t={}: {e}", b.t));
            let w = &m.0.wdesc;
            if !HOOK_WCIDS.contains(&w.wcid) {
                continue;
            }
            let items = w.items_capacity.map(pyreal_rules::capacity::capacity);
            let packs = w.containers_capacity.map(pyreal_rules::capacity::capacity);
            assert_eq!(
                (items, packs),
                (Some(1), Some(0)),
                "{name}: {} {:?}",
                w.name,
                m.0.id
            );
            hooks.insert(w.wcid);
        }
    }
    assert_eq!(
        hooks.len(),
        HOOK_WCIDS.len(),
        "every kind of hook is recorded"
    );
}

#[test]
fn opening_a_recorded_wall_hook_lists_at_most_its_one_item() {
    let blobs = corpus::load("house-purchase-and-trade");
    let mut hooks = std::collections::BTreeSet::new();
    let mut opened = Vec::new();
    for b in blobs.iter().filter(|b| b.dir == Dir::S2c) {
        if b.opcode() == OP_ITEM_CREATE_OBJECT {
            let m = read_body::<pyreal_protocol::objects::ItemCreateObject>(b.body()).unwrap();
            if HOOK_WCIDS.contains(&m.0.wdesc.wcid) {
                hooks.insert(m.0.id);
            }
        }
        if let Some((_, _, EV_ON_VIEW_CONTENTS, body)) = b.as_event() {
            let m = read_body::<pyreal_protocol::objects::ItemOnViewContents>(body).unwrap();
            if hooks.contains(&m.container) {
                opened.push(m.contents.len());
            }
        }
    }
    // Opened empty, then with the decoration put on it, twice over.
    assert_eq!(opened, [0, 1, 0, 1]);
}

/// What the open hook lists right after each `0xF7DB` the server sends for it.
#[test]
fn an_open_recorded_hook_lists_the_decoration_put_on_it_and_drops_it_taken_off() {
    const HOOK: ObjectId = ObjectId(0x79DA_F092);
    const DECORATION: ObjectId = ObjectId(0x8000_0BB6);
    let blobs = corpus::load("house-purchase-and-trade");
    let mut w = World::new();
    let mut out = RecordingSink::default();
    let mut req = NullRequests;
    let mut r = Replay::default();
    let mut seen = Vec::new();
    for b in &blobs {
        if b.dir == Dir::C2s {
            // The client's own move, which holds the request lock until the server answers.
            let word = |o: usize| u32::from_le_bytes(b.payload[o..o + 4].try_into().unwrap());
            if b.opcode() == OP_GAME_ACTION && word(8) == AC_PUT_ITEM_IN_CONTAINER {
                let mut sent = RecordingRequests::default();
                let (item, container) = (ObjectId(word(12)), ObjectId(word(16)));
                let now = ServerTime(b.t);
                let _ = w.attempt_put_in_container(
                    &mut sent,
                    &mut out,
                    item,
                    container,
                    word(20),
                    now,
                    true,
                );
            }
            continue;
        }
        step(&mut w, b, &mut out, &mut req, &mut r);
        if b.opcode() == OP_ITEM_UPDATE_OBJECT && b.body()[..4] == HOOK.0.to_le_bytes() {
            let items = w.inventory(HOOK).map(|i| i.items.clone());
            seen.push(items);
            if w.weenie(DECORATION)
                .is_some_and(|d| d.pwd.container_id == Some(HOOK))
            {
                assert!(
                    w.tables.doomed.get(DECORATION).is_none(),
                    "the decoration on the hook is not left to be destroyed"
                );
            }
        }
    }
    // Put on, taken off, twice over; the recorded client stopped viewing after each.
    let on = Some(vec![DECORATION]);
    assert_eq!(seen, [on.clone(), Some(vec![]), on, Some(vec![])]);
}

/// A sack dropped on the ground and opened lists the item put in it as the server accepts it.
#[test]
fn an_open_recorded_sack_on_the_ground_lists_the_item_put_in_it() {
    const SACK: ObjectId = ObjectId(0x8000_0997);
    const PUT: ObjectId = ObjectId(0x8000_099D);
    let blobs = corpus::load("long-solo-play");
    let mut w = World::new();
    let mut out = RecordingSink::default();
    let mut req = NullRequests;
    let mut r = Replay::default();
    let mut lists = Vec::new();
    for b in blobs.iter().filter(|b| b.dir == Dir::S2c) {
        step(&mut w, b, &mut out, &mut req, &mut r);
        if let Some((_, _, EV_SERVER_SAYS_CONTAIN_ID, body)) = b.as_event() {
            if body[..4] == PUT.0.to_le_bytes() && body[4..8] == SACK.0.to_le_bytes() {
                lists.push(w.inventory(SACK).map(|i| i.items.clone()));
            }
        }
    }
    assert_eq!(lists, [Some(vec![PUT])]);
}
