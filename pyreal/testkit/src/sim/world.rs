//! The simulated server's world: the character's body, the monsters and what they drop, and the
//! answers to the attacks, casts, kits and potions the client sends, with the server's timings,
//! refusals and dice (ACE's, simplified). The scripted world ([`crate::plugins`]) answers the
//! rest: appraisals, moves, vendors, containers, doors and levers.

use std::collections::BTreeMap;

use pyreal_client_model::Request;
use pyreal_client_net::client_session::SessionEvent;
use pyreal_plugin_api::combat::DamageType;
use pyreal_primitives::{ObjectId, Position};
use pyreal_rules::weenie::{bitfield, item_type};

use pyreal_primitives::num::math;

mod things;

pub use things::{slot, Chest, Hazard, Plate, Walker};

use super::rng::{skill_chance, Rng, COMBAT_FACTOR, MAGIC_FACTOR};
use crate::plugins::{ui_event, PluginRun, ScriptedObject};

/// The damage type bits the game's messages carry.
pub mod damage {
    pub const SLASH: u32 = 0x1;
    pub const PIERCE: u32 = 0x2;
    pub const BLUDGEON: u32 = 0x4;
    pub const COLD: u32 = 0x8;
    pub const FIRE: u32 = 0x10;
    pub const ACID: u32 = 0x20;
    pub const LIGHTNING: u32 = 0x40;
    pub const NETHER: u32 = 0x400;
}

/// The server's error codes the simulation answers with (ACE's `WeenieError`).
pub mod refusal {
    pub const TOO_BUSY: u32 = 0x001D;
    pub const ACTION_CANCELLED: u32 = 0x0036;
    pub const NO_COMPONENTS: u32 = 0x0400;
    pub const NO_MANA: u32 = 0x0401;
    pub const FIZZLED: u32 = 0x0402;
    pub const OUT_OF_RANGE: u32 = 0x0406;
    pub const TARGET_NOT_ACQUIRED: u32 = 0x042C;
    pub const MISSILE_OUT_OF_RANGE: u32 = 0x0550;
}

/// The server's timings, in seconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Timings {
    /// A swing or a shot, from the request to the blow.
    pub swing: f64,
    /// A cast, from the request to the spell taking effect: the wind-up and the gesture.
    pub cast: f64,
    /// A healing kit's motion.
    pub kit: f64,
    /// Drinking a potion or eating.
    pub drink: f64,
    /// From a death to its corpse, at least and at most.
    pub corpse: (f64, f64),
    /// From a monster's corpse appearing to its rotting away, with what is left in it.
    pub rot: f64,
    /// From the character's death to the lifestone.
    pub respawn: f64,
    /// How long portal space lasts.
    pub portal: f64,
    /// The vitals' heartbeat: regeneration comes in steps this far apart.
    pub heartbeat: f64,
    /// A plain answer.
    pub reply: f64,
    /// A change of combat mode: drawing the weapon or the wand.
    pub stance: f64,
    /// The lifestone recall's motion, `/lifestone`.
    pub lifestone: f64,
}

impl Default for Timings {
    fn default() -> Self {
        Self {
            swing: 1.2,
            cast: 1.6,
            kit: 2.0,
            drink: 1.0,
            corpse: (1.5, 3.0),
            rot: 180.0,
            respawn: 8.0,
            portal: 2.0,
            heartbeat: 5.0,
            reply: 0.1,
            stance: 1.0,
            lifestone: 14.0,
        }
    }
}

/// One vital of the character: now and at most.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vital {
    pub cur: f64,
    pub max: u32,
}

impl Vital {
    #[must_use]
    pub fn full(max: u32) -> Self {
        Self {
            cur: f64::from(max),
            max,
        }
    }

    #[must_use]
    pub fn share(&self) -> f64 {
        if self.max == 0 {
            return 0.0;
        }
        self.cur / f64::from(self.max)
    }

    #[must_use]
    pub fn missing(&self) -> f64 {
        (f64::from(self.max) - self.cur).max(0.0)
    }

    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    fn shown(&self) -> u32 {
        self.cur.max(0.0).round() as u32
    }
}

/// The character as the server holds it.
#[derive(Debug, Clone)]
pub struct Me {
    pub name: String,
    /// Health, stamina and mana.
    pub vitals: [Vital; 3],
    /// What each regains a second, out of a fight; half that in one.
    pub regen: [f64; 3],
    /// Skills by the game's name ("Melee Defense", "War Magic", "Healing", …).
    pub skills: BTreeMap<String, f64>,
    /// The weapon's blow, `(least, most, damage type)`, when nothing better is known.
    pub blow: (u32, u32, u32),
    /// The vitae multiplier: 1.0 with none.
    pub vitae: f64,
    pub deaths: u32,
    /// When it died, while dead.
    pub dead_since: Option<f64>,
    /// Out of portal space at this time.
    pub portal_until: Option<f64>,
    /// Where it comes back to life: map coordinates.
    pub lifestone: (f64, f64),
    /// How many pack items fall into the corpse at a death.
    pub drops_at_death: usize,
    /// Spell components left, when they are counted: each cast takes one.
    pub components: Option<u32>,
    /// How fast the server runs the character to a monster it swings at, metres a second.
    pub run_speed: f64,
    /// Casts take their components from the pack's spell components, one at a time.
    pub components_in_pack: bool,
    /// The chance a cast burns a component.
    pub component_burn: f64,
    /// The character's level, for wield requirements.
    pub level: i32,
}

impl Me {
    #[must_use]
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            vitals: [Vital::full(400), Vital::full(400), Vital::full(400)],
            regen: [1.0, 2.0, 1.0],
            skills: BTreeMap::new(),
            blow: (18, 30, damage::SLASH),
            vitae: 1.0,
            deaths: 0,
            dead_since: None,
            portal_until: None,
            lifestone: (42.1, 33.6),
            drops_at_death: 2,
            components: None,
            run_speed: 8.0,
            components_in_pack: false,
            component_burn: 0.5,
            level: 100,
        }
    }

    /// A skill's level, 0 when untrained.
    #[must_use]
    pub fn skill(&self, name: &str) -> f64 {
        self.skills.get(name).copied().unwrap_or(0.0)
    }

    #[must_use]
    pub fn health(&self) -> Vital {
        self.vitals[0]
    }

    #[must_use]
    pub fn alive(&self) -> bool {
        self.dead_since.is_none()
    }
}

/// How a monster fights.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Melee,
    Missile,
    Spell,
}

/// What kind of monster it is to the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MobKind {
    /// It fights and can be fought.
    Normal,
    /// The client sees it but the server doesn't: blows at it come to nothing.
    Ghost,
    /// The server refuses every blow at it as out of reach (a monster across a chasm).
    OutOfReach,
}

/// One thing a monster may drop.
#[derive(Debug, Clone, PartialEq)]
pub struct Drop {
    /// The share of corpses it is in.
    pub chance: f64,
    pub item: ScriptedObject,
}

/// A monster as the server holds it.
#[derive(Debug, Clone)]
pub struct Mob {
    pub id: u32,
    pub name: String,
    /// Its weenie class, for the weakness tables.
    pub wcid: Option<u32>,
    pub hp: f64,
    pub max_hp: u32,
    /// Health regained a second.
    pub regen: f64,
    pub attack: f64,
    pub defense: f64,
    pub magic_defense: f64,
    /// Its blow, `(least, most)`, and its damage type.
    pub damage: (u32, u32),
    pub damage_type: u32,
    pub style: Style,
    /// How near it must be to strike, metres.
    pub reach: f64,
    /// Seconds between its attacks.
    pub interval: f64,
    /// How near the character must come before it attacks, metres.
    pub aggro_range: f64,
    /// Metres a second.
    pub speed: f64,
    /// How far it wanders from where it spawned, metres.
    pub wander: f64,
    pub kind: MobKind,
    pub at: Position,
    pub home: Position,
    /// The share of a blow and of a spell of each type that gets through, from the weakness
    /// tables: slash, pierce, bludgeon, fire, cold, acid, lightning, nether.
    pub shares: ([f32; 8], [f32; 8]),
    pub drops: Vec<Drop>,
    /// Who struck it, and how hard: the killer is the one who struck hardest.
    pub struck_by: BTreeMap<String, f64>,
    /// Chasing the character.
    pub aggro: bool,
    next_attack: f64,
    wander_to: Option<Position>,
    next_wander: f64,
    /// It comes back this long after it dies, seconds.
    pub respawn: Option<f64>,
}

/// A monster's description, for [`World::spawn_mob`].
#[derive(Debug, Clone)]
pub struct MobSpec {
    pub name: String,
    pub wcid: Option<u32>,
    pub hp: u32,
    pub attack: f64,
    pub defense: f64,
    pub magic_defense: f64,
    pub damage: (u32, u32),
    pub damage_type: u32,
    pub style: Style,
    pub interval: f64,
    pub aggro_range: f64,
    pub speed: f64,
    pub wander: f64,
    pub regen: f64,
    pub kind: MobKind,
    pub drops: Vec<Drop>,
    pub respawn: Option<f64>,
    /// Its height above the character's floor, metres: a monster on another floor stands 6 up.
    pub z: f64,
}

