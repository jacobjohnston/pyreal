//! The Dereth calendar clock — the game time the sky, the lighting and the map panel's date read.
//!
//! It is the simulation's clock rather than anything that draws: the world state
//! (`crate::world_state::WorldState`) owns it, and `pyreal_scene::sky::GameClock` re-exports it.
//! Nothing in it names a device.
//!
//! The calendar arithmetic is transcribed minimally, in the spirit of [`crate::models`]. The
//! clock offset is 0 in this build, so the whole clock is current time plus the region's time-zero
//! delta.

use pyreal_assets::Region;

/// A jump in the timer this large between two readings is the timer taking the server's time.
const TIMER_TAKEN: f64 = 3600.0;

/// Where a session asked to start in game time: `--time-of-day` or `--game-time`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum StartTime {
    /// A fraction of the day, `[0, 1)`.
    Fraction(f32),
    /// An absolute Dereth second.
    Absolute(f64),
}

/// When day and night begin, as fractions of the day: Dawnsong and Evensong, the fifth and the
/// thirteenth of its sixteen hours, as RynthSuite counts them.
const DAWN: f32 = 0.25;
const DUSK: f32 = 0.75;

/// `GameTime` — the Dereth calendar and its current-time calculation.
///
/// `current_week_day` is still not kept: retail zeroes it in the constructor and **no code in the
/// image writes it**, so the date-string formatter receives a 0 it never uses.
///
/// The season and the three name tables are kept because the map panel asks for the season and
/// the date string, and this is the one object that knows the calendar; dropping the strings at
/// unpack would leave the panel no way to ask. `calc_day_begin` computes `current_season` in the
/// same breath as `current_day`; it is not an extra mechanism.
#[derive(Debug, Clone, PartialEq)]
pub struct GameClock {
    /// The region game time's `zero_time_of_year`, 3600.0 s in the shipped region.
    zero_time_of_year: f64,
    /// 10 in the shipped region.
    zero_year: u32,
    /// 7620.0 s — one in-game day is 2 h 07 min of real time.
    day_length: f32,
    /// 360.
    days_per_year: u32,
    /// Computed at unpack: `day_length * days_per_year`.
    year_length: f64,
    /// `times_of_day[i].begin`, the 16 named times. Kept for `calc_time_of_day`'s scan.
    times_of_day: Vec<f32>,
    /// `times_of_day[i].time_of_day_name` — what the date-string formatter prints as the time.
    time_of_day_names: Vec<String>,
    /// `seasons[i].begin`, for `calc_day_begin`'s season scan.
    season_begins: Vec<u32>,
    /// `seasons[i].season_name` — the first `%s` of the date.
    season_names: Vec<String>,
    /// `year_spec` — the last `%s` of the date ("P.Y." in the shipped region).
    year_spec: String,
    /// The sky's day groups' names, in order: the day's weather ("Sunny", "Cloudy", "Rainy" in the
    /// shipped region), one of which the date picks for each day.
    day_names: Vec<String>,
    /// Each day group's snow, in the same order: by name until [`Self::see_sky_snow`] gives what
    /// the sky's records say.
    day_snows: Vec<Option<pyreal_assets::region::DaySnow>>,
    /// Each day group's hours of rain, in the same order.
    day_rains: Vec<Option<pyreal_assets::region::DayRain>>,
    /// `current_season`, the index `calc_day_begin` leaves behind.
    pub current_season: usize,
    /// `present_time_of_day`, a float in `[0, 1)`: 0 = midnight, 0.5 = noon.
    pub present_time_of_day: f32,
    /// `time_of_day_begin`, **initialised to -1.0** as the "not yet computed" sentinel.
    time_of_day_begin: f64,
    /// `time_of_next_event`.
    time_of_next_event: f64,
    /// `present_time_in_day_unit`. See [`Self::use_time`] for the shipped bug in it.
    pub present_time_in_day_unit: f32,
    pub current_year: u32,
    pub current_day: u32,
    pub current_time_of_day: usize,
    /// `GameTime.TimeZeroDelta`, the global-registry variable used for local time adjustment:
    /// "Number of seconds to adjust
    /// Timer time to compute GameTime time. GameTime effects the state of the sky". **It is the
    /// only way to change the time of day in the client, and it is purely local.**
    pub time_zero_start_delta: f64,
    /// The start asked for, solved again once against the timer when it takes the server's time.
    start: Option<StartTime>,
    /// The timer reading [`Self::use_time`] last saw.
    last_time: Option<f64>,
}

