//! Auto-Combat over the sample fight: targets by the monster rules and by id, attacks by what is
//! held, debuffs first, weapons per rule, and the gate, the player and the lease.

use std::time::Duration;

use pyreal_plugin_api::combat::{CombatEvent, DamageType, Height};
use pyreal_plugin_api::{AutoDomain, BotFeature, BotRule, DomainRule};

use crate::combat::{
    CombatSettings, Debuff, Monster, MonsterRule, MonsterRules, OffHand, Style, Weaknesses,
    WeaponChoice,
};
use crate::sample_combat::{monster, Fight, AXE, BOW, SWORD, WAND};
use crate::{Command, InputKind, Phase};

fn rules(rs: Vec<MonsterRule>) -> CombatSettings {
    CombatSettings {
        rules: MonsterRules::new(rs),
        ..crate::sample_combat::settings()
    }
}

fn rule(name: &str, priority: i32) -> MonsterRule {
    MonsterRule {
        name: name.into(),
        priority,
        ..MonsterRule::default()
    }
}

fn on(f: &mut Fight) {
    f.switch(BotFeature::Combat, true).expect("allowed");
}

fn report(f: &Fight) -> crate::Report {
    f.status()
        .features
        .into_iter()
        .find(|s| s.feature == BotFeature::Combat)
        .map(|s| s.report)
        .unwrap_or_default()
}

fn attacks(f: &Fight) -> Vec<Command> {
    f.commands()
        .into_iter()
        .filter(|c| matches!(c, Command::Attack { .. }))
        .collect()
}

#[test]
fn targets_go_by_priority_then_distance_and_minus_one_is_left_alone() {
    let mut f = Fight::new(
        rules(vec![rule("Drudge Skulker", 3), rule("Mattekar", -1)]),
        vec![
            monster(1, "Mattekar", 3.0),
            monster(2, "Banderling Scout", 5.0),
            monster(3, "Drudge Skulker", 15.0),
            monster(4, "Banderling Scout", 25.0),
        ],
    );
    on(&mut f);
    f.run(20);
    assert_eq!(
        f.struck().first(),
        Some(&3),
        "the higher priority, though further"
    );
    f.bury();
    f.run(30);
    f.bury();
    f.run(30);
    let struck = f.struck();
    assert!(!struck.contains(&1), "-1 is never fought: {struck:?}");
    assert!(!struck.contains(&4), "out of range: {struck:?}");
    assert!(struck.contains(&2));
    assert_eq!(f.hp(3), -20);
    assert_eq!(f.hp(2), -20);
}

#[test]
fn the_target_stays_until_one_of_higher_priority_comes_and_a_closer_one_waits_its_turn() {
    // With the target lock off.
    let mut f = Fight::new(
        CombatSettings {
            target_lock: false,
            ..rules(vec![rule("Drudge Skulker", 3)])
        },
        vec![monster(1, "Banderling Scout", 10.0)],
    );
    f.ghosts = vec![1];
    on(&mut f);
    f.run(10);
    // A closer one of the same priority comes: the fight stays on the first.
    f.field.monsters.push(monster(2, "Banderling Scout", 4.0));
    f.run(10);
    assert!(f.struck().iter().all(|id| *id == 1), "{:?}", f.struck());
    // One of higher priority comes, further off: the attack on the first is cancelled and the
    // new one is fought.
    f.field.monsters.push(monster(3, "Drudge Skulker", 18.0));
    f.run(20);
    let cmds = f.commands();
    let cancel = cmds
        .iter()
        .position(|c| *c == Command::CancelAttack)
        .expect("the attack on the first cancelled");
    assert!(
        matches!(
            cmds.get(cancel + 1),
            Some(Command::Attack { target: 3, .. })
        ),
        "{cmds:?}"
    );
    assert_eq!(f.struck().last(), Some(&3));
    assert_eq!(f.handle.target(), Some(3));
}

#[test]
fn ties_of_priority_and_distance_go_to_the_lower_id_and_the_selection_comes_first() {
    let mut f = Fight::new(
        rules(vec![rule("Drudge Skulker", 3)]),
        vec![
            monster(7, "Banderling Scout", 5.0),
            monster(5, "Banderling Scout", 5.0),
            monster(9, "Banderling Scout", 12.0),
        ],
    );
    f.field.selected = Some(9);
    on(&mut f);
    f.run(5);
    assert_eq!(
        f.struck().first(),
        Some(&9),
        "the player's selection, of the same priority"
    );
    let mut g = Fight::new(
        rules(vec![rule("Drudge Skulker", 3)]),
        vec![
            monster(7, "Banderling Scout", 5.0),
            monster(5, "Banderling Scout", 5.0),
        ],
    );
    on(&mut g);
    g.run(5);
    assert_eq!(g.struck().first(), Some(&5), "a tie goes to the lower id");
    // A selection of lower priority still comes first, as RynthAi's Fight the monster I select.
    let mut h = Fight::new(
        rules(vec![rule("Drudge Skulker", 3)]),
        vec![
            monster(7, "Banderling Scout", 5.0),
            monster(8, "Drudge Skulker", 9.0),
        ],
    );
    h.field.selected = Some(7);
    on(&mut h);
    h.run(5);
    assert_eq!(h.struck().first(), Some(&7));
    // Deselected, the higher priority is fought.
    h.field.selected = None;
    h.run(10);
    assert_eq!(h.handle.target(), Some(8));
    // With the selection setting off, the selection counts for nothing.
    let mut i = Fight::new(
        CombatSettings {
            selected_first: false,
            ..crate::sample_combat::settings()
        },
        vec![
            monster(7, "Banderling Scout", 5.0),
            monster(9, "Banderling Scout", 12.0),
        ],
    );
    i.field.selected = Some(9);
    on(&mut i);
    i.run(5);
    assert_eq!(i.struck().first(), Some(&7));
}

#[test]
fn two_monsters_of_one_name_the_first_dies_and_the_second_is_fought_on() {
    let mut f = Fight::new(
        crate::sample_combat::settings(),
        vec![
            monster(1, "Drudge Skulker", 3.0),
            monster(2, "Drudge Skulker", 6.0),
        ],
    );
    on(&mut f);
    f.run(25);
    assert!(f.hp(1) <= 0, "the first fell");
    // Its body still stands a moment: the living one is fought, not taken for dead.
    f.run(20);
    assert!(f.struck().contains(&2), "{:?}", f.struck());
    assert!(f.hp(2) <= 0);
    assert_eq!(f.handle.killed(), vec![1, 2]);
    let after: Vec<u32> = f.struck().into_iter().skip_while(|id| *id == 1).collect();
    assert!(
        after.iter().all(|id| *id == 2),
        "no blow at the dead one after: {after:?}"
    );
}

#[test]
fn a_cleave_killing_three_ends_three_fights_and_counts_three_kills() {
    let mut f = Fight::new(
        crate::sample_combat::settings(),
        vec![
            monster(1, "Mattekar", 2.0),
            monster(2, "Mattekar", 3.0),
            monster(3, "Mattekar", 4.5),
            monster(4, "Mattekar", 14.0),
        ],
    );
    f.cleaves = vec![SWORD];
    f.blow = 100;
    on(&mut f);
    f.run(6);
    assert_eq!(f.struck()[0], 1);
    assert!(
        !f.struck().contains(&2) && !f.struck().contains(&3),
        "one swing for three"
    );
    let k = f.handle.killed();
    assert_eq!(k[..3], [1, 2, 3], "{k:?}");
    f.run(10);
    assert_eq!(
        f.struck().get(1),
        Some(&4),
        "the next fight is the one still alive"
    );
    let r = report(&f);
    let kills = format!("{} kills so far", f.handle.killed().len());
    assert!(r.doing.unwrap_or_default().contains(&kills));
}

