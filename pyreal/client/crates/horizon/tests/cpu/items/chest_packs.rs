//! A chest or corpse holding packs: the loot window lists them beside the chest's own slots, a
//! click shows a pack's contents, and things and packs move in and out of them.

use pyreal_client_contract::view::{DropTarget, SlotDecoration};
use pyreal_client_contract::UiRequest;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::{GameState, Item};
use pyreal_horizon::ui::kit::Drop;
use pyreal_horizon::ui::panels::WindowId;
use pyreal_primitives::ObjectId;

use crate::Harness;

const ME: ObjectId = ObjectId(0x5000_0001);
const CHEST: ObjectId = ObjectId(0x7000_0001);
const CORPSE: ObjectId = ObjectId(0x8000_0020);
const SACK: ObjectId = ObjectId(0x8000_0040);
const POUCH: ObjectId = ObjectId(0x8000_0041);
const GEM: ObjectId = ObjectId(0x8000_0050);
const RING: ObjectId = ObjectId(0x8000_0051);

fn item(id: ObjectId, name: &str) -> Item {
    Item {
        id,
        name: name.into(),
        stack: Some(1),
        ..Item::default()
    }
}

fn pack(id: ObjectId, name: &str, capacity: i32) -> Item {
    Item {
        container: true,
        decoration: Some(SlotDecoration {
            is_container: true,
            items_capacity: capacity,
            ..SlotDecoration::default()
        }),
        ..item(id, name)
    }
}

fn things(n: u32) -> Vec<Item> {
    (0..n)
        .map(|i| item(ObjectId(0x8000_0300 + i), &format!("Thing {i}")))
        .collect()
}

/// `container` open on the ground with `loose` things in it and a Sack (holding a Gem and a
/// Ring) and an empty Pouch.
fn holding_packs(container: ObjectId, name: &str, loose: u32) -> GameState {
    GameState {
        in_world: true,
        name: "Tester".into(),
        player_id: Some(ME),
        main_pack: Some(item(ME, "Tester")),
        loot: Some((container, name.into(), things(loose))),
        loot_look: Some(item(container, name)),
        loot_capacity: Some(102),
        loot_packs: vec![
            (
                pack(SACK, "Sack", 24),
                vec![item(GEM, "Gem"), item(RING, "Ring")],
            ),
            (pack(POUCH, "Pouch", 12), Vec::new()),
        ],
        ..GameState::default()
    }
}

fn open(state: &GameState) -> Harness {
    let mut h = Harness::new(Default::default());
    h.frame(state);
    h.frame(state);
    h
}

