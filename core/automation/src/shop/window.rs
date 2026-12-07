//! A shop window between two Pyreal clients. The buyer's client opens it with one tell, `list`
//! and a marker ([`HELLO`]); a Pyreal shop answers that buyer, and only that buyer, in compact
//! tell lines ([`TAG`]) a page of stock at a time: each item's number, name, price, count and
//! icon. Both clients read these lines and hide them from chat; any other client shows them as
//! plain tells. The window's Buy button sends the same `buy <count> <item>` a player types.
//!
//! A shop that never answers in this shape is asked `!list` once: a RynthSuite Trade Shop answers
//! that with its price sheet ([`super::sheet`]), which the window reads as plain tells and leaves
//! in chat, and its Buy sends that shop's own `!buy #n`.
//!
//! The listing is only shown, never trusted: anyone can send lines in this shape, and the trade
//! keeps every check whatever the window said. The format is documented for other shops in
//! `docs/plugins/shop-window.md`.

use std::collections::BTreeMap;
use std::time::Duration;

use super::stock::{Coin, Listing, Price};

/// The marker on the buyer's first tell.
pub const MARK: &str = "[Pyreal shop window]";
/// The buyer's first tell: the plain `list`, marked.
pub const HELLO: &str = "list [Pyreal shop window]";
/// What every compact line begins with.
pub const TAG: &str = "[PS1]";
/// Items on one page.
pub const PAGE: usize = 40;
/// The longest compact line's text, so `/t Name, ` and it fit one chat line.
pub const TEXT_MOST: usize = 330;
/// How long the buyer's window waits for the first page.
pub const ANSWER_WAIT: Duration = Duration::from_secs(10);
/// How long it waits for a Pyreal shop before it asks a Trade Shop's `!list` too.
pub const TRADE_SHOP_AFTER: Duration = Duration::from_secs(6);
/// A Trade Shop's price sheet is whole once no line of it came for this long.
pub const SHEET_QUIET: Duration = Duration::from_secs(4);
/// What a Trade Shop is asked for its price sheet.
pub const TRADE_SHOP_LIST: &str = "!list";
/// How long a page is waited for before it is asked again.
pub const PAGE_WAIT: Duration = Duration::from_secs(45);
/// The buyer's window asks no faster than this, inside the shop's one command per two seconds.
pub const ASK_GAP: Duration = Duration::from_millis(2500);

/// What a tell to the shop is, read for the window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Heard {
    /// A buyer's window asks for the listing.
    Hello,
    /// A buyer's window asks for a page.
    Page(u32),
    /// Not a window line.
    No,
}

/// Read a tell to the shop.
#[must_use]
pub fn heard(text: &str) -> Heard {
    let t = text.trim();
    if t == HELLO {
        return Heard::Hello;
    }
    if let Some(rest) = t.strip_prefix(TAG) {
        if let Some(n) = rest.trim().strip_prefix("page ") {
            if let Ok(n) = n.trim().parse::<u32>() {
                if n >= 1 {
                    return Heard::Page(n);
                }
            }
        }
    }
    Heard::No
}

/// Whether a tell's text is one of the window's lines, either way: hidden from chat.
#[must_use]
pub fn is_window_line(text: &str) -> bool {
    let t = text.trim();
    t == HELLO || t.starts_with(TAG)
}

/// A name as it goes in a row: no separators, no control characters.
fn clean(name: &str) -> String {
    name.chars()
        .filter(|c| !c.is_control() && *c != '|' && *c != '~')
        .collect::<String>()
        .trim()
        .to_owned()
}

