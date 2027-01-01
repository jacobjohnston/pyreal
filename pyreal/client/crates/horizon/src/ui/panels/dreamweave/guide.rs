//! DreamWeave's Ability Guide, ported from RynthSuite's RynthDreamWeave (RynthServers 2026.12.12.1,
//! `AbilityGuideModel.cs` and `AbilityGuide.<Class>.cs`): what every class ability does by rank,
//! and how its affinity skill changes it. The numbers are the DreamWeave server's default tunables
//! as of 2026-11-28, and its wiki's patch notes to 2026-12-24 where an entry says so; a server that
//! tunes them differs.
//!
//! Affinity: an ability's own rank bonus is multiplied by 1 + skill / 100 x 0.09 (Trained) or
//! x 0.14 (Specialized), on the skill's buffed value; an untrained skill is x1. Rows that depart
//! from it say so with their own [`Calc`].

mod archer_rogue;
mod archmage_void;
mod blood_spellsword;
mod vanguard_berserker;

use std::sync::LazyLock;

/// The classes, in the guide's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Class {
    Archer,
    Rogue,
    Vanguard,
    Berserker,
    Archmage,
    VoidSummon,
    BloodMage,
    Spellsword,
}

/// Every class, in order.
pub const CLASSES: [Class; 8] = [
    Class::Archer,
    Class::Rogue,
    Class::Vanguard,
    Class::Berserker,
    Class::Archmage,
    Class::VoidSummon,
    Class::BloodMage,
    Class::Spellsword,
];

impl Class {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Archer => "Archer",
            Self::Rogue => "Rogue",
            Self::Vanguard => "Vanguard",
            Self::Berserker => "Berserker",
            Self::Archmage => "Archmage",
            Self::VoidSummon => "Void / Summon",
            Self::BloodMage => "Blood Mage",
            Self::Spellsword => "Spellsword",
        }
    }
}

/// An affinity skill's standing: its buffed value and whether it is Specialized (0: none, x1).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Affinity {
    pub skill: f64,
    pub specialized: bool,
}

impl Affinity {
    pub const NONE: Self = Self {
        skill: 0.0,
        specialized: false,
    };
    pub const RATE_TRAINED: f64 = 0.09;
    pub const RATE_SPECIALIZED: f64 = 0.14;

    #[must_use]
    pub const fn new(skill: f64, specialized: bool) -> Self {
        Self { skill, specialized }
    }

    /// A skill reading: an affinity only when Trained or Specialized.
    #[must_use]
    pub fn of(value: i64, trained: bool, specialized: bool) -> Self {
        #[allow(clippy::cast_precision_loss)]
        if trained || specialized {
            Self::new(value.max(0) as f64, specialized)
        } else {
            Self::NONE
        }
    }

    #[must_use]
    pub const fn rate(self) -> f64 {
        if self.specialized {
            Self::RATE_SPECIALIZED
        } else {
            Self::RATE_TRAINED
        }
    }

    /// The shared multiplier: 1 + skill / 100 x rate; exactly 1 with no skill.
    #[must_use]
    pub fn m(self) -> f64 {
        if self.skill <= 0.0 {
            1.0
        } else {
            1.0 + self.skill / 100.0 * self.rate()
        }
    }
}

/// How a row's value comes from its rank and the skill.
#[derive(Debug, Clone, Copy)]
pub enum Calc {
    /// The skill changes nothing.
    Fixed,
    /// Value x M.
    Mult,
    /// A proc chance: what the skill adds is capped at this many points.
    AddCap(f64),
    /// The multiplier itself is capped.
    MultMax(f64),
    /// The skill multiplies it and the total is capped.
    Capped(f64),
    /// Anything else, over the rank and the skill.
    Custom(fn(u32, Affinity) -> f64),
}

/// One line of an ability's effect, a value for each rank.
#[derive(Debug, Clone)]
pub struct Row {
    pub label: &'static str,
    /// "%", "x", "s", "m" or "" for a count.
    pub unit: &'static str,
    by_rank: &'static [f64],
    calc: Calc,
    pub scales: bool,
    /// The skill that scales it when it is not the ability's own.
    pub skill: Option<&'static str>,
}

/// The value for a 1-based rank from a list; a rank past either end takes that end.
#[must_use]
pub fn pick(by_rank: &[f64], rank: u32) -> f64 {
    let i = usize::try_from(rank).unwrap_or(usize::MAX).max(1);
    by_rank[i.min(by_rank.len()) - 1]
}

impl Row {
    const fn new(
        label: &'static str,
        unit: &'static str,
        by_rank: &'static [f64],
        calc: Calc,
    ) -> Self {
        Self {
            label,
            unit,
            by_rank,
            calc,
            scales: !matches!(calc, Calc::Fixed),
            skill: None,
        }
    }

    /// The value at `rank` with the skill's standing.
    #[must_use]
    pub fn at(&self, rank: u32, a: Affinity) -> f64 {
        let v = || pick(self.by_rank, rank);
        match self.calc {
            Calc::Fixed => v(),
            Calc::Mult => v() * a.m(),
            Calc::AddCap(cap) => v() + (v() * (a.m() - 1.0)).min(cap),
            Calc::MultMax(max) => v() * a.m().min(max),
            Calc::Capped(total) => (v() * a.m()).min(total),
            Calc::Custom(f) => f(rank, a),
        }
    }

