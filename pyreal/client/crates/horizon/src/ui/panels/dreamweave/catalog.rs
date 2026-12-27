//! DreamWeave's class abilities and the character's ranks in them, read from `/abilities all`
//! (the combat abilities), `/abilities enhanced` (the Enhanced skill, attribute and vital
//! families) and `/abilities info <ability>` (what one does, rank by rank). Ranks are bought from
//! the class trainers in the Drift Network or raised on the website; `/abilities unlearn
//! <ability>` refunds them after the server's own Yes or No.

use std::sync::LazyLock;

use regex::Regex;

fn re(p: &str) -> Regex {
    Regex::new(p).expect("a valid pattern")
}

static ENTRY: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^(.+?) \(([A-Za-z0-9_]+)\) - (?:rank (\d+)/(\d+)(?:, next rank costs ([\d,]+) points?| \(max\))|\[Coming soon\])$",
    )
});
static FAMILY: LazyLock<Regex> =
    LazyLock::new(|| re(r"^-- (Enhanced \w+) \(\d+/\d+ learned\) --$"));
static INFO_HEAD: LazyLock<Regex> =
    LazyLock::new(|| re(r"^(.+?) \(([A-Za-z0-9_]+)\)( \[Coming soon\])?$"));
static INFO_COST: LazyLock<Regex> =
    LazyLock::new(|| re(r"^Max rank: (\d+)\. Cost per rank: ([\d, ]+)\. Your rank: (\d+)\.$"));
/// What one rank gives: `Rank 2: +25`. The server sends these with no indent.
static INFO_RANK: LazyLock<Regex> = LazyLock::new(|| re(r"^Rank (\d+): (.+)$"));

/// One class ability.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Ability {
    pub display: String,
    /// The name commands take (`multishot`).
    pub name: String,
    /// "Combat", "Enhanced Skill", "Enhanced Attribute" or "Enhanced Vital".
    pub family: String,
    pub rank: u32,
    pub max: u32,
    /// The next rank's price in points; `None` at the top or while it is coming soon.
    pub next_cost: Option<u32>,
    pub coming_soon: bool,
    /// What `/abilities info` said of it, line by line, once read.
    pub info: Vec<String>,
    /// Each rank's price, once its info is read.
    pub costs: Vec<u32>,
}

/// The abilities as last read.
#[derive(Debug, Clone, Default)]
pub struct Catalog {
    pub abilities: Vec<Ability>,
    family: String,
    /// The ability whose info lines are coming in.
    info_for: Option<usize>,
    /// A list was read this login: the ranks shown are DreamWeave's now, not an earlier login's.
    pub fresh: bool,
    /// The abilities whose info was read this login, by command name.
    pub info_read: std::collections::BTreeSet<String>,
}

/// Whether `line` is part of an `/abilities all`, `enhanced` or `info` reply.
#[must_use]
pub fn reply_line(line: &str) -> bool {
    let t = line.trim();
    t == "Class abilities:"
        || ENTRY.is_match(t)
        || FAMILY.is_match(t)
        || t.starts_with("Buy a rank from a class trainer")
        || (t.starts_with("Enhanced ") && t.contains(" learned - see /abilities enhanced"))
}

/// Whether `line` is part of an `/abilities info` reply, and whether it is the last.
#[must_use]
pub fn info_reply_line(line: &str) -> Option<bool> {
    let t = line.trim();
    if INFO_COST.is_match(t) || t.starts_with("Unknown class ability") {
        Some(true)
    } else if (!line.starts_with(' ') && INFO_HEAD.is_match(t))
        || line.starts_with("  ")
        || INFO_RANK.is_match(t)
    {
        Some(false)
    } else {
        None
    }
}

/// The rank and what it gives, of an info line that tells one rank.
#[must_use]
pub fn rank_line(line: &str) -> Option<(u32, &str)> {
    let c = INFO_RANK.captures(line.trim())?;
    Some((c[1].parse().ok()?, c.get(2)?.as_str()))
}

