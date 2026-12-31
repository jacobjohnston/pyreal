//! RynthSort in the game. Its rules, its order and its pace are
//! [`pyreal_automation::rynth_sort`]; here is what it sees of the packs, how its moves are sent,
//! what the pack jobs' profiles pick, the `/rsort` words, and its file ([`store`]).
//!
//! It works whether the macro runs or not, as RynthSort does, one move at a time through the
//! host's action queue. A world that turns Loot sorting off turns it off too, and so does the
//! Automations switch.

pub mod store;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use pyreal_automation::auto_vendor::{planner, Carried, Seen};
use pyreal_automation::rynth_sort::{
    kinds, Bot, Desk, Event, GateInputs, JobAnswer, JobAnswers, JobKind, LootWatch, MoveKind,
    Observed, Packs, Refusal, Reply, Screen, ScreenAsk, ScreenInputs, Selected, SortCommand,
    SortItem, SortMove, SortPack, SortSettings, SortSlot, SortWorld, Verb,
};
use pyreal_automation::{Mark, Phase};
use pyreal_client_runtime::frame_hook::HookFrame;
use pyreal_client_runtime::platform::files as disk;
use pyreal_plugin_api::{LogCat, Value};
use pyreal_primitives::ObjectId;

use super::auto_vendor::{is_focus, kept, profile_file};
use super::autotrade::{self, Judged};
use super::inventory::Looting;
use super::{loot_edit, Native, NATIVE};
use crate::actions::ActionQueue;
use crate::loot::{LootAction, Profile};
use crate::trace::cat_log;
use store::Store;

/// The client feature a world's policy turns RynthSort off by.
pub const FEATURE: &str = "auto_sort";
/// How long after a change the file is written, in seconds.
const SAVE_AFTER: f64 = 0.75;
/// How often the window's contents are made again while it is open, in seconds.
const SCREEN_EVERY: f64 = 0.5;
/// How long the profiles' answers are used while nothing carried changes, in milliseconds.
const JOBS_FOR_MS: i64 = 3000;
/// How long after a move lands RynthSort still counts as moving, in milliseconds.
const MOVING_HOLD_MS: i64 = 1500;
/// The class id of an object that holds others.
const CONTAINER: u32 = 10;

/// What `/rsort` asked of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowAsk {
    Toggle,
    Show,
}

/// What the profiles last answered, and to what.
#[derive(Debug)]
struct JobsAsked {
    at: i64,
    wanted: Vec<JobKind>,
    mule: String,
    items: Vec<u32>,
    answers: JobAnswers,
}

/// What stands between the sorter and the game from one frame to the next.
#[derive(Debug, Default)]
struct Hands {
    looting: LootWatch,
    /// The move in the action queue.
    waiting: Option<i64>,
    refusal: Option<Refusal>,
    jobs: Option<JobsAsked>,
    /// AutoVendor's `default.utl`, for the Sell packs.
    sell: Looting,
    sell_file: Option<(PathBuf, String)>,
    /// The mule's profile, for the Mule packs.
    mule: Option<(PathBuf, Vec<u8>, Profile)>,
    judged: Judged,
}

/// RynthSort's share of the client's automation.
#[derive(Debug, Default)]
pub struct RynthSort {
    desk: Desk,
    store: Option<Store>,
    /// The next save keeps the file it writes over.
    backup: bool,
    /// When the change waiting to be written was made (frame time).
    changed_at: Option<f64>,
    hands: Hands,
    /// The object selected in the game, and its name.
    selected: (u32, String),
    window: Option<WindowAsk>,
    /// The window is open.
    shown: bool,
    screen: Option<Arc<Screen>>,
    /// The moves landed at the last frame, and when the last one did.
    landed: (usize, Option<i64>),
    /// A move is out, or one landed just now.
    moving: bool,
    screen_at: f64,
    stale: bool,
    /// Auto Cram stands aside while this is set.
    cram_aside: Arc<AtomicBool>,
    said: Vec<String>,
}

