//! Auto-Combat that doesn't stall: the attack cancelled on a switch, the stall ladder, ghosts,
//! monsters nothing reaches or out of reach, ammunition, the off hand, and weapon swaps that hold.

use std::cell::RefCell;
use std::rc::Rc;

use pyreal_plugin_api::combat::DamageType;
use pyreal_plugin_api::BotFeature;

use crate::combat::{
    Arm, CombatSettings, Monster, MonsterRule, MonsterRules, OffHand, Weaknesses, WeaponChoice,
};
use crate::sample_combat::{
    ammo, monster, shield, weapon, Fight, ARROW, ARROWS, AXE, BOW, BUCKLER, QUARREL, QUARRELS,
    SWORD, WAND,
};
use crate::Command;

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
        ..CombatSettings::default()
    }
}

fn on(f: &mut Fight) {
    f.switch(BotFeature::Combat, true).expect("allowed");
}

fn logged(f: &Fight, text: &str) -> bool {
    f.engine.log().lines().any(|l| l.text.contains(text))
}

fn count(f: &Fight, c: &Command) -> usize {
    f.commands().iter().filter(|x| *x == c).count()
}

fn position(cmds: &[Command], from: usize, c: &Command) -> Option<usize> {
    cmds.iter()
        .skip(from)
        .position(|x| x == c)
        .map(|i| i + from)
}

/// Shares a test can change mid-fight.
#[derive(Clone, Default)]
struct Shares(Rc<RefCell<Vec<(DamageType, f32)>>>);

impl Shares {
    fn set(&self, rows: &[(DamageType, f32)]) {
        *self.0.borrow_mut() = rows.to_vec();
    }
}

impl Weaknesses for Shares {
    fn share(&self, _: &Monster, d: DamageType) -> Option<f32> {
        self.0
            .borrow()
            .iter()
            .find(|(t, _)| *t == d)
            .map(|(_, s)| *s)
    }
}

#[test]
fn a_target_switch_cancels_the_attack_on_the_last_monster_but_not_after_a_kill() {
    // The first dies and the second is fought: the server's attack ended with the kill.
    let mut f = Fight::new(
        rules(vec![]),
        vec![
            monster(1, "Banderling Scout", 3.0),
            monster(2, "Banderling Scout", 5.0),
        ],
    );
    on(&mut f);
    f.run(40);
    assert!(f.hp(1) <= 0 && f.struck().contains(&2));
    assert_eq!(count(&f, &Command::CancelAttack), 0, "{:?}", f.commands());
    // The player selects another while the first lives: cancelled, then the new one.
    let mut g = Fight::new(
        rules(vec![]),
        vec![
            monster(1, "Banderling Scout", 3.0),
            monster(2, "Banderling Scout", 5.0),
        ],
    );
    g.tough(1, 100_000);
    on(&mut g);
    g.run(10);
    g.field.selected = Some(2);
    g.run(20);
    let cmds = g.commands();
    let cancel = position(&cmds, 0, &Command::CancelAttack).expect("cancelled");
    assert!(
        matches!(
            cmds.get(cancel + 1),
            Some(Command::Attack { target: 2, .. })
        ),
        "{cmds:?}"
    );
    assert_eq!(count(&g, &Command::CancelAttack), 1);
}

#[test]
fn a_monster_nothing_reaches_is_left_after_about_three_and_a_half_seconds() {
    let pair = || {
        vec![
            monster(1, "Drudge Skulker", 3.0),
            monster(2, "Drudge Skulker", 9.0),
        ]
    };
    // No hit, evade or resist ever comes back from it.
    let mut f = Fight::new(rules(vec![]), pair());
    f.ghosts = vec![1];
    on(&mut f);
    let left = "Drudge Skulker is left alone for 5 minutes: nothing sent at it hit it, missed it or was resisted.";
    let mut ticks = 0;
    while !logged(&f, left) && ticks < 200 {
        f.run(1);
        ticks += 1;
    }
    assert!(
        (33..=45).contains(&ticks),
        "left after {ticks} tenths of a second"
    );
    f.run(20);
    assert_eq!(f.struck().last(), Some(&2));
    // One that evades every blow is reached, so it is fought on.
    let mut g = Fight::new(rules(vec![]), pair());
    g.evaders = vec![1];
    on(&mut g);
    g.run(150);
    assert!(g.struck().iter().all(|id| *id == 1), "{:?}", g.struck());
    // One hurting the character is never left for it.
    let mut h = Fight::new(rules(vec![]), pair());
    h.ghosts = vec![1];
    on(&mut h);
    for _ in 0..15 {
        h.hit_by(1);
        h.run(10);
    }
    assert!(h.struck().iter().all(|id| *id == 1), "{:?}", h.struck());
}

