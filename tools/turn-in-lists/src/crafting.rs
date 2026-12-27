//! The crafting lists, `crafting-<era>.tsv`: what type of crafting each item is used in, by that
//! era's recipes.
//!
//! A recipe counts when it uses up at least one of its two items and makes something of another
//! name. The item used up gets a line, and so does a tool that is not. Left out: what only changes
//! an item (salvage, dyes, stamps), since its own text says what it does; a stone or tool that
//! alters or reverts a weapon or armor, on the weapon's side; and a partner that works with
//! [`ANYTHING`] items or more, on theirs.
//!
//! A line is `<wcid>\t<item name>\t<type>|...`. The type is the recipe's skill. It is [`PLAIN`]
//! for an item whose recipes take no skill or one that is no craft, such as a weapon's; and a
//! recipe with such an item is of no type for the other either, so the piece of a skill puzzle is
//! not said to be for cooking.

use std::collections::{BTreeMap, BTreeSet};

use empyrean_content::models::world::{CookBook, Recipe, Weenie};
use empyrean_content::pack::{Pack, TableId};

use crate::{int, name, string, ITEM_TYPE};

const LONG_DESC: u16 = 16;
/// `ItemType`: weapons, armor, clothing, jewelry and casters.
const GEAR: i32 = 0x1 | 0x2 | 0x4 | 0x8 | 0x100 | 0x8000 | 0x1_0000;
const CRAFT_TOOL: u32 = 44;
const ANYTHING: usize = 100;
const PLAIN: &str = "crafting";
const TINKERING: &str = "tinkering";

/// The type of crafting a skill is.
const fn craft(skill: u32) -> Option<&'static str> {
    Some(match skill {
        18 => "item tinkering",
        28 => "weapon tinkering",
        29 => "armor tinkering",
        30 => "magic item tinkering",
        37 => "fletching",
        38 => "alchemy",
        39 => "cooking",
        _ => return None,
    })
}

/// The types of the skills in `uses`, more than one tinkering as one.
fn types(uses: &[(u32, u32)], plain: &BTreeSet<u32>) -> String {
    let mut found: BTreeSet<&str> = uses
        .iter()
        .filter(|(other, _)| !plain.contains(other))
        .filter_map(|&(_, skill)| craft(skill))
        .collect();
    if found.iter().filter(|t| t.ends_with(TINKERING)).count() > 1 {
        found.retain(|t| !t.ends_with(TINKERING));
        found.insert(TINKERING);
    }
    if found.is_empty() {
        found.insert(PLAIN);
    }
    found.into_iter().collect::<Vec<_>>().join("|")
}

/// The lines of an era's list, and how many there are.
pub fn lines(pack: &Pack, weenies: &BTreeMap<u32, Weenie>) -> Result<(String, usize), String> {
    let recipes: BTreeMap<u32, Recipe> = pack
        .all::<Recipe>(TableId::RECIPE)
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|(_, r)| (r.id, r))
        .collect();
    let real = |id: u32| {
        weenies.get(&id).is_some_and(|w| {
            name(w).is_some_and(|n| n != "Name Me Please" && !n.starts_with("Template"))
                && !string(w, LONG_DESC).is_some_and(|d| d.contains("placeholder"))
        })
    };
    let gear = |w: &Weenie| {
        w.r#type as u32 != CRAFT_TOOL && int(w, ITEM_TYPE).is_some_and(|t| t & GEAR != 0)
    };
    let mut found = Vec::new();
    let mut partners: BTreeMap<u32, BTreeSet<u32>> = BTreeMap::new();
    for (_, books) in pack
        .all::<Vec<CookBook>>(TableId::COOK_BOOK)
        .map_err(|e| e.to_string())?
    {
        for b in books {
            let Some(r) = recipes.get(&b.recipe_id) else {
                continue;
            };
            let (source, target, product) = (b.source_wcid, b.target_wcid, r.success_wcid);
            if ![source, target, product].into_iter().all(real)
                || [source, target]
                    .iter()
                    .any(|i| name(&weenies[i]) == name(&weenies[&product]))
                || r.success_destroy_target_chance <= 0.0
                || r.success_destroy_source_chance <= 0.0 && gear(&weenies[&target])
            {
                continue;
            }
            found.push((source, target, r.skill));
            partners.entry(source).or_default().insert(target);
        }
    }
    // Each item's uses: the other item and the skill.
    let mut uses: BTreeMap<u32, Vec<(u32, u32)>> = BTreeMap::new();
    for (source, target, skill) in found {
        if partners[&source].len() < ANYTHING {
            uses.entry(target).or_default().push((source, skill));
        }
        uses.entry(source).or_default().push((target, skill));
    }
    let plain: BTreeSet<u32> = uses
        .iter()
        .filter(|(_, uses)| uses.iter().any(|&(_, s)| s != 0 && craft(s).is_none()))
        .map(|(&id, _)| id)
        .collect();
    let mut out = String::new();
    for (id, their) in &uses {
        let types = if plain.contains(id) {
            PLAIN.to_owned()
        } else {
            types(their, &plain)
        };
        out += &format!(
            "{id}\t{}\t{types}\n",
            name(&weenies[id]).unwrap_or_default()
        );
    }
    Ok((out, uses.len()))
}
