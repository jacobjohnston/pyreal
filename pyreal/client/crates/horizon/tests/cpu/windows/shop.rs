//! The buyer's Player Shop window in each state: asking, loading, ready, no answer; its icons come
//! by the listing's ids from this client's own game data, Buy asks once, and every line keeps to
//! the text rules. A RynthSuite Trade Shop's price sheet too.

use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::panels::shop::{
    stage_line, Coin, PlayerShopRequest, PlayerShopRow, PlayerShopStage, PlayerShopView, SHOP_NOTE,
    TRADE_SHOP_NOTE,
};
use pyreal_horizon::ui::panels::WindowId;

use super::common::{breaks_text_rules, in_world};
use crate::Harness;

fn has(t: &[String], want: &str) {
    assert!(t.contains(&want.to_owned()), "{want:?} in {t:#?}");
}

fn all_follow_the_text_rules(t: &[String]) {
    for l in t {
        assert!(breaks_text_rules(l).is_none(), "{l}");
    }
}

pub(crate) fn rows() -> Vec<PlayerShopRow> {
    vec![
        PlayerShopRow {
            number: 1,
            name: "Gold Sword".into(),
            count: 1,
            price: 2_000,
            coin: Coin::TradeNotes,
            icon: 0x0600_2000,
        },
        PlayerShopRow {
            number: 2,
            name: "Sturdy Iron Key".into(),
            count: 14,
            price: 120,
            coin: Coin::Pyreals,
            icon: 0x0600_1001,
        },
    ]
}

fn window(
    stage: PlayerShopStage,
    rows: Vec<PlayerShopRow>,
    pages: (u32, u32),
) -> (Harness, GameState) {
    window_of(PlayerShopView {
        shop: "Mira".into(),
        stage,
        rows,
        pages: pages.0,
        pages_in: pages.1,
        ..PlayerShopView::default()
    })
}

fn window_of(v: PlayerShopView) -> (Harness, GameState) {
    let state = in_world();
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    h.ui.windows.set_player_shop(Some(v), 0.0);
    h.frame(&state);
    h.frame(&state);
    (h, state)
}

/// A RynthSuite Trade Shop's sheet: no icons, each listing whole.
fn sheet_rows() -> Vec<PlayerShopRow> {
    vec![
        PlayerShopRow {
            number: 1,
            name: "Sturdy Iron Key (stack of 14)".into(),
            count: 1,
            price: 120,
            coin: Coin::Pyreals,
            icon: 0,
        },
        PlayerShopRow {
            number: 2,
            name: "Gold Sword".into(),
            count: 1,
            price: 1_000_000,
            coin: Coin::Pyreals,
            icon: 0,
        },
    ]
}

fn trade_shop(stage: PlayerShopStage, rows: Vec<PlayerShopRow>, more: u32) -> PlayerShopView {
    PlayerShopView {
        shop: "Mira".into(),
        stage,
        rows,
        pages: 1,
        trade_shop: true,
        more,
        ..PlayerShopView::default()
    }
}

fn shop_texts(h: &Harness) -> Vec<String> {
    h.ui.windows.player_shop_drawn.texts.clone()
}

fn shop_control(h: &Harness, label: &str) -> pyreal_horizon::draw::Rect {
    h.ui.windows
        .player_shop_drawn
        .controls
        .iter()
        .find(|(l, _)| l == label)
        .unwrap_or_else(|| panic!("no {label:?}"))
        .1
}

fn shop_click(h: &mut Harness, state: &GameState, label: &str) -> Vec<PlayerShopRequest> {
    let r = shop_control(h, label);
    let _ = h.ui.windows.take_player_shop_requests();
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.frame(state);
    h.press();
    h.frame(state);
    h.release();
    h.frame(state);
    h.frame(state);
    h.ui.windows.take_player_shop_requests()
}

#[test]
fn the_player_shop_window_says_where_it_stands_in_each_state() {
    for (stage, rows, pages, want) in [
        (
            PlayerShopStage::Asking,
            Vec::new(),
            (0, 0),
            "Asking Mira for their stock.",
        ),
        (
            PlayerShopStage::Loading,
            rows(),
            (5, 1),
            "Loading Mira's stock, page 2 of 5.",
        ),
        (
            PlayerShopStage::Ready,
            rows(),
            (1, 1),
            "Mira sells 2 items.",
        ),
        (
            PlayerShopStage::Ready,
            Vec::new(),
            (1, 1),
            "Mira has nothing for sale.",
        ),
        (
            PlayerShopStage::NoAnswer,
            Vec::new(),
            (0, 0),
            "Mira sent no price list. You can still tell them to ask what they sell.",
        ),
    ] {
        let (h, _) = window(stage, rows.clone(), pages);
        assert!(h.ui.windows.is_open(WindowId::PlayerShop));
        let t = shop_texts(&h);
        has(&t, want);
        has(&t, SHOP_NOTE);
        all_follow_the_text_rules(&t);
        assert_eq!(
            stage_line(&PlayerShopView {
                shop: "Mira".into(),
                stage,
                rows: rows.clone(),
                pages: pages.0,
                pages_in: pages.1,
                ..PlayerShopView::default()
            }),
            want
        );
    }
}

