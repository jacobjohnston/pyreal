//! DreamWeave's fixed clocks: its day, which turns over at midnight US Eastern (the Thread
//! surveys, the Avatar's day and the Allegiance Blessing), Double Marks from 6 to 7 in the
//! morning and in the evening US Pacific, and the daily World Event at 5:30 in the evening US
//! Pacific.
//!
//! The two zones are kept by name, with the United States' daylight saving rule since 2007
//! (from 2:00 on the second Sunday of March to 2:00 on the first Sunday of November), so a time
//! is right on either side of a change. No list of zones is carried for them.

const DAY: i64 = 86_400;
const HOUR: i64 = 3_600;

/// When the World Event starts, in seconds past midnight US Pacific.
pub const WORLD_EVENT_AT: i64 = 17 * HOUR + 30 * 60;

/// When the two Double Marks hours start, in seconds past midnight US Pacific.
pub const DOUBLE_MARKS_AT: [i64; 2] = [6 * HOUR, 18 * HOUR];

/// One of the zones DreamWeave keeps its clocks in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zone {
    /// `America/New_York`.
    Eastern,
    /// `America/Los_Angeles`.
    Pacific,
}

/// Days since 1970 of a date (Hinnant's `days_from_civil`).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The year of a day since 1970 (Hinnant's `civil_from_days`).
fn year_of(days: i64) -> i64 {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let month_from_march = (5 * doy + 2) / 153;
    yoe + era * 400 + i64::from(month_from_march >= 10)
}

/// The day since 1970 of the `nth` Sunday of `month` in `year`.
fn nth_sunday(year: i64, month: i64, nth: i64) -> i64 {
    let first = days_from_civil(year, month, 1);
    // 1970-01-01 was a Thursday: day 3 was the first Sunday.
    let to_sunday = (3 - first).rem_euclid(7);
    first + to_sunday + 7 * (nth - 1)
}

impl Zone {
    /// Its name in the zone list.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Eastern => "America/New_York",
            Self::Pacific => "America/Los_Angeles",
        }
    }

    /// What the player reads it as.
    #[must_use]
    pub const fn words(self) -> &'static str {
        match self {
            Self::Eastern => "US Eastern",
            Self::Pacific => "US Pacific",
        }
    }

    /// Its standard time's shift from UTC, in seconds.
    const fn standard(self) -> i64 {
        match self {
            Self::Eastern => -5 * HOUR,
            Self::Pacific => -8 * HOUR,
        }
    }

    /// Its shift from UTC at `unix`, in seconds: an hour more while daylight saving time is kept.
    #[must_use]
    pub fn offset(self, unix: i64) -> i64 {
        let standard = self.standard();
        let year = year_of((unix + standard).div_euclid(DAY));
        // Both changes are at 2:00 on the clock in use before them.
        let begins = nth_sunday(year, 3, 2) * DAY + 2 * HOUR - standard;
        let ends = nth_sunday(year, 11, 1) * DAY + 2 * HOUR - (standard + HOUR);
        if unix >= begins && unix < ends {
            standard + HOUR
        } else {
            standard
        }
    }

    /// The day `unix` falls on by the zone's clock, counted from 1970.
    #[must_use]
    pub fn day(self, unix: i64) -> i64 {
        (unix + self.offset(unix)).div_euclid(DAY)
    }

    /// Seconds past the zone's midnight at `unix`.
    #[must_use]
    pub fn seconds_of_day(self, unix: i64) -> i64 {
        (unix + self.offset(unix)).rem_euclid(DAY)
    }

    /// The first time after `unix` the zone's clock reads `seconds` past midnight.
    #[must_use]
    pub fn next(self, unix: i64, seconds: i64) -> i64 {
        let mut day = self.day(unix);
        loop {
            let on_clock = day * DAY + seconds;
            // The shift in force at that reading, found from a first guess with today's.
            let at = on_clock - self.offset(on_clock - self.offset(unix));
            if at > unix {
                return at;
            }
            day += 1;
        }
    }
}

/// Double Marks at a moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DoubleMarks {
    /// The hour is on, with this many seconds left.
    On(i64),
    /// The next hour starts in this many seconds.
    In(i64),
}

/// The fixed clocks at a moment, each in seconds from it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Clocks {
    /// Until the server's day turns over.
    pub day_ends: i64,
    pub double_marks: DoubleMarks,
    /// Until the daily World Event starts.
    pub world_event: i64,
}

