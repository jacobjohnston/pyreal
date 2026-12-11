//! The one Auto-Loot the engine runs: Pyreal's looter or the Rynth looter, whichever the player
//! picked. Everything goes to the one picked, and picking the other resets the one left.

use std::time::Duration;

use pyreal_plugin_api::BotFeature;

use crate::action::Action;
use crate::activity::{
    Activity, After, Answer, BuffRun, Priority, Report, Signal, Step, View, Want,
};
use crate::clock::Budget;
use crate::command::Command;
use crate::loot::AutoLoot;
use crate::rynth_loot::RynthLoot;

/// Auto-Loot with either looter. The setting `looter` ("pyreal" or "rynth") picks; the keys
/// starting `rynth_` set the Rynth looter and the others Pyreal's.
#[derive(Debug)]
pub struct LootSwitch {
    pyreal: AutoLoot,
    rynth: RynthLoot,
    use_rynth: bool,
}

/// The same call to the looter picked.
macro_rules! picked {
    ($switch:ident, $c:ty, $method:ident($($arg:ident),*)) => {
        if $switch.use_rynth {
            Activity::<$c>::$method(&$switch.rynth $(, $arg)*)
        } else {
            Activity::<$c>::$method(&$switch.pyreal $(, $arg)*)
        }
    };
    (mut $switch:ident, $c:ty, $method:ident($($arg:ident),*)) => {
        if $switch.use_rynth {
            Activity::<$c>::$method(&mut $switch.rynth $(, $arg)*)
        } else {
            Activity::<$c>::$method(&mut $switch.pyreal $(, $arg)*)
        }
    };
}

impl LootSwitch {
    #[must_use]
    pub fn new(pyreal: AutoLoot, rynth: RynthLoot, use_rynth: bool) -> Self {
        Self {
            pyreal,
            rynth,
            use_rynth,
        }
    }
}

impl<C: From<Command>> Activity<C> for LootSwitch {
    fn id(&self) -> &str {
        picked!(self, C, id())
    }

    fn name(&self) -> &str {
        picked!(self, C, name())
    }

    fn priority(&self) -> Priority {
        picked!(self, C, priority())
    }

    fn class(&self) -> Priority {
        picked!(self, C, class())
    }

    fn feature(&self) -> Option<BotFeature> {
        picked!(self, C, feature())
    }

    fn signals(&self) -> &[Signal] {
        picked!(self, C, signals())
    }

    fn also_gated_by(&self) -> &[BotFeature] {
        picked!(self, C, also_gated_by())
    }

    fn yields_to(&self) -> Option<BotFeature> {
        picked!(self, C, yields_to())
    }

    fn gives_way(&self) -> bool {
        picked!(self, C, gives_way())
    }

    fn gives_way_to_heals(&self) -> bool {
        picked!(self, C, gives_way_to_heals())
    }

    fn next_is_kit_or_potion(&self) -> bool {
        picked!(self, C, next_is_kit_or_potion())
    }

    fn starves_after(&self) -> Option<Duration> {
        picked!(self, C, starves_after())
    }

    fn gives_way_to_fights(&self) -> bool {
        picked!(self, C, gives_way_to_fights())
    }

    fn fight_cuts_in(&self, threat: &crate::fight::Threat, starved: bool) -> bool {
        picked!(self, C, fight_cuts_in(threat, starved))
    }

    fn buff_run(&mut self, view: &View<'_>) -> Option<BuffRun> {
        picked!(mut self, C, buff_run(view))
    }

    fn replans(&self) -> bool {
        picked!(self, C, replans())
    }

    fn lets_go(&mut self, view: &View<'_>) -> bool {
        picked!(mut self, C, lets_go(view))
    }

    fn background(&mut self, view: &View<'_>) -> Option<Action<C>> {
        picked!(mut self, C, background(view))
    }

    fn background_answered(&mut self, answer: &Answer, view: &View<'_>) {
        picked!(mut self, C, background_answered(answer, view));
    }

    fn aside(&mut self, view: &View<'_>) -> Option<Action<C>> {
        picked!(mut self, C, aside(view))
    }

    fn out_of_reach(&self, m: &crate::combat::Monster) -> bool {
        picked!(self, C, out_of_reach(m))
    }

    fn set_live(&mut self, live: bool) {
        picked!(mut self, C, set_live(live));
    }

    fn observe(&mut self, view: &View<'_>) {
        picked!(mut self, C, observe(view));
    }

    fn stall_after(&self) -> Duration {
        picked!(self, C, stall_after())
    }

    fn see(&mut self, view: &View<'_>) {
        picked!(mut self, C, see(view));
    }

    fn want(&mut self, view: &View<'_>) -> Option<Want> {
        picked!(mut self, C, want(view))
    }

    fn next(&mut self, view: &View<'_>, budget: &mut Budget<'_>) -> Step<C> {
        picked!(mut self, C, next(view, budget))
    }

    fn answered(&mut self, answer: &Answer, view: &View<'_>) -> After {
        picked!(mut self, C, answered(answer, view))
    }

    fn reset(&mut self) {
        picked!(mut self, C, reset());
    }

    fn switched_off(&mut self) {
        picked!(mut self, C, switched_off());
    }

    fn take_notes(&mut self) -> Vec<String> {
        // Both: the one left may have had something to say as it stopped.
        let mut notes = Activity::<C>::take_notes(&mut self.pyreal);
        notes.extend(Activity::<C>::take_notes(&mut self.rynth));
        notes
    }

    fn take_details(&mut self) -> Vec<String> {
        picked!(mut self, C, take_details())
    }

    fn report(&self) -> Report {
        picked!(self, C, report())
    }

    fn set_toggle(&mut self, index: usize, on: bool) {
        picked!(mut self, C, set_toggle(index, on));
    }

    fn set_option(&mut self, key: &str, value: &str) -> Result<(), String> {
        if key == "looter" {
            let rynth = match value.trim().trim_matches('"').to_ascii_lowercase().as_str() {
                "pyreal" => false,
                "rynth" => true,
                _ => return Err(format!("{key} takes pyreal or rynth.")),
            };
            if rynth != self.use_rynth {
                // The one left forgets what it was doing.
                Activity::<C>::reset(self);
                Activity::<C>::switched_off(self);
                self.use_rynth = rynth;
            }
            Ok(())
        } else if key.starts_with("rynth_") {
            Activity::<C>::set_option(&mut self.rynth, key, value)
        } else {
            Activity::<C>::set_option(&mut self.pyreal, key, value)
        }
    }
}