impl MobSpec {
    /// A drudge: weak, melee, slashing.
    #[must_use]
    pub fn drudge() -> Self {
        Self {
            name: "Drudge Skulker".into(),
            wcid: Some(7),
            hp: 60,
            attack: 60.0,
            defense: 50.0,
            magic_defense: 40.0,
            damage: (4, 12),
            damage_type: damage::SLASH,
            style: Style::Melee,
            interval: 2.5,
            aggro_range: 20.0,
            speed: 3.0,
            wander: 6.0,
            regen: 0.5,
            kind: MobKind::Normal,
            drops: Vec::new(),
            respawn: None,
            z: 0.0,
        }
    }

    #[must_use]
    pub fn named(mut self, name: &str, wcid: Option<u32>) -> Self {
        self.name = name.to_owned();
        self.wcid = wcid;
        self
    }
}

/// The character's own action in progress, and when it lands.
#[derive(Debug, Clone, PartialEq)]
enum Act {
    Swing {
        target: u32,
        missile: bool,
        since: f64,
    },
    Cast {
        spell: u32,
        target: u32,
    },
    Kit {
        item: u32,
        target: u32,
    },
    Drink {
        item: u32,
    },
    /// The lifestone recall's motion, ending at the lifestone.
    ToLifestone,
}

/// What happened in the world, for the report.
#[derive(Debug, Clone, PartialEq)]
pub enum Happening {
    /// A monster died: its id, name and killer.
    Killed { id: u32, name: String, by: String },
    /// The character died to `by`.
    Died { by: String },
    /// The character came back to life.
    Revived,
    /// A heal landed on the character: the vital (0 health, 1 stamina, 2 mana) and how much.
    Healed { vital: usize, by: f64 },
    /// The client asked for a heal of its health: a kit, a potion or a heal spell.
    HealAsked,
    /// One of the character's blows or spells landed on, missed or was resisted by a monster.
    Struck { id: u32 },
    /// An arc spell of the character's met a wall or a ceiling on its way to a monster.
    Walled { id: u32 },
    /// A cast fizzled.
    Fizzled,
    /// A request was refused, with its code.
    Refused { code: u32 },
    /// A buff landed on the character, an item or another.
    Buffed { spell: u32, target: u32 },
    /// A monster struck the character.
    Hit { by: String, damage: f64 },
}

/// What comes of a debuff cast at a monster ([`DebuffScript`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DebuffFate {
    Lands,
    Resisted,
    Fizzles,
}

/// Debuffs answered as ACE answers them: the line when the spell resolves, for Corrosion and
/// Corruption once they reach the monster, and the cast's own answer after the recoil.
#[derive(Debug, Clone, Default)]
pub struct DebuffScript {
    /// What comes of each cast in turn; those after land.
    pub fates: std::collections::VecDeque<DebuffFate>,
    /// Metres past which a debuff is refused as out of range.
    pub reach: Option<f64>,
}

/// How long after a debuff's line its cast is answered, seconds.
const DEBUFF_RECOIL: f64 = 1.0;
/// How fast Corrosion and Corruption fly, metres a second.
const CURSE_SPEED: f64 = 15.0;

/// The simulated server's world.
#[derive(Debug)]
pub struct World {
    pub me: Me,
    pub mobs: BTreeMap<u32, Mob>,
    pub timings: Timings,
    /// The weakness tables' era the monsters' resistances come from.
    pub era: &'static str,
    rng: Rng,
    acts: Vec<(f64, Act)>,
    /// Buffs on the character: spell id and when it ends.
    pub buffs: Vec<(u32, f64)>,
    corpses: Vec<(f64, u32, ScriptedObject, Vec<ScriptedObject>)>,
    respawns: Vec<(f64, MobSpec, Position)>,
    /// Monsters' corpses and when each rots away.
    rotting: Vec<(f64, u32)>,
    next_heartbeat: f64,
    next_id: u32,
    /// What the character holds in each slot, as its wields asked for: item and the slots.
    pub wielded: BTreeMap<u32, u32>,
    /// What happened since the report last read it, with its time.
    pub happened: Vec<(f64, Happening)>,
    seen: usize,
    /// The character is in a fight: a monster chases it or it struck one in the last 10 s.
    pub fighting: bool,
    /// A monster chases the character.
    pub chased: bool,
    last_blow: f64,
    /// How long a buff lasts, in place of its spell's duration.
    pub buff_secs: Option<f64>,
    /// When the character was dead or in portal space: from its death to out of portal space.
    pub dead_spans: Vec<(f64, Option<f64>)>,
    /// The combat mode the server holds the character in (1 peace, 2 melee, 4 missile, 8 magic).
    pub mode: u32,
    /// Attacks and casts in the wrong mode come to nothing, as ACE's do; off, any mode serves.
    pub strict_stance: bool,
    /// Until when a stance change holds the character's next action.
    next_use: f64,
    /// Chests by object id.
    pub chests: BTreeMap<u32, Chest>,
    /// Lava, acid and other floors that hurt.
    pub hazards: Vec<Hazard>,
    next_hazard: f64,
    /// Pressure plates.
    pub plates: Vec<Plate>,
    /// Other players walking about.
    pub walkers: Vec<Walker>,
    /// Shared cooldowns by id: when each is over.
    cooldowns: BTreeMap<i32, f64>,
    /// Where each recall spell (by name) sends the character: map coordinates. Lifestone Recall
    /// goes to the lifestone.
    pub recalls: BTreeMap<String, (f64, f64)>,
    /// Recalls and portals landed: the spell's or portal's name and when.
    pub recalled: Vec<(f64, String)>,
    /// Portals by object id: where each sends, and how near the character must stand.
    pub portals: BTreeMap<u32, ((f64, f64), f64)>,
    /// Seconds the character stood on lava or acid.
    pub on_hazard: f64,
    /// Each blow a floor dealt: when, and where the character stood.
    pub hazard_blows: Vec<(f64, Position)>,
    bool_sequence: u8,
    stack_sequence: u8,
    /// Every refusal the server sent, by its code.
    pub refusals: Vec<u32>,
    /// Monsters' corpses never open (as a server's that lost one).
    pub sealed_corpses: bool,
    /// The debuffs' answers, in place of the resists by chance.
    pub debuffs: Option<DebuffScript>,
}

/// Where the character stands in the world's map.
fn here(run: &PluginRun) -> Option<Position> {
    run.places().player
}

/// Metres between two places on the ground, and their height apart.
fn apart(a: &Position, b: &Position) -> (f64, f64) {
    let (ax, ay, az) = pyreal_plugin_host::places::global(a);
    let (bx, by, bz) = pyreal_plugin_host::places::global(b);
    (
        ((bx - ax).powi(2) + (by - ay).powi(2)).sqrt(),
        (bz - az).abs(),
    )
}

/// Whether `p` stands on open land, where a rise is a slope rather than another floor.
fn on_land(p: &Position) -> bool {
    pyreal_plugin_host::places::outdoors(p.cell)
}

/// `p` turned to face `to`, as a monster faces what it fights.
fn face(p: &mut Position, to: &Position) {
    let (ax, ay, _) = pyreal_plugin_host::places::global(p);
    let (bx, by, _) = pyreal_plugin_host::places::global(to);
    #[allow(clippy::cast_possible_truncation)]
    let v = pyreal_primitives::Vec3::new((bx - ax) as f32, (by - ay) as f32, 0.0);
    pyreal_primitives::frame::set_vector_heading(&mut p.frame, v);
}

/// `p` moved `d` metres toward `to` on the ground.
fn toward(p: &Position, to: &Position, d: f64) -> Position {
    let (ax, ay, az) = pyreal_plugin_host::places::global(p);
    let (bx, by, _) = pyreal_plugin_host::places::global(to);
    let (dx, dy) = (bx - ax, by - ay);
    let len = (dx * dx + dy * dy).sqrt();
    if len <= d || len <= f64::EPSILON {
        let mut q = *to;
        q.frame.origin.z = p.frame.origin.z;
        return q;
    }
    let (nx, ny) = (ax + dx / len * d, ay + dy / len * d);
    if pyreal_plugin_host::places::outdoors(p.cell) {
        let ns = ny / pyreal_plugin_host::places::UNIT - pyreal_plugin_host::places::ORIGIN;
        let ew = nx / pyreal_plugin_host::places::UNIT - pyreal_plugin_host::places::ORIGIN;
        if let Some(q) = pyreal_plugin_host::places::from_coords(ns, ew, az) {
            return q;
        }
    }
    let mut q = *p;
    #[allow(clippy::cast_possible_truncation)]
    {
        q.frame.origin.x += (dx / len * d) as f32;
        q.frame.origin.y += (dy / len * d) as f32;
    }
    q
}

/// The secondary attribute key of a vital (0 health, 1 stamina, 2 mana).
const fn vital_key(v: usize) -> u32 {
    match v {
        0 => 2,
        1 => 4,
        _ => 6,
    }
}

/// The skill a school's spells are cast with.
const fn school_skill(school: u32) -> &'static str {
    match school {
        1 => "War Magic",
        2 => "Life Magic",
        3 => "Item Enchantment",
        5 => "Void Magic",
        _ => "Creature Enchantment",
    }
}

