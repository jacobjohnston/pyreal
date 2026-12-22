//! RynthAi's weapon swaps over the sample fight: Fast Weapon Swap's way through peace, Swap to a
//! wand for debuffs with Skip Swaps Under Attack, and Weapon Swaps Per Minute.

use pyreal_plugin_api::BotFeature;

use crate::character::Stance;
use crate::combat::{CombatSettings, Debuff, MonsterRule, MonsterRules};
use crate::sample_combat::{monster, Fight, SWORD, WAND};
use crate::Command;

fn debuffer(change: impl FnOnce(&mut CombatSettings)) -> Fight {
    let mut r = MonsterRule {
        name: "Drudge Skulker".into(),
        priority: 1,
        ..MonsterRule::default()
    };
    r.debuffs = vec![Debuff::Imperil];
    let mut s = CombatSettings {
        rules: MonsterRules::new(vec![r]),
        ..CombatSettings::default()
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
                ..CombatSettings::default()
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
            ..CombatSettings::default()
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
                ..CombatSettings::default()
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
