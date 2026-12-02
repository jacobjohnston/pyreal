//! The Shop: its page under the Shop row in the Automation window (where it sells and its buttons,
//! the stock with the owner's prices and Add Item, today's sales, the trade in progress with Accept
//! and Decline, Confirm Each Sale, the fair-turn limits and Low-Power), and the buyer's Player Shop
//! window, which lists another Pyreal's stock with icons from this client's own game data and a
//! Buy button, or a RynthSuite Trade Shop's price sheet. The run controller fills [`ShopView`] and the host fills [`PlayerShopView`]; the
//! controls go back as [`AutomationRequest`]s and [`PlayerShopRequest`]s.

use super::automation::{AutomationRequest, RunState, AT, LOW_POWER_NOTE, LOW_POWER_TIP, OK};
use super::{WindowId, Windows};
use crate::art::{AcArt as _, Family};
use crate::draw::Rect;
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Painter, TextStyle};
use pyreal_plugin_api::BotFeature;

/// What a price is paid in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Coin {
    #[default]
    Pyreals,
    TradeNotes,
}

impl Coin {
    /// The engine's word for it.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Pyreals => "pyreals",
            Self::TradeNotes => "notes",
        }
    }
}

/// One item for sale on the page.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StockLine {
    pub number: u32,
    pub name: String,
    pub count: u32,
    /// For one, in pyreals.
    pub price: u64,
    pub coin: Coin,
    /// It has a price and is offered to buyers; with none yet it is never offered.
    pub priced: bool,
    /// A carried item of it, by which its price is changed.
    pub item: u32,
    pub icon: u32,
}

/// The trade in progress.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TradeLine {
    pub buyer: String,
    pub goods: String,
    /// Where it stands, in a sentence.
    pub line: String,
    pub checked: bool,
    /// Accept and Decline are shown.
    pub awaiting_click: bool,
}

/// What the page shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ShopView {
    pub on: bool,
    pub headline: String,
    pub selling: bool,
    pub stock: Vec<StockLine>,
    /// Carried items not listed, with why one can't be.
    pub candidates: Vec<(u32, String, Option<String>)>,
    pub trade: Option<TradeLine>,
    pub waiting: Vec<String>,
    pub confirm_each_sale: bool,
    pub today_sales: u32,
    pub today_takings: String,
    pub turned_away: String,
    pub restarts: u32,
    pub recent: Vec<String>,
    pub gap_secs: u32,
    pub per_minute: u32,
    pub sent_last_minute: u32,
    /// How often an advert goes, when Advertising is on.
    pub advertise: String,
}

/// What the page asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShopAsk {
    SetPostHere,
    Accept,
    Decline,
    ConfirmEachSale(bool),
    /// A price on `item`'s kind, for one; 0 takes its price away.
    Price {
        item: u32,
        amount: u64,
        coin: Coin,
    },
    /// `item`'s kind joins the stock with no price yet.
    Add(u32),
    /// `item`'s kind is for sale no more.
    Remove(u32),
}

/// The prices the page's picker steps through, in pyreals.
pub const PRICES: [u64; 44] = [
    1, 2, 5, 10, 15, 20, 25, 30, 40, 50, 60, 75, 80, 100, 120, 150, 200, 250, 300, 400, 500, 600,
    750, 800, 1_000, 1_200, 1_500, 2_000, 2_500, 3_000, 4_000, 5_000, 7_500, 10_000, 15_000,
    20_000, 25_000, 50_000, 75_000, 100_000, 150_000, 250_000, 500_000, 1_000_000,
];

/// What the price picker says of an item with no price yet.
pub const NO_PRICE: &str = "No price";

