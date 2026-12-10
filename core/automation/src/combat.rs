//! Auto-Combat: fights the monsters near the character by the player's monster rules while the
//! player is at the keyboard, and Stay alive, which steps back when health falls fast.
//!
//! Every target, kill and monster left alone is kept by object id, never by name: two monsters
//! of one name are two fights, and each death the fights' events tell ends only that one's. The
//! rule for a monster's name says its priority (-1 leaves it alone), whether to attack it or only
//! debuff it, the damage type and the weapon, and the debuffs to cast first. A rule set to pick
//! its damage type asks [`Weaknesses`]; with nothing known it takes a fixed order.

pub mod expression;
pub mod kite;
pub mod pets;
pub mod power;
pub mod rules;

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::rc::Rc;
use std::time::Duration;

use pyreal_plugin_api::combat::{CombatEvent, DamageType, Height, Side};
use pyreal_plugin_api::{AutoDomain, BotFeature};

use crate::action::{Action, ActionKind};
use crate::activity::{
    Activity, After, Answer, Priority, Report, Signal, Step, View, Want, LET_GO, NO_COMPONENTS,
};
use crate::character::{Character, School, Stance};
use crate::clock::Budget;
use crate::command::Command;
use crate::heal::Vital;
use crate::levels::SpellLevels;
use crate::weakness::choose;
use crate::world::{Observation, Place};

pub use expression::{Matching, Pattern};
pub use pets::{PetDevice, SUMMONING};
pub use power::{Power, PowerMode};
pub use rules::{and_list, Debuff, MonsterRule, MonsterRules, Style, WeaponChoice, TOP_PRIORITY};

/// What a weapon is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Arm {
    #[default]
    Melee,
    Missile,
    /// A wand, staff or orb.
    Caster,
    /// A thrown weapon or a grenade.
    Thrown,
}

impl Arm {
    /// The kind of fighter it makes: a thrown weapon is a missile weapon.
    #[must_use]
    pub fn kind(self) -> Self {
        match self {
            Self::Thrown => Self::Missile,
            a => a,
        }
    }
}

/// A weapon or caster the character carries.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Weapon {
    pub id: u32,
    pub name: String,
    pub arm: Arm,
    /// The damage type mask it strikes with, where known.
    pub damage: u32,
    /// The rending imbues it has (the game's imbue mask), where known.
    pub imbued: u32,
    /// It is in the character's hands.
    pub held: bool,
    /// Held in the off hand.
    pub off_hand: bool,
    /// It takes both hands, so no shield goes with it.
    pub two_handed: bool,
    /// For a launcher, the game's type of the ammunition it shoots; 0 when not known.
    pub ammo: u32,
    /// The first wield requirement the character does not meet, in words.
    pub unmet: Option<String>,
    /// The creature type it slays, with its bonus where known.
    pub slayer: Option<(u32, Option<f32>)>,
}

impl Weapon {
    /// Whether a shield or a second weapon can be held beside it.
    #[must_use]
    pub fn shares_hands(&self) -> bool {
        !self.two_handed && matches!(self.arm, Arm::Melee | Arm::Thrown)
    }
}

/// A stack of arrows, quarrels or darts the character carries.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Ammo {
    pub id: u32,
    pub name: String,
    /// The game's ammunition type, which a launcher's must match; 0 when not known.
    pub kind: u32,
    pub count: u32,
    /// The damage type mask it strikes with, where known.
    pub damage: u32,
    /// Ready in the ammunition slot.
    pub held: bool,
}

/// A shield the character carries.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Shield {
    pub id: u32,
    pub name: String,
    pub held: bool,
    /// The first wield requirement the character does not meet, in words.
    pub unmet: Option<String>,
}

/// What goes in the off hand beside a one-handed weapon.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum OffHand {
    /// What the fight took off to hold a two-handed weapon, a launcher or a caster goes back on.
    #[default]
    Auto,
    /// A shield is kept on: the one taken off, else the first carried.
    Shield,
    /// As Auto; a second weapon in the off hand comes off only for what has no room beside it,
    /// and is not put back.
    Weapon,
    /// The fight never takes anything off the off hand or puts anything on it.
    None,
}

impl OffHand {
    pub const ALL: [Self; 4] = [Self::Auto, Self::Shield, Self::Weapon, Self::None];

    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Shield => "shield",
            Self::Weapon => "weapon",
            Self::None => "none",
        }
    }

    #[must_use]
    pub fn from_key(word: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|o| o.key().eq_ignore_ascii_case(word.trim()))
    }
}

/// How monsters of one priority are ranked.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Ranking {
    /// The nearest first.
    #[default]
    Nearest,
    /// The one with the least health left first.
    Weakest,
    /// One hitting the character first, then the nearest.
    Attacker,
}

impl Ranking {
    pub const ALL: [Self; 3] = [Self::Nearest, Self::Weakest, Self::Attacker];

    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::Nearest => "nearest",
            Self::Weakest => "weakest",
            Self::Attacker => "attacker",
        }
    }

    #[must_use]
    pub fn from_key(word: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|r| r.key().eq_ignore_ascii_case(word.trim()))
    }
}

/// The shape of an attack spell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Shape {
    Bolt,
    Streak,
    Arc,
    /// Waves outward all round the caster.
    Ring,
    /// Three bolts outward in a fan toward the target.
    Blast,
    /// A wall of balls rolling slowly toward the target.
    Wall,
}

impl Shape {
    pub const ALL: [Self; 6] = [
        Self::Bolt,
        Self::Streak,
        Self::Arc,
        Self::Ring,
        Self::Blast,
        Self::Wall,
    ];

    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::Bolt => "bolt",
            Self::Streak => "streak",
            Self::Arc => "arc",
            Self::Ring => "ring",
            Self::Blast => "blast",
            Self::Wall => "wall",
        }
    }

    #[must_use]
    pub fn from_key(word: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|s| s.key().eq_ignore_ascii_case(word.trim()))
    }
}

/// What a combat spell does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SpellKind {
    Attack(Shape, DamageType),
    /// A drain of one of the monster's vitals, given to the caster.
    Drain(Vital),
    /// Harm: health taken outright, of no element.
    Harm,
    /// A debuff; a vulnerability carries its type.
    Debuff(Debuff, Option<DamageType>),
}

/// A war, void, life or debuff spell the character knows.
#[derive(Debug, Clone, PartialEq)]
pub struct CombatSpell {
    pub id: u32,
    pub name: String,
    pub kind: SpellKind,
    pub level: u32,
    pub difficulty: u32,
    pub school: School,
    pub mana: u32,
    /// How long a debuff lasts.
    pub duration: Option<Duration>,
    /// The damage of each projectile, or of Harm, as its description says.
    pub damage: Option<(u32, u32)>,
    /// How many projectiles it sends.
    pub projectiles: u32,
    /// For a drain: the share of the vital it takes, and the share of that the caster gets.
    pub drain: Option<(f32, f32)>,
}

/// A monster the client sees.
#[derive(Debug, Clone, PartialEq)]
pub struct Monster {
    pub id: u32,
    pub name: String,
    /// Metres from the character.
    pub distance: f32,
    /// Its health, 0 to 1, as the server last said.
    pub health: Option<f32>,
    /// Its most health, where an appraisal told it.
    pub max_health: Option<u32>,
    pub place: Option<Place>,
    /// Its weenie class id, as the server described it.
    pub wcid: Option<u32>,
    /// Its species (the game's creature type number), where an appraisal told it.
    pub species: Option<u32>,
    /// Whether a straight line from the character to it is clear of walls and objects, as a
    /// bolt or an arrow flies; `None` where the client can't tell.
    pub in_sight: Option<bool>,
    /// Whether an arc spell cast at it now would fly to it, over its rise on the way; `None`
    /// where that was not looked at or can't be told.
    pub lob: Option<bool>,
}

impl Monster {
    /// Whether an arc spell cast at it would meet something on its way.
    #[must_use]
    pub fn arc_walled(&self) -> bool {
        self.lob == Some(false)
    }

    /// In sight, or where that can't be told taken to be.
    #[must_use]
    pub fn seen(&self) -> bool {
        self.in_sight != Some(false)
    }
}

/// What a fixture on the way is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FixtureKind {
    /// A door, standing open or shut.
    Door {
        open: bool,
    },
    /// A lever, which opens a door somewhere near.
    Lever,
    Portal,
}

/// A door, lever or portal near the character.
#[derive(Debug, Clone, PartialEq)]
pub struct Fixture {
    pub id: u32,
    pub name: String,
    pub kind: FixtureKind,
    pub place: Place,
    /// Metres from the character.
    pub distance: f32,
    /// For a door: whether the server lets it be used only by its lever (no use from afar);
    /// `None` where the server has not said.
    pub lever_only: Option<bool>,
}

/// What the client sees of the fight this tick.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Field {
    /// The monsters within the client's sight, nearest first.
    pub monsters: Vec<Monster>,
    /// What the player has selected.
    pub selected: Option<u32>,
    pub weapons: Vec<Weapon>,
    /// The arrows, quarrels and darts carried.
    pub ammo: Vec<Ammo>,
    /// The shields carried.
    pub shields: Vec<Shield>,
    /// The combat spells the character knows.
    pub spells: Vec<CombatSpell>,
    /// The doors, levers and portals near the character, nearest first.
    pub fixtures: Vec<Fixture>,
    /// Creatures of a name that struck the character lately that `monsters` leaves out.
    pub unlisted: Vec<Unlisted>,
    /// The pet essences carried.
    pub pets: Vec<PetDevice>,
    /// The Encapsulated Spirits carried, which refill an essence.
    pub spirits: Vec<u32>,
    /// The character's own pets out (`<name>'s ...` creatures, corpses aside), by id.
    pub pets_out: Vec<u32>,
}

/// A creature the client holds that the field leaves out of its monsters.
#[derive(Debug, Clone, PartialEq)]
pub struct Unlisted {
    pub id: u32,
    pub name: String,
    /// Metres from the character, where it is placed.
    pub distance: Option<f32>,
    pub why: Unlist,
}

/// Why the field leaves a creature out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unlist {
    /// The client has no place for it.
    Unplaced,
    /// Farther than the field looks.
    Beyond,
    /// The server does not let it be attacked.
    Unattackable,
    /// In a container.
    Held,
}

impl Unlist {
    /// Why, in words.
    #[must_use]
    pub const fn words(self) -> &'static str {
        match self {
            Self::Unplaced => "the client has no place for it",
            Self::Beyond => "it is farther off than monsters are looked for",
            Self::Unattackable => "the server says it can't be attacked",
            Self::Held => "it is in a container",
        }
    }
}

impl Field {
    #[must_use]
    pub fn monster(&self, id: u32) -> Option<&Monster> {
        self.monsters.iter().find(|m| m.id == id)
    }

    /// The weapon or caster held in the main hand.
    #[must_use]
    pub fn held(&self) -> Option<&Weapon> {
        self.weapons
            .iter()
            .find(|w| w.held && !w.off_hand && w.arm != Arm::Caster)
            .or_else(|| self.weapons.iter().find(|w| w.held && !w.off_hand))
    }

    /// The shield or weapon held in the off hand, by id and name.
    #[must_use]
    pub fn off_hand(&self) -> Option<(u32, &str)> {
        self.shields
            .iter()
            .find(|s| s.held)
            .map(|s| (s.id, s.name.as_str()))
            .or_else(|| {
                self.weapons
                    .iter()
                    .find(|w| w.held && w.off_hand)
                    .map(|w| (w.id, w.name.as_str()))
            })
    }
}

/// What a weakness table says of a monster: the share of a blow of each damage type that gets
/// through its resistance and armour.
pub trait Weaknesses {
    /// The share of a blow of `damage` that gets through to `monster`, where it is known.
    fn share(&self, monster: &Monster, damage: DamageType) -> Option<f32>;

    /// The share of a spell of `damage`: its resistance alone, as armour does not stop a spell.
    fn spell_share(&self, monster: &Monster, damage: DamageType) -> Option<f32> {
        self.share(monster, damage)
    }

    /// The row in a sentence, for the Test button.
    fn says(&self, _monster: &Monster) -> Option<String> {
        None
    }
}

/// No table: every rule set to pick its damage type takes the fixed order.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoTable;

impl Weaknesses for NoTable {
    fn share(&self, _: &Monster, _: DamageType) -> Option<f32> {
        None
    }
}

/// The damage type a rule set to pick fights `monster` with, of `can` (the types the character
/// can strike with): the one the table says gets through best, else the first of the fixed
/// order (nether first for a character of Void Magic and not War Magic).
#[must_use]
pub fn pick_damage(
    monster: &Monster,
    table: &dyn Weaknesses,
    can: &[DamageType],
    void_first: bool,
) -> Option<DamageType> {
    let order = choose::fixed_order(void_first);
    choose::best_type(can, &|t| table.share(monster, t), &order)
        .map(|p| p.damage)
        .or_else(|| order.into_iter().find(|t| can.contains(t)))
}

/// How Auto-Combat judges whether an attack can get to a monster, and the speeds (metres a second)
/// the flight of a missile or an arc spell is worked out with.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SightRules {
    /// Look for walls and objects in the way; off, every monster is taken to be in sight.
    pub on: bool,
    /// Follow a missile's rise on its way too, ceilings included.
    pub missile_arcs: bool,
    pub bow: f32,
    pub crossbow: f32,
    pub thrown: f32,
    pub arc_spell: f32,
    /// Room a missile's arc and an arc spell's are each given above themselves at mid-flight,
    /// metres: the higher, the more a ceiling stops.
    pub arrow_height: f32,
    pub spell_height: f32,
    /// The farthest a missile or an arc spell is sent along its arc, metres; 0 sets no limit.
    pub arrow_length: f32,
    pub spell_length: f32,
    /// Melee reaches a monster within [`SightRules::MELEE_THROUGH`] metres even when a wall
    /// stands in the line of sight, as RynthAi's "Melee through walls" does, though not across a
    /// building's outer wall.
    pub melee_through_walls: bool,
}

impl SightRules {
    /// How near a monster melee reaches through a wall, metres (RynthAi's `MeleeIgnoresLosWithin`).
    pub const MELEE_THROUGH: f32 = 4.0;
    /// The speeds a player may set, in metres a second.
    pub const SPEEDS: std::ops::RangeInclusive<f32> = 10.0..=80.0;
    /// The arc heights a player may set, and the arc lengths, in metres.
    pub const HEIGHTS: std::ops::RangeInclusive<f32> = 0.0..=3.0;
    pub const LENGTHS: std::ops::RangeInclusive<f32> = 0.0..=200.0;

    /// Whether a monster `distance` metres off is past an arc `length` metres long.
    #[must_use]
    pub fn past(length: f32, distance: f32) -> bool {
        length > 0.0 && distance > length
    }
}

impl Default for SightRules {
    fn default() -> Self {
        Self {
            on: true,
            missile_arcs: true,
            bow: 25.0,
            crossbow: 40.0,
            thrown: 22.0,
            arc_spell: 40.0,
            arrow_height: 0.5,
            spell_height: 0.0,
            arrow_length: 0.0,
            spell_length: 0.0,
            melee_through_walls: true,
        }
    }
}

/// Auto-Combat's settings.
#[derive(Debug, Clone, PartialEq)]
pub struct CombatSettings {
    pub rules: MonsterRules,
    /// How far off a monster is fought, in metres.
    pub range: f32,
    /// The monster being fought is kept out to this far, in metres; anything not past `range`
    /// (0, as set) keeps it 3 metres past `range`.
    pub disengage: f32,
    /// A ring goes only when `ring_targets` monsters, the target among them, stand within this
    /// many metres; 0 casts no ring.
    pub ring_range: f32,
    pub ring_targets: u32,
    /// A blast counts the monsters in its fan out to this many metres, the target among them, and
    /// goes with `blast_targets` of them; 0 sets no limit of its own: the fight's range counts.
    pub blast_range: f32,
    pub blast_targets: u32,
    /// The same for the monsters in a wall's path.
    pub wall_range: f32,
    pub wall_targets: u32,
    pub height: Height,
    /// The power (melee) or accuracy (missile) of an attack, in percent.
    pub power: u8,
    /// The fight's power is [`Power::Auto`] instead of `power`.
    pub power_auto: bool,
    /// The accuracy of a shot or a throw, where it differs from a swing's power.
    pub missile_power: Option<Power>,
    /// Where a shot or a throw is aimed, where it differs from `height`.
    pub missile_height: Option<Height>,
    /// An automatic power is [`power::RECKLESS_POWER`] where Recklessness is trained.
    pub use_recklessness: bool,
    /// The range a rule's varied power is picked from, in percent.
    pub varied_power: (u8, u8),
    /// With Dirty Fighting trained, swings and shots aim at the height of the next effect the
    /// monster is without, in `dirty_fighting_order`; a rule's own height stands.
    pub dirty_fighting: bool,
    pub dirty_fighting_order: Vec<Height>,
    /// Where blows are aimed once every effect of the order is on; none for the attack height.
    pub dirty_fighting_then: Option<Height>,
    /// The weapon fought with when a rule names none: by name, or what is held.
    pub weapon: Option<String>,
    /// The weapons a rule set to pick its weapon chooses from (every one carried when it names
    /// none): the Items window's list, as RynthAi's. A caster on it is the caster taken where
    /// `caster` names none, and a shield on it the shield the Shield off hand puts on first.
    pub weapons: Vec<String>,
    /// The caster taken up to debuff a monster fought with a weapon (the first carried when
    /// none is named).
    pub caster: Option<String>,
    /// Fight the monster the player selects first, unless one of higher priority is about.
    pub selected_first: bool,
    /// What goes in the off hand beside a one-handed weapon.
    pub off_hand: OffHand,
    /// Debuff every monster in range and in sight once before going on with the fight.
    pub debuff_all: bool,
    /// How monsters of one priority are ranked.
    pub ranking: Ranking,
    /// Keep the monster being fought until it dies or leaves reach, even when one of higher
    /// priority comes, unless one hitting the character stands close while it is farther off.
    pub target_lock: bool,
    /// VTank's margin over a spell's difficulty, kept for the files that name it: [`Self::levels`]
    /// is what picks the spell.
    pub spell_margin: u32,
    /// The skill each spell level asks for.
    pub levels: SpellLevels,
    /// Leave a monster alone whose health has not changed in this long of fighting it; zero for
    /// never.
    pub give_up: Duration,
    /// Step back when health falls by this share of its most within `retreat_within`...
    pub retreat_drop: f32,
    pub retreat_within: Duration,
    /// ...and is under this share.
    pub retreat_under: f32,
    /// After stepping back, fight again once health is back over this share.
    pub resume_at: f32,
    /// Under this share of health, a drain counts the health it gives back.
    pub drain_under: f32,
    /// A monster at or under this share of health is finished with the weapon in hand rather
    /// than swapped to another of its kind; 0 swaps whatever its health.
    pub keep_weapon_under: f32,
    /// How far to step back, in metres, when no calm place is known.
    pub retreat_metres: f32,
    /// A monster whose rule says to pull it away is dragged this many metres from where it
    /// stood before it is fought (at least [`kite::LEAST_PULL`]).
    pub kite_metres: f32,
    /// A pull starts with a blow, so the monster follows.
    pub kite_tag_first: bool,
    /// Summon a combat pet from an essence when monsters come near.
    pub summon: bool,
    /// A pet is summoned with at least `pet_monsters` monsters within this many metres.
    pub pet_range: f32,
    pub pet_monsters: u32,
    /// An empty essence is refilled from an Encapsulated Spirit carried.
    pub pet_refill: bool,
    /// The element of the pet summoned where the monster's rule names none.
    pub pet_element: Option<DamageType>,
    /// The essences summoned from, by name, in order; every combat essence carried when empty.
    pub pets: Vec<String>,
    /// Failed attacks or walks in a row, or shots with no word back, before a monster is left
    /// alone.
    pub tries: u32,
    /// How long a monster nothing reaches is left alone.
    pub leave_unreached: Duration,
    /// An attack's hit, evade or resist is waited for this long before it counts as blank.
    pub attack_settle: Duration,
    /// A weapon is swapped for another picked by weakness only when that one gets this many
    /// percent more through.
    pub swap_gain_percent: u32,
    /// The least time between two spells cast in a fight, debuffs among them. The first spell
    /// at a new target waits at most 300 ms. Buffing has its own.
    pub spell_delay: Duration,
    /// With nothing to fight, put the weapon up and go to peace mode.
    pub peace_when_idle: bool,
    pub sight: SightRules,
}

impl Default for CombatSettings {
    fn default() -> Self {
        Self {
            rules: MonsterRules::default(),
            range: 20.0,
            disengage: 0.0,
            ring_range: 5.0,
            ring_targets: 4,
            blast_range: 0.0,
            blast_targets: 2,
            wall_range: 0.0,
            wall_targets: 2,
            height: Height::High,
            power: 85,
            power_auto: false,
            missile_power: None,
            missile_height: None,
            use_recklessness: false,
            varied_power: (50, 100),
            dirty_fighting: false,
            dirty_fighting_order: vec![Height::High, Height::Medium, Height::Low],
            dirty_fighting_then: None,
            weapon: None,
            weapons: Vec::new(),
            caster: None,
            selected_first: true,
            off_hand: OffHand::Auto,
            debuff_all: false,
            ranking: Ranking::Nearest,
            target_lock: true,
            spell_margin: 20,
            levels: SpellLevels::default(),
            give_up: Duration::from_secs(60),
            retreat_drop: 0.25,
            retreat_within: Duration::from_secs(4),
            retreat_under: 0.6,
            resume_at: 0.8,
            drain_under: 0.8,
            keep_weapon_under: 0.25,
            retreat_metres: 20.0,
            kite_metres: 20.0,
            kite_tag_first: true,
            summon: false,
            pet_range: 5.0,
            pet_monsters: 1,
            pet_refill: true,
            pet_element: None,
            pets: Vec::new(),
            tries: TRIES,
            leave_unreached: LEAVE_UNREACHED_FOR,
            attack_settle: ATTACK_SETTLE,
            swap_gain_percent: SWAP_GAIN_PERCENT,
            spell_delay: SPELL_DELAY,
            peace_when_idle: true,
            sight: SightRules::default(),
        }
    }
}

impl CombatSettings {
    /// How far past `range` the monster being fought is kept, in metres.
    #[must_use]
    pub fn kept_past(&self) -> f32 {
        if self.disengage > self.range {
            self.disengage - self.range
        } else {
            DISENGAGE
        }
    }

    /// How many times as much another weapon must get through to be taken in the held one's
    /// place.
    #[must_use]
    fn swap_gain(&self) -> f32 {
        #[allow(clippy::cast_precision_loss)]
        // LINT-OK: a percent.
        let p = self.swap_gain_percent as f32;
        1.0 + p / 100.0
    }

