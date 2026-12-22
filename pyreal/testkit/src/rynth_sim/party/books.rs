//! A party run's record and its checks. What each player holds is the server's word, never a
//! client's: money that must add up, no item in two packs, and a shop's takings.

use std::collections::BTreeMap;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use super::super::report::Results;
use super::script::{Expect, Party};

/// What a player holds, as the server last said.
#[derive(Debug, Clone, Default)]
struct Holding {
    classes: BTreeMap<u32, i64>,
    /// What lies in its corpses.
    corpse: BTreeMap<u32, i64>,
    items: Vec<u64>,
}

/// The record.
#[derive(Debug)]
pub struct Books<'a> {
    p: &'a Party,
    seed: u64,
    events: BufWriter<std::fs::File>,
    results: PathBuf,
    /// Everything that happened, by player, for the checks.
    seen: Vec<(String, Value)>,
    now: BTreeMap<String, Holding>,
    first: BTreeMap<String, Holding>,
    /// Rules broken, each once.
    broken: Vec<String>,
    /// What does not add up now, and since when: a trade's goods are in nobody's pack for the
    /// moment the server hands them over.
    doubts: BTreeMap<String, f64>,
    /// Pyreals the world destroyed: a player who dies loses half, and they are in no corpse.
    burned: BTreeMap<String, i64>,
    began: Option<f64>,
}

const PYREAL: u32 = 273;

/// Pyreals the line a player's death is told with says were lost.
fn pyreals_lost(line: &str) -> Option<i64> {
    let (n, _) = line.strip_prefix("You've lost ")?.split_once(" Pyreal")?;
    n.replace(',', "").parse().ok()
}

/// Seconds something may fail to add up: a trade's hand over, and the once a second the server
/// counts the packs.
const IN_HAND: f64 = 4.0;

impl<'a> Books<'a> {
    /// # Errors
    /// A record that cannot be written.
    pub fn new(p: &'a Party, seed: u64, out: &Path) -> Result<Self, String> {
        let file = std::fs::File::create(out.join("events.jsonl")).map_err(|e| e.to_string())?;
        Ok(Self {
            p,
            seed,
            events: BufWriter::new(file),
            results: out.join("results.json"),
            seen: Vec::new(),
            now: BTreeMap::new(),
            first: BTreeMap::new(),
            broken: Vec::new(),
            doubts: BTreeMap::new(),
            burned: BTreeMap::new(),
            began: None,
        })
    }

    fn write(&mut self, e: &Value) {
        let _ = writeln!(self.events, "{e}");
    }

    fn broke(&mut self, t: f64, why: String) {
        if !self.broken.contains(&why) {
            self.write(&json!({"t": t, "kind": "broken", "text": why}));
            self.broken.push(why);
        }
    }

    /// The scripts begin: what each holds now is what the ends are measured from.
    pub fn begin(&mut self, t: f64) {
        self.began = Some(t);
        self.first.clone_from(&self.now);
        self.write(&json!({"t": t, "kind": "begin"}));
    }

    /// Something `who`'s client told.
    pub fn event(&mut self, t: f64, who: &str, mut e: Value) {
        e["t"] = json!((t * 1000.0).round() / 1000.0);
        e["who"] = json!(who);
        self.write(&e);
        if e["kind"] == "stuck" {
            let why = format!("{who} got stuck: {}", e["text"].as_str().unwrap_or(""));
            self.broke(t, why);
        }
        if e["kind"] == "chat" {
            let lost = e["text"].as_str().and_then(pyreals_lost).unwrap_or(0);
            *self.burned.entry(who.to_owned()).or_default() += lost;
        }
        self.seen.push((who.to_owned(), e));
    }

    /// Something the server told.
    pub fn fact(&mut self, f: &Value) {
        self.write(f);
        let Some(who) = f.get("who").and_then(Value::as_str) else {
            return;
        };
        if f["kind"] == "holds" {
            let by_class = |of: &str| {
                f[of]
                    .as_object()
                    .into_iter()
                    .flatten()
                    .filter_map(|(c, n)| Some((c.parse().ok()?, n.as_i64()?)))
                    .collect()
            };
            let h = Holding {
                classes: by_class("classes"),
                corpse: by_class("corpse"),
                items: f["items"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_u64)
                    .collect(),
            };
            self.now.insert(who.to_owned(), h);
        }
        self.seen.push((who.to_owned(), f.clone()));
    }

    fn count(h: &BTreeMap<String, Holding>, who: &str, class: u32) -> i64 {
        h.get(who)
            .and_then(|h| h.classes.get(&class))
            .copied()
            .unwrap_or(0)
    }

    /// The same with what its corpses hold: a death takes nothing out of the world.
    fn owns(h: &BTreeMap<String, Holding>, who: &str, class: u32) -> i64 {
        let left = h.get(who).and_then(|h| h.corpse.get(&class));
        Self::count(h, who, class) + left.copied().unwrap_or(0)
    }

