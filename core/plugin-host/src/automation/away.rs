//! Keep Hunting While I Am Away in the client: its settings file, when the components run out,
//! how a journey back went, and the While You Were Away report once a run ends.
//!
//! The character's `[keep_hunting]` table (what earlier layouts would have kept in
//! `keep-hunting.toml`) holds what the Auto-Combat tab's Staying Safe section sets: what to do
//! after a death, how many deaths in how long stop the run, the player's own limit in hours and the
//! logout after a stop.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use pyreal_automation::{AwayReport, AwaySettings, Character, Journey, Limits};
use pyreal_plugin_api::Value;

/// The settings' file name, whose table the character's settings keep them in.
pub const FILE: &str = "keep-hunting.toml";

/// What happens after a death.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AfterDeath {
    /// Rebuff, go back and take the corpse back.
    #[default]
    GoBack,
    /// Rebuff and go back, leaving the corpse.
    LeaveCorpse,
    /// End the run.
    Stop,
}

impl AfterDeath {
    pub const ALL: [Self; 3] = [Self::GoBack, Self::LeaveCorpse, Self::Stop];

    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::GoBack => "go_back",
            Self::LeaveCorpse => "leave_corpse",
            Self::Stop => "stop",
        }
    }

    /// What the Staying Safe section says of it.
    #[must_use]
    pub const fn words(self) -> &'static str {
        match self {
            Self::GoBack => "Rebuff, go back and take the corpse back",
            Self::LeaveCorpse => "Rebuff and go back, leaving the corpse",
            Self::Stop => "Stop",
        }
    }
}

/// The Staying Safe section's settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StaySafe {
    pub after_death: AfterDeath,
    /// This many deaths within `within_minutes` stop the run.
    pub deaths: u32,
    pub within_minutes: u32,
    /// The player's own limit on a run, in hours; 0 for none.
    pub hours: u32,
    /// Log out this many minutes after a stop the player didn't ask for; 0 stays in the world.
    pub log_out_minutes: u32,
}

impl Default for StaySafe {
    fn default() -> Self {
        Self {
            after_death: AfterDeath::GoBack,
            deaths: 3,
            within_minutes: 60,
            hours: 8,
            log_out_minutes: 0,
        }
    }
}

impl StaySafe {
    /// The watchdog's limits.
    #[must_use]
    pub fn limits(&self) -> Limits {
        Limits {
            deaths: if self.after_death == AfterDeath::Stop {
                1
            } else {
                self.deaths.max(1)
            },
            deaths_within: Duration::from_secs(u64::from(self.within_minutes.max(1)) * 60),
            session: (self.hours > 0).then(|| Duration::from_secs(u64::from(self.hours) * 3600)),
            log_out_after: (self.log_out_minutes > 0)
                .then(|| Duration::from_secs(u64::from(self.log_out_minutes) * 60)),
            ..Limits::default()
        }
    }

    /// Keep Hunting's own settings.
    #[must_use]
    pub fn away(&self) -> AwaySettings {
        AwaySettings {
            corpse: self.after_death == AfterDeath::GoBack,
            ..AwaySettings::default()
        }
    }

    /// When it stops, in a sentence.
    #[must_use]
    pub fn stop_line(&self) -> String {
        let deaths = match (self.after_death, self.deaths) {
            (AfterDeath::Stop, _) | (_, 1) => "a death".to_owned(),
            (_, n) => format!("{n} deaths"),
        };
        let within = match self.within_minutes {
            _ if self.after_death == AfterDeath::Stop => String::new(),
            60 => " in an hour".to_owned(),
            m => format!(" in {m} minutes"),
        };
        let hours = match self.hours {
            0 => String::new(),
            1 => ", after an hour".to_owned(),
            h => format!(", after {h} hours"),
        };
        format!(
            "After {deaths}{within}, a full pack with nowhere to sell{hours}, or when you stop it."
        )
    }

    /// What it does after a stop, in a sentence.
    #[must_use]
    pub fn then_line(&self) -> String {
        match self.log_out_minutes {
            0 => "Stays where it stopped, at peace.".to_owned(),
            1 => "Logs out a minute after it stops.".to_owned(),
            m => format!("Logs out {m} minutes after it stops."),
        }
    }
}

