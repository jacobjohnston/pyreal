//! Auto-Combat's targeting: monsters in sight and on the character's floor, none out of sight
//! as in RynthAi, ranking by distance, health or who is hitting, the target lock, a moment's
//! grace out of view, the hunt fence, and waiting for the kill's corpse.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use pyreal_plugin_api::BotFeature;

use crate::combat::{Arm, CombatSettings, MonsterRule, MonsterRules, Ranking, Style};
use crate::inventory::{Container, Inventory, Source};
use crate::sample_combat::{monster, Fight, HERE};
use crate::{Activity, After, Answer, Budget, Command, Place, Priority, Stance, Step, View, Want};

fn rule(name: &str, priority: i32) -> MonsterRule {
    MonsterRule {
        name: name.into(),
        priority,
        ..MonsterRule::default()
    }
}

fn rules(rs: Vec<MonsterRule>) -> CombatSettings {
    CombatSettings {
        rules: MonsterRules::new(rs),
        ..crate::sample_combat::settings()
    }
}

fn on(f: &mut Fight) {
    f.switch(BotFeature::Combat, true).expect("allowed");
}

fn walks(f: &Fight) -> usize {
    f.commands()
        .iter()
        .filter(|c| matches!(c, Command::Walk { .. }))
        .count()
}

#[test]
fn only_monsters_in_sight_are_fought() {
    let mut hidden = monster(1, "Drudge Skulker", 8.0);
    hidden.in_sight = Some(false);
    let mut seen = monster(2, "Banderling Scout", 12.0);
    seen.in_sight = Some(true);
    let mut f = Fight::new(
        rules(vec![rule("Drudge Skulker", 5)]),
        vec![hidden.clone(), seen],
    );
    f.tough(2, 100_000);
    on(&mut f);
    f.run(20);
    assert!(f.struck().iter().all(|id| *id == 2), "{:?}", f.commands());
    assert_eq!(walks(&f), 0);
    // Nothing in sight: the one behind the wall is left where it is, as RynthAi's scan leaves it.
    let mut g = Fight::new(rules(vec![]), vec![hidden]);
    on(&mut g);
    g.run(20);
    assert!(g.commands().is_empty(), "{:?}", g.commands());
    let row = g
        .status()
        .features
        .into_iter()
        .find(|s| s.feature == BotFeature::Combat)
        .map(|s| s.report)
        .unwrap_or_default();
    assert_eq!(
        row.doing.as_deref(),
        Some("One monster in range is out of sight.")
    );
}

/// A floor (acid) hurts the character at `spot`, then it is back where it stood.
fn acid_at(f: &mut Fight, spot: Place) {
    f.world.obs.position = Some(spot);
    f.world.obs.hazard_hits = vec![crate::hazard::HazardHit {
        amount: 46,
        what: "acid".into(),
    }];
    f.after(0.1);
    f.world.obs.hazard_hits.clear();
    f.world.obs.position = Some(HERE);
}

fn struck_from(f: &Fight, from: usize) -> Vec<u32> {
    f.commands()[from..]
        .iter()
        .filter_map(|c| match c {
            Command::Attack { target, .. } => Some(*target),
            _ => None,
        })
        .collect()
}

#[test]
fn a_monster_standing_in_acid_is_not_fought_in_melee_however_near_unless_set_to() {
    for off_hazards in [true, false] {
        // It stands 2 m off, in the acid, and hits the character; another is clear 12 m off.
        let spot = Place {
            x: HERE.x + 2.0,
            ..HERE
        };
        let mut wet = monster(1, "Olthoi Slayer", 2.0);
        wet.place = Some(spot);
        let mut clear = monster(2, "Olthoi Slasher", 12.0);
        clear.place = Some(Place {
            y: HERE.y + 12.0,
            ..HERE
        });
        let mut f = Fight::new(
            CombatSettings {
                melee_off_hazards: off_hazards,
                ..rules(vec![])
            },
            vec![wet, clear],
        );
        f.tough(1, 100_000);
        f.tough(2, 100_000);
        on(&mut f);
        acid_at(&mut f, spot);
        let from = f.commands().len();
        for tick in 0..30 {
            if tick % 5 == 0 {
                f.hit_by(1);
            }
            f.run(1);
        }
        let struck = struck_from(&f, from);
        if off_hazards {
            assert!(
                !struck.is_empty() && struck.iter().all(|id| *id == 2),
                "{:?}",
                f.commands()
            );
        } else {
            assert!(struck.contains(&1), "{:?}", f.commands());
        }
    }
}

#[test]
fn a_monster_in_a_dungeon_cell_whose_floor_hurts_is_not_walked_to_in_melee() {
    let mut lava = monster(1, "Olthoi Slayer", 6.0);
    lava.place = Some(Place {
        cell: HERE.cell + 1,
        x: HERE.x + 6.0,
        ..HERE
    });
    let mut clear = monster(2, "Olthoi Slasher", 12.0);
    clear.place = Some(Place {
        y: HERE.y + 12.0,
        ..HERE
    });
    let mut f = Fight::new(rules(vec![]), vec![lava, clear]);
    f.tough(1, 100_000);
    f.tough(2, 100_000);
    f.field.hazard_cells.insert(HERE.cell + 1);
    f.set();
    on(&mut f);
    f.run(20);
    let struck = struck_from(&f, 0);
    assert!(
        !struck.is_empty() && struck.iter().all(|id| *id == 2),
        "{:?}",
        f.commands()
    );
    // In the character's own cell only the spots that hurt count: a whole room may be marked for
    // one pool.
    let mut g = Fight::new(rules(vec![]), vec![monster(1, "Olthoi Slayer", 3.0)]);
    g.tough(1, 100_000);
    g.field.hazard_cells.insert(HERE.cell);
    g.set();
    on(&mut g);
    g.run(20);
    assert!(struck_from(&g, 0).contains(&1), "{:?}", g.commands());
}

#[test]
fn escape_hazards_stops_an_attack_under_way_and_goes_at_once() {
    let mut f = Fight::new(rules(vec![]), vec![monster(1, "Olthoi Slayer", 3.0)]);
    f.tough(1, 100_000);
    let (escape, _) = crate::hazard::escape_hazards();
    f.engine.add(Box::new(escape));
    on(&mut f);
    let attacks = |f: &Fight| {
        f.commands()
            .iter()
            .filter(|c| matches!(c, Command::Attack { .. }))
            .count()
    };
    while attacks(&f) == 0 {
        f.run(1);
    }
    // The next attack hangs in the air, and the floor burns.
    f.serving = false;
    while attacks(&f) < 2 {
        f.run(1);
    }
    f.world.obs.hazard_hits = vec![crate::hazard::HazardHit {
        amount: 48,
        what: "acid".into(),
    }];
    f.run(1);
    f.world.obs.hazard_hits.clear();
    f.run(2);
    let log: Vec<String> = f.engine.log().lines().map(|l| l.text.clone()).collect();
    assert!(
        log.iter()
            .any(|l| l.contains("Auto-Combat gave way to Escape Hazards")),
        "{log:#?}"
    );
    assert!(
        !log.iter().any(|l| l.contains("Escape Hazards waits until")),
        "{log:#?}"
    );
}

