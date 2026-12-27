//! DreamWeave's offline bonus: bonus time a character banks 1:1 while logged out or idle (up to a
//! day by the server's default) and spends 1:1 while fighting, giving extra combat experience and
//! luminance while any is left. Read from the server's lines: the `/offlinebonus` reply (also sent
//! by itself after a login), its pushes when the bonus starts, idles or runs out, the welcome-back
//! line, the bank's `Offline Bonus Time` line and the `/bonus` summary. Between readings a clock
//! runs down while it is spent and up while it banks.

use std::sync::LazyLock;

use regex::Regex;

const DUR: &str = r"(\d+h \d+m|\d+m \d+s|\d+[hms])";

fn re(pattern: &str) -> Regex {
    Regex::new(&pattern.replace("{DUR}", DUR)).expect("a valid pattern")
}

static STATUS: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^Offline experience bonus: \+(\d+)% to your combat experience and Luminance for the next {DUR}, (.*)$",
    )
});
static NONE: LazyLock<Regex> =
    LazyLock::new(|| re(r"^You have no offline experience bonus banked\."));
static DISABLED: LazyLock<Regex> =
    LazyLock::new(|| re(r"^The offline experience bonus is not enabled on this server\."));
static ACTIVATED: LazyLock<Regex> =
    LazyLock::new(|| re(r"^Your offline experience bonus is now active - {DUR} remaining\.\s*$"));
static BANKING: LazyLock<Regex> = LazyLock::new(|| {
    re(r"^Your offline experience bonus is now idle and banking again - {DUR} stored\.\s*$")
});
static EXHAUSTED: LazyLock<Regex> =
    LazyLock::new(|| re(r"^Your offline experience bonus is exhausted\.\s*$"));
static WELCOME: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^Welcome back - you were away for {DUR}\. Your offline experience bonus bank has been increased to {DUR}\.\s*$",
    )
});
static BANK: LazyLock<Regex> =
    LazyLock::new(|| re(r"^\[BANK\]\s+Offline Bonus Time:\s*(none|{DUR})\s*$"));
static SUMMARY: LazyLock<Regex> =
    LazyLock::new(|| re(r"^Offline bonus: \+(\d+(?:\.\d+)?)% \({DUR} remaining\)\s*$"));
static SUMMARY_NONE: LazyLock<Regex> =
    LazyLock::new(|| re(r"^Offline bonus: \+0% \(none banked\)\s*$"));
static DURATION: LazyLock<Regex> =
    LazyLock::new(|| re(r"^(?:(\d+)h (\d+)m|(\d+)m (\d+)s|(\d+)([hms]))$"));

/// The most the server banks, 12 hours as its wiki gives it; a reading above it raises it.
pub const DEFAULT_CAP: f64 = 43_200.0;
/// Two bank or summary readings this far apart (seconds) can tell spending from banking.
const INFER_AFTER: f64 = 50.0;
/// ...by a change of at least this many seconds.
const INFER_SECONDS: f64 = 30.0;

/// What the bonus is doing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Unknown,
    /// Off on the server.
    Disabled,
    /// Nothing banked.
    Empty,
    /// Being spent while fighting.
    Active,
    /// Growing while logged out or idle.
    Banking,
}

/// Which of the server's lines a line was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Line {
    /// The `/offlinebonus` reply: it says the state.
    Status,
    NoneBanked,
    Disabled,
    Activated,
    Banking,
    Exhausted,
    Welcome,
    /// The bank's line: time without its state.
    Bank,
    /// The `/bonus` line: time without its state.
    Summary,
}

impl Line {
    /// Whether it is the whole answer to `/offlinebonus`.
    #[must_use]
    pub const fn answers_command(self) -> bool {
        matches!(self, Self::Status | Self::NoneBanked | Self::Disabled)
    }
}

/// A duration as the server writes it (`3h 10m`, `48m 31s`, `12s`, `5m`, `2h`): its seconds and
/// the step it is shown to.
#[must_use]
pub fn duration(text: &str) -> Option<(f64, f64)> {
    let c = DURATION.captures(text.trim())?;
    let n = |i: usize| c.get(i).and_then(|m| m.as_str().parse::<f64>().ok());
    if let (Some(h), Some(m)) = (n(1), n(2)) {
        return Some((h * 3600.0 + m * 60.0, 60.0));
    }
    if let (Some(m), Some(s)) = (n(3), n(4)) {
        return Some((m * 60.0 + s, 1.0));
    }
    let v = n(5)?;
    Some(match c.get(6)?.as_str() {
        "h" => (v * 3600.0, 3600.0),
        "m" => (v * 60.0, 60.0),
        _ => (v, 1.0),
    })
}

