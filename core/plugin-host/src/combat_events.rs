//! Typed combat events from the frame's messages: the character's attacks and casts as sent, the
//! server's hit, evade, damage-taken and killer notices, a creature's death motion and its health,
//! and the spell lines the server sends as Magic text, each monster told by its object id.
//!
//! The server names a monster only by name in its notices, so a name is resolved to an id: the
//! one attacked when the name is its own, else the nearest of that name not yet named in the same
//! swing (a cleave or a splash hits several). A blow taken goes to the one of the name close by,
//! in sight and facing the character, the nearest first. A kill is the killer's notice matched to a death
//! motion by the name in the notice, preferring a monster the character hit; a death no notice
//! claims is someone else's kill.

use std::collections::{BTreeMap, BTreeSet};

use pyreal_automation::amount;
use pyreal_client_runtime::frame_hook::{HookFrame, WireMessage};
use pyreal_plugin_api::combat::{AttackKind, CombatEvent, DamageType, Height, Side};
use pyreal_primitives::ObjectId;
use pyreal_protocol::codecs::Dir;
use pyreal_protocol::combat as c;
use pyreal_protocol::{Message, Reader};

/// How long a killer's notice and a death motion wait for each other, in seconds.
pub const KILL_WAIT: f64 = 3.0;
/// How long a spell cast at a monster may take to bring its hit or resist, in seconds.
const CAST_LANDS: f64 = 10.0;
/// How long after the character last struck a monster a kill of its name is taken for that one.
const STRUCK_FOR: f64 = 30.0;
/// The Magic text type, which the server's spell lines come in.
const MAGIC_TEXT: u32 = 7;
/// The low word of the Dead motion command, as an interpreted forward command.
const DEAD: u16 = 0x0011;
/// A creature turned this many degrees or less from the line to the character faces it.
const FACING: f32 = 60.0;
/// A creature this near, in metres, is taken for a blow's sender before any farther off.
const STRIKES_FROM: f32 = 5.0;

/// What the decoder needs of the world to tell monsters apart.
pub trait Sight {
    /// The creature `id`'s name, while the client knows it.
    fn name(&self, id: u32) -> Option<String>;
    /// Whether `id` is a creature (not a corpse, an item or the character).
    fn is_creature(&self, id: u32) -> bool;
    /// The creatures of `name` the client knows, each with its distance from the character.
    fn named(&self, name: &str) -> Vec<(u32, Option<f32>)>;
    /// The distance between two objects, in metres, where both are placed.
    fn between(&self, a: u32, b: u32) -> Option<f32>;
    /// What the character has selected, which a spell cast with no target goes at.
    fn selected(&self) -> Option<u32> {
        None
    }
    /// Whether a straight line from the character to `id` is clear; `None` where it can't tell.
    fn in_sight(&self, _id: u32) -> Option<bool> {
        None
    }
    /// How many degrees `id` is turned from the line to the character; `None` where not known.
    fn facing(&self, _id: u32) -> Option<f32> {
        None
    }
}

/// The frame's world as [`Sight`].
#[allow(missing_debug_implementations)]
pub struct FrameSight<'a, 'f>(pub &'a HookFrame<'f>);

impl Sight for FrameSight<'_, '_> {
    fn name(&self, id: u32) -> Option<String> {
        self.0
            .world
            .weenie(ObjectId(id))
            .map(|w| w.pwd.name.clone())
    }

    fn is_creature(&self, id: u32) -> bool {
        let id = ObjectId(id);
        self.0.world.player != Some(id)
            && self.0.world.weenie(id).is_some_and(|w| {
                w.pwd.obj_type & pyreal_rules::weenie::item_type::CREATURE != 0
                    && w.pwd.bitfield & pyreal_rules::weenie::bitfield::CORPSE == 0
            })
    }

