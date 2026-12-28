//! An item run: a list of moves, gives, drops and stack merges of the player's own items, sent
//! one at a time as Loot All sends its moves.
//!
//! Each step waits for the inventory lock to clear, which is the server's answer to the one
//! before. A move joins a stack of the same thing in its pack when there is room, and takes a new
//! place only for what is left. A step whose item is gone or no longer carried is passed over, and
//! so is one the server refuses. A give stops when its person is gone, and a move when its pack is
//! full, though a sort or tidy leaves that item where it is and goes on. A tidy stops at the first
//! refusal, and when the player goes into combat.
//!
//! A learning run reads spell scrolls instead. A read takes no lock, so each waits for the game's
//! `UseDone`, which comes after the reading is over. A scroll whose spell is known by then is
//! passed over, and so is one the game refuses (its own chat line says why). It stops on combat,
//! death and teleporting.
//!
//! A chest run tidies the open chest and its packs, or deposits carried items on the stacks there
//! ([`crate::inventory::chest`]). It ends when the chest closes, on combat, death and teleporting. A step the
//! server is too busy for goes again a few times.

use std::collections::VecDeque;

use pyreal_client_contract::view::{ItemRunKind, ItemRunProgress, ItemStep};
use pyreal_primitives::{ObjectId, ServerTime};

use super::chest::{deposit_line, Deposited, Joined};
use super::requests::FEEDBACK_CHANNEL;
use super::scrolls::scroll_spell;
use super::SplitState;
use crate::world::World;
use crate::{Notice, NoticeSink, RequestSink};

/// Where an item stood when its step was sent: its container, its wielder and its stack.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Place {
    container: Option<ObjectId>,
    wielder: Option<ObjectId>,
    stack: Option<u16>,
}

/// A run the player (or a rule) started.
#[derive(Debug, Clone, PartialEq)]
pub struct ItemRun {
    pub kind: ItemRunKind,
    steps: VecDeque<ItemStep>,
    total: u32,
    done: u32,
    /// Steps passed over: the item was gone, or the server refused.
    skipped: u32,
    /// The step the server has not answered yet, and where its item stood when it was sent.
    waiting_on: Option<(ItemStep, Place)>,
    /// The place the next arrange step puts its item at, and in which pack.
    arranged: u32,
    arranging: Option<ObjectId>,
    /// The open chest a chest run works in.
    chest: Option<ObjectId>,
    /// The reason the server gave for refusing the step that is out, in a chest run.
    refusal: Option<u32>,
    /// The stack the last step joined, until its new size is known, in a chest run.
    joined: Option<Joined>,
    deposited: Deposited,
    /// The scroll being read, while the game has not answered.
    reading: Option<Reading>,
    /// Nothing is sent before this, so the game has let the last step go.
    wait_until: Option<ServerTime>,
    /// Too-busy answers to the step at the head of the run.
    busy_tries: u8,
    /// Spells learned.
    learned: u32,
    /// Why the run is to end at its next step, said from outside.
    stop: Option<ItemRunEnd>,
}

/// A read the game has not answered yet.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Reading {
    item: ObjectId,
    spell: u32,
    /// `UseDone`s seen when it was sent.
    uses_done: u32,
    sent: ServerTime,
    /// The game said it was too busy: Empyrean says so for a carried scroll with a weenie error
    /// and a plain `UseDone`.
    busy: bool,
}

/// How long a read waits for its `UseDone` before it counts as refused, in seconds.
const READ_TIMEOUT: f64 = 15.0;
/// The pause after an answer before the next read, in seconds.
const READ_GAP: f64 = 0.3;
/// Too-busy answers before a scroll is passed over.
const BUSY_TRIES: u8 = 3;
/// `WeenieError::YoureTooBusy`.
const YOURE_TOO_BUSY: u32 = 0x001D;
/// `WeenieError::ActionCancelled` and `CantGetThere`: the walk to the chest was cut short.
const ACTION_CANCELLED: u32 = 0x0036;
const CANT_GET_THERE: u32 = 0x0037;
/// `WeenieError::TheContainerIsClosed`.
const CONTAINER_CLOSED: u32 = 0x03EE;
/// The pause after a too-busy answer in a chest run, in seconds, and how many go again.
const CHEST_BUSY_GAP: f64 = 0.75;
const CHEST_BUSY_TRIES: u8 = 4;

/// Why a run ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ItemRunEnd {
    Done,
    /// The person a give was for is gone; their name.
    TargetGone(String),
    /// The pack a move was for has no room; its name.
    PackFull(String),
    /// The player left the world.
    LeftWorld,
    /// The player went into combat while tidying, learning or depositing.
    Combat,
    /// The server refused a step of a tidy.
    Refused,
    /// The player died while learning or at a chest.
    Died,
    /// The player teleported while learning or at a chest.
    Teleported,
    /// The chest closed.
    ChestClosed,
    /// The player moved away as the character went to the chest.
    WalkedOff,
}

impl World {
    /// Start a run of `steps`. Answers whether it started: not while Loot All or another run
    /// goes, nor with nothing to do, nor a chest run without a chest to store things in open.
    pub fn start_item_run(&mut self, kind: ItemRunKind, steps: Vec<ItemStep>) -> bool {
        if steps.is_empty()
            || self.player.is_none()
            || self.loot_all.is_some()
            || self.item_run.is_some()
        {
            return false;
        }
        let over_chest = matches!(kind, ItemRunKind::TidyChest | ItemRunKind::Deposit);
        let chest = self.open_store().filter(|_| over_chest);
        if over_chest && chest.is_none() {
            return false;
        }
        self.item_run = Some(ItemRun {
            kind,
            total: u32::try_from(steps.len()).unwrap_or(u32::MAX),
            steps: steps.into(),
            done: 0,
            skipped: 0,
            waiting_on: None,
            arranged: 0,
            arranging: None,
            chest,
            refusal: None,
            joined: None,
            deposited: Deposited::default(),
            reading: None,
            wait_until: None,
            busy_tries: 0,
            learned: 0,
            stop: None,
        });
        true
    }

    /// End a learning or chest run at its next step, for `end` (a death or a teleport).
    pub fn interrupt_item_run(&mut self, end: ItemRunEnd) {
        if let Some(run) = self
            .item_run
            .as_mut()
            .filter(|r| r.kind == ItemRunKind::Learn || r.chest.is_some())
        {
            run.stop.get_or_insert(end);
        }
    }

    /// Stop the run. The step already sent is the server's to answer.
    pub fn stop_item_run(&mut self) {
        self.item_run = None;
    }

