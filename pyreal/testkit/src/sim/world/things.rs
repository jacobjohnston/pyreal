//! The simulated world's things beyond the fight: wields and their requirements, the shield and
//! the off hand; chests that lock, take keys, refill and re-lock; house storage; lava and acid;
//! other players walking about; recalls through the server; spell components in the pack; and
//! potions' shared cooldowns. ACE's rules, simplified.

use pyreal_client_model::Request;
use pyreal_primitives::{ObjectId, Position};
use pyreal_rules::weenie::{bitfield, item_type};

use super::{apart, here, refusal, toward, use_done, Drop, Happening, World};
use crate::plugins::{ui_event, PluginRun, ScriptedObject, SCRIPTED_PLAYER};

/// The equip masks a wield is judged by.
pub mod slot {
    pub const MELEE: u32 = 0x0010_0000;
    pub const SHIELD: u32 = 0x0020_0000;
    pub const LAUNCHER: u32 = 0x0040_0000;
    pub const AMMO: u32 = 0x0080_0000;
    pub const HELD: u32 = 0x0100_0000;
    pub const TWO_HANDED: u32 = 0x0200_0000;
}

/// The property numbers the server reads.
mod prop {
    /// Bool: locked.
    pub const LOCKED: u32 = 3;
    /// String: the lock's code, and a key's.
    pub const LOCK_CODE: u32 = 12;
    pub const KEY_CODE: u32 = 13;
    /// Int: wield requirement kind, its skill, its level.
    pub const WIELD_REQUIREMENTS: u32 = 158;
    pub const WIELD_SKILL: u32 = 159;
    pub const WIELD_DIFFICULTY: u32 = 160;
    /// Int: shared cooldown id; float: its length.
    pub const SHARED_COOLDOWN: u32 = 280;
    pub const COOLDOWN_DURATION: u32 = 167;
}

/// More of the server's error codes.
mod error {
    pub const CONFLICTING_LOCATION: u32 = 0x03F3;
    pub const LEVEL_TOO_LOW: u32 = 0x0420;
    pub const SKILL_TOO_LOW: u32 = 0x0468;
    pub const LOCK_ALREADY_UNLOCKED: u32 = 0x04AF;
}

/// The recall spells' ids, for an item that casts one.
const RECALL_SPELLS: [u16; 4] = [48, 1635, 2645, 2647];

/// A chest: locked or not, refilling and re-locking a while after it was first opened.
#[derive(Debug, Clone)]
pub struct Chest {
    pub id: u32,
    pub name: String,
    /// It locks again when it resets.
    pub default_locked: bool,
    /// Seconds from its first opening to its reset.
    pub reset: f64,
    /// What it holds after each reset.
    pub loot: Vec<Drop>,
    /// House storage: the owner's, never a chest to loot.
    pub storage: bool,
    opened_at: Option<f64>,
    /// How many times it has reset.
    pub resets: u32,
}

/// A floor that hurts while the character stands on it: lava, acid.
#[derive(Debug, Clone)]
pub struct Hazard {
    pub name: String,
    pub centre: Position,
    pub radius: f64,
    pub damage: (u32, u32),
    /// Seconds between its blows.
    pub every: f64,
    /// What the server says of a blow, `%i` the amount (a hot spot's own line); else "You suffer
    /// N points of damage from the {name}!".
    pub talk: Option<String>,
}

/// A pressure plate: stepping on it opens its door.
#[derive(Debug, Clone)]
pub struct Plate {
    pub at: Position,
    pub door: u32,
    /// Stood on now: it opens the door once a step.
    pressed: bool,
}

/// How near a plate's middle the character steps on it, metres.
const PLATE_REACH: f64 = 0.75;

/// Another player walking a loop of map coordinates, and fighting what it meets when it hunts.
#[derive(Debug, Clone)]
pub struct Walker {
    pub id: u32,
    pub name: String,
    pub path: Vec<(f64, f64)>,
    /// Metres a second.
    pub speed: f64,
    pub hunts: bool,
    next: usize,
    at: Option<Position>,
    fighting: Option<(u32, f64)>,
}

