//! RynthSuite's Trade Shop (RynthAi's `RynthAiPlugin.TradeShop`, from SilentKelpie's PR #12 as
//! the author rewrote it in RynthSuite's main): a shop the player runs from tells. The sale flow
//! and its safeguards are in `manager`; this is the client's share: the settings in
//! `[trade_shop]`, the trade window and the pack read each frame, `/ra tradeshop`, and what the
//! Trade Shop window shows.
//!
//! It is off at each login, asks before each sale unless the player turns Confirm Each Sale off,
//! follows the world's `[bots] shop` and `shop_advertise` keys, and pauses while
//! automation runs, while AutoTrade is on and out of the peace stance.

pub(super) mod limiter;
mod manager;
mod messages;
mod money;
pub(super) mod parse;
mod settings;
#[cfg(test)]
mod tests;

use pyreal_automation::clock::format_wall;
use pyreal_client_contract::UiRequest;
use pyreal_client_runtime::frame_hook::HookFrame;
use pyreal_client_runtime::platform::files as disk;
use pyreal_plugin_api::{tell_gate, LogCat, TellFeature};
use pyreal_primitives::ObjectId;

use super::autotrade::seen::{self, Sides, TradeSeen};
use super::files::layout::safe_name;
use super::Native;
use crate::trace::cat_log;

pub use manager::{Prompt, Request};
pub use money::Rates;
pub use settings::{Channel, Listing, Mode, ShopSettings};

/// The character file's table.
pub const SECTION: &str = "trade_shop";
/// The sales file in the character's folder, as RynthAi names it.
const SALES_FILE: &str = "TradeShopSales.log";

pub const USAGE: &str = "Usage: /ra tradeshop [on | off | status | list | add <price> [name] | \
                         remove <#> | price <#> <pyreals> | accept | decline | mode1 | mode2 | \
                         confirm on|off | keys <pyreals per key> | rates | advertise \
                         on|off|now|channel <name>|every <minutes>|prefix <text> | show | hide | help]";

/// The words a meta or a route may not say for the player: they sell or widen what is sold.
const PLAYER_ONLY: [&str; 4] = ["on", "enable", "accept", "confirm"];

/// Whether the command `args` only reads.
#[must_use]
pub fn only_reads(args: &[String]) -> bool {
    matches!(
        args.first().map(|a| a.to_ascii_lowercase()).as_deref(),
        None | Some("status" | "list" | "rates" | "help" | "?" | "show" | "open" | "window" | "ui")
    )
}

/// The trade window's trade and change counts, kept from frame to frame.
#[derive(Debug, Default)]
struct Tracker {
    looked: bool,
    open: bool,
    partner: Option<u32>,
    sides: Sides,
    accepts: (bool, bool),
    generation: u32,
    sequence: u32,
}

impl Tracker {
    fn look(&mut self, s: &TradeSeen) -> manager::Trade {
        let sides = s.sides();
        // The window stays up, empty and with no partner, after the partner closes the trade.
        let open = s.open && s.partner.is_some();
        if !self.looked || (open && (!self.open || s.partner != self.partner)) {
            self.generation = self.generation.wrapping_add(1);
        }
        if !self.looked
            || open != self.open
            || sides != self.sides
            || (s.accepted, s.partner_accepted) != self.accepts
        {
            self.sequence = self.sequence.wrapping_add(1);
        }
        self.looked = true;
        self.open = open;
        self.partner = s.partner;
        self.sides = sides;
        self.accepts = (s.accepted, s.partner_accepted);
        manager::Trade {
            open,
            you_accepted: s.accepted,
            partner_accepted: s.partner_accepted,
            generation: self.generation,
            sequence: self.sequence,
            partner: s.partner.unwrap_or(0),
            completed: s.completed,
        }
    }
}

/// The Trade Shop's share of the client's automation.
#[derive(Debug, Default)]
pub(super) struct TradeShop {
    pub(super) settings: ShopSettings,
    shop: manager::Shop,
    tracker: Tracker,
    completed: u32,
    /// Prices to list the selected item at, carried out at the next frame.
    adds: Vec<u64>,
    /// The window asked open (`true`) or closed.
    window: Option<bool>,
    /// Why the shop waits, as last said.
    pause: String,
    /// When the player last pressed a key, clicked or typed (frame time).
    input_at: Option<f64>,
}

impl TradeShop {
    pub(super) fn new(doc: &super::files::layout::Doc) -> Self {
        Self {
            settings: ShopSettings::from_table(&doc.section(SECTION)),
            ..Self::default()
        }
    }

