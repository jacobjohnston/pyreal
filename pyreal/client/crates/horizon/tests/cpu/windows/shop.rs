//! The Shop tab, fed by the sample shop's real status in each state: off, selling with nothing
//! under way, waiting for the buyer, a sale waiting for the owner's click, after a sale, nothing
//! for sale with Add Item open, and not allowed. Its buttons, pickers and switches each ask once,
//! the AI row is greyed as not in this version, and every line keeps to the text rules. Then the
//! buyer's Player Shop window in each state: asking, loading, ready, no answer; its icons come by
//! the listing's ids from this client's own game data, and Buy asks once.

use pyreal_automation::shop::sample::{pyreals, settings, ShopSample, KEYS, TAPERS};
use pyreal_automation::shop::stock::Coin as EngineCoin;
use pyreal_automation::{Page, ShopDesk, ShopSettings};
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::panels::automation::{self, AutomationRequest, RunState, Tab};
use pyreal_horizon::ui::panels::shop::{
    stage_line, Coin, PlayerShopRequest, PlayerShopRow, PlayerShopStage, PlayerShopView, ShopAsk,
    ShopView, StockLine, TradeLine, CONFIRM, CONFIRM_SUB, LOW_POWER_HERE, NOTHING, NOT_OFFERED,
    NO_PRICE, NO_TRADE, PICK, SHOP_NOTE, TRADE_SHOP_NOTE, UNPRICED_NOTE,
};
use pyreal_horizon::ui::panels::WindowId;
use pyreal_plugin_api::{BotFeature, BotRule};

use super::automation::{breaks_text_rules, in_world, opened, row_of, ruled, texts};
use crate::Harness;

/// The page as the shell hands it over: the engine's, and "off" while the switch is.
pub(crate) fn page_of(d: &ShopDesk, on: bool) -> ShopView {
    let coin = |c: EngineCoin| match c {
        EngineCoin::Pyreals => Coin::Pyreals,
        EngineCoin::TradeNotes => Coin::TradeNotes,
    };
    ShopView {
        on,
        headline: if on {
            d.headline.clone()
        } else {
            "Off. Buyers who tell you list or buy get no answer.".to_owned()
        },
        selling: d.selling,
        stock: d
            .stock
            .iter()
            .map(|s| StockLine {
                number: s.number,
                name: s.name.clone(),
                count: s.count,
                price: s.price.amount,
                coin: coin(s.price.coin),
                priced: s.priced,
                item: s.item,
                icon: s.icon,
            })
            .collect(),
        candidates: d.candidates.clone(),
        trade: d.trade.as_ref().filter(|_| on).map(|t| TradeLine {
            buyer: t.buyer.clone(),
            goods: t.goods.clone(),
            line: t.line.clone(),
            checked: t.checked,
            awaiting_click: t.awaiting_click,
        }),
        waiting: if on { d.waiting.clone() } else { Vec::new() },
        confirm_each_sale: d.confirm_each_sale,
        today_sales: d.today_sales,
        today_takings: d.today_takings.clone(),
        turned_away: d.turned_away.clone(),
        restarts: d.today_restarts,
        recent: d.recent.clone(),
        gap_secs: d.gap_secs,
        per_minute: d.per_minute,
        sent_last_minute: d.sent_last_minute,
        advertise: d.advertise.clone(),
    }
}

fn showing(s: &ShopSample, state: &GameState) -> Harness {
    let mut h = opened(state, Tab::Shop);
    put(&mut h, s, state);
    h
}

fn put(h: &mut Harness, s: &ShopSample, state: &GameState) {
    let status = s.status();
    let v = &mut h.ui.windows.automation.view;
    for f in [
        BotFeature::Shop,
        BotFeature::ShopAi,
        BotFeature::ShopAdvertise,
    ] {
        let st = status.feature(f).expect("a row");
        v.features.insert(f, row_of(st));
        if let Some(Page::Shop(d)) = &st.report.page {
            v.shop = Some(page_of(d, st.on));
        }
    }
    h.frame(state);
    h.frame(state);
}

fn has(t: &[String], want: &str) {
    assert!(t.contains(&want.to_owned()), "{want:?} in {t:#?}");
}

fn all_follow_the_text_rules(t: &[String]) {
    for l in t {
        assert!(breaks_text_rules(l).is_none(), "{l}");
    }
}

