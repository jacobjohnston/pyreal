//! Loot Nearby Chests (RynthAi's `NearbyChestLooter`): with Auto-Loot running and no fight, the
//! nearest chest in loot range is appraised for its lock, unlocked with a carried key that fits or
//! a lockpick the Lockpick skill is good enough for, opened and looted by the loot profile. Then it
//! is left alone until it resets (it reads locked again, or the chest re-lock wait passes). One
//! that can't be opened is tried again after [`SKIP`].
//!
//! One request at a time, each waiting for the server's answer. Nothing walks here: the server
//! walks the character to the chest for each use, as it does for a corpse opened from afar.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use pyreal_plugin_api::AutoDomain;

use super::{Extra, Job, RynthLoot};
use crate::action::ActionKind;
use crate::activity::View;
use crate::command::Command;
use crate::inventory::{Container, Inventory, Source};
use crate::loot::code_of;

/// A chest that could not be opened is tried again after this.
pub const SKIP: Duration = Duration::from_secs(600);
/// A lock is picked when the server's chance for the skill is at least this, percent, or the
/// skill is at least its resistance, which is the same.
pub const MIN_PICK_PERCENT: u32 = 50;
const MAX_PICKS: u32 = 3;
/// ...or this many times when the lock's resistance can't be read.
const MAX_PICKS_UNKNOWN: u32 = 2;
const MAX_KEY_TRIES: u32 = 4;
const ANSWER_MAX: Duration = Duration::from_secs(12);
const APPRAISE_MAX: Duration = Duration::from_secs(4);
/// After an answer, the line or the lock update that goes with it gets this long.
const SETTLE: Duration = Duration::from_millis(300);
const OPEN_SETTLE: Duration = Duration::from_millis(1500);
const LOOT_START: Duration = Duration::from_secs(8);
const LOOT_MAX: Duration = Duration::from_secs(300);
/// A looted chest that reads locked this long after its open has reset.
const MIN_RELOCK: Duration = Duration::from_secs(15);
const HOLD_MAX: Duration = Duration::from_secs(30);
const MAX_TIMEOUTS: u32 = 2;
const MAX_BUSY: u32 = 3;
const MAX_OPEN_FAILS: u32 = 2;

const TOO_BUSY: u32 = 0x1D;
const ALREADY_UNLOCKED: u32 = 0x4AF;
const NOT_A_LOCK: u32 = 0x4B0;
const IS_OPEN: u32 = 0x4B1;
const NOT_TRAINED: u32 = 0x4B4;

/// What a step sends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum NearbyStep {
    Appraise,
    Key,
    Pick,
    Open,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Phase {
    #[default]
    Idle,
    Appraise,
    AppraiseOut,
    Key,
    KeyOut,
    Pick,
    PickOut,
    Open,
    OpenOut,
    Looting,
}

/// What became of one chest.
#[derive(Debug, Clone, Default)]
struct Memory {
    /// Left alone until then.
    until: Duration,
    /// Looted, else skipped.
    done: bool,
    /// Locked when it was come to: ready again as soon as it reads locked.
    was_locked: bool,
    opened_at: Duration,
    /// Keys that did not fit it, by name.
    wrong_keys: BTreeSet<String>,
}

/// What the job reads each tick.
pub(super) struct Facts {
    pub on: bool,
    pub fighting: bool,
    /// Why nothing may be sent now.
    pub hold: Option<&'static str>,
    /// The looter has the chest open in hand.
    pub looting: bool,
    /// A new chest may be started: no corpse is waiting.
    pub may_start: bool,
    pub range: f32,
    pub relock: Duration,
    /// The Lockpick skill with its buffs, and whether it is trained; `None` when not read.
    pub lockpick: Option<(u32, bool)>,
    /// A trap was set off this tick: it goes off again on every way to the chest.
    pub trapped: Option<String>,
    /// Chests lying where a floor hurt the character, which are not gone to.
    pub hurt: Vec<u32>,
}

