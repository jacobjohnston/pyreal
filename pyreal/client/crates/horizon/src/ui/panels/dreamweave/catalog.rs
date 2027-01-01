//! DreamWeave's class abilities and the character's ranks in them, read from `/abilities all`
//! (the combat abilities), `/abilities enhanced` (the Enhanced skill, attribute and vital
//! families) and `/abilities info <ability>` (what one does, rank by rank). Those lists leave out
//! the class Training and Rating abilities, so `/abilities` gives everything learned and
//! `/abilities token list` the command name and prices of every ability sold. Ranks are bought from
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
/// An ability learned: `Archer Training 1/3  10 skills  [10/0/0]`, or with nothing after its rank.
static LEARNED: LazyLock<Regex> = LazyLock::new(|| re(r"^(.+?) (\d+)/(\d+)(?:  (.+))?$"));
const LEARNED_HEAD: &str = "Your class abilities:";
const LEARNED_NONE: &str = "You have not learned any class abilities.";
/// An ability sold: `Archer Training (archer_training) - your rank 1/3`, then its ranks' prices.
static TOKEN: LazyLock<Regex> =
    LazyLock::new(|| re(r"^(.+?) \(([A-Za-z0-9_]+)\) - your rank (\d+)/(\d+)$"));
static TOKEN_PRICE: LazyLock<Regex> =
    LazyLock::new(|| re(r"^tier (\d+): ([\d,]+) class ability points?\b"));
const TOKENS_HEAD: &str = "Class ability tokens (";

/// One class ability.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Ability {
    pub display: String,
    /// The name commands take (`multishot`); empty until a list gives it.
    pub name: String,
    /// "Combat", "Enhanced Skill", "Enhanced Attribute" or "Enhanced Vital" as the server lists
    /// it, "Training" or "Rating" by its own name, or empty for one of no known kind.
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
    /// What `/abilities` says it gives now: `10 skills  [10/0/0]`.
    pub gives: String,
}

/// The Abilities page's tabs that show some of the abilities, by their place.
pub const LEARNED_TAB: usize = 1;
pub const COMBAT_TAB: usize = 2;
pub const SKILLS_TAB: usize = 3;
pub const ATTRIBUTES_TAB: usize = 4;
pub const VITALS_TAB: usize = 5;

impl Ability {
    /// Whether the tab at `tab` lists it. One of no known kind is under All and Learned.
    #[must_use]
    pub fn under(&self, tab: usize) -> bool {
        match tab {
            LEARNED_TAB => self.rank > 0,
            COMBAT_TAB => matches!(self.family.as_str(), "Combat" | "Rating"),
            SKILLS_TAB => matches!(self.family.as_str(), "Training" | "Enhanced Skill"),
            ATTRIBUTES_TAB => self.family == "Enhanced Attribute",
            VITALS_TAB => self.family == "Enhanced Vital",
            _ => true,
        }
    }

    /// Whether it raises a skill, rating, attribute or vital and nothing else.
    #[must_use]
    pub fn passive(&self) -> bool {
        self.family.starts_with("Enhanced ")
            || matches!(self.family.as_str(), "Training" | "Rating")
    }

    /// Its family's place in a list.
    fn place(&self) -> usize {
        let order = [
            "Combat",
            "Rating",
            "Training",
            "Enhanced Skill",
            "Enhanced Attribute",
            "Enhanced Vital",
        ];
        let at = order.iter().position(|f| *f == self.family);
        at.unwrap_or(order.len())
    }

    /// Its rank as a list or its info gives it, and the next one's price where that is known.
    fn ranked(&mut self, rank: u32, max: u32) {
        if rank != self.rank || self.next_cost.is_none() {
            self.next_cost = self.cost_after(rank);
        }
        self.rank = rank;
        self.max = max;
    }

    fn cost_after(&self, rank: u32) -> Option<u32> {
        self.costs.get(usize::try_from(rank).ok()?).copied()
    }
}

/// The family of an ability in neither of the lists that name one, by the server's own naming.
fn named_family(display: &str) -> &'static str {
    if display.ends_with(" Training") {
        "Training"
    } else if display.ends_with(" Rating") {
        "Rating"
    } else {
        ""
    }
}

/// Which of the lists with no family is coming in.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
enum Listing {
    #[default]
    None,
    /// `/abilities`, with the display names heard so far.
    Learned(std::collections::BTreeSet<String>),
    /// `/abilities token list`, with the ability whose prices come next.
    Tokens(Option<usize>),
}