/// A short stamp for the stock as listed: a new one when any item, price or count changes.
#[must_use]
pub fn stamp(list: &[Listing]) -> String {
    // FNV-1a over what the rows say.
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for l in list {
        for b in format!(
            "{}|{}|{}|{}|{}|{}\n",
            l.number,
            l.name,
            l.price.amount,
            l.price.coin.key(),
            l.count,
            l.icon
        )
        .bytes()
        {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
    }
    format!("{:06x}", h & 0xFF_FFFF)
}

/// How many pages the stock takes.
#[must_use]
pub fn page_count(list: &[Listing]) -> u32 {
    u32::try_from(list.len().div_ceil(PAGE).max(1)).unwrap_or(u32::MAX)
}

/// Page `n` (from 1) of the stock as compact lines, each within [`TEXT_MOST`]: none past the
/// last page.
#[must_use]
pub fn page(list: &[Listing], n: u32) -> Vec<String> {
    let pages = page_count(list);
    if n == 0 || n > pages {
        return Vec::new();
    }
    let st = stamp(list);
    let from = usize::try_from(n - 1)
        .unwrap_or(usize::MAX)
        .saturating_mul(PAGE);
    let rows: Vec<String> = list
        .iter()
        .skip(from)
        .take(PAGE)
        .map(|l| {
            let c = match l.price.coin {
                Coin::Pyreals => 'p',
                Coin::TradeNotes => 'n',
            };
            format!(
                "{}~{}~{}{c}~{}~{:x}",
                l.number,
                clean(&l.name),
                l.price.amount,
                l.count,
                l.icon
            )
        })
        .collect();
    // Fill each part; the head ("[PS1] stamp n/pages i/parts ") is at most 40 characters.
    let room = TEXT_MOST - 40;
    let mut parts: Vec<String> = Vec::new();
    let mut cur = String::new();
    for r in rows {
        if !cur.is_empty() && cur.len() + 1 + r.len() > room {
            parts.push(std::mem::take(&mut cur));
        }
        if !cur.is_empty() {
            cur.push('|');
        }
        cur.push_str(&r);
    }
    if !cur.is_empty() || parts.is_empty() {
        parts.push(if cur.is_empty() { "-".to_owned() } else { cur });
    }
    let total = parts.len();
    parts
        .into_iter()
        .enumerate()
        .map(|(i, body)| format!("{TAG} {st} {n}/{pages} {}/{total} {body}", i + 1))
        .collect()
}

/// One item in the buyer's window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub number: u32,
    pub name: String,
    pub price: Price,
    pub count: u32,
    /// The icon's id, drawn from the buyer's own game data.
    pub icon: u32,
}

/// One compact line from the shop, read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub stamp: String,
    pub page: u32,
    pub pages: u32,
    pub part: u32,
    pub parts: u32,
    pub rows: Vec<Row>,
}

/// Read a compact line from a shop; `None` for anything not in its shape.
#[must_use]
pub fn part(text: &str) -> Option<Part> {
    let rest = text.trim().strip_prefix(TAG)?.trim_start();
    let mut f = rest.splitn(4, ' ');
    let stamp = f.next()?.to_owned();
    let (page, pages) = f.next()?.split_once('/')?;
    let (part, parts) = f.next()?.split_once('/')?;
    let (page, pages, part, parts) = (
        page.parse::<u32>().ok()?,
        pages.parse::<u32>().ok()?,
        part.parse::<u32>().ok()?,
        parts.parse::<u32>().ok()?,
    );
    if page == 0 || page > pages || part == 0 || part > parts || pages > 500 || parts > 50 {
        return None;
    }
    let body = f.next().unwrap_or("-").trim();
    let mut rows = Vec::new();
    if body != "-" {
        for r in body.split('|') {
            let mut g = r.split('~');
            let number = g.next()?.parse::<u32>().ok()?;
            let name = g.next()?.trim().to_owned();
            let price = g.next()?;
            let (amount, coin) = if let Some(a) = price.strip_suffix('p') {
                (a, Coin::Pyreals)
            } else {
                (price.strip_suffix('n')?, Coin::TradeNotes)
            };
            let amount = amount.parse::<u64>().ok()?;
            let count = g.next()?.parse::<u32>().ok()?;
            let icon = u32::from_str_radix(g.next()?, 16).ok()?;
            if name.is_empty() || amount == 0 || g.next().is_some() {
                return None;
            }
            rows.push(Row {
                number,
                name,
                price: Price { amount, coin },
                count,
                icon,
            });
        }
    }
    Some(Part {
        stamp,
        page,
        pages,
        part,
        parts,
        rows,
    })
}

/// What kind of shop answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    /// A Pyreal shop, in compact lines.
    #[default]
    Pyreal,
    /// A RynthSuite Trade Shop, by its price sheet. Each listing sells whole, and the buyer opens
    /// the trade.
    TradeShop,
}

/// Where the buyer's window stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// The first tell went; no answer yet.
    Asking,
    /// Pages are coming in.
    Loading,
    /// Every page is in.
    Ready,
    /// No Pyreal shop answered.
    NoAnswer,
}