#[test]
fn a_melee_fight_does_not_walk_onto_a_floor_that_hurt_the_character() {
    // On 2026-12-09 every one of Drakkon's nine burns came from walking or swinging at an olthoi
    // across a pool of acid.
    let past = monster(1, "Olthoi Slayer", 8.0);
    let mut clear = monster(2, "Olthoi Slasher", 12.0);
    clear.place = Some(Place {
        y: HERE.y + 12.0,
        ..HERE
    });
    let mut f = Fight::new(rules(vec![]), vec![past, clear]);
    f.tough(1, 100_000);
    f.tough(2, 100_000);
    on(&mut f);
    acid_at(
        &mut f,
        Place {
            x: HERE.x + 4.0,
            ..HERE
        },
    );
    let from = f.commands().len();
    f.run(20);
    let struck = |f: &Fight, from: usize| -> Vec<u32> {
        f.commands()[from..]
            .iter()
            .filter_map(|c| match c {
                Command::Attack { target, .. } => Some(*target),
                _ => None,
            })
            .collect()
    };
    let after = struck(&f, from);
    assert!(
        !after.is_empty() && after.iter().all(|id| *id == 2),
        "{:?}",
        f.commands()
    );
    // Come out to the character, it is struck where it stands.
    f.field.monsters[0].distance = 2.0;
    f.field.monsters[0].place = Some(Place {
        x: HERE.x + 2.0,
        ..HERE
    });
    f.field.monsters.truncate(1);
    let from = f.commands().len();
    f.run(20);
    assert!(struck(&f, from).contains(&1), "{:?}", f.commands());
}

#[test]
fn a_monster_on_another_floor_is_passed_over() {
    let above = |id: u32, metres: f32| {
        let mut m = monster(id, "Drudge Skulker", metres);
        m.place = Some(Place {
            x: HERE.x + metres,
            z: HERE.z + 6.0,
            ..HERE
        });
        m.distance = (metres * metres + 36.0).sqrt();
        m
    };
    let mut f = Fight::new(
        CombatSettings {
            range: 30.0,
            ..rules(vec![])
        },
        vec![above(1, 3.0), above(2, 20.0)],
    );
    on(&mut f);
    f.run(10);
    assert!(!f.struck().contains(&1), "straight overhead: another floor");
    assert!(f.struck().contains(&2), "up a gentle slope: the same floor");
}

#[test]
fn a_monster_out_of_sight_is_fought_once_it_is_in_sight_with_no_walk_of_the_fights() {
    for caster in [false, true] {
        let mut m = monster(1, "Drudge Skulker", 15.0);
        m.in_sight = Some(false);
        let settings = CombatSettings {
            weapon: caster.then(|| "Ivory Wand".into()),
            ..rules(vec![])
        };
        let mut f = Fight::new(settings, vec![m]);
        for w in &mut f.field.weapons {
            w.held = if caster {
                w.id == crate::sample_combat::WAND
            } else {
                w.id == crate::sample_combat::SWORD
            };
        }
        f.character.stance = if caster { Stance::Magic } else { Stance::Melee };
        f.serving = false;
        on(&mut f);
        f.run(10);
        assert!(f.commands().is_empty(), "{:?}", f.commands());
        // Round the corner by another's walk: the cast or the swing goes from where it stands.
        f.field.monsters[0].in_sight = Some(true);
        f.run(10);
        let after = f.commands().last().cloned();
        if caster {
            assert!(matches!(after, Some(Command::Cast { .. })), "{after:?}");
        } else {
            assert!(matches!(after, Some(Command::Attack { .. })), "{after:?}");
        }
        assert_eq!(walks(&f), 0, "{:?}", f.commands());
        assert!(!f
            .engine
            .log()
            .lines()
            .any(|l| l.text.contains("left alone")));
    }
}

/// Private issue 8 began with a melee walk round to a monster out of sight. No such walk is
/// made: the one beside the character is fought and the far one is left behind its wall.
#[test]
fn a_monster_beside_the_character_is_fought_and_one_out_of_sight_is_not_walked_to() {
    let mut far = monster(1, "Obsidian Gigas", 15.0);
    far.in_sight = Some(false);
    let mut f = Fight::new(rules(vec![]), vec![far]);
    f.character.stance = Stance::Melee;
    f.serving = false;
    f.tough(1, 100_000);
    f.tough(2, 100_000);
    on(&mut f);
    f.run(30);
    assert_eq!(walks(&f), 0, "{:?}", f.commands());
    let mut near = monster(2, "Obsidian Hurler", 1.8);
    near.in_sight = Some(true);
    f.field.monsters.push(near);
    f.run(6);
    assert_eq!(f.struck().last(), Some(&2), "{:?}", f.commands());
    assert!(f.struck().iter().all(|id| *id == 2), "{:?}", f.commands());
    assert_eq!(walks(&f), 0, "{:?}", f.commands());
}

/// An olthoi hitting the character from behind a pillar 2 m off, with a wall the field says
/// stands between: as in RynthAi it is no target until it is in sight, for a caster or a melee
/// character. No spell bursts on the pillar and no walk goes round it.
#[test]
fn a_monster_hitting_from_out_of_sight_is_fought_once_it_is_in_sight() {
    for caster in [false, true] {
        let mut m = monster(1, "Olthoi Swarm Worker", 2.0);
        m.in_sight = Some(false);
        let settings = CombatSettings {
            weapon: caster.then(|| "Ivory Wand".into()),
            ..rules(vec![])
        };
        let mut f = Fight::new(settings, vec![m]);
        for w in &mut f.field.weapons {
            w.held = if caster {
                w.id == crate::sample_combat::WAND
            } else {
                w.id == crate::sample_combat::SWORD
            };
        }
        f.character.stance = if caster { Stance::Magic } else { Stance::Melee };
        f.serving = false;
        f.tough(1, 100_000);
        f.hit_by(1);
        on(&mut f);
        f.run(10);
        assert!(f.commands().is_empty(), "{:?}", f.commands());
        // Round the pillar: the cast or the swing goes.
        f.field.monsters[0].in_sight = Some(true);
        f.hit_by(1);
        f.run(10);
        let after = f.commands().last().cloned();
        if caster {
            assert!(matches!(after, Some(Command::Cast { .. })), "{after:?}");
        } else {
            assert_eq!(f.struck().first(), Some(&1), "{:?}", f.commands());
        }
        assert_eq!(walks(&f), 0, "{:?}", f.commands());
    }
}

