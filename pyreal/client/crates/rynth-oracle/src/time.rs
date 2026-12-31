//! Times as RynthOracle writes them. UTC times are seconds since 1970.

/// "2d 5h 0m", "12m 4s": seconds only inside the last hour, and once a unit shows each smaller one
/// follows even at zero, so a column keeps its shape as it counts down.
pub fn friendly(secs: i64) -> String {
    let secs = secs.max(0);
    let (d, h, m, s) = (secs / 86_400, secs / 3600 % 24, secs / 60 % 60, secs % 60);
    let mut out = String::new();
    if d > 0 {
        out += &format!("{d}d ");
    }
    if !out.is_empty() || h > 0 {
        out += &format!("{h}h ");
    }
    if !out.is_empty() || m > 0 {
        out += &format!("{m}m ");
    }
    if secs < 3600 && (!out.is_empty() || s > 0) {
        out += &format!("{s}s ");
    }
    if out.is_empty() {
        "0s".into()
    } else {
        out.trim_end().into()
    }
}

/// "1:02:03" (hours unbounded), for buff timers.
pub fn clock(secs: i64) -> String {
    let t = secs.max(0);
    if t >= 3600 {
        format!("{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
    } else {
        format!("{}:{:02}", t / 60, t % 60)
    }
}

/// "3d 4h", "5h 12m", "9m": the guide's short form.
pub fn short(secs: i64) -> String {
    if secs >= 86_400 {
        format!("{}d {}h", secs / 86_400, secs / 3600 % 24)
    } else if secs >= 3600 {
        format!("{}h {:02}m", secs / 3600, secs / 60 % 60)
    } else {
        format!("{}m", ((secs + 59) / 60).max(1))
    }
}

/// "1,234,567".
pub fn number(n: i64) -> String {
    let digits = n.unsigned_abs().to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3 + 1);
    if n < 0 {
        out.push('-');
    }
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// A UTC time as its parts on a clock `offset` seconds from UTC.
fn parts(utc: i64, offset: i32) -> (i64, i64, i64, i64, i64, i64) {
    let t = utc + i64::from(offset);
    let (days, secs) = (t.div_euclid(86_400), t.rem_euclid(86_400));
    // Days to a civil date, in 400-year eras that start on 1 March.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day, secs / 3600, secs / 60 % 60, secs % 60)
}

/// "2026-12-30 14:05" on a clock `offset` seconds from UTC.
pub fn date_time(utc: i64, offset: i32) -> String {
    let (y, mo, d, h, m, _) = parts(utc, offset);
    format!("{y:04}-{mo:02}-{d:02} {h:02}:{m:02}")
}

/// "12-30 14:05".
pub fn month_day_time(utc: i64, offset: i32) -> String {
    date_time(utc, offset)[5..].into()
}

/// "14:05".
pub fn hour_minute(utc: i64, offset: i32) -> String {
    let (.., h, m, _) = parts(utc, offset);
    format!("{h:02}:{m:02}")
}

/// "14:05:09".
pub fn hour_minute_second(utc: i64, offset: i32) -> String {
    let (.., h, m, s) = parts(utc, offset);
    format!("{h:02}:{m:02}:{s:02}")
}

/// "2026-12-30T14:05:09Z", as RynthOracle's files keep a time.
pub(crate) fn iso(utc: i64) -> String {
    let (y, mo, d, h, m, s) = parts(utc, 0);
    format!("{y:04}-{mo:02}-{d:02}T{h:02}:{m:02}:{s:02}Z")
}

/// A time written as [`iso`] writes it, with or without a fraction or an offset; `None` otherwise,
/// and for the year 1 RynthOracle writes for "never".
pub(crate) fn from_iso(text: &str) -> Option<i64> {
    let text = text.trim();
    let num = |r: std::ops::Range<usize>| text.get(r)?.parse::<i64>().ok();
    let (y, mo, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (h, m, s) = (num(11..13)?, num(14..16)?, num(17..19)?);
    if y < 1970 || !(1..=12).contains(&mo) || !(1..=31).contains(&d) {
        return None;
    }
    let rest = text.get(19..)?;
    let zone = rest.trim_start_matches(|c: char| c == '.' || c.is_ascii_digit());
    let offset = match zone.chars().next() {
        Some(sign @ ('+' | '-')) => {
            let secs = zone.get(1..3)?.parse::<i64>().ok()? * 3600
                + zone.get(4..6)?.parse::<i64>().ok()? * 60;
            if sign == '-' {
                -secs
            } else {
                secs
            }
        }
        _ => 0,
    };
    let (y2, m2) = if mo > 2 { (y, mo - 3) } else { (y - 1, mo + 9) };
    let era = y2.div_euclid(400);
    let yoe = y2.rem_euclid(400);
    let doy = (153 * m2 + 2) / 5 + d - 1;
    let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468;
    Some(days * 86_400 + h * 3600 + m * 60 + s - offset)
}
