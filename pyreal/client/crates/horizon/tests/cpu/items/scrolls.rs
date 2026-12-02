//! Spell scrolls: Learn All New Spells in a scroll's menu, its question and its run, and the
//! vendor's Add New Spells.

use pyreal_client_contract::view::{
    DropTarget, ItemRunKind, ItemRunProgress, ItemStep, LearnableScrolls, ShopRow, ShopView,
    SlotDecoration,
};
use pyreal_client_contract::UiRequest;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::{GameState, Item};
use pyreal_horizon::ui::input::vk;
use pyreal_horizon::ui::kit::Drop;
use pyreal_horizon::ui::panels::WindowId;
use pyreal_primitives::ObjectId;
use pyreal_rules::weenie::item_type;

use crate::Harness;

const ME: ObjectId = ObjectId(0x5000_0001);
const HEAL: ObjectId = ObjectId(0x8000_0501);
const ARMOR: ObjectId = ObjectId(0x8000_0502);
const KNOWN: ObjectId = ObjectId(0x8000_0503);
const WAR: ObjectId = ObjectId(0x8000_0504);
const HARD: ObjectId = ObjectId(0x8000_0505);
const STOCK_A: ObjectId = ObjectId(0x8000_0601);
const STOCK_B: ObjectId = ObjectId(0x8000_0602);

fn scroll(id: ObjectId, name: &str) -> Item {
    Item {
        id,
        name: name.into(),
        stack: Some(1),
        wcid: id.0 & 0xFFFF,
        decoration: Some(SlotDecoration {
            obj_type: item_type::WRITABLE,
            ..SlotDecoration::default()
        }),
        ..Item::default()
    }
}

/// Three scrolls carried, the first two of spells not known.
fn carrying() -> GameState {
    GameState {
        in_world: true,
        name: "Tester".into(),
        address: "127.0.0.1:9000".into(),
        player_id: Some(ME),
        pack: vec![
            scroll(HEAL, "Scroll of Heal Self II"),
            scroll(ARMOR, "Scroll of Armor Self III"),
            scroll(KNOWN, "Scroll of Heal Self I"),
        ],
        unknown_scrolls: vec![HEAL, ARMOR],
        learnable_scrolls: LearnableScrolls {
            read: vec![HEAL, ARMOR],
            ..LearnableScrolls::default()
        },
        ..GameState::default()
    }
}

/// [`carrying`] and a scroll of a War Magic spell not known, a school the character is not
/// trained in, and a Life Magic one the skill is too low for.
fn carrying_more() -> GameState {
    let mut state = carrying();
    state.pack.push(scroll(WAR, "Scroll of Flame Bolt II"));
    state.pack.push(scroll(HARD, "Scroll of Heal Self VI"));
    state.unknown_scrolls.extend([WAR, HARD]);
    state.learnable_scrolls.untrained = 1;
    state.learnable_scrolls.too_low = 1;
    state
}

/// The run that reads `items` in order.
fn reading(items: &[ObjectId]) -> UiRequest {
    UiRequest::ItemRun {
        kind: ItemRunKind::Learn,
        steps: items
            .iter()
            .map(|item| ItemStep::Read { item: *item })
            .collect(),
    }
}

/// Learn All New Spells from the menu of the pack's `index` scroll: the question it puts up, as
/// its text, its yes (empty when there is none) and its second yes.
fn ask_from(
    h: &mut Harness,
    state: &GameState,
    index: u32,
) -> (String, String, Option<(String, UiRequest)>) {
    let r = slot(h, index);
    right_click(h, state, r);
    let row = menu_rows(h)[1];
    click(h, state, row);
    let asked =
        h.ui.windows
            .group_asked
            .clone()
            .expect("the question is up");
    (asked.text, asked.yes, asked.also)
}

fn open(state: &GameState, window: WindowId) -> Harness {
    let mut h = Harness::with_built_in_art();
    h.ui.windows.open(window, -1.0);
    for _ in 0..3 {
        h.frame(state);
    }
    h
}

fn slot(h: &Harness, index: u32) -> Rect {
    h.ui.drops
        .iter()
        .rev()
        .find(|(_, t)| {
            matches!(t, Some(Drop::Target(DropTarget::ItemListSlot { index: i, container, .. }))
                if *i == index && *container == ME)
        })
        .map(|(r, _)| *r)
        .expect("the slot is on screen")
}

