//! The shop and trade windows follow the game: each opens with the game's vendor or trade, and
//! closing the window closes it in the game. A right-click on a row of the vendor's stock
//! examines it; on a row of the shopping list or of the items to sell it takes it back off. A
//! click on a row selects its item in the game, or gives it to the examine cursor, and the pointer
//! resting on a row of the stock appraises its item. The vendor's search narrows its stock by name, and its Clear button and Escape bring it all back.

use pyreal_client_contract::view::{ShopRow, ShopView, TradeView};
use pyreal_client_contract::UiRequest;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::input::vk;
use pyreal_horizon::ui::nav::Kind;
use pyreal_horizon::ui::panels::WindowId;
use pyreal_primitives::ObjectId;

use crate::Harness;

const BREAD: ObjectId = ObjectId(0x8000_0101);
const ARROWS: ObjectId = ObjectId(0x8000_0102);
const SWORD: ObjectId = ObjectId(0x8000_0103);

fn in_world() -> GameState {
    GameState {
        in_world: true,
        name: "Tester".into(),
        ..GameState::default()
    }
}

#[test]
fn a_vendor_opens_the_shop_and_closing_the_shop_closes_the_vendor() {
    let mut h = Harness::new(Default::default());
    let mut state = in_world();
    state.shop = Some(ShopView {
        open: true,
        ..ShopView::default()
    });
    h.frame(&state);
    assert!(h.ui.windows.is_open(WindowId::Vendor));
    h.ui.windows.close(WindowId::Vendor);
    let out = h.frame(&state);
    assert!(
        out.requests.contains(&UiRequest::VendorClose),
        "{:?}",
        out.requests
    );
}

#[test]
fn the_vendor_closing_closes_the_shop() {
    let mut h = Harness::new(Default::default());
    let mut state = in_world();
    state.shop = Some(ShopView {
        open: true,
        ..ShopView::default()
    });
    h.frame(&state);
    state.shop = None;
    let out = h.frame(&state);
    assert!(!h.ui.windows.is_open(WindowId::Vendor));
    assert!(!out.requests.contains(&UiRequest::VendorClose));
}

#[test]
fn a_trade_opens_the_trade_window_and_closing_it_closes_the_trade() {
    let mut h = Harness::new(Default::default());
    let mut state = in_world();
    state.trade = Some(TradeView {
        open: true,
        ..TradeView::default()
    });
    h.frame(&state);
    assert!(h.ui.windows.is_open(WindowId::Trade));
    h.ui.windows.close(WindowId::Trade);
    let out = h.frame(&state);
    assert!(
        out.requests.contains(&UiRequest::TradeClose),
        "{:?}",
        out.requests
    );
}

fn row(item: ObjectId, name: &str) -> ShopRow {
    ShopRow {
        item,
        name: name.into(),
        amount: 1,
        obj_type: 0x80,
        price: 10,
        ..ShopRow::default()
    }
}

/// A vendor open on its Buy tab (or on its Sell tab), with the shopping list and the items to
/// sell given.
fn shopping(sell_tab: bool, buy_list: Vec<ShopRow>, sell_list: Vec<ShopRow>) -> GameState {
    let mut state = in_world();
    state.shop = Some(ShopView {
        open: true,
        sell_mode: sell_tab,
        buy_list,
        sell_list,
        ..ShopView::default()
    });
    state
}

/// The rows of the vendor window's lists, top to bottom: what the pad can stop on in the window
/// that is a row's height (34 at this scale), where its buttons are shorter.
fn rows(h: &Harness) -> Vec<Rect> {
    let window =
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(w, _)| *w == WindowId::Vendor)
            .map(|(_, r)| r)
            .expect("the vendor window is open");
    let mut rows: Vec<Rect> = h
        .input
        .nav
        .last
        .targets
        .iter()
        .map(|t| t.rect)
        .filter(|r| window.contains(r.x + 1.0, r.y + 1.0) && (r.h - 34.0).abs() < 0.5)
        .collect();
    rows.sort_by(|a, b| (a.y, a.x).partial_cmp(&(b.y, b.x)).unwrap());
    rows
}