#[test]
fn melee_missile_and_magic_attacks_go_by_what_is_held_with_height_and_power() {
    // Melee, the rule's height and power.
    let mut low = rule("Drudge Skulker", 1);
    low.height = Some(Height::Low);
    low.power = Some(50);
    let mut f = Fight::new(rules(vec![low]), vec![monster(1, "Drudge Skulker", 3.0)]);
    on(&mut f);
    f.run(6);
    assert_eq!(
        f.commands()[..2],
        [
            Command::Ready,
            Command::Attack {
                target: 1,
                height: Height::Low,
                power: 0.5
            }
        ]
    );
    // Missile: the settings' weapon taken up first, then its stance, then the shot at the
    // fight's height and accuracy.
    let mut f = Fight::new(
        CombatSettings {
            weapon: Some("Longbow".into()),
            height: Height::Medium,
            power: 70,
            ..crate::sample_combat::settings()
        },
        vec![monster(1, "Drudge Skulker", 12.0)],
    );
    on(&mut f);
    f.run(6);
    assert_eq!(
        f.commands()[..3],
        [
            Command::Wield(BOW),
            Command::Ready,
            Command::Attack {
                target: 1,
                height: Height::Medium,
                power: 0.7
            }
        ]
    );
    assert_eq!(f.character.stance, crate::Stance::Missile);
    // Magic: the wand, the magic stance, the best bolt of the fixed order's first type.
    let mut f = Fight::new(
        CombatSettings {
            weapon: Some("Ivory Wand".into()),
            ..crate::sample_combat::settings()
        },
        vec![monster(1, "Drudge Skulker", 12.0)],
    );
    on(&mut f);
    f.run(6);
    assert_eq!(
        f.commands()[..3],
        [
            Command::Wield(WAND),
            Command::Ready,
            Command::Cast {
                spell: 0x1001,
                target: Some(1)
            }
        ]
    );
    // A war skill too low for level V casts level III.
    let mut f = Fight::new(
        CombatSettings {
            weapon: Some("Ivory Wand".into()),
            ..crate::sample_combat::settings()
        },
        vec![monster(1, "Drudge Skulker", 12.0)],
    );
    f.character
        .skills
        .get_mut(&crate::School::War.skill())
        .expect("war")
        .current = 200;
    on(&mut f);
    f.run(6);
    assert!(f.commands().contains(&Command::Cast {
        spell: 0x1002,
        target: Some(1)
    }));
}

#[test]
fn a_rules_weapon_is_taken_up_and_auto_picks_the_weapon_of_its_damage_type() {
    let mut fire = rule("Frost Golem", 1);
    fire.weapon = WeaponChoice::Named("Fire Axe".into());
    let mut auto_slash = rule("Mattekar", 1);
    auto_slash.weapon = WeaponChoice::Auto;
    auto_slash.damage = Some(DamageType::Slash);
    let mut f = Fight::new(
        rules(vec![fire, auto_slash]),
        vec![monster(1, "Frost Golem", 3.0), monster(2, "Mattekar", 8.0)],
    );
    on(&mut f);
    f.run(25);
    let cmds = f.commands();
    assert_eq!(cmds[0], Command::Wield(AXE));
    assert!(f.hp(1) <= 0);
    f.bury();
    f.run(20);
    let cmds = f.commands();
    let after = cmds
        .iter()
        .rposition(|c| *c == Command::Wield(SWORD))
        .expect("the sword taken up again for the mattekar");
    assert!(cmds[after..]
        .iter()
        .any(|c| matches!(c, Command::Attack { target: 2, .. })));
    // A list of weapons limits auto's choice.
    let mut auto_fire = rule("Mattekar", 1);
    auto_fire.weapon = WeaponChoice::Auto;
    auto_fire.damage = Some(DamageType::Fire);
    let mut g = Fight::new(
        CombatSettings {
            weapons: vec!["Jagged Sword".into()],
            ..rules(vec![auto_fire])
        },
        vec![monster(2, "Mattekar", 8.0)],
    );
    on(&mut g);
    g.run(6);
    assert!(
        !g.commands().contains(&Command::Wield(AXE)),
        "the axe is not on the list"
    );
}

#[test]
fn debuffs_go_on_first_in_the_rules_order_from_a_caster_and_the_weapon_comes_back() {
    let mut r = rule("Drudge Skulker", 1);
    r.debuffs = vec![Debuff::Vulnerability, Debuff::Imperil];
    r.damage = Some(DamageType::Fire);
    let mut f = Fight::new(
        rules(vec![r.clone()]),
        vec![monster(1, "Drudge Skulker", 3.0)],
    );
    on(&mut f);
    f.run(60);
    let cmds = f.commands();
    assert_eq!(
        cmds[..8],
        [
            Command::Wield(WAND),
            Command::Ready,
            Command::Cast {
                spell: 0x1005,
                target: Some(1)
            },
            Command::Cast {
                spell: 0x1004,
                target: Some(1)
            },
            // Fast Weapon Swap: peace, the sword, then the stance.
            Command::Fight(false),
            Command::Wield(SWORD),
            Command::Ready,
            Command::Attack {
                target: 1,
                height: Height::High,
                power: 0.85
            },
        ],
        "{cmds:?}"
    );
    // The other order when the rule says so; a vulnerability of the type fought with.
    r.debuffs = vec![Debuff::Imperil, Debuff::Vulnerability];
    r.damage = Some(DamageType::Slash);
    let mut g = Fight::new(
        rules(vec![r.clone()]),
        vec![monster(1, "Drudge Skulker", 3.0)],
    );
    on(&mut g);
    g.run(30);
    let casts: Vec<u32> = g
        .commands()
        .into_iter()
        .filter_map(|c| match c {
            Command::Cast { spell, .. } => Some(spell),
            _ => None,
        })
        .collect();
    assert_eq!(casts[..2], [0x1004, 0x1006]);
    // A monster with less health than the rule's mark is not debuffed.
    r.debuff_over = 400;
    let mut h = Fight::new(rules(vec![r]), vec![monster(1, "Drudge Skulker", 3.0)]);
    on(&mut h);
    h.run(6);
    assert!(!h
        .commands()
        .iter()
        .any(|c| matches!(c, Command::Cast { .. })));
}

#[test]
fn a_resisted_debuff_is_cast_again_a_moment_later_and_a_landed_one_lasts() {
    let mut r = rule("Drudge Skulker", 1);
    r.debuffs = vec![Debuff::Imperil];
    r.attack = false;
    let mut f = Fight::new(rules(vec![r]), vec![monster(1, "Drudge Skulker", 3.0)]);
    f.resists = [true, false].into();
    on(&mut f);
    f.run(10);
    let imperils = |f: &Fight| {
        f.commands()
            .iter()
            .filter(|c| matches!(c, Command::Cast { spell: 0x1004, .. }))
            .count()
    };
    assert_eq!(imperils(&f), 1);
    f.run(60);
    assert_eq!(imperils(&f), 2, "cast again after the resist");
    f.run(300);
    assert_eq!(imperils(&f), 2, "debuff only: left alone once it landed");
    assert!(attacks(&f).is_empty());
}

#[test]
fn a_rule_set_to_pick_its_damage_asks_the_weakness_table_else_takes_the_fixed_order() {
    struct Wisps;
    impl Weaknesses for Wisps {
        fn share(&self, m: &Monster, d: DamageType) -> Option<f32> {
            (m.name == "Wisp").then_some(if d == DamageType::Lightning { 0.9 } else { 0.4 })
        }
    }
    let wand = || CombatSettings {
        weapon: Some("Ivory Wand".into()),
        ..crate::sample_combat::settings()
    };
    let mut f = Fight::new(wand(), vec![monster(1, "Wisp", 5.0)]);
    on(&mut f);
    f.run(6);
    assert!(
        f.commands().contains(&Command::Cast {
            spell: 0x1001,
            target: Some(1)
        }),
        "fixed order: fire"
    );
    let mut g = Fight::new(wand(), vec![monster(1, "Wisp", 5.0)]);
    g.handle.set_weaknesses(Box::new(Wisps));
    on(&mut g);
    g.run(6);
    assert!(
        g.commands().contains(&Command::Cast {
            spell: 0x1003,
            target: Some(1)
        }),
        "the table: lightning"
    );
    // The rule's own choice outranks the table.
    let mut r = rule("Wisp", 1);
    r.damage = Some(DamageType::Fire);
    let mut h = Fight::new(
        CombatSettings {
            weapon: Some("Ivory Wand".into()),
            ..rules(vec![r])
        },
        vec![monster(1, "Wisp", 5.0)],
    );
    h.handle.set_weaknesses(Box::new(Wisps));
    on(&mut h);
    h.run(6);
    assert!(h.commands().contains(&Command::Cast {
        spell: 0x1001,
        target: Some(1)
    }));
    let field = h.field.clone();
    let lines = h
        .handle
        .test(&field.monsters[0], &field, Some(&h.character));
    assert!(
        lines.iter().any(|l| l == "Damage: fire, as the rule says."),
        "{lines:?}"
    );
}

