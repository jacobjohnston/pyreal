//! Auto-Combat's spells per era, read from each era's dats: the war and void bolts, streaks,
//! arcs and rings of each damage type, the debuffs a rule casts, a family's higher levels named
//! for themselves, the bolt a character casts for its War Magic, and each drain's shares.

use std::collections::BTreeSet;

use pyreal_assets::tables::SpellTable;
use pyreal_automation::sample_combat::{fighter, monster, Fight};
use pyreal_automation::{CombatSettings, CombatSpell, Debuff, School, Shape, SpellKind};
use pyreal_plugin_api::combat::DamageType;

use super::{read, store, Era};

/// Every spell of the era's table Auto-Combat casts, as a character knowing them all.
fn spells(era: Era) -> Vec<CombatSpell> {
    let s = store(era);
    let table: SpellTable = read(&s, 0x0E00_000E);
    let ids: Vec<u32> = table.spells.keys().copied().collect();
    pyreal_plugin_host::automation::combat::combat_spells(&table, &ids)
}

/// The names of `kind`'s spells a character can learn, easiest first (the creatures' own of a
/// family, far harder than its top level, are left out).
fn names(all: &[CombatSpell], kind: SpellKind) -> Vec<String> {
    let mut v: Vec<&CombatSpell> = all
        .iter()
        .filter(|s| s.kind == kind && s.difficulty <= 400)
        .collect();
    v.sort_by_key(|s| (s.difficulty, s.id));
    let mut out: Vec<String> = Vec::new();
    for s in v {
        if !out.contains(&s.name) {
            out.push(s.name.clone());
        }
    }
    out
}

fn kinds(all: &[CombatSpell]) -> BTreeSet<SpellKind> {
    all.iter().map(|s| s.kind).collect()
}

const ELEMENTS: [DamageType; 7] = [
    DamageType::Fire,
    DamageType::Cold,
    DamageType::Acid,
    DamageType::Lightning,
    DamageType::Slash,
    DamageType::Pierce,
    DamageType::Bludgeon,
];

#[test]
fn each_era_has_its_war_bolts_and_the_later_eras_streaks_arcs_rings_and_void() {
    let launch = spells(Era::Launch);
    let classic = spells(Era::Classic);
    let retail = spells(Era::Retail);
    for (era, all) in [
        ("1999", &launch),
        ("2005", &classic),
        ("End of Retail", &retail),
    ] {
        let k = kinds(all);
        for t in ELEMENTS {
            assert!(
                k.contains(&SpellKind::Attack(Shape::Bolt, t)),
                "{era}: {t:?} bolts"
            );
        }
        let odd: Vec<&str> = all
            .iter()
            .filter(|s| {
                matches!(s.kind, SpellKind::Attack(Shape::Bolt | Shape::Streak | Shape::Arc, t) if t != DamageType::Nether)
                    && s.difficulty <= 400
                    && s.school != School::War
            })
            .map(|s| s.name.as_str())
            .collect();
        assert!(
            odd.is_empty(),
            "{era}: the elements' bolts are War Magic: {odd:?}"
        );
    }
    assert_eq!(
        names(&launch, SpellKind::Attack(Shape::Bolt, DamageType::Fire)),
        [
            "Flame Bolt I",
            "Flame Bolt II",
            "Flame Bolt III",
            "Flame Bolt IV",
            "Flame Bolt V",
            "Flame Bolt VI"
        ]
    );
    let lk = kinds(&launch);
    assert!(
        !lk.iter().any(|k| matches!(
            k,
            SpellKind::Attack(Shape::Streak | Shape::Arc | Shape::Ring, _)
        )),
        "1999 has bolts only"
    );
    assert!(!lk
        .iter()
        .any(|k| matches!(k, SpellKind::Attack(_, DamageType::Nether))));
    // 2005: the seventh level by its own name, streaks, arcs and rings, no void.
    assert_eq!(
        names(&classic, SpellKind::Attack(Shape::Bolt, DamageType::Fire)),
        [
            "Flame Bolt I",
            "Flame Bolt II",
            "Flame Bolt III",
            "Flame Bolt IV",
            "Flame Bolt V",
            "Flame Bolt VI",
            "Ilservian's Flame"
        ]
    );
    assert_eq!(
        names(
            &classic,
            SpellKind::Attack(Shape::Bolt, DamageType::Lightning)
        )
        .last()
        .map(String::as_str),
        Some("Alset's Coil")
    );
    assert_eq!(
        names(&classic, SpellKind::Attack(Shape::Streak, DamageType::Cold))
            .last()
            .map(String::as_str),
        Some("Sudden Frost")
    );
    let ck = kinds(&classic);
    for t in ELEMENTS {
        for shape in [Shape::Streak, Shape::Arc, Shape::Ring] {
            assert!(
                ck.contains(&SpellKind::Attack(shape, t)),
                "2005: {shape:?} of {t:?}"
            );
        }
    }
    assert!(!ck
        .iter()
        .any(|k| matches!(k, SpellKind::Attack(_, DamageType::Nether))));
    // End of Retail: the Incantations and Void Magic's nether.
    assert_eq!(
        names(&retail, SpellKind::Attack(Shape::Bolt, DamageType::Fire))
            .last()
            .map(String::as_str),
        Some("Incantation of Flame Bolt")
    );
    assert_eq!(
        names(&retail, SpellKind::Attack(Shape::Bolt, DamageType::Nether)),
        [
            "Nether Bolt I",
            "Nether Bolt II",
            "Nether Bolt III",
            "Nether Bolt IV",
            "Nether Bolt V",
            "Nether Bolt VI",
            "Nether Bolt VII",
            "Incantation of Nether Bolt"
        ]
    );
    for shape in [Shape::Bolt, Shape::Streak, Shape::Arc] {
        assert!(
            retail
                .iter()
                .filter(|s| s.kind == SpellKind::Attack(shape, DamageType::Nether)
                    && s.difficulty <= 400)
                .all(|s| s.school == School::Void),
            "nether {shape:?} is Void Magic"
        );
    }
}

