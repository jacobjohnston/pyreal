//! How many tells the Trade Shop reads and sends (RynthAi's `TradeShopTellLimiter`), so a buyer
//! can't make it flood chat. Each buyer may send one command every 2 seconds and 20 lines a
//! minute; past that, or after 5 too-fast commands in a minute, they are ignored for 2 minutes and
//! told once. At most 12 lines a minute go to one buyer and 30 a minute in all. Times are
//! milliseconds.

use std::collections::{BTreeMap, VecDeque};

pub const MIN_COMMAND_GAP_MS: u64 = 2_000;
pub const MAX_IN_LINES_PER_MINUTE: usize = 20;
pub const SPAM_STRIKES: usize = 5;
pub const SPAM_IGNORE_MS: u64 = 120_000;
pub const MAX_OUT_PER_BUYER_PER_MINUTE: usize = 12;
pub const MAX_OUT_PER_MINUTE: usize = 30;
pub const MAX_IN_QUEUE: usize = 20;
pub const MAX_OUT_QUEUE: usize = 40;
const MINUTE_MS: u64 = 60_000;
const MAX_BUYERS: usize = 200;

/// What became of a tell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Answer it.
    Accept,
    /// Within 2 seconds of the buyer's last command: dropped.
    TooFast,
    /// The buyer is ignored: dropped.
    Ignored,
    /// This line started the ignore: dropped, and the buyer is told once.
    NowIgnored,
}

#[derive(Debug, Default)]
struct Buyer {
    last_command: Option<u64>,
    ignored_until: u64,
    last_seen: u64,
    lines_in: VecDeque<u64>,
    strikes: VecDeque<u64>,
    lines_out: VecDeque<u64>,
}

/// The limits, by buyer.
#[derive(Debug, Default)]
pub struct Limiter {
    buyers: BTreeMap<String, Buyer>,
    out: VecDeque<u64>,
}

fn trim(q: &mut VecDeque<u64>, now: u64) {
    while q
        .front()
        .is_some_and(|t| now.saturating_sub(*t) >= MINUTE_MS)
    {
        q.pop_front();
    }
}

impl Limiter {
    fn buyer(&mut self, name: &str, now: u64) -> &mut Buyer {
        let key = name.trim().to_ascii_lowercase();
        if !self.buyers.contains_key(&key) && self.buyers.len() >= MAX_BUYERS {
            self.forget(now);
        }
        let b = self.buyers.entry(key).or_default();
        b.last_seen = now;
        b
    }

    /// Too many buyers remembered: those not ignored and not seen for a minute go, else the
    /// oldest.
    fn forget(&mut self, now: u64) {
        let stale: Vec<String> = self
            .buyers
            .iter()
            .filter(|(_, b)| now >= b.ignored_until && now.saturating_sub(b.last_seen) > MINUTE_MS)
            .map(|(k, _)| k.clone())
            .collect();
        if stale.is_empty() {
            if let Some(k) = self
                .buyers
                .iter()
                .min_by_key(|(_, b)| b.last_seen)
                .map(|(k, _)| k.clone())
            {
                self.buyers.remove(&k);
            }
        }
        for k in stale {
            self.buyers.remove(&k);
        }
    }

    /// A tell from `buyer` that arrived at `now`.
    pub fn incoming(&mut self, buyer: &str, now: u64) -> Verdict {
        let b = self.buyer(buyer, now);
        if now < b.ignored_until {
            return Verdict::Ignored;
        }
        trim(&mut b.lines_in, now);
        trim(&mut b.strikes, now);
        b.lines_in.push_back(now);
        let too_fast = b
            .last_command
            .is_some_and(|t| now.saturating_sub(t) < MIN_COMMAND_GAP_MS);
        if too_fast {
            b.strikes.push_back(now);
        }
        if b.lines_in.len() > MAX_IN_LINES_PER_MINUTE || b.strikes.len() >= SPAM_STRIKES {
            b.ignored_until = now + SPAM_IGNORE_MS;
            b.lines_in.clear();
            b.strikes.clear();
            return Verdict::NowIgnored;
        }
        if too_fast {
            return Verdict::TooFast;
        }
        b.last_command = Some(now);
        Verdict::Accept
    }

    /// Whether `buyer` is ignored now.
    #[must_use]
    #[cfg(test)]
    pub fn ignored(&self, buyer: &str, now: u64) -> bool {
        self.buyers
            .get(&buyer.trim().to_ascii_lowercase())
            .is_some_and(|b| now < b.ignored_until)
    }

    /// Whether one line may go to `to` now; yes takes its place. A sale's line goes past the
    /// buyer's own share, never past the shop's.
    pub fn take_out(&mut self, to: &str, now: u64, over_buyer_cap: bool) -> bool {
        trim(&mut self.out, now);
        if self.out.len() >= MAX_OUT_PER_MINUTE {
            return false;
        }
        let b = self.buyer(to, now);
        trim(&mut b.lines_out, now);
        if !over_buyer_cap && b.lines_out.len() >= MAX_OUT_PER_BUYER_PER_MINUTE {
            return false;
        }
        b.lines_out.push_back(now);
        self.out.push_back(now);
        true
    }

    /// Lines sent in the last minute, to anyone.
    pub fn sent_last_minute(&mut self, now: u64) -> usize {
        trim(&mut self.out, now);
        self.out.len()
    }
}
