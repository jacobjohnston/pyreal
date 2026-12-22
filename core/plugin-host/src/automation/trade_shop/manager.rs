//! The Trade Shop's sale flow (RynthAi's `TradeShopManager`). Buyers tell `!list`, `!price` and
//! `!buy`; after `!buy` the buyer opens a trade (the shop never opens one, as on ACE the opener
//! walks to the other player), the shop puts the item in the window, checks the buyer's payment
//! by class, and the sale is accepted.
//!
//! As RynthAi has it: payment counts by class alone; the trade is checked again at the moment of
//! accepting, both sides read and the trade unchanged across the reads; after an accept, a change
//! that no longer passes withdraws it; a trade nobody asked to `!buy` in is greeted and never
//! accepted; Confirm Each Sale stops before the accept and asks the player; a text listing is
//! never accepted by the shop; tells are limited and the queues capped; the shop pauses where
//! [`Game::pause_reason`] says; and each sale goes to the log, the sales file and chat.

use std::collections::VecDeque;

use super::limiter::{self, Limiter, Verdict};
use super::messages::{self, clip, HELP};
use super::money::{n, Item, Tally};
use super::parse::{self, safe_name, Verb};
use super::settings::{clamp_advertise_secs, Listing, Mode, ShopSettings};

pub const OPEN_TRADE_WAIT_MS: u64 = 30_000;
pub const SHOW_ITEM_WAIT_MS: u64 = 10_000;
pub const PAYMENT_WAIT_MS: u64 = 120_000;
pub const CONFIRM_WAIT_MS: u64 = 180_000;
pub const ACCEPTED_WAIT_MS: u64 = 60_000;
pub const TELL_GAP_MS: u64 = 1_200;
pub const MANUAL_ADVERTISE_GAP_MS: u64 = 60_000;
pub const MAX_REACCEPTS: u32 = 3;
pub const ACCEPT_ECHO_WAIT_MS: u64 = 1_500;
pub const RECENT_SALES_KEPT: usize = 20;

/// The trade window as the shop reads it. `generation` moves with each trade opened and
/// `sequence` with each change to either side or an accept.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Trade {
    pub open: bool,
    pub you_accepted: bool,
    pub partner_accepted: bool,
    pub generation: u32,
    pub sequence: u32,
    pub partner: u32,
    pub completed: u32,
}

/// What the shop needs of the game.
pub trait Game {
    fn now_ms(&self) -> u64;
    fn trade(&self) -> Option<Trade>;
    /// The items on one side of the trade window; `partner` for the buyer's.
    fn trade_items(&self, partner: bool) -> Vec<u32>;
    fn trade_add(&mut self, id: u32) -> bool;
    fn trade_accept(&mut self) -> bool;
    /// Withdraw the shop's accept.
    fn trade_decline(&mut self);
    /// Clear both sides.
    fn trade_reset(&mut self);
    fn trade_close(&mut self);
    fn read_item(&self, id: u32) -> Option<Item>;
    fn pack_items(&self) -> Vec<Item>;
    /// A player in view with exactly this name; 0 for none.
    fn find_player(&self, name: &str) -> u32;
    fn name_of(&self, id: u32) -> String;
    fn tell(&mut self, to: &str, text: &str);
    /// A line on a chat channel: `prefix` is its command, empty to say it locally.
    fn say(&mut self, prefix: &str, text: &str);
    /// A line in the player's chat alone.
    fn chat(&mut self, line: String);
    fn log(&mut self, line: String);
    fn record_sale(&mut self, line: &str);
    /// Why the shop must not trade now, or empty.
    fn pause_reason(&self) -> String;
    /// "HH:MM" now.
    fn time_of_day(&self) -> String;
}

/// The sale waiting for the player's Accept Sale.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prompt {
    pub buyer: String,
    pub item: String,
    pub price: u64,
    /// The ways to pay it.
    pub price_words: String,
    pub paid: String,
    pub mode: Mode,
}

/// What the accept-time check found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckKind {
    Ok,
    Pending,
    Short,
    Invalid,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checked {
    pub kind: CheckKind,
    pub reason: String,
    pub tally: Option<Tally>,
}

impl Checked {
    fn new(kind: CheckKind, reason: impl Into<String>, tally: Option<Tally>) -> Self {
        Self {
            kind,
            reason: reason.into(),
            tally,
        }
    }
}

/// What the player asks of the shop, carried out at the next tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    Accept,
    Decline,
    Advertise,
    Enable(bool),
    Confirm(bool),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Idle,
    OpenTrade,
    ShowItem,
    WaitPayment,
    AwaitConfirm,
    Accepted,
}

#[derive(Debug, Clone)]
struct Line {
    to: String,
    text: String,
    sale: bool,
}

