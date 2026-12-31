//! What Auto-Combat sees of the fight each frame: the monsters about with their health from the
//! fights' events, the weapons and casters carried, the combat spells known; and its settings
//! file.

use crate::trace::cat_log;
use pyreal_plugin_api::LogCat;
use std::collections::BTreeMap;
use std::sync::Arc;

use pyreal_assets::tables::{SpellBase, SpellTable};
use pyreal_automation::{
    power, Ammo, Arm, CombatSettings, CombatSpell, Debuff, Field, Fixture, FixtureKind, Monster,
    MonsterRule, MonsterRules, OffHand, PetDevice, PetKind, PetOut, PetSigns, Power, PowerMode,
    Ranking, School, Shape, Shield, SpellKind, Style, Unlist, Unlisted, Vital, Weapon,
    WeaponChoice, TOP_PRIORITY,
};
use pyreal_client_runtime::flight::{self, Flight};
use pyreal_client_runtime::frame_hook::HookFrame;
use pyreal_client_runtime::sight::{ArcShot, MissileShot};
use pyreal_plugin_api::combat::{CombatEvent, DamageType, Height, Side};
use pyreal_primitives::{ObjectId, Position};
use pyreal_protocol::types::appraisal::CreatureAppraisalProfile;
use pyreal_rules::slots::loc;
use pyreal_rules::weenie::{bitfield, item_type};

use super::inventory::place_of;

/// How far monsters are looked for, in metres.
pub const LOOK_RANGE: f32 = 60.0;
/// Monsters this many metres past the fight's reach are still looked at every time, so the attack
/// on one that runs off is seen to pass it and is let go of.
const PAST_REACH: f32 = 10.0;

/// How far monsters are looked for at the least while an area hunt is on, in metres: the hunt
/// walks to them, and Auto-Combat still fights only within its own range.
const HUNT_LOOK: f32 = 192.0;

/// How far monsters are looked for with a Hunt Range of `range`, in metres: twice as far, so the
/// one walked to is kept while the way round leads off from it (RynthAi's `KeepFactor`).
#[must_use]
pub fn hunt_look(range: u32) -> f32 {
    let range = f32::from(u16::try_from(range).unwrap_or(u16::MAX));
    HUNT_LOOK.max(2.0 * range)
}

/// How far monsters are looked for with an area hunt of Hunt Range `hunt` on, or none.
#[must_use]
pub fn look_for(hunt: Option<u32>) -> f32 {
    hunt.map_or(LOOK_RANGE, hunt_look)
}

/// Monsters past [`LOOK_RANGE`] are looked at again this often, seconds; between, the last look
/// stands, and no line of sight is swept to them.
pub const FAR_EVERY: f64 = 1.0;

/// The most monsters a line of sight is swept to in one build of the field; the rest keep their
/// last answer.
pub const SWEEPS_PER_BUILD: usize = 6;

/// How long a line of sight is taken as still holding, seconds.
pub const SIGHT_KEPT: f64 = 1.0;
/// The same for the monster fought, so every build looks at it anew.
pub const WATCHED_KEPT: f64 = 0.1;

/// How long, seconds, the creatures of a name that struck the character are told of when the
/// field leaves them out.
pub const STRUCK_KEPT: f64 = 5.0;
/// What a monster DreamWeave's feed has at 0 percent has left until it is seen to die: the feed
/// sends whole percents, and one with a sliver left is still fought.
const LAST_OF_ITS_HEALTH: f32 = 0.005;
/// How long, seconds, a monster counts as vulned once the effect was seen on it: about as long as
/// the higher levels last (`VulnedMs`).
const VULNED_FOR: f64 = 240.0;

/// Whether script type `effect` is the one a vulnerability or Imperil plays on its target: Fire,
/// Piercing, Blade, Acid, Cold and Lightning, and the one Bludgeoning and Imperil share.
#[must_use]
pub const fn is_vuln_effect(effect: i32) -> bool {
    matches!(effect, 44 | 46 | 48 | 50 | 52 | 54 | 56)
}

/// How near the character a door, lever or portal is looked for, metres.
pub const FIXTURE_RANGE: f32 = 30.0;
/// Int property 45, a weapon's damage type.
const DAMAGE_TYPE: u32 = 45;
/// Int property 179, a weapon's imbued effects.
const IMBUED: u32 = 179;
/// Int property 166, the creature type a weapon slays, and float property 138, its bonus.
const SLAYER_TYPE: u32 = 166;
const SLAYER_BONUS: u32 = 138;
/// Float property 152, a caster's bonus to spells of its own element.
const ELEMENTAL_DAMAGE_MOD: u32 = 152;
/// Int property 204, what an elemental launcher adds with ammunition of its element.
const ELEMENTAL_DAMAGE_BONUS: u32 = 204;
/// Bool property 63, an item whose uses are unlimited.
const UNLIMITED_USE: u32 = 63;
/// Bool property 50061 of the character, the Universal Quiver charm on ACECustom servers.
const UNIVERSAL_QUIVER: u32 = 50061;
/// The four sets of wield requirements: the kind, the skill or attribute, and the amount.
const WIELD_SETS: [(u32, u32, u32); 4] = [
    (158, 159, 160),
    (270, 271, 272),
    (273, 274, 275),
    (276, 277, 278),
];
/// Int property 25, the character's level.
const LEVEL: u32 = 25;
/// Int properties 92 and 91 are an essence's charges and its most. 366 and 368 are the skill its
/// use asks trained or specialized (Summoning, 54, for a combat pet's). 18 is its effects, which
/// tell the element of its pet. 9053 and 9056 are ACECustom's bond level and stored potency.
const STRUCTURE: u32 = 92;
const MAX_STRUCTURE: u32 = 91;
const USE_REQUIRES_SKILL: u32 = 366;
const USE_REQUIRES_SKILL_SPEC: u32 = 368;
/// Int properties 369, the level an item's use asks, and 48, the skill a weapon is fought with.
const USE_REQUIRES_LEVEL: u32 = 369;
const WEAPON_SKILL: u32 = 48;
/// The Lockpick skill.
const LOCKPICK_SKILL: u32 = 23;
const UI_EFFECTS: u32 = 18;
const BOND_LEVEL: u32 = 9053;
const STORED_POTENCY: u32 = 9056;
/// What refills an empty essence.
const SPIRIT: &str = "Encapsulated Spirit";

/// What the client was sent of an item that may be a pet essence.
#[derive(Debug, Clone, Copy, Default)]
struct EssenceRead {
    /// Its name is on the Items list as a pet essence.
    listed: bool,
    signs: PetSigns,
    /// Its charges, from the Structure the server keeps current in the public description, else
    /// from the appraisal, which goes stale after a summon.
    charges: Option<u32>,
    effects: u32,
}

/// A pet essence in the pack. It is one named as a pet's (an essence, a healing, stamina or
/// cosmetic pet), one the Items list or the Pets tab names, or one whose use asks for Summoning.
/// Whether it summons a combat pet is told by its signs, as RynthAi's `PetDeviceKind` reads them.
/// `None` for anything else.
fn pet_device(id: u32, name: &str, read: &EssenceRead) -> Option<PetDevice> {
    let summoning = [read.signs.requires, read.signs.requires_spec]
        .into_iter()
        .any(|k| k == Some(pyreal_automation::SUMMONING));
    if !summoning && !read.listed && !pyreal_automation::is_pet_name(name) {
        return None;
    }
    Some(PetDevice {
        id,
        name: name.to_owned(),
        wcid: read.signs.wcid,
        charges: read.charges,
        kind: PetKind::judge(&read.signs),
        element: pet_element(read.effects, name),
    })
}

/// What the client was sent of `id` that tells a pet essence.
fn essence_read(
    world: &pyreal_client_model::World,
    id: ObjectId,
    w: &pyreal_client_model::Weenie,
    listed: bool,
) -> EssenceRead {
    let int = |k| crate::reads::int(world, id, k).and_then(|v| u32::try_from(v).ok());
    let charges = w.pwd.structure.map(u32::from).or_else(|| int(STRUCTURE));
    EssenceRead {
        listed,
        signs: PetSigns {
            wcid: w.pwd.wcid,
            charges: charges.is_some()
                || w.pwd.max_structure.is_some()
                || int(MAX_STRUCTURE).is_some(),
            requires: int(USE_REQUIRES_SKILL),
            requires_spec: int(USE_REQUIRES_SKILL_SPEC),
            bond_level: int(BOND_LEVEL),
            potency: int(STORED_POTENCY).is_some(),
            underlay: w.pwd.icon_underlay_id,
            appraised: world.appraisal.get(id).is_some(),
        },
        charges,
        effects: w.pwd.effects.or_else(|| int(UI_EFFECTS)).unwrap_or(0),
    }
}

/// What the client was sent of each pet essence in `field`, for the Pets tab's stat lines.
#[must_use]
pub fn pet_reads(
    world: &pyreal_client_model::World,
    field: &Field,
) -> Vec<pyreal_automation::combat::stats::PetReads> {
    use pyreal_automation::combat::stats::{props, PetReads};
    const INTS: [u32; 30] = [
        props::DAMAGE_TYPE,
        props::MAX_STRUCTURE,
        props::STRUCTURE,
        props::WORKMANSHIP,
        props::SUMMONING_MASTERY,
        props::USE_LEVEL_REQUIREMENT,
        props::USE_REQUIRES_LEVEL,
        props::GEAR_DAMAGE,
        props::GEAR_DAMAGE_RESIST,
        props::GEAR_CRIT,
        props::GEAR_CRIT_RESIST,
        props::GEAR_CRIT_DAMAGE,
        props::GEAR_CRIT_DAMAGE_RESIST,
        props::DAMAGE_RATING,
        props::DAMAGE_RESIST_RATING,
        props::CRIT_RATING,
        props::CRIT_DAMAGE_RATING,
        props::CRIT_RESIST_RATING,
        props::CRIT_DAMAGE_RESIST_RATING,
        props::BOND_LEVEL,
        props::CAPTURED_DAMAGE_TYPE,
        props::POTENCY_STORED,
        props::MALE_BREEDING_CHARGES,
        props::MUT_DAMAGE,
        props::MUT_DAMAGE_RESIST,
        props::MUT_CRIT,
        props::MUT_VITALITY,
        props::MUT_POTENCY,
        props::MUTATION_COUNT,
        props::MATURITY_KILLS,
    ];
    field
        .pets
        .iter()
        .map(|d| {
            let id = ObjectId(d.id);
            let mut ints: Vec<(u32, i32)> = INTS
                .iter()
                .filter_map(|k| {
                    let v = crate::reads::int(world, id, *k)?;
                    Some((*k, i32::try_from(v).ok()?))
                })
                .collect();
            // The charges the server keeps current after a summon.
            if let Some(c) = d.charges.and_then(|c| i32::try_from(c).ok()) {
                ints.retain(|(k, _)| *k != props::STRUCTURE);
                ints.push((props::STRUCTURE, c));
            }
            let flag = |k| crate::reads::boolean(world, id, k);
            PetReads {
                id: d.id,
                name: d.name.clone(),
                appraised: world.appraisal.get(id).is_some(),
                ints,
                male: flag(props::MALE_OVERRIDE),
                neutered: flag(props::NEUTERED).unwrap_or(false),
                juvenile: flag(props::JUVENILE).unwrap_or(false),
                next_breeding: crate::reads::float(world, id, props::NEXT_BREEDING_TIME),
                element: d.element.map(|e| e.name().to_owned()).unwrap_or_default(),
            }
        })
        .collect()
}

/// A pet's lifespan and the time left of it, int properties 267 and 268, which come with its
/// appraisal.
#[must_use]
pub fn pet_lifespan(world: &pyreal_client_model::World, id: u32) -> (Option<u32>, Option<u32>) {
    let int = |k| {
        crate::reads::int(world, ObjectId(id), k)
            .and_then(|v| u32::try_from(v).ok())
            .filter(|v| *v > 0)
    };
    (int(267), int(268))
}

/// The element of an essence's pet: by its effects, else by words in its name, as RynthAi's
/// `PetChoice` reads them.
pub(crate) fn pet_element(effects: u32, name: &str) -> Option<DamageType> {
    const BY_EFFECT: [(u32, DamageType); 8] = [
        (0x20, DamageType::Fire),
        (0x40, DamageType::Lightning),
        (0x80, DamageType::Cold),
        (0x100, DamageType::Acid),
        (0x200, DamageType::Bludgeon),
        (0x400, DamageType::Slash),
        (0x800, DamageType::Pierce),
        (0x1000, DamageType::Nether),
    ];
    const BY_WORD: [(&[&str], DamageType); 6] = [
        (
            &[
                "fire",
                "flame",
                "blaz",
                "burn",
                "scorch",
                "charred",
                "inferno",
                "magma",
                "incendiary",
            ],
            DamageType::Fire,
        ),
        (
            &[
                "frost", "blizzard", "arctic", "ice", "frozen", "glacial", "cold",
            ],
            DamageType::Cold,
        ),
        (
            &[
                "lightning",
                "electric",
                "storm",
                "spark",
                "shock",
                "thunder",
                "voltaic",
            ],
            DamageType::Lightning,
        ),
        (
            &["acid", "caustic", "corros", "blister", "toxic"],
            DamageType::Acid,
        ),
        (&["nether", "void", "shadow"], DamageType::Nether),
        (&["golem"], DamageType::Bludgeon),
    ];
    if let Some((_, t)) = BY_EFFECT.iter().find(|(bit, _)| effects & bit != 0) {
        return Some(*t);
    }
    let n = name.to_ascii_lowercase();
    BY_WORD
        .iter()
        .find(|(words, _)| words.iter().any(|w| n.contains(w)))
        .map(|(_, t)| *t)
}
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

/// What an item is to [`use_unmet`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gear {
    /// A melee or missile weapon, fought with its own skill.
    Weapon,
    Lockpick,
    /// A caster, a kit or an essence.
    Other,
}

/// Why `who` can't use the item `id` of the kind `gear`, in words, as RynthAi's Add From Pack
/// leaves it out: an unmet wield requirement, a weapon's skill or Lockpick untrained, a skill its
/// use asks trained or specialized, or the level its use asks. What is not known counts as met.
#[must_use]
pub fn use_unmet(
    world: &pyreal_client_model::World,
    id: ObjectId,
    who: &Wielder,
    gear: Gear,
) -> Option<String> {
    if let Some(why) = unmet(&wield_sets(world, id), who) {
        return Some(why);
    }
    let int = |k| crate::reads::int(world, id, k);
    use_short(
        who,
        match gear {
            Gear::Weapon => int(WEAPON_SKILL),
            Gear::Lockpick => Some(i64::from(LOCKPICK_SKILL)),
            Gear::Other => None,
        },
        int(USE_REQUIRES_SKILL),
        int(USE_REQUIRES_SKILL_SPEC),
        int(USE_REQUIRES_LEVEL),
    )
}

/// [`use_unmet`]'s skill and level tests: `skill` and `trained` must be trained, `spec`
/// specialized, and `level` no more than the character's.
#[must_use]
pub fn use_short(
    who: &Wielder,
    skill: Option<i64>,
    trained: Option<i64>,
    spec: Option<i64>,
    level: Option<i64>,
) -> Option<String> {
    let short = |s: Option<i64>, need: u32| {
        let s = u32::try_from(s?).ok().filter(|s| *s != 0)?;
        let (.., sac, name) = who.skills.get(&s)?;
        let how = if need >= 3 { "specialized" } else { "trained" };
        (*sac < need).then(|| format!("{name} must be {how}."))
    };
    short(skill, 2)
        .or_else(|| short(trained, 2))
        .or_else(|| short(spec, 3))
        .or_else(|| {
            let need = level.filter(|n| *n > 0)?;
            (who.level > 0 && who.level < need).then(|| format!("it needs level {need}."))
        })
}

/// Notes a carried copy of `name`, with why it can't be used: a name is left out of Add From
/// Pack only while none of its copies can be used.
fn note_use(uses: &mut BTreeMap<String, Option<String>>, name: &str, why: Option<String>) {
    use std::collections::btree_map::Entry;
    match uses.entry(name.to_lowercase()) {
        Entry::Vacant(e) => {
            e.insert(why);
        }
        Entry::Occupied(mut e) => {
            if why.is_none() {
                e.insert(None);
            }
        }
    }
}

/// The game's ammunition type a launcher or a stack of ammunition takes by its name, where its
/// description does not say: crossbows and quarrels (or bolts) 2, atlatls and darts 4, bows and
/// arrows 1.
#[must_use]
pub fn ammo_by_name(name: &str) -> Option<u32> {
    let n = name.to_ascii_lowercase();
    // A bowl is no bow.
    let bow = n
        .split(|c: char| !c.is_alphanumeric())
        .any(|w| w.ends_with("bow") || w.ends_with("bows"));
    if n.contains("crossbow") || n.contains("quarrel") || n.contains("bolt") {
        Some(2)
    } else if n.contains("atlatl") || n.contains("dart") {
        Some(4)
    } else if bow || n.contains("arrow") {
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

/// A monster's line of sight as last swept: whether it is clear, whether an arc spell would land
/// on it, when it was looked at (frame time), whether an arc told to be walled was clear at that
/// look, and where the caster and the monster stood when the arc was judged.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Look {
    clear: bool,
    lob: Option<bool>,
    at: f64,
    opening: bool,
    ends: (Position, Position),
}

/// How far the caster or a monster goes before an arc between them is judged anew, metres.
const ARC_MOVED: f64 = 0.5;

impl Look {
    /// This look after `was`: an arc that was walled is told clear at the second look in a row
    /// that finds it so, so one at the edge of a doorway does not change the spell every second;
    /// at the first when either has moved.
    fn after(mut self, was: Option<Self>) -> Self {
        self.opening = self.lob == Some(true)
            && was.is_some_and(|w| w.lob == Some(false) && !w.opening && !w.moved(self.ends));
        if self.opening {
            self.lob = Some(false);
        }
        self
    }

    /// Whether either end has gone [`ARC_MOVED`] since this look.
    fn moved(&self, (here, there): (Position, Position)) -> bool {
        let gone = |a: &Position, b: &Position| crate::places::distance(a, b) > ARC_MOVED;
        gone(&self.ends.0, &here) || gone(&self.ends.1, &there)
    }
}

/// What the character attacks with, as far as the way it flies goes.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Aim {
    /// Along the straight line: a caster without arc spells, or missiles without their rise.
    Line,
    /// By hand: a melee weapon, or none.
    Hand,
    /// A launcher or thrown weapons, whose missiles rise on their way: how they fly, and whether
    /// at the weapon's own speed or one set for its kind.
    Missile(Flight, bool),
    /// A caster, knowing arc spells.
    Arcs,
}

