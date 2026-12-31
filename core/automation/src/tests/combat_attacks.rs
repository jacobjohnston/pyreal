//! Auto-Combat's choice of attack: RynthAi's ladder of rings, walls, blasts and the rule's shape
//! for War and Void, and for a rule fought with Life Magic one scorer for bolts, streaks, rings,
//! blasts, walls, drains and Harm, by damage a cast and the monster's health left; rule styles and
//! shapes, the element that does the most from the caster in hand, casts to kill learned, the mana
//! reserve, and debuffs renewed
//! early and cast on every monster first.

use pyreal_plugin_api::combat::{DamageType, Height};
use pyreal_plugin_api::BotFeature;

use crate::character::Skill;
use crate::combat::{
    power, CombatSettings, CombatSpell, Debuff, MonsterRule, MonsterRules, PowerMode, Shape,
    SpellKind, Style,
};
use crate::heal::Vital;
use crate::sample_combat::{monster, spell, Fight, SWORD, WAND};
use crate::Command;

const DRAIN: u32 = 0x1010;
const HARM: u32 = 0x1011;
const RING: u32 = 0x1012;
const STREAK: u32 = 0x1013;
const FLAME_BOLT: u32 = 0x1001;
const FLAME_BOLT_III: u32 = 0x1002;
const LIGHTNING_BOLT: u32 = 0x1003;
const IMPERIL: u32 = 0x1004;

fn wand(rules: Vec<MonsterRule>) -> CombatSettings {
    CombatSettings {
        weapon: Some("Ivory Wand".into()),
        rules: MonsterRules::new(rules),
        ..crate::sample_combat::settings()
    }
}

/// With a wand, every monster fought with Life Magic beside War.
fn life(mut rules: Vec<MonsterRule>) -> CombatSettings {
    rules.push(MonsterRule {
        style: Style::Drain,
        ..MonsterRule::anything_else()
    });
    wand(rules)
}

fn rule(name: &str) -> MonsterRule {
    MonsterRule {
        name: name.into(),
        ..MonsterRule::default()
    }
}

/// The rule for Drudge Skulkers with bolts and `shape` on.
fn shaped(shape: Shape) -> MonsterRule {
    let mut r = rule("Drudge Skulker");
    r.shapes = vec![Shape::Bolt, shape];
    r
}

fn on(f: &mut Fight) {
    f.switch(BotFeature::Combat, true).expect("allowed");
}

fn casts(f: &Fight) -> Vec<(u32, Option<u32>)> {
    f.commands()
        .into_iter()
        .filter_map(|c| match c {
            Command::Cast { spell, target } => Some((spell, target)),
            _ => None,
        })
        .collect()
}

fn casts_of(f: &Fight, id: u32) -> usize {
    casts(f).iter().filter(|(s, _)| *s == id).count()
}

fn logged(f: &Fight, text: &str) -> bool {
    f.engine.log().lines().any(|l| l.text.contains(text))
}

fn left_alone(f: &Fight) -> bool {
    logged(f, "left alone")
}

fn drainer(f: &mut Fight) {
    f.field.spells.push(spell(
        DRAIN,
        "Drain Health Other VI",
        SpellKind::Drain(Vital::Health),
        6,
    ));
}

#[test]
fn a_drain_opens_on_a_monster_with_much_health_and_bolts_finish_it() {
    let mut f = Fight::new(life(vec![]), vec![monster(1, "Drudge Skulker", 12.0)]);
    drainer(&mut f);
    f.tough(1, 1000);
    f.field.monsters[0].max_health = Some(1000);
    f.character.mana = (100_000, 100_000);
    on(&mut f);
    f.run(400);
    let order: Vec<u32> = casts(&f).into_iter().map(|(s, _)| s).collect();
    assert_eq!(order.first(), Some(&DRAIN), "{order:?}");
    let first_bolt = order
        .iter()
        .position(|s| *s == FLAME_BOLT)
        .expect("a bolt finished it");
    assert!(
        order[first_bolt..].iter().all(|s| *s != DRAIN),
        "no drain once it is low: {order:?}"
    );
    assert!(f.hp(1) <= 0, "killed");
    // A drain takes 40 percent of what is left: drains until a bolt does more.
    assert!(order[..first_bolt].len() >= 4, "{order:?}");
}

#[test]
fn a_ring_goes_when_four_monsters_are_near() {
    let pack = |n: u32| -> Vec<_> {
        (1..=n)
            .map(|i| {
                #[allow(clippy::cast_precision_loss)]
                monster(i, "Drudge Skulker", 2.0 + i as f32 * 0.5)
            })
            .collect()
    };
    let ring = |f: &mut Fight| {
        f.field.spells.push(spell(
            RING,
            "Cassius' Ring of Fire",
            SpellKind::Attack(Shape::Ring, DamageType::Fire),
            7,
        ));
        f.character.mana = (100_000, 100_000);
    };
    let mut f = Fight::new(wand(vec![shaped(Shape::Ring)]), pack(4));
    ring(&mut f);
    on(&mut f);
    f.run(10);
    assert_eq!(
        casts(&f)
            .iter()
            .find(|(s, _)| *s != IMPERIL)
            .map(|(s, _)| *s),
        Some(RING),
        "{:?}",
        f.commands()
    );
    // Three near: a bolt.
    let mut g = Fight::new(wand(vec![shaped(Shape::Ring)]), pack(3));
    ring(&mut g);
    on(&mut g);
    g.run(10);
    assert_eq!(casts_of(&g, RING), 0);
    assert!(casts_of(&g, FLAME_BOLT) > 0);
    // A rule that names no shape, and one that leaves rings out, never cast one.
    let mut bolts = rule("Drudge Skulker");
    bolts.shapes = vec![Shape::Bolt];
    for rules in [vec![], vec![bolts]] {
        let mut h = Fight::new(wand(rules), pack(4));
        ring(&mut h);
        on(&mut h);
        h.run(10);
        assert_eq!(casts_of(&h, RING), 0);
        assert!(casts_of(&h, FLAME_BOLT) > 0);
    }
}

/// Four Drudges near and a wand with Cassius' Ring of Fire.
fn ring_pack() -> Fight {
    let pack = (1..=4_u8)
        .map(|i| monster(u32::from(i), "Drudge Skulker", 2.0 + f32::from(i) * 0.5))
        .collect();
    let mut f = Fight::new(wand(vec![shaped(Shape::Ring)]), pack);
    f.field.spells.push(spell(
        RING,
        "Cassius' Ring of Fire",
        SpellKind::Attack(Shape::Ring, DamageType::Fire),
        7,
    ));
    f.character.mana = (100_000, 100_000);
    f
}

#[test]
fn ring_casts_untargeted() {
    let mut f = ring_pack();
    on(&mut f);
    f.run(10);
    let rings: Vec<_> = casts(&f).into_iter().filter(|(s, _)| *s == RING).collect();
    assert!(!rings.is_empty(), "{:?}", f.commands());
    assert!(rings.iter().all(|(_, t)| t.is_none()), "{rings:?}");
    // A bolt still goes at its monster.
    assert!(casts(&f)
        .iter()
        .filter(|(s, _)| *s != RING && *s != IMPERIL)
        .all(|(_, t)| t.is_some()));
}

#[test]
fn ring_answers_not_ghost() {
    // "Target not acquired" and "out of reach" after a ring say nothing of the monster fought.
    for code in ["refused (0x042C)", "failed (0x0550)"] {
        let mut f = ring_pack();
        f.refuse_casts.push_back(code.into());
        on(&mut f);
        f.run(60);
        assert!(!logged(&f, "seems to be gone from the server"), "{code}");
        assert!(!logged(&f, "to come within attack range"), "{code}");
        assert!(casts_of(&f, RING) >= 2, "{code}: {:?}", f.commands());
    }
}

#[test]
fn a_ring_does_not_count_a_monster_beyond_its_reach_though_it_is_the_one_fought() {
    let mut far = rule("Mattekar");
    far.priority = 9;
    let pack = || {
        let mut m = vec![monster(1, "Mattekar", 18.0)];
        for i in 2..=4_u8 {
            m.push(monster(u32::from(i), "Drudge Skulker", f32::from(i)));
        }
        m
    };
    let mut f = Fight::new(wand(vec![far.clone()]), pack());
    f.field.spells.push(spell(
        RING,
        "Cassius' Ring of Fire",
        SpellKind::Attack(Shape::Ring, DamageType::Fire),
        7,
    ));
    f.character.mana = (100_000, 100_000);
    on(&mut f);
    f.run(10);
    assert_eq!(
        casts_of(&f, RING),
        0,
        "only three stand near: {:?}",
        f.commands()
    );
    assert!(
        casts(&f).contains(&(FLAME_BOLT, Some(1))),
        "{:?}",
        f.commands()
    );
}

#[test]
fn a_rings_reach_and_count_are_the_settings() {
    let pack = || -> Vec<_> {
        (1..=3_u8)
            .map(|i| monster(u32::from(i), "Drudge Skulker", 2.0 + f32::from(i) * 0.5))
            .collect()
    };
    let rings = |ring_range: f32, ring_targets: u32| {
        let settings = CombatSettings {
            ring_range,
            ring_targets,
            ..wand(vec![shaped(Shape::Ring)])
        };
        let mut f = Fight::new(settings, pack());
        f.field.spells.push(spell(
            RING,
            "Cassius' Ring of Fire",
            SpellKind::Attack(Shape::Ring, DamageType::Fire),
            7,
        ));
        f.character.mana = (100_000, 100_000);
        on(&mut f);
        f.run(10);
        casts_of(&f, RING) > 0
    };
    assert!(rings(5.0, 3), "three near are enough when three are wanted");
    // 2.5, 3 and 3.5 metres off: only the first is within 2.9, two within 3.2.
    assert!(!rings(2.9, 2));
    assert!(rings(3.2, 2));
    assert!(!rings(0.0, 1), "a reach of 0 casts no ring");
}

