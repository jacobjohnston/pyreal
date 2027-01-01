//! Auto-Combat: fights the monsters near the character by the player's monster rules while the
//! player is at the keyboard.
//!
//! Every target, kill and monster left alone is kept by object id, never by name: two monsters
//! of one name are two fights, and each death the fights' events tell ends only that one's. The
//! rule for a monster's name says its priority (-1 leaves it alone), whether to attack it or only
//! debuff it, the damage type and the weapon, and the debuffs to cast first. A rule set to pick
//! its damage type asks [`Weaknesses`]; with nothing known it takes a fixed order.

pub mod creature_type;
pub mod expression;
pub mod fletching;
pub mod kill_shot;
pub mod kite;
pub mod kitting;
pub mod pets;
pub mod power;
pub mod rules;
mod script;
pub mod swap;
mod unheard;

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::rc::Rc;
use std::time::Duration;

use pyreal_plugin_api::combat::{CombatEvent, DamageType, Height, Side};
use pyreal_plugin_api::{AutoDomain, BotFeature, LogCat};

use crate::action::{Action, ActionKind, CLIENT_REFUSED};
use crate::activity::{
    Activity, After, Answer, Priority, Report, Signal, Step, View, Want, IN_THE_AIR, LET_GO,
    NO_COMPONENTS, SKILL_TOO_LOW,
};
use crate::character::{Character, School, Stance};
use crate::clock::Budget;
use crate::command::Command;
use crate::heal::Vital;
use crate::levels::SpellLevels;
use crate::script_spells::{Kind, ScriptSpells};
use crate::weakness::choose;
use crate::world::{Observation, Place};

pub use expression::{Matching, Pattern};
pub use pets::{
    is_essence_name, is_pet_name, stats, PetCare, PetDevice, PetEntry, PetKind, PetLine, PetOut,
    PetPick, PetPress, PetRole, PetSigns, PetsNow, PET_MONSTERS, PET_RANGE, SUMMONING,
};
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
    /// For a launcher, the mask of the ammunition it would shoot ([`Field::load_launchers`]).
    pub shoots: Option<u32>,
    /// The same with the ammunition a rule's damage type may ask of it.
    pub shoots_by_rule: Option<u32>,
    /// A launcher with an elemental damage bonus read.
    pub elemental_bow: bool,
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
    /// A caster's bonus to spells of its own element (1.16 for 16 percent), where appraised.
    pub elemental: Option<f32>,
    /// A cup, plate or bowl that can be thrown but is no weapon.
    pub improvised: bool,
}

impl Weapon {
    /// The damage type mask its blows or shots strike with: a launcher's are its ammunition's.
    #[must_use]
    pub fn strikes(&self) -> u32 {
        self.shoots.unwrap_or(self.damage)
    }

    /// [`Self::strikes`] for a rule that names its damage type.
    fn strikes_for(&self, rule: &MonsterRule) -> u32 {
        match self.shoots_by_rule {
            Some(m) if rule.damage.is_some() => m,
            _ => self.strikes(),
        }
    }

    /// The element whose ammunition an elemental launcher shoots first. Pierce counts only with an
    /// elemental bonus read, as a plain bow may read Pierce too.
    fn own_element(&self) -> Option<DamageType> {
        let mut own = DamageType::ELEMENTS
            .into_iter()
            .filter(|t| self.arm == Arm::Missile && self.damage & t.mask() != 0);
        let t = own.next().filter(|_| own.next().is_none())?;
        (t != DamageType::Pierce || self.elemental_bow).then_some(t)
    }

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
    /// Its uses are unlimited, or it is one that does not stack.
    pub unlimited: bool,
}

/// Whether two stacks are the same kind of ammunition, by name with case and spaces left out.
pub(crate) fn same_ammo(a: &str, b: &str) -> bool {
    fletching::recipes::normalize(a) == fletching::recipes::normalize(b)
}

impl Ammo {
    /// It never runs out.
    #[must_use]
    pub fn infinite(&self) -> bool {
        let name = self.name.to_ascii_lowercase();
        self.unlimited
            || ["infinite", "unlimited", "endless"]
                .iter()
                .any(|w| name.contains(w))
    }

    /// What the Universal Quiver charm shoots.
    fn quivered() -> Self {
        Self {
            damage: PRISMATIC,
            ..Self::default()
        }
    }

    /// It strikes with its launcher's damage type.
    #[must_use]
    pub fn prismatic(&self) -> bool {
        self.damage & PRISMATIC != 0 || self.name.to_ascii_lowercase().contains("prismatic")
    }

    /// The damage type mask it strikes with out of `launcher`. Prismatic ammunition strikes with
    /// the launcher's type, and ammunition of no known type counts as pierce.
    #[must_use]
    pub fn shot_from(&self, launcher: &Weapon) -> u32 {
        let mask = if self.prismatic() {
            launcher.damage
        } else {
            self.damage
        };
        let known = DamageType::ELEMENTS.iter().any(|t| mask & t.mask() != 0);
        if known {
            mask
        } else {
            DamageType::Pierce.mask()
        }
    }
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
    /// A shield on the weapons list, and what the fight took off to hold a two-handed weapon, a
    /// launcher or a caster.
    #[default]
    Auto,
    /// A shield is kept on: the one taken off, else a listed one, else the first carried.
    Shield,
    /// A second listed one-handed weapon, of the main one's damage type first, with Dual Wield
    /// trained; otherwise as Auto.
    Weapon,
    /// The fight puts nothing in the off hand but the shield it took off for a two-handed weapon,
    /// a launcher or a caster.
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

/// How monsters of one priority are ranked, as RynthAi's Targeting setting ranks them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Ranking {
    /// The nearest first.
    Nearest,
    /// The one with the least health left first, a monster whose health isn't known counted as
    /// whole. RynthAi's own first choice.
    #[default]
    Weakest,
    /// The farthest first.
    Farthest,
    /// The one the character turns least to face first.
    LeastTurning,
    /// One hitting the character first, then the nearest. RynthAi has no such ranking.
    Attacker,
}

impl Ranking {
    pub const ALL: [Self; 5] = [
        Self::Nearest,
        Self::Weakest,
        Self::Farthest,
        Self::LeastTurning,
        Self::Attacker,
    ];

    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::Nearest => "nearest",
            Self::Weakest => "weakest",
            Self::Farthest => "farthest",
            Self::LeastTurning => "least_turning",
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
    /// Its species (the game's creature type number), where an appraisal or a weakness table
    /// told it.
    pub species: Option<u32>,
    /// Whether a straight line from the character to it is clear of walls and objects, as a
    /// bolt or an arrow flies; `None` where the client can't tell.
    pub in_sight: Option<bool>,
    /// Whether an arc spell cast at it now would fly to it, over its rise on the way; `None`
    /// where that was not looked at or can't be told.
    pub lob: Option<bool>,
}

impl Monster {
    /// Its creature type for slayers and rules: 40 "Unknown" takes a name keyword's, as RynthAi's.
    #[must_use]
    pub fn kind(&self) -> Option<u32> {
        creature_type::of(self.species, &self.name)
    }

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

/// An object named on Use When Passing's list near the character.
#[derive(Debug, Clone, PartialEq)]
pub struct Listed {
    pub id: u32,
    pub name: String,
    pub place: Place,
    /// Whether the line from the character to it is clear of walls, where it is indoors and
    /// that was looked at; `None` otherwise.
    pub in_sight: Option<bool>,
}

/// What the client sees of the fight this tick.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Field {
    /// The monsters within the client's sight, nearest first.
    pub monsters: Vec<Monster>,
    /// Those counted in sight only as Melee Through Walls has it: a wall stands between.
    pub through_walls: BTreeSet<u32>,
    /// Those a vulnerability or Imperil was seen landing on lately, whoever cast it.
    pub vulned: BTreeSet<u32>,
    /// Where the server last said the monsters fought are, and the character.
    pub told: BTreeMap<u32, Place>,
    pub told_here: Option<Place>,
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
    /// Where the portals the client knows of stand, however far.
    pub portals: Vec<Place>,
    /// The objects near the character that Use When Passing's list names
    /// ([`crate::hunt::HuntSettings::use_names`]).
    pub listed: Vec<Listed>,
    /// Creatures of a name that struck the character lately that `monsters` leaves out.
    pub unlisted: Vec<Unlisted>,
    /// The pet essences carried.
    pub pets: Vec<PetDevice>,
    /// The Encapsulated Spirits carried, which refill an essence.
    pub spirits: Vec<u32>,
    /// The character's own pets out (`<name>'s ...` creatures, or those it owns, corpses aside).
    pub pets_out: Vec<PetOut>,
    /// The dungeon cells whose floor is lava, acid or the like: a listed floor picture, a pool
    /// seen, a hurt there or the player's mark, as Dungeon Patrol keeps out of them.
    pub hazard_cells: BTreeSet<u32>,
    /// The heads, shafts and loose ammunition carried that the ammunition crafter reads.
    pub fletching: Vec<fletching::Bundle>,
    /// The Universal Quiver charm is on: a launcher with an empty ammunition slot shoots.
    pub quiver: bool,
    /// The weapons, essences, kits and lockpicks carried that the character can't use, by name in
    /// lower case with why, for the Items window's Add From Pack. A name with a copy in hand or a
    /// copy that can be used is not here.
    pub unusable: BTreeMap<String, String>,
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
    /// Gives each launcher the damage types of the ammunition it would shoot, as RynthAi's
    /// `ApplyAmmo`: its own element's when carried, else the stack ready when it fits, else any
    /// carried that does. The Universal Quiver's counts as prismatic.
    pub fn load_launchers(&mut self) {
        let quiver = self.quiver;
        for w in &mut self.weapons {
            let fits = |a: &&Ammo| w.ammo != 0 && a.kind == w.ammo && a.count > 0;
            let ready = self.ammo.iter().filter(fits).find(|a| a.held);
            let carried = self.ammo.iter().filter(fits).map(|a| a.shot_from(w));
            let quivered = quiver && w.arm == Arm::Missile && w.ammo != 0;
            let own = w
                .own_element()
                .map(DamageType::mask)
                .filter(|m| !quivered && carried.clone().any(|c| c & m != 0));
            let loaded = match ready {
                Some(a) => Some(a.shot_from(w)),
                None if quivered => Some(Ammo::quivered().shot_from(w)),
                None => carried.reduce(|a, b| a | b),
            };
            w.shoots = own.or(loaded);
            w.shoots_by_rule = loaded.map(|m| m | own.unwrap_or(0));
        }
    }

    /// The Universal Quiver shoots, as the ammunition slot is empty.
    fn quiver_shoots(&self) -> bool {
        self.quiver && !self.ammo.iter().any(|a| a.held)
    }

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
    /// Log each monster a missile or an arc spell can't reach and why (RynthAi's LoS Debug Log).
    pub log: bool,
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
            log: false,
        }
    }
}

/// What a fight does once a monster's missiles or spells keep hitting walls and objects in the
/// way (RynthAi's Hitting the Environment).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EnvResponse {
    /// Nothing of its own: Pyreal's rule for a monster nothing reaches stands.
    #[default]
    Off,
    /// Walk closer each time; already close, another monster.
    Closer,
    /// Leave it a while for another monster; with none, walk closer.
    NewTarget,
    /// Walk closer once, then another monster.
    CloserThenNew,
}

impl EnvResponse {
    pub const ALL: [Self; 4] = [
        Self::Off,
        Self::Closer,
        Self::NewTarget,
        Self::CloserThenNew,
    ];

    /// Its word in the settings file.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Closer => "closer",
            Self::NewTarget => "new_target",
            Self::CloserThenNew => "closer_then_new",
        }
    }

    #[must_use]
    pub fn parse(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.key() == word.trim())
    }
}

/// RynthAi's Hitting the Environment settings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EnvRules {
    pub missile: EnvResponse,
    /// For war and void bolts, streaks, arcs and blasts. The server says nothing of a spell that
    /// stops at a wall, so a spell that brings no hit, resist or evade counts.
    pub magic: EnvResponse,
    /// Hits on one monster within `window` that set the response off.
    pub hits: u32,
    pub window: Duration,
    /// How far each walk closer goes, and the nearest it comes, metres.
    pub step: f32,
    pub closest: f32,
    /// How long a monster left for it is left.
    pub skip: Duration,
}

impl EnvRules {
    pub const HITS: (u32, u32) = (1, 10);
    pub const WINDOW_SECS: (u32, u32) = (5, 120);
    pub const METRES: (f32, f32) = (1.0, 30.0);
    pub const SKIP_SECS: (u32, u32) = (5, 300);
}

impl Default for EnvRules {
    fn default() -> Self {
        Self {
            missile: EnvResponse::Off,
            magic: EnvResponse::Off,
            hits: 2,
            window: Duration::from_secs(20),
            step: 6.0,
            closest: 3.0,
            skip: Duration::from_secs(30),
        }
    }
}

/// The server's line to the shooter when a missile hits a wall or an object short of its target.
pub const MISSILE_ENV_LINE: &str = "Your missile attack hit the environment";

/// In the server's line for a spell it takes at no such target: "Flame Bolt V cannot be cast on
/// Allegiance Avatar.".
pub const CAST_REFUSED_LINE: &str = " cannot be cast on ";

/// Whether `line` refuses a spell cast at the monster called `name`.
fn refused_at(line: &str, name: &str) -> bool {
    line.split_once(CAST_REFUSED_LINE).is_some_and(|(_, at)| {
        at.trim_end_matches(['.', '!', ' '])
            .eq_ignore_ascii_case(name)
    })
}

/// What the fight does on a monster that tripped its response.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum EnvStep {
    Keep,
    /// Walk to within this many metres of it.
    Closer(f32),
    NewTarget,
}

/// RynthAi's choice for a trip: on a monster `distance` metres off, walked closer `closer` times
/// for it, never nearer than `closest`; another monster only where there is one to fight.
pub(crate) fn env_step(
    response: EnvResponse,
    closer: u32,
    distance: f32,
    rules: &EnvRules,
    alternate: bool,
) -> EnvStep {
    let can_walk = distance.is_finite() && distance > rules.closest + 0.5;
    let walk_else_keep = if can_walk {
        EnvStep::Closer(rules.closest.max(0.5).max(distance - rules.step.max(1.0)))
    } else {
        EnvStep::Keep
    };
    let new_else = if alternate {
        EnvStep::NewTarget
    } else {
        walk_else_keep
    };
    match response {
        EnvResponse::Off => EnvStep::Keep,
        EnvResponse::Closer if can_walk => walk_else_keep,
        EnvResponse::Closer | EnvResponse::NewTarget => new_else,
        EnvResponse::CloserThenNew if closer == 0 && can_walk => walk_else_keep,
        EnvResponse::CloserThenNew => new_else,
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
    /// With a blast range set, a rule's blast goes only when `blast_targets` monsters, the target
    /// among them, stand in its fan within this many metres, else its other shape; 0 makes the
    /// blast a shape like the others (RynthAi's BlastRange).
    pub blast_range: f32,
    pub blast_targets: u32,
    /// The same for the monsters in a wall's path, though 0 casts no wall.
    pub wall_range: f32,
    pub wall_targets: u32,
    /// Approach Range, in metres (RynthAi's combat yards are the game's metres): kept for metas,
    /// which read and set it as ApproachDistance. As in RynthAi, the fighting doesn't use it.
    pub approach: f32,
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
    /// With no caster on [`Self::weapons`], a caster from the pack may be held to buff and cast,
    /// as RynthAi's Wield Unlisted Wand When None Listed. A caster on the list turns it off.
    pub unlisted_casters: bool,
    /// The caster taken up to debuff a monster fought with a weapon (the first carried when
    /// none is named).
    pub caster: Option<String>,
    /// Fight the monster the player selects first, unless one of higher priority is about.
    pub selected_first: bool,
    /// What goes in the off hand beside a one-handed weapon.
    pub off_hand: OffHand,
    /// Debuff every monster in range and in sight once before going on with the fight.
    pub debuff_all: bool,
    /// With a caster in hand, only the rules' debuffs are cast, on every monster in range and
    /// again as they run out, and never an attack spell (RynthAi's `DebuffsOnly`).
    pub debuffs_only: bool,
    /// Among monsters of one priority, one with a vulnerability or Imperil on it goes first,
    /// whoever cast it (RynthAi's `VulnedFirst`).
    pub vulned_first: bool,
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
    /// Under this share of health, a drain counts the health it gives back.
    pub drain_under: f32,
    /// A monster at or under this share of health is finished with the weapon in hand rather
    /// than swapped to another of its kind; 0 swaps whatever its health.
    pub keep_weapon_under: f32,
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
    /// Out of a fight, an essence at or under this many charges is refilled too (0: only empty
    /// ones), as RynthAi's Refill at or below.
    pub pet_refill_at: u32,
    /// The element of the pet summoned where the monster's rule names none.
    pub pet_element: Option<DamageType>,
    /// The essences summoned from, by name, in order, as the Items window lists them. None
    /// listed, no pet is summoned, as in RynthAi.
    pub pets: Vec<String>,
    /// A pet picked for a kind of monster, by its weenie class, as RynthAi's Damage panel keeps
    /// it. Pyreal has no window for these yet, so the list stays empty until one fills it.
    pub pet_picks: BTreeMap<u32, PetPick>,
    /// The healing and cosmetic pets and the roles given essences, as RynthAi's Pets tab keeps
    /// them.
    pub pet_care: PetCare,
    /// Failed attacks or walks in a row, or shots with no word back, before a monster is left
    /// alone.
    pub tries: u32,
    /// How long a monster the attacks fail at, do nothing to or don't reach is left alone.
    pub leave_unreached: Duration,
    /// An attack's hit, evade or resist is waited for this long before it counts as blank.
    pub attack_settle: Duration,
    /// A weapon is swapped for another picked by weakness only when that one gets this many
    /// percent more through.
    pub swap_gain_percent: u32,
    /// After a switch from one live monster to another, a weapon swap waits this long first.
    pub switch_wait: Duration,
    /// A slayer of the monster is taken only when it is of the element wanted, the rule's or
    /// else the weakest a listed weapon has, unless no listed weapon has that element (RynthAi's
    /// Slayer Must Match Element).
    pub slayer_element: bool,
    /// A swap from or to a caster, between two melee weapons or between two launchers of the same
    /// ammunition goes by way of peace, where the server moves items at once (RynthAi's Fast
    /// Weapon Swap). On by default, as RynthAi's.
    pub fast_swap: bool,
    /// The most weapon swaps that land within a minute; 0 sets no limit (RynthAi's Weapon Swaps
    /// Per Minute, 4 by default). A detour's two swaps and a monster's own pick don't wait for it.
    pub swaps_per_minute: u32,
    /// A melee or missile fight takes up a caster for the monster's debuffs and its weapon back
    /// after (Swap to a Casting Weapon for Debuffs, on by default). Off: no debuffs with a weapon
    /// in hand.
    pub debuff_swap: bool,
    /// No detour to the caster while a monster is hitting the character (RynthAi's Not while a
    /// monster is hitting you, on by default).
    pub debuff_swap_unhit: bool,
    /// A monster standing on a spot where lava, acid or the like hurt the character is not fought
    /// in melee, however near or whoever it is hitting, so the fight never steps back onto it.
    /// Pyreal's own; on by default.
    pub melee_off_hazards: bool,
    /// The least time between two spells cast in a fight, debuffs among them. The first spell
    /// at a new target waits at most 300 ms. Buffing has its own.
    pub spell_delay: Duration,
    /// With nothing to fight, put the weapon up and go to peace mode.
    pub peace_when_idle: bool,
    pub sight: SightRules,
    /// RynthAi's Hitting the Environment.
    pub env: EnvRules,
    /// Missile ammunition crafting and Make ammo when low, as RynthAi keeps them.
    pub ammo: fletching::AmmoCraft,
}

impl Default for CombatSettings {
    fn default() -> Self {
        Self {
            rules: MonsterRules::default(),
            range: 50.0,
            disengage: 0.0,
            ring_range: 5.0,
            ring_targets: 4,
            blast_range: 0.0,
            blast_targets: 3,
            wall_range: 0.0,
            wall_targets: 3,
            approach: APPROACH,
            height: Height::Medium,
            power: 85,
            power_auto: true,
            missile_power: None,
            missile_height: None,
            use_recklessness: false,
            varied_power: (50, 100),
            dirty_fighting: false,
            dirty_fighting_order: vec![Height::High, Height::Medium, Height::Low],
            dirty_fighting_then: None,
            weapon: None,
            weapons: Vec::new(),
            unlisted_casters: true,
            caster: None,
            selected_first: false,
            off_hand: OffHand::Auto,
            debuff_all: false,
            debuffs_only: false,
            vulned_first: false,
            ranking: Ranking::Weakest,
            target_lock: true,
            spell_margin: 20,
            levels: SpellLevels::default(),
            give_up: Duration::ZERO,
            drain_under: 0.8,
            keep_weapon_under: 0.25,
            kite_metres: 20.0,
            kite_tag_first: true,
            summon: false,
            pet_range: 5.0,
            pet_monsters: 1,
            pet_refill: true,
            pet_refill_at: 0,
            pet_element: None,
            pets: Vec::new(),
            pet_picks: BTreeMap::new(),
            pet_care: PetCare::default(),
            ammo: fletching::AmmoCraft::default(),
            tries: TRIES,
            leave_unreached: LEAVE_UNREACHED_FOR,
            attack_settle: ATTACK_SETTLE,
            swap_gain_percent: SWAP_GAIN_PERCENT,
            switch_wait: SWITCH_WAIT,
            slayer_element: false,
            fast_swap: true,
            swaps_per_minute: SWAPS_PER_MINUTE,
            debuff_swap: true,
            debuff_swap_unhit: true,
            melee_off_hazards: true,
            spell_delay: SPELL_DELAY,
            peace_when_idle: true,
            sight: SightRules::default(),
            env: EnvRules::default(),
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
            "{rules} {other} Attacks {}{heights} at {power} within {} meters.",
            self.height.key(),
            self.range.round()
        )
    }
}

/// How long a debuff is taken to last when its spell does not say.
const DEBUFF_LASTS: Duration = Duration::from_secs(60);
/// A debuff is renewed at most this long before it runs out (a fifth of it when shorter).
const DEBUFF_LEAD: Duration = Duration::from_secs(5);
/// The debuff pass waits while a monster within [`PASS_NEAR`] metres hurt the character this
/// recently, as RynthAi's MonsterOnYou.
const PASS_PAUSE: Duration = Duration::from_secs(4);
/// Six yards.
const PASS_NEAR: f32 = 5.49;
/// A debuff the server refused is tried again after this long; a resisted one is at once.
const DEBUFF_RETRY: Duration = Duration::from_secs(5);
/// A debuff no line tells of is taken as landed this long after the cast, as in RynthAi.
const DEBUFF_UNTOLD: Duration = Duration::from_secs(3);
/// How fast Corrosion and Corruption fly, metres a second: their line comes once they arrive.
const DEBUFF_SPEED: f32 = 15.0;
/// The longest their flight is waited for.
const DEBUFF_FLIGHT: Duration = Duration::from_secs(4);
/// A monster its rule only debuffs, or that nothing known can be cast at, is left alone this
/// long; one out of sight that the attacks or the walk failed at, at most.
const LEAVE_FOR: Duration = Duration::from_secs(300);
/// One left because nothing could be cast at it is looked at again this long after, while it hits.
const RETAKE_AFTER: Duration = Duration::from_secs(5);
/// Attacks in a row that hit a monster for no damage, after which nothing is taken to hurt it.
const UNHURT_AFTER: u32 = 5;
/// Failed attacks in a row before a monster is left alone, unless the settings say.
const TRIES: u32 = 3;
/// A monster that hurt the character this recently is never left alone.
const HURT_WITHIN: Duration = Duration::from_secs(5);
/// Resists and fizzles of one debuff on one monster in a row before it is given up on, and the
/// same for its refusals as out of range.
const DEBUFF_TRIES: u32 = 3;
/// A debuff sent at a monster.
#[derive(Debug, Clone)]
struct DebuffCast {
    spell: String,
    /// A line said it landed.
    told: bool,
    /// Once it is answered, when it is taken as landed with no line of it.
    untold: Option<Duration>,
}

impl DebuffCast {
    const fn new(spell: String) -> Self {
        Self {
            spell,
            told: false,
            untold: None,
        }
    }

    /// Whether it flies to the monster, as Corrosion and Corruption do.
    fn flies(&self, d: Debuff) -> bool {
        match d {
            Debuff::Corrosion | Debuff::Corruption => true,
            Debuff::Custom(_) => {
                self.spell.contains("Corrosion") || self.spell.contains("Corruption")
            }
            _ => false,
        }
    }
}

/// Why a debuff cast came to nothing.
#[derive(Debug, Clone, Copy, PartialEq)]
enum DebuffMiss {
    Resisted,
    Fizzled,
    Refused,
    /// The character was too busy, in a debuff swap.
    Busy,
    /// The metres to the monster.
    OutOfRange(f32),
}

/// Why a monster its rule only debuffs is left with a debuff given up on.
const DEBUFFS_GIVEN_UP: &str = "its rule casts only debuffs at it, and one of them did not land.";
/// A spell the server refused for its components is passed over this long.
const NO_COMPONENTS_FOR: Duration = Duration::from_secs(600);
/// A gap this long between the fight's steps is a pause, not time spent on the monster.
const PAUSED: Duration = Duration::from_secs(5);
/// How far past an area's edge a monster is still fought, metres.
const BOUND_MARGIN: f32 = 5.0;
/// Approach Range as it starts, metres.
pub const APPROACH: f32 = 4.0;
/// The longest a move closer to a monster whose attacks hit the environment runs (RynthAi's
/// `ApproachMaxMs`).
const ENV_CLOSER_FOR: Duration = Duration::from_secs(8);
/// How near the walk up to a monster that nothing sent reaches comes, metres.
const BLOCKED_WITHIN: f32 = 1.0;
/// Attacking this long with no hit, miss or kill starts the stall ladder.
const STALL_AFTER: Duration = Duration::from_secs(6);
/// A swing with its power bar full this long ago and none begun, the character standing within
/// [`STOOD_WITHIN`] metres of one spot for [`STOOD_FOR`], is stuck: the ladder starts then.
const STALL_QUIET: Duration = Duration::from_millis(2500);
const STOOD_FOR: Duration = Duration::from_secs(1);
/// ...and with no swing playing for this long.
const NO_SWING_FOR: Duration = Duration::from_millis(1500);
const STOOD_WITHIN: f32 = 0.3;
/// A monster chosen again by the ladder is passed over this long while there is another, unless
/// it is hitting the character.
const STALL_SKIP: Duration = Duration::from_secs(3);
/// A shot at a monster within [`POINT_BLANK`] is heard of sooner, so the ladder starts sooner.
const STALL_POINT_BLANK: Duration = Duration::from_millis(3500);
/// An attack waits this long for its answer before it is let go, so the stall ladder has its
/// turn: RynthAi's watchdog runs [`STALL_AFTER`] after the last swing whatever is in flight. On
/// ACE the server can answer a melee attack with a walk to the monster that stops short and then
/// drop every attack after it; Drakkon stood two minutes so on 2026-12-10.
const ATTACK_WAIT: Duration = STALL_AFTER;
/// Each step of the stall ladder waits this long for a blow before the next.
const STALL_STEP: Duration = Duration::from_secs(3);
/// After the ladder's last step the fight carries on this long before another.
const STALL_REST: Duration = Duration::from_secs(30);
/// A monster this many attacks in a row had no answer for is left alone unless it hurts the
/// character.
const SILENT_ATTACKS: u32 = 5;
/// A use still going on is waited out this long at most before the fight takes its stance.
const USE_PLAYS: Duration = Duration::from_secs(4);
/// RynthAi's MeleeReachWatch: a melee monster within this many metres is next to the character, so
/// a stall there is not about the walk to it...
const NEXT_TO: f32 = 2.0;
/// ...and the attack sent again must bring the character this much nearer for the walk to work.
const WALK_CLOSES: f32 = 0.75;
/// A monster no walk reaches is left this long, doubled each time...
const NO_WALK_FOR: Duration = Duration::from_secs(60);
/// ...up to this.
const NO_WALK_MOST: Duration = Duration::from_secs(300);
/// After this many in a row with no blow between, the ladder goes on: the client may be stuck.
const NO_WALK_STREAK: u32 = 5;
/// A monster nothing reaches (no hit, evade or resist) in this long of attacking is left alone,
/// as RynthAi's three one-second attack windows judge it, whatever the swings' own pace...
const UNREACHED_FOR: Duration = Duration::from_millis(3500);
/// ...once this many attacks have been answered with no word back: one swing, but three bolts
/// or shots ([`CombatSettings::tries`]), as one that flies past or strikes scenery is told of by
/// nothing and the next may still be on its way, as RynthAi judges three.
const BLANK_SWINGS: usize = 1;
/// A monster nothing reaches or hurts is left alone this long: what stopped the attacks has often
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
/// A monster this near the character is fought outside the bounds too (`FenceFightNearM`).
const BOUNDS_NEAR: f32 = 10.0;
/// A monster out of reach is passed over until it comes this many metres nearer...
const REACH_NEARER: f32 = 3.0;
/// How near a spot a floor hurt the character counts as on it, metres.
const FLOOR_HURT_NEAR: f32 = 2.0;
/// A monster this near is struck without a walk, whatever lies about, metres.
const FLOOR_HURT_REACH: f32 = 3.0;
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
/// ...and one picked by name not within this long, so rules by range can't flip the hands.
const SWAP_DWELL_PICKED: Duration = Duration::from_secs(3);
/// A picked weapon not seen in the packs for this long is not carried.
const PICK_GONE: Duration = Duration::from_secs(5);
/// Weapon Swaps Per Minute's default, as RynthAi's.
pub const SWAPS_PER_MINUTE: u32 = 4;
/// Fast Weapon Swap waits this long for peace before the swap goes on in the stance it is in.
const SWAP_PEACE_WAIT: Duration = Duration::from_millis(1500);
/// A monster within this many metres that hit the character within [`ON_YOU_FOR`] is hitting it,
/// for Skip Swaps Under Attack.
const ON_YOU_DETOUR: f32 = 6.0;
const ON_YOU_FOR: Duration = Duration::from_secs(4);
/// RynthAi's Wait After Target Switch.
pub const SWITCH_WAIT: Duration = Duration::from_millis(750);
/// A launcher's ammunition is changed for one that gets through better at most once in this
/// long, as RynthAi does, so a monster of two near weaknesses can't flip it back and forth.
const AMMO_SWAP_REST: Duration = Duration::from_secs(15);
/// The bit of a damage type mask that marks prismatic ammunition.
const PRISMATIC: u32 = 0x1000_0000;
/// The Dual Wield skill.
const DUAL_WIELD: u32 = 49;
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
/// How long one the server says the character's skill is too low for rests. One named in the
/// Monsters window rests a minute, and longer where its requirement also reads unmet here.
const WIELD_REST_SKILL: Duration = Duration::from_secs(30 * 60);
const WIELD_REST_PICKED: Duration = Duration::from_secs(60);
const WIELD_REST_UNMET: Duration = Duration::from_secs(10 * 60);
/// A shield worn this short a while before a death was worn at it, how long what the hands hold
/// takes to show after one, and how long that shield is remembered (`DeathOffhandMinutes`).
const OFF_WORN_WITHIN: Duration = Duration::from_secs(120);
const OFF_LOST_SHOWS: Duration = Duration::from_secs(30);
const OFF_LOST_KEPT: Duration = Duration::from_secs(60 * 60);
/// How long a weapon taken up has to show held.
const WIELD_SHOWS: Duration = Duration::from_secs(2);
/// A monster the server takes no spells at is left alone this long.
const NO_SPELLS_FOR: Duration = Duration::from_secs(30 * 60);
/// Melee reaches a monster on the other side of a building's doorway this near, metres.
const ACROSS_DOORWAY: f32 = 3.5;
/// This many casts in a row that land nothing on any monster bring one step aside...
const RESYNC_AFTER: usize = 3;
/// ...at most this often, with this long after it before the next cast.
const RESYNC_EVERY: Duration = Duration::from_secs(30);
const RESYNC_SETTLE: Duration = Duration::from_millis(400);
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
/// How long behind a wall or a closed door ends the server's melee attack: a door jamb passing
/// between does not (RynthAi's `WalledCancelMs`). A shot ends at the first look that finds a wall.
const WALLED_CANCEL: Duration = Duration::from_millis(400);
/// Why a monster only melee reaches gets no debuff.
const WALL_STOPS_SPELLS: &str = "a wall stops spells";
/// A monster that hit the character this recently is hitting it.
const HITTING: Duration = Duration::from_secs(3);
/// With the target lock and the nearest first, a monster this near takes a locked target's
/// place (RynthAi's CloseAttackYards)...
const ON_YOU: f32 = 5.0;
/// ...when the locked target is farther than this (LockYieldFarM).
const LOCKED_FAR: f32 = ON_YOU + NEARER_BY;
/// Without the target lock, another must be clearly better than the one fought to be switched
/// to, so near ties don't flap: by this much less health's share (MoreWoundedMargin)...
const WEAKER_BY: f32 = 0.05;
/// ...this many metres nearer, or farther ranking the farthest (CloserFartherMarginM)...
const NEARER_BY: f32 = 1.5;
/// ...or this many degrees less to turn (LessTurningMarginDeg).
const TURNS_LESS_BY: f32 = 20.0;
/// No switch is made while an attack at the one fought is on its way, unless nothing has landed
/// on it for this long (RynthAi's UndamagedCommitmentMaxMs).
const COMMITTED: Duration = Duration::from_secs(15);
/// An attack sent this long ago is no longer on its way (RynthAi's CastCommitmentWindowMs).
const IN_FLIGHT: Duration = Duration::from_secs(4);
/// The death wait (RynthAiPlugin.DeathWait.cs): after a kill with Auto-Loot on, nothing moves on
/// for the monster's death animation, learned per monster this session, or this long while it is
/// not learned (DeathWaitDefaultMs),
const DEATH_DEFAULT: Duration = Duration::from_millis(2500);
/// and this long more for the corpse to come and be seen (DeathWaitExtraMs).
const DEATH_EXTRA: Duration = Duration::from_secs(1);
/// A learned death longer than this is no death animation (DeathWaitMaxDeathMs).
const DEATH_MAX: Duration = Duration::from_secs(8);
/// Once the corpse came, this long for Auto-Loot to take it (DeathWaitDecideMs), counted from
/// the later of its coming and the end of the looter's quiet after the kill.
const DEATH_DECIDE: Duration = Duration::from_secs(1);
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
    /// Farther from the spot Camp holds than its Fight Radius.
    Camp,
    /// The walk to it goes on a floor that hurt the character.
    Hurt,
    /// It stands on a floor that hurts, and a melee fight would step onto it.
    InHurt,
    /// A closed door stands between.
    Door,
    /// A building's wall stands between, though a window shows it.
    Window,
    /// The cast in the air should kill it.
    Predicted,
    /// Out of sight.
    Hidden,
    /// Its rule leaves it alone.
    Ignored,
}