    /// The value at `rank` with no skill.
    #[must_use]
    pub fn base(&self, rank: u32) -> f64 {
        self.at(rank, Affinity::NONE)
    }

    /// The value and its unit: "9%", "12 s", "1.5x", "100".
    #[must_use]
    pub fn text(&self, v: f64) -> String {
        let n = num(v);
        match self.unit {
            "" => n,
            "%" | "x" => n + self.unit,
            u => format!("{n} {u}"),
        }
    }

    /// The same row, scaled by `skill` rather than the ability's own.
    #[must_use]
    pub const fn with_skill(mut self, skill: &'static str) -> Self {
        self.skill = Some(skill);
        self
    }
}

/// At most two decimals, none when whole: "9", "10.62".
#[must_use]
pub fn num(v: f64) -> String {
    let s = format!("{v:.2}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" {
        "0".to_owned()
    } else {
        s.to_owned()
    }
}

/// "9% to 10.62%": the value with no skill, then with it.
#[must_use]
pub fn pair(row: &Row, base: f64, with: f64) -> String {
    format!("{} to {}", row.text(base), row.text(with))
}

/// A number the skill does not change.
#[must_use]
pub const fn fixed(label: &'static str, unit: &'static str, by_rank: &'static [f64]) -> Row {
    Row::new(label, unit, by_rank, Calc::Fixed)
}

/// The skill multiplies it: the common case.
#[must_use]
pub const fn mult(label: &'static str, unit: &'static str, by_rank: &'static [f64]) -> Row {
    Row::new(label, unit, by_rank, Calc::Mult)
}

/// A proc chance whose skill gain is capped at `cap` points.
#[must_use]
pub const fn add_cap(
    label: &'static str,
    unit: &'static str,
    cap: f64,
    by_rank: &'static [f64],
) -> Row {
    Row::new(label, unit, by_rank, Calc::AddCap(cap))
}

/// The multiplier is capped at `max`.
#[must_use]
pub const fn mult_max(
    label: &'static str,
    unit: &'static str,
    max: f64,
    by_rank: &'static [f64],
) -> Row {
    Row::new(label, unit, by_rank, Calc::MultMax(max))
}

/// The skill multiplies it and the total is capped at `total`.
#[must_use]
pub const fn capped(
    label: &'static str,
    unit: &'static str,
    total: f64,
    by_rank: &'static [f64],
) -> Row {
    Row::new(label, unit, by_rank, Calc::Capped(total))
}

/// A formula over the rank and the skill.
#[must_use]
pub const fn custom(
    label: &'static str,
    unit: &'static str,
    scales: bool,
    f: fn(u32, Affinity) -> f64,
) -> Row {
    let mut r = Row::new(label, unit, &[0.0], Calc::Custom(f));
    r.scales = scales;
    r
}

/// One class ability: where it sits, what it costs, what it does, and its numbers by rank.
#[derive(Debug, Clone)]
pub struct Ability {
    pub name: &'static str,
    pub class: Class,
    pub tier: u32,
    pub max_rank: u32,
    /// One price for every rank, or one a rank.
    pub cost: &'static [u32],
    /// The affinity skill, if any.
    pub skill: Option<&'static str>,
    pub summary: &'static str,
    pub rows: Vec<Row>,
    pub notes: &'static [&'static str],
}

impl Ability {
    /// What every rank costs together.
    #[must_use]
    pub fn total_cost(&self) -> u32 {
        (0..self.max_rank)
            .map(|i| {
                let i = usize::try_from(i).unwrap_or(0);
                self.cost[i.min(self.cost.len() - 1)]
            })
            .sum()
    }

    /// "1 point each", "2 points each", "3 points" (one rank), or "1/2/3 points".
    #[must_use]
    pub fn cost_text(&self) -> String {
        let same = self.cost.iter().all(|c| *c == self.cost[0]);
        let n = if same {
            self.cost[0].to_string()
        } else {
            self.cost
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("/")
        };
        let word = if same && self.cost[0] == 1 {
            " point"
        } else {
            " points"
        };
        let each = if same && self.max_rank > 1 {
            " each"
        } else {
            ""
        };
        format!("{n}{word}{each}")
    }

    /// The skills it reads: its own, then any a row names, each once.
    #[must_use]
    pub fn skills(&self) -> Vec<&'static str> {
        let mut out: Vec<&'static str> = Vec::new();
        for s in self
            .skill
            .into_iter()
            .chain(self.rows.iter().filter_map(|r| r.skill))
        {
            if !out.iter().any(|o| o.eq_ignore_ascii_case(s)) {
                out.push(s);
            }
        }
        out
    }

    /// Whether `needle` is in its name, summary, skill or a row's label (case ignored).
    #[must_use]
    pub fn matches(&self, needle: &str) -> bool {
        let n = needle.trim().to_lowercase();
        n.is_empty()
            || [self.name, self.summary, self.skill.unwrap_or("")]
                .iter()
                .chain(self.rows.iter().map(|r| &r.label))
                .any(|t| t.to_lowercase().contains(&n))
    }
}