#[test]
fn monsters_rank_by_distance_by_health_left_or_by_who_is_hitting() {
    let two = || {
        vec![
            monster(1, "Drudge Skulker", 3.0),
            monster(2, "Drudge Skulker", 8.0),
        ]
    };
    // With the target lock off, so a clearly better one is switched to.
    let fight = |ranking: Ranking| {
        let mut f = Fight::new(
            CombatSettings {
                ranking,
                target_lock: false,
                ..rules(vec![])
            },
            two(),
        );
        f.tough(1, 100_000);
        f.tough(2, 100_000);
        f.blow = 1;
        f
    };
    let mut near = fight(Ranking::Nearest);
    on(&mut near);
    near.run(5);
    assert_eq!(near.struck().first(), Some(&1));
    // The farther one is badly hurt: the weakest first.
    let mut weak = fight(Ranking::Weakest);
    weak.tough(2, 100_000);
    weak.strike(2, 70_000, pyreal_plugin_api::combat::DamageType::Slash);
    on(&mut weak);
    weak.run(5);
    assert_eq!(weak.struck().first(), Some(&2), "{:?}", weak.commands());
    // The farther one starts hitting: the fight turns to it.
    let mut hit = fight(Ranking::Attacker);
    on(&mut hit);
    hit.run(10);
    assert_eq!(hit.struck().last(), Some(&1));
    hit.hit_by(2);
    hit.run(20);
    assert_eq!(hit.struck().last(), Some(&2), "{:?}", hit.commands());
    // Ranking by distance, the one fought stays for one a metre nearer, and gives way to one
    // 1.5 metres nearer.
    near.field.monsters.push(monster(3, "Drudge Skulker", 2.0));
    near.tough(3, 100_000);
    near.run(10);
    assert_eq!(near.handle.target(), Some(1));
    near.field.monsters.push(monster(4, "Drudge Skulker", 1.0));
    near.tough(4, 100_000);
    near.run(10);
    assert_eq!(near.handle.target(), Some(4), "{:?}", near.commands());
    // The farthest first.
    let mut far = fight(Ranking::Farthest);
    on(&mut far);
    far.run(5);
    assert_eq!(far.handle.target(), Some(2));
    // The one the character turns least to face first: it faces north, and the farther one
    // stands there.
    let mut turn = fight(Ranking::LeastTurning);
    turn.world.obs.heading = Some(0.0);
    turn.field.monsters[1].place = Some(Place {
        y: HERE.y + 8.0,
        ..HERE
    });
    on(&mut turn);
    turn.run(5);
    assert_eq!(turn.handle.target(), Some(2), "{:?}", turn.commands());
}

#[test]
fn the_target_lock_keeps_the_monster_over_a_higher_priority_unless_one_is_on_you() {
    let mut f = Fight::new(
        CombatSettings {
            target_lock: true,
            ..rules(vec![rule("Mattekar", 5)])
        },
        vec![monster(1, "Drudge Skulker", 3.0)],
    );
    f.tough(1, 100_000);
    f.blow = 1;
    on(&mut f);
    f.run(5);
    f.field.monsters.push(monster(2, "Mattekar", 9.0));
    f.tough(2, 100_000);
    f.run(20);
    assert!(f.struck().iter().all(|id| *id == 1), "{:?}", f.struck());
    // The locked one draws off past 6.5 metres while another of the top priority stands on the
    // character: ranking the nearest first, that one takes its place, hitting or not.
    f.field.monsters[0].distance = 8.0;
    f.field.monsters.push(monster(3, "Mattekar", 4.0));
    f.tough(3, 100_000);
    f.run(20);
    assert_eq!(f.struck().last(), Some(&3), "{:?}", f.struck());
    // Ranking the weakest first, the lock holds.
    let mut w = Fight::new(
        CombatSettings {
            target_lock: true,
            ranking: Ranking::Weakest,
            ..rules(vec![])
        },
        vec![monster(1, "Drudge Skulker", 3.0)],
    );
    w.tough(1, 100_000);
    on(&mut w);
    w.run(5);
    w.field.monsters[0].distance = 8.0;
    w.field.monsters.push(monster(3, "Drudge Skulker", 4.0));
    w.tough(3, 100_000);
    w.run(20);
    assert_eq!(w.handle.target(), Some(1));
    // Off, the higher priority takes over.
    let mut g = Fight::new(
        CombatSettings {
            target_lock: false,
            ..rules(vec![rule("Mattekar", 5)])
        },
        vec![monster(1, "Drudge Skulker", 3.0)],
    );
    g.tough(1, 100_000);
    on(&mut g);
    g.run(5);
    g.field.monsters.push(monster(2, "Mattekar", 9.0));
    g.run(20);
    assert_eq!(g.struck().last(), Some(&2));
}

#[test]
fn the_target_is_kept_a_moment_out_of_view_and_a_little_past_range() {
    let mut f = Fight::new(
        rules(vec![]),
        vec![
            monster(1, "Drudge Skulker", 3.0),
            monster(2, "Drudge Skulker", 9.0),
        ],
    );
    f.tough(1, 100_000);
    f.tough(2, 100_000);
    f.blow = 1;
    on(&mut f);
    f.run(10);
    // Out of the field for a second: nothing else is taken up meanwhile.
    let gone = f.field.monsters.remove(0);
    f.run(10);
    assert!(!f.struck().contains(&2), "{:?}", f.struck());
    f.field.monsters.insert(0, gone);
    f.run(10);
    assert_eq!(f.struck().last(), Some(&1));
    // Out of sight a moment: kept.
    f.field.monsters[0].in_sight = Some(false);
    f.field.monsters[1].in_sight = Some(true);
    f.run(10);
    assert!(!f.struck().contains(&2));
    // Longer, and another is in sight: that one.
    f.run(20);
    assert_eq!(f.struck().last(), Some(&2), "{:?}", f.commands());
    // Past the range by less than 3 metres: kept.
    let mut g = Fight::new(rules(vec![]), vec![monster(1, "Drudge Skulker", 3.0)]);
    g.tough(1, 100_000);
    on(&mut g);
    g.run(5);
    g.field.monsters[0].distance = 22.0;
    g.field.monsters.push(monster(2, "Drudge Skulker", 15.0));
    g.run(10);
    assert!(g.struck().iter().all(|id| *id == 1));
    g.field.monsters[0].distance = 24.0;
    g.run(20);
    assert_eq!(g.struck().last(), Some(&2));
}

#[test]
fn the_one_fought_is_kept_out_to_the_disengage_range() {
    // Whom the fight is on after the first monster draws off to `drawn` metres alone, and then
    // once another comes inside the range.
    let after = |disengage: f32, drawn: f32| {
        let mut f = Fight::new(
            CombatSettings {
                disengage,
                ..rules(vec![])
            },
            vec![monster(1, "Drudge Skulker", 3.0)],
        );
        f.tough(1, 100_000);
        f.blow = 1;
        on(&mut f);
        f.run(5);
        f.field.monsters[0].distance = drawn;
        f.run(20);
        let alone = f.handle.target();
        f.field.monsters.push(monster(2, "Drudge Skulker", 15.0));
        f.tough(2, 100_000);
        f.run(20);
        (alone, f.handle.target())
    };
    // Alone it is kept out to the disengage range; past the fight's range it gives way to one
    // inside it, as RynthAi's.
    assert_eq!(after(40.0, 35.0), (Some(1), Some(2)));
    assert_eq!(after(40.0, 45.0).0, None);
    assert_eq!(after(21.0, 22.0).0, None, "kept only a metre past 20");
    // Not past the range: 3 metres past it, as with none set.
    assert_eq!(after(10.0, 22.0).0, Some(1));
    assert_eq!(after(0.0, 24.0).0, None);
    // Inside the range it stays.
    assert_eq!(after(40.0, 18.0), (Some(1), Some(1)));
}

#[test]
fn the_hunt_fence_keeps_new_monsters_inside_and_the_one_fought_a_little_past_it() {
    let at = |id: u32, x: f32| {
        let mut m = monster(id, "Drudge Skulker", x);
        m.place = Some(Place {
            x: HERE.x + x,
            ..HERE
        });
        m
    };
    let mut f = Fight::new(
        CombatSettings {
            range: 30.0,
            ..rules(vec![])
        },
        vec![at(1, 4.0), at(2, 18.0)],
    );
    f.handle.set_bounds(Some((HERE, 10.0)));
    f.tough(1, 100_000);
    f.blow = 1;
    on(&mut f);
    f.run(10);
    assert!(f.struck().iter().all(|id| *id == 1));
    // It steps out past the edge's margin: still fought within twice it.
    f.field.monsters[0].place = Some(Place {
        x: HERE.x + 18.0,
        ..HERE
    });
    f.field.monsters[0].distance = 18.0;
    f.run(10);
    assert_eq!(f.struck().last(), Some(&1));
    assert!(!f.struck().contains(&2), "a new one out there is not");
}

