//! The player's own Corrosion, Corruption and Destructive Curse on each target, learned from the
//! chat lines the server sends them.

use std::sync::LazyLock;

use regex::Regex;

/// Surge of Destruction, an aetheria surge.
pub const SURGE_OF_DESTRUCTION: u32 = 5204;
pub const SURGE_OF_PROTECTION: u32 = 5206;
pub const SURGE_OF_REGENERATION: u32 = 5208;
pub const CLOAKED_IN_SKILL: u32 = 5753;

/// Spells the Character tab groups, by Oracle of Dereth's lists.
pub mod groups {
    /// Prodigal and Spectral rare buffs.
    pub fn is_rare(id: u32) -> bool {
        matches!(id, 3679..=3744 | 4131..=4142 | 4208 | 4221 | 5023 | 5025 | 5026 | 5435 | 5436
            | 5903..=5912)
    }

    /// House, mansion and other long buffs of a place.
    pub fn is_house(id: u32) -> bool {
        matches!(id, 2993 | 2995 | 2997 | 3237 | 3323..=3325 | 3829..=3831 | 3894..=3897
            | 3977..=3979 | 4025 | 4099 | 6146)
    }

    /// Long enchantments that aren't buffs a player refreshes.
    pub fn is_not_buff(id: u32) -> bool {
        matches!(
            id,
            3204 | 5122 | 5127 | 5131 | 5132 | 5192 | 5966 | 5978 | 6170
        )
    }

    pub fn is_beer(id: u32) -> bool {
        matches!(id, 3530 | 3531 | 3533 | 3862..=3864)
    }

    /// Pages of Salt and Ash.
    pub fn is_page(id: u32) -> bool {
        id == 3869
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    Corrosion,
    Corruption,
    Curse,
}

/// The family of a spell, by its id.
pub fn family_of(id: u32) -> Option<Family> {
    match id {
        5387..=5394 => Some(Family::Corrosion),
        5395..=5402 => Some(Family::Corruption),
        5337..=5344 => Some(Family::Curse),
        _ => None,
    }
}

/// One of the player's spells on a target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dot {
    /// 0 when the target wasn't selected at the cast.
    pub target: u32,
    pub target_name: String,
    pub spell_name: String,
    pub family: Family,
    started_ms: u64,
    ticked_ms: Option<u64>,
    /// Cast while Surge of Destruction was up.
    pub destruction: bool,
}

impl Dot {
    /// Seconds left: from the first tick, or until it comes from the cast and 2 seconds more.
    pub fn seconds_left(&self, now_ms: u64) -> i64 {
        let whole = if self.family == Family::Corrosion {
            15
        } else {
            30
        };
        let since = |at: u64| (now_ms.saturating_sub(at) / 1000) as i64;
        match self.ticked_ms {
            None => whole + 2 - since(self.started_ms),
            Some(at) => whole - since(at),
        }
    }
}

static YOU_CAST: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^You cast (.+?) on (.+?)(?:,.*)?$").expect("a fixed pattern"));
static PERIODIC: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^You scar (.+?) for (\d[\d,.]*[KMBT]?) points of periodic nether damage")
        .expect("a fixed pattern")
});

/// The spells running, newest first.
#[derive(Debug, Default)]
pub struct Tracker {
    dots: Vec<Dot>,
}

impl Tracker {
    pub fn dots(&self) -> &[Dot] {
        &self.dots
    }

    /// Takes a chat line. `family` names a spell's family, `selected` is the selected target's id
    /// and name, and `surge` is whether Surge of Destruction is up.
    pub fn on_chat_line(
        &mut self,
        text: &str,
        now_ms: u64,
        family: impl Fn(&str) -> Option<Family>,
        selected: Option<(u32, &str)>,
        surge: bool,
    ) -> bool {
        if let Some(m) = text
            .starts_with("You cast ")
            .then(|| YOU_CAST.captures(text))
            .flatten()
        {
            let (spell, target_name) = (m[1].trim(), m[2].trim());
            let Some(family) = family(spell) else {
                return false;
            };
            let target = selected
                .filter(|(_, name)| *name == target_name)
                .map_or(0, |(id, _)| id);
            let running = self.dots.iter().position(|d| {
                d.family == family
                    && d.seconds_left(now_ms) > 0
                    && if target != 0 {
                        d.target == target
                    } else {
                        d.target_name == target_name
                    }
            });
            // A recast keeps the first cast's strength.
            let destruction = match running {
                Some(at) => self.dots.remove(at).destruction,
                None => surge,
            };
            self.dots.insert(
                0,
                Dot {
                    target,
                    target_name: target_name.into(),
                    spell_name: spell.into(),
                    family,
                    started_ms: now_ms,
                    ticked_ms: None,
                    destruction,
                },
            );
            return true;
        }
        if let Some(m) = text
            .starts_with("You scar ")
            .then(|| PERIODIC.captures(text))
            .flatten()
        {
            let target = m[1].trim();
            for d in &mut self.dots {
                if d.ticked_ms.is_none() && d.target_name == target {
                    d.ticked_ms = Some(now_ms);
                }
            }
            return true;
        }
        false
    }

    /// The spell of a family on a target, with its seconds left. One whose target wasn't known at
    /// the cast matches by name.
    pub fn on_target(
        &self,
        target: u32,
        name: &str,
        family: Family,
        now_ms: u64,
    ) -> Option<(i64, bool)> {
        self.dots
            .iter()
            .filter(|d| {
                d.family == family
                    && if d.target != 0 {
                        d.target == target
                    } else {
                        d.target_name == name
                    }
            })
            .map(|d| (d.seconds_left(now_ms), d.destruction))
            .find(|(left, _)| *left > 0)
    }

    pub fn remove_expired(&mut self, now_ms: u64) {
        self.dots.retain(|d| d.seconds_left(now_ms) > 0);
    }

    pub fn clear(&mut self) {
        self.dots.clear();
    }
}