/// The buyer's side of the window: the tell that opens it, the pages as they come, and the lines
/// it sends. Only lines from the shop it was opened on are read.
#[derive(Debug, Clone)]
pub struct Browse {
    pub shop: String,
    pub stage: Stage,
    pub stamp: Option<String>,
    pub pages: u32,
    /// Each page's parts as they came, by page then part.
    got: BTreeMap<u32, BTreeMap<u32, Vec<Row>>>,
    /// Each page's number of parts.
    parts: BTreeMap<u32, u32>,
    /// Lines waiting to go to the shop.
    outbox: Vec<String>,
    /// When the window last sent a line.
    sent_at: Option<Duration>,
    /// When the page under way was asked.
    asked_at: Duration,
    /// The page under way and how often it was asked.
    asking: u32,
    tries: u32,
    pub kind: Kind,
    /// A Trade Shop's listings as its sheet gave them, by number.
    sheet: BTreeMap<u32, Row>,
    /// The listings its sheet says it has, and those past its last line.
    sheet_total: Option<u32>,
    pub more: u32,
    /// When a line of its sheet last came.
    sheet_at: Option<Duration>,
}

impl Browse {
    /// The window opened on `shop` at `now`; its first tell waits in [`Browse::take_line`].
    #[must_use]
    pub fn open(shop: &str, now: Duration) -> Self {
        Self {
            shop: shop.trim().to_owned(),
            stage: Stage::Asking,
            stamp: None,
            pages: 0,
            got: BTreeMap::new(),
            parts: BTreeMap::new(),
            outbox: vec![HELLO.to_owned()],
            sent_at: None,
            asked_at: now,
            asking: 1,
            tries: 1,
            kind: Kind::Pyreal,
            sheet: BTreeMap::new(),
            sheet_total: None,
            more: 0,
            sheet_at: None,
        }
    }

    /// The window asked again (Refresh): a Trade Shop is asked its `!list` at once.
    #[must_use]
    pub fn again(&self, now: Duration) -> Self {
        let mut b = Self::open(&self.shop, now);
        if self.kind == Kind::TradeShop {
            b.kind = Kind::TradeShop;
            b.outbox = vec![TRADE_SHOP_LIST.to_owned()];
        }
        b
    }

    /// Every item in, in number order.
    #[must_use]
    pub fn rows(&self) -> Vec<Row> {
        if self.kind == Kind::TradeShop {
            return self.sheet.values().cloned().collect();
        }
        let mut out: Vec<Row> = self
            .got
            .values()
            .flat_map(|parts| parts.values().flatten().cloned())
            .collect();
        out.sort_by_key(|r| r.number);
        out.dedup_by_key(|r| r.number);
        out
    }

    /// Pages fully in.
    #[must_use]
    pub fn pages_in(&self) -> u32 {
        u32::try_from(
            self.got
                .iter()
                .filter(|(p, parts)| {
                    self.parts
                        .get(p)
                        .is_some_and(|n| usize::try_from(*n).is_ok_and(|n| parts.len() == n))
                })
                .count(),
        )
        .unwrap_or(0)
    }

    fn page_done(&self, p: u32) -> bool {
        match (self.got.get(&p), self.parts.get(&p)) {
            (Some(g), Some(n)) => usize::try_from(*n).is_ok_and(|n| g.len() == n),
            _ => false,
        }
    }

    /// A tell from `from` at `now`: whether it was one of this window's lines, to hide.
    pub fn hear(&mut self, from: &str, text: &str, now: Duration) -> bool {
        if key(from) != key(&self.shop) {
            return false;
        }
        if !text.trim().starts_with(TAG) {
            // A Trade Shop's price sheet, asked for: read, and left in chat.
            if self.kind == Kind::TradeShop && self.stage != Stage::NoAnswer {
                self.hear_sheet(text, now);
            }
            return false;
        }
        // A Pyreal shop answered after all: its own lines win.
        if self.kind == Kind::TradeShop {
            self.kind = Kind::Pyreal;
            self.sheet.clear();
            self.sheet_total = None;
            self.more = 0;
            self.outbox.retain(|l| l != TRADE_SHOP_LIST);
        }
        let Some(p) = part(text) else {
            return true;
        };
        if self.stamp.as_deref() != Some(p.stamp.as_str()) {
            // The stock changed: start again from what this line says.
            if self.stamp.is_some() && p.page != 1 {
                self.got.clear();
                self.parts.clear();
                self.stamp = Some(p.stamp.clone());
                self.ask(1, now);
                return true;
            }
            self.got.clear();
            self.parts.clear();
            self.stamp = Some(p.stamp.clone());
        }
        self.pages = p.pages;
        self.parts.insert(p.page, p.parts);
        self.got.entry(p.page).or_default().insert(p.part, p.rows);
        self.stage = Stage::Loading;
        if self.page_done(p.page) {
            let next = (1..=self.pages).find(|n| !self.page_done(*n));
            match next {
                None => self.stage = Stage::Ready,
                Some(n) if n != self.asking || self.page_done(self.asking) => self.ask(n, now),
                Some(_) => {}
            }
        }
        true
    }