/// Seconds the way the server writes them.
#[must_use]
pub fn format(seconds: f64) -> String {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    // LINT-OK: a whole, non-negative count of seconds well inside u64.
    let s = seconds.max(0.0).floor() as u64;
    if s >= 3600 {
        format!("{}h {}m", s / 3600, (s % 3600) / 60)
    } else if s >= 60 {
        format!("{}m {}s", s / 60, s % 60)
    } else {
        format!("{s}s")
    }
}

/// Which of the server's lines `line` is, without reading it.
#[must_use]
pub fn kind(line: &str) -> Option<Line> {
    XpBonus::default().hear(line, 0.0)
}

/// The offline bonus as last read.
#[derive(Debug, Clone, PartialEq)]
pub struct XpBonus {
    pub state: State,
    /// The time banked at the reading, in seconds.
    pub seconds: f64,
    /// When it was read, on the interface's clock; `None` before a reading.
    pub read_at: Option<f64>,
    /// The bonus in percent (+100 is double).
    pub percent: Option<u32>,
    /// What the clock counts up to.
    pub cap: f64,
    last_remaining_only: Option<(f64, f64)>,
}

impl Default for XpBonus {
    fn default() -> Self {
        Self {
            state: State::Unknown,
            seconds: 0.0,
            read_at: None,
            percent: None,
            cap: DEFAULT_CAP,
            last_remaining_only: None,
        }
    }
}

impl XpBonus {
    /// One server line at `now`: which of the bonus's lines it was, read.
    pub fn hear(&mut self, line: &str, now: f64) -> Option<Line> {
        let line = line.trim();
        if let Some(c) = STATUS.captures(line) {
            let (s, res) = duration(&c[2])?;
            let words = &c[3];
            let st = if words.contains("BANKING") {
                State::Banking
            } else if words.contains("SPENT") || words.contains("ACTIVE") {
                State::Active
            } else if matches!(self.state, State::Active | State::Banking) {
                self.state
            } else {
                State::Unknown
            };
            self.apply(Line::Status, st, s, res, c[1].parse().ok(), now);
            return Some(Line::Status);
        }
        if NONE.is_match(line) {
            self.apply(Line::NoneBanked, State::Empty, 0.0, 1.0, None, now);
            return Some(Line::NoneBanked);
        }
        if DISABLED.is_match(line) {
            self.apply(Line::Disabled, State::Disabled, 0.0, 1.0, None, now);
            return Some(Line::Disabled);
        }
        if let Some((s, res)) = ACTIVATED.captures(line).and_then(|c| duration(&c[1])) {
            self.apply(Line::Activated, State::Active, s, res, None, now);
            return Some(Line::Activated);
        }
        if let Some((s, res)) = BANKING.captures(line).and_then(|c| duration(&c[1])) {
            self.apply(Line::Banking, State::Banking, s, res, None, now);
            return Some(Line::Banking);
        }
        if EXHAUSTED.is_match(line) {
            self.apply(Line::Exhausted, State::Empty, 0.0, 1.0, None, now);
            return Some(Line::Exhausted);
        }
        if let Some((s, res)) = WELCOME.captures(line).and_then(|c| duration(&c[2])) {
            // A login is idle, so banking, until its first kill.
            self.apply(Line::Welcome, State::Banking, s, res, None, now);
            return Some(Line::Welcome);
        }
        if let Some(c) = BANK.captures(line) {
            let (s, res) = if &c[1] == "none" {
                (0.0, 1.0)
            } else {
                duration(&c[1])?
            };
            self.remaining_only(Line::Bank, s, res, None, now);
            return Some(Line::Bank);
        }
        if SUMMARY_NONE.is_match(line) {
            self.remaining_only(Line::Summary, 0.0, 1.0, None, now);
            return Some(Line::Summary);
        }
        if let Some(c) = SUMMARY.captures(line) {
            let (s, res) = duration(&c[2])?;
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            // LINT-OK: a percent the server writes, rounded.
            let pct = c[1].parse::<f64>().ok().map(|p| p.round().max(0.0) as u32);
            self.remaining_only(Line::Summary, s, res, pct, now);
            return Some(Line::Summary);
        }
        None
    }