/// The job (see the module documentation).
#[derive(Debug, Default)]
pub(super) struct Nearby {
    memory: BTreeMap<u32, Memory>,
    phase: Phase,
    chest: Option<(u32, String)>,
    tool: Option<(u32, String)>,
    since: Duration,
    hold_since: Option<Duration>,
    sent: Option<Duration>,
    /// The answer to the step out: when, and the server's error code.
    answer: Option<(Duration, Option<u32>)>,
    timed_out: bool,
    key_tries: u32,
    picks: u32,
    pick_limit: u32,
    timeouts: u32,
    busy: u32,
    open_fails: u32,
    unlocked: bool,
    tried_unlock: bool,
    locked_at_start: bool,
    appraised: bool,
    picked_said: bool,
    pick_failed_said: bool,
    loot_seen: bool,
    loot_started: Duration,
    pub(super) looted: u32,
    last: String,
    /// The chest re-lock wait.
    relock: Duration,
}

/// How many lockpick tries a chest gets, or why none (RynthAi's `PickTries`).
///
/// # Errors
/// The reason no lockpick is tried.
pub(super) fn pick_tries(
    lockpick: Option<(u32, bool)>,
    appraised: bool,
    locked: bool,
    resist: Option<u32>,
    server_percent: Option<u32>,
) -> Result<u32, String> {
    if lockpick.is_some_and(|(_, trained)| !trained) {
        return Err("your Lockpick skill isn't trained".into());
    }
    if appraised && locked && resist.is_none() {
        return Err("its lock can't be picked".into());
    }
    match resist {
        Some(r) if r >= 9999 => Err("its lock can't be picked".into()),
        // ACE's chance, 1 - 1 / (1 + e^(0.03 (skill - resist))), is at least an even one
        // exactly when the skill is at least the resistance.
        Some(r) => match (server_percent, lockpick) {
            (Some(p), _) if p >= MIN_PICK_PERCENT => Ok(MAX_PICKS),
            (Some(p), _) => Err(format!(
                "your Lockpick skill is too low for it, a {p} percent chance against \
                 resistance {r}"
            )),
            (None, Some((skill, _))) if skill >= r => Ok(MAX_PICKS),
            (None, Some((skill, _))) => Err(format!(
                "your Lockpick skill is too low for it, {skill} against resistance {r}"
            )),
            (None, None) => Err("your Lockpick skill can't be read".into()),
        },
        None => Ok(MAX_PICKS_UNKNOWN),
    }
}

impl Nearby {
    pub(super) fn running(&self) -> bool {
        self.phase != Phase::Idle
    }

    pub(super) fn chest_id(&self) -> Option<u32> {
        self.chest.as_ref().map(|c| c.0)
    }

    /// The chest is left alone now: looted and not reset, or skipped.
    fn left_alone(&self, c: &Container, now: Duration) -> bool {
        let Some(m) = self.memory.get(&c.id) else {
            return false;
        };
        if now >= m.until {
            return false;
        }
        // Looted and locked when found: ready again once it reads locked (it has reset).
        !(m.done && m.was_locked && now >= m.opened_at + MIN_RELOCK && c.described && c.locked)
    }

    /// One line for the report while it runs, or after.
    pub(super) fn status(&self) -> Option<String> {
        let name = self.chest.as_ref().map_or("", |c| c.1.as_str());
        let doing = match self.phase {
            Phase::Idle if self.last.is_empty() => return None,
            Phase::Idle => return Some(format!("Nearby chests: {}", self.last)),
            Phase::Appraise | Phase::AppraiseOut => "Looking at the lock of",
            Phase::Key | Phase::KeyOut => "Trying keys on",
            Phase::Pick | Phase::PickOut => "Picking the lock of",
            Phase::Open | Phase::OpenOut => "Opening",
            Phase::Looting => "Looting",
        };
        Some(format!("{doing} the {name} ({} looted).", self.looted))
    }

