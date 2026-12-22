//! The DreamWeave window, begun as a port of RynthSuite's `RynthCore.Plugin.RynthDreamWeave`
//! (RynthServers 2026.11.28.1) and now apart from RynthSuite, in the client's own look, shown only
//! on DreamWeave whether RynthSuite is on or not: an overview, the quests,
//! the class abilities, the bank, the account vault ([`mule`]), the market ([`market`]), the
//! leaderboards and the
//! server's commands ([`native`]). Each
//! is read from what DreamWeave sends: its chat lines as they come, and a command's reply asked
//! for quietly (on a timer, when a page opens, or after something that changes it).
//!
//! A session is on DreamWeave when Pyreal's list of known servers names its host or its world
//! ([`GameState::server_id`]). The character panel's experience past level 275 is
//! [`xp::past_table`], applied as the game state is taken.

pub mod abilities;
pub mod bank;
pub mod boards;
pub mod cache;
pub mod catalog;
pub mod guide;
pub mod links;
pub mod market;
pub mod market_item;
pub mod mule;
pub mod native;
pub mod quests;
pub mod server;
pub mod web;
pub mod xp;
pub mod xp_bonus;

use std::collections::VecDeque;

use pyreal_client_contract::UiRequest;

use super::{WindowId, Windows};
use crate::draw::Rect;
use crate::ui::game::{ChatLine, GameState};
use crate::ui::kit::Ctx;
use crate::ui::paint::Painter;
use crate::ui::quiet::Ask;
use crate::ui::Outcome;

/// The class trainers' vendor currency: the character's available class ability points.
pub const CLASS_ABILITY_POINT: u32 = 1_001_010;

/// DreamWeave's id in Pyreal's list of known servers.
pub const ID: &str = "dreamweave";

/// The shortest time between two of the window's commands, in seconds.
pub const GAP: f64 = 3.0;

/// The bank: first read this long after sign-in, then this often (luminance per hour).
pub const BANK_FIRST: f64 = 20.0;
pub const BANK_EVERY: f64 = 60.0;

/// The offline bonus: first read this long after sign-in, then this often.
pub const BONUS_FIRST: f64 = 35.0;
pub const BONUS_EVERY: f64 = 600.0;

/// The class ability points: first read this long after sign-in, then this often.
pub const POINTS_FIRST: f64 = 50.0;
pub const POINTS_EVERY: f64 = 600.0;

/// The boards, read slowly in the background: the first this long after sign-in, then one this
/// often, round and round; "Read all" asks the rest one this often.
pub const BOARDS_FIRST: f64 = 45.0;
pub const BOARDS_EVERY: f64 = 35.0;
pub const SWEEP_GAP: f64 = 6.0;

/// How long the quest tracker's first answer and the quest log are waited for, in seconds.
pub const QUEST_GIVE_UP: f64 = 20.0;

/// The vendor open now when it is the account's own storage.
fn account_storage(dw: &DreamWeave, state: &GameState) -> Option<pyreal_primitives::ObjectId> {
    let m = &dw.mule;
    let vendor = state.shop.as_ref()?.vendor?;
    (m.open.as_deref().is_some_and(|o| ours(state, o)) && m.open_id == Some(vendor.0))
        .then_some(vendor)
}

/// Whether the mule `owner`'s storage is the account's: the character's own or one of the
/// account's other characters'. DreamWeave keeps one mule per account.
fn ours(state: &GameState, owner: &str) -> bool {
    owner.eq_ignore_ascii_case(&state.name)
        || state
            .characters
            .iter()
            .any(|c| c.name.eq_ignore_ascii_case(owner))
}

/// Whether the session is on DreamWeave, whether its window is shown or not
/// ([`Windows::dreamweave_shown`]).
#[must_use]
pub fn on_dreamweave(state: &GameState) -> bool {
    state.server_id.as_deref() == Some(ID)
}

/// Whether a line of `chat_type` is the server's own: not a player's speech, tell, channel,
/// emote, allegiance or fellowship line, whose words another player chooses.
#[must_use]
pub const fn from_server(chat_type: u8) -> bool {
    !matches!(chat_type, 2 | 3 | 4 | 8 | 9 | 10 | 11 | 12 | 18 | 19)
}

/// Whether `line` must never be shown or saved: a website sign-in code on DreamWeave.
#[must_use]
pub fn secret(state: &GameState, line: &ChatLine) -> bool {
    on_dreamweave(state) && from_server(line.chat_type) && web::is_code_line(&line.text)
}

/// Whether `line` is DreamWeave's `[REALM]` line, which the window reads and the chat leaves out.
#[must_use]
pub fn realm_notice(state: &GameState, line: &ChatLine) -> bool {
    on_dreamweave(state) && from_server(line.chat_type) && realm_line(&line.text).is_some()
}

impl DreamWeave {
    /// The words the chat shows for `line` in place of the server's: DreamWeave's earned-stamp
    /// line told plainly ([`quests::earned_told`]).
    #[must_use]
    pub fn retold(&self, state: &GameState, line: &ChatLine) -> Option<String> {
        if !on_dreamweave(state) || !from_server(line.chat_type) {
            return None;
        }
        let e = quests::earned_line(&line.text)?;
        Some(quests::earned_told(&e, &self.quests.catalog))
    }
}

/// The realm and instance the character is in, from DreamWeave's `[REALM]` line (its `/realm`
/// reply, which it keeps stable for add-ons): `[REALM] id=1 inst=0 eph=0 name=Dereth`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Realm {
    pub id: u16,
    /// In an ephemeral instance, which `/exitinst` leaves.
    pub instance: bool,
    pub name: String,
}

