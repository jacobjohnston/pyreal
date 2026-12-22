//! rynth-sim's own pieces with no server: its scenarios read, and its record of a run counts time
//! stuck, portal jumps, kills, loot and what led up to a death from the server's facts.

use pyreal_testkit::rynth_sim::report::Recorder;
use pyreal_testkit::rynth_sim::{party, scenario, Scenario};
use serde_json::{json, Value};

/// A fresh folder of this test's own.
fn scratch(tag: &str) -> std::path::PathBuf {
    let p = std::env::temp_dir().join(format!("rynth-sim-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).expect("a scratch folder");
    p
}

fn tusker() -> Scenario {
    Scenario::read(&scenario::folder().join("tusker-holding.toml")).expect("the scenario reads")
}

/// The character's place each second, as the server tells it.
fn at(t: f64, cell: u32, x: f64, y: f64) -> Value {
    json!({"t": t, "kind": "vitals", "health": 200, "stamina": 100, "mana": 100,
           "cell": cell, "x": x, "y": y, "z": 0.0})
}

#[test]
fn every_carried_scenario_reads_and_names_only_real_features() {
    let mut n = 0;
    for e in std::fs::read_dir(scenario::folder()).expect("the scenarios folder") {
        let path = e.expect("an entry").path();
        // The scenarios of several clients, read below.
        if path.is_dir() {
            continue;
        }
        let s = Scenario::read(&path).unwrap_or_else(|e| panic!("{e}"));
        for step in &s.steps {
            Scenario::features(&step.on).unwrap_or_else(|e| panic!("{}: {e}", s.name));
            Scenario::features(&step.off).unwrap_or_else(|e| panic!("{}: {e}", s.name));
        }
        n += 1;
    }
    assert!(n >= 1, "no scenario is carried");
}

#[test]
fn every_carried_party_scenario_reads() {
    let mut n = 0;
    for e in std::fs::read_dir(party::script::folder()).expect("the party folder") {
        let path = e.expect("an entry").path();
        if path.extension().is_some_and(|x| x == "toml") {
            party::script::Party::read(&path).unwrap_or_else(|e| panic!("{e}"));
            n += 1;
        }
    }
    assert!(n >= 1, "no party scenario is carried");
}

#[test]
fn a_run_record_counts_stuck_time_only_while_patrolling_and_a_teleport_as_a_jump() {
    let out = scratch("stuck");
    let s = tusker();
    let mut rec = Recorder::new(&s, 1, &out, &json!({})).expect("a record");
    // Ten seconds standing before the patrol is not stuck; forty standing during it is.
    for i in 0..10 {
        rec.fact(&at(f64::from(i), 0x5B48_0384, 10.0, 10.0));
    }
    rec.moving(10.0, true);
    for i in 10..50 {
        rec.fact(&at(f64::from(i), 0x5B48_0384, 10.0, 10.0));
    }
    // Twenty metres walked, then forty seconds standing in a fight, which is not stuck.
    rec.fact(&at(50.0, 0x5B48_0384, 30.0, 10.0));
    for i in 51..91 {
        rec.fact(&at(f64::from(i), 0x5B48_0384, 30.0, 10.0));
    }
    rec.fact(&json!({"t": 70.0, "kind": "blow", "by": "Rampager", "amount": -9, "health": 200}));
    // Then a teleport to another landblock.
    rec.fact(&at(91.0, 0xEA7B_0001, 9.0, 23.0));
    let r = rec.finish(91.0, 1.0).expect("results");
    let v: Value =
        serde_json::from_slice(&std::fs::read(&r.path).expect("results.json")).expect("json");
    let stuck = v["stuck"]["seconds"].as_f64().unwrap_or_default();
    assert!((39.0..=40.0).contains(&stuck), "stuck {stuck}");
    assert!((v["distance_m"].as_f64().unwrap_or_default() - 20.0).abs() < 1e-6);
    assert_eq!(v["portal_jumps"].as_array().map(Vec::len), Some(1));
    let _ = std::fs::remove_dir_all(out);
}

#[test]
fn a_death_names_its_last_blow_and_keeps_the_trap_and_lines_before_it() {
    let out = scratch("death");
    let s = tusker();
    let mut rec = Recorder::new(&s, 1, &out, &json!({})).expect("a record");
    rec.fact(&at(100.0, 0x5B48_0369, 283.0, -69.0));
    rec.fact(&json!({"t": 101.0, "kind": "trap", "name": "Tusker's Friend", "cell": 0x5B48_0369}));
    rec.note(101.5, "step", "a line of the run's own");
    rec.fact(&json!({"t": 102.0, "kind": "blow", "by": "Rampager", "amount": -53, "health": 0}));
    rec.fact(&json!({"t": 102.0, "kind": "died", "deaths": 1}));
    rec.fact(&json!({"t": 150.0, "kind": "kill", "name": "Rampager"}));
    rec.fact(&json!({"t": 151.0, "kind": "got", "name": "Gold Pea", "count": 3, "value": 30}));
    let r = rec.finish(160.0, 1.0).expect("results");
    let v: Value =
        serde_json::from_slice(&std::fs::read(&r.path).expect("results.json")).expect("json");
    assert!(!r.passed, "a death fails the run");
    assert_eq!(v["passed"], false);
    let death = &v["deaths"][0];
    assert_eq!(death["killed_by"], "Rampager");
    assert!(
        death["analysis"]["found"].as_array().is_some_and(|f| f
            .iter()
            .any(|l| l.as_str().is_some_and(|l| l.contains("Tusker's Friend")))),
        "{}",
        death["analysis"]
    );
    assert!(
        out.join("deaths.md").exists(),
        "the readable account is written"
    );
    let kinds: Vec<&str> = death["lead_up"]
        .as_array()
        .map(|l| l.iter().filter_map(|e| e["kind"].as_str()).collect())
        .unwrap_or_default();
    assert!(
        kinds.contains(&"trap") && kinds.contains(&"note"),
        "{kinds:?}"
    );
    assert_eq!(v["kills"]["total"], 1);
    assert_eq!(v["loot"]["count"], 3);
    assert_eq!(v["loot"]["value"], 30);
    let _ = std::fs::remove_dir_all(out);
}

#[test]
fn a_setting_given_on_the_command_line_lands_in_its_section() {
    let mut s = tusker();
    s.set("auto_heal.health_below=80").expect("a setting");
    s.set("auto_combat.blast_range=10.0").expect("a setting");
    assert!(s.set("no_section_here=1").is_err());
    assert_eq!(
        s.settings["auto_heal"]["health_below"].as_integer(),
        Some(80)
    );
    assert_eq!(
        s.settings["auto_combat"]["blast_range"].as_float(),
        Some(10.0)
    );
}

#[test]
fn a_recorded_run_is_analysed_again_from_its_events() {
    let out = scratch("again");
    let events = out.join("events.jsonl");
    let lines = [
        json!({"t": 10.0, "kind": "vitals", "health": 238, "cell": 1, "x": 0.0, "y": 0.0, "z": 0.0}),
        json!({"t": 11.0, "kind": "blow", "by": "Rampager", "by_id": 7, "amount": -120, "health": 118, "max": 238}),
        json!({"t": 11.5, "kind": "rynth", "text": "Auto-Heal: using Treated Healing Kit on health."}),
        json!({"t": 12.0, "kind": "blow", "by": "Rampager", "by_id": 8, "amount": -118, "health": 0, "max": 238}),
        json!({"t": 12.0, "kind": "died", "deaths": 1}),
    ];
    std::fs::write(
        &events,
        lines
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n"),
    )
    .expect("events written");
    let (all, md) =
        pyreal_testkit::rynth_sim::analysis::recorded(&events).expect("the run is read");
    assert_eq!(all.len(), 1);
    assert_eq!(all[0]["kits_used"], 1);
    assert_eq!(all[0]["kits_landed"], 0);
    assert!(
        md.contains("0 of 1 kit uses in the fight landed a heal."),
        "{md}"
    );
    let _ = std::fs::remove_dir_all(out);
}

#[test]
fn a_monster_rule_change_lands_in_every_rule_of_the_runs_own_list() {
    let out = scratch("rules");
    let list = out
        .join("RynthSuite")
        .join("Sim")
        .join("Character")
        .join("Lists")
        .join("monsters");
    std::fs::create_dir_all(&list).expect("a list folder");
    std::fs::write(
        list.join("default.toml"),
        "format = 1\n\n[[monster]]\nname = \"\"\npriority = 1\n\n[[monster]]\nname = \"Rampager\"\n",
    )
    .expect("a list");
    let mut s = tusker();
    s.set_rule("style=\"drain\"").expect("a rule change");
    pyreal_testkit::rynth_sim::settings::change_monster_rules(
        &out.join("settings"),
        "Sim",
        &s.monster_rules,
    )
    .expect("the list changes");
    let doc: toml::Table = std::fs::read_to_string(list.join("default.toml"))
        .expect("the list")
        .parse()
        .expect("toml");
    let rules = doc["monster"].as_array().expect("rules");
    assert_eq!(rules.len(), 2);
    assert!(rules.iter().all(|r| r["style"].as_str() == Some("drain")));
    let _ = std::fs::remove_dir_all(out);
}
