//! Scenarios for the monsters a fight takes on: one hitting the character is fought whatever
//! passed it over before, a monster of the attacker's name behind a wall is never chased, one
//! hitting from where the client can't see it holds the patrol and is fought, and Drain Health
//! tops health off in a fight in place of Heal Self.

use pyreal_plugin_api::BotFeature;

use super::kit::{fighter, mage};
use super::scenario::{Activity, Pace, Scenario};
use super::world::{MobKind, MobSpec, Style};
use super::{Report, Room, Sim};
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
        name: "unplaced-attacker-is-fought",
        about: "On a dungeon patrol a Tusker Slave the client has lost hits the character: the patrol stands still and the log says why. Then one hits from behind a screen: Auto-Combat attacks it within 2 s of its first blow, and the patrol makes no walk meanwhile.",
        features: &[F::Combat, F::CombatRoam],
        activities: &[],
        rows: &[],
        gap: None,
        run: unplaced_attacker_is_fought,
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
    // RynthAi's Melee through walls would strike the Tusker behind the wall, 1.8 m off, where
    // it stands. Off here, so the fight's own rule for a walled monster is what is tried.
    let mut spec = fighter("attacker-behind-a-wall-not-chased");
    spec.files = vec![(
        "auto-combat.toml".into(),
        "[sight]
melee_through_walls = false
"
        .into(),
    )];
    let mut sim = Sim::new(pace, spec);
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

/// The character's place in the scripted world.
fn player_at(sim: &Sim) -> Option<pyreal_primitives::Position> {
    sim.run.player_position()
}

/// Metres between two places on the ground.
fn metres(a: &pyreal_primitives::Position, b: &pyreal_primitives::Position) -> f64 {
    let ((ax, ay, _), (bx, by, _)) = (
        pyreal_plugin_host::places::global(a),
        pyreal_plugin_host::places::global(b),
    );
    ((ax - bx).powi(2) + (ay - by).powi(2)).sqrt()
}

/// Until the character is struck again, or `secs` pass: when it was.
fn next_blow(sim: &mut Sim, secs: f64) -> Option<f64> {
    let hits = sim.metrics.hits_taken;
    sim.run_until(secs, |s| s.metrics.hits_taken > hits)
        .then(|| sim.now())
}

/// Over `secs`, how far the character moved from where it stood and whether the patrol began a
/// walk.
fn held_still(sim: &mut Sim, secs: f64) -> (f64, bool) {
    let from = player_at(sim);
    let since = sim.now();
    let mut most: f64 = 0.0;
    sim.run_until(secs, |s| {
        if let (Some(a), Some(b)) = (from.as_ref(), player_at(s)) {
            most = most.max(metres(a, &b));
        }
        false
    });
    let walked = sim
        .metrics
        .log
        .iter()
        .any(|l| l.at() > since && l.text.contains("Hunting an area: walking"));
    (most, walked)
}

