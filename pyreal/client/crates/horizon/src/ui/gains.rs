//! The experience and luminance the player gains, as numbers over their own head
//! (`RynthCore`'s gain text): rises of the character's totals, and the amounts a server's chat
//! tells itself. [`crate::ui::combat_numbers`] draws them as it draws damage.

use crate::ui::combat_numbers::without_timestamp;
use crate::ui::game::GameState;

/// How long after a chat line told a gain the total's own rise is left out, in seconds.
const TOLD_SECONDS: f64 = 2.0;

/// What was gained.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gain {
    Experience,
    Luminance,
    /// A server's own currency, told in chat alone.
    Radiance,
}

impl Gain {
    /// Its word after the number.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Experience => "XP",
            Self::Luminance => "Luminance",
            Self::Radiance => "Radiance",
        }
    }

    /// `RynthCore`'s colours: gold, violet and teal.
    #[must_use]
    pub const fn colour(self) -> u32 {
        match self {
            Self::Experience => 0xFFFF_C83C,
            Self::Luminance => 0xFFC0_8CFF,
            Self::Radiance => 0xFF7F_F0E0,
        }
    }
}

/// Which gains show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Gains {
    pub xp: bool,
    pub luminance: bool,
    pub radiance: bool,
}

impl Gains {
    /// `RynthVision`'s switches while `RynthSuite` is `on`; none while it is off.
    #[must_use]
    pub const fn of(s: &crate::rynth_vision::Settings, on: bool) -> Self {
        Self {
            xp: on && s.xp,
            luminance: on && s.luminance,
            radiance: on && s.radiance,
        }
    }

    #[must_use]
    pub const fn shows(self, gain: Gain) -> bool {
        match gain {
            Gain::Experience => self.xp,
            Gain::Luminance => self.luminance,
            Gain::Radiance => self.radiance,
        }
    }
}

/// One gain read this frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Gained {
    pub gain: Gain,
    pub amount: u64,
    /// A chat line told it, rather than the total's rise.
    pub told: bool,
}

/// The totals as last seen, for their rises.
#[derive(Debug, Default)]
pub struct Follower {
    who: Option<String>,
    xp: Option<u64>,
    luminance: Option<i64>,
    /// When chat last told experience and luminance.
    told: [Option<f64>; 2],
}

impl Follower {
    /// The character left the world.
    pub fn left_world(&mut self) {
        *self = Self::default();
    }

    /// What was gained this frame. A total first seen, or fallen, is where the count starts.
    pub fn follow(&mut self, state: &GameState, now: f64) -> Vec<Gained> {
        let who = format!("{}|{}", state.address, state.name);
        if self.who.as_deref() != Some(who.as_str()) {
            *self = Self {
                who: Some(who),
                ..Self::default()
            };
        }
        let mut out: Vec<Gained> = crate::ui::combat_numbers::frame_lines(state)
            .iter()
            .flat_map(|l| told(&l.text))
            .map(|(gain, amount)| Gained {
                gain,
                amount,
                told: true,
            })
            .collect();
        for g in &out {
            match g.gain {
                Gain::Experience => self.told[0] = Some(now),
                Gain::Luminance => self.told[1] = Some(now),
                Gain::Radiance => {}
            }
        }
        let quiet = |at: Option<f64>| at.is_none_or(|at| now - at >= TOLD_SECONDS);
        // The level's numbers come with the total, so without them the total is not known yet.
        if state.xp_next.is_some() || state.xp_capped {
            let rise = self.xp.and_then(|last| state.total_xp.checked_sub(last));
            self.xp = Some(state.total_xp);
            if let Some(amount) = rise.filter(|n| *n > 0 && quiet(self.told[0])) {
                out.push(Gained {
                    gain: Gain::Experience,
                    amount,
                    told: false,
                });
            }
        }
        // The server's own count of what was earned, where it keeps one.
        let total = state.luminance_earned.unwrap_or(state.luminance.0);
        let rise = self.luminance.and_then(|last| total.checked_sub(last));
        self.luminance = Some(total);
        let rise = rise.and_then(|n| u64::try_from(n).ok()).filter(|n| *n > 0);
        if let Some(amount) = rise.filter(|_| quiet(self.told[1])) {
            out.push(Gained {
                gain: Gain::Luminance,
                amount,
                told: false,
            });
        }
        out
    }
}

