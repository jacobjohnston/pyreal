//! DreamWeave's market: what is for sale, read from the market's public website (its Browse and
//! Listing pages, no sign-in), and the player's own side read and changed with DreamWeave's
//! `/market` commands, whose `[MARKET] ...` replies come as one System message each (server
//! snapshot `b10ae8c3`, `MarketCommands.cs`). A listing's number is the same on both.
//!
//! Every buy, sale and take-down is the player's own `/market` command, sent only after they
//! confirm it; a buy goes only once the listing's page says the price is still the one shown.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use regex::Regex;

use super::bank::number;

/// The market's website.
pub const SITE: &str = "https://www.acdreamweave.com";

/// The fewest seconds between two Browse reads, and how long one read stays fresh when the
/// page shows again.
pub const BROWSE_GAP: f64 = 4.0;
pub const BROWSE_FRESH: f64 = 60.0;
/// How long the pointer rests on a listing before its details are read.
pub const HOVER_REST: f64 = 0.4;
/// How long a `/market` read waits for its answer.
pub const GIVE_UP: f64 = 8.0;
/// The most pages of `/market mine` read in one go (25 listings a page).
pub const MINE_PAGES: u32 = 8;

/// The kinds of item the website filters by: the name shown and the site's item type.
pub const KINDS: [(&str, u32); 15] = [
    ("All Categories", 0),
    ("Armor", 2),
    ("Clothing", 4),
    ("Jewelry", 8),
    ("Melee Weapons", 1),
    ("Missile Weapons", 256),
    ("Casters", 32_768),
    ("Gems", 2_048),
    ("Keys", 16_384),
    ("Spell Components", 4_096),
    ("Salvage", 1_073_741_824),
    ("Alchemy", 67_108_864),
    ("Fletching", 134_217_728),
    ("Books and Paper", 8_192),
    ("Other", 128),
];

/// The orders the website sorts by.
pub const SORTS: [&str; 3] = ["Newest", "Lowest Price", "Highest Price"];

/// The page's views, in their tabs' order.
pub const VIEWS: [&str; 4] = ["For Sale", "Sell", "Your Listings", "History"];

/// One listing for sale.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Listing {
    pub id: u32,
    pub name: String,
    /// The kind as the website names it ("Armor", "MeleeWeapon"), empty when unknown.
    pub kind: String,
    pub material: String,
    /// The item's picture, the kind's tile under it, its underlay and the mark over it, as dat
    /// ids, and whether it glows as a magic item's does.
    pub icon: Option<u32>,
    pub plate: Option<u32>,
    pub underlay: Option<u32>,
    pub overlay: Option<u32>,
    pub magical: bool,
    pub workmanship: String,
    pub level: Option<u32>,
    pub arcane: Option<u32>,
    /// The website's short summary ("AL 281", "12-24 Slash").
    pub summary: String,
    pub count: u32,
    /// Trade notes each.
    pub price: u64,
    pub seller: String,
}

/// Where the rows shown came from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Source {
    #[default]
    Website,
    /// `/market search`, when the website could not be read: names, prices and sellers only.
    Game,
}

/// A Browse page as read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Browse {
    pub rows: Vec<Listing>,
    /// How many listings match, when the page says.
    pub total: Option<u32>,
    pub source: Source,
    /// The address of the page after the last one read, while the website has more.
    pub next: Option<String>,
}

/// A listing's details, from its page: its title, its lines as the website shows them, and their
/// parts as read for an assessment ([`super::market_item`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Detail {
    pub title: String,
    pub lines: Vec<String>,
    /// The kind, material and age line: `Armor · Gold · listed 21 hours ago`.
    pub sub: String,
    pub desc: Option<String>,
    /// The appraisal's lines as written: `Armor Level: 281`, `Dyable`.
    pub props: Vec<String>,
    /// The rating chips: `Critical Damage Reduction +1`.
    pub ratings: Vec<String>,
    pub spells: Vec<String>,
    /// DreamWeave's own mods: their heading, and each as one line.
    pub mods: Vec<(String, Vec<String>)>,
    /// The card's facts: `("Wield", "Melee Defense 300, Level 180")`.
    pub facts: Vec<(String, String)>,
    /// Trade notes each and how many are left, as the page says now.
    pub price: Option<u64>,
    pub available: Option<u32>,
}

impl Detail {
    /// The card's fact `key`.
    #[must_use]
    pub fn fact(&self, key: &str) -> Option<&str> {
        self.facts
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }
}

/// One row of `/market vault`: an entry of the account's mule, numbered as the server numbers it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub number: u32,
    pub count: u32,
    pub name: String,
    /// Its listing, count and price each when listed.
    pub listed: Option<(u32, u32, u64)>,
}

/// One of the player's listings, from `/market mine`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mine {
    pub id: u32,
    pub count: u32,
    pub name: String,
    pub price: u64,
}

/// The player's listings and the account's limit.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MineList {
    pub rows: Vec<Mine>,
    pub active: u32,
    pub limit: Option<u32>,
}

/// One line of `/market history`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Deal {
    pub when: String,
    pub sold: bool,
    pub count: u32,
    pub name: String,
    pub total: u64,
    pub other: String,
}

/// What a `[MARKET]` reply was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    Search(Vec<Listing>),
    Vault(Vec<Entry>),
    Mine {
        page: u32,
        pages: u32,
        list: MineList,
    },
    History(Vec<Deal>),
    Bought(String),
    Listed(String),
    Delisted(u32),
    /// Anything else DreamWeave said: a refusal or a note.
    Said(String),
}

/// A website request: its number and address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    pub id: u64,
    pub url: String,
}

/// A website answer: its number, and the status and body or why none came.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    pub id: u64,
    pub result: Result<(u16, String), String>,
}

/// What a website request was for.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Want {
    Browse(String),
    /// The page after those shown for this query.
    More(String),
    Detail(u32),
    /// The listing's page read again just before buying.
    Check(Buy),
}

/// A buy the player confirmed: the listing, how many, and the price each they saw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Buy {
    pub id: u32,
    pub count: u32,
    pub name: String,
    pub price: u64,
    pub seller: String,
}

/// A sale the player confirmed: the mule's entry as they saw it, the price each and how many.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sale {
    /// The entry as DreamWeave named it, and as the page names it.
    pub entry: Entry,
    pub name: String,
    pub price: u64,
    /// `None` for the whole entry.
    pub count: Option<u32>,
}

/// The question up before something is bought, listed or taken down.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Confirm {
    Buy(Buy),
    Sell(Sale),
    TakeDown(Mine),
}

