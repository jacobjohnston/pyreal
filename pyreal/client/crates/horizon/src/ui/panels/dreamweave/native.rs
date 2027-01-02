//! The DreamWeave window in the client's own look: a header with the character and when it was
//! read, and nine pages (Overview, Quests, Abilities, Mods, Bank, Mule, Market, Leaderboards,
//! Server) of cards, lists and buttons that act, each sending DreamWeave's own command. The Mods
//! page is drawn by the windows ([`crate::ui::panels::gear_mods`]), which hold the assessments.

pub mod guide_page;
pub mod kill_tasks_page;
pub mod market_page;
pub mod mule_fighting;
pub mod mule_page;
pub mod pins_page;

use super::bank::Takes;
use super::quests::CatalogEntry;
use super::{
    abilities, boards, catalog, guide, quest_find, quest_search, quests, server, web, xp_bonus,
    DreamWeave,
};
use crate::art::Family;
use crate::draw::Rect;
use crate::ui::game::GameState;
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Align, Painter, TextStyle};
use crate::ui::panels::monsters_tab::ago;
use crate::ui::quiet::Ask;
use crate::ui::Outcome;
use mule_page::RED;
use pyreal_client_contract::journal::short_time;

/// The pages, in their tabs' order.
pub const PAGES: [&str; 9] = [
    "Overview",
    "Quests",
    "Abilities",
    "Mods",
    "Bank",
    "Mule",
    "Market",
    "Leaderboards",
    "Server",
];

/// Each page's mark on its tab: one of the interface's own pieces.
const PAGE_MARKS: [&str; 9] = [
    "menu.character",
    "menu.journal",
    "menu.spellbook",
    "icon.cuirass",
    "icon.coins",
    "icon.chest",
    "icon.bag",
    "menu.allegiance",
    "menu.settings",
];

/// The pages' places among [`PAGES`].
pub const OVERVIEW_PAGE: usize = 0;
pub const QUESTS_PAGE: usize = 1;
/// The Quests page's views, in their tabs' order, and those of the dailies, the map pins and the
/// kill tasks. The last has a tab once the server has sent them.
pub const QUEST_VIEWS: [&str; 7] = [
    "Tracked",
    "Quest Log",
    "Find Quests",
    "Dailies",
    "Quest Stamps",
    "Map Pins",
    "Kill Tasks",
];
pub const DAILIES_VIEW: usize = 3;
pub const STAMPS_VIEW: usize = 4;
pub const PINS_VIEW: usize = 5;
pub const KILL_TASKS_VIEW: usize = 6;
pub const ABILITIES_PAGE: usize = 2;
pub const MODS_PAGE: usize = 3;
pub const BANK_PAGE: usize = 4;
pub const MULE_PAGE: usize = 5;
pub const MARKET_PAGE: usize = 6;
pub const BOARDS_PAGE: usize = 7;
pub const SERVER_PAGE: usize = 8;

/// The Bank page's amount and character boxes.
pub const AMOUNT_FIELD: u32 = 0x0D57_0001;
pub const TO_FIELD: u32 = 0x0D57_0002;

/// The quest views' search boxes: the first's id, one each, and a box's width and height with the
/// room under it, in layout units.
const QUEST_SEARCH_FIELD: u32 = 0x0D57_0030;
const SEARCH_W: f32 = 300.0;
pub const SEARCH_H: f32 = 30.0;

/// The Journal's colours for a timer that is ready and one still running.
const GREEN: u32 = crate::ui::panels::notebook::READY_COLOUR;
const YELLOW: u32 = crate::ui::panels::notebook::RUNNING_COLOUR;
const GREY: u32 = 0xFFA0_A0A0;
const GOLD: u32 = 0xFFFF_CF6A;
const BLUE: u32 = 0xFF6A_A8E8;

/// The bank's currencies: their names, and their letters in `/b`.
pub const CURRENCIES: [(&str, &str); 7] = [
    ("Pyreals", "p"),
    ("Luminance", "l"),
    ("Legendary Keys", "k"),
    ("Promissory Notes", "pn"),
    ("Trade Notes", "n"),
    ("Marks of the Hopeslayer", "m"),
    ("Peas", "pea"),
];

struct Styles {
    big: TextStyle,
    head: TextStyle,
    card: TextStyle,
    text: TextStyle,
    dim: TextStyle,
    number: TextStyle,
    small: TextStyle,
}

impl Styles {
    fn of(ctx: &Ctx<'_>) -> Self {
        let c = &ctx.colours;
        let s = |f, pt, col| TextStyle::new(f, pt, col).edge(c.edge());
        Self {
            big: s(Family::Heading, 24.0, c.heading()),
            head: s(Family::Heading, 17.0, c.heading()),
            card: s(Family::Heading, 15.0, c.heading()),
            text: s(Family::Body, 13.0, c.text()),
            dim: s(Family::Body, 12.0, c.dim()),
            number: s(Family::Heading, 22.0, c.text()),
            small: s(Family::Body, 9.0, c.text()),
        }
    }
}

/// A row of a quest list: its title, its state, what kind of quest it is, and under them what the
/// search found where the title does not show it.
struct QuestRow {
    title: String,
    state: String,
    kind: String,
    mark: Mark,
    colour: u32,
    why: String,
}

impl QuestRow {
    fn height(&self) -> f32 {
        if self.why.is_empty() {
            40.0
        } else {
            57.0
        }
    }
}

/// What a page needs from outside the window's own state.
#[derive(Debug)]
pub struct Page<'a> {
    pub state: &'a GameState,
    pub now: f64,
    pub typing: &'a mut u32,
    /// Luminance earned this session and per hour, from the Experience Tracker's numbers.
    pub luminance: Option<(u64, Option<f64>)>,
    /// The Activity card is on, so kill tasks put away from it can come back.
    pub activity_card: bool,
}

impl DreamWeave {
    /// One of the window's reads is out or waiting to go.
    fn busy(&self) -> bool {
        self.asking.is_some() || !self.wanted.is_empty()
    }

    /// What the read out, or else the next one, is reading, for the busy mark's tooltip.
    fn reading_now(&self) -> String {
        self.asking
            .or_else(|| self.wanted.front().copied())
            .map_or_else(|| "Reading from DreamWeave".to_owned(), |a| self.reads(a))
    }

    /// What `ask` reads, in words.
    fn reads(&self, ask: Ask) -> String {
        match ask {
            Ask::Bank => "Reading your bank".to_owned(),
            Ask::BankProceeds => "Reading where sale proceeds go".to_owned(),
            Ask::OfflineBonus => "Reading your offline bonus".to_owned(),
            Ask::Board(i) => boards::BOARDS.get(i).map_or_else(
                || "Reading a leaderboard".to_owned(),
                |b| format!("Reading the {} board", b.label),
            ),
            Ask::AbilityPoints => "Reading your class ability points".to_owned(),
            Ask::AbilityLearned => "Reading the abilities you have learned".to_owned(),
            Ask::AbilityList | Ask::AbilityEnhanced | Ask::AbilityTokens => {
                "Reading the class abilities".to_owned()
            }
            Ask::AbilityInfo => self.info_for.as_ref().map_or_else(
                || "Reading what the ability does".to_owned(),
                |a| format!("Reading what {a} does"),
            ),
            Ask::Realm => "Reading where you are".to_owned(),
            Ask::WebLogin => "Asking for a website sign-in code".to_owned(),
            Ask::Quests => "Reading your quests".to_owned(),
            Ask::MuleAccess => "Reading who can use your mule".to_owned(),
            Ask::MuleLog => "Reading your mule's activity".to_owned(),
            Ask::MuleSalvage => "Reading your mule's setting".to_owned(),
            Ask::MuleStatus => "Reading your mule's level".to_owned(),
            Ask::MuleRole | Ask::MuleElement => "Reading how your mule can fight".to_owned(),
            Ask::MuleSearch => "Searching the mules".to_owned(),
            Ask::MarketSearch => "Searching the in-game market".to_owned(),
            Ask::MarketVault => "Loading items from your mule".to_owned(),
            Ask::MarketMine => "Loading your listings".to_owned(),
            Ask::MarketHistory => "Loading your market history".to_owned(),
            Ask::Server(ask, _) => ask.reads.to_owned(),
        }
    }

    /// The busy mark and `label` in `r`, and `tip` over them.
    #[allow(clippy::too_many_arguments)]
    fn busy_at(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        style: &TextStyle,
        r: Rect,
        align: Align,
        label: &str,
        tip: String,
    ) {
        let area = kit::busy_text_in(p, style, r, align, ctx.time, label);
        if ctx.over_quiet(&area) {
            self.tip = Some((tip, Vec::new()));
        }
    }

    /// The busy mark alone in place of a value `ask` is reading, at the height of `style`.
    #[allow(clippy::too_many_arguments)]
    fn value_busy(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        style: &TextStyle,
        r: Rect,
        align: Align,
        ask: Ask,
    ) {
        let tip = self.reads(ask);
        self.busy_at(p, ctx, style, r, align, "", tip);
    }

