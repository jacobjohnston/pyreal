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

/// Auto-Combat as Auto-Heal's fight lines see it: on, with a Monster Range of 50 metres.
struct Combatant;

impl crate::activity::Activity<String> for Combatant {
    fn id(&self) -> &str {
        "combatant"
    }

    fn name(&self) -> &str {
        "Combatant"
    }

    fn priority(&self) -> crate::activity::Priority {
        crate::activity::Priority::Combat
    }

    fn feature(&self) -> Option<BotFeature> {
        Some(BotFeature::Combat)
    }

    fn monster_range(&self) -> Option<f32> {
        Some(50.0)
    }

    fn want(&mut self, _: &crate::activity::View<'_>) -> Option<crate::Want> {
        None
    }

    fn next(
        &mut self,
        _: &crate::activity::View<'_>,
        _: &mut crate::clock::Budget<'_>,
    ) -> crate::activity::Step<String> {
        crate::activity::Step::Working
    }

    fn answered(
        &mut self,
        _: &crate::Answer,
        _: &crate::activity::View<'_>,
    ) -> crate::activity::After {
        crate::activity::After::More
    }
}

/// A monster `metres` away, or none.
fn monster_at(r: &mut Rig, metres: Option<f32>) {
    r.world.obs.field = metres.map(|m| {
        Arc::new(crate::Field {
            monsters: vec![crate::sample_combat::monster(
                0x8000_0001,
                "Drudge Skulker",
                m,
            )],
            ..crate::Field::default()
        })
    });
}

/// Auto-Heal with `s` over `c`, Auto-Combat on, and a monster `metres` away: a fight within
/// Monster Range.
fn fighting(c: &Character, s: HealSettings, metres: Option<f32>) -> Rig {
    let mut r = rig_with(c, s);
    r.auto.add(Box::new(Combatant));
    r.on(BotFeature::Combat).expect("allowed");
    monster_at(&mut r, metres);
    r
}

/// An observation with a monster within Monster Range while Auto-Combat runs.
fn in_range(o: &mut crate::Observation) {
    o.threat.in_range = true;
    o.threat.combat_on = true;
}

