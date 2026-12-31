//! Auto-Heal: restores health, stamina or mana when one falls below the player's line, as
//! RynthAi's vitals step does it (see the vitals module): kits, Heal Self, Stamina to Health,
//! Revitalize, Stamina to Mana, potions and food, each only when this character can use it now.
//! It also takes debuffs off, heals others when the player turns that on, and keeps the
//! failsafe for a health emergency with no heal landing.

mod vitals;

pub use vitals::{
    healing_kit_rank, is_kit_name, potion_type, projected_health_pct, stamina_line,
    stamina_to_health_allowed, VitalFamily,
};

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use pyreal_plugin_api::{AutoDomain, BotFeature, LogCat};

use crate::action::{Action, ActionKind};
use crate::activity::{
    Activity, After, Answer, BuffRun, Priority, Report, Step, Toggle, View, Want,
};
use crate::character::{
    BadCasters, Character, Hands, School, Stance, PUT_BACK_TRIES, PUT_BACK_WAIT,
};
use crate::clock::Budget;
use crate::command::Command;
use crate::components;
use crate::follow::Party;
use crate::levels::SpellLevels;
use crate::script_spells::{Kind, ScriptSpells};
use crate::world::Place;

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

/// The items Use Dispel Items uses first, in VTank's order, each with the hardest debuff it is used
/// on. Any other in the pack whose spell takes only harmful spells off comes after them.
pub const DISPEL_ITEMS: [(&str, u32); 6] = [
    ("Rune of Dispel", 400),
    ("Society Gem of Dispelling", 400),
    ("Black Market Gem of Dispelling", 400),
    ("Chocolate Gromnie", 350),
    ("Condensed Dispel Potion", 350),
    ("Gem of Stillness", 350),
];

/// Whether `name` is a rune named for a dispel (RynthAi's `IsDispelItemName`).
#[must_use]
pub fn is_dispel_rune(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.contains("dispel") && name.contains("rune")
}

/// A dispel cast on oneself that takes only harmful spells off. Two others share its name, and
/// those take the caster's own buffs off.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DispelSpell {
    pub id: u32,
    pub name: String,
    pub school: School,
    /// Its level, for whether the skill casts it.
    pub level: u32,
    /// The spell table's power: fifty for each level of the debuffs it reaches.
    pub difficulty: u32,
    pub mana: u32,
}

impl DispelSpell {
    /// Whether it takes `debuff` off: its school, or All Magic, and its level or lower
    /// (RynthAi's `Reaches`).
    #[must_use]
    pub fn reaches(&self, debuff: &Debuff) -> bool {
        debuff.level <= self.difficulty / 50
            && (self.school == debuff.school || self.name.contains("All Magic"))
    }
}

/// A harmful spell that lasts on whom it is cast, as the spell table has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Debuff {
    pub id: u32,
    pub name: String,
    pub school: School,
    /// I to VIII, by its power, as a dispel's reach counts it.
    pub level: u32,
}

/// A spell's level by its power, the scale the dispels reach by.
#[must_use]
pub const fn level_by_power(power: u32) -> u32 {
    match power {
        0..50 => 1,
        50..100 => 2,
        100..150 => 3,
        150..200 => 4,
        200..250 => 5,
        250..300 => 6,
        300..400 => 7,
        _ => 8,
    }
}

/// The debuffs on `c` that run out (a worn item's own spell never comes off), each with its
/// family's name and its difficulty. Never Mire Foot, which no dispel helps against, nor Vitae,
/// which is no debuff (RynthAi's `DispellableDebuffs`).
fn debuffs(c: &Character) -> Vec<(String, u32, &Debuff)> {
    let cat = &c.book.catalogue;
    let mut out: Vec<(String, u32, &Debuff)> = Vec::new();
    for e in c.effects.iter().filter(|e| e.left.is_some()) {
        let Some(d) = cat.debuffs.get(&e.spell) else {
            continue;
        };
        if d.name.contains("Mire Foot") || out.iter().any(|(_, _, o)| o.id == d.id) {
            continue;
        }
        let family = cat.spells.get(&d.id).and_then(|s| cat.family(&s.family));
        let name = family.map_or(d.name.as_str(), |f| f.name.as_str());
        let name = name.trim_end_matches(" Other").to_owned();
        out.push((name, e.difficulty, d));
    }
    out
}

