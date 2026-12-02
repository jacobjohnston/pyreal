//! The Shop in the game: its `[shop]` table (settings, and the stock with the owner's prices), the
//! trade window as the engine reads it, what is kept per character between logins (`[kept.shop]`:
//! the switch, the post, the window's settings) and the ledger file beside the character's
//! settings, the advert's chat line, and the shop window between two Pyreal clients: the buyer's
//! side ([`Browsing`]) and the compact lines both sides hide from chat.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use pyreal_automation::shop::deal::{Offered, TradeSeen};
use pyreal_automation::shop::ledger::Ledger;
use pyreal_automation::shop::stock::{Coin, Price, PriceKey, Prices};
use pyreal_automation::shop::window::{self, Browse, Kind, Row, Stage};
use pyreal_automation::ShopSettings;
use pyreal_client_runtime::frame_hook::HookFrame;

use super::buff_others::tell_of;

/// The chat text types of a tell to the character and of the character's own tell.
const TELL: u8 = 3;
const TELL_SENT: u8 = 4;
/// The server's word that a trade finished, `WeenieError` `TradeComplete`.
pub const TRADE_COMPLETE: u32 = 0x0529;

/// The Shop's settings from the character's `[shop]` table: `confirm_each_sale`, `trade_range`,
/// `come_closer_seconds`, `pay_seconds`, `confirm_seconds`, `accept_seconds`, `post_reach`,
/// `walk_reach`, `advertise_minutes`, `line_max`, and `[[stock]]` rows ([`stock_rows`]).
#[must_use]
pub fn settings(text: &str) -> (ShopSettings, Option<String>) {
    let mut s = ShopSettings::default();
    let doc: toml::Table = match text.parse() {
        Ok(d) => d,
        Err(e) => return (s, Some(format!("shop.toml could not be read: {e}"))),
    };
    let int = |k: &str, lo: i64, hi: i64| {
        doc.get(k)
            .and_then(toml::Value::as_integer)
            .map(|n| u32::try_from(n.clamp(lo, hi)).unwrap_or(0))
    };
    #[allow(clippy::cast_possible_truncation)]
    let metres = |k: &str, lo: f64, hi: f64| {
        doc.get(k)
            .and_then(|v| v.as_float().or_else(|| v.as_integer().map(|i| i as f64)))
            .map(|m| m.clamp(lo, hi) as f32)
    };
    let secs = |n: u32| Duration::from_secs(u64::from(n));
    if let Some(b) = doc.get("confirm_each_sale").and_then(toml::Value::as_bool) {
        s.confirm_each_sale = b;
    }
    if let Some(m) = metres("trade_range", 1.0, 10.0) {
        s.trade_range = m;
    }
    if let Some(n) = int("come_closer_seconds", 10, 600) {
        s.come_closer = secs(n);
    }
    if let Some(n) = int("pay_seconds", 20, 600) {
        s.pay_wait = secs(n);
    }
    if let Some(n) = int("confirm_seconds", 20, 1800) {
        s.confirm_wait = secs(n);
    }
    if let Some(n) = int("accept_seconds", 10, 600) {
        s.accept_wait = secs(n);
    }
    if let Some(m) = metres("post_reach", 1.0, 50.0) {
        s.post_reach = m;
    }
    if let Some(m) = metres("walk_reach", 0.0, 2000.0) {
        s.walk_reach = m;
    }
    if let Some(n) = int("advertise_minutes", 5, 24 * 60) {
        s.advertise_minutes = n;
    }
    if let Some(n) = int("line_max", 0, 20) {
        s.line_max = n as usize;
    }
    if let Some(rows) = doc.get("stock").and_then(toml::Value::as_array) {
        s.prices = prices_of(rows);
    }
    (s, None)
}

