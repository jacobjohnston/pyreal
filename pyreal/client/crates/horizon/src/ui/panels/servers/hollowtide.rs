//! Hollowtide's window. Its pages are the world bosses and live events ([`bosses`]), the group
//! board ([`groups`]), the locked items ([`locks`]) and, while the server has any of it on, player
//! killing ([`pk`]). All of it is read from what the server's commands answer.
//!
//! Hollowtide takes six chat lines in ten seconds, commands among them, and the same line twice in
//! thirty, so the window asks at most three times in ten seconds and rests each question for half
//! a minute.

pub mod bosses;
mod bosses_page;
pub mod groups;
mod groups_page;
pub mod item_link;
pub mod locks;
mod locks_page;
pub mod pk;
mod pk_page;
pub mod table;

use pyreal_client_contract::journal::QuestTimerView;
use pyreal_primitives::ObjectId;
use regex::Regex;

use super::asks::{Asks, Want};
use super::shell::{Card, Press, View};
use super::{About, Heard, Page, Server, Tab, Watches};
use crate::draw::Rect;
use crate::ui::game::{GameState, Item};
use crate::ui::quiet::ServerAsk;

/// Hollowtide's id in Pyreal's list of known servers.
pub const ID: &str = "hollowtide";

/// How long a question rests, and how long it waits for its answer, in seconds.
const REST: f64 = 30.0;
const GIVE_UP: f64 = 8.0;

pub static BOSSES: ServerAsk = ServerAsk {
    key: "bosses",
    reads: "Reading the world bosses",
    commands: &["/worldboss"],
    aliases: &[("/worldboss status", 0)],
    give_up: GIVE_UP,
    rest: REST,
    answers: |text, _, _| bosses::boss_line(text).then_some(false),
};
pub static EVENTS: ServerAsk = ServerAsk {
    key: "events",
    reads: "Reading the live events",
    commands: &["/events"],
    aliases: &[],
    give_up: GIVE_UP,
    rest: REST,
    answers: |text, _, _| bosses::event_line(text),
};
pub static FESTIVAL: ServerAsk = ServerAsk {
    key: "festival",
    reads: "Reading the festivals",
    commands: &["/festival"],
    aliases: &[],
    give_up: GIVE_UP,
    rest: REST,
    answers: |text, _, so_far| bosses::festival_line(so_far, text),
};
pub static GROUPS: ServerAsk = ServerAsk {
    key: "groups",
    reads: "Reading the group board",
    commands: &["/lfgboard"],
    aliases: &[],
    give_up: GIVE_UP,
    rest: REST,
    answers: |text, _, so_far| groups::board_line(so_far, text),
};
pub static LOCKED: ServerAsk = ServerAsk {
    key: "locked",
    reads: "Reading your locked items",
    commands: &["/lockeditems"],
    aliases: &[],
    give_up: GIVE_UP,
    rest: REST,
    answers: |text, _, so_far| locks::list_line(so_far, text),
};
pub static PK_BOARD: ServerAsk = ServerAsk {
    key: "pkboard",
    reads: "Reading which PK boards are open",
    commands: &["/pkboard"],
    aliases: &[],
    give_up: GIVE_UP,
    rest: REST,
    answers: |text, _, _| pk::board_line(text),
};
pub static LADDER: ServerAsk = ServerAsk {
    key: "ladder",
    reads: "Reading the renown ladder",
    commands: &["/pkladder"],
    aliases: &[],
    give_up: GIVE_UP,
    rest: REST,
    answers: |text, _, _| pk::ladder_line(text),
};
pub static BOUNTIES: ServerAsk = ServerAsk {
    key: "bounties",
    reads: "Reading the bounties",
    commands: &["/bounty"],
    aliases: &[],
    give_up: GIVE_UP,
    rest: REST,
    answers: |text, _, _| pk::bounty_line(text),
};
pub static SHRINES: ServerAsk = ServerAsk {
    key: "shrines",
    reads: "Reading the Shadow Shrines",
    commands: &["/shrines"],
    aliases: &[],
    give_up: GIVE_UP,
    rest: REST,
    answers: |text, _, _| pk::shrine_line(text),
};

