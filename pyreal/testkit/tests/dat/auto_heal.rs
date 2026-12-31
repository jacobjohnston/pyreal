//! Auto-Heal's spells per era, read from each era's dats: the heals of each vital and their
//! levels, the spells that move points between vitals, the best heal a character casts for its
//! Life Magic, and that no harmful spell is taken for a heal.
//!
//! Fixtures: `PYREAL_TEST_LAUNCH_DAT_DIR` (October 1999), `PYREAL_TEST_PRETOD_DAT_DIR` (February
//! 2005) and `PYREAL_TEST_DAT_DIR` (End of Retail).

use std::collections::BTreeSet;
use std::sync::Arc;

use pyreal_automation::character::School;
use pyreal_automation::heal::{plans, Method};
use pyreal_automation::{Catalogue, Character, HealSettings, Vital, VitalEffect, VitalSpell};

use crate::automation::{catalogue, knowing_all, Era};

const ERAS: [Era; 3] = [Era::Launch, Era::Classic, Era::Retail];

/// The era's spells restoring `v` (moving ones aside), easiest first, by name.
fn restoring(cat: &Catalogue, v: Vital) -> Vec<String> {
    let mut s: Vec<&VitalSpell> = cat
        .vital_spells
        .values()
        .filter(|sp| matches!(sp.effect, VitalEffect::Restore { vital, .. } if vital == v))
        .collect();
    s.sort_by_key(|sp| (sp.difficulty, sp.id));
    s.iter().map(|sp| sp.name.clone()).collect()
}

/// A character knowing every spell of the era, heals too, with Life Magic at `life`, a wand
/// held and no components asked for; its health, stamina and mana at a tenth.
fn healer(era: Era, life: u32) -> Character {
    let mut c = knowing_all(catalogue(era), life, &[]);
    let mut book = (*c.book).clone();
    book.known
        .extend(book.catalogue.vital_spells.keys().copied());
    c.book = Arc::new(book);
    c.caster = Some(1);
    c.health = (40, 400);
    c.stamina = (40, 400);
    c.mana = (400, 400);
    c
}

/// The first spell Auto-Heal casts for `v`.
fn best(era: Era, v: Vital, life: u32) -> String {
    let c = healer(era, life);
    let p = plans(&c, &HealSettings::default(), &BTreeSet::new())
        .into_iter()
        .find(|p| p.vital == v)
        .expect("a plan");
    p.usable
        .iter()
        .find(|ch| ch.method == Method::Spells)
        .map_or_else(String::new, |ch| ch.what.clone())
}

#[test]
fn heal_self_has_six_levels_in_1999_a_seventh_in_2005_and_an_incantation_at_the_end_of_retail() {
    let six = [
        "Heal Self I",
        "Heal Self II",
        "Heal Self III",
        "Heal Self IV",
        "Heal Self V",
        "Heal Self VI",
    ];
    assert_eq!(restoring(&catalogue(Era::Launch), Vital::Health), six);
    let classic = restoring(&catalogue(Era::Classic), Vital::Health);
    assert_eq!(classic[..6], six);
    assert_eq!(classic[6..], ["Adja's Intervention"]);
    let retail = restoring(&catalogue(Era::Retail), Vital::Health);
    assert_eq!(retail[..6], six);
    assert_eq!(
        retail[6..],
        [
            "Adja's Intervention",
            "Breath of Renewal",
            "Incantation of Heal Self"
        ]
    );
}

#[test]
fn stamina_and_mana_have_their_own_heals_in_each_era() {
    for era in ERAS {
        let cat = catalogue(era);
        let stamina = restoring(&cat, Vital::Stamina);
        let mana = restoring(&cat, Vital::Mana);
        assert_eq!(stamina[5], "Revitalize Self VI", "{era:?}");
        assert_eq!(mana[5], "Mana Boost Self VI", "{era:?}");
    }
    // In 1999 Revitalize Self and Mana Boost Self share a spell table category: each is still
    // its own vital's.
    let launch = catalogue(Era::Launch);
    let cat = |name: &str| {
        launch
            .vital_spells
            .values()
            .find(|s| s.name == name)
            .map(|s| s.id)
    };
    assert!(cat("Revitalize Self I").is_some() && cat("Mana Boost Self I").is_some());
    assert_eq!(
        restoring(&catalogue(Era::Classic), Vital::Stamina)[6],
        "Robustification"
    );
}