    /// The fight's power for a swing, or with `missile` for a shot or a throw.
    #[must_use]
    pub fn fight_power(&self, missile: bool) -> Power {
        let swing = if self.power_auto {
            Power::Auto
        } else {
            Power::At(self.power)
        };
        self.missile_power.filter(|_| missile).unwrap_or(swing)
    }

    /// The settings in a line, for the row.
    #[must_use]
    pub fn line(&self) -> String {
        let rules = match self.rules.named() {
            0 => "No monster rules.".to_owned(),
            1 => "1 monster rule.".to_owned(),
            n => format!("{n} monster rules."),
        };
        let d = self.rules.default_rule();
        let other = if d.ignores() {
            "Anything else: leave it alone."
        } else if d.attack {
            "Anything else: fight."
        } else {
            "Anything else: debuff only."
        };
        let power = match self.fight_power(false) {
            Power::Auto => "automatic power".to_owned(),
            Power::At(p) => format!("{p} percent power"),
        };
        let heights = if self.dirty_fighting {
            " by Dirty Fighting"
        } else {
            ""
        };
        format!(
            "{rules} {other} Attacks {}{heights} at {power} within {} metres.",
            self.height.key(),
            self.range.round()
        )
    }
}

/// How long a debuff is taken to last when its spell does not say.
const DEBUFF_LASTS: Duration = Duration::from_secs(60);
/// A debuff is renewed at most this long before it runs out (a fifth of it when shorter).
const DEBUFF_LEAD: Duration = Duration::from_secs(5);
/// The debuff pass waits while something hurt the character this recently.
const PASS_PAUSE: Duration = Duration::from_secs(3);
/// A resisted debuff is tried again after this long.
const DEBUFF_RETRY: Duration = Duration::from_secs(5);
/// A monster that cannot be fought is left alone this long.
const LEAVE_FOR: Duration = Duration::from_secs(300);
/// Failed attacks in a row before a monster is left alone, unless the settings say.
const TRIES: u32 = 3;
/// A monster that hurt the character this recently is never left alone.
const HURT_WITHIN: Duration = Duration::from_secs(5);
/// Resists or failures of one debuff on one monster before it is not cast on it again.
const DEBUFF_TRIES: u32 = 3;
/// A spell the server refused for its components is passed over this long.
const NO_COMPONENTS_FOR: Duration = Duration::from_secs(600);
/// A place with no monster this near is calm, in metres.
const CALM: f32 = 15.0;
/// A gap this long between the fight's steps is a pause, not time spent on the monster.
const PAUSED: Duration = Duration::from_secs(5);
/// How far past an area's edge a monster is still fought, metres.
const BOUND_MARGIN: f32 = 5.0;
/// How near a monster out of sight a walk round to it comes, metres.
const APPROACH: f32 = 2.0;
/// After stepping back, the longest wait before fighting again.
const RECOVER_FOR: Duration = Duration::from_secs(30);
/// Attacking this long with no hit, miss or kill starts the stall ladder.
const STALL_AFTER: Duration = Duration::from_secs(6);
/// Each step of the stall ladder waits this long for a blow before the next.
const STALL_STEP: Duration = Duration::from_secs(3);
/// After the ladder's last step the fight carries on this long before another.
const STALL_REST: Duration = Duration::from_secs(30);
/// A monster nothing reaches (no hit, evade or resist) in this long of attacking is left alone,
/// as RynthAi's three one-second attack windows judge it, whatever the swings' own pace...
const UNREACHED_FOR: Duration = Duration::from_millis(3500);
/// ...once this many attacks have been answered with no word back: one swing, but three bolts
/// or shots ([`CombatSettings::tries`]), as one that flies past or strikes scenery is told of by
/// nothing and the next may still be on its way, as RynthAi judges three.
const BLANK_SWINGS: usize = 1;
/// A monster nothing reaches is left alone this long: what stopped the attacks has often
/// passed by then, as RynthAi's blacklist runs out. One out of sight when it ends waits on,
/// until it is seen or has been left as long as any other, so that the fight doesn't walk
/// round a wall to what it has just given up on.
const LEAVE_UNREACHED_FOR: Duration = Duration::from_secs(30);
/// The least time between two spells in a fight, unless the settings say: RynthAi's.
const SPELL_DELAY: Duration = Duration::from_millis(1500);
/// A new target's first spell waits no longer than this after the last spell.
const SPELL_ON_NEW_TARGET: Duration = Duration::from_millis(300);
/// A fighting stance held this long with nothing going on is idle. Another feature that
/// took the stance up has used it by then.
const IDLE_BEFORE_PEACE: Duration = Duration::from_secs(2);
/// Peace that didn't take is asked for again after this, doubled every fourth try...
const PEACE_AGAIN: Duration = Duration::from_millis(500);
/// ...up to this.
const PEACE_AGAIN_MOST: Duration = Duration::from_secs(15);
/// An attack's hit, evade or resist comes within this long of its answer.
const ATTACK_SETTLE: Duration = Duration::from_millis(1500);
/// A target still and unheard of this long after the re-issued attack is a ghost...
const GHOST_QUIET: Duration = Duration::from_secs(8);
/// ...judged this long after the re-issue.
const GHOST_AFTER: Duration = Duration::from_millis(1500);
/// A monster out of reach is passed over until it comes this many metres nearer...
const REACH_NEARER: f32 = 3.0;
/// ...or this long passes.
const REACH_FOR: Duration = Duration::from_secs(60);
/// The game's refusal of an attack at a target out of range.
const OUT_OF_RANGE: u32 = 0x0550;
/// The game's refusal of an attack at a target it does not know.
const NOT_ACQUIRED: u32 = 0x042C;
/// A weapon swap must get at least this many times as much through as the weapon held.
const SWAP_GAIN_PERCENT: u32 = 20;
/// A weapon swapped away from is not taken up again within this long on the same monster.
const SWAP_DWELL: Duration = Duration::from_secs(20);
/// A launcher's ammunition is changed for one that gets through better at most once in this
/// long, as RynthAi does, so a monster of two near weaknesses can't flip it back and forth.
const AMMO_SWAP_REST: Duration = Duration::from_secs(15);
/// The bit of a damage type mask that marks prismatic ammunition.
const PRISMATIC: u32 = 0x1000_0000;
/// A wall flies the way the character faces, so it is cast only with the monster within this of
/// dead ahead, degrees, as RynthAi aims it.
const WALL_AIM: f32 = 1.0;
/// A turn reaches the server with the next movement message, which goes at most once a second.
const WALL_SETTLE: Duration = Duration::from_millis(1100);
/// A monster that moved during the turn may then be as far to the side as this, metres...
const WALL_SLACK: f32 = 1.8;
/// ...but never more than this far off, degrees.
const WALL_DRIFT: f32 = 5.0;
/// Turns for one wall before it is cast as the character then stands.
const WALL_TURNS: u32 = 3;
/// A monster this near, metres, may stand behind the character with no shot going at it...
const POINT_BLANK: f32 = 3.0;
/// ...when it is farther than this off dead ahead, degrees...
const BACK_TURNED: f32 = 90.0;
/// ...and nothing has been heard of it for this long, longer than a crossbow takes to shoot.
const NO_SHOT_FOR: Duration = Duration::from_millis(2500);
/// The character is turned to a monster at its back at most once in this long...
const BACK_REST: Duration = Duration::from_secs(3);
/// ...and shoots this long after the turn.
const BACK_SETTLE: Duration = Duration::from_millis(300);
/// Wields of one weapon that fail before it rests.
const WIELD_TRIES: u32 = 3;
/// How long a weapon that would not come to hand rests.
const WIELD_REST: Duration = Duration::from_secs(120);
/// How long a weapon taken up has to show held.
const WIELD_SHOWS: Duration = Duration::from_secs(2);
/// A blast's fan: how far off the line to the target a monster may stand, for each metre along.
const BLAST_FAN: f32 = 1.43;
/// A wall's half width, metres.
const WALL_HALF_WIDTH: f32 = 4.0;
/// A spell less likely than this to be cast is not cast at a monster.
const MIN_CHANCE: f64 = 0.5;
/// Under this share of mana, attacks are scored by damage a point of mana.
const LOW_MANA: f32 = 0.3;
/// Damage of a type the monster is made vulnerable to counts this many times over.
const VULNERABLE: f32 = 1.5;
/// A point of health a drain gives back counts as a point of damage while the character is hurt.
const HEALTH_WORTH: f32 = 1.0;
/// Drain Health Other at this level or lower is cast in place of the higher ones.
const LOW_DRAIN: u32 = 2;
/// A monster's most health is worked out from the damage dealt once its health is under this
/// share.
const ESTIMATE_UNDER: f32 = 0.97;
/// An attack is answered within this long when the character needn't be run in to it.
const SWING_ANSWER: Duration = Duration::from_secs(2);
/// The monster being fought is kept this many metres past the fight's range, unless the settings
/// keep it farther.
const DISENGAGE: f32 = 3.0;
/// A monster being fought that is out of sight or out of view is kept this long.
const GRACE: Duration = Duration::from_millis(1500);
/// A monster that hit the character this recently is hitting it.
const HITTING: Duration = Duration::from_secs(3);
/// A monster hitting the character this near takes a locked target's place...
const ON_YOU: f32 = 5.0;
/// ...when the locked target is farther than this.
const LOCKED_FAR: f32 = 6.5;
/// Ranking by health, another must have this much less health's share to be switched to.
const WEAKER_BY: f32 = 0.05;
/// The death wait (RynthAiPlugin.DeathWait.cs): after a kill with Auto-Loot on, nothing moves on
/// for the monster's death animation, learned per monster this session, or this long while it is
/// not learned (DeathWaitDefaultMs),
const DEATH_DEFAULT: Duration = Duration::from_millis(2500);
/// and this long more for the corpse to come and be seen (DeathWaitExtraMs).
const DEATH_EXTRA: Duration = Duration::from_secs(1);
/// A learned death longer than this is no death animation (DeathWaitMaxDeathMs).
const DEATH_MAX: Duration = Duration::from_secs(8);
/// Kills in a row with no corpse after which a dungeon landblock or a monster gets no wait
/// (NoCorpseSkipAfter).
const NO_CORPSE_SKIP: u32 = 2;
/// A slayer whose bonus is not known counts this much.
const SLAYER_UNKNOWN: f32 = 1.15;
/// A slayer bonus must be over this to count.
const SLAYER_MIN: f32 = 1.005;
/// A monster's hits on the character are said at most this often.
const HIT_SAID_EVERY: Duration = Duration::from_secs(4);
/// Auto-Combat's word on Drain Health holds this long after the last tick it saw.
const SEEN_LATELY: Duration = Duration::from_secs(2);
/// The lines kept for the row.
const NOTES_KEPT: usize = 20;

/// What passes a monster over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Bar {
    Dead,
    Far,
    Ghost,
    Left,
    Reach,
    Floor,
    Bounds,
    /// Out of sight while others are in sight.
    Hidden,
    /// Its rule leaves it alone.
    Ignored,
}

impl Bar {
    /// It gives way for a monster hitting the character close by.
    fn gives_way(self) -> bool {
        matches!(self, Self::Left | Self::Reach | Self::Floor | Self::Bounds)
    }

    fn key(self) -> &'static str {
        match self {
            Self::Dead => "dead",
            Self::Far => "far",
            Self::Ghost => "ghost",
            Self::Left => "left",
            Self::Reach => "reach",
            Self::Floor => "floor",
            Self::Bounds => "bounds",
            Self::Hidden => "hidden",
            Self::Ignored => "ignored",
        }
    }
}

/// What the fight sent last, for its answer.
#[derive(Debug, Clone, PartialEq)]
enum Sent {
    Wield {
        id: u32,
        back: bool,
    },
    Ready,
    Attack(u32),
    Debuff {
        target: u32,
        spell: u32,
        debuff: Debuff,
        /// How long it lasts, where its spell says.
        lasts: Option<Duration>,
    },
    Bolt {
        target: u32,
        spell: u32,
    },
    Retreat,
    /// A weapon appraised to read its damage.
    Appraise(u32),
    /// A turn to face a monster.
    Face,
    /// A walk round to a monster out of sight.
    Approach(u32),
    /// The attack under way cancelled.
    Cancel,
    /// The off hand emptied into the pack, or a weapon put away to take up again.
    Stow(u32),
    /// A run away from a monster being pulled.
    Kite(u32),
    /// A pet summoned from an essence.
    Summon(u32),
    /// An essence refilled from a spirit.
    Refill(u32),
}

/// The attack spell chosen for a monster, and why.
#[derive(Debug, Clone, PartialEq)]
pub struct AttackPlan {
    pub spell: CombatSpell,
    /// The damage it is expected to do a cast (or a point of mana).
    pub score: f32,
    /// The monsters it reaches.
    pub hits: u32,
    /// It would spend the mana kept for Stamina to Mana.
    pub reserve: bool,
}

/// Leaves Drain Health Other I, else II, as the only Drain Health in `plans` when either can be
/// cast with the components carried: the higher levels take little more and cast slower.
fn keep_low_drain(plans: &mut Vec<AttackPlan>, c: Option<&Character>) {
    let health = SpellKind::Drain(Vital::Health);
    let low = plans
        .iter()
        .map(|p| &p.spell)
        .filter(|sp| sp.kind == health && (1..=LOW_DRAIN).contains(&sp.level))
        .filter(|sp| c.is_none_or(|c| crate::components::lacking(c, sp.id).is_none()))
        .min_by_key(|sp| (sp.level, sp.difficulty, sp.id))
        .map(|sp| sp.id);
    if let Some(id) = low {
        plans.retain(|p| p.spell.kind != health || p.spell.id == id);
    }
}

/// Whether ammunition ranked `a` suits clearly better than that ranked `b`: of the rule's
/// damage type where the other is not, else more of it getting through, shares near each other
/// counting as equal.
fn suits_better(a: (bool, Option<f32>), b: (bool, Option<f32>)) -> bool {
    if a.0 != b.0 {
        return a.0;
    }
    if a.0 {
        return false;
    }
    match (a.1, b.1) {
        (Some(x), Some(y)) => x > y && !choose::tied(x, y),
        (Some(_), None) => true,
        _ => false,
    }
}

/// What facing a monster calls for before an attack.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Aimed {
    Ready,
    Wait,
    /// Turn to this heading, degrees clockwise from north.
    Turn(f32),
}

/// The heading from `from` to `to`, degrees clockwise from north.
// A way to turn a live character: nothing replays it, and this crate may depend on the plugin
// interface alone, which has no portable maths.
#[allow(clippy::disallowed_methods)]
fn bearing(from: Place, to: Place) -> f32 {
    let (fx, fy, _) = from.global();
    let (tx, ty, _) = to.global();
    (tx - fx).atan2(ty - fy).to_degrees().rem_euclid(360.0)
}

/// How far apart two headings are, degrees, 0 to 180.
fn off_by(a: f32, b: f32) -> f32 {
    ((a - b + 540.0).rem_euclid(360.0) - 180.0).abs()
}

/// The death wait's state: how long each monster's death took, kills in a row that left no
/// corpse by dungeon landblock and by name, and the kill being waited for.
#[derive(Debug, Default)]
struct DeathWait {
    /// Auto-Loot runs: only then is a corpse waited for (DeathWaitCanRun).
    loot_on: bool,
    /// Deaths timed and their time all told, by monster name.
    timed: BTreeMap<String, (u32, Duration)>,
    no_corpse_here: BTreeMap<u32, u32>,
    no_corpse_name: BTreeMap<String, u32>,
    /// The kill waited for: when, and its dungeon landblock (0 outdoors).
    kill: Option<(Duration, u32)>,
}

impl DeathWait {
    /// The dungeon landblock the character stands in, 0 outdoors.
    fn landblock(w: &Observation) -> u32 {
        w.position
            .filter(Place::indoors)
            .map_or(0, |p| p.cell >> 16)
    }

    /// The wait for the corpse of a kill of `name` at `now` (StartDeathWait): its learned death,
    /// or [`DEATH_DEFAULT`], and [`DEATH_EXTRA`] more. None when Auto-Loot is off or the kills
    /// here or of that monster have left no corpse lately, with the line that says so.
    fn start(&mut self, name: &str, w: &Observation, now: Duration) -> (Option<Duration>, String) {
        if !self.loot_on {
            return (None, String::new());
        }
        let here = Self::landblock(w);
        if here != 0 && self.no_corpse_here.get(&here).copied().unwrap_or(0) >= NO_CORPSE_SKIP {
            return (
                None,
                format!("No wait for the corpse of {name}, since the last kills here left none."),
            );
        }
        if self.no_corpse_name.get(name).copied().unwrap_or(0) >= NO_CORPSE_SKIP {
            return (
                None,
                format!("No wait for the corpse of {name}, since its last kills left none."),
            );
        }
        self.kill = Some((now, here));
        let learned = self
            .timed
            .get(name)
            .filter(|(n, _)| *n > 0)
            .map(|(n, all)| (*all / *n).min(DEATH_MAX));
        let death = learned.unwrap_or(DEATH_DEFAULT);
        let why = if learned.is_some() {
            "its death is learned"
        } else {
            "its death is not learned yet"
        };
        (
            Some(death + DEATH_EXTRA),
            format!(
                "Waiting up to {:.1} seconds for the corpse of {name}, since {why}.",
                (death + DEATH_EXTRA).as_secs_f32()
            ),
        )
    }

    /// The kill's corpse came at `now` (NoteCorpseCreated): its death is timed, and the kills
    /// here and of that monster wait for a corpse again.
    fn corpse(&mut self, name: &str, now: Duration) {
        if let Some((at, here)) = self.kill.take() {
            let took = now.saturating_sub(at);
            if took <= DEATH_MAX {
                let e = self.timed.entry(name.to_owned()).or_default();
                e.0 += 1;
                e.1 += took;
            }
            self.no_corpse_here.remove(&here);
        }
        self.no_corpse_name.remove(name);
    }

    /// No corpse came in the wait (NoteNoCorpse): counted for the landblock and the monster.
    fn none_came(&mut self, name: &str) {
        if let Some((_, here)) = self.kill.take() {
            if here != 0 {
                *self.no_corpse_here.entry(here).or_default() += 1;
            }
        }
        *self.no_corpse_name.entry(name.to_owned()).or_default() += 1;
    }
}

/// What the character's kills of one name have taught: their damage and casts all told.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Learned {
    kills: u32,
    damage: f32,
    casts: u32,
}

/// What Auto-Combat and Stay alive share.
struct State {
    settings: CombatSettings,
    table: Box<dyn Weaknesses>,
    target: Option<Target>,
    /// Monsters dead, by id.
    dead: BTreeSet<u32>,
    /// The Dirty Fighting effects on monsters.
    afflicted: power::Afflicted,
    /// Numbers for the varied powers.
    dice: power::Dice,
    /// Monsters left alone, by id, until when and why.
    left: BTreeMap<u32, (Duration, String)>,
    /// Of those left, the ones nothing reached: until when one out of sight stays left.
    unreached: BTreeMap<u32, Duration>,
    /// Debuffs on each monster, by id, until when.
    debuffed: BTreeMap<u32, BTreeMap<Debuff, Duration>>,
    /// Debuffs resisted or failed on each monster, to cast again.
    retry: BTreeSet<(u32, Debuff)>,
    /// Resists and failures of each debuff on each monster.
    resisted: BTreeMap<(u32, Debuff), u32>,
    /// Spells the server refused for their components, passed over until then.
    no_components: BTreeMap<u32, Duration>,
    /// When each monster last hurt the character.
    hurt_by: BTreeMap<u32, Duration>,
    /// The weapon put away to debuff, to take up again.
    put_back: Option<u32>,
    /// The off hand the rule of the monster fought asks for, where it asks.
    rule_off_hand: Option<OffHand>,
    /// The shield or weapon the rule of the monster fought names for the off hand.
    rule_off_item: Option<String>,
    /// The turn made for a wall: the monster, when, and how many turns.
    wall_turn: Option<(u32, Duration, u32)>,
    /// The last turn to a monster at the character's back: which and when.
    back_turn: Option<(u32, Duration)>,
    /// When each launcher's ammunition was last changed for a better one.
    ammo_swapped: BTreeMap<u32, Duration>,
    /// A weapon just taken up, until the field shows it held, and since when.
    taking_up: Option<(u32, Duration)>,
    /// Weapons appraised for their damage, once each.
    appraised: BTreeSet<u32>,
    sent: Option<Sent>,
    /// The last debuff cast, for a resist that follows.
    last_debuff: Option<(u32, Debuff)>,
    kills: u64,
    /// Kills of the session, by id, newest last.
    killed: VecDeque<u32>,
    doing: Option<String>,
    warning: bool,
    /// The last few lines said, for the row.
    notes: Vec<String>,
    /// Lines for the log not yet taken.
    fresh: Vec<String>,
    /// What each line said was about, by object id (0 for none) and kind: each is said once.
    noted: BTreeSet<(u32, String)>,
    /// Routine lines for the log not yet taken, and what each was about.
    details: Vec<String>,
    detailed: BTreeSet<(u32, String)>,
    /// When a monster of each name last struck at the character, hit or not.
    attackers: BTreeMap<String, Duration>,
    /// Each name that struck from no monster the field holds: when that began, and the last.
    unplaced: BTreeMap<String, (Duration, Duration)>,
    /// Monsters out of sight standing in for one hitting the character, by id.
    stand_in: BTreeSet<u32>,
    /// When each monster's hit was last said, by id (0 when not known) and name.
    hit_said: BTreeMap<(u32, String), Duration>,
    /// The monster that last hurt the character.
    last_hit: Option<u32>,
    /// The fight is with a melee weapon now.
    melee: bool,
    /// The fight casts its attacks and has a Drain Health it can cast.
    drain_ready: bool,
    /// A monster is being fought or waits to be.
    engaged: bool,
    /// The Drain Health said to be the fight's drain.
    drain_said: Option<u32>,
    /// Each kill's line for the log, said every time.
    kill_lines: Vec<String>,
    /// Health's share over the last few seconds.
    vitals: VecDeque<(Duration, f32)>,
    /// The last place with no monster near.
    calm: Option<Place>,
    /// Stepped back: fight again once recovered, or at this time.
    recovering: Option<Duration>,
    retreats: u32,
    /// When the fight's target was last killed, so the row says so a moment.
    killed_at: Option<Duration>,
    /// The last spell cast in the fight: when and at whom.
    last_spell: Option<(Duration, u32)>,
    /// The fighting stance held with nothing going on, and since when.
    idle: Option<(Stance, Duration)>,
    /// Times peace was asked for while idle since it was last reached, and when it may be again.
    peace_tries: u32,
    peace_next: Duration,
    /// The time of the tick being read.
    now: Duration,
    /// The monster the last swing or shot went at, whose attack the server may still run.
    swung: Option<u32>,
    /// When the attack or attack spell in flight was sent.
    attack_sent: Option<Duration>,
    /// The stall ladder: the monster, its last step and when.
    stall: Option<(u32, u8, Duration)>,
    /// No stall ladder before this.
    stall_rest: Option<Duration>,
    /// Monsters the server no longer seems to know, with where they stood; skipped until they
    /// move or the server says anything of them.
    ghosts: BTreeMap<u32, Option<Place>>,
    /// Monsters the server said were out of reach: passed over until nearer than this or then.
    reach: BTreeMap<u32, (f32, Duration)>,
    /// The landblock the character stands in, for ghosts.
    block: Option<u32>,
    /// What was taken off the off hand to hold a weapon or a caster, to put back.
    off_back: Option<u32>,
    /// Failed wields of each weapon, and weapons resting until then.
    wield_fails: BTreeMap<u32, u32>,
    resting: BTreeMap<u32, Duration>,
    /// The fight's last weapon swap: from what, on which monster, when.
    swapped: Option<(u32, u32, Duration)>,
    /// Damage dealt to and attack spells cast at each monster, by id, until it dies.
    dealt: BTreeMap<u32, (f32, u32)>,
    /// What kills of each name have taught.
    learned: BTreeMap<String, Learned>,
    /// Each monster's health as the server last said, 0 to 1.
    health_now: BTreeMap<u32, f32>,
    /// Monsters appraised for their most health, once each.
    sized: BTreeSet<u32>,
    /// Debuffs landed once on each monster, for the pass that debuffs every monster first.
    passed: BTreeSet<(u32, Debuff)>,
    /// Where the character stands.
    here: Option<Place>,
    /// After a kill: the name, the corpses of its own kills already about, and until when to
    /// wait for its corpse.
    corpse_wait: Option<(String, BTreeSet<u32>, Duration)>,
    /// The death wait's learning and skips (RynthAiPlugin.DeathWait.cs).
    deaths: DeathWait,
    /// The area hunted: monsters farther across from its middle are not fought.
    bounds: Option<(Place, f32)>,
    /// What the rules' match expressions are read against besides the monster.
    matching: Matching,
    /// The pull under way, and the monsters already pulled, which are fought in place.
    kite: Option<kite::Kite>,
    kited: BTreeSet<u32>,
    /// The pet summoner's state.
    summons: pets::Summons,
}