/// The abilities as last read.
#[derive(Debug, Clone, Default)]
pub struct Catalog {
    pub abilities: Vec<Ability>,
    family: String,
    /// The ability whose info lines are coming in.
    info_for: Option<usize>,
    listing: Listing,
    /// Every ability sold was read this login.
    pub tokens_read: bool,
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

/// Whether `line` is part of an `/abilities` reply, once `started` by its first line.
#[must_use]
pub fn learned_reply_line(line: &str, started: bool) -> bool {
    let t = line.trim();
    t.starts_with(LEARNED_HEAD)
        || t.starts_with(LEARNED_NONE)
        || (started && line.starts_with("  ") && (t.starts_with("limits: ") || LEARNED.is_match(t)))
}

/// Whether `line` is part of an `/abilities token list` reply, once `started` by its first line.
#[must_use]
pub fn token_reply_line(line: &str, started: bool) -> bool {
    let t = line.trim();
    t.starts_with(TOKENS_HEAD)
        || (started && line.starts_with("  ") && (TOKEN.is_match(t) || TOKEN_PRICE.is_match(t)))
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
        if let Some(read) = self.hear_listing(t, indented) {
            return read;
        }
        if t == "Class abilities:" {
            "Combat".clone_into(&mut self.family);
            self.info_for = None;
            self.listing = Listing::None;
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
            self.listing = Listing::None;
            return true;
        }
        if let Some(c) = ENTRY.captures(t).filter(|_| indented) {
            let rank = c.get(3).and_then(|m| m.as_str().parse().ok()).unwrap_or(0);
            let max = c.get(4).and_then(|m| m.as_str().parse().ok()).unwrap_or(0);
            let next_cost = c
                .get(5)
                .and_then(|m| m.as_str().replace(',', "").parse().ok());
            let family = self.family.clone();
            let a = self.entry(&c[2], &c[1]);
            a.rank = rank;
            a.max = max.max(a.max);
            a.next_cost = next_cost;
            a.coming_soon = c.get(3).is_none();
            if !family.is_empty() {
                a.family = family;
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
            a.costs = c[2]
                .split(',')
                .filter_map(|n| n.trim().parse().ok())
                .collect();
            let max = c[1].parse().unwrap_or(a.max);
            a.ranked(c[3].parse().unwrap_or(a.rank), max);
            self.info_for = None;
        } else {
            a.info.push(t.to_owned());
        }
        true
    }

    /// A line of `/abilities` or `/abilities token list`: whether it was the list's own, or
    /// `None` when it is neither's.
    fn hear_listing(&mut self, t: &str, indented: bool) -> Option<bool> {
        if t.starts_with(LEARNED_HEAD) || t.starts_with(LEARNED_NONE) {
            self.listing = Listing::Learned(std::collections::BTreeSet::new());
            self.info_for = None;
            self.fresh = true;
            return Some(true);
        }
        if t.starts_with(TOKENS_HEAD) {
            self.listing = Listing::Tokens(None);
            self.info_for = None;
            self.tokens_read = true;
            return Some(true);
        }
        if self.listing == Listing::None {
            return None;
        }
        // Both lists end on the points line, which is the points' to read.
        if t.starts_with("Points: ") {
            if let Listing::Learned(heard) = std::mem::take(&mut self.listing) {
                // What the whole list does not name is not learned.
                for a in &mut self.abilities {
                    if !heard.contains(&a.display) {
                        a.ranked(0, a.max);
                        a.gives.clear();
                    }
                }
            }
            return Some(false);
        }
        if !indented {
            return None;
        }
        if matches!(self.listing, Listing::Learned(_)) {
            if t.starts_with("limits: ") {
                return Some(true);
            }
            let c = LEARNED.captures(t)?;
            let i = self.learned_entry(&c[1]);
            let a = &mut self.abilities[i];
            a.ranked(c[2].parse().ok()?, c[3].parse().ok()?);
            a.gives = c.get(4).map_or("", |m| m.as_str()).to_owned();
            if let Listing::Learned(heard) = &mut self.listing {
                heard.insert(c[1].to_owned());
            }
            return Some(true);
        }
        if let Some(c) = TOKEN.captures(t) {
            let (rank, max) = (c[3].parse().ok()?, c[4].parse().ok()?);
            let a = self.entry(&c[2], &c[1]);
            a.costs.clear();
            a.ranked(rank, max);
            self.listing = Listing::Tokens(self.abilities.iter().position(|a| a.name == c[2]));
            return Some(true);
        }
        let c = TOKEN_PRICE.captures(t)?;
        if let Listing::Tokens(Some(i)) = self.listing {
            let a = &mut self.abilities[i];
            a.costs.push(c[2].replace(',', "").parse().ok()?);
            a.ranked(a.rank, a.max);
        }
        Some(true)
    }

    /// Whether `/abilities token list` has something to tell: a learned ability has no command
    /// name, or no list has yet named the abilities outside the server's own two.
    #[must_use]
    pub fn wants_tokens(&self) -> bool {
        !self.tokens_read
            && (self.abilities.iter().any(|a| a.name.is_empty())
                || !self
                    .abilities
                    .iter()
                    .any(|a| matches!(a.family.as_str(), "Training" | "Rating")))
    }

    /// The abilities the tab at `tab` lists, family by family and by name in each.
    #[must_use]
    pub fn listed(&self, tab: usize) -> Vec<usize> {
        let mut shown: Vec<usize> = (0..self.abilities.len())
            .filter(|i| self.abilities[*i].under(tab))
            .collect();
        shown.sort_by_key(|i| {
            let a = &self.abilities[*i];
            (a.place(), a.display.to_lowercase())
        });
        shown
    }

    fn entry(&mut self, name: &str, display: &str) -> &mut Ability {
        let i = match self.abilities.iter().position(|a| a.name == name) {
            Some(i) if self.abilities[i].display == display => i,
            Some(i) => {
                // The server gave it another display name since it was kept.
                display.clone_into(&mut self.abilities[i].display);
                self.take_unnamed(i, display)
            }
            None => {
                let i = self.learned_entry(display);
                name.clone_into(&mut self.abilities[i].name);
                i
            }
        };
        &mut self.abilities[i]
    }

    /// The ability shown as `display`, added with no command name when there is none.
    fn learned_entry(&mut self, display: &str) -> usize {
        if let Some(i) = self.abilities.iter().position(|a| a.display == display) {
            return i;
        }
        self.abilities.push(Ability {
            display: display.to_owned(),
            family: named_family(display).to_owned(),
            ..Ability::default()
        });
        self.abilities.len() - 1
    }

    /// The ability at `i` takes over the one heard as `display` before its name was known;
    /// where it is then.
    fn take_unnamed(&mut self, i: usize, display: &str) -> usize {
        let double = |a: &Ability| a.name.is_empty() && a.display == display;
        let Some(j) = self.abilities.iter().position(double) else {
            return i;
        };
        let heard = self.abilities.remove(j);
        let i = i - usize::from(j < i);
        self.abilities[i].ranked(heard.rank, heard.max);
        self.abilities[i].gives = heard.gives;
        i
    }
}

#[cfg(test)]
mod tests {
    use super::{
        reply_line, Catalog, ATTRIBUTES_TAB, COMBAT_TAB, LEARNED_TAB, SKILLS_TAB, VITALS_TAB,
    };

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

