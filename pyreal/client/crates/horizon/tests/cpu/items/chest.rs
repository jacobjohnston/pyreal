//! Loot Pack, Deposit and the broom in the loot window, and their rows in the menus of the chest,
//! its packs and the player's own packs.

use pyreal_client_contract::view::{
    DropTarget, ItemRunKind, ItemRunProgress, ItemStep, ShopRow, ShopView, SlotDecoration,
};
use pyreal_client_contract::UiRequest;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::{GameState, Item};
use pyreal_horizon::ui::kit::Drop;
use pyreal_horizon::ui::panels::chest::From;
use pyreal_horizon::ui::panels::marks::Mark;
use pyreal_horizon::ui::panels::WindowId;
use pyreal_primitives::ObjectId;
use pyreal_rules::weenie::item_type as t;

use crate::Harness;

const ME: ObjectId = ObjectId(0x5000_0001);
const POUCH: ObjectId = ObjectId(0x8000_0100);
const CHEST: ObjectId = ObjectId(0x7000_0001);
const SACK: ObjectId = ObjectId(0x8000_0200);
const EMPTY: ObjectId = ObjectId(0x8000_0201);

fn item(id: u32, name: &str, wcid: u32, stack: u32) -> Item {
    Item {
        id: ObjectId(0x8000_0000 + id),
        name: name.into(),
        wcid,
        stack: Some(stack),
        decoration: Some(SlotDecoration {
            obj_type: t::SPELL_COMPONENTS,
            ..SlotDecoration::default()
        }),
        ..Item::default()
    }
}

fn pack(id: ObjectId, name: &str) -> Item {
    Item {
        id,
        name: name.into(),
        container: true,
        decoration: Some(SlotDecoration {
            is_container: true,
            items_capacity: 24,
            ..SlotDecoration::default()
        }),
        ..Item::default()
    }
}

/// Tapers and scarabs in the main pack, tapers in a Pouch, and a house's chest open with tapers
/// and scarabs in it, a Sack of scarabs and an empty Pack.
fn at_the_chest() -> GameState {
    GameState {
        in_world: true,
        name: "Tester".into(),
        address: "127.0.0.1:9000".into(),
        player_id: Some(ME),
        main_pack: Some(Item {
            id: ME,
            container: true,
            ..Item::default()
        }),
        pack: vec![
            item(1, "Taper", 10, 5),
            item(2, "Helm", 11, 1),
            item(3, "Scarab", 12, 7),
        ],
        side_packs: vec![(pack(POUCH, "Pouch"), vec![item(4, "Taper", 10, 100)])],
        loot: Some((
            CHEST,
            "Storage".into(),
            vec![
                item(0x21, "Taper", 10, 3),
                item(0x22, "Scarab", 12, 2),
                item(0x23, "Taper", 10, 9),
            ],
        )),
        loot_look: Some(pack(CHEST, "Storage")),
        loot_capacity: Some(120),
        loot_packs: vec![
            (
                pack(SACK, "Sack"),
                vec![item(0x31, "Scarab", 12, 4), item(0x32, "Scarab", 12, 6)],
            ),
            (pack(EMPTY, "Pack"), Vec::new()),
        ],
        loot_stores: true,
        deposits: [1, 3, 4].map(|i| ObjectId(0x8000_0000 + i)).to_vec(),
        ..GameState::default()
    }
}

fn open(state: &GameState) -> Harness {
    let mut h = Harness::with_built_in_art();
    h.ui.windows.open(WindowId::Inventory, -1.0);
    h.frame(state);
    h.frame(state);
    h
}

fn click(h: &mut Harness, state: &GameState, at: (f32, f32), button: usize) -> Vec<UiRequest> {
    h.move_to(at.0, at.1);
    h.frame(state);
    h.input.down[button] = true;
    h.input.pressed[button] = true;
    let mut requests = h.frame(state).requests;
    h.input.down[button] = false;
    h.input.released[button] = true;
    requests.extend(h.frame(state).requests);
    requests
}

