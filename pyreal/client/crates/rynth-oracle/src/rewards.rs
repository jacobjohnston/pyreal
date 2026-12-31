//! What one quest pays a character, as the player recorded it.

/// The largest percentage kept.
pub const MAX_PERCENT: f64 = 1000.0;

/// The editor's fields, in [`Reward::fields`]' order: two percentages, then counts.
pub const LABELS: [&str; 9] = [
    "XP %",
    "Lum %",
    "Coins",
    "Trinkets",
    "Medallions",
    "Yellow powder",
    "Red powder",
    "Blue powder",
    "MMDs",
];
/// The counts' keys in the file.
pub(crate) const COUNT_KEYS: [&str; 7] = [
    "coins",
    "trinkets",
    "medallions",
    "yellowPowder",
    "redPowder",
    "bluePowder",
    "mmd",
];

/// One quest's rewards. XP and luminance are shares of a level's worth, so the level is kept.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Reward {
    pub xp_percent: f64,
    pub lum_percent: f64,
    /// The level the percentages were noted at; 0 is not recorded.
    pub level: i32,
    /// Coins, trinkets, medallions, yellow, red and blue powder, MMDs.
    pub counts: [i32; 7],
}

impl Reward {
    pub fn is_empty(&self) -> bool {
        self.xp_percent <= 0.0 && self.lum_percent <= 0.0 && self.counts.iter().all(|c| *c <= 0)
    }

    fn has_percent(&self) -> bool {
        self.xp_percent > 0.0 || self.lum_percent > 0.0
    }

    /// "1.5%XP 2%Lum 3C 1T 2M 1Y 1R 1B 2D" and the level, with the zeros left out.
    pub fn short_summary(&self) -> String {
        let mut parts = Vec::new();
        if self.xp_percent > 0.0 {
            parts.push(format!("{}%XP", percent(self.xp_percent)));
        }
        if self.lum_percent > 0.0 {
            parts.push(format!("{}%Lum", percent(self.lum_percent)));
        }
        for (n, letter) in self.counts.iter().zip("CTMYRBD".chars()) {
            if *n > 0 {
                parts.push(format!("{n}{letter}"));
            }
        }
        if self.has_percent() && self.level > 0 {
            parts.push(format!("L{}", self.level));
        }
        parts.join(" ")
    }

    /// "1.5% XP, 2% luminance (at level 275), 3 coins".
    pub fn long_summary(&self) -> String {
        let mut parts = Vec::new();
        if self.xp_percent > 0.0 {
            parts.push(format!("{}% XP", percent(self.xp_percent)));
        }
        if self.lum_percent > 0.0 {
            parts.push(format!("{}% luminance", percent(self.lum_percent)));
        }
        if let Some(last) = parts.last_mut().filter(|_| self.level > 0) {
            *last += &format!(" (at level {})", self.level);
        }
        let words = [
            ("coin", "s"),
            ("trinket", "s"),
            ("medallion", "s"),
            ("yellow powder", ""),
            ("red powder", ""),
            ("blue powder", ""),
            ("MMD", ""),
        ];
        for (n, (word, plural)) in self.counts.iter().zip(words) {
            if *n > 0 {
                parts.push(format!("{n} {word}{}", if *n == 1 { "" } else { plural }));
            }
        }
        if parts.is_empty() {
            "no rewards recorded".into()
        } else {
            parts.join(", ")
        }
    }

    /// The editor's fields: blank for zero.
    pub fn fields(&self) -> [String; 9] {
        let mut out: [String; 9] = Default::default();
        for (at, v) in [self.xp_percent, self.lum_percent].into_iter().enumerate() {
            if v > 0.0 {
                out[at] = percent(v);
            }
        }
        for (at, n) in self.counts.iter().enumerate() {
            if *n > 0 {
                out[at + 2] = n.to_string();
            }
        }
        out
    }

    /// The editor's fields read back. The percentages belong to the level they were noted at, so
    /// `before`'s level stays unless they changed.
    ///
    /// # Errors
    /// A field isn't a number.
    pub fn from_fields(
        fields: &[String; 9],
        before: Option<&Self>,
        level: i32,
    ) -> Result<Self, String> {
        let mut out = Self::default();
        for (at, slot) in [&mut out.xp_percent, &mut out.lum_percent]
            .into_iter()
            .enumerate()
        {
            *slot = parse_percent(&fields[at])
                .ok_or_else(|| format!("{} isn't a number.", LABELS[at]))?;
        }
        for (at, slot) in out.counts.iter_mut().enumerate() {
            *slot = parse_count(&fields[at + 2])
                .ok_or_else(|| format!("{} isn't a whole number.", LABELS[at + 2]))?;
        }
        if out.has_percent() {
            let kept = before.filter(|b| {
                b.level > 0
                    && b.xp_percent.to_bits() == out.xp_percent.to_bits()
                    && b.lum_percent.to_bits() == out.lum_percent.to_bits()
            });
            out.level = kept.map_or(level, |b| b.level);
        }
        Ok(out)
    }
}

/// One decimal from 10 up, two from 1 up and three below, with no zeros at the end.
pub fn percent(v: f64) -> String {
    let places = if v >= 10.0 {
        1
    } else if v >= 1.0 {
        2
    } else {
        3
    };
    let text = format!("{v:.places$}");
    text.trim_end_matches('0').trim_end_matches('.').into()
}

/// A typed percentage ("1.5", "1,5", "2%"): blank is 0.
pub(crate) fn parse_percent(text: &str) -> Option<f64> {
    let t = text.trim().trim_end_matches('%').trim().replace(',', ".");
    if t.is_empty() {
        return Some(0.0);
    }
    let v: f64 = t.parse().ok()?;
    v.is_finite().then(|| v.clamp(0.0, MAX_PERCENT))
}

/// A typed count: blank is 0, and a negative one reads as 0.
pub(crate) fn parse_count(text: &str) -> Option<i32> {
    let t = text.trim().replace(',', "");
    if t.is_empty() {
        return Some(0);
    }
    let v: i64 = t.parse().ok()?;
    Some(i32::try_from(v.max(0)).unwrap_or(i32::MAX))
}
