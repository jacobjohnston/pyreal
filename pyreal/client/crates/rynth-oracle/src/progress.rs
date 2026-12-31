//! Where a guide's quest stands for this character: from the quest flags, the stamps seen in chat
//! since the login, and the kill lines.
//!
//! A stamp of a repeatable quest counts for this run while its timer runs; after that it was
//! earned earlier. A quest's wait is the longest timer left on a stamp held.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::LazyLock;

use regex::Regex;

use crate::flags::{Flag, FlagStore};
use crate::guide::{kill_key, stamp_key, GuideQuest};
use crate::time;
use crate::timer::is_kill_task;

/// A quest's state in the guide's lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum GuideState {
    /// No stamp held.
    NotDone,
    /// Some stamps held, and their timer runs.
    PartWaiting,
    /// Some stamps held, and no timer runs.
    PartReady,
    /// The whole of them held.
    Done,
}

/// A stamp for this run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StampState {
    Missing,
    Done,
    Earlier,
}

/// A kill task's state, in the order the list shows them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum KillState {
    TurnIn,
    Counting,
    Ready,
    NotStarted,
    Waiting,
    Completed,
}

/// A quest's row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub state: GuideState,
    pub status: String,
    pub tip: String,
    /// "Hide done" leaves it out.
    pub hide_when_done: bool,
    pub held: usize,
    pub all: usize,
}

/// A kill task's progress.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kill {
    pub state: KillState,
    pub kills: i32,
    pub goal: i32,
    /// The flag that counts it.
    pub counter: Option<String>,
    /// The count came from a chat line newer than the flags.
    pub from_chat: bool,
    pub status: String,
    pub done_before: bool,
}

/// What the guide knows of this character.
#[derive(Debug, Clone, Copy)]
pub struct Progress<'a> {
    pub flags: &'a FlagStore,
    /// The stamps seen since the login, as [`stamp_key`]s.
    pub stamped: &'a HashSet<String>,
    pub kills: &'a KillChat,
    /// The flags by [`stamp_key`]: [`flags_by_stamp`].
    pub by_stamp: &'a HashMap<String, String>,
    pub now: i64,
}

/// Each flag held by its [`stamp_key`], since the wikis spell them in many ways.
pub fn flags_by_stamp(flags: &FlagStore) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for key in flags.flags().keys() {
        map.entry(stamp_key(key)).or_insert_with(|| key.clone());
    }
    map
}

