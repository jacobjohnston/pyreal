//! The chest looter with keys (RynthAi's Item Tool, `ChestKeyLooter`): the player picks a chest
//! and a key; the key is used on the chest, the chest is opened and looted with the loot profile,
//! shut, and the next key goes on it once it has locked again, until the keys are gone.
//!
//! One request at a time, each waiting for the server's answer. A key use that answers "already
//! unlocked" after a looted chest spends nothing: it is asked again in a while.

use std::time::Duration;

use pyreal_plugin_api::AutoDomain;

use super::claim::RESERVE;
use super::{Extra, Job, RynthLoot};
use crate::action::ActionKind;
use crate::activity::View;
use crate::command::Command;
use crate::inventory::{Container, Inventory, Thing};
use crate::loot::code_of;

/// The chest must be this near to start, metres: the server walks the rest.
const START_RANGE: f32 = 25.0;
const ANSWER_MAX: Duration = Duration::from_secs(12);
/// After an answer, the line that goes with it gets this long.
const LINE_SETTLE: Duration = Duration::from_millis(250);
const UNLOCK_SETTLE: Duration = Duration::from_millis(400);
const OPEN_SETTLE: Duration = Duration::from_millis(1500);
const CLOSE_SETTLE: Duration = Duration::from_millis(300);
const AFTER_LOOT_MAX: Duration = Duration::from_secs(2);
/// A chest read locked, never read unlocked this time round, is tried this soon after its open.
const MIN_RELOCK: Duration = Duration::from_secs(15);
const PROBE_LONGEST: u64 = 30;
const PROBE_SHORTEST: u64 = 5;
const PROBES: u64 = 8;
const HOLD_MAX: Duration = Duration::from_secs(90);
const NO_ROOM_MAX: Duration = Duration::from_secs(30);
const LOOT_MAX: Duration = Duration::from_secs(300);
const LOOT_START: Duration = Duration::from_secs(8);
const GONE: Duration = Duration::from_secs(5);
/// Chests in a row with no key use seen spent before the run ends.
const MOST_UNSPENT: u32 = 300;
/// Chests in a row whose wanted loot could not be taken before the run ends.
const STARVED: u32 = 3;
const TIMEOUTS: u32 = 3;
const BUSY: u32 = 8;
const OPEN_FAILS: u32 = 3;
const REFUSALS: u32 = 3;
const OPEN_ELSEWHERE: u32 = 3;
const RETRY: Duration = Duration::from_millis(1500);
const BUSY_PAUSE: Duration = Duration::from_secs(2);
const SEND_PAUSE: Duration = Duration::from_secs(1);

const TOO_BUSY: u32 = 0x1D;
const ALREADY_UNLOCKED: u32 = 0x4AF;
const NOT_A_LOCK: u32 = 0x4B0;
const IS_OPEN: u32 = 0x4B1;
const WRONG_KEY: u32 = 0x4B2;
const UNUSABLE: u32 = 0x58D;

/// What looting one chest came to.
#[derive(Debug, Clone)]
pub(super) struct Tally {
    pub chest: u32,
    pub wanted: usize,
    pub taken: u32,
    pub first: String,
}

/// What a chest step sends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum KeyStep {
    Key,
    Open,
    Close,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Phase {
    #[default]
    Idle,
    KeyPending,
    KeyOut,
    OpenPending,
    OpenOut,
    Looting,
    Waiting,
}

#[derive(Debug, Default)]
pub(super) struct ChestKeys {
    chest: Option<(u32, String)>,
    key: Option<(u32, String)>,
    phase: Phase,
    /// A step is out, waiting for its answer.
    sent: Option<Duration>,
    /// The answer to the step out: when, and the server's error code.
    answer: Option<(Duration, Option<u32>)>,
    timed_out: bool,
    next_try: Duration,
    looted: u32,
    probes: u64,
    relock_expected: bool,
    /// A key use went and was stopped before its answer: it may have unlocked the chest.
    interrupted: bool,
    gone_since: Option<Duration>,
    hold_since: Option<Duration>,
    no_room_since: Option<Duration>,
    timeouts: u32,
    busy: u32,
    open_fails: u32,
    refusals: u32,
    /// Keys in a row the server called unusable.
    unusable: u32,
    open_elsewhere: u32,
    key_uses: u32,
    unlocked_line: bool,
    used_up: bool,
    spent: bool,
    unspent: u32,
    starved: u32,
    opened_at: Duration,
    loot_started: Duration,
    loot_seen: bool,
    loot_done: Option<Duration>,
    tally: Option<Tally>,
    closes: u32,
    saw_unlocked: bool,
    closed_at: Option<Duration>,
    wait_until: Duration,
    /// The wait is the re-lock wait, which a change of the setting moves.
    relock_wait: bool,
}

