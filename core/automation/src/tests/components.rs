//! The burn model every bot counts components with: what a cast needs in hand, the rounds and
//! casts components last by how often each burns, what a run of casts may run short of, and the
//! stop rule Buff Others keeps. Numbers are worked by hand from the sample's figures: level VII
//! loses 0.15, VI 0.30, V 0.20; a Platinum Scarab burns at 0.03 of that, other scarabs 0.1, a
//! Hyssop and a Red Taper at all of it; the skill over the spell's power scales it down.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use crate::buff::{self, Profile};
use crate::components::{self, Cast};
use crate::heal::{self, Method, Unusable};
use crate::sample::{caster, catalogue, healer};
use crate::{Aim, BuffSettings, Character, HealSettings, School, Vital};

const PLATINUM: u32 = 7;
const HYSSOP: u32 = 20;
const TAPER: u32 = 63;

fn settings(families: &[&str]) -> BuffSettings {
    BuffSettings {
        profiles: vec![Profile {
            name: "Test".into(),
            families: families.iter().map(|s| (*s).to_owned()).collect(),
        }],
        profile: "Test".into(),
        ..BuffSettings::default()
    }
}

fn with_formula(c: &mut Character, spell: u32, formula: &[u32]) {
    let mut book = (*c.book).clone();
    book.formulas.insert(spell, formula.to_vec());
    c.book = Arc::new(book);
}

/// The casts of spells `ids` by `c`.
fn casts(c: &Character, ids: &[u32]) -> Vec<Cast> {
    ids.iter()
        .map(|id| components::cast_of(c, &c.book.catalogue.spells[id]))
        .collect()
}