/// The owner's prices from `[[stock]]` rows: `name`, `price`, and where known `class`, `item` (an
/// object id in hex, for one item that does not stack) and `coin` (`pyreals` or `notes`). A row
/// with only a name and a price, as an export carries, prices every carried item of that name.
#[must_use]
pub fn prices_of(rows: &[toml::Value]) -> Prices {
    let mut out = Prices::default();
    for r in rows.iter().filter_map(toml::Value::as_table) {
        let Some(name) = r.get("name").and_then(toml::Value::as_str).map(str::trim) else {
            continue;
        };
        // No price (or none above 0): in the stock, never offered.
        let amount = r
            .get("price")
            .and_then(toml::Value::as_integer)
            .and_then(|p| u64::try_from(p).ok())
            .filter(|p| *p > 0);
        let coin = r
            .get("coin")
            .and_then(toml::Value::as_str)
            .and_then(Coin::parse)
            .unwrap_or_default();
        let item = r
            .get("item")
            .and_then(toml::Value::as_str)
            .and_then(|i| u32::from_str_radix(i, 16).ok());
        let class = r
            .get("class")
            .and_then(toml::Value::as_integer)
            .and_then(|c| u32::try_from(c).ok())
            .unwrap_or(0);
        let key = match item {
            Some(id) => PriceKey::One(id),
            None if !name.is_empty() => PriceKey::Kind {
                class,
                name: name.to_owned(),
            },
            None => continue,
        };
        match amount {
            Some(amount) => {
                out.unpriced.remove(&key);
                out.rows.insert(key, Price { amount, coin });
            }
            None if !out.rows.contains_key(&key) => {
                out.unpriced.insert(key);
            }
            None => {}
        }
    }
    out
}

/// The prices as `[[stock]]` rows, from the engine's kept text, an item priced on its own named
/// by `names` (its id to its name), an item with no price yet without `price`; an empty array for
/// none.
#[must_use]
pub fn stock_rows(prices_text: &str, names: &BTreeMap<u32, String>) -> toml::Value {
    let prices = Prices::read(prices_text);
    let rows: Vec<toml::Value> = prices
        .rows
        .iter()
        .map(|(k, p)| (k, Some(p)))
        .chain(prices.unpriced.iter().map(|k| (k, None)))
        .map(|(k, p)| {
            let mut t = toml::Table::new();
            match k {
                PriceKey::Kind { class, name } => {
                    t.insert("name".into(), name.as_str().into());
                    if *class != 0 {
                        t.insert("class".into(), i64::from(*class).into());
                    }
                }
                PriceKey::One(id) => {
                    let name = names.get(id).map_or("", String::as_str);
                    t.insert("name".into(), name.into());
                    t.insert("item".into(), format!("{id:08X}").into());
                }
            }
            if let Some(p) = p {
                t.insert(
                    "price".into(),
                    i64::try_from(p.amount).unwrap_or(i64::MAX).into(),
                );
                t.insert("coin".into(), p.coin.key().into());
            }
            toml::Value::Table(t)
        })
        .collect();
    toml::Value::Array(rows)
}

/// The trade window as the engine reads it: each side's items with their class and stack read
/// from the object model (class 0 for one not read yet), and `completed`, the trades finished.
#[must_use]
pub fn trade_seen(frame: &HookFrame<'_>, completed: u32) -> TradeSeen {
    let t = frame.view.trade();
    let side = |rows: &[pyreal_client_contract::view::TradeRow]| -> Vec<Offered> {
        rows.iter()
            .map(|r| match frame.world.weenie(r.item) {
                Some(w) => Offered {
                    id: r.item.0,
                    class: w.pwd.wcid,
                    name: w.pwd.name.clone(),
                    stack: u32::from(w.pwd.stack_size.unwrap_or(1)).max(1),
                },
                None => Offered {
                    id: r.item.0,
                    class: 0,
                    name: r.name.clone(),
                    stack: 0,
                },
            })
            .collect()
    };
    TradeSeen {
        open: t.open,
        partner: t.partner.map(|p| p.0).filter(|p| *p != 0),
        partner_name: t.partner_name.clone(),
        mine: side(&t.self_rows),
        theirs: side(&t.partner_rows),
        accepted: t.accepted,
        partner_accepted: t.partner_accepted,
        completed,
    }
}

