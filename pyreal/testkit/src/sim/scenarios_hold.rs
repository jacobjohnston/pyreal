//! The player's hold: automation's own walking, looting, casting and fighting never take the
//! controls from it.

use pyreal_plugin_api::BotFeature;
use pyreal_plugin_host::automation::hunt::WhereToHunt;

use super::kit::{carrying, junk, loot_files, mage, sword, LAID_OUT_FOR};
use super::scenario::{Activity, Pace, Scenario};
use super::{Report, Sim};
use crate::plugins::ScriptedObject;

use Activity as A;
use BotFeature as F;

/// The hold lane's scenarios.
pub const ALL: &[Scenario] = &[Scenario {
    name: "loot-run-keeps-the-controls",
    about: "Auto-Loot, Auto-Buff, Auto-Combat and Hunting an area clear six drudges and loot their corpses with no input from the player: the player's hold never starts and every corpse is looted.",
    features: &[F::Loot, F::SelfBuff, F::Combat, F::CombatRoam],
    activities: &[A::AutoLoot, A::AutoBuff],
    rows: &["session:57"],
    gap: None,
    run: loot_run_keeps_the_controls,
}];

fn loot_run_keeps_the_controls(pace: &Pace) -> Report {
    let mut spec = mage("loot-run-keeps-the-controls", 300.0);
    spec.me.skills.insert("Heavy Weapons".into(), 250.0);
    spec.objects.push(ScriptedObject {
        worn: false,
        ..sword()
    });
    spec.files = loot_files("");
    spec.files
        .push(("auto-combat.toml".into(), LAID_OUT_FOR.into()));
    spec.buff_secs = Some(90.0);
    let mut sim = Sim::new(pace, spec);
    let ids: Vec<u32> = [
        (20.0, 0.0),
        (15.0, 25.0),
        (-10.0, 30.0),
        (-30.0, 5.0),
        (-15.0, -25.0),
        (10.0, -35.0),
    ]
    .into_iter()
    .map(|(north, east)| sim.spawn_near(&carrying(junk("Pyreal Mote", 200)), north, east))
    .collect();
    sim.run.host().set_where_to_hunt(WhereToHunt {
        radius: 60,
        ..WhereToHunt::default()
    });
    sim.run_for(0.5);
    sim.switch(F::SelfBuff, true);
    sim.switch(F::Loot, true);
    sim.switch(F::Combat, true);
    sim.switch(F::CombatRoam, true);
    let done = sim.run_until(900.0, |s| {
        ids.iter().all(|id| !s.world.mobs.contains_key(id)) && s.metrics.kept >= 6
    });
    sim.run_for(10.0);
    let kept = sim.metrics.kept;
    sim.check(
        "every corpse is looted",
        done && kept >= 6,
        format!(
            "{} kills, {kept} kept: {}",
            sim.metrics.kills,
            sim.log_tail(8)
        ),
    );
    let buffed = !sim.world.buffs.is_empty();
    sim.check("the buffs went on", buffed, sim.log_tail(8));
    let held = sim.metrics.held;
    sim.check(
        "the player's hold never started",
        held == 0.0,
        format!("{held:.1} s held"),
    );
    let lines: Vec<String> = sim
        .metrics
        .log
        .iter()
        .map(|l| l.text.clone())
        .filter(|t| {
            t.contains("gave way to you")
                || t.contains("while you have the controls")
                || t.contains("took the controls")
        })
        .collect();
    sim.check(
        "no hold line was written",
        lines.is_empty(),
        lines.join(" | "),
    );
    sim.finish()
}