    /// The window's body in the client's look. Gives the Mods page's place while it is shown,
    /// for the windows to draw it there.
    pub fn native(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        body: Rect,
        mut pg: Page<'_>,
        out: &mut Outcome,
    ) -> Option<Rect> {
        let k = p.scale;
        let st = Styles::of(ctx);
        self.links.clear();
        // A page number that names no page shows the Overview.
        if self.page >= PAGES.len() {
            self.page = OVERVIEW_PAGE;
        }
        let head = Rect::new(body.x, body.y, body.w, 58.0 * k);
        self.header(p, ctx, head, &pg, &st);
        // The tabs overlap each other a little, which the row's width makes up.
        #[allow(clippy::cast_precision_loss)]
        let overlap = 4.0 * k * (PAGES.len() - 1) as f32;
        let tabs = Rect::new(body.x, head.bottom(), body.w + overlap, 26.0 * k);
        let page = Rect::new(body.x, tabs.bottom(), body.w, body.bottom() - tabs.bottom());
        let before = self.page;
        let mut mark = |p: &mut Painter<'_>, i: usize, r: Rect, colour: u32| {
            if let Some(s) = p.piece(PAGE_MARKS[i]) {
                p.sprite(&s, r, colour);
            }
        };
        // The nine names share the row: at their own widths they do not fit it.
        kit::tabs_filling_on_marked(
            p,
            ctx,
            tabs,
            kit::window_page(p, page),
            &PAGES,
            &mut self.page,
            &mut mark,
        );
        if self.page != before {
            self.page_shown(self.page);
        }
        let inner = Rect::new(
            page.x + 10.0 * k,
            page.y + 10.0 * k,
            page.w - 20.0 * k,
            page.h - 18.0 * k,
        );
        match self.page {
            QUESTS_PAGE => self.quests_page(p, ctx, inner, &mut pg, &st, out),
            ABILITIES_PAGE => self.abilities_page(p, ctx, inner, &mut pg, &st, out),
            MODS_PAGE => return Some(inner),
            BANK_PAGE => self.bank_page(p, ctx, inner, pg, &st, out),
            MULE_PAGE => self.mule_page(p, ctx, inner, &mut pg, &st, out),
            MARKET_PAGE => self.market_page(p, ctx, inner, &mut pg, &st),
            BOARDS_PAGE => self.boards_page(p, ctx, inner, &pg, &st),
            SERVER_PAGE => self.server_page(p, ctx, inner, &st, out),
            _ => self.overview(p, ctx, inner, &pg, &st, out),
        }
        None
    }

    /// The page shown: what it shows is read again.
    pub fn page_shown(&mut self, page: usize) {
        match page {
            OVERVIEW_PAGE => {
                self.want(Ask::Bank);
                self.want(Ask::OfflineBonus);
                self.want(Ask::AbilityPoints);
            }
            ABILITIES_PAGE => {
                self.want(Ask::AbilityPoints);
                self.want(Ask::AbilityLearned);
                self.want(Ask::AbilityList);
                self.want(Ask::AbilityEnhanced);
                self.want(Ask::Bank);
                if self.catalog.wants_tokens() {
                    self.want(Ask::AbilityTokens);
                }
            }
            // The ranks say which mods work.
            MODS_PAGE => self.want(Ask::AbilityList),
            BANK_PAGE => {
                self.want(Ask::Bank);
                if self.proceeds_to_bank.is_none() {
                    self.want(Ask::BankProceeds);
                }
            }
            MULE_PAGE => self.mule_shown(),
            MARKET_PAGE => self.market_shown(),
            BOARDS_PAGE => self.want(Ask::Board(self.board)),
            // The Server page lists the server's own commands.
            SERVER_PAGE => self.commands_wanted = true,
            _ => {}
        }
    }

    /// Refresh pressed: the page shown is read again, and on the mule's Form and Fighting views
    /// its status too, though this login read it.
    pub fn refresh_shown(&mut self) {
        if self.page == MULE_PAGE && matches!(self.mule.view, 4 | 5) {
            self.mule.status_live = false;
            self.mule.style.again();
        }
        // An ability new to the trainers shows after a Refresh, once a login: the list is long.
        if self.page == ABILITIES_PAGE && !self.catalog.tokens_read {
            self.want(Ask::AbilityTokens);
        }
        self.page_shown(self.page);
    }

    /// When what the page shown holds was read, on the interface's clock. `None` for a page
    /// whose parts are read apart (quests, mods, mule, market) or not at all (server).
    #[must_use]
    pub fn page_read_at(&self) -> Option<Option<f64>> {
        match self.page {
            OVERVIEW_PAGE => Some(self.bank.read_at.or(self.bonus.read_at)),
            ABILITIES_PAGE => Some(self.abilities.read_at),
            BANK_PAGE => Some(self.bank.read_at),
            BOARDS_PAGE => Some(
                boards::BOARDS
                    .get(self.board)
                    .and_then(|b| self.boards.read.get(b.key))
                    .map(|(_, at)| *at),
            ),
            _ => None,
        }
    }

    fn header(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        r: Rect,
        pg: &Page<'_>,
        st: &Styles,
    ) {
        let k = p.scale;
        let s = pg.state;
        p.text(&st.big, r.x + 12.0 * k, r.y + 4.0 * k, &s.name);
        let bonus = if self.bonus.active(pg.now) {
            format!(
                "  ·  {} {} left",
                self.bonus.title(),
                xp_bonus::format(self.bonus.remaining(pg.now))
            )
        } else {
            String::new()
        };
        let sub = format!("Level {}  ·  DreamWeave{bonus}", s.level);
        p.text(&st.dim, r.x + 12.0 * k, r.y + 34.0 * k, &sub);
        let b = Rect::new(r.right() - 96.0 * k, r.y + 10.0 * k, 84.0 * k, 24.0 * k);
        // While a read is out, the button holds the busy mark in place of its label.
        let busy = self.busy();
        if kit::button(p, ctx, b, if busy { "" } else { "Refresh" }, !busy) {
            self.refresh_shown();
            self.dailies_refresh = (self.page, self.quest_view) == (QUESTS_PAGE, DAILIES_VIEW);
        }
        let mut fine = st.dim;
        fine.points = 11.0;
        if busy {
            let tip = self.reading_now();
            self.busy_at(p, ctx, &fine, b, Align::Centre, "Reading", tip);
        }
        // The age is that of what this page shows; a page with no one reading says nothing.
        let Some(read_at) = self.page_read_at() else {
            return;
        };
        let read = match (read_at, self.kept_from()) {
            (Some(at), _) if pg.now - at < 60.0 => "Updated just now".to_owned(),
            (Some(at), _) => format!("Updated {} min ago", ((pg.now - at) / 60.0).floor()),
            (None, Some(at)) => kept_words(pg.state.wall.saturating_sub(at)),
            (None, None) => "Not read yet".to_owned(),
        };
        let at = Rect::new(b.x - 200.0 * k, b.bottom() + 3.0 * k, 284.0 * k, 13.0 * k);
        p.text_in(&fine, at, Align::Right, &read);
    }

    fn overview(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        r: Rect,
        pg: &Page<'_>,
        st: &Styles,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        let gap = 10.0 * k;
        let cw = (r.w - gap) / 2.0;
        let ch = 130.0 * k;
        let cell =
            |col: f32, row: f32| Rect::new(r.x + (cw + gap) * col, r.y + (ch + gap) * row, cw, ch);
        let cards = [
            cell(0.0, 0.0),
            cell(1.0, 0.0),
            cell(0.0, 1.0),
            cell(1.0, 1.0),
            cell(0.0, 2.0),
            cell(1.0, 2.0),
        ];
        for c in cards {
            kit::card(p, c);
        }
        // Offline bonus.
        let c = pad(cards[0], k);
        titled(
            p,
            &st.card,
            c.x,
            c.y,
            Mark::Piece("icon.hourglass"),
            "Offline Bonus",
        );
        let left = self.bonus.remaining(pg.now);
        let number = Rect::new(c.x, c.y + 24.0 * k, c.w, 28.0 * k);
        let bonus_reading = self.reading(Ask::OfflineBonus);
        if self.bonus.read_at.is_some() {
            p.text(&st.number, c.x, c.y + 24.0 * k, &xp_bonus::format(left));
        } else if bonus_reading {
            self.value_busy(p, ctx, &st.number, number, Align::Left, Ask::OfflineBonus);
        } else {
            p.text(&st.number, c.x, c.y + 24.0 * k, "...");
        }
        let (state, colour) = match self.bonus.state {
            xp_bonus::State::Active => ("Being spent while you fight", GREEN),
            xp_bonus::State::Banking => ("Banking while you are idle", BLUE),
            xp_bonus::State::Off => ("Switched off, and still banking", st.dim.colour),
            xp_bonus::State::Empty => ("None banked", st.dim.colour),
            xp_bonus::State::Disabled => ("Off on this server", st.dim.colour),
            xp_bonus::State::Unknown if bonus_reading => ("Reading", st.dim.colour),
            xp_bonus::State::Unknown => ("Not read yet", st.dim.colour),
        };
        let mut sd = st.dim;
        sd.colour = colour;
        p.text(&sd, c.x, c.y + 56.0 * k, state);
        #[allow(clippy::cast_possible_truncation)]
        let fill = (left / self.bonus.cap.max(1.0)) as f32;
        kit::gauge(p, Rect::new(c.x, c.y + 74.0 * k, c.w, 10.0 * k), fill, GOLD);
        let pct = self.bonus.percent.unwrap_or(100);
        p.text(
            &st.dim,
            c.x,
            c.y + 88.0 * k,
            &format!("+{pct}% experience and luminance"),
        );
        let b = Rect::new(c.right() - 90.0 * k, c.y + 22.0 * k, 90.0 * k, 24.0 * k);
        let known = !matches!(
            self.bonus.state,
            xp_bonus::State::Unknown | xp_bonus::State::Disabled
        );
        let (label, command, tip) = if self.bonus.state == xp_bonus::State::Off {
            let tip = "Spend your banked time while you fight.";
            ("Turn On", "/offlinebonus on", tip)
        } else {
            let tip = "Keep your banked time for later. It goes on growing while the bonus is off.";
            ("Turn Off", "/offlinebonus off", tip)
        };
        self.bonus_button = b;
        if kit::button(p, ctx, b, label, known) {
            out.chat.push(command.to_owned());
        }
        if ctx.over(&b) {
            self.tip = Some((format!("{label} Offline Bonus"), vec![tip.to_owned()]));
        }
        // Bank.
        let c = pad(cards[1], k);
        titled(p, &st.card, c.x, c.y, Mark::Piece("icon.coins"), "Bank");
        let mut y = c.y + 24.0 * k;
        // One mark for the balances still to come, on the first.
        let mut bank_mark = self.reading(Ask::Bank);
        for name in ["Pyreals", "Luminance", "Legendary Keys"] {
            let v = self
                .bank
                .balances
                .iter()
                .find(|(n, _)| n.starts_with(name))
                .map(|(_, v)| v.clone());
            mark(
                p,
                currency_mark(name),
                Rect::new(c.x, y, 16.0 * k, 16.0 * k),
            );
            p.text(&st.dim, c.x + 22.0 * k, y, name);
            let row = Rect::new(c.x, y, c.w, 16.0 * k);
            match v {
                Some(v) => p.text_in(&st.text, row, Align::Right, &v),
                None if bank_mark => {
                    bank_mark = false;
                    self.value_busy(p, ctx, &st.text, row, Align::Right, Ask::Bank);
                    0.0
                }
                None if self.reading(Ask::Bank) => 0.0,
                None => p.text_in(&st.text, row, Align::Right, "..."),
            };
            y += 18.0 * k;
        }
        let b = Rect::new(
            c.right() - 90.0 * k,
            c.bottom() - 22.0 * k,
            90.0 * k,
            24.0 * k,
        );
        if kit::button(p, ctx, b, "Deposit", true) {
            self.deposit_asked = true;
        }
        // Class ability points.
        let c = pad(cards[2], k);
        titled(
            p,
            &st.card,
            c.x,
            c.y,
            Mark::Piece("menu.spellbook"),
            "Class Ability Points",
        );
        match self.abilities.available {
            Some(a) => {
                p.text(&st.number, c.x, c.y + 24.0 * k, &a.to_string());
            }
            None if self.reading(Ask::AbilityPoints) => {
                let at = Rect::new(c.x, c.y + 24.0 * k, 40.0 * k, 28.0 * k);
                self.value_busy(p, ctx, &st.number, at, Align::Left, Ask::AbilityPoints);
            }
            None => {
                p.text(&st.number, c.x, c.y + 24.0 * k, "...");
            }
        }
        let earned = self
            .abilities
            .earned
            .map_or(String::new(), |e| format!("available  ·  {e} earned"));
        p.text(&st.dim, c.x + 44.0 * k, c.y + 32.0 * k, &earned);
        let next = self.abilities.luminance.next.or_else(|| {
            self.abilities
                .luminance
                .bought
                .map(|b| self.abilities.luminance.curve.cost(b + 1))
        });
        if let Some(n) = next {
            p.text(
                &st.dim,
                c.x,
                c.y + 54.0 * k,
                &format!("Next point: {} luminance", short(n)),
            );
        }
        let b = Rect::new(
            c.right() - 120.0 * k,
            c.bottom() - 24.0 * k,
            120.0 * k,
            24.0 * k,
        );
        if kit::button(p, ctx, b, "Manage Abilities", true) {
            self.page = ABILITIES_PAGE;
            self.page_shown(ABILITIES_PAGE);
        }
        // Leaderboards.
        let c = pad(cards[3], k);
        titled(
            p,
            &st.card,
            c.x,
            c.y,
            Mark::Piece("menu.allegiance"),
            "Leaderboards",
        );
        let mut best: Vec<(u32, &str)> = boards::BOARDS
            .iter()
            .filter_map(|b| rank(&self.boards, b.key, &pg.state.name).map(|r| (r, b.label)))
            .collect();
        best.sort_unstable();
        let mut y = c.y + 26.0 * k;
        if best.is_empty() {
            p.text(&st.dim, c.x, y, "The boards are read in the background.");
        }
        for (r, label) in best.iter().take(3) {
            p.text(&st.text, c.x, y, label);
            p.text_in(
                &st.text,
                Rect::new(c.x, y, c.w, 16.0 * k),
                Align::Right,
                &format!("#{r}"),
            );
            y += 20.0 * k;
        }
        let b = Rect::new(
            c.right() - 120.0 * k,
            c.bottom() - 24.0 * k,
            120.0 * k,
            24.0 * k,
        );
        if kit::button(p, ctx, b, "All Boards", true) {
            self.page = BOARDS_PAGE;
            self.page_shown(BOARDS_PAGE);
        }
        // Experience.
        let c = pad(cards[4], k);
        let s = pg.state;
        titled(
            p,
            &st.card,
            c.x,
            c.y,
            Mark::Piece("menu.character"),
            "Experience",
        );
        p.text(
            &st.number,
            c.x,
            c.y + 24.0 * k,
            &format!("Level {}", s.level),
        );
        if let (Some(this), Some(next)) = (s.xp_this, s.xp_next) {
            #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
            // LINT-OK: a gauge's share, 0 to 1.
            let fill = (this as f64 / next.max(1) as f64) as f32;
            kit::gauge(p, Rect::new(c.x, c.y + 62.0 * k, c.w, 10.0 * k), fill, BLUE);
            let left = abilities::num(next.saturating_sub(this));
            for (i, line) in p
                .wrap(&st.dim, &format!("{left} to level {}", s.level + 1), c.w)
                .iter()
                .enumerate()
            {
                #[allow(clippy::cast_precision_loss)]
                p.text(&st.dim, c.x, c.y + 78.0 * k + 16.0 * k * i as f32, line);
            }
        }
        // This session.
        let c = pad(cards[5], k);
        titled(
            p,
            &st.card,
            c.x,
            c.y,
            Mark::Piece("icon.luminance"),
            "Luminance",
        );
        let banked = self
            .bank
            .luminance
            .and_then(|l| u64::try_from(l).ok())
            .map(abilities::num);
        match banked {
            Some(b) => {
                p.text(&st.number, c.x, c.y + 24.0 * k, &b);
            }
            None if self.reading(Ask::Bank) => {
                let at = Rect::new(c.x, c.y + 24.0 * k, c.w, 28.0 * k);
                self.value_busy(p, ctx, &st.number, at, Align::Left, Ask::Bank);
            }
            None => {
                p.text(&st.number, c.x, c.y + 24.0 * k, "...");
            }
        }
        p.text(&st.dim, c.x, c.y + 54.0 * k, "In the Bank");
        match pg.luminance {
            Some((earned, per_hour)) => {
                let c = Rect::new(c.x, c.y + 50.0 * k, c.w, c.h);
                p.text(&st.dim, c.x, c.y + 24.0 * k, "Earned This Session");
                p.text_in(
                    &st.text,
                    Rect::new(c.x, c.y + 24.0 * k, c.w, 16.0 * k),
                    Align::Right,
                    &abilities::num(earned),
                );
                p.text(&st.dim, c.x, c.y + 42.0 * k, "Per Hour");
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let ph = per_hour.map_or("...".to_owned(), |v| abilities::num(v.max(0.0) as u64));
                p.text_in(
                    &st.text,
                    Rect::new(c.x, c.y + 42.0 * k, c.w, 16.0 * k),
                    Align::Right,
                    &ph,
                );
            }
            None => {
                p.text(
                    &st.dim,
                    c.x,
                    c.y + 74.0 * k,
                    "The world keeps luminance per hour off.",
                );
            }
        }
        // Travel and account.
        let y = r.y + 3.0 * ch + 3.0 * gap + 2.0 * k;
        titled(p, &st.card, r.x, y, Mark::Piece("marker.portal"), "Go To");
        let row = Rect::new(r.x, y + 20.0 * k, r.w, 26.0 * k);
        let gap = 8.0 * k;
        let bw = (row.w - 3.0 * gap) / 4.0;
        let at = |i: f32| Rect::new(row.x + (bw + gap) * i, row.y, bw, row.h);
        if kit::button(p, ctx, at(0.0), "Drift Network", true) {
            out.chat.push("/dn".to_owned());
        }
        if kit::button(p, ctx, at(1.0), "Town Network", true) {
            out.chat.push("/tn".to_owned());
        }
        // The game's own Marketplace recall.
        if kit::button(p, ctx, at(2.0), "Marketplace", true) {
            out.chat.push("@mp".to_owned());
        }
        // Leaving an instance, only while in one.
        if self.realm.as_ref().is_some_and(|r| r.instance)
            && kit::button(p, ctx, at(3.0), "Leave Instance", true)
        {
            out.chat.push("/exitinst".to_owned());
        }
    }

    fn bank_page(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        r: Rect,
        pg: Page<'_>,
        st: &Styles,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        let lw = r.w * 0.48;
        let list = Rect::new(r.x, r.y + 24.0 * k, lw, r.h - 24.0 * k);
        titled(p, &st.head, r.x, r.y, Mark::Piece("icon.coins"), "Balances");
        kit::well(p, list);
        let mut y = list.y + 8.0 * k;
        if self.bank.balances.is_empty() {
            if self.reading(Ask::Bank) {
                let tip = self.reads(Ask::Bank);
                self.busy_at(
                    p,
                    ctx,
                    &st.dim,
                    list,
                    Align::Centre,
                    "Reading your bank",
                    tip,
                );
            } else {
                p.text_in(&st.dim, list, Align::Centre, "Not read yet.");
            }
        }
        for (name, value) in &self.bank.balances {
            let short = name.split(" (").next().unwrap_or(name);
            mark(
                p,
                currency_mark(short),
                Rect::new(list.x + 8.0 * k, y - 2.0 * k, 20.0 * k, 20.0 * k),
            );
            p.text(&st.dim, list.x + 34.0 * k, y, short);
            p.text_in(
                &st.text,
                Rect::new(list.x, y, list.w - 10.0 * k, 16.0 * k),
                Align::Right,
                value,
            );
            y += 22.0 * k;
        }
        if let Some(alt) = &self.bank.alt_bonus {
            for line in p.wrap(&st.dim, alt, list.w - 20.0 * k) {
                p.text(&st.dim, list.x + 10.0 * k, y, &line);
                y += 16.0 * k;
            }
        }
        // The form.
        let fx = r.x + lw + 16.0 * k;
        let fw = r.right() - fx;
        titled(p, &st.head, fx, r.y, Mark::Piece("icon.note"), "Move Money");
        let acts = ["Deposit", "Withdraw", "Transfer"];
        if let Some(i) = kit::radios(
            p,
            ctx,
            Rect::new(fx, r.y + 28.0 * k, fw, 22.0 * k),
            &acts,
            Some(self.bank_act),
        ) {
            self.bank_act = i;
        }
        p.text(&st.dim, fx, r.y + 62.0 * k, "Currency");
        // Only what the action takes is offered.
        let offered: Vec<usize> = (0..CURRENCIES.len())
            .filter(|i| super::bank::takes(self.bank_act, CURRENCIES[*i].1) != Takes::No)
            .collect();
        if !offered.contains(&self.bank_cur) {
            self.bank_cur = offered.first().copied().unwrap_or(0);
        }
        let names: Vec<&str> = offered.iter().map(|i| CURRENCIES[*i].0).collect();
        let at = offered
            .iter()
            .position(|i| *i == self.bank_cur)
            .unwrap_or(0);
        if let Some(i) = kit::stepper(
            p,
            ctx,
            Rect::new(fx, r.y + 80.0 * k, fw, 24.0 * k),
            &names,
            at,
        ) {
            self.bank_cur = offered.get(i).copied().unwrap_or(self.bank_cur);
        }
        let letter = CURRENCIES[self.bank_cur].1;
        let whole = super::bank::takes(self.bank_act, letter) == Takes::All;
        if whole {
            let note = "The bank takes all of these that you carry.";
            p.text(&st.dim, fx, r.y + 136.0 * k, note);
        } else {
            let label = match (self.bank_act, letter) {
                (1, "k") => "Amount, in Key Uses",
                (1, "n") => "Number of Notes",
                _ => "Amount",
            };
            p.text(&st.dim, fx, r.y + 114.0 * k, label);
            kit::text_box(
                p,
                ctx,
                Rect::new(fx, r.y + 132.0 * k, fw, 24.0 * k),
                &mut self.amount,
                pg.typing,
                AMOUNT_FIELD,
            );
        }
        let mut y = r.y + 166.0 * k;
        if self.bank_act == 2 {
            p.text(&st.dim, fx, y, "To Character");
            kit::text_box(
                p,
                ctx,
                Rect::new(fx, y + 18.0 * k, fw, 24.0 * k),
                &mut self.to,
                pg.typing,
                TO_FIELD,
            );
            y += 52.0 * k;
        }
        let verb = if whole {
            "Deposit All"
        } else {
            acts[self.bank_act]
        };
        let b = Rect::new(fx, y, 110.0 * k, 26.0 * k);
        let command = super::bank::form_command(self.bank_act, letter, &self.amount, &self.to);
        if kit::button(p, ctx, b, verb, command.is_some()) {
            out.chat.extend(command);
            self.want(Ask::Bank);
        }
        let all = Rect::new(b.right() + 8.0 * k, y, fw - 118.0 * k, 26.0 * k);
        if kit::button(p, ctx, all, "Deposit Everything", true) {
            self.deposit_asked = true;
        }
        y += 40.0 * k;
        let note = "Luminance can be deposited but not taken out. Pyreals are shared by every character on the account.";
        for line in p.wrap(&st.dim, note, fw) {
            p.text(&st.dim, fx, y, &line);
            y += 16.0 * k;
        }
        y += 10.0 * k;
        // The switch shows what the server says, so it waits until that is read.
        let row = Rect::new(fx, y, fw, 22.0 * k);
        let label = "Put Sale Proceeds in the Bank";
        match self.proceeds_to_bank {
            Some(now_on) => {
                if let Some(on) = kit::check_row(p, ctx, row, now_on, &st.text, label) {
                    self.proceeds_to_bank = Some(on);
                    out.chat
                        .push(format!("/b ad {}", if on { "on" } else { "off" }));
                }
            }
            None if self.reading(Ask::BankProceeds) => {
                self.value_busy(p, ctx, &st.dim, row, Align::Left, Ask::BankProceeds);
            }
            None => {
                p.text(
                    &st.dim,
                    row.x,
                    row.y + 3.0 * k,
                    "Sale proceeds: not read yet.",
                );
            }
        }
        if ctx.over(&row) {
            let tip = "On, what a vendor pays you goes to your bank. Off, it comes as coins in your pack.";
            self.tip = Some((label.to_owned(), vec![tip.to_owned()]));
        }
    }

    fn boards_page(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        r: Rect,
        pg: &Page<'_>,
        st: &Styles,
    ) {
        let k = p.scale;
        let lw = 210.0 * k;
        let list = Rect::new(r.x, r.y, lw, r.h - 26.0 * k);
        kit::well(p, list);
        let row_h = 21.0 * k;
        for (i, b) in boards::BOARDS.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let y = list.y + 4.0 * k + row_h * i as f32;
            let row = Rect::new(list.x + 4.0 * k, y, list.w - 8.0 * k, row_h);
            if i == self.board {
                p.fill(row, 0x40C8_A862);
            } else if ctx.over(&row) {
                p.fill(row, 0x20FF_FFFF);
            }
            if ctx.input.clicked(&row) {
                self.board = i;
                // A board read over a minute ago is read again when it is chosen.
                let fresh = self.boards.read.get(b.key);
                if fresh.is_none_or(|(_, at)| pg.now - at > 60.0) {
                    self.want(Ask::Board(i));
                }
            }
            p.text_in(
                &st.text,
                Rect::new(row.x + 6.0 * k, y, row.w, row_h),
                Align::Left,
                b.label,
            );
            let mine = rank(&self.boards, b.key, &pg.state.name)
                .map_or(String::new(), |r| format!("#{r}"));
            p.text_in(
                &st.dim,
                Rect::new(row.x, y, row.w - 6.0 * k, row_h),
                Align::Right,
                &mine,
            );
        }
        let left = boards::BOARDS
            .iter()
            .filter(|b| !self.boards.read.contains_key(b.key))
            .count();
        let foot_at = Rect::new(r.x, list.bottom() + 6.0 * k, list.w, 16.0 * k);
        if left == 0 {
            p.text(&st.dim, r.x, foot_at.y, "Every board is up to date.");
        } else if !self.sweep.is_empty() {
            let tip = match self.asking {
                Some(a @ Ask::Board(_)) => self.reads(a),
                _ => "Reading the leaderboards".to_owned(),
            };
            let label = format!("Reading the boards: {left} to go.");
            self.busy_at(p, ctx, &st.dim, foot_at, Align::Left, &label, tip);
        } else {
            let foot = format!("Reading the boards in the background: {left} to go.");
            p.text(&st.dim, r.x, foot_at.y, &foot);
        }
        // The board shown.
        let x = list.right() + 14.0 * k;
        let w = r.right() - x;
        let b = boards::BOARDS[self.board];
        let reading = self.boards.shown(b.key);
        let title = reading.map_or(b.label, |r| {
            if r.title.is_empty() {
                b.label
            } else {
                r.title.as_str()
            }
        });
        p.text(&st.head, x, r.y, title);
        p.text(&st.dim, x, r.y + 24.0 * k, b.help);
        let table = Rect::new(x, r.y + 48.0 * k, w, list.bottom() - r.y - 48.0 * k);
        kit::well(p, table);
        let Some(reading) = reading else {
            let ask = Ask::Board(self.board);
            if self.reading(ask) {
                let tip = self.reads(ask);
                self.busy_at(
                    p,
                    ctx,
                    &st.dim,
                    table,
                    Align::Centre,
                    "Reading the board",
                    tip,
                );
            } else {
                p.text_in(&st.dim, table, Align::Centre, "Not read yet.");
            }
            return;
        };
        let mut y = table.y + 6.0 * k;
        if !reading.note.is_empty() {
            for line in p.wrap(&st.dim, &reading.note, table.w - 20.0 * k) {
                p.text(&st.dim, table.x + 10.0 * k, y, &line);
                y += 16.0 * k;
            }
        }
        let you = pg.state.name.as_str();
        for row in reading.rows.iter().chain(reading.below.iter()) {
            if y + 20.0 * k > table.bottom() {
                break;
            }
            let rr = Rect::new(table.x + 4.0 * k, y, table.w - 8.0 * k, 20.0 * k);
            let mine = boards::yours(row, b.key, you);
            if mine {
                p.fill(rr, 0x40C8_A862);
            }
            let mut style = st.text;
            if mine {
                style.colour = GOLD;
            }
            p.text_in(
                &st.dim,
                Rect::new(rr.x + 6.0 * k, y, 40.0 * k, rr.h),
                Align::Left,
                &format!("{}.", row.rank),
            );
            p.text_in(
                &style,
                Rect::new(rr.x + 48.0 * k, y, rr.w * 0.5, rr.h),
                Align::Left,
                &row.name,
            );
            let value = if row.detail.is_empty() {
                row.value.clone()
            } else {
                format!("{}  {}", row.value, row.detail)
            };
            p.text_in(
                &style,
                Rect::new(rr.x, y, rr.w - 6.0 * k, rr.h),
                Align::Right,
                &value,
            );
            y += 20.0 * k;
        }
    }

    /// The Quests page: the tracked quest and its steps, the quest log, every quest DreamWeave has
    /// a guide for, the dailies, the quest stamps and the map pins.
    fn quests_page(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        r: Rect,
        pg: &mut Page<'_>,
        st: &Styles,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        let tabs = Rect::new(r.x, r.y, r.w, 24.0 * k);
        let page = Rect::new(r.x, tabs.bottom(), r.w, r.bottom() - tabs.bottom());
        let before = self.quest_view;
        self.quest_says.clear();
        let mut views = &QUEST_VIEWS[..];
        if !self.has_kill_tasks() {
            views = &QUEST_VIEWS[..KILL_TASKS_VIEW];
            self.quest_view = self.quest_view.min(PINS_VIEW);
        }
        // The stamps' tab counts what waits to be claimed.
        let waiting: usize = self
            .quests
            .stamps
            .as_ref()
            .map_or(0, |s| s.waiting().iter().sum());
        let stamps = format!("{} ({waiting})", QUEST_VIEWS[STAMPS_VIEW]);
        let mut labels = views.to_vec();
        if waiting > 0 {
            labels[STAMPS_VIEW] = &stamps;
        }
        kit::inner_tabs_on(p, ctx, tabs, page, &labels, &mut self.quest_view);
        if self.quest_view != before {
            self.quest_scroll = 0.0;
            if self.quest_view == 1 {
                self.log_page = 0;
                self.read_log(pg.now, out);
            }
        }
        let body = Rect::new(r.x, page.y + 8.0 * k, r.w, page.h - 8.0 * k);
        // The dailies wait on the quest timers, not the tracker: the windows draw them here.
        if self.quest_view == DAILIES_VIEW {
            self.dailies_at = Some(body);
            return;
        }
        if self.quest_view == PINS_VIEW {
            self.pins_view(p, ctx, body, pg, st, out);
            return;
        }
        let q = &self.quests;
        let note = if !q.subscribed {
            Some("The quest tracker starts once you are in the world.")
        } else if q.disabled {
            Some("DreamWeave has the quest tracker off for this character.")
        } else if self.tracker_waiting(pg.now) {
            let at = Rect::new(body.x, body.y, body.w, 16.0 * k);
            let label = "Waiting for DreamWeave's quest tracker";
            let tip = "Reading your quest tracker".to_owned();
            self.busy_at(p, ctx, &st.dim, at, Align::Left, label, tip);
            return;
        } else if q.version == 0 {
            Some("DreamWeave's quest tracker has not answered.")
        } else {
            None
        };
        if let Some(n) = note {
            p.text(&st.dim, body.x, body.y, n);
            return;
        }
        match self.quest_view {
            0 => self.tracked_view(p, ctx, body, pg, st, out),
            1 => self.log_view(p, ctx, body, pg, st, out),
            2 => self.find_view(p, ctx, body, pg, st, out),
            KILL_TASKS_VIEW => self.kill_tasks_view(p, ctx, body, pg, st, out),
            _ => self.stamps_view(p, ctx, body, st),
        }
    }

    /// The search box of the quest view shown, over its list's left end at `(x, y)`. The words
    /// typed in it.
    pub fn quest_search_box(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        (x, y): (f32, f32),
        typing: &mut u32,
    ) -> Vec<String> {
        let k = p.scale;
        let r = Rect::new(x, y, SEARCH_W * k, 24.0 * k);
        self.quest_search_at = r;
        let view = self.quest_view;
        let Some(text) = self.quest_searches.get_mut(view) else {
            return Vec::new();
        };
        let before = text.clone();
        #[allow(clippy::cast_possible_truncation)] // LINT-OK: one of seven views.
        let id = QUEST_SEARCH_FIELD + view as u32;
        kit::filter_box(p, ctx, r, text, typing, id, "Search");
        if *text != before {
            self.quest_scroll = 0.0;
            self.kill_scroll = 0.0;
        }
        let on_clear = !text.is_empty() && ctx.input.hover(&kit::clear_rect(r));
        if ctx.over_quiet(&r) && !on_clear {
            let (of, what) = match view {
                DAILIES_VIEW => (
                    "Type words from an activity's name, the heading above it, the town or area where it is, or its contact. The contact is the character you speak to.",
                    "activities",
                ),
                KILL_TASKS_VIEW => (
                    "Type words from a kill task's name, from the name of its NPC, or from the name of the creature to kill.",
                    "kill tasks",
                ),
                _ => (
                    "Type words from a quest's name, from the name of who gives the quest, or from its rewards.",
                    "quests",
                ),
            };
            let all = format!(
                "Only {what} that match all of your words stay in the list. The start of a word is enough."
            );
            ctx.tip("Search", vec![of.to_owned(), all]);
        }
        quest_search::words(text)
    }

    /// What is said beside a quest list while no quest is shown, a line each.
    fn quest_words(&mut self, p: &mut Painter<'_>, at: Rect, says: Vec<String>, st: &Styles) {
        let k = p.scale;
        let mut y = at.y + 4.0 * k;
        for line in &says {
            for part in p.wrap(&st.dim, line, at.w) {
                p.text(&st.dim, at.x, y, &part);
                y += 17.0 * k;
            }
        }
        self.quest_says = says;
    }

    fn tracked_view(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        r: Rect,
        pg: &Page<'_>,
        st: &Styles,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        self.part_buttons.clear();
        let Some(t) = self.quests.tracked.clone().filter(|t| t.has_quest) else {
            p.text(&st.text, r.x, r.y, "You are not tracking a quest.");
            p.text(
                &st.dim,
                r.x,
                r.y + 20.0 * k,
                "Track one from the Quest Log or Find Quests, or let DreamWeave pick one.",
            );
            let b = Rect::new(r.x, r.y + 48.0 * k, 190.0 * k, 26.0 * k);
            // From version 9 the pick is offered first.
            let label = if self.quests.version >= quests::OFFERS {
                "Pick a Random Quest"
            } else {
                "Track a Random Quest"
            };
            if kit::button(p, ctx, b, label, true) {
                self.quest_request(quests::op::RANDOM, 0, "", pg.now, out);
            }
            let b2 = Rect::new(b.right() + 8.0 * k, b.y, 170.0 * k, 26.0 * k);
            if kit::button(p, ctx, b2, "Open the Quest Log", true) {
                self.quest_view = 1;
                self.log_page = 0;
                self.read_log(pg.now, out);
            }
            self.stamps_strip(p, r, st);
            return;
        };
        let mut y = r.y;
        mark(
            p,
            Mark::Piece("menu.journal"),
            Rect::new(r.x, y - 1.0 * k, 18.0 * k, 18.0 * k),
        );
        self.linked_line(p, ctx, &st.head, r.x + 24.0 * k, y, 22.0 * k, &t.title, out);
        y += 24.0 * k;
        let mut about = vec![format!("{} quest", t.kind.word())];
        if t.levels.0 > 0 || t.levels.1 > 0 {
            about.push(levels(t.levels.0, t.levels.1));
        }
        let wall = pg.state.wall;
        if t.complete {
            about.push(match self.quests.until(t.available_at, wall) {
                Some(s) => format!("done, again in {}", span(s)),
                None => "done".to_owned(),
            });
        } else if t.season_closed {
            about.push("out of season".to_owned());
        }
        p.text(&st.dim, r.x, y, &about.join("  ·  "));
        y += 24.0 * k;
        let current = t.current();
        let w = r.w;
        let foot = r.bottom() - 26.0 * k - 72.0 * k;
        for (i, s) in t.steps.iter().enumerate() {
            if s.state == quests::StepState::Hidden || y > foot {
                continue;
            }
            y = self.step_row(
                p,
                ctx,
                r.x,
                y,
                w,
                s,
                &(i + 1).to_string(),
                current == Some(i),
                (i, None),
                pg,
                st,
                out,
            );
            // The quest this step wraps, under it.
            if let Some(subs) = t
                .subs
                .as_ref()
                .filter(|s| usize::from(s.parent) == i && !t.complete)
            {
                // The parts of one step leave room for a button that shows the way to each.
                let mut room = 0.0;
                if subs.any_order && y <= foot {
                    let says = "These can be done in any order.";
                    p.text(&st.dim, r.x + 24.0 * k, y - 4.0 * k, says);
                    y += 18.0 * k;
                    room = 92.0 * k;
                }
                for (j, sub) in subs.steps.iter().enumerate() {
                    if sub.state == quests::StepState::Hidden || y > foot {
                        continue;
                    }
                    #[allow(clippy::cast_possible_truncation)]
                    let letter = char::from(b'a' + (j as u8 % 26));
                    let on = subs.current.map(usize::from) == Some(j);
                    if subs.has_place(j) {
                        let b = Rect::new(r.x + w - 84.0 * k, y - 3.0 * k, 84.0 * k, 22.0 * k);
                        let lit = self.part_lit(j);
                        let label = if lit {
                            kill_tasks_page::STOP
                        } else {
                            kill_tasks_page::DIRECTIONS
                        };
                        self.part_buttons.push((j, b));
                        if kit::button_lit(p, ctx, b, label, true, lit) {
                            self.part_way(i, j, pg.now, out);
                        }
                    }
                    y = self.step_row(
                        p,
                        ctx,
                        r.x + 24.0 * k,
                        y,
                        w - 24.0 * k - room,
                        sub,
                        &format!("{}{letter}", i + 1),
                        on,
                        (i, Some(j)),
                        pg,
                        st,
                        out,
                    );
                    if subs.any_order && on && current == Some(i) {
                        y = self.quest_legs(p, ctx, r.x + 48.0 * k, y, st, out);
                    }
                }
            }
            // The way there, leg by leg, under the step the player is on, or under its part.
            let in_part = t
                .subs
                .as_ref()
                .is_some_and(|s| usize::from(s.parent) == i && s.any_order && s.current.is_some());
            if current == Some(i) && !in_part {
                y = self.quest_legs(p, ctx, r.x + 48.0 * k, y, st, out);
            }
        }
        if !t.rewards.is_empty() && y < foot {
            y += 6.0 * k;
            titled(
                p,
                &st.card,
                r.x,
                y,
                Mark::Piece("menu.inventory"),
                "Rewards",
            );
            y += 22.0 * k;
            let span = quests::level_span(pg.state.xp_next, pg.state.xp_capped);
            let shown: Vec<String> = t
                .rewards
                .iter()
                .map(|l| quests::reward_text(l, span))
                .collect();
            let text = shown.join("  ·  ");
            let n = self.linked_text(p, ctx, &st.text, r.x, y, w, 17.0 * k, &text, out);
            #[allow(clippy::cast_precision_loss)]
            let over = Rect::new(r.x, y, w, 17.0 * k * n as f32);
            if ctx.over(&over) && self.tip.is_none() {
                self.tip = share_tip(&t.rewards, span, pg.state.level);
            }
        }
        // Its buttons, and the stamps under them.
        let by = r.bottom() - 72.0 * k - 30.0 * k;
        let mut labels = vec![
            "Untrack",
            if self.quests.showing_way {
                "Hide the Way"
            } else {
                "Show the Way"
            },
        ];
        let wiki = t.wiki.starts_with("https://") || t.wiki.starts_with("http://");
        if wiki {
            labels.push("Open Wiki Page");
        }
        if t.manual_finish && !t.complete {
            labels.push("I Have Done It");
        }
        #[allow(clippy::cast_precision_loss)]
        let bw = (w - 8.0 * k * (labels.len() - 1) as f32) / labels.len() as f32;
        for (i, label) in labels.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let b = Rect::new(r.x + (bw + 8.0 * k) * i as f32, by, bw, 26.0 * k);
            let lit = *label == "Hide the Way";
            if kit::button_lit(p, ctx, b, label, true, lit) {
                match *label {
                    "Untrack" => {
                        self.quest_request(quests::op::UNTRACK, 0, "", pg.now, out);
                    }
                    "Show the Way" => self.show_way(true, out),
                    "Hide the Way" => self.show_way(false, out),
                    "Open Wiki Page" => {
                        out.requests
                            .push(pyreal_client_contract::UiRequest::ChatLinkClicked(
                                t.wiki.clone(),
                            ))
                    }
                    _ => {
                        self.quest_request(quests::op::DONE, 0, "", pg.now, out);
                    }
                }
            }
        }
        if let Some(quests::Route::Cleared(why)) = self.quests.route {
            let says = quests::reason_words(why);
            p.text(&st.dim, r.x, by - 20.0 * k, says);
        }
        self.stamps_strip(p, r, st);
    }

    /// The way to the tracked quest's place, leg by leg, while it is shown. Where the next row
    /// starts.
    fn quest_legs(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        x: f32,
        mut y: f32,
        st: &Styles,
        out: &mut Outcome,
    ) -> f32 {
        let line = 17.0 * p.scale;
        let Some(quests::Route::Legs { current, legs }) = self
            .quests
            .route
            .clone()
            .filter(|_| self.quests.showing_way)
        else {
            return y;
        };
        for (j, leg) in legs.iter().enumerate() {
            let mut style = st.dim;
            if j == usize::from(current) {
                style.colour = GOLD;
            }
            let text = format!("{}. {}", j + 1, leg.label);
            self.linked_line(p, ctx, &style, x, y, line, &text, out);
            y += line;
        }
        y + 6.0 * p.scale
    }

    /// One step: its mark, its words, its count, and a box to mark it done where DreamWeave lets
    /// it be marked. Where the next row starts.
    #[allow(clippy::too_many_arguments)]
    fn step_row(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        x: f32,
        y: f32,
        w: f32,
        s: &quests::Step,
        number: &str,
        current: bool,
        at: (usize, Option<usize>),
        pg: &Page<'_>,
        st: &Styles,
        out: &mut Outcome,
    ) -> f32 {
        let k = p.scale;
        let m = match s.state {
            quests::StepState::Done => Mark::Piece("control.check"),
            _ if current => Mark::Piece("focus.pointer"),
            _ => Mark::Piece("control.box"),
        };
        mark(p, m, Rect::new(x, y, 16.0 * k, 16.0 * k));
        let mut style = if s.state == quests::StepState::Done {
            st.dim
        } else {
            st.text
        };
        if current {
            style.colour = GOLD;
        }
        let mut words = format!("{number}. {}", s.text);
        if s.optional {
            words.push_str(" (optional)");
        }
        let right = 110.0 * k;
        let lines = self.linked_text(
            p,
            ctx,
            &style,
            x + 24.0 * k,
            y,
            w - 24.0 * k - right,
            16.0 * k,
            &words,
            out,
        );
        if let Some((have, need)) = s.counter {
            p.text_in(
                &st.card,
                Rect::new(x, y, w - 30.0 * k, 16.0 * k),
                Align::Right,
                &format!("{have} / {need}"),
            );
        }
        if s.markable || s.marked {
            let b = Rect::new(x + w - 20.0 * k, y - 1.0 * k, 18.0 * k, 18.0 * k);
            if kit::checkbox(p, ctx, b, s.marked).is_some() {
                let page = u16::try_from(at.0).unwrap_or(0)
                    | at.1.map_or(0, |j| u16::try_from(j + 1).unwrap_or(0) << 8);
                let id = self
                    .quests
                    .tracked
                    .as_ref()
                    .map(|t| t.id.clone())
                    .unwrap_or_default();
                let op = if s.marked {
                    quests::op::UNMARK
                } else {
                    quests::op::MARK
                };
                self.quest_request(op, page, &id, pg.now, out);
            }
        }
        #[allow(clippy::cast_precision_loss)]
        let tall = 16.0 * k * lines.max(1) as f32;
        y + tall + 8.0 * k
    }

    /// The quest stamps along the foot of the tracked quest's view.
    fn stamps_strip(&self, p: &mut Painter<'_>, r: Rect, st: &Styles) {
        let k = p.scale;
        let Some(s) = self.quests.stamps.as_ref().filter(|s| s.enabled) else {
            return;
        };
        let foot = Rect::new(r.x, r.bottom() - 64.0 * k, r.w, 64.0 * k);
        kit::card(p, foot);
        let c = Rect::new(
            foot.x + 12.0 * k,
            foot.y + 8.0 * k,
            foot.w - 24.0 * k,
            foot.h - 16.0 * k,
        );
        titled(
            p,
            &st.card,
            c.x,
            c.y,
            Mark::Piece("icon.stamp"),
            "Quest Stamps",
        );
        p.text(
            &st.dim,
            c.x + 150.0 * k,
            c.y,
            &format!(
                "{} on this account  ·  {} by this character",
                s.account, s.own
            ),
        );
        if let Some(next) = s.next() {
            // Milestones count the account's best, as the ladder does.
            let best = s.high_water.max(s.account);
            #[allow(clippy::cast_precision_loss)]
            let fill = best as f32 / next.threshold.max(1) as f32;
            kit::gauge(
                p,
                Rect::new(c.x, c.y + 24.0 * k, c.w * 0.55, 10.0 * k),
                fill,
                GOLD,
            );
            let to_go = next.threshold.saturating_sub(best);
            p.text(
                &st.dim,
                c.x + c.w * 0.55 + 10.0 * k,
                c.y + 20.0 * k,
                &format!("Next: {}, {to_go} to go", next.threshold),
            );
        }
        let waiting: usize = s.waiting().iter().sum();
        if waiting > 0 {
            let says = if waiting == 1 {
                "1 reward to claim".to_owned()
            } else {
                format!("{waiting} rewards to claim")
            };
            p.text_in(
                &st.text,
                Rect::new(c.x, c.y, c.w, 16.0 * k),
                Align::Right,
                &says,
            );
        }
    }

    fn log_view(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        r: Rect,
        pg: &mut Page<'_>,
        st: &Styles,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        let lw = SEARCH_W * k;
        let typed = self.quest_search_box(p, ctx, (r.x, r.y), pg.typing);
        let list = Rect::new(r.x, r.y + SEARCH_H * k, lw, r.h - SEARCH_H * k);
        kit::well(p, list);
        let Some(log) = self.quests.log.clone() else {
            if self.log_waiting(pg.now) {
                let tip = "Reading your quest log".to_owned();
                self.busy_at(
                    p,
                    ctx,
                    &st.dim,
                    list,
                    Align::Centre,
                    "Reading the quest log",
                    tip,
                );
            } else {
                p.text_in(&st.dim, list, Align::Centre, "The quest log has not come.");
            }
            return;
        };
        let found = self.log_found(&log, &typed, pg.state);
        let rows: Vec<QuestRow> = found
            .iter()
            .map(|(i, why)| {
                let e = &log.entries[*i];
                let (state, mark, colour) = log_state(e, &self.quests, pg.state.wall);
                QuestRow {
                    title: e.title.clone(),
                    state,
                    kind: format!("{}  ·  {}", e.kind.word(), levels(e.levels.0, e.levels.1)),
                    mark,
                    colour,
                    why: why.clone(),
                }
            })
            .collect();
        let row_of = |chosen: Option<usize>| found.iter().position(|(i, _)| Some(*i) == chosen);
        if let Some(i) = self.list_rows(p, ctx, list, &rows, row_of(self.log_chosen), st) {
            self.log_chosen = found.get(i).map(|(i, _)| *i);
        }
        // The catalog knows more of each, once it has come.
        let known = |dw: &Self, i: usize| {
            let id = &log.entries.get(i)?.id;
            let all = &dw.quests.catalog.entries;
            let at = all.iter().position(|e| e.id.eq_ignore_ascii_case(id))?;
            Some(dw.quest_lines(at, pg.state).0)
        };
        if let Some(i) = self.row_over.and_then(|i| Some(found.get(i)?.0)) {
            if let Some(lines) = known(self, i) {
                self.coloured_tip(&log.entries[i].title, lines);
            }
        }
        // The quest chosen, while the search finds it.
        let x = list.right() + 14.0 * k;
        let w = r.right() - x;
        let chosen = self
            .log_chosen
            .filter(|_| row_of(self.log_chosen).is_some());
        let Some(e) = chosen.and_then(|i| log.entries.get(i)).cloned() else {
            let says = self.log_says(found.len(), !typed.is_empty());
            self.quest_words(p, Rect::new(x, list.y, w, list.h), says, st);
            return;
        };
        let mut y = list.y;
        self.linked_line(p, ctx, &st.head, x, y, 22.0 * k, &e.title, out);
        y += 26.0 * k;
        let (state, _, colour) = log_state(&e, &self.quests, pg.state.wall);
        let own = vec![
            (
                format!(
                    "{} quest, {}",
                    e.kind.word(),
                    levels(e.levels.0, e.levels.1)
                ),
                0,
            ),
            (state, colour),
            if e.exclusive {
                (
                    "Exclusive: it cannot be done beside certain others.".to_owned(),
                    0,
                )
            } else {
                (String::new(), 0)
            },
            if e.max_solves {
                ("You have done it as often as it allows.".to_owned(), GREY)
            } else {
                (String::new(), 0)
            },
        ];
        let lines = self.log_chosen.and_then(|i| known(self, i)).unwrap_or(own);
        for (line, colour) in lines {
            if !line.is_empty() {
                let style = in_colour(&st.text, colour);
                let n = self.linked_text(p, ctx, &style, x, y, w, 17.0 * k, &line, out);
                #[allow(clippy::cast_precision_loss)]
                {
                    y += 17.0 * k * n as f32;
                }
            }
        }
        let b = Rect::new(x, r.bottom() - 26.0 * k, w.min(200.0 * k), 26.0 * k);
        if kit::button(
            p,
            ctx,
            b,
            if e.tracked {
                "Tracked"
            } else {
                "Track This Quest"
            },
            !e.tracked,
        ) {
            self.quest_request(quests::op::TRACK, 0, &e.id, pg.now, out);
            self.quest_view = 0;
        }
    }

    /// The quests of `log` that match `typed`, by their places in it, each with what matched where
    /// its title does not show it. One the catalog has is searched by all the catalog tells.
    fn log_found(
        &mut self,
        log: &quests::Log,
        typed: &[String],
        state: &GameState,
    ) -> Vec<(usize, String)> {
        let all = log.entries.iter().enumerate();
        if typed.is_empty() {
            return all.map(|(i, _)| (i, String::new())).collect();
        }
        let c = &self.quests.catalog;
        let hits = self.quest_search.look(c, typed);
        let span = quests::level_span(state.xp_next, state.xp_capped);
        all.filter_map(|(i, e)| {
            if let Some(at) = self.quest_search.place(&e.id) {
                let why = hits.get(at)?.as_ref()?;
                return Some((i, quest_search::why_words(&c.entries[at], why, span)));
            }
            let title = [quest_search::words(&e.title)];
            quest_search::places(typed, &title).map(|_| (i, String::new()))
        })
        .collect()
    }

    /// What the Quest Log says beside its list of `shown` quests while none is chosen.
    fn log_says(&self, shown: usize, searching: bool) -> Vec<String> {
        if !searching {
            return vec!["Choose a quest to see it.".to_owned()];
        }
        let mut says = if shown == 0 {
            vec![
                "No quests in your quest log match your search.".to_owned(),
                "You can search all quests in Find Quests.".to_owned(),
            ]
        } else {
            vec![quest_search::matching(shown)]
        };
        if self.quests.log_next_page().is_some() {
            says.push("The rest of your quest log is still loading.".to_owned());
        }
        if self.quests.catalog.entries.is_empty() {
            says.push(
                "For now you can search by quest name only. Quest givers and rewards are still loading."
                    .to_owned(),
            );
        }
        says
    }

    /// Ask for the tooltip `title` with `lines`, each in its own colour (0 for the tooltip's).
    fn coloured_tip(&mut self, title: &str, lines: Vec<(String, u32)>) {
        let (lines, colours) = lines.into_iter().unzip();
        self.tip = Some((title.to_owned(), lines));
        self.tip_colours = colours;
    }

    /// The standing `s` in the quest `e`, with the time a cooldown has left and the level one waits
    /// for.
    fn standing_now(
        &self,
        s: Option<quests::Status>,
        e: &CatalogEntry,
        state: &GameState,
    ) -> String {
        let words = status_words(s, 0.0).0;
        let Some(s) = s else {
            return words.to_owned();
        };
        let waits = !s.tracked && !s.started && !s.complete && s.group != 3 && !s.out_of_season;
        if waits && s.cooldown {
            if let Some(left) = self.quests.until(s.available_at, state.wall) {
                #[allow(clippy::cast_precision_loss)] // LINT-OK: seconds of a cooldown.
                return format!("Ready in {}", short_time(left as f64));
            }
        } else if waits && !s.locked && state.level > 0 && state.level < u32::from(e.levels.0) {
            return format!("Opens at level {}", e.levels.0);
        } else if waits && s.eligible && !s.locked && s.group == 2 {
            return "Ready again".to_owned();
        }
        words.to_owned()
    }

    /// What is known of the catalog's quest at `i`, a line each with its own colour (0 for none),
    /// and which line is its rewards: green what is open to the player, yellow what time will open
    /// and red what they do not meet.
    fn quest_lines(&self, i: usize, state: &GameState) -> (Vec<(String, u32)>, usize) {
        let c = &self.quests.catalog;
        let e = &c.entries[i];
        let s = c.status.get(i).copied().flatten();
        let span = quests::level_span(state.xp_next, state.xp_capped);
        // A quest with no best level says only its range.
        let range = levels(e.levels.0, e.levels.2);
        let says = if e.levels.1 == 0 {
            format!("Levels {range}")
        } else {
            let best = best_levels((e.levels.1, e.recommended_to));
            format!("Levels {range}, best at {best}")
        };
        let mut lines = vec![(says, level_colour(e, state.level))];
        if let Some(often) = s.and_then(|s| quest_find::repeats(s.kind)) {
            lines.push((often.to_owned(), 0));
        }
        if !e.giver.is_empty() {
            lines.push((format!("Given by {}", e.giver), 0));
        }
        lines.push(if s.is_some() {
            (self.standing_now(s, e, state), standing_colour(s))
        } else {
            ("Its standing is being read.".to_owned(), GREY)
        });
        if let Some(at) = s.map(|s| i64::from(s.completed_at)).filter(|at| *at > 0) {
            let since = self.quests.server_now(state.wall) - at;
            let since = u64::try_from(since).unwrap_or(0);
            lines.push((format!("Last completed {}.", ago(since)), 0));
        }
        let rewards_at = lines.len();
        if !e.rewards.is_empty() {
            let shown: Vec<String> = e
                .rewards
                .iter()
                .map(|l| quests::reward_text(l, span))
                .collect();
            lines.push((format!("Rewards: {}", shown.join(", ")), 0));
        }
        if let Some(types) = quest_find::reward_types(e.categories) {
            lines.push((format!("Reward types: {types}"), 0));
        }
        lines.extend(quest_find::reward_notes(e).map(|n| (n, 0)));
        if let Some(pays) = c.pay(i).and_then(|a| quest_find::pays(&a)) {
            lines.push((format!("Pays this character: {pays}"), 0));
        }
        if !e.requires.is_empty() {
            // Each is a quest's id: its title where the catalog has it.
            let named: Vec<&str> = e
                .requires
                .iter()
                .map(|id| {
                    let other = c.entries.iter().find(|o| o.id.eq_ignore_ascii_case(id));
                    other.map_or(id.as_str(), |o| o.title.as_str())
                })
                .collect();
            // Red while one of them is still to be done.
            let colour = match s {
                Some(s) if s.locked && !s.complete => RED,
                Some(_) => GREEN,
                None => 0,
            };
            lines.push((format!("Comes after: {}", named.join(", ")), colour));
        }
        if s.is_some_and(|s| s.locked && !s.complete) {
            let first = quest_find::starts_with(c, i);
            if let Some(first) =
                first.filter(|f| !e.requires.iter().any(|r| r.eq_ignore_ascii_case(&f.id)))
            {
                lines.push((format!("Start with: {}", first.title), GREEN));
            }
        }
        if let Some(window) = e.season {
            let closed = s.is_some_and(|s| s.out_of_season);
            let now = self.quests.server_now(state.wall);
            let colour = if closed { YELLOW } else { GREEN };
            lines.push((quest_find::season(window, closed, now), colour));
        }
        if e.exclusive {
            let says = "Exclusive: it cannot be done beside certain others.";
            lines.push((says.to_owned(), 0));
        }
        if s.is_some_and(|s| s.max_solves) {
            let says = "You have done it as often as it allows.";
            lines.push((says.to_owned(), GREY));
        }
        (lines, rewards_at)
    }

    fn find_view(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        r: Rect,
        pg: &mut Page<'_>,
        st: &Styles,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        let lw = SEARCH_W * k;
        if let Some(i) = kit::radios(
            p,
            ctx,
            Rect::new(r.x, r.y, r.w, 22.0 * k),
            &quest_find::FILTERS,
            Some(self.find_filter),
        ) {
            self.find_filter = i;
            self.find_chosen = None;
            self.quest_scroll = 0.0;
        }
        // The search over the list, and the order beside it: by level or by what the quests pay,
        // lowest or highest first. Those on cooldown come by how soon they are ready.
        let sy = r.y + 28.0 * k;
        let typed = self.quest_search_box(p, ctx, (r.x, sy), pg.typing);
        let sx = r.x + lw + 14.0 * k;
        p.text_in(
            &st.dim,
            Rect::new(sx, sy, 60.0 * k, 24.0 * k),
            Align::Left,
            "Sort By",
        );
        let paid = self.quests.version >= quests::AMOUNTS;
        let soonest = self.find_filter == quest_find::ON_COOLDOWN;
        let most = if paid {
            quest_find::ORDERS.len()
        } else {
            quest_find::PLAIN
        };
        self.find_sort = self.find_sort.min(most - 1);
        let order = self.find_sort;
        let mut bx = sx + 60.0 * k;
        for (i, (label, says)) in quest_find::ORDERS.iter().enumerate().take(most) {
            let b = Rect::new(bx, sy, if i < 3 { 52.0 } else { 78.0 } * k, 24.0 * k);
            bx = b.right() + 6.0 * k;
            if kit::button_lit(p, ctx, b, label, !soonest, !soonest && order == i) {
                self.find_sort = i;
                // What pays most comes first.
                self.find_descending = i != quest_find::BY_LEVEL;
                self.quest_scroll = 0.0;
            }
            if ctx.over(&b) {
                let tip = if soonest {
                    vec!["Quests on cooldown are listed by how soon they are ready.".to_owned()]
                } else {
                    Vec::new()
                };
                self.tip = Some(((*says).to_owned(), tip));
            }
        }
        // The order: an arrow up for lowest first, down for highest first.
        let dir = Rect::new(bx, sy, 38.0 * k, 24.0 * k);
        if !soonest {
            if kit::button(p, ctx, dir, "", true) {
                self.find_descending = !self.find_descending;
                self.quest_scroll = 0.0;
            }
            sort_glyph(
                p,
                Rect::new(dir.x + 10.0 * k, dir.y + 4.0 * k, 18.0 * k, 16.0 * k),
                self.find_descending,
            );
        }
        if !soonest && ctx.over(&dir) {
            let says = if self.find_descending {
                "Highest First"
            } else {
                "Lowest First"
            };
            self.tip = Some((
                says.to_owned(),
                vec!["Click to turn the order round.".to_owned()],
            ));
        }
        let list = Rect::new(r.x, r.y + 60.0 * k, lw, r.h - 60.0 * k);
        kit::well(p, list);
        let c = self.quests.catalog.clone();
        if c.entries.is_empty() {
            if self.quests.version < 3 {
                let says = "DreamWeave sends no quest catalog to this client.";
                p.text_in(&st.dim, list, Align::Centre, says);
            } else {
                let tip = "Reading DreamWeave's quest catalog".to_owned();
                self.busy_at(
                    p,
                    ctx,
                    &st.dim,
                    list,
                    Align::Centre,
                    "Reading every quest",
                    tip,
                );
            }
            return;
        }
        let standing_of = |i: usize| c.status.get(i).copied().flatten();
        let hits = (!typed.is_empty()).then(|| self.quest_search.look(&c, &typed));
        let why = |i: usize| match &hits {
            Some(h) => h.get(i).and_then(Option::as_deref),
            None => Some(&[][..]),
        };
        let mut shown: Vec<usize> = (0..c.entries.len())
            .filter(|i| why(*i).is_some())
            .filter(|i| quest_find::fits(self.find_filter, standing_of(*i)))
            .collect();
        let span = quests::level_span(pg.state.xp_next, pg.state.xp_capped);
        if soonest {
            shown.sort_by_key(|i| standing_of(*i).map_or(0, |s| s.available_at));
        } else {
            // A quest with nothing to go by stays at the end either way.
            shown.sort_by_cached_key(|i| {
                let v = quest_find::key(order, &c.entries[*i], c.pay(*i), span);
                let by = if self.find_descending {
                    u64::MAX - v
                } else {
                    v
                };
                (v == 0, by)
            });
        }
        let rows: Vec<QuestRow> = shown
            .iter()
            .map(|i| {
                let e = &c.entries[*i];
                let s = c.status.get(*i).copied().flatten();
                let (_, mark, colour) = status_words(s, ctx.time);
                let paid = c.pay(*i).filter(|_| !soonest);
                let paid = paid.and_then(|a| quest_find::amount(order, &a));
                QuestRow {
                    title: e.title.clone(),
                    state: self.standing_now(s, e, pg.state),
                    kind: paid.unwrap_or_else(|| levels(e.levels.0, e.levels.2)),
                    mark,
                    colour,
                    why: quest_search::why_words(e, why(*i).unwrap_or(&[]), span),
                }
            })
            .collect();
        let chosen = self
            .find_chosen
            .and_then(|c| shown.iter().position(|i| *i == c));
        if let Some(i) = self.list_rows(p, ctx, list, &rows, chosen, st) {
            self.find_chosen = shown.get(i).copied();
        }
        if let Some(i) = self.row_over.and_then(|i| shown.get(i)) {
            self.coloured_tip(&c.entries[*i].title, self.quest_lines(*i, pg.state).0);
        }
        let x = list.right() + 14.0 * k;
        let w = r.right() - x;
        // The quest chosen stays while the search finds it, and comes back once it does again.
        let Some(i) = self.find_chosen.filter(|i| why(*i).is_some()) else {
            let in_all = hits.as_ref().map(|h| h.iter().flatten().count());
            let name = quest_find::FILTERS[self.find_filter.min(quest_find::ALL)];
            let mut says = quest_search::found_words(shown.len(), in_all, name);
            let unread = c.status.iter().all(Option::is_none);
            if unread && shown.is_empty() && self.find_filter != quest_find::ALL {
                says[0] = "Your quest progress is still loading.".to_owned();
            }
            self.quest_words(p, Rect::new(x, list.y, w, list.h), says, st);
            return;
        };
        let e = c.entries[i].clone();
        let s = c.status.get(i).copied().flatten();
        let mut y = list.y;
        self.linked_line(p, ctx, &st.head, x, y, 22.0 * k, &e.title, out);
        y += 26.0 * k;
        let (lines, rewards_at) = self.quest_lines(i, pg.state);
        for (i, (line, colour)) in lines.iter().enumerate() {
            let style = in_colour(&st.text, *colour);
            let n = self.linked_text(p, ctx, &style, x, y, w, 17.0 * k, line, out);
            #[allow(clippy::cast_precision_loss)]
            let h = 17.0 * k * n as f32;
            if i == rewards_at && ctx.over(&Rect::new(x, y, w, h)) && self.tip.is_none() {
                self.tip = share_tip(&e.rewards, span, pg.state.level);
            }
            y += h + 3.0 * k;
        }
        let tracked = s.is_some_and(|s| s.tracked);
        let b = Rect::new(x, r.bottom() - 26.0 * k, w.min(200.0 * k), 26.0 * k);
        if kit::button(
            p,
            ctx,
            b,
            if tracked {
                "Tracked"
            } else {
                "Track This Quest"
            },
            !tracked,
        ) {
            self.quest_request(quests::op::TRACK, 0, &e.id, pg.now, out);
            self.quest_view = 0;
        }
    }

    /// The quest stamp ladder: the counts, the next milestone, what the rungs add up to and every
    /// rung, five hundred stamps to a line.
    fn stamps_view(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>, r: Rect, st: &Styles) {
        let k = p.scale;
        let Some(s) = self.quests.stamps.clone() else {
            p.text(
                &st.dim,
                r.x,
                r.y,
                "DreamWeave has not sent the quest stamps yet.",
            );
            return;
        };
        if !s.enabled {
            p.text(
                &st.dim,
                r.x,
                r.y,
                "Quest stamp milestones are off on this server.",
            );
            return;
        }
        // The counts.
        titled(
            p,
            &st.head,
            r.x,
            r.y,
            Mark::Piece("icon.stamp"),
            "Quest Stamps",
        );
        let left = Rect::new(r.x, r.y + 30.0 * k, 220.0 * k, 16.0 * k);
        let mut y = left.y;
        for (label, v) in [("On This Account", s.account), ("By This Character", s.own)] {
            p.text(&st.text, left.x, y, label);
            let mut vs = st.text;
            vs.colour = GOLD;
            p.text_in(
                &vs,
                Rect::new(left.x, y, left.w, left.h),
                Align::Right,
                &abilities::num(u64::from(v)),
            );
            y += 19.0 * k;
        }
        if s.high_water > s.account {
            let best = format!(
                "Milestones count your best, {}.",
                abilities::num(u64::from(s.high_water))
            );
            p.text(&st.dim, left.x, y, &best);
        }
        // The next milestone.
        let nx = left.right() + 30.0 * k;
        let next = Rect::new(nx, r.y + 4.0 * k, r.right() - nx, 70.0 * k);
        if let (Some(row), Some((fill, to_go))) = (s.next(), s.progress()) {
            let title = format!(
                "Next Milestone at {}",
                abilities::num(u64::from(row.threshold))
            );
            p.text(&st.card, next.x, next.y, &title);
            p.text_in(
                &st.dim,
                Rect::new(next.x, next.y + 2.0 * k, next.w, 16.0 * k),
                Align::Right,
                &format!("{} to go", abilities::num(u64::from(to_go))),
            );
            kit::gauge(
                p,
                Rect::new(next.x, next.y + 22.0 * k, next.w, 10.0 * k),
                fill,
                GOLD,
            );
            let mut x = next.x;
            for c in chips(&row.label) {
                let w = chip_w(p, &st.small, &c);
                if x + w > next.right() {
                    break;
                }
                chip(
                    p,
                    &st.small,
                    Rect::new(x, next.y + 38.0 * k, w, 13.0 * k),
                    &c,
                );
                x += w + 4.0 * k;
            }
        } else {
            p.text(&st.card, next.x, next.y, "Every Milestone Reached");
        }
        if let Some(waiting) = s.waiting_words() {
            let mut gs = st.text;
            gs.colour = GREEN;
            let says = format!("Waiting at Deed-Counter Watari Jun: {waiting}.");
            p.text(&gs, next.x, next.y + 58.0 * k, &says);
        }
        // What the ladder adds up to: received so far, of the whole ladder.
        let mut tiles: Vec<(String, String, String)> = s
            .totals()
            .into_iter()
            .map(|(name, unit, got, all)| {
                (
                    format!("+{}{unit}", amount(got)),
                    format!("of +{}{unit}", amount(all)),
                    bonus_name(&name),
                )
            })
            .collect();
        let gems = s.rows.iter().filter(|r| r.gem).count();
        if gems > 0 {
            let claimed = s.rows.iter().filter(|r| r.gem && r.gem_claimed).count();
            tiles.push((
                claimed.to_string(),
                format!("of {gems}"),
                "Portal Gems".to_owned(),
            ));
        }
        let ty = r.y + 98.0 * k;
        let th = 46.0 * k;
        if !tiles.is_empty() {
            let gap = 8.0 * k;
            #[allow(clippy::cast_precision_loss)]
            let tw = (r.w - gap * (tiles.len() - 1) as f32) / tiles.len() as f32;
            for (i, (got, all, name)) in tiles.iter().enumerate() {
                #[allow(clippy::cast_precision_loss)]
                let t = Rect::new(r.x + (tw + gap) * i as f32, ty, tw, th);
                kit::well(p, t);
                let mut gs = st.head;
                gs.colour = GOLD;
                let gw = p.measure(&gs, got);
                let aw = p.measure(&st.dim, all);
                let x = t.x + (t.w - gw - aw - 6.0 * k) / 2.0;
                p.text(&gs, x, t.y + 4.0 * k, got);
                p.text(&st.dim, x + gw + 6.0 * k, t.y + 8.0 * k, all);
                p.text_in(
                    &st.dim,
                    Rect::new(t.x, t.y + 26.0 * k, t.w, 14.0 * k),
                    Align::Centre,
                    name,
                );
            }
        }
        // Every rung, five hundred stamps to a line.
        let foot = 18.0 * k;
        let top = if tiles.is_empty() {
            ty
        } else {
            ty + th + 10.0 * k
        };
        let list = Rect::new(r.x, top, r.w, r.bottom() - top - foot);
        kit::well(p, list);
        let inner = Rect::new(
            list.x + 4.0 * k,
            list.y + 4.0 * k,
            list.w - 8.0 * k,
            list.h - 8.0 * k,
        );
        let mut bands: Vec<(u32, Vec<&quests::StampRow>)> = Vec::new();
        for row in &s.rows {
            let band = row.threshold.saturating_sub(1) / BAND;
            match bands.last_mut() {
                Some((b, rows)) if *b == band => rows.push(row),
                _ => bands.push((band, vec![row])),
            }
        }
        let band_h = |rows: &[&quests::StampRow]| {
            let most = rows
                .iter()
                .map(|r| chips(&r.label).len())
                .max()
                .unwrap_or(0);
            #[allow(clippy::cast_precision_loss)]
            let h = (40.0 + 15.0 * most as f32 + 10.0) * k;
            h
        };
        let content: f32 = bands.iter().map(|(_, rows)| band_h(rows)).sum();
        let offset = kit::scroll(p, ctx, inner, content, &mut self.stamp_scroll);
        let bar = scroll_room(p, inner, content);
        let next_at = s.next().map(|n| n.threshold);
        p.list.push_clip(inner);
        let mut y = inner.y - offset;
        let label_w = 70.0 * k;
        for (band, rows) in &bands {
            let h = band_h(rows);
            let b = Rect::new(inner.x, y, inner.w - bar, h);
            y += h;
            if b.bottom() < inner.y || b.y > inner.bottom() {
                continue;
            }
            let mut ls = st.card;
            ls.colour = GOLD;
            p.text(
                &ls,
                b.x + 6.0 * k,
                b.y + 4.0 * k,
                &format!("{} -", abilities::num(u64::from(band * BAND + 1))),
            );
            p.text(
                &ls,
                b.x + 6.0 * k,
                b.y + 21.0 * k,
                &abilities::num(u64::from((band + 1) * BAND)),
            );
            let span = Rect::new(b.x + label_w, b.y, b.w - label_w, h);
            #[allow(clippy::cast_precision_loss)]
            let cw = span.w / rows.len().max(1) as f32;
            let line_y = (b.y + 10.0 * k).round();
            p.fill(
                Rect::new(span.x, line_y, span.w, (2.0 * k).round()),
                0xFF8A_6A3A,
            );
            for (i, row) in rows.iter().enumerate() {
                #[allow(clippy::cast_precision_loss)]
                let col = Rect::new(span.x + cw * i as f32, b.y, cw, h);
                let cx = col.x + cw / 2.0;
                let cy = line_y + 1.0 * k;
                let is_next = next_at == Some(row.threshold);
                let rim = if is_next { 0xFFFF_F0B8 } else { GOLD };
                kit::disc(p, cx, cy, 7.0 * k, rim);
                if !row.reached {
                    kit::disc(p, cx, cy, 5.0 * k, 0xFF16_1410);
                }
                let mut ts = st.card;
                ts.colour = if row.reached || is_next {
                    GOLD
                } else {
                    0xFFD8_CDB0
                };
                p.text_in(
                    &ts,
                    Rect::new(col.x, b.y + 19.0 * k, col.w, 16.0 * k),
                    Align::Centre,
                    &abilities::num(u64::from(row.threshold)),
                );
                // Each chip as wide as its words, centred under the rung.
                let mut cy = b.y + 40.0 * k;
                for c in chips(&row.label) {
                    let w = chip_w(p, &st.small, &c).min(col.w - 4.0 * k);
                    chip(p, &st.small, Rect::new(cx - w / 2.0, cy, w, 13.0 * k), &c);
                    cy += 15.0 * k;
                }
                if ctx.over(&col) && ctx.over(&inner) {
                    let mut lines: Vec<String> =
                        row.label.split(',').map(|l| l.trim().to_owned()).collect();
                    let to_claim = row.gem || row.crate_due || row.pack_due;
                    lines.push(if row.reached && to_claim {
                        "Reached.".to_owned()
                    } else if row.reached {
                        "Received.".to_owned()
                    } else {
                        format!(
                            "{} stamps to go.",
                            abilities::num(u64::from(row.threshold.saturating_sub(s.high_water)))
                        )
                    });
                    if row.gem && row.reached {
                        lines.push(if row.gem_claimed {
                            "Portal gem claimed.".to_owned()
                        } else if s.gem_waits(row) {
                            "Portal gem waiting to be claimed.".to_owned()
                        } else {
                            format!(
                                "You can claim the portal gem when your account has {} stamps again.",
                                abilities::num(u64::from(row.threshold))
                            )
                        });
                    }
                    for (due, claimed, name) in [
                        (row.crate_due, row.crate_claimed, "Crate"),
                        (row.pack_due, row.pack_claimed, "Drift Pack"),
                    ] {
                        if due && row.reached {
                            let state = if claimed {
                                "claimed"
                            } else {
                                "waiting to be claimed"
                            };
                            lines.push(format!("{name} {state}."));
                        }
                    }
                    self.tip = Some((
                        format!("{} Stamps", abilities::num(u64::from(row.threshold))),
                        lines,
                    ));
                }
            }
        }
        p.list.pop_clip();
        p.text(
            &st.dim,
            r.x,
            r.bottom() - 14.0 * k,
            "Portal gems, crates and packs are claimed from Deed-Counter Watari Jun in the Marketplace.",
        );
    }

    /// A scrolling list of quests, two lines each: title and state, then what kind of quest, and a
    /// third for what the search found. The row clicked.
    fn list_rows(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        list: Rect,
        rows: &[QuestRow],
        chosen: Option<usize>,
        st: &Styles,
    ) -> Option<usize> {
        let k = p.scale;
        let inner = Rect::new(
            list.x + 4.0 * k,
            list.y + 4.0 * k,
            list.w - 8.0 * k,
            list.h - 8.0 * k,
        );
        let content: f32 = rows.iter().map(|r| r.height() * k).sum();
        let offset = kit::scroll(p, ctx, inner, content, &mut self.quest_scroll);
        let bar = scroll_room(p, inner, content);
        p.list.push_clip(inner);
        let mut got = None;
        self.row_over = None;
        let mut next = inner.y - offset;
        for (i, quest) in rows.iter().enumerate() {
            let QuestRow {
                title,
                state,
                kind,
                mark: m,
                colour,
                why,
            } = quest;
            let (y, row_h) = (next, quest.height() * k);
            next += row_h;
            if y + row_h < inner.y || y > inner.bottom() {
                continue;
            }
            let row = Rect::new(inner.x, y, inner.w - bar, row_h);
            if chosen == Some(i) {
                p.fill(row, 0x40C8_A862);
            } else if ctx.over(&row) && ctx.over(&inner) {
                p.fill(row, 0x20FF_FFFF);
            }
            if ctx.input.clicked(&row) && ctx.over(&inner) {
                got = Some(i);
            }
            if ctx.over_quiet(&row) && ctx.over(&inner) {
                self.row_over = Some(i);
            }
            mark(
                p,
                *m,
                Rect::new(row.x + 4.0 * k, y + 11.0 * k, 18.0 * k, 18.0 * k),
            );
            // Each line stops at the row's edge, and the title says the rest when pointed at.
            let room = row.w - 34.0 * k;
            let (name, cut) = kit::end_ellipsis(p, &st.text, title, room);
            p.text(&st.text, row.x + 28.0 * k, y + 3.0 * k, &name);
            if cut && ctx.over_quiet(&row) && ctx.over(&inner) {
                self.tip = Some((title.clone(), Vec::new()));
            }
            let mut sd = st.dim;
            sd.colour = *colour;
            let state_room = room - p.measure(&st.dim, kind) - 8.0 * k;
            let (state, _) = kit::end_ellipsis(p, &sd, state, state_room);
            p.text(&sd, row.x + 28.0 * k, y + 21.0 * k, &state);
            p.text_in(
                &st.dim,
                Rect::new(row.x, y + 21.0 * k, row.w - 6.0 * k, 16.0 * k),
                Align::Right,
                kind,
            );
            if !why.is_empty() {
                let why = kit::end_ellipsis(p, &st.dim, why, room).0;
                p.text(&st.dim, row.x + 28.0 * k, y + 38.0 * k, &why);
            }
        }
        p.list.pop_clip();
        got
    }

    fn abilities_page(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        r: Rect,
        pg: &mut Page<'_>,
        st: &Styles,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        let a = self.abilities.clone();
        // Points, and buying more.
        let avail = a.available.map_or("...".to_owned(), |v| v.to_string());
        let w = if a.available.is_none() && self.reading(Ask::AbilityPoints) {
            let at = Rect::new(r.x, r.y, 28.0 * k, 28.0 * k);
            self.value_busy(p, ctx, &st.number, at, Align::Left, Ask::AbilityPoints);
            at.w + 8.0 * k
        } else {
            p.text(&st.number, r.x, r.y, &avail);
            p.measure(&st.number, &avail) + 8.0 * k
        };
        p.text(&st.text, r.x + w, r.y + 2.0 * k, "points to spend");
        let earned = a
            .earned
            .map_or(String::new(), |e| format!("{e} earned in all"));
        p.text(&st.dim, r.x + w, r.y + 18.0 * k, &earned);
        let banked = self
            .bank
            .luminance
            .and_then(|l| u64::try_from(l).ok())
            .unwrap_or(0);
        let lanes = [
            ("Luminance", a.luminance, banked, "banked"),
            (
                "Experience",
                a.experience,
                pg.state.unassigned_xp,
                "unassigned",
            ),
        ];
        let lx = r.x + 150.0 * k;
        let lw = (r.right() - lx - 8.0 * k) / 2.0;
        for (i, (title, lane, have, word)) in lanes.into_iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let box_ = Rect::new(lx + (lw + 8.0 * k) * i as f32, r.y - 2.0 * k, lw, 62.0 * k);
            kit::well(p, box_);
            let c = Rect::new(
                box_.x + 8.0 * k,
                box_.y + 5.0 * k,
                box_.w - 16.0 * k,
                box_.h - 10.0 * k,
            );
            let bought = lane.bought.unwrap_or(0);
            let next = lane.next.unwrap_or_else(|| lane.curve.cost(bought + 1));
            p.text(&st.card, c.x, c.y, &format!("Buy With {title}"));
            let (can, _) = lane.curve.affordable(bought, have);
            p.text(
                &st.dim,
                c.x,
                c.y + 18.0 * k,
                &format!("Next point costs {}", short(next)),
            );
            p.text(
                &st.dim,
                c.x,
                c.y + 34.0 * k,
                &format!("{} {word}, buys {can}", short(have)),
            );
            let b = Rect::new(c.right() - 74.0 * k, c.y - 2.0 * k, 74.0 * k, 20.0 * k);
            if i == 1 {
                // Not on points kept from an earlier login.
                let open = a.xp_unlock.is_none() && pg.state.level >= 275 && a.read_at.is_some();
                if kit::button(p, ctx, b, "Buy 1", open && can > 0) {
                    out.chat.push("/abilities buyxp 1".to_owned());
                    self.want(Ask::AbilityPoints);
                }
            }
        }
        // The abilities.
        let top = r.y + 72.0 * k;
        let filters = [
            "All",
            "Learned",
            "Combat",
            "Skills",
            "Attributes",
            "Vitals",
            "Guide",
        ];
        let tabs = Rect::new(r.x, top, r.w, 24.0 * k);
        let page = Rect::new(r.x, tabs.bottom(), r.w, r.bottom() - tabs.bottom());
        let before = self.ability_filter;
        kit::inner_tabs_on(p, ctx, tabs, page, &filters, &mut self.ability_filter);
        if self.ability_filter != before {
            self.ability_scroll = 0.0;
        }
        if self.ability_filter == guide_page::GUIDE_FILTER {
            self.guide_page(p, ctx, page, pg, st, out);
            return;
        }
        let lw = 236.0 * k;
        let list = Rect::new(r.x, page.y + 6.0 * k, lw, page.h - 6.0 * k);
        kit::well(p, list);
        let shown = self.catalog.listed(self.ability_filter);
        let row_h = 22.0 * k;
        let inner = Rect::new(
            list.x + 4.0 * k,
            list.y + 4.0 * k,
            list.w - 8.0 * k,
            list.h - 8.0 * k,
        );
        #[allow(clippy::cast_precision_loss)]
        let content = row_h * shown.len() as f32;
        let offset = kit::scroll(p, ctx, inner, content, &mut self.ability_scroll);
        let bar = scroll_room(p, inner, content);
        p.list.push_clip(inner);
        for (n, i) in shown.into_iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let y = inner.y - offset + row_h * n as f32;
            if y + row_h < inner.y || y > inner.bottom() {
                continue;
            }
            let ab = self.catalog.abilities[i].clone();
            let row = Rect::new(inner.x, y, inner.w - bar, row_h);
            if self.ability == Some(i) {
                p.fill(row, 0x40C8_A862);
            } else if ctx.over(&row) && ctx.over(&inner) {
                p.fill(row, 0x20FF_FFFF);
            }
            if ctx.input.clicked(&row) && ctx.over(&inner) {
                self.choose_ability(i);
            }
            let style = if ab.rank > 0 { st.text } else { st.dim };
            let rank = if ab.coming_soon {
                "Soon".to_owned()
            } else {
                format!("{}/{}", ab.rank, ab.max)
            };
            // The name stops short of the rank, and says the rest when pointed at.
            let room = row.w - 12.0 * k - p.measure(&st.dim, &rank) - 8.0 * k;
            let (name, cut) = kit::end_ellipsis(p, &style, &ab.display, room);
            p.text_in(
                &style,
                Rect::new(row.x + 6.0 * k, y, room, row_h),
                Align::Left,
                &name,
            );
            if cut && ctx.over_quiet(&row) && ctx.over(&inner) {
                self.tip = Some((ab.display.clone(), Vec::new()));
            }
            p.text_in(
                &st.dim,
                Rect::new(row.x, y, row.w - 6.0 * k, row_h),
                Align::Right,
                &rank,
            );
        }
        p.list.pop_clip();
        // The one chosen.
        let x = list.right() + 14.0 * k;
        let w = r.right() - x;
        let Some(ab) = self
            .ability
            .and_then(|i| self.catalog.abilities.get(i))
            .cloned()
        else {
            p.text(
                &st.dim,
                x,
                list.y + 8.0 * k,
                "Choose an ability to see what it does.",
            );
            return;
        };
        let mut y = list.y + 4.0 * k;
        p.text(&st.head, x, y, &ab.display);
        y += 24.0 * k;
        p.text(&st.dim, x, y, &ab.family);
        // A pip for each rank, lit for those held.
        let pip = 14.0 * k;
        for n in 0..ab.max {
            #[allow(clippy::cast_precision_loss)]
            let pr = Rect::new(
                x + w - (pip + 4.0 * k) * (ab.max - n) as f32,
                y + 1.0 * k,
                pip,
                pip,
            );
            p.fill(pr, if n < ab.rank { GOLD } else { 0xFF2A_3038 });
            p.outline(pr, 1.0, 0xFF8A_6A3A);
        }
        y += 24.0 * k;
        let asked = self.info_for.as_deref() == Some(ab.name.as_str());
        // One whose command name is still to come waits for the list that gives it.
        let unnamed = ab.name.is_empty();
        let read = if unnamed {
            Ask::AbilityTokens
        } else {
            Ask::AbilityInfo
        };
        let text = if !ab.info.is_empty() {
            ab.info.clone()
        } else if (asked || unnamed) && self.reading(read) {
            let at = Rect::new(x, y, w, 17.0 * k);
            let tip = self.reads(read);
            self.busy_at(
                p,
                ctx,
                &st.text,
                at,
                Align::Left,
                "Reading what it does",
                tip,
            );
            y += 20.0 * k;
            Vec::new()
        } else if unnamed {
            let mut says = vec!["DreamWeave gives no description of this ability.".to_owned()];
            if !ab.gives.is_empty() {
                says.push(format!("Its list says: {}", ab.gives));
            }
            says
        } else {
            vec!["Not read yet. Choose it again to read what it does.".to_owned()]
        };
        let mut ranks = false;
        for para in &text {
            // A rank's line: its number, then what it gives, lit for the ranks held.
            if let Some((n, gives)) = catalog::rank_line(para) {
                if !std::mem::replace(&mut ranks, true) {
                    y += 4.0 * k;
                }
                let held = n <= ab.rank;
                let mut style = if held { st.text } else { st.dim };
                if n == ab.rank {
                    style.colour = GOLD;
                }
                p.text(&style, x, y, &format!("Rank {n}"));
                let lines = p.wrap(&style, gives, w - 64.0 * k);
                for line in &lines {
                    p.text(&style, x + 64.0 * k, y, line);
                    y += 17.0 * k;
                }
                if lines.is_empty() {
                    y += 17.0 * k;
                }
                continue;
            }
            let n = self.linked_text(p, ctx, &st.text, x, y, w, 17.0 * k, para, out);
            #[allow(clippy::cast_precision_loss)]
            {
                y += 17.0 * k * n as f32 + 3.0 * k;
            }
        }
        y += 6.0 * k;
        let next = if ab.coming_soon {
            "Not out yet.".to_owned()
        } else {
            match ab.next_cost {
                Some(c) => format!(
                    "Rank {} costs {c} point{}.",
                    ab.rank + 1,
                    if c == 1 { "" } else { "s" }
                ),
                None if ab.rank >= ab.max => "You hold every rank.".to_owned(),
                None => String::new(),
            }
        };
        p.text(&st.card, x, y, &next);
        // What the guide says of it, rank by rank.
        // The abilities that only raise a number share the guide's page of passives.
        let entry = guide::find(&ab.display, &ab.name).map_or_else(
            || ab.passive().then_some(guide_page::Entry::Passives),
            |i| Some(guide_page::Entry::Ability(i)),
        );
        if let Some(entry) = entry {
            let b = Rect::new(x + w - 120.0 * k, y - 3.0 * k, 120.0 * k, 22.0 * k);
            if kit::button(p, ctx, b, "Ability Guide", true) {
                self.show_in_guide(entry, k);
            }
            if ctx.over_quiet(&b) {
                let says = match entry {
                    guide_page::Entry::Ability(i) => format!(
                        "What {} does at each rank, and what your skills add.",
                        guide::all()[i].name
                    ),
                    guide_page::Entry::Passives => {
                        "What the training, rating and enhanced abilities give at each rank."
                            .to_owned()
                    }
                };
                self.tip = Some(("Ability Guide".to_owned(), vec![says]));
            }
        }
        let by = list.bottom() - 26.0 * k;
        let bw = (w - 16.0 * k) / 3.0;
        let b1 = Rect::new(x, by, bw, 26.0 * k);
        let b2 = Rect::new(x + bw + 8.0 * k, by, bw, 26.0 * k);
        let b3 = Rect::new(x + 2.0 * (bw + 8.0 * k), by, bw, 26.0 * k);
        if kit::button(
            p,
            ctx,
            b1,
            "Raise on Website",
            !ab.coming_soon && ab.rank < ab.max,
        ) {
            self.web_pending = Some((0, pg.now));
            self.want(Ask::WebLogin);
        }
        if kit::button(p, ctx, b2, "Go to Trainers", !ab.coming_soon) {
            out.chat.push("/dn".to_owned());
        }
        if kit::button_danger(
            p,
            ctx,
            b3,
            "Unlearn",
            ab.rank > 0 && !unnamed && self.catalog.fresh,
        ) {
            out.chat.push(format!("/abilities unlearn {}", ab.name));
            self.want(Ask::AbilityPoints);
        }
        p.text(
            &st.dim,
            x,
            by - 20.0 * k,
            "Unlearning refunds its points. DreamWeave asks first.",
        );
    }

    fn server_page(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        r: Rect,
        st: &Styles,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        // The website first: its pages signed in, then the wiki and Discord (which ask first).
        titled(p, &st.card, r.x, r.y, Mark::Piece("menu.map"), "Website");
        let row = Rect::new(r.x, r.y + 22.0 * k, r.w, 26.0 * k);
        let mut labels: Vec<(&str, &str)> = web::PAGES.iter().map(|w| (w.label, w.id)).collect();
        labels.extend([("Wiki", "wiki"), ("Discord", "discord")]);
        let bw = (row.w - 4.0 * 8.0 * k) / 5.0;
        for (i, (label, id)) in labels.into_iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let b = Rect::new(row.x + (bw + 8.0 * k) * i as f32, row.y, bw, row.h);
            if kit::button(p, ctx, b, label, true) {
                if let Some(at) = web::PAGES.iter().position(|w| w.id == id) {
                    self.web_pending = Some((at, 0.0));
                    self.want(Ask::WebLogin);
                } else if let Some((_, url)) = server::LINKS
                    .iter()
                    .find(|(n, _)| n.eq_ignore_ascii_case(id))
                {
                    out.requests
                        .push(pyreal_client_contract::UiRequest::ChatLinkClicked(
                            (*url).to_owned(),
                        ));
                }
            }
        }
        // Then its guides and news, which ask first as the wiki does.
        let row = Rect::new(row.x, row.bottom() + 8.0 * k, row.w, row.h);
        for (i, (label, url, says)) in server::GUIDES.into_iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let b = Rect::new(row.x + (bw + 8.0 * k) * i as f32, row.y, bw, row.h);
            if kit::button(p, ctx, b, label, true) {
                out.requests
                    .push(pyreal_client_contract::UiRequest::ChatLinkClicked(
                        url.to_owned(),
                    ));
            }
            if ctx.over(&b) {
                self.tip = Some((label.to_owned(), vec![says.to_owned()]));
            }
        }
        if !self.web_status.is_empty() {
            p.text(&st.dim, r.x, row.bottom() + 6.0 * k, &self.web_status);
        }
        // Then the server's commands: a click puts one on the chat line, to finish and send.
        let top = row.bottom() + 30.0 * k;
        titled(
            p,
            &st.card,
            r.x,
            top,
            Mark::Piece("menu.settings"),
            "Commands",
        );
        let list = Rect::new(r.x, top + 22.0 * k, r.w, r.bottom() - top - 22.0 * k);
        kit::well(p, list);
        let inner = Rect::new(
            list.x + 4.0 * k,
            list.y + 4.0 * k,
            list.w - 8.0 * k,
            list.h - 8.0 * k,
        );
        // The server's own list once it has come; until then the ones Pyreal knows.
        let known: Vec<(String, String)> = if self.commands_live {
            self.commands
                .iter()
                .map(|c| (format!("/{}", c.name), c.does.clone()))
                .collect()
        } else {
            server::COMMANDS
                .iter()
                .map(|(c, what)| ((*c).to_owned(), (*what).to_owned()))
                .collect()
        };
        // The names' column is as wide as the longest of them, up to two fifths of the list: a
        // longer name is cut, and its row's tooltip says it whole.
        let mut cs = st.text;
        cs.colour = GOLD;
        let widest = known
            .iter()
            .map(|(c, _)| p.measure(&cs, c))
            .fold(0.0_f32, f32::max);
        let cmd_w = (widest + 24.0 * k).clamp(150.0 * k, inner.w * 0.4);
        let rows: Vec<(&str, Vec<String>)> = known
            .iter()
            .map(|(c, what)| {
                (
                    c.as_str(),
                    p.wrap(&st.text, what, inner.w - cmd_w - 30.0 * k),
                )
            })
            .collect();
        let line_h = 17.0 * k;
        #[allow(clippy::cast_precision_loss)]
        let heights: Vec<f32> = rows
            .iter()
            .map(|(_, l)| line_h * l.len().max(1) as f32 + 8.0 * k)
            .collect();
        let content: f32 = heights.iter().sum();
        let offset = kit::scroll(p, ctx, inner, content, &mut self.command_scroll);
        let bar = scroll_room(p, inner, content);
        p.list.push_clip(inner);
        let mut y = inner.y - offset;
        for (i, ((cmd, lines), h)) in rows.iter().zip(&heights).enumerate() {
            let rr = Rect::new(inner.x, y, inner.w - bar, *h);
            y += h;
            if rr.bottom() < inner.y || rr.y > inner.bottom() {
                continue;
            }
            if i % 2 == 1 {
                p.fill(rr, 0x10FF_FFFF);
            }
            if ctx.over(&rr) && ctx.over(&inner) {
                p.fill(rr, 0x20FF_FFFF);
                self.tip = Some((
                    (*cmd).to_owned(),
                    vec!["Click to put it on the chat line.".to_owned()],
                ));
                if ctx.input.clicked(&rr) {
                    out.chat_prefill = Some(format!("{cmd} "));
                }
            }
            let (name, _) = kit::end_ellipsis(p, &cs, cmd, cmd_w - 16.0 * k);
            p.text(&cs, rr.x + 8.0 * k, rr.y + 4.0 * k, &name);
            for (j, l) in lines.iter().enumerate() {
                #[allow(clippy::cast_precision_loss)]
                p.text(
                    &st.text,
                    rr.x + cmd_w,
                    rr.y + 4.0 * k + line_h * j as f32,
                    l,
                );
            }
        }
        p.list.pop_clip();
    }
}