    /// The chest to start on now: the nearest in range not left alone.
    fn candidate<'a>(
        &self,
        inv: &'a Inventory,
        facts: &Facts,
        now: Duration,
    ) -> Option<&'a Container> {
        inv.containers.iter().find(|c| {
            c.source == Source::Chest
                && c.distance <= facts.range
                && !c.open
                && !facts.hurt.contains(&c.id)
                && !self.left_alone(c, now)
        })
    }

    /// Whether the job has a chest to start on, for the looter's want.
    pub(super) fn has_work(&self, inv: &Inventory, facts: &Facts, now: Duration) -> bool {
        self.running()
            || (facts.on
                && facts.may_start
                && !facts.fighting
                && self.candidate(inv, facts, now).is_some())
    }

    pub(super) fn step_sent(&mut self, step: NearbyStep, now: Duration) {
        self.sent = Some(now);
        self.answer = None;
        self.timed_out = false;
        self.phase = match step {
            NearbyStep::Appraise => Phase::AppraiseOut,
            NearbyStep::Key => {
                self.key_tries += 1;
                self.picked_said = false;
                Phase::KeyOut
            }
            NearbyStep::Pick => {
                self.picks += 1;
                self.picked_said = false;
                self.pick_failed_said = false;
                Phase::PickOut
            }
            NearbyStep::Open => Phase::OpenOut,
        };
        self.since = now;
    }

    pub(super) fn answered(&mut self, failed: Option<&str>, now: Duration) {
        match failed {
            Some("") => self.timed_out = true,
            Some(why) => self.answer = Some((now, code_of(why).or(Some(u32::MAX)))),
            None => self.answer = Some((now, None)),
        }
    }

    /// The step out was stopped before its answer: it goes again.
    pub(super) fn stopped(&mut self) {
        self.sent = None;
        self.answer = None;
        self.phase = match self.phase {
            Phase::AppraiseOut => Phase::Appraise,
            Phase::KeyOut => {
                self.key_tries = self.key_tries.saturating_sub(1);
                Phase::Key
            }
            Phase::PickOut => {
                self.picks = self.picks.saturating_sub(1);
                Phase::Pick
            }
            Phase::OpenOut => Phase::Open,
            p => p,
        };
    }

    /// A line of the server's: the lockpick's answers.
    pub(super) fn line(&mut self, text: &str) {
        if !matches!(self.phase, Phase::KeyOut | Phase::PickOut) || text.len() > 200 {
            return;
        }
        let lower = text.to_ascii_lowercase();
        if lower.contains("successfully picked the lock") {
            self.picked_said = true;
        } else if lower.contains("failed to pick the lock") {
            self.pick_failed_said = true;
        }
    }

    /// Drop the chest under way, marking nothing: the setting went off or looting stopped.
    pub(super) fn stand_down(&mut self, why: &str, notes: &mut Vec<String>) {
        if let Some((_, name)) = self.chest.take() {
            notes.push(format!(
                "Nearby chests: stopped on the {name} because {why}. It is tried again later."
            ));
        }
        self.reset();
    }

    fn reset(&mut self) {
        self.phase = Phase::Idle;
        self.chest = None;
        self.tool = None;
        self.sent = None;
        self.answer = None;
        self.timed_out = false;
        self.hold_since = None;
    }

    fn begin(&mut self, c: &Container, now: Duration) {
        self.chest = Some((c.id, c.name.clone()));
        self.key_tries = 0;
        self.picks = 0;
        self.pick_limit = 0;
        self.timeouts = 0;
        self.busy = 0;
        self.open_fails = 0;
        self.unlocked = false;
        self.tried_unlock = false;
        self.locked_at_start = false;
        self.appraised = false;
        self.enter(Phase::Appraise, now);
    }

    fn enter(&mut self, p: Phase, now: Duration) {
        self.phase = p;
        self.since = now;
        self.hold_since = None;
    }

    /// Whether something holds the next send; after a while of it the chest is dropped for now.
    fn held(&mut self, facts: &Facts, now: Duration, notes: &mut Vec<String>) -> bool {
        let Some(why) = facts.hold else {
            self.hold_since = None;
            return false;
        };
        let since = *self.hold_since.get_or_insert(now);
        if now.saturating_sub(since) >= HOLD_MAX {
            self.leave(now, why, Leave::Forget, notes);
        }
        true
    }

    /// Move the job on by what the world shows.
    pub(super) fn tick(
        &mut self,
        inv: &Inventory,
        facts: &Facts,
        now: Duration,
        notes: &mut Vec<String>,
    ) {
        self.memory
            .retain(|id, _| inv.containers.iter().any(|c| c.id == *id));
        if !facts.on {
            if self.running() {
                self.stand_down(
                    "Loot Nearby Chests was turned off or your pack is full",
                    notes,
                );
            }
            return;
        }
        if self.phase == Phase::Idle {
            if !facts.may_start || facts.fighting || facts.hold.is_some() {
                return;
            }
            let Some(c) = self.candidate(inv, facts, now).cloned() else {
                return;
            };
            self.begin(&c, now);
        }
        let Some(chest) = self
            .chest_id()
            .and_then(|id| inv.containers.iter().find(|c| c.id == id))
            .cloned()
        else {
            self.leave(now, "it is gone", Leave::Forget, notes);
            return;
        };
        // A trap set off on the way: Pyreal's rule for a corpse, kept for a chest too.
        if let (Some(what), false) = (&facts.trapped, self.phase == Phase::Looting) {
            let why = format!("approaching it triggered the {what}");
            self.leave(now, &why, Leave::Never, notes);
            return;
        }
        let before_any_send = matches!(
            self.phase,
            Phase::Appraise | Phase::Key | Phase::Pick | Phase::Open
        );
        // A fight: a chest nothing is out for is dropped, and picked again after the fight.
        if facts.fighting && before_any_send {
            self.reset();
            return;
        }
        if before_any_send && chest.distance > facts.range + 2.0 {
            self.leave(now, "it is out of loot range", Leave::Forget, notes);
            return;
        }
        match self.phase {
            Phase::Idle => {}
            Phase::Appraise | Phase::Key | Phase::Pick | Phase::Open => {
                self.ready(&chest, inv, facts, now, notes);
            }
            Phase::AppraiseOut => {
                let arrived = self.answer.is_some_and(|(at, _)| now >= at + SETTLE);
                if arrived || self.timed_out || now >= self.since + APPRAISE_MAX {
                    self.appraised = arrived && chest.described;
                    self.after_appraisal(&chest, now, notes);
                }
            }
            Phase::KeyOut => {
                if let Some(code) = self.settled(now) {
                    self.key_answer(code, now, notes);
                } else if self.lost(now) {
                    self.key_tries = self.key_tries.saturating_sub(1);
                    self.timeout(now, Phase::Key, "the key use got no answer", notes);
                }
            }
            Phase::PickOut => {
                if let Some(code) = self.settled(now) {
                    self.pick_answer(code, &chest, now, notes);
                } else if self.lost(now) {
                    self.picks = self.picks.saturating_sub(1);
                    self.timeout(now, Phase::Pick, "the lockpick got no answer", notes);
                }
            }
            Phase::OpenOut => self.open_out(&chest, facts, now, notes),
            Phase::Looting => self.looting(facts, now, notes),
        }
    }

    /// The answer to the step out, once its line has had time to come; `Some(None)` is a plain
    /// yes.
    fn settled(&mut self, now: Duration) -> Option<Option<u32>> {
        let (at, code) = self.answer?;
        if now < at + SETTLE {
            return None;
        }
        self.answer = None;
        self.sent = None;
        Some(code)
    }

    /// The step out has had no answer for too long.
    fn lost(&mut self, now: Duration) -> bool {
        let lost = self.timed_out || self.sent.is_some_and(|s| now >= s + ANSWER_MAX);
        if lost {
            self.sent = None;
            self.timed_out = false;
        }
        lost
    }

    /// A step due to be sent: it waits for the hold to pass, and a step with nothing to send
    /// moves on.
    fn ready(
        &mut self,
        chest: &Container,
        inv: &Inventory,
        facts: &Facts,
        now: Duration,
        notes: &mut Vec<String>,
    ) {
        match self.phase {
            Phase::Key if self.key_tries >= MAX_KEY_TRIES || self.next_key(inv).is_none() => {
                self.enter(Phase::Pick, now);
            }
            Phase::Pick if self.pick_limit == 0 => {
                match pick_tries(
                    facts.lockpick,
                    self.appraised,
                    chest.locked,
                    chest.resist,
                    chest.pick_percent,
                ) {
                    Err(why) => {
                        self.leave(now, &format!("no key fits and {why}"), Leave::Skip, notes);
                    }
                    Ok(_) if lockpick(inv).is_none() => self.leave(
                        now,
                        "no key fits and you carry no lockpick",
                        Leave::Skip,
                        notes,
                    ),
                    Ok(n) => self.pick_limit = n,
                }
            }
            Phase::Pick if self.picks >= self.pick_limit => {
                let why = format!("the lock held after {} lockpick tries", self.picks);
                self.leave(now, &why, Leave::Skip, notes);
            }
            Phase::Pick if lockpick(inv).is_none() => {
                self.leave(now, "the lockpicks ran out", Leave::Skip, notes);
            }
            _ => {
                self.held(facts, now, notes);
            }
        }
    }

    fn next_key<'a>(&self, inv: &'a Inventory) -> Option<&'a crate::inventory::Thing> {
        let wrong = self
            .chest_id()
            .and_then(|id| self.memory.get(&id))
            .map(|m| &m.wrong_keys);
        inv.carried()
            .filter(|t| t.key)
            .find(|t| wrong.is_none_or(|w| !w.contains(&t.name)))
    }

    fn after_appraisal(&mut self, chest: &Container, now: Duration, notes: &mut Vec<String>) {
        let m = self.memory.entry(chest.id).or_default();
        // Looted, locked then and unlocked now: it hasn't reset yet.
        if chest.described && !chest.locked && m.done && m.was_locked {
            self.leave(
                now,
                "it hasn't reset since it was looted",
                Leave::Again,
                notes,
            );
            return;
        }
        self.locked_at_start = chest.described && chest.locked;
        if self.locked_at_start {
            self.tried_unlock = true;
            self.enter(Phase::Key, now);
        } else {
            self.enter(Phase::Open, now);
        }
    }

    fn key_answer(&mut self, code: Option<u32>, now: Duration, notes: &mut Vec<String>) {
        let tool = self.tool.take().map(|t| t.1).unwrap_or_default();
        match code {
            None | Some(ALREADY_UNLOCKED) => {
                self.unlocked = true;
                self.enter(Phase::Open, now);
            }
            Some(NOT_A_LOCK) => self.enter(Phase::Pick, now),
            Some(IS_OPEN) => {
                self.leave(now, "someone else has it open", Leave::Skip, notes);
            }
            Some(TOO_BUSY) => {
                self.key_tries = self.key_tries.saturating_sub(1);
                self.too_busy(now, Phase::Key, notes);
            }
            // The key doesn't fit (0x4B2), can't be used (0x58D) or was refused: never tried
            // on it again.
            Some(_) => {
                if let Some(id) = self.chest_id() {
                    self.memory.entry(id).or_default().wrong_keys.insert(tool);
                }
                self.enter(Phase::Key, now);
            }
        }
    }

    fn pick_answer(
        &mut self,
        code: Option<u32>,
        chest: &Container,
        now: Duration,
        notes: &mut Vec<String>,
    ) {
        match code {
            // The server answers a pick and a failed one alike: the line, or the lock, says which.
            None => {
                let picked = self.picked_said
                    || (!self.pick_failed_said && chest.described && !chest.locked);
                if picked {
                    self.unlocked = true;
                    self.enter(Phase::Open, now);
                } else {
                    self.enter(Phase::Pick, now);
                }
            }
            Some(ALREADY_UNLOCKED) => {
                self.unlocked = true;
                self.enter(Phase::Open, now);
            }
            Some(NOT_TRAINED) => self.leave(
                now,
                "the server says your Lockpick skill isn't trained",
                Leave::Skip,
                notes,
            ),
            Some(NOT_A_LOCK) => self.leave(
                now,
                "the server says its lock can't be picked",
                Leave::Skip,
                notes,
            ),
            Some(IS_OPEN) => self.leave(now, "someone else has it open", Leave::Skip, notes),
            Some(TOO_BUSY) => {
                self.picks = self.picks.saturating_sub(1);
                self.too_busy(now, Phase::Pick, notes);
            }
            Some(_) => self.leave(now, "the server refused the lockpick", Leave::Skip, notes),
        }
    }

    fn open_out(
        &mut self,
        chest: &Container,
        facts: &Facts,
        now: Duration,
        notes: &mut Vec<String>,
    ) {
        if chest.open || facts.looting {
            self.on_open(chest.id, now);
            return;
        }
        let failed = match self.answer {
            Some((at, _)) => now >= at + OPEN_SETTLE,
            None => self.timed_out || self.sent.is_some_and(|s| now >= s + ANSWER_MAX),
        };
        if !failed {
            return;
        }
        self.sent = None;
        self.answer = None;
        self.timed_out = false;
        // It wouldn't open, though not read as locked: it is taken as locked.
        if !self.tried_unlock && !self.unlocked {
            self.tried_unlock = true;
            self.locked_at_start = true;
            self.enter(Phase::Key, now);
            return;
        }
        self.open_fails += 1;
        if self.open_fails >= MAX_OPEN_FAILS {
            let why = format!("it didn't open after {} tries", self.open_fails);
            self.leave(now, &why, Leave::Skip, notes);
        } else {
            self.enter(Phase::Open, now);
        }
    }

    fn on_open(&mut self, id: u32, now: Duration) {
        let m = self.memory.entry(id).or_default();
        m.opened_at = now;
        m.was_locked = self.locked_at_start;
        self.sent = None;
        self.answer = None;
        self.loot_started = now;
        self.loot_seen = false;
        self.enter(Phase::Looting, now);
    }

    fn looting(&mut self, facts: &Facts, now: Duration, notes: &mut Vec<String>) {
        if facts.looting {
            self.loot_seen = true;
            if now >= self.loot_started + LOOT_MAX {
                self.leave(now, "looting it took too long", Leave::Done, notes);
            }
            return;
        }
        if !self.loot_seen {
            if now >= self.loot_started + LOOT_START {
                self.leave(now, "the looter never took it", Leave::Skip, notes);
            }
            return;
        }
        self.looted += 1;
        self.leave(now, "looted", Leave::Done, notes);
    }

    fn timeout(&mut self, now: Duration, back: Phase, why: &str, notes: &mut Vec<String>) {
        self.timeouts += 1;
        if self.timeouts >= MAX_TIMEOUTS {
            self.leave(now, why, Leave::Skip, notes);
        } else {
            self.enter(back, now);
        }
    }

    fn too_busy(&mut self, now: Duration, back: Phase, notes: &mut Vec<String>) {
        self.busy += 1;
        if self.busy >= MAX_BUSY {
            self.leave(
                now,
                "the server keeps saying you are too busy",
                Leave::Skip,
                notes,
            );
        } else {
            self.enter(back, now);
        }
    }

    /// End the chest.
    fn leave(&mut self, now: Duration, why: &str, how: Leave, notes: &mut Vec<String>) {
        let Some((id, name)) = self.chest.clone() else {
            self.reset();
            return;
        };
        match how {
            Leave::Done | Leave::Again => {
                let m = self.memory.entry(id).or_default();
                m.done = true;
                if m.opened_at == Duration::ZERO {
                    m.opened_at = now;
                }
                m.until = now + self.relock;
                self.last = format!("the {name}: {why}.");
                if how == Leave::Done {
                    notes.push(format!(
                        "Nearby chests: looted the {name}. It is left alone until it resets."
                    ));
                }
            }
            Leave::Skip => {
                let m = self.memory.entry(id).or_default();
                m.done = false;
                m.until = now + SKIP;
                self.last = format!("skipped the {name}: {why}.");
                notes.push(format!(
                    "Nearby chests: skipped the {name} because {why}. Retrying in 10 minutes."
                ));
            }
            Leave::Never => {
                let m = self.memory.entry(id).or_default();
                m.done = false;
                m.until = Duration::MAX;
                self.last = format!("left the {name}: {why}.");
                notes.push(format!("Nearby chests: the {name} was left because {why}."));
            }
            Leave::Forget => {
                if self
                    .memory
                    .get(&id)
                    .is_some_and(|m| !m.done && m.wrong_keys.is_empty())
                {
                    self.memory.remove(&id);
                }
            }
        }
        self.reset();
    }
}

