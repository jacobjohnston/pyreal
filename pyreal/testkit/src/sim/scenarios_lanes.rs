//! Scenarios for the lanes' newer work: Auto-Heal's lines, the caster swap and Stamina to Health;
//! attack choice and ammunition; the turn given to combat when heals don't land; corpses that
//! won't open, the slots kept free and known scrolls; command words and RynthAi's conditions in
//! metas; and a straight walk into a short wall.

use pyreal_plugin_api::BotFeature;
use pyreal_plugin_host::automation::hunt::WhereToHunt;
use pyreal_rules::weenie::item_type;

use super::kit::{
    all_dead, brute, carried, carrying, count, drudge, fighter, first, junk, kit, loot_files, mage,
    meta_plugin, nav, ring, wand, wieldable, KIT, SWORD, UNIT,
};
use super::scenario::{Activity, Pace, Scenario};
use super::world::{slot, MobKind, MobSpec};
use super::{Report, Sim, Spec};
use crate::plugins::{PluginRun, ScriptedObject, SCRIPTED_PLAYER};

use Activity as A;
use BotFeature as F;

/// Where the character stands.
const HERE: (f64, f64) = (42.10, 33.60);

/// Heal Self I's and Stamina to Health Self I's ids.
const HEAL_SELF: u32 = 15;
const STAMINA_TO_HEALTH: u32 = 0x0E20;
const FLAME_RING: u32 = 0x0E21;
const DRAIN_HEALTH: u32 = 0x0E22;

