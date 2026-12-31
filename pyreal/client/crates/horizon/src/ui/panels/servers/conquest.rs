//! Conquest's window: quests, augmentations with the next enlightenment, bank and leaderboards.
//! The formats read are those of the server's public source (xxtindalexx/Conquest-ACE, `live`
//! 4c5f9be1). Its lines can come out of order, so no answer is taken to begin with its heading.

pub mod arena;
pub mod augs;
pub mod bank;
pub mod boards;
pub mod cards;
pub mod enlighten;
pub mod fellowships;
pub mod maps;
pub mod quests;

use pyreal_primitives::ObjectId;
use regex::Regex;

use super::asks::{Asks, Want};
use super::bank::Bank;
use super::boards::Boards;
use super::shell::{Card, View};
use super::{About, Heard, Page, Server, Tab, Watches};
use crate::draw::Rect;
use crate::ui::appraisals::Appraisals;
use crate::ui::game::{Examined, GameState};
use crate::ui::plates::Longer;
use crate::ui::quiet::Ask;

/// Conquest's id in Pyreal's list of known servers.
pub const ID: &str = "conquest";

pub static ABOUT: About = About {
    id: ID,
    name: "Conquest",
    summary: "A custom PvE server with live events and a player killer system.",
    show: (
        "server-window-conquest",
        "Show Conquest Interface",
        "Show the Conquest window. Turning this off closes it and stops its requests.",
    ),
    links: &[],
    rules: &[(
        "",
        "Ask in the server's Discord before you use automation or play several characters at once.",
    )],
    differs: &[
        (
            "Highest level",
            "300, with a skill credit at every fifth level past 275",
        ),
        (
            "Fellowships",
            "Up to 14 members. Everyone shares evenly once each is above level 1.",
        ),
        ("Enlightenment", "From level 300, up to 100 times"),
        ("Luminance", "Goes to your bank as you earn it"),
    ],
    commands: &[
        ("/bank", "", "Shows the bank's commands."),
        ("/b", "", "Shows what is in your bank."),
        ("/augs", "", "Lists your augmentations."),
        ("/enl augs", "", "Lists your enlightenment augmentations."),
        ("/bonus", "", "Lists what adds to your XP."),
        ("/fship list", "", "Lists fellowships that want members."),
        (
            "/top level",
            "",
            "Shows the highest levels. Other boards work the same way.",
        ),
        (
            "/lph start",
            "",
            "Starts the server's own luminance count from zero.",
        ),
        (
            "/rrtm",
            "",
            "Moves the treasure map you examined last to where you stand, near its place.",
        ),
        ("/myquests", "", "Lists your character's quests."),
        ("/myqstlist", "", "Lists the quests your account has done."),
        ("/arena info", "", "Shows the arena queues and matches."),
    ],
    gap: 3.0,
    asks: &[
        &bank::ASK,
        &quests::ASK,
        &augs::ASK,
        &augs::PERKS_ASK,
        &augs::BONUS_ASK,
        &boards::ASK,
    ],
    finder: Some(&fellowships::FINDER),
    watches: Watches::NONE,
};

/// The window's own pages, by their places among its tabs.
pub const QUESTS: Page = Page::Own(0);
pub const AUGMENTATIONS: Page = Page::Own(1);
pub const BANK: Page = Page::Own(2);
pub const LEADERBOARDS: Page = Page::Own(3);

static TABS: [Tab; 4] = [
    Tab {
        name: "Quests",
        mark: "menu.journal",
    },
    Tab {
        name: "Augmentations",
        mark: "icon.luminance",
    },
    Tab {
        name: "Bank",
        mark: "icon.coins",
    },
    Tab {
        name: "Leaderboards",
        mark: "menu.allegiance",
    },
];

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a valid pattern") // LINT-OK: each is read with in the tests.
}

/// A number the server writes with thousands' commas.
fn number(text: &str) -> Option<i64> {
    text.replace(',', "").parse().ok()
}

fn commas(n: i64) -> String {
    let sign = if n < 0 { "-" } else { "" };
    format!("{sign}{}", crate::ui::hud::grouped(n.unsigned_abs()))
}

/// Seconds the server's "wait N more seconds" stands for: it cuts N down to a whole number.
#[allow(clippy::cast_precision_loss)]
fn wait_seconds(n: i64) -> f64 {
    n.max(0) as f64 + 1.0
}

/// What Conquest has said this login.
#[derive(Debug)]
pub struct Conquest {
    pub bank: Bank,
    pub luminance: bank::Luminance,
    pub augs: augs::Augs,
    pub boards: Boards,
    pub quests: quests::Quests,
    pub maps: maps::Maps,
    /// The player's name, for their own row on a board.
    name: String,
}

