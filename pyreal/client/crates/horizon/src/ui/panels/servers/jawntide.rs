//! JawnTide's window: its arena, Town Control, bank and mule, read from the System lines that
//! answer its commands. A reply is one message of several lines. The formats are those of its
//! public source at `bd4a09bf4` (2026-12-29).

use std::sync::LazyLock;

use regex::Regex;

use super::asks::{Asks, Want};
use super::shell::{Card, View};
use super::{About, Heard, Page, Server, Tab, Watches};
use crate::draw::Rect;
use crate::ui::game::GameState;

pub mod arena;
pub mod bank;
pub mod filters;
pub mod mule;
mod pages;
pub mod towns;

/// JawnTide's id in Pyreal's list of known servers.
pub const ID: &str = "jawntide";

/// The seconds between two commands: the server's shared wait is 3, and a little is left for a
/// line that takes longer to get there than the one before it.
const REST: f64 = 3.3;

/// The module's pages, by their places in its tabs.
pub const ARENA: usize = 0;
pub const TOWNS: usize = 1;
pub const BANK: usize = 2;
pub const MULE: usize = 3;

pub static ABOUT: About = About {
    id: ID,
    name: "JawnTide",
    summary: "A player killer server with arenas, Town Control, a bank your whole account shares and a mule for storage.",
    show: (
        "server-window-jawntide",
        "Show JawnTide Interface",
        "Show the JawnTide window. Turning this off closes it and stops its requests.",
    ),
    links: &[
        ("Website", "https://jawntide.com/"),
        ("Patch Notes", "https://jawntide.com/patch-notes"),
        ("Wiki", "https://jawntide.com/wiki"),
        ("Town Control", TOWN_PAGE),
        ("Arena", "https://jawntide.com/arena"),
        ("Levels", "https://jawntide.com/levels"),
        ("Discord", "https://discord.gg/f4CM9yqGbF"),
    ],
    rules: &[
        ("", "Up to 3 accounts logged in at a time per person."),
        ("", "No VPNs or proxies."),
        (
            "",
            "Kills between characters on the same internet connection give no PK Trophies and no Town Control rewards.",
        ),
    ],
    differs: &[],
    commands: &[
        ("/arena join", "1v1", "Joins an arena queue. Also 110, 2v2, ffa, tugak and group. JawnTide takes one of these commands every 3 seconds."),
        ("/arena cancel", "", "Leaves the arena queue, or stops watching a match."),
        ("/town-owners", "", "Shows who owns Holtburg, Shoushi and Yaraq. It shares the 3 second wait."),
        ("/bank", "", "Shows your bank balances."),
        ("/top bank", "", "Shows the richest banks."),
        ("/find", "<name>", "Looks for an item on your mule, characters and house. It waits 5 seconds."),
        ("/fi", "", "Brings back creatures you can't see. It waits a minute."),
        ("/who", "", "Lists your allegiance members who are online."),
        ("/mule search help", "", "Lists the words a mule search takes."),
        ("/mule", "", "Gives you your My Mule gem."),
    ],
    gap: REST,
    asks: &[
        &bank::BANK,
        &bank::LOG,
        &bank::SALES,
        &bank::PURCHASES,
        &bank::RICHEST,
        &arena::INFO,
        &arena::STATS,
        &arena::RANKS,
        &arena::JOIN,
        &towns::OWNERS,
        &towns::RESPITE,
        &mule::GUESTS,
    ],
    finder: None,
    watches: Watches::NONE,
};

/// Town Control on the server's website.
const TOWN_PAGE: &str = "https://jawntide.com/towns";

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a valid pattern")
}

static WAIT: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^To prevent abuse, you can only issue this player command every (\d+) seconds\. Please try again later\.$",
    )
});

/// A number the server writes with or without thousands' commas.
#[must_use]
pub fn number(text: &str) -> Option<i64> {
    text.replace(',', "").parse().ok()
}

/// The seconds of a `1h 2m 3s` span.
#[must_use]
pub fn span(text: &str) -> Option<u32> {
    let mut parts = text.split_whitespace();
    let mut part = |unit: char| parts.next()?.strip_suffix(unit)?.parse::<u32>().ok();
    let (h, m, s) = (part('h')?, part('m')?, part('s')?);
    h.checked_mul(3600)?.checked_add(m * 60 + s)
}

/// The wait the server names when it refuses a command that came too soon after another.
#[must_use]
pub fn too_soon(text: &str) -> Option<u32> {
    WAIT.captures(text.trim())?[1].parse().ok()
}

