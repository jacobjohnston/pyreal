//! RynthAi's Attack Through Doors (`RynthAiPlugin.AttackThroughDoors.cs`; the owner, 2026-12-11:
//! "a setting 'attack through doors' should be mandatory. If it's on and the character hasn't
//! moved or attacked in 3 seconds (running into the door) it opens it and continues").
//!
//! The character is trying to get somewhere: Auto-Combat has the turn and a target, or the
//! engine's walk holds forward. It has stood within [`STUCK_MOVED`] of one spot for [`STUCK_SECS`]
//! and nothing it swung, shot or cast in that time hit or missed. When a closed door stands in the
//! way (a fight: within [`REACH`] on the target's side; a walk: on the way ahead, as Only Doors On
//! My Path finds one) the door opener is asked for it ([`Nav::ask_door`]), Open Doors on or not.
//!
//! In a fight Auto-Combat holds while the opener is at it (`CombatHandle::hold_for_door`: nothing
//! attacked, the server's attack let go of once, or it keeps walking the character into the door
//! under the use), [`HOLD_MAX_SECS`] at most, and the opener runs on the fight's frames, which no
//! walk of the engine's runs it on ([`Nav::work_asked_door`]). When the door is open, refused or
//! cooling down, the fight goes on. It goes on at once when a monster strikes at the character or
//! stands [`AT_HAND`] on its side of the door ([`pressed`]).
//!
//! While the run is not going (stopped, paused, RynthSuite off, the player at the controls)
//! nothing is held, walked or used, and a door asked for is let go of.
//!
//! A door isn't asked for twice within [`AGAIN_SECS`], nor one the server said is locked or one
//! opened a moment ago (the opener's own memory: a use of an open door shuts it). A door only its
//! lever opens is left to the route walk, as the walk's own opener leaves it.

use crate::trace::cat_log;
use pyreal_plugin_api::LogCat;
use std::collections::BTreeMap;

use pyreal_client_runtime::frame_hook::HookFrame;
use pyreal_primitives::ObjectId;

use crate::nav::Nav;
use crate::places;

/// This long without moving and without a swing that hit or missed, seconds (`StuckAtDoorMs`).
pub const STUCK_SECS: f64 = 3.0;
/// "Not moved": within this of where the wait began, metres, across and in height.
pub const STUCK_MOVED: f64 = 0.75;
/// "Running into the door": a closed door this close, metres across the ground, about on the
/// character's level.
pub const REACH: f64 = 3.5;
pub const LEVEL: f64 = 3.0;
/// A walk: a closed door this far along the way ahead, metres.
pub const PATH_RANGE: f64 = 3.5;
/// A gap this long between watched frames starts the wait over, seconds: standing still while
/// something else had the turn (a buff, a vendor) isn't being stuck.
pub const GAP_SECS: f64 = 1.0;
/// Auto-Combat is held at most this long for one door, seconds (the opener's own limits are
/// shorter).
pub const HOLD_MAX_SECS: f64 = 12.0;
/// The same door isn't asked for again within this, seconds.
pub const AGAIN_SECS: f64 = 10.0;
/// A stuck watch looks through the doors this often at most, seconds.
pub const SCAN_EVERY: f64 = 0.25;
/// A fight's door stands this near the straight way to the target, metres (the walk's figure).
pub const ACROSS: f64 = 1.5;
/// A monster this near on the character's side of the door ends the hold, metres.
pub const AT_HAND: f64 = 3.0;
/// Who asks, in the opener's lines.
pub const WHO: &str = "Attack Through Doors";

/// What the watch reads of this frame, besides the frame itself.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Watch {
    /// The setting is on.
    pub on: bool,
    /// The run is going (`IsMacroRunning`), and the player doesn't have the controls.
    pub running: bool,
    /// Auto-Combat has the turn and a target.
    pub fighting: bool,
    /// The engine's walk holds forward.
    pub walking: bool,
    /// The monster fought.
    pub target: Option<ObjectId>,
    /// Seconds since a swing, shot or cast of the character's hit or missed; `None` when none has.
    pub since_landed: Option<f64>,
}