    /// A bank or summary reading: the time without the state, which stays, or is told from two
    /// such readings far enough apart.
    fn remaining_only(&mut self, kind: Line, s: f64, res: f64, pct: Option<u32>, now: f64) {
        let mut st = self.state;
        if s <= 0.0 {
            st = State::Empty;
        } else {
            if matches!(st, State::Empty | State::Disabled) {
                st = State::Banking;
            }
            if let Some((last, at)) = self.last_remaining_only {
                if now - at >= INFER_AFTER {
                    let delta = s - last;
                    // Down: spent. Up, or full and not draining: banking.
                    if delta <= -INFER_SECONDS {
                        st = State::Active;
                    } else if delta >= INFER_SECONDS || (st == State::Unknown && s >= self.cap) {
                        st = State::Banking;
                    }
                }
            }
        }
        if self
            .last_remaining_only
            .is_none_or(|(_, at)| now - at >= INFER_AFTER)
        {
            self.last_remaining_only = Some((s, now));
        }
        self.apply(kind, st, s, res, pct, now);
    }

    fn apply(
        &mut self,
        kind: Line,
        state: State,
        mut s: f64,
        res: f64,
        pct: Option<u32>,
        now: f64,
    ) {
        // A reading to the minute that the running clock is inside of keeps the clock's seconds.
        if state == self.state && self.read_at.is_some() && res > 1.0 && s > 0.0 {
            let e = self.remaining(now);
            if e >= s && e < s + res {
                s = e;
            }
        }
        // A line that says the state starts the two-reading comparison again.
        if !matches!(kind, Line::Bank | Line::Summary) {
            self.last_remaining_only = None;
        }
        self.state = state;
        self.seconds = s.max(0.0);
        self.cap = self.cap.max(self.seconds);
        self.read_at = Some(now);
        if let Some(p) = pct.filter(|p| *p > 0) {
            self.percent = Some(p);
        }
    }

    /// The time banked at `now`: down while spent, up while banking to the cap, never below 0.
    #[must_use]
    pub fn remaining(&self, now: f64) -> f64 {
        let Some(at) = self.read_at.filter(|at| now > *at) else {
            return self.seconds;
        };
        let elapsed = now - at;
        match self.state {
            State::Active => (self.seconds - elapsed).max(0.0),
            State::Banking => (self.seconds + elapsed).min(self.cap.max(self.seconds)),
            _ => self.seconds,
        }
    }

    /// Whether it is being spent now.
    #[must_use]
    pub fn active(&self, now: f64) -> bool {
        self.state == State::Active && self.remaining(now) > 0.0
    }

    /// Its name: "Double XP" at +100%, "XP bonus +75%" at another size, and "XP bonus" until
    /// the server has said its size.
    #[must_use]
    pub fn title(&self) -> String {
        match self.percent {
            Some(100) => "Double XP".to_owned(),
            Some(p) => format!("XP bonus +{p}%"),
            None => "XP bonus".to_owned(),
        }
    }