impl std::fmt::Debug for State {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("State")
            .field("target", &self.target)
            .field("kills", &self.kills)
            .finish_non_exhaustive()
    }
}

/// The monster being fought.
#[derive(Debug, Clone, PartialEq)]
struct Target {
    id: u32,
    name: String,
    since: Duration,
    /// Its health and when it last changed.
    health: Option<f32>,
    health_at: Duration,
    /// When the fight last took a step against it.
    stepped: Duration,
    failed: u32,
    /// When it was last heard of: hit, missed, resisted or debuffed, or the fight began.
    heard: Duration,
    /// When the server last said anything of it, and when it last moved, and where to.
    spoke: Duration,
    moved: Duration,
    place: Option<Place>,
    /// When attacks at it were answered since it was last heard of.
    answered: Vec<Duration>,
    /// When the first attack since it was last heard of went out.
    attacking: Option<Duration>,
    /// Since when it has been out of sight, and out of the field.
    unseen: Option<Duration>,
    missing: Option<Duration>,
}

type Shared = Rc<RefCell<State>>;

/// Auto-Combat's two activities on one shared state, and a handle the client keeps to change
/// the rules and to ask what a monster would get.
pub fn auto_combat<C: From<Command> + 'static>(
    settings: CombatSettings,
) -> (Vec<Box<dyn Activity<C>>>, CombatHandle) {
    let s: Shared = Rc::new(RefCell::new(State {
        settings,
        table: Box::new(NoTable),
        target: None,
        dead: BTreeSet::new(),
        afflicted: power::Afflicted::default(),
        dice: power::Dice::default(),
        left: BTreeMap::new(),
        unreached: BTreeMap::new(),
        debuffed: BTreeMap::new(),
        retry: BTreeSet::new(),
        resisted: BTreeMap::new(),
        no_components: BTreeMap::new(),
        hurt_by: BTreeMap::new(),
        put_back: None,
        rule_off_hand: None,
        rule_off_item: None,
        wall_turn: None,
        back_turn: None,
        ammo_swapped: BTreeMap::new(),
        taking_up: None,
        appraised: BTreeSet::new(),
        sent: None,
        last_debuff: None,
        kills: 0,
        killed: VecDeque::new(),
        doing: None,
        warning: false,
        notes: Vec::new(),
        fresh: Vec::new(),
        noted: BTreeSet::new(),
        details: Vec::new(),
        detailed: BTreeSet::new(),
        attackers: BTreeMap::new(),
        unplaced: BTreeMap::new(),
        stand_in: BTreeSet::new(),
        hit_said: BTreeMap::new(),
        last_hit: None,
        melee: true,
        drain_ready: false,
        engaged: false,
        drain_said: None,
        kill_lines: Vec::new(),
        vitals: VecDeque::new(),
        calm: None,
        recovering: None,
        retreats: 0,
        killed_at: None,
        last_spell: None,
        idle: None,
        peace_tries: 0,
        peace_next: Duration::ZERO,
        now: Duration::ZERO,
        swung: None,
        attack_sent: None,
        stall: None,
        stall_rest: None,
        ghosts: BTreeMap::new(),
        reach: BTreeMap::new(),
        block: None,
        off_back: None,
        wield_fails: BTreeMap::new(),
        resting: BTreeMap::new(),
        swapped: None,
        dealt: BTreeMap::new(),
        learned: BTreeMap::new(),
        health_now: BTreeMap::new(),
        sized: BTreeSet::new(),
        passed: BTreeSet::new(),
        here: None,
        corpse_wait: None,
        deaths: DeathWait::default(),
        bounds: None,
        matching: Matching::default(),
        kite: None,
        kited: BTreeSet::new(),
        summons: pets::Summons::default(),
    }));
    (
        vec![
            Box::new(StayAlive { s: Rc::clone(&s) }),
            Box::new(AutoCombat { s: Rc::clone(&s) }),
        ],
        CombatHandle { s },
    )
}

/// The client's hold on Auto-Combat: its rules, the weakness table, and the Test button.
#[derive(Debug, Clone)]
pub struct CombatHandle {
    s: Shared,
}

impl CombatHandle {
    #[must_use]
    pub fn settings(&self) -> CombatSettings {
        self.s.borrow().settings.clone()
    }

    /// How lines of sight are judged.
    #[must_use]
    pub fn sight_rules(&self) -> SightRules {
        self.s.borrow().settings.sight
    }

    /// How far off a monster is fought or still kept, in metres.
    #[must_use]
    pub fn kept_range(&self) -> f32 {
        let s = &self.s.borrow().settings;
        s.range + s.kept_past()
    }

    /// The player changed the rules.
    pub fn set_rules(&self, rules: MonsterRules) {
        self.s.borrow_mut().settings.rules = rules;
    }

    pub fn set_settings(&self, settings: CombatSettings) {
        self.s.borrow_mut().settings = settings;
    }

    /// Where a rule set to pick its damage type looks.
    pub fn set_weaknesses(&self, table: Box<dyn Weaknesses>) {
        self.s.borrow_mut().table = table;
    }

    /// Fight only monsters within `radius` metres across of `centre`, or anywhere with `None`.
    pub fn set_bounds(&self, bounds: Option<(Place, f32)>) {
        self.s.borrow_mut().bounds = bounds;
    }

    /// The priority Auto-Combat would fight `monster` at, for a hunt choosing what to walk to;
    /// `None` when it would not fight it: its rule leaves it alone, or Auto-Combat has left it
    /// alone, taken it for gone from the server, or seen it die.
    #[must_use]
    pub fn hunt_priority(&self, monster: &Monster) -> Option<i32> {
        let s = self.s.borrow();
        let rule = s.settings.rules.rule_of(monster, &s.matching);
        let passed = rule.ignores()
            || s.dead.contains(&monster.id)
            || s.ghosts.contains_key(&monster.id)
            || s.left.contains_key(&monster.id);
        (!passed).then_some(rule.priority)
    }

    /// The meta state running, for the rules' match expressions (`metastate`); empty for none.
    pub fn set_meta_state(&self, state: &str) {
        let mut s = self.s.borrow_mut();
        if s.matching.meta_state != state {
            state.clone_into(&mut s.matching.meta_state);
        }
    }

    /// The regular expressions the rules' match expressions test with `#`.
    pub fn set_patterns(&self, patterns: std::sync::Arc<Pattern>) {
        self.s.borrow_mut().matching.patterns = Some(patterns);
    }

    /// The rule deciding `monster`, its match expressions read, as it is fought.
    #[must_use]
    pub fn rule_of(&self, monster: &Monster) -> MonsterRule {
        let s = self.s.borrow();
        s.settings
            .rules
            .fought_of(monster, &s.matching)
            .into_owned()
    }

    /// The monster being fought, by id.
    #[must_use]
    pub fn target(&self) -> Option<u32> {
        self.s.borrow().target.as_ref().map(|t| t.id)
    }

    /// The character's kills since Auto-Combat began, by id, newest last.
    #[must_use]
    pub fn killed(&self) -> Vec<u32> {
        self.s.borrow().killed.iter().copied().collect()
    }

    /// The most health of the monsters of `name`, as the character's kills of them this
    /// session have shown it; `None` before the first.
    #[must_use]
    pub fn learned_health(&self, name: &str) -> Option<f32> {
        #[allow(clippy::cast_precision_loss)]
        // LINT-OK: a count of kills.
        self.s
            .borrow()
            .learned
            .get(name)
            .filter(|l| l.kills > 0 && l.damage > 0.0)
            .map(|l| l.damage / l.kills as f32)
    }

    /// What Auto-Combat would do with `monster`, in sentences, for the Test button.
    #[must_use]
    pub fn test(&self, monster: &Monster, field: &Field, c: Option<&Character>) -> Vec<String> {
        let s = self.s.borrow();
        let rule: &MonsterRule = &s.settings.rules.fought_of(monster, &s.matching);
        let mut out = vec![format!(
            "{}: the rule for {} decides. {}",
            monster.name,
            rule.title(),
            rule.sentence()
        )];
        if rule.ignores() {
            return out;
        }
        if let Some((_, why)) = s.left.get(&monster.id) {
            out.push(format!("It is being left alone now: {why}"));
        }
        let damage = s.damage_for(monster, rule, field, c);
        let weapon = s.weapon_for(monster, rule, field, damage);
        match weapon.map(|w| (w, w.arm)) {
            Some((w, Arm::Caster)) => {
                match s.choose_attack(monster, rule, field, c, None, damage) {
                    Some(p) => out.push(format!(
                        "It would be fought with {} from the {}.",
                        p.spell.name, w.name
                    )),
                    None => out.push(format!(
                        "The {} is held, and no attack spell you know is castable now.",
                        w.name
                    )),
                }
            }
            Some((w, _)) => {
                let (height, mode, strength) = s.blow(monster.id, rule, Some(w), c, s.now);
                let power = match mode {
                    PowerMode::Variable | PowerMode::RecklessVariable => {
                        "a varied power".to_owned()
                    }
                    _ => format!("{} percent power", strength.percent(mode, 0)),
                };
                out.push(format!(
                    "It would be fought with the {}, {} at {power}.",
                    w.name,
                    height.key()
                ));
            }
            None => out.push("It would be fought with whatever is in your hands.".into()),
        }
        if let Some(l) = s
            .learned
            .get(&monster.name)
            .filter(|l| l.kills > 0 && l.casts > 0)
        {
            #[allow(clippy::cast_precision_loss)]
            let casts = (l.casts as f32 / l.kills as f32).round();
            out.push(format!(
                "One of its name has taken about {casts} casts to kill."
            ));
        }
        if let Some(d) = damage {
            let how = if rule.damage.is_some() {
                "as the rule says"
            } else if s.table.share(monster, d).is_some()
                || s.table.spell_share(monster, d).is_some()
            {
                "as the weakness table says"
            } else if weapon.is_some_and(|w| w.arm != Arm::Caster && w.damage & d.mask() != 0) {
                "the weapon's own, with nothing known of the monster"
            } else {
                "the first of the fixed order you can strike with"
            };
            out.push(format!("Damage: {}, {how}.", d.name().to_lowercase()));
        }
        if let Some(said) = s.table.says(monster) {
            out.push(format!("The weakness table: {said}"));
        }
        if rule.damage.is_none() {
            if let Some((b, _, _)) =
                choose::best_bomb(&field.weapons, &|t| s.table.share(monster, t))
            {
                out.push(format!("Its best bomb is the {}.", b.name));
            }
        }
        let debuffs = s.debuffs_due(monster, rule, field, c, Duration::ZERO, damage);
        if !debuffs.is_empty() {
            let names: Vec<&str> = debuffs.iter().map(|(_, sp)| sp.name.as_str()).collect();
            out.push(format!("First it would cast {}.", and_list(&names)));
        }
        out
    }
}

/// Auto-Combat's word to Auto-Heal: in a fight with a Drain Health it can cast, which tops
/// health off in place of a heal.
impl crate::heal::FightDrain for CombatHandle {
    fn drains(&self, now: Duration) -> bool {
        self.s
            .try_borrow()
            .is_ok_and(|s| now.saturating_sub(s.now) < SEEN_LATELY && s.engaged && s.drain_ready)
    }
}

impl State {
    /// A Dirty Fighting effect of height `height` landed on a monster named `name`: the one being
    /// fought, else the one last swung at.
    fn effect_on(&mut self, height: Height, name: &str, field: Option<&Field>, now: Duration) {
        let fought = self
            .target
            .as_ref()
            .filter(|t| t.name == name)
            .map(|t| t.id);
        let swung = self.swung.filter(|id| {
            field
                .and_then(|f| f.monster(*id))
                .is_some_and(|m| m.name == name)
        });
        if let Some(id) = fought.or(swung) {
            self.afflicted.landed(id, height, now);
        }
    }

    /// Where the next swing or shot at monster `id` with `held` is aimed, and what its power is
    /// worked out from.
    fn blow(
        &self,
        id: u32,
        rule: &MonsterRule,
        held: Option<&Weapon>,
        c: Option<&Character>,
        now: Duration,
    ) -> (Height, PowerMode, power::Strength) {
        let missile = held.is_some_and(|w| matches!(w.arm, Arm::Missile | Arm::Thrown));
        let trained = |skill| c.is_some_and(|c| c.skill(skill).trained);
        let s = &self.settings;
        let set = rule
            .height
            .unwrap_or_else(|| s.missile_height.filter(|_| missile).unwrap_or(s.height));
        let rotate = s.dirty_fighting && rule.height.is_none() && trained(power::DIRTY_FIGHTING);
        let height = if rotate {
            let then = s.dirty_fighting_then.unwrap_or(set);
            self.afflicted.aim(id, &s.dirty_fighting_order, then, now)
        } else {
            set
        };
        // The rule's own mode, else its own percent, else the mode of the rule for anything else.
        let (mode, fight) = match (rule.power_mode, rule.power) {
            (PowerMode::Set, Some(p)) => (PowerMode::Set, Power::At(p)),
            (PowerMode::Set, None) => (s.rules.default_rule().power_mode, s.fight_power(missile)),
            (mode, _) => (mode, s.fight_power(missile)),
        };
        let strength = power::Strength {
            fight,
            use_recklessness: s.use_recklessness,
            reckless: trained(power::RECKLESSNESS),
            varied: s.varied_power,
        };
        (height, mode, strength)
    }

    /// This tick's fight events read once: kills end fights, resists undo a debuff.
    fn read(&mut self, w: &Observation, now: Duration) {
        self.now = now;
        self.here = w.position;
        self.no_components.retain(|_, until| now < *until);
        self.resting.retain(|_, until| now < *until);
        self.reach.retain(|_, (_, until)| now < *until);
        // A ghost is tried again once the character is in another landblock.
        if let Some(p) = w.position {
            let block = p.cell >> 16;
            if self.block.is_some_and(|b| b != block) {
                self.ghosts.clear();
            }
            self.block = Some(block);
        }
        for e in &w.combat {
            let (named, word) = heard_of(e);
            if let Some(id) = named {
                self.ghosts.remove(&id);
                if let Some(t) = self.target.as_mut().filter(|t| t.id == id) {
                    t.spoke = now;
                    if word {
                        t.heard = now;
                        t.answered.clear();
                        t.attacking = None;
                        self.stall = None;
                    }
                }
            }
        }
        for e in &w.combat {
            match e {
                CombatEvent::Kill { id, name, own } => {
                    self.afflicted.forget(*id);
                    self.dead.insert(*id);
                    self.debuffed.remove(id);
                    if let Some((damage, casts)) = self.dealt.remove(id).filter(|_| *own) {
                        if damage > 0.0 {
                            let l = self.learned.entry(name.clone()).or_default();
                            l.kills += 1;
                            l.damage += damage;
                            l.casts += casts;
                        }
                    }
                    if *own {
                        self.kills += 1;
                        self.kill_lines.push(format!("Killed {name}."));
                        self.killed.push_back(*id);
                        if self.killed.len() > 100 {
                            self.killed.pop_front();
                        }
                    }
                    if self.target.as_ref().is_some_and(|t| t.id == *id) {
                        if *own {
                            let about = own_corpses(w);
                            let (wait, line) = self.deaths.start(name, w, now);
                            if !line.is_empty() {
                                self.details.push(line);
                            }
                            self.corpse_wait = wait.map(|d| (name.clone(), about, now + d));
                        }
                        self.target = None;
                        self.killed_at = Some(now);
                        self.doing = Some(if *own {
                            format!("Killed {name}.")
                        } else {
                            format!("{name} died.")
                        });
                    }
                }
                CombatEvent::Resisted {
                    side: Side::Dealt,
                    other: Some(id),
                    ..
                } => {
                    if let Some((m, d)) = self.last_debuff.take_if(|(m, _)| m == id) {
                        self.debuff_missed(m, d, now);
                    }
                }
                CombatEvent::Damage {
                    side: Side::Taken,
                    other,
                    name,
                    amount,
                    ..
                } => {
                    if let Some(id) = other {
                        self.hurt_by.insert(*id, now);
                        self.last_hit = Some(*id);
                    }
                    self.struck_at(name, now);
                    self.say_hit(*other, name, *amount, w.field.as_deref(), now);
                    self.unplaced_hit(*other, name, w.field.as_deref(), now);
                }
                CombatEvent::Evaded {
                    side: Side::Taken,
                    other,
                    name,
                }
                | CombatEvent::Resisted {
                    side: Side::Taken,
                    other,
                    name,
                } => {
                    self.struck_at(name, now);
                    self.unplaced_hit(*other, name, w.field.as_deref(), now);
                }
                CombatEvent::Damage {
                    side: Side::Dealt,
                    other: Some(id),
                    amount,
                    ..
                } => {
                    #[allow(clippy::cast_precision_loss)]
                    let a = *amount as f32;
                    self.dealt.entry(*id).or_default().0 += a;
                    self.kite_tagged(*id);
                }
                CombatEvent::Health { id, fraction } => {
                    self.health_now.insert(*id, *fraction);
                    if *fraction <= 0.0 {
                        self.dead.insert(*id);
                    }
                }
                _ => {}
            }
        }
        if let Some(c) = w.character.as_deref() {
            for line in &w.fight_lines {
                if let Some((height, name)) = power::effect_landed(line, &c.name) {
                    self.effect_on(height, name, w.field.as_deref(), now);
                }
            }
        }
        // A monster gone from sight is forgotten, save that it died.
        if let Some(f) = &w.field {
            let seen: BTreeSet<u32> = f.monsters.iter().map(|m| m.id).collect();
            self.debuffed.retain(|id, _| seen.contains(id));
            self.retry.retain(|(id, _)| seen.contains(id));
            self.resisted.retain(|(id, _), _| seen.contains(id));
            self.hurt_by
                .retain(|id, t| seen.contains(id) && now.saturating_sub(*t) < HURT_WITHIN);
            let unreached = &self.unreached;
            self.left.retain(|id, (until, _)| {
                let hidden = unreached.get(id).is_some_and(|end| now < *end)
                    && f.monster(*id).is_some_and(|m| m.in_sight == Some(false));
                seen.contains(id) && (now < *until || hidden)
            });
            let left = &self.left;
            self.unreached.retain(|id, _| left.contains_key(id));
            self.dead
                .retain(|id| seen.contains(id) || self.killed.contains(id));
            self.reach.retain(|id, _| seen.contains(id));
            self.dealt
                .retain(|id, _| seen.contains(id) || self.dead.contains(id));
            self.passed.retain(|(id, _)| seen.contains(id));
            self.health_now.retain(|id, _| seen.contains(id));
            self.sized.retain(|id| seen.contains(id));
            // A ghost that moves is real after all.
            self.ghosts.retain(|id, at| {
                f.monster(*id)
                    .is_some_and(|m| m.place.is_none() || !moved(m.place, *at))
            });
            if let Some(off) = self.off_back {
                if f.off_hand().is_some_and(|(id, _)| id == off)
                    || !f.shields.iter().any(|s| s.id == off)
                {
                    self.off_back = None;
                }
            }
        }
        self.attackers
            .retain(|_, t| now.saturating_sub(*t) < HURT_WITHIN);
        if let Some(f) = w.field.as_deref() {
            self.stand_ins(f, now);
        }
        self.hit_said
            .retain(|_, t| now.saturating_sub(*t) < HIT_SAID_EVERY);
        if let Some(f) = w.field.as_deref() {
            self.melee = match f.held().map(|h| h.arm) {
                Some(Arm::Melee) => true,
                Some(Arm::Missile | Arm::Thrown) => false,
                Some(Arm::Caster) => self.main_kind(f) == Some(Arm::Melee),
                None => self.main_kind(f).is_none_or(|k| k == Arm::Melee),
            };
            let c = w.character.as_deref();
            self.drain_ready = f.held().is_some_and(|h| h.arm == Arm::Caster)
                && self.main_kind(f).is_none()
                && f.spells.iter().any(|sp| self.drain_castable(sp, c));
            let rules = &self.settings.rules;
            self.engaged = self.target.is_some()
                || f.monsters
                    .iter()
                    .any(|m| self.free(m) && rules.rule_of(m, &self.matching).priority >= 0);
            if !self.engaged {
                self.drain_said = None;
            }
        }
    }