/// How many trades this frame's outcomes say finished.
#[must_use]
pub fn trades_completed(frame: &HookFrame<'_>) -> u32 {
    let n = frame
        .outcomes
        .iter()
        .filter(|o| {
            matches!(
                o,
                pyreal_client_runtime::frame_hook::Outcome::WeenieError { code } if *code == TRADE_COMPLETE
            )
        })
        .count();
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// The advert's line, checked before it goes: `/s` and one line of at most 200 characters, with
/// nothing that starts another command.
#[must_use]
pub fn say_line_ok(line: &str) -> bool {
    let Some(text) = line.strip_prefix("/s ") else {
        return false;
    };
    !text.trim().is_empty()
        && text.chars().count() <= 200
        && !text.chars().any(char::is_control)
        && !text.trim_start().starts_with(['/', '@'])
}

/// The text of a tell the character sent, from its chat line: `You tell Name, "words"`.
fn sent_text(body: &str) -> Option<&str> {
    let rest = body.trim_end_matches('\n').strip_prefix("You tell ")?;
    let (_, words) = rest.split_once(", \"")?;
    words.strip_suffix('"')
}

/// The chat lines of this frame to hide: the window's compact lines, either way. A Trade Shop's
/// price sheet stays in chat. A Pyreal shop
/// (`shop_on`) hides those from its buyers; the buyer hides those from the shop it browses
/// (`browsing`) and its own lines to it.
#[must_use]
pub fn hidden(frame: &HookFrame<'_>, shop_on: bool, browsing: Option<&str>) -> Vec<usize> {
    let mut out = Vec::new();
    for (i, l) in frame.chat.iter().enumerate() {
        let hide = match l.ty {
            TELL => tell_of(&l.body).is_some_and(|t| {
                window::is_window_line(&t.text)
                    && (shop_on
                        || browsing.is_some_and(|b| {
                            pyreal_automation::buff_others::line::key(b)
                                == pyreal_automation::buff_others::line::key(&t.from)
                        }))
            }),
            TELL_SENT => sent_text(&l.body)
                .is_some_and(|t| window::is_window_line(t) && (shop_on || browsing.is_some())),
            _ => false,
        };
        if hide {
            out.push(i);
        }
    }
    out
}

/// What is kept of the Shop per character between logins: the switch, the post and the window's
/// settings, in `<Name>.shop.txt`. The prices and the ledger have files of their own.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Kept {
    pub on: bool,
    pub post: Option<String>,
    pub options: BTreeMap<String, String>,
}

/// The settings the window changes, which are kept per character.
pub const KEPT_OPTIONS: [&str; 3] = ["confirm_each_sale", "advertise_minutes", "ai_on"];

impl Kept {
    /// From the `[kept.shop]` table of the character's file.
    #[must_use]
    pub fn from_table(t: &toml::Table) -> Self {
        let mut k = Self {
            on: t.get("on").and_then(toml::Value::as_bool).unwrap_or(false),
            post: t
                .get("post")
                .and_then(toml::Value::as_str)
                .filter(|p| !p.is_empty())
                .map(str::to_owned),
            options: BTreeMap::new(),
        };
        for o in KEPT_OPTIONS {
            if let Some(v) = t.get(o) {
                let v = v.as_str().map_or_else(|| v.to_string(), str::to_owned);
                k.options.insert(o.to_owned(), v);
            }
        }
        k
    }

    /// As the `[kept.shop]` table.
    #[must_use]
    pub fn to_table(&self) -> toml::Table {
        let mut t = toml::Table::new();
        t.insert("on".into(), self.on.into());
        if let Some(p) = &self.post {
            t.insert("post".into(), p.as_str().into());
        }
        for (k, v) in &self.options {
            t.insert(k.clone(), v.as_str().into());
        }
        t
    }
}

/// The character's ledger file, beside its settings: `<world>/<character>.shop-ledger.txt`.
#[must_use]
pub fn ledger_file(f: &super::files::layout::Files) -> PathBuf {
    use super::files::layout::safe_name;
    f.root
        .join(safe_name(&f.world))
        .join(format!("{}.shop-ledger.txt", safe_name(&f.character)))
}

/// The days of the ledger read in at login: today's takings and the morning report need no more.
const LEDGER_DAYS: u64 = 3;

/// The ledger file's sales of the last few days, as the engine's `ledger` setting takes them.
#[must_use]
pub fn recent_ledger(text: &str, now_ms: u64) -> String {
    let from = now_ms.saturating_sub(LEDGER_DAYS * 86_400_000);
    let l = Ledger::read(text);
    let kept = Ledger {
        sales: l.sales.into_iter().filter(|s| s.at_ms >= from).collect(),
        ..Ledger::default()
    };
    kept.write()
}