/// A spell's damage type, from its name.
fn spell_damage(name: &str) -> u32 {
    let n = name.to_ascii_lowercase();
    [
        ("flame", damage::FIRE),
        ("fire", damage::FIRE),
        ("frost", damage::COLD),
        ("acid", damage::ACID),
        ("lightning", damage::LIGHTNING),
        ("shock", damage::BLUDGEON),
        ("blade", damage::SLASH),
        ("force", damage::PIERCE),
        ("nether", damage::NETHER),
    ]
    .iter()
    .find(|(w, _)| n.contains(w))
    .map_or(damage::FIRE, |(_, d)| *d)
}

/// The bolt a monster casting `mask` damage sends.
fn bolt_of(mask: u32) -> &'static str {
    match mask {
        damage::COLD => "Frost Bolt I",
        damage::ACID => "Acid Stream I",
        damage::LIGHTNING => "Lightning Bolt I",
        damage::NETHER => "Nether Bolt I",
        damage::SLASH => "Whirling Blade I",
        damage::PIERCE => "Force Bolt I",
        damage::BLUDGEON => "Shock Wave I",
        _ => "Flame Bolt I",
    }
}

/// Whether a spell named `name` does damage (as the server's war, void and life damage spells do),
/// read by the simulation itself rather than the engine's own classifier.
fn damages(name: &str) -> bool {
    [
        "Bolt",
        "Streak",
        "Arc",
        "Ring",
        "Blast",
        "Wall",
        "Volley",
        "Blades",
        "Drain Health",
        "Harm",
        "Missile",
        "Boulder",
    ]
    .iter()
    .any(|w| name.contains(w))
}

/// The weakness row's slot of a damage type.
fn slot(mask: u32) -> usize {
    pyreal_automation::weakness::slot(DamageType::from_mask(mask)).unwrap_or(0)
}

/// The killer's notice for a death by `mask` damage.
fn kill_notice(mask: u32, name: &str) -> String {
    match mask {
        damage::FIRE => format!("You reduce {name} to cinders!"),
        damage::COLD => format!("You freeze {name} solid!"),
        damage::ACID => format!("You reduce {name} to a puddle of goo!"),
        damage::LIGHTNING => format!("You electrify {name}!"),
        damage::BLUDGEON => format!("You flatten {name}'s body with the force of your assault!"),
        damage::PIERCE => format!("You run {name} through!"),
        _ => format!("You cleave {name} in twain!"),
    }
}

/// How fast an arc spell flies over the ground, metres a second.
const ARC_SPEED: f64 = 40.0;

/// How near a monster the character must stand to swing at it, metres.
const MELEE_REACH: f64 = 2.0;

/// How long the server runs the character toward a monster before the swing is given up.
const MOVE_TO_LIMIT: f64 = 10.0;

/// The requests the simulated server answers itself: attacks, casts, kits and food.
#[must_use]
pub fn answers(r: &Request, objects: &[ScriptedObject]) -> bool {
    let of = |id: ObjectId| objects.iter().find(|o| o.id == id.0);
    match r {
        Request::TargetedMeleeAttack(_)
        | Request::TargetedMissileAttack(_)
        | Request::CastTargetedSpell(_)
        | Request::CastUntargetedSpell(_) => true,
        Request::GetAndWieldItem(_) | Request::TeleToLifestone(_) => true,
        Request::UseWithTargetEvent(m) => {
            of(m.object).is_some_and(|o| o.bitfield & bitfield::HEALER != 0)
                || (of(m.object).is_some_and(|o| o.obj_type & item_type::KEY != 0)
                    && of(m.target).is_some_and(things::has_lock))
        }
        Request::UseEvent(m) => of(m.object).is_some_and(|o| {
            o.obj_type & item_type::FOOD != 0
                || things::recall_item(o)
                || things::locked(o)
                || o.obj_type & item_type::PORTAL != 0
        }),
        _ => false,
    }
}

impl World {
    #[must_use]
    pub fn new(seed: u64, me: Me) -> Self {
        Self {
            me,
            mobs: BTreeMap::new(),
            timings: Timings::default(),
            era: "eor",
            rng: Rng::new(seed, 0x0057_4F52_4C44),
            acts: Vec::new(),
            buffs: Vec::new(),
            corpses: Vec::new(),
            respawns: Vec::new(),
            rotting: Vec::new(),
            next_heartbeat: 0.0,
            next_id: 0x8A00_0000,
            wielded: BTreeMap::new(),
            happened: Vec::new(),
            seen: 0,
            fighting: false,
            chased: false,
            last_blow: f64::MIN,
            buff_secs: None,
            dead_spans: Vec::new(),
            mode: 1,
            strict_stance: false,
            next_use: f64::MIN,
            chests: BTreeMap::new(),
            hazards: Vec::new(),
            next_hazard: 0.0,
            plates: Vec::new(),
            hazard_blows: Vec::new(),
            walkers: Vec::new(),
            cooldowns: BTreeMap::new(),
            recalls: BTreeMap::new(),
            recalled: Vec::new(),
            portals: BTreeMap::new(),
            on_hazard: 0.0,
            bool_sequence: 0,
            stack_sequence: 0,
            refusals: Vec::new(),
            sealed_corpses: false,
            debuffs: None,
        }
    }

    /// The world's dice, for a scenario's own choices.
    pub fn rng(&mut self) -> &mut Rng {
        &mut self.rng
    }

    /// A new object id.
    pub fn new_id(&mut self) -> u32 {
        self.next_id += 1;
        self.next_id
    }

    fn note(&mut self, now: f64, h: Happening) {
        if let Happening::Refused { code } = h {
            self.refusals.push(code);
        }
        self.happened.push((now, h));
    }

    /// The character's busy with an action of its own.
    #[must_use]
    pub fn busy(&self) -> bool {
        !self.acts.is_empty()
    }

    /// A monster of `spec` at map coordinates `(ns, ew)`, in the world and the client's.
    pub fn spawn_mob(&mut self, run: &mut PluginRun, spec: &MobSpec, ns: f64, ew: f64) -> u32 {
        let id = self.new_id();
        let at = pyreal_plugin_host::places::from_coords(ns, ew, spec.z).expect("on the map");
        self.place_mob(run, id, spec, at);
        id
    }

    /// The same at a place (indoors too).
    pub fn spawn_mob_at(&mut self, run: &mut PluginRun, spec: &MobSpec, at: Position) -> u32 {
        let id = self.new_id();
        let mut at = at;
        #[allow(clippy::cast_possible_truncation)]
        {
            at.frame.origin.z += spec.z as f32;
        }
        self.place_mob(run, id, spec, at);
        id
    }

    fn place_mob(&mut self, run: &mut PluginRun, id: u32, spec: &MobSpec, at: Position) {
        let shares = pyreal_automation::weakness::shipped(self.era)
            .and_then(|t| t.exact(spec.wcid, &spec.name))
            .map_or(([1.0; 8], [1.0; 8]), |s| {
                (
                    s.hit.map(|v| v.unwrap_or(1.0)),
                    s.spell.map(|v| v.unwrap_or(1.0)),
                )
            });
        let object = ScriptedObject {
            id,
            name: spec.name.clone(),
            obj_type: item_type::CREATURE,
            bitfield: bitfield::ATTACKABLE,
            health: Some((spec.hp, spec.hp)),
            class: spec.wcid.unwrap_or(0),
            ..ScriptedObject::default()
        };
        run.spawn(vec![object]);
        run.places_mut().objects.insert(id, at);
        self.mobs.insert(
            id,
            Mob {
                id,
                name: spec.name.clone(),
                wcid: spec.wcid,
                hp: f64::from(spec.hp),
                max_hp: spec.hp,
                regen: spec.regen,
                attack: spec.attack,
                defense: spec.defense,
                magic_defense: spec.magic_defense,
                damage: spec.damage,
                damage_type: spec.damage_type,
                style: spec.style,
                reach: match spec.style {
                    Style::Melee => 2.5,
                    Style::Missile => 30.0,
                    Style::Spell => 25.0,
                },
                interval: spec.interval,
                aggro_range: spec.aggro_range,
                speed: spec.speed,
                wander: spec.wander,
                kind: spec.kind,
                at,
                home: at,
                shares,
                drops: spec.drops.clone(),
                struck_by: BTreeMap::new(),
                aggro: false,
                next_attack: 0.0,
                wander_to: None,
                next_wander: 0.0,
                respawn: spec.respawn,
            },
        );
    }

    /// The monsters still alive.
    pub fn alive(&self) -> impl Iterator<Item = &Mob> {
        self.mobs.values().filter(|m| m.hp > 0.0)
    }

    /// One fixed step of the world before the frame: actions landing, monsters thinking and
    /// striking, regeneration, buffs ending, corpses appearing, the character's death and return.
    pub fn tick(&mut self, run: &mut PluginRun, now: f64, dt: f64) {
        self.close_in(run, now, dt);
        self.land_acts(run, now);
        self.think(run, now, dt);
        self.regenerate(run, now, dt);
        self.expire_buffs(run, now);
        self.corpses_due(run, now);
        self.rot(run, now);
        self.respawns_due(run, now);
        self.revive(run, now);
        self.hurt_by_floors(run, now);
        self.press_plates(run);
        self.walk_others(run, now, dt);
        self.reset_chests(run, now);
        let chased = self.alive().any(|m| m.aggro);
        self.chased = chased;
        self.fighting = self.chased || now - self.last_blow < 10.0;
    }

