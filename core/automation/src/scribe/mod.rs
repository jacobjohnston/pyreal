//! Level VIII spell scrolls (Inscriptions) made from quills, inks and glyphs, as the player's
//! `scroll-scribe` script makes them. Every scroll takes three combines: a Quill on a Mana Scarab
//! makes the Infused Quill, the Infused Quill on an Ink makes a quill for one kind of spell, and
//! that quill on a Glyph makes the scroll, which is read to learn the spell.
//!
//! This is crafting, not an automation feature: nothing happens until it is asked, and the host
//! runs a [`Job`] while the other automation is paused. The recipes are keyed by weenie class,
//! and a server that changed one shows it as a step that doesn't make what it should, where the
//! job stops.

mod data;
mod icons;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, VecDeque};
use std::sync::LazyLock;
use std::time::Duration;

/// How long a combine has to make its item once the server answered it.
pub const STEP_WAIT: Duration = Duration::from_secs(6);
/// How long a read scroll has to teach its spell.
pub const READ_WAIT: Duration = Duration::from_secs(8);
/// How long leaving combat mode may take.
const PEACE_WAIT: Duration = Duration::from_secs(10);
/// How long a combine may go unanswered.
const ANSWER_WAIT: Duration = Duration::from_secs(20);

/// One level VIII scroll and what it is made of, each by weenie class.
#[derive(Debug, PartialEq, Eq)]
pub struct Recipe {
    /// The scroll's name without "Inscription of ".
    pub name: &'static str,
    pub scroll: u32,
    pub glyph: u32,
    /// The spell quill.
    pub quill: u32,
    pub ink: u32,
    pub infused: u32,
    /// The Quill the Infused Quill is made from.
    pub base: u32,
    /// The spells the scroll teaches: knowing any one is knowing it.
    pub spells: &'static [u32],
}

/// The Mana Scarab's weenie class: the scarab a quill is infused on.
pub const SCARAB: u32 = data::SCARAB;

static RECIPES: LazyLock<Vec<Recipe>> = LazyLock::new(|| {
    data::SCROLLS
        .iter()
        .filter_map(|(quill, glyph, scroll, spells)| {
            let (infused, ink, _) = *data::INKS.iter().find(|r| r.2 == *quill)?;
            let (base, _) = *data::INFUSE.iter().find(|r| r.1 == infused)?;
            Some(Recipe {
                name: name_of(*scroll).trim_start_matches("Inscription of "),
                scroll: *scroll,
                glyph: *glyph,
                quill: *quill,
                ink,
                infused,
                base,
                spells,
            })
        })
        .collect()
});

/// Every level VIII scroll that can be made.
#[must_use]
pub fn recipes() -> &'static [Recipe] {
    &RECIPES
}

/// The name of the recipes' item of this weenie class.
#[must_use]
pub fn name_of(class: u32) -> &'static str {
    data::NAMES
        .binary_search_by_key(&class, |r| r.0)
        .map_or("?", |i| data::NAMES[i].1)
}

/// The picture of the recipes' item of this weenie class: its icon, underlay and overlay.
#[must_use]
pub fn icon_of(class: u32) -> Option<(u32, Option<u32>, Option<u32>)> {
    let i = icons::ICONS.binary_search_by_key(&class, |r| r.0).ok()?;
    let (_, icon, under, over) = icons::ICONS[i];
    let some = |v: u32| (v != 0).then_some(v);
    Some((icon, some(under), some(over)))
}

/// The recipes' class for an item: its own, else the one its name has.
fn class_of(class: u32, name: &str) -> Option<u32> {
    if data::NAMES.binary_search_by_key(&class, |r| r.0).is_ok() {
        Some(class)
    } else {
        data::NAMES.iter().find(|r| r.1 == name).map(|r| r.0)
    }
}

/// What is carried that the recipes use.
#[derive(Debug, Clone, Default)]
pub struct Pack {
    /// By class: each item's id and stack.
    items: BTreeMap<u32, Vec<(u32, u32)>>,
}