/// Whether `o` is a container with a lock.
#[must_use]
pub fn has_lock(o: &ScriptedObject) -> bool {
    o.obj_type & item_type::CONTAINER != 0 && o.strings.iter().any(|(k, _)| *k == prop::LOCK_CODE)
}

/// Whether `o` is a locked container.
#[must_use]
pub fn locked(o: &ScriptedObject) -> bool {
    o.obj_type & item_type::CONTAINER != 0 && o.bools.iter().any(|(k, v)| *k == prop::LOCKED && *v)
}

/// Whether `o` is an item that casts a recall when used.
#[must_use]
pub fn recall_item(o: &ScriptedObject) -> bool {
    o.obj_type & item_type::CREATURE == 0 && o.spell_id.is_some_and(|s| RECALL_SPELLS.contains(&s))
}

/// The skill a wield requirement's skill number names.
fn skill_name(id: i32) -> &'static str {
    match id {
        6 => "Melee Defense",
        7 => "Missile Defense",
        15 => "Magic Defense",
        21 => "Healing",
        31 => "Creature Enchantment",
        32 => "Item Enchantment",
        33 => "Life Magic",
        34 => "War Magic",
        41 => "Two Handed Combat",
        43 => "Void Magic",
        44 => "Heavy Weapons",
        45 => "Light Weapons",
        46 => "Finesse Weapons",
        47 => "Missile Weapons",
        48 => "Shield",
        _ => "",
    }
}

fn int(o: &ScriptedObject, k: u32) -> Option<i32> {
    o.ints.iter().find(|(x, _)| *x == k).map(|(_, v)| *v)
}

fn string(o: &ScriptedObject, k: u32) -> Option<&str> {
    o.strings
        .iter()
        .find(|(x, _)| *x == k)
        .map(|(_, v)| v.as_str())
}

/// What a wielded item takes both hands or the shield's place from: a two-hander, a launcher, a
/// caster.
fn needs_the_off_hand(o: &ScriptedObject, slot: u32) -> bool {
    let at = slot | o.locations.unwrap_or(0);
    at & (slot::TWO_HANDED | slot::LAUNCHER | slot::HELD) != 0 && at & slot::SHIELD == 0
}

impl World {
    /// The requests this file answers: whether it took `r`.
    pub(super) fn request_more(&mut self, run: &mut PluginRun, r: &Request, now: f64) -> bool {
        let of = |run: &PluginRun, id: ObjectId| run.sim_object(id.0).cloned();
        match r {
            Request::GetAndWieldItem(m) => {
                self.wield(run, m.item.0, m.slot, now);
                true
            }
            Request::TeleToLifestone(_) => {
                if self.busy() {
                    run.reply_after(self.timings.reply, use_done(refusal::TOO_BUSY));
                } else {
                    run.reply_after(
                        self.timings.reply,
                        ui_event(&pyreal_protocol::comms::CommunicationTextboxString {
                            text: format!("{} is recalling to the lifestone.", self.me.name),
                            text_type: 0,
                        }),
                    );
                    self.acts
                        .push((now + self.timings.lifestone, super::Act::ToLifestone));
                }
                true
            }
            Request::UseWithTargetEvent(m)
                if of(run, m.object).is_some_and(|o| o.obj_type & item_type::KEY != 0)
                    && of(run, m.target).is_some_and(|o| has_lock(&o)) =>
            {
                self.key_on(run, m.object.0, m.target.0, now);
                true
            }
            Request::UseEvent(m) if of(run, m.object).is_some_and(|o| locked(&o)) => {
                let name = of(run, m.object).map(|o| o.name).unwrap_or_default();
                run.reply_after(
                    self.timings.reply,
                    ui_event(&pyreal_protocol::comms::CommunicationTransientString {
                        text: format!("The {name} is locked"),
                    }),
                );
                run.reply_after(self.timings.reply, use_done(0));
                true
            }
            Request::UseEvent(m)
                if of(run, m.object).is_some_and(|o| o.obj_type & item_type::PORTAL != 0) =>
            {
                self.use_portal(run, m.object.0, now);
                true
            }
            Request::UseEvent(m) if of(run, m.object).is_some_and(|o| recall_item(&o)) => {
                if self.busy() {
                    run.reply_after(self.timings.reply, use_done(refusal::TOO_BUSY));
                } else {
                    self.acts.push((
                        now + self.timings.cast,
                        super::Act::Drink { item: m.object.0 },
                    ));
                }
                true
            }
            _ => false,
        }
    }