fn right_click(h: &mut Harness, state: &GameState, r: Rect) {
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.frame(state);
    h.input.down[1] = true;
    h.input.pressed[1] = true;
    h.frame(state);
    h.input.down[1] = false;
    h.input.released[1] = true;
    h.frame(state);
    h.frame(state);
}

fn click(h: &mut Harness, state: &GameState, r: Rect) -> Vec<UiRequest> {
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.frame(state);
    h.press();
    let mut asked = h.frame(state).requests;
    h.release();
    asked.extend(h.frame(state).requests);
    asked.extend(h.frame(state).requests);
    asked
}

/// The open item menu's rows, top to bottom.
fn menu_rows(h: &Harness) -> Vec<Rect> {
    let menu = h.ui.windows.pad_box.expect("the menu is open");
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

#[test]
fn an_unknown_scroll_s_menu_has_learn_all_new_spells_after_use_and_a_known_one_s_does_not() {
    let state = carrying();
    let mut h = open(&state, WindowId::Inventory);
    let known = slot(&h, 2);
    right_click(&mut h, &state, known);
    let without = menu_rows(&h).len();
    h.ui.windows.item_menu = None;
    h.frame(&state);
    let unknown = slot(&h, 0);
    right_click(&mut h, &state, unknown);
    assert_eq!(menu_rows(&h).len(), without + 1);
}

#[test]
fn learn_all_new_spells_asks_with_the_count_and_reads_them_in_order_on_yes() {
    let state = carrying();
    let mut h = open(&state, WindowId::Inventory);
    let unknown = slot(&h, 1);
    right_click(&mut h, &state, unknown);
    let row = menu_rows(&h)[1];
    click(&mut h, &state, row);
    let asked =
        h.ui.windows
            .group_asked
            .clone()
            .expect("the question is up");
    assert_eq!(asked.title, "Learn All New Spells");
    assert_eq!(
        asked.text,
        "You carry 2 scrolls with spells you do not know. Read them one at a time?"
    );
    assert_eq!(asked.yes, "Read 2");
    h.input.keys.push(vk::ENTER);
    let out = h.frame(&state);
    let run = UiRequest::ItemRun {
        kind: ItemRunKind::Learn,
        steps: vec![
            ItemStep::Read { item: HEAL },
            ItemStep::Read { item: ARMOR },
        ],
    };
    assert!(out.requests.contains(&run), "{:?}", out.requests);
}

#[test]
fn learn_all_new_spells_says_what_the_rule_leaves_out_and_why_and_offers_to_read_all() {
    let state = carrying_more();
    let mut h = open(&state, WindowId::Inventory);
    let (text, yes, also) = ask_from(&mut h, &state, 3);
    assert_eq!(
        text,
        "You carry 4 scrolls with spells you do not know. 1 is from a school of magic you are \
         not trained in. 1 needs more skill in its school of magic than you have. Read the other \
         2, or all 4?"
    );
    assert_eq!(yes, "Read 2");
    assert_eq!(
        also,
        Some(("Read All 4".to_owned(), reading(&[HEAL, ARMOR, WAR, HARD])))
    );
    h.input.keys.push(vk::ENTER);
    let out = h.frame(&state);
    assert!(
        out.requests.contains(&reading(&[HEAL, ARMOR])),
        "Enter reads the ones the rule allows: {:?}",
        out.requests
    );
}

#[test]
fn learn_all_new_spells_with_every_scroll_left_out_still_offers_to_read_them_all() {
    let mut state = carrying_more();
    state.learnable_scrolls.read.clear();
    state.learnable_scrolls.untrained = 3;
    let mut h = open(&state, WindowId::Inventory);
    let (text, yes, also) = ask_from(&mut h, &state, 3);
    assert_eq!(
        text,
        "You carry 4 scrolls with spells you do not know. 3 are from schools of magic you are \
         not trained in. 1 needs more skill in its school of magic than you have. Read all 4 \
         anyway?"
    );
    assert!(yes.is_empty());
    let all = reading(&[HEAL, ARMOR, WAR, HARD]);
    assert_eq!(also, Some(("Read All 4".to_owned(), all.clone())));
    h.input.keys.push(vk::ENTER);
    let out = h.frame(&state);
    assert!(out.requests.contains(&all), "{:?}", out.requests);
}

#[test]
fn a_learning_run_shows_its_progress_with_stop() {
    let mut state = carrying();
    state.item_run = Some(ItemRunProgress {
        kind: ItemRunKind::Learn,
        done: 1,
        total: 2,
    });
    let mut h = open(&state, WindowId::Inventory);
    let inside =
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(w, _)| *w == WindowId::Inventory)
            .map(|(_, r)| r)
            .expect("the inventory");
    let stop = h
        .input
        .nav
        .last
        .targets
        .iter()
        .map(|t| t.rect)
        .filter(|r| (r.h - 28.0).abs() < 0.5 && (r.w - 70.0).abs() < 0.5)
        .find(|r| inside.contains(r.x, r.y))
        .expect("the Stop button");
    let asked = click(&mut h, &state, stop);
    assert!(asked.contains(&UiRequest::StopItemRun), "{asked:?}");
}

