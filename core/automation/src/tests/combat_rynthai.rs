//! The Monsters window's RynthAi controls Auto-Combat now carries out, over the sample fight:
//! pulling a monster away (Kite), combat pets (Summons), match expressions, debuffs of the
//! player's own and a named off-hand item.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use pyreal_plugin_api::combat::DamageType;
use pyreal_plugin_api::BotFeature;

use crate::character::{Aim, Catalogue, FamilyKey, School, Skill, Spell, Spellbook};
use crate::combat::expression::{holds, Matching};
use crate::combat::{
    CombatSettings, Monster, MonsterRule, MonsterRules, PetCare, PetDevice, PetKind, PetLine,
    PetOut, PetPress, PetRole, SUMMONING,
};
use crate::sample_combat::{monster, shield, Fight, PET_OUT, SWORD};
use crate::{Clock, Command, Place};

fn rules(rs: Vec<MonsterRule>) -> CombatSettings {
    CombatSettings {
        rules: MonsterRules::new(rs),
        ..crate::sample_combat::settings()
    }
}

fn named(name: &str) -> MonsterRule {
    MonsterRule {
        name: name.into(),
        ..MonsterRule::default()
    }
}

fn on(f: &mut Fight) {
    f.switch(BotFeature::Combat, true).expect("allowed");
}

fn moves(cmds: &[Command]) -> usize {
    cmds.iter()
        .filter(|c| matches!(c, Command::MoveTo { .. }))
        .count()
}

/// The monster `id` keeps `behind` metres east of the character, as one chasing it does.
fn follow(f: &mut Fight, id: u32, behind: f32) {
    let here = f.world.obs.position.expect("placed");
    if let Some(m) = f.field.monsters.iter_mut().find(|m| m.id == id) {
        m.place = Some(Place {
            x: here.x + behind,
            ..here
        });
        m.distance = behind;
    }
}

// ---- Kite ----

#[test]
fn a_pulled_monster_is_tagged_then_run_from_until_dragged_the_set_metres_then_fought() {
    let mut f = Fight::new(
        CombatSettings {
            kite_metres: 12.0,
            ..rules(vec![MonsterRule {
                kite: Some(true),
                ..named("Drudge Skulker")
            }])
        },
        vec![monster(1, "Drudge Skulker", 1.5)],
    );
    f.tough(1, 100_000);
    let origin = f.field.monsters[0].place.expect("placed");
    on(&mut f);
    let mut attacks_after_pull = 0;
    for _ in 0..120 {
        f.run(1);
        follow(&mut f, 1, 1.5);
        let cmds = f.commands();
        let first_move = cmds
            .iter()
            .position(|c| matches!(c, Command::MoveTo { .. }));
        let last_move = cmds
            .iter()
            .rposition(|c| matches!(c, Command::MoveTo { .. }));
        if let (Some(a), Some(b)) = (first_move, last_move) {
            attacks_after_pull = cmds[b..]
                .iter()
                .filter(|c| matches!(c, Command::Attack { .. }))
                .count();
            let between = cmds[a..b]
                .iter()
                .filter(|c| matches!(c, Command::Attack { .. }))
                .count();
            assert_eq!(between, 0, "no blow while running: {cmds:?}");
            assert!(
                cmds[..a]
                    .iter()
                    .any(|c| matches!(c, Command::Attack { target: 1, .. })),
                "the tag's blow comes first: {cmds:?}"
            );
        }
        if attacks_after_pull >= 3 {
            break;
        }
    }
    let cmds = f.commands();
    assert!(moves(&cmds) >= 2, "it ran: {cmds:?}");
    assert!(attacks_after_pull >= 3, "fought once pulled: {cmds:?}");
    let at = f.field.monsters[0].place.expect("placed");
    assert!(
        origin.across(&at) >= 12.0,
        "dragged {} metres",
        origin.across(&at)
    );
    // Once pulled it is fought where it stands: no more running.
    let before = moves(&f.commands());
    for _ in 0..30 {
        f.run(1);
        follow(&mut f, 1, 1.5);
    }
    assert_eq!(moves(&f.commands()), before);
}

#[test]
fn kite_left_to_the_default_row_follows_it_and_a_rule_of_its_own_says_otherwise() {
    let pulled = |rs: Vec<MonsterRule>| {
        let mut f = Fight::new(rules(rs), vec![monster(1, "Drudge Skulker", 1.5)]);
        f.tough(1, 100_000);
        on(&mut f);
        for _ in 0..40 {
            f.run(1);
            follow(&mut f, 1, 1.5);
        }
        moves(&f.commands()) > 0
    };
    assert!(!pulled(vec![]), "the default row's Default is off");
    let any_pulls = MonsterRule {
        kite: Some(true),
        ..MonsterRule::anything_else()
    };
    assert!(pulled(vec![any_pulls.clone()]), "the default row pulls");
    assert!(
        pulled(vec![any_pulls.clone(), named("Drudge Skulker")]),
        "a rule leaving it to the default row pulls"
    );
    assert!(
        !pulled(vec![
            any_pulls,
            MonsterRule {
                kite: Some(false),
                ..named("Drudge Skulker")
            }
        ]),
        "a rule's own Off fights in place"
    );
}

#[test]
fn a_pull_that_gains_no_ground_ends_and_the_monster_is_fought_where_it_stands() {
    let mut f = Fight::new(
        CombatSettings {
            kite_tag_first: false,
            ..rules(vec![MonsterRule {
                kite: Some(true),
                ..named("Drudge Skulker")
            }])
        },
        vec![monster(1, "Drudge Skulker", 1.5)],
    );
    f.tough(1, 100_000);
    on(&mut f);
    // It never moves: the character runs, then waits, then gives the pull up.
    f.run(100);
    let cmds = f.commands();
    let first_move = cmds
        .iter()
        .position(|c| matches!(c, Command::MoveTo { .. }))
        .expect("it ran");
    assert!(
        !cmds[..first_move]
            .iter()
            .any(|c| matches!(c, Command::Attack { .. })),
        "no tag with Tag first off: {cmds:?}"
    );
    let last_move = cmds
        .iter()
        .rposition(|c| matches!(c, Command::MoveTo { .. }))
        .expect("it ran");
    assert!(
        cmds[last_move..]
            .iter()
            .any(|c| matches!(c, Command::Attack { target: 1, .. })),
        "fought where it stands: {cmds:?}"
    );
    // It ran no farther than the fight keeps a monster, so the monster is still fought.
    let kept = f.handle.kept_range();
    assert!(f.field.monsters[0].distance <= kept, "{cmds:?}");
}