    /// The settings read again: the switch, which no file holds, and a sale under way stay.
    pub(super) fn go_on_from(&mut self, old: Self) {
        let mut settings = std::mem::take(&mut self.settings);
        settings.enabled = old.settings.enabled;
        *self = Self { settings, ..old };
    }

    pub(super) fn note_input(&mut self, now: f64) {
        self.input_at = Some(now);
    }
}

/// One object as the shop reads it from the frame.
fn item_of(frame: &HookFrame<'_>, id: u32) -> Option<money::Item> {
    let w = frame.world.weenie(ObjectId(id))?;
    let me = frame.world.player;
    let worn = me.is_some_and(|me| {
        w.pwd.wielder_id == Some(me) || frame.view.equipment(me).iter().any(|(i, _)| i.0 == id)
    });
    Some(money::Item {
        id,
        class: w.pwd.wcid,
        name: w.pwd.name.trim().to_owned(),
        stack: w.pwd.stack_size.map_or(0, u32::from),
        equipped: worn,
    })
}

/// The items in the character's packs, not the packs themselves.
fn pack_items(frame: &HookFrame<'_>) -> Vec<money::Item> {
    let Some(me) = frame.world.player else {
        return Vec::new();
    };
    let side = frame.view.contained_containers(me);
    std::iter::once(me)
        .chain(side.iter().copied())
        .flat_map(|p| frame.view.container_contents(p).iter().copied())
        .filter(|i| !side.contains(i))
        .filter_map(|i| item_of(frame, i.0))
        .collect()
}

/// The game as the shop sees it this frame, and what it asked for.
struct FrameGame<'a, 'f> {
    frame: &'a HookFrame<'f>,
    now: u64,
    trade: manager::Trade,
    seen: &'a TradeSeen,
    pause: String,
    clock: String,
    stamp: String,
    requests: Vec<UiRequest>,
    reset_sent: bool,
    tells: Vec<String>,
    said: Vec<String>,
    chats: Vec<String>,
    logs: Vec<String>,
    sales: Vec<String>,
}

impl manager::Game for FrameGame<'_, '_> {
    fn now_ms(&self) -> u64 {
        self.now
    }

    fn trade(&self) -> Option<manager::Trade> {
        Some(self.trade)
    }

    fn trade_items(&self, partner: bool) -> Vec<u32> {
        let side = if partner {
            &self.seen.theirs
        } else {
            &self.seen.mine
        };
        side.iter().map(|o| o.id).collect()
    }

    fn trade_add(&mut self, id: u32) -> bool {
        if !self.trade.open {
            return false;
        }
        let position = if self.reset_sent {
            0
        } else {
            u32::try_from(self.seen.mine.len()).unwrap_or(u32::MAX)
        };
        self.requests.push(UiRequest::TradeAddItem {
            item: ObjectId(id),
            position,
        });
        true
    }

    fn trade_accept(&mut self) -> bool {
        if !self.trade.open {
            return false;
        }
        let t = self.frame.view.trade();
        self.requests.push(UiRequest::TradeAccept {
            displayed_self: t.self_rows.len(),
            displayed_partner: t.partner_rows.len(),
        });
        true
    }

    fn trade_decline(&mut self) {
        self.requests.push(UiRequest::TradeDecline);
    }

    fn trade_reset(&mut self) {
        self.reset_sent = true;
        self.requests.push(UiRequest::TradeReset);
    }

    fn trade_close(&mut self) {
        self.requests.push(UiRequest::TradeClose);
    }

    fn read_item(&self, id: u32) -> Option<money::Item> {
        // A trade row the client has not read is no payment yet.
        let row = self
            .seen
            .theirs
            .iter()
            .chain(&self.seen.mine)
            .find(|o| o.id == id);
        match row {
            Some(o) if o.class == 0 => None,
            Some(o) => item_of(self.frame, id).map(|mut it| {
                it.stack = o.stack;
                it
            }),
            None => item_of(self.frame, id),
        }
    }

    fn pack_items(&self) -> Vec<money::Item> {
        pack_items(self.frame)
    }

    fn find_player(&self, name: &str) -> u32 {
        let me = self.frame.world.player;
        self.frame
            .world
            .tables
            .weenies
            .iter()
            .find(|(id, w)| {
                Some(*id) != me
                    && w.is_player()
                    && w.pwd.name.trim().eq_ignore_ascii_case(name.trim())
            })
            .map_or(0, |(id, _)| id.0)
    }

