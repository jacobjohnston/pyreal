//! Player killing: which of its boards are open (`@pkboard`), the season's renown ladder
//! (`@pkladder`), the bounties (`@bounty`) and the Shadow Shrines (`@shrines`). The server can
//! switch each off by itself, and says so in one line.

use std::sync::LazyLock;

use regex::Regex;

use super::{count, re};

/// Which boards the server has open, as `@pkboard` names them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Open {
    pub ladder: bool,
    pub bounties: bool,
    pub shrines: bool,
    /// PK Night, which has no page.
    pub night: bool,
}

const BOARD_OFF: &str = "The player-killer board is not open on this world.";

/// Whether `text` is a line of `@pkboard`'s answer, and whether the answer ends there.
#[must_use]
pub fn board_line(text: &str) -> Option<bool> {
    if text == BOARD_OFF {
        return Some(true);
    }
    let open = open_line(text)?;
    Some(open.night)
}

fn open_line(text: &str) -> Option<Open> {
    let mut open = Open::default();
    match text {
        "@pkladder shows the renown ladder." => open.ladder = true,
        "@bounty lists the bounties." => open.bounties = true,
        "@shrines shows who holds the Shadow Shrines." => open.shrines = true,
        t if t.starts_with("@pknight shows PK Night") => open.night = true,
        _ => return None,
    }
    Some(open)
}

/// `@pkboard`'s answer, `None` when no line is one of it.
#[must_use]
pub fn read_open(lines: &[String]) -> Option<Open> {
    let mut read = None;
    for line in lines {
        if line == BOARD_OFF {
            read.get_or_insert(Open::default());
        } else if let Some(one) = open_line(line) {
            let all: &mut Open = read.get_or_insert(Open::default());
            all.ladder |= one.ladder;
            all.bounties |= one.bounties;
            all.shrines |= one.shrines;
            all.night |= one.night;
        }
    }
    read
}

/// A reading of a board the server can switch off.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Board<T> {
    /// Switched off on the server.
    Off,
    Open(T),
}

/// A row of the renown ladder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rank {
    pub rank: u32,
    pub name: String,
    pub renown: i64,
    pub kills: u64,
    pub streak: u64,
    /// The server marks a long streak `(Wanted)`.
    pub wanted: bool,
}

/// Where the player stands this season.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Standing {
    /// `None` while unranked.
    pub rank: Option<u32>,
    pub renown: i64,
    pub kills: u64,
    pub deaths: u64,
    pub streak: u64,
    pub best: u64,
    pub infamy: u64,
}

/// The renown ladder: the season's best ten and the player.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Ladder {
    pub season: String,
    pub rows: Vec<Rank>,
    /// `None` with no renown this season.
    pub you: Option<Standing>,
}

const LADDER_OFF: &str = "The renown ladder is not open on this world.";
const LADDER_EMPTY: &str = "No player killer has earned renown yet this season.";
const NO_RENOWN: &str = "You have no renown this season yet.";

static LADDER: LazyLock<Regex> = LazyLock::new(|| re(r"^--- (.+): the renown ladder ---$"));
static RANK: LazyLock<Regex> = LazyLock::new(|| {
    re(r"^(\d+)\. ([^:]+): (-?[\d,]+) renown, ([\d,]+) kills?, streak ([\d,]+)( \(Wanted\))?$")
});
static YOU: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^You: (?:rank (\d+), )?(-?[\d,]+) renown, ([\d,]+) kills?, ([\d,]+) deaths?, streak ([\d,]+) \(best ([\d,]+)\)(?:, infamy ([\d,]+))?\.$",
    )
});

fn renown(text: &str) -> i64 {
    text.replace(',', "").parse().unwrap_or(0)
}

/// Whether `text` is a line of `@pkladder`'s answer, and whether the answer ends there.
#[must_use]
pub fn ladder_line(text: &str) -> Option<bool> {
    if text == LADDER_OFF || text == NO_RENOWN || YOU.is_match(text) {
        return Some(true);
    }
    (text == LADDER_EMPTY || LADDER.is_match(text) || RANK.is_match(text)).then_some(false)
}