// ---- Summons ----

const ESSENCE: u32 = 0x5000_3001;
const COLD_ESSENCE: u32 = 0x5000_3002;
const SPIRIT: u32 = 0x5000_3003;
const FIRE: &str = "Fire K'nath Essence (50)";
const FROST: &str = "Frost K'nath Essence (50)";

fn essence(id: u32, name: &str, charges: u32, element: DamageType) -> PetDevice {
    PetDevice {
        id,
        name: name.into(),
        charges: Some(charges),
        kind: PetKind::Combat,
        element: Some(element),
        ..PetDevice::default()
    }
}

/// A summoner with the fire essence carried and, unless the settings list others, listed.
fn summoner(settings: CombatSettings) -> Fight {
    let pets = if settings.pets.is_empty() {
        vec![FIRE.to_owned(), FROST.to_owned()]
    } else {
        settings.pets.clone()
    };
    let mut f = Fight::new(
        CombatSettings {
            summon: true,
            pets,
            ..settings
        },
        vec![monster(1, "Drudge Skulker", 2.0)],
    );
    f.tough(1, 100_000);
    f.character.skills.insert(
        SUMMONING,
        Skill {
            name: "Summoning".into(),
            current: 300,
            trained: true,
        },
    );
    f.field.pets = vec![essence(ESSENCE, FIRE, 10, DamageType::Fire)];
    f
}

fn uses(f: &Fight, id: u32) -> usize {
    f.commands()
        .iter()
        .filter(|c| **c == Command::Use(id))
        .count()
}

fn refills(f: &Fight) -> usize {
    f.commands()
        .iter()
        .filter(|c| matches!(c, Command::UseOn { item: SPIRIT, .. }))
        .count()
}

fn logged(f: &Fight, text: &str) -> bool {
    f.engine.log().lines().any(|l| l.text.contains(text))
}

/// Ticks `secs` a tenth of a second apart with every action answered as done and nothing
/// carried out. That is a server that refuses each use in silence, as ACE does. The monster is struck
/// now and then, so the fight goes on.
fn unheard(f: &mut Fight, secs: u32) {
    f.serving = false;
    for i in 0..secs * 10 {
        if i % 50 == 0 {
            f.strike(1, 1, DamageType::Slash);
        }
        f.after(0.1);
        for id in f.world.outstanding().to_vec() {
            f.world.answer(id, Ok(()));
        }
    }
}

fn pet_out(id: u32, name: &str) -> PetOut {
    PetOut {
        id,
        name: name.into(),
    }
}

#[test]
fn a_pet_is_summoned_once_with_monsters_near_and_again_only_after_the_shared_cooldown() {
    let mut f = summoner(crate::sample_combat::settings());
    on(&mut f);
    f.run(30);
    assert_eq!(uses(&f, ESSENCE), 1, "{:?}", f.commands());
    assert_eq!(
        f.field.pets_out,
        vec![pet_out(PET_OUT + ESSENCE, "Ethangar's Fire K'nath")]
    );
    assert!(f.struck().contains(&1), "and the fight goes on");
    // The pet dies: no essence is used until the game's 45 seconds are over.
    f.field.pets_out.clear();
    f.run(50);
    assert_eq!(uses(&f, ESSENCE), 1);
    assert!(logged(&f, "shares the 45 second summon cooldown"));
    f.after(40.0);
    f.run(10);
    assert_eq!(uses(&f, ESSENCE), 2, "{:?}", f.commands());
}

#[test]
fn no_pet_without_summoning_trained_with_summons_off_or_with_too_few_monsters_near() {
    let mut f = summoner(crate::sample_combat::settings());
    f.character.skills.remove(&SUMMONING);
    on(&mut f);
    f.run(20);
    assert_eq!(uses(&f, ESSENCE), 0, "Summoning untrained");

    let mut f = summoner(crate::sample_combat::settings());
    f.handle.set_settings(CombatSettings {
        summon: false,
        ..f.handle.settings()
    });
    on(&mut f);
    f.run(20);
    assert_eq!(uses(&f, ESSENCE), 0, "Summon Pets off");

    let mut f = summoner(CombatSettings {
        pet_monsters: 2,
        ..crate::sample_combat::settings()
    });
    on(&mut f);
    f.run(20);
    assert_eq!(uses(&f, ESSENCE), 0, "one monster of the two asked for");
    f.field.monsters.push(monster(2, "Drudge Skulker", 4.0));
    f.tough(2, 100_000);
    f.run(20);
    assert_eq!(uses(&f, ESSENCE), 1, "two near");

    let mut f = summoner(CombatSettings {
        pet_range: 1.0,
        ..crate::sample_combat::settings()
    });
    on(&mut f);
    f.run(20);
    assert_eq!(uses(&f, ESSENCE), 0, "none within the pet range");

    // One out of sight and past Monster Range counts, as long as it is within Pet Range.
    let mut f = summoner(CombatSettings {
        range: 3.0,
        pet_range: 30.0,
        ..crate::sample_combat::settings()
    });
    f.field.monsters[0].distance = 20.0;
    f.field.monsters[0].in_sight = Some(false);
    on(&mut f);
    f.run(20);
    assert_eq!(uses(&f, ESSENCE), 1, "round the corner");

    // A monster its rule leaves alone is not counted.
    let mut f = summoner(rules(vec![MonsterRule {
        priority: -1,
        ..named("Drudge Skulker")
    }]));
    on(&mut f);
    f.run(20);
    assert_eq!(uses(&f, ESSENCE), 0, "the only monster is left alone");
}

#[test]
fn a_monster_out_of_sight_or_past_monster_range_brings_the_pet_out() {
    let summons = |metres: f32, seen: bool| {
        let mut f = summoner(CombatSettings {
            range: 8.0,
            pet_range: 20.0,
            ..crate::sample_combat::settings()
        });
        let m = &mut f.field.monsters[0];
        m.distance = metres;
        m.in_sight = Some(seen);
        on(&mut f);
        f.run(20);
        uses(&f, ESSENCE)
    };
    assert_eq!(summons(15.0, true), 1, "past Monster Range");
    assert_eq!(summons(6.0, false), 1, "round the corner");
    assert_eq!(summons(25.0, true), 0, "past Pet Range");
}

