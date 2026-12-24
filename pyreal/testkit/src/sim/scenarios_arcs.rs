//! Scenarios for a mage whose rule casts arc spells, whose arcs rise into a low ceiling, the top of
//! a doorway, the floor above a stair or a pillar: an arc that would not land is never cast, a bolt
//! goes in its place at once, and an arc with room goes as the rule asks.

use pyreal_plugin_api::BotFeature;

use super::kit::{all_dead, count, first, mage, UNIT};
use super::scenario::{Pace, Scenario};
use super::world::MobSpec;
use super::{Report, Sim, Spec};

use BotFeature as F;

const FLAME_BOLT: u32 = 27;
const FLAME_ARC: u32 = 2739;

/// The longest from Auto-Combat's start to its first spell, seconds: the caster goes into its
/// stance first.
const FIRST_CAST: f64 = 4.0;

/// The arcs' scenarios.
pub const ALL: &[Scenario] = &[
    Scenario {
        name: "arcs-under-a-low-ceiling",
        about: "A mage told to cast arcs under a ceiling 2.2 m up, a drudge 28 m off and another 8 m off: no arc bursts on the ceiling, the near one is fought with arcs, and the far one with bolts from the first cast.",
        features: &[F::Combat],
        activities: &[],
        rows: &[],
        gap: None,
        run: arcs_under_a_low_ceiling,
    },
    Scenario {
        name: "arcs-at-a-doorway",
        about: "A drudge 24 m off through a doorway 2.15 m high: the arc would meet its top, so bolts go from the first cast and the drudge dies.",
        features: &[F::Combat],
        activities: &[],
        rows: &[],
        gap: None,
        run: arcs_at_a_doorway,
    },
    Scenario {
        name: "arcs-up-a-stair",
        about: "A drudge up a stair, 14 m off and 3 m higher, where the floor above ends halfway: a line of sight passes under it and an arc does not, so bolts go.",
        features: &[F::Combat],
        activities: &[],
        rows: &[],
        gap: None,
        run: arcs_up_a_stair,
    },
    Scenario {
        name: "arcs-past-a-pillar",
        about: "A drudge stands behind a pillar and another in the open: the one in the open dies by arcs, and nothing is cast at the pillar.",
        features: &[F::Combat],
        activities: &[],
        rows: &[],
        gap: None,
        run: arcs_past_a_pillar,
    },
    Scenario {
        name: "arcs-in-the-open",
        about: "Two drudges in the open, 28 m and 12 m off: both die by arcs, and no bolt goes.",
        features: &[F::Combat],
        activities: &[],
        rows: &[],
        gap: None,
        run: arcs_in_the_open,
    },
    Scenario {
        name: "arcs-and-no-bolt-known",
        about: "A mage that knows arcs and no bolt under a low ceiling: nothing goes at the far drudge, the near one dies by arcs, and the far one dies once it comes near.",
        features: &[F::Combat],
        activities: &[],
        rows: &[],
        gap: None,
        run: arcs_and_no_bolt_known,
    },
];

/// A mage that casts arcs, knowing Flame Arc I beside Flame Bolt I.
fn arcs(name: &str) -> Spec {
    let mut spec = mage(name, 300.0);
    spec.files = vec![(
        "auto-combat.toml".into(),
        "[[monster]]\nshapes = [\"arc\"]\n".into(),
    )];
    spec.prepare = Some(|r| {
        r.with_spells(&[(FLAME_ARC, "Flame Arc I", 1)], true)
            .with_creature_targets(&[FLAME_ARC, FLAME_BOLT])
    });
    spec
}

/// A drudge that stands where it is put.
fn still() -> MobSpec {
    MobSpec {
        aggro_range: 0.0,
        wander: 0.0,
        ..MobSpec::drudge()
    }
}

/// Map coordinates `north` and `east` metres from the character.
fn off(sim: &Sim, north: f64, east: f64) -> (f64, f64) {
    let (ns, ew, _) = sim.run.player_place().unwrap_or((42.1, 33.6, 0.0));
    (ns + north * UNIT, ew + east * UNIT)
}

