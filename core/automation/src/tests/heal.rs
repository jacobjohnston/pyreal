//! Auto-Heal over recorded skill sets and packs and the fake clock: the methods each character can
//! use, kit and spell chances, the choice per vital and its order, holds, the list following the
//! character, priority over buffs, the gate and the run controls.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use pyreal_plugin_api::{AutoDomain, BotFeature, BotRule, DomainRule};

use super::Rig;
use crate::heal::{self, kit_chance, plans, skill_chance, Act, Method, Unusable, HEALING};
use crate::sample::{
    healer, restorative, APPLE, GIFTED_KIT, HANDY_KIT, HEALTH_POTION, MANA_POTION, ME, STAMINA_KIT,
    STAMINA_POTION,
};
use crate::{
    ActivityState, AutoBuff, AutoHeal, BuffSettings, Character, Command, HealSettings, KitRules,
    LineKind, Phase, Profile, RestorativeKind, School, Skill, Stance, Vital, VitalEffect,
};

/// A healer with Healing trained at 300 and Life Magic at 300.
fn with_kits() -> Character {
    healer(300, 300)
}

/// Health a little under its line of 60 percent: 170 of 400 missing.
const HURT: (u32, u32) = (230, 400);

/// A character with neither Healing nor Life Magic.
fn fighter() -> Character {
    let mut c = healer(300, 0);
    c.skills.remove(&School::Life.skill());
    c
}

fn rig(c: &Character) -> Rig {
    rig_with(c, HealSettings::default())
}

fn rig_with(c: &Character, s: HealSettings) -> Rig {
    let mut r = Rig::new();
    r.auto.add(Box::new(AutoHeal::new(s)));
    set(&mut r, c);
    r.on(BotFeature::Vitals).expect("allowed");
    r
}

fn set(r: &mut Rig, c: &Character) {
    r.world.obs.character = Some(Arc::new(c.clone()));
}

fn commands(r: &Rig) -> Vec<String> {
    r.world
        .sent
        .iter()
        .filter_map(|(_, a)| match &a.body {
            crate::Body::Command(c) => Some(c.clone()),
            crate::Body::Line(_) => None,
        })
        .collect()
}

fn kit(item: u32) -> String {
    String::from(Command::UseOn { item, target: ME })
}

fn used(item: u32) -> String {
    String::from(Command::Use(item))
}

fn cast(spell: u32) -> String {
    String::from(Command::Cast {
        spell,
        target: None,
    })
}

fn none() -> BTreeSet<Vital> {
    BTreeSet::new()
}

fn plan(c: &Character, v: Vital) -> heal::VitalPlan {
    plans(c, &HealSettings::default(), &none())
        .into_iter()
        .find(|p| p.vital == v)
        .expect("every vital has a plan")
}

fn methods(p: &heal::VitalPlan) -> Vec<(Method, String)> {
    p.usable
        .iter()
        .map(|c| (c.method, c.what.clone()))
        .collect()
}

fn notes(r: &Rig) -> Vec<String> {
    r.auto
        .status()
        .feature(BotFeature::Vitals)
        .expect("Auto-Heal's row")
        .report
        .notes
        .clone()
}

fn row(r: &Rig) -> crate::Report {
    r.auto
        .status()
        .feature(BotFeature::Vitals)
        .expect("Auto-Heal's row")
        .report
        .clone()
}

/// The last action answered done, and the vital raised as the server would.
fn heals(r: &mut Rig, c: &mut Character, v: Vital, by: u32) {
    r.world.answer_last(Ok(()));
    let (cur, most) = v.of(c);
    let new = (cur + by).min(most);
    match v {
        Vital::Health => c.health.0 = new,
        Vital::Stamina => c.stamina.0 = new,
        Vital::Mana => c.mana.0 = new,
    }
    set(r, c);
}

// Methods from recorded skill sets
// -------------------------------------------------------------------------------------------------

#[test]
fn a_character_without_healing_never_tries_a_kit() {
    let mut c = healer(300, 0);
    assert!(!c.skill(HEALING).trained);
    c.health = (100, 400);
    let p = plan(&c, Vital::Health);
    assert!(p.usable.iter().all(|ch| ch.method != Method::Kits));
    assert!(p.unusable.contains(&(Method::Kits, Unusable::NoHealing)));
    let mut r = rig(&c);
    for _ in 0..40 {
        r.after(0.5);
        if r.world.outstanding.is_empty() {
            continue;
        }
        heals(&mut r, &mut c, Vital::Health, 40);
    }
    let sent = commands(&r);
    assert!(!sent.is_empty(), "it healed");
    for k in [GIFTED_KIT, HANDY_KIT, STAMINA_KIT] {
        assert!(!sent.contains(&kit(k)), "never a kit: {sent:?}");
    }
    assert!(notes(&r).contains(
        &"Healing Kits need the Healing skill, which this character hasn't trained.".to_owned()
    ));
}