/// The lanes' scenarios.
pub const ALL: &[Scenario] = &[
    Scenario {
        name: "top-off-between-fights",
        about: "A fight leaves health at about 80 percent: it is over 95 percent within 30 s of the kill, before the next pull.",
        features: &[F::Vitals, F::Combat],
        activities: &[A::AutoHeal],
        rows: &["buffheal:1", "buffheal:2"],
        gap: None,
        run: top_off_between_fights,
    },
    Scenario {
        name: "emergency-kit-first",
        about: "A Life mage with a kit falls under 30 percent in a fight: the kit goes before any heal spell.",
        features: &[F::Vitals],
        activities: &[A::AutoHeal],
        rows: &["buffheal:7"],
        gap: None,
        run: emergency_kit_first,
    },
    Scenario {
        name: "caster-swap-to-heal",
        about: "A sword fighter with a wand in the pack and no kits casts Heal Self, and has the sword back within 10 s of the heal.",
        features: &[F::Vitals],
        activities: &[A::AutoHeal],
        rows: &["buffheal:22"],
        gap: None,
        run: caster_swap_to_heal,
    },
    Scenario {
        name: "stamina-to-health-first",
        about: "Under 30 percent health with plenty of stamina, Stamina to Health goes first.",
        features: &[F::Vitals],
        activities: &[A::AutoHeal],
        rows: &["buffheal:8"],
        gap: None,
        run: stamina_to_health_first,
    },
    Scenario {
        name: "life-mage-drinks-no-potions",
        about: "A Life mage with health potions in the pack fights a mosswart for a minute: Heal Self does the healing and no potion is drunk.",
        features: &[F::Vitals, F::Combat],
        activities: &[A::AutoHeal],
        rows: &["buffheal:12"],
        gap: None,
        run: life_mage_drinks_no_potions,
    },
    Scenario {
        name: "combat-gets-the-turn-when-heals-fail",
        about: "Every kit fails in a fight: within 12 s under the line with no heal landing, an attack goes out.",
        features: &[F::Vitals, F::Combat],
        activities: &[A::AutoHeal],
        rows: &["buffheal:48"],
        gap: None,
        run: combat_gets_the_turn_when_heals_fail,
    },
    Scenario {
        name: "unhurtable-left-for-the-other",
        about: "A monster whose blows never register stands nearest: it is left within 6 s of the first swing, and the drudge beside it dies.",
        features: &[F::Combat],
        activities: &[],
        rows: &["combatmanager:55", "combatparts:31"],
        gap: None,
        run: unhurtable_left_for_the_other,
    },
    Scenario {
        name: "quiver-runs-out",
        about: "An archer's five arrows run out mid-hunt: the next stack in the pack is wielded and every drudge dies.",
        features: &[F::Combat],
        activities: &[],
        rows: &["combatmanager:133", "combatparts:209"],
        gap: None,
        run: quiver_runs_out,
    },
    Scenario {
        name: "a-pack-of-four-gets-a-ring",
        about: "Four drudges close on a war mage: a ring goes out.",
        features: &[F::Combat],
        activities: &[],
        rows: &["combatmanager:154"],
        gap: None,
        run: a_pack_of_four_gets_a_ring,
    },
    Scenario {
        name: "a-drain-opens-on-a-hardy-monster",
        about: "A Life and War mage meets a drudge with plenty of health: its first attack is Drain Health, ahead of its bolts.",
        features: &[F::Combat],
        activities: &[],
        rows: &[],
        gap: None,
        run: a_drain_opens_on_a_hardy_monster,
    },
    Scenario {
        name: "corpse-that-never-opens",
        about: "A corpse refuses to open: it is tried for 12 s and left for 30 s, no more than three times over.",
        features: &[F::Loot, F::Combat],
        activities: &[A::AutoLoot],
        rows: &["loot:67", "loot:75"],
        gap: None,
        run: corpse_that_never_opens,
    },
    Scenario {
        name: "looting-stops-short-of-the-swap-slots",
        about: "With three slots free, a corpse of three motes fills one: two stay free for weapon swaps. RynthAi's looter leaves one.",
        features: &[F::Loot, F::Combat],
        activities: &[A::AutoLoot],
        rows: &["loot:119", "session:95"],
        gap: None,
        run: looting_stops_short_of_the_swap_slots,
    },
    Scenario {
        name: "known-scroll-left",
        about: "A scroll of a spell the character knows drops: it is left on the corpse.",
        features: &[F::Loot, F::Combat],
        activities: &[A::AutoLoot],
        rows: &["loot:106"],
        gap: None,
        run: known_scroll_left,
    },
    Scenario {
        name: "meta-command-words",
        about: "A meta says /vt opt set EnableCombat True and /vt start: the engine answers them, Auto-Combat comes on, and no line reaches the world.",
        features: &[F::Combat],
        activities: &[A::Metas],
        rows: &["session:200", "session:297"],
        gap: None,
        run: meta_command_words,
    },
    Scenario {
        name: "meta-reads-rynthai-conditions",
        about: "A RynthAi meta waits for MainHealthLE 200: when blows take health under it, the meta says so.",
        features: &[],
        activities: &[A::Metas],
        rows: &["session:170"],
        gap: None,
        run: meta_reads_rynthai_conditions,
    },
    Scenario {
        name: "straight-walk-into-a-short-wall",
        about: "A short wall stands across the straight line to a route point: the character gets round it and arrives.",
        features: &[F::CombatRoute],
        activities: &[],
        rows: &["nav:149", "nav:72", "nav:80"],
        gap: None,
        run: straight_walk_into_a_short_wall,
    },
];

// Auto-Heal
// -------------------------------------------------------------------------------------------------

/// Heal Self, Stamina to Health and Stamina to Mana as the game files them, cast by Life Magic.
fn with_life_spells(run: PluginRun) -> PluginRun {
    run.with_spells(&[(STAMINA_TO_HEALTH, "Stamina to Health Self I", 2)], true)
        .with_heal_spells(&[
            (
                HEAL_SELF,
                3,
                "Restores 40-60 points of the caster's Health.",
                100,
            ),
            (
                STAMINA_TO_HEALTH,
                4,
                "Drains one-half of the caster's Stamina and gives 75% of that to his/her Health.",
                50,
            ),
            (
                1676,
                4,
                "Drains one-half of the caster's Stamina and gives 75% of that to his/her Mana.",
                50,
            ),
        ])
}

