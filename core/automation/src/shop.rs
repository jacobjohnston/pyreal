//! The Shop: the character stands at its post and sells the items the owner marked For Sale, at
//! the owner's prices ([`stock`]), to players who ask by tell ([`ask`]). Replies go out within a
//! tell limiter ([`limiter`]): one command per buyer every two seconds, 30 lines a minute in all,
//! at most three lines an answer.
//!
//! A sale asks the buyer to come within trading range and waits, splits a stack to the units
//! sold, opens the trade, puts in the goods and checks the buyer's coin by its class and count
//! ([`deal`]), again at the moment of accepting. Anything taken out, added or swapped starts the
//! trade over and the buyer is told why. With Confirm Each Sale on (the default) each sale waits
//! for the owner's Accept on the Shop tab, so the shop counts as attended; off, it accepts by
//! itself where the world allows the Shop unattended. Every sale goes in the [`ledger`].
//!
//! A buyer whose own client is Pyreal gets the stock a page at a time in compact lines for their
//! Shop window ([`window`]); any other buyer gets the plain answers. Advertising in local chat is a
//! feature of its own, off by default, never more often than every five minutes or the world's
//! own limit.

pub mod ai;
pub mod ask;
pub mod deal;
pub mod ledger;
pub mod limiter;
#[cfg(any(test, feature = "test-support"))]
pub mod sample;
pub mod sheet;
pub mod stock;
pub mod window;

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use pyreal_plugin_api::{AutoDomain, BotFeature};

use crate::action::{Action, ActionKind, Body};
use crate::activity::{Activity, After, Answer, Page, Priority, Report, Signal, Step, View, Want};
use crate::buff_others::line::key;
use crate::buff_others::request::tellable;
use crate::buff_others::{tell_line, People, Post, Tell, CHAT_LIMIT};
use crate::clock::{Budget, WallTime};
use crate::command::Command;
use crate::follow::distance;
use crate::inventory::Inventory;
use crate::world::Place;

use ask::Asked;
use deal::{Check, Deal, Sides, Tally, TradeSeen};
use ledger::{Ledger, Sale};
use limiter::Limiter;
use stock::{Found, Listing, Price, PriceKey, Prices};

/// The Shop's settings.
#[derive(Debug, Clone, PartialEq)]
pub struct ShopSettings {
    /// Each sale waits for the owner's Accept.
    pub confirm_each_sale: bool,
    /// How close a buyer must stand for the trade to open, in metres.
    pub trade_range: f32,
    /// How long a buyer asked to come closer is waited for.
    pub come_closer: Duration,
    /// How long the buyer's payment is waited for once the goods are in.
    pub pay_wait: Duration,
    /// How long a sale waits for the owner's Accept.
    pub confirm_wait: Duration,
    /// How long the buyer's own accept is waited for once the shop has accepted.
    pub accept_wait: Duration,
    /// How far from its post it may stand before walking back, in metres.
    pub post_reach: f32,
    /// A post farther than this is too far to walk back to, in metres.
    pub walk_reach: f32,
    /// How often to advertise, in minutes; never less than five.
    pub advertise_minutes: u32,
    /// Buyers waiting their turn at most.
    pub line_max: usize,
    pub prices: Prices,
}

impl Default for ShopSettings {
    fn default() -> Self {
        Self {
            confirm_each_sale: true,
            trade_range: 3.0,
            come_closer: Duration::from_secs(90),
            pay_wait: Duration::from_secs(120),
            confirm_wait: Duration::from_secs(180),
            accept_wait: Duration::from_secs(60),
            post_reach: 5.0,
            walk_reach: 400.0,
            advertise_minutes: 15,
            line_max: 5,
            prices: Prices::default(),
        }
    }
}

/// The least time between two adverts.
pub const ADVERTISE_LEAST: Duration = Duration::from_secs(5 * 60);
/// What a line the Shop can't place is answered with.
pub const PUZZLED: &str = "I only sell items. Tell me list to see them, or help for more.";
/// The longest line of a plain answer.
pub const LINE_MOST: usize = 300;
/// Lines in one answer at most.
pub const ANSWER_LINES: usize = 3;
/// Lines waiting to go out at most.
const OUTBOX_MAX: usize = 60;
/// A buyer out of sight this long has left.
const GONE: Duration = Duration::from_secs(10);
/// How far past trading range a buyer may step during a trade before it is closed, in metres.
const WALK_OFF: f32 = 7.0;
/// How long a split's new stack, the open trade, the goods in the window and a reset are waited
/// for.
const SERVER_WAIT: Duration = Duration::from_secs(20);
/// The least time between two of the shop's trade actions, the controller's own limit for them,
/// so an accept is never held back and sent later unchecked.
const TRADE_GAP: Duration = Duration::from_secs(2);
/// Sales of this session the page carries, for the host to keep.
const SESSION_SALES: usize = 20;

/// One line waiting to go out.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Out {
    to: String,
    text: String,
    /// A line about a sale under way goes before answers and listings.
    urgent: bool,
}

/// Where a sale stands.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Phase {
    /// The buyer was asked to come within trading range.
    Closer,
    /// A stack is to be split to the units sold.
    Split,
    /// The split was asked for; its new stack is looked for.
    FindSplit { before: BTreeSet<u32> },
    /// The trade is to be opened.
    Open,
    /// Opening was asked; the window is waited for.
    Opening,
    /// The goods are to go in.
    Add,
    /// The goods were put in; they are waited for on the shop's side.
    Adding,
    /// The goods are in: the buyer's payment is waited for and checked each tick.
    Pay,
    /// Both sides checked: the owner's Accept is waited for.
    Confirm,
    /// The owner accepted, or Confirm Each Sale is off: checked again, then accepted.
    Accept,
    /// The shop accepted: the buyer's accept and the server's word are waited for.
    Accepted,
    /// The trade is to start over (the reason was told).
    Reset,
    /// The reset was asked; both sides are waited for to clear.
    Resetting,
    /// The trade is to be closed, then the sale ends.
    Close,
}

/// The sale under way.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Selling {
    deal: Deal,
    key: PriceKey,
    phase: Phase,
    /// When the phase began.
    since: Duration,
    /// The item to split, and how many.
    split: Option<u32>,
    /// Both sides when last checked ready.
    checked: Option<Sides>,
    /// Out of sight since then.
    gone_since: Option<Duration>,
    /// Trades finished by the server before this one was accepted.
    completed_before: u32,
    /// The trade window has been seen open with the buyer.
    seen_open: bool,
    /// The last thing the buyer was told about what is in, so it is said once.
    said: Option<String>,
    /// The owner clicked Accept.
    owner_ok: bool,
    /// How the sale ends, once it is closing: for the buyer, then the log.
    ending: Option<(Option<String>, String)>,
}

/// A buyer waiting their turn.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Waiting {
    buyer: String,
    id: Option<u32>,
    item: String,
    count: u32,
}

/// The trade on the Shop tab.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TradeRow {
    pub buyer: String,
    /// "2 Sturdy Iron Keys".
    pub goods: String,
    /// "240 pyreals".
    pub price: String,
    /// What the buyer has put in, in words.
    pub offer: String,
    /// Where the trade stands, in a sentence.
    pub line: String,
    /// Both sides passed the check.
    pub checked: bool,
    /// The sale waits for the owner's Accept or Decline.
    pub awaiting_click: bool,
}

/// One row of the Shop tab's stock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StockRow {
    /// Its number in the list; 0 for an item with no price yet, which is never offered.
    pub number: u32,
    pub name: String,
    pub count: u32,
    pub price: Price,
    /// It has a price and is offered to buyers.
    pub priced: bool,
    /// One carried item of it, by which the tab changes or removes its price.
    pub item: u32,
    pub icon: u32,
}