/// "Fire Vulnerability", or "Fire Vulnerability and 2 more".
fn and_more(first: &str, all: usize) -> String {
    match all {
        0 | 1 => first.to_owned(),
        n => format!("{first} and {} more", n - 1),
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
    /// A kit whose use names no target, as a server's one-click kits: used with a plain use.
    pub one_click: bool,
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
    kit_chance_in(c, kit, missing, false)
}

/// [`kit_chance`], as if in peace with `peace` (Peace Mode For Kits goes there first).
#[must_use]
pub fn kit_chance_in(c: &Character, kit: &Restorative, missing: u32, peace: bool) -> f64 {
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
    let combat = if peace || c.stance == Stance::Peace {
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

/// Auto-Heal's lines as RynthAi's kit and ammunition top-offs read them (`KitVitalsWhy`). Health's
/// is the most of Heal At, Emergency Heal At and Stamina to Health At.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VitalLines {
    pub health: u32,
    pub stamina: u32,
    /// None where mana's line follows the character, as [`HealSettings::fight_line`] says.
    pub mana: Option<u32>,
}

impl VitalLines {
    /// Mana's line for `c`, none where mana isn't watched.
    #[must_use]
    pub fn mana_for(&self, c: &Character) -> Option<u32> {
        self.mana.or_else(|| casts(c).then_some(MANA_BELOW))
    }
}

/// Auto-Heal's settings. Every line is a percent of the vital's most, crossed strictly under; 0
/// turns it off.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HealSettings {
    /// Restore health under this percent of its most in a fight.
    pub health_below: u32,
    pub stamina_below: u32,
    /// Mana's line; with none, 40 for a character with a magic skill trained, and mana not
    /// watched for one without.
    pub mana_below: Option<u32>,
    /// Between fights each vital is topped off under these; one under the fight line keeps it.
    pub health_idle_below: u32,
    pub stamina_idle_below: u32,
    pub mana_idle_below: u32,
    /// Under these, kits and potions come first.
    pub health_emergency_below: u32,
    pub stamina_emergency_below: u32,
    pub mana_emergency_below: u32,
    /// Under this health, Stamina to Health goes first while stamina is over
    /// `stamina_to_health_stamina` percent.
    pub stamina_to_health_below: u32,
    pub stamina_to_health_stamina: u32,
    /// A stamina refill started under its fight line goes on up to this, at most four times; one
    /// not over the fight line refills once.
    pub restam_to: u32,
    /// Hold a caster from the pack to cast a heal, and put the weapon back after.
    pub swap_to_caster: bool,
    /// Drink potions; off, no potion is used for any vital.
    pub use_potions: bool,
    /// Use kits in the magic stance (RynthAi's Use Kits In Magic Mode); off, kits wait while in it.
    pub kits_in_magic: bool,
    /// Go to peace before a kit (RynthAi's Peace Mode For Kits), where its chance is best. Not
    /// while combat holds the stance because no heal is landing.
    pub peace_for_kits: bool,
    /// Under the emergency line with no heal landing, jump to break a stuck cast.
    pub failsafe: bool,
    /// With the failsafe, cast Lifestone Recall too.
    pub failsafe_recall: bool,
    /// The order methods are tried in; none follows the skills: a character with Healing starts on
    /// its kits, one without on spells and potions.
    pub order: Option<Vec<Method>>,
    /// A method under this chance in percent gives way to a surer one later in the order.
    pub min_chance: u32,
    /// [`Self::min_chance`] for stamina kits.
    pub stamina_kit_min_chance: u32,
    /// The margin older settings files name: [`Self::levels`] is what picks the spell.
    pub skill_margin: u32,
    /// The skill each spell level asks for: Auto-Buff's numbers.
    pub levels: SpellLevels,
    /// The kits, potions and food the player named, by name: where the pack holds one of these
    /// for a vital, only those are used for it.
    pub items: Vec<String>,
    /// Heal Others, Re-stam Others and Infuse Others: a fellow's or another of the player's
    /// characters' health, stamina or mana under these percents is restored with the Other
    /// spells, when it is in view and within reach (0: never).
    pub health_others_below: u32,
    pub stamina_others_below: u32,
    pub mana_others_below: u32,
    /// Heal Others' switch, off to start as RynthAi's: none of the three lines is acted on.
    pub heal_others: bool,
    /// How far in metres another character may be for the Other spells (Heal Others Range).
    pub others_range: u32,
    /// Infuse Others only while the character's own mana is over this percent.
    pub infuse_own_mana_above: u32,
    /// Top Off To: one cast on under a line is followed by more until the vital reaches these
    /// percents; one not above its line is off.
    pub health_others_to: u32,
    pub stamina_others_to: u32,
    pub mana_others_to: u32,
    /// Recovery Retry: after the server refuses a recovery spell (a heal, Revitalize, Stamina to
    /// Health or Stamina to Mana) for mana, it is tried again after this many milliseconds, while
    /// Mana Conversion's roll may let it through. Within [`RECOVERY_RETRY_MS`].
    pub recovery_retry_ms: u32,
    /// Weapons Back After Heals, as RynthAi's: with nothing to fight, a heal, restam or remana
    /// spell of its own puts the last fight's weapons (main hand, then off hand) back in hand.
    /// Off, they wait for the next fight. A caster taken from the pack goes back either way.
    pub weapons_back: bool,
    /// Cast Dispel Self, as RynthAi's: while a debuff is on the character, cast on itself the
    /// known dispel that takes the most of them off.
    pub cast_dispel_self: bool,
    /// Use Dispel Items: while a debuff is on the character, use an item of [`DISPEL_ITEMS`], or
    /// another whose spell takes only harmful spells off.
    pub use_dispel_items: bool,
}

impl Default for HealSettings {
    fn default() -> Self {
        Self {
            health_below: 60,
            stamina_below: 30,
            mana_below: None,
            health_idle_below: 95,
            stamina_idle_below: 95,
            mana_idle_below: 95,
            health_emergency_below: 30,
            stamina_emergency_below: 0,
            mana_emergency_below: 0,
            stamina_to_health_below: 30,
            stamina_to_health_stamina: 20,
            restam_to: 0,
            swap_to_caster: true,
            use_potions: true,
            kits_in_magic: true,
            peace_for_kits: false,
            failsafe: true,
            failsafe_recall: false,
            order: None,
            min_chance: 70,
            stamina_kit_min_chance: 70,
            skill_margin: 20,
            levels: SpellLevels::default(),
            items: Vec::new(),
            health_others_below: 50,
            stamina_others_below: 10,
            mana_others_below: 10,
            heal_others: false,
            others_range: OTHERS_RANGE,
            infuse_own_mana_above: 50,
            health_others_to: 0,
            stamina_others_to: 0,
            mana_others_to: 0,
            recovery_retry_ms: *RECOVERY_RETRY_MS.start(),
            weapons_back: false,
            cast_dispel_self: false,
            use_dispel_items: false,
        }
    }
}

/// Mana's line when the settings give none, for a character with a magic skill trained.
pub const MANA_BELOW: u32 = 40;
/// Recovery Retry's bounds in milliseconds. The engine casts at most once a second, so a retry
/// never comes sooner than that; RynthAi's 200 to 1000 are 1000 here.
pub const RECOVERY_RETRY_MS: std::ops::RangeInclusive<u32> = 1000..=5000;
/// Mana refusals in a row before a recovery spell is no longer retried soon, as RynthAi's.
pub const RECOVERY_REFUSALS: u32 = 20;
/// An open retry with no refusal for this long is over: above the slowest gap, as RynthAi's.
const RECOVERY_STALE: Duration = Duration::from_secs(7);
/// The Mana Conversion skill, as the skill table numbers it: trained, a cast's cost is rolled and
/// may come under what the spell table says.
pub const MANA_CONVERSION: u32 = 0x10;
/// Heal Others Range's usual metres, as Follow and Assist's reach, and its bounds.
pub const OTHERS_RANGE: u32 = 30;
pub const OTHERS_RANGE_BOUNDS: std::ops::RangeInclusive<u32> = 1..=200;
/// A top-off run with no cast for this long is over, as RynthAi's.
const TOP_OFF_HOLD: Duration = Duration::from_secs(30);
/// After a cast on another character, its vitals are given this long to show it before another.
const OTHERS_SETTLE: Duration = Duration::from_secs(3);
/// The most stamina refills in one run up to the Re-stam To line.
pub const RESTAM_RUN: u32 = 4;
/// Stamina to Mana never takes stamina under this percent of its most, whatever the lines.
pub const STAMINA_FLOOR: u32 = 15;
/// Lifestone Recall, the spell the failsafe casts.
pub const LIFESTONE_RECALL: u32 = 1635;
/// The failsafe's round: no rise of [`FAILSAFE_RISE`] percent in it is a failed round.
const FAILSAFE_ROUND: Duration = Duration::from_millis(2500);
const FAILSAFE_RISE: u32 = 3;
/// Failed rounds before the jump, and before it with the recall on.
const ROUNDS_TO_JUMP: u32 = 3;
const ROUNDS_TO_JUMP_RECALLING: u32 = 2;
/// Failed rounds after the jump before the recall.
const ROUNDS_TO_RECALL: u32 = 3;
/// After a recall that never went, the next waits this long.
const RECALL_AGAIN: Duration = Duration::from_secs(30);
/// A recall with no portal space after it is cast again this often, this many times at most, and
/// given up this long after it started (RynthAi's HpFailsafe).
const RECALL_RESEND: Duration = Duration::from_secs(3);
const RECALL_SENDS: u32 = 3;
const RECALL_GIVE_UP: Duration = Duration::from_secs(12);
/// In an emergency, ready to cast, a heal spell that hasn't shown is followed by the next after
/// this.
const EMERGENCY_RECAST: Duration = Duration::from_secs(1);
/// Emergency kits and potions while a heal spell settles go at most this often.
const EMERGENCY_ITEM_EVERY: Duration = Duration::from_millis(2500);
/// A heal sent this lately says the character can heal.
const HEALED_LATELY: Duration = Duration::from_secs(60);

impl HealSettings {
    /// The defaults with only the fight lines: no top-off, emergency or Stamina to Health line,
    /// and no caster swap, for an activity that restores one vital of its own.
    #[must_use]
    pub fn fight_lines_only() -> Self {
        Self {
            health_idle_below: 0,
            stamina_idle_below: 0,
            mana_idle_below: 0,
            health_emergency_below: 0,
            stamina_to_health_below: 0,
            swap_to_caster: false,
            failsafe: false,
            ..Self::default()
        }
    }

    /// The fight line of `v` for `c` in percent; `None` when it isn't watched.
    #[must_use]
    pub fn fight_line(&self, v: Vital, c: &Character) -> Option<u32> {
        match v {
            Vital::Health => Some(self.health_below),
            Vital::Stamina => Some(self.stamina_below),
            Vital::Mana => self.mana_below.or_else(|| casts(c).then_some(MANA_BELOW)),
        }
    }

    /// The top-off line of `v` between fights.
    #[must_use]
    pub const fn idle_line(&self, v: Vital) -> u32 {
        match v {
            Vital::Health => self.health_idle_below,
            Vital::Stamina => self.stamina_idle_below,
            Vital::Mana => self.mana_idle_below,
        }
    }

    /// The line under which another character's `v` is restored: Heal, Re-stam or Infuse Others.
    #[must_use]
    pub const fn others_line(&self, v: Vital) -> u32 {
        match v {
            Vital::Health => self.health_others_below,
            Vital::Stamina => self.stamina_others_below,
            Vital::Mana => self.mana_others_below,
        }
    }

    /// The percent another character's `v` is topped off to after a cast under its line; 0 off.
    #[must_use]
    pub const fn others_to(&self, v: Vital) -> u32 {
        let (line, to) = match v {
            Vital::Health => (self.health_others_below, self.health_others_to),
            Vital::Stamina => (self.stamina_others_below, self.stamina_others_to),
            Vital::Mana => (self.mana_others_below, self.mana_others_to),
        };
        if line > 0 && to > line {
            to
        } else {
            0
        }
    }

    /// Whether Heal Others is on with any of its lines set: Auto-Heal then needs to know who is
    /// about.
    #[must_use]
    pub const fn heals_others(&self) -> bool {
        self.heal_others
            && (self.health_others_below > 0
                || self.stamina_others_below > 0
                || self.mana_others_below > 0)
    }

    /// The least chance in percent method `m` needs for `v` before a surer one later goes first.
    #[must_use]
    pub const fn least_chance(&self, v: Vital, m: Method) -> u32 {
        match (v, m) {
            (Vital::Stamina, Method::Kits) => self.stamina_kit_min_chance,
            _ => self.min_chance,
        }
    }

    /// The emergency line of `v`.
    #[must_use]
    pub const fn emergency_line(&self, v: Vital) -> u32 {
        match v {
            Vital::Health => self.health_emergency_below,
            Vital::Stamina => self.stamina_emergency_below,
            Vital::Mana => self.mana_emergency_below,
        }
    }

    /// Changes the setting `key`, named as the character's file names it, from `value`: a
    /// percent, or `yes` or `no`.
    ///
    /// # Errors
    /// No such setting, or a value it can't take.
    pub fn set(&mut self, key: &str, value: &str) -> Result<(), String> {
        let yes = || match value {
            "yes" | "true" => Ok(true),
            "no" | "false" => Ok(false),
            _ => Err(format!("{key} is yes or no.")),
        };
        let percent = || {
            value
                .parse::<u32>()
                .map(|v| v.min(100))
                .map_err(|_| format!("{key} is a percent."))
        };
        let line = match key {
            "level_skills" => {
                self.levels = SpellLevels::parse(value)?;
                return Ok(());
            }
            "health_below" => &mut self.health_below,
            "stamina_below" => &mut self.stamina_below,
            "health_idle_below" => &mut self.health_idle_below,
            "stamina_idle_below" => &mut self.stamina_idle_below,
            "mana_idle_below" => &mut self.mana_idle_below,
            "health_emergency_below" => &mut self.health_emergency_below,
            "stamina_emergency_below" => &mut self.stamina_emergency_below,
            "mana_emergency_below" => &mut self.mana_emergency_below,
            "stamina_to_health_below" => &mut self.stamina_to_health_below,
            "stamina_to_health_stamina" => &mut self.stamina_to_health_stamina,
            "restam_to" => &mut self.restam_to,
            "min_chance" => &mut self.min_chance,
            "stamina_kit_min_chance" => &mut self.stamina_kit_min_chance,
            "health_others_below" => &mut self.health_others_below,
            "stamina_others_below" => &mut self.stamina_others_below,
            "mana_others_below" => &mut self.mana_others_below,
            "health_others_to" => &mut self.health_others_to,
            "stamina_others_to" => &mut self.stamina_others_to,
            "mana_others_to" => &mut self.mana_others_to,
            "infuse_own_mana_above" => &mut self.infuse_own_mana_above,
            "heal_others" => {
                self.heal_others = yes()?;
                return Ok(());
            }
            "others_range" => {
                let m = value
                    .trim()
                    .parse::<u32>()
                    .map_err(|_| format!("Enter {key} in meters."))?;
                self.others_range =
                    m.clamp(*OTHERS_RANGE_BOUNDS.start(), *OTHERS_RANGE_BOUNDS.end());
                return Ok(());
            }
            "recovery_retry_ms" => {
                let ms = value
                    .trim()
                    .parse::<u32>()
                    .map_err(|_| format!("{key} is a number of milliseconds."))?;
                self.recovery_retry_ms =
                    ms.clamp(*RECOVERY_RETRY_MS.start(), *RECOVERY_RETRY_MS.end());
                return Ok(());
            }
            "mana_below" => {
                self.mana_below = Some(percent()?);
                return Ok(());
            }
            "swap_to_caster" => {
                self.swap_to_caster = yes()?;
                return Ok(());
            }
            "use_potions" => {
                self.use_potions = yes()?;
                return Ok(());
            }
            "kits_in_magic" => {
                self.kits_in_magic = yes()?;
                return Ok(());
            }
            "peace_for_kits" => {
                self.peace_for_kits = yes()?;
                return Ok(());
            }
            "weapons_back" => {
                self.weapons_back = yes()?;
                return Ok(());
            }
            "cast_dispel_self" => {
                self.cast_dispel_self = yes()?;
                return Ok(());
            }
            "use_dispel_items" => {
                self.use_dispel_items = yes()?;
                return Ok(());
            }
            "failsafe" => {
                self.failsafe = yes()?;
                return Ok(());
            }
            "failsafe_recall" => {
                self.failsafe_recall = yes()?;
                return Ok(());
            }
            // The kits, potions and food to use first, a name a line: the Items window's list.
            "items" => {
                self.items = value
                    .lines()
                    .map(str::trim)
                    .filter(|n| !n.is_empty())
                    .map(str::to_owned)
                    .collect();
                return Ok(());
            }
            _ => return Err(format!("Auto-Heal has no setting {key}.")),
        };
        *line = percent()?;
        Ok(())
    }

    /// The line of `v` for `c` now in percent: the fight line in a fight, the higher of it and
    /// the top-off line between fights, and never under the emergency line; `None` when it isn't
    /// watched.
    #[must_use]
    pub fn line(&self, v: Vital, c: &Character) -> Option<u32> {
        let fight = self.fight_line(v, c)?;
        let now = if c.fighting {
            fight
        } else {
            fight.max(self.idle_line(v))
        };
        let now = now.max(self.emergency_line(v));
        // Mana is kept over the reserve for Stamina to Mana, which buffs and attacks leave.
        Some(if v == Vital::Mana {
            now.max(reserve_line(c))
        } else {
            now
        })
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

/// The mana reserve as a line: the percent of the most mana it is, rounded up; 0 with none.
fn reserve_line(c: &Character) -> u32 {
    let (reserve, most) = (c.mana_reserve(), c.mana.1);
    if reserve == 0 || most == 0 {
        return 0;
    }
    u32::try_from((u64::from(reserve) * 100).div_ceil(u64::from(most))).unwrap_or(100)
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
    /// For a spell, the caster from the pack to hold first.
    pub swap: Option<u32>,
    /// For a spell, its mana.
    pub mana: u32,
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
    NoPotion(Vital),
    NoFood(Vital),
    /// Use Potions is off.
    PotionsOff,
    /// Kits wait in the magic stance: Use Kits In Magic Mode is off.
    MagicStance,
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
            Self::NoPotion(v) => format!("No potion that restores {} is in the pack.", v.name()),
            Self::PotionsOff => "No potion is drunk because Use Potions is off.".to_owned(),
            Self::NoFood(v) => format!("No food that restores {} is in the pack.", v.name()),
            Self::MagicStance => "Kit use paused in magic mode.".to_owned(),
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
    /// Its line now in percent; `None` when it isn't watched.
    pub line: Option<u32>,
    /// It is under its emergency line.
    pub emergency: bool,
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
        self.choice_by(|_| min_chance)
    }

    /// [`Self::choice`] with each method's own least chance.
    #[must_use]
    pub fn choice_by(&self, least: impl Fn(Method) -> u32) -> Option<&Choice> {
        self.usable
            .iter()
            .find(|c| c.percent() >= least(c.method))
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
        let waits = |(_, u): &(Method, Unusable)| matches!(u, Unusable::MagicStance);
        if self.line.is_none() || !self.usable.is_empty() || self.unusable.iter().any(waits) {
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

/// Each restorative's vital and boost, from its own appraisal or another of the same name's.
/// The use of `kit` on the character: a plain use for a one-click kit, which takes no target.
fn kit_use(c: &Character, kit: u32) -> Command {
    if c.restoratives.iter().any(|r| r.id == kit && r.one_click) {
        Command::Use(kit)
    } else {
        Command::UseOn {
            item: kit,
            target: c.id,
        }
    }
}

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

/// What the Out of components window says is done about a spell for the character itself, and
/// about one for another.
const HEAL_INSTEAD: &str = "Auto-Heal uses a lower level of it instead, or a kit or potion.";
const OTHERS_INSTEAD: &str = "Auto-Heal casts a lower level of it instead, if it can.";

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

/// The best spell to restore another character's `v`, chosen as Auto-Heal chooses its own: Life
/// Magic trained, a caster held, the hardest spell the skill casts reliably with the mana and the
/// components for it, with its chance of working.
///
/// # Errors
/// Why there is none.
pub fn spell_for_other(c: &Character, s: &HealSettings, v: Vital) -> Result<Choice, Unusable> {
    spell_for_other_holding(c, s, v, None)
}

/// [`spell_for_other`], with `hold` the caster from the pack to hold when none is in hand.
fn spell_for_other_holding(
    c: &Character,
    s: &HealSettings,
    v: Vital,
    hold: Option<u32>,
) -> Result<Choice, Unusable> {
    spell_among(c, s, v, &c.book.catalogue.other_vital_spells, hold)
}

/// A spell of `c`'s own that Recovery Retry tries again after a mana refusal: one restoring
/// health or stamina, or moving stamina to health or mana, as RynthAi's recovery vitals.
fn recovery_spell(c: &Character, spell: u32) -> Option<&VitalSpell> {
    c.book
        .catalogue
        .vital_spells
        .get(&spell)
        .filter(|sp| match sp.effect {
            VitalEffect::Restore { vital, .. } => vital != Vital::Mana,
            VitalEffect::Move { from, .. } => from == Vital::Stamina,
        })
}

/// Why trying `sp` again soon after a mana refusal can't help, as RynthAi's: untrained, Mana
/// Conversion never rolls a cost lower; with no mana at all, or the stamina a move takes too low,
/// a retry is refused again.
fn recovery_blocked(c: &Character, s: &HealSettings, sp: &VitalSpell) -> Option<String> {
    if !c.skill(MANA_CONVERSION).trained {
        return Some("Mana Conversion isn't trained, so its cost is never lower".to_owned());
    }
    if c.mana.1 > 0 && c.mana.0 == 0 {
        return Some("there is no mana at all".to_owned());
    }
    let (cur, most) = c.stamina;
    let over = |pct: u32| u64::from(cur) * 100 > u64::from(most) * u64::from(pct);
    match sp.effect {
        VitalEffect::Move {
            from: Vital::Stamina,
            to: Vital::Mana,
            ..
        } if !over(STAMINA_FLOOR) => Some("stamina is too low to convert".to_owned()),
        VitalEffect::Move {
            from: Vital::Stamina,
            to: Vital::Health,
            ..
        } if !over(s.stamina_to_health_stamina) => Some("stamina is too low to convert".to_owned()),
        _ => None,
    }
}

/// The best of `spells` for `v`, or why there is none.
fn spell_among(
    c: &Character,
    s: &HealSettings,
    v: Vital,
    spells: &BTreeMap<u32, VitalSpell>,
    hold: Option<u32>,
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
    let swap = match (c.caster, hold) {
        (Some(_), _) => None,
        (None, Some(id)) => Some(id),
        (None, None) => return Err(Unusable::NoCaster),
    };
    // The hardest the skill casts reliably first, then the rest by their chance.
    let reliable = |sp: &VitalSpell| s.levels.allows(life.current, sp.level);
    known.sort_by(|a, b| {
        (!reliable(a)).cmp(&!reliable(b)).then_with(|| {
            if reliable(a) {
                b.difficulty.cmp(&a.difficulty)
            } else {
                spell_chance(life.current, b.difficulty)
                    .total_cmp(&spell_chance(life.current, a.difficulty))
            }
        })
    });
    let mut why = None;
    for sp in known {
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
            swap,
            mana: sp.mana,
        });
    }
    Err(why.unwrap_or(Unusable::NoSpell(v)))
}

/// Every vital's list for `c` between fights: what the vitals step would use for it now, and what
/// can't be used and why. `held` are the vitals the player holds.
#[must_use]
pub fn plans(c: &Character, s: &HealSettings, held: &BTreeSet<Vital>) -> Vec<VitalPlan> {
    let mut h = AutoHeal::new(s.clone());
    h.held.clone_from(held);
    let x = h.ctx(c, s, Duration::ZERO);
    h.display_plans(&x)
}

/// Whether a spell can go at once: a caster in hand in the magic stance.
fn magic_ready(c: &Character) -> bool {
    c.caster.is_some() && c.stance == Stance::Magic
}

/// Whether `v` is under `line` percent for `c`; never for a line of 0.
fn under(c: &Character, v: Vital, line: u32) -> bool {
    let (cur, most) = v.of(c);
    most > 0 && u64::from(cur) * 100 < u64::from(most) * u64::from(line)
}

/// What the game said of a healing kit used on oneself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KitResult {
    /// "You heal yourself for 52 Health points."
    Healed { vital: Vital, amount: u32 },
    /// "You fail to heal yourself."
    Failed,
    /// "Your movement disrupted healing!"
    Disrupted,
    /// "Sanya is already at full health!"
    Full(Vital),
}

/// How much of `vital` the game's line says the character's own `spell` gave it: "You cast Heal
/// Self I and restore 12 points of your health.", or a transfer's "... and also gain 45 points of
/// mana".
fn restored(line: &str, spell: &str, vital: Vital) -> Option<u32> {
    let rest = line.trim().strip_prefix("You cast ")?.strip_prefix(spell)?;
    let gained = rest.strip_prefix(" and restore ").or_else(|| {
        let transfer = rest.strip_prefix(" on yourself and ")?;
        transfer.rsplit_once("also gain ").map(|(_, g)| g)
    })?;
    let mut words = gained.trim_end_matches('.').split_whitespace();
    let amount = words.next()?.parse().ok()?;
    (words.next_back() == Some(vital.name())).then_some(amount)
}

impl KitResult {
    /// The result a system chat line gives, if it is one.
    #[must_use]
    pub fn read(line: &str) -> Option<Self> {
        let l = line.trim();
        if l.starts_with("You fail to heal yourself") {
            return Some(Self::Failed);
        }
        if l.starts_with("Your movement disrupted healing") {
            return Some(Self::Disrupted);
        }
        if let Some((name, full)) = l
            .strip_suffix('!')
            .and_then(|l| l.rsplit_once(" is already at full "))
        {
            return (!name.contains('"'))
                .then(|| Vital::named(full).map(Self::Full))
                .flatten();
        }
        let rest = l
            .strip_prefix("You heal yourself for ")
            .or_else(|| l.strip_prefix("You expertly heal yourself for "))
            .or_else(|| l.strip_prefix("You critically heal yourself for "))?;
        let mut words = rest.split_whitespace();
        let amount = crate::amount::read(words.next()?)?;
        let vital = Vital::named(words.next()?)?;
        Some(Self::Healed { vital, amount })
    }
}

/// What Auto-Heal is doing.
#[derive(Debug, Clone, PartialEq)]
enum Job {
    /// `restam` counts it toward a Re-stam To run once it is sent.
    Restore {
        vital: Vital,
        choice: Choice,
        restam: bool,
    },
    /// Restore another character's vital: Heal, Re-stam or Infuse Others.
    Other(Other),
    /// Take a debuff off: Cast Dispel Self or Use Dispel Items.
    Dispel(Dispel),
}

/// A dispel: the spell cast or the item used, and the debuffs it is for.
#[derive(Debug, Clone, PartialEq)]
struct Dispel {
    what: String,
    act: Act,
    /// For the spell, the caster from the pack to hold first.
    swap: Option<u32>,
    /// The first debuff it is for, by name.
    debuff: String,
    /// The debuffs' spells it is for.
    on: Vec<u32>,
}

/// A cast on another character: who, its object, the vital, the spell and the vital's percent.
#[derive(Debug, Clone, PartialEq)]
struct Other {
    name: String,
    target: u32,
    vital: Vital,
    choice: Choice,
    percent: u32,
    /// Its vitals as last heard when the cast goes out.
    seen: Option<crate::follow::Vitals>,
}

/// Recovery Retry's run of mana refusals: a recovery spell the server refused for mana goes again
/// soon, as Mana Conversion's roll may let it through.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Recovery {
    started: Duration,
    last_refusal: Duration,
    refusals: u32,
    /// Each spell refused, by what it is, and when it may go again.
    next: BTreeMap<String, Duration>,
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
    /// A cast on another character.
    Other(Other),
    Dispel(Dispel),
    /// One of the last fight's weapons on its way back (Weapons Back After Heals).
    Rearm(u32),
    Stance,
    /// To peace for a kit (Peace Mode For Kits).
    KitPeace,
    /// A caster from the pack taken in hand to cast.
    Wield(u32),
    Jump,
    Recall,
}

/// A pass the player asked for: RynthAi's /ra recharge, or a one-touch for a vital.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AskedFor {
    OneTouch(Vital),
    Recharge,
}