impl Bar {
    /// It gives way for a monster hitting the character close by.
    fn gives_way(self) -> bool {
        matches!(
            self,
            Self::Left | Self::Reach | Self::Floor | Self::Bounds | Self::Camp | Self::Hurt
        )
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
            Self::Camp => "camp",
            Self::Hurt => "hurt",
            Self::Door => "door",
            Self::Window => "window",
            Self::InHurt => "in_hurt",
            Self::Predicted => "predicted",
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
        /// A ring, cast with no target: its answer is not the monster's.
        ring: bool,
    },
    /// A weapon appraised to read its damage.
    Appraise(u32),
    /// A turn to face a monster.
    Face,
    /// A step aside after casts that landed nothing.
    Sidestep,
    /// A walk up to a monster that hits the character and that nothing sent reaches.
    Approach(u32),
    /// A walk closer to a monster whose missiles or spells keep hitting the environment.
    Closer(u32),
    /// A spell of a script's choosing that says nothing of the monster fought.
    Script(u32),
    /// The attack under way cancelled.
    Cancel,
    /// The off hand emptied into the pack to make room for this item, or a weapon put away to take
    /// up again.
    Stow(Option<u32>),
    /// A run away from a monster being pulled.
    Kite(u32),
    /// The ammunition crafter's peace mode, combine or wield.
    Craft(fletching::Out),
    /// Make kits' combine, answer or peace mode.
    Kit,
    /// Peace before a swap, for Fast Weapon Swap.
    SwapPeace,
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

/// The monsters a ring, a blast's fan and a wall's path would each reach.
#[derive(Debug, Clone, Copy)]
struct Reaches {
    ring: usize,
    fan: usize,
    corridor: usize,
}

/// What the Out of components window says is done about an attack or debuff.
const LOWER_LEVEL: &str = "Auto-Combat casts a lower level of it instead.";
const OTHER_LEVEL: &str = "Auto-Combat casts another level of it instead.";
const OTHER_SPELL: &str = "Auto-Combat casts another spell instead.";
const NOT_CAST: &str = "Auto-Combat can't cast it until you carry more.";

/// The elements tried in turn when none of the one chosen can be cast (RynthAi's
/// WeaponPlanner.FallbackOrder).
const FALLBACK_ORDER: [DamageType; 8] = [
    DamageType::Slash,
    DamageType::Fire,
    DamageType::Cold,
    DamageType::Lightning,
    DamageType::Acid,
    DamageType::Pierce,
    DamageType::Bludgeon,
    DamageType::Nether,
];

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

/// How ammunition suits a monster: of the rule's damage type, of the launcher's own element, and
/// the share of it that gets through, where known.
type AmmoRank = (bool, bool, Option<f32>);

/// Whether ammunition ranked `a` suits clearly better than that ranked `b`: of the rule's
/// damage type where the other is not, then of the launcher's own element, else more of it
/// getting through, shares near each other counting as equal.
fn suits_better(a: AmmoRank, b: AmmoRank) -> bool {
    for (x, y) in [(a.0, b.0), (a.1, b.1)] {
        if x || y {
            return x && !y;
        }
    }
    match (a.2, b.2) {
        (Some(x), Some(y)) => x > y && !choose::tied(x, y),
        (Some(_), None) => true,
        _ => false,
    }
}

/// The held caster's own element, when it has exactly one.
fn held_element(field: &Field) -> Option<DamageType> {
    field.held().and_then(caster_element)
}

/// A caster's own element, when it has exactly one.
fn caster_element(w: &Weapon) -> Option<DamageType> {
    (w.arm == Arm::Caster)
        .then(|| {
            DamageType::ELEMENTS
                .into_iter()
                .find(|t| w.damage == t.mask())
        })
        .flatten()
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
pub(crate) fn bearing(from: Place, to: Place) -> f32 {
    let (fx, fy, _) = from.global();
    let (tx, ty, _) = to.global();
    (tx - fx).atan2(ty - fy).to_degrees().rem_euclid(360.0)
}

/// How far apart two headings are, degrees, 0 to 180.
pub(crate) fn off_by(a: f32, b: f32) -> f32 {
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
    /// When the last kill of a name died whose corpse did not come in its wait.
    late: BTreeMap<String, Duration>,
    /// The corpses of the character's own kills already seen.
    seen: BTreeSet<u32>,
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

    /// Corpses that came with no wait for them (NoteCorpseCreated): kills here and of those
    /// monsters leave corpses after all, and the late one's death is timed.
    fn see(&mut self, w: &Observation, now: Duration) {
        let own = own_corpses(w);
        if own == self.seen {
            return;
        }
        for c in w.inventory.iter().flat_map(|i| &i.containers) {
            if self.seen.contains(&c.id) || !own.contains(&c.id) {
                continue;
            }
            let Some(name) = c.name.strip_prefix("Corpse of ") else {
                continue;
            };
            self.no_corpse_here.remove(&Self::landblock(w));
            self.no_corpse_name.remove(name);
            let took = self.late.remove(name).map(|at| now.saturating_sub(at));
            if let Some(took) = took.filter(|t| *t <= DEATH_MAX) {
                let e = self.timed.entry(name.to_owned()).or_default();
                e.0 += 1;
                e.1 += took;
            }
        }
        self.seen = own;
    }

    /// No corpse came in the wait (NoteNoCorpse): counted for the landblock and the monster.
    fn none_came(&mut self, name: &str) {
        if let Some((at, here)) = self.kill.take() {
            self.late.insert(name.to_owned(), at);
            if here != 0 {
                *self.no_corpse_here.entry(here).or_default() += 1;
            }
        }
        *self.no_corpse_name.entry(name.to_owned()).or_default() += 1;
    }
}

/// A kill's corpse waited for: the monster's name, the corpses of its own kills already about,
/// when it died, until when its corpse is waited for, and the corpse once it came, with when.
#[derive(Debug, Clone)]
struct CorpseWait {
    name: String,
    about: BTreeSet<u32>,
    killed: Duration,
    until: Duration,
    came: Option<(u32, Duration)>,
}

impl CorpseWait {
    /// The wait goes on at `now` over what `w` shows, learning in `deaths` when the corpse comes
    /// or none does (DeathWaitHolds). Before the corpse it holds until its time is up. After,
    /// until the corpse opens or is gone, or [`DEATH_DECIDE`] past the later of its coming and
    /// the looter's quiet after the kill. Auto-Loot goes ahead of it meanwhile.
    fn holds(&mut self, w: &Observation, deaths: &mut DeathWait, now: Duration) -> bool {
        let Some((id, at)) = self.came else {
            if let Some(id) = own_corpses(w).into_iter().find(|c| !self.about.contains(c)) {
                deaths.corpse(&self.name, now);
                self.came = Some((id, now));
                return true;
            }
            if now >= self.until {
                deaths.none_came(&self.name);
                return false;
            }
            return true;
        };
        let shut = w
            .inventory
            .as_ref()
            .is_some_and(|i| i.containers.iter().any(|c| c.id == id && !c.open));
        let decided = at.max(self.killed + crate::loot::ATTACKED_QUIET) + DEATH_DECIDE;
        shut && now < decided
    }
}

/// What the character's kills of one name have taught: their damage and casts all told.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Learned {
    kills: u32,
    damage: f32,
    casts: u32,
}

/// Auto-Combat's state.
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
    /// Since when a use at peace has been waited out, for the stance.
    using: Option<Duration>,
    /// Attacks in a row the server answered nothing to, by monster.
    silent: BTreeMap<u32, u32>,
    /// Of those left, the ones nothing could be cast at: until when their hits change nothing.
    nothing_to_cast: BTreeMap<u32, Duration>,
    /// Of those left, the ones nothing the character did hurt or no walk reached: they stay left
    /// while they hit it.
    unhurt: BTreeSet<u32>,
    /// By monster, what the character's attacks did to it since one last did it damage.
    hurt: BTreeMap<u32, Hurt>,
    /// Hitting the Environment: each monster's hits, the walks closer for them, and the blank
    /// spells already counted on the one fought.
    env_hits: BTreeMap<u32, Vec<Duration>>,
    env_closer: BTreeMap<u32, u32>,
    env_blanks: Option<(u32, usize)>,
    /// A monster hitting the character that nothing sent reaches, though the client sees it, to
    /// step up to once.
    blocked: BTreeSet<u32>,
    /// Monsters stepped up to, until a blow lands on one or the fight takes it up anew.
    stepped_up: BTreeSet<u32>,
    /// Debuffs on each monster, by id, until when.
    debuffed: BTreeMap<u32, BTreeMap<Debuff, Duration>>,
    /// Debuffs resisted or failed on each monster, to cast again.
    retry: BTreeSet<(u32, Debuff)>,
    /// Resists and fizzles of each debuff on each monster since it last landed.
    resisted: BTreeMap<(u32, Debuff), u32>,
    /// Refusals of each debuff on each monster as out of range since one last reached it, and the
    /// nearest it was refused at.
    out_of_range: BTreeMap<(u32, Debuff), (u32, f32)>,
    /// Debuffs given up on for each monster, until when, and whether for being out of range.
    given_up: BTreeMap<(u32, Debuff), (Duration, bool)>,
    /// The monster the fight last took up.
    fought_last: Option<u32>,
    /// The spell last cast as each debuff on each monster.
    debuff_casts: BTreeMap<(u32, Debuff), DebuffCast>,
    /// Spells the server refused for their components, passed over until then.
    no_components: BTreeMap<u32, Duration>,
    /// When each monster last hurt the character.
    hurt_by: BTreeMap<u32, Duration>,
    /// The monster the stall ladder let go of, passed over until then while there is another.
    skipped: Option<(u32, Duration)>,
    /// The weapon put away to debuff, to take up again.
    put_back: Option<u32>,
    /// The weapon Auto-Heal put away, the caster it holds in its place, and whether that has
    /// been seen in hand: the next fight takes the weapon up again.
    healed_with: Option<(u32, u32, bool)>,
    /// The off hand the rule of the monster fought asks for, where it asks.
    rule_off_hand: Option<OffHand>,
    /// The shield or weapon the rule of the monster fought names for the off hand.
    rule_off_item: Option<String>,
    /// The character has Dual Wield trained.
    dual: bool,
    /// The turn made for a wall: the monster, when, and how many turns.
    wall_turn: Option<(u32, Duration, u32)>,
    /// The last turn to a monster at the character's back: which and when.
    back_turn: Option<(u32, Duration)>,
    /// When each launcher's ammunition was last changed for a better one.
    ammo_swapped: BTreeMap<u32, Duration>,
    /// The ammunition each launcher was last shooting.
    ammo_kind: BTreeMap<u32, Ammo>,
    /// The launcher whose kind ran out, and the name of what stands in for it.
    ammo_owed: Option<(u32, String)>,
    /// The Universal Quiver charm was told of in the log.
    quiver_said: bool,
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
    /// Lines for the chat not yet taken, and the picked weapon and reason of each said.
    told: Vec<String>,
    told_of: BTreeSet<(String, &'static str)>,
    /// The picked weapon that is not in the packs, and since when.
    pick_gone: Option<(String, Duration)>,
    /// Routine lines for the log not yet taken, and what each was about.
    details: Vec<String>,
    detailed: BTreeSet<(u32, String)>,
    /// When a monster of each name last struck at the character, hit or not.
    attackers: BTreeMap<String, Duration>,
    /// Each name that struck from no monster the field holds: when that began, and the last.
    unplaced: BTreeMap<String, (Duration, Duration)>,
    /// When each monster's hit was last said, by id (0 when not known) and name.
    hit_said: BTreeMap<(u32, String), Duration>,
    /// The monster that last hurt the character.
    last_hit: Option<u32>,
    /// The fight is with a melee weapon now.
    melee: bool,
    /// Whether the weapon last chosen for a monster is a caster; `None` before one was.
    casts: Option<bool>,
    /// The fight casts its attacks and has a Drain Health it can cast.
    drain_ready: bool,
    /// A monster is being fought or waits to be.
    engaged: bool,
    /// The Drain Health said to be the fight's drain.
    drain_said: Option<u32>,
    /// Each kill's line for the log, said every time.
    kill_lines: Vec<String>,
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
    /// Since when `swung` has been behind a wall.
    swung_walled: Option<Duration>,
    /// The monster whose attack a cancel beside the turn lets go of, till it is answered.
    letting_go: Option<u32>,
    /// When the attack or attack spell in flight was sent.
    attack_sent: Option<Duration>,
    /// When the power bar of the attack sent last is full, a second for the whole bar.
    bar_full: Duration,
    /// What it was made with, by id and name; `None` for bare hands.
    fought: Option<(u32, String)>,
    /// The stall ladder: the monster, its last step and when.
    stall: Option<(u32, u8, Duration)>,
    /// No stall ladder before this.
    stall_rest: Option<Duration>,
    /// When each cast answered since one last landed or was resisted was answered, the last step
    /// aside, and whether the next goes left.
    blank_casts: Vec<Duration>,
    /// The attack spells on their way, for the log line on one nothing is heard of.
    unheard: unheard::Unheard,
    resynced: Option<Duration>,
    resync_left: bool,
    /// Where the character has stood, and since when.
    stood: Option<(Place, Duration)>,
    /// When the character's body last played a motion.
    animated: Option<Duration>,
    /// The monster whose attack in flight was let go as stuck: the ladder starts at once.
    stuck: Option<u32>,
    /// How far the monster was as the ladder sent the attack again.
    walk_from: Option<(u32, f32)>,
    /// Times no walk reached each monster, and in a row with no blow between.
    no_walks: BTreeMap<u32, u32>,
    /// Monsters left because no way leads up to them: fought once in sight.
    no_way: BTreeSet<u32>,
    /// Walks up to each monster that found no way there, and when the last did: counted though
    /// the hunt walks on between them.
    wayless: BTreeMap<u32, (u32, Duration)>,
    no_walk_streak: u32,
    /// Monsters the server no longer seems to know, with where they stood; skipped until they
    /// move or the server says anything of them.
    ghosts: BTreeMap<u32, Option<Place>>,
    /// Monsters the server said were out of reach: passed over until nearer than this or then.
    reach: BTreeMap<u32, (f32, Duration)>,
    /// The landblock the character stands in, for ghosts.
    block: Option<u32>,
    /// What was taken off the off hand to hold a weapon or a caster, to put back.
    off_back: Option<u32>,
    /// The shield worn last and when, the deaths seen, and the shield worn at the last death and
    /// when it was: it may have dropped, and goes back on once it is carried again.
    off_worn: Option<(u32, Duration)>,
    off_deaths: Option<u32>,
    off_lost: Option<(u32, Duration)>,
    /// Failed wields of each weapon, and weapons resting until then.
    wield_fails: BTreeMap<u32, u32>,
    resting: BTreeMap<u32, Duration>,
    /// Of those, the ones whose wield requirement read unmet: the rest ends once it is met.
    unmet_rests: BTreeSet<u32>,
    /// The fight's last weapon swap: from what, on which monster, when.
    swapped: Option<(u32, u32, Duration)>,
    /// The swaps landed lately, for Weapon Swaps Per Minute.
    swaps: swap::SwapBook,
    /// The weapon a fight swap was sent for and the monster it is for, until it lands.
    fight_swap: Option<(u32, u32)>,
    /// Fast Weapon Swap's peace: the item it is for and when it was asked for.
    swap_peace: Option<(u32, Duration)>,
    /// The detour to a caster for debuffs.
    detour: swap::Detour,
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
    /// Where the character stands, and its heading.
    here: Option<Place>,
    heading: Option<f32>,
    /// Whether the character has War Magic and Void Magic trained, where that is known.
    schools: Option<(bool, bool)>,
    /// The scripts that choose the spells.
    scripts: ScriptSpells,
    /// The spell out is one a script chose.
    script_out: bool,
    /// Whether a caster in hand is a weapon: the character has War or Void Magic, or a drain or
    /// Harm to cast.
    caster_fights: bool,
    /// The spots a floor (lava, acid) hurt the character at this session.
    floor_hurt: Vec<Place>,
    /// The closed doors about the character this tick.
    shut_doors: Vec<Place>,
    /// The dungeon cells whose floor hurts, this tick.
    hazard_cells: BTreeSet<u32>,
    /// What the character's attack spells do to each monster, kept across sessions.
    book: kill_shot::DamageBook,
    /// The caster, monster and spell of the last bolt at each monster, and its name, for the book.
    bolted: BTreeMap<u32, (kill_shot::Key, String)>,
    /// Monsters turned from as killed by the cast in the air, and when: passed over a moment.
    predicted: BTreeMap<u32, Duration>,
    /// Monsters turned from so, until their death is heard of; one fought again after it lived,
    /// and is not predicted again for a while.
    turned_from: BTreeMap<u32, Duration>,
    lived: BTreeMap<u32, Duration>,
    /// The monster last turned from, when, and whether it is known to be alive.
    reclaim: Option<(u32, Duration, bool)>,
    /// After a kill, its corpse waited for.
    corpse_wait: Option<CorpseWait>,
    /// The death wait's learning and skips (RynthAiPlugin.DeathWait.cs).
    deaths: DeathWait,
    /// The area hunted: monsters farther across from its middle are not fought.
    bounds: Option<(Place, f32)>,
    /// The spot Camp holds and how far from it a fight is begun.
    leash: Option<(Place, f32)>,
    /// What the rules' match expressions are read against besides the monster.
    matching: Matching,
    /// Attack Through Doors (RynthAi's `CombatManager.DoorHold`, the owner 2026-12-11: a fight
    /// stuck at a closed door): the door opener has the fight's turn, and nothing is attacked;
    /// whether the hold was taken up (the server's attack let go) yet.
    door_hold: bool,
    door_held: bool,
    /// When a swing, shot or cast of the character's last hit or missed (`MsSinceSwingEvidence`).
    landed: Option<Duration>,
    /// The pull under way, and the monsters already pulled, which are fought in place.
    kite: Option<kite::Kite>,
    kited: BTreeSet<u32>,
    /// The pet summoner's state.
    summons: pets::Summoner,
    /// The missile ammunition crafter.
    fletcher: fletching::Fletcher,
    kitting: kitting::Kitting,
    /// The Chat Messages lines since the controller last asked.
    routine: Vec<(crate::activity::Routine, String)>,
    /// The spells passed over for a component, for the Out of components window, and when the
    /// debuffs were last looked over for one.
    short_spells: crate::components::PassedSpells,
    short_debuffs_at: Option<Duration>,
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
    /// It took the place of a monster still alive.
    switched: bool,
    /// Its health and when it last changed.
    health: Option<f32>,
    health_at: Duration,
    /// When the fight last took a step against it.
    stepped: Duration,
    failed: u32,
    /// Since when attacks at it did not leave the client, or since that last counted as a failure.
    unsent: Option<Duration>,
    /// When it was last heard of: hit, missed, resisted or debuffed, or the fight began.
    heard: Duration,
    /// When the server last said anything of it, and when it last moved, and where to.
    spoke: Duration,
    moved: Duration,
    place: Option<Place>,
    /// When attacks at it were answered since it was last heard of.
    answered: Vec<Duration>,
    /// When the first attack since it was last heard of went out, and the last.
    attacking: Option<Duration>,
    last_attack: Option<Duration>,
    /// Since when it has been out of sight, and out of the field.
    unseen: Option<Duration>,
    missing: Option<Duration>,
}

/// What the character's attacks did to one monster since one last did it damage.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Hurt {
    /// When a blow or spell last did it damage.
    at: Option<Duration>,
    /// Hits on it for no damage, and attacks at it answered, since then.
    zero_hits: u32,
    attacks: u32,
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
        using: None,
        silent: BTreeMap::new(),
        nothing_to_cast: BTreeMap::new(),
        unhurt: BTreeSet::new(),
        hurt: BTreeMap::new(),
        env_hits: BTreeMap::new(),
        env_closer: BTreeMap::new(),
        env_blanks: None,
        blocked: BTreeSet::new(),
        stepped_up: BTreeSet::new(),
        debuffed: BTreeMap::new(),
        retry: BTreeSet::new(),
        resisted: BTreeMap::new(),
        out_of_range: BTreeMap::new(),
        given_up: BTreeMap::new(),
        fought_last: None,
        debuff_casts: BTreeMap::new(),
        no_components: BTreeMap::new(),
        hurt_by: BTreeMap::new(),
        skipped: None,
        put_back: None,
        healed_with: None,
        rule_off_hand: None,
        rule_off_item: None,
        dual: false,
        wall_turn: None,
        back_turn: None,
        ammo_swapped: BTreeMap::new(),
        ammo_kind: BTreeMap::new(),
        ammo_owed: None,
        quiver_said: false,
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
        told: Vec::new(),
        told_of: BTreeSet::new(),
        pick_gone: None,
        details: Vec::new(),
        detailed: BTreeSet::new(),
        attackers: BTreeMap::new(),
        unplaced: BTreeMap::new(),
        hit_said: BTreeMap::new(),
        last_hit: None,
        melee: true,
        casts: None,
        drain_ready: false,
        engaged: false,
        drain_said: None,
        kill_lines: Vec::new(),
        killed_at: None,
        last_spell: None,
        idle: None,
        peace_tries: 0,
        peace_next: Duration::ZERO,
        now: Duration::ZERO,
        swung: None,
        swung_walled: None,
        letting_go: None,
        attack_sent: None,
        bar_full: Duration::ZERO,
        fought: None,
        stall: None,
        stall_rest: None,
        blank_casts: Vec::new(),
        unheard: unheard::Unheard::default(),
        resynced: None,
        resync_left: false,
        stood: None,
        animated: None,
        stuck: None,
        walk_from: None,
        no_walks: BTreeMap::new(),
        no_way: BTreeSet::new(),
        wayless: BTreeMap::new(),
        no_walk_streak: 0,
        ghosts: BTreeMap::new(),
        reach: BTreeMap::new(),
        block: None,
        off_back: None,
        off_worn: None,
        off_deaths: None,
        off_lost: None,
        wield_fails: BTreeMap::new(),
        resting: BTreeMap::new(),
        unmet_rests: BTreeSet::new(),
        swapped: None,
        swaps: swap::SwapBook::default(),
        fight_swap: None,
        swap_peace: None,
        detour: swap::Detour::default(),
        dealt: BTreeMap::new(),
        learned: BTreeMap::new(),
        health_now: BTreeMap::new(),
        sized: BTreeSet::new(),
        passed: BTreeSet::new(),
        here: None,
        heading: None,
        schools: None,
        scripts: ScriptSpells::default(),
        script_out: false,
        caster_fights: true,
        floor_hurt: Vec::new(),
        shut_doors: Vec::new(),
        hazard_cells: BTreeSet::new(),
        book: kill_shot::DamageBook::default(),
        bolted: BTreeMap::new(),
        predicted: BTreeMap::new(),
        turned_from: BTreeMap::new(),
        lived: BTreeMap::new(),
        reclaim: None,
        corpse_wait: None,
        deaths: DeathWait::default(),
        bounds: None,
        leash: None,
        matching: Matching::default(),
        door_hold: false,
        door_held: false,
        landed: None,
        kite: None,
        kited: BTreeSet::new(),
        summons: pets::Summoner::default(),
        fletcher: fletching::Fletcher::default(),
        kitting: kitting::Kitting::default(),
        routine: Vec::new(),
        short_spells: crate::components::PassedSpells::default(),
        short_debuffs_at: None,
    }));
    (
        vec![Box::new(AutoCombat { s: Rc::clone(&s) })],
        CombatHandle { s },
    )
}