fn centre(r: Rect) -> (f32, f32) {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

/// The drop zones this frame whose target passes `target`.
fn zones(h: &Harness, target: impl Fn(&DropTarget) -> bool) -> Vec<Rect> {
    h.ui.drops
        .iter()
        .filter(|(_, t)| matches!(t, Some(Drop::Target(d)) if target(d)))
        .map(|(r, _)| *r)
        .collect()
}

/// The tile in the pack column that takes drops into `id`: the column's tiles are the small
/// zones, the grid's area the large one.
fn column_tile(h: &Harness, id: ObjectId) -> Rect {
    zones(h, |t| *t == DropTarget::Container(id))
        .into_iter()
        .find(|r| r.w < 60.0)
        .unwrap_or_else(|| panic!("{id:?} has a tile in the pack column"))
}

/// The containers the grid's slots take drops into, and how many slots each has.
fn grid_slots(h: &Harness) -> Vec<(ObjectId, usize)> {
    let mut out: Vec<(ObjectId, usize)> = Vec::new();
    for (_, t) in &h.ui.drops {
        if let Some(Drop::Target(DropTarget::ItemListSlot { container, .. })) = t {
            match out.iter_mut().find(|(c, _)| c == container) {
                Some((_, n)) => *n += 1,
                None => out.push((*container, 1)),
            }
        }
    }
    out
}

fn click(h: &mut Harness, state: &GameState, at: (f32, f32)) -> Vec<UiRequest> {
    h.move_to(at.0, at.1);
    h.press();
    let mut requests = h.frame(state).requests;
    h.release();
    requests.extend(h.frame(state).requests);
    requests
}

fn drag(h: &mut Harness, state: &GameState, from: Rect, to: Rect) -> Vec<UiRequest> {
    let (from, to) = (centre(from), centre(to));
    h.move_to(from.0, from.1);
    h.press();
    h.frame(state);
    h.move_to(to.0, to.1);
    h.frame(state);
    h.release();
    h.frame(state).requests
}

fn loot_window(h: &Harness) -> Rect {
    h.ui.windows
        .rects(1.0)
        .into_iter()
        .find(|(w, _)| *w == WindowId::Loot)
        .map(|(_, r)| r)
        .expect("the loot window is open")
}

#[test]
fn a_chest_or_corpse_lists_its_packs_beside_its_own_slots() {
    for (container, name) in [(CHEST, "Chest"), (CORPSE, "Corpse of a Banderling")] {
        let state = holding_packs(container, name, 5);
        let h = open(&state);
        let chest = column_tile(&h, container);
        let sack = column_tile(&h, SACK);
        let pouch = column_tile(&h, POUCH);
        assert!(
            chest.y < sack.y && sack.y < pouch.y,
            "{name}: the chest first, then its packs in order"
        );
        let grid = zones(&h, |t| *t == DropTarget::Container(container))
            .into_iter()
            .find(|r| r.w > 60.0)
            .expect("the grid takes drops into the chest");
        assert!(
            sack.right() <= grid.x,
            "{name}: the column is left of the grid"
        );
        assert_eq!(grid_slots(&h), vec![(container, 32)], "{name}");
        let full = WindowId::Loot.geometry().0;
        assert!(
            loot_window(&h).w > full.0,
            "{name}: the window is wider by the column"
        );
    }
}

#[test]
fn a_chest_without_packs_has_no_pack_column() {
    let mut state = holding_packs(CHEST, "Chest", 5);
    state.loot_packs.clear();
    let h = open(&state);
    assert!(zones(&h, |t| *t == DropTarget::Container(CHEST))
        .iter()
        .all(|r| r.w > 60.0));
    assert_eq!(loot_window(&h).w, WindowId::Loot.geometry().0 .0);
}

/// `state`'s open chest saying it has `places` pack places.
fn with_pack_places(mut state: GameState, places: i32) -> GameState {
    if let Some(look) = &mut state.loot_look {
        look.decoration = Some(SlotDecoration {
            is_container: true,
            containers_capacity: places,
            ..SlotDecoration::default()
        });
    }
    state
}

/// `state`'s open container marked a corpse, saying ten pack places as the server's corpses do.
fn as_corpse(state: GameState) -> GameState {
    let mut state = with_pack_places(state, 10);
    if let Some(d) = state.loot_look.as_mut().and_then(|l| l.decoration.as_mut()) {
        d.bitfield = 0x1 | 0x2000;
    }
    state
}

/// A corpse holding `packs` empty packs and three things, open with the client's own art, and
/// the scroll bar's width in layout units.
fn corpse_with_packs(packs: u32) -> (GameState, Harness, f32) {
    let mut state = as_corpse(holding_packs(CORPSE, "Corpse of Tusker Redeemer", 3));
    state.loot_packs = (0..packs)
        .map(|i| (pack(ObjectId(0x8000_0400 + i), "Pack", 24), Vec::new()))
        .collect();
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    h.frame(&state);
    h.frame(&state);
    let art = pyreal_horizon::art::Art::new(std::sync::Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    ));
    let bar = art
        .piece("scroll.track-top", 1.0)
        .expect("the scroll bar's art")
        .w;
    (state, h, bar)
}

/// The pack column's tiles, top first.
fn column_tiles(h: &Harness) -> Vec<Rect> {
    let mut tiles = zones(h, |t| matches!(t, DropTarget::Container(_)))
        .into_iter()
        .filter(|r| r.w < 60.0)
        .collect::<Vec<_>>();
    tiles.sort_by(|a, b| a.y.total_cmp(&b.y));
    tiles
}

/// The scrolling list the pack column's top tile is in, if the column scrolls.
fn column_list(h: &Harness) -> Option<Rect> {
    let top = *column_tiles(h).first()?;
    let (x, y) = centre(top);
    h.input
        .nav
        .last
        .lists
        .iter()
        .map(|l| l.area)
        .find(|a| a.contains(x, y))
}

