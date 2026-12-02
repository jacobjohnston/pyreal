//! What Auto-Combat sees of the fight each frame: the monsters about with their health from the
//! fights' events, the weapons and casters carried, the combat spells known; and its settings
//! file.

use std::collections::BTreeMap;
use std::sync::Arc;

use pyreal_assets::tables::{SpellBase, SpellTable};
use pyreal_automation::{
    Arm, CombatSettings, CombatSpell, Debuff, Field, Fixture, FixtureKind, Monster, MonsterRule,
    MonsterRules, School, Shape, SpellKind, Weapon, WeaponChoice,
};
use pyreal_client_runtime::frame_hook::HookFrame;
use pyreal_plugin_api::combat::{CombatEvent, DamageType, Height};
use pyreal_primitives::ObjectId;
use pyreal_rules::weenie::{bitfield, item_type};

use super::inventory::place_of;

/// How far monsters are looked for, in metres.
pub const LOOK_RANGE: f32 = 60.0;

/// The most lines of sight swept in one build of the field; the rest keep their last answer.
pub const SWEEPS_PER_BUILD: usize = 6;

/// How long a line of sight is taken as still holding, seconds.
pub const SIGHT_KEPT: f64 = 1.0;

/// How near the character a door, lever or portal is looked for, metres.
pub const FIXTURE_RANGE: f32 = 30.0;
/// Int property 45, a weapon's damage type.
const DAMAGE_TYPE: u32 = 45;
/// Int property 179, a weapon's imbued effects.
const IMBUED: u32 = 179;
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
    if let Some((_, t)) = RINGS.iter().find(|(c, _)| *c == b.category) {
        return Some(SpellKind::Attack(Shape::Ring, *t));
    }
    if base.eq_ignore_ascii_case("Drain Health Other") {
        return Some(SpellKind::Drain);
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
        if matches!(kind, SpellKind::Attack(Shape::Ring, _)) {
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

/// One spell table row as Auto-Combat's spell of `kind`.
fn spell_with(id: u32, b: &SpellBase, kind: SpellKind) -> Option<CombatSpell> {
    Some(CombatSpell {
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

/// What the client keeps between frames for Auto-Combat.
#[derive(Debug, Default)]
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
}

impl Fighting {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The fights' events: each monster's health.
    pub fn note(&mut self, events: &[CombatEvent]) {
        for e in events {
            match e {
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
        if let Some(here) = frame.places.player() {
            for (id, w) in world.tables.weenies.iter() {
                let bits = w.pwd.bitfield;
                if id == me
                    || w.pwd.obj_type & item_type::CREATURE == 0
                    || bits & (bitfield::PLAYER | bitfield::CORPSE) != 0
                    || bits & bitfield::ATTACKABLE == 0
                    || w.pwd.container_id.is_some()
                {
                    continue;
                }
                let Some(at) = frame.places.object(id) else {
                    continue;
                };
                let distance = pyreal_primitives::position::distance(&here, &at);
                if distance > LOOK_RANGE {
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
                field.monsters.push(Monster {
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
        field
            .monsters
            .sort_by(|a, b| a.distance.total_cmp(&b.distance).then(a.id.cmp(&b.id)));
        let seen: std::collections::BTreeSet<u32> = field.monsters.iter().map(|m| m.id).collect();
        self.health.retain(|id, _| seen.contains(id));
        self.sight(frame, &mut field);
        let in_pack = |w: &pyreal_client_model::weenie::Weenie| {
            let holder = w.pwd.container_id;
            holder == Some(me)
                || holder
                    .is_some_and(|c| world.weenie(c).and_then(|c| c.pwd.container_id) == Some(me))
        };
        for (id, w) in world.tables.weenies.iter() {
            let held = w.pwd.wielder_id == Some(me);
            if !held && !in_pack(w) {
                continue;
            }
            let t = w.inq_type();
            let arm = if t & item_type::CASTER != 0 {
                Arm::Caster
            } else if matches!(w.pwd.combat_use, Some(3 | 4)) {
                continue;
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
            let int = |k| crate::reads::int(world, id, k).and_then(|v| u32::try_from(v).ok());
            let imbued = int(IMBUED).unwrap_or(0);
            let rends = RENDS
                .iter()
                .filter(|(bit, _)| imbued & bit != 0)
                .fold(0, |m, (_, t)| m | t.mask());
            field.weapons.push(Weapon {
                id: id.0,
                name: w.pwd.name.clone(),
                arm,
                damage: int(DAMAGE_TYPE).unwrap_or(0),
                imbued: rends,
                held,
            });
        }
        field.weapons.sort_by_key(|w| w.id);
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
/// `power`, `weapon`, `weapons`, `caster`, `selected_first`, `spell_margin`, `give_up_seconds`,
/// the `[stay_alive]` table, and the `[[monster]]` rules.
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
    if let Some(m) = int(&doc, "spell_margin") {
        s.spell_margin = u32::try_from(m.clamp(0, 200)).unwrap_or(20);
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
    let mut problems = Vec::new();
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
    doc.insert("spell_margin".into(), i64::from(s.spell_margin).into());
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
spell_margin = 10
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
        assert_eq!(s.spell_margin, 10);
        assert_eq!(s.give_up.as_secs(), 90);
        assert!((s.retreat_drop - 0.3).abs() < 0.001 && (s.resume_at - 0.9).abs() < 0.001);
        let d = s.rules.rule_for("Drudge Skulker");
        assert_eq!(d.priority, 3);
        assert_eq!(d.damage, Some(DamageType::Bludgeon));
        assert_eq!(d.weapon, WeaponChoice::Auto);
        assert_eq!(d.debuffs, vec![Debuff::Imperil, Debuff::Vulnerability]);
        assert_eq!(d.debuff_over, 400);
        assert_eq!((d.height, d.power), (Some(Height::High), Some(100)));
        assert!(s.rules.rule_for("Mattekar").ignores());
        assert!(!s.rules.default_rule().attack);
        assert_eq!(s.rules.rules.len(), 3);
        let (back, why) = combat_settings(&combat_toml(&s));
        assert_eq!(why, None);
        assert_eq!(back, s);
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
}