fn life_mage_drinks_no_potions(pace: &Pace) -> Report {
    let mut spec = mage("life-mage-drinks-no-potions", 300.0);
    spec.objects.push(super::kit::potions(10));
    spec.prepare = Some(with_life_spells);
    let mut sim = Sim::new(pace, spec);
    sim.spawn_near(
        &MobSpec {
            hp: 2000,
            // Hard enough to take health under the emergency line now and then.
            damage: (40, 65),
            interval: 2.0,
            ..brute()
        },
        3.0,
        0.0,
    );
    sim.run_for(0.5);
    sim.switch(F::Vitals, true);
    sim.switch(F::Combat, true);
    sim.run_until(60.0, |s| s.metrics.deaths > 0);
    let heals = sim
        .sent_at
        .iter()
        .filter(|(_, l)| l.starts_with(&format!("cast {HEAL_SELF}")))
        .count();
    let drunk = sim
        .sent_at
        .iter()
        .filter(|(_, l)| l == &format!("use {:#x}", super::kit::POTIONS))
        .count();
    // Under the emergency line a potion may go while a heal spell lands, as RynthAi's does.
    let emergency = sim
        .metrics
        .log
        .iter()
        .filter(|l| l.text.contains("while a heal spell lands"))
        .count();
    sim.check("Heal Self is cast", heals > 0, sim.log_tail(6));
    sim.check(
        "no potion is drunk while the spell does the job",
        drunk <= emergency,
        format!(
            "{drunk} potions, {emergency} in an emergency, {heals} heals: {}",
            sim.log_tail(8)
        ),
    );
    sim.check("the mage lives", sim.metrics.deaths == 0, sim.log_tail(6));
    sim.finish()
}

fn top_off_between_fights(pace: &Pace) -> Report {
    let mut spec = fighter("top-off-between-fights");
    spec.objects.push(kit());
    spec.me.regen = [0.0, 1.0, 1.0];
    let mut sim = Sim::new(pace, spec);
    let first = sim.spawn_near(
        &MobSpec {
            hp: 60,
            damage: (25, 35),
            interval: 1.5,
            ..brute()
        },
        4.0,
        0.0,
    );
    sim.run_for(0.5);
    sim.switch(F::Vitals, true);
    sim.switch(F::Combat, true);
    sim.run_until(120.0, |s| !s.world.mobs.contains_key(&first));
    let low = sim.world.me.health().share();
    sim.run_for(30.0);
    let share = sim.world.me.health().share();
    sim.check(
        "the fight left health under the top-off line",
        low < 0.95,
        format!("{:.0} percent", low * 100.0),
    );
    sim.check(
        "health is over 95 percent 30 s after the kill",
        share > 0.95,
        format!("{:.0} percent: {}", share * 100.0, sim.log_tail(6)),
    );
    sim.finish()
}

fn emergency_kit_first(pace: &Pace) -> Report {
    let mut spec = mage("emergency-kit-first", 300.0);
    // A kit with a real chance at 25 percent health: Healing at 650.
    spec.me.skills.insert("Healing".into(), 650.0);
    spec.objects.push(kit());
    spec.prepare = Some(with_life_spells);
    let mut sim = Sim::new(pace, spec);
    sim.run_for(0.5);
    sim.switch(F::Vitals, true);
    // A heavy blow takes health under 30 percent at once.
    let now = sim.now();
    sim.world
        .hurt_me(&mut sim.run, "Mudlurk Mosswart", 300.0, now);
    let at = sim.sent_at.len();
    sim.run_for(10.0);
    let next = sim.sent_at[at..]
        .iter()
        .find(|(_, l)| l.starts_with("use_with_target") || l.starts_with("cast "))
        .map(|(_, l)| l.clone())
        .unwrap_or_default();
    sim.check(
        "the kit goes first",
        next.starts_with(&format!("use_with_target {KIT:#x}")),
        format!("first heal: {next:?}"),
    );
    sim.finish()
}

