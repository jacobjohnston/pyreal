//! Scenarios of the turn order between Auto-Loot, Auto-Buff and Auto-Combat: combat before a
//! corpse begun, a loot walk stopped when the character is struck, worn item reads beside the
//! turn, buffs after the corpses near, a monster behind a wall that is no fight, and a corpse's
//! turn after 8 seconds behind a fight.

use pyreal_plugin_api::BotFeature;
use pyreal_rules::weenie::item_type;

use super::kit::{count, drudge, fighter, first, junk, loot_files, mage, UNIT};
use super::scenario::{Activity, Pace, Scenario};
use super::world::{Drop, MobSpec};
use super::{Report, Sim};
use crate::plugins::{ScriptedObject, SCRIPTED_PLAYER};

use Activity as A;
use BotFeature as F;

/// The turn order's scenarios.
pub const ALL: &[Scenario] = &[
    Scenario {
        name: "fight-outranks-a-begun-corpse",
        about: "A corpse 2 m off is begun when a drudge comes at 12 m: combat has the turn within 1 s, nothing more is taken until the drudge is dead, and the corpse is finished after.",
        features: &[F::Loot, F::Combat],
        activities: &[A::AutoLoot],
        rows: &[],
        gap: None,
        run: fight_outranks_a_begun_corpse,
    },
    Scenario {
        name: "struck-mid-walk-fights",
        about: "A drudge jumps the character on its walk to a corpse 15 m off: the walk stops by 0.5 s after the first blow, the first swing follows within 3 s, and the corpse is looted after the kill.",
        features: &[F::Loot, F::Combat],
        activities: &[A::AutoLoot],
        rows: &[],
        gap: None,
        run: struck_mid_walk_fights,
    },
    Scenario {
        name: "reads-wait-for-the-loot-run",
        about: "Eleven worn items are due a mana read as five corpses are looted: no read takes the turn or holds a loot step, reads go 5 s apart at most one at a time, and every item is read within 90 s.",
        features: &[F::SelfBuff, F::Loot],
        activities: &[A::AutoBuff, A::AutoLoot],
        rows: &[],
        gap: None,
        run: reads_wait_for_the_loot_run,
    },
    Scenario {
        name: "buffs-wait-for-near-corpses",
        about: "A round of buffs comes due, none running out within a minute, as six corpses near are looted: no buff is cast until the last is looted, and the round goes within 30 s after.",
        features: &[F::SelfBuff, F::Loot],
        activities: &[A::AutoBuff, A::AutoLoot],
        rows: &[],
        gap: None,
        run: buffs_wait_for_near_corpses,
    },
    Scenario {
        name: "unseen-monster-behind-a-wall-is-no-fight",
        about: "A mosswart stands 3 m off behind a wall and never strikes: buffs do not wait for it, they land, and a corpse 4 m off is looted.",
        features: &[F::SelfBuff, F::Loot, F::Combat],
        activities: &[A::AutoBuff, A::AutoLoot],
        rows: &[],
        gap: None,
        run: unseen_monster_behind_a_wall_is_no_fight,
    },
    Scenario {
        name: "loot-starves-after-8-seconds",
        about: "A mage bolts a tough target 15 m off with a corpse 3 m away: the corpse is opened 8 to 12 s after Auto-Loot goes on, while the fight goes on, and the wait is said once.",
        features: &[F::Loot, F::Combat],
        activities: &[A::AutoLoot],
        rows: &[],
        gap: None,
        run: loot_starves_after_8_seconds,
    },
];

/// A stranger's kill `north` and `east` metres off carrying `n` motes, looted as every corpse is.
fn stranger_corpse(sim: &mut Sim, north: f64, east: f64, n: usize) -> u32 {
    let spec = MobSpec {
        drops: vec![
            Drop {
                chance: 1.0,
                item: junk("Pyreal Mote", 300),
            };
            n
        ],
        aggro_range: 0.0,
        speed: 0.0,
        wander: 0.0,
        ..MobSpec::drudge()
    };
    let id = sim.spawn_near(&spec, north, east);
    sim.run_for(0.2);
    let now = sim.now();
    sim.world.killed_by_other(&mut sim.run, id, "Stranger", now);
    id
}

/// The object ids of the strangers' corpses lying now.
fn corpses(sim: &Sim) -> Vec<u32> {
    sim.run
        .scripted_objects()
        .iter()
        .filter(|o| o.strings.iter().any(|(_, s)| s == "Killed by Stranger."))
        .map(|o| o.id)
        .collect()
}

