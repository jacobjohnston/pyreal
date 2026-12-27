//! DreamWeave's leaderboards, read from the replies to its `/top` command. Each board comes as one
//! message of lines: `=== <Title> Leaderboard (Top 20) ===` then `N. Name - value`, and below the
//! cut `...` then your own row marked `(you)` (`(your account)` on the bank board); the speed
//! trial's winners as `N. Season - Dungeon - Name - time`; the arena ladders as
//! `[Arena] Top 10 - <mode>:` then `N. Name (template) rating (W-L)`. A board that has nothing, or
//! that the server refuses, answers in one line.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use regex::Regex;

/// How a board's rows are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Standard,
    SpeedWinners,
    Arena,
}

/// One of DreamWeave's boards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Board {
    pub key: &'static str,
    pub label: &'static str,
    pub command: &'static str,
    pub kind: Kind,
    /// How the server titles it; empty for the speed trial, titled by its season.
    pub title: &'static str,
    pub help: &'static str,
}

const fn board(
    key: &'static str,
    label: &'static str,
    command: &'static str,
    kind: Kind,
    title: &'static str,
    help: &'static str,
) -> Board {
    Board {
        key,
        label,
        command,
        kind,
        title,
        help,
    }
}

/// Every board, in the order the window lists them.
pub const BOARDS: [Board; 20] = [
    board(
        "level",
        "Level",
        "/top level",
        Kind::Standard,
        "Level",
        "The highest character levels.",
    ),
    board(
        "bank",
        "Bank",
        "/top bank",
        Kind::Standard,
        "Banked Pyreals",
        "The most pyreals banked, one entry for each account.",
    ),
    board(
        "cap",
        "Class ability points",
        "/top cap",
        Kind::Standard,
        "Class Ability Points",
        "The most class ability points earned.",
    ),
    board(
        "stamp",
        "Quest stamps",
        "/top stamp",
        Kind::Standard,
        "Quest Stamps",
        "The most quest stamps earned by one character.",
    ),
    board(
        "thread",
        "Thread-Guide",
        "/top thread",
        Kind::Standard,
        "Thread-Guide",
        "The highest Thread-Guide rung won, then the most Thread clears.",
    ),
    board(
        "knot",
        "Knot clears",
        "/top knot",
        Kind::Standard,
        "Knot Clears",
        "The best Knot clear: the highest Knot level, then the fastest time.",
    ),
    board(
        "title",
        "Titles",
        "/top title",
        Kind::Standard,
        "Titles",
        "The most character titles earned.",
    ),
    board(
        "deaths",
        "Deaths",
        "/top deaths",
        Kind::Standard,
        "Deaths",
        "The most deaths.",
    ),
    board(
        "dps",
        "DPS",
        "/top dps",
        Kind::Standard,
        "DPS Challenge",
        "The attack arena: the most damage dealt in its trial.",
    ),
    board(
        "defense",
        "Defense",
        "/top defense",
        Kind::Standard,
        "Defense Challenge",
        "The defense arena: the longest time standing against the Squall.",
    ),
    board(
        "wave",
        "Wave",
        "/top wave",
        Kind::Standard,
        "Wave Challenge",
        "The wave gauntlet: the highest wave reached.",
    ),
    board(
        "speed",
        "Speed trial",
        "/top speed",
        Kind::Standard,
        "",
        "The speed trial: the fastest runs of this season's dungeon.",
    ),
    board(
        "winners",
        "Speed trial winners",
        "/top speed winners",
        Kind::SpeedWinners,
        "Speed Trial Winners",
        "The speed trial's winner of each recent season.",
    ),
    board(
        "1v1",
        "Arena 1v1",
        "/top 1v1",
        Kind::Arena,
        "1v1",
        "The arena's 1v1 ladder, by rating.",
    ),
    board(
        "2v2",
        "Arena 2v2",
        "/top 2v2",
        Kind::Arena,
        "2v2",
        "The arena's 2v2 ladder, by rating.",
    ),
    board(
        "tugak",
        "Tugak Brawl",
        "/top tugak",
        Kind::Arena,
        "Tugak Brawl",
        "The free-for-all ladder, by rating.",
    ),
    board(
        "bg",
        "Battleground",
        "/top bg",
        Kind::Arena,
        "Battleground",
        "The battleground ladder, by rating.",
    ),
    board(
        "mule",
        "Mule level",
        "/top mule",
        Kind::Standard,
        "Top Mule Level",
        "The highest mule levels.",
    ),
    board(
        "mulepvp",
        "Mule duels",
        "/top mulepvp",
        Kind::Standard,
        "Mule Duel Kills",
        "The mules that do best in duels with other households' mules.",
    ),
    // Its title is not known: the header that answers its own command is taken.
    board(
        "gauntlet",
        "Allegiance Gauntlet",
        "/top gauntlet",
        Kind::Standard,
        "",
        "The best run of each allegiance's Avatar in the Allegiance Gauntlet.",
    ),
];