#[test]
fn a_character_without_life_magic_never_casts() {
    let mut c = healer(300, 0);
    c.skills.remove(&School::Life.skill());
    c.health = (100, 400);
    c.mana = (50, 400);
    c.stamina = (40, 400);
    for v in Vital::ALL {
        let p = plans(&c, &HealSettings::default(), &none())
            .into_iter()
            .find(|p| p.vital == v)
            .expect("plan");
        assert!(p.usable.iter().all(|ch| ch.method != Method::Spells));
    }
    let mut r = rig(&c);
    r.run(30.0, 0.5);
    let sent = commands(&r);
    assert!(sent.iter().all(|s| !s.starts_with("Cast")), "{sent:?}");
    assert!(sent.contains(&used(HEALTH_POTION)), "{sent:?}");
    assert!(notes(&r).contains(
        &"Life Magic spells need the Life Magic skill, which this character hasn't trained."
            .to_owned()
    ));
}

#[test]
fn a_vital_with_no_method_says_so_on_the_row_and_in_the_log() {
    let mut c = fighter();
    c.restoratives.retain(|i| i.vital != Some(Vital::Stamina));
    let p = plan(&c, Vital::Stamina);
    assert!(p.usable.is_empty());
    let want = "Nothing can restore stamina: no Healing, no stamina spells, no potions or food.";
    assert_eq!(p.nothing().as_deref(), Some(want));
    let mut r = rig(&c);
    r.run(2.0, 0.5);
    assert!(notes(&r).contains(&want.to_owned()), "{:?}", notes(&r));
    let log = r.lines(LineKind::Note);
    assert_eq!(
        log.iter().filter(|l| l.ends_with(want)).count(),
        1,
        "said once in the log: {log:?}"
    );
    // Health still has its potion: no such line for it.
    assert!(!notes(&r)
        .iter()
        .any(|n| n.starts_with("Nothing can restore health")));
    // Under its line with nothing to restore it, the row says so and nothing is sent.
    c.stamina = (10, 400);
    set(&mut r, &c);
    r.run(3.0, 0.5);
    assert!(commands(&r).is_empty());
    assert_eq!(
        row(&r).doing.as_deref(),
        Some("Stamina is under its line and nothing can restore it now.")
    );
}

#[test]
fn a_vital_without_spells_it_can_cast_now_says_that_instead() {
    let mut c = healer(300, 0);
    c.restoratives.clear();
    c.caster = None;
    let p = plan(&c, Vital::Stamina);
    assert!(p.unusable.contains(&(Method::Spells, Unusable::NoCaster)));
    assert_eq!(
        p.nothing().as_deref(),
        Some("Nothing can restore stamina: no Healing, no stamina spell it can cast now, no potions or food.")
    );
}

#[test]
fn a_character_with_healing_starts_on_its_kits() {
    let mut c = with_kits();
    c.health = HURT;
    assert_eq!(
        HealSettings::default().order(&c),
        [Method::Kits, Method::Spells, Method::Potions, Method::Food]
    );
    let p = plan(&c, Vital::Health);
    assert_eq!(p.usable[0].method, Method::Kits);
    assert_eq!(p.choice(50).expect("a choice").act, Act::Kit(GIFTED_KIT));
}

#[test]
fn a_character_without_healing_starts_on_spells_and_potions() {
    let c = healer(300, 0);
    assert_eq!(
        HealSettings::default().order(&c),
        [Method::Spells, Method::Potions, Method::Food, Method::Kits]
    );
    let p = plan(&c, Vital::Health);
    assert_eq!(
        methods(&p),
        [
            (Method::Spells, "Heal Self VI".to_owned()),
            (Method::Potions, "Health Potion".to_owned())
        ]
    );
    let p = plan(&fighter(), Vital::Health);
    assert_eq!(methods(&p), [(Method::Potions, "Health Potion".to_owned())]);
}

#[test]
fn the_players_order_wins_over_the_default() {
    let c = with_kits();
    let s = HealSettings {
        order: Some(vec![Method::Potions]),
        ..HealSettings::default()
    };
    assert_eq!(
        s.order(&c),
        [Method::Potions, Method::Kits, Method::Spells, Method::Food]
    );
}

#[test]
fn mana_is_watched_only_for_a_character_with_a_magic_skill() {
    let s = HealSettings::default();
    assert_eq!(s.line(Vital::Mana, &with_kits()), Some(heal::MANA_BELOW));
    let mut melee = fighter();
    melee
        .skills
        .retain(|_, sk| !sk.name.contains("Enchantment"));
    assert_eq!(s.line(Vital::Mana, &melee), None);
    let set = HealSettings {
        mana_below: Some(20),
        ..s
    };
    assert_eq!(set.line(Vital::Mana, &melee), Some(20));
    melee.mana = (0, 100);
    let mut r = rig(&melee);
    r.run(5.0, 0.5);
    assert!(!commands(&r).contains(&used(MANA_POTION)));
    assert!(row(&r)
        .settings
        .expect("settings")
        .contains("Mana is not watched, as this character has no magic skill trained."));
}

// Chances
// -------------------------------------------------------------------------------------------------

