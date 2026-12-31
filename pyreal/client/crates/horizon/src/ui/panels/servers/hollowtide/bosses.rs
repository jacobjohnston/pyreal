//! The world bosses (`@worldboss`), live events (`@events`) and festivals (`@festival`).
//!
//! `@worldboss` answers a line for each boss in season (`Bael'Zharon rises Saturday at 20:00 server
//! time (UTC-5), in 5 h 12 min, and stays 60 minutes. He rises somewhere in the Direlands; ...`),
//! the risings after it (`After that: Sun 20:00, ...`), whether this week's bonus is had, and the
//! rewards that wait. It names the region alone, and so does this.

use std::sync::LazyLock;

use regex::Regex;

use super::re;

/// Hollowtide's clock, UTC-5 all year, from UTC in seconds.
const SERVER_OFFSET: i64 = -5 * 3600;
const DAY: i64 = 86_400;
const WEEK: i64 = 7 * DAY;
const DAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

/// A day of the week and a time on Hollowtide's clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ServerTime {
    /// From Sunday, `0`.
    pub day: u8,
    /// Minutes past midnight.
    pub minute: u16,
}

impl ServerTime {
    /// `Saturday` or `Sat`, and `20:00`.
    fn read(day: &str, clock: &str) -> Option<Self> {
        let day = DAYS
            .iter()
            .position(|d| *d == day || (day.len() == 3 && d.starts_with(day)))?;
        let (h, m) = clock.split_once(':')?;
        let (h, m) = (h.parse::<u16>().ok()?, m.parse::<u16>().ok()?);
        (h < 24 && m < 60).then_some(Self {
            day: u8::try_from(day).ok()?,
            minute: h * 60 + m,
        })
    }

    /// Seconds from Sunday's midnight in UTC, `offset` seconds added.
    fn in_week(self, offset: i64) -> i64 {
        (i64::from(self.day) * DAY + i64::from(self.minute) * 60 - SERVER_OFFSET + offset)
            .rem_euclid(WEEK)
    }

    /// The time nearest `unix`.
    #[must_use]
    pub fn near(self, unix: i64) -> i64 {
        // The epoch was a Thursday.
        let ahead = (self.in_week(0) - (unix + 4 * DAY)).rem_euclid(WEEK);
        unix + if ahead > WEEK / 2 {
            ahead - WEEK
        } else {
            ahead
        }
    }

    /// In the player's own time zone, `offset` seconds from UTC: `Sat 5:00 PM`. The server gives
    /// no date, and a festival boss's next rising can be a season away.
    #[must_use]
    pub fn local(self, offset: i64) -> String {
        let t = self.in_week(offset);
        let day = usize::try_from(t / DAY).unwrap_or(0);
        format!("{} {}", &DAYS[day][..3], clock(t))
    }
}

/// `5:00 PM`, from seconds past any midnight.
#[must_use]
pub fn clock(t: i64) -> String {
    let t = t.rem_euclid(DAY);
    let (h, m) = (t / 3600, t / 60 % 60);
    let half = if h < 12 { "AM" } else { "PM" };
    let h = if h % 12 == 0 { 12 } else { h % 12 };
    format!("{h}:{m:02} {half}")
}

/// When `unix` is to a player `offset` seconds from UTC at `now`: `Today 5:00 PM`, `Tomorrow
/// 5:00 PM` or `Sat 5:00 PM`.
#[must_use]
pub fn day_and_time(unix: i64, now: i64, offset: i64) -> String {
    let local = unix + offset;
    let day = match local.div_euclid(DAY) - (now + offset).div_euclid(DAY) {
        0 => "Today",
        1 => "Tomorrow",
        // The epoch was a Thursday.
        _ => {
            let day = (local.div_euclid(DAY) + 4).rem_euclid(7);
            &DAYS[usize::try_from(day).unwrap_or(0)][..3]
        }
    };
    format!("{day} {}", clock(local))
}

/// What a boss is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// Up now, for this many more minutes.
    Abroad { minutes: u32 },
    /// Beaten, and back then.
    Defeated { returns: ServerTime },
    /// Up `wait` minutes after the reading, for `stays` minutes.
    Rises {
        at: ServerTime,
        wait: u32,
        stays: u32,
    },
}

/// A boss in season.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Boss {
    pub name: String,
    pub state: State,
    /// `the Direlands`; empty for a defeated one.
    pub region: String,
    /// The risings after the one `state` tells of. For a boss abroad or defeated the first is his
    /// return.
    pub later: Vec<ServerTime>,
    /// Whether this week's first victory bonus is had, where the server said.
    pub bonus_had: Option<bool>,
}