    /// A wield: refused for a requirement unmet or a hand already taken, else worn.
    fn wield(&mut self, run: &mut PluginRun, item: u32, at: u32, now: f64) {
        let reply = self.timings.reply;
        let Some(o) = run.sim_object(item).cloned() else {
            run.reply_after(reply, failed(item, error::CONFLICTING_LOCATION));
            return;
        };
        let unmet = match (
            int(&o, prop::WIELD_REQUIREMENTS),
            int(&o, prop::WIELD_SKILL),
            int(&o, prop::WIELD_DIFFICULTY),
        ) {
            (Some(1 | 2), Some(skill), Some(need)) => {
                (self.me.skill(skill_name(skill)) < f64::from(need)).then_some(error::SKILL_TOO_LOW)
            }
            (Some(7), _, Some(need)) => (self.me.level < need).then_some(error::LEVEL_TOO_LOW),
            _ => None,
        };
        let held: Vec<(u32, u32)> = self.wielded.iter().map(|(i, s)| (*i, *s)).collect();
        let held_obj = |id: u32| run.sim_object(id).cloned();
        let conflict = if at & slot::SHIELD != 0 {
            held.iter()
                .any(|(i, s)| held_obj(*i).is_some_and(|w| needs_the_off_hand(&w, *s)))
        } else if needs_the_off_hand(&o, at) {
            held.iter().any(|(_, s)| s & slot::SHIELD != 0)
        } else {
            false
        };
        if let Some(code) = unmet.or(conflict.then_some(error::CONFLICTING_LOCATION)) {
            self.note(now, Happening::Refused { code });
            run.reply_after(reply, failed(item, code));
            return;
        }
        self.wielded.retain(|_, s| *s & at == 0);
        self.wielded.insert(item, at);
        run.reply_after(
            reply,
            ui_event(&pyreal_protocol::objects::ItemWearItem {
                item: ObjectId(item),
                slot: at,
            }),
        );
    }

    /// A key used on a chest: unlocked when it fits.
    fn key_on(&mut self, run: &mut PluginRun, key: u32, chest: u32, now: f64) {
        let reply = self.timings.reply;
        let (Some(k), Some(c)) = (run.sim_object(key).cloned(), run.sim_object(chest).cloned())
        else {
            run.reply_after(reply, use_done(0));
            return;
        };
        if !locked(&c) {
            self.note(
                now,
                Happening::Refused {
                    code: error::LOCK_ALREADY_UNLOCKED,
                },
            );
            run.reply_after(
                reply,
                ui_event(&pyreal_protocol::comms::CommunicationWeenieError {
                    error_type: error::LOCK_ALREADY_UNLOCKED,
                }),
            );
            run.reply_after(reply, use_done(error::LOCK_ALREADY_UNLOCKED));
            return;
        }
        let text = if string(&k, prop::KEY_CODE).is_some()
            && string(&k, prop::KEY_CODE) == string(&c, prop::LOCK_CODE)
        {
            self.set_locked(run, chest, false);
            format!("You unlock the {}.", c.name)
        } else {
            format!("The {} doesn't fit this lock.", k.name)
        };
        run.reply_after(
            reply,
            ui_event(&pyreal_protocol::comms::CommunicationTextboxString { text, text_type: 0 }),
        );
        run.reply_after(reply, use_done(0));
    }