#[test]
fn a_kits_chance_follows_the_skill_the_kits_bonus_and_the_amount_missing() {
    let mut c = healer(300, 200);
    c.stance = Stance::Peace;
    let gifted = restorative(
        1,
        "Gifted Healing Kit",
        RestorativeKind::Kit,
        Vital::Health,
        100,
        1,
    );
    let handy = restorative(
        2,
        "Handy Healing Kit",
        RestorativeKind::Kit,
        Vital::Health,
        50,
        1,
    );
    // End of retail, trained: (200 + 100) * 1.1 = 330 against 150 missing * 2 = 300.
    let want = skill_chance(330, 300, 0.03);
    assert!((kit_chance(&c, &gifted, 150) - want).abs() < 1e-9);
    assert!((want - 0.711).abs() < 0.001, "{want}");
    // A better kit, more skill or less missing: a better chance.
    assert!(kit_chance(&c, &gifted, 150) > kit_chance(&c, &handy, 150));
    assert!(kit_chance(&c, &gifted, 100) > kit_chance(&c, &gifted, 150));
    let mut better = c.clone();
    better.skills.get_mut(&HEALING).expect("Healing").current = 300;
    assert!(kit_chance(&better, &gifted, 150) > kit_chance(&c, &gifted, 150));
    // Specialized: times 1.5, (300) * 1.5 = 450.
    let mut spec = c.clone();
    spec.specialized.insert(HEALING);
    assert!((kit_chance(&spec, &gifted, 150) - skill_chance(450, 300, 0.03)).abs() < 1e-9);
    // Untrained: no chance.
    assert!(kit_chance(&healer(300, 0), &gifted, 10) < f64::EPSILON);
}

#[test]
fn a_kit_is_harder_in_a_fighting_stance_and_more_so_before_2014() {
    let mut c = healer(300, 200);
    let gifted = restorative(
        1,
        "Gifted Healing Kit",
        RestorativeKind::Kit,
        Vital::Health,
        100,
        1,
    );
    c.stance = Stance::Peace;
    let peace = kit_chance(&c, &gifted, 150);
    for s in [Stance::Melee, Stance::Missile, Stance::Magic] {
        c.stance = s;
        // 150 * 2 * 1.1 = 330 against 330.
        assert!((kit_chance(&c, &gifted, 150) - 0.5).abs() < 1e-9, "{s:?}");
    }
    assert!(peace > 0.5);
    c.kit_rules = KitRules::BEFORE_2014;
    c.stance = Stance::Peace;
    // Before 2014 the skill counts as it is: 300 against 300.
    assert!((kit_chance(&c, &gifted, 150) - 0.5).abs() < 1e-9);
    c.stance = Stance::Melee;
    // And combat is times 1.3: 300 against 390.
    assert!((kit_chance(&c, &gifted, 150) - skill_chance(300, 390, 0.03)).abs() < 1e-9);
}

#[test]
fn a_spells_chance_follows_life_magic_and_the_row_shows_each_chance() {
    let mut c = healer(260, 0);
    // 101 Hyssops, each Heal Self V burning one 0.2 x 200/260 of the time: 656 casts.
    c.components.insert(20, 101);
    let p = plan(&c, Vital::Health);
    let spell = &p.usable[0];
    // 260 is not 20 over Heal Self VI's 250, so Heal Self V (200) is the reliable one.
    assert_eq!(spell.what, "Heal Self V");
    assert!((spell.chance - heal::spell_chance(260, 200)).abs() < 1e-9);
    assert_eq!(
        spell.label(),
        format!(
            "Heal Self V ({} percent chance, about 656 casts left)",
            spell.percent()
        )
    );
    let mut r = rig(&c);
    r.after(0.5);
    let settings = row(&r).settings.expect("settings");
    assert!(
        settings.contains(
            "When health is under 60 percent: Heal Self V (99 percent chance, about 656 casts left), then Health Potion."
        ),
        "{settings}"
    );
}

// The choice per vital
// -------------------------------------------------------------------------------------------------

#[test]
fn each_vital_gets_its_own_method_in_order() {
    let mut c = healer(300, 0);
    c.stamina = (400, 400);
    let s = HealSettings::default();
    let all = plans(&c, &s, &none());
    let first: Vec<(Vital, String)> = all
        .iter()
        .map(|p| (p.vital, p.choice(50).expect("a choice").what.clone()))
        .collect();
    assert_eq!(
        first,
        [
            (Vital::Health, "Heal Self VI".to_owned()),
            (Vital::Stamina, "Revitalize Self VI".to_owned()),
            (Vital::Mana, "Mana Boost Self VI".to_owned()),
        ]
    );
    // Moving spells are kept for after the restoring ones.
    let mana = &all[2];
    assert_eq!(
        methods(mana),
        [
            (Method::Spells, "Mana Boost Self VI".to_owned()),
            (Method::Potions, "Mana Potion".to_owned())
        ]
    );
}

