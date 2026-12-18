//! What went wrong in a death, from what the server knew and what RynthSuite said.
//!
//! The fight is taken from the last time health was nine tenths of its maximum or more before
//! the death (at most [`LOOK_BACK`] seconds). Over it: the blows taken (who, how many, how hard),
//! the heals that landed, whether a trap fired or the maximum fell (buffs gone), and what
//! RynthSuite chose: buffs cast in the fight, heals tried and how they ended, attacks, Stay alive,
//! the heal hold. Each finding is one plain sentence; the timeline is written beside them.

use serde_json::{json, Value};

/// How far back a fight may begin, in seconds.
pub const LOOK_BACK: f64 = 60.0;
/// The last stretch of a fight, in seconds, for the damage and heals that decided it.
const LAST: f64 = 10.0;

fn kind(v: &Value) -> &str {
    v.get("kind").and_then(Value::as_str).unwrap_or("")
}

fn text(v: &Value) -> &str {
    v.get("text").and_then(Value::as_str).unwrap_or("")
}

fn num(v: &Value, k: &str) -> f64 {
    v.get(k).and_then(Value::as_f64).unwrap_or(0.0)
}

/// The analysis of the death at `d`, from the run's timeline (time ordered).
#[must_use]
pub fn death(d: f64, timeline: &[(f64, Value)]) -> (Value, String) {
    let before: Vec<&(f64, Value)> = timeline
        .iter()
        .filter(|(t, _)| *t >= d - LOOK_BACK && *t <= d + 0.5)
        .collect();
    // The maximum health as the blows told it, each one's.
    let blows: Vec<&(f64, Value)> = before
        .iter()
        .copied()
        .filter(|(_, v)| kind(v) == "blow")
        .collect();
    let max_at = |t: f64| {
        blows
            .iter()
            .rfind(|(at, _)| *at <= t)
            .or_else(|| blows.first())
            .map_or(0.0, |(_, v)| num(v, "max"))
    };
    // The fight began the last time health was nine tenths of the maximum or more.
    let began = before
        .iter()
        .filter(|(t, v)| {
            *t < d && kind(v) == "vitals" && {
                let max = max_at(*t);
                max > 0.0 && num(v, "health") >= 0.9 * max
            }
        })
        .map(|(t, _)| *t)
        .next_back()
        .unwrap_or(d - LOOK_BACK);
    let fight: Vec<&(f64, Value)> = before
        .iter()
        .copied()
        .filter(|(t, _)| *t >= began)
        .collect();
    let hits: Vec<&Value> = fight
        .iter()
        .filter(|(_, v)| kind(v) == "blow" && num(v, "amount") < 0.0)
        .map(|(_, v)| v)
        .collect();
    let heals_landed: f64 = fight
        .iter()
        .filter(|(_, v)| kind(v) == "blow" && num(v, "amount") > 0.0)
        .map(|(_, v)| num(v, "amount"))
        .sum();
    let taken: f64 = hits.iter().map(|v| -num(v, "amount")).sum();
    let last_from = d - LAST;
    let taken_last: f64 = fight
        .iter()
        .filter(|(t, v)| *t >= last_from && kind(v) == "blow" && num(v, "amount") < 0.0)
        .map(|(_, v)| -num(v, "amount"))
        .sum();
    let healed_last: f64 = fight
        .iter()
        .filter(|(t, v)| *t >= last_from && kind(v) == "blow" && num(v, "amount") > 0.0)
        .map(|(_, v)| num(v, "amount"))
        .sum();
    let mut attackers: Vec<String> = Vec::new();
    let mut attacker_ids: Vec<u64> = Vec::new();
    for v in &hits {
        let id = v.get("by_id").and_then(Value::as_u64).unwrap_or(0);
        if !attacker_ids.contains(&id) {
            attacker_ids.push(id);
            attackers.push(
                v.get("by")
                    .and_then(Value::as_str)
                    .unwrap_or("?")
                    .to_owned(),
            );
        }
    }
    let biggest = hits.iter().map(|v| -num(v, "amount")).fold(0.0, f64::max);
    let first_hit = fight
        .iter()
        .find(|(_, v)| kind(v) == "blow" && num(v, "amount") < 0.0)
        .map_or(d, |(t, _)| *t);
    let trap = before
        .iter()
        .find(|(t, v)| kind(v) == "trap" && *t >= began - 10.0)
        .map(|(t, v)| {
            (
                *t,
                v.get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("a trap")
                    .to_owned(),
                v.get("client_knew").and_then(Value::as_bool),
            )
        });
    // Buffs gone: the maximum fell by a twentieth or more in the fight.
    let max_from = max_at(began);
    let max_low = blows
        .iter()
        .filter(|(t, _)| *t >= began)
        .map(|(_, v)| num(v, "max"))
        .fold(f64::MAX, f64::min);
    let buffs_lost = max_from > 0.0 && max_low < f64::MAX && max_low <= 0.95 * max_from;

    let rynth: Vec<(f64, &str)> = fight
        .iter()
        .filter(|(_, v)| kind(v) == "rynth")
        .map(|(t, v)| (*t, text(v)))
        .collect();
    let has = |needle: &str| rynth.iter().filter(|(_, l)| l.contains(needle)).count();
    let buff_casts: Vec<(f64, &str)> = rynth
        .iter()
        .copied()
        .filter(|(_, l)| l.starts_with("Auto-Buff: casting"))
        .collect();
    let rebuffing = has("Rebuffing in the fight");
    let kits = has("Auto-Heal: using");
    let heal_spells = has("Auto-Heal: casting");
    let no_answer = has("had no answer");
    let fizzles = has("did not work");
    let attacks = rynth
        .iter()
        .filter(|(_, l)| {
            l.starts_with("Auto-Combat: casting") || l.starts_with("Auto-Combat: attacking")
        })
        .count();
    let stay_alive = has("Chose Stay alive");
    let stepped_back = has("Stay alive finished: Stepped back");
    let gave_way = has("Stay alive gave way");
    let heal_hold: Vec<f64> = rynth
        .iter()
        .filter(|(_, l)| l.contains("so combat has the turn"))
        .map(|(t, _)| *t)
        .collect();
    let failed_kits = fight
        .iter()
        .filter(|(_, v)| kind(v) == "chat" && text(v).contains("fail to heal"))
        .count();
    let too_busy = fight
        .iter()
        .filter(|(_, v)| kind(v) == "chat" && text(v).contains("too busy"))
        .count();
    // A kit landed when a heal of ten or more came within four seconds of its use.
    let kit_uses: Vec<f64> = rynth
        .iter()
        .filter(|(_, l)| l.starts_with("Auto-Heal: using") && l.ends_with("on health."))
        .map(|(t, _)| *t)
        .collect();
    let kits_landed = kit_uses
        .iter()
        .filter(|&&u| {
            fight.iter().any(|(t, v)| {
                kind(v) == "blow" && num(v, "amount") >= 10.0 && *t > u && *t <= u + 4.0
            })
        })
        .count();
    // The most attackers that hit him within any five seconds.
    let peak_attackers = hits
        .iter()
        .map(|v| {
            let t0 = num(v, "t");
            let mut ids: Vec<u64> = hits
                .iter()
                .filter(|w| (num(w, "t") - t0).abs() <= 2.5)
                .filter_map(|w| w.get("by_id").and_then(Value::as_u64))
                .collect();
            ids.sort_unstable();
            ids.dedup();
            ids.len()
        })
        .max()
        .unwrap_or(0);
    let health_at = |t: f64| {
        fight
            .iter()
            .rfind(|(at, v)| *at <= t && kind(v) == "vitals")
            .map(|(_, v)| num(v, "health"))
    };

    let mut found: Vec<String> = Vec::new();
    if let Some((t, name, knew)) = &trap {
        found.push(format!(
            "{name} fired {:.1} s before the death{}.",
            d - t,
            match knew {
                Some(true) => "; the client knew the plate was there",
                Some(false) => "; the client did not know the plate was there",
                None => "",
            }
        ));
    }
    if buffs_lost {
        found.push(format!(
            "His buffs went in the fight: maximum health fell from {max_from:.0} to {max_low:.0}."
        ));
    }
    found.push(format!(
        "He died {:.1} s after the first blow, taking {taken:.0} damage from {} attacker{} ({}), the biggest blow {biggest:.0}.",
        d - first_hit,
        attacker_ids.len(),
        if attacker_ids.len() == 1 { "" } else { "s" },
        attackers.join(", ")
    ));
    found.push(format!(
        "In the last {LAST:.0} s he took {taken_last:.0} and heals gave back {healed_last:.0}."
    ));
    if !buff_casts.is_empty() {
        found.push(format!(
            "Auto-Buff cast {} buff{} in the fight{}: {}.",
            buff_casts.len(),
            if buff_casts.len() == 1 { "" } else { "s" },
            if rebuffing > 0 {
                ", rebuffing with a monster within 20 metres"
            } else {
                ""
            },
            buff_casts
                .iter()
                .map(|(_, l)| l
                    .trim_start_matches("Auto-Buff: casting ")
                    .trim_end_matches('.'))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    if attacks == 0 {
        found.push("Auto-Combat made no attack in the fight.".to_owned());
    }
    if stay_alive > 0 && stepped_back == 0 {
        found.push(format!(
            "Stay alive wanted to step back {stay_alive} time{} but never did{}.",
            if stay_alive == 1 { "" } else { "s" },
            if gave_way > 0 {
                "; it gave way to Auto-Heal"
            } else {
                ""
            }
        ));
    } else if stay_alive == 0 {
        found.push("Stay alive never chose to step back.".to_owned());
    }
    for t in &heal_hold {
        let h = health_at(*t).unwrap_or(0.0);
        let max = max_at(*t).max(1.0);
        found.push(format!(
            "The heal hold gave combat the turn at {:.0} percent health, {:.1} s before the death.",
            h / max * 100.0,
            d - t
        ));
    }
    if peak_attackers >= 3 {
        found.push(format!(
            "Up to {peak_attackers} monsters hit him within five seconds."
        ));
    }
    if !kit_uses.is_empty() {
        found.push(format!(
            "{kits_landed} of {} kit uses in the fight landed a heal.",
            kit_uses.len()
        ));
    }
    if too_busy > 0 {
        found.push(format!(
            "The game said \"You're too busy\" {too_busy} time{}.",
            if too_busy == 1 { "" } else { "s" }
        ));
    }
    if failed_kits > 0 || no_answer > 0 || fizzles > 0 {
        found.push(format!(
            "Heals went wrong: {failed_kits} kit{} failed, {no_answer} use{} had no answer, {fizzles} spell{} fizzled.",
            if failed_kits == 1 { "" } else { "s" },
            if no_answer == 1 { "" } else { "s" },
            if fizzles == 1 { "" } else { "s" },
        ));
    }

    let mut md = format!("## Death at {d:.1} s\n\n");
    for f in &found {
        md.push_str(&format!("- {f}\n"));
    }
    md.push_str("\nThe fight, in seconds before the death:\n\n");
    for (t, v) in &fight {
        let line = match kind(v) {
            "blow" if num(v, "amount") < 0.0 => format!(
                "{} hits for {:.0}, health {:.0}/{:.0}",
                v.get("by").and_then(Value::as_str).unwrap_or("?"),
                -num(v, "amount"),
                num(v, "health"),
                num(v, "max")
            ),
            "blow" => format!(
                "healed {:.0}, health {:.0}/{:.0}",
                num(v, "amount"),
                num(v, "health"),
                num(v, "max")
            ),
            "trap" => format!(
                "TRAP {}",
                v.get("name").and_then(Value::as_str).unwrap_or("?")
            ),
            "died" => "DIED".to_owned(),
            "rynth" | "chat" | "note" => format!("[{}] {}", kind(v), text(v)),
            _ => continue,
        };
        md.push_str(&format!("- -{:.1}: {line}\n", d - t));
    }
    md.push('\n');

    let analysis = json!({
        "fight_began": began,
        "seconds_from_first_blow": d - first_hit,
        "damage_taken": taken,
        "healed": heals_landed,
        "taken_last_10_s": taken_last,
        "healed_last_10_s": healed_last,
        "attackers": attacker_ids.len(),
        "attacker_names": attackers,
        "biggest_blow": biggest,
        "trap": trap.as_ref().map(|(t, n, k)| json!({"t": t, "name": n, "client_knew": k})),
        "buffs_lost": buffs_lost,
        "max_health": [max_from, if max_low < f64::MAX { max_low } else { max_from }],
        "buffs_cast_in_fight": buff_casts.len(),
        "rebuffing_in_fight": rebuffing > 0,
        "kits_used": kits,
        "kits_landed": kits_landed,
        "too_busy": too_busy,
        "peak_attackers": peak_attackers,
        "heal_spells_cast": heal_spells,
        "kits_failed": failed_kits,
        "heals_without_answer": no_answer,
        "fizzles": fizzles,
        "attacks": attacks,
        "stay_alive_chosen": stay_alive,
        "stepped_back": stepped_back,
        "heal_hold_turns": heal_hold.len(),
        "found": found,
    });
    (analysis, md)
}

/// The deaths of a recorded run, from its `events.jsonl`: each one's analysis and the readable
/// account of them all.
///
/// # Errors
/// A file that does not read.
pub fn recorded(events: &std::path::Path) -> Result<(Vec<Value>, String), String> {
    let text = std::fs::read_to_string(events).map_err(|e| format!("{}: {e}", events.display()))?;
    let mut timeline: Vec<(f64, Value)> = text
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .map(|v| (num(&v, "t"), v))
        .collect();
    timeline.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut all = Vec::new();
    let mut md = String::new();
    for d in timeline
        .iter()
        .filter(|(_, v)| kind(v) == "died")
        .map(|(t, _)| *t)
        .collect::<Vec<_>>()
    {
        let (a, m) = death(d, &timeline);
        all.push(a);
        md.push_str(&m);
    }
    Ok((all, md))
}