#[test]
fn the_stall_ladder_sends_again_chooses_again_goes_to_peace_and_takes_the_weapon_up_again_then_rests(
) {
    // It hurts the character, so it is never left; nothing the character sends lands.
    let mut f = Fight::new(rules(vec![]), vec![monster(1, "Drudge Skulker", 3.0)]);
    f.ghosts = vec![1];
    let me = f.character.id;
    on(&mut f);
    let mut first = None;
    for tick in 0..200 {
        if tick % 5 == 0 {
            f.hit_by(1);
        }
        f.run(1);
        if first.is_none() && f.commands().contains(&Command::CancelAttack) {
            first = Some(tick);
        }
    }
    let first = first.expect("the ladder began");
    assert!((60..=75).contains(&first), "began at {first}");
    let cmds = f.commands();
    let step1 = position(&cmds, 0, &Command::CancelAttack).expect("sent again");
    let step2 = position(&cmds, step1 + 1, &Command::CancelAttack).expect("chosen again");
    let step3 = position(&cmds, step2 + 1, &Command::Fight(false)).expect("to peace");
    let step4 = position(
        &cmds,
        step3 + 1,
        &Command::Take {
            item: SWORD,
            container: me,
        },
    )
    .expect("put away");
    assert!(
        matches!(cmds.get(step1 + 1), Some(Command::Attack { .. })),
        "{cmds:?}"
    );
    assert_eq!(cmds.get(step3 + 1), Some(&Command::Ready));
    assert_eq!(cmds.get(step4 + 1), Some(&Command::Wield(SWORD)));
    assert!(logged(
        &f,
        "No blow landed on Drudge Skulker for 6 seconds, so the attack is sent again."
    ));
    assert!(logged(
        &f,
        "Nothing got a blow onto Drudge Skulker, so the fight goes on and tries again in 30 seconds."
    ));
    // The rest: the fight goes on with no step for 30 seconds, then the ladder starts again.
    let cancels = count(&f, &Command::CancelAttack);
    for tick in 0..250 {
        if tick % 5 == 0 {
            f.hit_by(1);
        }
        f.run(1);
    }
    assert_eq!(count(&f, &Command::CancelAttack), cancels);
    assert!(f.struck().len() > 30);
    for tick in 0..100 {
        if tick % 5 == 0 {
            f.hit_by(1);
        }
        f.run(1);
    }
    assert!(count(&f, &Command::CancelAttack) > cancels);
}

#[test]
fn a_still_silent_target_is_a_ghost_and_is_fought_again_once_it_moves() {
    let mut f = Fight::new(
        rules(vec![rule("Drudge Skulker", 3)]),
        vec![
            monster(1, "Drudge Skulker", 3.0),
            monster(2, "Banderling Scout", 9.0),
        ],
    );
    // The server answers only that the character is busy, and says nothing of the monster.
    f.stuck = vec![1];
    on(&mut f);
    let mut ticks = 0;
    while !f.struck().contains(&2) && ticks < 200 {
        f.run(1);
        ticks += 1;
    }
    assert!((80..=100).contains(&ticks), "judged after {ticks}");
    assert!(f.commands().contains(&Command::CancelAttack));
    assert!(logged(
        &f,
        "Drudge Skulker seems to be gone from the server, so it is passed over until it moves or the server says anything of it."
    ));
    f.stuck.clear();
    f.run(40);
    f.bury();
    f.run(20);
    assert_eq!(f.struck().last(), Some(&2), "still passed over");
    // It moves: fought again.
    let m = f
        .field
        .monsters
        .iter_mut()
        .find(|m| m.id == 1)
        .expect("there");
    m.distance = 4.0;
    if let Some(p) = m.place.as_mut() {
        p.x += 1.0;
    }
    f.run(20);
    assert_eq!(f.struck().last(), Some(&1));
}

