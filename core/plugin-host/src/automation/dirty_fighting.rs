//! RynthAi's Dirty Fighting window and `/ra dfheight` (`RynthAiPlugin.DirtyFighting.cs`): how the
//! rotation of attack heights stands ([`pyreal_automation::power::Rotation`]), with the chance for
//! a hit to leave an effect.

use pyreal_automation::power;
use pyreal_client_contract::combat_mode::MISSILE;
use pyreal_client_runtime::frame_hook::HookFrame;
use pyreal_rules::skills::skill;

use super::Native;

/// The setting the rotation is switched by.
pub const KEY: &str = "combat.dirty_fighting";
/// How often the skills are read, in seconds.
const READ_EVERY: f64 = 1.0;

/// The rotation's window, and the skills as last read.
#[derive(Debug, Clone, Copy, Default)]
pub struct DirtyFighting {
    /// The window is open, as the front end last said.
    pub(crate) shown: bool,
    read_at: Option<f64>,
    /// The chance for a hit to leave an effect; none with Dirty Fighting untrained.
    chance: Option<f64>,
}

impl Native {
    /// Each frame: the skills read again when it is time.
    pub(crate) fn dirty_fighting_step(&mut self, frame: &HookFrame<'_>) {
        if frame.world.player.is_none() {
            self.dirty.read_at = None;
            return;
        }
        let now = frame.local_time;
        let read = self.dirty.read_at;
        if read.is_some_and(|at| (now - at).abs() < READ_EVERY) {
            return;
        }
        self.dirty.read_at = Some(now);
        let skills = frame.view.skills();
        let level = |id: u32| {
            let s = skills.iter().find(|s| s.id == id && s.sac >= 2)?;
            Some(u32::try_from(s.effective).unwrap_or(0))
        };
        // The best trained weapon skill for the stance, as RynthAi estimates it.
        let weapons: &[u32] = if frame.view.combat_mode() == MISSILE {
            &[skill::MISSILE_WEAPONS]
        } else {
            &[
                skill::HEAVY_WEAPONS,
                skill::LIGHT_WEAPONS,
                skill::FINESSE_WEAPONS,
                skill::TWO_HANDED_COMBAT,
            ]
        };
        let weapon = weapons.iter().filter_map(|id| level(*id)).max();
        self.dirty.chance =
            level(power::DIRTY_FIGHTING).map(|df| power::effect_chance(df, weapon.unwrap_or(0)));
    }

    /// How the rotation stands in words, its switch called `name`; none until the skills are read.
    #[must_use]
    pub fn dirty_fighting_line(&self, name: &str) -> Option<String> {
        self.dirty.read_at?;
        let obs = &self.world.obs;
        let stands = self.combat.dirty_fighting(
            obs.field.as_deref(),
            obs.character.as_deref(),
            self.clock.now(),
        );
        Some(stands.line(name, self.dirty.chance))
    }

    /// The window's line, while it is open.
    #[must_use]
    pub fn dirty_fighting_view(&self) -> Option<String> {
        self.dirty_fighting_line("The rotation")
            .filter(|_| self.dirty.shown)
    }
}