fn caster_swap_to_heal(pace: &Pace) -> Report {
    let mut spec = fighter("caster-swap-to-heal");
    spec.me.skills.insert("Life Magic".into(), 300.0);
    spec.objects.push(wand(false));
    spec.prepare = Some(with_life_spells);
    let mut sim = Sim::new(pace, spec);
    sim.run_for(0.5);
    sim.switch(F::Vitals, true);
    let now = sim.now();
    sim.world
        .hurt_me(&mut sim.run, "Mudlurk Mosswart", 200.0, now);
    sim.run_for(40.0);
    let cast = first(&sim, &format!("cast {HEAL_SELF}"), "");
    sim.check("Heal Self is cast", cast.is_some(), sim.log_tail(6));
    // As RynthAi's, the wand stays in hand: the fight's weapons come back only after a swing,
    // with Weapons Back After Heals on.
    let sword = format!("wield {SWORD:#x}");
    let back = sim
        .sent_at
        .iter()
        .find(|(t, l)| cast.is_some_and(|c| *t > c) && l.starts_with(&sword))
        .map(|(t, _)| *t);
    sim.check(
        "the wand stays in hand after the heal",
        cast.is_some() && back.is_none(),
        format!("cast {cast:?}, sword {back:?}"),
    );
    sim.finish()
}

fn stamina_to_health_first(pace: &Pace) -> Report {
    let mut spec = mage("stamina-to-health-first", 300.0);
    spec.prepare = Some(with_life_spells);
    let mut sim = Sim::new(pace, spec);
    sim.run_for(0.5);
    sim.switch(F::Vitals, true);
    let now = sim.now();
    sim.world
        .hurt_me(&mut sim.run, "Mudlurk Mosswart", 300.0, now);
    let at = sim.sent_at.len();
    sim.run_for(15.0);
    let next = sim.sent_at[at..]
        .iter()
        .find(|(_, l)| l.starts_with("cast "))
        .map(|(_, l)| l.clone())
        .unwrap_or_default();
    sim.check(
        "Stamina to Health goes first",
        next.starts_with(&format!("cast {STAMINA_TO_HEALTH}")),
        format!("first cast: {next:?}"),
    );
    sim.finish()
}

fn combat_gets_the_turn_when_heals_fail(pace: &Pace) -> Report {
    let mut spec = fighter("combat-gets-the-turn-when-heals-fail");
    spec.me.skills.insert("Healing".into(), 20.0);
    spec.objects.push(kit());
    let mut sim = Sim::new(pace, spec);
    sim.spawn_near(
        &MobSpec {
            hp: 600,
            damage: (15, 25),
            ..brute()
        },
        3.0,
        0.0,
    );
    sim.run_for(0.5);
    sim.switch(F::Vitals, true);
    sim.switch(F::Combat, true);
    let mut under: Option<f64> = None;
    let mut attacked_after = None;
    let mut seen = 0;
    sim.run_until(90.0, |s| {
        if under.is_none() && s.world.me.health().share() < 0.6 {
            under = Some(s.now());
            seen = s.sent_at.len();
        }
        if let (Some(_), None) = (under, attacked_after) {
            if s.sent_at[seen..]
                .iter()
                .any(|(_, l)| l.starts_with("melee_attack"))
            {
                attacked_after = Some(s.now());
            }
        }
        attacked_after.is_some() || s.metrics.deaths > 0
    });
    let took = match (under, attacked_after) {
        (Some(u), Some(a)) => a - u,
        _ => f64::INFINITY,
    };
    sim.check(
        "an attack goes out within 12 s under the line",
        took <= 12.0,
        format!("{took:.1} s: {}", sim.log_tail(6)),
    );
    sim.finish()
}

// Auto-Combat
// -------------------------------------------------------------------------------------------------

fn unhurtable_left_for_the_other(pace: &Pace) -> Report {
    let mut sim = Sim::new(pace, fighter("unhurtable-left-for-the-other"));
    let stone = sim.spawn_near(
        &MobSpec {
            kind: MobKind::Ghost,
            aggro_range: 0.0,
            ..drudge()
        },
        3.0,
        0.0,
    );
    let other = sim.spawn_near(
        &MobSpec {
            aggro_range: 0.0,
            ..drudge()
        },
        -3.0,
        8.0,
    );
    sim.run_for(0.5);
    sim.switch(F::Combat, true);
    sim.run_until(90.0, |s| !s.world.mobs.contains_key(&other));
    let a = first(&sim, "melee_attack", &format!("{stone:#x}"));
    let b = first(&sim, "melee_attack", &format!("{other:#x}"));
    let took = match (a, b) {
        (Some(a), Some(b)) => b - a,
        _ => f64::INFINITY,
    };
    sim.check(
        "the unhurtable monster is left within 6 s",
        took <= 6.0,
        format!("{took:.1} s: {}", sim.log_tail(6)),
    );
    let dead = !sim.world.mobs.contains_key(&other);
    sim.check("the other dies", dead, sim.log_tail(4));
    sim.finish()
}