#[test]
fn camps_fight_radius_leaves_far_monsters_and_never_the_one_fought_or_selected() {
    let at = |id: u32, x: f32| {
        let mut m = monster(id, "Drudge Skulker", x);
        m.place = Some(Place {
            x: HERE.x + x,
            ..HERE
        });
        m
    };
    let settings = || CombatSettings {
        range: 40.0,
        ..rules(vec![])
    };
    let mut f = Fight::new(settings(), vec![at(1, 4.0), at(2, 18.0)]);
    f.handle.set_leash(Some((HERE, 10.0)));
    f.tough(1, 100_000);
    f.blow = 1;
    on(&mut f);
    f.run(10);
    assert!(!f.struck().is_empty() && f.struck().iter().all(|id| *id == 1));
    // The one being fought is kept however far it goes.
    f.field.monsters[0].place = Some(Place {
        x: HERE.x + 30.0,
        ..HERE
    });
    f.field.monsters[0].distance = 30.0;
    f.run(10);
    assert_eq!(f.struck().last(), Some(&1));
    assert!(!f.struck().contains(&2));

    // Alone out there, it is fought only once the leash is off, or when it is selected.
    let mut g = Fight::new(settings(), vec![at(2, 18.0)]);
    g.handle.set_leash(Some((HERE, 10.0)));
    g.tough(2, 100_000);
    on(&mut g);
    g.run(10);
    assert!(g.struck().is_empty());
    g.handle.set_leash(None);
    g.run(10);
    assert!(g.struck().contains(&2));
    let mut h = Fight::new(
        CombatSettings {
            selected_first: true,
            ..settings()
        },
        vec![at(2, 18.0)],
    );
    h.handle.set_leash(Some((HERE, 10.0)));
    h.field.selected = Some(2);
    h.tough(2, 100_000);
    on(&mut h);
    h.run(10);
    assert!(h.struck().contains(&2));
}

/// The corpse of the Drudge Skulker killed, 3 metres off and shut.
fn kills_corpse() -> Arc<Inventory> {
    Arc::new(Inventory {
        containers: vec![Container {
            id: 0x7000_0001,
            name: "Corpse of Drudge Skulker".into(),
            source: Source::Own,
            distance: 3.0,
            open: false,
            items: Vec::new(),
            described: false,
            killer: None,
            rare: false,
            locked: false,
            locked_now: false,
            place: None,
            use_radius: None,
            resist: None,
            pick_percent: None,
        }],
        ..Inventory::default()
    })
}

#[test]
fn the_fight_waits_for_its_kills_corpse_before_moving_on() {
    let mut f = Fight::new(rules(vec![]), vec![monster(1, "Drudge Skulker", 3.0)]);
    f.world.obs.inventory = Some(Arc::new(Inventory::default()));
    on(&mut f);
    looting(&mut f);
    f.run(20);
    assert!(f.hp(1) <= 0);
    f.bury();
    f.run(10);
    assert_eq!(
        f.engine.current(),
        Some("auto-combat"),
        "waiting for the corpse"
    );
    // The corpse appears and nothing loots it: the fight waits out the looter's quiet after the
    // kill and a second more, then lets go.
    f.world.obs.inventory = Some(kills_corpse());
    f.run(20);
    assert_eq!(
        f.engine.current(),
        Some("auto-combat"),
        "Auto-Loot may take it"
    );
    f.run(30);
    assert_ne!(f.engine.current(), Some("auto-combat"));
    // With no corpse it lets go after the death not learned yet, 2.5 seconds, and 1 more.
    let mut g = Fight::new(rules(vec![]), vec![monster(1, "Drudge Skulker", 3.0)]);
    on(&mut g);
    looting(&mut g);
    g.run(20);
    g.bury();
    g.run(10);
    assert_eq!(g.engine.current(), Some("auto-combat"));
    g.run(30);
    assert_ne!(g.engine.current(), Some("auto-combat"));
}

/// An activity of `priority` and `feature` that wants what `want` holds and does nothing.
struct Stand {
    id: &'static str,
    priority: Priority,
    feature: BotFeature,
    want: Rc<RefCell<Option<Want>>>,
}

impl Activity<Command> for Stand {
    fn id(&self) -> &str {
        self.id
    }
    fn name(&self) -> &str {
        self.id
    }
    fn priority(&self) -> Priority {
        self.priority
    }
    fn feature(&self) -> Option<BotFeature> {
        Some(self.feature)
    }
    fn want(&mut self, _: &View<'_>) -> Option<Want> {
        self.want.borrow().clone()
    }
    fn next(&mut self, _: &View<'_>, _: &mut Budget<'_>) -> Step<Command> {
        Step::Working
    }
    fn answered(&mut self, _: &Answer, _: &View<'_>) -> After {
        After::More
    }
}

fn stand(
    f: &mut Fight,
    id: &'static str,
    priority: Priority,
    feature: BotFeature,
    want: Option<Want>,
) -> Rc<RefCell<Option<Want>>> {
    let want = Rc::new(RefCell::new(want));
    f.engine.add(Box::new(Stand {
        id,
        priority,
        feature,
        want: Rc::clone(&want),
    }));
    f.switch(feature, true).expect("allowed");
    want
}

// RynthAiPlugin.DeathWait.cs DeathWaitHolds: the corpse come, the wait holds until the looter
// takes it, so the route doesn't walk off while Auto-Loot sits out its quiet after a blow.
#[test]
fn a_route_waits_until_auto_loot_takes_the_kills_corpse_that_came() {
    let mut f = Fight::new(rules(vec![]), vec![monster(1, "Drudge Skulker", 3.0)]);
    f.world.obs.inventory = Some(Arc::new(Inventory::default()));
    on(&mut f);
    let loot = stand(&mut f, "loot", Priority::Loot, BotFeature::Loot, None);
    stand(
        &mut f,
        "route",
        Priority::Travel,
        BotFeature::CombatRoute,
        Some(Want::because("Walking to point 2 of 9.")),
    );
    f.run(20);
    assert!(f.hp(1) <= 0);
    f.bury();
    f.run(10);
    f.world.obs.inventory = Some(kills_corpse());
    f.run(25);
    assert_eq!(f.engine.current(), Some("auto-combat"), "not the route");
    *loot.borrow_mut() = Some(Want::looting("The Corpse of Drudge Skulker is near."));
    f.run(3);
    assert_eq!(f.engine.current(), Some("loot"));
    assert!(!f
        .engine
        .log()
        .lines()
        .any(|l| l.text.starts_with("Chose route")));
}

/// Auto-Loot counted as running for the death wait: it has no activity in the fight's sample.
fn looting(f: &mut Fight) {
    f.switch(BotFeature::Loot, true).expect("allowed");
}

