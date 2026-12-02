//! The Shop's ledger: every sale with its buyer, goods, price and time, today's takings by the
//! player's own day, and what the While You Were Away report says of a run.

use crate::clock::WallTime;

use super::stock::{grouped, money, units, Coin};

/// One sale.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sale {
    /// When, in milliseconds since 1970.
    pub at_ms: u64,
    pub buyer: String,
    /// The goods' name, for one.
    pub goods: String,
    pub count: u32,
    /// The whole price, in pyreals.
    pub price: u64,
    pub coin: Coin,
}

impl Sale {
    /// One line of the ledger file: tab-separated, the name last.
    #[must_use]
    pub fn write(&self) -> String {
        format!(
            "{}\t{}\t{}\t{}\t{}\t{}\n",
            self.at_ms,
            self.buyer,
            self.count,
            self.price,
            self.coin.key(),
            self.goods
        )
    }

    /// A line [`Sale::write`] wrote.
    #[must_use]
    pub fn read(line: &str) -> Option<Self> {
        let mut f = line.trim_end_matches(['\n', '\r']).splitn(6, '\t');
        let at_ms = f.next()?.parse().ok()?;
        let buyer = f.next()?.to_owned();
        let count = f.next()?.parse().ok()?;
        let price = f.next()?.parse().ok()?;
        let coin = Coin::parse(f.next()?)?;
        let goods = f.next()?.to_owned();
        (!buyer.is_empty() && !goods.is_empty()).then_some(Self {
            at_ms,
            buyer,
            goods,
            count,
            price,
            coin,
        })
    }

    /// The log's line for it, which the While You Were Away report reads: the units first, the
    /// buyer, the price, then the goods. "Sold 2 items to Kaelis for 240 pyreals: 2 Sturdy Iron
    /// Keys."
    #[must_use]
    pub fn log_line(&self) -> String {
        format!(
            "Sold {} to {} for {}: {}.",
            match self.count {
                1 => "1 item".to_owned(),
                n => format!("{n} items"),
            },
            self.buyer,
            money(self.price),
            units(&self.goods, self.count)
        )
    }

    /// "Sold 2 Sturdy Iron Keys to Kaelis for 240 pyreals."
    #[must_use]
    pub fn sentence(&self) -> String {
        format!(
            "Sold {} to {} for {}.",
            units(&self.goods, self.count),
            self.buyer,
            money(self.price)
        )
    }
}

/// The player's day of `ms` since 1970, in their own time zone.
#[must_use]
pub fn day_of(ms: u64, utc_offset_secs: i32) -> i64 {
    let secs = i64::try_from(ms / 1000).unwrap_or(i64::MAX) + i64::from(utc_offset_secs);
    secs.div_euclid(86_400)
}

/// "4:05 PM" in the player's own time.
#[must_use]
pub fn clock_words(ms: u64, utc_offset_secs: i32) -> String {
    let secs = i64::try_from(ms / 1000).unwrap_or(0) + i64::from(utc_offset_secs);
    let of_day = secs.rem_euclid(86_400);
    let (h, m) = (of_day / 3600, (of_day % 3600) / 60);
    let (h12, half) = match h {
        0 => (12, "AM"),
        1..=11 => (h, "AM"),
        12 => (12, "PM"),
        _ => (h - 12, "PM"),
    };
    format!("{h12}:{m:02} {half}")
}

/// The ledger.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Ledger {
    /// Every sale, oldest first.
    pub sales: Vec<Sale>,
    /// Trades started over after an offer changed or was wrong, with when.
    pub restarts: Vec<u64>,
    /// Buyers turned away, with when and why ("the wrong coin").
    pub turned_away: Vec<(u64, String)>,
}

/// What a stretch of the ledger adds up to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Takings {
    pub sales: u32,
    /// Units sold.
    pub items: u32,
    /// In pyreals, trade notes at their face value.
    pub pyreals: u64,
    pub restarts: u32,
    pub turned_away: Vec<String>,
}

impl Takings {
    /// "11 sales, 6,420 pyreals".
    #[must_use]
    pub fn words(&self) -> String {
        let sales = match self.sales {
            1 => "1 sale".to_owned(),
            n => format!("{n} sales"),
        };
        format!("{sales}, {}", money(self.pyreals))
    }