#[test]
fn the_debuffs_a_rule_casts_are_in_each_era_and_the_void_curses_only_at_the_end() {
    for era in [Era::Launch, Era::Classic, Era::Retail] {
        let all = spells(era);
        let k = kinds(&all);
        for d in [Debuff::Imperil, Debuff::Yield, Debuff::Fester] {
            assert!(k.contains(&SpellKind::Debuff(d, None)), "{era:?}: {d:?}");
        }
        for t in ELEMENTS {
            assert!(
                k.contains(&SpellKind::Debuff(Debuff::Vulnerability, Some(t))),
                "{era:?}: the {t:?} vulnerability"
            );
        }
        let imperil = names(&all, SpellKind::Debuff(Debuff::Imperil, None));
        assert_eq!(
            imperil[..6],
            [
                "Imperil Other I",
                "Imperil Other II",
                "Imperil Other III",
                "Imperil Other IV",
                "Imperil Other V",
                "Imperil Other VI"
            ]
        );
        let curses = [
            Debuff::Corruption,
            Debuff::Corrosion,
            Debuff::Destructive,
            Debuff::FesteringCurse,
            Debuff::Weaken,
        ];
        for c in curses {
            assert_eq!(
                k.contains(&SpellKind::Debuff(c, None)),
                era == Era::Retail,
                "{era:?}: {c:?}"
            );
        }
        for d in [Debuff::Broadside, Debuff::Gravity] {
            assert!(k.contains(&SpellKind::Debuff(d, None)), "{era:?}: {d:?}");
        }
    }
    // The seventh levels, named for themselves.
    for era in [Era::Classic, Era::Retail] {
        let all = spells(era);
        for (d, t, seventh) in [
            (Debuff::Imperil, None, "Gossamer Flesh"),
            (Debuff::Yield, None, "Futility"),
            (Debuff::Fester, None, "Decrepitude's Grasp"),
            (Debuff::Broadside, None, "Broadside of a Barn"),
            (Debuff::Gravity, None, "Gravity Well"),
            (
                Debuff::Vulnerability,
                Some(DamageType::Fire),
                "Inferno's Gift",
            ),
        ] {
            let of = names(&all, SpellKind::Debuff(d, t));
            assert!(of.contains(&seventh.to_owned()), "{era:?} {d:?}: {of:?}");
        }
    }
}

