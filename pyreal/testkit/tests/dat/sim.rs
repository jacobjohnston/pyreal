//! The bot simulator's scenarios in places from the retail data: patrols per era, furnished
//! dungeons and hunts, each held to its verdict (a known gap asserting that it still fails).

use pyreal_testkit::sim::{scenario, Pace};

fn verdict(name: &str) {
    let s = scenario::find(name).unwrap_or_else(|| panic!("no scenario named {name}"));
    let r = scenario::run(&s, &Pace::headless(1));
    match s.gap {
        None => assert!(r.passed(), "{}", r.text()),
        Some(g) => assert!(
            !r.passed(),
            "{name} passes now: clear its known gap ({g}) and run `cargo xtask sim --write-coverage`\n{}",
            r.text()
        ),
    }
}

#[test]
fn glenden_wood_patrol_eor() {
    verdict("glenden-wood-patrol-eor");
}

#[test]
fn glenden_wood_patrol_2005() {
    verdict("glenden-wood-patrol-2005");
}

#[test]
fn glenden_wood_patrol_1999() {
    verdict("glenden-wood-patrol-1999");
}

#[test]
fn glenden_wood_hunt_eor() {
    verdict("glenden-wood-hunt-eor");
}

#[test]
fn glenden_wood_kills_looted_eor() {
    verdict("glenden-wood-kills-looted-eor");
}

#[test]
fn glenden_wood_patrol_round_eor() {
    verdict("glenden-wood-patrol-round-eor");
}

#[test]
fn magma_tubes_patrol_1999() {
    verdict("magma-tubes-patrol-1999");
}

#[test]
fn virindi_fort_levers_2005() {
    verdict("virindi-fort-levers-2005");
}

#[test]
fn crater_caves_patrol_eor() {
    verdict("crater-caves-patrol-eor");
}

#[test]
fn holtburg_hunt_eor() {
    verdict("holtburg-hunt-eor");
}

#[test]
fn every_retail_scenario_has_its_test() {
    let tested = [
        "glenden-wood-patrol-round-eor",
        "glenden-wood-patrol-eor",
        "glenden-wood-patrol-2005",
        "glenden-wood-patrol-1999",
        "glenden-wood-hunt-eor",
        "glenden-wood-kills-looted-eor",
        "magma-tubes-patrol-1999",
        "virindi-fort-levers-2005",
        "crater-caves-patrol-eor",
        "holtburg-hunt-eor",
    ];
    for s in pyreal_testkit::sim::scenarios_retail::ALL
        .iter()
        .chain(pyreal_testkit::sim::scenarios_nav::RETAIL)
    {
        assert!(
            tested.contains(&s.name),
            "{} has no test in tests/dat/sim.rs",
            s.name
        );
    }
}