/// The shop.
#[derive(Debug)]
pub struct Shop {
    limiter: Limiter,
    inbound: VecDeque<(String, String, u64)>,
    requests: VecDeque<Request>,
    out: VecDeque<Line>,
    next_tell_at: u64,
    next_advert_at: Option<u64>,
    last_manual_advert: Option<u64>,
    baselined: bool,
    was_open: bool,
    generation: u32,
    completed: u32,
    greeted: u32,
    phase: Phase,
    listing: Option<Listing>,
    mode: Mode,
    stock: u32,
    buyer: String,
    buyer_id: u32,
    session_generation: u32,
    deadline: u64,
    checked_sequence: u32,
    reaccepts: u32,
    accept_sent_at: Option<u64>,
    decline_sent_at: Option<u64>,
    last_ok: Option<Tally>,
    payment_seen_told: bool,
    prompt: Option<Prompt>,
    status: String,
    sales: Vec<String>,
    /// Why the world refuses the adverts, if it does.
    pub adverts_refused: Option<String>,
    /// The world's least time between adverts, in seconds.
    pub advert_floor_secs: u32,
}

impl Default for Shop {
    fn default() -> Self {
        Self {
            limiter: Limiter::default(),
            inbound: VecDeque::new(),
            requests: VecDeque::new(),
            out: VecDeque::new(),
            next_tell_at: 0,
            next_advert_at: None,
            last_manual_advert: None,
            baselined: false,
            was_open: false,
            generation: 0,
            completed: 0,
            greeted: 0,
            phase: Phase::Idle,
            listing: None,
            mode: Mode::Stock,
            stock: 0,
            buyer: String::new(),
            buyer_id: 0,
            session_generation: 0,
            deadline: 0,
            checked_sequence: 0,
            reaccepts: 0,
            accept_sent_at: None,
            decline_sent_at: None,
            last_ok: None,
            payment_seen_told: false,
            prompt: None,
            status: "Off".to_owned(),
            sales: Vec::new(),
            adverts_refused: None,
            advert_floor_secs: 0,
        }
    }
}

fn names_equal(a: &str, b: &str) -> bool {
    !a.trim().is_empty() && a.trim().eq_ignore_ascii_case(b.trim())
}

fn waited(at: Option<u64>, now: u64, wait: u64) -> bool {
    at.is_none_or(|t| now.saturating_sub(t) >= wait)
}

fn mode_words(m: Mode) -> &'static str {
    match m {
        Mode::Stock => "items from this character's packs",
        Mode::Text => "text listings",
    }
}

/// The stock item is still the listed one: the same class (when known), name, and stack size
/// (for a stack), and not worn.
#[must_use]
pub fn stock_matches(l: &Listing, it: Option<&Item>) -> bool {
    let Some(it) = it.filter(|i| i.class != 0 && !i.equipped) else {
        return false;
    };
    (l.class == 0 || it.class == l.class)
        && it.name.trim().eq_ignore_ascii_case(l.name.trim())
        && (l.stack == 0 || it.stack == l.stack)
}

impl Shop {
    /// One line for the window and `/ra tradeshop status`.
    #[must_use]
    pub fn status(&self) -> &str {
        &self.status
    }

    #[must_use]
    pub const fn prompt(&self) -> Option<&Prompt> {
        self.prompt.as_ref()
    }

    /// The last sales, newest last.
    #[must_use]
    pub fn recent_sales(&self) -> &[String] {
        &self.sales
    }

    /// The tells waiting to be read, for tests.
    #[must_use]
    #[cfg(test)]
    pub fn queued_in(&self) -> usize {
        self.inbound.len()
    }

    /// A chat line: a tell to the character that is a shop command is queued, while the shop is
    /// on and the queue has room.
    pub fn on_tell(&mut self, line: &str, now: u64, enabled: bool) {
        if !enabled {
            return;
        }
        let Some((from, body)) = parse::tell(line) else {
            return;
        };
        if parse::command(&body).is_none() || self.inbound.len() >= limiter::MAX_IN_QUEUE {
            return;
        }
        self.inbound.push_back((from, body, now));
    }

    pub fn request(&mut self, r: Request) {
        self.requests.push_back(r);
    }

    pub fn tick(&mut self, g: &mut dyn Game, cfg: &mut ShopSettings) {
        while let Some(r) = self.requests.pop_front() {
            match r {
                Request::Accept => self.accept_from_player(g, cfg),
                Request::Decline => self.decline_from_player(g),
                Request::Advertise => self.advertise(g, cfg, true),
                Request::Enable(on) => Self::apply_enabled(g, cfg, on),
                Request::Confirm(on) => Self::apply_confirm(g, cfg, on),
            }
        }
        let now = g.now_ms();
        if !cfg.enabled {
            if self.phase != Phase::Idle {
                self.abort(g, "the shop was disabled", true);
            }
            self.inbound.clear();
            self.drop_price_lines();
            self.drain_out(g, now);
            self.next_advert_at = None;
            "Off".clone_into(&mut self.status);
            return;
        }
        let pause = g.pause_reason();
        if !pause.is_empty() {
            if self.phase != Phase::Idle {
                self.abort(g, &format!("paused: {pause}"), true);
            }
            self.inbound.clear();
            self.drop_price_lines();
            self.next_advert_at = None;
            self.drain_out(g, now);
            self.status = format!("Paused: {pause}");
            return;
        }
        self.drain_out(g, now);
        self.tick_advertise(g, cfg, now);
        self.handle_tells(g, cfg, now);
        self.poll_trade(g, now);
        self.tick_phase(g, cfg, now);
        if self.phase == Phase::Idle {
            self.status = format!(
                "Enabled. Selling {}. Waiting for buyers.",
                mode_words(cfg.mode)
            );
        }
    }