#[test]
fn a_corpse_without_packs_has_no_pack_column_though_it_says_ten_pack_places() {
    let (_, h, _) = corpse_with_packs(0);
    assert!(column_tiles(&h).is_empty(), "{:?}", column_tiles(&h));
    assert_eq!(loot_window(&h).w, WindowId::Loot.geometry().0 .0);
    assert_eq!(grid_slots(&h), vec![(CORPSE, 32)]);
}

#[test]
fn a_corpse_holding_a_few_packs_lists_them_without_a_scroll_bar() {
    let (_, h, _) = corpse_with_packs(2);
    assert_eq!(
        column_tiles(&h).len(),
        3,
        "the corpse and its two packs, no empty places"
    );
    assert_eq!(column_list(&h), None, "the column fits and does not scroll");
    assert_eq!(loot_window(&h).w, WindowId::Loot.geometry().0 .0 + 60.0);
}

#[test]
fn a_pack_column_taller_than_the_window_scrolls_with_its_bar_beside_the_tiles() {
    let (_, h, bar) = corpse_with_packs(8);
    let list = column_list(&h).expect("nine tiles overflow the column, so it scrolls");
    let k = h.ui.layout_scale(h.screen);
    let bar_left = list.right() - bar * k;
    let tiles = column_tiles(&h);
    assert!(
        tiles.len() < 9,
        "some tiles are scrolled out of sight: {tiles:?}"
    );
    for t in &tiles {
        assert!(
            t.right() < bar_left,
            "tile {t:?} runs under the bar at {bar_left}"
        );
    }
    let grid = zones(&h, |t| *t == DropTarget::Container(CORPSE))
        .into_iter()
        .find(|r| r.w > 60.0)
        .expect("the grid takes drops into the corpse");
    assert!(
        list.right() <= grid.x,
        "the bar {list:?} is left of the grid {grid:?}"
    );
    assert_eq!(
        loot_window(&h).w,
        WindowId::Loot.geometry().0 .0 + 60.0 + bar + 4.0,
        "the window is wider by the bar's room"
    );
    assert_eq!(
        grid_slots(&h),
        vec![(CORPSE, 32)],
        "the grid keeps its eight columns"
    );
}

#[test]
fn an_empty_house_storage_shows_its_free_pack_place_and_takes_a_pack_there() {
    let mut state = with_pack_places(holding_packs(CHEST, "Storage", 3), 1);
    state.loot_packs.clear();
    let bag = ObjectId(0x8000_0070);
    state.side_packs = vec![(pack(bag, "Bag", 24), Vec::new())];
    let mut h = open(&state);
    h.ui.windows.open(WindowId::Inventory, -1.0);
    h.frame(&state);
    assert_eq!(
        loot_window(&h).w,
        WindowId::Loot.geometry().0 .0 + 60.0,
        "the window is wider by its pack column"
    );
    // The Storage's own tile, then its one free place.
    let mut tiles: Vec<Rect> = zones(&h, |t| *t == DropTarget::Container(CHEST))
        .into_iter()
        .filter(|r| r.w < 60.0)
        .collect();
    tiles.sort_by(|a, b| a.y.total_cmp(&b.y));
    assert_eq!(tiles.len(), 2, "{tiles:?}");
    let bag_tile = zones(&h, |t| *t == DropTarget::Container(bag))
        .into_iter()
        .find(|r| r.w < 60.0)
        .expect("the Bag is in the inventory's pack column");
    let out = drag(&mut h, &state, bag_tile, tiles[1]);
    assert!(
        out.contains(&UiRequest::DragDrop {
            item: bag,
            target: DropTarget::Container(CHEST),
        }),
        "{out:?}"
    );
}

#[test]
fn a_full_chest_shows_no_free_pack_place_and_a_corpse_without_packs_no_column() {
    let state = with_pack_places(holding_packs(CHEST, "Chest", 0), 2);
    let h = open(&state);
    let free = zones(&h, |t| *t == DropTarget::Container(CHEST))
        .into_iter()
        .filter(|r| r.w < 60.0)
        .count();
    assert_eq!(free, 1, "only the Chest's own tile takes drops into it");
    let mut state = as_corpse(holding_packs(CORPSE, "Corpse of Drudge", 2));
    state.loot_packs.clear();
    let h = open(&state);
    assert_eq!(loot_window(&h).w, WindowId::Loot.geometry().0 .0);
}