/// The sim time of the first log line at or after `from` that starts with `text`.
fn line_at(sim: &Sim, from: f64, text: &str) -> Option<f64> {
    sim.metrics
        .log
        .iter()
        .find(|l| l.at() >= from && l.text.starts_with(text))
        .map(super::report::Logged::at)
}

/// A monster that stands still, never comes and lives long.
fn post(name: &str) -> MobSpec {
    MobSpec {
        hp: 5000,
        regen: 0.0,
        aggro_range: 0.0,
        speed: 0.0,
        wander: 0.0,
        ..drudge().named(name, Some(7))
    }
}

fn fight_outranks_a_begun_corpse(pace: &Pace) -> Report {
    let mut spec = fighter("fight-outranks-a-begun-corpse");
    spec.files = loot_files("loot_from = \"all corpses\"\n");
    let mut sim = Sim::new(pace, spec);
    stranger_corpse(&mut sim, 2.0, 0.0, 6);
    sim.run_for(3.0);
    sim.switch(F::Loot, true);
    sim.switch(F::Combat, true);
    let begun = sim.run_until(30.0, |s| count(s, "put_item_in_container") >= 1);
    sim.check("the corpse is begun", begun, sim.log_tail(8));
    let came = sim.now();
    let d = sim.spawn_near(&MobSpec { hp: 60, ..drudge() }, 0.0, 12.0);
    let mut dead = None;
    sim.run_until(60.0, |s| {
        let gone = !s.world.mobs.contains_key(&d);
        if gone {
            dead = Some(s.now());
        }
        gone
    });
    let chosen = line_at(&sim, came, "Chose Auto-Combat");
    sim.check(
        "combat has the turn within 1 s of the drudge's coming",
        chosen.is_some_and(|t| t - came <= 1.0),
        format!(
            "chosen at {chosen:?}, came at {came:.1}: {}",
            sim.log_tail(8)
        ),
    );
    let to = dead.unwrap_or(f64::MAX);
    // A take already under way when it comes may finish; nothing new goes after.
    let taken: Vec<String> = sim
        .sent_at
        .iter()
        .filter(|(t, l)| *t > came + 0.5 && *t < to && l.starts_with("put_item_in_container"))
        .map(|(t, l)| format!("{t:.1} {l}"))
        .collect();
    sim.check(
        "nothing more is taken until the drudge is dead",
        dead.is_some() && taken.is_empty(),
        format!("dead at {dead:?}: {taken:?}"),
    );
    let swing = first(&sim, "melee_attack", &format!("{d:#x}"));
    sim.check(
        "the drudge is fought before the corpse is finished",
        swing.is_some_and(|t| t < to),
        format!("first swing at {swing:?}: {}", sim.log_tail(8)),
    );
    sim.run_until(60.0, |s| s.metrics.kept_from_containers >= 6);
    let kept = sim.metrics.kept_from_containers;
    sim.check(
        "the corpse is finished after the kill",
        kept >= 6,
        format!("{kept}: {}", sim.log_tail(8)),
    );
    sim.finish()
}

fn struck_mid_walk_fights(pace: &Pace) -> Report {
    let mut spec = fighter("struck-mid-walk-fights");
    spec.files = loot_files("loot_from = \"all corpses\"\n");
    let mut sim = Sim::new(pace, spec);
    stranger_corpse(&mut sim, 15.0, 0.0, 1);
    sim.run_for(3.0);
    sim.switch(F::Loot, true);
    sim.switch(F::Combat, true);
    let walking = sim.run_until(20.0, |s| s.logged("Auto-Loot: walking to the Corpse"));
    sim.check("the walk to the corpse begins", walking, sim.log_tail(8));
    let d = sim.spawn_near(
        &MobSpec {
            attack: 300.0,
            interval: 1.0,
            ..drudge()
        },
        1.0,
        6.0,
    );
    let hits = sim.metrics.hits_taken;
    let mut struck = None;
    sim.run_until(20.0, |s| {
        if s.metrics.hits_taken > hits {
            struck = Some(s.now());
        }
        struck.is_some()
    });
    let struck = struck.unwrap_or(f64::MAX);
    let stopped = sim
        .metrics
        .log
        .iter()
        .find(|l| {
            l.text.contains("walking to the Corpse")
                && (l.text.contains("let go of") || l.text.contains("gave way to Auto-Combat"))
        })
        .map(super::report::Logged::at);
    sim.check(
        "the walk stops by 0.5 s after the first blow",
        stopped.is_some_and(|t| t <= struck + 0.5),
        format!(
            "stopped at {stopped:?}, struck at {struck:.1}: {}",
            sim.log_tail(8)
        ),
    );
    sim.run_until(30.0, |s| !s.world.mobs.contains_key(&d));
    let swing = first(&sim, "melee_attack", &format!("{d:#x}"));
    sim.check(
        "the first swing follows within 3 s",
        swing.is_some_and(|t| t <= struck + 3.0),
        format!("first swing at {swing:?}, struck at {struck:.1}"),
    );
    sim.run_until(60.0, |s| s.metrics.kept_from_containers >= 1);
    let kept = sim.metrics.kept_from_containers;
    sim.check(
        "the corpse is looted after the kill",
        kept >= 1,
        format!("{kept}: {}", sim.log_tail(8)),
    );
    sim.finish()
}

