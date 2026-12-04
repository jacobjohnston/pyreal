//! Auto-Buff's spell tables per era, read from each era's dats: the families, the best level a
//! character casts for its skill, the weapon buffs that became auras, and the first world's short
//! buffs; and Follow and Assist's heals and buffs on another.
//!
//! Fixtures: `PYREAL_TEST_LAUNCH_DAT_DIR` (October 1999), `PYREAL_TEST_PRETOD_DAT_DIR` (February
//! 2005) and `PYREAL_TEST_DAT_DIR` (End of Retail).

mod combat;
mod weakness;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use pyreal_assets::tables::{SpellComponentTable, SpellTable};
use pyreal_assets::Decode;
use pyreal_automation::buff::{self, BuffSettings, Profile};
use pyreal_automation::{Aim, Catalogue, Character, FamilyKey, School, Skill, Spellbook};
use pyreal_dat::RetailDatStore;
use pyreal_primitives::DataId;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Era {
    Launch,
    Classic,
    Retail,
}

pub(crate) fn store(era: Era) -> RetailDatStore {
    use pyreal_dat::testing::{
        open_classic_store_or_fail, open_launch_store_or_fail, open_store_or_fail,
    };
    match era {
        Era::Launch => open_launch_store_or_fail(),
        Era::Classic => open_classic_store_or_fail(),
        Era::Retail => open_store_or_fail(),
    }
}

pub(crate) fn read<T: Decode>(s: &RetailDatStore, id: u32) -> T {
    let id = DataId(id);
    let bytes = s.read_portal(id).expect("present");
    T::decode_payload_in(s.era_of(id), id, &bytes).unwrap_or_else(|e| panic!("{id:?}: {e}"))
}

/// The era's catalogue, as the client builds it from the spell and component tables.
pub(crate) fn catalogue(era: Era) -> Catalogue {
    let s = store(era);
    let table: SpellTable = read(&s, 0x0E00_000E);
    let comps: SpellComponentTable = read(&s, 0x0E00_000F);
    pyreal_plugin_host::automation::catalogue(&table, &|scid| {
        comps.components.get(&scid).map(|c| c.name.clone())
    })
}

/// A character that knows every spell of the era, with `skill` in every school and the skills
/// named trained.
pub(crate) fn knowing_all(cat: Catalogue, skill: u32, trained: &[&str]) -> Character {
    let cat = Arc::new(cat);
    let mut skills = BTreeMap::new();
    for school in [
        School::War,
        School::Life,
        School::Item,
        School::Creature,
        School::Void,
    ] {
        skills.insert(
            school.skill(),
            Skill {
                name: school.skill_name().to_owned(),
                current: skill,
                trained: true,
            },
        );
    }
    for (i, name) in trained.iter().enumerate() {
        skills.insert(
            0x1000 + u32::try_from(i).unwrap_or(0),
            Skill {
                name: (*name).to_owned(),
                current: skill,
                trained: true,
            },
        );
    }
    Character {
        book: Arc::new(Spellbook {
            known: cat.spells.keys().copied().collect(),
            catalogue: cat,
            formulas: BTreeMap::new(),
        }),
        skills,
        ..Character::default()
    }
}

/// The family `name` names that lands on the caster, else on an item.
fn family(cat: &Catalogue, name: &str) -> FamilyKey {
    let keys = cat.family_named(name);
    keys.iter()
        .copied()
        .find(|k| k.aim == Aim::Caster)
        .or_else(|| keys.iter().copied().find(|k| k.aim == Aim::Item))
        .unwrap_or_else(|| panic!("{name} is a family: {keys:?}"))
}

fn best(era: Era, name: &str, skill: u32) -> String {
    let c = knowing_all(catalogue(era), skill, &[]);
    let key = family(&c.book.catalogue, name);
    buff::best(&c, key, &BuffSettings::default())
        .map(|s| s.name.clone())
        .unwrap_or_else(|e| e.sentence())
}

