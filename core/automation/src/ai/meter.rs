//! What each answer cost, from the tokens its response counts, and the owner's spend today and
//! this month by the player's own calendar. Money is counted in billionths of a dollar so every
//! sum is exact.

use crate::clock::WallTime;

/// The models the owner can choose.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Hash)]
pub enum Model {
    #[default]
    Haiku,
    Sonnet,
}

impl Model {
    pub const ALL: [Self; 2] = [Self::Haiku, Self::Sonnet];

    /// The id the Messages API takes.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Haiku => "claude-haiku-5-5",
            Self::Sonnet => "claude-sonnet-5-5",
        }
    }

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Haiku => "Claude Haiku 5.5",
            Self::Sonnet => "Claude Sonnet 5.5",
        }
    }

    /// The model `id` names, by its API id or its name.
    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        let id = id.trim();
        Self::ALL
            .into_iter()
            .find(|m| m.id() == id || m.name().eq_ignore_ascii_case(id))
    }

    /// Its prices for a prompt of `prompt_tokens` in all.
    #[must_use]
    pub const fn prices(self, prompt_tokens: u64) -> Prices {
        match self {
            // Up to 100,000 tokens in a prompt; past that the long card.
            Self::Haiku if prompt_tokens <= 100_000 => Prices::per_million(100, 500),
            Self::Haiku => Prices::per_million(500, 2_500),
            Self::Sonnet => Prices {
                cache_read: 100,
                ..Prices::per_million(2_000, 10_000)
            },
        }
    }
}

/// A model's prices, in billionths of a dollar per token (a dollar a million tokens is 1,000).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Prices {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    /// A cache write kept five minutes.
    pub write_5m: u64,
    /// A cache write kept an hour.
    pub write_1h: u64,
}

impl Prices {
    /// From the input and output prices in thousandths of a dollar per million tokens: a cache read
    /// a tenth of input, a five-minute write a quarter more, an hour's write twice input.
    #[must_use]
    pub const fn per_million(input_milli: u64, output_milli: u64) -> Self {
        Self {
            input: input_milli,
            output: output_milli,
            cache_read: input_milli / 10,
            write_5m: input_milli * 5 / 4,
            write_1h: input_milli * 2,
        }
    }
}

/// Tokens one response counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Usage {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    /// All tokens written to the cache, and of those the ones kept five minutes and an hour.
    pub cache_write: u64,
    pub write_5m: u64,
    pub write_1h: u64,
}

impl Usage {
    /// Every token of the prompt, cached or not.
    #[must_use]
    pub const fn prompt(&self) -> u64 {
        self.input + self.cache_read + self.cache_write
    }

    /// Its cost on `model`. A write the response doesn't place in either time is counted as an
    /// hour's, the dearer.
    #[must_use]
    pub fn cost(&self, model: Model) -> u64 {
        let p = model.prices(self.prompt());
        let placed = self.write_5m + self.write_1h;
        let unplaced = self.cache_write.saturating_sub(placed);
        self.input * p.input
            + self.output * p.output
            + self.cache_read * p.cache_read
            + self.write_5m * p.write_5m
            + (self.write_1h + unplaced) * p.write_1h
    }

    pub fn add(&mut self, other: &Self) {
        self.input += other.input;
        self.output += other.output;
        self.cache_read += other.cache_read;
        self.cache_write += other.cache_write;
        self.write_5m += other.write_5m;
        self.write_1h += other.write_1h;
    }
}

/// A day of the player's calendar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Day {
    pub year: i64,
    pub month: u32,
    pub day: u32,
}

impl Day {
    /// The player's own day at `wall`: the local time's offset applied.
    #[must_use]
    pub fn of(wall: WallTime) -> Self {
        let ms = i64::try_from(wall.unix_ms).unwrap_or(i64::MAX);
        let local = ms / 1000 + i64::from(wall.utc_offset_secs);
        civil(local.div_euclid(86_400))
    }

    /// `2026-12-01`.
    #[must_use]
    pub fn text(&self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }

