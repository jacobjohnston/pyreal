//! Auto-Heal: restores health, stamina or mana when one falls below the player's line, using only
//! the methods this character can use now: healing kits when Healing is trained, Life Magic
//! spells it knows and has components for, potions and elixirs, and food.
//!
//! Each vital's list is worked out afresh from the character (its skills, its spells and its
//! pack), so it follows every change. A method it can't use stays in the list with the reason, and
//! a vital with nothing to restore it says so. Each method carries its chance of working: a kit's
//! from the Healing skill, the kit's bonus and the amount missing, a spell's from Life Magic.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use pyreal_plugin_api::{AutoDomain, BotFeature};

use crate::action::{Action, ActionKind};
use crate::activity::{Activity, After, Answer, Priority, Report, Step, Toggle, View, Want};
use crate::character::{Character, School, Stance};
use crate::clock::Budget;
use crate::command::Command;
use crate::components;

/// The Healing skill, as the skill table numbers it.
pub const HEALING: u32 = 0x15;

/// A vital.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Vital {
    Health,
    Stamina,
    Mana,
}

impl Vital {
    /// In the order they are seen to: health first.
    pub const ALL: [Self; 3] = [Self::Health, Self::Stamina, Self::Mana];

    /// Its name in a sentence ("health").
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Health => "health",
            Self::Stamina => "stamina",
            Self::Mana => "mana",
        }
    }

    /// Its name at the start of a sentence ("Health").
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::Health => "Health",
            Self::Stamina => "Stamina",
            Self::Mana => "Mana",
        }
    }

    /// The vital a word names, as the spell table and the appraisal spell it.
    #[must_use]
    pub fn named(word: &str) -> Option<Self> {
        match word.trim().to_lowercase().as_str() {
            "health" => Some(Self::Health),
            "stamina" => Some(Self::Stamina),
            "mana" => Some(Self::Mana),
            _ => None,
        }
    }

    /// The vital an appraisal's `BoosterEnum` names: 2 health, 4 stamina, 6 mana.
    #[must_use]
    pub const fn of_booster(n: i64) -> Option<Self> {
        match n {
            2 => Some(Self::Health),
            4 => Some(Self::Stamina),
            6 => Some(Self::Mana),
            _ => None,
        }
    }

    /// The character's value of it and the most it can be.
    #[must_use]
    pub const fn of(self, c: &Character) -> (u32, u32) {
        match self {
            Self::Health => c.health,
            Self::Stamina => c.stamina,
            Self::Mana => c.mana,
        }
    }

    /// The name of the kits that restore it.
    #[must_use]
    pub const fn kit(self) -> &'static str {
        match self {
            Self::Health => "Healing Kit",
            Self::Stamina => "Stamina Kit",
            Self::Mana => "Mana Kit",
        }
    }
}

/// What a Life Magic spell does to the caster's vitals, read from its description.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VitalEffect {
    /// "Restores 51-100 points of the caster's Health."
    Restore { vital: Vital, low: u32, high: u32 },
    /// "Drains one-half of the caster's Stamina and gives 150% of that to his/her Mana (maximum
    /// of 200)."
    Move {
        from: Vital,
        to: Vital,
        percent: u32,
        most: Option<u32>,
    },
}

impl VitalEffect {
    /// What a spell's description says it does to the caster's vitals; `None` for anything else
    /// (a spell that harms, a gem's spell).
    #[must_use]
    pub fn read(description: &str) -> Option<Self> {
        let d = description.trim();
        if let Some(rest) = d.strip_prefix("Restores ") {
            let (range, rest) = rest.split_once(" points of the caster's ")?;
            let (low, high) = range.split_once('-')?;
            let vital = Vital::named(rest.trim_end_matches('.'))?;
            return Some(Self::Restore {
                vital,
                low: low.trim().parse().ok()?,
                high: high.trim().parse().ok()?,
            });
        }
        let rest = d.strip_prefix("Drains one-half of the caster's ")?;
        let (from, rest) = rest.split_once(" and gives ")?;
        let (percent, rest) = rest.split_once("% of that to his/her ")?;
        let rest = rest.trim_end_matches('.');
        let (to, most) = match rest.split_once(" (maximum of ") {
            Some((to, m)) => (to, m.trim_end_matches(')').trim().parse().ok()),
            None => (rest, None),
        };
        Some(Self::Move {
            from: Vital::named(from)?,
            to: Vital::named(to)?,
            percent: percent.trim().parse().ok()?,
            most,
        })
    }

    /// What a spell's description says it restores of its target's vitals: "Restores 10-25 points
    /// of the target's Health."; `None` for anything else.
    #[must_use]
    pub fn read_other(description: &str) -> Option<Self> {
        let rest = description.trim().strip_prefix("Restores ")?;
        let (range, rest) = rest.split_once(" points of the target's ")?;
        let (low, high) = range.split_once('-')?;
        Some(Self::Restore {
            vital: Vital::named(rest.trim_end_matches('.'))?,
            low: low.trim().parse().ok()?,
            high: high.trim().parse().ok()?,
        })
    }

    /// The vital it raises.
    #[must_use]
    pub const fn restores(&self) -> Vital {
        match *self {
            Self::Restore { vital, .. } => vital,
            Self::Move { to, .. } => to,
        }
    }
}

/// A Life Magic spell that restores a vital or moves points between vitals.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VitalSpell {
    pub id: u32,
    pub name: String,
    pub level: u32,
    /// The skill it asks for (the spell table's power).
    pub difficulty: u32,
    pub mana: u32,
    pub effect: VitalEffect,
    /// The spell table's component loss in ten-thousandths, for how often a cast burns each
    /// component.
    pub component_loss: u32,
}

/// What kind of thing in the pack restores a vital.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RestorativeKind {
    /// A healing kit: needs the Healing skill.
    Kit,
    /// A potion or an elixir.
    Potion,
    Food,
}

