//! RynthAi's weapon swaps over the sample fight: Fast Weapon Swap's way through peace, Swap to a
//! wand for debuffs with Skip Swaps Under Attack, and Weapon Swaps Per Minute.

use pyreal_plugin_api::{BotFeature, DamageType};

use crate::character::Stance;
use crate::combat::{Arm, CombatSettings, Debuff, MonsterRule, MonsterRules, Weapon, WeaponChoice};
use crate::sample_combat::{monster, weapon, Fight, AXE, BOW, SWORD, WAND};
use crate::weakness::{slot, Row, Shares, Table, Weakness};
use crate::{Command, School, SpellKind};

fn debuffer(change: impl FnOnce(&mut CombatSettings)) -> Fight {
    let mut r = MonsterRule {
        name: "Drudge Skulker".into(),
        priority: 1,
        ..MonsterRule::default()
    };
    r.debuffs = vec![Debuff::Imperil];
    let mut s = CombatSettings {
        rules: MonsterRules::new(vec![r]),
        ..crate::sample_combat::settings()
    };
    change(&mut s);
    let mut f = Fight::new(s, vec![monster(1, "Drudge Skulker", 3.0)]);
    f.tough(1, 100_000);
    f
}

fn on(f: &mut Fight) {
    f.switch(BotFeature::Combat, true).expect("allowed");
}

fn logged(f: &Fight, text: &str) -> bool {
    f.engine.log().lines().any(|l| l.text.contains(text))
}

fn count(cmds: &[Command], c: &Command) -> usize {
    cmds.iter().filter(|x| *x == c).count()
}

/// The wand in hand in the magic stance, as a fight finds it after healing.
fn wand_out(f: &mut Fight) {
    for w in &mut f.field.weapons {
        w.held = w.id == WAND;
    }
    f.character.stance = Stance::Magic;
}

#[test]
fn fast_weapon_swap_goes_to_peace_before_a_caster_leaves_the_hand_and_off_swaps_as_before() {
    let fight = |fast: bool| {
        let mut f = Fight::new(
            CombatSettings {
                weapon: Some("Jagged Sword".into()),
                fast_swap: fast,
                ..crate::sample_combat::settings()
            },
            vec![monster(1, "Drudge Skulker", 3.0)],
        );
        f.tough(1, 100_000);
        wand_out(&mut f);
        on(&mut f);
        f.run(40);
        f.commands()
    };
    let cmds = fight(true);
    assert_eq!(
        cmds[..3],
        [Command::Fight(false), Command::Wield(SWORD), Command::Ready],
        "{cmds:?}"
    );
    assert!(cmds.iter().any(|c| matches!(c, Command::Attack { .. })));
    let cmds = fight(false);
    assert_eq!(cmds.first(), Some(&Command::Wield(SWORD)), "{cmds:?}");
    // A sword for an axe is no caster swap: it goes straight.
    let mut f = Fight::new(
        CombatSettings {
            weapon: Some("Fire Axe".into()),
            ..crate::sample_combat::settings()
        },
        vec![monster(1, "Drudge Skulker", 3.0)],
    );
    f.tough(1, 100_000);
    f.character.stance = Stance::Melee;
    on(&mut f);
    f.run(10);
    assert_ne!(f.commands().first(), Some(&Command::Fight(false)));
}

#[test]
fn swap_to_a_wand_for_debuffs_off_fights_on_with_the_weapon_and_says_why() {
    let mut f = debuffer(|s| s.debuff_swap = false);
    on(&mut f);
    f.run(20);
    let cmds = f.commands();
    assert!(!cmds.contains(&Command::Wield(WAND)), "{cmds:?}");
    assert!(cmds.iter().any(|c| matches!(c, Command::Attack { .. })));
    assert!(logged(
        &f,
        "Swap to a Casting Weapon for Debuffs is disabled"
    ));
    // On, the detour goes and the sword comes back.
    let mut g = debuffer(|_| {});
    on(&mut g);
    g.run(40);
    let cmds = g.commands();
    let wand = cmds.iter().position(|c| *c == Command::Wield(WAND));
    let sword = cmds.iter().rposition(|c| *c == Command::Wield(SWORD));
    assert!(wand.zip(sword).is_some_and(|(w, s)| w < s), "{cmds:?}");
}

#[test]
fn no_detour_while_a_monster_is_hitting_you_unless_that_is_turned_off() {
    let hit = |skip: bool| {
        let mut f = debuffer(|s| s.debuff_swap_unhit = skip);
        on(&mut f);
        f.hit_by(1);
        f.run(10);
        f
    };
    let f = hit(true);
    assert!(
        !f.commands().contains(&Command::Wield(WAND)),
        "{:?}",
        f.commands()
    );
    assert!(logged(&f, "a nearby monster recently hit you"));
    assert!(hit(false).commands().contains(&Command::Wield(WAND)));
}