impl AskedFor {
    /// The name its lines go by, as RynthAi's.
    const fn name(self) -> &'static str {
        match self {
            Self::Recharge => "Recharge",
            Self::OneTouch(Vital::Health) => "Heal",
            Self::OneTouch(Vital::Stamina) => "Stamina",
            Self::OneTouch(Vital::Mana) => "Mana",
        }
    }

    /// What the log calls it.
    const fn title(self) -> &'static str {
        match self {
            Self::Recharge => "The recharge",
            Self::OneTouch(Vital::Health) => "The one-touch heal",
            Self::OneTouch(Vital::Stamina) => "The one-touch stamina refill",
            Self::OneTouch(Vital::Mana) => "The one-touch mana refill",
        }
    }

    /// The longest it waits for the character to be free, or for a step toward it.
    const fn wait(self) -> Duration {
        match self {
            Self::Recharge => Duration::from_secs(5),
            Self::OneTouch(_) => Duration::from_secs(8),
        }
    }

    /// Health first, then stamina, mana and a recharge.
    const fn rank(self) -> u8 {
        match self {
            Self::OneTouch(Vital::Health) => 0,
            Self::OneTouch(Vital::Stamina) => 1,
            Self::OneTouch(Vital::Mana) => 2,
            Self::Recharge => 3,
        }
    }
}

/// A pass the player asked for, waiting or under way.
#[derive(Debug, Clone, PartialEq)]
struct Asked {
    what: AskedFor,
    /// When it was first seen, for its wait.
    at: Option<Duration>,
    /// The restore it chose, with what its line adds, while a step toward it goes.
    job: Option<(Vital, Choice, bool, &'static str)>,
    /// Why it waits, for the give-up line.
    why: String,
}

/// The failsafe's Lifestone Recall under way, until portal space shows it went.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Recall {
    started: Duration,
    sends: u32,
    next_at: Duration,
    /// What held the cast back last, for the give-up line.
    wait: String,
}

/// The failsafe's count of a health emergency with no heal landing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Failsafe {
    round_start: Duration,
    /// The lowest health of the episode, in percent.
    low: u32,
    rounds: u32,
    jumped: bool,
}

/// A use or cast that ended well, waiting for the vital to rise.
#[derive(Debug, Clone, PartialEq)]
struct Settling {
    vital: Vital,
    what: String,
    before: u32,
    /// The lowest the vital fell while waiting: a blow taken meanwhile.
    lowest: u32,
    until: Duration,
    /// A healing kit, whose result the game says in a line.
    kit: bool,
    /// A spell: an emergency kit or potion may go while it settles.
    cast: bool,
    /// The game said it healed: only the vital's update is awaited, and it is never a miss.
    landed: bool,
}

/// How long a use or cast is given to raise its vital.
const SETTLE: Duration = Duration::from_secs(4);
/// How long a dispel is given to show before another.
const DISPEL_SETTLE: Duration = Duration::from_secs(3);
/// How long after a dispel item's use the debuffs it was for are looked at again.
const DISPEL_VERIFY: Duration = Duration::from_millis(2500);
/// The least time between two casts of a dispel, and between two uses of an item (`DispelGapMs`).
const DISPEL_GAP: Duration = Duration::from_secs(10);
/// How long a dispel the client would not cast waits (`DispelSelfBackoffMs`).
const DISPEL_BACKOFF: Duration = Duration::from_secs(5);
/// Casts at a debuff that stays on before it is left to run out, fizzles too
/// (`DispelSelfTriesMax`).
const DISPEL_TRIES: u32 = 3;
/// Weapons Back After Heals waits this long after a vitals spell, as another may follow.
const REARM_SETTLE: Duration = Duration::from_secs(1);
/// ...and gives up this long after it first could go, as RynthAi's.
const REARM_GIVE_UP: Duration = Duration::from_secs(15);
/// How long a kit is given when the game says nothing of it.
const KIT_SETTLE: Duration = Duration::from_millis(3500);
/// How long the vital is given to show a kit the game said healed.
const CATCH_UP: Duration = Duration::from_millis(300);
/// Misses in a row before a method is left for a while.
const TRIES: u32 = 5;

/// Asked by Auto-Heal: whether the fight is on with a Drain Health to cast, which tops health
/// off in a fight in place of a heal spell or a kit.
pub trait FightDrain: std::fmt::Debug {
    fn drains(&self, now: Duration) -> bool;
    /// Whether Auto-Combat fights with a caster (RynthAi's FightsWithMagic), or `None` when it
    /// can't say, and the magic stance with a caster in hand stands in.
    fn fights_with_magic(&self) -> Option<bool> {
        None
    }
    /// `weapon` is put away to hold `caster` for a spell of Auto-Heal's, so the next fight takes
    /// it up again.
    fn put_away(&self, _weapon: u32, _caster: u32) {}
}

/// The Auto-Heal activity.
#[derive(Debug)]
pub struct AutoHeal {
    pub settings: HealSettings,
    held: BTreeSet<Vital>,
    plans: Vec<VitalPlan>,
    job: Option<Job>,
    /// What the vitals step waits on, with nothing to do meanwhile: the vital and why.
    wait: Option<(Vital, String)>,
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
    /// Tries that failed at the weapon now going back, and the earliest the next goes.
    put_back_failed: u32,
    put_back_after: Duration,
    /// Casters the server would not let it hold, until a time, and why.
    bad_casters: BTreeMap<u32, (Duration, String)>,
    wield_fails: BadCasters,
    /// The changes to the magic stance that failed in a row.
    stance_fails: u32,
    /// Auto-Buff's round under way, as the controller told it.
    buff_run: Option<BuffRun>,
    /// The vitals whose recharge is off until it is asked for again (Replenish Vitals).
    /// Health keeps its emergency line. Never kept with the settings.
    unrecharged: BTreeSet<Vital>,
    /// What the game said of the kit in use.
    kit_result: Option<KitResult>,
    /// The game's line for the vital spell out: when its vital has caught up, and whether it rose.
    spell_result: Option<(Duration, bool)>,
    /// Health as a heal found it full, under the most the client reads, and that most.
    full_health: Option<(u32, u32)>,
    failsafe: Option<Failsafe>,
    jump_due: bool,
    recall: Option<Recall>,
    recall_not_before: Duration,
    /// A recall went: the run stops, as RynthAi leaves the macro off after one.
    stop_run: Option<String>,
    /// The passes the player asked for, health first.
    asked: Vec<Asked>,
    last_heal_sent: Option<Duration>,
    /// When the last emergency kit or potion went while a heal spell settled.
    last_emergency_item: Option<Duration>,
    /// A monster within Auto-Combat's Monster Range.
    in_range: bool,
    /// Auto-Combat runs: Heal At holds in a fight.
    combat_on: bool,
    /// A monster struck at the character lately.
    struck: bool,
    /// A looting turn that goes before combat: Top Off HP holds meanwhile.
    loot_first: bool,
    /// Combat has the turn because no heal is landing: no stance change or wield meanwhile.
    heal_hold: bool,
    /// Until then Peace Mode For Kits goes without its peace: the server refused the change.
    no_kit_peace: Option<Duration>,
    /// In portal space: the failsafe doesn't count.
    portal_space: bool,
    notes: Vec<String>,
    /// The spells passed over for a component, for the Out of components window.
    short_spells: components::PassedSpells,
    /// Routine lines for the window's Log.
    details: Vec<String>,
    said: BTreeSet<String>,
    report: Report,
    last_look: Option<Duration>,
    /// Auto-Combat's Drain Health, which tops health off in a fight.
    drain: Option<Box<dyn FightDrain>>,
    /// The scripts that choose the heal.
    scripts: ScriptSpells,
    /// The heal a script chose: its spell, and the monster it drains.
    script_heal: Option<(u32, Option<u32>)>,
    /// The last look left health's top-off to the drain.
    drain_tops_off: bool,
    /// Recovery Retry's run of mana refusals under way.
    recovery: Option<Recovery>,
    /// Who is about and where the character stands, for Heal, Re-stam and Infuse Others.
    party: Option<Arc<Party>>,
    position: Option<Place>,
    /// When a cast on another character's vital may go again, by its name and the vital.
    /// With its vitals at the cast: a new word of them ends the rest.
    others_rest: BTreeMap<(String, Vital), (Duration, Option<crate::follow::Vitals>)>,
    /// Top Off To's runs, by the name and the vital: the percent at the last cast and its time.
    others_top_off: BTreeMap<(String, Vital), (u32, Duration)>,
    /// No dispel until then: the last one is given a moment to show.
    dispel_rest: Duration,
    /// The next dispel cast no sooner than this, and the next item used.
    dispel_cast_from: Duration,
    dispel_item_from: Duration,
    /// How often a dispel was cast at each debuff that is still on.
    dispel_tries: BTreeMap<u32, u32>,
    /// A dispel item's use to look at then: the item and the debuffs' spells it was for.
    dispel_check: Option<(Duration, String, Vec<u32>)>,
    /// Debuffs that stayed on after a dispel item: none is used on them again this
    /// session, as RynthAi's.
    dispel_stays: BTreeSet<u32>,
    /// The weapons last held in a melee or missile stance (Weapons Back After Heals).
    fight_hands: Hands,
    /// When a heal, restam or remana spell of its own last went out.
    vital_cast_at: Option<Duration>,
    /// The cast the last fight's weapons were put back for, or given up on.
    rearmed_for: Option<Duration>,
    /// The cast being re-armed for, and when it first could be.
    rearm_started: Option<(Duration, Duration)>,
    /// What the vitals step remembers between looks.
    vit: vitals::VitalsState,
}

impl AutoHeal {
    #[must_use]
    pub fn new(settings: HealSettings) -> Self {
        Self {
            settings,
            held: BTreeSet::new(),
            plans: Vec::new(),
            job: None,
            wait: None,
            sent: None,
            settling: None,
            tries: BTreeMap::new(),
            set_aside: BTreeMap::new(),
            hold_casting: None,
            hold_all: None,
            put_back_failed: 0,
            put_back_after: Duration::ZERO,
            bad_casters: BTreeMap::new(),
            wield_fails: BadCasters::default(),
            stance_fails: 0,
            buff_run: None,
            unrecharged: BTreeSet::new(),
            kit_result: None,
            spell_result: None,
            full_health: None,
            failsafe: None,
            jump_due: false,
            recall: None,
            recall_not_before: Duration::ZERO,
            stop_run: None,
            asked: Vec::new(),
            last_heal_sent: None,
            last_emergency_item: None,
            in_range: false,
            combat_on: false,
            struck: false,
            loot_first: false,
            heal_hold: false,
            no_kit_peace: None,
            portal_space: false,
            notes: Vec::new(),
            short_spells: components::PassedSpells::default(),
            details: Vec::new(),
            said: BTreeSet::new(),
            report: Report::default(),
            last_look: None,
            drain: None,
            scripts: ScriptSpells::default(),
            script_heal: None,
            drain_tops_off: false,
            recovery: None,
            party: None,
            position: None,
            others_rest: BTreeMap::new(),
            others_top_off: BTreeMap::new(),
            dispel_rest: Duration::ZERO,
            dispel_cast_from: Duration::ZERO,
            dispel_item_from: Duration::ZERO,
            dispel_tries: BTreeMap::new(),
            dispel_check: None,
            dispel_stays: BTreeSet::new(),
            fight_hands: Hands::default(),
            vital_cast_at: None,
            rearmed_for: None,
            rearm_started: None,
            vit: vitals::VitalsState::default(),
        }
    }

