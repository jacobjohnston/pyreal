//! Class ability points on DreamWeave, read from `/abilities points` (the points available and
//! earned, and each lane's purchases and next price) and from the grants that say a point was
//! gained, with the price curve each lane follows.
//!
//! The curve is the server's rule: the `n`th point bought in a lane costs
//! `base * r1^(min(n, bp1) - 1) * r2^(clamp(n - bp1, 0, bp2 - bp1)) * r3^(max(n - bp2, 0))`,
//! luminance from 1,000,000 (x1.25 to the 10th, x1.5 to the 20th, x1.75 after) and experience from
//! 200,000,000,000 (x1.4 each, from level 275). The server's quote of the next price is what the
//! readout trusts; the curve scales to it when they differ.

use std::sync::LazyLock;

use regex::Regex;

use super::bank::number;

fn re(p: &str) -> Regex {
    Regex::new(&p.replace("{N}", r"([\d,]+)")).expect("a valid pattern")
}

static POINTS: LazyLock<Regex> =
    LazyLock::new(|| re(r"^Points:\s*{N} available,\s*{N} lifetime earned\.\s*$"));
static LEARN: LazyLock<Regex> = LazyLock::new(|| {
    re(r"^You have (?:learned|unlearned) .*\bPoints:\s*{N} available,\s*{N} lifetime earned\.\s*$")
});
static LUM: LazyLock<Regex> = LazyLock::new(|| {
    re(r"^Luminance purchases:\s*{N} bought so far; the next point costs {N} Luminance\.")
});
static XP: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^Experience purchases:\s*{N} bought so far; the next point costs {N} experience and you have {N} unassigned\.",
    )
});
static XP_LOCKED: LazyLock<Regex> =
    LazyLock::new(|| re(r"^Experience purchases:\s*unlocked at level {N} \(you are {N}\)\."));
static OFF: LazyLock<Regex> =
    LazyLock::new(|| re(r"^Class abilities are not currently enabled on this server\.\s*$"));
/// A rank bought at a class trainer: `You learn Parry rank 2. (5 class ability points left.)`.
static RANK: LazyLock<Regex> =
    LazyLock::new(|| re(r"^You learn .+ rank {N}\. \({N} class ability points? left\.\)\s*$"));
static GAIN: LazyLock<Regex> =
    LazyLock::new(|| re(r"^You gain {N} class ability points? from (.+?)\. Available: {N}\."));

/// One lane's price curve.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Curve {
    pub base: f64,
    pub ratios: [f64; 3],
    pub breakpoints: [u32; 2],
}

impl Curve {
    /// The luminance lane.
    pub const LUMINANCE: Self = Self {
        base: 1_000_000.0,
        ratios: [1.25, 1.5, 1.75],
        breakpoints: [10, 20],
    };
    /// The experience lane.
    pub const EXPERIENCE: Self = Self {
        base: 200_000_000_000.0,
        ratios: [1.4, 1.4, 1.4],
        breakpoints: [1, 1],
    };

    /// The unrounded price of the `n`th point (from 1).
    #[must_use]
    pub fn raw(&self, n: u32) -> f64 {
        if n < 1 {
            return 0.0;
        }
        let [b1, b2] = self.breakpoints;
        let width = b2.saturating_sub(b1);
        let e1 = n.min(b1).saturating_sub(1);
        let e2 = n.saturating_sub(b1).min(width);
        let e3 = n.saturating_sub(b2);
        let pow = |r: f64, e: u32| r.powi(i32::try_from(e).unwrap_or(i32::MAX));
        self.base * pow(self.ratios[0], e1) * pow(self.ratios[1], e2) * pow(self.ratios[2], e3)
    }

    /// The `n`th point's price as the server rounds it.
    #[must_use]
    pub fn cost(&self, n: u32) -> u64 {
        to_u64(self.raw(n))
    }

    /// What `count` more points cost after `bought`: the unrounded prices summed, rounded once.
    #[must_use]
    pub fn cost_of(&self, bought: u32, count: u32) -> u64 {
        to_u64((1..=count).map(|i| self.raw(bought + i)).sum())
    }

    /// This curve scaled so the point after `bought` costs `quoted`, and whether it already did.
    #[must_use]
    pub fn fit(self, bought: u32, quoted: u64) -> (Self, bool) {
        if quoted == 0 || self.cost(bought + 1) == quoted {
            return (self, true);
        }
        let shape = self.raw(bought + 1) / self.base;
        if !(shape.is_finite() && shape > 0.0) {
            return (self, true);
        }
        #[allow(clippy::cast_precision_loss)]
        // LINT-OK: a price, where a ratio of doubles is the server's own arithmetic.
        let base = quoted as f64 / shape;
        (Self { base, ..self }, false)
    }

