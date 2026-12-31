//! DreamWeave's kill tasks, read from the quest tracker's messages at version 8 and up: a whole
//! list, in parts, and then each row that changed. The way to a task's NPC comes from the route
//! feed ([`WAY`]).

pub mod hidden;

use super::quests::{asks_again, Error, Reader, Route, ID_BYTES};
use hidden::Hidden;

/// The most rows a message holds, and the most counters a row does.
pub const MAX_ROWS: usize = 256;
const MAX_COUNTERS: u8 = 8;
/// What the route feed calls the way to a kill task's NPC, after the quest's and the pins'.
pub const WAY: u8 = 6;
/// A task not credited for this long is left off the Activity card.
const STALE_SECONDS: i64 = 7 * 86_400;

/// Where a task stands.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TaskState {
    /// The row goes; also a state not known here.
    #[default]
    Gone,
    NotTaken,
    InProgress,
    /// Its count is full: it waits to be turned in.
    Ready,
    TurnedIn,
    OnCooldown,
    ReadyAgain,
}

/// One count of a task.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Counter {
    pub have: u16,
    pub need: u16,
    pub label: String,
}

/// A kill task.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Task {
    /// Its guide's id, or `#` and its counter's name when no guide knows it.
    pub id: String,
    pub state: TaskState,
    /// Any one count filled is enough.
    pub any: bool,
    /// The server can show the way to its NPC.
    pub directions: bool,
    /// The change answers a Track or a Random.
    pub asked: bool,
    /// Last credited, last turned in and next open, on the server's clock; 0 for none.
    pub touched_at: u32,
    pub turned_in_at: u32,
    pub available_at: u32,
    pub title: String,
    pub npc: String,
    pub text: String,
    pub counters: Vec<Counter>,
}

impl Task {
    /// Its title without the NPC's name at the end, which has a place of its own.
    #[must_use]
    pub fn name(&self) -> &str {
        self.title
            .strip_suffix(')')
            .and_then(|t| t.strip_suffix(self.npc.as_str()))
            .and_then(|t| t.strip_suffix(" ("))
            .filter(|t| !self.npc.is_empty() && !t.is_empty())
            .unwrap_or(&self.title)
    }

    /// Its count: the counter nearest its need where one is enough, else all of them together.
    #[must_use]
    pub fn count(&self) -> Option<(u32, u32)> {
        let one = |c: &Counter| (u32::from(c.have.min(c.need)), u32::from(c.need));
        if self.state == TaskState::NotTaken {
            return None;
        }
        if self.any {
            return self
                .counters
                .iter()
                .map(one)
                .max_by(|a, b| share(*a).total_cmp(&share(*b)));
        }
        self.counters
            .iter()
            .map(one)
            .reduce(|a, b| (a.0 + b.0, a.1 + b.1))
    }

    /// Each count in words: "Red Gromnie 12/50".
    #[must_use]
    pub fn counts(&self) -> Vec<String> {
        self.counters
            .iter()
            .filter(|c| !c.label.is_empty())
            .map(|c| format!("{} {}/{}", c.label, c.have.min(c.need), c.need))
            .collect()
    }
}

/// How full a count is, 0 to 1.
#[must_use]
pub fn share((have, need): (u32, u32)) -> f32 {
    #[allow(clippy::cast_precision_loss)] // LINT-OK: kill counts.
    let full = have as f32 / need.max(1) as f32;
    if need == 0 {
        1.0
    } else {
        full.min(1.0)
    }
}

/// A message of rows: part `part` of a whole list of `parts`, or the rows that changed when
/// `parts` is 0.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rows {
    pub part: u8,
    pub parts: u8,
    pub rows: Vec<Task>,
}

pub(super) fn read(r: &mut Reader<'_>, count: usize) -> Result<Rows, Error> {
    let (part, parts) = (r.u8()?, r.u8()?);
    if parts > 0 && part >= parts {
        return Err(Error::Entry);
    }
    let rows = (0..count).map(|_| task(r)).collect::<Result<_, _>>()?;
    Ok(Rows { part, parts, rows })
}

fn task(r: &mut Reader<'_>) -> Result<Task, Error> {
    let mut b = r.block(24)?;
    let state = match b.u8()? {
        1 => TaskState::NotTaken,
        2 => TaskState::InProgress,
        3 => TaskState::Ready,
        4 => TaskState::TurnedIn,
        5 => TaskState::OnCooldown,
        6 => TaskState::ReadyAgain,
        _ => TaskState::Gone,
    };
    let f = b.u8()?;
    let mut t = Task {
        state,
        any: f & 1 != 0,
        directions: f & 2 != 0,
        asked: f & 8 != 0,
        touched_at: b.u32()?,
        turned_in_at: b.u32()?,
        available_at: b.u32()?,
        ..Task::default()
    };
    let counters = b.u8()?;
    let _ = b.u8()?;
    if counters > MAX_COUNTERS {
        return Err(Error::Count);
    }
    t.id = b.short(ID_BYTES)?;
    t.title = b.short(64)?;
    t.npc = b.short(64)?;
    t.text = b.short(160)?;
    for _ in 0..counters {
        t.counters.push(Counter {
            have: b.u16()?,
            need: b.u16()?,
            label: b.short(48)?,
        });
    }
    Ok(t)
}

/// The way shown to a task's NPC, or why it ended.
#[derive(Debug, Clone, PartialEq)]
pub struct Way {
    pub id: String,
    /// Where the task stood when it was asked for: the way ends when that changes.
    state: TaskState,
    pub route: Route,
}