fn control(h: &Harness, label: &str) -> pyreal_horizon::draw::Rect {
    h.ui.windows
        .automation
        .controls
        .iter()
        .find(|(l, _)| l == label)
        .unwrap_or_else(|| {
            panic!(
                "no {label:?} in {:?}",
                h.ui.windows
                    .automation
                    .controls
                    .iter()
                    .map(|(l, _)| l)
                    .collect::<Vec<_>>()
            )
        })
        .1
}

fn click_at(h: &mut Harness, state: &GameState, x: f32, y: f32) -> Vec<AutomationRequest> {
    h.ui.windows.automation.take_requests();
    h.move_to(x, y);
    h.frame(state);
    h.press();
    h.frame(state);
    h.release();
    h.frame(state);
    h.frame(state);
    h.ui.windows.automation.take_requests()
}

fn click(h: &mut Harness, state: &GameState, label: &str) -> Vec<AutomationRequest> {
    let r = control(h, label);
    click_at(h, state, r.x + r.w / 2.0, r.y + r.h / 2.0)
}

fn shop() -> ShopSample {
    ShopSample::new(settings())
}

/// The sample with Kaelis next to the shop, the goods in, and 240 pyreals offered for two keys:
/// with Confirm Each Sale on, the sale waits for the click.
fn waiting_for_the_click() -> ShopSample {
    let mut s = shop();
    s.tell("Kaelis", "buy 2 sturdy iron keys");
    s.settle(1.0);
    s.stand("Kaelis", Some(2.0));
    s.settle(12.0);
    let c = s.fresh();
    s.offer(&[pyreals(c, 240)]);
    s.settle(4.0);
    s
}

#[test]
fn off_the_page_says_so_and_shows_the_stock_with_the_owners_prices() {
    let mut s = shop();
    let _ = s
        .sample
        .engine
        .set_feature(&mut s.sample.world, BotFeature::Shop, false);
    let h = showing(&s, &in_world());
    let t = texts(&h);
    has(&t, "Off. Buyers who tell you list or buy get no answer.");
    for want in [
        "For Sale",
        "Sturdy Iron Key",
        "14 left",
        "120 pyreals",
        "Gold Sword",
        "2,000 in trade notes",
        "Peerless Healing Kit",
        "1,500 pyreals",
        "Today",
        "Trading Now",
        NO_TRADE,
        CONFIRM,
        CONFIRM_SUB,
        "Fair Turns",
        "One command per buyer every 2 seconds.",
        "At most 30 lines a minute to buyers. 0 in the last minute.",
        "Add Item",
    ] {
        has(&t, want);
    }
    assert!(!t.contains(&"Pause".to_owned()), "no Pause while off");
    all_follow_the_text_rules(&t);
}

#[test]
fn selling_with_a_buyer_on_the_way_names_them_and_shows_no_accept() {
    let mut s = shop();
    s.tell("Kaelis", "buy 2 sturdy iron keys");
    s.settle(2.0);
    let h = showing(&s, &in_world());
    let t = texts(&h);
    has(
        &t,
        "Selling at the Holtburg Lifestone. Trading with Kaelis.",
    );
    has(&t, "Waiting for Kaelis to come within trading range.");
    assert!(!t.contains(&"Accept".to_owned()));
    all_follow_the_text_rules(&t);
}

#[test]
fn a_sale_waiting_for_the_click_shows_accept_and_decline_in_the_warning_colour() {
    let s = waiting_for_the_click();
    let state = in_world();
    let mut h = showing(&s, &state);
    let t = texts(&h);
    let line = "Kaelis is buying 2 Sturdy Iron Keys and offers 240 pyreals. Both sides checked.";
    has(&t, line);
    has(
        &t,
        "Selling at the Holtburg Lifestone. A sale to Kaelis waits for your Accept.",
    );
    assert!(h
        .ui
        .windows
        .automation
        .doing_colours
        .contains(&(line.to_owned(), automation::AT)));
    all_follow_the_text_rules(&t);
    assert_eq!(
        click(&mut h, &state, "shop Accept"),
        [AutomationRequest::Shop(ShopAsk::Accept)]
    );
    assert_eq!(
        click(&mut h, &state, "shop Decline"),
        [AutomationRequest::Shop(ShopAsk::Decline)]
    );
}