/// The gains a chat line tells: a kill's summary ("Kill: +5,000 experience, +50 Radiance.") or
/// "You gain 1,234 Radiance.".
#[must_use]
pub fn told(text: &str) -> Vec<(Gain, u64)> {
    let text = without_timestamp(text.trim());
    let number = |s: &str| s.replace(',', "").parse::<u64>().ok().filter(|n| *n > 0);
    if let Some(parts) = text.strip_prefix("Kill: ") {
        // A comma alone parts thousands.
        return parts
            .trim_end_matches('.')
            .split(", ")
            .filter_map(|part| {
                let (amount, what) = part.trim().strip_prefix('+')?.split_once(' ')?;
                let what = what.to_ascii_lowercase();
                let gain = if what.starts_with("experience") {
                    Gain::Experience
                } else if what.starts_with("luminance") {
                    Gain::Luminance
                } else if what.starts_with("radiance") {
                    Gain::Radiance
                } else {
                    return None;
                };
                Some((gain, number(amount)?))
            })
            .collect();
    }
    text.strip_prefix("You gain ")
        .and_then(|s| s.strip_suffix(" Radiance."))
        .and_then(number)
        .map(|n| (Gain::Radiance, n))
        .into_iter()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(xp: u64, luminance: i64) -> GameState {
        GameState {
            in_world: true,
            name: "Mira".into(),
            total_xp: xp,
            xp_next: Some(1_000_000),
            luminance: (luminance, 1_000_000),
            ..GameState::default()
        }
    }

    fn amounts(f: &mut Follower, s: &GameState, now: f64) -> Vec<(Gain, u64)> {
        f.follow(s, now)
            .iter()
            .map(|g| (g.gain, g.amount))
            .collect()
    }

    #[test]
    fn a_rise_is_a_gain_and_a_first_look_or_a_fall_is_not() {
        let mut f = Follower::default();
        assert!(amounts(&mut f, &state(5_000, 10), 0.0).is_empty(), "first");
        assert_eq!(
            amounts(&mut f, &state(5_250, 510), 1.0),
            [(Gain::Experience, 250), (Gain::Luminance, 500)]
        );
        assert!(amounts(&mut f, &state(100, 0), 2.0).is_empty(), "spent");
        assert_eq!(
            amounts(&mut f, &state(150, 0), 3.0),
            [(Gain::Experience, 50)]
        );
        let other = GameState {
            name: "Tolan".into(),
            ..state(9_000, 900)
        };
        assert!(amounts(&mut f, &other, 4.0).is_empty(), "another character");
    }

    #[test]
    fn a_total_not_told_yet_starts_no_count() {
        let mut f = Follower::default();
        let unknown = GameState {
            xp_next: None,
            ..state(0, 0)
        };
        assert!(amounts(&mut f, &unknown, 0.0).is_empty());
        assert!(amounts(&mut f, &state(5_000_000, 0), 1.0).is_empty());
    }

    #[test]
    fn a_kills_summary_is_read_with_its_thousands() {
        assert_eq!(
            told("Kill: +10,500 experience, +50 Radiance."),
            [(Gain::Experience, 10_500), (Gain::Radiance, 50)]
        );
        assert_eq!(told("14:02:31 Kill: +7 Luminance."), [(Gain::Luminance, 7)]);
        assert_eq!(told("You gain 1,234 Radiance."), [(Gain::Radiance, 1_234)]);
        assert!(told("Mira says, \"Kill: +5 experience.\"").is_empty());
        assert!(told("Kill: +0 experience.").is_empty());
    }

    #[test]
    fn a_rise_chat_told_already_is_left_out() {
        let mut f = Follower::default();
        amounts(&mut f, &state(5_000, 0), 0.0);
        let line = crate::ui::game::ChatLine {
            chat_type: 0,
            text: "Kill: +250 experience.".into(),
            window: 0,
        };
        let mut told = state(5_000, 0);
        told.new_chat = vec![line];
        assert_eq!(amounts(&mut f, &told, 1.0), [(Gain::Experience, 250)]);
        assert!(amounts(&mut f, &state(5_250, 0), 1.2).is_empty());
        assert_eq!(
            amounts(&mut f, &state(5_300, 0), 4.0),
            [(Gain::Experience, 50)]
        );
    }
}