/// The `[REALM]` line `text`, when it is one.
#[must_use]
pub fn realm_line(text: &str) -> Option<Realm> {
    let rest = text.trim().strip_prefix("[REALM] ")?;
    let (head, name) = rest.split_once(" name=")?;
    let field = |key: &str| {
        head.split_whitespace()
            .find_map(|w| w.strip_prefix(key))
            .and_then(|v| v.parse::<u16>().ok())
    };
    Some(Realm {
        id: field("id=")?,
        instance: field("eph=")? == 1,
        name: name.to_owned(),
    })
}

/// When each of the timed reads is next due, on the interface's clock.
#[derive(Debug, Clone, Copy, Default)]
struct Due {
    bank: f64,
    bonus: f64,
    points: f64,
    board: f64,
}

/// The window's state and what DreamWeave has said this login.
#[derive(Debug, Default)]
pub struct DreamWeave {
    pub bank: bank::Bank,
    /// The account vault, its sharing and its activity.
    pub mule: mule::Mule,
    /// The market's listings and the player's own.
    pub market: market::Market,
    pub bonus: xp_bonus::XpBonus,
    pub boards: boards::Boards,
    pub abilities: abilities::Abilities,
    /// The class abilities and their ranks.
    pub catalog: catalog::Catalog,
    /// What the window wants asked, for the HUD to send quietly one at a time.
    pub wanted: VecDeque<Ask>,
    /// The window's ask that is out, waiting for its answer.
    pub asking: Option<Ask>,
    /// The website page waiting for its code, and when it was asked.
    web_pending: Option<(usize, f64)>,
    /// What the last website button came to.
    pub web_status: String,
    /// The page shown, and each page's own choices.
    pub page: usize,
    /// The board shown, by its place in [`boards::BOARDS`].
    pub board: usize,
    pub ability_filter: usize,
    pub ability: Option<usize>,
    pub quest_view: usize,
    /// DreamWeave's quest tracker, and the last of its messages read.
    pub quests: quests::Quests,
    feed_seen: u64,
    /// The quest log's page shown and the entry chosen; the catalog's filter and quest chosen.
    pub log_page: u16,
    pub log_chosen: Option<usize>,
    pub find_filter: usize,
    pub find_chosen: Option<usize>,
    /// How far the quest lists are scrolled.
    pub quest_scroll: f32,
    /// How far the quest stamp timeline is scrolled.
    pub stamp_scroll: f32,
    /// When the catalog was last asked for.
    catalog_asked: Option<f64>,
    /// When the quest tracker was subscribed to, and the quest log last asked for.
    pub tracker_asked: Option<f64>,
    pub log_asked: Option<f64>,
    pub bank_act: usize,
    pub bank_cur: usize,
    pub amount: String,
    pub to: String,
    pub proceeds_to_bank: bool,
    /// Who the readings are for.
    who: String,
    /// When the character came into the world on DreamWeave, once the first frame saw it.
    since: Option<f64>,
    due: Due,
    /// The board the background reading asks next.
    rotation: usize,
    /// "Read all": the boards still to ask for.
    sweep: VecDeque<usize>,
    /// When the last of the window's commands went.
    last_sent: Option<f64>,
    /// The ability whose info was last asked for.
    pub info_for: Option<String>,
    /// The realm the character is in, once read; read again after every teleport.
    pub realm: Option<Realm>,
    teleporting: bool,
    /// The tooltip the window asks for this frame.
    pub tip: Option<(String, Vec<String>)>,
    /// The places drawn as links this frame, and where.
    pub links: Vec<(String, Rect)>,
    /// How far the abilities list is scrolled.
    pub ability_scroll: f32,
    /// The Ability Guide: its search, the entry chosen, how far its list and the entry are
    /// scrolled and how tall the entry was drawn.
    pub guide_search: String,
    pub guide_chosen: Option<native::guide_page::Entry>,
    pub guide_scroll: f32,
    pub guide_detail_scroll: f32,
    guide_content_h: f32,
    /// The guide works from an example skill (its value typed, and whether Specialized) rather
    /// than the character's.
    pub guide_example: bool,
    pub guide_skill: String,
    pub guide_specialized: bool,
    /// How far the Server page's commands are scrolled.
    pub command_scroll: f32,
    /// Deposit was pressed: the question before everything goes into the bank is up.
    pub deposit_asked: bool,
    /// Find Quests' order: by level (0) or experience (1), and whether high comes first.
    pub find_sort: usize,
    pub find_descending: bool,
    /// The window was open last frame, and a vendor's.
    was_open: bool,
    vendor_open: bool,
    /// Where the readings are kept for the next login.
    cache: cache::Cache,
    /// The quest catalog was asked for this login, with the hash of the one kept.
    catalog_checked: bool,
    /// The mule went to the character's backup and the readings have gone: it is taken out.
    part_clear: bool,
    /// What the runtime was last told of the account's storage: kept, and the vendor open.
    storage_told: (bool, Option<pyreal_primitives::ObjectId>),
}

impl DreamWeave {
    /// Follow the session: readings are dropped when the character changes or leaves DreamWeave,
    /// and those kept in `dir` for the new character are loaded.
    pub fn follow(&mut self, state: &GameState, dir: Option<&std::path::Path>) {
        self.follow_shown(state, dir, true);
    }