    fn name_of(&self, id: u32) -> String {
        if id != 0 && self.seen.partner == Some(id) && !self.seen.partner_name.is_empty() {
            return self.seen.partner_name.trim().to_owned();
        }
        self.frame
            .world
            .weenie(ObjectId(id))
            .map(|w| w.pwd.name.trim().to_owned())
            .unwrap_or_default()
    }

    fn tell(&mut self, to: &str, text: &str) {
        if parse::safe_name(to) {
            self.tells.push(format!("/tell {to}, {text}"));
        }
    }

    fn say(&mut self, prefix: &str, text: &str) {
        // Never a command of its own.
        let body = text.trim_start_matches(['/', '@', ' ']);
        if !body.is_empty() && !body.chars().any(char::is_control) {
            self.said.push(format!("{prefix}{body}"));
        }
    }

    fn chat(&mut self, line: String) {
        self.chats.push(line);
    }

    fn log(&mut self, line: String) {
        self.logs.push(line);
    }

    fn record_sale(&mut self, line: &str) {
        self.sales.push(format!("{}  {line}", self.stamp));
    }

    fn pause_reason(&self) -> String {
        self.pause.clone()
    }

    fn time_of_day(&self) -> String {
        self.clock.clone()
    }
}

/// One listing as the window shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListingFacts {
    pub label: String,
    pub price: u64,
    pub enabled: bool,
    /// The ways to pay it.
    pub pays: String,
    pub held_by: String,
    pub description: String,
}

/// What the Trade Shop window shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TradeShopFacts {
    pub on: bool,
    pub status: String,
    pub prompt: Option<Prompt>,
    pub mode: Mode,
    pub confirm_each_sale: bool,
    pub listings: Vec<ListingFacts>,
    pub rates: Rates,
    pub rates_line: String,
    pub advertise: bool,
    pub channel: Channel,
    pub advertise_minutes: u32,
    pub prefix: String,
    pub sales: Vec<String>,
    /// Why the world doesn't let the shop run, or its adverts.
    pub refused: Option<String>,
    pub adverts_refused: Option<String>,
}

fn on_off(s: &str) -> Option<bool> {
    match s.trim().to_ascii_lowercase().as_str() {
        "on" | "1" | "true" | "yes" => Some(true),
        "off" | "0" | "false" | "no" => Some(false),
        _ => None,
    }
}

fn pyreals(s: &str) -> Option<u64> {
    s.trim().replace(',', "").parse::<u64>().ok()
}

impl Native {
    /// Whether the player pressed a key, clicked or typed within the world's attended time.
    fn shop_attended(&self, now: f64) -> bool {
        self.trade_shop
            .input_at
            .is_some_and(|t| now - t < self.world.policy.bots.attended_for().as_secs_f64())
    }

    /// Why the shop waits now, or empty.
    fn shop_pause(&self, now: f64) -> String {
        if !self.engine.is_allowed() {
            return "RynthSuite is disabled".to_owned();
        }
        if let Some(why) = tell_gate(
            &self.world.policy,
            TellFeature::Shop,
            self.shop_attended(now),
            self.world.obs.player_killer,
        ) {
            return why.trim_end_matches('.').to_owned();
        }
        if self.engine.any_on() && matches!(self.engine.phase(), pyreal_automation::Phase::Running)
        {
            return "automation is running".to_owned();
        }
        if self.trade_settings().enabled {
            return "AutoTrade is using the same trade window".to_owned();
        }
        let stance = self
            .world
            .obs
            .character
            .as_ref()
            .map(|c| c.stance)
            .unwrap_or_default();
        if stance != pyreal_automation::character::Stance::Peace {
            return "in combat mode".to_owned();
        }
        String::new()
    }

