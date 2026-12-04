//! What Auto-Combat sees of the fight each frame: the monsters about with their health from the
//! fights' events, the weapons and casters carried, the combat spells known; and its settings
//! file.

use std::collections::BTreeMap;
use std::sync::Arc;

use pyreal_assets::tables::{SpellBase, SpellTable};
use pyreal_automation::{
    Ammo, Arm, CombatSettings, CombatSpell, Debuff, Field, Fixture, FixtureKind, Monster,
    MonsterRule, MonsterRules, OffHand, Ranking, School, Shape, Shield, SpellKind, Style, Unlist,
    Unlisted, Vital, Weapon, WeaponChoice,
};
use pyreal_client_runtime::frame_hook::HookFrame;
use pyreal_plugin_api::combat::{CombatEvent, DamageType, Height, Side};
use pyreal_primitives::ObjectId;
use pyreal_rules::slots::loc;
use pyreal_rules::weenie::{bitfield, item_type};

use super::inventory::place_of;

/// How far monsters are looked for, in metres.
pub const LOOK_RANGE: f32 = 60.0;

/// How far monsters are looked for while an area hunt is on, in metres (192 yards): the hunt
/// walks to them, and Auto-Combat still fights only within its own range.
pub const HUNT_LOOK: f32 = 175.0;

/// Monsters past [`LOOK_RANGE`] are looked at again this often, seconds; between, the last look
/// stands, and no line of sight is swept to them.
pub const FAR_EVERY: f64 = 1.0;

/// The most lines of sight swept in one build of the field; the rest keep their last answer.
pub const SWEEPS_PER_BUILD: usize = 6;

/// How long a line of sight is taken as still holding, seconds.
pub const SIGHT_KEPT: f64 = 1.0;

/// How long, seconds, the creatures of a name that struck the character are told of when the
/// field leaves them out.
pub const STRUCK_KEPT: f64 = 5.0;

/// How near the character a door, lever or portal is looked for, metres.
pub const FIXTURE_RANGE: f32 = 30.0;
/// Int property 45, a weapon's damage type.
const DAMAGE_TYPE: u32 = 45;
/// Int property 179, a weapon's imbued effects.
const IMBUED: u32 = 179;
/// Int property 166, the creature type a weapon slays, and float property 138, its bonus.
const SLAYER_TYPE: u32 = 166;
const SLAYER_BONUS: u32 = 138;
/// The four sets of wield requirements: the kind, the skill or attribute, and the amount.
const WIELD_SETS: [(u32, u32, u32); 4] = [
    (158, 159, 160),
    (270, 271, 272),
    (273, 274, 275),
    (276, 277, 278),
];
/// Int property 25, the character's level.
const LEVEL: u32 = 25;
/// The rending imbues, by the damage type each rends.
const RENDS: [(u32, DamageType); 8] = [
    (0x8, DamageType::Slash),
    (0x10, DamageType::Pierce),
    (0x20, DamageType::Bludgeon),
    (0x40, DamageType::Acid),
    (0x80, DamageType::Cold),
    (0x100, DamageType::Lightning),
    (0x200, DamageType::Fire),
    (0x4000, DamageType::Nether),
];
/// The ring spells' categories, by damage type.
const RINGS: [(u32, DamageType); 8] = [
    (222, DamageType::Acid),
    (223, DamageType::Bludgeon),
    (224, DamageType::Cold),
    (225, DamageType::Lightning),
    (226, DamageType::Fire),
    (227, DamageType::Pierce),
    (228, DamageType::Slash),
    (641, DamageType::Nether),
];
/// The blast spells' categories (three bolts outward in a fan), by damage type.
const BLASTS: [(u32, DamageType); 7] = [
    (131, DamageType::Acid),
    (132, DamageType::Bludgeon),
    (133, DamageType::Cold),
    (134, DamageType::Lightning),
    (135, DamageType::Fire),
    (136, DamageType::Pierce),
    (137, DamageType::Slash),
];
/// The wall spells' categories, by damage type.
const WALLS: [(u32, DamageType); 7] = [
    (229, DamageType::Acid),
    (230, DamageType::Bludgeon),
    (231, DamageType::Cold),
    (232, DamageType::Lightning),
    (233, DamageType::Fire),
    (234, DamageType::Pierce),
    (235, DamageType::Slash),
];
/// The drains of a monster's vitals, by their names.
const DRAINS: [(&str, Vital); 3] = [
    ("Drain Health Other", Vital::Health),
    ("Drain Stamina Other", Vital::Stamina),
    ("Drain Mana Other", Vital::Mana),
];
/// The attack spell families by their names: bolts, streaks and arcs of each damage type.
const ATTACKS: [(&str, Shape, DamageType); 24] = [
    ("Flame Bolt", Shape::Bolt, DamageType::Fire),
    ("Frost Bolt", Shape::Bolt, DamageType::Cold),
    ("Acid Stream", Shape::Bolt, DamageType::Acid),
    ("Lightning Bolt", Shape::Bolt, DamageType::Lightning),
    ("Whirling Blade", Shape::Bolt, DamageType::Slash),
    ("Force Bolt", Shape::Bolt, DamageType::Pierce),
    ("Shock Wave", Shape::Bolt, DamageType::Bludgeon),
    ("Nether Bolt", Shape::Bolt, DamageType::Nether),
    ("Flame Streak", Shape::Streak, DamageType::Fire),
    ("Frost Streak", Shape::Streak, DamageType::Cold),
    ("Acid Streak", Shape::Streak, DamageType::Acid),
    ("Lightning Streak", Shape::Streak, DamageType::Lightning),
    ("Whirling Blade Streak", Shape::Streak, DamageType::Slash),
    ("Force Streak", Shape::Streak, DamageType::Pierce),
    ("Shock Wave Streak", Shape::Streak, DamageType::Bludgeon),
    ("Nether Streak", Shape::Streak, DamageType::Nether),
    ("Flame Arc", Shape::Arc, DamageType::Fire),
    ("Frost Arc", Shape::Arc, DamageType::Cold),
    ("Acid Arc", Shape::Arc, DamageType::Acid),
    ("Lightning Arc", Shape::Arc, DamageType::Lightning),
    ("Blade Arc", Shape::Arc, DamageType::Slash),
    ("Force Arc", Shape::Arc, DamageType::Pierce),
    ("Shock Arc", Shape::Arc, DamageType::Bludgeon),
    ("Nether Arc", Shape::Arc, DamageType::Nether),
];