    /// How far the run has got, while one goes.
    #[must_use]
    pub fn item_run_progress(&self) -> Option<ItemRunProgress> {
        self.item_run.as_ref().map(|r| ItemRunProgress {
            kind: r.kind,
            done: r.done + r.skipped,
            total: r.total,
        })
    }

    /// One frame of the run: note the answer to the last step, then send the next one.
    pub fn item_run_step(
        &mut self,
        req: &mut dyn RequestSink,
        out: &mut dyn NoticeSink,
        now: ServerTime,
    ) -> Option<ItemRunEnd> {
        self.item_run.as_ref()?;
        let Some(player) = self.player else {
            return Some(self.end_item_run(out, ItemRunEnd::LeftWorld));
        };
        if let Some(end) = self.item_run.as_mut()?.stop.take() {
            return Some(self.end_item_run(out, end));
        }
        let kind = self.item_run.as_ref()?.kind;
        let chest = self.item_run.as_ref()?.chest;
        if chest.is_some() && chest != self.ground_object {
            return Some(self.end_item_run(out, ItemRunEnd::ChestClosed));
        }
        let tidy = matches!(kind, ItemRunKind::Tidy | ItemRunKind::TidyChest);
        if (tidy || matches!(kind, ItemRunKind::Learn | ItemRunKind::Deposit)) && self.in_combat() {
            return Some(self.end_item_run(out, ItemRunEnd::Combat));
        }
        if kind == ItemRunKind::Learn {
            return self.learn_step(req, out, player, now);
        }
        if !self.request_lock.is_idle() {
            return None;
        }
        if chest.is_some() {
            if let Some(end) = self.chest_refusal(now) {
                return Some(self.end_item_run(out, end));
            }
            let run = self.item_run.as_ref()?;
            let joining = run
                .joined
                .as_ref()
                .is_some_and(|j| self.still_joining(j, now));
            if joining || run.wait_until.is_some_and(|t| now.0 < t.0) {
                return None;
            }
        }
        let waiting = self.item_run.as_mut()?.waiting_on.take();
        if let Some((ItemStep::Arrange { item, container }, _)) = waiting {
            let at = self.index_in(container, item);
            let run = self.item_run.as_mut()?;
            if at == usize::try_from(run.arranged).ok() {
                run.done += 1;
                run.arranged += 1;
            } else if tidy {
                return Some(self.end_item_run(out, ItemRunEnd::Refused));
            } else {
                run.skipped += 1;
            }
        } else if let Some((step, was)) = waiting {
            let now_at = self.place_of(step.item());
            let run = self.item_run.as_mut()?;
            if matches!(step, ItemStep::Deposit { .. }) {
                let had = u32::from(was.stack.unwrap_or(1).max(1));
                match now_at {
                    None => run.deposited.moved += had,
                    // Used up: the server removed it, and the client knows it a while longer.
                    Some(at) if at.container.is_none() && at.wielder.is_none() => {
                        run.deposited.moved += had;
                    }
                    Some(at) if at == was => run.deposited.refused += 1,
                    Some(at) if at.container == was.container => {
                        run.deposited.moved += had.saturating_sub(u32::from(at.stack.unwrap_or(1)));
                    }
                    Some(_) => {}
                }
            }
            match now_at {
                // Refused: the item has not moved.
                Some(at) if at == was && tidy => {
                    return Some(self.end_item_run(out, ItemRunEnd::Refused));
                }
                Some(at) if at == was => run.skipped += 1,
                // Merged in part on the way: the rest is tried again.
                Some(at)
                    if at.container == was.container
                        && at.wielder == was.wielder
                        && at.stack < was.stack
                        && !matches!(step, ItemStep::Merge { .. }) =>
                {
                    run.steps.push_front(step);
                }
                _ => run.done += 1,
            }
        }
        loop {
            let run = self.item_run.as_mut()?;
            let Some(step) = run.steps.pop_front() else {
                return Some(self.end_item_run(out, ItemRunEnd::Done));
            };
            let item = step.item();
            let in_reach = |id| match (kind, chest) {
                (ItemRunKind::TidyChest, Some(chest)) => self.in_chest(chest, id),
                _ => self.carries(player, id),
            };
            if !in_reach(item) {
                self.item_run.as_mut()?.skipped += 1;
                continue;
            }
            let Some(was) = self.place_of(item) else {
                self.item_run.as_mut()?.skipped += 1;
                continue;
            };
            let whole = SplitState::whole_stack(was.stack.map_or(1, u32::from));
            let sent = match step {
                ItemStep::Move { container, .. } => {
                    if was.container == Some(container) {
                        self.item_run.as_mut()?.skipped += 1;
                        continue;
                    }
                    // Onto a stack of the same thing in that pack first; the rest is tried again.
                    if let Some((into, amount)) = self.stack_to_join(item, container) {
                        self.attempt_merge(req, out, item, into, amount, now, true)
                    } else if !self.will_item_fit_in_container(item, container, whole) {
                        if matches!(kind, ItemRunKind::Sort | ItemRunKind::Tidy) {
                            // Sorting and tidying leave what has no room where it is, quietly.
                            self.item_run.as_mut()?.skipped += 1;
                            continue;
                        }
                        let name = self.name_of(container, "pack");
                        return Some(self.end_item_run(out, ItemRunEnd::PackFull(name)));
                    } else {
                        self.attempt_put_in_container(req, out, item, container, 0, now, true)
                    }
                }
                ItemStep::Give { target, .. } => {
                    if self.weenie(target).is_none_or(|w| w.marked_for_deletion) {
                        let name = self.name_of(target, "they");
                        return Some(self.end_item_run(out, ItemRunEnd::TargetGone(name)));
                    }
                    let amount = u32::from(was.stack.unwrap_or(1)).max(1);
                    self.attempt_give(req, out, item, target, amount, now, true)
                }
                ItemStep::Drop { .. } => self.attempt_put_in_3d(req, out, item, now, true),
                ItemStep::Merge { into, .. } => {
                    if !in_reach(into) || self.is_merge_attempt_legal(item, into).is_err() {
                        self.item_run.as_mut()?.skipped += 1;
                        continue;
                    }
                    // As much as fits: a server refuses a merge that would overfill the stack.
                    let room = self.weenie(into).map_or(0, |d| {
                        d.pwd
                            .max_stack_size
                            .unwrap_or(0)
                            .saturating_sub(d.pwd.stack_size.unwrap_or(0))
                    });
                    let amount = was.stack.unwrap_or(1).clamp(1, room.max(1));
                    let joined = chest.map(|_| self.joining(into, now));
                    self.item_run.as_mut()?.joined = joined;
                    self.attempt_merge(req, out, item, into, u32::from(amount), now, true)
                }
                ItemStep::Deposit { .. } => {
                    let Some(chest) = chest.filter(|_| self.can_deposit(item)) else {
                        self.item_run.as_mut()?.skipped += 1;
                        continue;
                    };
                    let Some((into, amount)) = self.deposit_target(item, chest) else {
                        let run = self.item_run.as_mut()?;
                        run.deposited.left += u32::from(was.stack.unwrap_or(1).max(1));
                        run.done += 1;
                        continue;
                    };
                    let joined = self.joining(into, now);
                    self.item_run.as_mut()?.joined = Some(joined);
                    self.attempt_merge(req, out, item, into, amount, now, true)
                }
                // A read belongs to a learning run.
                ItemStep::Read { .. } => {
                    self.item_run.as_mut()?.skipped += 1;
                    continue;
                }
                ItemStep::Arrange { container, .. } => {
                    let at = self.index_in(container, item);
                    let run = self.item_run.as_mut()?;
                    if run.arranging != Some(container) {
                        run.arranging = Some(container);
                        run.arranged = 0;
                    }
                    let next = run.arranged;
                    match at {
                        // No longer in that pack: merged away, or moved.
                        None => {
                            run.skipped += 1;
                            continue;
                        }
                        Some(i) if usize::try_from(next).ok() == Some(i) => {
                            run.done += 1;
                            run.arranged += 1;
                            continue;
                        }
                        Some(_) => {}
                    }
                    self.attempt_put_in_container(req, out, item, container, next, now, true)
                }
            };
            let run = self.item_run.as_mut()?;
            if sent.is_ok() {
                run.waiting_on = Some((step, was));
            } else {
                // Not ready (an attack, say): the step waits for a later frame.
                run.steps.push_front(step);
            }
            return None;
        }
    }