/// A board by its key.
#[must_use]
pub fn by_key(key: &str) -> Option<usize> {
    BOARDS.iter().position(|b| b.key == key)
}

fn re(p: &str) -> Regex {
    Regex::new(p).expect("a valid pattern")
}

static HEADER: LazyLock<Regex> = LazyLock::new(|| re(r"^=== (.+) Leaderboard \(Top \d+\) ===$"));
static WINNERS: LazyLock<Regex> =
    LazyLock::new(|| re(r"^=== Speed Trial Winners \(Last \d+ Seasons\) ===$"));
static ARENA: LazyLock<Regex> = LazyLock::new(|| re(r"^\[Arena\] Top \d+ - (.+):$"));
static ARENA_EMPTY: LazyLock<Regex> =
    LazyLock::new(|| re(r"^\[Arena\] No one is ranked in (.+) yet\.$"));
static ROW: LazyLock<Regex> =
    LazyLock::new(|| re(r"^(\d+)\. (.+?)(?: \((you|your account)\))? - (.+)$"));
static ARENA_ROW: LazyLock<Regex> =
    LazyLock::new(|| re(r"^(\d+)\. (.+?)(?: \(([^()]+)\))? (-?\d+) \((\d+)-(\d+)\)$"));
static REFUSAL: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^(?:Bank balances are unavailable right now|Class abilities are not currently enabled|Quest stamps are not currently enabled|Threads are not currently enabled|No speed trial season has been run yet|\[Arena\] Arena ratings are unavailable|Usage: /top <1v1\|2v2\|tugak\|bg>)",
    )
});

/// The board `/top ...` typed asks for (`Some("")` for the bare list), else `None`.
#[must_use]
pub fn key_of_command(text: &str) -> Option<&'static str> {
    let lower = text.trim().to_lowercase();
    let w: Vec<&str> = lower.split_whitespace().collect();
    if w.first() != Some(&"/top") {
        return None;
    }
    let Some(second) = w.get(1) else {
        return Some("");
    };
    let key = match *second {
        "speed" if w.get(2) == Some(&"winners") => "winners",
        "stamps" => "stamp",
        "threads" => "thread",
        "titles" => "title",
        "knots" => "knot",
        "ffa" | "brawl" => "tugak",
        "battleground" => "bg",
        k => k,
    };
    by_key(key).map(|i| BOARDS[i].key)
}

/// A row of a board. Arena: `value` is the rating and `detail` "template, W-L". Speed winners:
/// `detail` is the season and dungeon.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Row {
    pub rank: u32,
    pub name: String,
    pub value: String,
    pub detail: String,
    /// The server marked it `(you)` or `(your account)`.
    pub marked: bool,
    /// `(your account)`: the bank board's row for this account, perhaps another character's name.
    pub account: bool,
}

/// A board as last read.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Reading {
    /// The server's title (the season's name on the speed board).
    pub title: String,
    pub rows: Vec<Row>,
    /// Your row below the cut.
    pub below: Option<Row>,
    /// What the server added: an empty board, the season ended, a refusal.
    pub note: String,
}

/// The boards read this login.
#[derive(Debug, Clone, Default)]
pub struct Boards {
    pub read: BTreeMap<&'static str, (Reading, f64)>,
    /// The boards as an earlier login last read them, shown until this login reads them.
    pub saved: BTreeMap<&'static str, Reading>,
    /// The board last asked for (by the window or typed), and when: a reply with no board's name
    /// in it (a refusal, the speed trial's season) is that board's.
    expect: Option<(&'static str, f64)>,
}

/// How long an asked-for board waits for its reply, in seconds.
pub const REPLY_SECONDS: f64 = 6.0;

impl Boards {
    /// `/top ...` was sent, by the window or typed.
    pub fn expect(&mut self, text: &str, now: f64) {
        if let Some(k) = key_of_command(text).filter(|k| !k.is_empty()) {
            self.expect = Some((k, now));
        }
    }