    fn drop_price_lines(&mut self) {
        self.out.retain(|l| l.sale);
    }

    fn handle_tells(&mut self, g: &mut dyn Game, cfg: &ShopSettings, now: u64) {
        for _ in 0..limiter::MAX_IN_QUEUE {
            let Some((from, body, at)) = self.inbound.pop_front() else {
                break;
            };
            self.handle_tell(g, cfg, &from, &body, at, now);
        }
    }

    fn handle_tell(
        &mut self,
        g: &mut dyn Game,
        cfg: &ShopSettings,
        from: &str,
        body: &str,
        at: u64,
        now: u64,
    ) {
        match self.limiter.incoming(from, at) {
            Verdict::TooFast | Verdict::Ignored => return,
            Verdict::NowIgnored => {
                g.log(format!(
                    "Trade Shop: {from} exceeded the tell limit. Further tells will be ignored for {} seconds.",
                    limiter::SPAM_IGNORE_MS / 1000
                ));
                self.queue(
                    from,
                    &format!(
                        "Message limit exceeded. The shop will ignore further messages for {} minutes.",
                        limiter::SPAM_IGNORE_MS / 60_000
                    ),
                    true,
                );
                return;
            }
            Verdict::Accept => {}
        }
        let Some((verb, arg)) = parse::command(body) else {
            return;
        };
        let for_sale = cfg.for_sale();
        match verb {
            Verb::Help => self.queue(from, HELP, false),
            Verb::Rates => self.queue(from, &messages::rates_line(&cfg.rates), false),
            Verb::List => {
                for chunk in messages::price_sheet(&for_sale, &cfg.rates, true) {
                    self.queue(from, &chunk, false);
                }
            }
            Verb::Price => {
                let line = messages::resolve(&for_sale, &arg).map_or_else(
                    || "Item not found. Send !list by tell to view prices.".to_owned(),
                    |l| format!("{}: {}", l.label(), cfg.rates.alternatives(l.price)),
                );
                self.queue(from, &line, false);
            }
            Verb::Buy => self.begin_buy(g, cfg, from, &arg, &for_sale, now),
        }
    }

    fn queue(&mut self, to: &str, text: &str, sale: bool) {
        let line = clip(text);
        if !safe_name(to) || line.is_empty() {
            return;
        }
        if self.out.len() >= limiter::MAX_OUT_QUEUE {
            if !sale {
                return;
            }
            // A sale's line goes ahead of a price sheet's.
            let Some(at) = self.out.iter().rposition(|l| !l.sale) else {
                return;
            };
            self.out.remove(at);
        }
        let l = Line {
            to: to.to_owned(),
            text: line,
            sale,
        };
        if sale {
            let at = self
                .out
                .iter()
                .position(|l| !l.sale)
                .unwrap_or(self.out.len());
            self.out.insert(at, l);
        } else {
            self.out.push_back(l);
        }
    }

    fn drain_out(&mut self, g: &mut dyn Game, now: u64) {
        if self.out.is_empty() || now < self.next_tell_at {
            return;
        }
        while let Some(next) = self.out.front().cloned() {
            if !self.limiter.take_out(&next.to, now, next.sale) {
                if self.limiter.sent_last_minute(now) >= limiter::MAX_OUT_PER_MINUTE {
                    return;
                }
                // That buyer had their share this minute.
                self.out.pop_front();
                g.log(format!(
                    "Trade Shop: A reply to {} was skipped because the recipient reached the per-minute tell limit.",
                    next.to
                ));
                continue;
            }
            self.out.pop_front();
            g.tell(&next.to, &next.text);
            self.next_tell_at = now + TELL_GAP_MS;
            return;
        }
    }

    fn tick_advertise(&mut self, g: &mut dyn Game, cfg: &ShopSettings, now: u64) {
        if !cfg.advertise || self.adverts_refused.is_some() {
            self.next_advert_at = None;
            return;
        }
        let every =
            u64::from(clamp_advertise_secs(cfg.advertise_secs).max(self.advert_floor_secs)) * 1000;
        match self.next_advert_at {
            None => self.next_advert_at = Some(now + every),
            Some(t) if now >= t => {
                self.next_advert_at = Some(now + every);
                self.advertise(g, cfg, false);
            }
            Some(_) => {}
        }
    }

