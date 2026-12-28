//! Loot All: every item in the open chest or corpse moved to the player's pack, one at a time.
//! Loot Pack is the same run over what one of its packs holds; the pack itself stays.
//!
//! Each move waits for the inventory lock to clear, which is the server's answer to the one
//! before. An item the server is too busy to move is tried again a few times, and one it refuses
//! for another reason is skipped, but a stack it will not merge first gets a slot of its own. A
//! full pack still takes what joins a carried stack, then ends
//! the run with a chat line. An overloaded player stops it with one, and the container closing
//! stops it quietly.
//!
//! An item the character can take only once is left behind with a line saying why: one past its
//! `Unique` carry limit (known from an assessment), or one the server refused for that limit or
//! for its quest. Such a refusal is remembered for the container, so a second run does not try it.
//!
//! A world with the Loot All extension takes the lot in one request (`Py_LootAll`): one walk and
//! one pickup. Its usual per-item messages move the items, and its answer (`Py_LootAllResult`)
//! says what it left and why. A busy player is asked again a few times. It has no word for one
//! pack, whose items go one at a time there too.

use std::collections::{BTreeMap, BTreeSet};

use pyreal_client_contract::view::CountBy;
use pyreal_primitives::{ObjectId, ServerTime};

use super::requests::FEEDBACK_CHANNEL;
use super::SplitState;
use crate::world::World;
use crate::{Notice, NoticeSink, RequestSink};

/// Int property 5, `EncumbranceVal`.
const ENCUMBRANCE_VAL: u32 = 5;
/// Int property 230, `AugmentationIncreasedCarryingCapacity`.
const AUG_CARRYING_CAPACITY: u32 = 230;
/// Int property 279, `Unique`: how many of the item's class one character may carry. Assessed only.
const UNIQUE: u32 = 279;
/// `WeenieError::TooManyUniqueItems`, Empyrean's refusal of a unique item.
const TOO_MANY_UNIQUE: u32 = 0x0584;
/// `WeenieError::YouHaveSolvedThisQuestTooRecently`.
const QUEST_TOO_RECENT: u32 = 0x043E;
/// `WeenieError::YouHaveSolvedThisQuestTooManyTimes`.
const QUEST_TOO_MANY: u32 = 0x043F;
/// `WeenieError::ItemRequiresQuestToBePickedUp`.
const QUEST_REQUIRED: u32 = 0x0445;
/// `WeenieError::YoureTooBusy`.
const TOO_BUSY: u32 = 0x1D;
/// `WeenieError::YouCannotMergeDifferentStacks` and `YouCannotMergeEnchantedItems`.
const MERGE_DIFFERENT: u32 = 0x0427;
const MERGE_ENCHANTED: u32 = 0x0428;
/// How long a Loot All request waits for its answer, in seconds.
const BATCH_WAIT: f64 = 30.0;
/// How long after a busy answer the move or request is sent again, in seconds, and how many times.
const BUSY_RETRY: f64 = 0.75;
const BUSY_TRIES: u32 = 4;
/// The most refusal lines one answer shows; the rest are counted.
const REFUSAL_LINES: usize = 3;

/// A Loot All run over one ground container.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LootAll {
    pub container: ObjectId,
    /// The one of its packs whose items are taken; `None` takes everything.
    pub pack: Option<ObjectId>,
    /// The item whose move the server has not answered yet, and its stack size when sent.
    pub waiting_on: Option<(ObjectId, Option<u16>)>,
    /// The reason the server gave while the move was out: an attempt-failed reason, or a
    /// once-only weenie error.
    pub refusal: Option<u32>,
    /// Items the player was refused, left where they are.
    pub skipped: BTreeSet<ObjectId>,
    /// Items the server would not merge, which get a slot of their own.
    pub apart: BTreeSet<ObjectId>,
    /// Items passed over because no pack has a slot for them.
    pub no_room: BTreeSet<ObjectId>,
    /// Items left behind because the character can take them only once.
    pub left: BTreeSet<ObjectId>,
    /// The Loot All request that is out, and when it went.
    pub batch: Option<(u32, ServerTime)>,
    /// The world said the player was busy: the request goes again after a moment.
    pub busy: bool,
    /// How many busy answers came to the request or the item, and when to ask again.
    pub busy_tries: u32,
    pub retry_at: Option<ServerTime>,
    /// When the last item was seen taken.
    pub taken_at: Option<ServerTime>,
    /// How many items the world's answer left for other reasons.
    pub refused: usize,
}

/// Why Loot All left an item the character can't take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeftBehind {
    /// The character already carries as many of its class as one may.
    CarryLimit(u32),
    /// Its quest was finished too recently.
    QuestTooRecent,
    /// Its quest can't be done again.
    QuestDone,
    /// It needs a quest the character hasn't finished.
    QuestNeeded,
}

/// Once-only items Loot All has left behind this session.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LootMemory {
    /// By the container they were left in.
    by_container: BTreeMap<ObjectId, BTreeMap<ObjectId, LeftBehind>>,
    /// Item classes whose quest can't be done again.
    done_classes: BTreeSet<u32>,
    /// The last Loot All request id.
    last_request: u32,
    /// The server refused a merge while the character stood up from the item before, so later
    /// merges wait for that.
    merges_wait: bool,
}

impl LootMemory {
    /// Drop what was left in `container`, once it is gone.
    pub fn forget_container(&mut self, container: ObjectId) {
        self.by_container.remove(&container);
    }
}

/// Why a run ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LootAllEnd {
    Done,
    PackFull,
    Overloaded,
    /// The player closed the container.
    Closed,
    /// The world found the container not open to the player, or it closed partway.
    NotOpen,
    /// The player stayed busy through every try.
    Busy,
    /// The walk to the container or the pickup was cut short.
    Cancelled,
    /// The world never answered the request.
    NoAnswer,
}

/// The line for a refusal in a Loot All answer: the world's text, or the game's own text for its
/// error, which a `WeenieErrorWithString` error fills with the world's text.
fn refusal_line(error: u32, text: &str) -> Option<String> {
    use pyreal_client_contract::chat::failure::{arm_for, Arm};
    let line = match arm_for(error) {
        Some((_, Arm::Lit(lit))) if text.is_empty() => lit.to_owned(),
        Some((_, Arm::Lit(_) | Arm::Silent)) | None => text.to_owned(),
        Some((_, arm)) => arm.render(text)?,
    };
    (!line.trim().is_empty()).then_some(line)
}

impl World {
    /// Start a Loot All run over `from`, the open ground container or one of its packs. Answers
    /// whether it started.
    pub fn start_loot_all(&mut self, from: ObjectId) -> bool {
        let Some(container) = self.ground_object.filter(|c| c.0 != 0) else {
            return false;
        };
        let pack = (from != container).then_some(from);
        if self.player.is_none() || pack.is_some_and(|p| !self.holds_pack(container, p)) {
            return false;
        }
        self.loot_all = Some(LootAll {
            container,
            pack,
            ..LootAll::default()
        });
        true
    }

