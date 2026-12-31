//! JawnTide's arena: the queues and matches of `/arena info`, the character's record from
//! `/arena stats`, the ladders of `/arena rank`, and the lines that tell of queues and matches.

use std::sync::LazyLock;

use regex::Regex;

use super::{number, re, span, too_soon, REST};
use crate::ui::panels::servers::boards::{self, Board, Made};
use crate::ui::quiet::ServerAsk;

/// A kind of arena match.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    OneVOne,
    /// 1v1 on the One Ten map alone, with a queue and a ladder of its own.
    OneTen,
    TwoVTwo,
    Ffa,
    Tugak,
    Group,
}

impl Kind {
    pub const ALL: [Self; 6] = [
        Self::OneVOne,
        Self::OneTen,
        Self::TwoVTwo,
        Self::Ffa,
        Self::Tugak,
        Self::Group,
    ];

    /// Its name in the replies' lists and on the page.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::OneVOne => "1v1",
            Self::OneTen => "One Ten (110)",
            Self::TwoVTwo => "2v2",
            Self::Ffa => "FFA",
            Self::Tugak => "Tugak",
            Self::Group => "Group",
        }
    }

    /// Its name in commands.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::OneVOne => "1v1",
            Self::OneTen => "110",
            Self::TwoVTwo => "2v2",
            Self::Ffa => "ffa",
            Self::Tugak => "tugak",
            Self::Group => "group",
        }
    }

    /// The command that joins its queue.
    #[must_use]
    pub fn join(self) -> String {
        format!("/arena join {}", self.word())
    }

    /// Its place in [`Self::ALL`].
    #[must_use]
    pub const fn index(self) -> usize {
        self as usize
    }

    /// The kind a label, a command's word or an announcement's name means.
    #[must_use]
    pub fn read(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "one ten 1v1" => Some(Self::OneTen),
            "free for all" => Some(Self::Ffa),
            "tugak war" => Some(Self::Tugak),
            n => Self::ALL
                .into_iter()
                .find(|k| k.word() == n || k.label().eq_ignore_ascii_case(n)),
        }
    }
}

/// The command that leaves a queue, or stops watching a match.
pub const LEAVE: &str = "/arena cancel";

pub static INFO: ServerAsk = ServerAsk {
    key: "arena-info",
    reads: "Reading the arena's queues",
    commands: &["/arena info"],
    aliases: &[],
    give_up: 8.0,
    rest: REST,
    answers: |text, _, _| (info(text).is_some() || too_soon(text).is_some()).then_some(true),
};

pub static STATS: ServerAsk = ServerAsk {
    key: "arena-stats",
    reads: "Reading your arena record",
    commands: &["/arena stats"],
    aliases: &[],
    give_up: 8.0,
    rest: REST,
    answers: |text, _, _| (record(text).is_some() || too_soon(text).is_some()).then_some(true),
};

pub static RANKS: ServerAsk = ServerAsk {
    key: "arena-rank",
    reads: "Reading an arena ladder",
    commands: &[
        "/arena rank 1v1",
        "/arena rank 110",
        "/arena rank 2v2",
        "/arena rank ffa",
        "/arena rank tugak",
    ],
    aliases: &[],
    give_up: 8.0,
    rest: REST,
    answers: |text, which, so_far| LADDERS.answers(text, which, so_far),
};

/// A queue joined by hand, followed so that One Ten's is known from 1v1's: a command for each of
/// [`Kind::ALL`]. No page sends it quietly.
pub static JOIN: ServerAsk = ServerAsk {
    key: "arena-join",
    reads: "Joining an arena queue",
    commands: &[
        "/arena join 1v1",
        "/arena join 110",
        "/arena join 2v2",
        "/arena join ffa",
        "/arena join tugak",
        "/arena join group",
    ],
    aliases: &[("/arena join", 0), ("/arena join oneten", 1)],
    give_up: 5.0,
    rest: REST,
    answers: |text, _, _| {
        let over = joined(text).is_some() || refused(text) || too_soon(text).is_some();
        over.then_some(true)
    },
};

const fn ladder(name: &'static str, heading: &'static str) -> Board {
    Board {
        name,
        group: "",
        heading,
        columns: &["Rank Points", "Wins", "Losses"],
        lists: "Top 10",
    }
}