    /// The requests the client sent since the last frame: the ones this server answers, and the
    /// wields it keeps track of.
    pub fn read_requests(&mut self, run: &mut PluginRun, now: f64) {
        let fresh: Vec<Request> = run.requests()[self.seen..].to_vec();
        self.seen = run.requests().len();
        for r in &fresh {
            if let Request::ChangeCombatMode(m) = r {
                if m.combat_mode != self.mode {
                    self.mode = m.combat_mode;
                    self.next_use = now + self.timings.stance;
                }
            }
            if let Request::UseEvent(m) = r {
                self.chest_used(m.object.0, now);
            }
            // A wielded item put in a pack leaves the hand, as ACE's dequip does: a shield taken
            // off no longer blocks a two-hander.
            if let Request::PutItemInContainer(m) = r {
                if !run.refuses_move(m.item.0) {
                    self.wielded.remove(&m.item.0);
                }
            }
            if answers(r, run.scripted_objects()) {
                self.request(run, r, now);
            }
        }
    }

    /// The server takes one request.
    fn request(&mut self, run: &mut PluginRun, r: &Request, now: f64) {
        let reply = self.timings.reply;
        if !self.me.alive() {
            // The dead can't act: the request ends at once.
            let end = match r {
                Request::TargetedMeleeAttack(_) | Request::TargetedMissileAttack(_) => {
                    attack_done()
                }
                _ => use_done(refusal::ACTION_CANCELLED),
            };
            run.reply_after(reply, end);
            return;
        }
        let refuse = |run: &mut PluginRun, code: u32, attack: bool| {
            run.reply_after(
                reply,
                ui_event(&pyreal_protocol::comms::CommunicationWeenieError { error_type: code }),
            );
            if attack {
                run.reply_after(reply, attack_done());
            } else {
                run.reply_after(
                    reply,
                    ui_event(&pyreal_protocol::objects::ItemUseDone { failure_type: code }),
                );
            }
        };
        if self.request_more(run, r, now) {
            return;
        }
        let attack = matches!(
            r,
            Request::TargetedMeleeAttack(_) | Request::TargetedMissileAttack(_)
        );
        if self.busy() {
            self.note(
                now,
                Happening::Refused {
                    code: refusal::TOO_BUSY,
                },
            );
            refuse(run, refusal::TOO_BUSY, attack);
            return;
        }
        match r {
            Request::TargetedMeleeAttack(m) => self.attack(run, m.target.0, false, now),
            Request::TargetedMissileAttack(m) => self.attack(run, m.target.0, true, now),
            Request::CastTargetedSpell(m) => self.cast(run, m.spell_id, Some(m.target.0), now),
            Request::CastUntargetedSpell(m) => self.cast(run, m.spell_id, None, now),
            Request::UseWithTargetEvent(m) => {
                if m.target.0 == crate::plugins::SCRIPTED_PLAYER {
                    self.note(now, Happening::HealAsked);
                }
                self.acts.push((
                    now + self.timings.kit,
                    Act::Kit {
                        item: m.object.0,
                        target: m.target.0,
                    },
                ));
            }
            Request::UseEvent(m) => {
                if !self.food_ready(run, m.object.0, now) {
                    return;
                }
                self.note(now, Happening::HealAsked);
                self.acts
                    .push((now + self.timings.drink, Act::Drink { item: m.object.0 }));
            }
            _ => {}
        }
    }

    fn attack(&mut self, run: &mut PluginRun, target: u32, missile: bool, now: f64) {
        let reply = self.timings.reply;
        let wanted = if missile { 4 } else { 2 };
        if self.strict_stance && self.mode != wanted {
            // ACE: an attack in another mode ends with nothing said.
            run.reply_after(reply, attack_done());
            return;
        }
        let Some(m) = self.mobs.get(&target).filter(|m| m.hp > 0.0) else {
            run.reply_after(reply, attack_done());
            return;
        };
        let (dist, rise) = match (here(run), Some(m.at)) {
            (Some(a), Some(b)) => apart(&a, &b),
            _ => (f64::MAX, 0.0),
        };
        let unreachable = m.kind == MobKind::OutOfReach || (rise > 3.0 && !on_land(&m.at));
        if unreachable {
            let code = if missile {
                refusal::MISSILE_OUT_OF_RANGE
            } else {
                refusal::TARGET_NOT_ACQUIRED
            };
            self.note(now, Happening::Refused { code });
            run.reply_after(
                reply,
                ui_event(&pyreal_protocol::comms::CommunicationWeenieError { error_type: code }),
            );
            run.reply_after(reply, attack_done());
            return;
        }
        if missile {
            if dist > 60.0 {
                self.note(
                    now,
                    Happening::Refused {
                        code: refusal::MISSILE_OUT_OF_RANGE,
                    },
                );
                run.reply_after(
                    reply,
                    ui_event(&pyreal_protocol::comms::CommunicationWeenieError {
                        error_type: refusal::MISSILE_OUT_OF_RANGE,
                    }),
                );
                run.reply_after(reply, attack_done());
                return;
            }
            // A launcher with no ammunition on: the attack ends with nothing said (ACE).
            if !self.has_ammo(run) {
                run.reply_after(reply, attack_done());
                return;
            }
        } else if dist > 60.0 {
            // Too far for the server's move-to: the attack ends.
            self.note(
                now,
                Happening::Refused {
                    code: refusal::ACTION_CANCELLED,
                },
            );
            run.reply_after(reply, attack_done());
            return;
        }
        self.acts.push((
            now.max(self.next_use) + self.timings.swing,
            Act::Swing {
                target,
                missile,
                since: now,
            },
        ));
    }

    /// Ammunition is on, or the missile weapon in hand throws itself.
    fn has_ammo(&self, run: &PluginRun) -> bool {
        const AMMO_SLOT: u32 = 0x0080_0000;
        let worn = |o: &ScriptedObject| o.worn || self.wielded.contains_key(&o.id);
        run.scripted_objects().iter().any(|o| {
            worn(o)
                && (o.locations.unwrap_or(0) & AMMO_SLOT != 0
                    || self.wielded.get(&o.id).is_some_and(|s| *s & AMMO_SLOT != 0))
        }) || run.scripted_objects().iter().any(|o| {
            worn(o)
                && o.obj_type & item_type::MISSILE_WEAPON != 0
                && o.ints.iter().any(|(k, v)| *k == 353 && *v == 0)
        })
    }

    fn cast(&mut self, run: &mut PluginRun, spell: u32, target: Option<u32>, now: f64) {
        let reply = self.timings.reply;
        let Some(row) = run.spell_row(spell).cloned() else {
            run.reply_after(reply, use_done(0));
            return;
        };
        let me = here(run);
        // A recall is cast on the caster, whatever it has selected.
        let selfish = row.bitfield & pyreal_client_model::magic::spell_index::SELF_TARGETED != 0
            || row.name.contains("Recall");
        // A spell with no target component is cast untargeted, at what is selected.
        let target = match target {
            Some(t) => t,
            None if selfish => 0,
            None => run.selected().unwrap_or(0),
        };
        let fail = |w: &mut Self, run: &mut PluginRun, code: u32| {
            w.note(now, Happening::Refused { code });
            run.reply_after(
                reply,
                ui_event(&pyreal_protocol::comms::CommunicationWeenieError { error_type: code }),
            );
            run.reply_after(reply, use_done(code));
        };
        if let (Some(m), Some(me)) = (self.mobs.get(&target), me) {
            let range = f64::from(row.base_range_constant.max(0.0)).max(40.0);
            if apart(&me, &m.at).0 > range {
                fail(self, run, refusal::OUT_OF_RANGE);
                return;
            }
        }
        if row.description.contains("caster's Health") {
            self.note(now, Happening::HealAsked);
        }
        let cost = f64::from(row.base_mana.max(0));
        if self.me.vitals[2].cur < cost {
            fail(self, run, refusal::NO_MANA);
            return;
        }
        if self.me.components == Some(0)
            || (self.me.components_in_pack && self.pack_components(run) == 0)
        {
            fail(self, run, refusal::NO_COMPONENTS);
            return;
        }
        if self.strict_stance && self.mode != 8 {
            // ACE: a cast out of magic mode ends with nothing said.
            run.reply_after(reply, use_done(0));
            return;
        }
        self.acts.push((
            now.max(self.next_use) + self.timings.cast,
            Act::Cast { spell, target },
        ));
    }

