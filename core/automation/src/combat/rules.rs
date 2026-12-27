//! Monster rules: what to do with each monster by its name, as the player writes them.

use std::borrow::Cow;
use std::time::Duration;

use pyreal_plugin_api::combat::{DamageType, Height};

use super::PowerMode;

/// The highest priority a rule takes, as RynthAi's does.
pub const TOP_PRIORITY: i32 = 999;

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
    /// A vulnerability of a second damage type the rule names
    /// ([`MonsterRule::second_vulnerability`]); not one of [`Debuff::ALL`].
    SecondVulnerability,
    /// The rule's own debuff at this place in [`MonsterRule::custom_debuffs`]; not one of
    /// [`Debuff::ALL`].
    Custom(u8),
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

    /// [`Self::ALL`] in the order RynthAi casts them.
    pub const CAST_ORDER: [Self; 11] = [
        Self::Imperil,
        Self::Vulnerability,
        Self::Fester,
        Self::Yield,
        Self::Broadside,
        Self::Gravity,
        Self::Corrosion,
        Self::Corruption,
        Self::Destructive,
        Self::Weaken,
        Self::FesteringCurse,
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
            Self::SecondVulnerability => "second-vulnerability",
            Self::Custom(_) => "custom",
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
            Self::SecondVulnerability => "a second Vulnerability",
            Self::Custom(_) => "a debuff of your own",
        }
    }

    /// Whether it is a void curse that does damage over a short time.
    #[must_use]
    pub const fn short_void(self) -> bool {
        matches!(
            self,
            Self::FesteringCurse | Self::Corruption | Self::Destructive | Self::Corrosion
        )
    }

    /// How long it lasts, as RynthAi's `SpellData.txt` has it, where the spell table gives no time.
    #[must_use]
    pub const fn lasts(self) -> Option<Duration> {
        match self {
            Self::Corrosion => Some(Duration::from_secs(16)),
            Self::Corruption => Some(Duration::from_secs(31)),
            _ => None,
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
            Self::Vulnerability | Self::SecondVulnerability => match damage {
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
            // Broadside of a Barn and Gravity Well are these families' seventh levels.
            Self::Broadside => "Defenselessness Other",
            Self::Gravity => "Vulnerability Other",
            Self::Weaken => "Weakening Curse",
            Self::FesteringCurse => "Festering Curse",
            Self::Corruption => "Corruption",
            Self::Destructive => "Destructive Curse",
            Self::Corrosion => "Corrosion",
            Self::Custom(_) => return None,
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
    /// Life Magic's Drain Health and Harm, weighed against the rule's War and Void shapes by
    /// the damage each does a cast and the health a drain gives back.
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
    /// It covers every monster whose name holds `name`, as RynthAi's rules do; off, the one
    /// monster of that name.
    pub part: bool,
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
    /// How its power is picked; [`PowerMode::Set`] takes `power`, or the fight's.
    pub power_mode: PowerMode,
    /// How it is fought.
    pub style: Style,
    /// The spell shapes it may be fought with; empty casts bolts, as a new RynthAi rule does.
    pub shapes: Vec<super::Shape>,
    /// Attack spells are cast at it. Off, a caster only debuffs it, while a melee or missile
    /// weapon still swings, as with a RynthAi rule that has no shape box on.
    pub spells: bool,
    /// A vulnerability of this type is cast too, after the one of the damage it is fought with.
    pub second_vulnerability: Option<DamageType>,
    /// The off hand while fighting it, where it differs from the fight's.
    pub off_hand: Option<super::OffHand>,
    /// The shield or weapon of this name goes in the off hand while fighting it, beside a
    /// one-handed weapon; it decides over `off_hand`.
    pub off_hand_item: Option<String>,
    /// A match expression, as VTank and RynthAi write them ([`super::expression`]): the rule
    /// covers a monster it holds for (and, with a name, whose name the name covers too).
    pub expression: String,
    /// Pull it away from where it stands before fighting it (RynthAi's Kite "Pull away");
    /// `Some(false)` fights it in place; `None` as the rule for anything else says (off there).
    pub kite: Option<bool>,
    /// The element of the combat pet summoned for it; `None` as the rule for anything else, the
    /// settings' pet element or the weakness table choose.
    pub pet_damage: Option<DamageType>,
    /// Spells of the player's own cast after the debuffs, by name: a full name casts that spell,
    /// a family's name the best of it known ("Incantation of", then VII down to I).
    pub custom_debuffs: Vec<String>,
}

impl Default for MonsterRule {
    fn default() -> Self {
        Self {
            name: String::new(),
            part: false,
            priority: 1,
            attack: true,
            damage: None,
            weapon: WeaponChoice::Default,
            debuffs: Vec::new(),
            debuff_over: 0,
            height: None,
            power: None,
            power_mode: PowerMode::Set,
            style: Style::Auto,
            shapes: Vec::new(),
            spells: true,
            second_vulnerability: None,
            off_hand: None,
            off_hand_item: None,
            expression: String::new(),
            kite: None,
            pet_damage: None,
            custom_debuffs: Vec::new(),
        }
    }
}

impl MonsterRule {
    /// The rule for monsters no other rule names.
    #[must_use]
    pub fn anything_else() -> Self {
        Self::default()
    }

    /// The spell shapes it casts: those named, else bolts alone.
    #[must_use]
    pub fn shapes_cast(&self) -> &[super::Shape] {
        if self.shapes.is_empty() {
            &[super::Shape::Bolt]
        } else {
            &self.shapes
        }
    }

    /// Whether this is the rule for anything else.
    #[must_use]
    pub fn is_default(&self) -> bool {
        self.name.trim().is_empty() && !self.matches_by_expression()
    }

    /// Whether it covers monsters by a match expression.
    #[must_use]
    pub fn matches_by_expression(&self) -> bool {
        !self.expression.trim().is_empty()
    }

    /// Whether its name covers a monster of `name`: the whole name, or with `part` a part of it.
    /// A rule with no name covers none by name.
    #[must_use]
    pub fn names(&self, name: &str) -> bool {
        let own = self.name.trim();
        !own.is_empty()
            && if self.part {
                holds_part(name, own)
            } else {
                name.trim().eq_ignore_ascii_case(own)
            }
    }

    /// Whether it covers `m`, by its expression and its name; `false` for a rule with no
    /// expression, which covers by name alone.
    #[must_use]
    pub fn expression_holds(&self, m: &super::Monster, with: &super::expression::Matching) -> bool {
        if !self.matches_by_expression() || !super::expression::holds(&self.expression, m, with) {
            return false;
        }
        let name = self.name.trim();
        name.is_empty()
            || if self.part {
                holds_part(&m.name, name)
            } else {
                m.name.trim().eq_ignore_ascii_case(name)
            }
    }

    /// Casts `debuff`, or does not; a new one goes in by [`Debuff::CAST_ORDER`].
    pub fn set_debuff(&mut self, debuff: Debuff, on: bool) {
        if !on {
            self.debuffs.retain(|d| *d != debuff);
            return;
        }
        if self.debuffs.contains(&debuff) {
            return;
        }
        let rank = |d: Debuff| Debuff::CAST_ORDER.iter().position(|o| *o == d);
        let at = self
            .debuffs
            .iter()
            .position(|d| rank(*d) > rank(debuff))
            .unwrap_or(self.debuffs.len());
        self.debuffs.insert(at, debuff);
    }

    /// The custom debuffs, trimmed, with the empty ones left out.
    pub fn own_debuffs(&self) -> impl Iterator<Item = &str> {
        self.custom_debuffs
            .iter()
            .map(|d| d.trim())
            .filter(|d| !d.is_empty())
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
        } else if self.name.trim().is_empty() {
            self.expression.trim()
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
        if self.attack && !self.spells {
            s.push_str(" A caster only debuffs it. A melee or missile weapon still attacks it.");
        }
        match self.power_mode {
            PowerMode::Set => {}
            PowerMode::High => s.push_str(" Attack it at full power."),
            PowerMode::Reckless => s.push_str(" Attack it recklessly."),
            PowerMode::Variable => s.push_str(" Vary the power of attacks on it."),
            PowerMode::RecklessVariable => {
                s.push_str(" Attack it recklessly, with a varied power.");
            }
        }
        if self.part && !self.is_default() {
            s.push_str(&format!(
                " It covers every monster with {} in its name.",
                self.name.trim()
            ));
        }
        if let Some(t) = self.second_vulnerability {
            s.push_str(&format!(
                " Cast a {} vulnerability too.",
                t.name().to_lowercase()
            ));
        }
        if let Some(item) = self
            .off_hand_item
            .as_deref()
            .filter(|i| !i.trim().is_empty())
        {
            s.push_str(&format!(" Off hand: the {}.", item.trim()));
        } else if let Some(o) = self.off_hand {
            s.push_str(&format!(" Off hand: {}.", o.key()));
        }
        let own: Vec<&str> = self.own_debuffs().collect();
        if !self.debuffs.is_empty() || !own.is_empty() {
            let mut names: Vec<&str> = self.debuffs.iter().map(|d| d.name()).collect();
            names.extend(own);
            s.push_str(&format!(" Debuff with {} first", and_list(&names)));
            if self.debuff_over > 0 {
                s.push_str(&format!(" when it has over {} health", self.debuff_over));
            }
            s.push('.');
        }
        match self.kite {
            Some(true) => s.push_str(" Pull it away from where it stands first."),
            Some(false) => s.push_str(" Fight it where it stands."),
            None => {}
        }
        if let Some(p) = self.pet_damage {
            s.push_str(&format!(
                " Summon a {} pet for it.",
                p.name().to_lowercase()
            ));
        }
        if self.matches_by_expression() {
            s.push_str(&format!(
                " It covers the monsters {} holds for.",
                self.expression.trim()
            ));
        }
        s
    }
}

/// Of `rules`, the one with the longest name, the first of those as long.
fn longest<'a>(rules: impl Iterator<Item = &'a MonsterRule>) -> Option<&'a MonsterRule> {
    rules.fold(None, |best: Option<&MonsterRule>, r| match best {
        Some(b) if b.name.trim().len() >= r.name.trim().len() => Some(b),
        _ => Some(r),
    })
}