impl RynthSort {
    pub(super) fn new(
        files: Option<&super::files::layout::Files>,
        character: &str,
        cram_aside: Arc<AtomicBool>,
    ) -> Self {
        let server = files.map_or("", |f| f.world.as_str());
        let store = files.map(|f| Store::new(&f.root, server, character));
        let loaded = store.as_ref().map(Store::load).unwrap_or_default();
        let mut said = Vec::new();
        if let Some(why) = &loaded.problem {
            cat_log!(warn, "automation", LogCat::Inventory, "RynthSort's rules did not read, so it starts with none; the file is kept as .bak at the next save: {why}");
        }
        if let (true, Some(s)) = (loaded.imported, &store) {
            let d = &loaded.data;
            let took = format!("Took over the RynthSort script's rules for {character}");
            said.push(match s.save(d, false) {
                Ok(()) => format!(
                    "{took} ({} rules, auto-sort {}).",
                    d.rules.len(),
                    if d.settings.auto { "on" } else { "off" }
                ),
                Err(why) => format!("{took}, but couldn't save them: {why}"),
            });
        }
        Self {
            window: loaded.data.settings.window_open.then_some(WindowAsk::Show),
            desk: Desk::new(server, character, loaded.data),
            store,
            backup: loaded.problem.is_some(),
            cram_aside,
            said,
            ..Self::default()
        }
    }

    /// Goes on as `old` was, with this engine's Auto Cram.
    pub(super) fn go_on_from(&mut self, old: Self) {
        let aside = std::mem::take(&mut self.cram_aside);
        *self = old;
        self.cram_aside = aside;
    }

    /// Whether it is moving items: a run of moves with short gaps between them reads as one.
    fn follow_moves(&mut self, may: bool, ms: i64) {
        let moved = self.desk.sorter.moved;
        if moved > self.landed.0 {
            self.landed.1 = Some(ms);
        }
        self.landed.0 = moved;
        self.moving = may
            && (self.desk.sorter.moving() != 0
                || self.landed.1.is_some_and(|t| ms - t < MOVING_HOLD_MS));
    }

    /// The player's marks: a Sell pack leaves what is marked Keep, as AutoVendor does.
    pub(super) fn set_marks(&mut self, marks: &BTreeMap<u32, Mark>) {
        self.hands.sell.set_marks(kept(marks));
        self.hands.jobs = None;
    }

    /// The answer to its move: `true` when it was one.
    pub(super) fn settle(&mut self, id: i64, result: &Result<(), String>) -> bool {
        if self.hands.waiting != Some(id) {
            return false;
        }
        self.hands.waiting = None;
        self.hands.refusal = result.as_ref().err().and_then(|why| refusal(why));
        true
    }

    /// Stop All and Panic end a sort under way; Auto-sort stays as it is.
    pub(super) fn cancel(&mut self) {
        self.desk.sorter.stop();
        self.stale = true;
    }

    /// Writes a change not yet written.
    pub(super) fn flush(&mut self) {
        if self.changed_at.take().is_none() {
            return;
        }
        let Some(store) = &self.store else { return };
        match store.save(&self.desk.sorter.data, self.backup) {
            Ok(()) => self.backup = false,
            Err(why) => {
                cat_log!(
                    warn,
                    "automation",
                    LogCat::Inventory,
                    "RynthSort's rules were not saved: {why}"
                );
                self.said
                    .push(format!("The rules could not be saved: {why}"));
            }
        }
    }

    fn selection(&self) -> Selected {
        match &self.desk.sorter.packs {
            Some(p) => Selected::find(p, self.selected.0, &self.selected.1),
            None => Selected::NoPacks,
        }
    }