    /// A melee swing at a monster out of reach: the server runs the character to it first (ACE's
    /// move-to), and the swing waits until it is there.
    fn close_in(&mut self, run: &mut PluginRun, now: f64, dt: f64) {
        let Some(me) = here(run) else {
            return;
        };
        let swing = self.timings.swing;
        let pace = self.me.run_speed;
        let mut gave_up = false;
        for (due, act) in &mut self.acts {
            let Act::Swing {
                target,
                missile: false,
                since,
            } = act
            else {
                continue;
            };
            let Some(m) = self.mobs.get(target) else {
                continue;
            };
            if apart(&me, &m.at).0 > MELEE_REACH {
                if now - *since > MOVE_TO_LIMIT {
                    gave_up = true;
                    *due = f64::NEG_INFINITY;
                    continue;
                }
                let mut to = toward(&me, &m.at, pace * dt);
                to.frame.rotation = me.frame.rotation;
                // On real floors, onto them, and stopped where they stop a body.
                if let Some(g) = run.places().geometry.clone() {
                    match crate::plugins::Geometry::stand(&*g.0, &to) {
                        Some(s) => {
                            to.cell = s.cell;
                            to.frame.origin.z = s.frame.origin.z;
                        }
                        None => continue,
                    }
                }
                run.places_mut().player = Some(to);
                *due = due.max(now + swing);
            }
        }
        if gave_up {
            // The server's move-to ran out: the attack ends unanswered by a blow.
            self.acts.retain(|(due, _)| *due > f64::NEG_INFINITY);
            run.reply_after(0.0, attack_done());
        }
    }

    fn land_acts(&mut self, run: &mut PluginRun, now: f64) {
        let (due, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.acts)
            .into_iter()
            .partition(|(t, _)| *t <= now);
        self.acts = kept;
        for (_, act) in due {
            if !self.me.alive() {
                continue;
            }
            match act {
                Act::Swing {
                    target, missile, ..
                } => self.swing(run, target, missile, now),
                Act::Cast { spell, target } => self.land_cast(run, spell, target, now),
                Act::Kit { item, target } => self.kit(run, item, target, now),
                Act::Drink { item } => self.drink(run, item, now),
                Act::ToLifestone => self.recall(run, "Lifestone Recall", now),
            }
        }
    }

    fn swing(&mut self, run: &mut PluginRun, target: u32, missile: bool, now: f64) {
        let skill = if missile {
            self.me.skill("Missile Weapons").max(self.me.skill("Bow"))
        } else {
            self.me
                .skill("Heavy Weapons")
                .max(self.me.skill("Light Weapons"))
                .max(self.me.skill("Finesse Weapons"))
                .max(self.me.skill("Two Handed Combat"))
                .max(self.me.skill("Melee"))
        };
        let Some(m) = self.mobs.get(&target).filter(|m| m.hp > 0.0) else {
            run.reply_after(0.0, attack_done());
            return;
        };
        if m.kind == MobKind::Ghost {
            run.reply_after(0.0, attack_done());
            return;
        }
        let defense = m.defense;
        let name = m.name.clone();
        if missile {
            self.spend_ammo(run);
        }
        self.last_blow = now;
        self.note(now, Happening::Struck { id: target });
        if !self
            .rng
            .chance(skill_chance(skill, defense, COMBAT_FACTOR).max(0.05))
        {
            run.reply_after(
                0.0,
                ui_event(&pyreal_protocol::combat::EvasionAttackerNotification {
                    defender_name: name,
                }),
            );
            run.reply_after(0.0, attack_done());
            return;
        }
        let (lo, hi, kind) = self.me.blow;
        let roll = f64::from(self.rng.int(lo, hi));
        let me = self.me.name.clone();
        self.hurt_mob(run, target, roll, kind, false, &me, None, now);
        run.reply_after(0.0, attack_done());
    }

    /// `amount` of `kind` damage at a monster from `by`, through its weakness share; its death.
    #[allow(clippy::too_many_arguments)]
    fn hurt_mob(
        &mut self,
        run: &mut PluginRun,
        id: u32,
        amount: f64,
        kind: u32,
        spell: bool,
        by: &str,
        spell_name: Option<&str>,
        now: f64,
    ) {
        let mine = by == self.me.name;
        let Some(m) = self.mobs.get_mut(&id) else {
            return;
        };
        let share = f64::from(if spell {
            m.shares.1[slot(kind)]
        } else {
            m.shares.0[slot(kind)]
        });
        let dealt = (amount * share).round().max(1.0).min(m.hp.max(1.0));
        m.hp -= dealt;
        m.aggro = true;
        *m.struck_by.entry(by.to_owned()).or_insert(0.0) += dealt;
        let percent = dealt / f64::from(m.max_hp.max(1));
        let name = m.name.clone();
        #[allow(clippy::cast_possible_truncation)]
        let fraction = (m.hp.max(0.0) / f64::from(m.max_hp.max(1))) as f32;
        if mine {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let shown = dealt as u32;
            match spell_name {
                None => run.reply_after(
                    0.0,
                    ui_event(&pyreal_protocol::combat::AttackerNotification {
                        defender_name: name.clone(),
                        damage_type: kind,
                        percent,
                        damage: shown,
                        ..Default::default()
                    }),
                ),
                Some(s) => {
                    let (verb, _) =
                        pyreal_client_model::combat::combat_hit_adjectives(kind, percent);
                    run.reply_after(
                        0.0,
                        ui_event(&pyreal_protocol::comms::CommunicationTextboxString {
                            text: format!("You {verb} {name} for {shown} points with {s}."),
                            text_type: 7,
                        }),
                    );
                }
            }
            run.reply_after(
                0.0,
                ui_event(&pyreal_protocol::combat::CombatQueryHealthResponse {
                    object: ObjectId(id),
                    health: fraction,
                }),
            );
        }
        if self.mobs.get(&id).is_some_and(|m| m.hp <= 0.0) {
            self.kill(run, id, kind, now);
        }
    }

    /// A monster dies: the killer's notice when the character struck hardest, the death motion,
    /// and its corpse a moment later, "Killed by" its killer.
    fn kill(&mut self, run: &mut PluginRun, id: u32, kind: u32, now: f64) {
        let Some(m) = self.mobs.get_mut(&id) else {
            return;
        };
        m.hp = 0.0;
        m.aggro = false;
        let killer = m
            .struck_by
            .iter()
            .max_by(|a, b| a.1.total_cmp(b.1).then(b.0.cmp(a.0)))
            .map_or_else(|| "misadventure".to_owned(), |(k, _)| k.clone());
        let name = m.name.clone();
        let place = m.at;
        let drops = m.drops.clone();
        let respawn = m.respawn.map(|r| (r, m.home));
        if killer == self.me.name {
            run.reply_after(
                0.0,
                ui_event(&pyreal_protocol::combat::VictimNotificationOther {
                    message: kill_notice(kind, &name),
                }),
            );
        }
        run.reply_after(0.0, crate::scripted_fights::death_motion(id));
        self.note(
            now,
            Happening::Killed {
                id,
                name: name.clone(),
                by: killer.clone(),
            },
        );
        let corpse_id = self.new_id();
        let delay = self
            .rng
            .between(self.timings.corpse.0, self.timings.corpse.1);
        let (ns, ew) = pyreal_plugin_host::places::coords(&place).unwrap_or((0.0, 0.0));
        let corpse = ScriptedObject {
            id: corpse_id,
            name: format!("Corpse of {name}"),
            obj_type: item_type::CONTAINER,
            bitfield: bitfield::CORPSE | bitfield::OPENABLE | bitfield::STUCK,
            place: Some((ns, ew)),
            strings: vec![(16, format!("Killed by {killer}."))],
            bools: if self.sealed_corpses {
                vec![(3, true)]
            } else {
                Vec::new()
            },
            ..ScriptedObject::default()
        };
        let mut loot = Vec::new();
        for d in drops {
            if self.rng.chance(d.chance) {
                let mut item = d.item.clone();
                item.id = self.new_id();
                item.container = Some(corpse_id);
                item.place = None;
                loot.push(item);
            }
        }
        self.corpses.push((now + delay, id, corpse, loot));
        if let Some((secs, home)) = respawn {
            let spec = self.spec_of(id);
            self.respawns.push((now + secs, spec, home));
        }
    }

    /// A living monster's spec, to make another like it.
    fn spec_of(&self, id: u32) -> MobSpec {
        let m = &self.mobs[&id];
        MobSpec {
            name: m.name.clone(),
            wcid: m.wcid,
            hp: m.max_hp,
            attack: m.attack,
            defense: m.defense,
            magic_defense: m.magic_defense,
            damage: m.damage,
            damage_type: m.damage_type,
            style: m.style,
            interval: m.interval,
            aggro_range: m.aggro_range,
            speed: m.speed,
            wander: m.wander,
            regen: m.regen,
            kind: m.kind,
            drops: m.drops.clone(),
            respawn: m.respawn,
            z: 0.0,
        }
    }

    /// A monster killed by someone else (a fellow or a stranger): no notice to the character.
    pub fn killed_by_other(&mut self, run: &mut PluginRun, id: u32, by: &str, now: f64) {
        if let Some(m) = self.mobs.get_mut(&id) {
            m.struck_by.clear();
            m.struck_by.insert(by.to_owned(), 1.0);
            let kind = m.damage_type;
            self.kill(run, id, kind, now);
        }
    }