#[test]
fn a_blasts_and_a_walls_reach_and_count_are_the_settings() {
    const SHAPED: u32 = 0x1014;
    // Three in a row at 8, 10 and 12 metres.
    let goes = |shape: Shape, range: f32, targets: u32| {
        let mut only = rule("Drudge Skulker");
        only.shapes = vec![Shape::Bolt, shape];
        let mut settings = wand(vec![only]);
        if shape == Shape::Blast {
            (settings.blast_range, settings.blast_targets) = (range, targets);
        } else {
            (settings.wall_range, settings.wall_targets) = (range, targets);
        }
        let line = (1..=3_u8)
            .map(|i| monster(u32::from(i), "Drudge Skulker", 6.0 + f32::from(i) * 2.0))
            .collect();
        let mut f = Fight::new(settings, line);
        f.field.spells.push(spell(
            SHAPED,
            "A shaped flame",
            SpellKind::Attack(shape, DamageType::Fire),
            6,
        ));
        f.character.mana = (100_000, 100_000);
        on(&mut f);
        f.run(10);
        casts_of(&f, SHAPED) > 0
    };
    // With no range set a blast is the rule's shape whatever stands about, and a wall is never
    // cast, as RynthAi's.
    assert!(goes(Shape::Blast, 0.0, 4));
    assert!(!goes(Shape::Wall, 0.0, 1));
    for shape in [Shape::Blast, Shape::Wall] {
        assert!(goes(shape, 20.0, 3), "{shape:?}: three stand in its path");
        assert!(!goes(shape, 20.0, 4), "{shape:?}: four are wanted");
        assert!(goes(shape, 11.0, 2), "{shape:?}: two within 11 metres");
        assert!(!goes(shape, 11.0, 3), "{shape:?}: the third is past 11");
        // The one fought stands past the reach: it counts nobody.
        assert!(!goes(shape, 7.0, 1), "{shape:?}");
    }
}

#[test]
fn a_life_caster_with_no_war_spells_drains_instead_of_leaving_the_monster() {
    let mut f = Fight::new(wand(vec![]), vec![monster(1, "Drudge Skulker", 12.0)]);
    f.field
        .spells
        .retain(|s| !matches!(s.kind, SpellKind::Attack(..)));
    drainer(&mut f);
    f.character
        .skills
        .get_mut(&crate::School::War.skill())
        .expect("war")
        .trained = false;
    f.tough(1, 1000);
    f.field.monsters[0].max_health = Some(1000);
    f.character.mana = (100_000, 100_000);
    on(&mut f);
    f.run(60);
    assert!(f.drained.len() > 2, "{:?}", f.commands());
    assert!(!left_alone(&f));
    // With Harm known too, Harm finishes a monster a drain no longer hurts much.
    f.field
        .spells
        .push(spell(HARM, "Harm Other VI", SpellKind::Harm, 6));
    f.run(300);
    assert!(casts_of(&f, HARM) > 0);
    assert!(f.hp(1) <= 0, "killed");
}

#[test]
fn a_wand_casts_its_own_element() {
    let mut f = Fight::new(wand(vec![]), vec![monster(1, "Drudge Skulker", 12.0)]);
    f.field
        .weapons
        .iter_mut()
        .find(|w| w.id == WAND)
        .expect("wand")
        .damage = DamageType::Lightning.mask();
    on(&mut f);
    f.run(10);
    assert!(casts_of(&f, LIGHTNING_BOLT) > 0, "{:?}", f.commands());
    assert_eq!(casts_of(&f, FLAME_BOLT), 0);
    // The rule's own damage type wins over the wand's.
    let mut fire = rule("Drudge Skulker");
    fire.damage = Some(DamageType::Fire);
    let mut g = Fight::new(wand(vec![fire]), vec![monster(1, "Drudge Skulker", 12.0)]);
    g.field
        .weapons
        .iter_mut()
        .find(|w| w.id == WAND)
        .expect("wand")
        .damage = DamageType::Lightning.mask();
    on(&mut g);
    g.run(10);
    assert_eq!(casts_of(&g, LIGHTNING_BOLT), 0);
}

#[test]
fn a_held_casters_element_goes_out_only_where_it_does_the_most_damage() {
    // The table lets all of lightning through and `fire` of fire; the fire wand in hand adds
    // `bonus` to fire. The element cast and its vulnerability are the ones that do the most.
    struct Table(f32);
    impl crate::combat::Weaknesses for Table {
        fn share(&self, _: &crate::combat::Monster, d: DamageType) -> Option<f32> {
            Some(match d {
                DamageType::Lightning => 1.0,
                DamageType::Fire => self.0,
                _ => 0.5,
            })
        }
    }
    const FIRE_VULN: u32 = 0x1005;
    const LIGHTNING_VULN: u32 = 0x1020;
    let fight = |fire: f32, bonus: Option<f32>| {
        let mut r = rule("Drudge Skulker");
        r.debuffs = vec![Debuff::Vulnerability];
        let mut f = Fight::new(wand(vec![r]), vec![monster(1, "Drudge Skulker", 12.0)]);
        f.field.spells.push(spell(
            LIGHTNING_VULN,
            "Lightning Vulnerability Other V",
            SpellKind::Debuff(Debuff::Vulnerability, Some(DamageType::Lightning)),
            5,
        ));
        let w = f
            .field
            .weapons
            .iter_mut()
            .find(|w| w.id == WAND)
            .expect("wand");
        w.damage = DamageType::Fire.mask();
        w.elemental = bonus;
        f.handle.set_weaknesses(Box::new(Table(fire)));
        on(&mut f);
        f.run(30);
        f
    };
    // Immune to fire, the bonus counts for nothing: lightning goes out, and is said once.
    let f = fight(0.0, Some(1.16));
    assert!(casts_of(&f, LIGHTNING_BOLT) > 0, "{:?}", f.commands());
    assert!(casts_of(&f, LIGHTNING_VULN) > 0, "{:?}", f.commands());
    assert_eq!(casts_of(&f, FLAME_BOLT), 0);
    assert_eq!(casts_of(&f, FIRE_VULN), 0);
    assert!(logged(
        &f,
        "Drudge Skulker is fought with lightning, which does it the most damage: 100 percent of it gets through. Fire, the Ivory Wand's element, gets 0 percent through with the caster's bonus counted."
    ));
    let m = f.field.monsters[0].clone();
    let lines = f.handle.test(&m, &f.field.clone(), Some(&f.character));
    assert!(
        lines
            .iter()
            .any(|l| l == "Damage: lightning, as the weakness table says."),
        "{lines:?}"
    );
    assert!(
        lines.iter().any(|l| l
            == "Lightning gets 100 percent through. Fire, the Ivory Wand's element, gets 0 percent through with the caster's bonus counted."),
        "{lines:?}"
    );
    // 90 percent of fire with a bonus of 16 percent beats all of lightning: fire goes out.
    let g = fight(0.9, Some(1.16));
    assert!(casts_of(&g, FLAME_BOLT) > 0, "{:?}", g.commands());
    assert!(casts_of(&g, FIRE_VULN) > 0, "{:?}", g.commands());
    assert_eq!(casts_of(&g, LIGHTNING_BOLT), 0);
    // With no bonus known, 90 percent of fire loses to lightning.
    let h = fight(0.9, None);
    assert!(casts_of(&h, LIGHTNING_BOLT) > 0, "{:?}", h.commands());
    assert_eq!(casts_of(&h, FLAME_BOLT), 0);
}

#[test]
fn a_rules_style_and_shapes_decide_how_a_monster_is_fought() {
    // War with a sword held: the wand comes out and bolts go.
    let mut war = rule("Drudge Skulker");
    war.style = Style::War;
    let mut f = Fight::new(
        CombatSettings {
            rules: MonsterRules::new(vec![war]),
            ..crate::sample_combat::settings()
        },
        vec![monster(1, "Drudge Skulker", 12.0)],
    );
    on(&mut f);
    f.run(10);
    assert_eq!(f.commands().first(), Some(&Command::Wield(WAND)));
    assert!(casts_of(&f, FLAME_BOLT) > 0);
    // Melee with the wand held: the sword comes out.
    let mut melee = rule("Drudge Skulker");
    melee.style = Style::Melee;
    let mut g = Fight::new(wand(vec![melee]), vec![monster(1, "Drudge Skulker", 3.0)]);
    for w in &mut g.field.weapons {
        w.held = w.id == WAND;
    }
    on(&mut g);
    g.run(10);
    assert_eq!(g.commands().first(), Some(&Command::Wield(SWORD)));
    assert!(g
        .commands()
        .iter()
        .any(|c| matches!(c, Command::Attack { target: 1, .. })));
    // Life beside War: a drain opens on a monster with much health. Any other style never
    // drains, as RynthAi's.
    let fought = |style: Style| {
        let mut drain = rule("Drudge Skulker");
        drain.style = style;
        let mut h = Fight::new(wand(vec![drain]), vec![monster(1, "Drudge Skulker", 12.0)]);
        drainer(&mut h);
        h.tough(1, 1000);
        h.field.monsters[0].max_health = Some(1000);
        h.character.mana = (100_000, 100_000);
        on(&mut h);
        h.run(10);
        casts(&h).first().map(|(s, _)| *s)
    };
    assert_eq!(fought(Style::Drain), Some(DRAIN));
    assert_eq!(fought(Style::Auto), Some(FLAME_BOLT));
    assert_eq!(fought(Style::War), Some(FLAME_BOLT));
    // A rule's shapes: streaks only.
    let mut streaks = rule("Drudge Skulker");
    streaks.shapes = vec![Shape::Streak];
    let mut k = Fight::new(
        wand(vec![streaks]),
        vec![monster(1, "Drudge Skulker", 12.0)],
    );
    k.field.spells.push(spell(
        STREAK,
        "Flame Streak V",
        SpellKind::Attack(Shape::Streak, DamageType::Fire),
        5,
    ));
    on(&mut k);
    k.run(10);
    assert!(casts_of(&k, STREAK) > 0);
    assert_eq!(casts_of(&k, FLAME_BOLT), 0);
}

