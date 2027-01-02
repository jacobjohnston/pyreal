//! The DreamWeave window, begun as a port of RynthSuite's `RynthCore.Plugin.RynthDreamWeave`
//! (RynthServers 2026.11.28.1) and now apart from RynthSuite, in the client's own look, shown only
//! on DreamWeave whether RynthSuite is on or not: an overview, the quests,
//! the class abilities, the mods on what is worn ([`super::gear_mods`]), the bank, the account
//! vault ([`mule`]), the market ([`market`]), the leaderboards and the
//! server's commands ([`native`]). Each
//! is read from what DreamWeave sends: its chat lines as they come, and a command's reply asked
//! for quietly (on a timer, when a page opens, or after something that changes it).
//!
//! A session is on DreamWeave when Pyreal's list of known servers names its host or its world
//! ([`GameState::server_id`]). The character panel's experience past level 275 is
//! the server's own chart ([`GameState::server_facts`]), applied as the game state is taken.

pub mod abilities;
pub mod bank;
pub mod boards;
pub mod cache;
pub mod catalog;
pub mod guide;
pub mod kill_tasks;
pub mod links;
pub mod market;
pub mod market_item;
pub mod mule;
pub mod mule_marks;
pub mod mule_style;
pub mod native;
pub mod pins;
pub mod quest_find;
pub mod quest_search;
pub mod quests;
pub mod server;
pub mod web;
pub mod xp_bonus;

use pyreal_client_model::server_feed::quest_givers::QuestMark;
use std::collections::VecDeque;

use pyreal_client_contract::UiRequest;

use super::{WindowId, Windows};
use crate::draw::Rect;
use crate::ui::game::{ChatLine, GameState};
use crate::ui::kit::{Ctx, Drop};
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
/// The bank with none of its pages open, once the server counts earned luminance itself.
pub const BANK_SLOW: f64 = 600.0;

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
pub(super) fn account_storage(
    dw: &DreamWeave,
    state: &GameState,
) -> Option<pyreal_primitives::ObjectId> {
    let m = &dw.mule;
    let vendor = state.shop.as_ref()?.vendor?;
    (m.open.as_deref().is_some_and(|o| ours(state, o)) && m.open_id == Some(vendor.0))
        .then_some(vendor)
}

/// A quest giver's line: a quest with its standing, the medallion that stands for it and whether
/// that is dim, and the line's colour (0 for the tooltip's).
pub type GivenLine = (String, Option<(QuestMark, bool)>, u32);