/// The client's hold on Auto-Combat: its rules, the weakness table, and the Test button.
#[derive(Debug, Clone)]
pub struct CombatHandle {
    s: Shared,
}

impl CombatHandle {
    /// The scripts' hold on the spells, which Auto-Heal and the client share.
    #[must_use]
    pub fn scripts(&self) -> ScriptSpells {
        self.s.borrow().scripts.clone()
    }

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

    /// The monsters whose line of sight is looked at anew each time the field is read: the one
    /// fought, and the one the server may still attack.
    #[must_use]
    pub fn watched(&self) -> [Option<u32>; 2] {
        let s = self.s.borrow();
        [s.target.as_ref().map(|t| t.id), s.swung]
    }

    /// How high up each monster's body a missile would be aimed now, as a share of its height, with
    /// a missile weapon in hand.
    #[must_use]
    pub fn missile_aims(&self, field: &Field, c: Option<&Character>) -> BTreeMap<u32, f32> {
        let s = self.s.borrow();
        let missile = |w: &&Weapon| matches!(w.arm, Arm::Missile | Arm::Thrown);
        let Some(held) = field.held().filter(missile) else {
            return BTreeMap::new();
        };
        let aim = |m: &Monster| {
            let rule = s.settings.rules.rule_of(m, &s.matching);
            match s.blow(m.id, rule, Some(held), c, s.now).0 {
                Height::High => 1.0,
                Height::Medium => 0.5,
                Height::Low => 1.0 / 3.0,
            }
        };
        field.monsters.iter().map(|m| (m.id, aim(m))).collect()
    }

    /// How the Dirty Fighting rotation stands, on the monster fought where there is one.
    #[must_use]
    pub fn dirty_fighting(
        &self,
        field: Option<&Field>,
        c: Option<&Character>,
        now: Duration,
    ) -> power::Rotation {
        let s = self.s.borrow();
        let set = &s.settings;
        let target = s.target.as_ref().map(|t| {
            let m = field.and_then(|f| f.monster(t.id));
            let next = m.filter(|_| set.dirty_fighting).map(|m| {
                let rule = set.rules.rule_of(m, &s.matching);
                s.blow(t.id, rule, field.and_then(Field::held), c, now).0
            });
            let left = |h: &Height| (*h, s.afflicted.left(t.id, *h, now));
            power::Struck {
                name: t.name.clone(),
                effects: set.dirty_fighting_order.iter().map(left).collect(),
                next,
            }
        });
        power::Rotation {
            on: set.dirty_fighting,
            order: set.dirty_fighting_order.clone(),
            then: set.dirty_fighting_then,
            target,
        }
    }

    /// Attack Through Doors: while `on`, the door opener has the fight's turn: nothing is
    /// attacked, and the server's attack is let go of once (`CombatManager.DoorHold`).
    pub fn hold_for_door(&self, on: bool) {
        self.s.borrow_mut().door_hold = on;
    }

    /// Whether a hold for a door is asked for.
    #[must_use]
    pub fn door_hold_asked(&self) -> bool {
        self.s.borrow().door_hold
    }

    /// Whether the fight is holding for a door.
    #[must_use]
    pub fn door_held(&self) -> bool {
        self.s.borrow().door_held
    }

    /// Whether a monster struck at the character within [`HURT_WITHIN`] of `now`, hit or not.
    #[must_use]
    pub fn struck_lately(&self, now: Duration) -> bool {
        let s = self.s.borrow();
        s.attackers
            .values()
            .any(|t| now.saturating_sub(*t) < HURT_WITHIN)
    }

    /// How long since a swing, shot or cast of the character's hit or missed, at `now`; `None`
    /// when none has yet (`MsSinceSwingEvidence`).
    #[must_use]
    pub fn since_landed(&self, now: Duration) -> Option<Duration> {
        self.s.borrow().landed.map(|t| now.saturating_sub(t))
    }

    /// The weapon or caster of the last attack or attack spell, by id and name; `None` for bare
    /// hands.
    #[must_use]
    pub fn fought_with_last(&self) -> Option<(u32, String)> {
        self.s.borrow().fought.clone()
    }

    /// Whether anything carried is a weapon the fight could take up: one whose requirements are
    /// met, a launcher with ammunition, or a caster with an attack spell to cast.
    #[must_use]
    pub fn armed(&self, field: &Field, c: Option<&Character>) -> bool {
        let s = self.s.borrow();
        let casts = !s.cast_types(field, c).is_empty();
        field.weapons.iter().any(|w| {
            w.unmet.is_none()
                && s.pickable(w)
                && match w.arm {
                    Arm::Caster => casts,
                    Arm::Missile => {
                        w.ammo == 0
                            || field.quiver
                            || field.ammo.iter().any(|a| a.kind == w.ammo && a.count > 0)
                    }
                    Arm::Melee | Arm::Thrown => true,
                }
        })
    }

    /// The player changed the rules.
    pub fn set_rules(&self, rules: MonsterRules) {
        self.s.borrow_mut().settings.rules = rules;
    }

    pub fn set_settings(&self, settings: CombatSettings) {
        self.s.borrow_mut().settings = settings;
    }

    /// What the character's attack spells were learned to do, as kept from earlier sessions.
    pub fn set_damage_book(&self, book: kill_shot::DamageBook) {
        self.s.borrow_mut().book = book;
    }

    /// The damage book as lines to keep, when it learned anything since it was last kept.
    #[must_use]
    pub fn damage_book_to_keep(&self) -> Option<String> {
        let mut s = self.s.borrow_mut();
        s.book.changed().then(|| {
            s.book.saved();
            s.book.write()
        })
    }

    /// Where a rule set to pick its damage type looks.
    pub fn set_weaknesses(&self, table: Box<dyn Weaknesses>) {
        self.s.borrow_mut().table = table;
    }

    /// Fight only monsters within `radius` metres across of `centre` or within [`BOUNDS_NEAR`]
    /// of the character, or anywhere with `None`.
    pub fn set_bounds(&self, bounds: Option<(Place, f32)>) {
        self.s.borrow_mut().bounds = bounds;
    }

    /// Begin fights only within `radius` metres across of the spot held, or anywhere with `None`
    /// (RynthAi's Camp, Fight Radius). The one being fought and the one selected are kept.
    pub fn set_leash(&self, leash: Option<(Place, f32)>) {
        self.s.borrow_mut().leash = leash;
    }