#[test]
fn a_monster_gets_one_detour_a_fight_when_its_debuffs_run_out() {
    let mut f = debuffer(|_| {});
    on(&mut f);
    // The imperil lasts a minute: two minutes of fight would renew it.
    f.run(1200);
    let cmds = f.commands();
    assert_eq!(count(&cmds, &Command::Wield(WAND)), 1, "{cmds:?}");
    assert!(logged(&f, "a debuff swap was already attempted this fight"));
}

#[test]
fn weapon_swaps_per_minute_keeps_the_weapon_in_hand_past_its_count() {
    let fight = |limit: u32| {
        let mut f = Fight::new(
            CombatSettings {
                weapon: Some("Jagged Sword".into()),
                swaps_per_minute: limit,
                ..crate::sample_combat::settings()
            },
            vec![
                monster(1, "Drudge Skulker", 3.0),
                monster(2, "Drudge Skulker", 4.0),
            ],
        );
        wand_out(&mut f);
        on(&mut f);
        f.run(40);
        assert!(f.hp(1) <= 0, "the first is fought with the sword");
        f.bury();
        // The wand is out again for the second, as after a heal.
        wand_out(&mut f);
        f.run(20);
        f
    };
    let f = fight(1);
    assert_eq!(
        count(&f.commands(), &Command::Wield(SWORD)),
        1,
        "{:?}",
        f.commands()
    );
    assert!(logged(&f, "Weapon Swaps Per Minute"));
    let f = fight(0);
    assert_eq!(
        count(&f.commands(), &Command::Wield(SWORD)),
        2,
        "{:?}",
        f.commands()
    );
}

/// A fighter with no weapon listed whom Auto-Heal gave the wand to heal with, in hand now.
fn healed_with_the_wand(listed: bool) -> Fight {
    let mut settings = crate::sample_combat::settings();
    if listed {
        settings.weapons = vec!["Fire Axe".into()];
        settings.rules = MonsterRules::new(vec![MonsterRule {
            name: "Drudge Skulker".into(),
            priority: 1,
            weapon: WeaponChoice::Auto,
            ..MonsterRule::default()
        }]);
    }
    let mut f = Fight::new(settings, vec![]);
    on(&mut f);
    f.run(5);
    crate::heal::FightDrain::put_away(&f.handle, SWORD, WAND);
    f.run(2);
    for w in &mut f.field.weapons {
        w.held = w.id == WAND;
    }
    f.run(20);
    f
}

/// The weapon was lost with the character's life and Auto-Buff left the wand in hand: a fighter
/// with no spell to attack with takes up a weapon from the pack. A mage and one who drains keep it.
#[test]
fn a_wand_left_in_hand_is_no_weapon_of_a_character_with_no_magic_to_attack_with() {
    let fight = |war: bool, drains: bool| {
        let mut f = Fight::new(
            crate::sample_combat::settings(),
            vec![monster(1, "Drudge Skulker", 3.0)],
        );
        f.field
            .spells
            .retain(|s| drains || !matches!(s.kind, SpellKind::Drain(_) | SpellKind::Harm));
        if drains {
            f.field.spells.push(crate::sample_combat::spell(
                0x1901,
                "Drain Health Other VI",
                SpellKind::Drain(crate::Vital::Health),
                6,
            ));
        }
        for school in [School::War, School::Void] {
            if let Some(k) = f.character.skills.get_mut(&school.skill()) {
                k.trained = war;
            }
        }
        wand_out(&mut f);
        f.tough(1, 100_000);
        on(&mut f);
        f.run(20);
        f
    };
    let f = fight(false, false);
    assert_eq!(
        count(&f.commands(), &Command::Wield(SWORD)),
        1,
        "{:?}",
        f.commands()
    );
    assert!(!logged(&f, "No spell"));
    for (war, drains) in [(true, false), (false, true)] {
        let f = fight(war, drains);
        assert_eq!(
            count(&f.commands(), &Command::Wield(SWORD)),
            0,
            "{war} {drains}"
        );
    }
}