fn right_click(h: &mut Harness, state: &GameState, r: Rect) -> Vec<UiRequest> {
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.input.down[1] = true;
    h.input.pressed[1] = true;
    let out = h.frame(state);
    h.input.down[1] = false;
    h.input.released[1] = true;
    h.frame(state);
    out.requests
}

#[test]
fn a_right_click_on_a_row_of_the_shopping_list_takes_it_back_off() {
    let state = shopping(
        false,
        vec![row(BREAD, "Bread"), row(ARROWS, "Arrows")],
        Vec::new(),
    );
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    h.frame(&state);
    let rows = rows(&h);
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert_eq!(
        right_click(&mut h, &state, rows[1]),
        vec![UiRequest::VendorClearList {
            sell: false,
            item: Some(ARROWS),
        }]
    );
}

#[test]
fn a_right_click_on_a_row_of_the_items_to_sell_takes_it_back_off() {
    let state = shopping(true, Vec::new(), vec![row(SWORD, "Sword")]);
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    h.frame(&state);
    let rows = rows(&h);
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(
        right_click(&mut h, &state, rows[0]),
        vec![UiRequest::VendorClearList {
            sell: true,
            item: Some(SWORD),
        }]
    );
}

#[test]
fn a_right_click_on_a_row_of_the_vendors_stock_examines_its_item() {
    let mut state = shopping(false, Vec::new(), Vec::new());
    if let Some(shop) = state.shop.as_mut() {
        shop.stock = vec![row(BREAD, "Bread"), row(SWORD, "Sword")];
    }
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    h.frame(&state);
    let rows = rows(&h);
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert_eq!(
        right_click(&mut h, &state, rows[1]),
        vec![UiRequest::Select(SWORD), UiRequest::Examine(SWORD)]
    );
}

/// The vendor window's search box: the one line to type into in it.
fn search_box(h: &Harness) -> Rect {
    let window =
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(w, _)| *w == WindowId::Vendor)
            .map(|(_, r)| r)
            .expect("the vendor window is open");
    h.input
        .nav
        .last
        .targets
        .iter()
        .find(|t| t.kind == Kind::Text && window.contains(t.rect.x + 1.0, t.rect.y + 1.0))
        .map(|t| t.rect)
        .expect("the vendor's search box")
}

fn click(h: &mut Harness, state: &GameState, x: f32, y: f32) {
    h.move_to(x, y);
    h.frame(state);
    h.press();
    h.frame(state);
    h.release();
    h.frame(state);
}

#[test]
fn the_vendors_search_narrows_its_stock_and_clear_or_escape_brings_it_back() {
    let mut state = shopping(false, Vec::new(), Vec::new());
    if let Some(shop) = state.shop.as_mut() {
        shop.stock = vec![
            row(BREAD, "Bread"),
            row(ARROWS, "Arrows"),
            row(SWORD, "Iron Sword"),
        ];
    }
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    h.frame(&state);
    assert_eq!(rows(&h).len(), 3);
    let search = search_box(&h);
    click(&mut h, &state, search.x + 10.0, search.y + search.h / 2.0);
    h.input.chars = "SWO".chars().collect();
    h.frame(&state);
    h.frame(&state);
    assert_eq!(rows(&h).len(), 1, "the search ignores case");
    // The Clear button at the box's right end.
    click(
        &mut h,
        &state,
        search.right() - search.h / 2.0,
        search.y + search.h / 2.0,
    );
    h.frame(&state);
    assert_eq!(rows(&h).len(), 3, "Clear brings the stock back");
    click(&mut h, &state, search.x + 10.0, search.y + search.h / 2.0);
    h.input.chars = "bread".chars().collect();
    h.frame(&state);
    h.frame(&state);
    assert_eq!(rows(&h).len(), 1);
    h.input.keys.push(vk::ESCAPE);
    h.frame(&state);
    h.frame(&state);
    assert_eq!(rows(&h).len(), 3, "Escape brings the stock back");
    assert!(
        h.ui.windows.is_open(WindowId::Vendor),
        "Escape left the window open"
    );
}

