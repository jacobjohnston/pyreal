//! The session's experience numbers, for the Experience Tracker and the EXP bar's tooltip, so the
//! two always agree: experience and luminance earned and per hour, the last five minutes, kills,
//! experience per kill, time to the next level and deaths, since the character came into the world
//! or the last Reset.
//!
//! The game says nothing about where experience comes from. A rise in total experience within a
//! few seconds of one of the player's kill lines is that kill's; any other rise (a fellow's share,
//! allegiance pass-up, a quest) is counted as shared and passed up.

use std::collections::VecDeque;

use crate::ui::game::GameState;

/// The world policy's key for the tracker and the tooltip's rate.
pub const FEATURE: &str = "tracker";

/// How far apart, in seconds, a kill line and a rise in experience may come and be one kill's.
pub const KILL_XP_SECONDS: f64 = 3.0;

/// The recent window, in seconds.
pub const RECENT_SECONDS: f64 = 300.0;

/// How long a session must run, in seconds, before it gives rates per hour.
pub const RATE_AFTER: f64 = 60.0;

/// The numbers counted since the session began.
#[derive(Debug, Default)]
pub struct SessionRates {
    /// Who the session is for, and when it began.
    who: Option<String>,
    began: f64,
    last_xp: Option<u64>,
    last_lum: Option<i64>,
    /// The luminance a server keeps in its bank (DreamWeave's), at its last reading.
    last_banked: Option<i64>,
    /// The server's own count of luminance earned this login, at its last reading.
    last_earned: Option<i64>,
    last_deaths: Option<i32>,
    /// Experience from the player's own kills, and the rest.
    own_xp: u64,
    shared_xp: u64,
    luminance: u64,
    kills: u32,
    /// Kills whose experience came.
    paid_kills: u32,
    deaths: u32,
    /// Kills (by the name the kill line gives) and rises in experience not yet paired, with when
    /// each came.
    unpaid_kills: VecDeque<(f64, String)>,
    unpaired_xp: VecDeque<(f64, u64)>,
    /// Experience and luminance by when it came, for the recent window.
    recent_xp: VecDeque<(f64, u64)>,
    recent_lum: VecDeque<(f64, u64)>,
}

/// What the tracker and the tooltip show, at one moment.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Rates {
    /// Seconds since the session began.
    pub elapsed: f64,
    pub xp: u64,
    pub xp_per_hour: Option<f64>,
    pub xp_recent: u64,
    pub kills: u32,
    pub kills_per_hour: Option<f64>,
    pub xp_per_kill: Option<u64>,
    pub shared_xp: u64,
    pub luminance: u64,
    pub luminance_per_hour: Option<f64>,
    pub luminance_recent: u64,
    pub deaths: u32,
    /// Seconds to the next level at the session's rate.
    pub level_in: Option<f64>,
}

impl SessionRates {
    /// The character left the world: the next time in is a new session.
    pub fn left_world(&mut self) {
        self.who = None;
    }

    /// Begin again at `now`, from the character's numbers as they stand.
    pub fn reset(&mut self, now: f64) {
        let who = self.who.take();
        // The server's count goes on: the next rise is measured from where it stands.
        let last_earned = self.last_earned;
        *self = Self {
            who,
            began: now,
            last_earned,
            ..Self::default()
        };
    }

