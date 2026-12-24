//! The watchdog: a check every second that can stop the run and that the controller can't stop.
//! It watches each running activity's progress, steps in when there is none (try again, get
//! unstuck, go back to the last good place, recall, stop), and stops the run on the hard limits.

use std::collections::{BTreeSet, VecDeque};
use std::time::Duration;

use crate::activity::Signal;
use crate::world::{Observation, Place};

/// How often the watchdog looks.
pub const CHECK_EVERY: Duration = Duration::from_secs(1);
/// How far the character must go for the watchdog to count it as moving, in metres.
pub const MOVED_METRES: f32 = 0.5;

/// The watchdog's limits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Limits {
    /// The first death stops the run (RynthAi's Stop Macro On Death).
    pub on_death: bool,
    /// This many deaths within [`Self::deaths_within`] stop the run.
    pub deaths: u32,
    pub deaths_within: Duration,
    /// The player's own limit on a run.
    pub session: Option<Duration>,
    /// Lagging this long stops the run.
    pub lag: Duration,
    /// Every feature that is on waiting this long for the player to come back to the keyboard
    /// ends the run.
    pub away: Duration,
    /// After a stop the player didn't ask for, log out this long later.
    pub log_out_after: Option<Duration>,
    /// A full pack with Auto-Sell off or refused stops the run; otherwise only looting stops.
    pub pack_full_stops: bool,
    /// Running out of spell components stops the run: the game refusing a cast for missing
    /// components [`NO_COMPONENTS_STOP`] times within [`NO_COMPONENTS_WITHIN`]
    /// (RynthAiPlugin.Safety.cs, StopMacroOnNoComponents), or a component carried at the start
    /// running out.
    pub components_stop: bool,
}

/// How many refusals for missing components stop the run, and within how long.
pub const NO_COMPONENTS_STOP: usize = 3;
pub const NO_COMPONENTS_WITHIN: Duration = Duration::from_secs(60);

// RynthAi's Safety settings are all off until the player turns them on.
impl Default for Limits {
    fn default() -> Self {
        Self {
            on_death: false,
            deaths: 0,
            deaths_within: Duration::from_secs(3600),
            session: None,
            lag: Duration::from_secs(60),
            away: Duration::from_secs(30 * 60),
            log_out_after: None,
            pack_full_stops: false,
            components_stop: false,
        }
    }
}

/// Why the watchdog stopped the run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HardStop {
    /// The first death, with Stop Macro On Death.
    Died,
    /// The player's own limit of deaths.
    Deaths {
        count: u32,
        within: Duration,
    },
    /// The player's own limit.
    SessionLimit(Duration),
    /// The server's `max_session_hours`.
    ServerSessionLimit(u32),
    /// Every feature that was on waited this long for the player.
    Away(Duration),
    PackFull,
    ComponentsOut,
    Lag(Duration),
    Disconnected,
    /// An activity made no progress through every step of the ladder.
    NoProgress {
        activity: String,
    },
}

impl HardStop {
    /// The line the player reads.
    #[must_use]
    pub fn sentence(&self) -> String {
        match self {
            Self::Died => "Automation stopped because you died (Stop Macro On Death).".to_owned(),
            Self::Deaths { count, within } => format!(
                "Automation stopped because you died {} within {} (Stop Macro After Deaths).",
                if *count == 1 { "once".to_owned() } else { format!("{count} times") },
                spoken(*within)
            ),
            Self::SessionLimit(d) => format!(
                "Automation stopped because it reached your limit of {} (Stop Macro After Hours).",
                spoken(*d)
            ),
            Self::ServerSessionLimit(1) => {
                "Automation stopped because this server allows it for at most 1 hour at a time."
                    .to_owned()
            }
            Self::ServerSessionLimit(h) => format!(
                "Automation stopped because this server allows it for at most {h} hours at a time."
            ),
            Self::Away(d) => format!(
                "Automation stopped because you were away from the keyboard for {}.",
                spoken(*d)
            ),
            Self::PackFull => {
                "Automation stopped because your pack is full and Auto-Sell is off or not allowed here."
                    .to_owned()
            }
            Self::ComponentsOut => {
                "Automation stopped because you ran out of spell components.".to_owned()
            }
            Self::Lag(d) => format!(
                "Automation stopped because the game lagged for {}.",
                spoken(*d)
            ),
            Self::Disconnected => {
                "Automation stopped because you were disconnected.".to_owned()
            }
            Self::NoProgress { activity } => format!(
                "Automation stopped because {activity} made no progress after every way of getting it going again."
            ),
        }
    }

