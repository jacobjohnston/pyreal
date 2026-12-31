//! The sorting loop, one step a tick: one move at a time, each waited on until the server answers
//! it (the item lands, it is refused, or the time is up), then a gap.
//!
//! Auto-sort keeps the packs tidy: new items go to their packs once they have settled, misplaced
//! ones to theirs, then stacks are joined and items put in order. A sort asked for goes as fast as
//! the server answers. Nothing is sent while the [`Gate`] says why not. An item that fails is left
//! alone for a minute, and failures in a row hold each next move off longer.

use std::collections::BTreeSet;
use std::sync::Arc;

use super::data::SortData;
use super::fix;
use super::gate::{Bot, Gate, GateInputs};
use super::handy::Handy;
use super::jobs::{wanted, JobAnswers, JobKind, JobPlan};
use super::moves::{backoff_ms, InFlight, Observed, Outcome, BLOCK_MS};
use super::packs::Packs;
use super::plan::{route, MadeMove, MoveKind, Options, Pass, Planner, Scope, SortMove, Staying};
use super::touch::{Touch, TouchWatch};

/// Between two moves of a sort asked for.
pub const JOB_GAP_MS: i64 = 100;
/// How often a paused or idle sorter looks again.
pub const POLL_MS: i64 = 250;
/// How often the packs are read while nothing moves.
pub const VIEW_MS: i64 = 1000;
/// The most lines the activity list keeps.
pub const FEED_MAX: usize = 12;
/// A move landing this long after the last starts a new sort for Put back.
pub const RUN_GAP_MS: i64 = 60_000;
/// How long, and how many, moves are kept for Put back.
pub const HISTORY_KEEP_MS: i64 = 30 * 60_000;
pub const HISTORY_MAX: usize = 250;
/// How long an item sent from the window waits for the way to clear.
pub const SEND_WAIT_MS: i64 = 30_000;
/// How long the packs must read the same before rules are tied to them.
pub const FIX_SETTLE_MS: i64 = 3000;

/// What the sorter needs from the game.
pub trait SortWorld {
    /// The packs now, or `None` while they can't be read.
    fn packs(&mut self) -> Option<Packs>;
    /// What the gate looks at.
    fn gate(&mut self, now: i64) -> GateInputs;
    /// Sends the move; `false` when it could not be sent.
    fn send(&mut self, mv: &SortMove) -> bool;
    /// The moved item now, and whether the server refused its move.
    fn observe(&mut self, mv: &SortMove) -> Observed;
    /// Which carried items each job picks.
    fn ask_jobs(&mut self, packs: &Packs, wanted: &[JobKind], mule: &str, now: i64) -> JobAnswers;
}

/// One line of the window's activity list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedLine {
    pub text: String,
    /// The item it is about, or 0.
    pub item: u32,
    /// The time of day it happened ("14:05").
    pub time: Arc<str>,
}

/// What the sorter is doing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Starting,
    Off,
    Watching,
    Sorting,
    Unpacking,
    PuttingBack,
    WaitingForPacks,
    ReadingPacks,
    Paused(&'static str),
}

impl std::fmt::Display for Status {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Starting => "starting",
            Self::Off => "off",
            Self::Watching => "watching",
            Self::Sorting => "sorting",
            Self::Unpacking => "unpacking",
            Self::PuttingBack => "putting back",
            Self::WaitingForPacks => "waiting for the inventory",
            Self::ReadingPacks => "reading your packs",
            Self::Paused(why) => return write!(f, "paused: {why}"),
        })
    }
}

/// An item the player sent to a pack from the window, waiting for the way to clear.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Send {
    item: u32,
    /// The pack's object id.
    dest: u32,
    until: i64,
}

/// What the host does after a tick.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// The character's data changed: write its file, keeping the old one beside it for `backup`.
    Save { backup: bool },
    /// A chat line.
    Say(String),
}