#[test]
fn casts_to_kill_are_learned_by_name_and_stand_in_for_health_not_appraised() {
    let mut f = Fight::new(wand(vec![]), vec![monster(1, "Drudge Skulker", 12.0)]);
    on(&mut f);
    f.run(40);
    assert!(f.hp(1) <= 0, "{:?}", f.commands());
    f.bury();
    let mut next = monster(2, "Drudge Skulker", 12.0);
    next.max_health = None;
    let lines = f.handle.test(&next, &f.field.clone(), Some(&f.character));
    assert!(
        lines
            .iter()
            .any(|l| l == "One of its name has taken about 3 casts to kill."),
        "{lines:?}"
    );
    // Its health never appraised: a life caster drains it by what the kill taught.
    f.field
        .spells
        .retain(|s| !matches!(s.kind, SpellKind::Attack(..)));
    drainer(&mut f);
    f.field.monsters.push(next.clone());
    f.tough(2, 120);
    f.run(20);
    assert!(f.drained.contains(&2), "{:?}", f.commands());
    // Without a kill to learn from, and an appraisal that tells nothing, there is nothing to
    // judge a drain by.
    let mut g = Fight::new(wand(vec![]), vec![next]);
    g.field
        .spells
        .retain(|s| !matches!(s.kind, SpellKind::Attack(..)));
    drainer(&mut g);
    g.hidden_health = vec![2];
    on(&mut g);
    g.run(20);
    assert!(g.drained.is_empty());
    assert!(left_alone(&g));
}

#[test]
fn three_casts_that_land_nothing_bring_one_step_aside_then_none_for_thirty_seconds() {
    let steps = |f: &Fight| -> Vec<bool> {
        f.commands()
            .iter()
            .filter_map(|c| match c {
                Command::Sidestep { left } => Some(*left),
                _ => None,
            })
            .collect()
    };
    let monsters = vec![
        monster(1, "Drudge Skulker", 12.0),
        monster(2, "Drudge Skulker", 13.0),
    ];
    let mut f = Fight::new(wand(vec![]), monsters.clone());
    f.character.mana = (100_000, 100_000);
    f.ghosts = vec![1, 2];
    on(&mut f);
    f.run(200);
    assert_eq!(steps(&f), [false], "{:?}", f.commands());
    let cmds = f.commands();
    let at = cmds
        .iter()
        .position(|c| matches!(c, Command::Sidestep { .. }))
        .expect("stepped");
    let before = cmds[..at]
        .iter()
        .filter(|c| matches!(c, Command::Cast { .. }))
        .count();
    assert!((3..=6).contains(&before), "after {before} casts: {cmds:?}");
    assert!(cmds[at + 1..]
        .iter()
        .any(|c| matches!(c, Command::Cast { .. })));
    f.run(300);
    assert_eq!(steps(&f), [false, true], "the other way next time");
    // Casts that land never bring one.
    let mut f = Fight::new(wand(vec![]), monsters);
    f.character.mana = (100_000, 100_000);
    f.tough(1, 100_000);
    f.tough(2, 100_000);
    on(&mut f);
    f.run(400);
    assert!(steps(&f).is_empty());
}

#[test]
fn a_monster_the_server_takes_no_spells_at_is_left_alone_at_once() {
    let mut f = Fight::new(
        wand(vec![]),
        vec![
            monster(1, "Allegiance Avatar", 10.0),
            monster(2, "Drudge Skulker", 14.0),
        ],
    );
    f.tough(1, 100_000);
    f.tough(2, 100_000);
    on(&mut f);
    f.run(10);
    let line = "Flame Bolt V cannot be cast on Allegiance Avatar.";
    f.world.obs.fight_lines.push(line.into());
    f.run(2);
    let before = casts(&f).iter().filter(|(_, at)| *at == Some(1)).count();
    f.run(200);
    let after = casts(&f).iter().filter(|(_, at)| *at == Some(1)).count();
    assert_eq!(before, after, "{:?}", casts(&f));
    assert!(casts(&f).iter().any(|(_, at)| *at == Some(2)));
}

#[test]
fn a_bolt_short_of_components_is_said_and_a_lower_level_is_cast() {
    let mut f = Fight::new(wand(vec![]), vec![monster(1, "Drudge Skulker", 12.0)]);
    f.tough(1, 100_000);
    f.refuse_casts.push_back("failed (0x0400)".into());
    on(&mut f);
    f.run(20);
    assert!(logged(
        &f,
        "Flame Bolt V is short of components, so a lower level is cast for 10 minutes."
    ));
    assert!(casts_of(&f, FLAME_BOLT_III) > 0);
}

#[test]
fn a_level_the_skill_does_not_meet_is_not_cast_in_a_fight() {
    // Levels IV and up ask for more than any skill here: the bolt cast is III, not V.
    let mut settings = wand(vec![]);
    settings.levels = crate::SpellLevels([1, 1, 1, 500, 500, 500, 500, 500]);
    let mut f = Fight::new(settings, vec![monster(1, "Drudge Skulker", 12.0)]);
    f.tough(1, 100_000);
    on(&mut f);
    f.run(20);
    assert!(casts_of(&f, FLAME_BOLT_III) > 0);
    assert_eq!(casts_of(&f, FLAME_BOLT), 0);
}

#[test]
fn attacks_and_debuffs_keep_the_mana_reserve_for_stamina_to_mana() {
    let reserve = |f: &mut Fight| {
        // Stamina to Mana VI costs 60: 90 is kept.
        let h = crate::sample::healer(400, 0);
        let life = h.skill(crate::School::Life.skill());
        f.character.book = h.book;
        f.character.components = h.components;
        f.character.skills.insert(crate::School::Life.skill(), life);
        assert_eq!(f.character.mana_reserve(), 90);
    };
    let mut f = Fight::new(wand(vec![]), vec![monster(1, "Drudge Skulker", 12.0)]);
    reserve(&mut f);
    f.tough(1, 100_000);
    // 130 mana: V (50) would leave 80, III (30) leaves 100.
    f.character.mana = (130, 300);
    on(&mut f);
    f.run(3);
    assert_eq!(casts(&f).first().map(|(s, _)| *s), Some(FLAME_BOLT_III));
    // 100 mana: nothing is cast; the fight waits for mana.
    let mut g = Fight::new(wand(vec![]), vec![monster(1, "Drudge Skulker", 12.0)]);
    reserve(&mut g);
    g.character.mana = (100, 300);
    on(&mut g);
    g.run(10);
    assert!(casts(&g).is_empty(), "{:?}", g.commands());
    // A debuff waits for the reserve too: the monster is fought without it.
    let mut r = rule("Drudge Skulker");
    r.debuffs = vec![Debuff::Imperil];
    let mut h = Fight::new(
        CombatSettings {
            rules: MonsterRules::new(vec![r]),
            ..crate::sample_combat::settings()
        },
        vec![monster(1, "Drudge Skulker", 3.0)],
    );
    reserve(&mut h);
    h.character.mana = (100, 300);
    on(&mut h);
    h.run(10);
    assert_eq!(casts_of(&h, IMPERIL), 0);
    assert!(h
        .commands()
        .iter()
        .any(|c| matches!(c, Command::Attack { target: 1, .. })));
}

#[test]
fn debuffs_are_renewed_a_little_before_they_run_out() {
    let mut r = rule("Drudge Skulker");
    r.debuffs = vec![Debuff::Imperil];
    let mut f = Fight::new(wand(vec![r]), vec![monster(1, "Drudge Skulker", 12.0)]);
    f.tough(1, 1_000_000);
    f.blow = 1;
    f.character.mana = (1_000_000, 1_000_000);
    on(&mut f);
    f.run(10);
    assert_eq!(casts_of(&f, IMPERIL), 1);
    // It lasts 120 seconds: renewed 5 seconds early.
    f.run(1120);
    assert_eq!(casts_of(&f, IMPERIL), 1, "not yet at 113 seconds");
    f.run(40);
    assert_eq!(casts_of(&f, IMPERIL), 2, "renewed by 117 seconds");
}