/// A healing kit, potion or food in the pack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Restorative {
    pub id: u32,
    pub name: String,
    pub kind: RestorativeKind,
    /// The vital it restores, when known.
    pub vital: Option<Vital>,
    /// What it restores, or a kit's bonus to the Healing skill, when known.
    pub boost: Option<u32>,
    /// A kit's restoration bonus in percent, when known.
    pub restoration: Option<u32>,
    /// How many there are in the stack.
    pub count: u32,
    /// Its appraisal has been read.
    pub read: bool,
}

/// How an era works out a healing kit's chance: the skill is multiplied by the trained or
/// specialized factor, and the amount missing doubled is multiplied by the combat factor in a
/// fighting stance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KitRules {
    /// In percent: 110 for trained Healing at the end of retail.
    pub trained: u32,
    pub specialized: u32,
    pub combat: u32,
}

impl KitRules {
    /// From the Forces of Nature patch (January 2014) and the May 2014 patch on.
    pub const END_OF_RETAIL: Self = Self {
        trained: 110,
        specialized: 150,
        combat: 110,
    };
    /// Before 2014: the skill as it is, and harder in combat.
    pub const BEFORE_2014: Self = Self {
        trained: 100,
        specialized: 100,
        combat: 130,
    };
}

impl Default for KitRules {
    fn default() -> Self {
        Self::END_OF_RETAIL
    }
}

/// The chance a skill of `skill` beats `difficulty`, on the game's curve for `factor`.
#[must_use]
pub fn skill_chance(skill: u32, difficulty: u32, factor: f64) -> f64 {
    let d = f64::from(skill) - f64::from(difficulty);
    (1.0 - 1.0 / (1.0 + exp(factor * d))).clamp(0.0, 1.0)
}

/// `e` to the `x`, from additions and multiplications only, so it is the same on every host
/// (this crate takes no maths crate): `x` split into halvings of 2 and a small rest whose series
/// is summed. Good to a few parts in 10^15 over the curve's range, which is clamped to +-40.
fn exp(x: f64) -> f64 {
    const LN2: f64 = std::f64::consts::LN_2;
    let x = x.clamp(-40.0, 40.0);
    let mut k = 0i32;
    let mut r = x;
    while r > LN2 / 2.0 {
        r -= LN2;
        k += 1;
    }
    while r < -LN2 / 2.0 {
        r += LN2;
        k -= 1;
    }
    let (mut sum, mut term) = (1.0, 1.0);
    for n in 1..=16 {
        term *= r / f64::from(n);
        sum += term;
    }
    for _ in 0..k.unsigned_abs() {
        sum = if k > 0 { sum * 2.0 } else { sum / 2.0 };
    }
    sum
}

/// The chance a spell of `difficulty` is cast with `skill`.
#[must_use]
pub fn spell_chance(skill: u32, difficulty: u32) -> f64 {
    skill_chance(skill, difficulty, 0.07)
}

/// The chance `kit` restores `missing` points: the Healing skill and the kit's bonus, times the
/// trained or specialized factor, against twice the amount missing, more in a fighting stance.
/// None without the Healing skill.
#[must_use]
pub fn kit_chance(c: &Character, kit: &Restorative, missing: u32) -> f64 {
    let healing = c.skill(HEALING);
    if !healing.trained {
        return 0.0;
    }
    let r = c.kit_rules;
    let factor = if c.specialized.contains(&HEALING) {
        r.specialized
    } else {
        r.trained
    };
    let skill =
        (u64::from(healing.current + kit.boost.unwrap_or(0)) * u64::from(factor) + 50) / 100;
    let combat = if c.stance == Stance::Peace {
        100
    } else {
        r.combat
    };
    let difficulty = (u64::from(missing) * 2 * u64::from(combat) + 50) / 100;
    skill_chance(
        u32::try_from(skill).unwrap_or(u32::MAX),
        u32::try_from(difficulty).unwrap_or(u32::MAX),
        0.03,
    )
}

/// A way of restoring a vital.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Method {
    Kits,
    Spells,
    Potions,
    Food,
}

impl Method {
    pub const ALL: [Self; 4] = [Self::Kits, Self::Spells, Self::Potions, Self::Food];

    /// Its name in the settings file.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Kits => "kits",
            Self::Spells => "spells",
            Self::Potions => "potions",
            Self::Food => "food",
        }
    }

    #[must_use]
    pub fn of_key(key: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|m| m.key().eq_ignore_ascii_case(key.trim()))
    }
}

/// Auto-Heal's settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HealSettings {
    /// Restore health under this percent of its most.
    pub health_below: u32,
    pub stamina_below: u32,
    /// Mana's line; with none, 40 for a character with a magic skill trained, and mana not
    /// watched for one without.
    pub mana_below: Option<u32>,
    /// The order methods are tried in; none follows the skills: a character with Healing starts on
    /// its kits, one without on spells and potions.
    pub order: Option<Vec<Method>>,
    /// A method under this chance in percent gives way to a surer one later in the order.
    pub min_chance: u32,
    /// How far Life Magic must be over a spell's difficulty to choose it over an easier one.
    pub skill_margin: u32,
    /// The kits, potions and food the player named, by name: where the pack holds one of these
    /// for a vital, only those are used for it.
    pub items: Vec<String>,
}

impl Default for HealSettings {
    fn default() -> Self {
        Self {
            health_below: 60,
            stamina_below: 30,
            mana_below: None,
            order: None,
            min_chance: 50,
            skill_margin: 20,
            items: Vec::new(),
        }
    }
}

/// Mana's line when the settings give none, for a character with a magic skill trained.
pub const MANA_BELOW: u32 = 40;

impl HealSettings {
    /// The line of `v` for `c` in percent; `None` when it isn't watched.
    #[must_use]
    pub fn line(&self, v: Vital, c: &Character) -> Option<u32> {
        match v {
            Vital::Health => Some(self.health_below),
            Vital::Stamina => Some(self.stamina_below),
            Vital::Mana => self.mana_below.or_else(|| casts(c).then_some(MANA_BELOW)),
        }
    }