impl Aim {
    fn of(
        frame: &HookFrame<'_>,
        me: ObjectId,
        arcs: bool,
        rules: &pyreal_automation::SightRules,
    ) -> Self {
        let world = frame.world;
        for (_, w) in world.tables.weenies.iter() {
            if w.pwd.wielder_id != Some(me) {
                continue;
            }
            let t = w.inq_type();
            if t & item_type::CASTER != 0 {
                return if arcs { Self::Arcs } else { Self::Line };
            }
            // Ammunition is of the missile weapons' type too, and is not what shoots.
            let valid = w.pwd.valid_locations.unwrap_or(0);
            let ammo = w.pwd.combat_use == Some(3)
                || (valid & loc::MISSILE_AMMO != 0 && valid & loc::MISSILE_WEAPON == 0);
            if t & item_type::MISSILE_WEAPON == 0 || ammo {
                continue;
            }
            // Without its rise a missile is judged by the straight line alone.
            if !rules.missile_arcs {
                return Self::Line;
            }
            let own = launch_speed(world, w.id);
            let speed = if let Some(speed) = own {
                speed
            } else if w.pwd.max_stack_size.is_some_and(|n| n > 1) {
                rules.thrown
            } else {
                match w
                    .pwd
                    .ammo_type
                    .map(u32::from)
                    .filter(|t| *t != 0)
                    .or_else(|| ammo_by_name(&w.pwd.name))
                {
                    Some(2) => rules.crossbow,
                    Some(4) => rules.thrown,
                    _ => rules.bow,
                }
            };
            let flight = Flight::Missile {
                speed,
                room: rules.arrow_height,
            };
            return Self::Missile(flight, own.is_some());
        }
        Self::Hand
    }
}

/// The speed the server launches weapon `id`'s missiles at, metres a second: its own Maximum
/// Velocity, [`flight::NO_SPEED`] without one, more with Use Fast Missiles, no more than any object
/// goes. `None` until it is appraised.
fn launch_speed(world: &pyreal_client_model::World, id: ObjectId) -> Option<f32> {
    use pyreal_client_model::player::option;
    let profile = world.appraisal.get(id)?.weapon_profile.as_ref()?;
    #[allow(clippy::cast_possible_truncation)]
    let own = profile.max_velocity as f32;
    if !own.is_finite() || own <= 0.0 {
        return None;
    }
    // The server sends 1 for a weapon with no speed of its own.
    let own = if own <= 1.0 { flight::NO_SPEED } else { own };
    let fast = world.player_system.options.get(option::USE_FAST_MISSILES);
    let own = if fast {
        own * flight::FAST_MISSILES
    } else {
        own
    };
    Some(own.min(flight::TOP_SPEED))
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
    /// Each monster's line of sight as last swept.
    sights: BTreeMap<u32, Look>,
    /// The monsters whose sight is looked at in every build.
    watched: [Option<u32>; 2],
    /// How high up each monster's body a missile is aimed, as a share of its height.
    aimed: BTreeMap<u32, f32>,
    /// The monsters that are walls ([`is_wall`]), at the last look.
    walls: Vec<ObjectId>,
    /// What the sights were swept for.
    aim: Aim,
    /// How the player has sight judged.
    rules: pyreal_automation::SightRules,
    /// Lines of sight swept, all told.
    pub sweeps: u64,
    /// How far monsters are looked for now, metres.
    reach: f32,
    /// How far monsters are looked at every time, their lines of sight swept: [`LOOK_RANGE`],
    /// farther while the fight reaches farther.
    near: f32,
    /// The monsters past `near` at the last look at them, and when it was (frame time).
    far: Vec<Monster>,
    far_at: Option<f64>,
    /// The names that struck at the character, and when (frame time).
    struck: BTreeMap<String, f64>,
    /// The monsters a vulnerability or Imperil was seen landing on, and when (frame time).
    vulned: BTreeMap<u32, f64>,
    /// The essences the Items list names, lower case. An item of one of these names is read as a
    /// pet essence whatever it is called.
    pet_names: Vec<String>,
    /// Use When Passing's names, and its reach in metres, for [`Field::listed`].
    use_names: Vec<String>,
    use_reach: f32,
}

impl Default for Fighting {
    fn default() -> Self {
        Self {
            health: BTreeMap::new(),
            spells: None,
            took: std::time::Duration::ZERO,
            builds: 0,
            sights: BTreeMap::new(),
            watched: [None; 2],
            aimed: BTreeMap::new(),
            walls: Vec::new(),
            aim: Aim::Line,
            rules: pyreal_automation::SightRules::default(),
            sweeps: 0,
            reach: LOOK_RANGE,
            near: LOOK_RANGE,
            far: Vec::new(),
            far_at: None,
            struck: BTreeMap::new(),
            vulned: BTreeMap::new(),
            pet_names: Vec::new(),
            use_names: Vec::new(),
            use_reach: 0.0,
        }
    }
}

impl Fighting {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The essences the Items list names, read as pet essences whatever they are called.
    pub fn set_pet_names(&mut self, names: &[String]) {
        self.pet_names = names
            .iter()
            .map(|n| n.trim().to_ascii_lowercase())
            .filter(|n| !n.is_empty())
            .collect();
    }

    /// The objects Use When Passing names and its reach in metres: those near are listed in the
    /// field, with their sight looked at indoors within the reach.
    pub fn set_use_names(&mut self, names: &[String], reach: f32) {
        names.clone_into(&mut self.use_names);
        self.use_reach = reach;
    }

    /// Judge sight by `rules` from now: what was swept by others is swept again.
    pub fn set_sight_rules(&mut self, rules: pyreal_automation::SightRules) {
        if rules != self.rules {
            self.rules = rules;
            self.sights.clear();
        }
    }

    /// Look at the lines of sight of `ids` in every build: a shot must not go out on an old look.
    pub fn watch(&mut self, ids: [Option<u32>; 2]) {
        self.watched = ids;
    }

    /// Judge missiles as aimed so high up each monster's body, as shares of its height; a half at
    /// any other.
    pub fn aim_missiles(&mut self, at: BTreeMap<u32, f32>) {
        self.aimed = at;
    }

    /// How sight is judged now.
    #[must_use]
    pub const fn sight_rules(&self) -> pyreal_automation::SightRules {
        self.rules
    }

    /// Look for monsters out to `metres` ([`LOOK_RANGE`] at the least): farther while an area
    /// hunt is on. Those out to `fight`, as far as the fight reaches, and [`PAST_REACH`] past it
    /// are looked at every time.
    pub fn set_reach(&mut self, metres: f32, fight: f32) {
        self.near = (fight + PAST_REACH).max(LOOK_RANGE);
        self.reach = metres.max(self.near);
        if self.reach <= self.near {
            self.far.clear();
            self.far_at = None;
        }
    }

    /// How far monsters are looked for, in metres.
    #[must_use]
    pub const fn reach(&self) -> f32 {
        self.reach
    }

    /// Whether the monsters past the near ones are due another look at `now`.
    #[must_use]
    pub fn far_due(&self, now: f64) -> bool {
        self.reach > self.near && self.far_at.is_none_or(|t| now - t >= FAR_EVERY || now < t)
    }

