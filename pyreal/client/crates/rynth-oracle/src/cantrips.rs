//! Which cantrip raises each attribute, vital and skill, and the levels it comes in. The pairing is
//! RynthOracle's; the names and the levels that exist come from the client's spell table.

use std::collections::HashMap;

/// Cantrip levels, weakest first: the first word of a cantrip's name.
const LEVELS: [&str; 5] = ["Minor", "Moderate", "Major", "Epic", "Legendary"];

/// One attribute, vital or skill and the cantrips that raise it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CantripRow {
    pub group: &'static str,
    pub stat: &'static str,
    /// The cantrip's name without its level.
    pub cantrip: &'static str,
    /// Each level the table has, with the whole name and the spell.
    pub levels: Vec<(&'static str, String, u32)>,
}

impl CantripRow {
    /// "Minor, Major, Epic".
    pub fn level_list(&self) -> String {
        let words: Vec<_> = self.levels.iter().map(|l| l.0).collect();
        words.join(", ")
    }

    /// The line a click prints.
    pub fn line(&self) -> String {
        let names: Vec<_> = self.levels.iter().map(|l| l.1.as_str()).collect();
        format!("{}: {}", self.stat, names.join(", "))
    }
}

/// A stat and its cantrips' names: the first is the usual one, any other is what a level goes by
/// instead.
type Pair = (&'static str, &'static [&'static str]);

const ATTRIBUTES: &[Pair] = &[
    ("Strength", &["Strength"]),
    ("Endurance", &["Endurance"]),
    ("Coordination", &["Coordination"]),
    ("Quickness", &["Quickness"]),
    ("Focus", &["Focus"]),
    ("Self", &["Willpower"]),
];
const VITALS: &[Pair] = &[
    ("Health regeneration", &["Health Gain"]),
    ("Stamina regeneration", &["Stamina Gain"]),
    ("Mana regeneration", &["Mana Gain"]),
];
const SKILLS: &[Pair] = &[
    ("Alchemy", &["Alchemical Prowess"]),
    ("Arcane Lore", &["Arcane Prowess"]),
    ("Armor Tinkering", &["Armor Tinkering Expertise"]),
    ("Assess Creature", &["Monster Attunement"]),
    ("Assess Person", &["Person Attunement"]),
    ("Cooking", &["Cooking Prowess"]),
    (
        "Creature Enchantment",
        &["Creature Enchantment Aptitude", "Creature Magic Aptitude"],
    ),
    ("Deception", &["Deception Prowess"]),
    ("Dirty Fighting", &["Dirty Fighting Prowess"]),
    ("Dual Wield", &["Dual Wield Aptitude"]),
    ("Finesse Weapons", &["Finesse Weapon Aptitude"]),
    ("Fletching", &["Fletching Prowess"]),
    ("Healing", &["Healing Prowess"]),
    ("Heavy Weapons", &["Heavy Weapon Aptitude"]),
    ("Item Enchantment", &["Item Enchantment Aptitude"]),
    ("Item Tinkering", &["Item Tinkering Expertise"]),
    ("Jump", &["Jumping Prowess"]),
    ("Leadership", &["Leadership"]),
    ("Life Magic", &["Life Magic Aptitude"]),
    ("Light Weapons", &["Light Weapon Aptitude"]),
    ("Lockpick", &["Lockpick Prowess"]),
    ("Loyalty", &["Fealty"]),
    ("Magic Defense", &["Magic Resistance"]),
    ("Magic Item Tinkering", &["Magic Item Tinkering Expertise"]),
    ("Mana Conversion", &["Mana Conversion Prowess"]),
    ("Melee Defense", &["Invulnerability"]),
    ("Missile Defense", &["Impregnability"]),
    ("Missile Weapons", &["Missile Weapon Aptitude"]),
    ("Recklessness", &["Recklessness Prowess"]),
    ("Run", &["Sprint"]),
    ("Salvaging", &["Salvaging Aptitude"]),
    ("Shield", &["Shield Aptitude"]),
    ("Sneak Attack", &["Sneak Attack Prowess"]),
    ("Summoning", &["Summoning Prowess"]),
    ("Two Handed Combat", &["Two Handed Combat Aptitude"]),
    ("Void Magic", &["Void Magic Aptitude"]),
    ("War Magic", &["War Magic Aptitude"]),
    ("Weapon Tinkering", &["Weapon Tinkering Expertise"]),
];

/// Every stat with a cantrip among `spells` (id and name). The lowest id of a name stands for it.
pub fn build<'a>(spells: impl Iterator<Item = (u32, &'a str)>) -> Vec<CantripRow> {
    let mut by_name: HashMap<String, u32> = HashMap::new();
    for (id, name) in spells {
        by_name
            .entry(name.to_lowercase())
            .and_modify(|have| *have = id.min(*have))
            .or_insert(id);
    }
    [
        ("Attributes", ATTRIBUTES),
        ("Vitals", VITALS),
        ("Skills", SKILLS),
    ]
    .into_iter()
    .flat_map(|(group, pairs)| pairs.iter().map(move |p| (group, p)))
    .map(|(group, (stat, names))| CantripRow {
        group,
        stat,
        cantrip: names[0],
        levels: LEVELS
            .into_iter()
            .filter_map(|level| {
                names.iter().find_map(|n| {
                    let full = format!("{level} {n}");
                    let id = *by_name.get(&full.to_lowercase())?;
                    Some((level, full, id))
                })
            })
            .collect(),
    })
    .filter(|r| !r.levels.is_empty())
    .collect()
}

/// Whether a row holds each word of a search.
pub fn matches(row: &CantripRow, terms: &[String]) -> bool {
    crate::matches_all(
        &format!(
            "{} {} {} {}",
            row.group,
            row.stat,
            row.cantrip,
            row.level_list()
        ),
        terms,
    )
}