    fn advertise(&mut self, g: &mut dyn Game, cfg: &ShopSettings, manual: bool) {
        let now = g.now_ms();
        if manual {
            if !cfg.enabled {
                g.chat("Trade Shop: Enable the shop before advertising.".into());
                return;
            }
            if !waited(self.last_manual_advert, now, MANUAL_ADVERTISE_GAP_MS) {
                g.chat("Trade Shop: Wait at least one minute between advertisements.".into());
                return;
            }
            if let Some(why) = &self.adverts_refused {
                g.chat(format!("Trade Shop: {why}"));
                return;
            }
            self.last_manual_advert = Some(now);
        }
        let for_sale = cfg.for_sale();
        if for_sale.is_empty() {
            if manual {
                g.chat(
                    "Trade Shop: No advertisement was sent because no items are listed for sale."
                        .into(),
                );
            }
            return;
        }
        let line = messages::advert_line(cfg, &for_sale);
        g.say(cfg.channel.prefix(), &line);
        g.log(format!(
            "Trade Shop advertised on {}: {line}",
            cfg.channel.name()
        ));
        if manual {
            g.chat(format!(
                "Trade Shop: Advertisement sent to {}.",
                cfg.channel.name()
            ));
        }
    }

    fn apply_enabled(g: &mut dyn Game, cfg: &mut ShopSettings, on: bool) {
        if cfg.enabled == on {
            g.chat(format!(
                "Trade Shop is already {}.",
                if on { "on" } else { "off" }
            ));
            return;
        }
        cfg.enabled = on;
        if !on {
            g.chat("Trade Shop is disabled. Replies, trades and advertising have stopped.".into());
            return;
        }
        let count = cfg.for_sale().len();
        g.chat(format!(
            "Trade Shop is enabled. Selling {}. Available: {count} {}.",
            mode_words(cfg.mode),
            if count == 1 { "item" } else { "items" }
        ));
        g.chat(format!(
            "Buyers can send !list, !price and !buy by tell. After !buy, the buyer opens a trade{}. The shop verifies payment by item type and recognizes only pyreals, trade notes and single-use Legendary Keys.",
            if cfg.mode == Mode::Stock { " and the shop adds the item to the trade window" } else { "" }
        ));
        g.chat(match (cfg.mode, cfg.confirm_each_sale) {
            (Mode::Text, _) => "For text listings, select Accept Sale and deliver the item manually after the trade.".to_owned(),
            (_, true) => "Confirm Each Sale is enabled. Select Accept Sale or Decline for each sale.".to_owned(),
            (_, false) => "Confirm Each Sale is disabled. The shop automatically accepts sales from your packs after verifying payment.".to_owned(),
        });
        g.chat(format!(
            "The shop accepts trades only after a !buy request. It pauses outside peace mode, while automation is running or when AutoTrade is enabled. {}",
            if cfg.advertise {
                format!(
                    "Advertisements appear on {} every {} minutes.",
                    cfg.channel.name(),
                    clamp_advertise_secs(cfg.advertise_secs) / 60
                )
            } else {
                "Advertising is off.".to_owned()
            }
        ));
    }

    fn apply_confirm(g: &mut dyn Game, cfg: &mut ShopSettings, on: bool) {
        let was = cfg.confirm_each_sale;
        cfg.confirm_each_sale = on;
        g.chat(match (on, was) {
            (true, _) => "Trade Shop: Confirm Each Sale is enabled. Each sale requires your approval.".to_owned(),
            (false, true) => "Trade Shop: Confirm Each Sale is disabled. Sales from your packs are now accepted automatically after payment verification.".to_owned(),
            (false, false) => "Trade Shop: Confirm Each Sale is already off.".to_owned(),
        });
    }

    fn begin_buy(
        &mut self,
        g: &mut dyn Game,
        cfg: &ShopSettings,
        buyer: &str,
        arg: &str,
        for_sale: &[Listing],
        now: u64,
    ) {
        if for_sale.is_empty() {
            self.queue(buyer, "No items are currently for sale.", true);
            return;
        }
        let Some(listing) = messages::resolve(for_sale, arg).cloned() else {
            self.queue(
                buyer,
                "Item not found. Send !list by tell, then !buy #<slot>.",
                true,
            );
            return;
        };
        if self.phase != Phase::Idle && !names_equal(&self.buyer, buyer) {
            self.queue(
                buyer,
                "The shop is busy with another buyer. Try again in a minute.",
                true,
            );
            return;
        }
        if self.phase == Phase::Accepted {
            self.queue(
                buyer,
                "The shop has already accepted this trade. Accept or cancel it before starting another.",
                true,
            );
            return;
        }
        let mut stock = 0;
        if cfg.mode == Mode::Stock {
            stock = Self::resolve_stock(g, &listing);
            if stock == 0 {
                self.queue(buyer, &format!("Out of stock: {}.", listing.label()), true);
                return;
            }
        }
        let st = g.trade().unwrap_or_default();
        if st.open && !self.is_buyer(g, st.partner, buyer, 0) {
            self.queue(
                buyer,
                "Another trade is in progress. Try again in one minute.",
                true,
            );
            return;
        }
        let restart = self.phase != Phase::Idle;
        self.clear_session();
        let price = cfg.rates.alternatives(listing.price);
        self.mode = cfg.mode;
        self.stock = stock;
        buyer.clone_into(&mut self.buyer);
        self.buyer_id = g.find_player(buyer);
        g.log(format!(
            "Trade Shop: {buyer} requested {} ({price}){}.",
            listing.label(),
            if restart { " (updated selection)" } else { "" }
        ));
        let line = match self.mode {
            Mode::Stock => format!(
                "{}: {price}. Open a trade with the seller. Add payment once the item appears in the trade window.",
                listing.label()
            ),
            Mode::Text => format!(
                "{}: {price}. Open a trade with the seller and add payment. The seller must approve the sale manually.",
                listing.label()
            ),
        };
        self.listing = Some(listing);
        self.queue(buyer, &line, true);
        if st.open {
            self.start_session(g, st, now);
            return;
        }
        self.phase = Phase::OpenTrade;
        self.deadline = now + OPEN_TRADE_WAIT_MS;
        self.status = format!("Waiting for {buyer} to open a trade");
    }