/// What the Shop tab shows.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ShopDesk {
    /// What it is doing, in a line: "Selling at the Holtburg Lifestone."
    pub headline: String,
    pub selling: bool,
    pub post: Option<String>,
    /// The post's place as kept, `cell x y z|label`.
    pub post_place: Option<String>,
    pub stock: Vec<StockRow>,
    /// Carried items not listed, with why one can't be, for Add Item.
    pub candidates: Vec<(u32, String, Option<String>)>,
    pub trade: Option<TradeRow>,
    /// Buyers waiting their turn: "Mira, for a Steel Key".
    pub waiting: Vec<String>,
    pub confirm_each_sale: bool,
    pub today_sales: u32,
    /// "6,420 pyreals".
    pub today_takings: String,
    /// "2, both for the wrong coin".
    pub turned_away: String,
    pub today_restarts: u32,
    /// Today's sales, newest first: "4:05 PM Sold 2 Sturdy Iron Keys to Kaelis for 240 pyreals."
    pub recent: Vec<String>,
    /// The fair-turn limits: one command per buyer every `gap_secs`, `per_minute` lines out.
    pub gap_secs: u32,
    pub per_minute: u32,
    pub sent_last_minute: u32,
    /// The last buyer who told it something, and how long ago.
    pub last_tell: Option<(String, String)>,
    /// The item closest to selling out, and how many are left.
    pub lowest: Option<(String, u32)>,
    /// What the Low-Power card shows of it.
    pub card: Vec<(String, String)>,
    /// The prices as kept, for the client to write when they change.
    pub prices_text: String,
    /// The sales of this session, oldest first (the last few), for the client to keep.
    pub session_sales: Vec<Sale>,
    /// Sales since it was turned on.
    pub sold: u32,
    /// How often the advert goes, while advertising is on and allowed; empty otherwise.
    pub advertise: String,
    /// What the AI answers spent and why they answer with keywords now, when they do.
    pub ai: crate::ai::AiDesk,
}

/// What the activities share.
#[derive(Debug)]
struct State {
    s: ShopSettings,
    limiter: Limiter,
    outbox: VecDeque<Out>,
    post: Option<Post>,
    here: Option<Place>,
    looked_at: Option<Duration>,
    people: Option<Arc<People>>,
    inventory: Option<Arc<Inventory>>,
    trade: Option<Arc<TradeSeen>>,
    wall: Option<WallTime>,
    server_advertise: u32,
    me: Option<(String, u32)>,
    listings: Vec<Listing>,
    sale: Option<Selling>,
    waiting: VecDeque<Waiting>,
    /// Buyers whose client asked for the window, and when.
    window: BTreeMap<String, Duration>,
    ledger: Ledger,
    session: Vec<Sale>,
    sold: u32,
    last_tell: Option<(String, Duration)>,
    deaths: Option<u32>,
    /// The Shop ticked then (it is on).
    on_at: Option<Duration>,
    next_advert: Option<Duration>,
    /// When the shop last sent a trade action.
    trade_at: Option<Duration>,
    /// The chat limit the controller keeps, so a line counted by the limiter goes at once.
    pace: pyreal_plugin_api::pace::Pace,
    /// Walking back waits until then.
    post_hold: Option<Duration>,
    /// Replies said once per buyer lately, so a puzzled buyer is not told twice.
    puzzled: BTreeMap<String, Duration>,
    /// The AI answers' bridge, and whether its switch is on and allowed now.
    ai: Option<crate::ai::Bridge>,
    ai_live: bool,
    /// Lines told later, each with when it goes.
    later: Vec<(Duration, String, String)>,
    /// Advertising is on and allowed.
    advert_live: bool,
    now: Duration,
    notes: Vec<String>,
    shown: Vec<String>,
    desk: ShopDesk,
}

/// How the lines saying where the post is begin.
const POST_LINE: &str = "Its post is ";

impl State {
    fn new(s: ShopSettings) -> Self {
        Self {
            s,
            limiter: Limiter::default(),
            outbox: VecDeque::new(),
            post: None,
            here: None,
            looked_at: None,
            people: None,
            inventory: None,
            trade: None,
            wall: None,
            server_advertise: 0,
            me: None,
            listings: Vec::new(),
            sale: None,
            waiting: VecDeque::new(),
            window: BTreeMap::new(),
            ledger: Ledger::default(),
            session: Vec::new(),
            sold: 0,
            last_tell: None,
            deaths: None,
            on_at: None,
            next_advert: None,
            trade_at: None,
            pace: pyreal_plugin_api::pace::Pace::chat(),
            post_hold: None,
            puzzled: BTreeMap::new(),
            ai: None,
            ai_live: false,
            later: Vec::new(),
            advert_live: false,
            now: Duration::ZERO,
            notes: Vec::new(),
            shown: Vec::new(),
            desk: ShopDesk::default(),
        }
    }

    fn note(&mut self, line: String) {
        if !self.shown.contains(&line) {
            self.notes.push(line.clone());
            self.shown.push(line);
            if self.shown.len() > 20 {
                self.shown.remove(0);
            }
        }
    }

    fn note_post(&mut self, line: String) {
        self.shown.retain(|l| !l.starts_with(POST_LINE));
        self.note(line);
    }

    /// Whether a line may go out now: within the limiter and the chat limit.
    fn may_send(&mut self, now: Duration) -> bool {
        self.limiter.room(now) && self.pace.ready(now.as_secs_f64())
    }

    /// A line goes out now.
    fn sending(&mut self, now: Duration) {
        self.limiter.sent(now);
        self.pace.note(now.as_secs_f64());
    }

    /// A line to `to`; an urgent one (about a sale under way) goes ahead of answers.
    fn tell(&mut self, to: &str, text: impl Into<String>, urgent: bool) {
        if !tellable(to) {
            return;
        }
        let out = Out {
            to: to.trim_start_matches('+').to_owned(),
            text: text.into(),
            urgent,
        };
        if self.outbox.len() >= OUTBOX_MAX {
            if !urgent {
                self.note(
                    "Replies are coming faster than they can be sent, so some were dropped.".into(),
                );
                return;
            }
            // A sale's line takes the place of the newest answer.
            if let Some(i) = self.outbox.iter().rposition(|o| !o.urgent) {
                self.outbox.remove(i);
            } else {
                return;
            }
        }
        if urgent {
            let at = self
                .outbox
                .iter()
                .position(|o| !o.urgent)
                .unwrap_or(self.outbox.len());
            self.outbox.insert(at, out);
        } else {
            self.outbox.push_back(out);
        }
    }

    /// An answer of at most three lines to `to`.
    fn answer(&mut self, to: &str, lines: Vec<String>) {
        for l in lines.into_iter().take(ANSWER_LINES) {
            self.tell(to, l, false);
        }
    }

    fn post_distance(&self) -> Option<f32> {
        Some(distance(&self.here?, &self.post.as_ref()?.place))
    }

    fn walk_back_due(&self, now: Duration) -> bool {
        let idle = self.sale.as_ref().is_none_or(|s| s.phase == Phase::Closer);
        idle && self.post_distance().is_some_and(|d| {
            d > self.s.post_reach
                && d <= self.s.walk_reach
                && self.post_hold.is_none_or(|t| now >= t)
        })
    }

    /// " at the Holtburg Lifestone", or nothing for a post with no name.
    fn post_words(&self) -> String {
        self.post
            .as_ref()
            .and_then(|p| p.label.clone())
            .map(|l| format!(" at {l}"))
            .unwrap_or_default()
    }

    /// Look at the world once a tick.
    fn look(&mut self, view: &View<'_>) {
        if self.looked_at == Some(view.now) {
            return;
        }
        self.looked_at = Some(view.now);
        let w = view.world;
        self.now = view.now;
        self.on_at = Some(view.now);
        // Lines due by now join the replies.
        self.later.sort_by_key(|(at, _, _)| *at);
        while self.later.first().is_some_and(|(at, _, _)| *at <= view.now) {
            let (_, name, text) = self.later.remove(0);
            self.tell(&name, text, false);
        }
        self.here = w.position;
        if w.wall.is_some() {
            self.wall = w.wall;
        }
        self.server_advertise = w.server_advertise_minutes;
        if self.post.is_none() {
            if let Some(p) = w.position {
                self.post = Some(Post {
                    place: p,
                    label: None,
                });
                self.note_post("Its post is where it stood when it was turned on.".into());
            }
        }
        if let Some(p) = &w.people {
            self.people = Some(Arc::clone(p));
        }
        if let Some(c) = &w.character {
            self.me = Some((c.name.clone(), c.id));
        }
        if let Some(t) = &w.trade {
            self.trade = Some(Arc::clone(t));
        }
        if let Some(inv) = &w.inventory {
            let fresh = self
                .inventory
                .as_ref()
                .is_none_or(|old| !Arc::ptr_eq(old, inv));
            if fresh {
                self.listings = stock::listings(inv, &self.s.prices);
                self.inventory = Some(Arc::clone(inv));
            }
        }
        if let Some(d) = self.deaths {
            if w.deaths > d {
                self.note("The character died. It goes back to its post and carries on.".into());
                if let Some(sale) = self.sale.take() {
                    self.tell(
                        &sale.deal.buyer,
                        "I was killed, so our trade is off. Tell me buy again when I am back.",
                        true,
                    );
                }
                self.post_hold = None;
            }
        }
        self.deaths = Some(w.deaths);
        self.step_sale(view.now);
        self.update_desk(view.now);
    }