/// A quest's levels: "40-80", "275+", "Any level".
/// When the readings kept from an earlier login were written, `ago` seconds back.
fn kept_words(ago: u64) -> String {
    match ago {
        0..=119 => "Saved just now".to_owned(),
        120..=7199 => format!("Saved {} min ago", ago / 60),
        7200..=172_799 => format!("Saved {} hours ago", ago / 3600),
        _ => format!("Saved {} days ago", ago / 86_400),
    }
}

fn levels(lo: u16, hi: u16) -> String {
    match (lo, hi) {
        (0, 0) => "Any level".to_owned(),
        (lo, 0) => format!("{lo}+"),
        (0, hi) => format!("up to {hi}"),
        (lo, hi) => format!("{lo}-{hi}"),
    }
}

/// Recommended levels: "80", or "80-100" where they have a top.
fn best_levels((lo, hi): (u16, u16)) -> String {
    if hi > lo {
        format!("{lo}-{hi}")
    } else {
        lo.to_string()
    }
}

/// What the box says of a quest DreamWeave picked, whose rewards pay `xp` to a character's level;
/// `tracked` is the quest accepting it would replace.
pub(super) fn offer_words(o: &quests::Offer, xp: Option<u64>, tracked: Option<&str>) -> String {
    let mut lines = vec![o.title.clone(), String::new()];
    if o.recommended.0 > 0 {
        let s = if o.recommended.1 > o.recommended.0 {
            "s"
        } else {
            ""
        };
        lines.push(format!("Best at level{s} {}", best_levels(o.recommended)));
    } else if o.levels != (0, 0) {
        lines.push(format!("Levels {}", levels(o.levels.0, o.levels.1)));
    }
    if o.kill_task {
        lines.push("Kill task".to_owned());
    }
    if o.group {
        lines.push("Needs a fellowship".to_owned());
    }
    if !o.rewards.is_empty() {
        let rewards: Vec<String> = o
            .rewards
            .iter()
            .map(|l| quests::reward_text(l, xp))
            .collect();
        lines.push(format!("Rewards: {}", rewards.join(", ")));
    }
    if let Some(t) = tracked.filter(|_| !o.kill_task) {
        lines.push(String::new());
        lines.push(format!("Accepting it replaces {t} as your tracked quest."));
    }
    lines.join("\n")
}