/// Whether `name` holds `part`, case aside.
fn holds_part(name: &str, part: &str) -> bool {
    let (name, part) = (name.trim().as_bytes(), part.trim().as_bytes());
    !part.is_empty()
        && name
            .windows(part.len())
            .any(|w| w.eq_ignore_ascii_case(part))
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

/// The player's monster rules, read as RynthAi's `MonsterRuleMatch` reads them: of the rules
/// whose name covers a monster's, the one with the longest name decides (the first of those as
/// long); with none, the first rule with no name whose match expression holds; and the rule for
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

    /// [`Self::new`] for the rules a player plays by and edits: the rule for anything else has
    /// no "as the fight says" to fall back on, so left unsaid its weapon is the best of the
    /// listed ones, as a new Default row is in RynthAi and the Monsters window.
    #[must_use]
    pub fn for_play(rules: Vec<MonsterRule>) -> Self {
        let mut rules = Self::new(rules);
        for r in rules.rules.iter_mut().filter(|r| r.is_default()) {
            if r.weapon == WeaponChoice::Default {
                r.weapon = WeaponChoice::Auto;
            }
        }
        rules
    }

    /// The rule deciding a monster of `name`, by name alone: a rule with a match expression
    /// decides only where the monster itself is known ([`Self::rule_of`]).
    #[must_use]
    pub fn rule_for(&self, name: &str) -> &MonsterRule {
        longest(
            self.rules
                .iter()
                .filter(|r| !r.matches_by_expression() && r.names(name)),
        )
        .unwrap_or_else(|| self.anything_else())
    }

    /// The rule deciding `m`: of the rules whose name covers its name, and whose match
    /// expression holds for it where they have one, the one with the longest name; with none,
    /// the first rule with no name whose match expression holds; else the rule for anything
    /// else.
    #[must_use]
    pub fn rule_of(&self, m: &super::Monster, with: &super::expression::Matching) -> &MonsterRule {
        let holds = |r: &&MonsterRule| {
            !r.matches_by_expression() || super::expression::holds(&r.expression, m, with)
        };
        longest(self.rules.iter().filter(|r| r.names(&m.name)).filter(holds))
            .or_else(|| {
                self.rules
                    .iter()
                    .find(|r| r.name.trim().is_empty() && r.matches_by_expression() && holds(r))
            })
            .unwrap_or_else(|| self.anything_else())
    }

    /// The rule for anything else.
    fn anything_else(&self) -> &MonsterRule {
        self.rules
            .iter()
            .find(|r| r.is_default())
            .unwrap_or_else(|| {
                static ANY: std::sync::OnceLock<MonsterRule> = std::sync::OnceLock::new();
                ANY.get_or_init(MonsterRule::anything_else)
            })
    }

    /// The rule deciding a monster of `name`, as it is fought: what a named rule leaves unsaid
    /// is filled in from the rule for anything else, as RynthAi's Default row decides it. That
    /// is the best of the listed weapons, where anything else picks so; the off hand; and how
    /// it is fought, unless the rule names its weapon, which settles that. A weapon the rule
    /// for anything else names is taken where the fight picks the weapon, after a slayer.
    #[must_use]
    pub fn fought_by(&self, name: &str) -> Cow<'_, MonsterRule> {
        self.filled(self.rule_for(name))
    }

    /// [`Self::fought_by`] for `m` itself, its match expressions read.
    #[must_use]
    pub fn fought_of(
        &self,
        m: &super::Monster,
        with: &super::expression::Matching,
    ) -> Cow<'_, MonsterRule> {
        self.filled(self.rule_of(m, with))
    }

    /// `rule` with what it leaves unsaid filled in from the rule for anything else.
    fn filled<'a>(&'a self, rule: &'a MonsterRule) -> Cow<'a, MonsterRule> {
        if rule.is_default() {
            return Cow::Borrowed(rule);
        }
        let any = self.default_rule();
        let weapon = rule.weapon == WeaponChoice::Default && any.weapon == WeaponChoice::Auto;
        let off_hand = rule.off_hand.is_none()
            && rule.off_hand_item.is_none()
            && (any.off_hand.is_some() || any.off_hand_item.is_some());
        let style = rule.style == Style::Auto
            && any.style != Style::Auto
            && !matches!(rule.weapon, WeaponChoice::Named(_));
        let kite = rule.kite.is_none() && any.kite.is_some();
        let pet = rule.pet_damage.is_none() && any.pet_damage.is_some();
        if !(weapon || off_hand || style || kite || pet) {
            return Cow::Borrowed(rule);
        }
        let mut filled = rule.clone();
        if weapon {
            filled.weapon = WeaponChoice::Auto;
        }
        if off_hand {
            filled.off_hand = any.off_hand;
            filled.off_hand_item.clone_from(&any.off_hand_item);
        }
        if style {
            filled.style = any.style;
        }
        if kite {
            filled.kite = any.kite;
        }
        if pet {
            filled.pet_damage = any.pet_damage;
        }
        Cow::Owned(filled)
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