impl GameClock {
    /// Initialize the game clock from the region's decoded time parameters.
    #[must_use]
    pub fn new(region: &Region) -> Self {
        let g = &region.game_time;
        Self {
            zero_time_of_year: g.zero_time_of_year,
            zero_year: g.zero_year,
            day_length: g.day_length,
            days_per_year: g.days_per_year,
            year_length: f64::from(g.day_length) * f64::from(g.days_per_year),
            times_of_day: g.times_of_day.iter().map(|t| t.begin).collect(),
            time_of_day_names: g.times_of_day.iter().map(|t| t.name.clone()).collect(),
            season_begins: g.seasons.iter().map(|s| s.begin).collect(),
            season_names: g.seasons.iter().map(|s| s.name.clone()).collect(),
            year_spec: g.year_spec.clone(),
            day_names: region
                .sky_info
                .as_ref()
                .map(|sky| sky.day_groups.iter().map(|d| d.day_name.clone()).collect())
                .unwrap_or_default(),
            day_snows: region
                .sky_info
                .as_ref()
                .map(|sky| {
                    sky.day_groups
                        .iter()
                        .map(|g| pyreal_assets::region::DaySnow::of(g, |_| None))
                        .collect()
                })
                .unwrap_or_default(),
            day_rains: region
                .sky_info
                .as_ref()
                .map(|sky| {
                    sky.day_groups
                        .iter()
                        .map(pyreal_assets::region::DayRain::of)
                        .collect()
                })
                .unwrap_or_default(),
            current_season: 0,
            present_time_of_day: 0.0,
            time_of_day_begin: -1.0,
            time_of_next_event: 0.0,
            present_time_in_day_unit: 0.0,
            current_year: g.zero_year,
            current_day: 0,
            current_time_of_day: 0,
            time_zero_start_delta: 0.0,
            start: None,
            last_time: None,
        }
    }

    /// Start the session at `start`, and keep it when the timer later takes the server's time:
    /// the start is then solved again against the synced timer, once.
    pub fn start_at(&mut self, cur_time: f64, start: StartTime) {
        match start {
            StartTime::Fraction(f) => self.set_time_of_day(cur_time, f),
            StartTime::Absolute(s) => self.set_game_time(cur_time, s),
        }
        self.start = Some(start);
    }

    /// Put the clock at a chosen fraction of the day, by choosing the `TimeZeroDelta` that does it.
    ///
    /// This is not a new mechanism: it is the arithmetic behind `//timeadjust`, i.e. what the
    /// client's own `GameTime.TimeZeroDelta` console variable is for. `cur_time` is the timer
    /// reading the delta will be applied on top of.
    pub fn set_time_of_day(&mut self, cur_time: f64, fraction: f32) {
        self.start = None;
        // Solve `present_time_of_day(cur_time + delta) == fraction` for a delta in [0, year_length),
        // by asking where in *absolute* game time that fraction of that day falls. Working from the
        // zero point rather than from the current reading keeps it independent of when it is called.
        let want = f64::from(fraction.rem_euclid(1.0)) * f64::from(self.day_length);
        let t = cur_time + self.time_zero_start_delta;
        let y = t + self.zero_time_of_year;
        let day_index = (y / f64::from(self.day_length)).floor();
        let target = day_index.mul_add(f64::from(self.day_length), want) - self.zero_time_of_year;
        let mut delta = target - cur_time;
        // Keep absolute game time non-negative. `calc_day_begin`'s year and day floors assume it,
        // and the time adjustment zeroes `time_of_next_event` so a negative `t` would never reach
        // `calc_time_of_day` at all. Adding whole days does not move the fraction.
        while cur_time + delta < 0.0 {
            delta += f64::from(self.day_length);
        }
        self.time_zero_start_delta = delta;
        // The time adjustment zeroes `time_of_next_event` and re-runs `UseTime` so everything is
        // recomputed rather than waiting for the next boundary.
        self.time_of_next_event = 0.0;
        self.time_of_day_begin = -1.0;
        self.use_time(cur_time);
    }