/// The arcs and the bolts cast so far.
fn cast(sim: &Sim) -> (usize, usize) {
    (
        count(sim, &format!("cast {FLAME_ARC} ")),
        count(sim, &format!("cast {FLAME_BOLT} ")),
    )
}

/// Auto-Combat on till every one of `ids` is dead or `limit` seconds pass; that no arc burst, that
/// they died, and that the first spell went within [`FIRST_CAST`].
fn fight(sim: &mut Sim, ids: &[u32], limit: f64) {
    sim.run_for(1.0);
    let from = sim.now();
    sim.switch(F::Combat, true);
    sim.run_until(limit, |s| all_dead(s, ids));
    let dead = all_dead(sim, ids);
    sim.check("every drudge in reach dies", dead, sim.log_tail(8));
    let walled = sim.metrics.walled;
    sim.check(
        "no arc bursts on the way",
        walled == 0,
        format!("{walled}: {}", sim.log_tail(8)),
    );
    let went = first(sim, "cast ", "").map_or(f64::INFINITY, |t| t - from);
    sim.check(
        "the first spell goes at once",
        went <= FIRST_CAST,
        format!("{went:.1} s: {}", sim.log_tail(8)),
    );
}

/// That only bolts went, or only arcs.
fn only(sim: &mut Sim, bolts: bool) {
    let (a, b) = cast(sim);
    let (name, ok) = if bolts {
        ("bolts go and no arc", a == 0 && b > 0)
    } else {
        ("arcs go and no bolt", a > 0 && b == 0)
    };
    sim.check(
        name,
        ok,
        format!("{a} arcs, {b} bolts: {}", sim.log_tail(8)),
    );
}

/// A ceiling `height` metres up, 60 m each way.
fn ceiling(sim: &mut Sim, height: f64) {
    let (a, b) = (off(sim, -60.0, -60.0), off(sim, 60.0, 60.0));
    sim.run.ceiling(a, b, height);
}

fn arcs_under_a_low_ceiling(pace: &Pace) -> Report {
    let mut sim = Sim::new(pace, arcs("arcs-under-a-low-ceiling"));
    ceiling(&mut sim, 2.2);
    let near = sim.spawn_near(&still(), 8.0, 0.0);
    let far = sim.spawn_near(&still(), 28.0, 0.0);
    fight(&mut sim, &[near], 60.0);
    sim.run_until(60.0, |s| !s.world.mobs.contains_key(&far));
    let at = |spell: u32, id: u32| count(&sim, &format!("cast {spell} {id:#x}"));
    let (near_arcs, near_bolts) = (at(FLAME_ARC, near), at(FLAME_BOLT, near));
    let (far_arcs, far_bolts) = (at(FLAME_ARC, far), at(FLAME_BOLT, far));
    sim.check(
        "the near one is fought with arcs",
        near_arcs > 0 && near_bolts == 0,
        format!("{near_arcs} arcs, {near_bolts} bolts"),
    );
    let dead = !sim.world.mobs.contains_key(&far);
    sim.check(
        "the far one dies by bolts alone",
        dead && far_arcs == 0 && far_bolts > 0,
        format!("dead {dead}, {far_arcs} arcs, {far_bolts} bolts"),
    );
    let last = sim
        .sent_at
        .iter()
        .rfind(|(_, l)| l.starts_with(&format!("cast {FLAME_ARC} ")))
        .map_or(f64::INFINITY, |(t, _)| *t);
    let went = first(&sim, &format!("cast {FLAME_BOLT} "), "").map_or(f64::INFINITY, |t| t - last);
    sim.check(
        "the bolt goes at once",
        went <= FIRST_CAST,
        format!("{went:.1} s after the last arc"),
    );
    let walled = sim.metrics.walled;
    sim.check("no arc bursts at all", walled == 0, format!("{walled}"));
    sim.finish()
}