    fn person(&self, name: &str, id: Option<u32>) -> Option<crate::buff_others::Person> {
        self.people.as_ref().and_then(|p| p.find(name, id).cloned())
    }

    /// How far `name` stands from the character, if seen.
    fn buyer_distance(&self, name: &str, id: Option<u32>) -> Option<f32> {
        let p = self.person(name, id)?;
        Some(distance(&self.here?, &p.place?))
    }

    /// A tell heard.
    fn heard(&mut self, t: &Tell, now: Duration) {
        if self
            .me
            .as_ref()
            .is_some_and(|(n, id)| key(n) == key(&t.from) || t.id == Some(*id))
        {
            return;
        }
        if !tellable(&t.from) {
            return;
        }
        self.last_tell = Some((t.from.clone(), now));
        // One command per buyer every two seconds; a faster one has no answer.
        if !self.limiter.hear(&t.from, now) {
            self.note(format!(
                "{} is sending tells faster than one every {} seconds, so some had no answer.",
                t.from,
                self.limiter.gap.as_secs()
            ));
            return;
        }
        let name = t.from.clone();
        match window::heard(&t.text) {
            window::Heard::Hello => {
                self.window.insert(key(&name), now);
                for l in window::page(&self.listings, 1) {
                    self.tell(&name, l, false);
                }
                return;
            }
            window::Heard::Page(n) => {
                // A page asked again while one is still going out to them waits for it.
                let busy = self
                    .outbox
                    .iter()
                    .any(|o| key(&o.to) == key(&name) && o.text.starts_with(window::TAG));
                if self.window.contains_key(&key(&name)) && !busy {
                    for l in window::page(&self.listings, n) {
                        self.tell(&name, l, false);
                    }
                }
                return;
            }
            window::Heard::No => {}
        }
        match ask::read(&t.text) {
            Asked::Help => self.answer(
                &name,
                vec![
                    "I sell items by trade. Tell me list to see them, price and an item's name for its price, or buy and an item's name to trade. Tell me buy 3 and its name for more than one.".into(),
                ],
            ),
            Asked::Unknown => {
                // Words the Shop can't place go to Claude while AI answers are on.
                if self.ai_live && self.ask_ai(t, now).is_none() {
                    return;
                }
                let again = self
                    .puzzled
                    .get(&key(&name))
                    .is_none_or(|at| now.saturating_sub(*at) >= Duration::from_secs(120));
                if again {
                    self.puzzled.insert(key(&name), now);
                    self.answer(&name, vec![PUZZLED.into()]);
                }
            }
            Asked::List(page) => {
                let lines = self.list_lines(page);
                self.answer(&name, lines);
            }
            Asked::Price(item) => {
                let line = match stock::find(&self.listings, &item) {
                    Found::One(l) => format!(
                        "{} is {} each, and I have {}. Tell me buy {} to trade.",
                        l.name,
                        l.price.words(1),
                        stock::grouped(u64::from(l.count)),
                        l.name
                    ),
                    Found::Several(names) => format!(
                        "Which one? {}. Tell me price and its number.",
                        names.join(", ")
                    ),
                    Found::None => {
                        "I don't sell that. Tell me list to see what I have.".to_owned()
                    }
                };
                self.answer(&name, vec![line]);
            }
            Asked::Buy { count, item } => self.buy(&name, t.id, count, &item, now),
            Asked::Cancel => self.cancel(&name, now),
        }
    }

    /// The plain stock in at most three lines, from page `page`.
    fn list_lines(&self, page: u32) -> Vec<String> {
        if self.listings.is_empty() {
            return vec!["I have nothing for sale right now.".into()];
        }
        let items: Vec<String> = self
            .listings
            .iter()
            .map(|l| {
                format!(
                    "#{} {} {}{}",
                    l.number,
                    l.name,
                    l.price.words(1),
                    if l.count > 1 {
                        format!(" ({} left)", stock::grouped(u64::from(l.count)))
                    } else {
                        String::new()
                    }
                )
            })
            .collect();
        // Pages of three lines each.
        let mut pages: Vec<Vec<String>> = vec![Vec::new()];
        let mut cur = String::from("For sale: ");
        for it in &items {
            if cur.len() + it.len() + 2 > LINE_MOST - 60 {
                let lines = pages.last_mut().map_or(0, |p| {
                    p.push(std::mem::take(&mut cur));
                    p.len()
                });
                if lines == ANSWER_LINES {
                    pages.push(Vec::new());
                }
            }
            if !cur.is_empty() && !cur.ends_with(": ") {
                cur.push_str(", ");
            }
            cur.push_str(it);
        }
        if let Some(p) = pages.last_mut() {
            p.push(cur);
        }
        pages.retain(|p| !p.is_empty());
        let n = pages.len();
        let at = usize::try_from(page).unwrap_or(1).clamp(1, n) - 1;
        let mut lines = pages.swap_remove(at);
        let tail = if at + 1 < n {
            format!(" Tell me list {} for more.", at + 2)
        } else {
            " Tell me buy and the item's name to trade.".to_owned()
        };
        if let Some(last) = lines.last_mut() {
            last.push('.');
            last.push_str(&tail);
        }
        lines
    }

    /// A buyer asks to buy `count` of `item`.
    fn buy(&mut self, name: &str, id: Option<u32>, count: u32, item: &str, now: Duration) {
        let l = match stock::find(&self.listings, item) {
            Found::One(l) => l.clone(),
            Found::Several(names) => {
                self.answer(
                    name,
                    vec![format!(
                        "Which one? {}. Tell me buy and its number.",
                        names.join(", ")
                    )],
                );
                return;
            }
            Found::None => {
                self.answer(
                    name,
                    vec!["I don't sell that. Tell me list to see what I have.".into()],
                );
                return;
            }
        };
        if count > l.count {
            self.answer(name, vec![format!("I have only {}.", l.units(l.count))]);
            return;
        }
        let largest = l
            .items
            .first()
            .and_then(|i| {
                self.inventory
                    .as_ref()?
                    .items
                    .get(i)
                    .map(|t| t.stack.max(1))
            })
            .unwrap_or(1);
        if count > largest {
            self.answer(
                name,
                vec![format!(
                    "I can sell at most {} in one trade. Tell me buy {largest} {} for those.",
                    l.units(largest),
                    l.name
                )],
            );
            return;
        }
        if let Some(sale) = &self.sale {
            if key(&sale.deal.buyer) == key(name) {
                self.answer(
                    name,
                    vec!["We are trading already. Tell me cancel to call it off first.".into()],
                );
                return;
            }
            if let Some(w) = self.waiting.iter_mut().find(|w| key(&w.buyer) == key(name)) {
                w.item = l.name.clone();
                w.count = count;
                self.answer(
                    name,
                    vec!["You are in line, and I changed what you are buying.".into()],
                );
                return;
            }
            if self.waiting.len() >= self.s.line_max {
                self.answer(
                    name,
                    vec!["Too many buyers are waiting. Tell me again in a few minutes.".into()],
                );
                return;
            }
            let ahead = sale.deal.buyer.clone();
            self.waiting.push_back(Waiting {
                buyer: name.to_owned(),
                id,
                item: l.name.clone(),
                count,
            });
            let place = self.waiting.len();
            self.answer(
                name,
                vec![if place == 1 {
                    format!("I am trading with {ahead} now. You are next, and I will tell you when.")
                } else {
                    format!(
                        "I am trading with {ahead} now. You are {} in line, and I will tell you when.",
                        crate::buff_others::request::ordinal(place)
                    )
                }],
            );
            return;
        }
        self.start(name, id, count, &l, now);
    }