    /// Does what the last step or the player's word left to do.
    fn drain(&mut self, now: f64) {
        for e in std::mem::take(&mut self.desk.sorter.events) {
            self.stale = true;
            match e {
                Event::Save { backup } => {
                    self.backup |= backup;
                    self.changed_at = Some(now);
                }
                Event::Say(line) => self.said.push(line),
            }
        }
    }

    /// Makes the window's contents again when that is due.
    fn draw(&mut self, now: f64) {
        if !self.shown {
            self.screen = None;
            return;
        }
        let due = self.stale
            || self.screen.is_none()
            || now - self.screen_at >= SCREEN_EVERY
            || now < self.screen_at;
        if !due {
            return;
        }
        self.stale = false;
        self.screen_at = now;
        let inputs = ScreenInputs {
            character: &self.desk.character,
            server: &self.desk.server,
            warnings: &[],
            layouts: self.desk.layouts,
        };
        let made = Screen::build(&self.desk.sorter, &self.desk.session, &inputs);
        // The same contents stay the same picture, so nothing is laid out again for them.
        if self.screen.as_deref() != Some(&made) {
            self.screen = Some(Arc::new(made));
        }
    }
}

/// What a move's failure says. One the server never answered is left to the sorter's own wait.
fn refusal(why: &str) -> Option<Refusal> {
    match why {
        "timeout" | "stopped" => None,
        // Never sent, or the character was too busy, or did too much at once.
        "busy" | "refused (0x001D)" | "refused (0x0045)" => Some(Refusal::TooBusy),
        _ => Some(Refusal::Refused),
    }
}