/// The spell table gives Corrosion and Corruption no time, being bolts: RynthAi's 16 and 31
/// seconds hold at each level, a fifth of the time early and 5 seconds at most.
#[test]
fn corrosion_and_corruption_are_renewed_before_they_run_out_at_each_level() {
    let (id, war) = (0x1030, crate::School::War.skill());
    // In ticks, ten a second.
    for (debuff, renewed, lasts) in [
        (Debuff::Corrosion, 128, 160),
        (Debuff::Corruption, 260, 310),
    ] {
        for level in 1..=8 {
            let mut r = rule("Drudge Skulker");
            r.debuffs = vec![debuff];
            let mut f = Fight::new(
                CombatSettings {
                    debuffs_only: true,
                    ..wand(vec![r])
                },
                vec![monster(1, "Drudge Skulker", 12.0)],
            );
            f.field.spells.push(CombatSpell {
                duration: None,
                ..spell(id, debuff.name(), SpellKind::Debuff(debuff, None), level)
            });
            let mut skill = f.character.skills[&war].clone();
            skill.current = 500;
            f.character
                .skills
                .insert(crate::School::Void.skill(), skill);
            f.tough(1, 1_000_000);
            f.character.mana = (1_000_000, 1_000_000);
            on(&mut f);
            let mut at = Vec::new();
            for tick in 0..1200 {
                f.run(1);
                if casts_of(&f, id) > at.len() {
                    at.push(tick);
                }
            }
            assert!(at.len() > 2, "{debuff:?} {level}: {at:?}");
            for w in at.windows(2) {
                let gap = w[1] - w[0];
                assert!(
                    (renewed..lasts).contains(&gap),
                    "{debuff:?} {level}: cast again after {gap} ticks"
                );
            }
        }
    }
}

/// As RynthAi's `DebuffTimers.Landed`: by its line, or by none coming within 3 seconds.
#[test]
fn a_debuff_that_lands_has_its_three_tries_again_the_next_time() {
    let (id, war) = (0x1030, crate::School::War.skill());
    for untold in [false, true] {
        let mut r = rule("Drudge Skulker");
        r.debuffs = vec![Debuff::Corrosion];
        let mut f = Fight::new(
            CombatSettings {
                debuffs_only: true,
                ..wand(vec![r])
            },
            vec![monster(1, "Drudge Skulker", 12.0)],
        );
        f.field.spells.push(CombatSpell {
            duration: None,
            ..spell(
                id,
                "Corrosion I",
                SpellKind::Debuff(Debuff::Corrosion, None),
                1,
            )
        });
        let mut skill = f.character.skills[&war].clone();
        skill.current = 500;
        f.character
            .skills
            .insert(crate::School::Void.skill(), skill);
        f.tough(1, 1_000_000);
        f.character.mana = (1_000_000, 1_000_000);
        f.untold = untold;
        // Two resists and a landing, five times over, then nothing but resists.
        f.resists = [true, true, false].repeat(5).into();
        f.resists.extend([true; 10]);
        on(&mut f);
        f.run(1500);
        assert_eq!(casts_of(&f, id), 15 + 3, "untold: {untold}");
    }
}

#[test]
fn a_debuffs_seventh_level_is_cast_by_the_name_of_its_own_it_has() {
    let mut r = rule("Drudge Skulker");
    r.debuffs = vec![Debuff::Imperil];
    let mut f = Fight::new(wand(vec![r]), vec![monster(1, "Drudge Skulker", 12.0)]);
    f.tough(1, 100_000);
    f.field.spells.push(spell(
        0x1021,
        "Gossamer Flesh",
        SpellKind::Debuff(Debuff::Imperil, None),
        7,
    ));
    on(&mut f);
    f.run(10);
    assert_eq!(casts_of(&f, 0x1021), 1, "{:?}", casts(&f));
    assert_eq!(casts_of(&f, IMPERIL), 0);
}

/// `DebuffsOnly`: with a caster every monster gets the rules' debuffs, again as they run out, and
/// none is attacked, whatever hits the character; with a weapon the fight is as without it.
#[test]
fn debuffs_only_keeps_every_monster_debuffed_and_casts_no_attack() {
    let mut r = rule("");
    r.debuffs = vec![Debuff::Imperil];
    let fight = |weapon: &str| {
        let mut f = Fight::new(
            CombatSettings {
                debuffs_only: true,
                weapon: Some(weapon.into()),
                ..wand(vec![r.clone()])
            },
            vec![
                monster(1, "Drudge Skulker", 2.0),
                monster(2, "Drudge Skulker", 9.0),
            ],
        );
        for id in 1..=2 {
            f.tough(id, 1_000_000);
        }
        f.character.mana = (1_000_000, 1_000_000);
        on(&mut f);
        f
    };
    let mut f = fight("Ivory Wand");
    for _ in 0..115 {
        f.hit_by(1);
        f.run(10);
    }
    assert_eq!(casts(&f), [(IMPERIL, Some(1)), (IMPERIL, Some(2))]);
    f.run(100);
    let c = casts(&f);
    assert_eq!(c.len(), 4, "both renewed: {c:?}");
    assert!(c.iter().all(|(s, _)| *s == IMPERIL), "{c:?}");
    let attacks = |f: &Fight| {
        let hit = |c: &&Command| matches!(c, Command::Attack { .. });
        f.commands().iter().filter(hit).count()
    };
    assert_eq!(attacks(&f), 0);
    let mut g = fight("Jagged Sword");
    g.run(200);
    assert!(attacks(&g) > 0, "{:?}", g.commands());
}

#[test]
fn the_debuff_pass_debuffs_every_monster_in_sight_before_the_fight_goes_on() {
    let mut r = rule("");
    r.debuffs = vec![Debuff::Imperil];
    let settings = CombatSettings {
        debuff_all: true,
        ..wand(vec![r])
    };
    let three = || {
        vec![
            monster(1, "Drudge Skulker", 6.0),
            monster(2, "Drudge Skulker", 9.0),
            monster(3, "Drudge Skulker", 12.0),
        ]
    };
    let mut f = Fight::new(settings.clone(), three());
    for id in 1..=3 {
        f.tough(id, 100_000);
    }
    f.character.mana = (100_000, 100_000);
    on(&mut f);
    f.run(40);
    let c = casts(&f);
    let imperils: Vec<Option<u32>> = c[..3].iter().map(|(_, t)| *t).collect();
    assert!(c[..3].iter().all(|(s, _)| *s == IMPERIL), "{c:?}");
    assert_eq!(imperils, vec![Some(1), Some(2), Some(3)]);
    assert!(
        c[3..]
            .iter()
            .all(|(s, t)| *s == FLAME_BOLT && *t == Some(1)),
        "{c:?}"
    );
    // Off, only the target is debuffed.
    let mut g = Fight::new(
        CombatSettings {
            debuff_all: false,
            ..settings.clone()
        },
        three(),
    );
    for id in 1..=3 {
        g.tough(id, 100_000);
    }
    on(&mut g);
    g.run(20);
    assert!(casts(&g)
        .iter()
        .all(|(s, t)| *s != IMPERIL || *t == Some(1)));
    // A monster within six yards hurting the character holds the pass back, one farther off
    // does not.
    for (metres, held) in [(5.0, true), (6.0, false)] {
        let mut h = Fight::new(settings.clone(), three());
        h.field.monsters[0].distance = metres;
        for id in 1..=3 {
            h.tough(id, 100_000);
        }
        on(&mut h);
        for _ in 0..20 {
            h.hit_by(1);
            h.run(1);
        }
        let only_it = casts(&h).iter().all(|(_, t)| *t == Some(1));
        assert_eq!(only_it, held, "{metres} m: {:?}", casts(&h));
    }
}

#[test]
fn the_debuff_pass_reaches_every_monster_before_a_short_void_spell_is_renewed() {
    const CORROSION: u32 = 0x1030;
    const CORRUPTION: u32 = 0x1031;
    let mut r = rule("");
    r.debuffs = vec![Debuff::Corrosion, Debuff::Corruption];
    let mut f = Fight::new(
        CombatSettings {
            debuff_all: true,
            ..wand(vec![r])
        },
        (1..=4)
            .map(|id| monster(id, "Drudge Skulker", 12.0))
            .collect(),
    );
    for (id, name, d) in [
        (CORROSION, "Corrosion V", Debuff::Corrosion),
        (CORRUPTION, "Corruption V", Debuff::Corruption),
    ] {
        let mut sp = spell(id, name, SpellKind::Debuff(d, None), 5);
        // Due again before the pass is halfway round.
        sp.duration = Some(std::time::Duration::from_secs(2));
        f.field.spells.push(sp);
    }
    let war = f.character.skills[&crate::School::War.skill()].clone();
    f.character.skills.insert(crate::School::Void.skill(), war);
    for id in 1..=4 {
        f.tough(id, 1_000_000);
    }
    f.character.mana = (100_000, 100_000);
    on(&mut f);
    f.run(150);
    let c = casts(&f);
    let each: Vec<(u32, Option<u32>)> = (1..=4)
        .flat_map(|id| [(CORROSION, Some(id)), (CORRUPTION, Some(id))])
        .collect();
    assert_eq!(c[..8], each[..], "{c:?}");
    assert!(
        c[8..].contains(&(CORROSION, Some(1))),
        "renewed once the pass is over: {c:?}"
    );
}

