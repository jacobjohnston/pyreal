//! The burn model every bot counts components with, over each era's dats: the odds a cast burns
//! each component against figures worked by hand from the tables, Auto-Buff's rounds on the
//! Standard profile against the old count of every component of every cast, and Auto-Heal's casts
//! left with and without a focus.
//!
//! Fixtures: `PYREAL_TEST_LAUNCH_DAT_DIR` (October 1999), `PYREAL_TEST_PRETOD_DAT_DIR` (February
//! 2005) and `PYREAL_TEST_DAT_DIR` (End of Retail).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use pyreal_assets::tables::{SpellComponentTable, SpellTable};
use pyreal_automation::buff::{self, Standing};
use pyreal_automation::heal::{plans, Method};
use pyreal_automation::{components, BuffSettings, Catalogue, Character, HealSettings, Vital};

use crate::automation::{knowing_all, read, store, Era};

const ERAS: [Era; 3] = [Era::Launch, Era::Classic, Era::Retail];

/// The era's catalogue with each component's destruction modifier, as the client builds it.
fn burning(era: Era) -> (Catalogue, SpellTable, SpellComponentTable) {
    let s = store(era);
    let table: SpellTable = read(&s, 0x0E00_000E);
    let comps: SpellComponentTable = read(&s, 0x0E00_000F);
    let cat = pyreal_plugin_host::automation::catalogue_with_burn(
        &table,
        &|scid| comps.components.get(&scid).map(|c| c.name.clone()),
        &|scid| {
            comps
                .components
                .get(&scid)
                .map(|c| pyreal_rules::magic::ten_thousandths(c.cdm))
        },
    );
    (cat, table, comps)
}

fn comp(comps: &SpellComponentTable, name: &str) -> u32 {
    comps
        .components
        .iter()
        .find(|(_, c)| c.name == name)
        .map(|(id, _)| *id)
        .unwrap_or_else(|| panic!("{name}"))
}

fn spell(table: &SpellTable, name: &str) -> u32 {
    table
        .spells
        .iter()
        .find(|(_, b)| b.name == name)
        .map(|(id, _)| *id)
        .unwrap_or_else(|| panic!("{name}"))
}