    fn expected(&self, now: f64) -> Option<&'static str> {
        self.expect
            .filter(|(_, at)| now - at < REPLY_SECONDS)
            .map(|(k, _)| k)
    }

    /// One server message at `now`: the board it answers, read, or `None`.
    pub fn hear(&mut self, text: &str, now: f64) -> Option<&'static str> {
        let (key, reading) = read(text, self.expected(now))?;
        if self.expect.is_some_and(|(k, _)| k == key) {
            self.expect = None;
        }
        self.read.insert(key, (reading, now));
        Some(key)
    }

    /// Board `key` as this login read it, or else as an earlier login did.
    #[must_use]
    pub fn shown(&self, key: &str) -> Option<&Reading> {
        self.read
            .get(key)
            .map(|(r, _)| r)
            .or_else(|| self.saved.get(key))
    }

    /// Where you stand on board `key`, given your character's name: "#5", "#104, below the
    /// list", "Not on it" or "Not read yet".
    #[must_use]
    pub fn standing(&self, key: &str, you: &str) -> String {
        let Some(r) = self.shown(key) else {
            return "Not read yet".to_owned();
        };
        let mine = |row: &Row| yours(row, key, you);
        let account = |row: &Row| if row.account { ", your account" } else { "" };
        if let Some(row) = r.rows.iter().find(|row| mine(row)) {
            return format!("#{}{}", row.rank, account(row));
        }
        match &r.below {
            Some(row) => format!("#{}, below the list{}", row.rank, account(row)),
            None => "Not on it".to_owned(),
        }
    }
}

/// Whether `row` of board `key` is `you`: by name, or on the mule boards by the owner's name
/// (`Borin's Lugian`).
#[must_use]
pub fn yours(row: &Row, key: &str, you: &str) -> bool {
    if row.marked {
        return true;
    }
    if you.is_empty() {
        return false;
    }
    let owned = key.starts_with("mule")
        && row
            .name
            .split_once("'s ")
            .is_some_and(|(owner, _)| owner.eq_ignore_ascii_case(you));
    owned || row.name.eq_ignore_ascii_case(you)
}

/// A reply's board and what it says, when `text` is one; `expected` is the board just asked for.
#[must_use]
pub fn read(text: &str, expected: Option<&'static str>) -> Option<(&'static str, Reading)> {
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    let first = lines.next()?;
    let titled = |title: &str, kind: Kind| {
        BOARDS
            .iter()
            .find(|b| b.kind == kind && !b.title.is_empty() && b.title == title)
            .map(|b| b.key)
    };
    let (key, title) = if WINNERS.is_match(first) {
        ("winners", "Speed Trial Winners".to_owned())
    } else if let Some(c) = HEADER.captures(first) {
        let title = c[1].to_owned();
        // Any other title answers a board whose title isn't known (the speed trial's season) when
        // that board was just asked for.
        let untitled = |k: &&str| BOARDS.iter().any(|b| b.key == *k && b.title.is_empty());
        let key = titled(&title, Kind::Standard).or(expected.filter(untitled))?;
        (key, title)
    } else if let Some(c) = ARENA.captures(first) {
        (titled(&c[1], Kind::Arena)?, c[1].to_owned())
    } else if let Some(c) = ARENA_EMPTY.captures(first) {
        let key = titled(&c[1], Kind::Arena)?;
        let reading = Reading {
            title: c[1].to_owned(),
            note: "No one is ranked yet.".to_owned(),
            ..Reading::default()
        };
        return Some((key, reading));
    } else if REFUSAL.is_match(first) {
        let reading = Reading {
            note: first.to_owned(),
            ..Reading::default()
        };
        return Some((expected?, reading));
    } else {
        return None;
    };
    let kind = BOARDS.iter().find(|b| b.key == key).map(|b| b.kind)?;
    let mut r = Reading {
        title,
        ..Reading::default()
    };
    let mut below_next = false;
    for line in lines {
        if line == "..." {
            below_next = true;
            continue;
        }
        if line.starts_with("No scores have been recorded yet")
            || line.starts_with("You are exempt from the leaderboards")
            || line.starts_with("That season has ended")
        {
            if !r.note.is_empty() {
                r.note.push(' ');
            }
            r.note.push_str(line);
            continue;
        }
        if kind == Kind::Arena {
            if let Some(c) = ARENA_ROW.captures(line) {
                let wl = format!("{}-{}", &c[5], &c[6]);
                r.rows.push(Row {
                    rank: c[1].parse().unwrap_or(0),
                    name: c[2].to_owned(),
                    value: c[4].to_owned(),
                    detail: c
                        .get(3)
                        .map_or(wl.clone(), |t| format!("{}, {wl}", t.as_str())),
                    ..Row::default()
                });
            }
            continue;
        }
        let Some(c) = ROW.captures(line) else {
            continue;
        };
        let rank = c[1].parse().unwrap_or(0);
        if kind == Kind::SpeedWinners {
            r.rows.push(winner(rank, &line[c[1].len() + 2..]));
            continue;
        }
        let row = Row {
            rank,
            name: c[2].to_owned(),
            value: c[4].to_owned(),
            detail: String::new(),
            marked: c.get(3).is_some(),
            account: c.get(3).is_some_and(|m| m.as_str() == "your account"),
        };
        if std::mem::take(&mut below_next) || row.marked {
            r.below = Some(row);
        } else {
            r.rows.push(row);
        }
    }
    Some((key, r))
}

