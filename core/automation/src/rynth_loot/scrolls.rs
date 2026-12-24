//! Reading scrolls, as RynthAi's `ScrollLearner` does: the scrolls looted to be read and, with
//! Learn Unknown Spells, any carried one that teaches a spell the character can learn, read when
//! nothing else is going on.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use crate::inventory::{Inventory, Mark, Thing};
use crate::loot::BUSY_TRIES;

/// How often the packs are looked over for scrolls.
const SWEEP: Duration = Duration::from_secs(5);
/// How long a scroll picked up may take to show in the pack.
const ARRIVAL: Duration = Duration::from_secs(15);
/// The least time between reads.
const GAP: Duration = Duration::from_millis(1500);
/// How long a read has to use the scroll up.
const WAIT: Duration = Duration::from_secs(8);
/// How many times a scroll is read before it is kept unread.
const ATTEMPTS: u32 = 2;
/// How long a read the server was too busy for waits (ScrollLearner's NotBefore).
const BUSY_WAIT: Duration = Duration::from_secs(3);
/// A line that the server is too busy is about a read this fresh.
const BUSY_HEARD: Duration = Duration::from_secs(1);

#[derive(Debug, Clone)]
struct Scroll {
    name: String,
    spell: Option<u32>,
    /// A Read rule took it; otherwise it waits only while unknown spells are learned.
    from_profile: bool,
    added: Duration,
    seen: bool,
    tries: u32,
    read_at: Option<Duration>,
    /// Its read has no answer yet, so nothing is made of the time it takes.
    sent: bool,
    /// Reads the server was too busy for, and when the next may go.
    busy: u32,
    not_before: Duration,
}

#[derive(Debug, Default)]
pub(crate) struct Scrolls {
    waiting: BTreeMap<u32, Scroll>,
    /// Scrolls that would not be read, kept.
    kept: BTreeSet<u32>,
    /// Their spells: another copy is neither looted nor read.
    failed: BTreeSet<u32>,
    last_sweep: Option<Duration>,
    last_read: Option<Duration>,
}

impl Scrolls {
    /// A scroll to be read: by a Read rule (`from_profile`) or to learn its spell.
    pub(crate) fn add(
        &mut self,
        id: u32,
        name: &str,
        spell: Option<u32>,
        from_profile: bool,
        now: Duration,
    ) {
        if self.kept.contains(&id) || spell.is_some_and(|s| self.failed.contains(&s)) {
            return;
        }
        let scroll = self.waiting.entry(id).or_insert_with(|| Scroll {
            name: name.to_owned(),
            spell,
            from_profile,
            added: now,
            seen: false,
            tries: 0,
            read_at: None,
            sent: false,
            busy: 0,
            not_before: Duration::ZERO,
        });
        scroll.from_profile |= from_profile;
    }

    /// Whether a scroll of `spell` is waiting to be read.
    pub(crate) fn has_spell(&self, spell: u32) -> bool {
        self.waiting.values().any(|s| s.spell == Some(spell))
    }

    /// Look the packs over, and note the scrolls used up.
    pub(crate) fn tick(
        &mut self,
        inv: &Inventory,
        now: Duration,
        learn: bool,
        notes: &mut Vec<String>,
    ) {
        if !learn {
            self.waiting.retain(|_, s| s.from_profile);
        }
        if learn
            && self
                .last_sweep
                .is_none_or(|t| now.saturating_sub(t) >= SWEEP)
        {
            self.last_sweep = Some(now);
            let found: Vec<(u32, String, Option<u32>)> = inv
                .carried()
                .filter(|t| t.learn.is_some() && t.mark != Some(Mark::Keep))
                .map(|t| (t.id, t.name.clone(), t.learn))
                .collect();
            for (id, name, spell) in found {
                self.add(id, &name, spell, false, now);
            }
        }
        let mut gone = Vec::new();
        let mut keep = Vec::new();
        for (id, s) in &mut self.waiting {
            let carried = inv.items.get(id).filter(|t| inv.is_pack(t.container));
            match carried {
                Some(t) => {
                    s.seen = true;
                    s.spell = s.spell.or(t.learn);
                    if s.tries >= ATTEMPTS
                        && !s.sent
                        && s.read_at.is_some_and(|at| now.saturating_sub(at) >= WAIT)
                    {
                        notes.push(format!(
                            "The {} could not be read to learn its spell. The scroll was retained.",
                            s.name
                        ));
                        keep.push(*id);
                    }
                }
                None if s.seen || now.saturating_sub(s.added) >= ARRIVAL => {
                    if s.tries > 0 {
                        notes.push(format!("Read the {}.", s.name));
                    }
                    gone.push(*id);
                }
                None => {}
            }
        }
        for id in gone {
            self.waiting.remove(&id);
        }
        for id in keep {
            self.keep(id);
        }
    }