/// What the old count said: every component of every cast used up.
fn whole_formulas(c: &Character, ids: &[u32]) -> u32 {
    let mut need: BTreeMap<u32, u32> = BTreeMap::new();
    for id in ids {
        for comp in &c.book.formulas[id] {
            *need.entry(*comp).or_insert(0) += 1;
        }
    }
    need.iter()
        .map(|(comp, n)| c.components.get(comp).copied().unwrap_or(0) / n)
        .min()
        .unwrap_or(0)
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn a_cast_needs_in_hand_every_component_its_formula_lists() {
    let mut c = caster(catalogue(1800), 400);
    // Strength Self VII taking two Platinum Scarabs, as a ring spell takes two Diamond Scarabs.
    with_formula(&mut c, 7, &[PLATINUM, PLATINUM, HYSSOP]);
    c.components.insert(PLATINUM, 1);
    assert_eq!(components::lacking(&c, 7), Some(PLATINUM));
    // Auto-Buff falls back to level VI and names what VII lacked.
    let key = c.book.catalogue.family_named("Strength Self")[0];
    let (sp, short) = buff::choose(&c, key, &BuffSettings::default()).expect("a level");
    assert_eq!((sp.id, short), (6, Some(PLATINUM)));
    c.components.insert(PLATINUM, 2);
    assert_eq!(components::lacking(&c, 7), None);
    // The first one short in the formula's order.
    c.components.insert(HYSSOP, 0);
    c.components.insert(TAPER, 0);
    assert_eq!(components::lacking(&c, 1), Some(HYSSOP));
    // Where components aren't required nothing is lacking.
    c.components_required = false;
    assert_eq!(components::lacking(&c, 1), None);
}

#[test]
fn burn_odds_follow_the_loss_the_component_and_the_skill_for_heals_too() {
    let c = healer(400, 0);
    let vi = &c.book.catalogue.vital_spells[&106];
    // Heal Self VI: loss 0.30, power 250 at Life Magic 400.
    assert!(close(
        components::burn_chance(&c, vi, HYSSOP),
        0.3 * 250.0 / 400.0
    ));
    assert!(close(
        components::burn_chance(&c, vi, 6),
        0.3 * 0.1 * 250.0 / 400.0
    ));
    // The school's own skill: Life Magic, whatever Creature Enchantment is.
    let mut low = c.clone();
    low.skills
        .get_mut(&crate::sample::LIFE)
        .expect("life")
        .current = 250;
    assert!(close(components::burn_chance(&low, vi, HYSSOP), 0.3));
    let mut creature = c.clone();
    creature
        .skills
        .get_mut(&crate::sample::CREATURE)
        .expect("creature")
        .current = 1;
    assert!(close(
        components::burn_chance(&creature, vi, HYSSOP),
        0.3 * 250.0 / 400.0
    ));
}

#[test]
fn auto_buffs_rounds_count_how_often_each_component_burns_and_not_every_one() {
    let mut c = caster(catalogue(1800), 400);
    c.components.insert(PLATINUM, 10);
    c.components.insert(HYSSOP, 50);
    c.components.insert(TAPER, 80);
    let s = settings(&["Strength Self", "Focus Self", "Willpower Self"]);
    let e = buff::plan(&c, &s, Duration::ZERO, false, &BTreeMap::new());
    // Three level VII casts a round at 400: a Platinum Scarab 3 x 0.003375 = 0.010125 (987
    // rounds), a Hyssop and a Red Taper 3 x 0.1125 = 0.3375 (50 last 148, 80 last 237).
    let burn = components::per_round(&casts(&c, &[7, 17, 27]));
    assert!(close(burn[&PLATINUM].mean, 0.010_125));
    assert!(close(burn[&HYSSOP].mean, 0.3375));
    let (first, rounds) = components::least(&c.components, &burn).expect("they burn");
    assert_eq!((first, components::whole(rounds)), (HYSSOP, 148));
    assert_eq!(
        components::whole(components::rounds_left(10, &burn[&PLATINUM]).expect("burns")),
        987
    );
    assert_eq!(buff::rounds_left(&c, &e), Some(148));
    // Counting every component of every cast said 3: ten Platinum Scarabs for three casts each.
    assert_eq!(whole_formulas(&c, &[7, 17, 27]), 3);
    // Nothing it takes burns: no count.
    let mut never = c.clone();
    let mut cat = (*never.book.catalogue).clone();
    for s in cat.spells.values_mut() {
        s.component_loss = 0;
    }
    let mut book = (*never.book).clone();
    book.catalogue = Arc::new(cat);
    never.book = Arc::new(book);
    let e = buff::plan(&never, &s, Duration::ZERO, false, &BTreeMap::new());
    assert_eq!(buff::rounds_left(&never, &e), None);
}

#[test]
fn the_last_casts_burn_never_stops_a_round() {
    let mut c = caster(catalogue(1800), 400);
    c.components.insert(PLATINUM, 1);
    // One cast due: the one scarab in hand is enough, whatever it burns after.
    let one = components::to_finish(&casts(&c, &[7]));
    assert!(close(one[&PLATINUM].mean, 0.0));
    assert_eq!(one[&PLATINUM].most, 1);
    assert!(components::short(&c.components, &one).is_empty());
    c.components.insert(PLATINUM, 0);
    assert_eq!(components::short(&c.components, &one), vec![(PLATINUM, 1)]);
    // Two casts due: the first may burn it, 0.003375 + 3 x 0.058 + 1 = 1.18, so two are wanted.
    c.components.insert(PLATINUM, 1);
    let two = components::to_finish(&casts(&c, &[7, 17]));
    assert!(close(two[&PLATINUM].mean, 0.003_375));
    let need = two[&PLATINUM].cautious(1.0);
    assert!(close(
        need,
        0.003_375 + 3.0 * (0.003_375_f64 * (1.0 - 0.003_375)).sqrt() + 1.0
    ));
    assert_eq!(components::short(&c.components, &two), vec![(PLATINUM, 1)]);
    // Auto-Buff says the same of its round: one cast due needs only the scarab in hand.
    let one_due = settings(&["Strength Self"]);
    let e = buff::plan(&c, &one_due, Duration::ZERO, false, &BTreeMap::new());
    assert_eq!(buff::short_of(&c, &e), None);
    let s = settings(&["Strength Self", "Focus Self"]);
    let e = buff::plan(&c, &s, Duration::ZERO, false, &BTreeMap::new());
    assert_eq!(buff::short_of(&c, &e).as_deref(), Some("1 Platinum Scarab"));
    c.components.insert(PLATINUM, 2);
    assert_eq!(buff::short_of(&c, &e), None);
}

#[test]
fn buff_others_stops_at_the_mean_three_deviations_and_one_cast() {
    let c = caster(catalogue(1800), 400);
    // A player of four level VII casts: each Red Taper burns 0.1125 of the time.
    let player = components::per_round(&casts(&c, &[7, 17, 27, 37]));
    let t = player[&TAPER];
    let sd = (4.0 * 0.1125 * (1.0 - 0.1125_f64)).sqrt();
    assert!(close(t.cautious(1.0), 0.45 + 3.0 * sd + 1.0));
    // 3.35 tapers for one player: 3 are refused and 4 taken.
    let carried = |n: u32| BTreeMap::from([(TAPER, n)]);
    let one = BTreeMap::from([(TAPER, t)]);
    assert_eq!(components::covers(&carried(3), &one), Err(TAPER));
    assert_eq!(components::covers(&carried(4), &one), Ok(()));
    // The line and one more: two players, 0.9 + 3 x 0.894 + 1 = 4.58.
    let two = components::add(&[one.clone(), one]);
    assert!(close(
        two[&TAPER].cautious(1.0),
        0.9 + 3.0 * (2.0_f64).sqrt() * sd + 1.0
    ));
    assert_eq!(components::covers(&carried(4), &two), Err(TAPER));
    assert_eq!(components::covers(&carried(5), &two), Ok(()));
}

/// Auto-Heal's list for health.
fn health_plan(c: &Character) -> heal::VitalPlan {
    heal::plans(c, &HealSettings::default(), &BTreeSet::new())
        .into_iter()
        .find(|p| p.vital == Vital::Health)
        .expect("health")
}

#[test]
fn each_heal_spell_says_about_how_many_casts_its_components_last() {
    let mut c = healer(400, 0);
    // Heal Self VI at 400: a Hyssop burns 0.3 x 250/400 = 0.1875 of the time; 31 last 165 casts.
    c.components.insert(HYSSOP, 31);
    let p = health_plan(&c);
    let spell = p
        .usable
        .iter()
        .find(|ch| ch.method == Method::Spells)
        .expect("a spell");
    assert_eq!(spell.what, "Heal Self VI");
    assert_eq!(spell.casts_left, Some(165));
    assert_eq!(
        spell.label(),
        format!(
            "Heal Self VI ({} percent chance, about 165 casts left)",
            spell.percent()
        )
    );
    // Plenty: over 1000.
    c.components.insert(HYSSOP, 1000);
    let p = health_plan(&c);
    let spell = p
        .usable
        .iter()
        .find(|ch| ch.method == Method::Spells)
        .expect("a spell");
    assert!(spell
        .label()
        .ends_with("percent chance, over 1000 casts left)"));
    // Two Hyssops a cast and two carried: one in hand for the last, 1 / 0.375 = 2.7 casts.
    with_formula(&mut c, 106, &[6, HYSSOP, HYSSOP]);
    c.components.insert(HYSSOP, 2);
    let p = health_plan(&c);
    let spell = p
        .usable
        .iter()
        .find(|ch| ch.method == Method::Spells)
        .expect("a spell");
    assert_eq!(spell.casts_left, Some(2));
    // One cast or fewer left reads as one.
    let last = heal::Choice {
        casts_left: Some(1),
        ..spell.clone()
    };
    assert_eq!(
        last.label(),
        format!(
            "Heal Self VI ({} percent chance, 1 cast left)",
            last.percent()
        )
    );
    // A kit says no casts.
    let mut k = healer(400, 300);
    k.components.insert(HYSSOP, 31);
    let p = health_plan(&k);
    let kit = p
        .usable
        .iter()
        .find(|ch| ch.method == Method::Kits)
        .expect("a kit");
    assert_eq!(kit.casts_left, None);
    assert!(!kit.label().contains("casts"));
}

#[test]
fn a_heal_short_of_a_component_its_formula_lists_twice_is_skipped_and_says_so() {
    let mut c = healer(400, 0);
    // Heal Self and Mana to Health Self, every level.
    for id in (101..=106).chain(141..=146) {
        let level = (id - 100) % 40;
        with_formula(&mut c, id, &[level, HYSSOP, HYSSOP]);
    }
    c.components.insert(HYSSOP, 1);
    let p = health_plan(&c);
    assert!(p.usable.iter().all(|ch| ch.method != Method::Spells));
    let why = p
        .unusable
        .iter()
        .find(|(m, _)| *m == Method::Spells)
        .map(|(_, u)| u.clone())
        .expect("why");
    assert_eq!(
        why,
        Unusable::NoComponent {
            spell: "Heal Self VI".into(),
            component: "Hyssop".into(),
            carried: 1,
        }
    );
    assert_eq!(
        why.sentence(),
        "Heal Self VI is skipped because it takes more Hyssops than are left."
    );
    c.components.insert(HYSSOP, 0);
    let p = health_plan(&c);
    let why = p
        .unusable
        .iter()
        .find(|(m, _)| *m == Method::Spells)
        .map(|(_, u)| u.sentence())
        .expect("why");
    assert_eq!(why, "Heal Self VI is skipped because no Hyssop is left.");
}

#[test]
fn every_bot_reads_one_figure_for_a_spell_and_its_aim() {
    // Auto-Buff's casts and Buff Others' come from the same cast of the same spell.
    let c = caster(catalogue(1800), 400);
    let other = c
        .book
        .catalogue
        .family_named("Strength Other")
        .into_iter()
        .find(|k| k.aim == Aim::Other)
        .expect("Strength Other");
    assert_eq!(other.school, School::Creature);
    let sp = &c.book.catalogue.spells[&77];
    let cast = components::cast_of(&c, sp);
    assert_eq!(cast.slots.len(), 3);
    assert!(close(cast.slots[0].chance, 0.003_375));
    assert!(close(cast.slots[1].chance, 0.1125));
    assert_eq!(
        components::casts_left(&c, &cast).map(|(comp, n)| (comp, components::whole(n))),
        // 1000 Hyssops (the lower id of the two at 0.1125) last 8888 casts.
        Some((HYSSOP, 8888))
    );
}