    fn named(&self, name: &str) -> Vec<(u32, Option<f32>)> {
        let world = self.0.world;
        let here = self.0.places.player();
        world
            .tables
            .weenies
            .iter()
            .filter(|(id, w)| w.pwd.name == name && Some(*id) != world.player)
            .filter(|(id, _)| self.is_creature(id.0))
            .map(|(id, _)| {
                let d = here.as_ref().and_then(|h| {
                    self.0
                        .places
                        .object(id)
                        .map(|p| pyreal_primitives::position::distance(h, &p))
                });
                (id.0, d)
            })
            .collect()
    }

    fn between(&self, a: u32, b: u32) -> Option<f32> {
        let (pa, pb) = (
            self.0.places.object(ObjectId(a))?,
            self.0.places.object(ObjectId(b))?,
        );
        Some(pyreal_primitives::position::distance(&pa, &pb))
    }

    fn selected(&self) -> Option<u32> {
        self.0.world.selected.map(|s| s.0)
    }

    fn in_sight(&self, id: u32) -> Option<bool> {
        let (here, at) = (self.0.places.player()?, self.0.places.object(ObjectId(id))?);
        let eye = |p| crate::places::raised(p, crate::places::SIGHT_HEIGHT);
        self.0.places.sight(&eye(&here), &eye(&at))
    }

    fn facing(&self, id: u32) -> Option<f32> {
        let (here, at) = (self.0.places.player()?, self.0.places.object(ObjectId(id))?);
        let to = pyreal_primitives::position::get_offset(&at, &here);
        if to.x.abs() + to.y.abs() < 0.01 {
            return None;
        }
        let want = pyreal_primitives::frame::vector_get_heading(pyreal_primitives::Vec3::new(
            to.x, to.y, 0.0,
        ));
        let turned = (want - pyreal_primitives::frame::get_heading(&at.frame)).rem_euclid(360.0);
        Some(turned.min(360.0 - turned))
    }
}

/// A killer's notice still to be matched to a death.
#[derive(Debug, Clone)]
struct Notice {
    at: f64,
    text: String,
}

/// A death still to be matched to a notice.
#[derive(Debug, Clone)]
struct Death {
    at: f64,
    id: u32,
    name: String,
}

/// What the decoder keeps between frames.
#[derive(Debug, Default)]
pub struct CombatTracker {
    /// The monster last attacked or cast at, and when.
    target: Option<(u32, f64)>,
    /// The ids named by the server since the current swing or cast began.
    named: BTreeSet<u32>,
    /// When the character last struck each monster.
    struck: BTreeMap<u32, f64>,
    notices: Vec<Notice>,
    deaths: Vec<Death>,
    /// The ids already told dead, so a second death motion is not a second kill.
    dead: BTreeSet<u32>,
    /// Each creature's name as last known, for one gone by the time it is named.
    names: BTreeMap<u32, String>,
    /// Spells cast at each creature whose hit or resist has not come yet, and when the last went.
    casts: BTreeMap<u32, (u32, f64)>,
    /// Kills told since the session began.
    pub kills: u64,
}

/// A message's type, its body and where the body starts in the blob.
pub(crate) fn typed(m: &WireMessage) -> Option<(u32, &[u8], usize)> {
    let at = |i: usize| -> Option<u32> {
        Some(u32::from_le_bytes(m.blob.get(i..i + 4)?.try_into().ok()?))
    };
    let op = at(0)?;
    let (mtype, origin) = match (m.dir, op) {
        (Dir::S2c, 0xF7B0) if m.blob.len() >= 16 => (at(12)?, 16),
        (Dir::C2s, 0xF7B1) if m.blob.len() >= 12 => (at(8)?, 12),
        _ => (op, 4),
    };
    Some((mtype, &m.blob[origin..], origin))
}

pub(crate) fn read<M: Message>(body: &[u8], origin: usize) -> Option<M> {
    M::read(&mut Reader::with_origin(body, origin)).ok()
}