/// `keep-hunting.toml` read; what was wrong with it, if anything.
#[must_use]
pub fn stay_safe(text: &str) -> (StaySafe, Option<String>) {
    let mut s = StaySafe::default();
    let doc: toml::Table = match text.parse() {
        Ok(d) => d,
        Err(e) => return (s, Some(format!("{FILE} could not be read: {e}"))),
    };
    let int = |k: &str, lo: i64, hi: i64| {
        doc.get(k)
            .and_then(toml::Value::as_integer)
            .map(|v| u32::try_from(v.clamp(lo, hi)).unwrap_or(0))
    };
    let mut why = None;
    if let Some(v) = doc.get("after_death").and_then(toml::Value::as_str) {
        match AfterDeath::ALL.into_iter().find(|a| a.key() == v) {
            Some(a) => s.after_death = a,
            None => why = Some(format!("{FILE}: after_death {v:?} is not one it knows.")),
        }
    }
    if let Some(v) = int("deaths", 1, 20) {
        s.deaths = v;
    }
    if let Some(v) = int("within_minutes", 5, 24 * 60) {
        s.within_minutes = v;
    }
    if let Some(v) = int("hours", 0, 72) {
        s.hours = v;
    }
    if let Some(v) = int("log_out_minutes", 0, 240) {
        s.log_out_minutes = v;
    }
    (s, why)
}

/// `keep-hunting.toml` as written.
#[must_use]
pub fn stay_safe_toml(s: &StaySafe) -> String {
    let mut doc = toml::Table::new();
    doc.insert("after_death".into(), s.after_death.key().into());
    doc.insert("deaths".into(), i64::from(s.deaths).into());
    doc.insert("within_minutes".into(), i64::from(s.within_minutes).into());
    doc.insert("hours".into(), i64::from(s.hours).into());
    doc.insert(
        "log_out_minutes".into(),
        i64::from(s.log_out_minutes).into(),
    );
    doc.to_string()
}

/// A journey's stats from the travel's answer.
#[must_use]
pub fn journey_of(v: &Value) -> Journey {
    let n = |k: &str| v.get(k).as_f64().unwrap_or(0.0);
    let count =
        |k: &str| u32::try_from(pyreal_primitives::num::to_i32_f64(n(k).round())).unwrap_or(0);
    Journey {
        portals: count("portals"),
        recalls: count("recalls"),
        walked: n("walked"),
        seconds: n("seconds"),
    }
}

/// The client's share of Keep Hunting.
#[derive(Debug, Default)]
pub struct AwayHost {
    pub stay_safe: StaySafe,
    /// The components carried when the run began.
    carried: Option<BTreeMap<u32, u32>>,
    /// Keep Hunting was on at the last frame.
    was_on: bool,
    /// The report of a run that just ended, for the interface to show.
    report: Option<AwayReport>,
}

impl AwayHost {
    /// With the character's Staying Safe settings.
    #[must_use]
    pub fn new(stay_safe: StaySafe) -> Self {
        Self {
            stay_safe,
            ..Self::default()
        }
    }

    /// Whether a component the character carried when the run began has run out, while
    /// automation runs and the character needs components to cast.
    pub fn components_out(&mut self, c: &Character, running: bool) -> bool {
        if !running || !c.components_required {
            self.carried = None;
            return false;
        }
        let at_start = self.carried.get_or_insert_with(|| c.components.clone());
        at_start
            .iter()
            .any(|(id, n)| *n > 0 && c.components.get(id).copied().unwrap_or(0) == 0)
    }

    /// Note whether Keep Hunting is on this frame; when a run of it has just ended in a stop the
    /// player didn't ask for, the report is read from `log` (or the files under `settings`).
    pub fn follow(
        &mut self,
        on: bool,
        settings: Option<&Path>,
        character: &str,
        log: &pyreal_automation::Log,
    ) {
        let ended = self.was_on && !on;
        self.was_on = on;
        if !ended {
            return;
        }
        let r = report(settings, character, log);
        let by_player = r
            .as_ref()
            .and_then(AwayReport::why)
            .is_some_and(|w| w == "you stopped it");
        if !by_player {
            self.report = r;
        }
    }

    /// The report of a run that just ended, once.
    pub fn take_report(&mut self) -> Option<AwayReport> {
        self.report.take()
    }
}

/// The last run's report: from the character's files where there is a settings folder, else from
/// the session's log.
#[must_use]
pub fn report(
    settings: Option<&Path>,
    character: &str,
    log: &pyreal_automation::Log,
) -> Option<AwayReport> {
    settings
        .and_then(|d| AwayReport::from_files(d, character))
        .or_else(|| {
            let lines: Vec<_> = log.lines().cloned().collect();
            AwayReport::read(&lines, Some(log.crash_record()))
        })
}