#[test]
fn a_summon_goes_in_the_first_moment_between_two_swings() {
    let mut f = summoner(crate::sample_combat::settings());
    f.character.items_ready = false;
    on(&mut f);
    f.run(15);
    assert_eq!(uses(&f, ESSENCE), 0, "a swing under way");
    f.character.items_ready = true;
    f.run(1);
    f.character.items_ready = false;
    f.run(5);
    assert_eq!(uses(&f, ESSENCE), 1, "{:?}", f.commands());
}

#[test]
fn with_no_essence_listed_no_pet_is_summoned_and_that_is_said_once() {
    let mut f = summoner(crate::sample_combat::settings());
    f.handle.set_settings(CombatSettings {
        pets: Vec::new(),
        ..f.handle.settings()
    });
    on(&mut f);
    f.run(40);
    assert_eq!(uses(&f, ESSENCE), 0, "{:?}", f.commands());
    let said = f
        .engine
        .log()
        .lines()
        .filter(|l| l.text.contains("no essence is listed in the Items window"))
        .count();
    assert_eq!(said, 1);
}

#[test]
fn an_empty_essence_is_refilled_from_a_spirit_then_summoned_from() {
    let mut f = summoner(crate::sample_combat::settings());
    f.field.pets[0].charges = Some(0);
    f.field.spirits = vec![SPIRIT];
    on(&mut f);
    f.run(40);
    let cmds = f.commands();
    let refill = cmds
        .iter()
        .position(|c| {
            *c == Command::UseOn {
                item: SPIRIT,
                target: ESSENCE,
            }
        })
        .expect("refilled");
    let summon = cmds
        .iter()
        .position(|c| *c == Command::Use(ESSENCE))
        .expect("summoned");
    assert!(refill < summon, "{cmds:?}");
    assert_eq!(refills(&f), 1);
    assert!(
        cmds.contains(&Command::Appraise(ESSENCE)),
        "the essence is appraised again after the refill: {cmds:?}"
    );

    // With refill off, an empty essence is tried once, as the server may not have called it empty,
    // and once the server says so it is passed over.
    let mut f = summoner(CombatSettings {
        pet_refill: false,
        ..crate::sample_combat::settings()
    });
    f.field.pets[0].charges = Some(0);
    f.field.spirits = vec![SPIRIT];
    on(&mut f);
    f.run(200);
    assert_eq!(uses(&f, ESSENCE), 1, "{:?}", f.commands());
    assert_eq!(refills(&f), 0);
}

#[test]
fn refill_at_or_below_tops_an_essence_up_between_fights_only() {
    let low = |at: u32| {
        let mut f = summoner(CombatSettings {
            pet_refill_at: at,
            ..crate::sample_combat::settings()
        });
        f.field.pets[0].charges = Some(3);
        f.field.spirits = vec![SPIRIT];
        f
    };
    // No monster near: refilled at 3 charges with the line at 5, and nothing summoned.
    let mut f = low(5);
    f.field.monsters.clear();
    on(&mut f);
    f.run(40);
    assert_eq!(refills(&f), 1, "{:?}", f.commands());
    assert_eq!(uses(&f, ESSENCE), 0);
    // At 0, or over the line, it waits to be empty.
    for at in [0, 2] {
        let mut f = low(at);
        f.field.monsters.clear();
        on(&mut f);
        f.run(40);
        assert_eq!(refills(&f), 0, "line {at}: {:?}", f.commands());
    }
    // A monster near: the pet is summoned, not refilled.
    let mut f = low(5);
    on(&mut f);
    f.run(40);
    assert_eq!(refills(&f), 0, "{:?}", f.commands());
    assert_eq!(uses(&f, ESSENCE), 1);
}

#[test]
fn an_essence_the_server_calls_empty_with_no_spirit_waits_for_one() {
    let mut f = summoner(crate::sample_combat::settings());
    f.field.pets[0].charges = Some(0);
    on(&mut f);
    f.run(600);
    assert_eq!(uses(&f, ESSENCE), 1, "tried once: {:?}", f.commands());
    assert!(logged(
        &f,
        "The server says the Fire K'nath Essence (50) is empty"
    ));
    // A spirit is picked up, so the essence is refilled, then summoned from.
    f.field.spirits = vec![SPIRIT];
    f.run(300);
    assert_eq!(refills(&f), 1);
    assert_eq!(uses(&f, ESSENCE), 2, "{:?}", f.commands());
}

#[test]
fn a_dry_essence_hands_over_to_another_carried_copy_of_its_name() {
    const COPY: u32 = ESSENCE + 0x10;
    let mut f = summoner(crate::sample_combat::settings());
    f.field.pets[0].charges = Some(0);
    f.field.pets.push(essence(COPY, FIRE, 10, DamageType::Fire));
    on(&mut f);
    f.run(100);
    assert_eq!(uses(&f, COPY), 1, "{:?}", f.commands());
    assert!(uses(&f, ESSENCE) <= 1, "the dry one is tried once at most");
    assert_eq!(refills(&f), 0, "no spirit carried");

    // The first copy resting after its use, the next copy is not held back by it.
    let mut f = summoner(crate::sample_combat::settings());
    f.field.pets.push(essence(COPY, FIRE, 10, DamageType::Fire));
    on(&mut f);
    unheard(&mut f, 12);
    assert_eq!(uses(&f, ESSENCE), 1, "{:?}", f.commands());
    assert_eq!(uses(&f, COPY), 1, "{:?}", f.commands());
}

#[test]
fn a_summon_that_brings_nothing_is_no_pet_and_waits_the_essences_cooldown() {
    let mut f = summoner(crate::sample_combat::settings());
    on(&mut f);
    unheard(&mut f, 2);
    assert_eq!(uses(&f, ESSENCE), 1);
    unheard(&mut f, 9);
    assert_eq!(uses(&f, ESSENCE), 1, "no use again within the cooldown");
    assert!(logged(&f, "counts as a use that did not work"));
    unheard(&mut f, 32);
    assert_eq!(
        uses(&f, ESSENCE),
        1,
        "still cooling about 44 seconds from the use"
    );
    unheard(&mut f, 4);
    assert_eq!(
        uses(&f, ESSENCE),
        2,
        "the next use 45 seconds after the first"
    );
}

