//! Scenarios in places from the retail data: a patrol of every room on the real floors and walls,
//! per era, and a hunt through one; a dungeon of each era with its doors, levers, plates and lava
//! where the launch world puts them; and a hunt on Holtburg's land. They open the retail dats, so
//! they run in the `dat` tier (and with `cargo xtask sim` where the data folders are set).

use std::rc::Rc;

use pyreal_automation::Coverage;
use pyreal_plugin_api::BotFeature;
use pyreal_plugin_host::automation::hunt::WhereToHunt;

use super::kit::{drudge, fighter, junk, loot_files};
use super::retail::{fixtures, Dungeon, FixtureKind, Land, Named, DUNGEONS, HOLTBURG};
use super::scenario::{Activity as A, Pace, Scenario};
use super::world::{Drop, MobSpec};
use super::{Report, Room, Sim, Spec};
use crate::plugins::GeometryRef;

use BotFeature as F;

/// The retail scenarios.
pub const ALL: &[Scenario] = &[
    Scenario {
        name: "glenden-wood-patrol-eor",
        about: "A patrol of Glenden Wood Dungeon (End of Retail) on its real floors covers nine rooms in ten within 45 minutes and never stands stuck 30 s.",
        features: &[F::CombatRoam],
        activities: &[],
        rows: &["nav:253", "nav:499", "nav:80"],
        gap: None,
        run: patrol_eor,
    },
    Scenario {
        name: "glenden-wood-patrol-2005",
        about: "The same patrol in the 2005 data.",
        features: &[F::CombatRoam],
        activities: &[],
        rows: &["nav:253", "nav:499"],
        gap: None,
        run: patrol_2005,
    },
    Scenario {
        name: "glenden-wood-patrol-1999",
        about: "The same patrol in the launch data.",
        features: &[F::CombatRoam],
        activities: &[],
        rows: &["nav:253", "nav:499"],
        gap: None,
        run: patrol_1999,
    },
    Scenario {
        name: "glenden-wood-hunt-eor",
        about: "Drudges stand in five of Glenden Wood's rooms: a patrol hunt kills four of them within 45 minutes.",
        features: &[F::CombatRoam, F::Combat],
        activities: &[],
        rows: &["nav:511", "nav:512", "nav:243"],
        gap: None,
        run: hunt_eor,
    },
    Scenario {
        name: "glenden-wood-kills-looted-eor",
        about: "Drudges carrying motes stand in five of Glenden Wood's rooms: a patrol hunt kills them, and Auto-Loot walks round the corners and down the ramps to each corpse and loots it, with no open timing out.",
        features: &[F::CombatRoam, F::Combat, F::Loot],
        activities: &[A::AutoLoot],
        rows: &[],
        gap: None,
        run: kills_looted_eor,
    },
    Scenario {
        name: "magma-tubes-patrol-1999",
        about: "A patrol of Mount Lethe Magma Tubes (1999) with its doors, levers and liquid magma where the launch world puts them (the magma in pits below the walkways) covers three rooms in four within 45 minutes, is burnt by the magma at most twice in one place, never stands stuck 30 s and never dies.",
        features: &[F::CombatRoam],
        activities: &[],
        rows: &["nav:253", "nav:499"],
        gap: None,
        run: magma_tubes_1999,
    },
    Scenario {
        name: "virindi-fort-levers-2005",
        about: "A patrol of Virindi Fort (2005) meets locked doors that open only from levers, some by the door and some far off: it opens a door by pulling its lever, never stands stuck 30 s, and covers three rooms in four within 45 minutes.",
        features: &[F::CombatRoam],
        activities: &[],
        rows: &["nav:253", "nav:337", "nav:515", "nav:518", "nav:522"],
        gap: None,
        run: virindi_fort_2005,
    },
    Scenario {
        name: "crater-caves-patrol-eor",
        about: "A patrol of Crater Caves Dungeon (End of Retail) among its hot air and liquid magma covers three rooms in four within 45 minutes, never stands stuck 30 s and never dies.",
        features: &[F::CombatRoam],
        activities: &[],
        rows: &["nav:253", "nav:499"],
        gap: None,
        run: crater_caves_eor,
    },
    Scenario {
        name: "holtburg-hunt-eor",
        about: "Four drudges stand 30 to 45 m off on the land just north of Holtburg, among its real buildings and trees: the hunt kills all four within 10 minutes and never stands stuck 30 s.",
        features: &[F::CombatRoam, F::Combat],
        activities: &[],
        rows: &["nav:356", "nav:357"],
        gap: None,
        run: holtburg_hunt_eor,
    },
];