    fn set_locked(&mut self, run: &mut PluginRun, id: u32, on: bool) {
        if let Some(o) = run.sim_object_mut(id) {
            o.bools.retain(|(k, _)| *k != prop::LOCKED);
            o.bools.push((prop::LOCKED, on));
        }
        self.bool_sequence = self.bool_sequence.wrapping_add(1);
        run.reply_after(
            0.0,
            ui_event(&pyreal_protocol::qualities::QualitiesUpdateBool(
                pyreal_protocol::qualities::PublicUpdate {
                    sequence: self.bool_sequence,
                    object: ObjectId(id),
                    property_id: prop::LOCKED,
                    value: i32::from(on),
                },
            )),
        );
    }

    /// A chest, filled, in the world at map coordinates `(ns, ew)`: locked with `code` when given.
    pub fn add_chest(
        &mut self,
        run: &mut PluginRun,
        name: &str,
        at: (f64, f64),
        code: Option<&str>,
        reset: f64,
        loot: Vec<Drop>,
    ) -> u32 {
        let id = self.new_id();
        let mut o = ScriptedObject {
            id,
            name: name.to_owned(),
            obj_type: item_type::CONTAINER,
            bitfield: bitfield::OPENABLE | bitfield::STUCK,
            place: Some(at),
            ..ScriptedObject::default()
        };
        if let Some(c) = code {
            o.strings.push((prop::LOCK_CODE, c.to_owned()));
            o.bools.push((prop::LOCKED, true));
        }
        run.spawn(vec![o]);
        self.chests.insert(
            id,
            Chest {
                id,
                name: name.to_owned(),
                default_locked: code.is_some(),
                reset,
                loot,
                storage: false,
                opened_at: None,
                resets: 0,
            },
        );
        self.fill(run, id);
        id
    }

    /// The character's house storage at `(ns, ew)`, holding `items`: never a chest to loot.
    pub fn add_storage(
        &mut self,
        run: &mut PluginRun,
        at: (f64, f64),
        items: Vec<ScriptedObject>,
    ) -> u32 {
        let id = self.new_id();
        let mut all = vec![ScriptedObject {
            id,
            name: "Storage".into(),
            obj_type: item_type::CONTAINER,
            bitfield: bitfield::OPENABLE | bitfield::STUCK,
            place: Some(at),
            class: 9686,
            ..ScriptedObject::default()
        }];
        for mut i in items {
            i.container = Some(id);
            i.place = None;
            all.push(i);
        }
        run.spawn(all);
        self.chests.insert(
            id,
            Chest {
                id,
                name: "Storage".into(),
                default_locked: false,
                reset: f64::INFINITY,
                loot: Vec::new(),
                storage: true,
                opened_at: None,
                resets: 0,
            },
        );
        id
    }

    /// A chest's contents made again from its loot.
    fn fill(&mut self, run: &mut PluginRun, id: u32) {
        let Some(c) = self.chests.get(&id).cloned() else {
            return;
        };
        let mut items = Vec::new();
        for d in &c.loot {
            if self.rng.chance(d.chance) {
                let mut item = d.item.clone();
                item.id = self.new_id();
                item.container = Some(id);
                item.place = None;
                items.push(item);
            }
        }
        run.spawn(items);
    }

    /// A container used: a chest's reset clock starts at its first opening.
    pub(super) fn chest_used(&mut self, id: u32, now: f64) {
        if let Some(c) = self.chests.get_mut(&id) {
            c.opened_at.get_or_insert(now);
        }
    }

    /// Chests whose reset is due: what is left goes, the loot comes again, and the lock closes.
    pub(super) fn reset_chests(&mut self, run: &mut PluginRun, now: f64) {
        let due: Vec<u32> = self
            .chests
            .values()
            .filter(|c| c.opened_at.is_some_and(|t| now >= t + c.reset))
            .map(|c| c.id)
            .collect();
        for id in due {
            // ACE closes an open chest on its reset and tells whoever was looking in.
            run.reply_after(
                0.0,
                ui_event(&pyreal_protocol::objects::ItemStopViewingObjectContents {
                    object: ObjectId(id),
                }),
            );
            let left: Vec<u32> = run
                .scripted_objects()
                .iter()
                .filter(|o| o.container == Some(id))
                .map(|o| o.id)
                .collect();
            for i in left {
                run.remove(i);
            }
            self.fill(run, id);
            let relock = self.chests.get(&id).is_some_and(|c| c.default_locked);
            if relock {
                self.set_locked(run, id, true);
            }
            if let Some(c) = self.chests.get_mut(&id) {
                c.opened_at = None;
                c.resets += 1;
            }
        }
    }