/// `Season - Dungeon - Name - 3:55.55` or `Season - Dungeon - unclaimed`.
fn winner(rank: u32, rest: &str) -> Row {
    let mut row = Row {
        rank,
        ..Row::default()
    };
    if let Some(season) = rest.strip_suffix(" - unclaimed") {
        season.clone_into(&mut row.detail);
        "unclaimed".clone_into(&mut row.name);
        return row;
    }
    let Some(t) = rest.rfind(" - ") else {
        rest.clone_into(&mut row.detail);
        return row;
    };
    let Some(n) = rest[..t].rfind(" - ") else {
        rest.clone_into(&mut row.detail);
        return row;
    };
    rest[..n].clone_into(&mut row.detail);
    rest[n + 3..t].clone_into(&mut row.name);
    rest[t + 3..].clone_into(&mut row.value);
    row
}

#[cfg(test)]
mod tests {
    use super::{key_of_command, read, Boards, BOARDS};

    #[test]
    fn a_standard_board_reads_its_rows_and_your_row_below_the_cut() {
        let text = "=== Level Leaderboard (Top 20) ===\n1. Alpha - 344\n2. Bravo - 300\n...\n104. Me (you) - 120";
        let (key, r) = read(text, None).expect("a board");
        assert_eq!(key, "level");
        assert_eq!(r.rows.len(), 2);
        assert_eq!(
            (
                r.rows[0].rank,
                r.rows[0].name.as_str(),
                r.rows[0].value.as_str()
            ),
            (1, "Alpha", "344")
        );
        let below = r.below.expect("your row");
        assert_eq!((below.rank, below.marked), (104, true));
        let mut b = Boards::default();
        b.hear(text, 0.0);
        assert_eq!(b.standing("level", "me"), "#104, below the list");
        assert_eq!(b.standing("level", ""), "#104, below the list");
        assert_eq!(b.standing("bank", "Me"), "Not read yet");
        b.hear(
            "=== Level Leaderboard (Top 20) ===\n1. Alpha - 344\n2. Me - 300",
            1.0,
        );
        assert_eq!(b.standing("level", "me"), "#2");
        let bank = "=== Banked Pyreals Leaderboard (Top 20) ===\n1. Rich - 9,000\n...\n40. Alt (your account) - 10";
        b.hear(bank, 2.0);
        assert_eq!(
            b.standing("bank", "Me"),
            "#40, below the list, your account"
        );
    }

    #[test]
    fn the_speed_board_takes_its_season_title_only_when_asked_for() {
        let text = "=== Frost Season - Bandit Hideout Leaderboard (Top 20) ===\n1. Quick - 3:55.55\nThat season has ended. A new one starts soon.";
        assert_eq!(read(text, None), None);
        let (key, r) = read(text, Some("speed")).expect("the speed board");
        assert_eq!(key, "speed");
        assert_eq!(r.title, "Frost Season - Bandit Hideout");
        assert!(r.note.starts_with("That season has ended"));
        let winners = "=== Speed Trial Winners (Last 20 Seasons) ===\n1. Frost - Bandit Hideout - Quick - 3:55.55\n2. Thaw - Mines - unclaimed";
        let (key, r) = read(winners, None).expect("winners");
        assert_eq!(key, "winners");
        assert_eq!(
            (
                r.rows[0].detail.as_str(),
                r.rows[0].name.as_str(),
                r.rows[0].value.as_str()
            ),
            ("Frost - Bandit Hideout", "Quick", "3:55.55")
        );
        assert_eq!(
            (r.rows[1].detail.as_str(), r.rows[1].name.as_str()),
            ("Thaw - Mines", "unclaimed")
        );
    }