impl Progress<'_> {
    pub fn flag_of(&self, stamp: &str) -> Option<&Flag> {
        self.flags
            .get(stamp)
            .or_else(|| self.flags.get(self.by_stamp.get(&stamp_key(stamp))?))
    }

    fn stamped_now(&self, stamp: &str) -> bool {
        self.stamped.contains(&stamp_key(stamp))
    }

    pub fn stamp_state(&self, q: &GuideQuest, stamp: &str) -> StampState {
        if self.stamped_now(stamp) {
            return StampState::Done;
        }
        let Some(f) = self.flag_of(stamp) else {
            return StampState::Missing;
        };
        if q.repeat_secs == 0 {
            return StampState::Done;
        }
        let running = match f.completed {
            _ if f.repeat > 0 => f.wait(self.now) > 0,
            Some(at) if q.repeat_secs > 0 => at + q.repeat_secs > self.now,
            _ => true,
        };
        if running {
            StampState::Done
        } else {
            StampState::Earlier
        }
    }

    /// The longest timer left on the quest's stamps, in seconds; 0 when none runs.
    pub fn wait(&self, q: &GuideQuest) -> i64 {
        q.stamps()
            .iter()
            .filter_map(|s| self.flag_of(s))
            .map(|f| match f.completed {
                _ if f.repeat > 0 => f.wait(self.now),
                Some(at) if q.repeat_secs > 0 => at + q.repeat_secs - self.now,
                _ => 0,
            })
            .fold(0, i64::max)
    }

    /// A quest's row. The wiki lists no stamps for most quests: `flag_done` is then whether the
    /// quest list's flag of its name is held, and `None` when the list has none.
    pub fn row(&self, q: &GuideQuest, flag_done: Option<bool>) -> Row {
        let stamps = q.stamps();
        let all = stamps.len();
        if all == 0 {
            let (state, status, tip, hide, held, all) = match flag_done {
                Some(true) => (
                    GuideState::Done,
                    "Done",
                    "Done: the quest list's flag for it is held.",
                    q.repeat_secs == 0,
                    1,
                    1,
                ),
                Some(false) => (
                    GuideState::NotDone,
                    "Not done",
                    "Not done: the quest list's flag for it isn't held yet.",
                    false,
                    0,
                    1,
                ),
                None => (
                    GuideState::NotDone,
                    "no stamps",
                    "The wiki lists no stamps for this quest and the quest list has no flag of its name, so its state isn't known.",
                    false,
                    0,
                    0,
                ),
            };
            return Row {
                state,
                status: status.into(),
                tip: tip.into(),
                hide_when_done: hide,
                held,
                all,
            };
        }
        let states: Vec<_> = stamps.iter().map(|s| self.stamp_state(q, s)).collect();
        let held = states.iter().filter(|s| **s != StampState::Missing).count();
        let fresh = states.iter().filter(|s| **s == StampState::Done).count();
        let wait = self.wait(q);
        let repeats = q.repeat_secs != 0 || wait > 0;
        let state = match held {
            0 => GuideState::NotDone,
            n if n >= all => GuideState::Done,
            _ if wait > 0 => GuideState::PartWaiting,
            _ => GuideState::PartReady,
        };
        let (status, tip) = words(state, held, all, wait, repeats);
        Row {
            state,
            status,
            tip,
            hide_when_done: state == GuideState::Done && (!repeats || wait > 0 || fresh == all),
            held,
            all,
        }
    }

    /// The flag that counts a kill task: a stamp of it with a solve limit over 1, else a kill
    /// task's flag that names its creature.
    pub fn kill_counter(&self, q: &GuideQuest) -> Option<&Flag> {
        let own = q
            .stamps()
            .into_iter()
            .filter_map(|s| self.flag_of(s))
            .find(|f| f.max_solves > 1);
        own.or_else(|| {
            let creature = q.kill_creature();
            if creature.len() < 5 {
                return None;
            }
            self.flags
                .flags()
                .values()
                .find(|f| is_kill_task(f) && stamp_key(&f.key).contains(&creature))
        })
    }

    pub fn kill(&self, q: &GuideQuest, flag_done: Option<bool>) -> Kill {
        let counter = self.kill_counter(q);
        let mut goal = counter
            .map(|c| c.max_solves)
            .filter(|m| *m > 1)
            .unwrap_or_else(|| q.kill_target());
        let mut kills = counter.map_or(0, |c| c.solves);
        // A kill line newer than the last read moves with each kill.
        let chat = self.kills.of(&q.kill_creature()).filter(|k| {
            self.flags.last_read.is_none_or(|read| k.at > read) && (k.goal > 0 || k.kills > 0)
        });
        if let Some(k) = chat {
            kills = k.kills;
            if k.goal > 0 {
                goal = k.goal;
            }
        }
        let from_chat = chat.is_some();
        let row = self.row(q, flag_done);
        // A counter that is the task's one stamp is held from the first kill: it says nothing of
        // the task being done.
        let counts_itself = counter.is_some_and(|c| {
            let stamps = q.stamps();
            !stamps.is_empty() && stamps.iter().all(|s| stamp_key(s) == stamp_key(&c.key))
        });
        let wait = if counts_itself { 0 } else { self.wait(q) };
        let counted = (counter.is_some() || from_chat) && goal > 0;
        let done = row.state == GuideState::Done && !counts_itself;
        let (state, status) = if counted && kills < goal && !(row.hide_when_done && wait > 0) {
            (KillState::Counting, format!("{kills} / {goal}"))
        } else if counted && kills >= goal && wait <= 0 && !done {
            (KillState::TurnIn, "Turn in".into())
        } else if done && wait > 0 {
            (KillState::Waiting, format!("Done {}", time::short(wait)))
        } else if done && q.repeat_secs == 0 {
            (KillState::Completed, "Completed".into())
        } else if done || counter.is_some() {
            (KillState::Ready, "Ready".into())
        } else if goal > 0 {
            (KillState::NotStarted, format!("0 / {goal}"))
        } else {
            (KillState::NotStarted, "Not started".into())
        };
        Kill {
            done_before: matches!(state, KillState::Waiting | KillState::Completed)
                || self.done_before(q, counter, flag_done),
            state,
            kills,
            goal,
            counter: counter.map(|c| c.key.clone()),
            from_chat,
            status,
        }
    }

    /// A stamp is held that a first run doesn't hold too: not the counter, a "start" flag or the
    /// first step's.
    fn done_before(&self, q: &GuideQuest, counter: Option<&Flag>, flag_done: Option<bool>) -> bool {
        let mut first: HashSet<String> = counter.iter().map(|c| stamp_key(&c.key)).collect();
        if q.steps.len() > 1 {
            first.extend(q.steps[0].stamps.iter().map(|s| stamp_key(s)));
        }
        let held = q.stamps().into_iter().any(|s| {
            let key = stamp_key(s);
            !first.contains(&key)
                && !key.contains("start")
                && (self.stamped_now(s) || self.flag_of(s).is_some())
        });
        held || flag_done == Some(true)
    }
}