/// The spell table gives no time for the void bolts, at each of their eight levels, which the
/// debuff itself times, nor for an Olthoi's Acid Spit Vulnerability, which RynthAi has none for.
#[test]
fn each_debuff_a_rule_casts_has_its_time_in_each_era() {
    for era in [Era::Launch, Era::Classic, Era::Retail] {
        let mut bolts: Vec<Debuff> = Vec::new();
        let mut untimed: Vec<String> = Vec::new();
        for s in spells(era) {
            let SpellKind::Debuff(d, _) = s.kind else {
                continue;
            };
            if s.duration.is_some() {
                continue;
            }
            match d.lasts() {
                Some(_) => bolts.push(d),
                None => untimed.push(s.name),
            }
        }
        bolts.sort_unstable();
        untimed.sort_unstable();
        let retail = era == Era::Retail;
        let levels = if retail { 8 } else { 0 };
        let mut want = vec![Debuff::Corruption; levels];
        want.extend(vec![Debuff::Corrosion; levels]);
        assert_eq!(bolts, want, "{era:?}");
        let spit = ["Acid Spit Vulnerability 1", "Acid Spit Vulnerability 2"];
        assert_eq!(untimed, if retail { &spit[..] } else { &[] }, "{era:?}");
    }
}

/// Vulned Monsters First tells a vulnerability and Imperil by the effect they play on their
/// target, in the later files' numbering.
#[test]
fn each_eras_vulnerabilities_and_imperil_play_the_effects_vulned_first_reads() {
    use pyreal_plugin_host::automation::combat::{is_vuln_effect, kind_of};
    use pyreal_world_data::effect_numbering::script_from_files;
    for era in [Era::Launch, Era::Classic, Era::Retail] {
        let store = store(era);
        let table: SpellTable = read(&store, 0x0E00_000E);
        let mut seen = 0;
        for b in table.spells.values() {
            if let Some(SpellKind::Debuff(Debuff::Vulnerability | Debuff::Imperil, _)) = kind_of(b)
            {
                let effect = script_from_files(store.era(), b.target_effect).cast_signed();
                assert!(is_vuln_effect(effect), "{era:?}: {} plays {effect}", b.name);
                seen += 1;
            }
        }
        assert!(seen > 40, "{era:?}: {seen}");
    }
}

/// The bolt Auto-Combat would cast from a wand at a drudge, for a character of War Magic `skill`
/// knowing every spell of `era`.
fn bolt(era: Era, skill: u32) -> String {
    let mut f = Fight::new(
        CombatSettings {
            weapon: Some("Ivory Wand".into()),
            rules: pyreal_automation::MonsterRules::new(vec![pyreal_automation::MonsterRule {
                name: "Drudge Skulker".into(),
                damage: Some(DamageType::Fire),
                ..pyreal_automation::MonsterRule::default()
            }]),
            ..CombatSettings::default()
        },
        vec![monster(1, "Drudge Skulker", 5.0)],
    );
    f.field.spells = spells(era);
    for w in &mut f.field.weapons {
        w.held = w.name == "Ivory Wand";
    }
    let mut c = fighter();
    c.skills.get_mut(&School::War.skill()).expect("war").current = skill;
    let field = f.field.clone();
    let lines = f.handle.test(&field.monsters[0], &field, Some(&c));
    lines
        .iter()
        .find_map(|l| {
            l.strip_prefix("It would be fought with ")
                .and_then(|r| r.strip_suffix(" from the Ivory Wand."))
                .map(str::to_owned)
        })
        .unwrap_or_else(|| format!("{lines:?}"))
}

#[test]
fn the_bolt_auto_combat_casts_follows_war_magic_in_each_era() {
    // RynthAi's spell levels: III asks for 135, VI 285, VII 335, VIII 435.
    for (era, skill, want) in [
        (Era::Launch, 150, "Flame Bolt III"),
        (Era::Launch, 330, "Flame Bolt VI"),
        (Era::Launch, 500, "Flame Bolt VI"),
        (Era::Classic, 290, "Flame Bolt VI"),
        (Era::Classic, 334, "Flame Bolt VI"),
        (Era::Classic, 335, "Ilservian's Flame"),
        (Era::Classic, 500, "Ilservian's Flame"),
        (Era::Retail, 335, "Ilservian's Flame"),
        (Era::Retail, 434, "Ilservian's Flame"),
        (Era::Retail, 435, "Incantation of Flame Bolt"),
    ] {
        assert_eq!(bolt(era, skill), want, "{era:?} at {skill}");
    }
}