// RynthAiPlugin.DeathWait.cs: with Auto-Loot off there is no death wait, and after two kills in a
// row of one monster with no corpse, its kills start none.
#[test]
fn no_death_wait_with_looting_off_or_after_two_kills_that_left_no_corpse() {
    let kill = |f: &mut Fight, id: u32| {
        f.run(20);
        assert!(f.hp(id) <= 0);
        f.bury();
        f.run(2);
    };
    let mut f = Fight::new(rules(vec![]), vec![monster(1, "Drudge Skulker", 3.0)]);
    on(&mut f);
    kill(&mut f, 1);
    assert_ne!(f.engine.current(), Some("auto-combat"), "looting is off");
    let mut g = Fight::new(rules(vec![]), vec![monster(1, "Drudge Skulker", 3.0)]);
    on(&mut g);
    looting(&mut g);
    for id in 1..=3 {
        if id > 1 {
            g.field.monsters = vec![monster(id, "Drudge Skulker", 3.0)];
            g.tough(id, 100);
            g.set();
        }
        kill(&mut g, id);
        let n = id - 1;
        let waits = g.engine.current() == Some("auto-combat");
        assert_eq!(waits, n < 2, "kill {n}");
        g.run(40);
    }
}

// RynthAiPlugin.DeathWait.cs NoteCorpseCreated: a corpse that comes after the wait for it says
// this monster leaves corpses after all, and how long its death takes.
#[test]
fn corpses_that_come_late_are_waited_for_again_and_longer() {
    let mut f = Fight::new(rules(vec![]), vec![monster(1, "Drudge Skulker", 3.0)]);
    f.world.obs.inventory = Some(Arc::new(Inventory::default()));
    on(&mut f);
    looting(&mut f);
    for id in 1..=3 {
        if id > 1 {
            f.field.monsters = vec![monster(id, "Drudge Skulker", 3.0)];
            f.tough(id, 100);
            f.set();
        }
        f.run(20);
        assert!(f.hp(id) <= 0);
        f.bury();
        f.run(2);
        assert_eq!(f.engine.current(), Some("auto-combat"), "kill {id} waits");
        f.run(if id == 3 { 100 } else { 45 });
        assert_ne!(f.engine.current(), Some("auto-combat"), "kill {id} gave up");
        if id == 2 {
            f.world.obs.inventory = Some(kills_corpse());
            f.run(2);
        }
    }
    let waits: Vec<String> = f
        .engine
        .log()
        .lines()
        .filter(|l| l.text.contains("Waiting up to"))
        .map(|l| l.text.clone())
        .collect();
    assert!(waits[2].contains("its death is learned"), "{waits:?}");
}

#[test]
fn melee_leaves_a_monster_seen_through_a_window_until_it_is_at_the_doorway() {
    let begins = |metres: f32, mine: u32, its: u32, bow: bool| {
        let mut m = monster(1, "Drudge Skulker", metres);
        m.place = Some(Place { cell: its, ..HERE });
        let mut f = Fight::new(rules(vec![]), vec![m]);
        f.world.obs.position = Some(Place { cell: mine, ..HERE });
        if bow {
            for w in &mut f.field.weapons {
                w.held = w.arm == Arm::Missile;
            }
            f.character.stance = Stance::Missile;
            f.set();
        }
        on(&mut f);
        f.run(20);
        !f.struck().is_empty()
    };
    let (out, room, next) = (
        HERE.cell,
        HERE.cell & 0xFFFF_0000 | 0x0101,
        HERE.cell & 0xFFFF_0000 | 0x0102,
    );
    assert!(!begins(8.0, out, room, false), "in at a window");
    assert!(!begins(8.0, room, out, false), "out of a window");
    assert!(begins(3.0, out, room, false), "at the doorway");
    assert!(begins(8.0, room, next, false), "both inside");
    assert!(begins(8.0, out, room, true), "a bow shoots through");
}

#[test]
fn a_long_run_in_by_the_server_is_no_stall_and_no_reason_to_leave() {
    // Attacked from 20 metres: the server runs the character in, and the swing is answered only
    // when it gets there, nearly 5 seconds on; its blow is heard a moment after.
    let mut f = Fight::new(rules(vec![]), vec![monster(1, "Drudge Skulker", 20.0)]);
    f.tough(1, 100_000);
    f.ghosts = vec![1];
    on(&mut f);
    f.run(2);
    f.serving = false;
    for _ in 0..47 {
        f.world.obs.position.as_mut().expect("placed").x += 0.4;
        f.after(0.1);
    }
    f.serving = true;
    f.run(8);
    f.ghosts.clear();
    f.run(40);
    assert!(
        !f.commands().contains(&Command::CancelAttack),
        "{:?}",
        f.commands()
    );
    assert!(!f
        .engine
        .log()
        .lines()
        .any(|l| l.text.contains("left alone")));
    assert!(f.hp(1) < 100_000);
}

#[test]
fn indoors_a_monster_a_floor_above_in_another_cell_is_passed_over_by_melee_however_far_across() {
    // A dungeon's cells: 4 metres up and 12 across in the next cell is a floor above, not a slope.
    let indoor = Place {
        cell: 0xA9B4_0105,
        ..HERE
    };
    let at = |id: u32, cell: u32, metres: f32, rise: f32| {
        let mut m = monster(id, "Drudge Skulker", metres);
        m.place = Some(Place {
            cell,
            x: indoor.x + metres,
            z: indoor.z + rise,
            ..indoor
        });
        m.distance = (metres * metres + rise * rise).sqrt();
        m
    };
    let three = || {
        vec![
            at(1, 0xA9B4_0106, 12.0, 4.0),
            at(2, 0xA9B4_0105, 15.0, 1.0),
            // Up a ramp in the character's own cell.
            at(3, 0xA9B4_0105, 13.0, 4.0),
        ]
    };
    let mut f = Fight::new(rules(vec![]), three());
    f.world.obs.position = Some(indoor);
    on(&mut f);
    f.run(30);
    assert!(!f.struck().contains(&1), "{:?}", f.struck());
    assert!(f.struck().contains(&2) && f.struck().contains(&3));
    // A bolt reaches the floor above: a caster fights it.
    let mut g = Fight::new(
        CombatSettings {
            weapon: Some("Ivory Wand".into()),
            ..rules(vec![])
        },
        three(),
    );
    g.world.obs.position = Some(indoor);
    for w in &mut g.field.weapons {
        w.held = w.id == crate::sample_combat::WAND;
    }
    g.character.stance = Stance::Magic;
    g.character.mana = (100_000, 100_000);
    on(&mut g);
    g.run(10);
    assert_eq!(g.struck().first(), Some(&1), "{:?}", g.commands());
}

#[test]
fn a_caster_walks_to_no_monster_out_of_sight_on_its_own_floor_or_a_floor_above() {
    let indoor = Place {
        cell: 0xA9B4_0105,
        ..HERE
    };
    let hidden = |id: u32, cell: u32, metres: f32, rise: f32| {
        let mut m = monster(id, "Drudge Skulker", metres);
        m.place = Some(Place {
            cell,
            x: indoor.x + metres,
            z: indoor.z + rise,
            ..indoor
        });
        m.distance = (metres * metres + rise * rise).sqrt();
        m.in_sight = Some(false);
        m
    };
    let above = hidden(1, 0xA9B4_0106, 5.0, 6.0);
    let level = hidden(2, 0xA9B4_0105, 15.0, 0.0);
    let mut f = Fight::new(
        CombatSettings {
            weapon: Some("Ivory Wand".into()),
            ..rules(vec![])
        },
        vec![above, level],
    );
    f.world.obs.position = Some(indoor);
    for w in &mut f.field.weapons {
        w.held = w.id == crate::sample_combat::WAND;
    }
    f.character.stance = Stance::Magic;
    f.character.mana = (100_000, 100_000);
    f.serving = false;
    on(&mut f);
    f.run(10);
    // Both are left to the hunt, as RynthAi leaves them.
    assert!(f.commands().is_empty(), "{:?}", f.commands());
}