/// The ladders, in the order of [`Kind::ALL`]: teams have none.
pub static LADDERS: boards::Rules = boards::Rules {
    boards: &[
        ladder("1v1", "***** Top Ten 1v1 "),
        ladder("110", "***** Top Ten 110 "),
        ladder("2v2", "***** Top Ten 2v2 "),
        ladder("FFA", "***** Top Ten ffa "),
        ladder("Tugak", "***** Top Ten tugak "),
    ],
    ask: &RANKS,
    heading: r"^\*+ Top Ten \S+ Players \*+",
    row: r"^\s*Rank #(?<rank>\d+) - (?<name>.+)\n\s*Rank Points: (?<v1>[\d,]+)\n\s*Total Matches: [\d,]+\n\s*Total Wins: (?<v2>[\d,]+)\n\s*Total Draws: [\d,]+\n\s*Total Losses: (?<v3>[\d,]+)",
    own: "",
    also: "",
    none: "",
    refused: r"^To prevent abuse, you can only issue this player command every ",
    note: "",
    made: Made::new(),
};

/// Those waiting for one kind of match.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Queue {
    pub players: u32,
    /// How long the first of them has waited, in seconds.
    pub longest: u32,
}

/// A team waiting for a group match.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Team {
    pub leader: String,
    pub players: u32,
    pub most_opponents: u32,
    pub waited: u32,
}

/// A match being fought.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Match {
    pub kind: Kind,
    /// What `/arena watch` takes; none until the match has one.
    pub id: Option<u32>,
    pub arena: String,
    /// As the server lists them: `A and B vs. C and D`.
    pub players: String,
    pub left: u32,
}

impl Match {
    /// The command that watches it.
    #[must_use]
    pub fn watch(&self) -> Option<String> {
        self.id.map(|id| format!("/arena watch {id}"))
    }
}

/// The reply to `/arena info`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Info {
    pub queues: [Queue; Kind::ALL.len()],
    pub teams: Vec<Team>,
    /// The server leaves One Ten matches out.
    pub matches: Vec<Match>,
}

static QUEUE: LazyLock<Regex> =
    LazyLock::new(|| re(r"^(.+): (\d+) players queued,? with longest wait at (.+)$"));

/// The queues and matches of an `/arena info` reply.
#[must_use]
pub fn info(text: &str) -> Option<Info> {
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    if !(lines.next()?.starts_with("***") && lines.next()? == "Current Arena Queues") {
        return None;
    }
    let mut out = Info::default();
    let mut kind = None;
    while let Some(line) = lines.next() {
        if let Some(c) = QUEUE.captures(line) {
            if let Some(k) = Kind::read(&c[1]) {
                out.queues[k.index()] = Queue {
                    players: c[2].parse().ok()?,
                    longest: span(&c[3])?,
                };
            }
            continue;
        }
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        match key {
            "Team Leader" => out.teams.push(Team {
                leader: value.to_owned(),
                ..Team::default()
            }),
            "Num Players" | "Max Opponents" | "Time Queued" => {
                if let Some(team) = out.teams.last_mut() {
                    match key {
                        "Num Players" => team.players = value.parse().ok()?,
                        "Max Opponents" => team.most_opponents = value.parse().ok()?,
                        _ => team.waited = span(value)?,
                    }
                }
            }
            "EventID" => out.matches.push(Match {
                kind: kind?,
                id: value.parse().ok(),
                arena: String::new(),
                players: String::new(),
                left: 0,
            }),
            "Arena" | "Players" | "Time Remaining" => {
                if let Some(m) = out.matches.last_mut() {
                    match key {
                        "Arena" => value.clone_into(&mut m.arena),
                        // The names stand on the next line.
                        "Players" => lines.next()?.clone_into(&mut m.players),
                        _ => m.left = span(value).unwrap_or(0),
                    }
                }
            }
            _ => kind = Kind::read(key).or(kind),
        }
    }
    let group = &mut out.queues[Kind::Group.index()];
    group.players = out.teams.iter().map(|t| t.players).sum();
    group.longest = out.teams.iter().map(|t| t.waited).max().unwrap_or(0);
    Some(out)
}

/// A character's results in one kind of match.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Record {
    /// None for a kind with no ladder.
    pub rank: Option<u32>,
    pub points: Option<i64>,
    pub matches: i64,
    pub wins: i64,
    pub draws: i64,
    pub losses: i64,
    pub kills: i64,
    pub deaths: i64,
}