/// What the run reads each tick.
pub(super) struct Facts {
    pub hold: Option<&'static str>,
    /// The looter has the chest in hand.
    pub looting: bool,
    pub relock: Duration,
}

impl ChestKeys {
    pub(super) fn running(&self) -> bool {
        self.phase != Phase::Idle
    }

    pub(super) fn chest_id(&self) -> Option<u32> {
        self.chest.as_ref().map(|c| c.0)
    }

    /// The step the run waits on.
    pub(super) fn waiting_to_send(&self) -> bool {
        matches!(self.phase, Phase::KeyPending | Phase::OpenPending)
            || (self.phase == Phase::Looting && self.loot_done.is_some())
    }

    pub(super) fn pick_chest(&mut self, id: u32, name: &str) -> Result<(), String> {
        if self.running() {
            return Err("The chest looter is running: stop it first.".to_owned());
        }
        self.chest = Some((id, name.to_owned()));
        Ok(())
    }

    pub(super) fn pick_key(&mut self, id: u32, name: &str) -> Result<(), String> {
        if self.running() {
            return Err("The chest looter is running: stop it first.".to_owned());
        }
        self.key = Some((id, name.to_owned()));
        Ok(())
    }

    /// What was picked and how the run stands, for the window.
    pub(super) fn seen(&self) -> super::ChestSeen {
        super::ChestSeen {
            chest: self.chest.as_ref().map(|c| c.1.clone()),
            key: self.key.as_ref().map(|k| k.1.clone()),
            running: self.running(),
            line: self.status(),
            said: Vec::new(),
            looting: None,
        }
    }

    /// What was picked and how the run stands.
    pub(super) fn status(&self) -> String {
        let chest = self.chest.as_ref().map_or("no chest", |c| c.1.as_str());
        let key = self.key.as_ref().map_or("no key", |k| k.1.as_str());
        let doing = match self.phase {
            Phase::Idle => return format!("Chest looter: {chest}, {key}."),
            Phase::KeyPending | Phase::KeyOut => "Using the key on",
            Phase::OpenPending | Phase::OpenOut => "Opening",
            Phase::Looting => "Looting",
            Phase::Waiting => "Waiting to lock again:",
        };
        format!(
            "{doing} the {chest} with the {key}: {} looted.",
            self.looted
        )
    }

    pub(super) fn start(&mut self) -> Result<(), String> {
        if self.running() {
            return Err("The chest looter is already running.".to_owned());
        }
        if self.chest.is_none() {
            return Err("Pick a chest first.".to_owned());
        }
        if self.key.is_none() {
            return Err("Pick a key first.".to_owned());
        }
        let (chest, key) = (self.chest.take(), self.key.take());
        *self = Self {
            chest,
            key,
            phase: Phase::KeyPending,
            ..Self::default()
        };
        Ok(())
    }

    pub(super) fn finish(&mut self, why: &str, notes: &mut Vec<String>) {
        if !self.running() {
            return;
        }
        self.phase = Phase::Idle;
        self.sent = None;
        self.answer = None;
        notes.push(format!(
            "The chest looter stopped: {why} ({} looted).",
            self.looted
        ));
    }

    /// The server's lines of a key use.
    pub(super) fn line(&mut self, text: &str) {
        if !matches!(self.phase, Phase::KeyPending | Phase::KeyOut) {
            return;
        }
        for line in text.lines() {
            let line = line.trim();
            if line.to_ascii_lowercase().contains("has been unlocked") {
                self.unlocked_line = true;
            } else if line.starts_with("Your key is used up") {
                self.used_up = true;
                self.spent = true;
            } else if line.starts_with("Your key has ") && line.contains(" left") {
                self.spent = true;
            }
        }
    }