/// What a spell table row is to Auto-Combat: an attack, a drain or a debuff, by its name (rings
/// by their category).
#[must_use]
pub fn kind_of(b: &SpellBase) -> Option<SpellKind> {
    let base = pyreal_automation::character::base_name(&b.name);
    if let Some((_, shape, t)) = ATTACKS.iter().find(|(n, ..)| n.eq_ignore_ascii_case(base)) {
        return Some(SpellKind::Attack(*shape, *t));
    }
    for (table, shape) in [
        (&RINGS[..], Shape::Ring),
        (&BLASTS[..], Shape::Blast),
        (&WALLS[..], Shape::Wall),
    ] {
        if let Some((_, t)) = table.iter().find(|(c, _)| *c == b.category) {
            return Some(SpellKind::Attack(shape, *t));
        }
    }
    if let Some((_, v)) = DRAINS.iter().find(|(n, _)| n.eq_ignore_ascii_case(base)) {
        return Some(SpellKind::Drain(*v));
    }
    if base.eq_ignore_ascii_case("Harm Other") {
        return Some(SpellKind::Harm);
    }
    for d in Debuff::ALL {
        if d == Debuff::Vulnerability {
            for t in DamageType::ELEMENTS {
                if d.family(t).is_some_and(|f| f.eq_ignore_ascii_case(base)) {
                    return Some(SpellKind::Debuff(d, Some(t)));
                }
            }
        } else if d
            .family(DamageType::Fire)
            .is_some_and(|f| f.eq_ignore_ascii_case(base))
        {
            return Some(SpellKind::Debuff(d, None));
        }
    }
    None
}

/// One spell table row as Auto-Combat's spell, when it is one it casts.
#[must_use]
pub fn combat_spell_of(id: u32, b: &SpellBase) -> Option<CombatSpell> {
    spell_with(id, b, kind_of(b)?)
}

/// A description with its numbers taken out: the levels of one family say the same thing by
/// different amounts.
fn shape(text: &str) -> String {
    let mut out = String::new();
    let mut in_number = false;
    for c in text.to_lowercase().chars() {
        if c.is_ascii_digit() {
            if !in_number {
                out.push('#');
            }
            in_number = true;
        } else {
            in_number = false;
            out.push(c);
        }
    }
    out
}

/// The level a spell's name gives in numerals, I to VI.
fn numeral(name: &str) -> Option<u32> {
    let (_, n) = name.trim().rsplit_once(' ')?;
    ["I", "II", "III", "IV", "V", "VI"]
        .iter()
        .position(|r| *r == n)
        .and_then(|i| u32::try_from(i + 1).ok())
}

/// The spells of `table` Auto-Combat casts, of the ids `known`. A family's higher levels are
/// named for themselves (Ilservian's Flame is Flame Bolt's seventh): a known spell of a named
/// family's category, harder than its numbered levels, whose description reads as theirs does,
/// is of that family.
#[must_use]
pub fn combat_spells(table: &SpellTable, known: &[u32]) -> Vec<CombatSpell> {
    // Each category's named families: what each is, its highest numbered level, that spell's
    // power and the shape of its description.
    let mut tops: BTreeMap<u32, Vec<(SpellKind, u32, i32, String)>> = BTreeMap::new();
    for b in table.spells.values() {
        let Some(kind) = kind_of(b) else { continue };
        let Some(n) = numeral(&b.name) else { continue };
        // Rings, blasts and walls are told by their category alone.
        if matches!(
            kind,
            SpellKind::Attack(Shape::Ring | Shape::Blast | Shape::Wall, _)
        ) {
            continue;
        }
        let fams = tops.entry(b.category).or_default();
        match fams.iter_mut().find(|(k, ..)| *k == kind) {
            Some(f) if n > f.1 => *f = (kind, n, b.power, shape(&b.description)),
            Some(_) => {}
            None => fams.push((kind, n, b.power, shape(&b.description))),
        }
    }
    known
        .iter()
        .filter_map(|id| {
            let b = table.spells.get(id)?;
            if let Some(s) = combat_spell_of(*id, b) {
                return Some(s);
            }
            let kind = tops
                .get(&b.category)?
                .iter()
                .find_map(|(k, _, power, desc)| {
                    (b.power > *power && *desc == shape(&b.description)).then_some(*k)
                })?;
            Some(CombatSpell {
                kind,
                ..spell_with(*id, b, kind)?
            })
        })
        .collect()
}

/// A number written as a word in a spell's description.
fn counted(word: &str) -> Option<u32> {
    let n = [
        "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven",
        "twelve", "thirteen", "fourteen", "fifteen", "sixteen",
    ]
    .iter()
    .position(|w| w.eq_ignore_ascii_case(word))?;
    u32::try_from(n + 1).ok()
}

/// A share written in a description: "25%", "one-quarter", "one-half", "one-third".
fn share_in(word: &str) -> Option<f32> {
    if let Some(p) = word.strip_suffix('%') {
        return p.parse::<f32>().ok().map(|p| p / 100.0);
    }
    match word.to_ascii_lowercase().as_str() {
        "one-quarter" => Some(0.25),
        "one-third" => Some(1.0 / 3.0),
        "one-half" => Some(0.5),
        _ => None,
    }
}

/// A spell's damage a projectile, its projectiles, and a drain's shares taken and given.
pub type SpellNumbers = (Option<(u32, u32)>, u32, Option<(f32, f32)>);

/// What a spell's description says of what it does: the points of damage of each projectile
/// (or of Harm), how many projectiles it sends, and for a drain the share of the target's vital
/// it takes and the share of that the caster gets. "Shoots three bolts of flame outward from the
/// caster. Each bolt does 15-31 points of fire damage"; "Drains 40% of the target's Health and
/// gives 75% of it to the caster."
#[must_use]
pub fn numbers_of(text: &str) -> SpellNumbers {
    let words: Vec<&str> = text
        .split_whitespace()
        .map(|w| w.trim_matches(|c: char| c == '.' || c == ','))
        .collect();
    let mut damage = None;
    let mut projectiles = 1;
    let mut drain = None;
    for (i, w) in words.iter().enumerate() {
        let next = words.get(i + 1).copied().unwrap_or("");
        if damage.is_none() && next.eq_ignore_ascii_case("points") {
            if let Some((lo, hi)) = w.split_once('-') {
                if let (Ok(lo), Ok(hi)) = (lo.parse(), hi.parse()) {
                    damage = Some((lo, hi));
                }
            }
        }
        let wall_of =
            w.eq_ignore_ascii_case("of") && i > 0 && words[i - 1].eq_ignore_ascii_case("wall");
        if w.eq_ignore_ascii_case("Shoots") || wall_of {
            if let Some(n) = counted(next) {
                projectiles = n;
            }
        }
        if w.eq_ignore_ascii_case("Drains")
            && words.get(i + 2).copied() == Some("of")
            && words.get(i + 3).copied() == Some("the")
            && words.get(i + 4).is_some_and(|t| t.starts_with("target"))
        {
            if let Some(taken) = share_in(next) {
                let gives = words
                    .iter()
                    .position(|g| g.eq_ignore_ascii_case("gives"))
                    .and_then(|g| words.get(g + 1).copied())
                    .map_or(Some(1.0), |g| {
                        if g.eq_ignore_ascii_case("it") {
                            Some(1.0)
                        } else {
                            share_in(g)
                        }
                    });
                drain = gives.map(|g| (taken, g));
            }
        }
    }
    (damage, projectiles, drain)
}

/// One spell table row as Auto-Combat's spell of `kind`.
fn spell_with(id: u32, b: &SpellBase, kind: SpellKind) -> Option<CombatSpell> {
    let (damage, projectiles, drain) = numbers_of(&b.description);
    Some(CombatSpell {
        damage,
        projectiles,
        drain,
        id,
        name: b.name.clone(),
        kind,
        level: super::level_of(b),
        difficulty: u32::try_from(b.power.max(0)).unwrap_or(0),
        school: School::from_table(b.school)?,
        mana: u32::try_from(b.base_mana.max(0)).unwrap_or(0),
        duration: b
            .duration
            .map(|(d, _, _)| std::time::Duration::from_secs_f64(d.max(0.0)))
            .filter(|d| !d.is_zero()),
    })
}