    /// A floor that hurts at `(ns, ew)`, `radius` metres across.
    pub fn add_hazard(&mut self, name: &str, at: (f64, f64), radius: f64, damage: (u32, u32)) {
        if let Some(centre) = pyreal_plugin_host::places::from_coords(at.0, at.1, 0.0) {
            self.hazards.push(Hazard {
                name: name.to_owned(),
                centre,
                radius,
                damage,
                every: 1.0,
                talk: None,
            });
        }
    }

    /// A floor that hurts at `at` (indoors too), `radius` metres across: `damage` every `every`
    /// seconds, said with `talk` (`%i` the amount).
    pub fn add_hazard_at(
        &mut self,
        name: &str,
        at: Position,
        radius: f64,
        damage: (u32, u32),
        every: f64,
        talk: Option<String>,
    ) {
        self.hazards.push(Hazard {
            name: name.to_owned(),
            centre: at,
            radius,
            damage,
            every,
            talk,
        });
    }

    /// A door at `at` (indoors too), with the id `id`: `shut` to a hand (locked, or opened only
    /// from a lever).
    pub fn add_door_at(
        &mut self,
        run: &mut PluginRun,
        id: u32,
        name: &str,
        at: Position,
        shut: bool,
    ) {
        run.spawn(vec![ScriptedObject {
            id,
            name: name.to_owned(),
            door: Some(crate::plugins::ScriptedDoor { locked: shut }),
            ..ScriptedObject::default()
        }]);
        let places = run.places_mut();
        places.objects.insert(id, at);
        places.closed_doors.insert(id, at);
        if shut {
            places.locked_doors.insert(id);
        }
    }

    /// A lever at `at` that opens the door `door`.
    pub fn add_lever_at(
        &mut self,
        run: &mut PluginRun,
        id: u32,
        name: &str,
        at: Position,
        door: u32,
    ) {
        run.spawn(vec![ScriptedObject {
            id,
            name: name.to_owned(),
            obj_type: item_type::MISC,
            bitfield: bitfield::STUCK,
            opens: Some(door),
            ..ScriptedObject::default()
        }]);
        run.places_mut().objects.insert(id, at);
    }

    /// A pressure plate at `at` that opens the door `door` when stepped on.
    pub fn add_plate(&mut self, run: &mut PluginRun, id: u32, name: &str, at: Position, door: u32) {
        run.spawn(vec![ScriptedObject {
            id,
            name: name.to_owned(),
            obj_type: item_type::MISC,
            bitfield: bitfield::STUCK,
            ..ScriptedObject::default()
        }]);
        run.places_mut().objects.insert(id, at);
        self.plates.push(Plate {
            at,
            door,
            pressed: false,
        });
    }

    /// The character stepping onto a plate opens its door.
    pub(super) fn press_plates(&mut self, run: &mut PluginRun) {
        if self.plates.is_empty() {
            return;
        }
        let me = here(run);
        for p in &mut self.plates {
            let on = me.is_some_and(|m| {
                let (across, up) = apart(&m, &p.at);
                across <= PLATE_REACH && up <= 1.5
            });
            if on && !p.pressed {
                run.open_door(p.door);
            }
            p.pressed = on;
        }
    }

