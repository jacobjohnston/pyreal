//! The character's quest flags, read from the server's `/myquests` reply. Each reply is the whole
//! list, so a burst of lines replaces the flags once it goes quiet, whoever asked.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use regex::Regex;

use crate::time;

/// One quest flag the character holds, as `/myquests` reports it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Flag {
    /// Its name, in lower case.
    pub key: String,
    pub description: String,
    pub solves: i32,
    /// -1 is no limit.
    pub max_solves: i32,
    /// When it was last stamped, UTC.
    pub completed: Option<i64>,
    /// The repeat timer in seconds; 0 is none.
    pub repeat: i64,
}

impl Flag {
    /// Seconds until it can be done again; zero or less when it can be now.
    pub fn wait(&self, now: i64) -> i64 {
        self.completed.map_or(-now, |at| at + self.repeat - now)
    }

    /// A quest whose solve limit is reached can never be solved again.
    pub fn at_limit(&self) -> bool {
        self.max_solves > -1 && self.solves >= self.max_solves
    }

    pub fn ready(&self, now: i64) -> bool {
        self.wait(now) <= 0
    }

    /// The countdown, or "ready".
    pub fn next_available(&self, now: i64) -> String {
        let left = self.wait(now);
        if left > 0 {
            time::friendly(left)
        } else {
            "ready".into()
        }
    }
}

/// What one chat line is, as far as `/myquests` goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Line {
    None,
    Quest,
    Empty,
    Disabled,
    Throttled,
    /// The server turned a quest down on its timer.
    TooRecent,
}

// Anchored, so a line of chat that quotes a flag is not one.
static LINE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)^\s*(?:(?:\d{1,2}:\d{2}(?::\d{2})?(?:\s*[AP]M)?\s+)|(?:\[[^\]]+\][\s:]*))*",
        r#"(?P<key>\S+) - (?P<solves>-?\d+) solves \((?P<completed>\d{0,11})\)\s*"?"#,
        r#"(?:(?P<desc>.*)" (?P<max>-?\d+) (?P<delta>\d+))?\s*$"#
    ))
    .expect("a fixed pattern")
});
static AGAIN_IN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)^\s*(?:\d{1,2}:\d{2}(?::\d{2})?(?:\s*[AP]M)?\s+)?",
        r"You may complete this quest again in (?P<left>[^.]+)\.?\s*$"
    ))
    .expect("a fixed pattern")
});
static WAIT_PART: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(\d+)\s*(d|h|m|s)[a-z]*").expect("a fixed pattern"));

const EMPTY: &str = "Quest list is empty.";
const DISABLED: &str = "The command \"myquests\" is not currently enabled on this server.";
const THROTTLED: &str = "[MyQuests] This command may only be run once every";
const TOO_RECENT: &str = "You have solved this quest too recently!";
const AGAIN: &str = "You may complete this quest again in ";

/// Flags older than this are read again while something on screen uses their timers.
pub const STALE_AFTER: i64 = 10 * 60;
/// A reply is complete once no line came for this long.
const QUIET_MS: u64 = 1500;
const REQUEST_TIMEOUT_MS: u64 = 10_000;
const MIN_REQUEST_GAP_MS: u64 = 5000;
/// Some servers answer one `/myquests` a minute for each session.
const SERVER_THROTTLE_MS: u64 = 60_000;
/// A reply with under this share of the flags held is taken as cut short.
const PARTIAL_RATIO: f64 = 0.8;
/// Below this many flags held, a smaller reply always replaces them.
const PARTIAL_MIN_HELD: usize = 20;

/// The quest flags held, and the reply being read.
#[derive(Debug, Default)]
pub struct FlagStore {
    flags: BTreeMap<String, Flag>,
    pending: Option<BTreeMap<String, Flag>>,
    last_line_ms: u64,
    /// When the last reply landed, UTC.
    pub last_read: Option<i64>,
    /// The server has `/myquests` turned off.
    pub server_disabled: bool,
    throttled_until_ms: u64,
    server_throttles: bool,
    /// Goes up whenever the flags change.
    pub revision: u32,
    /// The flags are known to be out of date.
    pub reread_wanted: bool,
    /// A request of the window's own is out.
    pub awaiting: bool,
    requested_ms: Option<u64>,
}

impl FlagStore {
    pub fn flags(&self) -> &BTreeMap<String, Flag> {
        &self.flags
    }

    pub fn get(&self, key: &str) -> Option<&Flag> {
        if key.bytes().any(|b| b.is_ascii_uppercase()) {
            self.flags.get(&key.to_lowercase())
        } else {
            self.flags.get(key)
        }
    }

    /// A reply is on its way, or coming in.
    pub fn loading(&self) -> bool {
        self.pending.is_some() || self.awaiting
    }

    /// Seconds left of the server's limit; 0 when a request would be answered.
    pub fn throttle_left(&self, now_ms: u64) -> u64 {
        self.throttled_until_ms
            .saturating_sub(now_ms)
            .div_ceil(1000)
    }