/// The market as read this login, and the page's choices.
#[derive(Debug, Default)]
pub struct Market {
    pub view: usize,
    /// The words typed, and the words searched for (Search or Enter).
    pub search_text: String,
    pub query_text: String,
    pub kind: usize,
    pub sort: usize,
    /// Which of the Kind and Sort lists is open.
    pub open_list: Option<usize>,
    pub list_top: usize,
    pub browse: Option<Browse>,
    /// Why the website could not be read, the last time it was tried.
    pub site_error: Option<String>,
    /// The query the rows are for, and when it was read.
    read_query: Option<String>,
    read_at: Option<f64>,
    asked_query: Option<String>,
    asked_at: Option<f64>,
    pub scroll: f32,
    /// The listing chosen, and how many to buy.
    pub chosen: Option<u32>,
    pub buy_count: String,
    /// What a website request is out for, by number.
    flying: HashMap<u64, Want>,
    /// The requests for the website this frame.
    pub outbox: Vec<Call>,
    pub details: HashMap<u32, Detail>,
    /// Each listing's details as an item's in a pack, made once from its page.
    pub panels: HashMap<
        u32,
        (
            String,
            crate::ui::panels::item_tip::Lines,
            Vec<crate::ui::panels::item_tip::Lines>,
        ),
    >,
    /// The game's spells by name, once read from its data.
    pub spells: Option<std::sync::Arc<super::market_item::Spells>>,
    failed: HashSet<u32>,
    /// The listing the pointer rests on and since when; the one whose details show.
    resting: Option<(u32, f64)>,
    pub hovered: Option<u32>,
    pub vault: Option<Vec<Entry>>,
    pub sell_chosen: Option<u32>,
    pub price_text: String,
    pub sell_count_text: String,
    pub mine: Option<MineList>,
    /// `/market mine`'s next page to read, while more are coming.
    pub mine_next: Option<u32>,
    mine_gathering: Vec<Mine>,
    pub history: Option<Vec<Deal>>,
    /// The `/market search` words to send when the website could not be read.
    pub game_search: Option<String>,
    /// A confirmed buy waiting for the game's search to show its price again.
    game_check: Option<Buy>,
    pub confirm: Option<Confirm>,
    /// A confirmed sale waiting for the mule to be read again, to be sure it is the same entry.
    pub selling: Option<Sale>,
    /// When `/market vault` was last sent, how many times it was tried again while DreamWeave
    /// loaded the mule, and when it is tried next.
    vault_asked: Option<f64>,
    vault_tries: u32,
    vault_retry_at: Option<f64>,
    /// The player's commands to send.
    pub queue: std::collections::VecDeque<String>,
    last_said: Option<f64>,
    /// DreamWeave's last answer to the page, and whether it refused.
    pub said: Option<(String, bool)>,
    /// What changed and wants reading again.
    pub stale_mine: bool,
    pub stale_vault: bool,
    /// A sale or purchase was announced since the window last looked.
    pub traded: bool,
    /// The page or one of its views showed: what it shows is read on the next frame.
    pub shown_pending: bool,
    pub controls: Vec<(String, crate::draw::Rect)>,
}

/// The shortest time between two of the player's `/market` commands, in seconds: DreamWeave
/// takes one a second, shared with the bank's.
pub const SAY_GAP: f64 = 1.5;

/// While DreamWeave loads the mule, `/market vault` is asked again this many times, this far apart.
pub const VAULT_TRIES: u32 = 3;
pub const VAULT_RETRY: f64 = 5.0;

/// The weenie class DreamWeave names an unnamed stack of its vault by: `Item 44769`.
#[must_use]
pub fn unnamed(name: &str) -> Option<u32> {
    name.strip_prefix("Item ")?.parse().ok()
}

/// Whether `text` says the account's mule is not loaded on the server yet: the market's
/// `A vault is unavailable` (which it also says while one loads) or the vault's own words.
#[must_use]
pub fn vault_loading(text: &str) -> bool {
    text.starts_with("A vault is unavailable")
        || text.starts_with("Your vault is unavailable")
        || text.starts_with("Your vault is still loading")
}

impl Market {
    /// The Browse query for the page's search, kind and order.
    #[must_use]
    pub fn query(&self) -> String {
        let mut q = String::from("/Browse?");
        let text = self.query_text.trim();
        if !text.is_empty() {
            q.push_str("Query.Text=");
            q.push_str(&encode(text));
            q.push('&');
        }
        if let Some((_, t)) = KINDS.get(self.kind).filter(|(_, t)| *t != 0) {
            q.push_str(&format!("Query.ItemType={t}&"));
        }
        q.push_str(match self.sort {
            1 => "Query.SortBy=price&Query.Descending=False",
            2 => "Query.SortBy=price&Query.Descending=True",
            _ => "Query.SortBy=newest&Query.Descending=True",
        });
        q
    }

    fn send(&mut self, want: Want, path: &str) {
        // Numbered across logins, so an answer to a request from before is never taken for one now.
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.flying.insert(id, want);
        self.outbox.push(Call {
            id,
            url: format!("{SITE}{path}"),
        });
    }

    /// Whether a Browse read is out.
    #[must_use]
    pub fn browsing(&self) -> bool {
        self.flying
            .values()
            .any(|w| matches!(w, Want::Browse(_) | Want::More(_)))
    }

    /// Whether a buy is being checked.
    #[must_use]
    pub fn checking(&self) -> bool {
        self.game_check.is_some() || self.flying.values().any(|w| matches!(w, Want::Check(_)))
    }

    /// Whether any website request is out.
    #[must_use]
    pub fn pending(&self) -> usize {
        self.flying.len()
    }

    /// Read the listings for the page's choices at `now`: at once when `force` (Refresh, a new
    /// search), else only when what is shown is for another query or old. Never more than one
    /// at a time, nor closer together than [`BROWSE_GAP`].
    pub fn read(&mut self, now: f64, force: bool) {
        let q = self.query();
        if self.browsing() || self.asked_at.is_some_and(|t| now - t < BROWSE_GAP) {
            return;
        }
        let fresh = self.read_query.as_deref() == Some(q.as_str())
            && self.read_at.is_some_and(|t| now - t < BROWSE_FRESH);
        if fresh && !force {
            return;
        }
        self.asked_at = Some(now);
        self.asked_query = Some(q.clone());
        self.send(Want::Browse(q.clone()), &q);
    }

    /// Whether the website has a page after those shown that can be read at `now`.
    #[must_use]
    pub fn more_ready(&self, now: f64) -> bool {
        !self.browsing() && self.asked_at.is_none_or(|t| now - t >= BROWSE_GAP)
    }

    /// Read the website's next page of the listings shown, which joins them.
    pub fn read_more(&mut self, now: f64) {
        let next = self.browse.as_ref().and_then(|b| b.next.clone());
        if let (Some(path), Some(q), true) = (next, self.read_query.clone(), self.more_ready(now)) {
            self.asked_at = Some(now);
            self.send(Want::More(q), &path);
        }
    }

    /// Search for the words typed.
    pub fn search(&mut self) {
        self.query_text = self.search_text.trim().to_owned();
    }

    /// Read again when the search, kind or order changed from what was last asked for, once the
    /// wait allows.
    pub fn follow_query(&mut self, now: f64) {
        if self.asked_query.as_deref() != Some(self.query().as_str()) {
            self.read(now, true);
        }
    }

    /// The pointer rests on listing `id` this frame at `now` (or on none): its details are read
    /// once it has rested a moment, one at a time, once a login.
    pub fn rest_on(&mut self, id: Option<u32>, now: f64) {
        let Some(id) = id else {
            self.resting = None;
            return;
        };
        match self.resting {
            Some((r, _)) if r == id => {}
            _ => self.resting = Some((id, now)),
        }
        let rested = self.resting.is_some_and(|(_, t)| now - t >= HOVER_REST);
        let asked = self.flying.values().any(|w| matches!(w, Want::Detail(_)));
        if rested && !asked && !self.details.contains_key(&id) && !self.failed.contains(&id) {
            self.send(Want::Detail(id), &format!("/Listing?id={id}&Partial=1"));
        }
    }

    /// Whether listing `id`'s details are being read.
    #[must_use]
    pub fn reading_detail(&self, id: u32) -> bool {
        self.flying.values().any(|w| *w == Want::Detail(id))
    }

    /// Whether listing `id`'s details could not be read.
    #[must_use]
    pub fn detail_failed(&self, id: u32) -> bool {
        self.failed.contains(&id)
    }

    /// The player confirmed `buy`: its page is read again, and the buy goes only if the price
    /// and what is left still allow it.
    pub fn buy(&mut self, buy: Buy) {
        self.said = Some(("Verifying the purchase price.".to_owned(), false));
        // Without the website, the game's own search checks it.
        if self
            .browse
            .as_ref()
            .is_some_and(|b| b.source == Source::Game)
        {
            self.game_search = Some(buy.name.clone());
            self.game_check = Some(buy);
            return;
        }
        let path = format!("/Listing?id={}&Partial=1", buy.id);
        self.send(Want::Check(buy), &path);
    }