    fn start_session(&mut self, g: &mut dyn Game, st: Trade, now: u64) {
        self.session_generation = st.generation;
        if self.buyer_id == 0 {
            self.buyer_id = st.partner;
        }
        let label = self
            .listing
            .as_ref()
            .map(Listing::label)
            .unwrap_or_default();
        if self.mode == Mode::Stock {
            // The shop's side must be the item alone: cleared, then the item put in.
            g.trade_reset();
            if !g.trade_add(self.stock) {
                self.abort(
                    g,
                    &format!("{label} could not be added to the trade window"),
                    true,
                );
                return;
            }
            self.phase = Phase::ShowItem;
            self.deadline = now + SHOW_ITEM_WAIT_MS;
            self.status = format!("Adding {label} to the trade window for {}", self.buyer);
            return;
        }
        self.phase = Phase::WaitPayment;
        self.deadline = now + PAYMENT_WAIT_MS;
        self.status = format!("Waiting for {}'s payment for a text listing", self.buyer);
    }

    fn poll_trade(&mut self, g: &mut dyn Game, now: u64) {
        let Some(st) = g.trade() else {
            return;
        };
        if !self.baselined {
            self.baselined = true;
            self.generation = st.generation;
            self.completed = st.completed;
            self.was_open = st.open;
            // A trade open at the start isn't greeted.
            self.greeted = st.generation;
            return;
        }
        if st.completed != self.completed {
            self.completed = st.completed;
            self.on_trade_completed(g);
        }
        let new_trade = st.open && (!self.was_open || st.generation != self.generation);
        let ended = self.was_open && (!st.open || st.generation != self.generation);
        self.generation = st.generation;
        self.was_open = st.open;
        if ended && !matches!(self.phase, Phase::Idle | Phase::OpenTrade) {
            g.log(format!(
                "Trade Shop: The trade with {} closed before the sale was completed.",
                self.buyer
            ));
            self.clear_session();
        }
        if new_trade {
            self.on_trade_opened(g, st, now);
        }
    }

    fn on_trade_opened(&mut self, g: &mut dyn Game, st: Trade, now: u64) {
        let partner = g.name_of(st.partner);
        if self.phase == Phase::OpenTrade {
            let buyer = self.buyer.clone();
            if self.is_buyer(g, st.partner, &buyer, self.buyer_id) {
                self.start_session(g, st, now);
                return;
            }
        }
        // A trade nobody asked to !buy in: greeted once, never accepted.
        if self.greeted == st.generation {
            return;
        }
        self.greeted = st.generation;
        g.log(format!(
            "Trade Shop: {partner} opened a trade without a !buy request. Instructions were sent and the trade was left unaccepted."
        ));
        self.queue(
            &partner,
            "Send !list by tell to view prices, then !buy #<slot> to request an item. The shop requires a !buy request before accepting a trade.",
            false,
        );
    }

