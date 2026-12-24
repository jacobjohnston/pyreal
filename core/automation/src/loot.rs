//! What the looter shares with the rest of the engine: salvage combining ranges, the blows at the
//! character, the walk to a container, the server's refusals and the timings they go by.
//!
//! The looter itself is the Rynth looter ([`crate::rynth_loot`]), RynthAi's ported.

use std::collections::BTreeMap;
use std::time::Duration;

use crate::activity::View;
use crate::inventory::Container;
use crate::world::Place;

/// Workmanship ranges, both ends counted, by which salvage bags of one material are combined.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Combine {
    /// The ranges for a material with none of its own.
    pub default: Vec<(u32, u32)>,
    /// Each material's own ranges.
    pub materials: BTreeMap<u32, Vec<(u32, u32)>>,
}

impl Default for Combine {
    fn default() -> Self {
        Self {
            default: vec![(1, 6), (7, 7), (8, 8), (9, 9), (10, 10)],
            materials: BTreeMap::new(),
        }
    }
}

impl Combine {
    /// The range a bag of `material` at `workmanship` falls in, if any.
    #[must_use]
    pub fn range(&self, material: u32, workmanship: f32) -> Option<(u32, u32)> {
        let ranges = self.materials.get(&material).unwrap_or(&self.default);
        // Whole workmanship, as a profile writes its ranges.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let w = workmanship.max(0.0).floor() as u32;
        ranges.iter().copied().find(|(a, b)| (*a..=*b).contains(&w))
    }
}

/// The blows at the character, and the monsters that dealt them.
#[derive(Debug, Default)]
pub(crate) struct Attacks {
    /// When each monster, by id and name, last struck, missed or cast at the character. Those of
    /// one that died are forgotten, as RynthAi's IsBeingHitByScanned counts only living ones.
    struck: BTreeMap<(Option<u32>, String), Duration>,
    /// The monsters that died, by id and name, and when: a last blow can land after the death.
    died: BTreeMap<(u32, String), Duration>,
    /// The monsters that attacked it, and when each last did.
    engaged: BTreeMap<u32, Duration>,
}

impl Attacks {
    /// Note this tick's fight events.
    pub(crate) fn note(&mut self, view: &View<'_>) {
        use pyreal_plugin_api::combat::{CombatEvent, Side};
        let now = view.now;
        for e in &view.world.combat {
            match e {
                CombatEvent::Damage {
                    side: Side::Taken,
                    other,
                    name,
                    ..
                }
                | CombatEvent::Evaded {
                    side: Side::Taken,
                    other,
                    name,
                }
                | CombatEvent::Resisted {
                    side: Side::Taken,
                    other,
                    name,
                } => {
                    // A monster Auto-Combat can't fight, as one behind a door, is given no way:
                    // the turn would go to a walk away from the corpse.
                    let threat = &view.world.threat;
                    let held = |id: &u32| {
                        let f = view.world.field.as_ref();
                        f.is_some_and(|f| f.monster(*id).is_some())
                    };
                    if threat.known
                        && other.is_some_and(|id| held(&id) && !threat.reachable.contains(&id))
                    {
                        continue;
                    }
                    let living = |of: &str| {
                        view.world.field.as_ref().is_some_and(|f| {
                            f.monsters.iter().any(|m| {
                                m.name == of
                                    && m.seen()
                                    && m.health.is_none_or(|h| h > 0.0)
                                    && !self.died.keys().any(|(id, _)| *id == m.id)
                            })
                        })
                    };
                    let late = self.died.keys().any(|(id, of)| match other {
                        Some(by) => by == id,
                        None => of == name && !living(of),
                    });
                    if late {
                        continue;
                    }
                    self.struck.insert((*other, name.clone()), now);
                    if let Some(id) = other {
                        self.engaged.insert(*id, now);
                    }
                }
                CombatEvent::Kill { id, name, .. } => {
                    self.engaged.remove(id);
                    self.died.insert((*id, name.clone()), now);
                    self.struck
                        .retain(|(by, of), _| by.map_or(of != name, |by| by != *id));
                }
                _ => {}
            }
        }
        self.struck
            .retain(|_, t| now.saturating_sub(*t) < ATTACKED_QUIET);
        self.died
            .retain(|_, t| now.saturating_sub(*t) < ATTACKED_QUIET);
        self.engaged
            .retain(|_, t| now.saturating_sub(*t) < ENGAGED_FOR);
    }

