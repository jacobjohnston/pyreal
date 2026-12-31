//! Augmentations bought with experience and luminance auras: which are done, what the next costs
//! and how much luminance has gone in.

use std::sync::LazyLock;

use crate::csv;
use crate::flags::FlagStore;

/// All luminance auras maxed, in Oracle of Dereth's figure.
pub const TOTAL_LUMINANCE: i64 = 19_000_000;

const INNATE_ATTRIBUTES: [i32; 6] = [218, 219, 220, 221, 222, 223];
const INNATE_RESISTANCES: [i32; 7] = [240, 241, 242, 243, 244, 245, 246];
/// Aura of the World.
const ALL_SKILLS: i32 = 365;
/// Aura of Specialization.
const SPECIALIZATION: i32 = 344;

/// A character's number by its property, 0 when it has none.
pub type Props<'a> = &'a dyn Fn(u32) -> i32;

/// A row of the augmentation list. `id` is the property that counts it, or one of Oracle of
/// Dereth's markers: 0 a heading, -1 innate attributes, -2 innate resistances, -3 Asheron's Lesser
/// Benediction, -4 to -8 the luminance seers, -333 to -336 the Falatacot and Dericost auras.
#[derive(Debug, Clone, Default)]
pub struct Augmentation {
    pub name: String,
    pub category: String,
    pub id: i32,
    pub effect: String,
    pub cost: String,
    pub times_total: i32,
    pub flag: String,
    pub url: String,
    pub hint: String,
}

impl Augmentation {
    pub fn is_heading(&self) -> bool {
        self.id == 0
    }

    pub fn is_xp(&self) -> bool {
        self.category == "XP"
    }

    /// Asheron's Lesser Benediction is an item, which no property counts.
    pub fn is_unknown(&self) -> bool {
        self.id == -3
    }

    fn is_seer(&self) -> bool {
        (-8..=-4).contains(&self.id)
    }

    fn is_lum_specialization(&self) -> bool {
        (-336..=-333).contains(&self.id)
    }

    /// The seers and the Falatacot and Dericost auras need a quest solved first.
    fn quest_done(&self, flags: &FlagStore) -> bool {
        flags.get(&self.flag).is_some_and(|f| f.solves > 0)
    }

    pub fn times(&self, prop: Props, flags: &FlagStore) -> i32 {
        if !self.flag.is_empty() && !self.quest_done(flags) {
            return 0;
        }
        let sum = |ids: &[i32]| ids.iter().map(|id| prop(id.unsigned_abs())).sum();
        match self.id {
            -1 => sum(&INNATE_ATTRIBUTES),
            -2 => sum(&INNATE_RESISTANCES),
            _ if self.is_lum_specialization() => (prop(self.id.unsigned_abs()) - 5).max(0),
            id if id <= 0 => 0,
            id => prop(id.unsigned_abs()).min(self.times_total),
        }
    }

    pub fn is_complete(&self, prop: Props, flags: &FlagStore) -> bool {
        if self.times_total == 0 {
            return false;
        }
        let sum = |ids: &[i32]| ids.iter().map(|id| prop(id.unsigned_abs())).sum::<i32>();
        if INNATE_ATTRIBUTES.contains(&self.id) {
            sum(&INNATE_ATTRIBUTES) >= 10
        } else if INNATE_RESISTANCES.contains(&self.id) {
            sum(&INNATE_RESISTANCES) >= 2
        } else if self.is_seer() {
            self.quest_done(flags)
        } else {
            self.times(prop, flags) >= self.times_total
        }
    }

    /// "2/5", or the count alone where the limit is shared.
    pub fn count_text(&self, prop: Props, flags: &FlagStore) -> String {
        if self.is_seer() {
            return String::new();
        }
        let t = self.times(prop, flags);
        let shared = INNATE_ATTRIBUTES.contains(&self.id) || INNATE_RESISTANCES.contains(&self.id);
        if self.times_total == 0 || shared {
            t.to_string()
        } else {
            format!("{t}/{}", self.times_total)
        }
    }

    /// The next one's cost: empty for an aura that is maxed or locked.
    pub fn cost_text(&self, prop: Props, flags: &FlagStore) -> String {
        if self.is_xp() {
            return self.cost.clone();
        }
        let t = self.times(prop, flags);
        let locked = !self.flag.is_empty() && !self.quest_done(flags);
        if self.id == 0 || self.is_seer() || t >= self.times_total || locked {
            return String::new();
        }
        match self.id {
            ALL_SKILLS => format!("{}k", 100 + t * 100),
            id if id == SPECIALIZATION || self.is_lum_specialization() => {
                format!("{}k", 350 + t * 50)
            }
            _ => format!("{}k", 100 + t * 50),
        }
    }

    /// Luminance spent on this aura so far.
    pub fn luminance_spent(&self, prop: Props, flags: &FlagStore) -> i64 {
        let t = i64::from(self.times(prop, flags));
        match self.id {
            _ if t == 0 => 0,
            ALL_SKILLS => 100_000 * t * (t + 1) / 2,
            id if id == SPECIALIZATION || self.is_lum_specialization() => {
                t * (700_000 + (t - 1) * 50_000) / 2
            }
            _ => t * (200_000 + (t - 1) * 50_000) / 2,
        }
    }
}

/// A quest that gives an augmentation gem.
#[derive(Debug, Clone, Default)]
pub struct GemQuest {
    pub name: String,
    pub flag: String,
    pub url: String,
    pub hint: String,
}

/// Every augmentation and aura, with their headings.
pub static ALL: LazyLock<Vec<Augmentation>> = LazyLock::new(|| {
    csv::rows(include_str!("../data/augmentations.csv"))
        .1
        .map(|f| {
            let at = |i| csv::field(&f, Some(i)).to_owned();
            Augmentation {
                name: at(0),
                category: at(1),
                id: csv::number(&f, Some(2)).unwrap_or(0),
                effect: at(3),
                cost: at(4),
                times_total: csv::number(&f, Some(5)).unwrap_or(0),
                flag: at(6).to_lowercase(),
                url: at(7),
                hint: at(8),
            }
        })
        .collect()
});

pub static GEM_QUESTS: LazyLock<Vec<GemQuest>> = LazyLock::new(|| {
    csv::rows(include_str!("../data/augquests.csv"))
        .1
        .map(|f| {
            let at = |i| csv::field(&f, Some(i)).to_owned();
            GemQuest {
                name: at(0),
                flag: at(1).to_lowercase(),
                url: at(2),
                hint: at(3),
            }
        })
        .collect()
});

pub fn total_luminance_spent(prop: Props, flags: &FlagStore) -> i64 {
    ALL.iter()
        .filter(|a| a.category == "Luminance")
        .map(|a| a.luminance_spent(prop, flags))
        .sum()
}
/// The character's properties the lists count by.
pub fn properties() -> impl Iterator<Item = u32> {
    let listed = ALL.iter().map(|a| a.id.unsigned_abs());
    listed.chain(218..=223).chain(240..=246).chain([344, 365])
}
