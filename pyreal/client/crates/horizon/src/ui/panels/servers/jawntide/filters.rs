//! The search of a JawnTide mule: the filter words `/mule search` takes, and the command a page's
//! choices make. An item must match every filter; words of its own are looked for in names,
//! spells, sets and ratings.

/// A choice of a filter: what the page calls it, and the server's word for it.
pub type Choice = (&'static str, &'static str);

pub const TYPES: [Choice; 15] = [
    ("Armor", "armor"),
    ("Shield", "shield"),
    ("Clothing", "clothing"),
    ("Jewelry", "jewelry"),
    ("Weapon", "weapon"),
    ("Melee Weapon", "melee"),
    ("Missile Weapon", "missile"),
    ("Magic Caster", "caster"),
    ("Salvage", "salvage"),
    ("Gem", "gem"),
    ("Food", "food"),
    ("Key", "key"),
    ("Mana Stone", "manastone"),
    ("Spell Component", "component"),
    ("Miscellaneous", "misc"),
];

pub const SKILLS: [Choice; 8] = [
    ("Heavy", "heavy"),
    ("Light", "light"),
    ("Finesse", "finesse"),
    ("Two Handed", "2h"),
    ("Missile", "missile"),
    ("War Magic", "war"),
    ("Void Magic", "void"),
    ("Life Magic", "life"),
];

pub const WEAPONS: [Choice; 11] = [
    ("Sword", "sword"),
    ("Axe", "axe"),
    ("Mace", "mace"),
    ("Spear", "spear"),
    ("Dagger", "dagger"),
    ("Staff", "staff"),
    ("Unarmed", "unarmed"),
    ("Two Handed", "2h"),
    ("Bow", "bow"),
    ("Crossbow", "crossbow"),
    ("Thrown", "thrown"),
];

pub const SLOTS: [Choice; 17] = [
    ("Head", "head"),
    ("Chest", "chest"),
    ("Abdomen", "abdomen"),
    ("Upper Arms", "upperarms"),
    ("Lower Arms", "lowerarms"),
    ("Hands", "hands"),
    ("Upper Legs", "upperlegs"),
    ("Lower Legs", "lowerlegs"),
    ("Feet", "feet"),
    ("Shield", "shield"),
    ("Necklace", "necklace"),
    ("Bracelet", "bracelet"),
    ("Ring", "ring"),
    ("Trinket", "trinket"),
    ("Cloak", "cloak"),
    ("Shirt", "shirt"),
    ("Pants", "pants"),
];

pub const DAMAGE: [Choice; 8] = [
    ("Slashing", "slash"),
    ("Piercing", "pierce"),
    ("Bludgeoning", "bludgeon"),
    ("Cold", "cold"),
    ("Fire", "fire"),
    ("Acid", "acid"),
    ("Electric", "electric"),
    ("Nether", "nether"),
];

pub const IMBUES: [Choice; 14] = [
    ("Critical Strike", "cs"),
    ("Crippling Blow", "cb"),
    ("Armor Rending", "ar"),
    ("Slash Rending", "slash"),
    ("Pierce Rending", "pierce"),
    ("Bludgeon Rending", "bludgeon"),
    ("Cold Rending", "cold"),
    ("Fire Rending", "fire"),
    ("Acid Rending", "acid"),
    ("Electric Rending", "electric"),
    ("Nether Rending", "nether"),
    ("Melee Defense", "melee"),
    ("Missile Defense", "missile"),
    ("Magic Defense", "magic"),
];

/// What a number filter compares.
pub const NUMBERS: [Choice; 17] = [
    ("Weapon skill needed", "wield"),
    ("Level needed", "level"),
    ("Armor Level", "al"),
    ("Damage", "dmg"),
    ("Workmanship", "work"),
    ("Times tinkered", "tinks"),
    ("Value", "value"),
    ("Arcane Lore needed", "lore"),
    ("Number of spells", "spells"),
    ("Damage rating", "dr"),
    ("Damage Resist rating", "drr"),
    ("Crit Damage rating", "cd"),
    ("Crit Damage Resist rating", "cdr"),
    ("Crit rating", "crit"),
    ("Crit Resist rating", "critr"),
    ("Healing Boost rating", "heal"),
    ("Vitality rating", "vit"),
];

pub const COMPARISONS: [Choice; 5] = [
    ("at least", ">="),
    ("at most", "<="),
    ("is", "="),
    ("more than", ">"),
    ("less than", "<"),
];

/// The command that shows everything in the mule again.
pub const CLEAR: &str = "/mule search";

/// A spell an item must have, or must not.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Spell {
    pub without: bool,
    pub text: String,
}

/// A number to compare: places in [`NUMBERS`] and [`COMPARISONS`], and what was typed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Number {
    pub of: usize,
    pub compare: usize,
    pub typed: String,
}

