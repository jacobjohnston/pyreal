//! Buff Others over each era's dats: the default profiles are spells cast on another, the burn
//! figures come from the spell and component tables, and with a focus a player's buffs burn a few
//! tapers and a sliver of a scarab, far from every component of every cast.
//!
//! Fixtures: `PYREAL_TEST_LAUNCH_DAT_DIR` (October 1999), `PYREAL_TEST_PRETOD_DAT_DIR` (February
//! 2005) and `PYREAL_TEST_DAT_DIR` (End of Retail).

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use pyreal_assets::tables::{SpellComponentTable, SpellTable};
use pyreal_automation::buff_others::{default_profiles, profile_burns};
use pyreal_automation::{components, Aim, BuffOthersSettings, Catalogue};

use crate::automation::{knowing_all, read, store, Era};

/// The era's catalogue with each component's destruction modifier, as the client builds it.
pub(crate) fn burning(era: Era) -> (Catalogue, SpellTable, SpellComponentTable) {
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

fn burn_of(cat: &Catalogue, name: &str) -> Option<u32> {
    cat.components
        .iter()
        .find(|(_, n)| n.as_str() == name)
        .and_then(|(id, _)| cat.burn.get(id).copied())
}

/// The families every era has on another: the ones the default profiles share.
const EVERY_ERA: [&str; 9] = [
    "Strength Other",
    "Endurance Other",
    "Coordination Other",
    "Quickness Other",
    "Focus Other",
    "Willpower Other",
    "Invulnerability Other",
    "Impregnability Other",
    "Magic Resistance Other",
];

#[test]
fn the_default_profiles_are_spells_cast_on_another_and_the_shared_ones_are_in_every_era() {
    for era in [Era::Launch, Era::Classic, Era::Retail] {
        let cat = burning(era).0;
        let on_another = |name: &str| cat.family_named(name).iter().any(|k| k.aim == Aim::Other);
        for name in EVERY_ERA {
            assert!(on_another(name), "{era:?}: {name}");
        }
        // Only masteries differ: End of Retail names its weapon classes, earlier eras each weapon;
        // buffs and protections are whole everywhere.
        let missing: Vec<String> = default_profiles()
            .iter()
            .flat_map(|p| p.families.clone())
            .filter(|f| pyreal_automation::buff_others::family_for(&cat, f).is_none())
            .collect();
        // Launch has no Hermetic Link or Spirit Drinker in either form.
        assert!(
            missing.iter().all(|m| m.contains("Mastery")
                || m.contains("Hermetic Link")
                || m.contains("Spirit Drinker")),
            "{era:?}: {missing:?}"
        );
        assert!(
            !missing.is_empty(),
            "{era:?}: each world lacks the other's masteries"
        );
    }
}

#[test]
fn burn_figures_come_from_each_eras_tables() {
    for era in [Era::Classic, Era::Retail] {
        let cat = burning(era).0;
        assert_eq!(burn_of(&cat, "Platinum Scarab"), Some(300), "{era:?}");
        assert_eq!(burn_of(&cat, "Lead Scarab"), Some(1000), "{era:?}");
        assert_eq!(burn_of(&cat, "Prismatic Taper"), Some(10_000), "{era:?}");
    }
    // The first world's tables have only the two values: scarabs a tenth, the rest whole.
    let cat = burning(Era::Launch).0;
    assert_eq!(burn_of(&cat, "Lead Scarab"), Some(1000));
    let values: std::collections::BTreeSet<u32> = cat.burn.values().copied().collect();
    assert!(
        values.iter().all(|v| *v == 1000 || *v == 10_000),
        "{values:?}"
    );
    // A level VII spell on another loses its components at 0.15 at the End of Retail.
    let cat = burning(Era::Retail).0;
    let key = cat
        .family_named("Strength Other")
        .into_iter()
        .find(|k| k.aim == Aim::Other)
        .expect("Strength Other");
    let vii = cat
        .family(&key)
        .expect("its spells")
        .spells
        .iter()
        .map(|id| &cat.spells[id])
        .find(|s| s.level == 7)
        .expect("its level VII");
    assert_eq!(vii.component_loss, 1500);
}

#[test]
fn with_a_focus_a_player_burns_a_few_tapers_and_a_sliver_of_a_scarab() {
    let (cat, table, comps) = burning(Era::Retail);
    let mut c = knowing_all(cat, 400, &[]);
    // Cast with a focus: each spell's scarabs and Prismatic Tapers.
    let mut book = (*c.book).clone();
    for id in book.known.clone() {
        if let Some(b) = table.spells.get(&id) {
            let mut raw = [0u32; 8];
            for (slot, comp) in raw.iter_mut().zip(&b.comps) {
                *slot = *comp;
            }
            let f = pyreal_rules::magic::scarab_only_formula(&raw);
            book.formulas
                .insert(id, f.iter().copied().filter(|x| *x != 0).collect());
        }
    }
    c.book = Arc::new(book);
    // Planned whatever is carried: only the burn is read here.
    c.components_required = false;
    let taper = comps
        .components
        .iter()
        .find(|(_, x)| x.name == "Prismatic Taper")
        .map(|(id, _)| *id)
        .expect("Prismatic Taper");
    let burns = profile_burns(&c, &BuffOthersSettings::default());
    let buffs = &burns["buffs"];
    let t = buffs.get(&taper).expect("the Buffs profile takes tapers");
    // Seven level VIII casts, four tapers each, at a skill over their power.
    assert!(t.mean > 1.0 && t.mean < 10.0, "{t:?}");
    assert_eq!(t.most, 4);
    let scarabs: BTreeMap<u32, f64> = buffs
        .iter()
        .filter(|(id, _)| **id != taper)
        .map(|(id, b)| (*id, b.mean))
        .collect();
    assert!(
        scarabs.values().all(|m| *m < 0.1),
        "a scarab lasts many players: {scarabs:?}"
    );
    // 382 tapers: tens of players, where counting every taper of every cast would say 13.
    let players = components::rounds_left(382, t).expect("tapers burn");
    assert!(players > 40.0, "{players}");
}

#[test]
fn item_spells_share_the_cast_spells_stacking_group_and_cantrips_have_their_own_in_every_era() {
    for era in [Era::Launch, Era::Classic, Era::Retail] {
        let s = store(era);
        let table: SpellTable = read(&s, 0x0E00_000E);
        let category = |name: &str| {
            table
                .spells
                .values()
                .find(|b| b.name.eq_ignore_ascii_case(name))
                .map(|b| b.category)
        };
        let strength = category("Strength Self I").expect("Strength Self I");
        let items = ["Tusker Might", "Balanced Breakfast", "Might of the 5 Mules"];
        let cantrips = ["Minor Strength", "Major Strength"];
        if era == Era::Launch {
            // The first world had neither.
            assert!(items.iter().chain(&cantrips).all(|n| category(n).is_none()));
            continue;
        }
        for n in items {
            assert_eq!(
                category(n),
                Some(strength),
                "{era:?}: {n} duels with Strength Self"
            );
        }
        for n in cantrips {
            let c = category(n).expect("the cantrip");
            assert_ne!(c, strength, "{era:?}: {n} stacks");
        }
    }
}

#[test]
fn on_the_end_of_retails_tables_an_items_stronger_spell_covers_and_a_cantrip_does_not() {
    use pyreal_automation::buff::{plan, BuffSettings, Profile, Standing};
    use pyreal_automation::Effect;
    let s = store(Era::Retail);
    let table: SpellTable = read(&s, 0x0E00_000E);
    let cat = burning(Era::Retail).0;
    let spell = |name: &str| {
        table
            .spells
            .iter()
            .find(|(_, b)| b.name == name)
            .map(|(id, b)| (*id, b.category, u32::try_from(b.power.max(0)).unwrap_or(0)))
            .expect(name)
    };
    let settings = BuffSettings {
        profiles: vec![Profile {
            name: "Test".into(),
            families: vec!["Strength Self".into()],
        }],
        profile: "Test".into(),
        ..BuffSettings::default()
    };
    let standing = |given: &str| {
        let mut c = knowing_all(cat.clone(), 400, &[]);
        let (id, category, difficulty) = spell(given);
        c.effects.push(Effect {
            spell: id,
            category,
            difficulty,
            left: None,
            source: Some(0x5000_0001),
        });
        plan(&c, &settings, Duration::ZERO, true, &BTreeMap::new())
            .remove(0)
            .standing
    };
    // Queen's Strength is stronger than any Strength Self the character knows.
    assert!(matches!(
        standing("Queen's Strength"),
        Standing::Covered { .. }
    ));
    // Tusker Might is weaker: the character's own goes on.
    assert!(matches!(standing("Tusker Might"), Standing::Due { .. }));
    // Major Strength is a cantrip: it stacks, so the buff goes on all the same.
    assert!(matches!(standing("Major Strength"), Standing::Due { .. }));
}