    /// A sale of `count` of `l` to `name` begins.
    fn start(&mut self, name: &str, id: Option<u32>, count: u32, l: &Listing, now: Duration) {
        let id = id.or_else(|| self.person(name, None).map(|p| p.id));
        let deal = Deal {
            buyer: name.to_owned(),
            buyer_id: id,
            name: l.name.clone(),
            class: l.class,
            count,
            goods: None,
            total: l.price.amount.saturating_mul(u64::from(count)),
            coin: l.price.coin,
        };
        // A stack of exactly the units sold goes in as it is; a larger one is split first.
        let inv = self.inventory.clone();
        let stacks: Vec<(u32, u32)> = l
            .items
            .iter()
            .filter_map(|i| inv.as_ref()?.items.get(i).map(|t| (t.id, t.stack.max(1))))
            .collect();
        let (goods, split) = match stacks.iter().find(|(_, n)| *n == count) {
            Some((i, _)) => (Some(*i), None),
            None => (
                None,
                stacks
                    .iter()
                    .filter(|(_, n)| *n > count)
                    .min_by_key(|(_, n)| *n)
                    .map(|(i, _)| *i),
            ),
        };
        let mut sale = Selling {
            deal: Deal { goods, ..deal },
            key: l.key.clone(),
            phase: Phase::Closer,
            since: now,
            split,
            checked: None,
            gone_since: None,
            completed_before: self.trade.as_ref().map_or(0, |t| t.completed),
            seen_open: false,
            said: None,
            owner_ok: false,
            ending: None,
        };
        self.notes.push(format!(
            "{name} wants {} for {}.",
            sale.deal.goods_words(),
            sale.deal.price_words()
        ));
        let near = self
            .buyer_distance(name, sale.deal.buyer_id)
            .is_some_and(|d| d <= self.s.trade_range);
        if near {
            sale.phase = if split.is_some() {
                Phase::Split
            } else {
                Phase::Open
            };
            self.tell(
                name,
                format!(
                    "{} for {}. I am opening the trade.",
                    capitalised(&sale.deal.goods_words()),
                    sale.deal.price_words()
                ),
                true,
            );
        } else {
            let at = self.post_words();
            self.tell(
                name,
                format!(
                    "{} for {}. Come and stand next to me{at} and I will open the trade.",
                    capitalised(&sale.deal.goods_words()),
                    sale.deal.price_words()
                ),
                true,
            );
        }
        self.sale = Some(sale);
    }

    /// A buyer asks to call off their sale or leave the line.
    fn cancel(&mut self, name: &str, now: Duration) {
        if let Some(i) = self.waiting.iter().position(|w| key(&w.buyer) == key(name)) {
            self.waiting.remove(i);
            self.answer(name, vec!["You have left the line.".into()]);
            return;
        }
        if self
            .sale
            .as_ref()
            .is_some_and(|s| key(&s.deal.buyer) == key(name))
        {
            self.end_sale(
                Some("The trade is called off.".into()),
                format!("{name} called off the trade."),
                now,
            );
            return;
        }
        self.answer(name, vec!["We are not trading.".into()]);
    }

    /// End the sale under way: close the trade if it is open with the buyer, tell them, note it.
    fn end_sale(&mut self, to_buyer: Option<String>, note: String, now: Duration) {
        let Some(sale) = self.sale.as_mut() else {
            return;
        };
        let open = self
            .trade
            .as_ref()
            .is_some_and(|t| t.open && t.partner.is_some() && t.partner == sale.deal.buyer_id);
        if open && sale.phase != Phase::Close {
            sale.ending = Some((to_buyer, note));
            sale.phase = Phase::Close;
            sale.since = now;
            return;
        }
        let sale = self.sale.take();
        if let Some(sale) = sale {
            if let Some(t) = to_buyer {
                self.tell(&sale.deal.buyer, t, true);
            }
        }
        self.notes.push(note);
        self.next_buyer(now);
    }

    /// The next buyer in line, if any, begins.
    fn next_buyer(&mut self, now: Duration) {
        while let Some(w) = self.waiting.pop_front() {
            let l = match stock::find(&self.listings, &w.item) {
                Found::One(l) if l.count >= w.count => l.clone(),
                _ => {
                    self.tell(
                        &w.buyer,
                        format!("Sorry, I have no more {} to sell.", stock::plural(&w.item)),
                        true,
                    );
                    continue;
                }
            };
            self.start(&w.buyer, w.id, w.count, &l, now);
            return;
        }
    }

    /// Start the trade over: reset it, say why, and count it.
    fn restart(&mut self, why: String, reason: Option<&str>, now: Duration) {
        let Some(sale) = self.sale.as_mut() else {
            return;
        };
        let buyer = sale.deal.buyer.clone();
        sale.phase = Phase::Reset;
        sale.since = now;
        sale.checked = None;
        sale.said = None;
        sale.owner_ok = false;
        let at = self.wall.map_or(0, |w| w.unix_ms);
        self.ledger.restarts.push(at);
        if let Some(r) = reason {
            self.ledger.turned_away.push((at, r.to_owned()));
        }
        self.tell(&buyer, why.clone(), true);
        self.notes.push(format!(
            "A trade with {buyer} started over because the offer changed. {why}"
        ));
    }

    /// The sale's next step, from what the world shows: run each tick.
    #[allow(clippy::too_many_lines)]
    fn step_sale(&mut self, now: Duration) {
        let Some(sale) = self.sale.clone() else {
            if self.trade.as_ref().is_some_and(|t| t.open) && self.on_at == Some(now) {
                // A trade nobody asked for: the shop never accepts it.
                let partner = self.trade.as_ref().map(|t| t.partner_name.clone());
                if let Some(p) = partner.filter(|p| !p.is_empty()) {
                    let k = key(&p);
                    if self
                        .puzzled
                        .get(&k)
                        .is_none_or(|at| now.saturating_sub(*at) >= Duration::from_secs(60))
                    {
                        self.puzzled.insert(k, now);
                        self.tell(
                            &p,
                            "I sell by tell. Tell me list to see my stock, then buy and the item's name, and I will open the trade.",
                            false,
                        );
                    }
                }
            }
            return;
        };
        let trade = self.trade.clone().unwrap_or_default();
        let buyer = sale.deal.buyer.clone();
        let since = now.saturating_sub(sale.since);
        // The buyer leaving ends any sale.
        let seen = self.person(&buyer, sale.deal.buyer_id);
        let gone = match (&seen, sale.gone_since) {
            (Some(_), _) => None,
            (None, Some(t)) => Some(t),
            (None, None) => Some(now),
        };
        if let Some(s) = self.sale.as_mut() {
            s.gone_since = gone;
            if s.deal.buyer_id.is_none() {
                s.deal.buyer_id = seen.as_ref().map(|p| p.id);
            }
        }
        if gone.is_some_and(|t| now.saturating_sub(t) >= GONE) && sale.phase != Phase::Close {
            self.end_sale(
                Some("You left, so the trade is off. Tell me buy again when you are back.".into()),
                format!("{buyer} left, so the sale ended."),
                now,
            );
            return;
        }
        let d = self.buyer_distance(&buyer, sale.deal.buyer_id);
        let trading = !matches!(sale.phase, Phase::Closer | Phase::Close);
        if trading && d.is_some_and(|d| d > self.s.trade_range + WALK_OFF) {
            self.end_sale(
                Some(
                    "You walked away, so I closed the trade. Tell me buy again when you are back."
                        .into(),
                ),
                format!("{buyer} walked away, so the sale ended."),
                now,
            );
            return;
        }
        // The window closed by the buyer, once it had been open.
        if sale.seen_open && !trade.open && !matches!(sale.phase, Phase::Close) {
            self.sale = None;
            self.tell(
                &buyer,
                "The trade was closed. Tell me buy again to start over.",
                true,
            );
            self.notes.push(format!("{buyer} closed the trade."));
            self.next_buyer(now);
            return;
        }
        if trade.open && trade.partner == sale.deal.buyer_id && sale.deal.buyer_id.is_some() {
            if let Some(s) = self.sale.as_mut() {
                s.seen_open = true;
            }
        }
        // A trade with someone else open meanwhile: the shop's own trade waits.
        match sale.phase {
            Phase::Closer => {
                if d.is_some_and(|d| d <= self.s.trade_range) {
                    let next = if sale.split.is_some() {
                        Phase::Split
                    } else {
                        Phase::Open
                    };
                    self.set_phase(next, now);
                } else if since >= self.s.come_closer {
                    self.end_sale(
                        Some(
                            "I could not wait longer. Tell me buy again when you are next to me."
                                .into(),
                        ),
                        format!("{buyer} did not come close enough to trade."),
                        now,
                    );
                }
            }
            Phase::FindSplit { ref before } => {
                let found = self.inventory.as_ref().and_then(|inv| {
                    inv.carried()
                        .find(|t| {
                            !before.contains(&t.id)
                                && sale.key.covers(t)
                                && t.stack.max(1) == sale.deal.count
                        })
                        .map(|t| t.id)
                });
                if let Some(g) = found {
                    if let Some(s) = self.sale.as_mut() {
                        s.deal.goods = Some(g);
                    }
                    self.set_phase(Phase::Open, now);
                } else if since >= SERVER_WAIT {
                    self.end_sale(
                        Some("Sorry, something went wrong on my side. Tell me buy again.".into()),
                        "The split stack did not appear.".into(),
                        now,
                    );
                }
            }
            Phase::Opening => {
                if trade.open && trade.partner == sale.deal.buyer_id {
                    self.set_phase(
                        if trade.mine.is_empty() {
                            Phase::Add
                        } else {
                            Phase::Reset
                        },
                        now,
                    );
                } else if since >= SERVER_WAIT {
                    self.end_sale(
                        Some("The trade did not open. Tell me buy again.".into()),
                        format!("The trade with {buyer} did not open."),
                        now,
                    );
                }
            }
            Phase::Adding => {
                let goods = sale.deal.goods;
                if goods.is_some() && trade.mine.iter().any(|o| Some(o.id) == goods) {
                    self.set_phase(Phase::Pay, now);
                    self.tell(
                        &buyer,
                        format!(
                            "{} {} in the trade window. Put in {} and accept.",
                            capitalised(&sale.deal.goods_words()),
                            if sale.deal.count == 1 { "is" } else { "are" },
                            sale.deal.price_words()
                        ),
                        true,
                    );
                } else if since >= SERVER_WAIT {
                    self.end_sale(
                        Some("Sorry, I could not put the goods in. Tell me buy again.".into()),
                        "The goods did not go into the trade window.".into(),
                        now,
                    );
                }
            }
            Phase::Resetting => {
                if trade.mine.is_empty() && trade.theirs.is_empty() {
                    self.set_phase(Phase::Add, now);
                } else if since >= SERVER_WAIT {
                    self.end_sale(
                        Some("The trade could not start over. Tell me buy again.".into()),
                        "The trade did not reset.".into(),
                        now,
                    );
                }
            }
            Phase::Pay => match deal::check(&sale.deal, &trade) {
                Check::Ready => {
                    if let Some(s) = self.sale.as_mut() {
                        s.checked = Some(trade.sides());
                    }
                    if self.s.confirm_each_sale {
                        self.set_phase(Phase::Confirm, now);
                        self.notes.push(format!(
                            "{buyer} offers {} for {}. Both sides checked. Accept or Decline on the Shop tab.",
                            Tally::of(&trade.theirs).words(),
                            sale.deal.goods_words()
                        ));
                        self.tell(
                            &buyer,
                            "Your offer is right. The seller confirms the sale in a moment.",
                            true,
                        );
                    } else {
                        self.set_phase(Phase::Accept, now);
                    }
                }
                Check::Wrong(why) => {
                    let reason = reason_of(&why);
                    self.restart(format!("{why} The trade has started over."), reason, now);
                }
                Check::Waiting(why) => {
                    if sale.said.as_deref() != Some(why.as_str())
                        && !trade.theirs.is_empty()
                        && !why.starts_with("I am still reading")
                    {
                        if let Some(s) = self.sale.as_mut() {
                            s.said = Some(why.clone());
                        }
                        self.tell(&buyer, why, true);
                    }
                    if since >= self.s.pay_wait {
                        self.ledger
                            .turned_away
                            .push((self.wall.map_or(0, |w| w.unix_ms), "short payment".into()));
                        self.end_sale(
                            Some("I could not wait longer for the payment. Tell me buy again when you have it.".into()),
                            format!("{buyer} did not pay in time."),
                            now,
                        );
                    }
                }
            },
            Phase::Confirm => {
                if let Some(why) = sale
                    .checked
                    .as_ref()
                    .and_then(|c| deal::changed(c, &trade.sides()))
                {
                    self.restart(why, None, now);
                } else if sale.owner_ok {
                    self.set_phase(Phase::Accept, now);
                } else if since >= self.s.confirm_wait {
                    self.end_sale(
                        Some(
                            "The seller is not here to confirm the sale. Tell me buy again later."
                                .into(),
                        ),
                        format!("The sale to {buyer} was not confirmed in time."),
                        now,
                    );
                }
            }
            Phase::Accepted => {
                if trade.completed > sale.completed_before {
                    self.sold(now);
                } else if let Some(why) = sale
                    .checked
                    .as_ref()
                    .and_then(|c| deal::changed(c, &trade.sides()))
                {
                    self.restart(why, None, now);
                } else if since >= self.s.accept_wait {
                    self.end_sale(
                        Some("You did not accept in time. Tell me buy again to start over.".into()),
                        format!("{buyer} did not accept in time."),
                        now,
                    );
                }
            }
            Phase::Close if since >= SERVER_WAIT => {
                // The close was never answered: the sale ends anyway.
                if let Some(s) = self.sale.as_mut() {
                    s.phase = Phase::Close;
                    s.seen_open = false;
                }
                self.finish_close(now);
            }
            Phase::Split
            | Phase::Open
            | Phase::Add
            | Phase::Accept
            | Phase::Reset
            | Phase::Close => {}
        }
    }