/// What JawnTide has said this login.
#[derive(Debug)]
pub struct JawnTide {
    pub bank: bank::Bank,
    pub arena: arena::Arena,
    pub ladders: super::boards::Boards,
    pub towns: towns::Towns,
    pub mule: mule::Mule,
    pub search: filters::Search,
    /// The arena's or a town's command the player pressed, until the shared wait lets it go.
    pub waiting: Option<String>,
    /// When the last such command of theirs went.
    pressed: f64,
    /// What was heard since signing in, the latest last, in words.
    pub news: Vec<(f64, String)>,
    /// The page drawn last, and when.
    drawn: Option<(Page, f64)>,
    /// The character's name.
    who: String,
    ui: pages::Ui,
}

impl Default for JawnTide {
    fn default() -> Self {
        Self {
            bank: bank::Bank::default(),
            arena: arena::Arena::default(),
            ladders: super::boards::Boards::new(&arena::LADDERS),
            towns: towns::Towns::default(),
            mule: mule::Mule::default(),
            search: filters::Search::blank(),
            waiting: None,
            pressed: f64::NEG_INFINITY,
            news: Vec::new(),
            drawn: None,
            who: String::new(),
            ui: pages::Ui::default(),
        }
    }
}

/// How many lines of news are kept.
const NEWS_KEPT: usize = 50;

impl JawnTide {
    /// The buttons and boxes of the page drawn last, by their words, for tests.
    #[must_use]
    pub fn controls(&self) -> &[(String, Rect)] {
        &self.ui.controls
    }

    /// Whether `page` stands open at `now`.
    fn shows(&self, page: Page, now: f64) -> bool {
        self.drawn
            .is_some_and(|(p, at)| p == page && now - at < 0.5)
    }

    /// The seconds until the server takes another command of the shared wait.
    #[must_use]
    pub fn shared_wait(&self, asks: &Asks, now: f64) -> f64 {
        let shared = [
            &arena::INFO,
            &arena::STATS,
            &arena::RANKS,
            &arena::JOIN,
            &towns::OWNERS,
            &towns::RESPITE,
        ];
        shared
            .into_iter()
            .flat_map(|a| (0..a.commands.len()).map(move |i| (a, i)))
            .map(|key| asks.wait(key, now))
            .fold((self.pressed + REST - now).max(0.0), f64::max)
    }

    /// `text` was pressed: it goes once the shared wait lets it, before the page's own asks.
    /// Pressed again while it waits, it does not go.
    fn press(&mut self, text: String) {
        self.waiting = (self.waiting.as_ref() != Some(&text)).then_some(text);
    }

    /// Sends the command waiting, where it may go now.
    fn send_waiting(&mut self, v: &mut View<'_, '_, '_>) {
        let now = v.now();
        if self.waiting.is_none() {
            return;
        }
        // The page's own asks hold off until it went.
        v.asks.typed(now);
        if self.shared_wait(v.asks, now) <= 0.0 {
            if let Some(text) = self.waiting.take() {
                self.pressed = now;
                self.arena.sent(&text);
                v.say(text);
            }
        }
    }

    fn told(&mut self, at: f64, words: String) {
        self.news.push((at, words));
        let over = self.news.len().saturating_sub(NEWS_KEPT);
        self.news.drain(..over);
    }
}