    /// The line at the next login, when the run comes back paused after this stop.
    #[must_use]
    pub fn paused_line(&self) -> String {
        let after = match self {
            Self::Died => "it stopped when you died (Stop Macro On Death)".to_owned(),
            Self::Deaths { count: 1, within } => format!(
                "it stopped after a death in {} (Stop Macro After Deaths)",
                spoken(*within)
            ),
            Self::Deaths { count, within } => format!(
                "it stopped after {count} deaths in {} (Stop Macro After Deaths)",
                spoken(*within)
            ),
            Self::SessionLimit(d) => format!(
                "it stopped at your limit of {} (Stop Macro After Hours)",
                spoken(*d)
            ),
            Self::ServerSessionLimit(1) => {
                "it stopped at this server's limit of 1 hour at a time".to_owned()
            }
            Self::ServerSessionLimit(h) => {
                format!("it stopped at this server's limit of {h} hours at a time")
            }
            Self::Away(d) => format!(
                "it stopped after you were away from the keyboard for {}",
                spoken(*d)
            ),
            Self::PackFull => {
                "it stopped when your pack was full and Auto-Sell couldn't run".to_owned()
            }
            Self::ComponentsOut => "it stopped when you ran out of spell components".to_owned(),
            Self::Lag(d) => format!("it stopped after the game lagged for {}", spoken(*d)),
            Self::Disconnected => "it stopped when you were disconnected".to_owned(),
            Self::NoProgress { activity } => format!(
                "it stopped when {activity} made no progress after every way of getting it going again"
            ),
        };
        format!("Automation is paused because {after}.")
    }
}

/// A length of time as the player reads it: "an hour", "10 minutes", "45 seconds".
#[must_use]
pub fn spoken(d: Duration) -> String {
    let s = d.as_secs();
    let (n, one, many) = if s >= 3600 && s.is_multiple_of(3600) {
        (s / 3600, "an hour", "hours")
    } else if s >= 60 && s.is_multiple_of(60) {
        (s / 60, "a minute", "minutes")
    } else {
        (s, "a second", "seconds")
    };
    if n == 1 {
        one.to_owned()
    } else {
        format!("{n} {many}")
    }
}

/// A step of the ladder taken when an activity makes no progress.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Escalation {
    Retry,
    Unstick,
    LastGoodPlace,
    Recall,
    Stop,
}

impl Escalation {
    /// What the log says it does.
    #[must_use]
    pub const fn doing(self) -> &'static str {
        match self {
            Self::Retry => "trying again",
            Self::Unstick => "backing up, turning and jumping to get unstuck",
            Self::LastGoodPlace => "going back to the last place it made progress",
            Self::Recall => "recalling",
            Self::Stop => "stopping",
        }
    }
}

/// The running activity, as the watchdog sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Running {
    pub id: String,
    pub name: String,
    pub signals: Vec<Signal>,
    pub stall_after: Duration,
    /// Whether its feature may recall (its movement is allowed).
    pub may_recall: bool,
}