    fn hear_sheet(&mut self, text: &str, now: Duration) {
        let s = super::sheet::read(text);
        if !s.is_sheet() {
            return;
        }
        if let Some(t) = s.total {
            self.sheet_total = Some(t);
        }
        if let Some(m) = s.more {
            self.more = m;
        }
        for r in s.rows {
            self.sheet.insert(r.number, r);
        }
        self.sheet_at = Some(now);
        self.pages = 1;
        let whole = s.more.is_some()
            || self
                .sheet_total
                .is_some_and(|t| usize::try_from(t).is_ok_and(|t| self.sheet.len() >= t));
        self.stage = if whole { Stage::Ready } else { Stage::Loading };
    }

    fn ask(&mut self, n: u32, now: Duration) {
        if self.asking != n {
            self.tries = 0;
        }
        self.asking = n;
        self.tries += 1;
        self.asked_at = now;
        self.outbox.push(format!("{TAG} page {n}"));
    }

    /// Time passing: a first tell unanswered gives up, a page not in is asked again once.
    pub fn tick(&mut self, now: Duration) {
        match self.stage {
            // No Pyreal shop yet: a Trade Shop is asked for its price sheet, once.
            Stage::Asking
                if self.kind == Kind::Pyreal
                    && now.saturating_sub(self.asked_at) >= TRADE_SHOP_AFTER =>
            {
                self.kind = Kind::TradeShop;
                self.asked_at = now;
                self.outbox.push(TRADE_SHOP_LIST.to_owned());
            }
            Stage::Asking if now.saturating_sub(self.asked_at) >= ANSWER_WAIT => {
                self.stage = Stage::NoAnswer;
                self.outbox.clear();
            }
            Stage::Loading
                if self.kind == Kind::TradeShop
                    && self
                        .sheet_at
                        .is_some_and(|t| now.saturating_sub(t) >= SHEET_QUIET) =>
            {
                self.stage = Stage::Ready;
            }
            Stage::Loading
                if !self.page_done(self.asking)
                    && now.saturating_sub(self.asked_at) >= PAGE_WAIT =>
            {
                if self.tries >= 2 {
                    // What is in stays shown; the rest is not coming.
                    self.stage = Stage::Ready;
                } else {
                    let n = self.asking;
                    self.ask(n, now);
                }
            }
            _ => {}
        }
    }

    /// The next line to send the shop at `now`, no faster than [`ASK_GAP`].
    pub fn take_line(&mut self, now: Duration) -> Option<String> {
        if self.outbox.is_empty()
            || self
                .sent_at
                .is_some_and(|t| now.saturating_sub(t) < ASK_GAP)
        {
            return None;
        }
        self.sent_at = Some(now);
        Some(self.outbox.remove(0))
    }

    /// The tell the Buy button sends for `count` of `row`: by name, or by number when another row
    /// has the same name.
    #[must_use]
    pub fn buy_line(&self, row: &Row, count: u32) -> String {
        if self.kind == Kind::TradeShop {
            return format!("!buy #{}", row.number);
        }
        let rows = self.rows();
        let same = rows
            .iter()
            .filter(|r| r.name.eq_ignore_ascii_case(&row.name))
            .count();
        let count = count.clamp(1, row.count.max(1));
        if same > 1 {
            format!("buy {count} #{}", row.number)
        } else {
            format!("buy {count} {}", row.name)
        }
    }
}

/// A player's name as the window keys it.
fn key(name: &str) -> String {
    name.trim().trim_start_matches('+').to_lowercase()
}