    /// The order methods are tried in for `c`.
    #[must_use]
    pub fn order(&self, c: &Character) -> Vec<Method> {
        if let Some(o) = &self.order {
            let mut v: Vec<Method> = Vec::new();
            for m in o.iter().chain(Method::ALL.iter()) {
                if !v.contains(m) {
                    v.push(*m);
                }
            }
            return v;
        }
        if c.skill(HEALING).trained {
            vec![Method::Kits, Method::Spells, Method::Potions, Method::Food]
        } else {
            vec![Method::Spells, Method::Potions, Method::Food, Method::Kits]
        }
    }
}

/// Whether `c` has a magic skill trained.
fn casts(c: &Character) -> bool {
    [
        School::War,
        School::Life,
        School::Item,
        School::Creature,
        School::Void,
    ]
    .into_iter()
    .any(|s| c.skill(s.skill()).trained)
}

/// What a usable method does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    /// A healing kit used on oneself.
    Kit(u32),
    /// A potion drunk or food eaten.
    Item(u32),
    Cast(u32),
}

/// A method this character can use now for one vital.
#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    pub method: Method,
    /// What it uses ("Gifted Healing Kit", "Heal Self VI").
    pub what: String,
    /// Its chance of working, 0 to 1.
    pub chance: f64,
    pub act: Act,
    /// For a spell, about how many casts of it alone the components carried last.
    pub casts_left: Option<u32>,
}

impl Choice {
    /// Its chance in whole percent.
    #[must_use]
    pub fn percent(&self) -> u32 {
        // The chance is between 0 and 1.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let p = (self.chance * 100.0).round() as u32;
        p.min(100)
    }

    /// How the row names it: with its chance, for one that can fail.
    #[must_use]
    pub fn label(&self) -> String {
        match (self.method, self.casts_left) {
            (Method::Spells, Some(n)) if n >= 1000 => format!(
                "{} ({} percent chance, over 1000 casts left)",
                self.what,
                self.percent()
            ),
            (Method::Spells, Some(1)) => {
                format!(
                    "{} ({} percent chance, 1 cast left)",
                    self.what,
                    self.percent()
                )
            }
            (Method::Spells, Some(n)) => format!(
                "{} ({} percent chance, about {n} casts left)",
                self.what,
                self.percent()
            ),
            (Method::Kits | Method::Spells, _) => {
                format!("{} ({} percent chance)", self.what, self.percent())
            }
            (Method::Potions | Method::Food, _) => self.what.clone(),
        }
    }
}

/// Why a method can't be used for a vital now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unusable {
    /// Healing isn't trained: no kit at all.
    NoHealing,
    /// Life Magic isn't trained: no spell at all.
    NoLifeMagic,
    /// No kit for the vital in the pack.
    NoKit(Vital),
    /// The character knows no spell for the vital.
    NoSpell(Vital),
    /// No wand, staff or orb is held.
    NoCaster,
    /// Too little mana for the spells it knows.
    NoMana {
        spell: String,
        needs: u32,
    },
    /// Fewer of a component carried than the spell's formula lists.
    NoComponent {
        spell: String,
        component: String,
        carried: u32,
    },
    /// The spells it knows move points from a vital that would end under its line.
    SourceLow {
        spell: String,
        from: Vital,
    },
    NoPotion(Vital),
    NoFood(Vital),
}

impl Unusable {
    /// The sentence the row and the log give.
    #[must_use]
    pub fn sentence(&self) -> String {
        match self {
            Self::NoHealing => {
                "Healing Kits need the Healing skill, which this character hasn't trained."
                    .to_owned()
            }
            Self::NoLifeMagic => {
                "Life Magic spells need the Life Magic skill, which this character hasn't trained."
                    .to_owned()
            }
            Self::NoKit(v) => format!("No {} is in the pack.", v.kit()),
            Self::NoSpell(v) => format!(
                "This character doesn't know a spell that restores {}.",
                v.name()
            ),
            Self::NoCaster => {
                "Spells need a wand, staff or orb in hand, and none is held.".to_owned()
            }
            // Without the mana it has, which changes every moment and would say it again each time.
            Self::NoMana { spell, needs } => {
                format!("{spell} needs {needs} mana, more than this character has now.")
            }
            Self::NoComponent {
                spell,
                component,
                carried: 0,
            } => format!("{spell} is skipped because no {component} is left."),
            Self::NoComponent {
                spell, component, ..
            } => format!(
                "{spell} is skipped because it takes more {} than are left.",
                crate::buff::plural(component)
            ),
            Self::SourceLow { spell, from } => {
                format!("{spell} would take {} under its line.", from.name())
            }
            Self::NoPotion(v) => format!("No potion that restores {} is in the pack.", v.name()),
            Self::NoFood(v) => format!("No food that restores {} is in the pack.", v.name()),
        }
    }

    /// Whether it says the character lacks a skill or a spell, rather than lacking something for
    /// now: those are said on the row whatever else works.
    #[must_use]
    pub const fn lasting(&self) -> bool {
        matches!(self, Self::NoHealing | Self::NoLifeMagic)
    }

    /// Whether it says the pack holds nothing of its kind.
    const fn pack_empty(&self) -> bool {
        matches!(self, Self::NoKit(_) | Self::NoPotion(_) | Self::NoFood(_))
    }
}

/// One vital's list: what restores it now, in order, and what can't and why.
#[derive(Debug, Clone, PartialEq)]
pub struct VitalPlan {
    pub vital: Vital,
    /// Its line in percent; `None` when it isn't watched.
    pub line: Option<u32>,
    pub held: bool,
    /// Its value and the most it can be.
    pub value: (u32, u32),
    /// The methods usable now, in the order tried.
    pub usable: Vec<Choice>,
    /// The methods that can't be used, in the order tried, and why.
    pub unusable: Vec<(Method, Unusable)>,
}

impl VitalPlan {
    /// Whether it is under its line.
    #[must_use]
    pub fn low(&self) -> bool {
        let (cur, most) = self.value;
        self.line
            .is_some_and(|l| most > 0 && u64::from(cur) * 100 < u64::from(most) * u64::from(l))
    }