impl CombatTracker {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The frame's messages as combat events, at `now` (seconds of the frame clock).
    pub fn feed(
        &mut self,
        messages: &[WireMessage],
        sight: &dyn Sight,
        now: f64,
    ) -> Vec<CombatEvent> {
        let mut out = Vec::new();
        for m in messages {
            let Some((mtype, body, origin)) = typed(m) else {
                continue;
            };
            match (m.dir, mtype) {
                (Dir::C2s, 0x0008 | 0x000A) => {
                    if let Some(a) = read::<c::CombatTargetedMeleeAttack>(body, origin) {
                        let kind = if mtype == 0x0008 {
                            AttackKind::Melee
                        } else {
                            AttackKind::Missile
                        };
                        self.begin(a.target.0, sight, now);
                        out.push(CombatEvent::Attack {
                            target: a.target.0,
                            kind,
                            height: Some(Height::from_wire(a.attack_height)),
                            power: Some(a.power_level),
                            spell: None,
                        });
                    }
                }
                (Dir::C2s, 0x004A | 0x0048) => {
                    // A spell with no target in its formula is cast at what is selected.
                    let cast = if mtype == 0x004A {
                        read::<c::MagicCastTargetedSpell>(body, origin)
                            .map(|a| (Some(a.target.0), a.spell_id))
                    } else {
                        read::<c::MagicCastUntargetedSpell>(body, origin)
                            .map(|a| (sight.selected(), a.spell_id))
                    };
                    if let Some((Some(target), spell)) = cast {
                        if sight.is_creature(target) {
                            self.begin(target, sight, now);
                            let c = self.casts.entry(target).or_insert((0, now));
                            *c = (c.0 + 1, now);
                            out.push(CombatEvent::Attack {
                                target,
                                kind: AttackKind::Magic,
                                height: None,
                                power: None,
                                spell: Some(spell),
                            });
                        }
                    }
                }
                // A repeating attack's next swing.
                (Dir::S2c, 0x01B8) => self.named.clear(),
                (Dir::S2c, 0x01B1) => {
                    if let Some(n) = read::<c::AttackerNotification>(body, origin) {
                        let other = self.resolve_dealt(&n.defender_name, sight, now);
                        out.push(CombatEvent::Damage {
                            side: Side::Dealt,
                            other,
                            name: n.defender_name,
                            amount: n.damage,
                            damage_type: DamageType::from_mask(n.damage_type),
                            critical: n.critical != 0,
                            share: Some(n.percent),
                            location: None,
                            spell: None,
                        });
                    }
                }
                (Dir::S2c, 0x01B3) => {
                    if let Some(n) = read::<c::EvasionAttackerNotification>(body, origin) {
                        let other = self.resolve_dealt(&n.defender_name, sight, now);
                        out.push(CombatEvent::Evaded {
                            side: Side::Dealt,
                            other,
                            name: n.defender_name,
                        });
                    }
                }
                (Dir::S2c, 0x01B2) => {
                    if let Some(n) = read::<c::DefenderNotification>(body, origin) {
                        let other = self.resolve_taken(&n.attacker_name, sight);
                        out.push(CombatEvent::Damage {
                            side: Side::Taken,
                            other,
                            name: n.attacker_name,
                            amount: n.damage,
                            damage_type: DamageType::from_mask(n.damage_type),
                            critical: n.critical != 0,
                            share: Some(n.percent),
                            location: Some(n.damage_location),
                            spell: None,
                        });
                    }
                }
                (Dir::S2c, 0x01B4) => {
                    if let Some(n) = read::<c::EvasionDefenderNotification>(body, origin) {
                        let other = self.resolve_taken(&n.attacker_name, sight);
                        out.push(CombatEvent::Evaded {
                            side: Side::Taken,
                            other,
                            name: n.attacker_name,
                        });
                    }
                }
                (Dir::S2c, 0x01AD) => {
                    if let Some(n) = read::<c::VictimNotificationOther>(body, origin) {
                        self.notices.push(Notice {
                            at: now,
                            text: n.message,
                        });
                    }
                }
                (Dir::S2c, 0x01C0) => {
                    if let Some(h) = read::<c::CombatQueryHealthResponse>(body, origin) {
                        out.push(CombatEvent::Health {
                            id: h.object.0,
                            fraction: h.health,
                        });
                    }
                }
                (Dir::S2c, 0xF74C) => {
                    let Some(mv) =
                        read::<pyreal_protocol::movement::MovementSetObjectMovement>(body, origin)
                    else {
                        continue;
                    };
                    let id = mv.id.0;
                    let dead = mv.decoded_movement().ok().is_some_and(|b| {
                        b.body
                            .interpreted
                            .is_some_and(|i| i.forward_command == Some(DEAD))
                    });
                    // One that leaves no body for its death is gone by the time the frame is read:
                    // a creature fought is known by its name.
                    let creature = sight.is_creature(id) || self.names.contains_key(&id);
                    if dead && creature && !self.dead.contains(&id) {
                        self.dead.insert(id);
                        let name = self.name_of(id, sight).unwrap_or_default();
                        self.deaths.push(Death { at: now, id, name });
                        // Dead now, whoever's kill it turns out to be.
                        out.push(CombatEvent::Health { id, fraction: 0.0 });
                    }
                }
                (Dir::S2c, 0xF7E0) => {
                    if let Some(t) =
                        read::<pyreal_protocol::comms::CommunicationTextboxString>(body, origin)
                    {
                        if t.text_type == MAGIC_TEXT {
                            out.extend(self.spell_line(&t.text, sight, now));
                        }
                    }
                }
                _ => {}
            }
        }
        self.match_kills(sight, now, &mut out);
        self.struck.retain(|_, t| now - *t < STRUCK_FOR || now < *t);
        out
    }