fn family_spells(cat: &Catalogue, name: &str) -> Vec<String> {
    let key = family(cat, name);
    cat.family(&key)
        .expect("family")
        .spells
        .iter()
        .map(|id| cat.spells[id].name.clone())
        .collect()
}

#[test]
fn strength_self_has_six_levels_in_1999_seven_in_2005_and_eight_at_the_end_of_retail() {
    assert_eq!(
        family_spells(&catalogue(Era::Launch), "Strength Self"),
        [
            "Strength Self I",
            "Strength Self II",
            "Strength Self III",
            "Strength Self IV",
            "Strength Self V",
            "Strength Self VI"
        ]
    );
    let classic = family_spells(&catalogue(Era::Classic), "Strength Self");
    assert_eq!(classic.len(), 7, "{classic:?}");
    assert_eq!(classic[6], "Might of the Lugians");
    // Easiest first; Zongo's Fist, a Strength buff no character can learn, is of the family too.
    let retail = family_spells(&catalogue(Era::Retail), "Strength Self");
    assert_eq!(
        retail,
        [
            "Strength Self I",
            "Strength Self II",
            "Strength Self III",
            "Strength Self IV",
            "Strength Self V",
            "Strength Self VI",
            "Might of the Lugians",
            "Incantation of Strength Self",
            "Zongo's Fist"
        ]
    );
}

#[test]
fn a_familys_best_castable_level_follows_the_skill_in_each_era() {
    // Difficulty plus a margin of 20: VI is 250, VII 300, VIII 400.
    for (era, skill, want) in [
        (Era::Launch, 150, "Strength Self III"),
        (Era::Launch, 290, "Strength Self VI"),
        (Era::Launch, 450, "Strength Self VI"),
        (Era::Classic, 290, "Strength Self VI"),
        (Era::Classic, 320, "Might of the Lugians"),
        (Era::Classic, 450, "Might of the Lugians"),
        (Era::Retail, 319, "Strength Self VI"),
        (Era::Retail, 400, "Might of the Lugians"),
        (Era::Retail, 420, "Incantation of Strength Self"),
    ] {
        assert_eq!(
            best(era, "Strength Self", skill),
            want,
            "{era:?} at {skill}"
        );
    }
    assert_eq!(
        best(Era::Retail, "Strength Self", 15),
        "Strength Self I needs Creature Enchantment of 21 to cast reliably, and this character has 15."
    );
}

#[test]
fn the_weapon_buffs_land_on_the_weapon_until_they_became_auras_cast_on_oneself() {
    for (era, aim, best_name) in [
        (Era::Launch, Aim::Item, "Blood Drinker VI"),
        // Blood Drinker's level 7 has a name of its own.
        (Era::Classic, Aim::Item, "Infected Caress"),
        (
            Era::Retail,
            Aim::Caster,
            "Aura of Incantation of Blood Drinker Self",
        ),
    ] {
        let c = knowing_all(catalogue(era), 450, &[]);
        let key = family(&c.book.catalogue, "Blood Drinker");
        assert_eq!(key.aim, aim, "{era:?}");
        assert_eq!(key.school, School::Item);
        let name = buff::best(&c, key, &BuffSettings::default())
            .map(|s| s.name.clone())
            .unwrap_or_default();
        assert_eq!(name, best_name, "{era:?}");
    }
}

#[test]
fn the_first_worlds_buffs_last_minutes_and_are_cast_again_a_third_of_their_time_before() {
    let launch = catalogue(Era::Launch);
    let key = family(&launch, "Strength Self");
    let six = launch
        .family(&key)
        .and_then(|f| f.spells.last())
        .map(|id| &launch.spells[id])
        .expect("Strength Self VI");
    assert_eq!(six.duration, Some(Duration::from_secs(150)));
    assert_eq!(
        buff::margin(six.duration, Duration::from_secs(300)),
        Duration::from_secs(50)
    );
    let classic = catalogue(Era::Classic);
    let key = family(&classic, "Strength Self");
    let lugians = classic
        .family(&key)
        .and_then(|f| f.spells.last())
        .map(|id| &classic.spells[id])
        .expect("Might of the Lugians");
    assert_eq!(lugians.duration, Some(Duration::from_secs(3600)));
}

