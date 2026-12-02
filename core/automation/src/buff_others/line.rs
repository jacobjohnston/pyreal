//! The line of players waiting for buffs and the rules that keep it fair: one request per player
//! in a while, a longest line, an ignore list, friends first, and who may be served by player
//! killer status and level.

use std::collections::{BTreeMap, VecDeque};
use std::time::Duration;

/// Which players are served by their player killer status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PkRule {
    #[default]
    Everyone,
    /// Only players who are not player killers.
    NonPkOnly,
    /// Only player killers.
    PkOnly,
}

impl PkRule {
    /// Its name in the settings file and the window.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Everyone => "everyone",
            Self::NonPkOnly => "non-pk",
            Self::PkOnly => "pk",
        }
    }

    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_lowercase().as_str() {
            "everyone" | "any" | "all" => Some(Self::Everyone),
            "non-pk" | "nonpk" | "npk" => Some(Self::NonPkOnly),
            "pk" | "pk-only" => Some(Self::PkOnly),
            _ => None,
        }
    }

    /// Whether a player whose status is `pk` is served; one not known yet is.
    #[must_use]
    pub fn serves(self, pk: Option<bool>) -> bool {
        match (self, pk) {
            (Self::Everyone, _) | (_, None) => true,
            (Self::NonPkOnly, Some(p)) => !p,
            (Self::PkOnly, Some(p)) => p,
        }
    }
}

/// The fair-turn rules.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rules {
    /// One request per player in this long, counted from when their buffs began.
    pub cooldown: Duration,
    /// The most players waiting at once.
    pub line_max: usize,
    /// Players never answered, by name.
    pub ignore: Vec<String>,
    /// Friends go ahead of players who are not.
    pub friends_first: bool,
    pub pk: PkRule,
    /// The lowest level served; 0 for any.
    pub min_level: u32,
    /// The highest level served; none for any.
    pub max_level: Option<u32>,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            cooldown: Duration::from_secs(600),
            line_max: 8,
            ignore: Vec::new(),
            friends_first: false,
            pk: PkRule::Everyone,
            min_level: 0,
            max_level: None,
        }
    }
}

impl Rules {
    /// Whether `name` is ignored.
    #[must_use]
    pub fn ignores(&self, name: &str) -> bool {
        self.ignore.iter().any(|n| {
            n.trim()
                .eq_ignore_ascii_case(name.trim().trim_start_matches('+'))
        })
    }

    /// Why a player of `level` is not served, if they are not; a level not known yet passes.
    #[must_use]
    pub fn level_refusal(&self, level: Option<u32>) -> Option<String> {
        let l = level?;
        if self.min_level > 0 && l < self.min_level {
            return Some(format!(
                "I buff players of level {} and up.",
                self.min_level
            ));
        }
        match self.max_level {
            Some(m) if l > m => Some(format!("I buff players up to level {m}.")),
            _ => None,
        }
    }

    /// Why a player of player killer status `pk` is not served, if they are not.
    #[must_use]
    pub fn pk_refusal(&self, pk: Option<bool>) -> Option<String> {
        if self.pk.serves(pk) {
            return None;
        }
        Some(match self.pk {
            PkRule::NonPkOnly => "I buff only players who are not player killers.".to_owned(),
            _ => "I buff only player killers.".to_owned(),
        })
    }
}

/// One player waiting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    /// Their character, when the tell or the world named it.
    pub id: Option<u32>,
    /// The profile, as the bot keeps its name.
    pub profile: String,
    /// When they asked.
    pub at: Duration,
    pub friend: bool,
}

impl Entry {
    #[must_use]
    pub fn key(&self) -> String {
        key(&self.name)
    }
}

/// A player's name as the line keys it.
#[must_use]
pub fn key(name: &str) -> String {
    name.trim().trim_start_matches('+').to_lowercase()
}

/// What became of a request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Joined {
    /// In line at this place (1 is next).
    At(usize),
    /// Already waiting, at this place.
    Already(usize),
    /// Their buffs are being cast now.
    BeingServed,
    /// They asked too soon after their last buffs: they can ask again in this long.
    TooSoon(Duration),
    /// The line is full.
    Full,
}

/// The line and what it remembers of each player.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Line {
    pub waiting: VecDeque<Entry>,
    /// The player being served, by key.
    pub serving: Option<String>,
    /// When each player's last buffs began, by key.
    pub served_at: BTreeMap<String, Duration>,
}

impl Line {
    /// The place of `name` in the line, 1 for the next.
    #[must_use]
    pub fn place_of(&self, name: &str) -> Option<usize> {
        let k = key(name);
        self.waiting
            .iter()
            .position(|e| e.key() == k)
            .map(|i| i + 1)
    }

    /// How long `name` must wait to ask again under `rules`, if at all.
    #[must_use]
    pub fn cooling(&self, name: &str, rules: &Rules, now: Duration) -> Option<Duration> {
        let at = self.served_at.get(&key(name))?;
        let gone = now.saturating_sub(*at);
        (gone < rules.cooldown).then(|| rules.cooldown - gone)
    }

    /// Add `entry` under `rules`: a friend goes behind the friends already waiting and ahead of
    /// everyone else when friends come first.
    pub fn join(&mut self, entry: Entry, rules: &Rules, now: Duration) -> Joined {
        let k = entry.key();
        if self.serving.as_deref() == Some(k.as_str()) {
            return Joined::BeingServed;
        }
        if let Some(p) = self.place_of(&entry.name) {
            return Joined::Already(p);
        }
        if let Some(wait) = self.cooling(&entry.name, rules, now) {
            return Joined::TooSoon(wait);
        }
        if self.waiting.len() >= rules.line_max {
            return Joined::Full;
        }
        let at = if rules.friends_first && entry.friend {
            self.waiting
                .iter()
                .position(|e| !e.friend)
                .unwrap_or(self.waiting.len())
        } else {
            self.waiting.len()
        };
        self.waiting.insert(at, entry);
        Joined::At(at + 1)
    }

    /// Take `name` out of the line; whether they were in it.
    pub fn leave(&mut self, name: &str) -> bool {
        let k = key(name);
        let before = self.waiting.len();
        self.waiting.retain(|e| e.key() != k);
        self.waiting.len() != before
    }

    /// The next player, now being served from `now`.
    pub fn next(&mut self, now: Duration) -> Option<Entry> {
        let e = self.waiting.pop_front()?;
        self.serving = Some(e.key());
        self.served_at.insert(e.key(), now);
        Some(e)
    }

    /// Put `e` back at the front: their turn waits (the bot died, or went to restock).
    pub fn put_back(&mut self, e: Entry) {
        if self.serving.as_deref() == Some(e.key().as_str()) {
            self.serving = None;
        }
        self.served_at.remove(&e.key());
        self.waiting.push_front(e);
    }

    /// The player being served is done.
    pub fn done(&mut self) {
        self.serving = None;
    }

    /// Forget cooldowns older than `rules` keeps, so the map stays small.
    pub fn tidy(&mut self, rules: &Rules, now: Duration) {
        self.served_at
            .retain(|_, at| now.saturating_sub(*at) < rules.cooldown);
    }
}