    /// The character standing on lava or acid is hurt, with the game's line.
    pub(super) fn hurt_by_floors(&mut self, run: &mut PluginRun, now: f64) {
        if self.hazards.is_empty() || now < self.next_hazard || !self.me.alive() {
            return;
        }
        let Some(me) = here(run) else {
            return;
        };
        let Some(h) = self
            .hazards
            .iter()
            .find(|h| {
                let (across, up) = apart(&me, &h.centre);
                across <= h.radius && up <= 2.0
            })
            .cloned()
        else {
            return;
        };
        self.next_hazard = now + h.every;
        self.on_hazard += h.every;
        self.hazard_blows.push((now, me));
        let n = self.rng.int(h.damage.0, h.damage.1);
        let text = h.talk.as_ref().map_or_else(
            || format!("You suffer {n} points of damage from the {}!", h.name),
            |t| t.replace("%i", &n.to_string()),
        );
        run.reply_after(
            0.0,
            ui_event(&pyreal_protocol::comms::CommunicationTextboxString { text, text_type: 0 }),
        );
        self.me.vitals[0].cur = (self.me.vitals[0].cur - f64::from(n)).max(0.0);
        self.note(
            now,
            Happening::Hit {
                by: h.name.clone(),
                damage: f64::from(n),
            },
        );
        self.say_vital(run, 0);
        if self.me.vitals[0].cur <= 0.0 {
            self.die(run, &h.name, now);
        }
    }

    /// Another player named `name` walking the loop `path` at `speed` metres a second; one that
    /// `hunts` kills the monsters it walks into.
    pub fn add_walker(
        &mut self,
        run: &mut PluginRun,
        name: &str,
        path: Vec<(f64, f64)>,
        speed: f64,
        hunts: bool,
    ) -> u32 {
        let id = self.new_id();
        let start = path.first().copied().unwrap_or((0.0, 0.0));
        run.spawn(vec![ScriptedObject {
            id,
            name: name.to_owned(),
            obj_type: item_type::CREATURE,
            bitfield: bitfield::PLAYER | bitfield::STUCK,
            place: Some(start),
            ..ScriptedObject::default()
        }]);
        self.walkers.push(Walker {
            id,
            name: name.to_owned(),
            at: pyreal_plugin_host::places::from_coords(start.0, start.1, 0.0),
            path,
            speed,
            hunts,
            next: 1,
            fighting: None,
        });
        id
    }

    /// The other players walk on, and the hunters fight.
    pub(super) fn walk_others(&mut self, run: &mut PluginRun, now: f64, dt: f64) {
        let mut kills = Vec::new();
        for w in &mut self.walkers {
            let Some(at) = w.at else {
                continue;
            };
            if w.hunts {
                if let Some((mob, since)) = w.fighting {
                    if !self.mobs.get(&mob).is_some_and(|m| m.hp > 0.0) {
                        w.fighting = None;
                    } else if now - since >= 3.0 {
                        kills.push((mob, w.name.clone()));
                        w.fighting = None;
                    }
                    continue;
                }
                if let Some(m) = self
                    .mobs
                    .values()
                    .find(|m| m.hp > 0.0 && apart(&at, &m.at).0 <= 4.0)
                {
                    w.fighting = Some((m.id, now));
                    continue;
                }
            }
            let Some(&(ns, ew)) = w.path.get(w.next % w.path.len().max(1)) else {
                continue;
            };
            let Some(to) = pyreal_plugin_host::places::from_coords(ns, ew, 0.0) else {
                continue;
            };
            let moved = toward(&at, &to, w.speed * dt);
            if apart(&moved, &to).0 < 0.5 {
                w.next = (w.next + 1) % w.path.len().max(1);
            }
            w.at = Some(moved);
            run.places_mut().objects.insert(w.id, moved);
        }
        for (mob, by) in kills {
            self.killed_by_other(run, mob, &by, now);
        }
    }

    /// One arrow, bolt or dart of the ammunition on, shot.
    pub(super) fn spend_ammo(&mut self, run: &mut PluginRun) {
        let on = self
            .wielded
            .iter()
            .find(|(_, s)| **s & slot::AMMO != 0)
            .map(|(i, _)| *i)
            .or_else(|| {
                run.scripted_objects()
                    .iter()
                    .find(|o| o.worn && o.locations.unwrap_or(0) & slot::AMMO != 0)
                    .map(|o| o.id)
            });
        let Some(id) = on else {
            return;
        };
        let last = run.sim_object(id).is_none_or(|o| o.stack.unwrap_or(1) <= 1);
        self.use_one(run, id);
        if last {
            self.wielded.remove(&id);
            if let Some(o) = run.sim_object_mut(id) {
                o.worn = false;
            }
        }
    }

