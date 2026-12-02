//! The Shop's tell limiter, so it can't be used to flood chat: one command per buyer every two
//! seconds (a faster one is not answered), and at most 30 lines a minute out in all (the rest wait
//! their turn).

use std::collections::{BTreeMap, VecDeque};
use std::time::Duration;

use crate::buff_others::line::key;

/// One command per buyer in this long.
pub const GAP: Duration = Duration::from_secs(2);
/// Lines out in any minute, to every buyer together.
pub const PER_MINUTE: usize = 30;
/// Buyers remembered at most; the longest unheard go first.
const BUYERS: usize = 200;
const MINUTE: Duration = Duration::from_secs(60);

/// The limiter.
#[derive(Debug, Clone)]
pub struct Limiter {
    pub gap: Duration,
    pub per_minute: usize,
    /// When each buyer's last command was taken.
    heard: BTreeMap<String, Duration>,
    /// When each line went out in the last minute.
    out: VecDeque<Duration>,
}

impl Default for Limiter {
    fn default() -> Self {
        Self {
            gap: GAP,
            per_minute: PER_MINUTE,
            heard: BTreeMap::new(),
            out: VecDeque::new(),
        }
    }
}

impl Limiter {
    /// A command from `buyer` at `now`: whether it is taken. One within the gap of their last
    /// taken command is not.
    pub fn hear(&mut self, buyer: &str, now: Duration) -> bool {
        let k = key(buyer);
        if let Some(at) = self.heard.get(&k) {
            if now.saturating_sub(*at) < self.gap && now >= *at {
                return false;
            }
        }
        if !self.heard.contains_key(&k) && self.heard.len() >= BUYERS {
            if let Some(oldest) = self
                .heard
                .iter()
                .min_by_key(|(_, t)| **t)
                .map(|(n, _)| n.clone())
            {
                self.heard.remove(&oldest);
            }
        }
        self.heard.insert(k, now);
        true
    }

    fn trim(&mut self, now: Duration) {
        while self
            .out
            .front()
            .is_some_and(|t| now.saturating_sub(*t) >= MINUTE)
        {
            self.out.pop_front();
        }
    }

    /// Whether a line may go out at `now`.
    pub fn room(&mut self, now: Duration) -> bool {
        self.trim(now);
        self.out.len() < self.per_minute
    }

    /// A line went out at `now`.
    pub fn sent(&mut self, now: Duration) {
        self.trim(now);
        self.out.push_back(now);
    }

    /// Lines out in the minute before `now`.
    pub fn sent_last_minute(&mut self, now: Duration) -> usize {
        self.trim(now);
        self.out.len()
    }

    /// When the next line may go, if not now.
    pub fn next_room(&mut self, now: Duration) -> Option<Duration> {
        self.trim(now);
        if self.out.len() < self.per_minute {
            None
        } else {
            self.out.front().map(|t| *t + MINUTE)
        }
    }
}
