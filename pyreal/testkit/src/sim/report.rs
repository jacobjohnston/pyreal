//! What a simulated run measures as it goes, and the report it ends with: kills and deaths, heal
//! latency, the longest stall, the time held for the player, items sold and kept, rooms covered,
//! every automation log line with its sim time, and the scenario's checks.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use pyreal_client_model::Request;
use pyreal_primitives::Position;

use super::world::Happening;

/// The automation log's time of day at sim time 0: 2026-11-30 22:00:00 UTC.
pub const WALL_START_MS: u64 = 1_796_076_000_000;

/// One automation log line, at its sim time in seconds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Logged {
    pub at_ms: u64,
    pub kind: &'static str,
    pub text: String,
}

impl Logged {
    #[must_use]
    pub fn at(&self) -> f64 {
        #[allow(clippy::cast_precision_loss)]
        let s = self.at_ms as f64 / 1000.0;
        s
    }
}

/// The character and the fight at one step, for [`Metrics::observe`].
#[derive(Debug, Clone, Copy)]
pub struct Observed<'a> {
    pub now: f64,
    pub dt: f64,
    pub health_share: f64,
    pub alive: bool,
    /// A monster chases the character.
    pub chased: bool,
    /// Auto-Combat is on and the run going.
    pub fights: bool,
    /// The engine holds for the player's controls.
    pub held: bool,
    pub at: Option<&'a Position>,
}

/// A room of the map, counted covered once the character stands within its radius.
#[derive(Debug, Clone, PartialEq)]
pub struct Room {
    pub name: String,
    pub centre: Position,
    pub radius: f64,
}

/// One outcome a scenario asserts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    pub what: String,
    pub ok: bool,
    pub detail: String,
}

/// What a run measured so far.
#[derive(Debug, Clone, Default)]
pub struct Metrics {
    /// Monsters the character killed, and those others killed.
    pub kills: u32,
    pub kills_by_others: u32,
    pub deaths: u32,
    /// The health share a heal is owed under, for the heal latency.
    pub heal_line: f64,
    /// From health going under the line to the first heal asked for, each time.
    pub heal_latencies: Vec<f64>,
    /// From health going under the line to the first heal landing, each time.
    pub heal_landed: Vec<f64>,
    under_since: Option<f64>,
    asked: bool,
    /// The longest time chased by a monster while Auto-Combat runs with no blow or spell of the
    /// character's landing, missing or resisted, and when it began.
    pub longest_stall: f64,
    pub longest_stall_at: f64,
    stall_since: Option<f64>,
    /// Seconds the engine held for the player's own controls.
    pub held: f64,
    /// Items sold to vendors, and items taken from corpses into the pack.
    pub sold: u32,
    pub kept: u32,
    /// Items taken into the pack from any container: corpses and chests.
    pub kept_from_containers: u32,
    pub rooms: Vec<Room>,
    pub rooms_seen: BTreeSet<usize>,
    /// Every automation log line, with its sim time.
    pub log: Vec<Logged>,
    /// Requests the client sent.
    pub requests: usize,
    /// Casts that fizzled, and requests the server refused.
    pub fizzles: u32,
    pub refusals: u32,
    /// Arc spells that burst on a wall or a ceiling.
    pub walled: u32,
    pub hits_taken: u32,
    pub checks: Vec<Check>,
}

impl Metrics {
    #[must_use]
    pub fn new(heal_line: f64, rooms: Vec<Room>) -> Self {
        Self {
            heal_line,
            rooms,
            ..Self::default()
        }
    }

