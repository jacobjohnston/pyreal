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
use crate::activity::{
    Activity, After, Answer, BuffRun, Priority, Report, Step, Toggle, View, Want,
};
use crate::character::{Character, Hands, School, Stance, PUT_BACK_TRIES, PUT_BACK_WAIT};
use crate::clock::Budget;
use crate::command::Command;
use crate::components;
use crate::follow::Party;
use crate::levels::SpellLevels;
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

/// The spell Cast Dispel Self casts, as VTank names it.
pub const DISPEL_SPELL: &str = "Eradicate Life Magic Self";

/// Use Dispel Items' items in VTank's order, each with the hardest Vulnerability it is used on.
pub const DISPEL_ITEMS: [(&str, u32); 6] = [
    ("Rune of Dispel", 400),
    ("Society Gem of Dispelling", 400),
    ("Black Market Gem of Dispelling", 400),
    ("Chocolate Gromnie", 350),
    ("Condensed Dispel Potion", 350),
    ("Gem of Stillness", 350),
];

/// The Vulnerabilities the dispels are for, by family name: one for each kind of damage.
const VULNERABILITIES: [&str; 7] = [
    "Blade Vulnerability Other",
    "Piercing Vulnerability Other",
    "Bludgeoning Vulnerability Other",
    "Fire Vulnerability Other",
    "Cold Vulnerability Other",
    "Acid Vulnerability Other",
    "Lightning Vulnerability Other",
];

/// A self dispel of the spell table: [`DISPEL_SPELL`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DispelSpell {
    pub id: u32,
    pub name: String,
    /// The skill it asks for (the spell table's power); a Vulnerability no harder comes off.
    pub difficulty: u32,
    pub mana: u32,
}

/// The Vulnerabilities on `c` that run out (a worn item's own spell never comes off), with the
/// family's name.
fn vulnerabilities(c: &Character) -> Vec<(String, u32)> {
    let cat = &c.book.catalogue;
    let mut out = Vec::new();
    for name in VULNERABILITIES {
        let cats: Vec<u32> = cat.family_named(name).iter().map(|k| k.category).collect();
        for e in c
            .effects
            .iter()
            .filter(|e| e.left.is_some() && cats.contains(&e.category))
        {
            out.push((name.trim_end_matches(" Other").to_owned(), e.difficulty));
        }
    }
    out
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
    /// Recovery Retry: after the server refuses a recovery spell (a heal, Revitalize, Stamina to
    /// Health or Stamina to Mana) for mana, it is tried again after this many milliseconds, while
    /// Mana Conversion's roll may let it through. Within [`RECOVERY_RETRY_MS`].
    pub recovery_retry_ms: u32,
    /// Weapons Back After Heals, as RynthAi's: with nothing to fight, a heal, restam or remana
    /// spell of its own puts the last fight's weapons (main hand, then off hand) back in hand.
    /// Off, they wait for the next fight. A caster taken from the pack goes back either way.
    pub weapons_back: bool,
    /// Cast Dispel Self, as VTank's: while a Vulnerability no harder than Eradicate Life Magic
    /// Self is on the character, cast that on itself.
    pub cast_dispel_self: bool,
    /// Use Dispel Items, as VTank's: while a Vulnerability is on the character, use a rune, gem
    /// or potion of [`DISPEL_ITEMS`] that takes it off.
    pub use_dispel_items: bool,
}