/// What the controller shows the watchdog each check.
#[derive(Debug, Clone, Copy)]
pub struct Watch<'a> {
    pub now: Duration,
    pub world: &'a Observation,
    /// Signals the world reported since the last check.
    pub signals: &'a BTreeSet<Signal>,
    /// When the run began; `None` when nothing is on.
    pub run_started: Option<Duration>,
    /// The activity running now (not paused, held or waiting on the player).
    pub running: Option<&'a Running>,
    /// The server's `max_session_hours` (0: none).
    pub max_session_hours: u32,
    /// Auto-Loot is on (it needs room in the pack).
    pub needs_pack_room: bool,
    /// Auto-Sell is on and allowed.
    pub vendor_trip: bool,
    /// Since when every feature that is on has waited for the player to come back.
    pub away_since: Option<Duration>,
}

/// The watchdog's verdict.
#[derive(Debug, Clone, PartialEq)]
pub enum Verdict {
    Fine,
    Escalate {
        step: Escalation,
        activity: String,
        place: Option<Place>,
        stalled_for: Duration,
    },
    Stop(HardStop),
}

/// The watchdog.
#[derive(Debug, Default)]
pub struct Watchdog {
    pub limits: Limits,
    last_check: Option<Duration>,
    deaths_seen: u32,
    deaths: VecDeque<Duration>,
    position: Option<Place>,
    experience: (u64, u64),
    tracked: Option<String>,
    last_progress: Duration,
    ladder: Option<Escalation>,
    last_good: Option<Place>,
    /// When the game refused casts for missing components lately.
    no_components: VecDeque<Duration>,
}

impl Watchdog {
    #[must_use]
    pub fn new(limits: Limits) -> Self {
        Self {
            limits,
            ..Self::default()
        }
    }

    /// Count on from what `old` counted in the run.
    pub(crate) fn go_on_from(&mut self, old: &Self) {
        self.last_check = old.last_check;
        self.deaths_seen = old.deaths_seen;
        self.deaths.clone_from(&old.deaths);
        self.no_components.clone_from(&old.no_components);
    }

    /// The game refused a cast for missing components at `now` (RynthAi's OnNoComponentsChat).
    pub fn no_components(&mut self, now: Duration) {
        self.no_components.push_back(now);
        while self.no_components.len() > NO_COMPONENTS_STOP {
            self.no_components.pop_front();
        }
    }

    /// Whether a check is due at `now`.
    #[must_use]
    pub fn due(&self, now: Duration) -> bool {
        self.last_check
            .is_none_or(|t| now.saturating_sub(t) >= CHECK_EVERY)
    }

    /// The last place an activity made progress.
    #[must_use]
    pub fn last_good_place(&self) -> Option<Place> {
        self.last_good
    }

    /// The step of the ladder last taken for the running activity.
    #[must_use]
    pub fn ladder(&self) -> Option<Escalation> {
        self.ladder
    }

