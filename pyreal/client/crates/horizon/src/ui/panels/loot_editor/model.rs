//! A loot profile as the editor holds it: VTClassic's `.utl` layout line for line, so what the
//! editor does not change goes back to the file as it came. A rule is its name, its custom
//! expression line, its priority and action, the count Keep # keeps, and its requirements, each
//! its VTank type and its lines. The editor changes only the lines of what the player edits; a
//! requirement it has no editor for keeps its lines and is shown read only.
//!
//! The engine's own reading and writing is `pyreal_plugin_host::automation::files::utl`; the
//! shell turns one into the other (its tests hold that every shared profile goes through
//! unchanged).

use super::vocab;

/// One requirement: its VTank type and its lines.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LootReq {
    pub ty: i64,
    pub lines: Vec<String>,
}

/// One rule.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LootRule {
    pub name: String,
    /// The custom expression line of version 1 profiles, which matching does not use.
    pub expr: Option<String>,
    pub priority: i64,
    /// VTClassic's action number: [`ACTIONS`].
    pub action: i64,
    /// How many Keep # keeps.
    pub keep_count: Option<i64>,
    /// Keep # per day: the window in hours Keep # counts pickups over, none for the pack.
    pub per_day: Option<u32>,
    pub reqs: Vec<LootReq>,
}

/// A block after the rules (salvage combining and the rest), kept as it was.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LootBlock {
    pub name: String,
    pub lines: Vec<String>,
}

/// A profile.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LootDoc {
    /// 0 for the older layout, 1 for `UTL` profiles.
    pub version: i64,
    pub rules: Vec<LootRule>,
    pub blocks: Vec<LootBlock>,
}

/// The type of the requirement that switches a rule off.
pub const DISABLED: i64 = 9999;
/// Keep #'s action.
pub const KEEP_UP_TO: i64 = 10;

/// The actions, in the order the picker lists them: VTClassic's number and its name.
pub const ACTIONS: [(i64, &str); 11] = [
    (1, "Keep"),
    (KEEP_UP_TO, "Keep #"),
    (2, "Salvage"),
    (3, "Sell"),
    (4, "Read"),
    (0, "No loot"),
    (5, "User 1"),
    (6, "User 2"),
    (7, "User 3"),
    (8, "User 4"),
    (9, "User 5"),
];

/// An action's name; Keep # with its count.
#[must_use]
pub fn action_name(code: i64, count: Option<i64>) -> String {
    match (code, count) {
        (KEEP_UP_TO, Some(n)) => format!("Keep {n}"),
        _ => ACTIONS
            .iter()
            .find(|(c, _)| *c == code)
            .map_or_else(|| format!("Action {code}"), |(_, n)| (*n).to_owned()),
    }
}

impl LootRule {
    /// A new rule that keeps every item, for a profile of `version`.
    #[must_use]
    pub fn new(name: &str, version: i64) -> Self {
        Self {
            name: name.to_owned(),
            expr: (version >= 1).then(String::new),
            priority: 0,
            action: 1,
            keep_count: None,
            per_day: None,
            reqs: Vec::new(),
        }
    }

    /// Whether the rule is on: it has no requirement switching it off.
    #[must_use]
    pub fn enabled(&self) -> bool {
        !self
            .reqs
            .iter()
            .any(|q| q.ty == DISABLED && q.lines.first().is_some_and(|l| l == "true"))
    }

    /// Switches the rule on or off as VTClassic does: by its switch requirement, added when the
    /// rule has none.
    pub fn set_enabled(&mut self, on: bool) {
        if self.enabled() == on {
            return;
        }
        let line = if on { "false" } else { "true" };
        match self.reqs.iter_mut().find(|q| q.ty == DISABLED) {
            Some(q) => q.lines = vec![line.to_owned()],
            None => self.reqs.push(LootReq {
                ty: DISABLED,
                lines: vec![line.to_owned()],
            }),
        }
    }

    /// Sets the action; Keep # keeps 1 until a count is set, and another action has no count.
    pub fn set_action(&mut self, code: i64) {
        self.action = code;
        if code == KEEP_UP_TO {
            self.keep_count.get_or_insert(1);
        } else {
            self.keep_count = None;
            self.per_day = None;
        }
    }

    /// The requirements the editor lists, with their places: all but the rule's switch.
    pub fn listed(&self) -> impl Iterator<Item = (usize, &LootReq)> {
        self.reqs
            .iter()
            .enumerate()
            .filter(|(_, q)| q.ty != DISABLED)
    }

    /// The action's name.
    #[must_use]
    pub fn action_name(&self) -> String {
        action_name(self.action, self.keep_count)
    }