/// A number with commas.
#[must_use]
pub fn grouped(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// "120 pyreals", "1 pyreal", "2,000 in trade notes".
#[must_use]
pub fn price_words(amount: u64, coin: Coin) -> String {
    match (coin, amount) {
        (Coin::Pyreals, 1) => "1 pyreal".to_owned(),
        (Coin::Pyreals, n) => format!("{} pyreals", grouped(n)),
        (Coin::TradeNotes, n) => format!("{} in trade notes", grouped(n)),
    }
}

/// The page's tooltips and lines.
pub const SET_POST_TIP: &str =
    "The Shop sells where you stand now and walks back here after a trade moves it.";
pub const CONFIRM: &str = "Confirm each sale.";
pub const CONFIRM_SUB: &str = "Each sale waits for your click.";
pub const CONFIRM_TIP: &str = "With this off, the Shop accepts a sale by itself once both sides \
     are checked, where the server allows the Shop while you are away.";
pub const LOW_POWER_HERE: &str = "Low-Power Mode while this window is in the background.";
pub const ADD_TIP: &str = "Adds one of the items you carry to the stock. Buyers see it once you \
     set its price.";
pub const NOT_OFFERED: &str = "No price yet";
pub const UNPRICED_NOTE: &str = "Buyers don't see it until you set its price.";
pub const NOTHING: &str = "Nothing is for sale yet.";
pub const NO_TRADE: &str = "No one is trading now.";
pub const PICK: &str = "Pick an item to list.";

impl Windows {
    /// The page from `top`, `width` wide, inside the visible `area`. Its height.
    #[allow(clippy::too_many_lines)]
    pub(super) fn shop_page(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        left: f32,
        top: f32,
        width: f32,
        area: Rect,
    ) -> f32 {
        let Some(v) = self.automation.view.shop.clone() else {
            return 0.0;
        };
        let k = p.scale;
        let body = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(ctx.colours.edge());
        let small = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let head =
            TextStyle::new(Family::Body, 13.0, ctx.colours.heading()).edge(ctx.colours.edge());
        let seen = |r: &Rect| r.y >= area.y - 1.0 && r.bottom() <= area.bottom() + 1.0;
        let mut texts: Vec<String> = Vec::new();
        let mut controls: Vec<(String, Rect)> = Vec::new();
        let mut asks: Vec<AutomationRequest> = Vec::new();
        let mut y = top + 6.0 * k;
        // The headline and its buttons.
        let paused = self.automation.view.run == RunState::Paused;
        let labels: &[&str] = if v.on {
            &[
                "Set Post Here",
                if paused { "Resume" } else { "Pause" },
                "Stop",
            ]
        } else {
            &["Set Post Here"]
        };
        let mut bx = left + width;
        let mut buttons = Vec::new();
        for l in labels.iter().rev() {
            let w = kit::button_label_width(p, l) + 20.0 * k;
            bx -= w;
            buttons.push((*l, Rect::new(bx, y, w, 22.0 * k)));
            bx -= 6.0 * k;
        }
        buttons.reverse();
        let live = v.on && v.selling;
        kit::pill(
            p,
            Rect::new(left, y + 7.0 * k, 8.0 * k, 8.0 * k),
            if live { OK } else { AT },
        );
        let style = if live { body } else { body.colour(AT) };
        let mut hy = y + 3.0 * k;
        for l in p.wrap(&style, &v.headline, bx - left - 16.0 * k) {
            p.text(&style, left + 14.0 * k, hy, &l);
            hy += 17.0 * k;
        }
        texts.push(v.headline.clone());
        for (label, r) in &buttons {
            controls.push((format!("shop {label}"), *r));
            texts.push((*label).to_owned());
            let shown = seen(r);
            if kit::button(p, ctx, *r, label, shown) && shown {
                asks.push(match *label {
                    "Set Post Here" => AutomationRequest::Shop(ShopAsk::SetPostHere),
                    "Pause" => AutomationRequest::Pause,
                    "Resume" => AutomationRequest::Resume,
                    _ => AutomationRequest::Switch {
                        feature: BotFeature::Shop,
                        on: false,
                    },
                });
            }
            if shown && *label == "Set Post Here" && ctx.input.hover(r) {
                self.tip = Some(((*label).to_owned(), vec![SET_POST_TIP.to_owned()]));
                texts.push(SET_POST_TIP.to_owned());
            }
            if !shown {
                ctx.input.nav.note_hidden(*r);
            }
        }
        y = hy.max(y + 26.0 * k) + 6.0 * k;
        let gap = 16.0 * k;
        let col = (width - gap) / 2.0;
        let (lx, rx) = (left, left + col + gap);
        let row_h = 22.0 * k;
        let stock_h = 36.0 * k;
        // Left: For Sale, its price pickers, Add Item; then Today.
        let mut ly = y;
        p.text(&head, lx, ly, "For Sale");
        texts.push("For Sale".into());
        ly += 20.0 * k;
        if v.stock.is_empty() {
            p.text(&small, lx, ly, NOTHING);
            texts.push(NOTHING.into());
            ly += row_h;
        }
        let chosen = self
            .shop_chosen
            .filter(|c| v.stock.iter().any(|s| s.item == *c))
            .or_else(|| v.stock.first().map(|s| s.item));
        self.shop_chosen = chosen;
        // Each item on two lines: its name, then how many are left and its price.
        for s in &v.stock {
            let r = Rect::new(lx, ly, col, stock_h - 2.0 * k);
            let lit = chosen == Some(s.item);
            if lit {
                p.fill(r, 0x3080_6020);
            }
            if let Some(icon) = p.art.ac_icon(s.icon) {
                p.sprite(
                    &icon,
                    Rect::new(lx + 2.0 * k, ly + 2.0 * k, 30.0 * k, 30.0 * k),
                    0xFFFF_FFFF,
                );
            }
            let name_x = lx + 36.0 * k;
            p.text(&body, name_x, ly + 2.0 * k, &s.name);
            let left_n = format!("{} left", grouped(u64::from(s.count)));
            p.text(&small, name_x, ly + 18.0 * k, &left_n);
            let pw = if s.priced {
                price_words(s.price, s.coin)
            } else {
                NOT_OFFERED.to_owned()
            };
            let ps = if s.priced { small } else { small.colour(AT) };
            let w = p.measure(&ps, &pw);
            p.text(&ps, lx + col - w - 4.0 * k, ly + 18.0 * k, &pw);
            texts.extend([s.name.clone(), left_n, pw]);
            controls.push((format!("stock {}", s.name), r));
            if seen(&r) && ctx.input.hover(&r) && ctx.input.pressed[0] {
                self.shop_chosen = Some(s.item);
            }
            ly += stock_h;
        }
        // The chosen item's price and coin, and Remove.
        if let Some(s) = chosen.and_then(|c| v.stock.iter().find(|s| s.item == c)) {
            ly += 4.0 * k;
            let label = format!("Price of one {}", s.name);
            p.text(&small, lx, ly, &label);
            texts.push(label);
            ly += 18.0 * k;
            // The first step is no price: an item there is in the stock and never offered.
            let mut prices: Vec<u64> = std::iter::once(0).chain(PRICES).collect();
            if s.priced && !prices.contains(&s.price) {
                prices.push(s.price);
                prices.sort_unstable();
            }
            let names: Vec<String> = prices
                .iter()
                .map(|n| {
                    if *n == 0 {
                        NO_PRICE.to_owned()
                    } else {
                        grouped(*n)
                    }
                })
                .collect();
            let current = if s.priced { s.price } else { 0 };
            let at = prices.iter().position(|n| *n == current).unwrap_or(0);
            let pw = (col - 6.0 * k) * 0.45;
            let pr = Rect::new(lx, ly, pw, 22.0 * k);
            controls.push(("price".into(), pr));
            texts.push(names[at].clone());
            let refs: Vec<&str> = names.iter().map(String::as_str).collect();
            if seen(&pr) {
                if let Some(i) = kit::stepper(p, ctx, pr, &refs, at) {
                    asks.push(AutomationRequest::Shop(ShopAsk::Price {
                        item: s.item,
                        amount: prices[i],
                        coin: s.coin,
                    }));
                }
            }
            let coins = ["pyreals", "trade notes"];
            let cat = usize::from(s.coin == Coin::TradeNotes);
            let cr = Rect::new(pr.right() + 6.0 * k, ly, col - pw - 6.0 * k, 22.0 * k);
            controls.push(("coin".into(), cr));
            texts.push(coins[cat].to_owned());
            if seen(&cr) {
                if let Some(i) = kit::stepper(p, ctx, cr, &coins, cat).filter(|_| s.priced) {
                    asks.push(AutomationRequest::Shop(ShopAsk::Price {
                        item: s.item,
                        amount: s.price,
                        coin: if i == 1 {
                            Coin::TradeNotes
                        } else {
                            Coin::Pyreals
                        },
                    }));
                }
            }
            ly += 28.0 * k;
            if !s.priced {
                for l in p.wrap(&small.colour(AT), UNPRICED_NOTE, col) {
                    p.text(&small.colour(AT), lx, ly - 2.0 * k, &l);
                    ly += 16.0 * k;
                }
                texts.push(UNPRICED_NOTE.to_owned());
                ly += 4.0 * k;
            }
        }
        // Remove, for the chosen item, at the right of Add Item.
        if let Some(s) = chosen.and_then(|c| v.stock.iter().find(|s| s.item == c)) {
            let rw = kit::button_label_width(p, "Remove") + 20.0 * k;
            let rr = Rect::new(lx + col - rw, ly, rw, 22.0 * k);
            controls.push(("remove".into(), rr));
            texts.push("Remove".into());
            if kit::button(p, ctx, rr, "Remove", seen(&rr)) && seen(&rr) {
                asks.push(AutomationRequest::Shop(ShopAsk::Remove(s.item)));
                self.shop_chosen = None;
            }
        }
        // Add Item, and the items carried that could be listed.
        let aw = kit::button_label_width(p, "Add Item") + 20.0 * k;
        let ar = Rect::new(lx, ly, aw, 22.0 * k);
        controls.push(("add item".into(), ar));
        texts.push("Add Item".into());
        if kit::button(p, ctx, ar, "Add Item", seen(&ar)) && seen(&ar) {
            self.shop_adding = !self.shop_adding;
        }
        if seen(&ar) && ctx.input.hover(&ar) {
            self.tip = Some(("Add Item".into(), vec![ADD_TIP.to_owned()]));
        }
        ly += 28.0 * k;
        if self.shop_adding {
            p.text(&small, lx, ly, PICK);
            texts.push(PICK.into());
            ly += 18.0 * k;
            for (id, name, why) in &v.candidates {
                let r = Rect::new(lx, ly, col, 18.0 * k);
                let st = if why.is_some() { small } else { body };
                p.text(&st, lx + 8.0 * k, ly + 1.0 * k, name);
                texts.push(name.clone());
                controls.push((format!("add {name}"), r));
                if seen(&r) && ctx.input.hover(&r) {
                    if let Some(w) = why {
                        self.tip = Some((name.clone(), vec![w.clone()]));
                    }
                    if ctx.input.pressed[0] && why.is_none() {
                        asks.push(AutomationRequest::Shop(ShopAsk::Add(*id)));
                        self.shop_chosen = Some(*id);
                        self.shop_adding = false;
                    }
                }
                ly += 18.0 * k;
            }
            ly += 6.0 * k;
        }
        // Today.
        ly += 4.0 * k;
        let tw = p.text(&head, lx, ly, "Today");
        texts.push("Today".into());
        // The recent sales in the info icon's tooltip beside the heading.
        if seen(&Rect::new(lx, ly, tw, 20.0 * k)) {
            self.info_icon(
                p,
                ctx,
                lx + tw + 6.0 * k,
                ly + 3.0 * k,
                "Shop Today",
                &v.recent,
            );
        }
        self.automation
            .row_details
            .push(("Shop Today".into(), v.recent.clone()));
        ly += 20.0 * k;
        let started = match v.restarts {
            0 => "none".to_owned(),
            n => n.to_string(),
        };
        for (key, val) in [
            ("Sales", v.today_sales.to_string()),
            ("Taken", v.today_takings.clone()),
            ("Turned away", v.turned_away.clone()),
            ("Started over", started),
        ] {
            p.text(&small, lx, ly, key);
            p.text(&body, lx + 100.0 * k, ly - 1.0 * k, &val);
            texts.extend([key.to_owned(), val]);
            ly += 18.0 * k;
        }

        // Right: Trading Now, Confirm Each Sale, Fair Turns, Low-Power.
        let mut ry = y;
        p.text(&head, rx, ry, "Trading Now");
        texts.push("Trading Now".into());
        ry += 20.0 * k;
        match &v.trade {
            None => {
                p.text(&small, rx, ry, NO_TRADE);
                texts.push(NO_TRADE.into());
                ry += 20.0 * k;
            }
            Some(t) => {
                let st = if t.awaiting_click {
                    body.colour(AT)
                } else {
                    body
                };
                for l in p.wrap(&st, &t.line, col) {
                    p.text(&st, rx, ry, &l);
                    ry += 17.0 * k;
                }
                texts.push(t.line.clone());
                if t.awaiting_click {
                    self.automation.doing_colours.push((t.line.clone(), AT));
                    ry += 4.0 * k;
                    let mut x = rx;
                    for label in ["Accept", "Decline"] {
                        let w = kit::button_label_width(p, label) + 24.0 * k;
                        let r = Rect::new(x, ry, w, 24.0 * k);
                        controls.push((format!("shop {label}"), r));
                        texts.push(label.to_owned());
                        if kit::button(p, ctx, r, label, seen(&r)) && seen(&r) {
                            asks.push(AutomationRequest::Shop(if label == "Accept" {
                                ShopAsk::Accept
                            } else {
                                ShopAsk::Decline
                            }));
                        }
                        x += w + 6.0 * k;
                    }
                    ry += 30.0 * k;
                }
            }
        }
        for w in &v.waiting {
            let line = format!("Next: {w}");
            p.text(&small, rx, ry, &line);
            texts.push(line);
            ry += 16.0 * k;
        }
        ry += 6.0 * k;
        // Confirm Each Sale, and Low-Power.
        for (label, sub, on, name) in [
            (
                CONFIRM,
                Some(CONFIRM_SUB),
                v.confirm_each_sale,
                "confirm each sale",
            ),
            (
                LOW_POWER_HERE,
                None,
                self.automation.low_power_switch,
                "low-power switch",
            ),
        ] {
            let cb = Rect::new(rx, ry, 20.0 * k, 18.0 * k);
            controls.push((name.into(), cb));
            texts.push(label.into());
            let mut ty = ry + 1.0 * k;
            for l in p.wrap(&small, label, col - 28.0 * k) {
                p.text(&small, rx + 28.0 * k, ty, &l);
                ty += 16.0 * k;
            }
            if let Some(s) = sub {
                p.text(&small, rx + 28.0 * k, ty, s);
                texts.push(s.into());
                ty += 16.0 * k;
            }
            if seen(&cb) {
                if let Some(now) = kit::checkbox(p, ctx, cb, on) {
                    if name == "confirm each sale" {
                        asks.push(AutomationRequest::Shop(ShopAsk::ConfirmEachSale(now)));
                        if let Some(s) = self.automation.view.shop.as_mut() {
                            s.confirm_each_sale = now;
                        }
                    } else {
                        self.automation.set_low_power_switch(now);
                    }
                }
                if ctx.input.hover(&cb) {
                    self.tip = Some(if name == "confirm each sale" {
                        (CONFIRM.to_owned(), vec![CONFIRM_TIP.to_owned()])
                    } else {
                        (
                            LOW_POWER_HERE.to_owned(),
                            vec![LOW_POWER_NOTE.to_owned(), LOW_POWER_TIP.to_owned()],
                        )
                    });
                }
            } else {
                ctx.input.nav.note_hidden(cb);
            }
            ry = ty.max(ry + 22.0 * k) + 4.0 * k;
        }
        ry += 4.0 * k;
        p.text(&head, rx, ry, "Fair Turns");
        texts.push("Fair Turns".into());
        ry += 20.0 * k;
        let gap_line = format!("One command per buyer every {} seconds.", v.gap_secs);
        let out_line = format!(
            "At most {} lines a minute to buyers. {} in the last minute.",
            v.per_minute, v.sent_last_minute
        );
        // The advert's line only while advertising is on and allowed.
        let advert = Some(v.advertise.clone()).filter(|a| !a.is_empty());
        for l in [gap_line, out_line].into_iter().chain(advert) {
            for w in p.wrap(&small, &l, col) {
                p.text(&small, rx, ry, &w);
                ry += 16.0 * k;
            }
            texts.push(l);
        }
        for a in asks {
            self.automation.request(a);
        }
        self.automation.texts.extend(texts);
        self.automation.controls.extend(controls);
        ly.max(ry) + 10.0 * k - top
    }
}

/// One item in the buyer's window.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlayerShopRow {
    pub number: u32,
    pub name: String,
    pub count: u32,
    pub price: u64,
    pub coin: Coin,
    /// The icon's id, drawn from this client's own game data.
    pub icon: u32,
}

