//! What a players' file brings, in the engine's terms: each feature's table as the character's
//! file keeps it ([`super::layout`]), what was left out and why, and the names to check against
//! the world.

use std::collections::BTreeMap;

/// The kind of file read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    #[default]
    Usd,
    RynthSettings,
    RynthMonsters,
    Pyreal,
}

impl Kind {
    /// The kind in words, for the window.
    #[must_use]
    pub const fn words(self) -> &'static str {
        match self {
            Self::Usd => "A Virindi Tank settings profile",
            Self::RynthSettings => "A RynthAi settings profile",
            Self::RynthMonsters => "A RynthAi monster list",
            Self::Pyreal => "Pyreal settings",
        }
    }
}

/// Something in the file that does not come in, by its name in the file, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeftOut {
    pub name: String,
    pub why: String,
}

/// The parts of the settings the window counts and the export ticks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Part {
    Monsters,
    BuffProfiles,
    BuffChanges,
    BuffedItems,
    Heal,
    ItemLists,
    Options,
}

impl Part {
    pub const ALL: [Self; 7] = [
        Self::Monsters,
        Self::BuffProfiles,
        Self::BuffChanges,
        Self::BuffedItems,
        Self::Heal,
        Self::ItemLists,
        Self::Options,
    ];

    /// The part's name in the window.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Monsters => "Monster rules",
            Self::BuffProfiles => "Auto-Buff profiles",
            Self::BuffChanges => "Buffs added and left out",
            Self::BuffedItems => "Items to keep buffed",
            Self::Heal => "Kits, potions and food for Auto-Heal",
            Self::ItemLists => "Item lists",
            Self::Options => "Options",
        }
    }

    /// The keys of the feature tables this part holds: `(table, key)`.
    #[must_use]
    pub const fn keys(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::Monsters => &[("auto_combat", "monster")],
            Self::BuffProfiles => &[("auto_buff", "profiles")],
            Self::BuffChanges => &[("auto_buff", "extra"), ("auto_buff", "skip")],
            Self::BuffedItems => &[("auto_buff", "item")],
            Self::Heal => &[("auto_heal", "item"), ("auto_heal", "methods")],
            Self::ItemLists => &[("items", "assist"), ("items", "use")],
            Self::Options => &[],
        }
    }

    /// The part a table's key belongs to; [`Part::Options`] for any key no list part holds.
    #[must_use]
    pub fn of(table: &str, key: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|p| p.keys().iter().any(|(t, k)| *t == table && *k == key))
            .unwrap_or(Self::Options)
    }
}

/// The feature tables a file may set, with the feature each belongs to.
pub const SECTIONS: [(&str, pyreal_plugin_api::BotFeature); 10] = {
    use pyreal_plugin_api::BotFeature as F;
    [
        ("auto_combat", F::Combat),
        ("auto_buff", F::SelfBuff),
        ("auto_heal", F::Vitals),
        ("auto_loot", F::Loot),
        ("auto_sell", F::VendorTrip),
        ("follow", F::Follow),
        ("items", F::Vitals),
        ("keep_hunting", F::CombatUnattended),
        ("hunt", F::CombatRoute),
        // Only a meta's new fellowship is acted on.
        ("fellowship", F::Macros),
    ]
};

/// Keys never imported or exported: the character's own switches and kept state, and anything
/// naming other players or what they said.
pub const PRIVATE_KEYS: [&str; 9] = [
    "on", "kept", "lists", "friends", "ignore", "ledger", "buyers", "tells", "chat",
];

/// Words that make a key private wherever they are in it: a key or password, the Shop's ledger
/// and buyers, other players' tells and chat.
const PRIVATE_WORDS: [&str; 8] = [
    "key", "token", "secret", "password", "ledger", "buyer", "tell", "chat",
];

/// Whether a key is never imported or exported: one of [`PRIVATE_KEYS`], or one naming a key, a
/// ledger, buyers, tells or chat.
#[must_use]
pub fn is_private(key: &str) -> bool {
    let k = key.to_ascii_lowercase();
    PRIVATE_KEYS.contains(&k.as_str()) || PRIVATE_WORDS.iter().any(|w| k.contains(w))
}

/// A table without its private keys, at every depth.
pub fn strip_private(t: &mut toml::Table) {
    t.retain(|k, _| !is_private(k));
    for (_, v) in t.iter_mut() {
        match v {
            toml::Value::Table(inner) => strip_private(inner),
            toml::Value::Array(rows) => {
                for r in rows.iter_mut() {
                    if let toml::Value::Table(inner) = r {
                        strip_private(inner);
                    }
                }
            }
            _ => {}
        }
    }
}