impl Catalog {
    /// One server line; whether it was about the abilities.
    pub fn hear(&mut self, line: &str) -> bool {
        let indented = line.starts_with("  ");
        let t = line.trim();
        if t == "Class abilities:" {
            "Combat".clone_into(&mut self.family);
            self.info_for = None;
            self.fresh = true;
            return true;
        }
        // The lists' own words: a family's summary and the closing hint.
        if (t.starts_with("Enhanced ") && t.contains(" learned - see /abilities enhanced"))
            || t.starts_with("Buy a rank from a class trainer")
        {
            return true;
        }
        if let Some(c) = FAMILY.captures(t) {
            c[1].clone_into(&mut self.family);
            self.info_for = None;
            return true;
        }
        if let Some(c) = ENTRY.captures(t).filter(|_| indented) {
            let rank = c.get(3).and_then(|m| m.as_str().parse().ok()).unwrap_or(0);
            let max = c.get(4).and_then(|m| m.as_str().parse().ok()).unwrap_or(0);
            let next_cost = c
                .get(5)
                .and_then(|m| m.as_str().replace(',', "").parse().ok());
            let a = self.entry(&c[2], &c[1]);
            a.rank = rank;
            a.max = max.max(a.max);
            a.next_cost = next_cost;
            a.coming_soon = c.get(3).is_none();
            if !self.family.is_empty() {
                let family = self.family.clone();
                self.entry(&c[2], &c[1]).family = family;
            }
            self.info_for = None;
            return true;
        }
        if let Some(c) = INFO_HEAD.captures(t).filter(|_| !indented) {
            let display = c[1].to_owned();
            let name = c[2].to_owned();
            self.entry(&name, &display).info.clear();
            self.info_for = self.abilities.iter().position(|a| a.name == name);
            self.info_read.insert(name);
            return true;
        }
        let Some(i) = self.info_for.filter(|_| indented || INFO_RANK.is_match(t)) else {
            return false;
        };
        let a = &mut self.abilities[i];
        if let Some(c) = INFO_COST.captures(t) {
            a.max = c[1].parse().unwrap_or(a.max);
            a.costs = c[2]
                .split(',')
                .filter_map(|n| n.trim().parse().ok())
                .collect();
            a.rank = c[3].parse().unwrap_or(a.rank);
            self.info_for = None;
        } else {
            a.info.push(t.to_owned());
        }
        true
    }

    fn entry(&mut self, name: &str, display: &str) -> &mut Ability {
        let i = match self.abilities.iter().position(|a| a.name == name) {
            Some(i) => i,
            None => {
                self.abilities.push(Ability {
                    display: display.to_owned(),
                    name: name.to_owned(),
                    ..Ability::default()
                });
                self.abilities.len() - 1
            }
        };
        &mut self.abilities[i]
    }
}

#[cfg(test)]
mod tests {
    use super::{reply_line, Catalog};

    #[test]
    fn the_lists_and_an_ability_s_info_read() {
        let mut c = Catalog::default();
        for l in [
            "Class abilities:",
            "  Multi-Shot (multishot) - rank 1/3, next rank costs 4 points",
            "  Riposte (riposte) - rank 3/3 (max)",
            "  Storm Call (stormcall) - [Coming soon]",
            "  Enhanced Skills: 40 available, 3 learned - see /abilities enhanced skills",
            "-- Enhanced Attribute (1/6 learned) --",
            "  Enhanced Strength (enhstrength) - rank 2/10, next rank costs 1 point",
        ] {
            assert!(c.hear(l), "{l}");
            assert!(reply_line(l), "{l}");
        }
        assert_eq!(c.abilities.len(), 4);
        let m = &c.abilities[0];
        assert_eq!(
            (m.rank, m.max, m.next_cost, m.family.as_str()),
            (1, 3, Some(4), "Combat")
        );
        assert_eq!((c.abilities[1].rank, c.abilities[1].next_cost), (3, None));
        assert!(c.abilities[2].coming_soon);
        assert_eq!(c.abilities[3].family, "Enhanced Attribute");
        for l in [
            "Multi-Shot (multishot)",
            "  Fires extra arrows at nearby foes.",
            "  Rank 1: one extra arrow",
            "  Max rank: 3. Cost per rank: 2, 4, 6. Your rank: 1.",
        ] {
            assert!(c.hear(l), "{l}");
        }
        assert_eq!(
            c.abilities[0].info,
            [
                "Fires extra arrows at nearby foes.",
                "Rank 1: one extra arrow"
            ]
        );
        assert_eq!(c.abilities[0].costs, [2, 4, 6]);
        assert!(!c.hear("Borin says, \"  Riposte (riposte) - rank 3/3 (max)\""));
    }

    #[test]
    fn rank_lines_sent_with_no_indent_belong_to_the_info_being_read() {
        let mut c = Catalog::default();
        assert!(c.hear("Class abilities:"));
        assert!(c.hear("  Riposte (riposte) - rank 2/3, next rank costs 1 point"));
        // Outside an info reply the same words are not the catalog's.
        assert!(!c.hear("Rank 1: +10"));
        let reply = [
            "Riposte (riposte)",
            "  Strikes back after a block.",
            "Rank 1: +10",
            "Rank 2: +25",
            "Rank 3: +50",
            "  Max rank: 3. Cost per rank: 1, 1, 1. Your rank: 2.",
        ];
        for (i, l) in reply.iter().enumerate() {
            assert!(c.hear(l), "{l}");
            assert_eq!(super::info_reply_line(l), Some(i + 1 == reply.len()), "{l}");
        }
        assert_eq!(
            c.abilities[0].info,
            [
                "Strikes back after a block.",
                "Rank 1: +10",
                "Rank 2: +25",
                "Rank 3: +50"
            ]
        );
        assert_eq!(super::rank_line(&c.abilities[0].info[2]), Some((2, "+25")));
        assert_eq!(super::rank_line("Strikes back after a block."), None);
        assert!(!c.hear("Rank 1: +10"));
    }
}
