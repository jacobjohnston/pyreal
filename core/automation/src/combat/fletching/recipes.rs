//! RynthAi's ammunition recipes and the choices made over them, as `AmmoRecipes.cs` has them.
//! Nothing here reads the world, so the whole table can be checked offline.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use super::data::ROWS;

/// The launcher a recipe's ammunition is for (RynthAi's `WeaponCategory`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    #[default]
    Bow,
    Crossbow,
    Atlatl,
}

impl Kind {
    /// The launcher's kind by the game's ammunition type it shoots (RynthAi's
    /// `MissileAmmo.CategoryOf`).
    #[must_use]
    pub const fn of_type(ammo_type: u32) -> Self {
        if ammo_type & (0x2 | 0x10 | 0x80) != 0 {
            Self::Crossbow
        } else if ammo_type & (0x4 | 0x20 | 0x100) != 0 {
            Self::Atlatl
        } else {
            Self::Bow
        }
    }

    /// The launcher's kind by its name, for one whose ammunition type is not known.
    #[must_use]
    pub fn of_name(name: &str) -> Self {
        let n = name.to_lowercase();
        if n.contains("crossbow") {
            Self::Crossbow
        } else if n.contains("atlatl") {
            Self::Atlatl
        } else {
            Self::Bow
        }
    }

    /// "arrow" for one, "arrows" for more (RynthAi's `AmmoNoun`).
    #[must_use]
    pub const fn noun(self, n: u32) -> &'static str {
        match (self, n == 1) {
            (Self::Crossbow, true) => "quarrel",
            (Self::Crossbow, false) => "quarrels",
            (Self::Atlatl, true) => "dart",
            (Self::Atlatl, false) => "darts",
            (Self::Bow, true) => "arrow",
            (Self::Bow, false) => "arrows",
        }
    }

    /// "Arrow", "Quarrel" or "Dart" (RynthAi's `GetCategoryLabel`).
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Bow => "Arrow",
            Self::Crossbow => "Quarrel",
            Self::Atlatl => "Dart",
        }
    }

    /// "1 arrow", "230 quarrels" (RynthAi's `AmmoText`).
    #[must_use]
    pub fn count(self, n: u32) -> String {
        format!("{n} {}", self.noun(n))
    }
}

/// One fletching combine. The head is used on the shaft.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recipe {
    pub head: &'static str,
    pub shaft: &'static str,
    pub output: &'static str,
    pub kind: Kind,
    /// The combine's difficulty, which is also the ammunition's quality. The retail data makes
    /// better ammunition harder.
    pub difficulty: u32,
    /// What is made or wielded first. The Prismatic family comes above everything else, then the
    /// difficulty.
    pub rank: u32,
    /// The kind of ammunition without the launcher's noun, "Deadly Prismatic" or "Plain".
    pub tier: String,
    head_key: String,
    shaft_key: String,
}

impl Recipe {
    fn new(
        head: &'static str,
        shaft: &'static str,
        output: &'static str,
        kind: Kind,
        d: u32,
    ) -> Self {
        let prismatic = output.to_lowercase().contains("prismatic");
        Self {
            head,
            shaft,
            output,
            kind,
            difficulty: d,
            rank: d + if prismatic { PRISMATIC_FIRST } else { 0 },
            tier: tier_of_output(output, kind),
            head_key: normalize(head),
            shaft_key: normalize(shaft),
        }
    }

    #[must_use]
    pub fn is_head(&self, name: &str) -> bool {
        normalize(name) == self.head_key
    }

    #[must_use]
    pub fn is_shaft(&self, name: &str) -> bool {
        normalize(name) == self.shaft_key
    }
}

/// The least chance worth a combine. A failed combine destroys the head and the shaft bundles
/// both, so this wants a skill about 73 over the difficulty.
pub const MIN_CHANCE: f64 = 0.90;

/// Added to a Prismatic recipe's rank, over the hardest difficulty.
const PRISMATIC_FIRST: u32 = 1000;

/// The setting's word for no kind pinned.
pub const HIGHEST: &str = "Highest available";