    /// Put the clock at an **absolute** Dereth second — the whole calendar, not just the hour.
    ///
    /// **This is the other half of what [`Self::set_time_of_day`] does.** A day
    /// fraction alone does not decide the world's colour: day-group selection
    /// hashes `(current_year * days_per_year + current_day)` and the twenty day groups
    /// carry *different* `SkyTimeOfDay` ramps at the same hour. At the retail capture's Foredawn
    /// (fraction 0.1814) group 5 ("Sunny") has `amb_color` (177, 177, 255) — green equal to red —
    /// while group 15 ("Rainy"), which is the group retail's own date hashed to, has
    /// (191, 134, 255). `set_time_of_day(0.0, 0.1814)` lands on year 10 **day 1**, i.e. group 5,
    /// so setting retail's hour alone gives a headless frame with no purple in it.
    ///
    /// The mechanism is the same one, and it is retail's only one: the time-adjustment handler
    /// writes `GameTime.TimeZeroDelta`, zeroes `time_of_next_event`, and updates the clock again.
    /// `absolute` is what a `TimeSync` would have put in —
    /// ACE's `Timers.PortalYearTicks`, i.e. `DerethDateTime.UtcNowToEMUTime`.
    pub fn set_game_time(&mut self, cur_time: f64, absolute: f64) {
        self.start = None;
        self.time_zero_start_delta = absolute - cur_time;
        self.time_of_next_event = 0.0;
        self.time_of_day_begin = -1.0;
        self.use_time(cur_time);
    }

    /// Drop any local adjustment, so the clock is the server's again: the inverse of
    /// [`Self::set_time_of_day`], by the same mechanism (`TimeZeroDelta` back to zero, the next
    /// event zeroed, the time used again).
    pub fn clear_time_adjustment(&mut self, cur_time: f64) {
        self.start = None;
        self.time_zero_start_delta = 0.0;
        self.time_of_next_event = 0.0;
        self.time_of_day_begin = -1.0;
        self.use_time(cur_time);
    }

    /// Whether this client has moved its clock off the time it was given, so the sky is drawn at
    /// a time of its own rather than the server's.
    #[must_use]
    pub fn is_adjusted(&self) -> bool {
        self.time_zero_start_delta != 0.0
    }

    /// The region's name for the current part of the day ("Midsong" at noon in the shipped
    /// region); `None` when the region names no times of day.
    #[must_use]
    pub fn time_of_day_name(&self) -> Option<&str> {
        self.time_of_day_names
            .get(self.current_time_of_day)
            .map(String::as_str)
    }

    /// Day or night now, by RynthSuite's hours ([`DAWN`] and [`DUSK`]), and the real seconds until
    /// it changes; `None` when the region names no times of day.
    #[must_use]
    pub fn day_clock(&self) -> Option<pyreal_client_contract::view::DayClock> {
        let now = self.present_time_of_day;
        let day = (DAWN..DUSK).contains(&now);
        let (change, whole) = match (day, now < DAWN) {
            (true, _) => (DUSK, 0.0),
            (false, true) => (DAWN, 0.0),
            (false, false) => (DAWN, 1.0),
        };
        let left = (change + whole - now) * self.day_length;
        // The hour that has begun at the change: the last to begin by then.
        let next = self
            .times_of_day
            .iter()
            .rposition(|begin| *begin <= change + 1e-4)?;
        Some(pyreal_client_contract::view::DayClock {
            day,
            hour: self.time_of_day_name()?.to_owned(),
            next_hour: self.time_of_day_names.get(next)?.clone(),
            left: u32::try_from(pyreal_primitives::num::to_i32(left.ceil())).unwrap_or(0),
        })
    }

    /// The name of the day group the current date picks, the day's own weather ("Rainy"); `None`
    /// when the region's sky has no day groups.
    #[must_use]
    pub fn present_day_name(&self) -> Option<&str> {
        let k = pyreal_assets::region::calc_present_day_group(
            self.current_year,
            self.days_per_year,
            self.current_day,
            self.day_names.len(),
        );
        self.day_names.get(k).map(String::as_str)
    }

    /// How hard the present day's own rain falls now, 0 to 1 by the hours its sky keeps; 0 on a
    /// day that isn't rainy.
    #[must_use]
    pub fn present_rain(&self) -> f32 {
        self.present_day_rain()
            .map_or(0.0, |r| r.at(self.present_time_of_day))
    }

    /// Whether the present day's own rain is in one of its hours of thunder now.
    #[must_use]
    pub fn present_thunder(&self) -> bool {
        self.present_day_rain()
            .is_some_and(|r| r.thunders_at(self.present_time_of_day))
    }