    /// The character attacked or cast at `target`: a new swing.
    fn begin(&mut self, target: u32, sight: &dyn Sight, now: f64) {
        self.target = Some((target, now));
        self.named.clear();
        if let Some(n) = sight.name(target) {
            self.names.insert(target, n);
        }
    }

    fn name_of(&mut self, id: u32, sight: &dyn Sight) -> Option<String> {
        if let Some(n) = sight.name(id) {
            self.names.insert(id, n.clone());
            return Some(n);
        }
        self.names.get(&id).cloned()
    }

    /// The monster named `name` the character's spell reached: one it cast at that bears the
    /// name and whose result has not come (a bolt lands after the next cast has gone), the
    /// target first; else as a blow.
    fn resolve_spell(&mut self, name: &str, sight: &dyn Sight, now: f64) -> Option<u32> {
        self.casts
            .retain(|_, (n, at)| *n > 0 && now - *at < CAST_LANDS && now >= *at);
        let target = self.target.map(|(t, _)| t);
        let waiting: Vec<u32> = target
            .into_iter()
            .chain(self.casts.keys().copied())
            .filter(|id| self.casts.contains_key(id) && !self.dead.contains(id))
            .collect();
        for id in waiting {
            if self.name_of(id, sight).as_deref() == Some(name) {
                if let Some(c) = self.casts.get_mut(&id) {
                    c.0 -= 1;
                }
                self.named.insert(id);
                return Some(id);
            }
        }
        self.resolve_dealt(name, sight, now)
    }

    /// The monster named `name` the character's blow fell on: the one attacked when it bears
    /// the name, else the nearest of the name to it not yet named this swing.
    fn resolve_dealt(&mut self, name: &str, sight: &dyn Sight, now: f64) -> Option<u32> {
        let target = self.target.map(|(t, _)| t);
        let id = match target {
            Some(t)
                if !self.named.contains(&t)
                    && !self.dead.contains(&t)
                    && self.name_of(t, sight).as_deref() == Some(name) =>
            {
                Some(t)
            }
            _ => {
                let mut c: Vec<(u32, f32)> = sight
                    .named(name)
                    .into_iter()
                    .filter(|(id, _)| !self.named.contains(id) && !self.dead.contains(id))
                    .map(|(id, d)| {
                        let near = target
                            .and_then(|t| sight.between(t, id))
                            .or(d)
                            .unwrap_or(f32::MAX);
                        (id, near)
                    })
                    .collect();
                c.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
                c.first().map(|(id, _)| *id)
            }
        };
        if let Some(id) = id {
            self.named.insert(id);
            self.struck.insert(id, now);
            self.names.insert(id, name.to_owned());
        }
        id
    }