impl DreamWeave {
    /// What an item let go on the window does: a mule takes it the way its shop does.
    pub(super) fn drop_on(&self, state: &GameState) -> Drop {
        let vendor = state.shop.as_ref().and_then(|s| s.vendor);
        if vendor.is_none() || vendor.map(|v| v.0) != self.mule.open_id {
            return Drop::Refused(
                "The item was not moved. Open your mule before dropping an item here.",
            );
        }
        if self.page != native::MULE_PAGE {
            return Drop::Refused(
                "The item was not moved. Drop it on the Mule page to transfer it to your mule.",
            );
        }
        Drop::Sell
    }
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
    /// The marks on the mule, read when their file changes and as the account's storage opens.
    fn follow_mule_marks(&mut self, state: &GameState) {
        if self.who.is_empty() {
            return;
        }
        let open = account_storage(self, state).is_some();
        let opened = open && !std::mem::replace(&mut self.storage_open, open);
        self.storage_open = open;
        if self.mule.marks.check(state.wall, opened) {
            self.mule.settle_marks();
        }
    }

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

/// The most quests a quest giver's tooltip lists.
const GIVEN_SHOWN: usize = 6;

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
    /// Where the Quests page left room for its Dailies view this frame, and whether the
    /// window's Refresh was pressed over it: the windows draw it and read its timers.
    pub dailies_at: Option<Rect>,
    pub dailies_refresh: bool,
    /// DreamWeave's quest tracker, and the last of its messages read.
    pub quests: quests::Quests,
    /// The map pins the server keeps.
    pub pins: pins::Pins,
    /// The server's commands, once asked for.
    pub commands: std::sync::Arc<Vec<crate::ui::command_suggestions::Command>>,
    commands_asked: bool,
    /// How far the kill tasks are scrolled, the task just asked for with when it stops being lit
    /// (0 until it is shown), and the list's buttons as drawn last, each with its task.
    pub kill_scroll: f32,
    pub kill_lit: Option<(String, f64)>,
    pub kill_buttons: Vec<(String, &'static str, Rect)>,
    /// The part of the tracked quest's step whose way is wanted, with its quest, step and when
    /// the server is no longer waited for.
    pub part_wanted: Option<(String, usize, usize, f64)>,
    /// The buttons of the parts drawn last, by part, and those of the offered quest's box.
    pub part_buttons: Vec<(usize, Rect)>,
    pub offer_buttons: Vec<Rect>,
    /// The asks behind the ways shown, and whether the character just landed somewhere.
    pub watch: quests::Watch,
    landed: bool,
    /// The Server page was shown: the list is asked for with command suggestions off too.
    pub commands_wanted: bool,
    /// The list is the server's own, not the one Pyreal knows beforehand.
    pub commands_live: bool,
    feed_seen: u64,
    /// The quest log's page shown and the entry chosen; the catalog's filter and quest chosen.
    pub log_page: u16,
    pub log_chosen: Option<usize>,
    pub find_filter: usize,
    pub find_chosen: Option<usize>,
    /// What is typed in the search box of each of the Quests page's views, and the catalog's matches.
    pub quest_searches: [String; native::QUEST_VIEWS.len()],
    pub quest_search: quest_search::Search,
    /// Where the search box and the words beside the quest list were drawn last.
    pub quest_search_at: Rect,
    pub quest_says: Vec<String>,
    /// How far the quest lists are scrolled.
    pub quest_scroll: f32,
    /// How far the quest stamp timeline is scrolled.
    pub stamp_scroll: f32,
    /// A quest giver whose quests come from the catalog is pointed at this frame.
    pub giver_pointed: bool,
    /// When the catalog was last asked for.
    catalog_asked: Option<f64>,
    /// When the quest tracker was subscribed to, and the quest log last asked for.
    pub tracker_asked: Option<f64>,
    pub log_asked: Option<f64>,
    pub bank_act: usize,
    pub bank_cur: usize,
    pub amount: String,
    pub to: String,
    /// Whether a vendor's payment goes to the bank; `None` until the server has said.
    pub proceeds_to_bank: Option<bool>,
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
    /// The tooltip's lines' own colours, where they have any (0 for the tooltip's).
    tip_colours: Vec<u32>,
    /// Where the Forms view shows the mule's body this frame: the place, the draw list's mark
    /// there, the mule when it stands near, and the key its look is kept under.
    pub mule_figure: Option<(
        crate::draw::Rect,
        usize,
        Option<pyreal_primitives::ObjectId>,
        String,
    )>,
    /// Whether there was a body to show there at the last frame.
    pub mule_figure_shown: bool,
    /// How far the player has turned the mule's body.
    pub mule_turn: crate::ui::turn::Turn,
    /// The window is drawn in a window of its own, where no body can stand.
    pub mule_popped: bool,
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
    /// Where the Overview's button for the offline bonus is, from the last frame.
    pub bonus_button: Rect,
    /// When what the quests pay was last asked for.
    amounts_asked: Option<f64>,
    /// The row of a quest list the pointer is over.
    row_over: Option<usize>,
    /// Find Quests' order, of [`quest_find::ORDERS`], and whether high comes first.
    pub find_sort: usize,
    pub find_descending: bool,
    /// The window was open last frame, and a vendor's.
    was_open: bool,
    /// The server counts the luminance earned this login, so the bank is not read for it.
    pub luminance_counted: bool,
    /// The server told where the character is without being asked, so it is not asked again.
    realm_told: bool,
    vendor_open: bool,
    /// The account's own storage was open last frame.
    storage_open: bool,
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

    /// [`Self::follow`], with the window `shown` (Show DreamWeave Interface): not shown, it
    /// leaves DreamWeave as if the session had.
    pub fn follow_shown(&mut self, state: &GameState, dir: Option<&std::path::Path>, shown: bool) {
        let who = if state.in_world && shown && on_dreamweave(state) {
            format!("{}|{}", state.address, state.name)
        } else {
            String::new()
        };
        // Out of a portal, where the character is is read again (an instance or not).
        // The server tells of a change by itself; where it has not, it is asked.
        let landed = self.teleporting && !state.teleporting;
        if landed && !self.realm_told && !who.is_empty() && who == self.who {
            self.want(Ask::Realm);
        }
        self.landed |= landed;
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
                self.quests.kill_tasks.hidden =
                    kill_tasks::hidden::Hidden::load(dir, &state.address, &state.name);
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

    /// Whether the window is open on one of `pages`.
    fn shows(&self, pages: &[usize]) -> bool {
        self.was_open && pages.contains(&self.page)
    }

    /// The timed read due at `now`, its timer moved on. Each is read once a login; after that
    /// only what an open page shows is read again, but for the bank, which is read slowly.
    fn timed(&mut self, now: f64) -> Option<Ask> {
        if now >= self.due.bank {
            // Each minute while a page shows it, or while it is all that tells of luminance.
            let pages = [
                native::OVERVIEW_PAGE,
                native::ABILITIES_PAGE,
                native::BANK_PAGE,
            ];
            let fast = self.shows(&pages) || !self.luminance_counted;
            self.due.bank = now + if fast { BANK_EVERY } else { BANK_SLOW };
            return Some(Ask::Bank);
        }
        if now >= self.due.bonus
            && (self.bonus.read_at.is_none() || self.shows(&[native::OVERVIEW_PAGE]))
        {
            self.due.bonus = now + BONUS_EVERY;
            return Some(Ask::OfflineBonus);
        }
        let pages = [native::OVERVIEW_PAGE, native::ABILITIES_PAGE];
        if now >= self.due.points && (self.abilities.read_at.is_none() || self.shows(&pages)) {
            self.due.points = now + POINTS_EVERY;
            return Some(Ask::AbilityPoints);
        }
        if let Some(i) = self.sweep.pop_front() {
            self.due.board = now + SWEEP_GAP;
            return Some(Ask::Board(i));
        }
        // The boards go round only while the Overview or the Leaderboards show them.
        if now >= self.due.board && self.shows(&[native::OVERVIEW_PAGE, native::BOARDS_PAGE]) {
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
            self.mule.commanded(t, now);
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

    /// The catalog of every quest is wanted (the Find Quests view is shown, or a quest giver is
    /// pointed at): asked for while it is not held, once a login with the hash of one kept from an earlier login, and when the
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

    /// What each quest pays a character of `level` is asked for while Find Quests sorts by it, and
    /// again once it has changed.
    pub fn want_amounts(&mut self, level: u32, now: f64, out: &mut Outcome) {
        let sorted = self.page == native::QUESTS_PAGE
            && self.quest_view == 2
            && self.find_sort != quest_find::BY_LEVEL;
        let tried = self.amounts_asked.is_some_and(|t| now - t < 6.0);
        if !sorted || tried || self.quests.version < quests::AMOUNTS {
            return;
        }
        let c = &mut self.quests.catalog;
        if self.amounts_asked.is_some() && c.amounts.is_empty() {
            c.amounts_again();
        }
        if c.ask_amounts(level) {
            self.amounts_asked = Some(now);
            if !self.quest_request(quests::op::AMOUNTS, 0, "", now, out) {
                self.quests.catalog.amounts_again();
            }
        }
    }

    /// The quests the person of weenie class `wcid` called `name` gives, a line each with the
    /// player's standing in it, the medallion that stands for it, dim where there is nothing
    /// to do now: those that fit `mark` first, and no more than a few.
    pub fn quests_of(&mut self, (wcid, name): (u32, &str), mark: QuestMark) -> Vec<GivenLine> {
        self.giver_pointed = true;
        let fits = |s: Option<quests::Status>| {
            s.is_some_and(|s| match mark {
                QuestMark::Available => {
                    s.eligible
                        && !(s.started || s.complete || s.locked || s.cooldown || s.out_of_season)
                }
                QuestMark::InProgress | QuestMark::TurnIn => s.started && !s.complete,
            })
        };
        let mut given = self.quests.catalog.given_by(wcid, name);
        given.sort_by_key(|(_, s)| !fits(*s));
        let more = given.len().saturating_sub(GIVEN_SHOWN);
        let mut lines: Vec<_> = given
            .iter()
            .take(GIVEN_SHOWN)
            .map(|(e, s)| match s {
                Some(s) => (
                    format!("{}: {}", e.title, native::standing(Some(*s))),
                    Some(s.medallion()),
                    native::standing_colour(Some(*s)),
                ),
                None => (e.title.clone(), None, 0),
            })
            .collect();
        if more > 0 {
            lines.push((format!("Plus {more} more"), None, 0));
        }
        lines
    }

    /// Show the Way to the tracked quest's next step, or stop showing it.
    pub fn show_way(&mut self, on: bool, out: &mut Outcome) {
        if !self.quests.subscribed {
            return;
        }
        self.quests.showing_way = on;
        let ask = if on {
            self.quests.route = Some(quests::Route::Pending);
            self.watch.ask(0)
        } else {
            self.quests.route = None;
            self.watch.stop(0);
            quests::nav(2, 0)
        };
        out.requests.push(UiRequest::DreamWeaveMessage(ask));
    }

    /// A way the server sent, or its word that it sends none, at `now`. An answer to an ask
    /// that a newer one replaced is left out, and one the server put off is asked for again.
    pub fn hear_route(&mut self, body: &[u8], now: f64) {
        let Some((to, route)) = quests::decode_route(body) else {
            return;
        };
        if route != quests::Route::Disabled && !self.watch.newest(to, quests::route_number(body)) {
            return;
        }
        let put_off = matches!(route, quests::Route::Cleared(why) if quests::asks_again(why));
        if put_off && !self.watch.put_off(to, now) {
            // Put off too often: the way ends, and says so.
            if to == 0 {
                self.quests.showing_way = false;
                self.quests.route = Some(route);
            } else if to == kill_tasks::WAY {
                if let Some(w) = &mut self.quests.kill_tasks.way {
                    w.route = route;
                }
            } else if self.pins.way == Some(to) {
                self.pins.way = None;
                self.pins.route = Some(route);
            }
            return;
        }
        if !put_off && route != quests::Route::Pending {
            self.watch.answered(to);
        }
        self.quests.hear(quests::NAV_ROUTE, body, 0);
        self.pins.hear_way(to, &route);
        self.quests.kill_tasks.hear_way(to, &route);
    }

    /// Show the way to kill task `id`'s NPC, or stop when it is the one shown. The server keeps
    /// no way, so nothing is sent to stop one.
    pub fn kill_way(&mut self, id: &str, out: &mut Outcome) {
        let tasks = &mut self.quests.kill_tasks;
        let shown = tasks.showing_way() && tasks.way.as_ref().is_some_and(|w| w.id == id);
        tasks.way = None;
        self.watch.stop(kill_tasks::WAY);
        if !shown && self.quests.kill_tasks.start_way(id) {
            out.requests
                .push(UiRequest::DreamWeaveMessage(self.watch.ask_guide(id)));
        }
    }

    /// Show the way to part `part` of the tracked quest's step `step`, or stop when it is the one
    /// shown. A part other than the current one is chosen first, and its way asked for once the
    /// server says it is current.
    pub fn part_way(&mut self, step: usize, part: usize, now: f64, out: &mut Outcome) {
        let Some(t) = &self.quests.tracked else {
            return;
        };
        let id = t.id.clone();
        let current = t.at().1.map(usize::from) == Some(part);
        let waiting = self.part_wanted.take().is_some_and(|w| w.2 == part);
        if waiting {
            return;
        }
        if current {
            self.show_way(!self.quests.showing_way, out);
        } else if self.quest_request(
            quests::op::CHOOSE_PART,
            quests::part_page(step, part),
            &id,
            now,
            out,
        ) {
            self.part_wanted = Some((id, step, part, now + quests::CHOOSE_SECONDS));
        }
    }

    /// Whether the way to part `part` is shown or about to be.
    #[must_use]
    pub fn part_lit(&self, part: usize) -> bool {
        if let Some(w) = &self.part_wanted {
            return w.2 == part;
        }
        let at = self.quests.tracked.as_ref().and_then(|t| t.at().1);
        self.quests.showing_way && at.map(usize::from) == Some(part)
    }

    /// Each frame at `now`: the way to a part just chosen is shown once it is the current one,
    /// and given up when another quest or step comes or the server does not answer.
    fn follow_part(&mut self, now: f64, out: &mut Outcome) {
        let Some((id, step, part, until)) = &self.part_wanted else {
            return;
        };
        let at = self.quests.tracked.as_ref().filter(|t| t.id == *id);
        let (on, sub) = at.map_or((None, None), quests::Tracked::at);
        if on != Some(*step) || now >= *until {
            self.part_wanted = None;
        } else if sub.map(usize::from) == Some(*part) {
            self.part_wanted = None;
            // A way already shown moves to the part by itself.
            if !self.quests.showing_way {
                self.show_way(true, out);
            }
        }
    }

    /// Each frame at `now`: the ways shown are asked for again after a landing, after a new
    /// quest step, and when the server put one off, once the character is `standing`.
    pub fn watch_ways(&mut self, standing: bool, now: f64, out: &mut Outcome) {
        let shown = |dw: &Self, to: u8| {
            if to == 0 {
                dw.quests.showing_way
            } else if to == kill_tasks::WAY {
                dw.quests.kill_tasks.showing_way()
            } else {
                dw.pins.way == Some(to)
            }
        };
        if std::mem::take(&mut self.landed) {
            for to in 0..=kill_tasks::WAY {
                if shown(self, to) {
                    self.watch.later(to, now + quests::LANDED_SECONDS);
                }
            }
        }
        if std::mem::take(&mut self.quests.ask_way_again) {
            self.watch.later(0, now);
        }
        if !standing {
            return;
        }
        for to in self.watch.due(now) {
            if !shown(self, to) {
                continue;
            }
            let ask = match &self.quests.kill_tasks.way {
                Some(w) if to == kill_tasks::WAY => self.watch.ask_guide(&w.id),
                _ => self.watch.ask(to),
            };
            out.requests.push(UiRequest::DreamWeaveMessage(ask));
        }
    }

    /// Ability `i` is chosen: what it does is read, unless it was this login. What an earlier
    /// login read shows meanwhile. One with no command name yet is read once a list gives it.
    pub fn choose_ability(&mut self, i: usize) {
        self.ability = Some(i);
        let read = &self.catalog.info_read;
        if let Some(a) = self
            .catalog
            .abilities
            .get(i)
            .filter(|a| !a.name.is_empty() && !read.contains(&a.name))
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
        if ask == Ask::AbilityLearned && self.catalog.wants_tokens() {
            self.want(Ask::AbilityTokens);
        }
        // The ability chosen may have its command name now.
        if let (Ask::AbilityTokens, false, Some(i)) = (ask, gave_up, self.ability) {
            self.choose_ability(i);
        }
    }

    /// This frame's chat at `now`: DreamWeave's lines read, and a website code opened.
    pub fn hear(&mut self, lines: &[ChatLine], now: f64, world: Option<&str>, out: &mut Outcome) {
        let named = |dw: &Self, i: usize| dw.catalog.abilities.get(i).map(|a| a.display.clone());
        let chosen = self.ability.and_then(|i| named(self, i));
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
        // Two readings of one ability joined move the ones after it.
        if let Some(chosen) = chosen {
            let all = &self.catalog.abilities;
            self.ability = all.iter().position(|a| a.display == chosen);
        }
    }

    fn hear_line(&mut self, line: &str, now: f64, world: Option<&str>, out: &mut Outcome) {
        if line.is_empty() {
            return;
        }
        self.bank.hear(line, now);
        if let Some(on) = bank::proceeds_line(line) {
            self.proceeds_to_bank = Some(on);
        }
        if let Some(r) = realm_line(line) {
            // One that comes with no ask out is the server's own word.
            if self.asking != Some(Ask::Realm) {
                self.realm_told = true;
            }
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
        if abilities::rank_changed(line) {
            self.want(Ask::AbilityLearned);
            self.want(Ask::AbilityList);
            self.want(Ask::AbilityEnhanced);
        }
        // A change the bank tells of without its balance has the bank read again.
        if bank::changed(line) && !self.reading(Ask::Bank) {
            self.want(Ask::Bank);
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
    /// Whether the session is on DreamWeave and Show DreamWeave Interface shows what Pyreal
    /// makes for it: the window, its asks and its readings of the chat.
    #[must_use]
    pub fn dreamweave_shown(&self, state: &GameState) -> bool {
        self.server_interfaces && on_dreamweave(state)
    }

    /// The DreamWeave window: offered and open only on DreamWeave, while Show DreamWeave
    /// Interface is on.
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
        self.dreamweave.follow_mule_marks(state);
        self.dreamweave
            .mule
            .marks
            .carry_over(state, &mut self.marks);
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
        self.dreamweave.mule.wall = state.wall;
        self.dreamweave
            .hear(&state.new_chat, now, state.world.as_deref(), out);
        let open = self.is_open(WindowId::DreamWeave);
        let dw = &mut self.dreamweave;
        dw.luminance_counted = state.luminance_earned.is_some();
        if std::mem::take(&mut dw.mule.status_heard) {
            dw.mule.status_seen = Some(state.wall);
        }
        // A level gained while its views show has the status read again.
        let watched = open && dw.page == native::MULE_PAGE && matches!(dw.mule.view, 4 | 5);
        if std::mem::take(&mut dw.mule.levelled) && watched {
            dw.want(Ask::MuleStatus);
        }
        // The Fighting view shows what the mule's look lets it be, once its status names it.
        let fighting = open && dw.on_fighting_view();
        if fighting && dw.mule.status_live && dw.mule.look_known() {
            let form = dw.mule.worn_form().unwrap_or_default().to_owned();
            if dw.mule.style.ask(&form) {
                dw.want(Ask::MuleRole);
                dw.want(Ask::MuleElement);
            }
        }
        // An effigy used, here or from the pack: the form the mule took is read back.
        if !dw.reading(Ask::MuleStatus) && dw.mule.read_back(now) {
            dw.want(Ask::MuleStatus);
        }
        // A sale or purchase moved trade notes in the bank.
        if std::mem::take(&mut dw.market.traded) && !dw.reading(Ask::Bank) {
            dw.want(Ask::Bank);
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
                if dw.mule.note_detail(a, state.wall) {
                    dw.mule.settle_marks();
                }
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
                .push(UiRequest::DreamWeaveMessage(quests::nav(0, 0)));
        }
        if standing && !dw.pins.subscribed {
            dw.pins.subscribed = true;
            out.requests
                .push(UiRequest::DreamWeaveMessage(pins::subscribe()));
        }
        let suggests = self.options_page.chat_look.command_suggestions;
        if standing && !dw.commands_asked && (suggests || dw.commands_wanted) {
            dw.commands_asked = true;
            dw.commands = std::sync::Arc::new(crate::ui::command_suggestions::known());
            out.requests.push(UiRequest::DreamWeaveMessage(
                crate::ui::command_suggestions::ask(),
            ));
        }
        let seen = dw.feed_seen;
        for m in state.dreamweave_feed.iter().filter(|m| m.seq > seen) {
            dw.feed_seen = m.seq;
            if m.opcode == quests::NAV_ROUTE {
                dw.hear_route(&m.body, now);
                continue;
            }
            let had_catalog = dw.quests.catalog.held;
            let announced = dw.quests.catalog.announced;
            dw.quests.hear(m.opcode, &m.body, state.wall);
            match m.opcode {
                crate::ui::command_suggestions::REPLY => {
                    if let Some(list) = crate::ui::command_suggestions::read(&m.body) {
                        dw.commands_live = !list.is_empty();
                        dw.commands = std::sync::Arc::new(list);
                    }
                }
                pins::UPDATE => {
                    dw.pins.hear(&m.body);
                }
                _ => {}
            }
            let c = &dw.quests.catalog;
            // A catalog just checked, or the one kept found unchanged, has its standings asked
            // at once.
            let unchanged = c.announced != announced && c.announced == c.held;
            if (had_catalog != c.held && c.held.is_some()) || unchanged {
                dw.catalog_asked = None;
            }
        }
        dw.follow_part(now, out);
        dw.watch_ways(standing, now, out);
        // A kill task just asked for joins their list: the quest views turn to it.
        if let Some(id) = dw.quests.kill_tasks.asked.take() {
            dw.kill_lit = Some((id, 0.0));
            // The search would hide it.
            dw.quest_searches[native::KILL_TASKS_VIEW].clear();
            if dw.page == native::QUESTS_PAGE && dw.quest_view < native::DAILIES_VIEW {
                dw.quest_view = native::KILL_TASKS_VIEW;
            }
        }
        let pointed = std::mem::take(&mut dw.giver_pointed);
        if pointed || (open && dw.page == native::QUESTS_PAGE && matches!(dw.quest_view, 1 | 2)) {
            dw.want_catalog(now, out);
            dw.want_amounts(state.level, now, out);
        }
        // The rewards of a stamp milestone just reached.
        if let Some(what) = dw.quests.stamps_due.take() {
            let text = format!("You can claim {what} from Deed-Counter Watari Jun.");
            self.tracker.notice(text, now);
        }
        let dw = &mut self.dreamweave;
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

    /// The quest DreamWeave picked at random, for the player to accept, pass over or close. The
    /// game goes on around it, as an answer to a chat command may come at any time.
    fn quest_offer(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        out: &mut Outcome,
    ) {
        let dw = &mut self.dreamweave;
        dw.offer_buttons.clear();
        let Some(offer) = dw.quests.offer.clone() else {
            return;
        };
        let span = quests::level_span(state.xp_next, state.xp_capped);
        let tracked = dw.quests.tracked.as_ref().filter(|t| t.has_quest);
        let text = native::offer_words(&offer, span, tracked.map(|t| t.title.as_str()));
        let buttons = ["Accept", "Pick Another", "Close"];
        let (pressed, drawn) = crate::ui::pregame::dialog_box_keyed(
            p,
            ctx,
            ("Random Quest", &text),
            &buttons,
            false,
            0,
            2,
        );
        dw.offer_buttons = drawn;
        // One the server's limit holds back leaves the box up for another press.
        match pressed {
            Some(0) if dw.quest_request(quests::op::TRACK, 0, &offer.id, ctx.time, out) => {
                dw.quests.offer = None;
                if dw.page == native::QUESTS_PAGE && dw.quest_view < native::DAILIES_VIEW {
                    dw.quest_view = 0;
                }
            }
            Some(1) => {
                dw.quest_request(quests::op::RANDOM, 0, "", ctx.time, out);
            }
            Some(2) => dw.quests.offer = None,
            _ => {}
        }
    }

    /// The question before everything carried goes into the bank, or before a character stops
    /// sharing the vault, over everything else as the windows' other questions are.
    pub(super) fn dreamweave_question(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        out: &mut Outcome,
    ) {
        if self.dreamweave_shown(state) {
            self.quest_offer(p, ctx, state, out);
        }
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
                "Stop sharing your mule with {name}? No character on their account will be able to store or take out anything."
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
        if self.dreamweave.pins.clearing {
            let text = "Clear all personal map pins? The quest pin will remain.";
            let buttons = [native::pins_page::CLEAR_ALL, "Cancel"];
            if let Some(b) =
                crate::ui::pregame::dialog_box(p, ctx, "Map Pins", text, &buttons, true, 0)
            {
                self.dreamweave.pins.clearing = false;
                if b == 0 {
                    self.dreamweave.pin_ask(&pins::Ask::ClearAll, out);
                }
            }
            return;
        }
        if !self.dreamweave.deposit_asked {
            return;
        }
        let text = "Deposit everything you carry into the bank: pyreals, luminance, trade notes, legendary keys, promissory notes, Marks of the Hopeslayer and peas. Luminance cannot be taken out again.";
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
            activity_card: self.options_page.awareness.activity_card
                && state.allows_feature(crate::ui::activity::FEATURE),
        };
        // The Mods page reads the assessments, which the windows hold.
        if let Some(area) = self.dreamweave.native(p, ctx, body, page, out) {
            self.mods_page(p, ctx, state, area, out);
        }
        let colours = std::mem::take(&mut self.dreamweave.tip_colours);
        if let Some(t) = self.dreamweave.tip.take() {
            self.tip = Some(t);
            self.tip_colours = colours;
        }
        if std::mem::take(&mut self.dreamweave.dailies_refresh) {
            self.refresh_dailies(ctx.time, state);
        }
        if let Some(r) = self.dreamweave.dailies_at.take() {
            self.dailies_view(p, ctx, state, r, out);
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
        dw.was_open = true;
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
        // Shut, the window reads no board, and the bonus and the points only once.
        dw.was_open = false;
        dw.bonus.read_at = Some(1.0);
        dw.abilities.read_at = Some(1.0);
        assert_eq!(ask(&mut dw, 2_000.0), Some(Ask::Bank));
        assert_eq!(ask(&mut dw, 2_010.0), None);
        // The bank goes slowly once the server counts earned luminance itself.
        dw.luminance_counted = true;
        assert_eq!(ask(&mut dw, 2_061.0), Some(Ask::Bank));
        assert_eq!(ask(&mut dw, 2_061.0 + super::BANK_EVERY + 5.0), None);
        assert_eq!(
            ask(&mut dw, 2_061.0 + super::BANK_SLOW + 1.0),
            Some(Ask::Bank)
        );
        // Open on the Leaderboards, the boards go round again.
        dw.was_open = true;
        dw.page = super::native::BOARDS_PAGE;
        assert_eq!(ask(&mut dw, 4_000.0), Some(Ask::Bank));
        assert_eq!(ask(&mut dw, 4_004.0), Some(Ask::Board(2)));
        // An ability's info names it in the command.
        dw.catalog.hear("Class abilities:");
        dw.catalog
            .hear("  Multi-Shot (multishot) - rank 1/3, next rank costs 4 points");
        dw.choose_ability(0);
        let (a, text) = dw.next_ask(5_000.0, false).expect("asked");
        assert_eq!(
            (a, text.as_str()),
            (Ask::AbilityInfo, "/abilities info multishot")
        );
    }

    /// A `0x44570015` body for the way `to`: of `kind` (0 a route of one step, 1 none for
    /// `why`), answering ask `number`.
    fn way(to: u8, kind: u8, why: u8, number: u16) -> Vec<u8> {
        let mut b = vec![1, 0, 0, 0, kind, to];
        b.extend(u16::from(kind == 0).to_le_bytes());
        b.extend([0, 0, 0, 0, 0, why]);
        b.extend(number.to_le_bytes());
        if kind == 0 {
            let label = b"Walk north";
            b.extend(u16::try_from(42 + 2 + label.len()).unwrap().to_le_bytes());
            b.extend([0u8; 42]);
            b.extend(u16::try_from(label.len()).unwrap().to_le_bytes());
            b.extend(label);
        }
        b
    }

    #[test]
    fn the_way_is_asked_again_as_the_character_lands_and_as_the_server_says() {
        use super::quests::Route;
        let mut dw = DreamWeave::default();
        dw.follow(&on("dreamweave"), None);
        dw.quests.subscribed = true;
        let mut out = Outcome::default();
        let asks = |out: &mut Outcome| {
            let n = out.requests.len();
            out.requests.clear();
            n
        };
        dw.show_way(true, &mut out);
        assert_eq!(asks(&mut out), 1);
        assert_eq!(dw.quests.route, Some(Route::Pending));
        // The answer to ask 1 is the way; an answer to an older ask is left out.
        dw.hear_route(&way(0, 0, 0, 1), 1.0);
        assert!(matches!(dw.quests.route, Some(Route::Legs { .. })));
        dw.hear_route(&way(0, 1, 4, 77), 1.5);
        assert!(dw.quests.showing_way, "not this ask's answer");
        // Landed somewhere new, the way is asked for from there a moment later.
        dw.landed = true;
        dw.watch_ways(true, 10.0, &mut out);
        assert_eq!(asks(&mut out), 0, "not at once");
        dw.watch_ways(false, 12.0, &mut out);
        assert_eq!(asks(&mut out), 0, "not in portal space");
        dw.watch_ways(true, 12.0, &mut out);
        assert_eq!(asks(&mut out), 1);
        // Put off by the server, it stays shown and is asked again.
        dw.hear_route(&way(0, 1, 9, 2), 13.0);
        assert!(dw.quests.showing_way);
        assert_eq!(dw.quests.route, Some(Route::Pending));
        dw.watch_ways(true, 13.0 + super::quests::PUT_OFF_SECONDS, &mut out);
        assert_eq!(asks(&mut out), 1);
        // A real refusal ends it, with its reason kept to show.
        dw.hear_route(&way(0, 1, 4, 3), 20.0);
        assert!(!dw.quests.showing_way);
        assert_eq!(dw.quests.route, Some(Route::Cleared(4)));
        dw.landed = true;
        dw.watch_ways(true, 30.0, &mut out);
        dw.watch_ways(true, 40.0, &mut out);
        assert_eq!(asks(&mut out), 0, "nothing shown, nothing asked");
        // A new quest step while the way shows asks for the way to it.
        dw.show_way(true, &mut out);
        asks(&mut out);
        dw.quests.ask_way_again = true;
        dw.watch_ways(true, 50.0, &mut out);
        assert_eq!(asks(&mut out), 1);
    }

    #[test]
    fn the_header_s_age_is_that_of_the_page_shown() {
        use super::native::{
            ABILITIES_PAGE, BOARDS_PAGE, MARKET_PAGE, MODS_PAGE, MULE_PAGE, OVERVIEW_PAGE,
            QUESTS_PAGE, SERVER_PAGE,
        };
        let mut dw = DreamWeave::default();
        dw.bank.read_at = Some(10.0);
        dw.abilities.read_at = Some(20.0);
        dw.page = OVERVIEW_PAGE;
        assert_eq!(dw.page_read_at(), Some(Some(10.0)));
        dw.page = ABILITIES_PAGE;
        assert_eq!(dw.page_read_at(), Some(Some(20.0)));
        dw.page = BOARDS_PAGE;
        assert_eq!(dw.page_read_at(), Some(None), "the board shown is not read");
        // The Mods page shows each worn item's own assessment, which has no one time.
        for page in [QUESTS_PAGE, MODS_PAGE, MULE_PAGE, MARKET_PAGE, SERVER_PAGE] {
            dw.page = page;
            assert_eq!(dw.page_read_at(), None, "page {page} says nothing");
        }
    }

    #[test]
    fn where_the_character_is_is_asked_after_a_portal_only_while_the_server_does_not_say() {
        let mut dw = DreamWeave::default();
        let state = on("dreamweave");
        dw.follow(&state, None);
        let mut out = Outcome::default();
        let portal = |dw: &mut DreamWeave| {
            let mut s = on("dreamweave");
            s.teleporting = true;
            dw.follow(&s, None);
            s.teleporting = false;
            dw.follow(&s, None);
        };
        portal(&mut dw);
        assert!(dw.wanted.contains(&Ask::Realm), "not told yet: asked");
        dw.wanted.clear();
        // The answer to an ask that is out is not the server's own word.
        dw.asking = Some(Ask::Realm);
        dw.hear_line(
            "[REALM] id=0 inst=0 eph=0 name=Base World",
            1.0,
            None,
            &mut out,
        );
        dw.asking = None;
        portal(&mut dw);
        assert!(dw.wanted.contains(&Ask::Realm));
        dw.wanted.clear();
        // A line with no ask out is: after it the server is trusted to tell of each change.
        dw.hear_line(
            "[REALM] id=1 inst=0 eph=0 name=Weave Content 1",
            2.0,
            None,
            &mut out,
        );
        portal(&mut dw);
        assert!(!dw.wanted.contains(&Ask::Realm));
        assert_eq!(dw.realm.as_ref().map(|r| r.id), Some(1));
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
        assert!(dw.wanted.contains(&Ask::AbilityLearned));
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
    fn what_quests_pay_is_asked_for_only_while_find_quests_sorts_by_it() {
        use super::quests::{op, request};
        let mut dw = DreamWeave::default();
        dw.quests.subscribed = true;
        dw.quests.version = 11;
        let held = Some([7; 8]);
        dw.quests.catalog.held = held;
        (dw.page, dw.quest_view) = (super::native::QUESTS_PAGE, 2);
        let asks = |dw: &mut DreamWeave, now: f64| {
            let mut out = Outcome::default();
            dw.want_amounts(80, now, &mut out);
            out.requests
        };
        assert!(asks(&mut dw, 1.0).is_empty(), "sorted by level");
        dw.find_sort = 2;
        let ask = UiRequest::DreamWeaveMessage(request(op::AMOUNTS, 0, "", held));
        assert_eq!(asks(&mut dw, 2.0), std::slice::from_ref(&ask));
        assert!(asks(&mut dw, 3.0).is_empty(), "the answer is waited for");
        assert_eq!(asks(&mut dw, 9.0), [ask], "never answered");
        dw.quests.catalog.amounts = vec![None];
        assert!(asks(&mut dw, 20.0).is_empty(), "answered");
        dw.quests.version = 10;
        dw.quests.catalog.amounts_again();
        assert!(asks(&mut dw, 30.0).is_empty(), "a server before version 11");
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