    /// "2, both for the wrong coin", "3: 2 for the wrong coin, 1 for short payment".
    #[must_use]
    pub fn turned_away_words(&self) -> String {
        let n = self.turned_away.len();
        if n == 0 {
            return "none".to_owned();
        }
        let mut by: Vec<(String, usize)> = Vec::new();
        for w in &self.turned_away {
            match by.iter_mut().find(|(r, _)| r == w) {
                Some((_, c)) => *c += 1,
                None => by.push((w.clone(), 1)),
            }
        }
        match by.as_slice() {
            [(why, _)] if n == 1 => format!("1, for {why}"),
            [(why, _)] if n == 2 => format!("2, both for {why}"),
            [(why, _)] => format!("{n}, all for {why}"),
            many => {
                let parts: Vec<String> = many.iter().map(|(w, c)| format!("{c} for {w}")).collect();
                format!("{n}: {}", parts.join(", "))
            }
        }
    }
}

impl Ledger {
    /// A sale made.
    pub fn record(&mut self, sale: Sale) {
        self.sales.push(sale);
    }

    /// What the sales and turns between `from_ms` and `to_ms` add up to.
    #[must_use]
    pub fn between(&self, from_ms: u64, to_ms: u64) -> Takings {
        let within = |t: u64| t >= from_ms && t < to_ms;
        let mut t = Takings::default();
        for s in self.sales.iter().filter(|s| within(s.at_ms)) {
            t.sales += 1;
            t.items = t.items.saturating_add(s.count);
            t.pyreals = t.pyreals.saturating_add(s.price);
        }
        t.restarts =
            u32::try_from(self.restarts.iter().filter(|r| within(**r)).count()).unwrap_or(u32::MAX);
        t.turned_away = self
            .turned_away
            .iter()
            .filter(|(at, _)| within(*at))
            .map(|(_, w)| w.clone())
            .collect();
        t
    }

    /// Today's takings, by the player's own day as of `wall`.
    #[must_use]
    pub fn today(&self, wall: WallTime) -> Takings {
        let day = day_of(wall.unix_ms, wall.utc_offset_secs);
        let start = u64::try_from(day.saturating_mul(86_400) - i64::from(wall.utc_offset_secs))
            .unwrap_or(0)
            .saturating_mul(1000);
        self.between(start, start + 86_400_000)
    }

    /// Today's sales, newest first, at most `n`.
    #[must_use]
    pub fn recent(&self, wall: WallTime, n: usize) -> Vec<&Sale> {
        let day = day_of(wall.unix_ms, wall.utc_offset_secs);
        self.sales
            .iter()
            .rev()
            .filter(|s| day_of(s.at_ms, wall.utc_offset_secs) == day)
            .take(n)
            .collect()
    }

    /// The While You Were Away report's line for a shop that ran from `from_ms` to `to_ms`:
    /// "Mira sold 23 items at the Holtburg Lifestone for 31,600 pyreals. 3 trades started over
    /// after an offer changed." None when nothing was sold and nothing started over.
    #[must_use]
    pub fn away_line(
        &self,
        character: &str,
        post: Option<&str>,
        from_ms: u64,
        to_ms: u64,
    ) -> Option<String> {
        let t = self.between(from_ms, to_ms);
        if t.sales == 0 && t.restarts == 0 {
            return None;
        }
        let at = post.map(|p| format!(" at {p}")).unwrap_or_default();
        let items = match t.items {
            1 => "1 item".to_owned(),
            n => format!("{} items", grouped(u64::from(n))),
        };
        let mut s = if t.sales == 0 {
            format!("{character} sold nothing{at}.")
        } else {
            format!("{character} sold {items}{at} for {}.", money(t.pyreals))
        };
        match t.restarts {
            0 => {}
            1 => s.push_str(" 1 trade started over after an offer changed."),
            n => s.push_str(&format!(" {n} trades started over after an offer changed.")),
        }
        Some(s)
    }

    /// The ledger's sales as a file's text.
    #[must_use]
    pub fn write(&self) -> String {
        self.sales.iter().map(Sale::write).collect()
    }

    /// A ledger file's sales; lines it can't read are passed over.
    #[must_use]
    pub fn read(text: &str) -> Self {
        Self {
            sales: text.lines().filter_map(Sale::read).collect(),
            ..Self::default()
        }
    }
}