    /// The hours of rain of the day group the current date picks; `None` on a day not rainy.
    fn present_day_rain(&self) -> Option<&pyreal_assets::region::DayRain> {
        let group = pyreal_assets::region::calc_present_day_group(
            self.current_year,
            self.days_per_year,
            self.current_day,
            self.day_rains.len(),
        );
        self.day_rains.get(group).and_then(Option::as_ref)
    }

    /// The snow of the day group the current date picks; `None` on a day that doesn't snow.
    #[must_use]
    pub fn present_day_snow(&self) -> Option<pyreal_assets::region::DaySnow> {
        self.day_snow(pyreal_assets::region::calc_present_day_group(
            self.current_year,
            self.days_per_year,
            self.current_day,
            self.day_names.len(),
        ))
    }

    /// The snow of day group `group`.
    #[must_use]
    pub fn day_snow(&self, group: usize) -> Option<pyreal_assets::region::DaySnow> {
        self.day_snows.get(group).copied().flatten()
    }

    /// Take each day group's snow as its sky's records give it
    /// (`pyreal_world_data::sky_fall::day_snows`); a list of another length is left unread.
    pub fn see_sky_snow(&mut self, snows: Vec<Option<pyreal_assets::region::DaySnow>>) {
        if snows.len() == self.day_names.len() {
            self.day_snows = snows;
        }
    }

    /// Advance the game clock from the current client time; the frame loop calls this every frame.
    ///
    /// `t` is the client time plus `time_zero_start_delta` (the clock offset is 0). The day begin
    /// is computed first if it is unset (negative); the present time of day is
    /// `(t - time_of_day_begin) / day_length` as an `f32`. Once `t` reaches the next event time,
    /// the day begin is recomputed if the time of day has reached 1.0, and then the time-of-day
    /// state is recomputed.
    pub fn use_time(&mut self, cur_time: f64) {
        if let (Some(start), Some(last)) = (self.start, self.last_time) {
            if (cur_time - last).abs() > TIMER_TAKEN {
                self.start_at(cur_time, start);
                self.start = None;
                return;
            }
        }
        self.last_time = Some(cur_time);
        let t = cur_time + self.time_zero_start_delta;
        if self.time_of_day_begin < 0.0 {
            self.calc_day_begin(t);
        }
        self.present_time_of_day = self.fraction_of_day(t);
        if t >= self.time_of_next_event {
            if self.present_time_of_day >= 1.0 {
                self.calc_day_begin(t);
                self.present_time_of_day = self.fraction_of_day(t);
            }
            self.calc_time_of_day(t);
        }
    }

    #[allow(clippy::cast_possible_truncation)]
    // LINT-OK: the client narrows to `float` here too -- `present_time_of_day` is an f32 field and
    // the division is done in wider precision before the narrowing store. Not a float-to-int
    // conversion.
    fn fraction_of_day(&self, t: f64) -> f32 {
        ((t - self.time_of_day_begin) / f64::from(self.day_length)) as f32
    }

    /// Recompute the current year and day and the start of the active day.
    ///
    /// The `float` narrowings on `rem` and on the last line are deliberate: the day boundary is
    /// computed in single precision, and doing it in double moves day transitions by milliseconds.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    // LINT-OK: the two `as f32` are the client's own narrowings, transcribed; the integer
    // conversions go through `pyreal_primitives::num`.
    fn calc_day_begin(&mut self, t: f64) {
        let y = t + self.zero_time_of_year;
        let years = (y / self.year_length).floor();
        let year = pyreal_primitives::num::to_i32_f64(years);
        self.current_year = u32::try_from(year)
            .unwrap_or(0)
            .wrapping_add(self.zero_year);
        let rem = (y - years * self.year_length) as f32;
        let day = pyreal_primitives::num::floor_to_i32(rem / self.day_length);
        self.current_day = u32::try_from(day).unwrap_or(0);

        // The current season is the last index `i` with
        // `seasons[i].begin <= current_day`, clamped to `len - 1` — the same shape as the
        // time-of-day scan. The scan compares against `seasons[i + 1]`, which is why
        // `seasons[0].begin` is never read.
        let n = self.season_begins.len();
        let mut i = 0usize;
        while i + 1 < n && self.season_begins[i + 1] <= self.current_day {
            i += 1;
        }
        self.current_season = i;

        self.time_of_day_begin = f64::from((t as f32) - (rem - (day as f32) * self.day_length));
    }