/// The number an item goes by in chat, for the one item it is asked for.
pub static ITEM_LINK: ServerAsk = ServerAsk {
    key: "itemlink",
    reads: "Reading an item's link",
    commands: &["/itemlink make"],
    aliases: &[],
    give_up: GIVE_UP,
    rest: 0.0,
    answers: |text, _, _| matches!(item_link::made(text), Some(Ok(_))).then_some(true),
};

pub static ABOUT: About = About {
    id: ID,
    name: "Hollowtide",
    summary: "A player killer server where bots and playing several characters at once are welcome.",
    show: (
        "server-window-hollowtide",
        "Show Hollowtide Interface",
        "Show the Hollowtide window. Turning this off closes it and stops its requests.",
    ),
    links: &[
        ("Hollowtide", "https://hollowtide.org/"),
        ("About", "https://hollowtide.org/about/"),
    ],
    rules: &[
        (
            "",
            "Bots and playing several characters at once are welcome.",
        ),
        ("", "Worn items can drop when another player kills you."),
        (
            "",
            "Characters under level 10 cannot give, trade or drop items.",
        ),
        (
            "",
            "You can send 6 chat messages in 10 seconds. Commands count. Pyreal spaces its own to leave you room.",
        ),
    ],
    differs: &[],
    commands: &[
        (
            "/worldboss",
            "",
            "Shows when the world bosses rise. /worldboss claim collects waiting rewards.",
        ),
        (
            "/events",
            "",
            "Shows the live event now or next. /festival shows the festival.",
        ),
        (
            "/lfgboard",
            "",
            "Shows the group board. /lfgboard post adds your own line.",
        ),
        (
            "/lockitem",
            "",
            "Locks an item you carry. /unlockitem unlocks it.",
        ),
        ("/pkboard", "", "Lists the PK features this server has on."),
        (
            "/mail",
            "",
            "Leaves a message for a character who is offline.",
        ),
        ("/features", "", "Lists feature requests and takes votes."),
    ],
    gap: 4.0,
    asks: &[
        &BOSSES, &EVENTS, &FESTIVAL, &GROUPS, &LOCKED, &PK_BOARD, &LADDER, &BOUNTIES, &SHRINES, &ITEM_LINK,
    ],
    finder: None,
    watches: Watches::NONE,
};

/// The pages' places among the module's own.
const BOSSES_PAGE: usize = 0;
const GROUPS_PAGE: usize = 1;
const LOCKS_PAGE: usize = 2;
const PK_PAGE: usize = 3;

const TABS: [Tab; 4] = [
    Tab {
        name: "Bosses",
        mark: "icon.swords",
    },
    Tab {
        name: "Groups",
        mark: "icon.players",
    },
    Tab {
        name: "Locked Items",
        mark: "icon.chest",
    },
    Tab {
        name: "PK",
        mark: "icon.target",
    },
];

/// The Overview's own buttons.
const WAYPOINT: u32 = 0;
const JOURNAL: u32 = 1;

/// The item menu's own rows.
const LOCK: u32 = 0;
const UNLOCK: u32 = 1;
const LINK: u32 = 2;

/// The action that opens the Journal, and shuts it.
const TOGGLE_JOURNAL: u32 = 0x1000_0128;

/// The world's clock against the interface's.
#[derive(Debug, Clone, Copy, Default)]
struct Clock {
    /// The interface's clock.
    now: f64,
    /// Unix seconds at the interface's zero.
    zero: f64,
    /// The player's time zone, in seconds from UTC.
    offset: i64,
}

impl Clock {
    fn at(self, now: f64) -> Self {
        Self { now, ..self }
    }

    /// The interface's time `t` in Unix seconds.
    #[allow(clippy::cast_possible_truncation)] // LINT-OK: this century's seconds.
    fn unix(&self, t: f64) -> i64 {
        (self.zero + t).round() as i64
    }
}

/// What Hollowtide has said this login. Each reading has when it was read, on the interface's
/// clock.
#[derive(Debug, Default)]
pub struct Hollowtide {
    clock: Clock,
    /// The character's name.
    you: String,
    pub bosses: Option<(bosses::Bosses, f64)>,
    pub events: Option<(bosses::Events, f64)>,
    pub festivals: Option<(bosses::Festivals, f64)>,
    events_scroll: f32,
    pub groups: groups_page::Groups,
    pub locks: locks_page::Locks,
    pub pk: pk_page::Pk,
    /// The item a link was asked for, then its link and when it came.
    linking: Option<ObjectId>,
    linked: Option<(ObjectId, String, f64)>,
    /// A link for the chat bar.
    paste: Option<String>,
    /// The buttons drawn this frame, for tests.
    pub controls: Vec<(String, Rect)>,
}

