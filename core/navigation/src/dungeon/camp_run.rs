//! Camp from one look to the next, ported from RynthAi's `CampController`: a state machine told
//! where the character is, the spots and the other players, which answers with what to do.
//!
//! Waiting, it chooses the nearest free spot, and with none stands where it is and looks again
//! after [`WAIT_RECHECK_MS`]. Walking, a player who takes the spot sends it to another, and a walk
//! that ends short is laid again [`MAX_WALK_TRIES`] times before the spot counts as out of reach.
//! Holding, it goes back only when it was moved off the spot; a player who comes later doesn't
//! move it.

use std::collections::BTreeSet;

use super::camp::{choose, nearest_player, CampPoint, CampSpot, SpotKey};

/// This close to the stand point it has arrived, metres.
pub const ARRIVE: f64 = 2.5;
/// Holding, nothing is done within this of the stand point, metres.
pub const HOLD: f64 = 3.0;
/// Holding, a new walk back is laid from farther than this, metres.
pub const REPATH: f64 = 10.0;
pub const WAIT_RECHECK_MS: i64 = 5000;
pub const WALK_RECHECK_MS: i64 = 2000;
pub const MAX_WALK_TRIES: u32 = 3;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CampState {
    #[default]
    Off,
    Waiting,
    Walking,
    Holding,
}

/// What to do for Camp now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CampOrder {
    None,
    /// Lay a walk to the target's stand point and walk it.
    WalkTo,
    /// Hold the target's stand point.
    Hold,
    /// Stand where it is.
    StandStill,
}

/// What holding the spot needs now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoldAction {
    /// At the spot, or something else has the character.
    None,
    /// A little off it with it in sight: the hold route walks back.
    WalkBack,
    /// Far off it or out of sight of it: a new walk.
    Repath,
}

/// What holding needs at `distance` from the spot (`CampPlanner.Hold`).
#[must_use]
pub fn hold(distance: f64, in_sight: bool, busy: bool, hold: f64, repath: f64) -> HoldAction {
    if busy || distance <= hold {
        HoldAction::None
    } else if distance > repath || !in_sight {
        HoldAction::Repath
    } else {
        HoldAction::WalkBack
    }
}

/// What Camp is told at a look.
#[derive(Debug, Clone, Copy)]
pub struct CampInput<'a> {
    pub now_ms: i64,
    pub me: CampPoint,
    pub spots: &'a [CampSpot],
    pub players: &'a [CampPoint],
    /// Another player this near a spot takes it, metres.
    pub empty: f64,
    /// Combat, looting or buffing has the character.
    pub busy: bool,
    /// The target's stand point is in sight with a clear walk to it.
    pub in_sight: bool,
    /// The walk to the spot ended without arriving.
    pub walk_stopped: bool,
    /// This close to the stand point it has arrived, [`ARRIVE`] at least.
    pub arrive: f64,
}

/// Camp's state (`CampController`).
#[derive(Debug, Default)]
pub struct CampRun {
    state: CampState,
    target: Option<CampSpot>,
    status: String,
    detail: String,
    unreachable: BTreeSet<SpotKey>,
    /// Those of `unreachable` a shut door keeps it from.
    behind_door: BTreeSet<SpotKey>,
    next_check: i64,
    walk_tries: u32,
    returning: bool,
}

impl CampRun {
    #[must_use]
    pub const fn state(&self) -> CampState {
        self.state
    }

    #[must_use]
    pub const fn target(&self) -> Option<&CampSpot> {
        self.target.as_ref()
    }

    /// What it is doing, in a line.
    #[must_use]
    pub fn status(&self) -> &str {
        if self.status.is_empty() {
            "Off."
        } else {
            &self.status
        }
    }

    /// Why it waits, or who is near the spot it holds.
    #[must_use]
    pub fn detail(&self) -> &str {
        &self.detail
    }

    #[must_use]
    pub fn active(&self) -> bool {
        self.state != CampState::Off
    }

    /// Walking back to the spot it holds.
    #[must_use]
    pub const fn returning(&self) -> bool {
        self.returning
    }

    #[must_use]
    pub const fn unreachable(&self) -> &BTreeSet<SpotKey> {
        &self.unreachable
    }