/// The game answers every purchase with the stock advertised again, each stack back at the size
/// the shop gives it. The list sets a stackable row's size again whenever the object's own size is
/// not the one the list wants, so a second Buy takes the count shown and not one.
#[test]
fn a_stock_row_re_advertised_at_one_has_its_stack_size_set_again() {
    let mut h = Harness::new(Default::default());
    let mut state = in_world();
    let arrows = |stack_size| ShopRow {
        amount: -1,
        max_stack_size: 250,
        stack_size,
        ..row(ARROWS, "Arrow")
    };
    let open = |stock| ShopView {
        open: true,
        stock: vec![stock],
        ..ShopView::default()
    };
    let sized = |requests: &[UiRequest]| {
        requests
            .iter()
            .filter(|r| matches!(r, UiRequest::VendorSetObjectStackSize { .. }))
            .cloned()
            .collect::<Vec<_>>()
    };
    let set = vec![UiRequest::VendorSetObjectStackSize {
        item: ARROWS,
        size: 250,
    }];
    state.shop = Some(open(arrows(1)));
    assert_eq!(sized(&h.frame(&state).requests), set, "the first list");
    state.shop = Some(open(arrows(250)));
    assert!(
        sized(&h.frame(&state).requests).is_empty(),
        "already that size"
    );
    state.shop = Some(open(arrows(1)));
    assert_eq!(sized(&h.frame(&state).requests), set, "re-advertised");
}

/// What a press on the trade window's Accept (`0`) or Decline (`1`) sends for `trade`.
fn press_trade_button(trade: TradeView, button: f32) -> Vec<UiRequest> {
    let mut state = in_world();
    state.trade = Some(trade);
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    h.frame(&state);
    let ((_, height), (x, y)) = WindowId::Trade.geometry();
    let foot = y + height - 10.0 - 34.0;
    h.move_to(x + 12.0 + button * 118.0 + 55.0, foot + 14.0);
    h.frame(&state);
    h.press();
    let mut asked = h.frame(&state).requests;
    h.release();
    asked.extend(h.frame(&state).requests);
    asked
}

/// The trade buttons follow the offer as the trade window shows it: a change since the accept
/// puts both lights out and Accept back, and two empty lists leave nothing to accept.
#[test]
fn the_trade_buttons_follow_the_offer_shown_rather_than_the_last_accept_message() {
    use pyreal_client_contract::view::TradeRow;
    let offer = TradeView {
        open: true,
        partner_rows: vec![TradeRow {
            item: SWORD,
            ..TradeRow::default()
        }],
        accepted: true,
        partner_accepted: true,
        acceptance_darkened: true,
        ..TradeView::default()
    };
    let accept = |r: &UiRequest| matches!(r, UiRequest::TradeAccept { .. });
    let changed = press_trade_button(offer.clone(), 0.0);
    assert!(
        changed.iter().any(accept),
        "Accept is back after a change: {changed:?}"
    );
    let declined = press_trade_button(offer, 1.0);
    assert!(
        !declined.contains(&UiRequest::TradeDecline),
        "nothing stands accepted: {declined:?}"
    );
    let empty = press_trade_button(
        TradeView {
            open: true,
            ..TradeView::default()
        },
        0.0,
    );
    assert!(!empty.iter().any(accept), "two empty lists: {empty:?}");
}

/// A vendor whose stock is a loaf of bread and a sword, both with tiles.
fn stocked() -> GameState {
    let mut state = shopping(false, Vec::new(), Vec::new());
    if let Some(shop) = state.shop.as_mut() {
        shop.stock = vec![row(BREAD, "Bread"), row(SWORD, "Sword")];
    }
    state.looks = [BREAD, SWORD]
        .into_iter()
        .map(|id| pyreal_horizon::ui::game::Item {
            id,
            name: "Sword".into(),
            ..Default::default()
        })
        .collect();
    state
}