    /// How many points `budget` buys after `bought`, one at a time, and what they cost.
    #[must_use]
    pub fn affordable(&self, bought: u32, budget: u64) -> (u32, u64) {
        let (mut count, mut spent) = (0, 0u64);
        while count < 10_000 {
            let next = self.cost(bought + count + 1);
            if next == u64::MAX || next > budget - spent {
                break;
            }
            spent += next;
            count += 1;
        }
        (count, spent)
    }
}

fn to_u64(v: f64) -> u64 {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    // LINT-OK: clamped to u64's range first.
    if v.is_nan() || v < 0.0 {
        0
    } else if v >= 1.8e19 {
        u64::MAX
    } else {
        v.round() as u64
    }
}

/// A number with thousands' commas, with words from a billion up: "392,000,000,000 (392 billion)".
#[must_use]
pub fn num(v: u64) -> String {
    if v == u64::MAX {
        return "more than anyone holds".to_owned();
    }
    let digits = v.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    #[allow(clippy::cast_precision_loss)]
    // LINT-OK: a short form for reading, not arithmetic.
    let f = v as f64;
    let words = [(1e15, "quadrillion"), (1e12, "trillion"), (1e9, "billion")]
        .into_iter()
        .find(|(d, _)| f >= *d);
    match words {
        Some((d, name)) => {
            let x = f / d;
            let short = if x >= 100.0 {
                format!("{x:.0}")
            } else {
                format!("{x:.2}")
                    .trim_end_matches('0')
                    .trim_end_matches('.')
                    .to_owned()
            };
            format!("{out} ({short} {name})")
        }
        None => out,
    }
}

/// 1st, 2nd, 3rd, 11th, 21st...
#[must_use]
pub fn ordinal(n: u32) -> String {
    let suffix = match (n % 100, n % 10) {
        (11..=13, _) => "th",
        (_, 1) => "st",
        (_, 2) => "nd",
        (_, 3) => "rd",
        _ => "th",
    };
    format!("{n}{suffix}")
}

/// One lane's reading.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Lane {
    /// Points bought in it.
    pub bought: Option<u32>,
    /// The server's price for the next point; `None` after a purchase made it stale.
    pub next: Option<u64>,
    pub curve: Curve,
    /// The curve gives the server's price.
    pub matches: bool,
}

impl Lane {
    const fn new(curve: Curve) -> Self {
        Self {
            bought: None,
            next: None,
            curve,
            matches: true,
        }
    }

    fn quote(&mut self, bought: u32, next: u64, base: Curve) {
        self.bought = Some(bought);
        self.next = Some(next);
        (self.curve, self.matches) = base.fit(bought, next);
    }

    /// The lane in a sentence, with what `budget` (named by `word`) buys: "Luminance: 5 bought.
    /// The 6th costs 3,051,758. Your 8,904,758 banked buys 2 more."
    #[must_use]
    pub fn sentence(&self, title: &str, budget: Option<(u64, &str)>) -> String {
        let Some(bought) = self.bought else {
            return format!("{title}: not read yet.");
        };
        let next = self.next.unwrap_or_else(|| self.curve.cost(bought + 1));
        let mut s = format!(
            "{title}: {bought} bought. The {} costs {}.",
            ordinal(bought + 1),
            num(next)
        );
        if let Some((have, word)) = budget {
            let (k, spent) = self.curve.affordable(bought, have);
            if k == 0 {
                s.push_str(&format!(
                    " Your {} {word} is {} short of it.",
                    num(have),
                    num(next.saturating_sub(have))
                ));
            } else {
                s.push_str(&format!(
                    " Your {} {word} buys {k} more for {}.",
                    num(have),
                    num(spent)
                ));
            }
        }
        s
    }
}

/// The class ability points as last read.
#[derive(Debug, Clone, PartialEq)]
pub struct Abilities {
    pub available: Option<u32>,
    pub earned: Option<u32>,
    pub luminance: Lane,
    pub experience: Lane,
    /// The experience lane opens at this level, while the server says it is shut.
    pub xp_unlock: Option<u32>,
    /// Unassigned experience, as the server last said it.
    pub unassigned: Option<u64>,
    /// Class abilities are off on this server.
    pub off: bool,
    pub read_at: Option<f64>,
}