    /// A monster of `name` struck at the character just now, hit or not.
    fn struck_at(&mut self, name: &str, now: Duration) {
        if !name.is_empty() {
            self.attackers.insert(name.to_owned(), now);
        }
    }

    /// A hit taken, as a routine line, once a monster in [`HIT_SAID_EVERY`].
    fn say_hit(
        &mut self,
        id: Option<u32>,
        name: &str,
        amount: u32,
        field: Option<&Field>,
        now: Duration,
    ) {
        if name.is_empty() {
            return;
        }
        let key = (id.unwrap_or(0), name.to_owned());
        if self.hit_said.contains_key(&key) {
            return;
        }
        self.hit_said.insert(key, now);
        let off = id
            .and_then(|id| field?.monster(id))
            .map_or(String::new(), |m| {
                format!(" ({} metres off)", m.distance.round())
            });
        self.details
            .push(format!("{name} hit you for {amount}{off}."));
    }

    /// A blow, miss or spell at the character from `id` (as the server's name was put down to)
    /// that the field holds no monster for: the name is kept for a stand-in, and the log says why
    /// once for each sender while it keeps on.
    fn unplaced_hit(&mut self, id: Option<u32>, name: &str, field: Option<&Field>, now: Duration) {
        let Some(f) = field else {
            return;
        };
        if name.is_empty() || id.is_some_and(|id| f.monster(id).is_some()) {
            return;
        }
        let since = self.unplaced.get(name).map_or(now, |(s, _)| *s);
        self.unplaced.insert(name.to_owned(), (since, now));
        let listed = id.and_then(|id| f.unlisted.iter().find(|u| u.id == id));
        let nearest = f
            .monsters
            .iter()
            .filter(|m| m.name == name)
            .map(|m| m.distance)
            .chain(
                f.unlisted
                    .iter()
                    .filter(|u| u.name == name)
                    .filter_map(|u| u.distance),
            )
            .min_by(f32::total_cmp);
        let why = match (listed, nearest) {
            (Some(u), _) => format!(
                "the {name} it was put down to is not among the monsters about: {}",
                u.why.words()
            ),
            (None, None) => format!("no {name} is known to the client"),
            (None, Some(d)) if d > ON_YOU => format!(
                "no {name} is known within {ON_YOU} metres (nearest {} m)",
                d.round()
            ),
            (None, Some(_)) => format!("the blow was put down to no {name} about"),
        };
        let kind = format!("unmatched {name} {}", since.as_millis());
        self.detail_on(
            id.unwrap_or(0),
            &kind,
            format!("{name} hit you, and {why}."),
        );
    }

    /// For each name that struck lately with none of its name in sight close by or hit by a blow
    /// in sight, the one the blow was put down to, else (for a blow the field holds no monster
    /// for) the nearest of the name, within [`ON_YOU`] on the character's floor stands in for the
    /// sender, out of sight or not. One standing in for a sender the field holds no monster for
    /// is taken to have hurt the character; with none, the log says automation stands still.
    fn stand_ins(&mut self, f: &Field, now: Duration) {
        self.unplaced
            .retain(|_, (_, last)| now.saturating_sub(*last) < HURT_WITHIN);
        self.stand_in.clear();
        let names: Vec<String> = self.attackers.keys().cloned().collect();
        for name in names {
            let unplaced = self.unplaced.contains_key(&name);
            let of = |m: &&Monster| m.name == name;
            let close = |m: &&Monster| m.distance <= ON_YOU && !self.apart(m);
            let seen = f.monsters.iter().filter(of).any(|m| {
                m.seen() && (self.hurting(m.id, now) || (m.distance <= ON_YOU && !self.apart(m)))
            });
            let near = f
                .monsters
                .iter()
                .filter(of)
                .filter(close)
                .filter(|m| !self.dead.contains(&m.id) && !self.ghosts.contains_key(&m.id))
                .filter(|m| unplaced || self.hurting(m.id, now))
                .min_by(|a, b| {
                    let key = |m: &Monster| (!self.hurting(m.id, now), m.distance);
                    let (ka, kb) = (key(a), key(b));
                    ka.0.cmp(&kb.0)
                        .then(ka.1.total_cmp(&kb.1))
                        .then(a.id.cmp(&b.id))
                })
                .filter(|m| !seen && m.health.is_none_or(|h| h > 0.0))
                .cloned();
            let passed = f.monsters.iter().filter(of).filter(close).find_map(|m| {
                self.bar_of(m, 0.0, BOUND_MARGIN)
                    .filter(|b| matches!(b, Bar::Dead | Bar::Ghost))
                    .map(|b| (m.id, m.distance, self.bar_words(b, m)))
            });
            let fought = f.monsters.iter().any(|o| o.name == name && self.free(o));
            if let Some(m) = &near {
                self.stand_in.insert(m.id);
            }
            let Some((since, last)) = self.unplaced.get(&name).copied() else {
                continue;
            };
            let kind = format!("{name} {}", since.as_millis());
            if let Some(m) = near {
                let t = self.hurt_by.entry(m.id).or_insert(last);
                *t = (*t).max(last);
                let line = format!(
                    "{name} hit you from no place the client knows, so the {name} {} metres off is fought.",
                    m.distance.round()
                );
                self.detail_on(m.id, &format!("stand-in {kind}"), line);
                continue;
            }
            if let Some((id, d, words)) = passed {
                let line = format!(
                    "The {name} {} metres off can't stand in for the one hitting you: {words}.",
                    d.round()
                );
                self.detail_on(id, &format!("no stand-in {kind}"), line);
            }
            if !fought {
                let line =
                    format!("{name} is hitting you but can't be seen, so automation stands still.");
                self.note_on(0, &format!("unseen {kind}"), line);
            }
        }
    }

    /// Whether `sp` is a Drain Health that can be cast now: known, with its components, likely
    /// enough, and leaving the mana kept back.
    fn drain_castable(&self, sp: &CombatSpell, c: Option<&Character>) -> bool {
        sp.kind == SpellKind::Drain(Vital::Health)
            && !self.no_components.contains_key(&sp.id)
            && self.leveled(sp, c)
            && c.is_some_and(|c| {
                let k = c.skill(sp.school.skill());
                k.trained
                    && crate::heal::spell_chance(k.current, sp.difficulty) >= MIN_CHANCE
                    && crate::components::lacking(c, sp.id).is_none()
                    && !c.spends_reserve(sp.mana)
            })
    }

    /// Whether `m` may be fought: in range and the area hunted, alive, on the character's
    /// floor, and not left alone, passed over as a ghost or out of reach. One hitting the
    /// character close by is fought whatever was said of it before.
    fn free(&self, m: &Monster) -> bool {
        self.within(m, 0.0, BOUND_MARGIN)
    }

    /// Whether the monster being fought is still to be fought: as [`Self::free`], kept a little
    /// past the fight's range and the area's edge.
    fn keeps(&self, m: &Monster) -> bool {
        self.within(m, self.settings.kept_past(), 2.0 * BOUND_MARGIN)
    }

    fn within(&self, m: &Monster, past: f32, margin: f32) -> bool {
        self.barred(m, past, margin).is_none()
    }

    /// Why `m` is not to be fought, or `None` when it may be: what one hitting the character
    /// close by gets past is no bar to it.
    fn barred(&self, m: &Monster, past: f32, margin: f32) -> Option<Bar> {
        let bar = self.bar_of(m, past, margin)?;
        (!(bar.gives_way() && self.attacking_you(m))).then_some(bar)
    }

    /// The first thing that would pass `m` over, whoever it is hitting.
    fn bar_of(&self, m: &Monster, past: f32, margin: f32) -> Option<Bar> {
        if self.dead.contains(&m.id) || m.health.is_some_and(|h| h <= 0.0) {
            return Some(Bar::Dead);
        }
        if m.distance > self.settings.range + past {
            return Some(Bar::Far);
        }
        if self.ghosts.contains_key(&m.id) {
            return Some(Bar::Ghost);
        }
        if self.left.contains_key(&m.id) {
            return Some(Bar::Left);
        }
        if self
            .reach
            .get(&m.id)
            .is_some_and(|(d, _)| m.distance > d - REACH_NEARER)
        {
            return Some(Bar::Reach);
        }
        if self.elsewhere(m) {
            return Some(Bar::Floor);
        }
        if self
            .bounds
            .as_ref()
            .is_some_and(|(c, r)| m.place.as_ref().is_some_and(|p| p.across(c) > r + margin))
        {
            return Some(Bar::Bounds);
        }
        None
    }

    /// What passes `m` over, in words.
    fn bar_words(&self, bar: Bar, m: &Monster) -> String {
        match bar {
            Bar::Dead => "it is dead".into(),
            Bar::Far => format!("it is farther than {} metres", self.settings.range.round()),
            Bar::Ghost => "it seems to be gone from the server".into(),
            Bar::Left => match self.left.get(&m.id) {
                Some((_, why)) => format!("it is left alone ({})", why.trim_end_matches('.')),
                None => "it is left alone".into(),
            },
            Bar::Reach => "the server said it is out of reach".into(),
            Bar::Floor => "it is on another floor".into(),
            Bar::Bounds => "it is outside the area hunted".into(),
            Bar::Hidden => "it is out of sight while others are in sight".into(),
            Bar::Ignored => "its rule says to leave it alone".into(),
        }
    }

    /// Whether `m` is hitting the character and can be reached: a monster of its name struck at
    /// it within [`HURT_WITHIN`], and `m` stands within [`ON_YOU`], in sight, and (unless it is
    /// the one the hit was put down to) on the character's floor. The server names an attacker
    /// only by name, so one of that name behind a wall or on another floor is not taken for it;
    /// one standing in for the sender (see [`Self::stand_ins`]) counts out of sight too.
    fn attacking_you(&self, m: &Monster) -> bool {
        m.distance <= ON_YOU
            && self.attackers.contains_key(&m.name)
            && ((m.seen() && (self.hurting(m.id, self.now) || !self.apart(m)))
                || self.stand_in.contains(&m.id))
    }

    /// Whether `m` stands on another floor or a ledge for a melee fight: far above or below the
    /// character and steeply, or indoors in another cell by a floor's height. A caster or an
    /// archer reaches it.
    fn elsewhere(&self, m: &Monster) -> bool {
        let melee = match self.settings.rules.fought_of(m, &self.matching).style {
            Style::Melee => true,
            Style::Auto => self.melee,
            _ => false,
        };
        melee && self.apart(m)
    }

    /// Whether `m` is on another floor or a ledge from the character, whatever the weapon: the
    /// controller's fight judges floors the same way.
    fn apart(&self, m: &Monster) -> bool {
        let (Some(h), Some(p)) = (self.here, m.place) else {
            return false;
        };
        crate::fight::other_floor(&h, &p, m.distance)
    }

    /// Whether `m` hit the character lately.
    fn hitting(&self, m: &Monster) -> bool {
        self.hurt_by
            .get(&m.id)
            .is_some_and(|t| self.now.saturating_sub(*t) < HITTING)
    }

    /// How a monster ranks among those of its priority, the least first.
    fn rank(&self, m: &Monster) -> (f32, f32) {
        match self.settings.ranking {
            Ranking::Nearest => (0.0, m.distance),
            Ranking::Weakest => (m.health.unwrap_or(1.0), m.distance),
            Ranking::Attacker => (if self.hitting(m) { 0.0 } else { 1.0 }, m.distance),
        }
    }

    /// The monster to fight within range and the area hunted, on the character's floor: of
    /// those in sight while any is, the highest priority, then by the ranking. The one fought now
    /// stays, out to a little past the range, unless one of higher priority comes or one ranks
    /// clearly better (for the weakest, a twentieth of its health less; for one hitting the
    /// character, when the one fought isn't). A target out of sight is kept a moment. With the
    /// target lock it stays whatever comes, unless one hitting the character stands close while
    /// it is farther off. The player's selection comes first.
    fn choose(&self, field: &Field) -> Option<(Monster, i32)> {
        let rules = &self.settings.rules;
        let now = self.now;
        let candidate =
            |m: &&Monster| self.free(m) && rules.rule_of(m, &self.matching).priority >= 0;
        let any_seen = field.monsters.iter().filter(candidate).any(|m| m.seen());
        let mut best: Option<(&Monster, i32)> = None;
        for m in field
            .monsters
            .iter()
            .filter(candidate)
            .filter(|m| !any_seen || m.seen() || self.attacking_you(m))
        {
            let p = rules.rule_of(m, &self.matching).priority;
            let better = best.is_none_or(|(b, bp)| {
                let (rm, rb) = (self.rank(m), self.rank(b));
                p > bp
                    || (p == bp
                        && (rm.0 < rb.0
                            || (rm.0 == rb.0 && (rm.1 < rb.1 || (rm.1 == rb.1 && m.id < b.id)))))
            });
            if better {
                best = Some((m, p));
            }
        }
        if self.settings.selected_first {
            if let Some(sel) = field
                .selected
                .and_then(|id| field.monster(id))
                .filter(|m| candidate(m) && (m.seen() || !any_seen))
            {
                let p = rules.rule_of(sel, &self.matching).priority;
                if best.is_none_or(|(_, bp)| p >= bp) {
                    return Some((sel.clone(), p));
                }
            }
        }
        let cur = self.target.as_ref().and_then(|t| {
            let m = field.monster(t.id)?;
            let p = rules.rule_of(m, &self.matching).priority;
            let in_view = m.seen()
                || !any_seen
                || self.attacking_you(m)
                || t.unseen.is_none_or(|u| now.saturating_sub(u) < GRACE);
            (p >= 0 && self.keeps(m) && in_view).then_some((m, p))
        });
        let Some((b, bp)) = best else {
            return cur.map(|(m, p)| (m.clone(), p));
        };
        if let Some((cur, p)) = cur {
            if self.settings.target_lock {
                let on_you = field
                    .monsters
                    .iter()
                    .filter(candidate)
                    .filter(|m| m.id != cur.id && m.distance <= ON_YOU && self.hitting(m))
                    .min_by(|a, b| a.distance.total_cmp(&b.distance));
                if let Some(o) = on_you.filter(|_| cur.distance > LOCKED_FAR) {
                    return Some((o.clone(), rules.rule_of(o, &self.matching).priority));
                }
                return Some((cur.clone(), p));
            }
            let clearly = match self.settings.ranking {
                Ranking::Nearest => false,
                Ranking::Weakest => self.rank(b).0 < self.rank(cur).0 - WEAKER_BY,
                Ranking::Attacker => self.hitting(b) && !self.hitting(cur),
            };
            if p > bp || (p == bp && !clearly) {
                return Some((cur.clone(), p));
            }
        }
        Some((b.clone(), bp))
    }

    /// The nearest other monster in range and in sight that the debuff pass reaches: a debuff
    /// its rule wants that has not landed on it yet, while nothing has hurt the character lately.
    fn debuff_pass(
        &self,
        target: u32,
        field: &Field,
        c: Option<&Character>,
        now: Duration,
    ) -> Option<(Monster, Debuff, CombatSpell)> {
        if !self.settings.debuff_all
            || self
                .hurt_by
                .values()
                .any(|t| now.saturating_sub(*t) < PASS_PAUSE)
        {
            return None;
        }
        field
            .monsters
            .iter()
            .filter(|o| o.id != target && o.seen() && self.free(o))
            .find_map(|o| {
                let r: &MonsterRule = &self.settings.rules.fought_of(o, &self.matching);
                if r.ignores() {
                    return None;
                }
                let damage = self.damage_for(o, r, field, c);
                self.debuffs_due(o, r, field, c, now, damage)
                    .into_iter()
                    .find(|(d, sp)| {
                        !self.passed.contains(&(o.id, *d))
                            && c.is_none_or(|c| !c.spends_reserve(sp.mana))
                    })
                    .map(|(d, sp)| (o.clone(), d, sp))
            })
    }

    /// The damage types the character can strike with now: its weapons' and its attack
    /// spells'.
    fn can_strike(&self, field: &Field, c: Option<&Character>) -> Vec<DamageType> {
        let mut out: Vec<DamageType> = Vec::new();
        for w in &field.weapons {
            if w.arm == Arm::Caster {
                continue;
            }
            for t in DamageType::ELEMENTS {
                if w.damage & t.mask() != 0 && !out.contains(&t) {
                    out.push(t);
                }
            }
        }
        for sp in &field.spells {
            if let SpellKind::Attack(_, t) = sp.kind {
                if self.castable(sp, c) && !out.contains(&t) {
                    out.push(t);
                }
            }
        }
        out
    }

    /// Whether the skill meets the number [`CombatSettings::levels`] asks of `sp`'s level.
    fn leveled(&self, sp: &CombatSpell, c: Option<&Character>) -> bool {
        c.is_none_or(|c| {
            let skill = c.skill(sp.school.skill()).current;
            self.settings.levels.allows(skill, sp.level)
        })
    }

    fn castable(&self, sp: &CombatSpell, c: Option<&Character>) -> bool {
        !self.no_components.contains_key(&sp.id)
            && c.is_none_or(|c| {
                let k = c.skill(sp.school.skill());
                k.trained && self.settings.levels.allows(k.current, sp.level)
            })
    }

    /// The damage type `monster` is fought with: the rule's, else picked.
    fn damage_for(
        &self,
        monster: &Monster,
        rule: &MonsterRule,
        field: &Field,
        c: Option<&Character>,
    ) -> Option<DamageType> {
        if rule.damage.is_some() {
            return rule.damage;
        }
        if let Some(p) = self.by_row(monster, rule, field, c) {
            return Some(p.damage);
        }
        if !self.has_row(monster) {
            return self.unknown_damage(monster, rule, field, c);
        }
        pick_damage(
            monster,
            self.table.as_ref(),
            &self.can_strike(field, c),
            Self::void_first(c),
        )
    }

    /// Whether the weakness table has any share for `monster`, its own or learned.
    fn has_row(&self, monster: &Monster) -> bool {
        DamageType::ELEMENTS.iter().any(|t| {
            self.table.share(monster, *t).is_some() || self.table.spell_share(monster, *t).is_some()
        })
    }

    /// With no weakness row, as RynthAi does: the element of the weapon fought with (the one in
    /// hand); for a caster, its own element where castable, else the first castable of
    /// [`choose::fallback_order`].
    fn unknown_damage(
        &self,
        monster: &Monster,
        rule: &MonsterRule,
        field: &Field,
        c: Option<&Character>,
    ) -> Option<DamageType> {
        let order = choose::fallback_order(Self::void_first(c));
        match self.fought_with(monster, rule, field) {
            Some(w) if w.arm != Arm::Caster => {
                if let Some(t) = order.iter().find(|t| w.damage & t.mask() != 0) {
                    return Some(*t);
                }
            }
            Some(w) => {
                let castable: Vec<DamageType> = field
                    .spells
                    .iter()
                    .filter(|sp| self.castable(sp, c))
                    .filter_map(|sp| match sp.kind {
                        SpellKind::Attack(_, t) => Some(t),
                        _ => None,
                    })
                    .collect();
                if let Some(t) = order
                    .iter()
                    .find(|t| castable.contains(t) && w.damage & t.mask() != 0)
                    .or_else(|| order.iter().find(|t| castable.contains(t)))
                {
                    return Some(*t);
                }
            }
            None => {}
        }
        let can = self.can_strike(field, c);
        order.into_iter().find(|t| can.contains(t))
    }

    fn void_first(c: Option<&Character>) -> bool {
        c.is_some_and(|c| {
            !c.skill(School::War.skill()).trained && c.skill(School::Void.skill()).trained
        })
    }

    /// A rule set to pick, by the table's row for `monster`: with a caster, the castable
    /// element that gets through best; with a weapon, the type it strikes best with. `None` with
    /// no row or nothing in it to strike with.
    fn by_row(
        &self,
        monster: &Monster,
        rule: &MonsterRule,
        field: &Field,
        c: Option<&Character>,
    ) -> Option<choose::Pick> {
        if rule.damage.is_some() {
            return None;
        }
        let order = choose::fixed_order(Self::void_first(c));
        let hit = |t| self.table.share(monster, t);
        match self.fought_with(monster, rule, field)? {
            w if w.arm == Arm::Caster => {
                let mut can: Vec<DamageType> = Vec::new();
                for sp in &field.spells {
                    if let SpellKind::Attack(_, t) = sp.kind {
                        if self.castable(sp, c) && !can.contains(&t) {
                            can.push(t);
                        }
                    }
                }
                choose::best_type(&can, &|t| self.table.spell_share(monster, t), &order)
            }
            w => {
                let (damage, _) = choose::weapon_worth(w, &hit)?;
                let mut can: Vec<DamageType> = Vec::new();
                for w in field.weapons.iter().filter(|w| w.arm != Arm::Caster) {
                    for t in DamageType::ELEMENTS {
                        if w.damage & t.mask() != 0 && !can.contains(&t) {
                            can.push(t);
                        }
                    }
                }
                let p = choose::best_type(&can, &hit, &order)?;
                Some(choose::Pick {
                    damage,
                    share: hit(damage).unwrap_or(p.share),
                    clearly: p.clearly && p.damage == damage,
                })
            }
        }
    }