fn left_click(h: &mut Harness, state: &GameState, r: Rect) -> Vec<UiRequest> {
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.input.down[0] = true;
    h.input.pressed[0] = true;
    let out = h.frame(state);
    h.input.down[0] = false;
    h.input.released[0] = true;
    h.frame(state);
    out.requests
}

#[test]
fn resting_on_a_row_of_the_vendors_stock_appraises_its_item() {
    let state = stocked();
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    h.frame(&state);
    let r = rows(&h)[1];
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    let mut asked = Vec::new();
    for _ in 0..30 {
        asked.extend(h.frame(&state).requests);
    }
    assert_eq!(
        asked
            .iter()
            .filter(|r| **r == UiRequest::Appraise(SWORD))
            .count(),
        1,
        "{asked:?}"
    );
}

#[test]
fn resting_on_a_row_of_a_trade_asks_about_its_item_once() {
    use pyreal_client_contract::view::TradeRow;
    let mut state = GameState {
        in_world: true,
        trade: Some(TradeView {
            open: true,
            partner_name: "Trader".into(),
            partner_rows: vec![TradeRow {
                item: SWORD,
                name: "Sword".into(),
                ..TradeRow::default()
            }],
            ..TradeView::default()
        }),
        ..GameState::default()
    };
    state.looks = vec![pyreal_horizon::ui::game::Item {
        id: SWORD,
        name: "Sword".into(),
        ..Default::default()
    }];
    let mut h = Harness::new(pyreal_horizon::options::HorizonOptions {
        assess_looted: false,
        ..Default::default()
    });
    h.frame(&state);
    h.frame(&state);
    let window =
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(w, _)| *w == WindowId::Trade)
            .map(|(_, r)| r)
            .expect("the trade window is open");
    let row = h
        .input
        .nav
        .last
        .targets
        .iter()
        .map(|t| t.rect)
        .find(|r| window.contains(r.x + 1.0, r.y + 1.0) && (r.h - 34.0).abs() < 0.5)
        .expect("their offer's row");
    h.move_to(row.x + row.w / 2.0, row.y + row.h / 2.0);
    let asked: Vec<UiRequest> = (0..60).flat_map(|_| h.frame(&state).requests).collect();
    assert_eq!(
        asked
            .iter()
            .filter(|r| **r == UiRequest::Appraise(SWORD))
            .count(),
        1,
        "{asked:?}"
    );
}

#[test]
fn a_click_on_a_row_of_the_vendors_stock_selects_its_item_in_the_game() {
    let state = stocked();
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    h.frame(&state);
    let r = rows(&h)[1];
    let out = left_click(&mut h, &state, r);
    assert!(out.contains(&UiRequest::Select(SWORD)), "{out:?}");
}

#[test]
fn a_click_on_a_row_with_the_examine_cursor_examines_its_item() {
    let mut state = stocked();
    state.targeting = true;
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    h.frame(&state);
    let r = rows(&h)[1];
    let out = left_click(&mut h, &state, r);
    assert!(
        out.contains(&UiRequest::ExecuteTargetItem(SWORD)),
        "{out:?}"
    );
    assert!(!out.contains(&UiRequest::Select(SWORD)), "{out:?}");
}

#[test]
fn a_click_on_a_row_of_the_items_to_sell_selects_its_item() {
    let state = shopping(true, Vec::new(), vec![row(SWORD, "Sword")]);
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    h.frame(&state);
    let r = rows(&h)[0];
    let out = left_click(&mut h, &state, r);
    assert!(out.contains(&UiRequest::Select(SWORD)), "{out:?}");
}