/// The scenario's dungeon, loaded, and a spec standing in it.
fn in_dungeon(name: &str, d: &Named) -> (Spec, Rc<Dungeon>) {
    let dungeon = Rc::new(Dungeon::load(d));
    let mut spec = fighter(name);
    spec.start = Some(dungeon.start);
    spec.rooms = dungeon
        .rooms
        .rooms
        .iter()
        .enumerate()
        .map(|(i, r)| Room {
            name: format!("room {}", i + 1),
            centre: r.centre,
            radius: 4.0,
        })
        .collect();
    spec.geometry = Some(GeometryRef(
        dungeon.clone() as Rc<dyn crate::plugins::Geometry>
    ));
    (spec, dungeon)
}

/// The longest the character stood within a metre of one place while the hunt ran.
fn longest_still(trail: &[(f64, pyreal_primitives::Position)]) -> f64 {
    let mut best = 0.0_f64;
    let mut from = 0;
    for i in 0..trail.len() {
        while pyreal_plugin_host::places::ground_distance(&trail[from].1, &trail[i].1) > 1.0 {
            from += 1;
        }
        best = best.max(trail[i].0 - trail[from].0);
    }
    best
}

fn patrol(name: &str, pace: &Pace, d: &Named) -> Report {
    let (spec, dungeon) = in_dungeon(name, d);
    let mut sim = Sim::new(pace, spec);
    sim.world.era = d.era.weakness();
    sim.run.scripted_rooms(Ok(dungeon.rooms.clone()));
    // Every room, the small dead ends a patrol leaves out by default included.
    sim.run.host().set_where_to_hunt(WhereToHunt {
        coverage: Coverage::Everything,
        ..WhereToHunt::default()
    });
    sim.run_for(0.5);
    sim.switch(F::CombatRoam, true);
    let total = sim.metrics.rooms.len();
    let mut trail = Vec::new();
    sim.run_until(2700.0, |s| {
        if let Some(p) = s.run.places().player {
            trail.push((s.now(), p));
        }
        s.metrics.rooms_seen.len() * 10 >= total * 9
    });
    let seen = sim.metrics.rooms_seen.len();
    sim.check(
        "nine rooms in ten are covered within 45 minutes",
        seen * 10 >= total * 9,
        format!("{seen} of {total}: {}", sim.log_tail(6)),
    );
    let still = longest_still(&trail);
    sim.check(
        "never stuck in one place 30 s",
        still < 30.0,
        format!("{still:.0} s"),
    );
    sim.finish()
}

fn patrol_eor(pace: &Pace) -> Report {
    patrol("glenden-wood-patrol-eor", pace, &DUNGEONS[0])
}

fn patrol_2005(pace: &Pace) -> Report {
    patrol("glenden-wood-patrol-2005", pace, &DUNGEONS[1])
}

fn patrol_1999(pace: &Pace) -> Report {
    patrol("glenden-wood-patrol-1999", pace, &DUNGEONS[2])
}

fn hunt_eor(pace: &Pace) -> Report {
    let (spec, dungeon) = in_dungeon("glenden-wood-hunt-eor", &DUNGEONS[0]);
    let mut sim = Sim::new(pace, spec);
    sim.run.scripted_rooms(Ok(dungeon.rooms.clone()));
    let n = dungeon.rooms.rooms.len();
    let step = (n / 5).max(1);
    let guard = MobSpec {
        aggro_range: 8.0,
        wander: 0.0,
        ..drudge()
    };
    let ids: Vec<u32> = dungeon
        .rooms
        .rooms
        .iter()
        .step_by(step)
        .skip(1)
        .take(5)
        .map(|r| sim.world.spawn_mob_at(&mut sim.run, &guard, r.centre))
        .collect();
    sim.run.host().set_where_to_hunt(WhereToHunt {
        ..WhereToHunt::default()
    });
    sim.run_for(0.5);
    sim.switch(F::Combat, true);
    sim.switch(F::CombatRoam, true);
    sim.run_until(2700.0, |s| {
        ids.iter()
            .filter(|id| !s.world.mobs.contains_key(id))
            .count()
            >= 4
    });
    let kills = sim.metrics.kills;
    sim.check(
        "four drudges die within 45 minutes",
        kills >= 4,
        format!("{kills} of {}: {}", ids.len(), sim.log_tail(6)),
    );
    sim.finish()
}