    /// The weapons a rule set to pick its weapon chooses from: the listed ones, or every one
    /// carried when none is listed; of those, the ones that can be fought with now, of the
    /// fighter's main kind (thrown weapons go with any).
    fn listed<'f>(&self, field: &'f Field) -> impl Iterator<Item = &'f Weapon> + use<'f, '_> {
        let kind = self.main_kind(field);
        let any = !self.weapons_listed(field);
        field.weapons.iter().filter(move |w| {
            w.arm != Arm::Caster
                && !w.off_hand
                && (any
                    || self
                        .settings
                        .weapons
                        .iter()
                        .any(|n| n.trim().eq_ignore_ascii_case(&w.name)))
                && (w.arm == Arm::Thrown || kind.is_none_or(|k| w.arm.kind() == k))
                && self.usable(w, field)
        })
    }

    /// The weapon a rule's style fights with, when it has one: a caster for a school of magic,
    /// else the best of the listed weapons of its kind by the table's row, the one held first.
    fn styled<'f>(
        &self,
        monster: &Monster,
        rule: &MonsterRule,
        field: &'f Field,
    ) -> Option<Option<&'f Weapon>> {
        // A weapon the rule names, carried and usable, is fought with whatever the style.
        if let WeaponChoice::Named(n) = &rule.weapon {
            if self.named(n, field).is_some() {
                return None;
            }
        }
        let kind = match rule.style {
            Style::Auto => return None,
            s if s.casts() => return Some(self.caster(field).or_else(|| self.in_hand(field))),
            Style::Missile => Arm::Missile,
            _ => Arm::Melee,
        };
        let any = !self.weapons_listed(field);
        let pool = || {
            field.weapons.iter().filter(move |w| {
                w.arm != Arm::Caster
                    && w.arm.kind() == kind
                    && !w.off_hand
                    && (any
                        || self
                            .settings
                            .weapons
                            .iter()
                            .any(|n| n.trim().eq_ignore_ascii_case(&w.name)))
                    && self.usable(w, field)
            })
        };
        let share = |t| self.table.share(monster, t);
        // With no weapon of that kind carried, the weapon is chosen as if no style were asked.
        pool().next()?;
        let best = choose::best_weapon(pool(), &share).map(|(w, ..)| w);
        let held = pool().find(|w| w.held);
        Some(match (best, held) {
            (Some(b), Some(h)) if b.id != h.id => {
                let keep = choose::weapon_worth(h, &share).is_some_and(|(_, hs)| {
                    choose::weapon_worth(b, &share)
                        .is_some_and(|(_, bs)| bs < hs * self.settings.swap_gain())
                });
                Some(if keep { h } else { b })
            }
            (b, h) => b.or(h).or_else(|| pool().next()),
        })
    }

    /// The weapon of that name carried that can be fought with.
    fn named<'f>(&self, name: &str, field: &'f Field) -> Option<&'f Weapon> {
        field
            .weapons
            .iter()
            .filter(|w| !w.off_hand)
            .find(|w| w.name.eq_ignore_ascii_case(name.trim()))
            .filter(|w| w.arm == Arm::Caster || self.usable(w, field))
    }

    /// The caster in hand, kept by a rule that picks the best weapon when no weapon is listed:
    /// with nothing listed every carried weapon would count, and a character who fights with
    /// magic is not to be handed a sword from the pack. Not while a weapon waits to be put back
    /// after a debuff: that weapon is the one fought with.
    fn caster_kept<'f>(&self, field: &'f Field) -> Option<&'f Weapon> {
        if self.weapons_listed(field) || self.put_back.is_some() {
            return None;
        }
        field.held().filter(|w| w.arm == Arm::Caster)
    }

    /// The weapon or caster a rule fights `monster` with before its damage type is known: the
    /// named one, the best listed one by the table's row (a slayer first), the settings' weapon,
    /// else what is held.
    fn fought_with<'f>(
        &self,
        monster: &Monster,
        rule: &MonsterRule,
        field: &'f Field,
    ) -> Option<&'f Weapon> {
        if let Some(w) = self.styled(monster, rule, field) {
            return w;
        }
        let named = |n: &str| self.named(n, field);
        // The weapon the rule for anything else names, for a rule that leaves its own unsaid.
        let any = match &self.settings.rules.default_rule().weapon {
            WeaponChoice::Named(n) if !rule.is_default() => Some(n.as_str()),
            _ => None,
        };
        match &rule.weapon {
            WeaponChoice::Named(n) => named(n).or_else(|| self.in_hand(field)),
            WeaponChoice::Auto => self
                .slayer(monster, field)
                .or_else(|| self.caster_kept(field))
                .or_else(|| self.best_listed(monster, field))
                .or_else(|| self.in_hand(field)),
            WeaponChoice::Default => self
                .slayer(monster, field)
                .or_else(|| any.and_then(named))
                .or_else(|| self.settings.weapon.as_deref().and_then(named))
                .or_else(|| self.in_hand(field)),
        }
    }

    /// The weapon a rule fights with: the named one, the best of the list by the table's row
    /// (for a rule that picks its damage) or else for the damage, the settings' weapon, else
    /// what is held.
    fn weapon_for<'f>(
        &self,
        monster: &Monster,
        rule: &MonsterRule,
        field: &'f Field,
        damage: Option<DamageType>,
    ) -> Option<&'f Weapon> {
        if let Some(w) = self.styled(monster, rule, field) {
            return w;
        }
        if rule.weapon == WeaponChoice::Auto {
            if let Some(w) = self.slayer(monster, field) {
                return Some(w);
            }
            if let Some(w) = self.caster_kept(field) {
                return Some(w);
            }
            // With no weakness row the weapon in hand is kept, as RynthAi does.
            if rule.damage.is_none() && !self.has_row(monster) {
                return self
                    .put_back
                    .and_then(|id| field.weapons.iter().find(|w| w.id == id))
                    .filter(|w| self.usable(w, field))
                    .or_else(|| self.in_hand(field));
            }
            if rule.damage.is_none() {
                if let Some(w) = self.best_listed(monster, field) {
                    return Some(w);
                }
            }
            let score = |w: &Weapon| {
                let m = damage.map_or(0, DamageType::mask);
                u32::from(w.damage & m != 0) * 2 + u32::from(w.imbued & m != 0) * 3
            };
            return self
                .listed(field)
                .max_by_key(|w| (score(w), w.held, std::cmp::Reverse(w.id)))
                .or_else(|| self.in_hand(field));
        }
        self.fought_with(monster, rule, field)
    }

    /// `monster`'s most health: as appraised, else learned from the character's kills of its
    /// name.
    fn max_health(&self, monster: &Monster) -> Option<f32> {
        #[allow(clippy::cast_precision_loss)]
        monster
            .max_health
            .map(|h| h as f32)
            .or_else(|| self.estimated_health(monster))
            .or_else(|| {
                self.learned
                    .get(&monster.name)
                    .filter(|l| l.kills > 0)
                    .map(|l| l.damage / l.kills as f32)
            })
    }

    /// `monster`'s most health worked out from the damage the character dealt it and the share
    /// of health the server says it has left.
    fn estimated_health(&self, monster: &Monster) -> Option<f32> {
        let left = monster
            .health
            .or_else(|| self.health_now.get(&monster.id).copied())?;
        let (dealt, _) = self.dealt.get(&monster.id)?;
        (left < ESTIMATE_UNDER && *dealt > 0.0).then(|| dealt / (1.0 - left).max(0.01))
    }

    /// Whether `monster`'s most health is worth asking the server for: a drain could be cast at
    /// it and nothing yet says how much health it has.
    fn wants_size(&self, monster: &Monster, field: &Field, c: Option<&Character>) -> bool {
        !self.sized.contains(&monster.id)
            && self.max_health(monster).is_none()
            && field.spells.iter().any(|sp| {
                sp.kind == SpellKind::Drain(Vital::Health)
                    && !self.no_components.contains_key(&sp.id)
                    && self.leveled(sp, c)
                    && c.is_none_or(|c| {
                        let k = c.skill(sp.school.skill());
                        k.trained
                            && crate::heal::spell_chance(k.current, sp.difficulty) >= MIN_CHANCE
                    })
            })
    }

    /// The attack spell to cast at `monster`, scored by the damage it is expected to do a cast
    /// (a point of mana a cast when mana is low): its chance of being cast, the share of its
    /// element that gets through, the monsters its shape reaches, and for a drain the monster's
    /// health left, so a drain opens on a monster with much health and a bolt finishes it. A drain also counts
    /// the health it gives back while the character's health is under the drain line; Drain Health
    /// Other I or II is the only drain while either can be cast. The element is the rule's,
    /// else the held caster's own, else `damage`; another element only when none of that one
    /// can be cast. Spells that would spend the mana reserve come last.
    fn choose_attack(
        &self,
        monster: &Monster,
        rule: &MonsterRule,
        field: &Field,
        c: Option<&Character>,
        here: Option<Place>,
        damage: Option<DamageType>,
    ) -> Option<AttackPlan> {
        let chance = |sp: &CombatSpell| {
            c.map_or(1.0, |c| {
                let k = c.skill(sp.school.skill());
                if k.trained {
                    crate::heal::spell_chance(k.current, sp.difficulty)
                } else {
                    0.0
                }
            })
        };
        // A school the character hasn't trained is no style to keep to: any is cast then.
        let schooled = |school: School| c.is_none_or(|c| c.skill(school.skill()).trained);
        let style_ok = |sp: &CombatSpell| match rule.style {
            Style::War => sp.school == School::War || !schooled(School::War),
            Style::Void => sp.school == School::Void || !schooled(School::Void),
            Style::Drain => matches!(sp.kind, SpellKind::Drain(Vital::Health) | SpellKind::Harm),
            _ => true,
        };
        // An arc that would meet a ceiling on its way is not cast; where a rule asks for arcs a
        // bolt goes in its place, as RynthAi casts.
        let walled = monster.arc_walled();
        let shape_ok = |sh: Shape| {
            if walled && sh == Shape::Arc {
                return false;
            }
            rule.shapes.is_empty()
                || rule.shapes.contains(&sh)
                || (walled && sh == Shape::Bolt && rule.shapes.contains(&Shape::Arc))
        };
        // The held caster's own element.
        let wand = field.held().filter(|w| w.arm == Arm::Caster).and_then(|w| {
            DamageType::ELEMENTS
                .into_iter()
                .find(|t| w.damage == t.mask())
        });
        // A vulnerability on it is of the fight's damage type.
        let vulnerable = damage.filter(|_| {
            self.debuffed
                .get(&monster.id)
                .is_some_and(|d| d.contains_key(&Debuff::Vulnerability))
        });
        let max = self.max_health(monster);
        let left = max.map(|m| m * monster.health.unwrap_or(1.0));
        let low_mana = c.is_some_and(|c| c.mana.1 > 0 && share(c.mana) < LOW_MANA);
        let missing = c
            .filter(|c| share(c.health) < self.settings.drain_under)
            .map_or(0.0, |c| {
                #[allow(clippy::cast_precision_loss)]
                let m = c.health.1.saturating_sub(c.health.0) as f32;
                m
            });
        // The monsters each shape reaches, the target among them where it counts.
        let others: Vec<&Monster> = field
            .monsters
            .iter()
            .filter(|o| {
                o.id != monster.id
                    && !self.dead.contains(&o.id)
                    && o.health.is_none_or(|h| h > 0.0)
                    && !self.settings.rules.rule_of(o, &self.matching).ignores()
            })
            .collect();
        let set = &self.settings;
        let ring = if set.ring_range > 0.0 {
            others
                .iter()
                .copied()
                .chain([monster])
                .filter(|o| o.distance <= set.ring_range)
                .count()
        } else {
            0
        };
        let toward = |o: &Monster| -> Option<(f32, f32)> {
            let (h, t, p) = (here?, monster.place?, o.place?);
            if t.cell >> 16 != h.cell >> 16 || p.cell >> 16 != h.cell >> 16 {
                return None;
            }
            let (tx, ty) = (t.x - h.x, t.y - h.y);
            let (ox, oy) = (p.x - h.x, p.y - h.y);
            let tl = (tx * tx + ty * ty).sqrt().max(0.01);
            // How far along the line to the target, and how far off it.
            let along = (ox * tx + oy * ty) / tl;
            let off = (ox * ty - oy * tx).abs() / tl;
            Some((along, off))
        };
        // With a reach of its own, a shape counts the target only within it; without one, the
        // target and whatever else stands in the path within the fight's range.
        let in_path = |own: f32, wide: &dyn Fn(f32, f32) -> bool| {
            let reach = if own > 0.0 { own } else { set.range };
            let target = usize::from(own <= 0.0 || monster.distance <= own);
            target
                + others
                    .iter()
                    .filter(|o| {
                        o.distance <= reach
                            && toward(o).is_some_and(|(along, off)| along > 0.0 && wide(along, off))
                    })
                    .count()
        };
        let in_fan = in_path(set.blast_range, &|along, off| off <= along * BLAST_FAN);
        let in_corridor = in_path(set.wall_range, &|_, off| off <= WALL_HALF_WIDTH);
        let enough = |n: usize, wanted: u32| n >= wanted.max(1) as usize;
        let mut plans: Vec<AttackPlan> = Vec::new();
        for sp in &field.spells {
            if self.no_components.contains_key(&sp.id) || !style_ok(sp) || !self.leveled(sp, c) {
                continue;
            }
            let p = chance(sp);
            if p < MIN_CHANCE {
                continue;
            }
            #[allow(clippy::cast_precision_loss)]
            let mean = sp
                .damage
                .map_or(sp.level as f32 * 12.0, |(lo, hi)| (lo + hi) as f32 / 2.0);
            let (expected, hits) = match sp.kind {
                SpellKind::Attack(shape, t) => {
                    if !shape_ok(shape) {
                        continue;
                    }
                    let mut each = mean * self.table.spell_share(monster, t).unwrap_or(1.0);
                    if vulnerable == Some(t) {
                        each *= VULNERABLE;
                    }
                    let hits = match shape {
                        Shape::Bolt | Shape::Streak | Shape::Arc => 1,
                        Shape::Ring if enough(ring, set.ring_targets) => ring,
                        Shape::Blast if enough(in_fan, set.blast_targets) => in_fan.min(3),
                        Shape::Wall if enough(in_corridor, set.wall_targets) => in_corridor.min(5),
                        Shape::Ring | Shape::Blast | Shape::Wall => continue,
                    };
                    #[allow(clippy::cast_precision_loss)]
                    let more = (hits - 1) as f32 * each;
                    (each + more, hits)
                }
                SpellKind::Drain(Vital::Health) => {
                    let Some(left) = left else { continue };
                    let (taken, gives) = sp.drain.unwrap_or((0.25, 1.0));
                    let d = left * taken;
                    (d + (d * gives).min(missing) * HEALTH_WORTH, 1)
                }
                SpellKind::Harm => (mean, 1),
                _ => continue,
            };
            #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
            let mut score = expected * p as f32;
            if low_mana {
                #[allow(clippy::cast_precision_loss)]
                let cost = sp.mana.max(1) as f32;
                score /= cost;
            }
            plans.push(AttackPlan {
                spell: sp.clone(),
                score,
                hits: u32::try_from(hits).unwrap_or(1),
                reserve: c.is_some_and(|c| c.spends_reserve(sp.mana)),
            });
        }
        // Of the element chosen, when any of it can be cast.
        let element = rule.damage.or_else(|| {
            wand.filter(|w| {
                plans
                    .iter()
                    .any(|p| matches!(p.spell.kind, SpellKind::Attack(_, t) if t == *w))
            })
        });
        let element = element.or(damage);
        if let Some(e) = element {
            if plans
                .iter()
                .any(|p| matches!(p.spell.kind, SpellKind::Attack(_, t) if t == e))
            {
                // A rule's own damage type leaves out what has none.
                plans.retain(|p| match p.spell.kind {
                    SpellKind::Attack(_, t) => t == e,
                    _ => rule.damage.is_none(),
                });
            }
        }
        keep_low_drain(&mut plans, c);
        let rank = |sh: Shape| match sh {
            Shape::Bolt => 5,
            Shape::Streak => 4,
            Shape::Arc => 3,
            Shape::Blast => 2,
            Shape::Wall => 1,
            Shape::Ring => 0,
        };
        let shape = |p: &AttackPlan| match p.spell.kind {
            SpellKind::Attack(sh, _) => rank(sh),
            _ => 6,
        };
        // Scores within a hundredth tie, and a tie goes to the shape, the higher level, then the
        // cheaper spell.
        let score = |a: &AttackPlan, b: &AttackPlan| {
            if (a.score - b.score).abs() <= 0.01 * a.score.abs().max(b.score.abs()) {
                std::cmp::Ordering::Equal
            } else {
                a.score.total_cmp(&b.score)
            }
        };
        plans.into_iter().max_by(|a, b| {
            (!a.reserve)
                .cmp(&!b.reserve)
                .then_with(|| score(a, b))
                .then(shape(a).cmp(&shape(b)))
                .then(a.spell.level.cmp(&b.spell.level))
                .then(b.spell.mana.cmp(&a.spell.mana))
                .then(a.spell.id.cmp(&b.spell.id))
        })
    }

    /// The caster to debuff with: the one held, the one the settings name, else the first.
    fn caster<'f>(&self, field: &'f Field) -> Option<&'f Weapon> {
        let casters = || {
            field.weapons.iter().filter(|w| {
                w.arm == Arm::Caster
                    && (w.held || (w.unmet.is_none() && !self.resting.contains_key(&w.id)))
            })
        };
        casters()
            .find(|w| w.held)
            .or_else(|| {
                self.settings
                    .caster
                    .as_deref()
                    .and_then(|n| casters().find(|w| w.name.eq_ignore_ascii_case(n.trim())))
            })
            // The first caster on the Items window's weapons list, as RynthAi takes its wand.
            .or_else(|| {
                self.settings
                    .weapons
                    .iter()
                    .find_map(|n| casters().find(|w| w.name.eq_ignore_ascii_case(n.trim())))
            })
            .or_else(|| casters().next())
    }

    /// Whether the weapons list names a weapon a rule may pick: a weapon carried that is no
    /// caster. A list of only casters, shields and items no longer carried leaves every weapon
    /// carried to pick.
    fn weapons_listed(&self, field: &Field) -> bool {
        self.settings.weapons.iter().any(|n| {
            let n = n.trim();
            field
                .weapons
                .iter()
                .any(|w| w.arm != Arm::Caster && w.name.eq_ignore_ascii_case(n))
        })
    }

    /// The debuffs the rule wants on `monster` that are due, each with its spell, in the rule's
    /// order, the vulnerability first when the table's best type is clearly better.
    fn debuffs_due(
        &self,
        monster: &Monster,
        rule: &MonsterRule,
        field: &Field,
        c: Option<&Character>,
        now: Duration,
        damage: Option<DamageType>,
    ) -> Vec<(Debuff, CombatSpell)> {
        if (rule.debuffs.is_empty()
            && rule.second_vulnerability.is_none()
            && rule.own_debuffs().next().is_none())
            || (rule.debuff_over > 0 && monster.max_health.is_some_and(|h| h < rule.debuff_over))
        {
            return Vec::new();
        }
        let on = self.debuffed.get(&monster.id);
        // The vulnerability goes first when the table's best type is clearly better.
        let mut order = rule.debuffs.clone();
        if let Some(i) = order.iter().position(|d| *d == Debuff::Vulnerability) {
            if i > 0
                && self
                    .by_row(monster, rule, field, c)
                    .is_some_and(|p| p.clearly)
            {
                let v = order.remove(i);
                order.insert(0, v);
            }
        }
        // The second vulnerability follows the first, unless it would be the same one.
        let first = order.iter().position(|d| *d == Debuff::Vulnerability);
        let second = rule
            .second_vulnerability
            .filter(|t| first.is_none() || damage != Some(*t));
        if second.is_some() {
            order.insert(
                first.map_or(order.len(), |i| i + 1),
                Debuff::SecondVulnerability,
            );
        }
        // The player's own after the rest, as RynthAi casts them.
        let own: Vec<&str> = rule.own_debuffs().collect();
        for i in 0..own.len().min(usize::from(u8::MAX)) {
            order.push(Debuff::Custom(u8::try_from(i).unwrap_or(u8::MAX)));
        }
        order
            .iter()
            .filter(|d| on.and_then(|m| m.get(d)).is_none_or(|until| now >= *until))
            .filter_map(|d| {
                let (kind, of) = match d {
                    Debuff::SecondVulnerability => (Debuff::Vulnerability, second?),
                    Debuff::Custom(i) => {
                        let sp = self.own_debuff(own.get(usize::from(*i))?, *d, c)?;
                        return Some((*d, sp));
                    }
                    d => (*d, damage.unwrap_or(DamageType::Fire)),
                };
                let want = kind.family(of)?;
                let sp = field
                    .spells
                    .iter()
                    .filter(|sp| {
                        matches!(sp.kind, SpellKind::Debuff(k, _) if k == kind)
                            && crate::character::base_name(&sp.name).eq_ignore_ascii_case(want)
                            && self.castable(sp, c)
                    })
                    .max_by_key(|sp| (sp.level, sp.id))?;
                Some((*d, sp.clone()))
            })
            .collect()
    }

    /// The spell a debuff of the player's own named `name` casts, as RynthAi reads it: a spell
    /// of that very name the character knows, else the best known and castable of the family of
    /// that name aimed at another (the Incantation, then VII down to I).
    fn own_debuff(&self, name: &str, d: Debuff, c: Option<&Character>) -> Option<CombatSpell> {
        let c = c?;
        let book = &c.book;
        let cat = &book.catalogue;
        let as_combat = |sp: &crate::character::Spell| CombatSpell {
            id: sp.id,
            name: sp.name.clone(),
            kind: SpellKind::Debuff(d, None),
            level: sp.level,
            difficulty: sp.difficulty,
            school: sp.family.school,
            mana: sp.mana,
            duration: sp.duration,
            damage: None,
            projectiles: 1,
            drain: None,
        };
        let usable = |sp: &&crate::character::Spell| {
            book.knows(sp.id) && self.castable(&as_combat(sp), Some(c))
        };
        if let Some(sp) = cat
            .spells
            .values()
            .filter(|sp| sp.name.trim().eq_ignore_ascii_case(name))
            .find(usable)
        {
            return Some(as_combat(sp));
        }
        let mut keys = cat.family_named(name);
        // A family aimed at another first: the debuff, not its Self twin.
        keys.sort_by_key(|k| k.aim != crate::character::Aim::Other);
        keys.iter()
            .filter_map(|k| cat.family(k))
            .find_map(|f| {
                f.spells
                    .iter()
                    .filter_map(|id| cat.spells.get(id))
                    .filter(usable)
                    .max_by_key(|sp| (sp.level, sp.difficulty, sp.id))
            })
            .map(as_combat)
    }

    /// Whether a debuff of `wanted` on `id` waits to be cast again.
    fn retrying(&self, id: u32, rule: &MonsterRule) -> bool {
        rule.debuffs
            .iter()
            .copied()
            .chain(
                rule.second_vulnerability
                    .map(|_| Debuff::SecondVulnerability),
            )
            .chain(
                (0..rule.own_debuffs().count().min(usize::from(u8::MAX)))
                    .map(|i| Debuff::Custom(u8::try_from(i).unwrap_or(u8::MAX))),
            )
            .any(|d| self.retry.contains(&(id, d)))
    }

    /// A routine line when the monster that last hurt the character is passed over, and why.
    fn say_passed_over(&mut self, field: &Field, chosen: Option<u32>) {
        let Some(id) = self
            .last_hit
            .filter(|id| chosen != Some(*id) && self.hurting(*id, self.now))
        else {
            return;
        };
        let Some(m) = field.monster(id) else {
            return;
        };
        let rules = &self.settings.rules;
        let bar = if rules.rule_of(m, &self.matching).ignores() {
            Some(Bar::Ignored)
        } else {
            self.barred(m, 0.0, BOUND_MARGIN).or_else(|| {
                let others_seen = field.monsters.iter().any(|o| {
                    o.seen() && self.free(o) && rules.rule_of(o, &self.matching).priority >= 0
                });
                (!m.seen() && others_seen).then_some(Bar::Hidden)
            })
        };
        let Some(bar) = bar.filter(|b| *b != Bar::Dead) else {
            return;
        };
        let line = format!(
            "{} hit you and is passed over: {}.",
            m.name,
            self.bar_words(bar, m)
        );
        self.detail_on(id, bar.key(), line);
    }

    /// A line for the log, said once.
    fn note(&mut self, line: String) {
        let kind = line.clone();
        self.note_on(0, &kind, line);
    }

    /// A line for the log about object `id`, said once for it and `kind`.
    fn note_on(&mut self, id: u32, kind: &str, line: String) {
        if self.noted.insert((id, kind.to_owned())) {
            self.notes.push(line.clone());
            if self.notes.len() > NOTES_KEPT {
                self.notes.remove(0);
            }
            self.fresh.push(line);
        }
    }

    /// A routine line about object `id`, said once for it and `kind`.
    fn detail_on(&mut self, id: u32, kind: &str, line: String) {
        if self.detailed.insert((id, kind.to_owned())) {
            self.details.push(line);
        }
    }

    fn say(&mut self, doing: String, warning: bool) {
        self.doing = Some(doing);
        self.warning = warning;
    }

    /// Leave `id` alone a while, and why.
    /// A debuff resisted or failed on `m`: cast again after a moment, a few times at most.
    fn debuff_missed(&mut self, m: u32, d: Debuff, now: Duration) {
        let n = self.resisted.entry((m, d)).or_insert(0);
        *n += 1;
        if *n >= DEBUFF_TRIES {
            self.retry.remove(&(m, d));
            self.debuffed
                .entry(m)
                .or_default()
                .insert(d, now + LEAVE_FOR);
            return;
        }
        self.debuffed
            .entry(m)
            .or_default()
            .insert(d, now + DEBUFF_RETRY);
        self.retry.insert((m, d));
    }

    /// An attack or a walk to `id` failed for a reason of its own: after a few in a row it is
    /// left alone, unless it hurt the character just now.
    fn missed(&mut self, id: u32, now: Duration, why: &str) {
        let name = self
            .target
            .as_ref()
            .map(|t| t.name.clone())
            .unwrap_or_default();
        let tries = self.settings.tries.max(1);
        let failed = self
            .target
            .as_mut()
            .filter(|t| t.id == id)
            .map_or(tries, |t| {
                t.failed += 1;
                t.failed
            });
        if failed < tries {
            return;
        }
        if self
            .hurt_by
            .get(&id)
            .is_some_and(|t| now.saturating_sub(*t) < HURT_WITHIN)
        {
            if let Some(t) = self.target.as_mut().filter(|t| t.id == id) {
                t.failed = 0;
            }
            return;
        }
        self.leave(id, &name, now, why);
    }

    /// Whether `id` hurt the character just now.
    fn hurting(&self, id: u32, now: Duration) -> bool {
        self.hurt_by
            .get(&id)
            .is_some_and(|t| now.saturating_sub(*t) < HURT_WITHIN)
    }

    /// Whether `w` can be fought with now: its requirements met, not resting after failed wields,
    /// and, for a launcher, ammunition that fits carried.
    fn usable(&self, w: &Weapon, field: &Field) -> bool {
        w.unmet.is_none()
            && !self.resting.contains_key(&w.id)
            && (w.arm != Arm::Missile || w.ammo == 0 || self.ammo_for(field, w, None).is_some())
    }

    /// The ammunition carried that `launcher` shoots: the stack ready first, then one of
    /// `damage`, then the biggest. `None` for a launcher whose ammunition is not known.
    fn ammo_for<'f>(
        &self,
        field: &'f Field,
        launcher: &Weapon,
        damage: Option<DamageType>,
    ) -> Option<&'f Ammo> {
        if launcher.ammo == 0 {
            return None;
        }
        field
            .ammo
            .iter()
            .filter(|a| a.kind == launcher.ammo && a.count > 0 && !self.resting.contains_key(&a.id))
            .max_by_key(|a| {
                (
                    a.held,
                    damage.is_some_and(|d| a.damage & d.mask() != 0),
                    a.count,
                    std::cmp::Reverse(a.id),
                )
            })
    }

    /// How `a` in `launcher` suits `monster`: whether it strikes with the rule's damage type,
    /// and the share of it that gets through, where known. Prismatic ammunition strikes with the
    /// launcher's type, and ammunition of no known type counts as pierce.
    fn ammo_rank(
        &self,
        a: &Ammo,
        launcher: &Weapon,
        monster: &Monster,
        rule: &MonsterRule,
    ) -> (bool, Option<f32>) {
        let prismatic =
            a.damage & PRISMATIC != 0 || a.name.to_ascii_lowercase().contains("prismatic");
        let mask = if prismatic { launcher.damage } else { a.damage };
        let mut types: Vec<DamageType> = DamageType::ELEMENTS
            .into_iter()
            .filter(|t| mask & t.mask() != 0)
            .collect();
        if types.is_empty() {
            types.push(DamageType::Pierce);
        }
        (
            rule.damage.is_some_and(|d| types.contains(&d)),
            types
                .iter()
                .filter_map(|t| self.table.share(monster, *t))
                .reduce(f32::max),
        )
    }

    /// The stack `launcher` is best given against `monster`: of the rule's damage type, else the
    /// one that gets through best; among equals one of `damage`, then the biggest.
    fn ammo_against<'f>(
        &self,
        field: &'f Field,
        launcher: &Weapon,
        monster: &Monster,
        rule: &MonsterRule,
        damage: Option<DamageType>,
    ) -> Option<&'f Ammo> {
        if launcher.ammo == 0 {
            return None;
        }
        let else_by = |a: &Ammo| {
            (
                damage.is_some_and(|d| a.damage & d.mask() != 0),
                a.count,
                std::cmp::Reverse(a.id),
            )
        };
        let mut best: Option<(&Ammo, (bool, Option<f32>))> = None;
        for a in field
            .ammo
            .iter()
            .filter(|a| a.kind == launcher.ammo && a.count > 0 && !self.resting.contains_key(&a.id))
        {
            let rank = self.ammo_rank(a, launcher, monster, rule);
            let wins = best.is_none_or(|(b, r)| {
                suits_better(rank, r) || (!suits_better(r, rank) && else_by(a) > else_by(b))
            });
            if wins {
                best = Some((a, rank));
            }
        }
        best.map(|(a, _)| a)
    }

    /// A stack to put on in place of `ready` against `monster`, as it suits clearly better,
    /// unless the launcher's ammunition was changed just now.
    #[allow(clippy::too_many_arguments)]
    fn ammo_better<'f>(
        &self,
        field: &'f Field,
        launcher: &Weapon,
        monster: &Monster,
        rule: &MonsterRule,
        ready: &Ammo,
        now: Duration,
    ) -> Option<&'f Ammo> {
        if self
            .ammo_swapped
            .get(&launcher.id)
            .is_some_and(|t| now.saturating_sub(*t) < AMMO_SWAP_REST)
        {
            return None;
        }
        let pick = self.ammo_against(field, launcher, monster, rule, None)?;
        let better = suits_better(
            self.ammo_rank(pick, launcher, monster, rule),
            self.ammo_rank(ready, launcher, monster, rule),
        );
        (pick.id != ready.id && better).then_some(pick)
    }

    /// Whether `monster` is so near death that `held` is not changed for `other` of its kind. A
    /// weapon that can't be fought with is changed whatever the health.
    fn finishes_with(
        &self,
        held: &Weapon,
        other: &Weapon,
        monster: &Monster,
        field: &Field,
    ) -> bool {
        let floor = self.settings.keep_weapon_under;
        let loaded = held.arm != Arm::Missile
            || held.ammo == 0
            || field
                .ammo
                .iter()
                .any(|a| a.held && a.kind == held.ammo && a.count > 0);
        floor > 0.0
            && held.id != other.id
            && held.arm.kind() == other.arm.kind()
            && loaded
            && self.usable(held, field)
            && monster.health.is_some_and(|h| h <= floor)
    }

    /// What facing calls for before a wall at `monster`. Where the client can't tell, it is
    /// cast as the character stands.
    fn wall_aim(
        &mut self,
        monster: &Monster,
        here: Option<Place>,
        heading: Option<f32>,
        now: Duration,
    ) -> Aimed {
        let (Some(here), Some(heading), Some(there)) = (here, heading, monster.place) else {
            return Aimed::Ready;
        };
        let wanted = bearing(here, there);
        let off = off_by(wanted, heading);
        let turns = match self.wall_turn.filter(|(id, ..)| *id == monster.id) {
            Some((_, at, _)) if now.saturating_sub(at) < WALL_SETTLE => return Aimed::Wait,
            Some((_, _, turns)) => {
                // The angle that far to the side makes; at the few degrees kept here it is its
                // own tangent.
                let allowed = (WALL_SLACK / monster.distance.max(0.1))
                    .to_degrees()
                    .clamp(WALL_AIM, WALL_DRIFT);
                if off <= allowed || turns >= WALL_TURNS {
                    self.wall_turn = None;
                    return Aimed::Ready;
                }
                turns
            }
            None if off <= WALL_AIM => return Aimed::Ready,
            None => 0,
        };
        self.wall_turn = Some((monster.id, now, turns + 1));
        Aimed::Turn(wanted)
    }

    /// What facing calls for before a shot at `monster`. The server turns the character for a
    /// shot, but not at a monster point blank behind it, which is then never shot at: it is
    /// turned to, as RynthAi does.
    fn back_aim(
        &mut self,
        monster: &Monster,
        here: Option<Place>,
        heading: Option<f32>,
        now: Duration,
    ) -> Aimed {
        let last = self.back_turn.filter(|(id, _)| *id == monster.id);
        if last.is_some_and(|(_, at)| now.saturating_sub(at) < BACK_SETTLE) {
            return Aimed::Wait;
        }
        let (Some(here), Some(heading), Some(there)) = (here, heading, monster.place) else {
            return Aimed::Ready;
        };
        let wanted = bearing(here, there);
        let unheard = self
            .target
            .as_ref()
            .is_some_and(|t| t.id == monster.id && now.saturating_sub(t.heard) >= NO_SHOT_FOR);
        if monster.distance > POINT_BLANK
            || off_by(wanted, heading) <= BACK_TURNED
            || !unheard
            || last.is_some_and(|(_, at)| now.saturating_sub(at) < BACK_REST)
        {
            return Aimed::Ready;
        }
        self.back_turn = Some((monster.id, now));
        // The shots that follow are judged afresh.
        if let Some(t) = self.target.as_mut() {
            t.answered.clear();
            t.attacking = None;
        }
        Aimed::Turn(wanted)
    }

    /// The kind of fighter the character is: that of the first listed weapon carried, else of the
    /// melee weapon or launcher held or put away to debuff. `None` when nothing says.
    fn main_kind(&self, field: &Field) -> Option<Arm> {
        let fighting = |w: &&Weapon| matches!(w.arm, Arm::Melee | Arm::Missile);
        self.settings
            .weapons
            .iter()
            .find_map(|n| {
                field
                    .weapons
                    .iter()
                    .filter(fighting)
                    .find(|w| w.name.eq_ignore_ascii_case(n.trim()))
            })
            .or_else(|| field.held().filter(fighting))
            .or_else(|| {
                self.put_back
                    .and_then(|id| field.weapons.iter().find(|w| w.id == id))
                    .filter(fighting)
            })
            .map(|w| w.arm.kind())
    }

    /// The weapon in hand when it can be fought with, else the first that can.
    fn in_hand<'f>(&self, field: &'f Field) -> Option<&'f Weapon> {
        field
            .held()
            .filter(|w| w.arm == Arm::Caster || self.usable(w, field))
            .or_else(|| self.listed(field).next())
    }

    /// The slayer of `monster`'s kind among the listed weapons, the biggest bonus first.
    fn slayer<'f>(&self, monster: &Monster, field: &'f Field) -> Option<&'f Weapon> {
        let kind = monster.species?;
        self.listed(field)
            .filter_map(|w| {
                let (k, bonus) = w.slayer?;
                let bonus = bonus.unwrap_or(SLAYER_UNKNOWN);
                (k == kind && bonus > SLAYER_MIN).then_some((w, bonus))
            })
            .max_by(|(a, x), (b, y)| {
                x.total_cmp(y)
                    .then(a.held.cmp(&b.held))
                    .then(b.id.cmp(&a.id))
            })
            .map(|(w, _)| w)
    }

    /// The best listed weapon against `monster` by the table's row: a slayer of its kind first,
    /// and the weapon held kept unless the best gets [`CombatSettings::swap_gain_percent`] more
    /// through.
    fn best_listed<'f>(&self, monster: &Monster, field: &'f Field) -> Option<&'f Weapon> {
        if let Some(w) = self.slayer(monster, field) {
            return Some(w);
        }
        let share = |t| self.table.share(monster, t);
        let (best, _, bs) = choose::best_weapon(self.listed(field), &share)?;
        let kept = field
            .held()
            .filter(|h| h.id != best.id && self.listed(field).any(|w| w.id == h.id))
            .filter(|h| {
                choose::weapon_worth(h, &share)
                    .is_some_and(|(_, hs)| bs < hs * self.settings.swap_gain())
            });
        Some(kept.unwrap_or(best))
    }

    /// The shield to put on now, by id and name: the one taken off, or with the Shield setting
    /// the first carried; only with nothing in the off hand and a main hand that has room for it.
    /// The off hand to keep: the rule's of the monster fought last, else the fight's.
    fn off_hand_mode(&self) -> OffHand {
        self.rule_off_hand.unwrap_or(self.settings.off_hand)
    }

    fn off_back_due(&self, field: &Field) -> Option<(u32, String)> {
        let mode = self.off_hand_mode();
        if mode == OffHand::None
            || self.off_item_named(field).is_some()
            || field.off_hand().is_some()
            || field.held().is_some_and(|w| !w.shares_hands())
        {
            return None;
        }
        let ok = |sh: &&Shield| sh.unmet.is_none() && !self.resting.contains_key(&sh.id);
        self.off_back
            .and_then(|id| field.shields.iter().filter(ok).find(|sh| sh.id == id))
            .or_else(|| {
                // The first shield on the weapons list, else the first carried.
                let listed = || {
                    self.settings.weapons.iter().find_map(|n| {
                        field
                            .shields
                            .iter()
                            .filter(ok)
                            .find(|sh| sh.name.eq_ignore_ascii_case(n.trim()))
                    })
                };
                (mode == OffHand::Shield)
                    .then(|| {
                        listed().or_else(|| field.shields.iter().filter(ok).min_by_key(|sh| sh.id))
                    })
                    .flatten()
            })
            .map(|sh| (sh.id, sh.name.clone()))
    }

    /// The shield or one-handed weapon the rule names for the off hand, carried and usable, by
    /// id and name, and whether it is a weapon.
    fn off_item_named(&self, field: &Field) -> Option<(u32, String, bool)> {
        let want = self.rule_off_item.as_deref()?;
        let main = field.held().map(|w| w.id);
        let ok = |id: u32| !self.resting.contains_key(&id) && Some(id) != main;
        field
            .shields
            .iter()
            .find(|sh| sh.name.eq_ignore_ascii_case(want) && sh.unmet.is_none() && ok(sh.id))
            .map(|sh| (sh.id, sh.name.clone(), false))
            .or_else(|| {
                field
                    .weapons
                    .iter()
                    .find(|w| {
                        w.name.eq_ignore_ascii_case(want)
                            && w.shares_hands()
                            && w.unmet.is_none()
                            && ok(w.id)
                    })
                    .map(|w| (w.id, w.name.clone(), true))
            })
    }

    /// The off hand the rule names, put on beside a one-handed weapon: what else is there goes
    /// to the pack first.
    fn off_item_step<C: From<Command>>(
        &mut self,
        field: &Field,
        c: Option<&Character>,
    ) -> Option<Step<C>> {
        let want = self.rule_off_item.clone()?;
        if !field.held().is_some_and(Weapon::shares_hands) || c.is_some_and(|c| !c.items_ready) {
            return None;
        }
        if field
            .off_hand()
            .is_some_and(|(_, n)| n.eq_ignore_ascii_case(&want))
        {
            return None;
        }
        let Some((id, name, weapon)) = self.off_item_named(field) else {
            self.note_on(
                0,
                &format!("off item {want}"),
                format!(
                    "The {want} the rule names for the off hand is not carried, or can't be used."
                ),
            );
            return None;
        };
        if let Some((other, other_name)) = field.off_hand() {
            let me = c?.id;
            let other_name = other_name.to_owned();
            self.sent = Some(Sent::Stow(other));
            self.say(
                format!("Putting the {other_name} away for the {name}."),
                false,
            );
            return Some(Step::Act(
                act(
                    ActionKind::Use,
                    AutoDomain::Combat,
                    Command::Take {
                        item: other,
                        container: me,
                    },
                    &format!("putting the {other_name} in the pack"),
                )
                .yielding(),
            ));
        }
        self.sent = Some(Sent::Wield { id, back: false });
        self.say(format!("Putting the {name} in the off hand."), false);
        let cmd = if weapon {
            Command::WieldOff(id)
        } else {
            Command::Wield(id)
        };
        Some(Step::Act(
            act(
                ActionKind::Use,
                AutoDomain::Combat,
                cmd,
                &format!("putting the {name} in the off hand"),
            )
            .yielding(),
        ))
    }

    /// Before taking up `w`, which has no room beside it: what is in the off hand goes to the
    /// pack, a shield to be put back after.
    fn clear_off_hand<C: From<Command>>(
        &mut self,
        w: &Weapon,
        field: &Field,
        c: Option<&Character>,
    ) -> Option<Step<C>> {
        if w.shares_hands() || self.off_hand_mode() == OffHand::None {
            return None;
        }
        let (id, name) = field.off_hand()?;
        let me = c?.id;
        let name = name.to_owned();
        if field.shields.iter().any(|sh| sh.id == id) {
            self.off_back = Some(id);
        }
        self.sent = Some(Sent::Stow(id));
        self.say(
            format!("Putting the {name} away to take up the {}.", w.name),
            false,
        );
        Some(Step::Act(
            act(
                ActionKind::Use,
                AutoDomain::Combat,
                Command::Take {
                    item: id,
                    container: me,
                },
                &format!("putting the {name} in the pack"),
            )
            .yielding(),
        ))
    }

    /// A wield of `id` failed: after a few it rests a while.
    fn wield_failed(&mut self, id: u32, field: &Field) {
        let n = self.wield_fails.entry(id).or_insert(0);
        *n += 1;
        if *n < WIELD_TRIES {
            return;
        }
        self.wield_fails.remove(&id);
        self.resting.insert(id, self.now + WIELD_REST);
        if self.put_back == Some(id) {
            self.put_back = None;
        }
        if self.off_back == Some(id) {
            self.off_back = None;
        }
        let name = field
            .weapons
            .iter()
            .map(|w| (w.id, w.name.as_str()))
            .chain(field.ammo.iter().map(|a| (a.id, a.name.as_str())))
            .chain(field.shields.iter().map(|s| (s.id, s.name.as_str())))
            .find(|(i, _)| *i == id)
            .map_or("item", |(_, n)| n);
        self.note_on(id, "wield", format!(
            "The {name} did not come to hand after {WIELD_TRIES} tries, so it is left in the pack for 2 minutes."
        ));
    }

    fn leave(&mut self, id: u32, name: &str, now: Duration, why: &str) {
        self.leave_for(id, name, now, LEAVE_FOR, why);
    }

    fn leave_for(&mut self, id: u32, name: &str, now: Duration, span: Duration, why: &str) {
        self.left.insert(id, (now + span, why.to_owned()));
        self.unreached.remove(&id);
        if self.target.as_ref().is_some_and(|t| t.id == id) {
            self.target = None;
        }
        let secs = span.as_secs();
        let long = if secs < 60 {
            format!("{secs} seconds")
        } else {
            format!("{} minutes", secs / 60)
        };
        self.note_on(
            id,
            "left",
            format!("{name} is left alone for {long}: {why}"),
        );
    }
}