    /// Struck at lately by one not dead since, or a reachable monster that attacked it still
    /// standing in sight.
    pub(crate) fn attacked(&self, view: &View<'_>) -> bool {
        let now = view.now;
        if self
            .struck
            .values()
            .any(|t| now.saturating_sub(*t) < ATTACKED_QUIET)
        {
            return true;
        }
        let reachable = &view.world.threat.reachable;
        view.world.field.as_ref().is_some_and(|f| {
            f.monsters
                .iter()
                .any(|m| self.engaged.contains_key(&m.id) && m.seen() && reachable.contains(&m.id))
        })
    }
}

/// Whether `c` lies on a spot a floor hurt the character.
pub(crate) fn in_hurt(hurt: &[Place], c: &Container) -> bool {
    c.place
        .is_some_and(|p| hurt.iter().any(|h| h.distance(&p) <= HURT_NEAR))
}

/// One leg of the walk to a container.
#[derive(Debug, Clone, Copy)]
pub(crate) struct WalkLeg {
    pub(crate) to: Place,
    pub(crate) within: f32,
}

/// The walk toward `c`, ending `near` metres of it (nearer when its use radius is less): `None`
/// once it is in reach, its place is unknown or it lies where a floor hurt. A floor that hurt on
/// the way is not walked round, as RynthAi's looter walks straight to the corpse.
pub(crate) fn walk_leg(c: &Container, near: f32, hurt: &[Place]) -> Option<WalkLeg> {
    let place = c.place?;
    let within = c.use_radius.map_or(near, |r| r.min(near)).max(0.5);
    if c.distance <= within + REACH_SLACK || in_hurt(hurt, c) {
        return None;
    }
    Some(WalkLeg { to: place, within })
}

/// How long a use of a container may take: the server walks the character to it first.
pub(crate) const USE_TIMEOUT: Duration = Duration::from_secs(20);
/// How long looting waits after the policy or the client refuses an action.
pub(crate) const REFUSED_HOLD: Duration = Duration::from_secs(60);
/// How long after a blow, a miss or a spell at the character it counts as under attack.
pub(crate) const ATTACKED_QUIET: Duration = Duration::from_secs(4);
/// How long a monster that attacked the character counts as engaged with it while it stands in
/// sight.
const ENGAGED_FOR: Duration = Duration::from_secs(30);
/// How much past the walk's end a container still counts as reached, metres.
const REACH_SLACK: f32 = 0.75;
/// The most walks toward one container before the server's own walk is left to finish it.
pub(crate) const MOST_WALKS: u32 = 4;
/// How long a walk to a container may take.
pub(crate) const WALK_TIMEOUT: Duration = Duration::from_secs(60);
/// How near a spot that hurt a container counts as lying in it, metres.
const HURT_NEAR: f32 = 2.0;
/// How many times an item the server was too busy to move is sent again.
pub(crate) const BUSY_TRIES: u32 = 20;
/// How long a container waits behind a fight before the looter takes a turn, with no monster close.
pub const STARVE_AFTER: Duration = Duration::from_secs(8);

/// The refusal's code, from the `(0x....)` that ends it.
pub(crate) fn code_of(why: &str) -> Option<u32> {
    why.rsplit_once("0x")
        .and_then(|(_, c)| u32::from_str_radix(c.trim_end_matches(')'), 16).ok())
}

/// The server said the character is too busy (0x001D).
pub(crate) fn too_busy(why: &str) -> bool {
    code_of(why) == Some(0x001D)
}

/// Why the server refused to let an item go to the pack, from its refusal's code.
#[must_use]
pub fn refusal(why: &str) -> String {
    match code_of(why) {
        Some(0x0584) => "you can carry only one".into(),
        Some(0x043E) => "you finished its quest too recently".into(),
        Some(0x043F) => "you have finished its quest as many times as you can".into(),
        Some(0x0445) => "it needs a quest you have not finished".into(),
        Some(0x002A) => "it is too heavy to carry".into(),
        _ => "the server would not let it go to the pack".into(),
    }
}

/// A setting's `yes` or `no`.
///
/// # Errors
/// The value is neither.
pub fn yes_no(key: &str, value: &str) -> Result<bool, String> {
    match value.trim() {
        "yes" | "on" | "true" => Ok(true),
        "no" | "off" | "false" => Ok(false),
        _ => Err(format!("{key} takes yes or no.")),
    }
}