    /// The monster named `name` that struck the character: of those of the name, one placed
    /// before one with no place, one within [`STRIKES_FROM`] before one farther, one in sight
    /// before one behind a wall, one facing the character before one turned away, then the
    /// nearest. With one of the name, that one.
    fn resolve_taken(&mut self, name: &str, sight: &dyn Sight) -> Option<u32> {
        let c: Vec<(u32, Option<f32>)> = sight
            .named(name)
            .into_iter()
            .filter(|(id, _)| !self.dead.contains(id))
            .collect();
        if c.len() <= 1 {
            return c.first().map(|(id, _)| *id);
        }
        let mut c: Vec<(bool, bool, bool, bool, f32, u32)> = c
            .into_iter()
            .map(|(id, d)| {
                let far = d.is_none_or(|d| d > STRIKES_FROM);
                let hidden = sight.in_sight(id) == Some(false);
                let away = sight.facing(id).is_some_and(|a| a > FACING);
                (d.is_none(), far, hidden, away, d.unwrap_or(f32::MAX), id)
            })
            .collect();
        c.sort_by(|a, b| {
            (a.0, a.1, a.2, a.3)
                .cmp(&(b.0, b.1, b.2, b.3))
                .then(a.4.total_cmp(&b.4))
                .then(a.5.cmp(&b.5))
        });
        c.first().map(|t| t.5)
    }

    /// One of the server's spell lines, as events.
    fn spell_line(&mut self, text: &str, sight: &dyn Sight, now: f64) -> Vec<CombatEvent> {
        let mut out = Vec::new();
        let mut rest = text;
        let mut critical = false;
        for p in ["Critical hit! ", "Overpower! ", "Sneak Attack! "] {
            if let Some(r) = rest.strip_prefix(p) {
                critical |= p.starts_with("Critical");
                rest = r;
            }
        }
        // "Carpenter Wasp resists your spell"
        if let Some(name) = rest.strip_suffix(" resists your spell") {
            let other = self.resolve_spell(name, sight, now);
            out.push(CombatEvent::Resisted {
                side: Side::Dealt,
                other,
                name: name.to_owned(),
            });
        } else if let Some(name) = rest.strip_prefix("You resist the spell cast by ") {
            let name = name.trim_end_matches('.');
            let other = self.resolve_taken(name, sight);
            out.push(CombatEvent::Resisted {
                side: Side::Taken,
                other,
                name: name.to_owned(),
            });
        } else if let Some((name, amount, spell, dt)) = blow_dealt(rest) {
            let other = self.resolve_spell(&name, sight, now);
            out.push(CombatEvent::Damage {
                side: Side::Dealt,
                other,
                name,
                amount,
                damage_type: dt,
                critical,
                share: None,
                location: None,
                spell: Some(spell),
            });
        } else if let Some((name, amount, spell, dt)) = blow_taken(rest) {
            let other = self.resolve_taken(&name, sight);
            out.push(CombatEvent::Damage {
                side: Side::Taken,
                other,
                name,
                amount,
                damage_type: dt,
                critical,
                share: None,
                location: None,
                spell: Some(spell),
            });
        } else if let Some(r) = rest.strip_prefix("You cast ") {
            // "You cast Imperil Other I on Brown Rabbit", a debuff landed on a monster.
            // One cast over another says so after the name.
            let r = [", but", ", refreshing ", ", surpassing "]
                .iter()
                .filter_map(|also| r.find(also))
                .min()
                .map_or(r, |i| &r[..i]);
            if let Some((spell, name)) = r.rsplit_once(" on ") {
                let target = self.target.map(|(t, _)| t);
                let other = target
                    .filter(|t| self.names.get(t).map(String::as_str) == Some(name))
                    .or_else(|| {
                        sight
                            .named(name)
                            .into_iter()
                            .min_by(|a, b| {
                                a.1.unwrap_or(f32::MAX).total_cmp(&b.1.unwrap_or(f32::MAX))
                            })
                            .map(|(id, _)| id)
                    });
                if other.is_some() {
                    out.push(CombatEvent::Landed {
                        other,
                        name: name.to_owned(),
                        spell: spell.to_owned(),
                    });
                }
            }
        }
        out
    }