impl Default for Abilities {
    fn default() -> Self {
        Self {
            available: None,
            earned: None,
            luminance: Lane::new(Curve::LUMINANCE),
            experience: Lane::new(Curve::EXPERIENCE),
            xp_unlock: None,
            unassigned: None,
            off: false,
            read_at: None,
        }
    }
}

/// Whether `line` says a rank was learned or unlearned, which changes the lists.
#[must_use]
pub fn rank_changed(line: &str) -> bool {
    let line = line.trim();
    line.starts_with("You have learned ")
        || line.starts_with("You have unlearned ")
        || RANK.is_match(line)
}

/// Whether `line` is part of the `/abilities points` reply, and whether it is its last line.
#[must_use]
pub fn reply_line(line: &str) -> Option<bool> {
    let line = line.trim();
    if POINTS.is_match(line) || LUM.is_match(line) {
        Some(false)
    } else if XP.is_match(line) || XP_LOCKED.is_match(line) || OFF.is_match(line) {
        Some(true)
    } else {
        None
    }
}

fn n32(t: &str) -> Option<u32> {
    number(t).and_then(|n| u32::try_from(n).ok())
}

fn n64(t: &str) -> Option<u64> {
    number(t).and_then(|n| u64::try_from(n).ok())
}

impl Abilities {
    /// One server line at `now`; whether it was about class ability points.
    pub fn hear(&mut self, line: &str, now: f64) -> bool {
        let line = line.trim();
        if let Some(c) = POINTS.captures(line).or_else(|| LEARN.captures(line)) {
            self.available = n32(&c[1]);
            self.earned = n32(&c[2]);
            self.read_at = Some(now);
            return true;
        }
        if let Some(c) = LUM.captures(line) {
            if let (Some(b), Some(next)) = (n32(&c[1]), n64(&c[2])) {
                self.luminance.quote(b, next, Curve::LUMINANCE);
                self.off = false;
                self.read_at = Some(now);
            }
            return true;
        }
        if let Some(c) = XP.captures(line) {
            if let (Some(b), Some(next)) = (n32(&c[1]), n64(&c[2])) {
                self.experience.quote(b, next, Curve::EXPERIENCE);
                self.xp_unlock = None;
                self.unassigned = n64(&c[3]);
                self.read_at = Some(now);
            }
            return true;
        }
        if let Some(c) = XP_LOCKED.captures(line) {
            self.xp_unlock = n32(&c[1]);
            // Shut, the lane can't have been used: its next price is its first.
            self.experience.bought = Some(0);
            self.experience.next = None;
            self.read_at = Some(now);
            return true;
        }
        if OFF.is_match(line) {
            self.off = true;
            self.read_at = Some(now);
            return true;
        }
        if let Some(c) = RANK.captures(line) {
            self.available = n32(&c[2]);
            self.read_at = Some(now);
            return true;
        }
        if let Some(c) = GAIN.captures(line) {
            let got = n32(&c[1]).unwrap_or(0);
            if let Some(a) = n32(&c[3]) {
                self.available = Some(a);
            }
            if let Some(e) = self.earned.as_mut() {
                *e += got;
            }
            let from = c[2].to_lowercase();
            let lane = if from.starts_with("spending") && from.ends_with("luminance") {
                Some(&mut self.luminance)
            } else if from.starts_with("spending") && from.ends_with("experience") {
                Some(&mut self.experience)
            } else {
                None
            };
            if let Some(lane) = lane {
                if let Some(b) = lane.bought.as_mut() {
                    *b += got;
                    lane.next = None;
                }
            }
            return true;
        }
        false
    }