    /// [`Self::follow`], with the window `shown` (Server-Specific Interfaces): not shown, it
    /// leaves DreamWeave as if the session had.
    pub fn follow_shown(&mut self, state: &GameState, dir: Option<&std::path::Path>, shown: bool) {
        let who = if state.in_world && shown && on_dreamweave(state) {
            format!("{}|{}", state.address, state.name)
        } else {
            String::new()
        };
        // Out of a portal, where the character is is read again (an instance or not).
        if self.teleporting && !state.teleporting && !who.is_empty() && who == self.who {
            self.want(Ask::Realm);
        }
        self.teleporting = state.teleporting;
        if who != self.who {
            self.keep(state.wall, true);
            let (page, board) = (self.page, self.board);
            let part_clear = self.cache.part_sent && who.is_empty();
            let storage_told = self.storage_told;
            *self = Self {
                page,
                board,
                who,
                part_clear,
                storage_told,
                ..Self::default()
            };
            if !self.who.is_empty() {
                self.load_cache(dir, &state.address, &state.name, &state.account);
            }
        } else if !self.who.is_empty() {
            self.keep(state.wall, false);
        }
    }

    /// Whether `ask` is out or waiting to go.
    #[must_use]
    pub fn reading(&self, ask: Ask) -> bool {
        self.asking == Some(ask) || self.wanted.contains(&ask)
    }

    /// Whether the quest tracker was subscribed to and has not answered, within the wait.
    #[must_use]
    pub fn tracker_waiting(&self, now: f64) -> bool {
        self.quests.version == 0
            && !self.quests.disabled
            && self.tracker_asked.is_some_and(|t| now - t < QUEST_GIVE_UP)
    }

    /// Whether the quest log was asked for and has not come, within the wait.
    #[must_use]
    pub fn log_waiting(&self, now: f64) -> bool {
        self.quests.log.is_none() && self.log_asked.is_some_and(|t| now - t < QUEST_GIVE_UP)
    }

    /// Ask for `ask` unless it is already wanted.
    pub fn want(&mut self, ask: Ask) {
        if !self.wanted.contains(&ask) {
            self.wanted.push_back(ask);
        }
    }

    /// The next ask to send at `now`, and its command; `busy` while one of DreamWeave's is open.
    /// What the player asked for goes first, then what a timer has due.
    pub fn next_ask(&mut self, now: f64, busy: bool) -> Option<(Ask, String)> {
        if self.who.is_empty() {
            return None;
        }
        let since = *self.since.get_or_insert(now);
        if self.due.bank == 0.0 {
            self.wanted.push_back(Ask::Realm);
            self.due = Due {
                bank: since + BANK_FIRST,
                bonus: since + BONUS_FIRST,
                points: since + POINTS_FIRST,
                board: since + BOARDS_FIRST,
            };
        }
        if busy || self.last_sent.is_some_and(|t| now - t < GAP) {
            return None;
        }
        // A `/mule` read waits for DreamWeave's wait and the player's own `/mule` commands.
        let mule_ready = self.mule.ready(now) && self.mule.queue.is_empty();
        let at = self.wanted.iter().position(|a| mule_ready || !a.is_mule());
        let ask = at
            .and_then(|i| self.wanted.remove(i))
            .or_else(|| self.timed(now))?;
        self.last_sent = Some(now);
        if ask.is_mule() {
            self.mule.last = Some(now);
        }
        let command = match ask {
            Ask::AbilityInfo => format!(
                "/abilities info {}",
                self.info_for.clone().unwrap_or_default()
            ),
            Ask::MuleSearch => self
                .mule
                .search_command
                .clone()
                .unwrap_or_else(|| "/mule search".to_owned()),
            Ask::MarketSearch => format!(
                "/market search {}",
                self.market.game_search.take().unwrap_or_default()
            ),
            Ask::MarketMine => match self.market.mine_next.take() {
                Some(page) if page > 1 => format!("/market mine {page}"),
                _ => "/market mine".to_owned(),
            },
            a => a.command().to_owned(),
        };
        Some((ask, command))
    }

    /// The timed read due at `now`, its timer moved on.
    fn timed(&mut self, now: f64) -> Option<Ask> {
        if now >= self.due.bank {
            self.due.bank = now + BANK_EVERY;
            return Some(Ask::Bank);
        }
        if now >= self.due.bonus {
            self.due.bonus = now + BONUS_EVERY;
            return Some(Ask::OfflineBonus);
        }
        if now >= self.due.points {
            self.due.points = now + POINTS_EVERY;
            return Some(Ask::AbilityPoints);
        }
        if let Some(i) = self.sweep.pop_front() {
            self.due.board = now + SWEEP_GAP;
            return Some(Ask::Board(i));
        }
        if now >= self.due.board {
            self.due.board = now + BOARDS_EVERY;
            let i = self.rotation % boards::BOARDS.len();
            self.rotation = i + 1;
            return Some(Ask::Board(i));
        }
        None
    }

    /// An ask went out at `now`.
    pub fn sent(&mut self, ask: Ask, now: f64) {
        match ask {
            Ask::Board(i) => {
                if let Some(b) = boards::BOARDS.get(i) {
                    self.boards.expect(b.command, now);
                }
            }
            // A read the player asked for starts its timer again.
            Ask::Bank => self.due.bank = now + BANK_EVERY,
            Ask::OfflineBonus => self.due.bonus = now + BONUS_EVERY,
            Ask::MarketVault => self.market.vault_sent(now),
            Ask::AbilityPoints => self.due.points = now + POINTS_EVERY,
            _ => {}
        }
    }

