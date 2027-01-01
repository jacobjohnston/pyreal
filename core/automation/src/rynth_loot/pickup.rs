//! RynthAi's Pickup with macro off: a chest the player opened with Looting off is looted by the
//! loot profile.
//!
//! It takes only. Nothing is opened, walked to, salvaged, drained or read, and no corpse is
//! touched. The host drives it, since the run controller does not turn with every feature off.

use std::time::Duration;

use super::{Claim, RynthLoot, RynthSettings, Sent};
use crate::action::{Action, Body};
use crate::activity::Step;
use crate::command::Command;
use crate::inventory::{Inventory, Source};

/// How long a chest is given to list what is in it.
const CONTENTS: Duration = Duration::from_secs(3);

/// What the chest in hand needs next.
#[derive(Debug)]
pub enum PickupStep {
    Wait,
    /// Send this and give its answer to [`ChestPickup::answered`].
    Send(Command, String),
    /// Done with the chest. `lines` say what came of it, and `took` how many items did.
    Done {
        lines: Vec<String>,
        took: u32,
    },
}

/// One chest being looted.
#[derive(Debug)]
pub struct ChestPickup {
    looter: RynthLoot,
    chest: u32,
    /// When it opened, or the last item came.
    since: Duration,
    took: u32,
}

impl ChestPickup {
    /// The chest `chest`, opened by the player at `now`, looted by `settings`.
    #[must_use]
    pub fn new(settings: &RynthSettings, chest: u32, now: Duration) -> Self {
        let settings = RynthSettings {
            ground_loot: false,
            loot_names: String::new(),
            read_unknown_scrolls: false,
            combine_salvage: false,
            combine_during_salvage: false,
            mana_tapping: false,
            unbox_aetheria: false,
            auto_cram: false,
            auto_stack: false,
            empty_corpse: settings.empty_corpse.max(CONTENTS),
            ..settings.clone()
        };
        let mut looter = RynthLoot::new(settings);
        looter.take_only = true;
        Self {
            looter,
            chest,
            since: now,
            took: 0,
        }
    }

    /// With Keep # per day's pickups counted in `per_day`, at `wall_ms`.
    #[must_use]
    pub fn counting(mut self, per_day: super::per_day::PerDayShared, wall_ms: u64) -> Self {
        self.looter.per_day = per_day;
        self.looter.wall_ms = wall_ms;
        self
    }

    /// With what its Sell rules pick up noted in `marks`, for its Junk mark.
    #[must_use]
    pub fn marking(mut self, marks: super::sell_marks::SellMarksShared) -> Self {
        self.looter.sell_marks = marks;
        self
    }

    /// The chest being looted.
    #[must_use]
    pub const fn chest(&self) -> u32 {
        self.chest
    }

    fn done(&mut self) -> PickupStep {
        PickupStep::Done {
            lines: std::mem::take(&mut self.looter.notes),
            took: self.took,
        }
    }

    /// The next step over what the client sees now.
    pub fn step(&mut self, inv: &Inventory, now: Duration) -> PickupStep {
        let chest = inv
            .containers
            .iter()
            .find(|c| c.id == self.chest && c.source == Source::Chest && c.open);
        let Some(c) = chest else {
            // Not listed yet, or shut by the player.
            let waited = now.saturating_sub(self.since) >= CONTENTS;
            return if self.looter.claim.is_some() || waited {
                self.done()
            } else {
                PickupStep::Wait
            };
        };
        if self.looter.claim.is_none() {
            self.looter.claim = Some(Claim::new(c.id, c.name.clone()));
        }
        self.looter.check_claim(inv, now);
        if let Some(claim) = &self.looter.claim {
            // The time starts again with each item, as at a corpse.
            if claim.taken > self.took {
                self.since = now;
            }
            self.took = claim.taken;
        }
        if now.saturating_sub(self.since) >= self.looter.time_for(c) {
            self.looter.abandon(inv, "it took too long", now);
            return self.done();
        }
        if self.looter.sent.is_some() {
            return PickupStep::Wait;
        }
        let step: Step<Command> = self.looter.loot_open(inv, c, now);
        match step {
            Step::Act(Action {
                body: Body::Command(command),
                what,
                ..
            }) => PickupStep::Send(command, what),
            _ if self.looter.claim.is_none() => self.done(),
            _ => PickupStep::Wait,
        }
    }

    /// The answer to what [`ChestPickup::step`] asked to send.
    pub fn answered(&mut self, inv: &Inventory, failed: Option<&str>, now: Duration) {
        if matches!(self.looter.sent.take(), Some(Sent::Take)) {
            self.looter.take_answered(inv, failed, now);
        }
    }
}