/// The name and results of an `/arena stats` reply, in the order of [`Kind::ALL`].
#[must_use]
pub fn record(text: &str) -> Option<(String, [Record; Kind::ALL.len()])> {
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    let name = lines
        .next()?
        .trim_matches('*')
        .trim()
        .strip_prefix("Arena Stats for ")?
        .to_owned();
    let mut out = [Record::default(); Kind::ALL.len()];
    let mut kind: Option<Kind> = None;
    for line in lines {
        let Some((key, value)) = line.split_once(": ") else {
            // A heading: a kind, or the totals of all of them.
            kind = Kind::read(line);
            continue;
        };
        let (Some(k), Some(n)) = (kind, number(value)) else {
            continue;
        };
        let r = &mut out[k.index()];
        match key {
            "Rank" => r.rank = u32::try_from(n).ok(),
            "Rank Points" => r.points = Some(n),
            "Matches" => r.matches = n,
            "Wins" => r.wins = n,
            "Draws" => r.draws = n,
            "Losses" => r.losses = n,
            "Kills" => r.kills = n,
            "Deaths" => r.deaths = n,
            _ => {}
        }
    }
    Some((name, out))
}

/// What a line tells of the arena.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum News {
    /// Someone joined a queue, and how many now wait in it.
    Queued(Kind, u32),
    /// A team joined the group queue: its leader and its size.
    Team(String, u32),
    /// A match began.
    Started {
        kind: Option<Kind>,
        players: String,
        id: u32,
    },
    /// A match was won.
    Won {
        winners: String,
        kind: Option<Kind>,
        losers: String,
        arena: String,
    },
}

static QUEUED: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^A new player has queued for an? (.+?) arena match\. There (?:is|are) currently (\d+) players? queued for ",
    )
});
static TEAM: LazyLock<Regex> = LazyLock::new(|| {
    re(r"^(.+) has queued a new team of (\d+) players for a group arena match, accepting ")
});
static STARTED: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^Arena Match Started: Event Type = (.+?), Players = (.+), EventID = (\d+)\. To watch the event, ",
    )
});
static WON: LazyLock<Regex> =
    LazyLock::new(|| re(r"^(.+) just won an? (.+?) arena event against (.+) in (.+)$"));

/// What `text` announces to everyone about the arena.
#[must_use]
pub fn news(text: &str) -> Option<News> {
    let text = text.trim();
    if let Some(c) = QUEUED.captures(text) {
        return Some(News::Queued(Kind::read(&c[1])?, c[2].parse().ok()?));
    }
    if let Some(c) = TEAM.captures(text) {
        return Some(News::Team(c[1].to_owned(), c[2].parse().ok()?));
    }
    if let Some(c) = STARTED.captures(text) {
        return Some(News::Started {
            kind: Kind::read(&c[1]),
            players: c[2].to_owned(),
            id: c[3].parse().ok()?,
        });
    }
    let c = WON.captures(text)?;
    Some(News::Won {
        winners: c[1].to_owned(),
        kind: Kind::read(&c[2]),
        losers: c[3].to_owned(),
        arena: c[4].to_owned(),
    })
}

static JOINED: LazyLock<Regex> =
    LazyLock::new(|| re(r"^You have successfully joined the (.+) arena queue$"));
static MATCHED: LazyLock<Regex> = LazyLock::new(|| {
    re(r"^.+ - You have been matched for a (.+) arena event\.  Prepare yourself,")
});
static REFUSED: LazyLock<Regex> = LazyLock::new(|| {
    re(concat!(
        r"^(?:You cannot (?:join|watch) an arena |You must be at least level \d+ to join an arena match|",
        r"You must have a fellowship with at least 3 members to queue |Your team failed to queue |",
        r"You are currently in an active .+ arena event\.|You are blacklisted from joining Arena events\.|",
        r"Tinker characters cannot join arena events\.|The arena observer feature is currently disabled|",
        r"You have been prevented from observing an arena event |You are already observing an arena event\.|",
        r"There is no active arena match with EventID = |Your arena match is already started )",
    ))
});

/// The kind of queue a line says was joined, as the server calls it.
fn joined(text: &str) -> Option<Kind> {
    let text = text.trim();
    if text.starts_with("Your team has successfully queued for a group arena match") {
        return Some(Kind::Group);
    }
    Kind::read(&JOINED.captures(text)?[1])
}