/// The list's short status, and the hover's sentence.
fn words(state: GuideState, held: usize, all: usize, wait: i64, repeats: bool) -> (String, String) {
    let left = time::short(wait);
    let to_get = all - held;
    match state {
        GuideState::Done if wait > 0 => (
            format!("Done {left}"),
            format!("Done: all {all} stamps held. It can be done again in {left}."),
        ),
        GuideState::Done if repeats => (
            "Done, redo".into(),
            format!("Done: all {all} stamps held, and its timer is up: it can be done again now."),
        ),
        GuideState::Done => ("Done".into(), format!("Done: all {all} stamps held.")),
        GuideState::PartWaiting => (
            format!("{held}/{all} wait {left}"),
            format!(
                "Part done: {held} of {all} stamps held, {to_get} still to get. The redo timer has {left} left."
            ),
        ),
        GuideState::PartReady => (
            format!("{held}/{all} ready"),
            format!(
                "Part done: {held} of {all} stamps held, {to_get} still to get. No timer is running: go get them."
            ),
        ),
        GuideState::NotDone => (
            "Not done".into(),
            format!("Not done: none of its {all} stamps held yet."),
        ),
    }
}

/// "Daily (every 20h 00m)", "One-time", or the wiki's own words.
pub fn repeat_text(q: &GuideQuest) -> String {
    match q.repeat_secs {
        0 if q.repeat.is_empty() => "One-time".into(),
        0 => format!("One-time ({})", q.repeat),
        n if n < 0 => format!("Repeats: {}", q.repeat),
        n => {
            let each = time::short(n);
            if q.is_daily() {
                format!("Daily (every {each})")
            } else if q.is_weekly() {
                format!("Weekly (every {each})")
            } else {
                format!("Repeats every {each}")
            }
        }
    }
}

/// The tag on a kill task's row, and its hover.
pub fn kill_tag(done_before: bool) -> (&'static str, &'static str) {
    if done_before {
        (
            "Again",
            "Done before: a stamp or flag of this kill task is held.",
        )
    } else {
        (
            "1st",
            "First time: no stamp or flag of this kill task held yet.",
        )
    }
}

/// "KillTaskSampleBeasts_0101" as "Kill Task Sample Beasts 0101".
pub fn flag_label(flag: &str) -> String {
    let mut out = String::with_capacity(flag.len() + 8);
    let mut before = None::<char>;
    for c in flag.chars() {
        let part = before.is_some_and(|b| {
            c.is_uppercase() && (b.is_lowercase() || b.is_ascii_digit())
                || c.is_ascii_digit() && b.is_alphabetic()
        });
        if (part || c == '_') && !out.is_empty() && !out.ends_with(' ') {
            out.push(' ');
        }
        if c != '_' {
            out.push(c);
        }
        before = Some(c);
    }
    out.trim().into()
}

/// One creature's last kill line. A goal of 0 is one the line didn't give.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KillCount {
    pub creature: String,
    pub kills: i32,
    pub goal: i32,
    /// UTC.
    pub at: i64,
}

static COUNT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)^You have killed (?P<n>\d{1,6}) (?P<what>.+?)! ",
        r"You must kill (?P<max>\d{1,6}) to complete your task"
    ))
    .expect("a fixed pattern")
});
static SOME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^You have killed (?:some|enough|all(?: the)?) (?P<what>.+?)[.!]*$")
        .expect("a fixed pattern")
});

/// Kill task counts from the server's chat lines, so the list moves with each kill between reads.
#[derive(Debug, Default)]
pub struct KillChat {
    by_key: BTreeMap<String, KillCount>,
    pub revision: u32,
}

impl KillChat {
    pub fn clear(&mut self) {
        self.by_key.clear();
        self.revision += 1;
    }

    /// Takes a chat line: whether it was a kill task's.
    pub fn on_chat_line(&mut self, line: &str, now: i64) -> bool {
        let text = line.trim();
        if let Some(m) = COUNT.captures(text) {
            let what = m["what"].trim();
            self.by_key.insert(
                kill_key(what),
                KillCount {
                    creature: what.into(),
                    kills: m["n"].parse().unwrap_or(0),
                    goal: m["max"].parse().unwrap_or(0),
                    at: now,
                },
            );
        } else if let Some(m) = SOME.captures(text) {
            let what = m["what"].trim();
            self.by_key
                .entry(kill_key(what))
                .or_insert_with(|| KillCount {
                    creature: what.into(),
                    kills: 0,
                    goal: 0,
                    at: now,
                })
                .at = now;
        } else {
            return false;
        }
        self.revision += 1;
        true
    }

    /// The last line for a creature: its own key, else the newest whose key holds the other.
    pub fn of(&self, creature: &str) -> Option<&KillCount> {
        self.by_key.get(creature).or_else(|| {
            if creature.len() < 5 {
                return None;
            }
            self.by_key
                .iter()
                .filter(|(k, _)| k.len() >= 5 && (k.contains(creature) || creature.contains(*k)))
                .map(|(_, v)| v)
                .max_by_key(|v| v.at)
        })
    }
}

/// Society ranks in the wiki's names and order.
pub const SOCIETY_RANKS: [&str; 6] = ["Joining", "Initiate", "Adept", "Knight", "Lord", "Master"];

/// A rank's place in [`SOCIETY_RANKS`]; one not there comes last.
pub fn rank_order(rank: &str) -> usize {
    SOCIETY_RANKS
        .iter()
        .position(|r| r.eq_ignore_ascii_case(rank))
        .unwrap_or(SOCIETY_RANKS.len())
}
