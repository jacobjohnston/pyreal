//! Scenarios for the monsters a fight takes on: one hitting the character is fought whatever
//! passed it over before, a monster of the attacker's name behind a wall is never chased, and
//! Drain Health tops health off in a fight in place of Heal Self.

use pyreal_plugin_api::BotFeature;

use super::kit::{fighter, mage};
use super::scenario::{Activity, Pace, Scenario};
use super::world::{MobKind, MobSpec, Style};
use super::{Report, Sim};
use crate::plugins::PluginRun;

use Activity as A;
use BotFeature as F;

/// Heal Self I's and Drain Health Other VI's ids.
const HEAL_SELF: u32 = 15;
const DRAIN_HEALTH: u32 = 0x0E22;

/// The fights' scenarios.
pub const ALL: &[Scenario] = &[
    Scenario {
        name: "left-monster-fought-when-it-hits",
        about: "A monster the fight left alone walks up and hits the character: the attack on it starts within 2 s of the first hit, and the log says why.",
        features: &[F::Combat],
        activities: &[],
        rows: &["combatmanager:55"],
        gap: None,
        run: left_monster_fought_when_it_hits,
    },
    Scenario {
        name: "attacker-behind-a-wall-not-chased",
        about: "A Goldenback Tusker hits the character while another of the name, left alone, stands behind a wall: only the one hitting is fought.",
        features: &[F::Combat],
        activities: &[],
        rows: &[],
        gap: None,
        run: attacker_behind_a_wall_not_chased,
    },
    Scenario {
        name: "drain-heals-in-a-fight",
        about: "A Life mage at 75 percent health fights a hardy monster: Auto-Combat drains it, Auto-Heal casts no Heal Self, and health rises.",
        features: &[F::Combat, F::Vitals],
        activities: &[A::AutoHeal],
        rows: &[],
        gap: None,
        run: drain_heals_in_a_fight,
    },
];

/// The monster Auto-Combat is fighting, by id.
fn target(sim: &mut Sim) -> Option<u32> {
    sim.run.host().automation().and_then(|n| n.combat.target())
}

/// When the client first attacked `id` at or after `from`, if it did.
fn attacked_after(sim: &Sim, id: u32, from: f64) -> Option<f64> {
    let tail = format!("{id:#x}");
    sim.sent_at
        .iter()
        .find(|(t, l)| *t >= from && l.contains("attack") && l.contains(&tail))
        .map(|(t, _)| *t)
}

/// A monster the client sees and the server ignores: the fight leaves it alone.
fn unhurtable(name: &str) -> MobSpec {
    MobSpec {
        kind: MobKind::Ghost,
        aggro_range: 0.0,
        wander: 0.0,
        ..MobSpec::drudge().named(name, None)
    }
}

/// Until the fight leaves `name` alone: whether it did.
fn left_alone(sim: &mut Sim, name: &str) -> bool {
    let line = format!("{name} is left alone");
    sim.run_until(30.0, |s| s.logged(&line))
}

fn left_monster_fought_when_it_hits(pace: &Pace) -> Report {
    let mut sim = Sim::new(pace, fighter("left-monster-fought-when-it-hits"));
    let id = sim.spawn_near(&unhurtable("Drudge Skulker"), 0.0, 4.0);
    sim.run_for(0.5);
    sim.switch(F::Combat, true);
    let left = left_alone(&mut sim, "Drudge Skulker");
    sim.check("the monster is left alone first", left, sim.log_tail(6));
    sim.run_for(3.0);
    // Now it is real and comes for the character.
    if let Some(m) = sim.world.mobs.get_mut(&id) {
        m.kind = MobKind::Normal;
        m.aggro_range = 20.0;
        m.attack = 400.0;
    }
    let hit = sim.run_until(30.0, |s| s.metrics.hits_taken > 0);
    let hit_at = sim.now();
    sim.check("the monster hits the character", hit, sim.log_tail(6));
    sim.run_until(10.0, |s| attacked_after(s, id, hit_at).is_some());
    let took = attacked_after(&sim, id, hit_at).map_or(f64::INFINITY, |t| t - hit_at);
    sim.check(
        "the attack on it starts within 2 s of the first hit",
        took <= 2.0,
        format!("{took:.1} s: {}", sim.log_tail(6)),
    );
    sim.check(
        "the log says it is fought because it is hitting",
        sim.logged("Drudge Skulker is hitting you"),
        sim.log_tail(8),
    );
    sim.check(
        "the hit is in the log",
        sim.logged("Drudge Skulker hit you for"),
        sim.log_tail(8),
    );
    sim.run_until(60.0, |s| !s.world.mobs.contains_key(&id));
    let dead = !sim.world.mobs.contains_key(&id);
    sim.check("it dies", dead, sim.log_tail(6));
    sim.finish()
}

