//! RynthSuite's Trade Shop window: the switch, the sale waiting for Accept Sale, Confirm Each Sale
//! asking once more before it goes off, the listings and the payment, each change asked of the
//! run controller as a `/ra tradeshop` word.

use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::input::vk;
use pyreal_horizon::ui::panels::automation::{
    AutomationRequest, TradeShopRow, TradeShopSale, TradeShopView,
};
use pyreal_horizon::ui::panels::WindowId;

use super::common::wheel_to_end;
use crate::Harness;

fn in_world() -> GameState {
    GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        address: "127.0.0.1:9000".into(),
        ..GameState::default()
    }
}

fn labels(h: &Harness) -> Vec<String> {
    h.ui.windows
        .trade_shop
        .controls
        .iter()
        .map(|(l, _)| l.clone())
        .collect()
}

fn control(h: &Harness, label: &str) -> Rect {
    h.ui.windows
        .trade_shop
        .controls
        .iter()
        .find(|(l, _)| l == label)
        .unwrap_or_else(|| panic!("no {label:?} in {:?}", labels(h)))
        .1
}

fn click(h: &mut Harness, state: &GameState, label: &str) {
    let r = control(h, label);
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.frame(state);
    h.press();
    h.frame(state);
    h.release();
    h.frame(state);
}

/// The words asked since the last call.
fn asked(h: &mut Harness) -> Vec<Vec<String>> {
    h.ui.windows
        .automation
        .take_requests()
        .into_iter()
        .filter_map(|r| match r {
            AutomationRequest::Word(w) => Some(w),
            _ => None,
        })
        .collect()
}

fn words(s: &str) -> Vec<String> {
    s.split_whitespace().map(str::to_owned).collect()
}

fn view() -> TradeShopView {
    TradeShopView {
        status: "Off".into(),
        confirm_each_sale: true,
        rows: vec![TradeShopRow {
            label: "Sword".into(),
            price: 1_000_000,
            enabled: true,
            pays: "1,000,000 py (pyreals or notes, 4 MMD) / 2 LK".into(),
            held_by: String::new(),
        }],
        take_pyreals: true,
        take_notes: true,
        take_keys: true,
        pyreals_per_key: 500_000,
        rates_line: "Accepted payment: pyreals.".into(),
        advertise_minutes: 10,
        ..TradeShopView::default()
    }
}

/// The window open on `v`.
fn opened(state: &GameState, v: TradeShopView) -> Harness {
    let mut h = Harness::with_built_in_art();
    h.ui.windows.automation.view.trade_shop = Some(v);
    h.frame(state);
    h.ui.windows.open(WindowId::TradeShop, 0.0);
    h.frame(state);
    h.frame(state);
    assert!(h.ui.windows.is_open(WindowId::TradeShop));
    let _ = asked(&mut h);
    h
}

#[test]
fn the_switch_the_listing_and_the_payment_ask_for_their_words() {
    let state = in_world();
    let mut h = opened(&state, view());
    click(&mut h, &state, "shop on");
    assert_eq!(asked(&mut h), [words("tradeshop on")]);
    click(&mut h, &state, "sell 0");
    assert_eq!(asked(&mut h), [words("tradeshop sell 1 off")]);
    click(&mut h, &state, "take notes");
    assert_eq!(asked(&mut h), [words("tradeshop take notes off")]);
    click(&mut h, &state, "mode Text Listings");
    assert_eq!(asked(&mut h), [words("tradeshop mode2")]);
    click(&mut h, &state, "channel LFG");
    assert_eq!(asked(&mut h), [words("tradeshop advertise channel lfg")]);
    click(&mut h, &state, "remove 0");
    assert_eq!(asked(&mut h), [words("tradeshop remove 1")]);
    // Advertise Now waits for the shop to be on.
    click(&mut h, &state, "advertise now");
    assert!(asked(&mut h).is_empty());
}