/// Worn armour and jewellery in eleven places, none of it read yet.
fn worn_items() -> Vec<ScriptedObject> {
    [
        0x0000_0001,
        0x0000_0100,
        0x0000_0200,
        0x0000_0400,
        0x0000_0800,
        0x0000_1000,
        0x0000_2000,
        0x0000_4000,
        0x0000_8000,
        0x0001_0000,
        0x0004_0000,
    ]
    .iter()
    .enumerate()
    .map(|(i, at)| ScriptedObject {
        id: 0x5000_0400 + u32::try_from(i).unwrap_or(0),
        name: format!("Worn Piece {}", i + 1),
        obj_type: item_type::ARMOR,
        container: Some(SCRIPTED_PLAYER),
        locations: Some(*at),
        worn: true,
        ints: vec![(107, 3000), (108, 4000)],
        ..ScriptedObject::default()
    })
    .collect()
}

fn reads_wait_for_the_loot_run(pace: &Pace) -> Report {
    let mut spec = fighter("reads-wait-for-the-loot-run");
    spec.files = loot_files("loot_from = \"all corpses\"\n");
    let worn = worn_items();
    let ids: Vec<u32> = worn.iter().map(|o| o.id).collect();
    spec.objects.extend(worn);
    let mut sim = Sim::new(pace, spec);
    for (n, e) in [(3.0, 0.0), (0.0, 4.0), (-4.0, 0.0), (0.0, -5.0), (5.0, 5.0)] {
        stranger_corpse(&mut sim, n, e, 1);
    }
    sim.run_for(3.0);
    let start = sim.now();
    sim.switch(F::SelfBuff, true);
    sim.switch(F::Loot, true);
    sim.run_until(90.0, |s| {
        s.metrics.kept_from_containers >= 5
            && ids.iter().all(|id| {
                s.sent_at
                    .iter()
                    .any(|(_, l)| l == &format!("appraise {id:#x}"))
            })
    });
    let kept = sim.metrics.kept_from_containers;
    sim.check(
        "the five corpses are looted within a minute",
        kept >= 5
            && line_at(&sim, start, "Auto-Loot: Took").is_some_and(|_| sim.now() - start <= 90.0),
        format!("{kept}: {}", sim.log_tail(8)),
    );
    let unread: Vec<String> = ids
        .iter()
        .filter(|id| {
            !sim.sent_at
                .iter()
                .any(|(_, l)| l == &format!("appraise {id:#x}"))
        })
        .map(|id| format!("{id:#x}"))
        .collect();
    sim.check(
        "every worn item is read within 90 s",
        unread.is_empty(),
        format!("not read: {unread:?}"),
    );
    let turns: Vec<String> = sim
        .metrics
        .log
        .iter()
        .filter(|l| {
            l.text.starts_with("Chose Auto-Buff")
                || l.text.contains("until Auto-Buff has finished")
                || l.text.contains("gave way to Auto-Buff")
        })
        .map(|l| format!("{:.1} {}", l.at(), l.text))
        .collect();
    sim.check(
        "no read takes the turn or holds a loot step",
        turns.is_empty(),
        format!("{turns:?}"),
    );
    let reads: Vec<f64> = sim
        .sent_at
        .iter()
        .filter(|(_, l)| ids.iter().any(|id| l == &format!("appraise {id:#x}")))
        .map(|(t, _)| *t)
        .collect();
    let close: Vec<String> = reads
        .windows(2)
        .filter(|w| w[1] - w[0] < 4.9)
        .map(|w| format!("{:.1} and {:.1}", w[0], w[1]))
        .collect();
    sim.check(
        "reads go at least 5 s apart",
        close.is_empty(),
        format!("{close:?}"),
    );
    sim.finish()
}