    /// The rule's requirements in plain words, joined.
    #[must_use]
    pub fn words(&self) -> String {
        let parts: Vec<String> = self.listed().map(|(_, q)| words(q)).collect();
        if parts.is_empty() {
            "Any item.".to_owned()
        } else {
            format!("{}.", parts.join("; "))
        }
    }
}

impl LootDoc {
    /// An empty version 1 profile.
    #[must_use]
    pub fn empty() -> Self {
        Self {
            version: 1,
            ..Self::default()
        }
    }

    /// A rule's copy, named so, placed after it.
    pub fn duplicate(&mut self, at: usize) -> Option<usize> {
        let mut r = self.rules.get(at)?.clone();
        r.name = format!("{} (copy)", r.name);
        self.rules.insert(at + 1, r);
        Some(at + 1)
    }

    /// Moves the rule at `from` to `to`, the others closing up: where it went.
    pub fn move_rule(&mut self, from: usize, to: usize) -> Option<usize> {
        if from >= self.rules.len() {
            return None;
        }
        let to = to.min(self.rules.len() - 1);
        let r = self.rules.remove(from);
        self.rules.insert(to, r);
        Some(to)
    }
}

/// What a box of a requirement holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A pattern: VTank matches it as a regular expression, ignoring case.
    Pattern,
    /// A whole number.
    Whole,
    /// A number with a fraction.
    Number,
    /// A whole-number property, chosen from the list or typed.
    LongKey,
    DoubleKey,
    StringKey,
    Class,
    Skill,
    /// A whole number whose names depend on the property in the line after it ([`vocab::values_of`]).
    LongValue,
    /// `1` the item must be so, `0` it must not.
    YesNo,
}

/// One line of a requirement: its label and what it holds.
pub type Field = (&'static str, Kind);

/// The lines of a requirement of type `ty` the editor can set, in their order; `None` when it
/// has no editor for it, and the requirement is shown read only.
#[must_use]
pub fn fields(ty: i64) -> Option<&'static [Field]> {
    use Kind::{
        Class, DoubleKey, LongKey, LongValue, Number, Pattern, Skill, StringKey, Whole, YesNo,
    };
    Some(match ty {
        0 => &[("Spell name", Pattern)],
        1 => &[("Matches", Pattern), ("Property", StringKey)],
        2 | 3 | 11 | 12 | 13 => &[("Value", LongValue), ("Property", LongKey)],
        4 | 5 => &[("Value", Number), ("Property", DoubleKey)],
        7 => &[("Class", Class)],
        8 | 1001..=1003 => &[("Number", Whole)],
        9 => &[
            ("Spells matching", Pattern),
            ("And not matching", Pattern),
            ("At least", Whole),
        ],
        10 | 2000 | 2001 | 2006 | 2007 => &[("At least", Number)],
        1000 => &[("At least", Whole), ("Skill", Skill)],
        1004 => &[("Skill", Skill), ("From", Whole), ("To", Whole)],
        2003 => &[("At least", Number), ("Property", LongKey)],
        2005 => &[("At least", Number), ("Property", DoubleKey)],
        2008 => &[
            ("Damage over time", Number),
            ("Melee defense", Number),
            ("Attack", Number),
        ],
        7000..=7002 => &[("Must be", YesNo)],
        7003 | 7004 => &[("Mod name", Pattern), ("At least", Number)],
        _ => return None,
    })
}

/// Why requirements of type `ty` never match in Pyreal, where they never do.
#[must_use]
pub fn never_matches(ty: i64) -> Option<&'static str> {
    match ty {
        6 => Some("VTank never matched a damage percent, so Pyreal never does."),
        14..=17 => Some("Pyreal cannot read item colors. Color rules are saved but never match."),
        t if fields(t).is_none() && t != DISABLED && !(14..=17).contains(&t) => {
            Some("Unsupported requirement. Pyreal saves it, but it never matches.")
        }
        _ => None,
    }
}

/// A requirement type's name, as the picker lists it.
#[must_use]
pub fn type_name(ty: i64) -> String {
    match ty {
        0 => "Spell name matches",
        1 => "Text property matches",
        2 => "Number property at most",
        3 => "Number property at least",
        4 => "Fraction property at most",
        5 => "Fraction property at least",
        6 => "Damage percent",
        7 => "Object class is",
        8 => "Spell count at least",
        9 => "Spells matching, at least",
        10 => "Least damage at least",
        11 => "Number property has flags",
        12 => "Number property is",
        13 => "Number property is not",
        14 => "Color (armor group)",
        15 => "Color (slot)",
        16 => "Color (any slot)",
        17 => "Slot palette is",
        1000 => "Character skill at least",
        1001 => "Free pack slots at least",
        1002 => "Character level at least",
        1003 => "Character level at most",
        1004 => "Character base skill from, to",
        2000 => "Buffed middle damage at least",
        2001 => "Buffed missile damage at least",
        2003 => "Buffed number property at least",
        2005 => "Buffed fraction property at least",
        2006 => "Damage with tinks left at least",
        2007 => "Ratings together at least",
        2008 => "Tinks reach defense and attack, then damage",
        7000 => "Scroll of a spell not known",
        7001 => "Scroll of a spell you can learn now",
        7002 => "Level VIII component needed",
        7003 => "DreamWeave mod roll at least",
        7004 => "DreamWeave mod number at least",
        DISABLED => "Switched off",
        t => return format!("Requirement type {t}"),
    }
    .to_owned()
}