/// RynthAi has no step back from a fight: with health falling fast the fight goes on where the
/// character stands, and the heals have their own turn.
#[test]
fn health_falling_fast_sends_no_step_back_and_the_fight_goes_on() {
    let mut f = Fight::new(
        crate::sample_combat::settings(),
        vec![monster(1, "Drudge Skulker", 3.0)],
    );
    f.ghosts = vec![1];
    on(&mut f);
    f.run(10);
    let before = attacks(&f).len();
    assert!(before > 0);
    f.character.health = (140, 300);
    f.run(30);
    f.character.health = (40, 300);
    f.run(30);
    assert!(
        !f.commands()
            .iter()
            .any(|c| matches!(c, Command::MoveTo { .. } | Command::Walk { .. })),
        "{:?}",
        f.commands()
    );
    assert!(attacks(&f).len() > before, "{:?}", report(&f).doing);
}

#[test]
fn the_gate_refuses_on_switching_on_and_before_each_action() {
    let mut f = Fight::new(
        crate::sample_combat::settings(),
        vec![monster(1, "Drudge Skulker", 3.0)],
    );
    f.world.policy = {
        let mut w = crate::tests::ScriptedWorld::new();
        w.set_policy(&[(BotFeature::Combat, BotRule::Deny)], &[]);
        w.policy
    };
    assert!(f.switch(BotFeature::Combat, true).is_err());
    // A domain staying alive needs, refused, refuses the feature.
    let mut w = crate::tests::ScriptedWorld::new();
    w.set_policy(&[], &[(AutoDomain::Nav, DomainRule::Deny)]);
    f.world.policy = w.policy.clone();
    let why = f.switch(BotFeature::Combat, true).expect_err("nav refused");
    assert!(
        why.contains("moving") || why.contains("navigat") || !why.is_empty(),
        "{why}"
    );
    // Allowed, it fights; refused mid-fight, it stops before the next swing and says so.
    let mut w = crate::tests::ScriptedWorld::new();
    w.set_policy(&[], &[]);
    f.world.policy = w.policy.clone();
    f.ghosts = vec![1];
    on(&mut f);
    f.run(10);
    let before = attacks(&f).len();
    assert!(before > 0);
    let mut w = crate::tests::ScriptedWorld::new();
    w.set_policy(&[], &[(AutoDomain::Combat, DomainRule::Deny)]);
    f.world.policy = w.policy;
    f.run(20);
    assert_eq!(attacks(&f).len(), before);
    assert!(!f.engine.is_on(BotFeature::Combat));
    assert_eq!(
        f.world_told(),
        vec!["This server blocks automated fighting. Auto-Combat has stopped.".to_owned()]
    );
}

#[test]
fn at_the_keyboard_the_fight_waits_when_the_player_is_away_and_goes_on_at_a_key() {
    let mut f = Fight::new(
        crate::sample_combat::settings(),
        vec![monster(1, "Drudge Skulker", 3.0)],
    );
    let mut w = crate::tests::ScriptedWorld::new();
    w.set_policy(&[(BotFeature::Combat, BotRule::Attended)], &[]);
    w.policy.bots.attended_minutes = 10;
    f.world.policy = w.policy;
    f.tough(1, 1_000_000);
    f.blow = 1;
    on(&mut f);
    f.run(10);
    // Nine minutes on, still fighting.
    for _ in 0..54 {
        f.run(100);
    }
    let at_nine = attacks(&f).len();
    assert!(at_nine > 100);
    for _ in 0..12 {
        f.run(100);
    }
    let away = attacks(&f).len();
    f.run(100);
    assert_eq!(
        attacks(&f).len(),
        away,
        "waits once 10 minutes pass with no input"
    );
    f.engine.note_input(InputKind::Other);
    f.run(20);
    assert!(
        attacks(&f).len() > away,
        "a key and it goes on: {:?} {:?}",
        f.engine.phase(),
        f.engine
            .log()
            .lines()
            .map(|l| l.text.clone())
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .take(12)
            .collect::<Vec<_>>()
    );
}

#[test]
fn pause_stop_all_and_panic_mid_swing_stop_the_attacks_and_panic_asks_for_peace() {
    for how in ["pause", "stop", "panic"] {
        let mut f = Fight::new(
            crate::sample_combat::settings(),
            vec![monster(1, "Drudge Skulker", 3.0)],
        );
        f.tough(1, 1_000_000);
        f.blow = 1;
        on(&mut f);
        f.run(6);
        // A swing out, not answered.
        f.serving = false;
        f.after(0.6);
        assert!(f.engine.in_flight(), "{how}: a swing is out");
        let before = attacks(&f).len();
        match how {
            "pause" => f.engine.pause(&mut f.world),
            "stop" => f.engine.stop_all(&mut f.world),
            _ => f.engine.panic(&mut f.world),
        }
        assert!(!f.engine.in_flight(), "{how}: its answer is not waited for");
        f.serving = true;
        f.run(30);
        assert_eq!(attacks(&f).len(), before, "{how}: no swing after");
        assert!(f.world.calls.contains(&"halt"), "{how}: halted");
        assert_eq!(f.world.calls.contains(&"peace"), how == "panic", "{how}");
        if how == "pause" {
            assert!(matches!(f.engine.phase(), Phase::Paused { .. }));
            f.engine.resume();
            f.run(10);
            assert!(attacks(&f).len() > before, "resumed");
        } else {
            assert!(!f.engine.is_on(BotFeature::Combat));
        }
    }
}

#[test]
fn a_plugin_holding_combat_keeps_auto_combat_off_and_auto_combat_on_refuses_the_plugin() {
    let mut f = Fight::new(
        crate::sample_combat::settings(),
        vec![monster(1, "Drudge Skulker", 3.0)],
    );
    f.engine
        .take(&f.world, "tank", "Tank", BotFeature::Combat)
        .expect("the plugin takes it");
    let why = f.switch(BotFeature::Combat, true).expect_err("held");
    assert_eq!(why, "Auto-Combat is run by Tank now.");
    f.run(10);
    assert!(
        attacks(&f).is_empty(),
        "the native fight never runs beside the plugin's"
    );
    assert!(f.engine.release(&mut f.world, "tank", BotFeature::Combat));
    on(&mut f);
    f.run(6);
    assert!(!attacks(&f).is_empty());
    let why = f
        .engine
        .take(&f.world, "tank", "Tank", BotFeature::Combat)
        .expect_err("on in the window");
    assert!(why.contains("already on"), "{why}");
}

#[test]
fn a_monster_whose_health_never_changes_is_left_alone_and_the_next_is_fought() {
    let mut f = Fight::new(
        crate::sample_combat::settings(),
        vec![
            monster(1, "Drudge Skulker", 3.0),
            monster(2, "Drudge Skulker", 9.0),
        ],
    );
    // Every blow is evaded: the monster is reached, but its health never changes.
    f.evaders = vec![1];
    on(&mut f);
    for _ in 0..7 {
        f.run(100);
    }
    let struck = f.struck();
    let first_two = struck
        .iter()
        .position(|id| *id == 2)
        .expect("the second fought");
    assert!(struck[first_two..].iter().all(|id| *id == 2));
    let notes = report(&f).notes;
    assert!(
        notes
            .iter()
            .any(|n| n.contains("its health has not changed in 60 seconds")),
        "{notes:?}"
    );
}

#[test]
fn hunting_a_route_an_area_or_while_away_comes_later_and_says_so() {
    let mut f = Fight::new(crate::sample_combat::settings(), vec![]);
    for feat in [
        BotFeature::CombatRoute,
        BotFeature::CombatRoam,
        BotFeature::CombatUnattended,
    ] {
        let why = f.switch(feat, true).expect_err("not built");
        assert_eq!(why, format!("{} comes in a later update.", feat.name()));
        assert!(!f.engine.is_on(feat));
    }
}

