//! Keep Hunting While I Am Away in the client: its settings file, when the components run out,
//! how a journey back went, and the While You Were Away report once a run ends.
//!
//! The character's `[keep_hunting]` table (what earlier layouts would have kept in
//! `keep-hunting.toml`) holds what to do after a death, the logout after a stop, the stops of its
//! own and Start Macro On Login. An older file's `deaths`, `within_minutes` and `hours` are passed
//! over: its stops are `stop_after_deaths` and `stop_after_hours`.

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
    /// Rebuff, go back and take the corpse back (Travel Back To My Corpse).
    GoBack,
    /// Leave the corpse, going back only with Keep Hunting.
    #[default]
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
            Self::GoBack => "Rebuff and return to recover items from the corpse",
            Self::LeaveCorpse => {
                "Rebuff and return to the location of death without recovering items"
            }
            Self::Stop => "Stop",
        }
    }
}

/// The most deaths in an hour, and hours, the two limits take.
pub const DEATHS_MOST: u32 = 50;
pub const HOURS_MOST: u32 = 168;

/// The Staying Safe settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StaySafe {
    pub after_death: AfterDeath,
    /// Log out this many minutes after a stop the player didn't ask for; 0 stays in the world.
    pub log_out_minutes: u32,
    /// The macro runs at login (RynthAi's Start Macro On Login); off, it comes back paused.
    pub start_on_login: bool,
    /// That log out closes the game too (RynthAi's Leave Game On Death: Exit the game).
    pub close_game: bool,
    /// Walk back out of lava and acid.
    pub escape_hazards: bool,
    /// Running out of spell components stops the run.
    pub components_stop: bool,
    /// A full pack with nowhere to sell stops the run; off, only looting stops.
    pub pack_full_stops: bool,
    /// This many deaths in an hour stop the run; 0 stops for none.
    pub stop_after_deaths: u32,
    /// A run this many hours long stops; 0 has no limit.
    pub stop_after_hours: u32,
}

impl Default for StaySafe {
    fn default() -> Self {
        Self {
            after_death: AfterDeath::LeaveCorpse,
            log_out_minutes: 0,
            start_on_login: false,
            close_game: false,
            escape_hazards: true,
            components_stop: false,
            pack_full_stops: false,
            stop_after_deaths: 0,
            stop_after_hours: 0,
        }
    }
}

impl StaySafe {
    /// With another choice after a death. Leaving the game goes with stopping on a death, so it
    /// ends with it.
    #[must_use]
    pub fn after_death(self, choice: AfterDeath) -> Self {
        let leaves = choice == AfterDeath::Stop || self.after_death != AfterDeath::Stop;
        Self {
            after_death: choice,
            log_out_minutes: if leaves { self.log_out_minutes } else { 0 },
            close_game: leaves && self.close_game,
            ..self
        }
    }