    /// What the world did this step.
    pub fn happened(&mut self, events: &[(f64, Happening)], me: &str) {
        for (at, h) in events {
            match h {
                Happening::Killed { by, .. } => {
                    if by == me {
                        self.kills += 1;
                    } else {
                        self.kills_by_others += 1;
                    }
                }
                Happening::Died { .. } => {
                    self.deaths += 1;
                    self.under_since = None;
                    self.stall_since = None;
                }
                Happening::HealAsked => {
                    if let (Some(t), false) = (self.under_since, self.asked) {
                        self.heal_latencies.push(at - t);
                        self.asked = true;
                    }
                }
                Happening::Healed { vital: 0, by } if *by > 0.0 => {
                    if let Some(t) = self.under_since.take() {
                        self.heal_landed.push(at - t);
                        self.asked = false;
                    }
                }
                Happening::Struck { .. } => {
                    if let Some(t) = self.stall_since.take() {
                        self.stall_ended(*at, t);
                    }
                }
                Happening::Fizzled => self.fizzles += 1,
                Happening::Walled { .. } => self.walled += 1,
                Happening::Refused { .. } => self.refusals += 1,
                Happening::Hit { .. } => self.hits_taken += 1,
                _ => {}
            }
        }
    }

    fn stall_ended(&mut self, now: f64, since: f64) {
        if now - since > self.longest_stall {
            self.longest_stall = now - since;
            self.longest_stall_at = since;
        }
    }

    /// The state of the character and the fight this step.
    pub fn observe(&mut self, o: &Observed) {
        let Observed {
            now,
            dt,
            health_share,
            alive,
            chased: fighting,
            fights,
            held,
            at,
        } = *o;
        if alive && health_share < self.heal_line {
            self.under_since.get_or_insert(now);
        } else {
            self.under_since = None;
            self.asked = false;
        }
        if alive && fighting && fights {
            self.stall_since.get_or_insert(now);
        } else if let Some(t) = self.stall_since.take() {
            self.stall_ended(now, t);
        }
        if held {
            self.held += dt;
        }
        if let Some(p) = at {
            for (i, r) in self.rooms.iter().enumerate() {
                if pyreal_plugin_host::places::ground_distance(p, &r.centre) <= r.radius {
                    self.rooms_seen.insert(i);
                }
            }
        }
    }

    /// The stall still running at `now`, counted.
    pub fn close(&mut self, now: f64) {
        if let Some(t) = self.stall_since.take() {
            self.stall_ended(now, t);
        }
    }