/// Two armor spells, cast on oneself and timed by the engine from its own casts.
const ARMOR_SPELLS: [(u32, &str); 2] = [(0x0E31, "Impenetrability I"), (0x0E32, "Piercing Bane I")];

fn buffs_wait_for_near_corpses(pace: &Pace) -> Report {
    let mut spec = mage("buffs-wait-for-near-corpses", 300.0);
    spec.prepare = Some(|r| r.with_armor_spells(&ARMOR_SPELLS));
    let mut files = loot_files("loot_from = \"all corpses\"\n");
    files.push((
        "auto-buff.toml".into(),
        "profile = \"Armor\"\n[[profiles]]\nname = \"Armor\"\nfamilies = [\"Impenetrability\", \"Piercing Bane\"]\n".into(),
    ));
    spec.files = files;
    spec.objects.push(ScriptedObject {
        id: 0x5000_0312,
        name: "Leather Leggings".into(),
        obj_type: item_type::ARMOR,
        bitfield: pyreal_rules::weenie::bitfield::ATTACKABLE,
        container: Some(SCRIPTED_PLAYER),
        locations: Some(0x2000),
        worn: true,
        ..ScriptedObject::default()
    });
    // Each lasts five minutes: due 100 s before it runs out, so never within a minute.
    spec.buff_secs = Some(300.0);
    let mut sim = Sim::new(pace, spec);
    sim.run_for(0.5);
    sim.switch(F::SelfBuff, true);
    let on_me = format!(" {SCRIPTED_PLAYER:#x}");
    let is_buff = move |l: &str| l.starts_with("cast ") && l.ends_with(&on_me);
    let landed = sim.run_until(60.0, |s| {
        s.sent_at.iter().filter(|(_, l)| is_buff(l)).count() >= 2
    });
    sim.check("the first round is cast", landed, sim.log_tail(8));
    let cast_at = sim
        .sent_at
        .iter()
        .find(|(_, l)| is_buff(l))
        .map_or(0.0, |(t, _)| *t);
    // Auto-Buff off a while, until the round is due again with 85 s left.
    sim.switch(F::SelfBuff, false);
    let due = cast_at + 215.0;
    sim.run_until(300.0, |s| s.now() >= due);
    for (n, e) in [
        (3.0, 0.0),
        (0.0, 4.0),
        (-4.0, 0.0),
        (0.0, -5.0),
        (5.0, 5.0),
        (-5.0, -5.0),
    ] {
        stranger_corpse(&mut sim, n, e, 1);
    }
    sim.run_for(2.0);
    sim.switch(F::Loot, true);
    let begun = sim.run_until(10.0, |s| {
        s.sent_at.iter().any(|(_, l)| l.starts_with("use 0x"))
    });
    sim.check("the loot run begins", begun, sim.log_tail(8));
    let loot_from = sim.now();
    sim.switch(F::SelfBuff, true);
    sim.run_until(60.0, |s| s.metrics.kept_from_containers >= 6);
    sim.check(
        "the six corpses are looted",
        sim.metrics.kept_from_containers >= 6,
        format!("{}: {}", sim.metrics.kept_from_containers, sim.log_tail(8)),
    );
    let ended = sim
        .metrics
        .log
        .iter()
        .filter(|l| l.text.starts_with("Auto-Loot: Took"))
        .map(super::report::Logged::at)
        .fold(0.0_f64, f64::max);
    sim.run_for(40.0);
    let early: Vec<String> = sim
        .sent_at
        .iter()
        .filter(|(t, l)| *t >= loot_from && *t < ended && is_buff(l))
        .map(|(t, l)| format!("{t:.1} {l}"))
        .collect();
    sim.check(
        "no buff is cast until the last corpse is looted",
        early.is_empty(),
        format!("loot run {loot_from:.1} to {ended:.1}: {early:?}"),
    );
    let after = sim
        .sent_at
        .iter()
        .find(|(t, l)| *t >= ended && is_buff(l))
        .map(|(t, _)| *t);
    sim.check(
        "the round goes within 30 s after",
        after.is_some_and(|t| t - ended <= 30.0),
        format!(
            "first cast at {after:?}, loot done at {ended:.1}: {}",
            sim.log_tail(8)
        ),
    );
    sim.finish()
}