/// A combine's chance at `skill` against `difficulty`, as ACE's crafting works it out.
// The host's `exp` may differ from another host's in the last bit. That never moves a whole
// skill across the 90% line, which falls between 73 and 74 points over the difficulty, and this
// crate takes nothing from the shared math crate.
#[allow(clippy::disallowed_methods)]
#[must_use]
pub fn chance(skill: u32, difficulty: u32) -> f64 {
    1.0 - 1.0 / (1.0 + (0.03 * (f64::from(skill) - f64::from(difficulty))).exp())
}

/// The chance as a whole percent, as RynthAi's lines say it.
#[must_use]
pub fn percent(skill: u32, difficulty: u32) -> String {
    format!("{:.0}%", chance(skill, difficulty) * 100.0)
}

struct Index {
    all: Vec<Recipe>,
    /// Places in `all`, the best rank first, ties in the table's order.
    by_rank: Vec<usize>,
    output_rank: BTreeMap<(Kind, String), u32>,
    tiers: Vec<String>,
    /// Every head and shaft named, by its key.
    parts: std::collections::BTreeSet<String>,
}

static INDEX: LazyLock<Index> = LazyLock::new(|| {
    let all: Vec<Recipe> = ROWS
        .iter()
        .map(|(h, s, o, k, d)| Recipe::new(h, s, o, *k, *d))
        .collect();
    let mut by_rank: Vec<usize> = (0..all.len()).collect();
    by_rank.sort_by(|a, b| all[*b].rank.cmp(&all[*a].rank));
    let mut output_rank = BTreeMap::new();
    for r in &all {
        let have = output_rank
            .entry((r.kind, normalize(r.output)))
            .or_insert(0);
        if r.rank > *have {
            *have = r.rank;
        }
    }
    let mut tiers: Vec<String> = Vec::new();
    for i in &by_rank {
        let t = &all[*i].tier;
        if !tiers
            .iter()
            .any(|have| have.to_lowercase() == t.to_lowercase())
        {
            tiers.push(t.clone());
        }
    }
    let parts = all
        .iter()
        .flat_map(|r| [r.head_key.clone(), r.shaft_key.clone()])
        .collect();
    Index {
        parts,
        all,
        by_rank,
        output_rank,
        tiers,
    }
});

/// Every recipe, in the table's order.
#[must_use]
pub fn all() -> &'static [Recipe] {
    &INDEX.all
}

/// What the pack makes for `kind`. The first is the best recipe whose head and shaft are both
/// carried and that `skill` makes at [`MIN_CHANCE`] or better. The second is the best one passed
/// over for the skill, so the caller can say so. A `tier` other than the highest makes only that
/// kind, and an `only` that is not empty makes only the ammunition of that name.
#[must_use]
pub fn best_craftable<'a>(
    names: impl IntoIterator<Item = &'a str>,
    kind: Kind,
    skill: u32,
    tier: &str,
    only: &str,
) -> (Option<&'static Recipe>, Option<&'static Recipe>) {
    let pinned = !is_highest(tier);
    let only = normalize(only);
    let carried: std::collections::BTreeSet<String> = names
        .into_iter()
        .filter(|n| !n.is_empty())
        .map(normalize)
        .collect();
    let mut too_hard = None;
    for i in &INDEX.by_rank {
        let r = &INDEX.all[*i];
        if r.kind != kind || (pinned && !same_tier(&r.tier, tier)) {
            continue;
        }
        if !only.is_empty() && normalize(r.output) != only {
            continue;
        }
        if !carried.contains(&r.head_key) || !carried.contains(&r.shaft_key) {
            continue;
        }
        if chance(skill, r.difficulty) >= MIN_CHANCE {
            return (Some(r), too_hard);
        }
        too_hard.get_or_insert(r);
    }
    (None, too_hard)
}

/// No kind pinned. That is empty, or "Highest available", "highest", "best" or "auto".
#[must_use]
pub fn is_highest(tier: &str) -> bool {
    if tier.trim().is_empty() {
        return true;
    }
    matches!(
        normalize(tier).as_str(),
        "highestavailable" | "highest" | "best" | "auto"
    )
}