/// Show Vendor Terms, on by default, puts the vendor's terms beside the tabs with a tooltip; off,
/// neither the line nor its tooltip is there.
#[test]
fn show_vendor_terms_off_leaves_the_terms_line_out() {
    let mut h = Harness::with_built_in_art();
    let mut state = in_world();
    state.shop = Some(ShopView {
        open: true,
        sell_rate_bits: 1.4f32.to_bits(),
        buy_rate_bits: 1.0f32.to_bits(),
        ..ShopView::default()
    });
    h.frame(&state);
    let w =
        h.ui.windows
            .rects(h.ui.layout_scale(h.screen))
            .into_iter()
            .find(|(id, _)| *id == WindowId::Vendor)
            .map(|(_, r)| r)
            .expect("the Vendor window");
    // The tooltip's title, wherever the pointer finds it along the window's top.
    let terms_tip = |h: &mut Harness, state: &GameState| {
        for dy in (20..110).step_by(6) {
            for dx in (150..420).step_by(15) {
                #[allow(clippy::cast_precision_loss)]
                h.move_to(w.x + dx as f32, w.y + dy as f32);
                h.frame(state);
                if h.ui
                    .windows
                    .tip()
                    .is_some_and(|(t, _)| t == "Vendor's Terms")
                {
                    return true;
                }
            }
        }
        false
    };
    assert!(terms_tip(&mut h, &state), "on by default");
    h.ui.options.vendor_terms = false;
    h.frame(&state);
    assert!(!terms_tip(&mut h, &state));
    h.ui.options.vendor_terms = true;
    h.frame(&state);
    assert!(terms_tip(&mut h, &state));
}

/// DreamWeave's purse counts the bank, and pointing at the Shop window's purse says so there. A
/// purse in a vendor's own currency says nothing.
#[test]
fn the_shop_s_purse_says_it_counts_the_bank_on_dreamweave() {
    use pyreal_client_contract::view::ShopCurrency;
    let tip = |server: Option<&str>, currency: Option<ShopCurrency>| {
        let mut h = Harness::with_built_in_art();
        let mut state = in_world();
        state.server_id = server.map(Into::into);
        state.shop = Some(ShopView {
            open: true,
            total_value: 1_250_000,
            currency,
            ..ShopView::default()
        });
        h.frame(&state);
        h.frame(&state);
        let window =
            h.ui.windows
                .rects(1.0)
                .into_iter()
                .find(|(id, _)| *id == WindowId::Vendor)
                .map(|(_, r)| r)
                .expect("the Shop window");
        // Down the window's right side, where the purse stands on the tabs' row.
        let mut found = None;
        for dy in (20..110).step_by(4) {
            for dx in (20..120).step_by(20) {
                #[allow(clippy::cast_precision_loss)]
                h.move_to(window.right() - dx as f32, window.y + dy as f32);
                h.frame(&state);
                if let Some(t) = h.ui.windows.tip().cloned().filter(|t| t.0 == "Pyreals") {
                    found = Some(t.1);
                }
            }
        }
        found
    };
    assert_eq!(
        tip(Some("dreamweave"), None),
        Some(vec![pyreal_horizon::ui::game::PYREALS_WITH_BANK.to_owned()])
    );
    assert_eq!(tip(None, None), None);
    let marks = ShopCurrency {
        held: 12,
        ..ShopCurrency::default()
    };
    assert_eq!(tip(Some("dreamweave"), Some(marks)), None);
}

fn tapers(part: Option<u32>) -> ShopRow {
    ShopRow {
        stack_size: 100,
        max_stack_size: 100,
        sell_part: part,
        plural_name: "Prismatic Tapers".into(),
        ..row(BREAD, "Prismatic Taper")
    }
}

/// The amount asked for the tapers in `requests`.
fn amount_set(requests: &[UiRequest]) -> Option<u32> {
    requests.iter().find_map(|r| match r {
        UiRequest::VendorSetSellAmount { item, amount } if *item == BREAD => Some(*amount),
        _ => None,
    })
}

/// The Sell tab with a sword listed, then a stack of tapers put on it.
fn tapers_just_listed(part: Option<u32>) -> (Harness, GameState) {
    let before = shopping(true, Vec::new(), vec![row(SWORD, "Sword")]);
    let mut h = Harness::with_built_in_art();
    h.frame(&before);
    h.frame(&before);
    assert!(h.ui.windows.sell_number.is_none(), "a sword has no number");
    let state = shopping(true, Vec::new(), vec![row(SWORD, "Sword"), tapers(part)]);
    h.frame(&state);
    (h, state)
}