    /// What `/abilities` prints for a character with three abilities of three kinds.
    const LEARNED: [&str; 6] = [
        "Your class abilities:  [skill/affinity/gear]",
        "  Archer Training 1/3  10 skills  [10/0/0]",
        "  Enhanced Missile Weapons 1/3  +10 skills  [10/0/0]",
        "  Multishot 1/3  60% extra arrow  [60/0/0]",
        "  limits: extra arrow damage 60/100%, extra arrows 1/2",
        "Points: 0 available, 3 lifetime earned.",
    ];

    fn heard(c: &mut Catalog, lines: &[&str]) {
        for l in lines {
            c.hear(l);
        }
    }

    fn names(c: &Catalog, tab: usize) -> Vec<&str> {
        let shown = c.listed(tab).into_iter();
        shown.map(|i| c.abilities[i].display.as_str()).collect()
    }

    #[test]
    fn every_learned_ability_is_listed_whatever_its_kind() {
        let mut c = Catalog::default();
        heard(&mut c, &LEARNED);
        heard(
            &mut c,
            &[
                "Class abilities:",
                "  Multishot (multishot) - rank 1/3, next rank costs 1 point",
                "  Riposte (riposte) - rank 0/3, next rank costs 1 point",
                "Points: 0 available, 3 lifetime earned.",
                "-- Enhanced Skill (1/1 learned) --",
                "  Enhanced Missile Weapons (enhanced_missileweapons) - rank 1/3, next rank costs 1 point",
                "Points: 0 available, 3 lifetime earned.",
            ],
        );
        assert_eq!(c.abilities.len(), 4, "each once: {:?}", c.abilities);
        assert_eq!(
            names(&c, LEARNED_TAB),
            ["Multishot", "Archer Training", "Enhanced Missile Weapons"]
        );
        assert_eq!(names(&c, COMBAT_TAB), ["Multishot", "Riposte"]);
        assert_eq!(
            names(&c, SKILLS_TAB),
            ["Archer Training", "Enhanced Missile Weapons"]
        );
        let archer = &c.abilities[0];
        assert_eq!((archer.rank, archer.max), (1, 3));
        assert_eq!(archer.gives, "10 skills  [10/0/0]");
        assert!(archer.name.is_empty() && c.wants_tokens());
    }