    /// The player typed `text` at `now`.
    pub fn typed(&mut self, text: &str, now: f64) {
        self.boards.expect(text, now);
        let t = text.trim_start();
        let word = t
            .get(..5)
            .filter(|w| w.eq_ignore_ascii_case("/mule") || w.eq_ignore_ascii_case("@mule"));
        if word.is_some() && t[5..].chars().next().is_none_or(char::is_whitespace) {
            self.mule.last = Some(now);
        }
    }

    /// Read every board, one every few seconds.
    pub fn read_all_boards(&mut self) {
        self.sweep = (0..boards::BOARDS.len()).collect();
    }

    /// The boards "Read all" has still to ask for.
    #[must_use]
    pub fn sweep_left(&self) -> usize {
        self.sweep.len()
    }

    /// A vendor opened: a class trainer's points and a bank-paid currency's balance are read.
    pub fn vendor_opened(&mut self, wcid: Option<u32>) {
        match wcid {
            Some(CLASS_ABILITY_POINT) => self.want(Ask::AbilityPoints),
            Some(43_901 | 1_006_650 | 20_630) => self.want(Ask::Bank),
            _ => {}
        }
    }

    /// A quest tracker request at `now`, under the server's limit; whether it went.
    pub fn quest_request(
        &mut self,
        op: u8,
        page: u16,
        id: &str,
        now: f64,
        out: &mut Outcome,
    ) -> bool {
        if !self.quests.subscribed || !self.quests.may_send(now) {
            return false;
        }
        let hash = self.quests.catalog.held;
        out.requests
            .push(UiRequest::DreamWeaveMessage(quests::request(
                op, page, id, hash,
            )));
        true
    }

    /// The whole quest log: in one list from a server at version 2 or later, else page by page,
    /// the pages joined as they come.
    pub fn read_log(&mut self, now: f64, out: &mut Outcome) {
        let op = if self.quests.version >= 2 {
            quests::op::LIST
        } else {
            quests::op::LOG
        };
        if self.quest_request(op, 0, "", now, out) {
            self.log_asked = Some(now);
        }
    }

    /// The catalog of every quest is wanted (the Find Quests view is shown): asked for while it
    /// is not held, once a login with the hash of one kept from an earlier login, and when the
    /// server says its catalog changed, at most once every few seconds; else the standing in
    /// each is asked.
    pub fn want_catalog(&mut self, now: f64, out: &mut Outcome) {
        if self.quests.version < 3 || self.catalog_asked.is_some_and(|t| now - t < 6.0) {
            return;
        }
        self.catalog_asked = Some(now);
        let c = &self.quests.catalog;
        let changed = c.announced.is_some_and(|a| c.held != Some(a));
        if c.held.is_none() || !self.catalog_checked || changed {
            self.catalog_checked = true;
            self.quest_request(quests::op::CATALOG, 0, "", now, out);
        } else {
            self.quest_request(quests::op::STATUS, 0, "", now, out);
        }
    }

    /// Show the Way to the tracked quest's next step, or stop showing it.
    pub fn show_way(&mut self, on: bool, out: &mut Outcome) {
        if !self.quests.subscribed {
            return;
        }
        self.quests.showing_way = on;
        if !on {
            self.quests.route = None;
        }
        out.requests
            .push(UiRequest::DreamWeaveMessage(quests::nav(if on {
                1
            } else {
                2
            })));
    }

    /// Ability `i` is chosen: what it does is read, unless it was this login. What an earlier
    /// login read shows meanwhile.
    pub fn choose_ability(&mut self, i: usize) {
        self.ability = Some(i);
        let read = &self.catalog.info_read;
        if let Some(a) = self
            .catalog
            .abilities
            .get(i)
            .filter(|a| !read.contains(&a.name))
        {
            self.info_for = Some(a.name.clone());
            self.want(Ask::AbilityInfo);
        }
    }

    /// An ask ended at `now`, perhaps with no answer.
    pub fn answered(&mut self, ask: Ask, gave_up: bool) {
        if ask == Ask::WebLogin && gave_up && self.web_pending.take().is_some() {
            "DreamWeave did not answer. Try again in a moment.".clone_into(&mut self.web_status);
        }
    }

    /// This frame's chat at `now`: DreamWeave's lines read, and a website code opened.
    pub fn hear(&mut self, lines: &[ChatLine], now: f64, world: Option<&str>, out: &mut Outcome) {
        for line in lines.iter().filter(|l| from_server(l.chat_type)) {
            let text = crate::ui::hud::chat_links(&line.text).0;
            self.boards.hear(&text, now);
            self.market.hear(&text, now);
            self.mule.vendor_line(&text);
            for part in text.lines() {
                self.mule.hear(part, now);
                self.catalog.hear(part);
                self.hear_line(part.trim(), now, world, out);
            }
        }
    }