    /// The method used now: the first in order at least `min_chance` sure, else the surest.
    #[must_use]
    pub fn choice(&self, min_chance: u32) -> Option<&Choice> {
        self.usable
            .iter()
            .find(|c| c.percent() >= min_chance)
            .or_else(|| {
                self.usable
                    .iter()
                    .max_by(|a, b| a.chance.total_cmp(&b.chance))
            })
    }

    /// The sentence for a watched vital nothing can restore: "Nothing can restore stamina: no
    /// Healing, no stamina spells, no potions or food."
    #[must_use]
    pub fn nothing(&self) -> Option<String> {
        if self.line.is_none() || !self.usable.is_empty() {
            return None;
        }
        let v = self.vital.name();
        let has = |u: &Unusable| self.unusable.iter().any(|(_, x)| x == u);
        let kits = if has(&Unusable::NoHealing) {
            "no Healing".to_owned()
        } else {
            format!("no {}s", self.vital.kit())
        };
        let spells = if has(&Unusable::NoLifeMagic) || has(&Unusable::NoSpell(self.vital)) {
            format!("no {v} spells")
        } else {
            format!("no {v} spell it can cast now")
        };
        Some(format!(
            "Nothing can restore {v}: {kits}, {spells}, no potions or food."
        ))
    }
}

/// The amount of `v` missing for `c`: what is missing now when under the line, else what will be
/// missing when it reaches the line.
fn missing(c: &Character, v: Vital, line: Option<u32>) -> u32 {
    let (cur, most) = v.of(c);
    let now = most.saturating_sub(cur);
    let at_line = line.map_or(0, |l| {
        u32::try_from(u64::from(most) * u64::from(100u32.saturating_sub(l)) / 100).unwrap_or(0)
    });
    now.max(at_line)
}

/// `items` keeping, for each kind and vital, only those `names` names where the pack holds any.
fn preferred(items: Vec<Restorative>, names: &[String]) -> Vec<Restorative> {
    if names.is_empty() {
        return items;
    }
    let named = |r: &Restorative| names.iter().any(|n| n.eq_ignore_ascii_case(&r.name));
    let groups: BTreeSet<(RestorativeKind, Option<Vital>)> = items
        .iter()
        .filter(|r| named(r))
        .map(|r| (r.kind, r.vital))
        .collect();
    items
        .into_iter()
        .filter(|r| named(r) || !groups.contains(&(r.kind, r.vital)))
        .collect()
}

/// Each restorative's vital and boost, from its own appraisal or another of the same name's.
fn known(c: &Character) -> Vec<Restorative> {
    let read: BTreeMap<&str, &Restorative> = c
        .restoratives
        .iter()
        .filter(|r| r.read)
        .map(|r| (r.name.as_str(), r))
        .collect();
    c.restoratives
        .iter()
        .map(|r| {
            let mut r = r.clone();
            if !r.read {
                if let Some(o) = read.get(r.name.as_str()) {
                    r.vital = o.vital;
                    r.boost = o.boost;
                    r.restoration = o.restoration;
                }
            }
            r
        })
        .collect()
}

/// The component `spell` can't be cast without now, if any: one the character carries fewer of
/// than its formula lists.
fn component_lacking(c: &Character, spell: u32) -> Option<u32> {
    components::lacking(c, spell)
}

/// About how many casts of `spell` alone the components carried last, by how often each burns;
/// `None` when nothing it takes burns or components aren't needed.
fn casts_left(c: &Character, spell: &VitalSpell) -> Option<u32> {
    let cast = components::cast_of(c, spell);
    // A spell castable now lasts at least this one cast.
    components::casts_left(c, &cast).map(|(_, n)| components::whole(n).max(1))
}

/// The best spell for `v`, or why there is none.
fn spell_for(
    c: &Character,
    s: &HealSettings,
    v: Vital,
    lines: &BTreeMap<Vital, Option<u32>>,
) -> Result<Choice, Unusable> {
    spell_among(c, s, v, lines, &c.book.catalogue.vital_spells)
}

/// The best spell to restore another character's `v`, chosen as Auto-Heal chooses its own: Life
/// Magic trained, a caster held, the hardest spell the skill casts reliably with the mana and the
/// components for it, with its chance of working.
///
/// # Errors
/// Why there is none.
pub fn spell_for_other(c: &Character, s: &HealSettings, v: Vital) -> Result<Choice, Unusable> {
    spell_among(
        c,
        s,
        v,
        &BTreeMap::new(),
        &c.book.catalogue.other_vital_spells,
    )
}

/// The best of `spells` for `v`, or why there is none.
fn spell_among(
    c: &Character,
    s: &HealSettings,
    v: Vital,
    lines: &BTreeMap<Vital, Option<u32>>,
    spells: &BTreeMap<u32, VitalSpell>,
) -> Result<Choice, Unusable> {
    let life = c.skill(School::Life.skill());
    if !life.trained {
        return Err(Unusable::NoLifeMagic);
    }
    let cat = &c.book.catalogue;
    let mut known: Vec<&VitalSpell> = spells
        .values()
        .filter(|sp| sp.effect.restores() == v && c.book.knows(sp.id))
        .collect();
    if known.is_empty() {
        return Err(Unusable::NoSpell(v));
    }
    if c.caster.is_none() {
        return Err(Unusable::NoCaster);
    }
    // Restoring spells before moving ones, then the hardest the skill casts reliably first.
    known.sort_by_key(|sp| {
        (
            matches!(sp.effect, VitalEffect::Move { .. }),
            life.current < sp.difficulty + s.skill_margin,
            std::cmp::Reverse(sp.difficulty),
        )
    });
    let mut why = None;
    for sp in known {
        if let VitalEffect::Move { from, .. } = sp.effect {
            // After the drain the source keeps half: it must still be over its own line.
            let (cur, most) = from.of(c);
            let line = lines.get(&from).copied().flatten().unwrap_or(0);
            if most == 0 || u64::from(cur) * 50 < u64::from(most) * u64::from(line) {
                why.get_or_insert(Unusable::SourceLow {
                    spell: sp.name.clone(),
                    from,
                });
                continue;
            }
        }
        if sp.mana > c.mana.0 {
            why.get_or_insert(Unusable::NoMana {
                spell: sp.name.clone(),
                needs: sp.mana,
            });
            continue;
        }
        if let Some(comp) = component_lacking(c, sp.id) {
            why.get_or_insert(Unusable::NoComponent {
                spell: sp.name.clone(),
                component: cat.component_name(comp),
                carried: c.components.get(&comp).copied().unwrap_or(0),
            });
            continue;
        }
        return Ok(Choice {
            method: Method::Spells,
            what: sp.name.clone(),
            chance: spell_chance(life.current, sp.difficulty),
            act: Act::Cast(sp.id),
            casts_left: casts_left(c, sp),
        });
    }
    Err(why.unwrap_or(Unusable::NoSpell(v)))
}