#[test]
fn a_spell_moving_points_is_used_only_while_the_source_stays_over_its_line() {
    let mut c = healer(300, 0);
    let mut book = (*c.book).clone();
    // Only Stamina to Mana Self is known for mana.
    book.known.retain(|id| !(121..=126).contains(id));
    c.book = Arc::new(book);
    c.restoratives.retain(|i| i.vital != Some(Vital::Mana));
    c.mana = (100, 400);
    c.stamina = (400, 400);
    let p = plan(&c, Vital::Mana);
    assert_eq!(p.usable[0].what, "Stamina to Mana Self VI");
    // Half of 200 is 100, under stamina's line of 30 percent of 400 (120).
    c.stamina = (200, 400);
    let p = plan(&c, Vital::Mana);
    assert!(p.usable.is_empty());
    assert_eq!(
        p.unusable,
        [
            (
                Method::Spells,
                Unusable::SourceLow {
                    spell: "Stamina to Mana Self VI".into(),
                    from: Vital::Stamina
                }
            ),
            (Method::Potions, Unusable::NoPotion(Vital::Mana)),
            (Method::Food, Unusable::NoFood(Vital::Mana)),
            (Method::Kits, Unusable::NoHealing),
        ]
    );
}

#[test]
fn a_surer_method_later_in_the_order_wins_when_the_first_is_unlikely() {
    let mut c = healer(300, 60);
    c.health = (10, 400);
    let p = plan(&c, Vital::Health);
    let k = &p.usable[0];
    assert_eq!(k.method, Method::Kits);
    assert!(k.percent() < 50, "{}", k.percent());
    // The spell comes next and is sure.
    assert_eq!(p.choice(50).expect("a choice").method, Method::Spells);
    // With nothing surer, the likeliest is used.
    c.skills.remove(&School::Life.skill());
    c.restoratives.retain(|i| i.kind == RestorativeKind::Kit);
    let p = plan(&c, Vital::Health);
    assert_eq!(p.choice(50).expect("a choice").act, Act::Kit(GIFTED_KIT));
}

#[test]
fn the_potion_that_fits_the_amount_missing_is_drunk() {
    let mut c = fighter();
    c.restoratives.push(restorative(
        0x5000_0033,
        "Major Health Potion",
        RestorativeKind::Potion,
        Vital::Health,
        150,
        2,
    ));
    c.health = (200, 400);
    // 200 missing: the biggest, as none covers it.
    assert_eq!(
        plan(&c, Vital::Health).usable[0].what,
        "Major Health Potion"
    );
    // Under the line at 230: 170 missing; still the bigger one.
    c.health = (230, 400);
    assert_eq!(
        plan(&c, Vital::Health).usable[0].what,
        "Major Health Potion"
    );
    let mut d = fighter();
    d.restoratives.push(restorative(
        0x5000_0033,
        "Major Health Potion",
        RestorativeKind::Potion,
        Vital::Health,
        500,
        2,
    ));
    d.health = (230, 400);
    // 170 missing: the smallest that covers it.
    assert_eq!(
        plan(&d, Vital::Health).usable[0].what,
        "Major Health Potion"
    );
    d.health = (370, 400);
    // The line's 160 missing is what it is chosen for even when barely hurt.
    assert_eq!(
        plan(&d, Vital::Health).usable[0].what,
        "Major Health Potion"
    );
}

#[test]
fn health_comes_before_stamina_and_mana() {
    let mut c = with_kits();
    c.health = HURT;
    c.stamina = (50, 200);
    c.mana = (50, 400);
    let mut r = rig(&c);
    r.after(0.5);
    assert_eq!(commands(&r), [kit(GIFTED_KIT)]);
    heals(&mut r, &mut c, Vital::Health, 300);
    r.run(1.0, 0.5);
    assert_eq!(commands(&r)[1], kit(STAMINA_KIT));
    heals(&mut r, &mut c, Vital::Stamina, 300);
    r.run(1.5, 0.5);
    // Mana's first method is its spell, in the magic stance the sample stands in: with 50 mana,
    // the best one it can pay for (Mana Boost Self IV, 45).
    assert_eq!(commands(&r)[2], cast(124));
}

#[test]
fn a_heal_waits_to_see_the_vital_rise_before_another() {
    let mut c = fighter();
    c.health = (100, 400);
    let mut r = rig(&c);
    r.after(0.5);
    assert_eq!(commands(&r), [used(HEALTH_POTION)]);
    r.world.answer_last(Ok(()));
    // The vital has not risen yet: nothing more for a while.
    r.run(3.0, 0.5);
    assert_eq!(commands(&r).len(), 1);
    c.health = (150, 400);
    set(&mut r, &c);
    r.run(1.0, 0.5);
    assert_eq!(commands(&r), [used(HEALTH_POTION), used(HEALTH_POTION)]);
}

#[test]
fn a_heal_that_never_raises_the_vital_is_tried_again_and_left_after_five() {
    let mut c = with_kits();
    c.restoratives
        .retain(|i| i.id == GIFTED_KIT || i.id == HEALTH_POTION);
    c.skills.remove(&School::Life.skill());
    c.health = HURT;
    let mut r = rig(&c);
    let mut kits = 0;
    for _ in 0..80 {
        r.after(0.5);
        if !r.world.outstanding.is_empty() {
            if commands(&r).last() == Some(&kit(GIFTED_KIT)) {
                kits += 1;
            }
            r.world.answer_last(Ok(()));
        }
    }
    assert_eq!(kits, 5, "{:?}", commands(&r));
    assert!(commands(&r).contains(&used(HEALTH_POTION)));
    assert!(notes(&r).contains(
        &"Gifted Healing Kit did not restore health 5 times in a row. It is tried again in 2 minutes."
            .to_owned()
    ));
}