    /// Read the refusal of a chest run's step, when the server refused it: too busy puts it back
    /// to go again after a moment, and the end of the run is answered for a chest out of reach.
    fn chest_refusal(&mut self, now: ServerTime) -> Option<ItemRunEnd> {
        let run = self.item_run.as_mut()?;
        let refusal = run.refusal.take();
        let (step, was) = run.waiting_on?;
        let arranged = usize::try_from(run.arranged).ok();
        let refused = match step {
            ItemStep::Arrange { item, container } => self.index_in(container, item) != arranged,
            _ => self.place_of(step.item()) == Some(was),
        };
        let run = self.item_run.as_mut()?;
        if !refused {
            run.busy_tries = 0;
            return None;
        }
        run.joined = None;
        match refusal {
            Some(YOURE_TOO_BUSY) if run.busy_tries < CHEST_BUSY_TRIES => {
                run.busy_tries += 1;
                run.waiting_on = None;
                run.steps.push_front(step);
                run.wait_until = Some(ServerTime(now.0 + CHEST_BUSY_GAP));
                None
            }
            Some(ACTION_CANCELLED | CANT_GET_THERE) => Some(ItemRunEnd::WalkedOff),
            Some(CONTAINER_CLOSED) => Some(ItemRunEnd::ChestClosed),
            _ => {
                run.busy_tries = 0;
                None
            }
        }
    }

    /// Note a refusal while a chest run's step is out. The first reason given is kept, but one the
    /// attempt-failed leaves blank says nothing.
    pub fn note_chest_refusal(&mut self, reason: u32) {
        if let Some(run) = self
            .item_run
            .as_mut()
            .filter(|r| r.chest.is_some() && r.waiting_on.is_some() && reason != 0)
        {
            run.refusal.get_or_insert(reason);
        }
    }

    /// A weenie error `code` while a read is out: too busy reads the scroll again.
    pub fn note_read_refusal(&mut self, code: u32) {
        if let Some(r) = self.item_run.as_mut().and_then(|r| r.reading.as_mut()) {
            r.busy |= code == YOURE_TOO_BUSY;
        }
    }

    /// One frame of a learning run: note the answer to the last read, then send the next one.
    fn learn_step(
        &mut self,
        req: &mut dyn RequestSink,
        out: &mut dyn NoticeSink,
        player: ObjectId,
        now: ServerTime,
    ) -> Option<ItemRunEnd> {
        let uses_done = self.magic.uses_done;
        if let Some(r) = self.item_run.as_ref()?.reading {
            let answered = uses_done != r.uses_done;
            if !answered && now.0 - r.sent.0 < READ_TIMEOUT {
                return None;
            }
            let busy = answered && (r.busy || self.magic.last_use_error == YOURE_TOO_BUSY);
            let known = self.knows_spell(r.spell) == Some(true);
            let run = self.item_run.as_mut()?;
            run.reading = None;
            run.wait_until = Some(ServerTime(now.0 + READ_GAP));
            if known {
                run.learned += 1;
                run.done += 1;
                run.busy_tries = 0;
            } else if busy && run.busy_tries < BUSY_TRIES {
                run.busy_tries += 1;
                run.steps.push_front(ItemStep::Read { item: r.item });
            } else {
                // Refused: the game's own line says why.
                run.skipped += 1;
                run.busy_tries = 0;
            }
        }
        if self
            .item_run
            .as_ref()?
            .wait_until
            .is_some_and(|t| now.0 < t.0)
        {
            return None;
        }
        loop {
            let run = self.item_run.as_mut()?;
            let Some(step) = run.steps.pop_front() else {
                return Some(self.end_item_run(out, ItemRunEnd::Done));
            };
            let item = step.item();
            let spell = self.weenie(item).and_then(|w| scroll_spell(&w.pwd));
            let Some(spell) = spell.filter(|_| self.carries(player, item)) else {
                self.item_run.as_mut()?.skipped += 1;
                continue;
            };
            match self.knows_spell(spell) {
                // Learned since the run was planned: a second copy, say.
                Some(true) => {
                    self.item_run.as_mut()?.skipped += 1;
                    continue;
                }
                Some(false) => {}
                None => {
                    self.item_run.as_mut()?.steps.push_front(step);
                    return None;
                }
            }
            if self.ready_for_inventory_request().is_err() {
                self.item_run.as_mut()?.steps.push_front(step);
                return None;
            }
            self.departure = Some(crate::world::Departure::Used(item));
            let split = self.split;
            let sent = self.use_object(req, out, item, split, now);
            let run = self.item_run.as_mut()?;
            match sent {
                super::use_object::UseOutcome::UseEventSent => {
                    run.reading = Some(Reading {
                        item,
                        spell,
                        uses_done,
                        sent: now,
                        busy: false,
                    });
                }
                super::use_object::UseOutcome::Throttled | super::use_object::UseOutcome::Busy => {
                    run.steps.push_front(step);
                }
                _ => run.skipped += 1,
            }
            return None;
        }
    }