    /// Whether the pack `pack` is in `container`.
    fn holds_pack(&self, container: ObjectId, pack: ObjectId) -> bool {
        self.inventory(container)
            .is_some_and(|i| i.containers.contains(&pack))
    }

    /// Stop the run the player started.
    pub fn stop_loot_all(&mut self) {
        self.loot_all = None;
    }

    #[must_use]
    pub fn loot_all_running(&self) -> bool {
        self.loot_all.is_some()
    }

    /// Note a refusal while a Loot All move is out: `attempt` for the attempt-failed reason, else
    /// a weenie error. The first is kept, but a once-only weenie error wins.
    pub fn note_loot_refusal(&mut self, reason: u32, attempt: bool) {
        let Some(run) = self.loot_all.as_mut().filter(|r| r.waiting_on.is_some()) else {
            return;
        };
        let once_only = matches!(
            reason,
            TOO_MANY_UNIQUE | QUEST_TOO_RECENT | QUEST_TOO_MANY | QUEST_REQUIRED
        );
        // A weenie error sent before the attempt-failed is the more telling of the two, so an
        // ordinary one isn't read as ACE's silent unique refusal.
        if once_only || run.refusal.is_none() || (attempt && run.refusal == Some(0)) {
            run.refusal = Some(reason);
        }
    }

    /// One frame of the run: note the answer to the last move, then send the next one.
    pub fn loot_all_step(
        &mut self,
        req: &mut dyn RequestSink,
        out: &mut dyn NoticeSink,
        now: ServerTime,
    ) -> Option<LootAllEnd> {
        let run = self.loot_all.as_ref()?;
        let container = run.container;
        // The pack taken out of the chest ends its run too.
        if self.ground_object != Some(container)
            || run.pack.is_some_and(|p| !self.holds_pack(container, p))
        {
            return Some(self.end_loot_all(out, LootAllEnd::Closed));
        }
        let from = run.pack.unwrap_or(container);
        if !self.request_lock.is_idle() {
            return None;
        }
        if self.loot_all_batch && run.pack.is_none() {
            return self.loot_all_batch_step(req, out, now);
        }
        if let Some((item, stack)) = run.waiting_on {
            // A stack that shrank was merged in part, and the rest is tried again.
            let refused = self.loot_items(from).contains(&item)
                && self.weenie(item).map(|w| w.pwd.stack_size) == Some(stack);
            let why = refused
                .then(|| self.once_only_refusal(item, run.refusal))
                .flatten();
            let merging = self.loot_merges(item);
            let run = self.loot_all.as_mut()?;
            let busy = refused && run.refusal == Some(TOO_BUSY);
            if busy && merging && run.taken_at.is_some() {
                self.loot_memory.merges_wait = true;
            }
            if !refused {
                run.taken_at = Some(now);
            }
            run.waiting_on = None;
            let refusal = run.refusal.take();
            // Some servers refuse a stack merge while the character stands up from the last item.
            if busy && run.busy_tries < BUSY_TRIES {
                run.busy_tries += 1;
                run.retry_at = Some(ServerTime(now.0 + BUSY_RETRY));
                return None;
            }
            run.busy_tries = 0;
            // Before the once-only reasons: a refused merge has no reason on ACE, like a carry limit.
            let unmerged = refused
                && merging
                && matches!(refusal, None | Some(0 | MERGE_DIFFERENT | MERGE_ENCHANTED));
            if unmerged {
                run.apart.insert(item);
            }
            match why.filter(|_| !unmerged) {
                Some(why) => self.leave_behind(out, container, item, why),
                None if refused && !unmerged => {
                    run.skipped.insert(item);
                }
                None => {}
            }
        }
        let run = self.loot_all.as_mut()?;
        if run.retry_at.is_some_and(|at| now.0 < at.0) {
            return None;
        }
        run.retry_at = None;
        let player = self.player?;
        let item = loop {
            let run = self.loot_all.as_ref()?;
            let Some(item) = self.loot_items(from).into_iter().find(|i| {
                !run.skipped.contains(i) && !run.left.contains(i) && !run.no_room.contains(i)
            }) else {
                let end = if run.no_room.is_empty() {
                    LootAllEnd::Done
                } else {
                    LootAllEnd::PackFull
                };
                return Some(self.end_loot_all(out, end));
            };
            if let Some(why) = self.cannot_take(container, item) {
                self.leave_behind(out, container, item, why);
                continue;
            }
            if self.loot_merges(item)
                || self
                    .spill_target(item, player, player, self.whole_stack_of(item))
                    .is_some()
            {
                break item;
            }
            // With no room for it, an item is passed over: a later one may join a carried stack.
            let is_pack = self
                .weenie(item)
                .is_some_and(crate::weenie::Weenie::is_container);
            let run = self.loot_all.as_mut()?;
            if is_pack {
                run.skipped.insert(item);
            } else {
                run.no_room.insert(item);
            }
        };
        let standing = self.loot_memory.merges_wait
            && self
                .loot_all
                .as_ref()?
                .taken_at
                .is_some_and(|at| now.0 < at.0 + BUSY_RETRY)
            && self.loot_merges(item);
        if standing {
            return None;
        }
        if self.loot_would_overload(item) {
            return Some(self.end_loot_all(out, LootAllEnd::Overloaded));
        }
        let stack = self.weenie(item).and_then(|w| w.pwd.stack_size);
        let whole = self.whole_stack_of(item);
        let merge = self.loot_merges(item);
        if self.place_in_backpack_as(req, out, item, true, merge, whole, now) {
            if let Some(run) = self.loot_all.as_mut() {
                run.waiting_on = Some((item, stack));
            }
            return None;
        }
        if let Some(run) = self.loot_all.as_mut() {
            run.skipped.insert(item);
        }
        None
    }

    /// One frame of a run the world takes in one request: send it, wait for the answer, and ask
    /// again after a busy one.
    fn loot_all_batch_step(
        &mut self,
        req: &mut dyn RequestSink,
        out: &mut dyn NoticeSink,
        now: ServerTime,
    ) -> Option<LootAllEnd> {
        let run = self.loot_all.as_mut()?;
        let container = run.container;
        if let Some((_, sent)) = run.batch {
            if now.0 - sent.0 > BATCH_WAIT {
                return Some(self.end_loot_all(out, LootAllEnd::NoAnswer));
            }
            return None;
        }
        if std::mem::take(&mut run.busy) {
            run.retry_at = Some(ServerTime(now.0 + BUSY_RETRY));
        }
        if run.retry_at.is_some_and(|at| now.0 < at.0) {
            return None;
        }
        // Once-only items the client already knows of stay out of the request.
        let mut items = Vec::new();
        let mut every = true;
        for item in self.loot_items(container) {
            if self.loot_all.as_ref()?.left.contains(&item) {
                every = false;
                continue;
            }
            match self.cannot_take(container, item) {
                Some(why) => {
                    self.leave_behind(out, container, item, why);
                    every = false;
                }
                None => items.push(item.0),
            }
        }
        if items.is_empty() {
            return Some(self.end_loot_all(out, LootAllEnd::Done));
        }
        self.loot_memory.last_request = self.loot_memory.last_request.wrapping_add(1).max(1);
        let request_id = self.loot_memory.last_request;
        req.send(crate::Request::LootAll(
            pyreal_protocol::extensions::LootAll {
                request_id,
                container: container.0,
                flags: 0,
                items: if every { Vec::new() } else { items },
            },
        ));
        let run = self.loot_all.as_mut()?;
        run.batch = Some((request_id, now));
        run.retry_at = None;
        None
    }