/// The best element's essence was above the summoner's skill: it was used first each time and
/// eight seconds went by before the next one had its turn.
#[test]
fn an_essence_above_the_summoners_skill_gives_way_to_the_next_until_the_skill_rises() {
    let mut f = summoner(crate::sample_combat::settings());
    f.field
        .pets
        .push(essence(COLD_ESSENCE, FROST, 10, DamageType::Cold));
    // Two of it are carried: the other would be refused as well.
    f.field
        .pets
        .insert(1, essence(ESSENCE + 0x100, FIRE, 10, DamageType::Fire));
    f.too_high = vec![ESSENCE, ESSENCE + 0x100];
    on(&mut f);
    f.run(40);
    assert_eq!((uses(&f, ESSENCE), uses(&f, COLD_ESSENCE)), (1, 1));
    assert_eq!(uses(&f, ESSENCE + 0x100), 0);
    assert_eq!(f.field.pets_out.len(), 1, "the other pet came");
    assert!(logged(
        &f,
        "will resume when your Summoning skill increases"
    ));
    // That pet dies after its cooldown: the essence too high is passed over at once.
    f.run(500);
    f.field.pets_out.clear();
    f.run(40);
    assert_eq!((uses(&f, ESSENCE), uses(&f, COLD_ESSENCE)), (1, 2));
    // More Summoning, and it is tried again.
    f.too_high.clear();
    if let Some(s) = f.character.skills.get_mut(&SUMMONING) {
        s.current = 400;
    }
    f.run(500);
    f.field.pets_out.clear();
    f.run(40);
    assert_eq!(uses(&f, ESSENCE), 2, "{:?}", f.commands());
}

#[test]
fn a_summon_refused_as_too_recent_tries_the_same_essence_again_in_five_seconds() {
    let mut f = summoner(crate::sample_combat::settings());
    f.field
        .pets
        .push(essence(COLD_ESSENCE, FROST, 10, DamageType::Cold));
    // A pet was summoned 40 seconds before the run began, by hand.
    f.after(1.0);
    f.summoned_at = Some(f.clock.now());
    f.after(40.0);
    on(&mut f);
    f.run(20);
    assert_eq!(uses(&f, ESSENCE), 1, "{:?}", f.commands());
    assert!(logged(
        &f,
        "is on cooldown. All essences share a summon timer."
    ));
    f.run(50);
    assert_eq!(uses(&f, COLD_ESSENCE), 0, "no other essence is tried");
    assert_eq!(
        uses(&f, ESSENCE),
        2,
        "the same one again: {:?}",
        f.commands()
    );
    assert_eq!(f.field.pets_out.len(), 1, "the cooldown over, the pet came");
}

#[test]
fn a_full_essence_read_as_empty_is_summoned_from_after_one_spirit() {
    let mut f = summoner(crate::sample_combat::settings());
    f.field.pets[0].charges = Some(0);
    f.field.spirits = vec![SPIRIT, SPIRIT + 1, SPIRIT + 2];
    on(&mut f);
    unheard(&mut f, 2);
    assert_eq!(refills(&f), 1);
    for _ in 0..10 {
        f.world
            .obs
            .pet_lines
            .extend(PetLine::read("That essence is already full."));
        unheard(&mut f, 2);
    }
    assert_eq!(refills(&f), 1, "no spirit more: {:?}", f.commands());
    assert!(uses(&f, ESSENCE) >= 1, "it is summoned from");
    assert!(f.commands().contains(&Command::Appraise(ESSENCE)));
    assert!(logged(&f, "was already full"));
}

#[test]
fn refills_that_still_read_empty_rest_the_essence_five_minutes() {
    let mut f = summoner(crate::sample_combat::settings());
    f.field.pets[0].charges = Some(0);
    f.field.spirits = (0..20).map(|i| SPIRIT + i * 0x10).collect();
    on(&mut f);
    unheard(&mut f, 90);
    assert_eq!(refills(&f), 2, "{:?}", f.commands());
    assert!(logged(&f, "still appears empty after"));
    unheard(&mut f, 510);
    let n = refills(&f);
    assert!((2..=4).contains(&n), "{n} refills in ten minutes");
}

#[test]
fn a_pet_out_that_is_none_of_the_summoners_does_not_stop_a_summon() {
    let mut f = summoner(crate::sample_combat::settings());
    f.field.pets_out = vec![pet_out(0x0900_0001, "Ethangar's Cow")];
    // The world answers as the server would, which knows the cow holds no slot.
    f.serving = false;
    on(&mut f);
    f.run(20);
    assert_eq!(uses(&f, ESSENCE), 1, "{:?}", f.commands());
    assert!(logged(
        &f,
        "Ethangar's Cow is out, but it is none of your combat pets"
    ));

    // One named for a listed essence holds the slot, as it is one of the character's own.
    let mut f = summoner(crate::sample_combat::settings());
    f.field.pets_out = vec![pet_out(0x0900_0002, "Ethangar's Fire K'nath")];
    on(&mut f);
    f.run(30);
    assert_eq!(uses(&f, ESSENCE), 0);
}

#[test]
fn a_pet_named_by_part_of_its_essence_or_summoned_by_hand_holds_the_slot() {
    const GOLEM: &str = "Sandstone Golem Essence (50)";
    // Named by one word of a listed essence's name.
    let mut f = summoner(CombatSettings {
        pets: vec![GOLEM.to_owned()],
        ..crate::sample_combat::settings()
    });
    f.field.pets = vec![essence(ESSENCE, GOLEM, 10, DamageType::Bludgeon)];
    f.field.pets_out = vec![pet_out(0x0900_0003, "Ethangar's Golem")];
    on(&mut f);
    f.run(30);
    assert_eq!(uses(&f, ESSENCE), 0, "{:?}", f.commands());

    // Summoned by hand from a combat essence carried and never listed.
    let mut f = summoner(crate::sample_combat::settings());
    f.field
        .pets
        .push(essence(COLD_ESSENCE, GOLEM, 10, DamageType::Bludgeon));
    f.field.pets_out = vec![pet_out(0x0900_0004, "Ethangar's Golem")];
    on(&mut f);
    f.run(30);
    assert_eq!(uses(&f, ESSENCE), 0, "{:?}", f.commands());

    // A word that is only part of one in the essence's name is no match.
    let mut f = summoner(crate::sample_combat::settings());
    f.field.pets_out = vec![pet_out(0x0900_0005, "Ethangar's Nat")];
    f.serving = false;
    on(&mut f);
    f.run(20);
    assert_eq!(uses(&f, ESSENCE), 1, "{:?}", f.commands());
}