#[test]
fn clicking_a_pack_shows_what_it_holds_and_the_chest_s_tile_goes_back() {
    let state = holding_packs(CHEST, "Chest", 5);
    let mut h = open(&state);
    let at = centre(column_tile(&h, SACK));
    let asked = click(&mut h, &state, at);
    assert!(
        !asked.iter().any(|r| matches!(r, UiRequest::Use(_))),
        "showing a pack uses nothing, which would close the chest: {asked:?}"
    );
    h.frame(&state);
    assert_eq!(grid_slots(&h), vec![(SACK, 24)], "the Sack's 24 slots");
    let gem = zones(
        &h,
        |t| matches!(t, DropTarget::ItemListSlot { container, under: Some(GEM), .. } if *container == SACK),
    );
    assert_eq!(gem.len(), 1, "the Sack's Gem is in its first slot");
    let at = centre(column_tile(&h, CHEST));
    click(&mut h, &state, at);
    h.frame(&state);
    assert_eq!(grid_slots(&h), vec![(CHEST, 32)]);
}

#[test]
fn a_pack_taken_out_of_the_chest_leaves_the_chest_s_own_slots_showing() {
    let mut state = holding_packs(CHEST, "Chest", 5);
    let mut h = open(&state);
    let at = centre(column_tile(&h, SACK));
    click(&mut h, &state, at);
    state.loot_packs.remove(0);
    h.frame(&state);
    h.frame(&state);
    assert_eq!(grid_slots(&h), vec![(CHEST, 32)]);
}

#[test]
fn another_chest_opens_on_its_own_slots() {
    let state = holding_packs(CHEST, "Chest", 5);
    let mut h = open(&state);
    let at = centre(column_tile(&h, SACK));
    click(&mut h, &state, at);
    let other = holding_packs(CORPSE, "Corpse of a Banderling", 1);
    h.frame(&other);
    h.frame(&other);
    assert_eq!(grid_slots(&h), vec![(CORPSE, 32)]);
}

#[test]
fn a_thing_dropped_on_a_pack_s_tile_goes_in_that_pack() {
    let state = holding_packs(CHEST, "Chest", 5);
    let mut h = open(&state);
    let first = zones(
        &h,
        |t| matches!(t, DropTarget::ItemListSlot { container, index: 0, .. } if *container == CHEST),
    )[0];
    let to = column_tile(&h, POUCH);
    let asked = drag(&mut h, &state, first, to);
    assert!(
        asked.contains(&UiRequest::DragDrop {
            item: ObjectId(0x8000_0300),
            target: DropTarget::Container(POUCH),
        }),
        "{asked:?}"
    );
}

#[test]
fn a_thing_in_a_chest_s_pack_is_dragged_out_and_another_dropped_in() {
    let mut state = holding_packs(CHEST, "Chest", 0);
    state.pack = vec![item(ObjectId(0x8000_0060), "Potion")];
    let mut h = open(&state);
    h.ui.windows.open(WindowId::Inventory, -1.0);
    let at = centre(column_tile(&h, SACK));
    click(&mut h, &state, at);
    h.frame(&state);
    let gem = zones(
        &h,
        |t| matches!(t, DropTarget::ItemListSlot { container, under: Some(GEM), .. } if *container == SACK),
    )[0];
    let main = zones(
        &h,
        |t| matches!(t, DropTarget::ItemListSlot { container, index: 1, .. } if *container == ME),
    )[0];
    let out = drag(&mut h, &state, gem, main);
    assert!(
        out.iter().any(|r| matches!(
            r,
            UiRequest::DragDrop {
                item: GEM,
                target: DropTarget::ItemListSlot { container: ME, .. }
            }
        )),
        "the Gem goes to the main pack: {out:?}"
    );
    h.frame(&state);
    let potion = zones(
        &h,
        |t| matches!(t, DropTarget::ItemListSlot { container, index: 0, .. } if *container == ME),
    )[0];
    let empty = zones(
        &h,
        |t| matches!(t, DropTarget::ItemListSlot { container, under: None, .. } if *container == SACK),
    )[0];
    let back = drag(&mut h, &state, potion, empty);
    assert!(
        back.iter().any(|r| matches!(
            r,
            UiRequest::DragDrop {
                item: ObjectId(0x8000_0060),
                target: DropTarget::ItemListSlot {
                    container: SACK,
                    ..
                }
            }
        )),
        "the Potion goes in the Sack: {back:?}"
    );
}