    /// The readout: "Double XP: 48m 31s left, being spent", "...: 3h 10m banked, idle".
    #[must_use]
    pub fn line(&self, now: f64) -> String {
        if self.read_at.is_none() {
            return "Not read yet.".to_owned();
        }
        if self.state == State::Disabled {
            return "The offline bonus is off on this server.".to_owned();
        }
        let r = self.remaining(now);
        if self.state == State::Empty || r <= 0.0 {
            return format!("{}: none banked.", self.title());
        }
        let d = format(r);
        match self.state {
            State::Active => format!("{}: {d} left, being spent.", self.title()),
            State::Banking if r >= self.cap => format!("{}: {d} banked, full.", self.title()),
            State::Banking => format!("{}: {d} banked while idle.", self.title()),
            _ => format!("{}: {d} banked.", self.title()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{duration, format, kind, Line, State, XpBonus};

    #[test]
    fn durations_read_as_the_server_writes_them() {
        assert_eq!(duration("3h 10m"), Some((11_400.0, 60.0)));
        assert_eq!(duration("37h 5m"), Some((133_500.0, 60.0)));
        assert_eq!(duration("48m 31s"), Some((2_911.0, 1.0)));
        assert_eq!(duration("12s"), Some((12.0, 1.0)));
        assert_eq!(duration("5m"), Some((300.0, 60.0)));
        assert_eq!(duration("2h"), Some((7_200.0, 3_600.0)));
        assert_eq!(duration("soon"), None);
        assert_eq!(format(11_430.0), "3h 10m");
        assert_eq!(format(2_911.0), "48m 31s");
        assert_eq!(format(9.0), "9s");
    }

    #[test]
    fn the_status_line_and_the_pushes_set_the_state_and_the_clock_runs() {
        let mut b = XpBonus::default();
        let status = "Offline experience bonus: +100% to your combat experience and Luminance for \
                      the next 48m 31s, currently being SPENT (draining while you fight).";
        assert_eq!(b.hear(status, 10.0), Some(Line::Status));
        assert_eq!(
            (b.state, b.seconds, b.percent),
            (State::Active, 2_911.0, Some(100))
        );
        assert_eq!(b.remaining(70.0), 2_851.0);
        assert_eq!(b.line(70.0), "Double XP: 47m 31s left, being spent.");
        assert!(b.active(70.0));
        let idle = "Your offline experience bonus is now idle and banking again - 3h 10m stored.";
        assert_eq!(b.hear(idle, 100.0), Some(Line::Banking));
        assert_eq!(b.remaining(160.0), 11_460.0);
        assert_eq!(
            b.hear("Your offline experience bonus is exhausted.", 200.0),
            Some(Line::Exhausted)
        );
        assert_eq!(b.line(200.0), "Double XP: none banked.");
        let welcome = "Welcome back - you were away for 9h 2m. Your offline experience bonus bank \
                       has been increased to 9h 2m.";
        assert_eq!(b.hear(welcome, 300.0), Some(Line::Welcome));
        assert_eq!((b.state, b.seconds), (State::Banking, 32_520.0));
        assert_eq!(
            b.hear(
                "The offline experience bonus is not enabled on this server.",
                400.0
            ),
            Some(Line::Disabled)
        );
        assert_eq!(b.line(400.0), "The offline bonus is off on this server.");
        assert!(Line::Status.answers_command() && !Line::Bank.answers_command());
    }

    #[test]
    fn bank_and_summary_lines_give_the_time_and_two_of_them_tell_the_state() {
        let mut b = XpBonus::default();
        assert_eq!(
            b.hear("[BANK] Offline Bonus Time: 48m 31s", 0.0),
            Some(Line::Bank)
        );
        assert_eq!(b.state, State::Unknown);
        assert_eq!(
            b.hear("[BANK] Offline Bonus Time: 47m 31s", 60.0),
            Some(Line::Bank)
        );
        assert_eq!(b.state, State::Active, "a minute less a minute later");
        assert_eq!(
            b.hear("  Offline bonus: +50% (3h 10m remaining)", 70.0),
            Some(Line::Summary)
        );
        assert_eq!(b.percent, Some(50));
        assert_eq!(b.title(), "XP bonus +50%");
        assert_eq!(
            b.hear("Offline bonus: +0% (none banked)", 80.0),
            Some(Line::Summary)
        );
        assert_eq!(b.state, State::Empty);
        assert_eq!(kind("[BANK] Offline Bonus Time: none"), Some(Line::Bank));
    }

    #[test]
    fn a_player_s_copy_is_not_read() {
        for not in [
            "Borin says, \"Your offline experience bonus is exhausted.\"",
            "You think, \"[BANK] Offline Bonus Time: 9h 0m\"",
            "Your offline experience bonus is now active - soon remaining.",
        ] {
            assert_eq!(kind(not), None, "{not}");
        }
    }
    #[test]
    fn the_bonus_is_named_by_its_size_once_the_server_has_said_it() {
        let mut b = XpBonus::default();
        assert_eq!(b.title(), "XP bonus", "not said yet");
        assert!(
            (b.cap - 43_200.0).abs() < f64::EPSILON,
            "12 hours until a reading says more"
        );
        b.percent = Some(75);
        assert_eq!(b.title(), "XP bonus +75%");
        b.percent = Some(100);
        assert_eq!(b.title(), "Double XP");
    }
}
