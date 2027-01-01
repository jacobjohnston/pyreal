//! RynthAi's Pickup with macro off: a chest the player opens while Looting is off is looted by
//! the loot profile.
//!
//! The run controller does not turn with every feature off, so the host drives
//! [`pyreal_automation::ChestPickup`] here. It takes only, and shuts the chest after unless it
//! is set to leave it open. Stop All and the panic key end it.

use pyreal_automation::{ChestPickup, Command, Phase, PickupStep, World as _};
use pyreal_client_runtime::frame_hook::HookFrame;
use pyreal_plugin_api::{gate, AutoDomain, BotFeature, Gate};
use pyreal_primitives::ObjectId;

use super::inventory::{is_chest, Looting};
use super::{plan_of, Native, NATIVE};

/// How often the chest is looked at again, in seconds.
const LOOK_EVERY: f64 = 0.1;

/// How long one hold on the chest being looted lasts, in seconds (RynthAi's `ChestHoldMs`): it
/// runs out by itself when the looting stops without a word.
const HOLD_FOR: f64 = 5.0;
/// How often it is renewed (`ChestHoldEveryMs`).
const HOLD_EVERY: f64 = 1.0;

/// The hold on the chest being looted, which keeps the client from closing it when the player
/// stands a step outside its use radius.
#[derive(Debug, Default)]
pub struct ChestHold(Option<(u32, f64)>);

impl ChestHold {
    /// What to ask the client for at `now` with `chest` being looted: a container and the seconds
    /// to hold it, 0 to let it go (RynthAi's `HoldLootChestOpen`).
    fn step(&mut self, chest: Option<u32>, now: f64) -> Option<(u32, f64)> {
        match (self.0, chest) {
            (Some((held, at)), Some(id))
                if held == id && (0.0..HOLD_EVERY).contains(&(now - at)) =>
            {
                None
            }
            // A hold on another chest takes the place of the one before.
            (_, Some(id)) => {
                self.0 = Some((id, now));
                Some((id, HOLD_FOR))
            }
            (Some((held, _)), None) => {
                self.0 = None;
                Some((held, 0.0))
            }
            (None, None) => None,
        }
    }
}

/// The chest being looted, if one is.
#[derive(Debug, Default)]
pub struct Pickup {
    /// The container open at the last frame.
    open: Option<u32>,
    run: Option<Run>,
}

#[derive(Debug)]
struct Run {
    core: ChestPickup,
    /// The pack and the chest as the Rynth looter judges them.
    looting: Looting,
    /// The action waited on, and its answer once it has come.
    waiting: Option<i64>,
    answer: Option<Result<(), String>>,
    /// When the chest was last looked at (frame time).
    seen_at: Option<f64>,
}

impl Pickup {
    /// The player's Stop All or Panic.
    pub fn cancel(&mut self) {
        self.run = None;
    }

    /// Whether a chest is being looted.
    #[must_use]
    pub const fn running(&self) -> bool {
        self.run.is_some()
    }

    /// The answer to one of its actions: `true` when it was one.
    pub fn settle(&mut self, id: i64, result: &Result<(), String>) -> bool {
        let Some(run) = self.run.as_mut().filter(|r| r.waiting == Some(id)) else {
            return false;
        };
        run.waiting = None;
        run.answer = Some(result.clone());
        true
    }
}

fn send(
    cmd: Command,
    frame: &HookFrame<'_>,
    actions: &mut crate::actions::ActionQueue,
) -> Result<i64, String> {
    let plan = plan_of(cmd, frame)?;
    actions
        .push(NATIVE, plan, frame.local_time)
        .map_err(|e| e.to_string())
}

impl Native {
    /// Keep the chest being looted open, the looter's or Pickup's own.
    pub(super) fn hold_chest(&mut self, frame: &mut HookFrame<'_>) {
        let looting = self.chest_shown.lock().ok().and_then(|s| s.looting);
        let chest = looting
            .or_else(|| self.pickup.run.as_ref().map(|r| r.core.chest()))
            .filter(|id| frame.world.ground_object == Some(ObjectId(*id)));
        if let Some((id, seconds)) = self.chest_hold.step(chest, frame.local_time) {
            frame.request(pyreal_client_contract::UiRequest::HoldExternalContainer {
                container: ObjectId(id),
                seconds,
            });
        }
    }

