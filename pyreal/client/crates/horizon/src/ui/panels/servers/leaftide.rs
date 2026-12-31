//! Infinite Leaftide's window: its pages, what the server pushes as the character's properties and
//! what its commands answer. The formats are those of its public source at commit 5e0fe27c. Each
//! line of an answer is its own chat message, so a reading takes the lines that come close
//! together.

pub mod augs;
pub mod bank;
pub mod boards;
pub mod bonuses;
pub mod bounties;
pub mod fellowships;
mod overview;

use regex::Regex;

use super::asks::{Asks, Want};
use super::shell::{Card, View};
use super::{About, Heard, Page, Server, Tab, Watches};
use crate::draw::Rect;
use crate::ui::game::GameState;
use crate::ui::quiet::ServerAsk;

/// The most seconds between two lines of one answer.
const TOGETHER: f64 = 5.0;

/// The character's tier and enlightenments, among its Int properties.
const TIER: u32 = 9043;
const ENLIGHTENMENT: u32 = 390;

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a valid pattern")
}

/// A number the server writes with thousands' commas.
fn number(text: &str) -> Option<i64> {
    text.replace(',', "").parse().ok()
}

fn commas(n: i64) -> String {
    let sign = if n < 0 { "-" } else { "" };
    format!("{sign}{}", crate::ui::hud::grouped(n.unsigned_abs()))
}

/// A time left in its two largest units: "3d 7h", "2h 5m", "12m".
#[allow(clippy::cast_possible_truncation)]
fn left(seconds: f64) -> String {
    let m = (seconds.max(0.0) / 60.0).ceil() as i64;
    match (m / 1440, m / 60 % 24, m % 60) {
        (0, 0, m) => format!("{m}m"),
        (0, h, m) => format!("{h}h {m}m"),
        (d, h, _) => format!("{d}d {h}h"),
    }
}

/// Infinite Leaftide's id in Pyreal's list of known servers.
pub const ID: &str = "infinite-leaftide";

/// Its own pages, by their places in [`TABS`].
pub const BOUNTIES: usize = 0;
pub const BONUSES: usize = 1;
pub const AUGMENTATIONS: usize = 2;
pub const BANK: usize = 3;
pub const LEADERBOARDS: usize = 4;

static TABS: [Tab; 5] = [
    Tab {
        name: "Bounties",
        mark: "icon.target",
    },
    Tab {
        name: "Bonuses",
        mark: "icon.hourglass",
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
        mark: "icon.crown",
    },
];

/// Turns the health of nearby creatures on and off. The server answers neither.
static HEALTH_ASK: ServerAsk = ServerAsk {
    key: "nearby-health",
    reads: "Setting the health of nearby creatures",
    commands: &["/nearbyhealth on", "/nearbyhealth off"],
    aliases: &[],
    give_up: 1.5,
    rest: 0.0,
    answers: |_, _, _| None,
};