    /// One frame of the Trade Shop: the selected items listed, the tells read, the shop's tick,
    /// and what it asked carried out.
    pub(super) fn trade_shop_step(
        &mut self,
        frame: &mut HookFrame<'_>,
        chat_out: &mut Vec<String>,
    ) {
        let now_s = frame.local_time;
        let now = u64::try_from(pyreal_primitives::num::to_i64_f64(
            (now_s * 1000.0).max(0.0),
        ))
        .unwrap_or(0);
        for price in std::mem::take(&mut self.trade_shop.adds) {
            let said = self.list_selected(frame, price);
            self.tell(format!("Trade Shop: {said}"));
        }
        self.trade_shop.completed = self
            .trade_shop
            .completed
            .saturating_add(seen::trades_completed(frame));
        let seen = seen::trade_seen(frame, self.trade_shop.completed);
        let trade = self.trade_shop.tracker.look(&seen);
        let enabled = self.trade_shop.settings.enabled;
        for l in frame.chat.iter().filter(|l| l.ty == 3) {
            self.trade_shop.shop.on_tell(&l.body, now, enabled);
        }
        let pause = self.shop_pause(now_s);
        let attended = self.shop_attended(now_s);
        self.trade_shop.shop.adverts_refused = tell_gate(
            &self.world.policy,
            TellFeature::ShopAdvertise,
            attended,
            self.world.obs.player_killer,
        );
        self.trade_shop.shop.advert_floor_secs =
            self.world.policy.bots.advertise_minutes.saturating_mul(60);
        let wall = format_wall(self.engine.wall());
        let mut g = FrameGame {
            frame,
            now,
            trade,
            seen: &seen,
            pause: pause.clone(),
            clock: wall.get(11..16).unwrap_or_default().to_owned(),
            stamp: wall.get(..19).unwrap_or_default().to_owned(),
            requests: Vec::new(),
            reset_sent: false,
            tells: Vec::new(),
            said: Vec::new(),
            chats: Vec::new(),
            logs: Vec::new(),
            sales: Vec::new(),
        };
        let mut settings = std::mem::take(&mut self.trade_shop.settings);
        let before = settings.clone();
        self.trade_shop.shop.tick(&mut g, &mut settings);
        let FrameGame {
            requests,
            tells,
            said,
            chats,
            logs,
            sales,
            ..
        } = g;
        let kept_changed = settings.to_table() != before.to_table();
        self.trade_shop.settings = settings;
        if kept_changed {
            self.keep_shop();
        }
        self.trade_shop.pause = pause;
        for r in requests {
            frame.request(r);
        }
        chat_out.extend(tells);
        chat_out.extend(said);
        for line in chats {
            self.tell(line);
        }
        for line in logs {
            cat_log!(info, "automation", LogCat::Trade, "{line}");
        }
        if !sales.is_empty() {
            self.record_sales(&sales);
        }
    }

    /// The sales appended to the character's sales file.
    fn record_sales(&mut self, lines: &[String]) {
        let Some(f) = &self.files else {
            return;
        };
        let dir = f.character_dir().join(safe_name(&f.character));
        let path = dir.join(SALES_FILE);
        let mut text = disk::read_to_string(&path).unwrap_or_default();
        for l in lines {
            text.push_str(l);
            text.push('\n');
        }
        let wrote = disk::make_dirs(&dir).and_then(|()| disk::write(&path, text));
        if let Err(e) = wrote {
            cat_log!(
                warn,
                "automation",
                LogCat::Trade,
                "Trade Shop sales file {} could not be written ({e}).",
                path.display()
            );
        }
    }

    /// The Trade Shop's settings put in `[trade_shop]` and kept.
    fn keep_shop(&mut self) {
        self.doc
            .set_section(SECTION, self.trade_shop.settings.to_table());
        if let Err(why) = self.keep_settings("Trade Shop") {
            self.tell(why);
        }
    }

    /// The item selected in the pack listed at `price`: what came of it.
    fn list_selected(&mut self, frame: &HookFrame<'_>, price: u64) -> String {
        let Some(sel) = frame.view.selection() else {
            return "Select an inventory item first.".to_owned();
        };
        let Some(it) = item_of(frame, sel.0) else {
            return "Item details are unavailable. Try again shortly.".to_owned();
        };
        if it.class == 0 || it.name.is_empty() {
            return "Item details are unavailable. Try again shortly.".to_owned();
        }
        if !pack_items(frame).iter().any(|p| p.id == it.id) {
            return "The selected item is not in your packs.".to_owned();
        }
        if it.equipped {
            return "Unequip the item before listing it.".to_owned();
        }
        let row = Listing {
            name: it.name.clone(),
            price,
            object: it.id,
            class: it.class,
            stack: if it.stack > 1 { it.stack } else { 0 },
            enabled: true,
            ..Listing::default()
        };
        if self
            .trade_shop
            .settings
            .listings
            .iter()
            .any(|l| l.object == it.id)
        {
            return format!("{} is already listed.", row.label());
        }
        let said = format!(
            "Listed {} for {}.",
            row.label(),
            self.trade_shop.settings.rates.alternatives(price)
        );
        self.trade_shop.settings.listings.push(row);
        self.keep_shop();
        said
    }