#[test]
fn out_of_range_and_unknown_target_answers_act_at_once() {
    let monsters = || {
        vec![
            monster(1, "Drudge Skulker", 10.0),
            monster(2, "Banderling Scout", 12.0),
        ]
    };
    // With the target lock off, so the one out of reach is fought again once nearer.
    let mut f = Fight::new(
        CombatSettings {
            target_lock: false,
            ..rules(vec![rule("Drudge Skulker", 3)])
        },
        monsters(),
    );
    f.tough(2, 100_000);
    f.refuse.push_back("failed (0x0550)".into());
    on(&mut f);
    f.run(20);
    let struck = f.struck();
    assert_eq!(struck[0], 1);
    assert!(struck[1..].iter().all(|id| *id == 2), "{struck:?}");
    assert!(logged(
        &f,
        "Drudge Skulker is out of reach of the attack, so it waits until it comes nearer."
    ));
    // Two metres nearer is not enough; three is.
    f.field.monsters[0].distance = 8.0;
    f.run(20);
    assert_eq!(f.struck().last(), Some(&2));
    f.field.monsters[0].distance = 6.5;
    f.run(20);
    assert_eq!(f.struck().last(), Some(&1));
    // The server does not know the target: passed over as a ghost at once.
    let mut g = Fight::new(rules(vec![rule("Drudge Skulker", 3)]), monsters());
    g.tough(2, 100_000);
    g.refuse.push_back("refused (0x042C)".into());
    on(&mut g);
    g.run(20);
    assert!(g.struck()[1..].iter().all(|id| *id == 2));
    assert!(logged(
        &g,
        "Drudge Skulker seems to be gone from the server"
    ));
}

fn archer(f: &mut Fight, held: bool) {
    for w in &mut f.field.weapons {
        if w.id == BOW {
            w.ammo = ARROW;
            w.held = held;
        } else {
            w.held = w.held && !held;
        }
    }
}

#[test]
fn a_launcher_readies_ammunition_that_fits_and_reloads_when_it_runs_out() {
    const MORE: u32 = 0x5000_2008;
    let mut f = Fight::new(
        CombatSettings {
            weapon: Some("Longbow".into()),
            ..rules(vec![])
        },
        vec![monster(1, "Drudge Skulker", 12.0)],
    );
    archer(&mut f, false);
    f.field.ammo = vec![
        ammo(QUARRELS, "Quarrels", QUARREL, 50, false),
        ammo(ARROWS, "Arrows", ARROW, 3, false),
        ammo(MORE, "Arrows", ARROW, 2, false),
    ];
    f.tough(1, 100_000);
    on(&mut f);
    f.run(60);
    let cmds = f.commands();
    assert_eq!(
        cmds[..3],
        [Command::Wield(BOW), Command::Wield(ARROWS), Command::Ready],
        "{cmds:?}"
    );
    let reload = position(&cmds, 0, &Command::Wield(MORE)).expect("reloaded");
    let shots = cmds[..reload]
        .iter()
        .filter(|c| matches!(c, Command::Attack { .. }))
        .count();
    assert_eq!(shots, 3, "the first stack shot out: {cmds:?}");
    assert!(matches!(cmds.get(reload + 1), Some(Command::Attack { .. })));
    assert!(!cmds.contains(&Command::Wield(QUARRELS)));
}

#[test]
fn a_launcher_with_no_ammunition_that_fits_is_never_offered_and_says_so() {
    // Auto, with the bow first on the list: it has only quarrels, so the sword fights.
    let mut auto = rule("Drudge Skulker", 1);
    auto.weapon = WeaponChoice::Auto;
    auto.damage = Some(DamageType::Pierce);
    let mut f = Fight::new(
        CombatSettings {
            weapons: vec!["Longbow".into(), "Jagged Sword".into()],
            ..rules(vec![auto])
        },
        vec![monster(1, "Drudge Skulker", 3.0)],
    );
    archer(&mut f, false);
    f.field.ammo = vec![ammo(QUARRELS, "Quarrels", QUARREL, 50, false)];
    on(&mut f);
    f.run(20);
    assert!(!f.commands().contains(&Command::Wield(BOW)));
    assert!(f
        .commands()
        .iter()
        .any(|c| matches!(c, Command::Attack { target: 1, .. })));
    // The bow held and nothing for it: said, and no shot.
    let mut g = Fight::new(rules(vec![]), vec![monster(1, "Drudge Skulker", 3.0)]);
    archer(&mut g, true);
    g.field.ammo = vec![ammo(QUARRELS, "Quarrels", QUARREL, 50, false)];
    on(&mut g);
    g.run(20);
    assert!(g.struck().is_empty(), "{:?}", g.commands());
    assert!(logged(&g, "There is no ammunition for the Longbow."));
}

