//! Runs a rynth-sim scenario: `cargo xtask rynth-sim <scenario> [--minutes M] [--seed S]`.
//!
//! The client with RynthSuite and the `empyrean-sim` server run headless on one virtual clock. It
//! prints a line each game minute and writes `results.json` and `events.jsonl` to the run's
//! folder. `party/<scenario>` runs several players' clients in one world.

use std::path::PathBuf;
use std::process::ExitCode;

use pyreal_testkit::rynth_sim::{self, party, scenario, RunPaths, Scenario};

const USAGE: &str = "usage: pyreal-rynth-sim <scenario or file.toml> --server <empyrean-sim> \
--pack <world.pack> [--dats DIR] [--later DIR] [--era launch|infiltration|eor] [--out DIR] [--character backup] [--minutes M] [--seed S] [--what-if no-traps] [--set section.key=value]... [--rule key=value]... \
[--interface] [--quiet] \
| --list \
| --analyse <events.jsonl> [<analysis.json>]";

fn main() -> ExitCode {
    pyreal_testkit::rynth_sim::trace::install();
    let mut name = None;
    let mut server = None;
    let mut pack = None;
    let mut dats = None;
    let mut later = None;
    let mut era = None;
    let mut out = None;
    let mut character = None;
    let mut minutes = None;
    let mut seed = 1_u64;
    let mut quiet = false;
    let mut interface = false;
    let mut what_if = Vec::new();
    let mut changes = Vec::new();
    let mut rules = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--server" => server = args.next().map(PathBuf::from),
            "--pack" => pack = args.next().map(PathBuf::from),
            "--dats" => dats = args.next().map(PathBuf::from),
            "--later" => later = args.next().map(PathBuf::from),
            "--era" => match args
                .next()
                .and_then(|e| pyreal_primitives::EraId::parse(&e))
            {
                Some(e) => era = Some(e),
                None => return fail("--era takes launch, infiltration or eor"),
            },
            "--out" => out = args.next().map(PathBuf::from),
            "--character" => character = args.next(),
            "--minutes" => match args.next().and_then(|m| m.parse::<f64>().ok()) {
                Some(m) => minutes = Some(m),
                None => return fail("--minutes takes a number"),
            },
            "--seed" => match args.next().and_then(|s| s.parse().ok()) {
                Some(s) => seed = s,
                None => return fail("--seed takes a whole number"),
            },
            "--quiet" => quiet = true,
            "--interface" => interface = true,
            "--rule" => match args.next() {
                Some(c) => rules.push(c),
                None => return fail("--rule takes key=value"),
            },
            "--set" => match args.next() {
                Some(c) => changes.push(c),
                None => return fail("--set takes section.key=value"),
            },
            "--what-if" => match args.next() {
                Some(w) => what_if.push(w),
                None => return fail("--what-if takes a what-if's name (no-traps)"),
            },
            "--analyse" => {
                let Some(events) = args.next() else {
                    return fail("--analyse takes a run's events.jsonl");
                };
                return match rynth_sim::analysis::recorded(std::path::Path::new(&events)) {
                    Ok((all, md)) => {
                        println!("{md}");
                        if let Some(json) = args.next() {
                            let _ = std::fs::write(
                                json,
                                serde_json::to_string_pretty(&all).unwrap_or_default(),
                            );
                        }
                        ExitCode::SUCCESS
                    }
                    Err(e) => fail(&e),
                };
            }
            "--list" => {
                if let Ok(entries) = std::fs::read_dir(scenario::folder()) {
                    let mut names: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
                    names.sort();
                    for p in names {
                        if let Ok(s) = Scenario::read(&p) {
                            println!("{:<24} {}", s.name, s.about);
                        }
                    }
                }
                if let Ok(entries) = std::fs::read_dir(party::script::folder()) {
                    let mut names: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
                    names.sort();
                    for p in names {
                        if let Ok(p) = party::Party::read(&p) {
                            println!("party/{:<18} {}", p.name, p.about);
                        }
                    }
                }
                return ExitCode::SUCCESS;
            }
            other if !other.starts_with('-') => name = Some(other.to_owned()),
            _ => return fail(USAGE),
        }
    }
    let (Some(name), Some(server), Some(pack)) = (name, server, pack) else {
        return fail(USAGE);
    };
    // The suite's folder must be the run's own: a player's named folder would be written to.
    if std::env::var_os("PYREAL_RYNTHSUITE_DIR").is_some_and(|v| !v.is_empty()) {
        return fail("PYREAL_RYNTHSUITE_DIR is set; unset it so the run keeps to its own folder");
    }
    let path = if name.ends_with(".toml") {
        PathBuf::from(&name)
    } else {
        scenario::folder().join(format!("{name}.toml"))
    };
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    let support = home.join("Library/Application Support");
    let run_name = path.file_stem().unwrap_or_default().to_string_lossy();
    let paths = RunPaths {
        server,
        dats: dats.unwrap_or_else(pyreal_dat::testing::dat_dir),
        later,
        era,
        pack,
        out: out.unwrap_or_else(|| {
            PathBuf::from("target/rynth-sim").join(format!("{run_name}-{seed}"))
        }),
        player_settings: support.join("Pyreal"),
        player_suite: support.join("RynthSuite"),
    };
    if path.parent().is_some_and(|p| p.ends_with("party")) {
        return match party::Party::read(&path) {
            Ok(mut p) => {
                p.minutes = minutes.unwrap_or(p.minutes);
                ended(party::run(&p, &paths, seed, quiet))
            }
            Err(e) => fail(&e),
        };
    }
    let mut s = match Scenario::read(&path) {
        Ok(s) => s,
        Err(e) => return fail(&e),
    };
    if let Some(m) = minutes {
        s.minutes = m;
    }
    if let Some(c) = character {
        s.character = c;
    }
    s.what_if.extend(what_if);
    s.interface |= interface;
    for c in &changes {
        if let Err(e) = s.set(c) {
            return fail(&e);
        }
    }
    for c in &rules {
        if let Err(e) = s.set_rule(c) {
            return fail(&e);
        }
    }
    ended(rynth_sim::run(&s, &paths, seed, quiet))
}

fn ended(results: Result<rynth_sim::report::Results, String>) -> ExitCode {
    match results {
        Ok(r) => {
            println!("{}", r.summary);
            println!("results: {}", r.path.display());
            if r.passed {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Err(e) => fail(&e),
    }
}

fn fail(text: &str) -> ExitCode {
    eprintln!("pyreal-rynth-sim: {text}");
    ExitCode::from(2)
}
