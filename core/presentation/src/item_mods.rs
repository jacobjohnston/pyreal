//! DreamWeave's item mods, read from an item's Use text.
//!
//! DreamWeave sends an item's gear mods, weapon mods and knot traits, and its cloak, jewelry and
//! tool lines, only as text: a "Property Details:" block and a "Weapon Mods:" block at the end of
//! the Use string, one "- " line each. [`read`] turns each line into a [`Line`] with its name, its
//! roll, what it does and the first number of that. [`totals`] adds up what several items carry
//! and [`compare`] sets an item's lines beside those of what is worn.
//!
//! A line of no known kind still reads: by its shape when it has a name, as a sentence when it
//! has none. Nothing here asks which world the text came from: the interface does.

/// The headings the server writes over the two blocks.
pub const DETAILS: &str = "Property Details:";
pub const WEAPON_MODS: &str = "Weapon Mods:";

/// The summed rolls a weapon's mods need for each aura, the highest first.
pub const AURAS: [(u32, &str); 3] = [(375, "God"), (350, "Elite"), (300, "Exceptional")];

/// The summed rolls past which some gear mods stop adding: three perfect rolls.
pub const STACK_CAP: u32 = 300;

/// The named lines that count or list something and are no bonus.
const FACTS: [&str; 6] = [
    "Mod Capacity",
    "Uses remaining",
    "Aspects",
    "Tinkers",
    "Your worn armor",
    "Cannot",
];

/// The longest a line's name is taken to be, in bytes: past it a colon is a sentence's.
const LONGEST_NAME: usize = 48;

/// Which block a line stands in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Block {
    #[default]
    Details,
    WeaponMods,
}

/// What a line is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    /// A gear mod: it says whether it works without its class ability.
    GearMod,
    /// A rolled line of the details block that names no ability: a knot trait.
    Trait,
    /// A line of the weapon mods block, but its tinkers and its Paragon summary.
    WeaponMod,
    /// A named line with a number that is no mod: a jewelry aspect's share, a cloak's armor.
    Bonus,
    /// A named line that counts or lists: the mod capacity, the tinkers, the uses left.
    Fact,
    /// A sentence with no name.
    #[default]
    Note,
}

/// Whether a gear mod works without its class ability.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Ability {
    /// The line does not say.
    #[default]
    Unsaid,
    /// "Works without the ability".
    Free,
    /// "Requires Multishot trained": the ability's name.
    Requires(String),
}

/// One line of a block.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Line {
    pub block: Block,
    pub kind: Kind,
    /// The line as the server wrote it, its dash included.
    pub text: String,
    /// "Deadeye"; empty for a sentence.
    pub name: String,
    /// The words in brackets after the name on a summoner's caster: "Summon", "You + Summon".
    pub tag: Option<String>,
    /// How near the roll is to the mod's best, in percent.
    pub roll: Option<u32>,
    /// Where the roll's brackets stand in `text`, in bytes.
    pub roll_at: Option<(usize, usize)>,
    /// What it does, in the server's words, without the notes that close the line.
    pub effect: String,
    /// The first number of the effect, without its sign.
    pub value: Option<f64>,
    /// What follows that number with no space: "%", "pp", "s", "m", "x" or nothing.
    pub unit: String,
    /// The number lowers something ("-5% stamina and mana usage").
    pub lowers: bool,
    pub ability: Ability,
    /// Where the ability's note stands in `text`, its brackets included, in bytes.
    pub ability_at: Option<(usize, usize)>,
    /// A Paragon weapon's note: "rolled 80% + Paragon 10%", "Paragon".
    pub paragon: Option<String>,
    /// A Drift Lock holds the mod.
    pub locked: bool,
}

impl Line {
    /// Whether it is a mod: a gear mod, a weapon mod or a knot trait.
    #[must_use]
    pub const fn is_mod(&self) -> bool {
        matches!(self.kind, Kind::GearMod | Kind::Trait | Kind::WeaponMod)
    }

    /// Whether two items are compared by it: a mod or a bonus with a number.
    #[must_use]
    pub const fn compared(&self) -> bool {
        self.value.is_some() && (self.is_mod() || matches!(self.kind, Kind::Bonus))
    }