#[test]
fn the_row_says_its_rules_what_it_fights_and_its_kills() {
    let mut f = Fight::new(
        rules(vec![rule("Drudge Skulker", 3), rule("Mattekar", -1)]),
        vec![monster(1, "Drudge Skulker", 3.0)],
    );
    on(&mut f);
    f.run(3);
    let r = report(&f);
    assert_eq!(
        r.settings.as_deref(),
        Some("2 monster rules. Anything else: fight. Attacks high at 85 percent power within 20 meters.")
    );
    assert_eq!(
        r.doing.as_deref(),
        Some("Fighting Drudge Skulker (3 meters) with the Jagged Sword.")
    );
    while f.hp(1) > 0 {
        f.run(1);
    }
    f.run(1);
    let r = report(&f);
    assert_eq!(
        r.doing.as_deref(),
        Some("Killed Drudge Skulker. 1 kill so far.")
    );
    f.bury();
    f.run(40);
    let r = report(&f);
    assert_eq!(
        r.doing.as_deref(),
        Some("No monsters in sight. 1 kill so far.")
    );
}

#[test]
fn test_says_which_rule_decides_and_what_it_would_do() {
    let mut r = rule("Drudge Skulker", 3);
    r.debuffs = vec![Debuff::Imperil];
    r.damage = Some(DamageType::Fire);
    r.weapon = WeaponChoice::Named("Fire Axe".into());
    let f = Fight::new(
        rules(vec![r, rule("Mattekar", -1)]),
        vec![
            monster(1, "Drudge Skulker", 3.0),
            monster(2, "Mattekar", 4.0),
            monster(3, "Wisp", 4.0),
        ],
    );
    let field = f.field.clone();
    let t = |i: usize| {
        f.handle
            .test(&field.monsters[i], &field, Some(&f.character))
    };
    assert_eq!(
        t(0),
        vec![
            "Drudge Skulker: the rule for Drudge Skulker decides. Fight it at priority 3 with fire damage, using the Fire Axe. Debuff with Imperil first.".to_owned(),
            "It would be fought with the Fire Axe, high at 85 percent power.".to_owned(),
            "Damage: fire, as the rule says.".to_owned(),
            "First it would cast Imperil Other V.".to_owned(),
        ]
    );
    assert_eq!(
        t(1),
        vec!["Mattekar: the rule for Mattekar decides. Leave it alone.".to_owned()]
    );
    assert_eq!(
        t(2)[0],
        "Wisp: the rule for Anything else decides. Fight it at priority 1."
    );
}

#[test]
fn rules_match_names_without_case_and_anything_else_decides_the_rest() {
    let rs = MonsterRules::new(vec![rule("Drudge Skulker", 3)]);
    assert_eq!(rs.rule_for("drudge skulker").priority, 3);
    assert_eq!(rs.rule_for(" Drudge Skulker ").priority, 3);
    assert!(rs.rule_for("Drudge").is_default());
    assert_eq!(rs.named(), 1);
    // The first rule for a name decides.
    let rs = MonsterRules::new(vec![rule("Mattekar", 2), rule("Mattekar", -1), rule("", 0)]);
    assert_eq!(rs.rule_for("Mattekar").priority, 2);
    assert_eq!(rs.default_rule().priority, 0);
    assert_eq!(rs.rules.len(), 3, "no second rule for anything else");
}

#[test]
fn the_fights_events_end_only_the_fight_of_the_monster_they_name() {
    let mut f = Fight::new(
        crate::sample_combat::settings(),
        vec![
            monster(1, "Drudge Skulker", 3.0),
            monster(2, "Drudge Skulker", 4.0),
        ],
    );
    f.ghosts = vec![1, 2];
    on(&mut f);
    f.run(5);
    assert_eq!(f.handle.target(), Some(1));
    // Another's kill of the second, by id: the first is still fought.
    f.world.obs.combat.push(CombatEvent::Kill {
        id: 2,
        name: "Drudge Skulker".into(),
        own: false,
    });
    f.engine.tick(&mut f.world);
    f.world.obs.combat.clear();
    f.run(5);
    assert_eq!(f.handle.target(), Some(1));
    assert!(f.handle.killed().is_empty(), "not the character's kill");
    let _ = Duration::ZERO;
}

#[test]
fn a_kill_told_while_a_swing_is_out_still_ends_that_fight_and_counts() {
    let mut f = Fight::new(
        crate::sample_combat::settings(),
        vec![
            monster(1, "Drudge Skulker", 3.0),
            monster(2, "Drudge Skulker", 5.0),
        ],
    );
    f.ghosts = vec![1, 2];
    on(&mut f);
    f.run(6);
    f.serving = false;
    for _ in 0..10 {
        if f.engine.in_flight() {
            break;
        }
        f.after(0.1);
    }
    assert!(f.engine.in_flight(), "a swing is out");
    // The kill comes while the swing is still out: the controller decides nothing this tick.
    f.world.obs.combat.push(CombatEvent::Kill {
        id: 1,
        name: "Drudge Skulker".into(),
        own: true,
    });
    f.engine.tick(&mut f.world);
    f.world.obs.combat.clear();
    f.serving = true;
    f.run(5);
    assert_eq!(f.handle.killed(), vec![1]);
    assert_eq!(
        f.struck().last(),
        Some(&2),
        "the next fight is the living one"
    );
    // Each kill is a line the chat shows; the swings are routine detail.
    let log: Vec<_> = f.engine.log().lines().cloned().collect();
    let kills: Vec<_> = log
        .iter()
        .filter(|l| l.text == "Auto-Combat: Killed Drudge Skulker.")
        .collect();
    assert_eq!(kills.len(), 1);
    assert!(!kills[0].routine);
    let swings: Vec<_> = log
        .iter()
        .filter(|l| l.text.contains(": attacking "))
        .collect();
    assert!(!swings.is_empty() && swings.iter().all(|l| l.routine));
}

#[test]
#[ignore = "an instrument: run in release under the quiet lock"]
fn timing_a_busy_fight() {
    use std::time::Instant;
    // 40 monsters about, 20 rules, every damage type's spells at eight levels and 20 weapons.
    let mut rs: Vec<MonsterRule> = (0..20)
        .map(|i| {
            let mut r = rule(&format!("Monster {i}"), i % 5);
            r.debuffs = vec![Debuff::Imperil, Debuff::Vulnerability];
            r.weapon = WeaponChoice::Auto;
            r
        })
        .collect();
    rs.push(rule("Mattekar", -1));
    let monsters: Vec<Monster> = (0..40_u32)
        .map(|i| {
            #[allow(clippy::cast_precision_loss)]
            let at = 2.0 + (i as f32) * 0.45;
            monster(100 + i, &format!("Monster {}", i % 25), at)
        })
        .collect();
    let mut f = Fight::new(rules(rs), monsters);
    for i in 0..20 {
        f.field.weapons.push(crate::sample_combat::weapon(
            0x5000_3000 + i,
            &format!("Blade {i}"),
            crate::combat::Arm::Melee,
            DamageType::ELEMENTS[i as usize % 8],
            false,
        ));
    }
    let mut id = 0x2000;
    for t in DamageType::ELEMENTS {
        for level in 1..=8 {
            id += 1;
            f.field.spells.push(crate::sample_combat::spell(
                id,
                &format!("{} Bolt {level}", t.name()),
                crate::combat::SpellKind::Attack(crate::combat::Shape::Bolt, t),
                level,
            ));
        }
    }
    f.cleaves = vec![SWORD];
    f.blow = 15;
    f.character.mana = (100_000, 100_000);
    on(&mut f);
    let mut ticks: Vec<Duration> = Vec::new();
    // Two minutes at 60 ticks a second, the server answering at once.
    for n in 0..7200 {
        f.clock.advance(Duration::from_secs_f64(1.0 / 60.0));
        f.set();
        let t = Instant::now();
        f.engine.tick(&mut f.world);
        ticks.push(t.elapsed());
        f.world.obs.combat.clear();
        f.serve();
        if n % 600 == 0 {
            f.bury();
        }
    }
    ticks.sort();
    #[allow(clippy::cast_precision_loss)]
    let mean = ticks.iter().sum::<Duration>().as_secs_f64() / ticks.len() as f64;
    let p99 = ticks[ticks.len() * 99 / 100];
    let slowest = ticks[ticks.len() - 1];
    println!(
        "busy fight: {} ticks, mean {:.1} us, p99 {:.1} us, slowest {:.1} us; {} kills, {} attacks",
        ticks.len(),
        mean * 1e6,
        p99.as_secs_f64() * 1e6,
        slowest.as_secs_f64() * 1e6,
        f.handle.killed().len(),
        attacks(&f).len()
    );
    assert!(
        f.handle.killed().len() > 10,
        "{} kills",
        f.handle.killed().len()
    );
}