    /// Where `item` stands now, while the client knows it.
    fn place_of(&self, item: ObjectId) -> Option<Place> {
        self.weenie(item).map(|w| Place {
            container: w.pwd.container_id.filter(|c| c.0 != 0),
            wielder: w.pwd.wielder_id.filter(|c| c.0 != 0),
            stack: w.pwd.stack_size,
        })
    }

    /// Where `item` stands among the loose items of `container`.
    fn index_in(&self, container: ObjectId, item: ObjectId) -> Option<usize> {
        self.inventory(container)?
            .items
            .iter()
            .position(|i| *i == item)
    }

    /// The first stack in `container` that `item` can merge into, and how much of it fits.
    fn stack_to_join(&self, item: ObjectId, container: ObjectId) -> Option<(ObjectId, u32)> {
        let stack = u32::from(self.weenie(item)?.pwd.stack_size.unwrap_or(1).max(1));
        self.inventory(container)?
            .items
            .iter()
            .filter(|c| self.is_merge_attempt_legal(item, **c).is_ok())
            .find_map(|c| {
                let d = &self.weenie(*c)?.pwd;
                let room = d
                    .max_stack_size
                    .unwrap_or(0)
                    .saturating_sub(d.stack_size.unwrap_or(0));
                (room > 0).then(|| (*c, stack.min(u32::from(room))))
            })
    }

    /// Whether the player is in a combat stance or attacking.
    fn in_combat(&self) -> bool {
        self.attack_in_progress
            || self.combat.combat_mode as u32 & crate::combat::CombatMode::COMBAT != 0
    }

    /// Whether `player` carries `item` in the main pack or a side pack, not worn.
    fn carries(&self, player: ObjectId, item: ObjectId) -> bool {
        let Some(w) = self.weenie(item) else {
            return false;
        };
        if w.pwd.wielder_id.is_some_and(|c| c.0 != 0) {
            return false;
        }
        match w.pwd.container_id.filter(|c| c.0 != 0) {
            Some(c) if c == player => true,
            Some(c) => self
                .weenie(c)
                .is_some_and(|p| p.pwd.container_id == Some(player)),
            None => false,
        }
    }