/// How many of the attacks answered at `answered` have had their time to bring word and
/// brought none, each counted only once the one counted before it had had its own.
fn blank_attacks(answered: &[Duration], now: Duration, settle: Duration) -> usize {
    let mut free = Duration::ZERO;
    let mut count = 0;
    for &a in answered {
        if a >= free && now >= a + settle {
            count += 1;
            free = a + settle;
        }
    }
    count
}

/// The monster a fight event names, and whether it is word that an attack reached it: a hit, an
/// evade, a resist, a debuff landed or a kill.
fn heard_of(e: &CombatEvent) -> (Option<u32>, bool) {
    match e {
        CombatEvent::Damage {
            side: Side::Dealt,
            other: Some(id),
            ..
        }
        | CombatEvent::Evaded {
            side: Side::Dealt,
            other: Some(id),
            ..
        }
        | CombatEvent::Resisted {
            side: Side::Dealt,
            other: Some(id),
            ..
        }
        | CombatEvent::Landed {
            other: Some(id), ..
        }
        | CombatEvent::Kill { id, .. } => (Some(*id), true),
        CombatEvent::Damage {
            other: Some(id), ..
        }
        | CombatEvent::Evaded {
            other: Some(id), ..
        }
        | CombatEvent::Resisted {
            other: Some(id), ..
        }
        | CombatEvent::Health { id, .. } => (Some(*id), false),
        _ => (None, false),
    }
}

/// The corpses of the character's own kills about.
fn own_corpses(w: &Observation) -> BTreeSet<u32> {
    w.inventory
        .as_ref()
        .map(|i| {
            i.containers
                .iter()
                .filter(|c| c.source == crate::inventory::Source::Own)
                .map(|c| c.id)
                .collect()
        })
        .unwrap_or_default()
}

/// Whether a monster now at `now` has moved from `then`.
fn moved(now: Option<Place>, then: Option<Place>) -> bool {
    match (now, then) {
        (Some(a), Some(b)) => {
            let (dx, dy) = (a.x - b.x, a.y - b.y);
            a.cell != b.cell || dx * dx + dy * dy > 0.05 * 0.05
        }
        _ => false,
    }
}

impl State {
    /// The last spell was cast too short a while ago for one at `target`.
    fn spell_too_soon(&self, target: u32, now: Duration) -> bool {
        self.last_spell.is_some_and(|(at, on)| {
            let gap = if on == target {
                self.settings.spell_delay
            } else {
                self.settings.spell_delay.min(SPELL_ON_NEW_TARGET)
            };
            now.saturating_sub(at) < gap
        })
    }