impl Default for Conquest {
    fn default() -> Self {
        Self {
            bank: Bank::new(&bank::RULES),
            luminance: bank::Luminance::default(),
            augs: augs::Augs::default(),
            boards: Boards::new(&boards::RULES),
            quests: quests::Quests::default(),
            maps: maps::Maps::default(),
            name: String::new(),
        }
    }
}

impl Server for Conquest {
    fn about(&self) -> &'static About {
        &ABOUT
    }

    fn tabs(&self) -> &'static [Tab] {
        &TABS
    }

    fn wants(&self, page: Page) -> Vec<Want> {
        match page {
            Page::Overview => vec![Want::new(&bank::ASK), Want::new(&quests::ASK)],
            QUESTS => vec![Want::new(&quests::ASK)],
            AUGMENTATIONS => self.augs.wants(),
            BANK => vec![Want::new(&bank::ASK)],
            LEADERBOARDS => vec![self.boards.want()],
            Page::Own(_) | Page::Server => Vec::new(),
        }
    }

    fn page(&mut self, tab: usize, v: &mut View<'_, '_, '_>, r: Rect) {
        match Page::Own(tab) {
            QUESTS => self.quests.draw(v, r),
            AUGMENTATIONS => self.augs.draw(v, &self.bank, r),
            BANK => {
                let under = self.bank.draw(v, r);
                self.luminance.draw(v, under);
            }
            _ => self.boards.draw(v, r),
        }
    }

    fn cards(&self, state: &GameState, asks: &Asks) -> Vec<Card> {
        cards::cards(self, state, asks)
    }

    fn pressed(&mut self, which: u32, v: &mut View<'_, '_, '_>) {
        match which {
            cards::DEPOSIT => self.bank.deposit_everything(v),
            _ => {
                self.augs.view = augs::Showing::Enlightenment;
                v.go = Some(AUGMENTATIONS);
            }
        }
    }

    fn answered(&mut self, heard: Heard<'_>) -> bool {
        match heard.ask.key {
            "bank" => self.bank.read(heard.lines),
            "quests" => quests::read(heard.lines),
            "boards" => {
                let lines = boards::tidy(heard.lines);
                let heard = Heard {
                    lines: &lines,
                    ..heard
                };
                self.boards.answered(&heard, &self.name)
            }
            // The finder reads its own.
            "fellowships" => true,
            _ => self.augs.answered(&heard),
        }
    }

    fn typed(&mut self, line: &str, now: f64, _asks: &mut Asks) {
        if bank::moves(line) {
            self.bank.moved_by_hand(now);
        }
    }

    fn hear(&mut self, line: &str, now: f64, asks: &mut Asks) {
        self.bank.hear(line, now, asks);
        self.luminance.hear(line, now);
        self.maps.hear(line);
        if let Some(b) = augs::bought(line) {
            self.augs.bought(&b);
            self.luminance.spent(b.spent);
            asks.after_change(Want::new(&augs::ASK), now);
            asks.after_change(Want::new(&bank::ASK), now);
        }
    }

    fn under_cards(&mut self, v: &mut View<'_, '_, '_>, r: Rect) {
        self.maps.draw(v, r);
    }

    fn leads_to(&self, details: &Examined) -> Option<(f64, f64)> {
        self.maps.leads_to(details)
    }

    fn assesses(
        &mut self,
        state: &GameState,
        book: &mut Appraisals,
        shown: bool,
        now: f64,
    ) -> (Vec<ObjectId>, Option<ObjectId>) {
        self.maps.follow(state, book, shown, now)
    }

    /// Each Duration augmentation adds a twentieth, once `/augs` was read.
    fn longer(&self) -> Longer {
        #[allow(clippy::cast_precision_loss)] // LINT-OK: hundreds of levels.
        let levels = self.augs.level("Duration").unwrap_or(0) as f64;
        Longer {
            added: levels * 0.05,
            over_time: true,
        }
    }

    fn follow(&mut self, state: &GameState, now: f64, asks: &mut Asks) {
        if self.name != state.name {
            self.name.clone_from(&state.name);
        }
        // The journal reads the quests too, at sign-in and on its own Refresh: that is this
        // page's reading as well, and it starts the server's wait.
        let read = state.journal.quests_read;
        if read != self.quests.known && asks.busy().is_none() {
            self.quests.known = read;
            if read.is_some() {
                let key = Want::new(&quests::ASK).key();
                let late = asks.read_at(key).is_none_or(|at| now - at > 5.0);
                if late {
                    asks.sent(Ask::Server(key.0, key.1), now);
                    asks.ended(key, Ok(()), now);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
