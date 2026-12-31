//! How a quest stands right now, and the moment its timer comes up.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use regex::Regex;

use crate::catalog::{Catalog, Quest};
use crate::flags::{Flag, FlagStore};
use crate::time;

/// How a quest stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimerState {
    /// It can be done now.
    Ready,
    /// Waiting on its repeat timer.
    Waiting,
    /// A kill task still collecting kills.
    InProgress,
    /// Done for good.
    Done,
}

static KILL_TASK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(killtask|killcount|slayerquest|totalgolem.*dead|(kills$))")
        .expect("a fixed pattern")
});

/// A kill task's counter: its name says so and it has a solve limit.
pub fn is_kill_task(f: &Flag) -> bool {
    f.max_solves > 0 && KILL_TASK.is_match(&f.key)
}

/// A quest's state and its column's text.
pub fn state(q: &Quest, flags: &FlagStore, now: i64) -> (TimerState, String) {
    match flags.get(&q.flag) {
        None => (TimerState::Ready, "ready".into()),
        Some(f) => flag_state(f, q.is_repeatable(flags), now),
    }
}

/// A held flag's state and its column's text.
pub fn flag_state(f: &Flag, repeatable: bool, now: i64) -> (TimerState, String) {
    let left = f.wait(now);
    if is_kill_task(f) {
        if f.solves < f.max_solves {
            return (
                TimerState::InProgress,
                format!("{} left", f.max_solves - f.solves),
            );
        }
        if f.repeat > 0 && left > 0 {
            return (TimerState::Waiting, time::friendly(left));
        }
        return (TimerState::Done, "done".into());
    }
    if !repeatable {
        (TimerState::Done, "completed".into())
    } else if f.at_limit() {
        (TimerState::Done, "maxed".into())
    } else if left > 0 {
        (TimerState::Waiting, time::friendly(left))
    } else {
        (TimerState::Ready, "ready".into())
    }
}

/// Ready first, then by time left, then kill tasks in progress, then done.
pub fn sort_key(q: &Quest, flags: &FlagStore, now: i64) -> i64 {
    match state(q, flags, now).0 {
        TimerState::Ready => 0,
        TimerState::Waiting => 1 + flags.get(&q.flag).map_or(0, |f| f.wait(now).max(0)),
        TimerState::InProgress => 1_000_000_000_000_000,
        TimerState::Done => 2_000_000_000_000_000,
    }
}

/// Notices when a watched quest's timer runs out, and reports it once. A quest that is ready when
/// first seen is not reported.
#[derive(Debug, Default)]
pub struct Watcher {
    waiting: BTreeSet<String>,
}

impl Watcher {
    pub fn reset(&mut self) {
        self.waiting.clear();
    }

    /// The watched quests whose timers came up since the last check. `watch` is the flags to watch,
    /// or `None` for every quest held.
    pub fn check(
        &mut self,
        flags: &FlagStore,
        catalog: &Catalog,
        watch: Option<&[String]>,
        now: i64,
    ) -> Vec<Quest> {
        if flags.last_read.is_none() {
            return Vec::new();
        }
        let watched: BTreeSet<String> = match watch {
            Some(list) => list.iter().map(|f| f.to_lowercase()).collect(),
            None => flags.flags().keys().cloned().collect(),
        };
        let mut ready = Vec::new();
        for flag in &watched {
            let Some(held) = flags.get(flag) else {
                self.waiting.remove(flag);
                continue;
            };
            let known = catalog.get(flag);
            let repeatable = known.map_or(held.repeat != 0, |q| q.is_repeatable(flags));
            match flag_state(held, repeatable, now).0 {
                TimerState::Waiting => {
                    self.waiting.insert(flag.clone());
                }
                TimerState::Ready if self.waiting.remove(flag) => {
                    ready.push(catalog.get_or_unknown(flag));
                }
                _ => {
                    self.waiting.remove(flag);
                }
            }
        }
        self.waiting.retain(|k| watched.contains(k));
        ready
    }
}