    /// What the Trade Shop window shows.
    #[must_use]
    pub fn trade_shop_facts(&self) -> TradeShopFacts {
        let s = &self.trade_shop.settings;
        let policy = &self.world.policy;
        TradeShopFacts {
            on: s.enabled,
            status: self.trade_shop.shop.status().to_owned(),
            prompt: self.trade_shop.shop.prompt().cloned(),
            mode: s.mode,
            confirm_each_sale: s.confirm_each_sale,
            listings: s
                .listings
                .iter()
                .map(|l| ListingFacts {
                    label: l.label(),
                    price: l.price,
                    enabled: l.enabled,
                    pays: s.rates.alternatives(l.price),
                    held_by: l.held_by.clone(),
                    description: l.description.clone(),
                })
                .collect(),
            rates: s.rates,
            rates_line: s.rates.help_line(),
            advertise: s.advertise,
            channel: s.channel,
            advertise_minutes: settings::clamp_advertise_secs(s.advertise_secs) / 60,
            prefix: s.prefix.clone(),
            sales: self.trade_shop.shop.recent_sales().to_vec(),
            refused: tell_gate(
                policy,
                TellFeature::Shop,
                true,
                self.world.obs.player_killer,
            ),
            adverts_refused: tell_gate(
                policy,
                TellFeature::ShopAdvertise,
                true,
                self.world.obs.player_killer,
            ),
        }
    }

    /// Whether a word asked the Trade Shop window open or closed since the last look.
    pub fn take_trade_shop_window(&mut self) -> Option<bool> {
        self.trade_shop.window.take()
    }