    fn set_phase(&mut self, phase: Phase, now: Duration) {
        if let Some(s) = self.sale.as_mut() {
            s.phase = phase;
            s.since = now;
        }
    }

    /// The trade finished: the sale is in the ledger.
    fn sold(&mut self, now: Duration) {
        let Some(sale) = self.sale.take() else { return };
        let at = self.wall.map_or(0, |w| w.unix_ms);
        let rec = Sale {
            at_ms: at,
            buyer: sale.deal.buyer.clone(),
            goods: sale.deal.name.clone(),
            count: sale.deal.count,
            price: sale.deal.total,
            coin: sale.deal.coin,
        };
        self.notes.push(rec.log_line());
        self.ledger.record(rec.clone());
        self.session.push(rec);
        if self.session.len() > SESSION_SALES {
            self.session.remove(0);
        }
        self.sold += 1;
        let thanks = if sale.deal.count == 1 {
            "Thank you. It is yours."
        } else {
            "Thank you. They are yours."
        };
        self.tell(&sale.deal.buyer, thanks, true);
        // The window stays up after the server's word: it is closed, then the next buyer.
        self.sale = Some(Selling {
            phase: Phase::Close,
            since: now,
            ending: Some((None, String::new())),
            seen_open: false,
            ..sale
        });
    }

    /// The trade closed: the sale ends as it was set to.
    fn finish_close(&mut self, now: Duration) {
        let Some(sale) = self.sale.take() else { return };
        if let Some((to_buyer, note)) = sale.ending {
            if let Some(t) = to_buyer {
                self.tell(&sale.deal.buyer, t, true);
            }
            if !note.is_empty() {
                self.notes.push(note);
            }
        }
        self.next_buyer(now);
    }

