//! What a run records and the results it writes.
//!
//! The server's facts (vitals and place each second, blows taken, kills, items got, traps fired,
//! deaths, a census), RynthSuite's log lines and the client's chat go to `events.jsonl` as they
//! come, on the run's clock. At the end `results.json` is written: deaths with what led up to each
//! and its analysis (also in `deaths.md`), kills, experience, loot, time stuck, distance, portal
//! jumps, traps and the speed-up. A death fails the run.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use super::scenario::Scenario;

/// How far back the lead-up to a death goes, in seconds.
const LEAD_UP: f64 = 60.0;
/// A second's move longer than this is a portal jump, not a walk.
const JUMP_M: f64 = 50.0;
/// Standing within this many metres for [`STUCK_SECS`] while automation runs counts as stuck.
const STUCK_M: f64 = 1.0;
const STUCK_SECS: f64 = 30.0;

/// How long an Auto-Loot take waits for its item to arrive, in seconds.
const TAKE_SECS: f64 = 30.0;

/// Auto-Loot's `taking the <item> from the <corpse> (#n).` line: the item and the corpse.
fn taking(text: &str) -> Option<(String, String)> {
    let rest = text.strip_prefix("Auto-Loot: taking the ")?;
    let (item, from) = rest.split_once(" from the ")?;
    let from = from.trim_end_matches('.');
    let from = from.rsplit_once(" (#").map_or(from, |(c, _)| c);
    Some((item.to_owned(), from.to_owned()))
}

/// Whether a take's name and an arrival's are one item: a stack may arrive under its plural.
fn same_item(took: &str, got: &str) -> bool {
    let stem = |s: &str| s.trim_end_matches('s').to_ascii_lowercase();
    took == got || stem(took) == stem(got)
}

/// The summary a run returns.
#[derive(Debug, Clone)]
pub struct Results {
    pub path: PathBuf,
    pub summary: String,
    pub passed: bool,
}

/// One place sample.
#[derive(Debug, Clone, Copy)]
struct At {
    t: f64,
    cell: u32,
    x: f64,
    y: f64,
    z: f64,
}

impl At {
    /// Metres between two samples in one landblock; `None` across landblocks.
    fn metres(&self, o: &At) -> Option<f64> {
        (self.cell >> 16 == o.cell >> 16).then(|| {
            ((self.x - o.x).powi(2) + (self.y - o.y).powi(2) + (self.z - o.z).powi(2)).sqrt()
        })
    }
}

/// The run's record as it goes.
#[derive(Debug)]
pub struct Recorder {
    scenario: Scenario,
    seed: u64,
    out: PathBuf,
    hello: Value,
    events: std::io::BufWriter<std::fs::File>,
    timeline: Vec<(f64, Value)>,
    places: Vec<At>,
    distance: f64,
    jumps: Vec<Value>,
    kills: BTreeMap<String, u32>,
    got: Vec<Value>,
    traps: Vec<Value>,
    deaths: Vec<f64>,
    census: Value,
    /// When it was meant to be moving (a patrol, a route or a follow on): each spell's start
    /// and end, the last open while it goes on.
    moving: Vec<(f64, Option<f64>)>,
    /// The last RynthSuite line taken: its time and text.
    last_rynth: Option<(u64, String)>,
    /// The character's total experience when first reported, and the last total and unassigned.
    xp_first: Option<i64>,
    xp_last: Option<(i64, i64)>,
    /// Auto-Loot's takes not yet seen arrive: when, the item's name and the corpse's.
    taking: Vec<(f64, String, String)>,
    /// The attack spell last cast, and whether it is an arc; and what became of the arcs and of
    /// the other attack spells.
    casting: Option<bool>,
    arcs: Flights,
    others: Flights,
}

/// What became of attack spells sent: how many were cast, how many ended at their target and how
/// many short of it, as the server's `spell_end` facts tell (the `debug-spells` what-if).
#[derive(Debug, Clone, Copy, Default)]
struct Flights {
    cast: u32,
    reached: u32,
    short: u32,
}

impl Flights {
    fn json(self) -> Value {
        json!({"cast": self.cast, "reached": self.reached, "short": self.short})
    }
}