/// The host's clock in whole milliseconds.
fn millis(secs: f64) -> i64 {
    std::time::Duration::try_from_secs_f64(secs)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// The packs as the client has them, or `None` before it has any.
fn packs_of(frame: &HookFrame<'_>) -> Option<Packs> {
    let (world, view) = (frame.world, frame.view);
    let me = world.player?;
    let capacity_of = |id: ObjectId| {
        view.items_capacity(id)
            .or_else(|| {
                world
                    .weenie(id)
                    .and_then(|w| w.pwd.items_capacity)
                    .map(i32::from)
            })
            .map(|c| usize::try_from(c).unwrap_or(0))
    };
    let items_in = |pack: ObjectId| -> Vec<SortItem> {
        view.container_contents(pack)
            .iter()
            .filter_map(|id| {
                let w = world.weenie(*id)?;
                let held = w.pwd.wielder_id == Some(me);
                (!held && !w.is_container()).then(|| SortItem {
                    id: id.0,
                    name: w.pwd.name.as_str().into(),
                    class: kinds::classify(w.pwd.obj_type, w.pwd.bitfield, &w.pwd.name),
                    wcid: w.pwd.wcid,
                    stack: u32::from(w.pwd.stack_size.unwrap_or(1)).max(1),
                    max_stack: u32::from(w.pwd.max_stack_size.unwrap_or(1)).max(1),
                })
            })
            .collect()
    };
    let column = view.contained_containers(me);
    let mut packs = Packs {
        main: SortPack {
            id: me.0,
            name: "Main pack".into(),
            capacity: capacity_of(me).unwrap_or(0),
            items: items_in(me),
            column: 0,
        },
        worn: view.equipment(me).iter().map(|(id, _)| id.0).collect(),
        ..Packs::default()
    };
    for id in column {
        let w = world.weenie(*id);
        let focus = w.is_some_and(is_focus);
        let capacity = if focus { Some(0) } else { capacity_of(*id) };
        packs.slots.push(SortSlot { id: id.0, capacity });
        let items = items_in(*id);
        // A pack not described yet counts once it holds something, so the numbers below it are right.
        if capacity.map_or(!items.is_empty(), |c| c > 0) {
            packs.sides.push(SortPack {
                id: id.0,
                name: w.map_or("", |w| w.pwd.name.as_str()).into(),
                capacity: capacity.unwrap_or(0),
                items,
                column: 0,
            });
        }
    }
    if packs.main.items.is_empty() && column.is_empty() && packs.worn.is_empty() {
        return None;
    }
    packs.slots.sort_by_key(|s| s.id);
    let column: Vec<u32> = column.iter().map(|id| id.0).collect();
    packs.order_by_column(&column);
    Some(packs)
}

/// The game as the sorter sees it for one frame.
struct Eyes<'a, 'f> {
    native: &'a mut Native,
    frame: &'a HookFrame<'f>,
    actions: &'a mut ActionQueue,
    hands: &'a mut Hands,
}

impl SortWorld for Eyes<'_, '_> {
    fn packs(&mut self) -> Option<Packs> {
        packs_of(self.frame)
    }

    fn gate(&mut self, now: i64) -> GateInputs {
        let world = self.frame.world;
        let open = world
            .ground_object
            .map(|c| (c.0, world.inventory(c).map(|i| i.items.len())));
        GateInputs {
            in_portal_space: self.frame.session.portal_space,
            looting: self.hands.looting.update(open, now),
            vendor_open: world.shop.vendor_id.is_some() && world.shop.is_open(),
            trading: self.frame.view.trade().open,
            busy: world.ready_for_inventory_request().is_err()
                || world.item_run.is_some()
                || world.loot_all.is_some()
                || world.magic.busy_count > 0
                || world.magic.casting,
            bot: self.native.bot_now(self.actions),
        }
    }

    fn send(&mut self, mv: &SortMove) -> bool {
        self.hands.refusal = None;
        self.hands.waiting = None;
        let item = mv.item.id;
        let world = self.frame.world;
        let (name, args) = if mv.merge_into != 0 {
            let room = world.weenie(ObjectId(mv.merge_into)).map_or(0, |w| {
                u32::from(w.pwd.max_stack_size.unwrap_or(1))
                    .saturating_sub(u32::from(w.pwd.stack_size.unwrap_or(1)).max(1))
            });
            if room == 0 {
                return false;
            }
            let args = Value::map().with("id", item).with("target", mv.merge_into);
            (
                "items.merge",
                if room < mv.item.stack {
                    args.with("count", room)
                } else {
                    args
                },
            )
        } else {
            let slot = match (mv.kind, mv.place) {
                (MoveKind::Stack, _) | (MoveKind::Reorder, None) => return false,
                (_, place) => place.unwrap_or(0) + 1,
            };
            let slot = u32::try_from(slot).unwrap_or(1);
            (
                "items.move",
                Value::map()
                    .with("id", item)
                    .with("container", mv.dest_id)
                    .with("slot", slot),
            )
        };
        let sent = crate::actions::plan(name, &args, self.frame)
            .and_then(|p| self.actions.push(NATIVE, p, self.frame.local_time));
        match sent {
            Ok(id) => {
                self.hands.waiting = Some(id);
                true
            }
            Err(why) => {
                cat_log!(debug, "automation", LogCat::Inventory, "RynthSort: {why}");
                false
            }
        }
    }

    fn observe(&mut self, mv: &SortMove) -> Observed {
        let world = self.frame.world;
        let id = ObjectId(mv.item.id);
        let Some(w) = world.weenie(id) else {
            return Observed::default();
        };
        let lock = &world.request_lock;
        let out = self.hands.waiting.is_some()
            || w.waiting
            || (!lock.is_idle() && lock.object == Some(id));
        if out {
            // The client shows a move before the server has answered it.
            return Observed {
                exists: true,
                stack: mv.item.stack,
                ..Observed::default()
            };
        }
        let contents = self.frame.view.container_contents(ObjectId(mv.dest_id));
        Observed {
            exists: true,
            container: w.pwd.container_id.map(|c| c.0).filter(|c| *c != 0),
            worn: crate::reads::holder(w.pwd.wielder_id).is_some(),
            stack: u32::from(w.pwd.stack_size.unwrap_or(1)).max(1),
            slot: contents.iter().position(|i| *i == id),
            refusal: self.hands.refusal,
        }
    }

    fn ask_jobs(&mut self, packs: &Packs, wanted: &[JobKind], mule: &str, now: i64) -> JobAnswers {
        let items: Vec<u32> = packs
            .all()
            .flat_map(|(_, p)| &p.items)
            .filter(|i| i.sortable())
            .map(|i| i.id)
            .collect();
        if let Some(j) = &self.hands.jobs {
            if j.wanted == wanted
                && j.mule == mule
                && j.items == items
                && (0..JOBS_FOR_MS).contains(&(now - j.at))
            {
                return j.answers.clone();
            }
        }
        let mut settled = true;
        let answers: JobAnswers = wanted
            .iter()
            .map(|k| {
                let answer = match k {
                    JobKind::Salvage => self.salvages(&items),
                    JobKind::Sell => self.sells(&items),
                    JobKind::Mule => self.gives(mule, &items),
                };
                let answer = answer.unwrap_or_else(|why| {
                    settled &= why != STILL_JUDGING;
                    JobAnswer::Unknown(why)
                });
                (*k, answer)
            })
            .collect();
        self.hands.jobs = settled.then(|| JobsAsked {
            at: now,
            wanted: wanted.to_vec(),
            mule: mule.to_owned(),
            items,
            answers: answers.clone(),
        });
        answers
    }
}

/// Why a Sell pack has no answer for the moment it takes to judge a full pack.
const STILL_JUDGING: &str = "AutoVendor is still looking at your items";

fn file_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

impl Eyes<'_, '_> {
    /// What the loot profile in use marks Salvage.
    fn salvages(&mut self, items: &[u32]) -> Result<JobAnswer, String> {
        if self.native.rynth_loot_choice().rares_mode {
            return Err("Loot Mode is rares only, so the loot profile isn't used".to_owned());
        }
        let picked = self
            .native
            .looting
            .marked(self.frame, items, LootAction::Salvage)?;
        Ok(JobAnswer::Picks {
            items: picked,
            by: self
                .native
                .looting
                .profile_name()
                .unwrap_or_default()
                .to_owned(),
        })
    }

    /// What AutoVendor would sell with no particular vendor open: by its `default.utl`.
    fn sells(&mut self, items: &[u32]) -> Result<JobAnswer, String> {
        let none = || "AutoVendor has no default.utl profile".to_owned();
        let files = self.native.files.as_ref().ok_or_else(none)?;
        let (path, text) = profile_file(files, "default", None).map_err(|_| none())?;
        let file = file_name(&path);
        let h = &mut *self.hands;
        if h.sell_file.as_ref() != Some(&(path.clone(), text.clone())) {
            h.sell.set_profile(&file, Some(&text));
            h.sell_file = Some((path, text));
        }
        if let Some(why) = h.sell.profile_trouble() {
            return Err(format!("AutoVendor's profile could not be read: {why}"));
        }
        let (world, view) = (self.frame.world, self.frame.view);
        let inventory = h.sell.build(self.frame);
        if h.sell.backlog > 0 {
            return Err(STILL_JUDGING.to_owned());
        }
        let carried = items.iter().map(|id| {
            let o = ObjectId(*id);
            let holds = world.weenie(o).is_some_and(|w| {
                crate::reads::class_of(w).0 == CONTAINER || w.pwd.items_capacity.unwrap_or(0) > 0
            });
            let c = Carried {
                takes: view.sell_safety(o).vendor_refusal == Some(0),
                holds,
                focus: world.weenie(o).is_some_and(is_focus),
                ..Carried::default()
            };
            (*id, c)
        });
        let seen = Seen {
            carried: carried.collect(),
            inventory: Arc::new(inventory),
            ..Seen::default()
        };
        let sold = items
            .iter()
            .filter(|id| planner::would_sell(&seen, **id))
            .copied()
            .collect();
        Ok(JobAnswer::Picks {
            items: sold,
            by: file,
        })
    }

    /// What AutoTrade would add when a trade opens with `mule`.
    fn gives(&mut self, mule: &str, items: &[u32]) -> Result<JobAnswer, String> {
        let name = match mule.trim() {
            "" => "default.utl".to_owned(),
            m => format!("{}.utl", autotrade::file_of(m)),
        };
        let none = || format!("AutoTrade has no {name} or default.utl profile");
        let dirs = self.native.trade_dirs().ok_or_else(none)?;
        let path = autotrade::find_profile(&dirs, &name).map_err(|_| none())?;
        let bad = |why: String| format!("AutoTrade's profile could not be read: {why}");
        let bytes = disk::read(&path).map_err(|e| bad(e.to_string()))?;
        let h = &mut *self.hands;
        let same = |(p, b, _): &(PathBuf, Vec<u8>, Profile)| *p == path && *b == bytes;
        if !h.mule.as_ref().is_some_and(same) {
            let profile =
                Profile::read(&loot_edit::decode(&bytes).0).map_err(|e| bad(e.to_string()))?;
            h.judged.clear();
            h.mule = Some((path.clone(), bytes, profile));
        }
        let Some((_, _, profile)) = &h.mule else {
            return Err(none());
        };
        let in_use = self.native.items_in_use();
        let given: BTreeSet<u32> = autotrade::carried(
            self.frame,
            &mut self.native.looting,
            &in_use,
            profile,
            &mut h.judged,
        )
        .into_iter()
        .filter(|i| i.facts.held_back().is_none())
        .filter(|i| matches!(i.say, autotrade::rules::Say::Give { .. }))
        .map(|i| i.id)
        .collect();
        Ok(JobAnswer::Picks {
            items: items
                .iter()
                .filter(|i| given.contains(i))
                .copied()
                .collect(),
            by: file_name(&path),
        })
    }
}

impl Native {
    /// What automation is doing, for the moves to keep out of its way.
    fn bot_now(&self, actions: &ActionQueue) -> Bot {
        let running = self.engine.phase() == Phase::Running;
        let turn = self.engine.current().filter(|_| running);
        let salvage = self.salvage_seen();
        Bot {
            looting: turn == Some("auto-loot"),
            salvaging: running && salvage.busy,
            buffing: matches!(
                turn,
                Some("auto-buff" | "auto-heal" | "assist-buff" | "assist-heal")
            ),
            making_ammo: self.combat.crafting(),
            waiting: actions.is_acting(),
            fighting: turn == Some("auto-combat"),
        }
    }

    /// Whether RynthSort may work here.
    fn may_sort(&self) -> bool {
        self.engine.is_allowed() && self.world.policy.allows_feature(FEATURE)
    }

    /// One frame of RynthSort.
    pub(super) fn rynth_sort_step(&mut self, frame: &HookFrame<'_>, actions: &mut ActionQueue) {
        let now = frame.local_time;
        let ms = millis(now);
        let may = self.may_sort();
        let mut sort = std::mem::take(&mut self.rynth_sort);
        let selected = frame.world.selected.map_or(0, |id| id.0);
        if sort.selected.0 != selected || sort.selected.1.is_empty() {
            let w = frame.world.weenie(ObjectId(selected));
            sort.selected = (selected, w.map_or_else(String::new, |w| w.pwd.name.clone()));
        }
        if may {
            let wall = pyreal_automation::clock::format_wall(self.clock.wall());
            let time = wall.get(11..16).unwrap_or_default();
            if &*sort.desk.sorter.time != time {
                sort.desk.sorter.time = time.into();
            }
            sort.desk.sorter.touch.selected(selected, ms);
            let mut eyes = Eyes {
                native: self,
                frame,
                actions,
                hands: &mut sort.hands,
            };
            sort.desk.sorter.tick(&mut eyes, ms);
        }
        sort.follow_moves(may, ms);
        sort.desk.session.expire(ms);
        sort.drain(now);
        sort.draw(now);
        if sort
            .changed_at
            .is_some_and(|t| now - t >= SAVE_AFTER || now < t)
        {
            sort.flush();
        }
        let auto = may && sort.desk.sorter.data.settings.auto;
        sort.cram_aside.store(auto, Ordering::Relaxed);
        for line in std::mem::take(&mut sort.said) {
            self.tell(format!("RynthSort: {line}"));
        }
        self.rynth_sort = sort;
    }

    /// Whether RynthSort's Auto-sort is on and may work, so the client's other sorting by itself
    /// stands aside.
    #[must_use]
    pub fn auto_sort_on(&self) -> bool {
        self.rynth_sort.desk.sorter.data.settings.auto && self.may_sort()
    }

    /// RynthSort's settings for this character, whether its window is open or not.
    #[must_use]
    pub const fn sort_settings(&self) -> &SortSettings {
        &self.rynth_sort.desk.sorter.data.settings
    }

    /// Whether RynthSort is moving items, for the dashboard's Sort key.
    #[must_use]
    pub const fn sort_moving(&self) -> bool {
        self.rynth_sort.moving
    }

    /// What RynthSort's window shows, while it is open.
    #[must_use]
    pub fn sort_screen(&self) -> Option<Arc<Screen>> {
        self.rynth_sort.screen.clone()
    }

    /// The window is open or shut, which the character's file remembers.
    pub fn set_sort_shown(&mut self, shown: bool) {
        let s = &mut self.rynth_sort;
        if s.shown == shown || s.window.is_some() {
            return;
        }
        s.shown = shown;
        s.stale = true;
        let kept = &mut s.desk.sorter.data.settings.window_open;
        if *kept != shown {
            *kept = shown;
            s.desk.sorter.events.push(Event::Save { backup: false });
        }
    }

    /// What `/rsort` or the character's file asked of the window since the last call.
    pub fn take_sort_window(&mut self) -> Option<WindowAsk> {
        self.rynth_sort.window.take()
    }

    /// What the player asks in RynthSort's window.
    pub fn sort_ask(&mut self, ask: ScreenAsk) {
        let sorts = matches!(ask, ScreenAsk::Sort(_) | ScreenAsk::MoveOnce { .. });
        if sorts && !self.may_sort() {
            return;
        }
        let s = &mut self.rynth_sort;
        let selected = s.selection();
        s.desk.ask(ask, &selected);
        s.stale = true;
    }

    /// `/rsort` with the words after it.
    pub(super) fn sort_word(&mut self, words: &str) -> Result<String, String> {
        let verb = SortCommand::parse(words).verb;
        let moves = matches!(
            verb,
            Verb::On | Verb::Sort(_) | Verb::Unpack(_) | Verb::Back
        );
        if moves && !self.engine.is_allowed() {
            return Err(pyreal_automation::AUTOMATIONS_OFF.to_owned());
        }
        if !self.world.policy.allows_feature(FEATURE) && verb != Verb::Help {
            return Err("This server has turned loot sorting off, and RynthSort with it.".into());
        }
        let s = &mut self.rynth_sort;
        let selected = s.selection();
        s.stale = true;
        match s.desk.run(words, &selected) {
            Reply::Window => {
                s.window = Some(WindowAsk::Toggle);
                Ok(String::new())
            }
            Reply::Done(text) => Ok(text),
            Reply::Failed(text) => Err(text),
            Reply::Quiet => Ok(String::new()),
        }
    }
}

/// Whether `/rsort` with these words moves nothing and changes nothing.
#[must_use]
pub fn only_reads(words: &str) -> bool {
    let verb = SortCommand::parse(words).verb;
    matches!(
        verb,
        Verb::Window | Verb::Status | Verb::Help | Verb::Unknown(_) | Verb::Add(None)
    )
}

#[cfg(test)]
mod tests;