    /// The listings a check found, for `buy`: it goes only if its price and what is left still
    /// allow it.
    fn checked(&mut self, buy: &Buy, now: Option<(u64, u32)>) {
        match now {
            Some((p, left)) if p == buy.price && left >= buy.count => {
                self.say(format!("/market buy {} {}", buy.id, buy.count));
                self.said = Some((format!("Buying {} {}.", buy.count, buy.name), false));
            }
            Some((p, _)) if p != buy.price => {
                self.said = Some((
                    format!(
                        "The price of {} changed to {} trade notes each. The purchase was canceled.",
                        buy.name,
                        thousands(p)
                    ),
                    true,
                ));
                self.read_at = None;
            }
            Some((_, left)) => {
                self.said = Some((
                    format!(
                        "Only {left} {} remain. The purchase was canceled.",
                        buy.name
                    ),
                    true,
                ));
            }
            None => {
                self.said = Some((
                    format!(
                        "The listing for {} could not be verified. It may have sold. The purchase was canceled.",
                        buy.name
                    ),
                    true,
                ));
                self.read_at = None;
            }
        }
    }

    /// A website answer at `now`.
    pub fn answer(&mut self, a: Answer, now: f64) {
        let Some(want) = self.flying.remove(&a.id) else {
            return;
        };
        let body = match a.result {
            Ok((200, body)) => Ok(body),
            Ok((429, _)) => Err("The market website is busy. Try again shortly.".to_owned()),
            Ok((status, _)) => Err(format!("The market website returned an error ({status}).")),
            Err(_) => Err("The market website could not be reached.".to_owned()),
        };
        match want {
            Want::Browse(q) => match body.as_deref().ok().and_then(browse_page) {
                Some(b) => {
                    self.browse = Some(b);
                    self.read_query = Some(q);
                    self.read_at = Some(now);
                    self.site_error = None;
                    self.game_search = None;
                }
                None => {
                    let why = body
                        .err()
                        .unwrap_or_else(|| "The market page could not be read.".to_owned());
                    self.site_error = Some(why);
                    // DreamWeave's own search stands in, which needs words.
                    let words = self.query_text.trim();
                    if !words.is_empty() {
                        self.game_search = Some(words.to_owned());
                    }
                }
            },
            Want::More(q) => {
                let more = body.as_deref().ok().and_then(browse_page);
                match (more, self.browse.as_mut()) {
                    (Some(more), Some(b)) if self.read_query.as_ref() == Some(&q) => {
                        // A new listing moves the others along, so one may come twice.
                        let held: HashSet<u32> = b.rows.iter().map(|l| l.id).collect();
                        let new = more.rows.into_iter().filter(|l| !held.contains(&l.id));
                        b.rows.extend(new);
                        b.total = more.total.or(b.total);
                        b.next = more.next;
                    }
                    (Some(_), _) => {}
                    (None, _) => {
                        let why = body
                            .err()
                            .unwrap_or_else(|| "The market page could not be read.".to_owned());
                        self.said = Some((why, true));
                    }
                }
            }
            Want::Detail(id) => match body.as_deref().ok().and_then(listing_page) {
                Some(d) => {
                    self.details.insert(id, d);
                }
                None => {
                    self.failed.insert(id);
                }
            },
            Want::Check(buy) => {
                let d = body.as_deref().ok().and_then(listing_page);
                if let Some(d) = &d {
                    self.details.insert(buy.id, d.clone());
                }
                let found = d.and_then(|d| Some((d.price?, d.available?)));
                self.checked(&buy, found);
            }
        }
    }

    /// Send `command` when DreamWeave's wait has passed.
    pub fn say(&mut self, command: String) {
        if !self.queue.contains(&command) {
            self.queue.push_back(command);
        }
    }

    /// The player's next `/market` command at `now`, when one may go.
    pub fn next_said(&mut self, now: f64) -> Option<String> {
        if self.last_said.is_some_and(|t| now - t < SAY_GAP) {
            return None;
        }
        let c = self.queue.pop_front()?;
        self.last_said = Some(now);
        Some(c)
    }

    /// The player confirmed `sale`: the mule is read again first, and it is listed only if its
    /// entry is still the same.
    pub fn sell(&mut self, sale: Sale) {
        self.said = Some((
            "Checking your mule's inventory before listing.".to_owned(),
            false,
        ));
        self.selling = Some(sale);
        self.stale_vault = true;
    }

    /// `/market vault` went at `now`.
    pub fn vault_sent(&mut self, now: f64) {
        self.vault_asked = Some(now);
    }

    /// Whether `/market vault` is due again at `now`, the mule having been loading.
    pub fn vault_due(&mut self, now: f64) -> bool {
        if self.vault_retry_at.is_some_and(|t| now >= t) {
            self.vault_retry_at = None;
            return true;
        }
        false
    }

    /// A `[MARKET]` message at `now`: what it says is kept.
    pub fn hear(&mut self, text: &str, now: f64) {
        if let Some(n) = notice(text) {
            // A sale or purchase changes the listings, the mule and the bank.
            self.said = Some((n, false));
            self.stale_mine = true;
            self.stale_vault = true;
            self.read_at = None;
            self.traded = true;
            return;
        }
        let Some(reply) = reply(text) else {
            return;
        };
        match reply {
            Reply::Search(rows) => {
                if let Some(buy) = self.game_check.take() {
                    let found = rows
                        .iter()
                        .find(|l| l.id == buy.id)
                        .map(|l| (l.price, l.count));
                    self.checked(&buy, found);
                }
                self.browse = Some(Browse {
                    total: None,
                    rows,
                    source: Source::Game,
                    next: None,
                });
            }
            Reply::Vault(rows) => {
                self.vault_tries = 0;
                self.vault_retry_at = None;
                if self
                    .said
                    .as_ref()
                    .is_some_and(|(t, _)| t.starts_with("DreamWeave is loading"))
                {
                    self.said = None;
                }
                if let Some(sale) = self.selling.take() {
                    let same = rows.iter().find(|e| e.number == sale.entry.number);
                    if same.is_some_and(|e| {
                        e.name == sale.entry.name
                            && e.count == sale.entry.count
                            && e.listed.is_none()
                    }) {
                        let count = sale.count.map_or_else(String::new, |c| format!(" {c}"));
                        self.say(format!(
                            "/market list {} {}{count}",
                            sale.entry.number, sale.price
                        ));
                        self.said = Some((format!("Listing {}.", sale.name), false));
                    } else {
                        self.said = Some((
                            "Your mule's inventory changed. Select the item again.".to_owned(),
                            true,
                        ));
                        self.sell_chosen = None;
                    }
                }
                self.vault = Some(rows);
            }
            Reply::Mine { page, pages, list } => {
                if page <= 1 {
                    self.mine_gathering.clear();
                }
                self.mine_gathering.extend(list.rows.iter().cloned());
                self.mine_next = (page < pages && page < MINE_PAGES).then_some(page + 1);
                let mut whole = list;
                whole.rows = self.mine_gathering.clone();
                self.mine = Some(whole);
            }
            Reply::History(rows) => self.history = Some(rows),
            Reply::Bought(t) | Reply::Listed(t) => {
                self.said = Some((t, false));
                self.stale_mine = true;
                self.stale_vault = true;
                self.read_at = None;
            }
            Reply::Delisted(id) => {
                self.said = Some((format!("Listing {id} was removed."), false));
                if let Some(m) = self.mine.as_mut() {
                    m.rows.retain(|r| r.id != id);
                }
                self.stale_mine = true;
                self.stale_vault = true;
                self.read_at = None;
            }
            Reply::Said(t)
                if vault_loading(&t)
                    && self.vault_asked.is_some_and(|a| now - a < GIVE_UP + 2.0) =>
            {
                self.vault_asked = None;
                if self.vault_tries < VAULT_TRIES {
                    self.vault_tries += 1;
                    self.vault_retry_at = Some(now + VAULT_RETRY);
                    self.said = Some((
                        "DreamWeave is loading your mule. Retrying shortly.".to_owned(),
                        false,
                    ));
                } else {
                    self.vault_tries = 0;
                    self.selling = None;
                    self.said = Some((
                        "DreamWeave could not load your mule. Summon your mule and select Read Again."
                            .to_owned(),
                        true,
                    ));
                }
            }
            Reply::Said(t) => {
                let refused =
                    !t.starts_with("You have no ") && !t.starts_with("Your vault is empty");
                if refused {
                    self.selling = None;
                    if let Some(buy) = self.game_check.take() {
                        self.checked(&buy, None);
                    }
                }
                self.said = Some((t, refused));
            }
        }
    }