    /// The effects the server played on objects at `now` (frame time): the monsters a
    /// vulnerability or Imperil landed on.
    pub fn note_effects(&mut self, effects: &[(pyreal_primitives::ObjectId, i32)], now: f64) {
        for (id, _) in effects.iter().filter(|(_, e)| is_vuln_effect(*e)) {
            self.vulned.insert(id.0, now);
        }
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

    /// `id`'s health from 0 to 1: with DreamWeave's feed, the server's answer for the selection,
    /// else the feed's; without it, what the fights' events last said, else its appraisal.
    fn health_of(
        &self,
        world: &pyreal_client_model::World,
        id: ObjectId,
        profile: Option<&CreatureAppraisalProfile>,
    ) -> Option<f32> {
        let said = self.health.get(&id.0).copied();
        // One seen to die stays dead, whatever the feed goes on saying of it.
        if let Some(sent) = world
            .server_feed
            .healths
            .share(id)
            .filter(|_| said != Some(0.0))
        {
            let answered = world.selected_meters.health;
            return answered
                .filter(|_| world.selected == Some(id))
                .or(Some(sent.max(LAST_OF_ITS_HEALTH)));
        }
        said.or_else(|| {
            profile
                .filter(|c| c.max_health > 0)
                .map(|c| c.health as f32 / c.max_health as f32)
        })
    }

    /// The field as the client sees it now.
    pub fn build(&mut self, frame: &HookFrame<'_>) -> Field {
        let started = std::time::Instant::now();
        let world = frame.world;
        let mut field = Field {
            // Only the player's own selection is fought first.
            selected: world
                .selected
                .filter(|_| !world.selection_automatic)
                .map(|s| s.0),
            ..Field::default()
        };
        let Some(me) = world.player else {
            return field;
        };
        let far_due = self.far_due(frame.local_time);
        let now = frame.local_time;
        self.struck
            .retain(|_, t| now - *t < STRUCK_KEPT && now >= *t);
        self.vulned
            .retain(|_, t| now - *t < VULNED_FOR && now >= *t);
        field.vulned = self.vulned.keys().copied().collect();
        let mut far = Vec::new();
        // The character's own pets are "<name>'s ..." creatures, or those the server says it owns.
        let pet_prefix = world
            .weenie(me)
            .map(|w| format!("{}'s ", w.pwd.name))
            .filter(|p| p.len() > 3);
        if let Some(here) = frame.places.player() {
            for (id, w) in world.tables.weenies.iter() {
                let bits = w.pwd.bitfield;
                if id == me
                    || w.pwd.obj_type & item_type::CREATURE == 0
                    || bits & (bitfield::PLAYER | bitfield::CORPSE) != 0
                {
                    continue;
                }
                if pet_prefix
                    .as_deref()
                    .is_some_and(|p| w.pwd.name.starts_with(p))
                    || w.pwd.pet_owner == Some(me)
                {
                    field.pets_out.push(PetOut {
                        id: id.0,
                        name: w.pwd.name.clone(),
                    });
                    continue;
                }
                // Someone else's pet, which the game lets no one strike.
                if w.pwd.pet_owner.is_some_and(|o| o.0 != 0) {
                    continue;
                }
                let at = frame.places.object(id);
                let off = at
                    .as_ref()
                    .map(|a| pyreal_primitives::position::distance(&here, a));
                let why = if bits & bitfield::ATTACKABLE == 0 {
                    Some(Unlist::Unattackable)
                } else if held(w.pwd.container_id, off.is_some()) {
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
                if distance > self.near && !far_due {
                    continue;
                }
                let profile = world
                    .appraisal
                    .get(id)
                    .and_then(|a| a.creature_profile.as_ref());
                let health = self.health_of(world, id, profile);
                let into = if distance > self.near {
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
                    lob: None,
                });
            }
            field.fixtures = fixtures(frame, &here, self.reach);
            field.portals = portals(frame);
            field.listed = listed(frame, &here, &self.use_names, self.use_reach);
        }
        if far_due {
            self.far = far;
            self.far_at = Some(frame.local_time);
        }
        // Lines of sight are swept only to the monsters near enough to fight.
        let arcs = self.spells.as_ref().is_some_and(|(_, s)| {
            s.iter()
                .any(|s| matches!(s.kind, SpellKind::Attack(Shape::Arc, _)))
        });
        let aim = Aim::of(frame, me, arcs, &self.rules);
        if aim != self.aim {
            self.aim = aim;
            self.sights.clear();
        }
        let told = |id: ObjectId| frame.places.told(id).map(|p| place_of(&p));
        let fought = self.watched.iter().flatten();
        field.told = fought
            .filter_map(|id| Some((*id, told(ObjectId(*id))?)))
            .collect();
        field.told_here = told(me);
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
        let mut uses: BTreeMap<String, Option<String>> = BTreeMap::new();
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
            if !held {
                if w.pwd.name.contains(SPIRIT) {
                    field.spirits.push(id.0);
                    continue;
                }
                let listed = self
                    .pet_names
                    .iter()
                    .any(|n| w.pwd.name.eq_ignore_ascii_case(n));
                let read = essence_read(world, id, w, listed);
                if let Some(p) = pet_device(id.0, &w.pwd.name, &read) {
                    note_use(
                        &mut uses,
                        &w.pwd.name,
                        use_unmet(world, id, &who, Gear::Other),
                    );
                    field.pets.push(p);
                    continue;
                }
            }
            match w.pwd.combat_use {
                _ if ammo => {
                    field.ammo.push(Ammo {
                        id: id.0,
                        name: w.pwd.name.clone(),
                        kind: ammo_type,
                        count,
                        damage: int(DAMAGE_TYPE).unwrap_or(0),
                        held,
                        unlimited: count <= 1 && w.pwd.max_stack_size.is_none_or(|n| n <= 1)
                            || crate::reads::boolean(world, id, UNLIMITED_USE) == Some(true),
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
            // The heads, shafts and loose ammunition the ammunition crafter reads.
            if !held
                && pyreal_automation::combat::fletching::recipes::is_fletching_name(&w.pwd.name)
            {
                field
                    .fletching
                    .push(pyreal_automation::combat::fletching::Bundle {
                        id: id.0,
                        name: w.pwd.name.clone(),
                        count,
                    });
            }
            let bits = w.pwd.bitfield;
            if bits & (bitfield::HEALER | bitfield::LOCKPICK) != 0 {
                let gear = if bits & bitfield::LOCKPICK != 0 {
                    Gear::Lockpick
                } else {
                    Gear::Other
                };
                let why = (!held).then(|| use_unmet(world, id, &who, gear)).flatten();
                note_use(&mut uses, &w.pwd.name, why);
            }
            let t = w.inq_type();
            // Cups, plates and bowls are missile weapons with neither a stack nor ammunition.
            let stacks = w.pwd.max_stack_size.is_some_and(|n| n > 1);
            let improvised = t & item_type::CASTER == 0
                && t & item_type::MISSILE_WEAPON != 0
                && !stacks
                && ammo_type == 0;
            let arm = if t & item_type::CASTER != 0 {
                Arm::Caster
            } else if t & item_type::MISSILE_WEAPON != 0 {
                if stacks || improvised {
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
            let gear = if arm == Arm::Caster {
                Gear::Other
            } else {
                Gear::Weapon
            };
            let why = if improvised {
                Some("the item is not a weapon.".to_owned())
            } else {
                (!held).then(|| use_unmet(world, id, &who, gear)).flatten()
            };
            note_use(&mut uses, &w.pwd.name, why);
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
                #[allow(clippy::cast_possible_truncation)]
                elemental: (arm == Arm::Caster)
                    .then(|| crate::reads::float(world, id, ELEMENTAL_DAMAGE_MOD))
                    .flatten()
                    .map(|m| m as f32)
                    .filter(|m| *m > 0.0),
                improvised,
                shoots: None,
                shoots_by_rule: None,
                elemental_bow: arm == Arm::Missile
                    && int(ELEMENTAL_DAMAGE_BONUS).is_some_and(|b| b > 0),
            });
        }
        field.unusable = uses
            .into_iter()
            .filter_map(|(name, why)| why.map(|why| (name, why)))
            .collect();
        field.weapons.sort_by_key(|w| w.id);
        field.ammo.sort_by_key(|a| a.id);
        field.quiver = crate::reads::boolean(world, me, UNIVERSAL_QUIVER) == Some(true);
        field.load_launchers();
        field.shields.sort_by_key(|sh| sh.id);
        field.pets.sort_by_key(|p| p.id);
        field.fletching.sort_by_key(|b| b.id);
        field.spirits.sort_unstable();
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

    /// Each monster's line of sight: the one fought first, then those never swept or swept longest ago first, nearest first
    /// among equals, at most [`SWEEPS_PER_BUILD`] a build; the rest keep an answer younger than
    /// [`SIGHT_KEPT`].
    fn sight(&mut self, frame: &HookFrame<'_>, field: &mut Field) {
        let now = frame.local_time;
        let ids: std::collections::BTreeSet<u32> = field.monsters.iter().map(|m| m.id).collect();
        self.sights.retain(|id, _| ids.contains(id));
        // Not looked for: every monster is taken to be in sight.
        if !self.rules.on {
            self.sights.clear();
            arc_limits(self.aim, &self.rules, &mut field.monsters);
            return;
        }
        let Some(here) = frame.places.player() else {
            return;
        };
        self.walls = (field.monsters.iter())
            .filter(|m| {
                let at = frame.places.object(ObjectId(m.id));
                is_wall(m) && at.is_some_and(|p| crate::places::outdoors(p.cell))
            })
            .map(|m| ObjectId(m.id))
            .collect();
        let mut due: Vec<(f64, f32, u32)> = field
            .monsters
            .iter()
            .map(|m| {
                let at = self.sights.get(&m.id).map_or(f64::MIN, |l| l.at);
                (at, m.distance, m.id)
            })
            .filter(|(at, _, id)| {
                let watched = self.watched.contains(&Some(*id));
                now - *at >= if watched { WATCHED_KEPT } else { SIGHT_KEPT }
            })
            .collect();
        due.sort_by(|a, b| {
            let unwatched = |id| !self.watched.contains(&Some(id));
            let first = unwatched(a.2).cmp(&unwatched(b.2));
            first.then(a.0.total_cmp(&b.0)).then(a.1.total_cmp(&b.1))
        });
        for (.., id) in due.into_iter().take(SWEEPS_PER_BUILD) {
            let Some(at) = frame.places.object(ObjectId(id)) else {
                continue;
            };
            let Some((straight, clear, lob)) = self.judge(frame, &here, &at, id) else {
                continue;
            };
            let was = self.sights.get(&id).copied();
            let look = Look {
                clear,
                lob,
                at: now,
                opening: false,
                ends: (here, at),
            }
            .after(was);
            let lob = look.lob;
            if was.map(|w| (w.clear, w.lob)) != Some((clear, lob)) {
                if let Some(m) = field.monsters.iter().find(|m| m.id == id) {
                    if let Some(why) = blocked_line(self.aim, straight, clear, lob) {
                        cat_log!(
                            debug,
                            "automation",
                            LogCat::Raycast,
                            "Line of sight: {} 0x{id:08X} at {:.1} m: {why}",
                            m.name,
                            m.distance
                        );
                    }
                }
            }
            self.sights.insert(id, look);
        }
        if self.aim == Aim::Arcs {
            self.arcs_anew(frame, &here, field);
        }
        for m in &mut field.monsters {
            let seen = self.sights.get(&m.id);
            m.in_sight = seen.map(|l| l.clear);
            m.lob = seen.and_then(|l| l.lob);
        }
        if self.aim == Aim::Hand && self.rules.melee_through_walls {
            let cell_of = |id: u32| frame.places.object(ObjectId(id)).map(|p| p.cell);
            field.through_walls = melee_through_walls(here.cell, &cell_of, &mut field.monsters);
        }
        arc_limits(self.aim, &self.rules, &mut field.monsters);
    }

    /// Whether an attack from `here` reaches monster `id` at `at`: whether its straight line is clear
    /// (`None` where only the path it flies was looked at), whether it gets there, and whether an
    /// arc spell lands. `None` where that can't be told.
    fn judge(
        &mut self,
        frame: &HookFrame<'_>,
        here: &Position,
        at: &Position,
        id: u32,
    ) -> Option<(Option<bool>, bool, Option<bool>)> {
        let outdoors = crate::places::outdoors(here.cell);
        // Outdoors, with the heights and the speed known, a missile is judged by the path it flies
        // and nothing else, as RynthAi's: one that rises over a low wall gets there.
        if let (true, Aim::Missile(Flight::Missile { speed, .. }, true)) = (outdoors, self.aim) {
            let flight = Flight::Missile { speed, room: 0.0 };
            if let Some(lands) = self.missile(frame, (here, at), id, flight) {
                self.sweeps += 1;
                return Some((None, lands, None));
            }
        }
        let (from, to, known) = self.ends(frame, here, at, id);
        // Indoors a spell or a missile is judged by the body's outline, as RynthAi's isDungeon; in
        // one room its own walls stop no side line of RynthAi's, so the middle line alone.
        let body = self.aim != Aim::Hand && !outdoors && at.cell != here.cell;
        let rise = if known {
            crate::places::SHOT_RISE
        } else {
            crate::places::BODY_RISE
        };
        // A creature that is a wall stops a swing at anything but itself.
        let mut walls = Vec::new();
        if self.aim == Aim::Hand && outdoors {
            walls.clone_from(&self.walls);
            walls.retain(|w| w.0 != id);
        }
        let straight = self.straight(frame, &from, &to, body.then_some(rise), &walls)?;
        let (mut clear, mut lob) = (straight, None);
        match self.aim {
            // An arrow that would hit the ceiling on its way is no shot.
            Aim::Missile(flight, _) if clear => {
                self.sweeps += 1;
                let lands = self.missile(frame, (here, at), id, flight);
                let lands = lands.or_else(|| frame.places.flies(&from, &to, flight));
                clear = lands != Some(false);
            }
            Aim::Arcs if clear => {
                self.sweeps += 1;
                lob = self.arc(frame, here, at, id);
            }
            _ => {}
        }
        Some((Some(straight), clear, lob))
    }

    /// Where an attack on monster `id` at `at` leaves and lands, and whether both bodies' heights
    /// are known: the server has a missile leave high on the shooter and land where it is aimed, and
    /// a bolt leave and land at two thirds of each body. By hand, or with a height not known, both
    /// are at [`crate::places::SIGHT_HEIGHT`].
    fn ends(
        &self,
        frame: &HookFrame<'_>,
        here: &Position,
        at: &Position,
        id: u32,
    ) -> (Position, Position, bool) {
        let shares = match self.aim {
            Aim::Hand => None,
            Aim::Missile(..) => Some((flight::MISSILE_FROM, self.aimed_at(id))),
            Aim::Line | Aim::Arcs => Some((flight::BOLT_AT, flight::BOLT_AT)),
        };
        let known = shares.zip(frame.places.heights(ObjectId(id)));
        let (from, to) = known.map_or(
            (crate::places::SIGHT_HEIGHT, crate::places::SIGHT_HEIGHT),
            |((from, to), (mine, its))| (f64::from(from * mine), f64::from(to * its)),
        );
        let raised = crate::places::raised;
        (raised(here, from), raised(at, to), known.is_some())
    }

    /// How high up monster `id`'s body a missile is aimed, as a share of its height.
    fn aimed_at(&self, id: u32) -> f32 {
        self.aimed.get(&id).copied().unwrap_or(0.5)
    }

    /// Whether a missile from `here` lands on monster `id` at `at` by the server's own path; `None`
    /// where the client holds no body for it.
    fn missile(
        &self,
        frame: &HookFrame<'_>,
        (here, at): (&Position, &Position),
        id: u32,
        flight: Flight,
    ) -> Option<bool> {
        let (Flight::Missile { speed, room } | Flight::Lob { speed, room }) = flight;
        let shot = MissileShot {
            speed,
            aim: self.aimed_at(id),
            room,
            radius: flight::MISSILE_RADIUS,
        };
        frame.places.missile_lands(here, at, ObjectId(id), shot)
    }

    /// Whether an arc spell from `here` lands on monster `id` at `at`: by the server's own path, or
    /// RynthAi's where the client holds no body for it.
    fn arc(&self, frame: &HookFrame<'_>, here: &Position, at: &Position, id: u32) -> Option<bool> {
        let (speed, room) = (self.rules.arc_spell, self.rules.spell_height);
        let shot = ArcShot {
            speed,
            room,
            radius: flight::ARC_SPELL_RADIUS,
        };
        let lands = frame.places.arc_lands(here, at, ObjectId(id), shot);
        lands.or_else(|| {
            let head = crate::places::raised(here, f64::from(flight::ARC_SPELL_FROM));
            let eye = crate::places::raised(at, crate::places::SIGHT_HEIGHT);
            frame.places.flies(&head, &eye, Flight::Lob { speed, room })
        })
    }

    /// Judges the arc anew, nearest first, to monsters in sight whose arc was judged from
    /// elsewhere: a caster that has just stopped running may stand where it fits. The straight
    /// line keeps its own time.
    fn arcs_anew(&mut self, frame: &HookFrame<'_>, here: &Position, field: &Field) {
        let mut near: Vec<(f32, u32)> = field.monsters.iter().map(|m| (m.distance, m.id)).collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut left = SWEEPS_PER_BUILD;
        for (_, id) in near {
            let was = self.sights.get(&id).copied();
            let (Some(was), Some(at)) = (was, frame.places.object(ObjectId(id))) else {
                continue;
            };
            if left == 0 || !was.clear || !was.moved((*here, at)) {
                continue;
            }
            left -= 1;
            self.sweeps += 1;
            let lob = self.arc(frame, here, &at, id);
            let ends = (*here, at);
            let look = Look { lob, ends, ..was };
            self.sights.insert(id, look.after(Some(was)));
        }
    }

    /// Whether the straight line from `from` to `to` is clear. With `body`, how far above and under
    /// it the outer lines run, it is five lines, the
    /// middle one and its [`crate::places::outline`], and any one blocked blocks it, as RynthAi's
    /// multi-ray test: a thin corner the middle line slips past stops a spell or a missile.
    /// `None` where a line has no answer and none is blocked.
    fn straight(
        &mut self,
        frame: &HookFrame<'_>,
        from: &pyreal_primitives::Position,
        to: &pyreal_primitives::Position,
        body: Option<f64>,
        walls: &[ObjectId],
    ) -> Option<bool> {
        self.sweeps += 1;
        let middle = if walls.is_empty() {
            frame.places.sight(from, to)
        } else {
            frame.places.sight_past(from, to, walls)
        };
        let Some(rise) = body.filter(|_| middle == Some(true)) else {
            return middle;
        };
        let mut told = true;
        for (a, b) in crate::places::outline(from, to, rise) {
            self.sweeps += 1;
            match frame.places.sight(&a, &b) {
                Some(false) => return Some(false),
                Some(true) => {}
                None => told = false,
            }
        }
        told.then_some(true)
    }

    /// The monster `id` as the field would hold it, for the Test button.
    #[must_use]
    pub fn monster(field: &Field, id: ObjectId) -> Option<Monster> {
        field.monster(id.0).cloned()
    }
}

/// The weenie classes of the Drudge Fort's walls, which are monsters.
const FORT_WALLS: std::ops::RangeInclusive<u32> = 35582..=35585;

/// Whether a monster is a wall of the Drudge Fort still standing. Smaller creatures of that name
/// stand in dungeons.
fn is_wall(m: &Monster) -> bool {
    m.name == "Wall" && m.wcid.is_none_or(|w| FORT_WALLS.contains(&w)) && m.health != Some(0.0)
}

/// Why a sweep found a monster out of a missile's or a spell's reach, for the LoS log; `None`
/// when it is in reach.
fn blocked_line(
    aim: Aim,
    straight: Option<bool>,
    clear: bool,
    lob: Option<bool>,
) -> Option<String> {
    match aim {
        Aim::Missile(Flight::Missile { speed, .. } | Flight::Lob { speed, .. }, _) if !clear => {
            Some(match straight {
                Some(true) => format!(
                    "the straight line is clear, but a missile at {speed:.0} m a second rises \
                     into a ceiling or an object, or falls short."
                ),
                Some(false) => "a wall or an object stands in the straight line.".to_owned(),
                None => format!(
                    "a missile at {speed:.0} m a second meets a hill, a wall or an object on its \
                     way, or falls short."
                ),
            })
        }
        Aim::Arcs if !clear => Some("a wall or an object stands in the straight line.".to_owned()),
        Aim::Arcs if lob == Some(false) => Some(
            "the straight line is clear, but a wall or ceiling blocks the arc spell.".to_owned(),
        ),
        Aim::Line if !clear => Some("a wall or an object stands in the straight line.".to_owned()),
        _ => None,
    }
}

/// Melee reaches a monster within [`SightRules::MELEE_THROUGH`] through a corner, a pillar or a
/// thin dungeon wall, where the line of sight is stricter than the swing (RynthAi's "Melee through
/// walls"). Without it a monster at arm's length behind a corner was walked round to, which with
/// several about turned the character in circles. Not across a building's outer wall, one of the
/// two inside and the other out: that is left to the hunt, which goes in by the door. Answers those
/// it counted in sight.
///
/// [`SightRules::MELEE_THROUGH`]: pyreal_automation::SightRules::MELEE_THROUGH
fn melee_through_walls(
    here: pyreal_primitives::CellId,
    cell_of: &dyn Fn(u32) -> Option<pyreal_primitives::CellId>,
    monsters: &mut [Monster],
) -> std::collections::BTreeSet<u32> {
    let mut through = std::collections::BTreeSet::new();
    for m in monsters {
        if m.in_sight != Some(false) || m.distance > pyreal_automation::SightRules::MELEE_THROUGH {
            continue;
        }
        if cell_of(m.id).is_some_and(|c| c.is_outdoor() == here.is_outdoor()) {
            m.in_sight = Some(true);
            through.insert(m.id);
        }
    }
    through
}

/// Past its arc's length a missile or an arc spell is no shot, and the character goes closer. This
/// holds with raycasting off too, and goes by the distance as it is now.
fn arc_limits(aim: Aim, rules: &pyreal_automation::SightRules, monsters: &mut [Monster]) {
    use pyreal_automation::SightRules;
    for m in monsters {
        match aim {
            Aim::Missile(..) if SightRules::past(rules.arrow_length, m.distance) => {
                m.in_sight = Some(false);
            }
            Aim::Arcs if SightRules::past(rules.spell_length, m.distance) => m.lob = Some(false),
            _ => {}
        }
    }
}

/// The farthest a fight's range is set, and the farthest the one fought is kept, metres.
pub const MAX_RANGE: f32 = 200.0;
/// Approach Range's bounds, in metres, as RynthAi's row has them.
pub const APPROACH_RANGE: (f32, f32) = (1.0, 50.0);
const MAX_DISENGAGE: f32 = 250.0;

/// Auto-Combat's settings from `<settings>/automation/auto-combat.toml`: `range`, `disengage`,
/// `ring_range`, `ring_targets`, `blast_range`, `blast_targets`, `wall_range`, `wall_targets`,
/// `height`, `power`, `weapon`, `weapons`, `caster`, `selected_first`, `off_hand`, `debuff_all`,
/// `debuffs_only`, `vulned_first`, `ranking`, `target_lock`, `spell_margin`,
/// `drain_under_percent`, `keep_weapon_under_percent`,
/// `give_up_seconds` (0 never), `tries`, `unreached_seconds`, `attack_settle_ms`,
/// `swap_gain_percent`, `switch_wait_ms`, `slayer_element`, `fast_swap`, `swaps_per_minute`,
/// `debuff_swap`, `debuff_swap_unhit`, `melee_off_hazards`, `spell_delay_ms`,
/// `peace_when_idle`, the `[sight]`, `[environment]`,
/// `[kite]`, `[summons]` and `[ammo]` tables, and
/// the `[[monster]]` rules (each with its `style`, `shapes` and `spells`, `expression`, `kite`,
/// `pet_damage`, `custom_debuffs` and `off_hand_item`).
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
        s.range = r.clamp(2.0, f64::from(MAX_RANGE)) as f32;
    }
    for (key, most, into) in [
        ("disengage", MAX_DISENGAGE, &mut s.disengage),
        ("ring_range", MAX_RANGE, &mut s.ring_range),
        ("blast_range", MAX_RANGE, &mut s.blast_range),
        ("wall_range", MAX_RANGE, &mut s.wall_range),
    ] {
        #[allow(clippy::cast_possible_truncation)]
        if let Some(m) = num(&doc, key).filter(|m| m.is_finite()) {
            *into = m.clamp(0.0, f64::from(most)) as f32;
        }
    }
    #[allow(clippy::cast_possible_truncation)]
    if let Some(m) = num(&doc, "approach").filter(|m| m.is_finite()) {
        s.approach = m.clamp(f64::from(APPROACH_RANGE.0), f64::from(APPROACH_RANGE.1)) as f32;
    }
    for (key, into) in [
        ("ring_targets", &mut s.ring_targets),
        ("blast_targets", &mut s.blast_targets),
        ("wall_targets", &mut s.wall_targets),
    ] {
        if let Some(n) = int(&doc, key) {
            *into = u32::try_from(n.clamp(1, 50)).unwrap_or(1);
        }
    }
    if let Some(h) = text_of(&doc, "height")
        .as_deref()
        .and_then(Height::from_key)
    {
        s.height = h;
    }
    let percent = |p: i64| u8::try_from(p.clamp(0, 100)).unwrap_or(100);
    let power_of = |k: &str| {
        int(&doc, k).map(|p| Power::At(percent(p))).or_else(|| {
            text_of(&doc, k)
                .filter(|w| w.trim().eq_ignore_ascii_case("auto"))
                .map(|_| Power::Auto)
        })
    };
    if let Some(p) = int(&doc, "power_percent") {
        s.power = percent(p);
    }
    match power_of("power") {
        Some(Power::At(p)) => {
            s.power = p;
            s.power_auto = false;
        }
        Some(Power::Auto) => s.power_auto = true,
        None => {}
    }
    s.missile_power = power_of("missile_power");
    s.missile_height = text_of(&doc, "missile_height")
        .as_deref()
        .and_then(Height::from_key);
    if let Some(b) = doc.get("use_recklessness").and_then(toml::Value::as_bool) {
        s.use_recklessness = b;
    }
    if let Some(p) = int(&doc, "variable_power_min") {
        s.varied_power.0 = percent(p);
    }
    if let Some(p) = int(&doc, "variable_power_max") {
        s.varied_power.1 = percent(p);
    }
    if let Some(b) = doc.get("dirty_fighting").and_then(toml::Value::as_bool) {
        s.dirty_fighting = b;
    }
    s.dirty_fighting_then = text_of(&doc, "dirty_fighting_then")
        .as_deref()
        .and_then(Height::from_key);
    s.weapon = text_of(&doc, "weapon").filter(|w| !w.trim().is_empty());
    s.weapons = strings(doc.get("weapons"));
    if let Some(b) = doc.get("unlisted_casters").and_then(toml::Value::as_bool) {
        s.unlisted_casters = b;
    }
    s.caster = text_of(&doc, "caster").filter(|w| !w.trim().is_empty());
    if let Some(b) = doc.get("selected_first").and_then(toml::Value::as_bool) {
        s.selected_first = b;
    }
    if let Some(b) = doc.get("debuff_all").and_then(toml::Value::as_bool) {
        s.debuff_all = b;
    }
    if let Some(b) = doc.get("debuffs_only").and_then(toml::Value::as_bool) {
        s.debuffs_only = b;
    }
    if let Some(b) = doc.get("vulned_first").and_then(toml::Value::as_bool) {
        s.vulned_first = b;
    }
    if let Some(b) = doc.get("target_lock").and_then(toml::Value::as_bool) {
        s.target_lock = b;
    }
    let mut problems = Vec::new();
    if let Some(o) = text_of(&doc, "dirty_fighting_order") {
        match power::height_order(&o) {
            Some(order) => s.dirty_fighting_order = order,
            None => problems.push(format!(
                "The Dirty Fighting order {o} is not one to three of H, M and L, each once."
            )),
        }
    }
    match text_of(&doc, "ranking") {
        None => {}
        Some(r) => match Ranking::from_key(&r) {
            Some(r) => s.ranking = r,
            None => problems.push(format!(
                "The ranking {r} is not nearest, weakest, farthest, least_turning or attacker."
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
    if let Some(levels) = super::spell_levels(&doc) {
        s.levels = levels;
    }
    if let Some(d) = int(&doc, "drain_under_percent") {
        #[allow(clippy::cast_precision_loss)]
        let f = d.clamp(0, 100) as f32 / 100.0;
        s.drain_under = f;
    }
    if let Some(k) = int(&doc, "keep_weapon_under_percent") {
        #[allow(clippy::cast_precision_loss)]
        let f = k.clamp(0, 100) as f32 / 100.0;
        s.keep_weapon_under = f;
    }
    if let Some(g) = int(&doc, "give_up_seconds") {
        // 0 never gives up; anything else is ten seconds at the least.
        let g = if g <= 0 { 0 } else { g.clamp(10, 600) };
        s.give_up = std::time::Duration::from_secs(u64::try_from(g).unwrap_or(60));
    }
    let whole = |k: &str, lo: i64, hi: i64| {
        int(&doc, k).map(|v| u32::try_from(v.clamp(lo, hi)).unwrap_or(0))
    };
    if let Some(n) = whole("tries", 1, 20) {
        s.tries = n;
    }
    if let Some(n) = whole("unreached_seconds", 5, 600) {
        s.leave_unreached = std::time::Duration::from_secs(n.into());
    }
    if let Some(n) = whole("attack_settle_ms", 500, 5000) {
        s.attack_settle = std::time::Duration::from_millis(n.into());
    }
    if let Some(n) = whole("swap_gain_percent", 0, 200) {
        s.swap_gain_percent = n;
    }
    if let Some(n) = whole("switch_wait_ms", 0, 3000) {
        s.switch_wait = std::time::Duration::from_millis(n.into());
    }
    if let Some(b) = doc.get("melee_off_hazards").and_then(toml::Value::as_bool) {
        s.melee_off_hazards = b;
    }
    if let Some(b) = doc.get("slayer_element").and_then(toml::Value::as_bool) {
        s.slayer_element = b;
    }
    if let Some(b) = doc.get("fast_swap").and_then(toml::Value::as_bool) {
        s.fast_swap = b;
    }
    if let Some(n) = whole("swaps_per_minute", 0, 30) {
        s.swaps_per_minute = n;
    }
    if let Some(b) = doc.get("debuff_swap").and_then(toml::Value::as_bool) {
        s.debuff_swap = b;
    }
    if let Some(b) = doc.get("debuff_swap_unhit").and_then(toml::Value::as_bool) {
        s.debuff_swap_unhit = b;
    }
    if let Some(n) = whole("spell_delay_ms", 0, 5000) {
        s.spell_delay = std::time::Duration::from_millis(n.into());
    }
    if let Some(b) = doc.get("peace_when_idle").and_then(toml::Value::as_bool) {
        s.peace_when_idle = b;
    }
    if let Some(t) = doc.get("sight").and_then(toml::Value::as_table) {
        let flag = |k: &str, d: bool| t.get(k).and_then(toml::Value::as_bool).unwrap_or(d);
        #[allow(clippy::cast_possible_truncation)]
        let speed = |k: &str, d: f32| {
            num(t, k).filter(|m| m.is_finite()).map_or(d, |m| {
                let (lo, hi) = pyreal_automation::SightRules::SPEEDS.into_inner();
                (m as f32).clamp(lo, hi)
            })
        };
        #[allow(clippy::cast_possible_truncation)]
        let metres = |k: &str, d: f32, within: std::ops::RangeInclusive<f32>| {
            num(t, k).filter(|m| m.is_finite()).map_or(d, |m| {
                let (lo, hi) = within.into_inner();
                (m as f32).clamp(lo, hi)
            })
        };
        let was = s.sight;
        s.sight = pyreal_automation::SightRules {
            on: flag("check", was.on),
            missile_arcs: flag("missile_arcs", was.missile_arcs),
            bow: speed("bow", was.bow),
            crossbow: speed("crossbow", was.crossbow),
            thrown: speed("thrown", was.thrown),
            arc_spell: speed("arc_spell", was.arc_spell),
            arrow_height: metres(
                "arrow_height",
                was.arrow_height,
                pyreal_automation::SightRules::HEIGHTS,
            ),
            spell_height: metres(
                "spell_height",
                was.spell_height,
                pyreal_automation::SightRules::HEIGHTS,
            ),
            arrow_length: metres(
                "arrow_length",
                was.arrow_length,
                pyreal_automation::SightRules::LENGTHS,
            ),
            spell_length: metres(
                "spell_length",
                was.spell_length,
                pyreal_automation::SightRules::LENGTHS,
            ),
            melee_through_walls: flag("melee_through_walls", was.melee_through_walls),
            log: flag("log", was.log),
        };
    }
    if let Some(t) = doc.get("environment").and_then(toml::Value::as_table) {
        use pyreal_automation::combat::{EnvResponse, EnvRules};
        let was = s.env;
        let response = |k: &str, d: EnvResponse| {
            t.get(k)
                .and_then(toml::Value::as_str)
                .and_then(EnvResponse::parse)
                .unwrap_or(d)
        };
        let whole = |k: &str, d: u32, (lo, hi): (u32, u32)| {
            int(t, k).map_or(d, |n| {
                u32::try_from(n.clamp(i64::from(lo), i64::from(hi))).unwrap_or(d)
            })
        };
        #[allow(clippy::cast_possible_truncation)]
        // LINT-OK: a few metres.
        let metres = |k: &str, d: f32| {
            num(t, k).filter(|m| m.is_finite()).map_or(d, |m| {
                (m as f32).clamp(EnvRules::METRES.0, EnvRules::METRES.1)
            })
        };
        let secs = |d: std::time::Duration| u32::try_from(d.as_secs()).unwrap_or(0);
        s.env = EnvRules {
            missile: response("missile", was.missile),
            magic: response("magic", was.magic),
            hits: whole("hits", was.hits, EnvRules::HITS),
            window: std::time::Duration::from_secs(u64::from(whole(
                "window_seconds",
                secs(was.window),
                EnvRules::WINDOW_SECS,
            ))),
            step: metres("step_metres", was.step),
            closest: metres("closest_metres", was.closest),
            skip: std::time::Duration::from_secs(u64::from(whole(
                "skip_seconds",
                secs(was.skip),
                EnvRules::SKIP_SECS,
            ))),
        };
    }
    if let Some(t) = doc.get("kite").and_then(toml::Value::as_table) {
        #[allow(clippy::cast_possible_truncation)]
        if let Some(m) = num(t, "metres").filter(|m| m.is_finite()) {
            s.kite_metres = m.clamp(
                f64::from(pyreal_automation::combat::kite::LEAST_PULL),
                100.0,
            ) as f32;
        }
        if let Some(b) = t.get("tag_first").and_then(toml::Value::as_bool) {
            s.kite_tag_first = b;
        }
    }
    // RynthAi's missile ammunition crafting and Make ammo when low.
    if let Some(t) = doc.get("ammo").and_then(toml::Value::as_table) {
        use pyreal_automation::combat::fletching::{MAX_BELOW, MAX_UP_TO};
        let a = &mut s.ammo;
        if let Some(b) = t.get("craft").and_then(toml::Value::as_bool) {
            a.craft = b;
        }
        if let Some(b) = t.get("when_low").and_then(toml::Value::as_bool) {
            a.when_low = b;
        }
        if let Some(k) = text_of(t, "kind") {
            a.kind = k.trim().to_owned();
        }
        if let Some(n) = int(t, "below") {
            a.below = u32::try_from(n.clamp(1, i64::from(MAX_BELOW))).unwrap_or(1);
        }
        if let Some(n) = int(t, "up_to") {
            a.up_to = u32::try_from(n.clamp(1, i64::from(MAX_UP_TO))).unwrap_or(1);
        }
    }
    if let Some(t) = doc.get("summons").and_then(toml::Value::as_table) {
        if let Some(b) = t.get("summon").and_then(toml::Value::as_bool) {
            s.summon = b;
        }
        #[allow(clippy::cast_possible_truncation)]
        if let Some(m) = num(t, "range").filter(|m| m.is_finite()) {
            s.pet_range = m.clamp(
                f64::from(*pyreal_automation::PET_RANGE.start()),
                f64::from(*pyreal_automation::PET_RANGE.end()),
            ) as f32;
        }
        if let Some(n) = int(t, "monsters") {
            let (low, high) = pyreal_automation::PET_MONSTERS.into_inner();
            s.pet_monsters = u32::try_from(n.clamp(i64::from(low), i64::from(high))).unwrap_or(1);
        }
        if let Some(b) = t.get("refill").and_then(toml::Value::as_bool) {
            s.pet_refill = b;
        }
        if let Some(n) = int(t, "refill_at") {
            s.pet_refill_at = u32::try_from(n.clamp(0, i64::from(PET_REFILL_AT_MOST))).unwrap_or(0);
        }
        match text_of(t, "element").as_deref().map(str::trim) {
            None | Some("" | "any" | "auto") => {}
            Some(e) => match DamageType::from_key(e) {
                Some(e) => s.pet_element = Some(e),
                None => problems.push(format!("The pet element {e} is no damage type.")),
            },
        }
        s.pets = strings(t.get("essences"))
            .into_iter()
            .filter(|n| !n.trim().is_empty())
            .collect();
        // RynthAi's Pets tab: the healing and cosmetic pets and the roles given essences.
        let c = &mut s.pet_care;
        let whole = |k: &str| int(t, k).and_then(|n| u32::try_from(n.max(0)).ok());
        for (key, into) in [
            ("healing", &mut c.heal),
            ("healing_dismiss", &mut c.heal_dismiss),
            ("cosmetic_out", &mut c.cosmetic_out),
        ] {
            if let Some(b) = t.get(key).and_then(toml::Value::as_bool) {
                *into = b;
            }
        }
        for (key, into) in [
            ("healing_below", &mut c.heal_below),
            ("healing_least", &mut c.heal_least),
            ("healing_again", &mut c.heal_again),
            ("healing_wait", &mut c.heal_wait),
            ("cosmetic_again", &mut c.cosmetic_again),
        ] {
            if let Some(n) = whole(key) {
                *into = n;
            }
        }
        if let Some(n) = text_of(t, "healing_pet") {
            c.heal_pet = n.trim().to_owned();
        }
        if let Some(n) = text_of(t, "cosmetic_pet") {
            c.cosmetic_pet = n.trim().to_owned();
        }
        if let Some(roles) = t.get("roles").and_then(toml::Value::as_table) {
            for (name, role) in roles {
                match role.as_str().and_then(pyreal_automation::PetRole::from_key) {
                    Some(r) if !name.trim().is_empty() => c.roles.push((name.trim().to_owned(), r)),
                    _ => problems.push(format!(
                        "The pet role of {name} is not combat, healing or cosmetic."
                    )),
                }
            }
        }
        c.bound();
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
        match text_of(t, "match").as_deref() {
            None | Some("name" | "") => {}
            Some("part") => r.part = true,
            Some(m) => problems.push(format!(
                "{} has an unknown match {m}: it is name or part.",
                r.title()
            )),
        }
        if let Some(p) = int(t, "priority") {
            r.priority = i32::try_from(p.clamp(-1, i64::from(TOP_PRIORITY))).unwrap_or(1);
        }
        if let Some(a) = t.get("attack").and_then(toml::Value::as_bool) {
            r.attack = a;
        }
        if let Some(a) = t.get("spells").and_then(toml::Value::as_bool) {
            r.spells = a;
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
        // Files saved before every rule named its shapes: one that names none keeps what it cast.
        if r.spells && !t.contains_key("shapes") {
            r.shapes = vec![Shape::Bolt, Shape::Ring];
            if s.blast_range > 0.0 {
                r.shapes.push(Shape::Blast);
            }
            r.shapes.push(Shape::Wall);
        }
        match text_of(t, "second_vulnerability") {
            None => {}
            Some(d) => match DamageType::from_key(&d) {
                Some(d) => r.second_vulnerability = Some(d),
                None => problems.push(format!(
                    "{} has an unknown second vulnerability {d}.",
                    r.title()
                )),
            },
        }
        match text_of(t, "off_hand") {
            None => {}
            Some(o) => match OffHand::from_key(&o) {
                Some(o) => r.off_hand = Some(o),
                None => problems.push(format!(
                    "{} has an unknown off hand {o}: it is auto, shield, weapon or none.",
                    r.title()
                )),
            },
        }
        r.off_hand_item = text_of(t, "off_hand_item").filter(|n| !n.trim().is_empty());
        r.expression = text_of(t, "expression").unwrap_or_default();
        match text_of(t, "kite").as_deref().map(str::trim) {
            None | Some("" | "default") => {}
            Some("pull" | "pull-away") => r.kite = Some(true),
            Some("off") => r.kite = Some(false),
            Some(k) => problems.push(format!(
                "{} has an unknown kite {k}: it is default, off or pull.",
                r.title()
            )),
        }
        match text_of(t, "pet_damage").as_deref().map(str::trim) {
            None | Some("" | "auto") => {}
            Some(d) => match DamageType::from_key(d) {
                Some(d) => r.pet_damage = Some(d),
                None => problems.push(format!("{} has an unknown pet damage {d}.", r.title())),
            },
        }
        r.custom_debuffs = strings(t.get("custom_debuffs"))
            .into_iter()
            .filter(|d| !d.trim().is_empty())
            .collect();
        r.height = text_of(t, "height").as_deref().and_then(Height::from_key);
        r.power = int(t, "power").and_then(|p| u8::try_from(p.clamp(0, 100)).ok());
        r.power_mode = text_of(t, "power_mode")
            .as_deref()
            .and_then(PowerMode::from_key)
            .unwrap_or_default();
        rules.push(r);
    }
    s.rules = MonsterRules::for_play(rules);
    let why = (!problems.is_empty()).then(|| format!("auto-combat.toml: {}", problems.join(" ")));
    (s, why)
}

/// Auto-Combat's settings by their keys in the character's file, one in a table of its own as
/// `summons.range`.
pub(super) fn by_key(s: &CombatSettings) -> BTreeMap<String, toml::Value> {
    let table: toml::Table = combat_toml(s).parse().unwrap_or_default();
    let mut out = BTreeMap::new();
    for (k, v) in table {
        match v {
            toml::Value::Table(t) => {
                out.extend(t.into_iter().map(|(own, v)| (format!("{k}.{own}"), v)));
            }
            v => {
                out.insert(k, v);
            }
        }
    }
    out
}

/// The table those keys make.
pub(super) fn of_keys(keys: BTreeMap<String, toml::Value>) -> toml::Table {
    let mut out = toml::Table::new();
    for (k, v) in keys {
        match k.split_once('.') {
            Some((table, own)) => {
                let t = out
                    .entry(table)
                    .or_insert_with(|| toml::Table::new().into());
                if let Some(t) = t.as_table_mut() {
                    t.insert(own.to_owned(), v);
                }
            }
            None => {
                out.insert(k, v);
            }
        }
    }
    out
}

/// `settings` written as `auto-combat.toml`, which [`combat_settings`] reads back the same.
#[must_use]
pub fn combat_toml(s: &CombatSettings) -> String {
    let mut doc = toml::Table::new();
    let num = |f: f32| toml::Value::Float((f64::from(f) * 100.0).round() / 100.0);
    doc.insert("range".into(), num(s.range));
    for (key, metres) in [
        ("disengage", s.disengage),
        ("ring_range", s.ring_range),
        ("blast_range", s.blast_range),
        ("wall_range", s.wall_range),
        ("approach", s.approach),
    ] {
        doc.insert(key.into(), num(metres));
    }
    for (key, n) in [
        ("ring_targets", s.ring_targets),
        ("blast_targets", s.blast_targets),
        ("wall_targets", s.wall_targets),
    ] {
        doc.insert(key.into(), i64::from(n).into());
    }
    doc.insert("height".into(), s.height.key().into());
    let power_value = |p: Power| -> toml::Value {
        match p {
            Power::Auto => "auto".into(),
            Power::At(p) => i64::from(p).into(),
        }
    };
    doc.insert("power".into(), power_value(s.fight_power(false)));
    // The percent chosen is kept while Auto Power is on.
    if s.power_auto {
        doc.insert("power_percent".into(), i64::from(s.power).into());
    }
    if let Some(p) = s.missile_power {
        doc.insert("missile_power".into(), power_value(p));
    }
    if let Some(h) = s.missile_height {
        doc.insert("missile_height".into(), h.key().into());
    }
    doc.insert("use_recklessness".into(), s.use_recklessness.into());
    doc.insert(
        "variable_power_min".into(),
        i64::from(s.varied_power.0).into(),
    );
    doc.insert(
        "variable_power_max".into(),
        i64::from(s.varied_power.1).into(),
    );
    doc.insert("dirty_fighting".into(), s.dirty_fighting.into());
    doc.insert(
        "dirty_fighting_order".into(),
        power::order_letters(&s.dirty_fighting_order).into(),
    );
    if let Some(h) = s.dirty_fighting_then {
        doc.insert("dirty_fighting_then".into(), h.key().into());
    }
    if let Some(w) = &s.weapon {
        doc.insert("weapon".into(), w.as_str().into());
    }
    if !s.weapons.is_empty() {
        doc.insert("weapons".into(), s.weapons.clone().into());
    }
    doc.insert("unlisted_casters".into(), s.unlisted_casters.into());
    if let Some(c) = &s.caster {
        doc.insert("caster".into(), c.as_str().into());
    }
    doc.insert("selected_first".into(), s.selected_first.into());
    doc.insert("off_hand".into(), s.off_hand.key().into());
    doc.insert("debuff_all".into(), s.debuff_all.into());
    doc.insert("debuffs_only".into(), s.debuffs_only.into());
    doc.insert("vulned_first".into(), s.vulned_first.into());
    doc.insert("ranking".into(), s.ranking.key().into());
    doc.insert("target_lock".into(), s.target_lock.into());
    doc.insert("spell_margin".into(), i64::from(s.spell_margin).into());
    doc.insert(
        "level_skills".into(),
        s.levels.0.map(i64::from).to_vec().into(),
    );
    doc.insert(
        "drain_under_percent".into(),
        i64::from(pyreal_primitives::num::to_i32(
            (s.drain_under * 100.0).round(),
        ))
        .into(),
    );
    doc.insert(
        "keep_weapon_under_percent".into(),
        i64::from(pyreal_primitives::num::to_i32(
            (s.keep_weapon_under * 100.0).round(),
        ))
        .into(),
    );
    doc.insert(
        "give_up_seconds".into(),
        i64::try_from(s.give_up.as_secs()).unwrap_or(60).into(),
    );
    doc.insert("tries".into(), i64::from(s.tries).into());
    doc.insert(
        "unreached_seconds".into(),
        i64::try_from(s.leave_unreached.as_secs())
            .unwrap_or(30)
            .into(),
    );
    doc.insert(
        "attack_settle_ms".into(),
        i64::try_from(s.attack_settle.as_millis())
            .unwrap_or(1500)
            .into(),
    );
    doc.insert(
        "swap_gain_percent".into(),
        i64::from(s.swap_gain_percent).into(),
    );
    doc.insert(
        "switch_wait_ms".into(),
        i64::try_from(s.switch_wait.as_millis())
            .unwrap_or(750)
            .into(),
    );
    doc.insert("slayer_element".into(), s.slayer_element.into());
    doc.insert("fast_swap".into(), s.fast_swap.into());
    doc.insert(
        "swaps_per_minute".into(),
        i64::from(s.swaps_per_minute).into(),
    );
    doc.insert("debuff_swap".into(), s.debuff_swap.into());
    doc.insert("debuff_swap_unhit".into(), s.debuff_swap_unhit.into());
    doc.insert("melee_off_hazards".into(), s.melee_off_hazards.into());
    doc.insert(
        "spell_delay_ms".into(),
        i64::try_from(s.spell_delay.as_millis())
            .unwrap_or(1500)
            .into(),
    );
    doc.insert("peace_when_idle".into(), s.peace_when_idle.into());
    let mut sight = toml::Table::new();
    sight.insert("check".into(), s.sight.on.into());
    sight.insert("missile_arcs".into(), s.sight.missile_arcs.into());
    sight.insert("bow".into(), num(s.sight.bow));
    sight.insert("crossbow".into(), num(s.sight.crossbow));
    sight.insert("thrown".into(), num(s.sight.thrown));
    sight.insert("arc_spell".into(), num(s.sight.arc_spell));
    sight.insert("arrow_height".into(), num(s.sight.arrow_height));
    sight.insert("spell_height".into(), num(s.sight.spell_height));
    sight.insert("arrow_length".into(), num(s.sight.arrow_length));
    sight.insert("spell_length".into(), num(s.sight.spell_length));
    sight.insert(
        "melee_through_walls".into(),
        s.sight.melee_through_walls.into(),
    );
    sight.insert("log".into(), s.sight.log.into());
    doc.insert("sight".into(), sight.into());
    let mut env = toml::Table::new();
    env.insert("missile".into(), s.env.missile.key().into());
    env.insert("magic".into(), s.env.magic.key().into());
    env.insert("hits".into(), i64::from(s.env.hits).into());
    let secs = |d: std::time::Duration| i64::try_from(d.as_secs()).unwrap_or(0);
    env.insert("window_seconds".into(), secs(s.env.window).into());
    env.insert("step_metres".into(), num(s.env.step));
    env.insert("closest_metres".into(), num(s.env.closest));
    env.insert("skip_seconds".into(), secs(s.env.skip).into());
    doc.insert("environment".into(), env.into());
    let mut kite = toml::Table::new();
    kite.insert("metres".into(), num(s.kite_metres));
    kite.insert("tag_first".into(), s.kite_tag_first.into());
    doc.insert("kite".into(), kite.into());
    let mut summons = toml::Table::new();
    summons.insert("summon".into(), s.summon.into());
    summons.insert("range".into(), num(s.pet_range));
    summons.insert("monsters".into(), i64::from(s.pet_monsters).into());
    summons.insert("refill".into(), s.pet_refill.into());
    summons.insert("refill_at".into(), i64::from(s.pet_refill_at).into());
    summons.insert(
        "element".into(),
        s.pet_element.map_or("any", DamageType::key).into(),
    );
    if !s.pets.is_empty() {
        summons.insert("essences".into(), s.pets.clone().into());
    }
    let c = &s.pet_care;
    summons.insert("healing".into(), c.heal.into());
    summons.insert("healing_pet".into(), c.heal_pet.as_str().into());
    summons.insert("healing_below".into(), i64::from(c.heal_below).into());
    summons.insert("healing_least".into(), i64::from(c.heal_least).into());
    summons.insert("healing_dismiss".into(), c.heal_dismiss.into());
    summons.insert("healing_again".into(), i64::from(c.heal_again).into());
    summons.insert("healing_wait".into(), i64::from(c.heal_wait).into());
    summons.insert("cosmetic_pet".into(), c.cosmetic_pet.as_str().into());
    summons.insert("cosmetic_out".into(), c.cosmetic_out.into());
    summons.insert("cosmetic_again".into(), i64::from(c.cosmetic_again).into());
    if !c.roles.is_empty() {
        let roles: toml::Table = c
            .roles
            .iter()
            .map(|(n, r)| (n.clone(), toml::Value::from(r.key())))
            .collect();
        summons.insert("roles".into(), roles.into());
    }
    doc.insert("summons".into(), summons.into());
    let a = &s.ammo;
    let mut ammo = toml::Table::new();
    ammo.insert("craft".into(), a.craft.into());
    ammo.insert("kind".into(), a.kind.as_str().into());
    ammo.insert("when_low".into(), a.when_low.into());
    ammo.insert("below".into(), i64::from(a.below).into());
    ammo.insert("up_to".into(), i64::from(a.up_to).into());
    doc.insert("ammo".into(), ammo.into());
    let rules: Vec<toml::Value> = s
        .rules
        .rules
        .iter()
        .map(|r| {
            let mut t = toml::Table::new();
            t.insert("name".into(), r.name.as_str().into());
            if r.part {
                t.insert("match".into(), "part".into());
            }
            if let Some(d) = r.second_vulnerability {
                t.insert("second_vulnerability".into(), d.key().into());
            }
            if let Some(o) = r.off_hand {
                t.insert("off_hand".into(), o.key().into());
            }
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
            if r.spells || !r.shapes.is_empty() {
                let sh: Vec<toml::Value> = r.shapes.iter().map(|s| s.key().into()).collect();
                t.insert("shapes".into(), sh.into());
            }
            if !r.spells {
                t.insert("spells".into(), false.into());
            }
            if let Some(h) = r.height {
                t.insert("height".into(), h.key().into());
            }
            if let Some(p) = r.power {
                t.insert("power".into(), i64::from(p).into());
            }
            if r.power_mode != PowerMode::Set {
                t.insert("power_mode".into(), r.power_mode.key().into());
            }
            if let Some(i) = &r.off_hand_item {
                t.insert("off_hand_item".into(), i.as_str().into());
            }
            if r.matches_by_expression() {
                t.insert("expression".into(), r.expression.as_str().into());
            }
            if let Some(k) = r.kite {
                t.insert("kite".into(), if k { "pull" } else { "off" }.into());
            }
            if let Some(d) = r.pet_damage {
                t.insert("pet_damage".into(), d.key().into());
            }
            if r.own_debuffs().next().is_some() {
                t.insert(
                    "custom_debuffs".into(),
                    r.own_debuffs()
                        .map(str::to_owned)
                        .collect::<Vec<_>>()
                        .into(),
                );
            }
            t.into()
        })
        .collect();
    doc.insert("monster".into(), rules.into());
    toml::to_string(&doc).unwrap_or_default()
}

/// The most charges Refill at or below takes, as RynthAi's.
pub const PET_REFILL_AT_MOST: u32 = 999;

/// A change from the Monsters window to the summoner's or the pull's settings.
#[derive(Debug, Clone, PartialEq)]
pub enum PetsAndKite {
    Summon(bool),
    /// Metres within which monsters are counted for a summon.
    PetRange(f32),
    /// How many monsters within it call for a pet.
    PetMonsters(u32),
    PetRefill(bool),
    /// Refill an essence between fights at or under this many charges; 0 only empty ones.
    PetRefillAt(u32),
    /// The element summoned for where a monster's rule names none; `None` lets the table choose.
    PetElement(Option<DamageType>),
    /// How far a monster is pulled, metres.
    KiteMetres(f32),
    KiteTagFirst(bool),
}

impl PetsAndKite {
    /// `s` with the change made, kept in bounds as the settings file keeps it.
    pub fn apply(&self, s: &mut CombatSettings) {
        match *self {
            Self::Summon(b) => s.summon = b,
            Self::PetRange(m) => {
                let r = pyreal_automation::PET_RANGE;
                s.pet_range = m.clamp(*r.start(), *r.end());
            }
            Self::PetMonsters(n) => {
                let r = pyreal_automation::PET_MONSTERS;
                s.pet_monsters = n.clamp(*r.start(), *r.end());
            }
            Self::PetRefill(b) => s.pet_refill = b,
            Self::PetRefillAt(n) => s.pet_refill_at = n.min(PET_REFILL_AT_MOST),
            Self::PetElement(e) => s.pet_element = e,
            Self::KiteMetres(m) => {
                s.kite_metres = m.clamp(pyreal_automation::combat::kite::LEAST_PULL, 100.0);
            }
            Self::KiteTagFirst(b) => s.kite_tag_first = b,
        }
    }
}

/// The regular expressions a monster rule's match expression tests with `#`, in the dialect
/// VTank metas are written in, without regard to case, as RynthAi's are; a pattern that does
/// not compile matches nothing.
#[must_use]
pub fn match_patterns() -> Arc<pyreal_automation::Pattern> {
    let cache = std::sync::Mutex::new(crate::pattern::Patterns::default());
    Arc::new(move |text: &str, pattern: &str| {
        let mut c = cache.lock().ok()?;
        c.get(pattern, true).ok().map(|re| re.is_match(text))
    })
}

/// The rules as the window shows them, with one rule changed or added.
#[must_use]
pub fn with_rule(rules: &MonsterRules, at: Option<usize>, rule: MonsterRule) -> MonsterRules {
    let mut list = rules.rules.clone();
    match at.filter(|i| *i < list.len()) {
        Some(i) => list[i] = rule,
        // A rule for a part of a name goes after the others, as the first that holds a name
        // decides; one monster's rule goes before the rule for anything else.
        None if rule.part => list.push(rule),
        None => {
            let at = list
                .iter()
                .position(MonsterRule::is_default)
                .unwrap_or(list.len());
            list.insert(at, rule);
        }
    }
    MonsterRules::for_play(list)
}

/// The use flag of something used from afar, as a door is that opens when used.
const USE_REMOTE: u32 = 0x0000_0020;

/// Whether a door of `useability` (its ItemUseable, int 16) opens only by its lever: the server
/// lets a door be used only when it may be used from afar. `None` where it has not said.
#[must_use]
pub fn lever_only(useability: Option<u32>) -> Option<bool> {
    useability.map(|u| u & USE_REMOTE == 0)
}

/// Whether a creature or a fixture is in a container, and so not in the world. A container of 0
/// is none, and one with a place in the world is in it whatever container is on record: the record
/// can be left over from before, and a monster passed over for it goes on hitting.
fn held(container: Option<pyreal_primitives::ObjectId>, placed: bool) -> bool {
    !placed && container.is_some_and(|c| c.0 != 0)
}

/// The doors, levers and portals within [`FIXTURE_RANGE`] of `here`, nearest first, and the
/// doors out to `reach` past that, so a monster behind a closed one can be passed over.
fn fixtures(frame: &HookFrame<'_>, here: &pyreal_primitives::Position, reach: f32) -> Vec<Fixture> {
    let world = frame.world;
    let mut out = Vec::new();
    for (id, w) in world.tables.weenies.iter() {
        if held(w.pwd.container_id, frame.places.object(id).is_some()) {
            continue;
        }
        let kind = match crate::reads::class_of(w).1 {
            "Door" => FixtureKind::Door {
                open: crate::reads::open(frame, id) == Some(true),
            },
            "Portal" => FixtureKind::Portal,
            _ if w.pwd.name.contains("Lever") => FixtureKind::Lever,
            _ => continue,
        };
        let Some(at) = frame.places.object(id) else {
            continue;
        };
        let distance = pyreal_primitives::position::distance(here, &at);
        let range = match kind {
            FixtureKind::Door { .. } => FIXTURE_RANGE.max(reach + 1.6),
            _ => FIXTURE_RANGE,
        };
        if distance > range {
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

/// Where every portal the client knows of stands.
fn portals(frame: &HookFrame<'_>) -> Vec<pyreal_automation::Place> {
    let world = frame.world;
    world
        .tables
        .weenies
        .iter()
        .filter(|(_, w)| crate::reads::class_of(w).1 == "Portal")
        .filter_map(|(id, _)| frame.places.object(id).map(|at| place_of(&at)))
        .collect()
}

/// The objects within [`FIXTURE_RANGE`] whose whole name is one of `names`, for Use When Passing.
/// Indoors, within `reach` metres, the line to each is looked at, walls only: the object itself
/// and creatures never block it (`UseWhenPassingInSight`).
fn listed(
    frame: &HookFrame<'_>,
    here: &pyreal_primitives::Position,
    names: &[String],
    reach: f32,
) -> Vec<pyreal_automation::combat::Listed> {
    use pyreal_automation::hunt::use_passing::is_listed;
    if names.is_empty() {
        return Vec::new();
    }
    let world = frame.world;
    let mut out = Vec::new();
    for (id, w) in world.tables.weenies.iter() {
        if Some(id) == world.player
            || held(w.pwd.container_id, frame.places.object(id).is_some())
            || !is_listed(&w.pwd.name, names)
        {
            continue;
        }
        let Some(at) = frame.places.object(id) else {
            continue;
        };
        let distance = pyreal_primitives::position::distance(here, &at);
        if distance > FIXTURE_RANGE {
            continue;
        }
        let in_sight = (at.cell.0 & 0xFFFF >= 0x0100 && distance <= reach + 1.0)
            .then(|| {
                let eye = |p| crate::places::raised(p, crate::places::SIGHT_HEIGHT);
                let ask = pyreal_client_runtime::frame_hook::SightAsk {
                    margin: 0.0,
                    creatures: false,
                    except: vec![id],
                };
                frame
                    .places
                    .sight_detail(&eye(here), &eye(&at), &ask)
                    .map(|s| s.clear)
            })
            .flatten();
        out.push(pyreal_automation::combat::Listed {
            id: id.0,
            name: w.pwd.name.clone(),
            place: place_of(&at),
            in_sight,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An arc that would hit something is told at once, and told clear only at the second clear
    /// look in a row, or at the first once the caster has moved.
    #[test]
    fn a_walled_arc_is_told_clear_at_the_second_clear_look_or_once_the_caster_moves() {
        let place = |x: f32| {
            let origin = pyreal_primitives::Vec3::new(x, 0.0, 0.0);
            let frame = pyreal_primitives::Frame::new(origin, pyreal_primitives::Quat::IDENTITY);
            Position::new(pyreal_primitives::CellId(0x5B48_0100), frame)
        };
        let told = |looks: &[(bool, f32)]| {
            let mut was = None;
            let mut told = Vec::new();
            for &(lob, x) in looks {
                let look = Look {
                    clear: true,
                    lob: Some(lob),
                    at: 0.0,
                    opening: false,
                    ends: (place(x), place(20.0)),
                }
                .after(was);
                told.push(look.lob == Some(true));
                was = Some(look);
            }
            told
        };
        let still = [true, false, true, false, true, true, true].map(|lob| (lob, 0.0));
        let expected = [true, false, false, false, false, true, true];
        assert_eq!(told(&still), expected);
        assert_eq!(told(&[(false, 0.0), (true, 1.0)]), [false, true]);
    }

    /// Only the player's own selection reaches the fight as "the monster I select": Auto
    /// Target's and a plugin's or automation's do not.
    #[test]
    fn an_automatic_selection_is_not_the_player_s() {
        #[derive(Debug)]
        struct NoView;
        impl pyreal_client_contract::GameView for NoView {}
        let table = pyreal_client_model::cmd::CommandInterp::new();
        let mut world = pyreal_client_model::World::new();
        world.selected = Some(pyreal_primitives::ObjectId(7));
        for (automatic, fought) in [(false, Some(7)), (true, None)] {
            world.selection_automatic = automatic;
            let frame = HookFrame::new(&NoView, &world, &table, 0.0, 0.0, &[], &[]);
            assert_eq!(Fighting::default().build(&frame).selected, fought);
        }
    }

    /// With DreamWeave's feed a monster's health is what the feed has now, over what was last said
    /// of it when it was the selection; the selection's own answer and a death seen come first.
    #[test]
    fn a_monster_s_health_comes_from_dreamweave_s_feed_while_the_server_sends_it() {
        let (one, two) = (ObjectId(7), ObjectId(8));
        // An update of `kind`: the first monster at `percent`.
        let update = |kind: u8, percent: u8| {
            let mut b = vec![1, 0, 0, 0, kind, 0, 0, 0, 1, 0, 0, 0];
            b.extend(one.0.to_le_bytes());
            b.push(percent);
            b
        };
        let assessed = CreatureAppraisalProfile {
            health: 90,
            max_health: 100,
            ..CreatureAppraisalProfile::default()
        };
        let mut world = pyreal_client_model::World::new();
        let mut fighting = Fighting::default();
        // No feed: what the events last said, else the appraisal.
        let said = |id, fraction| [CombatEvent::Health { id, fraction }];
        fighting.note(&said(7, 0.8), 0.0);
        assert_eq!(fighting.health_of(&world, one, Some(&assessed)), Some(0.8));
        assert_eq!(fighting.health_of(&world, two, Some(&assessed)), Some(0.9));
        assert_eq!(fighting.health_of(&world, two, None), None);
        // The feed: its share, and full for one it never named.
        let feed = &mut world.server_feed.healths;
        assert!(feed.receive_dreamweave(&update(0, 30)));
        assert_eq!(fighting.health_of(&world, one, Some(&assessed)), Some(0.3));
        assert_eq!(fighting.health_of(&world, two, Some(&assessed)), Some(1.0));
        // The selection's own answer, once it came.
        world.selected = Some(one);
        assert_eq!(fighting.health_of(&world, one, None), Some(0.3));
        world.update_object_health(one, 0.296);
        assert_eq!(fighting.health_of(&world, one, None), Some(0.296));
        assert_eq!(fighting.health_of(&world, two, None), Some(1.0));
        // At 0 percent it is not dead until it is seen to die, and then it is, whatever is sent.
        world.selected = None;
        let feed = &mut world.server_feed.healths;
        assert!(feed.receive_dreamweave(&update(1, 0)));
        assert_eq!(
            fighting.health_of(&world, one, None),
            Some(LAST_OF_ITS_HEALTH)
        );
        fighting.note(&said(7, 0.0), 1.0);
        assert_eq!(fighting.health_of(&world, one, None), Some(0.0));
        let feed = &mut world.server_feed.healths;
        assert!(feed.receive_dreamweave(&update(1, 100)));
        assert_eq!(fighting.health_of(&world, one, None), Some(0.0));
        // Turned off, it is as without it.
        let feed = &mut world.server_feed.healths;
        assert!(feed.receive_dreamweave(&update(2, 0)));
        assert_eq!(fighting.health_of(&world, two, Some(&assessed)), Some(0.9));
    }

    #[test]
    fn an_area_hunt_looks_as_far_as_its_hunt_range() {
        use super::{look_for, HUNT_LOOK, LOOK_RANGE};
        let near = |a: f32, b: f32| (a - b).abs() < f32::EPSILON;
        assert!(near(look_for(None), LOOK_RANGE));
        assert!(near(look_for(Some(60)), HUNT_LOOK));
        assert!(look_for(Some(2000)) >= 2000.0);
    }

    /// Vulned Monsters First reads a vulnerability's or Imperil's effect landing on a monster,
    /// for four minutes from the last of them, and no other effect.
    #[test]
    fn a_monster_a_vulnerability_landed_on_counts_as_vulned_for_four_minutes() {
        use pyreal_primitives::ObjectId;
        #[derive(Debug)]
        struct NoView;
        impl pyreal_client_contract::GameView for NoView {}
        let table = pyreal_client_model::cmd::CommandInterp::new();
        let mut world = pyreal_client_model::World::new();
        world.player = Some(ObjectId(1));
        let mut fighting = Fighting::default();
        let mut vulned = |effects: &[(ObjectId, i32)], now: f64| {
            fighting.note_effects(effects, now);
            let frame = HookFrame::new(&NoView, &world, &table, now, now, &[], &[]);
            fighting
                .build(&frame)
                .vulned
                .into_iter()
                .collect::<Vec<_>>()
        };
        let (fire, heal) = (44, 31);
        assert_eq!(
            vulned(&[(ObjectId(7), fire), (ObjectId(8), heal)], 10.0),
            [7]
        );
        assert_eq!(vulned(&[(ObjectId(9), fire)], 200.0), [7, 9]);
        assert_eq!(vulned(&[], 251.0), [9]);
    }

    /// Someone else's pet is no monster to fight, as RynthAi's IsPlayerOrPet has it, and it is
    /// none of the character's own pets either.
    #[test]
    fn another_player_s_pet_is_not_fought() {
        use pyreal_primitives::{CellId, Frame, ObjectId, Position};
        #[derive(Debug)]
        struct NoView;
        impl pyreal_client_contract::GameView for NoView {}
        struct Here;
        impl pyreal_client_runtime::frame_hook::Places for Here {
            fn player(&self) -> Option<Position> {
                Some(Position::new(CellId(0x5D45_0231), Frame::default()))
            }
            fn object(&self, _: ObjectId) -> Option<Position> {
                Some(Position::new(CellId(0x5D45_0231), Frame::default()))
            }
            fn autorun(&self) -> bool {
                false
            }
        }
        const ME: ObjectId = ObjectId(1);
        let mut world = pyreal_client_model::World::new();
        world.player = Some(ME);
        for (id, name, owner) in [
            (10, "Plated Tusker", None),
            (11, "Vessa's Elemental", Some(ObjectId(2))),
            (12, "Elemental", Some(ME)),
            (13, "Rampager", Some(ObjectId(0))),
        ] {
            let mut w = pyreal_client_model::weenie::Weenie::new(ObjectId(id));
            w.pwd.name = name.into();
            w.pwd.obj_type = item_type::CREATURE;
            w.pwd.bitfield = bitfield::ATTACKABLE;
            w.pwd.pet_owner = owner;
            world.tables.weenies.insert(ObjectId(id), w);
        }
        let table = pyreal_client_model::cmd::CommandInterp::new();
        let frame = HookFrame::new(&NoView, &world, &table, 0.0, 0.0, &[], &[]).with_places(&Here);
        let field = Fighting::default().build(&frame);
        let ids = |m: &[Monster]| m.iter().map(|m| m.id).collect::<Vec<_>>();
        assert_eq!(ids(&field.monsters), [10, 13]);
        assert_eq!(
            field.pets_out.iter().map(|p| p.id).collect::<Vec<_>>(),
            [12]
        );
    }

    /// A shot goes out on a look of this build at the monster fought; the others keep theirs.
    #[test]
    fn the_monster_fought_has_its_sight_looked_at_in_every_build() {
        use pyreal_primitives::{CellId, Frame, ObjectId, Position};
        #[derive(Debug)]
        struct NoView;
        impl pyreal_client_contract::GameView for NoView {}
        struct Wall(bool);
        impl pyreal_client_runtime::frame_hook::Places for Wall {
            fn player(&self) -> Option<Position> {
                Some(Position::new(CellId(0x5D45_0231), Frame::default()))
            }
            fn object(&self, _: ObjectId) -> Option<Position> {
                self.player()
            }
            fn autorun(&self) -> bool {
                false
            }
            fn sight(&self, _: &Position, _: &Position) -> Option<bool> {
                Some(!self.0)
            }
        }
        let mut world = pyreal_client_model::World::new();
        world.player = Some(ObjectId(1));
        for id in 10..30 {
            let mut w = pyreal_client_model::weenie::Weenie::new(ObjectId(id));
            w.pwd.name = "Drudge Skulker".into();
            w.pwd.obj_type = item_type::CREATURE;
            w.pwd.bitfield = bitfield::ATTACKABLE;
            world.tables.weenies.insert(ObjectId(id), w);
        }
        let table = pyreal_client_model::cmd::CommandInterp::new();
        let mut fighting = Fighting::default();
        fighting.set_sight_rules(pyreal_automation::SightRules {
            melee_through_walls: false,
            ..Default::default()
        });
        let mut hidden = |wall: bool, now: f64, watched: [Option<u32>; 2]| {
            let places = Wall(wall);
            let frame = HookFrame::new(&NoView, &world, &table, now, now, &[], &[]);
            fighting.watch(watched);
            let field = fighting.build(&frame.with_places(&places));
            let hidden = |m: &&Monster| m.in_sight == Some(false);
            let hidden = field.monsters.iter().filter(hidden);
            hidden.map(|m| m.id).collect::<Vec<_>>()
        };
        for k in 0..4 {
            assert_eq!(hidden(false, f64::from(k) * 0.1, [None; 2]), [0_u32; 0]);
        }
        assert_eq!(hidden(true, 0.6, [Some(25), None]), [25]);
    }

    /// The field holds where the server last said the monster fought and the character are.
    #[test]
    fn the_field_tells_where_the_server_last_had_the_monster_fought() {
        use pyreal_primitives::{CellId, Frame, ObjectId, Position};
        #[derive(Debug)]
        struct NoView;
        impl pyreal_client_contract::GameView for NoView {}
        struct Told;
        impl pyreal_client_runtime::frame_hook::Places for Told {
            fn player(&self) -> Option<Position> {
                Some(Position::new(CellId(0x5D45_0231), Frame::default()))
            }
            fn object(&self, _: ObjectId) -> Option<Position> {
                self.player()
            }
            fn told(&self, id: ObjectId) -> Option<Position> {
                Some(Position::new(CellId(0x5D45_0200 + id.0), Frame::default()))
            }
            fn autorun(&self) -> bool {
                false
            }
        }
        let mut world = pyreal_client_model::World::new();
        world.player = Some(ObjectId(1));
        let table = pyreal_client_model::cmd::CommandInterp::new();
        let frame = HookFrame::new(&NoView, &world, &table, 0.0, 0.0, &[], &[]).with_places(&Told);
        let mut fighting = Fighting::default();
        fighting.watch([Some(25), None]);
        let field = fighting.build(&frame);
        let cells: Vec<_> = field.told.iter().map(|(id, p)| (*id, p.cell)).collect();
        assert_eq!(cells, [(25, 0x5D45_0219)]);
        assert_eq!(field.told_here.map(|p| p.cell), Some(0x5D45_0201));
    }

    #[test]
    fn a_creature_with_a_place_in_the_world_is_not_in_a_container() {
        use pyreal_primitives::ObjectId;
        assert!(!super::held(None, true));
        assert!(!super::held(Some(ObjectId(0)), false));
        assert!(!super::held(Some(ObjectId(9)), true));
        assert!(super::held(Some(ObjectId(9)), false));
    }

    #[test]
    fn the_los_log_says_what_stands_in_the_way_of_each_aim() {
        use super::{blocked_line, Aim, Flight};
        let bow = Aim::Missile(
            Flight::Missile {
                speed: 25.0,
                room: 0.5,
            },
            false,
        );
        assert_eq!(
            blocked_line(bow, Some(true), false, None).as_deref(),
            Some(
                "the straight line is clear, but a missile at 25 m a second rises into a \
                 ceiling or an object, or falls short."
            )
        );
        assert_eq!(
            blocked_line(bow, Some(false), false, None).as_deref(),
            Some("a wall or an object stands in the straight line.")
        );
        assert_eq!(blocked_line(bow, Some(true), true, None), None);
        assert!(blocked_line(Aim::Arcs, Some(true), true, Some(false))
            .is_some_and(|l| l.contains("arc spell")));
        assert_eq!(blocked_line(Aim::Arcs, Some(true), true, Some(true)), None);
        assert_eq!(
            blocked_line(Aim::Hand, Some(false), false, None),
            None,
            "melee is not logged"
        );
    }

    #[test]
    fn arc_lengths_hold_without_a_look_for_walls() {
        let rules = pyreal_automation::SightRules {
            on: false,
            spell_length: 20.0,
            ..Default::default()
        };
        let at = |id, distance| Monster {
            id,
            name: "Drudge".to_owned(),
            distance,
            health: None,
            max_health: None,
            place: None,
            wcid: None,
            species: None,
            in_sight: None,
            lob: None,
        };
        let mut monsters = vec![at(1, 30.0), at(2, 10.0)];
        arc_limits(Aim::Arcs, &rules, &mut monsters);
        assert_eq!(monsters[0].lob, Some(false));
        assert_eq!(monsters[1].lob, None);
    }

    /// A monster at arm's length behind a corner is fought where it stands, not walked round
    /// to; one farther off, or across a building's outer wall, stays out of sight.
    #[test]
    fn melee_reaches_through_a_wall_within_four_metres_but_not_out_of_a_building() {
        use pyreal_primitives::CellId;
        let at = |id, distance, in_sight| Monster {
            id,
            name: "Olthoi Slayer".to_owned(),
            distance,
            health: None,
            max_health: None,
            place: None,
            wcid: None,
            species: None,
            in_sight,
            lob: None,
        };
        let dungeon = CellId(0x02E7_0136);
        let outside = CellId(0xA9B4_0031);
        let mut monsters = vec![
            at(1, 2.0, Some(false)),
            at(2, 6.0, Some(false)),
            at(3, 3.0, Some(false)),
            at(4, 1.0, None),
        ];
        let cell_of = |id: u32| Some(if id == 3 { outside } else { dungeon });
        let through = melee_through_walls(dungeon, &cell_of, &mut monsters);
        assert_eq!(through, [1].into());
        let seen: Vec<_> = monsters.iter().map(|m| m.in_sight).collect();
        assert_eq!(seen, [Some(true), Some(false), Some(false), None]);
    }

    #[derive(Debug)]
    struct Blind;
    impl pyreal_client_contract::GameView for Blind {}

    /// A corner for the sight tests: the character, a monster 10 m east of it, and the end of a
    /// wall 0.2 m north of the line between them, which the middle line passes and the body's
    /// north side line meets.
    struct Corner {
        here: pyreal_primitives::CellId,
        there: pyreal_primitives::CellId,
        /// Whether the wall stands.
        wall: std::cell::Cell<bool>,
        /// Whether something on the floor stops the line under the middle one.
        low: std::cell::Cell<bool>,
        /// Whether a line north of the middle one has no answer.
        mute: std::cell::Cell<bool>,
        /// The flights asked after.
        flights: std::cell::Cell<u32>,
        /// The two bodies' heights, where the client holds them.
        tall: Option<(f32, f32)>,
        /// How high the lines asked after start and end.
        lines: std::cell::RefCell<Vec<(f32, f32)>>,
        /// The missiles asked after, and whether they land.
        shots: std::cell::RefCell<Vec<MissileShot>>,
        lands: std::cell::Cell<bool>,
    }

    impl Corner {
        const MONSTER: u32 = 10;
        const WALL: u32 = 11;

        fn new(here: u32, there: u32) -> Self {
            Self {
                here: pyreal_primitives::CellId(here),
                there: pyreal_primitives::CellId(there),
                wall: std::cell::Cell::new(true),
                low: std::cell::Cell::new(false),
                mute: std::cell::Cell::new(false),
                flights: std::cell::Cell::new(0),
                tall: None,
                lines: std::cell::RefCell::default(),
                shots: std::cell::RefCell::default(),
                lands: std::cell::Cell::new(true),
            }
        }

        /// The character in one room of a dungeon and the monster in the next.
        fn dungeon() -> Self {
            Self::new(0x02E7_0136, 0x02E7_0137)
        }

        fn at(cell: pyreal_primitives::CellId, x: f32) -> pyreal_primitives::Position {
            use pyreal_primitives::{Frame, Position, Quat, Vec3};
            Position::new(cell, Frame::new(Vec3::new(x, 10.0, 0.0), Quat::IDENTITY))
        }
    }

    impl pyreal_client_runtime::frame_hook::Places for Corner {
        fn player(&self) -> Option<pyreal_primitives::Position> {
            Some(Self::at(self.here, 10.0))
        }
        fn object(&self, id: ObjectId) -> Option<pyreal_primitives::Position> {
            match id.0 {
                Self::MONSTER => Some(Self::at(self.there, 20.0)),
                Self::WALL => Some(Self::at(self.there, 15.0)),
                _ => None,
            }
        }
        fn autorun(&self) -> bool {
            false
        }
        fn sight(
            &self,
            from: &pyreal_primitives::Position,
            to: &pyreal_primitives::Position,
        ) -> Option<bool> {
            let (y, z) = (from.frame.origin.y, from.frame.origin.z);
            self.lines.borrow_mut().push((z, to.frame.origin.z));
            if self.mute.get() && y > 10.1 {
                return None;
            }
            Some(!(self.wall.get() && y >= 10.2) && !(self.low.get() && z < 0.9))
        }
        fn flies(
            &self,
            _from: &pyreal_primitives::Position,
            _to: &pyreal_primitives::Position,
            _flight: Flight,
        ) -> Option<bool> {
            self.flights.set(self.flights.get() + 1);
            Some(true)
        }
        fn sight_past(
            &self,
            _from: &pyreal_primitives::Position,
            _to: &pyreal_primitives::Position,
            solid: &[ObjectId],
        ) -> Option<bool> {
            Some(!solid.contains(&ObjectId(Self::WALL)))
        }
        fn heights(&self, _target: ObjectId) -> Option<(f32, f32)> {
            self.tall
        }
        fn missile_lands(
            &self,
            _from: &pyreal_primitives::Position,
            _to: &pyreal_primitives::Position,
            _target: ObjectId,
            shot: MissileShot,
        ) -> Option<bool> {
            self.tall?;
            self.shots.borrow_mut().push(shot);
            Some(self.lands.get())
        }
    }

    /// The corner's world: the character, the monster, and an item of type `wield` in hand.
    fn corner_world(wield: Option<u32>) -> pyreal_client_model::World {
        const ME: ObjectId = ObjectId(1);
        let mut world = pyreal_client_model::World::new();
        world.player = Some(ME);
        let mut m = pyreal_client_model::weenie::Weenie::new(ObjectId(Corner::MONSTER));
        m.pwd.name = "Olthoi Slayer".into();
        m.pwd.obj_type = item_type::CREATURE;
        m.pwd.bitfield = bitfield::ATTACKABLE;
        world.tables.weenies.insert(ObjectId(Corner::MONSTER), m);
        if let Some(kind) = wield {
            let mut w = pyreal_client_model::weenie::Weenie::new(ObjectId(20));
            w.pwd.name = "In Hand".into();
            w.pwd.obj_type = kind;
            w.pwd.wielder_id = Some(ME);
            world.tables.weenies.insert(ObjectId(20), w);
        }
        world
    }

    /// The item in hand appraised, with `max_velocity` told of it.
    fn appraise(world: &mut pyreal_client_model::World, max_velocity: f64) {
        let profile = pyreal_protocol::types::WeaponProfile {
            max_velocity,
            ..Default::default()
        };
        let told = pyreal_protocol::types::AppraisalProfile {
            weapon_profile: Some(profile),
            ..Default::default()
        };
        world.appraisal.set(ObjectId(20), told);
    }

    /// Whether the corner's monster is in sight at a look at `now`.
    fn corner_look(
        fighting: &mut Fighting,
        world: &pyreal_client_model::World,
        corner: &Corner,
        now: f64,
    ) -> Option<bool> {
        let table = pyreal_client_model::cmd::CommandInterp::new();
        let frame = HookFrame::new(&Blind, world, &table, now, now, &[], &[]).with_places(corner);
        let field = fighting.build(&frame);
        field
            .monster(Corner::MONSTER)
            .expect("the monster")
            .in_sight
    }

    /// In a dungeon a spell is judged by the body's outline, as RynthAi's five rays: a corner
    /// the middle line passes stops it, at the first line that meets it.
    #[test]
    fn a_caster_in_a_dungeon_is_blocked_by_a_corner_the_middle_line_passes() {
        let (corner, world) = (Corner::dungeon(), corner_world(Some(item_type::CASTER)));
        let mut fighting = Fighting::default();
        assert_eq!(
            corner_look(&mut fighting, &world, &corner, 0.0),
            Some(false)
        );
        assert_eq!(fighting.sweeps, 2, "the middle line, then the north one");
        // Without the wall all five lines are swept, and all are clear.
        corner.wall.set(false);
        let mut fighting = Fighting::default();
        assert_eq!(corner_look(&mut fighting, &world, &corner, 0.0), Some(true));
        assert_eq!(fighting.sweeps, 5);
    }

    #[test]
    fn a_missile_weapon_in_a_dungeon_is_blocked_by_a_corner_the_middle_line_passes() {
        let corner = Corner::dungeon();
        let world = corner_world(Some(item_type::MISSILE_WEAPON));
        let mut fighting = Fighting::default();
        assert_eq!(
            corner_look(&mut fighting, &world, &corner, 0.0),
            Some(false)
        );
        assert_eq!((fighting.sweeps, corner.flights.get()), (2, 0));
        // Its rise is looked at once the five lines are clear.
        corner.wall.set(false);
        let mut fighting = Fighting::default();
        assert_eq!(corner_look(&mut fighting, &world, &corner, 0.0), Some(true));
        assert_eq!((fighting.sweeps, corner.flights.get()), (6, 1));
    }

    /// Each kind of attack is looked along from where the server has it leave to where it lands:
    /// a bolt at two thirds of each body, a missile from high on the shooter to where it is aimed,
    /// melee a metre up.
    #[test]
    fn an_attack_is_judged_at_the_bodies_own_heights() {
        let look = |wield, aimed: Option<f32>| {
            let mut corner = Corner::dungeon();
            corner.wall.set(false);
            corner.tall = Some((2.0, 0.6));
            let mut fighting = Fighting::default();
            fighting.aim_missiles(aimed.map(|a| (Corner::MONSTER, a)).into_iter().collect());
            let world = corner_world(Some(wield));
            assert_eq!(corner_look(&mut fighting, &world, &corner, 0.0), Some(true));
            let shots = corner.shots.take();
            (corner.lines.take(), shots)
        };
        let near = |(a, b): (f32, f32), (x, y): (f32, f32)| {
            assert!((a - x).abs() < 1e-3 && (b - y).abs() < 1e-3, "{a} to {b}");
        };
        let (lines, shots) = look(item_type::CASTER, None);
        near(lines[0], (4.0 / 3.0, 0.4));
        assert!(shots.is_empty());
        // The lines above and under it keep to the shot's own size, off the floor.
        assert!(lines.iter().all(|l| l.1 > 0.29), "{lines:?}");
        let (lines, shots) = look(item_type::MISSILE_WEAPON, None);
        near(lines[0], (1.6908, 0.3));
        near((shots[0].aim, shots[0].speed), (0.5, 25.0));
        let (lines, shots) = look(item_type::MISSILE_WEAPON, Some(1.0));
        near(lines[0], (1.6908, 0.6));
        near((shots[0].aim, shots[0].room), (1.0, 0.5));
        near(look(item_type::MELEE_WEAPON, None).0[0], (1.0, 1.0));
    }

    /// Outdoors the path a missile flies is all that counts once the bodies' heights and the
    /// weapon's speed are known: over a low wall it lands, and into a hill it does not. Until the
    /// weapon is appraised, the straight line decides too.
    #[test]
    fn outdoors_a_missile_is_judged_by_the_path_it_flies_alone() {
        let look = |appraised: bool, lands: bool| {
            let mut corner = Corner::new(0xA9B4_0031, 0xA9B4_0032);
            corner.low.set(true);
            corner.tall = Some((1.0, 1.0));
            corner.lands.set(lands);
            let mut world = corner_world(Some(item_type::MISSILE_WEAPON));
            if appraised {
                appraise(&mut world, 27.3);
            }
            let seen = corner_look(&mut Fighting::default(), &world, &corner, 0.0);
            (seen, corner.lines.take().len(), corner.shots.take())
        };
        let (seen, lines, shots) = look(true, true);
        assert_eq!((seen, lines), (Some(true), 0));
        assert!(shots.len() == 1 && shots[0].room.abs() < 1e-6, "{shots:?}");
        assert_eq!(look(true, false).0, Some(false));
        assert_eq!(look(false, true).0, Some(false));
    }

    /// A wall that is a creature, as the Drudge Fort's are, stops a swing at a monster behind it
    /// and none at the wall itself. Shots pass every creature but their target.
    #[test]
    fn a_wall_that_is_a_monster_stops_melee_at_what_is_behind_it() {
        let look = |wield, wcid, cell| {
            let corner = Corner::new(cell, cell);
            corner.wall.set(false);
            let mut world = corner_world(wield);
            let id = ObjectId(Corner::WALL);
            let mut w = pyreal_client_model::weenie::Weenie::new(id);
            w.pwd.name = "Wall".into();
            w.pwd.wcid = wcid;
            w.pwd.obj_type = item_type::CREATURE;
            w.pwd.bitfield = bitfield::ATTACKABLE;
            world.tables.weenies.insert(id, w);
            let table = pyreal_client_model::cmd::CommandInterp::new();
            let frame =
                HookFrame::new(&Blind, &world, &table, 0.0, 0.0, &[], &[]).with_places(&corner);
            let field = Fighting::default().build(&frame);
            let seen = |id| field.monster(id).expect("a monster").in_sight;
            (seen(Corner::MONSTER), seen(Corner::WALL))
        };
        let (fort, melee) = (0xA9B4_0031, Some(item_type::MELEE_WEAPON));
        assert_eq!(look(melee, 35583, fort), (Some(false), Some(true)));
        assert_eq!(look(None, 35583, fort).0, Some(false));
        let bow = Some(item_type::MISSILE_WEAPON);
        assert_eq!(look(bow, 35583, fort).0, Some(true));
        // Another creature of the name, and one in a dungeon.
        assert_eq!(look(melee, 1234, fort).0, Some(true));
        assert_eq!(look(melee, 35583, 0x00D7_0136).0, Some(true));
    }

    /// A missile flies at its weapon's own speed once the weapon is appraised, as the server
    /// launches it, and at the speed set for its kind until then.
    #[test]
    fn a_missile_flies_at_its_weapons_own_speed() {
        use pyreal_client_model::player::option;
        let mut world = corner_world(Some(item_type::MISSILE_WEAPON));
        let speed = |world: &pyreal_client_model::World| super::launch_speed(world, ObjectId(20));
        assert_eq!(speed(&world), None);
        appraise(&mut world, 27.3);
        assert_eq!(speed(&world), Some(27.3));
        let mut corner = Corner::dungeon();
        corner.wall.set(false);
        corner.tall = Some((2.0, 2.0));
        let _ = corner_look(&mut Fighting::default(), &world, &corner, 0.0);
        assert!((corner.shots.borrow()[0].speed - 27.3).abs() < 1e-3);
        // The server sends 1 for a weapon with none of its own.
        appraise(&mut world, 1.0);
        assert_eq!(speed(&world), Some(20.0));
        world
            .player_system
            .options
            .set(option::USE_FAST_MISSILES, true);
        assert_eq!(speed(&world), Some(24.0));
        appraise(&mut world, 45.0);
        assert_eq!(speed(&world), Some(50.0), "no object goes faster");
    }

    /// Melee keeps the one line, chest to chest, as RynthAi's does: the side lines clip door
    /// jambs.
    #[test]
    fn melee_at_a_dungeon_corner_is_judged_by_the_middle_line_alone() {
        let corner = Corner::dungeon();
        for world in [
            corner_world(None),
            corner_world(Some(item_type::MELEE_WEAPON)),
        ] {
            let mut fighting = Fighting::default();
            assert_eq!(corner_look(&mut fighting, &world, &corner, 0.0), Some(true));
            assert_eq!(fighting.sweeps, 1);
        }
    }

    #[test]
    fn outdoors_a_caster_and_a_missile_weapon_are_judged_by_one_line() {
        let corner = Corner::new(0xA9B4_0031, 0xA9B4_0032);
        let world = corner_world(Some(item_type::CASTER));
        let mut fighting = Fighting::default();
        assert_eq!(corner_look(&mut fighting, &world, &corner, 0.0), Some(true));
        assert_eq!(fighting.sweeps, 1);
        let world = corner_world(Some(item_type::MISSILE_WEAPON));
        let mut fighting = Fighting::default();
        assert_eq!(corner_look(&mut fighting, &world, &corner, 0.0), Some(true));
        assert_eq!((fighting.sweeps, corner.flights.get()), (2, 1));
    }

    /// In one room the room's own walls stop none of RynthAi's side rays, so the middle line
    /// alone is swept.
    #[test]
    fn in_one_room_of_a_dungeon_a_caster_is_judged_by_the_middle_line_alone() {
        let corner = Corner::new(0x02E7_0136, 0x02E7_0136);
        let world = corner_world(Some(item_type::CASTER));
        let mut fighting = Fighting::default();
        assert_eq!(corner_look(&mut fighting, &world, &corner, 0.0), Some(true));
        assert_eq!(fighting.sweeps, 1);
    }

    /// A side line with no answer is neither a wall nor an open line: the monster keeps what
    /// it had and is looked at again at the next build. A line that is blocked still decides.
    #[test]
    fn a_side_line_with_no_answer_leaves_the_earlier_verdict() {
        let (corner, world) = (Corner::dungeon(), corner_world(Some(item_type::CASTER)));
        corner.wall.set(false);
        corner.mute.set(true);
        let mut fighting = Fighting::default();
        assert_eq!(
            corner_look(&mut fighting, &world, &corner, 0.0),
            None,
            "not judged yet"
        );
        corner.mute.set(false);
        corner.wall.set(true);
        assert_eq!(
            corner_look(&mut fighting, &world, &corner, 0.25),
            Some(false)
        );
        // The wall is gone, and the north line has no answer: still out of sight.
        corner.wall.set(false);
        corner.mute.set(true);
        let later = 0.25 + SIGHT_KEPT;
        assert_eq!(
            corner_look(&mut fighting, &world, &corner, later),
            Some(false)
        );
        // Blocked under the middle line: that decides it, the north line unanswered or not.
        corner.low.set(true);
        let swept = fighting.sweeps;
        assert_eq!(
            corner_look(&mut fighting, &world, &corner, later + 0.25),
            Some(false)
        );
        assert_eq!(fighting.sweeps - swept, 5, "looked at again at once");
        corner.low.set(false);
        corner.mute.set(false);
        assert_eq!(
            corner_look(&mut fighting, &world, &corner, later + 0.5 + SIGHT_KEPT),
            Some(true)
        );
    }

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
debuffs_only = true
vulned_first = true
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
second_vulnerability = "cold"
off_hand = "none"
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
        assert!(s.debuff_all && s.debuffs_only && s.vulned_first);
        assert_eq!(s.ranking, Ranking::Weakest);
        assert!(s.target_lock);
        assert_eq!(s.spell_margin, 10);
        assert!((s.drain_under - 0.7).abs() < 0.001);
        assert_eq!(s.give_up.as_secs(), 90);
        // An older file's [stay_alive] table is read past: there is no step back any more.
        let d = s.rules.rule_for("Drudge Skulker");
        assert_eq!(d.priority, 3);
        assert_eq!(d.damage, Some(DamageType::Bludgeon));
        assert_eq!(d.weapon, WeaponChoice::Auto);
        assert_eq!(d.debuffs, vec![Debuff::Imperil, Debuff::Vulnerability]);
        assert_eq!(d.debuff_over, 400);
        assert_eq!(d.style, Style::Void);
        assert_eq!(d.shapes, vec![Shape::Bolt, Shape::Ring]);
        assert_eq!((d.height, d.power), (Some(Height::High), Some(100)));
        assert_eq!(d.second_vulnerability, Some(DamageType::Cold));
        assert_eq!(d.off_hand, Some(OffHand::None));
        assert!(s.rules.rule_for("Mattekar").ignores());
        assert!(!s.rules.default_rule().attack);
        assert_eq!(s.rules.rules.len(), 3);
        let (back, why) = combat_settings(&combat_toml(&s));
        assert_eq!(why, None);
        assert_eq!(back, s);
    }

    #[test]
    fn hitting_the_environment_is_read_kept_in_bounds_and_written_back() {
        use pyreal_automation::combat::{EnvResponse, EnvRules};
        let text = r#"
[environment]
missile = "closer_then_new"
magic = "new_target"
hits = 40
window_seconds = 45
step_metres = 0.2
closest_metres = 4
skip_seconds = 90
"#;
        let (s, why) = combat_settings(text);
        assert_eq!(why, None);
        assert_eq!(
            s.env,
            EnvRules {
                missile: EnvResponse::CloserThenNew,
                magic: EnvResponse::NewTarget,
                hits: 10,
                window: std::time::Duration::from_secs(45),
                step: 1.0,
                closest: 4.0,
                skip: std::time::Duration::from_secs(90),
            }
        );
        let (back, why) = combat_settings(&combat_toml(&s));
        assert_eq!(why, None);
        assert_eq!(back.env, s.env);
        assert_eq!(combat_settings("").0.env, EnvRules::default());
    }

    #[test]
    fn kite_summons_expressions_own_debuffs_and_an_off_hand_item_are_read_and_written_back() {
        let text = r#"
[kite]
metres = 15
tag_first = false
[summons]
summon = true
range = 8
monsters = 2
refill = false
element = "cold"
essences = ["Frost K'nath Essence (50)"]
[[monster]]
name = "Drudge"
match = "part"
expression = "maxhp>100 && name#skulker"
kite = "pull"
pet_damage = "fire"
custom_debuffs = ["Clumsiness Other", "Bafflement Other VI"]
off_hand_item = "Kite Shield"
[[monster]]
name = "Mattekar"
kite = "off"
[[monster]]
name = ""
kite = "pull"
"#;
        let (s, why) = combat_settings(text);
        assert_eq!(why, None);
        assert!((s.kite_metres - 15.0).abs() < 0.01);
        assert!(!s.kite_tag_first);
        assert!(s.summon && !s.pet_refill);
        assert!((s.pet_range - 8.0).abs() < 0.01);
        assert_eq!(s.pet_monsters, 2);
        assert_eq!(s.pet_element, Some(DamageType::Cold));
        assert_eq!(s.pets, vec!["Frost K'nath Essence (50)".to_owned()]);
        let d = &s.rules.rules[0];
        assert_eq!(d.expression, "maxhp>100 && name#skulker");
        assert_eq!(d.kite, Some(true));
        assert_eq!(d.pet_damage, Some(DamageType::Fire));
        assert_eq!(d.custom_debuffs.len(), 2);
        assert_eq!(d.off_hand_item.as_deref(), Some("Kite Shield"));
        assert_eq!(s.rules.rule_for("Mattekar").kite, Some(false));
        assert_eq!(s.rules.default_rule().kite, Some(true));
        let (back, why) = combat_settings(&combat_toml(&s));
        assert_eq!(why, None);
        assert_eq!(back, s);
        // Defaults stay as they were: no summons, a 20 metre pull after a tag.
        let (plain, _) = combat_settings("");
        assert!(!plain.summon && plain.kite_tag_first && plain.pet_refill);
        assert!((plain.kite_metres - 20.0).abs() < 0.01);
        let (bad, why) = combat_settings("[[monster]]\nname = \"X\"\nkite = \"sideways\"\n");
        assert!(why.is_some_and(|w| w.contains("kite sideways")));
        assert_eq!(bad.rules.rule_for("X").kite, None);
    }

    #[test]
    fn missile_crafting_and_make_ammo_when_low_are_read_and_written_back() {
        use pyreal_automation::combat::fletching::AmmoCraft;
        let text = r#"
[ammo]
craft = false
kind = "Greater Prismatic"
when_low = true
below = 7000
up_to = 300
"#;
        let (s, why) = combat_settings(text);
        assert_eq!(why, None);
        let a = &s.ammo;
        assert!(!a.craft && a.when_low);
        assert_eq!(a.tier(), "Greater Prismatic");
        assert_eq!((a.below, a.up_to), (5000, 300), "into RynthAi's bounds");
        let (back, why) = combat_settings(&combat_toml(&s));
        assert_eq!(why, None);
        assert_eq!(back, s);
        let (plain, _) = combat_settings("");
        assert_eq!(plain.ammo, AmmoCraft::default());
        assert!(plain.ammo.craft, "on by default, as RynthAi has it");
    }

    #[test]
    fn the_pets_tabs_healing_and_cosmetic_pets_and_roles_are_read_and_written_back() {
        use pyreal_automation::PetRole;
        let text = r#"
[summons]
essences = ["Fire K'nath Essence"]
healing = true
healing_pet = "Healing Buddy Essence"
healing_below = 150
healing_least = 250
healing_dismiss = false
healing_again = 4
healing_wait = 2
cosmetic_pet = "Plush Wasp Essence"
cosmetic_out = true
cosmetic_again = 9000
[summons.roles]
"Healing Buddy Essence" = "healing"
"Plush Wasp Essence" = "cosmetic"
"Odd Essence" = "sideways"
"#;
        let (s, why) = combat_settings(text);
        assert!(why.is_some_and(|w| w.contains("Odd Essence")));
        let c = &s.pet_care;
        assert!(c.heal && !c.heal_dismiss && c.cosmetic_out);
        assert_eq!(c.heal_pet, "Healing Buddy Essence");
        assert_eq!(c.cosmetic_pet, "Plush Wasp Essence");
        // Into RynthAi's bounds.
        assert_eq!((c.heal_below, c.heal_least), (99, 250));
        assert_eq!((c.heal_again, c.heal_wait, c.cosmetic_again), (4, 5, 600));
        assert_eq!(c.role_set("plush wasp essence"), Some(PetRole::Cosmetic));
        assert_eq!(c.roles.len(), 2);
        let (back, why) = combat_settings(&combat_toml(&s));
        assert_eq!(why, None);
        assert_eq!(back, s);
        let (plain, _) = combat_settings("");
        assert_eq!(plain.pet_care, pyreal_automation::PetCare::default());
    }

    #[test]
    fn an_essence_is_known_by_its_signs_and_its_pet_element_by_its_effects_or_name() {
        let read =
            |listed: bool, charges: Option<u32>, requires: Option<u32>, effects: u32| EssenceRead {
                listed,
                signs: PetSigns {
                    charges: charges.is_some(),
                    requires,
                    appraised: true,
                    ..PetSigns::default()
                },
                charges,
                effects,
            };
        let combat = pet_device(
            1,
            "Fire K'nath Essence (50)",
            &read(false, Some(40), None, 0),
        )
        .expect("an essence");
        assert_eq!(combat.kind, PetKind::Combat);
        assert_eq!(combat.charges, Some(40));
        assert_eq!(combat.element, Some(DamageType::Fire));
        let by_skill = pet_device(2, "Duo Summon Gem", &read(false, None, Some(54), 0x80))
            .expect("asks for Summoning");
        assert_eq!(by_skill.kind, PetKind::Combat);
        assert_eq!(by_skill.element, Some(DamageType::Cold), "by its effects");
        let passive =
            pet_device(3, "Common Golem Essence", &read(false, None, None, 0)).expect("named one");
        assert_eq!(passive.kind, PetKind::NotCombat, "appraised with no sign");
        assert_eq!(passive.element, Some(DamageType::Bludgeon));
        assert!(pet_device(4, "Healing Kit", &read(false, Some(10), None, 0)).is_none());
        assert!(
            pet_device(5, "Essence of Zerzelikyr", &read(false, None, None, 0)).is_none(),
            "only a name that ends in Essence is one"
        );
        let listed = pet_device(6, "Duo Summon Gem", &read(true, None, None, 0));
        assert!(listed.is_some(), "the Items list names it");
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
        assert_eq!(ammo_by_name("Ornamental Bowl"), None);
    }

    #[test]
    fn the_quiver_charm_an_elemental_bow_and_ammunition_that_never_runs_out_are_read() {
        use pyreal_client_model::{NullSink, StatKey, StatType, StatValue};
        use pyreal_primitives::ObjectId;
        #[derive(Debug)]
        struct NoView;
        impl pyreal_client_contract::GameView for NoView {}
        const ME: ObjectId = ObjectId(1);
        const BOW: ObjectId = ObjectId(10);
        let mut world = pyreal_client_model::World::new();
        world.player = Some(ME);
        for (id, name, location, stack) in [
            (ME, "Archer", None, None),
            (BOW, "Longbow", Some(loc::MISSILE_WEAPON), None),
            (ObjectId(11), "Arrow", Some(loc::MISSILE_AMMO), Some(250)),
            (ObjectId(12), "Quiver Arrow", Some(loc::MISSILE_AMMO), None),
        ] {
            let mut w = pyreal_client_model::weenie::Weenie::new(id);
            w.pwd.name = name.into();
            w.pwd.obj_type = item_type::MISSILE_WEAPON;
            w.pwd.valid_locations = location;
            w.pwd.max_stack_size = stack;
            w.pwd.ammo_type = Some(1);
            w.pwd.container_id = (id != ME).then_some(ME);
            w.qualities = Some(Default::default());
            world.tables.weenies.insert(id, w);
        }
        let read = |world: &pyreal_client_model::World| {
            let table = pyreal_client_model::cmd::CommandInterp::new();
            let frame = HookFrame::new(&NoView, world, &table, 0.0, 0.0, &[], &[]);
            let field = Fighting::default().build(&frame);
            let endless: Vec<bool> = field.ammo.iter().map(|a| a.unlimited).collect();
            (field.quiver, field.weapons[0].elemental_bow, endless)
        };
        assert_eq!(read(&world), (false, false, vec![false, true]));
        for (id, ty, key, value) in [
            (ME, StatType::Bool, 50061, StatValue::Bool(true)),
            (BOW, StatType::Int, 204, StatValue::Int(12)),
        ] {
            world.apply_stat_update(id, StatKey::new(ty, key), value, 1, &mut NullSink);
        }
        assert_eq!(read(&world), (true, true, vec![false, true]));
    }

    /// As every era's data has them: a thrown weapon stacks, a launcher has its ammunition's type,
    /// and a cup, plate or bowl of the missile weapons' type has neither.
    #[test]
    fn a_cup_plate_or_bowl_is_thrown_but_is_no_weapon() {
        use pyreal_primitives::ObjectId;
        #[derive(Debug)]
        struct NoView;
        impl pyreal_client_contract::GameView for NoView {}
        const ME: ObjectId = ObjectId(1);
        let mut world = pyreal_client_model::World::new();
        world.player = Some(ME);
        for (id, name, stack, ammo) in [
            (10, "Cup", None, None),
            (11, "Dinner Plate", None, None),
            (12, "Ornamental Bowl", None, None),
            (13, "Bowl", Some(1), None),
            (14, "Throwing Axe", Some(100), None),
            (15, "Copper Phial of Imperil", Some(50), None),
            (16, "Shortbow", None, Some(1)),
            (17, "Nayin", None, Some(1)),
        ] {
            let mut w = pyreal_client_model::weenie::Weenie::new(ObjectId(id));
            w.pwd.name = name.into();
            w.pwd.obj_type = item_type::MISSILE_WEAPON;
            w.pwd.combat_use = Some(2);
            w.pwd.valid_locations = Some(loc::MISSILE_WEAPON);
            w.pwd.max_stack_size = stack;
            w.pwd.ammo_type = ammo;
            w.pwd.container_id = Some(ME);
            world.tables.weenies.insert(ObjectId(id), w);
        }
        let table = pyreal_client_model::cmd::CommandInterp::new();
        let frame = HookFrame::new(&NoView, &world, &table, 0.0, 0.0, &[], &[]);
        let field = Fighting::default().build(&frame);
        let got: Vec<_> = field
            .weapons
            .iter()
            .map(|w| (w.id, w.arm, w.improvised))
            .collect();
        let thrown = Arm::Thrown;
        assert_eq!(
            got,
            [
                (10, thrown, true),
                (11, thrown, true),
                (12, thrown, true),
                (13, thrown, true),
                (14, thrown, false),
                (15, thrown, false),
                (16, Arm::Missile, false),
                (17, Arm::Missile, false),
            ]
        );
        // Add From Pack leaves them out of the weapons list.
        let left_out: Vec<_> = field.unusable.keys().map(String::as_str).collect();
        assert_eq!(left_out, ["bowl", "cup", "dinner plate", "ornamental bowl"]);
    }

    #[test]
    fn add_from_pack_leaves_out_gear_whose_skill_or_level_the_character_lacks() {
        let mut who = Wielder {
            level: 50,
            ..Wielder::default()
        };
        who.skills.insert(44, (300, 340, 2, "Heavy Weapons".into()));
        who.skills.insert(23, (10, 10, 1, "Lockpick".into()));
        who.skills.insert(54, (200, 200, 2, "Summoning".into()));
        assert_eq!(use_short(&who, Some(44), None, None, None), None);
        assert_eq!(
            use_short(&who, Some(23), None, None, None).as_deref(),
            Some("Lockpick must be trained.")
        );
        assert_eq!(use_short(&who, None, Some(54), None, None), None);
        assert_eq!(
            use_short(&who, None, None, Some(54), None).as_deref(),
            Some("Summoning must be specialized.")
        );
        assert_eq!(
            use_short(&who, None, None, None, Some(80)).as_deref(),
            Some("it needs level 80.")
        );
        // A skill or level not known is no reason.
        assert_eq!(use_short(&who, Some(99), Some(0), None, Some(0)), None);
        let unread = Wielder::default();
        assert_eq!(use_short(&unread, Some(44), None, None, Some(80)), None);

        // A name is left out only while none of its copies can be used.
        let mut uses = BTreeMap::new();
        note_use(&mut uses, "Axe", Some("it needs level 80.".into()));
        note_use(
            &mut uses,
            "Lockpick",
            Some("Lockpick must be trained.".into()),
        );
        note_use(&mut uses, "axe", None);
        note_use(&mut uses, "Lockpick", Some("it needs level 9.".into()));
        assert_eq!(uses.get("axe"), Some(&None));
        assert_eq!(
            uses.get("lockpick"),
            Some(&Some("Lockpick must be trained.".to_owned()))
        );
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
    fn the_ranges_are_read_written_back_and_kept_in_bounds() {
        let (s, why) = combat_settings(
            "range = 45\ndisengage = 70.5\nring_range = 8\nring_targets = 2\n\
             blast_range = 12\nblast_targets = 3\nwall_range = 15\nwall_targets = 4\n",
        );
        assert_eq!(why, None);
        assert!((s.range - 45.0).abs() < 0.01 && (s.disengage - 70.5).abs() < 0.01);
        assert!((s.ring_range - 8.0).abs() < 0.01 && (s.blast_range - 12.0).abs() < 0.01);
        assert!((s.wall_range - 15.0).abs() < 0.01);
        assert_eq!((s.ring_targets, s.blast_targets, s.wall_targets), (2, 3, 4));
        let (back, why) = combat_settings(&combat_toml(&s));
        assert_eq!((back, why), (s, None));
        let (s, _) = combat_settings("disengage = 900\nblast_range = -4\nring_targets = 0\n");
        assert!((s.disengage - 250.0).abs() < 0.01 && s.blast_range.abs() < 0.01);
        assert_eq!(s.ring_targets, 1);
        // A file that says nothing of them keeps what Auto-Combat starts with.
        let (s, _) = combat_settings("range = 50\n");
        // The rule for anything else is the best of the weapons, not "as the fight says".
        assert_eq!(s.rules.default_rule().weapon, WeaponChoice::Auto);
        let plain = CombatSettings {
            rules: s.rules.clone(),
            ..CombatSettings::default()
        };
        assert_eq!(s, plain);
    }

    #[test]
    fn a_rule_with_words_it_does_not_know_says_so_and_numbers_stay_in_bounds() {
        let (s, why) = combat_settings(
            "range = 900\npower = 400\n[[monster]]\nname = \"Wisp\"\ndamage = \"radiant\"\ndebuffs = [\"sleep\"]\npriority = 5000\n",
        );
        let why = why.expect("said");
        assert!(
            why.contains("Wisp has an unknown damage type radiant."),
            "{why}"
        );
        assert!(why.contains("Wisp has an unknown debuff sleep."), "{why}");
        assert!((s.range - MAX_RANGE).abs() < 0.01);
        assert_eq!(s.power, 100);
        assert_eq!(s.rules.rule_for("Wisp").priority, TOP_PRIORITY);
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
    fn an_area_hunt_looks_for_monsters_as_far_as_its_hunt_range() {
        assert!(hunt_look(60) >= 192.0);
        assert!(hunt_look(300) >= 300.0, "a Hunt Range past 192 metres");
        assert!(hunt_look(2000) >= 2000.0);
    }

    #[test]
    fn a_new_rule_casts_bolts_and_one_saved_with_no_shapes_keeps_its_rings_and_walls() {
        let shapes = |text: &str| {
            let (s, why) = combat_settings(text);
            assert_eq!(why, None);
            let read = |s: &CombatSettings| s.rules.default_rule().shapes_cast().to_vec();
            let (again, _) = combat_settings(&combat_toml(&s));
            assert_eq!(read(&again), read(&s), "written back the same");
            read(&s)
        };
        // No settings saved, and none for the rule for anything else.
        assert_eq!(shapes(""), [Shape::Bolt]);
        // Saved before every rule named its shapes.
        let old = "[[monster]]\nname = \"\"\npriority = 1\n";
        assert_eq!(shapes(old), [Shape::Bolt, Shape::Ring, Shape::Wall]);
        assert_eq!(
            shapes(&format!("blast_range = 12.0\n{old}")),
            [Shape::Bolt, Shape::Ring, Shape::Blast, Shape::Wall]
        );
        let bolts = "[[monster]]\nname = \"\"\nshapes = [\"bolt\"]\n";
        assert_eq!(shapes(bolts), [Shape::Bolt]);
        // One that casts nothing gains no shape.
        let (s, _) = combat_settings("[[monster]]\nname = \"\"\nspells = false\n");
        assert!(s.rules.default_rule().shapes.is_empty());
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
        // A rule for a part of a name goes after the others: the first that holds a name decides.
        let part = with_rule(
            &changed,
            None,
            MonsterRule {
                name: "Olthoi".into(),
                part: true,
                priority: 250,
                ..MonsterRule::default()
            },
        );
        assert_eq!(part.rules.last().map(|r| r.priority), Some(250));
        let (back, why) = combat_settings(&combat_toml(&CombatSettings {
            rules: part,
            ..CombatSettings::default()
        }));
        assert_eq!(why, None);
        assert_eq!(back.rules.rule_for("Olthoi Soldier").priority, 250);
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
            k("Defenselessness Other III", 0),
            Some(SpellKind::Debuff(Debuff::Broadside, None))
        );
        assert_eq!(
            k("Incantation of Vulnerability Other", 0),
            Some(SpellKind::Debuff(Debuff::Gravity, None))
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