    /// The roll the weapon's aura counts: a Paragon weapon's own roll, without its gems.
    #[must_use]
    pub fn own_roll(&self) -> Option<u32> {
        match self.paragon.as_deref() {
            Some("Paragon") => None,
            Some(note) => note
                .strip_prefix("rolled ")
                .and_then(|r| r.split('%').next())
                .and_then(|r| r.parse().ok()),
            None => self.roll,
        }
    }

    /// Its number as the server writes it: "+20.88%", "-5%", "86".
    #[must_use]
    pub fn shown_value(&self) -> String {
        self.value
            .map(|v| signed(v, self.lowers, &self.unit))
            .unwrap_or_default()
    }
}

/// `v` with at most three decimals, none it does not need.
#[must_use]
pub fn number(v: f64) -> String {
    let s = format!("{v:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    let s = if s == "-0" { "0" } else { s };
    s.to_owned()
}

/// `v` as an effect writes it: its sign (`lowers` turns it), the number and its unit.
fn signed(v: f64, lowers: bool, unit: &str) -> String {
    let sign = if (v < 0.0) != lowers { '-' } else { '+' };
    format!("{sign}{}{unit}", number(v.abs()))
}

/// The lines of the two blocks in `use_text`, in the server's order; none when it has no block.
#[must_use]
pub fn read(use_text: &str) -> Vec<Line> {
    let mut out = Vec::new();
    let mut block = None;
    for raw in use_text.split('\n') {
        let text = raw.trim_end_matches('\r');
        match text.trim() {
            DETAILS => block = Some(Block::Details),
            WEAPON_MODS => block = Some(Block::WeaponMods),
            // A blank line ends a block; the next heading opens the other.
            "" => block = None,
            _ => out.extend(block.map(|b| line(b, text))),
        }
    }
    out
}

/// One line of `block`, as the server wrote it.
#[must_use]
pub fn line(block: Block, text: &str) -> Line {
    let mut l = Line {
        block,
        text: text.to_owned(),
        ..Line::default()
    };
    let lead = text.len() - text.trim_start().len();
    let dash = if text[lead..].starts_with("- ") { 2 } else { 0 };
    let body_at = lead + dash;
    let body = text[body_at..].trim_end();
    let Some((head, rest)) = split_name(body) else {
        // "Life Rending" is an imbue's name; any other is a sentence.
        body.clone_into(&mut l.effect);
        set_number(&mut l);
        return l;
    };
    // "Name (Summon) [83%]": the roll, then the tag, close the head.
    let mut name = head;
    if let Some((before, roll)) = name
        .strip_suffix("%]")
        .and_then(|h| h.rsplit_once(" ["))
        .and_then(|(b, r)| Some((b, r.parse::<u32>().ok()?)))
    {
        l.roll = Some(roll);
        l.roll_at = Some((body_at + before.len() + 1, body_at + name.len()));
        name = before;
    }
    if let Some((before, tag)) = name
        .strip_suffix(')')
        .and_then(|h| h.rsplit_once(" ("))
        .filter(|(b, _)| !b.is_empty())
    {
        l.tag = Some(tag.to_owned());
        name = before;
    }
    name.clone_into(&mut l.name);
    // The notes that close the line come off its end, the last first.
    let effect_at = body_at + body.len() - rest.len();
    let mut effect = rest;
    while let Some((before, note)) = effect.strip_suffix(')').and_then(|e| e.rsplit_once(" (")) {
        let at = (
            effect_at + before.len() + 1,
            effect_at + before.len() + note.len() + 3,
        );
        if note == "Works without the ability" {
            l.ability = Ability::Free;
            l.ability_at = Some(at);
        } else if let Some(a) = note
            .strip_prefix("Requires ")
            .and_then(|n| n.strip_suffix(" trained"))
        {
            l.ability = Ability::Requires(a.to_owned());
            l.ability_at = Some(at);
        } else if note == "Paragon" || (note.starts_with("rolled ") && note.contains("Paragon")) {
            l.paragon = Some(note.to_owned());
        } else if note == "Locked" {
            l.locked = true;
        } else {
            break;
        }
        effect = before;
    }
    effect.clone_into(&mut l.effect);
    set_number(&mut l);
    l.kind = if block == Block::WeaponMods {
        if l.name == "Tinkers" || l.name.starts_with("Paragon ") {
            Kind::Fact
        } else {
            Kind::WeaponMod
        }
    } else if l.ability != Ability::Unsaid {
        Kind::GearMod
    } else if l.roll.is_some() {
        Kind::Trait
    } else if l.value.is_none()
        || FACTS.contains(&l.name.as_str())
        || l.name.ends_with(|c: char| c.is_ascii_digit())
    {
        Kind::Fact
    } else {
        Kind::Bonus
    };
    l
}

/// A line's head and what follows its colon, when it opens with a name.
fn split_name(body: &str) -> Option<(&str, &str)> {
    let (head, rest) = match body.split_once(": ") {
        Some(parts) => parts,
        None => (body.strip_suffix(':')?, ""),
    };
    (!head.is_empty() && head.len() <= LONGEST_NAME && !head.contains(',')).then_some((head, rest))
}

/// The first number of `l`'s effect, with its sign and unit.
fn set_number(l: &mut Line) {
    let e = l.effect.as_str();
    let Some(at) = e.find(|c: char| c.is_ascii_digit()) else {
        return;
    };
    let digits = e[at..]
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .map_or(e.len(), |n| at + n);
    let Ok(v) = e[at..digits].trim_end_matches('.').parse::<f64>() else {
        return;
    };
    l.value = Some(v);
    l.lowers = e[..at].ends_with('-');
    let unit: String = e[digits..]
        .chars()
        .take_while(|c| *c == '%' || c.is_alphabetic())
        .collect();
    if unit.chars().count() <= 2 {
        l.unit = unit;
    }
}

/// What several items carry of one mod or bonus.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Total {
    pub name: String,
    pub kind: Kind,
    /// The effect in the first item's words.
    pub effect: String,
    /// The numbers added up; `None` when the effect has none.
    pub value: Option<f64>,
    pub unit: String,
    pub lowers: bool,
    /// The rolls added up.
    pub rolls: u32,
    pub ability: Ability,
    /// The items that carry it, by their place in the list given, with each one's line.
    pub items: Vec<(usize, Line)>,
}