fn at_a_scrivener(new_spells: Vec<ObjectId>, sells_scrolls: bool) -> GameState {
    let row = |item: ObjectId, name: &str| ShopRow {
        item,
        name: name.into(),
        amount: -1,
        obj_type: item_type::WRITABLE,
        ..ShopRow::default()
    };
    GameState {
        shop: Some(ShopView {
            open: true,
            stock: vec![
                row(STOCK_A, "Scroll of Heal Other II"),
                row(STOCK_B, "Scroll of Imperil Other II"),
            ],
            sells_scrolls,
            new_spells,
            ..ShopView::default()
        }),
        ..carrying()
    }
}

/// The vendor's Add New Spells button, the one 140 by 22 in its window.
fn add_new_spells(h: &Harness) -> Option<Rect> {
    let inside =
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(w, _)| *w == WindowId::Vendor)
            .map(|(_, r)| r)?;
    h.input
        .nav
        .last
        .targets
        .iter()
        .map(|t| t.rect)
        .filter(|r| (r.w - 140.0).abs() < 0.5 && (r.h - 22.0).abs() < 0.5)
        .find(|r| inside.contains(r.x, r.y))
}

fn chat_text(asked: &[UiRequest]) -> Vec<&str> {
    asked
        .iter()
        .filter_map(|r| match r {
            UiRequest::DisplayChatText { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

#[test]
fn add_new_spells_puts_the_new_scrolls_on_the_list_and_says_how_many() {
    let state = at_a_scrivener(vec![STOCK_B], true);
    let mut h = open(&state, WindowId::Vendor);
    let button = add_new_spells(&h).expect("the button shows at a scroll vendor");
    let asked = click(&mut h, &state, button);
    let added: Vec<ObjectId> = asked
        .iter()
        .filter_map(|r| match r {
            UiRequest::VendorAddToBuyList { item, split: 1 } => Some(*item),
            _ => None,
        })
        .collect();
    assert_eq!(added, vec![STOCK_B]);
    assert!(
        !asked.iter().any(|r| matches!(r, UiRequest::VendorBuyAll)),
        "nothing is bought"
    );
    assert_eq!(
        chat_text(&asked),
        vec!["Added 1 scroll to your shopping list."]
    );
}

#[test]
fn add_new_spells_with_none_new_says_so_and_adds_nothing() {
    let state = at_a_scrivener(Vec::new(), true);
    let mut h = open(&state, WindowId::Vendor);
    let button = add_new_spells(&h).expect("the button shows at a scroll vendor");
    let asked = click(&mut h, &state, button);
    assert!(!asked
        .iter()
        .any(|r| matches!(r, UiRequest::VendorAddToBuyList { .. })));
    assert_eq!(
        chat_text(&asked),
        vec!["There are no new spells here that you can learn."]
    );
}

#[test]
fn a_vendor_with_no_scrolls_has_no_add_new_spells() {
    let state = at_a_scrivener(Vec::new(), false);
    let h = open(&state, WindowId::Vendor);
    assert!(add_new_spells(&h).is_none());
}