    /// The check.
    pub fn check(&mut self, w: &Watch<'_>) -> Verdict {
        let now = w.now;
        let first = self.last_check.replace(now).is_none();
        let obs = w.world;
        // Deaths count only while a run is on: earlier ones (and a new login's count) are not.
        if first || w.run_started.is_none() || obs.deaths < self.deaths_seen {
            self.deaths_seen = obs.deaths;
            self.deaths.clear();
        }
        for _ in self.deaths_seen..obs.deaths {
            self.deaths.push_back(now);
        }
        self.deaths_seen = obs.deaths;
        let floor = now
            .saturating_sub(self.limits.deaths_within)
            .max(w.run_started.unwrap_or(now));
        while self.deaths.front().is_some_and(|t| *t < floor) {
            self.deaths.pop_front();
        }
        // Progress the world shows by its fields.
        let mut seen = w.signals.clone();
        if let (Some(p), Some(old)) = (obs.position, self.position) {
            if p.moved_from(&old, MOVED_METRES) {
                seen.insert(Signal::Moved);
            }
        }
        if obs.experience > self.experience.0 || obs.luminance > self.experience.1 {
            seen.insert(Signal::Experience);
        }
        if obs.position.is_some() {
            self.position = obs.position;
        }
        self.experience = (obs.experience, obs.luminance);

        let Some(started) = w.run_started else {
            self.forget_progress();
            return Verdict::Fine;
        };
        if let Some(stop) = self.hard_stop(w, started) {
            self.forget_progress();
            // Counted anew for the next run, as RynthAi clears them at its stop.
            self.no_components.clear();
            return Verdict::Stop(stop);
        }
        let Some(r) = w.running else {
            self.forget_progress();
            return Verdict::Fine;
        };
        if self.tracked.as_deref() != Some(r.id.as_str()) {
            self.tracked = Some(r.id.clone());
            self.last_progress = now;
            self.ladder = None;
        }
        if r.signals.iter().any(|s| seen.contains(s)) {
            self.last_progress = now;
            self.ladder = None;
            if obs.position.is_some() {
                self.last_good = obs.position;
            }
            return Verdict::Fine;
        }
        // One that waits by its nature has its minute from when it stops waiting.
        if r.signals.is_empty() {
            self.last_progress = now;
            self.ladder = None;
            return Verdict::Fine;
        }
        let stalled_for = now.saturating_sub(self.last_progress);
        if stalled_for < r.stall_after {
            return Verdict::Fine;
        }
        let step = self.next_step(r);
        self.ladder = Some(step);
        self.last_progress = now;
        if step == Escalation::Stop {
            self.forget_progress();
            return Verdict::Stop(HardStop::NoProgress {
                activity: r.name.clone(),
            });
        }
        Verdict::Escalate {
            step,
            activity: r.name.clone(),
            place: (step == Escalation::LastGoodPlace)
                .then_some(self.last_good)
                .flatten(),
            stalled_for,
        }
    }

    fn next_step(&self, r: &Running) -> Escalation {
        use Escalation::{LastGoodPlace, Recall, Retry, Stop, Unstick};
        let after = |s: Escalation| match s {
            Retry => Unstick,
            Unstick => LastGoodPlace,
            LastGoodPlace => Recall,
            Recall | Stop => Stop,
        };
        let mut step = self.ladder.map_or(Retry, after);
        // Steps that can't be taken are passed over.
        loop {
            step = match step {
                LastGoodPlace if self.last_good.is_none() => after(step),
                Recall if !r.may_recall => after(step),
                _ => return step,
            };
        }
    }

    fn forget_progress(&mut self) {
        self.tracked = None;
        self.ladder = None;
    }

    fn hard_stop(&self, w: &Watch<'_>, started: Duration) -> Option<HardStop> {
        let obs = w.world;
        let ran = w.now.saturating_sub(started);
        if !obs.connected {
            return Some(HardStop::Disconnected);
        }
        if obs.lagging_for >= self.limits.lag {
            return Some(HardStop::Lag(self.limits.lag));
        }
        let deaths = u32::try_from(self.deaths.len()).unwrap_or(u32::MAX);
        if self.limits.on_death && deaths > 0 {
            return Some(HardStop::Died);
        }
        if self.limits.deaths > 0 && deaths >= self.limits.deaths {
            return Some(HardStop::Deaths {
                count: deaths,
                within: self.limits.deaths_within,
            });
        }
        if let Some(limit) = self.limits.session.filter(|l| ran >= *l) {
            return Some(HardStop::SessionLimit(limit));
        }
        let hours = w.max_session_hours;
        if hours > 0 && ran >= Duration::from_secs(u64::from(hours) * 3600) {
            return Some(HardStop::ServerSessionLimit(hours));
        }
        if obs.pack_full && w.needs_pack_room && !w.vendor_trip && self.limits.pack_full_stops {
            return Some(HardStop::PackFull);
        }
        let refused = self.no_components.len() >= NO_COMPONENTS_STOP
            && self
                .no_components
                .front()
                .is_some_and(|t| w.now.saturating_sub(*t) <= NO_COMPONENTS_WITHIN);
        if (obs.components_out || refused) && self.limits.components_stop {
            return Some(HardStop::ComponentsOut);
        }
        if w.away_since
            .is_some_and(|t| w.now.saturating_sub(t) >= self.limits.away)
        {
            return Some(HardStop::Away(self.limits.away));
        }
        None
    }
}