    /// The chosen listing among those shown.
    #[must_use]
    pub fn chosen_listing(&self) -> Option<&Listing> {
        let id = self.chosen?;
        self.browse.as_ref()?.rows.iter().find(|l| l.id == id)
    }

    /// The rows shown: those read, filtered by name and kind where the website could not do it.
    #[must_use]
    pub fn shown(&self) -> Vec<Listing> {
        let Some(b) = &self.browse else {
            return Vec::new();
        };
        let mut rows = b.rows.clone();
        if b.source == Source::Game {
            let words = self.query_text.trim().to_lowercase();
            rows.retain(|l| words.is_empty() || l.name.to_lowercase().contains(&words));
            match self.sort {
                1 => rows.sort_by_key(|l| (l.price, l.id)),
                2 => rows.sort_by_key(|l| (std::cmp::Reverse(l.price), l.id)),
                _ => rows.sort_by_key(|l| std::cmp::Reverse(l.id)),
            }
        }
        rows
    }
}

/// A kind as the website names it, as the page names it.
#[must_use]
pub fn kind_name(site: &str) -> String {
    match site {
        "MeleeWeapon" => "Melee Weapon".to_owned(),
        "MissileWeapon" => "Missile Weapon".to_owned(),
        "SpellComponents" => "Spell Component".to_owned(),
        "TinkeringMaterial" => "Salvage".to_owned(),
        "CraftAlchemyIntermediate" => "Alchemy".to_owned(),
        "CraftFletchingIntermediate" => "Fletching".to_owned(),
        "Writable" => "Book or Paper".to_owned(),
        "Misc" => "Other".to_owned(),
        s => spaced(s),
    }
}

/// The item type bit of a kind as the website names it, 0 when unknown.
#[must_use]
pub fn item_type(site: &str) -> u32 {
    const TYPES: [&str; 31] = [
        "MeleeWeapon",
        "Armor",
        "Clothing",
        "Jewelry",
        "Creature",
        "Food",
        "Money",
        "Misc",
        "MissileWeapon",
        "Container",
        "Useless",
        "Gem",
        "SpellComponents",
        "Writable",
        "Key",
        "Caster",
        "Portal",
        "Lockable",
        "PromissoryNote",
        "ManaStone",
        "Service",
        "MagicWieldable",
        "CraftCookingBase",
        "CraftAlchemyBase",
        "",
        "CraftFletchingBase",
        "CraftAlchemyIntermediate",
        "CraftFletchingIntermediate",
        "LifeStone",
        "TinkeringTool",
        "TinkeringMaterial",
    ];
    TYPES
        .iter()
        .position(|t| !t.is_empty() && *t == site)
        .map_or(0, |i| 1 << i)
}

impl Listing {
    /// The listing as an item, for its picture as the game's item lists compose it.
    #[must_use]
    pub fn item(&self) -> crate::ui::game::Item {
        use pyreal_primitives::DataId;
        crate::ui::game::Item {
            id: pyreal_primitives::ObjectId(self.id),
            name: self.name.clone(),
            ac_icon: self.icon,
            underlay: self.underlay,
            overlay: self.overlay,
            decoration: self
                .icon
                .map(|icon| pyreal_client_contract::view::SlotDecoration {
                    icon_id: icon,
                    obj_type: item_type(&self.kind),
                    effects: u32::from(self.magical),
                    icon_underlay_id: self.underlay.map(DataId),
                    icon_overlay_id: self.overlay.map(DataId),
                    ..pyreal_client_contract::view::SlotDecoration::default()
                }),
            ..crate::ui::game::Item::default()
        }
    }
}