/// The watch's state (`_atDoor…`, `_fightDoor…`).
#[derive(Debug, Default)]
pub struct ThroughDoors {
    /// Where the wait began, world metres, and since when; `None` when not watching.
    at: (f64, f64, f64),
    still_since: Option<f64>,
    /// The last frame it watched.
    watched_at: Option<f64>,
    /// Since when Auto-Combat holds for the door.
    hold: Option<f64>,
    /// The door the opener is at for this.
    door: Option<ObjectId>,
    /// When each door was last asked for.
    asked: BTreeMap<ObjectId, f64>,
    /// When the doors were last looked through.
    scanned_at: Option<f64>,
}

/// Whether a fight can't wait for the door at `door`: `struck` (a monster struck at the character
/// a moment ago), or one of `monsters` stands within [`AT_HAND`] of `me` on its side of the door.
#[must_use]
pub fn pressed(me: (f64, f64), door: (f64, f64), struck: bool, monsters: &[(f64, f64)]) -> bool {
    struck
        || monsters.iter().any(|&(x, y)| {
            let near = ((x - me.0).powi(2) + (y - me.1).powi(2)).sqrt() <= AT_HAND;
            near && (x - door.0) * (me.0 - door.0) + (y - door.1) * (me.1 - door.1) > 0.0
        })
}

impl ThroughDoors {
    /// Whether Auto-Combat holds for a door at `now`. It ends by itself after [`HOLD_MAX_SECS`],
    /// whatever becomes of the frame that clears it.
    #[must_use]
    pub fn holds(&self, now: f64) -> bool {
        self.hold.is_some_and(|at| now - at <= HOLD_MAX_SECS)
    }

    /// The door the opener is at for this.
    #[must_use]
    pub const fn door(&self) -> Option<ObjectId> {
        self.door
    }

    /// The fight can't wait ([`pressed`]): the hold ends at once, the door still worked on.
    pub fn let_go(&mut self, now: f64) {
        if let Some(at) = self.hold.take() {
            self.still_since = None;
            cat_log!(info, "automation", LogCat::Doors, "Attack Through Doors: a monster is on the character {:.1} s into door {:08X}: the fight goes on",
                now - at,
                self.door.map_or(0, |d| d.0)
            );
        }
    }

    /// The run is not going: the hold ends and the door asked for is let go of.
    fn stand_down(&mut self, nav: &mut Nav) {
        self.hold = None;
        self.still_since = None;
        if let Some(door) = self.door.take() {
            nav.drop_asked_door(door);
        }
    }

    /// One frame, after the engine's tick has given the turn: the watch, or the hold's end; then
    /// the fight's door worked on. Answers the line for chat when a door is asked for.
    pub fn tick(&mut self, w: Watch, nav: &mut Nav, frame: &mut HookFrame<'_>) -> Option<String> {
        let now = frame.local_time;
        if !w.running {
            self.stand_down(nav);
            return None;
        }
        let said = if let Some(at) = self.hold {
            let done = nav.door_busy().is_none_or(|(_, cooling)| cooling);
            let late = now - at >= HOLD_MAX_SECS;
            if done || late || !w.running {
                self.hold = None;
                self.still_since = None;
                let open = self
                    .door
                    .is_some_and(|d| crate::reads::open(frame, d) == Some(true));
                let how = if open {
                    "is open"
                } else if late {
                    "took too long"
                } else {
                    "didn't open"
                };
                cat_log!(
                    info,
                    "automation",
                    LogCat::Doors,
                    "Attack Through Doors: door {:08X} {how} after {:.1} s: the fight goes on",
                    self.door.map_or(0, |d| d.0),
                    now - at
                );
            }
            None
        } else {
            self.watch(w, nav, frame, now)
        };
        // The door asked for, on a frame no walk runs the opener on: until the opener is done with
        // it, a cooldown included, and no longer.
        if self.door.is_some() {
            if self.hold.is_none() && nav.door_busy().is_none() {
                self.door = None;
            } else {
                nav.work_asked_door(frame);
            }
        }
        said
    }