    /// Formats the map panel's date and time through the no-argument overload, forwarding the five
    /// `current_*` fields to the shared formatter.
    ///
    /// `None` when the region supplied no seasons or no times of day, which is the client's
    /// no-current-game-time arm as far as the map is concerned: the panel keeps its prefixes
    /// and shows a space.
    #[must_use]
    pub fn date_time_strings(&self) -> Option<(String, String)> {
        let season = self.season_names.get(self.current_season)?;
        let time_of_day = self.time_of_day_names.get(self.current_time_of_day)?;
        // The day of the month the season (a 30-day month) began on, 1-based.
        let begin = self
            .season_begins
            .get(self.current_season)
            .copied()
            .unwrap_or(0);
        Some(pyreal_presentation::map::date_time_strings(
            season,
            self.current_day.wrapping_sub(begin).wrapping_add(1),
            self.current_year,
            &self.year_spec,
            time_of_day,
        ))
    }

    /// Computes the fraction of the current named time of day, including the shipped bug in the
    /// last branch.
    ///
    /// **Bug preserved.** In the last-entry branch `present_time_in_day_unit` divides by
    /// `day_length - begin` (7619.06) instead of `1 - begin` (0.0625), so the value is ~0 rather
    /// than ramping during the final named time of day. This matches retail; nothing this crate
    /// draws reads it, and making it correct would be wrong.
    #[allow(clippy::cast_possible_truncation)]
    // LINT-OK: the client's own narrowing of the fraction and of `time_of_day_begin`.
    fn calc_time_of_day(&mut self, t: f64) {
        let n = self.times_of_day.len();
        if n == 0 {
            self.time_of_next_event = f64::from(self.day_length) + self.time_of_day_begin;
            return;
        }
        let f = ((t - self.time_of_day_begin) / f64::from(self.day_length)) as f32;
        // "last index i such that times_of_day[i].begin <= f", a linear scan from 0 that stops at
        // the first entry whose begin is greater, clamped to count - 1.
        let mut i = 0usize;
        while i + 1 < n && self.times_of_day[i + 1] <= f {
            i += 1;
        }
        self.current_time_of_day = i;
        let begin = self.times_of_day[i];
        let base = self.time_of_day_begin as f32;
        if i != n - 1 {
            let next = self.times_of_day[i + 1];
            self.time_of_next_event = f64::from(next.mul_add(self.day_length, base));
            self.present_time_in_day_unit = (f - begin) / (next - begin);
        } else {
            self.time_of_next_event = f64::from(self.day_length + base);
            // The bug: `day_length - begin`, not `1 - begin`.
            self.present_time_in_day_unit = (f - begin) / (self.day_length - begin);
        }
    }
}

#[cfg(test)]
mod tests {

    use super::*;

    /// The map date names the day of its month, 1 to 30, not the day of the year.
    #[test]
    fn the_map_date_is_the_day_of_the_month() {
        let mut c = GameClock {
            zero_time_of_year: 0.0,
            zero_year: 10,
            day_length: 100.0,
            days_per_year: 360,
            year_length: 36_000.0,
            times_of_day: vec![0.0],
            time_of_day_names: vec!["Darktide".into()],
            season_begins: (0..12).map(|m| m * 30).collect(),
            season_names: (0..12).map(|m| format!("M{m}")).collect(),
            year_spec: "P.Y.".into(),
            day_names: Vec::new(),
            day_snows: Vec::new(),
            day_rains: Vec::new(),
            current_season: 0,
            present_time_of_day: 0.0,
            time_of_day_begin: -1.0,
            time_of_next_event: 0.0,
            present_time_in_day_unit: 0.0,
            current_year: 10,
            current_day: 0,
            current_time_of_day: 0,
            time_zero_start_delta: 0.0,
            start: None,
            last_time: None,
        };
        c.set_game_time(0.0, 10_950.0);
        assert_eq!(c.current_day, 109);
        assert_eq!(c.date_time_strings().unwrap().0, "M3 20, 10 P.Y.");
        c.set_game_time(0.0, 50.0);
        assert_eq!(c.date_time_strings().unwrap().0, "M0 1, 10 P.Y.");
    }

    fn retail_clock() -> GameClock {
        let store = pyreal_dat::testing::open_store().unwrap_or_else(|| {
            panic!(
                "the retail region is these tests' oracle and the dats are not under {} -- \
                 set PYREAL_TEST_DAT_DIR",
                pyreal_dat::testing::dat_dir().display()
            )
        });
        let region =
            pyreal_world_data::landblock::load_region(&store).expect("the retail region decodes");
        GameClock::new(&region)
    }