fn unplaced_attacker_is_fought(pace: &Pace) -> Report {
    use pyreal_plugin_host::automation::hunt::WhereToHunt;
    use pyreal_primitives::{CellId, Frame, Position, Quat, Vec3};
    const TUSKER: &str = "Tusker Slave";
    let at = |i: u32| {
        Position::new(
            CellId(0x01E3_0100 + i),
            Frame::new(
                Vec3::new(
                    20.0 + 20.0 * f32::from(u16::try_from(i).unwrap_or(0)),
                    -20.0,
                    0.0,
                ),
                Quat::IDENTITY,
            ),
        )
    };
    let centres: Vec<Position> = (0..5).map(at).collect();
    let mut spec = fighter("unplaced-attacker-is-fought");
    spec.start = Some(centres[2]);
    spec.rooms = centres
        .iter()
        .enumerate()
        .map(|(i, c)| Room {
            name: format!("room {}", i + 1),
            centre: *c,
            radius: 3.5,
        })
        .collect();
    let mut sim = Sim::new(pace, spec);
    let rooms = (0..5_u32)
        .map(|i| pyreal_navigation::Room {
            centre: at(i),
            cells: vec![CellId(0x01E3_0100 + i)],
            area: 100.0,
            rise: 0.0,
            neighbours: [i.checked_sub(1), (i < 4).then_some(i + 1)]
                .into_iter()
                .flatten()
                .collect(),
        })
        .collect();
    sim.run
        .scripted_rooms(Ok(pyreal_navigation::RoomGraph { rooms, start: 2 }));
    sim.run.host().set_where_to_hunt(WhereToHunt {
        ..WhereToHunt::default()
    });
    sim.run_for(0.5);
    sim.switch(F::Combat, true);
    sim.switch(F::CombatRoam, true);
    let walking = sim.run_until(30.0, |s| s.logged("Hunting an area: walking"));
    sim.check("the patrol walks", walking, sim.log_tail(6));
    sim.run_for(1.0);
    let tusker = MobSpec {
        hp: 90,
        attack: 400.0,
        interval: 1.0,
        aggro_range: 20.0,
        wander: 0.0,
        ..MobSpec::drudge().named(TUSKER, None)
    };
    // One the client has lost: the server still has it, at the character's side.
    let beside = |p: Position, east: f32| {
        let mut p = p;
        p.frame.origin.x += east;
        p
    };
    let here = player_at(&sim).unwrap_or(centres[2]);
    let lost = sim
        .world
        .spawn_mob_at(&mut sim.run, &tusker, beside(here, 1.5));
    sim.run.remove(lost);
    let first = next_blow(&mut sim, 30.0);
    sim.check("the lost Tusker hits", first.is_some(), sim.log_tail(6));
    // The walk in flight stops at the next tick; from then on nothing moves.
    sim.run_for(0.5);
    let (moved, walked) = held_still(&mut sim, 4.0);
    sim.check(
        "the patrol stands still while the lost Tusker hits",
        moved < 0.3 && !walked,
        format!("moved {moved:.1} m, walked {walked}: {}", sim.log_tail(8)),
    );
    sim.check(
        "the log says the Tusker can't be seen",
        sim.logged("Tusker Slave is hitting you but can't be seen, so automation stands still."),
        sim.log_tail(8),
    );
    sim.check(
        "the log says why the blow was matched to no monster",
        sim.logged("Tusker Slave hit you, and no Tusker Slave is known to the client."),
        sim.log_tail(8),
    );
    sim.world.mobs.remove(&lost);
    let again = sim.run_until(30.0, |s| {
        s.metrics
            .log
            .iter()
            .rev()
            .take(4)
            .any(|l| l.text.contains("Hunting an area: walking"))
    });
    sim.check(
        "the patrol walks on once the blows stop",
        again,
        sim.log_tail(6),
    );
    sim.run_for(1.0);
    // One hitting from behind a screen the field marks as out of sight.
    let here = player_at(&sim).unwrap_or(centres[2]);
    let mut a = beside(here, 0.75);
    let mut b = a;
    a.frame.origin.y -= 3.0;
    b.frame.origin.y += 3.0;
    sim.run.places_mut().screens.push((a, b));
    let hidden = sim
        .world
        .spawn_mob_at(&mut sim.run, &tusker, beside(here, 1.5));
    let first = next_blow(&mut sim, 10.0).unwrap_or(f64::MAX);
    sim.run_until(10.0, |s| attacked_after(s, hidden, first).is_some());
    sim.run_until(3.0, |s| s.now() >= first + 2.5);
    let took = attacked_after(&sim, hidden, first).map_or(f64::INFINITY, |t| t - first);
    sim.check(
        "the attack on the Tusker behind the screen starts within 2 s of its first blow",
        took <= 2.0,
        format!("{took:.1} s: {}", sim.log_tail(8)),
    );
    let walks = sim
        .metrics
        .log
        .iter()
        .filter(|l| {
            l.at() > first + 0.5
                && l.at() <= first + 2.5
                && l.text.contains("Hunting an area: walking")
        })
        .count();
    sim.check(
        "the patrol makes no walk meanwhile",
        walks == 0,
        format!("{walks} walks: {}", sim.log_tail(8)),
    );
    sim.run_until(60.0, |s| !s.world.mobs.contains_key(&hidden));
    let dead = !sim.world.mobs.contains_key(&hidden);
    sim.check("the Tusker behind the screen dies", dead, sim.log_tail(6));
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
    // Out past where a monster makes a fight of itself: only Auto-Combat says it is one. Only a
    // rule fought with Life Magic beside War drains.
    spec.files = vec![(
        "auto-combat.toml".into(),
        "range = 30\n\n[[monster]]\nstyle = \"drain\"\n".into(),
    )];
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