/// The tile whose drops go into `id`: the loot window's pack column, or the inventory's.
fn tile(h: &Harness, id: ObjectId) -> (f32, f32) {
    h.ui.drops
        .iter()
        .find(|(r, d)| {
            r.w < 60.0 && matches!(d, Some(Drop::Target(DropTarget::Container(c))) if *c == id)
        })
        .map(|(r, _)| (r.x + r.w / 2.0, r.y + r.h / 2.0))
        .expect("the pack's tile")
}

/// The loot window's button whose tooltip is titled `title`, looked for along its head and foot.
fn button(h: &mut Harness, state: &GameState, title: &str) -> Option<(f32, f32)> {
    let r =
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(w, _)| *w == WindowId::Loot)
            .map(|(_, r)| r)
            .expect("the loot window is open");
    for y in [
        r.y + 36.0,
        r.y + 44.0,
        r.bottom() - 28.0,
        r.bottom() - 20.0,
        r.bottom() - 14.0,
    ] {
        let mut x = r.right() - 12.0;
        while x > r.x + 80.0 {
            h.move_to(x, y);
            h.frame(state);
            if h.ui.windows.tip().is_some_and(|(t, _)| t == title) {
                return Some((x - 6.0, y));
            }
            x -= 12.0;
        }
    }
    None
}

fn run(requests: &[UiRequest]) -> Option<(ItemRunKind, &[ItemStep])> {
    requests.iter().find_map(|r| match r {
        UiRequest::ItemRun { kind, steps } => Some((*kind, steps.as_slice())),
        _ => None,
    })
}

/// The ids, less the items' base, a run of deposits names.
fn deposited(request: Option<UiRequest>) -> Vec<u32> {
    let Some(UiRequest::ItemRun { kind, steps }) = request else {
        return Vec::new();
    };
    assert_eq!(kind, ItemRunKind::Deposit);
    steps
        .iter()
        .map(|s| match s {
            ItemStep::Deposit { item } => item.0 - 0x8000_0000,
            other => panic!("{other:?} in a deposit"),
        })
        .collect()
}

fn moves_nothing(asked: &[UiRequest]) -> bool {
    !asked
        .iter()
        .any(|r| matches!(r, UiRequest::LootAll(_) | UiRequest::ItemRun { .. }))
}

#[test]
fn loot_pack_takes_the_pack_shown_and_waits_for_one_with_something_in_it() {
    for stores in [true, false] {
        let mut state = at_the_chest();
        state.loot_stores = stores;
        let mut h = open(&state);
        let at = button(&mut h, &state, "Loot Pack").expect("Loot Pack");
        assert!(
            moves_nothing(&click(&mut h, &state, at, 0)),
            "no pack shown"
        );
        for (shown, wanted) in [(SACK, true), (EMPTY, false)] {
            let on = tile(&h, shown);
            click(&mut h, &state, on, 0);
            let asked = click(&mut h, &state, at, 0);
            assert_eq!(
                asked.contains(&UiRequest::LootAll(shown)),
                wanted,
                "{asked:?}"
            );
        }
        let all = button(&mut h, &state, "Loot All").expect("Loot All");
        assert!(click(&mut h, &state, all, 0).contains(&UiRequest::LootAll(CHEST)));
    }
}

#[test]
fn a_chest_without_packs_has_no_loot_pack_button() {
    let mut state = at_the_chest();
    state.loot_packs.clear();
    let mut h = open(&state);
    assert!(button(&mut h, &state, "Loot Pack").is_none());
    assert!(button(&mut h, &state, "Deposit").is_some());
}