fn unseen_monster_behind_a_wall_is_no_fight(pace: &Pace) -> Report {
    let mut spec = mage("unseen-monster-behind-a-wall-is-no-fight", 300.0);
    let mut files = loot_files("loot_from = \"all corpses\"\n");
    files.push((
        "auto-combat.toml".into(),
        "[[monster]]\nname = \"Penned Mosswart\"\npriority = -1\n".into(),
    ));
    spec.files = files;
    let (ns, ew) = spec.at;
    let mut sim = Sim::new(pace, spec);
    sim.run.wall(
        (ns + 1.5 * UNIT, ew - 4.0 * UNIT),
        (ns + 1.5 * UNIT, ew + 4.0 * UNIT),
    );
    let penned = sim.spawn_near(&post("Penned Mosswart"), 3.0, 0.0);
    stranger_corpse(&mut sim, -4.0, 0.0, 1);
    sim.run_for(3.0);
    sim.switch(F::Combat, true);
    sim.switch(F::SelfBuff, true);
    sim.switch(F::Loot, true);
    sim.run_until(60.0, |s| {
        s.metrics.kept_from_containers >= 1 && !s.world.buffs.is_empty()
    });
    let waited: Vec<String> = sim
        .metrics
        .log
        .iter()
        .filter(|l| l.text.contains("Buffs wait for the fight"))
        .map(|l| l.text.clone())
        .collect();
    sim.check(
        "buffs do not wait for it",
        waited.is_empty(),
        format!("{waited:?}"),
    );
    sim.check(
        "the buffs land",
        !sim.world.buffs.is_empty(),
        sim.log_tail(8),
    );
    let kept = sim.metrics.kept_from_containers;
    sim.check(
        "the corpse is looted",
        kept >= 1,
        format!("{kept}: {}", sim.log_tail(8)),
    );
    let at_it = sim
        .sent_at
        .iter()
        .any(|(_, l)| l.starts_with("cast ") && l.ends_with(&format!("{penned:#x}")));
    sim.check("the penned mosswart is left alone", !at_it, sim.log_tail(8));
    sim.finish()
}

fn loot_starves_after_8_seconds(pace: &Pace) -> Report {
    let mut spec = mage("loot-starves-after-8-seconds", 300.0);
    spec.files = loot_files("loot_from = \"all corpses\"\n");
    let mut sim = Sim::new(pace, spec);
    let target = sim.spawn_near(&post("Training Golem"), 15.0, 0.0);
    stranger_corpse(&mut sim, -3.0, 0.0, 1);
    sim.run_for(3.0);
    let corpse = corpses(&sim);
    sim.switch(F::Combat, true);
    let fighting = sim.run_until(10.0, |s| {
        s.sent_at
            .iter()
            .any(|(_, l)| l.starts_with("cast ") && l.ends_with(&format!("{target:#x}")))
    });
    sim.check("the fight begins", fighting, sim.log_tail(8));
    sim.switch(F::Loot, true);
    let on = sim.now();
    let opened_at = |s: &Sim| {
        s.sent_at
            .iter()
            .find(|(_, l)| corpse.iter().any(|c| l == &format!("use {c:#x}")))
            .map(|(t, _)| *t)
    };
    sim.run_until(30.0, |s| opened_at(s).is_some());
    let opened = opened_at(&sim);
    let alive = sim.world.mobs.contains_key(&target);
    sim.check(
        "the corpse is opened 8 to 12 s after Auto-Loot goes on",
        opened.is_some_and(|t| (8.0..=12.0).contains(&(t - on))),
        format!("opened at {opened:?}, on at {on:.1}: {}", sim.log_tail(8)),
    );
    sim.check("the fight still goes on", alive, sim.log_tail(8));
    let said = sim
        .metrics
        .log
        .iter()
        .filter(|l| l.text.starts_with("Auto-Loot waited") && l.text.contains("behind Auto-Combat"))
        .count();
    sim.check("the wait is said once", said == 1, format!("{said} times"));
    sim.finish()
}