/// The share taken and the share of it given back of the drain named `name`.
fn shares(all: &[CombatSpell], name: &str) -> Option<(f32, f32)> {
    all.iter().find(|s| s.name == name).and_then(|s| s.drain)
}

#[test]
fn each_era_fills_its_drains_shares_from_their_descriptions() {
    let launch = spells(Era::Launch);
    let classic = spells(Era::Classic);
    let retail = spells(Era::Retail);
    // 1999: a quarter taken at every level, 75 to 150 percent given back.
    for (name, want) in [
        ("Drain Health Other I", (0.25, 0.75)),
        ("Drain Health Other IV", (0.25, 1.2)),
        ("Drain Health Other VI", (0.25, 1.5)),
        ("Drain Stamina Other IV", (0.25, 1.2)),
        ("Drain Mana Other VI", (0.25, 1.5)),
    ] {
        assert_eq!(shares(&launch, name), Some(want), "1999: {name}");
    }
    // 2005 and End of Retail, as the wiki's Drain Health table: I gives back the most.
    for (era, all) in [("2005", &classic), ("End of Retail", &retail)] {
        for (name, want) in [
            ("Drain Health Other I", (0.25, 2.0)),
            ("Drain Health Other II", (0.25, 1.6)),
            ("Drain Health Other IV", (0.25, 1.0)),
            ("Drain Health Other VI", (0.4, 0.75)),
            ("Vitality Siphon", (0.5, 0.5)),
            ("Drain Stamina Other I", (0.1, 1.0)),
            ("Drain Stamina Other VI", (0.4, 1.0)),
            ("Drain Mana Other IV", (0.25, 1.0)),
            ("Essence Void", (0.5, 1.0)),
        ] {
            assert_eq!(shares(all, name), Some(want), "{era}: {name}");
        }
    }
    assert_eq!(
        shares(&retail, "Incantation of Drain Health Other"),
        Some((0.6, 0.35))
    );
    // Every drain of every era has its shares.
    for (era, all) in [
        ("1999", &launch),
        ("2005", &classic),
        ("End of Retail", &retail),
    ] {
        let missing: Vec<&str> = all
            .iter()
            .filter(|s| matches!(s.kind, SpellKind::Drain(_)) && s.drain.is_none())
            .map(|s| s.name.as_str())
            .collect();
        assert!(missing.is_empty(), "{era}: {missing:?}");
    }
}

#[test]
fn a_life_caster_knowing_every_drain_of_each_era_casts_drain_health_other_i() {
    for era in [Era::Launch, Era::Classic, Era::Retail] {
        let mut f = Fight::new(
            CombatSettings {
                weapon: Some("Ivory Wand".into()),
                rules: pyreal_automation::MonsterRules::new(vec![pyreal_automation::MonsterRule {
                    name: "Drudge Skulker".into(),
                    style: pyreal_automation::Style::Drain,
                    ..pyreal_automation::MonsterRule::default()
                }]),
                ..CombatSettings::default()
            },
            vec![monster(1, "Drudge Skulker", 5.0)],
        );
        // Harm left out: the era's creature-only Smite does more.
        f.field.spells = spells(era)
            .into_iter()
            .filter(|s| s.kind != SpellKind::Harm)
            .collect();
        f.field.monsters[0].max_health = Some(1000);
        for w in &mut f.field.weapons {
            w.held = w.name == "Ivory Wand";
        }
        let field = f.field.clone();
        let lines = f.handle.test(&field.monsters[0], &field, Some(&fighter()));
        assert!(
            lines.contains(
                &"It would be fought with Drain Health Other I from the Ivory Wand.".to_owned()
            ),
            "{era:?}: {lines:?}"
        );
    }
}