#[test]
fn an_essense_as_conquest_spells_it_is_summoned_from_and_its_pet_holds_the_slot() {
    const COAL: &str = "Coal Fist Essense";
    let listed = || CombatSettings {
        pets: vec![COAL.to_owned()],
        ..crate::sample_combat::settings()
    };
    let mut f = summoner(listed());
    f.field.pets = vec![essence(ESSENCE, COAL, 10, DamageType::Fire)];
    on(&mut f);
    f.run(20);
    assert_eq!(uses(&f, ESSENCE), 1, "{:?}", f.commands());

    let mut f = summoner(listed());
    f.field.pets = vec![essence(ESSENCE, COAL, 10, DamageType::Fire)];
    f.field.pets_out = vec![pet_out(0x0900_0006, "Ethangar's Coal Fist")];
    on(&mut f);
    f.run(30);
    assert_eq!(uses(&f, ESSENCE), 0, "{:?}", f.commands());
}

#[test]
fn after_a_death_the_pet_left_behind_no_longer_counts() {
    let mut f = summoner(crate::sample_combat::settings());
    on(&mut f);
    f.run(20);
    assert_eq!(uses(&f, ESSENCE), 1);
    f.world.obs.deaths += 1;
    f.run(5);
    assert!(logged(&f, "After the death, the pet out is left behind"));
    f.after(45.0);
    f.run(20);
    assert_eq!(uses(&f, ESSENCE), 2, "a new pet: {:?}", f.commands());
}

#[test]
fn a_death_before_the_pet_came_says_only_that_the_summon_was_dropped() {
    let mut f = summoner(crate::sample_combat::settings());
    f.serving = false;
    on(&mut f);
    f.run(20);
    assert_eq!(uses(&f, ESSENCE), 1);
    f.world.obs.deaths += 1;
    f.run(5);
    assert!(logged(
        &f,
        "After the death, the pending summon was canceled."
    ));
    assert!(!logged(&f, "0 pets"));
}

#[test]
fn an_essence_not_appraised_waits_for_its_appraisal_and_a_passive_one_is_never_used() {
    let mut f = summoner(crate::sample_combat::settings());
    f.field.pets[0].kind = PetKind::Unknown;
    on(&mut f);
    f.run(20);
    assert!(f.commands().contains(&Command::Appraise(ESSENCE)));
    assert_eq!(uses(&f, ESSENCE), 0, "waits for the appraisal");
    f.run(30);
    assert_eq!(uses(&f, ESSENCE), 1, "the wait is once: {:?}", f.commands());

    let mut f = summoner(crate::sample_combat::settings());
    f.field.pets[0].kind = PetKind::NotCombat;
    on(&mut f);
    f.run(50);
    assert_eq!(uses(&f, ESSENCE), 0);
    assert!(logged(&f, "is no combat pet essence"));
}

#[test]
fn an_item_with_no_charges_that_twice_brings_no_pet_is_skipped() {
    let mut f = summoner(crate::sample_combat::settings());
    f.field.pets[0].kind = PetKind::Unknown;
    f.field.pets[0].charges = None;
    on(&mut f);
    unheard(&mut f, 120);
    assert_eq!(uses(&f, ESSENCE), 2, "{:?}", f.commands());
    assert!(logged(&f, "The summoner skips it"));
    unheard(&mut f, 120);
    assert_eq!(uses(&f, ESSENCE), 2);
}

#[test]
fn the_rules_pet_element_then_the_settings_choose_the_essence() {
    let cold = essence(COLD_ESSENCE, FROST, 10, DamageType::Cold);
    // The monster's rule names cold: the cold essence first, though listed second.
    let mut f = summoner(rules(vec![MonsterRule {
        pet_damage: Some(DamageType::Cold),
        ..named("Drudge Skulker")
    }]));
    f.field.pets.push(cold.clone());
    on(&mut f);
    f.run(20);
    assert_eq!(uses(&f, COLD_ESSENCE), 1, "{:?}", f.commands());
    assert_eq!(uses(&f, ESSENCE), 0);
    assert!(logged(&f, "its Monsters rule asks for Cold"));

    // No rule of its own: the settings' element.
    let mut f = summoner(CombatSettings {
        pet_element: Some(DamageType::Cold),
        ..crate::sample_combat::settings()
    });
    f.field.pets.push(cold.clone());
    on(&mut f);
    f.run(20);
    assert_eq!(uses(&f, COLD_ESSENCE), 1);

    // The essences the settings name, and no other.
    let mut f = summoner(CombatSettings {
        pets: vec![FROST.into()],
        ..crate::sample_combat::settings()
    });
    f.field.pets.push(cold);
    on(&mut f);
    f.run(20);
    assert_eq!(uses(&f, COLD_ESSENCE), 1);
    assert_eq!(uses(&f, ESSENCE), 0);
}

#[test]
fn a_kill_fought_with_a_pet_out_teaches_no_health() {
    let mut f = summoner(crate::sample_combat::settings());
    f.tough(1, 100);
    on(&mut f);
    f.run(60);
    assert!(f.hp(1) <= 0);
    assert!(!f.field.pets_out.is_empty());
    assert_eq!(f.handle.learned_health("Drudge Skulker"), None);
}

// ---- Match expressions ----

fn drudge(id: u32, metres: f32) -> Monster {
    Monster {
        max_health: Some(120),
        wcid: Some(7),
        species: Some(3),
        ..monster(id, "Drudge Skulker", metres)
    }
}

#[test]
fn species_by_name() {
    let with = Matching::default();
    let yes = |e: &str, m: &Monster| holds(e, m, &with);
    let m = drudge(1, 4.0);
    assert!(yes("species==Drudge", &m));
    assert!(yes("species!=Olthoi", &m));
    // A name with a space is quoted.
    let wasp = Monster {
        species: Some(9),
        ..monster(2, "Phyntos Wasp", 4.0)
    };
    assert!(yes("species==\"Phyntos Wasp\"", &wasp));
    // 40 "Unknown" takes the type its name says; with no keyword it is Unknown.
    let ravener = Monster {
        species: Some(40),
        ..monster(3, "Drudge Ravener", 4.0)
    };
    assert!(yes("species==drudge", &ravener));
    let beast = Monster {
        species: Some(40),
        ..monster(4, "Lag Beast", 4.0)
    };
    assert!(yes("species==Unknown", &beast));
    // Not known: empty, so no type matches.
    let unknown = monster(5, "Drudge Skulker", 4.0);
    assert!(!yes("species==Drudge", &unknown));
    assert!(yes("species==\"\"", &unknown));
}

#[test]
fn the_creature_types_page_lists_each_type() {
    use crate::combat::creature_type;
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/creature-types.md");
    let page = std::fs::read_to_string(path).expect("the page is there");
    let listed: Vec<&str> = page
        .lines()
        .filter(|l| l.starts_with("| ") && l.as_bytes()[2].is_ascii_digit())
        .collect();
    let types: Vec<String> = (1..)
        .map(|k| (k, creature_type::name(k)))
        .take_while(|(k, n)| *n != format!("type {k}"))
        .map(|(k, n)| format!("| {k} | {n} |"))
        .collect();
    assert_eq!(listed, types);
}