pub static ABOUT: About = About {
    id: ID,
    name: "Infinite Leaftide",
    summary: "A player against monsters server that goes on far past retail.",
    show: (
        "server-window-infinite-leaftide",
        "Show Infinite Leaftide Interface",
        "Show the Infinite Leaftide window. Turning this off closes it and stops its requests.",
    ),
    links: &[
        ("How to Play", "https://infiniteleaftide.online/how-to-play"),
        (
            "Beyond Retail",
            "https://infiniteleaftide.online/beyond-retail",
        ),
        ("Patch Notes", "https://infiniteleaftide.online/patch-notes"),
        ("Player Tools", "https://infiniteleaftide.online/tools"),
        (
            "Active Bonuses",
            "https://infiniteleaftide.online/active-bonuses",
        ),
        ("Discord", "https://discord.gg/hXqeXuX472"),
    ],
    rules: &[(
        "Automation",
        "This server asks you to check with its Discord before you automate anything.",
    )],
    differs: &[
        ("Levels", "There is no highest level."),
        (
            "Fellowships",
            "A fellowship can grow far past nine, and experience is always shared evenly.",
        ),
        (
            "Area Fellowships",
            "In some areas the server runs one fellowship for everyone there.",
        ),
        (
            "Augmentations",
            "Kills in Tier 11 lands and higher raise your augmentations.",
        ),
        (
            "Bank",
            "Pyreals, luminance, keys and coins can be banked anywhere.",
        ),
    ],
    commands: &[
        ("/usegems", "", "Uses the augmentation gems in your pack."),
        (
            "/corpses",
            "",
            "Lists your corpses, where they lie and how long they last.",
        ),
        ("/goals", "", "Shows the community goals."),
        ("/pets", "", "Lists the pets in your log."),
        ("/shinies", "", "Lists the shiny creatures in your log."),
        ("/clap", "", "Turns aetheria and chunks into banked coins."),
        ("/patchnotes", "", "Shows the latest patch notes."),
        ("/acecommands", "", "Lists all commands."),
    ],
    gap: 3.0,
    asks: &[
        &bonuses::ASK,
        &bonuses::RUNNING_ASK,
        &bonuses::QUESTS_ASK,
        &bonuses::QUEST_LIST_ASK,
        &augs::ASK,
        &bank::ASK,
        &boards::ASK,
        &fellowships::AREA_ASK,
    ],
    finder: Some(&fellowships::FINDER),
    watches: Watches {
        ints: &[ENLIGHTENMENT, TIER],
        int64s: &[
            // Balances.
            9004, 9005, 9015, 9020, 9021, 9027, 50601, 50602, //
            // Augmentations.
            9007, 9008, 9009, 9010, 9011, 9022, 9023, //
            // Hunting rewards.
            50667, 50671, 50672, 50673, 50674, 50675, 50676, 50678, 50679, 50680, 50681, 50682,
            50683, 50684, 50685, 50686, 50687, 50688, 50689, 50690, 50691, 50692, 50693, 50694,
        ],
        strings: &[bounties::QUALITY],
    },
};

/// What Infinite Leaftide has said this login, and its pages.
#[derive(Debug)]
pub struct Leaftide {
    pub bank: super::bank::Bank,
    pub boards: super::boards::Boards,
    pub augs: augs::Augs,
    pub bonuses: bonuses::Bonuses,
    pub bounties: bounties::Bounties,
    pub fellowships: fellowships::Fellowships,
    /// The character's name, for its own row on a leaderboard.
    you: String,
    now: f64,
    /// Whether the server was last asked to send the health of nearby creatures.
    health: bool,
}

impl Default for Leaftide {
    fn default() -> Self {
        Self {
            bank: super::bank::Bank::new(&bank::RULES),
            boards: super::boards::Boards::new(&boards::RULES),
            augs: augs::Augs::default(),
            bonuses: bonuses::Bonuses::default(),
            bounties: bounties::Bounties::default(),
            fellowships: fellowships::Fellowships::default(),
            you: String::new(),
            now: 0.0,
            health: false,
        }
    }
}

/// The character's Int64 property `id`, as the server pushed it.
fn pushed(state: &GameState) -> impl Fn(u32) -> Option<i64> + Copy + '_ {
    |id| state.own_properties.int64s.get(&id).copied()
}