/// A press and its release at the middle of `r`, and what both asked for.
fn press_at(h: &mut Harness, state: &GameState, r: Rect) -> Vec<UiRequest> {
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.press();
    let mut requests = h.frame(state).requests;
    h.release();
    requests.extend(h.frame(state).requests);
    requests
}

/// A stack put on the Sell list is its picked row, its number under the list without the
/// keyboard; the boxes at its ends step it and All takes it back to the whole stack.
#[test]
fn a_stack_put_on_the_sell_list_has_its_number_to_sell() {
    let (mut h, state) = tapers_just_listed(Some(10));
    let number = h.ui.windows.sell_number.expect("its number is drawn");
    assert!(!h.input.text_focus, "a drop takes no keyboard");
    let beside = |dx: f32| Rect::new(number.x + dx, number.y, number.h, number.h);
    let minus = press_at(&mut h, &state, beside(-number.h));
    assert_eq!(amount_set(&minus), Some(9));
    let plus = press_at(&mut h, &state, beside(number.w));
    assert_eq!(amount_set(&plus), Some(11));
    let all = press_at(&mut h, &state, beside(number.w + number.h + 20.0));
    assert_eq!(amount_set(&all), Some(100));
}

/// Split Selected puts the keyboard in the picked stack's number, and what is typed is entered
/// for that stack by a click on another row.
#[test]
fn split_selected_types_the_number_to_sell() {
    let (mut h, state) = tapers_just_listed(None);
    h.input.actions.push(pyreal_horizon::ui::hud::ACTION_SPLIT);
    h.input.chars.push('t');
    h.frame(&state);
    h.frame(&state);
    for c in ['2', '5'] {
        h.input.chars.push(c);
        let out = h.frame(&state);
        assert_eq!(amount_set(&out.requests), None);
    }
    let sword = rows(&h)[0];
    let requests = press_at(&mut h, &state, sword);
    assert_eq!(amount_set(&requests), Some(25), "{requests:?}");
}

/// With the pad, confirming on a stack's row moves the focus to its number, which the d-pad and
/// the shoulders change, kept within the stack.
#[test]
fn the_pad_goes_from_a_stack_to_its_number() {
    let (mut h, state) = tapers_just_listed(Some(10));
    h.input.pad.mode = Some(pyreal_horizon::ui::input::PadHints::Cursor);
    h.frame(&state);
    let stack = rows(&h)[1];
    h.move_to(stack.x + 40.0, stack.y + 10.0);
    h.press();
    h.frame(&state);
    let mut wanted = h.input.nav.last.want;
    h.release();
    h.frame(&state);
    wanted = wanted.or(h.input.nav.last.want);
    let number = h.ui.windows.sell_number.expect("its number is drawn");
    assert_eq!(wanted, Some(number));
    assert!(
        h.input.nav.last.targets.iter().any(|t| t.rect == number),
        "the focus can rest on it"
    );
    h.input.pad.focus = Some(number);
    for (by, to) in [(1, 11), (-1, 9), (10, 20), (-10, 1)] {
        h.input.pad.nudge = by;
        let out = h.frame(&state);
        assert_eq!(amount_set(&out.requests), Some(to));
        assert_eq!(h.input.pad.nudge, 0);
    }
}

/// While a sale splits its stacks nothing on the tab is changed.
#[test]
fn the_sell_tab_waits_while_stacks_are_split() {
    let (mut h, mut state) = tapers_just_listed(Some(10));
    let shop = state.shop.as_mut().expect("open");
    shop.sale_splitting = true;
    shop.splitting = Some(BREAD);
    h.frame(&state);
    let number = h.ui.windows.sell_number.expect("its number is drawn");
    let plus = Rect::new(number.right(), number.y, number.h, number.h);
    assert_eq!(amount_set(&press_at(&mut h, &state, plus)), None);
    let stack = rows(&h)[1];
    let requests = right_click(&mut h, &state, stack);
    assert!(
        !requests
            .iter()
            .any(|r| matches!(r, UiRequest::VendorClearList { .. })),
        "{requests:?}"
    );
}