/// A name as letters alone, lower case: how a skill or an ability is found by name.
#[must_use]
pub fn key(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphabetic())
        .flat_map(char::to_lowercase)
        .collect()
}

static ALL: LazyLock<Vec<Ability>> = LazyLock::new(|| {
    let mut all: Vec<Ability> = [
        archer_rogue::archer(),
        archer_rogue::rogue(),
        vanguard_berserker::vanguard(),
        vanguard_berserker::berserker(),
        archmage_void::archmage(),
        archmage_void::void_summon(),
        blood_spellsword::blood_mage(),
        blood_spellsword::spellsword(),
    ]
    .into_iter()
    .flatten()
    .collect();
    all.sort_by(|a, b| (a.class, a.tier, a.name).cmp(&(b.class, b.tier, b.name)));
    all
});

/// Every class ability, by class, then tier, then name.
#[must_use]
pub fn all() -> &'static [Ability] {
    &ALL
}

/// The guide's ability whose name matches a server catalog entry's display name, or else its
/// command name (Elemental Proficiency's command is another ability's display name).
#[must_use]
pub fn find(display: &str, command: &str) -> Option<usize> {
    let by = |want: String| all().iter().position(|a| key(a.name) == want);
    by(key(display)).or_else(|| by(key(command)))
}

/// What each tier needs, under its heading.
#[must_use]
pub const fn tier_text(tier: u32) -> &'static str {
    match tier {
        1 => "Tier 1 (open)",
        2 => "Tier 2 (3 points earned, 5 spent in the class)",
        _ => "Tier 3 (8 points earned, 15 spent in the class)",
    }
}

/// The rule the page states at its top.
pub const RULE: &str = "Each class ability has a skill that makes it stronger: its own bonus is multiplied by 1 + (your skill / 100 x 0.09 if Trained, or x 0.14 if Specialized). An untrained skill adds nothing.";

/// Where the numbers come from, at the page's foot.
pub const SOURCE: &str = "These are DreamWeave's default numbers from its class ability code (the server snapshot of 2026-11-28, with corrections from its code of 2026-12-28), with its patch notes to 2026-12-24 where an entry says so. If the server changes an ability or tunes a number, it differs from this page. Every ability here works against monsters only, never other players.";

/// The generated passive abilities (Training bundles, Enhanced stats, Ratings).
pub const PASSIVES: [&str; 3] = [
    "Training bundles (Tier 1 of each class, 1 point per rank): +10, then +25, then +50 at ranks 1-3 to EACH skill in the bundle (the value at that rank, not cumulative). Archer: Fletching, Assess Creature, Run, Missile Defense. Rogue: Lockpick, Alchemy, Sneak Attack, Deception. Vanguard: Armor Tinkering, Shield, Assess Person. Berserker: Dual Wield, Recklessness, Weapon Tinkering, Salvaging. Archmage: Mana Conversion, Arcane Lore, Magic Item Tinkering. Void / Summon: Loyalty, Leadership. Blood Mage: Healing, Creature Enchantment, Cooking. Spellsword: Item Enchantment, Dirty Fighting, Jump, Item Tinkering. These raise the very skills the affinities above read.",
    "Enhanced skills, attributes and vitals (1 point per rank): +10, then +25, then +50 to one skill, attribute or maximum vital. It is a base-value increase: it counts toward wield requirements, and an attribute cascades into the skills and vitals it governs. Offered per class - Archer: Missile Weapons (T1), Coordination (T2). Rogue: Finesse Weapons (T1), Quickness (T2), Melee Defense (T2). Vanguard: Heavy Weapons (T1), Endurance (T2), Health (T3). Berserker: Two-Handed Combat (T1), Strength (T2). Archmage: War Magic (T1), Mana (T1), Focus (T2), Magic Defense (T2). Void / Summon: Void Magic (T1), Self (T2), Summoning (T2). Blood Mage: Life Magic (T1). Spellsword: Light Weapons (T1).",
    "Ratings (1 point per rank): +3, then +6, then +10 to a rating pool, the same pool gear and luminance auras feed. Crit Rating (Archer T3), Crit Damage Rating (Rogue T3), Crit Resist Rating (Vanguard T2), Damage Resist Rating (Vanguard T3), Damage Rating (Berserker T3), Heal Boost Rating (Blood Mage T2). Damage Rating also adds 30/60/100% of your total Critical Damage Rating to your Damage Rating. Crit Resist Rating also adds 30/60/100% of your total Crit Resist Rating to your Damage Resist Rating. Damage Resist Rating also raises Thorns damage by 0.5/1/1.5% per point of your Damage Resist Rating. Heal Boost Rating (healing you receive is stronger) also adds +1/+4/+10 Damage Rating. Ratings are not scaled by any skill. The game's character panel does not show Crit Rating, Crit Resist Rating or Heal Boost Rating, but they work.",
];

#[cfg(test)]
mod tests;