impl Pack {
    /// From the carried, unworn items: each one's id, weenie class, name and stack.
    pub fn of<'a>(carried: impl IntoIterator<Item = (u32, u32, &'a str, u32)>) -> Self {
        let mut items: BTreeMap<u32, Vec<(u32, u32)>> = BTreeMap::new();
        for (id, class, name, stack) in carried {
            if let Some(c) = class_of(class, name) {
                items.entry(c).or_default().push((id, stack.max(1)));
            }
        }
        Self { items }
    }

    /// How many of `class` are carried, stacks added up.
    #[must_use]
    pub fn count(&self, class: u32) -> u32 {
        self.items
            .get(&class)
            .map_or(0, |v| v.iter().map(|i| i.1).sum())
    }

    fn first(&self, class: u32) -> Option<u32> {
        self.items.get(&class)?.first().map(|i| i.0)
    }
}

/// One combine: `from` used on `onto` makes `makes`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Combine {
    pub from: u32,
    pub onto: u32,
    pub makes: u32,
}

/// How many of this scroll what is carried makes, the other scrolls aside.
#[must_use]
pub fn can_make(r: &Recipe, pack: &Pack) -> u32 {
    let infused = pack.count(r.infused) + pack.count(r.base).min(pack.count(data::SCARAB));
    let quills = pack.count(r.quill) + infused.min(pack.count(r.ink));
    quills.min(pack.count(r.glyph))
}

/// The combines that make it from what is carried.
#[must_use]
pub fn steps(r: &Recipe, pack: &Pack) -> Vec<Combine> {
    let last = Combine {
        from: r.quill,
        onto: r.glyph,
        makes: r.scroll,
    };
    if pack.count(r.quill) > 0 {
        return vec![last];
    }
    let mut out = Vec::new();
    if pack.count(r.infused) == 0 {
        out.push(Combine {
            from: r.base,
            onto: data::SCARAB,
            makes: r.infused,
        });
    }
    out.push(Combine {
        from: r.infused,
        onto: r.ink,
        makes: r.quill,
    });
    out.push(last);
    out
}

/// The pieces one more would need: the glyph, then the shortest way to the quill.
#[must_use]
pub fn missing(r: &Recipe, pack: &Pack) -> Vec<u32> {
    let mut out = Vec::new();
    if pack.count(r.glyph) == 0 {
        out.push(r.glyph);
    }
    if pack.count(r.quill) == 0 {
        if pack.count(r.ink) == 0 {
            out.push(r.ink);
        }
        if pack.count(r.infused) == 0 && pack.count(r.base).min(pack.count(data::SCARAB)) == 0 {
            if pack.count(r.base) == 0 {
                out.push(r.base);
            }
            if pack.count(data::SCARAB) == 0 {
                out.push(data::SCARAB);
            }
        }
    }
    out
}

/// A group of what is carried: its title and whether a class is of it.
type Group = (&'static str, fn(u32) -> bool);

/// A scroll that can be made, or that is carried.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Row {
    pub recipe: &'static Recipe,
    pub count: u32,
    pub known: bool,
}

/// What is carried, as the script's window shows it.
#[derive(Debug, Clone, Default)]
pub struct Lists {
    /// What can be made, the spells not known first.
    pub make: Vec<Row>,
    /// The scrolls carried, the spells not known first.
    pub read: Vec<Row>,
    /// The spells not known and not yet to be made, with the pieces missing, fewest first.
    pub missing: Vec<(&'static Recipe, Vec<u32>)>,
    /// What is carried, by group: each item's name and count.
    pub carried: Vec<(&'static str, Vec<(&'static str, u32)>)>,
}