/// The buyer's side of a shop window: which shop, and the window's own state, driven each frame.
#[derive(Debug, Clone)]
pub struct Browsing {
    pub browse: Browse,
    /// When the window last moved on (frame time), for the window's clock.
    pub opened_at: f64,
}

impl Browsing {
    /// The window opened on `shop` at frame time `now`.
    #[must_use]
    pub fn open(shop: &str, now: f64) -> Self {
        Self {
            browse: Browse::open(shop, Duration::ZERO),
            opened_at: now,
        }
    }

    fn clock(&self, now: f64) -> Duration {
        Duration::from_secs_f64((now - self.opened_at).max(0.0))
    }

    /// This frame's tells read; the next line to send the shop, when one is due.
    pub fn step(&mut self, frame: &HookFrame<'_>) -> Option<String> {
        let now = self.clock(frame.local_time);
        for l in frame.chat.iter().filter(|l| l.ty == TELL) {
            if let Some(t) = tell_of(&l.body) {
                self.browse.hear(&t.from, &t.text, now);
            }
        }
        self.browse.tick(now);
        self.browse
            .take_line(now)
            .map(|text| pyreal_automation::buff_others::tell_line(&self.browse.shop, &text))
    }

    /// What the buyer's window shows.
    #[must_use]
    pub fn view(&self) -> ShopWindowView {
        ShopWindowView {
            shop: self.browse.shop.clone(),
            stage: self.browse.stage,
            rows: self.browse.rows(),
            pages: self.browse.pages,
            pages_in: self.browse.pages_in(),
            kind: self.browse.kind,
            more: self.browse.more,
        }
    }
}