impl Boss {
    /// When he rises, in Unix seconds, from a reading at `read_at`; `None` for one up or beaten.
    #[must_use]
    pub fn rises_at(&self, read_at: i64) -> Option<i64> {
        match self.state {
            State::Rises { at, wait, .. } => Some(at.near(read_at + i64::from(wait) * 60)),
            _ => None,
        }
    }
}

/// `@worldboss` as read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Bosses {
    /// The schedule is switched off.
    pub off: bool,
    pub bosses: Vec<Boss>,
    /// The bosses out of season, each with its festival.
    pub away: Vec<(String, String)>,
    /// Rewards that wait for room in the pack.
    pub rewards: u32,
}

const OFF: &str = "World bosses are not on a schedule right now.";
const REGION: &str = r"\w+ rises somewhere in (.+); finding the way is up to you\.$";

static ABROAD: LazyLock<Regex> = LazyLock::new(|| {
    re(&format!(
        r"^(.+) is abroad now! \w+ withdraws in (\d+) minutes?\. {REGION}"
    ))
});
static DEFEATED: LazyLock<Regex> = LazyLock::new(|| {
    re(r"^(.+) has been defeated\. \w+ returns (\w+day) at (\d\d:\d\d) server time \(UTC-5\)\.$")
});
static RISES: LazyLock<Regex> = LazyLock::new(|| {
    re(&format!(
        r"^(.+) rises (\w+day) at (\d\d:\d\d) server time \(UTC-5\), in (?:(\d+) h ?)?(?:(\d+) min(?:utes?)?)?, and stays (\d+) minutes?\. {REGION}"
    ))
});
static LATER: LazyLock<Regex> =
    LazyLock::new(|| re(r"^(?:After that|Next risings): (.+) \(server time, UTC-5\)\.$"));
static BONUS: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^(?:(You have had) this week's first victory bonus from (.+)\.|Your first victory over (.+) this week earns a bonus reward\.)$",
    )
});
static AWAY: LazyLock<Regex> =
    LazyLock::new(|| re(r"^Festival bosses rise only in their season: (.+)\.$"));
static REWARDS: LazyLock<Regex> =
    LazyLock::new(|| re(r"^(\d+) reward\(s\) wait for room in your pack: @worldboss claim\.$"));

/// Whether `text` is a line of `@worldboss`'s answer.
#[must_use]
pub fn boss_line(text: &str) -> bool {
    text == OFF
        || [&ABROAD, &DEFEATED, &RISES, &LATER, &BONUS, &AWAY, &REWARDS]
            .iter()
            .any(|r| r.is_match(text))
}

/// `@worldboss`'s answer, `None` when no line is one of it.
#[must_use]
pub fn read_bosses(lines: &[String]) -> Option<Bosses> {
    let mut read = Bosses::default();
    let mut any = false;
    for line in lines.iter().map(|l| l.trim()) {
        any |= boss_line(line);
        if line == OFF {
            read.off = true;
        } else if let Some(boss) = boss(line) {
            read.bosses.push(boss);
        } else if let Some(c) = LATER.captures(line) {
            if let Some(boss) = read.bosses.last_mut() {
                boss.later = c[1]
                    .split(", ")
                    .filter_map(|t| t.split_once(' '))
                    .filter_map(|(day, clock)| ServerTime::read(day, clock))
                    .collect();
            }
        } else if let Some(c) = BONUS.captures(line) {
            let name = c.get(2).or(c.get(3)).map_or("", |m| m.as_str());
            if let Some(boss) = read.bosses.iter_mut().find(|b| b.name == name) {
                boss.bonus_had = Some(c.get(1).is_some());
            }
        } else if let Some(c) = AWAY.captures(line) {
            read.away = c[1]
                .split(", ")
                .filter_map(|a| a.split_once(" during "))
                .map(|(name, festival)| (name.to_owned(), festival.to_owned()))
                .collect();
        } else if let Some(c) = REWARDS.captures(line) {
            read.rewards = c[1].parse().unwrap_or(0);
        }
    }
    any.then_some(read)
}