#[test]
fn a_pack_is_dragged_out_of_the_chest_and_one_dropped_on_the_column_goes_in_the_chest() {
    let mut state = holding_packs(CHEST, "Chest", 0);
    let mut h = open(&state);
    h.ui.windows.open(WindowId::Inventory, -1.0);
    h.frame(&state);
    let sack = column_tile(&h, SACK);
    let main = zones(
        &h,
        |t| matches!(t, DropTarget::ItemListSlot { container, index: 0, .. } if *container == ME),
    )[0];
    let out = drag(&mut h, &state, sack, main);
    assert!(
        out.iter()
            .any(|r| matches!(r, UiRequest::DragDrop { item: SACK, .. })),
        "the Sack is carried out: {out:?}"
    );
    // A pack of the player's dropped on a pack in the chest goes in the chest, as a pack can't
    // go in a pack.
    let bag = ObjectId(0x8000_0070);
    state.side_packs = vec![(pack(bag, "Bag", 24), Vec::new())];
    h.frame(&state);
    let bag_tile = zones(&h, |t| *t == DropTarget::Container(bag))
        .into_iter()
        .find(|r| r.w < 60.0)
        .expect("the Bag is in the inventory's pack column");
    let to = column_tile(&h, POUCH);
    let out = drag(&mut h, &state, bag_tile, to);
    assert!(
        out.contains(&UiRequest::DragDrop {
            item: bag,
            target: DropTarget::Container(CHEST),
        }),
        "{out:?}"
    );
}

#[test]
fn a_double_click_takes_a_thing_in_a_chest_s_pack_to_the_backpack() {
    let state = holding_packs(CHEST, "Chest", 0);
    let mut h = open(&state);
    let at = centre(column_tile(&h, SACK));
    click(&mut h, &state, at);
    h.frame(&state);
    let gem = centre(
        zones(
            &h,
            |t| matches!(t, DropTarget::ItemListSlot { container, under: Some(GEM), .. } if *container == SACK),
        )[0],
    );
    h.move_to(gem.0, gem.1);
    h.press();
    h.frame(&state);
    h.release();
    h.frame(&state);
    h.press();
    h.input.double = true;
    let out = h.frame(&state).requests;
    assert!(
        out.contains(&UiRequest::DragDrop {
            item: GEM,
            target: DropTarget::BackpackButton,
        }),
        "{out:?}"
    );
    assert!(!out.contains(&UiRequest::Use(GEM)), "{out:?}");
}

#[test]
fn loot_all_takes_a_chest_that_holds_only_packs() {
    use pyreal_client_contract::actions::pyreal::LOOT_ALL;
    let state = holding_packs(CHEST, "Chest", 0);
    let mut h = open(&state);
    h.input.actions.push(LOOT_ALL.0);
    assert!(h
        .frame(&state)
        .requests
        .contains(&UiRequest::LootAll(CHEST)));
}

/// A chest of 102 holding 60 things shows every one of them, the grid growing past its four
/// rows and scrolling to the last.
#[test]
fn a_chest_holding_more_than_thirty_two_things_shows_them_all() {
    let mut state = holding_packs(CHEST, "Chest", 60);
    state.loot_packs.clear();
    let mut h = open(&state);
    let slot = |h: &Harness, n: usize| {
        zones(
            h,
            |t| matches!(t, DropTarget::ItemListSlot { container, under: Some(id), .. } if *container == CHEST && *id == ObjectId(0x8000_0300 + u32::try_from(n).unwrap())),
        )
    };
    assert_eq!(slot(&h, 0).len(), 1);
    assert!(slot(&h, 59).is_empty(), "the last row is below the fold");
    let first = centre(slot(&h, 0)[0]);
    h.move_to(first.0, first.1);
    for _ in 0..10 {
        h.input.wheel = -1.0;
        h.frame(&state);
    }
    assert_eq!(slot(&h, 59).len(), 1, "the 60th thing scrolls into view");
}