/// Seconds as a short time: "3d", "14h", "25m".
fn span(s: u64) -> String {
    match s {
        s if s >= 86_400 => format!("{}d", s / 86_400),
        s if s >= 3_600 => format!("{}h", s / 3_600),
        s => format!("{}m", (s / 60).max(1)),
    }
}

/// A quest log entry's state in words, its mark and its colour.
fn log_state(e: &quests::LogEntry, q: &quests::Quests, wall: u64) -> (String, Mark, u32) {
    if e.complete || e.cooldown {
        return match q.until(e.available_at, wall) {
            Some(s) => (
                format!("Again in {}", span(s)),
                Mark::Piece("status.vitae"),
                YELLOW,
            ),
            None if e.cooldown => ("Ready again".to_owned(), Mark::Piece("marker.town"), GREEN),
            None => ("Done".to_owned(), Mark::Piece("control.check"), GREY),
        };
    }
    if e.tracked {
        return ("Tracked".to_owned(), Mark::Piece("focus.pointer"), BLUE);
    }
    if e.started {
        return ("In progress".to_owned(), Mark::Piece("menu.journal"), BLUE);
    }
    if e.eligible {
        return ("Available".to_owned(), Mark::Piece("marker.town"), GREEN);
    }
    (
        "Not open to you yet".to_owned(),
        Mark::Piece("control.box"),
        RED,
    )
}

