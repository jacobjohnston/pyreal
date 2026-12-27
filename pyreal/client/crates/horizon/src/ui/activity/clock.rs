//! DreamWeave's two clocks on the wall: the daily World Event at 5:30 PM US Pacific, and the
//! survey day that turns at midnight US Eastern. Both follow daylight time by the United States'
//! rule since 2007: on from 2:00 AM on March's second Sunday to 2:00 AM on November's first.

/// US Pacific and US Eastern standard time, in seconds east of UTC.
pub const PACIFIC: i64 = -8 * 3600;
pub const EASTERN: i64 = -5 * 3600;

/// The daily World Event's time of day in the Pacific zone, in seconds after midnight.
const DAILY_EVENT: i64 = 17 * 3600 + 30 * 60;

const DAY: i64 = 86_400;

/// The days from 1970-01-01 to the civil date `y`-`m`-`d`.
const fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The civil year `days` after 1970-01-01 falls in.
const fn year_of(days: i64) -> i64 {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let month = (5 * doy + 2) / 153;
    yoe + era * 400 + if month >= 10 { 1 } else { 0 }
}

/// The day, from 1970-01-01, of the `nth` Sunday of month `m` in year `y`.
const fn nth_sunday(y: i64, m: i64, nth: i64) -> i64 {
    let first = days_from_civil(y, m, 1);
    // 1970-01-01 was a Thursday: Sunday is 0.
    let weekday = (first + 4).rem_euclid(7);
    first + (7 - weekday) % 7 + 7 * (nth - 1)
}

/// How far the zone whose standard time is `standard` stands from UTC at `utc` (Unix seconds),
/// in seconds east: an hour more while daylight time is on.
#[must_use]
pub const fn offset(utc: i64, standard: i64) -> i64 {
    let year = year_of(utc.div_euclid(DAY));
    let on = nth_sunday(year, 3, 2) * DAY + 2 * 3600 - standard;
    let off = nth_sunday(year, 11, 1) * DAY + 2 * 3600 - (standard + 3600);
    if utc >= on && utc < off {
        standard + 3600
    } else {
        standard
    }
}

/// The next daily World Event at or after `utc`, in Unix seconds: 5:30 PM in the Pacific zone.
#[must_use]
pub const fn next_daily_event(utc: i64) -> i64 {
    let day = (utc + offset(utc, PACIFIC)).div_euclid(DAY);
    let today = at_pacific(day, utc);
    if today >= utc {
        today
    } else {
        at_pacific(day + 1, utc)
    }
}

/// 5:30 PM on the Pacific zone's `day`, in Unix seconds; `near` is a time within a day of it.
const fn at_pacific(day: i64, near: i64) -> i64 {
    let local = day * DAY + DAILY_EVENT;
    // The offset at a first guess, then at the time that guess gives.
    let guess = local - offset(near, PACIFIC);
    local - offset(guess, PACIFIC)
}

/// The survey day `utc` falls in: days counted in the Eastern zone.
#[must_use]
pub const fn survey_day(utc: i64) -> i64 {
    (utc + offset(utc, EASTERN)).div_euclid(DAY)
}

/// The seconds from `utc` to the next midnight in the Eastern zone, when the survey count resets.
#[must_use]
pub const fn until_survey_reset(utc: i64) -> i64 {
    let local = utc + offset(utc, EASTERN);
    DAY - local.rem_euclid(DAY)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A UTC date and time in Unix seconds.
    const fn utc(y: i64, m: i64, d: i64, h: i64, min: i64) -> i64 {
        days_from_civil(y, m, d) * DAY + h * 3600 + min * 60
    }

    #[test]
    fn the_zones_follow_daylight_time_by_the_united_states_rule() {
        assert_eq!(utc(1970, 1, 1, 0, 0), 0);
        assert_eq!(utc(2026, 12, 20, 1, 30), 1_797_730_200);
        // 2026: on March 8, off November 1. 2027: on March 14, off November 7.
        assert_eq!(offset(utc(2026, 1, 15, 12, 0), PACIFIC), -8 * 3600);
        assert_eq!(offset(utc(2026, 3, 8, 9, 59), PACIFIC), -8 * 3600);
        assert_eq!(offset(utc(2026, 3, 8, 10, 0), PACIFIC), -7 * 3600);
        assert_eq!(offset(utc(2026, 7, 4, 0, 0), PACIFIC), -7 * 3600);
        assert_eq!(offset(utc(2026, 11, 1, 8, 59), PACIFIC), -7 * 3600);
        assert_eq!(offset(utc(2026, 11, 1, 9, 0), PACIFIC), -8 * 3600);
        assert_eq!(offset(utc(2027, 3, 14, 6, 59), EASTERN), -5 * 3600);
        assert_eq!(offset(utc(2027, 3, 14, 7, 0), EASTERN), -4 * 3600);
        assert_eq!(offset(utc(2027, 11, 7, 5, 59), EASTERN), -4 * 3600);
        assert_eq!(offset(utc(2027, 11, 7, 6, 0), EASTERN), -5 * 3600);
    }

    #[test]
    fn the_daily_world_event_is_at_half_past_five_pacific_in_winter_and_summer() {
        // Winter: 5:30 PM Pacific is 1:30 AM UTC the next day.
        let event = utc(2026, 12, 20, 1, 30);
        assert_eq!(next_daily_event(utc(2026, 12, 19, 20, 0)), event);
        assert_eq!(next_daily_event(event), event, "at the minute itself");
        assert_eq!(next_daily_event(event + 1), event + DAY);
        // Summer: 12:30 AM UTC.
        assert_eq!(
            next_daily_event(utc(2026, 7, 1, 12, 0)),
            utc(2026, 7, 2, 0, 30)
        );
        // Across the change: the evening after the clocks go forward is 23 hours on.
        let before = utc(2026, 3, 8, 1, 30);
        assert_eq!(next_daily_event(before), before);
        assert_eq!(next_daily_event(before + 1), before + 23 * 3600);
        // And 25 hours on after they go back.
        let before = utc(2026, 11, 1, 0, 30);
        assert_eq!(next_daily_event(before + 1), before + 25 * 3600);
    }

    #[test]
    fn the_survey_day_turns_at_midnight_eastern() {
        // 11:59 PM and midnight Eastern in winter: 4:59 and 5:00 AM UTC.
        let late = utc(2026, 12, 24, 4, 59);
        let midnight = utc(2026, 12, 24, 5, 0);
        assert_eq!(survey_day(late) + 1, survey_day(midnight));
        assert_eq!(until_survey_reset(late), 60);
        assert_eq!(until_survey_reset(midnight), DAY);
        // In summer the day turns at 4:00 AM UTC.
        assert_eq!(
            survey_day(utc(2026, 7, 4, 3, 59)) + 1,
            survey_day(utc(2026, 7, 4, 4, 0))
        );
    }
}
