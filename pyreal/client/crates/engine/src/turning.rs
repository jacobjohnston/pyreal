//! The sky turning from one day's weather to another's: the region gives each day group its own
//! sun, haze and cloud deck, and the day changes at midnight or with `@weather` all at once. The
//! engine draws the light it drew last giving way to the new day's over [`TURN_SECONDS`]
//! ([`Turning::step`]), and the old deck's clouds thinning out as the new one's form
//! ([`Turning::decks`]). A day come upon by a jump of the clock is drawn at once.

use crate::sky::SkyLight;

/// How long the sky takes to turn from one day's to another's, seconds.
pub const TURN_SECONDS: f32 = 45.0;
/// How far the time of day may move in a frame, a share of the day, for the sky still to turn.
const JUMP: f32 = 0.02;

/// The sky's turn from one day group to another.
#[derive(Debug, Clone, Default)]
pub struct Turning {
    /// The light as last asked for and as last drawn.
    asked: Option<SkyLight>,
    drawn: Option<SkyLight>,
    /// The light the turn started from, and how far it has gone, 0 to 1.
    from: Option<(SkyLight, f32)>,
    /// The day group whose deck is thinning out, and how far that has gone; and the one whose deck
    /// is drawn or forming. With each, how overcast its day is.
    leaving: Option<((usize, f32), f32)>,
    deck: (usize, f32),
    last_clock: f64,
}

/// `t` eased in and out.
fn eased(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Turning {
    /// The light to draw at `clock` (seconds) where the day asks for `light`, and whether the
    /// clock jumped to another day; with `turns` off, `light` itself. The deck stays as it is while
    /// a sheet of rain cloud is `closing` over it ([`crate::weather::Weather::closing`]), and gives
    /// way unseen behind it.
    pub fn step(
        &mut self,
        light: &SkyLight,
        clock: f64,
        turns: bool,
        closing: bool,
    ) -> (SkyLight, bool) {
        #[allow(clippy::cast_possible_truncation)]
        let dt = (clock - self.last_clock).clamp(0.0, 1.0) as f32 / TURN_SECONDS;
        self.last_clock = clock;
        let Some(asked) = self.asked.replace(*light).filter(|_| turns) else {
            self.settle(light);
            return (*light, false);
        };
        let other = asked.group != light.group || asked.weather != light.weather;
        let moved = (light.time - asked.time).abs();
        if other && moved.min(1.0 - moved) > JUMP {
            self.settle(light);
            return (*light, true);
        }
        if other {
            self.from = self.drawn.map(|d| (d, 0.0));
        }
        let new = (light.group, light.weather.air().overcast);
        self.leaving = match self.leaving {
            // Back to the deck still thinning out: the turn runs the other way.
            Some((old, t)) if old.0 == new.0 => {
                Some((std::mem::replace(&mut self.deck, old), 1.0 - t))
            }
            Some((old, t)) => Some((old, t + dt)),
            None if self.deck.0 != new.0 && !closing => {
                Some((std::mem::replace(&mut self.deck, new), 0.0))
            }
            None => None,
        }
        .filter(|(_, t)| *t < 1.0);
        self.from = self
            .from
            .map(|(l, t)| (l, t + dt))
            .filter(|(_, t)| *t < 1.0);
        let drawn = self
            .from
            .map_or(*light, |(from, t)| from.toward(light, eased(t)));
        self.drawn = Some(drawn);
        (drawn, false)
    }

    /// The day group whose deck is drawn, and the one thinning out before it with how far it has
    /// gone, 0 to 1.
    #[must_use]
    pub fn decks(&self) -> (usize, Option<(usize, f32)>) {
        (self.deck.0, self.leaving.map(|(g, t)| (g.0, eased(t))))
    }

    /// How overcast the decks' days are, 0 to 1.
    #[must_use]
    pub fn overcast(&self) -> f32 {
        self.leaving.map_or(self.deck.1, |((_, old), t)| {
            old + (self.deck.1 - old) * eased(t)
        })
    }

    fn settle(&mut self, light: &SkyLight) {
        self.drawn = Some(*light);
        self.from = None;
        self.leaving = None;
        self.deck = (light.group, light.weather.air().overcast);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sky::Weather;

    fn day(group: usize, weather: Weather, time: f32) -> SkyLight {
        let k = if weather == Weather::Rainy { 0.4 } else { 1.0 };
        let l = SkyLight::default();
        SkyLight {
            group,
            weather,
            time,
            sun_light: l.sun_light * k,
            ..l
        }
    }

    /// The most the sun and the overcast move in a frame over `seconds` of `ask`.
    fn run(t: &mut Turning, clock: &mut f64, seconds: f64, ask: &SkyLight) -> f32 {
        let mut last = t.drawn.expect("a light drawn");
        let mut most: f32 = 0.0;
        for _ in 0..pyreal_primitives::num::to_i32_f64(seconds * 60.0) {
            *clock += 1.0 / 60.0;
            let now = t.step(ask, *clock, true, false).0;
            let sun = (now.sun_light.x - last.sun_light.x).abs() / SkyLight::default().sun_light.x;
            most = most.max(sun).max(now.air().overcast - last.air().overcast);
            last = now;
        }
        most
    }

    #[test]
    fn a_new_day_comes_in_with_no_jump_and_ends_as_its_own() {
        let (sunny, rainy) = (day(0, Weather::Sunny, 0.999), day(3, Weather::Rainy, 0.0));
        let (mut t, mut clock) = (Turning::default(), 100.0);
        assert_eq!(t.step(&sunny, clock, true, false), (sunny, false));
        let most = run(&mut t, &mut clock, f64::from(TURN_SECONDS) / 2.0, &rainy);
        assert!(most < 0.002, "{most} in a frame");
        let (deck, leaving) = t.decks();
        assert_eq!((deck, leaving.map(|l| l.0)), (3, Some(0)));
        // Asked back halfway, it turns back from where it is.
        let most = run(&mut t, &mut clock, 5.0, &sunny);
        assert!(most < 0.002, "{most} in a frame turning back");
        assert_eq!((t.decks().0, t.decks().1.map(|l| l.0)), (0, Some(3)));
        let _ = run(&mut t, &mut clock, 60.0, &sunny);
        assert_eq!(t.step(&sunny, clock, true, false).0, sunny);
        assert_eq!(t.decks(), (0, None));
    }

    #[test]
    fn a_day_jumped_to_is_drawn_at_once() {
        let (sunny, rainy) = (day(0, Weather::Sunny, 0.2), day(3, Weather::Rainy, 0.6));
        let mut t = Turning::default();
        let _ = t.step(&sunny, 0.0, true, false);
        assert_eq!(t.step(&rainy, 0.1, true, false), (rainy, true));
        assert_eq!(t.decks(), (3, None));
        // Retail's look turns at once too.
        assert_eq!(t.step(&sunny, 0.2, false, false), (sunny, false));
    }

    #[test]
    fn a_storm_hides_the_old_deck_before_the_new_one_takes_its_place() {
        let (sunny, rainy) = (day(0, Weather::Sunny, 0.999), day(3, Weather::Rainy, 0.0));
        let mut t = Turning::default();
        let _ = t.step(&sunny, 0.0, true, false);
        let _ = t.step(&rainy, 0.1, true, true);
        assert_eq!((t.decks(), t.overcast()), ((0, None), 0.0));
        let _ = t.step(&rainy, 0.2, true, false);
        assert_eq!((t.decks(), t.overcast()), ((3, Some((0, 0.0))), 0.0));
    }
}