    /// From `2026-12-01`.
    #[must_use]
    pub fn read(text: &str) -> Option<Self> {
        let mut f = text.trim().split('-');
        let year = f.next()?.parse().ok()?;
        let month = f.next()?.parse().ok()?;
        let day = f.next()?.parse().ok()?;
        f.next().is_none().then_some(Self { year, month, day })
    }

    #[must_use]
    pub const fn same_month(&self, other: &Self) -> bool {
        self.year == other.year && self.month == other.month
    }
}

/// The date of `days` since 1970-01-01.
fn civil(days: i64) -> Day {
    // Howard Hinnant's days-to-civil.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    Day {
        year: y,
        month: u32::try_from(m).unwrap_or(1),
        day: u32::try_from(d).unwrap_or(1),
    }
}

/// The owner's spend: today's and this month's, and today's answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Spend {
    /// The day `today` counts.
    pub day: Day,
    /// Billionths of a dollar.
    pub today: u64,
    pub month: u64,
    /// Answers today.
    pub replies: u32,
    /// Tokens today, for the cache's share.
    pub usage: Usage,
}

impl Spend {
    /// Turned to `day`: a new day starts today's count again, a new month the month's.
    pub fn roll(&mut self, day: Day) {
        if day == self.day {
            return;
        }
        if !day.same_month(&self.day) {
            self.month = 0;
        }
        self.today = 0;
        self.replies = 0;
        self.usage = Usage::default();
        self.day = day;
    }

    /// `cost` spent on `day`.
    pub fn add(&mut self, day: Day, cost: u64, usage: &Usage) {
        self.roll(day);
        self.today += cost;
        self.month += cost;
        self.usage.add(usage);
    }

    /// The file's text: `day`, `today`, `month` and `replies` lines.
    #[must_use]
    pub fn write(&self) -> String {
        format!(
            "day\t{}\ntoday\t{}\nmonth\t{}\nreplies\t{}\n",
            self.day.text(),
            self.today,
            self.month,
            self.replies
        )
    }

    /// From the file's text; what it can't read is zero.
    #[must_use]
    pub fn read(text: &str) -> Self {
        let mut s = Self::default();
        for line in text.lines() {
            let mut f = line.split('\t');
            let (Some(k), Some(v)) = (f.next(), f.next()) else {
                continue;
            };
            match k.trim() {
                "day" => s.day = Day::read(v).unwrap_or_default(),
                "today" => s.today = v.trim().parse().unwrap_or(0),
                "month" => s.month = v.trim().parse().unwrap_or(0),
                "replies" => s.replies = v.trim().parse().unwrap_or(0),
                _ => {}
            }
        }
        s
    }
}

/// Billionths of a dollar in a cent.
pub const CENT: u64 = 10_000_000;
/// Billionths of a dollar in a dollar.
pub const DOLLAR: u64 = 100 * CENT;

/// Money in words: "less than a cent", "4 cents", "1 dollar", "1 dollar 20 cents".
#[must_use]
pub fn money(n: u64) -> String {
    let cents = (n + CENT / 2) / CENT;
    if cents == 0 {
        return if n == 0 {
            "nothing".to_owned()
        } else {
            "less than a cent".to_owned()
        };
    }
    let (d, c) = (cents / 100, cents % 100);
    let dollars = match d {
        0 => String::new(),
        1 => "1 dollar".to_owned(),
        _ => format!("{d} dollars"),
    };
    let cents = match c {
        0 => String::new(),
        1 => "1 cent".to_owned(),
        _ => format!("{c} cents"),
    };
    match (dollars.is_empty(), cents.is_empty()) {
        (false, false) => format!("{dollars} {cents}"),
        (false, true) => dollars,
        _ => cents,
    }
}

/// The share of prompt tokens read from the cache, in whole percent.
#[must_use]
pub fn cached_percent(u: &Usage) -> u64 {
    let all = u.prompt();
    if all == 0 {
        return 0;
    }
    u.cache_read * 100 / all
}