    fn corpses_due(&mut self, run: &mut PluginRun, now: f64) {
        let (due, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.corpses)
            .into_iter()
            .partition(|c| c.0 <= now);
        self.corpses = kept;
        for (_, mob, corpse, loot) in due {
            run.remove(mob);
            // Where the monster fell, indoors too: spawning from the corpse's map coordinates
            // alone would put an indoor corpse at the world's corner.
            let fell = self.mobs.get(&mob).map(|m| m.at);
            self.mobs.remove(&mob);
            let id = corpse.id;
            self.rotting.push((now + self.timings.rot, id));
            let mut all = vec![corpse];
            all.extend(loot);
            run.spawn(all);
            if let Some(p) = fell {
                run.places_mut().objects.insert(id, p);
            }
        }
    }

    /// Corpses rot away with what is left in them.
    fn rot(&mut self, run: &mut PluginRun, now: f64) {
        let (gone, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.rotting)
            .into_iter()
            .partition(|(t, _)| *t <= now);
        self.rotting = kept;
        for (_, id) in gone {
            let inside: Vec<u32> = run
                .scripted_objects()
                .iter()
                .filter(|o| o.container == Some(id))
                .map(|o| o.id)
                .collect();
            for i in inside {
                run.remove(i);
            }
            run.remove(id);
        }
    }

    fn respawns_due(&mut self, run: &mut PluginRun, now: f64) {
        let (due, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.respawns)
            .into_iter()
            .partition(|r| r.0 <= now);
        self.respawns = kept;
        for (_, spec, home) in due {
            let mut home = home;
            home.frame.origin.z = 0.0;
            self.spawn_mob_at(run, &spec, home);
        }
    }

    /// The monsters think: aggro, chase, attack, wander, regenerate.
    fn think(&mut self, run: &mut PluginRun, now: f64, dt: f64) {
        let me = here(run);
        let alive = self.me.alive() && self.me.portal_until.is_none();
        let ids: Vec<u32> = self.mobs.keys().copied().collect();
        for id in ids {
            let Some(m) = self.mobs.get_mut(&id) else {
                continue;
            };
            if m.hp <= 0.0 {
                continue;
            }
            m.hp = (m.hp + m.regen * dt).min(f64::from(m.max_hp));
            if m.kind != MobKind::Normal {
                continue;
            }
            let (dist, rise) = me.map_or((f64::MAX, 0.0), |p| apart(&p, &m.at));
            let same_floor = rise <= 3.0 || on_land(&m.at);
            if !alive {
                m.aggro = false;
            } else if !m.aggro && dist <= m.aggro_range && same_floor {
                m.aggro = true;
                m.next_attack = now + m.interval * 0.5;
            } else if m.aggro && (dist > m.aggro_range * 4.0 || !same_floor) {
                m.aggro = false;
            }
            if m.aggro {
                if let Some(p) = me {
                    face(&mut m.at, &p);
                }
                if dist > m.reach * 0.9 {
                    if let Some(p) = me {
                        m.at = toward(&m.at, &p, m.speed * dt);
                        face(&mut m.at, &p);
                    }
                } else if now >= m.next_attack {
                    m.next_attack = now + m.interval;
                    let mob = m.clone();
                    self.mob_attacks(run, &mob, now);
                }
            } else if m.wander > 0.0 {
                if now >= m.next_wander {
                    let a = self.rng.between(0.0, std::f64::consts::TAU);
                    let r = self.rng.between(0.0, m.wander);
                    let m = self.mobs.get_mut(&id).expect("still here");
                    let (hx, hy, hz) = pyreal_plugin_host::places::global(&m.home);
                    let mut to = m.home;
                    let (dx, dy) = (math::cos(a) * r, math::sin(a) * r);
                    let ns = (hy + dy) / pyreal_plugin_host::places::UNIT
                        - pyreal_plugin_host::places::ORIGIN;
                    let ew = (hx + dx) / pyreal_plugin_host::places::UNIT
                        - pyreal_plugin_host::places::ORIGIN;
                    if pyreal_plugin_host::places::outdoors(m.home.cell) {
                        if let Some(p) = pyreal_plugin_host::places::from_coords(ns, ew, hz) {
                            to = p;
                        }
                    } else {
                        #[allow(clippy::cast_possible_truncation)]
                        {
                            to.frame.origin.x += dx as f32;
                            to.frame.origin.y += dy as f32;
                        }
                    }
                    m.wander_to = Some(to);
                    m.next_wander = now + self.rng.between(5.0, 12.0);
                }
                let m = self.mobs.get_mut(&id).expect("still here");
                if let Some(to) = m.wander_to {
                    m.at = toward(&m.at, &to, m.speed * 0.4 * dt);
                }
            }
            if let Some(m) = self.mobs.get_mut(&id) {
                // On real land a monster keeps to the ground.
                if pyreal_plugin_host::places::outdoors(m.at.cell) {
                    if let Some(g) = run.places().geometry.clone() {
                        if let Some(s) = crate::plugins::Geometry::stand(&*g.0, &m.at) {
                            m.at.frame.origin.z = s.frame.origin.z;
                        }
                    }
                }
                run.places_mut().objects.insert(id, m.at);
            }
        }
    }

    /// A monster's attack on the character: evaded, resisted or landing.
    fn mob_attacks(&mut self, run: &mut PluginRun, m: &Mob, now: f64) {
        let defense = match m.style {
            Style::Melee => self.me.skill("Melee Defense"),
            Style::Missile => self.me.skill("Missile Defense"),
            Style::Spell => self.me.skill("Magic Defense"),
        };
        let factor = if m.style == Style::Spell {
            MAGIC_FACTOR
        } else {
            COMBAT_FACTOR
        };
        if self.rng.chance(skill_chance(defense, m.attack, factor)) {
            let event = if m.style == Style::Spell {
                ui_event(&pyreal_protocol::comms::CommunicationTextboxString {
                    text: format!("You resist the spell cast by {}", m.name),
                    text_type: 7,
                })
            } else {
                ui_event(&pyreal_protocol::combat::EvasionDefenderNotification {
                    attacker_name: m.name.clone(),
                })
            };
            run.reply_after(0.0, event);
            return;
        }
        let dmg = f64::from(self.rng.int(m.damage.0, m.damage.1));
        let max = f64::from(self.me.vitals[0].max.max(1));
        self.me.vitals[0].cur = (self.me.vitals[0].cur - dmg).max(0.0);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let shown = dmg as u32;
        let event = if m.style == Style::Spell {
            // ACE's SpellProjectile: "{caster} {verb} you for {amount} points with {spell}."
            let (_, verb) =
                pyreal_client_model::combat::combat_hit_adjectives(m.damage_type, dmg / max);
            ui_event(&pyreal_protocol::comms::CommunicationTextboxString {
                text: format!(
                    "{} {verb} you for {shown} points with {}.",
                    m.name,
                    bolt_of(m.damage_type)
                ),
                text_type: 7,
            })
        } else {
            ui_event(&pyreal_protocol::combat::DefenderNotification {
                attacker_name: m.name.clone(),
                damage_type: m.damage_type,
                percent: dmg / max,
                damage: shown,
                ..Default::default()
            })
        };
        run.reply_after(0.0, event);
        self.note(
            now,
            Happening::Hit {
                by: m.name.clone(),
                damage: dmg,
            },
        );
        self.say_vital(run, 0);
        if self.me.vitals[0].cur <= 0.0 {
            self.die(run, &m.name.clone(), now);
        }
    }

    /// The client is told one vital's value.
    pub fn say_vital(&mut self, run: &mut PluginRun, v: usize) {
        let e = run.vital_update(vital_key(v), self.me.vitals[v].shown());
        run.reply_after(0.0, e);
    }

    fn regenerate(&mut self, run: &mut PluginRun, now: f64, dt: f64) {
        let _ = dt;
        if now < self.next_heartbeat || !self.me.alive() {
            return;
        }
        let step = self.timings.heartbeat;
        self.next_heartbeat = now + step;
        let pace = if self.fighting { 0.5 } else { 1.0 };
        for v in 0..3 {
            let before = self.me.vitals[v].shown();
            let max = f64::from(self.me.vitals[v].max);
            self.me.vitals[v].cur =
                (self.me.vitals[v].cur + self.me.regen[v] * step * pace).min(max);
            if self.me.vitals[v].shown() != before {
                self.say_vital(run, v);
            }
        }
    }

    fn expire_buffs(&mut self, run: &mut PluginRun, now: f64) {
        let (gone, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.buffs)
            .into_iter()
            .partition(|(_, end)| *end <= now);
        self.buffs = kept;
        for (spell, _) in gone {
            run.reply_after(
                0.0,
                ui_event(&pyreal_protocol::qualities::MagicRemoveEnchantment {
                    layered_spell_id: spell,
                }),
            );
        }
    }

