//! RynthAi's weapon swaps over the sample fight: Fast Weapon Swap's way through peace, Swap to a
//! wand for debuffs with Skip Swaps Under Attack, and Weapon Swaps Per Minute.

use pyreal_plugin_api::combat::{CombatEvent, Side};
use pyreal_plugin_api::{BotFeature, DamageType};

use crate::character::Stance;
use crate::combat::{Arm, CombatSettings, Debuff, MonsterRule, MonsterRules, Weapon, WeaponChoice};
use crate::sample_combat::{ammo, monster, weapon, Fight, AXE, BOW, SWORD, WAND};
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
}

/// The first commands of a fight begun in `stance` with a weapon in hand and `picked` wanted.
fn swapped_to(picked: &str, stance: Stance, fast: bool, set: impl FnOnce(&mut Fight)) -> Fight {
    let mut f = Fight::new(
        CombatSettings {
            weapon: Some(picked.into()),
            fast_swap: fast,
            ..crate::sample_combat::settings()
        },
        vec![monster(1, "Drudge Skulker", 3.0)],
    );
    f.tough(1, 100_000);
    f.character.stance = stance;
    set(&mut f);
    on(&mut f);
    f.run(40);
    f
}

#[test]
fn fast_weapon_swap_goes_through_peace_for_two_melee_weapons() {
    let f = swapped_to("Fire Axe", Stance::Melee, true, |_| {});
    let cmds = f.commands();
    assert_eq!(
        cmds[..3],
        [Command::Fight(false), Command::Wield(AXE), Command::Ready],
        "{cmds:?}"
    );
    assert_eq!(count(&cmds, &Command::Fight(false)), 1, "{cmds:?}");
    assert!(cmds.iter().any(|c| matches!(c, Command::Attack { .. })));
    let cmds = swapped_to("Fire Axe", Stance::Melee, false, |_| {}).commands();
    assert_eq!(cmds.first(), Some(&Command::Wield(AXE)), "{cmds:?}");
}