    /// The tab and the Low-Power card.
    fn update_desk(&mut self, now: Duration) {
        let wall = self.wall.unwrap_or(WallTime {
            unix_ms: 0,
            utc_offset_secs: 0,
        });
        let today = self.ledger.today(wall);
        let at = self.post_words();
        let trade = self.sale.as_ref().map(|s| {
            let t = self.trade.clone().unwrap_or_default();
            let offer = Tally::of(&t.theirs).words();
            let goods = s.deal.goods_words();
            let price = s.deal.price_words();
            let line = match s.phase {
                Phase::Closer => {
                    format!("Waiting for {} to come within trading range.", s.deal.buyer)
                }
                Phase::Split | Phase::FindSplit { .. } => {
                    format!("Splitting {goods} off the stack.")
                }
                Phase::Open | Phase::Opening => format!("Opening the trade with {}.", s.deal.buyer),
                Phase::Add | Phase::Adding => format!("Putting {goods} in the trade window."),
                Phase::Pay => format!("{} is buying {goods} and offers {offer}.", s.deal.buyer),
                Phase::Confirm => format!(
                    "{} is buying {goods} and offers {offer}. Both sides checked.",
                    s.deal.buyer
                ),
                Phase::Accept | Phase::Accepted => {
                    format!("Accepted. Waiting for {} to accept.", s.deal.buyer)
                }
                Phase::Reset | Phase::Resetting => "Starting the trade over.".to_owned(),
                Phase::Close => "Closing the trade.".to_owned(),
            };
            TradeRow {
                buyer: s.deal.buyer.clone(),
                goods,
                price,
                offer,
                line,
                checked: matches!(s.phase, Phase::Confirm | Phase::Accept | Phase::Accepted),
                awaiting_click: s.phase == Phase::Confirm,
            }
        });
        let headline = if self.listings.is_empty() {
            "Nothing is for sale. Add items and set their prices.".to_owned()
        } else {
            match &trade {
                Some(t) if t.awaiting_click => {
                    format!("Selling{at}. A sale to {} waits for your Accept.", t.buyer)
                }
                Some(t) => format!("Selling{at}. Trading with {}.", t.buyer),
                None => format!("Selling{at}."),
            }
        };
        let lowest = self
            .listings
            .iter()
            .min_by_key(|l| l.count)
            .map(|l| (l.name.clone(), l.count));
        let last_tell = self
            .last_tell
            .as_ref()
            .map(|(n, t)| (n.clone(), crate::buff_others::ago(now.saturating_sub(*t))));
        // The card draws the Shop's own line and the last tell itself.
        let mut card = Vec::new();
        if let Some(t) = &trade {
            card.push((
                "Trading now".to_owned(),
                if t.awaiting_click {
                    format!("{}, {}, waiting for your click", t.buyer, t.goods)
                } else {
                    format!("{}, {}", t.buyer, t.goods)
                },
            ));
        }
        card.push(("Today".to_owned(), today.words()));
        if let Some((n, c)) = &lowest {
            card.push(("Lowest stock".to_owned(), format!("{n}, {c} left")));
        }
        let every = self.advertise_every();
        let advertise = if self.advert_live {
            format!(
                "Says what the shop sells every {}.",
                crate::buff_others::wait_words(every)
                    .trim_start_matches("about ")
                    .to_owned()
            )
        } else {
            String::new()
        };
        let unpriced = self
            .inventory
            .as_ref()
            .map(|inv| stock::unpriced(inv, &self.s.prices))
            .unwrap_or_default();
        let candidates = self
            .inventory
            .as_ref()
            .map(|inv| {
                stock::candidates(inv, &self.s.prices)
                    .into_iter()
                    .map(|(i, n, w)| (i, n, w.map(str::to_owned)))
                    .collect()
            })
            .unwrap_or_default();
        let sent = self.limiter.sent_last_minute(now);
        self.desk = ShopDesk {
            headline,
            selling: !self.listings.is_empty(),
            post: self.post.as_ref().map(|p| {
                p.label
                    .clone()
                    .unwrap_or_else(|| "where it stood".to_owned())
            }),
            post_place: self.post.as_ref().map(Post::write),
            stock: self
                .listings
                .iter()
                .map(|l| StockRow {
                    number: l.number,
                    name: l.name.clone(),
                    count: l.count,
                    price: l.price,
                    priced: true,
                    item: l.items.first().copied().unwrap_or(0),
                    icon: l.icon,
                })
                .chain(
                    unpriced
                        .into_iter()
                        .map(|(item, name, count, icon)| StockRow {
                            number: 0,
                            name,
                            count,
                            price: Price {
                                amount: 0,
                                coin: stock::Coin::Pyreals,
                            },
                            priced: false,
                            item,
                            icon,
                        }),
                )
                .collect(),
            candidates,
            trade,
            waiting: self
                .waiting
                .iter()
                .map(|w| format!("{}, for {}", w.buyer, stock::units(&w.item, w.count)))
                .collect(),
            confirm_each_sale: self.s.confirm_each_sale,
            today_sales: today.sales,
            today_takings: stock::money(today.pyreals),
            turned_away: today.turned_away_words(),
            today_restarts: today.restarts,
            recent: self
                .ledger
                .recent(wall, 8)
                .into_iter()
                .map(|s| {
                    format!(
                        "{} {}",
                        ledger::clock_words(s.at_ms, wall.utc_offset_secs),
                        s.sentence()
                    )
                })
                .collect(),
            gap_secs: u32::try_from(self.limiter.gap.as_secs()).unwrap_or(2),
            per_minute: u32::try_from(self.limiter.per_minute).unwrap_or(30),
            sent_last_minute: u32::try_from(sent).unwrap_or(u32::MAX),
            last_tell,
            lowest,
            card,
            prices_text: self.s.prices.write(),
            session_sales: self.session.clone(),
            sold: self.sold,
            advertise,
            ai: self
                .ai
                .as_ref()
                .map(crate::ai::Bridge::desk)
                .unwrap_or_default(),
        };
    }

    /// How often the advert may go: the owner's setting, never under five minutes nor the
    /// world's own limit.
    fn advertise_every(&self) -> Duration {
        let mins = self.s.advertise_minutes.max(self.server_advertise);
        Duration::from_secs(u64::from(mins) * 60).max(ADVERTISE_LEAST)
    }

    /// The advert: what is for sale, within one line.
    fn advert(&self) -> Option<String> {
        if self.listings.is_empty() {
            return None;
        }
        let mut names: Vec<String> = Vec::new();
        let mut len = 0;
        for l in &self.listings {
            let n = if l.count > 1 {
                stock::plural(&l.name)
            } else {
                l.name.clone()
            };
            if len + n.len() > 120 {
                break;
            }
            len += n.len() + 2;
            names.push(n);
        }
        let more = self.listings.len() - names.len();
        let what = if more > 0 {
            format!("{} and {more} more", names.join(", "))
        } else {
            crate::buff::join(&names)
        };
        Some(format!(
            "/s Selling {what}{}. Tell me list to see prices.",
            self.post_words()
        ))
    }
}

/// The reason the ledger counts a buyer turned away for.
fn reason_of(why: &str) -> Option<&'static str> {
    if why.contains("not pyreals") || why.contains("not trade notes") {
        Some("the wrong coin")
    } else if why.starts_with("I take only") {
        Some("something that is not money")
    } else if why.starts_with("You put in") {
        Some("too much money")
    } else {
        None
    }
}

fn capitalised(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
        .unwrap_or_default()
}

type Shared = Rc<RefCell<State>>;

const NAME: &str = "Shop";

/// The Shop's activities: the sale first, so its row is the feature's.
#[must_use]
pub fn shop<C: From<Command> + 'static>(settings: ShopSettings) -> Vec<Box<dyn Activity<C>>> {
    let clock: Arc<dyn crate::clock::Clock> = Arc::new(crate::clock::SystemClock::new(0));
    shop_with(settings, crate::ai::AiSettings::default(), clock).0
}

/// The Shop with its AI answers on `ai`'s limits, its day read from `clock`, and the handle the
/// client keeps to tell it of the key and read what it spent.
pub fn shop_with<C: From<Command> + 'static>(
    settings: ShopSettings,
    ai: crate::ai::AiSettings,
    clock: Arc<dyn crate::clock::Clock>,
) -> (Vec<Box<dyn Activity<C>>>, ai::ShopAiHandle) {
    let mut state = State::new(settings);
    state.ai = Some(crate::ai::Bridge::new(BotFeature::ShopAi, ai, clock));
    state.update_desk(Duration::ZERO);
    let s: Shared = Rc::new(RefCell::new(state));
    let handle = ai::ShopAiHandle { s: Rc::clone(&s) };
    let v: Vec<Box<dyn Activity<C>>> = vec![
        Box::new(Sales { s: Rc::clone(&s) }),
        Box::new(ai::AiAnswers::new(Rc::clone(&s))),
        Box::new(Tells {
            s: Rc::clone(&s),
            sending: None,
        }),
        Box::new(BackToPost { s: Rc::clone(&s) }),
        Box::new(Advertising { s }),
    ];
    (v, handle)
}

/// The sale under way: its trade actions.
#[derive(Debug)]
pub struct Sales {
    s: Shared,
}

impl Sales {
    fn act<C: From<Command>>(cmd: Command, what: String) -> Step<C> {
        Step::Act(Action::command(
            ActionKind::Trade,
            Some(AutoDomain::Trade),
            C::from(cmd),
            what,
        ))
    }