/// The potion or food for `v` that best fits `missing`: the smallest that covers it, else the
/// biggest.
fn item_for(
    items: &[Restorative],
    kind: RestorativeKind,
    v: Vital,
    missing: u32,
) -> Option<&Restorative> {
    let mut of: Vec<&Restorative> = items
        .iter()
        .filter(|r| r.kind == kind && r.vital == Some(v))
        .collect();
    of.sort_by_key(|r| (r.boost.unwrap_or(0), r.id));
    of.iter()
        .find(|r| r.boost.unwrap_or(0) >= missing)
        .or_else(|| of.last())
        .copied()
}

/// Every vital's list for `c`: what restores it now, in order, with its chance, and what can't
/// and why. `held` are the vitals the player holds.
#[must_use]
pub fn plans(c: &Character, s: &HealSettings, held: &BTreeSet<Vital>) -> Vec<VitalPlan> {
    let items = preferred(known(c), &s.items);
    let order = s.order(c);
    let lines: BTreeMap<Vital, Option<u32>> =
        Vital::ALL.iter().map(|v| (*v, s.line(*v, c))).collect();
    Vital::ALL
        .iter()
        .map(|&v| {
            let line = lines[&v];
            let lack = missing(c, v, line);
            let mut usable = Vec::new();
            let mut unusable = Vec::new();
            for &m in &order {
                let got: Result<Choice, Unusable> = match m {
                    Method::Kits => {
                        if c.skill(HEALING).trained {
                            items
                                .iter()
                                .filter(|r| r.kind == RestorativeKind::Kit && r.vital == Some(v))
                                .map(|k| (k, kit_chance(c, k, lack)))
                                .max_by(|a, b| a.1.total_cmp(&b.1).then(b.0.id.cmp(&a.0.id)))
                                .map(|(k, chance)| Choice {
                                    method: m,
                                    what: k.name.clone(),
                                    chance,
                                    act: Act::Kit(k.id),
                                    casts_left: None,
                                })
                                .ok_or(Unusable::NoKit(v))
                        } else {
                            Err(Unusable::NoHealing)
                        }
                    }
                    Method::Spells => spell_for(c, s, v, &lines),
                    Method::Potions => item_for(&items, RestorativeKind::Potion, v, lack)
                        .map(|r| Choice {
                            method: m,
                            what: r.name.clone(),
                            chance: 1.0,
                            act: Act::Item(r.id),
                            casts_left: None,
                        })
                        .ok_or(Unusable::NoPotion(v)),
                    Method::Food => item_for(&items, RestorativeKind::Food, v, lack)
                        .map(|r| Choice {
                            method: m,
                            what: r.name.clone(),
                            chance: 1.0,
                            act: Act::Item(r.id),
                            casts_left: None,
                        })
                        .ok_or(Unusable::NoFood(v)),
                };
                match got {
                    Ok(ch) => usable.push(ch),
                    Err(u) => unusable.push((m, u)),
                }
            }
            VitalPlan {
                vital: v,
                line,
                held: held.contains(&v),
                value: v.of(c),
                usable,
                unusable,
            }
        })
        .collect()
}

/// What Auto-Heal is doing.
#[derive(Debug, Clone, PartialEq)]
enum Job {
    Restore {
        vital: Vital,
        choice: Choice,
    },
    /// Read an item's appraisal, to learn what it restores.
    Read(u32),
}

/// What was sent and waits for its answer.
#[derive(Debug, Clone, PartialEq)]
enum Sent {
    /// With the vital's value when it was sent, to see it rise.
    Restore {
        vital: Vital,
        choice: Choice,
        before: u32,
    },
    Read(u32),
    Stance,
}

/// A use or cast that ended well, waiting for the vital to rise.
#[derive(Debug, Clone, PartialEq)]
struct Settling {
    vital: Vital,
    what: String,
    before: u32,
    until: Duration,
}

/// How long a use or cast is given to raise its vital.
const SETTLE: Duration = Duration::from_secs(4);
/// Misses in a row before a method is left for a while.
const TRIES: u32 = 5;

/// The Auto-Heal activity.
#[derive(Debug)]
pub struct AutoHeal {
    pub settings: HealSettings,
    held: BTreeSet<Vital>,
    plans: Vec<VitalPlan>,
    job: Option<Job>,
    sent: Option<Sent>,
    settling: Option<Settling>,
    /// Misses in a row of each method by what it uses.
    tries: BTreeMap<String, u32>,
    /// Methods left until a time, by what they use, and why.
    set_aside: BTreeMap<String, (Duration, String)>,
    /// No casting until then, and why.
    hold_casting: Option<(Duration, String)>,
    /// Nothing at all until then, and why: the gate or the client refused.
    hold_all: Option<(Duration, String)>,
    /// Items asked to be appraised.
    asked: BTreeSet<u32>,
    /// It went into the magic stance from peace to cast.
    from_peace: bool,
    notes: Vec<String>,
    said: BTreeSet<String>,
    report: Report,
    last_look: Option<Duration>,
}