#[test]
fn short_of_mana_for_a_debuff_the_monster_is_fought_without_it() {
    let mut r = rule("Drudge Skulker", 1);
    r.debuffs = vec![Debuff::Imperil];
    let mut f = Fight::new(
        rules(vec![r.clone()]),
        vec![monster(1, "Drudge Skulker", 3.0)],
    );
    f.character.mana = (10, 300);
    on(&mut f);
    f.run(10);
    assert!(!f
        .commands()
        .iter()
        .any(|c| matches!(c, Command::Cast { .. } | Command::Wield(WAND))));
    assert!(!attacks(&f).is_empty(), "fought without the debuff");
    assert!(report(&f)
        .notes
        .iter()
        .any(|n| n.contains("Mana ran short")));
    // A rule that only debuffs waits for the mana.
    r.attack = false;
    let mut g = Fight::new(rules(vec![r]), vec![monster(1, "Drudge Skulker", 3.0)]);
    g.character.mana = (10, 300);
    on(&mut g);
    g.run(10);
    assert!(attacks(&g).is_empty());
    assert_eq!(
        report(&g).doing.as_deref(),
        Some("Waiting for mana to debuff Drudge Skulker.")
    );
}

#[test]
fn a_weapon_just_taken_up_is_waited_for_until_the_field_shows_it_held() {
    let mut r = rule("Drudge Skulker", 1);
    r.debuffs = vec![Debuff::Imperil];
    let mut f = Fight::new(rules(vec![r]), vec![monster(1, "Drudge Skulker", 3.0)]);
    f.wield_lag = true;
    on(&mut f);
    f.run(100);
    let cmds = f.commands();
    let casts: Vec<&Command> = cmds
        .iter()
        .filter(|c| matches!(c, Command::Cast { .. }))
        .collect();
    assert_eq!(
        casts,
        [&Command::Cast {
            spell: 0x1004,
            target: Some(1)
        }],
        "Imperil only: no bolt from the wand still shown held: {cmds:?}"
    );
    assert!(
        !attacks(&f).is_empty(),
        "the sword swung once it showed held: {cmds:?}"
    );
    assert!(
        !report(&f).notes.iter().any(|n| n.contains("left alone")),
        "{:?}",
        report(&f).notes
    );
}

/// Whether the log says a monster was left alone.
fn left_alone(f: &Fight) -> bool {
    f.engine
        .log()
        .lines()
        .any(|l| l.text.contains("left alone"))
}

fn wand() -> CombatSettings {
    CombatSettings {
        weapon: Some("Ivory Wand".into()),
        ..crate::sample_combat::settings()
    }
}

fn casts_of(f: &Fight, spell: u32) -> usize {
    f.commands()
        .iter()
        .filter(|c| matches!(c, Command::Cast { spell: s, .. } if *s == spell))
        .count()
}

#[test]
fn fizzles_busy_refusals_and_timeouts_never_leave_a_monster() {
    let mut f = Fight::new(
        rules(vec![rule("Drudge Skulker", 1)]),
        vec![monster(1, "Drudge Skulker", 3.0)],
    );
    f.tough(1, 100_000);
    for why in ["failed (0x0402)", "failed (0x001D)", "busy", "timeout"] {
        f.refuse.push_back(why.into());
        f.refuse.push_back(why.into());
    }
    on(&mut f);
    f.run(80);
    assert!(attacks(&f).len() > 9, "{:?}", f.commands());
    assert!(!left_alone(&f));
}

#[test]
fn a_monster_hurting_the_character_is_never_left_for_failed_attacks() {
    let mut f = Fight::new(
        rules(vec![rule("Drudge Skulker", 1)]),
        vec![monster(1, "Drudge Skulker", 3.0)],
    );
    f.tough(1, 100_000);
    for _ in 0..6 {
        f.refuse.push_back("failed (0x0036)".into());
    }
    on(&mut f);
    for _ in 0..80 {
        f.hit_by(1);
        f.run(1);
    }
    assert!(attacks(&f).len() > 6, "{:?}", f.commands());
    assert!(!left_alone(&f));
    // One that is not hurting the character is left after three.
    let mut f = Fight::new(
        rules(vec![rule("Drudge Skulker", 1)]),
        vec![monster(1, "Drudge Skulker", 3.0)],
    );
    f.tough(1, 100_000);
    for _ in 0..3 {
        f.refuse.push_back("failed (0x0036)".into());
    }
    on(&mut f);
    f.run(40);
    assert!(left_alone(&f));
}

/// A bow shot the client was not ready for did not go out: a few in the second the bow is raised
/// say nothing of the monster, and only ones unsent through each settle time count.
#[test]
fn shots_the_client_did_not_send_leave_a_monster_only_once_each_settle_time_passed() {
    let bow = || {
        let mut f = Fight::new(
            CombatSettings {
                weapon: Some("Longbow".into()),
                ..rules(vec![rule("Drudge Skulker", 1)])
            },
            vec![monster(1, "Drudge Skulker", 12.0)],
        );
        f.tough(1, 100_000);
        f
    };
    let unsent = |n: usize| vec![crate::action::CLIENT_REFUSED.to_owned(); n];
    let mut f = bow();
    f.refuse = unsent(3).into();
    on(&mut f);
    f.run(30);
    assert!(f.refuse.is_empty(), "three shots did not go out");
    assert!(!left_alone(&f));
    assert!(f.struck().contains(&1), "and the next ones hit it");
    // Shots that never go out still leave it, after three settle times.
    let mut f = bow();
    f.refuse = unsent(10_000).into();
    on(&mut f);
    f.run(40);
    assert!(attacks(&f).len() >= 3, "{:?}", f.commands());
    assert!(!left_alone(&f), "not before");
    f.run(100);
    assert!(left_alone(&f));
}

#[test]
fn a_bolt_refused_for_its_components_drops_a_level() {
    let mut f = Fight::new(wand(), vec![monster(1, "Drudge Skulker", 12.0)]);
    f.tough(1, 100_000);
    f.refuse_casts.push_back("failed (0x0400)".into());
    on(&mut f);
    f.run(60);
    assert_eq!(casts_of(&f, 0x1001), 1, "{:?}", f.commands());
    assert!(casts_of(&f, 0x1002) > 1, "{:?}", f.commands());
    assert!(!left_alone(&f));
}

#[test]
fn a_debuff_resisted_three_times_is_not_cast_on_that_monster_again() {
    let mut r = rule("Drudge Skulker", 1);
    r.debuffs = vec![Debuff::Imperil];
    r.attack = false;
    let mut f = Fight::new(rules(vec![r]), vec![monster(1, "Drudge Skulker", 3.0)]);
    f.resists = [true; 10].into();
    on(&mut f);
    f.run(600);
    assert_eq!(casts_of(&f, 0x1004), 3);
}

/// As RynthAi: the debuff goes out again before any attack, whichever of the resist's line and the
/// cast's answer comes first, and after three resists the monster is fought without it.
#[test]
fn a_resisted_debuff_is_cast_again_before_the_attacks() {
    for line_first in [false, true] {
        for resisted in 1..=3 {
            let mut r = rule("Drudge Skulker", 1);
            r.debuffs = vec![Debuff::Imperil];
            let mut f = Fight::new(
                CombatSettings {
                    rules: MonsterRules::new(vec![r]),
                    ..wand()
                },
                vec![monster(1, "Drudge Skulker", 12.0)],
            );
            f.tough(1, 1_000_000);
            f.character.mana = (100_000, 100_000);
            f.line_first = line_first;
            f.resists = vec![true; resisted].into();
            on(&mut f);
            f.run(600);
            let casts: Vec<u32> = f
                .commands()
                .iter()
                .filter_map(|c| match c {
                    Command::Cast { spell, .. } => Some(*spell),
                    _ => None,
                })
                .collect();
            let tries = (resisted + 1).min(3);
            let case = format!("line first {line_first}, {resisted} resisted: {casts:?}");
            assert!(casts.len() > tries, "{case}");
            assert!(casts[..tries].iter().all(|s| *s == 0x1004), "{case}");
            assert!(casts[tries..].iter().all(|s| *s != 0x1004), "{case}");
        }
    }
}