    #[test]
    fn arena_ladders_empty_boards_and_refusals_read() {
        let text = "[Arena] Top 10 - 1v1:\n1. Duelist (Archer) 1520 (12-3)\n2. Other 1400 (5-5)";
        let (key, r) = read(text, None).expect("an arena ladder");
        assert_eq!(key, "1v1");
        assert_eq!(
            (r.rows[0].value.as_str(), r.rows[0].detail.as_str()),
            ("1520", "Archer, 12-3")
        );
        assert_eq!(r.rows[1].detail, "5-5");
        let (key, r) = read("[Arena] No one is ranked in Tugak Brawl yet.", None).expect("empty");
        assert_eq!((key, r.note.as_str()), ("tugak", "No one is ranked yet."));
        let refusal = "Quest stamps are not currently enabled on this server.";
        assert_eq!(
            read(refusal, None),
            None,
            "a refusal belongs to the board asked for"
        );
        assert_eq!(read(refusal, Some("stamp")).map(|(k, _)| k), Some("stamp"));
        let mut b = Boards::default();
        b.expect("/top stamps", 0.0);
        assert_eq!(b.hear(refusal, 1.0), Some("stamp"));
        b.expect("/top stamps", 0.0);
        assert_eq!(b.hear(refusal, 7.0), None, "too late to be the board's");
    }

    /// The mule boards as DreamWeave sent them on 2026-12-24.
    #[test]
    fn the_mule_boards_are_read_and_find_your_mule_by_its_owner() {
        let mut b = Boards::default();
        let levels = "=== Top Mule Level Leaderboard (Top 20) ===\n1. Tall Lark's Marsh Wasp Swarm - Level 307\n2. +Wren's The Old Shell - Level 300\n3. Rowan's Sir Oak - Level 156";
        assert_eq!(b.hear(levels, 0.0), Some("mule"));
        assert_eq!(b.shown("mule").unwrap().rows[0].value, "Level 307");
        assert_eq!(b.standing("mule", "Rowan"), "#3");
        assert_eq!(b.standing("mule", "Tall"), "Not on it");
        let duels = "=== Mule Duel Kills Leaderboard (Top 20) ===\n1. Tall Lark's Marsh Wasp Swarm - 29\n2. Finch's Clay Golem Pebble - 10";
        assert_eq!(b.hear(duels, 4.0), Some("mulepvp"));
        assert_eq!(b.standing("mulepvp", "Finch"), "#2");
        // Another board's row is the player's by its whole name alone.
        let row = &b.shown("mule").unwrap().rows[2];
        assert!(!super::yours(row, "level", "Rowan"));
    }

    #[test]
    fn typed_commands_name_their_board_and_others_are_not_boards() {
        assert_eq!(key_of_command("/top"), Some(""));
        assert_eq!(key_of_command("/TOP speed winners"), Some("winners"));
        assert_eq!(key_of_command("/top brawl"), Some("tugak"));
        assert_eq!(key_of_command("/top nothing"), None);
        assert_eq!(key_of_command("/topple"), None);
        for b in BOARDS {
            assert_eq!(key_of_command(b.command), Some(b.key));
        }
        for not in [
            "Borin says, \"=== Level Leaderboard (Top 20) ===\"",
            "1. Alpha - 344",
        ] {
            assert_eq!(read(not, Some("level")), None, "{not}");
        }
    }
    #[test]
    fn the_gauntlet_board_takes_the_header_that_answers_its_own_command() {
        let board = "=== Allegiance Gauntlet Leaderboard (Top 20) ===\n1. Avatar of the Vale - Wave 31\n2. Avatar of the Reach - Wave 12";
        // Unasked, a title no board has is nobody's.
        let mut b = Boards::default();
        assert_eq!(b.hear(board, 0.0), None);
        b.expect("/top gauntlet", 1.0);
        assert_eq!(b.hear(board, 2.0), Some("gauntlet"));
        assert_eq!(b.shown("gauntlet").unwrap().rows.len(), 2);
        assert_eq!(key_of_command("/top gauntlet"), Some("gauntlet"));
    }
}