impl Total {
    /// The added number as the server would write it: "+4.64%".
    #[must_use]
    pub fn shown_value(&self) -> String {
        self.value
            .map(|v| signed(v, self.lowers, &self.unit))
            .unwrap_or_default()
    }

    /// The effect with the added number in place of the first item's: "+4.64% missile damage".
    #[must_use]
    pub fn shown_effect(&self) -> String {
        let Some((_, first)) = self.items.first().filter(|_| self.value.is_some()) else {
            return self.effect.clone();
        };
        let (one, all) = (first.shown_value(), self.shown_value());
        // An effect that opens with no sign ("60 armor") keeps none.
        let (one, all) = if self.effect.contains(&one) {
            (one.as_str(), all.as_str())
        } else {
            (&one[1..], &all[1..])
        };
        if self.effect.contains(one) {
            self.effect.replacen(one, all, 1)
        } else {
            all.to_owned()
        }
    }
}

/// The mods and bonuses of `items` added up by name, in the order they are first met.
#[must_use]
pub fn totals(items: &[&[Line]]) -> Vec<Total> {
    let mut out: Vec<Total> = Vec::new();
    for (i, lines) in items.iter().enumerate() {
        for l in lines.iter().filter(|l| l.is_mod() || l.kind == Kind::Bonus) {
            let at = out
                .iter()
                .position(|t| t.kind == l.kind && t.name.eq_ignore_ascii_case(&l.name));
            let t = if let Some(at) = at {
                &mut out[at]
            } else {
                out.push(Total {
                    name: l.name.clone(),
                    kind: l.kind,
                    effect: l.effect.clone(),
                    unit: l.unit.clone(),
                    lowers: l.lowers,
                    ability: l.ability.clone(),
                    ..Total::default()
                });
                out.last_mut().expect("just pushed")
            };
            if let Some(v) = l.value {
                t.value = Some(t.value.unwrap_or(0.0) + v);
            }
            t.rolls += l.roll.unwrap_or(0);
            t.items.push((i, l.clone()));
        }
    }
    out
}