#[test]
fn only_a_chest_the_player_stores_things_in_offers_deposit_and_the_broom() {
    let mut state = at_the_chest();
    let mut h = open(&state);
    assert!(button(&mut h, &state, "Deposit").is_some());
    assert!(button(&mut h, &state, "Tidy Chest").is_some());
    // A world that turns tidying off.
    let mut policy = pyreal_plugin_api::WorldPolicy::unpublished();
    policy
        .features
        .insert("tidy_pack".into(), pyreal_plugin_api::FeatureRule::Deny);
    let kept = std::mem::replace(&mut state.world_policy, std::sync::Arc::new(policy));
    assert!(button(&mut h, &state, "Deposit").is_none());
    assert!(button(&mut h, &state, "Loot Pack").is_some());
    state.world_policy = kept;
    // A corpse or a dungeon's chest.
    state.loot_stores = false;
    assert!(button(&mut h, &state, "Deposit").is_none());
    assert!(button(&mut h, &state, "Tidy Chest").is_none());
    let w = &h.ui.windows;
    assert_eq!(w.deposit_request(&state, From::All), None);
    assert_eq!(w.chest_tidy_request(&state, CHEST), None);
    assert_eq!(w.whole_chest_tidy_request(&state), None);
}

#[test]
fn the_broom_tidies_the_slots_shown_with_the_inventorys_own_plan() {
    use pyreal_horizon::ui::panels::tidy::plan;
    let state = at_the_chest();
    let mut h = open(&state);
    let at = button(&mut h, &state, "Tidy Chest").expect("the broom");
    let loose = &state.loot.as_ref().unwrap().2;
    let asked = click(&mut h, &state, at, 0);
    let expected = plan(CHEST, loose, |_| None);
    assert!(expected.contains(&ItemStep::Merge {
        item: ObjectId(0x8000_0021),
        into: ObjectId(0x8000_0023)
    }));
    assert_eq!(run(&asked), Some((ItemRunKind::TidyChest, &expected[..])));
    let on = tile(&h, SACK);
    click(&mut h, &state, on, 0);
    let asked = click(&mut h, &state, at, 0);
    let sack = plan(SACK, &state.loot_packs[0].1, |_| None);
    assert_eq!(run(&asked), Some((ItemRunKind::TidyChest, &sack[..])));
    let whole = h.ui.windows.whole_chest_tidy_request(&state);
    assert_eq!(
        whole,
        Some(UiRequest::ItemRun {
            kind: ItemRunKind::TidyChest,
            steps: [expected, sack].concat(),
        })
    );
}

#[test]
fn deposit_takes_the_main_pack_and_the_menus_take_one_pack_or_all() {
    let state = at_the_chest();
    let mut h = open(&state);
    let at = button(&mut h, &state, "Deposit").expect("Deposit");
    let asked = click(&mut h, &state, at, 0);
    let from_main = asked
        .into_iter()
        .find(|r| matches!(r, UiRequest::ItemRun { .. }));
    assert_eq!(deposited(from_main), [1, 3], "the Helm has no stack there");
    let w = &h.ui.windows;
    assert_eq!(deposited(w.deposit_request(&state, From::Pack(1))), [4]);
    assert_eq!(deposited(w.deposit_request(&state, From::All)), [1, 3, 4]);
}

#[test]
fn deposit_leaves_marked_attuned_and_listed_items_with_the_player_and_takes_ruled_ones() {
    let mut state = at_the_chest();
    let mut h = open(&state);
    let all = |h: &Harness, s: &GameState| deposited(h.ui.windows.deposit_request(s, From::All));
    for mark in [Mark::Keep, Mark::Junk] {
        h.ui.windows.marks.set(&state.pack[0], Some(mark));
        assert_eq!(all(&h, &state), [3, 4], "{mark:?}");
    }
    h.ui.windows.marks.set(&state.pack[0], None);
    state.pack[2].attuned = true;
    assert_eq!(all(&h, &state), [1, 4]);
    state.shop = Some(ShopView {
        sell_list: vec![ShopRow {
            item: state.pack[0].id,
            ..ShopRow::default()
        }],
        ..ShopView::default()
    });
    assert_eq!(all(&h, &state), [4]);
    state.shop = None;
    let taper = state.pack[0].clone();
    h.ui.windows.sort_loot = true;
    h.ui.windows.sort_rules.send_to(&taper, None, POUCH);
    assert_eq!(all(&h, &state), [1, 4], "a sorting rule keeps nothing back");
}