#[test]
fn a_use_the_client_keeps_refusing_is_left_after_five() {
    let mut c = fighter();
    c.health = (100, 400);
    let mut r = rig(&c);
    for _ in 0..30 {
        r.after(0.5);
        if !r.world.outstanding.is_empty() {
            r.world.answer_last(Err("refused by the client"));
        }
    }
    assert_eq!(commands(&r), vec![used(HEALTH_POTION); 5]);
    assert!(notes(&r).contains(
        &"The client would not use Health Potion 5 times in a row. It is tried again in 2 minutes."
            .to_owned()
    ));
}

#[test]
fn a_fizzle_is_cast_again_and_too_little_mana_waits() {
    let mut c = healer(300, 0);
    c.restoratives.clear();
    c.health = (100, 400);
    let mut r = rig(&c);
    r.after(0.5);
    assert_eq!(commands(&r), [cast(106)]);
    r.world.answer_last(Err("your spell fizzled"));
    r.run(1.5, 0.5);
    assert_eq!(commands(&r), [cast(106), cast(106)]);
    r.world.answer_last(Err("failed (0x0401)"));
    r.run(5.0, 0.5);
    assert_eq!(commands(&r).len(), 2, "it waits for mana");
    assert!(notes(&r).contains(&"Auto-Heal waits for mana to cast.".to_owned()));
    r.run(6.0, 0.5);
    assert_eq!(commands(&r).len(), 3);
}

#[test]
fn a_cast_from_peace_goes_into_the_magic_stance_and_back() {
    let mut c = healer(300, 0);
    c.restoratives.clear();
    c.stance = Stance::Peace;
    c.health = (100, 400);
    let mut r = rig(&c);
    r.after(0.5);
    assert_eq!(commands(&r), [String::from(Command::Fight(true))]);
    r.world.answer_last(Ok(()));
    c.stance = Stance::Magic;
    set(&mut r, &c);
    r.run(1.0, 0.5);
    assert_eq!(commands(&r)[1], cast(106));
    heals(&mut r, &mut c, Vital::Health, 300);
    r.run(2.0, 0.5);
    assert_eq!(commands(&r)[2], String::from(Command::Fight(false)));
}

#[test]
fn item_use_waits_only_for_item_readiness_and_never_for_the_stance() {
    for stance in [Stance::Peace, Stance::Melee, Stance::Missile, Stance::Magic] {
        let mut c = fighter();
        c.stance = stance;
        c.health = (100, 400);
        c.items_ready = false;
        let mut r = rig(&c);
        r.run(2.0, 0.5);
        assert!(commands(&r).is_empty(), "{stance:?}: waits for the swing");
        c.items_ready = true;
        set(&mut r, &c);
        r.after(0.5);
        assert_eq!(commands(&r), [used(HEALTH_POTION)], "{stance:?}");
        let a = &r.world.sent[0].1;
        assert_eq!(a.domain, Some(AutoDomain::Heal));
    }
}

#[test]
fn a_kit_is_used_on_the_character_itself_in_the_heal_domain() {
    let mut c = with_kits();
    c.health = HURT;
    let mut r = rig(&c);
    r.after(0.5);
    let (_, a) = &r.world.sent[0];
    assert_eq!(commands(&r), [kit(GIFTED_KIT)]);
    assert_eq!(a.domain, Some(AutoDomain::Heal));
    assert_eq!(a.what, "using Gifted Healing Kit on health");
}

// Holds, the list following the character, reading items
// -------------------------------------------------------------------------------------------------

#[test]
fn a_held_vital_is_not_restored_until_let_go() {
    let mut c = with_kits();
    c.stamina = (50, 200);
    let mut r = rig(&c);
    r.auto.set_toggle(BotFeature::Vitals, 1, true);
    r.run(3.0, 0.5);
    assert!(commands(&r).is_empty(), "{:?}", commands(&r));
    let rep = row(&r);
    assert!(rep.toggles[1].on);
    assert_eq!(rep.toggles[1].label, "Hold stamina");
    assert!(rep
        .settings
        .expect("settings")
        .contains("Stamina is held for now."));
    assert!(r
        .lines(LineKind::Note)
        .iter()
        .any(|l| l == "Auto-Heal: Stamina is held. It isn't restored until you let it go."));
    // Health is not held.
    c.health = HURT;
    set(&mut r, &c);
    r.run(1.0, 0.5);
    assert_eq!(commands(&r), [kit(GIFTED_KIT)]);
    heals(&mut r, &mut c, Vital::Health, 300);
    r.run(1.0, 0.5);
    r.auto.set_toggle(BotFeature::Vitals, 1, false);
    r.run(1.0, 0.5);
    assert_eq!(commands(&r)[1], kit(STAMINA_KIT));
    assert!(!row(&r).toggles[1].on);
}

