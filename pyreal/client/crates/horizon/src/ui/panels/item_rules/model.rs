//! What the Items window decides without drawing: each weapon's group, the consumable kinds and
//! their names, what Remove Missing and Add From Pack change, and a row moved within its group.

use std::collections::BTreeMap;

use super::{Carried, CarriedKind};

/// The consumable kinds in the order the type list offers them, with the name each shows; the
/// key is what the character's file keeps.
pub const KINDS: [(&str, &str); 9] = [
    ("kit", "Healing Kit"),
    ("health", "Health Potion"),
    ("stamina", "Stamina Potion"),
    ("mana", "Mana Potion"),
    ("stone", "Mana Stone"),
    ("charge", "Mana Charge"),
    ("pet", "Pet Essence"),
    ("lockpick", "Lockpick"),
    ("general", "General"),
];

/// The kinds Auto-Heal uses first, where the pack holds them.
pub const HEALS: [&str; 4] = ["kit", "health", "stamina", "mana"];

/// The name a kind shows; one this version does not know shows as it is kept.
#[must_use]
pub fn kind_name(key: &str) -> &str {
    KINDS
        .iter()
        .find(|(k, _)| *k == key)
        .map_or(key, |(_, n)| n)
}

/// What a row of each kind does in Pyreal, in a line.
#[must_use]
pub fn kind_says(key: &str) -> &'static str {
    match key {
        "kit" | "health" | "stamina" | "mana" => {
            "Auto-Heal uses it first, where the pack holds it."
        }
        "stone" | "charge" => "Recharge Items refills worn gear from it.",
        "pet" => "Auto-Combat summons combat pets from it.",
        "lockpick" => {
            "Auto-Unlock Doors and Loot Nearby Chests can use any lockpick in your packs, including unlisted lockpicks."
        }
        _ => "Kept for RynthAi; nothing in Pyreal uses it.",
    }
}

/// The groups the weapons list is shown in, RynthAi's kinds as Pyreal reads the item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Group {
    Melee,
    Missile,
    Thrown,
    Caster,
    Shield,
    /// Listed and carried no more.
    Missing,
}

impl Group {
    pub const ALL: [Self; 6] = [
        Self::Melee,
        Self::Missile,
        Self::Thrown,
        Self::Caster,
        Self::Shield,
        Self::Missing,
    ];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Melee => "Melee",
            Self::Missile => "Missile",
            Self::Thrown => "Thrown",
            Self::Caster => "Wands and casters",
            Self::Shield => "Shields",
            Self::Missing => "Not carried",
        }
    }
}

/// The carried item of this name, any case.
#[must_use]
pub fn carried<'c>(all: &'c [Carried], name: &str) -> Option<&'c Carried> {
    let name = name.trim();
    all.iter().find(|c| c.name.eq_ignore_ascii_case(name))
}

/// The group a listed name is shown in.
#[must_use]
pub fn group_of(all: &[Carried], name: &str) -> Group {
    match carried(all, name).map(|c| c.kind) {
        Some(CarriedKind::Melee) => Group::Melee,
        Some(CarriedKind::Missile) => Group::Missile,
        Some(CarriedKind::Thrown) => Group::Thrown,
        Some(CarriedKind::Caster) => Group::Caster,
        Some(CarriedKind::Shield) => Group::Shield,
        Some(CarriedKind::Essence) | None => Group::Missing,
    }
}

/// The list with the row at `at` swapped with the next one up (or down) in its group; `None`
/// when it is the first (or last) of its group.
#[must_use]
pub fn moved(list: &[String], all: &[Carried], at: usize, up: bool) -> Option<Vec<String>> {
    let group = group_of(all, list.get(at)?);
    let same = |i: &usize| group_of(all, &list[*i]) == group;
    let other = if up {
        (0..at).rev().find(same)?
    } else {
        (at + 1..list.len()).find(same)?
    };
    let mut out = list.to_vec();
    out.swap(at, other);
    Some(out)
}

/// Whether the pack, the side packs or the worn items hold an item of this name.
#[must_use]
pub fn in_pack(names: &[String], name: &str) -> bool {
    let name = name.trim();
    names.iter().any(|n| n.eq_ignore_ascii_case(name))
}

/// Whether `name` is a pet essence's, as RynthAi's `IsPetEssenceName`. It ends in "Essence" (or
/// Conquest's "Essense"), or in "Essence (50)" with its level. "Essence of ..." is none.
#[must_use]
pub fn is_essence_name(name: &str) -> bool {
    let mut n = name.trim();
    if let Some(open) = n.strip_suffix(')').and_then(|m| m.rfind(" (")) {
        if n[open + 2..n.len() - 1].parse::<i64>().is_ok() {
            n = n[..open].trim_end();
        }
    }
    let lower = n.to_ascii_lowercase();
    (lower.ends_with(" essence") || lower.ends_with(" essense")) && !lower.starts_with("scroll of ")
}

