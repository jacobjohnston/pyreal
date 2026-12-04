//! Monster rules: what to do with each monster by its name, as the player writes them.

use pyreal_plugin_api::combat::{DamageType, Height};

/// A debuff a rule casts on a monster before fighting it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Debuff {
    /// The vulnerability of the damage type it is fought with.
    Vulnerability,
    Imperil,
    Yield,
    Fester,
    Broadside,
    Gravity,
    Weaken,
    FesteringCurse,
    Corruption,
    Destructive,
    Corrosion,
}

impl Debuff {
    pub const ALL: [Self; 11] = [
        Self::Vulnerability,
        Self::Imperil,
        Self::Yield,
        Self::Fester,
        Self::Broadside,
        Self::Gravity,
        Self::Weaken,
        Self::FesteringCurse,
        Self::Corruption,
        Self::Destructive,
        Self::Corrosion,
    ];

    /// Its word in the settings file.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Vulnerability => "vulnerability",
            Self::Imperil => "imperil",
            Self::Yield => "yield",
            Self::Fester => "fester",
            Self::Broadside => "broadside",
            Self::Gravity => "gravity",
            Self::Weaken => "weaken",
            Self::FesteringCurse => "festering",
            Self::Corruption => "corruption",
            Self::Destructive => "destructive",
            Self::Corrosion => "corrosion",
        }
    }

    /// Its name for the player.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Vulnerability => "Vulnerability",
            Self::Imperil => "Imperil",
            Self::Yield => "Magic Yield",
            Self::Fester => "Fester",
            Self::Broadside => "Broadside of a Barn",
            Self::Gravity => "Gravity Well",
            Self::Weaken => "Weakening Curse",
            Self::FesteringCurse => "Festering Curse",
            Self::Corruption => "Corruption",
            Self::Destructive => "Destructive Curse",
            Self::Corrosion => "Corrosion",
        }
    }

    #[must_use]
    pub fn from_key(word: &str) -> Option<Self> {
        let w = word.trim().to_ascii_lowercase();
        Self::ALL
            .into_iter()
            .find(|d| d.key() == w || d.name().eq_ignore_ascii_case(&w))
            .or(match w.as_str() {
                "vuln" => Some(Self::Vulnerability),
                _ => None,
            })
    }

    /// The spell family it casts, by its name in the spell table (the vulnerability of
    /// `damage`).
    #[must_use]
    pub fn family(self, damage: DamageType) -> Option<&'static str> {
        Some(match self {
            Self::Vulnerability => match damage {
                DamageType::Fire => "Fire Vulnerability Other",
                DamageType::Cold => "Cold Vulnerability Other",
                DamageType::Acid => "Acid Vulnerability Other",
                DamageType::Lightning => "Lightning Vulnerability Other",
                DamageType::Slash => "Blade Vulnerability Other",
                DamageType::Pierce => "Piercing Vulnerability Other",
                DamageType::Bludgeon => "Bludgeoning Vulnerability Other",
                _ => return None,
            },
            Self::Imperil => "Imperil Other",
            Self::Yield => "Magic Yield Other",
            Self::Fester => "Fester Other",
            Self::Broadside => "Broadside of a Barn",
            Self::Gravity => "Gravity Well",
            Self::Weaken => "Weakening Curse",
            Self::FesteringCurse => "Festering Curse",
            Self::Corruption => "Corruption",
            Self::Destructive => "Destructive Curse",
            Self::Corrosion => "Corrosion",
        })
    }
}

/// What weapon a rule fights with.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum WeaponChoice {
    /// The fight's own setting (the weapon held, or the one the settings name).
    #[default]
    Default,
    /// The weapon of the player's list that strikes with the rule's damage type best.
    Auto,
    /// The item of this name in the pack.
    Named(String),
}

/// How a rule fights: the weapon's way, or with a caster by one school.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Style {
    /// As the weapon chosen fights.
    #[default]
    Auto,
    Melee,
    Missile,
    /// War Magic bolts, streaks, arcs, rings, blasts and walls.
    War,
    /// Void Magic's nether spells.
    Void,
    /// Life Magic's Drain Health and Harm.
    Drain,
}

impl Style {
    pub const ALL: [Self; 6] = [
        Self::Auto,
        Self::Melee,
        Self::Missile,
        Self::War,
        Self::Void,
        Self::Drain,
    ];

    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Melee => "melee",
            Self::Missile => "missile",
            Self::War => "war",
            Self::Void => "void",
            Self::Drain => "drain",
        }
    }

    #[must_use]
    pub fn from_key(word: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|s| s.key().eq_ignore_ascii_case(word.trim()))
    }

    /// It fights with a caster.
    #[must_use]
    pub fn casts(self) -> bool {
        matches!(self, Self::War | Self::Void | Self::Drain)
    }
}