    /// Follow the character at `now`, given the names the kill lines this frame give. Returns
    /// the kills whose experience came this frame, each with its experience.
    pub fn follow(&mut self, state: &GameState, now: f64, kills: &[String]) -> Vec<(String, u64)> {
        if !state.in_world || state.name.is_empty() {
            return Vec::new();
        }
        let who = format!("{}|{}", state.address, state.name);
        if self.who.as_deref() != Some(who.as_str()) {
            self.who = Some(who);
            self.reset(now);
            self.last_earned = None;
        }
        for name in kills {
            self.kills += 1;
            self.unpaid_kills.push_back((now, name.clone()));
        }
        // Experience only rises; a fall (an enlightenment) starts the count from there. The level's
        // numbers come with the total, so without them the total is not known yet.
        if state.xp_next.is_some() {
            if let Some(last) = self.last_xp {
                if state.total_xp > last {
                    let gained = state.total_xp - last;
                    self.unpaired_xp.push_back((now, gained));
                    self.recent_xp.push_back((now, gained));
                }
            }
            self.last_xp = Some(state.total_xp);
        }
        let lum = state.luminance.0;
        if let Some(last) = self.last_lum {
            if lum > last {
                let gained = u64::try_from(lum - last).unwrap_or(0);
                self.luminance += gained;
                self.recent_lum.push_back((now, gained));
            }
        }
        self.last_lum = Some(lum);
        // The server's count of what was earned this login: its first reading is where it stood.
        if let Some(total) = state.luminance_earned {
            if let Some(last) = self.last_earned.filter(|last| total > *last) {
                let gained = u64::try_from(total - last).unwrap_or(0);
                self.luminance += gained;
                self.recent_lum.push_back((now, gained));
            }
            self.last_earned = Some(total);
        }
        if let Some(d) = state.deaths {
            if let Some(last) = self.last_deaths {
                self.deaths += u32::try_from(d - last).unwrap_or(0);
            }
            self.last_deaths = Some(d);
        }
        let paid = self.pair(now);
        while self
            .recent_xp
            .front()
            .is_some_and(|(t, _)| now - t > RECENT_SECONDS)
        {
            self.recent_xp.pop_front();
        }
        while self
            .recent_lum
            .front()
            .is_some_and(|(t, _)| now - t > RECENT_SECONDS)
        {
            self.recent_lum.pop_front();
        }
        paid
    }

    /// A reading at `now` of the luminance a server banks for the character, where the character's
    /// own never rises: what it gained since the last reading counts as earned.
    pub fn banked_luminance(&mut self, value: i64, now: f64) {
        // Where the server counts what was earned, that count is the one used.
        if self.who.is_none() || self.last_earned.is_some() {
            return;
        }
        if let Some(last) = self.last_banked.filter(|last| value > *last) {
            let gained = u64::try_from(value - last).unwrap_or(0);
            self.luminance += gained;
            self.recent_lum.push_back((now, gained));
        }
        self.last_banked = Some(value);
    }

    /// Pair kills with the rises in experience near them; what is left too long is let go, a
    /// rise as shared experience.
    fn pair(&mut self, now: f64) -> Vec<(String, u64)> {
        let mut paid = Vec::new();
        while let (Some((kill, _)), Some(&(at, xp))) =
            (self.unpaid_kills.front(), self.unpaired_xp.front())
        {
            if (kill - at).abs() > KILL_XP_SECONDS {
                break;
            }
            if let Some((_, name)) = self.unpaid_kills.pop_front() {
                paid.push((name, xp));
            }
            self.unpaired_xp.pop_front();
            self.own_xp += xp;
            self.paid_kills += 1;
        }
        while self
            .unpaired_xp
            .front()
            .is_some_and(|(t, _)| now - t > KILL_XP_SECONDS)
        {
            if let Some((_, xp)) = self.unpaired_xp.pop_front() {
                self.shared_xp += xp;
            }
        }
        while self
            .unpaid_kills
            .front()
            .is_some_and(|(t, _)| now - t > KILL_XP_SECONDS)
        {
            self.unpaid_kills.pop_front();
        }
        paid
    }

    /// The numbers at `now`, with `state` for the experience the level still wants.
    #[must_use]
    pub fn rates(&self, state: &GameState, now: f64) -> Rates {
        let elapsed = (now - self.began).max(0.0);
        let pending: u64 = self.unpaired_xp.iter().map(|(_, x)| x).sum();
        let xp = self.own_xp + self.shared_xp + pending;
        #[allow(clippy::cast_precision_loss)]
        let per_hour = |n: u64| (elapsed >= RATE_AFTER).then(|| n as f64 * 3_600.0 / elapsed);
        let xp_per_hour = per_hour(xp);
        let level_in = match (xp_per_hour, state.xp_this, state.xp_next) {
            (Some(rate), Some(into), Some(span)) if rate > 0.0 && !state.xp_capped => {
                #[allow(clippy::cast_precision_loss)]
                let left = span.saturating_sub(into) as f64;
                Some(left / rate * 3_600.0)
            }
            _ => None,
        };
        Rates {
            elapsed,
            xp,
            xp_per_hour,
            xp_recent: self.recent_xp.iter().map(|(_, x)| x).sum(),
            kills: self.kills,
            kills_per_hour: per_hour(u64::from(self.kills)),
            xp_per_kill: (self.paid_kills > 0).then(|| self.own_xp / u64::from(self.paid_kills)),
            shared_xp: self.shared_xp,
            luminance: self.luminance,
            luminance_per_hour: per_hour(self.luminance),
            luminance_recent: self.recent_lum.iter().map(|(_, x)| x).sum(),
            deaths: self.deaths,
            level_in,
        }
    }
}

