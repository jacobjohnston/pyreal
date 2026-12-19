//! RynthAi's reading of ACE's `/myquests` answer (`MyQuestsParser`). ACE sends one line a quest,
//! `{name} - {solves} solves ({last solved})"{message}" {max solves} {min delta}`, such as
//! `stipendtimer_monthly - 2 solves (1759276800)"Monthly stipend" -1 2592000`. The times are the
//! server's Unix seconds, and the min delta is already scaled by the server's quest rate.

use std::sync::LazyLock;

/// The whole answer when the character holds no quests.
pub const EMPTY_TEXT: &str = "Quest list is empty.";
/// The answer of a server that has `/myquests` turned off.
pub const DISABLED_TEXT: &str = "The command \"myquests\" is not currently enabled on this server.";
/// How a GDLE-style server begins its line when it is asked too often. ACE never sends it.
pub const RATE_LIMITED_TEXT: &str = "This command may only be run once every";

/// One quest line. Times are the server's Unix seconds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MyQuestsEntry {
    pub name: String,
    pub solves: i32,
    pub last_solved_unix: i64,
    pub message: String,
    pub max_solves: i32,
    pub min_delta_seconds: i64,
}

impl MyQuestsEntry {
    /// A quest with a solve limit that has reached it can never be solved again (ACE).
    #[must_use]
    pub const fn at_solve_limit(&self) -> bool {
        self.max_solves > -1 && self.solves >= self.max_solves
    }

    /// When the timer runs out, in Unix milliseconds, the last solve and the min delta. None at
    /// the solve limit, which never runs out.
    #[must_use]
    pub const fn ready_at_ms(&self) -> Option<i64> {
        if self.at_solve_limit() {
            return None;
        }
        Some(
            self.last_solved_unix
                .saturating_add(self.min_delta_seconds)
                .saturating_mul(1000),
        )
    }

    /// Not at the limit and the timer has run out, as ACE's next solve time of none.
    #[must_use]
    pub fn is_ready(&self, now_ms: i64) -> bool {
        self.ready_at_ms().is_some_and(|at| now_ms >= at)
    }
}

/// What one chat line is, as far as `/myquests` goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MyQuestsLine {
    Quest(MyQuestsEntry),
    /// "Quest list is empty.", the whole of an empty answer.
    Empty,
    /// The server has `/myquests` turned off.
    Disabled,
    /// The server asks for a wait before the next `/myquests`.
    RateLimited,
}

// The name has no spaces in practice, but anything up to " - N solves (" is taken. The message is
// greedy up to the last `" ` so a quote inside it can't cut it short, and some servers put a space
// between the time and the message.
static QUEST_LINE: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(
        r#"^(?P<name>\S.*?) - (?P<solves>-?\d+) solves \((?P<last>\d+)\)\s*"(?P<msg>.*)" (?P<max>-?\d+) (?P<delta>\d+)$"#,
    )
    .expect("the quest line pattern compiles")
});

/// Read `text` as a line of the `/myquests` answer. None for any other line.
#[must_use]
pub fn parse(text: &str) -> Option<MyQuestsLine> {
    let line = text.trim();
    if line.is_empty() {
        return None;
    }
    if line == EMPTY_TEXT {
        return Some(MyQuestsLine::Empty);
    }
    if line == DISABLED_TEXT {
        return Some(MyQuestsLine::Disabled);
    }
    if line.starts_with(RATE_LIMITED_TEXT) {
        return Some(MyQuestsLine::RateLimited);
    }
    // Every quest line has " solves (", which is cheaper to look for than the pattern.
    if !line.contains(" solves (") {
        return None;
    }
    let m = QUEST_LINE.captures(line)?;
    let solves = m["solves"].parse::<i32>().ok()?;
    let last = m["last"].parse::<i64>().ok()?;
    let max = m["max"].parse::<i32>().ok()?;
    let delta = m["delta"].parse::<i64>().ok()?;
    Some(MyQuestsLine::Quest(MyQuestsEntry {
        name: m["name"].trim().to_owned(),
        solves,
        last_solved_unix: last,
        message: m["msg"].to_owned(),
        max_solves: max,
        min_delta_seconds: delta,
    }))
}