#[test]
fn species_by_number() {
    let with = Matching::default();
    let yes = |e: &str, m: &Monster| holds(e, m, &with);
    let m = drudge(1, 4.0);
    for e in ["species==3", "Species == 3", "3==species", "species!=1"] {
        assert!(yes(e, &m), "{e}");
    }
    for e in ["species!=3", "species==1", "1==species", "species==40"] {
        assert!(!yes(e, &m), "{e}");
    }
    assert!(yes("species==3 && species==Drudge", &m));
    assert!(yes("species==1 || species==3", &m));
    // 40 "Unknown" takes the type its name says, as by name.
    let ravener = Monster {
        species: Some(40),
        ..monster(3, "Drudge Ravener", 4.0)
    };
    assert!(yes("species==3", &ravener));
    // Not known: 0.
    let unknown = monster(5, "Drudge Skulker", 4.0);
    assert!(!yes("species==3", &unknown));
    assert!(yes("species!=3", &unknown));
    assert!(yes("species==0", &unknown));
}

#[test]
fn match_expressions_read_as_vtank_and_rynthai_read_them() {
    let m = drudge(1, 4.0);
    let with = Matching::default();
    let yes = |e: &str| holds(e, &m, &with);
    assert!(yes("range<5"));
    assert!(!yes("range>5"));
    assert!(yes("maxhp>=120 && typeid==7"));
    assert!(yes("species==drudge || false"));
    assert!(!yes("species==mosswart || false"));
    assert!(yes("species=drudge"), "a single = is ==");
    assert!(!yes("species=mosswart"));
    assert!(yes("species = drudge && range<5"));
    assert!(
        yes("name#drudge"),
        "without regular expressions, a part of the name"
    );
    assert!(yes("name==\"drudge skulker\""), "a quoted text, case aside");
    assert!(yes("metastate==default"), "no meta: Default");
    assert!(yes("(range+2)*2 == 12"));
    assert!(yes("10%4==2"));
    assert!(yes("hasshield==0"));
    assert!(!yes(""), "an empty expression holds for nothing");
    assert!(!yes("false"));
    assert!(yes("true"));
    // Regular expressions as the host gives them.
    let with = Matching {
        meta_state: "Hunting".into(),
        patterns: Some(Arc::new(|text: &str, pattern: &str| {
            Some(match pattern {
                "^drudge" => text.to_lowercase().starts_with("drudge"),
                _ => false,
            })
        })),
    };
    assert!(holds("name#^drudge && metastate==hunting", &m, &with));
    assert!(!holds("name#skulker$", &m, &with));
}

#[test]
fn an_expression_of_brackets_without_end_is_read_and_holds_for_nothing() {
    let with = Matching::default();
    let m = drudge(1, 5.0);
    let nested = |n: usize| format!("{}range<9{}", "(".repeat(n), ")".repeat(n));
    assert!(holds(&nested(50), &m, &with));
    assert!(!holds(&nested(200_000), &m, &with));
    assert!(!holds(&"(".repeat(1_000_000), &m, &with));
    assert!(!holds(&"(1||".repeat(200_000), &m, &with));
    // One bracket after another is no nesting.
    assert!(holds(&("(1)&&".repeat(1000) + "1"), &m, &with));
}

#[test]
fn random_match_expressions_read_without_failing() {
    const PIECES: [&str; 34] = [
        "(",
        ")",
        "||",
        "&&",
        "==",
        "!=",
        ">=",
        "<=",
        "<",
        ">",
        "#",
        "+",
        "-",
        "*",
        "/",
        "%",
        " ",
        "\t",
        "'",
        "\"",
        "name",
        "species",
        "range",
        "maxhp",
        "typeid",
        "metastate",
        "hasshield",
        "true",
        "0",
        "1e308",
        "-9223372036854775808",
        "0.1",
        "\u{e9}",
        "Drudge Skulker",
    ];
    let with = Matching::default();
    let m = drudge(1, 5.0);
    // splitmix64, the same from one run to the next.
    let mut seed = 0x5EED_0005_u64;
    let mut below = |n: usize| {
        seed = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = seed;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        usize::try_from((z ^ (z >> 31)) % n as u64).unwrap_or(0)
    };
    for _ in 0..50_000 {
        let text: String = (0..=below(12))
            .map(|_| PIECES[below(PIECES.len())])
            .collect();
        let _ = holds(&text, &m, &with);
    }
}

/// RynthAi's `MonsterRuleMatch`: of the rules whose name covers the monster's, and whose
/// expression holds where they have one, the longest name decides, wherever it sits in the
/// list. A rule with no name decides by its expression only where no named rule does.
#[test]
fn the_longest_rule_name_decides_and_a_nameless_expression_rule_only_where_no_name_does() {
    let part = |name: &str, expression: &str, priority: i32| MonsterRule {
        name: name.into(),
        part: true,
        expression: expression.into(),
        priority,
        ..MonsterRule::default()
    };
    let rs = MonsterRules::new(vec![
        part("", "range<3", -1),
        part("Skulker", "", 2),
        part("Drudge", "", 3),
        part("Drudge Skulker", "maxhp>100", 4),
        part("Drudge Sku", "", 5),
    ]);
    let with = Matching::default();
    // The longest name, though a nameless rule ahead of it holds too.
    assert_eq!(rs.rule_of(&drudge(1, 2.0), &with).priority, 4);
    // Its expression fails: the next longest that covers it.
    let small = Monster {
        max_health: Some(50),
        ..drudge(1, 6.0)
    };
    assert_eq!(rs.rule_of(&small, &with).priority, 5);
    // Names as long as each other: the first in the list.
    let two = MonsterRules::new(vec![part("Drudge", "", 3), part("Skulke", "", 2)]);
    assert_eq!(two.rule_of(&drudge(1, 6.0), &with).priority, 3);
    // No name covers it: the nameless rule by its expression, else the rule for anything else.
    assert!(rs.rule_of(&monster(2, "Banderling", 2.0), &with).ignores());
    assert!(rs
        .rule_of(&monster(2, "Banderling", 6.0), &with)
        .is_default());
    // By name alone an expression rule decides nothing.
    assert_eq!(rs.rule_for("Drudge Skulker").priority, 5);
    assert!(
        !rs.rules[0].is_default(),
        "an expression is no rule for anything else"
    );
    // A whole-name rule is as long as a name can be.
    let whole = MonsterRules::new(vec![part("Drudge", "", 3), named("Drudge Skulker")]);
    assert!(!whole.rule_of(&drudge(1, 6.0), &with).part);
}

