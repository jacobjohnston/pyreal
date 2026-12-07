//! The Player Shop window's side of the window between two Pyreal clients: the buyer's browse of
//! another Pyreal's stock a page at a time, a page lost on the way, lines from anyone else, a new
//! stock, one buy line, and a RynthSuite Trade Shop's price sheet.

use std::time::Duration;

use crate::inventory::Thing;
use crate::sample_loot::{thing, ME as PACK};
use crate::shop::sheet;
use crate::shop::stock::{listings, Coin, Price, PriceKey, Prices};
use crate::shop::window::{self, Browse, Kind, Stage, HELLO, TRADE_SHOP_LIST};

fn stack(id: u32, name: &str, class: u32, n: u32) -> Thing {
    let mut t = thing(id, name, PACK);
    t.class = class;
    t.stack = n;
    t.max_stack = 100;
    t.icon = 0x0600_1000 + (class & 0xFFF);
    t
}

fn big_stock(n: u32) -> (crate::Inventory, Prices) {
    let mut inv = crate::sample_loot::inventory(400);
    let mut p = Prices::default();
    for i in 0..n {
        let name = format!("Carved Statuette of Holtburg Number {i:03}");
        crate::sample_loot::put(
            &mut inv,
            stack(0x6200_0000 + i, &name, 20_000 + i, 1 + i % 7),
        );
        p.rows.insert(
            PriceKey::Kind {
                class: 20_000 + i,
                name,
            },
            Price {
                amount: 100 + u64::from(i),
                coin: Coin::Pyreals,
            },
        );
    }
    (inv, p)
}

#[test]
fn a_page_lost_on_the_way_is_asked_again_and_a_shop_that_never_answers_says_so() {
    let mut b = Browse::open("Mira", Duration::ZERO);
    let _ = b.take_line(Duration::ZERO);
    b.tick(Duration::from_secs(7));
    assert_eq!(b.stage, Stage::Asking, "a Trade Shop is asked too");
    b.tick(Duration::from_secs(16));
    assert_eq!(b.stage, Stage::Asking);
    b.tick(Duration::from_secs(17));
    assert_eq!(b.stage, Stage::NoAnswer);
    // Two pages; the second's line is lost once.
    let (inv, p) = big_stock(60);
    let l = listings(&inv, &p);
    let mut b = Browse::open("Mira", Duration::ZERO);
    let _ = b.take_line(Duration::ZERO);
    for line in window::page(&l, 1) {
        b.hear("Mira", &line, Duration::from_secs(1));
    }
    assert_eq!(
        b.take_line(Duration::from_secs(4)).as_deref(),
        Some("[PS1] page 2")
    );
    b.tick(Duration::from_secs(30));
    assert_eq!(b.take_line(Duration::from_secs(30)), None, "not yet");
    b.tick(Duration::from_secs(50));
    assert_eq!(
        b.take_line(Duration::from_secs(50)).as_deref(),
        Some("[PS1] page 2"),
        "asked again"
    );
    for line in window::page(&l, 2) {
        b.hear("Mira", &line, Duration::from_secs(51));
    }
    assert_eq!(b.stage, Stage::Ready);
    assert_eq!(b.rows().len(), 60);
}

#[test]
fn lines_from_anyone_but_the_shop_are_not_read_and_a_new_stock_starts_over() {
    let (inv, p) = big_stock(5);
    let l = listings(&inv, &p);
    let mut b = Browse::open("Mira", Duration::ZERO);
    assert_eq!(b.take_line(Duration::ZERO).as_deref(), Some(HELLO));
    let forged = window::page(&l, 1)[0].replace("~100p~", "~1p~");
    assert!(
        !b.hear("Grib", &forged, Duration::from_secs(1)),
        "not from the shop: shown"
    );
    assert!(b.rows().is_empty());
    assert!(
        !b.hear("Mira", "hello there", Duration::from_secs(1)),
        "plain tells are shown"
    );
    for line in window::page(&l, 1) {
        b.hear("Mira", &line, Duration::from_secs(1));
    }
    assert_eq!(b.rows().len(), 5);
    // The stock changes: a later page with a new stamp starts from page 1.
    let mut fewer = l.clone();
    fewer.pop();
    let st = window::stamp(&fewer);
    b.hear(
        "Mira",
        &format!("[PS1] {st} 2/2 1/1 -"),
        Duration::from_secs(2),
    );
    assert!(b.rows().is_empty());
    assert_eq!(
        b.take_line(Duration::from_secs(5)).as_deref(),
        Some("[PS1] page 1")
    );
}