/// Every type a requirement may be added as, in the picker's order.
pub const ADDABLE: [i64; 31] = [
    1, 7, 3, 2, 12, 13, 11, 5, 4, 0, 9, 8, 10, 1002, 1003, 1000, 1004, 1001, 2000, 2001, 2003,
    2005, 2006, 2007, 2008, 7000, 7001, 7002, 7003, 7004, 6,
];

/// The ready-made requirements the Add list offers first: a name, a type and its lines.
pub const TEMPLATES: [(&str, i64, &[&str]); 20] = [
    ("Name matches", 1, &["", "1"]),
    ("Object class is", 7, &["1"]),
    ("Value at least", 3, &["1000", "19"]),
    ("Value at most", 2, &["1000", "19"]),
    ("Burden at most", 2, &["100", "5"]),
    ("Workmanship at least", 3, &["6", "105"]),
    ("Material is", 12, &["61", "131"]),
    ("Armor set is", 12, &["13", "265"]),
    ("Damage type has", 11, &["16", "45"]),
    ("Armor level at least", 3, &["300", "28"]),
    ("Wield skill is", 12, &["44", "159"]),
    ("Wield difficulty at most", 2, &["300", "160"]),
    ("Item level at most", 2, &["100", "25"]),
    ("Spell name matches", 0, &["Legendary"]),
    (
        "Cantrips matching, at least",
        9,
        &["Epic|Legendary", "", "1"],
    ),
    ("Spell count at least", 8, &["1"]),
    ("Character level at least", 1002, &["50"]),
    ("Character level at most", 1003, &["100"]),
    ("Character skill at least", 1000, &["200", "6"]),
    ("Free pack slots at least", 1001, &["5"]),
];

/// A new requirement of type `ty` with lines that read.
#[must_use]
pub fn blank(ty: i64) -> LootReq {
    let lines: &[&str] = match ty {
        0 => &[""],
        1 => &["", "1"],
        2 | 3 | 12 | 13 => &["0", "19"],
        11 => &["1", "45"],
        4 | 5 => &["1", "29"],
        6 | 10 | 2000 | 2001 | 2006 | 2007 => &["0"],
        7 => &["1"],
        8 | 1001..=1003 => &["1"],
        9 => &["", "", "1"],
        1000 => &["100", "6"],
        1004 => &["6", "0", "500"],
        2003 => &["0", "28"],
        2005 => &["0", "29"],
        2008 => &["0", "0", "0"],
        7000..=7002 => &["1"],
        7003 | 7004 => &["", "0"],
        _ => &[],
    };
    LootReq {
        ty,
        lines: lines.iter().map(|l| (*l).to_owned()).collect(),
    }
}

/// A line read as a whole number.
#[must_use]
pub fn whole(line: Option<&String>) -> Option<i64> {
    line?.trim().parse().ok()
}

/// What a typed box's text becomes on its line, or why it can't.
///
/// # Errors
/// It is not what the box holds.
pub fn typed(kind: Kind, text: &str) -> Result<String, &'static str> {
    let t = text.trim();
    match kind {
        Kind::Pattern => Ok(text.to_owned()),
        Kind::Number => t
            .replace(',', ".")
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
            .map(|_| t.replace(',', "."))
            .ok_or("That isn't a number."),
        Kind::YesNo => match t {
            "1" | "0" => Ok(t.to_owned()),
            _ => Err("Type 1 or 0."),
        },
        _ => t
            .parse::<i64>()
            .map(|v| v.to_string())
            .map_err(|_| "That isn't a whole number."),
    }
}