    /// `/ra tradeshop` and the Trade Shop window's words; `typed` for the player's own (typed or
    /// from the window), not a meta's or a route's.
    ///
    /// # Errors
    /// The words are not understood or not allowed, said as the error.
    #[allow(clippy::too_many_lines)]
    pub fn trade_shop_word(&mut self, args: &[String], typed: bool) -> Result<String, String> {
        let verb = args
            .first()
            .map(|a| a.to_ascii_lowercase())
            .unwrap_or_default();
        let rest = args.get(1..).unwrap_or_default().join(" ");
        let rest = rest.trim();
        let confirm_off = verb == "confirm" && on_off(rest) == Some(false);
        if !typed && (PLAYER_ONLY.contains(&verb.as_str()) && (verb != "confirm" || confirm_off)) {
            return Err(
                "Trade Shop: This action requires a manually entered command or the Trade Shop window."
                    .to_owned(),
            );
        }
        let save = |n: &mut Self| n.keep_shop();
        match verb.as_str() {
            "" | "show" | "open" | "window" | "ui" => {
                self.trade_shop.window = Some(true);
                Ok(format!("Trade Shop: {}", self.trade_shop.shop.status()))
            }
            "hide" | "close" => {
                self.trade_shop.window = Some(false);
                Ok("The Trade Shop window is closed.".to_owned())
            }
            "status" => {
                let s = &self.trade_shop.settings;
                let mut out = format!(
                    "Trade Shop: {}. Selling {}. Confirm Each Sale: {}. Listings: {}. {}",
                    if s.enabled { "enabled" } else { "disabled" },
                    match s.mode {
                        Mode::Stock => "items from your packs",
                        Mode::Text => "text listings requiring manual approval",
                    },
                    if s.confirm_each_sale {
                        "enabled"
                    } else {
                        "disabled"
                    },
                    s.for_sale().len(),
                    if s.advertise {
                        format!(
                            "Advertising on {} every {} minutes.",
                            s.channel.name(),
                            settings::clamp_advertise_secs(s.advertise_secs) / 60
                        )
                    } else {
                        "Advertising disabled.".to_owned()
                    }
                );
                out.push_str(&format!("\n  {}", self.trade_shop.shop.status()));
                if let Some(p) = self.trade_shop.shop.prompt() {
                    out.push_str(&format!(
                        "\n  Pending sale: {} requested {} for {} pyreals and offered {}. Use /ra tradeshop accept or /ra tradeshop decline.",
                        p.buyer,
                        p.item,
                        money::n(p.price),
                        p.paid
                    ));
                }
                Ok(out)
            }
            "on" | "enable" => {
                if let Some(why) = tell_gate(
                    &self.world.policy,
                    TellFeature::Shop,
                    true,
                    self.world.obs.player_killer,
                ) {
                    return Err(format!("Trade Shop: {why}"));
                }
                self.trade_shop.shop.request(Request::Enable(true));
                Ok(String::new())
            }
            "off" | "disable" => {
                self.trade_shop.shop.request(Request::Enable(false));
                Ok(String::new())
            }
            "accept" => {
                if self.trade_shop.shop.prompt().is_none() {
                    return Err("Trade Shop: No sale is awaiting approval.".to_owned());
                }
                self.trade_shop.shop.request(Request::Accept);
                Ok("Trade Shop: Both sides of the trade will be verified again before acceptance.".to_owned())
            }
            "decline" => {
                self.trade_shop.shop.request(Request::Decline);
                Ok(String::new())
            }
            "mode1" | "stock" => {
                self.trade_shop.settings.mode = Mode::Stock;
                save(self);
                Ok("Trade Shop lists items from this character's packs and places the selected item in the trade window.".to_owned())
            }
            "mode2" | "text" => {
                self.trade_shop.settings.mode = Mode::Text;
                save(self);
                Ok("Trade Shop verifies payment for text listings. Each sale requires manual approval.".to_owned())
            }
            "confirm" => match on_off(rest) {
                Some(on) => {
                    self.trade_shop.shop.request(Request::Confirm(on));
                    Ok(String::new())
                }
                None => Err(format!(
                    "Trade Shop: Confirm Each Sale is {}. Usage: /ra tradeshop confirm on|off",
                    if self.trade_shop.settings.confirm_each_sale {
                        "on"
                    } else {
                        "off"
                    }
                )),
            },
            "list" => {
                let s = &self.trade_shop.settings;
                if s.listings.is_empty() {
                    return Ok("Trade Shop: No active listings. Use /ra tradeshop add <price> to list the selected item.".to_owned());
                }
                let mut out = format!("Trade Shop ({} listed):", s.listings.len());
                for (i, l) in s.listings.iter().enumerate() {
                    out.push_str(&format!(
                        "\n  #{} {}: {}{}",
                        i + 1,
                        l.label(),
                        s.rates.alternatives(l.price),
                        if l.enabled { "" } else { " (not for sale)" }
                    ));
                }
                Ok(out)
            }
            "add" => {
                let (price, name) = rest
                    .split_once(char::is_whitespace)
                    .map_or((rest, ""), |(p, n)| (p, n.trim()));
                let Some(price) = pyreals(price).filter(|p| *p > 0) else {
                    return Err("Usage: /ra tradeshop add <price in pyreals> [name]. Omit the name to list the selected inventory item.".to_owned());
                };
                if name.is_empty() {
                    self.trade_shop.adds.push(price);
                    return Ok(String::new());
                }
                self.trade_shop.settings.listings.push(Listing {
                    name: name.to_owned(),
                    price,
                    enabled: true,
                    ..Listing::default()
                });
                save(self);
                Ok(format!(
                    "Trade Shop: Created a text listing for {name} at {} pyreals. Items in My Packs requires an item selected from your inventory.",
                    money::n(price)
                ))
            }
            "remove" | "del" => {
                let n = rest.trim_start_matches('#').trim().parse::<usize>().ok();
                let len = self.trade_shop.settings.listings.len();
                match n.filter(|n| (1..=len).contains(n)) {
                    Some(n) => {
                        let gone = self.trade_shop.settings.listings.remove(n - 1);
                        save(self);
                        Ok(format!("Trade Shop: removed #{n} {}.", gone.label()))
                    }
                    None => Err("Trade Shop: Listing not found. Use /ra tradeshop list to view active listings.".to_owned()),
                }
            }
            "price" => {
                let mut words = rest.split_whitespace();
                let n = words
                    .next()
                    .and_then(|w| w.trim_start_matches('#').parse::<usize>().ok());
                let price = words.next().and_then(pyreals).filter(|p| *p > 0);
                let len = self.trade_shop.settings.listings.len();
                let (Some(n), Some(price)) = (n.filter(|n| (1..=len).contains(n)), price) else {
                    return Err("Usage: /ra tradeshop price <#> <pyreals>".to_owned());
                };
                self.trade_shop.settings.listings[n - 1].price = price;
                let said = format!(
                    "Trade Shop: Listing #{n} for {} is now priced at {}.",
                    self.trade_shop.settings.listings[n - 1].label(),
                    self.trade_shop.settings.rates.alternatives(price)
                );
                save(self);
                Ok(said)
            }
            // The window's own: a text listing's words to the buyer once paid, and who holds it.
            "describe" | "heldby" => {
                let (n, text) = rest
                    .split_once(char::is_whitespace)
                    .map_or((rest, ""), |(n, t)| (n, t.trim()));
                let n = n.trim_start_matches('#').parse::<usize>().ok();
                let len = self.trade_shop.settings.listings.len();
                let Some(n) = n.filter(|n| (1..=len).contains(n)) else {
                    return Err(format!("Usage: /ra tradeshop {verb} <#> <text>"));
                };
                let l = &mut self.trade_shop.settings.listings[n - 1];
                let clipped: String = text.chars().take(160).collect();
                if verb == "describe" {
                    l.description = clipped;
                } else {
                    l.held_by = clipped;
                }
                save(self);
                Ok(String::new())
            }
            // The window's own: a listing for sale or not.
            "sell" => {
                let mut words = rest.split_whitespace();
                let n = words
                    .next()
                    .and_then(|w| w.trim_start_matches('#').parse::<usize>().ok());
                let on = words.next().and_then(on_off);
                let len = self.trade_shop.settings.listings.len();
                let (Some(n), Some(on)) = (n.filter(|n| (1..=len).contains(n)), on) else {
                    return Err("Usage: /ra tradeshop sell <#> on|off".to_owned());
                };
                self.trade_shop.settings.listings[n - 1].enabled = on;
                save(self);
                Ok(String::new())
            }
            "keys" | "lk" => {
                let Some(py) = pyreals(rest) else {
                    return Err("Usage: /ra tradeshop keys <pyreals per Legendary Key>. Set to 0 to stop accepting keys.".to_owned());
                };
                let r = &mut self.trade_shop.settings.rates;
                r.per_key = py;
                r.keys = py > 0;
                let said = format!("Trade Shop: {}", r.help_line());
                save(self);
                Ok(said)
            }
            // The window's own: which payment it takes.
            "take" => {
                let mut words = rest.split_whitespace();
                let what = words.next().map(str::to_ascii_lowercase);
                let on = words.next().and_then(on_off);
                let r = &mut self.trade_shop.settings.rates;
                let flag = match what.as_deref() {
                    Some("pyreals") => &mut r.pyreals,
                    Some("notes") => &mut r.notes,
                    Some("keys") => &mut r.keys,
                    _ => return Err("Usage: /ra tradeshop take pyreals|notes|keys on|off".to_owned()),
                };
                let Some(on) = on else {
                    return Err("Usage: /ra tradeshop take pyreals|notes|keys on|off".to_owned());
                };
                *flag = on;
                save(self);
                Ok(String::new())
            }
            "rates" => Ok(format!(
                "Trade Shop: {}",
                self.trade_shop.settings.rates.help_line()
            )),
            "advertise" | "ad" => self.shop_advertise_word(rest),
            "help" | "?" => Ok(format!(
                "Enter /ra tradeshop to open Trade Shop. Buyers can send !list, !price and !buy by tell.\n{USAGE}"
            )),
            _ => Err(format!("Trade Shop: Unknown option {verb}. {USAGE}")),
        }
    }

