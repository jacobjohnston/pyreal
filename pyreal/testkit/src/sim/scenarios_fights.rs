//! Scenarios for the monsters a fight takes on: one hitting the character is fought whatever
//! passed it over before, a monster of the attacker's name behind a wall is never chased, one
//! hitting from where the client can't see it holds the patrol and is fought, Drain Health tops
//! health off in a fight in place of Heal Self, and a monster out of sight is left to the walks
//! of a route or a hunt, as in RynthAi.

use pyreal_plugin_api::BotFeature;

use pyreal_plugin_host::automation::hunt::WhereToHunt;

use super::kit::{fighter, mage, nav, LAID_OUT_FOR};
use super::scenario::{Activity, Pace, Scenario};
use super::scenarios_lanes::archer;
use super::world::{DebuffFate, DebuffScript, MobKind, MobSpec, Style};
use super::{Report, Room, Sim};
use crate::plugins::PluginRun;

use Activity as A;
use BotFeature as F;

/// Heal Self I's and Drain Health Other VI's ids.
const HEAL_SELF: u32 = 15;
const DRAIN_HEALTH: u32 = 0x0E22;
/// The debuffers' spells: id, name and school.
const DEBUFFS: &[(u32, &str, u32)] = &[
    (IMPERIL, "Imperil Other VI", 2),
    (CORROSION, "Corrosion VI", 5),
    (CORRUPTION, "Corruption VI", 5),
];
const IMPERIL: u32 = 0x0E30;
const CORROSION: u32 = 0x0E31;
const CORRUPTION: u32 = 0x0E32;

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
    Scenario {
        name: "far-corruption-is-cast-again",
        about: "Two drudges of one name about 20 m off, Corruption on each before the attacks: the first one's is resisted, told only once it has flown there. It is cast at that one again, then once at the other, and no attack goes between.",
        features: &[F::Combat],
        activities: &[],
        rows: &[],
        gap: None,
        run: far_corruption_is_cast_again,
    },
    Scenario {
        name: "corrosion-then-corruption-far-off",
        about: "A drudge 28 m off resists Corrosion: Corrosion is cast again before Corruption, and Corruption once.",
        features: &[F::Combat],
        activities: &[],
        rows: &[],
        gap: None,
        run: corrosion_then_corruption_far_off,
    },
    Scenario {
        name: "fizzled-debuff-before-the-attacks",
        about: "Imperil fizzles twice: it is cast again each time before any attack, and the third lands.",
        features: &[F::Combat],
        activities: &[],
        rows: &[],
        gap: None,
        run: fizzled_debuff_before_the_attacks,
    },
    Scenario {
        name: "debuff-out-of-range-is-given-up-on",
        about: "A drudge stays 20 m off, too far for Imperil and near enough for a bolt: Imperil is refused three times, given up on with a line that says it was out of range, and the attacks go on.",
        features: &[F::Combat],
        activities: &[],
        rows: &[],
        gap: None,
        run: debuff_out_of_range_is_given_up_on,
    },
    Scenario {
        name: "fighter-and-a-drudge-behind-a-wall",
        about: "Auto-Combat alone, a drudge beside the fighter and another 14 m off behind a wall: the near one dies, the fighter stays where it stands and the far one is left, as in RynthAi.",
        features: &[F::Combat],
        activities: &[],
        rows: &[],
        gap: None,
        run: fighter_and_a_drudge_behind_a_wall,
    },
    Scenario {
        name: "fighter-and-a-drudge-behind-a-wall-on-a-route",
        about: "The same with a route that leads round the wall: the route's walk brings the far drudge in sight and it dies, and Auto-Combat makes no walk of its own.",
        features: &[F::Combat, F::CombatRoute],
        activities: &[],
        rows: &[],
        gap: None,
        run: fighter_and_a_drudge_behind_a_wall_on_a_route,
    },
    Scenario {
        name: "fighter-and-a-drudge-in-sight",
        about: "Auto-Combat alone, a drudge beside the fighter and another 14 m off in sight: both die, the server running the fighter to the far one.",
        features: &[F::Combat],
        activities: &[],
        rows: &[],
        gap: None,
        run: fighter_and_a_drudge_in_sight,
    },
    Scenario {
        name: "archer-and-a-drudge-behind-a-wall",
        about: "Auto-Combat alone, a drudge beside the archer and another 14 m off behind a wall: the near one dies, the archer stays where it stands and the far one is left, as in RynthAi.",
        features: &[F::Combat],
        activities: &[],
        rows: &[],
        gap: None,
        run: archer_and_a_drudge_behind_a_wall,
    },
    Scenario {
        name: "archer-and-a-drudge-behind-a-wall-on-a-route",
        about: "The same with a route that leads round the wall: the route's walk brings the far drudge in sight and it dies, and Auto-Combat makes no walk of its own.",
        features: &[F::Combat, F::CombatRoute],
        activities: &[],
        rows: &[],
        gap: None,
        run: archer_and_a_drudge_behind_a_wall_on_a_route,
    },
    Scenario {
        name: "archer-and-a-drudge-in-sight",
        about: "Auto-Combat alone, a drudge beside the archer and another 14 m off in sight: both die, the far one shot from where the archer stands.",
        features: &[F::Combat],
        activities: &[],
        rows: &[],
        gap: None,
        run: archer_and_a_drudge_in_sight,
    },
    Scenario {
        name: "mage-and-a-drudge-behind-a-wall",
        about: "Auto-Combat alone, a drudge beside the mage and another 14 m off behind a wall: the near one dies, the mage stays where it stands and the far one is left, as in RynthAi.",
        features: &[F::Combat],
        activities: &[],
        rows: &[],
        gap: None,
        run: mage_and_a_drudge_behind_a_wall,
    },
    Scenario {
        name: "mage-and-a-drudge-behind-a-wall-on-a-route",
        about: "The same with a route that leads round the wall: the route's walk brings the far drudge in sight and it dies, and Auto-Combat makes no walk of its own.",
        features: &[F::Combat, F::CombatRoute],
        activities: &[],
        rows: &[],
        gap: None,
        run: mage_and_a_drudge_behind_a_wall_on_a_route,
    },
    Scenario {
        name: "mage-and-a-drudge-in-sight",
        about: "Auto-Combat alone, a drudge beside the mage and another 14 m off in sight: both die, the far one cast at from where the mage stands.",
        features: &[F::Combat],
        activities: &[],
        rows: &[],
        gap: None,
        run: mage_and_a_drudge_in_sight,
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
    spec.files
        .push(("auto-combat.toml".into(), LAID_OUT_FOR.into()));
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

/// Auto-Combat kills a drudge 1.5 m off; another stands still 14 m north, behind a wall when
/// `hidden`. With `route` a route leads round the wall's end to it. As in RynthAi, one out of
/// sight is left to the walks of a route or a hunt, and one in sight is fought from where the
/// character stands, the server running a `melee` character to it.
fn out_of_sight(
    pace: &Pace,
    mut spec: super::Spec,
    hidden: bool,
    route: bool,
    melee: bool,
) -> Report {
    let unit = pyreal_plugin_host::places::UNIT;
    let (ns, ew) = spec.at;
    if route {
        let round = [(ns, ew + 13.0 / unit), (ns + 14.0 / unit, ew + 13.0 / unit)];
        spec.files.push(("routes/Round.nav".into(), nav(4, &round)));
    }
    let mut sim = Sim::new(pace, spec);
    if hidden {
        sim.run.wall(
            (ns + 7.0 / unit, ew - 10.0 / unit),
            (ns + 7.0 / unit, ew + 10.0 / unit),
        );
    }
    let still = MobSpec {
        aggro_range: 0.0,
        wander: 0.0,
        ..MobSpec::drudge()
    };
    let near = sim.spawn_near(&still, 0.0, 1.5);
    let far = sim.spawn_near(&still, 14.0, 0.0);
    if route {
        sim.run.host().set_where_to_hunt(WhereToHunt {
            route: Some("Round.nav".into()),
            ..WhereToHunt::default()
        });
    }
    sim.run_for(1.0);
    let from = player_at(&sim);
    let mut most: f64 = 0.0;
    sim.switch(F::Combat, true);
    if route {
        sim.switch(F::CombatRoute, true);
    }
    sim.run_until(90.0, |s| {
        if let (Some(a), Some(b)) = (from.as_ref(), player_at(s)) {
            most = most.max(metres(a, &b));
        }
        false
    });
    let near_dead = !sim.world.mobs.contains_key(&near);
    let far_dead = !sim.world.mobs.contains_key(&far);
    let own_walk = sim.logged("going round to");
    println!(
        "OUT-OF-SIGHT hidden {hidden} route {route}: moved {most:.1} m, far one dead {far_dead}, \
         Auto-Combat's own walk {own_walk}"
    );
    sim.check("the near drudge dies", near_dead, sim.log_tail(6));
    sim.check(
        "Auto-Combat walks round to no monster",
        !own_walk,
        sim.log_tail(8),
    );
    sim.check(
        "the far drudge dies only where it comes in sight",
        far_dead == (!hidden || route),
        format!("dead {far_dead}: {}", sim.log_tail(8)),
    );
    sim.check(
        "the character leaves its place only by the route or the server's charge",
        (most > 1.5) == (route || (melee && !hidden)),
        format!("moved {most:.1} m: {}", sim.log_tail(8)),
    );
    sim.finish()
}

fn fighter_and_a_drudge_behind_a_wall(pace: &Pace) -> Report {
    out_of_sight(
        pace,
        fighter("fighter-and-a-drudge-behind-a-wall"),
        true,
        false,
        true,
    )
}

fn fighter_and_a_drudge_behind_a_wall_on_a_route(pace: &Pace) -> Report {
    out_of_sight(
        pace,
        fighter("fighter-and-a-drudge-behind-a-wall-on-a-route"),
        true,
        true,
        true,
    )
}

fn fighter_and_a_drudge_in_sight(pace: &Pace) -> Report {
    out_of_sight(
        pace,
        fighter("fighter-and-a-drudge-in-sight"),
        false,
        false,
        true,
    )
}

fn archer_and_a_drudge_behind_a_wall(pace: &Pace) -> Report {
    out_of_sight(
        pace,
        archer("archer-and-a-drudge-behind-a-wall", 200),
        true,
        false,
        false,
    )
}

fn archer_and_a_drudge_behind_a_wall_on_a_route(pace: &Pace) -> Report {
    out_of_sight(
        pace,
        archer("archer-and-a-drudge-behind-a-wall-on-a-route", 200),
        true,
        true,
        false,
    )
}

fn archer_and_a_drudge_in_sight(pace: &Pace) -> Report {
    out_of_sight(
        pace,
        archer("archer-and-a-drudge-in-sight", 200),
        false,
        false,
        false,
    )
}

fn mage_and_a_drudge_behind_a_wall(pace: &Pace) -> Report {
    out_of_sight(
        pace,
        mage("mage-and-a-drudge-behind-a-wall", 300.0),
        true,
        false,
        false,
    )
}

fn mage_and_a_drudge_behind_a_wall_on_a_route(pace: &Pace) -> Report {
    out_of_sight(
        pace,
        mage("mage-and-a-drudge-behind-a-wall-on-a-route", 300.0),
        true,
        true,
        false,
    )
}

fn mage_and_a_drudge_in_sight(pace: &Pace) -> Report {
    out_of_sight(
        pace,
        mage("mage-and-a-drudge-in-sight", 300.0),
        false,
        false,
        false,
    )
}

/// A mage whose rule casts `debuffs`, on every monster first with `all`.
fn debuffer(name: &str, debuffs: &str, all: bool) -> super::Spec {
    let mut spec = mage(name, 400.0);
    spec.me.skills.insert("Void Magic".into(), 400.0);
    spec.me.regen = [50.0, 50.0, 50.0];
    spec.prepare = Some(|r| {
        r.with_spells(DEBUFFS, true)
            .with_creature_targets(&DEBUFFS.iter().map(|d| d.0).collect::<Vec<_>>())
    });
    spec.files = vec![(
        "auto-combat.toml".into(),
        format!("debuff_all = {all}\n\n[[monster]]\ndamage = \"fire\"\ndebuffs = [{debuffs}]\n"),
    )];
    spec
}

/// A fight with hardy drudges that stand `metres` off, the debuffs answered by `script`: the
/// spells cast, and at which.
fn debuffed(sim: &mut Sim, metres: &[f64], script: DebuffScript, secs: f64) -> Vec<(u32, usize)> {
    let ids: Vec<u32> = (metres.iter().enumerate())
        .map(|(i, m)| {
            let mob = MobSpec {
                hp: 1_000_000,
                aggro_range: 0.0,
                wander: 0.0,
                ..MobSpec::drudge()
            };
            #[allow(clippy::cast_precision_loss)]
            sim.spawn_near(&mob, i as f64 * 1.5, *m)
        })
        .collect();
    sim.world.debuffs = Some(script);
    sim.run_for(0.5);
    sim.switch(F::Combat, true);
    sim.run_for(secs);
    sim.sent_at
        .iter()
        .filter_map(|(_, l)| {
            let mut words = l.split(' ');
            (words.next() == Some("cast")).then_some(())?;
            let spell = words.next()?.parse().ok()?;
            let at = words.next()?;
            Some((spell, ids.iter().position(|id| format!("{id:#x}") == at)?))
        })
        .collect()
}

/// Checks that `casts` begin with `first`, then hold nothing but attacks.
fn debuffs_were(sim: &mut Sim, casts: &[(u32, usize)], first: &[(u32, usize)]) {
    let detail = format!("{casts:x?}: {}", sim.log_tail(8));
    sim.check(
        "the debuffs go out in order before the attacks",
        casts.starts_with(first),
        detail.clone(),
    );
    let after = casts.get(first.len()..).unwrap_or_default();
    sim.check(
        "then only attacks",
        !after.is_empty() && after.iter().all(|(s, _)| *s != IMPERIL && *s != CORRUPTION),
        detail,
    );
}

fn far_corruption_is_cast_again(pace: &Pace) -> Report {
    let spec = debuffer("far-corruption-is-cast-again", "\"corruption\"", true);
    let mut sim = Sim::new(pace, spec);
    let script = DebuffScript {
        fates: [DebuffFate::Resisted].into(),
        reach: None,
    };
    let casts = debuffed(&mut sim, &[20.0, 21.0], script, 20.0);
    let c = CORRUPTION;
    debuffs_were(&mut sim, &casts, &[(c, 0), (c, 0), (c, 1)]);
    sim.finish()
}

fn corrosion_then_corruption_far_off(pace: &Pace) -> Report {
    let spec = debuffer(
        "corrosion-then-corruption-far-off",
        "\"corrosion\", \"corruption\"",
        false,
    );
    let mut sim = Sim::new(pace, spec);
    let script = DebuffScript {
        fates: [DebuffFate::Resisted].into(),
        reach: None,
    };
    let casts = debuffed(&mut sim, &[28.0], script, 14.0);
    let first = [(CORROSION, 0), (CORROSION, 0), (CORRUPTION, 0)];
    debuffs_were(&mut sim, &casts, &first);
    sim.finish()
}

fn fizzled_debuff_before_the_attacks(pace: &Pace) -> Report {
    let spec = debuffer("fizzled-debuff-before-the-attacks", "\"imperil\"", false);
    let mut sim = Sim::new(pace, spec);
    let script = DebuffScript {
        fates: [DebuffFate::Fizzles; 2].into(),
        reach: None,
    };
    let casts = debuffed(&mut sim, &[8.0], script, 20.0);
    debuffs_were(&mut sim, &casts, &[(IMPERIL, 0); 3]);
    sim.finish()
}

fn debuff_out_of_range_is_given_up_on(pace: &Pace) -> Report {
    let spec = debuffer("debuff-out-of-range-is-given-up-on", "\"imperil\"", false);
    let mut sim = Sim::new(pace, spec);
    let script = DebuffScript {
        fates: [].into(),
        reach: Some(15.0),
    };
    let casts = debuffed(&mut sim, &[20.0], script, 90.0);
    let tries = casts.iter().filter(|(s, _)| *s == IMPERIL).count();
    let detail = format!("{casts:x?}: {}", sim.log_tail(8));
    sim.check("three tries in 90 s", tries == 3, detail.clone());
    sim.check(
        "the attacks go on",
        casts.iter().filter(|(s, _)| *s != IMPERIL).count() > 10,
        detail,
    );
    let said = sim.logged("out of range 3 times in a row");
    sim.check("the log says it was out of range", said, sim.log_tail(8));
    let resisted = sim.logged("were resisted or failed");
    sim.check("and not resisted", !resisted, sim.log_tail(8));
    sim.finish()
}