/// A search as the page's boxes hold it. A choice is a place in its table; none is any.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Search {
    pub words: String,
    pub kind: Option<usize>,
    pub skill: Option<usize>,
    pub weapon: Option<usize>,
    pub slot: Option<usize>,
    pub damage: Option<usize>,
    pub imbue: Option<usize>,
    pub material: String,
    pub set: String,
    pub spells: Vec<Spell>,
    pub numbers: Vec<Number>,
}

/// A typed value after a filter's colon, in quotes where it has a space.
fn value(text: &str) -> Option<String> {
    let text = text.replace('"', "");
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match text.as_str() {
        "" => None,
        t if t.contains(' ') => Some(format!("\"{t}\"")),
        _ => Some(text),
    }
}

impl Search {
    /// Empty boxes, with a line for a spell and one for a number.
    #[must_use]
    pub fn blank() -> Self {
        Self {
            spells: vec![Spell::default()],
            numbers: vec![Number::default()],
            ..Self::default()
        }
    }

    /// The command that searches the open mule, or why it cannot go.
    ///
    /// # Errors
    /// What the player must change first.
    pub fn command(&self) -> Result<String, &'static str> {
        let mut out: Vec<String> = Vec::new();
        for (key, table, chosen) in [
            ("type", TYPES.as_slice(), self.kind),
            ("skill", &SKILLS, self.skill),
            ("weapon", &WEAPONS, self.weapon),
            ("slot", &SLOTS, self.slot),
            ("element", &DAMAGE, self.damage),
            ("imbue", &IMBUES, self.imbue),
        ] {
            if let Some((_, word)) = chosen.and_then(|i| table.get(i)) {
                out.push(format!("{key}:{word}"));
            }
        }
        for (key, typed) in [("material", &self.material), ("set", &self.set)] {
            out.extend(value(typed).map(|v| format!("{key}:{v}")));
        }
        for spell in &self.spells {
            let not = if spell.without { "-" } else { "" };
            out.extend(value(&spell.text).map(|v| format!("{not}spell:{v}")));
        }
        for number in &self.numbers {
            let typed = number.typed.trim().replace(',', "");
            if typed.is_empty() {
                continue;
            }
            let plain = typed.chars().all(|c| c.is_ascii_digit() || c == '.');
            if !plain || typed.parse::<f64>().is_err() {
                return Err("Enter a number, such as 420.");
            }
            if let (Some((_, of)), Some((_, compare))) =
                (NUMBERS.get(number.of), COMPARISONS.get(number.compare))
            {
                out.push(format!("{of}{compare}{typed}"));
            }
        }
        out.extend(self.words.split_whitespace().map(str::to_owned));
        if out.is_empty() {
            return Err("Choose a filter or enter a word to look for.");
        }
        Ok(format!("{CLEAR} {}", out.join(" ")))
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Number, Search, Spell, COMPARISONS, DAMAGE, IMBUES, NUMBERS, SKILLS, SLOTS, TYPES, WEAPONS,
    };

    fn at(table: &[super::Choice], word: &str) -> usize {
        table
            .iter()
            .position(|c| c.1 == word)
            .expect("in the table")
    }

    #[test]
    fn the_choices_make_the_search_the_server_reads() {
        let search = Search {
            kind: Some(at(&TYPES, "weapon")),
            skill: Some(at(&SKILLS, "heavy")),
            weapon: Some(at(&WEAPONS, "sword")),
            damage: Some(at(&DAMAGE, "slash")),
            spells: vec![Spell {
                without: false,
                text: "legendary".into(),
            }],
            numbers: vec![
                Number {
                    of: at(&NUMBERS, "wield"),
                    compare: at(&COMPARISONS, "="),
                    typed: "420".into(),
                },
                Number {
                    of: at(&NUMBERS, "cd"),
                    compare: at(&COMPARISONS, ">="),
                    typed: " 2 ".into(),
                },
            ],
            ..Search::default()
        };
        assert_eq!(
            search.command().as_deref(),
            Ok("/mule search type:weapon skill:heavy weapon:sword element:slash spell:legendary wield=420 cd>=2")
        );
    }

    #[test]
    fn typed_values_are_quoted_and_a_minus_leaves_items_out() {
        let search = Search {
            words: "  taper  ".into(),
            slot: Some(at(&SLOTS, "chest")),
            imbue: Some(at(&IMBUES, "cs")),
            material: "\"green garnet\"".into(),
            set: "Defender's".into(),
            spells: vec![
                Spell {
                    without: true,
                    text: "epic  blood thirst".into(),
                },
                Spell::default(),
            ],
            ..Search::default()
        };
        assert_eq!(
            search.command().as_deref(),
            Ok("/mule search slot:chest imbue:cs material:\"green garnet\" set:Defender's -spell:\"epic blood thirst\" taper")
        );
    }

    #[test]
    fn an_empty_search_or_a_bad_number_is_not_sent() {
        assert!(Search::default().command().is_err());
        for typed in ["4x", "-4", "1.2.3", "1e5"] {
            let search = Search {
                numbers: vec![Number {
                    typed: typed.into(),
                    ..Number::default()
                }],
                ..Search::default()
            };
            assert!(search.command().is_err(), "{typed}");
        }
    }
}