/// `n` with thousands' commas.
#[must_use]
pub fn thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// `text` for a web address's query.
#[must_use]
pub fn encode(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// `html`'s text: its tags gone, its entities read and its spaces closed up.
#[must_use]
pub fn text_of(html: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for c in html.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => {
                in_tag = false;
                out.push(' ');
            }
            c if !in_tag => out.push(c),
            _ => {}
        }
    }
    let decoded = entities(&out);
    decoded.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn entities(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest.find(';').filter(|e| *e <= 10);
        let decoded = end.and_then(|e| {
            let name = &rest[1..e];
            let c = match name {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" => Some(' '),
                n if n.starts_with("#x") || n.starts_with("#X") => u32::from_str_radix(&n[2..], 16)
                    .ok()
                    .and_then(char::from_u32),
                n if n.starts_with('#') => n[1..].parse().ok().and_then(char::from_u32),
                _ => None,
            };
            c.map(|c| (c, e))
        });
        match decoded {
            Some((c, e)) => {
                out.push(c);
                rest = &rest[e + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// The part of `s` after `start` and before the next `end`.
fn between<'a>(s: &'a str, start: &str, end: &str) -> Option<&'a str> {
    let i = s.find(start)? + start.len();
    let j = s[i..].find(end)?;
    Some(&s[i..i + j])
}

/// The dat id of the picture whose layer is `class` in an icon's markup:
/// `class="icon-layer icon-base" src="/icons/0x06006C9A_p14.png"`.
fn icon_of(html: &str, class: &str) -> Option<u32> {
    let at = html.find(class)?;
    let hex = between(&html[at..], "/icons/0x", ".png")?;
    u32::from_str_radix(hex.get(..8)?, 16).ok()
}

/// The cells of a table row: each `<td ...>`'s attributes and its markup.
fn cells(row: &str) -> Vec<(&str, &str)> {
    let mut out = Vec::new();
    let mut rest = row;
    while let Some(i) = rest.find("<td") {
        let after = &rest[i + 3..];
        let Some(close) = after.find('>') else {
            break;
        };
        let attrs = &after[..close];
        let inner_all = &after[close + 1..];
        let end = inner_all.find("</td>").unwrap_or(inner_all.len());
        out.push((attrs, &inner_all[..end]));
        rest = &inner_all[end..];
    }
    out
}

fn whole(text: &str) -> Option<u64> {
    number(text.trim()).and_then(|n| u64::try_from(n).ok())
}

/// A price as the website writes it: trade notes, or `Free`.
fn price_of(text: &str) -> Option<u64> {
    if text.trim().eq_ignore_ascii_case("free") {
        return Some(0);
    }
    whole(text)
}

/// A name the website runs together, spaced: `ArmoredilloHide` is `Armoredillo Hide`.
#[must_use]
pub fn spaced(name: &str) -> String {
    let mut out = String::new();
    let mut prev: Option<char> = None;
    for c in name.chars() {
        if c.is_uppercase() && prev.is_some_and(char::is_lowercase) {
            out.push(' ');
        }
        out.push(c);
        prev = Some(c);
    }
    out
}

/// A Browse page's rows and count, when it is one.
#[must_use]
pub fn browse_page(html: &str) -> Option<Browse> {
    if !html.contains("class=\"listings\"") && !html.contains("id=\"browse-results\"") {
        return None;
    }
    let total = between(html, "id=\"browse-count\"", "</span>")
        .and_then(|s| s.split_once('>'))
        .map(|(_, t)| text_of(t))
        .and_then(|t| {
            let n: String = t
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == ',')
                .collect();
            whole(&n)
        })
        .and_then(|n| u32::try_from(n).ok());
    let mut rows = Vec::new();
    for chunk in html.split("<tr class=\"row-link\"").skip(1) {
        let row = chunk.split("</tr>").next().unwrap_or(chunk);
        if let Some(l) = browse_row(row) {
            rows.push(l);
        }
    }
    Some(Browse {
        rows,
        total,
        source: Source::Website,
        next: next_page(html),
    })
}

/// The address of a Browse page's next one, from its pager's link; only one of the website's own
/// Browse pages is taken.
fn next_page(html: &str) -> Option<String> {
    let nav = html
        .split("<nav")
        .skip(1)
        .map(|n| n.split("</nav>").next().unwrap_or(n))
        .find(|n| n.split('>').next().is_some_and(|tag| tag.contains("pager")))?;
    let link = nav
        .split("<a")
        .skip(1)
        .map(|a| a.split('>').next().unwrap_or(a))
        .find(|a| a.contains("rel=\"next\""))?;
    let href = between(link, "href=\"", "\"")?.replace("&amp;", "&");
    let query = href
        .strip_prefix(SITE)
        .unwrap_or(&href)
        .trim_start_matches("/Browse")
        .strip_prefix('?')?;
    let plain = |c: char| c.is_ascii_graphic() && !matches!(c, '"' | '<' | '>' | '#');
    query.chars().all(plain).then(|| format!("/Browse?{query}"))
}

fn browse_row(row: &str) -> Option<Listing> {
    let id = between(row, "/Listing?id=", "\"")?.parse().ok()?;
    let c = cells(row);
    let cell = |i: usize| c.get(i).map_or_else(String::new, |(_, m)| text_of(m));
    let name_cell = c.get(1)?.1;
    let name = between(name_cell, "class=\"row-name\"", "</a>")
        .and_then(|s| s.split_once('>'))
        .map(|(_, t)| text_of(t))?;
    let sub = between(name_cell, "class=\"row-sub\">", "</div>")
        .map(text_of)
        .unwrap_or_default();
    let mut parts = sub.split('\u{b7}').map(str::trim);
    let kind = parts.next().unwrap_or_default().to_owned();
    let material = parts.next().unwrap_or_default().to_owned();
    let icon_cell = c.first().map_or("", |(_, m)| m);
    Some(Listing {
        id,
        name,
        kind,
        material,
        icon: icon_of(icon_cell, "icon-base"),
        plate: icon_of(icon_cell, "icon-plate"),
        underlay: icon_of(icon_cell, "icon-underlay"),
        overlay: icon_of(icon_cell, "icon-overlay"),
        magical: icon_cell.contains("icon-glow--magical"),
        workmanship: cell(2),
        level: cell(3).parse().ok(),
        arcane: cell(4).parse().ok(),
        summary: cell(5),
        count: whole(&cell(6))
            .and_then(|n| u32::try_from(n).ok())
            .unwrap_or(1),
        price: price_of(&cell(7))?,
        seller: cell(8),
    })
}

/// A Listing page's details, when it is one.
#[must_use]
pub fn listing_page(html: &str) -> Option<Detail> {
    if !html.contains("data-detail=\"listing\"") {
        return None;
    }
    let li = |part: &str| -> Vec<String> {
        part.split("<li")
            .skip(1)
            .filter_map(|s| s.split_once('>'))
            .map(|(_, t)| text_of(t.split("</li>").next().unwrap_or(t)))
            .filter(|t| !t.is_empty())
            .collect()
    };
    let mut d = Detail {
        title: between(html, "<h1>", "</h1>").map(text_of)?,
        sub: between(html, "class=\"detail-sub\">", "</div>")
            .map(text_of)
            .unwrap_or_default(),
        desc: between(html, "class=\"item-desc\">", "</p>").map(text_of),
        ..Detail::default()
    };
    if let Some(app) = between(html, "class=\"appraisal\"", "class=\"detail-aside\"") {
        // One list, or two side by side.
        for list in app.split("class=\"panel-lines\"").skip(1) {
            d.props
                .extend(li(list.split("</ul>").next().unwrap_or(list)));
        }
        if let Some(r) = between(app, "class=\"appraisal-rating-row\"", "</ul>") {
            d.ratings = li(r);
        }
        if let Some(s) = between(app, "class=\"appraisal-spells\"", "</div>") {
            d.spells = li(s);
        }
        for part in app.split("class=\"appraisal-mods\"").skip(1) {
            let part = part.split("</ul>").next().unwrap_or(part);
            let head = between(part, "class=\"mods-heading\">", "</h2>")
                .map(text_of)
                .unwrap_or_default();
            let mods = part
                .split("<li")
                .skip(1)
                .map(|m| {
                    let get = |c: &str| {
                        between(m, &format!("class=\"{c}"), "</span>")
                            .and_then(|s| s.split_once('>'))
                            .map(|(_, t)| text_of(t))
                            .unwrap_or_default()
                    };
                    let (name, badge, effect) =
                        (get("mod-name"), get("mod-badge"), get("mod-effect"));
                    match (badge.is_empty(), effect.is_empty()) {
                        (true, true) => name,
                        (true, false) => format!("{name}: {effect}"),
                        (false, true) => format!("{name} ({badge})"),
                        (false, false) => format!("{name} ({badge}): {effect}"),
                    }
                })
                .filter(|m| !m.is_empty())
                .collect();
            d.mods.push((head, mods));
        }
    }
    if let Some(facts) = between(html, "class=\"item-facts\"", "</dl>") {
        let mut key = String::new();
        for part in facts.split('<').skip(1) {
            let Some((tag, text)) = part.split_once('>') else {
                continue;
            };
            let t = text_of(text);
            if tag.starts_with("dt") {
                key = t;
            } else if tag.starts_with("dd") {
                match key.as_str() {
                    "Price" => d.price = t.split_whitespace().next().and_then(price_of),
                    "Available" => d.available = whole(&t).and_then(|n| u32::try_from(n).ok()),
                    _ => {}
                }
                d.facts.push((key.clone(), t));
            }
        }
    }
    // The website's own lines, for when the game's cannot be made.
    let mut lines = vec![d.sub.clone()];
    lines.extend(d.desc.clone());
    if !d.props.is_empty() {
        lines.push(String::new());
        lines.extend(d.props.iter().cloned());
    }
    if !d.ratings.is_empty() {
        lines.push(String::new());
        lines.push(format!("Ratings: {}", d.ratings.join(", ")));
    }
    if !d.spells.is_empty() {
        lines.push(String::new());
        lines.push("Spells:".to_owned());
        lines.extend(d.spells.iter().cloned());
    }
    for (head, mods) in &d.mods {
        lines.push(String::new());
        lines.push(format!("{head}:"));
        lines.extend(mods.iter().cloned());
    }
    d.lines = lines;
    Some(d)
}

static SEARCH_ROW: LazyLock<Regex> =
    LazyLock::new(|| re(r"^#(\d+)\s+(\d+) x (.+?)\s{2,}([\d,]+) MMD each\s+\((.+)\)\s*$"));
static MINE_HEAD: LazyLock<Regex> = LazyLock::new(|| {
    re(r"^Your listings \(page (\d+) of (\d+), ([\d,]+) active, limit ([\d,]+)\):$")
});
static MINE_ROW: LazyLock<Regex> =
    LazyLock::new(|| re(r"^#(\d+)\s+(\d+) x (.+?)\s{2,}([\d,]+) MMD each\s*$"));
static VAULT_ROW: LazyLock<Regex> = LazyLock::new(|| {
    re(r"^(\d+)\. (\d+) x (.+?)(?:\s{2}\[listed #(\d+), (\d+) at ([\d,]+) MMD\])?\s*$")
});
static HISTORY_ROW: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^(\d{4}-\d\d-\d\d \d\d:\d\d) (sold|bought) (\d+) x (.+) for ([\d,]+) MMD \((?:to|from) (.+?), [a-z]+, [a-z]+\)$",
    )
});
static BOUGHT: LazyLock<Regex> = LazyLock::new(|| re(r"^Bought (\d+) x (.+) for ([\d,]+) MMD\."));
static LISTED: LazyLock<Regex> =
    LazyLock::new(|| re(r"^Listed (\d+) x (.+) at ([\d,]+) MMD each\. Listing #(\d+)\.$"));
static DELISTED: LazyLock<Regex> = LazyLock::new(|| re(r"^Listing #(\d+) taken down\.$"));

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a valid pattern")
}

fn n32(s: &str) -> u32 {
    whole(s).and_then(|n| u32::try_from(n).ok()).unwrap_or(0)
}