impl AutoHeal {
    #[must_use]
    pub fn new(settings: HealSettings) -> Self {
        Self {
            settings,
            held: BTreeSet::new(),
            plans: Vec::new(),
            job: None,
            sent: None,
            settling: None,
            tries: BTreeMap::new(),
            set_aside: BTreeMap::new(),
            hold_casting: None,
            hold_all: None,
            asked: BTreeSet::new(),
            from_peace: false,
            notes: Vec::new(),
            said: BTreeSet::new(),
            report: Report::default(),
            last_look: None,
        }
    }

    /// Each vital's list as last worked out.
    #[must_use]
    pub fn plans(&self) -> &[VitalPlan] {
        &self.plans
    }

    /// The vitals the player holds.
    #[must_use]
    pub fn held(&self) -> &BTreeSet<Vital> {
        &self.held
    }

    /// Hold `v` (no healing it for now) or let it go.
    pub fn hold(&mut self, v: Vital, on: bool) {
        let changed = if on {
            self.held.insert(v)
        } else {
            self.held.remove(&v)
        };
        if changed {
            self.notes.push(if on {
                format!(
                    "{} is held. It isn't restored until you let it go.",
                    v.title()
                )
            } else {
                format!(
                    "{} is restored again when it falls below its line.",
                    v.title()
                )
            });
            if matches!(&self.job, Some(Job::Restore { vital, .. }) if *vital == v) {
                self.job = None;
            }
            self.last_look = None;
        }
    }

    fn note_once(&mut self, line: String) {
        if self.said.insert(line.clone()) {
            self.notes.push(line);
        }
    }

    fn character<'a>(view: &View<'a>) -> Option<&'a Arc<Character>> {
        view.world.character.as_ref()
    }

    /// Work out each vital's list again, the next job and the row's lines.
    fn look(&mut self, c: &Character, now: Duration) {
        self.last_look = Some(now);
        self.set_aside.retain(|_, (t, _)| *t > now);
        if self.hold_casting.as_ref().is_some_and(|(t, _)| *t <= now) {
            self.hold_casting = None;
        }
        if self.hold_all.as_ref().is_some_and(|(t, _)| *t <= now) {
            self.hold_all = None;
        }
        let mut plans = plans(c, &self.settings, &self.held);
        // What was set aside for a while is not usable now.
        for p in &mut plans {
            let aside = &self.set_aside;
            let casting_held = self.hold_casting.is_some();
            p.usable.retain(|ch| {
                !aside.contains_key(&ch.what) && !(casting_held && ch.method == Method::Spells)
            });
        }
        let mut notes: Vec<String> = Vec::new();
        let push = |notes: &mut Vec<String>, l: String| {
            if !notes.contains(&l) {
                notes.push(l);
            }
        };
        let mut settings = Vec::new();
        for p in &plans {
            let v = p.vital;
            match p.line {
                None => settings.push(format!(
                    "{} is not watched, as this character has no magic skill trained.",
                    v.title()
                )),
                Some(_) if p.held => settings.push(format!("{} is held for now.", v.title())),
                Some(l) => {
                    let list: Vec<String> = p.usable.iter().map(Choice::label).collect();
                    if list.is_empty() {
                        settings.push(format!("When {} is under {l} percent: nothing.", v.name()));
                    } else {
                        settings.push(format!(
                            "When {} is under {l} percent: {}.",
                            v.name(),
                            list.join(", then ")
                        ));
                    }
                }
            }
            if p.line.is_none() || p.held {
                continue;
            }
            for (_, u) in &p.unusable {
                // A pack with none of a kind is only worth a line when nothing else works.
                if u.lasting() || !u.pack_empty() {
                    push(&mut notes, u.sentence());
                }
            }
            if let Some(n) = p.nothing() {
                push(&mut notes, n);
            }
        }
        for (_, why) in self.set_aside.values() {
            push(&mut notes, why.clone());
        }
        for (_, why) in self.hold_casting.iter().chain(self.hold_all.iter()) {
            push(&mut notes, why.clone());
        }
        for n in &notes {
            self.note_once(n.clone());
        }
        // What no longer holds may be said again when it does.
        self.said.retain(|l| notes.contains(l));

        let low = plans.iter().find(|p| p.low() && !p.held);
        // The first vital under its line that something restores; else an item not yet read,
        // which may be what restores one.
        self.job = if self.hold_all.is_some() {
            None
        } else {
            plans
                .iter()
                .filter(|p| p.low() && !p.held)
                .find_map(|p| {
                    p.choice(self.settings.min_chance)
                        .cloned()
                        .map(|choice| Job::Restore {
                            vital: p.vital,
                            choice,
                        })
                })
                .or_else(|| self.read_job(c))
        };
        let doing = match &self.job {
            Some(Job::Restore { vital, choice }) => Some(doing(*vital, choice)),
            Some(Job::Read(id)) => {
                let name = c
                    .restoratives
                    .iter()
                    .find(|r| r.id == *id)
                    .map_or("an item", |r| r.name.as_str());
                Some(format!("Reading what {name} restores."))
            }
            None => match low {
                Some(p) => Some(format!(
                    "{} is under its line and nothing can restore it now.",
                    p.vital.title()
                )),
                None if plans.iter().any(|p| p.line.is_some() && !p.held) => {
                    Some("Every vital it watches is above its line.".to_owned())
                }
                None => None,
            },
        };
        // A vital under its line that nothing can restore stops it working for that vital.
        let problem = plans.iter().filter(|p| !p.held).find_map(|p| p.nothing());
        self.report = Report {
            settings: Some(settings.join("\n")),
            doing,
            warning: false,
            problem,
            supplies: None,
            notes,
            toggles: hold_toggles(&self.held),
            page: None,
        };
        self.plans = plans;
    }

    /// A restorative not yet read whose kind's values aren't known from another of its name.
    fn read_job(&self, c: &Character) -> Option<Job> {
        let read: BTreeSet<&str> = c
            .restoratives
            .iter()
            .filter(|r| r.read)
            .map(|r| r.name.as_str())
            .collect();
        c.restoratives
            .iter()
            .find(|r| {
                !r.read
                    && !read.contains(r.name.as_str())
                    && !c
                        .restoratives
                        .iter()
                        .any(|o| o.name == r.name && self.asked.contains(&o.id))
            })
            .map(|r| Job::Read(r.id))
    }

    fn set_aside_for(&mut self, what: &str, now: Duration, secs: u64, why: String) {
        self.note_once(why.clone());
        self.set_aside
            .insert(what.to_owned(), (now + Duration::from_secs(secs), why));
    }
}