    fn hear_line(&mut self, line: &str, now: f64, world: Option<&str>, out: &mut Outcome) {
        if line.is_empty() {
            return;
        }
        self.bank.hear(line, now);
        if let Some(r) = realm_line(line) {
            self.realm = Some(r);
        }
        if let (Some(e), Some(s)) = (quests::earned_line(line), self.quests.stamps.as_mut()) {
            s.earned(&e);
        }
        self.bonus.hear(line, now);
        // What changes the points or the ranks has them read again.
        if self.abilities.hear(line, now) && line.starts_with("You gain ") {
            self.want(Ask::AbilityPoints);
        }
        if line.starts_with("You have learned ") || line.starts_with("You have unlearned ") {
            self.want(Ask::AbilityList);
            self.want(Ask::AbilityEnhanced);
        }
        let Some(reply) = web::reply(line) else {
            return;
        };
        let pending = self
            .web_pending
            .filter(|(_, at)| now - at <= crate::ui::quiet::WEB_GIVE_UP);
        let Some((page, _)) = pending else {
            return;
        };
        self.web_pending = None;
        let page = &web::PAGES[page];
        self.web_status = match reply {
            web::Reply::Code(code) => {
                out.requests
                    .push(UiRequest::OpenWebsite(web::launch_url(&code, page, world)));
                format!("Opened {} in your browser.", page.label)
            }
            web::Reply::Refused(why) => why,
            web::Reply::Malformed => "DreamWeave's answer could not be read.".to_owned(),
        };
    }
}

impl Windows {
    /// Whether the session is on DreamWeave and Server-Specific Interfaces shows what Pyreal
    /// makes for it: the window, its asks and its readings of the chat.
    #[must_use]
    pub fn dreamweave_shown(&self, state: &GameState) -> bool {
        self.server_interfaces && on_dreamweave(state)
    }

    /// The DreamWeave window: offered and open only on DreamWeave, while Server-Specific
    /// Interfaces is on.
    pub fn follow_dreamweave(
        &mut self,
        state: &GameState,
        dir: Option<&std::path::Path>,
        out: &mut Outcome,
    ) {
        let shown = self.server_interfaces;
        self.dreamweave.follow_shown(state, dir, shown);
        self.on_dreamweave = state.in_world && shown && on_dreamweave(state);
        if state.in_world && !self.on_dreamweave && self.is_open(WindowId::DreamWeave) {
            self.close(WindowId::DreamWeave);
        }
        let vendor = state
            .shop
            .as_ref()
            .and_then(|s| s.currency.as_ref())
            .map(|c| c.wcid);
        if self.on_dreamweave && state.shop.is_some() && !self.dreamweave.vendor_open {
            self.dreamweave.vendor_opened(vendor);
        }
        self.dreamweave.vendor_open = state.shop.is_some();
        if state.shop.is_none() {
            self.dreamweave.mule.open = None;
            self.dreamweave.mule.open_id = None;
        }
        // The runtime keeps the answers about the account's storage while the window is on.
        let dw = &mut self.dreamweave;
        let storage = (self.on_dreamweave, account_storage(dw, state));
        if storage != dw.storage_told {
            dw.storage_told = storage;
            out.requests.push(UiRequest::AccountStorage {
                kept: storage.0,
                open: storage.1,
            });
        }
        // The mule goes to the character's backup as it changes.
        if std::mem::take(&mut dw.part_clear) {
            out.requests.push(UiRequest::CharacterBackupPart {
                name: cache::BACKUP_PART.to_owned(),
                json: String::new(),
            });
        }
        if let Some(json) = dw.take_backup_part() {
            out.requests.push(UiRequest::CharacterBackupPart {
                name: cache::BACKUP_PART.to_owned(),
                json,
            });
        }
        // Opened, the page shown is read again.
        let open = self.is_open(WindowId::DreamWeave);
        if open && !self.dreamweave.was_open && self.on_dreamweave {
            self.dreamweave.page_shown(self.dreamweave.page);
        }
        self.dreamweave.was_open = open;
    }

    /// This frame's chat on DreamWeave at `now`, and the bank's luminance into the session's
    /// numbers.
    pub fn hear_dreamweave(&mut self, state: &GameState, now: f64, out: &mut Outcome) {
        self.dreamweave
            .hear(&state.new_chat, now, state.world.as_deref(), out);
        let dw = &mut self.dreamweave;
        if std::mem::take(&mut dw.mule.status_heard) {
            dw.mule.status_seen = Some(state.wall);
        }
        // The account's own storage open: the window keeps what it shows, kept at once.
        if let Some(shop) = state.shop.as_ref() {
            let m = &mut dw.mule;
            if m.open.as_deref().is_some_and(|o| ours(state, o))
                && m.mirror(
                    shop.vendor.map(|v| v.0),
                    &shop.stock,
                    &|id| {
                        state
                            .looks
                            .iter()
                            .find(|l| l.id.0 == id)
                            .map_or(0, |l| l.wcid)
                    },
                    state.wall,
                    now,
                )
            {
                dw.keep(state.wall, true);
            }
        }
        // What the storage's rows' assessments show is kept, to show while it is closed.
        if account_storage(dw, state).is_some() {
            for a in &state.appraised {
                dw.mule.note_detail(a, state.wall);
            }
        }
        // The account's storage open: each of its rows is assessed again once a login.
        let stock: Vec<pyreal_primitives::ObjectId> =
            match (account_storage(dw, state), &state.shop) {
                (Some(_), Some(shop)) => shop.stock.iter().map(|r| r.item).collect(),
                _ => Vec::new(),
            };
        dw.mule
            .refresh
            .step(&stock, state, &mut self.appraisals, now, out);
        // The player's `/mule` commands go one at a time, DreamWeave's wait apart.
        if state.in_world && !state.teleporting {
            if let Some(c) = dw.mule.next_said(now) {
                out.chat.push(c);
            }
            if let Some(c) = dw.market.next_said(now) {
                out.chat.push(c);
            }
        }
        dw.market_step(now);
        // The quest tracker and the route feed are subscribed to once a session, in the world.
        let standing =
            state.in_world && !state.teleporting && !state.entering && state.player_id.is_some();
        if standing && !dw.quests.subscribed {
            dw.quests.subscribed = true;
            dw.tracker_asked = Some(now);
            out.requests
                .push(UiRequest::DreamWeaveMessage(quests::subscribe()));
            out.requests
                .push(UiRequest::DreamWeaveMessage(quests::nav(0)));
        }
        let seen = dw.feed_seen;
        for m in state.dreamweave_feed.iter().filter(|m| m.seq > seen) {
            dw.feed_seen = m.seq;
            let had_catalog = dw.quests.catalog.held;
            let announced = dw.quests.catalog.announced;
            dw.quests.hear(m.opcode, &m.body, state.wall);
            let c = &dw.quests.catalog;
            // A catalog just checked, or the one kept found unchanged, has its standings asked
            // at once.
            let unchanged = c.announced != announced && c.announced == c.held;
            if (had_catalog != c.held && c.held.is_some()) || unchanged {
                dw.catalog_asked = None;
            }
        }
        if dw.page == native::QUESTS_PAGE && dw.quest_view == 2 {
            dw.want_catalog(now, out);
        }
        // A log that comes in pages has the next asked for as each arrives.
        if let Some(next) = dw.quests.log_next_page().filter(|n| *n != dw.log_page) {
            if dw.quest_request(quests::op::LOG, next, "", now, out) {
                dw.log_page = next;
            }
        }
        if let Some(l) = self.dreamweave.bank.earned_luminance() {
            self.xp_tracker.rates.banked_luminance(l, now);
        }
    }