    fn shop_advertise_word(&mut self, rest: &str) -> Result<String, String> {
        const AD_USAGE: &str =
            "Usage: /ra tradeshop advertise on|off|now|channel <name>|every <minutes>|prefix <text>";
        let (v, arg) = rest
            .split_once(char::is_whitespace)
            .map_or((rest, ""), |(v, a)| (v, a.trim()));
        let s = &mut self.trade_shop.settings;
        let every = |s: &ShopSettings| settings::clamp_advertise_secs(s.advertise_secs) / 60;
        let said = match v.to_ascii_lowercase().as_str() {
            "" | "status" => {
                return Ok(if s.advertise {
                    format!(
                        "Trade Shop advertises on {} every {} minutes while the shop is enabled.",
                        s.channel.name(),
                        every(s)
                    )
                } else {
                    format!("Trade Shop advertising is disabled. {AD_USAGE}")
                })
            }
            "on" => {
                s.advertise = true;
                format!(
                    "Trade Shop advertises on {} every {} minutes while the shop is enabled.",
                    s.channel.name(),
                    every(s)
                )
            }
            "off" => {
                s.advertise = false;
                "Trade Shop advertising is disabled.".to_owned()
            }
            "now" => {
                self.trade_shop.shop.request(Request::Advertise);
                return Ok(String::new());
            }
            "channel" => {
                let Some(c) = Channel::parse(arg) else {
                    return Err(
                        "Available channels: Trade, General, LFG, Roleplay, Society and Local."
                            .to_owned(),
                    );
                };
                s.channel = c;
                format!("Trade Shop advertises on {}.", c.name())
            }
            "every" | "interval" => {
                let Some(min) = arg.parse::<u32>().ok() else {
                    return Err(format!(
                        "Usage: /ra tradeshop advertise every <minutes>. Valid range: {} to {}.",
                        settings::MIN_ADVERTISE_SECS / 60,
                        settings::MAX_ADVERTISE_SECS / 60
                    ));
                };
                s.advertise_secs = settings::clamp_advertise_secs(min.saturating_mul(60));
                format!("Trade Shop advertises every {} minutes.", every(s))
            }
            "prefix" => {
                s.prefix = arg.trim_start_matches(['/', '@']).to_owned();
                if s.prefix.is_empty() {
                    "Trade Shop uses the default advertising prefix.".to_owned()
                } else {
                    format!("Trade Shop advertising prefix: \"{}\".", s.prefix)
                }
            }
            _ => return Err(AD_USAGE.to_owned()),
        };
        self.keep_shop();
        Ok(said)
    }
}