#[test]
fn after_a_launcher_swap_the_new_launchers_ammunition_goes_on() {
    const XBOW: u32 = 0x5000_2009;
    let mut named = rule("Drudge Skulker", 1);
    named.weapon = WeaponChoice::Named("Light Crossbow".into());
    let mut f = Fight::new(rules(vec![named]), vec![monster(1, "Drudge Skulker", 12.0)]);
    archer(&mut f, true);
    let mut xbow = weapon(
        XBOW,
        "Light Crossbow",
        Arm::Missile,
        DamageType::Pierce,
        false,
    );
    xbow.ammo = QUARREL;
    f.field.weapons.push(xbow);
    f.field.ammo = vec![
        ammo(ARROWS, "Arrows", ARROW, 50, true),
        ammo(QUARRELS, "Quarrels", QUARREL, 50, false),
    ];
    f.tough(1, 100_000);
    on(&mut f);
    f.run(20);
    let cmds = f.commands();
    assert_eq!(
        cmds[..2],
        [Command::Wield(XBOW), Command::Wield(QUARRELS)],
        "{cmds:?}"
    );
    assert!(cmds
        .iter()
        .any(|c| matches!(c, Command::Attack { target: 1, .. })));
}

#[test]
fn a_shield_comes_off_for_a_caster_or_two_hander_and_goes_back_on_beside_the_sword() {
    let mut r = rule("Drudge Skulker", 1);
    r.debuffs = vec![crate::Debuff::Imperil];
    r.damage = Some(DamageType::Slash);
    let mut f = Fight::new(
        rules(vec![r.clone()]),
        vec![monster(1, "Drudge Skulker", 3.0)],
    );
    f.field.shields = vec![shield(BUCKLER, "Buckler", true)];
    f.tough(1, 100_000);
    let me = f.character.id;
    on(&mut f);
    f.run(40);
    let cmds = f.commands();
    let off = Command::Take {
        item: BUCKLER,
        container: me,
    };
    assert_eq!(cmds[..2], [off.clone(), Command::Wield(WAND)], "{cmds:?}");
    let sword = position(&cmds, 0, &Command::Wield(SWORD)).expect("the sword back");
    let buckler = position(&cmds, sword, &Command::Wield(BUCKLER)).expect("the buckler back");
    let attack = cmds
        .iter()
        .position(|c| matches!(c, Command::Attack { .. }))
        .expect("fought");
    assert!(buckler < attack, "{cmds:?}");
    assert!(f.field.shields[0].held);
    // A two-handed axe: the buckler comes off and stays off while it is held.
    let mut named = rule("Drudge Skulker", 1);
    named.weapon = WeaponChoice::Named("Fire Axe".into());
    let mut g = Fight::new(rules(vec![named]), vec![monster(1, "Drudge Skulker", 3.0)]);
    g.field.shields = vec![shield(BUCKLER, "Buckler", true)];
    g.field
        .weapons
        .iter_mut()
        .find(|w| w.id == AXE)
        .expect("axe")
        .two_handed = true;
    g.tough(1, 100_000);
    on(&mut g);
    g.run(30);
    assert_eq!(g.commands()[..2], [off.clone(), Command::Wield(AXE)]);
    assert!(!g.commands().contains(&Command::Wield(BUCKLER)));
    // None leaves the off hand to the player; Shield puts one on.
    let mut h = Fight::new(
        CombatSettings {
            off_hand: OffHand::None,
            ..rules(vec![r])
        },
        vec![monster(1, "Drudge Skulker", 3.0)],
    );
    h.field.shields = vec![shield(BUCKLER, "Buckler", true)];
    h.tough(1, 100_000);
    on(&mut h);
    h.run(40);
    assert!(!h.commands().contains(&off));
    assert!(!h.commands().contains(&Command::Wield(BUCKLER)));
    let mut k = Fight::new(
        CombatSettings {
            off_hand: OffHand::Shield,
            ..rules(vec![])
        },
        vec![monster(1, "Drudge Skulker", 3.0)],
    );
    k.field.shields = vec![shield(BUCKLER, "Buckler", false)];
    k.tough(1, 100_000);
    on(&mut k);
    k.run(20);
    assert_eq!(k.commands()[..2], [Command::Ready, Command::Wield(BUCKLER)]);
}