    /// The spot it holds, or walks back to.
    #[must_use]
    pub fn held(&self) -> Option<&CampSpot> {
        let holds = self.state == CampState::Holding
            || (self.state == CampState::Walking && self.returning);
        self.target.as_ref().filter(|_| holds)
    }

    /// Whether [`Self::tick`] turns on the target being in sight from `me`, so it is worth asking.
    #[must_use]
    pub fn wants_sight(&self, me: CampPoint, busy: bool, walk_stopped: bool, arrive: f64) -> bool {
        let Some(t) = self.target.as_ref().filter(|_| !busy) else {
            return false;
        };
        let d = t.stand.distance(me);
        let near = match self.state {
            CampState::Walking if walk_stopped => arrive.max(ARRIVE),
            CampState::Holding => HOLD.max(arrive.max(ARRIVE) + 0.5),
            _ => return false,
        };
        d > near && d <= REPATH
    }

    pub fn start(&mut self) {
        *self = Self {
            state: CampState::Waiting,
            status: "Starting: choosing a spot.".to_owned(),
            ..Self::default()
        };
    }

    pub fn stop(&mut self, why: &str) {
        self.state = CampState::Off;
        self.target = None;
        self.returning = false;
        self.status = if why.is_empty() {
            "Off.".to_owned()
        } else {
            format!("Off: {why}.")
        };
        self.detail.clear();
    }

    fn wait(&mut self, detail: String) {
        self.state = CampState::Waiting;
        self.target = None;
        self.returning = false;
        self.next_check = 0;
        self.detail = detail;
    }

    /// No walk to the target: it is left out until Camp starts again, or with `behind_door` until
    /// [`Self::door_opened`], and another is chosen.
    pub fn mark_unreachable(&mut self, why: &str, behind_door: bool) {
        let mut label = "the spot".to_owned();
        if let Some(t) = &self.target {
            self.unreachable.insert(t.key());
            if behind_door {
                self.behind_door.insert(t.key());
            }
            label.clone_from(&t.id);
        }
        self.wait(format!("{label}: {why}"));
        self.status = "Choosing another spot.".to_owned();
    }

    /// A door that was shut is open: the spots behind it can be tried again.
    pub fn door_opened(&mut self) {
        if self.behind_door.is_empty() {
            return;
        }
        for k in std::mem::take(&mut self.behind_door) {
            self.unreachable.remove(&k);
        }
        if self.state == CampState::Waiting {
            self.next_check = 0;
        }
    }

    /// The target found again in a list built anew: by its key, or by its id where its stand point
    /// moved a little.
    fn refresh_target(&mut self, spots: &[CampSpot]) -> Option<CampSpot> {
        let t = self.target.as_ref()?;
        let found = spots.iter().find(|s| s.key() == t.key()).or_else(|| {
            spots
                .iter()
                .find(|s| s.id == t.id && s.kind == t.kind && s.stand.distance(t.stand) <= 3.0)
        })?;
        self.target = Some(found.clone());
        self.target.clone()
    }

    fn hold_target(&mut self, id: &str) -> CampOrder {
        self.state = CampState::Holding;
        self.returning = false;
        self.status = format!("Holding {id}.");
        self.detail.clear();
        CampOrder::Hold
    }

    /// One look (`Tick`).
    pub fn tick(&mut self, i: &CampInput<'_>) -> CampOrder {
        match self.state {
            CampState::Off => CampOrder::None,
            CampState::Waiting => self.tick_waiting(i),
            CampState::Walking => self.tick_walking(i),
            CampState::Holding => self.tick_holding(i),
        }
    }

    fn tick_waiting(&mut self, i: &CampInput<'_>) -> CampOrder {
        if i.now_ms < self.next_check {
            return CampOrder::None;
        }
        self.next_check = i.now_ms + WAIT_RECHECK_MS;
        let (pick, taken) = choose(i.spots, i.me, i.players, i.empty, &self.unreachable);
        let Some(pick) = pick.cloned() else {
            self.target = None;
            self.status = "Waiting here.".to_owned();
            self.detail = self.why_none(i, taken);
            return CampOrder::StandStill;
        };
        let d = pick.stand.distance(i.me);
        let id = pick.id.clone();
        self.walk_tries = 0;
        self.returning = false;
        self.detail.clear();
        self.target = Some(pick);
        if d <= i.arrive.max(ARRIVE) {
            return self.hold_target(&id);
        }
        self.state = CampState::Walking;
        self.next_check = i.now_ms + WALK_RECHECK_MS;
        self.status = format!("Walking to {id}, {d:.0} m.");
        CampOrder::WalkTo
    }