impl Hollowtide {
    /// Sets the waypoint to the live event.
    fn waypoint(&self, v: &mut View<'_, '_, '_>) {
        let event = self.events.as_ref().and_then(|(e, _)| e.now.as_ref());
        v.out.waypoint_to = event.and_then(|e| place(&e.place));
    }

    fn linked(&mut self, lines: &[String], now: f64) -> bool {
        let link = lines.iter().find_map(|l| item_link::made(l)?.ok());
        let (Some(link), Some(item)) = (link, self.linking.take()) else {
            return false;
        };
        self.paste = Some(link.clone());
        self.linked = Some((item, link, now));
        true
    }
}

impl Server for Hollowtide {
    fn about(&self) -> &'static About {
        &ABOUT
    }

    /// PK is there only while the server has some of it on.
    fn tabs(&self) -> &'static [Tab] {
        if self.pk.any() {
            &TABS
        } else {
            &TABS[..PK_PAGE]
        }
    }

    fn wants(&self, page: Page) -> Vec<Want> {
        match page {
            Page::Overview => vec![Want::new(&BOSSES), Want::new(&EVENTS), Want::new(&PK_BOARD)],
            Page::Own(BOSSES_PAGE) => {
                vec![Want::new(&BOSSES), Want::new(&EVENTS), Want::new(&FESTIVAL)]
            }
            Page::Own(GROUPS_PAGE) => vec![Want::new(&GROUPS)],
            Page::Own(LOCKS_PAGE) => vec![Want::new(&LOCKED)],
            Page::Own(_) => self.pk.want().into_iter().collect(),
            Page::Server => Vec::new(),
        }
    }

    fn page(&mut self, tab: usize, v: &mut View<'_, '_, '_>, r: Rect) {
        self.controls.clear();
        match tab {
            BOSSES_PAGE => self.bosses_page(v, r),
            GROUPS_PAGE => {
                self.groups.draw(v, &self.you, &mut self.controls, r);
            }
            LOCKS_PAGE => self.locks.draw(v, &mut self.controls, r),
            _ => self
                .pk
                .draw(v, &self.you, self.clock.offset, &mut self.controls, r),
        }
    }

    fn cards(&self, state: &GameState, asks: &Asks) -> Vec<Card> {
        let now = self.clock.now;
        let bosses = self.bosses.as_ref().map(|(b, at)| (b, *at));
        let events = self.events.as_ref().map(|(e, at)| (e, *at));
        let mut cards = vec![
            bosses_page::boss_card(bosses, &self.clock),
            bosses_page::event_card(events, now),
            quest_card(state),
            self.groups.card(&self.you, asks, now),
            self.locks.card(state, asks, now),
        ];
        if self.pk.any() {
            cards.push(self.pk.card(asks, now));
        }
        cards
    }

    fn pressed(&mut self, which: u32, v: &mut View<'_, '_, '_>) {
        match which {
            WAYPOINT => self.waypoint(v),
            _ => v.out.actions.push(TOGGLE_JOURNAL),
        }
    }

    fn answered(&mut self, heard: Heard<'_>) -> bool {
        let (lines, at) = (heard.lines, heard.now);
        match heard.ask.key {
            "bosses" => take(&mut self.bosses, bosses::read_bosses(lines), at),
            "events" => take(&mut self.events, bosses::read_events(lines), at),
            "festival" => take(&mut self.festivals, bosses::read_festivals(lines), at),
            "groups" => self.groups.answered(lines, at),
            "locked" => self.locks.answered(lines),
            "itemlink" => self.linked(lines, at),
            _ => self.pk.answered(heard.ask, lines),
        }
    }

    fn hear(&mut self, line: &str, now: f64, asks: &mut Asks) {
        self.groups.hear(line, now);
        self.locks.hear(line, now);
        self.pk.hear(line, now, asks);
    }

    fn typed(&mut self, line: &str, _now: f64, _asks: &mut Asks) {
        self.groups.typed(line);
    }

    /// Lock, Unlock, or both where the server's list leaves the item's lock open, and its link.
    fn item_acts(&self, state: &GameState, item: &Item) -> Vec<(u32, &'static str)> {
        let mut rows = match self.locks.locked(state, item.id) {
            Some(true) => vec![(UNLOCK, "Unlock")],
            Some(false) => vec![(LOCK, "Lock")],
            None => vec![(LOCK, "Lock"), (UNLOCK, "Unlock")],
        };
        rows.push((LINK, "Link in Chat"));
        rows
    }

    fn item_act(&mut self, which: u32, item: &Item, now: f64, asks: &mut Asks) -> Option<String> {
        let id = item.id;
        if which != LINK {
            return Some(self.locks.send(id, which == LOCK, now));
        }
        // The server takes the same line once in half a minute.
        let recent = self.linked.as_ref();
        let recent = recent.filter(|(of, _, at)| *of == id && now - at < REST);
        if let Some((_, link, _)) = recent {
            self.paste = Some(link.clone());
        } else {
            self.linking = Some(id);
            let line = format!("/itemlink make 0x{:08X}", id.0);
            asks.want_instead(Want::new(&ITEM_LINK).saying(line), now);
        }
        None
    }

    /// The items named in a chat line, each asking the server what it is.
    fn chat_links(&self, text: &str) -> Vec<(usize, usize, String)> {
        let chars = |to: usize| text[..to].chars().count();
        let links = item_link::links(text).into_iter();
        links
            .map(|l| {
                let (s, e) = (chars(l.at.start), chars(l.at.end));
                (s, e, format!("/itemlink show {}", l.id))
            })
            .collect()
    }

    fn paste(&mut self) -> Option<String> {
        self.paste.take()
    }

    fn follow(&mut self, state: &GameState, now: f64, _asks: &mut Asks) {
        #[allow(clippy::cast_precision_loss)] // LINT-OK: this century's seconds.
        let zero = state.wall as f64 - now;
        self.clock = Clock {
            now,
            zero,
            offset: i64::from(state.utc_offset),
        };
        if self.you != state.name {
            self.you.clone_from(&state.name);
        }
    }
}

