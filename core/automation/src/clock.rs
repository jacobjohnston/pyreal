//! The clock the engine is given: a steady one for timers and a wall one for the log.

use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The time of day, for log lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct WallTime {
    /// Milliseconds since 1970-01-01 UTC.
    pub unix_ms: u64,
    /// The local time's offset from UTC, in seconds.
    pub utc_offset_secs: i32,
}

/// Where the engine reads the time.
pub trait Clock: Send + Sync {
    /// Steady time since a fixed start; it never goes back.
    fn now(&self) -> Duration;
    /// The time of day.
    fn wall(&self) -> WallTime;
}

/// The machine's clocks.
#[derive(Debug)]
pub struct SystemClock {
    start: Instant,
    utc_offset_secs: i32,
}

impl SystemClock {
    /// The machine's clocks, with the local time `utc_offset_secs` from UTC.
    #[must_use]
    pub fn new(utc_offset_secs: i32) -> Self {
        Self {
            start: Instant::now(),
            utc_offset_secs,
        }
    }
}

impl Clock for SystemClock {
    fn now(&self) -> Duration {
        self.start.elapsed()
    }

    fn wall(&self) -> WallTime {
        let unix_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
        WallTime {
            unix_ms,
            utc_offset_secs: self.utc_offset_secs,
        }
    }
}

/// A clock a test moves by hand; the wall clock moves with it.
#[derive(Debug)]
pub struct FakeClock {
    now: Mutex<Duration>,
    wall_start: WallTime,
}

impl FakeClock {
    /// Steady time zero at `wall_start`.
    #[must_use]
    pub fn new(wall_start: WallTime) -> Self {
        Self {
            now: Mutex::new(Duration::ZERO),
            wall_start,
        }
    }

    /// Move the clock on by `d`.
    pub fn advance(&self, d: Duration) {
        let mut now = self
            .now
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *now += d;
    }
}

impl Clock for FakeClock {
    fn now(&self) -> Duration {
        *self
            .now
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn wall(&self) -> WallTime {
        let ms = u64::try_from(self.now().as_millis()).unwrap_or(u64::MAX);
        WallTime {
            unix_ms: self.wall_start.unix_ms.saturating_add(ms),
            ..self.wall_start
        }
    }
}

/// A share of a frame's time for work spread over frames: some units of work, and no further
/// than a deadline on the engine's clock.
pub struct Budget<'a> {
    clock: &'a dyn Clock,
    until: Duration,
    units: u32,
}

impl<'a> Budget<'a> {
    #[must_use]
    pub fn new(clock: &'a dyn Clock, time: Duration, units: u32) -> Self {
        Self {
            until: clock.now() + time,
            clock,
            units,
        }
    }

    /// Whether any budget is left.
    #[must_use]
    pub fn left(&self) -> bool {
        self.units > 0 && self.clock.now() < self.until
    }

    /// Spend one unit of work; whether there was budget for it.
    pub fn spend(&mut self) -> bool {
        let ok = self.left();
        if ok {
            self.units -= 1;
        }
        ok
    }
}

impl std::fmt::Debug for Budget<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Budget")
            .field("until", &self.until)
            .field("units", &self.units)
            .finish_non_exhaustive()
    }
}

/// `unix_ms` at `offset` as `2026-11-30 16:40:12.345 +01:00`.
#[must_use]
pub fn format_wall(t: WallTime) -> String {
    let local_ms = i128::from(t.unix_ms) + i128::from(t.utc_offset_secs) * 1000;
    let secs = local_ms.div_euclid(1000);
    let ms = local_ms.rem_euclid(1000);
    let days = secs.div_euclid(86_400);
    let day_secs = secs.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    let sign = if t.utc_offset_secs < 0 { '-' } else { '+' };
    let off = t.utc_offset_secs.unsigned_abs();
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}.{ms:03} {sign}{:02}:{:02}",
        day_secs / 3600,
        day_secs % 3600 / 60,
        day_secs % 60,
        off / 3600,
        off % 3600 / 60
    )
}

/// The time of day from [`format_wall`]'s text.
#[must_use]
pub fn parse_wall(s: &str) -> Option<WallTime> {
    let (date, rest) = s.split_once(' ')?;
    let (time, off) = rest.split_once(' ')?;
    let mut dp = date.split('-');
    let y: i128 = dp.next()?.parse().ok()?;
    let m: u32 = dp.next()?.parse().ok()?;
    let d: u32 = dp.next()?.parse().ok()?;
    let (hms, ms) = time.split_once('.')?;
    let mut tp = hms.split(':');
    let h: i128 = tp.next()?.parse().ok()?;
    let mi: i128 = tp.next()?.parse().ok()?;
    let se: i128 = tp.next()?.parse().ok()?;
    let ms: i128 = ms.parse().ok()?;
    let sign = match off.as_bytes().first()? {
        b'+' => 1,
        b'-' => -1,
        _ => return None,
    };
    let (oh, om) = off[1..].split_once(':')?;
    let offset = sign * (oh.parse::<i32>().ok()? * 3600 + om.parse::<i32>().ok()? * 60);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let local = (days_from_civil(y, m, d) * 86_400 + h * 3600 + mi * 60 + se) * 1000 + ms;
    let unix_ms = u64::try_from(local - i128::from(offset) * 1000).ok()?;
    Some(WallTime {
        unix_ms,
        utc_offset_secs: offset,
    })
}

/// `unix_ms` in UTC as `2026-11-22T10:00:00Z`, as .NET writes a UTC time to JSON.
#[must_use]
pub fn format_utc(unix_ms: u64) -> String {
    let secs = i128::from(unix_ms / 1000);
    let (y, m, d) = civil_from_days(secs.div_euclid(86_400));
    let s = secs.rem_euclid(86_400);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        s / 3600,
        s % 3600 / 60,
        s % 60
    )
}

/// A UTC time as .NET writes it (`2026-11-22T10:00:00Z`, with or without fractions of a second,
/// `Z` or `+00:00`), in milliseconds since 1970.
#[must_use]
pub fn parse_utc(s: &str) -> Option<u64> {
    let s = s.trim();
    let s = s
        .strip_suffix('Z')
        .or_else(|| s.strip_suffix("+00:00"))
        .unwrap_or(s);
    let (date, time) = s.split_once('T')?;
    let mut dp = date.split('-');
    let y: i128 = dp.next()?.parse().ok()?;
    let m: u32 = dp.next()?.parse().ok()?;
    let d: u32 = dp.next()?.parse().ok()?;
    let (hms, frac) = time.split_once('.').unwrap_or((time, ""));
    let mut tp = hms.split(':');
    let h: i128 = tp.next()?.parse().ok()?;
    let mi: i128 = tp.next()?.parse().ok()?;
    let se: i128 = tp.next()?.parse().ok()?;
    let ms: i128 = format!("{frac:0<3}").get(..3)?.parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || h > 23 || mi > 59 || se > 60 {
        return None;
    }
    let t = (days_from_civil(y, m, d) * 86_400 + h * 3600 + mi * 60 + se) * 1000 + ms;
    u64::try_from(t).ok()
}

/// Year, month and day of `days` since 1970-01-01 (the proleptic Gregorian calendar).
fn civil_from_days(days: i128) -> (i128, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i128::from(m <= 2);
    (
        y,
        u32::try_from(m).unwrap_or(1),
        u32::try_from(d).unwrap_or(1),
    )
}

/// Days since 1970-01-01 of a calendar date.
fn days_from_civil(y: i128, m: u32, d: u32) -> i128 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let m = i128::from(m);
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + i128::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}