    /// After a step's facts: nothing made, lost or held twice, and no shop out of pocket.
    pub fn balance(&mut self, t: f64) {
        if self.began.is_none() {
            return;
        }
        let mut why = Vec::new();
        let sum = |h: &BTreeMap<String, Holding>, class| {
            h.keys().map(|w| Self::owns(h, w, class)).sum::<i64>()
        };
        for class in &self.p.conserved {
            let burned = if *class == PYREAL {
                self.burned.values().sum()
            } else {
                0
            };
            let (was, is) = (sum(&self.first, *class), sum(&self.now, *class) + burned);
            if was != is {
                why.push(format!("there were {was} of class {class} and now {is}"));
            }
        }
        let mut held: BTreeMap<u64, &str> = BTreeMap::new();
        for (who, h) in &self.now {
            for i in &h.items {
                if let Some(other) = held.insert(*i, who) {
                    why.push(format!("{other} and {who} both hold item {i:#x}"));
                }
            }
        }
        for s in &self.p.shops {
            let sold =
                Self::owns(&self.first, &s.who, s.class) - Self::owns(&self.now, &s.who, s.class);
            let worth = |h| {
                s.money
                    .iter()
                    .map(|m| Self::owns(h, &s.who, m.class) * m.worth)
                    .sum::<i64>()
            };
            let burned = self.burned.get(&s.who).copied().unwrap_or(0);
            let took = worth(&self.now) + burned - worth(&self.first);
            if took < sold * s.price {
                why.push(format!(
                    "{} sold {sold} of class {} at {} and took {took}",
                    s.who, s.class, s.price
                ));
            }
        }
        self.doubts.retain(|w, _| why.contains(w));
        for w in why {
            if t - *self.doubts.entry(w.clone()).or_insert(t) > IN_HAND {
                self.broke(t, w);
            }
        }
    }

    /// How `e` came out: whether it holds, and what was found.
    fn check(&self, e: &Expect) -> (bool, String) {
        if let (Some(class), Some(change)) = (e.class, e.change) {
            let is =
                Self::count(&self.now, &e.who, class) - Self::count(&self.first, &e.who, class);
            return (is == change, format!("changed by {is}, expected {change}"));
        }
        let holds = |v: &Value, k: &str, words: &str| {
            v["kind"] == k && v["text"].as_str().is_some_and(|t| t.contains(words))
        };
        let n = self
            .seen
            .iter()
            .filter(|(who, v)| {
                *who == e.who
                    && (e.chat.as_deref().is_some_and(|w| holds(v, "chat", w))
                        || e.log.as_deref().is_some_and(|w| holds(v, "log", w))
                        || e.fact.as_deref().is_some_and(|k| {
                            v["kind"] == k
                                && e.with.iter().all(|(k, want)| {
                                    serde_json::to_value(want).is_ok_and(|w| v[k] == w)
                                })
                        }))
            })
            .count();
        let ok = e.at_least.is_none_or(|m| n >= m) && e.at_most.is_none_or(|m| n <= m);
        (ok, format!("{n} times"))
    }

    /// Write the results; the summary.
    ///
    /// # Errors
    /// Results that cannot be written.
    pub fn finish(mut self, t: f64, timed_out: bool, wall: f64) -> Result<Results, String> {
        if timed_out {
            self.broke(t, "the time ran out before the scripts ended".into());
        }
        let checks: Vec<(String, bool, String)> = self
            .p
            .expects
            .iter()
            .map(|e| {
                let (ok, found) = self.check(e);
                (e.about.clone(), ok, found)
            })
            .collect();
        let passed = self.broken.is_empty() && checks.iter().all(|c| c.1);
        let mut summary = format!(
            "{} seed {}: {} in {:.1} game minutes ({:.0}x)",
            self.p.name,
            self.seed,
            if passed { "passed" } else { "FAILED" },
            t / 60.0,
            t / wall
        );
        if let Some(why) = self.p.known.as_ref().filter(|_| !passed) {
            summary.push_str(&format!("\n  known   {why}"));
        }
        for b in &self.broken {
            summary.push_str(&format!("\n  BROKEN  {b}"));
        }
        for (about, ok, found) in &checks {
            let word = if *ok { "ok     " } else { "MISSED " };
            summary.push_str(&format!("\n  {word} {about} ({found})"));
        }
        let doc = json!({
            "scenario": self.p.name, "seed": self.seed, "passed": passed, "seconds": t,
            "broken": self.broken,
            "checks": checks.iter()
                .map(|(a, ok, f)| json!({"about": a, "ok": ok, "found": f})).collect::<Vec<_>>(),
        });
        self.events.flush().map_err(|e| e.to_string())?;
        std::fs::write(
            &self.results,
            serde_json::to_string_pretty(&doc).unwrap_or_default(),
        )
        .map_err(|e| e.to_string())?;
        Ok(Results {
            summary,
            path: self.results,
            passed,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_of_a_death_tells_the_pyreals_it_took() {
        let line = "You've lost 5,000 Pyreals, your Platemail Hauberk, and your Acid Baton!";
        assert_eq!(pyreals_lost(line), Some(5000));
        assert_eq!(pyreals_lost("You've lost your Ring!"), None);
    }
}