    /// The points in a sentence.
    #[must_use]
    pub fn points(&self) -> String {
        if self.off {
            return "Class abilities are off on DreamWeave right now.".to_owned();
        }
        match (self.available, self.earned) {
            (Some(a), Some(e)) => format!("{a} available, {e} earned in all."),
            _ => "Not read yet.".to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{num, ordinal, reply_line, Abilities, Curve};

    const REPLY: [&str; 3] = [
        "Points: 12 available, 30 lifetime earned.",
        "Luminance purchases: 5 bought so far; the next point costs 3,051,758 Luminance. Exchange it at the Reckoning-Stone of Radiance.",
        "Experience purchases: 2 bought so far; the next point costs 392,000,000,000 experience and you have 1,234 unassigned. Prices rise with each point and there is no cap.",
    ];

    #[test]
    fn the_curves_give_the_server_s_prices() {
        let l = Curve::LUMINANCE;
        assert_eq!(l.cost(1), 1_000_000);
        assert_eq!(l.cost(6), 3_051_758);
        assert_eq!(l.cost(11), 11_175_871);
        assert_eq!(l.cost(21), 751_866_537, "1.25^9 * 1.5^10 * 1.75");
        assert_eq!(Curve::EXPERIENCE.cost(3), 392_000_000_000);
        assert_eq!(l.cost_of(5, 2), 3_051_758 + 3_814_697);
        assert_eq!(l.affordable(5, 8_904_758), (2, 6_866_455));
        let (scaled, same) = l.fit(5, 6_103_516);
        assert!(!same);
        assert_eq!(scaled.cost(6), 6_103_516);
        assert!(l.fit(5, 3_051_758).1);
    }

    #[test]
    fn the_reply_reads_both_lanes_and_ends_on_the_experience_line() {
        let mut a = Abilities::default();
        for (i, l) in REPLY.iter().enumerate() {
            assert!(a.hear(l, 1.0));
            assert_eq!(reply_line(l), Some(i == 2));
        }
        assert_eq!((a.available, a.earned), (Some(12), Some(30)));
        assert_eq!(
            (a.luminance.bought, a.luminance.next, a.luminance.matches),
            (Some(5), Some(3_051_758), true)
        );
        assert_eq!((a.experience.bought, a.unassigned), (Some(2), Some(1_234)));
        assert_eq!(a.points(), "12 available, 30 earned in all.");
        assert_eq!(
            a.luminance.sentence("Luminance", Some((8_904_758, "banked"))),
            "Luminance: 5 bought. The 6th costs 3,051,758. Your 8,904,758 banked buys 2 more for 6,866,455."
        );
        assert_eq!(
            a.experience.sentence("Experience", Some((1_234, "unassigned"))),
            "Experience: 2 bought. The 3rd costs 392,000,000,000 (392 billion). Your 1,234 unassigned is 391,999,998,766 (392 billion) short of it."
        );
    }

    #[test]
    fn a_grant_moves_its_lane_on_and_a_shut_lane_or_the_feature_off_reads() {
        let mut a = Abilities::default();
        for l in REPLY {
            a.hear(l, 0.0);
        }
        assert!(a.hear(
            "You gain 1 class ability point from spending 3,051,758 Luminance. Available: 13. Use /abilities to spend them.",
            2.0
        ));
        assert_eq!(
            (a.available, a.earned, a.luminance.bought, a.luminance.next),
            (Some(13), Some(31), Some(6), None)
        );
        assert_eq!(
            reply_line("Experience purchases: unlocked at level 275 (you are 200)."),
            Some(true)
        );
        a.hear(
            "Experience purchases: unlocked at level 275 (you are 200).",
            3.0,
        );
        assert_eq!((a.xp_unlock, a.experience.bought), (Some(275), Some(0)));
        a.hear(
            "Class abilities are not currently enabled on this server.",
            4.0,
        );
        assert_eq!(
            a.points(),
            "Class abilities are off on DreamWeave right now."
        );
        assert!(!a.hear(
            "Borin says, \"Points: 99 available, 99 lifetime earned.\"",
            5.0
        ));
    }

    #[test]
    fn numbers_and_ordinals_read_as_words() {
        assert_eq!(num(1_234), "1,234");
        assert_eq!(num(1_230_000_000_000), "1,230,000,000,000 (1.23 trillion)");
        assert_eq!(num(999), "999");
        assert_eq!(
            [1, 2, 3, 4, 11, 12, 13, 21, 22, 111].map(ordinal),
            ["1st", "2nd", "3rd", "4th", "11th", "12th", "13th", "21st", "22nd", "111th"]
        );
    }
    #[test]
    fn a_rank_bought_at_a_trainer_gives_the_points_left_and_changes_the_lists() {
        let mut a = Abilities::default();
        let line = "You learn Enhanced Focus rank 2. (5 class ability points left.)";
        assert!(a.hear(line, 3.0));
        assert_eq!((a.available, a.read_at), (Some(5), Some(3.0)));
        assert!(a.hear("You learn Parry rank 1. (1 class ability point left.)", 4.0));
        assert_eq!(a.available, Some(1));
        assert!(super::rank_changed(line));
        assert!(super::rank_changed(
            "You have unlearned Parry. Points: 2 available, 9 lifetime earned."
        ));
        // A spell learned from a scroll is not a rank.
        assert!(!super::rank_changed("You learn the Nether Bolt VII spell."));
        assert!(!a.hear("You learn the Nether Bolt VII spell.", 5.0));
    }
}