impl Default for HealSettings {
    fn default() -> Self {
        Self {
            health_below: 60,
            stamina_below: 30,
            mana_below: None,
            health_idle_below: 95,
            stamina_idle_below: 0,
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
            min_chance: 50,
            stamina_kit_min_chance: 70,
            skill_margin: 20,
            levels: SpellLevels::default(),
            items: Vec::new(),
            health_others_below: 0,
            stamina_others_below: 0,
            mana_others_below: 0,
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
/// Spells on another character wait until it is this close, in metres, as Follow and Assist's.
pub const OTHERS_REACH: f32 = 20.0;
/// After a cast on another character, its vitals are given this long to show it before another.
const OTHERS_SETTLE: Duration = Duration::from_secs(3);
/// The most stamina refills in one run up to the Re-stam To line.
pub const RESTAM_RUN: u32 = 4;
/// Stamina to Mana never takes stamina under this percent of its most, whatever the lines.
pub const STAMINA_FLOOR: u32 = 15;
/// How long after Auto-Heal casts a stamina spell a mana top-off takes stamina only while half of
/// it stays over the floor.
const REFILL_MEMORY: Duration = Duration::from_secs(60);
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
/// After a recall, the next waits this long.
const RECALL_AGAIN: Duration = Duration::from_secs(30);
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

    /// Whether any of the others' lines is set: Auto-Heal then needs to know who is about.
    #[must_use]
    pub const fn heals_others(&self) -> bool {
        self.health_others_below > 0 || self.stamina_others_below > 0 || self.mana_others_below > 0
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
    /// The spells it knows move points from a vital that would end under its line.
    SourceLow {
        spell: String,
        from: Vital,
    },
    /// A stamina top-off by spell would leave mana under its line, to come back from the stamina.
    KeepsMana {
        spell: String,
    },
    NoPotion(Vital),
    NoFood(Vital),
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
            Self::SourceLow { spell, from } => {
                format!("{spell} would take {} under its line.", from.name())
            }
            Self::KeepsMana { spell } => {
                format!("{spell} waits until it leaves mana over its line.")
            }
            Self::NoPotion(v) => format!("No potion that restores {} is in the pack.", v.name()),
            Self::NoFood(v) => format!("No food that restores {} is in the pack.", v.name()),
            Self::MagicStance => "Kits wait while the character is in the magic stance.".to_owned(),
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
        let waits = |(_, u): &(Method, Unusable)| {
            matches!(u, Unusable::KeepsMana { .. } | Unusable::MagicStance)
        };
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

/// How a spell that moves points may take from its source.
#[derive(Clone, Copy)]
enum Source<'a> {
    /// After the drain the source keeps half: it must still be over its line now.
    KeepsLine(&'a BTreeMap<Vital, Option<u32>>, Option<Limits>),
    /// The source is over this percent before the cast.
    Over(u32),
}

/// What the spells moving points between stamina and mana must leave behind.
#[derive(Debug, Clone, Copy)]
struct Limits {
    /// Stamina to Mana goes while stamina is over this percent.
    floor: u32,
    /// And only while it is still over it with half gone.
    halved: bool,
}

impl Limits {
    /// The floor of `s`: its stamina fight or emergency line, and never under [`STAMINA_FLOOR`].
    /// A top-off line is only a wish and sets no floor.
    fn of(s: &HealSettings) -> Self {
        Self {
            floor: STAMINA_FLOOR
                .max(s.stamina_below)
                .max(s.stamina_emergency_below),
            halved: false,
        }
    }
}

/// `choice` for a stamina top-off, unless it would leave mana under `kept` percent: Stamina to
/// Mana would take the stamina straight back.
fn keeping_mana(c: &Character, kept: Option<u32>, choice: Choice) -> Result<Choice, Unusable> {
    let (cur, most) = c.mana;
    let short = kept.is_some_and(|k| {
        u64::from(cur.saturating_sub(choice.mana)) * 100 < u64::from(most) * u64::from(k)
    });
    if short {
        Err(Unusable::KeepsMana { spell: choice.what })
    } else {
        Ok(choice)
    }
}

/// The best spell for `v`, or why there is none; `hold` is the caster from the pack to hold
/// when none is in hand.
fn spell_for(
    c: &Character,
    s: &HealSettings,
    v: Vital,
    lines: &BTreeMap<Vital, Option<u32>>,
    limits: Limits,
    hold: Option<u32>,
) -> Result<Choice, Unusable> {
    spell_among(
        c,
        s,
        v,
        Source::KeepsLine(lines, Some(limits)),
        &c.book.catalogue.vital_spells,
        &|_| true,
        hold,
    )
}

/// Stamina to Health while stamina is over the settings' share, or why it can't be cast.
fn stamina_to_health(
    c: &Character,
    s: &HealSettings,
    hold: Option<u32>,
) -> Result<Choice, Unusable> {
    spell_among(
        c,
        s,
        Vital::Health,
        Source::Over(s.stamina_to_health_stamina),
        &c.book.catalogue.vital_spells,
        &|sp| {
            matches!(
                sp.effect,
                VitalEffect::Move {
                    from: Vital::Stamina,
                    ..
                }
            )
        },
        hold,
    )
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
    spell_among(
        c,
        s,
        v,
        Source::KeepsLine(&BTreeMap::new(), None),
        &c.book.catalogue.other_vital_spells,
        &|_| true,
        hold,
    )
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

/// A heal spell to try with less mana than it costs, as RynthAi's Recovery Retry does: with Mana
/// Conversion trained the server rolls the cost, and a good roll lets it through. The cheapest
/// heal the skill casts reliably (else the cheapest), with its components; none with no mana or
/// Mana Conversion untrained.
fn heal_on_a_roll(c: &Character, s: &HealSettings, hold: Option<u32>) -> Option<Choice> {
    let life = c.skill(School::Life.skill());
    if !life.trained || !c.skill(MANA_CONVERSION).trained || c.mana.0 == 0 {
        return None;
    }
    let swap = match (c.caster, hold) {
        (Some(_), _) => None,
        (None, Some(id)) => Some(id),
        (None, None) => return None,
    };
    let reliable = |sp: &VitalSpell| s.levels.allows(life.current, sp.level);
    let sp = c
        .book
        .catalogue
        .vital_spells
        .values()
        .filter(|sp| {
            matches!(
                sp.effect,
                VitalEffect::Restore {
                    vital: Vital::Health,
                    ..
                }
            ) && c.book.knows(sp.id)
                && sp.mana > c.mana.0
                && component_lacking(c, sp.id).is_none()
        })
        .min_by_key(|sp| (!reliable(sp), sp.mana, sp.id))?;
    Some(Choice {
        method: Method::Spells,
        what: sp.name.clone(),
        chance: spell_chance(life.current, sp.difficulty),
        act: Act::Cast(sp.id),
        casts_left: casts_left(c, sp),
        swap,
        mana: sp.mana,
    })
}

/// The best of `spells` for `v` that `keep` keeps, or why there is none.
fn spell_among(
    c: &Character,
    s: &HealSettings,
    v: Vital,
    source: Source<'_>,
    spells: &BTreeMap<u32, VitalSpell>,
    keep: &dyn Fn(&VitalSpell) -> bool,
    hold: Option<u32>,
) -> Result<Choice, Unusable> {
    let life = c.skill(School::Life.skill());
    if !life.trained {
        return Err(Unusable::NoLifeMagic);
    }
    let cat = &c.book.catalogue;
    let mut known: Vec<&VitalSpell> = spells
        .values()
        .filter(|sp| sp.effect.restores() == v && c.book.knows(sp.id) && keep(sp))
        .collect();
    if known.is_empty() {
        return Err(Unusable::NoSpell(v));
    }
    let swap = match (c.caster, hold) {
        (Some(_), _) => None,
        (None, Some(id)) => Some(id),
        (None, None) => return Err(Unusable::NoCaster),
    };
    // Restoring spells before moving ones, then the hardest the skill casts reliably first, then
    // the rest by their chance.
    let reliable = |sp: &VitalSpell| s.levels.allows(life.current, sp.level);
    known.sort_by(|a, b| {
        let group =
            |sp: &VitalSpell| (matches!(sp.effect, VitalEffect::Move { .. }), !reliable(sp));
        group(a).cmp(&group(b)).then_with(|| {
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
        if let VitalEffect::Move { from, .. } = sp.effect {
            let (cur, most) = from.of(c);
            let low = match source {
                Source::KeepsLine(_, Some(limits))
                    if from == Vital::Stamina && v == Vital::Mana =>
                {
                    let floor = u64::from(most) * u64::from(limits.floor);
                    if limits.halved {
                        u64::from(cur) * 50 < floor
                    } else {
                        u64::from(cur) * 100 <= floor
                    }
                }
                Source::KeepsLine(lines, _) => {
                    let line = lines.get(&from).copied().flatten().unwrap_or(0);
                    u64::from(cur) * 50 < u64::from(most) * u64::from(line)
                }
                Source::Over(share) => u64::from(cur) * 100 <= u64::from(most) * u64::from(share),
            };
            if most == 0 || low {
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
            swap,
            mana: sp.mana,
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
    let hold = s
        .swap_to_caster
        .then(|| c.pack_casters.first().copied())
        .flatten();
    plans_holding(c, s, held, hold, Limits::of(s))
}

/// Whether a spell can go at once: a caster in hand in the magic stance.
fn magic_ready(c: &Character) -> bool {
    c.caster.is_some() && c.stance == Stance::Magic
}

/// Orders `usable` so a potion or food goes only when no spell will do. A spell that needs a
/// caster held goes after the kits (no swap while a kit will do), and one that would leave mana
/// under the reserve for Stamina to Mana after the potions and food. The player's own order, and
/// an emergency's `items_first`, are kept as given.
fn spells_before_potions(
    c: &Character,
    s: &HealSettings,
    v: Vital,
    items_first: bool,
    usable: &mut Vec<Choice>,
) {
    let is_spell = |u: &Choice| u.method == Method::Spells;
    let reserve = |u: &Choice| is_spell(u) && v != Vital::Mana && c.spends_reserve(u.mana);
    if s.order.is_none() && !items_first {
        // Spells before potions and food, as a character without Healing has them.
        let first_item = usable
            .iter()
            .position(|u| matches!(u.method, Method::Potions | Method::Food));
        if let Some(at) = first_item {
            let later: Vec<Choice> = usable
                .iter()
                .skip(at)
                .filter(|u| is_spell(u) && !reserve(u))
                .cloned()
                .collect();
            if !later.is_empty() {
                usable.retain(|u| !later.contains(u));
                for (i, sp) in later.into_iter().enumerate() {
                    usable.insert(at + i, sp);
                }
            }
        }
    }
    // A swap waits for the kits.
    if let Some(last_kit) = usable.iter().rposition(|u| u.method == Method::Kits) {
        let swaps: Vec<Choice> = usable[..last_kit]
            .iter()
            .filter(|u| u.swap.is_some())
            .cloned()
            .collect();
        if !swaps.is_empty() {
            usable.retain(|u| !swaps.contains(u));
            let at = usable
                .iter()
                .rposition(|u| u.method == Method::Kits)
                .map_or(0, |i| i + 1);
            for (i, sp) in swaps.into_iter().enumerate() {
                usable.insert(at + i, sp);
            }
        }
    }
    // A spell that would break the reserve goes after the potions and food.
    usable.sort_by_key(|u| reserve(u));
}

/// Whether `v` is under `line` percent for `c`; never for a line of 0.
fn under(c: &Character, v: Vital, line: u32) -> bool {
    let (cur, most) = v.of(c);
    most > 0 && u64::from(cur) * 100 < u64::from(most) * u64::from(line)
}

/// [`plans`] with `hold` the caster from the pack a heal spell may hold.
fn plans_holding(
    c: &Character,
    s: &HealSettings,
    held: &BTreeSet<Vital>,
    hold: Option<u32>,
    limits: Limits,
) -> Vec<VitalPlan> {
    let items = preferred(known(c), &s.items);
    let lines: BTreeMap<Vital, Option<u32>> =
        Vital::ALL.iter().map(|v| (*v, s.line(*v, c))).collect();
    Vital::ALL
        .iter()
        .map(|&v| {
            let watched = lines[&v].is_some();
            let emergency = watched && under(c, v, s.emergency_line(v));
            let fight_low = s.fight_line(v, c).is_some_and(|l| under(c, v, l));
            // Only a mana top-off keeps the half of stamina; only a stamina top-off keeps mana,
            // where Stamina to Mana would go round with it.
            let needed =
                fight_low || emergency || (v == Vital::Mana && under(c, v, reserve_line(c)));
            let limits = Limits {
                halved: limits.halved && v == Vital::Mana && !needed,
                ..limits
            };
            let top_off = !fight_low && !emergency && lines[&v].is_some_and(|l| under(c, v, l));
            let mana_kept = (v == Vital::Stamina && top_off && c.stamina_to_mana().is_some())
                .then(|| lines[&Vital::Mana])
                .flatten();
            // No caster is held for stamina's top-off, nor for mana in a fight.
            let hold = match v {
                Vital::Health => hold,
                Vital::Stamina => hold.filter(|_| fight_low || emergency),
                Vital::Mana => hold.filter(|_| !c.fighting),
            };
            let s2h = (v == Vital::Health && s.stamina_to_health_below > 0)
                .then(|| stamina_to_health(c, s, hold).ok())
                .flatten();
            let mut line = lines[&v];
            if s2h.is_some() {
                line = line.map(|l| l.max(s.stamina_to_health_below));
            }
            let s2h = s2h.filter(|_| under(c, v, s.stamina_to_health_below));
            let lack = missing(c, v, line);
            let mut order = s.order(c);
            // In an emergency kits and potions go first when a spell would need a stance change
            // or a caster held first; in the magic stance with a caster in hand the spell is as
            // quick.
            let items_first = emergency && !magic_ready(c);
            if items_first {
                order.sort_by_key(|m| !matches!(m, Method::Kits | Method::Potions));
            }
            let mut usable = Vec::new();
            let mut unusable = Vec::new();
            for &m in &order {
                if m == Method::Potions && !s.use_potions {
                    continue;
                }
                let got: Result<Choice, Unusable> = match m {
                    Method::Kits => {
                        // Peace Mode For Kits: the kit goes in peace, so its chance is peace's.
                        let peace = s.peace_for_kits;
                        if !c.skill(HEALING).trained {
                            Err(Unusable::NoHealing)
                        } else if !s.kits_in_magic && c.stance == Stance::Magic {
                            Err(Unusable::MagicStance)
                        } else {
                            items
                                .iter()
                                .filter(|r| r.kind == RestorativeKind::Kit && r.vital == Some(v))
                                .map(|k| (k, kit_chance_in(c, k, lack, peace)))
                                .max_by(|a, b| a.1.total_cmp(&b.1).then(b.0.id.cmp(&a.0.id)))
                                .map(|(k, chance)| Choice {
                                    method: m,
                                    what: k.name.clone(),
                                    chance,
                                    act: Act::Kit(k.id),
                                    casts_left: None,
                                    swap: None,
                                    mana: 0,
                                })
                                .ok_or(Unusable::NoKit(v))
                        }
                    }
                    Method::Spells => spell_for(c, s, v, &lines, limits, hold)
                        .and_then(|ch| keeping_mana(c, mana_kept, ch)),
                    Method::Potions => item_for(&items, RestorativeKind::Potion, v, lack)
                        .map(|r| Choice {
                            method: m,
                            what: r.name.clone(),
                            chance: 1.0,
                            act: Act::Item(r.id),
                            casts_left: None,
                            swap: None,
                            mana: 0,
                        })
                        .ok_or(Unusable::NoPotion(v)),
                    Method::Food => item_for(&items, RestorativeKind::Food, v, lack)
                        .map(|r| Choice {
                            method: m,
                            what: r.name.clone(),
                            chance: 1.0,
                            act: Act::Item(r.id),
                            casts_left: None,
                            swap: None,
                            mana: 0,
                        })
                        .ok_or(Unusable::NoFood(v)),
                };
                match got {
                    Ok(ch) => usable.push(ch),
                    Err(u) => unusable.push((m, u)),
                }
            }
            // Stamina to Health first under its line; in an emergency after kits and potions.
            if let Some(ch) = s2h {
                usable.retain(|u| u.what != ch.what);
                let at = if items_first {
                    usable
                        .iter()
                        .take_while(|u| matches!(u.method, Method::Kits | Method::Potions))
                        .count()
                } else {
                    0
                };
                usable.insert(at, ch);
            }
            spells_before_potions(c, s, v, items_first, &mut usable);
            // Health under its fight or emergency line with too little mana for a heal: last of
            // all, a heal on Mana Conversion's roll, which Recovery Retry tries again soon.
            let short = unusable
                .iter()
                .any(|(m, u)| *m == Method::Spells && matches!(u, Unusable::NoMana { .. }));
            if v == Vital::Health
                && (fight_low || emergency)
                && short
                && !usable.iter().any(|u| u.method == Method::Spells)
            {
                usable.extend(heal_on_a_roll(c, s, hold));
            }
            VitalPlan {
                vital: v,
                line,
                emergency,
                held: held.contains(&v),
                value: v.of(c),
                usable,
                unusable,
            }
        })
        .collect()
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
        let rest = l
            .strip_prefix("You heal yourself for ")
            .or_else(|| l.strip_prefix("You expertly heal yourself for "))?;
        let mut words = rest.split_whitespace();
        let amount = words.next()?.parse().ok()?;
        let vital = Vital::named(words.next()?)?;
        Some(Self::Healed { vital, amount })
    }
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
    /// Restore another character's vital: Heal, Re-stam or Infuse Others.
    Other(Other),
    /// Take a Vulnerability off: Cast Dispel Self or Use Dispel Items.
    Dispel(Dispel),
}

/// A dispel: the spell cast or the item used, and the Vulnerability it is for.
#[derive(Debug, Clone, PartialEq)]
struct Dispel {
    what: String,
    act: Act,
    /// For the spell, the caster from the pack to hold first.
    swap: Option<u32>,
    vulnerability: String,
}

/// A cast on another character: who, its object, the vital, the spell and the vital's percent.
#[derive(Debug, Clone, PartialEq)]
struct Other {
    name: String,
    target: u32,
    vital: Vital,
    choice: Choice,
    percent: u32,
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
    Read(u32),
    Stance,
    /// To peace for a kit (Peace Mode For Kits).
    KitPeace,
    /// A caster from the pack taken in hand to cast.
    Wield(u32),
    /// This item on its way back to hand.
    PutBack(u32),
    Jump,
    Recall,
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
/// How far ahead falling health is projected, about one stamina or mana use.
const AHEAD: Duration = Duration::from_secs(3);
/// How long health is remembered to see it falling.
const FALLING: Duration = Duration::from_secs(5);

/// Asked by Auto-Heal: whether the fight is on with a Drain Health to cast, which tops health
/// off in a fight in place of a heal spell or a kit.
pub trait FightDrain: std::fmt::Debug {
    fn drains(&self, now: Duration) -> bool;
}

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
    /// The weapon put away to hold a caster, to put back.
    put_back: Hands,
    /// They are on their way back, so the caster may be out of hand already.
    putting_back: bool,
    /// Tries that failed at the item now going back, and the earliest the next goes.
    put_back_failed: u32,
    put_back_after: Duration,
    /// Casters the server would not let it hold, until a time, and why.
    bad_casters: BTreeMap<u32, (Duration, String)>,
    /// Stamina refills in this run to the Re-stam To line.
    restam: Option<u32>,
    /// When a spell of its own last refilled stamina.
    refilled: Option<Duration>,
    /// The stamina job is for the mana that Stamina to Mana is to give.
    for_mana: bool,
    /// Auto-Buff's round under way, as the controller told it.
    buff_run: Option<BuffRun>,
    /// No recharge for now: the vitals whose recharge is off until it is asked for again.
    /// Health keeps its emergency line. Never kept with the settings.
    unrecharged: BTreeSet<Vital>,
    /// Health lately, to see it falling.
    health_seen: Vec<(Duration, u32)>,
    /// What the game said of the kit in use.
    kit_result: Option<KitResult>,
    failsafe: Option<Failsafe>,
    jump_due: bool,
    recall_due: bool,
    recall_not_before: Duration,
    last_heal_sent: Option<Duration>,
    /// When the last emergency kit or potion went while a heal spell settled.
    last_emergency_item: Option<Duration>,
    /// The controller judges a fight on: the fight lines hold.
    in_fight: bool,
    /// Combat has the turn because no heal is landing: no stance change or wield meanwhile.
    heal_hold: bool,
    /// Until then Peace Mode For Kits goes without its peace: the server refused the change.
    no_kit_peace: Option<Duration>,
    /// In portal space: the failsafe doesn't count.
    portal_space: bool,
    notes: Vec<String>,
    said: BTreeSet<String>,
    report: Report,
    last_look: Option<Duration>,
    /// Auto-Combat's Drain Health, which tops health off in a fight.
    drain: Option<Box<dyn FightDrain>>,
    /// Recovery Retry's run of mana refusals under way.
    recovery: Option<Recovery>,
    /// Who is about and where the character stands, for Heal, Re-stam and Infuse Others.
    party: Option<Arc<Party>>,
    position: Option<Place>,
    /// When a cast on another character's vital may go again, by its name and the vital.
    others_rest: BTreeMap<(String, Vital), Duration>,
    /// No dispel until then: the last one is given a moment to show.
    dispel_rest: Duration,
    /// The weapons last held in a melee or missile stance (Weapons Back After Heals).
    fight_hands: Hands,
    /// When a heal, restam or remana spell of its own last went out.
    vital_cast_at: Option<Duration>,
    /// The cast the last fight's weapons were put back for, or given up on.
    rearmed_for: Option<Duration>,
    /// The cast being re-armed for, and when it first could be.
    rearm_started: Option<(Duration, Duration)>,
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
            put_back: Hands::default(),
            putting_back: false,
            put_back_failed: 0,
            put_back_after: Duration::ZERO,
            bad_casters: BTreeMap::new(),
            restam: None,
            refilled: None,
            for_mana: false,
            buff_run: None,
            unrecharged: BTreeSet::new(),
            health_seen: Vec::new(),
            kit_result: None,
            failsafe: None,
            jump_due: false,
            recall_due: false,
            recall_not_before: Duration::ZERO,
            last_heal_sent: None,
            last_emergency_item: None,
            in_fight: false,
            heal_hold: false,
            no_kit_peace: None,
            portal_space: false,
            notes: Vec::new(),
            said: BTreeSet::new(),
            report: Report::default(),
            last_look: None,
            drain: None,
            recovery: None,
            party: None,
            position: None,
            others_rest: BTreeMap::new(),
            dispel_rest: Duration::ZERO,
            fight_hands: Hands::default(),
            vital_cast_at: None,
            rearmed_for: None,
            rearm_started: None,
        }
    }

    /// Health's top-off waits in a fight while `drain` says Drain Health can be cast.
    #[must_use]
    pub fn with_drain(mut self, drain: Box<dyn FightDrain>) -> Self {
        self.drain = Some(drain);
        self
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
    /// The dispel due for a Vulnerability on `c`, as VTank's rules go: Cast Dispel Self first,
    /// then Use Dispel Items. `hold` is the caster from the pack a spell may hold.
    fn dispel_job(&self, c: &Character, hold: Option<u32>, now: Duration) -> Option<Dispel> {
        let s = &self.settings;
        if !(s.cast_dispel_self || s.use_dispel_items) || now < self.dispel_rest {
            return None;
        }
        let vulns = vulnerabilities(c);
        // The easiest Vulnerability on: a dispel no weaker takes it off.
        let (vulnerability, easiest) = vulns.iter().min_by_key(|(_, d)| *d).cloned()?;
        if s.cast_dispel_self
            && self.hold_casting.is_none()
            && c.skill(School::Life.skill()).trained
        {
            let spell = c
                .book
                .catalogue
                .dispels
                .values()
                .filter(|sp| c.book.knows(sp.id) && easiest <= sp.difficulty)
                .find(|sp| {
                    sp.mana <= c.mana.0
                        && component_lacking(c, sp.id).is_none()
                        && !self.set_aside.contains_key(&sp.name)
                });
            let swap = match (c.caster, hold) {
                (Some(_), _) => Some(None),
                (None, Some(id)) => Some(Some(id)),
                (None, None) => None,
            };
            if let (Some(sp), Some(swap)) = (spell, swap) {
                // While combat has the turn for the heals, nothing that changes the stance or wields.
                if !(self.heal_hold && (swap.is_some() || c.stance != Stance::Magic)) {
                    return Some(Dispel {
                        what: sp.name.clone(),
                        act: Act::Cast(sp.id),
                        swap,
                        vulnerability,
                    });
                }
            }
        }
        if s.use_dispel_items {
            for (name, hardest) in DISPEL_ITEMS {
                if !vulns.iter().any(|(_, d)| *d <= hardest) {
                    continue;
                }
                if let Some((id, n)) = c
                    .dispel_items
                    .iter()
                    .find(|(_, n)| n.eq_ignore_ascii_case(name) && !self.set_aside.contains_key(n))
                {
                    return Some(Dispel {
                        what: n.clone(),
                        act: Act::Item(*id),
                        swap: None,
                        vulnerability: vulns
                            .iter()
                            .find(|(_, d)| *d <= hardest)
                            .map_or(vulnerability, |(v, _)| v.clone()),
                    });
                }
            }
        }
        None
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
                    self.take_hands(c);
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
                    if c.stance == Stance::Peace {
                        self.from_peace = true;
                    }
                    self.sent = Some(Sent::Stance);
                    return Step::Act(command(
                        ActionKind::Mode,
                        AutoDomain::Heal,
                        Command::Fight(true),
                        "going into the magic stance to dispel",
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
        // Nothing to fight, the heal's own caster back first, and no round of buffs or other
        // job under way; another vitals spell may follow within a second.
        if self.in_fight
            || self.job.is_some()
            || !self.put_back.is_empty()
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

    fn look(&mut self, c: &Character, now: Duration) {
        self.last_look = Some(now);
        // A monster near or health falling is a fight too, as the controller judges it.
        let fought;
        let c = if self.in_fight && !c.fighting {
            fought = Character {
                fighting: true,
                ..c.clone()
            };
            &fought
        } else {
            c
        };

        self.set_aside.retain(|_, (t, _)| *t > now);
        if self.hold_casting.as_ref().is_some_and(|(t, _)| *t <= now) {
            self.hold_casting = None;
        }
        if self.hold_all.as_ref().is_some_and(|(t, _)| *t <= now) {
            self.hold_all = None;
        }
        self.bad_casters.retain(|_, (t, _)| *t > now);
        self.others_rest.retain(|_, t| *t > now);
        if self
            .recovery
            .as_ref()
            .is_some_and(|r| now.saturating_sub(r.last_refusal) > RECOVERY_STALE)
        {
            self.end_recovery(now, Err("no refusal for a while"));
        }
        self.health_seen
            .retain(|(t, _)| now.saturating_sub(*t) <= FALLING);
        self.health_seen.push((now, c.health.0));
        // A stamina run to Re-stam To ends there, or after its refills.
        if self
            .restam
            .is_some_and(|n| n >= RESTAM_RUN || !under(c, Vital::Stamina, self.settings.restam_to))
        {
            self.restam = None;
        }
        // The floor is the player's own lines: not those a run or a round of buffs moves.
        let limits = Limits {
            halved: self
                .refilled
                .is_some_and(|t| now.saturating_sub(t) < REFILL_MEMORY),
            ..Limits::of(&self.settings)
        };
        let mut s = self.settings.clone();
        if self.restam.is_some() {
            s.stamina_below = s.stamina_below.max(s.restam_to);
        }
        if let Some(run) = self.buff_run {
            keep_to_fight_lines(&mut s, c, run);
        }
        if self.unrecharged.contains(&Vital::Health) {
            // The emergency line stays, as the safety floor.
            s.health_below = 0;
            s.health_idle_below = 0;
            s.stamina_to_health_below = 0;
        }
        let hold = s
            .swap_to_caster
            .then(|| {
                c.pack_casters
                    .iter()
                    .copied()
                    .find(|id| !self.bad_casters.contains_key(id))
            })
            .flatten();
        let (mut plans, drain_tops_off) = self.work_out(c, &s, hold, limits, now);
        self.for_mana = false;
        if waits_for_stamina(c, &s, &plans) {
            if let Some(fed) = self.stamina_for_mana(c, &s, hold, limits, now) {
                plans = fed;
                self.for_mana = true;
            }
        }
        let mut notes: Vec<String> = Vec::new();
        let push = |notes: &mut Vec<String>, l: String| {
            if !notes.contains(&l) {
                notes.push(l);
            }
        };
        let (other, others_said) = self.others_job(c, hold, now);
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
                // A top-off waiting for mana, or kits waiting out the magic stance, is no news.
                if matches!(u, Unusable::KeepsMana { .. } | Unusable::MagicStance) {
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

        let low = plans.iter().find(|p| p.low() && !p.held);
        // The first vital under its line that something restores; else an item not yet read,
        // which may be what restores one. Health falling toward its line comes before stamina
        // and mana.
        let falling = self.health_falls_under(c, &plans, now);
        let due = |p: &VitalPlan| p.low() && !p.held;
        let others_due = plans.iter().any(|p| p.vital != Vital::Health && due(p));
        self.job = if self.hold_all.is_some() {
            None
        } else {
            plans
                .iter()
                .filter(|p| {
                    due(p) || (p.vital == Vital::Health && !p.held && falling && others_due)
                })
                .find_map(|p| {
                    p.choice_by(|m| self.settings.least_chance(p.vital, m))
                        .cloned()
                        .map(|choice| Job::Restore {
                            vital: p.vital,
                            choice,
                        })
                })
                .or_else(|| self.read_job(c))
        };
        // Its own vitals first; then a dispel, as VTank's rules go; then the others'.
        if self.job.is_none() && self.hold_all.is_none() {
            self.job = self.dispel_job(c, hold, now).map(Job::Dispel);
        }
        if self.job.is_none() && self.hold_all.is_none() {
            self.job = other.map(Job::Other);
        }
        let doing = match &self.job {
            Some(Job::Restore { vital, choice }) => Some(doing(*vital, choice)),
            Some(Job::Other(o)) => Some(format!(
                "Casting {} on {} for {}.",
                o.choice.what,
                o.name,
                o.vital.name()
            )),
            Some(Job::Dispel(d)) => Some(dispel_doing(d)),
            Some(Job::Read(id)) => {
                let name = c
                    .restoratives
                    .iter()
                    .find(|r| r.id == *id)
                    .map_or("an item", |r| r.name.as_str());
                Some(format!("Reading what {name} restores."))
            }
            None => match low {
                Some(p)
                    if p.unusable
                        .iter()
                        .any(|(_, u)| matches!(u, Unusable::KeepsMana { .. })) =>
                {
                    Some(format!("{}'s top-off waits for mana.", p.vital.title()))
                }
                Some(p) => Some(format!(
                    "{} is under its line and nothing can restore it now.",
                    p.vital.title()
                )),
                None if drain_tops_off => {
                    Some("Drain Health tops off health in the fight.".to_owned())
                }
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
        };
        self.plans = plans;
    }

    /// Every vital's list under `s`, less what the fight's drain covers and what is set aside;
    /// with it, whether a health top-off is left to the drain.
    fn work_out(
        &self,
        c: &Character,
        s: &HealSettings,
        hold: Option<u32>,
        limits: Limits,
        now: Duration,
    ) -> (Vec<VitalPlan>, bool) {
        let mut held = self.held.clone();
        held.extend(self.unrecharged.iter().filter(|v| **v != Vital::Health));
        let mut plans = plans_holding(c, s, &held, hold, limits);
        // In a fight with Drain Health to cast, the drain tops health off: heals wait for the
        // fight or emergency line.
        let drains = self.drain.as_ref().is_some_and(|d| d.drains(now));
        let mut drain_tops_off = false;
        if drains {
            let fight = s
                .fight_line(Vital::Health, c)
                .unwrap_or(0)
                .max(s.emergency_line(Vital::Health));
            if let Some(p) = plans.iter_mut().find(|p| p.vital == Vital::Health) {
                if p.line.is_some_and(|l| l > fight) {
                    drain_tops_off = p.low();
                    p.line = Some(fight);
                }
            }
        }
        // What was set aside for a while is not usable now.
        for p in &mut plans {
            let aside = &self.set_aside;
            let casting_held = self.hold_casting.is_some();
            // While combat has the turn for the heals, nothing that changes the stance or wields.
            let restance = |ch: &Choice| {
                ch.method == Method::Spells && (ch.swap.is_some() || c.stance != Stance::Magic)
            };
            let heal_hold = self.heal_hold;
            p.usable.retain(|ch| {
                !aside.contains_key(&ch.what)
                    && !(casting_held && ch.method == Method::Spells)
                    && !(heal_hold && restance(ch))
            });
        }
        (plans, drain_tops_off)
    }

    /// The lists with stamina refilled to over its floor, so mana can come from it; none where
    /// nothing refills it. A spell must leave the mana for the Stamina to Mana after it, and
    /// no caster is taken up for one in a fight.
    fn stamina_for_mana(
        &self,
        c: &Character,
        s: &HealSettings,
        hold: Option<u32>,
        limits: Limits,
        now: Duration,
    ) -> Option<Vec<VitalPlan>> {
        let after = c.stamina_to_mana()?.mana;
        let mut fed = s.clone();
        fed.stamina_below = fed.stamina_below.max(limits.floor + 1);
        let (mut plans, _) = self.work_out(c, &fed, hold, limits, now);
        let p = plans.iter_mut().find(|p| p.vital == Vital::Stamina)?;
        p.usable.retain(|ch| {
            ch.method != Method::Spells
                || (c.mana.0 >= ch.mana.saturating_add(after) && !(c.fighting && ch.swap.is_some()))
        });
        (p.low() && !p.held && !p.usable.is_empty()).then_some(plans)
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
        if !s.failsafe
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
                None => self.recall_due = true,
                Some(why) => self.note_once(format!("Lifestone Recall can't be cast: {why}")),
            }
        }
    }

    /// Why the failsafe can't cast Lifestone Recall now, if it can't.
    fn recall_unready(&self, c: &Character, now: Duration) -> Option<&'static str> {
        if !c.book.knows(LIFESTONE_RECALL) {
            return Some("this character doesn't know it.");
        }
        if now < self.recall_not_before {
            return Some("the last one was cast moments ago.");
        }
        if !c.skill(School::Life.skill()).trained {
            return Some("it needs the Life Magic skill.");
        }
        let caster =
            c.caster.is_some() || (self.settings.swap_to_caster && !c.pack_casters.is_empty());
        (!caster).then_some("no wand, staff or orb is held or in the pack.")
    }

    /// Under the emergency line while a heal spell waits to land, a kit or potion, at most every
    /// 2.5 seconds.
    fn emergency_item<C: From<Command>>(
        &mut self,
        c: &Character,
        now: Duration,
    ) -> Option<Step<C>> {
        let at = self.settings.health_emergency_below;
        if !under(c, Vital::Health, at)
            || self.held.contains(&Vital::Health)
            || !c.items_ready
            || self
                .last_emergency_item
                .is_some_and(|t| now.saturating_sub(t) < EMERGENCY_ITEM_EVERY)
        {
            return None;
        }
        if self.last_look != Some(now) {
            self.look(c, now);
        }
        let choice = self
            .plans
            .first()?
            .usable
            .iter()
            .find(|u| {
                // A potion only when the next spell would need the stance or a caster first.
                u.method == Method::Kits || (u.method == Method::Potions && !magic_ready(c))
            })?
            .clone();
        self.last_emergency_item = Some(now);
        let what = match choice.method {
            Method::Kits => format!("using {} on health while a heal spell lands", choice.what),
            _ => format!("drinking {} while a heal spell lands", choice.what),
        };
        let cmd = match choice.act {
            Act::Kit(item) => Command::UseOn { item, target: c.id },
            Act::Item(item) | Act::Cast(item) => Command::Use(item),
        };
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

    /// Remember what is in hand before a caster from the pack takes its place.
    fn take_hands(&mut self, c: &Character) {
        self.put_back.take(c);
        self.putting_back = false;
        self.put_back_failed = 0;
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
        if !self.recall_due {
            return None;
        }
        if c.busy || (self.heal_hold && (c.caster.is_none() || c.stance != Stance::Magic)) {
            return Some(Step::Working);
        }
        if c.caster.is_none() {
            let Some(&caster) = c
                .pack_casters
                .first()
                .filter(|_| self.settings.swap_to_caster)
            else {
                self.recall_due = false;
                return None;
            };
            if !c.items_ready {
                return Some(Step::Working);
            }
            self.take_hands(c);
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
                "going into the magic stance to recall",
            )));
        }
        self.recall_due = false;
        self.recall_not_before = now + RECALL_AGAIN;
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

    /// Counts a stamina refill toward a run to the Re-stam To line, starting one when stamina was
    /// under its fight line.
    fn count_restam(&mut self, view: &View<'_>, before: u32) {
        let s = &self.settings;
        if s.stamina_below == 0 || s.restam_to <= s.stamina_below {
            return;
        }
        let Some(c) = Self::character(view) else {
            return;
        };
        let most = c.stamina.1;
        let started =
            most > 0 && u64::from(before) * 100 < u64::from(most) * u64::from(s.stamina_below);
        match self.restam.as_mut() {
            Some(n) => *n += 1,
            None if started => self.restam = Some(1),
            None => {}
        }
    }

    /// Whether health, falling as it has these last seconds, would be under its line before a
    /// stamina or mana use is done.
    fn health_falls_under(&self, c: &Character, plans: &[VitalPlan], now: Duration) -> bool {
        let Some(line) = plans.first().and_then(|p| p.line) else {
            return false;
        };
        let Some(&(t0, h0)) = self
            .health_seen
            .iter()
            .find(|(t, _)| now.saturating_sub(*t) <= AHEAD)
        else {
            return false;
        };
        let (cur, most) = c.health;
        let secs = now.saturating_sub(t0).as_secs_f64();
        if cur >= h0 || secs <= 0.0 || most == 0 {
            return false;
        }
        let rate = f64::from(h0 - cur) / secs;
        let ahead = f64::from(cur) - rate * AHEAD.as_secs_f64();
        ahead * 100.0 < f64::from(most) * f64::from(line)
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

    /// Heal, Re-stam and Infuse Others: the fellow or other character of the player's in view and
    /// within reach whose health, then stamina, then mana is furthest under its line, with the
    /// Other spell for it; and what keeps one under its line from being restored.
    fn others_job(
        &self,
        c: &Character,
        hold: Option<u32>,
        now: Duration,
    ) -> (Option<Other>, Vec<String>) {
        let s = &self.settings;
        let mut said = Vec::new();
        if !s.heals_others() || self.hold_casting.is_some() {
            return (None, said);
        }
        let (Some(party), Some(me)) = (&self.party, self.position) else {
            return (None, said);
        };
        for v in Vital::ALL {
            let line = s.others_line(v);
            if line == 0 {
                continue;
            }
            let mut low: Vec<(u32, &crate::follow::Mate, u32)> = party
                .mates
                .iter()
                .filter(|m| m.in_view && (m.fellow || m.local))
                .filter_map(|m| {
                    let id = m.id?;
                    let place = m.place?;
                    if crate::follow::distance(&me, &place) > OTHERS_REACH {
                        return None;
                    }
                    let vitals = m.vitals?;
                    let pct = vitals.percent(v)?;
                    // One whose health is gone is dead: no heal lands on it.
                    let alive = vitals.percent(Vital::Health).is_some_and(|h| h > 0);
                    let resting = self
                        .others_rest
                        .get(&(m.name.to_lowercase(), v))
                        .is_some_and(|t| now < *t);
                    (alive && pct < line && !resting).then_some((pct, m, id))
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
                                }),
                                said,
                            );
                        }
                    }
                    Err(why) => {
                        said.push(format!(
                            "{}'s {} is under the others' line, but {}",
                            m.name,
                            v.name(),
                            lower_first(&why.sentence())
                        ));
                    }
                }
            }
        }
        (None, said)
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
                "{}: not enough mana. It is tried again every {ms} ms while Mana Conversion may \
                 lower its cost, at most {RECOVERY_REFUSALS} times.",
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
                "{what} went through after {} refused for mana, in {secs:.1} seconds.",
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
}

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

    fn feature(&self) -> Option<BotFeature> {
        Some(BotFeature::Vitals)
    }

    fn heal_at(&self) -> Option<u32> {
        Some(self.settings.health_below)
    }

    // BuffManager.ActiveHealLine: Emergency Heal At, Stamina To Health At, then Heal At in a fight
    // or Top Off HP out of one.
    fn health_line(&self, view: &View<'_>) -> Option<(&'static str, u32)> {
        let c = view.world.character.as_deref()?;
        let pct = |(cur, most): (u32, u32)| {
            (most > 0).then(|| u32::try_from(u64::from(cur) * 100 / u64::from(most)).unwrap_or(100))
        };
        let hp = pct(c.health)?;
        let s = &self.settings;
        if s.health_emergency_below > 0 && hp <= s.health_emergency_below {
            return Some(("Emergency Heal At", s.health_emergency_below));
        }
        if s.stamina_to_health_below > 0
            && hp < s.stamina_to_health_below
            && pct(c.stamina).is_some_and(|st| st > s.stamina_to_health_stamina)
        {
            return Some(("Stamina To Health At", s.stamina_to_health_below));
        }
        let (name, line) = if view.world.fight.on() {
            ("Heal At", s.health_below)
        } else {
            ("Top Off HP", s.health_idle_below)
        };
        (hp < line).then_some((name, line))
    }

    fn want(&mut self, view: &View<'_>) -> Option<Want> {
        let c = Self::character(view)?.clone();
        let now = view.now;
        if self
            .last_look
            .is_none_or(|t| now.saturating_sub(t) >= Duration::from_secs(1))
            || self.newly_low(&c)
        {
            self.look(&c, now);
        }
        if self.jump_due || self.recall_due {
            return Some(Want::urgent(
                "Health is under its emergency line and no heal has landed.",
            ));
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
            Some(Job::Restore { vital, choice }) => {
                let (cur, most) = vital.of(&c);
                let why = format!("{} is {cur} of {most}: {}.", vital.title(), choice.what);
                // Stamina refilled for the mana's sake is as pressing as the mana.
                let pressed = if self.for_mana && *vital == Vital::Stamina {
                    Vital::Mana
                } else {
                    *vital
                };
                return Some(if self.urgent(&c, pressed) {
                    Want::urgent(why)
                } else {
                    Want::because(why)
                });
            }
            Some(Job::Read(_)) => {
                return Some(Want::because("A healing item's use is due to be read."))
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
                    d.vulnerability, d.what
                )))
            }
            None => {}
        }
        if !self.put_back.is_empty() {
            return Some(Want::because("The weapon goes back in hand after healing."));
        }
        if self.rearm_next(&c, now).is_some() {
            return Some(Want::because(
                "The fight's weapons go back in hand after healing (Weapons Back After Heals).",
            ));
        }
        (self.from_peace && c.stance != Stance::Peace)
            .then(|| Want::because("Back to peace after healing."))
    }

    fn next(&mut self, view: &View<'_>, _budget: &mut Budget<'_>) -> Step<C> {
        let Some(c) = Self::character(view).cloned() else {
            return Step::Working;
        };
        let now = view.now;
        if let Some(step) = self.failsafe_step(&c, now) {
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
                && under(&c, Vital::Health, self.settings.health_emergency_below)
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
            if self.heal_hold && (!self.put_back.is_empty() || self.from_peace) {
                return Step::Working;
            }
            // Only while the caster it took is still in hand, or the rest is on its way.
            let back = self
                .put_back
                .next_back(&c)
                .filter(|_| c.caster.is_some() || self.putting_back);
            if let Some((id, cmd)) = back {
                if !c.items_ready || now < self.put_back_after {
                    return Step::Working;
                }
                self.putting_back = true;
                self.sent = Some(Sent::PutBack(id));
                let what = if self.put_back.main == Some(id) {
                    "putting the weapon back in hand after healing"
                } else {
                    "putting the off hand back after healing"
                };
                return Step::Act(command(ActionKind::Use, AutoDomain::Heal, cmd, what).yielding());
            }
            self.put_back = Hands::default();
            self.putting_back = false;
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
                // In the fight's stance again, not back to peace.
                self.from_peace = false;
                return Step::Act(command(ActionKind::Use, AutoDomain::Heal, cmd, what).yielding());
            }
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
            Job::Dispel(d) => self.dispel_step(&c, d),
            Job::Other(o) => {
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
                    self.take_hands(&c);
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
                    if c.stance == Stance::Peace {
                        self.from_peace = true;
                    }
                    self.sent = Some(Sent::Stance);
                    return Step::Act(command(
                        ActionKind::Mode,
                        AutoDomain::Heal,
                        Command::Fight(true),
                        "going into the magic stance to heal another",
                    ));
                }
                let what = format!(
                    "casting {} on {} for {}",
                    o.choice.what,
                    o.name,
                    o.vital.name()
                );
                let target = o.target;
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
                        // Refused for mana lately: Recovery Retry's gap first.
                        if c.busy || self.retry_wait(&choice.what, now).is_some() {
                            return Step::Working;
                        }
                        if let (None, Some(caster)) = (c.caster, choice.swap) {
                            if !c.items_ready {
                                return Step::Working;
                            }
                            self.take_hands(&c);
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
            Sent::Read(_) => After::More,
            Sent::Dispel(d) => {
                self.dispel_rest = now + DISPEL_SETTLE;
                let Some(why) = failure else {
                    self.tries.remove(&d.what);
                    self.notes.push(format!(
                        "Auto-Heal {} for {}.",
                        match d.act {
                            Act::Cast(_) => format!("cast {}", d.what),
                            _ => format!("used {}", d.what),
                        },
                        d.vulnerability
                    ));
                    return After::More;
                };
                if answer.is_soft() {
                    return After::More;
                }
                let code = code_of(&why);
                if matches!(d.act, Act::Cast(_)) && code == Some(0x0401) {
                    let line = "Auto-Heal waits for mana to cast.".to_owned();
                    self.note_once(line.clone());
                    self.hold_casting = Some((now + Duration::from_secs(10), line));
                    return After::More;
                }
                let n = self.tries.entry(d.what.clone()).or_insert(0);
                *n += 1;
                if *n >= TRIES {
                    let tries = *n;
                    self.tries.remove(&d.what);
                    self.set_aside_for(
                        &d.what,
                        now,
                        120,
                        format!(
                            "{} failed {tries} times in a row ({}). It is tried again in 2 minutes.",
                            d.what,
                            why.trim_end_matches('.')
                        ),
                    );
                }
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
                    self.others_rest.insert(rest, now + OTHERS_SETTLE);
                    return After::More;
                };
                if answer.is_soft() {
                    return After::More;
                }
                let code = code_of(&why);
                if code == Some(0x0401) {
                    let line = "Auto-Heal waits for mana to cast.".to_owned();
                    self.note_once(line.clone());
                    self.hold_casting = Some((now + Duration::from_secs(10), line));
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
                    self.others_rest.insert(rest, now + Duration::from_secs(10));
                    let n = self.tries.entry(o.choice.what.clone()).or_insert(0);
                    *n += 1;
                    if *n >= TRIES {
                        let tries = *n;
                        self.tries.remove(&o.choice.what);
                        self.set_aside_for(
                            &o.choice.what,
                            now,
                            120,
                            format!(
                                "{} failed {tries} times in a row. It is tried again in 2 minutes.",
                                o.choice.what
                            ),
                        );
                    }
                }
                After::More
            }
            Sent::Wield(caster) => {
                if let Some(why) = failure.filter(|_| !answer.is_soft()) {
                    let line = format!(
                        "Auto-Heal could not hold a caster from the pack: {}. That caster is left for 10 minutes.",
                        why.trim_end_matches('.')
                    );
                    self.note_once(line.clone());
                    self.bad_casters
                        .insert(caster, (now + Duration::from_secs(600), line));
                }
                After::More
            }
            Sent::Jump => After::More,
            Sent::Recall => {
                self.failsafe = None;
                self.notes.push(match failure {
                    None => "Auto-Heal cast Lifestone Recall to get away.".to_owned(),
                    Some(why) => format!("Lifestone Recall could not be cast: {why}"),
                });
                After::More
            }
            Sent::PutBack(id) => {
                match failure {
                    None => {
                        self.put_back.forget(id);
                        self.put_back_failed = 0;
                    }
                    Some(why) => {
                        self.put_back_failed += 1;
                        self.put_back_after = now + PUT_BACK_WAIT;
                        if self.put_back_failed >= PUT_BACK_TRIES {
                            self.put_back.forget(id);
                            self.put_back_failed = 0;
                            let name = Self::character(view)
                                .and_then(|c| c.item(id))
                                .map_or("The weapon", |i| i.name.as_str());
                            self.notes
                                .push(format!("{name} could not be put back in hand: {why}"));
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
                if vital == Vital::Stamina {
                    self.count_restam(view, before);
                }
                if vital == Vital::Health {
                    self.last_heal_sent = Some(now);
                }
                if vital == Vital::Stamina
                    && failure.is_none()
                    && matches!(choice.act, Act::Cast(_))
                {
                    self.refilled = Some(now);
                }
                if failure.is_none() && matches!(choice.act, Act::Cast(_)) {
                    self.vital_cast_at = Some(now);
                }
                let Some(why) = failure else {
                    if self
                        .recovery
                        .as_ref()
                        .is_some_and(|r| r.next.contains_key(&choice.what))
                    {
                        self.end_recovery(now, Ok(&choice.what));
                    }
                    let kit = matches!(choice.act, Act::Kit(_));
                    self.settling = Some(Settling {
                        vital,
                        what: choice.what.clone(),
                        before,
                        lowest: before,
                        until: now + if kit { KIT_SETTLE } else { SETTLE },
                        kit,
                        cast: matches!(choice.act, Act::Cast(_)),
                        landed: false,
                    });
                    return After::More;
                };
                // A timeout, a fizzle or a busy character says nothing of the method: again.
                if answer.is_soft() {
                    return After::More;
                }
                let code = code_of(&why);
                match choice.method {
                    Method::Spells => {
                        if code == Some(0x0401) {
                            // Recovery Retry: the same spell again after its gap, where a roll
                            // of Mana Conversion may let it through; else casting waits.
                            let retried = Self::character(view)
                                .cloned()
                                .is_some_and(|c| self.recovery_refused(&c, &choice, now));
                            if !retried {
                                let line = "Auto-Heal waits for mana to cast.".to_owned();
                                self.note_once(line.clone());
                                self.hold_casting = Some((now + Duration::from_secs(10), line));
                            }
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
                            // Any other failure: tried again, a few times.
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
                    _ if why.contains("refused by the client") => {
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
        self.in_fight = view.world.fight.on();
        if self.buff_run != view.world.buff_run {
            self.buff_run = view.world.buff_run;
            self.last_look = None;
        }
        self.heal_hold = view.world.heal_hold;
        self.portal_space = view.world.portal_space;
        self.party.clone_from(&view.world.party);
        self.position = view.world.position;
        if let Some(c) = Self::character(view).cloned() {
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
        self.failsafe = None;
        self.jump_due = false;
        self.recall_due = false;
        self.job = None;
        self.from_peace = false;
        self.put_back = Hands::default();
        self.putting_back = false;
        self.put_back_failed = 0;
        self.restam = None;
        self.refilled = None;
        self.for_mana = false;
        self.buff_run = None;
        self.last_look = None;
        self.recovery = None;
    }

    fn take_notes(&mut self) -> Vec<String> {
        std::mem::take(&mut self.notes)
    }

    fn report(&self) -> Report {
        self.report.clone()
    }

    fn set_option(&mut self, key: &str, value: &str) -> Result<(), String> {
        match key {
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
        self.restam = None;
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

/// Whether mana is needed, only Stamina to Mana's want of stamina keeps it from coming, and
/// stamina isn't held.
fn waits_for_stamina(c: &Character, s: &HealSettings, plans: &[VitalPlan]) -> bool {
    let held = |v: Vital| plans.iter().any(|p| p.vital == v && p.held);
    let Some(mana) = plans.iter().find(|p| p.vital == Vital::Mana) else {
        return false;
    };
    let need = s
        .fight_line(Vital::Mana, c)
        .unwrap_or(0)
        .max(s.emergency_line(Vital::Mana))
        .max(reserve_line(c));
    !mana.held
        && !held(Vital::Stamina)
        && mana.line.is_some()
        && mana.usable.is_empty()
        && under(c, Vital::Mana, need)
        && mana.unusable.iter().any(|(_, u)| {
            matches!(
                u,
                Unusable::SourceLow {
                    from: Vital::Stamina,
                    ..
                }
            )
        })
}

/// Through a round of buffs Auto-Heal keeps to its fight lines, so the round isn't broken off to
/// top off: the top-offs follow it. While a buff waits for mana, mana's line reaches what the
/// buff needs.
fn keep_to_fight_lines(s: &mut HealSettings, c: &Character, run: BuffRun) {
    s.health_idle_below = 0;
    s.stamina_idle_below = 0;
    s.mana_idle_below = 0;
    let (Some(needs), Some(line)) = (run.waits_for, s.fight_line(Vital::Mana, c)) else {
        return;
    };
    let most = c.mana.1;
    if line == 0 || most == 0 {
        return;
    }
    let pct = u32::try_from((u64::from(needs) * 100).div_ceil(u64::from(most))).unwrap_or(100);
    s.mana_below = Some(line.max(pct.min(100)));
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
    match d.act {
        Act::Cast(_) => format!("Casting {} to take {} off.", d.what, d.vulnerability),
        _ => format!("Using {} to take {} off.", d.what, d.vulnerability),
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