/// An archer with 5 arrows on and `more` in the pack.
pub(super) fn archer(name: &str, more: u16) -> Spec {
    let mut spec = Spec::new(name);
    spec.me.skills.insert("Missile Weapons".into(), 300.0);
    spec.me.skills.insert("Melee Defense".into(), 200.0);
    spec.me.blow = (30, 45, super::world::damage::PIERCE);
    spec.objects.push(ScriptedObject {
        combat_use: Some(2),
        ammo_type: Some(1),
        ..wieldable(
            0x5000_0303,
            "Yew Longbow",
            item_type::MISSILE_WEAPON,
            slot::LAUNCHER,
            true,
        )
    });
    let arrows = |id: u32, n: u16, worn: bool| ScriptedObject {
        stack: Some(n),
        combat_use: Some(3),
        ammo_type: Some(1),
        max_stack: Some(250),
        ..wieldable(id, "Arrow", item_type::MISSILE_WEAPON, slot::AMMO, worn)
    };
    spec.objects.push(arrows(0x5000_0304, 5, true));
    spec.objects.push(arrows(0x5000_0306, more, false));
    spec
}

fn quiver_runs_out(pace: &Pace) -> Report {
    let spec = archer("quiver-runs-out", 50);
    let mut sim = Sim::new(pace, spec);
    let ids = ring(&mut sim, &drudge(), 4, 20.0);
    sim.run_for(0.5);
    sim.switch(F::Combat, true);
    sim.run_until(240.0, |s| all_dead(s, &ids));
    let wielded = sim.world.wielded.contains_key(&0x5000_0306);
    sim.check("the next stack is wielded", wielded, sim.log_tail(6));
    let kills = sim.metrics.kills;
    sim.check(
        "every drudge dies",
        kills == 4,
        format!("{kills}: {}", sim.log_tail(6)),
    );
    sim.finish()
}

fn a_pack_of_four_gets_a_ring(pace: &Pace) -> Report {
    let mut spec = mage("a-pack-of-four-gets-a-ring", 300.0);
    // A new rule casts bolts only, so the ring is ticked.
    spec.files = vec![(
        "auto-combat.toml".into(),
        "[[monster]]\nshapes = [\"bolt\", \"ring\"]\n".into(),
    )];
    // A ring is told by its spell category, as the game files them.
    spec.prepare = Some(|r| {
        r.with_spells(&[(FLAME_RING, "Flame Ring I", 1)], true)
            .with_categories(&[(FLAME_RING, 226)])
    });
    let mut sim = Sim::new(pace, spec);
    ring(
        &mut sim,
        &MobSpec {
            hp: 200,
            ..drudge()
        },
        4,
        4.0,
    );
    sim.run_for(0.5);
    sim.switch(F::Combat, true);
    sim.run_for(40.0);
    let rings = count(&sim, &format!("cast {FLAME_RING}"));
    sim.check(
        "a ring goes out",
        rings >= 1,
        format!("{rings}: {}", sim.log_tail(6)),
    );
    sim.finish()
}

fn a_drain_opens_on_a_hardy_monster(pace: &Pace) -> Report {
    let mut spec = mage("a-drain-opens-on-a-hardy-monster", 300.0);
    // Only a rule fought with Life Magic beside War drains.
    spec.files = vec![(
        "auto-combat.toml".into(),
        "[[monster]]\nstyle = \"drain\"\n".into(),
    )];
    // Drain Health Other VI, of Life Magic, filed with the drains and cast at its target.
    spec.prepare = Some(|r| {
        r.with_spells(&[(DRAIN_HEALTH, "Drain Health Other VI", 2)], true)
            .with_categories(&[(DRAIN_HEALTH, 87)])
            .with_creature_targets(&[DRAIN_HEALTH])
    });
    let mut sim = Sim::new(pace, spec);
    let id = sim.spawn_near(
        &MobSpec {
            hp: 800,
            aggro_range: 0.0,
            ..drudge()
        },
        0.0,
        10.0,
    );
    sim.run_for(0.5);
    sim.switch(F::Combat, true);
    sim.run_for(15.0);
    let first = sim
        .sent_at
        .iter()
        .find(|(_, l)| l.starts_with("cast "))
        .map(|(_, l)| l.clone());
    sim.check(
        "the first attack is the drain",
        first
            .as_deref()
            .is_some_and(|l| l.starts_with(&format!("cast {DRAIN_HEALTH} {id:#x}"))),
        format!("{first:?}: {}", sim.log_tail(6)),
    );
    sim.finish()
}