    /// The requests sent this step: sales and items kept.
    pub fn requests(&mut self, fresh: &[Request], from: impl Fn(u32) -> Option<bool>) {
        self.requests += fresh.len();
        for r in fresh {
            match r {
                Request::VendorSell(m) => {
                    self.sold += u32::try_from(m.items.len()).unwrap_or(0);
                }
                Request::PutItemInContainer(m)
                    if m.container.0 == crate::plugins::SCRIPTED_PLAYER =>
                {
                    if let Some(corpse) = from(m.item.0) {
                        self.kept_from_containers += 1;
                        if corpse {
                            self.kept += 1;
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// The longest heal latency (to the heal asked for), and the mean.
    #[must_use]
    pub fn heal_latency(&self) -> (f64, f64) {
        worst_and_mean(&self.heal_latencies)
    }

    /// The same, to the heal landing.
    #[must_use]
    pub fn heal_landed(&self) -> (f64, f64) {
        worst_and_mean(&self.heal_landed)
    }

    /// Whether an automation log line holds `text`.
    #[must_use]
    pub fn logged(&self, text: &str) -> bool {
        self.log.iter().any(|l| l.text.contains(text))
    }

    /// The first log line holding `text`, and its sim time.
    #[must_use]
    pub fn first(&self, text: &str) -> Option<&Logged> {
        self.log.iter().find(|l| l.text.contains(text))
    }

    /// One line of the running summary.
    #[must_use]
    pub fn summary(&self, now: f64) -> String {
        let (lat, _) = self.heal_latency();
        format!(
            "[{}] kills {} deaths {} heals {} (worst {lat:.1} s) stall {:.1} s held {:.0} s sold {} kept {} rooms {}/{}",
            clock(now),
            self.kills,
            self.deaths,
            self.heal_latencies.len(),
            self.longest_stall,
            self.held,
            self.sold,
            self.kept,
            self.rooms_seen.len(),
            self.rooms.len(),
        )
    }
}

fn worst_and_mean(v: &[f64]) -> (f64, f64) {
    let max = v.iter().copied().fold(0.0, f64::max);
    #[allow(clippy::cast_precision_loss)]
    let mean = if v.is_empty() {
        0.0
    } else {
        v.iter().sum::<f64>() / v.len() as f64
    };
    (max, mean)
}

/// Sim seconds as `h:mm:ss`.
#[must_use]
pub fn clock(secs: f64) -> String {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let s = secs.max(0.0) as u64;
    format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

/// What a scenario's run says at its end.
#[derive(Debug, Clone)]
pub struct Report {
    pub scenario: String,
    pub seed: u64,
    pub speed: String,
    pub sim_secs: f64,
    pub wall_secs: f64,
    pub metrics: Metrics,
    /// The known gap the scenario is expected to fail on, if it is.
    pub gap: Option<String>,
}

impl Report {
    /// Every check held.
    #[must_use]
    pub fn passed(&self) -> bool {
        self.metrics.checks.iter().all(|c| c.ok)
    }

    /// How many times faster than real time the run went.
    #[must_use]
    pub fn times(&self) -> f64 {
        if self.wall_secs <= 0.0 {
            return f64::INFINITY;
        }
        self.sim_secs / self.wall_secs
    }

    /// The report as text: the numbers, the checks, then every log line.
    #[must_use]
    pub fn text(&self) -> String {
        let mut s = self.outcome_text();
        let _ = writeln!(
            s,
            "wall time: {:.2} s at speed {} ({:.0} times real time)",
            self.wall_secs,
            self.speed,
            self.times()
        );
        s
    }

    /// The same without the wall time: what must be the same at every speed for a seed.
    #[must_use]
    pub fn outcome_text(&self) -> String {
        let m = &self.metrics;
        let (worst, mean) = m.heal_latency();
        let (landed, landed_mean) = m.heal_landed();
        let mut s = String::new();
        let _ = writeln!(s, "scenario: {}", self.scenario);
        let _ = writeln!(s, "seed: {}", self.seed);
        let _ = writeln!(s, "sim time: {}", clock(self.sim_secs));
        let _ = writeln!(
            s,
            "verdict: {}",
            match (self.passed(), &self.gap) {
                (true, None) => "passed".to_owned(),
                (false, None) => "FAILED".to_owned(),
                (false, Some(g)) => format!("known gap ({g})"),
                (true, Some(g)) => format!("passes, but is marked as the known gap {g}"),
            }
        );
        let _ = writeln!(s, "kills: {} (others' {})", m.kills, m.kills_by_others);
        let _ = writeln!(s, "deaths: {}", m.deaths);
        let _ = writeln!(
            s,
            "heal latency: {} times under {:.0} percent; asked for in {worst:.2} s at worst ({mean:.2} s mean), landed in {landed:.2} s ({landed_mean:.2} s)",
            m.heal_latencies.len().max(m.heal_landed.len()),
            m.heal_line * 100.0
        );
        let _ = writeln!(
            s,
            "longest stall: {:.1} s from {}",
            m.longest_stall,
            clock(m.longest_stall_at)
        );
        let _ = writeln!(s, "held for the player: {:.1} s", m.held);
        let _ = writeln!(s, "items sold: {}, kept: {}", m.sold, m.kept);
        let _ = writeln!(
            s,
            "rooms covered: {} of {}",
            m.rooms_seen.len(),
            m.rooms.len()
        );
        let _ = writeln!(
            s,
            "requests: {}, fizzles: {}, refusals: {}, blows taken: {}",
            m.requests, m.fizzles, m.refusals, m.hits_taken
        );
        let _ = writeln!(s, "checks:");
        for c in &m.checks {
            let _ = writeln!(
                s,
                "  [{}] {}{}",
                if c.ok { "ok" } else { "FAIL" },
                c.what,
                if c.detail.is_empty() {
                    String::new()
                } else {
                    format!(": {}", c.detail)
                }
            );
        }
        let _ = writeln!(s, "log:");
        for l in &m.log {
            #[allow(clippy::cast_precision_loss)]
            let at = l.at_ms as f64 / 1000.0;
            let _ = writeln!(s, "  {:>9.3} {:<8} {}", at, l.kind, l.text);
        }
        s
    }
}