#[test]
fn a_run_in_the_chest_shows_stop_and_starts_nothing_else() {
    let mut state = at_the_chest();
    let mut h = open(&state);
    let deposit = button(&mut h, &state, "Deposit").expect("Deposit");
    let broom = button(&mut h, &state, "Tidy Chest").expect("the broom");
    let loot_all = button(&mut h, &state, "Loot All").expect("Loot All");
    for (kind, stop, other) in [
        (ItemRunKind::Deposit, deposit, broom),
        (ItemRunKind::TidyChest, broom, deposit),
    ] {
        state.item_run = Some(ItemRunProgress {
            kind,
            done: 1,
            total: 4,
        });
        assert!(click(&mut h, &state, stop, 0).contains(&UiRequest::StopItemRun));
        for at in [other, loot_all] {
            let asked = click(&mut h, &state, at, 0);
            assert!(moves_nothing(&asked), "{kind:?}: {asked:?}");
            assert!(!asked.contains(&UiRequest::StopItemRun));
        }
    }
    state.item_run = None;
    state.looting_all = true;
    assert!(click(&mut h, &state, loot_all, 0).contains(&UiRequest::StopLootAll));
    for at in [deposit, broom] {
        assert!(moves_nothing(&click(&mut h, &state, at, 0)));
    }
}

/// The rows of the open item menu, top to bottom.
fn rows(h: &Harness) -> Vec<Rect> {
    let menu = h.ui.windows.pad_box.expect("the menu is drawn");
    let mut rows: Vec<Rect> = h
        .input
        .nav
        .last
        .targets
        .iter()
        .map(|t| t.rect)
        .filter(|r| (r.h - 26.0).abs() < 0.5 && menu.contains(r.x + 1.0, r.y + 1.0))
        .collect();
    rows.sort_by(|a, b| a.y.partial_cmp(&b.y).unwrap());
    rows
}

/// Right-click `id`'s tile and choose the menu's row `row`.
fn from_menu(state: &GameState, id: ObjectId, row: usize) -> Vec<UiRequest> {
    let mut h = open(state);
    let on = tile(&h, id);
    click(&mut h, state, on, 1);
    assert_eq!(h.ui.windows.item_menu.as_ref().unwrap().item.id, id);
    h.frame(state);
    let r = rows(&h)[row];
    click(&mut h, state, (r.x + 10.0, r.y + r.h / 2.0), 0)
}

#[test]
fn the_menus_of_the_chest_and_the_packs_do_what_their_rows_say() {
    let state = at_the_chest();
    assert!(from_menu(&state, CHEST, 0).contains(&UiRequest::LootAll(CHEST)));
    let main = from_menu(&state, CHEST, 1).into_iter().next();
    assert_eq!(deposited(main), [1, 3]);
    let all = from_menu(&state, CHEST, 2).into_iter().next();
    assert_eq!(deposited(all), [1, 3, 4]);
    let w = open(&state).ui.windows;
    let tidy = from_menu(&state, CHEST, 3);
    assert!(tidy.contains(&w.chest_tidy_request(&state, CHEST).unwrap()));
    let whole = from_menu(&state, CHEST, 4);
    assert!(whole.contains(&w.whole_chest_tidy_request(&state).unwrap()));
    assert!(from_menu(&state, SACK, 0).contains(&UiRequest::LootAll(SACK)));
    let tidy = from_menu(&state, SACK, 1);
    assert!(tidy.contains(&w.chest_tidy_request(&state, SACK).unwrap()));
    let pouch = from_menu(&state, POUCH, 0).into_iter().next();
    assert_eq!(deposited(pouch), [4]);
}

#[test]
fn a_corpse_s_packs_offer_loot_pack_alone_and_no_chest_open_offers_no_deposit() {
    let mut state = at_the_chest();
    state.loot_stores = false;
    assert!(from_menu(&state, SACK, 0).contains(&UiRequest::LootAll(SACK)));
    assert!(moves_nothing(&from_menu(&state, SACK, 2)), "Examine");
    let h = open(&state);
    assert_eq!(h.ui.windows.deposit_request(&state, From::Pack(1)), None);
    state.loot = None;
    state.loot_stores = true;
    assert_eq!(h.ui.windows.deposit_request(&state, From::Pack(1)), None);
}