/// What the character brings to an item's wield requirements.
#[derive(Debug, Clone, Default)]
pub struct Wielder {
    /// Skills by id: base, with buffs (and vitae), training (2 trained, 3 specialized), name.
    pub skills: BTreeMap<u32, (i64, i64, u32, String)>,
    /// Attributes by id, with buffs.
    pub attributes: BTreeMap<u32, i64>,
    pub level: i64,
}

impl Wielder {
    fn of(frame: &HookFrame<'_>) -> Self {
        let view = frame.view;
        let skills = view
            .skills()
            .iter()
            .map(|s| {
                (
                    s.id,
                    (
                        i64::from(s.level),
                        i64::from(s.effective),
                        s.sac,
                        s.name.clone(),
                    ),
                )
            })
            .collect();
        let attributes = (1..=6)
            .filter_map(|a| view.attribute(a).map(|v| (a, i64::from(v))))
            .collect();
        let level = frame
            .world
            .player_qualities()
            .map_or(0, |q| i64::from(q.inq_int(LEVEL)));
        Self {
            skills,
            attributes,
            level,
        }
    }
}

/// The attributes by number.
const ATTRIBUTES: [&str; 6] = [
    "Strength",
    "Endurance",
    "Quickness",
    "Coordination",
    "Focus",
    "Self",
];

/// The first of the wield requirements `sets` (kind, skill or attribute, amount) that `who` does
/// not meet, in words. A kind the client can't judge (a vital, a quality, a heritage) counts as
/// met, and the server has the last word.
#[must_use]
pub fn unmet(sets: &[(i64, i64, i64)], who: &Wielder) -> Option<String> {
    for &(kind, what, need) in sets {
        let what = u32::try_from(what).unwrap_or(0);
        let skill = who.skills.get(&what);
        let skill_name = || skill.map_or("a skill", |s| s.3.as_str()).to_owned();
        let attribute = || {
            usize::try_from(what)
                .ok()
                .and_then(|i| i.checked_sub(1))
                .and_then(|i| ATTRIBUTES.get(i))
                .copied()
                .unwrap_or("an attribute")
        };
        let short = match kind {
            // Skill with buffs, and base skill; an untrained skill meets nothing.
            1 | 2 => {
                let have = skill.map_or(0, |s| {
                    if s.2 < 2 {
                        0
                    } else if kind == 1 {
                        s.1
                    } else {
                        s.0
                    }
                });
                (have < need).then(|| format!("it needs {need} {}.", skill_name()))
            }
            3 | 4 => {
                let have = who.attributes.get(&what).copied();
                have.filter(|h| *h < need)
                    .map(|_| format!("it needs {need} {}.", attribute()))
            }
            7 => (who.level < need).then(|| format!("it needs level {need}.")),
            8 => {
                let have = i64::from(skill.map_or(0, |s| s.2));
                (have < need).then(|| {
                    let how = if need >= 3 { "specialized" } else { "trained" };
                    format!("it needs {} {how}.", skill_name())
                })
            }
            _ => None,
        };
        if short.is_some() {
            return short;
        }
    }
    None
}

/// The game's ammunition type a launcher or a stack of ammunition takes by its name, where its
/// description does not say: crossbows and quarrels (or bolts) 2, atlatls and darts 4, bows and
/// arrows 1.
#[must_use]
pub fn ammo_by_name(name: &str) -> Option<u32> {
    let n = name.to_ascii_lowercase();
    if n.contains("crossbow") || n.contains("quarrel") || n.contains("bolt") {
        Some(2)
    } else if n.contains("atlatl") || n.contains("dart") {
        Some(4)
    } else if n.contains("bow") || n.contains("arrow") {
        Some(1)
    } else {
        None
    }
}

/// The wield requirements `id` is known to have.
fn wield_sets(world: &pyreal_client_model::World, id: ObjectId) -> Vec<(i64, i64, i64)> {
    WIELD_SETS
        .iter()
        .filter_map(|(k, w, n)| {
            let int = |key| crate::reads::int(world, id, key);
            let kind = int(*k).filter(|k| *k != 0)?;
            Some((kind, int(*w).unwrap_or(0), int(*n).unwrap_or(0)))
        })
        .collect()
}

/// What the client keeps between frames for Auto-Combat.
#[derive(Debug)]
pub struct Fighting {
    /// Each monster's health as the fights' events last said, 0 to 1.
    health: BTreeMap<u32, f32>,
    /// The spells known at the last build, and what they are to the fight.
    spells: Option<(Vec<u32>, Arc<Vec<CombatSpell>>)>,
    /// How long the last build took.
    pub took: std::time::Duration,
    pub builds: u64,
    /// Each monster's line of sight as last swept, and when (frame time).
    sights: BTreeMap<u32, (bool, f64)>,
    /// Lines of sight swept, all told.
    pub sweeps: u64,
    /// How far monsters are looked for now, metres.
    reach: f32,
    /// The monsters past [`LOOK_RANGE`] at the last look at them, and when it was (frame time).
    far: Vec<Monster>,
    far_at: Option<f64>,
    /// The names that struck at the character, and when (frame time).
    struck: BTreeMap<String, f64>,
}

impl Default for Fighting {
    fn default() -> Self {
        Self {
            health: BTreeMap::new(),
            spells: None,
            took: std::time::Duration::ZERO,
            builds: 0,
            sights: BTreeMap::new(),
            sweeps: 0,
            reach: LOOK_RANGE,
            far: Vec::new(),
            far_at: None,
            struck: BTreeMap::new(),
        }
    }
}

impl Fighting {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Look for monsters out to `metres` ([`LOOK_RANGE`] at the least): farther while an area
    /// hunt is on.
    pub fn set_reach(&mut self, metres: f32) {
        self.reach = metres.max(LOOK_RANGE);
        if self.reach <= LOOK_RANGE {
            self.far.clear();
            self.far_at = None;
        }
    }

    /// Whether the monsters past [`LOOK_RANGE`] are due another look at `now`.
    #[must_use]
    pub fn far_due(&self, now: f64) -> bool {
        self.reach > LOOK_RANGE && self.far_at.is_none_or(|t| now - t >= FAR_EVERY || now < t)
    }

    /// The fights' events at `now` (frame time): each monster's health, and who struck at the
    /// character.
    pub fn note(&mut self, events: &[CombatEvent], now: f64) {
        for e in events {
            match e {
                CombatEvent::Damage {
                    side: Side::Taken,
                    name,
                    ..
                }
                | CombatEvent::Evaded {
                    side: Side::Taken,
                    name,
                    ..
                }
                | CombatEvent::Resisted {
                    side: Side::Taken,
                    name,
                    ..
                } if !name.is_empty() => {
                    self.struck.insert(name.clone(), now);
                }
                CombatEvent::Health { id, fraction } => {
                    self.health.insert(*id, fraction.clamp(0.0, 1.0));
                }
                CombatEvent::Kill { id, .. } => {
                    self.health.insert(*id, 0.0);
                }
                _ => {}
            }
        }
    }