#[cfg(test)]
mod word_tests {
    use crate::automation::Native;
    use pyreal_plugin_api::BotRule;

    fn words(s: &str) -> Vec<String> {
        s.split_whitespace().map(str::to_owned).collect()
    }

    #[test]
    fn ra_tradeshop_keeps_its_listings_and_never_its_switch_and_a_meta_cannot_sell_for_the_player()
    {
        let dir = std::env::temp_dir().join(format!("pyreal-trade-shop-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut n = Native::open(Some(&dir), "Thistledown", "Ethangar");
        // What sells, or widens what is sold, is the player's alone.
        for w in ["on", "accept", "confirm off"] {
            let said = n.trade_shop_word(&words(w), false);
            assert!(
                said.is_err_and(|e| e.contains("requires a manually entered command")),
                "{w}"
            );
        }
        assert!(n.trade_shop_word(&words("confirm on"), false).is_ok());
        assert!(n.trade_shop_word(&words("status"), false).is_ok());
        assert!(n.trade_shop_word(&words("on"), true).is_ok());
        assert!(n
            .trade_shop_word(&words("accept"), true)
            .is_err_and(|e| e.contains("No sale is awaiting approval")));
        assert!(n
            .trade_shop_word(&words("add 250,000 Sword of Lost Light"), true)
            .is_ok());
        assert!(n.trade_shop_word(&words("add 100 Alpha"), true).is_ok());
        assert!(n.trade_shop_word(&words("price #2 150"), true).is_ok());
        assert!(n.trade_shop_word(&words("sell 1 off"), true).is_ok());
        assert!(n.trade_shop_word(&words("take notes off"), true).is_ok());
        assert!(n.trade_shop_word(&words("keys 600000"), true).is_ok());
        assert!(n.trade_shop_word(&words("advertise every 1"), true).is_ok());
        assert!(n
            .trade_shop_word(&words("advertise channel lfg"), true)
            .is_ok());
        assert!(n.trade_shop_word(&words("price 9 5"), true).is_err());
        assert!(n.trade_shop_word(&words("dance"), true).is_err());
        let list = n.trade_shop_word(&words("list"), false).unwrap();
        assert!(list.contains("#2 Alpha: 150 py (pyreals)"), "{list}");
        assert!(list.contains("(not for sale)"), "{list}");
        assert_eq!(n.take_trade_shop_window(), None);
        assert!(n.trade_shop_word(&[], false).is_ok());
        assert_eq!(n.take_trade_shop_window(), Some(true));
        // A world that refuses the shop: it won't go on.
        n.world
            .policy
            .bots
            .rules
            .insert("shop".into(), BotRule::Deny);
        assert!(n
            .trade_shop_word(&words("on"), true)
            .is_err_and(|e| e.contains("blocks the Trade Shop")));
        assert!(n.trade_shop_facts().refused.is_some());
        drop(n);
        let back = Native::open(Some(&dir), "Thistledown", "Ethangar");
        let f = back.trade_shop_facts();
        assert!(!f.on && f.confirm_each_sale);
        assert_eq!(f.listings.len(), 2);
        assert!(!f.listings[0].enabled && f.listings[1].price == 150);
        assert!(!f.rates.notes && f.rates.per_key == 600_000);
        assert_eq!((f.advertise_minutes, f.channel), (5, super::Channel::Lfg));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