fn kills_looted_eor(pace: &Pace) -> Report {
    let (mut spec, dungeon) = in_dungeon("glenden-wood-kills-looted-eor", &DUNGEONS[0]);
    spec.files = loot_files("");
    let mut sim = Sim::new(pace, spec);
    sim.run.scripted_rooms(Ok(dungeon.rooms.clone()));
    let n = dungeon.rooms.rooms.len();
    let step = (n / 5).max(1);
    let guard = MobSpec {
        aggro_range: 8.0,
        wander: 0.0,
        drops: vec![Drop {
            chance: 1.0,
            item: junk("Pyreal Mote", 300),
        }],
        ..drudge()
    };
    let ids: Vec<u32> = dungeon
        .rooms
        .rooms
        .iter()
        .step_by(step)
        .skip(1)
        .take(5)
        .map(|r| sim.world.spawn_mob_at(&mut sim.run, &guard, r.centre))
        .collect();
    sim.run.host().set_where_to_hunt(WhereToHunt {
        ..WhereToHunt::default()
    });
    sim.run_for(0.5);
    sim.switch(F::Loot, true);
    sim.switch(F::Combat, true);
    sim.switch(F::CombatRoam, true);
    sim.run_until(2700.0, |s| {
        s.metrics.kills >= 4 && s.metrics.kept_from_containers >= s.metrics.kills
    });
    let (kills, kept) = (sim.metrics.kills, sim.metrics.kept_from_containers);
    sim.check(
        "four drudges die and each corpse is looted",
        kills >= 4 && kept >= kills,
        format!(
            "{kills} killed, {kept} looted of {}: {}",
            ids.len(),
            sim.log_tail(8)
        ),
    );
    let troubles = sim
        .metrics
        .log
        .iter()
        .filter(|l| l.text.contains("could not be opened") || l.text.contains("had no answer"))
        .count();
    sim.check(
        "no open of a corpse timed out or failed",
        troubles == 0,
        sim.log_tail(8),
    );
    sim.finish()
}

/// What [`furnish`] put in a dungeon.
#[derive(Debug, Default)]
struct Furnished {
    doors: usize,
    shut: usize,
    levers: usize,
    plates: usize,
    hot: usize,
    /// Doors and levers with no floor of the region round them (another part of the dungeon,
    /// or cells the era changed).
    off_floor: usize,
}

/// The dungeon's doors, levers, plates and hot spots where the launch world puts them, each hot
/// spot as wide as its shape.
fn furnish(sim: &mut Sim, dungeon: &Dungeon) -> Furnished {
    let all = fixtures(dungeon.block);
    let doors: std::collections::BTreeSet<u32> = all
        .iter()
        .filter(|f| f.kind == FixtureKind::Door)
        .map(|f| f.guid)
        .collect();
    let mut out = Furnished::default();
    // As retail's doors: open a moment after a use, and shut again five minutes on.
    sim.run.door_timing(1.0, 1.5, Some(300.0));
    for f in &all {
        let in_rooms = dungeon
            .rooms
            .rooms
            .iter()
            .any(|r| r.cells.contains(&f.at.cell));
        if f.kind != FixtureKind::HotSpot
            && (!in_rooms || dungeon.floors.ground(&f.at, 2.0).is_none())
        {
            out.off_floor += 1;
        }
        match f.kind {
            FixtureKind::Door => {
                sim.world
                    .add_door_at(&mut sim.run, f.guid, &f.name, f.at, f.shut);
                out.doors += 1;
                out.shut += usize::from(f.shut);
            }
            FixtureKind::Lever => {
                if let Some(d) = f.opens.filter(|d| doors.contains(d)) {
                    sim.world
                        .add_lever_at(&mut sim.run, f.guid, &f.name, f.at, d);
                    out.levers += 1;
                }
            }
            FixtureKind::Plate => {
                if let Some(d) = f.opens.filter(|d| doors.contains(d)) {
                    sim.world.add_plate(&mut sim.run, f.guid, &f.name, f.at, d);
                    out.plates += 1;
                }
            }
            FixtureKind::HotSpot => {
                let Some(h) = &f.hot else { continue };
                // Mana and stamina drains leave health be.
                if h.damage_type & 0x300 != 0 {
                    continue;
                }
                let radius = dungeon.floors.reach_of(h.setup).unwrap_or(1.0);
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let low = (f64::from(h.damage) * (1.0 - h.variance)).round() as u32;
                sim.world.add_hazard_at(
                    &f.name,
                    f.at,
                    f64::from(radius),
                    (low, h.damage),
                    h.every,
                    Some(h.talk.clone()),
                );
                out.hot += 1;
            }
        }
    }
    out
}