/// How near its target's middle a spell that reached it ends, over the ground, metres: a large
/// body's radius and the last step of the flight.
const REACHED_M: f64 = 3.0;

/// Whether a `spell_end` fact ended at its target; `None` where it had none.
fn reached(v: &Value) -> Option<bool> {
    let xy = |k: &str| {
        let p = v.get(k)?.as_array()?;
        Some((p.first()?.as_f64()?, p.get(1)?.as_f64()?))
    };
    let ((ax, ay), (tx, ty)) = (xy("at")?, xy("target_at")?);
    Some(((ax - tx).powi(2) + (ay - ty).powi(2)).sqrt() <= REACHED_M)
}

fn f(v: &Value, k: &str) -> f64 {
    v.get(k).and_then(Value::as_f64).unwrap_or(0.0)
}

impl Recorder {
    /// A new record in `out`.
    ///
    /// # Errors
    /// An events file that cannot be made.
    pub fn new(s: &Scenario, seed: u64, out: &Path, hello: &Value) -> Result<Self, String> {
        let events = std::fs::File::create(out.join("events.jsonl")).map_err(|e| e.to_string())?;
        Ok(Self {
            scenario: s.clone(),
            seed,
            out: out.to_path_buf(),
            hello: hello.clone(),
            events: std::io::BufWriter::new(events),
            timeline: Vec::new(),
            places: Vec::new(),
            distance: 0.0,
            jumps: Vec::new(),
            kills: BTreeMap::new(),
            got: Vec::new(),
            traps: Vec::new(),
            deaths: Vec::new(),
            census: Value::Null,
            moving: Vec::new(),
            last_rynth: None,
            xp_first: None,
            xp_last: None,
            taking: Vec::new(),
            casting: None,
            arcs: Flights::default(),
            others: Flights::default(),
        })
    }

    fn push(&mut self, t: f64, v: Value) {
        let _ = writeln!(self.events, "{v}");
        self.timeline.push((t, v));
    }

