//! The inventory's search and the Keep and Junk marks: what the search matches, the marks kept
//! in the character's file, the question before a Keep item goes or an equipment set's piece
//! does, and the vendor's Add Junk.

use pyreal_client_contract::actions::pyreal::{MARK_JUNK, MARK_KEEP};
use pyreal_client_contract::view::{DropTarget, SellSafety, ShopView, SlotDecoration};
use pyreal_client_contract::UiRequest;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::awareness::bits;
use pyreal_horizon::ui::game::{GameState, Item, Target};
use pyreal_horizon::ui::input::vk;
use pyreal_horizon::ui::kit::Drop;
use pyreal_horizon::ui::panels::equipment_sets::{Choice, EquipmentSet, SetSlot};
use pyreal_horizon::ui::panels::marks::{self, Mark, Marks};
use pyreal_horizon::ui::panels::pack_search::matches;
use pyreal_horizon::ui::panels::WindowId;
use pyreal_primitives::ObjectId;
use pyreal_rules::slots::loc;
use pyreal_rules::weenie::item_type;

use crate::Harness;

const ME: ObjectId = ObjectId(0x5000_0001);
const SWORD: ObjectId = ObjectId(0x8000_0201);
const HELM: ObjectId = ObjectId(0x8000_0202);
const BAG: ObjectId = ObjectId(0x8000_0203);
const SACK: ObjectId = ObjectId(0x8000_0204);
const GEM: ObjectId = ObjectId(0x8000_0205);

/// An item of class `id`'s low half, worth 100 and appraised: one Add Junk lists.
fn item(id: ObjectId, name: &str, obj_type: u32) -> Item {
    Item {
        id,
        name: name.into(),
        stack: Some(1),
        wcid: id.0 & 0xFFFF,
        decoration: Some(SlotDecoration {
            obj_type,
            ..SlotDecoration::default()
        }),
        safety: SellSafety {
            appraised: true,
            value: Some(100),
            ..SellSafety::default()
        },
        ..Item::default()
    }
}

/// The item `id` the character carries.
fn held(state: &GameState, id: ObjectId) -> Item {
    marks::carried(state)
        .find(|i| i.id == id)
        .cloned()
        .expect("carried")
}

fn carrying() -> GameState {
    GameState {
        in_world: true,
        name: "Tester".into(),
        address: "127.0.0.1:9000".into(),
        player_id: Some(ME),
        pack: vec![
            item(SWORD, "Ivory Long Sword", item_type::MELEE_WEAPON),
            item(HELM, "Bronze Helm", item_type::ARMOR),
            item(BAG, "Salvaged Iron", item_type::TINKERING_MATERIAL),
        ],
        side_packs: vec![(
            item(SACK, "Sack", item_type::CONTAINER),
            vec![item(GEM, "Black Opal", item_type::GEM)],
        )],
        ..GameState::default()
    }
}