/// The sorter for one character.
#[derive(Debug, Clone, Default)]
pub struct Sorter {
    pub data: SortData,
    pub planner: Planner,
    pub touch: TouchWatch,
    pub status: Status,
    /// The time of day the activity list writes ("14:05"), as the host last said.
    pub time: Arc<str>,
    /// The packs as last read.
    pub packs: Option<Arc<Packs>>,
    /// The carried packs' jobs, as last answered.
    pub jobs: Option<JobPlan>,
    /// What RynthAi was doing at the last gate read.
    pub bot: Option<Bot>,
    /// The activity list, newest first.
    pub feed: Vec<FeedLine>,
    pub moved: usize,
    pub failed: usize,
    /// What the host has yet to do.
    pub events: Vec<Event>,
    gate: Gate,
    now: i64,
    job: Option<Scope>,
    in_flight: Option<InFlight>,
    /// The move that is out is one the player sent from the window.
    sent_out: bool,
    send: Option<Send>,
    next_step: i64,
    next_view: i64,
    failures: u32,
    history: Vec<MadeMove>,
    put_back: (usize, usize),
    /// The pack whose items are being put in order, and how many so far: one line counts them up.
    ordered: Option<(usize, usize)>,
    no_fit_said: BTreeSet<u32>,
    /// The slots the pack fix saw, and since when.
    layout: Option<(Vec<super::packs::SortSlot>, i64)>,
}

impl Sorter {
    #[must_use]
    pub fn new(data: SortData) -> Self {
        Self {
            data,
            ..Self::default()
        }
    }

    /// The time of the last tick.
    #[must_use]
    pub const fn now(&self) -> i64 {
        self.now
    }

    /// The sort asked for, while it runs.
    #[must_use]
    pub const fn job(&self) -> Option<Scope> {
        self.job
    }

    #[must_use]
    pub fn hold_ms(&self) -> i64 {
        i64::from(self.data.settings.hold_mins) * 60_000
    }

    /// Whether the player used the item lately enough for it to be left alone.
    #[must_use]
    pub fn held(&self, id: u32) -> bool {
        self.touch.held(id, self.now, self.hold_ms()).is_some()
    }

    /// The item being moved now, or 0.
    #[must_use]
    pub fn moving(&self) -> u32 {
        self.in_flight.as_ref().map_or(0, |f| f.mv.item.id)
    }

    /// An item the player sent has not gone yet.
    #[must_use]
    pub const fn sending(&self) -> bool {
        self.send.is_some()
    }

    /// How many items Put back would try to move.
    #[must_use]
    pub fn put_back_count(&self) -> usize {
        self.history.len()
    }

    /// A move is out, or a sort is under way.
    #[must_use]
    pub fn busy(&self) -> bool {
        self.job.is_some()
            || self.in_flight.is_some()
            || self.status == Status::Sorting
            || self.send.is_some()
    }

