//! The nav lane's scenarios: a straight walk that gets itself unstuck, portals kept off, lava
//! walked back out of and round, a round of Glenden Wood's rooms, the outdoor hunt led by
//! monsters, a route's points carried out and a door opened by a key.
//!
//! The Glenden Wood round opens the retail dats, so it runs where the data folders are set.

use std::rc::Rc;

use pyreal_automation::Coverage;
use pyreal_plugin_api::BotFeature;
use pyreal_plugin_host::automation::hunt::WhereToHunt;

use super::kit::{drudge, fighter, nav, UNIT};
use super::retail::{Dungeon, DUNGEONS};
use super::scenario::{Pace, Scenario};
use super::world::MobSpec;
use super::{Report, Room, Sim};
use crate::plugins::{GeometryRef, ScriptedDoor, ScriptedObject};
use pyreal_rules::weenie::item_type;

use BotFeature as F;

/// Where the character stands outdoors.
const HERE: (f64, f64) = (42.10, 33.60);

/// The nav lane's scenarios. The retail round is listed in [`RETAIL`].
pub const ALL: &[Scenario] = &[
    Scenario {
        name: "lava-walked-out-of-and-round",
        about: "A patch of lava lies across the route: hurt on it once, the character walks back out, goes round it, reaches the route's end and never dies.",
        features: &[F::CombatRoute],
        activities: &[],
        rows: &["nav:432", "nav:433"],
        gap: None,
        run: lava_walked_out_of_and_round,
    },
    Scenario {
        name: "lever-pulled-before-the-door",
        about: "A locked door that opens by its lever lies across the route: the lever is pulled before the walk reaches the door, and the route goes through without a failed walk at it.",
        features: &[F::CombatRoute],
        activities: &[],
        rows: &["nav:515", "nav:337"],
        gap: None,
        run: lever_pulled_before_the_door,
    },
    Scenario {
        name: "outdoor-hunt-goes-to-monsters",
        about: "Three drudges stand 30 to 45 m off inside the area: the hunt walks to each and kills all three within 5 minutes.",
        features: &[F::CombatRoam, F::Combat],
        activities: &[],
        rows: &["nav:356", "nav:357"],
        gap: None,
        run: outdoor_hunt_goes_to_monsters,
    },
    Scenario {
        name: "dungeon-rooms-found-under-attack",
        about: "A patrol starts in a dungeon whose rooms take 8 s to find and a tough drudge attacks meanwhile: the fight happens, the search is asked once and finishes, and the patrol then walks to at least 2 more rooms.",
        features: &[F::CombatRoam, F::Combat],
        activities: &[],
        rows: &[],
        gap: None,
        run: dungeon_rooms_found_under_attack,
    },
];

/// The nav lane's scenarios that read the retail data.
pub const RETAIL: &[Scenario] = &[Scenario {
    name: "glenden-wood-patrol-round-eor",
    about: "A round of Glenden Wood (End of Retail) ends back where it began within 45 minutes in fewer walks than a quarter of its rooms, every room it did not stand in the middle of walked through or out of reach.",
    features: &[F::CombatRoam],
    activities: &[],
    rows: &["nav:253", "nav:160", "nav:145", "nav:146"],
    gap: None,
    run: glenden_wood_round,
}];

/// How many of the log's lines hold `text`.
fn said(sim: &Sim, text: &str) -> usize {
    sim.metrics
        .log
        .iter()
        .filter(|l| l.text.contains(text))
        .count()
}