#[test]
fn the_standard_profile_names_each_eras_own_skill_buffs_in_pyramid_order() {
    let classic = knowing_all(
        catalogue(Era::Classic),
        400,
        &["Axe", "Melee Defense", "Run"],
    );
    let (w, missing) = buff::wanted(&classic, &BuffSettings::default());
    assert!(missing.is_empty());
    let names: Vec<&str> = w.iter().map(|w| w.name.as_str()).collect();
    for want in ["Axe Mastery Self", "Invulnerability Self", "Sprint Self"] {
        assert!(names.contains(&want), "{want} in {names:?}");
    }
    assert_eq!(names[0], "Creature Enchantment Mastery Self");
    let retail = knowing_all(
        catalogue(Era::Retail),
        400,
        &[
            "Heavy Weapons",
            "Missile Defense",
            "Summoning",
            "Mana Conversion",
        ],
    );
    let (w, _) = buff::wanted(&retail, &BuffSettings::default());
    let names: Vec<&str> = w.iter().map(|w| w.name.as_str()).collect();
    for want in [
        "Heavy Weapon Mastery Self",
        "Impregnability Self",
        "Summoning Mastery Self",
        "Aura of Blood Drinker Self",
    ] {
        assert!(names.contains(&want), "{want} in {names:?}");
    }
    let pyramid: Vec<&str> = names.iter().copied().take(6).collect();
    assert_eq!(pyramid, buff::PYRAMID);
    // A profile naming a spell the era lacks says so.
    let launch = knowing_all(catalogue(Era::Launch), 400, &[]);
    let s = BuffSettings {
        profiles: vec![Profile {
            name: "Mage".into(),
            families: vec!["Hermetic Link".into(), "Focus Self".into()],
        }],
        profile: "Mage".into(),
        ..BuffSettings::default()
    };
    let (w, missing) = buff::wanted(&launch, &s);
    assert_eq!(missing, ["Hermetic Link"]);
    assert_eq!(w.len(), 1);
}

#[test]
fn each_era_names_every_component_its_buffs_take() {
    for era in [Era::Launch, Era::Classic, Era::Retail] {
        let cat = catalogue(era);
        assert!(
            cat.components.len() > 50,
            "{era:?}: {}",
            cat.components.len()
        );
        assert_eq!(
            cat.components
                .values()
                .filter(|n| n.as_str() == "Lead Scarab")
                .count(),
            1,
            "{era:?}"
        );
    }
}