/// A box's line as words: the name of its number where it has one.
#[must_use]
pub fn shown(kind: Kind, q: &LootReq, line: usize) -> String {
    let at = q.lines.get(line);
    let n = || whole(at);
    let raw = at.cloned().unwrap_or_default();
    match kind {
        Kind::LongKey => n().map_or(raw, vocab::long_key),
        Kind::DoubleKey => n().map_or(raw, vocab::double_key),
        Kind::StringKey => n().map_or(raw, vocab::string_key),
        Kind::Class => n().map_or(raw, vocab::class),
        Kind::Skill => n().map_or(raw, vocab::skill),
        Kind::LongValue => match (n(), whole(q.lines.get(line + 1))) {
            (Some(v), Some(k)) => vocab::value_of(k, v),
            _ => raw,
        },
        Kind::YesNo => match raw.trim() {
            "0" => "No".to_owned(),
            _ => "Yes".to_owned(),
        },
        _ => raw,
    }
}

/// A requirement in plain words.
#[must_use]
pub fn words(q: &LootReq) -> String {
    let l = |i: usize| q.lines.get(i).cloned().unwrap_or_default();
    let n = |i: usize| whole(q.lines.get(i));
    let key = |i: usize| n(i).map_or_else(|| l(i), vocab::long_key);
    let value = || match (n(0), n(1)) {
        (Some(v), Some(k)) => vocab::value_of(k, v),
        _ => l(0),
    };
    match q.ty {
        0 => format!("a spell matching \"{}\"", l(0)),
        1 => format!(
            "{} matches \"{}\"",
            n(1).map_or_else(|| l(1), vocab::string_key),
            l(0)
        ),
        2 => format!("{} at most {}", key(1), value()),
        3 => format!("{} at least {}", key(1), value()),
        4 => format!(
            "{} at most {}",
            n(1).map_or_else(|| l(1), vocab::double_key),
            l(0)
        ),
        5 => format!(
            "{} at least {}",
            n(1).map_or_else(|| l(1), vocab::double_key),
            l(0)
        ),
        7 => format!("class {}", n(0).map_or_else(|| l(0), vocab::class)),
        8 => format!("at least {} spells", l(0)),
        9 if l(1).trim().is_empty() => format!("at least {} spells matching \"{}\"", l(2), l(0)),
        9 => format!(
            "at least {} spells matching \"{}\" and not \"{}\"",
            l(2),
            l(0),
            l(1)
        ),
        10 => format!("least damage at least {}", l(0)),
        11 => format!("{} has {}", key(1), value()),
        12 => format!("{} is {}", key(1), value()),
        13 => format!("{} is not {}", key(1), value()),
        1000 => format!(
            "your {} at least {}",
            n(1).map_or_else(|| l(1), vocab::skill),
            l(0)
        ),
        1001 => format!("at least {} free pack slots", l(0)),
        1002 => format!("your level at least {}", l(0)),
        1003 => format!("your level at most {}", l(0)),
        1004 => format!(
            "your base {} from {} to {}",
            n(0).map_or_else(|| l(0), vocab::skill),
            l(1),
            l(2)
        ),
        2000 => format!("buffed middle damage at least {}", l(0)),
        2001 => format!("buffed missile damage at least {}", l(0)),
        2003 => format!(
            "{} with its cantrips at least {}",
            n(1).map_or_else(|| l(1), vocab::long_key),
            l(0)
        ),
        2005 => format!(
            "{} with its cantrips at least {}",
            n(1).map_or_else(|| l(1), vocab::double_key),
            l(0)
        ),
        2006 => format!("damage with its tinks left at least {}", l(0)),
        2007 => format!("ratings together at least {}", l(0)),
        2008 => format!(
            "tinks reach melee defense {} and attack {}, then damage {}",
            l(1),
            l(2),
            l(0)
        ),
        7003 => format!(
            "a DreamWeave mod matching \"{}\" with a roll of at least {}",
            l(0),
            l(1)
        ),
        7004 => format!(
            "a DreamWeave mod matching \"{}\" with a number of at least {}",
            l(0),
            l(1)
        ),
        7000..=7002 => {
            let what = type_name(q.ty).to_lowercase();
            if l(0).trim() == "0" {
                format!("not a {what}")
            } else {
                format!("a {what}")
            }
        }
        t => format!(
            "{} ({})",
            type_name(t).to_lowercase(),
            if never_matches(t).is_some() {
                "never matches"
            } else {
                "kept"
            }
        ),
    }
}

/// The rules a search and an action filter leave, by place.
#[must_use]
pub fn shown_rules(doc: &LootDoc, search: &str, action: Option<i64>) -> Vec<usize> {
    let s = search.trim().to_lowercase();
    doc.rules
        .iter()
        .enumerate()
        .filter(|(_, r)| action.is_none_or(|a| a == r.action))
        .filter(|(_, r)| {
            s.is_empty()
                || r.name.to_lowercase().contains(&s)
                || r.words().to_lowercase().contains(&s)
        })
        .map(|(i, _)| i)
        .collect()
}