/// What the buyer's Shop window shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShopWindowView {
    pub shop: String,
    pub stage: Stage,
    pub rows: Vec<Row>,
    pub pages: u32,
    pub pages_in: u32,
    /// A Pyreal shop, or a Trade Shop read by its price sheet.
    pub kind: Kind,
    /// A Trade Shop's listings past its sheet's last line.
    pub more: u32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shop_toml_sets_every_setting_and_keeps_numbers_in_bounds() {
        let (s, why) = settings(
            "confirm_each_sale = false\ntrade_range = 99\ncome_closer_seconds = 30\npay_seconds = 5\n\
             confirm_seconds = 600\naccept_seconds = 45\npost_reach = 3\nwalk_reach = 9999\n\
             advertise_minutes = 1\nline_max = 3\n",
        );
        assert!(why.is_none());
        assert!(!s.confirm_each_sale);
        assert!(
            (s.trade_range - 10.0).abs() < f32::EPSILON,
            "held to 10 metres"
        );
        assert_eq!(s.come_closer, Duration::from_secs(30));
        assert_eq!(s.pay_wait, Duration::from_secs(20), "held to 20 seconds");
        assert_eq!(s.confirm_wait, Duration::from_secs(600));
        assert_eq!(s.accept_wait, Duration::from_secs(45));
        assert_eq!(s.advertise_minutes, 5, "never under five minutes");
        assert_eq!(s.line_max, 3);
        let (d, why) = settings("line_max = [");
        assert!(why.is_some());
        assert!(d.confirm_each_sale, "Confirm Each Sale stays on by default");
    }

    #[test]
    fn only_a_one_line_say_goes_out_as_an_advert() {
        assert!(say_line_ok(
            "/s Selling Steel Keys at the Holtburg Lifestone. Tell me list to see prices."
        ));
        for bad in [
            "/s ",
            "/s /quit",
            "/s @hom",
            "/t Kaelis, hi",
            "/s hi\n/quit",
            &format!("/s {}", "x".repeat(201)),
        ] {
            assert!(!say_line_ok(bad), "{bad}");
        }
    }

    #[test]
    fn what_is_kept_per_character_reads_back_as_it_was_written() {
        let mut k = Kept {
            on: true,
            post: Some("A9B40031 96.00 96.00 0.00|the Holtburg Lifestone".into()),
            options: BTreeMap::new(),
        };
        k.options.insert("confirm_each_sale".into(), "no".into());
        assert_eq!(Kept::from_table(&k.to_table()), k);
        let t: toml::Table = "colour = \"red\"\non = false\n".parse().unwrap();
        assert_eq!(Kept::from_table(&t), Kept::default());
        let f = super::super::files::layout::Files::new(
            std::path::Path::new("/s/automation"),
            "Thistledown",
            "Sir O'Brien",
        );
        assert!(ledger_file(&f).ends_with("Thistledown/Sir O'Brien.shop-ledger.txt"));
    }

    #[test]
    fn the_stock_reads_back_from_its_rows_and_a_row_from_an_export_prices_by_name() {
        let mut p = Prices::default();
        p.rows.insert(
            PriceKey::Kind {
                class: 9001,
                name: "Sturdy Iron Key".into(),
            },
            Price {
                amount: 120,
                coin: Coin::Pyreals,
            },
        );
        p.rows.insert(
            PriceKey::One(0x6000_0005),
            Price {
                amount: 2_000,
                coin: Coin::TradeNotes,
            },
        );
        let names: BTreeMap<u32, String> = [(0x6000_0005, "Gold Sword".to_owned())].into();
        let rows = stock_rows(&p.write(), &names);
        assert!(rows
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r.get("name").and_then(toml::Value::as_str) == Some("Gold Sword")));
        let back = prices_of(rows.as_array().unwrap());
        assert_eq!(back, p);
        // As `[shop]` in the character's file, with the settings.
        let (s, why) = settings(
            "confirm_each_sale = false\n[[stock]]\nname = \"Steel Key\"\nprice = 400\n\
             [[stock]]\nname = \"Bad\"\nprice = -5\n",
        );
        assert!(why.is_none());
        assert!(!s.confirm_each_sale);
        assert_eq!(
            s.prices.rows.keys().collect::<Vec<_>>(),
            [&PriceKey::Kind {
                class: 0,
                name: "Steel Key".into()
            }],
            "a name and a price, as an export carries; a price of nothing is passed over"
        );
        assert_eq!(
            stock_rows("", &BTreeMap::new()),
            toml::Value::Array(Vec::new())
        );
        // An item with no price yet is kept without one and read back as none yet.
        let mut q = Prices::default();
        q.unpriced.insert(PriceKey::Kind {
            class: 9004,
            name: "Pack of Prismatic Tapers".into(),
        });
        let rows_q = stock_rows(&q.write(), &BTreeMap::new());
        assert!(
            rows_q.as_array().unwrap()[0].get("price").is_none(),
            "{rows_q}"
        );
        assert_eq!(prices_of(rows_q.as_array().unwrap()), q);
        // An export carries each row's name, price and coin, never the seller's own item or class.
        use super::super::files::{bundle, export, layout};
        let mut doc = layout::Doc::default();
        let mut t = toml::Table::new();
        t.insert("stock".into(), rows);
        doc.set_section("shop", t);
        let parts = [bundle::Part::Shop].into_iter().collect();
        let text = export::text(&doc, export::ExportKind::Pyreal, &parts, &bundle::NoNames);
        assert!(
            text.contains("Gold Sword") && text.contains("coin = \"notes\""),
            "{text}"
        );
        assert!(
            !text.contains("item =") && !text.contains("class ="),
            "{text}"
        );
    }

    #[test]
    fn the_ledger_read_at_login_keeps_the_last_few_days() {
        let day = 86_400_000;
        let now = 100 * day;
        let text = format!(
            "{}\tKaelis\t2\t240\tpyreals\tSturdy Iron Key\n{}\tGrib\t1\t400\tpyreals\tSteel Key\n",
            now - 10 * day,
            now - day
        );
        let kept = Ledger::read(&recent_ledger(&text, now));
        assert_eq!(kept.sales.len(), 1);
        assert_eq!(kept.sales[0].buyer, "Grib");
    }

    #[test]
    fn the_shops_sent_window_lines_are_told_apart_from_its_other_tells() {
        assert_eq!(
            sent_text("You tell Kaelis, \"[PS1] abc 1/1 1/1 -\""),
            Some("[PS1] abc 1/1 1/1 -")
        );
        assert_eq!(sent_text("Kaelis tells you, \"x\""), None);
    }
}
