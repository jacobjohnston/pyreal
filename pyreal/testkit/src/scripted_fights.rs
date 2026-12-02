//! The scripted world's fights: a swing, a shot or a bolt at a creature with health lands as the
//! server tells it (the attacker's notice, the health answer), a cleave hits the creatures near
//! the target too, and a creature whose health runs out dies as the server tells a death (the
//! killer's notice, the death motion), then leaves a corpse with its loot in it.

use std::collections::{BTreeMap, VecDeque};

use pyreal_client_net::client_session::SessionEvent;
use pyreal_primitives::{ObjectId, Position};
use pyreal_protocol::Opcode;

use crate::plugins::{ui_event, ScriptedObject};

/// A death waiting for its corpse: when, the creature, its name and where it lay (map
/// coordinates).
pub(crate) type Body = (f64, u32, String, Option<(f64, f64)>);

/// What the scripted server does with the character's fights.
#[derive(Debug, Clone)]
pub struct ScriptedFights {
    /// The damage of a blow.
    pub blow: u32,
    /// A swing also hits each creature within this many metres of its target (0: none).
    pub cleave: f32,
    /// Debuffs cast at a creature it resists, in order; then they land.
    pub resists: VecDeque<bool>,
    /// How long after a death its corpse appears, in seconds.
    pub corpse_after: f64,
    /// Each corpse holds one of these, its value.
    pub loot: Option<(String, u32)>,
    /// Each creature's health, `(current, most)`, by id.
    hp: BTreeMap<u32, (i32, i32)>,
    /// Deaths waiting for their corpses: when, the creature, its name and where it lay.
    pub(crate) bodies: VecDeque<Body>,
    /// Corpses made so far.
    corpses: u32,
    /// Every blow landed, by the creature's id, in order.
    pub struck: Vec<u32>,
}

impl ScriptedFights {
    /// Blows of `blow`, no cleave, every debuff landing, corpses a second after a death.
    #[must_use]
    pub fn new(blow: u32) -> Self {
        Self {
            blow,
            cleave: 0.0,
            resists: VecDeque::new(),
            corpse_after: 1.0,
            loot: None,
            hp: BTreeMap::new(),
            bodies: VecDeque::new(),
            corpses: 0,
            struck: Vec::new(),
        }
    }

    /// A creature's health, from its scripted health the first time it is struck.
    fn health(&mut self, o: &ScriptedObject) -> Option<(i32, i32)> {
        if let Some(h) = self.hp.get(&o.id) {
            return Some(*h);
        }
        let (cur, most) = o.health?;
        let h = (
            i32::try_from(cur).unwrap_or(i32::MAX),
            i32::try_from(most.max(1)).unwrap_or(i32::MAX),
        );
        self.hp.insert(o.id, h);
        Some(h)
    }

    /// Whether `o` is a creature that can be fought.
    fn foe(o: &ScriptedObject) -> bool {
        o.obj_type & pyreal_rules::weenie::item_type::CREATURE != 0 && o.health.is_some()
    }