/// What the row says it is doing for `choice` on `v`.
fn doing(v: Vital, choice: &Choice) -> String {
    let n = v.name();
    match choice.method {
        Method::Kits => format!(
            "Using {} on {n} ({} percent chance).",
            choice.what,
            choice.percent()
        ),
        Method::Spells => format!("Casting {} for {n}.", choice.what),
        Method::Potions => format!("Drinking {} for {n}.", choice.what),
        Method::Food => format!("Eating {} for {n}.", choice.what),
    }
}

/// The code in a failure's text ("failed (0x0402)").
fn code_of(why: &str) -> Option<u32> {
    let hex = why.split("0x").nth(1)?;
    let hex: String = hex.chars().take_while(char::is_ascii_hexdigit).collect();
    u32::from_str_radix(&hex, 16).ok()
}

/// What a refusal the server gives means, when casting again can't mend it.
fn hopeless(code: u32) -> Option<&'static str> {
    Some(match code {
        0x03FE => "this character doesn't know the spell.",
        0x0400 => "a component is missing.",
        0x0407 => "it can't be cast outside.",
        0x0408 => "it can't be cast inside.",
        _ => return None,
    })
}

impl<C: From<Command>> Activity<C> for AutoHeal {
    fn id(&self) -> &str {
        "auto-heal"
    }

    fn name(&self) -> &str {
        "Auto-Heal"
    }

    fn priority(&self) -> Priority {
        Priority::Vitals
    }

    fn feature(&self) -> Option<BotFeature> {
        Some(BotFeature::Vitals)
    }

    fn want(&mut self, view: &View<'_>) -> Option<Want> {
        let c = Self::character(view)?.clone();
        let now = view.now;
        if self
            .last_look
            .is_none_or(|t| now.saturating_sub(t) >= Duration::from_secs(1))
        {
            self.look(&c, now);
        }
        if let Some(s) = &self.settling {
            return Some(Want::because(format!(
                "{} was used and {} is about to rise.",
                s.what,
                s.vital.name()
            )));
        }
        match &self.job {
            Some(Job::Restore { vital, choice }) => {
                let (cur, most) = vital.of(&c);
                return Some(Want::because(format!(
                    "{} is {cur} of {most}: {}.",
                    vital.title(),
                    choice.what
                )));
            }
            Some(Job::Read(_)) => {
                return Some(Want::because("A healing item's use is due to be read."))
            }
            None => {}
        }
        (self.from_peace && c.stance != Stance::Peace)
            .then(|| Want::because("Back to peace after healing."))
    }

    fn next(&mut self, view: &View<'_>, _budget: &mut Budget<'_>) -> Step<C> {
        let Some(c) = Self::character(view).cloned() else {
            return Step::Working;
        };
        let now = view.now;
        if let Some(s) = self.settling.clone() {
            let (cur, _) = s.vital.of(&c);
            if cur > s.before {
                self.settling = None;
                self.tries.remove(&s.what);
                self.last_look = None;
            } else if now < s.until {
                return Step::Working;
            } else {
                self.settling = None;
                self.last_look = None;
                let n = self.tries.entry(s.what.clone()).or_insert(0);
                *n += 1;
                if *n >= TRIES {
                    let tries = *n;
                    self.tries.remove(&s.what);
                    self.set_aside_for(
                        &s.what,
                        now,
                        120,
                        format!(
                            "{} did not restore {} {tries} times in a row. It is tried again in 2 minutes.",
                            s.what,
                            s.vital.name()
                        ),
                    );
                }
            }
        }
        if self.last_look != Some(now) {
            self.look(&c, now);
        }
        let Some(job) = self.job.clone() else {
            if self.from_peace && c.stance != Stance::Peace {
                self.from_peace = false;
                self.sent = Some(Sent::Stance);
                return Step::Act(command(
                    ActionKind::Mode,
                    AutoDomain::Heal,
                    Command::Fight(false),
                    "going back to peace after healing",
                ));
            }
            self.from_peace = false;
            return Step::Done(String::new());
        };
        match job {
            Job::Read(id) => {
                if !c.items_ready {
                    return Step::Working;
                }
                self.asked.insert(id);
                self.sent = Some(Sent::Read(id));
                let name = c
                    .restoratives
                    .iter()
                    .find(|r| r.id == id)
                    .map_or("an item", |r| r.name.as_str());
                Step::Act(
                    command(
                        ActionKind::Use,
                        AutoDomain::Heal,
                        Command::Appraise(id),
                        &format!("reading what {name} restores"),
                    )
                    .routine(),
                )
            }
            Job::Restore { vital, choice } => {
                let before = vital.of(&c).0;
                let what = match choice.method {
                    Method::Kits => format!("using {} on {}", choice.what, vital.name()),
                    Method::Spells => format!("casting {}", choice.what),
                    Method::Potions => format!("drinking {}", choice.what),
                    Method::Food => format!("eating {}", choice.what),
                };
                match choice.act {
                    // Item use waits only for the client's own readiness (an attack swing, a
                    // move under way); the stance never stops it.
                    Act::Kit(_) | Act::Item(_) if !c.items_ready => Step::Working,
                    Act::Kit(kit) => {
                        self.sent = Some(Sent::Restore {
                            vital,
                            choice,
                            before,
                        });
                        Step::Act(command(
                            ActionKind::Use,
                            AutoDomain::Heal,
                            Command::UseOn {
                                item: kit,
                                target: c.id,
                            },
                            &what,
                        ))
                    }
                    Act::Item(item) => {
                        self.sent = Some(Sent::Restore {
                            vital,
                            choice,
                            before,
                        });
                        Step::Act(command(
                            ActionKind::Use,
                            AutoDomain::Heal,
                            Command::Use(item),
                            &what,
                        ))
                    }
                    Act::Cast(spell) => {
                        if c.busy {
                            return Step::Working;
                        }
                        if c.stance != Stance::Magic {
                            if c.stance == Stance::Peace {
                                self.from_peace = true;
                            }
                            self.sent = Some(Sent::Stance);
                            return Step::Act(command(
                                ActionKind::Mode,
                                AutoDomain::Heal,
                                Command::Fight(true),
                                "going into the magic stance to heal",
                            ));
                        }
                        self.sent = Some(Sent::Restore {
                            vital,
                            choice,
                            before,
                        });
                        Step::Act(command(
                            ActionKind::Cast,
                            AutoDomain::Heal,
                            Command::Cast {
                                spell,
                                target: None,
                            },
                            &what,
                        ))
                    }
                }
            }
        }
    }