#[test]
fn the_spells_that_move_points_between_vitals_give_more_in_later_eras() {
    let of = |era: Era, name: &str| {
        catalogue(era)
            .vital_spells
            .values()
            .find(|s| s.name == name)
            .map(|s| s.effect)
            .unwrap_or_else(|| panic!("{name} in {era:?}"))
    };
    assert_eq!(
        of(Era::Launch, "Stamina to Mana Self I"),
        VitalEffect::Move {
            from: Vital::Stamina,
            to: Vital::Mana,
            percent: 75,
            most: None
        }
    );
    assert_eq!(
        of(Era::Retail, "Stamina to Mana Self I"),
        VitalEffect::Move {
            from: Vital::Stamina,
            to: Vital::Mana,
            percent: 90,
            most: Some(50)
        }
    );
    assert_eq!(
        of(Era::Retail, "Incantation of Mana to Health Self"),
        VitalEffect::Move {
            from: Vital::Mana,
            to: Vital::Health,
            percent: 200,
            most: None
        }
    );
    // Six pairs of vitals, six levels each, in every era.
    for era in ERAS {
        let moves = catalogue(era)
            .vital_spells
            .values()
            .filter(|s| {
                matches!(s.effect, VitalEffect::Move { .. })
                    && s.level <= 6
                    && s.name.ends_with(" I")
            })
            .count();
        assert_eq!(moves, 6, "{era:?}");
    }
}

#[test]
fn the_best_heal_follows_life_magic_in_each_era() {
    // RynthAi's spell levels: III asks for 135, VI 285, VII 335, the Incantation 435.
    for (era, life, want) in [
        (Era::Launch, 150, "Heal Self III"),
        (Era::Launch, 290, "Heal Self VI"),
        (Era::Launch, 450, "Heal Self VI"),
        (Era::Classic, 290, "Heal Self VI"),
        (Era::Classic, 334, "Heal Self VI"),
        (Era::Classic, 335, "Adja's Intervention"),
        (Era::Retail, 334, "Heal Self VI"),
        (Era::Retail, 435, "Incantation of Heal Self"),
    ] {
        assert_eq!(best(era, Vital::Health, life), want, "{era:?} at {life}");
    }
    assert_eq!(best(Era::Launch, Vital::Stamina, 290), "Revitalize Self VI");
    // Mana comes from Stamina to Mana, as RynthAi's vitals step casts it; Mana Boost isn't cast.
    assert_eq!(
        best(Era::Retail, Vital::Mana, 435),
        "Incantation of Stamina to Mana Self"
    );
}

#[test]
fn no_harmful_spell_is_taken_for_a_heal() {
    for era in ERAS {
        let cat = catalogue(era);
        assert!(!cat.vital_spells.is_empty(), "{era:?}");
        for s in cat.vital_spells.values() {
            for bad in ["Harm", "Enfeeble", "Drain Self", "Wedding", "Young Love"] {
                assert!(!s.name.contains(bad), "{era:?}: {}", s.name);
            }
        }
        // And the heals are not taken for buffs.
        assert!(cat.family_named("Heal Self").is_empty(), "{era:?}");
    }
}

#[test]
fn each_era_names_every_component_its_heals_take() {
    for era in ERAS {
        let s = crate::automation::store(era);
        let table: pyreal_assets::tables::SpellTable = crate::automation::read(&s, 0x0E00_000E);
        let cat = catalogue(era);
        for id in cat.vital_spells.keys() {
            for comp in &table.spells[id].comps {
                assert!(
                    cat.components.contains_key(comp),
                    "{era:?}: component {comp} of {}",
                    table.spells[id].name
                );
            }
        }
    }
}