    /// Whether a request may go out now; it is then taken as sent.
    pub fn request(&mut self, now_ms: u64) -> bool {
        let gap = self
            .requested_ms
            .is_some_and(|at| now_ms.saturating_sub(at) < MIN_REQUEST_GAP_MS);
        if gap || now_ms < self.throttled_until_ms {
            return false;
        }
        self.requested_ms = Some(now_ms);
        self.awaiting = true;
        true
    }

    /// The player, or something else in the client, asked: its reply is not the window's own.
    pub fn asked_elsewhere(&mut self) {
        self.awaiting = false;
    }

    /// Classifies a chat line and takes in its flag.
    pub fn on_chat_line(&mut self, text: &str, now_ms: u64) -> Line {
        let line = text.trim();
        if line.ends_with(EMPTY) {
            self.pending = Some(BTreeMap::new());
            self.last_line_ms = now_ms.saturating_sub(QUIET_MS);
            self.server_disabled = false;
            return Line::Empty;
        }
        if line.ends_with(DISABLED) {
            self.server_disabled = true;
            self.awaiting = false;
            self.revision += 1;
            return Line::Disabled;
        }
        if line.contains(THROTTLED) {
            self.server_throttles = true;
            self.throttled_until_ms = now_ms + SERVER_THROTTLE_MS;
            self.awaiting = false;
            self.revision += 1;
            return Line::Throttled;
        }
        // These lines don't name the quest, so what is held is read again.
        if line.ends_with(TOO_RECENT) && line.len() - TOO_RECENT.len() <= 12 {
            self.reread_wanted = true;
            return Line::TooRecent;
        }
        if line.contains(AGAIN) {
            if parse_again_in(line).is_none() {
                return Line::None;
            }
            self.reread_wanted = true;
            return Line::TooRecent;
        }
        if !line.contains(" solves (") {
            return Line::None;
        }
        let Some(flag) = parse(line) else {
            return Line::None;
        };
        self.pending
            .get_or_insert_with(BTreeMap::new)
            .insert(flag.key.clone(), flag);
        self.last_line_ms = now_ms;
        self.server_disabled = false;
        Line::Quest
    }

    /// Completes a reply once it has gone quiet, and gives up on one that never came.
    pub fn tick(&mut self, now_ms: u64, now: i64) {
        if self.pending.is_some() && now_ms.saturating_sub(self.last_line_ms) >= QUIET_MS {
            let reply = self.pending.take().unwrap_or_default();
            let had = self.flags.len();
            let cut_short = had >= PARTIAL_MIN_HELD
                && !reply.is_empty()
                && (reply.len() as f64) < had as f64 * PARTIAL_RATIO;
            if cut_short {
                self.flags.extend(reply);
            } else {
                self.flags = reply;
            }
            self.last_read = Some(now);
            self.reread_wanted = false;
            if self.server_throttles {
                self.throttled_until_ms = now_ms + SERVER_THROTTLE_MS - QUIET_MS;
            }
            self.awaiting = false;
            self.revision += 1;
        } else if self.awaiting
            && self.pending.is_none()
            && self
                .requested_ms
                .is_none_or(|at| now_ms.saturating_sub(at) > REQUEST_TIMEOUT_MS)
        {
            self.awaiting = false;
        }
    }

    pub fn clear(&mut self) {
        *self = Self {
            revision: self.revision + 1,
            requested_ms: self.requested_ms,
            ..Self::default()
        };
    }

    /// Whether the flags should be read again: the server said they are out of date, or something
    /// uses their timers and they are older than [`STALE_AFTER`].
    pub fn needs_reread(&self, now: i64, timers_in_use: bool) -> bool {
        match self.last_read {
            Some(read) if !self.loading() && !self.server_disabled => {
                self.reread_wanted || timers_in_use && now - read >= STALE_AFTER
            }
            _ => false,
        }
    }
}

/// "You may complete this quest again in 2h 50m 42s." in seconds.
pub(crate) fn parse_again_in(line: &str) -> Option<i64> {
    let left = &AGAIN_IN.captures(line)?["left"];
    let mut total = None;
    for part in WAIT_PART.captures_iter(left) {
        let n: i64 = part[1].parse().ok().filter(|n| *n <= 100_000)?;
        let unit = match part[2].to_ascii_lowercase().as_str() {
            "d" => 86_400,
            "h" => 3600,
            "m" => 60,
            _ => 1,
        };
        total = Some(total.unwrap_or(0) + n * unit);
    }
    total
}

/// A `/myquests` line as its flag.
pub fn parse(line: &str) -> Option<Flag> {
    let m = LINE.captures(line)?;
    let num = |name: &str| m.name(name).and_then(|v| v.as_str().parse::<i64>().ok());
    Some(Flag {
        key: m["key"].to_lowercase(),
        description: m
            .name("desc")
            .map_or("", |d| d.as_str())
            .trim()
            .trim_matches('"')
            .trim()
            .into(),
        solves: num("solves").and_then(|n| n.try_into().ok()).unwrap_or(0),
        max_solves: num("max").and_then(|n| n.try_into().ok()).unwrap_or(-1),
        completed: num("completed").filter(|at| *at > 0),
        // A timer longer than a hundred thousand years is as good as forever.
        repeat: num("delta").unwrap_or(0).min(3_000_000_000_000),
    })
}