    /// A blow at `target` (and, for a swing, those the cleave takes): the server's answers, each
    /// with its delay. `spell` names a bolt's spell; `None` is a swing or a shot.
    pub(crate) fn strike(
        &mut self,
        objects: &[ScriptedObject],
        places: &BTreeMap<u32, Position>,
        target: u32,
        spell: Option<&str>,
        now: f64,
        delay: f64,
    ) -> Vec<(f64, SessionEvent)> {
        let Some(t) = objects.iter().find(|o| o.id == target && Self::foe(o)) else {
            return Vec::new();
        };
        let mut victims = vec![t];
        if spell.is_none() && self.cleave > 0.0 {
            let at = places.get(&target);
            let mut near: Vec<(&ScriptedObject, f32)> = objects
                .iter()
                .filter(|o| o.id != target && Self::foe(o))
                .filter_map(|o| {
                    let d = pyreal_primitives::position::distance(at?, places.get(&o.id)?);
                    (d <= self.cleave).then_some((o, d))
                })
                .collect();
            near.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.id.cmp(&b.0.id)));
            victims.extend(near.into_iter().map(|(o, _)| o));
        }
        let mut out = Vec::new();
        for v in victims {
            let Some((cur, most)) = self.health(v) else {
                continue;
            };
            if cur <= 0 {
                continue;
            }
            let blow = i32::try_from(self.blow).unwrap_or(i32::MAX);
            let left = (cur - blow).max(0);
            self.hp.insert(v.id, (left, most));
            self.struck.push(v.id);
            #[allow(clippy::cast_precision_loss)]
            let share = f64::from(blow.min(cur)) / f64::from(most);
            match spell {
                None => out.push((
                    delay,
                    ui_event(&pyreal_protocol::combat::AttackerNotification {
                        defender_name: v.name.clone(),
                        damage_type: 0x1,
                        percent: share,
                        damage: self.blow,
                        ..Default::default()
                    }),
                )),
                Some(s) => out.push((
                    delay,
                    ui_event(&pyreal_protocol::comms::CommunicationTextboxString {
                        text: format!("You burn {} for {} points with {s}.", v.name, self.blow),
                        text_type: 7,
                    }),
                )),
            }
            #[allow(clippy::cast_precision_loss)]
            let fraction = left as f32 / most as f32;
            out.push((
                delay,
                ui_event(&pyreal_protocol::combat::CombatQueryHealthResponse {
                    object: ObjectId(v.id),
                    health: fraction,
                }),
            ));
            if left == 0 {
                out.push((
                    delay,
                    ui_event(&pyreal_protocol::combat::VictimNotificationOther {
                        message: format!("You cleave {} in twain!", v.name),
                    }),
                ));
                out.push((delay, death_motion(v.id)));
                self.bodies.push_back((
                    now + delay + self.corpse_after,
                    v.id,
                    v.name.clone(),
                    v.place,
                ));
            }
        }
        out
    }

    /// A debuff cast at `target`: the server's Magic line, landed or resisted.
    pub(crate) fn debuff(
        &mut self,
        objects: &[ScriptedObject],
        target: u32,
        spell: &str,
        delay: f64,
    ) -> Vec<(f64, SessionEvent)> {
        let Some(t) = objects.iter().find(|o| o.id == target && Self::foe(o)) else {
            return Vec::new();
        };
        let text = if self.resists.pop_front().unwrap_or(false) {
            format!("{} resists your spell", t.name)
        } else {
            format!("You cast {spell} on {}", t.name)
        };
        vec![(
            delay,
            ui_event(&pyreal_protocol::comms::CommunicationTextboxString { text, text_type: 7 }),
        )]
    }

    /// The corpse of creature `id` named `name`, and its loot.
    pub(crate) fn corpse(&mut self, name: &str, place: Option<(f64, f64)>) -> Vec<ScriptedObject> {
        use pyreal_rules::weenie::{bitfield, item_type};
        self.corpses += 1;
        let id = 0x8000_0E00 + self.corpses;
        let mut out = vec![ScriptedObject {
            id,
            name: format!("Corpse of {name}"),
            obj_type: item_type::CONTAINER,
            bitfield: bitfield::CORPSE | bitfield::OPENABLE | bitfield::STUCK,
            place,
            ..ScriptedObject::default()
        }];
        if let Some((item, value)) = &self.loot {
            out.push(ScriptedObject {
                id: id + 0x100,
                name: item.clone(),
                obj_type: item_type::MISC,
                container: Some(id),
                value: *value,
                class: (id + 0x100) & 0xFFFF,
                burden: Some(50),
                ..ScriptedObject::default()
            });
        }
        out
    }

    /// A creature's health now, `(current, most)`, once it has been struck.
    #[must_use]
    pub fn hp(&self, id: u32) -> Option<(i32, i32)> {
        self.hp.get(&id).copied()
    }
}

/// The server's death motion for creature `id`.
#[must_use]
pub fn death_motion(id: u32) -> SessionEvent {
    use pyreal_protocol::movement::{
        InterpretedMotionState, MovementBody, MovementBuffer, MovementSetObjectMovement,
    };
    let b = MovementBuffer {
        body: MovementBody {
            current_style: 0x3D,
            interpreted: Some(InterpretedMotionState {
                current_style: Some(0x3D),
                forward_command: Some(0x11),
                ..Default::default()
            }),
            ..Default::default()
        },
        ..Default::default()
    };
    let m = MovementSetObjectMovement {
        id: ObjectId(id),
        instance_sequence: 1,
        movement: MovementSetObjectMovement::encode_movement(&b).expect("the motion encodes"),
    };
    let blob = pyreal_protocol::write_blob(&m).expect("the motion encodes");
    SessionEvent::WorldObject {
        opcode: Opcode(0xF74C),
        body: blob[4..].to_vec(),
    }
}