/// The Overview's Quests card, from the quest log Pyreal keeps for the Journal.
fn quest_card(state: &GameState) -> Card {
    let card = Card {
        title: "Quests",
        mark: "menu.journal",
        buttons: vec![("Open Journal", Press::Own(JOURNAL))],
        ..Card::default()
    };
    if !state.journal.quests_known {
        return Card {
            note: Some("Not read yet".into()),
            ..card
        };
    }
    let timed = || state.journal.quests.iter().filter(|q| q.min_delta > 0);
    let left = |q: &QuestTimerView| q.ready_at.map(|at| at - state.clock);
    let ready = timed().filter(|q| left(q).is_some_and(|l| l <= 0.0));
    let next = timed()
        .filter_map(|q| left(q).filter(|l| *l > 0.0).map(|l| (l, q)))
        .min_by(|a, b| a.0.total_cmp(&b.0));
    #[allow(clippy::cast_possible_truncation)] // LINT-OK: a timer's seconds.
    let next = next.map(|(l, q)| (q.title.clone(), bosses_page::span(l as i64)));
    Card {
        big: Some(format!("{} ready", ready.count())),
        note: next.as_ref().map(|_| "The next to be ready".into()),
        rows: next.into_iter().collect(),
        ..card
    }
}

/// Puts `read` in place of what was read before; `false` where there is none.
fn take<T>(into: &mut Option<(T, f64)>, read: Option<T>, at: f64) -> bool {
    let some = read.is_some();
    if let Some(read) = read {
        *into = Some((read, at));
    }
    some
}

/// The place `text` begins with, `66.0N, 13.0E`.
fn place(text: &str) -> Option<(f64, f64)> {
    pyreal_client_model::cmd::waypoint::read_place(text).map(|(to, _)| to)
}

/// `text` with a capital first.
fn sentence(text: &str) -> String {
    let mut c = text.chars();
    c.next()
        .map_or_else(String::new, |f| f.to_uppercase().chain(c).collect())
}

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a valid pattern")
}