#[test]
fn the_list_is_rebuilt_when_skills_spells_or_the_pack_change() {
    let mut c = healer(300, 0);
    c.health = (390, 400);
    let mut r = rig(&c);
    r.after(0.5);
    let first = row(&r).settings.expect("settings");
    assert!(
        first.contains("When health is under 60 percent: Heal Self VI"),
        "{first}"
    );
    assert!(!first.contains("Healing Kit"));
    // Healing trained: kits first.
    c.skills.insert(
        HEALING,
        Skill {
            name: "Healing".into(),
            current: 250,
            trained: true,
        },
    );
    set(&mut r, &c);
    r.after(1.0);
    let s = row(&r).settings.expect("settings");
    assert!(
        s.contains("When health is under 60 percent: Gifted Healing Kit ("),
        "{s}"
    );
    assert!(!notes(&r).iter().any(|n| n.starts_with("Healing Kits need")));
    // A spell forgotten: the next level down.
    let mut book = (*c.book).clone();
    book.known.remove(&106);
    c.book = Arc::new(book);
    set(&mut r, &c);
    r.after(1.0);
    let s = row(&r).settings.expect("settings");
    assert!(s.contains("then Heal Self V ("), "{s}");
    // The last potion drunk: gone from the list.
    c.restoratives.retain(|i| i.id != HEALTH_POTION);
    set(&mut r, &c);
    r.after(1.0);
    let s = row(&r).settings.expect("settings");
    assert!(!s.contains("Health Potion"), "{s}");
    // Components out: the spell goes and says why.
    c.components.insert(20, 0);
    set(&mut r, &c);
    r.after(1.0);
    assert!(notes(&r).contains(&"Heal Self V is skipped because no Hyssop is left.".to_owned()));
}

#[test]
fn unread_items_are_read_once_a_name_while_nothing_is_low() {
    let mut c = fighter();
    for r in &mut c.restoratives {
        r.read = false;
        r.vital = None;
        r.boost = None;
    }
    c.restoratives.push(heal::Restorative {
        id: 0x5000_0050,
        ..c.restoratives[3].clone()
    });
    let mut r = rig(&c);
    for _ in 0..40 {
        r.after(0.5);
        if !r.world.outstanding.is_empty() {
            r.world.answer_last(Ok(()));
        }
    }
    let reads: Vec<String> = commands(&r);
    let names = c.restoratives.len() - 1;
    assert_eq!(reads.len(), names, "{reads:?}");
    assert!(reads.iter().all(|s| s.starts_with("Appraise")));
    assert!(!reads.contains(&String::from(Command::Appraise(0x5000_0050))));
    // Once one is read, its namesakes take its values.
    c.restoratives[3].read = true;
    c.restoratives[3].vital = Some(Vital::Health);
    c.restoratives[3].boost = Some(50);
    c.health = (100, 400);
    let p = plan(&c, Vital::Health);
    assert_eq!(methods(&p), [(Method::Potions, "Health Potion".to_owned())]);
}

#[test]
fn an_item_not_yet_read_is_read_while_a_vital_waits_for_it() {
    let mut c = fighter();
    c.restoratives.retain(|i| i.id == APPLE);
    c.restoratives[0].read = false;
    c.restoratives[0].vital = None;
    c.restoratives[0].boost = None;
    c.stamina = (50, 400);
    let mut r = rig(&c);
    r.after(0.5);
    assert_eq!(commands(&r), [String::from(Command::Appraise(APPLE))]);
    r.world.answer_last(Ok(()));
    c.restoratives[0] = restorative(
        APPLE,
        "Apple",
        RestorativeKind::Food,
        Vital::Stamina,
        10,
        12,
    );
    set(&mut r, &c);
    r.run(1.0, 0.5);
    assert_eq!(commands(&r)[1], used(APPLE));
}

#[test]
fn a_vital_nothing_restores_does_not_hold_up_the_next_one() {
    let mut c = fighter();
    c.restoratives.retain(|i| i.vital == Some(Vital::Stamina));
    c.health = (100, 400);
    c.stamina = (50, 400);
    let mut r = rig(&c);
    r.after(0.5);
    assert_eq!(commands(&r), [used(STAMINA_POTION)]);
}

#[test]
fn the_row_says_what_it_is_doing() {
    let mut c = with_kits();
    let mut r = rig(&c);
    r.after(0.5);
    assert_eq!(
        row(&r).doing.as_deref(),
        Some("Every vital it watches is above its line.")
    );
    c.health = (300, 400);
    c.stamina = (50, 200);
    c.skills.remove(&School::Life.skill());
    set(&mut r, &c);
    r.after(1.0);
    let d = row(&r).doing.expect("doing");
    assert!(
        d.starts_with("Using Lesser Stamina Kit on stamina ("),
        "{d}"
    );
    assert!(d.ends_with(" percent chance)."), "{d}");
    let t: Vec<String> = row(&r).toggles.iter().map(|t| t.label.clone()).collect();
    assert_eq!(t, ["Hold health", "Hold stamina", "Hold mana"]);
}