#[test]
fn a_blast_or_a_wall_goes_when_several_monsters_stand_in_its_path() {
    const BLAST: u32 = 0x1014;
    const WALL: u32 = 0x1015;
    let line = |n: u32| -> Vec<_> {
        (1..=n)
            .map(|i| {
                #[allow(clippy::cast_precision_loss)]
                monster(i, "Drudge Skulker", 6.0 + i as f32 * 2.0)
            })
            .collect()
    };
    let shaped = |f: &mut Fight| {
        f.field.spells.push(spell(
            BLAST,
            "Flame Blast V",
            SpellKind::Attack(Shape::Blast, DamageType::Fire),
            5,
        ));
        f.field.spells.push(spell(
            WALL,
            "Slithering Flames",
            SpellKind::Attack(Shape::Wall, DamageType::Fire),
            6,
        ));
        f.character.mana = (100_000, 100_000);
    };
    let mut walls = rule("Drudge Skulker");
    walls.shapes = vec![Shape::Bolt, Shape::Wall];
    // Three in a row: the wall's five balls reach all three, the blast's three bolts too.
    let mut f = Fight::new(
        CombatSettings {
            wall_range: 20.0,
            ..wand(vec![walls])
        },
        line(3),
    );
    shaped(&mut f);
    on(&mut f);
    f.run(10);
    assert!(casts_of(&f, WALL) > 0, "{:?}", f.commands());
    // Walls left out: the blast.
    let mut blasts = rule("Drudge Skulker");
    blasts.shapes = vec![Shape::Bolt, Shape::Blast];
    let mut g = Fight::new(wand(vec![blasts]), line(3));
    shaped(&mut g);
    on(&mut g);
    g.run(10);
    assert!(casts_of(&g, BLAST) > 0, "{:?}", g.commands());
    // One alone: a bolt.
    let mut h = Fight::new(wand(vec![]), line(1));
    shaped(&mut h);
    on(&mut h);
    h.run(10);
    assert_eq!(casts_of(&h, BLAST) + casts_of(&h, WALL), 0);
    assert!(casts_of(&h, FLAME_BOLT) > 0);
}

/// A mage as the developer's: Life Magic specialized at 400, War Magic trained at 330, knowing
/// End of Retail's Vitality Siphon and Incantation of Drain Health Other beside its bolts.
fn mender(monster_health: i32) -> Fight {
    mender_with(life(vec![]), monster_health)
}

/// The same with `settings`.
fn mender_with(settings: CombatSettings, monster_health: i32) -> Fight {
    let mut f = Fight::new(settings, vec![monster(1, "Drudge Skulker", 12.0)]);
    let mut siphon = spell(
        0x1020,
        "Vitality Siphon",
        SpellKind::Drain(Vital::Health),
        7,
    );
    siphon.drain = Some((0.5, 0.5));
    let mut incantation = spell(
        0x1021,
        "Incantation of Drain Health Other",
        SpellKind::Drain(Vital::Health),
        8,
    );
    incantation.drain = Some((0.6, 0.35));
    f.field.spells.push(siphon);
    f.field.spells.push(incantation);
    f.character
        .skills
        .get_mut(&crate::School::War.skill())
        .expect("war")
        .current = 330;
    f.character.mana = (100_000, 100_000);
    f.tough(1, monster_health);
    f.field.monsters[0].max_health = None;
    f
}

#[test]
fn vitality_siphon_opens_on_a_fresh_monster_once_its_health_is_asked_for() {
    let mut f = mender(1000);
    on(&mut f);
    f.run(10);
    let cmds = f.commands();
    let asked = cmds
        .iter()
        .position(|c| *c == Command::Appraise(1))
        .expect("its health asked for");
    let first_cast = cmds
        .iter()
        .position(|c| matches!(c, Command::Cast { .. }))
        .expect("a cast");
    assert!(asked < first_cast, "{cmds:?}");
    assert_eq!(
        casts(&f).first(),
        Some(&(0x1020, Some(1))),
        "Vitality Siphon first: {cmds:?}"
    );
    assert_eq!(count_asks(&f), 1, "asked once");
}

fn count_asks(f: &Fight) -> usize {
    f.commands()
        .iter()
        .filter(|c| matches!(c, Command::Appraise(1)))
        .count()
}

#[test]
fn a_monsters_most_health_is_worked_out_from_the_damage_dealt_when_no_appraisal_tells() {
    let mut f = mender(1000);
    f.hidden_health = vec![1];
    on(&mut f);
    f.run(20);
    let c = casts(&f);
    // Nothing known: a bolt. It takes 40 of the monster's 1000, a twenty-fifth: a drain now.
    assert_eq!(c.first().map(|(s, _)| *s), Some(FLAME_BOLT), "{c:?}");
    assert!(c.iter().any(|(s, _)| *s == 0x1020), "{c:?}");
}

#[test]
fn a_hurt_mage_drains_for_the_health_it_gives_back_where_a_healthy_one_bolts() {
    // A monster with 100 health: Vitality Siphon takes 50, a Flame Bolt V does 60.
    let mut healthy = mender(100);
    on(&mut healthy);
    healthy.run(5);
    assert_eq!(
        casts(&healthy).first().map(|(s, _)| *s),
        Some(FLAME_BOLT),
        "{:?}",
        healthy.commands()
    );
    // Hurt, the 25 it gives back counts too.
    let mut hurt = mender(100);
    hurt.character.health = (150, 300);
    on(&mut hurt);
    hurt.run(5);
    assert_eq!(
        casts(&hurt).first().map(|(s, _)| *s),
        Some(0x1020),
        "{:?}",
        hurt.commands()
    );
}

#[test]
fn a_drain_counts_the_health_it_gives_back_under_the_drain_line() {
    let first = |drain_under: f32, health: u32| {
        let mut f = mender_with(
            CombatSettings {
                drain_under,
                ..life(vec![])
            },
            100,
        );
        f.character.health = (health, 300);
        on(&mut f);
        f.run(5);
        casts(&f).first().map(|(s, _)| *s)
    };
    // At 75 percent: under the 80 percent line the 25 it gives back wins it the turn.
    assert_eq!(first(0.8, 225), Some(0x1020));
    // Under a 70 percent line, or at 85 percent, the bolt does more.
    assert_eq!(first(0.7, 225), Some(FLAME_BOLT));
    assert_eq!(first(0.8, 255), Some(FLAME_BOLT));
    assert!((crate::sample_combat::settings().drain_under - 0.8).abs() < f32::EPSILON);
}

/// Drain Health Other at `level`'s id.
fn drain_id(level: u32) -> u32 {
    0x1030 + level
}

/// A mage knowing Drain Health Other at `levels`, beside the sample's bolts, against a monster
/// with `health`.
fn drain_levels(levels: &[u32], health: i32) -> Fight {
    let mut f = Fight::new(life(vec![]), vec![monster(1, "Drudge Skulker", 12.0)]);
    for &level in levels {
        let roman = ["I", "II", "III", "IV", "V", "VI"][level as usize - 1];
        f.field.spells.push(spell(
            drain_id(level),
            &format!("Drain Health Other {roman}"),
            SpellKind::Drain(Vital::Health),
            level,
        ));
    }
    f.tough(1, health);
    f.field.monsters[0].max_health = Some(u32::try_from(health).expect("health"));
    f
}

/// The pack lacks the component of Drain Health Other at `levels`.
fn short_of(f: &mut Fight, levels: &[u32]) {
    let mut book = (*f.character.book).clone();
    for &level in levels {
        book.formulas.insert(drain_id(level), vec![0x77]);
    }
    f.character.book = std::sync::Arc::new(book);
    f.character.components_required = true;
}

fn first_cast(f: &mut Fight) -> Option<u32> {
    on(f);
    f.run(5);
    casts(f).first().map(|(s, _)| *s)
}

#[test]
fn a_mage_knowing_drain_health_one_to_six_casts_the_first_level() {
    let mut f = drain_levels(&[1, 2, 3, 4, 5, 6], 1000);
    assert_eq!(first_cast(&mut f), Some(drain_id(1)), "{:?}", f.commands());
    f.run(20);
    let c = casts(&f);
    assert!(
        c.iter()
            .all(|(s, _)| *s != drain_id(6) && *s != drain_id(2)),
        "{c:?}"
    );
    let said = f
        .engine
        .log()
        .lines()
        .filter(|l| {
            l.text
                .contains("Drain Health Other I is the drain for this fight.")
        })
        .count();
    assert_eq!(said, 1, "said once a fight");
    // Auto-Heal still hears the fight has a Drain Health.
    use crate::heal::FightDrain;
    use crate::Clock;
    assert!(f.handle.drains(f.clock.now()));
}

#[test]
fn drain_health_two_is_cast_when_the_first_level_is_out_of_components() {
    // The pack lacks the first level's component.
    let mut f = drain_levels(&[1, 2, 3, 4, 5, 6], 1000);
    short_of(&mut f, &[1]);
    assert_eq!(first_cast(&mut f), Some(drain_id(2)), "{:?}", f.commands());
    // The server refuses the first level for its components.
    let mut g = drain_levels(&[1, 2, 3, 4, 5, 6], 1000);
    g.refuse_casts.push_back("failed (0x0400)".into());
    on(&mut g);
    g.run(20);
    let c: Vec<u32> = casts(&g).into_iter().map(|(s, _)| s).collect();
    assert_eq!(
        c.get(..2),
        Some(&[drain_id(1), drain_id(2)][..]),
        "{c:?} {:?}",
        g.commands()
    );
    // Neither of the first two: the higher drains are weighed again.
    let mut h = drain_levels(&[1, 2, 6], 1000);
    short_of(&mut h, &[1, 2]);
    assert_eq!(first_cast(&mut h), Some(drain_id(6)), "{:?}", h.commands());
}