/// What Auto-Heal with `s` first sends for `c` between fights, and what its row says it does.
fn first_step(c: &Character, s: &HealSettings) -> (Vec<String>, Option<String>) {
    let mut r = rig_with(c, s.clone());
    r.after(0.5);
    (commands(&r), row(&r).doing)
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
    let s = HealSettings {
        stamina_idle_below: 95,
        ..HealSettings::default()
    };
    let mut r = rig_with(&c, s);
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
    // RynthAi refills mana with Stamina to Mana alone: Mana Boost is never cast.
    assert_eq!(
        first,
        [
            (Vital::Health, "Heal Self VI".to_owned()),
            (Vital::Stamina, "Revitalize Self VI".to_owned()),
            (Vital::Mana, "Stamina to Mana Self VI".to_owned()),
        ]
    );
    let mana = &all[2];
    assert_eq!(
        methods(mana),
        [
            (Method::Spells, "Stamina to Mana Self VI".to_owned()),
            (Method::Potions, "Mana Potion".to_owned())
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
fn health_comes_first_then_mana_then_stamina() {
    let mut c = with_kits();
    c.health = HURT;
    c.stamina = (50, 200);
    c.mana = (50, 400);
    let mut r = fighting(&c, HealSettings::default(), Some(10.0));
    r.after(0.5);
    assert_eq!(commands(&r), [kit(GIFTED_KIT)]);
    heals(&mut r, &mut c, Vital::Health, 300);
    r.run(1.0, 0.5);
    // Stamina is at its floor for Stamina to Mana, so the mana potion goes.
    assert_eq!(commands(&r)[1], used(MANA_POTION));
    heals(&mut r, &mut c, Vital::Mana, 300);
    r.run(1.5, 0.5);
    assert_eq!(commands(&r)[2], kit(STAMINA_KIT));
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
        &"Gifted Healing Kit did not restore health 5 consecutive times. Retrying in 2 minutes."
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
        &"The client would not use Health Potion 5 consecutive times. Retrying in 2 minutes."
            .to_owned()
    ));
}

#[test]
fn a_fizzle_is_cast_again_and_too_little_mana_rests_the_heal_a_moment() {
    let mut c = healer(300, 0);
    c.restoratives.clear();
    c.health = (100, 400);
    let mut r = rig_with(&c, no_failsafe());
    r.after(0.5);
    assert_eq!(commands(&r), [cast(106)]);
    r.world.answer_last(Err("your spell fizzled"));
    r.run(1.5, 0.5);
    assert_eq!(commands(&r), [cast(106), cast(106)]);
    // Without Mana Conversion no retry can help: Heal Self rests 2 seconds.
    r.world.answer_last(Err("failed (0x0401)"));
    r.run(1.5, 0.5);
    assert_eq!(commands(&r).len(), 2, "it rests");
    r.run(2.0, 0.5);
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
fn a_cast_from_peace_goes_into_the_magic_stance_and_stays_there() {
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
    // RynthAi leaves the stance and the caster as they are.
    r.run(5.0, 0.5);
    assert_eq!(commands(&r).len(), 2, "{:?}", commands(&r));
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

/// The server lets no kit be used on a character with an item of its own in a trade: the same kit
/// was refused each second for as long as the window stood open.
#[test]
fn a_kit_refused_for_an_open_trade_waits_until_the_trade_closes() {
    let mut c = with_kits();
    c.health = HURT;
    c.skills.remove(&School::Life.skill());
    c.restoratives.retain(|i| i.id == GIFTED_KIT);
    let mut r = rig(&c);
    let mut inv = crate::inventory::Inventory {
        trading: true,
        ..Default::default()
    };
    r.world.obs.inventory = Some(Arc::new(inv.clone()));
    r.after(0.5);
    assert_eq!(commands(&r), [kit(GIFTED_KIT)]);
    r.world.answer_last(Err("failed (0x0453)"));
    r.run(60.0, 0.5);
    assert_eq!(commands(&r).len(), 1, "{:?}", commands(&r));
    inv.trading = false;
    r.world.obs.inventory = Some(Arc::new(inv));
    r.run(2.0, 0.5);
    assert_eq!(commands(&r).len(), 2, "{:?}", commands(&r));
}

#[test]
fn a_one_click_kit_is_used_with_a_plain_use() {
    let mut c = with_kits();
    c.health = HURT;
    for r in &mut c.restoratives {
        r.one_click = r.id == GIFTED_KIT;
    }
    let mut r = rig(&c);
    r.after(0.5);
    assert_eq!(commands(&r), [used(GIFTED_KIT)]);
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
fn a_vital_nothing_restores_does_not_hold_up_the_next_one() {
    let mut c = fighter();
    c.restoratives.retain(|i| i.vital == Some(Vital::Stamina));
    c.health = (100, 400);
    c.stamina = (50, 400);
    let mut r = fighting(&c, no_failsafe(), Some(10.0));
    r.after(0.5);
    assert_eq!(commands(&r), [used(STAMINA_POTION)]);
}

#[test]
fn the_row_says_what_it_is_doing() {
    let mut c = with_kits();
    // Over the top-off line, and steady.
    c.health = (390, 400);
    let mut r = fighting(&c, HealSettings::default(), Some(10.0));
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
    assert!(r
        .lines(LineKind::Stop)
        .iter()
        .any(|l| l.starts_with("Auto-Heal paused after")));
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
fn food_counts_only_by_its_name_and_field_rations_restore_stamina() {
    const RATIONS: u32 = 0x5000_0041;
    let mut c = fighter();
    c.restoratives.retain(|i| i.id == APPLE);
    c.restoratives.push(restorative(
        RATIONS,
        "Field Rations",
        RestorativeKind::Food,
        Vital::Stamina,
        10,
        12,
    ));
    c.stamina = (50, 400);
    let mut r = fighting(&c, HealSettings::default(), Some(10.0));
    r.after(0.5);
    assert_eq!(commands(&r), [used(RATIONS)]);
    assert_eq!(
        row(&r).doing.as_deref(),
        Some("Eating Field Rations for stamina.")
    );
    // An apple names no vital, so it is never eaten for one.
    c.restoratives.retain(|i| i.id == APPLE);
    let mut r = fighting(&c, HealSettings::default(), Some(10.0));
    r.run(3.0, 0.5);
    assert!(commands(&r).is_empty(), "{:?}", commands(&r));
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
    // None named: the first in the pack, as RynthAi takes it.
    assert_eq!(
        first(&HealSettings::default()).as_deref(),
        Some("Health Potion")
    );
    assert_eq!(
        first(&named(&["major health potion"])).as_deref(),
        Some("Major Health Potion")
    );
    // Named but not in the pack: the others still serve.
    assert_eq!(
        first(&named(&["Mana Potion"])).as_deref(),
        Some("Health Potion")
    );
    // The Items window's list sets them while Auto-Heal runs, a name a line.
    let mut s = HealSettings::default();
    s.set("items", "Mana Potion\n major health potion \n\n")
        .expect("the items setting");
    assert_eq!(s.items, ["Mana Potion", "major health potion"]);
    assert_eq!(first(&s).as_deref(), Some("Major Health Potion"));
    s.set("items", "").expect("an empty list");
    assert_eq!(first(&s).as_deref(), Some("Health Potion"));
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
    let mut r = fighting(&c, HealSettings::default(), Some(10.0));
    r.run(2.0, 0.5);
    assert!(commands(&r).is_empty(), "80 percent is over the fight line");
    // No monster within Monster Range: Top Off HP.
    monster_at(&mut r, None);
    set(&mut r, &c);
    r.run(1.5, 0.5);
    assert_eq!(commands(&r), [kit(GIFTED_KIT)]);
}

/// Auto-Loot with a corpse near to loot, before combat (Boost Loot Priority) or not.
struct Looter {
    boosted: bool,
}

impl crate::activity::Activity<String> for Looter {
    fn id(&self) -> &str {
        "looter"
    }

    fn name(&self) -> &str {
        "Looter"
    }

    fn priority(&self) -> crate::activity::Priority {
        if self.boosted {
            crate::activity::Priority::Buffs
        } else {
            crate::activity::Priority::Loot
        }
    }

    fn feature(&self) -> Option<BotFeature> {
        Some(BotFeature::Loot)
    }

    fn want(&mut self, _: &crate::activity::View<'_>) -> Option<crate::Want> {
        Some(crate::Want::looting(
            "The Corpse of Drudge Skulker is near.",
        ))
    }

    fn next(
        &mut self,
        _: &crate::activity::View<'_>,
        _: &mut crate::clock::Budget<'_>,
    ) -> crate::activity::Step<String> {
        crate::activity::Step::Working
    }

    fn answered(
        &mut self,
        _: &crate::Answer,
        _: &crate::activity::View<'_>,
    ) -> crate::activity::After {
        crate::activity::After::More
    }
}

// RynthAi's BoostLootHealsToTopOff: Heal At holds in a fight unless Boost Loot Priority has the
// corpse near go before it, when health is topped off before the walk to it.
#[test]
fn health_is_topped_off_with_a_monster_in_range_only_when_looting_goes_before_combat() {
    for boosted in [true, false] {
        let mut c = with_kits();
        c.health = (320, 400);
        let mut r = fighting(&c, HealSettings::default(), Some(10.0));
        r.auto.add(Box::new(Looter { boosted }));
        r.on(BotFeature::Loot).expect("allowed");
        r.run(1.5, 0.5);
        let kits = if boosted {
            vec![kit(GIFTED_KIT)]
        } else {
            vec![]
        };
        assert_eq!(commands(&r), kits, "boosted {boosted}");
    }
}

/// A healer in melee with two wands in the pack, hurt with only spells to heal by.
fn swordsman_with_wands() -> Character {
    let mut c = healer(300, 0);
    c.restoratives.clear();
    c.caster = None;
    c.weapon = Some(SWORD);
    c.pack_casters = vec![WAND, WAND + 1];
    c.stance = Stance::Melee;
    c.health = HURT;
    c
}

#[test]
fn a_caster_is_left_out_after_two_failed_wields_and_never_for_the_clients_refusal() {
    let c = swordsman_with_wands();
    let wield = |id| String::from(Command::Wield(id));
    let mut r = rig_with(&c, no_failsafe());
    for why in [
        "refused by the client: busy with an item",
        "failed (0x0036)",
        "failed (0x0036)",
    ] {
        r.after(0.5);
        assert_eq!(commands(&r).last(), Some(&wield(WAND)));
        r.world.answer_last(Err(why));
        r.run(10.5, 0.5);
    }
    assert_eq!(commands(&r).last(), Some(&wield(WAND + 1)));
    // Its skill is too low by the server's word: once is enough.
    let mut r = rig_with(&c, no_failsafe());
    r.after(0.5);
    r.world.answer_last(Err("failed (0x0468)"));
    r.run(11.0, 0.5);
    assert_eq!(commands(&r), [wield(WAND), wield(WAND + 1)]);
}

#[test]
fn a_stance_change_that_fails_is_asked_again_in_1_2_and_4_seconds() {
    let mut c = swordsman_with_wands();
    c.caster = Some(WAND);
    c.weapon = None;
    c.stance = Stance::Peace;
    let mut r = rig_with(&c, no_failsafe());
    r.after(0.5);
    for (n, wait) in [(1, 1.0), (2, 2.0), (3, 4.0)] {
        assert_eq!(commands(&r).len(), n);
        r.world.answer_last(Err("failed (0x0036)"));
        r.run(wait - 0.4, 0.1);
        assert_eq!(commands(&r).len(), n, "waits {wait} s");
        r.run(1.5, 0.1);
    }
    assert_eq!(commands(&r), vec![String::from(Command::Fight(true)); 4]);
}

#[test]
fn a_stance_change_held_back_is_dropped_when_the_caster_leaves_the_hand() {
    let mut c = swordsman_with_wands();
    c.caster = Some(WAND);
    c.pack_casters.clear();
    c.weapon = None;
    c.stance = Stance::Peace;
    // Under Heal At and over the emergency line of 30.
    c.health = (160, 400);
    let mut r = rig_with(&c, no_failsafe());
    r.auto.note_hand_cast();
    r.run(2.5, 0.5);
    assert!(commands(&r).is_empty(), "held for the player");
    assert_eq!(r.auto.hold(), Some(crate::Hold::HandCast));
    c.caster = None;
    c.weapon = Some(SWORD);
    set(&mut r, &c);
    r.run(5.0, 0.5);
    assert!(commands(&r).is_empty(), "{:?}", commands(&r));
}

/// A fighter who holds a wand only to heal is no mage: the fight does not wait for its mana.
#[test]
fn only_a_mage_waits_for_mana_with_a_caster_in_hand() {
    use crate::combat::Arm;
    use crate::sample_combat::{monster, weapon, Fight, WAND};
    use heal::FightDrain;
    use pyreal_plugin_api::combat::DamageType;
    let fights = |sword: bool| {
        let mut f = Fight::new(
            crate::CombatSettings {
                weapon: sword.then(|| "Sword".to_owned()),
                ..crate::sample_combat::settings()
            },
            vec![monster(1, "Drudge Skulker", 2.0)],
        );
        f.field.weapons = vec![
            weapon(7, "Sword", Arm::Melee, DamageType::Slash, false),
            weapon(WAND, "Ivory Wand", Arm::Caster, DamageType::Slash, true),
        ];
        assert_eq!(f.handle.fights_with_magic(), None, "nothing chosen yet");
        f.switch(BotFeature::Combat, true).expect("allowed");
        f.run(20);
        f.handle.fights_with_magic()
    };
    assert_eq!(fights(true), Some(false));
    assert_eq!(fights(false), Some(true));

    #[derive(Debug)]
    struct Fights(bool);
    impl FightDrain for Fights {
        fn drains(&self, _now: Duration) -> bool {
            false
        }
        fn fights_with_magic(&self) -> Option<bool> {
            Some(self.0)
        }
    }
    let waits = |mage: bool| {
        let mut c = only_stamina_to_mana();
        c.mana = (2, 400);
        c.stance = Stance::Magic;
        assert!(c.caster.is_some(), "a caster in hand");
        let mut r = Rig::new();
        r.auto.add(Box::new(
            AutoHeal::new(HealSettings::default()).with_drain(Box::new(Fights(mage))),
        ));
        r.auto.add(Box::new(Combatant));
        set(&mut r, &c);
        r.on(BotFeature::Vitals).expect("allowed");
        r.on(BotFeature::Combat).expect("allowed");
        monster_at(&mut r, Some(2.0));
        r.run(1.0, 0.5);
        row(&r)
            .doing
            .is_some_and(|d| d.contains("Mana regenerates"))
    };
    assert!(waits(true), "a mage waits");
    assert!(!waits(false), "a fighter fights on");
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
    // Under Heal At the kit goes, drain or not.
    c.health = HURT;
    set(&mut r, &c);
    r.run(1.5, 0.5);
    assert_eq!(commands(&r), [kit(GIFTED_KIT)]);
    // With no drain to cast the top-off goes as before.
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
    c.health = (240, 400);
    let mut r = fighting(&c, HealSettings::default(), Some(10.0));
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
    // Emergency Heal At alone heals out of the magic stance, at its line too.
    c.stance = Stance::Melee;
    c.health = (40, 400);
    let mut r = rig_with(
        &c,
        HealSettings {
            health_emergency_below: 10,
            failsafe: false,
            ..off
        },
    );
    r.after(0.5);
    assert_eq!(commands(&r), [used(HEALTH_POTION)]);
}

#[test]
fn under_the_emergency_line_out_of_the_magic_stance_a_kit_or_potion_comes_first() {
    let mut c = with_kits();
    c.caster = None;
    c.weapon = Some(SWORD);
    c.pack_casters = vec![WAND];
    c.stance = Stance::Melee;
    c.health = (100, 400);
    let s = no_failsafe();
    // The kit is unlikely with so much missing, so the potion goes.
    let mut r = rig_with(&c, s.clone());
    r.after(0.5);
    assert_eq!(commands(&r), [used(HEALTH_POTION)]);
    assert!(
        row(&r)
            .settings
            .expect("settings")
            .contains("Under 30 percent, kits and potions come first."),
        "{:?}",
        row(&r).settings
    );
    // A likely kit goes first.
    c.skills.get_mut(&HEALING).expect("Healing").current = 700;
    let mut r = rig_with(&c, s);
    r.after(0.5);
    assert_eq!(commands(&r), [kit(GIFTED_KIT)]);
}

#[test]
fn only_an_emergency_heal_goes_while_the_player_casts_by_hand() {
    let mut c = with_kits();
    // Under Heal At and over the emergency line of 30.
    c.health = (160, 400);
    let mut r = rig_with(&c, no_failsafe());
    r.auto.note_hand_cast();
    r.run(2.5, 0.5);
    assert!(commands(&r).is_empty(), "{:?}", commands(&r));
    c.health = (100, 400);
    set(&mut r, &c);
    r.after(0.1);
    assert_eq!(commands(&r).len(), 1, "within the wait");
}

#[test]
fn stamina_to_health_goes_first_under_its_line_while_stamina_is_over_its_share() {
    let mut c = with_kits();
    knows_stamina_to_health(&mut c);
    c.caster = None;
    c.weapon = Some(SWORD);
    c.pack_casters = vec![WAND];
    c.stance = Stance::Melee;
    let s = HealSettings {
        health_emergency_below: 20,
        failsafe: false,
        ..HealSettings::default()
    };
    // Under its line of 30 and over the emergency line: ahead of the kits, and it takes up the
    // wand though a kit is carried.
    c.health = (100, 400);
    c.stamina = (300, 400);
    let (sent, doing) = first_step(&c, &s);
    assert_eq!(sent, [wield(WAND)]);
    assert_eq!(
        doing.as_deref(),
        Some("Casting Stamina to Health Self VI for health.")
    );
    // Stamina at its share of 20 percent or under: not cast, and Heal Self takes the wand only
    // because the kit is under Kit Min Success between fights.
    c.stamina = (80, 400);
    let (_, doing) = first_step(&c, &s);
    assert_eq!(doing.as_deref(), Some("Casting Heal Self VI for health."));
    // Under the emergency line: the kit or potion first.
    c.stamina = (300, 400);
    c.health = (60, 400);
    assert_eq!(first_step(&c, &s).0, [used(HEALTH_POTION)]);
    // At its line exactly it still goes.
    c.health = (120, 400);
    let (_, doing) = first_step(&c, &s);
    assert_eq!(
        doing.as_deref(),
        Some("Casting Stamina to Health Self VI for health.")
    );
}

#[test]
fn a_stamina_refill_started_under_its_line_runs_on_to_restam_to() {
    let potions = |restam_to: u32| {
        let mut c = fighter();
        c.stamina = (50, 200);
        let mut r = fighting(
            &c,
            HealSettings {
                restam_to,
                ..HealSettings::default()
            },
            Some(10.0),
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
        c.health = (300, 400);
        c.stamina = (50, 200);
        c.items_ready = false;
        let mut r = fighting(&c, HealSettings::default(), Some(10.0));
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
fn a_heal_spell_holds_a_caster_from_the_pack_and_leaves_it_in_hand() {
    let mut c = sword_in_hand();
    let mut r = rig_with(&c, no_failsafe());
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
    // As RynthAi's, only Weapons Back After Heals puts the sword back.
    r.run(5.0, 0.5);
    assert_eq!(commands(&r).len(), 2, "{:?}", commands(&r));
}

#[test]
fn no_caster_is_held_while_a_kit_or_potion_will_do() {
    let mut c = sword_in_hand();
    c.restoratives = crate::sample::healer(300, 300).restoratives;
    c.health = (200, 400);
    let p = plan(&c, Vital::Health);
    assert!(p.usable.iter().any(|u| u.swap == Some(WAND)), "{p:?}");
    let mut r = rig_with(&c, no_failsafe());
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
    let mut r = rig_with(&c, no_failsafe());
    r.after(0.5);
    assert_eq!(commands(&r), [wield(WAND)]);
    r.world.answer_last(Err("failed (0x0036)"));
    // A switch that failed waits 10 seconds before the next.
    r.run(5.0, 0.5);
    assert_eq!(commands(&r), [wield(WAND)]);
    r.run(6.0, 0.5);
    assert_eq!(commands(&r), [wield(WAND), wield(WAND)]);
    r.world.answer_last(Err("failed (0x0036)"));
    r.run(11.0, 0.5);
    assert_eq!(commands(&r)[2..], [wield(STAFF)], "after two failures");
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
        KitResult::read("You heal yourself for 1,052 Health points."),
        Some(KitResult::Healed {
            vital: Vital::Health,
            amount: 1_052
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
    assert_eq!(
        KitResult::read("You critically heal yourself for 80 Health points."),
        Some(KitResult::Healed {
            vital: Vital::Health,
            amount: 80
        })
    );
    assert_eq!(
        KitResult::read("Sanya is already at full stamina!"),
        Some(KitResult::Full(Vital::Stamina))
    );
    assert_eq!(
        KitResult::read("Bob says, \"Sanya is already at full health!\""),
        None
    );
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
fn a_heal_spells_result_line_ends_its_wait_though_blows_outweigh_it() {
    let mut c = healer(300, 300);
    c.restoratives.clear();
    c.health = (200, 400);
    let spell = plan(&c, Vital::Health).usable[0].what.clone();
    // (when the line comes, how long until the next cast)
    for (before_answer, line, most) in [(true, true, 1.0), (false, true, 1.0), (false, false, 4.5)]
    {
        let mut r = rig(&c);
        r.after(0.5);
        assert_eq!(commands(&r).len(), 1);
        let mut hurt = c.clone();
        hurt.health.0 = 150;
        let said = format!("You cast {spell} and restore 40 points of your health.");
        if before_answer {
            r.world.obs.loot_lines = vec![said.clone()];
            set(&mut r, &hurt);
            r.after(0.1);
            r.world.obs.loot_lines.clear();
        }
        r.world.answer_last(Ok(()));
        set(&mut r, &hurt);
        r.after(0.1);
        if line && !before_answer {
            r.world.obs.loot_lines = vec![said];
            r.after(0.1);
            r.world.obs.loot_lines.clear();
        }
        let mut waited = 0.0;
        while commands(&r).len() < 2 && waited < 8.0 {
            r.after(0.1);
            waited += 0.1;
        }
        assert!(waited <= most, "{before_answer} {line}: {waited}");
        assert!(line || waited > 3.0, "without its line: {waited}");
    }
}

#[test]
fn a_heal_that_restores_nothing_reads_health_as_full_until_it_or_its_most_changes() {
    let mut c = healer(300, 300);
    c.restoratives.clear();
    c.health = (360, 400);
    let spell = plan(&c, Vital::Health).usable[0].what.clone();
    let mut r = rig(&c);
    r.after(0.5);
    assert_eq!(commands(&r).len(), 1);
    r.world.answer_last(Ok(()));
    r.world.obs.loot_lines = vec![format!(
        "You cast {spell} and restore 0 points of your health."
    )];
    r.after(0.1);
    r.world.obs.loot_lines.clear();
    r.run(30.0, 0.5);
    assert_eq!(commands(&r).len(), 1, "360 of 400 is all there is");
    c.health = (300, 400);
    set(&mut r, &c);
    r.after(1.0);
    assert_eq!(commands(&r).len(), 2, "hurt under it");
    r.world.answer_last(Ok(()));
    c.health = (361, 400);
    set(&mut r, &c);
    r.run(2.0, 0.5);
    assert_eq!(commands(&r).len(), 3, "above it, it was not the most");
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
    let first = |c: &Character, stamina_below: u32| {
        let s = HealSettings {
            stamina_below,
            ..HealSettings::default()
        };
        let mut r = rig_with(c, s);
        r.after(0.5);
        commands(&r)
    };
    // The floor is Re-stam At: at it, stamina is refilled first.
    c.stamina = (160, 400);
    assert_eq!(first(&c, 40), [cast(116)]);
    c.stamina = (164, 400);
    assert_eq!(first(&c, 40), [cast(136)]);
    // And never under 15 percent, whatever the line.
    c.stamina = (60, 400);
    assert_eq!(first(&c, 10), [cast(116)]);
    c.stamina = (64, 400);
    assert_eq!(first(&c, 10), [cast(136)]);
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
fn an_emergency_potion_goes_while_a_heal_spell_lands_then_the_next_spell() {
    let mut c = mage_with_potions();
    c.health = (200, 400);
    let mut r = fighting(&c, no_failsafe(), Some(10.0));
    r.after(0.5);
    assert_eq!(commands(&r), [cast(106)]);
    r.world.answer_last(Ok(()));
    r.after(0.5);
    assert_eq!(commands(&r).len(), 1, "the spell settles");
    // A blow takes health under the emergency line while the spell lands.
    c.health = (80, 400);
    set(&mut r, &c);
    r.after(0.5);
    assert_eq!(commands(&r)[1], used(HEALTH_POTION));
    r.world.answer_last(Ok(()));
    r.run(6.0, 0.5);
    assert!(
        commands(&r).iter().filter(|k| **k == cast(106)).count() >= 2,
        "{:?}",
        commands(&r)
    );
}

/// A buff cast under way when health falls under the line is not stopped: the server finishes it
/// whatever the client does, and a kit asked for meanwhile would only wait behind it. The kit goes
/// as soon as the cast answers.
#[test]
fn a_buff_cast_under_way_finishes_and_the_heal_under_the_line_goes_next() {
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
    assert_eq!(r.world.count("cancel 1"), 0, "{:?}", r.world.calls);
    assert_eq!(commands(&r).len(), 1, "the kit waits: {:?}", commands(&r));
    r.world.answer_last(Ok(()));
    r.after(0.5);
    assert_eq!(commands(&r)[1], kit(GIFTED_KIT));
}

/// A cast that has had no answer for a while is stopped for a heal under the line: it may never
/// answer.
#[test]
fn a_cast_with_no_answer_for_a_while_gives_way_to_a_heal_under_the_line() {
    let mut c = with_kits();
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
    r.auto.add(Box::new(AutoHeal::new(HealSettings::default())));
    set(&mut r, &c);
    r.on(BotFeature::SelfBuff).expect("allowed");
    r.on(BotFeature::Vitals).expect("allowed");
    r.after(0.5);
    assert!(commands(&r)[0].starts_with("Cast"), "{:?}", commands(&r));
    c.fighting = true;
    c.health = HURT;
    set(&mut r, &c);
    r.after(4.0);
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
    let near = seen(&mut h, &c, 1.0, in_range);
    assert!(near.is_none(), "{near:?}");
    c.health = (200, 400);
    let hurt = seen(&mut h, &c, 3.0, in_range);
    assert!(hurt.is_some_and(|w| w.urgent));
    // A monster near with Auto-Combat off keeps Top Off HP.
    let mut c = with_kits();
    c.health = (320, 400);
    let mut h = AutoHeal::new(HealSettings::default());
    let off = seen(&mut h, &c, 1.0, |o| o.threat.in_range = true);
    assert!(off.is_some(), "{off:?}");
}

#[test]
fn next_is_kit_or_potion_says_when_the_next_heal_changes_no_stance() {
    use crate::activity::Activity;
    let mut c = with_kits();
    c.health = HURT;
    let mut h = AutoHeal::new(HealSettings::default());
    seen(&mut h, &c, 1.0, in_range);
    assert!(Activity::<String>::next_is_kit_or_potion(&h), "a kit");
    // The kit under Kit Min Success: the spell.
    let picky = HealSettings {
        min_chance: 95,
        ..HealSettings::default()
    };
    let mut h = AutoHeal::new(picky);
    seen(&mut h, &c, 1.0, in_range);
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
    assert!(held.is_none(), "{held:?}");
    // In the magic stance with a caster in hand, a spell changes nothing and still goes.
    c.caster = Some(WAND);
    c.weapon = None;
    c.stance = Stance::Magic;
    let mut h = AutoHeal::new(HealSettings::default());
    let w = seen(&mut h, &c, 1.0, |o| o.heal_hold = true);
    assert!(w.is_some());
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
    c.restoratives.clear();
    // Stamina to Mana Self VI costs 60: a reserve of 90 of 400.
    assert_eq!(c.mana_reserve(), 90);
    let s = HealSettings {
        mana_below: Some(10),
        ..HealSettings::default()
    };
    c.mana = (80, 400);
    let mut r = fighting(&c, s.clone(), Some(10.0));
    r.after(0.5);
    assert_eq!(
        commands(&r),
        [cast(136)],
        "under the reserve though over its own line of 10"
    );
    c.mana = (100, 400);
    let mut r = fighting(&c, s, Some(10.0));
    r.run(2.0, 0.5);
    assert!(commands(&r).is_empty(), "{:?}", commands(&r));
}

#[test]
fn under_the_emergency_line_a_likely_kit_goes_before_stamina_to_health_and_an_unlikely_one_after() {
    let mut c = with_kits();
    knows_stamina_to_health(&mut c);
    c.stance = Stance::Melee;
    c.stamina = (400, 400);
    c.restoratives.retain(|i| i.id == GIFTED_KIT);
    // 100 of 400: 300 missing.
    c.health = (100, 400);
    let s = no_failsafe();
    // Healing 300 against 300 missing: unlikely, so Stamina to Health goes.
    let (sent, doing) = first_step(&c, &s);
    assert_eq!(sent, [String::from(Command::Fight(true))]);
    assert_eq!(
        doing.as_deref(),
        Some("Casting Stamina to Health Self VI for health.")
    );
    // Healing 700: the kit is likely and goes first.
    c.skills.get_mut(&HEALING).expect("Healing").current = 700;
    assert_eq!(first_step(&c, &s).0, [kit(GIFTED_KIT)]);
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
fn a_mage_in_the_magic_stance_casts_heal_self_and_out_of_it_drinks_before_taking_up_the_wand() {
    let mut c = mage_with_potions();
    let s = HealSettings::default();
    for health in [100, 120, 160, 200, 239] {
        c.health = (health, 400);
        assert_eq!(first_health(&c, &s), Some(Act::Cast(106)), "{health}");
        assert_eq!(first_step(&c, &no_failsafe()).0, [cast(106)], "{health}");
    }
    // Holding a sword with the wand in the pack: the potion goes, and no wand is taken up.
    c.caster = None;
    c.weapon = Some(SWORD);
    c.pack_casters = vec![WAND];
    c.stance = Stance::Melee;
    c.health = (200, 400);
    let mut r = fighting(&c, no_failsafe(), Some(10.0));
    r.run(2.0, 0.5);
    assert_eq!(commands(&r), [used(HEALTH_POTION)]);
}

#[test]
fn heal_self_goes_with_too_little_mana_and_above_the_levels_allowed() {
    let s = HealSettings::default();
    // Too little mana for any Heal Self: it is cast all the same, as Mana Conversion may pay.
    let mut c = mage_with_potions();
    c.health = (200, 400);
    c.mana = (5, 500);
    assert_eq!(first_health(&c, &s), Some(Act::Cast(106)));
    assert_eq!(first_step(&c, &no_failsafe()).0, [cast(106)]);
    // Life Magic too low for any level it knows: the lowest above them.
    let mut c = mage_with_potions();
    c.health = (200, 400);
    c.skills
        .get_mut(&School::Life.skill())
        .expect("Life")
        .current = 1;
    let mut book = (*c.book).clone();
    book.known.retain(|id| !(101..=102).contains(id));
    c.book = Arc::new(book);
    assert_eq!(
        plans(&c, &s, &none())[0].usable.first().map(|u| u.act),
        Some(Act::Cast(103))
    );
    assert_eq!(first_step(&c, &no_failsafe()).0, [cast(103)]);
    // Revitalize waits for its cost.
    let mut c = healer(300, 0);
    c.restoratives.clear();
    c.mana = (5, 400);
    c.stamina = (40, 400);
    let mut r = fighting(&c, no_failsafe(), Some(10.0));
    r.run(2.0, 0.5);
    assert!(!commands(&r).contains(&cast(116)), "{:?}", commands(&r));
}

#[test]
fn in_an_emergency_with_a_caster_held_in_the_magic_stance_the_spell_goes_first() {
    let s = no_failsafe();
    let mut c = mage_with_potions();
    c.health = (60, 400);
    assert!(plans(&c, &s, &none())[0].emergency);
    assert_eq!(first_step(&c, &s).0, [cast(106)]);
    // Out of the magic stance the potion is quicker.
    c.stance = Stance::Melee;
    assert_eq!(first_step(&c, &s).0, [used(HEALTH_POTION)]);
    c.stance = Stance::Peace;
    assert_eq!(first_step(&c, &s).0, [used(HEALTH_POTION)]);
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
    let mut r = fighting(&c, HealSettings::default(), Some(10.0));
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
    c.health = (400, 400);
    set(&mut r, &c);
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
        heal_others: true,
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

/// RynthAi's FellowVitalsBook: the next cast on a fellow waits for the server's next word of it.
#[test]
fn a_fellow_is_healed_again_once_its_vitals_are_heard_again_or_after_3_seconds() {
    let c = helper();
    for heard in [true, false] {
        let mut r = rig_with(&c, others(50, 0, 0));
        among(&mut r, vec![fellow(60, 300, 200, 5.0)]);
        r.run(1.0, 0.5);
        r.world.answer_last(Ok(()));
        if heard {
            among(&mut r, vec![fellow(80, 300, 200, 5.0)]);
        }
        r.run(1.5, 0.5);
        assert_eq!(commands(&r).len(), if heard { 2 } else { 1 });
        r.run(2.5, 0.5);
        assert_eq!(commands(&r).len(), 2);
    }
}

#[test]
fn a_heal_on_a_fellow_refused_for_mana_leaves_auto_heals_own_spells() {
    let mut c = helper();
    let mut r = rig_with(&c, others(50, 0, 0));
    among(&mut r, vec![fellow(60, 300, 200, 5.0)]);
    r.run(1.0, 0.5);
    r.world.answer_last(Err("failed (0x0401)"));
    c.health = HURT;
    set(&mut r, &c);
    r.run(1.5, 0.5);
    let own = plan(&c, Vital::Health).usable[0].act;
    let Act::Cast(own) = own else {
        panic!("{own:?}")
    };
    assert_eq!(commands(&r)[1..], [cast(own)]);
}

/// A fellow at 1 of its 180 health was taken for dead, so two healers beside it did nothing.
#[test]
fn heal_others_heals_a_fellow_whose_health_rounds_to_0_percent() {
    use crate::follow::sample::LEADER;
    let c = helper();
    let mut r = rig_with(&c, others(50, 0, 0));
    among(&mut r, vec![fellow(1, 300, 200, 5.0)]);
    r.run(1.0, 0.5);
    assert_eq!(commands(&r), [cast_at(heal_other(&c), LEADER)]);
}

#[test]
fn heal_others_is_off_by_default_and_leaves_fellows_out_of_reach_or_sight_or_dead() {
    let c = helper();
    // Off: the switch, whatever the lines.
    let lines_alone = HealSettings {
        heal_others: HealSettings::default().heal_others,
        ..others(50, 50, 50)
    };
    for s in [HealSettings::default(), lines_alone] {
        let mut r = rig_with(&c, s);
        among(&mut r, vec![fellow(50, 10, 10, 5.0)]);
        r.run(5.0, 0.5);
        assert!(r.world.sent.is_empty(), "{:?}", commands(&r));
    }
    // Beyond 30 metres, out of sight, or dead.
    let far = fellow(150, 300, 200, 35.0);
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
fn heal_others_switch_off_leaves_the_lines_alone_and_its_range_is_a_setting() {
    use crate::follow::sample::LEADER;
    let c = helper();
    let off = HealSettings {
        heal_others: false,
        ..others(50, 50, 50)
    };
    let mut r = rig_with(&c, off);
    among(&mut r, vec![fellow(150, 60, 40, 5.0)]);
    r.run(5.0, 0.5);
    assert!(r.world.sent.is_empty(), "{:?}", commands(&r));
    // 25 metres off: past the usual 20, within a range of 30.
    let wide = HealSettings {
        others_range: 30,
        ..others(50, 0, 0)
    };
    let mut r = rig_with(&c, wide);
    among(&mut r, vec![fellow(150, 300, 200, 25.0)]);
    r.run(1.0, 0.5);
    assert_eq!(commands(&r), [cast_at(heal_other(&c), LEADER)]);
}

#[test]
fn infuse_others_waits_while_its_own_mana_is_not_over_the_floor() {
    use crate::follow::sample::LEADER;
    let c = helper();
    for (floor, casts) in [(100, false), (99, true)] {
        let s = HealSettings {
            infuse_own_mana_above: floor,
            ..others(0, 0, 30)
        };
        let mut r = rig_with(&c, s);
        among(&mut r, vec![fellow(400, 300, 40, 5.0)]);
        r.run(1.0, 0.5);
        let infused = commands(&r).contains(&cast_at(95, LEADER));
        assert_eq!(infused, casts, "floor {floor}: {:?}", commands(&r));
    }
}

#[test]
fn top_off_to_keeps_helping_a_fellow_after_its_line_until_it_is_reached() {
    use crate::follow::sample::LEADER;
    let c = helper();
    let other = cast_at(heal_other(&c), LEADER);
    let s = HealSettings {
        health_others_to: 90,
        ..others(50, 0, 0)
    };
    let mut r = rig_with(&c, s.clone());
    among(&mut r, vec![fellow(150, 300, 200, 5.0)]);
    r.run(1.0, 0.5);
    assert_eq!(commands(&r), std::slice::from_ref(&other), "the dip");
    r.world.answer_last(Ok(()));
    // Over the line now, under 90%: helped again once the cast has had time to show.
    among(&mut r, vec![fellow(250, 300, 200, 5.0)]);
    r.run(4.0, 0.5);
    assert_eq!(
        &commands(&r)[1..],
        std::slice::from_ref(&other),
        "topped off"
    );
    r.world.answer_last(Ok(()));
    among(&mut r, vec![fellow(370, 300, 200, 5.0)]);
    r.run(8.0, 0.5);
    assert_eq!(commands(&r).len(), 2, "90% reached: {:?}", commands(&r));

    // A cast that brings no gain ends the run.
    let mut r = rig_with(&c, s);
    among(&mut r, vec![fellow(150, 300, 200, 5.0)]);
    r.run(1.0, 0.5);
    r.world.answer_last(Ok(()));
    among(&mut r, vec![fellow(250, 300, 200, 5.0)]);
    r.run(4.0, 0.5);
    r.world.answer_last(Ok(()));
    r.run(8.0, 0.5);
    assert_eq!(commands(&r).len(), 2, "no gain: {:?}", commands(&r));

    // Without it, one heal a dip.
    let mut r = rig_with(&c, others(50, 0, 0));
    among(&mut r, vec![fellow(150, 300, 200, 5.0)]);
    r.run(1.0, 0.5);
    r.world.answer_last(Ok(()));
    among(&mut r, vec![fellow(250, 300, 200, 5.0)]);
    r.run(8.0, 0.5);
    assert_eq!(commands(&r), [other], "no top-off");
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
    assert!(!s.heals_others(), "off until switched on");
    s.set("heal_others", "yes").expect("taken");
    assert!(s.heals_others());
    s.set("heal_others", "no").expect("taken");
    assert!(!s.heals_others(), "the switch");
    s.set("health_others_to", "40").expect("taken");
    assert_eq!(s.others_to(Vital::Health), 0, "not above its line: off");
    s.set("health_others_to", "80").expect("taken");
    assert_eq!(s.others_to(Vital::Health), 80);
    s.set("others_range", "500").expect("taken");
    assert_eq!(s.others_range, 200);
    s.set("infuse_own_mana_above", "65").expect("taken");
    assert_eq!(s.infuse_own_mana_above, 65);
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
            .any(|l| l.contains("Heal Self VI needs more mana. Retrying every 2000 ms")),
        "{:?}",
        r.lines(LineKind::Note)
    );
    // It goes through: the run ends and says so.
    r.world.answer_last(Ok(()));
    r.run(1.0, 0.5);
    assert!(
        r.lines(LineKind::Note).iter().any(|l| l.contains(
            "Heal Self VI succeeded after the server rejected 1 cast for insufficient mana"
        )),
        "{:?}",
        r.lines(LineKind::Note)
    );
}

#[test]
fn without_mana_conversion_a_refusal_for_mana_rests_the_heal_two_seconds() {
    let mut c = converter();
    c.skills.remove(&heal::MANA_CONVERSION);
    let mut r = rig_with(&c, retrying_every(1000));
    r.after(0.5);
    r.world.answer_last(Err("failed (0x0401)"));
    r.run(1.5, 0.5);
    assert_eq!(
        commands(&r).len(),
        1,
        "no roll to wait for: {:?}",
        commands(&r)
    );
    r.run(1.5, 0.5);
    assert_eq!(commands(&r).len(), 2, "{:?}", commands(&r));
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
    r.run(1.5, 0.5);
    assert_eq!(
        commands(&r).len(),
        heal::RECOVERY_REFUSALS as usize,
        "then Heal Self rests a moment"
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
fn a_kit_waiting_under_its_least_chance_is_said_once_not_each_tick() {
    let mut c = healer(300, 100);
    c.skills.remove(&School::Life.skill());
    c.restoratives.retain(|r| r.kind == RestorativeKind::Kit);
    c.health = (60, 400);
    let mut r = rig_with(
        &c,
        HealSettings {
            min_chance: 100,
            ..HealSettings::default()
        },
    );
    // Kit after kit: the next one waits its spacing out.
    for _ in 0..80 {
        let sent = r.world.sent.len();
        r.after(0.1);
        if r.world.sent.len() > sent {
            r.world.answer_last(Ok(()));
        }
    }
    let said = r
        .auto
        .log()
        .lines()
        .filter(|l| l.text.contains("though it is under Kit Min Success"))
        .count();
    assert_eq!(said, 1);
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
    let mut r = fighting(&c, s, Some(10.0));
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
        worn: 0,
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
fn the_fight_is_told_which_weapon_goes_away_for_a_heal() {
    #[derive(Debug, Clone, Default)]
    struct Told(std::rc::Rc<std::cell::Cell<Option<(u32, u32)>>>);
    impl heal::FightDrain for Told {
        fn drains(&self, _now: Duration) -> bool {
            false
        }
        fn put_away(&self, weapon: u32, caster: u32) {
            self.0.set(Some((weapon, caster)));
        }
    }
    let told = Told::default();
    let mut c = sword_in_hand();
    c.health = (100, 400);
    let mut r = Rig::new();
    r.auto.add(Box::new(
        AutoHeal::new(HealSettings::default()).with_drain(Box::new(told.clone())),
    ));
    r.on(BotFeature::Vitals).expect("allowed");
    set(&mut r, &c);
    r.run(3.0, 0.5);
    assert!(commands(&r).contains(&wield(WAND)), "{:?}", commands(&r));
    assert_eq!(told.0.get(), Some((SWORD, WAND)));
}

#[test]
fn weapons_back_after_heals_waits_while_something_is_to_be_fought() {
    let s = HealSettings {
        weapons_back: true,
        ..HealSettings::default()
    };
    let (_, mut r) = wand_after_a_fight(s);
    // A monster comes within Monster Range.
    r.auto.add(Box::new(Combatant));
    r.on(BotFeature::Combat).expect("allowed");
    monster_at(&mut r, Some(10.0));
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
const DISPEL_ALL: u32 = 901;
const DISPEL_CREATURE: u32 = 902;
const IMPERIL: u32 = 950;
const MIRE_FOOT: u32 = 951;
const FIRE_VULN: u32 = 801;
const RUNE: u32 = 0x5000_0050;
const GROMNIE: u32 = 0x5000_0051;

/// A healer at full vitals, wand in hand, who knows one dispel of three, with Fire Vulnerability
/// of level `level` (1 to 7) on it.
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
    let debuff = |id, name: &str, school, power| heal::Debuff {
        id,
        name: name.into(),
        school,
        level: heal::level_by_power(power),
    };
    let mut debuffs: Vec<_> = spells
        .iter()
        .filter(|s| s.name.starts_with("Fire Vulnerability"))
        .map(|s| debuff(s.id, &s.name, School::Creature, s.difficulty))
        .collect();
    debuffs.push(debuff(IMPERIL, "Imperil Other VI", School::Life, 250));
    debuffs.push(debuff(MIRE_FOOT, "Mire Foot", School::Creature, 500));
    let dispel = |id, name: &str, school, difficulty, mana| heal::DispelSpell {
        id,
        name: name.into(),
        school,
        level: heal::level_by_power(difficulty),
        difficulty,
        mana,
    };
    let cat = Catalogue::new(spells, old.components.clone())
        .with_vital_spells(old.vital_spells.values().cloned().collect())
        .with_debuffs(debuffs)
        .with_dispels(vec![
            dispel(DISPEL, "Abolish All Magic Self", School::Life, 250, 30),
            dispel(DISPEL_ALL, "Nullify All Magic Self", School::Life, 300, 60),
            dispel(
                DISPEL_CREATURE,
                "Nullify Creature Magic Self",
                School::Creature,
                300,
                40,
            ),
        ]);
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
fn cast_dispel_self_casts_a_known_dispel_that_reaches_the_debuff() {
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
    // Level VII is past the level V and lower that a dispel of 250 reaches.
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

#[test]
fn dispel_item_stayed_on() {
    let s = HealSettings {
        use_dispel_items: true,
        ..HealSettings::default()
    };
    let mut c = vulnerable(5);
    c.dispel_items = vec![(RUNE, "Rune of Dispel".into())];
    let mut r = rig_with(&c, s);
    r.after(0.5);
    assert_eq!(commands(&r), [used(RUNE)]);
    r.world.answer_last(Ok(()));
    // The rune did not take it off: never used on it again, as RynthAi's.
    r.run(30.0, 0.5);
    assert_eq!(
        commands(&r),
        [used(RUNE)],
        "the rune is not used over and over"
    );
    assert!(said(
        &r,
        "Fire Vulnerability remained active after using Rune of Dispel. Auto-Heal will skip dispel items for this effect for the rest of the session."
    ));
    // Another Vulnerability is still dispelled.
    let other = c.book.catalogue.spells[&(FIRE_VULN + 3)].clone();
    c.effects.push(crate::character::Effect {
        spell: other.id,
        category: other.family.category,
        difficulty: other.difficulty,
        left: Some(Duration::from_secs(50)),
        source: Some(0x8000_0001),
    });
    set(&mut r, &c);
    r.run(2.0, 0.5);
    assert_eq!(commands(&r), [used(RUNE), used(RUNE)]);
}

#[test]
fn dispel_item_that_works_is_used_again() {
    let s = HealSettings {
        use_dispel_items: true,
        ..HealSettings::default()
    };
    let mut c = vulnerable(5);
    c.dispel_items = vec![(RUNE, "Rune of Dispel".into())];
    let mut r = rig_with(&c, s);
    r.after(0.5);
    r.world.answer_last(Ok(()));
    let on = c.effects.clone();
    c.effects.clear();
    set(&mut r, &c);
    r.run(10.0, 0.5);
    // The same Vulnerability cast again later is dispelled again.
    c.effects = on;
    set(&mut r, &c);
    r.run(2.0, 0.5);
    assert_eq!(commands(&r), [used(RUNE), used(RUNE)]);
}

/// [`vulnerable`] by nothing, with `on` on it and every dispel known.
fn debuffed(on: &[u32]) -> Character {
    let mut c = vulnerable(1);
    c.effects.clear();
    for school in [School::Life, School::Creature] {
        let skill = c.skills.entry(school.skill()).or_default();
        (skill.current, skill.trained) = (400, true);
    }
    for id in on {
        c.effects.push(crate::character::Effect {
            spell: *id,
            category: 0,
            difficulty: 250,
            left: Some(Duration::from_secs(50)),
            source: Some(0x8000_0001),
        });
    }
    let mut book = (*c.book).clone();
    for id in [DISPEL_ALL, DISPEL_CREATURE] {
        book.known.insert(id);
        book.formulas.insert(id, vec![6, 20]);
    }
    c.book = Arc::new(book);
    c
}

/// Cast Dispel Self alone.
fn dispelling() -> HealSettings {
    HealSettings {
        cast_dispel_self: true,
        ..HealSettings::default()
    }
}

#[test]
fn cast_dispel_self_picks_the_dispel_that_reaches_the_most_debuffs_for_the_least_mana() {
    let vuln = FIRE_VULN + 3;
    for (on, want) in [
        // All of them reach it: the least mana.
        (vec![vuln], Some(DISPEL)),
        // Past the first one's level, and Imperil is no creature spell.
        (vec![IMPERIL], Some(DISPEL_ALL)),
        (vec![FIRE_VULN + 5], Some(DISPEL_CREATURE)),
        (vec![FIRE_VULN + 5, IMPERIL], Some(DISPEL_ALL)),
        // No dispel helps against these.
        (vec![MIRE_FOOT], None),
        (vec![666], None),
        (vec![FIRE_VULN + 6], None),
    ] {
        let mut r = rig_with(&debuffed(&on), dispelling());
        r.after(0.5);
        let want: Vec<_> = want.into_iter().map(cast).collect();
        assert_eq!(commands(&r), want, "{on:?}");
    }
}

#[test]
fn in_a_fight_dispel_self_goes_only_in_the_magic_stance() {
    for (stance, casts) in [(Stance::Magic, true), (Stance::Melee, false)] {
        let mut c = debuffed(&[IMPERIL]);
        c.stance = stance;
        let mut r = fighting(&c, dispelling(), Some(3.0));
        r.run(3.0, 0.5);
        assert_eq!(!commands(&r).is_empty(), casts, "{stance:?}");
    }
}

#[test]
fn a_debuff_that_stays_on_is_left_after_three_casts_until_it_goes_off() {
    let c = debuffed(&[IMPERIL]);
    let mut r = rig_with(&c, dispelling());
    let mut at = Vec::new();
    for i in 0..160 {
        r.after(0.5);
        if commands(&r).len() > at.len() {
            at.push(i);
            r.world.answer_last(Ok(()));
        }
    }
    assert_eq!(commands(&r), vec![cast(DISPEL_ALL); 3]);
    assert!(
        at.windows(2).all(|w| w[1] - w[0] >= 20),
        "10 s apart: {at:?}"
    );
    let mut off = c.clone();
    off.effects.clear();
    set(&mut r, &off);
    r.run(2.0, 0.5);
    set(&mut r, &c);
    r.run(2.0, 0.5);
    assert_eq!(commands(&r).len(), 4, "it went off and came back");
}

#[test]
fn an_unlisted_dispel_item_is_used_on_any_debuff_after_vtanks_own() {
    let s = HealSettings {
        use_dispel_items: true,
        ..HealSettings::default()
    };
    let mut c = debuffed(&[IMPERIL]);
    c.dispel_items = vec![(GROMNIE - 2, "Cleansing Gem".into())];
    let mut r = rig_with(&c, s.clone());
    r.after(0.5);
    assert_eq!(commands(&r), [used(GROMNIE - 2)]);
    c.dispel_items.push((GROMNIE, "Chocolate Gromnie".into()));
    let mut r = rig_with(&c, s);
    r.after(0.5);
    assert_eq!(commands(&r), [used(GROMNIE)]);
}

// -------------------------------------------------------------------------------------------------
// RynthAi's VitalsTests, ported
// -------------------------------------------------------------------------------------------------

/// Settings with every line at 0 but those `f` sets, no potions and no failsafe.
fn only(f: impl FnOnce(&mut HealSettings)) -> HealSettings {
    let mut s = HealSettings {
        health_below: 0,
        health_idle_below: 0,
        health_emergency_below: 0,
        stamina_to_health_below: 0,
        stamina_below: 0,
        stamina_idle_below: 0,
        mana_below: Some(0),
        mana_idle_below: 0,
        use_potions: false,
        failsafe: false,
        ..HealSettings::default()
    };
    f(&mut s);
    s
}

#[test]
fn stamina_to_health_follows_its_own_health_line_and_stamina_floor() {
    let casts = |hp: u32, st: u32, f: fn(&mut HealSettings)| {
        let mut c = healer(300, 0);
        knows_stamina_to_health(&mut c);
        c.restoratives.clear();
        c.health = (hp * 4, 400);
        c.stamina = (st * 4, 400);
        let s = only(|s| {
            s.stamina_to_health_below = 30;
            s.stamina_to_health_stamina = 20;
            f(s);
        });
        first_step(&c, &s).0 == [cast(151)]
    };
    let keep: fn(&mut HealSettings) = |_| {};
    assert!(casts(30, 50, keep), "at its line of 30");
    assert!(!casts(31, 50, keep), "over it");
    assert!(!casts(30, 20, keep), "stamina must be over its floor");
    assert!(casts(30, 21, keep));
    assert!(
        !casts(10, 80, |s| s.stamina_to_health_below = 0),
        "a line of 0 is off"
    );
    assert!(
        casts(45, 80, |s| s.stamina_to_health_below = 50),
        "its own line, with Emergency Heal At off"
    );
    assert!(
        !casts(45, 80, |s| s.health_emergency_below = 60),
        "Emergency Heal At does not cast it over its own line"
    );
    assert!(!casts(20, 40, |s| s.stamina_to_health_stamina = 50));
    assert!(casts(20, 60, |s| s.stamina_to_health_stamina = 50));
    assert!(casts(20, 5, |s| s.stamina_to_health_stamina = 0));
    let d = HealSettings::default();
    assert!(heal::stamina_to_health_allowed(&d, 30, 21));
    assert!(!heal::stamina_to_health_allowed(&d, 31, 99));
}

#[test]
fn restam_to_keeps_a_started_refill_going_to_its_line() {
    let mut s = HealSettings {
        stamina_below: 30,
        restam_to: 0,
        stamina_idle_below: 95,
        ..HealSettings::default()
    };
    let (mut run, mut casts) = (false, 0);
    let mut line = |fight, st, s: &HealSettings, casts: &mut u32| {
        heal::stamina_line(fight, st, s, &mut run, casts)
    };
    assert_eq!(line(true, 25, &s, &mut casts), 30, "off: Re-stam At");
    assert_eq!(line(true, 40, &s, &mut casts), 30);
    s.restam_to = 70;
    assert_eq!(
        line(true, 40, &s, &mut casts),
        30,
        "no run started over Re-stam At"
    );
    assert_eq!(
        line(true, 25, &s, &mut casts),
        70,
        "under Re-stam At: to 70"
    );
    casts += 1;
    assert_eq!(line(true, 45, &s, &mut casts), 70, "the run goes on");
    casts += 1;
    assert_eq!(line(true, 72, &s, &mut casts), 30, "reached 70: done");
    assert_eq!(line(true, 20, &s, &mut casts), 70, "a new run");
    casts = heal::RESTAM_RUN;
    assert_eq!(
        line(true, 35, &s, &mut casts),
        30,
        "a run that never gains stops"
    );
    assert_eq!(
        line(false, 50, &s, &mut casts),
        95,
        "between fights: Top Off Stamina"
    );
    s.restam_to = 20;
    assert_eq!(
        line(true, 25, &s, &mut casts),
        30,
        "Re-stam To not over Re-stam At is ignored"
    );
}

#[test]
fn a_refill_started_in_a_fight_or_under_restam_at_after_one_finishes_to_restam_to() {
    let s = HealSettings {
        stamina_below: 35,
        restam_to: 90,
        stamina_idle_below: 60,
        ..HealSettings::default()
    };
    let (mut run, mut casts) = (false, 0);
    assert_eq!(heal::stamina_line(true, 30, &s, &mut run, &mut casts), 90);
    casts += 1;
    assert_eq!(
        heal::stamina_line(false, 58, &s, &mut run, &mut casts),
        90,
        "the fight over"
    );
    casts += 1;
    assert_eq!(
        heal::stamina_line(false, 91, &s, &mut run, &mut casts),
        60,
        "done"
    );
    assert!(!run);
    assert_eq!(heal::stamina_line(false, 55, &s, &mut run, &mut casts), 60);
    let (mut run, mut casts) = (false, 0);
    assert_eq!(
        heal::stamina_line(false, 20, &s, &mut run, &mut casts),
        90,
        "under Re-stam At"
    );
    assert!(run);
    casts += 1;
    assert_eq!(heal::stamina_line(false, 65, &s, &mut run, &mut casts), 90);
    casts += 1;
    assert_eq!(heal::stamina_line(false, 92, &s, &mut run, &mut casts), 60);
    assert_eq!(heal::stamina_line(false, 40, &s, &mut run, &mut casts), 60);
    let off = HealSettings { restam_to: 0, ..s };
    let (mut run, mut casts) = (false, 0);
    assert_eq!(
        heal::stamina_line(false, 20, &off, &mut run, &mut casts),
        60
    );
    assert!(!run);
}

#[test]
fn a_restam_to_run_counts_the_casts_sent_and_not_the_waits() {
    let mut c = healer(300, 0);
    c.restoratives.clear();
    c.stamina = (120, 400);
    let s = only(|s| {
        s.stamina_below = 35;
        s.restam_to = 90;
        s.stamina_idle_below = 60;
    });
    let mut r = fighting(&c, s, Some(10.0));
    r.after(0.5);
    assert_eq!(commands(&r), [cast(116)]);
    r.run(4.0, 0.5);
    assert_eq!(commands(&r).len(), 1, "nothing sent while the first is out");
    heals(&mut r, &mut c, Vital::Stamina, 100);
    r.run(2.0, 0.5);
    assert_eq!(
        commands(&r),
        [cast(116), cast(116)],
        "55 percent: the run goes on"
    );
}

#[test]
fn out_of_the_magic_stance_a_listed_stamina_potion_goes_before_revitalize() {
    let mut c = sword_in_hand();
    c.fighting = false;
    c.health = (400, 400);
    c.stamina = (80, 400);
    c.restoratives = crate::sample::healer(300, 0).restoratives;
    c.restoratives.retain(|i| i.id == STAMINA_POTION);
    let s = only(|s| {
        s.stamina_below = 30;
        s.stamina_idle_below = 95;
        s.use_potions = true;
        s.items = vec!["Stamina Potion".into()];
    });
    assert_eq!(first_step(&c, &s).0, [used(STAMINA_POTION)]);
    // With a caster in hand in the magic stance, Revitalize first.
    c.caster = Some(WAND);
    c.weapon = None;
    c.stance = Stance::Magic;
    assert_eq!(first_step(&c, &s).0, [cast(116)]);
}

#[test]
fn no_caster_is_taken_up_for_a_stamina_top_off_between_fights() {
    let s = |potions: bool| {
        only(|s| {
            s.stamina_below = 30;
            s.restam_to = 90;
            s.stamina_idle_below = 60;
            s.use_potions = potions;
        })
    };
    let mut c = sword_in_hand();
    c.fighting = false;
    c.health = (400, 400);
    c.stamina = (200, 400);
    let mut r = rig_with(&c, s(false));
    r.run(2.0, 0.5);
    assert!(commands(&r).is_empty(), "{:?}", commands(&r));
    assert!(
        r.lines(LineKind::Note)
            .iter()
            .chain(notes(&r).iter())
            .any(|l| l.contains("No caster is taken up for it out of a fight")),
        "said why"
    );
    // Under Re-stam At the refill goes, wand and all.
    c.stamina = (100, 400);
    assert_eq!(first_step(&c, &s(false)).0, [wield(WAND)]);
    // A potion still tops it off.
    c.stamina = (200, 400);
    c.restoratives = crate::sample::healer(300, 0).restoratives;
    c.restoratives.retain(|i| i.id == STAMINA_POTION);
    assert_eq!(first_step(&c, &s(true)).0, [used(STAMINA_POTION)]);
    // In the magic stance with a caster in hand no swap is needed.
    c.restoratives.clear();
    c.caster = Some(WAND);
    c.weapon = None;
    c.stance = Stance::Magic;
    assert_eq!(first_step(&c, &s(false)).0, [cast(116)]);
}

#[test]
fn health_falling_with_no_monster_near_is_a_fight_for_five_seconds() {
    let mut c = with_kits();
    let mut r = fighting(&c, HealSettings::default(), None);
    r.run(1.0, 0.5);
    c.health = (320, 400);
    set(&mut r, &c);
    r.run(3.0, 0.5);
    assert!(
        commands(&r).is_empty(),
        "hit to 80 percent: a fight, and over Heal At"
    );
    r.run(4.0, 0.5);
    assert_eq!(
        commands(&r),
        [kit(GIFTED_KIT)],
        "no blow for 5 seconds: Top Off HP"
    );
    let mut c = with_kits();
    let mut r = fighting(&c, HealSettings::default(), None);
    r.run(1.0, 0.5);
    c.health = (200, 400);
    set(&mut r, &c);
    r.after(0.5);
    // Half of it missing: the kit is under Kit Min Success, so Heal Self.
    assert_eq!(commands(&r), [cast(106)], "under Heal At");
}

#[test]
fn a_level_refused_for_its_components_is_passed_over_for_the_next_lower() {
    let mut c = healer(300, 0);
    c.restoratives.clear();
    c.mana = (40, 400);
    let s = only(|s| {
        s.mana_below = Some(50);
        s.mana_idle_below = 50;
    });
    let mut r = rig_with(&c, s);
    r.after(0.5);
    // Life Magic 300 allows level 4.
    assert_eq!(commands(&r), [cast(134)]);
    r.world.answer_last(Err("failed (0x0400)"));
    r.run(3.0, 0.5);
    assert_eq!(commands(&r), [cast(134), cast(133)]);
}

#[test]
fn a_vital_spell_passed_over_for_its_components_is_told() {
    let mut c = healer(300, 0);
    c.restoratives.clear();
    c.mana = (40, 400);
    let s = only(|s| {
        s.mana_below = Some(50);
        s.mana_idle_below = 50;
    });
    let mut book = (*c.book).clone();
    let best = book.catalogue.vital_spells[&134].name.clone();
    book.formulas.insert(134, vec![0x77]);
    c.book = std::sync::Arc::new(book);
    c.components_required = true;
    let mut r = rig_with(&c, s);
    r.after(0.5);
    assert_eq!(commands(&r), [cast(133)]);
    let told: Vec<String> = r.auto.take_passed().into_iter().map(|p| p.spell).collect();
    assert_eq!(told, [best]);
}

#[test]
fn the_health_kit_is_the_first_listed_else_the_best_by_its_name() {
    let mut c = with_kits();
    c.health = HURT;
    // Handy Healing Kit comes first in the pack, and Gifted ranks over it.
    c.restoratives.sort_by_key(|i| i.id != HANDY_KIT);
    c.skills.get_mut(&HEALING).expect("Healing").current = 700;
    let s = no_failsafe();
    assert_eq!(first_step(&c, &s).0, [kit(GIFTED_KIT)]);
    let listed = HealSettings {
        items: vec!["Handy Healing Kit".into()],
        ..s
    };
    assert_eq!(first_step(&c, &listed).0, [kit(HANDY_KIT)]);
}

// The failsafe's recall, as RynthAi's HpFailsafe
// -------------------------------------------------------------------------------------------------

/// A stuck caster that knows Lifestone Recall.
fn recaller() -> Character {
    let mut c = stuck();
    let mut book = (*c.book).clone();
    book.known.insert(heal::LIFESTONE_RECALL);
    c.book = Arc::new(book);
    c
}

/// How many times Lifestone Recall was sent.
fn recalls(r: &Rig) -> usize {
    commands(r)
        .iter()
        .filter(|k| **k == cast(heal::LIFESTONE_RECALL))
        .count()
}

/// `c` through the failsafe's jump with the recall on, the cast freed, the first recall sent.
fn recalling(c: &mut Character) -> Rig {
    let mut r = rig_with(c, failsafe(true));
    r.run(6.0, 0.5);
    assert_eq!(commands(&r), [jump()]);
    r.world.answer_last(Ok(()));
    c.busy = false;
    set(&mut r, c);
    r.after(0.5);
    assert_eq!(recalls(&r), 1, "{:?}", commands(&r));
    r
}

#[test]
fn the_recall_is_cast_again_every_3_seconds_until_portal_space_then_the_run_stops() {
    let mut c = recaller();
    let mut r = recalling(&mut c);
    r.world.answer_last(Ok(()));
    r.run(2.0, 0.5);
    assert_eq!(recalls(&r), 1, "nothing in between: {:?}", commands(&r));
    r.run(1.5, 0.5);
    assert_eq!(recalls(&r), 2, "again after 3 seconds");
    r.world.answer_last(Ok(()));
    r.world.obs.portal_space = true;
    r.after(0.5);
    assert!(
        r.lines(LineKind::Stop)
            .iter()
            .any(|l| l.starts_with("Emergency Lifestone Recall succeeded after")),
        "{:?}",
        r.lines(LineKind::Stop)
    );
}

#[test]
fn a_recall_with_no_portal_space_is_given_up_and_the_heals_go_on() {
    let mut c = recaller();
    let mut r = recalling(&mut c);
    for _ in 0..30 {
        r.after(0.5);
        if !r.world.outstanding.is_empty() {
            r.world.answer_last(Ok(()));
        }
    }
    assert_eq!(recalls(&r), 3, "three casts at most: {:?}", commands(&r));
    assert!(
        r.lines(LineKind::Note).iter().any(|l| l.ends_with(
            "No portal space after 3 failed or fizzled casts of Lifestone Recall. Healing goes on, and the next recall waits at least 30 s."
        )),
        "{:?}",
        r.lines(LineKind::Note)
    );
    assert!(
        commands(&r).contains(&cast(106)),
        "Heal Self again: {:?}",
        commands(&r)
    );
}

#[test]
fn a_death_drops_the_recall() {
    let mut c = recaller();
    let mut r = recalling(&mut c);
    r.world.answer_last(Ok(()));
    c.health = (0, 400);
    set(&mut r, &c);
    r.run(6.0, 0.5);
    assert_eq!(recalls(&r), 1, "{:?}", commands(&r));
    assert!(r
        .lines(LineKind::Note)
        .iter()
        .any(|l| l.ends_with("The character died, so the failsafe's pending recall is dropped.")));
}

#[test]
fn no_recall_without_item_enchantment_or_the_mana_for_it() {
    let mut c = recaller();
    c.skills.remove(&School::Item.skill());
    let mut r = rig_with(&c, failsafe(true));
    r.run(6.0, 0.5);
    assert_eq!(commands(&r), [jump()]);
    assert!(r
        .lines(LineKind::Note)
        .iter()
        .any(|l| l.ends_with("Lifestone Recall can't be cast: it requires Item Enchantment.")));
    let mut c = recaller();
    let mut cat = (*c.book.catalogue).clone();
    let mut sp = cat.spells.values().next().expect("a spell").clone();
    sp.id = heal::LIFESTONE_RECALL;
    sp.mana = 500;
    cat.spells.insert(sp.id, sp);
    let mut book = (*c.book).clone();
    book.catalogue = Arc::new(cat);
    c.book = Arc::new(book);
    let mut r = rig_with(&c, failsafe(true));
    r.run(6.0, 0.5);
    assert!(
        r.lines(LineKind::Note)
            .iter()
            .any(|l| l
                .ends_with("Lifestone Recall can't be cast: mana 400 is under its cost of 500.")),
        "{:?}",
        r.lines(LineKind::Note)
    );
}

// Passes the player asks for: RynthAi's /ra recharge and one-touch heals
// -------------------------------------------------------------------------------------------------

/// Auto-Heal with `s` over `c`, switched off.
fn heal_off(c: &Character, s: HealSettings) -> Rig {
    let mut r = Rig::new();
    r.auto.add(Box::new(AutoHeal::new(s)));
    set(&mut r, c);
    r
}

fn said(r: &Rig, line: &str) -> bool {
    r.lines(LineKind::Note).iter().any(|l| l.ends_with(line))
}

#[test]
fn recharge_now_tops_off_once_with_the_run_paused() {
    let mut c = with_kits();
    c.health = (320, 400);
    let mut r = fighting(&c, no_failsafe(), Some(10.0));
    r.run(2.0, 0.5);
    assert!(commands(&r).is_empty(), "over the fight line");
    r.auto.pause(&mut r.world);
    ask_heal(&mut r, "recharge_now", "");
    r.after(0.5);
    assert_eq!(commands(&r), [kit(GIFTED_KIT)]);
    assert!(
        said(
            &r,
            "The recharge is using a healing kit (health 80%, stamina 100%, mana 100%)."
        ),
        "{:?}",
        r.lines(LineKind::Note)
    );
    r.world.answer_last(Ok(()));
    r.run(5.0, 0.5);
    assert_eq!(commands(&r).len(), 1, "one pass: {:?}", commands(&r));
}

#[test]
fn recharge_now_says_when_nothing_is_under_its_top_off_line() {
    let c = with_kits();
    let mut r = heal_off(&c, no_failsafe());
    ask_heal(&mut r, "recharge_now", "");
    r.after(0.5);
    assert!(commands(&r).is_empty());
    assert!(
        said(
            &r,
            "The recharge found nothing to do (health 100%, stamina 100%, mana 100%, all at or over Top Off 95/95/95%)."
        ),
        "{:?}",
        r.lines(LineKind::Note)
    );
}

#[test]
fn a_one_touch_heal_goes_with_auto_heal_off_and_a_second_press_is_no_second_heal() {
    let mut c = with_kits();
    c.health = (300, 400);
    let mut r = heal_off(&c, no_failsafe());
    ask_heal(&mut r, "one_touch", "health");
    ask_heal(&mut r, "one_touch", "health");
    r.after(0.5);
    assert_eq!(commands(&r), [kit(GIFTED_KIT)]);
    assert!(said(
        &r,
        "The one-touch heal is using a healing kit (health 75%, stamina 100%, mana 100%)."
    ));
    r.world.answer_last(Ok(()));
    r.run(5.0, 0.5);
    assert_eq!(commands(&r).len(), 1, "{:?}", commands(&r));
    // Full: it says so and does nothing.
    ask_heal(&mut r, "one_touch", "stamina");
    r.after(0.5);
    assert!(said(
        &r,
        "Stamina is full (health 75%, stamina 100%, mana 100%)."
    ));
    assert!(r
        .auto
        .set_option(BotFeature::Vitals, "one_touch", "all")
        .is_err());
}

#[test]
fn a_one_touch_mana_takes_stamina_first_at_its_floor() {
    let mut c = only_stamina_to_mana();
    c.mana = (100, 400);
    c.stamina = (40, 400);
    let mut r = heal_off(&c, no_failsafe());
    ask_heal(&mut r, "one_touch", "mana");
    r.after(0.5);
    assert_eq!(commands(&r), [cast(116)]);
    assert!(
        said(
            &r,
            "The one-touch mana refill is casting Revitalize Self VI to refill stamina first for Stamina to Mana (health 100%, stamina 10%, mana 25%)."
        ),
        "{:?}",
        r.lines(LineKind::Note)
    );
}

#[test]
fn a_one_touch_heal_gives_up_after_8_seconds_of_a_busy_character() {
    let mut c = with_kits();
    c.health = (300, 400);
    c.busy = true;
    let mut r = heal_off(&c, no_failsafe());
    ask_heal(&mut r, "one_touch", "health");
    r.run(7.0, 0.5);
    assert!(commands(&r).is_empty());
    r.run(2.0, 0.5);
    assert!(said(
        &r,
        "The one-touch heal was not done because the character stayed busy (server answering the last action)."
    ));
    c.busy = false;
    set(&mut r, &c);
    r.run(2.0, 0.5);
    assert!(commands(&r).is_empty(), "given up: {:?}", commands(&r));
}

/// A war mage whose health is falling fast but still over Heal At uses a kit before the next
/// cast when, at that rate, health would be under the line within a cast: a cast once begun runs
/// on the server and a kit asked for meanwhile waits behind it. With no monster near, no cast is
/// coming, and the kit waits for the line.
#[test]
fn health_falling_under_the_line_within_a_cast_heals_before_the_cast() {
    let falling = |metres: Option<f32>| {
        let mut c = with_kits();
        c.stance = Stance::Magic;
        c.caster = Some(WAND);
        c.weapon = None;
        let mut r = fighting(&c, HealSettings::default(), metres);
        r.run(1.0, 0.5);
        // 400, 340, 300 a second apart: 25 percent in two seconds, 75 percent now.
        c.health = (340, 400);
        set(&mut r, &c);
        r.after(1.0);
        c.health = (300, 400);
        set(&mut r, &c);
        r.after(0.5);
        commands(&r)
    };
    assert_eq!(
        falling(Some(5.0)),
        [kit(GIFTED_KIT)],
        "75 percent and falling to about 38 within a cast"
    );
    assert!(falling(None).is_empty(), "no monster near: no cast coming");
}

/// A swordsman out of stamina with nothing to restore it, and a monster in range.
fn worn_out() -> Character {
    let mut c = with_kits();
    c.skills.remove(&School::Life.skill());
    c.restoratives.retain(|i| i.id == GIFTED_KIT);
    c.stance = Stance::Melee;
    c.health = (250, 400);
    c.stamina = (0, 400);
    c
}

/// Whether Auto-Heal keeps the turn for `c`, a monster in range striking or not.
fn keeps_the_turn(h: &mut AutoHeal, c: &Character, striking: bool) -> bool {
    use crate::activity::Activity;
    let mut o = crate::Observation {
        character: Some(Arc::new(c.clone())),
        ..crate::Observation::default()
    };
    in_range(&mut o);
    o.threat.striking = striking;
    let view = crate::activity::View {
        now: Duration::from_secs(100 + u64::from(c.stamina.0) * 2 + u64::from(striking)),
        world: &o,
    };
    <AutoHeal as Activity<String>>::observe(h, &view);
    <AutoHeal as Activity<String>>::want(h, &view).is_some()
}

#[test]
fn no_kit_goes_with_no_stamina_left() {
    let mut c = worn_out();
    c.health = (100, 400);
    let mut r = fighting(&c, HealSettings::default(), Some(5.0));
    r.run(5.0, 0.5);
    assert!(commands(&r).is_empty(), "{:?}", commands(&r));
    c.stamina.0 = 5;
    set(&mut r, &c);
    r.run(2.0, 0.5);
    assert_eq!(commands(&r), [kit(GIFTED_KIT)]);
}

#[test]
fn a_fighter_out_of_stamina_rests_to_re_stam_at_while_nothing_strikes_it() {
    let mut h = AutoHeal::new(HealSettings::default());
    let mut c = worn_out();
    assert!(keeps_the_turn(&mut h, &c, false), "it rests");
    assert!(!keeps_the_turn(&mut h, &c, true), "struck, it fights on");
    c.stamina.0 = 60;
    assert!(keeps_the_turn(&mut h, &c, false), "still under 30 percent");
    c.stamina.0 = 120;
    assert!(!keeps_the_turn(&mut h, &c, false), "rested");
    c.stamina.0 = 60;
    assert!(!keeps_the_turn(&mut h, &c, false), "not worn out again yet");
    // With Re-stam At at 0 it never rests.
    let mut h = AutoHeal::new(HealSettings {
        stamina_below: 0,
        ..HealSettings::default()
    });
    c.stamina.0 = 0;
    assert!(!keeps_the_turn(&mut h, &c, false));
}

#[test]
fn stamina_is_topped_off_between_fights_by_default() {
    let mut c = with_kits();
    c.stamina = (370, 400);
    let (sent, _) = first_step(&c, &HealSettings::default());
    assert_eq!(sent, [kit(STAMINA_KIT)]);
}

/// Auto-Heal with a script on the heals, `c` in a fight with one monster.
fn scripted(c: &Character) -> (Rig, crate::script_spells::ScriptSpells) {
    use crate::script_spells::{Kind, ScriptSpells};
    let scripts = ScriptSpells::default();
    assert_eq!(scripts.take("medic", &[Kind::Heal]), [Kind::Heal]);
    let mut r = Rig::new();
    let auto = AutoHeal::new(no_failsafe()).with_scripts(scripts.clone());
    r.auto.add(Box::new(auto));
    set(&mut r, c);
    r.on(BotFeature::Vitals).expect("allowed");
    (r, scripts)
}

#[test]
fn a_script_chooses_the_heal_before_a_kit_and_with_no_answer_the_kit_goes() {
    use crate::script_spells::Pick;
    let mut c = with_kits();
    c.health = HURT;
    c.stance = Stance::Magic;
    let spell = *c.book.known.iter().next().expect("a spell known");
    let (mut r, scripts) = scripted(&c);
    r.run(0.2, 0.1);
    let (owner, asked) = scripts.asked().remove(0);
    assert_eq!((owner.as_str(), asked.kind.key()), ("medic", "heal"));
    assert_eq!((asked.health, asked.target), (Some(57), 0));
    assert!(asked.heal_line > 57, "{}", asked.heal_line);
    assert!(commands(&r).is_empty(), "waiting: {:?}", commands(&r));
    let pick = Pick {
        spell,
        ..Pick::default()
    };
    assert!(scripts.answer("medic", asked.kind, asked.seq, pick, asked.deadline));
    r.run(0.3, 0.1);
    assert_eq!(commands(&r), [cast(spell)]);
    // Nobody answers this one, and the kit goes after the wait.
    let (mut r, _scripts) = scripted(&c);
    r.run(0.5, 0.1);
    assert!(commands(&r).is_empty(), "{:?}", commands(&r));
    r.run(1.0, 0.1);
    assert_eq!(commands(&r).len(), 1);
    assert_ne!(commands(&r)[0], cast(spell));
}
