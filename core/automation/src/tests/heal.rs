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
    STAMINA_POTION, SWORD, WAND,
};
use crate::{
    ActivityState, AutoBuff, AutoHeal, BuffSettings, Character, Command, HealSettings, KitRules,
    LineKind, Phase, Profile, RestorativeKind, School, Skill, Stance, Vital, VitalEffect,
    VitalSpell,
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
fn with_potions_off_none_is_drunk() {
    let c = fighter();
    let mut s = HealSettings::default();
    s.set("use_potions", "no").expect("taken");
    assert!(!s.use_potions);
    let health = plans(&c, &s, &none())
        .into_iter()
        .find(|p| p.vital == Vital::Health);
    assert!(health.is_none_or(|p| p.usable.iter().all(|u| u.method != Method::Potions)));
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
    assert_eq!(
        s.fight_line(Vital::Mana, &with_kits()),
        Some(heal::MANA_BELOW)
    );
    // Topped off to 95 between fights.
    assert_eq!(s.line(Vital::Mana, &with_kits()), Some(95));
    let mut melee = fighter();
    melee
        .skills
        .retain(|_, sk| !sk.name.contains("Enchantment"));
    assert_eq!(s.line(Vital::Mana, &melee), None);
    let set = HealSettings {
        mana_below: Some(20),
        ..s
    };
    assert_eq!(set.fight_line(Vital::Mana, &melee), Some(20));
    assert_eq!(set.line(Vital::Mana, &melee), Some(95));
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
            "When health is under 60 percent in a fight or 95 percent between fights: Heal Self V (99 percent chance, about 656 casts left), then Health Potion."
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
    // Half is enough: only stamina not over its floor of 30 percent is spared.
    c.stamina = (200, 400);
    assert_eq!(
        plan(&c, Vital::Mana).usable[0].what,
        "Stamina to Mana Self VI"
    );
    c.stamina = (120, 400);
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
    // Over the emergency line, where kits and potions would come first.
    c.health = (130, 400);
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
    // In a fight, the line's 160 missing is what it is chosen for even when barely hurt.
    d.fighting = true;
    assert_eq!(
        plan(&d, Vital::Health).usable[0].what,
        "Major Health Potion"
    );
    // Between fights, the top-off line's 20.
    d.fighting = false;
    assert_eq!(plan(&d, Vital::Health).usable[0].what, "Health Potion");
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
fn a_heal_smaller_than_the_blows_taken_meanwhile_is_never_left_as_a_miss() {
    let mut c = with_kits();
    c.restoratives.retain(|i| i.id == GIFTED_KIT);
    c.skills.remove(&School::Life.skill());
    c.health = HURT;
    let mut r = rig(&c);
    let mut kits = 0;
    for _ in 0..120 {
        r.after(0.5);
        if !r.world.outstanding.is_empty() {
            kits += 1;
            // The kit heals 30 and a blow takes 40 in the same moment: health falls.
            r.world.answer_last(Ok(()));
            c.health.0 = c.health.0.saturating_sub(10);
            set(&mut r, &c);
        }
    }
    assert!(kits > 5, "{:?}", commands(&r));
    let log = r.lines(LineKind::Note);
    assert!(
        !log.iter().any(|n| n.contains("did not restore")),
        "{log:?}"
    );
}

#[test]
fn a_heal_that_lands_between_blows_counts_as_working() {
    let mut c = with_kits();
    c.restoratives.retain(|i| i.id == GIFTED_KIT);
    c.skills.remove(&School::Life.skill());
    c.health = HURT;
    let mut r = rig(&c);
    // Four uses with no rise and no blow: four misses.
    let mut uses = 0;
    while uses < 4 {
        r.after(0.5);
        if !r.world.outstanding.is_empty() {
            uses += 1;
            r.world.answer_last(Ok(()));
        }
    }
    // The fifth: a blow while waiting, then the heal lands above the blow but under where it was.
    loop {
        r.after(0.5);
        if !r.world.outstanding.is_empty() {
            r.world.answer_last(Ok(()));
            break;
        }
    }
    c.health.0 = 180;
    set(&mut r, &c);
    r.after(0.5);
    c.health.0 = 210;
    set(&mut r, &c);
    r.after(0.5);
    // It worked, so the count of misses starts again: four more are not enough to leave it.
    c.health = HURT;
    set(&mut r, &c);
    let mut more = 0;
    for _ in 0..60 {
        r.after(0.5);
        if !r.world.outstanding.is_empty() {
            more += 1;
            r.world.answer_last(Ok(()));
        }
        if more == 4 {
            break;
        }
    }
    assert_eq!(more, 4, "never set aside, so four more uses in 30 seconds");
    r.run(6.0, 0.5);
    let log = r.lines(LineKind::Note);
    assert!(
        !log.iter().any(|n| n.contains("did not restore")),
        "{log:?}"
    );
}

#[test]
fn a_use_the_client_keeps_refusing_is_left_after_five() {
    let mut c = fighter();
    c.health = (100, 400);
    let mut r = rig_with(&c, no_failsafe());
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
fn the_magic_stance_is_never_asked_for_with_no_caster_in_hand() {
    let mut c = healer(300, 0);
    c.restoratives.clear();
    c.stance = Stance::Peace;
    c.health = (100, 400);
    let mut r = rig(&c);
    r.after(0.5);
    assert_eq!(commands(&r), [String::from(Command::Fight(true))]);
    // The stance did not come and the caster left the hand, with none in the pack.
    r.world.answer_last(Ok(()));
    c.caster = None;
    c.pack_casters.clear();
    set(&mut r, &c);
    r.run(5.0, 0.5);
    assert_eq!(
        commands(&r),
        [String::from(Command::Fight(true))],
        "no second try with empty hands"
    );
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

#[test]
fn in_the_magic_stance_kits_wait_with_use_kits_in_magic_mode_off() {
    let mut c = with_kits();
    c.health = HURT;
    c.stance = Stance::Magic;
    let kits_of = |c: &Character, s: &HealSettings| {
        let p = plans(c, s, &none())
            .into_iter()
            .find(|p| p.vital == Vital::Health)
            .expect("health's plan");
        (
            p.usable.iter().any(|u| u.method == Method::Kits),
            p.unusable.iter().any(|(_, u)| *u == Unusable::MagicStance),
        )
    };
    assert_eq!(
        kits_of(&c, &HealSettings::default()),
        (true, false),
        "on by default"
    );
    let off = HealSettings {
        kits_in_magic: false,
        ..HealSettings::default()
    };
    assert_eq!(kits_of(&c, &off), (false, true));
    // In any other stance the switch changes nothing.
    c.stance = Stance::Melee;
    assert_eq!(kits_of(&c, &off), (true, false));
}

#[test]
fn peace_mode_for_kits_goes_to_peace_and_then_uses_the_kit() {
    let mut c = with_kits();
    c.health = HURT;
    c.stance = Stance::Melee;
    // Off, as by default: the kit goes in the stance it is in.
    let mut r = rig(&c);
    r.after(0.5);
    assert_eq!(commands(&r), [kit(GIFTED_KIT)]);
    let s = HealSettings {
        peace_for_kits: true,
        ..HealSettings::default()
    };
    let mut r = rig_with(&c, s);
    r.after(0.5);
    assert_eq!(commands(&r), [String::from(Command::Fight(false))]);
    r.world.answer_last(Ok(()));
    c.stance = Stance::Peace;
    set(&mut r, &c);
    r.run(1.0, 0.5);
    assert_eq!(
        commands(&r),
        [String::from(Command::Fight(false)), kit(GIFTED_KIT)]
    );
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
        first.contains(
            "When health is under 60 percent in a fight or 95 percent between fights: Heal Self VI"
        ),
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
        s.contains("When health is under 60 percent in a fight or 95 percent between fights: Gifted Healing Kit ("),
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
    // Over the top-off line, and steady.
    c.health = (390, 400);
    let mut r = rig(&c);
    r.after(0.5);
    assert_eq!(
        row(&r).doing.as_deref(),
        Some("Every vital it watches is above its line.")
    );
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
        // The worn items' reads go beside the turn: not what is looked at here.
        recharge: crate::Recharge {
            on: false,
            ..crate::Recharge::default()
        },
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
    // No failsafe jump: the wait is the client's.
    let mut r = rig_with(&c, no_failsafe());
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
    // The Items window's list sets them while Auto-Heal runs, a name a line.
    let mut s = HealSettings::default();
    s.set("items", "Mana Potion\n major health potion \n\n")
        .expect("the items setting");
    assert_eq!(s.items, ["Mana Potion", "major health potion"]);
    assert_eq!(first(&s).as_deref(), Some("Major Health Potion"));
    s.set("items", "").expect("an empty list");
    assert_eq!(first(&s).as_deref(), Some("Health Elixir"));
}

#[test]
fn a_kit_that_times_out_is_used_again_and_never_set_aside() {
    let mut c = with_kits();
    c.restoratives.retain(|i| i.id == GIFTED_KIT);
    c.skills.remove(&School::Life.skill());
    c.health = HURT;
    let mut r = rig(&c);
    for _ in 0..40 {
        r.after(0.5);
        if !r.world.outstanding.is_empty() {
            r.world.answer_last(Err("timeout"));
        }
    }
    assert!(commands(&r).len() > 10, "{:?}", commands(&r));
    assert!(commands(&r).iter().all(|k| *k == kit(GIFTED_KIT)));
    assert!(
        !notes(&r).iter().any(|n| n.contains("Gifted Healing Kit")),
        "{:?}",
        notes(&r)
    );
}

#[test]
fn fizzles_and_a_busy_character_never_set_a_heal_spell_aside() {
    let mut c = healer(300, 0);
    c.restoratives.clear();
    c.health = (100, 400);
    let mut r = rig_with(&c, no_failsafe());
    let answers = ["failed (0x0402)", "failed (0x001D)", "busy"];
    let mut n = 0;
    for _ in 0..40 {
        r.after(0.5);
        if !r.world.outstanding.is_empty() {
            r.world.answer_last(Err(answers[n % answers.len()]));
            n += 1;
        }
    }
    assert!(n > 10, "cast again each time: {n}");
    assert!(commands(&r).iter().all(|k| *k == cast(106)));
    assert!(
        !notes(&r).iter().any(|l| l.contains("in a row")),
        "{:?}",
        notes(&r)
    );
}

#[test]
fn with_no_level_cast_reliably_the_likeliest_is_cast_first() {
    let mut c = healer(10, 0);
    c.restoratives.clear();
    c.health = (100, 400);
    assert!(heal::spell_chance(10, 1) > heal::spell_chance(10, 250));
    let mut r = rig(&c);
    r.after(0.5);
    assert_eq!(commands(&r), [cast(101)]);
}

// Fight, top-off and emergency lines
// -------------------------------------------------------------------------------------------------

fn wield(item: u32) -> String {
    String::from(Command::Wield(item))
}

/// `c` knowing Stamina to Health Self VI (151).
fn knows_stamina_to_health(c: &mut Character) {
    let mut cat = (*c.book.catalogue).clone();
    cat.vital_spells.insert(
        151,
        VitalSpell {
            id: 151,
            name: "Stamina to Health Self VI".into(),
            level: 6,
            difficulty: 250,
            mana: 60,
            effect: VitalEffect::Move {
                from: Vital::Stamina,
                to: Vital::Health,
                percent: 150,
                most: None,
            },
            component_loss: 3000,
        },
    );
    let mut book = (*c.book).clone();
    book.catalogue = Arc::new(cat);
    book.known.insert(151);
    book.formulas.insert(151, vec![6, 20]);
    c.book = Arc::new(book);
}

#[test]
fn health_is_topped_off_between_fights_and_kept_to_its_fight_line_in_one() {
    let mut c = with_kits();
    c.health = (320, 400);
    c.fighting = true;
    let mut r = rig(&c);
    r.run(2.0, 0.5);
    assert!(commands(&r).is_empty(), "80 percent is over the fight line");
    c.fighting = false;
    set(&mut r, &c);
    r.run(1.5, 0.5);
    assert_eq!(commands(&r), [kit(GIFTED_KIT)]);
}

/// Auto-Combat's word on Drain Health, as a test sets it.
#[derive(Debug, Clone, Default)]
struct Drain(std::rc::Rc<std::cell::Cell<bool>>);

impl heal::FightDrain for Drain {
    fn drains(&self, _now: Duration) -> bool {
        self.0.get()
    }
}

#[test]
fn a_top_off_waits_while_the_fight_has_drain_health_and_a_heal_under_the_fight_line_does_not() {
    let mut c = with_kits();
    c.health = (320, 400);
    let drain = Drain::default();
    drain.0.set(true);
    let mut r = Rig::new();
    r.auto.add(Box::new(
        AutoHeal::new(HealSettings::default()).with_drain(Box::new(drain.clone())),
    ));
    set(&mut r, &c);
    r.on(BotFeature::Vitals).expect("allowed");
    r.run(3.0, 0.5);
    assert!(
        commands(&r).is_empty(),
        "80 percent: Drain Health tops it off"
    );
    assert_eq!(
        row(&r).doing.as_deref(),
        Some("Drain Health tops off health in the fight.")
    );
    // Under the fight line the kit goes, drain or not.
    c.health = (200, 400);
    set(&mut r, &c);
    r.run(1.5, 0.5);
    assert_eq!(commands(&r), [kit(GIFTED_KIT)]);
    // Out of the fight the top-off goes as before.
    let mut c = with_kits();
    c.health = (320, 400);
    drain.0.set(false);
    let mut r = Rig::new();
    r.auto.add(Box::new(
        AutoHeal::new(HealSettings::default()).with_drain(Box::new(drain)),
    ));
    set(&mut r, &c);
    r.on(BotFeature::Vitals).expect("allowed");
    r.run(1.5, 0.5);
    assert_eq!(commands(&r), [kit(GIFTED_KIT)]);
}

#[test]
fn a_line_is_crossed_strictly_under_and_a_line_of_0_is_off() {
    let mut c = with_kits();
    c.fighting = true;
    c.health = (240, 400);
    let mut r = rig(&c);
    r.run(2.0, 0.5);
    assert!(commands(&r).is_empty(), "exactly on the line");
    c.health = (239, 400);
    set(&mut r, &c);
    r.run(1.5, 0.5);
    assert_eq!(commands(&r), [kit(GIFTED_KIT)]);

    let off = HealSettings {
        health_below: 0,
        health_idle_below: 0,
        health_emergency_below: 0,
        stamina_to_health_below: 0,
        ..HealSettings::default()
    };
    c.health = (40, 400);
    let mut r = rig_with(&c, off.clone());
    r.run(3.0, 0.5);
    assert!(commands(&r).is_empty());
    let settings = row(&r).settings.expect("settings");
    assert!(
        settings.contains("Health is not restored, as its lines are 0."),
        "{settings}"
    );
    // The emergency line alone still heals.
    let mut r = rig_with(
        &c,
        HealSettings {
            health_emergency_below: 30,
            ..off
        },
    );
    r.after(0.5);
    assert_eq!(commands(&r).len(), 1);
}

#[test]
fn under_the_emergency_line_kits_and_potions_come_first() {
    let mut c = with_kits();
    c.fighting = true;
    // A spell would need the magic stance first.
    c.stance = Stance::Melee;
    let s = HealSettings {
        order: Some(vec![Method::Spells, Method::Kits, Method::Potions]),
        ..HealSettings::default()
    };
    c.health = (200, 400);
    let health = |c: &Character| {
        plans(c, &s, &none())
            .into_iter()
            .next()
            .expect("health's plan")
    };
    let p = health(&c);
    assert!(!p.emergency);
    assert_eq!(p.usable[0].method, Method::Spells);
    c.health = (100, 400);
    let p = health(&c);
    assert!(p.emergency);
    let order: Vec<Method> = p.usable.iter().map(|u| u.method).collect();
    assert_eq!(order[..3], [Method::Kits, Method::Potions, Method::Spells]);
    // The kit is unlikely with so much missing, so the potion goes.
    assert_eq!(
        p.choice(50).expect("a choice").act,
        Act::Item(HEALTH_POTION)
    );
    let settings = {
        let mut r = rig_with(&c, s.clone());
        r.after(0.5);
        row(&r).settings.expect("settings")
    };
    assert!(
        settings.contains("Under 30 percent, kits and potions come first."),
        "{settings}"
    );
}

#[test]
fn stamina_to_health_goes_first_under_its_line_while_stamina_is_over_its_share() {
    let mut c = with_kits();
    knows_stamina_to_health(&mut c);
    c.fighting = true;
    c.stance = Stance::Melee;
    let s = HealSettings {
        health_emergency_below: 20,
        ..HealSettings::default()
    };
    let first = |c: &Character| {
        plans(c, &s, &none())
            .into_iter()
            .next()
            .expect("health's plan")
            .usable
            .into_iter()
            .map(|u| u.what)
            .collect::<Vec<_>>()
    };
    // Under its line of 30 and over the emergency line: ahead of the kits.
    c.health = (100, 400);
    c.stamina = (300, 400);
    assert_eq!(first(&c)[0], "Stamina to Health Self VI");
    // Stamina at its share of 20 percent or under: not cast.
    c.stamina = (80, 400);
    assert!(!first(&c).contains(&"Stamina to Health Self VI".to_owned()));
    // Under the emergency line: after the kits and potions.
    c.stamina = (300, 400);
    c.health = (60, 400);
    let order = first(&c);
    assert_eq!(
        order[..3],
        [
            "Gifted Healing Kit".to_owned(),
            "Health Potion".to_owned(),
            "Stamina to Health Self VI".to_owned()
        ]
    );
    // Over its line it is no heal of its own: stamina would end under its line.
    c.health = (200, 400);
    assert!(!first(&c).contains(&"Stamina to Health Self VI".to_owned()));
}

#[test]
fn a_stamina_refill_started_under_its_line_runs_on_to_restam_to() {
    let potions = |restam_to: u32| {
        let mut c = fighter();
        c.fighting = true;
        c.stamina = (50, 200);
        let mut r = rig_with(
            &c,
            HealSettings {
                restam_to,
                ..HealSettings::default()
            },
        );
        let mut n = 0;
        for _ in 0..40 {
            r.after(0.5);
            if !r.world.outstanding.is_empty() {
                n += 1;
                heals(&mut r, &mut c, Vital::Stamina, 20);
            }
        }
        (n, c.stamina.0)
    };
    // One refill takes it over its line of 30 percent.
    assert_eq!(potions(0), (1, 70));
    // To 70 percent: four refills at most, then it waits for the line again.
    assert_eq!(potions(70), (4, 130));
    assert_eq!(potions(50), (3, 110));
}

#[test]
fn health_falling_toward_its_line_is_healed_before_stamina() {
    let first = |falls: bool| {
        let mut c = with_kits();
        c.fighting = true;
        c.health = (300, 400);
        c.stamina = (50, 200);
        c.items_ready = false;
        let mut r = rig(&c);
        r.run(1.0, 0.5);
        if falls {
            c.health = (270, 400);
        }
        c.items_ready = true;
        set(&mut r, &c);
        r.after(0.5);
        commands(&r)
    };
    assert_eq!(first(true), [kit(GIFTED_KIT)]);
    assert_eq!(first(false), [kit(STAMINA_KIT)]);
}

// Holding a caster to heal
// -------------------------------------------------------------------------------------------------

/// A Life Magic caster with no Healing, a sword in hand and its wand in the pack.
fn sword_in_hand() -> Character {
    let mut c = healer(300, 0);
    c.restoratives.clear();
    c.caster = None;
    c.weapon = Some(SWORD);
    c.pack_casters = vec![WAND];
    c.stance = Stance::Melee;
    c.fighting = true;
    c.health = (100, 400);
    c
}

#[test]
fn a_heal_spell_holds_a_caster_from_the_pack_and_puts_the_weapon_back() {
    let mut c = sword_in_hand();
    let mut r = rig(&c);
    r.after(0.5);
    assert_eq!(commands(&r), [wield(WAND)]);
    assert!(r.world.sent[0].1.yields, "a wield waits for the player");
    r.world.answer_last(Ok(()));
    c.caster = Some(WAND);
    c.weapon = None;
    c.stance = Stance::Magic;
    set(&mut r, &c);
    r.run(1.0, 0.5);
    assert_eq!(commands(&r)[1], cast(106));
    heals(&mut r, &mut c, Vital::Health, 300);
    r.run(1.5, 0.5);
    assert_eq!(commands(&r)[2], wield(SWORD));
    r.world.answer_last(Ok(()));
    c.caster = None;
    c.weapon = Some(SWORD);
    c.stance = Stance::Melee;
    set(&mut r, &c);
    r.run(3.0, 0.5);
    assert_eq!(commands(&r).len(), 3, "{:?}", commands(&r));
}

#[test]
fn no_caster_is_held_while_a_kit_or_potion_will_do() {
    let mut c = sword_in_hand();
    c.restoratives = crate::sample::healer(300, 300).restoratives;
    let p = plan(&c, Vital::Health);
    assert_eq!(p.usable[0].act, Act::Item(HEALTH_POTION));
    assert_eq!(p.usable.last().expect("the spell").swap, Some(WAND));
    let mut r = rig(&c);
    r.after(0.5);
    assert_eq!(commands(&r), [used(HEALTH_POTION)]);
    // Nothing in the pack to hold: no spell at all.
    c.pack_casters.clear();
    let p = plan(&c, Vital::Health);
    assert!(p.unusable.contains(&(Method::Spells, Unusable::NoCaster)));
    // Nor with the swap turned off.
    c.pack_casters = vec![WAND];
    let off = HealSettings {
        swap_to_caster: false,
        ..HealSettings::default()
    };
    let p = plans(&c, &off, &none()).remove(0);
    assert!(p.unusable.contains(&(Method::Spells, Unusable::NoCaster)));
}

#[test]
fn a_caster_the_server_will_not_let_it_hold_is_left_for_the_next() {
    const STAFF: u32 = 0x5000_0004;
    let mut c = sword_in_hand();
    c.pack_casters = vec![WAND, STAFF];
    let mut r = rig(&c);
    r.after(0.5);
    assert_eq!(commands(&r), [wield(WAND)]);
    r.world.answer_last(Err("failed (0x0036)"));
    r.run(1.5, 0.5);
    assert_eq!(commands(&r), [wield(WAND), wield(STAFF)]);
    assert!(notes(&r)
        .iter()
        .any(|n| n.starts_with("Auto-Heal could not hold a caster from the pack")));
}

#[test]
fn stamina_is_topped_off_without_holding_a_caster() {
    let mut c = sword_in_hand();
    c.health = (400, 400);
    c.fighting = false;
    c.stamina = (300, 400);
    let s = HealSettings {
        stamina_idle_below: 95,
        ..HealSettings::default()
    };
    let mut r = rig_with(&c, s);
    r.run(3.0, 0.5);
    assert!(commands(&r).is_empty(), "{:?}", commands(&r));
    // Under the fight line the spell is worth the swap.
    c.stamina = (100, 400);
    set(&mut r, &c);
    r.run(1.5, 0.5);
    assert_eq!(commands(&r), [wield(WAND)]);
}

#[test]
fn a_top_off_waits_its_turn_and_a_heal_under_the_fight_line_stops_others() {
    use crate::activity::{Activity, View};
    let mut c = with_kits();
    c.health = (320, 400);
    let mut h = AutoHeal::new(HealSettings::default());
    let mut want = |c: &Character, secs: u64| {
        let obs = crate::Observation {
            character: Some(Arc::new(c.clone())),
            ..crate::Observation::default()
        };
        let view = View {
            now: Duration::from_secs(secs),
            world: &obs,
        };
        Activity::<String>::want(&mut h, &view).expect("a want")
    };
    assert!(!want(&c, 1).urgent, "a top-off between fights");
    c.health = (200, 400);
    assert!(want(&c, 3).urgent, "under the fight line");
}

// The game's own line for a kit
// -------------------------------------------------------------------------------------------------

#[test]
fn a_kits_line_says_healed_failed_or_disrupted() {
    use heal::KitResult;
    assert_eq!(
        KitResult::read(
            "You heal yourself for 52 Health points. Your Gifted Healing Kit has 12 uses left."
        ),
        Some(KitResult::Healed {
            vital: Vital::Health,
            amount: 52
        })
    );
    assert_eq!(
        KitResult::read("You expertly heal yourself for 104 Stamina points."),
        Some(KitResult::Healed {
            vital: Vital::Stamina,
            amount: 104
        })
    );
    assert_eq!(
        KitResult::read("You fail to heal yourself. Your Gifted Healing Kit is used up."),
        Some(KitResult::Failed)
    );
    assert_eq!(
        KitResult::read("Your movement disrupted healing!"),
        Some(KitResult::Disrupted)
    );
    assert_eq!(
        KitResult::read("Bob says, \"You heal yourself for 5 Health points.\""),
        None
    );
    assert_eq!(KitResult::read("You heal Bob for 10 Health points."), None);
}

/// The rig with a kit's use answered and its line said in the same tick.
fn kit_answered(r: &mut Rig, line: heal::KitResult) {
    r.world.obs.kit_results.push(line);
    r.world.answer_last(Ok(()));
}

#[test]
fn a_kit_the_game_says_failed_is_used_again_at_once_and_never_counts_as_a_miss() {
    let mut c = with_kits();
    c.restoratives.retain(|i| i.id == GIFTED_KIT);
    c.skills.remove(&School::Life.skill());
    c.health = HURT;
    let mut r = rig(&c);
    let mut kits = 0;
    for _ in 0..16 {
        r.after(0.5);
        if !r.world.outstanding.is_empty() {
            kits += 1;
            kit_answered(&mut r, heal::KitResult::Failed);
        }
    }
    // Each failure answered and the next use a tick later: one every second.
    assert!(kits >= 7, "{kits}: {:?}", commands(&r));
    let log = r.lines(LineKind::Note);
    assert!(
        !log.iter().any(|n| n.contains("did not restore")),
        "{log:?}"
    );
}

#[test]
fn a_kit_the_game_says_healed_waits_only_for_the_vital_to_catch_up() {
    let mut c = with_kits();
    c.restoratives.retain(|i| i.id == GIFTED_KIT);
    c.skills.remove(&School::Life.skill());
    c.health = HURT;
    let mut r = rig(&c);
    let mut kits = 0;
    // The vital never shows the heal (blows take it back): the line alone says it worked.
    for _ in 0..30 {
        r.after(0.5);
        if !r.world.outstanding.is_empty() {
            kits += 1;
            kit_answered(
                &mut r,
                heal::KitResult::Healed {
                    vital: Vital::Health,
                    amount: 30,
                },
            );
        }
    }
    assert!(kits > 5, "{kits}");
    let log = r.lines(LineKind::Note);
    assert!(
        !log.iter().any(|n| n.contains("did not restore")),
        "{log:?}"
    );
    // Without a line, the kit waits for the vital for 3.5 seconds.
    let mut r = rig(&c);
    r.after(0.5);
    r.world.answer_last(Ok(()));
    r.run(3.0, 0.5);
    assert_eq!(commands(&r).len(), 1);
    r.run(1.0, 0.5);
    assert_eq!(commands(&r).len(), 2);
}

#[test]
fn a_kit_line_with_no_kit_of_its_own_out_is_the_players() {
    let mut c = with_kits();
    c.health = HURT;
    c.items_ready = false;
    let mut r = rig(&c);
    r.world.obs.kit_results.push(heal::KitResult::Failed);
    r.run(1.0, 0.5);
    c.items_ready = true;
    set(&mut r, &c);
    r.after(0.5);
    assert_eq!(commands(&r), [kit(GIFTED_KIT)]);
    // The player's old line does not settle its own kit.
    r.world.answer_last(Ok(()));
    r.run(2.0, 0.5);
    assert_eq!(commands(&r).len(), 1, "still waiting for the vital");
}

// The failsafe
// -------------------------------------------------------------------------------------------------

/// A caster with only heal spells, health under the emergency line, its cast stuck in the server.
fn stuck() -> Character {
    let mut c = healer(300, 0);
    c.restoratives.clear();
    c.fighting = true;
    c.health = (80, 400);
    c.busy = true;
    c
}

fn no_failsafe() -> HealSettings {
    HealSettings {
        failsafe: false,
        ..HealSettings::default()
    }
}

fn failsafe(recall: bool) -> HealSettings {
    HealSettings {
        failsafe: true,
        failsafe_recall: recall,
        ..HealSettings::default()
    }
}

fn jump() -> String {
    String::from(Command::JUMP_IN_PLACE)
}

#[test]
fn the_failsafe_jump_is_on_by_default_and_its_recall_off() {
    let mut c = stuck();
    let mut book = (*c.book).clone();
    book.known.insert(heal::LIFESTONE_RECALL);
    c.book = Arc::new(book);
    let mut r = rig(&c);
    r.run(8.5, 0.5);
    assert_eq!(commands(&r), [jump()]);
    r.world.answer_last(Ok(()));
    c.busy = false;
    set(&mut r, &c);
    r.run(20.0, 0.5);
    assert!(
        !commands(&r).contains(&cast(heal::LIFESTONE_RECALL)),
        "{:?}",
        commands(&r)
    );
    let off = HealSettings {
        failsafe: false,
        ..HealSettings::default()
    };
    let mut r = rig_with(&stuck(), off);
    r.run(20.0, 0.5);
    assert!(commands(&r).is_empty(), "{:?}", commands(&r));
}

#[test]
fn a_mana_top_off_never_loops_through_stamina() {
    let mut c = only_stamina_to_mana();
    c.stamina = (400, 400);
    c.mana = (320, 400);
    let mut r = rig(&c);
    r.after(0.5);
    assert_eq!(commands(&r), [cast(136)], "a top-off by Stamina to Mana");
    // The drain: stamina half, mana up. Mana spent again goes by Stamina to Mana again.
    r.world.answer_last(Ok(()));
    c.stamina = (200, 400);
    c.mana = (400, 400);
    set(&mut r, &c);
    r.run(2.0, 0.5);
    c.mana = (320, 400);
    set(&mut r, &c);
    r.run(1.5, 0.5);
    assert_eq!(commands(&r), [cast(136), cast(136)]);
    // That leaves stamina under its fight line, so Revitalize refills it.
    r.world.answer_last(Ok(()));
    c.stamina = (100, 400);
    c.mana = (400, 400);
    set(&mut r, &c);
    r.run(2.0, 0.5);
    assert_eq!(commands(&r), [cast(136), cast(136), cast(116)]);
    // Just refilled, a mana top-off takes stamina only while half leaves it over the floor, so
    // the two never go round.
    r.world.answer_last(Ok(()));
    c.stamina = (200, 400);
    c.mana = (320, 400);
    set(&mut r, &c);
    r.run(20.0, 0.5);
    assert_eq!(
        commands(&r),
        [cast(136), cast(136), cast(116)],
        "{:?}",
        commands(&r)
    );
}

/// Auto-Buff keeping up Strength Self and Auto-Heal with `heal`, both on over `c`.
fn buffing(c: &Character, heal: HealSettings) -> Rig {
    let mut r = Rig::new();
    r.auto.add(Box::new(AutoBuff::new(BuffSettings {
        profiles: vec![Profile {
            name: "Test".into(),
            families: vec!["Strength Self".into()],
        }],
        profile: "Test".into(),
        recharge: crate::Recharge {
            on: false,
            ..crate::Recharge::default()
        },
        ..BuffSettings::default()
    })));
    r.auto.add(Box::new(AutoHeal::new(heal)));
    set(&mut r, c);
    r.on(BotFeature::SelfBuff).expect("allowed");
    r.on(BotFeature::Vitals).expect("allowed");
    r
}

/// The spell a sent command casts, if it casts one.
fn is_restore(command: &str) -> bool {
    (101..=160).any(|id| command == cast(id))
}

#[test]
fn a_round_of_buffs_keeps_auto_heal_to_its_fight_lines() {
    let mut c = healer(300, 0);
    // Under mana's top-off line of 95 percent, over its fight line of 40.
    c.mana = (320, 400);
    let mut r = buffing(&c, HealSettings::default());
    r.after(0.5);
    let sent = commands(&r);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert!(
        sent[0].starts_with("Cast") && !is_restore(&sent[0]),
        "the buff before any top-off: {sent:?}"
    );
    // Under the fight line mana is restored in the round too.
    r.world.answer_last(Ok(()));
    c.mana = (100, 400);
    set(&mut r, &c);
    r.run(8.0, 0.5);
    assert!(
        commands(&r).iter().any(|s| is_restore(s)),
        "{:?}",
        commands(&r)
    );
}

#[test]
fn a_buff_waiting_for_mana_gets_it_from_auto_heal() {
    let mut c = healer(300, 0);
    // Over mana's fight line of 40 percent and the reserve, but a buff would break the reserve.
    c.mana = (100, 200);
    let mut r = buffing(
        &c,
        HealSettings {
            mana_idle_below: 0,
            ..HealSettings::default()
        },
    );
    r.run(3.0, 0.5);
    let sent = commands(&r);
    assert!(
        sent.first().is_some_and(|s| is_restore(s)),
        "mana for the buff: {sent:?}"
    );
}

/// A healer with an empty pack whose only spell for mana is Stamina to Mana Self.
fn only_stamina_to_mana() -> Character {
    let mut c = healer(300, 0);
    c.restoratives.clear();
    let mut book = (*c.book).clone();
    book.known.retain(|id| !(121..=126).contains(id));
    c.book = Arc::new(book);
    c
}

#[test]
fn an_imported_stamina_top_off_does_not_stop_stamina_to_mana() {
    let mut c = only_stamina_to_mana();
    c.mana = (280, 400);
    c.stamina = (200, 400);
    let s = HealSettings {
        stamina_idle_below: 95,
        ..HealSettings::default()
    };
    let mana = plans(&c, &s, &none())
        .into_iter()
        .find(|p| p.vital == Vital::Mana)
        .expect("mana's plan");
    assert_eq!(
        mana.usable.first().map(|u| u.what.as_str()),
        Some("Stamina to Mana Self VI"),
        "{mana:?}"
    );
}

#[test]
fn stamina_to_mana_takes_stamina_only_over_its_floor() {
    let mut c = only_stamina_to_mana();
    c.mana = (100, 400);
    let goes = |c: &Character, stamina_below: u32| {
        let s = HealSettings {
            stamina_below,
            ..HealSettings::default()
        };
        plans(c, &s, &none())
            .iter()
            .any(|p| p.vital == Vital::Mana && !p.usable.is_empty())
    };
    // The floor is the stamina fight line.
    c.stamina = (160, 400);
    assert!(!goes(&c, 40));
    c.stamina = (161, 400);
    assert!(goes(&c, 40));
    // And never under 15 percent, whatever the line.
    c.stamina = (60, 400);
    assert!(!goes(&c, 10));
    c.stamina = (61, 400);
    assert!(goes(&c, 10));
}

#[test]
fn stamina_at_the_floor_is_refilled_so_mana_can_come_from_it() {
    let mut c = only_stamina_to_mana();
    // Stamina at its line of 30 percent: not under it, and not over the floor.
    c.stamina = (120, 400);
    c.mana = (140, 400);
    let mut r = rig(&c);
    r.after(0.5);
    assert_eq!(commands(&r), [cast(116)], "Revitalize first");
    r.world.answer_last(Ok(()));
    c.stamina = (260, 400);
    c.mana = (75, 400);
    set(&mut r, &c);
    r.run(2.0, 0.5);
    assert_eq!(commands(&r), [cast(116), cast(136)]);
}

#[test]
fn stamina_is_not_refilled_for_a_mere_mana_top_off() {
    let mut c = only_stamina_to_mana();
    c.stamina = (120, 400);
    c.mana = (300, 400);
    let mut r = rig(&c);
    r.run(5.0, 0.5);
    assert!(commands(&r).is_empty(), "{:?}", commands(&r));
}

#[test]
fn no_revitalize_that_would_leave_too_little_mana_for_stamina_to_mana() {
    let mut c = only_stamina_to_mana();
    c.stamina = (120, 400);
    // Revitalize VI costs 65 and Stamina to Mana VI 60.
    c.mana = (124, 400);
    let mut r = rig(&c);
    r.run(5.0, 0.5);
    assert!(commands(&r).is_empty(), "{:?}", commands(&r));
}

#[test]
fn a_stamina_top_off_by_spell_waits_while_it_would_put_mana_under_its_line() {
    let mut c = only_stamina_to_mana();
    c.stamina = (200, 400);
    c.mana = (400, 400);
    let s = HealSettings {
        stamina_idle_below: 95,
        ..HealSettings::default()
    };
    let mut r = rig_with(&c, s.clone());
    r.run(5.0, 0.5);
    assert!(commands(&r).is_empty(), "{:?}", commands(&r));
    assert_eq!(row(&r).problem, None);
    // A pool large enough to stay over the mana line.
    c.mana = (4000, 4000);
    let mut r = rig_with(&c, s);
    r.after(0.5);
    assert_eq!(commands(&r), [cast(116)]);
}

#[test]
fn with_the_failsafe_on_a_stuck_cast_is_broken_by_one_jump_after_three_rounds() {
    let c = stuck();
    let mut r = rig_with(&c, failsafe(false));
    r.run(7.0, 0.5);
    assert!(commands(&r).is_empty(), "three rounds of 2.5 seconds first");
    r.run(1.5, 0.5);
    assert_eq!(commands(&r), [jump()]);
    let (_, a) = &r.world.sent[0];
    assert_eq!(a.domain, Some(AutoDomain::Heal));
    r.world.answer_last(Ok(()));
    // Still stuck: no second jump in the same emergency, and no recall without the setting.
    r.run(20.0, 0.5);
    assert_eq!(commands(&r), [jump()]);
    assert!(r
        .lines(LineKind::Note)
        .iter()
        .any(|l| l.contains("Auto-Heal jumps to break a stuck cast.")));
}

#[test]
fn the_failsafe_waits_while_heals_land() {
    let mut c = stuck();
    let mut r = rig_with(&c, failsafe(false));
    for _ in 0..10 {
        r.run(2.0, 0.5);
        c.health.0 += 16;
        set(&mut r, &c);
    }
    assert!(commands(&r).is_empty(), "{:?}", commands(&r));
}

#[test]
fn a_character_with_nothing_to_heal_with_is_never_jumped() {
    let mut c = stuck();
    c.skills.remove(&School::Life.skill());
    let mut r = rig_with(&c, failsafe(true));
    r.run(20.0, 0.5);
    assert!(commands(&r).is_empty(), "{:?}", commands(&r));
}

#[test]
fn the_failsafe_recall_casts_lifestone_recall_after_the_jump() {
    let mut c = stuck();
    let mut book = (*c.book).clone();
    book.known.insert(heal::LIFESTONE_RECALL);
    c.book = Arc::new(book);
    let mut r = rig_with(&c, failsafe(true));
    // Two rounds with the recall on, from the first look.
    r.run(6.0, 0.5);
    assert_eq!(commands(&r), [jump()]);
    r.world.answer_last(Ok(()));
    // The jump broke the cast.
    c.busy = false;
    set(&mut r, &c);
    r.after(0.5);
    assert_eq!(commands(&r)[1], cast(heal::LIFESTONE_RECALL));
    r.world.answer_last(Ok(()));
    r.after(0.5);
    assert!(r
        .lines(LineKind::Note)
        .iter()
        .any(|l| l.contains("Auto-Heal cast Lifestone Recall to get away.")));
}

#[test]
fn the_failsafe_says_why_it_cant_recall() {
    let c = stuck();
    let mut r = rig_with(&c, failsafe(true));
    r.run(6.0, 0.5);
    assert_eq!(commands(&r), [jump()]);
    assert!(
        r.lines(LineKind::Note)
            .iter()
            .any(|l| l.ends_with("Lifestone Recall can't be cast: this character doesn't know it.")),
        "{:?}",
        r.lines(LineKind::Note)
    );
}

// Heals while a cast is pending
// -------------------------------------------------------------------------------------------------

#[test]
fn an_emergency_kit_goes_while_a_heal_spell_lands_then_the_next_spell_and_never_a_potion() {
    let mut c = with_kits();
    c.fighting = true;
    c.health = (200, 400);
    let s = HealSettings {
        order: Some(vec![Method::Spells, Method::Kits, Method::Potions]),
        ..HealSettings::default()
    };
    let mut r = rig_with(&c, s);
    r.after(0.5);
    assert_eq!(commands(&r), [cast(106)]);
    r.world.answer_last(Ok(()));
    r.after(0.5);
    assert_eq!(commands(&r).len(), 1, "the spell settles");
    // A blow takes health under the emergency line while the spell lands.
    c.health = (80, 400);
    set(&mut r, &c);
    r.after(0.5);
    assert_eq!(commands(&r)[1], kit(GIFTED_KIT));
    // The client was too busy for it. Ready to cast, the next spell goes a second after the
    // first landed unseen.
    r.world.answer_last(Err("failed (0x001D)"));
    r.run(1.0, 0.5);
    assert_eq!(commands(&r).len(), 3, "{:?}", commands(&r));
    assert_eq!(commands(&r)[2], cast(106));
    // A mage with potions and no kit: the spell again, never a potion while it lands.
    let mut c = mage_with_potions();
    c.health = (200, 400);
    let mut r = rig(&c);
    r.after(0.5);
    r.world.answer_last(Ok(()));
    c.health = (80, 400);
    set(&mut r, &c);
    r.run(5.0, 0.5);
    assert!(
        !commands(&r).contains(&used(HEALTH_POTION)),
        "{:?}",
        commands(&r)
    );
    assert!(commands(&r).iter().filter(|k| **k == cast(106)).count() >= 2);
}

#[test]
fn a_buff_cast_under_way_gives_way_to_a_heal_under_the_line() {
    let mut c = with_kits();
    let mut r = Rig::new();
    r.auto.add(Box::new(AutoBuff::new(BuffSettings {
        profiles: vec![Profile {
            name: "Test".into(),
            families: vec!["Strength Self".into()],
        }],
        profile: "Test".into(),
        // The worn items' reads go beside the turn: not what is looked at here.
        recharge: crate::Recharge {
            on: false,
            ..crate::Recharge::default()
        },
        ..BuffSettings::default()
    })));
    r.auto.add(Box::new(AutoHeal::new(HealSettings::default())));
    set(&mut r, &c);
    r.on(BotFeature::SelfBuff).expect("allowed");
    r.on(BotFeature::Vitals).expect("allowed");
    r.after(0.5);
    assert!(commands(&r)[0].starts_with("Cast"), "{:?}", commands(&r));
    // The buff's cast is still under way when health falls under the line.
    c.fighting = true;
    c.health = HURT;
    set(&mut r, &c);
    r.after(0.5);
    assert_eq!(r.world.count("cancel 1"), 1, "{:?}", r.world.calls);
    assert_eq!(commands(&r)[1], kit(GIFTED_KIT));
}

// What the controller tells Auto-Heal: the fight, the heal hold, portal space, the mana reserve
// -------------------------------------------------------------------------------------------------

/// Auto-Heal seeing `c` at `secs` in an observation `set` changes, and what it wants.
fn seen(
    h: &mut AutoHeal,
    c: &Character,
    secs: f64,
    set: impl Fn(&mut crate::Observation),
) -> Option<crate::Want> {
    use crate::activity::{Activity, View};
    let mut obs = crate::Observation {
        character: Some(Arc::new(c.clone())),
        ..crate::Observation::default()
    };
    set(&mut obs);
    let view = View {
        now: Duration::from_secs_f64(secs),
        world: &obs,
    };
    Activity::<String>::observe(h, &view);
    Activity::<String>::want(h, &view)
}

#[test]
fn a_monster_near_keeps_the_fight_line_though_the_character_is_not_hurt() {
    let mut c = with_kits();
    c.health = (320, 400);
    let mut h = AutoHeal::new(HealSettings::default());
    assert!(
        seen(&mut h, &c, 1.0, |_| {}).is_some(),
        "a top-off between fights"
    );
    let mut h = AutoHeal::new(HealSettings::default());
    let near = seen(&mut h, &c, 1.0, |o| o.fight = crate::Fight::MonsterNear);
    assert!(near.is_none(), "{near:?}");
    c.health = (200, 400);
    let hurt = seen(&mut h, &c, 3.0, |o| o.fight = crate::Fight::MonsterNear);
    assert!(hurt.is_some_and(|w| w.urgent));
}

#[test]
fn next_is_kit_or_potion_says_when_the_next_heal_changes_no_stance() {
    use crate::activity::Activity;
    let mut c = with_kits();
    c.fighting = true;
    c.health = HURT;
    let mut h = AutoHeal::new(HealSettings::default());
    seen(&mut h, &c, 1.0, |_| {});
    assert!(Activity::<String>::next_is_kit_or_potion(&h), "a kit");
    let spells_first = HealSettings {
        order: Some(vec![Method::Spells, Method::Kits]),
        ..HealSettings::default()
    };
    let mut h = AutoHeal::new(spells_first);
    seen(&mut h, &c, 1.0, |_| {});
    assert!(!Activity::<String>::next_is_kit_or_potion(&h), "a spell");
}

#[test]
fn while_combat_has_the_turn_for_the_heals_no_stance_change_or_wield_goes() {
    use crate::activity::Activity;
    let mut c = sword_in_hand();
    c.restoratives = crate::sample::healer(300, 0).restoratives;
    // The potion is drunk either way; with it gone only the spell is left.
    c.restoratives.retain(|i| i.id != HEALTH_POTION);
    let mut h = AutoHeal::new(HealSettings::default());
    let free = seen(&mut h, &c, 1.0, |_| {});
    assert!(free.is_some(), "the spell, with a wield first");
    assert_eq!(h.plans()[0].usable.last().map(|u| u.swap), Some(Some(WAND)));
    let mut h = AutoHeal::new(HealSettings::default());
    let held = seen(&mut h, &c, 1.0, |o| o.heal_hold = true);
    assert!(
        !h.plans()[0]
            .usable
            .iter()
            .any(|u| u.method == Method::Spells),
        "{:?}",
        h.plans()[0].usable
    );
    assert!(held.is_none(), "{held:?}");
    // In the magic stance with a caster in hand, a spell changes nothing and still goes.
    c.caster = Some(WAND);
    c.weapon = None;
    c.stance = Stance::Magic;
    let mut h = AutoHeal::new(HealSettings::default());
    seen(&mut h, &c, 1.0, |o| o.heal_hold = true);
    assert!(h.plans()[0]
        .usable
        .iter()
        .any(|u| u.method == Method::Spells));
    assert!(!Activity::<String>::next_is_kit_or_potion(&h));
}

#[test]
fn the_failsafe_never_counts_in_portal_space() {
    let c = stuck();
    let mut h = AutoHeal::new(failsafe(false));
    for tick in 1..40 {
        let w = seen(&mut h, &c, f64::from(tick) * 0.5, |o| o.portal_space = true);
        assert!(
            w.is_none_or(|w| !w.why.starts_with("Health is under its emergency line")),
            "tick {tick}"
        );
    }
}

#[test]
fn mana_is_topped_up_to_the_reserve_for_stamina_to_mana() {
    let mut c = healer(300, 0);
    c.fighting = true;
    // Stamina to Mana Self VI costs 60: a reserve of 90 of 400, 23 percent.
    assert_eq!(c.mana_reserve(), 90);
    let s = HealSettings {
        mana_below: Some(10),
        ..HealSettings::default()
    };
    let mana = |c: &Character| {
        plans(c, &s, &none())
            .into_iter()
            .find(|p| p.vital == Vital::Mana)
            .expect("mana's plan")
    };
    c.mana = (80, 400);
    let p = mana(&c);
    assert_eq!(p.line, Some(23));
    assert!(p.low(), "under the reserve though over its own line of 10");
    c.mana = (100, 400);
    assert!(!mana(&c).low());
}

#[test]
fn under_the_emergency_line_a_likely_kit_goes_before_stamina_to_health_and_an_unlikely_one_after() {
    let mut c = with_kits();
    knows_stamina_to_health(&mut c);
    c.fighting = true;
    c.stance = Stance::Melee;
    c.stamina = (400, 400);
    c.restoratives.retain(|i| i.id == GIFTED_KIT);
    // 100 of 400: 300 missing.
    c.health = (100, 400);
    let first = |c: &Character| {
        plans(c, &HealSettings::default(), &none())
            .remove(0)
            .choice(50)
            .map(|ch| ch.what.clone())
    };
    // Healing 300 against 300 missing: under 50 percent, so Stamina to Health goes.
    assert_eq!(first(&c).as_deref(), Some("Stamina to Health Self VI"));
    // Healing 700: the kit is likely and goes first.
    c.skills.get_mut(&HEALING).expect("Healing").current = 700;
    assert_eq!(first(&c).as_deref(), Some("Gifted Healing Kit"));
}

#[test]
fn a_heal_waiting_to_land_under_the_fight_line_keeps_its_want_urgent() {
    use crate::activity::{Activity, View};
    let mut c = with_kits();
    c.fighting = true;
    c.health = HURT;
    let mut h = AutoHeal::new(HealSettings::default());
    let obs = crate::Observation {
        character: Some(Arc::new(c.clone())),
        ..crate::Observation::default()
    };
    let mut view = View {
        now: Duration::from_secs(1),
        world: &obs,
    };
    assert!(Activity::<String>::want(&mut h, &view).is_some_and(|w| w.urgent));
    let clock = crate::FakeClock::new(crate::WallTime::default());
    let mut b = crate::clock::Budget::new(&clock, Duration::from_secs(1), 10);
    assert!(matches!(
        Activity::<String>::next(&mut h, &view, &mut b),
        crate::activity::Step::Act(_)
    ));
    let _ = Activity::<String>::answered(&mut h, &crate::Answer::Done, &view);
    view.now = Duration::from_secs(2);
    // Settling now: the controller's heal hold still sees a vital under its line.
    let w = Activity::<String>::want(&mut h, &view).expect("settling");
    assert!(w.why.contains("is about to rise"), "{}", w.why);
    assert!(w.urgent);
}

// Spells before potions
// -------------------------------------------------------------------------------------------------

/// A Life mage with no Healing, a caster in hand in the magic stance, and health potions.
fn mage_with_potions() -> Character {
    let mut c = healer(300, 0);
    c.restoratives.retain(|i| i.id == HEALTH_POTION);
    c.fighting = true;
    c
}

fn first_health(c: &Character, s: &HealSettings) -> Option<Act> {
    plans(c, s, &none())
        .remove(0)
        .choice(s.min_chance)
        .map(|ch| ch.act)
}

#[test]
fn a_mage_with_heal_self_reliable_and_the_mana_never_drinks_a_potion_over_the_emergency_line() {
    let mut c = mage_with_potions();
    let s = HealSettings::default();
    for health in [120, 160, 200, 239] {
        c.health = (health, 400);
        assert_eq!(first_health(&c, &s), Some(Act::Cast(106)), "{health}");
    }
    // Holding a sword with the wand in the pack: the wand is taken, no potion.
    c.caster = None;
    c.weapon = Some(SWORD);
    c.pack_casters = vec![WAND];
    c.stance = Stance::Melee;
    c.health = (200, 400);
    let p = plans(&c, &s, &none()).remove(0);
    assert_eq!(
        p.choice(50).map(|ch| (ch.act, ch.swap)),
        Some((Act::Cast(106), Some(WAND)))
    );
    let mut r = rig(&c);
    r.run(10.0, 0.5);
    assert!(
        !commands(&r).contains(&used(HEALTH_POTION)),
        "{:?}",
        commands(&r)
    );
}

#[test]
fn a_potion_goes_when_mana_is_short_or_no_spell_is_reliable() {
    let s = HealSettings::default();
    // Too little mana for any Heal Self.
    let mut c = mage_with_potions();
    c.health = (200, 400);
    c.mana = (5, 500);
    assert_eq!(first_health(&c, &s), Some(Act::Item(HEALTH_POTION)));
    // Mana for the spell but not for the reserve kept for Stamina to Mana.
    let mut c = mage_with_potions();
    c.health = (200, 400);
    let reserve = c.mana_reserve();
    assert!(reserve > 0);
    c.mana = (reserve + 10, 500);
    assert_eq!(first_health(&c, &s), Some(Act::Item(HEALTH_POTION)));
    // With no potion it casts all the same.
    c.restoratives.clear();
    assert!(matches!(first_health(&c, &s), Some(Act::Cast(_))));
    // Life Magic too low for any level to be likely.
    let mut c = mage_with_potions();
    c.health = (200, 400);
    c.skills
        .get_mut(&School::Life.skill())
        .expect("Life")
        .current = 1;
    let mut book = (*c.book).clone();
    book.known.retain(|id| !(101..=102).contains(id));
    c.book = Arc::new(book);
    assert_eq!(first_health(&c, &s), Some(Act::Item(HEALTH_POTION)));
}

#[test]
fn in_an_emergency_with_a_caster_held_in_the_magic_stance_the_spell_goes_first() {
    let s = HealSettings::default();
    let mut c = mage_with_potions();
    c.health = (60, 400);
    assert!(plans(&c, &s, &none())[0].emergency);
    assert_eq!(first_health(&c, &s), Some(Act::Cast(106)));
    // Out of the magic stance the potion is quicker.
    c.stance = Stance::Melee;
    assert_eq!(first_health(&c, &s), Some(Act::Item(HEALTH_POTION)));
    c.stance = Stance::Peace;
    assert_eq!(first_health(&c, &s), Some(Act::Item(HEALTH_POTION)));
}

#[test]
fn a_heal_that_took_a_caster_puts_the_weapon_and_the_shield_back() {
    const SHIELD: u32 = 0x5000_0060;
    let mut c = sword_in_hand();
    c.off_hand = Some(SHIELD);
    let mut r = rig(&c);
    r.after(0.5);
    assert_eq!(commands(&r), [wield(WAND)]);
    r.world.answer_last(Ok(()));
    c.caster = Some(WAND);
    c.weapon = None;
    c.off_hand = None;
    c.stance = Stance::Magic;
    set(&mut r, &c);
    r.run(1.0, 0.5);
    assert_eq!(commands(&r)[1], cast(106));
    heals(&mut r, &mut c, Vital::Health, 300);
    r.run(1.5, 0.5);
    assert_eq!(commands(&r)[2], wield(SWORD));
    // The first try fails: it goes again, and the shield after it.
    r.world.answer_last(Err("failed (0x001D)"));
    r.run(3.0, 0.5);
    assert_eq!(commands(&r)[3], wield(SWORD));
    c.caster = None;
    c.weapon = Some(SWORD);
    c.stance = Stance::Melee;
    set(&mut r, &c);
    r.world.answer_last(Ok(()));
    r.run(1.5, 0.5);
    assert_eq!(commands(&r)[4], wield(SHIELD));
    c.off_hand = Some(SHIELD);
    set(&mut r, &c);
    r.world.answer_last(Ok(()));
    r.run(3.0, 0.5);
    assert_eq!(commands(&r).len(), 5, "{:?}", commands(&r));
}

fn ask_heal(r: &mut Rig, key: &str, value: &str) {
    r.auto
        .set_option(BotFeature::Vitals, key, value)
        .expect("taken");
}

#[test]
fn a_line_changed_from_the_window_is_in_force_at_once() {
    let mut c = with_kits();
    c.health = (280, 400);
    c.fighting = true;
    let mut r = rig(&c);
    r.run(3.0, 0.5);
    assert!(r.world.sent.is_empty(), "{:?}", commands(&r));
    ask_heal(&mut r, "health_below", "80");
    r.run(1.0, 0.5);
    assert!(!r.world.sent.is_empty());
    assert!(r
        .auto
        .set_option(BotFeature::Vitals, "health_below", "most")
        .is_err());
    assert!(r
        .auto
        .set_option(BotFeature::Vitals, "no_such", "1")
        .is_err());
}

#[test]
fn no_recharge_for_now_leaves_only_the_emergency_heal() {
    let mut c = with_kits();
    c.health = (200, 400);
    c.stamina = (40, 400);
    c.mana = (40, 400);
    let mut r = rig(&c);
    ask_heal(&mut r, "hold_recharge", "all");
    r.run(5.0, 0.5);
    assert!(r.world.sent.is_empty(), "{:?}", commands(&r));
    // Emergency Heal At still heals.
    c.health = (100, 400);
    set(&mut r, &c);
    r.run(1.0, 0.5);
    assert_eq!(r.world.sent.len(), 1, "{:?}", commands(&r));
    let healed = commands(&r)[0].clone();
    assert!(
        healed.starts_with("UseOn") || healed == used(HEALTH_POTION) || healed.starts_with("Cast"),
        "{healed}"
    );
    r.world.answer_last(Ok(()));
    c.health = (400, 400);
    set(&mut r, &c);
    r.run(5.0, 0.5);
    assert_eq!(r.world.sent.len(), 1, "stamina and mana stay held");
    ask_heal(&mut r, "resume_recharge", "all");
    r.run(1.0, 0.5);
    assert_eq!(r.world.sent.len(), 2, "{:?}", commands(&r));
}

// Heal, Re-stam and Infuse Others
// -------------------------------------------------------------------------------------------------

/// A fellow `metres` north of the character with `health` of 400, `stamina` of 300 and `mana` of
/// 200, in view.
fn fellow(health: u32, stamina: u32, mana: u32, metres: f32) -> crate::follow::Mate {
    use crate::follow::sample::{CELL, LEADER};
    crate::follow::Mate {
        name: "Hamar".into(),
        id: Some(LEADER),
        place: Some(crate::Place {
            cell: CELL,
            x: 96.0,
            y: 96.0 + metres,
            z: 0.0,
        }),
        in_view: true,
        vitals: Some(crate::follow::Vitals {
            health: (health, 400),
            stamina: (stamina, 300),
            mana: (mana, 200),
        }),
        fellow: true,
        ..crate::follow::Mate::default()
    }
}

/// The character at the sample's landblock middle with `mates` about.
fn among(r: &mut Rig, mates: Vec<crate::follow::Mate>) {
    r.world.obs.position = Some(crate::Place {
        cell: crate::follow::sample::CELL,
        x: 96.0,
        y: 96.0,
        z: 0.0,
    });
    r.world.obs.party = Some(Arc::new(crate::follow::Party { mates }));
}

/// Revitalize Other I and Mana Boost Other I, ids 91 and 95.
fn boosts_on_others(c: &mut Character) {
    crate::follow::sample::knowing_heals(c);
    let mut book = (*c.book).clone();
    let mut cat = (*book.catalogue).clone();
    for (id, name, vital) in [
        (91, "Revitalize Other I", Vital::Stamina),
        (95, "Mana Boost Other I", Vital::Mana),
    ] {
        cat.other_vital_spells.insert(
            id,
            VitalSpell {
                id,
                name: name.into(),
                level: 1,
                difficulty: 50,
                mana: 10,
                effect: VitalEffect::Restore {
                    vital,
                    low: 10,
                    high: 20,
                },
                component_loss: 0,
            },
        );
        book.known.insert(id);
        book.formulas.insert(id, vec![1, 20]);
    }
    book.catalogue = Arc::new(cat);
    c.book = Arc::new(book);
}

/// A healer that knows the spells on others, with full vitals and nothing in its pack.
fn helper() -> Character {
    let mut c = healer(300, 0);
    c.restoratives.clear();
    boosts_on_others(&mut c);
    c
}

fn others(health: u32, stamina: u32, mana: u32) -> HealSettings {
    HealSettings {
        health_others_below: health,
        stamina_others_below: stamina,
        mana_others_below: mana,
        ..HealSettings::default()
    }
}

fn cast_at(spell: u32, target: u32) -> String {
    String::from(Command::Cast {
        spell,
        target: Some(target),
    })
}

/// The Heal Other Auto-Heal chooses for `c`.
fn heal_other(c: &Character) -> u32 {
    match heal::spell_for_other(c, &HealSettings::default(), Vital::Health)
        .expect("a heal on others")
        .act
    {
        Act::Cast(id) => id,
        a => panic!("{a:?}"),
    }
}

#[test]
fn heal_others_casts_a_heal_on_a_fellow_under_its_line() {
    use crate::follow::sample::LEADER;
    let c = helper();
    let mut r = rig_with(&c, others(50, 0, 0));
    among(&mut r, vec![fellow(150, 300, 200, 5.0)]);
    r.run(1.0, 0.5);
    assert_eq!(commands(&r), [cast_at(heal_other(&c), LEADER)]);
    let doing = row(&r).doing.unwrap_or_default();
    assert!(
        doing.starts_with("Casting Heal Other") && doing.ends_with("on Hamar for health."),
        "{doing}"
    );
}

#[test]
fn heal_others_is_off_by_default_and_leaves_fellows_out_of_reach_or_sight_or_dead() {
    let c = helper();
    // Off: the lines are 0.
    let mut r = rig_with(&c, HealSettings::default());
    among(&mut r, vec![fellow(50, 10, 10, 5.0)]);
    r.run(5.0, 0.5);
    assert!(r.world.sent.is_empty(), "{:?}", commands(&r));
    // Beyond 20 metres, out of sight, or dead.
    let far = fellow(150, 300, 200, 25.0);
    let unseen = crate::follow::Mate {
        in_view: false,
        ..fellow(150, 300, 200, 5.0)
    };
    let dead = fellow(0, 300, 200, 5.0);
    for m in [far, unseen, dead] {
        let mut r = rig_with(&c, others(50, 50, 50));
        among(&mut r, vec![m.clone()]);
        r.run(5.0, 0.5);
        assert!(r.world.sent.is_empty(), "{m:?}: {:?}", commands(&r));
    }
}

#[test]
fn restam_and_infuse_others_restore_a_fellows_stamina_and_mana() {
    use crate::follow::sample::LEADER;
    let c = helper();
    let mut r = rig_with(&c, others(0, 30, 30));
    among(&mut r, vec![fellow(400, 60, 200, 5.0)]);
    r.run(1.0, 0.5);
    assert_eq!(commands(&r), [cast_at(91, LEADER)], "Revitalize Other");
    let mut r = rig_with(&c, others(0, 30, 30));
    among(&mut r, vec![fellow(400, 300, 40, 5.0)]);
    r.run(1.0, 0.5);
    assert_eq!(commands(&r), [cast_at(95, LEADER)], "Mana Boost Other");
    // Over the lines: nothing.
    let mut r = rig_with(&c, others(0, 30, 30));
    among(&mut r, vec![fellow(400, 120, 100, 5.0)]);
    r.run(5.0, 0.5);
    assert!(r.world.sent.is_empty(), "{:?}", commands(&r));
}

#[test]
fn its_own_heal_goes_before_a_fellows_and_a_fellow_healed_is_given_time_to_show_it() {
    use crate::follow::sample::LEADER;
    let mut c = helper();
    c.health = (100, 400);
    let mut r = rig_with(&c, others(50, 0, 0));
    among(&mut r, vec![fellow(150, 300, 200, 5.0)]);
    r.after(0.5);
    assert_eq!(commands(&r), [cast(106)], "its own health first");
    heals(&mut r, &mut c, Vital::Health, 300);
    r.run(5.0, 0.5);
    let other = cast_at(heal_other(&c), LEADER);
    assert_eq!(
        &commands(&r)[1..],
        std::slice::from_ref(&other),
        "then the fellow's"
    );
    // Done, but the fellow's health has not shown it yet: it waits a moment, then again.
    r.world.answer_last(Ok(()));
    r.run(2.0, 0.5);
    assert_eq!(commands(&r).len(), 2, "{:?}", commands(&r));
    r.run(2.0, 0.5);
    assert_eq!(commands(&r)[2..], [other]);
}

#[test]
fn heal_others_lines_are_settings_of_auto_heal() {
    let mut s = HealSettings::default();
    for (key, v) in [
        ("health_others_below", 55),
        ("stamina_others_below", 25),
        ("mana_others_below", 15),
    ] {
        s.set(key, &v.to_string()).expect("taken");
    }
    assert_eq!(
        (
            s.health_others_below,
            s.stamina_others_below,
            s.mana_others_below
        ),
        (55, 25, 15)
    );
    assert!(s.heals_others());
    assert!(!HealSettings::default().heals_others());
    s.set("recovery_retry_ms", "200").expect("taken");
    assert_eq!(s.recovery_retry_ms, 1000, "never under a second");
    s.set("recovery_retry_ms", "9000").expect("taken");
    assert_eq!(s.recovery_retry_ms, 5000);
    assert!(s.set("recovery_retry_ms", "soon").is_err());
}

// Recovery Retry
// -------------------------------------------------------------------------------------------------

/// A healer with Mana Conversion trained, nothing in its pack, hurt under its line.
fn converter() -> Character {
    let mut c = healer(300, 0);
    c.skills.insert(
        heal::MANA_CONVERSION,
        Skill {
            name: "Mana Conversion".into(),
            current: 200,
            trained: true,
        },
    );
    c.restoratives.clear();
    c.health = (100, 400);
    c
}

fn retrying_every(ms: u32) -> HealSettings {
    HealSettings {
        recovery_retry_ms: ms,
        failsafe: false,
        ..HealSettings::default()
    }
}

#[test]
fn a_heal_refused_for_mana_is_tried_again_after_recovery_retry_with_mana_conversion_trained() {
    let c = converter();
    let mut r = rig_with(&c, retrying_every(2000));
    r.after(0.5);
    assert_eq!(commands(&r), [cast(106)]);
    r.world.answer_last(Err("failed (0x0401)"));
    r.run(1.5, 0.5);
    assert_eq!(commands(&r).len(), 1, "not before its gap");
    r.run(1.0, 0.5);
    assert_eq!(
        commands(&r),
        [cast(106), cast(106)],
        "again after 2 seconds"
    );
    assert!(
        r.lines(LineKind::Note)
            .iter()
            .any(|l| l.contains("Heal Self VI: not enough mana. It is tried again every 2000 ms")),
        "{:?}",
        r.lines(LineKind::Note)
    );
    // It goes through: the run ends and says so.
    r.world.answer_last(Ok(()));
    r.run(1.0, 0.5);
    assert!(
        r.lines(LineKind::Note)
            .iter()
            .any(|l| l.contains("Heal Self VI went through after 1 cast refused for mana")),
        "{:?}",
        r.lines(LineKind::Note)
    );
}

#[test]
fn without_mana_conversion_a_refusal_for_mana_still_waits_ten_seconds() {
    let mut c = converter();
    c.skills.remove(&heal::MANA_CONVERSION);
    let mut r = rig_with(&c, retrying_every(1000));
    r.after(0.5);
    r.world.answer_last(Err("failed (0x0401)"));
    r.run(8.0, 0.5);
    assert_eq!(
        commands(&r).len(),
        1,
        "no roll to wait for: {:?}",
        commands(&r)
    );
    assert!(notes(&r).contains(&"Auto-Heal waits for mana to cast.".to_owned()));
}

#[test]
fn recovery_retry_stops_after_twenty_refusals_in_a_row() {
    let c = converter();
    let mut r = rig_with(&c, retrying_every(1000));
    for _ in 0..120 {
        r.after(0.5);
        if !r.world.outstanding.is_empty() {
            r.world.answer_last(Err("failed (0x0401)"));
        }
        if commands(&r).len() >= heal::RECOVERY_REFUSALS as usize && r.world.outstanding.is_empty()
        {
            break;
        }
    }
    assert_eq!(commands(&r).len(), heal::RECOVERY_REFUSALS as usize);
    r.run(8.0, 0.5);
    assert_eq!(
        commands(&r).len(),
        heal::RECOVERY_REFUSALS as usize,
        "then casting waits as before"
    );
    assert!(
        r.lines(LineKind::Note)
            .iter()
            .any(|l| l.contains("Recovery Retry stopped after 20 casts refused for mana")),
        "{:?}",
        r.lines(LineKind::Note)
    );
}

#[test]
fn with_too_little_mana_for_any_heal_one_goes_on_mana_conversions_roll_after_the_potions() {
    let mut c = converter();
    c.mana = (5, 400);
    let p = plan(&c, Vital::Health);
    assert_eq!(
        methods(&p),
        [(Method::Spells, "Heal Self I".to_owned())],
        "the cheapest heal, on the roll"
    );
    let mut r = rig_with(&c, retrying_every(1000));
    r.after(0.5);
    assert_eq!(commands(&r), [cast(101)]);
    // A potion goes first while there is one.
    let mut c = converter();
    c.mana = (5, 400);
    c.restoratives = crate::sample::healing_pack();
    let p = plan(&c, Vital::Health);
    assert_eq!(
        methods(&p),
        [
            (Method::Potions, "Health Potion".to_owned()),
            (Method::Spells, "Heal Self I".to_owned())
        ]
    );
    // Without Mana Conversion, or with no mana at all, there is no roll.
    let mut c = converter();
    c.mana = (5, 400);
    c.skills.remove(&heal::MANA_CONVERSION);
    assert!(plan(&c, Vital::Health).usable.is_empty());
    let mut c = converter();
    c.mana = (0, 400);
    assert!(plan(&c, Vital::Health).usable.is_empty());
    // Only under the fight line: a top-off never gambles.
    let mut c = converter();
    c.mana = (5, 400);
    c.health = (300, 400);
    assert!(plan(&c, Vital::Health).usable.is_empty());
}

#[test]
fn with_use_kits_in_magic_mode_off_kits_wait_in_the_magic_stance() {
    let mut c = with_kits();
    c.health = HURT;
    c.stance = Stance::Magic;
    // On, as RynthAi starts: the kit goes first in any stance.
    assert_eq!(plan(&c, Vital::Health).usable[0].method, Method::Kits);
    let s = HealSettings {
        kits_in_magic: false,
        ..HealSettings::default()
    };
    let health = |c: &Character| {
        plans(c, &s, &none())
            .into_iter()
            .find(|p| p.vital == Vital::Health)
            .expect("a plan")
    };
    let p = health(&c);
    assert!(p.unusable.contains(&(Method::Kits, Unusable::MagicStance)));
    assert_eq!(p.choice(50).expect("a choice").method, Method::Spells);
    assert_eq!(p.nothing(), None);
    let mut r = rig_with(&c, s.clone());
    r.after(0.5);
    assert!(
        !commands(&r).contains(&kit(GIFTED_KIT)),
        "{:?}",
        commands(&r)
    );
    // Out of the magic stance the kit is used again.
    c.stance = Stance::Peace;
    assert_eq!(health(&c).usable[0].method, Method::Kits);
}

#[test]
fn stamina_kits_have_their_own_least_chance() {
    let mut c = with_kits();
    let kit_chance = |c: &Character| {
        plan(c, Vital::Stamina)
            .usable
            .iter()
            .find(|ch| ch.method == Method::Kits)
            .map(heal::Choice::percent)
    };
    // About four chances in five, in the magic stance the sample stands in.
    c.stamina = (20, 200);
    let p = plan(&c, Vital::Stamina);
    let pct = kit_chance(&c).expect("a stamina kit");
    assert!(pct > 0 && pct < 100, "{pct}");
    let mut s = HealSettings {
        min_chance: 0,
        stamina_kit_min_chance: pct + 1,
        ..HealSettings::default()
    };
    let chosen = |s: &HealSettings| {
        p.choice_by(|m| s.least_chance(Vital::Stamina, m))
            .expect("a choice")
            .method
    };
    assert_ne!(chosen(&s), Method::Kits);
    s.stamina_kit_min_chance = pct;
    assert_eq!(chosen(&s), Method::Kits);
    // Only stamina kits: health's kits and stamina's other ways keep the kit success number.
    assert_eq!(s.least_chance(Vital::Health, Method::Kits), 0);
    assert_eq!(s.least_chance(Vital::Stamina, Method::Spells), 0);
    assert_eq!(HealSettings::default().stamina_kit_min_chance, 70);
    // Auto-Heal goes by it.
    s.stamina_kit_min_chance = 100;
    let mut r = rig_with(&c, s);
    r.after(0.5);
    assert!(!commands(&r).is_empty());
    assert!(
        !commands(&r).contains(&kit(STAMINA_KIT)),
        "{:?}",
        commands(&r)
    );
}

// Weapons Back After Heals
// -------------------------------------------------------------------------------------------------

/// After a fight with the sword, the debuff wand in hand in the magic stance, the sword in the
/// pack and health low: the heal needs no swap, so Pyreal's own put-back has nothing to do.
fn wand_after_a_fight(s: HealSettings) -> (Character, Rig) {
    let mut c = sword_in_hand();
    c.health = (400, 400);
    let mut r = rig_with(&c, s);
    r.run(1.0, 0.5);
    assert!(commands(&r).is_empty(), "{:?}", commands(&r));
    c.caster = Some(WAND);
    c.weapon = None;
    c.stance = Stance::Magic;
    c.fighting = false;
    c.stowed.push(crate::character::Item {
        id: SWORD,
        name: "Sword".into(),
        item_type: crate::sample::WEAPON_TYPE,
        mana: None,
        appraised: None,
        unenchantable: false,
    });
    c.health = (100, 400);
    set(&mut r, &c);
    r.run(1.0, 0.5);
    assert_eq!(commands(&r), [cast(106)]);
    heals(&mut r, &mut c, Vital::Health, 300);
    (c, r)
}

#[test]
fn weapons_back_after_heals_puts_the_fights_weapon_back_after_a_heal_spell() {
    let s = HealSettings {
        weapons_back: true,
        ..HealSettings::default()
    };
    let (mut c, mut r) = wand_after_a_fight(s);
    r.run(6.0, 0.5);
    assert_eq!(commands(&r), [cast(106), wield(SWORD)]);
    r.world.answer_last(Ok(()));
    c.caster = None;
    c.weapon = Some(SWORD);
    c.stance = Stance::Melee;
    c.stowed.clear();
    set(&mut r, &c);
    r.run(6.0, 0.5);
    assert_eq!(commands(&r).len(), 2, "once: {:?}", commands(&r));
}

#[test]
fn without_weapons_back_after_heals_the_wand_stays_in_hand() {
    assert!(!HealSettings::default().weapons_back);
    let (_, mut r) = wand_after_a_fight(HealSettings::default());
    r.run(20.0, 0.5);
    assert_eq!(commands(&r), [cast(106)]);
}

#[test]
fn weapons_back_after_heals_waits_while_something_is_to_be_fought() {
    let s = HealSettings {
        weapons_back: true,
        ..HealSettings::default()
    };
    let (mut c, mut r) = wand_after_a_fight(s);
    // The character is attacking again.
    c.fighting = true;
    set(&mut r, &c);
    r.run(6.0, 0.5);
    assert_eq!(commands(&r), [cast(106)]);
}

#[test]
fn weapons_back_after_heals_leaves_a_weapon_no_longer_carried() {
    let s = HealSettings {
        weapons_back: true,
        ..HealSettings::default()
    };
    let (mut c, mut r) = wand_after_a_fight(s);
    c.stowed.clear();
    set(&mut r, &c);
    r.run(20.0, 0.5);
    assert_eq!(commands(&r), [cast(106)]);
}

// Cast Dispel Self and Use Dispel Items
// -------------------------------------------------------------------------------------------------

const DISPEL: u32 = 900;
const FIRE_VULN: u32 = 801;
const RUNE: u32 = 0x5000_0050;
const GROMNIE: u32 = 0x5000_0051;

/// A healer at full vitals, wand in hand, who knows Eradicate Life Magic Self, with Fire
/// Vulnerability of level `level` (1 to 7) on it.
fn vulnerable(level: u32) -> Character {
    use crate::character::{Aim, Catalogue, Effect};
    let mut c = healer(300, 300);
    let mut spells: Vec<_> = c.book.catalogue.spells.values().cloned().collect();
    crate::sample::family(
        &mut spells,
        FIRE_VULN,
        "Fire Vulnerability Other",
        500,
        School::Creature,
        Aim::Other,
        60,
    );
    let old = &c.book.catalogue;
    let cat = Catalogue::new(spells, old.components.clone())
        .with_vital_spells(old.vital_spells.values().cloned().collect())
        .with_dispels(vec![heal::DispelSpell {
            id: DISPEL,
            name: heal::DISPEL_SPELL.into(),
            difficulty: 250,
            mana: 30,
        }]);
    let mut book = (*c.book).clone();
    book.catalogue = Arc::new(cat);
    book.known.insert(DISPEL);
    book.formulas.insert(DISPEL, vec![6, 20]);
    c.book = Arc::new(book);
    let vuln = c.book.catalogue.spells[&(FIRE_VULN + level - 1)].clone();
    c.effects.push(Effect {
        spell: vuln.id,
        category: vuln.family.category,
        difficulty: vuln.difficulty,
        left: Some(Duration::from_secs(50)),
        source: Some(0x8000_0001),
    });
    c.caster = Some(WAND);
    c.stance = Stance::Magic;
    c.fighting = false;
    c
}

#[test]
fn cast_dispel_self_casts_eradicate_life_magic_self_on_a_vulnerability() {
    let s = HealSettings {
        cast_dispel_self: true,
        ..HealSettings::default()
    };
    let mut c = vulnerable(5);
    let mut r = rig_with(&c, s);
    r.after(0.5);
    assert_eq!(commands(&r), [cast(DISPEL)]);
    r.world.answer_last(Ok(()));
    c.effects.clear();
    set(&mut r, &c);
    r.run(6.0, 0.5);
    assert_eq!(commands(&r), [cast(DISPEL)], "once it is off, no more");
}

#[test]
fn no_dispel_without_the_setting_or_without_a_vulnerability() {
    let c = vulnerable(5);
    let mut r = rig(&c);
    r.run(6.0, 0.5);
    assert!(commands(&r).is_empty(), "{:?}", commands(&r));
    let s = HealSettings {
        cast_dispel_self: true,
        use_dispel_items: true,
        ..HealSettings::default()
    };
    let mut c = vulnerable(5);
    c.effects.clear();
    c.dispel_items = vec![(RUNE, "Rune of Dispel".into())];
    let mut r = rig_with(&c, s);
    r.run(6.0, 0.5);
    assert!(commands(&r).is_empty(), "{:?}", commands(&r));
}

#[test]
fn a_vulnerability_harder_than_the_dispel_is_left_to_the_items() {
    let s = HealSettings {
        cast_dispel_self: true,
        use_dispel_items: true,
        ..HealSettings::default()
    };
    // Level VII (300) is past Eradicate's 250.
    let mut c = vulnerable(7);
    c.dispel_items = vec![(RUNE, "Rune of Dispel".into())];
    let mut r = rig_with(&c, s);
    r.after(0.5);
    assert_eq!(commands(&r), [used(RUNE)]);
}

#[test]
fn use_dispel_items_uses_a_rune_or_a_gromnie_as_vtank_does() {
    let s = HealSettings {
        use_dispel_items: true,
        ..HealSettings::default()
    };
    let mut c = vulnerable(5);
    c.dispel_items = vec![
        (GROMNIE, "Chocolate Gromnie".into()),
        (RUNE, "Rune of Dispel".into()),
    ];
    let mut r = rig_with(&c, s.clone());
    r.after(0.5);
    // The rune comes first in VTank's list.
    assert_eq!(commands(&r), [used(RUNE)]);
    // Without the rune, the gromnie, which takes off one of 350 or less.
    c.dispel_items = vec![(GROMNIE, "Chocolate Gromnie".into())];
    let mut r = rig_with(&c, s);
    r.after(0.5);
    assert_eq!(commands(&r), [used(GROMNIE)]);
}