#[cfg(test)]
mod tests {
    use super::{stay_safe, stay_safe_toml, AfterDeath, StaySafe};
    use std::time::Duration;

    #[test]
    fn keep_hunting_toml_reads_every_setting_writes_them_back_and_keeps_numbers_in_bounds() {
        let s = StaySafe {
            after_death: AfterDeath::LeaveCorpse,
            deaths: 5,
            within_minutes: 90,
            hours: 6,
            log_out_minutes: 10,
        };
        assert_eq!(stay_safe(&stay_safe_toml(&s)), (s, None));
        let (s, why) = stay_safe("after_death = \"sleep\"\ndeaths = 500\nhours = -3\n");
        assert_eq!(s.deaths, 20);
        assert_eq!(s.hours, 0);
        assert_eq!(s.after_death, AfterDeath::GoBack);
        assert!(why.is_some_and(|w| w.contains("sleep")));
        assert!(stay_safe("deaths = [").1.is_some());
    }

    #[test]
    fn a_component_carried_at_the_start_that_runs_out_is_components_out() {
        let mut host = super::AwayHost::default();
        let mut c = pyreal_automation::Character {
            components_required: true,
            components: [(1, 5), (2, 3)].into_iter().collect(),
            ..pyreal_automation::Character::default()
        };
        assert!(!host.components_out(&c, true), "the start is noted");
        c.components.insert(2, 1);
        assert!(!host.components_out(&c, true));
        c.components.insert(2, 0);
        assert!(host.components_out(&c, true), "the second ran out");
        assert!(!host.components_out(&c, false), "nothing runs");
        assert!(
            !host.components_out(&c, true),
            "a new run starts from what it has"
        );
        c.components_required = false;
        c.components.insert(1, 0);
        assert!(!host.components_out(&c, true), "a world that needs none");
    }

    #[test]
    fn a_run_that_ends_without_the_player_hands_over_its_report_once() {
        use pyreal_automation::{LineKind, Log, LogLine, WallTime};
        let at = |s: u64| WallTime {
            unix_ms: 1_796_040_000_000 + s * 1000,
            utc_offset_secs: 0,
        };
        for (stop, kind, shown) in [
            (
                "Automation stopped because you were disconnected.",
                LineKind::Stop,
                true,
            ),
            ("Stopped by you.", LineKind::Stop, false),
            (
                "Keep Hunting While I Am Away was turned off.",
                LineKind::Note,
                false,
            ),
        ] {
            let mut log = Log::in_memory();
            log.push(LogLine::new(
                at(0),
                LineKind::Note,
                "Keep Hunting While I Am Away was turned on.",
            ));
            let mut host = super::AwayHost::default();
            host.follow(true, None, "Alba", &log);
            assert!(host.take_report().is_none(), "still running");
            log.push(LogLine::new(at(600), kind, stop));
            host.follow(false, None, "Alba", &log);
            assert_eq!(host.take_report().is_some(), shown, "{stop}");
            assert!(host.take_report().is_none(), "once");
            host.follow(false, None, "Alba", &log);
            assert!(host.take_report().is_none(), "not again while off");
        }
    }

    #[test]
    fn the_settings_make_the_watchdogs_limits_and_the_sections_lines() {
        let s = StaySafe::default();
        let l = s.limits();
        assert_eq!(l.deaths, 3);
        assert_eq!(l.deaths_within, Duration::from_secs(3600));
        assert_eq!(l.session, Some(Duration::from_secs(8 * 3600)));
        assert_eq!(l.log_out_after, None);
        assert!(s.away().corpse);
        assert_eq!(
            s.stop_line(),
            "After 3 deaths in an hour, a full pack with nowhere to sell, after 8 hours, or when you stop it."
        );
        assert_eq!(s.then_line(), "Stays where it stopped, at peace.");
        let stop = StaySafe {
            after_death: AfterDeath::Stop,
            hours: 0,
            log_out_minutes: 5,
            ..s
        };
        assert_eq!(stop.limits().deaths, 1);
        assert_eq!(stop.limits().session, None);
        assert_eq!(stop.limits().log_out_after, Some(Duration::from_secs(300)));
        assert_eq!(
            stop.stop_line(),
            "After a death, a full pack with nowhere to sell, or when you stop it."
        );
        assert_eq!(stop.then_line(), "Logs out 5 minutes after it stops.");
        assert!(
            !StaySafe {
                after_death: AfterDeath::LeaveCorpse,
                ..s
            }
            .away()
            .corpse
        );
    }
}