    /// Whether the settings and the world let a chest be looted with Looting off.
    fn may_pick_up(&self) -> bool {
        if !self.rynth_loot_choice().pickup_chests
            || self.engine.is_on(BotFeature::Loot)
            || self.chest_seen().running
            || !self.engine.is_allowed()
            || matches!(self.engine.phase(), Phase::Paused { .. })
        {
            return false;
        }
        let policy = self.world.policy();
        let ctx = self.engine.status().context;
        match gate(
            policy,
            self.world.policy_origin(),
            BotFeature::Loot,
            Some(AutoDomain::Loot),
            &ctx,
        ) {
            Gate::Allowed => true,
            Gate::AtTheKeyboard { .. } => self.engine.input_within(policy.bots.attended_for()),
            _ => false,
        }
    }

    pub(super) fn pickup_step(
        &mut self,
        frame: &HookFrame<'_>,
        actions: &mut crate::actions::ActionQueue,
    ) {
        let open = frame.world.ground_object.map(|o| o.0);
        let opened = open.filter(|_| open != self.pickup.open);
        self.pickup.open = open;
        // Only a chest just opened starts it: turning it on takes nothing from one already open.
        if let Some(id) = opened {
            let chest = frame.world.weenie(ObjectId(id)).is_some_and(|w| {
                is_chest(w) && w.pwd.container_id.is_none() && w.pwd.wielder_id.is_none()
            });
            let other = self
                .pickup
                .run
                .as_ref()
                .is_none_or(|r| r.core.chest() != id);
            if chest && other && self.may_pick_up() {
                let mut looting = self.looting.for_pickup();
                looting.set_listed(self.looter_listed());
                let settings = self.rynth_loot_choice();
                looting.set_like_kept(settings.loot_like_kept);
                self.pickup.run = Some(Run {
                    core: ChestPickup::new(&settings, id, self.clock.now())
                        .counting(self.per_day.clone(), self.engine.wall().unix_ms)
                        .marking(self.sell_marks.clone()),
                    looting,
                    waiting: None,
                    answer: None,
                    seen_at: None,
                });
            }
        }
        if !self.pickup.running() {
            return;
        }
        if !self.may_pick_up() {
            self.pickup.cancel();
            return;
        }
        let leave_open = self.rynth_loot_choice().pickup_leave_open;
        let now = self.clock.now();
        let Some(run) = self.pickup.run.as_mut() else {
            return;
        };
        let due = run.answer.is_some()
            || run.looting.backlog > 0
            || run
                .seen_at
                .is_none_or(|t| frame.local_time - t >= LOOK_EVERY || frame.local_time < t);
        if !due {
            return;
        }
        run.seen_at = Some(frame.local_time);
        let inv = run.looting.build(frame);
        if let Some(answer) = run.answer.take() {
            run.core.answered(&inv, answer.err().as_deref(), now);
        }
        let mut said = Vec::new();
        match run.core.step(&inv, now) {
            PickupStep::Wait => {}
            PickupStep::Send(command, _) => match send(command, frame, actions) {
                Ok(id) => run.waiting = Some(id),
                Err(why) => run.core.answered(&inv, Some(&why), now),
            },
            PickupStep::Done { lines, took } => {
                let chest = run.core.chest();
                self.pickup.run = None;
                said = lines;
                if took > 0 && open == Some(chest) {
                    if leave_open {
                        said.push("It is left open, so close it when you're done.".to_owned());
                    } else if let Err(why) = send(Command::Use(chest), frame, actions) {
                        said.push(format!("The chest could not be shut. {why}"));
                    }
                }
            }
        }
        for line in said {
            self.tell(format!("Pickup with macro off: {line}"));
        }
    }
}