    fn tick_phase(&mut self, g: &mut dyn Game, cfg: &ShopSettings, now: u64) {
        if self.phase == Phase::Idle {
            return;
        }
        if now > self.deadline {
            let why = match self.phase {
                Phase::OpenTrade => "the trade was not opened in time",
                Phase::ShowItem => "the item did not appear in the trade window",
                Phase::WaitPayment => "payment was not received in time",
                Phase::AwaitConfirm => "the sale was not confirmed in time",
                _ => "the buyer did not accept in time",
            };
            self.abort(g, why, true);
            return;
        }
        if self.phase == Phase::OpenTrade {
            return;
        }
        let Some(st) = g
            .trade()
            .filter(|t| t.open && t.generation == self.session_generation)
        else {
            self.clear_session();
            return;
        };
        // Both sides accepted: the server is handing the items over, and they leave the packs
        // before it says the trade is done.
        if st.you_accepted && st.partner_accepted {
            return;
        }
        // Accepted on the shop's side while it hadn't accepted (the game's own button, or an
        // accept from before a change): it stands only if the trade passes the check.
        if st.you_accepted
            && matches!(
                self.phase,
                Phase::ShowItem | Phase::WaitPayment | Phase::AwaitConfirm
            )
            && waited(self.decline_sent_at, now, ACCEPT_ECHO_WAIT_MS)
        {
            let r = self.check(g, st, cfg);
            if r.kind == CheckKind::Ok {
                self.prompt = None;
                g.log(format!(
                    "Trade Shop: Manually accepted after payment verification. Payment: {}.",
                    r.tally.as_ref().map(Tally::paid).unwrap_or_default()
                ));
                self.last_ok = r.tally;
                self.checked_sequence = st.sequence;
                self.phase = Phase::Accepted;
                self.deadline = now + ACCEPTED_WAIT_MS;
            } else {
                g.trade_decline();
                self.decline_sent_at = Some(now);
                g.chat(format!(
                    "Trade Shop: Acceptance was withdrawn because {}. Decline the sale before trading manually.",
                    r.reason
                ));
            }
            return;
        }
        match self.phase {
            Phase::ShowItem => {
                if g.trade_items(false).contains(&self.stock) {
                    self.phase = Phase::WaitPayment;
                    self.deadline = now + PAYMENT_WAIT_MS;
                    let (label, price) = self.listing.as_ref().map_or_else(Default::default, |l| {
                        (l.label(), cfg.rates.alternatives(l.price))
                    });
                    self.status = format!("Waiting for {}'s payment for {label}", self.buyer);
                    let buyer = self.buyer.clone();
                    self.queue(
                        &buyer,
                        &format!(
                            "{label} is in the trade window. Add {price} and accept the trade."
                        ),
                        true,
                    );
                }
            }
            Phase::WaitPayment => {
                let r = self.check(g, st, cfg);
                if r.kind != CheckKind::Ok {
                    self.status = format!("Waiting for {}'s payment: {}", self.buyer, r.reason);
                    return;
                }
                if self.mode == Mode::Stock && !cfg.confirm_each_sale {
                    self.try_accept(g, cfg, now, false);
                    return;
                }
                self.show_prompt(g, st, r, cfg);
            }
            Phase::AwaitConfirm => {
                if st.sequence != self.checked_sequence {
                    self.prompt = None;
                    self.phase = Phase::WaitPayment;
                    g.chat(format!(
                        "Trade Shop: The trade with {} changed. Verifying both sides again.",
                        self.buyer
                    ));
                }
            }
            Phase::Accepted => self.tick_accepted(g, st, cfg, now),
            Phase::Idle | Phase::OpenTrade => {}
        }
    }

    fn show_prompt(&mut self, g: &mut dyn Game, st: Trade, r: Checked, cfg: &ShopSettings) {
        let Some(l) = self.listing.clone() else {
            return;
        };
        self.checked_sequence = st.sequence;
        let paid = r.tally.as_ref().map(Tally::paid).unwrap_or_default();
        self.last_ok = r.tally;
        self.phase = Phase::AwaitConfirm;
        self.deadline = g.now_ms() + CONFIRM_WAIT_MS;
        self.prompt = Some(Prompt {
            buyer: self.buyer.clone(),
            item: l.label(),
            price: l.price,
            price_words: cfg.rates.alternatives(l.price),
            paid: paid.clone(),
            mode: self.mode,
        });
        self.status = format!(
            "Pending sale of {} to {}. Select Accept Sale to approve.",
            l.label(),
            self.buyer
        );
        g.chat(format!(
            "Trade Shop: {} requested {} for {} pyreals and offered {paid}. Select Accept Sale or Decline, or use /ra tradeshop accept or /ra tradeshop decline.",
            self.buyer,
            l.label(),
            n(l.price)
        ));
        if !self.payment_seen_told {
            self.payment_seen_told = true;
            let buyer = self.buyer.clone();
            self.queue(
                &buyer,
                match self.mode {
                    Mode::Text => "Payment detected. The seller must accept the trade manually.",
                    Mode::Stock => "Payment detected. Awaiting seller confirmation.",
                },
                true,
            );
        }
    }