    /// The question before everything carried goes into the bank, or before a character stops
    /// sharing the vault, over everything else as the windows' other questions are.
    pub(super) fn dreamweave_question(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        out: &mut Outcome,
    ) {
        if let Some(c) = self.dreamweave.market.confirm.clone() {
            let (title, text, yes) = native::market_page::question(&c);
            if let Some(b) =
                crate::ui::pregame::dialog_box(p, ctx, title, &text, &[yes, "Cancel"], true, 0)
            {
                self.dreamweave.market.confirm = None;
                if b == 0 {
                    self.dreamweave.market_confirmed(c);
                }
            }
            return;
        }
        if let Some(name) = self.dreamweave.mule.removing.clone() {
            let text = format!(
                "Stop sharing your mule with {name}? They will no longer be able to store or take out anything."
            );
            let buttons = ["Stop Sharing", "Cancel"];
            if let Some(b) =
                crate::ui::pregame::dialog_box(p, ctx, "Mule", &text, &buttons, true, 0)
            {
                self.dreamweave.mule.removing = None;
                if b == 0 {
                    let revoke = format!("/mule revoke {}", mule::arg(&name));
                    self.dreamweave.mule.say(revoke);
                }
            }
            return;
        }
        if !self.dreamweave.deposit_asked {
            return;
        }
        let text = "Deposit everything you carry into the bank: pyreals, trade notes, legendary keys, promissory notes, Marks of the Hopeslayer and peas.";
        if let Some(b) =
            crate::ui::pregame::dialog_box(p, ctx, "Deposit", text, &["Deposit", "Cancel"], true, 0)
        {
            self.dreamweave.deposit_asked = false;
            if b == 0 {
                out.chat.push("/b d".to_owned());
                self.dreamweave.want(Ask::Bank);
            }
        }
    }