    #[test]
    fn the_abilities_sold_give_command_names_and_prices() {
        let mut c = Catalog::default();
        heard(&mut c, &LEARNED);
        let list = [
            "Class ability tokens (bought from a trainer):",
            "  Archer Training (archer_training) - your rank 1/3",
            "      tier 1: 1 class ability point",
            "      tier 2: 2 class ability points",
            "      tier 3: 3 class ability points",
            "  Blood Mage Training (bloodmage_training) - your rank 0/3",
            "      tier 1: 1 class ability point",
            "  Crit Rating (crit_rating) - your rank 0/3",
            "      tier 1: 1 class ability point",
        ];
        for (i, l) in list.iter().enumerate() {
            assert!(super::token_reply_line(l, i > 0), "{l}");
            assert!(c.hear(l), "{l}");
        }
        c.hear("Points: 0 available, 3 lifetime earned.");
        let archer = &c.abilities[0];
        assert_eq!(archer.name, "archer_training");
        assert_eq!((archer.rank, archer.next_cost), (1, Some(2)));
        assert_eq!(
            names(&c, SKILLS_TAB),
            ["Archer Training", "Blood Mage Training"]
        );
        assert_eq!(names(&c, COMBAT_TAB), ["Crit Rating"]);
        assert_eq!(c.abilities.iter().filter(|a| a.rank > 0).count(), 3);
        assert!(!c.wants_tokens(), "once a login");
    }

    #[test]
    fn an_ability_of_no_known_kind_is_under_all_and_learned() {
        let mut c = Catalog::default();
        heard(
            &mut c,
            &[
                "Your class abilities:  [skill/affinity/gear]",
                "  Something New 2/5",
                "Points: 0 available, 3 lifetime earned.",
            ],
        );
        assert_eq!(names(&c, 0), ["Something New"]);
        assert_eq!(names(&c, LEARNED_TAB), ["Something New"]);
        for tab in [COMBAT_TAB, SKILLS_TAB, ATTRIBUTES_TAB, VITALS_TAB] {
            assert!(names(&c, tab).is_empty(), "{tab}");
        }
        let a = &c.abilities[0];
        assert_eq!((a.rank, a.max, a.next_cost), (2, 5, None));
    }

    #[test]
    fn what_the_whole_list_leaves_out_is_not_learned() {
        let mut c = Catalog::default();
        heard(&mut c, &LEARNED);
        // A list cut off before its points line forgets nothing.
        heard(&mut c, &[LEARNED[0], LEARNED[2], "Class abilities:"]);
        c.hear(LEARNED[5]);
        assert_eq!(names(&c, LEARNED_TAB).len(), 3);
        heard(&mut c, &[LEARNED[0], LEARNED[3], LEARNED[5]]);
        assert_eq!(names(&c, LEARNED_TAB), ["Multishot"]);
        heard(
            &mut c,
            &[
                "You have not learned any class abilities. Use /abilities all to see what is available.",
                "Points: 3 available, 3 lifetime earned.",
            ],
        );
        assert!(names(&c, LEARNED_TAB).is_empty());
        // The same words outside the list are not its own.
        assert!(!c.hear("  Archer Training 1/3  10 skills  [10/0/0]"));
        assert!(!super::learned_reply_line(LEARNED[1], false));
        assert!(names(&c, LEARNED_TAB).is_empty());
    }

    #[test]
    fn an_ability_renamed_since_it_was_kept_is_listed_once() {
        let mut c = Catalog::default();
        heard(
            &mut c,
            &[
                "Class abilities:",
                "  Multi-Shot (multishot) - rank 1/3, next rank costs 1 point",
            ],
        );
        heard(&mut c, &LEARNED);
        heard(
            &mut c,
            &[
                "Class abilities:",
                "  Multishot (multishot) - rank 1/3, next rank costs 1 point",
            ],
        );
        assert_eq!(names(&c, COMBAT_TAB), ["Multishot"]);
        assert_eq!(names(&c, LEARNED_TAB).len(), 3);
    }
}