/// DreamWeave's notice of a sale or a purchase, in plain words:
/// `[Market] Sold 2 x Iron Greaves to Ann for 10 MMD.`, `[Market] Bought ... from Ann for ...`.
#[must_use]
pub fn notice(text: &str) -> Option<String> {
    let body = text.trim().strip_prefix("[Market] ")?;
    let line = body.lines().next()?.trim();
    let (deal, price) = line.split_once(" for ")?;
    let notes = price.split_once(" MMD")?.0;
    if notes.is_empty() || !notes.chars().all(|c| c.is_ascii_digit() || c == ',') {
        return None;
    }
    let notes = if notes == "1" {
        "1 trade note".to_owned()
    } else {
        format!("{notes} trade notes")
    };
    if let Some(rest) = deal.strip_prefix("Sold ") {
        let (item, buyer) = rest.rsplit_once(" to ")?;
        let buyer = buyer.strip_suffix("'s buy order").unwrap_or(buyer);
        return Some(format!("Sold {item} to {buyer} for {notes}."));
    }
    if let Some(rest) = deal.strip_prefix("Bought ") {
        let (item, seller) = rest.rsplit_once(" from ")?;
        return Some(format!(
            "Purchased {item} from {seller} for {notes}. Check your mule's inventory."
        ));
    }
    let (seller, item) = deal.split_once(" sold ")?;
    let item = item.strip_suffix(" into your buy order")?;
    Some(format!(
        "{seller} sold {item} into your buy order for {notes}. Check your mule's inventory."
    ))
}

/// What a `[MARKET]` message `text` says, when it is one.
#[must_use]
pub fn reply(text: &str) -> Option<Reply> {
    let body = text.trim_start().strip_prefix("[MARKET] ")?;
    let mut lines = body.lines().map(str::trim_end);
    let head = lines.next()?.trim();
    let rest: Vec<&str> = lines.map(str::trim).filter(|l| !l.is_empty()).collect();
    if head.starts_with("Listings matching '") {
        let rows = rest
            .iter()
            .filter_map(|l| SEARCH_ROW.captures(l))
            .map(|c| Listing {
                id: n32(&c[1]),
                count: n32(&c[2]),
                name: c[3].to_owned(),
                price: whole(&c[4]).unwrap_or(0),
                seller: c[5].to_owned(),
                ..Listing::default()
            })
            .collect();
        return Some(Reply::Search(rows));
    }
    if head.starts_with("Nothing listed matches '") {
        return Some(Reply::Search(Vec::new()));
    }
    if head == "Your vault:" {
        let rows = rest
            .iter()
            .filter_map(|l| VAULT_ROW.captures(l))
            .map(|c| Entry {
                number: n32(&c[1]),
                count: n32(&c[2]),
                name: c[3].to_owned(),
                listed: c
                    .get(4)
                    .map(|id| (n32(id.as_str()), n32(&c[5]), whole(&c[6]).unwrap_or(0))),
            })
            .collect();
        return Some(Reply::Vault(rows));
    }
    if head == "Your vault is empty." {
        return Some(Reply::Vault(Vec::new()));
    }
    if let Some(c) = MINE_HEAD.captures(head) {
        let rows = rest
            .iter()
            .filter_map(|l| MINE_ROW.captures(l))
            .map(|r| Mine {
                id: n32(&r[1]),
                count: n32(&r[2]),
                name: r[3].to_owned(),
                price: whole(&r[4]).unwrap_or(0),
            })
            .collect();
        return Some(Reply::Mine {
            page: n32(&c[1]),
            pages: n32(&c[2]),
            list: MineList {
                rows,
                active: n32(&c[3]),
                limit: Some(n32(&c[4])),
            },
        });
    }
    if head == "You have no active listings." {
        return Some(Reply::Mine {
            page: 1,
            pages: 1,
            list: MineList::default(),
        });
    }
    if head.starts_with("Your last ") && head.ends_with("market transaction(s):") {
        let rows = rest
            .iter()
            .filter_map(|l| HISTORY_ROW.captures(l))
            .map(|c| Deal {
                when: c[1].to_owned(),
                sold: &c[2] == "sold",
                count: n32(&c[3]),
                name: c[4].to_owned(),
                total: whole(&c[5]).unwrap_or(0),
                other: c[6].to_owned(),
            })
            .collect();
        return Some(Reply::History(rows));
    }
    if head == "You have no market history." {
        return Some(Reply::History(Vec::new()));
    }
    if let Some(c) = BOUGHT.captures(head) {
        let t = format!(
            "Purchased {} {} for {} trade notes. Check your mule's inventory.",
            &c[1], &c[2], &c[3]
        );
        return Some(Reply::Bought(t));
    }
    if let Some(c) = LISTED.captures(head) {
        let t = format!(
            "Listed {} {} at {} trade notes each. Listing ID: {}.",
            &c[1], &c[2], &c[3], &c[4]
        );
        return Some(Reply::Listed(t));
    }
    if let Some(c) = DELISTED.captures(head) {
        return Some(Reply::Delisted(n32(&c[1])));
    }
    Some(Reply::Said(head.to_owned()))
}

/// Whether `text` answers the `/market` read `which` ("search", "vault", "mine", "history"):
/// its reply, or a refusal that ends it. Always the whole answer, which is one message.
#[must_use]
pub fn answers(which: &str, text: &str) -> Option<bool> {
    let r = reply(text)?;
    let ok = matches!(
        (which, &r),
        ("search", Reply::Search(_))
            | ("vault", Reply::Vault(_))
            | ("mine", Reply::Mine { .. })
            | ("history", Reply::History(_))
            | (_, Reply::Said(_))
    );
    ok.then_some(true)
}