impl Lists {
    #[must_use]
    pub fn of(pack: &Pack, knows: &dyn Fn(u32) -> bool) -> Self {
        let mut l = Self::default();
        for recipe in recipes() {
            let known = known(recipe, knows);
            let makes = can_make(recipe, pack);
            if makes > 0 {
                l.make.push(Row {
                    recipe,
                    count: makes,
                    known,
                });
            }
            let held = pack.count(recipe.scroll);
            if held > 0 {
                l.read.push(Row {
                    recipe,
                    count: held,
                    known,
                });
            }
            if makes == 0 && !known {
                l.missing.push((recipe, missing(recipe, pack)));
            }
        }
        l.make.sort_by_key(|r| (r.known, r.recipe.name));
        l.read.sort_by_key(|r| (r.known, r.recipe.name));
        l.missing.sort_by_key(|(r, m)| (m.len(), r.name));
        let groups: [Group; 7] = [
            ("Mana Scarabs", |c| c == data::SCARAB),
            ("Quills", |c| data::INFUSE.iter().any(|r| r.0 == c)),
            ("Infused quills", |c| data::INFUSE.iter().any(|r| r.1 == c)),
            ("Spell quills", |c| data::INKS.iter().any(|r| r.2 == c)),
            ("Inks", |c| data::INKS.iter().any(|r| r.1 == c)),
            ("Glyphs", |c| name_of(c).starts_with("Glyph of ")),
            ("Scrolls", |c| name_of(c).starts_with("Inscription of ")),
        ];
        for (title, is) in groups {
            let mut rows: Vec<(&'static str, u32)> = pack
                .items
                .keys()
                .filter(|c| is(**c))
                .map(|c| (name_of(*c), pack.count(*c)))
                .collect();
            rows.sort_unstable();
            if !rows.is_empty() {
                l.carried.push((title, rows));
            }
        }
        l
    }

    /// One of each spell not known that can be made and has no scroll carried yet.
    #[must_use]
    pub fn unknown_makeable(&self, pack: &Pack) -> Vec<&'static Recipe> {
        self.make
            .iter()
            .filter(|r| !r.known && pack.count(r.recipe.scroll) == 0)
            .map(|r| r.recipe)
            .collect()
    }

    /// The carried scrolls whose spells are not known.
    #[must_use]
    pub fn unknown_scrolls(&self) -> Vec<&'static Recipe> {
        self.read
            .iter()
            .filter(|r| !r.known)
            .map(|r| r.recipe)
            .collect()
    }
}

/// Whether the scroll's spell is known.
#[must_use]
pub fn known(r: &Recipe, knows: &dyn Fn(u32) -> bool) -> bool {
    r.spells.iter().any(|s| knows(*s))
}

/// The one scroll among `among` that `words` name: its whole name, or a part only one has.
///
/// # Errors
/// None has it, or several do (the sentence names some).
pub fn find(
    words: &str,
    among: impl Iterator<Item = &'static Recipe>,
) -> Result<&'static Recipe, String> {
    let want = words.trim().to_lowercase();
    let mut part = Vec::new();
    for r in among {
        let name = r.name.to_lowercase();
        if name == want {
            return Ok(r);
        }
        if name.contains(&want) {
            part.push(r);
        }
    }
    match part.as_slice() {
        [one] => Ok(one),
        [] => Err(format!("No scroll there is named {}.", words.trim())),
        many => {
            let some: Vec<&str> = many.iter().take(6).map(|r| r.name).collect();
            Err(format!(
                "{} scrolls match: {}{}. Type more of the name.",
                many.len(),
                some.join(", "),
                if many.len() > some.len() { ", ..." } else { "" }
            ))
        }
    }
}

/// What a job was asked to do.
#[derive(Debug, Clone)]
pub enum Task {
    /// Make one of each, reading each afterwards when asked and its spell is not known.
    Make {
        recipes: Vec<&'static Recipe>,
        read_after: bool,
    },
    /// Read one scroll of each.
    Read(Vec<&'static Recipe>),
}

/// Something for the host to send.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Do {
    /// Leave combat mode.
    Peace,
    /// Use `item` on `target`.
    UseOn { item: u32, target: u32 },
    /// Read (use) a scroll.
    Read(u32),
}

/// What a job sees at one moment.
pub struct Look<'a> {
    pub now: Duration,
    pub pack: &'a Pack,
    /// The character is out of combat mode.
    pub peace: bool,
    pub knows: &'a dyn Fn(u32) -> bool,
}

impl std::fmt::Debug for Look<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Look")
            .field("now", &self.now)
            .field("pack", &self.pack)
            .field("peace", &self.peace)
            .finish_non_exhaustive()
    }
}