/// The most blows the floor dealt within 3 m of one place.
fn most_blows_in_one_place(sim: &Sim) -> usize {
    let hits: Vec<pyreal_primitives::Position> =
        sim.world.hazard_blows.iter().map(|(_, p)| *p).collect();
    hits.iter()
        .map(|a| {
            hits.iter()
                .filter(|b| pyreal_plugin_host::places::ground_distance(a, b) <= 3.0)
                .count()
        })
        .max()
        .unwrap_or(0)
}

/// A patrol of a furnished dungeon for up to 45 minutes: what it put there, and the rooms seen.
fn furnished_patrol(name: &str, pace: &Pace, d: &Named) -> (Sim, Furnished, f64) {
    let (spec, dungeon) = in_dungeon(name, d);
    let mut sim = Sim::new(pace, spec);
    sim.world.era = d.era.weakness();
    let furnished = furnish(&mut sim, &dungeon);
    sim.run.scripted_rooms(Ok(dungeon.rooms.clone()));
    sim.run.host().set_where_to_hunt(WhereToHunt {
        ..WhereToHunt::default()
    });
    sim.run_for(0.5);
    sim.switch(F::CombatRoam, true);
    let total = sim.metrics.rooms.len();
    let mut trail = Vec::new();
    sim.run_until(2700.0, |s| {
        if let Some(p) = s.run.places().player {
            trail.push((s.now(), p));
        }
        s.metrics.rooms_seen.len() * 4 >= total * 3
    });
    let still = longest_still(&trail);
    (sim, furnished, still)
}

/// How many of the log's lines hold `text`.
fn said(sim: &Sim, text: &str) -> usize {
    sim.metrics
        .log
        .iter()
        .filter(|l| l.text.contains(text))
        .count()
}

/// Three rooms in four seen.
fn check_rooms(sim: &mut Sim) {
    let seen = sim.metrics.rooms_seen.len();
    let total = sim.metrics.rooms.len();
    sim.check(
        "three rooms in four are covered within 45 minutes",
        seen * 4 >= total * 3,
        format!("{seen} of {total}: {}", sim.log_tail(6)),
    );
}

fn magma_tubes_1999(pace: &Pace) -> Report {
    let (mut sim, f, still) = furnished_patrol("magma-tubes-patrol-1999", pace, &DUNGEONS[3]);
    sim.check(
        "the dungeon has its doors, levers and magma, all on the patrol's floors",
        f.doors > 0 && f.levers > 0 && f.hot > 0 && f.off_floor == 0,
        format!("{f:?}"),
    );
    check_rooms(&mut sim);
    sim.check(
        "never stuck in one place 30 s",
        still < 30.0,
        format!("{still:.0} s"),
    );
    let most = most_blows_in_one_place(&sim);
    sim.check(
        "burnt at most twice in one place",
        most <= 2,
        format!("{most} blows, {} in all", sim.world.hazard_blows.len()),
    );
    sim.check("it never dies", sim.metrics.deaths == 0, sim.log_tail(6));
    sim.finish()
}

