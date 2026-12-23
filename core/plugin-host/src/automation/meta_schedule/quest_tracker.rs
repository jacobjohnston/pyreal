//! RynthAi's quest flag cache (`QuestTracker`). It sends `/myquests`, reads the answer's lines into
//! one record a quest, and answers UtilityBelt's quest questions from them. It reads only while a
//! refresh is open, and a refresh ends a second after the last quest line, at an answer that
//! says it is whole, or after 15 seconds with no quest line. Times are Unix milliseconds.

use std::collections::BTreeMap;
use std::sync::LazyLock;

/// One quest flag as the last answer gave it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QuestRecord {
    /// The quest's name in lower case.
    pub key: String,
    /// What the server says of it, which may be empty.
    pub description: String,
    pub solves: i32,
    pub max_solves: i32,
    /// When it was last solved. None when the answer gave no time.
    pub completed_on_ms: Option<i64>,
    /// How long after a solve it can be done again.
    pub repeat_ms: i64,
}

impl QuestRecord {
    /// Whether the quest can be done again now, as UtilityBelt's `IsReady` has it. The timer has run
    /// out and it is no once-only flag (at most one solve of one).
    #[must_use]
    pub fn is_ready(&self, now_ms: i64) -> bool {
        if self.ready_at_ms().is_some_and(|at| at > now_ms) {
            return false;
        }
        !(self.max_solves == 1 && self.solves <= 1)
    }

    /// How long until it can be solved again, zero when it can.
    #[must_use]
    pub fn time_until_ready_ms(&self, now_ms: i64) -> i64 {
        self.ready_at_ms().map_or(0, |at| (at - now_ms).max(0))
    }

    fn ready_at_ms(&self) -> Option<i64> {
        self.completed_on_ms
            .map(|c| c.saturating_add(self.repeat_ms))
    }
}

// key - N solves (unixTimestamp)"description" maxSolves repeatSeconds, as
// `blankaug - 1 solves (1609459200)"Blank Aug" 1 0`. Some servers put a space after the time, and
// without the `\s*` there the description, max solves and repeat time went unread.
static QUEST_LINE: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(
        r#"(?P<key>\S+) \- (?P<solves>\d+) solves \((?P<completed>\d{0,11})\)\s*"?((?P<description>.*)" (?P<max>-?\d+) (?P<repeat>\d{0,11}))?.*$"#,
    )
    .expect("the quest flag pattern compiles")
});

/// The quest flags and the refresh that fills them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuestTracker {
    flags: BTreeMap<String, QuestRecord>,
    refreshing: bool,
    got_first_quest: bool,
    quiet_refresh: bool,
    last_line_ms: i64,
    refresh_started_ms: i64,
    /// The server answered that `/myquests` is not enabled.
    pub disabled: bool,
    /// When the last refresh ended with data. None before the first.
    pub last_refresh_ms: Option<i64>,
    /// How the last refresh ended, in a few words ("12 flags", "rate limited ...").
    pub last_status: String,
    /// Counts the refreshes that ended.
    pub refresh_generation: u32,
}

impl Default for QuestTracker {
    fn default() -> Self {
        Self {
            flags: BTreeMap::new(),
            refreshing: false,
            got_first_quest: false,
            quiet_refresh: false,
            last_line_ms: 0,
            refresh_started_ms: 0,
            disabled: false,
            last_refresh_ms: None,
            last_status: "not refreshed".to_owned(),
            refresh_generation: 0,
        }
    }
}

impl QuestTracker {
    #[must_use]
    pub const fn is_refreshing(&self) -> bool {
        self.refreshing
    }

    /// How many flags are kept.
    #[must_use]
    pub fn count(&self) -> usize {
        self.flags.len()
    }

    /// Open a refresh. `quiet` asks [`Self::on_chat_line`] to say its lines may be hidden. Whether
    /// `/myquests` should be sent now, which is never while a refresh is open or no line can be sent.
    pub fn refresh(&mut self, quiet: bool, can_send: bool, now_ms: i64) -> bool {
        if self.refreshing || !can_send {
            return false;
        }
        self.quiet_refresh = quiet;
        self.expect_reply(now_ms);
        true
    }