/// What Auto-Heal costs on the end of retail's tables: the catalogue with its heals, one look at
/// every vital's list for a character knowing every spell with a full pack, and the engine's
/// slowest tick over ten minutes of frames with Auto-Buff and Auto-Heal on and health falling
/// every few seconds. Run in release, under the quiet machine lock.
#[test]
#[ignore = "a timing: run in release under the quiet machine lock"]
fn auto_heal_timings_on_the_end_of_retail_tables() {
    use std::time::{Duration, Instant};
    let s = crate::automation::store(Era::Retail);
    let table: pyreal_assets::tables::SpellTable = crate::automation::read(&s, 0x0E00_000E);
    let comps: pyreal_assets::tables::SpellComponentTable =
        crate::automation::read(&s, 0x0E00_000F);
    let t = Instant::now();
    let cat = pyreal_plugin_host::automation::catalogue(&table, &|scid| {
        comps.components.get(&scid).map(|c| c.name.clone())
    });
    let built = t.elapsed();
    let t = Instant::now();
    let heals = table
        .spells
        .iter()
        .filter_map(|(id, b)| pyreal_plugin_host::automation::vital_spell_of(*id, b))
        .count();
    let heals_read = t.elapsed();
    let mut c = knowing_all(cat, 450, &["Healing"]);
    let mut book = (*c.book).clone();
    book.known
        .extend(book.catalogue.vital_spells.keys().copied());
    book.formulas = table
        .spells
        .iter()
        .filter(|(id, _)| book.known.contains(id))
        .map(|(id, b)| (*id, b.comps.clone()))
        .collect();
    for comp in book.formulas.values().flatten() {
        c.components.insert(*comp, 500);
    }
    c.book = Arc::new(book);
    c.components_required = true;
    c.caster = Some(1);
    c.id = 0x5000_0100;
    c.stance = pyreal_automation::Stance::Magic;
    c.health = (300, 600);
    c.stamina = (300, 600);
    c.mana = (300, 600);
    c.items_ready = true;
    // A full pack: 30 kits, potions and foods.
    c.restoratives = (0..30u32)
        .map(|i| {
            let kind = match i % 3 {
                0 => pyreal_automation::RestorativeKind::Kit,
                1 => pyreal_automation::RestorativeKind::Potion,
                _ => pyreal_automation::RestorativeKind::Food,
            };
            pyreal_automation::sample::restorative(
                0x5100_0000 + i,
                &format!("Item {i}"),
                kind,
                Vital::ALL[(i as usize / 3) % 3],
                20 + i,
                5,
            )
        })
        .collect();
    let n = 200;
    let t = Instant::now();
    for _ in 0..n {
        std::hint::black_box(plans(&c, &HealSettings::default(), &BTreeSet::new()));
    }
    let look = t.elapsed() / n;
    let mut sample = pyreal_automation::sample::Sample::healing(450, 400);
    sample.character = c;
    let _ = sample.engine.set_feature(
        &mut sample.world,
        pyreal_plugin_api::BotFeature::SelfBuff,
        true,
    );
    let mut worst = Duration::ZERO;
    let mut total = Duration::ZERO;
    let frames = 36_000u32;
    for i in 0..frames {
        if i % 30 == 0 {
            sample.serve();
        }
        // A blow every five seconds.
        if i % 300 == 0 {
            sample.character.health.0 = sample.character.health.0.saturating_sub(250).max(50);
        }
        let t = Instant::now();
        sample.after(1.0 / 60.0);
        let d = t.elapsed();
        worst = worst.max(d);
        total += d;
    }
    let sent = sample.world.sent.len();
    eprintln!(
        "AUTO-HEAL TIMINGS: catalogue with {heals} heals built in {built:?} (the heals read in \
         {heals_read:?}); one look at every vital's list {look:?}; {frames} ticks with Auto-Buff \
         and Auto-Heal: mean {:?}, slowest {worst:?}; {sent} actions sent",
        total / frames
    );
    assert!(
        worst < Duration::from_millis(2),
        "the slowest tick took {worst:?}"
    );
}

/// Cast Dispel Self's spells are the ones that take only harmful spells off, never the two others
/// of each name, and its debuffs harm for a time: never a buff or Vitae.
#[test]
fn the_self_dispels_take_only_harmful_spells_off_and_the_debuffs_are_harmful() {
    // 1999 has no dispel.
    assert!(catalogue(Era::Launch).dispels.is_empty());
    // Nullify All Magic Self: all, helpful and harmful.
    for era in [Era::Classic, Era::Retail] {
        let cat = catalogue(era);
        assert!(!cat.dispels.contains_key(&1880) && !cat.dispels.contains_key(&1881));
        let nullify = &cat.dispels[&1882];
        assert_eq!(nullify.name, "Nullify All Magic Self", "{era:?}");
        assert!(cat.dispels.values().all(|d| d.school != School::Item));
        // Vulnerability Other I, and Blade Vulnerability Other VI and VII, past its reach.
        let reached: Vec<bool> = [15, 1132, 2164]
            .iter()
            .filter_map(|id| cat.debuffs.get(id))
            .map(|d| nullify.reaches(d))
            .collect();
        assert_eq!(reached, [true, true, false], "{era:?}");
        // Strength Self I and Vitae.
        assert!(!cat.debuffs.contains_key(&2) && !cat.debuffs.contains_key(&666));
    }
    // Corruption I, which lasts though its row gives no time, and the Incantation for level VIII.
    let cat = catalogue(Era::Retail);
    assert!(cat.debuffs.contains_key(&5395));
    assert!(cat.dispels[&4331].reaches(&cat.debuffs[&4475]));
}