#[test]
fn an_attack_passed_over_for_its_components_is_told() {
    let told = |f: &mut Fight| -> Vec<(String, &'static str)> {
        let all = f.engine.take_passed().into_iter();
        all.map(|p| (p.spell, p.instead)).collect()
    };
    let first = "Drain Health Other I".to_owned();
    let mut f = drain_levels(&[1, 2], 1000);
    short_of(&mut f, &[1]);
    assert_eq!(first_cast(&mut f), Some(drain_id(2)));
    f.run(20);
    let lower = "Auto-Combat casts a lower level of it instead.";
    let another = "Auto-Combat casts another level of it instead.";
    assert_eq!(told(&mut f), [(first.clone(), another)]);
    // The server refuses it.
    let mut g = drain_levels(&[1, 2], 1000);
    g.refuse_casts.push_back("failed (0x0400)".into());
    on(&mut g);
    g.run(20);
    assert_eq!(told(&mut g), [(first, lower)]);
    // Everything is carried.
    let mut h = drain_levels(&[1, 2], 1000);
    assert_eq!(first_cast(&mut h), Some(drain_id(1)));
    assert!(told(&mut h).is_empty());
}

#[test]
fn a_mage_knowing_only_drain_health_five_and_six_casts_the_better_by_score() {
    // At 400 Life Magic, VI takes 40 percent to V's 30.
    let mut f = drain_levels(&[5, 6], 1000);
    assert_eq!(first_cast(&mut f), Some(drain_id(6)), "{:?}", f.commands());
    // At 305, VI is cast six times in ten and V nearly always: V does more.
    let mut g = drain_levels(&[5, 6], 1000);
    g.character
        .skills
        .get_mut(&crate::School::Life.skill())
        .expect("life")
        .current = 305;
    assert_eq!(first_cast(&mut g), Some(drain_id(5)), "{:?}", g.commands());
}

#[test]
fn drain_health_ones_double_give_back_counts_while_hurt() {
    // A monster with 100 health: Drain Health Other I takes 25, a Flame Bolt V does 60.
    let mut healthy = drain_levels(&[1], 100);
    assert_eq!(first_cast(&mut healthy), Some(FLAME_BOLT));
    // At half health the 50 it gives back counts too: 75 in all.
    let mut hurt = drain_levels(&[1], 100);
    hurt.character.health = (150, 300);
    assert_eq!(
        first_cast(&mut hurt),
        Some(drain_id(1)),
        "{:?}",
        hurt.commands()
    );
    // Giving back only what it took, it would lose to the bolt.
    let mut even = drain_levels(&[1], 100);
    even.field.spells.last_mut().expect("drain").drain = Some((0.25, 1.0));
    even.character.health = (150, 300);
    assert_eq!(first_cast(&mut even), Some(FLAME_BOLT));
}

#[test]
fn an_arc_that_would_meet_the_ceiling_is_not_cast_and_a_bolt_goes_in_its_place() {
    const ARC: u32 = 0x1014;
    let cast = |lob, shapes: Vec<Shape>| {
        let mut m = monster(1, "Drudge Skulker", 20.0);
        m.lob = lob;
        let mut r = rule("Drudge Skulker");
        r.shapes = shapes;
        let mut f = Fight::new(wand(vec![r]), vec![m]);
        f.field.spells.push(spell(
            ARC,
            "Flame Arc VI",
            SpellKind::Attack(Shape::Arc, DamageType::Fire),
            6,
        ));
        on(&mut f);
        f.run(20);
        casts(&f).first().map(|c| c.0)
    };
    // Where nothing says otherwise the arc is cast, as the rule asks.
    assert_eq!(cast(None, vec![Shape::Arc]), Some(ARC));
    assert_eq!(cast(Some(true), vec![Shape::Arc]), Some(ARC));
    let instead = cast(Some(false), vec![Shape::Arc]).expect("something is cast");
    assert!(
        [FLAME_BOLT, FLAME_BOLT_III, LIGHTNING_BOLT].contains(&instead),
        "a bolt: {instead:#x}"
    );
    // A rule that asks for no arc is given no bolt for one.
    assert_eq!(cast(Some(false), vec![Shape::Streak]), None);
}

#[test]
fn a_walled_arc_with_no_bolt_known_is_not_cast_and_the_monster_is_looked_at_again_soon() {
    const ARC: u32 = 0x1014;
    let mut m = monster(1, "Drudge Skulker", 20.0);
    m.lob = Some(false);
    let mut r = rule("Drudge Skulker");
    r.shapes = vec![Shape::Arc];
    let mut f = Fight::new(wand(vec![r]), vec![m]);
    f.field.spells = vec![spell(
        ARC,
        "Flame Arc VI",
        SpellKind::Attack(Shape::Arc, DamageType::Fire),
        6,
    )];
    on(&mut f);
    f.run(20);
    assert!(casts(&f).is_empty(), "{:?}", casts(&f));
    f.field.monsters[0].lob = Some(true);
    f.run(200);
    assert_eq!(casts(&f).first().map(|c| c.0), Some(ARC));
}

#[test]
fn a_rule_with_all_six_shapes_casts_arcs_and_one_naming_none_casts_bolts() {
    const ARC: u32 = 0x1014;
    let cast = |shapes: Vec<Shape>, with_arc: bool| {
        let mut r = rule("Drudge Skulker");
        r.shapes = shapes;
        let mut f = Fight::new(wand(vec![r]), vec![monster(1, "Drudge Skulker", 20.0)]);
        f.field.spells.push(spell(
            STREAK,
            "Flame Streak VI",
            SpellKind::Attack(Shape::Streak, DamageType::Fire),
            6,
        ));
        if with_arc {
            f.field.spells.push(spell(
                ARC,
                "Flame Arc VI",
                SpellKind::Attack(Shape::Arc, DamageType::Fire),
                6,
            ));
        }
        on(&mut f);
        f.run(20);
        casts(&f).first().map(|c| c.0)
    };
    assert_eq!(cast(Shape::ALL.to_vec(), true), Some(ARC));
    assert_eq!(cast(Shape::ALL.to_vec(), false), Some(STREAK));
    let none = cast(Vec::new(), true).expect("something is cast");
    assert!(
        [FLAME_BOLT, FLAME_BOLT_III, LIGHTNING_BOLT].contains(&none),
        "a bolt: {none:#x}"
    );
}

#[test]
fn a_rule_naming_no_shape_casts_bolts_alone() {
    assert_eq!(MonsterRule::anything_else().shapes_cast(), [Shape::Bolt]);
    let named = MonsterRule {
        shapes: vec![Shape::Arc, Shape::Ring],
        ..MonsterRule::anything_else()
    };
    assert_eq!(named.shapes_cast(), [Shape::Arc, Shape::Ring]);
}

/// The swings sent, as height and power.
fn swings(f: &Fight) -> Vec<(Height, f32)> {
    f.commands()
        .into_iter()
        .filter_map(|c| match c {
            Command::Attack { height, power, .. } => Some((height, power)),
            _ => None,
        })
        .collect()
}

fn skilled(f: &mut Fight, skill: u32) {
    f.character.skills.insert(
        skill,
        Skill {
            name: String::new(),
            current: 300,
            trained: true,
        },
    );
}

#[test]
fn dirty_fighting_moves_to_the_next_height_on_its_line_and_back_as_the_effect_runs_out() {
    let fight = |trained: bool| {
        let mut f = Fight::new(
            CombatSettings {
                dirty_fighting: true,
                dirty_fighting_then: Some(Height::Medium),
                dirty_fighting_order: vec![Height::High, Height::Low],
                height: Height::Medium,
                ..crate::sample_combat::settings()
            },
            vec![monster(1, "Drudge Skulker", 3.0)],
        );
        if trained {
            skilled(&mut f, power::DIRTY_FIGHTING);
        }
        f.tough(1, 1_000_000);
        on(&mut f);
        f.run(20);
        f
    };
    let line = |f: &mut Fight, who: &str, what: &str| {
        f.world.obs.fight_lines.push(format!(
            "Dirty Fighting! {who} delivers a {what} to Drudge Skulker!"
        ));
        f.run(20);
        swings(f).last().expect("still swinging").0
    };
    let mut f = fight(true);
    assert_eq!(swings(&f).last().expect("swinging").0, Height::High);
    // Another's effect moves nothing; the character's own moves on.
    assert_eq!(line(&mut f, "Kaelis", "Blinding Blow"), Height::High);
    assert_eq!(line(&mut f, "Ethangar", "Blinding Blow"), Height::Low);
    assert_eq!(line(&mut f, "Ethangar", "Unbalancing Blow"), Height::Medium);
    // The high effect landed some four seconds after the first swings and lasts twenty.
    f.run(70);
    assert_eq!(swings(&f).last().expect("swinging").0, Height::Medium);
    f.run(50);
    assert_eq!(swings(&f).last().expect("swinging").0, Height::High);
    // Untrained, the attack height stands.
    let mut f = fight(false);
    assert_eq!(swings(&f).last().expect("swinging").0, Height::Medium);
    assert_eq!(line(&mut f, "Ethangar", "Blinding Blow"), Height::Medium);
}