fn lava_walked_out_of_and_round(pace: &Pace) -> Report {
    let end = (HERE.0, HERE.1 + 40.0 * UNIT);
    let mut spec = fighter("lava-walked-out-of-and-round");
    spec.files = vec![("routes/Lava.nav".into(), nav(4, &[HERE, end]))];
    let mut sim = Sim::new(pace, spec);
    sim.world
        .add_hazard("lava", (HERE.0, HERE.1 + 20.0 * UNIT), 4.0, (20, 40));
    sim.run.host().set_where_to_hunt(WhereToHunt {
        route: Some("Lava.nav".into()),
        ..WhereToHunt::default()
    });
    sim.run_for(0.5);
    sim.switch(F::CombatRoute, true);
    let arrived = sim.run_until(120.0, |s| {
        s.run.player_place().is_some_and(|(ns, ew, _)| {
            ((ns - end.0).powi(2) + (ew - end.1).powi(2)).sqrt() / UNIT <= 4.0
        })
    });
    sim.check("it reaches the route's end", arrived, sim.log_tail(6));
    let on = sim.world.on_hazard;
    sim.check(
        "it stands on the lava no more than the moments before it is hurt and walks out",
        on <= 3.0,
        format!("{on:.0} s on the lava"),
    );
    let hurt = said(&sim, "Hurt by the lava");
    sim.check(
        "it is hurt there once, not again on the way round",
        hurt == 1,
        format!("{hurt} times"),
    );
    sim.check("it never dies", sim.metrics.deaths == 0, sim.log_tail(6));
    sim.finish()
}

fn outdoor_hunt_goes_to_monsters(pace: &Pace) -> Report {
    let spec = fighter("outdoor-hunt-goes-to-monsters");
    let mut sim = Sim::new(pace, spec);
    for (north, east) in [(0.0, -30.0), (10.0, 35.0), (45.0, 0.0)] {
        sim.spawn_near(&drudge(), north, east);
    }
    sim.run.host().set_where_to_hunt(WhereToHunt {
        radius: 60,
        ..WhereToHunt::default()
    });
    sim.run_for(0.5);
    sim.switch(F::Combat, true);
    sim.switch(F::CombatRoam, true);
    let all = sim.run_until(300.0, |s| s.metrics.kills >= 3);
    sim.check(
        "all three are killed within 5 minutes",
        all,
        format!("{} kills: {}", sim.metrics.kills, sim.log_tail(6)),
    );
    let walked = said(&sim, "Hunting an area: walking to the") > 0;
    sim.check("the hunt walked to them", walked, sim.log_tail(6));
    sim.finish()
}

fn dungeon_rooms_found_under_attack(pace: &Pace) -> Report {
    use pyreal_primitives::{CellId, Frame, Position, Quat, Vec3};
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
    let mut spec = fighter("dungeon-rooms-found-under-attack");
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
    sim.run.scripted_rooms_take(8.0);
    // A drudge 5 m off, in the start room's cell, that comes at the character at once.
    let mut near = centres[2];
    near.frame.origin.y += 5.0;
    let attacker = MobSpec {
        hp: 400,
        attack: 200.0,
        interval: 1.5,
        aggro_range: 20.0,
        wander: 0.0,
        ..drudge()
    };
    let d = sim.world.spawn_mob_at(&mut sim.run, &attacker, near);
    sim.run_for(0.5);
    sim.switch(F::Combat, true);
    sim.switch(F::CombatRoam, true);
    let found = sim.run_until(60.0, |s| said(s, "Found this dungeon's 5 rooms") > 0);
    sim.check("the rooms are found", found, sim.log_tail(8));
    let hits = sim.metrics.hits_taken;
    sim.check(
        "the drudge attacks during the search",
        hits > 0,
        format!("{hits} hits before the rooms came"),
    );
    let seen = sim.metrics.rooms_seen.clone();
    let more = sim.run_until(180.0, |s| {
        s.metrics.rooms_seen.difference(&seen).count() >= 2 && !s.world.mobs.contains_key(&d)
    });
    let new = sim.metrics.rooms_seen.difference(&seen).count();
    sim.check(
        "the patrol walks to at least 2 more rooms",
        new >= 2,
        format!("{new} more: {}", sim.log_tail(6)),
    );
    sim.check(
        "the fight happens and the drudge dies",
        more || !sim.world.mobs.contains_key(&d),
        sim.log_tail(6),
    );
    let asked = sim
        .run
        .moves()
        .iter()
        .filter(|m| m.as_str() == "travel rooms")
        .count();
    sim.check(
        "the rooms are asked for once",
        asked == 1,
        format!("{asked}"),
    );
    let lost = said(&sim, "were not found");
    sim.check("no search is lost", lost == 0, sim.log_tail(6));
    sim.finish()
}