    fn land_debuff(&mut self, run: &mut PluginRun, spell: &str, target: u32, now: f64) {
        let (Some(m), Some(script)) = (self.mobs.get(&target), self.debuffs.as_mut()) else {
            return;
        };
        let metres = here(run).map_or(0.0, |me| apart(&me, &m.at).0);
        if script.reach.is_some_and(|r| metres > r) {
            let code = refusal::MISSILE_OUT_OF_RANGE;
            self.note(now, Happening::Refused { code });
            run.reply_after(0.0, use_done(code));
            run.reply_after(0.0, use_done(0));
            return;
        }
        let fate = script.fates.pop_front().unwrap_or(DebuffFate::Lands);
        if fate == DebuffFate::Fizzles {
            self.note(now, Happening::Fizzled);
            run.reply_after(
                0.0,
                ui_event(&pyreal_protocol::comms::CommunicationWeenieError {
                    error_type: refusal::FIZZLED,
                }),
            );
            run.reply_after(DEBUFF_RECOIL, use_done(0));
            return;
        }
        let text = if fate == DebuffFate::Resisted {
            format!("{} resists your spell", m.name)
        } else {
            format!("You cast {spell} on {}", m.name)
        };
        let flies = spell.contains("Corrosion") || spell.contains("Corruption");
        run.reply_after(
            if flies { metres / CURSE_SPEED } else { 0.0 },
            ui_event(&pyreal_protocol::comms::CommunicationTextboxString { text, text_type: 7 }),
        );
        run.reply_after(DEBUFF_RECOIL, use_done(0));
    }

    fn land_cast(&mut self, run: &mut PluginRun, spell: u32, target: u32, now: f64) {
        let Some(row) = run.spell_row(spell).cloned() else {
            run.reply_after(0.0, use_done(0));
            return;
        };
        if self.debuffs.is_some() && self.mobs.contains_key(&target) && !damages(&row.name) {
            self.land_debuff(run, &row.name, target, now);
            return;
        }
        let skill = self.me.skill(school_skill(row.school));
        let difficulty = f64::from(row.power.max(0));
        let cost = f64::from(row.base_mana.max(0));
        if let Some(c) = self.me.components.as_mut() {
            *c = c.saturating_sub(1);
        }
        if self.me.components_in_pack && self.rng.chance(self.me.component_burn) {
            self.burn_component(run);
        }
        if !self
            .rng
            .chance(skill_chance(skill, difficulty, MAGIC_FACTOR))
        {
            self.me.vitals[2].cur = (self.me.vitals[2].cur - cost / 2.0).max(0.0);
            self.say_vital(run, 2);
            self.note(now, Happening::Fizzled);
            run.reply_after(
                0.0,
                ui_event(&pyreal_protocol::comms::CommunicationWeenieError {
                    error_type: refusal::FIZZLED,
                }),
            );
            run.reply_after(0.0, use_done(refusal::FIZZLED));
            return;
        }
        self.me.vitals[2].cur = (self.me.vitals[2].cur - cost).max(0.0);
        self.say_vital(run, 2);
        let player = crate::plugins::SCRIPTED_PLAYER;
        let on_me = target == 0 || target == player;
        if on_me && row.name.contains("Recall") {
            self.recall(run, &row.name, now);
            run.reply_after(0.0, use_done(0));
            return;
        }
        let beneficial = row.bitfield & pyreal_client_model::magic::spell_index::BENEFICIAL != 0
            || row.bitfield & pyreal_client_model::magic::spell_index::SELF_TARGETED != 0;
        if on_me && self.restore(run, &row.description, now) {
            // A heal or a restoring spell: the vital changed.
        } else if let Some(m) = self.mobs.get(&target).filter(|m| m.hp > 0.0) {
            let resist = 1.0 - skill_chance(skill, m.magic_defense, MAGIC_FACTOR);
            let name = m.name.clone();
            let attack = damages(&row.name);
            self.last_blow = now;
            let walled = row.name.contains(" Arc ")
                && here(run).is_some_and(|me| !run.places_mut().arc_clear(&me, &m.at, ARC_SPEED));
            if walled {
                // ACE says nothing of a spell that bursts on a wall.
                self.note(now, Happening::Walled { id: target });
                run.reply_after(0.0, use_done(0));
                return;
            }
            self.note(now, Happening::Struck { id: target });
            if self.rng.chance(resist) {
                run.reply_after(
                    0.0,
                    ui_event(&pyreal_protocol::comms::CommunicationTextboxString {
                        text: format!("{name} resists your spell"),
                        text_type: 7,
                    }),
                );
            } else if attack {
                let lo = 15.0 + difficulty / 10.0;
                let amount = self.rng.between(lo, lo * 2.0);
                let me = self.me.name.clone();
                let before = self.mobs.get(&target).map_or(0.0, |m| m.hp.max(0.0));
                self.hurt_mob(
                    run,
                    target,
                    amount,
                    spell_damage(&row.name),
                    true,
                    &me,
                    Some(&row.name),
                    now,
                );
                // ACE: a drain gives the caster what it took.
                if row.name.contains("Drain Health") {
                    let after = self.mobs.get(&target).map_or(0.0, |m| m.hp.max(0.0));
                    self.raise(run, 0, before - after, now);
                }
            } else {
                run.reply_after(
                    0.0,
                    ui_event(&pyreal_protocol::comms::CommunicationTextboxString {
                        text: format!("You cast {} on {name}", row.name),
                        text_type: 7,
                    }),
                );
            }
        } else if on_me && row.description.contains("all of your equipped armor") {
            // ACE: an armor spell cast on oneself lands on each enchantable piece worn; an
            // Unenchantable one (ResistMagic 9999 and over) is passed over.
            let pieces: Vec<u32> = run
                .scripted_objects()
                .iter()
                .filter(|o| {
                    o.worn
                        && o.obj_type & item_type::ARMOR != 0
                        && !o.ints.iter().any(|(k, v)| *k == 0x24 && *v >= 9999)
                })
                .map(|o| o.id)
                .collect();
            for id in pieces {
                if let Some(o) = run.sim_object_mut(id) {
                    o.spells.retain(|s| s & 0x7FFF_FFFF != spell);
                    o.spells.push(spell | 0x8000_0000);
                }
                self.note(now, Happening::Buffed { spell, target: id });
            }
        } else if on_me && beneficial {
            let duration = self
                .buff_secs
                .unwrap_or_else(|| row.duration.map_or(1800.0, |d| d.0));
            self.buffs.retain(|(s, _)| *s != spell);
            self.buffs.push((spell, now + duration));
            run.reply_after(
                0.0,
                ui_event(&pyreal_protocol::qualities::MagicUpdateEnchantment(
                    pyreal_protocol::types::qualities::Enchantment {
                        id: spell,
                        category_word: row.category,
                        // The script's clock is the client's own.
                        start_time: now,
                        duration,
                        caster: ObjectId(player),
                        smod: pyreal_protocol::types::qualities::StatMod {
                            kind: 0x0200_8001,
                            key: 1,
                            value: 10.0,
                        },
                        ..Default::default()
                    },
                )),
            );
            self.note(
                now,
                Happening::Buffed {
                    spell,
                    target: player,
                },
            );
        } else if beneficial {
            if let Some(o) = run.sim_object_mut(target) {
                if o.obj_type & item_type::CREATURE == 0 {
                    o.spells.retain(|s| s & 0x7FFF_FFFF != spell);
                    o.spells.push(spell | 0x8000_0000);
                }
            }
            self.note(now, Happening::Buffed { spell, target });
        }
        run.reply_after(0.0, use_done(0));
    }

    /// A restoring spell's description carried out on the character: whether it was one.
    fn restore(&mut self, run: &mut PluginRun, description: &str, now: f64) -> bool {
        let key_of = |w: &str| match w.trim().trim_end_matches('.') {
            "Health" => Some(0),
            "Stamina" => Some(1),
            "Mana" => Some(2),
            _ => None,
        };
        if let Some(rest) = description.strip_prefix("Restores ") {
            let Some((v, lo, hi)) =
                rest.split_once(" points of the caster's ")
                    .and_then(|(range, v)| {
                        let (lo, hi) = range.split_once('-')?;
                        Some((key_of(v)?, lo.parse::<f64>().ok()?, hi.parse::<f64>().ok()?))
                    })
            else {
                return false;
            };
            let by = self.rng.between(lo, hi).round();
            self.raise(run, v, by, now);
            return true;
        }
        let Some((from, pct, to)) = description
            .strip_prefix("Drains one-half of the caster's ")
            .and_then(|rest| {
                let (from, rest) = rest.split_once(" and gives ")?;
                let (pct, to) = rest.split_once("% of that to his/her ")?;
                Some((key_of(from)?, pct.parse::<f64>().ok()?, key_of(to)?))
            })
        else {
            return false;
        };
        let taken = (self.me.vitals[from].cur / 2.0).floor();
        self.me.vitals[from].cur -= taken;
        self.say_vital(run, from);
        self.raise(run, to, (taken * pct / 100.0).floor(), now);
        true
    }

    fn raise(&mut self, run: &mut PluginRun, v: usize, by: f64, now: f64) {
        let max = f64::from(self.me.vitals[v].max);
        let before = self.me.vitals[v].cur;
        self.me.vitals[v].cur = (before + by).min(max);
        self.say_vital(run, v);
        self.note(
            now,
            Happening::Healed {
                vital: v,
                by: self.me.vitals[v].cur - before,
            },
        );
    }