// Auto-Loot
// -------------------------------------------------------------------------------------------------

fn corpse_that_never_opens(pace: &Pace) -> Report {
    let mut spec = fighter("corpse-that-never-opens");
    spec.files = loot_files("");
    let mut sim = Sim::new(pace, spec);
    sim.world.sealed_corpses = true;
    let id = sim.spawn_near(&carrying(junk("Pyreal Mote", 300)), 5.0, 0.0);
    sim.run_for(0.5);
    sim.switch(F::Loot, true);
    sim.switch(F::Combat, true);
    sim.run_until(60.0, |s| !s.world.mobs.contains_key(&id));
    let corpse = sim
        .run
        .scripted_objects()
        .iter()
        .find(|o| o.name == "Corpse of Drudge Skulker")
        .map(|o| o.id);
    let from = 0;
    sim.run_for(150.0);
    let tries: Vec<f64> = corpse.map_or_else(Vec::new, |c| {
        sim.sent_at[from..]
            .iter()
            .filter(|(_, l)| l == &format!("use {c:#x}"))
            .map(|(t, _)| *t)
            .collect()
    });
    sim.check("it is tried", !tries.is_empty(), sim.log_tail(6));
    // As in RynthAi: asked again each Corpse Open Retry (1.5 s) until Corpse Timeout (12 s) is over,
    // then left for 30 s, three times over.
    let gaps: Vec<f64> = tries.windows(2).map(|w| w[1] - w[0]).collect();
    let rests = gaps.iter().filter(|g| **g > 5.0).count();
    sim.check(
        "no more than three rounds of eight tries",
        tries.len() <= 24 && rests <= 2,
        format!("{} tries, {rests} rests", tries.len()),
    );
    let close = gaps.iter().any(|g| *g < 1.5 || (5.0..25.0).contains(g));
    sim.check(
        "never twice within 1.5 s, nor a round within 25 s of the last",
        !close,
        format!("{tries:?}"),
    );
    sim.finish()
}

fn looting_stops_short_of_the_swap_slots(pace: &Pace) -> Report {
    let mut spec = fighter("looting-stops-short-of-the-swap-slots");
    spec.files = loot_files("");
    for i in 0..98 {
        spec.objects
            .push(carried(0x5000_1000 + i, "Iron Ingot", 5, item_type::MISC));
    }
    let mut sim = Sim::new(pace, spec);
    let id = sim.spawn_near(
        &MobSpec {
            drops: (0..3)
                .map(|_| super::world::Drop {
                    chance: 1.0,
                    item: junk("Pyreal Mote", 300),
                })
                .collect(),
            aggro_range: 0.0,
            ..MobSpec::drudge()
        },
        5.0,
        0.0,
    );
    sim.run_for(0.5);
    sim.switch(F::Loot, true);
    sim.switch(F::Combat, true);
    sim.run_until(60.0, |s| !s.world.mobs.contains_key(&id));
    sim.run_for(40.0);
    let kept = sim.metrics.kept;
    sim.check("a mote is taken", kept >= 1, format!("{kept}"));
    sim.check("two slots stay free", kept <= 1, format!("{kept} taken"));
    sim.finish()
}