    /// The field as the client sees it now.
    pub fn build(&mut self, frame: &HookFrame<'_>) -> Field {
        let started = std::time::Instant::now();
        let world = frame.world;
        let mut field = Field {
            selected: world.selected.map(|s| s.0),
            ..Field::default()
        };
        let Some(me) = world.player else {
            return field;
        };
        let far_due = self.far_due(frame.local_time);
        let now = frame.local_time;
        self.struck
            .retain(|_, t| now - *t < STRUCK_KEPT && now >= *t);
        let mut far = Vec::new();
        if let Some(here) = frame.places.player() {
            for (id, w) in world.tables.weenies.iter() {
                let bits = w.pwd.bitfield;
                if id == me
                    || w.pwd.obj_type & item_type::CREATURE == 0
                    || bits & (bitfield::PLAYER | bitfield::CORPSE) != 0
                {
                    continue;
                }
                let at = frame.places.object(id);
                let off = at
                    .as_ref()
                    .map(|a| pyreal_primitives::position::distance(&here, a));
                let why = if bits & bitfield::ATTACKABLE == 0 {
                    Some(Unlist::Unattackable)
                } else if w.pwd.container_id.is_some() {
                    Some(Unlist::Held)
                } else if off.is_none() {
                    Some(Unlist::Unplaced)
                } else if off.is_some_and(|d| d > self.reach) {
                    Some(Unlist::Beyond)
                } else {
                    None
                };
                if let Some(why) = why {
                    if self.struck.contains_key(&w.pwd.name) {
                        field.unlisted.push(Unlisted {
                            id: id.0,
                            name: w.pwd.name.clone(),
                            distance: off,
                            why,
                        });
                    }
                    continue;
                }
                let (Some(at), Some(distance)) = (at, off) else {
                    continue;
                };
                if distance > LOOK_RANGE && !far_due {
                    continue;
                }
                let profile = world
                    .appraisal
                    .get(id)
                    .and_then(|a| a.creature_profile.as_ref());
                let health = self.health.get(&id.0).copied().or_else(|| {
                    profile
                        .filter(|c| c.max_health > 0)
                        .map(|c| c.health as f32 / c.max_health as f32)
                });
                let into = if distance > LOOK_RANGE {
                    &mut far
                } else {
                    &mut field.monsters
                };
                into.push(Monster {
                    id: id.0,
                    name: w.pwd.name.clone(),
                    distance,
                    health,
                    max_health: profile.map(|c| c.max_health).filter(|h| *h > 0),
                    place: Some(place_of(&at)),
                    wcid: Some(w.pwd.wcid).filter(|c| *c != 0),
                    species: crate::reads::int(world, id, super::weakness::CREATURE_TYPE)
                        .and_then(|v| u32::try_from(v).ok()),
                    in_sight: None,
                });
            }
            field.fixtures = fixtures(frame, &here);
        }
        if far_due {
            self.far = far;
            self.far_at = Some(frame.local_time);
        }
        // Lines of sight are swept only to the monsters near enough to fight.
        self.sight(frame, &mut field);
        let near: std::collections::BTreeSet<u32> = field.monsters.iter().map(|m| m.id).collect();
        field
            .monsters
            .extend(self.far.iter().filter(|m| !near.contains(&m.id)).cloned());
        field
            .monsters
            .sort_by(|a, b| a.distance.total_cmp(&b.distance).then(a.id.cmp(&b.id)));
        let seen: std::collections::BTreeSet<u32> = field.monsters.iter().map(|m| m.id).collect();
        self.health.retain(|id, _| seen.contains(id));
        let in_pack = |w: &pyreal_client_model::weenie::Weenie| {
            let holder = w.pwd.container_id;
            holder == Some(me)
                || holder
                    .is_some_and(|c| world.weenie(c).and_then(|c| c.pwd.container_id) == Some(me))
        };
        let who = Wielder::of(frame);
        for (id, w) in world.tables.weenies.iter() {
            let held = w.pwd.wielder_id == Some(me);
            if !held && !in_pack(w) {
                continue;
            }
            let int = |k| crate::reads::int(world, id, k).and_then(|v| u32::try_from(v).ok());
            let count = w.pwd.stack_size.map_or(1, u32::from);
            let unmet_by = || unmet(&wield_sets(world, id), &who);
            let valid = w.pwd.valid_locations.unwrap_or(0);
            let ammo_type = w
                .pwd
                .ammo_type
                .map(u32::from)
                .filter(|t| *t != 0)
                .or_else(|| ammo_by_name(&w.pwd.name))
                .unwrap_or(0);
            // Ammunition by its use, else by the ammunition slot it goes in.
            let ammo = w.pwd.combat_use == Some(3)
                || (valid & loc::MISSILE_AMMO != 0 && valid & loc::MISSILE_WEAPON == 0);
            match w.pwd.combat_use {
                _ if ammo => {
                    field.ammo.push(Ammo {
                        id: id.0,
                        name: w.pwd.name.clone(),
                        kind: ammo_type,
                        count,
                        damage: int(DAMAGE_TYPE).unwrap_or(0),
                        held,
                    });
                    continue;
                }
                Some(4) => {
                    field.shields.push(Shield {
                        id: id.0,
                        name: w.pwd.name.clone(),
                        held,
                        unmet: unmet_by(),
                    });
                    continue;
                }
                _ => {}
            }
            let t = w.inq_type();
            let arm = if t & item_type::CASTER != 0 {
                Arm::Caster
            } else if t & item_type::MISSILE_WEAPON != 0 {
                if w.pwd.max_stack_size.is_some_and(|n| n > 1) {
                    Arm::Thrown
                } else {
                    Arm::Missile
                }
            } else if t & item_type::MELEE_WEAPON != 0 {
                Arm::Melee
            } else {
                continue;
            };
            let imbued = int(IMBUED).unwrap_or(0);
            let rends = RENDS
                .iter()
                .filter(|(bit, _)| imbued & bit != 0)
                .fold(0, |m, (_, t)| m | t.mask());
            #[allow(clippy::cast_possible_truncation)]
            let slayer = int(SLAYER_TYPE).filter(|k| *k != 0).map(|k| {
                (
                    k,
                    crate::reads::float(world, id, SLAYER_BONUS).map(|b| b as f32),
                )
            });
            field.weapons.push(Weapon {
                id: id.0,
                name: w.pwd.name.clone(),
                arm,
                damage: int(DAMAGE_TYPE).unwrap_or(0),
                imbued: rends,
                held,
                off_hand: held && w.pwd.location.is_some_and(|l| l & loc::SHIELD != 0),
                two_handed: w.pwd.combat_use == Some(5) || valid & loc::TWO_HANDED != 0,
                ammo: if arm == Arm::Missile { ammo_type } else { 0 },
                unmet: unmet_by(),
                slayer,
            });
        }
        field.weapons.sort_by_key(|w| w.id);
        field.ammo.sort_by_key(|a| a.id);
        field.shields.sort_by_key(|sh| sh.id);
        let known: Vec<u32> = world
            .player_qualities()
            .and_then(|q| q.spell_book.as_ref())
            .map(|b| b.keys().copied().collect())
            .unwrap_or_default();
        if self.spells.as_ref().is_none_or(|(k, _)| *k != known) {
            let list = world
                .magic
                .spell_table
                .as_ref()
                .map(|t| combat_spells(t, &known))
                .unwrap_or_default();
            self.spells = Some((known, Arc::new(list)));
        }
        field.spells = self
            .spells
            .as_ref()
            .map(|(_, s)| s.as_ref().clone())
            .unwrap_or_default();
        self.took = started.elapsed();
        self.builds += 1;
        field
    }