#[test]
fn a_rules_power_mode_sets_the_swings_power() {
    let powers = |mode: PowerMode, trained: bool, auto: bool| {
        let mut r = rule("Drudge Skulker");
        r.power_mode = mode;
        let mut f = Fight::new(
            CombatSettings {
                rules: MonsterRules::new(vec![r]),
                power_auto: auto,
                use_recklessness: true,
                ..crate::sample_combat::settings()
            },
            vec![monster(1, "Drudge Skulker", 3.0)],
        );
        if trained {
            skilled(&mut f, power::RECKLESSNESS);
        }
        f.tough(1, 1_000_000);
        on(&mut f);
        f.run(200);
        let mut seen: Vec<i32> = swings(&f)
            .into_iter()
            .map(|(_, p)| {
                #[allow(clippy::cast_possible_truncation)]
                let percent = (p * 100.0).round() as i32;
                percent
            })
            .collect();
        assert!(seen.len() > 5, "{}", seen.len());
        seen.sort_unstable();
        seen.dedup();
        seen
    };
    assert_eq!(powers(PowerMode::Set, true, false), [85]);
    assert_eq!(powers(PowerMode::Set, true, true), [80]);
    assert_eq!(powers(PowerMode::Set, false, true), [100]);
    assert_eq!(powers(PowerMode::Reckless, true, false), [80]);
    assert_eq!(powers(PowerMode::Reckless, false, false), [100]);
    assert_eq!(powers(PowerMode::High, true, false), [100]);
    let varied = powers(PowerMode::RecklessVariable, true, false);
    assert!(varied.len() > 3, "{varied:?}");
    assert!(varied.iter().all(|p| (50..=80).contains(p)), "{varied:?}");
}

use crate::combat::Arm;
use crate::sample_combat::{ammo, weapon, ARROW, ARROWS, BOW};

const WALL: u32 = 0x1015;

/// A wand with a wall of flame and three monsters in a line to the east.
fn waller(heading: f32) -> Fight {
    let mut settings = wand(vec![shaped(Shape::Wall)]);
    (settings.wall_range, settings.wall_targets) = (20.0, 2);
    let line = (1..=3_u8)
        .map(|i| monster(u32::from(i), "Drudge Skulker", 6.0 + f32::from(i) * 2.0))
        .collect();
    let mut f = Fight::new(settings, line);
    f.field.spells.push(spell(
        WALL,
        "A wall of flame",
        SpellKind::Attack(Shape::Wall, DamageType::Fire),
        6,
    ));
    f.character.mana = (100_000, 100_000);
    for i in 1..=3 {
        f.tough(i, 1_000_000);
    }
    f.world.obs.heading = Some(heading);
    f
}

fn turns(f: &Fight) -> Vec<f32> {
    f.commands()
        .into_iter()
        .filter_map(|c| match c {
            Command::Face(h) => Some(h),
            _ => None,
        })
        .collect()
}

#[test]
fn a_wall_waits_until_the_character_faces_the_monster_and_the_turn_has_reached_the_server() {
    let mut f = waller(0.0);
    on(&mut f);
    f.run(10);
    assert_eq!(casts_of(&f, WALL), 0, "{:?}", f.commands());
    let t = turns(&f);
    assert!(t.len() == 1 && (t[0] - 90.0).abs() < 1.0, "{t:?}");
    f.run(20);
    assert!(casts_of(&f, WALL) > 0, "{:?}", f.commands());
    assert_eq!(turns(&f).len(), 1);
    // Within a degree there is nothing to turn.
    let mut g = waller(90.8);
    on(&mut g);
    g.run(5);
    assert!(
        casts_of(&g, WALL) > 0 && turns(&g).is_empty(),
        "{:?}",
        g.commands()
    );
    // A turn that never takes: three, then the wall goes as the character stands.
    let mut h = waller(0.0);
    h.stiff = true;
    on(&mut h);
    h.run(30);
    assert_eq!(casts_of(&h, WALL), 0, "{:?}", h.commands());
    assert_eq!(turns(&h).len(), 3, "{:?}", h.commands());
    h.run(15);
    assert!(casts_of(&h, WALL) > 0, "{:?}", h.commands());
}

/// The line of sight goes to where the shot does: the height set for missiles, or the one Dirty
/// Fighting is on for that monster. In melee there is none to tell.
#[test]
fn a_missiles_aim_is_told_for_each_monster_with_a_bow_in_hand() {
    let aims = |missile_height, dirty_fighting, arm| {
        let mut f = Fight::new(
            CombatSettings {
                missile_height,
                dirty_fighting,
                height: Height::Medium,
                ..crate::sample_combat::settings()
            },
            vec![monster(1, "Drudge Skulker", 3.0)],
        );
        f.field.weapons = vec![weapon(BOW, "Longbow", arm, DamageType::Pierce, true)];
        skilled(&mut f, power::DIRTY_FIGHTING);
        let mut aims = f.handle.missile_aims(&f.field, Some(&f.character));
        aims.remove(&1)
    };
    assert_eq!(aims(None, false, Arm::Missile), Some(0.5));
    assert_eq!(aims(Some(Height::Low), false, Arm::Thrown), Some(1.0 / 3.0));
    assert_eq!(aims(Some(Height::Low), true, Arm::Missile), Some(1.0));
    assert_eq!(aims(None, false, Arm::Melee), None);
}

#[test]
fn a_bow_is_turned_to_a_monster_point_blank_behind_it_that_no_shot_reaches() {
    let shoot = |metres: f32, heading: f32| {
        let mut f = Fight::new(
            crate::sample_combat::settings(),
            vec![monster(1, "Drudge Skulker", metres)],
        );
        f.field.weapons = vec![weapon(
            BOW,
            "Longbow",
            Arm::Missile,
            DamageType::Pierce,
            true,
        )];
        f.field.weapons[0].ammo = ARROW;
        f.field.ammo = vec![ammo(ARROWS, "Arrow", ARROW, 500, true)];
        f.ghosts.push(1);
        f.tough(1, 1000);
        f.world.obs.heading = Some(heading);
        on(&mut f);
        f.run(20);
        assert!(turns(&f).is_empty(), "not at once: {:?}", f.commands());
        f.run(25);
        turns(&f)
    };
    let t = shoot(2.0, 270.0);
    assert!(t.len() == 1 && (t[0] - 90.0).abs() < 1.0, "{t:?}");
    assert!(
        shoot(5.0, 270.0).is_empty(),
        "farther off the server turns it"
    );
    assert!(shoot(2.0, 20.0).is_empty(), "not at its back");
}

#[test]
fn a_rules_second_vulnerability_is_cast_after_the_first() {
    const FIRE_VULN: u32 = 0x1016;
    const COLD_VULN: u32 = 0x1017;
    let mut r = MonsterRule {
        name: "Drudge Skulker".into(),
        damage: Some(DamageType::Fire),
        debuffs: vec![Debuff::Vulnerability],
        second_vulnerability: Some(DamageType::Cold),
        ..MonsterRule::default()
    };
    let fight = |r: MonsterRule| {
        let mut f = Fight::new(wand(vec![r]), vec![monster(1, "Drudge Skulker", 12.0)]);
        for (id, name, t) in [
            (FIRE_VULN, "Fire Vulnerability Other VI", DamageType::Fire),
            (COLD_VULN, "Cold Vulnerability Other VI", DamageType::Cold),
        ] {
            f.field.spells.push(spell(
                id,
                name,
                SpellKind::Debuff(Debuff::Vulnerability, Some(t)),
                6,
            ));
        }
        f.character.mana = (100_000, 100_000);
        f.tough(1, 1_000_000);
        on(&mut f);
        f.run(40);
        f
    };
    let f = fight(r.clone());
    let cast: Vec<u32> = f
        .commands()
        .into_iter()
        .filter_map(|c| match c {
            Command::Cast { spell, .. } if spell == FIRE_VULN || spell == COLD_VULN => Some(spell),
            _ => None,
        })
        .collect();
    assert_eq!(cast, [FIRE_VULN, COLD_VULN], "{:?}", f.commands());
    // One of the type it is fought with is not cast twice.
    r.second_vulnerability = Some(DamageType::Fire);
    let g = fight(r.clone());
    assert_eq!(casts_of(&g, FIRE_VULN), 1, "{:?}", g.commands());
    // Alone, with no other debuff.
    r.debuffs.clear();
    r.second_vulnerability = Some(DamageType::Cold);
    let h = fight(r);
    assert_eq!(
        (casts_of(&h, FIRE_VULN), casts_of(&h, COLD_VULN)),
        (0, 1),
        "{:?}",
        h.commands()
    );
}

#[test]
fn a_nether_fight_casts_the_vulnerability_the_monster_takes_best() {
    const FIRE_VULN: u32 = 0x1005;
    const BLADE_VULN: u32 = 0x1006;
    const COLD_VULN: u32 = 0x1017;
    struct Table;
    impl crate::combat::Weaknesses for Table {
        fn share(&self, _: &crate::combat::Monster, d: DamageType) -> Option<f32> {
            Some(match d {
                DamageType::Nether => 2.0,
                DamageType::Cold => 1.5,
                DamageType::Slash => 0.0,
                _ => 1.0,
            })
        }
    }
    let fight = |known: bool, second: Option<DamageType>| {
        let r = MonsterRule {
            name: "Drudge Skulker".into(),
            damage: Some(DamageType::Nether),
            debuffs: vec![Debuff::Vulnerability],
            second_vulnerability: second,
            ..MonsterRule::default()
        };
        let mut f = Fight::new(wand(vec![r]), vec![monster(1, "Drudge Skulker", 12.0)]);
        f.field.spells.push(spell(
            COLD_VULN,
            "Cold Vulnerability Other V",
            SpellKind::Debuff(Debuff::Vulnerability, Some(DamageType::Cold)),
            5,
        ));
        if known {
            f.handle.set_weaknesses(Box::new(Table));
        }
        f.character.mana = (100_000, 100_000);
        f.tough(1, 1_000_000);
        on(&mut f);
        f.run(40);
        [FIRE_VULN, BLADE_VULN, COLD_VULN].map(|v| casts_of(&f, v))
    };
    assert_eq!(fight(true, None), [0, 0, 1], "cold does it the most");
    assert_eq!(
        fight(false, None),
        [0, 1, 0],
        "nothing known: RynthAi's order"
    );
    // A second vulnerability chosen is the only one.
    assert_eq!(fight(true, Some(DamageType::Fire)), [1, 0, 0]);
}