/// A price half typed is not the listing's: "2000000" passes through "2" on its way.
#[test]
fn a_price_or_a_rate_is_set_once_its_box_is_left() {
    let state = in_world();
    let mut h = opened(&state, view());
    for (name, verb) in [
        ("price 0", "price 1"),
        ("pyreals per key", "keys"),
        ("advert minutes", "advertise every"),
    ] {
        click(&mut h, &state, name);
        for c in ["2", "5"] {
            h.input.chars = c.chars().collect();
            h.frame(&state);
            assert!(asked(&mut h).is_empty(), "{name} while typed");
        }
        click(&mut h, &state, "advert prefix");
        let set = asked(&mut h);
        assert_eq!(set.len(), 1, "{name}: {set:?}");
        assert!(set[0].join(" ").starts_with(&format!("tradeshop {verb} ")));
        assert!(set[0].last().is_some_and(|v| v.contains('2')), "{set:?}");
        // Escape leaves it as it was.
        click(&mut h, &state, name);
        h.input.chars = vec!['7'];
        h.frame(&state);
        h.input.keys.push(vk::ESCAPE);
        h.frame(&state);
        h.frame(&state);
        assert!(asked(&mut h).is_empty(), "{name} after Escape");
    }
    // The listing typed into is gone, and another took its place.
    click(&mut h, &state, "price 0");
    h.input.chars = vec!['7'];
    h.frame(&state);
    if let Some(v) = &mut h.ui.windows.automation.view.trade_shop {
        v.rows[0].price = 30;
    }
    h.frame(&state);
    click(&mut h, &state, "advert prefix");
    assert!(asked(&mut h).is_empty(), "another listing's price");
    // The window closed on a half-typed price drops it.
    click(&mut h, &state, "price 0");
    h.input.chars = vec!['7'];
    h.frame(&state);
    h.ui.windows.close(WindowId::TradeShop);
    h.frame(&state);
    h.frame(&state);
    h.ui.windows.open(WindowId::TradeShop, 0.0);
    h.frame(&state);
    h.frame(&state);
    assert!(asked(&mut h).is_empty(), "closed while typing");
}

#[test]
fn add_selected_item_waits_for_a_price_and_lists_the_selected_item_at_it() {
    let state = in_world();
    let mut h = opened(&state, view());
    click(&mut h, &state, "add selected");
    assert!(asked(&mut h).is_empty(), "no price yet");
    click(&mut h, &state, "new price");
    h.input.chars = "5000".chars().collect();
    h.frame(&state);
    click(&mut h, &state, "add selected");
    assert_eq!(asked(&mut h), [words("tradeshop add 5000")]);
}

#[test]
fn a_sale_waits_for_accept_sale_or_decline() {
    let state = in_world();
    let mut h = opened(
        &state,
        TradeShopView {
            on: true,
            status: "Sale ready".into(),
            sale: Some(TradeShopSale {
                buyer: "Bob".into(),
                item: "Sword".into(),
                price: 1_000_000,
                price_words: "1,000,000 py (pyreals or notes, 4 MMD)".into(),
                paid: "4x Trade Note (250,000)".into(),
                text_listing: false,
            }),
            ..view()
        },
    );
    click(&mut h, &state, "accept sale");
    assert_eq!(asked(&mut h), [words("tradeshop accept")]);
    click(&mut h, &state, "decline sale");
    assert_eq!(asked(&mut h), [words("tradeshop decline")]);
    // With no sale waiting, there is nothing to accept.
    let mut h = opened(&state, view());
    assert!(!labels(&h).iter().any(|l| l == "accept sale"));
    let _ = asked(&mut h);
}