/// `c` knowing the era's heals too, casting every spell by the dat's own formula or, with a
/// `focus`, its scarabs and Prismatic Tapers, with components required.
fn casting(mut c: Character, table: &SpellTable, focus: bool) -> Character {
    let mut book = (*c.book).clone();
    book.known
        .extend(book.catalogue.vital_spells.keys().copied());
    for id in book.known.clone() {
        let Some(b) = table.spells.get(&id) else {
            continue;
        };
        let f: Vec<u32> = if focus {
            let mut raw = [0u32; 8];
            for (slot, comp) in raw.iter_mut().zip(&b.comps) {
                *slot = *comp;
            }
            pyreal_rules::magic::scarab_only_formula(&raw)
                .iter()
                .copied()
                .filter(|x| *x != 0)
                .collect()
        } else {
            b.comps.clone()
        };
        book.formulas.insert(id, f);
    }
    c.book = Arc::new(book);
    c.components_required = true;
    c.caster = Some(1);
    c
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn each_eras_burn_odds_for_scarabs_tapers_herbs_powders_and_potions_match_the_hand_worked_figures()
{
    for era in ERAS {
        let (cat, table, comps) = burning(era);
        // The figures come from the component table through the client's one conversion.
        for (id, c) in &comps.components {
            assert_eq!(
                cat.burn.get(id).copied(),
                cat.components
                    .contains_key(id)
                    .then(|| pyreal_rules::magic::ten_thousandths(c.cdm)),
                "{era:?}: {}",
                c.name
            );
        }
        let c = casting(knowing_all(cat, 300, &[]), &table, false);
        let cat = &c.book.catalogue;
        // Strength Self VI: power 250, loss 0.30; at 300 skill each burn is 250/300 of it.
        let vi = &cat.spells[&spell(&table, "Strength Self VI")];
        assert_eq!((vi.difficulty, vi.component_loss), (250, 3000), "{era:?}");
        let odds = |name: &str| components::burn_chance(&c, vi, comp(&comps, name));
        // A scarab and a talisman burn a tenth as often as the herb, powder, potion and taper.
        for (name, want) in [
            ("Pyreal Scarab", 0.3 * 0.1 * 250.0 / 300.0),
            ("Rowan Talisman", 0.3 * 0.1 * 250.0 / 300.0),
            ("Hyssop", 0.3 * 250.0 / 300.0),
            ("Powdered Moonstone", 0.3 * 250.0 / 300.0),
            ("Realgar", 0.3 * 250.0 / 300.0),
            ("Pink Taper", 0.3 * 250.0 / 300.0),
        ] {
            assert!(close(odds(name), want), "{era:?}: {name} {}", odds(name));
        }
        // Heal Self VI, through Life Magic: Powdered Amber whole, Willow Talisman a tenth.
        let heal = &cat.vital_spells[&spell(&table, "Heal Self VI")];
        assert_eq!(heal.component_loss, 3000, "{era:?}");
        assert!(close(
            components::burn_chance(&c, heal, comp(&comps, "Powdered Amber")),
            0.25
        ));
        assert!(close(
            components::burn_chance(&c, heal, comp(&comps, "Willow Talisman")),
            0.025
        ));
        // Heal Self I: power 1 and loss 0.01, so at 300 a Lead Scarab burns once in 300,000 casts.
        let heal_i = &cat.vital_spells[&spell(&table, "Heal Self I")];
        assert!(close(
            components::burn_chance(&c, heal_i, comp(&comps, "Lead Scarab")),
            0.01 * 0.1 / 300.0
        ));
        let names: BTreeSet<&str> = comps.components.values().map(|x| x.name.as_str()).collect();
        if era == Era::Launch {
            // The first world had no Platinum Scarab and no focus, and only the two figures.
            assert!(!names.contains("Platinum Scarab") && !names.contains("Prismatic Taper"));
            let values: BTreeSet<u32> = cat.burn.values().copied().collect();
            assert_eq!(values, BTreeSet::from([1000, 10_000]));
            continue;
        }
        // Might of the Lugians, level VII: power 300, loss 0.15; at 300 skill a Platinum Scarab
        // burns 0.15 x 0.03 = 0.0045 of the time and each Prismatic Taper 0.15.
        let vii = &cat.spells[&spell(&table, "Might of the Lugians")];
        assert_eq!((vii.difficulty, vii.component_loss), (300, 1500), "{era:?}");
        assert!(close(
            components::burn_chance(&c, vii, comp(&comps, "Platinum Scarab")),
            0.0045
        ));
        assert!(close(
            components::burn_chance(&c, vii, comp(&comps, "Prismatic Taper")),
            0.15
        ));
        for (name, burn) in [
            ("Platinum Scarab", 300),
            ("Diamond Scarab", 100),
            ("Prismatic Taper", 10_000),
            ("Lead Scarab", 1000),
        ] {
            assert_eq!(
                cat.burn.get(&comp(&comps, name)),
                Some(&burn),
                "{era:?} {name}"
            );
        }
        // Peas never burn: their figure rounds to nothing.
        assert_eq!(cat.burn.get(&comp(&comps, "Lead Scarab Pea")), None);
        if era == Era::Retail {
            // The Incantation of Strength Self, level VIII: power 400, loss 0.15, at 500 skill
            // four fifths of it; the Mana Scarab burns like a Platinum Scarab.
            let mut high = c.clone();
            for s in high.skills.values_mut() {
                s.current = 500;
            }
            let viii = &cat.spells[&spell(&table, "Incantation of Strength Self")];
            assert_eq!((viii.difficulty, viii.component_loss), (400, 1500));
            assert!(close(
                components::burn_chance(&high, viii, comp(&comps, "Mana Scarab")),
                0.15 * 0.03 * 0.8
            ));
            assert!(close(
                components::burn_chance(&high, viii, comp(&comps, "Prismatic Taper")),
                0.15 * 0.8
            ));
        }
    }
}

/// The spells a plan casts now or later.
fn cast(entries: &[buff::Entry]) -> Vec<u32> {
    fn of(s: &Standing) -> Option<u32> {
        match s {
            Standing::Due { spell, .. } | Standing::Fine { spell, .. } => Some(*spell),
            Standing::Unread { otherwise, .. } => of(otherwise),
            _ => None,
        }
    }
    entries.iter().filter_map(|e| of(&e.standing)).collect()
}

/// What the old count said: every component of every cast used up, in whole rounds.
fn whole_formulas(c: &Character, spells: &[u32]) -> u32 {
    let mut need: BTreeMap<u32, u32> = BTreeMap::new();
    for id in spells {
        for comp in &c.book.formulas[id] {
            *need.entry(*comp).or_insert(0) += 1;
        }
    }
    need.iter()
        .map(|(comp, n)| c.components.get(comp).copied().unwrap_or(0) / n)
        .min()
        .unwrap_or(0)
}

#[test]
fn auto_buffs_rounds_on_the_standard_profile_last_far_longer_than_whole_formulas_said() {
    for era in ERAS {
        let (cat, table, comps) = burning(era);
        let focus = era != Era::Launch;
        let mut c = casting(
            knowing_all(cat, 400, &["Melee Defense", "Run"]),
            &table,
            focus,
        );
        // 100 of every component, and 400 Prismatic Tapers.
        let all: BTreeSet<u32> = c.book.formulas.values().flatten().copied().collect();
        for comp in all {
            c.components.insert(comp, 100);
        }
        let taper = focus.then(|| comp(&comps, "Prismatic Taper"));
        if let Some(t) = taper {
            c.components.insert(t, 400);
        }
        let e = buff::plan(
            &c,
            &BuffSettings::default(),
            Duration::ZERO,
            false,
            &BTreeMap::new(),
        );
        let spells = cast(&e);
        assert!(spells.len() >= 8, "{era:?}: {}", spells.len());
        let old = whole_formulas(&c, &spells);
        let new = buff::rounds_left(&c, &e).expect("a count");
        let casts: Vec<_> = spells
            .iter()
            .map(|id| components::cast_of(&c, &c.book.catalogue.spells[id]))
            .collect();
        let burn = components::per_round(&casts);
        let (first, _) = components::least(&c.components, &burn).expect("they burn");
        let first = c.book.catalogue.component_name(first);
        eprintln!(
            "{era:?}: {} casts a round, the old count {old} rounds, the burn model {new}, {first} first",
            spells.len()
        );
        // Magic Resistance, Invulnerability and Impregnability are cast in every era whether or
        // not the skill is trained, as RynthAi's Standard list.
        let want = match era {
            // 25 casts at level VI (Rejuvenation V): every one takes a Pyreal Scarab but one, so
            // the old count said 100 / 24 = 4. Fourteen take a Hyssop, burning 0.3 x 250/400 =
            // 0.1875 each: 100 / 2.625 = 38.
            Era::Launch => (25, 4, 38, "Hyssop"),
            // 22 level VII casts and 3 at VI, four Prismatic Tapers each, 100 a round: the old
            // count said 400 / 100 = 4. They burn 22 x 4 x 0.1125 + 3 x 4 x 0.1875 = 12.15 a round,
            // the last cast's four in hand: 397 / 12.15 = 32.
            Era::Classic => (25, 4, 32, "Prismatic Taper"),
            // 19 at level VII, 7 at VI, Kukuur Hide, and five level VII spells of difficulty 420
            // that Spell Difficulty's 335 lets in (0.6 each, Brighteyes' Favor 0.8). The level VIII
            // auras wait for 435. 128 tapers a round said 3. They burn 8.55 + 5.25 + 0.525 + 3.2 =
            // 17.525: 397 / 17.525 = 22.
            Era::Retail => (32, 3, 22, "Prismatic Taper"),
        };
        assert_eq!((spells.len(), old, new, first.as_str()), want, "{era:?}");
        if let Some(t) = taper {
            let hand = match era {
                Era::Classic => 12.15,
                _ => 17.525,
            };
            assert!(close(burn[&t].mean, hand), "{era:?}: {}", burn[&t].mean);
        }
    }
}

#[test]
fn auto_heals_casts_left_follow_each_eras_heal_self_with_and_without_a_focus() {
    for era in ERAS {
        let (cat, table, comps) = burning(era);
        let focus = era != Era::Launch;
        let mut c = casting(knowing_all(cat, 310, &[]), &table, focus);
        // Over the emergency and Stamina to Health lines, where Heal Self goes first.
        c.health = (200, 400);
        c.stamina = (400, 400);
        c.mana = (400, 400);
        let heal = spell(&table, "Heal Self VI");
        for comp in c.book.formulas[&heal].clone() {
            c.components.insert(comp, 101);
        }
        let p = plans(&c, &HealSettings::default(), &BTreeSet::new())
            .into_iter()
            .find(|p| p.vital == Vital::Health)
            .expect("health");
        let ch = p
            .usable
            .iter()
            .find(|ch| ch.method == Method::Spells)
            .expect("a heal spell");
        assert_eq!(ch.what, "Heal Self VI", "{era:?}");
        // At 310 each component burns 0.3 x 250/310 = 0.242 of its figure.
        let p = 0.3 * 250.0 / 310.0;
        let want = if focus {
            // Four Prismatic Tapers a cast, the last cast's four in hand: 98 / (4 x 0.242).
            assert_eq!(c.book.formulas[&heal].len(), 5, "{era:?}");
            components::whole((101.0 - 3.0) / (4.0 * p))
        } else {
            // Green Taper twice in the formula: 100 / (2 x 0.242).
            assert_eq!(
                c.book.formulas[&heal]
                    .iter()
                    .filter(|x| **x == comp(&comps, "Green Taper"))
                    .count(),
                2
            );
            components::whole((101.0 - 1.0) / (2.0 * p))
        };
        assert_eq!(want, if focus { 101 } else { 206 }, "{era:?}");
        assert_eq!(ch.casts_left, Some(want), "{era:?}");
        assert!(
            ch.label().ends_with(&format!(", about {want} casts left)")),
            "{era:?}: {}",
            ch.label()
        );
    }
}