#[derive(Debug)]
enum State {
    Peace {
        until: Option<Duration>,
    },
    /// Take the next scroll of the list.
    Next,
    /// Send the front combine.
    Combine {
        recipe: &'static Recipe,
        steps: VecDeque<Combine>,
        total: usize,
    },
    /// A combine was sent: wait for what it makes.
    Made {
        recipe: &'static Recipe,
        steps: VecDeque<Combine>,
        total: usize,
        sent: Combine,
        before: u32,
        until: Duration,
    },
    Read {
        recipe: &'static Recipe,
    },
    Reading {
        recipe: &'static Recipe,
        until: Duration,
    },
    Done,
}

/// One request being carried out, a step at a time. It stops at the first thing that does not go
/// as it should.
#[derive(Debug)]
pub struct Job {
    queue: VecDeque<&'static Recipe>,
    reading_only: bool,
    read_after: bool,
    state: State,
    /// The answer to the last thing sent, not yet looked at.
    answer: Option<Result<(), String>>,
    stop_asked: bool,
    made: u32,
    learned: u32,
    skipped: u32,
    line: String,
    outcome: Option<String>,
}

impl Job {
    #[must_use]
    pub fn new(task: Task) -> Self {
        let (queue, reading_only, read_after) = match task {
            Task::Make {
                recipes,
                read_after,
            } => (recipes, false, read_after),
            Task::Read(recipes) => (recipes, true, true),
        };
        Self {
            queue: queue.into(),
            reading_only,
            read_after,
            state: State::Peace { until: None },
            answer: None,
            stop_asked: false,
            made: 0,
            learned: 0,
            skipped: 0,
            line: "Starting".to_owned(),
            outcome: None,
        }
    }

    /// Stop after the step that is running.
    pub fn stop(&mut self) {
        self.stop_asked = true;
    }

    /// The step under way, in words.
    #[must_use]
    pub fn line(&self) -> &str {
        &self.line
    }

    /// Once the job is over: how it went.
    #[must_use]
    pub fn outcome(&self) -> Option<&str> {
        self.outcome.as_deref()
    }

    /// The server's answer to the last thing sent.
    pub fn answered(&mut self, answer: Result<(), String>) {
        self.answer = Some(answer);
    }

    /// End the job now, for `why`.
    pub fn abort(&mut self, why: &str) {
        if self.outcome.is_none() {
            self.finish(Some(why.to_owned()));
        }
    }

    fn finish(&mut self, fail: Option<String>) {
        let stopped = fail.map_or_else(String::new, |w| format!(". Stopped: {w}"));
        self.outcome = Some(if self.reading_only {
            format!("Learned {} spell(s){stopped}.", self.learned)
        } else {
            let learned = if self.read_after {
                format!(", learned {}", self.learned)
            } else {
                String::new()
            };
            let skipped = if self.skipped > 0 {
                format!(", {} skipped (out of a piece)", self.skipped)
            } else {
                String::new()
            };
            format!("Made {} scroll(s){learned}{skipped}{stopped}.", self.made)
        });
        self.state = State::Done;
    }

