//! Watches a bot simulator scenario in the real client: `cargo xtask sim --sim <scenario>
//! [--speed N] [--seed S] [--headless --capture PICTURE.png --at SECONDS] [--size WxH]`.
//!
//! Dev-only, like the rest of the testkit; see `pyreal_testkit::sim::watch` for the design.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use pyreal_testkit::sim::watch::{Options, Viewer, WatchRef};
use pyreal_testkit::sim::{scenario, Pace, Speed};

const USAGE: &str = "usage: pyreal-watch --sim <scenario> [--speed N|max] [--seed S] \
[--headless --capture PICTURE.png --at SECONDS] [--size WxH]";

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}\n{USAGE}");
            std::process::ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let mut name = None;
    let mut speed = Speed::Times(1.0);
    let mut seed = 1;
    let mut headless = false;
    let mut capture: Option<PathBuf> = None;
    let mut at = 10.0;
    let (mut width, mut height) = (1280, 720);
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let mut value = || args.next().ok_or(format!("{a} takes a value"));
        match a.as_str() {
            "--sim" => name = Some(value()?),
            "--speed" => speed = Speed::parse(&value()?).ok_or("--speed takes N or max")?,
            "--seed" => {
                seed = value()?
                    .parse()
                    .map_err(|_| "--seed takes a whole number")?
            }
            "--headless" => headless = true,
            "--capture" => capture = Some(PathBuf::from(value()?)),
            "--at" => at = value()?.parse().map_err(|_| "--at takes seconds")?,
            "--size" => {
                let v = value()?;
                let (w, h) = v.split_once('x').ok_or("--size takes WxH")?;
                width = w.parse().map_err(|_| "--size takes WxH")?;
                height = h.parse().map_err(|_| "--size takes WxH")?;
            }
            _ => return Err(format!("unknown argument {a}")),
        }
    }
    let name = name.ok_or("--sim names the scenario")?;
    let s = scenario::find(&name).ok_or(format!("no scenario named {name}"))?;
    if capture.is_some() && !headless {
        return Err("--capture reads the offscreen picture and needs --headless".into());
    }
    let viewer = Viewer::new(Options {
        scenario: name.clone(),
        headless,
        width,
        height,
        capture: capture.map(|p| (at, p)),
    })?;
    let watch = WatchRef(Rc::new(RefCell::new(viewer)));
    println!("{name}: seed {seed}, speed {}", speed.name());
    let r = scenario::run(
        &s,
        &Pace {
            seed,
            speed,
            verbose: true,
            watch: Some(watch),
        },
    );
    println!("{}", r.metrics.summary(r.sim_secs));
    Ok(())
}