impl Server for Leaftide {
    fn about(&self) -> &'static About {
        &ABOUT
    }

    fn tabs(&self) -> &'static [Tab] {
        &TABS
    }

    fn wants(&self, page: Page) -> Vec<Want> {
        match page {
            Page::Overview => vec![Want::new(&bonuses::ASK), Want::new(&bonuses::RUNNING_ASK)],
            Page::Own(BONUSES) => vec![
                Want::new(&bonuses::ASK),
                Want::new(&bonuses::RUNNING_ASK),
                Want::new(&bonuses::QUESTS_ASK),
            ],
            Page::Own(AUGMENTATIONS) => vec![Want::new(&augs::ASK)],
            Page::Own(BANK) => vec![Want::new(&bank::ASK)],
            Page::Own(LEADERBOARDS) => vec![self.boards.want()],
            Page::Own(_) | Page::Server => Vec::new(),
        }
    }

    fn page(&mut self, tab: usize, v: &mut View<'_, '_, '_>, r: Rect) {
        match tab {
            BOUNTIES => self.bounties.draw(v, r),
            BONUSES => self.bonuses.draw(v, r),
            AUGMENTATIONS => self.augs.draw(v, r),
            BANK => {
                self.bank.draw(v, r);
            }
            _ => self.boards.draw(v, r),
        }
    }

    fn cards(&self, state: &GameState, asks: &Asks) -> Vec<Card> {
        overview::cards(self, state, asks)
    }

    fn answered(&mut self, heard: Heard<'_>) -> bool {
        let any = |f: fn(&str) -> bool| heard.lines.iter().any(|l| f(l.trim_end()));
        match heard.ask.key {
            k if k == bank::ASK.key => {
                let read = self.bank.read(heard.lines);
                // The server says after the amount what it is for.
                for (_, value) in &mut self.bank.also {
                    if let Some(at) = value.find(" (") {
                        value.truncate(at);
                    }
                }
                read
            }
            k if k == boards::ASK.key => self.boards.answered(&heard, &self.you),
            k if k == augs::ASK.key => any(augs::begins),
            k if k == bonuses::QUEST_LIST_ASK.key => any(bonuses::begins_list),
            // Read line by line as they came ([`Self::hear`]).
            _ => true,
        }
    }

    fn hear(&mut self, line: &str, now: f64, asks: &mut Asks) {
        self.bank.hear(line, now, asks);
        let text = line.trim_end();
        let _ = self.bounties.hear(text, now)
            || self.augs.hear(text, now)
            || self.fellowships.hear(text, now)
            || self.bonuses.hear(text, now);
    }

    fn typed(&mut self, line: &str, now: f64, _asks: &mut Asks) {
        if bank::moves(line) {
            self.bank.moved_by_hand(now);
        }
    }

    fn follow(&mut self, state: &GameState, now: f64, _asks: &mut Asks) {
        self.now = now;
        if self.you != state.name {
            self.you.clone_from(&state.name);
        }
        bank::follow(&mut self.bank, pushed(state));
        let slots = state.own_properties.strings.get(&bounties::QUALITY);
        self.bounties.follow(slots.map(String::as_str), now);
    }

    fn fellowship_row(&mut self, v: &mut View<'_, '_, '_>, r: Rect) {
        self.fellowships.draw_switch(v, r);
    }

    fn fellowship_row_h(&self, name: Option<&str>) -> f32 {
        self.fellowships.row_h(name)
    }

    fn runs_fellowship(&self, name: &str) -> bool {
        self.fellowships.runs(name)
    }

    fn nearby_health(&mut self, on: bool, now: f64, asks: &mut Asks) {
        if on != self.health {
            self.health = on;
            asks.want_instead(Want::of(&HEALTH_ASK, usize::from(!on)), now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_left_reads_in_its_two_largest_units() {
        let says = [59.0, 720.0, 11_040.0, 283_000.0].map(left);
        assert_eq!(says, ["1m", "12m", "3h 4m", "3d 6h"]);
    }

    #[test]
    fn a_creature_s_health_is_asked_for_once_when_turned_on_and_once_when_off() {
        let (mut l, mut asks) = (Leaftide::default(), Asks::default());
        let next = |asks: &mut Asks, now| asks.next(now, 0.0, false).map(|(_, text)| text);
        l.nearby_health(false, 1.0, &mut asks);
        assert_eq!(next(&mut asks, 1.0), None, "off until turned on");
        l.nearby_health(true, 2.0, &mut asks);
        l.nearby_health(true, 3.0, &mut asks);
        assert_eq!(next(&mut asks, 3.0).as_deref(), Some("/nearbyhealth on"));
        assert_eq!(next(&mut asks, 3.0), None);
        l.nearby_health(false, 4.0, &mut asks);
        assert_eq!(next(&mut asks, 4.0).as_deref(), Some("/nearbyhealth off"));
        // Turned on and off again before either went, only the last goes.
        l.nearby_health(true, 5.0, &mut asks);
        l.nearby_health(false, 5.0, &mut asks);
        assert_eq!(next(&mut asks, 5.0).as_deref(), Some("/nearbyhealth off"));
        assert_eq!(next(&mut asks, 5.0), None);
    }
}