#[test]
fn the_skill_curve_is_the_games_logistic_curve() {
    // 1 - 1 / (1 + e^(f * (skill - difficulty))), with e^x from its known values.
    assert!((skill_chance(100, 100, 0.03) - 0.5).abs() < 1e-12);
    let e = std::f64::consts::E;
    // e^0.9 = 2.45960311115695.
    assert!(
        (skill_chance(130, 100, 0.03) - (1.0 - 1.0 / (1.0 + 2.459_603_111_156_95))).abs() < 1e-12
    );
    assert!((skill_chance(200, 100, 0.07) - (1.0 - 1.0 / (1.0 + e.powi(7)))).abs() < 1e-12);
    assert!((skill_chance(100, 200, 0.07) - (1.0 - 1.0 / (1.0 + e.powi(-7)))).abs() < 1e-12);
    assert!(skill_chance(2000, 0, 0.07) > 0.999_999);
    assert!(skill_chance(0, 2000, 0.07) < 1e-6);
}

#[test]
fn a_spell_description_says_what_it_does_to_a_vital() {
    assert_eq!(
        VitalEffect::read("Restores 51-100 points of the caster's Health."),
        Some(VitalEffect::Restore {
            vital: Vital::Health,
            low: 51,
            high: 100
        })
    );
    assert_eq!(
        VitalEffect::read(
            "Drains one-half of the caster's Stamina and gives 120% of that to his/her Mana (maximum of 200)."
        ),
        Some(VitalEffect::Move {
            from: Vital::Stamina,
            to: Vital::Mana,
            percent: 120,
            most: Some(200)
        })
    );
    assert_eq!(
        VitalEffect::read(
            "Drains one-half of the caster's Mana and gives 200% of that to his/her Health."
        ),
        Some(VitalEffect::Move {
            from: Vital::Mana,
            to: Vital::Health,
            percent: 200,
            most: None
        })
    );
    assert_eq!(
        VitalEffect::read("Drains 4-6 points of the caster's Health."),
        None
    );
    assert_eq!(
        VitalEffect::read("Original Anniversary Celebration Effect."),
        None
    );
}

// Priority, the gate and the run controls
// -------------------------------------------------------------------------------------------------

#[test]
fn auto_heal_goes_before_auto_buff() {
    let mut c = with_kits();
    c.health = HURT;
    let mut r = Rig::new();
    r.auto.add(Box::new(AutoBuff::new(BuffSettings {
        profiles: vec![Profile {
            name: "Test".into(),
            families: vec!["Strength Self".into()],
        }],
        profile: "Test".into(),
        ..BuffSettings::default()
    })));
    r.auto.add(Box::new(AutoHeal::new(HealSettings::default())));
    set(&mut r, &c);
    r.on(BotFeature::SelfBuff).expect("allowed");
    r.on(BotFeature::Vitals).expect("allowed");
    r.after(0.5);
    assert_eq!(commands(&r), [kit(GIFTED_KIT)]);
    assert!(r
        .lines(LineKind::Decision)
        .iter()
        .any(|l| l.starts_with("Chose Auto-Heal: ")));
    heals(&mut r, &mut c, Vital::Health, 300);
    r.run(1.5, 0.5);
    // With health up the buff goes.
    assert!(commands(&r)[1].starts_with("Cast"), "{:?}", commands(&r));
    // Mid buff round, health falls: the heal goes next.
    r.world.answer_last(Ok(()));
    c.health = HURT;
    set(&mut r, &c);
    r.run(1.0, 0.5);
    assert_eq!(commands(&r)[2], kit(GIFTED_KIT));
}

#[test]
fn the_gate_refuses_auto_heal_when_vitals_or_its_domains_are_denied() {
    for (rules, domains) in [
        (vec![(BotFeature::Vitals, BotRule::Deny)], vec![]),
        (vec![], vec![(AutoDomain::Heal, DomainRule::Deny)]),
        (vec![], vec![(AutoDomain::Buff, DomainRule::Deny)]),
    ] {
        let mut c = with_kits();
        c.health = (100, 400);
        let mut r = Rig::new();
        r.auto.add(Box::new(AutoHeal::new(HealSettings::default())));
        set(&mut r, &c);
        r.world.set_policy(&rules, &domains);
        let err = r
            .on(BotFeature::Vitals)
            .expect_err("refused on switching on");
        assert!(!err.is_empty());
        assert!(matches!(r.state("auto-heal"), ActivityState::Refused(_)));
        r.run(3.0, 0.5);
        assert!(r.world.sent.is_empty());
    }
}

#[test]
fn a_rule_changed_while_on_stops_auto_heal_before_its_next_use() {
    let mut c = with_kits();
    c.health = (100, 400);
    let mut r = rig(&c);
    r.after(0.5);
    assert_eq!(commands(&r).len(), 1);
    heals(&mut r, &mut c, Vital::Health, 300);
    r.world
        .set_policy(&[], &[(AutoDomain::Heal, DomainRule::Deny)]);
    c.health = (100, 400);
    set(&mut r, &c);
    r.run(3.0, 0.5);
    assert_eq!(commands(&r).len(), 1, "nothing more once refused");
    assert!(!r.auto.is_on(BotFeature::Vitals));
    assert!(!r.lines(LineKind::Refusal).is_empty());
}