/// The clocks at `unix`.
#[must_use]
pub fn clocks(unix: i64) -> Clocks {
    let now = Zone::Pacific.seconds_of_day(unix);
    let on = DOUBLE_MARKS_AT
        .iter()
        .find(|at| now >= **at && now < **at + HOUR);
    let double_marks = match on {
        Some(at) => DoubleMarks::On(at + HOUR - now),
        None => DoubleMarks::In(
            DOUBLE_MARKS_AT
                .iter()
                .map(|at| Zone::Pacific.next(unix, *at) - unix)
                .min()
                .unwrap_or(0),
        ),
    };
    Clocks {
        day_ends: Zone::Eastern.next(unix, 0) - unix,
        double_marks,
        world_event: Zone::Pacific.next(unix, WORLD_EVENT_AT) - unix,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A UTC date and time as seconds since 1970.
    fn utc(y: i64, m: i64, d: i64, h: i64, min: i64) -> i64 {
        days_from_civil(y, m, d) * DAY + h * HOUR + min * 60
    }

    #[test]
    fn the_zones_keep_daylight_saving_time_between_march_and_november() {
        // 2026: from March 8 to November 1. 2027: from March 14 to November 7.
        for (at, eastern, pacific) in [
            (utc(2026, 1, 15, 12, 0), -5, -8),
            (utc(2026, 3, 8, 6, 59), -5, -8),
            (utc(2026, 3, 8, 7, 0), -4, -8),
            (utc(2026, 3, 8, 10, 0), -4, -7),
            (utc(2026, 7, 4, 0, 0), -4, -7),
            (utc(2026, 11, 1, 5, 59), -4, -7),
            (utc(2026, 11, 1, 6, 0), -5, -7),
            (utc(2026, 11, 1, 9, 0), -5, -8),
            (utc(2026, 12, 24, 20, 0), -5, -8),
            (utc(2027, 3, 14, 6, 59), -5, -8),
            (utc(2027, 3, 14, 7, 0), -4, -8),
            (utc(2027, 11, 7, 6, 0), -5, -7),
        ] {
            assert_eq!(Zone::Eastern.offset(at), eastern * HOUR, "eastern at {at}");
            assert_eq!(Zone::Pacific.offset(at), pacific * HOUR, "pacific at {at}");
        }
        assert_eq!(Zone::Eastern.name(), "America/New_York");
        assert_eq!(Zone::Pacific.name(), "America/Los_Angeles");
    }

    #[test]
    fn the_day_turns_over_at_midnight_us_eastern_in_winter_and_in_summer() {
        // Winter: midnight Eastern is 05:00 UTC.
        let c = clocks(utc(2026, 12, 25, 1, 0));
        assert_eq!(c.day_ends, 4 * HOUR);
        // Summer: 04:00 UTC.
        let c = clocks(utc(2026, 7, 4, 1, 0));
        assert_eq!(c.day_ends, 3 * HOUR);
        // At the turn itself the next one is a day away.
        assert_eq!(clocks(utc(2026, 7, 4, 4, 0)).day_ends, DAY);
        // The night the clocks go back has an hour more.
        assert_eq!(clocks(utc(2026, 11, 1, 4, 0)).day_ends, 25 * HOUR);
        let (before, after) = (utc(2026, 12, 25, 4, 59), utc(2026, 12, 25, 5, 0));
        assert_ne!(Zone::Eastern.day(before), Zone::Eastern.day(after));
        assert_eq!(
            Zone::Eastern.day(after),
            Zone::Eastern.day(utc(2026, 12, 26, 4, 59))
        );
    }

    #[test]
    fn the_world_event_is_at_half_past_five_us_pacific() {
        // Winter: 17:30 Pacific is 01:30 UTC the next day.
        assert_eq!(clocks(utc(2026, 12, 25, 0, 48)).world_event, 42 * 60);
        // Summer: 00:30 UTC.
        assert_eq!(clocks(utc(2026, 7, 4, 0, 0)).world_event, 30 * 60);
        // Just after it, the next is a day away.
        assert_eq!(clocks(utc(2026, 7, 4, 0, 30)).world_event, DAY);
        // Across the change in March the day before is an hour short.
        assert_eq!(clocks(utc(2026, 3, 8, 1, 30)).world_event, 23 * HOUR);
    }

    #[test]
    fn double_marks_runs_for_an_hour_from_six_morning_and_evening_us_pacific() {
        // Winter: 06:00 Pacific is 14:00 UTC, 18:00 is 02:00 UTC.
        assert_eq!(
            clocks(utc(2026, 12, 24, 13, 35)).double_marks,
            DoubleMarks::In(25 * 60)
        );
        assert_eq!(
            clocks(utc(2026, 12, 24, 14, 0)).double_marks,
            DoubleMarks::On(HOUR)
        );
        assert_eq!(
            clocks(utc(2026, 12, 24, 14, 25)).double_marks,
            DoubleMarks::On(35 * 60)
        );
        assert_eq!(
            clocks(utc(2026, 12, 24, 15, 0)).double_marks,
            DoubleMarks::In(11 * HOUR)
        );
        assert_eq!(
            clocks(utc(2026, 12, 25, 2, 30)).double_marks,
            DoubleMarks::On(30 * 60)
        );
        // Summer: an hour earlier in UTC.
        assert_eq!(
            clocks(utc(2026, 7, 4, 13, 30)).double_marks,
            DoubleMarks::On(30 * 60)
        );
    }
}