fn virindi_fort_2005(pace: &Pace) -> Report {
    let (mut sim, f, still) = furnished_patrol("virindi-fort-levers-2005", pace, &DUNGEONS[4]);
    sim.check(
        "the fort has its locked doors and levers, all on the patrol's floors",
        f.shut > 0 && f.levers > 0 && f.off_floor == 0,
        format!("{f:?}"),
    );
    let opened = f.shut - sim.run.places().locked_doors.len();
    let pulls = said(&sim, "pulling the lever by the");
    sim.check(
        "a locked door is opened by pulling its lever",
        opened > 0,
        format!("{opened} opened in {pulls} pulls: {}", sim.log_tail(6)),
    );
    sim.check(
        "never stuck in one place 30 s",
        still < 30.0,
        format!("{still:.0} s"),
    );
    check_rooms(&mut sim);
    sim.finish()
}

fn crater_caves_eor(pace: &Pace) -> Report {
    let (mut sim, f, still) = furnished_patrol("crater-caves-patrol-eor", pace, &DUNGEONS[6]);
    sim.check(
        "the caves have their hot spots",
        f.hot > 0,
        format!("{f:?}"),
    );
    check_rooms(&mut sim);
    sim.check(
        "never stuck in one place 30 s",
        still < 30.0,
        format!("{still:.0} s"),
    );
    sim.check("it never dies", sim.metrics.deaths == 0, sim.log_tail(6));
    sim.finish()
}

/// A place on open land about `north` and `east` metres from `here` that a walk from `here`
/// reaches: out of doors and off the roofs, looked for in rings up to 10 m round.
fn open_land(
    land: &Land,
    here: &pyreal_primitives::Position,
    north: f64,
    east: f64,
) -> Option<pyreal_primitives::Position> {
    (0..=10).find_map(|ring| {
        (0..8).find_map(|k| {
            let a = std::f64::consts::FRAC_PI_4 * f64::from(k);
            let r = f64::from(ring);
            let mut at = *here;
            #[allow(clippy::cast_possible_truncation)]
            {
                at.frame.origin.x += (east + r * pyreal_primitives::num::math::cos(a)) as f32;
                at.frame.origin.y += (north + r * pyreal_primitives::num::math::sin(a)) as f32;
            }
            if !pyreal_physics::landdefs::adjust_to_outside(&mut at.cell, &mut at.frame.origin) {
                return None;
            }
            at.frame.origin.z -= 100.0;
            let at = land.floors.ground(&at, 1.0)?;
            let outside = at.cell.0 & 0xFFFF < 0x0100;
            (outside && crate::plugins::Geometry::route(land, here, &at).is_some()).then_some(at)
        })
    })
}

fn holtburg_hunt_eor(pace: &Pace) -> Report {
    let land = Rc::new(Land::load(&HOLTBURG));
    let mut spec = fighter("holtburg-hunt-eor");
    let here = land.middle().expect("Holtburg's ground");
    spec.start = Some(here);
    spec.geometry = Some(GeometryRef(land.clone() as Rc<dyn crate::plugins::Geometry>));
    let mut sim = Sim::new(pace, spec);
    let guard = MobSpec {
        wander: 0.0,
        ..drudge()
    };
    let ids: Vec<u32> = [(0.0, -30.0), (25.0, 25.0), (-40.0, 10.0), (35.0, -20.0)]
        .iter()
        .filter_map(|(north, east)| {
            let at = open_land(&land, &here, *north, *east)?;
            Some(sim.world.spawn_mob_at(&mut sim.run, &guard, at))
        })
        .collect();
    sim.run.host().set_where_to_hunt(WhereToHunt {
        radius: 60,
        ..WhereToHunt::default()
    });
    sim.run_for(0.5);
    sim.switch(F::Combat, true);
    sim.switch(F::CombatRoam, true);
    let mut trail = Vec::new();
    sim.run_until(600.0, |s| {
        if let Some(p) = s.run.places().player {
            trail.push((s.now(), p));
        }
        ids.iter().all(|id| !s.world.mobs.contains_key(id))
    });
    let kills = sim.metrics.kills;
    sim.check(
        "all four are killed within 10 minutes",
        ids.len() == 4 && kills >= 4,
        format!("{kills} of {}: {}", ids.len(), sim.log_tail(6)),
    );
    let still = longest_still(&trail);
    sim.check(
        "never stuck in one place 30 s",
        still < 30.0,
        format!("{still:.0} s"),
    );
    sim.finish()
}