/// How a chest is left.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Leave {
    /// Looted: left alone until it resets.
    Done,
    /// Looted before and not reset yet: another re-lock wait.
    Again,
    /// Could not be opened: left alone for [`SKIP`].
    Skip,
    /// Left for as long as it is in the world.
    Never,
    /// Nothing marked: picked again on a later look.
    Forget,
}

/// A lockpick the character carries.
fn lockpick(inv: &Inventory) -> Option<&crate::inventory::Thing> {
    inv.carried().find(|t| t.lockpick)
}

impl RynthLoot {
    /// What the nearby chest job reads this tick.
    pub(super) fn nearby_facts(&self, inv: &Inventory, view: &View<'_>) -> Facts {
        let looting = self
            .claim
            .as_ref()
            .is_some_and(|c| Some(c.id) == self.nearby.chest_id());
        let lockpick = view.world.character.as_ref().map(|c| {
            let s = c.skill(crate::hunt::LOCKPICK_SKILL);
            (s.current, s.trained)
        });
        Facts {
            // A full pack takes nothing, so no key is spent on a chest (NearbyChestsEnabled).
            on: self.settings.nearby_chests
                && !self.chest_keys.running()
                && (looting || !self.blocked_by_pack(inv)),
            fighting: view.world.threat.engaged(),
            hold: Self::nearby_hold(inv, view),
            looting,
            may_start: self.claim.is_none() && self.claimable(inv, view.now).is_none(),
            range: self.settings.range_max(),
            relock: Duration::from_secs(u64::from(self.settings.chest_relock_seconds)),
            lockpick,
            trapped: view
                .world
                .hazard_hits
                .iter()
                .find(|h| h.set_off())
                .map(|h| h.what.clone()),
            hurt: inv
                .containers
                .iter()
                .filter(|c| crate::loot::in_hurt(&self.hurt, c))
                .map(|c| c.id)
                .collect(),
        }
    }