/// Where the buyer's window stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlayerShopStage {
    #[default]
    Asking,
    Loading,
    Ready,
    NoAnswer,
}

/// What the buyer's window shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlayerShopView {
    pub shop: String,
    pub stage: PlayerShopStage,
    pub rows: Vec<PlayerShopRow>,
    pub pages: u32,
    pub pages_in: u32,
    /// A RynthSuite Trade Shop, read by its price sheet: each listing sells whole and the buyer
    /// opens the trade.
    pub trade_shop: bool,
    /// Listings past the sheet's last line.
    pub more: u32,
}

/// What the buyer's window asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayerShopRequest {
    /// Tell the shop `buy <count> <item>` for item `number`.
    Buy {
        number: u32,
        count: u32,
    },
    /// Ask for the stock again.
    Refresh,
    Close,
}

/// The window's lines.
pub const SHOP_NOTE: &str = "Prices are what the shop says. The trade window shows what you get.";
pub const TRADE_SHOP_NOTE: &str = "After Buy, open a trade with the shop to pay for it.";

/// The line under the window's title for `v`.
#[must_use]
pub fn stage_line(v: &PlayerShopView) -> String {
    if v.trade_shop {
        return match v.stage {
            PlayerShopStage::Asking => format!("Asking {} for their price sheet.", v.shop),
            PlayerShopStage::Loading => format!("Reading {}'s price sheet.", v.shop),
            PlayerShopStage::Ready if v.rows.is_empty() => {
                format!("{} has nothing for sale.", v.shop)
            }
            PlayerShopStage::Ready if v.more > 0 => format!(
                "{} sells {} items. Their price sheet shows the first {}.",
                v.shop,
                grouped(u64::from(v.more) + v.rows.len() as u64),
                v.rows.len()
            ),
            PlayerShopStage::Ready => match v.rows.len() {
                1 => format!("{} sells 1 item.", v.shop),
                n => format!("{} sells {n} items.", v.shop),
            },
            PlayerShopStage::NoAnswer => no_answer(v),
        };
    }
    match v.stage {
        PlayerShopStage::Asking => format!("Asking {} for their stock.", v.shop),
        PlayerShopStage::Loading => format!(
            "Loading {}'s stock, page {} of {}.",
            v.shop,
            (v.pages_in + 1).min(v.pages.max(1)),
            v.pages.max(1)
        ),
        PlayerShopStage::Ready if v.rows.is_empty() => format!("{} has nothing for sale.", v.shop),
        PlayerShopStage::Ready => match v.rows.len() {
            1 => format!("{} sells 1 item.", v.shop),
            n => format!("{} sells {n} items.", v.shop),
        },
        PlayerShopStage::NoAnswer => no_answer(v),
    }
}