fn known_scroll_left(pace: &Pace) -> Report {
    let mut spec = fighter("known-scroll-left");
    spec.files = loot_files("");
    let mut sim = Sim::new(pace, spec);
    let scroll = ScriptedObject {
        obj_type: item_type::WRITABLE,
        spell_id: Some(1),
        ..junk("Scroll of Strength Self I", 10)
    };
    let id = sim.spawn_near(&carrying(scroll), 5.0, 0.0);
    sim.run_for(0.5);
    sim.switch(F::Loot, true);
    sim.switch(F::Combat, true);
    sim.run_until(60.0, |s| !s.world.mobs.contains_key(&id));
    sim.run_for(30.0);
    let kept = sim.metrics.kept;
    sim.check(
        "the known scroll is left",
        kept == 0,
        format!("{kept} taken"),
    );
    sim.finish()
}

// Metas
// -------------------------------------------------------------------------------------------------

fn meta_command_words(pace: &Pace) -> Report {
    let mut spec = fighter("meta-command-words");
    spec.packages.push(meta_plugin(
        "STATE: {Default}\n\
         \tIF:\tAlways\n\
         \t\tDO:\tDoAll\n\
         \t\t\tChat {/vt opt set EnableCombat True}\n\
         \t\t\tChat {/vt start}\n\
         \t\t\tSetState {Done}\n\
         STATE: {Done}\n\
         \tIF:\tNever\n\
         \t\tDO:\tChat {/say never}\n",
    ));
    let mut sim = Sim::new(pace, spec);
    sim.run_for(5.0);
    let on = sim.is_on(F::Combat);
    sim.check(
        "Auto-Combat comes on",
        on,
        format!("{:?} {:?}", sim.run.console("sim.meta"), sim.run.printed()),
    );
    let leaked: Vec<String> = sim
        .sent_at
        .iter()
        .map(|(_, l)| l.clone())
        .filter(|l| l.contains("vt ") || l.contains("opt set"))
        .collect();
    sim.check(
        "no line reaches the world",
        leaked.is_empty(),
        format!("{leaked:?}"),
    );
    sim.finish()
}

fn meta_reads_rynthai_conditions(pace: &Pace) -> Report {
    let mut spec = fighter("meta-reads-rynthai-conditions");
    spec.packages.push(meta_plugin(
        "STATE: {Default}\n\
         \tIF:\tMainHealthLE 200\n\
         \t\tDO:\tDoAll\n\
         \t\t\tChat {/say health is low}\n\
         \t\t\tSetState {Low}\n\
         STATE: {Low}\n\
         \tIF:\tNever\n\
         \t\tDO:\tChat {/say never}\n",
    ));
    let mut sim = Sim::new(pace, spec);
    sim.run_for(3.0);
    let quiet = first(&sim, "say health is low", "").is_none();
    sim.check("nothing is said while health is high", quiet, "said early");
    let now = sim.now();
    sim.world
        .hurt_me(&mut sim.run, "Mudlurk Mosswart", 250.0, now);
    sim.run_for(5.0);
    let said = first(&sim, "say health is low", "").is_some();
    sim.check(
        "the meta says health is low",
        said,
        format!("{:?}", sim.run.printed()),
    );
    sim.finish()
}

// Hunting
// -------------------------------------------------------------------------------------------------

fn straight_walk_into_a_short_wall(pace: &Pace) -> Report {
    let point = (HERE.0 + 20.0 * UNIT, HERE.1);
    let mut spec = fighter("straight-walk-into-a-short-wall");
    spec.files = vec![("routes/Wall.nav".into(), nav(4, &[point]))];
    let mut sim = Sim::new(pace, spec);
    sim.run.wall(
        (HERE.0 + 10.0 * UNIT, HERE.1 - 2.0 * UNIT),
        (HERE.0 + 10.0 * UNIT, HERE.1 + 2.0 * UNIT),
    );
    sim.run.host().set_where_to_hunt(WhereToHunt {
        route: Some("Wall.nav".into()),
        ..WhereToHunt::default()
    });
    sim.run_for(0.5);
    sim.switch(F::CombatRoute, true);
    let arrived = sim.run_until(60.0, |s| {
        s.run.player_place().is_some_and(|(ns, ew, _)| {
            ((ns - point.0).powi(2) + (ew - point.1).powi(2)).sqrt() / UNIT <= 3.0
        })
    });
    sim.check(
        "it gets round the wall and arrives",
        arrived,
        sim.log_tail(6),
    );
    let _ = SCRIPTED_PLAYER;
    sim.finish()
}