fn attacker_behind_a_wall_not_chased(pace: &Pace) -> Report {
    const TUSKER: &str = "Goldenback Tusker";
    let mut sim = Sim::new(pace, fighter("attacker-behind-a-wall-not-chased"));
    // One of the name close by to the north, which the fight leaves alone.
    let hidden = sim.spawn_near(&unhurtable(TUSKER), 1.8, 0.0);
    sim.run_for(0.5);
    sim.switch(F::Combat, true);
    let left = left_alone(&mut sim, TUSKER);
    sim.check("the first Tusker is left alone", left, sim.log_tail(6));
    // A wall goes up between them, and it is a real monster that stays where it is.
    let (ns, ew, _) = sim.run.player_place().unwrap_or((42.1, 33.6, 0.0));
    let unit = pyreal_plugin_host::places::UNIT;
    let north = ns + 0.9 / unit;
    sim.run
        .wall((north, ew - 4.0 / unit), (north, ew + 4.0 / unit));
    if let Some(m) = sim.world.mobs.get_mut(&hidden) {
        m.kind = MobKind::Normal;
    }
    sim.run_for(3.0);
    let walled = sim.now();
    // Another of the name comes from the east and hits.
    let hitter = sim.spawn_near(
        &MobSpec {
            hp: 90,
            attack: 400.0,
            wander: 0.0,
            ..MobSpec::drudge().named(TUSKER, None)
        },
        0.0,
        8.0,
    );
    let mut chased = 0;
    sim.run_until(90.0, |s| {
        if target(s) == Some(hidden) {
            chased += 1;
        }
        !s.world.mobs.contains_key(&hitter)
    });
    let dead = !sim.world.mobs.contains_key(&hitter);
    let hits = sim.metrics.hits_taken;
    sim.check("the Tusker in sight hits", hits > 0, sim.log_tail(6));
    sim.check("the Tusker in sight dies", dead, sim.log_tail(6));
    // The one behind the wall stays left alone after the fight too.
    sim.run_until(15.0, |s| {
        if target(s) == Some(hidden) {
            chased += 1;
        }
        false
    });
    sim.check(
        "the Tusker behind the wall is never the fight's target",
        chased == 0,
        format!("{chased} steps: {}", sim.log_tail(8)),
    );
    let struck = attacked_after(&sim, hidden, walled);
    sim.check(
        "the Tusker behind the wall is never attacked",
        struck.is_none(),
        format!("at {struck:?}: {}", sim.log_tail(8)),
    );
    sim.finish()
}

/// Heal Self, and Drain Health Other VI cast at its target.
fn with_drain_and_heal(run: PluginRun) -> PluginRun {
    run.with_spells(&[(DRAIN_HEALTH, "Drain Health Other VI", 2)], true)
        .with_categories(&[(DRAIN_HEALTH, 87)])
        .with_creature_targets(&[DRAIN_HEALTH])
        .with_heal_spells(&[(
            HEAL_SELF,
            3,
            "Restores 40-60 points of the caster's Health.",
            100,
        )])
}

fn drain_heals_in_a_fight(pace: &Pace) -> Report {
    let mut spec = mage("drain-heals-in-a-fight", 300.0);
    spec.prepare = Some(with_drain_and_heal);
    // Out past where a monster makes a fight of itself: only Auto-Combat says it is one.
    spec.files = vec![("auto-combat.toml".into(), "range = 30\n".into())];
    spec.me.regen = [0.0, 2.0, 2.0];
    spec.me.vitals[0].cur = 300.0;
    let mut sim = Sim::new(pace, spec);
    let id = sim.spawn_near(
        &MobSpec {
            hp: 2000,
            aggro_range: 0.0,
            wander: 0.0,
            style: Style::Melee,
            ..MobSpec::drudge()
        },
        0.0,
        25.0,
    );
    sim.run_for(0.5);
    sim.switch(F::Combat, true);
    sim.switch(F::Vitals, true);
    sim.run_for(30.0);
    let drains = sim
        .sent_at
        .iter()
        .filter(|(_, l)| l.starts_with(&format!("cast {DRAIN_HEALTH} {id:#x}")))
        .count();
    sim.check(
        "Auto-Combat drains the monster",
        drains > 0,
        sim.log_tail(8),
    );
    let heals = sim
        .sent_at
        .iter()
        .filter(|(_, l)| l.split(' ').take(2).eq(["cast", &HEAL_SELF.to_string()]))
        .count();
    sim.check(
        "Auto-Heal casts no Heal Self",
        heals == 0,
        format!("{heals} casts: {}", sim.log_tail(8)),
    );
    let share = sim.world.me.health().share();
    sim.check(
        "health rises",
        share > 0.75,
        format!("{:.0} percent: {}", share * 100.0, sim.log_tail(8)),
    );
    sim.finish()
}