    pub(super) fn looted(&mut self, tally: Tally) {
        if self.phase == Phase::Looting && self.chest_id() == Some(tally.chest) {
            self.tally = Some(tally);
        }
    }

    pub(super) fn step_sent(&mut self, step: KeyStep, now: Duration) {
        self.sent = Some(now);
        self.answer = None;
        self.timed_out = false;
        match step {
            KeyStep::Key => {
                self.unlocked_line = false;
                self.phase = Phase::KeyOut;
            }
            KeyStep::Open => self.phase = Phase::OpenOut,
            KeyStep::Close => self.closes += 1,
        }
    }

    /// The server answered the step out; `failed` is its refusal, empty when none came.
    pub(super) fn answered(&mut self, failed: Option<&str>, now: Duration) {
        match failed {
            Some("") => self.timed_out = true,
            Some(why) => self.answer = Some((now, Some(code_of(why).unwrap_or(u32::MAX)))),
            None => self.answer = Some((now, None)),
        }
    }

    /// The step was stopped for a heal or a fight: it goes again.
    pub(super) fn stopped(&mut self) {
        self.sent = None;
        self.answer = None;
        match self.phase {
            Phase::KeyOut => {
                self.interrupted = true;
                self.phase = Phase::KeyPending;
            }
            Phase::OpenOut => self.phase = Phase::OpenPending,
            _ => {}
        }
    }

