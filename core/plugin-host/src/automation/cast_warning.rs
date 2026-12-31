//! RynthAi's Out of components window (`CastWarningHud`): the spell automation passed over for a
//! missing component and what it does instead, up until OK or for [`SHOWN_FOR`]. Show No
//! Components Warning turns it off.

use std::time::Duration;

use pyreal_automation::components::PassedOver;

use super::Native;

/// How long a warning stays up without OK.
pub const SHOWN_FOR: Duration = Duration::from_secs(30);
/// The same spell warns again at most this often.
pub const REPEAT_SAME: Duration = Duration::from_secs(120);

/// The warning up now, and the spell last warned of.
#[derive(Debug, Default)]
pub struct CastWarning {
    up: Option<(PassedOver, Duration)>,
    last: Option<(String, Duration)>,
}

impl CastWarning {
    /// Shows the first of `passed`, unless its spell was warned of a moment ago.
    fn post(&mut self, passed: Vec<PassedOver>, now: Duration) {
        let Some(p) = passed.into_iter().next() else {
            return;
        };
        let again = self.last.as_ref().is_some_and(|(spell, at)| {
            spell.eq_ignore_ascii_case(&p.spell) && now.saturating_sub(*at) < REPEAT_SAME
        });
        if !again {
            self.last = Some((p.spell.clone(), now));
            self.up = Some((p, now));
        }
    }

    /// Takes down a warning that ran out.
    fn expire(&mut self, now: Duration) {
        self.up
            .take_if(|(_, at)| now.saturating_sub(*at) > SHOWN_FOR);
    }
}

impl Native {
    /// Each frame: the spells passed over go up, and an old warning comes down.
    pub(crate) fn cast_warning_step(&mut self) {
        let now = self.clock.now();
        let passed = self.engine.take_passed();
        if self.diag.components_warning {
            self.cast_warning.post(passed, now);
            self.cast_warning.expire(now);
        } else {
            self.cast_warning.up = None;
        }
    }

    /// The warning up now: the spell, and what is done instead.
    #[must_use]
    pub fn cast_warning_view(&self) -> Option<(String, String)> {
        let (p, _) = self.cast_warning.up.as_ref()?;
        Some((p.spell.clone(), p.instead.to_owned()))
    }

    /// The window's OK.
    pub fn close_cast_warning(&mut self) {
        self.cast_warning.up = None;
    }
}

#[cfg(test)]
mod tests {
    use super::{CastWarning, PassedOver, REPEAT_SAME, SHOWN_FOR};
    use std::time::Duration;

    fn passed(spell: &str) -> Vec<PassedOver> {
        vec![PassedOver {
            spell: spell.to_owned(),
            instead: "Another goes.",
        }]
    }

    fn shown(w: &CastWarning) -> Option<&str> {
        w.up.as_ref().map(|(p, _)| p.spell.as_str())
    }

    #[test]
    fn a_warning_comes_down_after_its_time_and_the_same_spell_waits_to_warn_again() {
        let mut w = CastWarning::default();
        let at = Duration::from_secs(1000);
        w.post(passed("Strength Self VII"), at);
        w.expire(at + SHOWN_FOR);
        assert_eq!(shown(&w), Some("Strength Self VII"));
        w.expire(at + SHOWN_FOR + Duration::from_millis(1));
        assert_eq!(shown(&w), None);
        w.post(passed("strength self vii"), at + REPEAT_SAME / 2);
        assert_eq!(shown(&w), None);
        w.post(passed("Flame Bolt VII"), at + REPEAT_SAME / 2);
        assert_eq!(shown(&w), Some("Flame Bolt VII"));
        w.post(passed("Strength Self VII"), at + REPEAT_SAME / 2);
        assert_eq!(shown(&w), Some("Strength Self VII"));
    }
}