#[test]
fn buy_sends_exactly_one_buy_line_by_name_or_by_number_when_names_repeat() {
    let mut b = Browse::open("Mira", Duration::ZERO);
    let line = "[PS1] abc123 1/1 1/1 3~Gold Sword~2000n~1~600|4~Gold Sword~2500n~1~601|5~Sturdy Iron Key~120p~14~1001";
    b.hear("Mira", line, Duration::from_secs(1));
    let rows = b.rows();
    assert_eq!(b.buy_line(&rows[2], 2), "buy 2 Sturdy Iron Key");
    assert_eq!(
        b.buy_line(&rows[2], 99),
        "buy 14 Sturdy Iron Key",
        "never more than listed"
    );
    assert_eq!(b.buy_line(&rows[0], 1), "buy 1 #3");
    assert!(!b.buy_line(&rows[2], 2).contains('\n'));
}

/// A Trade Shop's `!list` answer in four tells, as that plugin words it.
const SHEET: [&str; 4] = [
    "Rates: 1 MMD = 250,000 py | Price sheet (7): | #1 Sturdy Iron Key (stack of 14): 120 py (pyreals or notes) | #2 Gold Sword: 1,000,000 py (pyreals or notes, 4 MMD) / 2 LK",
    "#3 Mana Stone: 25 py (pyreals or notes) | #4 Weird: Name: 300 py (pyreals or notes)",
    "#5 Healing Kit (stack of 3): 2,500 py (pyreals or notes)",
    "...and 2 more. Ask !price <name> for one item.",
];

#[test]
fn a_trade_shops_price_sheet_reads_into_rows_by_its_own_numbers() {
    let s = sheet::read(SHEET[0]);
    assert_eq!(s.total, Some(7));
    assert_eq!(s.more, None);
    let got: Vec<(u32, &str, u64)> = s
        .rows
        .iter()
        .map(|r| (r.number, r.name.as_str(), r.price.amount))
        .collect();
    assert_eq!(
        got,
        vec![
            (1, "Sturdy Iron Key (stack of 14)", 120),
            (2, "Gold Sword", 1_000_000)
        ],
        "the stack stays in the name; the price is the pyreals before its alternatives"
    );
    assert!(s
        .rows
        .iter()
        .all(|r| r.count == 1 && r.icon == 0 && r.price.coin == crate::shop::stock::Coin::Pyreals));
    let s = sheet::read(SHEET[1]);
    assert_eq!(s.rows[1].name, "Weird: Name", "a colon in a name stays");
    let odd = sheet::read("#8 Gift: 5 pyreals each: 300 py (pyreals or notes)");
    assert_eq!(
        (odd.rows[0].name.as_str(), odd.rows[0].price.amount),
        ("Gift: 5 pyreals each", 300),
        "the price is after the last colon"
    );
    assert_eq!(s.total, None);
    assert_eq!(sheet::read(SHEET[3]).more, Some(2));
    assert!(sheet::read(SHEET[3]).is_sheet());
    let empty = sheet::read("Rates: 1 MMD = 250,000 py | Price sheet: (empty)");
    assert_eq!((empty.total, empty.rows.len()), (Some(0), 0));
    assert!(empty.is_sheet());
    // Not a sheet: plain chat, a clipped part, a zero, a row with no price.
    for t in [
        "hello there",
        "#3 Mana Stone: 2",
        "#0 Thing: 5 py",
        "#4 Thing: 0 py (pyreals)",
        "#x Thing: 5 py",
        "#6 : 5 py",
        "#7 Thing: free",
    ] {
        assert!(!sheet::read(t).is_sheet(), "{t}");
    }
}