/// `@pkladder`'s answer, `None` when `lines` don't hold it.
#[must_use]
pub fn read_ladder(lines: &[String]) -> Option<Board<Ladder>> {
    if lines.iter().any(|l| l == LADDER_OFF) {
        return Some(Board::Off);
    }
    let season = lines.iter().find_map(|l| LADDER.captures(l))?[1].to_owned();
    let rows = lines.iter().filter_map(|l| RANK.captures(l)).map(|c| Rank {
        rank: c[1].parse().unwrap_or(0),
        name: c[2].to_owned(),
        renown: renown(&c[3]),
        kills: count(&c[4]),
        streak: count(&c[5]),
        wanted: c.get(6).is_some(),
    });
    let you = lines
        .iter()
        .find_map(|l| YOU.captures(l))
        .map(|c| Standing {
            rank: c.get(1).and_then(|m| m.as_str().parse().ok()),
            renown: renown(&c[2]),
            kills: count(&c[3]),
            deaths: count(&c[4]),
            streak: count(&c[5]),
            best: count(&c[6]),
            infamy: c.get(7).map_or(0, |m| count(m.as_str())),
        });
    Some(Board::Open(Ladder {
        season,
        rows: rows.collect(),
        you,
    }))
}

/// The bounty on one player killer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bounty {
    pub name: String,
    pub level: u32,
    pub pyreals: u64,
    pub posters: u32,
}

/// The bounty board: the first twenty bounties and what the player is owed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Bounties {
    pub rows: Vec<Bounty>,
    /// Pyreals waiting to be collected.
    pub owed: u64,
}

const BOUNTY_OFF: &str = "The bounty board is not open on this world.";
const NO_BOUNTIES: &str = "No bounties stand.";
const BOUNTY_HEADER: &str = "--- Bounties ---";

static BOUNTY: LazyLock<Regex> =
    LazyLock::new(|| re(r"^([^(]+) \(level (\d+)\): ([\d,]+) pyreals? from (\d+) posters?$"));
static OWED: LazyLock<Regex> =
    LazyLock::new(|| re(r"^You are owed ([\d,]+) pyreals?\. @bounty collect to take it\.$"));

/// Whether `text` is a line of `@bounty`'s answer, and whether the answer ends there.
#[must_use]
pub fn bounty_line(text: &str) -> Option<bool> {
    if text == BOUNTY_OFF || OWED.is_match(text) {
        return Some(true);
    }
    (text == BOUNTY_HEADER || text.starts_with(NO_BOUNTIES) || BOUNTY.is_match(text))
        .then_some(false)
}

/// `@bounty`'s answer, `None` when `lines` don't hold it.
#[must_use]
pub fn read_bounties(lines: &[String]) -> Option<Board<Bounties>> {
    if lines.iter().any(|l| l == BOUNTY_OFF) {
        return Some(Board::Off);
    }
    lines
        .iter()
        .any(|l| l == BOUNTY_HEADER || l.starts_with(NO_BOUNTIES))
        .then_some(())?;
    let rows = lines
        .iter()
        .filter_map(|l| BOUNTY.captures(l))
        .map(|c| Bounty {
            name: c[1].to_owned(),
            level: c[2].parse().unwrap_or(0),
            pyreals: count(&c[3]),
            posters: c[4].parse().unwrap_or(0),
        });
    Some(Board::Open(Bounties {
        rows: rows.collect(),
        owed: lines
            .iter()
            .find_map(|l| OWED.captures(l))
            .map_or(0, |c| count(&c[1])),
    }))
}

/// What the server says to a bounty posted, withdrawn or collected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BountySaid {
    /// Posted: the pyreals taken, and the target.
    Posted { name: String, pyreals: u64 },
    /// Withdrawn: the pyreals that come back, and the target.
    Withdrawn { name: String, pyreals: u64 },
    /// Pyreals put in the pack.
    Received(u64),
    /// Pyreals that found no room and are still owed.
    NoRoom(u64),
    /// Nothing changed, in the server's own words.
    Refused(String),
}

static POSTED: LazyLock<Regex> =
    LazyLock::new(|| re(r"^You put ([\d,]+) pyreals? on (.+)'s head\. The shard keeps "));
static WITHDRAWN: LazyLock<Regex> = LazyLock::new(|| {
    re(r"^You withdraw your bounty on (.+)\. Half comes back to you: ([\d,]+) pyreals?\.$")
});
static RECEIVED: LazyLock<Regex> =
    LazyLock::new(|| re(r"^You receive ([\d,]+) pyreals? from the bounty board\.$"));