    /// Dawn comes at Dawnsong and dusk at Evensong, half a day of 7620 s apart, and the seconds left
    /// run down to each.
    #[test]
    #[cfg_attr(
        not(feature = "retail-dats"),
        ignore = "reads the retail dats: --features retail-dats"
    )]
    fn the_day_clock_counts_down_to_dawnsong_and_evensong() {
        let mut c = retail_clock();
        let mut at = |fraction: f32| {
            c.set_time_of_day(1.0e6, fraction);
            c.day_clock().expect("the region names its hours")
        };
        let near = |left: u32, want: u32| assert!(left.abs_diff(want) <= 1, "{left} for {want}");
        let noon = at(0.5);
        assert!(noon.day);
        assert_eq!(
            (noon.hour.as_str(), noon.next_hour.as_str()),
            ("Midsong", "Evensong")
        );
        near(noon.left, 1905);
        let late = at(0.9);
        assert!(!late.day);
        assert_eq!(late.next_hour, "Dawnsong");
        near(late.left, 2667);
        let early = at(0.1);
        assert!(!early.day);
        near(early.left, 1143);
        assert!(at(0.2501).day && !at(0.7501).day);
        near(at(0.7501).left, 3809);
    }

    /// Oracle: `UseTime` over the retail region's own constants. A day is 7620 s, so the fraction
    /// has to advance by exactly 1/7620
    /// per real second and wrap at the day boundary.
    #[test]
    #[cfg_attr(
        not(feature = "retail-dats"),
        ignore = "reads the retail dats: --features retail-dats"
    )]
    fn the_day_fraction_advances_with_the_timer_and_wraps() {
        let mut c = retail_clock();
        assert_eq!(c.day_length, 7620.0);
        assert_eq!(c.days_per_year, 360);
        assert_eq!(c.times_of_day.len(), 16);

        c.use_time(0.0);
        let a = c.present_time_of_day;
        c.use_time(762.0);
        let b = c.present_time_of_day;
        assert!(
            (b - a - 0.1).abs() < 1e-4,
            "762 s is a tenth of a day: {a} -> {b}"
        );

        // Across the boundary the fraction comes back into [0, 1) and the day advances.
        let day = c.current_day;
        c.use_time(8000.0);
        assert!(
            (0.0..1.0).contains(&c.present_time_of_day),
            "{} is outside [0, 1)",
            c.present_time_of_day
        );
        assert_eq!(c.current_day, day + 1, "the day rolled over");
    }

    /// Oracle: the time-of-day setter writes `time_zero_start_delta`, zeroes
    /// `time_of_next_event`, and re-runs `UseTime`; this is the only clock-adjustment path.
    #[test]
    #[cfg_attr(
        not(feature = "retail-dats"),
        ignore = "reads the retail dats: --features retail-dats"
    )]
    fn setting_the_time_of_day_lands_on_the_time_asked_for() {
        let mut c = retail_clock();
        for want in [0.0f32, 0.25, 0.5, 0.75, 0.99] {
            c.set_time_of_day(12.5, want);
            assert!(
                (c.present_time_of_day - want).abs() < 1e-3,
                "asked for {want}, got {}",
                c.present_time_of_day
            );
            // And it keeps running from there.
            c.use_time(12.5 + 762.0);
            let expect = (want + 0.1) % 1.0;
            assert!(
                (c.present_time_of_day - expect).abs() < 1e-3,
                "{} is not {expect} a tenth of a day later",
                c.present_time_of_day
            );
        }
    }

    /// Oracle: the retail region's 16 named times, each 1/16 of a day apart, and
    /// `calc_time_of_day`'s "last index i such that begin <= f" scan.
    #[test]
    #[cfg_attr(
        not(feature = "retail-dats"),
        ignore = "reads the retail dats: --features retail-dats"
    )]
    fn the_named_time_of_day_is_the_documented_scan() {
        let mut c = retail_clock();
        // 0 = Darktide (midnight), 8 = Midsong (noon), 15 = Gloaming-and-Half.
        for (fraction, index) in [(0.0f32, 0usize), (0.3, 4), (0.5, 8), (0.99, 15)] {
            c.set_time_of_day(0.0, fraction);
            assert_eq!(c.current_time_of_day, index, "at {fraction}");
        }
    }
}