    fn nearby_hold(inv: &Inventory, view: &View<'_>) -> Option<&'static str> {
        if view.world.portal_space {
            Some("you are in portal space")
        } else if !inv.ready || inv.busy {
            Some("the client is busy")
        } else {
            None
        }
    }

    pub(super) fn nearby_tick(&mut self, inv: &Inventory, view: &View<'_>) {
        let facts = self.nearby_facts(inv, view);
        for line in &view.world.loot_lines {
            self.nearby.line(line);
        }
        self.nearby.relock = facts.relock;
        self.nearby.tick(inv, &facts, view.now, &mut self.notes);
    }

    /// The job's next send, when it has one due.
    pub(super) fn nearby_job(&mut self, inv: &Inventory, view: &View<'_>) -> Option<Job> {
        let n = &self.nearby;
        if Self::nearby_hold(inv, view).is_some() || view.world.threat.engaged() {
            return None;
        }
        let chest = n
            .chest_id()
            .and_then(|id| inv.containers.iter().find(|c| c.id == id))?;
        let (command, step, domain, what, tool) = match n.phase {
            Phase::Appraise => (
                Command::Appraise(chest.id),
                NearbyStep::Appraise,
                AutoDomain::Loot,
                format!("looking at the lock of the {}", chest.name),
                None,
            ),
            Phase::Key if n.key_tries < MAX_KEY_TRIES => {
                let key = n.next_key(inv)?;
                (
                    Command::UseOn {
                        item: key.id,
                        target: chest.id,
                    },
                    NearbyStep::Key,
                    AutoDomain::Craft,
                    format!("using the {} on the {}", key.name, chest.name),
                    Some((key.id, key.name.clone())),
                )
            }
            Phase::Pick if n.pick_limit > 0 && n.picks < n.pick_limit => {
                let pick = lockpick(inv)?;
                (
                    Command::UseOn {
                        item: pick.id,
                        target: chest.id,
                    },
                    NearbyStep::Pick,
                    AutoDomain::Craft,
                    format!("picking the lock of the {}", chest.name),
                    Some((pick.id, pick.name.clone())),
                )
            }
            Phase::Open if !chest.open => (
                Command::Use(chest.id),
                NearbyStep::Open,
                AutoDomain::Loot,
                format!("opening the {}", chest.name),
                None,
            ),
            _ => return None,
        };
        self.nearby.tool = tool;
        Some(Job {
            command,
            kind: ActionKind::Use,
            domain,
            what,
            extra: Extra::Nearby(step),
        })
    }
}