/// The pyreals in the bank in trade notes, from the bank's `Pyreals ...: 1,234 (4.9 MMD)`.
#[must_use]
pub fn banked(balances: &[(String, String)]) -> Option<String> {
    let (_, v) = balances.iter().find(|(n, _)| n.starts_with("Pyreals"))?;
    let inside = between(v, "(", " MMD)")?;
    Some(inside.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Browse page and a Listing page made in the website's shape (two rows and the count;
    /// the first row's appraisal), shared with the window's tests.
    pub const BROWSE: &str = include_str!("../../../../tests/cpu/windows/market-browse.html");
    pub const LISTING: &str = include_str!("../../../../tests/cpu/windows/market-listing.html");

    #[test]
    fn the_website_s_next_page_joins_the_listings_shown() {
        let pager = |to: &str| {
            format!(
                "{BROWSE}<nav class=\"pager\"><a href=\"/Browse?Page=1\" rel=\"prev\">Back</a>\
                 <a href=\"{to}\" rel=\"next\">Next</a></nav>"
            )
        };
        let next = |html: &str| browse_page(html).expect("a page").next;
        assert_eq!(next(BROWSE), None, "no pager, no more");
        assert_eq!(
            next(&pager("/Browse?Query.Text=ring&amp;Query.Page=2")).as_deref(),
            Some("/Browse?Query.Text=ring&Query.Page=2")
        );
        assert_eq!(
            next(&pager("https://elsewhere.example/Browse?Page=2")),
            None
        );
        assert_eq!(next(&pager("/Account?Page=2")), None);
        let mut m = Market::default();
        m.read(0.0, true);
        let answer = |m: &mut Market, body: String, now: f64| {
            let call = m.outbox.pop().expect("a request");
            let result = Ok((200, body));
            m.answer(
                Answer {
                    id: call.id,
                    result,
                },
                now,
            );
            call.url
        };
        answer(&mut m, pager("/Browse?Query.Page=2"), 1.0);
        let shown = m.browse.as_ref().expect("a page").rows.len();
        m.read_more(2.0);
        assert!(m.outbox.is_empty(), "the wait between two reads holds");
        m.read_more(BROWSE_GAP + 1.0);
        // The second page repeats one listing and has one of its own.
        let second = BROWSE.replace("/Listing?id=7558", "/Listing?id=990001");
        let url = answer(&mut m, second, 9.0);
        assert_eq!(url, format!("{SITE}/Browse?Query.Page=2"));
        let b = m.browse.as_ref().expect("a page");
        assert_eq!((b.rows.len(), b.next.clone()), (shown + 1, None));
    }

    #[test]
    fn a_browse_page_reads_each_listing_s_number_name_kind_picture_price_and_seller() {
        let b = browse_page(BROWSE).expect("a Browse page");
        assert_eq!(b.total, Some(1_804));
        assert_eq!(b.rows.len(), 2);
        let g = &b.rows[0];
        assert_eq!(
            (g.id, g.name.as_str(), g.kind.as_str()),
            (7558, "Haebrean Greaves", "Armor")
        );
        assert_eq!(
            (g.material.as_str(), g.icon, g.plate),
            ("Gold", Some(0x0600_6C9A), Some(0x0600_11CF))
        );
        assert_eq!(
            (g.level, g.arcane, g.summary.as_str()),
            (Some(180), Some(388), "AL 281")
        );
        assert_eq!((g.count, g.price, g.seller.as_str()), (1, 5, "Borin"));
        let s = &b.rows[1];
        assert_eq!(s.name, "Salvaged Steel & Iron");
        assert_eq!(
            (s.kind.as_str(), s.material.as_str()),
            ("TinkeringMaterial", "")
        );
        assert_eq!((s.count, s.price, s.level), (12, 1_250, None));
        assert_eq!(s.seller, "Ann's Mule");
        assert_eq!(kind_name(&s.kind), "Salvage");
        assert_eq!(spaced("ArmoredilloHide"), "Armoredillo Hide");
        assert!(g.magical && !s.magical);
        assert_eq!(
            (item_type("Armor"), item_type("TinkeringMaterial")),
            (2, 1 << 30)
        );
        let d = g.item().decoration.expect("a picture");
        assert_eq!((d.icon_id, d.obj_type, d.effects), (0x0600_6C9A, 2, 1));
        let free = BROWSE.replace(
            r#"<td class="price">5</td>"#,
            r#"<td class="price">Free</td>"#,
        );
        assert_eq!(
            browse_page(&free).expect("a page").rows[0].price,
            0,
            "a free listing"
        );
        assert!(
            browse_page("<html>Sign in</html>").is_none(),
            "not a Browse page"
        );
    }

    #[test]
    fn a_listing_page_reads_its_appraisal_and_the_price_it_has_now() {
        let d = listing_page(LISTING).expect("a Listing page");
        assert_eq!(d.title, "Haebrean Greaves");
        assert_eq!(d.lines[0], "Armor \u{b7} Gold \u{b7} listed 21 hours ago");
        assert_eq!(d.lines[1], "Haebrean Greaves of Quickness");
        assert!(d.lines.contains(&"Armor Level: 281".to_owned()));
        assert!(d
            .lines
            .contains(&"Ratings: Critical Damage Reduction +1".to_owned()));
        let spells = d.lines.iter().position(|l| l == "Spells:").expect("spells");
        assert_eq!(d.lines[spells + 2], "Astyrrian's Bane");
        assert_eq!((d.price, d.available), (Some(5), Some(1)));
    }

    #[test]
    fn dreamweave_s_market_replies_are_read() {
        let search = "[MARKET] Listings matching 'greaves':\n#7558  1 x Haebrean Greaves  5 MMD each  (Borin)\n#7560  3 x Iron Greaves  1,000 MMD each  (Ann Smith)\nUse /market buy <listing#> [count].";
        let Some(Reply::Search(rows)) = reply(search) else {
            panic!("a search");
        };
        assert_eq!(rows.len(), 2);
        assert_eq!((rows[1].id, rows[1].count, rows[1].price), (7560, 3, 1_000));
        assert_eq!(
            (rows[1].name.as_str(), rows[1].seller.as_str()),
            ("Iron Greaves", "Ann Smith")
        );
        assert_eq!(
            reply("[MARKET] Nothing listed matches 'zzz'."),
            Some(Reply::Search(Vec::new()))
        );
        let vault = "[MARKET] Your vault:\n1. 12 x Salvaged Steel\n2. 1 x Haebrean Greaves  [listed #7558, 1 at 5 MMD]\nUse /market list <entry#> <price> [count] to sell one.";
        assert_eq!(
            reply(vault),
            Some(Reply::Vault(vec![
                Entry {
                    number: 1,
                    count: 12,
                    name: "Salvaged Steel".into(),
                    listed: None
                },
                Entry {
                    number: 2,
                    count: 1,
                    name: "Haebrean Greaves".into(),
                    listed: Some((7558, 1, 5))
                },
            ]))
        );
        let mine = "[MARKET] Your listings (page 1 of 2, 30 active, limit 59):\n#7558  1 x Haebrean Greaves  5 MMD each\nType /market mine 2 for more.";
        let Some(Reply::Mine { page, pages, list }) = reply(mine) else {
            panic!("the player's listings");
        };
        assert_eq!((page, pages, list.active, list.limit), (1, 2, 30, Some(59)));
        assert_eq!(list.rows[0].name, "Haebrean Greaves");
        let history = "[MARKET] Your last 2 market transaction(s):\n2026-12-20 14:03 sold 1 x Haebrean Greaves for 5 MMD (to Ann, web, completed)\n2026-12-19 09:10 bought 20 x Mana Scarab for 40 MMD (from Borin, ingame, completed)";
        let Some(Reply::History(deals)) = reply(history) else {
            panic!("the history");
        };
        assert!(deals[0].sold && !deals[1].sold);
        assert_eq!(
            (deals[1].count, deals[1].total, deals[1].other.as_str()),
            (20, 40, "Borin")
        );
        assert_eq!(
            reply("[MARKET] Bought 1 x Haebrean Greaves for 5 MMD. It is in your vault - use /mule to collect it."),
            Some(Reply::Bought("Purchased 1 Haebrean Greaves for 5 trade notes. Check your mule's inventory.".into()))
        );
        assert_eq!(
            reply("[MARKET] Listed 12 x Salvaged Steel at 3 MMD each. Listing #7600."),
            Some(Reply::Listed(
                "Listed 12 Salvaged Steel at 3 trade notes each. Listing ID: 7600.".into()
            ))
        );
        assert_eq!(
            reply("[MARKET] Listing #7600 taken down."),
            Some(Reply::Delisted(7600))
        );
        assert_eq!(
            reply("[MARKET] You do not have enough banked trade notes."),
            Some(Reply::Said(
                "You do not have enough banked trade notes.".into()
            ))
        );
        assert_eq!(
            reply("Borin says, \"[MARKET] Bought 1 x a for 1 MMD.\""),
            None
        );
        assert_eq!(answers("vault", vault), Some(true));
        assert_eq!(answers("vault", search), None);
        assert_eq!(
            answers(
                "mine",
                "[MARKET] You are using market commands too quickly."
            ),
            Some(true)
        );
    }

    #[test]
    fn the_query_carries_the_words_the_kind_and_the_order() {
        let mut m = Market::default();
        assert_eq!(
            m.query(),
            "/Browse?Query.SortBy=newest&Query.Descending=True"
        );
        m.search_text = " legendary str|quick ".into();
        assert!(m.query().contains("newest"), "not until searched");
        m.search();
        m.kind = 1;
        m.sort = 1;
        assert_eq!(
            m.query(),
            "/Browse?Query.Text=legendary%20str%7Cquick&Query.ItemType=2&Query.SortBy=price&Query.Descending=False"
        );
    }

    #[test]
    fn the_website_is_read_once_at_a_time_and_not_again_while_fresh() {
        let mut m = Market::default();
        m.read(0.0, false);
        assert_eq!(m.outbox.len(), 1);
        m.read(0.5, true);
        assert_eq!(m.outbox.len(), 1, "one at a time");
        let call = m.outbox.pop().expect("a call");
        assert!(call.url.starts_with("https://www.acdreamweave.com/Browse?"));
        m.answer(
            Answer {
                id: call.id,
                result: Ok((200, BROWSE.into())),
            },
            1.0,
        );
        assert_eq!(m.shown().len(), 2);
        m.read(10.0, false);
        assert!(m.outbox.is_empty(), "fresh");
        m.read(11.0, true);
        assert_eq!(m.outbox.len(), 1, "Refresh reads again");
        let call = m.outbox.pop().expect("a call");
        m.read(12.0, true);
        assert!(m.outbox.is_empty());
        m.answer(
            Answer {
                id: call.id,
                result: Ok((200, BROWSE.into())),
            },
            12.0,
        );
        m.read(13.0, true);
        assert!(m.outbox.is_empty(), "{BROWSE_GAP} s apart");
    }

    #[test]
    fn a_listing_s_details_are_read_after_the_pointer_rests_and_only_once() {
        let mut m = Market::default();
        m.rest_on(Some(7558), 0.0);
        assert!(m.outbox.is_empty());
        m.rest_on(Some(7558), HOVER_REST);
        let call = m.outbox.pop().expect("asked");
        assert!(call.url.ends_with("/Listing?id=7558&Partial=1"));
        m.rest_on(Some(7558), 1.0);
        assert!(m.outbox.is_empty(), "one at a time");
        m.answer(
            Answer {
                id: call.id,
                result: Ok((200, LISTING.into())),
            },
            1.0,
        );
        assert!(m.details.contains_key(&7558));
        m.rest_on(None, 1.1);
        m.rest_on(Some(7558), 2.0);
        m.rest_on(Some(7558), 3.0);
        assert!(m.outbox.is_empty(), "kept");
    }

    #[test]
    fn a_buy_goes_only_when_the_listing_s_page_still_shows_its_price() {
        let buy = Buy {
            id: 7558,
            count: 1,
            name: "Haebrean Greaves".into(),
            price: 5,
            seller: "Borin".into(),
        };
        let mut m = Market::default();
        m.buy(buy.clone());
        let call = m.outbox.pop().expect("checked first");
        assert!(m.queue.is_empty());
        m.answer(
            Answer {
                id: call.id,
                result: Ok((200, LISTING.into())),
            },
            1.0,
        );
        assert_eq!(m.next_said(1.0).as_deref(), Some("/market buy 7558 1"));
        let mut m = Market::default();
        m.buy(Buy {
            price: 4,
            ..buy.clone()
        });
        let call = m.outbox.pop().expect("checked first");
        m.answer(
            Answer {
                id: call.id,
                result: Ok((200, LISTING.into())),
            },
            1.0,
        );
        assert!(m.queue.is_empty(), "the price changed");
        assert!(m
            .said
            .as_ref()
            .is_some_and(|(t, r)| *r && t.contains("changed to 5 trade notes")));
        let mut m = Market::default();
        m.buy(Buy {
            count: 2,
            ..buy.clone()
        });
        let call = m.outbox.pop().expect("checked first");
        m.answer(
            Answer {
                id: call.id,
                result: Ok((200, LISTING.into())),
            },
            1.0,
        );
        assert!(m.queue.is_empty(), "only one left");
        let mut m = Market::default();
        m.buy(buy);
        let call = m.outbox.pop().expect("checked first");
        m.answer(
            Answer {
                id: call.id,
                result: Err("offline".into()),
            },
            1.0,
        );
        assert!(m.queue.is_empty(), "nothing is bought unchecked");
    }

    #[test]
    fn a_sale_is_listed_only_when_the_mule_s_entry_is_still_the_same() {
        let entry = Entry {
            number: 1,
            count: 12,
            name: "Salvaged Steel".into(),
            listed: None,
        };
        let mut m = Market::default();
        m.sell(Sale {
            name: entry.name.clone(),
            entry: entry.clone(),
            price: 3,
            count: None,
        });
        assert!(m.stale_vault && m.queue.is_empty());
        m.hear(
            "[MARKET] Your vault:\n1. 12 x Salvaged Steel\n2. 1 x Pyreal Mote",
            0.0,
        );
        assert_eq!(m.next_said(0.0).as_deref(), Some("/market list 1 3"));
        let mut m = Market::default();
        m.sell(Sale {
            name: entry.name.clone(),
            entry,
            price: 3,
            count: Some(5),
        });
        m.hear(
            "[MARKET] Your vault:\n1. 1 x Pyreal Mote\n2. 12 x Salvaged Steel",
            0.0,
        );
        assert!(m.queue.is_empty(), "the numbers moved");
        assert!(m.said.as_ref().is_some_and(|(_, refused)| *refused));
    }

    #[test]
    fn the_player_s_listings_are_gathered_page_by_page() {
        let mut m = Market::default();
        m.hear("[MARKET] Your listings (page 1 of 2, 26 active, limit 59):\n#1  1 x A  5 MMD each\nType /market mine 2 for more.", 0.0);
        assert_eq!(m.mine_next, Some(2));
        m.hear(
            "[MARKET] Your listings (page 2 of 2, 26 active, limit 59):\n#2  1 x B  7 MMD each",
            0.0,
        );
        assert_eq!(m.mine_next, None);
        let ids: Vec<u32> = m
            .mine
            .as_ref()
            .expect("read")
            .rows
            .iter()
            .map(|r| r.id)
            .collect();
        assert_eq!(ids, [1, 2]);
        m.hear("[MARKET] Listing #1 taken down.", 0.0);
        assert_eq!(m.mine.as_ref().expect("read").rows.len(), 1);
        assert!(m.stale_mine);
    }

    #[test]
    fn the_game_s_search_stands_in_when_the_website_cannot_be_read() {
        let mut m = Market {
            search_text: "greaves".into(),
            ..Market::default()
        };
        m.search();
        m.read(0.0, true);
        let call = m.outbox.pop().expect("a call");
        m.answer(
            Answer {
                id: call.id,
                result: Err("offline".into()),
            },
            1.0,
        );
        assert_eq!(
            m.site_error.as_deref(),
            Some("The market website could not be reached.")
        );
        assert_eq!(m.game_search.as_deref(), Some("greaves"));
        m.hear("[MARKET] Listings matching 'greaves':\n#9  1 x Iron Greaves  9 MMD each  (Ann)\n#7  1 x Bronze Greaves  2 MMD each  (Bo)", 0.0);
        m.sort = 1;
        let ids: Vec<u32> = m.shown().iter().map(|l| l.id).collect();
        assert_eq!(ids, [7, 9], "sorted by price on the page");
    }

    #[test]
    fn the_bank_s_pyreals_read_as_trade_notes() {
        let b = vec![(
            "Pyreals (shared by every character on this account)".to_owned(),
            "3,125,000 (12.5 MMD)".to_owned(),
        )];
        assert_eq!(banked(&b).as_deref(), Some("12.5"));
        assert_eq!(thousands(1_234_567), "1,234,567");
    }
    #[test]
    fn a_sale_or_purchase_announced_marks_the_listings_and_the_mule_stale() {
        assert_eq!(
            notice("[Market] Bought Frost Baton from Ann for 10 MMD. It is in your vault.")
                .as_deref(),
            Some("Purchased Frost Baton from Ann for 10 trade notes. Check your mule's inventory.")
        );
        assert_eq!(
            notice("[Market] Sold 2 x Iron Greaves to Bo the Bold for 1 MMD.").as_deref(),
            Some("Sold 2 x Iron Greaves to Bo the Bold for 1 trade note.")
        );
        assert_eq!(
            notice("[Market] Sold Iron Greaves to Ann's buy order for 1,250 MMD.").as_deref(),
            Some("Sold Iron Greaves to Ann for 1,250 trade notes.")
        );
        assert_eq!(
            notice("[Market] Ann sold Iron Greaves into your buy order for 5 MMD. It is in your vault.").as_deref(),
            Some("Ann sold Iron Greaves into your buy order for 5 trade notes. Check your mule's inventory.")
        );
        // The crier's lines and the command replies are not notices.
        assert_eq!(
            notice("[Market] Newest listing: Haebrean Greaves at 5 MMD each."),
            None
        );
        assert_eq!(notice("[MARKET] Your vault:"), None);
        let mut m = Market::default();
        m.hear("[Market] Sold Iron Greaves to Ann for 5 MMD.", 1.0);
        assert!(m.stale_mine && m.stale_vault && m.traded);
    }
}