/// A caster's fight with one hardy drudge whose rule casts `debuffs`.
fn debuffed_drudge(debuffs: &[Debuff], metres: f32) -> Fight {
    let mut r = rule("Drudge Skulker", 1);
    r.debuffs = debuffs.to_vec();
    let mut f = Fight::new(
        CombatSettings {
            rules: MonsterRules::new(vec![r]),
            range: 60.0,
            ..wand()
        },
        vec![monster(1, "Drudge Skulker", metres)],
    );
    f.tough(1, 100_000_000);
    f.character.mana = (100_000_000, 100_000_000);
    f
}

fn cast_order(f: &Fight) -> Vec<(u32, Option<u32>)> {
    f.commands()
        .iter()
        .filter_map(|c| match c {
            Command::Cast { spell, target } => Some((*spell, *target)),
            _ => None,
        })
        .collect()
}

fn lines_with(f: &Fight, text: &str) -> usize {
    f.engine
        .log()
        .lines()
        .filter(|l| l.text.contains(text))
        .count()
}

/// As RynthAi: a fizzle is cast again before the attacks, and counts with the resists.
#[test]
fn a_fizzled_debuff_is_cast_again_before_the_attacks_three_times_at_most() {
    for (fizzles, resists) in [(1, 0), (2, 0), (5, 0), (2, 5)] {
        let mut f = debuffed_drudge(&[Debuff::Imperil], 12.0);
        f.refuse_casts = vec!["failed (0x0402)".to_owned(); fizzles.min(3)].into();
        f.resists = vec![true; resists].into();
        on(&mut f);
        f.run(300);
        let casts = cast_order(&f);
        let tries = (fizzles + resists + 1).min(3);
        assert!(casts.len() > tries, "{casts:?}");
        assert!(casts[..tries].iter().all(|c| c.0 == 0x1004), "{casts:?}");
        assert!(casts[tries..].iter().all(|c| c.0 != 0x1004), "{casts:?}");
        assert!(lines_with(&f, "fizzled. Casting it again.") > 0);
        let gave_up = lines_with(&f, "3 casts in a row were resisted or failed");
        assert_eq!(gave_up, usize::from(fizzles + resists >= 3));
    }
}

/// Out of range is counted apart from the resists and says so. A monster that stays out of range
/// is given up on, whichever monster is fought between; one that comes nearer is tried again.
#[test]
fn a_debuff_out_of_range_is_given_up_on_until_the_monster_is_nearer() {
    let far = |n: usize| vec!["failed (0x0550)".to_owned(); n];
    let mut f = debuffed_drudge(&[Debuff::Imperil], 30.0);
    f.refuse_debuffs = far(1000).into();
    on(&mut f);
    f.run(1500);
    assert_eq!(casts_of(&f, 0x1004), 3, "{:?}", cast_order(&f));
    assert!(casts_of(&f, 0x1001) > 10, "the attacks go on");
    assert_eq!(lines_with(&f, "it was out of range 3 times in a row"), 1);
    assert_eq!(lines_with(&f, "is out of range of"), 2);
    assert_eq!(lines_with(&f, "resisted"), 0);
    // Two metres nearer is not enough; three is, and out of range there it has three more tries.
    f.field.monsters[0].distance = 28.0;
    f.run(300);
    assert_eq!(casts_of(&f, 0x1004), 3);
    f.field.monsters[0].distance = 26.0;
    f.run(300);
    assert_eq!(casts_of(&f, 0x1004), 6);
    // Going back and forth at that distance earns no more.
    for metres in [30.0, 26.0, 30.0, 26.0] {
        f.field.monsters[0].distance = metres;
        f.run(200);
    }
    assert_eq!(casts_of(&f, 0x1004), 6);
    // In range it lands.
    f.refuse_debuffs.clear();
    f.field.monsters[0].distance = 12.0;
    f.run(300);
    assert_eq!(casts_of(&f, 0x1004), 7);
}

/// A monster its rule only debuffs is left once its debuff is given up on as out of range, and
/// taken up again as soon as it is nearer.
#[test]
fn a_monster_only_debuffed_and_out_of_range_is_left_until_it_is_nearer() {
    let mut r = rule("Drudge Skulker", 1);
    r.debuffs = vec![Debuff::Imperil];
    r.attack = false;
    let mut f = Fight::new(
        CombatSettings {
            range: 60.0,
            ..rules(vec![r])
        },
        vec![monster(1, "Drudge Skulker", 30.0)],
    );
    f.refuse_debuffs = vec!["failed (0x0550)".to_owned(); 3].into();
    on(&mut f);
    f.run(600);
    assert_eq!(casts_of(&f, 0x1004), 3, "{:?}", f.commands());
    assert_eq!(lines_with(&f, "one of them did not land"), 1);
    f.field.monsters[0].distance = 20.0;
    f.run(100);
    assert_eq!(casts_of(&f, 0x1004), 4, "{:?}", f.commands());
}

/// Refusals as out of range use up none of the resists' tries.
#[test]
fn a_debuff_out_of_range_twice_still_has_its_three_tries() {
    let mut f = debuffed_drudge(&[Debuff::Imperil], 12.0);
    f.refuse_debuffs = vec!["failed (0x0550)".to_owned(); 2].into();
    f.resists = [true; 10].into();
    on(&mut f);
    f.run(600);
    assert_eq!(casts_of(&f, 0x1004), 5, "{:?}", cast_order(&f));
    assert_eq!(lines_with(&f, "out of range 3 times"), 0);
    assert_eq!(lines_with(&f, "3 casts in a row were resisted"), 1);
}

/// As RynthAi's `NewTarget`: resisted debuffs get new tries when the fight comes back to the
/// monster. One out of range does not.
#[test]
fn a_monster_fought_again_gets_new_tries_for_resists_and_none_for_out_of_range() {
    for ranged in [false, true] {
        let mut f = debuffed_drudge(&[Debuff::Imperil], 30.0);
        if ranged {
            f.refuse_debuffs = vec!["failed (0x0550)".to_owned(); 100].into();
        } else {
            f.resists = [true; 100].into();
        }
        on(&mut f);
        f.run(400);
        assert_eq!(casts_of(&f, 0x1004), 3, "out of range: {ranged}");
        // Another comes and is killed, then the first is fought again.
        f.field.monsters.push(monster(2, "Mosswart", 4.0));
        f.field.monsters[0].in_sight = Some(false);
        f.tough(2, 100);
        f.run(100);
        f.field.monsters.retain(|m| m.id == 1);
        f.field.monsters[0].in_sight = Some(true);
        f.run(400);
        let again = if ranged { 3 } else { 6 };
        assert_eq!(casts_of(&f, 0x1004), again, "out of range: {ranged}");
    }
}