fn boss(line: &str) -> Option<Boss> {
    let (name, state, region) = if let Some(c) = ABROAD.captures(line) {
        let minutes = c[2].parse().ok()?;
        (c[1].to_owned(), State::Abroad { minutes }, c[3].to_owned())
    } else if let Some(c) = DEFEATED.captures(line) {
        let returns = ServerTime::read(&c[2], &c[3])?;
        (c[1].to_owned(), State::Defeated { returns }, String::new())
    } else {
        let c = RISES.captures(line)?;
        let part = |i| c.get(i).map_or(Some(0), |m| m.as_str().parse::<u32>().ok());
        let state = State::Rises {
            at: ServerTime::read(&c[2], &c[3])?,
            wait: part(4)? * 60 + part(5)?,
            stays: c[6].parse().ok()?,
        };
        (c[1].to_owned(), state, c[7].to_owned())
    };
    Some(Boss {
        name,
        state,
        region,
        later: Vec::new(),
        bonus_had: None,
    })
}

/// The live event running now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    pub title: String,
    /// Its coordinates, `42.3N, 33.6E`.
    pub place: String,
    /// `levels 8 to 15` or `level 69`.
    pub levels: String,
    /// About how many minutes it goes on, where the server said.
    pub minutes: Option<u32>,
}

/// `@events` as read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Events {
    pub now: Option<Event>,
    /// The next one's title, empty while the server keeps it back, and `in about 40 minutes`.
    pub next: Option<(String, String)>,
    /// No event is scheduled, or they rest for the night: the server's own words.
    pub note: String,
}

const NO_EVENT: &str = "No live event is running right now.";

static EVENT_NOW: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^Live event now: (.+), near (.+) \((levels? [^()]+)\)\.(?: (?:About (\d+) minutes remain|(It ends within the minute))\.)?$",
    )
});
static EVENT_NEXT: LazyLock<Regex> = LazyLock::new(|| {
    re(r"^(?:Next live event: (.+), (in about .+)|The next live event follows (in about .+))\.$")
});
static EVENT_NOTE: LazyLock<Regex> =
    LazyLock::new(|| re(r"^(?:No live events are scheduled\.|Live events are resting for .+)$"));

/// Whether `text` is a line of `@events`'s answer, and whether the answer ends there.
#[must_use]
pub fn event_line(text: &str) -> Option<bool> {
    if text == NO_EVENT || EVENT_NOW.is_match(text) {
        return Some(false);
    }
    (EVENT_NEXT.is_match(text) || EVENT_NOTE.is_match(text)).then_some(true)
}

/// `@events`'s answer, `None` when no line is one of it.
#[must_use]
pub fn read_events(lines: &[String]) -> Option<Events> {
    let mut read = Events::default();
    let mut any = false;
    for line in lines.iter().map(|l| l.trim()) {
        any |= event_line(line).is_some();
        if let Some(c) = EVENT_NOW.captures(line) {
            read.now = Some(Event {
                title: c[1].to_owned(),
                place: c[2].to_owned(),
                levels: c[3].to_owned(),
                minutes: c
                    .get(4)
                    .and_then(|m| m.as_str().parse().ok())
                    .or(c.get(5).map(|_| 1)),
            });
        } else if let Some(c) = EVENT_NEXT.captures(line) {
            let title = c.get(1).map_or("", |m| m.as_str());
            let when = c.get(2).or(c.get(3)).map_or("", |m| m.as_str());
            read.next = Some((title.to_owned(), when.to_owned()));
        } else if EVENT_NOTE.is_match(line) {
            line.clone_into(&mut read.note);
        }
    }
    any.then_some(read)
}

/// A festival that is running.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Festival {
    pub name: String,
    /// Its last day: the month and the day.
    pub through: (u8, u8),
    /// What the server says of it.
    pub about: String,
}

/// `@festival` as read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Festivals {
    pub running: Vec<Festival>,
    /// The next one and the days until it, when none is running.
    pub next: Option<(String, u32)>,
}

const NO_FESTIVAL: &str = "No festival is running.";

static FESTIVAL: LazyLock<Regex> =
    LazyLock::new(|| re(r"^(.+) is running \(through (\d\d)-(\d\d)\)\."));
static FESTIVAL_NEXT: LazyLock<Regex> = LazyLock::new(|| re(r"^Next is (.+), in (\d+) days?\.$"));

/// Whether `text` is a line of `@festival`'s answer after `so_far`. A running festival's second
/// line is free text, set in two spaces.
#[must_use]
pub fn festival_line(so_far: &[String], text: &str) -> Option<bool> {
    let about = text.starts_with("  ") && so_far.last().is_some_and(|l| FESTIVAL.is_match(l));
    let night = text.starts_with("PK Night is ") && !so_far.is_empty();
    (about
        || night
        || text == NO_FESTIVAL
        || FESTIVAL.is_match(text)
        || FESTIVAL_NEXT.is_match(text))
    .then_some(false)
}