static NO_ROOM: LazyLock<Regex> = LazyLock::new(|| {
    re(r"^([\d,]+) pyreals? did not fit in your pack\. Make room, then @bounty collect\.$")
});
static REFUSED: LazyLock<Regex> = LazyLock::new(|| {
    re(r"(?x)^(?:
        There\ is\ no\ one\ called\ .+\.
        |You\ cannot\ post\ a\ bounty\ on\ .+\.
        |A\ bounty\ on\ .+\ was\ paid\ recently\..+
        |.+\ is\ not\ a\ player\ killer\.\ Bounties\ are\ only\ for\ player\ killers\.
        |.+\ is\ level\ \d+\.\ Bounties\ start\ at\ level\ \d+\.
        |.+\ is\ of\ your\ own\ allegiance\.
        |The\ smallest\ bounty\ is\ .+\.
        |The\ bounty\ on\ .+\ is\ already\ .+;\ the\ most\ one\ head\ can\ carry\ is\ .+\.
        |.+\ Nothing\ was\ posted\.
        |You\ do\ not\ carry\ .+\ Bounties\ are\ posted\ in\ pyreals\ from\ your\ pack\.
        |You\ have\ no\ bounty\ on\ .+\.
        |You\ are\ owed\ nothing\.
        |That\ did\ not\ work\.\ It\ has\ been\ logged\ for\ staff\.
        |Usage:\ @bounty\ .+
        )$")
});

/// The reply to `@bounty post`, `cancel` or `collect`.
#[must_use]
pub fn bounty_said(text: &str) -> Option<BountySaid> {
    if let Some(c) = POSTED.captures(text) {
        return Some(BountySaid::Posted {
            name: c[2].to_owned(),
            pyreals: count(&c[1]),
        });
    }
    if let Some(c) = WITHDRAWN.captures(text) {
        return Some(BountySaid::Withdrawn {
            name: c[1].to_owned(),
            pyreals: count(&c[2]),
        });
    }
    if let Some(c) = RECEIVED.captures(text) {
        return Some(BountySaid::Received(count(&c[1])));
    }
    if let Some(c) = NO_ROOM.captures(text) {
        return Some(BountySaid::NoRoom(count(&c[1])));
    }
    (text == BOUNTY_OFF || REFUSED.is_match(text)).then(|| BountySaid::Refused(text.to_owned()))
}

/// One Shadow Shrine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shrine {
    pub name: String,
    /// `Zombie Castle, 45.2S 39.1E`.
    pub place: String,
    /// Who holds it, and for about how many more hours.
    pub held: Option<(String, u32)>,
    /// Who is attuning it, and whether others contest it.
    pub attuning: Option<(String, bool)>,
}

/// The Shadow Shrines.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Shrines {
    pub shrines: Vec<Shrine>,
    /// What the shrines the player's allegiance holds give: how many, and the percentage of
    /// experience from creatures, `7.5`.
    pub yours: Option<(u32, String)>,
    /// The hour in UTC they wake, while they sleep.
    pub asleep_until: Option<u8>,
}

const SHRINES_OFF: &str = "The Shadow Shrines are silent on this world.";
const SHRINES_HEADER: &str = "--- The Shadow Shrines ---";

static SHRINE: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^([^(]+) \(([^)]+)\): (?:unclaimed|held by (.+) for (\d+) more hours)(?:; (.+) is attuning it( \(contested\))?)?$",
    )
});
static YOURS: LazyLock<Regex> = LazyLock::new(|| {
    re(r"^Your allegiance holds (\d+): ([\d.,]+)% more experience from creatures\.$")
});
static ASLEEP: LazyLock<Regex> = LazyLock::new(|| re(r"^The shrines sleep until (\d\d):00 UTC\.$"));

/// Whether `text` is a line of `@shrines`'s answer, and whether the answer ends there.
#[must_use]
pub fn shrine_line(text: &str) -> Option<bool> {
    if text == SHRINES_OFF || ASLEEP.is_match(text) {
        return Some(true);
    }
    (text == SHRINES_HEADER || SHRINE.is_match(text) || YOURS.is_match(text)).then_some(false)
}