    /// Health's top-off waits in a fight while `drain` says Drain Health can be cast.
    #[must_use]
    pub fn with_drain(mut self, drain: Box<dyn FightDrain>) -> Self {
        self.drain = Some(drain);
        self
    }

    /// A script that holds the heals is asked for the spell first.
    #[must_use]
    pub fn with_scripts(mut self, scripts: ScriptSpells) -> Self {
        self.scripts = scripts;
        self
    }

    /// Tell the fight which weapon goes away for `caster`, held to cast a spell.
    fn put_away(&self, c: &Character, caster: u32) {
        if let (Some(d), Some(w)) = (&self.drain, c.weapon) {
            d.put_away(w, caster);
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

    /// The character, with the most health a heal found it to have (RynthAi's EffectiveMaxHealth).
    fn own(&self, view: &View<'_>) -> Option<Character> {
        let mut c = Self::character(view)?.as_ref().clone();
        if let Some((full, _)) = self.full_health {
            c.health.1 = full;
        }
        Some(c)
    }

    /// The game's lines for a heal that found health full, and for the vital spell out: its
    /// result, and not the time a rise takes to show, ends the wait (RynthAi's "ou cast" line).
    fn hear_results(&mut self, view: &View<'_>) {
        let Some(health) = Self::character(view).map(|c| c.health) else {
            return;
        };
        if self
            .full_health
            .is_some_and(|(full, most)| health.1 != most || health.0 > full)
        {
            self.full_health = None;
        }
        let mut full = self.kit_result == Some(KitResult::Full(Vital::Health));
        let out = match (&self.sent, &self.settling) {
            (Some(Sent::Restore { vital, choice, .. }), _)
                if matches!(choice.act, Act::Cast(_)) =>
            {
                Some((*vital, choice.what.as_str()))
            }
            (None, Some(s)) if s.cast && !s.landed => Some((s.vital, s.what.as_str())),
            _ => None,
        };
        let heard = out.and_then(|(vital, spell)| {
            let lines = &view.world.loot_lines;
            let n = lines.iter().find_map(|l| restored(l, spell, vital))?;
            Some((vital, n))
        });
        if let Some((vital, n)) = heard {
            full |= vital == Vital::Health && n == 0;
            let until = view.now + CATCH_UP;
            match self.settling.as_mut() {
                Some(s) => (s.until, s.landed) = (until, n > 0),
                None => self.spell_result = Some((until, n > 0)),
            }
        }
        if full && health.0 > 0 && health.0 < health.1 {
            self.full_health = Some((health.0, health.1));
        }
    }

    /// Work out each vital's list again, the next job and the row's lines.
    /// The dispel due for the debuffs on `c`: Cast Dispel Self first, then Use Dispel Items.
    /// `hold` is the caster from the pack a spell may hold.
    fn dispel_job(&self, c: &Character, hold: Option<u32>, now: Duration) -> Option<Dispel> {
        let s = &self.settings;
        if !(s.cast_dispel_self || s.use_dispel_items) || now < self.dispel_rest {
            return None;
        }
        let on = debuffs(c);
        self.dispel_cast(c, hold, &on, now)
            .or_else(|| self.dispel_item(c, &on, now))
    }

    /// Cast Dispel Self's cast: the known dispel that reaches the most of `on` for the least
    /// mana, of those the skill, the components and the mana allow. In a fight only in the magic
    /// stance, so no weapon is put away for it.
    fn dispel_cast(
        &self,
        c: &Character,
        hold: Option<u32>,
        on: &[(String, u32, &Debuff)],
        now: Duration,
    ) -> Option<Dispel> {
        let s = &self.settings;
        if !s.cast_dispel_self
            || now < self.dispel_cast_from
            // A dispel item was just used: what it took off is seen first.
            || self.dispel_check.is_some()
            || self.hold_casting.is_some()
            || (c.stance != Stance::Magic && self.in_combat(now))
        {
            return None;
        }
        let swap = match (c.caster, hold) {
            (Some(_), _) => None,
            (None, Some(id)) => Some(id),
            (None, None) => return None,
        };
        // While combat has the turn for the heals, nothing that changes the stance or wields.
        if self.heal_hold && (swap.is_some() || c.stance != Stance::Magic) {
            return None;
        }
        let on: Vec<_> = on
            .iter()
            .filter(|(_, _, d)| {
                self.dispel_tries
                    .get(&d.id)
                    .is_none_or(|n| *n < DISPEL_TRIES)
            })
            .collect();
        let usable = |sp: &DispelSpell| {
            let skill = c.skill(sp.school.skill());
            c.book.knows(sp.id)
                && skill.trained
                && s.levels.allows(skill.current, sp.level)
                && sp.mana <= c.mana.0
                && component_lacking(c, sp.id).is_none()
                && !self.set_aside.contains_key(&sp.name)
        };
        let (sp, reached) = c
            .book
            .catalogue
            .dispels
            .values()
            .filter(|sp| usable(sp))
            .map(|sp| {
                let reached: Vec<_> = on.iter().filter(|(_, _, d)| sp.reaches(d)).collect();
                (sp, reached)
            })
            .min_by_key(|(sp, r)| (std::cmp::Reverse(r.len()), sp.mana, sp.id))?;
        Some(Dispel {
            what: sp.name.clone(),
            act: Act::Cast(sp.id),
            swap,
            debuff: reached.first()?.0.clone(),
            on: reached.iter().map(|(_, _, d)| d.id).collect(),
        })
    }

    /// Use Dispel Items' item: VTank's in its order, then any other in the pack.
    fn dispel_item(
        &self,
        c: &Character,
        on: &[(String, u32, &Debuff)],
        now: Duration,
    ) -> Option<Dispel> {
        if !self.settings.use_dispel_items || now < self.dispel_item_from {
            return None;
        }
        let ready = |n: &String| !self.set_aside.contains_key(n);
        let listed = DISPEL_ITEMS.iter().filter_map(|(name, hardest)| {
            c.dispel_items
                .iter()
                .find(|(_, n)| n.eq_ignore_ascii_case(name) && ready(n))
                .map(|(id, n)| (*id, n, *hardest))
        });
        let others = c
            .dispel_items
            .iter()
            .filter(|(_, n)| {
                ready(n) && !DISPEL_ITEMS.iter().any(|(l, _)| n.eq_ignore_ascii_case(l))
            })
            .map(|(id, n)| (*id, n, u32::MAX));
        listed.chain(others).find_map(|(id, n, hardest)| {
            // One that stayed on after an item is left to run out.
            let on: Vec<_> = on
                .iter()
                .filter(|(_, d, sp)| *d <= hardest && !self.dispel_stays.contains(&sp.id))
                .collect();
            Some(Dispel {
                what: n.clone(),
                act: Act::Item(id),
                swap: None,
                debuff: on.first()?.0.clone(),
                on: on.iter().map(|(_, _, sp)| sp.id).collect(),
            })
        })
    }

    /// A dispel item's debuffs still on once it had time to work are set aside for the session,
    /// so no item is used on them again. One that went off is dispelled again when it comes back.
    fn dispel_verify(&mut self, c: &Character, now: Duration) {
        self.dispel_tries
            .retain(|id, _| c.effects.iter().any(|e| e.spell == *id));
        let Some((at, item, on)) = self.dispel_check.take() else {
            return;
        };
        if now < at {
            self.dispel_check = Some((at, item, on));
            return;
        }
        for (name, _, d) in debuffs(c) {
            if on.contains(&d.id) && self.dispel_stays.insert(d.id) {
                self.notes.push(format!(
                    "{name} remained active after using {item}. Auto-Heal will skip dispel items for this effect for the rest of the session."
                ));
            }
        }
    }

    /// The next step of a dispel: hold a caster and go into the magic stance for the spell, or
    /// use the item.
    fn dispel_step<C: From<Command>>(&mut self, c: &Character, d: Dispel) -> Step<C> {
        let what = dispel_doing(&d);
        let what = what.trim_end_matches('.').to_lowercase();
        match d.act {
            Act::Item(item) | Act::Kit(item) => {
                if !c.items_ready {
                    return Step::Working;
                }
                self.sent = Some(Sent::Dispel(d));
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
                if let (None, Some(caster)) = (c.caster, d.swap) {
                    if !c.items_ready {
                        return Step::Working;
                    }
                    self.put_away(c, caster);
                    self.sent = Some(Sent::Wield(caster));
                    return Step::Act(
                        command(
                            ActionKind::Use,
                            AutoDomain::Heal,
                            Command::Wield(caster),
                            "holding a caster to dispel",
                        )
                        .yielding(),
                    );
                }
                // Never the magic stance with nothing in hand: the job is chosen again.
                if c.caster.is_none() {
                    self.job = None;
                    self.last_look = None;
                    return Step::Working;
                }
                if c.stance != Stance::Magic {
                    self.sent = Some(Sent::Stance);
                    return Step::Act(command(
                        ActionKind::Mode,
                        AutoDomain::Heal,
                        Command::Fight(true),
                        "switching to magic mode to dispel",
                    ));
                }
                self.sent = Some(Sent::Dispel(d));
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

    /// Weapons Back After Heals: the next of the last fight's weapons to go back in hand, once a
    /// heal, restam or remana spell of its own went out with nothing to fight. Marks it done, or
    /// given up on, when there is none.
    fn rearm_next(&mut self, c: &Character, now: Duration) -> Option<(u32, Command)> {
        let cast = self.vital_cast_at?;
        if !self.settings.weapons_back || self.rearmed_for.is_some_and(|r| r >= cast) {
            return None;
        }
        // Nothing to fight, and no round of buffs or other job under way. Another vitals spell
        // may follow within a second.
        if self.in_combat(now)
            || self.job.is_some()
            || self.buff_run.is_some()
            || now.saturating_sub(cast) < REARM_SETTLE
        {
            return None;
        }
        let carried = |id: u32| {
            c.weapon == Some(id) || c.off_hand == Some(id) || c.stowed.iter().any(|i| i.id == id)
        };
        let next = self
            .fight_hands
            .main
            .filter(|m| carried(*m))
            .and_then(|_| self.fight_hands.next_back(c));
        // The give-up counts from the first moment it could go, as RynthAi's does.
        let started = match self.rearm_started {
            Some((for_cast, at)) if for_cast == cast => at,
            _ => {
                self.rearm_started = Some((cast, now));
                now
            }
        };
        if next.is_none() || now.saturating_sub(started) > REARM_GIVE_UP {
            self.rearmed_for = Some(cast);
            return None;
        }
        next
    }

    /// RynthAi's InCombatNow: a monster within Monster Range, or health fell lately.
    fn in_combat(&self, now: Duration) -> bool {
        self.in_range || self.health_fell_lately(now)
    }

    /// What the vitals step sees of `c` under `s` now.
    fn ctx<'a>(&self, c: &'a Character, s: &'a HealSettings, now: Duration) -> vitals::Ctx<'a> {
        let in_combat = self.in_combat(now);
        let buffing = self.buff_run.is_some();
        let hold = s
            .swap_to_caster
            .then(|| {
                c.pack_casters
                    .iter()
                    .copied()
                    .find(|id| !self.bad_casters.contains_key(id))
            })
            .flatten();
        let magic_fighter = self.combat_on
            && self
                .drain
                .as_ref()
                .and_then(|d| d.fights_with_magic())
                .unwrap_or(c.stance == Stance::Magic && c.caster.is_some());
        vitals::Ctx {
            c,
            s,
            // What missed too often is left a while.
            items: known(c)
                .into_iter()
                .filter(|r| !self.set_aside.contains_key(&r.name))
                .collect(),
            now,
            in_combat,
            fight_lines: in_combat || buffing,
            fight_hp_line: (in_combat && self.combat_on && !self.loot_first) || buffing,
            magic_fighter,
            monster_near: self.in_range && self.combat_on,
            hold,
            heal_hold: self.heal_hold,
            buff_needs: self.buff_run.and_then(|r| r.waits_for),
            struck: self.struck,
        }
    }

    /// The settings the vitals step goes by now: with Replenish Health off, only its
    /// emergency line is left, and the heal chain goes under it in any stance.
    fn lines_now(&self) -> HealSettings {
        let mut s = self.settings.clone();
        if self.unrecharged.contains(&Vital::Health) {
            let floor = if s.health_emergency_below > 0 {
                (s.health_emergency_below + 1).min(100)
            } else {
                0
            };
            s.health_below = floor;
            s.health_idle_below = floor;
            s.stamina_to_health_below = 0;
        }
        s
    }

    /// Works out the next job and the row's lines afresh.
    fn look(&mut self, c: &Character, now: Duration) {
        self.last_look = Some(now);
        self.set_aside.retain(|_, (t, _)| *t > now);
        if self.hold_casting.as_ref().is_some_and(|(t, _)| *t <= now) {
            self.hold_casting = None;
        }
        if self.hold_all.as_ref().is_some_and(|(t, _)| *t <= now) {
            self.hold_all = None;
        }
        self.bad_casters.retain(|_, (t, _)| *t > now);
        self.others_rest.retain(|_, (t, _)| *t > now);
        self.end_top_offs(now);
        self.vit.parked.retain(|_, (t, _)| *t > now);
        if self
            .recovery
            .as_ref()
            .is_some_and(|r| now.saturating_sub(r.last_refusal) > RECOVERY_STALE)
        {
            self.end_recovery(now, Err("no refusal for a while"));
        }
        self.tick_wand_gate(now);
        let s = self.lines_now();
        let x = self.ctx(c, &s, now);
        self.drain_tops_off = false;
        self.wait = None;
        let outcome = if self.hold_all.is_some() {
            None
        } else {
            self.check_vitals(&x)
        };
        let plans = self.display_plans(&x);
        let hold = x.hold;
        self.job = match outcome {
            Some(vitals::Outcome::Do {
                vital,
                choice,
                restam,
            }) => Some(Job::Restore {
                vital,
                choice,
                restam,
            }),
            Some(vitals::Outcome::Wait { vital, why }) => {
                self.wait = Some((vital, why));
                None
            }
            None => None,
        };
        let mut notes: Vec<String> = Vec::new();
        let push = |notes: &mut Vec<String>, l: String| {
            if !notes.contains(&l) {
                notes.push(l);
            }
        };
        let (other, others_said, others_short) = self.others_job(c, hold, now);
        for l in others_said {
            push(&mut notes, l);
        }
        let mut settings = Vec::new();
        for p in &plans {
            settings.push(lines_said(&self.settings, c, p));
            if p.line.is_none() || p.held {
                continue;
            }
            for (_, u) in &p.unusable {
                // Kits waiting out the magic stance, or potions turned off, are no news.
                if matches!(u, Unusable::MagicStance | Unusable::PotionsOff) {
                    continue;
                }
                // A pack with none of a kind is only worth a line when nothing else works.
                if u.lasting() || !u.pack_empty() {
                    push(&mut notes, u.sentence());
                }
            }
            if let Some(n) = p.nothing() {
                push(&mut notes, n);
            }
        }
        for (_, why) in self.set_aside.values().chain(self.bad_casters.values()) {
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
        // Its own vitals first; then a dispel; then the others'.
        self.dispel_verify(c, now);
        if self.job.is_none() && self.wait.is_none() && self.hold_all.is_none() {
            self.job = self.dispel_job(c, hold, now).map(Job::Dispel);
        }
        if self.job.is_none() && self.wait.is_none() && self.hold_all.is_none() {
            if let Some(v) = other.as_ref().map(|o| o.vital).or(others_short) {
                self.note_short_other(c, v, hold, now);
            }
            self.job = other.map(Job::Other);
        }
        let low = plans.iter().find(|p| p.low() && !p.held);
        let doing = match &self.job {
            Some(Job::Restore { vital, choice, .. }) => Some(doing(*vital, choice)),
            Some(Job::Other(o)) => Some(format!(
                "Casting {} on {} for {}.",
                o.choice.what,
                o.name,
                o.vital.name()
            )),
            Some(Job::Dispel(d)) => Some(dispel_doing(d)),
            None => match (&self.wait, low) {
                (Some((_, why)), _) => Some(why.clone()),
                (None, _) if self.drain_tops_off => {
                    Some("Drain Health tops off health in the fight.".to_owned())
                }
                (None, Some(p)) => Some(format!(
                    "{} is under its line and nothing can restore it now.",
                    p.vital.title()
                )),
                (None, None) if plans.iter().any(|p| p.line.is_some() && !p.held) => {
                    Some("Every vital it watches is above its line.".to_owned())
                }
                (None, None) => None,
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
        };
        self.plans = plans;
    }

    /// Whether `v` is under its fight or emergency line: a top-off waits its turn, and only this
    /// stops others.
    fn urgent(&self, c: &Character, v: Vital) -> bool {
        let s = &self.settings;
        s.fight_line(v, c).is_some_and(|l| under(c, v, l)) || under(c, v, s.emergency_line(v))
    }

    /// Whether a vital the last look found over its line is under it now: looked at again at
    /// once, not at the next second.
    fn newly_low(&self, c: &Character) -> bool {
        self.plans
            .iter()
            .any(|p| !p.low() && !p.held && p.line.is_some_and(|l| under(c, p.vital, l)))
    }

    /// Counts the failsafe's rounds: under the emergency line, a round with no heal landing is a
    /// failed one. After a few the next step jumps, and with the recall on casts Lifestone Recall.
    fn failsafe_tick(&mut self, c: &Character, now: Duration) {
        let s = &self.settings;
        let at = s.health_emergency_below;
        let (cur, most) = c.health;
        let can_heal = self.plans.first().is_some_and(|p| !p.usable.is_empty())
            || self
                .last_heal_sent
                .is_some_and(|t| now.saturating_sub(t) <= HEALED_LATELY);
        if self.recall.is_some()
            || !s.failsafe
            || at == 0
            || cur == 0
            || self.portal_space
            || !under(c, Vital::Health, at)
            || !can_heal
        {
            self.failsafe = None;
            return;
        }
        let pct = u32::try_from(u64::from(cur) * 100 / u64::from(most)).unwrap_or(0);
        let Some(f) = self.failsafe.as_mut() else {
            self.failsafe = Some(Failsafe {
                round_start: now,
                low: pct,
                rounds: 0,
                jumped: false,
            });
            return;
        };
        if pct >= f.low + FAILSAFE_RISE {
            // A heal landed: count again from here.
            *f = Failsafe {
                round_start: now,
                low: pct,
                rounds: 0,
                jumped: f.jumped,
            };
            return;
        }
        f.low = f.low.min(pct);
        if now.saturating_sub(f.round_start) < FAILSAFE_ROUND {
            return;
        }
        f.rounds += 1;
        f.round_start = now;
        let recalling = s.failsafe_recall;
        let secs = f64::from(f.rounds) * FAILSAFE_ROUND.as_secs_f64();
        let line = if f.jumped {
            if f.rounds < ROUNDS_TO_RECALL || !recalling {
                return;
            }
            f.rounds = 0;
            if now < self.recall_not_before {
                // The last recall never went: heal on and jump again, the next recall after its
                // wait.
                f.jumped = false;
                return;
            }
            format!(
                "Health is {pct} percent and still no heal has landed in {secs} seconds since the jump."
            )
        } else {
            let needed = if recalling {
                ROUNDS_TO_JUMP_RECALLING
            } else {
                ROUNDS_TO_JUMP
            };
            if f.rounds < needed {
                return;
            }
            f.jumped = true;
            f.rounds = 0;
            self.jump_due = true;
            format!(
                "Health is {pct} percent, under its emergency line, and no heal has landed in {secs} seconds. Auto-Heal jumps to break a stuck cast."
            )
        };
        self.notes.push(line);
        if recalling {
            match self.recall_unready(c, now) {
                None => {
                    self.notes.push(
                        "Auto-Heal casts Lifestone Recall and retains priority until the spell takes effect."
                            .to_owned(),
                    );
                    self.recall = Some(Recall {
                        started: now,
                        sends: 0,
                        next_at: now,
                        wait: String::new(),
                    });
                    self.failsafe = None;
                }
                Some(why) => self.note_once(format!("Lifestone Recall can't be cast: {why}")),
            }
        }
    }

    /// Why the failsafe can't cast Lifestone Recall now, if it can't (RynthAi's RecallUnavailable,
    /// with the caster it needs).
    fn recall_unready(&self, c: &Character, now: Duration) -> Option<String> {
        if now < self.recall_not_before {
            return Some(format!(
                "the last recall never went, and the next waits {} seconds.",
                self.recall_not_before.saturating_sub(now).as_secs()
            ));
        }
        if !c.book.knows(LIFESTONE_RECALL) {
            return Some("this character doesn't know it.".to_owned());
        }
        if !c.skill(School::Item.skill()).trained {
            return Some("it requires Item Enchantment.".to_owned());
        }
        let cost = c
            .book
            .catalogue
            .spells
            .get(&LIFESTONE_RECALL)
            .map_or(0, |sp| sp.mana);
        if cost > 0 && c.mana.1 > 0 && c.mana.0 < cost {
            return Some(format!("mana {} is under its cost of {cost}.", c.mana.0));
        }
        (c.caster.is_none() && self.pack_caster(c).is_none())
            .then(|| "no wand, staff or orb is held or in the pack.".to_owned())
    }

    /// A caster from the pack the failsafe may take up: not one the server would not let it hold.
    fn pack_caster(&self, c: &Character) -> Option<u32> {
        if !self.settings.swap_to_caster {
            return None;
        }
        c.pack_casters
            .iter()
            .copied()
            .find(|id| !self.bad_casters.contains_key(id))
    }

    /// Under the emergency line while a heal spell waits to land, a kit or potion, at most every
    /// 2.5 seconds (RynthAi's TryEmergencyHealWhilePending).
    fn emergency_item<C: From<Command>>(
        &mut self,
        c: &Character,
        now: Duration,
    ) -> Option<Step<C>> {
        if self.held.contains(&Vital::Health)
            || !c.items_ready
            || self
                .last_emergency_item
                .is_some_and(|t| now.saturating_sub(t) < EMERGENCY_ITEM_EVERY)
        {
            return None;
        }
        let s = self.lines_now();
        let x = self.ctx(c, &s, now);
        let choice = self.emergency_while_pending(&x)?;
        self.last_emergency_item = Some(now);
        let what = match choice.method {
            Method::Kits => format!("using {} on health while a heal spell lands", choice.what),
            _ => format!("drinking {} while a heal spell lands", choice.what),
        };
        let cmd = match choice.act {
            Act::Kit(item) => kit_use(c, item),
            Act::Item(item) | Act::Cast(item) => Command::Use(item),
        };
        if matches!(choice.act, Act::Item(_)) {
            self.vit.last_potion = Some(now);
        }
        self.kit_result = None;
        self.sent = Some(Sent::Restore {
            vital: Vital::Health,
            before: c.health.0,
            choice,
        });
        Some(Step::Act(command(
            ActionKind::Use,
            AutoDomain::Heal,
            cmd,
            &what,
        )))
    }

    /// The failsafe's jump, then its recall, before anything else.
    fn failsafe_step<C: From<Command>>(&mut self, c: &Character, now: Duration) -> Option<Step<C>> {
        if self.jump_due {
            self.jump_due = false;
            self.sent = Some(Sent::Jump);
            return Some(Step::Act(command(
                ActionKind::Move,
                AutoDomain::Heal,
                Command::JUMP_IN_PLACE,
                "jumping to break a stuck cast",
            )));
        }
        let r = self.recall.as_mut()?;
        // Given up: every cast went with no portal space, or it couldn't go in time.
        let spent = r.sends >= RECALL_SENDS && now >= r.next_at;
        if spent || now.saturating_sub(r.started) >= RECALL_GIVE_UP {
            let why = if r.sends == 0 {
                let seen = if r.wait.is_empty() {
                    "no reason seen"
                } else {
                    r.wait.as_str()
                };
                format!(
                    "Emergency Lifestone Recall was not cast within {} seconds ({seen})",
                    RECALL_GIVE_UP.as_secs()
                )
            } else {
                format!(
                    "No portal space after {} failed or fizzled casts of Lifestone Recall",
                    r.sends
                )
            };
            self.notes.push(format!(
                "{why}. Healing goes on, and the next recall waits at least {} s.",
                RECALL_AGAIN.as_secs()
            ));
            self.recall = None;
            self.recall_not_before = now + RECALL_AGAIN;
            return None;
        }
        if now < r.next_at || r.sends >= RECALL_SENDS {
            return Some(Step::Working);
        }
        if c.busy {
            r.wait = "the server is answering the last action".to_owned();
            return Some(Step::Working);
        }
        if c.caster.is_none() {
            let Some(caster) = self.pack_caster(c) else {
                if let Some(r) = self.recall.as_mut() {
                    r.wait = "no wand, staff or orb to hold".to_owned();
                }
                return Some(Step::Working);
            };
            if !c.items_ready {
                return Some(Step::Working);
            }
            self.sent = Some(Sent::Wield(caster));
            return Some(Step::Act(
                command(
                    ActionKind::Use,
                    AutoDomain::Heal,
                    Command::Wield(caster),
                    "holding a caster to recall",
                )
                .yielding(),
            ));
        }
        if c.stance != Stance::Magic {
            self.sent = Some(Sent::Stance);
            return Some(Step::Act(command(
                ActionKind::Mode,
                AutoDomain::Heal,
                Command::Fight(true),
                "switching to magic mode to recall",
            )));
        }
        r.sends += 1;
        r.next_at = now + RECALL_RESEND;
        r.wait.clear();
        self.sent = Some(Sent::Recall);
        Some(Step::Act(command(
            ActionKind::Cast,
            AutoDomain::Heal,
            Command::Cast {
                spell: LIFESTONE_RECALL,
                target: None,
            },
            "casting Lifestone Recall to get away",
        )))
    }

    fn set_aside_for(&mut self, what: &str, now: Duration, secs: u64, why: String) {
        self.note_once(why.clone());
        self.set_aside
            .insert(what.to_owned(), (now + Duration::from_secs(secs), why));
    }

    /// Heal, Re-stam and Infuse Others: the fellow or other character of the player's in view and
    /// within Heal Others Range whose health, then stamina, then mana is furthest under its line,
    /// with the Other spell for it; then, with none under a line, one being topped off; and what
    /// keeps one under its line from being restored.
    fn others_job(
        &self,
        c: &Character,
        hold: Option<u32>,
        now: Duration,
    ) -> (Option<Other>, Vec<String>, Option<Vital>) {
        let s = &self.settings;
        let mut said = Vec::new();
        let mut short = None;
        if !s.heals_others() || self.hold_casting.is_some() {
            return (None, said, None);
        }
        let (Some(party), Some(me)) = (&self.party, self.position) else {
            return (None, said, None);
        };
        // Infuse Mana Other gives away the character's own mana: only while it can spare it.
        let spare_mana = c.mana.1 > 0 && vitals::pct(c.mana) > s.infuse_own_mana_above;
        let reach = f32::from(u16::try_from(s.others_range).unwrap_or(u16::MAX));
        for topping in [false, true] {
            for v in Vital::ALL {
                let line = s.others_line(v);
                let to = s.others_to(v);
                if line == 0 || (topping && to == 0) || (v == Vital::Mana && !spare_mana) {
                    continue;
                }
                let mut low: Vec<(u32, &crate::follow::Mate, u32)> = party
                    .mates
                    .iter()
                    .filter(|m| m.in_view && (m.fellow || m.local))
                    .filter_map(|m| {
                        let id = m.id?;
                        let place = m.place?;
                        if crate::follow::distance(&me, &place) > reach {
                            return None;
                        }
                        let vitals = m.vitals?;
                        let pct = vitals.percent(v)?;
                        // One whose health is gone is dead: no heal lands on it.
                        let alive = !vitals.dead();
                        let key = (m.name.to_lowercase(), v);
                        let resting = self
                            .others_rest
                            .get(&key)
                            .is_some_and(|(t, at)| now < *t && at.is_none_or(|a| a == vitals));
                        let wanted = if topping {
                            pct >= line && pct < to && self.others_top_off.contains_key(&key)
                        } else {
                            pct < line
                        };
                        (alive && wanted && !resting).then_some((pct, m, id))
                    })
                    .collect();
                low.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.name.cmp(&b.1.name)));
                // A caster is taken up from the pack for another's health, and for its stamina or
                // mana only out of a fight, as for the character's own.
                let hold = hold.filter(|_| v == Vital::Health || !c.fighting);
                // The one lowest is the one asked about; what stands in its way leaves this vital.
                if let Some((pct, m, target)) = low.into_iter().next() {
                    match spell_for_other_holding(c, s, v, hold) {
                        Ok(choice) => {
                            let restance = choice.swap.is_some() || c.stance != Stance::Magic;
                            if !(self.set_aside.contains_key(&choice.what)
                                || (self.heal_hold && restance))
                            {
                                return (
                                    Some(Other {
                                        name: m.name.clone(),
                                        target,
                                        vital: v,
                                        choice,
                                        percent: pct,
                                        seen: m.vitals,
                                    }),
                                    said,
                                    None,
                                );
                            }
                        }
                        Err(why) if !topping => {
                            if matches!(why, Unusable::NoComponent { .. }) {
                                short.get_or_insert(v);
                            }
                            said.push(format!(
                                "{}'s {} is under the others' line, but {}",
                                m.name,
                                v.name(),
                                lower_first(&why.sentence())
                            ));
                        }
                        Err(_) => {}
                    }
                }
            }
        }
        (None, said, short)
    }

    /// The best spell for another's `v` was passed over for a component, if it was.
    fn note_short_other(&mut self, c: &Character, v: Vital, hold: Option<u32>, now: Duration) {
        if !c.components_required {
            return;
        }
        let best = spell_for_other_holding(&components::supplied(c), &self.settings, v, hold);
        let Ok(Choice {
            what,
            act: Act::Cast(id),
            ..
        }) = best
        else {
            return;
        };
        if component_lacking(c, id).is_some() {
            self.short_spells
                .note(Some(c), (id, &what), OTHERS_INSTEAD, now);
        }
    }

    /// Ends the top-off runs that reached their percent, had no cast for [`TOP_OFF_HOLD`], showed
    /// no gain once the last cast settled, or whose character is gone or dead, as RynthAi's.
    fn end_top_offs(&mut self, now: Duration) {
        if self.others_top_off.is_empty() {
            return;
        }
        let s = &self.settings;
        let party = self.party.clone();
        let rest = &self.others_rest;
        self.others_top_off.retain(|(name, v), (at_cast, cast_at)| {
            let to = s.others_to(*v);
            if !s.heals_others() || to == 0 || now.saturating_sub(*cast_at) > TOP_OFF_HOLD {
                return false;
            }
            let Some(vitals) = party.as_ref().and_then(|p| {
                p.mates
                    .iter()
                    .find(|m| m.name.eq_ignore_ascii_case(name))
                    .and_then(|m| m.vitals)
            }) else {
                return false;
            };
            let Some(pct) = vitals.percent(*v) else {
                return false;
            };
            let settling = rest.get(&(name.clone(), *v)).is_some_and(|(t, _)| now < *t);
            !vitals.dead() && pct < to && (settling || pct > *at_cast)
        });
    }

    /// The server refused a recovery spell for mana. True when it is tried again soon, as
    /// Recovery Retry has it; false when that can't help and casting waits as before.
    fn recovery_refused(&mut self, c: &Character, choice: &Choice, now: Duration) -> bool {
        let Act::Cast(spell) = choice.act else {
            return false;
        };
        let Some(sp) = recovery_spell(c, spell).cloned() else {
            return false;
        };
        let r = self.recovery.get_or_insert_with(|| Recovery {
            started: now,
            last_refusal: now,
            refusals: 0,
            next: BTreeMap::new(),
        });
        r.refusals += 1;
        r.last_refusal = now;
        let refusals = r.refusals;
        if let Some(why) = recovery_blocked(c, &self.settings, &sp) {
            self.end_recovery(now, Err(&why));
            return false;
        }
        if refusals >= RECOVERY_REFUSALS {
            self.end_recovery(now, Err(&format!("{refusals} refusals in a row")));
            return false;
        }
        let ms = self
            .settings
            .recovery_retry_ms
            .clamp(*RECOVERY_RETRY_MS.start(), *RECOVERY_RETRY_MS.end());
        if let Some(r) = &mut self.recovery {
            r.next.insert(
                choice.what.clone(),
                now + Duration::from_millis(u64::from(ms)),
            );
        }
        if refusals == 1 {
            self.notes.push(format!(
                "{} needs more mana. Retrying every {ms} ms up to {RECOVERY_REFUSALS} times in \
                 case Mana Conversion lowers the cost.",
                choice.what
            ));
        }
        true
    }

    /// Recovery Retry's run ends: `Ok` with the spell that went through, else why it stopped.
    fn end_recovery(&mut self, now: Duration, how: Result<&str, &str>) {
        let Some(r) = self.recovery.take() else {
            return;
        };
        let secs = now.saturating_sub(r.started).as_secs_f32();
        self.notes.push(match how {
            Ok(what) => format!(
                "{what} succeeded after the server rejected {} for insufficient mana ({secs:.1} seconds).",
                plural(r.refusals, "cast")
            ),
            Err(why) => format!(
                "Recovery Retry stopped after {} refused for mana: {why}.",
                plural(r.refusals, "cast")
            ),
        });
    }

    /// When the spell `what` may be tried again after a mana refusal, while that is to come.
    fn retry_wait(&self, what: &str, now: Duration) -> Option<Duration> {
        self.recovery
            .as_ref()
            .and_then(|r| r.next.get(what))
            .copied()
            .filter(|t| now < *t)
    }

    /// Heal At holds for health now: in a fight Auto-Combat fights unless looting goes before it, or
    /// through a round of buffs.
    fn fight_hp_line(&self, view: &View<'_>) -> bool {
        let w = view.world;
        let in_fight = w.threat.in_range || self.health_fell_lately(view.now);
        (in_fight && w.threat.combat_on && !w.loot_first) || w.buff_run.is_some()
    }

    /// A restore is on its way: its answer is awaited, and an action of a Re-stam To run counts.
    /// Takes a pass the player asked for. A press while the same one waits is no second pass.
    fn ask(&mut self, what: AskedFor) {
        if self.asked.iter().any(|a| a.what == what) {
            return;
        }
        self.asked.push(Asked {
            what,
            at: None,
            job: None,
            why: String::new(),
        });
        self.asked.sort_by_key(|a| a.what.rank());
    }

    /// What holds an asked pass back now, if anything (RynthAi's RechargeBusyReason).
    fn asked_busy(&self, c: &Character) -> Option<&'static str> {
        if c.health.1 == 0 {
            return Some("vitals not read yet");
        }
        let kit_sent = matches!(
            &self.sent,
            Some(Sent::Restore {
                choice: Choice {
                    act: Act::Kit(_),
                    ..
                },
                ..
            })
        );
        if kit_sent || self.settling.as_ref().is_some_and(|s| s.kit && !s.landed) {
            return Some("a kit is in flight");
        }
        if self.sent.is_some() {
            return Some("a cast is in flight");
        }
        c.busy.then_some("server answering the last action")
    }

    /// The first asked pass's next step, if it has one now (RynthAi's TickRechargeRequest and
    /// TickOneTouchRequest). A pass that ends says so in the log.
    fn asked_step<C: From<Command>>(&mut self, c: &Character, now: Duration) -> Option<Step<C>> {
        let mut a = self.asked.first()?.clone();
        // Off duty no turn ends a settle: it ends when the vital rose or its time is over.
        if let Some(s) = &self.settling {
            if s.vital.of(c).0 > s.before || now >= s.until {
                self.settling = None;
            }
        }
        let at = *a.at.get_or_insert(now);
        let name = a.what.title();
        let late = now.saturating_sub(at) >= a.what.wait();
        let line = vitals::vitals_line(c);
        if let Some(busy) = self.asked_busy(c) {
            if late {
                self.asked.remove(0);
                self.notes.push(format!(
                    "{name} was not done because the character stayed busy ({busy})."
                ));
                return None;
            }
            self.asked[0] = a;
            return Some(Step::Working);
        }
        if a.job.is_none() {
            let s = self.lines_now();
            let mut x = self.ctx(c, &s, now);
            let pick = match a.what {
                AskedFor::Recharge => {
                    // The Top Off lines, monsters or not.
                    x.in_combat = false;
                    x.fight_lines = false;
                    x.fight_hp_line = false;
                    self.recharge_pick(&x)
                }
                AskedFor::OneTouch(v) => self.one_touch_pick(&x, v),
            };
            match pick {
                vitals::Pick::Do {
                    vital,
                    choice,
                    restam,
                    aside,
                } => a.job = Some((vital, choice, restam, aside)),
                vitals::Pick::Wait(why) => {
                    if late {
                        self.asked.remove(0);
                        self.notes
                            .push(format!("{name} was not done in time ({why})."));
                        return None;
                    }
                    a.why = why;
                    self.asked[0] = a;
                    return Some(Step::Working);
                }
                vitals::Pick::Said(said) => {
                    self.asked.remove(0);
                    self.notes.push(said);
                    return None;
                }
            }
        }
        let (vital, choice, restam, aside) = a.job.clone()?;
        let step = self.restore_step(c, now, vital, choice.clone(), restam);
        if matches!(self.sent, Some(Sent::Restore { .. })) {
            let how = match choice.method {
                Method::Kits if vital == Vital::Health => "using a healing kit".to_owned(),
                Method::Kits => "using a stamina kit".to_owned(),
                Method::Potions | Method::Food => "drinking a potion".to_owned(),
                Method::Spells => format!("casting {}", choice.what),
            };
            self.asked.remove(0);
            self.notes.push(format!("{name} is {how}{aside} ({line})."));
            return Some(step);
        }
        if late {
            self.asked.remove(0);
            let why = if a.why.is_empty() {
                "getting ready"
            } else {
                a.why.as_str()
            };
            self.notes
                .push(format!("{name} was not done in time ({why})."));
            return None;
        }
        a.why = "getting ready".to_owned();
        self.asked[0] = a;
        Some(step)
    }

    /// The next step of restoring `vital` with `choice`: peace for a kit, a caster in hand and
    /// the magic stance for a spell, then the use or the cast.
    fn restore_step<C: From<Command>>(
        &mut self,
        c: &Character,
        now: Duration,
        vital: Vital,
        choice: Choice,
        restam: bool,
    ) -> Step<C> {
        let before = vital.of(c).0;
        let what = match choice.method {
            Method::Kits => format!("using {} on {}", choice.what, vital.name()),
            Method::Spells => format!("casting {}", choice.what),
            Method::Potions => format!("drinking {}", choice.what),
            Method::Food => format!("eating {}", choice.what),
        };
        match choice.act {
            // Item use waits only for the client's own readiness (an attack swing, a
            // move under way), and the stance never stops it.
            Act::Kit(_) | Act::Item(_) if !c.items_ready => Step::Working,
            // Peace Mode For Kits: to peace first, and the kit next. Not while combat
            // holds the stance, nor for a minute after the server refused the change.
            Act::Kit(_)
                if self.settings.peace_for_kits
                    && c.stance != Stance::Peace
                    && !self.heal_hold
                    && self.no_kit_peace.is_none_or(|t| now >= t) =>
            {
                self.sent = Some(Sent::KitPeace);
                Step::Act(command(
                    ActionKind::Mode,
                    AutoDomain::Heal,
                    Command::Fight(false),
                    "going to peace for the healing kit",
                ))
            }
            Act::Kit(kit) => {
                self.kit_result = None;
                self.sent_restore(vital, choice, before, restam);
                Step::Act(command(
                    ActionKind::Use,
                    AutoDomain::Heal,
                    kit_use(c, kit),
                    &what,
                ))
            }
            Act::Item(item) => {
                self.vit.last_potion = Some(now);
                self.sent_restore(vital, choice, before, restam);
                Step::Act(command(
                    ActionKind::Use,
                    AutoDomain::Heal,
                    Command::Use(item),
                    &what,
                ))
            }
            Act::Cast(spell) => {
                // Refused for mana lately: Recovery Retry's gap first.
                if c.busy || self.retry_wait(&choice.what, now).is_some() {
                    return Step::Working;
                }
                if let (None, Some(caster)) = (c.caster, choice.swap) {
                    if !c.items_ready {
                        return Step::Working;
                    }
                    self.vit.swap_since = Some(now);
                    self.put_away(c, caster);
                    self.sent = Some(Sent::Wield(caster));
                    return Step::Act(
                        command(
                            ActionKind::Use,
                            AutoDomain::Heal,
                            Command::Wield(caster),
                            "holding a caster to heal",
                        )
                        .yielding(),
                    );
                }
                // Never the magic stance with nothing in hand: the job is chosen again.
                if c.caster.is_none() {
                    self.job = None;
                    self.last_look = None;
                    return Step::Working;
                }
                if c.stance != Stance::Magic {
                    self.sent = Some(Sent::Stance);
                    return Step::Act(command(
                        ActionKind::Mode,
                        AutoDomain::Heal,
                        Command::Fight(true),
                        "switching to magic mode to heal",
                    ));
                }
                self.vit.last_cast = Some(now);
                self.sent_restore(vital, choice, before, restam);
                let script = self.script_heal.filter(|(sp, _)| *sp == spell);
                let target = script.and_then(|(_, t)| t);
                if script.is_some() {
                    let at = target.unwrap_or(c.id);
                    self.scripts.sent(Kind::Heal, spell, at, now);
                }
                Step::Act(command(
                    ActionKind::Cast,
                    AutoDomain::Heal,
                    Command::Cast { spell, target },
                    &what,
                ))
            }
        }
    }

    fn sent_restore(&mut self, vital: Vital, choice: Choice, before: u32, restam: bool) {
        if restam {
            self.vit.restam_casts += 1;
        }
        self.spell_result = None;
        self.sent = Some(Sent::Restore {
            vital,
            choice,
            before,
        });
    }

    /// One more miss of `what`. After [`TRIES`] in a row it is left for 2 minutes, saying `line`
    /// with `{tries}` the count.
    fn missed(&mut self, what: &str, now: Duration, line: &str) {
        let n = self.tries.entry(what.to_owned()).or_insert(0);
        *n += 1;
        if *n >= TRIES {
            let tries = *n;
            self.tries.remove(what);
            self.set_aside_for(what, now, 120, line.replace("{tries}", &tries.to_string()));
        }
    }

    /// The answer to a kit, potion or vital spell of its own.
    fn restore_answered(
        &mut self,
        answer: &Answer,
        view: &View<'_>,
        vital: Vital,
        choice: &Choice,
        before: u32,
        failure: Option<String>,
    ) {
        let now = view.now;
        let c = Self::character(view).cloned();
        if vital == Vital::Health {
            self.last_heal_sent = Some(now);
        }
        let family = match choice.act {
            Act::Cast(id) => c
                .as_ref()
                .and_then(|c| c.book.catalogue.vital_spells.get(&id))
                .and_then(VitalFamily::of),
            _ => None,
        };
        let Some(why) = failure else {
            if matches!(choice.act, Act::Cast(_)) {
                self.vital_cast_at = Some(now);
                self.vit.swap_since = None;
                self.vit.busy_streak = 0;
            }
            if self
                .recovery
                .as_ref()
                .is_some_and(|r| r.next.contains_key(&choice.what))
            {
                self.end_recovery(now, Ok(&choice.what));
            }
            let kit = matches!(choice.act, Act::Kit(_));
            let result = self.spell_result.take();
            self.settling = Some(Settling {
                vital,
                what: choice.what.clone(),
                before,
                lowest: before,
                until: result.map_or(now + if kit { KIT_SETTLE } else { SETTLE }, |(t, _)| t),
                kit,
                cast: matches!(choice.act, Act::Cast(_)),
                landed: result.is_some_and(|(_, rose)| rose),
            });
            return;
        };
        let code = code_of(&why);
        // A timeout or a fizzle says nothing of the method: again. Too busy waits longer each time.
        if answer.is_soft() {
            if family.is_some() && (why == "busy" || code == Some(crate::activity::TOO_BUSY)) {
                self.too_busy(now);
            }
            return;
        }
        match (choice.act, family) {
            (Act::Cast(_), Some(fam)) if code == Some(0x0401) => {
                if fam == VitalFamily::StaminaToMana {
                    self.vit.mana_refused_at = Some(now);
                }
                // Recovery Retry: the same spell again after its gap, where a roll of Mana
                // Conversion may let it through, or else the family rests a moment.
                let retried = c
                    .as_ref()
                    .is_some_and(|c| self.recovery_refused(c, choice, now));
                if !retried {
                    self.park(
                        fam,
                        now,
                        vitals::LOW_MANA_REST,
                        format!(
                            "the server said there was not enough mana for {}",
                            choice.what
                        ),
                    );
                }
            }
            (Act::Cast(id), _) if code == Some(0x0400) => {
                let c = self.own(view);
                self.short_spells
                    .note(c.as_ref(), (id, &choice.what), HEAL_INSTEAD, now);
                // The level after it goes next.
                self.set_aside_for(
                    &choice.what,
                    now,
                    vitals::NO_COMPONENTS_REST.as_secs(),
                    format!(
                        "{} is skipped for 10 minutes: the server said a component is missing.",
                        choice.what
                    ),
                );
            }
            (Act::Cast(_), Some(fam)) if code.and_then(hopeless).is_some() => {
                let h = code.and_then(hopeless).unwrap_or_default();
                self.note_once(format!(
                    "{} rests 2 minutes: the server said {h}",
                    fam.name()
                ));
                self.park(fam, now, vitals::FAMILY_REST, h.to_owned());
            }
            (_, _) if why.contains("refused by the client") => {
                self.missed(
                    &choice.what,
                    now,
                    &format!(
                        "The client would not use {} {{tries}} consecutive times. Retrying in 2 minutes.",
                        choice.what
                    ),
                );
            }
            (Act::Kit(id), _) => {
                let trained = c.as_ref().is_some_and(|c| c.skill(HEALING).trained);
                self.kit_refused(id, now, code, trained);
            }
            (Act::Cast(_), _) => {
                self.missed(
                    &choice.what,
                    now,
                    &format!(
                        "{} failed {{tries}} consecutive times. Retrying in 2 minutes.",
                        choice.what
                    ),
                );
            }
            (Act::Item(_), _) => self.set_aside_for(
                &choice.what,
                now,
                60,
                format!("{} could not be used: {why}", choice.what),
            ),
        }
    }
}

/// A wield of a caster for a heal is in flight this long at most.
const SWAP_FLIGHT: Duration = Duration::from_secs(5);

/// "1 cast", "3 casts".
fn plural(n: u32, word: &str) -> String {
    if n == 1 {
        format!("1 {word}")
    } else {
        format!("{n} {word}s")
    }
}

/// `s` with its first letter small, to go on after a comma.
fn lower_first(s: &str) -> String {
    let mut chars = s.chars();
    chars
        .next()
        .map_or_else(String::new, |f| f.to_lowercase().chain(chars).collect())
}

/// The row's line for `p`: when its vital is restored, and with what.
fn lines_said(s: &HealSettings, c: &Character, p: &VitalPlan) -> String {
    let v = p.vital;
    let Some(fight) = s.fight_line(v, c) else {
        return format!(
            "{} is not watched, as this character has no magic skill trained.",
            v.title()
        );
    };
    if p.held {
        return format!("{} is held for now.", v.title());
    }
    let (idle, emergency) = (s.idle_line(v), s.emergency_line(v));
    let n = v.name();
    let when = match (fight, idle) {
        (0, 0) if emergency == 0 => {
            return format!("{} is not restored, as its lines are 0.", v.title())
        }
        (0, 0) => format!("When {n} is under {emergency} percent"),
        (0, i) => format!("When {n} is under {i} percent between fights"),
        (f, i) if i > f => {
            format!("When {n} is under {f} percent in a fight or {i} percent between fights")
        }
        (f, _) => format!("When {n} is under {f} percent"),
    };
    let list: Vec<String> = p.usable.iter().map(Choice::label).collect();
    let mut out = if list.is_empty() {
        format!("{when}: nothing.")
    } else {
        format!("{when}: {}.", list.join(", then "))
    };
    if emergency > 0 && (emergency < fight.max(idle)) {
        out.push_str(&format!(
            " Under {emergency} percent, kits and potions come first."
        ));
    }
    let s2h_known = c.book.catalogue.vital_spells.values().any(|sp| {
        c.book.knows(sp.id)
            && matches!(
                sp.effect,
                VitalEffect::Move {
                    from: Vital::Stamina,
                    to: Vital::Health,
                    ..
                }
            )
    });
    if v == Vital::Health && s.stamina_to_health_below > 0 && s2h_known {
        out.push_str(&format!(
            " Under {} percent, Stamina to Health goes first while stamina is over {} percent.",
            s.stamina_to_health_below, s.stamina_to_health_stamina
        ));
    }
    if v == Vital::Stamina && s.restam_to > fight && fight > 0 {
        out.push_str(&format!(
            " Once under {fight} percent, it is restored up to {} percent.",
            s.restam_to
        ));
    }
    out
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
    fn log_cat(&self) -> LogCat {
        LogCat::Healing
    }

    fn id(&self) -> &str {
        "auto-heal"
    }

    fn name(&self) -> &str {
        "Auto-Heal"
    }

    fn priority(&self) -> Priority {
        Priority::Vitals
    }

    fn replans(&self) -> bool {
        true
    }

    // Never the magic stance once the caster went from the hand.
    fn still_fits(&self, view: &View<'_>) -> bool {
        self.sent != Some(Sent::Stance) || Self::character(view).is_none_or(|c| c.caster.is_some())
    }

    fn emergency(&self, view: &View<'_>) -> bool {
        let line = self.settings.emergency_line(Vital::Health);
        view.world
            .character
            .as_deref()
            .is_some_and(|c| under(c, Vital::Health, line))
    }

    fn feature(&self) -> Option<BotFeature> {
        Some(BotFeature::Vitals)
    }

    fn heal_at(&self) -> Option<u32> {
        Some(self.settings.health_below)
    }

    fn vital_lines(&self) -> Option<VitalLines> {
        let s = &self.settings;
        Some(VitalLines {
            health: s
                .health_below
                .max(s.health_emergency_below)
                .max(s.stamina_to_health_below),
            stamina: s.stamina_below,
            mana: s.mana_below,
        })
    }

    // BuffManager.ActiveHealLine: Emergency Heal At, Stamina To Health At, then Heal At in a fight
    // Auto-Combat fights or Top Off HP out of one.
    fn health_line(&self, view: &View<'_>) -> Option<(&'static str, u32)> {
        let c = view.world.character.as_deref()?;
        Self::active_heal_line(&self.lines_now(), c, self.fight_hp_line(view))
    }

    fn heal_due(&self, view: &View<'_>) -> Option<bool> {
        if self.recall.is_some() {
            return Some(false);
        }
        let c = view.world.character.as_deref()?;
        let in_fight = view.world.threat.in_range || self.health_fell_lately(view.now);
        Some(
            in_fight
                && !self.held.contains(&Vital::Health)
                && Self::active_heal_line(&self.lines_now(), c, self.fight_hp_line(view)).is_some(),
        )
    }

    fn heal_under_way(&self, now: Duration) -> bool {
        // A kit counts once the server has taken it and its motion plays, as RynthAi's does: one
        // sent and not yet answered lets the hold start.
        let kit_out = self.settling.as_ref().is_some_and(|s| s.kit && !s.landed);
        let health_job = matches!(
            &self.job,
            Some(Job::Restore {
                vital: Vital::Health,
                ..
            })
        );
        let swapping = matches!(self.sent, Some(Sent::Wield(_)))
            || self
                .vit
                .swap_since
                .is_some_and(|t| now.saturating_sub(t) < SWAP_FLIGHT);
        kit_out || (health_job && swapping)
    }

    fn heals_next(&self) -> bool {
        match (&self.job, &self.wait, &self.settling) {
            (Some(Job::Restore { vital, .. }), _, _) | (None, Some((vital, _)), _) => {
                *vital == Vital::Health
            }
            (None, None, Some(s)) => s.vital == Vital::Health,
            _ => true,
        }
    }

    fn want(&mut self, view: &View<'_>) -> Option<Want> {
        let c = self.own(view)?;
        let now = view.now;
        self.kit_trade_seen(view.world.inventory.as_ref().is_some_and(|i| i.trading));
        if self
            .last_look
            .is_none_or(|t| now.saturating_sub(t) >= Duration::from_secs(1))
            || self.newly_low(&c)
            || self.scripts.open(Kind::Heal)
        {
            self.look(&c, now);
        }
        if self.recall.is_some() {
            return Some(Want::urgent(
                "Casting Lifestone Recall. Health is below the emergency threshold and no heal landed.",
            ));
        }
        if self.jump_due {
            return Some(Want::urgent(
                "Health is under its emergency line and no heal has landed.",
            ));
        }
        if let Some(a) = self.asked.first() {
            return Some(Want::urgent(format!("{} was asked for.", a.what.name())));
        }
        if let Some(s) = &self.settling {
            let why = format!(
                "{} was used and {} is about to rise.",
                s.what,
                s.vital.name()
            );
            // Still under its line while it settles: the controller's heal hold counts on.
            return Some(if self.urgent(&c, s.vital) {
                Want::urgent(why)
            } else {
                Want::because(why)
            });
        }
        match &self.job {
            Some(Job::Restore { vital, choice, .. }) => {
                let (cur, most) = vital.of(&c);
                let why = format!("{} is {cur} of {most}: {}.", vital.title(), choice.what);
                return Some(if self.urgent(&c, *vital) {
                    Want::urgent(why)
                } else {
                    Want::because(why)
                });
            }
            Some(Job::Other(o)) => {
                return Some(Want::because(format!(
                    "{}'s {} is at {} percent: {}.",
                    o.name,
                    o.vital.name(),
                    o.percent,
                    o.choice.what
                )))
            }
            Some(Job::Dispel(d)) => {
                return Some(Want::because(format!(
                    "{} is on you: {}.",
                    d.debuff, d.what
                )))
            }
            None => {}
        }
        if let Some((v, why)) = &self.wait {
            return Some(if self.urgent(&c, *v) {
                Want::urgent(why.clone())
            } else {
                Want::because(why.clone())
            });
        }
        self.rearm_next(&c, now).map(|_| {
            Want::because(
                "The fight's weapons go back in hand after healing (Weapons Back After Heals).",
            )
        })
    }

    fn next(&mut self, view: &View<'_>, _budget: &mut Budget<'_>) -> Step<C> {
        let Some(c) = self.own(view) else {
            return Step::Working;
        };
        let now = view.now;
        if let Some(step) = self.failsafe_step(&c, now) {
            return step;
        }
        if let Some(step) = self.asked_step(&c, now) {
            return step;
        }
        // The game's own line for a kit settles it: healed, or failed by chance or a move.
        if let Some(s) = self.settling.as_mut().filter(|s| s.kit && !s.landed) {
            match self.kit_result.take() {
                Some(KitResult::Healed { .. }) => {
                    s.landed = true;
                    s.until = now + CATCH_UP;
                }
                Some(KitResult::Failed | KitResult::Disrupted) => {
                    self.settling = None;
                    self.last_look = None;
                }
                Some(KitResult::Full(_)) => s.until = now,
                None => {}
            }
        }
        if let Some(s) = self.settling.clone() {
            let (cur, _) = s.vital.of(&c);
            let lowest = s.lowest.min(cur);
            // Risen since it was used, or since a blow taken while waiting: it worked.
            if cur > s.before || cur > lowest || (s.landed && now >= s.until) {
                self.settling = None;
                self.tries.remove(&s.what);
                self.last_look = None;
            } else if s.cast
                && magic_ready(&c)
                && vitals::pct(c.health) <= self.settings.health_emergency_below
                && now + SETTLE >= s.until + EMERGENCY_RECAST
            {
                // In an emergency, ready to cast: the next heal spell goes, not a potion, and the
                // one that has not shown yet counts no miss.
                self.settling = None;
                self.last_look = None;
            } else if now < s.until {
                let cast = s.cast;
                self.settling = Some(Settling { lowest, ..s });
                if cast {
                    if let Some(step) = self.emergency_item(&c, now) {
                        return step;
                    }
                }
                return Step::Working;
            } else if lowest < s.before {
                // Hurt while waiting, and no rise seen: a heal smaller than the blows is not a
                // miss.
                self.settling = None;
                self.last_look = None;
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
                            "{} did not restore {} {tries} consecutive times. Retrying in 2 minutes.",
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
            // Waiting on the vitals holds the turn.
            if self.wait.is_some() {
                return Step::Working;
            }
            if let Some((id, cmd)) = self.rearm_next(&c, now) {
                if !c.items_ready || c.busy || now < self.put_back_after {
                    return Step::Working;
                }
                self.sent = Some(Sent::Rearm(id));
                let what = if self.fight_hands.main == Some(id) {
                    "putting the fight's weapon back in hand after healing"
                } else {
                    "putting the fight's off hand back after healing"
                };
                return Step::Act(command(ActionKind::Use, AutoDomain::Heal, cmd, what).yielding());
            }
            return Step::Done(String::new());
        };
        match job {
            Job::Dispel(d) => self.dispel_step(&c, d),
            Job::Other(mut o) => {
                let Act::Cast(spell) = o.choice.act else {
                    return Step::Working;
                };
                if c.busy {
                    return Step::Working;
                }
                if let (None, Some(caster)) = (c.caster, o.choice.swap) {
                    if !c.items_ready {
                        return Step::Working;
                    }
                    self.put_away(&c, caster);
                    self.sent = Some(Sent::Wield(caster));
                    return Step::Act(
                        command(
                            ActionKind::Use,
                            AutoDomain::Heal,
                            Command::Wield(caster),
                            "holding a caster to heal another",
                        )
                        .yielding(),
                    );
                }
                // Never the magic stance with nothing in hand: the job is chosen again.
                if c.caster.is_none() {
                    self.job = None;
                    self.last_look = None;
                    return Step::Working;
                }
                if c.stance != Stance::Magic {
                    self.sent = Some(Sent::Stance);
                    return Step::Act(command(
                        ActionKind::Mode,
                        AutoDomain::Heal,
                        Command::Fight(true),
                        "switching to magic mode to heal another",
                    ));
                }
                let what = format!(
                    "casting {} on {} for {}",
                    o.choice.what,
                    o.name,
                    o.vital.name()
                );
                let target = o.target;
                o.seen = self
                    .party
                    .as_ref()
                    .and_then(|p| p.mates.iter().find(|m| m.id == Some(target))?.vitals);
                self.sent = Some(Sent::Other(o));
                Step::Act(command(
                    ActionKind::Cast,
                    AutoDomain::Heal,
                    Command::Cast {
                        spell,
                        target: Some(target),
                    },
                    &what,
                ))
            }
            Job::Restore {
                vital,
                choice,
                restam,
            } => self.restore_step(&c, now, vital, choice, restam),
        }
    }

    fn answered(&mut self, answer: &Answer, view: &View<'_>) -> After {
        let now = view.now;
        self.last_look = None;
        let Some(sent) = self.sent.take() else {
            return After::More;
        };
        if let Sent::Restore { choice, .. } = &sent {
            if self
                .script_heal
                .is_some_and(|(sp, _)| choice.act == Act::Cast(sp))
            {
                self.scripts.settled(Kind::Heal, answer);
            }
        }
        // It goes again once the player or the activity it gave way to is done.
        if answer.gave_way() {
            return After::More;
        }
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
            Sent::Dispel(d) => {
                self.dispel_rest = now + DISPEL_SETTLE;
                if matches!(d.act, Act::Item(_)) {
                    self.dispel_item_from = now + DISPEL_GAP;
                } else if matches!(answer, Answer::Refused(_)) {
                    self.dispel_cast_from = now + DISPEL_BACKOFF;
                } else {
                    self.dispel_cast_from = now + DISPEL_GAP;
                    for id in &d.on {
                        *self.dispel_tries.entry(*id).or_default() += 1;
                    }
                }
                let Some(why) = failure else {
                    self.tries.remove(&d.what);
                    if matches!(d.act, Act::Item(_)) {
                        self.dispel_check =
                            Some((now + DISPEL_VERIFY, d.what.clone(), d.on.clone()));
                    }
                    self.notes.push(format!(
                        "Auto-Heal {} for {}.",
                        match d.act {
                            Act::Cast(_) => format!("cast {}", d.what),
                            _ => format!("used {}", d.what),
                        },
                        and_more(&d.debuff, d.on.len())
                    ));
                    return After::More;
                };
                if answer.is_soft() {
                    return After::More;
                }
                let code = code_of(&why);
                if matches!(d.act, Act::Cast(_)) && code == Some(0x0401) {
                    self.note_once(format!(
                        "Auto-Heal is waiting for enough mana to cast {}.",
                        d.what
                    ));
                    return After::More;
                }
                self.missed(
                    &d.what,
                    now,
                    &format!(
                        "{} failed {{tries}} consecutive times ({}). Retrying in 2 minutes.",
                        d.what,
                        why.trim_end_matches('.')
                    ),
                );
                After::More
            }
            Sent::Rearm(id) => {
                match failure {
                    None => self.put_back_failed = 0,
                    Some(why) => {
                        self.put_back_failed += 1;
                        self.put_back_after = now + PUT_BACK_WAIT;
                        if self.put_back_failed >= PUT_BACK_TRIES {
                            self.fight_hands.forget(id);
                            self.put_back_failed = 0;
                            let name = Self::character(view)
                                .and_then(|c| c.item(id))
                                .map_or("The fight's weapon", |i| i.name.as_str());
                            self.notes
                                .push(format!("{name} could not be put back in hand: {why}"));
                        }
                    }
                }
                After::More
            }
            Sent::Other(o) => {
                let rest = (o.name.to_lowercase(), o.vital);
                let Some(why) = failure else {
                    // Its vitals are given a moment to show the cast before another.
                    self.tries.remove(&o.choice.what);
                    if self.settings.others_to(o.vital) > 0 {
                        self.others_top_off.insert(rest.clone(), (o.percent, now));
                    }
                    self.others_rest.insert(rest, (now + OTHERS_SETTLE, o.seen));
                    return After::More;
                };
                if answer.is_soft() {
                    return After::More;
                }
                let code = code_of(&why);
                if code == Some(0x0401) {
                    self.set_aside_for(
                        &o.choice.what,
                        now,
                        vitals::LOW_MANA_REST.as_secs(),
                        format!(
                            "Auto-Heal is waiting for enough mana to cast {}.",
                            o.choice.what
                        ),
                    );
                } else if let Some(h) = code.and_then(hopeless) {
                    self.set_aside_for(
                        &o.choice.what,
                        now,
                        600,
                        format!("{} is skipped: the server said {h}", o.choice.what),
                    );
                } else {
                    // Out of reach, out of sight, or anything else: that one is left a while, and
                    // the spell after a few in a row.
                    self.others_rest
                        .insert(rest, (now + Duration::from_secs(10), None));
                    self.missed(
                        &o.choice.what,
                        now,
                        &format!(
                            "{} failed {{tries}} consecutive times. Retrying in 2 minutes.",
                            o.choice.what
                        ),
                    );
                }
                After::More
            }
            Sent::Wield(caster) => {
                let Some(why) = failure else {
                    self.wield_fails.held(caster);
                    return After::More;
                };
                if why == "busy" || code_of(&why) == Some(crate::activity::TOO_BUSY) {
                    return After::More;
                }
                // The client's own refusal says nothing of the caster.
                let rest = Duration::from_secs(600);
                let too_low = code_of(&why) == Some(crate::character::SKILL_TOO_LOW);
                self.vit.swap_since = None;
                self.vit.swap_blocked_until = Some(now + vitals::SWAP_BLOCKED_RETRY);
                if !why.contains("refused by the client")
                    && self.wield_fails.failed(caster, now, too_low, rest)
                {
                    let line = format!(
                        "Auto-Heal could not hold a caster from the pack: {}. That caster is left for 10 minutes.",
                        why.trim_end_matches('.')
                    );
                    self.note_once(line.clone());
                    self.bad_casters.insert(caster, (now + rest, line));
                }
                After::More
            }
            Sent::Jump => After::More,
            Sent::Recall => {
                self.failsafe = None;
                match failure {
                    None => self
                        .notes
                        .push("Auto-Heal cast Lifestone Recall to get away.".to_owned()),
                    Some(why) => {
                        self.notes
                            .push(format!("Lifestone Recall could not be cast: {why}"));
                        if let Some(r) = self.recall.as_mut() {
                            r.wait = why;
                        }
                    }
                }
                After::More
            }
            Sent::KitPeace => {
                if let Some(why) = failure {
                    self.notes.push(format!(
                        "Auto-Heal could not go to peace for the kit, so for a minute kits go in \
                         the stance it is in: {why}"
                    ));
                    self.no_kit_peace = Some(now + Duration::from_secs(60));
                }
                After::More
            }
            Sent::Stance => {
                if let Some(why) = failure {
                    // Asked again 1, 2, 4 ... 30 seconds after, a wait for no answer counted in.
                    let line = format!(
                        "Auto-Heal could not prepare to cast ({}).",
                        why.trim_end_matches('.')
                    );
                    self.details.push(line.clone());
                    let waited = if *answer == Answer::TimedOut { 2 } else { 0 };
                    let wait = (1_u64 << self.stance_fails.min(5)).min(30);
                    self.stance_fails += 1;
                    if wait > waited {
                        let until = now + Duration::from_secs(wait - waited);
                        self.hold_casting = Some((until, line));
                    }
                }
                After::More
            }
            Sent::Restore {
                vital,
                choice,
                before,
            } => {
                self.restore_answered(answer, view, vital, &choice, before, failure);
                After::More
            }
        }
    }

    fn observe(&mut self, view: &View<'_>) {
        // A kit's line only while one of its kits is out: the player's own kits are theirs.
        let kit_out = matches!(
            &self.sent,
            Some(Sent::Restore {
                choice: Choice {
                    act: Act::Kit(_),
                    ..
                },
                ..
            })
        ) || self.settling.as_ref().is_some_and(|s| s.kit && !s.landed);
        if kit_out {
            if let Some(r) = view.world.kit_results.last() {
                self.kit_result = Some(*r);
            }
        }
        self.hear_results(view);
        self.in_range = view.world.threat.in_range;
        self.combat_on = view.world.threat.combat_on;
        self.struck = view.world.threat.struck();
        if self.loot_first != view.world.loot_first {
            self.loot_first = view.world.loot_first;
            self.last_look = None;
        }
        if self.buff_run != view.world.buff_run {
            self.buff_run = view.world.buff_run;
            self.last_look = None;
        }
        if Self::character(view).is_some_and(|c| magic_ready(c)) {
            self.stance_fails = 0;
        }
        self.heal_hold = view.world.heal_hold;
        self.portal_space = view.world.portal_space;
        if let Some(r) = self.recall.take() {
            if self.portal_space {
                let ms = view.now.saturating_sub(r.started).as_millis();
                self.stop_run = Some(format!(
                    "Emergency Lifestone Recall succeeded after {ms} ms and {} cast(s). Automation paused.",
                    r.sends
                ));
            } else {
                self.recall = Some(r);
            }
        }
        if Self::character(view).is_some_and(|c| c.health.1 > 0 && c.health.0 == 0) {
            self.jump_due = false;
            if self.recall.take().is_some() {
                self.notes.push(
                    "The character died, so the failsafe's pending recall is dropped.".to_owned(),
                );
            }
        }
        self.party.clone_from(&view.world.party);
        self.position = view.world.position;
        if let Some(c) = self.own(view) {
            // What is held in a melee or missile stance is the fight's weapons, casters aside.
            if matches!(c.stance, Stance::Melee | Stance::Missile)
                && c.caster.is_none()
                && c.weapon.is_some()
            {
                self.fight_hands = Hands {
                    main: c.weapon,
                    off: c.off_hand,
                };
            }
            self.record_health(&c, view.now);
            self.failsafe_tick(&c, view.now);
        }
    }

    fn next_is_kit_or_potion(&self) -> bool {
        matches!(
            &self.job,
            Some(Job::Restore { choice, .. }) if matches!(choice.method, Method::Kits | Method::Potions)
        )
    }

    fn reset(&mut self) {
        self.sent = None;
        self.settling = None;
        self.kit_result = None;
        self.spell_result = None;
        self.failsafe = None;
        self.jump_due = false;
        self.recall = None;
        self.job = None;
        self.wait = None;
        self.vit.restam_run = false;
        self.vit.restam_casts = 0;
        self.vit.swap_since = None;
        self.buff_run = None;
        self.last_look = None;
    }

    fn take_passed(&mut self) -> Vec<components::PassedOver> {
        self.short_spells.take()
    }

    fn take_notes(&mut self) -> Vec<String> {
        std::mem::take(&mut self.notes)
    }

    fn take_details(&mut self) -> Vec<String> {
        std::mem::take(&mut self.details)
    }

    fn stops_run(&mut self) -> Option<String> {
        self.stop_run.take()
    }

    fn asked_pending(&self) -> bool {
        !self.asked.is_empty()
    }

    fn off_duty(&mut self, view: &View<'_>) -> Option<Action<C>> {
        let c = self.own(view)?;
        match self.asked_step(&c, view.now) {
            Some(Step::Act(a)) => Some(a),
            _ => None,
        }
    }

    fn off_duty_answered(&mut self, answer: &Answer, view: &View<'_>) {
        <Self as Activity<C>>::answered(self, answer, view);
    }

    fn off_duty_wanted(&self) -> bool {
        !self.asked.is_empty()
    }

    fn report(&self) -> Report {
        self.report.clone()
    }

    fn set_option(&mut self, key: &str, value: &str) -> Result<(), String> {
        match key {
            // RynthAi's /ra recharge: one pass with the Top Off lines.
            "recharge_now" => {
                self.ask(AskedFor::Recharge);
                return Ok(());
            }
            // RynthAi's one-touch heal, stamina or mana.
            "one_touch" => {
                let v = Vital::ALL
                    .into_iter()
                    .find(|v| value == v.name())
                    .ok_or_else(|| "one_touch is health, stamina or mana.".to_owned())?;
                self.ask(AskedFor::OneTouch(v));
                return Ok(());
            }
            "hold_recharge" | "resume_recharge" => {
                let vitals: Vec<Vital> = Vital::ALL
                    .into_iter()
                    .filter(|v| value == "all" || value == v.name())
                    .collect();
                if vitals.is_empty() {
                    return Err(format!("{key} is health, stamina, mana or all."));
                }
                for v in vitals {
                    if key == "hold_recharge" {
                        self.unrecharged.insert(v);
                    } else {
                        self.unrecharged.remove(&v);
                    }
                }
            }
            _ => self.settings.set(key, value)?,
        }
        self.vit.restam_run = false;
        self.job = None;
        self.last_look = None;
        Ok(())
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
/// What a dispel is doing, as the row says it.
fn dispel_doing(d: &Dispel) -> String {
    let on = and_more(&d.debuff, d.on.len());
    match d.act {
        Act::Cast(_) => format!("Casting {} to take {on} off.", d.what),
        _ => format!("Using {} to take {on} off.", d.what),
    }
}

fn command<C: From<Command>>(
    kind: ActionKind,
    domain: AutoDomain,
    c: Command,
    what: &str,
) -> Action<C> {
    Action::command(kind, Some(domain), C::from(c), what)
}