/// `@festival`'s answer, `None` when no line is one of it.
#[must_use]
pub fn read_festivals(lines: &[String]) -> Option<Festivals> {
    let mut read = Festivals::default();
    let mut any = false;
    for line in lines {
        if let Some(c) = FESTIVAL.captures(line) {
            read.running.push(Festival {
                name: c[1].to_owned(),
                through: (c[2].parse().unwrap_or(0), c[3].parse().unwrap_or(0)),
                about: String::new(),
            });
        } else if let Some(c) = FESTIVAL_NEXT.captures(line) {
            read.next = Some((c[1].to_owned(), c[2].parse().unwrap_or(0)));
        } else if let Some(f) = read
            .running
            .last_mut()
            .filter(|f| f.about.is_empty() && line.starts_with("  "))
        {
            line.trim().clone_into(&mut f.about);
        } else if line != NO_FESTIVAL {
            continue;
        }
        any = true;
    }
    any.then_some(read)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &[&str]) -> Vec<String> {
        text.iter().map(|l| (*l).to_owned()).collect()
    }

    fn at(day: u8, hour: u16) -> ServerTime {
        ServerTime {
            day,
            minute: hour * 60,
        }
    }

    #[test]
    fn worldboss_reads_a_rising_an_abroad_and_a_defeated_boss() {
        let reply = lines(&[
            "Bael'Zharon rises Saturday at 20:00 server time (UTC-5), in 5 h 12 min, and stays 60 minutes. He rises somewhere in the Direlands; finding the way is up to you.",
            "After that: Sun 20:00, Mon 20:00, Tue 20:00 (server time, UTC-5).",
            "You have had this week's first victory bonus from Bael'Zharon.",
            "Old Bitterfrost is abroad now! He withdraws in 1 minute. He rises somewhere in the frozen north; finding the way is up to you.",
            "Next risings: Sun 09:00 (server time, UTC-5).",
            "Your first victory over Old Bitterfrost this week earns a bonus reward.",
            "Mother Thistledown has been defeated. She returns Sunday at 15:00 server time (UTC-5).",
            "Festival bosses rise only in their season: Jack o' the Harvest during Festival Season, Someone Else during the Spring Festival.",
            "2 reward(s) wait for room in your pack: @worldboss claim.",
        ]);
        assert!(reply.iter().all(|l| boss_line(l)));
        let read = read_bosses(&reply).expect("an answer");
        assert!(!read.off);
        let [bael, frost, thistle] = read.bosses.as_slice() else {
            panic!("three bosses: {read:?}");
        };
        assert_eq!(
            (bael.name.as_str(), bael.region.as_str()),
            ("Bael'Zharon", "the Direlands")
        );
        let rises = State::Rises {
            at: at(6, 20),
            wait: 312,
            stays: 60,
        };
        assert_eq!(bael.state, rises);
        assert_eq!(bael.later, [at(0, 20), at(1, 20), at(2, 20)]);
        assert_eq!(bael.bonus_had, Some(true));
        assert_eq!(frost.state, State::Abroad { minutes: 1 });
        assert_eq!(
            (frost.later.as_slice(), frost.bonus_had),
            (&[at(0, 9)][..], Some(false))
        );
        assert_eq!(thistle.state, State::Defeated { returns: at(0, 15) });
        assert_eq!((thistle.later.len(), thistle.bonus_had), (0, None));
        assert_eq!(read.away.len(), 2);
        assert_eq!(
            read.away[1],
            ("Someone Else".to_owned(), "the Spring Festival".to_owned())
        );
        assert_eq!(read.rewards, 2);
    }

    #[test]
    fn worldboss_reads_each_way_a_wait_is_written_and_its_off_answer() {
        for (span, wait) in [("5 h", 300), ("20 minutes", 20), ("1 minute", 1)] {
            let line = format!("Bael'Zharon rises Friday at 08:30 server time (UTC-5), in {span}, and stays 45 minutes. He rises somewhere in the Direlands; finding the way is up to you.");
            let read = read_bosses(&[line]).expect("an answer");
            assert!(
                matches!(read.bosses[0].state, State::Rises { wait: w, .. } if w == wait),
                "{span}"
            );
        }
        let off = read_bosses(&lines(&["World bosses are not on a schedule right now."]));
        assert!(off.is_some_and(|b| b.off && b.bosses.is_empty()));
        for odd in [
            "",
            "Bael'Zharon stirs in the Direlands! He rises in 30 minutes.",
            "Bael'Zharon has been defeated by Borin!",
            "Bael'Zharon rises.",
        ] {
            assert!(!boss_line(odd), "{odd}");
            assert_eq!(read_bosses(&lines(&[odd])), None);
        }
    }

    #[test]
    fn a_server_time_is_told_on_the_players_clock_and_dated_by_the_wait() {
        // Saturday 20:00 at UTC-5 is Sunday 01:00 UTC.
        let rising = at(6, 20);
        assert_eq!(rising.local(0), "Sun 1:00 AM");
        assert_eq!(rising.local(-8 * 3600), "Sat 5:00 PM");
        assert_eq!(at(0, 7).local(0), "Sun 12:00 PM");
        // 2026-12-27 01:00 UTC, a Sunday.
        let rises = 1_798_333_200;
        for off_by in [-3600, 0, 59, 3600] {
            assert_eq!(rising.near(rises + off_by), rises);
        }
        let boss = Boss {
            name: "Bael'Zharon".to_owned(),
            state: State::Rises {
                at: rising,
                wait: 312,
                stays: 60,
            },
            region: String::new(),
            later: Vec::new(),
            bonus_had: None,
        };
        // Read 5 h 12 min and some seconds before.
        assert_eq!(boss.rises_at(rises - 312 * 60 - 40), Some(rises));
        let evening = rises + 16 * 3600;
        assert_eq!(day_and_time(evening, rises, 0), "Today 5:00 PM");
        assert_eq!(day_and_time(evening + DAY, rises, 0), "Tomorrow 5:00 PM");
        assert_eq!(
            day_and_time(evening + 2 * DAY, rises, -8 * 3600),
            "Tue 9:00 AM"
        );
        assert_eq!(ServerTime::read("Someday", "20:00"), None);
        assert_eq!(ServerTime::read("Sat", "25:00"), None);
    }

    #[test]
    fn events_reads_the_one_running_the_next_and_the_quiet_answers() {
        let read = read_events(&lines(&[
            "Live event now: Tusker Raid, near 42.3N, 33.6E (levels 8 to 15). About 12 minutes remain.",
            "The next live event follows in about 40 minutes.",
        ]))
        .expect("an answer");
        let now = read.now.expect("an event");
        assert_eq!(
            (now.title.as_str(), now.place.as_str(), now.levels.as_str()),
            ("Tusker Raid", "42.3N, 33.6E", "levels 8 to 15")
        );
        assert_eq!(now.minutes, Some(12));
        assert_eq!(
            read.next,
            Some((String::new(), "in about 40 minutes".to_owned()))
        );
        for (tail, minutes) in [("", None), (" It ends within the minute.", Some(1))] {
            let line = format!("Live event now: Siege, near 55.1N, 71.1W (level 69).{tail}");
            let read = read_events(&[line]).expect("an answer");
            assert_eq!(read.now.expect("an event").minutes, minutes);
        }
        let read = read_events(&lines(&[
            "No live event is running right now.",
            "Next live event: Tusker Raid, in about a minute.",
        ]))
        .expect("an answer");
        assert_eq!(read.now, None);
        assert_eq!(
            read.next,
            Some(("Tusker Raid".to_owned(), "in about a minute".to_owned()))
        );
        for note in [
            "No live events are scheduled.",
            "Live events are resting for Anniversary Night. Enjoy the party!",
        ] {
            assert_eq!(read_events(&lines(&[note])).expect("an answer").note, note);
        }
        assert_eq!(read_events(&lines(&["Live event soon"])), None);
    }

    #[test]
    fn festival_reads_the_running_ones_and_the_next() {
        let reply = lines(&[
            "Frostfell is running (through 01-01).",
            "  Snow falls on the towns.",
        ]);
        assert_eq!(festival_line(&[], &reply[1]), None, "not without its first");
        assert_eq!(festival_line(&reply[..1], &reply[1]), Some(false));
        let read = read_festivals(&reply).expect("an answer");
        assert_eq!(
            read.running,
            [Festival {
                name: "Frostfell".to_owned(),
                through: (1, 1),
                about: "Snow falls on the towns.".to_owned(),
            }]
        );
        let read = read_festivals(&lines(&[
            "No festival is running.",
            "Next is the Spring Festival, in 1 day.",
        ]))
        .expect("an answer");
        assert_eq!(read.next, Some(("the Spring Festival".to_owned(), 1)));
        let none = read_festivals(&lines(&["No festival is running."]));
        assert_eq!(none, Some(Festivals::default()));
        assert_eq!(read_festivals(&lines(&["  Snow falls."])), None);
    }
}