#[test]
fn a_monster_an_expression_rule_leaves_alone_is_not_fought() {
    let mut f = Fight::new(
        rules(vec![MonsterRule {
            expression: "range<3".into(),
            priority: -1,
            ..MonsterRule::default()
        }]),
        vec![
            monster(1, "Drudge Skulker", 2.0),
            monster(2, "Drudge Skulker", 6.0),
        ],
    );
    assert_eq!(f.handle.hunt_priority(&f.field.monsters[0]), None);
    assert!(f.handle.hunt_priority(&f.field.monsters[1]).is_some());
    on(&mut f);
    f.run(30);
    let struck = f.struck();
    assert!(struck.contains(&2), "{struck:?}");
    assert!(!struck.contains(&1), "{struck:?}");
}

#[test]
fn the_meta_state_reaches_the_expressions() {
    let mut f = Fight::new(
        rules(vec![MonsterRule {
            expression: "metastate==resting".into(),
            priority: -1,
            ..MonsterRule::default()
        }]),
        vec![monster(1, "Drudge Skulker", 2.0)],
    );
    f.handle.set_meta_state("Resting");
    on(&mut f);
    f.run(20);
    assert!(f.struck().is_empty(), "left alone while resting");
    f.handle.set_meta_state("Hunting");
    f.run(20);
    assert!(f.struck().contains(&1));
}

// ---- Debuffs of the player's own ----

const CLUMSY_V: u32 = 0x0900;
const CLUMSY_VI: u32 = 0x0901;
const CLUMSY_VII: u32 = 0x0902;

fn clumsiness(id: u32, level: u32, numeral: &str) -> Spell {
    Spell {
        id,
        name: format!("Clumsiness Other {numeral}"),
        family: FamilyKey {
            category: 40,
            school: School::Creature,
            aim: Aim::Other,
            stem: CLUMSY_V,
        },
        level,
        difficulty: level * 50,
        duration: Some(Duration::from_secs(240)),
        item_types: 0,
        mana: level * 10,
        component_loss: 0,
        on_all_armor: false,
    }
}

/// A fighter knowing Clumsiness Other V and VI; VII is in the spell table, not known.
fn knows_clumsiness(f: &mut Fight) {
    let cat = Catalogue::new(
        vec![
            clumsiness(CLUMSY_V, 5, "V"),
            clumsiness(CLUMSY_VI, 6, "VI"),
            clumsiness(CLUMSY_VII, 7, "VII"),
        ],
        BTreeMap::new(),
    );
    f.character.book = Arc::new(Spellbook {
        catalogue: Arc::new(cat),
        known: BTreeSet::from([CLUMSY_V, CLUMSY_VI]),
        formulas: BTreeMap::new(),
    });
}

fn casts(f: &Fight) -> Vec<u32> {
    f.commands()
        .iter()
        .filter_map(|c| match c {
            Command::Cast {
                spell,
                target: Some(1),
            } => Some(*spell),
            _ => None,
        })
        .collect()
}

#[test]
fn a_debuff_of_your_own_casts_the_best_known_of_its_family_or_the_spell_named() {
    let fight = |own: &str| {
        let mut f = Fight::new(
            rules(vec![MonsterRule {
                custom_debuffs: vec![own.into()],
                ..named("Drudge Skulker")
            }]),
            vec![monster(1, "Drudge Skulker", 2.0)],
        );
        knows_clumsiness(&mut f);
        on(&mut f);
        f.run(30);
        f
    };
    let f = fight("Clumsiness Other");
    assert_eq!(casts(&f).first(), Some(&CLUMSY_VI), "{:?}", f.commands());
    let first_attack = f
        .commands()
        .iter()
        .position(|c| matches!(c, Command::Attack { .. }));
    let first_cast = f
        .commands()
        .iter()
        .position(|c| matches!(c, Command::Cast { .. }));
    assert!(first_cast < first_attack.or(Some(usize::MAX)));
    let f = fight("Clumsiness Other V");
    assert_eq!(casts(&f).first(), Some(&CLUMSY_V));
    let f = fight("Imperil Other IX");
    assert!(casts(&f).is_empty(), "a spell not known is not cast");
    assert!(f.struck().contains(&1), "and the fight goes on");
}

#[test]
fn a_rules_own_debuffs_are_said_and_tested() {
    let mut f = Fight::new(
        rules(vec![MonsterRule {
            custom_debuffs: vec!["Clumsiness Other".into(), " ".into()],
            ..named("Drudge Skulker")
        }]),
        vec![monster(1, "Drudge Skulker", 2.0)],
    );
    knows_clumsiness(&mut f);
    let r = f.handle.settings().rules.rule_for("Drudge Skulker").clone();
    assert!(
        r.sentence().contains("Debuff with Clumsiness Other first"),
        "{}",
        r.sentence()
    );
    let said = f
        .handle
        .test(&f.field.monsters[0], &f.field, Some(&f.character));
    assert!(
        said.iter().any(|l| l.contains("Clumsiness Other VI")),
        "{said:?}"
    );
}

// ---- A named off hand ----

#[test]
fn the_shield_a_rule_names_goes_in_the_off_hand_in_place_of_the_one_there() {
    const BUCKLER: u32 = 0x5000_4001;
    const KITE_SHIELD: u32 = 0x5000_4002;
    let mut f = Fight::new(
        rules(vec![MonsterRule {
            off_hand_item: Some("Kite Shield".into()),
            ..named("Drudge Skulker")
        }]),
        vec![monster(1, "Drudge Skulker", 2.0)],
    );
    f.tough(1, 100_000);
    f.field.shields = vec![
        shield(BUCKLER, "Buckler", true),
        shield(KITE_SHIELD, "Kite Shield", false),
    ];
    on(&mut f);
    f.run(30);
    let cmds = f.commands();
    let stow = cmds
        .iter()
        .position(|c| matches!(c, Command::Take { item: BUCKLER, .. }))
        .expect("the buckler put away");
    let wield = cmds
        .iter()
        .position(|c| *c == Command::Wield(KITE_SHIELD))
        .expect("the kite shield on");
    assert!(stow < wield, "{cmds:?}");
    assert_eq!(f.field.off_hand().map(|(id, _)| id), Some(KITE_SHIELD));
    assert!(f.struck().contains(&1));
    assert_eq!(
        f.field.held().map(|w| w.id),
        Some(SWORD),
        "the main hand kept"
    );
    // On it stays: nothing more is put on or off.
    let n = f.commands().len();
    f.run(10);
    assert!(f.commands()[n..]
        .iter()
        .all(|c| !matches!(c, Command::Take { .. } | Command::Wield(_))));
}