impl Server for JawnTide {
    fn about(&self) -> &'static About {
        &ABOUT
    }

    fn tabs(&self) -> &'static [Tab] {
        const fn tab(name: &'static str, mark: &'static str) -> Tab {
            Tab { name, mark }
        }
        const {
            &[
                tab("Arena", "icon.swords"),
                tab("Towns", "icon.flag"),
                tab("Bank", "icon.coins"),
                tab("Mule", "icon.chest"),
            ]
        }
    }

    fn wants(&self, page: Page) -> Vec<Want> {
        match page {
            Page::Overview => vec![
                Want::new(&bank::BANK),
                Want::new(&arena::INFO),
                Want::new(&towns::OWNERS),
            ],
            Page::Own(ARENA) => vec![
                Want::new(&arena::INFO),
                Want::new(&arena::STATS),
                self.ladders.want(),
            ],
            Page::Own(TOWNS) => vec![Want::new(&towns::OWNERS)],
            Page::Own(BANK) => self.bank.wants(),
            Page::Own(_) => vec![Want::new(&mule::GUESTS)],
            Page::Server => Vec::new(),
        }
    }

    fn page(&mut self, tab: usize, v: &mut View<'_, '_, '_>, r: Rect) {
        self.drawn = Some((Page::Own(tab), v.now()));
        self.ui.controls.clear();
        match tab {
            ARENA => self.arena_page(v, r),
            TOWNS => self.towns_page(v, r),
            BANK => self.bank_page(v, r),
            _ => self.mule_page(v, r),
        }
        self.send_waiting(v);
    }

    fn cards(&self, state: &GameState, asks: &Asks) -> Vec<Card> {
        self.overview_cards(state, asks)
    }

    fn under_cards(&mut self, v: &mut View<'_, '_, '_>, r: Rect) {
        self.drawn = Some((Page::Overview, v.now()));
        self.news_list(v, r);
    }

    fn answered(&mut self, heard: Heard<'_>) -> bool {
        // The lines were read as they were heard: here only whether they held an answer.
        let any = |reads: fn(&str) -> bool| heard.lines.iter().any(|l| reads(l));
        match heard.ask.key {
            "arena-rank" => self.ladders.answered(&heard, &self.who),
            "arena-join" => {
                if let Some(kind) = arena::Kind::ALL.get(heard.which) {
                    self.arena.joined_by_hand(*kind);
                }
                true
            }
            "arena-info" => any(|l| arena::info(l).is_some()),
            "arena-stats" => any(|l| arena::record(l).is_some()),
            "town-owners" => any(|l| towns::owners(l).is_some()),
            "town-respite" => any(|l| towns::respite(l).is_some()),
            "bank" => any(|l| bank::balances(l).is_some()),
            "bank-log" => any(|l| bank::log(l).is_some()),
            "richest" => any(|l| bank::richest(l).is_some()),
            "mule-guests" => any(|l| mule::guests(l).is_some()),
            _ => true,
        }
    }

    fn hear(&mut self, line: &str, now: f64, asks: &mut Asks) {
        // The mule first: a guest it cannot find is refused in the bank's words.
        if self.mule.hear(line) {
            return;
        }
        let bank_shown = self.shows(Page::Own(BANK), now);
        if self.bank.hear(line, now, bank_shown, asks) {
            if let Some(words) = pages::received(line) {
                self.told(now, words);
            }
            return;
        }
        let queued = self.arena.queued;
        if self.arena.hear(line) {
            if let Some(news) = arena::news(line) {
                self.told(now, pages::arena_words(&news));
            }
            // The player's own place in a queue changed: the page open on them is read again.
            if self.arena.queued != queued && self.shows(Page::Own(ARENA), now) {
                asks.after_change(Want::new(&arena::INFO), now);
            }
            return;
        }
        if let Some(battle) = towns::battle(line) {
            self.told(now, pages::battle_words(&battle));
        }
        if !self.towns.hear(line, now) && too_soon(line).is_some() && now - self.pressed < 2.0 {
            self.arena.refused = Some(line.trim().to_owned());
        }
    }

    fn follow(&mut self, state: &GameState, now: f64, _asks: &mut Asks) {
        if self.who != state.name {
            self.who.clone_from(&state.name);
        }
        self.mule.follow(state.shop.is_some());
        // A command left waiting on a page that closed does not go later.
        if self.drawn.is_none_or(|(_, at)| now - at > 0.5) {
            self.waiting = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::arena::{Arena, Kind};
    use super::{span, too_soon, Server, ABOUT};

    #[test]
    fn a_command_sent_too_soon_names_its_wait_and_ends_only_the_asks_that_share_it() {
        let refused = "To prevent abuse, you can only issue this player command every 3 seconds. Please try again later.";
        assert_eq!(too_soon(refused), Some(3));
        assert_eq!(too_soon("Please try again later."), None);
        for ask in ABOUT.asks {
            let shares = ["arena", "town", "richest"]
                .iter()
                .any(|a| ask.key.starts_with(a));
            assert_eq!(
                (ask.answers)(refused, 0, &[]),
                shares.then_some(true),
                "{}",
                ask.key
            );
        }
    }

    #[test]
    fn a_queue_joined_by_hand_is_known_by_the_command_typed() {
        let mut j = super::JawnTide::default();
        let joined = "You have successfully joined the 1v1 arena queue";
        assert_eq!(super::arena::JOIN.typed_by("/Arena  join 110"), Some(1));
        assert_eq!((super::arena::JOIN.answers)(joined, 1, &[]), Some(true));
        j.arena.hear(joined);
        assert_eq!(j.arena.queued, Some(Kind::OneVOne));
        assert!(j.answered(super::Heard {
            ask: &super::arena::JOIN,
            which: 1,
            lines: &[joined.to_owned()],
            now: 1.0,
        }));
        assert_eq!(j.arena.queued, Some(Kind::OneTen));
        // Joining was refused: no queue is made of it.
        let mut a = Arena::default();
        a.joined_by_hand(Kind::Ffa);
        assert_eq!(a.queued, None);
    }

    #[test]
    fn a_span_reads_hours_minutes_and_seconds() {
        assert_eq!(span("1h 2m 3s"), Some(3723));
        assert_eq!(span("0h 0m 0s"), Some(0));
        assert_eq!(span("2m 3s"), None);
    }
}