    /// What the planner may do, by the settings.
    #[must_use]
    pub fn options(&self) -> Options<'_> {
        options(&self.data, self.jobs.as_ref())
    }

    fn save(&mut self) {
        self.events.push(Event::Save { backup: false });
    }

    pub fn set_auto(&mut self, on: bool) {
        if self.data.settings.auto != on {
            self.note(if on { "Auto-sort on" } else { "Auto-sort off" }, 0);
        }
        self.data.settings.auto = on;
        self.save();
    }

    /// Sends the item to the pack with id `dest` once the way is clear, and leaves it alone after.
    /// No rule changes. `false` for no item or no pack.
    pub fn start_send(&mut self, item: u32, dest: u32) -> bool {
        if item == 0 || dest == 0 {
            return false;
        }
        self.send = Some(Send {
            item,
            dest,
            until: self.now + SEND_WAIT_MS,
        });
        self.touch.hold(item, self.now, Touch::Sent);
        self.next_step = self.next_step.min(self.now);
        true
    }

    /// Starts a sort. Emptying and Put back turn Auto-sort off first, or it would undo them;
    /// `false` when there is nothing to put back.
    pub fn start(&mut self, scope: Scope) -> bool {
        match scope {
            Scope::PutBack if self.history.is_empty() => return false,
            Scope::PutBack | Scope::Unpack(_) => {
                self.data.settings.auto = false;
                self.put_back = (0, self.history.len());
                self.save();
            }
            Scope::Main | Scope::All | Scope::Clean => {}
        }
        self.job = Some(scope);
        self.next_step = 0;
        true
    }

    /// Ends a sort under way and forgets an item yet to be sent.
    pub fn stop(&mut self) {
        self.job = None;
        self.send = None;
    }

    /// Adds a line to the activity list.
    pub fn note(&mut self, text: impl Into<String>, item: u32) {
        self.ordered = None;
        self.feed.insert(
            0,
            FeedLine {
                text: text.into(),
                item,
                time: self.time.clone(),
            },
        );
        self.feed.truncate(FEED_MAX);
    }

    /// What a sentence calls pack `number` now.
    #[must_use]
    pub fn label(&self, number: usize) -> String {
        match &self.packs {
            Some(p) => p.label(number),
            None => Packs::default().label(number),
        }
    }

    /// One step.
    pub fn tick(&mut self, world: &mut dyn SortWorld, now: i64) {
        self.now = now;
        if let Some(out) = self.in_flight.take() {
            match out.outcome(&world.observe(&out.mv), now) {
                Outcome::Pending => self.in_flight = Some(out),
                done => self.finish(&out.mv, done, None),
            }
            return;
        }
        if now < self.next_step || self.tick_send(world) {
            return;
        }
        let Some(scope) = self
            .job
            .or_else(|| self.data.settings.auto.then_some(Scope::All))
        else {
            self.status = Status::Off;
            self.bot = None;
            self.refresh(world, Scope::All);
            self.next_step = now + POLL_MS;
            return;
        };
        if !self.clear(world) {
            let shown = match scope {
                Scope::Unpack(_) | Scope::PutBack => Scope::Main,
                s => s,
            };
            self.refresh(world, shown);
            return;
        }
        let Some(packs) = world.packs() else {
            self.status = Status::WaitingForPacks;
            self.next_step = now + VIEW_MS;
            return;
        };
        let packs = self.seen(packs, world);
        self.next_view = now + VIEW_MS;
        if !self.after_read(&packs) {
            // Nothing moves by a number that may name the wrong pack.
            self.status = Status::ReadingPacks;
            self.plan(&packs, Scope::Main, false);
            self.next_step = now + POLL_MS;
            return;
        }
        let moves = match scope {
            Scope::Unpack(which) => self.planner.plan_unpack(&packs, which, now),
            Scope::PutBack => self.planner.plan_put_back(&packs, &self.history, now),
            _ => self.plan(&packs, scope, self.job.is_some()),
        };
        self.note_no_fit(&packs, moves.is_empty() && self.job.is_some());
        let Some(mv) = moves.into_iter().next() else {
            if let Some(job) = self.job.take() {
                self.note_done(job);
                if job == Scope::PutBack {
                    self.history.clear();
                }
            }
            self.status = if self.data.settings.auto {
                Status::Watching
            } else {
                Status::Off
            };
            self.next_step = now + VIEW_MS;
            return;
        };
        self.status = match scope {
            Scope::Unpack(_) => Status::Unpacking,
            Scope::PutBack => Status::PuttingBack,
            _ => Status::Sorting,
        };
        self.go(world, mv);
    }

    fn go(&mut self, world: &mut dyn SortWorld, mv: SortMove) {
        self.touch.own_move(mv.item.id, mv.dest_id, self.now);
        if world.send(&mv) {
            self.in_flight = Some(InFlight {
                mv,
                sent_at: self.now,
            });
        } else {
            self.finish(&mv, Outcome::Refused, Some("the client refused the move"));
        }
    }

    /// Whether the gate lets a move go now; else it says why and looks again soon.
    fn clear(&mut self, world: &mut dyn SortWorld) -> bool {
        let g = world.gate(self.now);
        self.bot = Some(g.bot);
        let why = self
            .gate
            .evaluate(&g, self.data.settings.sort_in_combat, self.now);
        if let Some(why) = why {
            self.status = Status::Paused(why);
            self.next_step = self.now + POLL_MS;
        }
        why.is_none()
    }

    /// The item the player sent from the window, before any sort: one plain move through the same
    /// gate. `true` when it used up this step.
    fn tick_send(&mut self, world: &mut dyn SortWorld) -> bool {
        let Some(send) = self.send else { return false };
        if self.now > send.until {
            self.send = None;
            self.note(
                "A move you asked for was dropped: the way didn't clear in time",
                send.item,
            );
            return false;
        }
        if !self.clear(world) {
            return true;
        }
        let Some(packs) = world.packs() else {
            self.status = Status::WaitingForPacks;
            self.next_step = self.now + POLL_MS;
            return true;
        };
        let packs = self.seen(packs, world);
        self.send = None;
        let Some((from, item)) = packs.find(send.item).filter(|(_, i)| i.sortable()) else {
            self.note(
                "A move you asked for was dropped: the item isn't in your packs now",
                send.item,
            );
            return false;
        };
        let to = packs.number_of(send.dest);
        if to == 0 && send.dest != packs.main.id {
            self.note(
                format!("{}: not moved (that pack isn't carried now)", item.called()),
                item.id,
            );
            return false;
        }
        self.touch.hold(item.id, self.now, Touch::Sent);
        if to == from {
            return false;
        }
        if packs.pack(to).map_or(0, |p| p.items.len()) >= packs.capacity(to) {
            let full = if to == 0 {
                "the main pack".to_owned()
            } else {
                packs.label(to)
            };
            self.note(
                format!("{}: not moved ({full} is full)", item.called()),
                item.id,
            );
            return false;
        }
        self.status = Status::Sorting;
        self.sent_out = true;
        self.go(world, route(&packs, item, from, to, 0, None));
        true
    }

    fn plan(&mut self, packs: &Packs, scope: Scope, force: bool) -> Vec<SortMove> {
        let (now, hold) = (self.now, self.hold_ms());
        let touch = &self.touch;
        self.planner.plan(Pass {
            packs,
            rules: &self.data.rules,
            scope,
            force,
            now,
            settle_ms: i64::from(self.data.settings.settle_secs) * 1000,
            options: options(&self.data, self.jobs.as_ref()),
            held: &|id| touch.held(id, now, hold).is_some(),
        })
    }

    /// After each read: what the player moved, and the jobs' answers.
    fn seen(&mut self, packs: Packs, world: &mut dyn SortWorld) -> Arc<Packs> {
        let now = self.now;
        self.touch.observe(&packs, now);
        if self.job != Some(Scope::PutBack) {
            self.history.retain(|m| now - m.at <= HISTORY_KEEP_MS);
        }
        let (kinds, mule) = wanted(&self.data.jobs, &packs);
        let answers = if kinds.is_empty() {
            JobAnswers::new()
        } else {
            world.ask_jobs(&packs, &kinds, &mule, now)
        };
        self.jobs = JobPlan::new(&self.data.jobs, &packs, answers);
        let packs = Arc::new(packs);
        self.packs = Some(packs.clone());
        packs
    }

    /// Ties the rules to their packs, once the packs have read the same for a while, then keeps
    /// each rule's number on its pack. `false` while imported rules still wait for that.
    fn after_read(&mut self, packs: &Packs) -> bool {
        if !self.data.packs_fixed {
            let imported = !self.data.imported_from.is_empty();
            if !fix::ready(packs) {
                self.layout = None;
                return !imported;
            }
            match &self.layout {
                Some((slots, since)) if *slots == packs.slots => {
                    if self.now - since < FIX_SETTLE_MS {
                        return !imported;
                    }
                }
                _ => {
                    self.layout = Some((packs.slots.clone(), self.now));
                    return !imported;
                }
            }
            let script = self.data.script_rules.take();
            let (changed, of) =
                fix::apply(&mut self.data.rules, packs, imported, script.as_deref());
            self.data.packs_fixed = true;
            if imported {
                self.note(
                    format!("Imported pack numbers fixed: {changed} of {of} rules"),
                    0,
                );
                let left = match of - changed {
                    0 => ".".to_owned(),
                    n => format!(", {n} left as they were."),
                };
                self.events.push(Event::Say(format!(
                    "The rules taken over from the RynthSort script counted foci as packs: {changed} now point at the right pack{left}"
                )));
            }
            self.events.push(Event::Save { backup: imported });
        }
        if fix::sync(&mut self.data.rules, packs) {
            self.save();
        }
        true
    }

    /// Reads the packs for the window now and then while nothing moves.
    fn refresh(&mut self, world: &mut dyn SortWorld, scope: Scope) {
        if self.now < self.next_view {
            return;
        }
        self.next_view = self.now + VIEW_MS;
        if let Some(packs) = world.packs() {
            let packs = self.seen(packs, world);
            self.after_read(&packs);
            self.plan(&packs, scope, false);
        }
    }

    fn finish(&mut self, mv: &SortMove, outcome: Outcome, why: Option<&str>) {
        let name = mv.item.called();
        let id = mv.item.id;
        let sent = std::mem::take(&mut self.sent_out);
        let gap = if self.job.is_some() || sent {
            JOB_GAP_MS
        } else {
            i64::from(self.data.settings.gap_ms)
        };
        if outcome == Outcome::Done {
            self.moved += 1;
            self.failures = 0;
            self.next_step = self.now + gap;
            let done = mv.done(&self.label(mv.dest));
            if sent {
                self.touch.hold(id, self.now, Touch::Sent);
                self.note(format!("{name} {done} (you sent it)"), id);
                return;
            }
            self.remember(mv);
            if mv.kind == MoveKind::Reorder {
                self.planner.note_reorder(id, self.now);
                self.note_ordered(mv, format!("{name} {done}"));
            } else {
                self.note(format!("{name} {done}"), id);
            }
            return;
        }
        self.failures += 1;
        self.next_step = self.now + gap.max(backoff_ms(self.failures));
        if outcome == Outcome::TooBusy {
            self.note(format!("{name}: the server is busy, trying again"), id);
            return;
        }
        self.failed += 1;
        self.planner.block(id, self.now + BLOCK_MS);
        let why = why.unwrap_or(if outcome == Outcome::TimedOut {
            "no answer from the server"
        } else {
            "the server refused it"
        });
        self.note(format!("{name}: not moved ({why})"), id);
    }

    /// Items put in order in one pack share one line that counts them.
    fn note_ordered(&mut self, mv: &SortMove, first: String) {
        let run = match self.ordered {
            Some((pack, n)) if pack == mv.dest => n + 1,
            _ => 1,
        };
        if run == 1 {
            self.note(first, 0);
        } else {
            let text = format!("{run} items put in order in {}", self.label(mv.dest));
            if let Some(line) = self.feed.first_mut() {
                line.text = text;
            }
        }
        self.ordered = Some((mv.dest, run));
    }

    /// Keeps a landed move for Put back. One that joined a stack can't be put back.
    fn remember(&mut self, mv: &SortMove) {
        if mv.kind != MoveKind::Route || mv.from_id == 0 {
            return;
        }
        let id = mv.item.id;
        if self.job == Some(Scope::PutBack) {
            let before = self.history.len();
            self.history.retain(|h| h.item != id);
            self.put_back.0 += usize::from(self.history.len() < before);
            return;
        }
        if mv.merge_into != 0 {
            return;
        }
        if self
            .history
            .last()
            .is_some_and(|h| self.now - h.at > RUN_GAP_MS)
        {
            self.history.clear();
        }
        // Moved twice in one sort: it goes back to the first place.
        let from_id = match self.history.iter().position(|h| h.item == id) {
            Some(i) => self.history.remove(i).from_id,
            None => mv.from_id,
        };
        if from_id == mv.dest_id {
            return;
        }
        if self.history.len() >= HISTORY_MAX {
            self.history.remove(0);
        }
        self.history.push(MadeMove {
            item: id,
            from_id,
            to_id: mv.dest_id,
            at: self.now,
        });
    }

    fn note_done(&mut self, job: Scope) {
        let v = &self.planner.view;
        let text = match job {
            Scope::PutBack => {
                let (done, of) = self.put_back;
                match of.saturating_sub(done) {
                    _ if done == 0 => "Nothing could be put back (gone, or moved since)".to_owned(),
                    0 => format!("Put back {}", items(done)),
                    left => format!(
                        "Put back {} ({left} gone, moved since, or no room)",
                        items(done)
                    ),
                }
            }
            Scope::Unpack(_) if v.main_full => "Main pack is full: unpacking stopped".to_owned(),
            Scope::Unpack(_) => "Side packs emptied".to_owned(),
            Scope::Clean if v.main_full => "Main pack is full: some strays left".to_owned(),
            Scope::Clean => "Packs cleaned".to_owned(),
            Scope::All | Scope::Main => {
                let what = if job == Scope::All {
                    "Packs"
                } else {
                    "Main pack"
                };
                match v.waiting() {
                    0 => format!("{what} sorted"),
                    n => format!("{what} sorted ({n} can't move yet)"),
                }
            }
        };
        self.note(text, 0);
    }

    /// Items whose packs are full get one chat line a sort: Auto-sort says it when one it has not
    /// named yet does not fit, a sort asked for when it ends.
    fn note_no_fit(&mut self, packs: &Packs, job_done: bool) {
        let staying = &self.planner.view.no_fit;
        let ids: BTreeSet<u32> = staying.iter().map(|s| s.item.id).collect();
        self.no_fit_said.retain(|id| ids.contains(id));
        if ids.is_empty() || (self.job.is_some() && !job_done) {
            return;
        }
        if !job_done && ids.is_subset(&self.no_fit_said) {
            return;
        }
        let text = no_fit_lines(staying, packs).join(" ");
        self.no_fit_said = ids;
        self.note(text.clone(), 0);
        self.events.push(Event::Say(text));
    }
}