/// The kind of what a recipe makes. "Deadly Prismatic Arrow" for a bow is "Deadly Prismatic",
/// and a plain "Arrow" is "Plain".
#[must_use]
pub fn tier_of_output(output: &str, kind: Kind) -> String {
    let o = output.trim();
    let nouns: &[&str] = match kind {
        Kind::Crossbow => &["Quarrel", "Bolt"],
        Kind::Atlatl => &["Atlatl Dart", "Dart"],
        Kind::Bow => &["Arrow"],
    };
    for noun in nouns {
        let cut = o.len().saturating_sub(noun.len());
        if o.len() >= noun.len() && o.is_char_boundary(cut) && o[cut..].eq_ignore_ascii_case(noun) {
            let t = o[..cut].trim();
            return if t.is_empty() { "Plain" } else { t }.to_owned();
        }
    }
    o.to_owned()
}

/// Two kinds are the same whatever their case, spaces and dashes.
#[must_use]
pub fn same_tier(a: &str, b: &str) -> bool {
    normalize(a) == normalize(b)
}

/// Every kind of ammunition the recipes make, the best first.
#[must_use]
pub fn tiers() -> &'static [String] {
    &INDEX.tiers
}

/// The kind a setting or a typed word names. Empty for the highest, none for a kind not known.
#[must_use]
pub fn resolve_tier(typed: &str) -> Option<String> {
    if is_highest(typed) {
        return Some(String::new());
    }
    INDEX.tiers.iter().find(|t| same_tier(t, typed)).cloned()
}

/// About how much one combine makes, to plan a top-off. The shaft decides it. A wrapped bundle
/// makes 1000 and a plain one 100.
#[must_use]
pub fn estimated_yield(r: &Recipe) -> u32 {
    if r.shaft.to_lowercase().starts_with("wrapped") {
        1000
    } else {
        100
    }
}

/// An Infinite head is not used up by a combine. Only the shaft bundle is.
#[must_use]
pub fn head_is_infinite(r: &Recipe) -> bool {
    r.head.to_lowercase().starts_with("infinite")
}

/// The rank of finished ammunition on the recipes' scale, or 1 for ammunition no recipe makes, so
/// crafted ammunition comes before it. 0 for no name.
#[must_use]
pub fn output_rank(name: &str, kind: Kind) -> u32 {
    if name.is_empty() {
        return 0;
    }
    INDEX
        .output_rank
        .get(&(kind, normalize(name)))
        .copied()
        .unwrap_or(1)
}

/// Finished ammunition for `kind` by its name, and no head, shaft, bundle or charm. Only whole words
/// count, as Yarrow holds "arrow"; and a bolt of something is cloth.
#[must_use]
pub fn is_loose_ammo_name(name: &str, kind: Kind) -> bool {
    if name.is_empty() {
        return false;
    }
    let n = normalize(name);
    let parts = [
        "bundle",
        "wrapped",
        "arrowhead",
        "arrowshaft",
        "quarrelhead",
        "quarrelshaft",
        "darthead",
        "dartshaft",
        // A server's "Split Arrow Charm" is a switch.
        "charm",
    ];
    if parts.iter().any(|p| n.contains(p)) {
        return false;
    }
    let lower = name.to_lowercase();
    if lower.contains("bolt of ") {
        return false;
    }
    let words: &[&str] = match kind {
        Kind::Bow => &["arrow", "arrows"],
        Kind::Crossbow => &["quarrel", "quarrels", "bolt", "bolts"],
        Kind::Atlatl => &["dart", "darts"],
    };
    lower
        .split(|c: char| !c.is_alphanumeric())
        .any(|w| words.contains(&w))
}

/// Whether the crafter reads an item of this name. That is a head or shaft some recipe names,
/// or loose ammunition for any launcher. The client lists these for it.
#[must_use]
pub fn is_fletching_name(name: &str) -> bool {
    INDEX.parts.contains(&normalize(name))
        || [Kind::Bow, Kind::Crossbow, Kind::Atlatl]
            .into_iter()
            .any(|k| is_loose_ammo_name(name, k))
}

/// Letters and digits only, in lower case, so "Frog-Crotch" and "Frog Crotch" are the same.
#[must_use]
pub fn normalize(value: &str) -> String {
    value
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}