#[test]
fn confirm_each_sale_goes_off_only_after_a_second_press() {
    let state = in_world();
    let mut h = opened(&state, view());
    click(&mut h, &state, "confirm each sale");
    assert!(asked(&mut h).is_empty());
    assert!(h.ui.windows.trade_shop.confirm_off_asked);
    click(&mut h, &state, "confirm off no");
    assert!(asked(&mut h).is_empty());
    assert!(!h.ui.windows.trade_shop.confirm_off_asked);
    click(&mut h, &state, "confirm each sale");
    click(&mut h, &state, "confirm off yes");
    assert_eq!(asked(&mut h), [words("tradeshop confirm off")]);
    // Off, ticking it puts it back on at once.
    let mut h = opened(
        &state,
        TradeShopView {
            confirm_each_sale: false,
            ..view()
        },
    );
    click(&mut h, &state, "confirm each sale");
    assert_eq!(asked(&mut h), [words("tradeshop confirm on")]);
}

#[test]
fn a_world_that_refuses_the_shop_leaves_its_switch_and_adverts_unusable() {
    let state = in_world();
    let mut h = opened(
        &state,
        TradeShopView {
            refused: Some("This server blocks the Trade Shop.".into()),
            adverts_refused: Some("This server blocks the Trade Shop.".into()),
            ..view()
        },
    );
    click(&mut h, &state, "shop on");
    click(&mut h, &state, "advertise");
    assert!(asked(&mut h).is_empty());
}

/// The window with a sale ready and with text listings, into `<PYREAL_UI_SHOTS>/trade-shop-*.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_trade_shop_for_a_person_to_look_at() {
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let state = in_world();
    let mut rows = view().rows;
    rows.push(TradeShopRow {
        label: "Pyreal Mote (stack of 10)".into(),
        price: 50_000,
        enabled: false,
        pays: "50,000 py (pyreals or notes) / 1 LK".into(),
        held_by: String::new(),
    });
    let ready = TradeShopView {
        on: true,
        status: "Pending sale of Sword to Bob. Select Accept Sale to approve.".into(),
        sale: Some(TradeShopSale {
            buyer: "Bob".into(),
            item: "Sword".into(),
            price: 1_000_000,
            price_words: "1,000,000 py (pyreals or notes, 4 MMD) / 2 LK".into(),
            paid: "4x Trade Note (250,000)".into(),
            text_listing: false,
        }),
        rows,
        rates_line:
            "Accepted payment: pyreals, trade notes at face value (1 MMD = 250,000 py), single-use \
                     Legendary Keys (1 LK = 500,000 py)."
                .into(),
        advertise: true,
        sales: vec!["11:42 Sold Pyreal Mote to Eve for 50,000 py, paid 50,000 pyreals.".into()],
        ..view()
    };
    let text = TradeShopView {
        on: true,
        status: "Enabled. Selling text listings. Waiting for buyers.".into(),
        text_listings: true,
        confirm_each_sale: false,
        rows: vec![TradeShopRow {
            label: "Atlan Sword".into(),
            price: 2_000_000,
            enabled: true,
            pays: "2,000,000 py (pyreals or notes, 8 MMD) / 4 LK".into(),
            held_by: "Mule One".into(),
        }],
        ..view()
    };
    for (name, v) in [("ready", ready), ("text", text)] {
        let mut h = opened(&state, v);
        let art = std::sync::Arc::clone(&h.ui.art);
        for _ in 0..4 {
            h.frame(&state);
        }
        crate::ui_shots::write(&dir.join(format!("trade-shop-{name}.png")), &h, &art);
    }
}

#[test]
fn listings_past_the_rows_shown_start_at_the_first_and_scroll_to_the_last() {
    let state = in_world();
    let mut v = view();
    v.rows = (0..40).map(|_| v.rows[0].clone()).collect();
    let mut h = opened(&state, v);
    let bar = control(&h, "listings");
    assert!(control(&h, "sell 0").y >= bar.y);
    wheel_to_end(&mut h, &state, bar);
    let last = control(&h, "sell 39");
    assert!(last.y > bar.y && last.bottom() <= bar.bottom());
}