/// The player's standing `s` in a quest, in words.
pub(super) fn standing(s: Option<quests::Status>) -> &'static str {
    status_words(s, 0.0).0
}

/// The colour of the standing `s`: blue under way, green ready, yellow where time will open it,
/// red where the character does not meet what it asks, grey done or being read.
pub(super) fn standing_colour(s: Option<quests::Status>) -> u32 {
    match s {
        None => GREY,
        Some(s) if s.tracked => BLUE,
        Some(s) if s.complete || s.group == 3 => GREY,
        Some(s) if s.started => BLUE,
        Some(s) if s.out_of_season || s.cooldown => YELLOW,
        Some(s) if s.locked || !s.eligible => RED,
        Some(_) => GREEN,
    }
}

/// The colour of a quest's levels for a character of `level`: red outside them, yellow under the
/// best ones.
fn level_colour(e: &CatalogEntry, level: u32) -> u32 {
    let (lo, best, hi) = e.levels;
    if level == 0 {
        0
    } else if level < u32::from(lo) || (hi > 0 && level > u32::from(hi)) {
        RED
    } else if level < u32::from(best) {
        YELLOW
    } else {
        GREEN
    }
}

/// `style` in `colour`, or as it is for 0.
fn in_colour(style: &TextStyle, colour: u32) -> TextStyle {
    let mut style = *style;
    if colour != 0 {
        style.colour = colour;
    }
    style
}