/// A weapon's mod rolls added up as its aura counts them; `None` when it has no weapon mod.
#[must_use]
pub fn weapon_rolls(lines: &[Line]) -> Option<u32> {
    let mut rolls = lines
        .iter()
        .filter(|l| l.kind == Kind::WeaponMod)
        .peekable();
    rolls.peek()?;
    Some(rolls.filter_map(Line::own_roll).sum())
}

/// The aura a weapon's summed rolls earn.
#[must_use]
pub fn aura(rolls: u32) -> Option<&'static str> {
    AURAS
        .iter()
        .find(|(least, _)| rolls >= *least)
        .map(|(_, name)| *name)
}

/// How one mod or bonus of an item compares with the same of what is worn.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Difference {
    pub name: String,
    /// The item's number and the worn items' together; 0 where one has none of it.
    pub item: f64,
    pub worn: f64,
    pub unit: String,
    pub lowers: bool,
    /// The item has more (`Some(true)`) or less; `None` when they are the same.
    pub better: Option<bool>,
}

impl Difference {
    /// The item's number as the server writes it.
    #[must_use]
    pub fn shown_item(&self) -> String {
        signed(self.item, self.lowers, &self.unit)
    }

    /// How much more the item has, signed as the effect is.
    #[must_use]
    pub fn shown_by(&self) -> String {
        signed(self.item - self.worn, self.lowers, &self.unit)
    }
}

/// Every mod and bonus `item` or the `worn` items have, the item's first in its order, and
/// which has more. The worn items' numbers are added up.
#[must_use]
pub fn compare(item: &[Line], worn: &[&[Line]]) -> Vec<Difference> {
    fn numbered(lines: &[&[Line]]) -> Vec<Total> {
        let all = totals(lines).into_iter();
        all.filter(|t| t.value.is_some()).collect()
    }
    let (mine, theirs) = (numbered(&[item]), numbered(worn));
    let same = |a: &Total, b: &Total| a.name.eq_ignore_ascii_case(&b.name);
    let row = |t: &Total, item: f64, worn: f64| Difference {
        name: t.name.clone(),
        item,
        worn,
        unit: t.unit.clone(),
        lowers: t.lowers,
        better: ((item - worn).abs() > 1e-9).then_some(item > worn),
    };
    let mut out: Vec<Difference> = mine
        .iter()
        .map(|t| {
            let worn = theirs
                .iter()
                .filter(|w| same(w, t))
                .filter_map(|w| w.value)
                .sum();
            row(t, t.value.unwrap_or(0.0), worn)
        })
        .collect();
    for w in &theirs {
        if !mine.iter().any(|t| same(t, w)) && !out.iter().any(|d| d.name == w.name) {
            out.push(row(w, 0.0, w.value.unwrap_or(0.0)));
        }
    }
    out
}

/// Whether a search's words name a mod of `lines`: every word but a closing number must begin
/// a word of one mod's name, and that mod's roll must be at least the number.
#[must_use]
pub fn named(lines: &[Line], words: &str) -> bool {
    let mut words: Vec<String> = words.split_whitespace().map(str::to_lowercase).collect();
    let least = words
        .last()
        .and_then(|w| w.trim_end_matches('%').parse::<u32>().ok());
    if least.is_some() {
        words.pop();
    }
    lines.iter().filter(|l| l.is_mod()).any(|l| {
        let name: Vec<String> = l
            .name
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(str::to_lowercase)
            .collect();
        words.iter().all(|w| name.iter().any(|n| n.starts_with(w)))
            && least.is_none_or(|least| l.roll.is_some_and(|r| r >= least))
    })
}

#[cfg(test)]
#[path = "item_mods_tests.rs"]
mod tests;