    /// The spell components left in the pack.
    #[must_use]
    pub fn pack_components_left(&self, run: &PluginRun) -> u32 {
        self.pack_components(run)
    }

    /// The spell components in the pack.
    pub(super) fn pack_components(&self, run: &PluginRun) -> u32 {
        run.scripted_objects()
            .iter()
            .filter(|o| {
                o.container == Some(SCRIPTED_PLAYER)
                    && o.obj_type & item_type::SPELL_COMPONENTS != 0
            })
            .map(|o| u32::from(o.stack.unwrap_or(1)))
            .sum()
    }

    /// One component burned from the first stack.
    pub(super) fn burn_component(&mut self, run: &mut PluginRun) {
        let first = run
            .scripted_objects()
            .iter()
            .filter(|o| {
                o.container == Some(SCRIPTED_PLAYER)
                    && o.obj_type & item_type::SPELL_COMPONENTS != 0
            })
            .map(|o| o.id)
            .min();
        if let Some(id) = first {
            self.use_one(run, id);
        }
    }

    /// The last of item `id` used up: a wielded one first goes back into the pack (its slot
    /// cleared, as ACE's dequip clears it), then it is removed. The client takes it out of its
    /// tables from those messages.
    fn used_up(&mut self, run: &mut PluginRun, id: u32) {
        let wielded =
            self.wielded.remove(&id).is_some() || run.sim_object(id).is_some_and(|o| o.worn);
        if wielded {
            run.reply_after(
                0.0,
                ui_event(&pyreal_protocol::objects::ItemServerSaysContainId {
                    item: ObjectId(id),
                    container: ObjectId(SCRIPTED_PLAYER),
                    slot: 0,
                    container_properties: 0,
                }),
            );
        }
        run.reply_after(
            0.0,
            ui_event(&pyreal_protocol::objects::ItemServerSaysRemove {
                object: ObjectId(id),
            }),
        );
        run.forget(id);
    }

    /// One of the stack `id` used up: the stack goes down, or the item goes.
    pub(super) fn use_one(&mut self, run: &mut PluginRun, id: u32) {
        let Some(o) = run.sim_object(id).cloned() else {
            return;
        };
        let n = o.stack.unwrap_or(1);
        if n <= 1 {
            self.used_up(run, id);
            return;
        }
        let left = n - 1;
        let each = o.value / u32::from(n).max(1);
        if let Some(x) = run.sim_object_mut(id) {
            x.stack = Some(left);
            x.value = each * u32::from(left);
        }
        self.stack_sequence = self.stack_sequence.wrapping_add(1);
        run.reply_after(
            0.0,
            ui_event(&pyreal_protocol::items::ItemUpdateStackSize {
                sequence: self.stack_sequence,
                item: ObjectId(id),
                amount: u32::from(left),
                new_value: each * u32::from(left),
            }),
        );
    }

    /// A portal at `(ns, ew)` named `name`, sending to `to`: used within 5 m, it sends the
    /// character there through portal space.
    pub fn add_portal(
        &mut self,
        run: &mut PluginRun,
        name: &str,
        at: (f64, f64),
        to: (f64, f64),
    ) -> u32 {
        let id = self.new_id();
        run.spawn(vec![ScriptedObject {
            id,
            name: name.to_owned(),
            obj_type: item_type::PORTAL,
            bitfield: bitfield::STUCK,
            place: Some(at),
            useability: Some(0x0020),
            class: 0x1234,
            ..ScriptedObject::default()
        }]);
        // Present in the world's physics, as every object the server places is: the walks keep
        // out of a portal's ring by the portals there.
        run.world_mut().tables.physics.insert(
            pyreal_primitives::ObjectId(id),
            pyreal_client_model::objects::PhysicsPresence {
                cell: None,
                state: 0,
                parent: None,
                setup_id: 0,
            },
        );
        run.places_mut().portals.insert(id);
        self.portals.insert(id, (to, 5.0));
        id
    }