fn logged(f: &Fight, text: &str) -> bool {
    f.engine.log().lines().any(|l| l.text.contains(text))
}

fn log_count(f: &Fight, text: &str) -> usize {
    f.engine
        .log()
        .lines()
        .filter(|l| l.text.contains(text))
        .count()
}

#[test]
fn a_monster_left_alone_or_out_of_reach_that_hits_the_character_close_by_is_fought() {
    for why in ["refused (0x0036)", "failed (0x0550)"] {
        let mut f = Fight::new(rules(vec![]), vec![monster(1, "Drudge Skulker", 3.0)]);
        f.tough(1, 100_000);
        f.blow = 1;
        for _ in 0..3 {
            f.refuse.push_back(why.into());
        }
        on(&mut f);
        f.run(30);
        let before = f.struck().len();
        assert!(
            logged(&f, "is left alone") || logged(&f, "to come within attack range"),
            "{why}: passed over first"
        );
        f.run(20);
        assert_eq!(f.struck().len(), before, "{why}: and not fought meanwhile");
        f.hit_by(1);
        f.run(10);
        assert!(f.struck().len() > before, "{why}: {:?}", f.commands());
        assert!(
            logged(
                &f,
                "Drudge Skulker is hitting you from 3 meters away, so it is fought."
            ),
            "{why}"
        );
    }
}

#[test]
fn a_monster_whose_rule_only_debuffs_it_stays_left_while_it_hits_and_holds_no_other_up() {
    let only_debuffed = MonsterRule {
        name: "Drudge Skulker".into(),
        attack: false,
        ..MonsterRule::default()
    };
    let mut f = Fight::new(
        rules(vec![only_debuffed]),
        vec![monster(1, "Drudge Skulker", 2.0)],
    );
    on(&mut f);
    f.run(5);
    for _ in 0..10 {
        f.hit_by(1);
        f.run(10);
    }
    assert_eq!(f.struck().len(), 0, "{:?}", f.commands());
    assert!(log_count(&f, "Debuffed") <= 1, "it is taken up once");
    assert!(!logged(&f, "is hitting you from"));
    f.field.monsters.push(monster(2, "Mosswart", 8.0));
    f.hit_by(1);
    f.run(20);
    assert!(f.struck().contains(&2), "{:?}", f.commands());
}

#[test]
fn a_monster_nothing_can_be_cast_at_is_looked_at_again_only_now_and_then_while_it_hits() {
    let by_magic = MonsterRule {
        name: "Drudge Skulker".into(),
        style: Style::War,
        ..MonsterRule::default()
    };
    let mut f = Fight::new(
        rules(vec![by_magic]),
        vec![monster(1, "Drudge Skulker", 2.0)],
    );
    f.field.weapons.retain(|w| w.arm == Arm::Caster);
    f.field.spells.clear();
    on(&mut f);
    for _ in 0..20 {
        f.hit_by(1);
        f.run(10);
    }
    let looks = log_count(&f, "Chose Auto-Combat");
    assert!(
        (1..=5).contains(&looks),
        "{looks} looks in 20 seconds: {:?}",
        f.engine.log().lines().map(|l| &l.text).collect::<Vec<_>>()
    );
}

/// Monster `id` is dealt `amount` by the character, its health unchanged.
fn dealt(f: &mut Fight, id: u32, amount: u32) {
    f.event(pyreal_plugin_api::combat::CombatEvent::Damage {
        side: pyreal_plugin_api::combat::Side::Dealt,
        other: Some(id),
        name: "Drudge Skulker".into(),
        amount,
        damage_type: pyreal_plugin_api::combat::DamageType::Slash,
        critical: false,
        share: None,
        location: None,
        spell: None,
    });
}

#[test]
fn a_monster_nothing_hurts_is_left_and_stays_left_while_it_hits() {
    let mut f = Fight::new(rules(vec![]), vec![monster(1, "Dual Fragment", 3.0)]);
    f.tough(1, 1000);
    f.immune = vec![1];
    on(&mut f);
    f.run(200);
    assert!(
        logged(
            &f,
            "Dual Fragment is left alone for 30 seconds: 5 attacks in a row hit it for no damage."
        ),
        "{:?}",
        f.commands()
    );
    let before = f.struck().len();
    assert!((5..10).contains(&before), "{:?}", f.commands());
    // It hits the character: it stays left.
    for _ in 0..10 {
        f.hit_by(1);
        f.run(10);
    }
    assert_eq!(f.struck().len(), before, "{:?}", f.commands());
    assert!(!logged(&f, "is hitting you from"));
    // Blacklist Timeout over, it is tried again.
    f.run(200);
    assert!(f.struck().len() > before, "{:?}", f.commands());
}

#[test]
fn a_monster_left_for_unchanged_health_stays_left_while_it_hits_unless_it_was_hurt() {
    // Every blow evaded: no damage done in the minute, so it stays left while it hits.
    let mut f = Fight::new(rules(vec![]), vec![monster(1, "Drudge Skulker", 3.0)]);
    f.evaders = vec![1];
    on(&mut f);
    f.run(700);
    assert!(logged(&f, "its health has not changed in 60 seconds"));
    let before = f.struck().len();
    for _ in 0..10 {
        f.hit_by(1);
        f.run(10);
    }
    assert_eq!(f.struck().len(), before, "{:?}", f.commands());
    // Hit for damage that its health never shows: left, and fought again while it hits.
    let mut g = Fight::new(rules(vec![]), vec![monster(1, "Drudge Skulker", 3.0)]);
    g.ghosts = vec![1];
    on(&mut g);
    for _ in 0..70 {
        dealt(&mut g, 1, 10);
        g.run(10);
    }
    assert!(logged(&g, "its health has not changed in 60 seconds"));
    let before = g.struck().len();
    for _ in 0..5 {
        g.hit_by(1);
        g.run(10);
    }
    assert!(g.struck().len() > before, "{:?}", g.commands());
    assert!(logged(
        &g,
        "Drudge Skulker is hitting you from 3 meters away, so it is fought."
    ));
}

#[test]
fn a_pause_in_the_fight_holds_the_unchanged_health_clock_rather_than_restarting_it() {
    let mut f = Fight::new(rules(vec![]), vec![monster(1, "Drudge Skulker", 3.0)]);
    f.evaders = vec![1];
    on(&mut f);
    f.run(400);
    // Six seconds with no step at it: another activity's turn.
    f.after(6.0);
    f.run(250);
    assert!(
        logged(&f, "its health has not changed in 60 seconds"),
        "65 seconds of fighting"
    );
}

#[test]
fn one_hitting_the_character_close_by_is_fought_on_another_floor_and_outside_the_area() {
    let indoor = Place {
        cell: 0xA9B4_0105,
        ..HERE
    };
    let mut m = monster(1, "Drudge Skulker", 3.0);
    m.place = Some(Place {
        cell: 0xA9B4_0106,
        x: indoor.x + 2.0,
        z: indoor.z + 3.0,
        ..indoor
    });
    m.in_sight = Some(true);
    let mut f = Fight::new(rules(vec![]), vec![m]);
    f.world.obs.position = Some(indoor);
    f.handle.set_bounds(Some((
        Place {
            x: indoor.x - 50.0,
            ..indoor
        },
        10.0,
    )));
    f.tough(1, 100_000);
    f.blow = 1;
    on(&mut f);
    f.run(10);
    assert!(f.struck().is_empty(), "passed over: {:?}", f.struck());
    f.hit_by(1);
    f.run(10);
    assert_eq!(f.struck().first(), Some(&1), "{:?}", f.commands());
    assert!(logged(
        &f,
        "It had been passed over: it is on another floor."
    ));
}