    fn step<C: From<Command>>(&mut self, view: &View<'_>) -> Step<C> {
        let mut s = self.s.borrow_mut();
        let now = view.now;
        let Some(sale) = s.sale.clone() else {
            return Step::Working;
        };
        let trade = s.trade.clone().unwrap_or_default();
        match sale.phase {
            Phase::Split => {
                let (Some(item), Some(inv)) = (sale.split, s.inventory.clone()) else {
                    drop(s);
                    return Step::Working;
                };
                let before: BTreeSet<u32> = inv.items.keys().copied().collect();
                s.set_phase(Phase::FindSplit { before }, now);
                Self::act(
                    Command::Split {
                        item,
                        count: sale.deal.count,
                    },
                    format!("splitting {} off the stack", sale.deal.goods_words()),
                )
            }
            Phase::Open => {
                let Some(id) = sale.deal.buyer_id else {
                    s.end_sale(
                        Some(
                            "I can't see you. Come and stand next to me and tell me buy again."
                                .into(),
                        ),
                        "The buyer could not be seen to trade with.".into(),
                        now,
                    );
                    return Step::Working;
                };
                if trade.open && trade.partner.is_some() && trade.partner != Some(id) {
                    // Another trade is open: it is closed first.
                    return Self::act(Command::TradeClose, "closing another trade".into());
                }
                s.set_phase(Phase::Opening, now);
                Self::act(
                    Command::TradeOpen(id),
                    format!("opening a trade with {}", sale.deal.buyer),
                )
            }
            Phase::Add => {
                let Some(goods) = sale.deal.goods else {
                    return Step::Working;
                };
                s.set_phase(Phase::Adding, now);
                Self::act(
                    Command::TradeAdd(goods),
                    format!("putting {} in the trade window", sale.deal.goods_words()),
                )
            }
            Phase::Reset => {
                s.set_phase(Phase::Resetting, now);
                Self::act(Command::TradeReset, "starting the trade over".into())
            }
            Phase::Close => Self::act(Command::TradeClose, "closing the trade".into()),
            Phase::Accept => {
                // Checked again at the moment of accepting: both sides as checked, and right.
                let same = sale.checked.as_ref() == Some(&trade.sides());
                match deal::check(&sale.deal, &trade) {
                    Check::Ready if same || sale.checked.is_none() => {
                        if let Some(x) = s.sale.as_mut() {
                            x.checked = Some(trade.sides());
                            x.completed_before = trade.completed;
                        }
                        s.set_phase(Phase::Accepted, now);
                        Self::act(
                            Command::TradeAccept,
                            format!("accepting the trade with {}", sale.deal.buyer),
                        )
                    }
                    Check::Ready => {
                        let why = sale
                            .checked
                            .as_ref()
                            .and_then(|c| deal::changed(c, &trade.sides()))
                            .unwrap_or_else(|| "Your offer changed after I checked it, so the trade has started over.".into());
                        s.restart(why, None, now);
                        Step::Working
                    }
                    Check::Wrong(why) => {
                        let r = reason_of(&why);
                        s.restart(format!("{why} The trade has started over."), r, now);
                        Step::Working
                    }
                    Check::Waiting(_) => {
                        let why = sale
                            .checked
                            .as_ref()
                            .and_then(|c| deal::changed(c, &trade.sides()))
                            .unwrap_or_else(|| "Your offer changed after I checked it, so the trade has started over.".into());
                        s.restart(why, None, now);
                        Step::Working
                    }
                }
            }
            _ => Step::Working,
        }
    }

    fn after(&mut self, answer: &Answer, view: &View<'_>) -> After {
        let mut s = self.s.borrow_mut();
        let now = view.now;
        let phase = s.sale.as_ref().map(|x| x.phase.clone());
        match (answer, phase) {
            (Answer::Done, Some(Phase::Close)) => s.finish_close(now),
            (Answer::Done, _) => {}
            (Answer::Failed(why) | Answer::Refused(why), Some(Phase::Close)) => {
                s.note(format!("The trade could not be closed: {why}"));
                s.finish_close(now);
            }
            (Answer::Failed(why) | Answer::Refused(why), Some(_)) => {
                let why = why.clone();
                s.end_sale(
                    Some("Sorry, the trade did not work. Tell me buy again in a moment.".into()),
                    format!("A trade action failed: {why}"),
                    now,
                );
            }
            (Answer::TimedOut, Some(Phase::Close)) => s.finish_close(now),
            (Answer::TimedOut, Some(_)) => {
                s.end_sale(
                    Some("Sorry, the trade did not work. Tell me buy again in a moment.".into()),
                    "A trade action had no answer.".into(),
                    now,
                );
            }
            (_, None) => {}
        }
        s.update_desk(now);
        After::Done("Done.".into())
    }
}

impl<C: From<Command>> Activity<C> for Sales {
    fn id(&self) -> &str {
        "shop"
    }

    fn name(&self) -> &str {
        NAME
    }

    fn priority(&self) -> Priority {
        Priority::Combat
    }

    fn feature(&self) -> Option<BotFeature> {
        Some(BotFeature::Shop)
    }

    fn signals(&self) -> &[Signal] {
        &[]
    }

    fn attended_by_clicks(&self) -> bool {
        self.s.borrow().s.confirm_each_sale
    }

    fn observe(&mut self, view: &View<'_>) {
        let mut s = self.s.borrow_mut();
        s.look(view);
        for t in &view.world.tells {
            s.heard(t, view.now);
        }
        if !view.world.tells.is_empty() {
            s.update_desk(view.now);
        }
    }

    fn want(&mut self, view: &View<'_>) -> Option<Want> {
        let mut s = self.s.borrow_mut();
        s.look(view);
        if s.trade_at.is_some_and(|t| view.now < t + TRADE_GAP) {
            return None;
        }
        let sale = s.sale.as_ref()?;
        let what = match sale.phase {
            Phase::Split => "Splitting the goods off their stack.",
            Phase::Open => "Opening the trade.",
            Phase::Add => "Putting the goods in the trade window.",
            Phase::Accept => "Accepting the trade.",
            Phase::Reset => "Starting the trade over.",
            Phase::Close => "Closing the trade.",
            _ => return None,
        };
        Some(Want::because(what))
    }

    fn next(&mut self, view: &View<'_>, _: &mut Budget<'_>) -> Step<C> {
        let step = self.step(view);
        if matches!(step, Step::Act(_)) {
            self.s.borrow_mut().trade_at = Some(view.now);
        }
        step
    }

    fn answered(&mut self, answer: &Answer, view: &View<'_>) -> After {
        self.after(answer, view)
    }

    fn reset(&mut self) {
        // Stopped: the sale and the line are dropped; nothing more goes out until it is on again.
        let mut s = self.s.borrow_mut();
        if let Some(sale) = s.sale.take() {
            s.notes.push(format!(
                "The sale to {} was dropped when the shop stopped.",
                sale.deal.buyer
            ));
        }
        s.waiting.clear();
        s.outbox.clear();
    }

    fn take_notes(&mut self) -> Vec<String> {
        std::mem::take(&mut self.s.borrow_mut().notes)
    }

    fn report(&self) -> Report {
        let s = self.s.borrow();
        let settings = if s.s.confirm_each_sale {
            "Each sale waits for your Accept."
        } else {
            "Sales are accepted once both sides are checked."
        };
        Report {
            settings: Some(settings.to_owned()),
            doing: Some(s.desk.headline.clone()),
            warning: s.desk.trade.as_ref().is_some_and(|t| t.awaiting_click),
            notes: s.shown.iter().rev().take(3).rev().cloned().collect(),
            page: Some(Page::Shop(Box::new(s.desk.clone()))),
            ..Report::default()
        }
    }

    fn set_option(&mut self, key: &str, value: &str) -> Result<(), String> {
        let mut s = self.s.borrow_mut();
        let yes = || match value.trim() {
            "yes" | "on" | "true" => Ok(true),
            "no" | "off" | "false" => Ok(false),
            _ => Err(format!("{key} takes yes or no.")),
        };
        match key {
            "post" => match value.trim() {
                "clear" => s.post = None,
                v if v == "here" || v.starts_with("here|") => {
                    let here = s.here.ok_or("The character's place isn't known yet.")?;
                    let label = v
                        .strip_prefix("here|")
                        .map(str::trim)
                        .filter(|l| !l.is_empty())
                        .map(str::to_owned);
                    let line = match &label {
                        Some(l) => format!("Its post is set at {l}."),
                        None => "Its post is set where the character stands.".to_owned(),
                    };
                    s.post = Some(Post { place: here, label });
                    s.post_hold = None;
                    s.note_post(line);
                }
                v => {
                    let post = Post::read(v).ok_or("A post is a cell and a point.")?;
                    s.post = Some(post);
                    s.post_hold = None;
                }
            },
            "confirm_each_sale" => s.s.confirm_each_sale = yes()?,
            "advertise_minutes" => {
                let n = value
                    .trim()
                    .parse::<u32>()
                    .map_err(|_| format!("{key} takes a whole number."))?;
                s.s.advertise_minutes = n.clamp(5, 24 * 60);
            }
            "sale" => match value.trim() {
                "accept" => {
                    let ok = s.sale.as_ref().is_some_and(|x| x.phase == Phase::Confirm);
                    if !ok {
                        return Err("No sale is waiting for your Accept.".into());
                    }
                    if let Some(x) = s.sale.as_mut() {
                        x.owner_ok = true;
                    }
                }
                "decline" => {
                    if s.sale.is_none() {
                        return Err("No sale is under way.".into());
                    }
                    let now = s.looked_at.unwrap_or_default();
                    s.end_sale(
                        Some("The seller declined this sale. Sorry.".into()),
                        "You declined the sale.".into(),
                        now,
                    );
                }
                _ => return Err("sale takes accept or decline.".into()),
            },
            "price" => {
                // `<item id in hex> <amount> <pyreals|notes>` (an amount of 0 takes its price
                // away), `<item id> add` (in the stock with no price yet) or `<item id> off`.
                let mut f = value.split_whitespace();
                let id = f
                    .next()
                    .and_then(|v| u32::from_str_radix(v, 16).ok())
                    .ok_or("A price names an item.")?;
                let inv = s.inventory.clone().ok_or("The pack isn't read yet.")?;
                let t = inv.items.get(&id).ok_or("That item isn't carried.")?;
                let k = PriceKey::of(t);
                match (f.next(), f.next()) {
                    (Some("off"), None) => {
                        s.s.prices.rows.remove(&k);
                        s.s.prices.unpriced.remove(&k);
                    }
                    (Some("add"), None) => {
                        if let Some(why) = stock::unlistable(t) {
                            return Err(why.to_owned());
                        }
                        if !s.s.prices.rows.contains_key(&k) {
                            s.s.prices.unpriced.insert(k);
                        }
                    }
                    (Some("0"), _) => {
                        s.s.prices.rows.remove(&k);
                        s.s.prices.unpriced.insert(k);
                    }
                    (Some(a), c) => {
                        if let Some(why) = stock::unlistable(t) {
                            return Err(why.to_owned());
                        }
                        let amount = a
                            .replace(',', "")
                            .parse::<u64>()
                            .ok()
                            .filter(|n| *n > 0 && *n <= 1_000_000_000)
                            .ok_or("A price is a whole number of pyreals.")?;
                        let coin = match c {
                            None => stock::Coin::Pyreals,
                            Some(c) => {
                                stock::Coin::parse(c).ok_or("A price is in pyreals or notes.")?
                            }
                        };
                        s.s.prices.unpriced.remove(&k);
                        s.s.prices.rows.insert(k, Price { amount, coin });
                    }
                    _ => return Err("A price is an amount, or off.".into()),
                }
                let inv = Arc::clone(&inv);
                s.listings = stock::listings(&inv, &s.s.prices);
            }
            "prices" => {
                s.s.prices = Prices::read(value);
                if let Some(inv) = s.inventory.clone() {
                    s.listings = stock::listings(&inv, &s.s.prices);
                }
            }
            "ledger" => {
                let kept = Ledger::read(value);
                s.ledger.sales = kept.sales;
            }
            _ => return Err(format!("The Shop has no setting {key}.")),
        }
        let now = s.looked_at.unwrap_or_default();
        s.update_desk(now);
        Ok(())
    }
}