fn arcs_at_a_doorway(pace: &Pace) -> Report {
    let mut sim = Sim::new(pace, arcs("arcs-at-a-doorway"));
    let (a, b) = (off(&sim, 12.0, -10.0), off(&sim, 12.0, 10.0));
    sim.run.beam(a, b, 2.15);
    let id = sim.spawn_near(&still(), 24.0, 0.0);
    fight(&mut sim, &[id], 60.0);
    only(&mut sim, true);
    sim.finish()
}

fn arcs_up_a_stair(pace: &Pace) -> Report {
    let mut sim = Sim::new(pace, arcs("arcs-up-a-stair"));
    let (a, b) = (off(&sim, 7.0, -10.0), off(&sim, 7.0, 10.0));
    sim.run.beam(a, b, 3.0);
    let id = sim.spawn_near(&MobSpec { z: 3.0, ..still() }, 14.0, 0.0);
    fight(&mut sim, &[id], 60.0);
    only(&mut sim, true);
    sim.finish()
}

fn arcs_past_a_pillar(pace: &Pace) -> Report {
    let mut sim = Sim::new(pace, arcs("arcs-past-a-pillar"));
    let (a, b) = (off(&sim, 6.0, -0.5), off(&sim, 6.0, 0.5));
    sim.run.wall(a, b);
    let hidden = sim.spawn_near(&still(), 12.0, 0.0);
    let open = sim.spawn_near(&still(), 12.0, 10.0);
    fight(&mut sim, &[open], 60.0);
    only(&mut sim, false);
    let casts = cast(&sim);
    sim.run_for(20.0);
    let still_there = sim.world.mobs.contains_key(&hidden);
    sim.check(
        "nothing is cast at the pillar",
        cast(&sim) == casts && still_there,
        format!("{casts:?} then {:?}: {}", cast(&sim), sim.log_tail(8)),
    );
    sim.finish()
}

fn arcs_in_the_open(pace: &Pace) -> Report {
    let mut sim = Sim::new(pace, arcs("arcs-in-the-open"));
    let ids = [
        sim.spawn_near(&still(), 28.0, 0.0),
        sim.spawn_near(&still(), 12.0, 6.0),
    ];
    fight(&mut sim, &ids, 90.0);
    only(&mut sim, false);
    sim.finish()
}

fn arcs_and_no_bolt_known(pace: &Pace) -> Report {
    let mut spec = arcs("arcs-and-no-bolt-known");
    spec.prepare = Some(|r| {
        r.with_spells(&[(FLAME_ARC, "Flame Arc I", 1)], true)
            .with_creature_targets(&[FLAME_ARC])
            .without_spells(&[FLAME_BOLT])
    });
    let mut sim = Sim::new(pace, spec);
    ceiling(&mut sim, 2.2);
    let near = sim.spawn_near(&still(), 8.0, 0.0);
    let far = sim.spawn_near(&still(), 28.0, 0.0);
    fight(&mut sim, &[near], 60.0);
    let (arcs, _) = cast(&sim);
    sim.run_for(15.0);
    let (after, _) = cast(&sim);
    sim.check(
        "nothing goes at the far one",
        after == arcs,
        format!("{} arcs: {}", after - arcs, sim.log_tail(8)),
    );
    sim.check(
        "the log says why",
        sim.logged("an arc spell would hit a wall or a ceiling on its way"),
        sim.log_tail(8),
    );
    // It comes near, where an arc stays under the ceiling.
    if let Some(m) = sim.world.mobs.get_mut(&far) {
        m.aggro_range = 40.0;
    }
    sim.run_until(60.0, |s| !s.world.mobs.contains_key(&far));
    let dead = !sim.world.mobs.contains_key(&far);
    let walled = sim.metrics.walled;
    sim.check(
        "it dies once it comes near, and no arc bursts",
        dead && walled == 0,
        format!("dead {dead}, {walled} burst: {}", sim.log_tail(8)),
    );
    sim.finish()
}
