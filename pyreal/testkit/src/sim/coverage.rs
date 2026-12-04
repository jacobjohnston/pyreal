//! The coverage file: each bot feature, each activity and each high-impact row of the gap review
//! mapped to its scenarios, with the known gaps. `coverage.toml` is written from the scenarios
//! (`cargo xtask sim --write-coverage`), and [`problems`] finds it wanting when a feature or an activity has no
//! scenario, a scenario names a row the review doesn't have, or the file is out of date.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use pyreal_plugin_api::BotFeature;

use super::scenario::{Activity, Scenario};

/// The file as committed.
pub const FILE: &str = include_str!("coverage.toml");

/// The second file, for the scenarios added after the first version, as committed.
pub const MORE_FILE: &str = include_str!("coverage-more.toml");

/// The review's high-impact rows: id, status, and what Pyreal does (our own wording).
pub const HIGH_ROWS: &str = include_str!("high_rows.tsv");

/// How a known gap with no row in the review begins: a Pyreal feature not built yet.
pub const PYREAL_ONLY: &str = "pyreal:";

/// The review's areas, by the prefix a row id carries.
pub const AREAS: [&str; 6] = [
    "buffheal",
    "combatmanager",
    "combatparts",
    "loot",
    "nav",
    "session",
];

/// The high-impact rows: id, status and what Pyreal does.
#[must_use]
pub fn high_rows() -> Vec<(&'static str, &'static str, &'static str)> {
    HIGH_ROWS
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .filter_map(|l| {
            let mut f = l.splitn(3, '\t');
            Some((f.next()?, f.next()?, f.next()?))
        })
        .collect()
}

fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

fn names(list: &[&str]) -> String {
    format!(
        "[{}]",
        list.iter().map(|n| quote(n)).collect::<Vec<_>>().join(", ")
    )
}

/// The coverage file `scenarios` make.
#[must_use]
pub fn write(scenarios: &[Scenario]) -> String {
    let mut s = String::new();
    let _ = writeln!(
        s,
        "# Bot simulator coverage: each feature, activity and high-impact gap row, and its scenarios.\n\
         # Written by `cargo xtask sim --write-coverage` from pyreal/testkit/src/sim/scenarios.rs; don't edit.\n\
         # A scenario under [gaps] fails on today's engine for the rows it names; the lane that\n\
         # closes them clears its `gap` and writes this file again."
    );
    let _ = writeln!(s, "\n[features]");
    for f in BotFeature::ALL {
        let list: Vec<&str> = scenarios
            .iter()
            .filter(|x| x.features.contains(&f))
            .map(|x| x.name)
            .collect();
        let _ = writeln!(s, "{} = {}", f.key(), names(&list));
    }
    let _ = writeln!(s, "\n[activities]");
    for a in Activity::ALL {
        let list: Vec<&str> = scenarios
            .iter()
            .filter(|x| x.activities.contains(&a))
            .map(|x| x.name)
            .collect();
        let _ = writeln!(s, "{} = {}", quote(a.name()), names(&list));
    }
    let _ = writeln!(s, "\n[gaps]");
    for x in scenarios.iter().filter(|x| x.gap.is_some()) {
        let _ = writeln!(
            s,
            "{} = {}",
            quote(x.name),
            quote(x.gap.unwrap_or_default())
        );
    }
    let _ = writeln!(
        s,
        "\n# High-impact rows: status in the review, then the scenarios that cover them."
    );
    let _ = writeln!(s, "[rows]");
    for (id, status, _) in high_rows() {
        let list: Vec<&str> = scenarios
            .iter()
            .filter(|x| x.rows.contains(&id))
            .map(|x| x.name)
            .collect();
        let _ = writeln!(
            s,
            "{} = {{ status = {}, scenarios = {} }}",
            quote(id),
            quote(status),
            names(&list)
        );
    }
    s
}

/// The second coverage file `scenarios` make: the same tables, for the newer scenarios.
#[must_use]
pub fn write_more(scenarios: &[Scenario]) -> String {
    let all = write(scenarios);
    let body = all.split_once("\n\n").map_or(all.as_str(), |(_, b)| b);
    format!(
        "# Bot simulator coverage of the scenarios added after the first version (world, lanes, retail).\n\
         # Written by `cargo xtask sim --write-coverage`; don't edit. coverage.toml has the first version's.\n\n{body}"
    )
}

/// What is wrong with the newer scenarios' coverage: rows, gaps and a file out of date.
#[must_use]
pub fn problems_more(scenarios: &[Scenario], committed: &str) -> Vec<String> {
    let mut out: Vec<String> = problems(scenarios, &write(scenarios))
        .into_iter()
        .filter(|p| !p.contains("has no scenario"))
        .collect();
    if write_more(scenarios) != committed.replace("\r\n", "\n") {
        out.push(
            "pyreal/testkit/src/sim/coverage-more.toml is out of date: run `cargo xtask sim --write-coverage`"
                .to_owned(),
        );
    }
    out
}

/// What is wrong with the coverage of `scenarios`, as lines; empty when nothing is.
#[must_use]
pub fn problems(scenarios: &[Scenario], committed: &str) -> Vec<String> {
    let mut out = Vec::new();
    for f in BotFeature::ALL {
        if !scenarios.iter().any(|x| x.features.contains(&f)) {
            out.push(format!(
                "the feature {} ({}) has no scenario",
                f.key(),
                f.name()
            ));
        }
    }
    for a in Activity::ALL {
        if !scenarios.iter().any(|x| x.activities.contains(&a)) {
            out.push(format!("the activity {} has no scenario", a.name()));
        }
    }
    let mut seen = BTreeMap::new();
    for x in scenarios {
        if seen.insert(x.name, ()).is_some() {
            out.push(format!("two scenarios are named {}", x.name));
        }
        for r in x.rows {
            let ok = r.split_once(':').is_some_and(|(area, n)| {
                AREAS.contains(&area) && n.parse::<u32>().is_ok_and(|n| n > 0)
            });
            if !ok {
                out.push(format!(
                    "{} names the row {r}, which isn't an area:number id",
                    x.name
                ));
            }
        }
        if let Some(g) = x.gap {
            if !AREAS.iter().any(|a| g.contains(&format!("{a}:"))) && !g.starts_with(PYREAL_ONLY) {
                out.push(format!(
                    "{}'s known gap names no inventory row (or starts {PYREAL_ONLY:?} for a gap the review has no row for): {g}",
                    x.name
                ));
            }
        }
    }
    if write(scenarios) != committed.replace("\r\n", "\n") {
        out.push(
            "pyreal/testkit/src/sim/coverage.toml is out of date: run `cargo xtask sim --write-coverage`"
                .to_owned(),
        );
    }
    out
}