    /// Take the world's answer to the Loot All request that is out: say what it left and why,
    /// and end the run, unless the player was busy and it is asked again.
    pub fn receive_loot_all_result(
        &mut self,
        m: &pyreal_protocol::extensions::LootAllResult,
        out: &mut dyn NoticeSink,
    ) {
        use pyreal_protocol::extensions::LootAllEnd as End;
        let Some(run) = self
            .loot_all
            .as_mut()
            .filter(|r| r.batch.is_some_and(|(id, _)| id == m.request_id))
        else {
            return;
        };
        run.batch = None;
        let container = run.container;
        if m.end == End::BUSY && run.busy_tries < BUSY_TRIES {
            run.busy_tries += 1;
            run.busy = true;
            return;
        }
        let mut lines: Vec<String> = Vec::new();
        let mut others = 0;
        for f in &m.refused {
            let item = ObjectId(f.item);
            match self.batch_once_only(item, f.weenie_error) {
                Some(why) => self.leave_behind(out, container, item, why),
                None => {
                    others += 1;
                    if let Some(line) = refusal_line(f.weenie_error, &f.text) {
                        if !lines.contains(&line) {
                            lines.push(line);
                        }
                    }
                }
            }
        }
        let end = match m.end {
            End::PACK_FULL => LootAllEnd::PackFull,
            End::OVERLOADED => LootAllEnd::Overloaded,
            End::CLOSED => LootAllEnd::NotOpen,
            End::BUSY => LootAllEnd::Busy,
            End::CANCELLED => LootAllEnd::Cancelled,
            _ => LootAllEnd::Done,
        };
        // A full pack or too much burden says it in the end line, item by item would be many.
        if matches!(
            end,
            LootAllEnd::Done | LootAllEnd::NotOpen | LootAllEnd::Cancelled
        ) {
            for text in lines.into_iter().take(REFUSAL_LINES) {
                out.emit(Notice::DisplayString {
                    channel: FEEDBACK_CHANNEL,
                    text,
                    feedback: pyreal_client_contract::feedback::Feedback::LOCAL,
                });
            }
        }
        if let Some(run) = self.loot_all.as_mut() {
            run.refused = others;
        }
        self.end_loot_all(out, end);
    }

    /// The once-only reason of a refusal in a Loot All answer, by its error.
    fn batch_once_only(&self, item: ObjectId, error: u32) -> Option<LeftBehind> {
        match error {
            TOO_MANY_UNIQUE => Some(LeftBehind::CarryLimit(self.unique_limit(item).unwrap_or(1))),
            QUEST_TOO_RECENT => Some(LeftBehind::QuestTooRecent),
            QUEST_TOO_MANY => Some(LeftBehind::QuestDone),
            QUEST_REQUIRED => Some(LeftBehind::QuestNeeded),
            _ => None,
        }
    }

    fn whole_stack_of(&self, item: ObjectId) -> SplitState {
        let stack = self.weenie(item).and_then(|w| w.pwd.stack_size);
        SplitState::whole_stack(stack.map_or(1, u32::from))
    }

    /// Whether taking `item` puts it on a stack the player carries.
    fn loot_merges(&self, item: ObjectId) -> bool {
        let whole = self.whole_stack_of(item);
        let apart = self
            .loot_all
            .as_ref()
            .is_some_and(|r| r.apart.contains(&item));
        !apart
            && self
                .player
                .is_some_and(|p| self.auto_merge_target(item, p, whole).is_some())
    }

    /// What Loot All takes from `container`: its loose items, then its packs.
    fn loot_items(&self, container: ObjectId) -> Vec<ObjectId> {
        self.inventory(container)
            .map(|inv| inv.items.iter().chain(&inv.containers).copied().collect())
            .unwrap_or_default()
    }

    /// Why the character can't take `item` from `container`, as far as the client knows before
    /// asking.
    fn cannot_take(&self, container: ObjectId, item: ObjectId) -> Option<LeftBehind> {
        let w = self.weenie(item)?;
        let class = w.pwd.wcid;
        let carried = self.carried_of_class(class);
        let remembered = self
            .loot_memory
            .by_container
            .get(&container)
            .and_then(|m| m.get(&item).copied());
        match remembered {
            // A carry limit lasts while the character still has one.
            Some(LeftBehind::CarryLimit(_)) if carried == 0 => {}
            Some(why) => return Some(why),
            None => {}
        }
        if class != 0 && self.loot_memory.done_classes.contains(&class) {
            return Some(LeftBehind::QuestDone);
        }
        let limit = self.unique_limit(item)?;
        let taking = u32::from(w.pwd.stack_size.unwrap_or(1)).max(1);
        (carried.saturating_add(taking) > limit).then_some(LeftBehind::CarryLimit(limit))
    }

    /// Whether a refusal of `item` was for a once-only reason.
    fn once_only_refusal(&self, item: ObjectId, reason: Option<u32>) -> Option<LeftBehind> {
        let limit = || self.unique_limit(item).unwrap_or(1);
        match reason {
            Some(TOO_MANY_UNIQUE) => Some(LeftBehind::CarryLimit(limit())),
            Some(QUEST_TOO_RECENT) => Some(LeftBehind::QuestTooRecent),
            Some(QUEST_TOO_MANY) => Some(LeftBehind::QuestDone),
            Some(QUEST_REQUIRED) => Some(LeftBehind::QuestNeeded),
            // ACE refuses a unique item with no reason and a chat line.
            Some(0) => {
                let class = self.weenie(item)?.pwd.wcid;
                (self.unique_limit(item).is_some() || self.carried_of_class(class) > 0)
                    .then(|| LeftBehind::CarryLimit(limit()))
            }
            _ => None,
        }
    }

    /// How many of `class` the player carries, packed or worn.
    fn carried_of_class(&self, class: u32) -> u32 {
        if class == 0 {
            return 0;
        }
        self.carried_count(&CountBy::Class(class))
    }