/// Whether `text` refuses something of the arena's.
fn refused(text: &str) -> bool {
    let text = text.trim();
    text == QUEUED_TWICE || REFUSED.is_match(text)
}

const QUEUED_TWICE: &str = "You are actively queued for an arena event, you cannot queue twice";

/// The arena as last read.
#[derive(Debug, Clone, Default)]
pub struct Arena {
    pub info: Option<Info>,
    pub record: Option<[Record; Kind::ALL.len()]>,
    /// The queue this character waits in.
    pub queued: Option<Kind>,
    /// The queue last asked for: the server calls One Ten's `1v1` when it is joined.
    joining: Option<Kind>,
    /// Why the server last refused, until it does something.
    pub refused: Option<String>,
}

impl Arena {
    /// `text` was sent as a command, by the page or typed.
    pub fn sent(&mut self, text: &str) {
        let mut words = text.split_whitespace();
        if !words
            .next()
            .is_some_and(|w| w.eq_ignore_ascii_case("/arena"))
        {
            return;
        }
        self.refused = None;
        if words.next().is_some_and(|w| w.eq_ignore_ascii_case("join")) {
            self.joining = match words.next().map(str::to_ascii_lowercase).as_deref() {
                None => Some(Kind::OneVOne),
                Some("oneten") => Some(Kind::OneTen),
                Some(word) => Kind::read(word),
            };
        }
    }

    /// The player joined the queue of `kind` with a command of their own.
    pub fn joined_by_hand(&mut self, kind: Kind) {
        self.joining = Some(kind);
        if kind == Kind::OneTen && self.queued == Some(Kind::OneVOne) {
            self.queued = Some(kind);
        }
    }

    /// One System message; whether it was the arena's.
    pub fn hear(&mut self, text: &str) -> bool {
        let text = text.trim();
        if let Some(read) = info(text) {
            self.info = Some(read);
        } else if let Some((_, read)) = record(text) {
            self.record = Some(read);
        } else if let Some(told) = news(text) {
            if let (News::Queued(kind, players), Some(info)) = (&told, &mut self.info) {
                info.queues[kind.index()].players = *players;
            }
        } else {
            return self.hear_own(text);
        }
        true
    }

