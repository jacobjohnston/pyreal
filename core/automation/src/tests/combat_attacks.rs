//! Auto-Combat's choice of attack: one scorer for bolts, streaks, rings, blasts, walls, drains and
//! Harm, by damage a cast and the monster's health left; rule styles and shapes, the wand's own
//! element, casts to kill learned, the mana reserve, and debuffs renewed early and cast on every
//! monster first.

use pyreal_plugin_api::combat::DamageType;
use pyreal_plugin_api::BotFeature;

use crate::combat::{CombatSettings, Debuff, MonsterRule, MonsterRules, Shape, SpellKind, Style};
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
        ..CombatSettings::default()
    }
}

fn rule(name: &str) -> MonsterRule {
    MonsterRule {
        name: name.into(),
        ..MonsterRule::default()
    }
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
    let mut f = Fight::new(wand(vec![]), vec![monster(1, "Drudge Skulker", 12.0)]);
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
    let mut f = Fight::new(wand(vec![]), pack(4));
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
    let mut g = Fight::new(wand(vec![]), pack(3));
    ring(&mut g);
    on(&mut g);
    g.run(10);
    assert_eq!(casts_of(&g, RING), 0);
    assert!(casts_of(&g, FLAME_BOLT) > 0);
    // A rule that leaves rings out never casts one.
    let mut bolts = rule("Drudge Skulker");
    bolts.shapes = vec![Shape::Bolt];
    let mut h = Fight::new(wand(vec![bolts]), pack(4));
    ring(&mut h);
    on(&mut h);
    h.run(10);
    assert_eq!(casts_of(&h, RING), 0);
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
fn a_rules_style_and_shapes_decide_how_a_monster_is_fought() {
    // War with a sword held: the wand comes out and bolts go.
    let mut war = rule("Drudge Skulker");
    war.style = Style::War;
    let mut f = Fight::new(
        CombatSettings {
            rules: MonsterRules::new(vec![war]),
            ..CombatSettings::default()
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
    // Drain: only drains and Harm, though bolts would do more.
    let mut drain = rule("Drudge Skulker");
    drain.style = Style::Drain;
    let mut h = Fight::new(wand(vec![drain]), vec![monster(1, "Drudge Skulker", 12.0)]);
    drainer(&mut h);
    on(&mut h);
    h.run(10);
    assert!(casts_of(&h, DRAIN) > 0);
    assert_eq!(casts_of(&h, FLAME_BOLT), 0);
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
            ..CombatSettings::default()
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
    // A monster hurting the character holds the pass back.
    let mut h = Fight::new(settings, three());
    for id in 1..=3 {
        h.tough(id, 100_000);
    }
    on(&mut h);
    for _ in 0..20 {
        h.hit_by(1);
        h.run(1);
    }
    assert!(casts(&h).iter().all(|(_, t)| *t == Some(1)));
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
    // Three in a row: the wall's five balls reach all three, the blast's three bolts too.
    let mut f = Fight::new(wand(vec![]), line(3));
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
    mender_with(wand(vec![]), monster_health)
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
fn a_drain_counts_the_health_it_gives_back_under_the_drain_line_whatever_the_resume_line() {
    let first = |drain_under: f32, health: u32| {
        let mut f = mender_with(
            CombatSettings {
                drain_under,
                resume_at: 0.5,
                ..wand(vec![])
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
    assert!((CombatSettings::default().drain_under - 0.8).abs() < f32::EPSILON);
}

/// Drain Health Other at `level`'s id.
fn drain_id(level: u32) -> u32 {
    0x1030 + level
}

/// A mage knowing Drain Health Other at `levels`, beside the sample's bolts, against a monster
/// with `health`.
fn drain_levels(levels: &[u32], health: i32) -> Fight {
    let mut f = Fight::new(wand(vec![]), vec![monster(1, "Drudge Skulker", 12.0)]);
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