/// `@shrines`'s answer, `None` when `lines` don't hold it.
#[must_use]
pub fn read_shrines(lines: &[String]) -> Option<Board<Shrines>> {
    if lines.iter().any(|l| l == SHRINES_OFF) {
        return Some(Board::Off);
    }
    lines.iter().any(|l| l == SHRINES_HEADER).then_some(())?;
    let mut read = Shrines::default();
    for line in lines {
        if let Some(c) = SHRINE.captures(line) {
            let part = |i| c.get(i).map(|m| m.as_str());
            read.shrines.push(Shrine {
                name: c[1].to_owned(),
                place: c[2].to_owned(),
                held: part(3).map(|by| {
                    let hours = part(4).and_then(|h| h.parse().ok()).unwrap_or(0);
                    (by.to_owned(), hours)
                }),
                attuning: part(5).map(|by| (by.to_owned(), part(6).is_some())),
            });
        } else if let Some(c) = YOURS.captures(line) {
            read.yours = Some((c[1].parse().unwrap_or(0), c[2].to_owned()));
        } else if let Some(c) = ASLEEP.captures(line) {
            read.asleep_until = c[1].parse().ok();
        }
    }
    Some(Board::Open(read))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &[&str]) -> Vec<String> {
        text.iter().map(|l| (*l).to_owned()).collect()
    }

    fn open<T>(board: Option<Board<T>>) -> T {
        match board {
            Some(Board::Open(t)) => t,
            Some(Board::Off) => panic!("switched off"),
            None => panic!("no answer"),
        }
    }

    #[test]
    fn pkboard_names_only_the_boards_that_are_open() {
        let read = read_open(&lines(&[
            "@pkladder shows the renown ladder.",
            "@shrines shows who holds the Shadow Shrines.",
        ]));
        let want = Open {
            ladder: true,
            shrines: true,
            ..Open::default()
        };
        assert_eq!(read, Some(want));
        assert_eq!(read_open(&lines(&[BOARD_OFF])), Some(Open::default()));
        assert_eq!(read_open(&lines(&["@pkladder"])), None);
        assert_eq!(board_line("@bounty lists the bounties."), Some(false));
        let night = "@pknight shows PK Night: the next spot, or the standings now.";
        assert_eq!(board_line(night), Some(true));
    }

    #[test]
    fn the_ladder_reads_its_rows_and_your_standing() {
        let reply = lines(&[
            "--- Season 1: the renown ladder ---",
            "1. Borin the Bold: 1420 renown, 1,031 kills, streak 6 (Wanted)",
            "2. Mira: 90 renown, 1 kill, streak 0",
            "You: rank 12, 40 renown, 3 kills, 1 death, streak 1 (best 2), infamy 4.",
        ]);
        let ends: Vec<_> = reply.iter().map(|l| ladder_line(l)).collect();
        assert_eq!(ends, [Some(false), Some(false), Some(false), Some(true)]);
        let read = open(read_ladder(&reply));
        assert_eq!(read.season, "Season 1");
        assert_eq!(
            read.rows[0],
            Rank {
                rank: 1,
                name: "Borin the Bold".to_owned(),
                renown: 1420,
                kills: 1031,
                streak: 6,
                wanted: true,
            }
        );
        assert_eq!((read.rows[1].kills, read.rows[1].wanted), (1, false));
        let you = read.you.expect("a standing");
        assert_eq!(you.rank, Some(12));
        assert_eq!(
            (you.renown, you.kills, you.deaths, you.streak, you.best, you.infamy),
            (40, 3, 1, 1, 2, 4)
        );
    }

    #[test]
    fn the_ladder_reads_an_unranked_player_a_new_season_and_its_off_answer() {
        let read = open(read_ladder(&lines(&[
            "--- Season 2: the renown ladder ---",
            "You: 0 renown, 0 kills, 2 deaths, streak 0 (best 0).",
        ])));
        let you = read.you.expect("a standing");
        assert_eq!((you.rank, you.deaths, you.infamy), (None, 2, 0));
        let read = open(read_ladder(&lines(&[
            "--- Season 2: the renown ladder ---",
            LADDER_EMPTY,
            NO_RENOWN,
        ])));
        assert!(read.rows.is_empty() && read.you.is_none());
        assert_eq!(read_ladder(&lines(&[LADDER_OFF])), Some(Board::Off));
        assert_eq!(read_ladder(&lines(&["1. Mira: 90"])), None);
        assert_eq!(ladder_line("1. Mira: 90"), None);
    }

    #[test]
    fn the_bounties_read_with_what_is_owed() {
        let reply = lines(&[
            "--- Bounties ---",
            "Borin the Bold (level 126): 1,250,000 pyreals from 3 posters",
            "Mira (level 60): 9,000 pyreals from 1 poster",
            "You are owed 4,500 pyreals. @bounty collect to take it.",
        ]);
        assert!(reply.iter().all(|l| bounty_line(l).is_some()));
        let read = open(read_bounties(&reply));
        assert_eq!(
            read.rows[0],
            Bounty {
                name: "Borin the Bold".to_owned(),
                level: 126,
                pyreals: 1_250_000,
                posters: 3,
            }
        );
        assert_eq!((read.rows.len(), read.owed), (2, 4500));
        let none = "No bounties stand. @bounty post <name> <pyreals> to post one.";
        let read = open(read_bounties(&lines(&[none])));
        assert_eq!(read, Bounties::default());
        assert_eq!(read_bounties(&lines(&[BOUNTY_OFF])), Some(Board::Off));
        assert_eq!(read_bounties(&lines(&["Mira (level 60): hello"])), None);
    }

    #[test]
    fn a_bounty_s_replies_say_what_was_taken_or_why_not() {
        let mira = || "Mira".to_owned();
        for (text, want) in [
            (
                "You put 10,000 pyreals on Mira's head. The shard keeps 1,000 pyreals; 9,000 pyreals goes to whoever kills them honourably. It stands 7 days.",
                Some(BountySaid::Posted { name: mira(), pyreals: 10_000 }),
            ),
            (
                "You withdraw your bounty on Mira. Half comes back to you: 4,500 pyreals.",
                Some(BountySaid::Withdrawn { name: mira(), pyreals: 4500 }),
            ),
            (
                "You receive 4,500 pyreals from the bounty board.",
                Some(BountySaid::Received(4500)),
            ),
            (
                "1 pyreal did not fit in your pack. Make room, then @bounty collect.",
                Some(BountySaid::NoRoom(1)),
            ),
            ("Mira waves.", None),
            ("A bounty stands on your head: 9,000 pyreals.", None),
        ] {
            assert_eq!(bounty_said(text), want, "{text}");
        }
        for refused in [
            "There is no one called Nobody.",
            "You cannot post a bounty on yourself.",
            "A bounty on Mira was paid recently. No new bounty can be posted on them for 5 more hours.",
            "Mira is not a player killer. Bounties are only for player killers.",
            "Mira is level 12. Bounties start at level 50.",
            "Mira is of your own allegiance.",
            "The smallest bounty is 10,000 pyreals.",
            "The bounty on Mira is already 1,999,000 pyreals; the most one head can carry is 2,000,000 pyreals.",
            "Finish or cancel your trade first. Nothing was posted.",
            "You do not carry 10,000 pyreals. Bounties are posted in pyreals from your pack.",
            "You have no bounty on Mira.",
            "You are owed nothing.",
            BOUNTY_OFF,
        ] {
            let want = Some(BountySaid::Refused(refused.to_owned()));
            assert_eq!(bounty_said(refused), want, "{refused}");
        }
    }

    #[test]
    fn the_shrines_read_held_attuned_contested_and_asleep() {
        let read = open(read_shrines(&lines(&[
            "--- The Shadow Shrines ---",
            "Shadow Shrine of the Empyrean Ruin (the Empyrean ruin, 81.4N 32.9W): unclaimed",
            "Shadow Shrine of Zombie Castle (Zombie Castle, 45.2S 39.1E): held by Borin's allegiance for 11 more hours; Mira is attuning it (contested)",
            "Shadow Shrine of the Tumerok Fort (the Tumerok fort, 50.7S 81.8W): unclaimed; Borin is attuning it",
            "Your allegiance holds 1: 7.5% more experience from creatures.",
            "The shrines sleep until 18:00 UTC.",
        ])));
        let [ruin, castle, fort] = read.shrines.as_slice() else {
            panic!("three shrines: {read:?}");
        };
        assert_eq!((&ruin.held, &ruin.attuning), (&None, &None));
        assert_eq!(castle.place, "Zombie Castle, 45.2S 39.1E");
        assert_eq!(castle.held, Some(("Borin's allegiance".to_owned(), 11)));
        assert_eq!(castle.attuning, Some(("Mira".to_owned(), true)));
        assert_eq!(fort.attuning, Some(("Borin".to_owned(), false)));
        assert_eq!(read.yours, Some((1, "7.5".to_owned())));
        assert_eq!(read.asleep_until, Some(18));
        assert_eq!(read_shrines(&lines(&[SHRINES_OFF])), Some(Board::Off));
        assert_eq!(read_shrines(&lines(&["The shrine sleeps."])), None);
        assert_eq!(shrine_line("Mira (level 60): hello"), None);
    }
}