/// What Auto-Buff costs on the End of Retail tables: the catalogue built once, a look at the
/// profile (once a second), and the engine's tick each frame, for a character that knows every
/// spell. Run in release, under the quiet machine lock.
#[test]
#[ignore = "a timing: run in release under the quiet machine lock"]
fn auto_buff_timings_on_the_end_of_retail_tables() {
    use std::time::Instant;
    let s = store(Era::Retail);
    let table: SpellTable = read(&s, 0x0E00_000E);
    let comps: SpellComponentTable = read(&s, 0x0E00_000F);
    let t = Instant::now();
    let cat = pyreal_plugin_host::automation::catalogue(&table, &|scid| {
        comps.components.get(&scid).map(|c| c.name.clone())
    });
    let built = t.elapsed();
    let spells = cat.spells.len();
    let skills = [
        "Heavy Weapons",
        "Melee Defense",
        "Missile Defense",
        "Magic Defense",
        "Run",
        "Jump",
        "Healing",
        "Arcane Lore",
        "Mana Conversion",
    ];
    let mut c = knowing_all(cat, 450, &skills);
    // Each known spell's components, as the client reads them from the formula.
    let mut book = (*c.book).clone();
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
    c.stance = pyreal_automation::Stance::Magic;
    c.equipped = vec![pyreal_automation::Item {
        id: 2,
        name: "Sword".into(),
        item_type: 1,
        mana: None,
        appraised: None,
        unenchantable: false,
    }];
    let settings = BuffSettings::default();
    let n = 200;
    let t = Instant::now();
    for _ in 0..n {
        std::hint::black_box(buff::plan(
            &c,
            &settings,
            Duration::ZERO,
            true,
            &BTreeMap::new(),
        ));
    }
    let look = t.elapsed() / n;
    // The engine, each frame for ten minutes of game: its slowest tick.
    let mut sample = pyreal_automation::sample::Sample::new(&[], 450);
    sample.character = c;
    let mut worst = Duration::ZERO;
    let mut total = Duration::ZERO;
    let frames = 36_000u32;
    for i in 0..frames {
        if i % 30 == 0 {
            sample.serve();
        }
        let t = Instant::now();
        sample.after(1.0 / 60.0);
        let d = t.elapsed();
        worst = worst.max(d);
        total += d;
    }
    let casts = sample.world.sent.len();
    eprintln!(
        "AUTO-BUFF TIMINGS: {spells} lasting spells; catalogue built in {built:?}; one look at \
         the standard profile {look:?}; {frames} ticks: mean {:?}, slowest {worst:?}; {casts} \
         actions sent",
        total / frames
    );
    assert!(
        worst < Duration::from_millis(2),
        "the slowest tick took {worst:?}"
    );
}

// Follow and Assist
// ---------------------------------------------------------------------------------------------

/// Each era's heals on others, by vital, as Follow and Assist finds them in the spell table.
fn heals_by_vital(era: Era) -> BTreeMap<String, Vec<String>> {
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for h in catalogue(era).other_vital_spells.into_values() {
        out.entry(h.effect.restores().name().to_owned())
            .or_default()
            .push(h.name);
    }
    out
}

#[test]
fn every_era_has_heals_for_another_characters_health_stamina_and_mana() {
    for era in [Era::Launch, Era::Classic, Era::Retail] {
        let heals = heals_by_vital(era);
        for vital in ["health", "stamina", "mana"] {
            let names = heals.get(vital).cloned().unwrap_or_default();
            assert!(
                names.iter().any(|n| n.ends_with(" I")),
                "{era:?} has a first level of {vital}: {names:?}"
            );
        }
        assert!(heals["health"].iter().any(|n| n == "Heal Other I"));
        assert!(heals["stamina"].iter().any(|n| n == "Revitalize Other I"));
        assert!(heals["mana"].iter().any(|n| n == "Mana Boost Other I"));
    }
}

#[test]
fn follow_and_assists_buffs_for_the_leader_are_spells_cast_on_another_in_every_era() {
    for era in [Era::Launch, Era::Classic, Era::Retail] {
        let cat = catalogue(era);
        for name in pyreal_automation::FollowSettings::default().buffs {
            let keys = cat.family_named(&name);
            assert!(
                keys.iter().any(|k| k.aim == Aim::Other),
                "{era:?}: {name} is cast on another: {keys:?}"
            );
        }
    }
}

/// Impenetrability and the armor banes say "Target yourself to cast this spell on all of your
/// equipped armor" from 2005 on: cast on oneself they land on every piece. At launch they land only
/// on the piece aimed at.
#[test]
fn armor_spells_land_on_all_armor_from_oneself_in_2005_and_at_the_end_of_retail_not_at_launch() {
    for (era, all) in [
        (Era::Launch, false),
        (Era::Classic, true),
        (Era::Retail, true),
    ] {
        let cat = catalogue(era);
        for name in ["Impenetrability", "Piercing Bane", "Blade Bane"] {
            let key = family(&cat, name);
            let spells: Vec<bool> = cat.families[&key]
                .spells
                .iter()
                .map(|id| cat.spells[id].on_all_armor)
                .collect();
            assert!(!spells.is_empty(), "{era:?} {name}");
            assert_eq!(spells.iter().any(|b| *b), all, "{era:?} {name}: {spells:?}");
        }
        // A caster's buff never does.
        let key = family(&cat, "Defender");
        assert!(cat.families[&key]
            .spells
            .iter()
            .all(|id| !cat.spells[id].on_all_armor));
    }
}

