//! The weakness tables per era with each era's own spells from its dats: Auto-Combat casts the
//! element and the vulnerability Pyreal's table for the era says, and takes up the weapon.

use pyreal_assets::tables::SpellTable;
use pyreal_automation::sample_combat::{fighter, monster, Fight, AXE};
use pyreal_automation::weakness::{shipped, Weakness};
use pyreal_automation::{
    CombatSettings, CombatSpell, Command, Debuff, Monster, MonsterRule, MonsterRules, School,
    SpellKind, WeaponChoice,
};
use pyreal_plugin_api::combat::DamageType;
use pyreal_plugin_api::BotFeature;

use super::{read, store, Era};

fn spells(era: Era) -> Vec<CombatSpell> {
    let s = store(era);
    let table: SpellTable = read(&s, 0x0E00_000E);
    let ids: Vec<u32> = table.spells.keys().copied().collect();
    pyreal_plugin_host::automation::combat::combat_spells(&table, &ids)
}

fn name(era: Era) -> &'static str {
    match era {
        Era::Launch => "launch",
        Era::Classic => "infiltration",
        Era::Retail => "eor",
    }
}

fn creature(wcid: u32, name: &str) -> Monster {
    Monster {
        wcid: Some(wcid),
        ..monster(1, name, 5.0)
    }
}

fn tables(era: Era) -> Box<Weakness> {
    Box::new(Weakness {
        pyreal: shipped(name(era)),
        ..Weakness::default()
    })
}

/// A wand fighter of War Magic 330 against `m`, whose rule picks its damage and casts the
/// vulnerability and Imperil: the spells cast, in order, by kind.
fn casts(era: Era, m: Monster) -> Vec<SpellKind> {
    let all = spells(era);
    let mut f = Fight::new(
        CombatSettings {
            weapon: Some("Ivory Wand".into()),
            rules: MonsterRules::new(vec![MonsterRule {
                name: m.name.clone(),
                debuffs: vec![Debuff::Imperil, Debuff::Vulnerability],
                ..MonsterRule::default()
            }]),
            ..CombatSettings::default()
        },
        vec![m],
    );
    f.field.spells.clone_from(&all);
    f.character
        .skills
        .get_mut(&School::War.skill())
        .expect("war")
        .current = 330;
    // Bolts and debuffs alone: every spell of the era is known, the creatures' own Harm too.
    f.field
        .spells
        .retain(|s| !matches!(s.kind, SpellKind::Harm | SpellKind::Drain(_)));
    f.handle.set_weaknesses(tables(era));
    f.switch(BotFeature::Combat, true).expect("allowed");
    f.run(40);
    f.commands()
        .iter()
        .filter_map(|c| match c {
            Command::Cast { spell, .. } => all.iter().find(|s| s.id == *spell).map(|s| s.kind),
            _ => None,
        })
        .collect()
}

#[test]
fn each_eras_table_has_its_creatures_and_only_the_end_of_retail_resists_nether() {
    for era in [Era::Launch, Era::Classic, Era::Retail] {
        let t = shipped(name(era)).expect("a table");
        assert!(t.exact(Some(5710), "Flare").is_some(), "{era:?}");
        assert!(t.exact(Some(196), "Ice Golem").is_some(), "{era:?}");
        let nether_resisted = t
            .rows
            .iter()
            .any(|r| r.shares.spell(DamageType::Nether).is_some_and(|v| v != 1.0));
        assert_eq!(nether_resisted, era == Era::Retail, "{era:?}");
    }
}

#[test]
fn against_a_flare_each_era_casts_cold_and_its_cold_vulnerability_first() {
    for era in [Era::Launch, Era::Classic, Era::Retail] {
        let kinds = casts(era, creature(5710, "Flare"));
        assert_eq!(
            kinds.first(),
            Some(&SpellKind::Debuff(
                Debuff::Vulnerability,
                Some(DamageType::Cold)
            )),
            "{era:?}: {kinds:?}"
        );
        assert!(
            kinds
                .iter()
                .any(|k| matches!(k, SpellKind::Attack(_, DamageType::Cold))),
            "{era:?}: {kinds:?}"
        );
        assert!(
            !kinds
                .iter()
                .any(|k| matches!(k, SpellKind::Attack(_, t) if *t != DamageType::Cold)),
            "{era:?}: {kinds:?}"
        );
    }
}

#[test]
fn against_an_ice_golem_each_era_takes_up_the_fire_axe_and_test_says_why() {
    for era in [Era::Launch, Era::Classic, Era::Retail] {
        let mut f = Fight::new(
            CombatSettings {
                rules: MonsterRules::new(vec![MonsterRule {
                    name: "Ice Golem".into(),
                    weapon: WeaponChoice::Auto,
                    ..MonsterRule::default()
                }]),
                ..CombatSettings::default()
            },
            vec![creature(196, "Ice Golem")],
        );
        f.field.spells = spells(era);
        f.handle.set_weaknesses(tables(era));
        let field = f.field.clone();
        let lines = f.handle.test(&field.monsters[0], &field, Some(&fighter()));
        assert!(
            lines
                .iter()
                .any(|l| l == "The weakness table: Weak to fire."),
            "{era:?}: {lines:?}"
        );
        f.switch(BotFeature::Combat, true).expect("allowed");
        f.run(10);
        assert_eq!(f.commands().first(), Some(&Command::Wield(AXE)), "{era:?}");
    }
}
