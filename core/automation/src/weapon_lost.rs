//! A character whose only weapon was lost in a death stops, once its corpse can't be recovered.
//!
//! What counts is the weapon Auto-Combat last fought with. With it gone and nothing else carried
//! that Auto-Combat would fight with, hunting on would be with bare hands or a wand that casts
//! nothing. A character that fought with bare hands never stops for this.

use std::time::Duration;

use pyreal_plugin_api::BotFeature;

use crate::activity::{Activity, After, Answer, Priority, Step, View, Want};
use crate::away::{AwayHandle, Recovering, RECOVERY};
use crate::clock::Budget;
use crate::combat::CombatHandle;

/// How long before the death the weapon was last carried, at most.
const CARRIED_WITHIN: Duration = Duration::from_secs(5);
/// How long after the death the weapons are looked at, and how long none is carried before the stop.
const SETTLE: Duration = Duration::from_secs(5);
const NONE_FOR: Duration = Duration::from_secs(3);

/// Stops the run of a character that lost its only weapon for good. It never takes a turn.
#[derive(Debug)]
pub struct WeaponLost {
    combat: CombatHandle,
    away: AwayHandle,
    unattended: bool,
    /// The character it watches: its id and name.
    me: Option<(u32, String)>,
    /// The weapon fought with, and when it was last carried.
    had: Option<(u32, String, Duration)>,
    deaths: Option<u32>,
    died: Duration,
    /// The weapon a death took.
    lost: Option<(u32, String)>,
    none_since: Option<Duration>,
    stop: Option<String>,
}

impl WeaponLost {
    #[must_use]
    pub fn new(combat: CombatHandle, away: AwayHandle) -> Self {
        Self {
            combat,
            away,
            unattended: false,
            me: None,
            had: None,
            deaths: None,
            died: Duration::ZERO,
            lost: None,
            none_since: None,
            stop: None,
        }
    }

    fn forget(&mut self) {
        self.had = None;
        self.deaths = None;
        self.lost = None;
        self.none_since = None;
        self.stop = None;
    }

    /// The corpse gave back what it will, or no one goes for it.
    fn corpse_done(&self) -> bool {
        !self.unattended
            || !self.away.settings().corpse
            || matches!(
                self.away.recovering(),
                Recovering::Hunting | Recovering::Return { .. }
            )
    }
}

impl<C> Activity<C> for WeaponLost {
    fn id(&self) -> &str {
        "weapon-lost"
    }

    fn name(&self) -> &str {
        RECOVERY
    }

    fn priority(&self) -> Priority {
        Priority::Idle
    }

    fn feature(&self) -> Option<BotFeature> {
        Some(BotFeature::Combat)
    }

    fn follow(&mut self, running: &dyn Fn(BotFeature) -> bool) {
        self.unattended = running(BotFeature::CombatUnattended);
    }

    fn see(&mut self, view: &View<'_>) {
        let (w, now) = (view.world, view.now);
        let (Some(c), Some(field)) = (w.character.as_deref(), w.field.as_deref()) else {
            return;
        };
        if self
            .me
            .as_ref()
            .is_none_or(|(id, name)| *id != c.id || *name != c.name)
        {
            self.me = Some((c.id, c.name.clone()));
            self.forget();
        }
        let carried = |id: u32| field.weapons.iter().any(|x| x.id == id);
        if self.deaths.replace(w.deaths).is_some_and(|d| w.deaths > d) {
            self.died = now;
            self.none_since = None;
            // One lost before and not back yet stays the one looked for.
            if self.lost.is_none() {
                self.lost = self
                    .had
                    .take()
                    .filter(|(.., at)| now.saturating_sub(*at) < CARRIED_WITHIN)
                    .map(|(id, name, _)| (id, name));
            }
        }
        if c.health.0 > 0 && self.lost.is_none() {
            match self.combat.fought_with_last() {
                Some((id, name)) if carried(id) => self.had = Some((id, name, now)),
                None => self.had = None,
                Some(_) => {}
            }
        }
        let Some((id, name)) = self.lost.clone() else {
            return;
        };
        let settled = c.health.0 > 0
            && now.saturating_sub(self.died) >= SETTLE
            && w.run_going
            && !(w.portal_space || w.arriving || w.recalling);
        if !settled || !self.corpse_done() {
            self.none_since = None;
            return;
        }
        if carried(id) || self.combat.armed(field, Some(c)) {
            self.lost = None;
            self.none_since = None;
            return;
        }
        if now.saturating_sub(*self.none_since.get_or_insert(now)) >= NONE_FOR {
            self.lost = None;
            self.none_since = None;
            self.stop = Some(format!(
                "The {name} was lost on death. The macro stopped because no weapon remains for combat."
            ));
        }
    }

    fn want(&mut self, _: &View<'_>) -> Option<Want> {
        None
    }

    fn next(&mut self, _: &View<'_>, _: &mut Budget<'_>) -> Step<C> {
        Step::Working
    }

    fn answered(&mut self, _: &Answer, _: &View<'_>) -> After {
        After::More
    }

    fn switched_off(&mut self) {
        self.forget();
    }

    fn ends_run(&mut self) -> Option<String> {
        self.stop.take()
    }
}
