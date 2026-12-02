//! The loot window's slots follow the server: what is put in or taken out of an open hook,
//! chest or pack shows the next frame, read as the frame reads it.

use pyreal_client_model::{RecordingSink, World};
use pyreal_client_runtime::hud::{Hud, HudView};
use pyreal_primitives::{ObjectId, ServerTime};
use pyreal_protocol::objects::ObjectCreatePayload;

const ME: ObjectId = ObjectId(0x5000_0001);
const HOOK: ObjectId = ObjectId(0x79DA_F092);
const CHEST: ObjectId = ObjectId(0x7000_0001);
const FISH: ObjectId = ObjectId(0x8000_0BB6);

fn payload(id: ObjectId, instance: u16, name: &str) -> ObjectCreatePayload {
    let mut p = ObjectCreatePayload {
        id,
        ..ObjectCreatePayload::default()
    };
    p.physicsdesc.timestamps.instance = instance;
    p.wdesc.name = name.into();
    p
}

/// The ids in the open container's slots, as the frame builds `GameState::loot`.
fn slots(world: &World, hud: &Hud, open: ObjectId) -> Vec<ObjectId> {
    let view = HudView { hud, world };
    let (_, _, items) = pyreal_horizon::state::loot(&view, open).expect("the container");
    items.into_iter().map(|i| i.id).collect()
}

fn world_with(container: ObjectId, name: &str) -> World {
    let mut w = World::new();
    let mut out = RecordingSink::default();
    for (id, name) in [(ME, "Me"), (container, name), (FISH, "Mounted Fish")] {
        w.create_or_merge(&payload(id, 1, name), ServerTime(0.0), &mut out)
            .unwrap();
    }
    w.set_player(ME);
    w.view_object_contents(container, &[], &mut out);
    w
}

/// The server puts the item on the hook, then re-sends the hook with the item's look and name.
#[test]
fn a_decoration_put_on_an_open_hook_fills_its_slot_and_taking_it_off_empties_it() {
    let hud = Hud::new();
    let mut w = world_with(HOOK, "Wall Hook");
    let mut out = RecordingSink::default();
    assert!(slots(&w, &hud, HOOK).is_empty());

    w.server_says_move_item(FISH, HOOK, 0, ObjectId(0), 0, true, &mut out);
    w.recreate(&payload(HOOK, 2, "Mounted Fish"), ServerTime(1.0), &mut out)
        .unwrap();
    assert_eq!(slots(&w, &hud, HOOK), [FISH]);

    w.server_says_move_item(FISH, ME, 0, ObjectId(0), 0, true, &mut out);
    w.recreate(&payload(HOOK, 3, "Wall Hook"), ServerTime(2.0), &mut out)
        .unwrap();
    assert!(slots(&w, &hud, HOOK).is_empty());
}

/// A chest, or a pack on the ground, is told only the item's move.
#[test]
fn an_item_put_in_an_open_chest_fills_a_slot_and_taking_it_out_empties_it() {
    let hud = Hud::new();
    let mut w = world_with(CHEST, "Chest");
    let mut out = RecordingSink::default();
    w.server_says_move_item(FISH, CHEST, 0, ObjectId(0), 0, true, &mut out);
    assert_eq!(slots(&w, &hud, CHEST), [FISH]);
    w.server_says_move_item(FISH, ME, 0, ObjectId(0), 0, true, &mut out);
    assert!(slots(&w, &hud, CHEST).is_empty());
}