    /// A healing kit used: ACE's check, the game's line, the vital.
    fn kit(&mut self, run: &mut PluginRun, item: u32, target: u32, now: f64) {
        let Some(o) = run.sim_object(item).cloned() else {
            run.reply_after(0.0, use_done(0));
            return;
        };
        let int = |k: u32| o.ints.iter().find(|(x, _)| *x == k).map(|(_, v)| *v);
        let v = match int(89) {
            Some(4) => 1,
            Some(6) => 2,
            _ => 0,
        };
        let bonus = f64::from(int(90).unwrap_or(0));
        let modifier = o
            .floats
            .iter()
            .find(|(k, _)| *k == 0x64)
            .map_or(1.0, |(_, f)| *f);
        let skill = self.me.skill("Healing");
        let who = if target == crate::plugins::SCRIPTED_PLAYER {
            "yourself".to_owned()
        } else {
            run.sim_object(target)
                .map_or_else(|| "them".to_owned(), |o| o.name.clone())
        };
        let missing = self.me.vitals[v].missing();
        let combat = if self.fighting { 1.1 } else { 1.0 };
        let difficulty = missing * 2.0 * combat;
        let effective = (skill + bonus) * 1.1;
        let vital_name = ["Health", "Stamina", "Mana"][v];
        let line = if skill <= 0.0
            || !self
                .rng
                .chance(skill_chance(effective, difficulty, COMBAT_FACTOR))
        {
            format!("You fail to heal {who}.")
        } else {
            let mut amount = skill * modifier * self.rng.between(0.2, 0.5);
            if self.rng.chance(0.1) {
                amount *= 2.0;
            }
            let amount = amount.min(missing).round();
            let cost = (amount / 5.0).round().min(self.me.vitals[1].cur);
            self.me.vitals[1].cur -= cost;
            self.say_vital(run, 1);
            if target == crate::plugins::SCRIPTED_PLAYER {
                self.raise(run, v, amount, now);
            }
            format!("You heal {who} for {amount} {vital_name} points.")
        };
        run.reply_after(
            0.0,
            ui_event(&pyreal_protocol::comms::CommunicationTextboxString {
                text: line,
                text_type: 0,
            }),
        );
        run.reply_after(0.0, use_done(0));
    }

    /// A potion drunk or food eaten: its boost.
    fn drink(&mut self, run: &mut PluginRun, item: u32, now: f64) {
        let Some(o) = run.sim_object(item).cloned() else {
            run.reply_after(0.0, use_done(0));
            return;
        };
        if things::recall_item(&o) {
            // The item casts its spell: the spell's name says where it sends.
            let name = o
                .spell_id
                .and_then(|s| run.spell_row(u32::from(s)).map(|r| r.name.clone()))
                .unwrap_or_else(|| o.name.clone());
            self.recall(run, &name, now);
            run.reply_after(0.0, use_done(0));
            return;
        }
        let int = |k: u32| o.ints.iter().find(|(x, _)| *x == k).map(|(_, v)| *v);
        let v = match int(89) {
            Some(4) => 1,
            Some(6) => 2,
            _ => 0,
        };
        let by = f64::from(int(90).unwrap_or(0));
        run.reply_after(
            0.0,
            ui_event(&pyreal_protocol::comms::CommunicationTextboxString {
                text: format!("You drink the {}.", o.name),
                text_type: 0,
            }),
        );
        self.raise(run, v, by, now);
        self.use_one(run, item);
        run.reply_after(0.0, use_done(0));
    }

    /// The character dies to `by`: its corpse with a few of its items, its buffs gone, its count
    /// of deaths raised; the lifestone after [`Timings::respawn`].
    fn die(&mut self, run: &mut PluginRun, by: &str, now: f64) {
        self.me.dead_since = Some(now);
        self.me.deaths += 1;
        self.dead_spans.push((now, None));
        // A cast under way fails with its UseDone, as ACE's death does (FailCast without a fizzle).
        if self.acts.iter().any(|(_, a)| matches!(a, Act::Cast { .. })) {
            run.reply_after(0.0, use_done(0));
        }
        self.acts.clear();
        self.buffs.clear();
        for m in self.mobs.values_mut() {
            m.aggro = false;
        }
        self.note(now, Happening::Died { by: by.to_owned() });
        run.reply_after(
            0.0,
            ui_event(&pyreal_protocol::combat::VictimNotificationSelf {
                message: format!("You have been killed by {by}!"),
            }),
        );
        if let Some(q) = run.world_mut().player_qualities_mut() {
            let ints = q.ints.get_or_insert_with(Default::default);
            *ints.entry(43).or_insert(0) += 1;
            q.enchantments.mult_list.clear();
            q.enchantments.add_list.clear();
        }
        let corpse_id = self.new_id();
        let (ns, ew) = here(run)
            .and_then(|p| pyreal_plugin_host::places::coords(&p))
            .unwrap_or((0.0, 0.0));
        run.spawn(vec![ScriptedObject {
            id: corpse_id,
            name: format!("Corpse of {}", self.me.name),
            obj_type: item_type::CONTAINER,
            bitfield: bitfield::CORPSE | bitfield::OPENABLE | bitfield::STUCK,
            place: Some((ns, ew + 0.01)),
            strings: vec![(16, format!("Killed by {by}."))],
            ..ScriptedObject::default()
        }]);
        let player = crate::plugins::SCRIPTED_PLAYER;
        let mut pack: Vec<(u32, u32)> = run
            .scripted_objects()
            .iter()
            .filter(|o| o.container == Some(player) && !o.worn && !self.wielded.contains_key(&o.id))
            .map(|o| (o.value, o.id))
            .collect();
        pack.sort_unstable_by(|a, b| b.cmp(a));
        for (_, id) in pack.into_iter().take(self.me.drops_at_death) {
            if let Some(o) = run.sim_object_mut(id) {
                o.container = Some(corpse_id);
            }
            run.reply_after(
                0.0,
                ui_event(&pyreal_protocol::objects::ItemServerSaysContainId {
                    item: ObjectId(id),
                    container: ObjectId(corpse_id),
                    slot: 0,
                    container_properties: 0,
                }),
            );
        }
    }

    /// The dead character comes back at the lifestone, through portal space, with vitae.
    fn revive(&mut self, run: &mut PluginRun, now: f64) {
        if let Some(until) = self.me.portal_until {
            if now >= until {
                self.me.portal_until = None;
                run.set_in_portal_space(false);
                if let Some(last) = self.dead_spans.last_mut().filter(|l| l.1.is_none()) {
                    last.1 = Some(now);
                }
            }
            return;
        }
        let Some(since) = self.me.dead_since else {
            return;
        };
        if now - since < self.timings.respawn {
            return;
        }
        self.me.dead_since = None;
        self.me.vitae = (self.me.vitae - 0.05).max(0.6);
        self.me.portal_until = Some(now + self.timings.portal);
        run.set_in_portal_space(true);
        let (ns, ew) = self.me.lifestone;
        run.places_mut().player = pyreal_plugin_host::places::from_coords(ns, ew, 0.0);
        #[allow(clippy::cast_possible_truncation)]
        let vitae = self.me.vitae as f32;
        if let Some(q) = run.world_mut().player_qualities_mut() {
            let mut v = q
                .enchantments
                .vitae
                .unwrap_or(pyreal_rules::enchant::Enchantment {
                    id: 666,
                    spell_category: 204,
                    power_level: 0,
                    start_time: 0.0,
                    duration: -1.0,
                    caster: ObjectId(0),
                    degrade_modifier: 0.0,
                    degrade_limit: 0.0,
                    last_time_degraded: 0.0,
                    smod: pyreal_protocol::types::qualities::StatMod {
                        kind: 0,
                        key: 0,
                        value: 1.0,
                    },
                    spell_set_id: None,
                });
            v.smod.value = vitae;
            q.enchantments.vitae = Some(v);
        }
        for v in 0..3 {
            self.me.vitals[v].cur = f64::from(self.me.vitals[v].max);
            self.say_vital(run, v);
        }
        self.note(now, Happening::Revived);
    }

    /// A blow from outside the fights the world runs: `amount` of damage from `by`.
    pub fn hurt_me(&mut self, run: &mut PluginRun, by: &str, amount: f64, now: f64) {
        if !self.me.alive() {
            return;
        }
        self.me.vitals[0].cur = (self.me.vitals[0].cur - amount).max(0.0);
        let max = f64::from(self.me.vitals[0].max.max(1));
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let shown = amount as u32;
        run.reply_after(
            0.0,
            ui_event(&pyreal_protocol::combat::DefenderNotification {
                attacker_name: by.to_owned(),
                damage_type: damage::SLASH,
                percent: amount / max,
                damage: shown,
                ..Default::default()
            }),
        );
        self.note(
            now,
            Happening::Hit {
                by: by.to_owned(),
                damage: amount,
            },
        );
        self.say_vital(run, 0);
        if self.me.vitals[0].cur <= 0.0 {
            self.die(run, by, now);
        }
    }

    /// What happened since the last call.
    pub fn take_happened(&mut self) -> Vec<(f64, Happening)> {
        std::mem::take(&mut self.happened)
    }
}

/// The end of an attack sequence (repeat attacks off).
fn attack_done() -> SessionEvent {
    ui_event(&pyreal_protocol::combat::CombatHandleAttackDoneEvent {
        error: refusal::ACTION_CANCELLED,
    })
}

fn use_done(code: u32) -> SessionEvent {
    ui_event(&pyreal_protocol::objects::ItemUseDone { failure_type: code })
}