    /// The key to use: the one picked while it is carried, else another of its name.
    fn find_key<'a>(&self, inv: &'a Inventory, not: Option<u32>) -> Option<&'a Thing> {
        let (id, name) = self.key.as_ref()?;
        inv.carried()
            .find(|t| t.id == *id && Some(t.id) != not)
            .or_else(|| inv.carried().find(|t| &t.name == name && Some(t.id) != not))
    }

    fn probe_every(relock: Duration) -> u64 {
        relock.as_secs().clamp(PROBE_SHORTEST, PROBE_LONGEST)
    }

    fn wait(&mut self, until: Duration) {
        self.wait_until = until;
        self.relock_wait = false;
        self.phase = Phase::Waiting;
    }

    fn retry(&mut self, back: Phase, why: &str, now: Duration, notes: &mut Vec<String>) {
        self.timeouts += 1;
        if self.timeouts >= TIMEOUTS {
            self.finish(why, notes);
        } else {
            self.phase = back;
            self.next_try = now + RETRY;
        }
    }

    fn key_answer(
        &mut self,
        error: Option<u32>,
        at: Duration,
        facts: &Facts,
        now: Duration,
        notes: &mut Vec<String>,
    ) {
        let open_next = |s: &mut Self| {
            s.phase = Phase::OpenPending;
            s.next_try = (at + UNLOCK_SETTLE).max(now);
        };
        // Too busy may be the stopped use still going on.
        let interrupted = self.interrupted;
        if error != Some(TOO_BUSY) {
            self.interrupted = false;
        }
        match error {
            None => {
                self.key_uses += 1;
                self.busy = 0;
                self.unusable = 0;
                open_next(self);
            }
            // The first time the chest simply is not locked. After a looted chest it has not
            // reset yet: asked again later.
            Some(ALREADY_UNLOCKED) if !self.relock_expected || interrupted => open_next(self),
            Some(ALREADY_UNLOCKED) => {
                let every = Self::probe_every(facts.relock);
                let limit = (PROBES * PROBE_LONGEST).div_ceil(every);
                self.probes += 1;
                if self.probes > limit {
                    self.finish("the chest has not locked again", notes);
                } else {
                    self.wait(now + Duration::from_secs(every));
                }
            }
            Some(WRONG_KEY) => self.finish("that key does not fit the chest", notes),
            Some(NOT_A_LOCK) => self.finish("the chest cannot be unlocked with a key", notes),
            Some(IS_OPEN) => {
                self.open_elsewhere += 1;
                if self.open_elsewhere >= OPEN_ELSEWHERE {
                    self.finish("the chest stays open", notes);
                } else {
                    self.wait(now + Duration::from_secs(5));
                }
            }
            Some(UNUSABLE) => {
                // A world that says this of every key would have them swapped for ever.
                self.unusable += 1;
                if self.unusable >= REFUSALS {
                    self.finish("the server says your keys can't be used", notes);
                    return;
                }
                self.used_up = true;
                self.spent = true;
                self.phase = Phase::KeyPending;
                self.next_try = now + SEND_PAUSE;
            }
            Some(TOO_BUSY) => {
                self.busy += 1;
                if self.busy >= BUSY {
                    self.finish("the server keeps answering too busy", notes);
                } else {
                    self.phase = Phase::KeyPending;
                    self.next_try = now + BUSY_PAUSE;
                }
            }
            Some(_) => {
                self.refusals += 1;
                if self.refusals >= REFUSALS {
                    self.finish("the server refused the key", notes);
                } else {
                    self.phase = Phase::KeyPending;
                    self.next_try = now + RETRY;
                }
            }
        }
    }

    /// Move the run on by what the world shows.
    pub(super) fn tick(
        &mut self,
        inv: &Inventory,
        facts: &Facts,
        now: Duration,
        notes: &mut Vec<String>,
    ) {
        if !self.running() {
            return;
        }
        let Some(chest) = self
            .chest_id()
            .and_then(|id| inv.containers.iter().find(|c| c.id == id))
        else {
            let since = *self.gone_since.get_or_insert(now);
            if now.saturating_sub(since) >= GONE {
                self.finish("the chest is gone, or you left", notes);
            }
            return;
        };
        self.gone_since = None;
        if !matches!(self.phase, Phase::KeyPending | Phase::KeyOut)
            && chest.described
            && !chest.locked
        {
            self.saw_unlocked = true;
        }
        match self.phase {
            Phase::Idle => {}
            Phase::KeyPending => self.key_pending(inv, chest, facts, now, notes),
            Phase::KeyOut => {
                if let Some((at, error)) = self.answer {
                    if now.saturating_sub(at) >= LINE_SETTLE {
                        self.answer = None;
                        self.sent = None;
                        self.key_answer(error, at, facts, now, notes);
                    }
                } else if self.timed_out
                    || self
                        .sent
                        .is_some_and(|s| now.saturating_sub(s) >= ANSWER_MAX)
                {
                    self.retry(Phase::KeyPending, "the key use got no answer", now, notes);
                }
            }
            Phase::OpenPending => {
                if chest.open {
                    self.on_open(now);
                } else {
                    self.held(facts, now, notes);
                }
            }
            Phase::OpenOut => {
                if chest.open {
                    self.on_open(now);
                    return;
                }
                let failed = match self.answer {
                    Some((at, _)) => now.saturating_sub(at) >= OPEN_SETTLE,
                    None => {
                        self.timed_out
                            || self
                                .sent
                                .is_some_and(|s| now.saturating_sub(s) >= ANSWER_MAX)
                    }
                };
                if failed {
                    self.sent = None;
                    self.open_fails += 1;
                    if self.open_fails >= OPEN_FAILS {
                        self.finish("the chest would not open", notes);
                    } else {
                        self.phase = if self.key_uses == 0 || !self.unlocked_line {
                            Phase::KeyPending
                        } else {
                            Phase::OpenPending
                        };
                        self.next_try = now + BUSY_PAUSE;
                    }
                }
            }
            Phase::Looting => self.looting(inv, chest, facts, now, notes),
            Phase::Waiting => self.waiting(inv, chest, facts, now, notes),
        }
    }

    /// Whether something holds the next send; the run stops after a while of it.
    fn held(&mut self, facts: &Facts, now: Duration, notes: &mut Vec<String>) -> bool {
        let Some(why) = facts.hold else {
            self.hold_since = None;
            return false;
        };
        let since = *self.hold_since.get_or_insert(now);
        if now.saturating_sub(since) >= HOLD_MAX {
            self.finish(why, notes);
        }
        true
    }

    fn key_pending(
        &mut self,
        inv: &Inventory,
        chest: &Container,
        facts: &Facts,
        now: Duration,
        notes: &mut Vec<String>,
    ) {
        let not = self
            .used_up
            .then(|| self.key.as_ref().map(|k| k.0))
            .flatten();
        let Some(key) = self.find_key(inv, not).map(|k| (k.id, k.name.clone())) else {
            self.finish("you are out of keys", notes);
            return;
        };
        if self.key.as_ref().is_some_and(|k| k.0 != key.0) {
            // The last one was used up: keys are being spent.
            self.unspent = 0;
            self.used_up = false;
        }
        self.key = Some(key);
        if chest.distance > START_RANGE {
            self.finish("the chest is too far away", notes);
            return;
        }
        if self.held(facts, now, notes) {
            return;
        }
        // No key is spent while the loot would have nowhere to go.
        if self.key_uses == 0 && inv.free_slots() <= RESERVE {
            let since = *self.no_room_since.get_or_insert(now);
            if now.saturating_sub(since) >= NO_ROOM_MAX {
                self.finish("your packs are full", notes);
            }
        } else {
            self.no_room_since = None;
        }
    }

    fn on_open(&mut self, now: Duration) {
        self.sent = None;
        self.answer = None;
        self.opened_at = now;
        self.loot_started = now;
        self.loot_seen = false;
        self.loot_done = None;
        self.tally = None;
        self.closes = 0;
        self.timeouts = 0;
        self.phase = Phase::Looting;
    }

    fn looting(
        &mut self,
        inv: &Inventory,
        chest: &Container,
        facts: &Facts,
        now: Duration,
        notes: &mut Vec<String>,
    ) {
        if self.loot_done.is_none() {
            if self.tally.is_some() {
                self.loot_done = Some(now);
            } else if facts.looting {
                self.loot_seen = true;
                if now.saturating_sub(self.loot_started) >= LOOT_MAX {
                    self.finish("looting the chest took too long", notes);
                }
                return;
            } else if self.loot_seen && !chest.open {
                self.loot_done = Some(now);
            } else {
                if !self.loot_seen && now.saturating_sub(self.loot_started) >= LOOT_START {
                    self.finish("the chest was never looted", notes);
                }
                return;
            }
        }
        // Done with it: the chest is shut before the next key.
        let done = self.loot_done.unwrap_or(now);
        if chest.open && self.closes < 2 && now.saturating_sub(done) < AFTER_LOOT_MAX * 2 {
            return;
        }
        self.cycle(inv, chest, now, notes);
    }

    /// One chest looted.
    fn cycle(
        &mut self,
        inv: &Inventory,
        chest: &Container,
        now: Duration,
        notes: &mut Vec<String>,
    ) {
        self.looted += 1;
        self.probes = 0;
        self.open_elsewhere = 0;
        self.relock_expected = true;
        if self.spent || self.used_up {
            self.unspent = 0;
        } else {
            self.unspent += 1;
        }
        let name = self
            .chest
            .as_ref()
            .map_or("chest", |c| c.1.as_str())
            .to_owned();
        if let Some(t) = self.tally.take() {
            if t.wanted > 0 && t.taken == 0 {
                self.starved += 1;
                if self.starved >= STARVED {
                    self.finish(
                        &format!(
                            "{STARVED} chests in a row had loot you want (such as the {}) and none could be taken",
                            t.first
                        ),
                        notes,
                    );
                    return;
                }
            } else {
                self.starved = 0;
            }
        }
        notes.push(format!("Looted the {name} ({} so far).", self.looted));
        let not = self
            .used_up
            .then(|| self.key.as_ref().map(|k| k.0))
            .flatten();
        let Some(key) = self.find_key(inv, not).map(|k| (k.id, k.name.clone())) else {
            self.finish("you are out of keys", notes);
            return;
        };
        if self.key.as_ref().is_some_and(|k| k.0 != key.0) {
            self.unspent = 0;
        }
        self.key = Some(key);
        if self.unspent >= MOST_UNSPENT {
            self.finish("no key has been spent for a long run of chests", notes);
            return;
        }
        self.used_up = false;
        self.spent = false;
        self.unlocked_line = false;
        self.key_uses = 0;
        self.open_fails = 0;
        self.loot_done = Some(now);
        self.closed_at = (!chest.open).then_some(now);
        self.wait_until = Duration::MAX;
        self.relock_wait = true;
        self.phase = Phase::Waiting;
    }

    fn waiting(
        &mut self,
        inv: &Inventory,
        chest: &Container,
        facts: &Facts,
        now: Duration,
        notes: &mut Vec<String>,
    ) {
        if self.find_key(inv, None).is_none() {
            self.finish("you are out of keys", notes);
            return;
        }
        if self.closed_at.is_none() && !chest.open {
            self.closed_at = Some(now);
        }
        let done = self.loot_done.unwrap_or(now);
        let closed = self.closed_at.map_or(done + AFTER_LOOT_MAX, |c| {
            (c + CLOSE_SETTLE).min(done + AFTER_LOOT_MAX)
        });
        if self.relock_wait {
            self.wait_until = closed.max(self.opened_at + facts.relock);
        }
        let again = now >= self.wait_until
            || (chest.described
                && chest.locked
                // Read unlocked and now locked: it has reset.
                && ((self.saw_unlocked && now >= closed)
                    || (self.probes == 0 && now >= self.opened_at + MIN_RELOCK)));
        if again {
            self.saw_unlocked = false;
            self.phase = Phase::KeyPending;
        }
    }
}