    /// The stuck watch (`TickAttackThroughDoors`).
    fn watch(
        &mut self,
        w: Watch,
        nav: &mut Nav,
        frame: &HookFrame<'_>,
        now: f64,
    ) -> Option<String> {
        let me = frame.places.player();
        let Some(me) = me.filter(|_| {
            w.on && w.running && (w.fighting || w.walking) && !frame.session.portal_space
        }) else {
            self.still_since = None;
            return None;
        };
        let (x, y, z) = places::global(&me);
        let gap = self.watched_at.is_none_or(|t| now - t > GAP_SECS);
        self.watched_at = Some(now);
        let (ax, ay, az) = self.at;
        let moved = (z - az).abs() > STUCK_MOVED
            || ((x - ax).powi(2) + (y - ay).powi(2)).sqrt() > STUCK_MOVED;
        let Some(since) = self.still_since.filter(|_| !gap && !moved) else {
            self.at = (x, y, z);
            self.still_since = Some(now);
            return None;
        };
        if now - since < STUCK_SECS || w.since_landed.is_some_and(|s| s < STUCK_SECS) {
            return None;
        }
        // The opener is at a door already.
        if nav.door_busy().is_some() {
            return None;
        }
        if self
            .scanned_at
            .is_some_and(|t| now >= t && now - t < SCAN_EVERY)
        {
            return None;
        }
        self.scanned_at = Some(now);
        self.asked.retain(|_, t| now - *t < AGAIN_SECS);
        let door = if w.fighting {
            self.door_in_the_way(nav, frame, (x, y, z), w.target, now)
        } else {
            nav.shut_door_ahead(frame, PATH_RANGE)
                .filter(|d| !self.asked.contains_key(d))
        }?;
        if !nav.ask_door(door, WHO, now) {
            return None;
        }
        self.asked.insert(door, now);
        self.door = Some(door);
        let stuck = format!("{:.1} s on one spot with no swing landing", now - since);
        if w.fighting {
            self.hold = Some(now);
            cat_log!(info, "automation", LogCat::Doors, "Attack Through Doors: {stuck}, target {:08X}, closed door {:08X} in the way: opening it",
                w.target.map_or(0, |t| t.0),
                door.0
            );
        } else {
            cat_log!(
                info,
                "automation",
                LogCat::Doors,
                "Attack Through Doors: {stuck} on a walk, closed door {:08X} ahead: opening it",
                door.0
            );
        }
        Some("Attack Through Doors: stuck at a closed door → opening it.".to_owned())
    }

    /// A fight: the nearest closed door within [`REACH`] of `me`, on the target's side and within
    /// [`ACROSS`] of the straight way to it when the target is more than a metre off
    /// (`ClosedDoorInTheWay`).
    fn door_in_the_way(
        &self,
        nav: &Nav,
        frame: &HookFrame<'_>,
        me: (f64, f64, f64),
        target: Option<ObjectId>,
        now: f64,
    ) -> Option<ObjectId> {
        let (x, y, z) = me;
        let toward = target
            .and_then(|t| frame.places.object(t))
            .map(|p| {
                let (tx, ty, _) = places::global(&p);
                (tx - x, ty - y)
            })
            .filter(|(dx, dy)| (dx * dx + dy * dy).sqrt() > 1.0);
        frame
            .world
            .tables
            .weenies
            .iter()
            .filter(|(id, w)| {
                crate::reads::class_of(w).1 == "Door"
                    && super::combat::lever_only(w.pwd.useability) != Some(true)
                    && !nav.door_left_alone(*id, now)
                    && !self.asked.contains_key(id)
                    && crate::reads::open(frame, *id) != Some(true)
            })
            .filter_map(|(id, _)| {
                let (dx_, dy_, dz) = places::global(&frame.places.object(id)?);
                let (dx, dy) = (dx_ - x, dy_ - y);
                let m = (dx * dx + dy * dy).sqrt();
                // Behind the character: not in the way.
                let behind = toward.is_some_and(|(tx, ty)| m > 0.5 && dx * tx + dy * ty <= 0.0);
                // Beside the straight way to the target (a side room's): not in the way.
                let aside = toward.is_some_and(|(tx, ty)| {
                    let t = ((dx * tx + dy * ty) / (tx * tx + ty * ty)).clamp(0.0, 1.0);
                    ((dx - t * tx).powi(2) + (dy - t * ty).powi(2)).sqrt() > ACROSS
                });
                (m <= REACH && (dz - z).abs() <= LEVEL && !behind && !aside).then_some((m, id))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, id)| id)
    }
}

#[cfg(test)]
#[path = "through_doors_tests.rs"]
mod tests;