#[test]
fn the_window_lists_names_counts_prices_and_icons_by_the_listings_ids() {
    let (h, _) = window(PlayerShopStage::Ready, rows(), (1, 1));
    let t = shop_texts(&h);
    for want in [
        "Gold Sword",
        "2,000 in trade notes",
        "Sturdy Iron Key",
        "14 left",
        "120 pyreals",
    ] {
        has(&t, want);
    }
    assert_eq!(
        h.ui.windows.player_shop_drawn.icons,
        [0x0600_2000, 0x0600_1001]
    );
}

#[test]
fn buy_asks_once_for_the_chosen_item_and_count_and_closing_the_window_says_so() {
    let (mut h, state) = window(PlayerShopStage::Ready, rows(), (1, 1));
    // Nothing chosen: Buy does nothing.
    assert!(shop_click(&mut h, &state, "buy").is_empty());
    assert!(shop_click(&mut h, &state, "row Sturdy Iron Key").is_empty());
    has(&shop_texts(&h), "Buy 1 for 120 pyreals");
    let r = shop_control(&h, "count");
    let _ = h.ui.windows.take_player_shop_requests();
    h.move_to(r.right() - 6.0, r.y + r.h / 2.0);
    h.frame(&state);
    h.press();
    h.frame(&state);
    h.release();
    h.frame(&state);
    h.frame(&state);
    has(&shop_texts(&h), "Buy 2 for 240 pyreals");
    assert_eq!(
        shop_click(&mut h, &state, "buy"),
        [PlayerShopRequest::Buy {
            number: 2,
            count: 2
        }]
    );
    assert_eq!(
        shop_click(&mut h, &state, "refresh"),
        [PlayerShopRequest::Refresh]
    );
    h.ui.windows.close(WindowId::PlayerShop);
    assert_eq!(
        h.ui.windows.take_player_shop_requests(),
        [PlayerShopRequest::Close]
    );
    assert!(h.ui.windows.player_shop.is_none());
}

#[test]
fn a_trade_shops_sheet_says_where_it_stands_and_tells_the_buyer_to_open_the_trade() {
    for (stage, rows, more, want) in [
        (
            PlayerShopStage::Asking,
            Vec::new(),
            0,
            "Asking Mira for their price sheet.",
        ),
        (
            PlayerShopStage::Loading,
            sheet_rows(),
            0,
            "Reading Mira's price sheet.",
        ),
        (
            PlayerShopStage::Ready,
            sheet_rows(),
            0,
            "Mira sells 2 items.",
        ),
        (
            PlayerShopStage::Ready,
            sheet_rows(),
            4,
            "Mira sells 6 items. Their price sheet shows the first 2.",
        ),
        (
            PlayerShopStage::Ready,
            Vec::new(),
            0,
            "Mira has nothing for sale.",
        ),
        (
            PlayerShopStage::NoAnswer,
            Vec::new(),
            0,
            "Mira sent no price list. You can still tell them to ask what they sell.",
        ),
    ] {
        let v = trade_shop(stage, rows, more);
        assert_eq!(stage_line(&v), want);
        let (h, _) = window_of(v);
        let t = shop_texts(&h);
        has(&t, want);
        has(&t, TRADE_SHOP_NOTE);
        assert!(!t.iter().any(|l| l == SHOP_NOTE));
        all_follow_the_text_rules(&t);
    }
}

#[test]
fn a_trade_shops_rows_have_no_count_or_icon_and_buy_asks_for_the_whole_listing() {
    let (mut h, state) = window_of(trade_shop(PlayerShopStage::Ready, sheet_rows(), 0));
    let t = shop_texts(&h);
    for want in [
        "Sturdy Iron Key (stack of 14)",
        "120 pyreals",
        "1,000,000 pyreals",
    ] {
        has(&t, want);
    }
    assert!(!t.iter().any(|l| l.ends_with(" left")), "{t:?}");
    assert!(h.ui.windows.player_shop_drawn.icons.is_empty());
    assert!(shop_click(&mut h, &state, "row Gold Sword").is_empty());
    has(&shop_texts(&h), "Buy for 1,000,000 pyreals");
    assert!(
        !h.ui
            .windows
            .player_shop_drawn
            .controls
            .iter()
            .any(|(l, _)| l == "count"),
        "no count picker"
    );
    assert_eq!(
        shop_click(&mut h, &state, "buy"),
        [PlayerShopRequest::Buy {
            number: 2,
            count: 1
        }]
    );
}