impl RynthLoot {
    /// Why the chest looter may send nothing now.
    fn chest_hold(inv: &Inventory, view: &View<'_>) -> Option<&'static str> {
        if view.world.portal_space {
            Some("you are in portal space")
        } else if view.world.threat.engaged() {
            Some("a fight is on")
        } else if !inv.ready || inv.busy {
            Some("the client is busy")
        } else {
            None
        }
    }

    pub(super) fn chest_tick(&mut self, inv: &Inventory, view: &View<'_>) {
        let looting = self
            .claim
            .as_ref()
            .is_some_and(|c| Some(c.id) == self.chest_keys.chest_id());
        let facts = Facts {
            hold: Self::chest_hold(inv, view),
            looting,
            relock: Duration::from_secs(u64::from(self.settings.chest_relock_seconds)),
        };
        for line in &view.world.loot_lines {
            self.chest_keys.line(line);
        }
        self.chest_keys.tick(inv, &facts, view.now, &mut self.notes);
    }

    /// The chest looter's next send, when it has one due.
    pub(super) fn chest_job(&self, inv: &Inventory, view: &View<'_>) -> Option<Job> {
        let k = &self.chest_keys;
        let now = view.now;
        if !k.waiting_to_send() || now < k.next_try || Self::chest_hold(inv, view).is_some() {
            return None;
        }
        let chest = k
            .chest_id()
            .and_then(|id| inv.containers.iter().find(|c| c.id == id))?;
        let (command, step, domain, what) = match k.phase {
            Phase::KeyPending => {
                if k.key_uses == 0 && inv.free_slots() <= RESERVE {
                    return None;
                }
                let key = k.find_key(inv, None)?;
                (
                    Command::UseOn {
                        item: key.id,
                        target: chest.id,
                    },
                    KeyStep::Key,
                    AutoDomain::Craft,
                    format!("using the {} on the {}", key.name, chest.name),
                )
            }
            Phase::OpenPending if !chest.open => (
                Command::Use(chest.id),
                KeyStep::Open,
                AutoDomain::Loot,
                format!("opening the {}", chest.name),
            ),
            Phase::Looting if chest.open && k.closes < 2 => (
                Command::Use(chest.id),
                KeyStep::Close,
                AutoDomain::Loot,
                format!("shutting the {}", chest.name),
            ),
            _ => return None,
        };
        Some(Job {
            command,
            kind: ActionKind::Use,
            domain,
            what,
            extra: Extra::Chest(step),
        })
    }
}

#[cfg(test)]
mod interrupted {
    use super::*;

    #[test]
    fn already_unlocked_after_a_stopped_key_use_opens_the_chest() {
        let now = Duration::from_secs(10);
        let facts = Facts {
            hold: None,
            looting: false,
            relock: Duration::from_secs(125),
        };
        let mut run = ChestKeys {
            phase: Phase::KeyPending,
            relock_expected: true,
            ..ChestKeys::default()
        };
        run.step_sent(KeyStep::Key, now);
        run.stopped();
        run.step_sent(KeyStep::Key, now);
        run.key_answer(Some(TOO_BUSY), now, &facts, now, &mut Vec::new());
        run.step_sent(KeyStep::Key, now);
        run.key_answer(Some(ALREADY_UNLOCKED), now, &facts, now, &mut Vec::new());
        assert!(run.phase == Phase::OpenPending);
    }
}