    /// Carry on: the next thing to send, if it is time for one.
    pub fn step(&mut self, look: &Look<'_>) -> Option<Do> {
        // Several states may pass at once; each turn either sends, waits or moves on.
        loop {
            match std::mem::replace(&mut self.state, State::Done) {
                State::Done => return None,
                State::Peace { until } => {
                    if look.peace {
                        self.answer = None;
                        self.state = State::Next;
                        continue;
                    }
                    if let Some(Err(e)) = self.answer.take() {
                        self.finish(Some(format!("couldn't leave combat mode: {e}")));
                    } else if until.is_none() {
                        self.line = "Leaving combat mode".to_owned();
                        self.state = State::Peace {
                            until: Some(look.now + PEACE_WAIT),
                        };
                        return Some(Do::Peace);
                    } else if until.is_some_and(|t| look.now >= t) {
                        self.finish(Some("couldn't leave combat mode".to_owned()));
                    } else {
                        self.state = State::Peace { until };
                    }
                    return None;
                }
                State::Next => {
                    if self.stop_asked && !self.queue.is_empty() {
                        self.finish(Some("stopped".to_owned()));
                        return None;
                    }
                    let Some(recipe) = self.queue.pop_front() else {
                        self.finish(None);
                        return None;
                    };
                    if self.reading_only {
                        self.state = State::Read { recipe };
                    } else if can_make(recipe, look.pack) == 0 {
                        // An earlier scroll used the last of a piece it needs.
                        self.skipped += 1;
                        self.state = State::Next;
                    } else {
                        let steps: VecDeque<Combine> = steps(recipe, look.pack).into();
                        let total = steps.len();
                        self.state = State::Combine {
                            recipe,
                            steps,
                            total,
                        };
                    }
                }
                State::Combine {
                    recipe,
                    mut steps,
                    total,
                } => {
                    if self.stop_asked {
                        self.finish(Some("stopped".to_owned()));
                        return None;
                    }
                    let Some(c) = steps.pop_front() else {
                        self.made += 1;
                        self.state = if self.read_after && !known(recipe, look.knows) {
                            State::Read { recipe }
                        } else {
                            State::Next
                        };
                        continue;
                    };
                    let (from, onto) = (look.pack.first(c.from), look.pack.first(c.onto));
                    let (Some(item), Some(target)) = (from, onto) else {
                        let gone = if from.is_none() { c.from } else { c.onto };
                        self.finish(Some(format!("no {} left", name_of(gone))));
                        return None;
                    };
                    self.line = format!(
                        "{}: step {} of {total}, the {} on the {}",
                        recipe.name,
                        total - steps.len(),
                        name_of(c.from),
                        name_of(c.onto)
                    );
                    self.answer = None;
                    self.state = State::Made {
                        recipe,
                        steps,
                        total,
                        sent: c,
                        before: look.pack.count(c.makes),
                        until: look.now + ANSWER_WAIT,
                    };
                    return Some(Do::UseOn { item, target });
                }
                State::Made {
                    recipe,
                    steps,
                    total,
                    sent,
                    before,
                    mut until,
                } => {
                    let answer = self.answer.take();
                    // Made is made, whatever the answer said.
                    if look.pack.count(sent.makes) > before {
                        self.state = State::Combine {
                            recipe,
                            steps,
                            total,
                        };
                        continue;
                    }
                    match answer {
                        Some(Err(e)) => {
                            self.finish(Some(format!(
                                "{} on {}: {e}",
                                name_of(sent.from),
                                name_of(sent.onto)
                            )));
                            return None;
                        }
                        Some(Ok(())) => until = look.now + STEP_WAIT,
                        None => {}
                    }
                    if look.now >= until {
                        self.finish(Some(format!(
                            "the {} on the {} didn't make a {} (see chat)",
                            name_of(sent.from),
                            name_of(sent.onto),
                            name_of(sent.makes)
                        )));
                        return None;
                    }
                    self.state = State::Made {
                        recipe,
                        steps,
                        total,
                        sent,
                        before,
                        until,
                    };
                    return None;
                }
                State::Read { recipe } => {
                    let Some(scroll) = look.pack.first(recipe.scroll) else {
                        self.finish(Some(format!("no {} in your packs", name_of(recipe.scroll))));
                        return None;
                    };
                    // Already known: nothing to read, and nothing learned.
                    if known(recipe, look.knows) {
                        self.state = State::Next;
                        continue;
                    }
                    self.line = format!("Reading {}", name_of(recipe.scroll));
                    self.answer = None;
                    self.state = State::Reading {
                        recipe,
                        until: look.now + READ_WAIT,
                    };
                    return Some(Do::Read(scroll));
                }
                State::Reading { recipe, until } => {
                    if known(recipe, look.knows) {
                        self.learned += 1;
                        self.state = State::Next;
                        continue;
                    }
                    if let Some(Err(e)) = self.answer.take() {
                        self.finish(Some(format!("reading it: {e}")));
                    } else if look.now >= until {
                        self.finish(Some(format!(
                            "the {} didn't teach its spell. The chat may say why.",
                            name_of(recipe.scroll)
                        )));
                    } else {
                        self.state = State::Reading { recipe, until };
                    }
                    return None;
                }
            }
        }
    }
}
