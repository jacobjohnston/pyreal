//! Runs bot simulator scenarios: `cargo xtask sim <scenario> [--speed N|max] [--seed S]`.
//!
//! It prints a running summary each sim minute and writes the report (the numbers, the checks and
//! every automation log line with its sim time) to `target/sim/<scenario>-<seed>.txt`.

use std::path::PathBuf;
use std::process::ExitCode;

use pyreal_testkit::sim::{coverage, scenario, scenarios, Pace, Speed};

const USAGE: &str =
    "usage: pyreal-sim <scenario>... | --all | --list | --coverage | --write-coverage \
[--speed N|max] [--seed S] [--out DIR] [--quiet]";

fn main() -> ExitCode {
    let mut names = Vec::new();
    let mut speed = Speed::Max;
    let mut seed = 1;
    let mut out = PathBuf::from("target/sim");
    let mut verbose = true;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--speed" => match args.next().as_deref().and_then(Speed::parse) {
                Some(s) => speed = s,
                None => return fail("--speed takes a multiple of real time or max"),
            },
            "--seed" => match args.next().and_then(|s| s.parse().ok()) {
                Some(s) => seed = s,
                None => return fail("--seed takes a whole number"),
            },
            "--out" => match args.next() {
                Some(d) => out = PathBuf::from(d),
                None => return fail("--out takes a folder"),
            },
            "--quiet" => verbose = false,
            "--list" => {
                for s in scenario::every() {
                    let gap = s
                        .gap
                        .map_or(String::new(), |g| format!(" [known gap: {g}]"));
                    println!("{:<34} {}{gap}", s.name, s.about);
                }
                return ExitCode::SUCCESS;
            }
            "--coverage" => {
                let more: Vec<_> = scenario::more().collect();
                let mut p = coverage::problems(scenarios::ALL, coverage::FILE);
                p.extend(coverage::problems_more(&more, coverage::MORE_FILE));
                for l in &p {
                    println!("{l}");
                }
                return if p.is_empty() {
                    println!("coverage holds");
                    ExitCode::SUCCESS
                } else {
                    ExitCode::FAILURE
                };
            }
            "--write-coverage" => {
                let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/sim");
                let more: Vec<_> = scenario::more().collect();
                for (file, text) in [
                    ("coverage.toml", coverage::write(scenarios::ALL)),
                    ("coverage-more.toml", coverage::write_more(&more)),
                ] {
                    let path = dir.join(file);
                    if let Err(e) = std::fs::write(&path, text) {
                        return fail(&format!("{}: {e}", path.display()));
                    }
                    println!("wrote {}", path.display());
                }
                return ExitCode::SUCCESS;
            }
            "--all" => {
                let data = std::env::var_os("PYREAL_TEST_DAT_DIR").is_some();
                names.extend(
                    scenario::every()
                        .filter(|s| data || !scenario::needs_retail_data(s))
                        .map(|s| s.name.to_owned()),
                );
            }
            "-h" | "--help" => {
                println!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            _ if a.starts_with('-') => return fail(&format!("unknown option {a}")),
            _ => names.push(a),
        }
    }
    if names.is_empty() {
        return fail("name a scenario (--list lists them)");
    }
    if std::fs::create_dir_all(&out).is_err() {
        return fail(&format!("can't make {}", out.display()));
    }
    let mut unexpected = 0;
    for name in names {
        let Some(s) = scenario::find(&name) else {
            return fail(&format!("no scenario named {name} (--list lists them)"));
        };
        println!("{name}: seed {seed}, speed {}", speed.name());
        let r = scenario::run(
            &s,
            &Pace {
                seed,
                speed,
                verbose,
                watch: None,
            },
        );
        let file = out.join(format!("{name}-{seed}.txt"));
        if let Err(e) = std::fs::write(&file, r.text()) {
            return fail(&format!("{}: {e}", file.display()));
        }
        println!("{}", r.metrics.summary(r.sim_secs));
        for c in r.metrics.checks.iter().filter(|c| !c.ok) {
            println!("  FAIL {}: {}", c.what, c.detail);
        }
        let verdict = match (r.passed(), s.gap) {
            (true, None) => "passed".to_owned(),
            (false, None) => {
                unexpected += 1;
                "FAILED".to_owned()
            }
            (false, Some(g)) => format!("failed as expected: {g}"),
            (true, Some(g)) => {
                unexpected += 1;
                format!("PASSES, but is marked as the known gap {g}: clear it")
            }
        };
        println!(
            "{name}: {verdict}; {} of sim time in {:.2} s ({:.0} times real time); report {}",
            pyreal_testkit::sim::report::clock(r.sim_secs),
            r.wall_secs,
            r.times(),
            file.display()
        );
    }
    if unexpected == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn fail(why: &str) -> ExitCode {
    eprintln!("pyreal-sim: {why}\n{USAGE}");
    ExitCode::from(2)
}