fn glenden_wood_round(pace: &Pace) -> Report {
    let d = &DUNGEONS[0];
    let dungeon = Rc::new(Dungeon::load(d));
    let mut spec = fighter("glenden-wood-patrol-round-eor");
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
    let mut trail = Vec::new();
    let done = sim.run_until(2700.0, |s| {
        if let Some(p) = s.run.places().player {
            trail.push(p);
        }
        said(s, "rooms and came back in") > 0
    });
    sim.check("a round ends within 45 minutes", done, sim.log_tail(6));
    // Several rooms a walk, with no stop between them.
    let walks = said(&sim, "Hunting an area: walking");
    sim.check(
        "the round takes fewer walks than a quarter of the rooms",
        walks * 4 < sim.metrics.rooms.len(),
        format!("{walks} walks for {} rooms", sim.metrics.rooms.len()),
    );
    // Each room not stood in the middle of: walked through (its cell stood in), or passed over.
    let total = sim.metrics.rooms.len();
    let passed = said(&sim, "could not be reached");
    let unseen: Vec<usize> = (0..total)
        .filter(|i| !sim.metrics.rooms_seen.contains(i))
        .collect();
    let through = unseen
        .iter()
        .filter(|&&i| {
            let cells = &dungeon.rooms.rooms[i].cells;
            trail.iter().any(|p| cells.contains(&p.cell))
        })
        .count();
    sim.check(
        "every room is stood in the middle of, walked through, or said to be out of reach",
        unseen.len() <= through + passed,
        format!(
            "{} of {total} not stood in the middle of: {through} walked through, {passed} out of reach; {:?}",
            unseen.len(),
            unseen.iter().map(|i| i + 1).collect::<Vec<_>>()
        ),
    );
    sim.finish()
}

fn lever_pulled_before_the_door(pace: &Pace) -> Report {
    let door = ScriptedObject {
        id: 0x7A00_0001,
        name: "Iron Door".into(),
        door: Some(ScriptedDoor { locked: true }),
        place: Some((HERE.0, HERE.1 + 0.04)),
        ..ScriptedObject::default()
    };
    let lever = ScriptedObject {
        id: 0x7A00_0002,
        name: "Lever".into(),
        obj_type: item_type::MISC,
        opens: Some(0x7A00_0001),
        place: Some((HERE.0 + 0.01, HERE.1 + 0.03)),
        ..ScriptedObject::default()
    };
    let beyond = (HERE.0, HERE.1 + 0.08);
    let mut spec = fighter("lever-pulled-before-the-door");
    spec.files = vec![(
        "routes/Door.nav".into(),
        nav(4, &[(HERE.0, HERE.1 + 0.01), beyond]),
    )];
    spec.objects.extend([door, lever]);
    let mut sim = Sim::new(pace, spec);
    sim.run.door_timing(1.5, 2.0, Some(30.0));
    sim.run.wall(
        (HERE.0 - 0.2, HERE.1 + 0.04),
        (HERE.0 - 0.004, HERE.1 + 0.04),
    );
    sim.run.wall(
        (HERE.0 + 0.004, HERE.1 + 0.04),
        (HERE.0 + 0.2, HERE.1 + 0.04),
    );
    sim.run.host().set_where_to_hunt(WhereToHunt {
        route: Some("Door.nav".into()),
        ..WhereToHunt::default()
    });
    sim.run_for(0.5);
    sim.switch(F::CombatRoute, true);
    let through = sim.run_until(120.0, |s| {
        s.run.player_place().is_some_and(|(ns, ew, _)| {
            ((ns - beyond.0).powi(2) + (ew - beyond.1).powi(2)).sqrt() / UNIT <= 4.0
        })
    });
    sim.check("it comes through the door", through, sim.log_tail(8));
    sim.check(
        "the lever is pulled before the walk reaches the door",
        said(&sim, "ahead opens by its lever") > 0,
        sim.log_tail(8),
    );
    sim.check(
        "no walk fails at the shut door",
        said(&sim, "did not work") == 0,
        sim.log_tail(8),
    );
    sim.finish()
}
