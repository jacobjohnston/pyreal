//! Plans seeded random journeys as Navigate does and writes a line of JSON for each.
//!
//! The run can be stopped and started again: journeys already in the file are passed over. With
//! `--scenarios DIR` the journeys are not planned but written there as rynth-sim party scenarios,
//! to be walked. With `--hold-while NAME` no journey starts while a process of that name runs.
//! Navigate asks for a place where its list has it; `--flat` asks at height 0, as it once did.
//! `--walker` plans every journey as the character the scenarios walk with.

use std::collections::BTreeSet;
use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use pyreal_navigation::PortalWorld;
use pyreal_testkit::nav_sweep::{World, WALKER};

const USAGE: &str = "usage: pyreal-nav-sweep --era eor|2005|launch --dats DIR --places FILE.tsv \
--out FILE.jsonl [--seed S] [--count N] [--only INDEX] [--threads T] [--hints] [--check] [--scenarios DIR] \
[--hold-while NAME] [--flat] [--walker]";

/// Who walks a journey written as a scenario, and the most game minutes it takes.
const RECIPE: &str = "two-handed";
const MINUTES: f64 = 60.0;

struct Asked {
    era: PortalWorld,
    dats: PathBuf,
    places: PathBuf,
    out: PathBuf,
    seed: u64,
    count: u64,
    only: Option<u64>,
    threads: usize,
    hints: bool,
    check: bool,
    flat: bool,
    walker: bool,
    hold: Option<String>,
    scenarios: Option<PathBuf>,
}

fn asked() -> Option<Asked> {
    let (mut era, mut dats, mut places, mut out) = (None, None, None, None);
    let (mut seed, mut count, mut only, mut threads) = (1, 1000, None, 1);
    let (mut hints, mut check, mut hold, mut scenarios) = (false, false, None, None);
    let (mut flat, mut walker) = (false, false);
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--hints" => hints = true,
            "--check" => check = true,
            "--flat" => flat = true,
            "--walker" => walker = true,
            _ => {
                let v = args.next()?;
                match a.as_str() {
                    "--era" => {
                        era = Some(match v.as_str() {
                            "eor" => PortalWorld::Eor,
                            "2005" => PortalWorld::Infiltration,
                            "launch" => PortalWorld::Launch,
                            _ => return None,
                        });
                    }
                    "--dats" => dats = Some(v.into()),
                    "--places" => places = Some(v.into()),
                    "--out" => out = Some(v.into()),
                    "--seed" => seed = v.parse().ok()?,
                    "--count" => count = v.parse().ok()?,
                    "--only" => only = Some(v.parse().ok()?),
                    "--threads" => threads = v.parse().ok()?,
                    "--hold-while" => hold = Some(v),
                    "--scenarios" => scenarios = Some(v.into()),
                    _ => return None,
                }
            }
        }
    }
    Some(Asked {
        era: era?,
        dats: dats?,
        places: places?,
        out: out.or_else(|| scenarios.clone())?,
        seed,
        count,
        only,
        threads,
        hints,
        check,
        flat,
        walker,
        hold,
        scenarios,
    })
}

/// Whether a process named `name` runs.
fn runs(name: &str) -> bool {
    std::process::Command::new("pgrep")
        .args(["-x", name])
        .output()
        .is_ok_and(|o| !o.stdout.is_empty())
}

/// Wait while the process `--hold-while` names runs.
fn held(a: &Asked) {
    while a.hold.as_deref().is_some_and(runs) {
        std::thread::sleep(Duration::from_secs(15));
    }
}

fn run(a: &Asked) -> Result<(), String> {
    held(a);
    let text = std::fs::read_to_string(&a.places).map_err(|e| e.to_string())?;
    let world = World::open(a.era, &a.dats, &text)?;
    if let Some(dir) = &a.scenarios {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        for i in a.only.map_or(0..a.count, |i| i..i + 1) {
            let trip = world.trip(a.seed, i);
            let goal = (!a.flat).then(|| world.goal(&trip.to));
            let text = trip.scenario(a.seed, RECIPE, MINUTES, goal);
            std::fs::write(dir.join(format!("journey-{i}.toml")), text)
                .map_err(|e| e.to_string())?;
        }
        return Ok(());
    }
    let done: BTreeSet<u64> = std::fs::read_to_string(&a.out)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter_map(|v| v.get("index")?.as_u64())
        .collect();
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&a.out)
        .map_err(|e| format!("{}: {e}", a.out.display()))?;
    let file = Mutex::new(file);
    let next = AtomicU64::new(a.only.unwrap_or(0));
    let end = a.only.map_or(a.count, |i| i + 1);
    std::thread::scope(|s| {
        for _ in 0..a.threads.max(1) {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                if i >= end {
                    break;
                }
                if a.only.is_none() && done.contains(&i) {
                    continue;
                }
                held(a);
                let mut trip = world.trip(a.seed, i);
                if a.walker {
                    trip.who = WALKER;
                    (trip.lifestone, trip.portal) = (None, None);
                }
                let line = world.plan(&trip, a.hints, a.check, a.flat).unwrap_or_else(
                    |e| serde_json::json!({"index": i, "result": "error", "why": e}),
                );
                if a.only.is_some() {
                    println!("{line:#}");
                } else if let Ok(mut f) = file.lock() {
                    let _ = writeln!(f, "{line}");
                }
            });
        }
    });
    Ok(())
}

fn main() -> ExitCode {
    let Some(a) = asked() else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    match run(&a) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("nav-sweep: {e}");
            ExitCode::FAILURE
        }
    }
}