    /// The scroll to read now: one in the pack that still teaches something, the last read not
    /// under way.
    pub(crate) fn due<'a>(&self, inv: &'a Inventory, now: Duration) -> Option<&'a Thing> {
        if self.last_read.is_some_and(|t| now.saturating_sub(t) < GAP) {
            return None;
        }
        // One at a time: the last read is waited for.
        if self.waiting.values().any(|s| {
            s.read_at
                .is_some_and(|at| s.seen && now.saturating_sub(at) < WAIT)
        }) {
            return None;
        }
        self.waiting.iter().find_map(|(id, s)| {
            let t = inv.items.get(id).filter(|t| inv.is_pack(t.container))?;
            (t.learn.is_some()
                && t.mark != Some(Mark::Keep)
                && s.tries < ATTEMPTS
                && now >= s.not_before)
                .then_some(t)
        })
    }

    /// A read of `id` went.
    pub(crate) fn reading(&mut self, id: u32, now: Duration) {
        self.last_read = Some(now);
        if let Some(s) = self.waiting.get_mut(&id) {
            s.tries += 1;
            s.read_at = Some(now);
            s.sent = true;
        }
    }

    /// The read of `id` was answered, or was waited for in vain: a slow server may still be at it.
    pub(crate) fn answered(&mut self, id: u32, now: Duration) {
        if let Some(s) = self.waiting.get_mut(&id) {
            s.read_at = Some(now);
            s.sent = false;
        }
    }

    /// The read of `id` was stopped before it was answered: it counts as no try.
    pub(crate) fn stopped(&mut self, id: u32) {
        if let Some(s) = self.waiting.get_mut(&id) {
            s.tries = s.tries.saturating_sub(1);
            s.read_at = None;
            s.sent = false;
        }
    }

    /// The server was too busy to read `id`: read again in a while, which counts as no try.
    pub(crate) fn busy(&mut self, id: u32, now: Duration, notes: &mut Vec<String>) {
        match self.waiting.get_mut(&id) {
            Some(s) if s.busy < BUSY_TRIES => {
                s.busy += 1;
                s.not_before = now + BUSY_WAIT;
                self.stopped(id);
            }
            _ => self.refused(id, notes),
        }
    }

    /// A line of the game's: a server too busy to read says so there, with the use answered.
    pub(crate) fn line(&mut self, text: &str, now: Duration, notes: &mut Vec<String>) {
        if !text.starts_with("You're too busy") {
            return;
        }
        let reading = self
            .waiting
            .iter()
            .find(|(_, s)| {
                s.read_at
                    .is_some_and(|at| now.saturating_sub(at) < BUSY_HEARD)
            })
            .map(|(id, _)| *id);
        if let Some(id) = reading {
            self.busy(id, now, notes);
        }
    }

    /// The server refused the read of `id`: the next try does not wait for it.
    pub(crate) fn refused(&mut self, id: u32, notes: &mut Vec<String>) {
        let Some(s) = self.waiting.get_mut(&id) else {
            return;
        };
        s.read_at = None;
        s.sent = false;
        if s.tries >= ATTEMPTS {
            notes.push(format!(
                "The {} could not be read to learn its spell. The scroll was retained.",
                s.name
            ));
            self.keep(id);
        }
    }

    /// The scroll `id` would not be read: it and its spell are left alone from now on.
    fn keep(&mut self, id: u32) {
        let spell = self.waiting.remove(&id).and_then(|s| s.spell);
        self.failed.extend(spell);
        self.kept.insert(id);
    }

    /// Whether a scroll of `spell` would not be read this session.
    pub(crate) fn failed(&self, spell: u32) -> bool {
        self.failed.contains(&spell)
    }
}