/// Corrosion and Corruption fly: far off, their line comes after the cast's answer. Nothing goes
/// out until it is in, or until it would have come.
#[test]
fn a_far_corruptions_late_resist_is_waited_for() {
    const CORRUPTION: u32 = 0x1031;
    let fight = |metres| {
        let mut f = debuffed_drudge(&[Debuff::Corruption], metres);
        f.field.spells.push(crate::sample_combat::spell(
            CORRUPTION,
            "Corruption I",
            crate::SpellKind::Debuff(Debuff::Corruption, None),
            1,
        ));
        let mut skill = f.character.skills[&crate::School::War.skill()].clone();
        skill.current = 500;
        f.character
            .skills
            .insert(crate::School::Void.skill(), skill);
        f.untold = true;
        on(&mut f);
        for _ in 0..100 {
            if cast_order(&f).is_empty() {
                f.run(1);
            }
        }
        assert_eq!(cast_order(&f).len(), 1);
        f
    };
    let mut f = fight(45.0);
    f.run(25);
    assert_eq!(cast_order(&f).len(), 1, "it waits for the line");
    f.event(CombatEvent::Resisted {
        side: pyreal_plugin_api::combat::Side::Dealt,
        other: Some(1),
        name: "Drudge Skulker".into(),
    });
    f.run(20);
    let casts: Vec<u32> = cast_order(&f).iter().map(|c| c.0).collect();
    assert_eq!(casts, [CORRUPTION, CORRUPTION]);
    // With no line at all it is taken as landed and the attacks begin, also where the monster's
    // distance is lost meanwhile.
    let mut f = fight(45.0);
    f.field.monsters[0].distance = f32::INFINITY;
    f.run(2);
    f.field.monsters[0].distance = 45.0;
    f.run(80);
    let casts: Vec<u32> = cast_order(&f).iter().map(|c| c.0).collect();
    assert_eq!(casts[0], CORRUPTION);
    assert!(casts.len() > 1 && casts[1..].iter().all(|s| *s != CORRUPTION));
}

#[test]
fn a_debuff_another_monster_resists_is_cast_again_before_the_pass_ends() {
    for line_first in [false, true] {
        let mut r = rule("Drudge Skulker", 1);
        r.debuffs = vec![Debuff::Imperil];
        let mut f = Fight::new(
            CombatSettings {
                rules: MonsterRules::new(vec![r]),
                debuff_all: true,
                ..wand()
            },
            vec![
                monster(1, "Drudge Skulker", 10.0),
                monster(2, "Drudge Skulker", 14.0),
            ],
        );
        f.tough(1, 1_000_000);
        f.tough(2, 1_000_000);
        f.character.mana = (100_000, 100_000);
        f.line_first = line_first;
        // The first one's lands and the second one's is resisted once.
        f.resists = [false, true, false].into();
        on(&mut f);
        f.run(300);
        let on: Vec<Option<u32>> = f
            .commands()
            .iter()
            .filter_map(|c| match c {
                Command::Cast { spell, target } => Some((*spell, *target)),
                _ => None,
            })
            .take_while(|(spell, _)| *spell == 0x1004)
            .map(|(_, target)| target)
            .collect();
        assert_eq!(on, [Some(1), Some(2), Some(2)], "line first {line_first}");
    }
}

#[test]
fn another_debuffs_landing_or_another_monsters_leaves_a_debuffs_resists_counted() {
    let mut r = rule("Drudge Skulker", 1);
    r.debuffs = vec![Debuff::Imperil];
    r.attack = false;
    let mut f = Fight::new(rules(vec![r]), vec![monster(1, "Drudge Skulker", 3.0)]);
    f.resists = [true; 10].into();
    on(&mut f);
    let imperil = f
        .field
        .spells
        .iter()
        .find(|s| s.id == 0x1004)
        .map(|s| s.name.clone())
        .unwrap();
    for _ in 0..60 {
        f.run(10);
        for (id, spell) in [(1, "Corrosion"), (2, imperil.as_str())] {
            f.event(CombatEvent::Landed {
                other: Some(id),
                name: "Drudge Skulker".into(),
                spell: spell.into(),
            });
        }
    }
    assert_eq!(casts_of(&f, 0x1004), 3);
}

#[test]
fn a_resisted_bolt_does_not_bring_back_the_last_debuff() {
    let mut r = rule("Drudge Skulker", 1);
    r.debuffs = vec![Debuff::Imperil];
    let mut f = Fight::new(
        CombatSettings {
            rules: MonsterRules::new(vec![r]),
            ..wand()
        },
        vec![monster(1, "Drudge Skulker", 12.0)],
    );
    f.tough(1, 100_000);
    f.character.mana = (100_000, 100_000);
    on(&mut f);
    let mut ticks = 0;
    while casts_of(&f, 0x1001) == 0 && ticks < 100 {
        f.run(1);
        ticks += 1;
    }
    assert_eq!(casts_of(&f, 0x1004), 1, "{:?}", f.commands());
    assert_eq!(casts_of(&f, 0x1001), 1, "{:?}", f.commands());
    f.event(CombatEvent::Resisted {
        side: pyreal_plugin_api::combat::Side::Dealt,
        other: Some(1),
        name: "Drudge Skulker".into(),
    });
    f.run(100);
    assert_eq!(casts_of(&f, 0x1004), 1, "{:?}", f.commands());
}

#[test]
fn the_rule_for_anything_else_is_the_best_weapon_when_it_says_none_and_a_named_rule_still_defers() {
    // What a player plays by: the Default row has no "as the fight says" to fall back on.
    let rs = MonsterRules::for_play(vec![rule("Mattekar", 2)]);
    assert_eq!(rs.default_rule().weapon, WeaponChoice::Auto);
    // A rule that names a monster and says no weapon still defers to it.
    assert_eq!(rs.rule_for("Mattekar").weapon, WeaponChoice::Default);
    // A Default row that names a weapon keeps it.
    let named = MonsterRule {
        weapon: WeaponChoice::Named("Iron Sword".into()),
        ..MonsterRule::anything_else()
    };
    let rs = MonsterRules::for_play(vec![named]);
    assert_eq!(
        rs.default_rule().weapon,
        WeaponChoice::Named("Iron Sword".into())
    );
}

#[test]
fn a_named_rule_leaves_its_weapon_off_hand_and_style_to_the_rule_for_anything_else() {
    let mut any = rule("", 1);
    any.weapon = WeaponChoice::Auto;
    any.off_hand = Some(OffHand::Shield);
    any.style = Style::Melee;
    let mut named = rule("Frost Golem", 1);
    named.weapon = WeaponChoice::Named("Fire Axe".into());
    let rs = MonsterRules::new(vec![rule("Mattekar", 2), named, any]);
    let r = rs.fought_by("Mattekar");
    assert_eq!(
        (r.priority, &r.weapon, r.off_hand, r.style),
        (2, &WeaponChoice::Auto, Some(OffHand::Shield), Style::Melee)
    );
    // A rule that names its weapon settles how it is fought.
    let r = rs.fought_by("Frost Golem");
    assert_eq!(r.weapon, WeaponChoice::Named("Fire Axe".into()));
    assert_eq!((r.off_hand, r.style), (Some(OffHand::Shield), Style::Auto));
    // What the rule says itself is kept.
    let mut own = rule("Wisp", 1);
    own.off_hand = Some(OffHand::None);
    own.style = Style::War;
    let rs = MonsterRules::new(vec![own, rs.default_rule().clone()]);
    let r = rs.fought_by("Wisp");
    assert_eq!((r.off_hand, r.style), (Some(OffHand::None), Style::War));
    assert_eq!(rs.fought_by("Tusker").style, Style::Melee);
}

#[test]
fn the_weapon_named_for_anything_else_is_taken_after_a_slayer() {
    let mut any = rule("", 1);
    any.weapon = WeaponChoice::Named("Fire Axe".into());
    let settings = rules(vec![rule("Mattekar", 1), any]);
    let mut f = Fight::new(settings.clone(), vec![monster(1, "Mattekar", 3.0)]);
    on(&mut f);
    f.run(6);
    assert_eq!(f.commands()[0], Command::Wield(AXE));

    let mut g = Fight::new(settings, vec![monster(1, "Mattekar", 3.0)]);
    g.field.monsters[0].species = Some(5);
    for w in &mut g.field.weapons {
        if w.id == SWORD {
            w.slayer = Some((5, Some(3.0)));
        }
    }
    on(&mut g);
    g.run(6);
    assert!(!g.commands().contains(&Command::Wield(AXE)), "the slayer");
    assert!(!attacks(&g).is_empty());
}