/// The most level `/ra xp` reaches for, as RynthAi's.
pub const XP_REPORT_MOST_LEVEL: u32 = 2_000;

/// `/ra xp`'s line: the session's experience and rates, and what reaches `target` (the next level
/// for none) at the session's rate. `chart` is the total experience that reaches each level;
/// past its end the level is out of reach.
#[must_use]
pub fn xp_report(r: &Rates, level: u32, total: u64, target: Option<u32>, chart: &[u64]) -> String {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let whole = |n: f64| grouped(n.max(0.0).round() as u64);
    let recent_secs = r.elapsed.min(RECENT_SECONDS);
    #[allow(clippy::cast_precision_loss)]
    let recent = (recent_secs >= RATE_AFTER).then(|| r.xp_recent as f64 * 3_600.0 / recent_secs);
    let mut text = format!("You earned {} XP in {}", grouped(r.xp), clock(r.elapsed));
    match (r.xp_per_hour, recent) {
        (Some(h), Some(m)) => text.push_str(&format!(
            " ({} per hour overall, {} per hour over the last 5 minutes).",
            whole(h),
            whole(m)
        )),
        _ => text.push_str(". Hourly rates appear after the first minute."),
    }
    if level == 0 || total == 0 {
        return text;
    }
    let target = target.unwrap_or(level + 1);
    let Some(need) = usize::try_from(target).ok().and_then(|t| chart.get(t)) else {
        text.push_str(&format!(" Level {target} exceeds this server's level cap."));
        return text;
    };
    let Some(left) = need.checked_sub(total).filter(|l| *l > 0) else {
        text.push_str(&format!(" You have already reached level {target}."));
        return text;
    };
    text.push_str(&format!(" XP needed for level {target}: {}", grouped(left)));
    match r.xp_per_hour.filter(|h| *h > 0.0) {
        #[allow(clippy::cast_precision_loss)]
        Some(h) => text.push_str(&format!(
            " (approximately {} at the current rate).",
            clock(left as f64 / h * 3_600.0)
        )),
        None => text.push('.'),
    }
    text
}

/// 1,234,567.
#[must_use]
pub fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Hours, minutes and seconds as 00:06:21, the hours not wrapped at a day.
#[must_use]
pub fn clock(seconds: f64) -> String {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let s = if seconds.is_finite() {
        seconds.max(0.0) as u64
    } else {
        0
    };
    format!("{:02}:{:02}:{:02}", s / 3_600, s / 60 % 60, s % 60)
}

/// A large number shortened: 950, 18.6K, 4.12M, 1.20B.
#[must_use]
pub fn short(n: f64) -> String {
    let n = n.max(0.0);
    let (v, unit) = if n >= 1e9 {
        (n / 1e9, "B")
    } else if n >= 1e6 {
        (n / 1e6, "M")
    } else if n >= 1e4 {
        (n / 1e3, "K")
    } else {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        return crate::ui::hud::grouped(n.round() as u64);
    };
    // 999.96K rounds to the next unit: 1M, not 1000K.
    if v >= 999.5 && unit != "B" {
        return short(if unit == "K" { 1e6 } else { 1e9 });
    }
    let digits = if v >= 100.0 {
        format!("{v:.0}")
    } else if v >= 10.0 {
        format!("{v:.1}")
    } else {
        format!("{v:.2}")
    };
    // 60K, not 60.0K.
    let digits = if digits.contains('.') {
        digits.trim_end_matches('0').trim_end_matches('.')
    } else {
        &digits
    };
    format!("{digits}{unit}")
}

/// Seconds as hours and minutes: 2h 31m, 14m, under a minute.
#[must_use]
pub fn span(seconds: f64) -> String {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let m = (seconds.max(0.0) / 60.0).round() as u64;
    match (m / 60, m % 60) {
        (0, 0) => "under a minute".to_owned(),
        (0, m) => format!("{m}m"),
        (h, m) if h >= 100 => {
            let h = h + u64::from(m >= 30);
            format!("{}d {}h", h / 24, h % 24)
        }
        (h, m) => format!("{h}h {m}m"),
    }
}