/// A count as the server writes it, `1,250,000`; `0` when it is none.
fn count(text: &str) -> u64 {
    text.replace(',', "").parse().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_takes_its_own_answer_and_leaves_the_rest_of_the_chat() {
        let other = "You hit Drudge Slinker for 12 points of damage!";
        let answers: [(&ServerAsk, &[&str], bool); 8] = [
            (
                &BOSSES,
                &["World bosses are not on a schedule right now."],
                false,
            ),
            (&EVENTS, &["No live events are scheduled."], true),
            (
                &FESTIVAL,
                &[
                    "Frostfell is running (through 01-01).",
                    "  Snow falls on the towns.",
                ],
                false,
            ),
            (
                &GROUPS,
                &[
                    "--- Looking for group: 1 ---",
                    "Borin (level 80, 2 min ago): Tusker tunnels",
                ],
                true,
            ),
            (
                &LOCKED,
                &["--- 2 locked ---", "Pyreal Mote", "Atlan Sword"],
                true,
            ),
            (
                &PK_BOARD,
                &["The player-killer board is not open on this world."],
                true,
            ),
            (
                &LADDER,
                &[
                    "--- Season 1: the renown ladder ---",
                    "No player killer has earned renown yet this season.",
                    "You have no renown this season yet.",
                ],
                true,
            ),
            (
                &BOUNTIES,
                &["No bounties stand. @bounty post <name> <pyreals> to post one."],
                false,
            ),
        ];
        for (ask, lines, ends) in answers {
            let (mut taken, mut whole) = (Vec::new(), false);
            for line in std::iter::once(&other).chain(lines) {
                if let Some(end) = (ask.answers)(line, 0, &taken) {
                    taken.push((*line).to_owned());
                    whole = end;
                }
            }
            assert_eq!((taken.len(), whole), (lines.len(), ends), "{}", ask.key);
            assert_ne!(taken[0], other);
        }
    }

    #[test]
    fn a_link_is_asked_for_once_and_goes_to_the_chat_bar() {
        let (mut h, mut asks) = (Hollowtide::default(), Asks::default());
        let item = Item {
            id: ObjectId(0x8000_0001),
            ..Item::default()
        };
        assert_eq!(h.item_act(LINK, &item, 5.0, &mut asks), None);
        assert!(asks.reading((&ITEM_LINK, 0)) && h.paste().is_none());
        let lines = ["ITEMLINK 1234567 Atlan Sword".to_owned()];
        let heard = |now| Heard {
            ask: &ITEM_LINK,
            which: 0,
            lines: &lines,
            now,
        };
        assert!(h.answered(heard(6.0)));
        let link = Some("[Atlan Sword #1234567]".to_owned());
        assert_eq!(h.paste(), link);
        assert_eq!(h.paste(), None);
        assert_eq!(h.item_act(LINK, &item, 20.0, &mut asks), None);
        assert_eq!(h.paste(), link, "the same link again, with nothing sent");
        assert!(!h.answered(heard(21.0)), "nothing was asked for");
        let lock = h.item_act(LOCK, &item, 22.0, &mut asks);
        assert_eq!(lock.as_deref(), Some("/lockitem 0x80000001"));
        let unlock = h.item_act(UNLOCK, &item, 23.0, &mut asks);
        assert_eq!(unlock.as_deref(), Some("/unlockitem 0x80000001"));
    }

    #[test]
    fn a_link_in_a_chat_line_is_marked_by_its_characters() {
        let says = "Bo\u{e9} says, \"look [Atlan Sword #1234567]\"";
        let links = Hollowtide::default().chat_links(says);
        assert_eq!(links.len(), 1);
        let (s, e, line) = &links[0];
        let marked: String = says.chars().skip(*s).take(e - s).collect();
        assert_eq!(marked, "[Atlan Sword #1234567]");
        assert_eq!(line, "/itemlink show 1234567");
        assert!(Hollowtide::default()
            .chat_links("a [plain] line")
            .is_empty());
    }

    #[test]
    fn the_window_stays_well_under_the_server_s_chat_limit() {
        assert!(ABOUT.gap >= 4.0, "three asks in ten seconds");
        // An item's link goes by click, one line for each item.
        for ask in ABOUT.asks.iter().filter(|a| **a != &ITEM_LINK) {
            assert!(ask.rest >= 30.0, "{}", ask.key);
        }
    }
}