/// A file a RynthAi profile had loaded, by its name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Loaded {
    Route(String),
    Loot(String),
    Meta(String),
}

/// What a file brings.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Bundle {
    pub kind: Kind,
    /// Each feature's table, by its name in the character's file.
    pub sections: BTreeMap<String, toml::Table>,
    pub left_out: Vec<LeftOut>,
    /// The options set, by the name the file gives them.
    pub options: Vec<String>,
    /// Names the world may not have: `(what, name)`, `what` one of `monster`, `spell`, `item`.
    pub names: Vec<(&'static str, String)>,
    /// The features the file has switched on or off.
    pub switches: Vec<(pyreal_plugin_api::BotFeature, bool)>,
    /// What this computer keeps for every character, by RynthAi's name; a switch is 0 or 1.
    pub display: Vec<(&'static str, f64)>,
    /// The route, loot profile and meta it had loaded, to choose where the folder has them.
    pub loaded: Vec<Loaded>,
}

impl Bundle {
    #[must_use]
    pub fn new(kind: Kind) -> Self {
        Self {
            kind,
            ..Self::default()
        }
    }

    /// Set `key` in feature table `section`.
    pub fn set(&mut self, section: &str, key: &str, value: impl Into<toml::Value>) {
        self.sections
            .entry(section.to_owned())
            .or_default()
            .insert(key.to_owned(), value.into());
    }

    /// Set `key` in the table `sub` of feature table `section`.
    pub fn set_in(&mut self, section: &str, sub: &str, key: &str, value: impl Into<toml::Value>) {
        let t = self.sections.entry(section.to_owned()).or_default();
        if let toml::Value::Table(inner) = t
            .entry(sub.to_owned())
            .or_insert_with(|| toml::Value::Table(toml::Table::new()))
        {
            inner.insert(key.to_owned(), value.into());
        }
    }

    /// Add a row to the list `key` of `section`.
    pub fn push(&mut self, section: &str, key: &str, row: impl Into<toml::Value>) {
        let t = self.sections.entry(section.to_owned()).or_default();
        let list = t
            .entry(key.to_owned())
            .or_insert_with(|| toml::Value::Array(Vec::new()));
        if let toml::Value::Array(a) = list {
            a.push(row.into());
        }
    }

    pub fn leave_out(&mut self, name: impl Into<String>, why: impl Into<String>) {
        self.left_out.push(LeftOut {
            name: name.into(),
            why: why.into(),
        });
    }

    /// How many of `part` the file brings: rows of a list, or options set.
    #[must_use]
    pub fn count(&self, part: Part) -> usize {
        if part == Part::Options {
            return self.options.len();
        }
        part.keys()
            .iter()
            .filter_map(|(t, k)| self.sections.get(*t).and_then(|s| s.get(*k)))
            .map(|v| match v {
                toml::Value::Array(a) => a.len(),
                _ => 1,
            })
            .sum()
    }

    /// The features whose settings the file sets.
    #[must_use]
    pub fn features(&self) -> Vec<pyreal_plugin_api::BotFeature> {
        let mut out = Vec::new();
        for (s, f) in SECTIONS {
            if self.sections.get(s).is_some_and(|t| !t.is_empty()) && !out.contains(&f) {
                out.push(f);
            }
        }
        out
    }
}

/// What the world and the character know of names, to mark what a file names that this world
/// doesn't have. Each answer is `None` when it can't be told (no data for it yet).
pub trait WorldNames {
    /// Whether this world has a creature of this name.
    fn creature(&self, _name: &str) -> Option<bool> {
        None
    }
    /// Whether this world's spells have a family of this name.
    fn family(&self, _name: &str) -> Option<bool> {
        None
    }
    /// The family of spell `id`, by its name in this world.
    fn family_of_spell(&self, _id: i64) -> Option<String> {
        None
    }
    /// The families of spell category `id`, by their names in this world.
    fn families_of_category(&self, _id: i64) -> Vec<String> {
        Vec::new()
    }
    /// The first spell of the family named `name`.
    fn spell_of_family(&self, _name: &str) -> Option<i64> {
        None
    }
    /// The name of the character's item `id`.
    fn item_name(&self, _id: i64) -> Option<String> {
        None
    }
    /// The id of the character's item named `name`.
    fn item_id(&self, _name: &str) -> Option<i64> {
        None
    }
}

/// Nothing known: every name kept as the file gives it, none marked.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoNames;

impl WorldNames for NoNames {}

/// A table from `(key, value)` pairs.
#[must_use]
pub fn table<const N: usize>(pairs: [(&str, toml::Value); N]) -> toml::Table {
    pairs.into_iter().map(|(k, v)| (k.to_owned(), v)).collect()
}