    /// The `Unique` limit of `item`'s class, from an assessment of it or of a carried one.
    fn unique_limit(&self, item: ObjectId) -> Option<u32> {
        let assessed = |id: ObjectId| {
            self.appraisal
                .get(id)
                .and_then(|p| crate::appraisal_model::inq::int(p, UNIQUE))
                .and_then(|n| u32::try_from(n).ok())
                .filter(|n| *n > 0)
        };
        if let Some(n) = assessed(item) {
            return Some(n);
        }
        let class = self.weenie(item)?.pwd.wcid;
        let player = self.player?;
        if class == 0 {
            return None;
        }
        self.carried_items(player)
            .filter(|id| self.weenie(*id).is_some_and(|w| w.pwd.wcid == class))
            .find_map(assessed)
    }

    /// Leave `item` in `container` for good this run, and say why.
    fn leave_behind(
        &mut self,
        out: &mut dyn NoticeSink,
        container: ObjectId,
        item: ObjectId,
        why: LeftBehind,
    ) {
        let (name, class) = self
            .weenie(item)
            .map(|w| (w.pwd.name.clone(), w.pwd.wcid))
            .unwrap_or_default();
        if let Some(run) = self.loot_all.as_mut() {
            run.left.insert(item);
        }
        self.loot_memory
            .by_container
            .entry(container)
            .or_default()
            .insert(item, why);
        if why == LeftBehind::QuestDone && class != 0 {
            self.loot_memory.done_classes.insert(class);
        }
        let name = if name.is_empty() {
            "item".to_owned()
        } else {
            name
        };
        let because = match why {
            LeftBehind::CarryLimit(1) => "you can carry only one".to_owned(),
            LeftBehind::CarryLimit(n) => format!("you can carry only {n}"),
            LeftBehind::QuestTooRecent => "you finished its quest too recently".to_owned(),
            LeftBehind::QuestDone => {
                "you have finished its quest as many times as you can".to_owned()
            }
            LeftBehind::QuestNeeded => "it needs a quest you have not finished".to_owned(),
        };
        out.emit(Notice::DisplayString {
            channel: FEEDBACK_CHANNEL,
            text: format!("Left the {name} behind because {because}."),
            feedback: pyreal_client_contract::feedback::Feedback::LOCAL,
        });
    }

    /// Whether taking `item` puts the player past three times their capacity, the most a server takes.
    fn loot_would_overload(&self, item: ObjectId) -> bool {
        let Some(q) = self.player_qualities() else {
            return false;
        };
        let strength = pyreal_rules::attributes::inq_attribute(q, 1, false)
            .map_or(10, |s| i32::try_from(s).unwrap_or(i32::MAX));
        let capacity = pyreal_rules::burden::encumbrance_capacity_in(
            strength,
            q.inq_int(AUG_CARRYING_CAPACITY),
            &self.world_rules,
        );
        let burden = self
            .weenie(item)
            .and_then(|w| w.pwd.burden)
            .map_or(0, i32::from);
        q.inq_int(ENCUMBRANCE_VAL).saturating_add(burden) > capacity.saturating_mul(3)
    }