#[test]
fn a_shop_that_never_answers_the_window_is_asked_for_its_trade_shop_sheet_and_read() {
    let mut b = Browse::open("Mira", Duration::ZERO);
    assert_eq!(b.take_line(Duration::ZERO).as_deref(), Some(HELLO));
    assert!(!b.hear("Mira", SHEET[0], Duration::from_secs(1)), "shown");
    assert!(b.rows().is_empty(), "a sheet nobody asked for is not read");
    b.tick(Duration::from_secs(5));
    assert_eq!(b.take_line(Duration::from_secs(5)), None);
    b.tick(Duration::from_secs(6));
    assert_eq!(b.kind, Kind::TradeShop);
    assert_eq!(
        b.take_line(Duration::from_secs(6)).as_deref(),
        Some(TRADE_SHOP_LIST)
    );
    b.tick(Duration::from_secs(20));
    assert_eq!(b.take_line(Duration::from_secs(20)), None, "asked once");
    let mut b = Browse::open("Mira", Duration::ZERO);
    let _ = b.take_line(Duration::ZERO);
    b.tick(Duration::from_secs(6));
    let _ = b.take_line(Duration::from_secs(6));
    for t in &SHEET[..3] {
        assert!(
            !b.hear("Mira", t, Duration::from_secs(7)),
            "every tell stays in chat"
        );
        assert_eq!(b.stage, Stage::Loading, "two of seven still to come");
    }
    assert_eq!(b.rows().len(), 5);
    assert!(!b.hear("Grib", "#9 Forged: 1 py", Duration::from_secs(8)));
    assert_eq!(b.rows().len(), 5, "only the shop's own lines are read");
    assert_eq!(b.more, 0);
    b.hear("Mira", SHEET[3], Duration::from_secs(8));
    assert_eq!((b.stage, b.more), (Stage::Ready, 2));
}

#[test]
fn a_clipped_sheet_is_whole_after_four_quiet_seconds_and_a_pyreal_shop_wins() {
    let mut b = Browse::open("Mira", Duration::ZERO);
    let _ = b.take_line(Duration::ZERO);
    b.tick(Duration::from_secs(6));
    b.hear("Mira", SHEET[0], Duration::from_secs(7));
    b.tick(Duration::from_secs(10));
    assert_eq!(b.stage, Stage::Loading);
    b.tick(Duration::from_secs(11));
    assert_eq!(b.stage, Stage::Ready);
    assert_eq!(b.rows().len(), 2);
    // A Pyreal shop that answers late is read as one, and `!list` is not sent.
    let mut b = Browse::open("Mira", Duration::ZERO);
    let _ = b.take_line(Duration::ZERO);
    b.tick(Duration::from_secs(6));
    assert!(b.hear(
        "Mira",
        "[PS1] abc 1/1 1/1 2~Sturdy Iron Key~120p~14~6001001",
        Duration::from_secs(6)
    ));
    assert_eq!((b.kind, b.stage), (Kind::Pyreal, Stage::Ready));
    assert_eq!(b.take_line(Duration::from_secs(9)), None);
    assert_eq!(b.rows()[0].count, 14);
}

#[test]
fn a_trade_shops_buy_is_its_own_buy_by_number_whatever_the_count() {
    let mut b = Browse::open("Mira", Duration::ZERO);
    let _ = b.take_line(Duration::ZERO);
    b.tick(Duration::from_secs(6));
    b.hear("Mira", SHEET[0], Duration::from_secs(7));
    let rows = b.rows();
    assert_eq!(b.buy_line(&rows[0], 1), "!buy #1");
    assert_eq!(b.buy_line(&rows[1], 5), "!buy #2", "a listing sells whole");
    assert!(!window::is_window_line(&b.buy_line(&rows[0], 1)));
    // Refresh asks a Trade Shop its own `!list` at once, and a Pyreal shop its hello.
    let mut again = b.again(Duration::ZERO);
    assert_eq!((again.kind, again.stage), (Kind::TradeShop, Stage::Asking));
    assert!(again.rows().is_empty());
    assert_eq!(
        again.take_line(Duration::ZERO).as_deref(),
        Some(TRADE_SHOP_LIST)
    );
    let mut fresh = Browse::open("Mira", Duration::ZERO).again(Duration::ZERO);
    assert_eq!(fresh.take_line(Duration::ZERO).as_deref(), Some(HELLO));
}