    fn name_of(&self, id: ObjectId, otherwise: &str) -> String {
        self.weenie(id)
            .map(|w| w.pwd.name.clone())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| otherwise.to_owned())
    }

    fn end_item_run(&mut self, out: &mut dyn NoticeSink, end: ItemRunEnd) -> ItemRunEnd {
        let Some(run) = self.item_run.take() else {
            return end;
        };
        let verb = match run.kind {
            ItemRunKind::Move => Some(("Moving", "moved")),
            ItemRunKind::Give => Some(("Giving", "given")),
            ItemRunKind::Drop => Some(("Dropping", "dropped")),
            // Sorting and tidying are quiet: what they could not move stays where it is.
            ItemRunKind::Sort | ItemRunKind::Tidy | ItemRunKind::TidyChest | ItemRunKind::Learn => {
                None
            }
            // Its one line says what went and what stayed.
            ItemRunKind::Deposit => None,
        };
        let text = verb.and_then(|(going, gone)| match &end {
            ItemRunEnd::PackFull(pack) => {
                Some(format!("{going} stopped because the {pack} is full."))
            }
            ItemRunEnd::TargetGone(name) => {
                Some(format!("{going} stopped because {name} is no longer here."))
            }
            ItemRunEnd::Done if run.skipped == 1 => Some(format!("1 item could not be {gone}.")),
            ItemRunEnd::Done if run.skipped > 1 => {
                Some(format!("{} items could not be {gone}.", run.skipped))
            }
            _ => None,
        });
        let learning = run.kind == ItemRunKind::Learn;
        let depositing = run.kind == ItemRunKind::Deposit;
        let text = text.or_else(|| match end {
            _ if depositing => Some(deposit_line(&end, run.deposited)),
            ItemRunEnd::Done if learning => Some(match run.learned {
                0 => "No new spells were learned.".into(),
                1 => "Learned 1 new spell.".into(),
                n => format!("Learned {n} new spells."),
            }),
            ItemRunEnd::Combat if learning => {
                Some("Learning stopped because you went into combat.".into())
            }
            ItemRunEnd::Died if learning => Some("Learning stopped because you died.".into()),
            ItemRunEnd::Teleported if learning => {
                Some("Learning stopped because you teleported.".into())
            }
            ItemRunEnd::Combat => Some("Tidy Pack stopped because you went into combat.".into()),
            ItemRunEnd::Refused => {
                Some("Tidy Pack stopped because the game refused a move.".into())
            }
            _ => None,
        });
        if let Some(text) = text {
            out.emit(Notice::DisplayString {
                channel: FEEDBACK_CHANNEL,
                text,
                feedback: pyreal_client_contract::feedback::Feedback::LOCAL,
            });
        }
        end
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{RecordingRequests, RecordingSink, Request};
    use pyreal_protocol::types::{ContentProfile, PublicWeenieDesc};

    const PLAYER: ObjectId = ObjectId(1);
    const SACK: ObjectId = ObjectId(2);
    const CRIER: ObjectId = ObjectId(9);
    const NOW: ServerTime = ServerTime(1.0);

    /// A player with a sack of `sack_slots` slots, carrying `items` in the main pack, and a Town
    /// Crier nearby.
    fn player_with(items: &[u32], sack_slots: u8) -> World {
        let mut w = World::new();
        let mut add = |id: ObjectId, pwd: PublicWeenieDesc| {
            let mut wn = crate::weenie::Weenie::new(id);
            wn.pwd = pwd;
            wn.valid = true;
            w.tables.weenies.insert(id, wn);
        };
        add(
            PLAYER,
            PublicWeenieDesc {
                items_capacity: Some(102),
                containers_capacity: Some(7),
                ..PublicWeenieDesc::default()
            },
        );
        add(
            SACK,
            PublicWeenieDesc {
                name: "Sack".into(),
                items_capacity: Some(sack_slots),
                container_id: Some(PLAYER),
                bitfield: pyreal_rules::weenie::bitfield::OPENABLE,
                ..PublicWeenieDesc::default()
            },
        );
        add(
            CRIER,
            PublicWeenieDesc {
                name: "Town Crier".into(),
                ..PublicWeenieDesc::default()
            },
        );
        for id in items {
            add(
                ObjectId(*id),
                PublicWeenieDesc {
                    container_id: Some(PLAYER),
                    stack_size: Some(1),
                    ..PublicWeenieDesc::default()
                },
            );
        }
        w.player = Some(PLAYER);
        let contents: Vec<_> = items
            .iter()
            .map(|id| ContentProfile {
                iid: ObjectId(*id),
                container_properties: 0,
            })
            .collect();
        w.view_object_contents(PLAYER, &contents, &mut RecordingSink::default());
        w.view_object_contents(SACK, &[], &mut RecordingSink::default());
        w
    }

    /// The server's yes: the lock lets go and the item is somewhere else.
    fn answered(w: &mut World, item: ObjectId, to: Option<ObjectId>) {
        w.weenie_mut(item).unwrap().pwd.container_id = to;
        w.request_lock.clear();
    }

    fn sent(req: &RecordingRequests) -> Vec<(&'static str, ObjectId)> {
        req.0
            .iter()
            .filter_map(|r| match r {
                Request::PutItemInContainer(m) => Some(("move", m.item)),
                Request::GiveObjectRequest(m) => Some(("give", m.item)),
                Request::DropItem(m) => Some(("drop", m.item)),
                Request::StackableMerge(m) => Some(("merge", m.merge_from)),
                _ => None,
            })
            .collect()
    }

    fn lines(out: &RecordingSink) -> Vec<String> {
        out.0
            .iter()
            .filter_map(|n| match n {
                Notice::DisplayString { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect()
    }

    fn moves(items: &[u32]) -> Vec<ItemStep> {
        items
            .iter()
            .map(|i| ItemStep::Move {
                item: ObjectId(*i),
                container: SACK,
            })
            .collect()
    }

    #[test]
    fn an_item_run_sends_one_step_and_waits_for_the_answer() {
        let mut w = player_with(&[60, 61], 24);
        let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
        assert!(w.start_item_run(ItemRunKind::Move, moves(&[60, 61])));
        assert_eq!(w.item_run_step(&mut req, &mut out, NOW), None);
        assert_eq!(sent(&req), [("move", ObjectId(60))]);
        // Nothing more goes until the server answers.
        assert_eq!(w.item_run_step(&mut req, &mut out, NOW), None);
        assert_eq!(sent(&req).len(), 1);
        answered(&mut w, ObjectId(60), Some(SACK));
        w.item_run_step(&mut req, &mut out, NOW);
        assert_eq!(sent(&req), [("move", ObjectId(60)), ("move", ObjectId(61))]);
        assert_eq!(
            w.item_run_progress().map(|p| (p.done, p.total)),
            Some((1, 2))
        );
        answered(&mut w, ObjectId(61), Some(SACK));
        assert_eq!(
            w.item_run_step(&mut req, &mut out, NOW),
            Some(ItemRunEnd::Done)
        );
        assert!(w.item_run_progress().is_none());
        assert!(lines(&out).is_empty(), "{:?}", lines(&out));
    }

    #[test]
    fn an_item_run_passes_over_refused_and_missing_items_and_says_how_many() {
        let mut w = player_with(&[60, 61], 24);
        let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
        let mut steps = vec![ItemStep::Drop { item: ObjectId(77) }];
        steps.extend([60, 61].map(|i| ItemStep::Drop { item: ObjectId(i) }));
        w.start_item_run(ItemRunKind::Drop, steps);
        w.item_run_step(&mut req, &mut out, NOW);
        // Refused: the lock lets go and the item stays.
        w.request_lock.clear();
        w.item_run_step(&mut req, &mut out, NOW);
        answered(&mut w, ObjectId(61), None);
        assert_eq!(
            w.item_run_step(&mut req, &mut out, NOW),
            Some(ItemRunEnd::Done)
        );
        assert_eq!(sent(&req), [("drop", ObjectId(60)), ("drop", ObjectId(61))]);
        assert_eq!(lines(&out), ["2 items could not be dropped."]);
    }

    #[test]
    fn a_give_run_stops_when_its_person_is_gone() {
        let mut w = player_with(&[60, 61], 24);
        let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
        let steps = [60, 61]
            .map(|i| ItemStep::Give {
                item: ObjectId(i),
                target: CRIER,
            })
            .to_vec();
        w.start_item_run(ItemRunKind::Give, steps);
        w.item_run_step(&mut req, &mut out, NOW);
        answered(&mut w, ObjectId(60), Some(CRIER));
        w.weenie_mut(CRIER).unwrap().marked_for_deletion = true;
        assert_eq!(
            w.item_run_step(&mut req, &mut out, NOW),
            Some(ItemRunEnd::TargetGone("Town Crier".into()))
        );
        assert_eq!(sent(&req), [("give", ObjectId(60))]);
        assert_eq!(
            lines(&out),
            ["Giving stopped because Town Crier is no longer here."]
        );
    }

    #[test]
    fn a_move_run_stops_at_a_full_pack_and_a_sort_run_passes_over_it() {
        let mut w = player_with(&[60, 61], 0);
        let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
        w.start_item_run(ItemRunKind::Move, moves(&[60, 61]));
        assert_eq!(
            w.item_run_step(&mut req, &mut out, NOW),
            Some(ItemRunEnd::PackFull("Sack".into()))
        );
        assert_eq!(lines(&out), ["Moving stopped because the Sack is full."]);
        let mut out = RecordingSink::default();
        w.start_item_run(ItemRunKind::Sort, moves(&[60, 61]));
        assert_eq!(
            w.item_run_step(&mut req, &mut out, NOW),
            Some(ItemRunEnd::Done)
        );
        assert!(sent(&req).is_empty());
        assert!(
            lines(&out).is_empty(),
            "sorting is quiet: {:?}",
            lines(&out)
        );
    }

    #[test]
    fn an_item_run_merges_stacks_and_waits_for_a_stopped_or_busy_start() {
        let mut w = player_with(&[60, 61], 24);
        for id in [60, 61] {
            let pwd = &mut w.weenie_mut(ObjectId(id)).unwrap().pwd;
            pwd.max_stack_size = Some(100);
            pwd.stack_size = Some(5);
        }
        assert!(!w.start_item_run(ItemRunKind::Tidy, Vec::new()));
        let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
        let merge = vec![ItemStep::Merge {
            item: ObjectId(60),
            into: ObjectId(61),
        }];
        assert!(w.start_item_run(ItemRunKind::Tidy, merge.clone()));
        assert!(
            !w.start_item_run(ItemRunKind::Move, moves(&[60])),
            "one run at a time"
        );
        w.item_run_step(&mut req, &mut out, NOW);
        assert_eq!(sent(&req), [("merge", ObjectId(60))]);
        w.stop_item_run();
        assert!(w.item_run_progress().is_none());
        assert_eq!(w.item_run_step(&mut req, &mut out, NOW), None);
        assert_eq!(sent(&req).len(), 1);
    }

    #[test]
    fn an_item_run_leaves_worn_items_and_other_peoples_alone() {
        let mut w = player_with(&[60], 24);
        w.weenie_mut(ObjectId(60)).unwrap().pwd.wielder_id = Some(PLAYER);
        let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
        w.start_item_run(
            ItemRunKind::Drop,
            vec![ItemStep::Drop { item: ObjectId(60) }],
        );
        assert_eq!(
            w.item_run_step(&mut req, &mut out, NOW),
            Some(ItemRunEnd::Done)
        );
        assert!(sent(&req).is_empty());
    }

    /// The server's yes to an arrange: the item is put at `slot` among the main pack's items.
    fn arranged(w: &mut World, item: ObjectId, slot: usize) {
        let inv = w.tables.inventories.get_mut(PLAYER).unwrap();
        inv.remove_content(item);
        inv.add_content(item, false, slot);
        w.request_lock.clear();
    }

    fn arrange(items: &[u32]) -> Vec<ItemStep> {
        items
            .iter()
            .map(|i| ItemStep::Arrange {
                item: ObjectId(*i),
                container: PLAYER,
            })
            .collect()
    }

    #[test]
    fn a_tidy_puts_each_item_at_the_next_place_and_sends_nothing_for_one_already_there() {
        let mut w = player_with(&[60, 61, 62], 24);
        let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
        assert!(w.start_item_run(ItemRunKind::Tidy, arrange(&[62, 60, 61])));
        assert_eq!(w.item_run_step(&mut req, &mut out, NOW), None);
        assert!(matches!(
            req.0.as_slice(),
            [Request::PutItemInContainer(m)] if m.item == ObjectId(62) && m.container == PLAYER && m.slot == 0
        ));
        arranged(&mut w, ObjectId(62), 0);
        // 60 and 61 now stand at places 1 and 2, where the order puts them.
        assert_eq!(
            w.item_run_step(&mut req, &mut out, NOW),
            Some(ItemRunEnd::Done)
        );
        assert_eq!(sent(&req), [("move", ObjectId(62))]);
        assert!(lines(&out).is_empty(), "{:?}", lines(&out));
    }

    #[test]
    fn a_tidy_counts_on_from_the_last_place_when_an_item_has_gone() {
        let mut w = player_with(&[60, 61, 62], 24);
        let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
        // 77 is not in the pack (merged away): the next item takes its place.
        w.start_item_run(ItemRunKind::Tidy, arrange(&[77, 62, 60]));
        w.item_run_step(&mut req, &mut out, NOW);
        assert!(matches!(
            req.0.as_slice(),
            [Request::PutItemInContainer(m)] if m.item == ObjectId(62) && m.slot == 0
        ));
    }

    #[test]
    fn a_tidy_stops_at_the_first_refused_step() {
        let mut w = player_with(&[60, 61], 24);
        let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
        w.start_item_run(ItemRunKind::Tidy, arrange(&[61, 60]));
        w.item_run_step(&mut req, &mut out, NOW);
        // Refused: the lock lets go and 61 has not moved.
        w.request_lock.clear();
        assert_eq!(
            w.item_run_step(&mut req, &mut out, NOW),
            Some(ItemRunEnd::Refused)
        );
        assert!(w.item_run_progress().is_none());
        assert_eq!(sent(&req).len(), 1);
        assert_eq!(
            lines(&out),
            ["Tidy Pack stopped because the game refused a move."]
        );
    }

    #[test]
    fn a_tidy_leaves_an_item_whose_pack_is_full_and_goes_on() {
        let mut w = player_with(&[60, 61], 0);
        let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
        let mut steps = moves(&[60]);
        steps.extend(arrange(&[61, 60]));
        w.start_item_run(ItemRunKind::Tidy, steps);
        w.item_run_step(&mut req, &mut out, NOW);
        assert_eq!(sent(&req), [("move", ObjectId(61))]);
        assert!(lines(&out).is_empty(), "{:?}", lines(&out));
    }

    #[test]
    fn a_tidy_stops_when_the_player_goes_into_combat() {
        let mut w = player_with(&[60, 61], 24);
        let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
        w.start_item_run(ItemRunKind::Tidy, arrange(&[61, 60]));
        w.combat.combat_mode = crate::combat::CombatMode::Melee;
        assert_eq!(
            w.item_run_step(&mut req, &mut out, NOW),
            Some(ItemRunEnd::Combat)
        );
        assert!(sent(&req).is_empty());
        assert_eq!(
            lines(&out),
            ["Tidy Pack stopped because you went into combat."]
        );
        // Other runs are not stopped by a stance.
        assert!(w.start_item_run(ItemRunKind::Move, moves(&[60])));
        w.item_run_step(&mut req, &mut out, NOW);
        assert_eq!(sent(&req), [("move", ObjectId(60))]);
    }

    #[test]
    fn a_merge_sends_only_as_much_as_the_other_stack_has_room_for() {
        let mut w = player_with(&[60, 61], 24);
        for (id, n) in [(60, 30), (61, 40)] {
            let pwd = &mut w.weenie_mut(ObjectId(id)).unwrap().pwd;
            pwd.max_stack_size = Some(50);
            pwd.stack_size = Some(n);
        }
        let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
        let merge = vec![ItemStep::Merge {
            item: ObjectId(60),
            into: ObjectId(61),
        }];
        w.start_item_run(ItemRunKind::Tidy, merge);
        w.item_run_step(&mut req, &mut out, NOW);
        assert!(matches!(
            req.0.as_slice(),
            [Request::StackableMerge(m)] if m.merge_from == ObjectId(60) && m.amount == 10
        ));
        // Part of it moved: that is the answer, and the rest stays.
        w.weenie_mut(ObjectId(60)).unwrap().pwd.stack_size = Some(20);
        w.request_lock.clear();
        assert_eq!(
            w.item_run_step(&mut req, &mut out, NOW),
            Some(ItemRunEnd::Done)
        );
    }

    const STANCES: [crate::combat::CombatMode; 4] = [
        crate::combat::CombatMode::NonCombat,
        crate::combat::CombatMode::Melee,
        crate::combat::CombatMode::Missile,
        crate::combat::CombatMode::Magic,
    ];

    #[test]
    fn a_sort_run_moves_loot_from_the_main_pack_to_a_side_pack_in_every_stance() {
        for stance in STANCES {
            let mut w = player_with(&[60], 24);
            w.combat.combat_mode = stance;
            let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
            assert!(w.start_item_run(ItemRunKind::Sort, moves(&[60])));
            w.item_run_step(&mut req, &mut out, NOW);
            assert_eq!(sent(&req), [("move", ObjectId(60))], "{stance:?}");
            answered(&mut w, ObjectId(60), Some(SACK));
            assert_eq!(
                w.item_run_step(&mut req, &mut out, NOW),
                Some(ItemRunEnd::Done),
                "{stance:?}"
            );
        }
    }

    #[test]
    fn a_sort_run_waits_out_a_swing_and_then_moves() {
        let mut w = player_with(&[60], 24);
        w.combat.combat_mode = crate::combat::CombatMode::Melee;
        w.handle_commence_attack();
        let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
        w.start_item_run(ItemRunKind::Sort, moves(&[60]));
        assert_eq!(w.item_run_step(&mut req, &mut out, NOW), None);
        assert!(sent(&req).is_empty(), "nothing moves while attacking");
        w.handle_attack_done(&mut req, 0, true, pyreal_primitives::LocalTime(1.0));
        w.item_run_step(&mut req, &mut out, NOW);
        assert_eq!(sent(&req), [("move", ObjectId(60))]);
        assert!(lines(&out).is_empty(), "{:?}", lines(&out));
    }

    #[test]
    fn loot_goes_from_a_corpse_into_a_side_pack_in_every_stance() {
        const CORPSE: ObjectId = ObjectId(30);
        const LOOT: ObjectId = ObjectId(31);
        for stance in STANCES {
            let mut w = player_with(&[], 24);
            for (id, container) in [(CORPSE, None), (LOOT, Some(CORPSE))] {
                let mut wn = crate::weenie::Weenie::new(id);
                wn.pwd.container_id = container;
                wn.valid = true;
                w.tables.weenies.insert(id, wn);
            }
            w.combat.combat_mode = stance;
            let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
            assert_eq!(
                w.attempt_put_in_container(&mut req, &mut out, LOOT, SACK, 0, NOW, false),
                Ok(()),
                "{stance:?}"
            );
            assert!(matches!(
                req.0.as_slice(),
                [Request::PutItemInContainer(m)] if m.item == LOOT && m.container == SACK
            ));
        }
    }

    /// Item 60, five of a stackable kind, in the main pack, and a stack of 70 of it in the sack
    /// holding `in_sack` of 50.
    fn a_stack_in_the_sack(in_sack: u16, sack_slots: u8) -> World {
        let mut w = player_with(&[60], sack_slots);
        let mut wn = crate::weenie::Weenie::new(ObjectId(70));
        wn.pwd.container_id = Some(SACK);
        wn.valid = true;
        w.tables.weenies.insert(ObjectId(70), wn);
        w.view_object_contents(
            SACK,
            &[ContentProfile {
                iid: ObjectId(70),
                container_properties: 0,
            }],
            &mut RecordingSink::default(),
        );
        for (id, n) in [(60, 5), (70, in_sack)] {
            let pwd = &mut w.weenie_mut(ObjectId(id)).unwrap().pwd;
            pwd.wcid = 273;
            pwd.max_stack_size = Some(50);
            pwd.stack_size = Some(n);
        }
        w
    }

    #[test]
    fn a_sorted_stack_joins_the_stack_of_the_same_thing_in_its_pack() {
        // Room for all of it, even with no free slot in the sack.
        let mut w = a_stack_in_the_sack(40, 1);
        let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
        w.start_item_run(ItemRunKind::Sort, moves(&[60]));
        w.item_run_step(&mut req, &mut out, NOW);
        assert!(matches!(
            req.0.as_slice(),
            [Request::StackableMerge(m)]
                if m.merge_from == ObjectId(60) && m.merge_to == ObjectId(70) && m.amount == 5
        ));
        // Merged away: the step is done.
        w.tables.weenies.remove(ObjectId(60));
        w.request_lock.clear();
        assert_eq!(
            w.item_run_step(&mut req, &mut out, NOW),
            Some(ItemRunEnd::Done)
        );
        assert!(lines(&out).is_empty(), "{:?}", lines(&out));
    }

    #[test]
    fn what_the_stack_has_no_room_for_takes_a_new_place_in_the_pack() {
        let mut w = a_stack_in_the_sack(48, 24);
        let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
        w.start_item_run(ItemRunKind::Move, moves(&[60]));
        w.item_run_step(&mut req, &mut out, NOW);
        assert!(matches!(
            req.0.as_slice(),
            [Request::StackableMerge(m)] if m.merge_to == ObjectId(70) && m.amount == 2
        ));
        // Two went onto the stack; the other three go in as a stack of their own.
        w.weenie_mut(ObjectId(60)).unwrap().pwd.stack_size = Some(3);
        w.weenie_mut(ObjectId(70)).unwrap().pwd.stack_size = Some(50);
        w.request_lock.clear();
        w.item_run_step(&mut req, &mut out, NOW);
        assert_eq!(
            sent(&req),
            [("merge", ObjectId(60)), ("move", ObjectId(60))]
        );
        answered(&mut w, ObjectId(60), Some(SACK));
        assert_eq!(
            w.item_run_step(&mut req, &mut out, NOW),
            Some(ItemRunEnd::Done)
        );
        assert!(lines(&out).is_empty(), "{:?}", lines(&out));
    }

    /// A player carrying `scrolls` (item id, spell) in the main pack and knowing `known`.
    fn reader(scrolls: &[(u32, u16)], known: &[u32]) -> World {
        let ids: Vec<u32> = scrolls.iter().map(|(id, _)| *id).collect();
        let mut w = player_with(&ids, 24);
        for (id, spell) in scrolls {
            let pwd = &mut w.weenie_mut(ObjectId(*id)).unwrap().pwd;
            pwd.obj_type = pyreal_rules::weenie::item_type::WRITABLE;
            pwd.spell_id = Some(*spell);
            pwd.name = format!("Scroll {id}");
        }
        let book = known
            .iter()
            .map(|s| {
                (
                    *s,
                    pyreal_protocol::types::qualities::SpellBookPage::default(),
                )
            })
            .collect();
        w.set_player_desc(crate::Qualities {
            spell_book: Some(book),
            ..crate::Qualities::default()
        });
        w
    }

    /// The game's answer to a read: the spell learned and the scroll gone, or neither; then
    /// `UseDone` with `error`.
    fn read_answer(w: &mut World, item: u32, learned: bool, error: u32) {
        if learned {
            let spell = u32::from(w.weenie(ObjectId(item)).unwrap().pwd.spell_id.unwrap());
            w.player_qualities_mut()
                .unwrap()
                .spell_book
                .get_or_insert_with(Default::default)
                .insert(
                    spell,
                    pyreal_protocol::types::qualities::SpellBookPage::default(),
                );
            w.weenie_mut(ObjectId(item)).unwrap().pwd.container_id = None;
        }
        w.use_done(error);
    }

    fn reads(req: &RecordingRequests) -> Vec<u32> {
        req.0
            .iter()
            .filter_map(|r| match r {
                Request::UseEvent(m) => Some(m.object.0),
                _ => None,
            })
            .collect()
    }

    fn read_all(w: &mut World, items: &[u32]) {
        let steps = items
            .iter()
            .map(|i| ItemStep::Read { item: ObjectId(*i) })
            .collect();
        assert!(w.start_item_run(ItemRunKind::Learn, steps));
    }

    /// Steps the run once a second from `*t`, up to `n` times or until it ends.
    fn run_for(
        w: &mut World,
        req: &mut RecordingRequests,
        out: &mut RecordingSink,
        t: &mut f64,
        n: u32,
    ) -> Option<ItemRunEnd> {
        for _ in 0..n {
            *t += 1.0;
            if let Some(end) = w.item_run_step(req, out, ServerTime(*t)) {
                return Some(end);
            }
        }
        None
    }

    #[test]
    fn scrolls_are_read_in_order_each_once_the_game_has_answered_the_one_before() {
        let mut w = reader(&[(10, 1), (11, 2)], &[]);
        let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
        let mut t = 0.0;
        read_all(&mut w, &[10, 11]);
        run_for(&mut w, &mut req, &mut out, &mut t, 1);
        assert_eq!(reads(&req), vec![10]);
        // No answer yet: nothing more is sent, however long it takes to read.
        run_for(&mut w, &mut req, &mut out, &mut t, 5);
        assert_eq!(reads(&req), vec![10]);
        read_answer(&mut w, 10, true, 0);
        run_for(&mut w, &mut req, &mut out, &mut t, 2);
        assert_eq!(reads(&req), vec![10, 11]);
        assert_eq!(
            w.item_run_progress().map(|p| (p.done, p.total)),
            Some((1, 2))
        );
        read_answer(&mut w, 11, true, 0);
        let end = run_for(&mut w, &mut req, &mut out, &mut t, 3);
        assert_eq!(end, Some(ItemRunEnd::Done));
        assert_eq!(
            lines(&out).last().map(String::as_str),
            Some("Learned 2 new spells.")
        );
    }

    #[test]
    fn a_scroll_whose_spell_was_learned_during_the_run_is_passed_over_unread() {
        // 11 is a second copy of 10's spell, and 12's spell was known all along.
        let mut w = reader(&[(10, 1), (11, 1), (12, 3), (13, 2)], &[3]);
        let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
        let mut t = 0.0;
        read_all(&mut w, &[10, 11, 12, 13]);
        run_for(&mut w, &mut req, &mut out, &mut t, 1);
        read_answer(&mut w, 10, true, 0);
        run_for(&mut w, &mut req, &mut out, &mut t, 2);
        read_answer(&mut w, 13, true, 0);
        assert_eq!(
            run_for(&mut w, &mut req, &mut out, &mut t, 3),
            Some(ItemRunEnd::Done)
        );
        assert_eq!(reads(&req), vec![10, 13]);
        assert_eq!(
            lines(&out).last().map(String::as_str),
            Some("Learned 2 new spells.")
        );
    }

    #[test]
    fn a_scroll_the_game_refuses_is_passed_over_and_the_run_goes_on() {
        let mut w = reader(&[(10, 1), (11, 2)], &[]);
        let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
        let mut t = 0.0;
        read_all(&mut w, &[10, 11]);
        run_for(&mut w, &mut req, &mut out, &mut t, 1);
        // "You are not skilled enough in Life Magic to learn this spell." and UseDone: no spell.
        read_answer(&mut w, 10, false, 0);
        run_for(&mut w, &mut req, &mut out, &mut t, 2);
        assert_eq!(reads(&req), vec![10, 11]);
        read_answer(&mut w, 11, true, 0);
        assert_eq!(
            run_for(&mut w, &mut req, &mut out, &mut t, 3),
            Some(ItemRunEnd::Done)
        );
        assert_eq!(
            lines(&out).last().map(String::as_str),
            Some("Learned 1 new spell.")
        );
        // The refused scroll is left in the pack.
        assert_eq!(
            w.weenie(ObjectId(10)).unwrap().pwd.container_id,
            Some(PLAYER)
        );
    }

    #[test]
    fn a_too_busy_answer_reads_the_same_scroll_again() {
        let mut w = reader(&[(10, 1), (11, 2)], &[]);
        let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
        let mut t = 0.0;
        read_all(&mut w, &[10, 11]);
        run_for(&mut w, &mut req, &mut out, &mut t, 1);
        read_answer(&mut w, 10, false, YOURE_TOO_BUSY);
        run_for(&mut w, &mut req, &mut out, &mut t, 2);
        assert_eq!(reads(&req), vec![10, 10]);
        // Empyrean's way for a carried scroll: the weenie error, then a plain UseDone.
        w.note_read_refusal(YOURE_TOO_BUSY);
        read_answer(&mut w, 10, false, 0);
        run_for(&mut w, &mut req, &mut out, &mut t, 2);
        assert_eq!(reads(&req), vec![10, 10, 10]);
    }

    #[test]
    fn stop_ends_the_run_and_nothing_more_is_read() {
        let mut w = reader(&[(10, 1), (11, 2)], &[]);
        let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
        let mut t = 0.0;
        read_all(&mut w, &[10, 11]);
        run_for(&mut w, &mut req, &mut out, &mut t, 1);
        w.stop_item_run();
        read_answer(&mut w, 10, true, 0);
        run_for(&mut w, &mut req, &mut out, &mut t, 3);
        assert_eq!(reads(&req), vec![10]);
        assert!(w.item_run_progress().is_none());
    }

    #[test]
    fn combat_a_death_or_a_teleport_ends_the_run_with_a_line() {
        for (why, line) in [
            (None, "Learning stopped because you went into combat."),
            (Some(ItemRunEnd::Died), "Learning stopped because you died."),
            (
                Some(ItemRunEnd::Teleported),
                "Learning stopped because you teleported.",
            ),
        ] {
            let mut w = reader(&[(10, 1), (11, 2)], &[]);
            let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
            let mut t = 0.0;
            read_all(&mut w, &[10, 11]);
            run_for(&mut w, &mut req, &mut out, &mut t, 1);
            match why {
                Some(end) => w.interrupt_item_run(end),
                None => w.combat.combat_mode = crate::combat::CombatMode::Melee,
            }
            assert!(run_for(&mut w, &mut req, &mut out, &mut t, 1).is_some());
            assert_eq!(reads(&req), vec![10]);
            assert_eq!(lines(&out).last().map(String::as_str), Some(line));
        }
    }

    #[test]
    fn the_unknown_scrolls_carried_are_one_per_spell_in_pack_order() {
        let w = reader(&[(10, 1), (11, 3), (12, 1), (13, 2)], &[3]);
        assert_eq!(w.unknown_scrolls(), vec![ObjectId(10), ObjectId(13)]);
    }
}