#[test]
fn a_swap_needs_a_fifth_more_through_and_is_not_undone_within_twenty_seconds() {
    let mut auto = rule("Drudge Skulker", 1);
    auto.weapon = WeaponChoice::Auto;
    let fight = |shares: &Shares| {
        let mut f = Fight::new(
            rules(vec![auto.clone()]),
            vec![monster(1, "Drudge Skulker", 3.0)],
        );
        f.handle.set_weaknesses(Box::new(shares.clone()));
        f.tough(1, 1_000_000);
        f.blow = 1;
        f
    };
    // A tenth more is not worth a swap.
    let shares = Shares::default();
    shares.set(&[(DamageType::Slash, 1.0), (DamageType::Fire, 1.1)]);
    let mut f = fight(&shares);
    on(&mut f);
    f.run(30);
    assert!(!f.commands().contains(&Command::Wield(AXE)));
    // Three tenths more is.
    shares.set(&[(DamageType::Slash, 1.0), (DamageType::Fire, 1.3)]);
    f.run(30);
    assert_eq!(count(&f, &Command::Wield(AXE)), 1, "{:?}", f.commands());
    // The sword much better again: not taken straight back up on the same monster.
    shares.set(&[(DamageType::Slash, 2.0), (DamageType::Fire, 1.3)]);
    f.run(150);
    assert_eq!(count(&f, &Command::Wield(SWORD)), 0);
    f.run(60);
    assert_eq!(count(&f, &Command::Wield(SWORD)), 1, "after 20 seconds");
}

#[test]
fn a_weapon_that_will_not_come_to_hand_rests_after_three_tries() {
    let mut named = rule("Drudge Skulker", 1);
    named.weapon = WeaponChoice::Named("Fire Axe".into());
    let mut f = Fight::new(rules(vec![named]), vec![monster(1, "Drudge Skulker", 3.0)]);
    f.refuse_wield = vec![AXE];
    f.tough(1, 1_000_000);
    f.blow = 1;
    on(&mut f);
    f.run(100);
    assert_eq!(count(&f, &Command::Wield(AXE)), 3);
    assert!(logged(
        &f,
        "The Fire Axe did not come to hand after 3 tries, so it is left in the pack for 2 minutes."
    ));
    assert!(f
        .commands()
        .iter()
        .any(|c| matches!(c, Command::Attack { target: 1, .. })));
    for _ in 0..12 {
        f.run(100);
    }
    assert!(
        count(&f, &Command::Wield(AXE)) > 3,
        "tried again after the rest"
    );
}

#[test]
fn a_weapon_whose_wield_requirements_are_unmet_is_never_taken_up() {
    let unmet = |f: &mut Fight| {
        f.field
            .weapons
            .iter_mut()
            .find(|w| w.id == AXE)
            .expect("axe")
            .unmet = Some("it needs 300 Heavy Weapons.".into());
    };
    let mut named = rule("Drudge Skulker", 1);
    named.weapon = WeaponChoice::Named("Fire Axe".into());
    let mut f = Fight::new(rules(vec![named]), vec![monster(1, "Drudge Skulker", 3.0)]);
    unmet(&mut f);
    f.tough(1, 100_000);
    on(&mut f);
    f.run(20);
    assert!(!f.commands().contains(&Command::Wield(AXE)));
    assert!(logged(
        &f,
        "The Fire Axe is not taken up: it needs 300 Heavy Weapons."
    ));
    // Nor by Auto, where it would be best.
    let mut auto = rule("Drudge Skulker", 1);
    auto.weapon = WeaponChoice::Auto;
    let mut g = Fight::new(rules(vec![auto]), vec![monster(1, "Drudge Skulker", 3.0)]);
    unmet(&mut g);
    let shares = Shares::default();
    shares.set(&[(DamageType::Slash, 0.5), (DamageType::Fire, 1.5)]);
    g.handle.set_weaknesses(Box::new(shares));
    g.tough(1, 100_000);
    on(&mut g);
    g.run(20);
    assert!(!g.commands().contains(&Command::Wield(AXE)));
}