    /// Each monster's line of sight: those never swept or swept longest ago first, nearest first
    /// among equals, at most [`SWEEPS_PER_BUILD`] a build; the rest keep an answer younger than
    /// [`SIGHT_KEPT`].
    fn sight(&mut self, frame: &HookFrame<'_>, field: &mut Field) {
        let now = frame.local_time;
        let ids: std::collections::BTreeSet<u32> = field.monsters.iter().map(|m| m.id).collect();
        self.sights.retain(|id, _| ids.contains(id));
        let Some(here) = frame.places.player() else {
            return;
        };
        let mut due: Vec<(f64, f32, u32)> = field
            .monsters
            .iter()
            .map(|m| {
                let at = self.sights.get(&m.id).map_or(f64::MIN, |(_, t)| *t);
                (at, m.distance, m.id)
            })
            .filter(|(at, ..)| now - *at >= SIGHT_KEPT)
            .collect();
        due.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        for (_, _, id) in due.into_iter().take(SWEEPS_PER_BUILD) {
            let Some(at) = frame.places.object(ObjectId(id)) else {
                continue;
            };
            let eye = |p| crate::places::raised(p, crate::places::SIGHT_HEIGHT);
            self.sweeps += 1;
            if let Some(clear) = frame.places.sight(&eye(&here), &eye(&at)) {
                self.sights.insert(id, (clear, now));
            }
        }
        for m in &mut field.monsters {
            m.in_sight = self.sights.get(&m.id).map(|(c, _)| *c);
        }
    }

    /// The monster `id` as the field would hold it, for the Test button.
    #[must_use]
    pub fn monster(field: &Field, id: ObjectId) -> Option<Monster> {
        field.monster(id.0).cloned()
    }
}