/// The Shop's tells, one line at a time within the limiter and the chat limits.
#[derive(Debug)]
pub struct Tells {
    s: Shared,
    sending: Option<Out>,
}

impl<C: From<Command>> Activity<C> for Tells {
    fn id(&self) -> &str {
        "shop-tells"
    }

    fn name(&self) -> &str {
        NAME
    }

    fn priority(&self) -> Priority {
        Priority::Vitals
    }

    fn feature(&self) -> Option<BotFeature> {
        Some(BotFeature::Shop)
    }

    fn want(&mut self, view: &View<'_>) -> Option<Want> {
        let mut s = self.s.borrow_mut();
        s.look(view);
        let to = s.outbox.front()?.to.clone();
        if !s.may_send(view.now) {
            return None;
        }
        Some(Want::because(format!("A reply to {to} waits.")))
    }

    fn next(&mut self, view: &View<'_>, _: &mut Budget<'_>) -> Step<C> {
        let mut s = self.s.borrow_mut();
        if !s.may_send(view.now) {
            return Step::Working;
        }
        let Some(out) = s.outbox.pop_front() else {
            return Step::Working;
        };
        s.sending(view.now);
        let line = tell_line(&out.to, &out.text);
        let what = format!("telling {}", out.to);
        self.sending = Some(out);
        Step::Act(Action {
            kind: ActionKind::Chat,
            domain: Some(AutoDomain::Social),
            body: Body::Line(line),
            timeout: ActionKind::Chat.default_timeout(),
            what,
            routine: false,
            yields: false,
        })
    }

    fn answered(&mut self, answer: &Answer, _: &View<'_>) -> After {
        let sent = self.sending.take();
        match (answer, sent) {
            (Answer::Failed(why), Some(out)) if why.contains(CHAT_LIMIT) => {
                self.s.borrow_mut().outbox.push_front(out);
            }
            (Answer::Failed(why) | Answer::Refused(why), Some(out)) => {
                self.s
                    .borrow_mut()
                    .notes
                    .push(format!("A tell to {} did not go: {why}", out.to));
            }
            _ => {}
        }
        After::More
    }

    fn reset(&mut self) {
        self.sending = None;
        self.s.borrow_mut().outbox.clear();
    }
}

/// Walking back to the post between sales.
#[derive(Debug)]
pub struct BackToPost {
    s: Shared,
}

impl<C: From<Command>> Activity<C> for BackToPost {
    fn id(&self) -> &str {
        "shop-post"
    }

    fn name(&self) -> &str {
        NAME
    }

    fn priority(&self) -> Priority {
        Priority::Travel
    }

    fn feature(&self) -> Option<BotFeature> {
        Some(BotFeature::Shop)
    }

    fn signals(&self) -> &[Signal] {
        &[Signal::Moved]
    }

    fn want(&mut self, view: &View<'_>) -> Option<Want> {
        let mut s = self.s.borrow_mut();
        s.look(view);
        if !s.walk_back_due(view.now) {
            return None;
        }
        let d = s.post_distance()?;
        Some(Want::because(format!(
            "Its post is {} metres away.",
            d.round()
        )))
    }

    fn next(&mut self, _: &View<'_>, _: &mut Budget<'_>) -> Step<C> {
        let s = self.s.borrow();
        let (Some(post), Some(d)) = (s.post.clone(), s.post_distance()) else {
            return Step::Working;
        };
        let secs = (d / 2.0 + 10.0).clamp(10.0, 240.0);
        Step::Act(
            Action::command(
                ActionKind::Move,
                Some(AutoDomain::Nav),
                C::from(Command::MoveTo {
                    object: None,
                    place: post.place,
                    range: 1.0,
                }),
                "walking back to its post".to_owned(),
            )
            .with_timeout(Duration::from_secs_f32(secs)),
        )
    }

    fn answered(&mut self, answer: &Answer, view: &View<'_>) -> After {
        let mut s = self.s.borrow_mut();
        match answer {
            Answer::Done => s.post_hold = None,
            Answer::Refused(_) => s.post_hold = Some(view.now + crate::player_yield()),
            Answer::Failed(why) => {
                let wait = if why.contains("interrupted") || why.contains("player_moving") {
                    crate::player_yield()
                } else {
                    s.note(format!(
                        "It could not walk back to its post ({why}). It sells where it stands and tries again in a minute."
                    ));
                    Duration::from_secs(60)
                };
                s.post_hold = Some(view.now + wait);
            }
            Answer::TimedOut => s.post_hold = Some(view.now + Duration::from_secs(60)),
        }
        After::More
    }
}

/// Advertising in local chat: what the shop sells, never more often than every five minutes or
/// the world's own limit, and only while the Shop is on.
#[derive(Debug)]
pub struct Advertising {
    s: Shared,
}

impl<C: From<Command>> Activity<C> for Advertising {
    fn id(&self) -> &str {
        "shop-advertise"
    }

    fn name(&self) -> &str {
        "Advertising for the Shop"
    }

    fn priority(&self) -> Priority {
        Priority::Errands
    }

    fn feature(&self) -> Option<BotFeature> {
        Some(BotFeature::ShopAdvertise)
    }

    fn set_live(&mut self, live: bool) {
        self.s.borrow_mut().advert_live = live;
    }

    fn want(&mut self, view: &View<'_>) -> Option<Want> {
        let mut s = self.s.borrow_mut();
        // The Shop's own look this tick says it is on.
        if s.on_at
            .is_none_or(|t| view.now.saturating_sub(t) > Duration::from_secs(1))
        {
            s.next_advert = None;
            return None;
        }
        let every = s.advertise_every();
        let due = *s.next_advert.get_or_insert(view.now + every);
        if view.now < due || s.advert().is_none() {
            return None;
        }
        Some(Want::because("It is time to say what the shop sells."))
    }

    fn next(&mut self, view: &View<'_>, _: &mut Budget<'_>) -> Step<C> {
        let mut s = self.s.borrow_mut();
        let Some(line) = s.advert() else {
            return Step::Working;
        };
        let every = s.advertise_every();
        s.next_advert = Some(view.now + every);
        if !s.may_send(view.now) {
            return Step::Working;
        }
        s.sending(view.now);
        Step::Act(Action::say(line, "saying what the shop sells"))
    }

    fn answered(&mut self, answer: &Answer, _: &View<'_>) -> After {
        if let Answer::Failed(why) | Answer::Refused(why) = answer {
            self.s
                .borrow_mut()
                .notes
                .push(format!("The advert did not go: {why}"));
            return After::Done(String::new());
        }
        After::Done("Advertised.".into())
    }

    fn reset(&mut self) {
        self.s.borrow_mut().next_advert = None;
    }
}