fn centre(r: Rect) -> (f32, f32) {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

fn zone(h: &Harness, find: impl Fn(&Drop) -> bool) -> Rect {
    h.ui.drops
        .iter()
        .rev()
        .find(|(_, t)| t.as_ref().is_some_and(&find))
        .map(|(r, _)| *r)
        .expect("the zone is on screen")
}

fn slot(index: u32) -> impl Fn(&Drop) -> bool {
    move |t| {
        matches!(t, Drop::Target(DropTarget::ItemListSlot { index: i, container, .. })
            if *i == index && *container == ME)
    }
}

fn open(state: &GameState, windows: &[WindowId]) -> Harness {
    let mut h = Harness::new(Default::default());
    for w in windows {
        h.ui.windows.open(*w, -1.0);
    }
    h.frame(state);
    h.frame(state);
    h
}

fn drag(h: &mut Harness, state: &GameState, from: (f32, f32), to: (f32, f32)) -> Vec<UiRequest> {
    h.move_to(from.0, from.1);
    h.press();
    h.frame(state);
    h.move_to(to.0, to.1);
    h.frame(state);
    h.release();
    h.frame(state).requests
}

/// A folder of the test's own, empty, under the system's temporary folder.
fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("pyreal-marks-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

#[test]
fn the_pack_search_matches_names_kinds_and_marks() {
    let sword = item(SWORD, "Ivory Long Sword", item_type::MELEE_WEAPON);
    let helm = item(HELM, "Bronze Helm", item_type::ARMOR);
    let iron = item(BAG, "Salvaged Iron", item_type::TINKERING_MATERIAL);
    assert!(matches(&sword, None, ""), "an empty search matches all");
    assert!(matches(&sword, None, "long"));
    assert!(matches(&sword, None, "LONG sw"), "every word, any case");
    assert!(!matches(&sword, None, "long helm"));
    assert!(
        !matches(&sword, None, "ong"),
        "words match from their start"
    );
    assert!(matches(&sword, None, "weapons"));
    assert!(matches(&helm, None, "armour"));
    assert!(matches(&helm, None, "arm"), "the start of a kind");
    assert!(!matches(&helm, None, "ar"), "too short to name a kind");
    assert!(!matches(&helm, None, "weapon"));
    assert!(matches(&iron, None, "salvage"));
    assert!(matches(&iron, Some(Mark::Junk), "junk"));
    assert!(!matches(&iron, Some(Mark::Keep), "junk"));
    assert!(matches(&sword, Some(Mark::Keep), "keep weapon"));
}

#[test]
fn the_search_dims_what_does_not_match_and_marks_the_packs_with_a_match() {
    let state = carrying();
    let mut h = open(&state, &[WindowId::Inventory]);
    let sword = zone(&h, slot(0));
    let helm = zone(&h, slot(1));
    let sack = zone(&h, |t| *t == Drop::Target(DropTarget::Container(SACK)));
    let dims = |h: &Harness, r: Rect| {
        h.list
            .quads
            .iter()
            .any(|q| q.tex.is_none() && q.colour == 0xC010_0C08 && q.dst.x == r.x && q.dst.y == r.y)
    };
    assert!(
        !dims(&h, sword) && !dims(&h, helm),
        "nothing dimmed unsearched"
    );
    h.ui.windows.pack_search = "helm".into();
    h.frame(&state);
    assert!(dims(&h, sword), "the sword does not match");
    assert!(!dims(&h, helm), "the helm does");
    assert!(dims(&h, sack), "the sack holds no helm");
    // A gem is in the sack: the sack is marked, not dimmed.
    h.ui.windows.pack_search = "gem".into();
    h.frame(&state);
    assert!(!dims(&h, sack), "the sack holds a gem");
    assert!(h.list.quads.iter().any(|q| q.tex.is_none()
        && q.colour == 0xFFF0_C860
        && sack.contains(q.dst.x + 1.0, q.dst.y + 1.0)));
}

#[test]
fn a_keep_item_shows_a_green_check_and_a_junk_item_a_red_trash_can_at_the_tiles_top_right() {
    let state = carrying();
    let mut h = open(&state, &[WindowId::Inventory]);
    h.ui.windows
        .marks
        .set(&held(&state, SWORD), Some(Mark::Keep));
    h.ui.windows.marks.set(&held(&state, BAG), Some(Mark::Junk));
    h.frame(&state);
    let (sword, helm, bag) = (zone(&h, slot(0)), zone(&h, slot(1)), zone(&h, slot(2)));
    let drawn = |tile: Rect, colour: u32| -> Vec<Rect> {
        h.list
            .quads
            .iter()
            .filter(|q| q.tex.is_none() && q.colour == colour && tile.contains(q.dst.x, q.dst.y))
            .map(|q| q.dst)
            .collect()
    };
    let (green, red) = (0xFF50_D860, 0xFFE8_4040);
    for (tile, colour, other) in [(sword, green, red), (bag, red, green)] {
        let mark = drawn(tile, colour);
        assert!(!mark.is_empty(), "the mark is drawn");
        assert!(drawn(tile, other).is_empty(), "and not the other one");
        // In the top right, clear of the stack count and the gauge along the foot.
        for q in &mark {
            assert!(q.x >= tile.x + tile.w / 2.0 - 1.0, "right half: {q:?}");
            assert!(q.bottom() <= tile.y + tile.w / 2.0 + 1.0, "top half: {q:?}");
        }
        // Edged in black round it.
        let edge = h.list.quads.iter().any(|q| {
            q.tex.is_none()
                && q.colour == 0xFF00_0000
                && mark
                    .iter()
                    .any(|m| (m.y - q.dst.y).abs() < 0.5 && q.dst.x < m.x)
        });
        assert!(edge, "a dark edge");
    }
    assert!(drawn(helm, green).is_empty() && drawn(helm, red).is_empty());
}

#[test]
fn marks_are_kept_in_the_characters_file_and_read_back() {
    let dir = scratch("file");
    let state = carrying();
    let mut m = Marks::default();
    m.load_for(Some(&dir), "127.0.0.1:9000", "Tester");
    m.set(&held(&state, SWORD), Some(Mark::Keep));
    m.set(&held(&state, BAG), Some(Mark::Junk));
    m.set(&held(&state, HELM), Some(Mark::Junk));
    m.set(&held(&state, HELM), None);
    let file = dir.join(marks::file_name("127.0.0.1:9000", "Tester"));
    assert_eq!(
        std::fs::read_to_string(&file).expect("the file is written"),
        "keep 80000201 513 Ivory Long Sword\njunk 80000203 515 Salvaged Iron\n"
    );
    // Through the interface: the character's marks come back when it enters the world.
    let mut h = Harness::new(Default::default());
    h.ui.hud.settings_dir = Some(dir.clone());
    h.frame(&carrying());
    let m = &h.ui.windows.marks;
    assert_eq!(m.get(&held(&state, SWORD)), Some(Mark::Keep));
    assert_eq!(m.get(&held(&state, BAG)), Some(Mark::Junk));
    assert_eq!(m.get(&held(&state, HELM)), None);
    // Another character of the same world has none of them.
    let mut other = Marks::default();
    other.load_for(Some(&dir), "127.0.0.1:9000", "Someone Else");
    assert_eq!(other.get(&held(&state, SWORD)), None);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A save writes a whole new file and swaps it in, so one cut short leaves the last marks: a second
/// name for the old file still reads the old marks.
#[cfg(unix)]
#[test]
fn a_save_of_the_marks_never_writes_over_the_file_in_place() {
    let dir = scratch("swapped");
    let state = carrying();
    let mut m = Marks::default();
    m.load_for(Some(&dir), "127.0.0.1:9000", "Tester");
    m.set(&held(&state, SWORD), Some(Mark::Keep));
    let file = dir.join(marks::file_name("127.0.0.1:9000", "Tester"));
    let old = dir.join("old");
    let before = std::fs::read_to_string(&file).expect("the file is written");
    std::fs::hard_link(&file, &old).expect("a second name for it");
    m.set_all(&[held(&state, BAG), held(&state, HELM)], Some(Mark::Junk));
    assert_eq!(std::fs::read_to_string(&old).expect("the old file"), before);
    let after = std::fs::read_to_string(&file).expect("the new file");
    assert_eq!(after.lines().count(), 3, "{after}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_keep_item_dropped_on_the_world_asks_first_and_goes_on_yes() {
    let state = carrying();
    let mut h = open(&state, &[WindowId::Inventory]);
    h.ui.windows
        .marks
        .set(&held(&state, SWORD), Some(Mark::Keep));
    let from = centre(zone(&h, slot(0)));
    let requests = drag(&mut h, &state, from, (300.0, 500.0));
    let drop = UiRequest::DragDrop {
        item: SWORD,
        target: DropTarget::World,
    };
    assert!(!requests.contains(&drop), "held back: {requests:?}");
    assert_eq!(h.ui.windows.keep_asked.len(), 1);
    assert!(h.ui.windows.keep_asked[0]
        .text
        .starts_with("Ivory Long Sword is marked Keep."));
    // Enter says yes.
    h.input.keys.push(vk::ENTER);
    let out = h.frame(&state);
    assert!(out.requests.contains(&drop), "{:?}", out.requests);
    assert!(h.ui.windows.keep_asked.is_empty());
}

#[test]
fn a_keep_item_dropped_on_an_npc_is_picked_on_yes_where_it_was_let_go() {
    let state = carrying();
    let mut h = open(&state, &[WindowId::Inventory]);
    h.ui.windows
        .marks
        .set(&held(&state, SWORD), Some(Mark::Keep));
    let from = centre(zone(&h, slot(0)));
    let requests = drag(&mut h, &state, from, (300.0, 500.0));
    assert!(requests
        .iter()
        .all(|r| !matches!(r, UiRequest::DragDrop { .. })));
    // The pointer goes to the question before Yes, and the drop is still aimed where it was let
    // go: at the NPC, a player or a chest there, or the ground.
    h.move_to(640.0, 360.0);
    h.frame(&state);
    h.input.keys.push(vk::ENTER);
    let out = h.frame(&state);
    let drop = UiRequest::DragDrop {
        item: SWORD,
        target: DropTarget::World,
    };
    assert_eq!(
        out.requests.iter().filter(|r| **r == drop).count(),
        1,
        "{:?}",
        out.requests
    );
    assert_eq!(out.drops_at, vec![(300.0, 500.0)]);
    // An unmarked item goes at once, picked where the pointer is.
    let mut requests = vec![UiRequest::DragDrop {
        item: HELM,
        target: DropTarget::World,
    }];
    let drops_at = h.ui.windows.hold_keep(&state, (20.0, 30.0), &mut requests);
    assert_eq!(requests.len(), 1);
    assert_eq!(drops_at, vec![(20.0, 30.0)]);
}

#[test]
fn yes_to_a_keep_question_carries_out_the_request_as_it_was_made() {
    use pyreal_client_contract::panels::salvage::SalvageAction;
    let mut state = carrying();
    state.shop = Some(ShopView {
        open: true,
        sell_mode: true,
        ..ShopView::default()
    });
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    h.ui.windows
        .marks
        .set(&held(&state, SWORD), Some(Mark::Keep));
    let player = ObjectId(0x5000_0002);
    for request in [
        UiRequest::GiveTo {
            item: SWORD,
            target: player,
            amount: 1,
        },
        UiRequest::PutInWorld(SWORD),
        UiRequest::TradeAddItem {
            item: SWORD,
            position: 3,
        },
        UiRequest::VendorAddToSell { item: SWORD },
        UiRequest::SalvageList(SalvageAction::Add(SWORD)),
    ] {
        let mut requests = vec![request.clone()];
        let drops_at =
            h.ui.windows
                .hold_keep(&state, (300.0, 500.0), &mut requests);
        assert!(requests.is_empty(), "{request:?} waits for the question");
        assert!(drops_at.is_empty());
        h.move_to(640.0, 360.0);
        h.input.keys.push(vk::ENTER);
        let out = h.frame(&state);
        assert!(out.requests.contains(&request), "{:?}", out.requests);
        assert!(out.drops_at.is_empty(), "{request:?} picks nothing");
        assert!(h.ui.windows.keep_asked.is_empty());
    }
    // A move into a pack of the character's own asks nothing.
    let into = UiRequest::DragDrop {
        item: SWORD,
        target: DropTarget::Container(SACK),
    };
    let mut requests = vec![into.clone()];
    h.ui.windows.hold_keep(&state, (0.0, 0.0), &mut requests);
    assert_eq!(requests, vec![into]);
}

#[test]
fn a_keep_item_put_on_the_sell_list_stays_off_it_on_no() {
    let mut state = carrying();
    state.shop = Some(ShopView {
        open: true,
        sell_mode: true,
        ..ShopView::default()
    });
    let mut h = open(&state, &[WindowId::Inventory]);
    h.ui.windows
        .marks
        .set(&held(&state, SWORD), Some(Mark::Keep));
    let from = centre(zone(&h, slot(0)));
    let to = centre(zone(&h, |t| *t == Drop::Sell));
    let requests = drag(&mut h, &state, from, to);
    let sell = UiRequest::VendorAddToSell { item: SWORD };
    assert!(!requests.contains(&sell), "held back: {requests:?}");
    assert_eq!(h.ui.windows.keep_asked.len(), 1);
    // Escape says no, and nothing is sold.
    h.input.keys.push(vk::ESCAPE);
    let out = h.frame(&state);
    assert!(!out.requests.contains(&sell), "{:?}", out.requests);
    assert!(h.ui.windows.keep_asked.is_empty());
    // An unmarked item goes straight on.
    let from = centre(zone(&h, slot(1)));
    let requests = drag(&mut h, &state, from, to);
    assert!(requests.contains(&UiRequest::VendorAddToSell { item: HELM }));
}

#[test]
fn a_pack_holding_a_keep_item_asks_too() {
    let state = carrying();
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    h.ui.windows.marks.set(&held(&state, GEM), Some(Mark::Keep));
    let mut requests = vec![UiRequest::PutInWorld(SACK), UiRequest::Select(SACK)];
    h.ui.windows.hold_keep(&state, (0.0, 0.0), &mut requests);
    assert_eq!(requests, vec![UiRequest::Select(SACK)]);
    assert!(h.ui.windows.keep_asked[0]
        .text
        .starts_with("This pack holds Black Opal, which is marked Keep."));
}

/// The main pack dragged to the salvage window puts in what lies loose in it, so it asks as a side
/// pack does.
#[test]
fn salvaging_a_main_pack_that_holds_a_keep_item_or_a_set_s_piece_asks_first() {
    use pyreal_client_contract::panels::salvage::SalvageAction;
    let state = carrying();
    let salvage = UiRequest::SalvageList(SalvageAction::Add(ME));
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    let held_back = |h: &mut Harness| {
        let mut requests = vec![salvage.clone()];
        h.ui.windows.hold_keep(&state, (0.0, 0.0), &mut requests);
        assert_eq!(requests.is_empty(), !h.ui.windows.keep_asked.is_empty());
        h.ui.windows.keep_asked.drain(..).next().map(|a| a.text)
    };
    assert_eq!(held_back(&mut h), None);
    // A Keep item in a side pack stays where it is.
    h.ui.windows.marks.set(&held(&state, GEM), Some(Mark::Keep));
    assert_eq!(held_back(&mut h), None);
    add_set(&mut h, "Tank", Choice::Wear, HELM, "Bronze Helm");
    assert_eq!(
        held_back(&mut h).as_deref(),
        Some(
            "This pack holds Bronze Helm, which is in the equipment set \"Tank\". Do you still \
             want to salvage it?"
        )
    );
    h.ui.windows
        .marks
        .set(&held(&state, SWORD), Some(Mark::Keep));
    assert!(held_back(&mut h)
        .unwrap()
        .starts_with("This pack holds Ivory Long Sword, which is marked Keep"));
}

/// A set named `name` that does `choice` with the item `id`, known to it as `item`.
fn add_set(h: &mut Harness, name: &str, choice: Choice, id: ObjectId, item: &str) {
    let sets = &mut h.ui.windows.equipment_sets.sets;
    sets.push(EquipmentSet {
        id: u32::try_from(sets.len()).unwrap() + 1,
        name: name.into(),
        slots: vec![SetSlot {
            location: loc::MELEE_WEAPON,
            choice,
            item: Some(id),
            name: item.into(),
        }],
    });
}

/// The character of [`carrying`] at a vendor, its sell list open, over `windows`.
fn selling(windows: &[WindowId]) -> (GameState, Harness) {
    let mut state = carrying();
    state.shop = Some(ShopView {
        open: true,
        sell_mode: true,
        vendor: Some(VENDOR),
        ..ShopView::default()
    });
    state.blip_bits.insert(VENDOR, bits::VENDOR);
    let h = open(&state, windows);
    (state, h)
}

/// What `request` waits for: the question's title and words, taken down again.
fn asked(h: &mut Harness, state: &GameState, request: &UiRequest) -> Option<(String, String)> {
    let mut requests = vec![request.clone()];
    h.ui.windows.hold_keep(state, (0.0, 0.0), &mut requests);
    let held = std::mem::take(&mut h.ui.windows.keep_asked);
    assert_eq!(held.len() + requests.len(), 1, "held or let through, once");
    held.into_iter()
        .next()
        .map(|q| (q.title.to_owned(), q.text))
}

fn words(h: &mut Harness, state: &GameState, request: &UiRequest) -> String {
    asked(h, state, request).map(|q| q.1).unwrap_or_default()
}

const VENDOR: ObjectId = ObjectId(0x7000_0301);
const SELL_SWORD: UiRequest = UiRequest::VendorAddToSell { item: SWORD };

#[test]
fn a_sets_piece_dragged_to_the_sell_list_goes_on_it_on_yes_and_not_on_no() {
    for (key, goes) in [(vk::ENTER, true), (vk::ESCAPE, false)] {
        let (state, mut h) = selling(&[WindowId::Inventory]);
        add_set(&mut h, "Tank", Choice::Wear, SWORD, "Ivory Long Sword");
        let from = centre(zone(&h, slot(0)));
        let to = centre(zone(&h, |t| *t == Drop::Sell));
        let requests = drag(&mut h, &state, from, to);
        assert!(!requests.contains(&SELL_SWORD), "held back: {requests:?}");
        let q = &h.ui.windows.keep_asked;
        assert_eq!(q.len(), 1);
        assert_eq!(q[0].title, "Equipment Set");
        assert_eq!(
            q[0].text,
            "Ivory Long Sword is in the equipment set \"Tank\". Do you still want to sell it?"
        );
        h.input.keys.push(key);
        let out = h.frame(&state);
        assert_eq!(out.requests.contains(&SELL_SWORD), goes);
        assert!(h.ui.windows.keep_asked.is_empty());
        // One in no set goes straight on.
        let from = centre(zone(&h, slot(1)));
        let requests = drag(&mut h, &state, from, to);
        assert!(requests.contains(&UiRequest::VendorAddToSell { item: HELM }));
    }
}

#[test]
fn a_sets_piece_asks_as_part_of_a_stack_in_a_pack_and_let_go_on_the_vendor() {
    let (mut state, mut h) = selling(&[]);
    add_set(&mut h, "Tank", Choice::Wear, SWORD, "Ivory Long Sword");
    add_set(&mut h, "Mage", Choice::Wear, GEM, "Black Opal");
    let own = "Ivory Long Sword is in the equipment set \"Tank\". Do you still want to sell it?";
    let part = UiRequest::VendorSplitToSell {
        item: SWORD,
        split: 2,
        max: 5,
    };
    assert_eq!(words(&mut h, &state, &part), own);
    let pack = UiRequest::VendorAddToSell { item: SACK };
    assert_eq!(
        words(&mut h, &state, &pack),
        "This pack holds Black Opal, which is in the equipment set \"Mage\". Do you still want to \
         sell it?"
    );
    // On the vendor's name, and on the vendor under the pointer.
    let on = |target| UiRequest::DragDrop {
        item: SWORD,
        target,
    };
    assert_eq!(words(&mut h, &state, &on(DropTarget::Object(VENDOR))), own);
    state.pointed = Some(VENDOR);
    assert_eq!(words(&mut h, &state, &on(DropTarget::World)), own);
    // On the ground, or on someone who is no vendor, it is not sold.
    let dropped = own.replace("sell", "give or drop");
    state.pointed = None;
    assert_eq!(words(&mut h, &state, &on(DropTarget::World)), dropped);
    let guard = ObjectId(0x7000_0302);
    state.blip_bits.insert(guard, 0x10);
    state.pointed = Some(guard);
    assert_eq!(words(&mut h, &state, &on(DropTarget::World)), dropped);
    assert_eq!(
        words(&mut h, &state, &on(DropTarget::Object(guard))),
        own.replace("sell", "give")
    );
}

#[test]
fn a_sets_piece_asks_wherever_a_keep_item_does() {
    use pyreal_client_contract::panels::salvage::SalvageAction;
    let (state, mut h) = selling(&[]);
    add_set(&mut h, "Tank", Choice::Wear, SWORD, "Ivory Long Sword");
    let person = ObjectId(0x5000_0002);
    let on = |target| UiRequest::DragDrop {
        item: SWORD,
        target,
    };
    for (request, verb) in [
        (
            UiRequest::GiveTo {
                item: SWORD,
                target: person,
                amount: 1,
            },
            "give",
        ),
        (on(DropTarget::Object(person)), "give"),
        (on(DropTarget::World), "give or drop"),
        (UiRequest::PutInWorld(SWORD), "drop"),
        (
            UiRequest::TradeAddItem {
                item: SWORD,
                position: 3,
            },
            "trade",
        ),
        (
            UiRequest::TradeSplitItem {
                item: SWORD,
                split: 2,
                max: 5,
            },
            "trade",
        ),
        (UiRequest::SalvageList(SalvageAction::Add(SWORD)), "salvage"),
    ] {
        assert_eq!(
            words(&mut h, &state, &request),
            format!(
                "Ivory Long Sword is in the equipment set \"Tank\". Do you still want to {verb} it?"
            )
        );
    }
    // Moved among the character's own packs, it asks nothing.
    let into = on(DropTarget::Container(SACK));
    assert_eq!(asked(&mut h, &state, &into), None);
}

#[test]
fn an_item_marked_keep_and_in_a_set_asks_one_question() {
    let (state, mut h) = selling(&[]);
    add_set(&mut h, "Tank", Choice::Wear, SWORD, "Ivory Long Sword");
    let sword = held(&state, SWORD);
    h.ui.windows.marks.set(&sword, Some(Mark::Keep));
    let (title, text) = asked(&mut h, &state, &SELL_SWORD).expect("one question");
    assert_eq!(title, "Keep");
    assert_eq!(
        text,
        "Ivory Long Sword is marked Keep and is in the equipment set \"Tank\". Do you still want \
         to sell it?"
    );
    // A pack with one thing marked Keep and another in a set names both.
    let (mut state, mut h) = selling(&[]);
    let ring = item(ObjectId(0x8000_0206), "Gold Ring", item_type::JEWELRY);
    state.side_packs[0].1.push(ring.clone());
    add_set(&mut h, "Tank", Choice::Wear, ring.id, "Gold Ring");
    let pack = UiRequest::VendorAddToSell { item: SACK };
    let gem = held(&state, GEM);
    h.ui.windows.marks.set(&gem, Some(Mark::Keep));
    assert_eq!(
        words(&mut h, &state, &pack),
        "This pack holds Black Opal, which is marked Keep, and Gold Ring, which is in the \
         equipment set \"Tank\". Do you still want to sell it?"
    );
    h.ui.windows.marks.set(&gem, None);
    h.ui.windows.marks.set(&ring, Some(Mark::Keep));
    assert_eq!(
        words(&mut h, &state, &pack),
        "This pack holds Gold Ring, which is marked Keep and is in the equipment set \"Tank\". Do \
         you still want to sell it?"
    );
    h.ui.windows.marks.set(&ring, None);
    let sack = held(&state, SACK);
    h.ui.windows.marks.set(&sack, Some(Mark::Keep));
    assert_eq!(
        words(&mut h, &state, &pack),
        "Sack is marked Keep and holds Gold Ring, which is in the equipment set \"Tank\". Do you \
         still want to sell it?"
    );
}

#[test]
fn the_question_names_two_sets_and_counts_the_rest() {
    let (state, mut h) = selling(&[]);
    let sword = "Ivory Long Sword";
    add_set(&mut h, "Tank", Choice::Wear, SWORD, sword);
    add_set(&mut h, " ", Choice::Wear, SWORD, sword);
    assert!(words(&mut h, &state, &SELL_SWORD)
        .starts_with("Ivory Long Sword is in the equipment sets \"Tank\" and \"Unnamed Set\"."));
    add_set(&mut h, "Mage", Choice::Wear, SWORD, sword);
    add_set(&mut h, "Bow", Choice::Wear, SWORD, sword);
    assert!(words(&mut h, &state, &SELL_SWORD).starts_with(
        "Ivory Long Sword is in the equipment sets \"Tank\", \"Unnamed Set\" and 2 more."
    ));
}

#[test]
fn an_item_no_set_puts_on_is_sold_unasked() {
    let (state, mut h) = selling(&[]);
    // Left alone, taken off, or a new item come to a sold one's id.
    add_set(&mut h, "Tank", Choice::Leave, SWORD, "Ivory Long Sword");
    add_set(&mut h, "Mage", Choice::TakeOff, SWORD, "Ivory Long Sword");
    add_set(&mut h, "Bow", Choice::Wear, SWORD, "Yew Shortbow");
    assert_eq!(asked(&mut h, &state, &SELL_SWORD), None);
    // Equipment Sets is off.
    add_set(&mut h, "Tank", Choice::Wear, SWORD, "Ivory Long Sword");
    assert!(asked(&mut h, &state, &SELL_SWORD).is_some());
    h.ui.options.equipment_sets = false;
    h.frame(&state);
    assert_eq!(asked(&mut h, &state, &SELL_SWORD), None);
}

#[test]
fn a_mule_is_said_to_store_a_sets_piece() {
    let (mut state, mut h) = selling(&[]);
    add_set(&mut h, "Tank", Choice::Wear, SWORD, "Ivory Long Sword");
    h.ui.windows.on_dreamweave = true;
    let ends = |text: String, act: &str| assert!(text.ends_with(act), "{text}");
    let (stored, sold) = ("want to put it on the mule?", "want to sell it?");
    ends(words(&mut h, &state, &SELL_SWORD), sold);
    h.ui.windows.dreamweave.mule.open = Some("Tester".into());
    h.ui.windows.dreamweave.mule.open_id = Some(VENDOR.0);
    ends(words(&mut h, &state, &SELL_SWORD), stored);
    // Its storage in town, not yet open.
    h.ui.windows.dreamweave.mule.open = None;
    state.shop = None;
    let on = UiRequest::DragDrop {
        item: SWORD,
        target: DropTarget::Object(VENDOR),
    };
    ends(words(&mut h, &state, &on), sold);
    state.mule_near = Some(VENDOR);
    ends(words(&mut h, &state, &on), stored);
}

#[test]
fn add_junk_asks_about_a_junk_item_in_a_set_and_lists_the_rest() {
    let (state, mut h) = selling(&[]);
    add_set(&mut h, "Tank", Choice::Wear, SWORD, "Ivory Long Sword");
    for id in [SWORD, HELM] {
        let it = held(&state, id);
        h.ui.windows.marks.set(&it, Some(Mark::Junk));
    }
    let mut requests = h.ui.windows.add_junk(&state);
    assert_eq!(requests.len(), 2);
    h.ui.windows.hold_keep(&state, (0.0, 0.0), &mut requests);
    assert_eq!(requests, [UiRequest::VendorAddToSell { item: HELM }]);
    assert_eq!(h.ui.windows.keep_asked.len(), 1);
}

#[test]
fn ctrl_and_right_click_opens_the_item_menu_to_mark_an_item() {
    let state = carrying();
    let mut h = open(&state, &[WindowId::Inventory]);
    let (x, y) = centre(zone(&h, slot(1)));
    h.move_to(x, y);
    h.input.ctrl = true;
    h.input.down[1] = true;
    h.input.pressed[1] = true;
    let out = h.frame(&state);
    h.input.down[1] = false;
    h.input.released[1] = true;
    h.input.ctrl = false;
    assert!(
        !out.requests.contains(&UiRequest::Examine(HELM)),
        "it opens the menu instead of examining"
    );
    h.frame(&state);
    let menu =
        h.ui.windows
            .item_menu
            .as_ref()
            .expect("the item menu is open")
            .at;
    assert_eq!((menu.x, menu.y), (x, y), "it hangs from the pointer");
    // The menu's rows are nav stops 26 high; an unmarked item's last two are Mark as Keep
    // and Mark as Junk.
    let mut rows: Vec<Rect> = h
        .input
        .nav
        .last
        .targets
        .iter()
        .map(|t| t.rect)
        .filter(|r| (r.h - 26.0).abs() < 0.5 && r.w > 40.0 && r.y > menu.y)
        .collect();
    rows.sort_by(|a, b| a.y.partial_cmp(&b.y).unwrap());
    let junk = rows[rows.len() - 1];
    h.move_to(junk.x + 10.0, junk.y + junk.h / 2.0);
    h.frame(&state);
    h.press();
    h.frame(&state);
    h.release();
    h.frame(&state);
    assert_eq!(
        h.ui.windows.marks.get(&held(&state, HELM)),
        Some(Mark::Junk)
    );
    assert!(h.ui.windows.item_menu.is_none());
}

#[test]
fn add_junk_puts_every_junk_item_not_yet_listed_on_the_sell_list() {
    let mut state = carrying();
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    h.ui.windows.marks.set(&held(&state, BAG), Some(Mark::Junk));
    h.ui.windows.marks.set(&held(&state, GEM), Some(Mark::Junk));
    h.ui.windows
        .marks
        .set(&held(&state, SWORD), Some(Mark::Keep));
    assert_eq!(
        h.ui.windows.add_junk(&state),
        vec![
            UiRequest::VendorAddToSell { item: BAG },
            UiRequest::VendorAddToSell { item: GEM },
        ]
    );
    state.shop = Some(ShopView {
        open: true,
        sell_mode: true,
        sell_list: vec![pyreal_client_contract::view::ShopRow {
            item: BAG,
            ..Default::default()
        }],
        ..ShopView::default()
    });
    assert_eq!(
        h.ui.windows.add_junk(&state),
        vec![UiRequest::VendorAddToSell { item: GEM }]
    );
}

#[test]
fn a_mark_does_not_carry_to_a_new_item_given_a_recycled_id() {
    let dir = scratch("recycled");
    let mut state = carrying();
    let mut m = Marks::default();
    m.load_for(Some(&dir), "127.0.0.1:9000", "Tester");
    m.set(&held(&state, GEM), Some(Mark::Junk));
    // The opal is sold, and hours later the server gives its id to a new drop.
    let found = item(GEM, "Gold Ring", item_type::JEWELRY);
    state.side_packs[0].1 = vec![Item {
        wcid: 0x0777,
        ..found
    }];
    assert_eq!(m.get(&held(&state, GEM)), None, "a different item");
    let mut h = Harness::new(Default::default());
    h.ui.windows.marks = m;
    h.frame(&state);
    assert!(h.ui.windows.add_junk(&state).is_empty());
    // Seen in the pack, the stale mark is dropped from the file.
    assert!(h.ui.windows.marks.all().is_empty());
    let file = dir.join(marks::file_name("127.0.0.1:9000", "Tester"));
    assert_eq!(std::fs::read_to_string(&file).expect("the file"), "");
    // The same class under another name is not the same item either.
    let mut m = Marks::default();
    let opal = item(GEM, "Black Opal", item_type::GEM);
    m.set(&opal, Some(Mark::Junk));
    let renamed = Item {
        name: "Fire Opal".into(),
        ..opal.clone()
    };
    assert_eq!(m.get(&renamed), None);
    assert_eq!(m.get(&opal), Some(Mark::Junk));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_old_mark_file_still_loads_and_its_junk_marks_are_asked_about() {
    let dir = scratch("old");
    std::fs::create_dir_all(&dir).expect("the folder");
    let file = dir.join(marks::file_name("127.0.0.1:9000", "Tester"));
    std::fs::write(&file, "keep 80000201\njunk 80000205\njunk 80000203\n").expect("written");
    let state = carrying();
    let mut m = Marks::default();
    m.load_for(Some(&dir), "127.0.0.1:9000", "Tester");
    assert_eq!(m.all().len(), 3, "every old line reads");
    // An old Keep mark holds on the id alone, so the item still asks before it goes.
    assert_eq!(m.get(&held(&state, SWORD)), Some(Mark::Keep));
    // An old Junk mark does nothing until the player says it still holds.
    assert_eq!(m.get(&held(&state, GEM)), None);
    let mut h = Harness::new(Default::default());
    h.ui.hud.settings_dir = Some(dir.clone());
    h.frame(&state);
    let asked: Vec<&str> =
        h.ui.windows
            .marks
            .junk_asked
            .iter()
            .map(|q| q.name.as_str())
            .collect();
    assert_eq!(asked, ["Salvaged Iron", "Black Opal"], "asked once each");
    assert!(h.ui.windows.add_junk(&state).is_empty());
    // Enter says yes to the iron, Escape no to the opal.
    h.input.keys.push(vk::ENTER);
    h.frame(&state);
    h.input.keys.push(vk::ESCAPE);
    h.frame(&state);
    h.frame(&state);
    assert!(h.ui.windows.marks.junk_asked.is_empty(), "not asked again");
    let m = &h.ui.windows.marks;
    assert_eq!(m.get(&held(&state, BAG)), Some(Mark::Junk));
    assert_eq!(m.get(&held(&state, GEM)), None);
    assert_eq!(
        std::fs::read_to_string(&file).expect("the file"),
        "keep 80000201 513 Ivory Long Sword\njunk 80000203 515 Salvaged Iron\n",
        "the Keep mark took its item's class and name when seen"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn marks_of_items_no_longer_carried_are_dropped_once_the_items_have_come() {
    let state = carrying();
    let mut m = Marks::default();
    m.set(&held(&state, SWORD), Some(Mark::Keep));
    m.set(
        &item(ObjectId(0x8000_0299), "Sold Axe", 0),
        Some(Mark::Junk),
    );
    m.follow(marks::carried(&state), false);
    assert_eq!(m.all().len(), 2, "kept while the items may still be coming");
    m.follow(marks::carried(&state), true);
    assert_eq!(m.all().keys().copied().collect::<Vec<_>>(), [SWORD]);
}

/// One item with one unsafe fact, and the reason Add Junk gives for keeping it back.
fn unsafe_items() -> Vec<(Item, &'static str)> {
    let base = item(ObjectId(0x8000_0300), "Thing", item_type::MISC);
    let with = |n: u32, f: &dyn Fn(&mut Item)| {
        let mut i = Item {
            id: ObjectId(0x8000_0300 + n),
            name: format!("Thing {n}"),
            ..base.clone()
        };
        f(&mut i);
        i
    };
    vec![
        (with(1, &|i| i.safety.attuned = true), "attuned"),
        (with(2, &|i| i.safety.retained = true), "retained"),
        (with(3, &|i| i.safety.inscribed = true), "inscribed"),
        (with(4, &|i| i.safety.imbued = true), "imbued"),
        (with(5, &|i| i.safety.tinkered = true), "tinkered"),
        (with(6, &|i| i.safety.rare = true), "rare"),
        (with(7, &|i| i.safety.worn = true), "worn or wielded"),
        (with(8, &|i| i.worn = 0x200), "worn or wielded"),
        (with(9, &|i| i.safety.value = Some(0)), "no value"),
        (with(10, &|i| i.safety.value = None), "no value"),
        (with(11, &|i| i.safety.unsellable = true), "cannot be sold"),
        (
            with(12, &|i| i.safety.vendor_refusal = Some(1)),
            "this vendor does not buy it",
        ),
        (
            with(13, &|i| i.safety.vendor_refusal = Some(3)),
            "too cheap for this vendor",
        ),
        (
            with(14, &|i| i.safety.vendor_refusal = Some(4)),
            "too valuable for this vendor",
        ),
        (
            with(15, &|i| i.safety.appraised = false),
            "not appraised yet",
        ),
    ]
}

#[test]
fn add_junk_keeps_back_each_unsafe_item_and_says_why() {
    for (i, why) in unsafe_items() {
        assert_eq!(marks::kept_back(&i), Some(why), "{}", i.name);
    }
    let clean = item(ObjectId(0x8000_0300), "Thing", item_type::MISC);
    assert_eq!(marks::kept_back(&clean), None);
    let accepted = Item {
        safety: SellSafety {
            vendor_refusal: Some(0),
            ..clean.safety
        },
        ..clean.clone()
    };
    assert_eq!(marks::kept_back(&accepted), None, "the vendor takes it");
    // Marked Junk in the pack, only the clean one is listed, and the rest are named.
    let mut state = carrying();
    state.pack = std::iter::once(clean.clone())
        .chain(unsafe_items().into_iter().map(|(i, _)| i))
        .collect();
    state.side_packs.clear();
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    for i in state.pack.clone() {
        h.ui.windows.marks.set(&i, Some(Mark::Junk));
    }
    let plan = h.ui.windows.junk_plan(&state);
    assert_eq!(
        plan.listed,
        vec![UiRequest::VendorAddToSell { item: clean.id }]
    );
    assert_eq!(plan.kept.len(), 15);
    let tip = marks::junk_tip(&plan.kept);
    assert_eq!(tip[0], "Put every item marked Junk on the sell list.");
    assert_eq!(tip[1], "Thing 1. Kept back: attuned.");
    assert_eq!(tip.last().map(String::as_str), Some("7 more kept back."));
}

#[test]
fn the_sell_tab_asks_for_appraisals_of_junk_items_not_yet_appraised() {
    let mut state = carrying();
    for i in &mut state.pack {
        i.safety.appraised = false;
    }
    state.shop = Some(ShopView {
        open: true,
        sell_mode: true,
        ..ShopView::default()
    });
    let mut h = Harness::new(Default::default());
    // Only this ask is counted, so looted items are not assessed on their own.
    h.ui.options.assess_looted = false;
    h.frame(&state);
    h.ui.windows.marks.set(&held(&state, BAG), Some(Mark::Junk));
    h.ui.windows
        .marks
        .set(&held(&state, HELM), Some(Mark::Junk));
    h.ui.windows.marks.set(&held(&state, GEM), Some(Mark::Junk));
    let mut asked = Vec::new();
    // A second of frames, with a quarter of a second between asks.
    for _ in 0..60 {
        asked.extend(
            h.frame(&state)
                .requests
                .into_iter()
                .filter_map(|r| match r {
                    UiRequest::Appraise(id) => Some(id),
                    _ => None,
                }),
        );
    }
    asked.sort();
    assert_eq!(
        asked,
        [HELM, BAG],
        "each once; the gem is already appraised"
    );
}

/// The item `id`'s mark.
fn mark_of(h: &Harness, state: &GameState, id: ObjectId) -> Option<Mark> {
    h.ui.windows.marks.get(&held(state, id))
}

/// A key's action, as the key map hands it on.
fn key(h: &mut Harness, state: &GameState, action: u32) {
    h.input.actions.push(action);
    h.frame(state);
}

/// Selecting `id`, as the game reports it.
fn selecting(state: &GameState, id: ObjectId) -> GameState {
    GameState {
        target: Some(Target {
            id,
            ..Target::default()
        }),
        ..state.clone()
    }
}

#[test]
fn the_mark_keys_mark_the_selected_item_and_take_the_mark_off_again() {
    assert!(pyreal_horizon::ui::takes_action(MARK_KEEP.0));
    assert!(pyreal_horizon::ui::takes_action(MARK_JUNK.0));
    let state = selecting(&carrying(), SWORD);
    let mut h = open(&state, &[WindowId::Inventory]);
    key(&mut h, &state, MARK_KEEP.0);
    assert_eq!(mark_of(&h, &state, SWORD), Some(Mark::Keep));
    key(&mut h, &state, MARK_JUNK.0);
    assert_eq!(
        mark_of(&h, &state, SWORD),
        Some(Mark::Junk),
        "Junk takes Keep's place"
    );
    key(&mut h, &state, MARK_JUNK.0);
    assert_eq!(
        mark_of(&h, &state, SWORD),
        None,
        "the same key again takes it off"
    );
    // With nothing selected, nothing is marked.
    let none = carrying();
    h.frame(&none);
    key(&mut h, &none, MARK_KEEP.0);
    assert!(h.ui.windows.marks.all().is_empty());
}

#[test]
fn a_mark_key_with_a_group_picked_marks_the_whole_group() {
    let state = selecting(&carrying(), HELM);
    let mut h = open(&state, &[WindowId::Inventory]);
    h.ui.windows.picked = vec![SWORD, BAG];
    h.frame(&state);
    key(&mut h, &state, MARK_JUNK.0);
    assert_eq!(mark_of(&h, &state, SWORD), Some(Mark::Junk));
    assert_eq!(mark_of(&h, &state, BAG), Some(Mark::Junk));
    assert_eq!(
        mark_of(&h, &state, HELM),
        None,
        "the group, as its rims show"
    );
    key(&mut h, &state, MARK_JUNK.0);
    assert_eq!(
        mark_of(&h, &state, SWORD),
        None,
        "again takes it off them all"
    );
    assert_eq!(mark_of(&h, &state, BAG), None);
}

/// The Keep and Junk buttons, left to right: the inventory's square buttons between Tidy and
/// Filter.
fn mark_buttons(h: &Harness) -> Vec<Rect> {
    let mut r: Vec<Rect> = h
        .input
        .nav
        .last
        .targets
        .iter()
        .map(|t| t.rect)
        .filter(|r| (r.w - 34.0).abs() < 0.5 && (r.h - 26.0).abs() < 0.5)
        .collect();
    // The header's row: the Loot Sorting button at the foot is as large.
    let top = r.iter().map(|b| b.y).fold(f32::MAX, f32::min);
    r.retain(|b| (b.y - top).abs() < 0.5);
    r.sort_by(|a, b| a.x.partial_cmp(&b.x).unwrap());
    if r.len() == 4 {
        r.remove(3);
        r.remove(0);
    }
    r
}

fn click(h: &mut Harness, state: &GameState, r: Rect) {
    let (x, y) = centre(r);
    h.move_to(x, y);
    h.frame(state);
    h.press();
    h.frame(state);
    h.release();
    h.frame(state);
}

#[test]
fn the_keep_and_junk_buttons_mark_the_selection_and_again_take_the_mark_off() {
    let state = selecting(&carrying(), HELM);
    let mut h = open(&state, &[WindowId::Inventory]);
    let buttons = mark_buttons(&h);
    assert_eq!(buttons.len(), 2, "Keep and Junk beside Filter: {buttons:?}");
    let (keep, junk) = (buttons[0], buttons[1]);
    click(&mut h, &state, keep);
    assert_eq!(mark_of(&h, &state, HELM), Some(Mark::Keep));
    click(&mut h, &state, keep);
    assert_eq!(mark_of(&h, &state, HELM), None);
    click(&mut h, &state, junk);
    assert_eq!(mark_of(&h, &state, HELM), Some(Mark::Junk));
    // A group takes the mark on every item.
    h.ui.windows.picked = vec![SWORD, BAG];
    h.frame(&state);
    click(&mut h, &state, keep);
    assert_eq!(mark_of(&h, &state, SWORD), Some(Mark::Keep));
    assert_eq!(mark_of(&h, &state, BAG), Some(Mark::Keep));
    assert_eq!(mark_of(&h, &state, HELM), Some(Mark::Junk));
    // The group bar has the pair too, lower down and as tall as its other buttons.
    let bar: Vec<Rect> = h
        .input
        .nav
        .last
        .targets
        .iter()
        .map(|t| t.rect)
        .filter(|r| (r.w - 34.0).abs() < 0.5 && (r.h - 28.0).abs() < 0.5 && r.y > keep.y)
        .collect();
    assert_eq!(bar.len(), 2, "Keep and Junk on the group bar: {bar:?}");
    let bar_junk = if bar[0].x > bar[1].x { bar[0] } else { bar[1] };
    click(&mut h, &state, bar_junk);
    assert_eq!(mark_of(&h, &state, SWORD), Some(Mark::Junk));
    assert_eq!(mark_of(&h, &state, BAG), Some(Mark::Junk));
    click(&mut h, &state, keep);
    // With nothing selected, they do nothing.
    let none = carrying();
    h.ui.windows.picked.clear();
    h.frame(&none);
    click(&mut h, &none, junk);
    assert_eq!(mark_of(&h, &state, SWORD), Some(Mark::Keep));
}

#[test]
fn a_mark_key_marks_the_selected_item_with_the_pointer_resting_on_another() {
    let state = selecting(&carrying(), HELM);
    let mut h = open(&state, &[WindowId::Inventory]);
    // The helm is selected; the pointer has drifted onto the sword beside it.
    let (x, y) = centre(zone(&h, slot(0)));
    h.move_to(x, y);
    h.frame(&state);
    key(&mut h, &state, MARK_JUNK.0);
    assert_eq!(
        mark_of(&h, &state, HELM),
        Some(Mark::Junk),
        "the selected helm"
    );
    assert_eq!(
        mark_of(&h, &state, SWORD),
        None,
        "not the sword under the pointer"
    );
}

#[test]
fn a_mark_key_marks_the_selected_item_after_the_pack_shifts_under_the_pointer() {
    let state = selecting(&carrying(), SWORD);
    let mut h = open(&state, &[WindowId::Inventory]);
    let (x, y) = centre(zone(&h, slot(0)));
    h.move_to(x, y);
    h.frame(&state);
    // The sword goes into the sack (loot sorting, say) and the helm moves up into its slot,
    // under the pointer that has not moved.
    let mut moved = state.clone();
    let sword = moved.pack.remove(0);
    moved.side_packs[0].1.push(sword);
    h.frame(&moved);
    h.frame(&moved);
    key(&mut h, &moved, MARK_JUNK.0);
    assert_eq!(
        mark_of(&h, &moved, SWORD),
        Some(Mark::Junk),
        "the selected sword"
    );
    assert_eq!(
        mark_of(&h, &moved, HELM),
        None,
        "not the helm now under the pointer"
    );
}

#[test]
fn the_marks_reach_automation_with_auto_loot_and_auto_sell_off() {
    let state = carrying();
    let mut h = Harness::new(pyreal_horizon::options::HorizonOptions::default());
    h.frame(&state);
    h.ui.windows
        .marks
        .set(&held(&state, SWORD), Some(Mark::Keep));
    h.ui.windows.marks.set(&held(&state, BAG), Some(Mark::Junk));
    h.frame(&state);
    let (serial, marks) = &h.ui.windows.automation_marks;
    assert!(*serial > 0);
    assert_eq!(
        marks.iter().map(|(id, m)| (*id, *m)).collect::<Vec<_>>(),
        [(SWORD.0, Mark::Keep), (BAG.0, Mark::Junk)]
    );
}

/// Mark Sell Loot As Junk: what Auto-Loot hands over is marked where it has no mark, and
/// automation is told.
#[test]
fn what_auto_loot_sells_is_marked_junk_and_a_keep_mark_stays() {
    let state = carrying();
    let mut h = Harness::new(pyreal_horizon::options::HorizonOptions::default());
    h.frame(&state);
    h.ui.windows
        .marks
        .set(&held(&state, SWORD), Some(Mark::Keep));
    h.ui.windows.to_junk = vec![SWORD.0, BAG.0, 0x7FFF_0001];
    h.frame(&state);
    assert_eq!(mark_of(&h, &state, SWORD), Some(Mark::Keep));
    assert_eq!(mark_of(&h, &state, BAG), Some(Mark::Junk));
    assert!(h.ui.windows.to_junk.is_empty());
    assert_eq!(h.ui.windows.automation_marks.1.len(), 2);
    // Taken off, it stays off.
    h.ui.windows.marks.set(&held(&state, BAG), None);
    h.frame(&state);
    assert_eq!(mark_of(&h, &state, BAG), None);
}
