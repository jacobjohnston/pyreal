//! Assess Looted Items: an item that reaches the packs and the contents of an opened corpse or
//! chest are assessed with no pointer on them, once each, and hovering them later asks nothing more.

use pyreal_client_contract::UiRequest;
use pyreal_horizon::ui::appraisals::Appraised;
use pyreal_horizon::ui::game::{GameState, Item};
use pyreal_primitives::ObjectId;

use crate::Harness;

const ME: ObjectId = ObjectId(0x5000_0001);
const SWORD: ObjectId = ObjectId(0x8000_0030);
const RING: ObjectId = ObjectId(0x8000_0031);
const GEM: ObjectId = ObjectId(0x8000_0032);
const CORPSE: ObjectId = ObjectId(0x8000_0040);
const CHEST: ObjectId = ObjectId(0x8000_0041);
const STORAGE: ObjectId = ObjectId(0x8000_0042);

fn item(id: ObjectId, name: &str) -> Item {
    Item {
        id,
        name: name.into(),
        stack: Some(1),
        ..Item::default()
    }
}

fn in_world() -> GameState {
    GameState {
        in_world: true,
        name: "Tester".into(),
        player_id: Some(ME),
        pack: vec![item(SWORD, "Iron Sword")],
        ..GameState::default()
    }
}

fn appraisals(requests: &[UiRequest]) -> Vec<ObjectId> {
    requests
        .iter()
        .filter_map(|r| match r {
            UiRequest::Appraise(id) => Some(*id),
            _ => None,
        })
        .collect()
}

fn frames(h: &mut Harness, state: &GameState, n: usize) -> Vec<ObjectId> {
    let mut asked = Vec::new();
    for _ in 0..n {
        asked.extend(appraisals(&h.frame(state).requests));
    }
    asked
}

#[test]
fn an_item_that_reaches_the_pack_is_assessed_once_with_no_pointer_on_it() {
    let mut h = Harness::new(Default::default());
    let mut state = in_world();
    state.appraised = vec![Appraised {
        id: SWORD,
        delivery: 1,
        success: true,
        ..Appraised::default()
    }];
    assert!(
        frames(&mut h, &state, 60).is_empty(),
        "a known item is not asked about"
    );
    state.pack.push(item(RING, "Gold Ring"));
    assert_eq!(frames(&mut h, &state, 120), [RING]);
}

#[test]
fn an_opened_corpse_s_contents_are_assessed_one_at_a_time() {
    let mut h = Harness::new(Default::default());
    let mut state = in_world();
    state.pack.clear();
    state.loot = Some((
        CORPSE,
        "Corpse of Drudge Skulker".into(),
        vec![item(RING, "Gold Ring"), item(GEM, "Bloodstone")],
    ));
    let first = frames(&mut h, &state, 10);
    assert_eq!(first, [RING], "one ask at a time");
    assert_eq!(frames(&mut h, &state, 60), [GEM]);
    // Looting the ring asks nothing more about it.
    state.loot.as_mut().unwrap().2.remove(0);
    state.pack.push(item(RING, "Gold Ring"));
    assert!(frames(&mut h, &state, 120).is_empty());
}

#[test]
fn an_opened_chest_s_contents_are_assessed_and_a_house_s_storage_s_are_not() {
    let mut h = Harness::new(Default::default());
    let mut state = in_world();
    state.pack.clear();
    state.loot = Some((CHEST, "Chest".into(), vec![item(RING, "Gold Ring")]));
    assert_eq!(frames(&mut h, &state, 60), [RING]);
    state.loot = Some((STORAGE, "Storage".into(), vec![item(GEM, "Bloodstone")]));
    state.loot_stores = true;
    assert!(frames(&mut h, &state, 120).is_empty());
}

#[test]
fn with_assess_looted_items_off_nothing_is_asked() {
    let mut h = Harness::new(pyreal_horizon::options::HorizonOptions {
        assess_looted: false,
        ..Default::default()
    });
    let mut state = in_world();
    state.loot = Some((
        CORPSE,
        "Corpse of Drudge Skulker".into(),
        vec![item(GEM, "Bloodstone")],
    ));
    assert!(frames(&mut h, &state, 120).is_empty());
}