/// A catalog quest's standing in words, its mark and its colour; the busy mark at `time` while
/// it is read.
fn status_words(s: Option<quests::Status>, time: f64) -> (&'static str, Mark, u32) {
    let colour = standing_colour(s);
    let Some(s) = s else {
        return ("Reading", Mark::Busy(time), colour);
    };
    let (words, mark) = if s.tracked {
        ("Tracked", "focus.pointer")
    } else if s.complete || s.group == 3 {
        ("Done", "control.check")
    } else if s.started {
        ("In progress", "menu.journal")
    } else if s.out_of_season {
        ("Out of season", "status.vitae")
    } else if s.cooldown {
        ("Waiting to be done again", "status.vitae")
    } else if s.locked || !s.eligible {
        ("Not open to you yet", "control.box")
    } else {
        ("Available", "marker.town")
    };
    (words, Mark::Piece(mark), colour)
}

/// A large amount in a few characters: "3.05M", "392B".
pub(super) fn short(v: u64) -> String {
    #[allow(clippy::cast_precision_loss)]
    let f = v as f64;
    match f {
        f if f >= 1e12 => format!("{:.3}T", f / 1e12).replace(".000", ""),
        f if f >= 1e9 => format!("{:.0}B", f / 1e9),
        f if f >= 1e6 => format!("{:.2}M", f / 1e6),
        f if f >= 1e4 => format!("{:.0}k", f / 1e3),
        _ => v.to_string(),
    }
}