    fn tick_accepted(&mut self, g: &mut dyn Game, st: Trade, cfg: &ShopSettings, now: u64) {
        if st.sequence == self.checked_sequence {
            return;
        }
        let r = self.check(g, st, cfg);
        if r.kind != CheckKind::Ok {
            if st.you_accepted {
                g.trade_decline();
                self.decline_sent_at = Some(now);
            }
            g.log(format!(
                "Trade Shop: The trade with {} changed after acceptance ({}). Acceptance was withdrawn. Verifying the trade again.",
                self.buyer, r.reason
            ));
            g.chat(format!(
                "Trade Shop: The trade with {} changed after acceptance ({}). Acceptance was withdrawn.",
                self.buyer, r.reason
            ));
            self.prompt = None;
            self.phase = Phase::WaitPayment;
            self.deadline = now + PAYMENT_WAIT_MS;
            return;
        }
        if st.you_accepted {
            self.checked_sequence = st.sequence;
            self.last_ok = r.tally;
            return;
        }
        // The accept was cleared (the buyer added an item) and the trade still passes. Right
        // after sending it, the server's echo may not be back yet.
        if !waited(self.accept_sent_at, now, ACCEPT_ECHO_WAIT_MS) {
            return;
        }
        let by_itself = self.mode == Mode::Stock && !cfg.confirm_each_sale;
        if by_itself && self.reaccepts < MAX_REACCEPTS {
            self.reaccepts += 1;
            self.try_accept(g, cfg, now, false);
            return;
        }
        if by_itself {
            self.abort(g, "the trade changed repeatedly", true);
            return;
        }
        self.show_prompt(g, st, r, cfg);
    }

    /// Read the trade, both sides, then the trade again; accept only when all of it passes and
    /// nothing moved between the reads.
    fn try_accept(
        &mut self,
        g: &mut dyn Game,
        cfg: &ShopSettings,
        now: u64,
        from_player: bool,
    ) -> bool {
        let Some(before) = g.trade() else {
            return false;
        };
        let mut r = self.check(g, before, cfg);
        let after = g.trade();
        if after.is_none_or(|a| {
            a.sequence != before.sequence
                || a.generation != before.generation
                || a.open != before.open
        }) {
            r = Checked::new(
                CheckKind::Pending,
                "the trade changed during verification",
                r.tally,
            );
        }
        if r.kind != CheckKind::Ok {
            self.prompt = None;
            self.phase = Phase::WaitPayment;
            if from_player {
                g.chat(format!(
                    "Trade Shop: Trade not accepted because {}. Verifying again.",
                    r.reason
                ));
            }
            return false;
        }
        if !g.trade_accept() {
            g.chat("Trade Shop: The acceptance request failed to send.".into());
            self.phase = Phase::WaitPayment;
            self.prompt = None;
            return false;
        }
        let label = self
            .listing
            .as_ref()
            .map(Listing::label)
            .unwrap_or_default();
        g.log(format!(
            "Trade Shop: Accepted the sale of {label} to {} (payment: {}){}.",
            self.buyer,
            r.tally.as_ref().map(Tally::paid).unwrap_or_default(),
            if from_player {
                " with your approval"
            } else {
                ""
            }
        ));
        self.prompt = None;
        self.last_ok = r.tally;
        self.checked_sequence = after.map_or(0, |a| a.sequence);
        self.accept_sent_at = Some(now);
        self.phase = Phase::Accepted;
        self.deadline = now + ACCEPTED_WAIT_MS;
        self.status = format!(
            "Accepted the sale of {label} to {}. Waiting for buyer acceptance.",
            self.buyer
        );
        let buyer = self.buyer.clone();
        self.queue(
            &buyer,
            "The shop has accepted the trade. Accept to complete the purchase.",
            true,
        );
        true
    }

    /// The check the shop runs before each accept, and while it waits for the payment.
    pub fn check(&self, g: &dyn Game, st: Trade, cfg: &ShopSettings) -> Checked {
        let Some(l) = &self.listing else {
            return Checked::new(CheckKind::Invalid, "no sale is in progress", None);
        };
        if !st.open {
            return Checked::new(CheckKind::Invalid, "no trade is open", None);
        }
        if st.generation != self.session_generation {
            return Checked::new(CheckKind::Invalid, "the trade has changed", None);
        }
        if !self.is_buyer(g, st.partner, &self.buyer, self.buyer_id) {
            return Checked::new(
                CheckKind::Invalid,
                "the trade partner is not the buyer",
                None,
            );
        }
        let mine = g.trade_items(false);
        let theirs = g.trade_items(true);
        match self.mode {
            Mode::Stock => {
                if mine.len() != 1 || mine[0] != self.stock {
                    return Checked::new(
                        CheckKind::Invalid,
                        format!("the seller must offer exactly {}", l.label()),
                        None,
                    );
                }
                if !stock_matches(l, g.read_item(self.stock).as_ref()) {
                    return Checked::new(
                        CheckKind::Invalid,
                        format!("the item in the trade window is no longer {}", l.label()),
                        None,
                    );
                }
            }
            Mode::Text if !mine.is_empty() => {
                return Checked::new(
                    CheckKind::Invalid,
                    "the seller's side must remain empty for a text listing",
                    None,
                );
            }
            Mode::Text => {}
        }
        let tally = Tally::of(&theirs, &|id| g.read_item(id));
        if tally.unknown > 0 {
            return Checked::new(
                CheckKind::Pending,
                "payment details are loading",
                Some(tally),
            );
        }
        let paid = cfg.rates.accepted(&tally);
        if !cfg.rates.covers(l.price, &tally) {
            return Checked::new(
                CheckKind::Short,
                format!("the buyer offered {} of {} py", n(paid), n(l.price)),
                Some(tally),
            );
        }
        Checked::new(CheckKind::Ok, "paid", Some(tally))
    }