// ---- The Pets tab's healing and cosmetic pets ----

const HEALER: u32 = 0x5000_3010;
const PLUSH: u32 = 0x5000_3011;

fn healer(id: u32, name: &str) -> PetDevice {
    PetDevice {
        id,
        name: name.into(),
        charges: Some(5),
        kind: PetKind::Combat,
        ..PetDevice::default()
    }
}

fn healing_on(f: &mut Fight) {
    f.handle.set_settings(CombatSettings {
        pet_care: PetCare {
            heal: true,
            ..PetCare::default()
        },
        ..f.handle.settings()
    });
    f.field.pets.push(healer(HEALER, "Healing Buddy"));
}

#[test]
fn the_healing_pet_comes_under_the_percent_holds_the_summons_and_goes_once_its_heal_lands() {
    let mut f = summoner(crate::sample_combat::settings());
    healing_on(&mut f);
    on(&mut f);
    f.character.health = (100, 300);
    f.run(20);
    assert_eq!(uses(&f, HEALER), 1, "{:?}", f.commands());
    assert_eq!(uses(&f, ESSENCE), 0, "the healing pet comes first");
    assert_eq!(
        f.field.pets_out,
        vec![pet_out(PET_OUT + HEALER, "Ethangar's Healing Buddy")]
    );
    f.run(30);
    assert_eq!(uses(&f, ESSENCE), 0, "no combat pet while it is out");
    f.world.obs.pet_lines.push(PetLine::HealLanded);
    f.character.health = (300, 300);
    f.run(20);
    assert_eq!(uses(&f, HEALER), 2, "dismissed after its heal");
    assert!(f.field.pets_out.is_empty());
    let now = f.handle.pets_now(&f.field);
    assert!(now.heal_status.contains("Dismissed"), "{}", now.heal_status);
}

#[test]
fn no_healing_pet_at_death_door_or_with_another_pet_out_and_one_with_no_heal_is_sent_away() {
    let mut f = summoner(crate::sample_combat::settings());
    healing_on(&mut f);
    f.character.health = (50, 300);
    f.run(20);
    assert_eq!(uses(&f, HEALER), 0, "under the least it summons at");
    f.character.health = (150, 300);
    f.field.pets_out.push(pet_out(77, "Ethangar's Fire K'nath"));
    f.run(20);
    assert_eq!(uses(&f, HEALER), 0, "another pet is out");
    f.field.pets_out.clear();
    f.handle.set_settings(CombatSettings {
        pet_care: PetCare {
            heal: true,
            heal_again: 60,
            ..PetCare::default()
        },
        ..f.handle.settings()
    });
    // Auto-Combat is off, as RynthAi's macro may be: the healing pet still comes.
    f.run(20);
    assert_eq!(uses(&f, HEALER), 1, "{:?}", f.commands());
    f.run(310);
    assert_eq!(
        uses(&f, HEALER),
        2,
        "no heal in 30 seconds, so it is sent away"
    );
    assert!(f.field.pets_out.is_empty());
}

#[test]
fn the_cosmetic_pet_is_kept_out_in_peace_and_makes_way_for_a_combat_pet() {
    let mut f = summoner(crate::sample_combat::settings());
    let plush = "Plush Drudge Essence";
    f.field.pets.push(healer(PLUSH, plush));
    f.handle.set_settings(CombatSettings {
        pet_care: PetCare {
            cosmetic_pet: plush.into(),
            cosmetic_out: true,
            ..PetCare::default()
        },
        ..f.handle.settings()
    });
    let now = f.handle.pets_now(&f.field);
    let role = now
        .essences
        .iter()
        .find(|e| e.device.id == PLUSH)
        .map(|e| e.role);
    assert_eq!(role, Some(PetRole::Cosmetic), "by its name");
    f.run(20);
    assert_eq!(uses(&f, PLUSH), 1, "kept out with Auto-Combat off");
    assert_eq!(f.field.pets_out.len(), 1);
    f.run(200);
    assert_eq!(uses(&f, PLUSH), 1, "once");
    // A fight with Summon Pets on: the cosmetic pet goes and a combat pet comes.
    f.after(40.0);
    on(&mut f);
    f.run(60);
    assert_eq!(uses(&f, PLUSH), 2, "{:?}", f.commands());
    assert_eq!(uses(&f, ESSENCE), 1, "{:?}", f.commands());
    assert!(logged(&f, "dismissed so a combat pet can be summoned"));
}

#[test]
fn the_pets_tabs_presses_summon_and_despawn_the_characters_own_pet() {
    let mut f = summoner(crate::sample_combat::settings());
    f.handle
        .press_pet(PetPress::Summon(None, PetRole::Cosmetic));
    f.run(5);
    assert!(f.commands().is_empty(), "no cosmetic pet is ticked");
    f.handle.press_pet(PetPress::Summon(None, PetRole::Combat));
    f.run(5);
    assert_eq!(
        uses(&f, ESSENCE),
        1,
        "the first listed, with Auto-Combat off"
    );
    let now = f.handle.pets_now(&f.field);
    assert_eq!(now.out.as_ref().and_then(|(_, e)| *e), Some(ESSENCE));
    assert_eq!(now.line, Some((FIRE.to_owned(), "Out")));
    f.handle.press_pet(PetPress::Despawn);
    f.run(5);
    assert_eq!(uses(&f, ESSENCE), 2);
    assert!(f.field.pets_out.is_empty());
    let now = f.handle.pets_now(&f.field);
    assert_eq!(now.line, Some((FIRE.to_owned(), "Ready")));
    f.handle.press_pet(PetPress::Despawn);
    f.run(5);
    assert_eq!(uses(&f, ESSENCE), 2, "no pet is out");
}

#[test]
fn the_healing_pet_comes_with_the_run_paused_too() {
    let mut f = summoner(crate::sample_combat::settings());
    healing_on(&mut f);
    on(&mut f);
    f.engine.pause(&mut f.world);
    f.character.health = (100, 300);
    f.run(20);
    assert_eq!(uses(&f, HEALER), 1, "{:?}", f.commands());
    assert_eq!(uses(&f, ESSENCE), 0, "the summoner waits for the run");
}