fn no_answer(v: &PlayerShopView) -> String {
    format!(
        "{} sent no price list. You can still tell them to ask what they sell.",
        v.shop
    )
}

impl Windows {
    /// The buyer's Player Shop window.
    #[allow(clippy::too_many_lines)]
    pub(super) fn player_shop_window(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        body: Rect,
    ) {
        let k = p.scale;
        let text = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(ctx.colours.edge());
        let dim = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let mut drawn = PlayerShopDrawn::default();
        let left = body.x + 10.0 * k;
        let width = body.w - 20.0 * k;
        let Some(v) = self.player_shop.clone() else {
            return;
        };
        let line = stage_line(&v);
        let st = if v.stage == PlayerShopStage::NoAnswer {
            text.colour(AT)
        } else {
            text
        };
        p.text(&st, left, body.y + 4.0 * k, &line);
        drawn.texts.push(line);
        let foot = body.bottom() - 64.0 * k;
        let area = Rect::new(left, body.y + 28.0 * k, width, foot - body.y - 32.0 * k);
        let row_h = 30.0 * k;
        p.list.push_clip(area);
        let offset = self.player_shop_scroll;
        let mut y = area.y - offset;
        let chosen = self
            .player_shop_chosen
            .filter(|n| v.rows.iter().any(|r| r.number == *n));
        let mut pick = chosen;
        for r in &v.rows {
            let rr = Rect::new(area.x, y, area.w - 14.0 * k, row_h - 2.0 * k);
            let shown = rr.y >= area.y - 1.0 && rr.bottom() <= area.bottom() + 1.0;
            if chosen == Some(r.number) {
                p.fill(rr, 0x3080_6020);
            }
            let icon_r = Rect::new(rr.x + 2.0 * k, rr.y + 1.0 * k, 26.0 * k, 26.0 * k);
            // The icon by the id the listing named, from this client's own game data.
            if r.icon != 0 {
                drawn.icons.push(r.icon);
                if let Some(icon) = p.art.ac_icon(r.icon) {
                    p.sprite(&icon, icon_r, 0xFFFF_FFFF);
                }
            }
            // A Trade Shop names no icons, so its names start at the row's edge.
            let name_x = if v.trade_shop {
                rr.x + 8.0 * k
            } else {
                icon_r.right() + 8.0 * k
            };
            p.text(&text, name_x, rr.y + 7.0 * k, &r.name);
            drawn.texts.push(r.name.clone());
            // A Trade Shop's listing sells whole, so it has no count left.
            if !v.trade_shop {
                let nw = p.measure(&text, &r.name);
                let left_n = format!("{} left", grouped(u64::from(r.count)));
                p.text(&dim, name_x + 6.0 * k + nw, rr.y + 8.0 * k, &left_n);
                drawn.texts.push(left_n);
            }
            let pw = price_words(r.price, r.coin);
            let w = p.measure(&dim, &pw);
            p.text(&dim, rr.right() - w - 4.0 * k, rr.y + 8.0 * k, &pw);
            drawn.texts.push(pw);
            drawn.controls.push((format!("row {}", r.name), rr));
            if shown && ctx.input.hover(&rr) && ctx.input.pressed[0] {
                pick = Some(r.number);
            }
            y += row_h;
        }
        p.list.pop_clip();
        let content = row_h * f32::from(u16::try_from(v.rows.len()).unwrap_or(u16::MAX));
        let mut scroll = self.player_shop_scroll;
        kit::scroll(p, ctx, area, content, &mut scroll);
        self.player_shop_scroll = scroll;
        if pick != chosen {
            self.player_shop_chosen = pick;
            self.player_shop_count = 1;
        }
        // The foot: how many, Buy, Refresh, and the note.
        let fy = foot + 6.0 * k;
        let row = pick.and_then(|n| v.rows.iter().find(|r| r.number == n));
        let most = if v.trade_shop {
            1
        } else {
            row.map_or(1, |r| r.count.clamp(1, 100))
        };
        let counts: Vec<String> = (1..=most).map(|n| n.to_string()).collect();
        let at = usize::try_from(self.player_shop_count.clamp(1, most) - 1).unwrap_or(0);
        let cr = Rect::new(left, fy, 90.0 * k, 24.0 * k);
        let refs: Vec<&str> = counts.iter().map(String::as_str).collect();
        if row.is_some() && !v.trade_shop {
            drawn.controls.push(("count".into(), cr));
            if let Some(i) = kit::stepper(p, ctx, cr, &refs, at) {
                self.player_shop_count = u32::try_from(i + 1).unwrap_or(1);
            }
        }
        let buy = row.map(|r| {
            let n = self.player_shop_count.clamp(1, most);
            if v.trade_shop {
                return format!("Buy for {}", price_words(r.price, r.coin));
            }
            format!(
                "Buy {} for {}",
                n,
                price_words(r.price.saturating_mul(u64::from(n)), r.coin)
            )
        });
        let label = buy.clone().unwrap_or_else(|| "Buy".to_owned());
        let bw = kit::button_label_width(p, &label) + 24.0 * k;
        let br = if v.trade_shop {
            Rect::new(left, fy, bw, 24.0 * k)
        } else {
            Rect::new(cr.right() + 8.0 * k, fy, bw, 24.0 * k)
        };
        drawn.controls.push(("buy".into(), br));
        drawn.texts.push(label.clone());
        if kit::button(p, ctx, br, &label, row.is_some()) {
            if let Some(r) = row {
                self.player_shop_requests.push(PlayerShopRequest::Buy {
                    number: r.number,
                    count: self.player_shop_count.clamp(1, most),
                });
            }
        }
        let rw = kit::button_label_width(p, "Refresh") + 20.0 * k;
        let rr = Rect::new(body.right() - 10.0 * k - rw, fy, rw, 24.0 * k);
        drawn.controls.push(("refresh".into(), rr));
        drawn.texts.push("Refresh".into());
        if kit::button(p, ctx, rr, "Refresh", v.stage != PlayerShopStage::Asking) {
            self.player_shop_requests.push(PlayerShopRequest::Refresh);
        }
        let note = if v.trade_shop {
            TRADE_SHOP_NOTE
        } else {
            SHOP_NOTE
        };
        p.text(&dim, left, fy + 32.0 * k, note);
        drawn.texts.push(note.into());
        self.player_shop_drawn = drawn;
        if ctx.input.hover(&body) && (ctx.input.pressed[0] || ctx.input.pressed[1]) {
            ctx.input.captured = true;
        }
    }

    /// Show the buyer's window with `view`, opening it when it first comes; `None` closes it.
    pub fn set_player_shop(&mut self, view: Option<PlayerShopView>, now: f64) {
        match (&self.player_shop, &view) {
            (None, Some(_)) => {
                self.player_shop_chosen = None;
                self.player_shop_scroll = 0.0;
                self.open(WindowId::PlayerShop, now);
            }
            (Some(_), None) => self.close(WindowId::PlayerShop),
            _ => {}
        }
        self.player_shop = view;
    }

    /// The buyer's window's requests since the last call; closing the window is one.
    pub fn take_player_shop_requests(&mut self) -> Vec<PlayerShopRequest> {
        let mut out = std::mem::take(&mut self.player_shop_requests);
        if self.player_shop.is_some() && !self.is_open(WindowId::PlayerShop) {
            self.player_shop = None;
            out.push(PlayerShopRequest::Close);
        }
        out
    }
}

/// What the buyer's window drew last frame, for tests.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PlayerShopDrawn {
    pub texts: Vec<String>,
    pub controls: Vec<(String, Rect)>,
    /// The icons each row looked up in the game data, by id.
    pub icons: Vec<u32>,
}