    /// Since when the character has stood in a fighting stance with nothing going on.
    fn watch_idle(&mut self, world: &Observation, now: Duration) {
        let Some(c) = world.character.as_deref() else {
            self.idle = None;
            return;
        };
        if c.stance == Stance::Peace {
            self.peace_tries = 0;
        }
        let still = c.stance != Stance::Peace
            && self.target.is_none()
            && self.put_back.is_none()
            && self.corpse_wait.is_none()
            && !c.busy
            && !c.fighting
            && !world.threat.pressing()
            && !world.threat.struck()
            && world.buff_run.is_none();
        if !still {
            self.idle = None;
        } else if self.idle.is_none_or(|(stance, _)| stance != c.stance) {
            self.idle = Some((c.stance, now));
        }
    }

    /// Peace Mode When Idle has its turn now.
    fn peace_due(&self, now: Duration) -> bool {
        self.settings.peace_when_idle
            && now >= self.peace_next
            && self
                .idle
                .is_some_and(|(_, since)| now.saturating_sub(since) >= IDLE_BEFORE_PEACE)
    }

    /// To peace for being idle, trying again more slowly each time it doesn't take.
    fn idle_peace<C: From<Command>>(&mut self, now: Duration) -> Action<C> {
        self.peace_tries = self.peace_tries.saturating_add(1);
        let doublings = (self.peace_tries / 4).min(5);
        self.peace_next = now + (PEACE_AGAIN * 2u32.pow(doublings)).min(PEACE_AGAIN_MOST);
        act(
            ActionKind::Mode,
            AutoDomain::Combat,
            Command::Fight(false),
            "to peace, with nothing to fight",
        )
    }
}

/// Into the stance of what is held: from another fighting stance by way of peace, as asking
/// for combat while already in one changes nothing.
fn ready<C: From<Command>>(s: &mut State, c: Option<&Character>, what: &str) -> Action<C> {
    if c.is_some_and(|c| c.stance != Stance::Peace) {
        s.sent = Some(Sent::Ready);
        s.swung = None;
        return act(
            ActionKind::Mode,
            AutoDomain::Combat,
            Command::Fight(false),
            "to peace, to change stance",
        );
    }
    s.sent = Some(Sent::Ready);
    act(ActionKind::Mode, AutoDomain::Combat, Command::Ready, what)
}

/// Put the shield `id` back on.
fn wield_off_hand<C: From<Command>>(s: &mut State, id: u32, name: &str) -> Action<C> {
    s.sent = Some(Sent::Wield { id, back: false });
    s.say(format!("Putting the {name} back on."), false);
    act(
        ActionKind::Use,
        AutoDomain::Combat,
        Command::Wield(id),
        &format!("putting the {name} back on"),
    )
    .yielding()
}

/// `id` seems gone from the server: passed over until it moves or the server says anything of it.
fn ghost(s: &mut State, id: u32, m: Option<&Monster>) {
    s.ghosts.insert(id, m.and_then(|m| m.place));
    if s.target.as_ref().is_some_and(|t| t.id == id) {
        s.target = None;
    }
    if s.stall.is_some_and(|(sid, ..)| sid == id) {
        s.stall = None;
    }
    if s.swung == Some(id) {
        s.swung = None;
    }
    let name = m.map_or("A monster", |m| m.name.as_str());
    s.note_on(id, "ghost", format!(
        "{name} seems to be gone from the server, so it is passed over until it moves or the server says anything of it."
    ));
}

/// The stall ladder, when attacks at `m` bring no hit, miss or kill: the attack sent again, the
/// monster chosen again, peace and back, then the weapon put away and taken up again, and after
/// that a rest while the fight goes on. A still and silent target is found to be a ghost after
/// the first step.
fn stall_step<C: From<Command>>(
    s: &mut State,
    m: &Monster,
    t: &Target,
    held: Option<&Weapon>,
    c: Option<&Character>,
    now: Duration,
) -> Option<Step<C>> {
    let since = |at: Duration| now.saturating_sub(at);
    let step = match s.stall {
        None => {
            let due = t.attacking.is_some_and(|a| since(a) >= STALL_AFTER)
                && s.stall_rest.is_none_or(|r| now >= r);
            if !due {
                return None;
            }
            1
        }
        Some((_, 1, at))
            if since(at) >= GHOST_AFTER
                && since(t.spoke) >= GHOST_QUIET
                && since(t.moved) >= GHOST_QUIET =>
        {
            ghost(s, m.id, Some(m));
            return Some(Step::Done("passed over a ghost".into()));
        }
        Some((_, n, at)) if since(at) >= STALL_STEP => n + 1,
        Some(_) => return None,
    };
    let name = m.name.clone();
    let cancel = |s: &mut State, what: &str| {
        s.sent = Some(Sent::Cancel);
        s.swung = None;
        Some(Step::Act(act(
            ActionKind::Attack,
            AutoDomain::Combat,
            Command::CancelAttack,
            what,
        )))
    };
    let held = held.filter(|w| w.arm != Arm::Caster).zip(c);
    s.stall = Some((m.id, step, now));
    match step {
        1 => {
            s.note_on(
                m.id,
                "stall1",
                format!(
                    "No blow landed on {name} for {} seconds, so the attack is sent again.",
                    STALL_AFTER.as_secs()
                ),
            );
            cancel(s, "cancelling the attack to send it again")
        }
        2 => {
            s.note_on(
                m.id,
                "stall2",
                format!("Still no blow landed on {name}, so it is chosen again."),
            );
            s.target = None;
            cancel(s, "cancelling the attack to choose the monster again")
        }
        3 => {
            s.note_on(
                m.id,
                "stall3",
                format!("Still no blow landed on {name}, so the fight goes to peace and back."),
            );
            s.sent = Some(Sent::Ready);
            s.swung = None;
            Some(Step::Act(act(
                ActionKind::Mode,
                AutoDomain::Combat,
                Command::Fight(false),
                "to peace and back, as no blow lands",
            )))
        }
        4 if held.is_some() => {
            let (w, c) = held?;
            s.note_on(
                m.id,
                "stall4",
                format!(
                    "Still no blow landed on {name}, so the {} is put away and taken up again.",
                    w.name
                ),
            );
            s.sent = Some(Sent::Stow(w.id));
            s.swung = None;
            Some(Step::Act(
                act(
                    ActionKind::Use,
                    AutoDomain::Combat,
                    Command::Take {
                        item: w.id,
                        container: c.id,
                    },
                    &format!("putting the {} away to take it up again", w.name),
                )
                .yielding(),
            ))
        }
        _ => {
            s.note_on(m.id, "stall5", format!(
                "Nothing got a blow onto {name}, so the fight goes on and tries again in {} seconds.",
                STALL_REST.as_secs()
            ));
            s.stall = None;
            s.stall_rest = Some(now + STALL_REST);
            None
        }
    }
}

/// Turns the character to `to` to face `m`.
fn turn<C: From<Command>>(s: &mut State, m: &Monster, to: f32) -> Step<C> {
    s.sent = Some(Sent::Face);
    s.say(format!("Turning to face {}.", m.name), false);
    Step::Act(act(
        ActionKind::Move,
        AutoDomain::Combat,
        Command::Face(to),
        &format!("turning to face {}", m.name),
    ))
}

fn act<C: From<Command>>(
    kind: ActionKind,
    domain: AutoDomain,
    c: Command,
    what: &str,
) -> Action<C> {
    Action::command(kind, Some(domain), C::from(c), what)
}

/// Fighting by the monster rules.
#[derive(Debug)]
pub struct AutoCombat {
    s: Shared,
}

impl<C: From<Command>> Activity<C> for AutoCombat {
    fn id(&self) -> &str {
        "auto-combat"
    }

    fn name(&self) -> &str {
        "Auto-Combat"
    }

    fn priority(&self) -> Priority {
        Priority::Combat
    }

    fn gives_way_to_heals(&self) -> bool {
        true
    }

    fn feature(&self) -> Option<BotFeature> {
        Some(BotFeature::Combat)
    }

    fn monster_range(&self) -> Option<f32> {
        Some(self.s.borrow().settings.range)
    }

    // The death wait runs only with Auto-Loot on.
    fn follow(&mut self, running: &dyn Fn(BotFeature) -> bool) {
        self.s.borrow_mut().deaths.loot_on = running(BotFeature::Loot);
    }

    fn signals(&self) -> &[Signal] {
        &[Signal::TargetHealth, Signal::Experience, Signal::Moved]
    }

    fn see(&mut self, view: &View<'_>) {
        let mut s = self.s.borrow_mut();
        s.read(view.world, view.now);
        s.watch_idle(view.world, view.now);
    }

    // Peace Mode When Idle goes beside the turn, so a walk or a pick up under way goes on.
    fn background(&mut self, view: &View<'_>) -> Option<Action<C>> {
        let now = view.now;
        let mut s = self.s.borrow_mut();
        s.peace_due(now).then(|| s.idle_peace(now))
    }

    // One not sent is no try that didn't take.
    fn background_answered(&mut self, answer: &Answer, _view: &View<'_>) {
        if matches!(answer, Answer::Refused(_)) {
            self.s.borrow_mut().peace_tries = 0;
        }
    }

    // The server said it is out of reach: no fight for the others until it comes nearer, or
    // until it hits the character close by and is fought after all.
    fn out_of_reach(&self, m: &Monster) -> bool {
        let s = self.s.borrow();
        s.reach
            .get(&m.id)
            .is_some_and(|(d, _)| m.distance > d - REACH_NEARER)
            && !s.attacking_you(m)
    }

    // A caster's or an archer's walk round to a monster stops once it is in sight within casting
    // or shooting range; a melee walk goes on to the monster.
    fn lets_go(&mut self, view: &View<'_>) -> bool {
        let s = self.s.borrow();
        let Some(Sent::Approach(id)) = s.sent else {
            return false;
        };
        let Some(f) = view.world.field.as_ref() else {
            return false;
        };
        let at_range = f
            .held()
            .is_some_and(|w| matches!(w.arm, Arm::Caster | Arm::Missile | Arm::Thrown));
        at_range
            && f.monster(id)
                .is_some_and(|m| m.in_sight == Some(true) && m.distance <= s.settings.range)
    }

    fn want(&mut self, view: &View<'_>) -> Option<Want> {
        let now = view.now;
        let mut s = self.s.borrow_mut();
        let field = view.world.field.clone()?;
        if let Some(until) = s.recovering {
            let health = view
                .world
                .character
                .as_ref()
                .map_or(1.0, |c| share(c.health));
            if health < s.settings.resume_at && now < until {
                s.say("Waiting to recover before fighting again.".into(), true);
                return None;
            }
            s.recovering = None;
        }
        // Where the monster being fought is, for the moment's grace out of sight or view.
        if let Some(t) = s.target.as_mut() {
            match field.monster(t.id) {
                None => {
                    t.missing.get_or_insert(now);
                }
                Some(m) => {
                    t.missing = None;
                    if m.seen() {
                        t.unseen = None;
                    } else {
                        t.unseen.get_or_insert(now);
                    }
                }
            }
        }
        if let Some(t) = s.target.clone() {
            if t.missing.is_some_and(|m| now.saturating_sub(m) < GRACE) && !s.dead.contains(&t.id) {
                return Some(Want::because(format!(
                    "{} is out of view a moment.",
                    t.name
                )));
            }
        }
        // The kill's corpse is waited for before anything moves on (DeathWaitHolds). Once it
        // comes Auto-Loot has the turn ahead of travel, so the wait ends there.
        if let Some((name, about, until)) = s.corpse_wait.clone() {
            if own_corpses(view.world).iter().any(|c| !about.contains(c)) {
                s.deaths.corpse(&name, now);
                s.corpse_wait = None;
            } else if now >= until {
                s.deaths.none_came(&name);
                s.corpse_wait = None;
            }
        }
        let chosen = s.choose(&field);
        s.say_passed_over(&field, chosen.as_ref().map(|(m, _)| m.id));
        let Some((m, p)) = chosen else {
            // With nothing to fight, the fight's own off hand stands again.
            s.rule_off_hand = None;
            s.rule_off_item = None;
            if let Some((name, ..)) = &s.corpse_wait {
                return Some(Want::because(format!("Waiting for the corpse of {name}.")));
            }
            if s.put_back.is_some() {
                return Some(Want::because("Taking up the weapon put away to debuff."));
            }
            if s.off_back_due(&field).is_some() {
                return Some(Want::because("Putting the shield back on."));
            }
            let shown_kill = s
                .killed_at
                .is_some_and(|t| now.saturating_sub(t) < Duration::from_secs(3));
            s.target = None;
            if !shown_kill {
                let d = if field.monsters.is_empty() {
                    "No monsters in sight.".to_owned()
                } else {
                    "No monster in range to fight.".to_owned()
                };
                s.say(d, false);
            }
            return None;
        };
        // A launcher with nothing to shoot is no fight: said, and nothing sent.
        let c = view.world.character.clone();
        let rule = s.settings.rules.fought_of(&m, &s.matching).into_owned();
        let damage = s.damage_for(&m, &rule, &field, c.as_deref());
        if s.weapon_for(&m, &rule, &field, damage).is_none() {
            if let Some(l) = field
                .held()
                .filter(|w| w.arm == Arm::Missile && w.ammo != 0)
                .filter(|w| s.ammo_for(&field, w, None).is_none())
            {
                let line = format!("There is no ammunition for the {}.", l.name);
                s.note(line.clone());
                s.say(line, true);
                s.target = None;
                return None;
            }
        }
        if s.stall.is_some_and(|(id, ..)| id != m.id) {
            s.stall = None;
        }
        // One hitting the character is fought whatever passed it over before.
        if let Some(bar) = s
            .bar_of(&m, 0.0, BOUND_MARGIN)
            .filter(|b| b.gives_way() && s.attacking_you(&m))
        {
            let line = format!(
                "{} is hitting you from {} metres away, so it is fought. It had been passed over: {}.",
                m.name,
                m.distance.round(),
                s.bar_words(bar, &m)
            );
            s.detail_on(m.id, &format!("fought {}", bar.key()), line);
            s.left.remove(&m.id);
            s.reach.remove(&m.id);
        }
        if s.target.as_ref().is_none_or(|t| t.id != m.id) {
            s.target = Some(Target {
                id: m.id,
                name: m.name.clone(),
                since: now,
                health: m.health,
                health_at: now,
                stepped: now,
                failed: 0,
                heard: now,
                spoke: now,
                moved: now,
                place: m.place,
                answered: Vec::new(),
                attacking: None,
                unseen: None,
                missing: None,
            });
        }
        Some(Want::because(format!(
            "{} is {} metres off, priority {p}.",
            m.name,
            m.distance.round()
        )))
    }