/// One monster rule.
#[derive(Debug, Clone, PartialEq)]
pub struct MonsterRule {
    /// The monster's name; empty for the rule for anything else.
    pub name: String,
    /// Higher is fought first; -1 leaves it alone.
    pub priority: i32,
    /// Attack it; off, it is only debuffed.
    pub attack: bool,
    /// The damage type it is fought with; `None` picks it.
    pub damage: Option<DamageType>,
    pub weapon: WeaponChoice,
    /// Cast before fighting it, in this order.
    pub debuffs: Vec<Debuff>,
    /// Debuff only a monster with at least this much health, where its health is known.
    pub debuff_over: u32,
    /// The attack height and power for it, where they differ from the fight's.
    pub height: Option<Height>,
    pub power: Option<u8>,
    /// How it is fought.
    pub style: Style,
    /// The spell shapes it may be fought with; empty for any.
    pub shapes: Vec<super::Shape>,
}

impl Default for MonsterRule {
    fn default() -> Self {
        Self {
            name: String::new(),
            priority: 1,
            attack: true,
            damage: None,
            weapon: WeaponChoice::Default,
            debuffs: Vec::new(),
            debuff_over: 0,
            height: None,
            power: None,
            style: Style::Auto,
            shapes: Vec::new(),
        }
    }
}

impl MonsterRule {
    /// The rule for monsters no other rule names.
    #[must_use]
    pub fn anything_else() -> Self {
        Self::default()
    }

    /// Whether this is the rule for anything else.
    #[must_use]
    pub fn is_default(&self) -> bool {
        self.name.trim().is_empty()
    }

    /// Whether it leaves the monster alone.
    #[must_use]
    pub const fn ignores(&self) -> bool {
        self.priority < 0
    }

    /// Its name for the player: the monster's name, or "Anything else".
    #[must_use]
    pub fn title(&self) -> &str {
        if self.is_default() {
            "Anything else"
        } else {
            &self.name
        }
    }

    /// What it says to do, in a sentence.
    #[must_use]
    pub fn sentence(&self) -> String {
        if self.ignores() {
            return "Leave it alone.".into();
        }
        let mut s = if self.attack {
            format!("Fight it at priority {}", self.priority)
        } else {
            format!("Only debuff it, at priority {}", self.priority)
        };
        if let Some(d) = self.damage {
            s.push_str(&format!(" with {} damage", d.name().to_lowercase()));
        }
        match &self.weapon {
            WeaponChoice::Named(n) => s.push_str(&format!(", using the {n}")),
            WeaponChoice::Auto => s.push_str(", using the best of your weapons for it"),
            WeaponChoice::Default => {}
        }
        s.push('.');
        if !self.debuffs.is_empty() {
            let names: Vec<&str> = self.debuffs.iter().map(|d| d.name()).collect();
            s.push_str(&format!(" Debuff with {} first", and_list(&names)));
            if self.debuff_over > 0 {
                s.push_str(&format!(" when it has over {} health", self.debuff_over));
            }
            s.push('.');
        }
        s
    }
}

/// "a, b and c".
#[must_use]
pub fn and_list(items: &[&str]) -> String {
    match items {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// The player's monster rules: the first rule for a monster's name decides, and the rule for
/// anything else decides the rest.
#[derive(Debug, Clone, PartialEq)]
pub struct MonsterRules {
    pub rules: Vec<MonsterRule>,
}

impl Default for MonsterRules {
    fn default() -> Self {
        Self {
            rules: vec![MonsterRule::anything_else()],
        }
    }
}

impl MonsterRules {
    /// The rules, with a rule for anything else added when none is given.
    #[must_use]
    pub fn new(mut rules: Vec<MonsterRule>) -> Self {
        if !rules.iter().any(MonsterRule::is_default) {
            rules.push(MonsterRule::anything_else());
        }
        Self { rules }
    }

    /// The rule deciding a monster of `name`.
    #[must_use]
    pub fn rule_for(&self, name: &str) -> &MonsterRule {
        let name = name.trim();
        self.rules
            .iter()
            .find(|r| !r.is_default() && r.name.trim().eq_ignore_ascii_case(name))
            .or_else(|| self.rules.iter().find(|r| r.is_default()))
            .unwrap_or_else(|| {
                static ANY: std::sync::OnceLock<MonsterRule> = std::sync::OnceLock::new();
                ANY.get_or_init(MonsterRule::anything_else)
            })
    }

    /// The rule for anything else.
    #[must_use]
    pub fn default_rule(&self) -> &MonsterRule {
        self.rule_for("")
    }

    /// The rules for named monsters.
    #[must_use]
    pub fn named(&self) -> usize {
        self.rules.iter().filter(|r| !r.is_default()).count()
    }
}