#[test]
fn after_a_sale_today_counts_it_and_lists_it() {
    let mut s = waiting_for_the_click();
    s.click("accept").unwrap();
    s.settle(4.0);
    s.buyer_accepts();
    s.settle(5.0);
    let h = showing(&s, &in_world());
    let t = texts(&h);
    has(&t, "Sales");
    has(&t, "1");
    has(&t, "240 pyreals");
    has(&t, "12 left");
    assert!(
        t.iter()
            .any(|l| l.ends_with("Sold 2 Sturdy Iron Keys to Kaelis for 240 pyreals.")),
        "{t:#?}"
    );
    all_follow_the_text_rules(&t);
}

#[test]
fn the_buttons_pickers_and_switches_each_ask_once() {
    let s = shop();
    let state = in_world();
    let mut h = showing(&s, &state);
    assert_eq!(
        click(&mut h, &state, "shop Set Post Here"),
        [AutomationRequest::Shop(ShopAsk::SetPostHere)]
    );
    assert_eq!(
        click(&mut h, &state, "shop Pause"),
        [AutomationRequest::Pause]
    );
    assert_eq!(
        click(&mut h, &state, "shop Stop"),
        [AutomationRequest::Switch {
            feature: BotFeature::Shop,
            on: false
        }]
    );
    // The first item is chosen: its price's right arrow goes up a step, the left one down.
    let gold = s.desk().stock[0].item;
    let r = control(&h, "price");
    assert_eq!(
        click_at(&mut h, &state, r.right() - 6.0, r.y + r.h / 2.0),
        [AutomationRequest::Shop(ShopAsk::Price {
            item: gold,
            amount: 2_500,
            coin: Coin::TradeNotes
        })]
    );
    let r = control(&h, "coin");
    assert_eq!(
        click_at(&mut h, &state, r.x + 6.0, r.y + r.h / 2.0),
        [AutomationRequest::Shop(ShopAsk::Price {
            item: gold,
            amount: 2_000,
            coin: Coin::Pyreals
        })]
    );
    assert_eq!(
        click(&mut h, &state, "remove"),
        [AutomationRequest::Shop(ShopAsk::Remove(gold))]
    );
    // Choosing another row moves the pickers to it.
    assert!(click(&mut h, &state, "stock Sturdy Iron Key").is_empty());
    let r = control(&h, "price");
    assert_eq!(
        click_at(&mut h, &state, r.x + 6.0, r.y + r.h / 2.0),
        [AutomationRequest::Shop(ShopAsk::Price {
            item: KEYS,
            amount: 100,
            coin: Coin::Pyreals
        })]
    );
    assert_eq!(
        click(&mut h, &state, "confirm each sale"),
        [AutomationRequest::Shop(ShopAsk::ConfirmEachSale(false))]
    );
    assert!(!h.ui.windows.automation.low_power_switch);
    assert!(click(&mut h, &state, "low-power switch").is_empty());
    assert!(
        h.ui.windows.automation.low_power_switch,
        "the Log tab's switch"
    );
    let t = texts(&h);
    has(&t, LOW_POWER_HERE);
}

#[test]
fn nothing_for_sale_says_so_and_add_item_lists_what_can_be_listed() {
    let s = ShopSample::new(ShopSettings {
        prices: pyreal_automation::shop::stock::Prices::default(),
        ..settings()
    });
    let state = in_world();
    let mut h = showing(&s, &state);
    let t = texts(&h);
    has(&t, "Nothing is for sale. Add items and set their prices.");
    has(&t, NOTHING);
    assert!(click(&mut h, &state, "add item").is_empty());
    let t = texts(&h);
    has(&t, PICK);
    has(&t, "Pack of Prismatic Tapers");
    has(&t, "Shadow Ring");
    // An attuned item can't be listed: a click asks nothing and the list stays.
    assert!(click(&mut h, &state, "add Shadow Ring").is_empty());
    has(&texts(&h), PICK);
    // One that can be joins the stock with no price yet, and the list closes.
    assert_eq!(
        click(&mut h, &state, "add Pack of Prismatic Tapers"),
        [AutomationRequest::Shop(ShopAsk::Add(TAPERS))]
    );
    assert!(!texts(&h).contains(&PICK.to_owned()));
    all_follow_the_text_rules(&texts(&h));
}

#[test]
fn paused_the_button_says_resume() {
    let s = shop();
    let state = in_world();
    let mut h = showing(&s, &state);
    h.ui.windows.automation.view.run = RunState::Paused;
    h.frame(&state);
    assert_eq!(
        click(&mut h, &state, "shop Resume"),
        [AutomationRequest::Resume]
    );
}