    fn on_trade_completed(&mut self, g: &mut dyn Game) {
        let Some(l) = self
            .listing
            .clone()
            .filter(|_| matches!(self.phase, Phase::Accepted | Phase::AwaitConfirm))
        else {
            if self.phase != Phase::Idle {
                g.log(format!(
                    "Trade Shop: The trade with {} ended before payment verification. It was not recorded as a shop sale.",
                    self.buyer
                ));
                self.clear_session();
            }
            return;
        };
        let by_hand = self.phase == Phase::AwaitConfirm;
        let paid = self.last_ok.as_ref().map(Tally::paid).unwrap_or_default();
        let mut line = format!(
            "Sold {} to {} for {} py. Payment: {paid}",
            l.label(),
            self.buyer,
            n(l.price)
        );
        if self.mode == Mode::Text {
            line.push_str(" (text listing, deliver manually");
            if !l.held_by.is_empty() {
                line.push_str(&format!(" from {}", l.held_by));
            }
            line.push(')');
        }
        if by_hand {
            line.push_str(" (accepted in the game's trade window)");
        }
        line.push('.');
        g.log(format!("Trade Shop: {line}"));
        g.record_sale(&line);
        g.chat(format!("Trade Shop: {line}"));
        self.sales.push(format!("{} {line}", g.time_of_day()));
        if self.sales.len() > RECENT_SALES_KEPT {
            self.sales.remove(0);
        }
        let thanks = if self.mode == Mode::Text && !l.description.is_empty() {
            format!("Thank you. {}", l.description)
        } else {
            "Thank you for your purchase.".to_owned()
        };
        let buyer = self.buyer.clone();
        // A sale's line to them still waiting is about a trade that is over.
        self.out.retain(|l| !(l.sale && l.to == buyer));
        self.queue(&buyer, &thanks, true);
        self.clear_session();
        g.trade_close();
    }

    fn accept_from_player(&mut self, g: &mut dyn Game, cfg: &ShopSettings) {
        if self.phase != Phase::AwaitConfirm {
            g.chat("Trade Shop: No sale is awaiting approval.".into());
            return;
        }
        let now = g.now_ms();
        if self.try_accept(g, cfg, now, true) {
            g.chat(format!(
                "Trade Shop: Sale accepted. Waiting for {} to accept.",
                self.buyer
            ));
        }
    }

    fn decline_from_player(&mut self, g: &mut dyn Game) {
        if self.phase == Phase::Idle {
            if g.trade().is_some_and(|t| t.open) {
                g.trade_close();
                g.chat(
                    "Trade Shop: The trade window closed because no sale was in progress.".into(),
                );
            } else {
                g.chat("Trade Shop: No sale is available to decline.".into());
            }
            return;
        }
        let buyer = self.buyer.clone();
        self.abort(g, "you declined the sale", false);
        self.queue(&buyer, "The seller declined the sale.", true);
    }

    fn abort(&mut self, g: &mut dyn Game, why: &str, tell_buyer: bool) {
        let buyer = self.buyer.clone();
        let in_trade = !matches!(self.phase, Phase::Idle | Phase::OpenTrade);
        if self.phase == Phase::Accepted && g.trade().is_some_and(|t| t.you_accepted) {
            g.trade_decline();
        }
        if in_trade {
            g.trade_close();
        }
        g.log(format!(
            "Trade Shop: The sale to {buyer} was canceled ({why})."
        ));
        g.chat(format!(
            "Trade Shop: The sale to {buyer} was canceled ({why})."
        ));
        if tell_buyer && !buyer.is_empty() {
            self.queue(
                &buyer,
                &format!("Sale canceled ({why}). Send !buy by tell to try again."),
                true,
            );
        }
        self.clear_session();
    }

    fn clear_session(&mut self) {
        self.phase = Phase::Idle;
        self.listing = None;
        self.stock = 0;
        self.buyer.clear();
        self.buyer_id = 0;
        self.session_generation = 0;
        self.checked_sequence = 0;
        self.reaccepts = 0;
        self.accept_sent_at = None;
        self.decline_sent_at = None;
        self.last_ok = None;
        self.payment_seen_told = false;
        self.prompt = None;
    }

    fn resolve_stock(g: &dyn Game, l: &Listing) -> u32 {
        let pack = g.pack_items();
        if l.object != 0 {
            if let Some(it) = pack
                .iter()
                .find(|it| it.id == l.object && stock_matches(l, Some(it)))
            {
                return it.id;
            }
        }
        pack.iter()
            .find(|it| stock_matches(l, Some(it)))
            .map_or(0, |it| it.id)
    }

    fn is_buyer(&self, g: &dyn Game, partner: u32, buyer: &str, buyer_id: u32) -> bool {
        if partner == 0 {
            return false;
        }
        if buyer_id != 0 {
            return partner == buyer_id;
        }
        names_equal(&g.name_of(partner), buyer)
    }
}