#[test]
fn one_of_the_attackers_name_counts_only_in_sight_and_on_the_characters_floor() {
    let indoor = Place {
        cell: 0xA9B4_0105,
        ..HERE
    };
    let tusker = |id: u32, metres: f32| {
        let mut m = monster(id, "Goldenback Tusker", metres);
        m.in_sight = Some(true);
        m.place = Some(Place {
            x: indoor.x + metres,
            ..indoor
        });
        m
    };
    let mut f = Fight::new(
        rules(vec![]),
        vec![tusker(1, 2.0), tusker(2, 3.0), tusker(3, 4.0)],
    );
    f.world.obs.position = Some(indoor);
    for id in 1..=3 {
        f.tough(id, 100_000);
    }
    f.blow = 1;
    // Each is left alone in turn, and each is said.
    for _ in 0..9 {
        f.refuse.push_back("refused (0x0036)".into());
    }
    on(&mut f);
    f.run(60);
    assert_eq!(
        log_count(&f, "Goldenback Tusker is left alone"),
        3,
        "one line each"
    );
    // Then one is behind a wall and one on the floor above, in the next cell.
    f.field.monsters[0].in_sight = Some(false);
    f.field.monsters[1].place = Some(Place {
        cell: 0xA9B4_0106,
        x: indoor.x + 1.5,
        z: indoor.z + 2.6,
        ..indoor
    });
    let before = f.struck().len();
    // The server names the attacker by name alone, and the id put to it is the hidden one.
    f.hit_by(1);
    f.run(10);
    let after: Vec<u32> = f.struck()[before..].to_vec();
    assert!(!after.is_empty(), "{:?}", f.commands());
    assert!(after.iter().all(|id| *id == 3), "{after:?}");
}

#[test]
fn a_monster_that_hits_and_is_passed_over_is_said_once_and_hits_are_said_quietly() {
    let mut far = monster(1, "Drudge Lurker", 25.0);
    far.in_sight = Some(true);
    let mut f = Fight::new(rules(vec![]), vec![far]);
    on(&mut f);
    for _ in 0..4 {
        f.hit_by(1);
        f.run(10);
    }
    assert_eq!(
        log_count(
            &f,
            "Drudge Lurker hit you and is passed over: it is farther than 20 meters."
        ),
        1
    );
    // Four hits a second apart: said once, then again after a few seconds.
    let said = log_count(&f, "Drudge Lurker hit you for 5 (25 meters off).");
    assert_eq!(said, 1, "a hit a second");
    f.run(40);
    f.hit_by(1);
    f.run(5);
    assert_eq!(
        log_count(&f, "Drudge Lurker hit you for 5 (25 meters off)."),
        2
    );
    // The lines are routine: off the chat's Automation tab.
    assert!(f
        .engine
        .log()
        .lines()
        .filter(|l| l.text.contains("hit you"))
        .all(|l| l.routine));
}

/// A blow at the character from `name`, put down to `other`.
fn blow_from(name: &str, other: Option<u32>) -> pyreal_plugin_api::CombatEvent {
    pyreal_plugin_api::CombatEvent::Damage {
        side: pyreal_plugin_api::combat::Side::Taken,
        other,
        name: name.into(),
        amount: 10,
        damage_type: pyreal_plugin_api::combat::DamageType::Slash,
        critical: false,
        share: None,
        location: None,
        spell: None,
    }
}

#[test]
fn a_blow_from_a_monster_the_field_leaves_out_brings_no_fight_with_one_of_its_name_out_of_sight() {
    let mut f = Fight::new(rules(vec![]), vec![monster(1, "Tusker Slave", 2.0)]);
    f.tough(1, 100_000);
    f.blow = 1;
    for _ in 0..3 {
        f.refuse.push_back("refused (0x0036)".into());
    }
    on(&mut f);
    f.run(30);
    assert!(
        logged(&f, "Tusker Slave is left alone"),
        "passed over first"
    );
    // Now behind a wall, and the server's blow is put down to one the client has no place for.
    f.field.monsters[0].in_sight = Some(false);
    f.field.unlisted.push(crate::combat::Unlisted {
        id: 0x7777,
        name: "Tusker Slave".into(),
        distance: None,
        why: crate::combat::Unlist::Unplaced,
    });
    let before = f.struck().len();
    f.event(blow_from("Tusker Slave", Some(0x7777)));
    f.run(10);
    // As in RynthAi, the one out of sight stands in for no sender: nothing is sent at it.
    assert_eq!(f.struck().len(), before, "{:?}", f.commands());
    assert_eq!(walks(&f), 0, "{:?}", f.commands());
    assert!(logged(
        &f,
        "Tusker Slave hit you, and the Tusker Slave it was put down to is not among the monsters about: the client has no place for it."
    ));
    assert!(logged(
        &f,
        "Tusker Slave is hitting you but can't be seen, so automation stands still."
    ));
}

#[test]
fn one_of_the_attackers_name_out_of_sight_close_by_is_not_fought_and_one_in_sight_is() {
    // Put down to the hidden one, the only one of its name: left, and the one in sight is fought.
    let mut m = monster(1, "Tusker Slave", 2.0);
    m.in_sight = Some(false);
    let mut seen = monster(2, "Drudge Skulker", 12.0);
    seen.in_sight = Some(true);
    let mut f = Fight::new(rules(vec![]), vec![m.clone(), seen.clone()]);
    f.tough(1, 100_000);
    f.tough(2, 100_000);
    f.hit_by(1);
    on(&mut f);
    f.run(10);
    assert!(
        !f.struck().is_empty() && f.struck().iter().all(|id| *id == 2),
        "{:?}",
        f.commands()
    );
    // With one of the name in sight close by, that one is taken for the sender.
    let mut other = monster(3, "Tusker Slave", 4.0);
    other.in_sight = Some(true);
    let mut g = Fight::new(rules(vec![]), vec![m, other, seen]);
    for id in 1..=3 {
        g.tough(id, 100_000);
    }
    g.event(blow_from("Tusker Slave", None));
    on(&mut g);
    g.run(10);
    assert!(
        !g.struck().is_empty() && g.struck().iter().all(|id| *id == 3),
        "{:?}",
        g.struck()
    );
}

#[test]
fn a_trap_that_hits_is_no_unseen_monster_to_stand_still_for() {
    for (name, still) in [
        ("Whirling Blade Trap", false),
        ("Mosswart Soul Trapper", true),
    ] {
        let mut f = Fight::new(rules(vec![]), vec![]);
        on(&mut f);
        f.event(blow_from(name, None));
        f.run(3);
        assert_eq!(logged(&f, "automation stands still"), still, "{name}");
    }
}

