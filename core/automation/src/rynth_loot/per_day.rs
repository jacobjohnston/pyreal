//! RynthAi's Keep # per day, ported from `LootPerDay.cs` and `LootPerDayStore.cs`: a Keep # rule
//! with a window, 24 hours by default, takes at most its count of matching items picked up in
//! any such window. It counts what this character picked up, not what the pack holds, since
//! treasure maps and the like get used or sold. Each pickup frees its place the window's hours
//! after it was made. The host keeps the pickups in the character's `loot_per_day.json` and
//! shares them with the looter.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

pub const DEFAULT_HOURS: u32 = 24;
pub const MIN_HOURS: u32 = 1;
pub const MAX_HOURS: u32 = 168;

const HOUR_MS: u64 = 3_600_000;

/// A window in hours: 0 or less is off, else 1 to 168.
#[must_use]
pub fn clamp(hours: i64) -> u32 {
    if hours <= 0 {
        0
    } else {
        u32::try_from(hours.clamp(i64::from(MIN_HOURS), i64::from(MAX_HOURS))).unwrap_or(MAX_HOURS)
    }
}

/// What a rule's pickups are counted under: its name, trimmed, or `#N` for an unnamed rule, N
/// counted from 1. Renaming a rule starts its count again.
#[must_use]
pub fn key(name: &str, index: usize) -> String {
    let n = name.trim();
    if n.is_empty() {
        format!("#{}", index + 1)
    } else {
        n.to_owned()
    }
}

/// The window in words: "24 h", "2 days", "1 week".
#[must_use]
pub fn window_text(hours: u32) -> String {
    match hours {
        24 => "24 h".into(),
        168 => "1 week".into(),
        h if h % 24 == 0 => format!("{} days", h / 24),
        h => format!("{h} h"),
    }
}

/// A wait in words: "5 h 10 min", "45 min", "under a minute".
#[must_use]
pub fn duration(ms: u64) -> String {
    let minutes = ms.div_ceil(60_000);
    if minutes == 0 {
        return "under a minute".into();
    }
    let (h, m) = (minutes / 60, minutes % 60);
    match (h, m) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

/// One pickup: when, in milliseconds since 1970 UTC, and how many units.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pick {
    pub at_ms: u64,
    pub units: u32,
}

/// Each rule's pickups, by its key, any case.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PerDay {
    rules: BTreeMap<String, (String, Vec<Pick>)>,
    /// Grows on every change, so the host knows to save.
    pub revision: u64,
}

/// The store the looter and the host share.
pub type PerDayShared = Arc<Mutex<PerDay>>;

impl PerDay {
    /// The pickups read from a file, those older than a week dropped.
    #[must_use]
    pub fn of(rules: Vec<(String, Vec<Pick>)>, now_ms: u64) -> Self {
        let mut s = Self::default();
        for (k, picks) in rules {
            let e = s
                .rules
                .entry(k.to_lowercase())
                .or_insert_with(|| (k.clone(), Vec::new()));
            e.1.extend(picks);
        }
        s.prune(now_ms);
        s
    }

    /// A pickup of `units`, at least 1, for the rule `key`.
    pub fn record(&mut self, key: &str, units: u32, now_ms: u64) {
        if key.trim().is_empty() {
            return;
        }
        self.rules
            .entry(key.to_lowercase())
            .or_insert_with(|| (key.to_owned(), Vec::new()))
            .1
            .push(Pick {
                at_ms: now_ms,
                units: units.max(1),
            });
        self.prune(now_ms);
        self.revision += 1;
    }

    fn in_window(&self, key: &str, hours: u32, now_ms: u64) -> Vec<Pick> {
        let from = now_ms.saturating_sub(u64::from(hours) * HOUR_MS);
        let mut v: Vec<Pick> = self
            .rules
            .get(&key.to_lowercase())
            .map(|(_, p)| p.iter().copied().filter(|p| p.at_ms > from).collect())
            .unwrap_or_default();
        v.sort_by_key(|p| p.at_ms);
        v
    }

    /// Units picked up for `key` in the last `hours`.
    #[must_use]
    pub fn count(&self, key: &str, hours: u32, now_ms: u64) -> u32 {
        self.in_window(key, hours, now_ms)
            .iter()
            .map(|p| p.units)
            .sum()
    }

    /// How long until the count is under `cap` again, zero when it is now. Under the cap, how
    /// long until the oldest pickup in the window frees its place; none with no pickup in it.
    #[must_use]
    pub fn next_free(&self, key: &str, hours: u32, cap: u32, now_ms: u64) -> Option<u64> {
        let picks = self.in_window(key, hours, now_ms);
        let first = picks.first()?;
        let window = u64::from(hours) * HOUR_MS;
        let total: u32 = picks.iter().map(|p| p.units).sum();
        if total < cap {
            return Some((first.at_ms + window).saturating_sub(now_ms));
        }
        // The oldest go until the rest is under the cap: that pickup's end is when.
        let mut left = total;
        for p in &picks {
            left -= p.units;
            if left < cap {
                return Some((p.at_ms + window).saturating_sub(now_ms));
            }
        }
        Some(0)
    }