    /// A line about this character's own place in the arena.
    fn hear_own(&mut self, text: &str) -> bool {
        if let Some(told) = joined(text) {
            self.queued = Some(match (told, self.joining) {
                (Kind::OneVOne, Some(Kind::OneTen)) => Kind::OneTen,
                _ => told,
            });
            self.refused = None;
        } else if text == "You have cancelled and been removed from the arena queue."
            || text.starts_with("You have been removed from the arena queue because ")
        {
            self.queued = None;
        } else if MATCHED.is_match(text) {
            self.joining = self.queued.take().or(self.joining);
        } else if text == "You have been added back to the front of the arena queue." {
            self.queued = self.joining;
        } else if refused(text) {
            if text == QUEUED_TWICE {
                self.queued = self.queued.or(self.joining);
            }
            self.refused = Some(text.to_owned());
        } else {
            return false;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{boards, info, news, record, Arena, Kind, News, LADDERS};

    const INFO: &str = "*********\nCurrent Arena Queues\n  1v1: 1 players queued with longest wait at 0h 1m 4s\n  One Ten (110): 0 players queued with longest wait at 0h 0m 0s\n  2v2: 0 players queued, with longest wait at 0h 0m 0s\n  FFA: 2 players queued, with longest wait at 0h 4m 10s\n  Tugak: 0 players queued, with longest wait at 0h 0m 0s\n  Group:\n\n    Team Leader: Hale Merrin\n    Num Players: 4\n    Max Opponents: 6\n    Time Queued: 0h 2m 5s\n\n    Team Leader: Pell Asher\n    Num Players: 3\n    Max Opponents: 9\n    Time Queued: 0h 9m 0s\n\nActive Arena Matches:\n  1v1: \n    EventID: 812\n    Arena: Desert March\n    Players:\n    Brannoc vs. Sel of Arwic\n    Time Remaining: 0h 6m 12s\n\n    EventID: Pending\n    Arena: \n    Players:\n    Corvane vs. Quillon\n    Time Remaining: 0h 0m 0s\n\n  2v2: No active events\n  FFA: \n    EventID: 813\n    Arena: Pyramid\n    Players:\n    Tessaly Crow vs. Ondrick vs. Iveth Stone\n    Time Remaining: 0h 11m 40s\n\n  Tugak: No active events\n  Group: No active events\n\n*********\n";

    #[test]
    fn the_queues_teams_and_matches_come_from_one_reply() {
        let read = info(INFO).expect("the reply");
        let q = |k: Kind| {
            (
                read.queues[k.index()].players,
                read.queues[k.index()].longest,
            )
        };
        assert_eq!(q(Kind::OneVOne), (1, 64));
        assert_eq!(q(Kind::OneTen), (0, 0));
        assert_eq!(q(Kind::Ffa), (2, 250));
        // The teams' players, and the longest any of them has waited.
        assert_eq!(q(Kind::Group), (7, 540));
        assert_eq!(read.teams[0].leader, "Hale Merrin");
        assert_eq!(read.teams[0].most_opponents, 6);
        let kinds: Vec<_> = read
            .matches
            .iter()
            .map(|m| (m.kind, m.id, m.left))
            .collect();
        assert_eq!(
            kinds,
            [
                (Kind::OneVOne, Some(812), 372),
                (Kind::OneVOne, None, 0),
                (Kind::Ffa, Some(813), 700)
            ]
        );
        assert_eq!(read.matches[0].players, "Brannoc vs. Sel of Arwic");
        assert_eq!(read.matches[0].arena, "Desert March");
        assert_eq!(read.matches[0].watch().as_deref(), Some("/arena watch 812"));
        assert_eq!(read.matches[1].watch(), None);
    }

    #[test]
    fn a_quiet_arena_reads_as_empty_queues_and_no_matches() {
        let quiet = "*********\nCurrent Arena Queues\n  1v1: 0 players queued with longest wait at 0h 0m 0s\n  Group:\n\nActive Arena Matches:\n  1v1: No active events\n  2v2: No active events\n  FFA: No active events\n  Tugak: No active events\n  Group: No active events\n\n*********";
        assert_eq!(info(quiet), Some(super::Info::default()));
        assert_eq!(info("Current Arena Queues"), None);
    }

    fn block(name: &str, ranked: bool, n: i64) -> String {
        let rank = if ranked {
            format!("  Rank: {n}\n  Rank Points: 1,64{n}\n")
        } else {
            String::new()
        };
        format!("{name}\n{rank}  Matches: 5{n}\n  Wins: 3{n}\n  Draws: 0\n  Losses: 1{n}\n  Disqualified: 1\n  Kills: 2{n}\n  Deaths: {n}\n  Damage Dealt: 1,000\n  Damage Received: 900\n\n")
    }

    #[test]
    fn the_record_is_read_for_each_kind_and_not_from_the_totals() {
        let mut text = "********* Arena Stats for Sel of Arwic *********\n\n".to_owned();
        for (i, k) in Kind::ALL.into_iter().enumerate() {
            let n = i64::try_from(i).expect("small") + 1;
            text += &block(k.label(), k != Kind::Group, n);
        }
        text +=
            "Totals:\n  Total Matches: 999\n  Total Wins: 999\n\n*****************************\n";
        let (name, read) = record(&text).expect("the reply");
        assert_eq!(name, "Sel of Arwic");
        let ffa = read[Kind::Ffa.index()];
        assert_eq!((ffa.rank, ffa.points), (Some(4), Some(1_644)));
        assert_eq!(
            (ffa.matches, ffa.wins, ffa.losses, ffa.kills, ffa.deaths),
            (54, 34, 14, 24, 4)
        );
        let group = read[Kind::Group.index()];
        assert_eq!((group.rank, group.points, group.wins), (None, None, 36));
        assert_eq!(record("Unable to find a player named Nobody"), None);
    }

    #[test]
    fn each_ladder_is_read_from_its_own_reply() {
        let text = "***** Top Ten 110 Players *****\n\n  Rank #1 - Marrow Vane\n  Rank Points: 1988\n  Total Matches: 202\n  Total Wins: 171\n  Total Draws: 1\n  Total Losses: 30\n\n  Rank #2 - Sel of Arwic\n  Rank Points: 1914\n  Total Matches: 194\n  Total Wins: 150\n  Total Draws: 0\n  Total Losses: 44\n\n**********";
        assert_eq!(LADDERS.answers(text, 1, &[]), Some(true));
        assert_eq!(LADDERS.answers(text, 0, &[]), None, "another ladder");
        let t = boards::read(&LADDERS, &[text.to_owned()], "Sel of Arwic").expect("a ladder");
        assert_eq!(t.rows.len(), 2);
        assert_eq!(t.rows[0].values, ["1988", "171", "30"]);
        assert_eq!((t.rows[1].rank, t.rows[1].you), (2, true));
        let empty = "***** Top Ten ffa Players *****\n\n**********";
        assert_eq!(LADDERS.answers(empty, 3, &[]), Some(true));
        assert_eq!(
            boards::read(&LADDERS, &[empty.to_owned()], ""),
            Some(boards::Table::default())
        );
    }

    #[test]
    fn announcements_name_their_kind_as_the_server_does() {
        assert_eq!(
            news("A new player has queued for a 1v1 arena match. There is currently 1 player queued for 1v1"),
            Some(News::Queued(Kind::OneVOne, 1))
        );
        assert_eq!(
            news("A new player has queued for a One Ten 1v1 arena match. There are currently 2 players queued for One Ten 1v1"),
            Some(News::Queued(Kind::OneTen, 2))
        );
        assert_eq!(
            news("A new player has queued for an ffa arena match. There are currently 3 players queued for ffa"),
            Some(News::Queued(Kind::Ffa, 3))
        );
        assert_eq!(
            news("Hale Merrin has queued a new team of 4 players for a group arena match, accepting challenging teams with up to 6 players"),
            Some(News::Team("Hale Merrin".into(), 4))
        );
        assert_eq!(
            news("Arena Match Started: Event Type = Free for All, Players = Ondrick vs. Quillon, EventID = 813. To watch the event, type /arena watch 813"),
            Some(News::Started { kind: Some(Kind::Ffa), players: "Ondrick vs. Quillon".into(), id: 813 })
        );
        assert_eq!(
            news("Corvane just won a Tugak War arena event against Ondrick, Quillon in Pyramid"),
            Some(News::Won {
                winners: "Corvane".into(),
                kind: Some(Kind::Tugak),
                losers: "Ondrick, Quillon".into(),
                arena: "Pyramid".into()
            })
        );
    }

    #[test]
    fn the_queue_joined_is_followed_until_it_is_left_or_matched() {
        let mut a = Arena::default();
        a.sent("/arena join 110");
        assert!(a.hear("You have successfully joined the 1v1 arena queue"));
        assert_eq!(a.queued, Some(Kind::OneTen), "the server calls it 1v1");
        assert!(a.hear("Sel of Arwic - You have been matched for a 1v1 arena event.  Prepare yourself, you will be teleported to the arena shortly."));
        assert_eq!(a.queued, None);
        assert!(a.hear("You have been added back to the front of the arena queue."));
        assert_eq!(a.queued, Some(Kind::OneTen));
        assert!(a.hear("You have cancelled and been removed from the arena queue."));
        assert_eq!(a.queued, None);
        a.sent("/arena join");
        a.hear("You have successfully joined the 1v1 arena queue");
        assert_eq!(a.queued, Some(Kind::OneVOne));
    }

    #[test]
    fn a_refusal_is_kept_until_the_next_command() {
        let mut a = Arena::default();
        for line in [
            "You cannot join an arena queue while you are PK tagged",
            "You cannot join an arena queue until you are in a PK state",
            "You must be at least level 25 to join an arena match",
            "Tinker characters cannot join arena events.",
        ] {
            assert!(a.hear(line), "{line}");
            assert_eq!(a.refused.as_deref(), Some(line));
        }
        a.sent("/arena info");
        assert_eq!(a.refused, None);
        assert!(!a.hear("You cannot join that fellowship"));
    }

    #[test]
    fn a_new_player_in_a_queue_is_counted_at_once() {
        let mut a = Arena::default();
        a.hear(INFO);
        a.hear("A new player has queued for a 2v2 arena match. There are currently 3 players queued for 2v2");
        let info = a.info.as_ref().expect("read");
        assert_eq!(info.queues[Kind::TwoVTwo.index()].players, 3);
    }
}