    fn answered(&mut self, answer: &Answer, view: &View<'_>) -> After {
        let now = view.now;
        self.last_look = None;
        let Some(sent) = self.sent.take() else {
            return After::More;
        };
        if let Answer::Refused(why) = answer {
            // The gate or the client refused it: nothing for a minute, or every tick would ask.
            self.hold_all = Some((
                now + Duration::from_secs(60),
                format!("Auto-Heal waits a minute: {why}"),
            ));
            return After::More;
        }
        let failure = match answer {
            Answer::Done => None,
            Answer::Failed(why) | Answer::Refused(why) => Some(why.clone()),
            Answer::TimedOut => Some("no answer came".to_owned()),
        };
        match sent {
            Sent::Read(_) => After::More,
            Sent::Stance => {
                if let Some(why) = failure {
                    let line = format!("Auto-Heal could not get ready to cast: {why}");
                    self.notes.push(line.clone());
                    self.hold_casting = Some((now + Duration::from_secs(60), line));
                }
                After::More
            }
            Sent::Restore {
                vital,
                choice,
                before,
            } => {
                let Some(why) = failure else {
                    self.settling = Some(Settling {
                        vital,
                        what: choice.what.clone(),
                        before,
                        until: now + SETTLE,
                    });
                    return After::More;
                };
                let code = code_of(&why);
                match choice.method {
                    Method::Spells => {
                        if code == Some(0x0401) {
                            let line = "Auto-Heal waits for mana to cast.".to_owned();
                            self.note_once(line.clone());
                            self.hold_casting = Some((now + Duration::from_secs(10), line));
                        } else if let Some(h) = code.and_then(hopeless) {
                            self.set_aside_for(
                                &choice.what,
                                now,
                                600,
                                format!("{} is skipped: the server said {h}", choice.what),
                            );
                        } else if why.contains("refused by the client") {
                            self.set_aside_for(
                                &choice.what,
                                now,
                                120,
                                format!(
                                    "{} is skipped: the client would not cast it.",
                                    choice.what
                                ),
                            );
                        } else {
                            // A fizzle, a timeout: tried again, a few times.
                            let n = self.tries.entry(choice.what.clone()).or_insert(0);
                            *n += 1;
                            if *n >= TRIES {
                                let tries = *n;
                                self.tries.remove(&choice.what);
                                self.set_aside_for(
                                    &choice.what,
                                    now,
                                    120,
                                    format!(
                                        "{} failed {tries} times in a row. It is tried again in 2 minutes.",
                                        choice.what
                                    ),
                                );
                            }
                        }
                    }
                    // The client not ready for it (a swing, a move under way): tried again later,
                    // a few times.
                    _ if why.contains("refused by the client") || why == "busy" => {
                        let n = self.tries.entry(choice.what.clone()).or_insert(0);
                        *n += 1;
                        if *n >= TRIES {
                            let tries = *n;
                            self.tries.remove(&choice.what);
                            self.set_aside_for(
                                &choice.what,
                                now,
                                120,
                                format!(
                                    "The client would not use {} {tries} times in a row. It is tried again in 2 minutes.",
                                    choice.what
                                ),
                            );
                        }
                    }
                    _ => self.set_aside_for(
                        &choice.what,
                        now,
                        600,
                        format!("{} could not be used: {why}", choice.what),
                    ),
                }
                After::More
            }
        }
    }

    fn reset(&mut self) {
        self.sent = None;
        self.settling = None;
        self.job = None;
        self.from_peace = false;
        self.last_look = None;
    }

    fn take_notes(&mut self) -> Vec<String> {
        std::mem::take(&mut self.notes)
    }

    fn report(&self) -> Report {
        self.report.clone()
    }

    fn set_toggle(&mut self, index: usize, on: bool) {
        if let Some(v) = Vital::ALL.get(index) {
            self.hold(*v, on);
            // The row shows the press at once, also before Auto-Heal first runs.
            self.report.toggles = hold_toggles(&self.held);
        }
    }
}

/// The row's Hold toggles, one per vital, pressed in for those `held`.
fn hold_toggles(held: &BTreeSet<Vital>) -> Vec<Toggle> {
    Vital::ALL
        .iter()
        .map(|v| {
            let on = held.contains(v);
            Toggle {
                label: format!("Hold {}", v.name()),
                on,
                tip: if on {
                    format!(
                        "Auto-Heal leaves {} alone for now. Click to restore it again.",
                        v.name()
                    )
                } else {
                    format!("Click to stop restoring {} for now.", v.name())
                },
            }
        })
        .collect()
}

/// One of Auto-Heal's actions in `domain`.
fn command<C: From<Command>>(
    kind: ActionKind,
    domain: AutoDomain,
    c: Command,
    what: &str,
) -> Action<C> {
    Action::command(kind, Some(domain), C::from(c), what)
}