#[test]
fn a_blow_with_no_monster_close_by_says_why_and_that_automation_stands_still() {
    let mut far = monster(1, "Tusker Slave", 41.0);
    far.in_sight = Some(true);
    let mut f = Fight::new(rules(vec![]), vec![far]);
    on(&mut f);
    f.event(blow_from("Tusker Slave", None));
    f.run(5);
    assert!(logged(
        &f,
        "Tusker Slave hit you, and no Tusker Slave is known within 5 meters (nearest 41 m)."
    ));
    assert_eq!(
        log_count(
            &f,
            "Tusker Slave is hitting you but can't be seen, so automation stands still."
        ),
        1
    );
    assert!(f.struck().is_empty());
    // More blows: said once while they keep on.
    for _ in 0..3 {
        f.event(blow_from("Tusker Slave", None));
        f.run(10);
    }
    assert_eq!(
        log_count(&f, "Tusker Slave hit you, and no Tusker Slave is known"),
        1
    );
    // None of the name at all.
    let mut g = Fight::new(rules(vec![]), vec![]);
    on(&mut g);
    g.event(blow_from("Tusker Slave", None));
    g.run(5);
    assert!(logged(
        &g,
        "Tusker Slave hit you, and no Tusker Slave is known to the client."
    ));
}

#[test]
fn a_dead_one_of_the_attackers_name_is_not_fought_and_the_log_says_automation_stands_still() {
    let mut m = monster(1, "Tusker Slave", 2.0);
    m.in_sight = Some(false);
    let mut f = Fight::new(rules(vec![]), vec![m]);
    on(&mut f);
    // Its death motion came: health nothing, the body not yet gone.
    f.event(pyreal_plugin_api::CombatEvent::Health {
        id: 1,
        fraction: 0.0,
    });
    f.event(blow_from("Tusker Slave", None));
    f.run(5);
    assert!(f.struck().is_empty(), "{:?}", f.commands());
    assert!(logged(
        &f,
        "Tusker Slave is hitting you but can't be seen, so automation stands still."
    ));
}

#[test]
fn a_monster_behind_a_closed_door_is_passed_over_until_it_opens() {
    use crate::combat::{Fixture, FixtureKind};
    let mut behind = monster(1, "Drudge Skulker", 10.0);
    behind.place = Some(Place {
        x: HERE.x + 10.0,
        ..HERE
    });
    let mut clear = monster(2, "Drudge Skulker", 14.0);
    clear.place = Some(Place {
        y: HERE.y + 14.0,
        ..HERE
    });
    let gate = |open: bool| Fixture {
        id: 0x7000_0001,
        name: "Gate".into(),
        kind: FixtureKind::Door { open },
        place: Place {
            x: HERE.x + 5.0,
            y: HERE.y + 0.8,
            ..HERE
        },
        distance: 5.0,
        lever_only: None,
    };
    let fight = |open: bool| {
        let mut f = Fight::new(rules(vec![]), vec![behind.clone(), clear.clone()]);
        f.field.fixtures.push(gate(open));
        f.tough(1, 100_000);
        f.tough(2, 100_000);
        on(&mut f);
        f.run(20);
        f
    };
    let shut = fight(false);
    let struck = shut.struck();
    assert!(
        !struck.is_empty() && struck.iter().all(|id| *id == 2),
        "{:?}",
        shut.commands()
    );
    // Open, the nearer one is fought.
    let open = fight(true);
    assert_eq!(open.struck().first(), Some(&1), "{:?}", open.commands());
}

#[test]
fn a_swap_after_a_switch_from_a_live_monster_waits_and_one_after_a_kill_does_not() {
    use crate::combat::WeaponChoice;
    use crate::sample_combat::AXE;
    use std::time::Duration;

    let mut mattekar = rule("Mattekar", 5);
    mattekar.weapon = WeaponChoice::Named("Fire Axe".into());
    // Ticks from the Mattekar's coming to the axe taken up, the Drudge alive all along.
    let swapped_after = |wait: u64| {
        let mut f = Fight::new(
            CombatSettings {
                target_lock: false,
                switch_wait: Duration::from_millis(wait),
                ..rules(vec![mattekar.clone()])
            },
            vec![monster(1, "Drudge Skulker", 3.0)],
        );
        f.tough(1, 100_000);
        on(&mut f);
        f.run(5);
        assert!(f.struck().contains(&1));
        f.field.monsters.push(monster(2, "Mattekar", 4.0));
        f.tough(2, 100_000);
        let from = f.commands().len();
        for tick in 0..60 {
            f.run(1);
            let since = &f.commands()[from..];
            if let Some(at) = since.iter().position(|c| *c == Command::Wield(AXE)) {
                let early = since[..at]
                    .iter()
                    .any(|c| matches!(c, Command::Attack { target: 2, .. }));
                assert!(!early, "the attack waits with the swap: {since:?}");
                return tick;
            }
        }
        panic!("the axe was never taken up: {:?}", f.commands());
    };
    let at_once = swapped_after(0);
    let waited = swapped_after(2500);
    assert!(waited >= at_once + 10, "{at_once} then {waited}");
    // After a kill the next monster's weapon is taken up at once, whatever the wait.
    let mut f = Fight::new(
        CombatSettings {
            target_lock: false,
            switch_wait: Duration::from_millis(3000),
            ..rules(vec![rule("Drudge Skulker", 9), mattekar])
        },
        vec![
            monster(1, "Drudge Skulker", 3.0),
            monster(2, "Mattekar", 4.0),
        ],
    );
    f.tough(2, 100_000);
    on(&mut f);
    let mut died = None;
    for tick in 0..80 {
        f.run(1);
        if died.is_none() && f.hp(1) <= 0 {
            died = Some(tick);
        }
        if f.commands().contains(&Command::Wield(AXE)) {
            let died = died.expect("the Drudge died first");
            assert!(tick - died < 25, "died at {died}, the axe at {tick}");
            return;
        }
    }
    panic!("the axe was never taken up: {:?}", f.commands());
}

/// Approach Range is kept for metas. As in RynthAi, the fighting doesn't use it.
#[test]
fn approach_range_is_kept_and_sends_the_fight_on_no_walk() {
    assert!((CombatSettings::default().approach - 4.0).abs() < f32::EPSILON);
    for approach in [2.0, 8.0] {
        let mut m = monster(1, "Drudge Skulker", 5.0);
        m.in_sight = Some(false);
        let settings = CombatSettings {
            approach,
            ..rules(vec![])
        };
        let mut f = Fight::new(settings, vec![m]);
        f.serving = false;
        on(&mut f);
        f.run(5);
        assert_eq!(walks(&f), 0, "{:?}", f.commands());
    }
}

/// `VulnedFirst`: of the highest priority in range a vulned monster goes first, and the target
/// lock gives way to it; a higher priority still comes before it.
#[test]
fn a_vulned_monster_goes_first_among_its_priority_and_past_the_target_lock() {
    let fight = |vulned_first: bool, priority: i32| {
        let mut f = Fight::new(
            CombatSettings {
                vulned_first,
                ..rules(vec![
                    rule("Drudge Skulker", priority),
                    rule("Drudge Slinker", 1),
                ])
            },
            vec![
                monster(1, "Drudge Skulker", 2.0),
                monster(2, "Drudge Slinker", 4.0),
            ],
        );
        for id in 1..=2 {
            f.tough(id, 1_000_000);
        }
        f.blow = 1;
        on(&mut f);
        f.run(20);
        assert_eq!(f.handle.target(), Some(1), "the nearer");
        f.field.vulned.insert(2);
        f.run(80);
        f.handle.target()
    };
    assert_eq!(fight(true, 1), Some(2));
    assert_eq!(fight(false, 1), Some(1));
    assert_eq!(fight(true, 5), Some(1), "of a higher priority");
}