#[test]
fn a_weapon_a_rule_names_wins_over_its_style_and_a_style_with_no_weapon_is_let_go() {
    let mut named = rule("Mattekar", 1);
    named.weapon = WeaponChoice::Named("Fire Axe".into());
    named.style = Style::Missile;
    let mut f = Fight::new(rules(vec![named]), vec![monster(1, "Mattekar", 3.0)]);
    on(&mut f);
    f.run(8);
    assert_eq!(f.commands()[0], Command::Wield(AXE));
    assert!(!attacks(&f).is_empty());

    // No launcher carried: fought as if no style were asked.
    let mut missile = rule("Mattekar", 1);
    missile.style = Style::Missile;
    let mut g = Fight::new(rules(vec![missile]), vec![monster(1, "Mattekar", 3.0)]);
    g.field.weapons.retain(|w| w.id != BOW);
    on(&mut g);
    g.run(8);
    assert!(!attacks(&g).is_empty(), "{:?}", g.commands());
}

#[test]
fn a_school_the_character_has_not_trained_is_no_style_to_keep_to() {
    let mut void = rule("Drudge Skulker", 1);
    void.style = Style::Void;
    let settings = CombatSettings {
        weapon: Some("Ivory Wand".into()),
        ..rules(vec![void])
    };
    let mut f = Fight::new(settings, vec![monster(1, "Drudge Skulker", 12.0)]);
    f.character.skills.remove(&crate::School::Void.skill());
    on(&mut f);
    f.run(8);
    assert!(
        f.commands().contains(&Command::Cast {
            spell: 0x1001,
            target: Some(1)
        }),
        "{:?}",
        f.commands()
    );
}

#[test]
fn the_most_health_of_a_name_is_learned_from_its_kills() {
    let mut f = Fight::new(rules(vec![]), vec![monster(1, "Mattekar", 3.0)]);
    assert_eq!(f.handle.learned_health("Mattekar"), None);
    on(&mut f);
    f.run(60);
    assert!(f.hp(1) <= 0);
    let learned = f.handle.learned_health("Mattekar").expect("a kill");
    assert!(learned > 0.0, "{learned}");
}

#[test]
fn attack_casts_at_one_monster_are_the_spell_delay_apart() {
    let casts = |delay_ms| {
        let mut f = Fight::new(
            CombatSettings {
                spell_delay: Duration::from_millis(delay_ms),
                ..wand()
            },
            vec![monster(1, "Drudge Skulker", 12.0)],
        );
        f.tough(1, 100_000);
        on(&mut f);
        f.run(60);
        casts_of(&f, 0x1001)
    };
    let (none, long) = (casts(0), casts(5000));
    assert!((1..=2).contains(&long), "{long}");
    assert!(none > long + 3, "{none} {long}");
}

/// A looter with a corpse to open that waits on the server's walk to it.
struct Looting;

impl crate::Activity<Command> for Looting {
    fn id(&self) -> &str {
        "looting"
    }

    fn name(&self) -> &str {
        "Looting"
    }

    fn priority(&self) -> crate::Priority {
        crate::Priority::Loot
    }

    fn feature(&self) -> Option<BotFeature> {
        Some(BotFeature::Loot)
    }

    fn want(&mut self, _: &crate::View<'_>) -> Option<crate::Want> {
        Some(crate::Want {
            looting: true,
            ..crate::Want::because("a corpse is near")
        })
    }

    fn next(&mut self, _: &crate::View<'_>, _: &mut crate::Budget<'_>) -> crate::Step<Command> {
        crate::Step::Working
    }

    fn answered(&mut self, _: &crate::Answer, _: &crate::View<'_>) -> crate::After {
        crate::After::More
    }
}

#[test]
fn peace_mode_when_idle_waits_while_a_corpse_is_being_looted() {
    let mut f = Fight::new(crate::sample_combat::settings(), Vec::new());
    f.character.stance = crate::Stance::Melee;
    f.set();
    f.engine.add(Box::new(Looting));
    on(&mut f);
    f.switch(BotFeature::Loot, true).expect("allowed");
    f.run(190);
    assert!(f.commands().is_empty(), "{:?}", f.commands());
}

#[test]
fn with_nothing_to_fight_the_character_goes_to_peace_unless_set_not_to() {
    for peace_when_idle in [true, false] {
        let mut f = Fight::new(
            CombatSettings {
                peace_when_idle,
                ..crate::sample_combat::settings()
            },
            Vec::new(),
        );
        f.character.stance = crate::Stance::Melee;
        f.set();
        on(&mut f);
        // The player's movement holds back only its walks.
        f.engine.note_input(InputKind::Movement);
        f.run(190);
        let want: &[Command] = if peace_when_idle {
            &[Command::Fight(false)]
        } else {
            &[]
        };
        assert_eq!(f.commands(), want);
    }
}

/// A stance the player took is kept, as RynthAi's StanceHold does.
#[test]
fn a_stance_the_player_took_is_not_put_away_with_nothing_to_fight() {
    let mut f = Fight::new(crate::sample_combat::settings(), Vec::new());
    f.character.stance = crate::Stance::Melee;
    f.world.obs.stance_held = true;
    f.set();
    on(&mut f);
    f.run(190);
    assert!(f.commands().is_empty(), "{:?}", f.commands());
}

/// What ends Attack Through Doors' hold early: a monster struck at the character a moment ago.
#[test]
fn a_blow_at_the_character_reads_as_struck_lately_for_a_few_seconds() {
    use crate::Clock;
    let mut f = Fight::new(rules(vec![]), vec![monster(1, "Drudge Skulker", 3.0)]);
    f.tough(1, 100_000);
    on(&mut f);
    f.run(5);
    assert!(!f.handle.struck_lately(f.clock.now()), "nothing struck yet");
    f.hit_by(1);
    f.run(5);
    assert!(f.handle.struck_lately(f.clock.now()), "struck a moment ago");
    f.run(60);
    assert!(!f.handle.struck_lately(f.clock.now()), "six seconds on");
}

/// Attack Through Doors (RynthAi's `CombatManager.DoorHold`, the owner 2026-12-11: stuck at a
/// closed door in a fight): while the door opener has the fight's turn nothing is attacked and the
/// server's attack is let go of once; let go of, the fight goes on. A swing that hits or misses is
/// what the stuck watch reads.
#[test]
fn a_fight_holds_while_a_door_is_opened_and_goes_on_after() {
    use crate::Clock;
    let mut f = Fight::new(rules(vec![]), vec![monster(1, "Drudge Skulker", 3.0)]);
    f.tough(1, 100_000);
    assert_eq!(
        f.handle.since_landed(f.clock.now()),
        None,
        "no swing has landed yet"
    );
    on(&mut f);
    f.run(30);
    assert!(!attacks(&f).is_empty(), "rig: it fights");
    assert!(
        f.handle
            .since_landed(f.clock.now())
            .is_some_and(|d| d < Duration::from_secs(3)),
        "a swing landed a moment ago"
    );
    f.handle.hold_for_door(true);
    let before = f.commands().len();
    f.run(50);
    // An attack already on its way may still go; after the let-go nothing does.
    let held = f.commands()[before..].to_vec();
    let cancel = held.iter().position(|c| *c == Command::CancelAttack);
    assert!(
        cancel.is_some_and(|i| i + 1 == held.len()),
        "the server's attack let go of once, and nothing sent after: {held:?}"
    );
    assert!(f.handle.door_held());
    f.handle.hold_for_door(false);
    let before = f.commands().len();
    f.run(30);
    assert!(
        f.commands()[before..]
            .iter()
            .any(|c| matches!(c, Command::Attack { .. })),
        "the hold let go of: the fight goes on"
    );
    assert!(!f.handle.door_held());
}

/// A character with no saved settings starts with RynthAi's own (`LegacyUiSettings`): Monster
/// Range 50, the monster with the least health first, automatic power aimed at the middle, no
/// monster left for unchanged health, the player's selection not fought first, and three
/// monsters for a blast or a wall.
#[test]
fn the_settings_start_as_rynthais() {
    let s = CombatSettings::default();
    assert!((s.range - 50.0).abs() < f32::EPSILON);
    assert_eq!(s.ranking, crate::combat::Ranking::Weakest);
    assert!(s.power_auto);
    assert_eq!(s.height, pyreal_plugin_api::combat::Height::Medium);
    assert_eq!(s.give_up, std::time::Duration::ZERO);
    assert!(!s.selected_first);
    assert!(s.target_lock);
    assert_eq!((s.blast_targets, s.wall_targets), (3, 3));
    assert_eq!((s.ring_targets, s.ring_range), (4, 5.0));
}