    /// The window's body, in the client's own look.
    pub(super) fn dreamweave_window(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        body: Rect,
        out: &mut Outcome,
    ) {
        if !(state.in_world && self.on_dreamweave) {
            return;
        }
        let luminance = self
            .session_rates(state, ctx.time)
            .map(|r| (r.luminance, r.luminance_per_hour));
        let page = native::Page {
            state,
            now: ctx.time,
            typing: &mut self.typing_field,
            luminance,
        };
        self.dreamweave.native(p, ctx, body, page, out);
        if let Some(t) = self.dreamweave.tip.take() {
            self.tip = Some(t);
        }
        // A listing whose page was read shows it as the same item hovered in a pack.
        if let Some(id) = self.dreamweave.market.hovered.take() {
            let mk = &mut self.dreamweave.market;
            if mk.spells.is_none() {
                use crate::art::AcArt as _;
                mk.spells = p
                    .art
                    .ac_data()
                    .and_then(|s| market_item::Spells::of(&s))
                    .map(std::sync::Arc::new);
            }
            let listing = mk
                .browse
                .as_ref()
                .and_then(|b| b.rows.iter().find(|l| l.id == id))
                .cloned();
            if let Some(d) = mk.details.get(&id) {
                let spells = mk.spells.clone();
                let (title, lines, pieces) = mk
                    .panels
                    .entry(id)
                    .or_insert_with(|| {
                        market_item::details(id, d, listing.as_ref(), spells.as_deref())
                    })
                    .clone();
                let item = listing.as_ref().map_or_else(
                    || crate::ui::game::Item {
                        id: pyreal_primitives::ObjectId(id),
                        name: d.title.clone(),
                        ..crate::ui::game::Item::default()
                    },
                    market::Listing::item,
                );
                let when = d
                    .sub
                    .rsplit(" \u{b7} ")
                    .next()
                    .filter(|s| s.starts_with("listed "))
                    .map_or_else(String::new, |s| format!(", {}", &s["listed ".len()..]));
                let note = format!("Listed on the market. Assessed at the time of listing{when}.");
                let panel = super::item_tip::kept_panel(&item, &title, &lines, &pieces, note);
                self.kept_detail = Some(panel);
            }
        }
        // A row of the mule's inventory with kept details shows them as an item's.
        let hovered = self.dreamweave.mule.hovered.take();
        let m = &self.dreamweave.mule;
        if let Some((it, d)) = hovered.and_then(|id| Some((m.stored(id)?, m.detail(id)?))) {
            let item = crate::ui::game::Item {
                id: pyreal_primitives::ObjectId(it.id),
                name: it.name.clone(),
                ac_icon: it.icon,
                ..crate::ui::game::Item::default()
            };
            let offset = i64::from(state.utc_offset);
            let wall = i64::try_from(state.wall).unwrap_or(0);
            let at = i64::try_from(d.assessed_at).unwrap_or(0);
            let note = format!("Assessed {}.", mule::when_words(at, wall, offset));
            let panel = super::item_tip::kept_panel(&item, &d.title, &d.lines, &d.pieces, note);
            self.kept_detail = Some(panel);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{from_server, DreamWeave};
    use crate::ui::game::{ChatLine, GameState};
    use crate::ui::quiet::Ask;
    use crate::ui::Outcome;
    use pyreal_client_contract::UiRequest;

    fn line(chat_type: u8, text: &str) -> ChatLine {
        ChatLine {
            chat_type,
            text: text.into(),
            window: 0,
        }
    }

    fn on(world: &str) -> GameState {
        GameState {
            in_world: true,
            name: "Me".into(),
            address: "play.acdreamweave.com:9000".into(),
            server_id: Some(world.into()),
            ..GameState::default()
        }
    }

    #[test]
    fn readings_come_from_the_server_s_lines_only_and_go_with_the_character() {
        let mut dw = DreamWeave::default();
        dw.follow(&on("dreamweave"), None);
        let mut out = Outcome::default();
        let lines = [
            line(5, "[BANK] Luminance: 1,000"),
            line(2, "Borin says, \"[BANK] Luminance: 9\""),
            line(3, "[BANK] Luminance: 9"),
            line(
                0,
                "Your offline experience bonus is now active - 48m 31s remaining.",
            ),
            line(0, "Points: 12 available, 30 lifetime earned."),
            line(
                0,
                "=== Level Leaderboard (Top 20) ===\n1. Alpha - 344\n2. Me - 300",
            ),
        ];
        dw.hear(&lines, 1.0, Some("DreamWeave"), &mut out);
        assert_eq!(dw.bank.luminance, Some(1_000));
        assert_eq!(dw.bonus.state, super::xp_bonus::State::Active);
        assert_eq!(dw.abilities.available, Some(12));
        assert_eq!(dw.boards.standing("level", "Me"), "#2");
        assert!(!from_server(3) && from_server(5) && from_server(20));
        let mut other = on("dreamweave");
        other.name = "Alt".into();
        dw.follow(&other, None);
        assert_eq!(dw.bank.luminance, None, "another character starts again");
    }

    #[test]
    fn reads_go_one_at_a_time_on_their_timers_and_what_the_player_asks_goes_first() {
        let mut dw = DreamWeave::default();
        dw.follow(&on("dreamweave"), None);
        let ask = |dw: &mut DreamWeave, now: f64| dw.next_ask(now, false).map(|(a, _)| a);
        assert_eq!(
            ask(&mut dw, 0.0),
            Some(Ask::Realm),
            "where the character is, at sign-in"
        );
        assert_eq!(ask(&mut dw, super::BANK_FIRST), Some(Ask::Bank));
        assert_eq!(
            ask(&mut dw, super::BANK_FIRST + 1.0),
            None,
            "a gap between commands"
        );
        assert_eq!(ask(&mut dw, super::BONUS_FIRST), Some(Ask::OfflineBonus));
        assert_eq!(ask(&mut dw, super::BOARDS_FIRST), Some(Ask::Board(0)));
        assert_eq!(ask(&mut dw, super::POINTS_FIRST), Some(Ask::AbilityPoints));
        dw.want(Ask::AbilityList);
        assert_eq!(
            dw.next_ask(super::BOARDS_FIRST + 70.0, true),
            None,
            "one open at a time"
        );
        assert_eq!(
            ask(&mut dw, super::BOARDS_FIRST + 70.0),
            Some(Ask::AbilityList)
        );
        assert_eq!(
            ask(&mut dw, super::BOARDS_FIRST + 74.0),
            Some(Ask::Bank),
            "every minute"
        );
        assert_eq!(
            ask(&mut dw, super::BOARDS_FIRST + 78.0),
            Some(Ask::Board(1)),
            "round the boards"
        );
        // An ability's info names it in the command.
        dw.catalog.hear("Class abilities:");
        dw.catalog
            .hear("  Multi-Shot (multishot) - rank 1/3, next rank costs 4 points");
        dw.choose_ability(0);
        let (a, text) = dw.next_ask(200.0, false).expect("asked");
        assert_eq!(
            (a, text.as_str()),
            (Ask::AbilityInfo, "/abilities info multishot")
        );
    }

    #[test]
    fn an_earned_stamp_line_moves_the_stamps_and_is_told_plainly_on_dreamweave() {
        let mut dw = DreamWeave::default();
        dw.follow(&on("dreamweave"), None);
        dw.quests.stamps = Some(super::quests::Stamps {
            own: 10,
            account: 185,
            high_water: 185,
            enabled: true,
            rows: Vec::new(),
        });
        let earned = line(
            13,
            "You've earned a quest stamp: OlthoiHunting2. (Account total: 186)",
        );
        dw.hear(
            std::slice::from_ref(&earned),
            1.0,
            Some("DreamWeave"),
            &mut Outcome::default(),
        );
        let s = dw.quests.stamps.as_ref().expect("the stamps");
        assert_eq!((s.own, s.account), (11, 186));
        assert_eq!(
            dw.retold(&on("dreamweave"), &earned).as_deref(),
            Some("You earned a quest stamp for Olthoi Hunting 2. Your account has 186 stamps.")
        );
        assert_eq!(dw.retold(&on("levistras"), &earned), None);
        let said = line(2, &earned.text);
        assert_eq!(dw.retold(&on("dreamweave"), &said), None);
    }

    #[test]
    fn the_server_s_realm_line_is_left_out_of_the_chat_on_dreamweave_only() {
        let realm = line(0, "[REALM] id=1 inst=0 eph=0 name=Weave Content 1");
        assert!(super::realm_notice(&on("dreamweave"), &realm));
        assert!(!super::realm_notice(&on("levistras"), &realm));
        let said = line(2, "[REALM] id=1 inst=0 eph=0 name=Weave Content 1");
        assert!(!super::realm_notice(&on("dreamweave"), &said));
        let other = line(0, "Welcome to Dreamweave.");
        assert!(!super::realm_notice(&on("dreamweave"), &other));
    }

    #[test]
    fn the_realm_line_says_whether_the_character_is_in_an_instance() {
        let r = super::realm_line("[REALM] id=1 inst=7 eph=1 name=Dereth Prime").expect("a realm");
        assert_eq!(
            (r.id, r.instance, r.name.as_str()),
            (1, true, "Dereth Prime")
        );
        assert!(
            !super::realm_line("[REALM] id=1 inst=0 eph=0 name=Dereth")
                .unwrap()
                .instance
        );
        assert_eq!(
            super::realm_line("Borin says, \"[REALM] id=1 inst=0 eph=1 name=x\""),
            None
        );
        let mut dw = DreamWeave::default();
        dw.follow(&on("dreamweave"), None);
        let mut out = Outcome::default();
        dw.hear(
            &[line(0, "[REALM] id=1 inst=3 eph=1 name=Dereth")],
            1.0,
            None,
            &mut out,
        );
        assert!(dw.realm.as_ref().is_some_and(|r| r.instance));
    }

    #[test]
    fn a_grant_or_a_learned_rank_reads_again_and_a_website_code_opens_its_page() {
        let mut dw = DreamWeave::default();
        dw.follow(&on("dreamweave"), None);
        let mut out = Outcome::default();
        dw.hear(
            &[line(
                0,
                "You gain 1 class ability point from spending 3,051,758 Luminance. Available: 13.",
            )],
            1.0,
            None,
            &mut out,
        );
        assert!(dw.wanted.contains(&Ask::AbilityPoints));
        dw.hear(
            &[line(
                0,
                "You have learned Multi-Shot rank 2. Points: 9 available, 31 lifetime earned.",
            )],
            2.0,
            None,
            &mut out,
        );
        assert!(dw.wanted.contains(&Ask::AbilityList));
        dw.web_pending = Some((1, 10.0));
        let code = "Abc-_0123456789abcdefghijklmnopqrstuvwxyzAB";
        let text = format!("[WEB] Launch code: {code} (single use, expires in 60 seconds)");
        dw.hear(&[line(0, &text)], 11.0, Some("DreamWeave"), &mut out);
        assert_eq!(
            out.requests,
            [UiRequest::OpenWebsite(format!(
                "https://www.acdreamweave.com/launch?code={code}&to=%2Fmarket"
            ))]
        );
        let mut out = Outcome::default();
        dw.hear(&[line(0, &text)], 12.0, Some("DreamWeave"), &mut out);
        assert!(
            out.requests.is_empty(),
            "a code nobody asked for opens nothing"
        );
        assert!(super::secret(&on("dreamweave"), &line(0, &text)));
        assert!(!super::secret(&on("levistras"), &line(0, &text)));
    }

    #[test]
    fn a_kept_quest_catalog_is_checked_with_the_server_once_a_login_and_when_it_changes() {
        use super::quests::{op, request};
        let mut dw = DreamWeave::default();
        dw.follow(&on("dreamweave"), None);
        dw.quests.subscribed = true;
        dw.quests.version = 5;
        let kept = [7; 8];
        dw.quests.catalog.held = Some(kept);
        let sent = |out: &Outcome| match out.requests.last() {
            Some(UiRequest::DreamWeaveMessage(m)) => Some(m.clone()),
            _ => None,
        };
        let mut out = Outcome::default();
        dw.want_catalog(10.0, &mut out);
        assert_eq!(
            sent(&out),
            Some(request(op::CATALOG, 0, "", Some(kept))),
            "asked with the kept hash, so an unchanged catalog is not sent again"
        );
        let mut out = Outcome::default();
        dw.want_catalog(20.0, &mut out);
        assert_eq!(sent(&out), Some(request(op::STATUS, 0, "", Some(kept))));
        // The server says its catalog is another: it is asked for.
        dw.quests.catalog.announced = Some([8; 8]);
        let mut out = Outcome::default();
        dw.want_catalog(30.0, &mut out);
        assert_eq!(sent(&out), Some(request(op::CATALOG, 0, "", Some(kept))));
    }
}