    #[allow(clippy::too_many_lines)]
    fn next(&mut self, view: &View<'_>, _budget: &mut Budget<'_>) -> Step<C> {
        let now = view.now;
        let mut s = self.s.borrow_mut();
        let Some(field) = view.world.field.clone() else {
            return Step::Working;
        };
        let c = view.world.character.clone();
        let c = c.as_deref();
        // What was just taken up shows held a moment later: until then nothing is decided on it.
        if let Some((id, since)) = s.taking_up {
            let shown = field.weapons.iter().any(|w| w.id == id && w.held)
                || field.ammo.iter().any(|a| a.id == id && a.held)
                || field.shields.iter().any(|sh| sh.id == id && sh.held);
            if !shown && now.saturating_sub(since) < WIELD_SHOWS {
                return Step::Working;
            }
            s.taking_up = None;
            if shown {
                s.wield_fails.remove(&id);
            } else {
                s.wield_failed(id, &field);
            }
        }
        // Back to the weapon put away to debuff, and the shield taken off, once nothing is left
        // to debuff with it.
        let Some(t) = s.target.clone() else {
            s.rule_off_hand = None;
            s.rule_off_item = None;
            if let Some(back) = s.put_back {
                if c.is_none_or(|c| c.items_ready) {
                    s.sent = Some(Sent::Wield {
                        id: back,
                        back: true,
                    });
                    return Step::Act(
                        act(
                            ActionKind::Use,
                            AutoDomain::Combat,
                            Command::Wield(back),
                            "taking up the weapon again",
                        )
                        .yielding(),
                    );
                }
                return Step::Working;
            }
            if let Some((id, name)) = s.off_back_due(&field) {
                if c.is_none_or(|c| c.items_ready) {
                    return Step::Act(wield_off_hand(&mut s, id, &name));
                }
                return Step::Working;
            }
            if s.corpse_wait.is_some() {
                return Step::Working;
            }
            return Step::Done("no monster to fight".into());
        };
        let Some(m) = field.monster(t.id).cloned() else {
            if t.missing.is_some_and(|m| now.saturating_sub(m) < GRACE) && !s.dead.contains(&t.id) {
                return Step::Working;
            }
            s.target = None;
            return Step::Done(format!("{} is gone", t.name));
        };
        // The server's attack runs on at the last monster swung at until it is cancelled.
        if let Some(old) = s.swung.filter(|o| *o != m.id) {
            s.swung = None;
            if !s.dead.contains(&old) {
                s.sent = Some(Sent::Cancel);
                return Step::Act(act(
                    ActionKind::Attack,
                    AutoDomain::Combat,
                    Command::CancelAttack,
                    "stopping the attack on the last monster",
                ));
            }
        }
        // A monster whose health never changes while it is fought is out of reach; a pause in
        // the fight (the player away, another activity's turn) is not time spent on it.
        if now.saturating_sub(t.stepped) > PAUSED {
            if let Some(tt) = s.target.as_mut() {
                tt.since = now;
                tt.health_at = now;
                tt.heard = now;
                tt.answered.clear();
                tt.attacking = None;
            }
            s.stall = None;
        }
        if let Some(tt) = s.target.as_mut() {
            tt.stepped = now;
            if moved(m.place, tt.place) {
                tt.place = m.place;
                tt.moved = now;
            }
        }
        let t = s.target.clone().unwrap_or(t);
        if m.health != t.health {
            if let Some(tt) = s.target.as_mut() {
                tt.health = m.health;
                tt.health_at = now;
            }
        } else if !s.settings.give_up.is_zero()
            && now.saturating_sub(t.health_at) >= s.settings.give_up
            && now.saturating_sub(t.since) >= s.settings.give_up
        {
            let secs = s.settings.give_up.as_secs();
            s.leave(
                m.id,
                &m.name,
                now,
                &format!("its health has not changed in {secs} seconds."),
            );
            return Step::Done("gave up on the monster".into());
        }
        // Attacks that went out and brought no hit, evade or resist: it can't be reached.
        let flies = field
            .held()
            .is_some_and(|w| matches!(w.arm, Arm::Caster | Arm::Missile | Arm::Thrown));
        let needed = if flies {
            s.settings.tries.max(1) as usize
        } else {
            BLANK_SWINGS
        };
        if blank_attacks(&t.answered, now, s.settings.attack_settle) >= needed
            && t.attacking
                .is_some_and(|a| now.saturating_sub(a) >= UNREACHED_FOR)
            && !s.hurting(m.id, now)
        {
            let leave = s.settings.leave_unreached;
            s.leave_for(
                m.id,
                &m.name,
                now,
                leave,
                "nothing sent at it hit it, missed it or was resisted.",
            );
            s.unreached.insert(m.id, now + LEAVE_FOR);
            return Step::Done("the monster can't be reached".into());
        }
        // A monster behind a wall is walked round to until it is in sight: a bolt or an arrow
        // would hit the wall.
        if let (Some(false), Some(place), false) = (m.in_sight, m.place, s.attacking_you(&m)) {
            s.sent = Some(Sent::Approach(m.id));
            s.say(format!("Going round to {}, out of sight.", m.name), false);
            return Step::Act(act(
                ActionKind::Move,
                AutoDomain::Nav,
                Command::Walk {
                    to: place,
                    within: APPROACH,
                },
                &format!("going round to {}", m.name),
            ));
        }
        let rule = s.settings.rules.fought_of(&m, &s.matching).into_owned();
        s.rule_off_hand = rule.off_hand;
        s.rule_off_item = rule
            .off_hand_item
            .as_deref()
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .map(str::to_owned);
        // A monster a drain could open on is appraised once for its most health, so the drain
        // can be weighed against a bolt.
        let casting = field.held().is_some_and(|w| w.arm == Arm::Caster) || rule.style.casts();
        if casting && rule.attack && s.wants_size(&m, &field, c) {
            s.sized.insert(m.id);
            s.sent = Some(Sent::Appraise(m.id));
            return Step::Act(
                Action::command(
                    ActionKind::Use,
                    None,
                    C::from(Command::Appraise(m.id)),
                    format!("assessing {}", m.name),
                )
                .routine(),
            );
        }
        // A listed weapon whose damage is not known yet is appraised once, so the table can
        // choose among them.
        if (rule.damage.is_none() || rule.weapon == WeaponChoice::Auto)
            && DamageType::ELEMENTS
                .iter()
                .any(|t| s.table.share(&m, *t).is_some())
        {
            let unread = s
                .listed(&field)
                .find(|w| w.damage == 0 && !s.appraised.contains(&w.id))
                .map(|w| (w.id, w.name.clone()));
            if let Some((id, name)) = unread {
                s.appraised.insert(id);
                s.sent = Some(Sent::Appraise(id));
                s.say(format!("Reading the damage of the {name}."), false);
                return Step::Act(
                    Action::command(
                        ActionKind::Use,
                        None,
                        C::from(Command::Appraise(id)),
                        format!("reading the damage of the {name}"),
                    )
                    .routine(),
                );
            }
        }
        // A weapon the rule names that can't be used is said once.
        if let WeaponChoice::Named(n) = &rule.weapon {
            if let Some(w) = field
                .weapons
                .iter()
                .find(|w| w.name.eq_ignore_ascii_case(n.trim()))
            {
                if let Some(why) = &w.unmet {
                    s.note_on(
                        w.id,
                        "unmet",
                        format!("The {} is not taken up: {why}", w.name),
                    );
                }
            }
        }
        let damage = s.damage_for(&m, &rule, &field, c);
        let weapon = s.weapon_for(&m, &rule, &field, damage).cloned();
        // Debuffs first, from a caster.
        let due = s.debuffs_due(&m, &rule, &field, c, now, damage);
        // Debuffs wait for mana only on a monster the rule says only to debuff; any other is
        // fought without them meanwhile.
        let short = due
            .first()
            .is_some_and(|(_, sp)| c.is_some_and(|c| c.spends_reserve(sp.mana)));
        if short {
            if !rule.attack {
                s.say(format!("Waiting for mana to debuff {}.", m.name), true);
                return Step::Working;
            }
            s.note("Mana ran short for a debuff, so the monster is fought without it.".into());
        }
        // The monster's own debuffs, else with the pass on another's first.
        let own = due
            .first()
            .filter(|_| !short)
            .map(|(d, sp)| (m.clone(), *d, sp.clone()));
        let pass = || s.debuff_pass(m.id, &field, c, now);
        let pick = own.or_else(|| if rule.attack { pass() } else { None });
        if let Some((dm, d, sp)) = pick {
            match s.caster(&field).cloned() {
                Some(caster) if !caster.held => {
                    if c.is_some_and(|c| !c.items_ready) {
                        return Step::Working;
                    }
                    if let Some(step) = s.clear_off_hand(&caster, &field, c) {
                        return step;
                    }
                    if s.put_back.is_none() {
                        s.put_back = field.held().filter(|w| w.arm != Arm::Caster).map(|w| w.id);
                    }
                    s.say(
                        format!("Taking up the {} to debuff {}.", caster.name, dm.name),
                        false,
                    );
                    s.sent = Some(Sent::Wield {
                        id: caster.id,
                        back: false,
                    });
                    return Step::Act(
                        act(
                            ActionKind::Use,
                            AutoDomain::Combat,
                            Command::Wield(caster.id),
                            &format!("taking up the {} to debuff", caster.name),
                        )
                        .yielding(),
                    );
                }
                Some(_) => {
                    if c.is_some_and(|c| c.stance != Stance::Magic) {
                        return Step::Act(ready(&mut s, c, "into the magic stance"));
                    }
                    if s.spell_too_soon(dm.id, now) {
                        return Step::Working;
                    }
                    s.last_spell = Some((now, dm.id));
                    s.say(format!("Casting {} on {}.", sp.name, dm.name), false);
                    s.sent = Some(Sent::Debuff {
                        target: dm.id,
                        spell: sp.id,
                        debuff: d,
                        lasts: sp.duration,
                    });
                    s.last_debuff = Some((dm.id, d));
                    return Step::Act(act(
                        ActionKind::Cast,
                        AutoDomain::Combat,
                        Command::Cast {
                            spell: sp.id,
                            target: Some(dm.id),
                        },
                        &format!("casting {} on {}", sp.name, dm.name),
                    ));
                }
                None => {
                    let names: Vec<&str> = if dm.id == m.id {
                        due.iter().map(|(d, _)| d.name()).collect()
                    } else {
                        vec![d.name()]
                    };
                    s.note(format!(
                        "No caster is carried, so {} is not cast.",
                        and_list(&names)
                    ));
                }
            }
        }
        // A combat pet, once the debuffs are cast.
        if let Some(step) = pets::step(&mut s, &field, &m, c, now) {
            return step;
        }
        if !rule.attack {
            if (!due.is_empty() && !short) || s.retrying(m.id, &rule) {
                s.say(format!("Waiting to debuff {} again.", m.name), false);
                return Step::Working;
            }
            s.leave(
                m.id,
                &m.name,
                now,
                "its rule says only to debuff it, and it is debuffed.",
            );
            return Step::Done("debuffed".into());
        }
        let held = field.held().cloned();
        // The weapon this rule fights with, taken up (the one put away to debuff comes first);
        // one just swapped away from on this monster is not swapped straight back to.
        let back = s
            .put_back
            .and_then(|id| field.weapons.iter().find(|w| w.id == id).cloned())
            .filter(|_| rule.weapon == WeaponChoice::Default && !rule.style.casts());
        let swapped_back = |w: &Weapon| {
            s.swapped.is_some_and(|(from, on, at)| {
                from == w.id && on == m.id && now.saturating_sub(at) < SWAP_DWELL
            })
        };
        let want = back
            .clone()
            .or_else(|| {
                weapon.filter(|w| {
                    !swapped_back(w)
                        || held
                            .as_ref()
                            .is_none_or(|h| h.arm == Arm::Caster || !s.usable(h, &field))
                })
            })
            .filter(|w| {
                held.as_ref()
                    .is_none_or(|h| !s.finishes_with(h, w, &m, &field))
            });
        if let Some(w) = want.as_ref().filter(|w| !w.held) {
            if c.is_some_and(|c| !c.items_ready) {
                return Step::Working;
            }
            if let Some(step) = s.clear_off_hand(w, &field, c) {
                return step;
            }
            let back = s.put_back == Some(w.id);
            if !back {
                if let Some(h) = held.as_ref().filter(|h| h.arm != Arm::Caster) {
                    s.swapped = Some((h.id, m.id, now));
                }
            }
            s.say(format!("Taking up the {} for {}.", w.name, m.name), false);
            s.sent = Some(Sent::Wield { id: w.id, back });
            return Step::Act(
                act(
                    ActionKind::Use,
                    AutoDomain::Combat,
                    Command::Wield(w.id),
                    &format!("taking up the {}", w.name),
                )
                .yielding(),
            );
        }
        // A launcher shoots only the ammunition of its own type: the fitting stack goes on first,
        // and one that gets through clearly better takes the place of the one ready.
        if let Some(l) = held
            .as_ref()
            .filter(|w| w.arm == Arm::Missile && w.ammo != 0)
        {
            let ready = field
                .ammo
                .iter()
                .find(|a| a.held && a.kind == l.ammo && a.count > 0);
            let take = match ready {
                Some(r) => s
                    .ammo_better(&field, l, &m, &rule, r, now)
                    .map(|a| (a.clone(), true)),
                None => {
                    let Some(a) = s.ammo_against(&field, l, &m, &rule, damage).cloned() else {
                        let line = format!("There is no ammunition for the {}.", l.name);
                        s.note(line.clone());
                        s.say(line, true);
                        s.target = None;
                        return Step::Done("no ammunition".into());
                    };
                    Some((a, false))
                }
            };
            if let Some((a, change)) = take {
                if c.is_some_and(|c| !c.items_ready) {
                    return Step::Working;
                }
                let line = if change {
                    s.ammo_swapped.insert(l.id, now);
                    format!("Changing to the {} for {}.", a.name, m.name)
                } else {
                    format!("Readying the {} for the {}.", a.name, l.name)
                };
                s.say(line, false);
                s.sent = Some(Sent::Wield {
                    id: a.id,
                    back: false,
                });
                return Step::Act(
                    act(
                        ActionKind::Use,
                        AutoDomain::Combat,
                        Command::Wield(a.id),
                        &format!("readying the {}", a.name),
                    )
                    .yielding(),
                );
            }
        }
        let stance_ok = c.is_none_or(|c| match held.as_ref().map(|w| w.arm) {
            Some(Arm::Caster) => c.stance == Stance::Magic,
            Some(Arm::Missile | Arm::Thrown) => c.stance == Stance::Missile,
            _ => c.stance == Stance::Melee,
        });
        if !stance_ok {
            return Step::Act(ready(&mut s, c, "into the combat stance"));
        }
        // A monster to pull away: tagged, then run from until it has followed far enough.
        if let Some(step) = kite::step(&mut s, &m, &rule, view.world.position, now) {
            return step;
        }
        if held.as_ref().is_some_and(|w| w.arm == Arm::Caster) {
            let here = view.world.position;
            let Some(plan) = s.choose_attack(&m, &rule, &field, c, here, damage) else {
                s.leave(
                    m.id,
                    &m.name,
                    now,
                    "no attack spell you know is castable now.",
                );
                return Step::Done("no spell".into());
            };
            let sp = plan.spell;
            // The mana kept for Stamina to Mana is not spent on an attack.
            if plan.reserve {
                s.say(format!("Waiting for mana to cast {}.", sp.name), true);
                return Step::Working;
            }
            if matches!(sp.kind, SpellKind::Attack(Shape::Wall, _)) {
                match s.wall_aim(&m, here, view.world.heading, now) {
                    Aimed::Ready => {}
                    Aimed::Wait => return Step::Working,
                    Aimed::Turn(to) => return turn(&mut s, &m, to),
                }
            } else {
                s.wall_turn = None;
            }
            if sp.kind == SpellKind::Drain(Vital::Health) && s.drain_said != Some(sp.id) {
                s.drain_said = Some(sp.id);
                s.details
                    .push(format!("{} is the drain for this fight.", sp.name));
            }
            if s.spell_too_soon(m.id, now) {
                return Step::Working;
            }
            s.last_spell = Some((now, m.id));
            s.say(format!("Casting {} at {}.", sp.name, m.name), false);
            s.sent = Some(Sent::Bolt {
                target: m.id,
                spell: sp.id,
            });
            s.attack_sent = Some(now);
            s.last_debuff = None;
            if let Some(tt) = s.target.as_mut() {
                tt.attacking.get_or_insert(now);
            }
            return Step::Act(act(
                ActionKind::Cast,
                AutoDomain::Combat,
                Command::Cast {
                    spell: sp.id,
                    target: Some(m.id),
                },
                &format!("casting {} at {}", sp.name, m.name),
            ));
        }
        // The off hand the rule names goes on beside a one-handed weapon.
        if let Some(step) = s.off_item_step(&field, c) {
            return step;
        }
        // The shield taken off goes back on beside a one-handed weapon.
        if let Some((id, name)) = s.off_back_due(&field) {
            if c.is_none_or(|c| c.items_ready) {
                return Step::Act(wield_off_hand(&mut s, id, &name));
            }
        }
        if held
            .as_ref()
            .is_some_and(|w| matches!(w.arm, Arm::Missile | Arm::Thrown))
        {
            match s.back_aim(&m, view.world.position, view.world.heading, now) {
                Aimed::Ready => {}
                Aimed::Wait => return Step::Working,
                Aimed::Turn(to) => return turn(&mut s, &m, to),
            }
        }
        if let Some(step) = stall_step(&mut s, &m, &t, held.as_ref(), c, now) {
            return step;
        }
        let (height, mode, strength) = s.blow(m.id, &rule, held.as_ref(), c, now);
        let roll = s.dice.roll();
        let power = strength.percent(mode, roll);
        let with = held
            .as_ref()
            .map_or_else(|| "bare hands".to_owned(), |w| format!("the {}", w.name));
        s.say(
            format!(
                "Fighting {} ({} metres) with {with}.",
                m.name,
                m.distance.round()
            ),
            false,
        );
        s.sent = Some(Sent::Attack(m.id));
        s.attack_sent = Some(now);
        s.swung = Some(m.id);
        s.last_debuff = None;
        if let Some(tt) = s.target.as_mut() {
            tt.attacking.get_or_insert(now);
        }
        Step::Act(act(
            ActionKind::Attack,
            AutoDomain::Combat,
            Command::Attack {
                target: m.id,
                height,
                power: f32::from(power) / 100.0,
            },
            &format!("attacking {} {} at {power} percent", m.name, height.key()),
        ))
    }

    fn answered(&mut self, answer: &Answer, view: &View<'_>) -> After {
        let now = view.now;
        let mut s = self.s.borrow_mut();
        let sent = s.sent.take();
        // It goes again once the player or the activity it gave way to is done.
        if answer.gave_way() {
            return After::More;
        }
        let field = view.world.field.clone().unwrap_or_default();
        // The time an attack spent in flight before its answer is the server running the
        // character in: not time the monster went unhurt. Silence (no answer at all) still is.
        if let Some(at) = s.attack_sent.take() {
            if matches!(sent, Some(Sent::Attack(_) | Sent::Bolt { .. }))
                && *answer != Answer::TimedOut
            {
                let flight = now.saturating_sub(at).saturating_sub(SWING_ANSWER);
                if let Some(t) = s.target.as_mut().filter(|_| !flight.is_zero()) {
                    if let Some(a) = t.attacking.as_mut().filter(|a| **a <= at) {
                        *a += flight;
                    }
                }
                if let Some((id, n, step_at)) =
                    s.stall.filter(|(_, _, st)| *st <= at && !flight.is_zero())
                {
                    s.stall = Some((id, n, step_at + flight));
                }
            }
        }
        match (sent, answer) {
            (Some(Sent::Wield { id, back }), Answer::Done) => {
                if back {
                    s.put_back = None;
                }
                s.taking_up = Some((id, now));
                After::More
            }
            // Too busy says nothing of the weapon; a refusal or no answer is a failed try.
            (Some(Sent::Wield { id, .. }), Answer::Failed(_) | Answer::TimedOut)
                if !answer.is_soft() || *answer == Answer::TimedOut =>
            {
                s.wield_failed(id, &field);
                After::More
            }
            (
                Some(Sent::Debuff {
                    target,
                    spell,
                    debuff,
                    lasts,
                }),
                Answer::Done,
            ) => {
                let lasts = lasts
                    .or_else(|| {
                        field
                            .spells
                            .iter()
                            .find(|sp| sp.id == spell)
                            .and_then(|sp| sp.duration)
                    })
                    .unwrap_or(DEBUFF_LASTS);
                // Renewed a little before it runs out, so no gap opens.
                let lead = (lasts / 5).min(DEBUFF_LEAD);
                s.debuffed
                    .entry(target)
                    .or_default()
                    .insert(debuff, now + lasts - lead);
                s.passed.insert((target, debuff));
                s.retry.remove(&(target, debuff));
                After::More
            }
            (
                Some(Sent::Debuff {
                    target,
                    spell,
                    debuff,
                    ..
                }),
                Answer::Failed(_) | Answer::TimedOut,
            ) => {
                s.last_debuff = None;
                if answer.code() == Some(NO_COMPONENTS) {
                    s.no_components.insert(spell, now + NO_COMPONENTS_FOR);
                }
                if answer.is_soft() || answer.code() == Some(NO_COMPONENTS) {
                    s.debuffed
                        .entry(target)
                        .or_default()
                        .insert(debuff, now + DEBUFF_RETRY);
                    s.retry.insert((target, debuff));
                } else {
                    s.debuff_missed(target, debuff, now);
                }
                After::More
            }
            (Some(sent @ (Sent::Attack(id) | Sent::Bolt { target: id, .. })), Answer::Done) => {
                if matches!(sent, Sent::Bolt { .. }) {
                    s.dealt.entry(id).or_default().1 += 1;
                }
                if let Some(t) = s.target.as_mut().filter(|t| t.id == id) {
                    t.failed = 0;
                    t.answered.push(now);
                }
                After::More
            }
            // The server says the monster is out of reach: passed over until it comes nearer.
            (Some(Sent::Attack(id) | Sent::Bolt { target: id, .. }), Answer::Failed(_))
                if answer.code() == Some(OUT_OF_RANGE) =>
            {
                let (name, metres) = field
                    .monster(id)
                    .map_or((String::new(), 0.0), |m| (m.name.clone(), m.distance));
                s.reach.insert(id, (metres, now + REACH_FOR));
                if s.target.as_ref().is_some_and(|t| t.id == id) {
                    s.target = None;
                }
                s.note_on(
                    id,
                    "reach",
                    format!(
                        "{name} is out of reach of the attack, so it waits until it comes nearer."
                    ),
                );
                After::Done("out of reach".into())
            }
            // The server does not know the monster: a ghost of the client's.
            (Some(Sent::Attack(id) | Sent::Bolt { target: id, .. }), Answer::Failed(_))
                if answer.code() == Some(NOT_ACQUIRED) =>
            {
                let m = field.monster(id).cloned();
                ghost(&mut s, id, m.as_ref());
                After::Done("the server does not know the monster".into())
            }
            // A fizzle, a busy character or no answer in time says nothing of the monster.
            (Some(Sent::Attack(_) | Sent::Bolt { .. }), _) if answer.is_soft() => After::More,
            (Some(Sent::Bolt { spell, .. }), Answer::Failed(_))
                if answer.code() == Some(NO_COMPONENTS) =>
            {
                // A lower level goes next.
                s.no_components.insert(spell, now + NO_COMPONENTS_FOR);
                if let Some(sp) = field.spells.iter().find(|sp| sp.id == spell) {
                    let line = format!(
                        "{} is short of components, so a lower level is cast for 10 minutes.",
                        sp.name
                    );
                    s.note(line);
                }
                After::More
            }
            (Some(Sent::Attack(id) | Sent::Bolt { target: id, .. }), Answer::Failed(why)) => {
                s.missed(id, now, &format!("attacks keep failing ({why})."));
                After::More
            }
            (Some(sent @ (Sent::Summon(_) | Sent::Refill(_))), _)
                if !matches!(answer, Answer::Refused(_)) =>
            {
                s.summon_answered(&sent, *answer == Answer::Done, now);
                After::More
            }
            (Some(Sent::Approach(_)), Answer::Failed(why)) if why == LET_GO => After::More,
            (Some(Sent::Approach(id)), Answer::Failed(why)) => {
                s.missed(id, now, &format!("no way round to it was found ({why})."));
                After::More
            }
            (Some(Sent::Approach(id)), Answer::TimedOut) => {
                s.missed(id, now, "it could not be reached.");
                After::More
            }
            (_, Answer::Refused(why)) => {
                s.say(format!("Held: {why}"), true);
                After::Failed(why.clone())
            }
            _ => After::More,
        }
    }

    fn reset(&mut self) {
        let mut s = self.s.borrow_mut();
        s.sent = None;
        s.target = None;
        s.idle = None;
        s.peace_tries = 0;
    }

    fn take_notes(&mut self) -> Vec<String> {
        let mut s = self.s.borrow_mut();
        let mut fresh = std::mem::take(&mut s.fresh);
        fresh.append(&mut s.kill_lines);
        fresh
    }

    fn take_details(&mut self) -> Vec<String> {
        std::mem::take(&mut self.s.borrow_mut().details)
    }

    fn report(&self) -> Report {
        let s = self.s.borrow();
        let mut doing = s.doing.clone();
        if s.kills > 0 {
            let k = if s.kills == 1 {
                "1 kill so far.".to_owned()
            } else {
                format!("{} kills so far.", s.kills)
            };
            doing = Some(doing.map_or(k.clone(), |d| format!("{d} {k}")));
        }
        Report {
            settings: Some(s.settings.line()),
            doing,
            warning: s.warning,
            notes: s.notes.iter().rev().take(4).rev().cloned().collect(),
            ..Report::default()
        }
    }
}

fn share((cur, most): (u32, u32)) -> f32 {
    if most == 0 {
        1.0
    } else {
        #[allow(clippy::cast_precision_loss)]
        let f = cur as f32 / most as f32;
        f
    }
}

/// Stepping back when health falls fast, so Auto-Heal and Auto-Buff can do their work.
#[derive(Debug)]
pub struct StayAlive {
    s: Shared,
}

impl StayAlive {
    /// Where to step back to: the last calm place, else away from the monsters near.
    fn retreat_to(s: &State, here: Place, field: &Field) -> Place {
        if let Some(calm) = s
            .calm
            .filter(|p| p.cell == here.cell || p.cell >> 16 == here.cell >> 16)
        {
            return calm;
        }
        let near: Vec<&Place> = field
            .monsters
            .iter()
            .filter(|m| m.distance <= CALM)
            .filter_map(|m| m.place.as_ref())
            .collect();
        #[allow(clippy::cast_precision_loss)]
        let n = near.len().max(1) as f32;
        let (cx, cy) = near
            .iter()
            .fold((0.0, 0.0), |(x, y), p| (x + p.x / n, y + p.y / n));
        let (mut dx, mut dy) = if near.is_empty() {
            (0.0, -1.0)
        } else {
            (here.x - cx, here.y - cy)
        };
        let len = (dx * dx + dy * dy).sqrt().max(0.001);
        dx /= len;
        dy /= len;
        Place {
            x: (here.x + dx * s.settings.retreat_metres).clamp(1.0, 191.0),
            y: (here.y + dy * s.settings.retreat_metres).clamp(1.0, 191.0),
            ..here
        }
    }
}

impl<C: From<Command>> Activity<C> for StayAlive {
    fn id(&self) -> &str {
        "stay-alive"
    }

    fn name(&self) -> &str {
        "Stay alive"
    }

    fn priority(&self) -> Priority {
        Priority::Safety
    }

    // Its step back is to let the character recover.
    fn gives_way_to_heals(&self) -> bool {
        true
    }

    fn feature(&self) -> Option<BotFeature> {
        Some(BotFeature::Combat)
    }

    fn signals(&self) -> &[Signal] {
        &[Signal::Moved]
    }

    fn want(&mut self, view: &View<'_>) -> Option<Want> {
        let now = view.now;
        let mut s = self.s.borrow_mut();
        let c = view.world.character.clone()?;
        let field = view.world.field.clone().unwrap_or_default();
        // Health only: mana and stamina fall with the character's own casts and swings, and
        // are Auto-Heal's to restore.
        let h = share(c.health);
        s.vitals.push_back((now, h));
        let within = s.settings.retreat_within;
        while s
            .vitals
            .front()
            .is_some_and(|(t, _)| now.saturating_sub(*t) > within)
        {
            s.vitals.pop_front();
        }
        if let Some(here) = view.world.position {
            if field.monsters.iter().all(|m| m.distance > CALM) {
                s.calm = Some(here);
            }
        }
        if s.recovering.is_some() {
            return None;
        }
        let top = s.vitals.iter().map(|v| v.1).fold(h, f32::max);
        let fell = top - h >= s.settings.retreat_drop && h < s.settings.retreat_under;
        let fighting = field.monsters.iter().any(|m| m.distance <= CALM);
        if !fell || !fighting || view.world.position.is_none() {
            return None;
        }
        Some(Want::because(format!(
            "Health fell fast, to {} percent.",
            (h * 100.0).round()
        )))
    }

    fn next(&mut self, view: &View<'_>, _budget: &mut Budget<'_>) -> Step<C> {
        let mut s = self.s.borrow_mut();
        let Some(here) = view.world.position else {
            return Step::Done("nowhere known".into());
        };
        let field = view.world.field.clone().unwrap_or_default();
        let to = Self::retreat_to(&s, here, &field);
        s.sent = Some(Sent::Retreat);
        s.retreats += 1;
        s.target = None;
        s.recovering = Some(view.now + RECOVER_FOR);
        s.vitals.clear();
        s.say("Stepping back to recover.".into(), true);
        s.note("Your health fell fast, so the fight stepped back to let you recover.".into());
        Step::Act(
            act(
                ActionKind::Move,
                AutoDomain::Nav,
                Command::MoveTo {
                    object: None,
                    place: to,
                    range: 2.0,
                },
                "stepping back from the fight",
            )
            .with_timeout(Duration::from_secs(15)),
        )
    }

    fn answered(&mut self, answer: &Answer, _view: &View<'_>) -> After {
        let mut s = self.s.borrow_mut();
        s.sent = None;
        match answer {
            Answer::Refused(why) => After::Failed(why.clone()),
            _ => After::Done("stepped back".into()),
        }
    }
}