/// The tooltip line the EXP bar adds: the session's rate and the time to the next level, once the
/// session has run long enough to say.
#[must_use]
pub fn tooltip_line(r: &Rates, next_level: u32) -> Option<String> {
    let rate = r.xp_per_hour.filter(|x| *x > 0.0)?;
    let mut line = format!("This session: {} XP an hour.", short(rate));
    if let Some(t) = r.level_in {
        line.push_str(&format!(" Level {next_level} {}.", level_in_words(t)));
    }
    Some(line)
}

/// When the next level comes, `t` seconds on: "in under a minute", "in about 2 hours".
#[must_use]
pub fn level_in_words(t: f64) -> String {
    if t < 60.0 {
        "in under a minute".to_owned()
    } else {
        format!("in about {}", words(t))
    }
}

/// Seconds in words, for a sentence: 3 minutes, 2 hours and 31 minutes, 4 days.
fn words(seconds: f64) -> String {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let m = (seconds / 60.0).round() as u64;
    let plural = |n: u64, w: &str| format!("{n} {w}{}", if n == 1 { "" } else { "s" });
    match (m / 60, m % 60) {
        (0, m) => plural(m, "minute"),
        (h, _) if h >= 48 => plural(h / 24, "day"),
        (h, 0) => plural(h, "hour"),
        (h, m) => format!("{} and {}", plural(h, "hour"), plural(m, "minute")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_xp_report_says_the_rates_and_what_reaches_a_level() {
        let r = Rates {
            elapsed: 381.0,
            xp: 5_166_609_103,
            xp_per_hour: Some(48_772_677_387.0),
            xp_recent: 4_447_261_778,
            ..Rates::default()
        };
        let chart: Vec<u64> = (0..300_u64).map(|l| l * 1_000_000_000).collect();
        assert_eq!(
            xp_report(&r, 12, 2_000_000_000, None, &chart),
            "You earned 5,166,609,103 XP in 00:06:21 (48,772,677,387 per hour overall, \
             53,367,141,336 per hour over the last 5 minutes). XP needed for level 13: \
             11,000,000,000 (approximately 00:13:31 at the current rate)."
        );
        assert!(xp_report(&r, 12, 2_000_000_000, Some(2), &chart)
            .ends_with("You have already reached level 2."));
        assert!(xp_report(&r, 12, 2_000_000_000, Some(500), &chart)
            .ends_with("Level 500 exceeds this server's level cap."));
        let early = Rates {
            elapsed: 30.0,
            ..Rates::default()
        };
        assert_eq!(
            xp_report(&early, 0, 0, None, &chart),
            "You earned 0 XP in 00:00:30. Hourly rates appear after the first minute."
        );
        assert_eq!(grouped(1_234_567), "1,234,567");
        assert_eq!(grouped(950), "950");
        assert_eq!(clock(90_061.0), "25:01:01");
    }

    fn at(xp: u64) -> GameState {
        GameState {
            in_world: true,
            name: "Ardent".into(),
            total_xp: xp,
            xp_this: Some(40_000),
            xp_next: Some(100_000),
            deaths: Some(3),
            ..GameState::default()
        }
    }

    #[test]
    fn experience_near_a_kill_is_the_kill_s_and_the_rest_is_shared() {
        let mut r = SessionRates::default();
        r.follow(&at(1_000), 0.0, &[]);
        // A kill line, then its experience a moment later.
        r.follow(&at(1_000), 10.0, &["Drudge Prowler".to_owned()]);
        r.follow(&at(2_200), 11.0, &[]);
        // Experience with no kill near it: a fellow's share or pass-up.
        r.follow(&at(2_500), 30.0, &[]);
        r.follow(&at(2_500), 40.0, &[]);
        let rates = r.rates(&at(2_500), 40.0);
        assert_eq!(rates.kills, 1);
        assert_eq!(rates.xp_per_kill, Some(1_200));
        assert_eq!(rates.shared_xp, 300);
        assert_eq!(rates.xp, 1_500);
        assert_eq!(rates.xp_per_hour, None, "under a minute gives no rate");
    }

    #[test]
    fn rates_come_per_hour_and_the_level_time_from_the_rate() {
        let mut r = SessionRates::default();
        r.follow(&at(0), 0.0, &[]);
        r.follow(&at(0), 1.0, &[]);
        r.follow(&at(6_000), 360.0, &[]);
        let rates = r.rates(&at(6_000), 360.0);
        assert_eq!(rates.xp_per_hour, Some(60_000.0));
        // 60,000 left at 60,000 an hour.
        assert_eq!(rates.level_in, Some(3_600.0));
        assert_eq!(rates.xp_recent, 6_000);
        assert_eq!(
            tooltip_line(&rates, 61).as_deref(),
            Some("This session: 60K XP an hour. Level 61 in about 1 hour.")
        );
        // Five minutes on, the recent window has let it go.
        r.follow(&at(6_000), 700.0, &[]);
        assert_eq!(r.rates(&at(6_000), 700.0).xp_recent, 0);
    }

    #[test]
    fn deaths_count_from_the_game_s_death_count_and_reset_starts_over() {
        let mut r = SessionRates::default();
        r.follow(&at(0), 0.0, &[]);
        let mut died = at(0);
        died.deaths = Some(4);
        r.follow(&died, 5.0, &[]);
        assert_eq!(r.rates(&died, 5.0).deaths, 1);
        r.reset(6.0);
        r.follow(&died, 7.0, &["Drudge Prowler".to_owned()]);
        let rates = r.rates(&died, 7.0);
        assert_eq!((rates.deaths, rates.kills), (0, 1));
    }

    #[test]
    fn luminance_a_server_banks_counts_as_it_rises() {
        let mut r = SessionRates::default();
        r.banked_luminance(1_000, 0.0);
        assert_eq!(r.rates(&at(0), 0.0).luminance, 0, "not in the world yet");
        r.follow(&at(0), 0.0, &[]);
        r.banked_luminance(1_000, 1.0);
        r.banked_luminance(1_500, 2.0);
        r.banked_luminance(1_200, 3.0);
        r.banked_luminance(1_300, 4.0);
        assert_eq!(r.rates(&at(0), 4.0).luminance, 600, "rises only");
    }

    #[test]
    fn luminance_the_server_counts_is_used_in_place_of_the_bank() {
        let mut r = SessionRates::default();
        let mut s = at(0);
        s.luminance_earned = Some(0);
        r.follow(&s, 0.0, &[]);
        s.luminance_earned = Some(400);
        r.follow(&s, 1.0, &[]);
        // The bank's readings no longer count, or each gain would count twice.
        r.banked_luminance(1_000, 1.5);
        r.banked_luminance(9_000, 2.0);
        s.luminance_earned = Some(650);
        r.follow(&s, 3.0, &[]);
        assert_eq!(r.rates(&s, 3.0).luminance, 650);
        // Begun again, the count goes on from where it stands.
        r.reset(4.0);
        s.luminance_earned = Some(700);
        r.follow(&s, 5.0, &[]);
        assert_eq!(r.rates(&s, 5.0).luminance, 50);
        // A new login starts the server's count at 0 again.
        r.left_world();
        s.luminance_earned = Some(0);
        r.follow(&s, 6.0, &[]);
        s.luminance_earned = Some(30);
        r.follow(&s, 7.0, &[]);
        assert_eq!(r.rates(&s, 7.0).luminance, 30);
    }

    #[test]
    fn coming_back_into_the_world_begins_a_new_session() {
        let mut r = SessionRates::default();
        r.follow(&at(0), 0.0, &[]);
        r.follow(&at(6_000), 400.0, &[]);
        r.left_world();
        r.follow(&at(9_000), 7_600.0, &[]);
        let rates = r.rates(&at(9_000), 7_601.0);
        assert!(rates.elapsed < 10.0, "{}", rates.elapsed);
        assert_eq!(rates.xp, 0);
    }

    #[test]
    fn numbers_are_shortened_and_spans_worded() {
        assert_eq!(short(950.0), "950");
        assert_eq!(short(18_600.0), "18.6K");
        assert_eq!(short(4_120_000.0), "4.12M");
        assert_eq!(short(1_200_000.0), "1.2M");
        assert_eq!(short(999_960.0), "1M");
        assert_eq!(short(999_960_000.0), "1B");
        assert_eq!(short(999_400.0), "999K");
        assert_eq!(span(9_060.0), "2h 31m");
        assert_eq!(span(20.0), "under a minute");
        assert_eq!(span(430_200.0), "5d 0h");
        assert_eq!(span(430_000.0), "4d 23h");
        assert_eq!(words(9_060.0), "2 hours and 31 minutes");
    }
}