#[test]
fn auto_keeps_to_the_main_kind_so_an_archer_is_not_made_a_swordsman() {
    let mut auto = rule("Drudge Skulker", 1);
    auto.weapon = WeaponChoice::Auto;
    let mut f = Fight::new(rules(vec![auto]), vec![monster(1, "Drudge Skulker", 12.0)]);
    for w in &mut f.field.weapons {
        w.held = w.id == BOW;
    }
    let shares = Shares::default();
    shares.set(&[
        (DamageType::Slash, 2.0),
        (DamageType::Fire, 2.0),
        (DamageType::Pierce, 0.5),
    ]);
    f.handle.set_weaknesses(Box::new(shares));
    f.tough(1, 100_000);
    on(&mut f);
    f.run(20);
    let cmds = f.commands();
    assert!(
        !cmds.contains(&Command::Wield(SWORD)) && !cmds.contains(&Command::Wield(AXE)),
        "{cmds:?}"
    );
    assert!(cmds
        .iter()
        .any(|c| matches!(c, Command::Attack { target: 1, .. })));
}

#[test]
fn a_slayer_of_the_monsters_kind_comes_before_the_table() {
    const OLTHOI: u32 = 31;
    let slayer = |f: &mut Fight, kind: u32| {
        f.field
            .weapons
            .iter_mut()
            .find(|w| w.id == AXE)
            .expect("axe")
            .slayer = Some((kind, Some(1.5)));
        f.field.monsters[0].species = Some(OLTHOI);
    };
    let mut f = Fight::new(rules(vec![]), vec![monster(1, "Olthoi Soldier", 3.0)]);
    slayer(&mut f, OLTHOI);
    on(&mut f);
    f.run(10);
    assert_eq!(f.commands().first(), Some(&Command::Wield(AXE)));
    // An Auto rule whose table favours the sword still takes the slayer.
    let mut auto = rule("Olthoi Soldier", 1);
    auto.weapon = WeaponChoice::Auto;
    let mut g = Fight::new(rules(vec![auto]), vec![monster(1, "Olthoi Soldier", 3.0)]);
    slayer(&mut g, OLTHOI);
    let shares = Shares::default();
    shares.set(&[(DamageType::Slash, 2.0), (DamageType::Fire, 0.5)]);
    g.handle.set_weaknesses(Box::new(shares));
    on(&mut g);
    g.run(10);
    assert_eq!(g.commands().first(), Some(&Command::Wield(AXE)));
    // A slayer of another kind is no slayer here.
    let mut h = Fight::new(rules(vec![]), vec![monster(1, "Olthoi Soldier", 3.0)]);
    slayer(&mut h, 7);
    on(&mut h);
    h.run(10);
    assert!(!h.commands().contains(&Command::Wield(AXE)));
}

#[test]
fn a_monster_nothing_reaches_is_left_soon_though_each_swing_takes_two_seconds() {
    // The server answers a swing only as it ends, about 2.1 seconds after it went.
    let mut f = Fight::new(
        rules(vec![]),
        vec![
            monster(1, "Drudge Skulker", 3.0),
            monster(2, "Drudge Skulker", 9.0),
        ],
    );
    f.ghosts = vec![1];
    f.serving = false;
    on(&mut f);
    let mut first_swing = None;
    let mut left = None;
    for tick in 0..80 {
        f.after(0.1);
        let swung = f
            .commands()
            .iter()
            .any(|c| matches!(c, Command::Attack { .. }));
        if swung && first_swing.is_none() {
            first_swing = Some(tick);
        }
        // Until the first swing everything is answered at once; then each swing as it ends.
        if !swung || first_swing.is_some_and(|t| (tick - t) % 21 == 20) {
            f.serve();
        }
        if left.is_none() && logged(&f, "nothing sent at it hit it") {
            left = Some(tick);
        }
    }
    let took = left.expect("left") - first_swing.expect("swung");
    assert!(
        took <= 45,
        "left {took} tenths of a second after the first swing"
    );
}