    fn end_loot_all(&mut self, out: &mut dyn NoticeSink, end: LootAllEnd) -> LootAllEnd {
        let run = self.loot_all.take();
        let left = run.as_ref().map_or(0, |r| r.skipped.len() + r.refused);
        let name = if run.is_some_and(|r| r.pack.is_some()) {
            "Loot Pack"
        } else {
            "Loot All"
        };
        let why = match end {
            LootAllEnd::PackFull => Some("your pack is full"),
            LootAllEnd::Overloaded => Some("you are carrying too much"),
            LootAllEnd::NotOpen => Some("the container is not open to you"),
            LootAllEnd::Busy => Some("you are busy"),
            LootAllEnd::Cancelled => Some("you did not reach the container"),
            LootAllEnd::NoAnswer => Some("the game did not answer"),
            LootAllEnd::Done | LootAllEnd::Closed => None,
        };
        let text = match end {
            LootAllEnd::Done if left == 1 => Some(format!("{name} left 1 item behind.")),
            LootAllEnd::Done if left > 1 => Some(format!("{name} left {left} items behind.")),
            _ => why.map(|why| format!("{name} stopped because {why}.")),
        };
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
    use crate::qualities::{Qualities, StatKey, StatType, StatValue};
    use crate::{RecordingRequests, RecordingSink, Request};
    use pyreal_protocol::types::{ContentProfile, PublicWeenieDesc};

    const PLAYER: ObjectId = ObjectId(1);
    const CORPSE: ObjectId = ObjectId(50);
    const NOW: ServerTime = ServerTime(1.0);

    /// A player with room for `slots` items over a corpse holding `items`, open on the ground.
    fn corpse_with(items: &[u32], slots: u8) -> World {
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
                items_capacity: Some(slots),
                ..PublicWeenieDesc::default()
            },
        );
        add(
            CORPSE,
            PublicWeenieDesc {
                bitfield: pyreal_rules::weenie::bitfield::OPENABLE,
                ..PublicWeenieDesc::default()
            },
        );
        for id in items {
            add(
                ObjectId(*id),
                PublicWeenieDesc {
                    container_id: Some(CORPSE),
                    burden: Some(10),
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
        w.view_object_contents(CORPSE, &contents, &mut RecordingSink::default());
        w.ground_object = Some(CORPSE);
        w
    }

    fn sent_items(req: &RecordingRequests) -> Vec<ObjectId> {
        req.0
            .iter()
            .filter_map(|r| match r {
                Request::PutItemInContainer(m) => Some(m.item),
                _ => None,
            })
            .collect()
    }

    /// The server's yes: the lock lets go and the item leaves the corpse.
    fn taken(w: &mut World, item: ObjectId) {
        w.tables
            .inventories
            .get_mut(CORPSE)
            .unwrap()
            .items
            .retain(|i| *i != item);
        w.request_lock.clear();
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

    #[test]
    fn loot_all_sends_one_move_and_waits_for_the_answer() {
        let mut w = corpse_with(&[60, 61], 102);
        let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
        assert!(w.start_loot_all(CORPSE));
        assert_eq!(w.loot_all_step(&mut req, &mut out, NOW), None);
        assert_eq!(sent_items(&req), [ObjectId(60)]);
        // Nothing more goes until the server answers.
        assert_eq!(w.loot_all_step(&mut req, &mut out, NOW), None);
        assert_eq!(sent_items(&req), [ObjectId(60)]);
        taken(&mut w, ObjectId(60));
        assert_eq!(w.loot_all_step(&mut req, &mut out, NOW), None);
        assert_eq!(sent_items(&req), [ObjectId(60), ObjectId(61)]);
        taken(&mut w, ObjectId(61));
        assert_eq!(
            w.loot_all_step(&mut req, &mut out, NOW),
            Some(LootAllEnd::Done)
        );
        assert!(!w.loot_all_running());
        assert!(lines(&out).is_empty(), "{:?}", lines(&out));
        let to_player = req.0.iter().all(|r| match r {
            Request::PutItemInContainer(m) => m.container == PLAYER,
            _ => true,
        });
        assert!(to_player, "every move is to the player's pack");
    }

    #[test]
    fn loot_all_skips_an_item_the_server_refuses() {
        let mut w = corpse_with(&[60, 61], 102);
        let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
        w.start_loot_all(CORPSE);
        w.loot_all_step(&mut req, &mut out, NOW);
        // Refused: the lock lets go and the item stays.
        w.request_lock.clear();
        w.loot_all_step(&mut req, &mut out, NOW);
        assert_eq!(sent_items(&req), [ObjectId(60), ObjectId(61)]);
        taken(&mut w, ObjectId(61));
        assert_eq!(
            w.loot_all_step(&mut req, &mut out, NOW),
            Some(LootAllEnd::Done)
        );
        assert_eq!(lines(&out), ["Loot All left 1 item behind."]);
    }

    #[test]
    fn loot_all_tries_again_after_a_stack_is_merged_in_part() {
        let mut w = corpse_with(&[60, 61], 102);
        w.weenie_mut(ObjectId(60)).unwrap().pwd.stack_size = Some(25);
        let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
        w.start_loot_all(CORPSE);
        w.loot_all_step(&mut req, &mut out, NOW);
        // The pack's stack took 5 of the 25, and 20 are left in the corpse.
        w.weenie_mut(ObjectId(60)).unwrap().pwd.stack_size = Some(20);
        w.request_lock.clear();
        w.loot_all_step(&mut req, &mut out, NOW);
        assert_eq!(sent_items(&req), [ObjectId(60), ObjectId(60)]);
    }

    #[test]
    fn loot_all_stops_when_the_pack_is_full() {
        let mut w = corpse_with(&[60, 61], 0);
        let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
        w.start_loot_all(CORPSE);
        assert_eq!(
            w.loot_all_step(&mut req, &mut out, NOW),
            Some(LootAllEnd::PackFull)
        );
        assert!(sent_items(&req).is_empty());
        assert_eq!(
            lines(&out).last().map(String::as_str),
            Some("Loot All stopped because your pack is full.")
        );
        assert!(!w.loot_all_running());
    }

    #[test]
    fn loot_all_stops_before_the_player_is_overloaded() {
        let mut w = corpse_with(&[60], 102);
        // Strength 10 carries 1,500, and a server takes up to three times that.
        let mut q = Qualities::new();
        q.set(
            StatKey::new(StatType::Int, ENCUMBRANCE_VAL),
            StatValue::Int(4_495),
        );
        w.weenie_mut(PLAYER).unwrap().qualities = Some(q);
        let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
        w.start_loot_all(CORPSE);
        assert_eq!(
            w.loot_all_step(&mut req, &mut out, NOW),
            Some(LootAllEnd::Overloaded)
        );
        assert!(sent_items(&req).is_empty());
        assert_eq!(
            lines(&out),
            ["Loot All stopped because you are carrying too much."]
        );
    }

    #[test]
    fn loot_all_stops_when_the_container_closes() {
        let mut w = corpse_with(&[60, 61], 102);
        let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
        w.start_loot_all(CORPSE);
        w.loot_all_step(&mut req, &mut out, NOW);
        taken(&mut w, ObjectId(60));
        w.ground_object = None;
        assert_eq!(
            w.loot_all_step(&mut req, &mut out, NOW),
            Some(LootAllEnd::Closed)
        );
        assert_eq!(sent_items(&req), [ObjectId(60)]);
        assert!(!w.loot_all_running());
    }

    const KEY_CLASS: u32 = 500;

    /// Name `item` the Quest Key, of the key's class.
    fn quest_key(w: &mut World, item: ObjectId) {
        let pwd = &mut w.weenie_mut(item).unwrap().pwd;
        pwd.name = "Quest Key".into();
        pwd.wcid = KEY_CLASS;
    }

    /// The player carries `item`, a Quest Key, in the main pack.
    fn carry_key(w: &mut World, item: ObjectId) {
        let mut wn = crate::weenie::Weenie::new(item);
        wn.valid = true;
        wn.pwd.container_id = Some(PLAYER);
        w.tables.weenies.insert(item, wn);
        quest_key(w, item);
        let contents = [ContentProfile {
            iid: item,
            container_properties: 0,
        }];
        w.view_object_contents(PLAYER, &contents, &mut RecordingSink::default());
    }

    /// An assessment of `item` that says one character may carry `limit` of it.
    fn assessed_unique(w: &mut World, item: ObjectId, limit: i32) {
        let tables = pyreal_protocol::types::PropertyTables {
            ints: Some(pyreal_protocol::archive::PackedHash {
                table_size: 16,
                entries: vec![(UNIQUE, limit)],
            }),
            ..Default::default()
        };
        let profile = pyreal_protocol::types::AppraisalProfile {
            tables,
            ..Default::default()
        };
        w.appraisal.set(item, profile);
    }

    #[test]
    fn loot_all_leaves_out_a_unique_item_the_player_already_carries() {
        let mut w = corpse_with(&[60, 61], 102);
        quest_key(&mut w, ObjectId(60));
        carry_key(&mut w, ObjectId(70));
        // The carried key was assessed; the corpse's copy was not.
        assessed_unique(&mut w, ObjectId(70), 1);
        let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
        w.start_loot_all(CORPSE);
        w.loot_all_step(&mut req, &mut out, NOW);
        assert_eq!(sent_items(&req), [ObjectId(61)]);
        taken(&mut w, ObjectId(61));
        assert_eq!(
            w.loot_all_step(&mut req, &mut out, NOW),
            Some(LootAllEnd::Done)
        );
        assert_eq!(sent_items(&req), [ObjectId(61)]);
        assert_eq!(
            lines(&out),
            ["Left the Quest Key behind because you can carry only one."]
        );
    }

    #[test]
    fn loot_all_takes_a_normal_item_of_a_class_the_player_carries() {
        let mut w = corpse_with(&[60], 102);
        quest_key(&mut w, ObjectId(60));
        carry_key(&mut w, ObjectId(70));
        let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
        w.start_loot_all(CORPSE);
        w.loot_all_step(&mut req, &mut out, NOW);
        assert_eq!(sent_items(&req), [ObjectId(60)]);
        taken(&mut w, ObjectId(60));
        assert_eq!(
            w.loot_all_step(&mut req, &mut out, NOW),
            Some(LootAllEnd::Done)
        );
        assert!(lines(&out).is_empty(), "{:?}", lines(&out));
    }

    #[test]
    fn loot_all_skips_a_once_only_refusal_carries_on_and_never_tries_it_again() {
        let mut w = corpse_with(&[60, 61], 102);
        quest_key(&mut w, ObjectId(60));
        carry_key(&mut w, ObjectId(70));
        let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
        w.start_loot_all(CORPSE);
        w.loot_all_step(&mut req, &mut out, NOW);
        assert_eq!(sent_items(&req), [ObjectId(60)]);
        // Empyrean: the unique error, then the attempt-failed with no reason.
        w.note_loot_refusal(TOO_MANY_UNIQUE, false);
        w.note_loot_refusal(0, true);
        w.request_lock.clear();
        w.loot_all_step(&mut req, &mut out, NOW);
        assert_eq!(sent_items(&req), [ObjectId(60), ObjectId(61)]);
        taken(&mut w, ObjectId(61));
        assert_eq!(
            w.loot_all_step(&mut req, &mut out, NOW),
            Some(LootAllEnd::Done)
        );
        let left = "Left the Quest Key behind because you can carry only one.";
        assert_eq!(lines(&out), [left]);
        // A second run over the same corpse leaves it without asking.
        let mut out = RecordingSink::default();
        w.start_loot_all(CORPSE);
        assert_eq!(
            w.loot_all_step(&mut req, &mut out, NOW),
            Some(LootAllEnd::Done)
        );
        assert_eq!(sent_items(&req).len(), 2);
        assert_eq!(lines(&out), [left]);
    }

    #[test]
    fn loot_all_reads_aces_silent_unique_refusal_and_remembers_a_finished_quest() {
        let mut w = corpse_with(&[60, 61], 102);
        quest_key(&mut w, ObjectId(60));
        carry_key(&mut w, ObjectId(70));
        let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
        w.start_loot_all(CORPSE);
        w.loot_all_step(&mut req, &mut out, NOW);
        // ACE: the attempt-failed alone, with no reason, for a class the player carries.
        w.note_loot_refusal(0, true);
        w.request_lock.clear();
        w.loot_all_step(&mut req, &mut out, NOW);
        assert_eq!(
            lines(&out),
            ["Left the Quest Key behind because you can carry only one."]
        );
        // A quest the player can't do again leaves its item on every later corpse.
        quest_key(&mut w, ObjectId(61));
        w.weenie_mut(ObjectId(61)).unwrap().pwd.name = "Quest Gem".into();
        w.weenie_mut(ObjectId(61)).unwrap().pwd.wcid = 501;
        w.note_loot_refusal(QUEST_TOO_MANY, false);
        w.request_lock.clear();
        assert_eq!(
            w.loot_all_step(&mut req, &mut out, NOW),
            Some(LootAllEnd::Done)
        );
        assert_eq!(
            lines(&out).last().map(String::as_str),
            Some("Left the Quest Gem behind because you have finished its quest as many times as you can.")
        );
        assert!(w.loot_memory.done_classes.contains(&501));
    }

    #[test]
    fn loot_all_still_stops_at_a_full_pack_after_leaving_a_unique_item() {
        let mut w = corpse_with(&[60, 61], 0);
        quest_key(&mut w, ObjectId(60));
        assessed_unique(&mut w, ObjectId(60), 1);
        carry_key(&mut w, ObjectId(70));
        let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
        w.start_loot_all(CORPSE);
        assert_eq!(
            w.loot_all_step(&mut req, &mut out, NOW),
            Some(LootAllEnd::PackFull)
        );
        assert!(sent_items(&req).is_empty());
        let lines = lines(&out);
        assert_eq!(
            lines.first().map(String::as_str),
            Some("Left the Quest Key behind because you can carry only one.")
        );
        assert_eq!(
            lines.last().map(String::as_str),
            Some("Loot All stopped because your pack is full.")
        );
    }

    #[test]
    fn loot_all_counts_other_refusals_as_before() {
        let mut w = corpse_with(&[60, 61], 102);
        let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
        w.start_loot_all(CORPSE);
        w.loot_all_step(&mut req, &mut out, NOW);
        // A refusal with another reason (ActionCancelled) is only skipped.
        w.note_loot_refusal(0x0036, true);
        w.request_lock.clear();
        w.loot_all_step(&mut req, &mut out, NOW);
        taken(&mut w, ObjectId(61));
        w.loot_all_step(&mut req, &mut out, NOW);
        assert_eq!(lines(&out), ["Loot All left 1 item behind."]);
        assert!(w.loot_memory.by_container.is_empty());
    }

    #[test]
    fn loot_all_only_skips_an_item_of_a_carried_class_refused_for_another_reason() {
        let mut w = corpse_with(&[60], 102);
        quest_key(&mut w, ObjectId(60));
        carry_key(&mut w, ObjectId(70));
        let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
        w.start_loot_all(CORPSE);
        w.loot_all_step(&mut req, &mut out, NOW);
        // Empyrean: an ordinary weenie error, then the attempt-failed with no reason.
        w.note_loot_refusal(0x002A, false);
        w.note_loot_refusal(0, true);
        w.request_lock.clear();
        w.loot_all_step(&mut req, &mut out, NOW);
        assert_eq!(lines(&out), ["Loot All left 1 item behind."]);
        assert!(w.loot_memory.by_container.is_empty());
    }

    #[test]
    fn loot_all_starts_only_on_the_open_ground_container() {
        let mut w = corpse_with(&[60], 102);
        assert!(!w.start_loot_all(ObjectId(51)));
        w.ground_object = None;
        assert!(!w.start_loot_all(CORPSE));
        assert!(!w.loot_all_running());
    }

    fn batch_requests(req: &RecordingRequests) -> Vec<pyreal_protocol::extensions::LootAll> {
        req.0
            .iter()
            .filter_map(|r| match r {
                Request::LootAll(m) => Some(m.clone()),
                _ => None,
            })
            .collect()
    }

    fn answer(
        request_id: u32,
        end: pyreal_protocol::extensions::LootAllEnd,
        refused: &[(u32, u32, &str)],
    ) -> pyreal_protocol::extensions::LootAllResult {
        pyreal_protocol::extensions::LootAllResult {
            request_id,
            container: CORPSE.0,
            end,
            taken: Vec::new(),
            refused: refused
                .iter()
                .map(
                    |(item, weenie_error, text)| pyreal_protocol::extensions::LootRefused {
                        item: *item,
                        weenie_error: *weenie_error,
                        text: (*text).to_owned(),
                    },
                )
                .collect(),
        }
    }

    #[test]
    fn a_world_with_the_extension_gets_one_request_and_no_item_moves() {
        use pyreal_protocol::extensions::LootAllEnd as End;
        let mut w = corpse_with(&[60, 61, 62], 102);
        w.loot_all_batch = true;
        let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
        assert!(w.start_loot_all(CORPSE));
        assert_eq!(w.loot_all_step(&mut req, &mut out, NOW), None);
        assert_eq!(w.loot_all_step(&mut req, &mut out, ServerTime(2.0)), None);
        let sent = batch_requests(&req);
        assert_eq!(sent.len(), 1, "one request, whatever the frames");
        assert_eq!((sent[0].container, sent[0].flags), (CORPSE.0, 0));
        assert!(sent[0].items.is_empty(), "everything");
        assert!(sent_items(&req).is_empty(), "no single moves");
        // The items stay where they are until the world's own messages move them.
        assert_eq!(w.loot_items(CORPSE).len(), 3);
        // An answer to another request is not this one's.
        w.receive_loot_all_result(&answer(sent[0].request_id + 1, End::DONE, &[]), &mut out);
        assert!(w.loot_all_running());
        w.receive_loot_all_result(&answer(sent[0].request_id, End::DONE, &[]), &mut out);
        assert!(!w.loot_all_running());
        assert!(lines(&out).is_empty(), "{:?}", lines(&out));
    }

    #[test]
    fn a_batch_answer_says_what_was_left_and_why() {
        use pyreal_protocol::extensions::LootAllEnd as End;
        let mut w = corpse_with(&[60, 61, 62, 63], 102);
        quest_key(&mut w, ObjectId(60));
        carry_key(&mut w, ObjectId(70));
        w.loot_all_batch = true;
        let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
        w.start_loot_all(CORPSE);
        w.loot_all_step(&mut req, &mut out, NOW);
        let id = batch_requests(&req)[0].request_id;
        w.receive_loot_all_result(
            &answer(
                id,
                End::DONE,
                &[
                    (60, TOO_MANY_UNIQUE, ""),
                    (61, 0, "You can't pick that up."),
                    (62, 0, "You can't pick that up."),
                    (63, 0, ""),
                ],
            ),
            &mut out,
        );
        assert_eq!(
            lines(&out),
            [
                "Left the Quest Key behind because you can carry only one.",
                "You can't pick that up.",
                "Loot All left 3 items behind.",
            ]
        );
        // The once-only item stays out of the next request while the player carries one.
        let mut req = RecordingRequests::default();
        w.start_loot_all(CORPSE);
        w.loot_all_step(&mut req, &mut out, NOW);
        assert_eq!(batch_requests(&req)[0].items, [61, 62, 63]);
    }

    #[test]
    fn a_busy_player_is_asked_again_and_a_full_pack_says_so_once() {
        use pyreal_protocol::extensions::LootAllEnd as End;
        let mut w = corpse_with(&[60, 61], 102);
        w.loot_all_batch = true;
        let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
        w.start_loot_all(CORPSE);
        w.loot_all_step(&mut req, &mut out, NOW);
        let first = batch_requests(&req)[0].request_id;
        w.receive_loot_all_result(&answer(first, End::BUSY, &[]), &mut out);
        assert!(w.loot_all_running());
        w.loot_all_step(&mut req, &mut out, ServerTime(1.1));
        w.loot_all_step(&mut req, &mut out, ServerTime(1.5));
        assert_eq!(batch_requests(&req).len(), 1, "not yet");
        w.loot_all_step(&mut req, &mut out, ServerTime(2.0));
        let sent = batch_requests(&req);
        assert_eq!(sent.len(), 2);
        assert_ne!(sent[1].request_id, first);
        let refused = [
            (60, 0, "Unable to put Gem into container"),
            (61, 0, "Unable to put Sword into container"),
        ];
        w.receive_loot_all_result(
            &answer(sent[1].request_id, End::PACK_FULL, &refused),
            &mut out,
        );
        assert_eq!(lines(&out), ["Loot All stopped because your pack is full."]);
        assert!(!w.loot_all_running());
    }

    #[test]
    fn a_batch_ends_with_a_line_when_the_world_is_busy_too_long_or_never_answers() {
        use pyreal_protocol::extensions::LootAllEnd as End;
        let mut w = corpse_with(&[60], 102);
        w.loot_all_batch = true;
        let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
        w.start_loot_all(CORPSE);
        let mut t = 1.0;
        for _ in 0..=BUSY_TRIES {
            w.loot_all_step(&mut req, &mut out, ServerTime(t));
            t += 1.0;
            w.loot_all_step(&mut req, &mut out, ServerTime(t));
            let id = batch_requests(&req).last().unwrap().request_id;
            w.receive_loot_all_result(&answer(id, End::BUSY, &[]), &mut out);
            t += 1.0;
        }
        assert_eq!(lines(&out), ["Loot All stopped because you are busy."]);
        assert!(!w.loot_all_running());
        let mut out = RecordingSink::default();
        w.start_loot_all(CORPSE);
        w.loot_all_step(&mut req, &mut out, ServerTime(100.0));
        assert_eq!(
            w.loot_all_step(&mut req, &mut out, ServerTime(100.0 + BATCH_WAIT + 1.0)),
            Some(LootAllEnd::NoAnswer)
        );
        assert_eq!(
            lines(&out),
            ["Loot All stopped because the game did not answer."]
        );
    }

    #[test]
    fn a_refusal_line_is_the_world_s_text_or_the_game_s_own() {
        assert_eq!(refusal_line(0, ""), None);
        assert_eq!(
            refusal_line(0, "You are too encumbered to carry that!").as_deref(),
            Some("You are too encumbered to carry that!")
        );
        // 0x0584, a literal: the game's own text.
        assert_eq!(
            refusal_line(TOO_MANY_UNIQUE, "").as_deref(),
            pyreal_client_contract::chat::failure::handle_failure_event(TOO_MANY_UNIQUE, "")
                .map(|c| c.body)
                .as_deref()
        );
    }

    #[test]
    fn a_batch_s_items_leave_the_corpse_by_the_world_s_own_messages() {
        use crate::qualities::{StatKey, StatType, StatValue};
        let mut w = corpse_with(&[60, 61], 102);
        w.loot_all_batch = true;
        let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
        w.start_loot_all(CORPSE);
        w.loot_all_step(&mut req, &mut out, NOW);
        // As a take: the public Container update, then `0x0022`, with no move of the client's out.
        for (slot, item) in [(0, ObjectId(60)), (1, ObjectId(61))] {
            let key = StatKey::new(StatType::Iid, 2);
            assert!(w.apply_stat_update(item, key, StatValue::Iid(PLAYER), 1, &mut out));
            w.server_says_move_item(item, PLAYER, slot, ObjectId(0), 0, true, &mut out);
        }
        assert!(
            w.loot_items(CORPSE).is_empty(),
            "{:?}",
            w.loot_items(CORPSE)
        );
        assert_eq!(
            w.weenie(ObjectId(60)).unwrap().pwd.container_id,
            Some(PLAYER)
        );
    }

    const PEA: u32 = 8330;
    const PEAS: ObjectId = ObjectId(80);

    /// A corpse with a helm (60) and a pea (61), and a pack that holds a stack of the peas.
    fn corpse_with_a_pea() -> World {
        let mut w = corpse_with(&[60, 61], 102);
        let mut held = crate::weenie::Weenie::new(PEAS);
        held.valid = true;
        held.pwd.container_id = Some(PLAYER);
        w.tables.weenies.insert(PEAS, held);
        for (id, size) in [(PEAS, 7), (ObjectId(61), 1)] {
            let pwd = &mut w.weenie_mut(id).unwrap().pwd;
            pwd.wcid = PEA;
            pwd.name = "Gold Pea".into();
            pwd.stack_size = Some(size);
            pwd.max_stack_size = Some(100);
        }
        let mut pack = crate::objects::ObjectInventory::new(PLAYER);
        pack.items = vec![PEAS];
        w.tables.inventories.insert(PLAYER, pack);
        w
    }

    /// The merges sent: from, onto and how many.
    fn merges(req: &RecordingRequests) -> Vec<(ObjectId, ObjectId, i32)> {
        req.0
            .iter()
            .filter_map(|r| match r {
                Request::StackableMerge(m) => Some((m.merge_from, m.merge_to, m.amount)),
                _ => None,
            })
            .collect()
    }

    /// The server is too busy for the move that is out: its error, then the attempt-failed.
    fn too_busy(w: &mut World, out: &mut RecordingSink) {
        w.note_loot_refusal(TOO_BUSY, false);
        let item = w.request_lock.object.unwrap();
        w.server_says_attempt_failed(item, 0, out);
    }

    #[test]
    fn loot_all_merges_a_pea_again_after_the_server_was_too_busy() {
        let mut w = corpse_with_a_pea();
        let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
        w.start_loot_all(CORPSE);
        w.loot_all_step(&mut req, &mut out, NOW);
        taken(&mut w, ObjectId(60));
        // The pea goes while the character still stands up from the helm.
        w.loot_all_step(&mut req, &mut out, NOW);
        let merge = (ObjectId(61), PEAS, 1);
        assert_eq!(merges(&req), [merge]);
        too_busy(&mut w, &mut out);
        // It is not sent again at once, but after a moment.
        assert_eq!(w.loot_all_step(&mut req, &mut out, NOW), None);
        assert_eq!(merges(&req), [merge]);
        let later = ServerTime(NOW.0 + BUSY_RETRY);
        assert_eq!(w.loot_all_step(&mut req, &mut out, later), None);
        assert_eq!(merges(&req), [merge, merge]);
        taken(&mut w, ObjectId(61));
        assert_eq!(
            w.loot_all_step(&mut req, &mut out, later),
            Some(LootAllEnd::Done)
        );
        assert!(!lines(&out).iter().any(|l| l.contains("behind")));
    }

    #[test]
    fn loot_all_leaves_an_item_the_server_stays_too_busy_for_and_goes_on() {
        let mut w = corpse_with(&[60, 61], 102);
        let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
        w.start_loot_all(CORPSE);
        let mut now = NOW;
        for _ in 0..=BUSY_TRIES {
            w.loot_all_step(&mut req, &mut out, now);
            too_busy(&mut w, &mut out);
            w.loot_all_step(&mut req, &mut out, now);
            now.0 += BUSY_RETRY;
        }
        let mut sent = vec![ObjectId(60); BUSY_TRIES as usize + 1];
        sent.push(ObjectId(61));
        assert_eq!(sent_items(&req), sent);
        taken(&mut w, ObjectId(61));
        w.loot_all_step(&mut req, &mut out, now);
        assert_eq!(
            lines(&out).last().map(String::as_str),
            Some("Loot All left 1 item behind.")
        );
    }

    #[test]
    fn loot_all_waits_to_merge_once_the_server_refused_one_too_soon() {
        let mut w = corpse_with_a_pea();
        let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
        let later = ServerTime(NOW.0 + BUSY_RETRY);
        // A server that has refused none gets the pea at once.
        w.start_loot_all(CORPSE);
        w.loot_all_step(&mut req, &mut out, NOW);
        taken(&mut w, ObjectId(60));
        w.loot_all_step(&mut req, &mut out, NOW);
        assert_eq!(merges(&req).len(), 1);
        too_busy(&mut w, &mut out);
        w.loot_all_step(&mut req, &mut out, NOW);
        w.stop_loot_all();
        // The next run waits before the pea, and takes what needs its own place at once.
        let corpse = w.tables.inventories.get_mut(CORPSE).unwrap();
        corpse.items.insert(0, ObjectId(60));
        w.start_loot_all(CORPSE);
        w.loot_all_step(&mut req, &mut out, NOW);
        assert_eq!(sent_items(&req), [ObjectId(60), ObjectId(60)]);
        taken(&mut w, ObjectId(60));
        assert_eq!(w.loot_all_step(&mut req, &mut out, NOW), None);
        assert_eq!(merges(&req).len(), 1);
        w.loot_all_step(&mut req, &mut out, later);
        assert_eq!(merges(&req).len(), 2);
    }

    #[test]
    fn loot_all_with_a_full_pack_still_takes_what_joins_a_stack() {
        let mut w = corpse_with_a_pea();
        // The peas fill the only slot, and the helm comes first.
        w.weenie_mut(PLAYER).unwrap().pwd.items_capacity = Some(1);
        let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
        w.start_loot_all(CORPSE);
        assert_eq!(w.loot_all_step(&mut req, &mut out, NOW), None);
        assert_eq!(merges(&req), [(ObjectId(61), PEAS, 1)]);
        taken(&mut w, ObjectId(61));
        assert_eq!(
            w.loot_all_step(&mut req, &mut out, NOW),
            Some(LootAllEnd::PackFull)
        );
        assert!(sent_items(&req).is_empty());
        assert_eq!(lines(&out), ["Loot All stopped because your pack is full."]);
    }

    #[test]
    fn loot_all_puts_an_item_the_server_will_not_merge_in_its_own_slot() {
        let mut w = corpse_with_a_pea();
        let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
        w.start_loot_all(CORPSE);
        w.loot_all_step(&mut req, &mut out, NOW);
        taken(&mut w, ObjectId(60));
        w.loot_all_step(&mut req, &mut out, NOW);
        assert_eq!(merges(&req).len(), 1);
        // ACE's refusal of a merge has no reason, as its refusal at a carry limit has none.
        w.server_says_attempt_failed(ObjectId(61), 0, &mut out);
        assert_eq!(w.loot_all_step(&mut req, &mut out, NOW), None);
        assert_eq!(merges(&req).len(), 1);
        assert_eq!(sent_items(&req), [ObjectId(60), ObjectId(61)]);
        assert!(!lines(&out).iter().any(|l| l.contains("behind")));
        // Refused there too, it is left.
        w.server_says_attempt_failed(ObjectId(61), 0, &mut out);
        assert_eq!(
            w.loot_all_step(&mut req, &mut out, NOW),
            Some(LootAllEnd::Done)
        );
        assert_eq!(sent_items(&req).len(), 2);
    }
}