/// Buff Others' default words in each era: every family a word casts is a spell the era has,
/// buffs and protections whole, and each world's own weapon masteries.
#[test]
fn buff_others_default_words_resolve_in_every_era() {
    use pyreal_automation::buff_others::{default_profiles, offers, BuffOthersSettings};
    let st = BuffOthersSettings::default();
    let old_weapons = [
        "sword", "axe", "mace", "spear", "staff", "dagger", "unarmed", "bow", "crossbow", "thrown",
    ];
    for era in [Era::Launch, Era::Classic, Era::Retail] {
        let cat = catalogue(era);
        let (o, which) = offers(&st, Some(&cat));
        for offer in &o {
            for f in &offer.families {
                assert!(
                    pyreal_automation::buff_others::family_for(&cat, f).is_some(),
                    "{era:?} {}: {f}",
                    offer.key
                );
            }
        }
        // The weapon buffs: auras cast on the player at the end of retail, spells cast on the held
        // item before; each era has all six one way or the other.
        let weapon = o.iter().find(|x| x.key == "weapon").expect("weapon");
        let forms: Vec<String> = weapon
            .families
            .iter()
            .filter_map(|f| pyreal_automation::buff_others::family_for(&cat, f))
            .map(|(k, plain)| format!("{plain}: {:?}", k.aim))
            .collect();
        println!("{era:?}: weapon {forms:?}");
        let aim = if era == Era::Retail {
            Aim::Other
        } else {
            Aim::Item
        };
        let resolved: Vec<_> = weapon
            .families
            .iter()
            .filter_map(|f| pyreal_automation::buff_others::family_for(&cat, f))
            .collect();
        assert!(
            !resolved.is_empty() && resolved.iter().all(|(k, _)| k.aim == aim),
            "{era:?}: {forms:?}"
        );
        for whole in ["buffs", "protections"] {
            let want = default_profiles()
                .into_iter()
                .find(|p| p.name == whole)
                .expect("a default")
                .families;
            let got = &o.iter().find(|x| x.key == whole).expect(whole).families;
            assert_eq!(got, &want, "{era:?} {whole}");
        }
        let words: Vec<&str> = o
            .iter()
            .filter(|x| !x.main && !x.key.contains(' '))
            .map(|x| x.key.as_str())
            .collect();
        let main: Vec<&str> = o
            .iter()
            .filter(|x| x.main)
            .map(|x| x.key.as_str())
            .collect();
        let which: Vec<String> = which
            .iter()
            .map(|(b, p)| format!("{b}: {}", p.join(" ")))
            .collect();
        println!("{era:?}: main {main:?}; masteries {words:?}; second word {which:?}");
        if era == Era::Retail {
            assert_eq!(
                words,
                [
                    "heavy",
                    "light",
                    "finesse",
                    "two-handed",
                    "war",
                    "void",
                    "life",
                    "creature",
                    "item",
                    "shield",
                    "dual-wield",
                    "recklessness",
                    "sneak-attack",
                    "dirty-fighting",
                    "summoning",
                    "mana-conversion"
                ]
            );
            assert!(
                main.contains(&"missile"),
                "one missile mastery: no second word"
            );
        } else {
            let mut want: Vec<&str> = old_weapons.to_vec();
            want.extend(["war", "life", "creature", "item", "mana-conversion"]);
            assert_eq!(words, want, "{era:?}");
        }
    }
}