/// Auto-Combat's settings from `<settings>/automation/auto-combat.toml`: `range`, `height`,
/// `power`, `weapon`, `weapons`, `caster`, `selected_first`, `off_hand`, `debuff_all`,
/// `ranking`, `target_lock`, `spell_margin`, `drain_under_percent`, `give_up_seconds`, the
/// `[stay_alive]` table, and
/// the `[[monster]]` rules (each with its `style` and `shapes`).
#[must_use]
pub fn combat_settings(text: &str) -> (CombatSettings, Option<String>) {
    let mut s = CombatSettings::default();
    let doc: toml::Table = match text.parse() {
        Ok(d) => d,
        Err(e) => return (s, Some(format!("auto-combat.toml could not be read: {e}"))),
    };
    let int = |t: &toml::Table, k: &str| t.get(k).and_then(toml::Value::as_integer);
    let num = |t: &toml::Table, k: &str| {
        t.get(k)
            .and_then(|v| v.as_float().or_else(|| v.as_integer().map(|i| i as f64)))
    };
    let text_of =
        |t: &toml::Table, k: &str| t.get(k).and_then(toml::Value::as_str).map(str::to_owned);
    let strings = |v: Option<&toml::Value>| -> Vec<String> {
        v.and_then(toml::Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default()
    };
    #[allow(clippy::cast_possible_truncation)]
    if let Some(r) = num(&doc, "range") {
        s.range = r.clamp(2.0, 60.0) as f32;
    }
    if let Some(h) = text_of(&doc, "height")
        .as_deref()
        .and_then(Height::from_key)
    {
        s.height = h;
    }
    if let Some(p) = int(&doc, "power") {
        s.power = u8::try_from(p.clamp(0, 100)).unwrap_or(85);
    }
    s.weapon = text_of(&doc, "weapon").filter(|w| !w.trim().is_empty());
    s.weapons = strings(doc.get("weapons"));
    s.caster = text_of(&doc, "caster").filter(|w| !w.trim().is_empty());
    if let Some(b) = doc.get("selected_first").and_then(toml::Value::as_bool) {
        s.selected_first = b;
    }
    if let Some(b) = doc.get("debuff_all").and_then(toml::Value::as_bool) {
        s.debuff_all = b;
    }
    if let Some(b) = doc.get("target_lock").and_then(toml::Value::as_bool) {
        s.target_lock = b;
    }
    let mut problems = Vec::new();
    match text_of(&doc, "ranking") {
        None => {}
        Some(r) => match Ranking::from_key(&r) {
            Some(r) => s.ranking = r,
            None => problems.push(format!(
                "The ranking {r} is not nearest, weakest or attacker."
            )),
        },
    }
    match text_of(&doc, "off_hand") {
        None => {}
        Some(o) => match OffHand::from_key(&o) {
            Some(o) => s.off_hand = o,
            None => problems.push(format!(
                "The off hand {o} is not auto, shield, weapon or none."
            )),
        },
    }
    if let Some(m) = int(&doc, "spell_margin") {
        s.spell_margin = u32::try_from(m.clamp(0, 200)).unwrap_or(20);
    }
    if let Some(d) = int(&doc, "drain_under_percent") {
        #[allow(clippy::cast_precision_loss)]
        let f = d.clamp(0, 100) as f32 / 100.0;
        s.drain_under = f;
    }
    if let Some(g) = int(&doc, "give_up_seconds") {
        s.give_up = std::time::Duration::from_secs(u64::try_from(g.clamp(10, 600)).unwrap_or(60));
    }
    if let Some(t) = doc.get("stay_alive").and_then(toml::Value::as_table) {
        let pct = |k: &str, d: f32| {
            int(t, k).map_or(d, |p| {
                #[allow(clippy::cast_precision_loss)]
                let f = p.clamp(1, 99) as f32 / 100.0;
                f
            })
        };
        s.retreat_drop = pct("drop_percent", s.retreat_drop);
        s.retreat_under = pct("under_percent", s.retreat_under);
        s.resume_at = pct("resume_percent", s.resume_at);
        if let Some(w) = int(t, "within_seconds") {
            s.retreat_within =
                std::time::Duration::from_secs(u64::try_from(w.clamp(1, 30)).unwrap_or(4));
        }
        #[allow(clippy::cast_possible_truncation)]
        if let Some(m) = num(t, "metres") {
            s.retreat_metres = m.clamp(5.0, 60.0) as f32;
        }
    }
    let mut rules = Vec::new();
    for t in doc
        .get("monster")
        .and_then(toml::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(toml::Value::as_table)
    {
        let mut r = MonsterRule {
            name: text_of(t, "name").unwrap_or_default(),
            ..MonsterRule::default()
        };
        if let Some(p) = int(t, "priority") {
            r.priority = i32::try_from(p.clamp(-1, 9)).unwrap_or(1);
        }
        if let Some(a) = t.get("attack").and_then(toml::Value::as_bool) {
            r.attack = a;
        }
        match text_of(t, "damage").as_deref() {
            None | Some("auto" | "") => {}
            Some(d) => match DamageType::from_key(d) {
                Some(d) => r.damage = Some(d),
                None => problems.push(format!("{} has an unknown damage type {d}.", r.title())),
            },
        }
        r.weapon = match text_of(t, "weapon").as_deref().map(str::trim) {
            None | Some("") => WeaponChoice::Default,
            Some(w) if w.eq_ignore_ascii_case("auto") => WeaponChoice::Auto,
            Some(w) => WeaponChoice::Named(w.to_owned()),
        };
        for d in strings(t.get("debuffs")) {
            match Debuff::from_key(&d) {
                Some(d) if !r.debuffs.contains(&d) => r.debuffs.push(d),
                Some(_) => {}
                None => problems.push(format!("{} has an unknown debuff {d}.", r.title())),
            }
        }
        if let Some(o) = int(t, "debuff_over") {
            r.debuff_over = u32::try_from(o.max(0)).unwrap_or(0);
        }
        match text_of(t, "style") {
            None => {}
            Some(st) => match Style::from_key(&st) {
                Some(st) => r.style = st,
                None => problems.push(format!("{} has an unknown style {st}.", r.title())),
            },
        }
        for sh in strings(t.get("shapes")) {
            match Shape::from_key(&sh) {
                Some(sh) if !r.shapes.contains(&sh) => r.shapes.push(sh),
                Some(_) => {}
                None => problems.push(format!("{} has an unknown shape {sh}.", r.title())),
            }
        }
        r.height = text_of(t, "height").as_deref().and_then(Height::from_key);
        r.power = int(t, "power").and_then(|p| u8::try_from(p.clamp(0, 100)).ok());
        rules.push(r);
    }
    s.rules = MonsterRules::new(rules);
    let why = (!problems.is_empty()).then(|| format!("auto-combat.toml: {}", problems.join(" ")));
    (s, why)
}

/// `settings` written as `auto-combat.toml`, which [`combat_settings`] reads back the same.
#[must_use]
pub fn combat_toml(s: &CombatSettings) -> String {
    let mut doc = toml::Table::new();
    let num = |f: f32| toml::Value::Float((f64::from(f) * 100.0).round() / 100.0);
    doc.insert("range".into(), num(s.range));
    doc.insert("height".into(), s.height.key().into());
    doc.insert("power".into(), i64::from(s.power).into());
    if let Some(w) = &s.weapon {
        doc.insert("weapon".into(), w.as_str().into());
    }
    if !s.weapons.is_empty() {
        doc.insert("weapons".into(), s.weapons.clone().into());
    }
    if let Some(c) = &s.caster {
        doc.insert("caster".into(), c.as_str().into());
    }
    doc.insert("selected_first".into(), s.selected_first.into());
    doc.insert("off_hand".into(), s.off_hand.key().into());
    doc.insert("debuff_all".into(), s.debuff_all.into());
    doc.insert("ranking".into(), s.ranking.key().into());
    doc.insert("target_lock".into(), s.target_lock.into());
    doc.insert("spell_margin".into(), i64::from(s.spell_margin).into());
    doc.insert(
        "drain_under_percent".into(),
        i64::from(pyreal_primitives::num::to_i32(
            (s.drain_under * 100.0).round(),
        ))
        .into(),
    );
    doc.insert(
        "give_up_seconds".into(),
        i64::try_from(s.give_up.as_secs()).unwrap_or(60).into(),
    );
    let mut stay = toml::Table::new();
    let pct = |f: f32| i64::from(pyreal_primitives::num::to_i32((f * 100.0).round()));
    stay.insert("drop_percent".into(), pct(s.retreat_drop).into());
    stay.insert(
        "within_seconds".into(),
        i64::try_from(s.retreat_within.as_secs())
            .unwrap_or(4)
            .into(),
    );
    stay.insert("under_percent".into(), pct(s.retreat_under).into());
    stay.insert("resume_percent".into(), pct(s.resume_at).into());
    stay.insert("metres".into(), num(s.retreat_metres));
    doc.insert("stay_alive".into(), stay.into());
    let rules: Vec<toml::Value> = s
        .rules
        .rules
        .iter()
        .map(|r| {
            let mut t = toml::Table::new();
            t.insert("name".into(), r.name.as_str().into());
            t.insert("priority".into(), i64::from(r.priority).into());
            t.insert("attack".into(), r.attack.into());
            t.insert(
                "damage".into(),
                r.damage.map_or("auto", DamageType::key).into(),
            );
            match &r.weapon {
                WeaponChoice::Default => {}
                WeaponChoice::Auto => {
                    t.insert("weapon".into(), "auto".into());
                }
                WeaponChoice::Named(n) => {
                    t.insert("weapon".into(), n.as_str().into());
                }
            }
            if !r.debuffs.is_empty() {
                let d: Vec<toml::Value> = r.debuffs.iter().map(|d| d.key().into()).collect();
                t.insert("debuffs".into(), d.into());
            }
            if r.debuff_over > 0 {
                t.insert("debuff_over".into(), i64::from(r.debuff_over).into());
            }
            if r.style != Style::Auto {
                t.insert("style".into(), r.style.key().into());
            }
            if !r.shapes.is_empty() {
                let sh: Vec<toml::Value> = r.shapes.iter().map(|s| s.key().into()).collect();
                t.insert("shapes".into(), sh.into());
            }
            if let Some(h) = r.height {
                t.insert("height".into(), h.key().into());
            }
            if let Some(p) = r.power {
                t.insert("power".into(), i64::from(p).into());
            }
            t.into()
        })
        .collect();
    doc.insert("monster".into(), rules.into());
    toml::to_string(&doc).unwrap_or_default()
}

/// The rules as the window shows them, with one rule changed or added.
#[must_use]
pub fn with_rule(rules: &MonsterRules, at: Option<usize>, rule: MonsterRule) -> MonsterRules {
    let mut list = rules.rules.clone();
    match at.filter(|i| *i < list.len()) {
        Some(i) => list[i] = rule,
        None => {
            // A new rule goes before the rule for anything else.
            let at = list
                .iter()
                .position(MonsterRule::is_default)
                .unwrap_or(list.len());
            list.insert(at, rule);
        }
    }
    MonsterRules::new(list)
}

/// The physics state of a door standing open.
const ETHEREAL: u32 = 0x0000_0004;
/// The use flag of something used from afar, as a door is that opens when used.
const USE_REMOTE: u32 = 0x0000_0020;

/// Whether a door of `useability` (its ItemUseable, int 16) opens only by its lever: the server
/// lets a door be used only when it may be used from afar. `None` where it has not said.
#[must_use]
pub fn lever_only(useability: Option<u32>) -> Option<bool> {
    useability.map(|u| u & USE_REMOTE == 0)
}

/// The doors, levers and portals within [`FIXTURE_RANGE`] of `here`, nearest first.
fn fixtures(frame: &HookFrame<'_>, here: &pyreal_primitives::Position) -> Vec<Fixture> {
    let world = frame.world;
    let mut out = Vec::new();
    for (id, w) in world.tables.weenies.iter() {
        if w.pwd.container_id.is_some() {
            continue;
        }
        let kind = match crate::reads::class_of(w).1 {
            "Door" => FixtureKind::Door {
                open: world.physics(id).is_some_and(|p| p.state & ETHEREAL != 0),
            },
            "Portal" => FixtureKind::Portal,
            _ if w.pwd.name.contains("Lever") => FixtureKind::Lever,
            _ => continue,
        };
        let Some(at) = frame.places.object(id) else {
            continue;
        };
        let distance = pyreal_primitives::position::distance(here, &at);
        if distance > FIXTURE_RANGE {
            continue;
        }
        out.push(Fixture {
            id: id.0,
            name: w.pwd.name.clone(),
            kind,
            place: place_of(&at),
            distance,
            lever_only: matches!(kind, FixtureKind::Door { .. })
                .then(|| lever_only(w.pwd.useability))
                .flatten(),
        });
    }
    out.sort_by(|a, b| a.distance.total_cmp(&b.distance).then(a.id.cmp(&b.id)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_combat_toml_reads_every_setting_and_its_rules_and_writes_them_back_the_same() {
        let text = r#"
range = 25
height = "low"
power = 60
weapon = "Jagged Sword"
weapons = ["Jagged Sword", "Fire Axe"]
caster = "Ivory Wand"
selected_first = false
off_hand = "shield"
debuff_all = true
ranking = "weakest"
target_lock = true
spell_margin = 10
drain_under_percent = 70
give_up_seconds = 90
[stay_alive]
drop_percent = 30
within_seconds = 5
under_percent = 50
resume_percent = 90
metres = 25
[[monster]]
name = "Drudge Skulker"
priority = 3
damage = "blunt"
weapon = "auto"
debuffs = ["imperil", "vuln"]
debuff_over = 400
style = "void"
shapes = ["bolt", "ring"]
height = "high"
power = 100
[[monster]]
name = "Mattekar"
priority = -1
[[monster]]
name = ""
priority = 0
attack = false
"#;
        let (s, why) = combat_settings(text);
        assert_eq!(why, None);
        assert!((s.range - 25.0).abs() < 0.01);
        assert_eq!(s.height, Height::Low);
        assert_eq!(s.power, 60);
        assert_eq!(s.weapon.as_deref(), Some("Jagged Sword"));
        assert_eq!(s.weapons.len(), 2);
        assert_eq!(s.caster.as_deref(), Some("Ivory Wand"));
        assert!(!s.selected_first);
        assert_eq!(s.off_hand, OffHand::Shield);
        assert!(s.debuff_all);
        assert_eq!(s.ranking, Ranking::Weakest);
        assert!(s.target_lock);
        assert_eq!(s.spell_margin, 10);
        assert!((s.drain_under - 0.7).abs() < 0.001);
        assert_eq!(s.give_up.as_secs(), 90);
        assert!((s.retreat_drop - 0.3).abs() < 0.001 && (s.resume_at - 0.9).abs() < 0.001);
        let d = s.rules.rule_for("Drudge Skulker");
        assert_eq!(d.priority, 3);
        assert_eq!(d.damage, Some(DamageType::Bludgeon));
        assert_eq!(d.weapon, WeaponChoice::Auto);
        assert_eq!(d.debuffs, vec![Debuff::Imperil, Debuff::Vulnerability]);
        assert_eq!(d.debuff_over, 400);
        assert_eq!(d.style, Style::Void);
        assert_eq!(d.shapes, vec![Shape::Bolt, Shape::Ring]);
        assert_eq!((d.height, d.power), (Some(Height::High), Some(100)));
        assert!(s.rules.rule_for("Mattekar").ignores());
        assert!(!s.rules.default_rule().attack);
        assert_eq!(s.rules.rules.len(), 3);
        let (back, why) = combat_settings(&combat_toml(&s));
        assert_eq!(why, None);
        assert_eq!(back, s);
    }

    #[test]
    fn a_door_the_server_lets_no_one_use_from_afar_opens_only_by_its_lever() {
        // Usable from afar (0x20, with walking to it 0x10 and the like): it opens when used.
        assert_eq!(lever_only(Some(0x0020)), Some(false));
        assert_eq!(lever_only(Some(0x0030)), Some(false));
        // Not usable, or only up close: its lever opens it.
        assert_eq!(lever_only(Some(0x0001)), Some(true));
        assert_eq!(lever_only(Some(0x0010)), Some(true));
        assert_eq!(lever_only(None), None);
    }

    #[test]
    fn a_launcher_or_ammunition_with_no_type_given_is_typed_by_its_name() {
        assert_eq!(ammo_by_name("Yew Longbow"), Some(1));
        assert_eq!(ammo_by_name("Arrow"), Some(1));
        assert_eq!(ammo_by_name("Heavy Crossbow"), Some(2));
        assert_eq!(ammo_by_name("Deadly Quarrel"), Some(2));
        assert_eq!(ammo_by_name("Atlatl"), Some(4));
        assert_eq!(ammo_by_name("Greater Atlatl Dart"), Some(4));
        assert_eq!(ammo_by_name("Jagged Sword"), None);
    }

    #[test]
    fn wield_requirements_read_all_four_sets_and_name_the_first_unmet() {
        let mut who = Wielder {
            level: 50,
            ..Wielder::default()
        };
        // Heavy Weapons trained, 300 base and 340 buffed; Dual Wield untrained.
        who.skills.insert(44, (300, 340, 2, "Heavy Weapons".into()));
        who.skills
            .insert(41, (10, 10, 1, "Two Handed Combat".into()));
        who.attributes.insert(1, 200);
        assert_eq!(unmet(&[], &who), None);
        // Buffed skill meets 320; base skill does not meet 320.
        assert_eq!(unmet(&[(1, 44, 320)], &who), None);
        assert_eq!(
            unmet(&[(1, 44, 320), (2, 44, 320)], &who).as_deref(),
            Some("it needs 320 Heavy Weapons.")
        );
        // An untrained skill meets no skill requirement, and training is read.
        assert_eq!(
            unmet(&[(1, 41, 5)], &who).as_deref(),
            Some("it needs 5 Two Handed Combat.")
        );
        assert_eq!(
            unmet(&[(8, 44, 3)], &who).as_deref(),
            Some("it needs Heavy Weapons specialized.")
        );
        assert_eq!(unmet(&[(8, 44, 2)], &who), None);
        assert_eq!(
            unmet(&[(7, 0, 60)], &who).as_deref(),
            Some("it needs level 60.")
        );
        assert_eq!(
            unmet(&[(3, 1, 250)], &who).as_deref(),
            Some("it needs 250 Strength.")
        );
        // A set the client can't judge (a quality, a heritage) counts as met; the fourth set is
        // read as the first is.
        assert_eq!(unmet(&[(9, 0x11F, 1), (12, 0, 2)], &who), None);
        assert_eq!(
            unmet(&[(7, 0, 10), (1, 44, 300), (8, 44, 2), (7, 0, 99)], &who).as_deref(),
            Some("it needs level 99.")
        );
        assert_eq!(WIELD_SETS.len(), 4);
    }

    #[test]
    fn a_rule_with_words_it_does_not_know_says_so_and_numbers_stay_in_bounds() {
        let (s, why) = combat_settings(
            "range = 900\npower = 400\n[[monster]]\nname = \"Wisp\"\ndamage = \"radiant\"\ndebuffs = [\"sleep\"]\npriority = 50\n",
        );
        let why = why.expect("said");
        assert!(
            why.contains("Wisp has an unknown damage type radiant."),
            "{why}"
        );
        assert!(why.contains("Wisp has an unknown debuff sleep."), "{why}");
        assert!((s.range - 60.0).abs() < 0.01);
        assert_eq!(s.power, 100);
        assert_eq!(s.rules.rule_for("Wisp").priority, 9);
        assert!(
            s.rules.default_rule().is_default(),
            "anything else is added"
        );
        let (s, why) = combat_settings("off_hand = \"both\"\n");
        assert_eq!(s.off_hand, OffHand::Auto);
        assert!(why
            .expect("said")
            .contains("The off hand both is not auto, shield, weapon or none."));
        let (_, why) = combat_settings("range = ");
        assert!(why
            .expect("said")
            .starts_with("auto-combat.toml could not be read"));
    }

    #[test]
    fn a_new_rule_goes_before_anything_else_and_a_changed_one_stays_in_its_place() {
        let rules = MonsterRules::new(vec![MonsterRule {
            name: "Drudge Skulker".into(),
            ..MonsterRule::default()
        }]);
        let added = with_rule(
            &rules,
            None,
            MonsterRule {
                name: "Mattekar".into(),
                priority: -1,
                ..MonsterRule::default()
            },
        );
        let names: Vec<&str> = added.rules.iter().map(MonsterRule::title).collect();
        assert_eq!(names, ["Drudge Skulker", "Mattekar", "Anything else"]);
        let changed = with_rule(
            &added,
            Some(0),
            MonsterRule {
                name: "Drudge Skulker".into(),
                priority: 4,
                ..MonsterRule::default()
            },
        );
        assert_eq!(changed.rules[0].priority, 4);
        assert_eq!(changed.rules.len(), 3);
    }

    fn row(name: &str, category: u32) -> SpellBase {
        SpellBase {
            name: name.into(),
            description: String::new(),
            school: 1,
            icon: 0,
            category,
            bitfield: 0,
            base_mana: 50,
            base_range_constant: 0.0,
            base_range_mod: 0.0,
            power: 250,
            spell_economy_mod: 1.0,
            formula_version: 1,
            component_loss: 0.0,
            meta_spell_type: 2,
            meta_spell_id: 0,
            duration: None,
            portal_lifetime: None,
            raw_comps: [0; 8],
            comp_key: 0,
            comps: Vec::new(),
            caster_effect: 0,
            target_effect: 0,
            fizzle_effect: 0,
            recovery_interval: 0.0,
            recovery_amount: 0.0,
            display_order: 0,
            non_component_target_type: 0,
            mana_mod: 0,
        }
    }

    #[test]
    fn spells_are_told_by_their_family_name_and_rings_by_their_category() {
        let k = |name: &str, cat: u32| kind_of(&row(name, cat));
        assert_eq!(
            k("Flame Bolt VI", 0),
            Some(SpellKind::Attack(Shape::Bolt, DamageType::Fire))
        );
        assert_eq!(
            k("Incantation of Acid Stream", 0),
            Some(SpellKind::Attack(Shape::Bolt, DamageType::Acid))
        );
        assert_eq!(
            k("Whirling Blade Streak III", 0),
            Some(SpellKind::Attack(Shape::Streak, DamageType::Slash))
        );
        assert_eq!(
            k("Nether Bolt V", 0),
            Some(SpellKind::Attack(Shape::Bolt, DamageType::Nether))
        );
        assert_eq!(
            k("Halo of Frost", 224),
            Some(SpellKind::Attack(Shape::Ring, DamageType::Cold))
        );
        assert_eq!(
            k("Imperil Other VII", 0),
            Some(SpellKind::Debuff(Debuff::Imperil, None))
        );
        assert_eq!(
            k("Bludgeoning Vulnerability Other II", 0),
            Some(SpellKind::Debuff(
                Debuff::Vulnerability,
                Some(DamageType::Bludgeon)
            ))
        );
        assert_eq!(
            k("Corruption", 0),
            Some(SpellKind::Debuff(Debuff::Corruption, None))
        );
        assert_eq!(k("Strength Self VI", 0), None);
        let s = combat_spell_of(7, &row("Flame Bolt VI", 0)).expect("a bolt");
        assert_eq!((s.difficulty, s.mana, s.school), (250, 50, School::War));
    }

    #[test]
    fn drains_harm_blasts_and_walls_are_classified_with_the_numbers_their_descriptions_give() {
        let k = |name: &str, cat: u32| kind_of(&row(name, cat));
        assert_eq!(
            k("Drain Health Other VI", 87),
            Some(SpellKind::Drain(Vital::Health))
        );
        assert_eq!(
            k("Drain Mana Other III", 91),
            Some(SpellKind::Drain(Vital::Mana))
        );
        assert_eq!(k("Harm Other IV", 80), Some(SpellKind::Harm));
        assert_eq!(
            k("Flame Blast V", 135),
            Some(SpellKind::Attack(Shape::Blast, DamageType::Fire))
        );
        assert_eq!(
            k("Os' Wall", 232),
            Some(SpellKind::Attack(Shape::Wall, DamageType::Lightning))
        );
        let with = |name: &str, cat: u32, text: &str| {
            let mut b = row(name, cat);
            b.description = text.into();
            combat_spell_of(1, &b).expect("a combat spell")
        };
        let blast = with(
            "Flame Blast V",
            135,
            "Shoots three bolts of flame outward from the caster. Each bolt does 26-52 points of fire damage to the first thing it hits.",
        );
        assert_eq!((blast.damage, blast.projectiles), (Some((26, 52)), 3));
        let wall = with(
            "Slithering Flames",
            233,
            "Sends a wall of five balls of fire. two high. slowly towards the target. Each ball does 35-70 points of fire damage to the first thing it hits.",
        );
        assert_eq!((wall.damage, wall.projectiles), (Some((35, 70)), 5));
        let ring = with(
            "Cassius' Ring of Fire",
            226,
            "Shoots eight waves of flame outward from the caster. Each wave does 42-84 points of fire damage to the first thing it hits.",
        );
        assert_eq!(ring.projectiles, 8);
        let harm = with(
            "Harm Other VI",
            80,
            "Drains 33-63 points of the target's Health.",
        );
        assert_eq!((harm.damage, harm.drain), (Some((33, 63)), None));
        let drain = with(
            "Drain Health Other VI",
            87,
            "Drains 40% of the target's Health and gives 75% of it to the caster.",
        );
        assert_eq!(drain.drain, Some((0.4, 0.75)));
        let quarter = with(
            "Drain Health Other IV",
            87,
            "Drains one-quarter of the target's Health and gives 100% of it to the caster.",
        );
        assert_eq!(quarter.drain, Some((0.25, 1.0)));
        let stamina = with(
            "Drain Stamina Other II",
            89,
            "Drains 15% of the target's Stamina and gives it to the caster.",
        );
        assert_eq!(stamina.drain, Some((0.15, 1.0)));
    }
}