    /// A portal used: too far, the use ends; else portal space and the far side. One in sight
    /// a little way off is walked to first, as the server's move-to does for a use out of reach
    /// (the walk itself is not timed here).
    fn use_portal(&mut self, run: &mut PluginRun, id: u32, now: f64) {
        /// How far off a used portal the server walks the character over, metres.
        const WALKED_OVER: f64 = 20.0;
        let reply = self.timings.reply;
        let Some(((ns, ew), reach)) = self.portals.get(&id).copied() else {
            run.reply_after(reply, use_done(0));
            return;
        };
        let near = match (here(run), run.places().objects.get(&id)) {
            (Some(a), Some(b)) => apart(&a, b).0 <= reach.max(WALKED_OVER),
            _ => false,
        };
        if !near {
            self.note(
                now,
                Happening::Refused {
                    code: refusal::ACTION_CANCELLED,
                },
            );
            run.reply_after(reply, use_done(refusal::ACTION_CANCELLED));
            return;
        }
        let name = run
            .sim_object(id)
            .map(|o| o.name.clone())
            .unwrap_or_default();
        run.reply_after(reply, use_done(0));
        self.go_through(run, &name, (ns, ew), now);
    }

    /// The character through portal space to `(ns, ew)`, noted under `name`.
    fn go_through(&mut self, run: &mut PluginRun, name: &str, (ns, ew): (f64, f64), now: f64) {
        self.recalled.push((now, name.to_owned()));
        self.acts.clear();
        for m in self.mobs.values_mut() {
            m.aggro = false;
        }
        self.me.portal_until = Some(now + self.timings.portal);
        run.set_in_portal_space(true);
        run.places_mut().player = pyreal_plugin_host::places::from_coords(ns, ew, 0.0);
    }

    /// A recall lands: portal space, then the place it sends to.
    pub(super) fn recall(&mut self, run: &mut PluginRun, name: &str, now: f64) {
        let to = self.recalls.get(name).copied().or_else(|| {
            (name.contains("Lifestone") || name.contains("Life Stone")).then_some(self.me.lifestone)
        });
        let Some((ns, ew)) = to else {
            run.reply_after(
                0.0,
                ui_event(&pyreal_protocol::comms::CommunicationTransientString {
                    text: "You have no place to recall to.".into(),
                }),
            );
            return;
        };
        self.go_through(run, name, (ns, ew), now);
    }

    /// Whether the food or potion `id` is off its shared cooldown; it starts one when it is.
    pub(super) fn food_ready(&mut self, run: &mut PluginRun, id: u32, now: f64) -> bool {
        let Some(o) = run.sim_object(id).cloned() else {
            return true;
        };
        let Some(secs) = o
            .floats
            .iter()
            .find(|(k, _)| *k == prop::COOLDOWN_DURATION)
            .map(|(_, v)| *v)
        else {
            return true;
        };
        let key = int(&o, prop::SHARED_COOLDOWN).unwrap_or(-i32::try_from(o.class).unwrap_or(0));
        if self.cooldowns.get(&key).is_some_and(|t| now < *t) {
            self.note(now, Happening::Refused { code: 0 });
            run.reply_after(
                self.timings.reply,
                ui_event(&pyreal_protocol::comms::CommunicationTransientString {
                    text: "You have used this item too recently".into(),
                }),
            );
            run.reply_after(self.timings.reply, use_done(0));
            return false;
        }
        self.cooldowns.insert(key, now + secs);
        true
    }
}

/// The server's refusal of a wield or a move.
fn failed(item: u32, reason: u32) -> pyreal_client_net::client_session::SessionEvent {
    ui_event(
        &pyreal_protocol::objects::CharacterServerSaysAttemptFailed {
            object: ObjectId(item),
            reason,
        },
    )
}