fn options<'a>(data: &'a SortData, jobs: Option<&'a JobPlan>) -> Options<'a> {
    Options {
        order: data.settings.order_in_packs,
        kind_first: data.settings.kind_first,
        handy: Handy::of(&data.settings),
        jobs,
    }
}

/// "1 item", "3 items".
#[must_use]
pub fn items(n: usize) -> String {
    counted(n, "item")
}

#[must_use]
pub fn counted(n: usize, what: &str) -> String {
    if n == 1 {
        format!("1 {what}")
    } else {
        format!("{n} {what}s")
    }
}

/// "Satchel is full: Black Opal, Fire Opal and 2 more stay where they are.", one for each full
/// pack, with three names at most.
#[must_use]
pub fn no_fit_lines(staying: &[Staying], packs: &Packs) -> Vec<String> {
    let mut full: Vec<usize> = Vec::new();
    for s in staying {
        if !full.contains(&s.to) {
            full.push(s.to);
        }
    }
    full.into_iter()
        .map(|pack| {
            let here = || staying.iter().filter(|s| s.to == pack);
            let count = here().count();
            let mut names: Vec<String> = Vec::new();
            for s in here() {
                let n = s.item.called();
                if names.len() < 3 && !names.contains(&n) {
                    names.push(n);
                }
            }
            let more = count - names.len();
            let list = if more > 0 {
                format!("{} and {more} more", names.join(", "))
            } else {
                match names.split_last() {
                    Some((last, rest)) if !rest.is_empty() => {
                        format!("{} and {last}", rest.join(", "))
                    }
                    _ => names.concat(),
                }
            };
            let stay = if count == 1 {
                "stays where it is"
            } else {
                "stay where they are"
            };
            format!("{} is full: {list} {stay}.", capital(&packs.label(pack)))
        })
        .collect()
}

/// With its first letter large.
#[must_use]
pub fn capital(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}