/// The kill tasks this session.
#[derive(Debug, Clone, Default)]
pub struct KillTasks {
    /// The server has sent its list.
    pub heard: bool,
    pub rows: Vec<Task>,
    pub way: Option<Way>,
    /// A task the player just asked to track, for the window to show.
    pub asked: Option<String>,
    /// The player put the Activity card's kill tasks away, until another is taken or they are
    /// shown on it again from their view.
    pub put_away: bool,
    /// The tasks the player keeps off the Activity card.
    pub hidden: Hidden,
    /// The rows of a whole list come so far, with the time and the number of its parts and the
    /// part due next.
    coming: Option<((u32, u8), u8, Vec<Task>)>,
}

impl KillTasks {
    /// Take a message of rows stamped `now` by the server.
    pub fn hear(&mut self, now: u32, m: Rows) {
        if m.parts == 0 {
            // A change says nothing before the list it changes.
            if self.heard {
                m.rows.into_iter().for_each(|t| self.change(t));
            }
        } else {
            if m.part == 0 {
                self.coming = Some(((now, m.parts), 0, Vec::new()));
            }
            // Each part is stamped with its list's time, and they come in order.
            let Some((list, next, rows)) = &mut self.coming else {
                return;
            };
            if (*list, *next) != ((now, m.parts), m.part) {
                self.coming = None;
                return;
            }
            *next += 1;
            rows.extend(m.rows);
            if m.part + 1 < m.parts {
                return;
            }
            let (_, _, rows) = self.coming.take().unwrap_or_default();
            self.rows.clear();
            for t in rows {
                self.hidden.follow(&t);
                self.set(t);
            }
            self.heard = true;
        }
        let kept = |w: &Way| self.get(&w.id).is_some_and(|t| t.state == w.state);
        if self.way.as_ref().is_some_and(|w| !kept(w)) {
            self.way = None;
        }
    }

    fn change(&mut self, t: Task) {
        if t.asked && t.state != TaskState::Gone {
            self.asked = Some(t.id.clone());
        }
        let was = self.get(&t.id).map_or(TaskState::Gone, |o| o.state);
        if t.state == TaskState::InProgress && was != TaskState::InProgress {
            self.put_away = false;
        }
        // Taken anew, a task shows again. One no guide knows only comes with its first kill.
        if was == TaskState::Gone && !t.id.starts_with('#') {
            self.hidden.show(&t.id);
        }
        self.hidden.follow(&t);
        self.set(t);
    }

    fn set(&mut self, t: Task) {
        self.rows.retain(|o| o.id != t.id);
        if t.state != TaskState::Gone {
            self.rows.push(t);
        }
    }

    #[must_use]
    pub fn get(&self, id: &str) -> Option<&Task> {
        self.rows.iter().find(|t| t.id == id)
    }

    /// Keep task `id` off the Activity card, or show it there again.
    pub fn set_hidden(&mut self, id: &str, hide: bool) {
        match self.rows.iter().find(|t| t.id == id) {
            Some(t) if hide => self.hidden.hide(t),
            _ => self.hidden.show(id),
        }
    }

    /// The server has the quest tracker off: only what the player hides is kept.
    pub fn clear(&mut self) {
        *self = Self {
            hidden: std::mem::take(&mut self.hidden),
            ..Self::default()
        };
    }

    /// The tasks in the states `of`, by when they open again and then by name.
    #[must_use]
    pub fn standing(&self, of: &[TaskState]) -> Vec<&Task> {
        let mut found: Vec<&Task> = self.rows.iter().filter(|t| of.contains(&t.state)).collect();
        found.sort_by(|a, b| {
            let key = |t: &Task| (t.available_at, t.name().to_lowercase());
            key(a).cmp(&key(b)).then_with(|| a.id.cmp(&b.id))
        });
        found
    }

    /// The `most` tasks in progress credited last, by name, at `now` on the server's clock, but
    /// for the hidden ones; and how many more there are.
    #[must_use]
    pub fn active(&self, now: i64, most: usize) -> (Vec<&Task>, usize) {
        let mut found = self.standing(&[TaskState::InProgress]);
        found.retain(|t| !self.hidden.has(&t.id));
        found.retain(|t| t.touched_at == 0 || now - i64::from(t.touched_at) < STALE_SECONDS);
        found.sort_by_key(|t| std::cmp::Reverse(t.touched_at));
        let more = found.len().saturating_sub(most);
        found.truncate(most);
        found.sort_by_key(|t| t.name().to_lowercase());
        (found, more)
    }

    /// How many tasks not hidden are ready to turn in.
    #[must_use]
    pub fn ready(&self) -> usize {
        let ready = self.standing(&[TaskState::Ready]);
        ready.iter().filter(|t| !self.hidden.has(&t.id)).count()
    }

    /// Whether the way to a task's NPC is shown or being worked out.
    #[must_use]
    pub fn showing_way(&self) -> bool {
        self.way
            .as_ref()
            .is_some_and(|w| matches!(w.route, Route::Pending | Route::Legs { .. }))
    }

    /// The way to task `id` is asked for: whether the task has one.
    pub fn start_way(&mut self, id: &str) -> bool {
        let Some(state) = self.get(id).filter(|t| t.directions).map(|t| t.state) else {
            return false;
        };
        self.way = Some(Way {
            id: id.to_owned(),
            state,
            route: Route::Pending,
        });
        true
    }

    /// Take the way to the task's NPC, or that ways are off.
    pub fn hear_way(&mut self, to: u8, route: &Route) {
        if to != WAY && *route != Route::Disabled {
            return;
        }
        let showing = self.showing_way();
        if let Some(w) = self.way.as_mut().filter(|_| showing) {
            // Put off, the way is asked for again and stays shown.
            w.route = match route {
                Route::Cleared(why) if asks_again(*why) => Route::Pending,
                other => other.clone(),
            };
        }
    }
}

#[cfg(test)]
mod tests;