/// A small picture: one of the interface's own pieces, or the busy mark at a time.
#[derive(Debug, Clone, Copy)]
enum Mark {
    Piece(&'static str),
    Busy(f64),
}

fn mark(p: &mut Painter<'_>, m: Mark, r: Rect) {
    match m {
        Mark::Piece(n) => {
            if let Some(s) = p.piece(n) {
                p.sprite(&s, r, 0xFFFF_FFFF);
            }
        }
        Mark::Busy(time) => kit::busy_mark(p, r, time),
    }
}

/// A heading with its mark before it.
fn titled(p: &mut Painter<'_>, style: &TextStyle, x: f32, y: f32, m: Mark, text: &str) {
    let k = p.scale;
    let side = 18.0 * k;
    mark(p, m, Rect::new(x, y - 1.0 * k, side, side));
    p.text(style, x + side + 6.0 * k, y, text);
}

/// A bank balance's mark.
fn currency_mark(name: &str) -> Mark {
    match name {
        n if n.starts_with("Pyreals") => Mark::Piece("icon.coins"),
        n if n.starts_with("Legendary") => Mark::Piece("icon.key"),
        n if n.contains("Note") => Mark::Piece("icon.note"),
        n if n.starts_with("Luminance") => Mark::Piece("icon.luminance"),
        n if n.starts_with("Marks") => Mark::Piece("icon.swords"),
        n if n.starts_with("Offline") => Mark::Piece("icon.hourglass"),
        _ => Mark::Piece("icon.coins"),
    }
}

/// How many stamps each line of the quest stamp timeline spans.
const BAND: u32 = 500;

/// The tip over rewards that hold a share of a level: what it pays this character now.
fn share_tip(rewards: &[String], span: Option<u64>, level: u32) -> Option<(String, Vec<String>)> {
    let span = span?;
    let line = rewards
        .iter()
        .find(|l| quests::LevelShare::parse(l).is_some())?;
    let s = quests::LevelShare::parse(line)?;
    let mut says = vec![
        "This reward pays a share of the experience from your level to the next.".to_owned(),
        if span == 0 {
            "You have reached DreamWeave's level cap. No further level rewards.".to_owned()
        } else {
            format!(
                "For this character at level {level} it is worth {} XP.",
                crate::ui::hud::grouped(s.worth(span))
            )
        },
    ];
    if s.cap > 0 {
        says.push(format!(
            "It pays at most {} XP.",
            crate::ui::hud::grouped(s.cap)
        ));
    }
    if s.floor > 0 {
        says.push(format!(
            "It pays at least {} XP.",
            crate::ui::hud::grouped(s.floor)
        ));
    }
    says.push("Experience bonuses are added on top when it is paid.".to_owned());
    Some(("Experience for This Character".to_owned(), says))
}

/// A rung's rewards as chips: the words shown and the chip's fill and ink.
fn chips(label: &str) -> Vec<(String, u32, u32)> {
    quests::rewards(label)
        .into_iter()
        .map(|r| match r {
            quests::Reward::Bonus {
                name,
                amount: a,
                unit,
            } => {
                let (fill, ink) = match name.to_ascii_lowercase() {
                    n if n.starts_with("market") => (0xFF26_3248, 0xFFAF_C4E6),
                    n if n.starts_with("mule") => (0xFF3A_3328, 0xFFDC_CCAC),
                    n if n.starts_with("buff") => (0xFF24_3A26, 0xFFA6_D892),
                    n if n.starts_with("pickup") => (0xFF40_2A3C, 0xFFE6_B0D6),
                    _ => (0xFF30_2C24, 0xFFD8_CDB0),
                };
                (format!("{name} +{}{unit}", amount(a)), fill, ink)
            }
            quests::Reward::Gem(place) => (place, GEM_FILL, 0xFF96_DCCC),
            quests::Reward::Item(item) => {
                let lower = item.to_ascii_lowercase();
                let short = item
                    .strip_suffix(" Quest Reward Crate")
                    .map_or_else(|| item.clone(), |t| format!("{t} Crate"));
                let (fill, ink) = if lower.contains("crate") && lower.starts_with("low") {
                    (0xFF4A_4028, 0xFFEE_DCA4)
                } else if lower.contains("crate") && lower.starts_with("medium") {
                    (0xFF6A_5010, 0xFFFF_DA74)
                } else if lower.contains("crate") {
                    (0xFF7A_3418, 0xFFFF_C6A4)
                } else if lower.contains("drift pack") {
                    (0xFF3E_2E66, 0xFFDC_CCFF)
                } else {
                    (0xFF30_2C24, 0xFFD8_CDB0)
                };
                (short, fill, ink)
            }
        })
        .collect()
}

/// A portal gem's chip fill: its chip carries a gem mark before the place.
const GEM_FILL: u32 = 0xFF1E_3E38;

/// How wide a reward chip is: its words, its gem mark if it has one, and a margin.
fn chip_w(p: &Painter<'_>, style: &TextStyle, c: &(String, u32, u32)) -> f32 {
    let mark = if c.1 == GEM_FILL { 9.0 } else { 0.0 };
    p.measure(style, &c.0) + (8.0 + mark) * p.scale
}

/// One reward chip in `r`: its words fitted and centred on its fill, after a gem mark for a gem.
fn chip(p: &mut Painter<'_>, style: &TextStyle, r: Rect, c: &(String, u32, u32)) {
    let k = p.scale;
    p.fill(r, c.1);
    let mut s = *style;
    s.colour = c.2;
    let mut words_r = r;
    if c.1 == GEM_FILL {
        let d = 5.0 * k;
        let gem = Rect::new(r.x + 4.0 * k, r.y + (r.h - d) / 2.0, d, d);
        p.fill_turned(gem, c.2, std::f32::consts::FRAC_PI_4);
        words_r = Rect::new(r.x + 9.0 * k, r.y, r.w - 9.0 * k, r.h);
    }
    let words = p.fit(&s, &c.0, words_r.w - 4.0 * k);
    p.text_in(&s, words_r, Align::Centre, &words);
}

/// A bonus amount, whole when it is.
fn amount(v: f64) -> String {
    if v.fract().abs() < 1e-6 {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let whole = v.abs().round() as u64;
        abilities::num(whole)
    } else {
        format!("{v:.1}")
    }
}

/// What a bonus of the ladder gives, named in full where DreamWeave's short name is known.
fn bonus_name(name: &str) -> String {
    match name.to_ascii_lowercase().as_str() {
        "market" => "Market Listings".to_owned(),
        "mule" => "Mule Space".to_owned(),
        "buff" => "Buff Duration".to_owned(),
        "pickup" => "Pickup Speed".to_owned(),
        _ => name.to_owned(),
    }
}

/// The room a scrolling list's bar takes along its right edge, with a gap, when it has one.
fn scroll_room(p: &Painter<'_>, area: Rect, content: f32) -> f32 {
    let k = p.scale;
    if content <= area.h {
        return 4.0 * k;
    }
    kit::scrollbar_width(p).map_or(10.0, |w| w + 6.0) * k
}

/// The sort order's mark: three bars growing downward (lowest first) or shrinking (highest
/// first), beside an arrow pointing the way the values run.
fn sort_glyph(p: &mut Painter<'_>, r: Rect, descending: bool) {
    let k = p.scale;
    let colour = GOLD;
    let t = (1.6 * k).max(1.0);
    // The arrow: a shaft and a head at its far end.
    let ax = r.x + 3.0 * k;
    p.fill(Rect::new(ax, r.y + 1.0 * k, t, r.h - 2.0 * k), colour);
    let head = Rect::new(
        ax - 3.0 * k + t / 2.0,
        if descending {
            r.bottom() - 6.0 * k
        } else {
            r.y
        },
        6.0 * k,
        6.0 * k,
    );
    if descending {
        kit::down_arrow(p, head, colour);
    } else {
        kit::up_arrow(p, head, colour);
    }
    // The bars, short to long down the box for lowest first.
    for i in 0..3u8 {
        let n = f32::from(if descending { 3 - i } else { i + 1 });
        let y = r.y + 2.0 * k + f32::from(i) * 5.0 * k;
        p.fill(
            Rect::new(r.x + 8.0 * k, y, 2.6 * k * n + 2.0 * k, t),
            colour,
        );
    }
}

/// A card's inside.
fn pad(r: Rect, k: f32) -> Rect {
    Rect::new(
        r.x + 14.0 * k,
        r.y + 12.0 * k,
        r.w - 28.0 * k,
        r.h - 24.0 * k,
    )
}

/// Your place on board `key`.
fn rank(b: &boards::Boards, key: &str, you: &str) -> Option<u32> {
    let r = b.shown(key)?;
    r.rows
        .iter()
        .find(|row| boards::yours(row, key, you))
        .or(r.below.as_ref())
        .map(|row| row.rank)
}