#[test]
fn not_allowed_the_page_is_not_shown_and_the_ai_and_advertising_rows_can_be_switched() {
    let s = shop();
    let refused = ruled(&[(BotFeature::Shop, BotRule::Deny)]);
    let h = showing(&s, &refused);
    let t = texts(&h);
    assert!(!t.contains(&"For Sale".to_owned()), "{t:#?}");
    has(&t, "This server does not allow Shop.");
    let state = in_world();
    let h = showing(&s, &state);
    let drawn = &h.ui.windows.automation.rows_drawn;
    let row = |name: &str| drawn.iter().find(|(n, _, _)| n == name).cloned();
    let ai = row("AI answers for the Shop").expect("the AI row");
    assert!(!ai.2, "the AI switch can be used: {drawn:?}");
    let ad = row("Advertising for the Shop").expect("the advertising row");
    assert!(!ad.2, "advertising is built and can be switched on");
    assert!(automation::built(BotFeature::ShopAi));
    assert!(automation::built(BotFeature::ShopAdvertise));
    assert!(
        h.ui.windows
            .automation
            .controls
            .iter()
            .any(|(l, _)| l == "Connect Claude"),
        "the AI row opens Connect Claude"
    );
}

#[test]
fn an_item_with_no_price_says_buyers_dont_see_it_and_its_picker_sets_one() {
    let mut s = ShopSample::new(ShopSettings {
        prices: pyreal_automation::shop::stock::Prices::default(),
        ..settings()
    });
    s.sample
        .engine
        .set_option(BotFeature::Shop, "price", &format!("{TAPERS:08X} add"))
        .unwrap();
    let state = in_world();
    let mut h = showing(&s, &state);
    let t = texts(&h);
    has(&t, "Pack of Prismatic Tapers");
    has(&t, NOT_OFFERED);
    has(&t, UNPRICED_NOTE);
    has(&t, NO_PRICE);
    assert!(!t.contains(&NOTHING.to_owned()), "the row is in the stock");
    // The right arrow sets the first price; with no price the coin asks nothing.
    let r = control(&h, "coin");
    assert!(click_at(&mut h, &state, r.right() - 6.0, r.y + r.h / 2.0).is_empty());
    let r = control(&h, "price");
    assert_eq!(
        click_at(&mut h, &state, r.right() - 6.0, r.y + r.h / 2.0),
        [AutomationRequest::Shop(ShopAsk::Price {
            item: TAPERS,
            amount: 1,
            coin: Coin::Pyreals
        })]
    );
    all_follow_the_text_rules(&t);
    // A priced item's left arrow down to the first step takes its price away.
    let s = shop();
    let mut h = showing(&s, &state);
    let _ = click(&mut h, &state, "stock Peerless Healing Kit");
    let r = control(&h, "price");
    let mut asked = Vec::new();
    for _ in 0..30 {
        asked = click_at(&mut h, &state, r.x + 6.0, r.y + r.h / 2.0);
        if let Some(v) = h.ui.windows.automation.view.shop.as_mut() {
            if let Some(AutomationRequest::Shop(ShopAsk::Price { amount, .. })) = asked.first() {
                if let Some(row) = v
                    .stock
                    .iter_mut()
                    .find(|x| x.name == "Peerless Healing Kit")
                {
                    row.price = *amount;
                    row.priced = *amount > 0;
                }
            }
        }
        h.frame(&state);
        if asked
            .iter()
            .any(|a| matches!(a, AutomationRequest::Shop(ShopAsk::Price { amount: 0, .. })))
        {
            break;
        }
    }
    assert!(
        asked
            .iter()
            .any(|a| matches!(a, AutomationRequest::Shop(ShopAsk::Price { amount: 0, .. }))),
        "{asked:?}"
    );
}

#[test]
fn the_advert_line_shows_only_while_advertising_is_on_and_allowed() {
    let mut s = shop();
    let state = in_world();
    let h = showing(&s, &state);
    assert!(!texts(&h)
        .iter()
        .any(|t| t.starts_with("Says what the shop sells")));
    s.sample
        .engine
        .set_feature(&mut s.sample.world, BotFeature::ShopAdvertise, true)
        .unwrap();
    s.after(0.5);
    let h = showing(&s, &state);
    has(&texts(&h), "Says what the shop sells every 15 minutes.");
}

// ---- The buyer's Player Shop window ----------------------------------------------------------

fn rows() -> Vec<PlayerShopRow> {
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