#[test]
fn at_the_keyboard_auto_heal_waits_while_the_player_is_away() {
    let mut c = with_kits();
    let mut r = Rig::new();
    r.auto.add(Box::new(AutoHeal::new(HealSettings::default())));
    set(&mut r, &c);
    r.world
        .set_policy(&[(BotFeature::Vitals, BotRule::Attended)], &[]);
    r.on(BotFeature::Vitals).expect("allowed while attended");
    // Away longer than the attended time: a heal waits.
    let away = r.world.policy.bots.attended_for() + Duration::from_secs(5);
    r.run(away.as_secs_f64(), 1.0);
    c.health = HURT;
    set(&mut r, &c);
    r.run(3.0, 0.5);
    assert!(commands(&r).is_empty());
    assert!(r.lines(LineKind::Stop).iter().any(|l| l.starts_with(
        "Auto-Heal waits until you are back at the keyboard. This server allows it only while you are at the keyboard"
    )));
    // Back: it heals.
    r.auto.note_input(crate::InputKind::Other);
    r.run(1.0, 0.5);
    assert_eq!(commands(&r), [kit(GIFTED_KIT)]);
}

#[test]
fn pause_stop_all_and_panic_mid_heal_stop_it() {
    for how in ["pause", "stop", "panic"] {
        let mut c = healer(300, 0);
        c.restoratives.clear();
        c.health = (100, 400);
        let mut r = rig(&c);
        r.after(0.5);
        assert_eq!(commands(&r), [cast(106)], "{how}");
        match how {
            "pause" => r.auto.pause(&mut r.world),
            "stop" => r.auto.stop_all(&mut r.world),
            _ => r.auto.panic(&mut r.world),
        }
        r.world.answer_last(Ok(()));
        r.run(10.0, 0.5);
        assert_eq!(commands(&r).len(), 1, "{how}: no more heals");
        match how {
            "pause" => {
                assert!(matches!(r.auto.phase(), Phase::Paused { .. }));
                assert!(r.world.count("halt") >= 1);
                r.auto.resume();
                r.run(1.0, 0.5);
                assert_eq!(commands(&r).len(), 2, "resumed");
            }
            "stop" => {
                assert!(matches!(r.auto.phase(), Phase::Stopped(_)));
                assert!(!r.auto.is_on(BotFeature::Vitals));
            }
            _ => {
                assert!(matches!(r.auto.phase(), Phase::Stopped(_)));
                assert!(r.world.count("peace") >= 1);
            }
        }
    }
}

#[test]
fn a_refusal_from_the_client_waits_a_minute() {
    let mut c = fighter();
    c.health = (100, 400);
    let mut r = rig(&c);
    r.world.refuse_send = Some("the client is busy".into());
    r.run(2.0, 0.5);
    r.world.refuse_send = None;
    let before = commands(&r).len();
    r.run(30.0, 0.5);
    assert_eq!(commands(&r).len(), before, "it waits");
    assert!(notes(&r)
        .iter()
        .any(|n| n.starts_with("Auto-Heal waits a minute")));
    r.run(31.0, 0.5);
    assert!(commands(&r).len() > before);
}

#[test]
fn food_restores_stamina_when_nothing_comes_before_it() {
    let mut c = fighter();
    c.restoratives
        .retain(|i| i.id == APPLE || i.id == STAMINA_POTION);
    c.restoratives.retain(|i| i.id == APPLE);
    c.stamina = (50, 400);
    let mut r = rig(&c);
    r.after(0.5);
    assert_eq!(commands(&r), [used(APPLE)]);
    assert_eq!(row(&r).doing.as_deref(), Some("Eating Apple for stamina."));
}

#[test]
fn the_kits_potions_and_food_named_are_used_first_where_the_pack_holds_them() {
    let mut c = fighter();
    c.restoratives.push(restorative(
        0x5000_0033,
        "Major Health Potion",
        RestorativeKind::Potion,
        Vital::Health,
        150,
        2,
    ));
    c.restoratives.push(restorative(
        0x5000_0034,
        "Health Elixir",
        RestorativeKind::Potion,
        Vital::Health,
        500,
        2,
    ));
    c.health = HURT;
    let named = |items: &[&str]| HealSettings {
        items: items.iter().map(|s| (*s).to_owned()).collect(),
        ..HealSettings::default()
    };
    let first = |s: &HealSettings| {
        plans(&c, s, &none())
            .into_iter()
            .find(|p| p.vital == Vital::Health)
            .map(|p| p.usable[0].what.clone())
    };
    assert_eq!(
        first(&HealSettings::default()).as_deref(),
        Some("Health Elixir")
    );
    assert_eq!(
        first(&named(&["major health potion"])).as_deref(),
        Some("Major Health Potion")
    );
    // Named but not in the pack: the others still serve.
    assert_eq!(
        first(&named(&["Mana Potion"])).as_deref(),
        Some("Health Elixir")
    );
}