    /// Forget the pickups of `key`, or of every rule. Whether there were any.
    pub fn clear(&mut self, key: Option<&str>) -> bool {
        let had = match key {
            None => {
                let had = !self.rules.is_empty();
                self.rules.clear();
                had
            }
            Some(k) => self.rules.remove(&k.to_lowercase()).is_some(),
        };
        if had {
            self.revision += 1;
        }
        had
    }

    /// Every rule with pickups on record, by name, with its pickups oldest first.
    #[must_use]
    pub fn rules(&self) -> Vec<(String, Vec<Pick>)> {
        self.rules
            .values()
            .map(|(k, p)| {
                let mut p = p.clone();
                p.sort_by_key(|p| p.at_ms);
                (k.clone(), p)
            })
            .collect()
    }

    /// "1 of 2 picked up in the last 24 h, and the next frees in 5 h 10 min".
    #[must_use]
    pub fn status(&self, key: &str, hours: u32, cap: u32, now_ms: u64) -> String {
        let have = self.count(key, hours, now_ms);
        let mut s = format!(
            "{have} of {cap} picked up in the last {}",
            window_text(hours)
        );
        if let Some(t) = self.next_free(key, hours, cap, now_ms).filter(|_| have > 0) {
            if have >= cap {
                s.push_str(&format!(", and none until {}", duration(t)));
            } else {
                s.push_str(&format!(", and the next frees in {}", duration(t)));
            }
        }
        s
    }

    fn prune(&mut self, now_ms: u64) {
        let from = now_ms.saturating_sub(u64::from(MAX_HOURS) * HOUR_MS);
        for (_, picks) in self.rules.values_mut() {
            picks.retain(|p| p.at_ms > from);
        }
        self.rules.retain(|_, (_, p)| !p.is_empty());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000_000;

    #[test]
    fn a_rules_window_counts_its_pickups_and_says_when_one_frees() {
        let mut s = PerDay::default();
        s.record("Treasure Maps", 1, NOW - 20 * HOUR_MS);
        s.record("treasure maps", 1, NOW - 2 * HOUR_MS);
        assert_eq!(s.count("Treasure Maps", 24, NOW), 2);
        assert_eq!(s.count("Treasure Maps", 10, NOW), 1);
        // At the cap the oldest frees its place in 4 hours.
        assert_eq!(s.next_free("Treasure Maps", 24, 2, NOW), Some(4 * HOUR_MS));
        assert_eq!(
            s.status("Treasure Maps", 24, 2, NOW),
            "2 of 2 picked up in the last 24 h, and none until 4 h"
        );
        assert_eq!(
            s.status("Treasure Maps", 24, 3, NOW),
            "2 of 3 picked up in the last 24 h, and the next frees in 4 h"
        );
        assert_eq!(
            s.status("Other", 24, 3, NOW),
            "0 of 3 picked up in the last 24 h"
        );
        assert!(s.clear(Some("TREASURE MAPS")));
        assert!(!s.clear(None));
    }

    #[test]
    fn pickups_older_than_a_week_are_dropped() {
        let s = PerDay::of(
            vec![(
                "Maps".into(),
                vec![
                    Pick {
                        at_ms: NOW - 200 * HOUR_MS,
                        units: 1,
                    },
                    Pick {
                        at_ms: NOW - HOUR_MS,
                        units: 3,
                    },
                ],
            )],
            NOW,
        );
        assert_eq!(s.rules()[0].1.len(), 1);
        assert_eq!(s.count("Maps", MAX_HOURS, NOW), 3);
    }

    #[test]
    fn windows_keys_and_waits_read_as_rynthais() {
        assert_eq!(
            (clamp(0), clamp(-3), clamp(500), clamp(12)),
            (0, 0, 168, 12)
        );
        assert_eq!(key("  Maps ", 3), "Maps");
        assert_eq!(key("", 3), "#4");
        assert_eq!(window_text(24), "24 h");
        assert_eq!(window_text(48), "2 days");
        assert_eq!(window_text(168), "1 week");
        assert_eq!(window_text(12), "12 h");
        assert_eq!(duration(0), "under a minute");
        assert_eq!(duration(45 * 60_000), "45 min");
        assert_eq!(duration(5 * HOUR_MS + 10 * 60_000), "5 h 10 min");
        assert_eq!(duration(2 * HOUR_MS), "2 h");
    }
}