/// A consumable's kind as its name says it, as RynthAi's Add Selected Consumable guesses it.
#[must_use]
pub fn kind_of_name(name: &str) -> &'static str {
    let n = name.to_lowercase();
    if is_essence_name(name) {
        "pet"
    } else if n.contains("lockpick") {
        "lockpick"
    } else if n.contains("mana stone") {
        "stone"
    } else if n.contains("mana charge") {
        "charge"
    } else if n.contains("kit") {
        "kit"
    } else if n.contains("mana") {
        "mana"
    } else if n.contains("stamina") {
        "stamina"
    } else if n.contains("health") || n.contains("healing") {
        "health"
    } else {
        "general"
    }
}

/// A healing kit, a lockpick or a pet essence: what Add From Pack takes from the pack.
#[must_use]
pub fn pack_takes(name: &str) -> bool {
    matches!(kind_of_name(name), "kit" | "lockpick" | "pet")
}

/// The lists after Remove Missing: weapons no longer carried and consumables the pack no longer
/// holds are dropped.
#[must_use]
pub fn without_missing(
    weapons: &[String],
    consumables: &[(String, String)],
    all: &[Carried],
    pack: &[String],
) -> (Vec<String>, Vec<(String, String)>) {
    let weapons = weapons
        .iter()
        .filter(|w| carried(all, w).is_some())
        .cloned()
        .collect();
    let consumables = consumables
        .iter()
        .filter(|(n, _)| in_pack(pack, n) || carried(all, n).is_some())
        .cloned()
        .collect();
    (weapons, consumables)
}

/// The lists after Add From Pack: each weapon carried (the one wielded first), healing kit,
/// lockpick and pet essence not listed yet, at the end, with the names in `unusable` left out and
/// said with why, as "Axe (needs level 80)".
#[must_use]
pub fn with_pack(
    weapons: &[String],
    consumables: &[(String, String)],
    all: &[Carried],
    pack: &[String],
    unusable: &BTreeMap<String, String>,
) -> (Vec<String>, Vec<(String, String)>, Vec<String>) {
    let mut left_out: Vec<String> = Vec::new();
    let mut usable = |n: &str| {
        let Some(why) = unusable.get(&n.trim().to_lowercase()) else {
            return true;
        };
        let line = format!("{} ({})", n.trim(), needs(why));
        if !left_out.contains(&line) {
            left_out.push(line);
        }
        false
    };
    let mut w = weapons.to_vec();
    let mut held: Vec<&Carried> = all
        .iter()
        .filter(|c| {
            matches!(
                c.kind,
                CarriedKind::Melee
                    | CarriedKind::Missile
                    | CarriedKind::Thrown
                    | CarriedKind::Caster
            )
        })
        .collect();
    held.sort_by_key(|c| !c.held);
    for c in held {
        if !in_pack(&w, &c.name) && usable(&c.name) {
            w.push(c.name.clone());
        }
    }
    let mut out = consumables.to_vec();
    let listed = |out: &[(String, String)], n: &str| {
        out.iter().any(|(o, _)| o.eq_ignore_ascii_case(n.trim()))
    };
    for c in all.iter().filter(|c| c.kind == CarriedKind::Essence) {
        if !listed(&out, &c.name) && usable(&c.name) {
            out.push((c.name.clone(), "pet".to_owned()));
        }
    }
    for n in pack {
        if pack_takes(n) && !listed(&out, n) && carried(all, n).is_none() && usable(n) {
            out.push((n.clone(), kind_of_name(n).to_owned()));
        }
    }
    (w, out, left_out)
}

/// "needs level 80" of "it needs level 80.".
fn needs(why: &str) -> &str {
    let why = why.trim().trim_end_matches('.');
    why.strip_prefix("it ").unwrap_or(why)
}

/// What Add From Pack says it did: how many it added, and the names it left out with why.
#[must_use]
pub fn from_pack_said(added: usize, left_out: &[String]) -> String {
    let added = match added {
        0 => "Nothing more in the packs to add.".to_owned(),
        1 => "Added 1 item from the packs.".to_owned(),
        n => format!("Added {n} items from the packs."),
    };
    match left_out.len() {
        0 => added,
        n => {
            let shown = left_out
                .iter()
                .take(8)
                .cloned()
                .collect::<Vec<_>>()
                .join(", ");
            let more = if n > 8 { " and more" } else { "" };
            let s = if n == 1 { "" } else { "s" };
            format!("{added} Skipped {n} unusable item{s}: {shown}{more}.")
        }
    }
}