#[test]
fn the_next_fight_takes_up_the_weapon_put_away_for_a_heal() {
    let mut f = healed_with_the_wand(false);
    let taken = |f: &Fight| {
        f.commands()
            .iter()
            .filter_map(|c| match c {
                Command::Wield(id) => Some(*id),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert!(taken(&f).is_empty(), "with nothing to fight it waits");
    f.field.monsters.push(monster(1, "Drudge Skulker", 3.0));
    f.tough(1, 100);
    f.run(30);
    assert_eq!(taken(&f), [SWORD], "{:?}", f.commands());
    assert!(f.struck().contains(&1));
    // So it does with a weapon listed, at a monster of no known weakness.
    let mut f = healed_with_the_wand(true);
    f.field.monsters.push(monster(1, "Drudge Skulker", 3.0));
    f.tough(1, 100);
    f.run(30);
    assert_eq!(taken(&f), [SWORD], "{:?}", f.commands());
    // The player took the axe up meanwhile: that is what is fought with.
    let mut f = healed_with_the_wand(false);
    for w in &mut f.field.weapons {
        w.held = w.id == AXE;
    }
    f.run(5);
    f.field.monsters.push(monster(1, "Drudge Skulker", 3.0));
    f.tough(1, 100);
    f.run(30);
    assert!(taken(&f).is_empty(), "{:?}", f.commands());
}

/// A fight with the bow in hand out of arrows and `thrown` (improvised or not) in the pack, and
/// what it takes up with `list` on the Items list.
fn out_of_arrows(list: &[&str], thrown: &[(u32, &str, bool)]) -> (Fight, Vec<u32>) {
    let mut f = Fight::new(
        CombatSettings {
            weapons: list.iter().map(|n| (*n).to_owned()).collect(),
            ..crate::sample_combat::settings()
        },
        vec![monster(1, "Drudge Skulker", 3.0)],
    );
    f.tough(1, 100_000);
    f.field.weapons.retain(|w| w.id == BOW);
    f.field.weapons[0].held = true;
    f.field.weapons[0].ammo = 1;
    for (id, name, improvised) in thrown {
        f.field.weapons.push(Weapon {
            improvised: *improvised,
            ..weapon(*id, name, Arm::Thrown, DamageType::Bludgeon, false)
        });
    }
    f.character.stance = Stance::Missile;
    on(&mut f);
    f.run(30);
    let taken = f
        .commands()
        .iter()
        .filter_map(|c| match c {
            Command::Wield(id) => Some(*id),
            _ => None,
        })
        .collect();
    (f, taken)
}

#[test]
fn a_looted_cup_is_never_thrown_unless_it_is_listed() {
    const CUP: u32 = 0x5000_2020;
    const CLUB: u32 = 0x5000_2021;
    let cup = (CUP, "Cup", true);
    let club = (CLUB, "Throwing Club", false);
    let (f, taken) = out_of_arrows(&[], &[cup]);
    assert!(taken.is_empty(), "{:?}", f.commands());
    assert!(logged(&f, "There is no ammunition for the Longbow."));
    // The thrown weapon beside it is taken.
    let (f, taken) = out_of_arrows(&[], &[cup, club]);
    assert_eq!(taken, [CLUB], "{:?}", f.commands());
    // A list of items no longer carried picks from the pack, and still leaves the cup.
    let (f, taken) = out_of_arrows(&["Lost Sword"], &[cup]);
    assert!(taken.is_empty(), "{:?}", f.commands());
    // On the Items list it is the player's to throw.
    let (f, taken) = out_of_arrows(&["Cup"], &[cup, club]);
    assert_eq!(taken, [CUP], "{:?}", f.commands());
}

#[test]
fn a_cup_neither_picks_the_damage_nor_is_the_best_weapon() {
    const CUP: u32 = 0x5000_2020;
    let mut auto = MonsterRule {
        name: "Drudge Skulker".into(),
        ..MonsterRule::default()
    };
    auto.weapon = WeaponChoice::Auto;
    let mut f = Fight::new(
        CombatSettings {
            rules: MonsterRules::new(vec![auto]),
            ..crate::sample_combat::settings()
        },
        vec![monster(1, "Drudge Skulker", 3.0)],
    );
    f.tough(1, 100_000);
    f.field.weapons.push(Weapon {
        improvised: true,
        ..weapon(CUP, "Cup", Arm::Thrown, DamageType::Bludgeon, false)
    });
    // Bludgeoning gets through three times as well as anything else.
    let mut shares = [0.5; 8];
    shares[slot(DamageType::Bludgeon).expect("an element")] = 1.5;
    f.handle.set_weaknesses(Box::new(Weakness {
        world: Some(Table::new(
            "Test World",
            "eor",
            "2026-12-23",
            "made by hand for a test",
            vec![Row {
                wcid: None,
                name: "Drudge Skulker".into(),
                species: None,
                shares: Shares::known(shares, shares),
            }],
        )),
        ..Weakness::default()
    }));
    let lines = f.handle.test(
        &f.field.monsters[0].clone(),
        &f.field.clone(),
        Some(&f.character),
    );
    assert!(!lines.iter().any(|l| l.contains("Cup")), "{lines:?}");
    on(&mut f);
    f.run(20);
    let cmds = f.commands();
    assert!(!cmds.contains(&Command::Wield(CUP)), "{cmds:?}");
    assert!(f.struck().contains(&1));
}