    /// Why no spot was chosen.
    fn why_none(&self, i: &CampInput<'_>, taken: usize) -> String {
        let all = i.spots.len();
        let again = WAIT_RECHECK_MS / 1000;
        let shut =
            |of: &BTreeSet<SpotKey>| i.spots.iter().filter(|s| of.contains(&s.key())).count();
        let (unreachable, doors) = (shut(&self.unreachable), shut(&self.behind_door));
        if all == 0 {
            return "No camp spots are known in this dungeon yet. Stand on one and select Mark This \
                    Spot, or wait while it learns where monsters appear."
                .to_owned();
        }
        if taken > 0 {
            let too = if unreachable > 0 {
                format!(", {unreachable} out of reach")
            } else {
                String::new()
            };
            return format!(
                "The spots are taken by other players ({taken} of {all}{too}). Checking again after \
                 {again} seconds."
            );
        }
        if doors > 0 {
            return format!(
                "A locked door is on the only way to {doors} of {all} spots. Waiting for it to open."
            );
        }
        format!(
            "There is no spot it can walk to ({unreachable} of {all} out of reach). Checking again \
             after {again} seconds."
        )
    }

    fn tick_walking(&mut self, i: &CampInput<'_>) -> CampOrder {
        let Some(t) = self.refresh_target(i.spots) else {
            self.wait("The spot it was walking to is gone (forgotten).".to_owned());
            return CampOrder::None;
        };
        let d = t.stand.distance(i.me);
        if d <= i.arrive.max(ARRIVE) {
            return self.hold_target(&t.id);
        }
        if !self.returning && i.now_ms >= self.next_check {
            self.next_check = i.now_ms + WALK_RECHECK_MS;
            if let Some(other) = nearest_player(t.stand, i.players, i.empty) {
                self.wait(format!(
                    "A player took {} on the way ({other:.0} m from it). Choosing another.",
                    t.id
                ));
                return CampOrder::None;
            }
        }
        let how = if self.returning { "Back" } else { "Walking" };
        if i.walk_stopped && !i.busy {
            // The walk ended near the spot with it in sight: the hold route walks the rest.
            if d <= REPATH && i.in_sight {
                return self.hold_target(&t.id);
            }
            self.walk_tries += 1;
            if self.walk_tries > MAX_WALK_TRIES {
                self.mark_unreachable(
                    &format!("the walk ended {MAX_WALK_TRIES} times short of it"),
                    false,
                );
                return CampOrder::None;
            }
            self.status = format!(
                "{how} to {}, {d:.0} m (walk laid again, try {}).",
                t.id,
                self.walk_tries + 1
            );
            return CampOrder::WalkTo;
        }
        self.status = format!("{how} to {}, {d:.0} m.", t.id);
        CampOrder::None
    }

    fn tick_holding(&mut self, i: &CampInput<'_>) -> CampOrder {
        let Some(t) = self.refresh_target(i.spots) else {
            self.wait("The spot it held is gone (forgotten).".to_owned());
            return CampOrder::None;
        };
        let d = t.stand.distance(i.me);
        self.detail = nearest_player(t.stand, i.players, i.empty)
            .map(|other| {
                format!(
                    "A player is {other:.0} m from the spot. Your character was here first and \
                     holds it."
                )
            })
            .unwrap_or_default();
        let near = HOLD.max(i.arrive.max(ARRIVE) + 0.5);
        match hold(d, i.in_sight, i.busy, near, REPATH) {
            HoldAction::Repath => {
                self.state = CampState::Walking;
                self.returning = true;
                self.walk_tries = 0;
                self.status = format!("Back to {}, {d:.0} m (moved off it).", t.id);
                CampOrder::WalkTo
            }
            HoldAction::WalkBack => {
                self.status = format!("Holding {} (stepping back, {d:.1} m off).", t.id);
                CampOrder::None
            }
            HoldAction::None => {
                self.status = format!("Holding {}.", t.id);
                CampOrder::None
            }
        }
    }
}