    #[must_use]
    pub fn leash(&self) -> Option<(Place, f32)> {
        self.s.borrow().leash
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

    /// The pets carried and out, for the Pets tab and the Mini Remote.
    #[must_use]
    pub fn pets_now(&self, field: &Field) -> PetsNow {
        self.s.borrow().pets_now(field)
    }

    /// A press of the Pets tab's Summon or Despawn, done at the next chance whether Auto-Combat
    /// runs or not.
    pub fn press_pet(&self, press: PetPress) {
        self.s.borrow_mut().press_pet(press);
    }

    /// Whether the healing or cosmetic pet or a press wants the pets watched.
    #[must_use]
    pub fn pets_wanted(&self) -> bool {
        self.s.borrow().care_wanted()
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
            } else if weapon.is_some_and(|w| w.arm != Arm::Caster && w.strikes() & d.mask() != 0) {
                "the weapon's own, with nothing known of the monster"
            } else {
                "the first of the fixed order you can strike with"
            };
            match s
                .cast_element(monster, rule, field, c, damage)
                .filter(|t| *t != d)
                .zip(field.held())
            {
                Some((own, w)) => {
                    out.push(format!(
                        "Damage: {}, the {}'s own element. With nothing known of the monster, a caster in your hands casts its own element.",
                        own.name().to_lowercase(),
                        w.name
                    ));
                    out.push(format!(
                        "The pick would be {}, {how}. A rule set to {0} casts it from any caster.",
                        d.name().to_lowercase()
                    ));
                }
                None => {
                    out.push(format!("Damage: {}, {how}.", d.name().to_lowercase()));
                    // The held caster's own element, when the pick passes it over.
                    let held = field.held().filter(|w| w.arm == Arm::Caster);
                    if let Some((w, own)) = held
                        .and_then(|w| caster_element(w).map(|o| (w, o)))
                        .filter(|(_, o)| *o != d && rule.damage.is_none())
                    {
                        if let (Some(dv), Some(ov)) = (
                            s.spell_worth(monster, Some(w), d),
                            s.spell_worth(monster, Some(w), own),
                        ) {
                            out.push(format!(
                                "{} gets {:.0} percent through. {}, the {}'s element, gets {:.0} percent through with the caster's bonus counted.",
                                d.name(),
                                dv * 100.0,
                                own.name(),
                                w.name,
                                ov * 100.0
                            ));
                        }
                    }
                }
            }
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

    fn fights_with_magic(&self) -> Option<bool> {
        self.s.try_borrow().ok()?.casts
    }

    fn put_away(&self, weapon: u32, caster: u32) {
        if let Ok(mut s) = self.s.try_borrow_mut() {
            s.healed_with = Some((weapon, caster, false));
        }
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
        self.heading = w.heading;
        if let Some(f) = w.field.as_deref() {
            self.see_healed_with(f);
        }
        self.shut_doors = w.field.as_deref().map_or_else(Vec::new, |f| {
            f.fixtures
                .iter()
                .filter(|x| x.kind == FixtureKind::Door { open: false })
                .map(|x| x.place)
                .collect()
        });
        self.hazard_cells = w
            .field
            .as_deref()
            .map(|f| f.hazard_cells.clone())
            .unwrap_or_default();
        self.schools = w.character.as_deref().map(|c| {
            (
                c.skill(School::War.skill()).trained,
                c.skill(School::Void.skill()).trained,
            )
        });
        self.dual = (w.character.as_deref()).is_some_and(|c| c.skill(DUAL_WIELD).trained);
        self.caster_fights = self.schools.is_none_or(|(war, void)| war || void)
            || self.scripts.held(Kind::Attack)
            || w.field.as_deref().is_some_and(|f| {
                f.spells.iter().any(|sp| {
                    matches!(sp.kind, SpellKind::Drain(_) | SpellKind::Harm)
                        && self.castable(sp, w.character.as_deref())
                })
            });
        if let Some(p) = w.position.filter(|_| !w.hazard_hits.is_empty()) {
            if !self.floor_hurt.iter().any(|h| h.distance(&p) < 1.0) {
                self.floor_hurt.push(p);
            }
        }
        if let Some(p) = w.position {
            if self
                .stood
                .is_none_or(|(at, _)| at.distance(&p) > STOOD_WITHIN)
            {
                self.stood = Some((p, now));
            }
        }
        if w.character.as_ref().is_some_and(|c| c.animating) {
            self.animated = Some(now);
        }
        self.no_components.retain(|_, until| now < *until);
        if let Some(f) = &w.field {
            let met = |id: &u32| f.weapons.iter().any(|w| w.id == *id && w.unmet.is_none());
            self.unmet_rests.retain(|id| {
                if met(id) {
                    self.resting.remove(id);
                }
                !met(id)
            });
        }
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
            if let CombatEvent::Damage {
                side: Side::Dealt,
                other: Some(id),
                amount,
                ..
            } = e
            {
                let h = self.hurt.entry(*id).or_default();
                if *amount > 0 {
                    *h = Hurt {
                        at: Some(now),
                        ..Hurt::default()
                    };
                } else {
                    h.zero_hits += 1;
                }
            }
            let (named, word) = heard_of(e);
            if word {
                self.landed = Some(now);
                self.blank_casts.clear();
                self.no_walk_streak = 0;
            }
            if let Some(id) = named {
                self.ghosts.remove(&id);
                if word {
                    self.unheard.heard(id);
                    self.no_walks.remove(&id);
                    self.silent.remove(&id);
                    self.stepped_up.remove(&id);
                }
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
        self.details
            .extend(self.unheard.due(w.field.as_deref(), now));
        // A monster turned from as killed that is hit, resists or evades after is alive: a target
        // again at once (a killing blow sends no damage line).
        for e in &w.combat {
            let (CombatEvent::Damage {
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
            }) = e
            else {
                continue;
            };
            if self.predicted.remove(id).is_some() {
                let name = w
                    .field
                    .as_deref()
                    .and_then(|f| f.monster(*id))
                    .map_or_else(|| "the monster".to_owned(), |m| m.name.clone());
                self.details.push(format!(
                    "{name} was to die of the cast in the air, but it is still alive: a target again."
                ));
                self.alive_after_swap(*id, now);
            }
        }
        for e in &w.combat {
            match e {
                CombatEvent::Kill { id, name, own } => {
                    self.afflicted.forget(*id);
                    self.dead.insert(*id);
                    self.debuffed.remove(id);
                    self.predicted.remove(id);
                    self.turned_from.remove(id);
                    if self.reclaim.is_some_and(|(r, ..)| r == *id) {
                        self.reclaim = None;
                    }
                    let bolted = self.bolted.remove(id);
                    if let (Some((key, _)), Some((_, casts)), true) =
                        (bolted, self.dealt.get(id), *own)
                    {
                        self.book.kill(key, name, *casts);
                    }
                    // A pet's blows are not the character's, so a kill fought with a pet out
                    // teaches no health, as in RynthAi.
                    let with_pet = self.summons.fought_with_pet.remove(id) || self.pet_out();
                    if let Some((damage, casts)) = self.dealt.remove(id).filter(|_| *own) {
                        if damage > 0.0 && !with_pet {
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
                            self.corpse_wait = wait.map(|d| CorpseWait {
                                name: name.clone(),
                                about,
                                killed: now,
                                until: now + d,
                                came: None,
                            });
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
                    name,
                } => {
                    for ((m, _), cast) in &mut self.debuff_casts {
                        if m == id {
                            cast.untold = None;
                        }
                    }
                    if let Some((m, d)) = self.last_debuff.take_if(|(m, _)| m == id) {
                        self.out_of_range.remove(&(m, d));
                        self.debuff_missed(m, d, name, now, DebuffMiss::Resisted);
                    }
                }
                CombatEvent::Landed {
                    other: Some(id),
                    spell,
                    ..
                } => self.debuffs_landed(|m, cast| m == *id && cast.spell == *spell),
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
                    spell,
                    ..
                } => {
                    #[allow(clippy::cast_precision_loss)]
                    let a = *amount as f32;
                    self.dealt.entry(*id).or_default().0 += a;
                    if self.pet_out() {
                        if self.summons.fought_with_pet.len() > 256 {
                            self.summons.fought_with_pet.clear();
                        }
                        self.summons.fought_with_pet.insert(*id);
                    }
                    self.kite_tagged(*id);
                    if let (Some(_), Some((key, name))) = (spell, self.bolted.get(id)) {
                        let (key, name) = (key.clone(), name.clone());
                        self.book.hit(key, &name, a);
                    }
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
        // The server takes no spell at the monster cast at (RynthAi's CastRefusal).
        if let Some((id, name)) = self.last_spell.and_then(|(_, id)| {
            let m = w.field.as_deref()?.monster(id)?;
            (w.fight_lines.iter().any(|l| refused_at(l, &m.name))).then(|| (id, m.name.clone()))
        }) {
            let why = "the server does not allow spells on this target.";
            self.leave_for(id, &name, now, NO_SPELLS_FOR, why);
        }
        // A missile that struck a wall or an object counts against the monster it was sent at.
        let shooting = w
            .field
            .as_deref()
            .and_then(Field::held)
            .is_some_and(|h| matches!(h.arm, Arm::Missile | Arm::Thrown));
        if shooting && self.settings.env.missile != EnvResponse::Off {
            let at = self.swung.or_else(|| self.target.as_ref().map(|t| t.id));
            if let Some(id) = at {
                for _ in w
                    .fight_lines
                    .iter()
                    .filter(|l| l.starts_with(MISSILE_ENV_LINE))
                {
                    self.env_hit(id, now);
                }
            }
        }
        self.debuffs_landed(|_, cast| cast.untold.is_some_and(|t| now >= t));
        // A monster gone from sight is forgotten, save that it died.
        if let Some(f) = &w.field {
            let seen: BTreeSet<u32> = f.monsters.iter().map(|m| m.id).collect();
            self.env_hits.retain(|id, _| seen.contains(id));
            self.env_closer.retain(|id, _| seen.contains(id));
            self.debuffed.retain(|id, _| seen.contains(id));
            self.retry.retain(|(id, _)| seen.contains(id));
            self.resisted.retain(|(id, _), _| seen.contains(id));
            self.debuff_casts.retain(|(id, _), _| seen.contains(id));
            self.out_of_range.retain(|(id, _), _| seen.contains(id));
            self.debuffs_in_range_again(f, now);
            self.hurt_by
                .retain(|id, t| seen.contains(id) && now.saturating_sub(*t) < HURT_WITHIN);
            let unreached = &self.unreached;
            let no_way = &self.no_way;
            self.left.retain(|id, (until, _)| {
                if no_way.contains(id) && f.monster(*id).is_some_and(Monster::seen) {
                    return false;
                }
                let hidden = unreached.get(id).is_some_and(|end| now < *end)
                    && f.monster(*id).is_some_and(|m| m.in_sight == Some(false));
                seen.contains(id) && (now < *until || hidden)
            });
            let left = &self.left;
            self.unreached.retain(|id, _| left.contains_key(id));
            self.unhurt.retain(|id| left.contains_key(id));
            self.no_way.retain(|id| left.contains_key(id));
            self.nothing_to_cast.retain(|id, _| left.contains_key(id));
            self.hurt.retain(|id, _| seen.contains(id));
            self.silent.retain(|id, _| seen.contains(id));
            self.no_walks.retain(|id, _| seen.contains(id));
            self.wayless.retain(|id, _| seen.contains(id));
            self.dead
                .retain(|id| seen.contains(id) || self.killed.contains(id));
            self.reach.retain(|id, _| seen.contains(id));
            self.dealt
                .retain(|id, _| seen.contains(id) || self.dead.contains(id));
            self.bolted
                .retain(|id, _| seen.contains(id) || self.dead.contains(id));
            // Past its moment a monster turned from as killed that is still about lived.
            let over: Vec<u32> = self
                .predicted
                .iter()
                .filter(|(_, at)| now.saturating_sub(**at) >= PREDICTED_PASS)
                .map(|(id, _)| *id)
                .collect();
            for id in over {
                self.predicted.remove(&id);
                if seen.contains(&id) && !self.dead.contains(&id) {
                    self.alive_after_swap(id, now);
                }
            }
            self.turned_from
                .retain(|_, at| now.saturating_sub(*at) < PREDICTION_MEMORY);
            self.lived
                .retain(|_, at| now.saturating_sub(*at) < PREDICTION_MEMORY);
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
            self.off_hand_after_death(f, w.deaths, now);
        }
        self.attackers
            .retain(|_, t| now.saturating_sub(*t) < HURT_WITHIN);
        if let Some(f) = w.field.as_deref() {
            self.unseen_senders(f, now);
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
                && matches!(self.main_kind(f), None | Some(Arm::Caster))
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
                format!(" ({} meters off)", m.distance.round())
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
        // A trap has no body to come into view: standing still would keep the character by it.
        if name.is_empty()
            || name.ends_with(" Trap")
            || id.is_some_and(|id| f.monster(id).is_some())
        {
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
                "no {name} is known within {ON_YOU} meters (nearest {} m)",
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

    /// For each name that struck lately from where the field holds no monster, with none of the
    /// name in sight to fight, the log says automation stands still. A monster out of sight
    /// stands in for no such sender: as in RynthAi, none is fought until it is in sight.
    fn unseen_senders(&mut self, f: &Field, now: Duration) {
        self.unplaced
            .retain(|_, (_, last)| now.saturating_sub(*last) < HURT_WITHIN);
        let names: Vec<String> = self.attackers.keys().cloned().collect();
        for name in names {
            let Some((since, _)) = self.unplaced.get(&name).copied() else {
                continue;
            };
            let fought = f
                .monsters
                .iter()
                .any(|o| o.name == name && o.seen() && self.free(o));
            if !fought {
                let kind = format!("{name} {}", since.as_millis());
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
            && self.stocked(sp, c)
            && self.leveled(sp, c)
            && c.is_some_and(|c| {
                let k = c.skill(sp.school.skill());
                k.trained
                    && crate::heal::spell_chance(k.current, sp.difficulty) >= MIN_CHANCE
                    && !c.spends_reserve(sp.mana)
            })
    }

    /// Whether the components of `sp` are carried, as far as the pack shows and the server said.
    fn stocked(&self, sp: &CombatSpell, c: Option<&Character>) -> bool {
        !self.no_components.contains_key(&sp.id)
            && c.is_none_or(|c| crate::components::lacking(c, sp.id).is_none())
    }

    /// `wanted` was passed over for its components, if it was, and `cast` goes for it.
    fn note_short(
        &mut self,
        c: &Character,
        wanted: &CombatSpell,
        cast: Option<&CombatSpell>,
        now: Duration,
    ) {
        if cast.is_some_and(|sp| sp.id == wanted.id) || self.stocked(wanted, Some(c)) {
            return;
        }
        let instead = match cast {
            Some(sp) if sp.kind == wanted.kind && sp.level < wanted.level => LOWER_LEVEL,
            Some(sp) if sp.kind == wanted.kind => OTHER_LEVEL,
            Some(_) => OTHER_SPELL,
            None => NOT_CAST,
        };
        self.short_spells
            .note(Some(c), (wanted.id, &wanted.name), instead, now);
    }

    /// The server refused `spell` for a component.
    fn refused_short(&mut self, spell: u32, field: &Field, c: Option<&Character>, now: Duration) {
        self.no_components.insert(spell, now + NO_COMPONENTS_FOR);
        if let Some(sp) = field.spells.iter().find(|sp| sp.id == spell) {
            self.short_spells
                .note(c, (spell, &sp.name), LOWER_LEVEL, now);
        }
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
        (!self.hit_past(bar, m)).then_some(bar)
    }

    /// Whether `m` hitting the character gets it past `bar`: not when it was left because
    /// nothing the character did hurt it or its rule only debuffs it, nor for a moment after
    /// nothing could be cast at it.
    fn hit_past(&self, bar: Bar, m: &Monster) -> bool {
        bar.gives_way()
            && self.attacking_you(m)
            && !(bar == Bar::Left
                && (self.unhurt.contains(&m.id)
                    || self
                        .nothing_to_cast
                        .get(&m.id)
                        .is_some_and(|t| self.now < *t)
                    || !self.settings.rules.fought_of(m, &self.matching).attack))
    }

    /// The first thing that would pass `m` over, whoever it is hitting.
    fn bar_of(&self, m: &Monster, past: f32, margin: f32) -> Option<Bar> {
        if self.dead.contains(&m.id) || m.health.is_some_and(|h| h <= 0.0) {
            return Some(Bar::Dead);
        }
        if self
            .predicted
            .get(&m.id)
            .is_some_and(|at| self.now.saturating_sub(*at) < PREDICTED_PASS)
        {
            return Some(Bar::Predicted);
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
            .filter(|_| m.distance > BOUNDS_NEAR)
            .is_some_and(|(c, r)| m.place.as_ref().is_some_and(|p| p.across(c) > r + margin))
        {
            return Some(Bar::Bounds);
        }
        // The one being fought is asked about with twice the margin, and kept.
        if margin < 2.0 * BOUND_MARGIN && self.past_leash(m) {
            return Some(Bar::Camp);
        }
        if self.stands_in_hurt(m) {
            return Some(Bar::InHurt);
        }
        if self.by_floor_hurt(m) {
            return Some(Bar::Hurt);
        }
        if self.door_between(m) {
            return Some(Bar::Door);
        }
        if self.wall_between(m) {
            return Some(Bar::Window);
        }
        None
    }

    /// Whether `m` stands past Camp's Fight Radius of the spot held.
    fn past_leash(&self, m: &Monster) -> bool {
        self.leash
            .as_ref()
            .is_some_and(|(c, r)| m.place.as_ref().is_some_and(|p| p.across(c) > *r))
    }

    /// Whether `m`, to be fought in melee, stands across a building's wall and farther than a
    /// blow reaches through a doorway, as RynthAi's MeleeAcrossDoorwayM: one of the two is in a
    /// building's room and the other outside. A window shows it, but the way in is a door.
    fn wall_between(&self, m: &Monster) -> bool {
        let (Some(h), Some(p)) = (self.here, m.place) else {
            return false;
        };
        let inside = |p: Place| p.cell & 0xFFFF >= 0x0100;
        m.distance > ACROSS_DOORWAY && inside(h) != inside(p) && self.melee_for(m)
    }

    /// Whether a closed door stands near the straight line to `m`, strictly between the two and
    /// at about their height, as RynthAi's ClosedDoorBetween: the sight check sees only the
    /// dungeon's walls, where a doorway is an opening, so bolts went into a shut gate. Melee
    /// within [`SightRules::MELEE_THROUGH`] with Melee through walls on is let be.
    fn door_between(&self, m: &Monster) -> bool {
        if self.shut_doors.is_empty() {
            return false;
        }
        let (Some(h), Some(p)) = (self.here, m.place) else {
            return false;
        };
        if self.settings.sight.melee_through_walls
            && m.distance <= SightRules::MELEE_THROUGH
            && self.melee_for(m)
        {
            return false;
        }
        let (ax, ay, az) = h.global();
        let (bx, by, bz) = p.global();
        let (dx, dy) = (bx - ax, by - ay);
        let len2 = dx * dx + dy * dy;
        if len2 < 1e-6 {
            return false;
        }
        let len = len2.sqrt();
        self.shut_doors.iter().any(|d| {
            let (sx, sy, sz) = d.global();
            let t = ((sx - ax) * dx + (sy - ay) * dy) / len2;
            let along = t * len;
            let (ex, ey) = (ax + dx * t - sx, ay + dy * t - sy);
            along > DOOR_END_CLEAR
                && along < len - DOOR_END_CLEAR
                && ex * ex + ey * ey <= DOOR_ACROSS * DOOR_ACROSS
                && (sz - (az + (bz - az) * t)).abs() <= DOOR_HEIGHT
        })
    }

    /// Whether `m` stands in lava, acid or the like, to be fought in melee, with
    /// [`CombatSettings::melee_off_hazards`]: in a dungeon cell whose floor hurts that the
    /// character is not in, or on a spot where the floor hurt the character. Near or far, hitting
    /// the character or not, as the swing would step into it. A cell may be marked for one pool
    /// in a room, so in the character's own cell only the spots count. A caster or an archer
    /// reaches one in sight from where it stands.
    fn stands_in_hurt(&self, m: &Monster) -> bool {
        self.settings.melee_off_hazards
            && self.melee_for(m)
            && m.place.is_some_and(|p| {
                (self.hazard_cells.contains(&p.cell) && self.here.is_none_or(|h| h.cell != p.cell))
                    || self
                        .floor_hurt
                        .iter()
                        .any(|s| (s.z - p.z).abs() < 3.0 && p.across(s) < FLOOR_HURT_NEAR)
            })
    }

    /// Whether reaching `m` would walk the character onto a floor that hurt it (lava, acid): a
    /// melee fight, when it stands on such a spot or the straight way to it crosses one. One within [`FLOOR_HURT_REACH`] is struck without a walk,
    /// and a spot the character stands on is Escape Hazards' to get it off.
    fn by_floor_hurt(&self, m: &Monster) -> bool {
        if self.floor_hurt.is_empty() || m.distance <= FLOOR_HURT_REACH {
            return false;
        }
        let (Some(h), Some(p)) = (self.here, m.place) else {
            return false;
        };
        if !self.melee_for(m) {
            return false;
        }
        self.floor_hurt.iter().any(|s| {
            (s.z - h.z).abs() < 3.0
                && h.across(s) > FLOOR_HURT_NEAR
                && off_way(&h, &p, s) <= FLOOR_HURT_NEAR
        })
    }

    /// What passes `m` over, in words.
    fn bar_words(&self, bar: Bar, m: &Monster) -> String {
        match bar {
            Bar::Dead => "it is dead".into(),
            Bar::Far => format!("it is farther than {} meters", self.settings.range.round()),
            Bar::Ghost => "it seems to be gone from the server".into(),
            Bar::Left => match self.left.get(&m.id) {
                Some((_, why)) => format!("it is left alone ({})", why.trim_end_matches('.')),
                None => "it is left alone".into(),
            },
            Bar::Reach => "the server said it is out of reach".into(),
            Bar::Floor => "it is on another floor".into(),
            Bar::Bounds => "it is outside the area hunted".into(),
            Bar::Camp => "it is outside Camp's Fight Radius".into(),
            Bar::Hurt => "the path crosses a hazardous floor".into(),
            Bar::Door => "a closed door stands between".into(),
            Bar::Window => "a building wall blocks the target".into(),
            Bar::InHurt => "it stands on a floor that hurts".into(),
            Bar::Predicted => "it should be dead of the cast in the air".into(),
            Bar::Hidden => "it is out of sight".into(),
            Bar::Ignored => "its rule says to leave it alone".into(),
        }
    }

    /// Whether `m` is hitting the character and can be reached: a monster of its name struck at
    /// it within [`HURT_WITHIN`], and `m` stands within [`ON_YOU`], in sight, and (unless it is
    /// the one the hit was put down to) on the character's floor. The server names an attacker
    /// only by name, so one of that name behind a wall or on another floor is not taken for it.
    fn attacking_you(&self, m: &Monster) -> bool {
        m.distance <= ON_YOU
            && self.attackers.contains_key(&m.name)
            && m.seen()
            && (self.hurting(m.id, self.now) || !self.apart(m))
    }

    /// Follow the caster Auto-Heal holds: over once anything else is in hand again.
    fn see_healed_with(&mut self, field: &Field) {
        let Some((weapon, caster, seen)) = self.healed_with else {
            return;
        };
        let held = field.held().map(|w| w.id);
        if held == Some(caster) {
            self.healed_with = Some((weapon, caster, true));
        } else if held.is_some_and(|h| seen || h != weapon) {
            self.healed_with = None;
            self.put_back = self.put_back.filter(|b| *b != weapon);
        }
    }

    /// At a monster, the weapon Auto-Heal put away counts as the one in hand: the caster in its
    /// place is no choice of the player's.
    fn weapon_after_heal(&mut self, rule: &MonsterRule, field: &Field) {
        if let Some((weapon, _, true)) = self.healed_with {
            if self.put_back.is_none() && !rule.style.casts() {
                self.put_back = Some(weapon).filter(|w| {
                    field
                        .weapons
                        .iter()
                        .any(|x| x.id == *w && x.arm != Arm::Caster && self.usable(x, field))
                });
            }
        }
    }

    /// Whether `m` stands on another floor or a ledge for a melee fight: far above or below the
    /// character and steeply, or indoors in another cell by a floor's height. A caster or an
    /// archer reaches it in sight.
    fn elsewhere(&self, m: &Monster) -> bool {
        self.melee_for(m) && self.apart(m)
    }

    /// Whether `m` is fought in melee: its rule's style, or the weapon in hand for one set to
    /// either.
    fn melee_for(&self, m: &Monster) -> bool {
        match self.settings.rules.fought_of(m, &self.matching).style {
            Style::Melee => true,
            Style::Auto => self.melee,
            _ => false,
        }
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

    /// How a monster ranks among those of its priority, the least first, and ties go to the
    /// nearer (RynthAi's SchemeKey and BetterCandidate).
    fn rank(&self, m: &Monster) -> (f32, f32) {
        match self.settings.ranking {
            Ranking::Nearest => (m.distance, m.distance),
            Ranking::Weakest => (m.health.unwrap_or(1.0), m.distance),
            Ranking::Farthest => (-m.distance, m.distance),
            Ranking::LeastTurning => (self.turn_to(m), m.distance),
            Ranking::Attacker => (if self.hitting(m) { 0.0 } else { 1.0 }, m.distance),
        }
    }

    /// How far the character turns to face `m`, degrees; all the way round where that isn't
    /// known.
    fn turn_to(&self, m: &Monster) -> f32 {
        match (self.here, self.heading, m.place) {
            (Some(here), Some(heading), Some(there)) => off_by(bearing(here, there), heading),
            _ => 180.0,
        }
    }

    /// Whether `b` ranks clearly better than `cur`, the one fought, by the ranking's margin.
    fn clearly_better(&self, b: &Monster, cur: &Monster) -> bool {
        let by = |margin: f32| self.rank(cur).0 - self.rank(b).0 >= margin;
        match self.settings.ranking {
            Ranking::Nearest | Ranking::Farthest => by(NEARER_BY),
            Ranking::Weakest => by(WEAKER_BY),
            Ranking::LeastTurning => by(TURNS_LESS_BY),
            Ranking::Attacker => self.hitting(b) && !self.hitting(cur),
        }
    }

    /// A monster turned from as killed is alive: the fight may go back to it for a while.
    fn alive_after_swap(&mut self, id: u32, now: Duration) {
        match self.reclaim {
            Some((r, at, _)) if r == id && now.saturating_sub(at) <= RECLAIM_WINDOW => {
                self.reclaim = Some((r, at, true));
            }
            Some((r, ..)) if r == id => self.reclaim = None,
            _ => {}
        }
    }

    /// Whether the cast of `spell` the server just took at `id` should kill it, as RynthAi's
    /// EvaluateKillShot: the casts it has had are as many as kill one of its kind on average,
    /// or the health it has left is within one cast, and nothing it is known to have left says
    /// otherwise. Only with another monster to turn to, and not for one that lived a predicted
    /// kill. The line to tell of it.
    fn kill_shot(&mut self, id: u32, spell: u32, field: &Field, now: Duration) -> Option<String> {
        let m = field.monster(id)?;
        if self.lived.contains_key(&id) {
            return None;
        }
        // Fought again after it was turned from: it lived, and is not predicted again.
        if self.turned_from.remove(&id).is_some() {
            self.lived.insert(id, now);
            self.details.push(format!(
                "{} was to die of a cast but is fought again: no kill is predicted on it again.",
                m.name
            ));
            return None;
        }
        self.target.as_ref().filter(|t| t.id == id)?;
        let rules = &self.settings.rules;
        let other = field.monsters.iter().any(|o| {
            o.id != id
                && o.seen()
                && !self.predicted.contains_key(&o.id)
                && self.free(o)
                && rules.rule_of(o, &self.matching).priority >= 0
        });
        if !other {
            return None;
        }
        let (key, _) = self.bolted.get(&id)?;
        let row = self.book.row(key);
        let (dealt, casts) = self.dealt.get(&id).copied().unwrap_or_default();
        let learned = row
            .filter(|r| r.hits >= KILL_MIN_SAMPLES && r.damage > 0.0)
            .map(|r| r.damage);
        #[allow(clippy::cast_precision_loss)]
        let per_cast = learned
            .or_else(|| (casts > 1 && dealt > 0.0).then(|| dealt / (casts - 1) as f32))
            .unwrap_or(0.0);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let by_count = row
            .filter(|r| r.kills >= KILL_MIN_SAMPLES && r.casts > 0.0)
            .is_some_and(|r| casts >= r.casts.round() as u32);
        let most = self.max_health(m);
        let by_damage =
            matches!((most, learned), (Some(h), Some(e)) if h - dealt <= e * KILL_CONFIDENCE);
        if !(by_count || by_damage) || per_cast <= 0.0 {
            return None;
        }
        // What it is known to have left must be within half a cast past this one.
        let reach = per_cast * KILL_VETO_REACH;
        let share = m.health.or_else(|| self.health_now.get(&id).copied());
        let left = share.and_then(|f| match most {
            Some(h) => Some(f * h),
            None => (dealt > 0.0 && f < 1.0).then(|| dealt * f / (1.0 - f)),
        });
        if left.is_some_and(|l| l > reach) || most.is_some_and(|h| dealt > 0.0 && h - dealt > reach)
        {
            return None;
        }
        let name = field
            .spells
            .iter()
            .find(|sp| sp.id == spell)
            .map_or("the cast", |sp| sp.name.as_str());
        Some(format!(
            "{} should die of {name} in the air (cast {casts}, about {} damage dealt): on to the next.",
            m.name,
            dealt.round()
        ))
    }

    /// Whether an attack at the one fought is still on its way: one went out in the last
    /// [`IN_FLIGHT`] and nothing has been heard of it since, while something landed on the
    /// monster in the last [`COMMITTED`] (RynthAi's AttackInFlightAtLocked).
    fn in_flight(&self, t: &Target) -> bool {
        t.attacking.is_some()
            && t.last_attack
                .is_some_and(|at| self.now.saturating_sub(at) <= IN_FLIGHT)
            && self.now.saturating_sub(t.health_at.max(t.since)) <= COMMITTED
    }

    /// The monster to fight within range and the area hunted, on the character's floor, as
    /// RynthAi's HandleCombatTrigger picks it: of those in sight, the highest priority, then by
    /// the ranking. One out of sight is never taken up, as RynthAi's scan leaves it out. The
    /// player's selection comes before all of them, out to the disengage range (Fight selected
    /// monster first). The one fought now stays while it is the
    /// only one, out to a little past the range, and gives way to one inside the range once it is
    /// past it. With the target lock it stays whatever comes, unless the nearest come first and
    /// one stands on the character while it is farther off. Without the lock one of higher
    /// priority takes over at once, and one of its own priority when it ranks clearly better by
    /// the ranking's margin, though never while an attack at the one fought is on its way or it is
    /// out of view. A target out of sight is kept a moment.
    fn choose(&self, field: &Field) -> Option<(Monster, i32)> {
        let rules = &self.settings.rules;
        let now = self.now;
        let candidate =
            |m: &&Monster| self.free(m) && rules.rule_of(m, &self.matching).priority >= 0;
        let fought_now = |m: &Monster| {
            self.target.as_ref().is_some_and(|t| {
                t.id == m.id && t.unseen.is_none_or(|u| now.saturating_sub(u) < GRACE)
            })
        };
        let skipped = self
            .skipped
            .filter(|(_, until)| now < *until)
            .map(|(id, _)| id)
            .filter(|id| {
                let hitting = field.monster(*id).is_some_and(|m| self.attacking_you(m));
                let mut others = field.monsters.iter().filter(candidate);
                !hitting && others.any(|m| m.id != *id && m.seen())
            });
        let mut best: Option<(&Monster, i32)> = None;
        let offered = |m: &&Monster| m.seen() && Some(m.id) != skipped;
        for m in field.monsters.iter().filter(candidate).filter(offered) {
            let p = rules.rule_of(m, &self.matching).priority;
            let better = best.is_none_or(|(b, bp)| {
                let (rm, rb) = (self.rank(m), self.rank(b));
                p > bp
                    || (p == bp
                        && (self.vulned_over(field, m.id, b.id)
                            || (!self.vulned_over(field, b.id, m.id)
                                && (rm.0 < rb.0
                                    || (rm.0 == rb.0
                                        && (rm.1 < rb.1 || (rm.1 == rb.1 && m.id < b.id)))))))
            });
            if better {
                best = Some((m, p));
            }
        }
        if self.settings.selected_first {
            if let Some(sel) = field.selected.and_then(|id| field.monster(id)).filter(|m| {
                self.keeps(m)
                    && rules.rule_of(m, &self.matching).priority >= 0
                    && (m.seen() || fought_now(m))
            }) {
                return Some((sel.clone(), rules.rule_of(sel, &self.matching).priority));
            }
        }
        let cur = self.target.as_ref().and_then(|t| {
            let m = field.monster(t.id)?;
            let p = rules.rule_of(m, &self.matching).priority;
            let in_view = m.seen() || t.unseen.is_none_or(|u| now.saturating_sub(u) < GRACE);
            (p >= 0 && self.keeps(m) && in_view).then_some((m, p))
        });
        // The monster turned from as killed lived: it takes the fight back from the one taken up
        // after it, as RynthAi's ReclaimSurvivor, unless an attack is on its way.
        if let (Some((back, at, true)), Some((c, p)), Some(t)) =
            (self.reclaim, cur, self.target.as_ref())
        {
            if c.id != back
                && now.saturating_sub(at) <= RECLAIM_WINDOW
                && t.since >= at
                && !self.in_flight(t)
            {
                if let Some(m) = field.monster(back).filter(|m| self.free(m)) {
                    let bp = rules.rule_of(m, &self.matching).priority;
                    if bp >= p && !self.vulned_over(field, c.id, back) {
                        return Some((m.clone(), bp));
                    }
                }
            }
        }
        let Some((b, bp)) = best else {
            return cur.map(|(m, p)| (m.clone(), p));
        };
        if let Some((cur, p)) = cur {
            if b.id == cur.id {
                return Some((cur.clone(), p));
            }
            // Past the range it is kept only while nothing inside the range is to be fought: the
            // reach past it keeps a lone monster at the edge, not one that holds off those the
            // range takes in.
            if !self.free(cur) {
                return Some((b.clone(), bp));
            }
            let Some(t) = self.target.as_ref() else {
                return Some((cur.clone(), p));
            };
            let fresh = t.unseen.is_none() && t.missing.is_none();
            // Vulned Monsters First: the target lock gives way, once no attack is on its way.
            if bp >= p && self.vulned_over(field, b.id, cur.id) {
                return Some(if self.in_flight(t) {
                    (cur.clone(), p)
                } else {
                    (b.clone(), bp)
                });
            }
            if self.settings.target_lock {
                match self.settings.ranking {
                    // RynthAi's LockGivesWayToMonsterOnYou.
                    Ranking::Nearest
                        if fresh && b.distance <= ON_YOU && cur.distance > LOCKED_FAR =>
                    {
                        return Some((b.clone(), bp));
                    }
                    // Pyreal's own: one hitting the character close by.
                    Ranking::Attacker => {
                        let on_you = field
                            .monsters
                            .iter()
                            .filter(candidate)
                            .filter(|m| m.id != cur.id && m.distance <= ON_YOU && self.hitting(m))
                            .min_by(|a, b| a.distance.total_cmp(&b.distance));
                        if let Some(o) = on_you.filter(|_| cur.distance > LOCKED_FAR) {
                            return Some((o.clone(), rules.rule_of(o, &self.matching).priority));
                        }
                    }
                    _ => {}
                }
                return Some((cur.clone(), p));
            }
            if bp > p {
                return Some((b.clone(), bp));
            }
            if p > bp || !fresh || self.in_flight(t) || !self.clearly_better(b, cur) {
                return Some((cur.clone(), p));
            }
        }
        Some((b.clone(), bp))
    }

    /// Whether `a` goes before `b`, of the same priority, for the vulnerability on it.
    fn vulned_over(&self, field: &Field, a: u32, b: u32) -> bool {
        self.settings.vulned_first && field.vulned.contains(&a) && !field.vulned.contains(&b)
    }

    /// Whether the fight casts debuffs alone: Debuffs Only, with a caster in hand that was not
    /// taken up for a weapon's fight.
    fn debuffs_only(&self, field: &Field) -> bool {
        self.settings.debuffs_only
            && self.put_back.is_none()
            && field.held().is_some_and(|w| w.arm == Arm::Caster)
    }

    /// Whether a monster close by hurt the character lately.
    fn on_you(&self, field: &Field, now: Duration) -> bool {
        field.monsters.iter().any(|m| {
            m.distance <= PASS_NEAR
                && (self.hurt_by.get(&m.id)).is_some_and(|t| now.saturating_sub(*t) < PASS_PAUSE)
        })
    }

    /// The nearest other monster in range and in sight that the debuff pass reaches: a debuff
    /// its rule wants that has not landed on it yet, while no monster close by has hurt the
    /// character lately. With Debuffs Only there is no attack to get to, so it goes on through
    /// both, and renews.
    fn debuff_pass(
        &self,
        target: u32,
        field: &Field,
        c: Option<&Character>,
        now: Duration,
    ) -> Option<(Monster, Debuff, CombatSpell)> {
        let only = self.debuffs_only(field);
        if !only && (!self.settings.debuff_all || self.on_you(field, now)) {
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
                        (only || !self.passed.contains(&(o.id, *d)))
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
            if w.arm == Arm::Caster || !self.pickable(w) {
                continue;
            }
            for t in DamageType::ELEMENTS {
                if w.strikes() & t.mask() != 0 && !out.contains(&t) {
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
        self.stocked(sp, c)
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

    /// The element War or Void spells go out in, as [`Self::ladder`] casts them: `damage`, which
    /// counts the held caster's bonus where the table knows the monster; with nothing known of
    /// it, the held caster's own where the fight keeps it and a spell of it can be cast, as
    /// RynthAi does.
    fn cast_element(
        &self,
        monster: &Monster,
        rule: &MonsterRule,
        field: &Field,
        c: Option<&Character>,
        damage: Option<DamageType>,
    ) -> Option<DamageType> {
        if rule.damage.is_some()
            || !rule.spells
            || rule.style == Style::Drain
            || self.by_row(monster, rule, field, c).is_some()
        {
            return damage;
        }
        let Some(own) = held_element(field) else {
            return damage;
        };
        let school = if own == DamageType::Nether {
            School::Void
        } else {
            School::War
        };
        let forced = matches!(
            (rule.style, school),
            (Style::Void, School::War) | (Style::War, School::Void)
        );
        let kept = self
            .weapon_for(monster, rule, field, damage)
            .is_some_and(|w| w.held && w.arm == Arm::Caster);
        let castable = field.spells.iter().any(|sp| {
            sp.school == school
                && matches!(sp.kind, SpellKind::Attack(_, t) if t == own)
                && self.castable(sp, c)
        });
        if forced || !kept || !castable {
            return damage;
        }
        Some(own)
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
                if let Some(t) = order.iter().find(|t| w.strikes() & t.mask() != 0) {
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
                let can = self.cast_types(field, c);
                self.best_cast(monster, Some(w), &can, Self::void_first(c))
            }
            w => {
                let (damage, _) = choose::weapon_worth(w, &hit)?;
                let mut can: Vec<DamageType> = Vec::new();
                let counts =
                    |x: &&Weapon| x.arm != Arm::Caster && (x.id == w.id || self.pickable(x));
                for w in field.weapons.iter().filter(counts) {
                    for t in DamageType::ELEMENTS {
                        if w.strikes() & t.mask() != 0 && !can.contains(&t) {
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

    /// The elements of the attack spells the character can cast now: by its skills where they are
    /// known, else by the schools it was last seen trained in.
    fn cast_types(&self, field: &Field, c: Option<&Character>) -> Vec<DamageType> {
        let mut out: Vec<DamageType> = Vec::new();
        for sp in &field.spells {
            let SpellKind::Attack(_, t) = sp.kind else {
                continue;
            };
            let school = c.is_some()
                || self.schools.is_none_or(
                    |(war, void)| {
                        if sp.school == School::Void {
                            void
                        } else {
                            war
                        }
                    },
                );
            if school && self.castable(sp, c) && !out.contains(&t) {
                out.push(t);
            }
        }
        out
    }

    /// What a War or Void spell of `t` cast from `caster` does to `monster`, as a share of its
    /// damage, by the table's row: `None` where the row has no spell share of `t`.
    fn spell_worth(
        &self,
        monster: &Monster,
        caster: Option<&Weapon>,
        t: DamageType,
    ) -> Option<f32> {
        self.table
            .spell_share(monster, t)
            .map(|s| choose::cast_worth(caster, t, s))
    }

    /// Of `can`, the element that does `monster` the most damage cast from `caster`; a tie goes
    /// to the caster's own element, then the fixed order.
    fn best_cast(
        &self,
        monster: &Monster,
        caster: Option<&Weapon>,
        can: &[DamageType],
        void_first: bool,
    ) -> Option<choose::Pick> {
        let mut order = choose::fixed_order(void_first);
        if let Some(own) = caster.and_then(caster_element) {
            order.retain(|t| *t != own);
            order.insert(0, own);
        }
        choose::best_type(can, &|t| self.spell_worth(monster, caster, t), &order)
    }

    /// What `w` does to `monster` by the table's row, with the type it does it with: a caster by
    /// the best spell the character can cast from it, another weapon by its blows.
    fn worth(&self, monster: &Monster, w: &Weapon, field: &Field) -> Option<(DamageType, f32)> {
        if w.arm != Arm::Caster {
            return choose::weapon_worth(w, &|t| self.table.share(monster, t));
        }
        let void_first = self.schools.is_some_and(|(war, void)| !war && void);
        self.best_cast(monster, Some(w), &self.cast_types(field, None), void_first)
            .map(|p| (p.damage, p.share))
    }

    /// Whether the character can cast caster `w`'s element, as RynthAi's canCast: Void Magic for
    /// a Nether one, War Magic for another element, either for one with none.
    fn casts_with(&self, w: &Weapon) -> bool {
        let Some((war, void)) = self.schools else {
            return true;
        };
        // A script picks from any school.
        if !war && !void && self.scripts.held(Kind::Attack) {
            return true;
        }
        let nether = w.damage & DamageType::Nether.mask() != 0;
        let other = DamageType::ELEMENTS
            .iter()
            .any(|t| *t != DamageType::Nether && w.damage & t.mask() != 0);
        match (nether, other) {
            (true, false) => void,
            (false, true) => war,
            _ => war || void,
        }
    }

    /// The weapons a rule set to pick its weapon chooses from: the listed ones, or every one
    /// carried when none is listed; of those, the ones that can be fought with now, of the
    /// fighter's main kind (thrown weapons go with a melee weapon or a launcher). A caster counts
    /// for a mage when the character can cast its element.
    fn listed<'f>(&self, field: &'f Field) -> impl Iterator<Item = &'f Weapon> + use<'f, '_> {
        let kind = self.main_kind(field);
        let any = !self.weapons_listed(field);
        let mage = kind == Some(Arm::Caster);
        field.weapons.iter().filter(move |w| {
            (w.arm != Arm::Caster || (mage && self.casts_with(w)))
                && (w.arm != Arm::Thrown || !mage)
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

    /// The weapon a rule's style fights with, when it has one: the best of the listed weapons of
    /// its kind by the table's row, the one held first, a caster of its school for War or Void
    /// and the caster debuffs are cast with for Life.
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
            Style::War | Style::Void => Arm::Caster,
            Style::Drain => return Some(self.caster(field).or_else(|| self.in_hand(field))),
            Style::Missile => Arm::Missile,
            Style::Melee => Arm::Melee,
        };
        // War never casts Nether and Void nothing else, as RynthAi's styles.
        let void = rule.style == Style::Void;
        let school = move |w: &Weapon| {
            w.arm != Arm::Caster
                || (self.casts_with(w) && (w.damage & DamageType::Nether.mask() != 0) == void)
        };
        let any = !self.weapons_listed(field);
        let pool = move || {
            field.weapons.iter().filter(move |w| {
                w.arm.kind() == kind
                    && school(w)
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
        let worth = |w: &Weapon| self.worth(monster, w, field);
        // With no weapon of that kind carried, the weapon is chosen as if no style were asked,
        // and a school of magic takes the caster debuffs are cast with.
        if pool().next().is_none() {
            return (kind == Arm::Caster)
                .then(|| self.caster(field).or_else(|| self.in_hand(field)));
        }
        // The rule's own damage type first, where one of them has it.
        if let Some(w) = rule.damage.and_then(|d| self.of_element(pool(), rule, d)) {
            return Some(Some(w));
        }
        let best = choose::best_weapon_by(pool(), &worth).map(|(w, ..)| w);
        let held = pool().find(|w| w.held);
        Some(match (best, held) {
            (Some(b), Some(h)) if b.id != h.id => {
                let keep = worth(h).is_some_and(|(_, hs)| {
                    worth(b).is_some_and(|(_, bs)| bs < hs * self.settings.swap_gain())
                });
                Some(if keep { h } else { b })
            }
            (b, h) => b.or(h).or_else(|| pool().next()),
        })
    }

    /// The weapon of that name carried, taken up whatever its wield requirement reads, as RynthAi
    /// does with one the player picked: only a wield that failed leaves it out a while.
    fn named<'f>(&self, name: &str, field: &'f Field) -> Option<&'f Weapon> {
        field
            .weapons
            .iter()
            .filter(|w| !w.off_hand)
            .find(|w| w.name.eq_ignore_ascii_case(name.trim()))
            .filter(|w| w.arm == Arm::Caster || w.held || self.loaded(w, field))
    }

    /// Whether weapon `name` is one picked by name: by a monster rule, or as the fight's weapon.
    fn picked(&self, name: &str) -> bool {
        let same = |n: &str| n.trim().eq_ignore_ascii_case(name);
        self.settings.weapon.as_deref().is_some_and(same)
            || self
                .settings
                .rules
                .rules
                .iter()
                .any(|r| matches!(&r.weapon, WeaponChoice::Named(n) if same(n)))
    }

    /// The weapon picked by name for `rule`: by the rule, or for a rule that names none by the
    /// rule for anything else or as the fight's weapon.
    fn pick_of<'r>(&'r self, rule: &'r MonsterRule) -> Option<&'r str> {
        match &rule.weapon {
            WeaponChoice::Named(n) => Some(n.trim()),
            WeaponChoice::Auto => None,
            WeaponChoice::Default => match &self.settings.rules.default_rule().weapon {
                WeaponChoice::Named(n) => Some(n.trim()),
                _ => self.settings.weapon.as_deref().map(str::trim),
            },
        }
    }

    /// Whether `rule` fights with weapon `name` because it was picked by name.
    fn picked_for(&self, rule: &MonsterRule, name: &str) -> bool {
        self.pick_of(rule)
            .is_some_and(|n| n.eq_ignore_ascii_case(name))
    }

    /// Say `line` in chat about the picked weapon `name`, once for each `why`.
    fn tell_of_pick(&mut self, name: &str, why: &'static str, line: String) {
        if self.told_of.insert((name.to_ascii_lowercase(), why)) {
            self.told.push(line);
        }
    }

    /// Tell the player of a weapon picked for `monster` that is not carried or has nothing to
    /// shoot, as RynthAi does: otherwise the pick seems ignored.
    fn check_pick(&mut self, monster: &str, rule: &MonsterRule, field: &Field, now: Duration) {
        let Some(name) = self.pick_of(rule).filter(|n| !n.is_empty()) else {
            return;
        };
        let name = name.to_owned();
        let of_name = |w: &&Weapon| w.name.eq_ignore_ascii_case(&name);
        let Some(w) = field.weapons.iter().find(of_name) else {
            let since = match &self.pick_gone {
                Some((n, at)) if *n == name => *at,
                _ => {
                    self.pick_gone = Some((name, now));
                    return;
                }
            };
            if now.saturating_sub(since) >= PICK_GONE {
                let line = format!(
                    "The {name} selected for {monster} is missing from your packs. Switching weapons."
                );
                self.tell_of_pick(&name, "gone", line);
            }
            return;
        };
        self.pick_gone = None;
        if !w.held && !self.resting.contains_key(&w.id) && !self.loaded(w, field) {
            let line = format!(
                "No ammunition is available for the {} selected for {monster}. Switching weapons.",
                w.name
            );
            self.tell_of_pick(&name, "ammunition", line);
        }
    }

    /// The weapon of `pool` that strikes with `damage`, the rule's, as RynthAi's BestOf: one with
    /// its rending first, then the one held, then the order they are listed in.
    fn of_element<'f>(
        &self,
        pool: impl Iterator<Item = &'f Weapon>,
        rule: &MonsterRule,
        damage: DamageType,
    ) -> Option<&'f Weapon> {
        let m = damage.mask();
        let at = |w: &Weapon| {
            let same = |n: &String| n.trim().eq_ignore_ascii_case(&w.name);
            self.settings.weapons.iter().position(same)
        };
        pool.filter(|w| w.strikes_for(rule) & m != 0)
            .min_by_key(|w| {
                (
                    w.imbued & m == 0,
                    !w.held,
                    at(w).unwrap_or(usize::MAX),
                    w.id,
                )
            })
    }

    /// The listed weapon of the damage type `rule` names, before any it leaves to the Default
    /// row: one of the fighter's main kind, else any listed.
    fn of_the_rule<'f>(&self, rule: &MonsterRule, field: &'f Field) -> Option<&'f Weapon> {
        let damage = rule.damage?;
        self.of_element(self.listed(field), rule, damage)
            .or_else(|| {
                let other = field.weapons.iter().filter(|w| {
                    !w.off_hand
                        && self
                            .settings
                            .weapons
                            .iter()
                            .any(|n| n.trim().eq_ignore_ascii_case(&w.name))
                        && (w.arm != Arm::Caster || (self.caster_fights && self.casts_with(w)))
                        && self.usable(w, field)
                });
                self.of_element(other, rule, damage)
            })
    }

    /// The caster in hand, kept by a rule that picks the best weapon when no weapon is listed:
    /// with nothing listed every carried weapon would count, and a character who fights with
    /// magic is not to be handed a sword from the pack. Not while a weapon waits to be put back
    /// after a debuff: that weapon is the one fought with.
    fn caster_kept<'f>(&self, field: &'f Field) -> Option<&'f Weapon> {
        if self.weapons_listed(field) || self.put_back.is_some() {
            return None;
        }
        field
            .held()
            .filter(|w| w.arm == Arm::Caster && self.caster_fights)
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
            WeaponChoice::Named(n) => named(n)
                .or_else(|| self.slayer(monster, rule, field))
                .or_else(|| self.unpicked(monster, rule, field, None)),
            WeaponChoice::Auto => self
                .slayer(monster, rule, field)
                .or_else(|| self.caster_kept(field))
                .or_else(|| self.best_listed(monster, rule, field))
                .or_else(|| self.in_hand(field)),
            WeaponChoice::Default => self
                .slayer(monster, rule, field)
                .or_else(|| {
                    // The rule for anything else is every monster's, this damage type its own.
                    self.of_the_rule(rule, field)
                        .filter(|_| !rule.is_default() && self.weapons_listed(field))
                })
                .or_else(|| any.and_then(named))
                .or_else(|| self.settings.weapon.as_deref().and_then(named))
                .or_else(|| match any.or(self.settings.weapon.as_deref()) {
                    Some(_) => self.unpicked(monster, rule, field, None),
                    None => self.in_hand(field),
                }),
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
            if let Some(w) = self.slayer(monster, rule, field) {
                return Some(w);
            }
            return self.unpicked(monster, rule, field, damage);
        }
        self.fought_with(monster, rule, field)
    }

    /// The weapon chosen for `monster` when no slayer is listed and none is picked by name, or
    /// the one picked would not come to hand.
    fn unpicked<'f>(
        &self,
        monster: &Monster,
        rule: &MonsterRule,
        field: &'f Field,
        damage: Option<DamageType>,
    ) -> Option<&'f Weapon> {
        if let Some(w) = self.caster_kept(field) {
            return Some(w);
        }
        if let Some(w) = self.of_the_rule(rule, field) {
            return Some(w);
        }
        // With none of the rule's damage type a caster stays in hand, and any other weapon is
        // chosen as if the rule named none, as RynthAi does.
        let picks = rule.damage.is_none() || self.main_kind(field) != Some(Arm::Caster);
        // With no weakness row the weapon in hand is kept, as RynthAi does.
        if picks && !self.has_row(monster) {
            return self
                .put_back
                .and_then(|id| field.weapons.iter().find(|w| w.id == id))
                .filter(|w| self.usable(w, field))
                .or_else(|| self.in_hand(field));
        }
        if picks {
            if let Some(w) = self.best_listed(monster, rule, field) {
                return Some(w);
            }
        }
        let score = |w: &Weapon| {
            let m = damage.map_or(0, DamageType::mask);
            u32::from(w.strikes_for(rule) & m != 0) * 2 + u32::from(w.imbued & m != 0) * 3
        };
        self.listed(field)
            .max_by_key(|w| (score(w), w.held, std::cmp::Reverse(w.id)))
            .or_else(|| self.in_hand(field))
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
                    && self.stocked(sp, c)
                    && self.leveled(sp, c)
                    && c.is_none_or(|c| {
                        let k = c.skill(sp.school.skill());
                        k.trained
                            && crate::heal::spell_chance(k.current, sp.difficulty) >= MIN_CHANCE
                    })
            })
    }

    /// The elements to cast at `monster` in the order they are tried: the rule's, else `damage`,
    /// else the held caster's own; then the rest by what they do to it from `caster`, in
    /// RynthAi's order where nothing is known, and last any it takes nothing from.
    fn cast_order(
        &self,
        monster: &Monster,
        rule: &MonsterRule,
        caster: Option<&Weapon>,
        damage: Option<DamageType>,
    ) -> Vec<DamageType> {
        let first = rule
            .damage
            .or(damage)
            .or_else(|| caster.and_then(caster_element));
        let mut rest: Vec<(DamageType, Option<f32>)> = FALLBACK_ORDER
            .into_iter()
            .filter(|t| Some(*t) != first)
            .map(|t| (t, self.spell_worth(monster, caster, t)))
            .collect();
        // Known to hurt it, best first; then unknown; then known to do nothing.
        let group = |w: Option<f32>| match w {
            Some(v) if v > 0.0 => 0,
            None => 1,
            Some(_) => 2,
        };
        rest.sort_by(|(_, a), (_, b)| {
            group(*a)
                .cmp(&group(*b))
                .then_with(|| b.unwrap_or(0.0).total_cmp(&a.unwrap_or(0.0)))
        });
        first
            .into_iter()
            .chain(rest.into_iter().map(|(t, _)| t))
            .collect()
    }

    /// The War or Void spell to cast, as RynthAi's FindBestShapedSpell picks it: the element
    /// is the first of `order` with a spell to cast, and the school is Void for
    /// Nether and War for the rest (War's Fire for Nether without Void). A ring goes first when
    /// enough monsters stand within Ring Range, then a wall when enough stand in its path, then a
    /// blast when Blast Range is set and enough stand in its fan, else the rule's shape: an arc,
    /// a streak, a blast or a bolt, the first of them it has on. An arc that would meet a ceiling
    /// gives way to the rule's streak, else its blast, else a bolt. The highest level the spell
    /// levels allow is cast; with no blast known, or no streak in a blocked arc's place, a bolt.
    /// A rule with no shape chosen casts bolts.
    fn ladder(
        &self,
        rule: &MonsterRule,
        field: &Field,
        c: Option<&Character>,
        near: Reaches,
        walled: bool,
        order: &[DamageType],
    ) -> Option<AttackPlan> {
        if !rule.spells {
            return None;
        }
        let set = &self.settings;
        let enough = |n: usize, wanted: u32| n >= wanted.max(1) as usize;
        let shapes = rule.shapes_cast();
        let on = |sh: Shape| shapes.contains(&sh);
        let (arc, streak) = (on(Shape::Arc), on(Shape::Streak));
        let (bolt, blast) = (on(Shape::Bolt), on(Shape::Blast));
        let (ring, wall) = (on(Shape::Ring), on(Shape::Wall));
        let trained = |school: School| c.is_none_or(|c| c.skill(school.skill()).trained);
        let (war, void) = (trained(School::War), trained(School::Void));
        if !(war || void) {
            return None;
        }
        // Blast Range set makes the blast wait for its fan, as the ring waits for its count.
        let blast_waits = blast && set.blast_range > 0.0;
        let other = if arc {
            Shape::Arc
        } else if streak {
            Shape::Streak
        } else {
            Shape::Bolt
        };
        let base = if blast_waits {
            if enough(near.fan, set.blast_targets) {
                Shape::Blast
            } else {
                other
            }
        } else if !arc && !streak && blast {
            Shape::Blast
        } else {
            other
        };
        let ring_due = ring && set.ring_range > 0.0 && enough(near.ring, set.ring_targets);
        let wall_due = wall && set.wall_range > 0.0 && enough(near.corridor, set.wall_targets);
        let (shape, gave_way) = if base == Shape::Arc && walled {
            let instead = if streak {
                Shape::Streak
            } else if blast && !blast_waits {
                Shape::Blast
            } else {
                Shape::Bolt
            };
            (instead, true)
        } else {
            (base, false)
        };
        let usable =
            |sp: &&CombatSpell| self.stocked(sp, c) && self.leveled(sp, c) && trained(sp.school);
        let pick = |t: DamageType| -> Option<(CombatSpell, usize)> {
            let use_void = match rule.style {
                Style::Void => true,
                Style::War => false,
                _ => t == DamageType::Nether,
            };
            let (school, t) = match (use_void && void) || !war {
                true => (School::Void, DamageType::Nether),
                false if t == DamageType::Nether => (School::War, DamageType::Fire),
                false => (School::War, t),
            };
            let best = |sh: Shape| {
                field
                    .spells
                    .iter()
                    .filter(usable)
                    .filter(|sp| sp.school == school && sp.kind == SpellKind::Attack(sh, t))
                    .max_by(|a, b| {
                        // A lower level that keeps the mana kept for Stamina to Mana first.
                        let keeps = |sp: &CombatSpell| c.is_none_or(|c| !c.spends_reserve(sp.mana));
                        keeps(a)
                            .cmp(&keeps(b))
                            .then(a.level.cmp(&b.level))
                            .then(b.mana.cmp(&a.mana))
                            .then(b.id.cmp(&a.id))
                    })
            };
            if ring_due {
                if let Some(sp) = best(Shape::Ring) {
                    return Some((sp.clone(), near.ring));
                }
            }
            if wall_due {
                if let Some(sp) = best(Shape::Wall) {
                    return Some((sp.clone(), near.corridor.min(5)));
                }
            }
            let bolt_instead = shape == Shape::Blast || (gave_way && shape == Shape::Streak);
            let sp = best(shape).or_else(|| best(Shape::Bolt).filter(|_| bolt_instead))?;
            let hits = match sp.kind {
                SpellKind::Attack(Shape::Blast, _) => near.fan.clamp(1, 3),
                _ => 1,
            };
            Some((sp.clone(), hits))
        };
        if !(arc || streak || blast || bolt || ring || wall) {
            return None;
        }
        let (sp, hits) = order.iter().copied().find_map(pick)?;
        Some(AttackPlan {
            reserve: c.is_some_and(|c| c.spends_reserve(sp.mana)),
            spell: sp,
            score: 1.0,
            hits: u32::try_from(hits).unwrap_or(1),
        })
    }

    /// The attack spell to cast at `monster`: by RynthAi's ladder ([`Self::ladder`]) for any
    /// rule but one fought with Life Magic. A Life rule, and a mage with no War or Void spell to
    /// cast, take the spell scored by the damage it is expected to do a cast
    /// (a point of mana a cast when mana is low): its chance of being cast, the share of its
    /// element that gets through, the monsters its shape reaches, and for a drain the monster's
    /// health left, so a drain opens on a monster with much health and a bolt finishes it. A drain also counts
    /// the health it gives back while the character's health is under the drain line; Drain Health
    /// Other I or II is the only drain while either can be cast. The element is the first of
    /// [`Self::cast_order`]; another element only when none of that one can be cast. Spells that
    /// would spend the mana reserve come last.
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
        // An arc that would meet a ceiling on its way is not cast; where a rule asks for arcs a
        // bolt goes in its place, as RynthAi casts.
        let walled = monster.arc_walled();
        let shape_ok = |sh: Shape| {
            if walled && sh == Shape::Arc {
                return false;
            }
            let shapes = rule.shapes_cast();
            shapes.contains(&sh) || (walled && sh == Shape::Bolt && shapes.contains(&Shape::Arc))
        };
        let wand = held_element(field);
        let caster = field.held().filter(|w| w.arm == Arm::Caster);
        let order = self.cast_order(monster, rule, caster, damage);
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
        if !rule.spells {
            return None;
        }
        // Any rule but Life's casts War and Void as RynthAi does. Where none of either can be
        // cast, a Life mage drains.
        if rule.style != Style::Drain {
            let near = Reaches {
                ring,
                fan: in_fan,
                corridor: in_corridor,
            };
            if let Some(plan) = self.ladder(rule, field, c, near, walled, &order) {
                return Some(plan);
            }
        }
        let mut plans: Vec<AttackPlan> = Vec::new();
        for sp in &field.spells {
            if !self.stocked(sp, c) || !self.leveled(sp, c) {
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
                    let mut each = mean
                        * self
                            .spell_worth(monster, caster, t)
                            .unwrap_or_else(|| choose::cast_worth(caster, t, 1.0));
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
        let element = rule.damage.or(damage).or_else(|| {
            wand.filter(|w| {
                plans
                    .iter()
                    .any(|p| matches!(p.spell.kind, SpellKind::Attack(_, t) if t == *w))
            })
        });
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

    /// Whether the weapons list names a weapon a rule may pick: a weapon carried, or a caster
    /// carried for a character whose list starts with one. A list of only shields and items no
    /// longer carried leaves every weapon carried to pick.
    fn weapons_listed(&self, field: &Field) -> bool {
        let mage = self.main_kind(field) == Some(Arm::Caster);
        self.settings.weapons.iter().any(|n| {
            let n = n.trim();
            field.weapons.iter().any(|w| {
                (w.arm != Arm::Caster || (mage && !w.off_hand)) && w.name.eq_ignore_ascii_case(n)
            })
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
        // The vulnerability is of the element the spells go out in.
        let damage = self.cast_element(monster, rule, field, c, damage);
        let vuln = self.vuln_element(monster, rule, field, c, damage);
        // The vulnerability goes first when the table's best type is clearly better.
        let mut order = rule.debuffs.clone();
        if let Some(i) = order.iter().position(|d| *d == Debuff::Vulnerability) {
            if i > 0
                && self
                    .by_row(monster, rule, field, c)
                    .is_some_and(|p| p.clearly && Some(p.damage) == vuln)
            {
                let v = order.remove(i);
                order.insert(0, v);
            }
        }
        // The second vulnerability follows the first, unless it would be the same one.
        let first = order.iter().position(|d| *d == Debuff::Vulnerability);
        let second = rule
            .second_vulnerability
            .filter(|t| first.is_none() || vuln != Some(*t));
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
            .filter(|d| !self.given_up.contains_key(&(monster.id, **d)))
            .filter_map(|d| {
                let (kind, of) = match d {
                    Debuff::SecondVulnerability => (Debuff::Vulnerability, second?),
                    Debuff::Custom(i) => {
                        let sp = self.own_debuff(own.get(usize::from(*i))?, *d, c)?;
                        return Some((*d, sp));
                    }
                    Debuff::Vulnerability => (*d, vuln?),
                    d => (*d, damage.unwrap_or(DamageType::Fire)),
                };
                // By its kind, since a seventh level has a name of its own (Gossamer Flesh).
                let sp = field
                    .spells
                    .iter()
                    .filter(|sp| {
                        matches!(sp.kind, SpellKind::Debuff(k, t)
                            if k == kind && t.is_none_or(|t| t == of))
                            && self.castable(sp, c)
                    })
                    .max_by_key(|sp| (sp.level, sp.id))?;
                Some((*d, sp.clone()))
            })
            .collect()
    }

    /// The element of the vulnerability cast on `monster` in a fight with `damage`: its own. Nether
    /// has none, so it is the one the monster takes best, unless the rule names a second.
    fn vuln_element(
        &self,
        monster: &Monster,
        rule: &MonsterRule,
        field: &Field,
        c: Option<&Character>,
        damage: Option<DamageType>,
    ) -> Option<DamageType> {
        if damage != Some(DamageType::Nether) {
            return Some(damage.unwrap_or(DamageType::Fire));
        }
        if rule.second_vulnerability.is_some() {
            return None;
        }
        let castable = |t: &DamageType| {
            field.spells.iter().any(|sp| {
                sp.kind == SpellKind::Debuff(Debuff::Vulnerability, Some(*t))
                    && self.castable(sp, c)
            })
        };
        self.cast_order(monster, rule, None, damage)
            .into_iter()
            .find(castable)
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
            self.barred(m, 0.0, BOUND_MARGIN)
                .or_else(|| (!m.seen()).then_some(Bar::Hidden))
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

    /// A debuff cast at `m` came to nothing: cast again, or given up on after a few in a row.
    fn debuff_missed(&mut self, m: u32, d: Debuff, name: &str, now: Duration, why: DebuffMiss) {
        let key = (m, d);
        let spell = self
            .debuff_casts
            .get(&key)
            .map_or_else(|| d.name().to_owned(), |c| c.spell.clone());
        let far = matches!(why, DebuffMiss::OutOfRange(_));
        let n = if let DebuffMiss::OutOfRange(metres) = why {
            let (n, nearest) = self.out_of_range.entry(key).or_insert((0, metres));
            *n += 1;
            *nearest = nearest.min(metres);
            *n
        } else {
            let n = self.resisted.entry(key).or_insert(0);
            *n += 1;
            *n
        };
        if n >= DEBUFF_TRIES {
            self.retry.remove(&key);
            if let Some(on) = self.debuffed.get_mut(&m) {
                on.remove(&d);
            }
            self.given_up.insert(key, (now + LEAVE_FOR, far));
            let line = if far {
                format!(
                    "Giving up on {spell} for {name}: it was out of range {n} times in a row. It is tried again once {name} is nearer, or in 5 minutes."
                )
            } else {
                format!(
                    "Giving up on {spell} for {name}: {n} casts in a row were resisted or failed. It is tried again when the fight comes back to {name}, or in 5 minutes."
                )
            };
            // As RynthAi, said in the chat too.
            self.told.push(line.clone());
            self.fresh.push(line);
            return;
        }
        let (wait, line) = match why {
            DebuffMiss::Resisted => (
                Duration::ZERO,
                format!("{name} resisted {spell}. Casting it again."),
            ),
            DebuffMiss::Fizzled => (
                Duration::ZERO,
                format!("{spell} on {name} fizzled. Casting it again."),
            ),
            DebuffMiss::Busy => (
                Duration::ZERO,
                format!("You were too busy to cast {spell} on {name}. Casting it again."),
            ),
            DebuffMiss::Refused => (
                DEBUFF_RETRY,
                format!("{spell} on {name} failed. Casting it again in 5 seconds."),
            ),
            DebuffMiss::OutOfRange(_) => (
                DEBUFF_RETRY,
                format!("{name} is out of range of {spell}. Casting it again in 5 seconds."),
            ),
        };
        self.routine
            .push((crate::activity::Routine::Casting, line.clone()));
        self.details.push(line);
        self.debuffed.entry(m).or_default().insert(d, now + wait);
        self.passed.remove(&key);
        self.retry.insert(key);
    }

    /// The debuffs cast that `which` picks landed: as in RynthAi, the next cast of each gets its
    /// own tries.
    fn debuffs_landed(&mut self, which: impl Fn(u32, &DebuffCast) -> bool) {
        for (key, cast) in &mut self.debuff_casts {
            if which(key.0, cast) {
                cast.told = true;
                cast.untold = None;
                self.resisted.remove(key);
                self.out_of_range.remove(key);
            }
        }
    }

    /// Debuffs given up on are tried again after their time; one out of range also once the
    /// monster is nearer than it was ever refused at, so one that stays away stays given up on.
    fn debuffs_in_range_again(&mut self, field: &Field, now: Duration) {
        let Self {
            given_up,
            out_of_range,
            resisted,
            left,
            ..
        } = self;
        given_up.retain(|key, (until, far)| {
            let Some(m) = field.monster(key.0) else {
                return false;
            };
            if now >= *until {
                resisted.remove(key);
                out_of_range.remove(key);
                return false;
            }
            let nearer = *far
                && out_of_range
                    .get(key)
                    .is_some_and(|(_, d)| m.distance <= d - REACH_NEARER);
            if nearer {
                if let Some((n, _)) = out_of_range.get_mut(key) {
                    *n = 0;
                }
                if left.get(&key.0).is_some_and(|(_, w)| w == DEBUFFS_GIVEN_UP) {
                    left.remove(&key.0);
                }
            }
            !nearer
        });
    }

    /// The fight moved to `id` from another monster: as RynthAi's `NewTarget`, its resisted debuffs
    /// get new tries. Out of range is no matter of tries: that stands until it is nearer.
    fn new_debuff_tries(&mut self, id: u32) {
        if self.fought_last.replace(id) != Some(id) {
            self.resisted.retain(|(m, _), _| *m != id);
            self.given_up.retain(|(m, _), (_, far)| *m != id || *far);
        }
    }

    /// Whether a debuff on `id` is given up on.
    fn debuff_given_up(&self, id: u32) -> bool {
        self.given_up.keys().any(|(m, _)| *m == id)
    }

    /// The monster a debuff is still flying to, its line not in yet. In a debuff swap any debuff's
    /// line is waited for, as a resist after the weapon went back gets no second swap.
    fn debuff_in_flight(&self, now: Duration) -> Option<u32> {
        let (id, d) = self.last_debuff?;
        let cast = self.debuff_casts.get(&(id, d))?;
        ((cast.flies(d) || self.detour.wants_caster())
            && cast.untold.is_some_and(|t| now < t)
            && !self.dead.contains(&id))
        .then_some(id)
    }

    /// An attack or a walk to `id` failed for a reason of its own: after a few in a row it is
    /// left alone, unless it hurt the character just now.
    fn missed(&mut self, id: u32, now: Duration, why: &str) {
        self.missed_named(id, None, now, why);
    }

    /// As [`Self::missed`], with the monster's name where it is known apart from the target.
    fn missed_named(&mut self, id: u32, seen: Option<String>, now: Duration, why: &str) {
        let name = self
            .target
            .as_ref()
            .filter(|t| t.id == id)
            .map(|t| t.name.clone())
            .or(seen)
            .unwrap_or_else(|| "A monster".to_owned());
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

    /// A walk up to `id` found no way there, or no end: after a few it is left alone until it
    /// comes in sight, at first for a minute where it hits the character.
    fn no_way_round(&mut self, id: u32, now: Duration, why: &str) {
        let tries = self.settings.tries.max(1);
        let (count, last) = self.wayless.entry(id).or_insert((0, now));
        if now.saturating_sub(*last) > NO_WALK_FOR {
            *count = 0;
        }
        *count += 1;
        *last = now;
        if *count < tries {
            return;
        }
        self.wayless.remove(&id);
        let name = self
            .target
            .as_ref()
            .filter(|t| t.id == id)
            .map_or_else(|| "A monster".to_owned(), |t| t.name.clone());
        let span = if self.hurting(id, now) {
            let times = self.no_walks.entry(id).or_default();
            let span = (NO_WALK_FOR * (1 << (*times).min(8))).min(NO_WALK_MOST);
            *times += 1;
            span
        } else {
            self.settings.leave_unreached
        };
        self.leave_for(id, &name, now, span, why);
        self.unreached.insert(id, now + LEAVE_FOR);
        self.unhurt.insert(id);
        self.no_way.insert(id);
    }

    /// Whether attacks at `id` have stayed unsent for the attack settle time since the first, or
    /// since it was last so. A monster no longer the target has no such time.
    fn unsent_settled(&mut self, id: u32, now: Duration) -> bool {
        let settle = self.settings.attack_settle;
        let Some(t) = self.target.as_mut().filter(|t| t.id == id) else {
            return false;
        };
        let settled = now.saturating_sub(*t.unsent.get_or_insert(now)) >= settle;
        if settled {
            t.unsent = Some(now);
        }
        settled
    }

    /// Whether `id` hurt the character just now.
    fn hurting(&self, id: u32, now: Duration) -> bool {
        self.hurt_by
            .get(&id)
            .is_some_and(|t| now.saturating_sub(*t) < HURT_WITHIN)
    }

    /// Whether the fight may pick `w` itself: a cup or a plate only when the weapons list names it.
    fn pickable(&self, w: &Weapon) -> bool {
        !w.improvised
            || self
                .settings
                .weapons
                .iter()
                .any(|n| n.trim().eq_ignore_ascii_case(&w.name))
    }

    /// Whether `w` can be picked and fought with now.
    fn usable(&self, w: &Weapon, field: &Field) -> bool {
        self.pickable(w) && self.fit(w, field)
    }

    /// Whether `w` can be fought with now: its requirements met, not resting after failed wields,
    /// and, for a launcher, ammunition that fits carried.
    fn fit(&self, w: &Weapon, field: &Field) -> bool {
        w.unmet.is_none() && self.loaded(w, field)
    }

    /// Whether `w` can be fought with now but for its requirements.
    fn loaded(&self, w: &Weapon, field: &Field) -> bool {
        !self.resting.contains_key(&w.id)
            && (w.arm != Arm::Missile
                || w.ammo == 0
                || field.quiver
                || self.ammo_for(field, w, None).is_some())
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

    /// How `a` in `launcher` suits `monster`.
    fn ammo_rank(
        &self,
        a: &Ammo,
        launcher: &Weapon,
        monster: &Monster,
        rule: &MonsterRule,
    ) -> AmmoRank {
        let mask = a.shot_from(launcher);
        let types: Vec<DamageType> = DamageType::ELEMENTS
            .into_iter()
            .filter(|t| mask & t.mask() != 0)
            .collect();
        (
            rule.damage.is_some_and(|d| types.contains(&d)),
            launcher.own_element().is_some_and(|d| types.contains(&d)),
            types
                .iter()
                .filter_map(|t| self.table.share(monster, *t))
                .reduce(f32::max),
        )
    }

    /// The stack `launcher` is best given against `monster`: of the rule's damage type, else of
    /// the launcher's own element, else the one that gets through best; among equals one named
    /// `same`, then one of `damage`, then the biggest.
    #[allow(clippy::too_many_arguments)]
    fn ammo_against<'f>(
        &self,
        field: &'f Field,
        launcher: &Weapon,
        monster: &Monster,
        rule: &MonsterRule,
        damage: Option<DamageType>,
        same: &str,
    ) -> Option<&'f Ammo> {
        if launcher.ammo == 0 {
            return None;
        }
        let else_by = |a: &Ammo| {
            (
                same_ammo(&a.name, same),
                damage.is_some_and(|d| a.damage & d.mask() != 0),
                a.count,
                std::cmp::Reverse(a.id),
            )
        };
        let mut best: Option<(&Ammo, AmmoRank)> = None;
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

    /// A stack to put on in place of `ready` against `monster`, as it suits clearly better or is
    /// more of the kind that ran out, unless the launcher's ammunition was changed just now.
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
            || field.quiver
        {
            return None;
        }
        let owed = self.ammo_owed_for(launcher.id);
        let pick = self.ammo_against(field, launcher, monster, rule, None, owed)?;
        if !owed.is_empty() && same_ammo(&pick.name, owed) && !same_ammo(&ready.name, owed) {
            return Some(pick);
        }
        let better = suits_better(
            self.ammo_rank(pick, launcher, monster, rule),
            self.ammo_rank(ready, launcher, monster, rule),
        );
        (pick.id != ready.id && better).then_some(pick)
    }

    /// The name of the ammunition `launcher` was last shooting, empty when not known.
    fn ammo_kind_of(&self, launcher: u32) -> &str {
        self.ammo_kind.get(&launcher).map_or("", |a| &a.name)
    }

    /// The name of the ammunition that ran out for `launcher` while other stands in for it.
    fn ammo_owed_for(&self, launcher: u32) -> &str {
        match &self.ammo_owed {
            Some((id, _)) if *id == launcher => self.ammo_kind_of(launcher),
            _ => "",
        }
    }

    /// `on` is ready and fits: the launcher's kind from now on, unless it stands in for one that
    /// ran out (RynthAi's `NoteAmmoOn`).
    fn note_ammo_on(&mut self, launcher: u32, on: &Ammo, field: &Field, now: Duration) {
        if let Some((id, stand_in)) = &self.ammo_owed {
            if *id == launcher && same_ammo(&on.name, stand_in) {
                return;
            }
        } else if self
            .fletcher
            .last_equip_at
            .is_some_and(|t| now.saturating_sub(t) < fletching::WIELDED_FOR_ONE_THAT_RAN_OUT)
        {
            // The crafter put this on because the other ran out.
            let ran_out = self.ammo_kind.get(&launcher).is_some_and(|k| {
                !same_ammo(&on.name, &k.name)
                    && !field.ammo.iter().any(|a| same_ammo(&a.name, &k.name))
            });
            if ran_out {
                self.owe_ammo(launcher, on);
                return;
            }
        }
        if self.ammo_kind_of(launcher) != on.name {
            self.ammo_kind.insert(launcher, on.clone());
        }
        self.ammo_owed = None;
    }

    /// `stand_in` goes on as the launcher's kind ran out. With an infinite one nothing is owed.
    fn owe_ammo(&mut self, launcher: u32, stand_in: &Ammo) {
        if stand_in.infinite() {
            self.ammo_owed = None;
            return;
        }
        let owed = Some((launcher, stand_in.name.clone()));
        if self.ammo_owed != owed {
            self.details.push(format!(
                "The {} ran out, so the {} is used until there is more.",
                self.ammo_kind_of(launcher),
                stand_in.name
            ));
            self.ammo_owed = owed;
        }
    }

    /// Whether `launcher`'s kind is used up and `pick` suits `monster` no better, so more of the
    /// kind is owed.
    fn ammo_ran_out(
        &self,
        launcher: &Weapon,
        pick: &Ammo,
        monster: &Monster,
        rule: &MonsterRule,
        field: &Field,
    ) -> bool {
        self.ammo_kind.get(&launcher.id).is_some_and(|k| {
            !k.infinite()
                && !same_ammo(&pick.name, &k.name)
                && !field.ammo.iter().any(|a| same_ammo(&a.name, &k.name))
                && !suits_better(
                    self.ammo_rank(pick, launcher, monster, rule),
                    self.ammo_rank(k, launcher, monster, rule),
                )
        })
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
            || field.quiver_shoots()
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

    /// The kind of fighter the character is: that of the first listed weapon carried, a caster
    /// among them as RynthAi's main kind, else of the melee weapon or launcher held or put away
    /// to debuff. `None` when nothing says.
    fn main_kind(&self, field: &Field) -> Option<Arm> {
        let fighting = |w: &&Weapon| matches!(w.arm, Arm::Melee | Arm::Missile);
        // A caster makes a mage only of a character with War or Void Magic to attack with.
        let mage = self.schools.is_none_or(|(war, void)| war || void);
        self.settings
            .weapons
            .iter()
            .find_map(|n| {
                field
                    .weapons
                    .iter()
                    .filter(|w| fighting(w) || (mage && w.arm == Arm::Caster && !w.off_hand))
                    .find(|w| w.name.eq_ignore_ascii_case(n.trim()))
            })
            // A script that picks the spells makes a mage of anyone whose list names a caster
            // and no other weapon.
            .or_else(|| {
                let script = !mage && self.scripts.held(Kind::Attack);
                let casters = field
                    .weapons
                    .iter()
                    .filter(|w| w.arm == Arm::Caster && !w.off_hand);
                casters.filter(|_| script).find(|w| {
                    let mut listed = self.settings.weapons.iter();
                    listed.any(|n| w.name.eq_ignore_ascii_case(n.trim()))
                })
            })
            .or_else(|| field.held().filter(fighting))
            .or_else(|| {
                self.put_back
                    .and_then(|id| field.weapons.iter().find(|w| w.id == id))
                    .filter(fighting)
            })
            .map(|w| w.arm.kind())
    }

    /// The weapon in hand when it can be fought with, else the first that can, else the caster
    /// in hand. A caster is no weapon to a character with no magic to attack with, as RynthAi's.
    fn in_hand<'f>(&self, field: &'f Field) -> Option<&'f Weapon> {
        field
            .held()
            .filter(|w| match w.arm {
                Arm::Caster => self.caster_fights,
                _ => self.usable(w, field),
            })
            .or_else(|| self.listed(field).next())
            .or_else(|| field.held().filter(|w| w.arm == Arm::Caster))
    }

    /// The slayer of `monster`'s kind among the listed weapons, the biggest bonus first (RynthAi's
    /// BestSlayer). With
    /// [`CombatSettings::slayer_element`], only one of the element wanted where a listed weapon
    /// has it.
    fn slayer<'f>(
        &self,
        monster: &Monster,
        rule: &MonsterRule,
        field: &'f Field,
    ) -> Option<&'f Weapon> {
        let kind = monster.kind()?;
        let wanted = if self.settings.slayer_element {
            let worth = |w: &Weapon| self.worth(monster, w, field);
            rule.damage
                .or_else(|| choose::best_weapon_by(self.listed(field), &worth).map(|(_, t, _)| t))
                .filter(|t| {
                    self.listed(field)
                        .any(|w| w.strikes_for(rule) & t.mask() != 0)
                })
        } else {
            None
        };
        // Of two with one bonus: the rule's damage type, else what the monster is weakest to, its
        // rending counted; then the one held, then the list's order.
        let element = |w: &Weapon| match rule.damage {
            Some(d) => f32::from(u8::from(w.strikes_for(rule) & d.mask() != 0)),
            None => self.worth(monster, w, field).map_or(0.0, |(_, s)| s),
        };
        let at = |w: &Weapon| {
            let same = |n: &String| n.trim().eq_ignore_ascii_case(&w.name);
            (self.settings.weapons.iter().position(same)).unwrap_or(usize::MAX)
        };
        self.listed(field)
            .filter(|w| wanted.is_none_or(|t| w.strikes_for(rule) & t.mask() != 0))
            .filter_map(|w| {
                let (k, bonus) = w.slayer?;
                let bonus = bonus.unwrap_or(SLAYER_UNKNOWN);
                (k == kind && bonus > SLAYER_MIN).then_some((w, bonus))
            })
            .max_by(|(a, x), (b, y)| {
                x.total_cmp(y)
                    .then(element(a).total_cmp(&element(b)))
                    .then(a.held.cmp(&b.held))
                    .then(at(b).cmp(&at(a)))
                    .then(b.id.cmp(&a.id))
            })
            .map(|(w, _)| w)
    }

    /// The best listed weapon against `monster` by the table's row (a caster by its best spell,
    /// its bonus and rending counted): a slayer of its kind first, and the weapon held kept unless
    /// the best does [`CombatSettings::swap_gain_percent`] more.
    fn best_listed<'f>(
        &self,
        monster: &Monster,
        rule: &MonsterRule,
        field: &'f Field,
    ) -> Option<&'f Weapon> {
        if let Some(w) = self.slayer(monster, rule, field) {
            return Some(w);
        }
        let worth = |w: &Weapon| self.worth(monster, w, field);
        let (best, _, bs) = choose::best_weapon_by(self.listed(field), &worth)?;
        let kept = field
            .held()
            .filter(|h| h.id != best.id && self.listed(field).any(|w| w.id == h.id))
            .filter(|h| worth(h).is_some_and(|(_, hs)| bs < hs * self.settings.swap_gain()));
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
        if self.off_wanted(field).is_some()
            || field.off_hand().is_some()
            || field.held().is_some_and(|w| !w.shares_hands())
        {
            return None;
        }
        let ok = |sh: &&Shield| sh.unmet.is_none() && !self.resting.contains_key(&sh.id);
        self.off_back
            .and_then(|id| field.shields.iter().filter(ok).find(|sh| sh.id == id))
            // With None only what the fight took off goes back.
            .or_else(|| {
                if mode == OffHand::None {
                    return None;
                }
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
                let any = || field.shields.iter().filter(ok).min_by_key(|sh| sh.id);
                listed().or_else(|| any().filter(|_| mode == OffHand::Shield))
            })
            .map(|sh| (sh.id, sh.name.clone()))
    }

    /// The shield worn at a death goes back on once it is in the pack again, for
    /// [`OFF_LOST_KEPT`] (RynthAi's `NotePlayerDeath` and `OffhandToPutBack`).
    fn off_hand_after_death(&mut self, f: &Field, deaths: u32, now: Duration) {
        let died = self.off_deaths.is_some_and(|d| deaths > d);
        self.off_deaths = Some(deaths);
        if died {
            let worn = self
                .off_worn
                .filter(|(_, at)| now.saturating_sub(*at) <= OFF_WORN_WITHIN)
                .map(|(id, _)| id);
            if let Some(id) = self.off_back.take().or(worn) {
                self.off_lost = Some((id, now));
            }
        }
        let shield = f.shields.iter().find(|s| s.held).map(|s| s.id);
        if let Some((id, at)) = self.off_lost {
            let since = now.saturating_sub(at);
            // What the hands hold shows a moment after the death.
            let done = f
                .off_hand()
                .is_some_and(|(on, _)| on != id || since > OFF_LOST_SHOWS);
            if done || since > OFF_LOST_KEPT {
                self.off_lost = None;
            } else if f.off_hand().is_none() && f.shields.iter().any(|s| s.id == id) {
                self.off_back = Some(id);
            }
        }
        if let Some(id) = shield {
            self.off_worn = Some((id, now));
        }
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

    /// What goes in the off hand whatever is there now, by id and name, and whether it is a
    /// weapon: the rule's, else with the Weapon setting the main weapon's partner.
    fn off_wanted(&self, field: &Field) -> Option<(u32, String, bool)> {
        if self.rule_off_item.is_some() {
            return self.off_item_named(field);
        }
        self.partner(field).map(|w| (w.id, w.name.clone(), true))
    }

    /// The listed one-handed weapon that goes beside the one in hand with the Weapon setting and
    /// Dual Wield trained, as RynthAi's OffhandPlanner: of its damage type first, then the one
    /// there now, then in the list's order. One a rule picks by name is kept for the main hand.
    fn partner<'f>(&self, field: &'f Field) -> Option<&'f Weapon> {
        if self.off_hand_mode() != OffHand::Weapon || !self.dual {
            return None;
        }
        let one_handed = |w: &Weapon| w.arm == Arm::Melee && w.shares_hands();
        let main = field.held().filter(|w| one_handed(w))?;
        let at = |w: &Weapon| {
            let same = |n: &String| n.trim().eq_ignore_ascii_case(&w.name);
            self.settings.weapons.iter().position(same)
        };
        field
            .weapons
            .iter()
            .filter(|w| w.id != main.id && one_handed(w) && at(w).is_some())
            .filter(|w| w.off_hand || !self.picked(&w.name))
            .filter(|w| w.unmet.is_none() && !self.resting.contains_key(&w.id))
            .min_by_key(|w| (w.damage & main.damage == 0, !w.off_hand, at(w), w.id))
    }

    /// The off hand wanted, put on beside a one-handed weapon: what else is there goes to the
    /// pack first.
    fn off_item_step<C: From<Command>>(
        &mut self,
        field: &Field,
        c: Option<&Character>,
    ) -> Option<Step<C>> {
        let wanted = self.off_wanted(field);
        let want = (self.rule_off_item.clone())
            .or_else(|| wanted.as_ref().map(|(_, name, _)| name.clone()))?;
        if !field.held().is_some_and(Weapon::shares_hands) || c.is_some_and(|c| !c.items_ready) {
            return None;
        }
        if field
            .off_hand()
            .is_some_and(|(_, n)| n.eq_ignore_ascii_case(&want))
        {
            return None;
        }
        let Some((id, name, weapon)) = wanted else {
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
            self.sent = Some(Sent::Stow(Some(id)));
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
    /// pack, a shield to be put back after, whatever Off Hand says.
    fn clear_off_hand<C: From<Command>>(
        &mut self,
        w: &Weapon,
        field: &Field,
        c: Option<&Character>,
    ) -> Option<Step<C>> {
        if w.shares_hands() {
            return None;
        }
        let (id, name) = field.off_hand()?;
        let me = c?.id;
        let name = name.to_owned();
        if field.shields.iter().any(|sh| sh.id == id) {
            self.off_back = Some(id);
        }
        self.sent = Some(Sent::Stow(Some(w.id)));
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

    /// Readies `launcher` for the Universal Quiver charm: ammunition of another type in the slot
    /// is put away, as the server would try it in place of the quiver's.
    fn quiver_ready<C: From<Command>>(
        &mut self,
        launcher: &Weapon,
        field: &Field,
        c: Option<&Character>,
        now: Duration,
    ) -> Option<Step<C>> {
        let Some(on) = field.ammo.iter().find(|a| a.held) else {
            if !self.quiver_said {
                self.quiver_said = true;
                self.details.push(format!(
                    "The Universal Quiver charm is on, so the {} shoots with the ammunition slot \
                     empty.",
                    launcher.name
                ));
            }
            return None;
        };
        let c = c?;
        let tried = self.ammo_swapped.get(&launcher.id);
        if tried.is_some_and(|t| now.saturating_sub(*t) < AMMO_SWAP_REST) {
            return None;
        }
        if !c.items_ready {
            return Some(Step::Working);
        }
        self.ammo_swapped.insert(launcher.id, now);
        self.sent = Some(Sent::Stow(None));
        self.say(
            format!("Putting the {} away for the Universal Quiver.", on.name),
            false,
        );
        Some(Step::Act(
            act(
                ActionKind::Use,
                AutoDomain::Combat,
                Command::Take {
                    item: on.id,
                    container: c.id,
                },
                &format!("putting the {} in the pack", on.name),
            )
            .yielding(),
        ))
    }

    /// Fast Weapon Swap: before a swap from or to a caster, or between two weapons of
    /// [`same_kind`], out of a fighting stance, the character goes to peace, where the server
    /// moves items at once and no stance change waits behind another. Peace not reached in
    /// [`SWAP_PEACE_WAIT`] lets the swap go on.
    fn swap_peace<C: From<Command>>(
        &mut self,
        to: &Weapon,
        field: &Field,
        c: Option<&Character>,
        now: Duration,
    ) -> Option<Step<C>> {
        let c = c?;
        let held = field.held()?;
        if !self.settings.fast_swap
            || c.stance == Stance::Peace
            || held.id == to.id
            || !(held.arm == Arm::Caster || to.arm == Arm::Caster || same_kind(held, to, field))
        {
            return None;
        }
        if let Some((_, at)) = self.swap_peace.filter(|(id, _)| *id == to.id) {
            return (now.saturating_sub(at) < SWAP_PEACE_WAIT).then_some(Step::Working);
        }
        self.swap_peace = Some((to.id, now));
        self.sent = Some(Sent::SwapPeace);
        self.swung = None;
        Some(Step::Act(act(
            ActionKind::Mode,
            AutoDomain::Combat,
            Command::Fight(false),
            &format!("switching to peace mode to equip the {} faster", to.name),
        )))
    }

    /// Whether a monster near is hitting the character, for Skip Swaps Under Attack.
    fn hit_near(&self, field: &Field, now: Duration) -> bool {
        field.monsters.iter().any(|m| {
            m.distance <= ON_YOU_DETOUR
                && self
                    .hurt_by
                    .get(&m.id)
                    .is_some_and(|t| now.saturating_sub(*t) < ON_YOU_FOR)
        })
    }

    /// Debuffs due with a melee weapon or a launcher in hand, the fight's own weapon not a
    /// caster, and the caster in the pack: a detour to the caster would begin.
    fn detour_needed(&self, field: &Field, fights_with: Option<&Weapon>) -> bool {
        !self.detour.active()
            && field.held().is_some_and(|w| w.arm != Arm::Caster)
            && fights_with.is_none_or(|w| w.arm != Arm::Caster)
            && self.caster(field).is_some_and(|w| !w.held)
    }

    /// Whether the weapon a detour put away is a melee one that reaches `m` through a wall.
    fn reached_by_the_weapon_away(&self, m: &Monster, field: &Field) -> bool {
        self.settings.sight.melee_through_walls
            && m.distance <= SightRules::MELEE_THROUGH
            && self
                .put_back
                .and_then(|id| field.weapons.iter().find(|w| w.id == id))
                .is_some_and(|w| w.arm == Arm::Melee)
    }

    /// Why no detour to the caster may begin for monster `key` now, or `None`.
    fn detour_refusal(&mut self, key: u32, field: &Field, now: Duration) -> Option<String> {
        if !self.settings.debuff_swap {
            return Some("Swap to a Casting Weapon for Debuffs is disabled".into());
        }
        if field.through_walls.contains(&key) {
            return Some(format!("{WALL_STOPS_SPELLS} to it"));
        }
        let hit = self.settings.debuff_swap_unhit && self.hit_near(field, now);
        self.detour.why_not(key, hit, now)
    }

    /// A wield of `id` failed: after a few it rests a while, at once when the server says the
    /// character's skill is too low for it (`low`).
    fn wield_failed(&mut self, id: u32, field: &Field, low: bool) {
        let n = self.wield_fails.entry(id).or_insert(0);
        *n += 1;
        if *n < WIELD_TRIES && !low {
            return;
        }
        self.wield_fails.remove(&id);
        let weapon = field.weapons.iter().find(|w| w.id == id);
        let unmet = weapon.and_then(|w| w.unmet.as_deref());
        let picked = weapon.is_some_and(|w| self.picked(&w.name));
        let rest = match picked {
            true if unmet.is_some() => WIELD_REST_UNMET,
            true => WIELD_REST_PICKED,
            false if low => WIELD_REST_SKILL,
            false => WIELD_REST,
        };
        if unmet.is_some() {
            self.unmet_rests.insert(id);
        }
        self.resting.insert(id, self.now + rest);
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
        let why = match unmet {
            Some(why) => format!(": {}", why.trim_end_matches('.')),
            None if low => {
                " because the server requires a higher skill level to wield it".to_owned()
            }
            None => format!(" after {WIELD_TRIES} attempts"),
        };
        let long = match rest.as_secs() / 60 {
            1 => "a minute".to_owned(),
            n => format!("{n} minutes"),
        };
        let line =
            format!("The {name} could not be equipped{why}. Auto-Combat will skip it for {long}.");
        if picked {
            self.tell_of_pick(name, "wield", line.clone());
        }
        self.note_on(id, "wield", line);
    }

    /// One environment hit on `id`, the older ones out of the window forgotten.
    fn env_hit(&mut self, id: u32, now: Duration) {
        let window = self.settings.env.window;
        let hits = self.env_hits.entry(id).or_default();
        hits.retain(|t| now.saturating_sub(*t) <= window);
        hits.push(now);
    }

    /// Whether `id` has had enough environment hits within the window to set the response off.
    fn env_tripped(&mut self, id: u32, now: Duration) -> bool {
        let (window, most) = (self.settings.env.window, self.settings.env.hits.max(1));
        self.env_hits.get_mut(&id).is_some_and(|hits| {
            hits.retain(|t| now.saturating_sub(*t) <= window);
            hits.len() >= most as usize
        })
    }

    fn leave(&mut self, id: u32, name: &str, now: Duration, why: &str) {
        self.leave_for(id, name, now, self.settings.leave_unreached, why);
    }

    /// The step aside due after casts in a row that landed nothing, and the wait after it.
    fn resync<C: From<Command>>(&mut self, w: &Observation, now: Duration) -> Option<Step<C>> {
        let since = self.resynced.map(|at| now.saturating_sub(at));
        if since.is_some_and(|s| s < RESYNC_SETTLE) {
            return Some(Step::Working);
        }
        let blank = blank_attacks(&self.blank_casts, now, self.settings.attack_settle);
        if blank < RESYNC_AFTER || since.is_some_and(|s| s < RESYNC_EVERY) || w.airborne {
            return None;
        }
        self.blank_casts.clear();
        self.sent = Some(Sent::Sidestep);
        self.details.push(format!(
            "Moving one step to the side to update the server after {blank} consecutive casts without a hit."
        ));
        let left = self.resync_left;
        self.resync_left = !left;
        Some(Step::Act(act(
            ActionKind::Move,
            AutoDomain::Combat,
            Command::Sidestep { left },
            "stepping aside",
        )))
    }

    /// Whether the attack in flight will plainly bring nothing: a swing never begun with the
    /// character standing still, or a shot at point blank unanswered (RynthAi's SampleMeleeQuiet
    /// and PointBlankStallMs). Not while the stall ladder rests or a step of it has its time.
    fn attack_stuck(&self, view: &View<'_>) -> bool {
        let since = |at: Duration| view.now.saturating_sub(at);
        let (Some(Sent::Attack(id)), Some(sent), Some(field)) =
            (&self.sent, self.attack_sent, view.world.field.as_ref())
        else {
            return false;
        };
        // A blow landed since is news of the fight, though the attack has no answer yet.
        let heard = self.landed.map_or(sent, |at| at.max(sent));
        let waits = match self.stall {
            Some((_, _, at)) => since(at) < STALL_STEP,
            None => self.stall_rest.is_some_and(|r| view.now < r),
        };
        if waits || view.world.character.as_ref().is_some_and(|c| c.busy) {
            return false;
        }
        match field.held().map_or(Arm::Melee, |w| w.arm) {
            Arm::Melee => {
                view.now >= self.bar_full + STALL_QUIET
                    && since(heard) >= STALL_QUIET
                    && self.stood.is_some_and(|(_, at)| since(at) >= STOOD_FOR)
                    && self.animated.is_none_or(|at| since(at) >= NO_SWING_FOR)
            }
            Arm::Missile => {
                since(heard) >= STALL_POINT_BLANK
                    && field
                        .monster(*id)
                        .is_some_and(|m| m.distance <= POINT_BLANK)
            }
            _ => false,
        }
    }

    /// Whether the attack sent again brought the character no nearer to `m`, fought in melee: the
    /// server's walk to it stops at a wall, or short of a large body (RynthAi's MeleeReachWatch).
    fn no_walk_reaches(&self, m: &Monster) -> bool {
        self.no_walk_streak < NO_WALK_STREAK
            && m.distance > NEXT_TO
            && self
                .walk_from
                .is_some_and(|(id, from)| id == m.id && m.distance > from - WALK_CLOSES)
    }

    /// Leaves `m`, which no walk reaches, longer each time and though it hits the character.
    fn leave_unwalked(&mut self, m: &Monster, now: Duration) {
        self.walk_from = None;
        self.no_walk_streak += 1;
        let times = self.no_walks.entry(m.id).or_default();
        let span = (NO_WALK_FOR * (1 << (*times).min(8))).min(NO_WALK_MOST);
        *times += 1;
        self.stall = None;
        self.leave_for(
            m.id,
            &m.name,
            now,
            span,
            &format!(
                "the walk to it got no nearer than {:.1} meters, so a wall may be in the way.",
                m.distance
            ),
        );
        self.unhurt.insert(m.id);
    }

    /// Leave `id` alone a while, and why.
    fn leave_for(&mut self, id: u32, name: &str, now: Duration, span: Duration, why: &str) {
        self.left.insert(id, (now + span, why.to_owned()));
        self.unreached.remove(&id);
        if self.target.as_ref().is_some_and(|t| t.id == id) {
            self.target = None;
        }
        let secs = span.as_secs();
        let long = if secs < 60 {
            format!("{secs} seconds")
        } else if secs == 60 {
            "a minute".to_owned()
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

/// Whether `to` takes the place of `held` with nothing else changing hands but a shield: a melee
/// weapon for a melee weapon, or a launcher for a launcher the ammunition ready fits.
fn same_kind(held: &Weapon, to: &Weapon, field: &Field) -> bool {
    match (held.arm, to.arm) {
        (Arm::Melee, Arm::Melee) => true,
        (Arm::Missile, Arm::Missile) => {
            to.ammo != 0
                && (field.quiver_shoots() || field.ammo.iter().any(|a| a.held && a.kind == to.ammo))
        }
        _ => false,
    }
}

/// Whether a walk failed for want of a way there, not for something met on it.
fn no_way(why: &str) -> bool {
    ["door_shut", "no_path", "no_route"]
        .iter()
        .any(|w| why.starts_with(w))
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
    /// The kill's corpse waited for, and once it came, Auto-Loot's opening it, before anything
    /// moves on (DeathWaitHolds): a looting turn behind Auto-Loot's own, as RynthAi's death wait
    /// gives Looting the tick, so the route waits and Auto-Heal tops off meanwhile.
    fn corpse_wait_want(&mut self, w: &Observation, now: Duration) -> Option<Want> {
        let mut wait = self.corpse_wait.take()?;
        if !wait.holds(w, &mut self.deaths, now) {
            return None;
        }
        let want = Want::looting(format!("Waiting for the corpse of {}.", wait.name)).after_loot();
        self.corpse_wait = Some(wait);
        Some(want)
    }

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
            && !world.stance_held
            && !c.busy
            && !c.fighting
            && !world.threat.pressing()
            && !world.threat.struck()
            // Nor hit by one it leaves alone, which keeps no hunt waiting.
            && self.attackers.is_empty()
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

impl State {
    /// The server shoots or swings on at a monster by itself, with no look for a wall: the attack
    /// is let go of once one stands between, whatever has the turn meanwhile (RynthAi's
    /// `StopShotsIntoWalls`).
    fn walled_attack<C: From<Command>>(
        &mut self,
        view: &View<'_>,
        now: Duration,
    ) -> Option<Action<C>> {
        let walled = self
            .swung
            .filter(|id| !self.dead.contains(id))
            .and_then(|id| {
                let field = view.world.field.as_ref()?;
                let m = field.monster(id).filter(|m| m.in_sight == Some(false))?;
                let arm = field.held().map_or(Arm::Melee, |w| w.arm);
                Some((id, m.name.clone(), arm))
            });
        let Some((id, name, arm)) = walled else {
            self.swung_walled = None;
            return None;
        };
        let since = *self.swung_walled.get_or_insert(now);
        let shot = matches!(arm, Arm::Missile | Arm::Thrown);
        if !shot && now.saturating_sub(since) < WALLED_CANCEL {
            return None;
        }
        Some(self.let_go_of(id, &format!("{name}, which is behind a wall")))
    }

    /// The server runs on after a monster by itself: the attack is let go of once it is past the
    /// reach it is kept to, where RynthAi drops it and goes to peace. Pyreal's peace waits while an
    /// attack is out. A pull keeps its own distance.
    fn strayed_attack<C: From<Command>>(&mut self, view: &View<'_>) -> Option<Action<C>> {
        let id = self
            .swung
            .filter(|id| self.kite.is_none() && !self.dead.contains(id))?;
        let m = view.world.field.as_ref()?.monster(id)?;
        if m.distance <= self.settings.range + self.settings.kept_past() {
            return None;
        }
        let what = format!("{}, which is {} meters away", m.name, m.distance.round());
        Some(self.let_go_of(id, &what))
    }

    /// Ends the server's attack on `id`, beside the turn.
    fn let_go_of<C: From<Command>>(&mut self, id: u32, what: &str) -> Action<C> {
        self.swung = None;
        self.swung_walled = None;
        self.letting_go = Some(id);
        act(
            ActionKind::Attack,
            AutoDomain::Combat,
            Command::CancelAttack,
            &format!("stopping the attack on {what}"),
        )
    }
}

/// Whether an item's use at peace (a scroll read, a kit) is still playing. The server puts the
/// character back at peace as it ends, so a stance taken before then is lost on it though the
/// client shows it, and swings after swings do nothing.
fn use_plays_out(s: &mut State, c: Option<&Character>, now: Duration) -> bool {
    if !c.is_some_and(|c| c.busy && c.stance == Stance::Peace) {
        s.using = None;
        return false;
    }
    now.saturating_sub(*s.using.get_or_insert(now)) < USE_PLAYS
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
/// the first step, and one fought in melee that the character got no nearer to is left.
fn stall_step<C: From<Command>>(
    s: &mut State,
    m: &Monster,
    t: &Target,
    held: Option<&Weapon>,
    c: Option<&Character>,
    now: Duration,
) -> Option<Step<C>> {
    let since = |at: Duration| now.saturating_sub(at);
    let stuck = s.stuck.take() == Some(m.id);
    let close_shot = held.is_some_and(|w| w.arm == Arm::Missile) && m.distance <= POINT_BLANK;
    let wait = if close_shot {
        STALL_POINT_BLANK
    } else {
        STALL_AFTER
    };
    let step = match s.stall {
        None => {
            let due = t.attacking.is_some_and(|a| since(a) >= wait || stuck)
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
    let melee = held.is_none_or(|w| w.arm == Arm::Melee);
    if step == 2 && melee && s.no_walk_reaches(m) {
        s.leave_unwalked(m, now);
        return cancel(s, "stopping the attack on a monster no walk reaches");
    }
    let held = held.filter(|w| w.arm != Arm::Caster).zip(c);
    s.stall = Some((m.id, step, now));
    match step {
        1 => {
            s.note_on(
                m.id,
                "stall1",
                format!(
                    "No blow landed on {name} for {:.0} seconds, so the attack is sent again.",
                    t.attacking.map_or(wait, since).as_secs_f32()
                ),
            );
            s.walk_from = Some((m.id, m.distance));
            cancel(s, "canceling the attack to send it again")
        }
        2 => {
            s.note_on(
                m.id,
                "stall2",
                format!("Still no blow landed on {name}, so it is chosen again."),
            );
            s.target = None;
            s.skipped = Some((m.id, now + STALL_SKIP));
            cancel(s, "canceling the attack to choose the monster again")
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
            s.sent = Some(Sent::Stow(None));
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
    fn log_cat(&self) -> LogCat {
        LogCat::Combat
    }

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
        s.deaths.see(view.world, view.now);
        s.pets_see(view.world, view.now);
        s.care_see(view.world, view.now);
        s.watch_idle(view.world, view.now);
        s.ammo_see(view.world, view.now);
        s.kits_see(view.world, view.now);
        s.scripts_see(view.world.field.as_ref());
    }

    // The healing pet's heal is read with Auto-Combat off too, as RynthAi's Pets tab reads it
    // with the macro off. So are the crafter's chat lines and its top-off's danger, for Make
    // ammo now.
    fn see_off(&mut self, view: &View<'_>) {
        let mut s = self.s.borrow_mut();
        s.care_see(view.world, view.now);
        s.ammo_see(view.world, view.now);
        s.kits_see(view.world, view.now);
        s.scripts.no_fight();
    }

    // An attack the server runs on past the range or repeats into a wall is let go of first,
    // whatever has the turn. Then the Pets tab's presses, the healing pet and the cosmetic pet,
    // then the pet summoner, go beside the turn ahead of the fight, as RynthAi's heartbeat runs
    // them before the fight's step. They are asked every tick and never take the fight's turn.
    fn background_now(&mut self, view: &View<'_>) -> Option<Action<C>> {
        let mut s = self.s.borrow_mut();
        s.letting_go = None;
        let stray = s.strayed_attack(view);
        if let Some(a) = stray.or_else(|| s.walled_attack(view, view.now)) {
            s.summons.sent = false;
            s.summons.care.sent = false;
            return Some(a);
        }
        s.summons.care.sent = false;
        if let Some(a) = s.care_due(view.world, view.now, true) {
            s.summons.sent = false;
            return Some(a);
        }
        s.summons.care.sent = false;
        let action = s.summon_due(view.world, view.now);
        s.summons.sent = action.is_some();
        action
    }

    // With Auto-Combat off or the run paused the healing and cosmetic pets and the presses go
    // on, as the Pets tab runs with RynthAi's macro off. So does Make ammo now, as RynthAi's
    // runs with the macro off, and a top-off left going is stopped.
    fn off_duty(&mut self, view: &View<'_>) -> Option<Action<C>> {
        let mut s = self.s.borrow_mut();
        if s.ammo_asked() {
            let why = if view.world.run_going {
                "Auto-Combat was turned off"
            } else {
                "the run was stopped"
            };
            let (hold, scene) = s.ammo_hold(view.world, view.now, Some(why));
            if let Some(a) = s.ammo_work(hold, &scene, view.world) {
                return Some(a);
            }
        }
        // Make kits by hand, as RynthAi's runs with the macro off; a when-low run stops.
        if s.kits_asked() {
            if let Some(a) = s.kits_off_duty(view.world, view.now) {
                s.sent = Some(Sent::Kit);
                return Some(a);
            }
        }
        if !s.care_wanted() {
            return None;
        }
        s.care_due(view.world, view.now, false)
    }

    fn off_duty_answered(&mut self, answer: &Answer, view: &View<'_>) {
        let mut s = self.s.borrow_mut();
        if let Some(Sent::Craft(out)) = s.sent.take_if(|t| matches!(t, Sent::Craft(_))) {
            s.ammo_answered(&out, answer, view.now);
        } else if s.sent.take_if(|t| matches!(t, Sent::Kit)).is_some() {
            s.kits_answered(answer, view.now);
        }
    }

    fn off_duty_wanted(&self) -> bool {
        let s = self.s.borrow();
        s.care_wanted() || s.ammo_asked() || s.kits_asked()
    }

    fn off_duty_paused(&self) -> bool {
        self.s.borrow().care_wanted()
    }

    fn asked_pending(&self) -> bool {
        let s = self.s.borrow();
        s.pet_pressed() || s.ammo_asked() || s.kits_asked()
    }

    // Peace Mode When Idle goes beside the turn, so a walk or a pick up under way goes on. It
    // waits while looting has work, as RynthAi's HoldIdlePeace: on ACE a stance change cancels
    // the server's walk or turn to a corpse being opened.
    fn background(&mut self, view: &View<'_>) -> Option<Action<C>> {
        if view.world.looting {
            return None;
        }
        let now = view.now;
        let mut s = self.s.borrow_mut();
        s.summons.sent = false;
        s.summons.care.sent = false;
        s.peace_due(now).then(|| s.idle_peace(now))
    }

    // One not sent is no try that didn't take.
    fn background_answered(&mut self, answer: &Answer, _view: &View<'_>) {
        let mut s = self.s.borrow_mut();
        if let Some(id) = s.letting_go.take() {
            // Not sent: the attack runs on, unless another has gone out since.
            if matches!(answer, Answer::Refused(_)) {
                s.swung.get_or_insert(id);
            }
        } else if std::mem::take(&mut s.summons.sent) {
            s.summon_answered(answer);
        } else if std::mem::take(&mut s.summons.care.sent) {
            // The server answers a use of an essence the same whether it worked or not, so what
            // came of it is read from the pets out.
        } else if matches!(answer, Answer::Refused(_)) {
            s.peace_tries = 0;
        }
    }

    // An essence not appraised yet is appraised beside the turn, so the summoner can tell a
    // combat pet's essence from a passive one.
    fn aside(&mut self, _view: &View<'_>) -> Option<Action<C>> {
        let id = self.s.borrow_mut().pet_appraisal()?;
        Some(
            Action::command(
                ActionKind::Use,
                Some(AutoDomain::Combat),
                C::from(Command::Appraise(id)),
                "assessing a pet essence to see what it summons".to_owned(),
            )
            .routine(),
        )
    }

    // An attack or a spell held back a moment is looked at once more: a wall that has come between
    // since stops it (RynthAi's last look, `WallStopsAttack`).
    fn still_fits(&self, view: &View<'_>) -> bool {
        let target = match self.s.borrow().sent {
            Some(
                Sent::Attack(id)
                | Sent::Debuff { target: id, .. }
                | Sent::Bolt {
                    target: id,
                    ring: false,
                    ..
                },
            ) => id,
            _ => return true,
        };
        let field = view.world.field.as_ref();
        field
            .and_then(|f| f.monster(target))
            .is_none_or(Monster::seen)
    }

    // One Auto-Combat would not fight now, though it hits the character: out of sight, out of
    // reach or range, left alone, behind a closed door or in lava. No fight for the others, so a
    // hunt walks on rather than stand there to be hit.
    fn out_of_reach(&self, m: &Monster) -> bool {
        let s = self.s.borrow();
        !m.seen()
            || s.past_leash(m)
            || matches!(
                s.barred(m, s.settings.kept_past(), 2.0 * BOUND_MARGIN),
                Some(
                    Bar::Far
                        | Bar::Ghost
                        | Bar::Left
                        | Bar::Reach
                        | Bar::Bounds
                        | Bar::InHurt
                        | Bar::Hurt
                        | Bar::Door
                        | Bar::Window
                )
            )
    }

    // The walk up to a monster nothing reaches stops for another that would be fought now. One a
    // wall stands before does not stop it, unless it hurts the character through it.
    fn lets_go(&mut self, view: &View<'_>) -> bool {
        let s = self.s.borrow();
        if s.attack_stuck(view) {
            return true;
        }
        let Some(Sent::Approach(id)) = s.sent else {
            return false;
        };
        let Some(f) = view.world.field.as_ref() else {
            return false;
        };
        let at_range = f
            .held()
            .is_some_and(|w| matches!(w.arm, Arm::Caster | Arm::Missile | Arm::Thrown));
        let there = |m: &Monster| {
            (!f.through_walls.contains(&m.id) || s.hurting(m.id, view.now))
                && (m.in_sight == Some(true) || (!at_range && s.attacking_you(m)))
        };
        s.choose(f).is_some_and(|(m, _)| m.id != id && there(&m))
    }

    fn want(&mut self, view: &View<'_>) -> Option<Want> {
        let now = view.now;
        let mut s = self.s.borrow_mut();
        let field = view.world.field.clone()?;
        // Make kits when low goes ahead of the fight and of ammunition, as RynthAi's tick runs it.
        if let Some(why) = s.kits_want(view.world, now) {
            return Some(Want::because(why));
        }
        // Missile ammunition crafting next, ahead of combat too: it holds the turn while it crafts
        // or a top-off gets ready.
        let (hold, _) = s.ammo_hold(view.world, now, None);
        if hold != fletching::Hold::No {
            return Some(Want::because(s.ammo_why(hold)));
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
        let waiting = s.corpse_wait_want(view.world, now);
        let chosen = s.choose(&field);
        s.say_passed_over(&field, chosen.as_ref().map(|(m, _)| m.id));
        let Some((m, p)) = chosen else {
            // With nothing to fight, the fight's own off hand stands again.
            s.rule_off_hand = None;
            s.rule_off_item = None;
            if let Some(w) = waiting {
                return Some(w);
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
                // RynthAi's count of monsters in range behind walls.
                let hidden = field
                    .monsters
                    .iter()
                    .filter(|m| !m.seen() && s.free(m))
                    .filter(|m| s.settings.rules.rule_of(m, &s.matching).priority >= 0)
                    .count();
                let d = match (field.monsters.is_empty(), hidden) {
                    (true, _) => "No monsters in sight.".to_owned(),
                    (false, 0) => "No monster in range to fight.".to_owned(),
                    (false, 1) => "One monster in range is out of sight.".to_owned(),
                    (false, n) => format!("{n} monsters in range are out of sight."),
                };
                s.say(d, false);
            }
            return None;
        };
        // A launcher with nothing to shoot is no fight: said, and nothing sent.
        let c = view.world.character.clone();
        let rule = s.settings.rules.fought_of(&m, &s.matching).into_owned();
        s.weapon_after_heal(&rule, &field);
        let damage = s.damage_for(&m, &rule, &field, c.as_deref());
        if s.weapon_for(&m, &rule, &field, damage).is_none() {
            if let Some(l) = field
                .held()
                .filter(|w| w.arm == Arm::Missile && w.ammo != 0)
                .filter(|w| !field.quiver && s.ammo_for(&field, w, None).is_none())
            {
                let line = format!(
                    "There is no ammunition for the {}.{}",
                    l.name,
                    s.crafting_will_try()
                );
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
            .filter(|b| s.hit_past(*b, &m))
        {
            let line = format!(
                "{} is hitting you from {} meters away, so it is fought. It had been passed over: {}.",
                m.name,
                m.distance.round(),
                s.bar_words(bar, &m)
            );
            s.detail_on(m.id, &format!("fought {}", bar.key()), line);
            s.left.remove(&m.id);
            s.reach.remove(&m.id);
        }
        if s.target.as_ref().is_none_or(|t| t.id != m.id) {
            s.new_debuff_tries(m.id);
            // Taken up anew it may be stepped up to again; chosen again by the stall ladder, not.
            let laddered = s.stall.is_some_and(|(id, ..)| id == m.id);
            s.stepped_up.retain(|id| *id == m.id && laddered);
            let switched = s
                .target
                .as_ref()
                .is_some_and(|t| !s.dead.contains(&t.id) && field.monster(t.id).is_some());
            s.target = Some(Target {
                id: m.id,
                name: m.name.clone(),
                since: now,
                switched,
                health: m.health,
                health_at: now,
                stepped: now,
                failed: 0,
                unsent: None,
                heard: now,
                spoke: now,
                moved: now,
                place: m.place,
                answered: Vec::new(),
                attacking: None,
                last_attack: None,
                unseen: None,
                missing: None,
            });
        }
        Some(Want::because(format!(
            "{} is {} meters off, priority {p}.",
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
        if s.kits_holding() {
            return match s.kits_next(view.world, now) {
                Some(a) => {
                    s.sent = Some(Sent::Kit);
                    Step::Act(a)
                }
                None => Step::Working,
            };
        }
        let (hold, scene) = s.ammo_hold(view.world, now, None);
        if hold != fletching::Hold::No {
            return match s.ammo_work(hold, &scene, view.world) {
                Some(a) => Step::Act(a),
                None => Step::Working,
            };
        }
        // Attack Through Doors: the door opener has the turn. Nothing is attacked until it is done,
        // and the server's own attack is let go of once, or it keeps walking the character into
        // the door under the opener's use (RynthAi's `CombatManager.DoorHold`).
        if s.door_hold {
            if !s.door_held {
                s.door_held = true;
                s.say(
                    "Holding while a door is opened (Attack Through Doors).".into(),
                    false,
                );
                if s.swung.take().is_some() {
                    s.sent = Some(Sent::Cancel);
                    return Step::Act(act(
                        ActionKind::Attack,
                        AutoDomain::Combat,
                        Command::CancelAttack,
                        "letting go of the attack while a door is opened (Attack Through Doors)",
                    ));
                }
            }
            return Step::Working;
        }
        s.door_held = false;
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
                s.wield_failed(id, &field, false);
            }
        }
        // Back to the weapon put away to debuff, and the shield taken off, once nothing is left
        // to debuff with it.
        let Some(t) = s.target.clone() else {
            s.rule_off_hand = None;
            s.rule_off_item = None;
            s.detour.back(now);
            if let Some(line) = s.detour.tick(None, false, now) {
                s.note(line);
            }
            if let Some(back) = s.put_back {
                if c.is_none_or(|c| c.items_ready) {
                    let to = field.weapons.iter().find(|w| w.id == back).cloned();
                    if let Some(step) = to.and_then(|w| s.swap_peace(&w, &field, c, now)) {
                        return step;
                    }
                    s.swap_peace = None;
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
        let caster_ready = field.held().is_some_and(|w| w.arm == Arm::Caster)
            && c.is_none_or(|c| c.stance == Stance::Magic);
        if let Some(line) = s.detour.tick(Some(m.id), caster_ready, now) {
            s.note(line);
        }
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
        // the fight (the player away, another activity's turn) is not time spent on it, so its
        // clocks stand still for it.
        let gap = now.saturating_sub(t.stepped);
        if gap > PAUSED {
            if let Some(tt) = s.target.as_mut() {
                tt.since = (tt.since + gap).min(now);
                tt.health_at = (tt.health_at + gap).min(now);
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
            && !s.debuffs_only(&field)
            && now.saturating_sub(t.health_at) >= s.settings.give_up
            && now.saturating_sub(t.since) >= s.settings.give_up
        {
            let secs = s.settings.give_up.as_secs();
            // With no damage done it in that time, it stays left while it hits the character.
            let hurt = s
                .hurt
                .get(&m.id)
                .and_then(|h| h.at)
                .is_some_and(|at| now.saturating_sub(at) < s.settings.give_up);
            s.leave(
                m.id,
                &m.name,
                now,
                &format!("its health has not changed in {secs} seconds."),
            );
            if !hurt {
                s.unhurt.insert(m.id);
            }
            return Step::Done("gave up on the monster".into());
        }
        // Attacks that keep hitting it for no damage: nothing the character does hurts it.
        if s.hurt
            .get(&m.id)
            .is_some_and(|h| h.zero_hits >= UNHURT_AFTER && h.attacks >= UNHURT_AFTER)
        {
            s.hurt.remove(&m.id);
            s.leave(
                m.id,
                &m.name,
                now,
                &format!("{UNHURT_AFTER} attacks in a row hit it for no damage."),
            );
            s.unhurt.insert(m.id);
            return Step::Done("nothing hurts the monster".into());
        }
        // Hitting the Environment: missiles the server says struck a wall, or spells that brought
        // no word, set off the response chosen for them.
        let arm = field.held().map(|w| w.arm);
        let env = match arm {
            Some(Arm::Missile | Arm::Thrown) => s.settings.env.missile,
            Some(Arm::Caster) => s.settings.env.magic,
            _ => EnvResponse::Off,
        };
        if env != EnvResponse::Off {
            if arm == Some(Arm::Caster) {
                let blanks = blank_attacks(&t.answered, now, s.settings.attack_settle);
                let counted = s
                    .env_blanks
                    .filter(|(id, _)| *id == m.id)
                    .map_or(0, |b| b.1);
                for _ in counted..blanks {
                    s.env_hit(m.id, now);
                }
                s.env_blanks = Some((m.id, blanks.max(counted)));
            }
            if s.env_tripped(m.id, now) {
                s.env_hits.remove(&m.id);
                let rules = s.settings.env;
                let alternate = field.monsters.iter().any(|o| {
                    o.id != m.id
                        && o.seen()
                        && o.distance <= s.settings.range
                        && s.free(o)
                        && s.settings.rules.rule_of(o, &s.matching).priority >= 0
                });
                let closer = s.env_closer.get(&m.id).copied().unwrap_or(0);
                let what = if arm == Some(Arm::Caster) {
                    "spells keep stopping short of it"
                } else {
                    "missiles keep hitting the walls or objects in the way"
                };
                match (
                    env_step(env, closer, m.distance, &rules, alternate),
                    m.place,
                ) {
                    (EnvStep::NewTarget, _) => {
                        s.leave_for(m.id, &m.name, now, rules.skip, &format!("{what}."));
                        return Step::Done("the monster's attacks hit the environment".into());
                    }
                    (EnvStep::Closer(within), Some(place)) => {
                        *s.env_closer.entry(m.id).or_default() += 1;
                        s.env_blanks = None;
                        if let Some(tt) = s.target.as_mut() {
                            tt.answered.clear();
                            tt.attacking = None;
                        }
                        s.sent = Some(Sent::Closer(m.id));
                        let line =
                            format!("Moving closer to {}, to {within:.0} m: its {what}.", m.name);
                        s.note_on(m.id, &format!("env-closer {closer}"), line.clone());
                        s.say(line, false);
                        // Straight at it for a few seconds, as RynthAi's approach runs: no way
                        // round a wall is looked for.
                        return Step::Act(
                            act(
                                ActionKind::Move,
                                AutoDomain::Nav,
                                Command::MoveTo {
                                    object: Some(m.id),
                                    place,
                                    range: within,
                                    drops: false,
                                },
                                &format!("moving closer to {}", m.name),
                            )
                            .with_timeout(ENV_CLOSER_FOR),
                        );
                    }
                    _ => s.note_on(
                        m.id,
                        "env-keep",
                        format!(
                            "{}'s {what}, but it is the only monster in reach and already close, \
                             so it is fought on.",
                            m.name
                        ),
                    ),
                }
            }
        }
        // Attacks that went out and brought no hit, evade or resist: it can't be reached. With a
        // response to environment hits on for the weapon in hand, that response decides instead.
        let flies = field
            .held()
            .is_some_and(|w| matches!(w.arm, Arm::Caster | Arm::Missile | Arm::Thrown));
        let needed = if flies {
            s.settings.tries.max(1) as usize
        } else {
            BLANK_SWINGS
        };
        let blank = env == EnvResponse::Off
            && blank_attacks(&t.answered, now, s.settings.attack_settle) >= needed
            && t.attacking
                .is_some_and(|a| now.saturating_sub(a) >= UNREACHED_FOR);
        let on_you = s.hurting(m.id, now) || s.attacking_you(&m);
        // A swing at one the character evades is stepped in with, once; one that hurts it, or
        // that the step brought no blow on, is the stall ladder's.
        let step_in =
            blank && on_you && (flies || !s.hurting(m.id, now)) && s.stepped_up.insert(m.id);
        if blank && !on_you {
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
        // One hitting the character that nothing sent reaches stands out of the server's sight
        // where the client sees it in sight (round a corner the server's monster did not come
        // round).
        if step_in {
            s.note_on(
                m.id,
                "blocked",
                format!(
                    "Repositioning. {} can hit you, but your attacks cannot reach it.",
                    m.name
                ),
            );
            s.blocked.insert(m.id);
            if let Some(tt) = s.target.as_mut() {
                tt.answered.clear();
                tt.attacking = None;
            }
        }
        if let (true, Some(place)) = (s.blocked.remove(&m.id), m.place) {
            s.sent = Some(Sent::Approach(m.id));
            s.say(format!("Approaching {}.", m.name), false);
            return Step::Act(act(
                ActionKind::Move,
                AutoDomain::Nav,
                Command::Walk {
                    to: place,
                    within: BLOCKED_WITHIN,
                    // Where the character goes down is its route's to say, not a fight's.
                    drops: false,
                },
                &format!("approaching {}", m.name),
            ));
        }
        // The one fought went out of sight: nothing is sent at it for the moment it is kept, as
        // in RynthAi's scan grace.
        if m.in_sight == Some(false) {
            // Melee may reach it through the wall, so the weapon put away to debuff comes back.
            if s.detour.wants_caster() && s.reached_by_the_weapon_away(&m, &field) {
                s.target = None;
                return Step::Done(format!("{WALL_STOPS_SPELLS} to {}", m.name));
            }
            return Step::Working;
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
        if casting && rule.attack && rule.spells && s.wants_size(&m, &field, c) {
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
        if c.is_none_or(|c| c.items_ready) {
            s.check_pick(&m.name, &rule, &field, now);
        }
        // A listed weapon or ammunition for one whose damage is not known yet is appraised once,
        // so the rule's damage type or the table can choose among them.
        if rule
            .damage
            .is_some_and(|_| !matches!(rule.weapon, WeaponChoice::Named(_)))
            || (rule.damage.is_none()
                && DamageType::ELEMENTS
                    .iter()
                    .any(|t| s.table.share(&m, *t).is_some()))
        {
            let new = |id: &u32| !s.appraised.contains(id);
            let shot = |a: &Ammo| s.listed(&field).any(|w| w.ammo != 0 && w.ammo == a.kind);
            let ammo = (field.ammo.iter())
                .filter(|a| a.damage == 0 && a.count > 0 && !a.prismatic() && new(&a.id))
                .find(|a| shot(a));
            let unread = s
                .listed(&field)
                .find(|w| w.damage == 0 && new(&w.id))
                .map(|w| (w.id, w.name.clone()))
                .or_else(|| ammo.map(|a| (a.id, a.name.clone())));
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
        // As RynthAi, nothing goes out until a debuff's result is in: a resist does not say of which
        // spell it is.
        if let Some(id) = s.debuff_in_flight(now) {
            let name = field
                .monster(id)
                .map_or_else(|| "the monster".to_owned(), |m| m.name.clone());
            s.say(format!("Waiting for a debuff to reach {name}."), false);
            return Step::Working;
        }
        let damage = s.damage_for(&m, &rule, &field, c);
        let weapon = s.weapon_for(&m, &rule, &field, damage).cloned();
        // Said once a name when the held caster's own element is passed over for one that does more.
        if let (Some(d), Some(w)) = (damage, field.held().filter(|w| w.arm == Arm::Caster)) {
            let own = caster_element(w).filter(|o| *o != d && rule.damage.is_none());
            if let Some((own, dv, ov)) = own.and_then(|o| {
                Some((
                    o,
                    s.spell_worth(&m, Some(w), d)?,
                    s.spell_worth(&m, Some(w), o)?,
                ))
            }) {
                let line = format!(
                    "{} is fought with {}, which does it the most damage: {:.0} percent of it gets through. {}, the {}'s element, gets {:.0} percent through with the caster's bonus counted.",
                    m.name,
                    d.name().to_lowercase(),
                    dv * 100.0,
                    own.name(),
                    w.name,
                    ov * 100.0
                );
                s.note_on(0, &format!("own element {}", m.name), line);
            }
        }
        // Debuffs Only, unless the fight is to go on with a weapon.
        let only = rule.attack
            && s.debuffs_only(&field)
            && weapon.as_ref().is_none_or(|w| w.arm == Arm::Caster);
        // Debuffs first, from a caster.
        let due = s.debuffs_due(&m, &rule, &field, c, now, damage);
        let looked = s
            .short_debuffs_at
            .is_some_and(|t| now.saturating_sub(t) < Duration::from_secs(1));
        if let Some(c) = c.filter(|c| c.components_required && !looked) {
            s.short_debuffs_at = Some(now);
            let supplied = crate::components::supplied(c);
            for (d, sp) in s.debuffs_due(&m, &rule, &field, Some(&supplied), now, damage) {
                let cast = due.iter().find(|(o, _)| *o == d).map(|(_, sp)| sp);
                s.note_short(c, &sp, cast, now);
            }
        }
        // Debuffs wait for mana only on a monster the rule says only to debuff; any other is
        // fought without them meanwhile.
        let short = due
            .first()
            .is_some_and(|(_, sp)| c.is_some_and(|c| c.spends_reserve(sp.mana)));
        if short {
            if !rule.attack || only {
                s.say(format!("Waiting for mana to debuff {}.", m.name), true);
                return Step::Working;
            }
            s.note("Mana ran short for a debuff, so the monster is fought without it.".into());
        }
        // The monster's own debuffs, else with the pass on another's first. A short void spell that
        // landed on it is not renewed until the pass has been round, or the others never get theirs.
        let pass = rule
            .attack
            .then(|| s.debuff_pass(m.id, &field, c, now))
            .flatten();
        let spreading = pass.is_some() && !s.debuffs_only(&field);
        let own = due
            .iter()
            .filter(|_| !short)
            .find(|(d, _)| !(spreading && d.short_void() && s.passed.contains(&(m.id, *d))))
            .map(|(d, sp)| (m.clone(), *d, sp.clone()));
        let pick = own.or(pass);
        // With a weapon in hand the debuffs are a detour to the caster, which Swap to a wand for
        // debuffs and its limits allow; the weapon goes back once the detour wants no caster.
        // A rule that only debuffs takes the caster up whatever they say.
        let pick = match pick {
            _ if rule.attack && s.detour.active() && !s.detour.wants_caster() => None,
            Some(p) if rule.attack && s.detour_needed(&field, weapon.as_ref()) => {
                match s.detour_refusal(p.0.id, &field, now) {
                    Some(why) => {
                        s.note_on(
                            p.0.id,
                            &format!("debuff swap: {why}"),
                            format!(
                                "Fighting {} without the assigned debuffs because {why}.",
                                p.0.name
                            ),
                        );
                        None
                    }
                    None => {
                        s.detour.start(p.0.id, m.id, now);
                        Some(p)
                    }
                }
            }
            p => p,
        };
        if let Some((dm, d, sp)) = pick {
            match s.caster(&field).cloned() {
                Some(caster) if !caster.held => {
                    if c.is_some_and(|c| !c.items_ready) {
                        return Step::Working;
                    }
                    if let Some(step) = s.swap_peace(&caster, &field, c, now) {
                        return step;
                    }
                    if let Some(step) = s.clear_off_hand(&caster, &field, c) {
                        return step;
                    }
                    s.swap_peace = None;
                    // A fight whose own weapon is a caster keeps it: nothing to put back.
                    if s.put_back.is_none() && weapon.as_ref().is_none_or(|w| w.arm != Arm::Caster)
                    {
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
                        if use_plays_out(&mut s, c, now) {
                            return Step::Working;
                        }
                        return Step::Act(ready(&mut s, c, "into magic mode"));
                    }
                    if s.spell_too_soon(dm.id, now) {
                        return Step::Working;
                    }
                    s.last_spell = Some((now, dm.id));
                    s.say(format!("Casting {} on {}.", sp.name, dm.name), false);
                    let line = format!("Casting: {}", sp.name);
                    s.routine.push((crate::activity::Routine::Casting, line));
                    s.sent = Some(Sent::Debuff {
                        target: dm.id,
                        spell: sp.id,
                        debuff: d,
                        lasts: sp.duration,
                    });
                    s.last_debuff = Some((dm.id, d));
                    s.debuff_casts
                        .insert((dm.id, d), DebuffCast::new(sp.name.clone()));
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
        if !rule.attack {
            if (!due.is_empty() && !short) || s.retrying(m.id, &rule) {
                s.say(format!("Waiting to debuff {} again.", m.name), false);
                return Step::Working;
            }
            let why = if s.debuff_given_up(m.id) {
                DEBUFFS_GIVEN_UP
            } else {
                "its rule says only to debuff it, and it is debuffed."
            };
            s.leave_for(m.id, &m.name, now, LEAVE_FOR, why);
            return Step::Done("debuffed".into());
        }
        if only {
            s.say(
                "All monsters in range have their assigned debuffs. Waiting for a debuff to expire.".into(),
                false,
            );
            return Step::Working;
        }
        // As RynthAi, the caster stays in hand while a debuff waits to be cast again.
        if s.detour.wants_caster()
            && !short
            && s.debuffs_due(&m, &rule, &field, c, now + DEBUFF_RETRY, damage)
                .iter()
                .any(|(d, _)| s.retry.contains(&(m.id, *d)))
        {
            s.say(format!("Waiting to debuff {} again.", m.name), false);
            return Step::Working;
        }
        // Nothing left to debuff: the detour's weapon goes back.
        s.detour.back(now);
        let held = field.held().cloned();
        // The weapon this rule fights with, taken up (the one put away to debuff comes first);
        // one just swapped away from on this monster is not swapped straight back to.
        let back = s
            .put_back
            .and_then(|id| field.weapons.iter().find(|w| w.id == id).cloned())
            .filter(|_| rule.weapon == WeaponChoice::Default && !rule.style.casts());
        let swapped_back = |w: &Weapon| {
            let dwell = if s.picked_for(&rule, &w.name) {
                SWAP_DWELL_PICKED
            } else {
                SWAP_DWELL
            };
            s.swapped.is_some_and(|(from, on, at)| {
                from == w.id && on == m.id && now.saturating_sub(at) < dwell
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
                    .is_none_or(|h| s.picked(&w.name) || !s.finishes_with(h, w, &m, &field))
            });
        // Weapon Swaps Per Minute: past it the weapon in hand fights on, unless it can't or the
        // other was picked by name.
        let own_pick = matches!(rule.weapon, WeaponChoice::Named(_)) || rule.damage.is_some();
        let capped = want
            .as_ref()
            .filter(|w| !w.held && s.put_back != Some(w.id) && !s.picked_for(&rule, &w.name))
            .zip(held.as_ref().filter(|h| s.usable(h, &field)))
            .filter(|_| {
                s.swaps
                    .holds(s.settings.swaps_per_minute, m.id, own_pick, now)
            })
            .map(|(w, h)| (w.name.clone(), h.name.clone()));
        if let Some((w, h)) = capped.as_ref() {
            let n = s.swaps.count(now);
            s.note_on(
                m.id,
                "weapon swap limit reached",
                format!(
                    "Weapon Swaps Per Minute reached after {n} swaps. Keeping the {h} equipped against {} and delaying the switch to the {w}.",
                    m.name
                ),
            );
        }
        let want = want.filter(|_| capped.is_none());
        s.casts = want
            .as_ref()
            .or(held.as_ref())
            .map(|w| w.arm == Arm::Caster);
        if let Some(w) = want.as_ref().filter(|w| !w.held) {
            if c.is_some_and(|c| !c.items_ready) {
                return Step::Working;
            }
            // A monster switched to may change again: the swap waits a moment first.
            let settling = s.target.as_ref().is_some_and(|t| {
                t.switched && now.saturating_sub(t.since) < s.settings.switch_wait
            });
            if settling && held.is_some() && s.put_back != Some(w.id) {
                return Step::Working;
            }
            if let Some(step) = s.swap_peace(w, &field, c, now) {
                return step;
            }
            if let Some(step) = s.clear_off_hand(w, &field, c) {
                return step;
            }
            s.swap_peace = None;
            let back = s.put_back == Some(w.id);
            if !back {
                if let Some(h) = held.as_ref().filter(|h| h.arm != Arm::Caster) {
                    s.swapped = Some((h.id, m.id, now));
                }
                if held.is_some() {
                    s.fight_swap = Some((w.id, m.id));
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
            // The Universal Quiver shoots from an empty slot, so what the launcher can't shoot comes
            // off and nothing goes on.
            if ready.is_none() && field.quiver {
                if let Some(step) = s.quiver_ready(l, &field, c, now) {
                    return step;
                }
            }
            let take = match ready {
                None if field.quiver => None,
                Some(r) => s
                    .ammo_better(&field, l, &m, &rule, r, now)
                    .map(|a| (a.clone(), true)),
                None => {
                    let kind = s.ammo_kind_of(l.id);
                    let pick = s.ammo_against(&field, l, &m, &rule, damage, kind);
                    let Some(a) = pick.cloned() else {
                        let line = format!(
                            "There is no ammunition for the {}.{}",
                            l.name,
                            s.crafting_will_try()
                        );
                        s.note(line.clone());
                        s.say(line, true);
                        s.target = None;
                        return Step::Done("no ammunition".into());
                    };
                    // The crafter wielded some a moment ago, and the server has time to answer it.
                    if s.fletcher
                        .last_equip_at
                        .is_some_and(|t| now.saturating_sub(t) < fletching::WIELDED_ELSEWHERE_GRACE)
                    {
                        return Step::Working;
                    }
                    if c.is_none_or(|c| c.items_ready) && s.ammo_ran_out(l, &a, &m, &rule, &field) {
                        s.owe_ammo(l.id, &a);
                    }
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
            if use_plays_out(&mut s, c, now) {
                return Step::Working;
            }
            return Step::Act(ready(&mut s, c, "into the combat stance"));
        }
        // A monster to pull away: tagged, then run from until it has followed far enough.
        if let Some(step) = kite::step(&mut s, &m, &rule, view.world.position, now) {
            return step;
        }
        if held.as_ref().is_some_and(|w| w.arm == Arm::Caster) {
            let here = view.world.position;
            // A rule with no shape box on casts nothing at it, as RynthAi's.
            if !rule.spells {
                if s.retrying(m.id, &rule) {
                    s.say(format!("Waiting to debuff {} again.", m.name), false);
                    return Step::Working;
                }
                let why = if s.debuff_given_up(m.id) {
                    DEBUFFS_GIVEN_UP
                } else {
                    "its rule casts no attack spell at it, and it is debuffed."
                };
                s.leave_for(m.id, &m.name, now, LEAVE_FOR, why);
                s.nothing_to_cast.insert(m.id, now + RETAKE_AFTER);
                return Step::Done("debuffed".into());
            }
            if let Some(step) = s.script_attack(&m, &field, c, now) {
                return step;
            }
            let plan = s.choose_attack(&m, &rule, &field, c, here, damage);
            // What it would cast with the components it lacks.
            let wanted = |s: &State| {
                let c = c.filter(|c| c.components_required)?;
                let supplied = crate::components::supplied(c);
                let best = s.choose_attack(&m, &rule, &field, Some(&supplied), here, damage)?;
                Some((c, best.spell))
            };
            let Some(plan) = plan else {
                if let Some((c, best)) = wanted(&s) {
                    s.note_short(c, &best, None, now);
                }
                // With its arc walled and no other spell for it, it is looked at again soon.
                let open = Monster {
                    lob: None,
                    ..m.clone()
                };
                if m.arc_walled()
                    && s.choose_attack(&open, &rule, &field, c, here, damage)
                        .is_some()
                {
                    s.leave_for(
                        m.id,
                        &m.name,
                        now,
                        RETAKE_AFTER,
                        "a wall or ceiling blocks the arc spell and no bolt spell is available.",
                    );
                    s.nothing_to_cast.insert(m.id, now + RETAKE_AFTER);
                    return Step::Done("the arc is blocked".into());
                }
                s.leave_for(
                    m.id,
                    &m.name,
                    now,
                    LEAVE_FOR,
                    "no attack spell you know is castable now.",
                );
                s.nothing_to_cast.insert(m.id, now + RETAKE_AFTER);
                return Step::Done("no spell".into());
            };
            // Casts that land nothing are fired from where the server has the character: one step
            // aside has it told anew, as RynthAi's re-sync.
            if let Some(step) = s.resync(view.world, now) {
                return step;
            }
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
            if let Some((c, best)) = wanted(&s) {
                s.note_short(c, &best, Some(&sp), now);
            }
            s.last_spell = Some((now, m.id));
            s.say(format!("Casting {} at {}.", sp.name, m.name), false);
            let caster = field.held().map_or(0, |w| w.id);
            s.bolted.insert(
                m.id,
                (
                    kill_shot::Key::new(caster, m.wcid, &m.name, sp.id),
                    m.name.clone(),
                ),
            );
            // A ring hits everything around and goes out untargeted, as RynthAi's.
            let ring = matches!(sp.kind, SpellKind::Attack(Shape::Ring, _));
            s.sent = Some(Sent::Bolt {
                target: m.id,
                spell: sp.id,
                ring,
            });
            if !ring {
                s.unheard.sent(&m, &sp.name);
            }
            s.attack_sent = Some(now);
            s.fought = held.as_ref().map(|w| (w.id, w.name.clone()));
            s.last_debuff = None;
            if let Some(tt) = s.target.as_mut() {
                tt.attacking.get_or_insert(now);
                tt.last_attack = Some(now);
            }
            return Step::Act(act(
                ActionKind::Cast,
                AutoDomain::Combat,
                Command::Cast {
                    spell: sp.id,
                    target: (!ring).then_some(m.id),
                },
                &if ring {
                    format!("casting {} without a target for {}", sp.name, m.name)
                } else {
                    format!("casting {} at {}", sp.name, m.name)
                },
            ));
        }
        // The off hand the rule or the Weapon setting wants goes on beside a one-handed weapon.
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
            // The client sends no shot while the character runs, which says nothing of the monster.
            if view.world.on_foot {
                if let Some(tt) = s.target.as_mut() {
                    tt.attacking = None;
                }
                return Step::Working;
            }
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
                "Fighting {} ({} meters) with {with}.",
                m.name,
                m.distance.round()
            ),
            false,
        );
        s.sent = Some(Sent::Attack(m.id));
        s.attack_sent = Some(now);
        s.bar_full = now + Duration::from_millis(u64::from(power) * 10);
        s.fought = held.as_ref().map(|w| (w.id, w.name.clone()));
        s.swung = Some(m.id);
        s.last_debuff = None;
        if let Some(tt) = s.target.as_mut() {
            tt.attacking.get_or_insert(now);
            tt.last_attack = Some(now);
        }
        Step::Act(
            act(
                ActionKind::Attack,
                AutoDomain::Combat,
                Command::Attack {
                    target: m.id,
                    height,
                    power: f32::from(power) / 100.0,
                },
                &format!("attacking {} {} at {power} percent", m.name, height.key()),
            )
            .with_timeout(ATTACK_WAIT),
        )
    }

    fn answered(&mut self, answer: &Answer, view: &View<'_>) -> After {
        let now = view.now;
        let mut s = self.s.borrow_mut();
        let sent = s.sent.take();
        if std::mem::take(&mut s.script_out) {
            s.scripts.settled(Kind::Attack, answer);
        }
        // It goes again once the player or the activity it gave way to is done.
        if answer.gave_way() {
            return After::More;
        }
        let field = view.world.field.clone().unwrap_or_default();
        let stuck = *answer == Answer::Failed(LET_GO.into());
        if matches!(sent, Some(Sent::Bolt { ring: false, .. })) {
            let went = *answer == Answer::Done;
            s.unheard.answered(went, &field, view.world.position, now);
        }
        // The time an attack spent in flight before its answer is the server running the
        // character in: not time the monster went unhurt. Silence (no answer at all) still is.
        if let Some(at) = s.attack_sent.take() {
            if matches!(sent, Some(Sent::Attack(_) | Sent::Bolt { .. }))
                && *answer != Answer::TimedOut
                && !stuck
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
            // Waiting on its own attack's answer is time in the fight, not a pause that starts
            // the stall clock again: else an attack the server never answers never reaches the
            // ladder.
            if matches!(sent, Some(Sent::Attack(_) | Sent::Bolt { .. })) {
                if let Some(t) = s.target.as_mut() {
                    t.stepped = now;
                }
            }
        }
        // So is the fight's own walk to its monster, as in RynthAi: else one it never gets to, that
        // goes on hitting the character, is walked at without end.
        if let Some(Sent::Approach(id) | Sent::Closer(id)) = sent {
            if let Some(t) = s.target.as_mut().filter(|t| t.id == id) {
                t.stepped = now;
            }
        }
        match (sent, answer) {
            (Some(Sent::Craft(out)), _) => {
                s.ammo_answered(&out, answer, now);
                After::More
            }
            (Some(Sent::Kit), _) => {
                s.kits_answered(answer, now);
                After::More
            }
            (Some(Sent::Sidestep), _) => {
                s.resynced = Some(now);
                After::More
            }
            (Some(Sent::Wield { id, back }), Answer::Done) => {
                if back {
                    s.put_back = None;
                    if s.detour.active() {
                        let line = s.detour.end(now, false);
                        s.details.push(line);
                    }
                }
                if let Some((_, on)) = s.fight_swap.filter(|(f, _)| *f == id) {
                    s.fight_swap = None;
                    s.swaps.landed(on, now);
                }
                s.taking_up = Some((id, now));
                After::More
            }
            // Too busy says nothing of the weapon; a refusal or no answer is a failed try.
            (Some(Sent::Wield { id, .. }), Answer::Failed(_) | Answer::TimedOut)
                if !answer.is_soft() || *answer == Answer::TimedOut =>
            {
                s.wield_failed(id, &field, answer.code() == Some(SKILL_TOO_LOW));
                After::More
            }
            // With no room for what is in the off hand, the item it would make room for can't be
            // taken up either.
            (Some(Sent::Stow(Some(id))), Answer::Failed(_)) if !answer.is_soft() => {
                s.wield_failed(id, &field, false);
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
                s.detour.cast();
                // The server tells of a resist before it answers the cast.
                if s.last_debuff != Some((target, debuff)) {
                    return After::More;
                }
                let lasts = lasts
                    .or_else(|| {
                        field
                            .spells
                            .iter()
                            .find(|sp| sp.id == spell)
                            .and_then(|sp| sp.duration)
                    })
                    .or_else(|| debuff.lasts())
                    .unwrap_or(DEBUFF_LASTS);
                // Renewed a little before it runs out, so no gap opens.
                let lead = (lasts / 5).min(DEBUFF_LEAD);
                s.debuffed
                    .entry(target)
                    .or_default()
                    .insert(debuff, now + lasts - lead);
                let cast = s.last_spell.map_or(now, |(at, _)| at);
                let metres = field.monster(target).map_or(0.0, |m| m.distance);
                if let Some(c) = s.debuff_casts.get_mut(&(target, debuff)) {
                    let flight = if c.flies(debuff) {
                        Duration::try_from_secs_f32(metres / DEBUFF_SPEED)
                            .map_or(DEBUFF_FLIGHT, |t| t.min(DEBUFF_FLIGHT))
                    } else {
                        Duration::ZERO
                    };
                    c.untold = (!c.told).then(|| (now + flight).max(cast + DEBUFF_UNTOLD));
                }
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
                let resisted = s.last_debuff.take().is_none();
                if answer.code() == Some(NO_COMPONENTS) {
                    s.refused_short(spell, &field, view.world.character.as_deref(), now);
                }
                let (name, metres) = field
                    .monster(target)
                    .map_or(("the monster".to_owned(), f32::MAX), |m| {
                        (m.name.clone(), m.distance)
                    });
                // As RynthAi, one refused as too busy is a try of its own in a debuff swap.
                let busy = s.detour.wants_caster()
                    && (answer.code() == Some(crate::activity::TOO_BUSY)
                        || matches!(answer, Answer::Failed(why) if why == "busy"));
                let why = match answer.code() {
                    _ if busy => DebuffMiss::Busy,
                    Some(crate::activity::FIZZLED) => DebuffMiss::Fizzled,
                    Some(OUT_OF_RANGE) => DebuffMiss::OutOfRange(metres),
                    _ => DebuffMiss::Refused,
                };
                let fizzled = matches!(why, DebuffMiss::Fizzled);
                if (answer.is_soft() && !fizzled && !busy) || answer.code() == Some(NO_COMPONENTS) {
                    s.debuffed
                        .entry(target)
                        .or_default()
                        .insert(debuff, now + DEBUFF_RETRY);
                    s.retry.insert((target, debuff));
                } else if !resisted {
                    s.debuff_missed(target, debuff, &name, now, why);
                }
                After::More
            }
            (Some(sent @ (Sent::Attack(id) | Sent::Bolt { target: id, .. })), Answer::Done) => {
                if matches!(sent, Sent::Bolt { .. }) {
                    s.dealt.entry(id).or_default().1 += 1;
                }
                if let Some(t) = s.target.as_mut().filter(|t| t.id == id) {
                    t.failed = 0;
                    t.unsent = None;
                    t.answered.push(now);
                }
                s.hurt.entry(id).or_default().attacks += 1;
                if let Sent::Bolt { spell, ring, .. } = sent {
                    if !ring {
                        s.blank_casts.push(now);
                        if let Some(line) = s.kill_shot(id, spell, &field, now) {
                            s.predicted.insert(id, now);
                            s.turned_from.insert(id, now);
                            s.reclaim = Some((id, now, false));
                            s.target = None;
                            s.details.push(line);
                        }
                    }
                }
                After::More
            }
            // The server says the monster is out of reach: passed over until it comes nearer.
            // An untargeted ring's answer says nothing of the monster.
            (
                Some(
                    Sent::Attack(id)
                    | Sent::Bolt {
                        target: id,
                        ring: false,
                        ..
                    },
                ),
                Answer::Failed(_),
            ) if answer.code() == Some(OUT_OF_RANGE) => {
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
                    format!("Waiting for {name} to come within attack range."),
                );
                After::Done("out of reach".into())
            }
            // The server does not know the monster: a ghost of the client's.
            (
                Some(
                    Sent::Attack(id)
                    | Sent::Bolt {
                        target: id,
                        ring: false,
                        ..
                    },
                ),
                Answer::Failed(_),
            ) if answer.code() == Some(NOT_ACQUIRED) => {
                let m = field.monster(id).cloned();
                ghost(&mut s, id, m.as_ref());
                After::Done("the server does not know the monster".into())
            }
            // One the server answers nothing about, attack after attack: out of sight for a moment
            // between them, it is chosen anew each time, and the ladder never comes to it.
            (Some(Sent::Attack(id)), _)
                if (*answer == Answer::TimedOut || stuck)
                    && {
                        let n = s.silent.entry(id).or_insert(0);
                        *n += 1;
                        *n >= SILENT_ATTACKS
                    }
                    && !s.hurting(id, now) =>
            {
                s.silent.remove(&id);
                let name = field
                    .monster(id)
                    .map_or_else(|| "A monster".to_owned(), |m| m.name.clone());
                let leave = s.settings.leave_unreached;
                s.leave_for(
                    id,
                    &name,
                    now,
                    leave,
                    "the server did not respond to any attacks against this target.",
                );
                s.unreached.insert(id, now + LEAVE_FOR);
                After::Done("the monster can't be reached".into())
            }
            (Some(Sent::Attack(id)), _) if stuck => {
                s.stuck = Some(id);
                After::More
            }
            // A fizzle, a busy character or no answer in time says nothing of the monster.
            (Some(Sent::Attack(_) | Sent::Bolt { .. }), _) if answer.is_soft() => After::More,
            (Some(Sent::Script(spell)), Answer::Failed(_))
                if answer.code() == Some(NO_COMPONENTS) =>
            {
                s.refused_short(spell, &field, view.world.character.as_deref(), now);
                After::More
            }
            (Some(Sent::Bolt { spell, .. }), Answer::Failed(_))
                if answer.code() == Some(NO_COMPONENTS) =>
            {
                // A lower level goes next.
                s.refused_short(spell, &field, view.world.character.as_deref(), now);
                if let Some(sp) = field.spells.iter().find(|sp| sp.id == spell) {
                    let line = format!(
                        "{} is short of components, so a lower level is cast for 10 minutes.",
                        sp.name
                    );
                    s.note(line);
                }
                After::More
            }
            // Refused in the air, it never happened.
            (Some(Sent::Attack(_) | Sent::Bolt { .. }), Answer::Failed(_))
                if answer.code() == Some(IN_THE_AIR) =>
            {
                After::More
            }
            // A swing at a monster that died meanwhile is refused: that says nothing of it.
            (Some(Sent::Attack(id) | Sent::Bolt { target: id, .. }), Answer::Failed(_))
                if s.dead.contains(&id) =>
            {
                After::More
            }
            // The client was not ready for it (a bow still being raised): RynthAi judges an attack
            // once its settle time is over, so refusals count once in each.
            (Some(Sent::Attack(id)), Answer::Failed(why))
                if why == CLIENT_REFUSED && !s.unsent_settled(id, now) =>
            {
                After::More
            }
            (Some(Sent::Attack(id) | Sent::Bolt { target: id, .. }), Answer::Failed(why)) => {
                let name = field.monster(id).map(|m| m.name.clone());
                s.missed_named(id, name, now, &format!("attacks keep failing ({why})."));
                After::More
            }
            (Some(Sent::Approach(id)), Answer::Failed(why)) if why == LET_GO => {
                // Stopped for another: the one walked to has no moment's grace over it.
                if s.choose(&field).is_some_and(|(m, _)| m.id != id) {
                    s.target = None;
                }
                After::More
            }
            // A move closer that is blocked or runs out of time ends there, as RynthAi's does,
            // and the fight goes on.
            (Some(Sent::Closer(_)), Answer::Failed(_) | Answer::TimedOut) => After::More,
            (Some(Sent::Approach(id)), Answer::Failed(why)) if no_way(why) => {
                let why = format!("no path around to it was found ({why}).");
                s.no_way_round(id, now, &why);
                After::More
            }
            (Some(Sent::Approach(id)), Answer::Failed(why)) => {
                s.missed(id, now, &format!("no path around to it was found ({why})."));
                After::More
            }
            (Some(Sent::Approach(id)), Answer::TimedOut) => {
                s.no_way_round(id, now, "it could not be reached.");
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

    fn take_passed(&mut self) -> Vec<crate::components::PassedOver> {
        self.s.borrow_mut().short_spells.take()
    }

    fn take_routine(&mut self) -> Vec<(crate::activity::Routine, String)> {
        std::mem::take(&mut self.s.borrow_mut().routine)
    }

    fn take_notes(&mut self) -> Vec<String> {
        let mut s = self.s.borrow_mut();
        let mut fresh = std::mem::take(&mut s.fresh);
        fresh.append(&mut s.kill_lines);
        fresh.append(&mut s.fletcher.lines);
        fresh.append(&mut s.fletcher.auto.lines);
        fresh
    }

    fn take_details(&mut self) -> Vec<String> {
        let mut s = self.s.borrow_mut();
        let mut details = std::mem::take(&mut s.details);
        details.append(&mut s.fletcher.details);
        details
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

/// A cast is taken as the kill when the health left is within this share of one cast's damage.
const KILL_CONFIDENCE: f32 = 0.8;
/// The casts a learned average needs before it is trusted.
const KILL_MIN_SAMPLES: u32 = 3;
/// No kill is predicted while the monster is known to have more than this many casts' health.
const KILL_VETO_REACH: f32 = 1.5;
/// How long a monster turned from as killed is passed over.
const PREDICTED_PASS: Duration = Duration::from_secs(2);
/// How long a monster turned from, or one that lived a predicted kill, is remembered.
const PREDICTION_MEMORY: Duration = Duration::from_secs(600);
/// How long after the swap the fight goes back to a monster that lived it.
const RECLAIM_WINDOW: Duration = Duration::from_secs(10);

/// A closed door this near the line to a monster, sideways, is in the way: half a 3.3 metre
/// dungeon doorway.
const DOOR_ACROSS: f32 = 1.6;
/// A door this near either end, the character standing in the doorway, is not between.
const DOOR_END_CLEAR: f32 = 0.25;
/// A door more than this above or below the line where it passes is on another floor.
const DOOR_HEIGHT: f32 = 3.0;

/// How far `s` lies across the ground from the straight way from `a` to `b`, metres.
fn off_way(a: &Place, b: &Place, s: &Place) -> f32 {
    let (ax, ay, _) = a.global();
    let (bx, by, _) = b.global();
    let (sx, sy, _) = s.global();
    let (dx, dy) = (bx - ax, by - ay);
    let len2 = (dx * dx + dy * dy).max(1e-6);
    let t = (((sx - ax) * dx + (sy - ay) * dy) / len2).clamp(0.0, 1.0);
    ((ax + dx * t - sx).powi(2) + (ay + dy * t - sy).powi(2)).sqrt()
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