    /// Notices matched to deaths: each notice takes the death whose name it carries, of a
    /// monster the character struck first, then the one attacked, then the earliest.
    fn match_kills(&mut self, sight: &dyn Sight, now: f64, out: &mut Vec<CombatEvent>) {
        let mut i = 0;
        while i < self.notices.len() {
            let text = self.notices[i].text.clone();
            let target = self.target.map(|(t, _)| t);
            let best = self
                .deaths
                .iter()
                .enumerate()
                .filter(|(_, d)| !d.name.is_empty() && text.contains(d.name.as_str()))
                .min_by_key(|(j, d)| (!self.struck.contains_key(&d.id), target != Some(d.id), *j))
                .map(|(j, _)| j);
            if let Some(j) = best {
                let d = self.deaths.remove(j);
                self.notices.remove(i);
                self.kills += 1;
                out.push(CombatEvent::Kill {
                    id: d.id,
                    name: d.name,
                    own: true,
                });
            } else {
                i += 1;
            }
        }
        // A death no notice claimed in time was someone else's kill.
        let (gone, kept): (Vec<Death>, Vec<Death>) = std::mem::take(&mut self.deaths)
            .into_iter()
            .partition(|d| now - d.at >= KILL_WAIT || now < d.at);
        self.deaths = kept;
        for d in gone {
            out.push(CombatEvent::Kill {
                id: d.id,
                name: d.name,
                own: false,
            });
        }
        self.notices
            .retain(|n| now - n.at < KILL_WAIT && now >= n.at);
        self.dead.retain(|id| sight.is_creature(*id));
    }
}

/// The damage type a spell line's verb names, as the game's hit adjectives give them.
fn verb_type(verb: &str, plural: bool) -> Option<DamageType> {
    use pyreal_client_model::combat::combat_hit_adjectives;
    let masks = [0x1, 0x2, 0x4, 0x8, 0x10, 0x20, 0x40, 0x80, 0x400];
    for m in masks {
        for p in [0.05, 0.2, 0.4, 0.9] {
            let (one, many) = combat_hit_adjectives(m, p);
            if (if plural { many } else { one }) == verb {
                return Some(DamageType::from_mask(m));
            }
        }
    }
    None
}

/// "You incinerate Carpenter Wasp for 19 points with Flame Bolt I." and "With Harm Other I you
/// drain 5 points of health from Brown Rabbit.": the monster, the amount, the spell and the type.
fn blow_dealt(text: &str) -> Option<(String, u32, String, DamageType)> {
    if let Some(r) = text.strip_prefix("With ") {
        let (spell, r) = r.split_once(" you drain ")?;
        let (amount, r) = r.split_once(" points of ")?;
        let (_, name) = r.split_once(" from ")?;
        let name = name.trim_end_matches('.');
        return Some((
            name.to_owned(),
            amount::read(amount)?,
            spell.to_owned(),
            DamageType::Drain,
        ));
    }
    let r = text.strip_prefix("You ")?;
    let (verb, r) = r.split_once(' ')?;
    let dt = verb_type(verb, false)?;
    let (name, r) = r.rsplit_once(" for ")?;
    let (amount, r) = r.split_once(" points with ")?;
    let spell = r.split('.').next()?;
    Some((name.to_owned(), amount::read(amount)?, spell.to_owned(), dt))
}

/// "+Delwyn singes you for 13 points with Flame Bolt I.": the caster, the amount, the spell and
/// the type.
fn blow_taken(text: &str) -> Option<(String, u32, String, DamageType)> {
    let (head, r) = text.split_once(" you for ")?;
    let (name, verb) = head.rsplit_once(' ')?;
    let dt = verb_type(verb, true)?;
    let (amount, r) = r.split_once(" points with ")?;
    let spell = r.split('.').next()?;
    Some((name.to_owned(), amount::read(amount)?, spell.to_owned(), dt))
}

#[cfg(test)]
mod tests;