    /// RynthSuite's log lines not yet taken, from its log as it stands.
    pub fn rynth<'a>(
        &mut self,
        lines: impl ExactSizeIterator<Item = &'a pyreal_automation::LogLine>,
    ) {
        // The log only grows at its end, a few lines a frame: the newest lines, after the last
        // one taken.
        const NEWEST: usize = 256;
        let skip = lines.len().saturating_sub(NEWEST);
        let tail: Vec<&pyreal_automation::LogLine> = lines.skip(skip).collect();
        let start = self.last_rynth.as_ref().map_or(0, |(ms, text)| {
            tail.iter()
                .rposition(|l| l.at.unix_ms == *ms && l.text == *text)
                .map_or(0, |i| i + 1)
        });
        let fresh = &tail[start..];
        if fresh.is_empty() {
            return;
        }
        for l in fresh {
            #[allow(clippy::cast_precision_loss)]
            let t = l.at.unix_ms.saturating_sub(super::clock::START_UNIX_MS) as f64 / 1000.0;
            let kind = format!("{:?}", l.kind).to_lowercase();
            if let Some(took) = taking(&l.text) {
                self.taking.push((t, took.0, took.1));
            }
            if let Some((spell, _)) = l
                .text
                .strip_prefix("Auto-Combat: casting ")
                .and_then(|l| l.split_once(" at "))
            {
                let arc = spell.split(" ").any(|w| w == "Arc");
                self.casting = Some(arc);
                self.flights(arc).cast += 1;
            }
            self.push(
                t,
                json!({"t": t, "kind": "rynth", "level": kind, "text": l.text}),
            );
        }
        if let Some(l) = fresh.last() {
            self.last_rynth = Some((l.at.unix_ms, l.text.clone()));
        }
    }

    /// From `t` the character is meant to be moving, or not: time stuck counts only while it is.
    pub fn moving(&mut self, t: f64, on: bool) {
        let open = self.moving.last().is_some_and(|m| m.1.is_none());
        if on && !open {
            self.moving.push((t, None));
        } else if !on && open {
            if let Some(m) = self.moving.last_mut() {
                m.1 = Some(t);
            }
        }
    }

    /// The character's total and unassigned experience at `t`; a change of total is an event.
    pub fn experience(&mut self, t: f64, total: i64, unassigned: i64) {
        let before = self.xp_last.map(|(tot, _)| tot);
        self.xp_first.get_or_insert(total);
        self.xp_last = Some((total, unassigned));
        if let Some(before) = before.filter(|b| *b != total) {
            self.push(
                t,
                json!({"t": t, "kind": "xp", "total": total, "unassigned": unassigned, "gained": total - before}),
            );
        }
    }

    /// Experience earned since the run's first report.
    fn xp_gained(&self) -> i64 {
        match (self.xp_first, self.xp_last) {
            (Some(a), Some((b, _))) => b - a,
            _ => 0,
        }
    }

    /// How many deaths so far.
    #[must_use]
    pub fn deaths(&self) -> usize {
        self.deaths.len()
    }

    fn meant_to_move(&self, t: f64) -> bool {
        self.moving
            .iter()
            .any(|(a, b)| t >= *a && b.is_none_or(|b| t <= b))
    }

    /// A line the client's chat showed.
    pub fn chat(&mut self, t: f64, text: &str) {
        self.push(t, json!({"t": t, "kind": "chat", "text": text}));
    }

    /// A line of the run's own.
    pub fn note(&mut self, t: f64, from: &str, text: &str) {
        self.push(
            t,
            json!({"t": t, "kind": "note", "from": from, "text": text}),
        );
    }

    /// Whether the server has the character in the world.
    #[must_use]
    pub fn in_world(&self) -> bool {
        !self.places.is_empty()
    }

    fn flights(&mut self, arc: bool) -> &mut Flights {
        if arc {
            &mut self.arcs
        } else {
            &mut self.others
        }
    }

    /// One of the server's facts.
    pub fn fact(&mut self, v: &Value) {
        let t = f(v, "t");
        match v.get("kind").and_then(Value::as_str).unwrap_or("") {
            "vitals" => {
                let Some(cell) = v.get("cell").and_then(Value::as_u64) else {
                    return;
                };
                let at = At {
                    t,
                    cell: u32::try_from(cell).unwrap_or(0),
                    x: f(v, "x"),
                    y: f(v, "y"),
                    z: f(v, "z"),
                };
                if let Some(last) = self.places.last().copied() {
                    match at.metres(&last) {
                        Some(m) if m <= JUMP_M => self.distance += m,
                        _ => self.jumps.push(json!({
                            "t": t,
                            "from": format!("{:08X}", last.cell),
                            "to": format!("{:08X}", at.cell),
                        })),
                    }
                }
                self.places.push(at);
                // Vitals each second stay in the events file but not in the timeline, apart from
                // what the lead-up to a death reads.
                let _ = writeln!(self.events, "{v}");
                self.timeline.push((t, v.clone()));
                return;
            }
            "kill" => {
                let name = v
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("?")
                    .to_owned();
                *self.kills.entry(name).or_default() += 1;
            }
            "got" => {
                // The corpse it came from: Auto-Loot's take of the same name in the last half
                // minute.
                let name = v.get("name").and_then(Value::as_str).unwrap_or("");
                self.taking.retain(|(at, _, _)| t - at <= TAKE_SECS);
                let mut v = v.clone();
                if let Some(i) = self
                    .taking
                    .iter()
                    .position(|(_, item, _)| same_item(item, name))
                {
                    let (_, _, from) = self.taking.remove(i);
                    v["from"] = Value::String(from);
                }
                self.got.push(v.clone());
                self.push(t, v);
                return;
            }
            "spell_end" => {
                if let (Some(arc), Some(there)) = (self.casting, reached(v)) {
                    let f = self.flights(arc);
                    if there {
                        f.reached += 1;
                    } else {
                        f.short += 1;
                    }
                }
            }
            "trap" => self.traps.push(v.clone()),
            "died" => self.deaths.push(t),
            "census" => self.census = v.clone(),
            _ => {}
        }
        self.push(t, v.clone());
    }

    /// The minute's line while it runs.
    #[must_use]
    pub fn progress(&self, t: f64, wall: f64) -> String {
        format!(
            "rynth-sim: {:>5.1} game min in {:>6.1} s ({:.0}x), {:.0} m walked, {} kills, {} xp, {} items, {} traps, {} deaths",
            t / 60.0,
            wall,
            t / wall.max(1e-9),
            self.distance,
            self.kills.values().sum::<u32>(),
            self.xp_gained(),
            self.got.len(),
            self.traps.len(),
            self.deaths.len()
        )
    }

    /// Whether anything happened between `a` and `b` that a character stands still for: a blow
    /// taken or a heal, a kill, or RynthSuite fighting, healing, buffing or looting.
    fn busy_between(&self, a: f64, b: f64) -> bool {
        self.timeline.iter().any(|(t, v)| {
            *t >= a
                && *t <= b
                && match v.get("kind").and_then(Value::as_str) {
                    Some("blow" | "kill" | "got") => true,
                    Some("rynth") => v.get("text").and_then(Value::as_str).is_some_and(|l| {
                        ["Auto-Combat:", "Auto-Heal:", "Auto-Buff:", "Auto-Loot:"]
                            .iter()
                            .any(|w| l.starts_with(w))
                    }),
                    _ => false,
                }
        })
    }

    /// Seconds stood within [`STUCK_M`] for [`STUCK_SECS`] or more while it was meant to be
    /// moving with nothing happening, and the spells of it.
    fn stuck(&self) -> (f64, Vec<Value>) {
        let mut total = 0.0;
        let mut spells = Vec::new();
        let mut i = 0;
        let p = &self.places;
        while i < p.len() {
            if !self.meant_to_move(p[i].t) {
                i += 1;
                continue;
            }
            let mut j = i;
            while j + 1 < p.len()
                && self.meant_to_move(p[j + 1].t)
                && p[j + 1].metres(&p[i]).is_some_and(|m| m <= STUCK_M)
            {
                j += 1;
            }
            let long = p[j].t - p[i].t;
            if long >= STUCK_SECS
                && !self.deaths.iter().any(|d| *d >= p[i].t && *d <= p[j].t)
                && !self.busy_between(p[i].t, p[j].t)
            {
                total += long;
                spells.push(json!({
                    "t": p[i].t, "seconds": long, "cell": format!("{:08X}", p[i].cell),
                    "x": p[i].x, "y": p[i].y,
                }));
            }
            i = j + 1;
        }
        (total, spells)
    }

    /// Write `results.json` and say how the run went.
    ///
    /// # Errors
    /// A results file that cannot be written.
    pub fn finish(mut self, t: f64, wall: f64) -> Result<Results, String> {
        // RynthSuite's lines come a frame after the facts of their time: the timeline in order.
        self.timeline
            .sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        let mut deaths_md = String::new();
        let deaths: Vec<Value> = self
            .deaths
            .iter()
            .map(|&d| {
                let lead: Vec<Value> = self
                    .timeline
                    .iter()
                    .filter(|(at, v)| {
                        *at >= d - LEAD_UP
                            && *at <= d + 1.0
                            && v.get("kind").and_then(Value::as_str) != Some("census")
                    })
                    .map(|(_, v)| v.clone())
                    .collect();
                let killer = self
                    .timeline
                    .iter()
                    .rfind(|(at, v)| {
                        *at <= d + 0.5 && v.get("kind").and_then(Value::as_str) == Some("blow")
                    })
                    .map(|(_, v)| v.clone());
                let (analysis, md) = super::analysis::death(d, &self.timeline);
                deaths_md.push_str(&md);
                json!({
                    "t": d,
                    "killed_by": killer.as_ref().and_then(|k| k.get("by").cloned()),
                    "last_blow": killer,
                    "analysis": analysis,
                    "lead_up": lead,
                })
            })
            .collect();
        let (stuck, stuck_spells) = self.stuck();
        let kills: u32 = self.kills.values().sum();
        // Rates are over the hunt: from the first patrol or route to the run's end.
        let hunt_from = self.moving.first().map_or(0.0, |m| m.0);
        let hunt_hours = (t - hunt_from).max(1.0) / 3600.0;
        let xp = self.xp_gained();
        #[allow(clippy::cast_precision_loss)]
        let xp_per_hour = xp as f64 / hunt_hours;
        let kills_per_hour = f64::from(kills) / hunt_hours;
        let loot_count: i64 = self
            .got
            .iter()
            .map(|g| g.get("count").and_then(Value::as_i64).unwrap_or(1))
            .sum();
        let loot_value: i64 = self
            .got
            .iter()
            .filter_map(|g| g.get("value").and_then(Value::as_i64))
            .sum();
        let mut by_corpse: BTreeMap<String, (i64, i64)> = BTreeMap::new();
        for g in &self.got {
            let from = g.get("from").and_then(Value::as_str).unwrap_or("unknown");
            let e = by_corpse.entry(from.to_owned()).or_default();
            e.0 += g.get("count").and_then(Value::as_i64).unwrap_or(1);
            e.1 += g.get("value").and_then(Value::as_i64).unwrap_or(0);
        }
        let by_corpse: BTreeMap<String, Value> = by_corpse
            .into_iter()
            .map(|(k, (count, value))| (k, json!({"count": count, "value": value})))
            .collect();
        let mut checks = Vec::new();
        let mut passed = self.in_world();
        checks.push(json!({"check": "the character entered the world", "passed": self.in_world()}));
        // A death is a failure.
        let lived = self.deaths.is_empty();
        passed &= lived;
        checks.push(json!({"check": "the character lived through the run", "passed": lived}));
        if let Some(min) = self.scenario.expect.min_kills {
            let ok = kills >= min;
            passed &= ok;
            checks.push(json!({"check": format!("at least {min} kills"), "passed": ok}));
        }
        let results = json!({
            "scenario": self.scenario.name,
            "what_if": self.scenario.what_if,
            "interface": self.scenario.interface,
            "settings": self.scenario.settings,
            "monster_rules": self.scenario.monster_rules,
            "about": self.scenario.about,
            "seed": self.seed,
            "server": self.hello,
            "game_seconds": t,
            "wall_seconds": wall,
            "speed_up": t / wall.max(1e-9),
            "deaths": deaths,
            "arcs": self.arcs.json(),
            "other_attack_spells": self.others.json(),
            "kills": {"total": kills, "by_name": self.kills, "per_hour": kills_per_hour},
            "experience": {
                "start": self.xp_first,
                "end": self.xp_last.map(|x| x.0),
                "unassigned_end": self.xp_last.map(|x| x.1),
                "gained": xp,
                "hunt_from": hunt_from,
                "per_hour": xp_per_hour,
            },
            "loot": {"items": self.got, "count": loot_count, "value": loot_value, "by_corpse": by_corpse},
            "stuck": {"seconds": stuck, "spells": stuck_spells},
            "distance_m": self.distance,
            "portal_jumps": self.jumps,
            "traps": self.traps,
            "census": self.census,
            "checks": checks,
            "passed": passed,
        });
        let _ = self.events.flush();
        if !deaths_md.is_empty() {
            std::fs::write(
                self.out.join("deaths.md"),
                format!(
                    "# {}, seed {}\n\n{deaths_md}",
                    self.scenario.name, self.seed
                ),
            )
            .map_err(|e| e.to_string())?;
        }
        let path = self.out.join("results.json");
        std::fs::write(
            &path,
            serde_json::to_string_pretty(&results).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        let summary = format!(
            "{}: {:.1} game min in {:.1} s ({:.0}x); {} deaths, {} kills ({:.0} an hour), {} xp ({:.0} an hour), {} items picked up, {:.0} s stuck, {:.0} m walked, {} portal jumps, {} traps fired; {}",
            self.scenario.name,
            t / 60.0,
            wall,
            t / wall.max(1e-9),
            self.deaths.len(),
            kills,
            kills_per_hour,
            xp,
            xp_per_hour,
            self.got.len(),
            stuck,
            self.distance,
            self.jumps.len(),
            self.traps.len(),
            if passed { "passed" } else { "failed" }
        );
        Ok(Results {
            path,
            summary,
            passed,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{same_item, taking};

    #[test]
    fn a_take_names_its_item_and_corpse_and_matches_its_plural() {
        assert_eq!(
            taking("Auto-Loot: taking the Gold Pea from the Corpse of Warrior Nymph (#12)."),
            Some(("Gold Pea".into(), "Corpse of Warrior Nymph".into()))
        );
        assert_eq!(
            taking("Auto-Loot: opening the Corpse of Rampager (#1) (1 m)."),
            None
        );
        assert!(same_item("Gold Pea", "Gold Peas"));
        assert!(!same_item("Crown", "Coronet"));
    }
}
