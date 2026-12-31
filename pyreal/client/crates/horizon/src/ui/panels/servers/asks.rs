//! The server window's asks, one at a time: what a page wants read, when each was last asked and
//! read, and how long until it may be asked again. Nothing goes on a timer: an ask is wanted by a
//! page opened, Refresh pressed or something changed.

use std::collections::VecDeque;

use crate::ui::quiet::{Ask, ServerAsk};

/// How long after a change what it changed is asked for, so all its lines are in.
const SETTLE: f64 = 1.0;

/// Something to ask: the ask, which of its commands, and when it may go.
#[derive(Debug, Clone, PartialEq)]
pub struct Want {
    ask: &'static ServerAsk,
    which: usize,
    /// The line to send, for one with words of the player's in it.
    text: Option<String>,
    from: f64,
}

impl Want {
    /// `ask` with its first command.
    #[must_use]
    pub const fn new(ask: &'static ServerAsk) -> Self {
        Self::of(ask, 0)
    }

    /// `ask` with command `which` of its own, such as one board of several.
    #[must_use]
    pub const fn of(ask: &'static ServerAsk, which: usize) -> Self {
        Self {
            ask,
            which,
            text: None,
            from: 0.0,
        }
    }

    /// Sends `text`: the command with words after it.
    #[must_use]
    pub fn saying(mut self, text: String) -> Self {
        self.text = Some(text);
        self
    }

    /// Not before `at`, on the interface's clock: a server that waits after a change.
    #[must_use]
    pub const fn from(mut self, at: f64) -> Self {
        self.from = at;
        self
    }

    /// The ask, and which of its commands.
    #[must_use]
    pub const fn key(&self) -> Key {
        (self.ask, self.which)
    }
}

/// An ask, and which of its commands.
pub type Key = (&'static ServerAsk, usize);

/// What is known of one ask this login.
#[derive(Debug, Clone)]
struct Note {
    key: Key,
    sent: Option<f64>,
    read: Option<f64>,
    /// Why the last ask of it read nothing.
    failed: Option<String>,
}

/// How a reading stands.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Reading<'a> {
    /// Never asked for.
    None,
    /// Asked for and not here yet.
    Reading,
    /// Read at this time, on the interface's clock.
    At(f64),
    /// The last ask read nothing, and why.
    Failed(&'a str),
}

/// The window's asks.
#[derive(Debug, Default)]
pub struct Asks {
    wanted: VecDeque<Want>,
    /// The one out.
    out: Option<Key>,
    /// When the last command went to the server, the window's or the player's.
    last: Option<f64>,
    notes: Vec<Note>,
}

impl Asks {
    fn note(&self, key: Key) -> Option<&Note> {
        self.notes.iter().find(|n| n.key == key)
    }

    fn note_mut(&mut self, key: Key) -> &mut Note {
        let at = self.notes.iter().position(|n| n.key == key);
        let at = at.unwrap_or_else(|| {
            self.notes.push(Note {
                key,
                sent: None,
                read: None,
                failed: None,
            });
            self.notes.len() - 1
        });
        &mut self.notes[at]
    }

    /// Asks for `want` at `now`, unless it is out or wanted already or its ask is resting.
    pub fn want(&mut self, want: Want, now: f64) {
        if !self.reading(want.key()) && self.wait(want.key(), now) <= 0.0 {
            self.wanted.push_back(want);
        }
    }

    /// Asks for `want` in place of what else its ask has waiting: one of several chosen.
    pub fn want_instead(&mut self, want: Want, now: f64) {
        self.wanted.retain(|w| w.ask != want.ask);
        self.want(want, now);
    }

    /// Asks for `want` again after a change at `now`: as soon as its ask has rested, and once
    /// however many lines tell of the change. One that is out may have missed it.
    pub fn after_change(&mut self, want: Want, now: f64) {
        if !self.wanted.iter().any(|w| w.key() == want.key()) {
            let from = now + self.wait(want.key(), now).max(SETTLE);
            self.wanted.push_back(want.from(from));
        }
    }

    /// Whether `key` is out or waiting to go.
    #[must_use]
    pub fn reading(&self, key: Key) -> bool {
        self.out == Some(key) || self.wanted.iter().any(|w| w.key() == key)
    }

    /// Whether anything is out or waiting to go, and what it reads.
    #[must_use]
    pub fn busy(&self) -> Option<&'static str> {
        let next = self.wanted.front().map(Want::key);
        self.out.or(next).map(|(ask, _)| ask.reads)
    }

    /// The seconds until `key` may be asked again at `now`.
    #[must_use]
    pub fn wait(&self, key: Key, now: f64) -> f64 {
        let sent = self.note(key).and_then(|n| n.sent);
        sent.map_or(0.0, |t| (t + key.0.rest - now).max(0.0))
    }

    /// When `key` was last read, on the interface's clock.
    #[must_use]
    pub fn read_at(&self, key: Key) -> Option<f64> {
        self.note(key).and_then(|n| n.read)
    }

    /// How the reading of `key` stands: a failed ask says so over an older reading.
    #[must_use]
    pub fn state(&self, key: Key) -> Reading<'_> {
        if self.reading(key) {
            return Reading::Reading;
        }
        match self.note(key) {
            Some(Note {
                failed: Some(why), ..
            }) => Reading::Failed(why),
            Some(Note { read: Some(at), .. }) => Reading::At(*at),
            _ => Reading::None,
        }
    }

    /// The next to send at `now`, `gap` seconds after the last command, while none is `open`.
    pub(super) fn next(&mut self, now: f64, gap: f64, open: bool) -> Option<(Ask, String)> {
        if open || self.last.is_some_and(|t| now - t < gap) {
            return None;
        }
        let at = self.wanted.iter().position(|w| now >= w.from)?;
        let want = self.wanted.remove(at)?;
        let text = want
            .text
            .unwrap_or_else(|| want.ask.command(want.which).to_owned());
        Some((Ask::Server(want.ask, want.which), text))
    }

    /// `ask` went to the server at `now`.
    pub fn sent(&mut self, ask: Ask, now: f64) {
        self.last = Some(now);
        if let Ask::Server(ask, which) = ask {
            self.out = Some((ask, which));
            self.wanted.retain(|w| w.key() != (ask, which));
            self.note_mut((ask, which)).sent = Some(now);
        }
    }

    /// A command of the player's went to the server at `now`.
    pub(super) fn typed(&mut self, now: f64) {
        self.last = Some(now);
    }

    /// The ask of `key` ended at `now`: read, or why not.
    pub(super) fn ended(&mut self, key: Key, read: Result<(), String>, now: f64) {
        self.out = self.out.filter(|o| *o != key);
        let note = self.note_mut(key);
        if read.is_ok() {
            note.read = Some(now);
        }
        note.failed = read.err();
    }
}