    /// Someone else (the Meta Manager's poll) just sent `/myquests`. Its answer is read as if a
    /// refresh had sent it, so the quest flags stay fresh.
    pub fn expect_reply(&mut self, now_ms: i64) {
        self.refreshing = true;
        self.got_first_quest = false;
        self.last_line_ms = now_ms;
        self.refresh_started_ms = now_ms;
    }

    /// Every chat line comes here. Quest lines are kept, and a line that ends the answer ends the
    /// refresh. Whether the line may be hidden, for a quiet refresh.
    pub fn on_chat_line(&mut self, text: &str, now_ms: i64) -> bool {
        if !self.refreshing {
            return false;
        }
        if text.contains("Quest list is empty") {
            let quiet = self.quiet_refresh;
            self.finish("quest list is empty", true, now_ms);
            return quiet;
        }
        if text.contains("The command \"myquests\" is not currently enabled") {
            self.disabled = true;
            let quiet = self.quiet_refresh;
            self.finish("/myquests is disabled on this server", false, now_ms);
            return quiet;
        }
        if text.contains("This command may only be run once every") {
            let quiet = self.quiet_refresh;
            self.finish(
                "rate limited by the server (try again in a minute)",
                false,
                now_ms,
            );
            return quiet;
        }
        let Some(m) = QUEST_LINE.captures(text) else {
            return false;
        };
        self.got_first_quest = true;
        self.last_line_ms = now_ms;
        let group = |name: &str| m.name(name).map_or("", |g| g.as_str());
        let rec = QuestRecord {
            key: group("key").to_lowercase(),
            description: group("description").trim().trim_matches('"').to_owned(),
            solves: group("solves").parse().unwrap_or(0),
            max_solves: group("max").parse().unwrap_or(0),
            completed_on_ms: group("completed")
                .parse::<i64>()
                .ok()
                .filter(|t| *t > 0)
                .map(|t| t.saturating_mul(1000)),
            repeat_ms: group("repeat")
                .parse::<i64>()
                .ok()
                .filter(|t| *t > 0)
                .map_or(0, |t| t.saturating_mul(1000)),
        };
        self.flags.insert(rec.key.clone(), rec);
        self.quiet_refresh
    }

    /// Once a frame. A refresh ends a second after its last quest line, or after 15 seconds when
    /// no quest line came.
    pub fn tick(&mut self, now_ms: i64) {
        if !self.refreshing {
            return;
        }
        // A clock set back does not hold the refresh open.
        self.last_line_ms = self.last_line_ms.min(now_ms);
        self.refresh_started_ms = self.refresh_started_ms.min(now_ms);
        if self.got_first_quest {
            if now_ms - self.last_line_ms >= 1000 {
                let status = format!("{} flags", self.count());
                self.finish(&status, true, now_ms);
            }
        } else if now_ms - self.refresh_started_ms >= 15_000 {
            self.finish("no reply from server", false, now_ms);
        }
    }

    fn finish(&mut self, status: &str, got_data: bool, now_ms: i64) {
        self.refreshing = false;
        self.quiet_refresh = false;
        status.clone_into(&mut self.last_status);
        if got_data {
            self.disabled = false;
            self.last_refresh_ms = Some(now_ms);
        }
        self.refresh_generation = self.refresh_generation.wrapping_add(1);
    }

    /// Every flag kept.
    #[must_use]
    pub fn snapshot(&self) -> Vec<QuestRecord> {
        self.flags.values().cloned().collect()
    }

    /// Whether the flag `key` is kept.
    #[must_use]
    pub fn has_flag(&self, key: &str) -> bool {
        self.flags.contains_key(&key.to_lowercase())
    }

    /// The flag `key`, when it is kept.
    #[must_use]
    pub fn flag(&self, key: &str) -> Option<&QuestRecord> {
        self.flags.get(&key.to_lowercase())
    }
}