#[test]
fn rynthais_ladder_casts_a_ring_then_a_wall_then_a_blast_then_the_rules_shape() {
    const BLAST: u32 = 0x1014;
    // Three in a row east at 4, 5 and 6 metres, with every shape known.
    let first = |ring_range: f32, wall_range: f32, blast_range: f32, arc_walled: bool| {
        let mut all = rule("Drudge Skulker");
        all.shapes = vec![
            Shape::Arc,
            Shape::Streak,
            Shape::Bolt,
            Shape::Ring,
            Shape::Blast,
            Shape::Wall,
        ];
        let settings = CombatSettings {
            ring_range,
            ring_targets: 3,
            wall_range,
            wall_targets: 3,
            blast_range,
            blast_targets: 3,
            ..wand(vec![all])
        };
        let line = (1..=3_u8)
            .map(|i| monster(u32::from(i), "Drudge Skulker", 3.0 + f32::from(i)))
            .collect();
        let mut f = Fight::new(settings, line);
        for (id, name, shape) in [
            (RING, "Ring of Fire", Shape::Ring),
            (WALL, "Wall of Fire", Shape::Wall),
            (BLAST, "Flame Blast V", Shape::Blast),
            (STREAK, "Flame Streak V", Shape::Streak),
            (0x1016, "Flame Arc V", Shape::Arc),
        ] {
            f.field.spells.push(spell(
                id,
                name,
                SpellKind::Attack(shape, DamageType::Fire),
                5,
            ));
        }
        if arc_walled {
            f.field.monsters[0].lob = Some(false);
        }
        for i in 1..=3 {
            f.tough(i, 1_000_000);
        }
        f.character.mana = (100_000, 100_000);
        f.world.obs.heading = Some(90.0);
        on(&mut f);
        f.run(10);
        casts(&f).first().map(|(s, _)| *s)
    };
    assert_eq!(first(10.0, 10.0, 10.0, false), Some(RING));
    assert_eq!(first(0.0, 10.0, 10.0, false), Some(WALL));
    assert_eq!(first(0.0, 0.0, 10.0, false), Some(BLAST));
    assert_eq!(
        first(0.0, 0.0, 0.0, false),
        Some(0x1016),
        "the arc, first of its shapes"
    );
    assert_eq!(
        first(0.0, 0.0, 0.0, true),
        Some(STREAK),
        "a walled arc gives way"
    );
    // Two within ring range are too few for three wanted.
    assert_eq!(first(5.5, 0.0, 0.0, false), Some(0x1016));
}

#[test]
fn a_rule_with_no_attack_spells_is_debuffed_by_a_caster_and_swung_at_with_a_sword() {
    let mut mute = rule("Drudge Skulker");
    mute.spells = false;
    let mut f = Fight::new(
        wand(vec![mute.clone()]),
        vec![monster(1, "Drudge Skulker", 12.0)],
    );
    on(&mut f);
    f.run(10);
    assert!(casts(&f).is_empty(), "{:?}", f.commands());
    assert!(logged(&f, "its rule casts no attack spell at it"));
    mute.style = Style::Melee;
    let mut g = Fight::new(wand(vec![mute]), vec![monster(1, "Drudge Skulker", 3.0)]);
    on(&mut g);
    g.run(10);
    assert!(g
        .commands()
        .iter()
        .any(|c| matches!(c, Command::Attack { target: 1, .. })));
}

#[test]
fn a_cast_that_should_kill_turns_the_fight_to_the_next_monster_and_back_if_it_lived() {
    use crate::combat::kill_shot::DamageBook;
    // Two casts kill a Drudge Skulker, as three kills taught, each about 150.
    let book = |f: &Fight| {
        let rows: String = f
            .field
            .spells
            .iter()
            .filter(|s| matches!(s.kind, SpellKind::Attack(..)))
            .map(|s| {
                format!(
                    "D|{WAND}|drudge skulker|Drudge Skulker|{}|150|3|2|3\n",
                    s.id
                )
            })
            .collect();
        DamageBook::read(&rows)
    };
    let mut f = Fight::new(
        wand(vec![]),
        vec![
            monster(1, "Drudge Skulker", 10.0),
            monster(2, "Drudge Skulker", 12.0),
        ],
    );
    f.handle.set_damage_book(book(&f));
    // The first bolt at the nearer one is still in the air: nothing is heard of it.
    f.ghosts.push(1);
    f.tough(1, 80);
    f.tough(2, 400);
    on(&mut f);
    f.run(40);
    let at: Vec<u32> = casts(&f).iter().filter_map(|(_, t)| *t).collect();
    assert_eq!(at.first(), Some(&1), "{at:?}");
    assert_eq!(at.get(1), Some(&2), "turned to the next at once: {at:?}");
    assert!(logged(&f, "should die of Flame Bolt V in the air"));
    // It is still about once its moment is past: back to it, and not predicted again.
    let back = at.iter().skip(2).position(|t| *t == 1);
    assert!(back.is_some(), "{at:?}");
    assert!(
        logged(&f, "no kill is predicted on it again"),
        "{:?}",
        f.commands()
    );
}

#[test]
fn no_kill_is_predicted_against_the_health_known_and_the_book_learns_from_spell_hits() {
    use crate::combat::kill_shot::DamageBook;
    use pyreal_plugin_api::combat::{CombatEvent, Side};
    // The count says the second cast kills, but the monster is known to have far more health
    // left than one cast does (RynthAi's Curator of Torment).
    let mut f = Fight::new(
        wand(vec![]),
        vec![
            monster(1, "Drudge Skulker", 10.0),
            monster(2, "Drudge Skulker", 12.0),
        ],
    );
    let rows: String = f
        .field
        .spells
        .iter()
        .filter(|s| matches!(s.kind, SpellKind::Attack(..)))
        .map(|s| format!("D|{WAND}|drudge skulker|Drudge Skulker|{}|40|3|1|3\n", s.id))
        .collect();
    f.handle.set_damage_book(DamageBook::read(&rows));
    f.tough(1, 2000);
    f.tough(2, 2000);
    on(&mut f);
    f.run(60);
    let at: Vec<u32> = casts(&f).iter().filter_map(|(_, t)| *t).collect();
    assert!(at.len() > 2 && at.iter().all(|t| *t == 1), "{at:?}");
    assert!(!logged(&f, "in the air"));
    // A spell's hit and the kill are learned, and kept.
    let mut g = Fight::new(wand(vec![]), vec![monster(3, "Mosswart Worshipper", 10.0)]);
    g.ghosts.push(3);
    g.tough(3, 100);
    on(&mut g);
    g.run(10);
    let bolt = casts(&g).first().map(|(sp, _)| *sp).expect("a cast");
    g.event(CombatEvent::Damage {
        side: Side::Dealt,
        other: Some(3),
        name: "Mosswart Worshipper".into(),
        amount: 120,
        damage_type: DamageType::Fire,
        critical: false,
        share: None,
        location: None,
        spell: Some("Flame Bolt V".into()),
    });
    g.event(CombatEvent::Kill {
        id: 3,
        name: "Mosswart Worshipper".into(),
        own: true,
    });
    g.run(2);
    let kept = g.handle.damage_book_to_keep().expect("learned");
    assert!(
        kept.contains(&format!(
            "D|{WAND}|mosswart worshipper|Mosswart Worshipper|{bolt}|120.0|1|"
        )),
        "{kept}"
    );
    assert!(g.handle.damage_book_to_keep().is_none(), "kept once");
}

/// A cast that brings no word is told in the log with where both bodies stood, and with where the
/// server had one it had elsewhere; one that lands is not.
#[test]
fn a_cast_nothing_is_heard_of_is_logged_with_where_both_stood() {
    let place = |x: f32| crate::Place {
        cell: 0x00AE_0345,
        x,
        y: -20.0,
        z: -12.0,
    };
    let mut mob = monster(1, "Drudge Skulker", 12.0);
    mob.place = Some(place(82.0));
    mob.in_sight = Some(true);
    let mut f = Fight::new(wand(vec![]), vec![mob.clone()]);
    f.character.mana = (100_000, 100_000);
    f.world.obs.position = Some(place(70.0));
    f.field.told.insert(1, place(82.1));
    f.field.told_here = Some(place(66.0));
    f.ghosts = vec![1];
    on(&mut f);
    f.run(60);
    assert!(
        logged(
            &f,
            "cast at Drudge Skulker (0x00000001), 12.0 meters off. The straight line was clear"
        ),
        "{:?}",
        f.commands()
    );
    assert!(logged(
        &f,
        "You were at 0x00AE0345 [70.0 -20.0 -12.0] (the server last said 0x00AE0345 \
         [66.0 -20.0 -12.0], 4.0 meters away) and the monster at 0x00AE0345 [82.0 -20.0 -12.0]."
    ));
    let mut f = Fight::new(wand(vec![]), vec![mob]);
    f.character.mana = (100_000, 100_000);
    f.world.obs.position = Some(place(70.0));
    f.tough(1, 100_000);
    on(&mut f);
    f.run(200);
    assert!(casts(&f).len() > 3, "{:?}", f.commands());
    assert!(!logged(&f, "Nothing was heard of"));
}