    /// The watchdog's limits.
    #[must_use]
    pub fn limits(&self) -> Limits {
        Limits {
            on_death: self.after_death == AfterDeath::Stop,
            deaths: self.stop_after_deaths,
            deaths_within: Duration::from_secs(3600),
            session: (self.stop_after_hours > 0)
                .then(|| Duration::from_secs(u64::from(self.stop_after_hours) * 3600)),
            log_out_after: (self.log_out_minutes > 0)
                .then(|| Duration::from_secs(u64::from(self.log_out_minutes) * 60)),
            components_stop: self.components_stop,
            pack_full_stops: self.pack_full_stops,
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
        let mut at = Vec::new();
        match (self.after_death, self.stop_after_deaths) {
            (AfterDeath::Stop, _) => at.push("after a death".to_owned()),
            (_, 0) => {}
            (_, 1) => at.push("after a death in an hour".to_owned()),
            (_, n) => at.push(format!("after {n} deaths in an hour")),
        }
        match self.stop_after_hours {
            0 => {}
            1 => at.push("after an hour".to_owned()),
            n => at.push(format!("after {n} hours")),
        }
        if self.pack_full_stops {
            at.push("with a full pack and nowhere to sell".to_owned());
        }
        if at.is_empty() {
            return "Stops when you stop it.".to_owned();
        }
        format!("Stops {}, or when you stop it.", at.join(", "))
    }

    /// What it does after a stop, in a sentence.
    #[must_use]
    pub fn then_line(&self) -> String {
        let leaves = if self.close_game {
            "Closes the game"
        } else {
            "Logs out"
        };
        match self.log_out_minutes {
            0 => "Stays where it stopped, at peace.".to_owned(),
            1 => format!("{leaves} a minute after it stops."),
            m => format!("{leaves} {m} minutes after it stops."),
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
    if let Some(v) = int("log_out_minutes", 0, 240) {
        s.log_out_minutes = v;
    }
    if let Some(v) = int("stop_after_deaths", 0, i64::from(DEATHS_MOST)) {
        s.stop_after_deaths = v;
    }
    if let Some(v) = int("stop_after_hours", 0, i64::from(HOURS_MOST)) {
        s.stop_after_hours = v;
    }
    for (key, on) in [
        ("start_on_login", &mut s.start_on_login),
        ("close_game", &mut s.close_game),
        ("escape_hazards", &mut s.escape_hazards),
        ("components_stop", &mut s.components_stop),
        ("pack_full_stops", &mut s.pack_full_stops),
    ] {
        if let Some(b) = doc.get(key).and_then(toml::Value::as_bool) {
            *on = b;
        }
    }
    (s, why)
}

/// `keep-hunting.toml` as written.
#[must_use]
pub fn stay_safe_toml(s: &StaySafe) -> String {
    let mut doc = toml::Table::new();
    doc.insert("after_death".into(), s.after_death.key().into());
    doc.insert(
        "log_out_minutes".into(),
        i64::from(s.log_out_minutes).into(),
    );
    doc.insert("start_on_login".into(), s.start_on_login.into());
    doc.insert("close_game".into(), s.close_game.into());
    doc.insert("escape_hazards".into(), s.escape_hazards.into());
    doc.insert("components_stop".into(), s.components_stop.into());
    doc.insert("pack_full_stops".into(), s.pack_full_stops.into());
    doc.insert(
        "stop_after_deaths".into(),
        i64::from(s.stop_after_deaths).into(),
    );
    doc.insert(
        "stop_after_hours".into(),
        i64::from(s.stop_after_hours).into(),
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
    /// automation runs and the character needs components to cast. One its spells no longer take
    /// (a focus picked up) has not run out.
    pub fn components_out(&mut self, c: &Character, running: bool) -> bool {
        if !running || !c.components_required {
            self.carried = None;
            return false;
        }
        let at_start = self.carried.get_or_insert_with(|| c.components.clone());
        at_start
            .iter()
            .any(|(id, n)| *n > 0 && c.components.get(id) == Some(&0))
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
            log_out_minutes: 10,
            start_on_login: true,
            close_game: true,
            escape_hazards: false,
            components_stop: false,
            pack_full_stops: true,
            stop_after_deaths: 4,
            stop_after_hours: 12,
        };
        assert_eq!(stay_safe(&stay_safe_toml(&s)), (s, None));
        // An older file's death count and hours are passed over.
        let (s, why) = stay_safe("after_death = \"sleep\"\ndeaths = 5\nhours = 2\n");
        assert_eq!(s, StaySafe::default());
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
        c.components = [(1, 5), (2, 3)].into_iter().collect();
        assert!(!host.components_out(&c, false));
        assert!(!host.components_out(&c, true));
        c.components.remove(&2);
        assert!(!host.components_out(&c, true), "no spell takes the second");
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
        assert!(!l.on_death);
        assert_eq!((l.deaths, l.session), (0, None), "none until one is set");
        assert_eq!(l.deaths_within, Duration::from_secs(3600));
        assert_eq!(l.log_out_after, None);
        assert!(!s.away().corpse, "off until it is set, as in RynthAi");
        let limited = StaySafe {
            stop_after_deaths: 5,
            stop_after_hours: 2,
            ..s
        };
        assert_eq!(limited.limits().deaths, 5);
        assert_eq!(
            limited.limits().session,
            Some(Duration::from_secs(2 * 3600))
        );
        assert_eq!(
            limited.stop_line(),
            "Stops after 5 deaths in an hour, after 2 hours, or when you stop it."
        );
        let free = StaySafe {
            stop_after_deaths: 0,
            stop_after_hours: 0,
            ..s
        };
        assert_eq!((free.limits().deaths, free.limits().session), (0, None));
        assert_eq!(free.stop_line(), "Stops when you stop it.");
        assert_eq!(s.then_line(), "Stays where it stopped, at peace.");
        let stop = StaySafe {
            after_death: AfterDeath::Stop,
            log_out_minutes: 5,
            ..free
        };
        assert!(stop.limits().on_death);
        assert_eq!(stop.limits().log_out_after, Some(Duration::from_secs(300)));
        assert_eq!(
            stop.stop_line(),
            "Stops after a death, or when you stop it."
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