#[test]
fn fast_weapon_swap_goes_through_peace_for_two_launchers_only_when_the_ammunition_stays() {
    const BOW2: u32 = 0x5000_3021;
    let first = |kind: u32| {
        let f = swapped_to("Yew Longbow", Stance::Missile, true, |f| {
            let mut other = weapon(BOW2, "Yew Longbow", Arm::Missile, DamageType::Pierce, false);
            other.ammo = kind;
            f.field.weapons.push(other);
            for w in &mut f.field.weapons {
                w.held = w.id == BOW;
                if w.id == BOW {
                    w.ammo = 1;
                }
            }
            f.field.ammo = vec![
                ammo(0x5000_3010, "Arrows", 1, 500, true),
                ammo(0x5000_3011, "Quarrels", 2, 500, false),
            ];
        });
        f.commands()
    };
    let cmds = first(1);
    assert_eq!(
        cmds[..3],
        [Command::Fight(false), Command::Wield(BOW2), Command::Ready],
        "{cmds:?}"
    );
    let cmds = first(2);
    assert_eq!(cmds.first(), Some(&Command::Wield(BOW2)), "{cmds:?}");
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
fn a_monster_only_melee_reaches_through_a_wall_gets_no_debuff_swap() {
    let mut f = debuffer(|_| {});
    f.field.through_walls.insert(1);
    on(&mut f);
    f.run(40);
    let cmds = f.commands();
    assert!(!cmds.contains(&Command::Wield(WAND)), "{cmds:?}");
    assert!(cmds.iter().any(|c| matches!(c, Command::Attack { .. })));
    assert!(logged(&f, "because a wall stops spells to it."));
    // Behind a wall once the wand is out: the sword comes straight back.
    let mut g = debuffer(|_| {});
    on(&mut g);
    while !g.commands().contains(&Command::Wield(WAND)) {
        g.run(1);
    }
    g.field.monsters[0].in_sight = Some(false);
    g.run(10);
    let cmds = g.commands();
    assert!(cmds.contains(&Command::Wield(SWORD)), "{cmds:?}");
    assert!(!cmds.iter().any(|c| matches!(c, Command::Cast { .. })));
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

/// Everything takes blades best.
struct WeakToSlash;

impl crate::combat::Weaknesses for WeakToSlash {
    fn share(&self, _: &crate::combat::Monster, d: DamageType) -> Option<f32> {
        Some(if d == DamageType::Slash { 1.0 } else { 0.5 })
    }
}

#[test]
fn weapon_swaps_per_minute_keeps_the_weapon_in_hand_past_its_count() {
    let fight = |limit: u32| {
        let mut f = Fight::new(
            CombatSettings {
                weapons: vec!["Jagged Sword".into()],
                rules: MonsterRules::new(vec![MonsterRule {
                    name: "Drudge Skulker".into(),
                    weapon: WeaponChoice::Auto,
                    ..MonsterRule::default()
                }]),
                swaps_per_minute: limit,
                ..crate::sample_combat::settings()
            },
            vec![
                monster(1, "Drudge Skulker", 3.0),
                monster(2, "Drudge Skulker", 4.0),
            ],
        );
        f.handle.set_weaknesses(Box::new(WeakToSlash));
        // The second lives through both fights.
        f.tough(2, 100_000);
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

#[test]
fn a_weapon_picked_by_name_goes_in_past_the_swap_limit_and_soon_after_it_was_put_away() {
    let pick = |name: &str, limit: u32| CombatSettings {
        rules: MonsterRules::new(vec![MonsterRule {
            name: "Drudge Skulker".into(),
            weapon: WeaponChoice::Named(name.into()),
            ..MonsterRule::default()
        }]),
        swaps_per_minute: limit,
        ..crate::sample_combat::settings()
    };
    // The limit of one swap a minute, then no limit, with the sword picked again on the monster
    // being fought.
    for limit in [1, 0] {
        let mut f = Fight::new(
            pick("Fire Axe", limit),
            vec![monster(1, "Drudge Skulker", 3.0)],
        );
        f.tough(1, 1_000_000);
        on(&mut f);
        f.run(5);
        assert_eq!(count(&f.commands(), &Command::Wield(AXE)), 1);
        f.handle.set_settings(pick("Jagged Sword", limit));
        f.run(10);
        assert_eq!(
            count(&f.commands(), &Command::Wield(SWORD)),
            0,
            "a moment first, so rules by range can't flip the hands: {:?}",
            f.commands()
        );
        f.run(50);
        assert_eq!(
            count(&f.commands(), &Command::Wield(SWORD)),
            1,
            "limit {limit}: {:?}",
            f.commands()
        );
    }
    // The fight's own weapon is a pick too.
    let mut f = Fight::new(
        CombatSettings {
            weapon: Some("Jagged Sword".into()),
            swaps_per_minute: 1,
            ..crate::sample_combat::settings()
        },
        vec![monster(1, "Drudge Skulker", 3.0)],
    );
    f.tough(1, 1_000_000);
    wand_out(&mut f);
    on(&mut f);
    f.run(20);
    wand_out(&mut f);
    f.run(20);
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

const MACE: u32 = 0x5000_2021;

/// A rule for Drudge Skulkers of `damage` type, with the Default row's `weapon`, over a fighter
/// with `listed` weapons and a mace beside the sample's, the sword in hand.
fn typed(damage: DamageType, any: WeaponChoice, listed: &[&str]) -> Fight {
    let mut own = MonsterRule {
        name: "Drudge Skulker".into(),
        ..MonsterRule::default()
    };
    own.damage = Some(damage);
    let mut rest = MonsterRule::anything_else();
    rest.weapon = any;
    let mut f = Fight::new(
        CombatSettings {
            rules: MonsterRules::new(vec![own, rest]),
            weapons: listed.iter().map(|n| (*n).to_owned()).collect(),
            ..crate::sample_combat::settings()
        },
        vec![monster(1, "Drudge Skulker", 3.0)],
    );
    f.tough(1, 100_000);
    f.field.weapons.push(weapon(
        MACE,
        "Mace",
        Arm::Melee,
        DamageType::Bludgeon,
        false,
    ));
    f
}

/// A row where bludgeoning gets through three times as well as anything else.
fn weak_to_bludgeon(f: &Fight) {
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
}

/// The weapon in hand once the fight is on.
fn fought_with(mut f: Fight) -> Option<u32> {
    on(&mut f);
    f.run(30);
    assert!(f.struck().contains(&1), "{:?}", f.commands());
    f.field.held().map(|w| w.id)
}

#[test]
fn a_rules_own_damage_type_goes_before_the_weapon_the_default_row_names() {
    let mace = || WeaponChoice::Named("Mace".into());
    let all = ["Mace", "Jagged Sword", "Fire Axe"];
    let hand = |d, any, listed: &[&str]| fought_with(typed(d, any, listed));
    assert_eq!(hand(DamageType::Fire, mace(), &all), Some(AXE));
    // With no listed weapon of it the Default row's stays.
    assert_eq!(hand(DamageType::Acid, mace(), &all), Some(MACE));
    assert_eq!(
        hand(DamageType::Fire, mace(), &["Mace", "Jagged Sword"]),
        Some(MACE)
    );
}

#[test]
fn a_rules_damage_type_no_listed_weapon_has_leaves_the_choice_to_the_monsters_weakness() {
    let all = ["Jagged Sword", "Mace"];
    let mut f = typed(DamageType::Acid, WeaponChoice::Auto, &all);
    weak_to_bludgeon(&f);
    assert_eq!(fought_with(f), Some(MACE));
    // One of it wins over the weakness.
    f = typed(DamageType::Slash, WeaponChoice::Auto, &all);
    weak_to_bludgeon(&f);
    assert_eq!(fought_with(f), Some(SWORD));
}

#[test]
fn the_launcher_whose_ammunition_the_rule_or_the_weakness_asks_for_is_taken_up() {
    const XBOW: u32 = 0x5000_3009;
    // Both launchers deal piercing damage of their own; the arrows held do too, the quarrels
    // in the pack fire.
    let archer = |quarrels: DamageType| {
        let mut f = typed(
            DamageType::Fire,
            WeaponChoice::Auto,
            &["Longbow", "Light Crossbow"],
        );
        let mut xbow = weapon(
            XBOW,
            "Light Crossbow",
            Arm::Missile,
            DamageType::Pierce,
            false,
        );
        xbow.ammo = 2;
        f.field.weapons.push(xbow);
        for w in &mut f.field.weapons {
            w.held = w.id == BOW;
            if w.id == BOW {
                w.ammo = 1;
            }
        }
        let mut fire = ammo(0x5000_3011, "Quarrels", 2, 500, false);
        fire.damage = quarrels.mask();
        f.field.ammo = vec![ammo(0x5000_3010, "Arrows", 1, 500, true), fire];
        f.character.stance = Stance::Missile;
        f
    };
    assert_eq!(fought_with(archer(DamageType::Fire)), Some(XBOW));
    assert_eq!(fought_with(archer(DamageType::Acid)), Some(BOW));
}

#[test]
fn a_weapon_and_ammunition_of_no_known_damage_are_read_before_a_rules_damage_type_is_looked_for() {
    let mut f = typed(
        DamageType::Fire,
        WeaponChoice::Default,
        &["Jagged Sword", "Fire Axe", "Longbow"],
    );
    for w in &mut f.field.weapons {
        if w.id == AXE {
            w.damage = 0;
        }
    }
    on(&mut f);
    f.run(10);
    assert!(
        f.commands().contains(&Command::Appraise(AXE)),
        "{:?}",
        f.commands()
    );
    const ARROWS: u32 = 0x5000_3011;
    let mut g = typed(DamageType::Fire, WeaponChoice::Default, &["Longbow"]);
    for w in &mut g.field.weapons {
        w.held = w.id == BOW;
        if w.id == BOW {
            w.ammo = 1;
        }
    }
    g.field.ammo = vec![ammo(ARROWS, "Arrows", 1, 500, true)];
    g.field.ammo[0].damage = 0;
    g.character.stance = Stance::Missile;
    on(&mut g);
    g.run(10);
    assert!(
        g.commands().contains(&Command::Appraise(ARROWS)),
        "{:?}",
        g.commands()
    );
}

/// A sword fight whose rule casts Imperil, then a Vulnerability, up to its second debuff cast.
fn to_the_second_debuff(set: impl FnOnce(&mut Fight)) -> Fight {
    let mut f = debuffer(|s| {
        let mut r = MonsterRule {
            name: "Drudge Skulker".into(),
            priority: 1,
            ..MonsterRule::default()
        };
        r.debuffs = vec![Debuff::Imperil, Debuff::Vulnerability];
        s.rules = MonsterRules::new(vec![r]);
    });
    on(&mut f);
    casts_reach(&mut f, 1);
    set(&mut f);
    casts_reach(&mut f, 2);
    f
}

fn casts(f: &Fight) -> usize {
    let is_cast = |c: &&Command| matches!(c, Command::Cast { .. });
    f.commands().iter().filter(is_cast).count()
}

fn casts_reach(f: &mut Fight, n: usize) {
    for _ in 0..400 {
        if casts(f) >= n {
            return;
        }
        f.run(1);
    }
    panic!("{n} casts never went out: {:?}", f.commands());
}

/// The casts before the sword came back, and whether the fight then went on with it.
fn casts_then_sword(f: &Fight) -> (usize, bool) {
    let cmds = f.commands();
    let back = cmds.iter().position(|c| *c == Command::Wield(SWORD));
    let back = back.expect("the sword comes back");
    let before = cmds[..back].iter();
    (
        before.filter(|c| matches!(c, Command::Cast { .. })).count(),
        cmds[back..]
            .iter()
            .any(|c| matches!(c, Command::Attack { .. })),
    )
}

#[test]
fn a_debuff_refused_in_a_debuff_swap_is_cast_again_before_the_weapon_goes_back() {
    for why in ["failed (0x001D)", "busy", "failed (0x0550)"] {
        let mut f = to_the_second_debuff(|f| f.refuse_debuffs = vec![why.to_owned()].into());
        f.run(600);
        assert_eq!(casts_then_sword(&f), (3, true), "{why}: {:?}", f.commands());
        assert_eq!(casts(&f), 3, "{why}");
    }
}

#[test]
fn a_debuff_refused_as_too_busy_three_times_lets_the_weapon_go_back() {
    let busy = vec!["failed (0x001D)".to_owned(); 20];
    let mut f = to_the_second_debuff(|f| f.refuse_debuffs = busy.into());
    f.run(600);
    assert_eq!(casts_then_sword(&f), (4, true), "{:?}", f.commands());
    assert!(logged(&f, "Giving up on Fire Vulnerability"));
}

#[test]
fn a_resist_told_after_the_cast_was_answered_is_cast_again_in_the_same_debuff_swap() {
    let mut f = to_the_second_debuff(|f| f.untold = true);
    f.run(3);
    f.event(CombatEvent::Resisted {
        side: Side::Dealt,
        other: Some(1),
        name: "Drudge Skulker".into(),
    });
    f.untold = false;
    f.run(600);
    assert_eq!(casts_then_sword(&f), (3, true), "{:?}", f.commands());
}

#[test]
fn a_debuff_no_line_tells_of_holds_the_weapon_back_three_seconds() {
    let mut f = to_the_second_debuff(|f| f.untold = true);
    f.after(2.0);
    assert_eq!(count(&f.commands(), &Command::Wield(SWORD)), 0);
    f.run(100);
    assert_eq!(casts_then_sword(&f), (2, true), "{:?}", f.commands());
}
