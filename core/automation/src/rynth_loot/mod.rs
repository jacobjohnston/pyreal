//! The Rynth looter: RynthAi's corpse looting, salvaging and bag combining, in place of
//! Auto-Loot's own when the player picks it.
//!
//! It loots corpses within its range by Loot From: the character's own death corpse first (taken
//! back whole), then a corpse that generated a rare, then the nearest. It opens no chest itself
//! but loots one the player opened. Each item is judged by the loot profile as RynthAi judges it;
//! a rare is always taken, and a scroll of a spell to learn is taken ahead of the profile.
//!
//! What it picked up by a Salvage rule is salvaged, and part-full salvage bags are combined.
//! What was carried already is salvaged only when the player asks for it by command. The walk to a corpse, the floors that hurt and holding back while attacked are Auto-Loot's.
//!
//! RynthAi's other looting work is here too, each in its own file: salvage by command, the chest
//! looter with keys, loot by name, ground loot, mana stones, Aetheria unboxing, and Auto Cram and Auto Stack.

mod aetheria;
mod byname;
mod carried;
mod chestkey;
mod claim;
mod ground;
mod mana;
mod nearby;
mod packs;
pub mod per_day;
mod pickup;
mod salvage;
mod scrolls;
pub mod sell_marks;
mod settings;
mod take;

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use pyreal_plugin_api::combat::CombatEvent;
use pyreal_plugin_api::{AutoDomain, BotFeature, LogCat};

use crate::action::{Action, ActionKind};
use crate::activity::{
    Activity, After, Answer, Priority, Report, Step, View, Want, INTERRUPTED, LET_GO,
};
use crate::character::Stance;
use crate::clock::Budget;
use crate::command::Command;
use crate::inventory::{Inventory, Source, Thing};
use crate::loot::{
    in_hurt, too_busy, walk_leg, Attacks, MOST_WALKS, REFUSED_HOLD, STARVE_AFTER, USE_TIMEOUT,
    WALK_TIMEOUT,
};
use crate::world::Place;

use aetheria::Aetheria;
use byname::ByName;
use carried::Look;
use chestkey::{ChestKeys, KeyStep};
use ground::Ground;
pub use mana::is_stone as is_mana_stone;
use mana::Mana;
use nearby::{Nearby, NearbyStep};
use packs::Packs;
pub use pickup::{ChestPickup, PickupStep};
pub use salvage::Tally;
use salvage::{Batch, Salvager};
use scrolls::Scrolls;
pub use settings::{LootFrom, RynthSettings, KEYS};

/// How many cut-short walks to one corpse are sent again before it counts as a blocked way.
const CUT_SHORT_MAX: u32 = 5;
/// How long after a kill its corpse is waited for, and with Boost Loot.
const GRACE: Duration = Duration::from_secs(2);
const BOOST_GRACE: Duration = Duration::from_secs(4);
/// How long going to peace is waited for before the corpse is opened regardless.
const PEACE_WAIT: Duration = Duration::from_millis(2500);
/// A container that opens this long after it was asked for was opened by the player.
const OPEN_LATE: Duration = Duration::from_secs(60);
/// How long the character takes to stand up once a pickup is answered. In simulated hunts every
/// use sent sooner came back too busy, and none after it.
const PICKUP_RETURN: Duration = Duration::from_millis(950);
/// A gap longer than this between two turns is time spent on something else.
const TURN_GAP: Duration = Duration::from_millis(500);
/// How many refusals to open a corpse give it up.
const OPEN_REFUSALS: u32 = 3;
/// The client's word for what lies by a known trap, with Traverse Known Traps off.
const BY_A_TRAP: &str = "it is near a trap";
/// How many lines of what was left the row shows.
const ROW_LINES: usize = 3;
/// How long a key use is waited for: the server walks to the chest first.
const KEY_TIMEOUT: Duration = Duration::from_secs(12);

/// What one of the other looting jobs sends.
#[derive(Debug, Clone)]
enum Extra {
    Chest(KeyStep),
    /// A step of Loot Nearby Chests.
    Nearby(NearbyStep),
    Named(u32),
    GroundLook,
    GroundTake,
    Drain {
        stone: u32,
        item: u32,
    },
    Unbox(u32),
    /// An appraisal before salvage by command.
    Look(u32),
}

/// One send of one of those jobs.
#[derive(Debug, Clone)]
struct Job {
    command: Command,
    kind: ActionKind,
    domain: AutoDomain,
    what: String,
    extra: Extra,
}

/// What a pickup is for.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Kind {
    Keep,
    /// Taken by a Sell rule, to be marked Junk.
    Sell,
    Salvage,
    /// A scroll taken to learn its spell.
    Learn(u32),
    /// Taken by a Read rule.
    Read,
    /// Taken by a Keep # rule.
    Count(String),
    /// Taken by a Keep # per day rule: its key and the units, counted once it lands.
    PerDay(String, u32),
    /// Off the character's own corpse.
    Recover,
    /// Taken only to be drained into a mana stone.
    Tap,
}

impl Kind {
    /// The rule's action as RynthAi's lines name it: `Looted [Keep] Pyreal`.
    fn label(&self) -> &'static str {
        match self {
            Self::Keep | Self::Sell | Self::Recover => "Keep",
            Self::Salvage => "Salvage",
            Self::Learn(_) | Self::Read => "Read",
            Self::Count(_) | Self::PerDay(..) => "KeepUpTo",
            Self::Tap => "ManaTap",
        }
    }
}

/// A pickup under way.
#[derive(Debug, Clone)]
struct Taking {
    item: u32,
    from: u32,
    name: String,
    spell: Option<u32>,
    kind: Kind,
    /// The pack asked for, when it is not joining a stack.
    pack: Option<u32>,
    /// When the server answered: the item is then waited for to leave the corpse.
    done_at: Option<Duration>,
}

/// An item of the claimed corpse not decided yet.
#[derive(Debug, Clone, Copy)]
struct Waiting {
    since: Duration,
    asked: Option<Duration>,
}

/// The corpse in hand.
#[derive(Debug, Clone)]
struct Claim {
    id: u32,
    name: String,
    /// Time spent on it: a fight's turn does not count.
    spent: Duration,
    last_turn: Option<Duration>,
    walks: u32,
    /// Walks to it cut short, each sent again.
    cut_short: u32,
    /// A walk to it went out, whether or not it was cut short.
    walked: bool,
    peace_at: Option<Duration>,
    used_at: Option<Duration>,
    refusals: u32,
    opened: bool,
    /// It shut again after opening.
    shut: bool,
    opened_at: Duration,
    /// When it first opened.
    first_opened: Option<Duration>,
    listed_at: Option<Duration>,
    /// Items decided.
    processed: BTreeSet<u32>,
    waiting: BTreeMap<u32, Waiting>,
    taking: Option<Taking>,
    /// Failed tries and too-busy sends, by item.
    tries: BTreeMap<u32, (u32, u32)>,
    /// Items and the packs that did not take them.
    packs_tried: BTreeSet<(u32, u32)>,
    taken: u32,
    /// The items it was decided to take, by id, with their names.
    wanted: BTreeMap<u32, String>,
    /// Something wanted was left on it, with a word of its own.
    crowded: bool,
    /// Items left because their Keep # rule is at its count.
    enough: u32,
}

impl Claim {
    fn new(id: u32, name: String) -> Self {
        Self {
            id,
            name,
            spent: Duration::ZERO,
            last_turn: None,
            walks: 0,
            cut_short: 0,
            walked: false,
            peace_at: None,
            used_at: None,
            refusals: 0,
            opened: false,
            shut: false,
            opened_at: Duration::ZERO,
            first_opened: None,
            listed_at: None,
            processed: BTreeSet::new(),
            waiting: BTreeMap::new(),
            taking: None,
            tries: BTreeMap::new(),
            packs_tried: BTreeSet::new(),
            taken: 0,
            wanted: BTreeMap::new(),
            crowded: false,
            enough: 0,
        }
    }
}

/// The action out.
#[derive(Debug, Clone)]
enum Sent {
    Walk,
    Peace,
    Open,
    /// A corpse's items asked about at once.
    Appraise(Vec<u32>),
    Take,
    /// A jump before a pickup (Jump When Looting).
    Jump,
    Salvage(Batch),
    /// The salvaging tool used to open the salvage panel (Salvage Without The Panel off).
    OpenPanel,
    Read(u32),
    Extra(Extra),
}

/// What a jump before a pickup goes by this tick.
#[derive(Debug, Clone, Copy, Default)]
struct JumpFacts {
    airborne: bool,
    fight: bool,
    /// Stamina, and health now and at most.
    vitals: Option<(u32, (u32, u32))>,
}

/// How long after a corpse first opened one that shut gets its time afresh.
const REOPEN_BUDGET: Duration = Duration::from_secs(120);
/// A jump costs stamina: it is made only with more than this.
const JUMP_STAMINA: u32 = 5;
/// No jump while health is under this share of its most, so a heal is never held for one.
const JUMP_HEALTH: f32 = 0.8;

/// What the window shows of the chest looter.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChestSeen {
    pub chest: Option<String>,
    pub key: Option<String>,
    pub running: bool,
    /// What was picked and how the run stands, in words.
    pub line: String,
    /// Lines for the chat, which whoever shows them takes.
    pub said: Vec<String>,
    /// The open chest being looted, the chest looter's or any other.
    pub looting: Option<u32>,
}

/// The chest looter's state, which the window reads while the engine holds the looter.
pub type ChestShown = std::sync::Arc<std::sync::Mutex<ChestSeen>>;

/// What is told of salvaging: how it stands, and what a command asked for came to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SalvageSeen {
    pub tally: Tally,
    /// A request is out.
    pub busy: bool,
    /// The packs are being looked over for a command.
    pub looking: bool,
    /// There is no salvaging tool in the packs.
    pub no_tool: bool,
    /// Lines for the chat, which whoever shows them takes.
    pub said: Vec<String>,
}

impl SalvageSeen {
    /// How salvaging stands, in words (RynthAi's `/ra salvstate`).
    #[must_use]
    pub fn lines(&self) -> Vec<String> {
        let t = &self.tally;
        let mut lines = vec![
            if self.busy {
                "A salvage request is out.".to_owned()
            } else if self.looking {
                "Your packs are being looked over for salvage.".to_owned()
            } else {
                "Salvage is idle.".to_owned()
            },
            format!("Items queued {}. Items watched {}.", t.queued, t.watched),
            format!(
                "This session. Items salvaged {}, requests {}, items kept back {}.",
                t.salvaged, t.requests, t.kept
            ),
            format!(
                "Bag combines {}, bags taken in {}, combines failed {}.",
                t.combines, t.merged, t.failed
            ),
        ];
        if self.no_tool {
            lines.push("There is no salvaging tool in your pack.".to_owned());
        }
        lines
    }
}

/// Salvaging's state, read while the engine holds the looter.
pub type SalvageShown = std::sync::Arc<std::sync::Mutex<SalvageSeen>>;

/// The Rynth looter.
#[derive(Debug, Default)]
pub struct RynthLoot {
    pub settings: RynthSettings,
    claim: Option<Claim>,
    sent: Option<Sent>,
    /// Corpses finished, and when.
    done: BTreeMap<u32, Duration>,
    /// Corpses set aside, until when.
    cooling: BTreeMap<u32, Duration>,
    abandons: BTreeMap<u32, u32>,
    rare_retries: BTreeMap<u32, u32>,
    own_rounds: BTreeMap<u32, u32>,
    /// Fellows whose kills the server would not let the character loot, and when it said so.
    unshared: BTreeMap<String, Duration>,
    /// Corpses appraised: how often, and when last.
    descriptions: BTreeMap<u32, (u32, Duration)>,
    /// The corpse or chest the looter opened and is done with, shut unless another is next.
    to_close: Option<u32>,
    /// The open chest already looted, until it shuts.
    chest_done: Option<u32>,
    /// Items left for good, by id, and why.
    left: BTreeMap<u32, String>,
    /// Spells whose scroll was just taken.
    learning: BTreeMap<u32, Duration>,
    /// Items just taken by a Keep # rule, until they are judged in the pack.
    counted: BTreeMap<u32, String>,
    refused_packs: BTreeMap<u32, Duration>,
    /// The item each pack last refused, and when: only a second item's refusal is the pack's.
    pack_strikes: BTreeMap<u32, (u32, Duration)>,
    salvager: Salvager,
    salvage_shown: SalvageShown,
    /// Keep # per day's pickups, shared with the host that keeps their file, and the time of day
    /// in milliseconds since 1970 UTC at the last look.
    per_day: per_day::PerDayShared,
    wall_ms: u64,
    /// The pickups to be marked Junk, shared with the host.
    sell_marks: sell_marks::SellMarksShared,
    /// The Chat Messages lines since the controller last asked.
    routine: Vec<(crate::activity::Routine, String)>,
    /// A look over the packs for salvage by command.
    look: Option<Look>,
    scrolls: Scrolls,
    /// When peace was last asked for to read a scroll.
    reading_peace: Option<Duration>,
    /// Opens that came to nothing one after another, and the pause that brings.
    wedged: u32,
    halt_until: Duration,
    numbers: BTreeMap<u32, u32>,
    next_number: u32,
    /// The spots a floor hurt the character at this session.
    hurt: Vec<Place>,
    attacks: Attacks,
    killed_at: Option<Duration>,
    /// No looting until then: the policy or the client refused.
    hold: Option<Duration>,
    /// No side jobs until then: one was refused, and looting goes on.
    side_hold: Option<Duration>,
    /// The salvage panel was opened for salvaging and is not known to have closed.
    panel_open: bool,
    /// The salvage panel did not open: the next batch goes to the server without it.
    panel_failed: bool,
    boosting: bool,
    /// Boost Loot puts corpses ahead of a fight engaged, as the last ask saw (RynthAi's
    /// BoostLootFirst).
    first: bool,
    /// An open chest is to be looted, as the last ask saw (RynthAi's OpenChestWaiting).
    chest_waiting: bool,
    notes: Vec<String>,
    said: BTreeSet<String>,
    recent: VecDeque<String>,
    /// What the pack filling up left behind, while it is full.
    full: Option<String>,
    chest_keys: ChestKeys,
    /// The chest looter's own lines, always in the chat (`IChestKeyEnv.Say`).
    chest_notes: Vec<String>,
    /// Loot Nearby Chests.
    nearby: Nearby,
    /// Jump When Looting: what the jump goes by this tick, the item a jump was made for, and a
    /// corpse whose pickups go without one.
    jump_facts: JumpFacts,
    jumped_for: Option<u32>,
    no_jump: Option<u32>,
    chest_shown: ChestShown,
    by_name: ByName,
    ground: Ground,
    mana: Mana,
    aetheria: Aetheria,
    packs: Packs,
    /// RynthSort's Auto-sort has the packs, so Auto Cram leaves them to it.
    cram_aside: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// The work out with Auto-Loot off is a pack move of Auto Cram or Auto Stack.
    packs_off: bool,
    /// The action out was sent with the run paused or Auto-Loot off.
    sent_off: bool,
    /// When the last action was asked for.
    sent_at: Duration,
    /// What the chest looter took with Auto-Loot off is still to be salvaged.
    off_salvage: bool,
    /// The run was going at the last look with Auto-Loot off, so the packs are read for Auto Cram
    /// and Auto Stack.
    run_going: bool,
    /// The time of the last turn, for what is asked between turns.
    now: Duration,
    report: Report,
    /// Looting only to take, for Pickup with macro off: nothing is salvaged.
    take_only: bool,
    /// The containers the looter asked to open and never yet saw open, and when it last did.
    asked_open: BTreeMap<u32, Duration>,
    /// The container open at the last look, and whether the looter opened it or took it over.
    open_seen: Option<(u32, bool)>,
    /// When the character stands again after the last pickup (`LastPickupSettling`).
    standing_at: Duration,
}

impl RynthLoot {
    #[must_use]
    pub fn new(settings: RynthSettings) -> Self {
        Self {
            settings,
            ..Self::default()
        }
    }

    /// With the Items list's mana stones and charges, which `rynth_stone_names` changes later.
    #[must_use]
    pub fn with_stone_names(mut self, names: Vec<String>) -> Self {
        self.mana.named = names;
        self
    }

    /// The chest looter's state, kept up to date.
    #[must_use]
    pub fn chest_shown(&self) -> ChestShown {
        self.chest_shown.clone()
    }

    /// Keep # per day's pickups, which the host loads and saves.
    #[must_use]
    pub fn per_day_shared(&self) -> per_day::PerDayShared {
        self.per_day.clone()
    }

    /// The pickups to be marked Junk, which the host hands to the interface.
    #[must_use]
    pub fn sell_marks_shared(&self) -> sell_marks::SellMarksShared {
        self.sell_marks.clone()
    }

    /// Set while RynthSort's Auto-sort has the packs.
    #[must_use]
    pub fn cram_aside(&self) -> std::sync::Arc<std::sync::atomic::AtomicBool> {
        self.cram_aside.clone()
    }

    /// Salvaging's state, kept up to date.
    #[must_use]
    pub fn salvage_shown(&self) -> SalvageShown {
        self.salvage_shown.clone()
    }

    fn show_salvage(&self, inv: Option<&Inventory>) {
        if let Ok(mut shown) = self.salvage_shown.lock() {
            shown.tally = self.salvager.tally();
            shown.busy = matches!(self.sent, Some(Sent::Salvage(_) | Sent::OpenPanel));
            shown.looking = self.look.is_some();
            if let Some(inv) = inv {
                shown.no_tool = inv.salvage_tool.is_none();
            }
        }
    }

    fn show_chest(&self) {
        if let Ok(mut shown) = self.chest_shown.lock() {
            let said = std::mem::take(&mut shown.said);
            *shown = ChestSeen {
                said,
                looting: shown.looting,
                ..self.chest_keys.seen()
            };
        }
    }

    fn none_looting(&self) {
        if let Ok(mut shown) = self.chest_shown.lock() {
            shown.looting = None;
        }
    }

    /// Say which open chest is being looted, so the host keeps it from closing on its range.
    fn show_looting(&self, inv: &Inventory, run_going: bool) {
        let goes = run_going || self.chest_keys.running();
        let chest = self.claim.as_ref().map(|c| c.id).filter(|id| {
            goes && inv
                .containers
                .iter()
                .any(|c| c.id == *id && c.open && c.source == Source::Chest)
        });
        if let Ok(mut shown) = self.chest_shown.lock() {
            shown.looting = chest;
        }
    }

    /// Items left for good, by id, and why.
    #[must_use]
    pub fn left(&self) -> &BTreeMap<u32, String> {
        &self.left
    }

    /// An action stopped, or dropped, before its answer: the same step may go again.
    fn put_back(&mut self, sent: &Sent, now: Duration) {
        match sent {
            Sent::Salvage(batch) => self.salvager.stopped(batch, now),
            Sent::Read(id) => self.scrolls.stopped(*id),
            Sent::Extra(Extra::Chest(_)) => self.chest_keys.stopped(),
            Sent::Extra(Extra::Nearby(_)) => self.nearby.stopped(),
            Sent::Extra(Extra::Drain { .. }) => self.mana.stop(),
            Sent::Extra(Extra::Unbox(_)) => self.aetheria.stop(),
            Sent::Extra(Extra::Look(id)) => self.look_stopped(*id),
            _ => {}
        }
        // A pickup stopped is looked at again: it may have gone through.
        if let Some(claim) = self.claim.as_mut() {
            claim.last_turn = None;
            if matches!(sent, Sent::Walk) {
                claim.walks = claim.walks.saturating_sub(1);
            }
            if matches!(sent, Sent::Peace) {
                claim.peace_at = None;
            }
            // They may never have gone, so they are asked for afresh.
            if let Sent::Appraise(ids) = sent {
                for id in ids {
                    if let Some(w) = claim.waiting.get_mut(id) {
                        w.asked = None;
                    }
                }
            }
        }
    }

    /// A command that is no setting: picking and running the chest looter, and the passes done
    /// by hand. `None` when `key` is none of them.
    fn command(&mut self, key: &str, value: &str) -> Option<Result<(), String>> {
        let picked = || {
            value
                .split_once(' ')
                .and_then(|(id, name)| Some((id.parse::<u32>().ok()?, name)))
                .ok_or_else(|| format!("{key} takes an object's number and name."))
        };
        let done = match key {
            "rynth_chest" => picked().and_then(|(id, n)| self.chest_keys.pick_chest(id, n)),
            "rynth_key" => picked().and_then(|(id, n)| self.chest_keys.pick_key(id, n)),
            "rynth_chest_run" => match value {
                "start" => {
                    self.chest_done = None;
                    self.chest_keys.start()
                }
                "stop" => {
                    self.chest_keys
                        .finish("you stopped it", &mut self.chest_notes);
                    Ok(())
                }
                _ => Err(format!("{key} takes start or stop.")),
            },
            "rynth_salvage_now" => self.look_command(value),
            "rynth_stone_names" => {
                self.mana.named = value
                    .lines()
                    .map(str::trim)
                    .filter(|n| !n.is_empty())
                    .map(str::to_owned)
                    .collect();
                Ok(())
            }
            "rynth_unbox_now" => {
                self.aetheria.unbox_now();
                Ok(())
            }
            "rynth_cram_now" => {
                self.packs.cram_now();
                Ok(())
            }
            "rynth_stack_now" => {
                self.packs.stack_now();
                Ok(())
            }
            _ => return None,
        };
        self.show_chest();
        Some(done)
    }

    /// The jobs done with nothing else to do, between fights: a fight is a monster within
    /// Auto-Combat's Monster Range or one engaged (RynthAi's FightIsOn, RynthAiPlugin.Chores.cs).
    fn chore(&self, inv: &Inventory, view: &View<'_>) -> Option<Job> {
        if view.world.threat.fight_is_on() || self.side_held(view.now) {
            return None;
        }
        self.look_job(inv, view.now)
            .or_else(|| self.drain_job(inv, view.now))
            .or_else(|| self.unbox_job(inv, view.now))
    }

    fn send_job<C: From<Command>>(&mut self, job: Job, now: Duration) -> Step<C> {
        match &job.extra {
            Extra::Chest(step) => self.chest_keys.step_sent(*step, now),
            Extra::Nearby(step) => self.nearby.step_sent(*step, now),
            Extra::Named(id) => self.by_name.used(*id, now),
            Extra::Drain { stone, item } => self.drain_sent(*stone, *item, now),
            Extra::Unbox(target) => self.unbox_sent(*target, now),
            Extra::Look(id) => self.look_sent(*id, now),
            Extra::GroundLook | Extra::GroundTake => {}
        }
        let key = matches!(
            job.extra,
            Extra::Chest(KeyStep::Key) | Extra::Nearby(NearbyStep::Key | NearbyStep::Pick)
        );
        let step: Step<C> = self.act(
            Sent::Extra(job.extra),
            job.kind,
            job.domain,
            job.command,
            job.what,
        );
        match step {
            Step::Act(a) if key => Step::Act(a.with_timeout(KEY_TIMEOUT)),
            other => other,
        }
    }

    fn extra_answered(&mut self, extra: &Extra, failed: Option<&str>, now: Duration) {
        match extra {
            Extra::Chest(_) => self.chest_keys.answered(failed, now),
            Extra::Nearby(_) => self.nearby.answered(failed, now),
            Extra::GroundTake => {
                if let Some(why) = failed.filter(|w| !w.is_empty() && !too_busy(w)) {
                    self.ground_refused(why, now);
                }
            }
            Extra::Unbox(_) => self.aetheria.answered(failed, now),
            // Seen to land, or not, by what the world shows.
            Extra::Named(_) | Extra::GroundLook | Extra::Drain { .. } | Extra::Look(_) => {}
        }
    }

    fn inventory<'a>(view: &View<'a>) -> Option<&'a Arc<Inventory>> {
        view.world.inventory.as_ref()
    }

    fn number(&mut self, id: u32) -> u32 {
        let next = &mut self.next_number;
        *self.numbers.entry(id).or_insert_with(|| {
            *next += 1;
            *next
        })
    }

    /// The pickup of `t` is sent: one by a Sell rule is noted for its Junk mark.
    fn note_sell_mark(&self, inv: &Inventory, t: &Thing, onto: Option<u32>, now: Duration) {
        if let Ok(mut marks) = self.sell_marks.lock() {
            marks.sent(t, onto.and_then(|id| inv.items.get(&id)), now);
        }
    }

    fn forget_sell_mark(&self, id: u32) {
        if let Ok(mut marks) = self.sell_marks.lock() {
            marks.forget(id);
        }
    }

    fn say_once(&mut self, line: String) {
        if self.said.insert(line.clone()) {
            self.notes.push(line);
        }
    }

    fn leave(&mut self, thing: &Thing, container: &str, because: &str) {
        self.salvager.forget_unarrived(thing.id);
        self.forget_sell_mark(thing.id);
        self.left.insert(thing.id, because.to_owned());
        if let Some(claim) = self.claim.as_mut() {
            claim.crowded = true;
        }
        let line = format!(
            "Left the {} in the {container} because {because}.",
            thing.name
        );
        self.notes.push(line.clone());
        self.recent.push_back(line);
        while self.recent.len() > ROW_LINES {
            self.recent.pop_front();
        }
    }

    /// Whether a corpse may be opened now: no fight, or a fight with no reachable monster close,
    /// or Boost Loot with no fight engaged. Never while the player casts by hand.
    fn may_open(&self, view: &View<'_>) -> bool {
        if Self::player_casting(view) {
            return false;
        }
        !view.world.fight.on()
            || (view.world.threat.clear() && !self.attacks.attacked(view))
            || self.recovering(view)
            || (self.settings.boost && (!view.world.threat.engaged() || self.first_now(view)))
    }

    /// Whether blows at the character hold the looting.
    fn held_by_blows(&self, view: &View<'_>) -> bool {
        self.attacks.attacked(view) && !self.first_now(view) && !self.recovering(view)
    }

    /// The character's own corpse is next and Auto-Combat runs but fights nothing: what strikes
    /// the character is passed over, or the weapon to fight it with lies in the corpse.
    fn recovering(&self, view: &View<'_>) -> bool {
        let threat = &view.world.threat;
        threat.combat_on
            && !threat.locked
            && Self::inventory(view).is_some_and(|inv| match &self.claim {
                Some(k) => inv
                    .containers
                    .iter()
                    .any(|c| c.id == k.id && self.own_death(c)),
                None => self
                    .claimable(inv, view.now)
                    .is_some_and(|c| self.own_death(c)),
            })
    }

    /// The player cast a spell lately: a stance change or an open would fail the next.
    fn player_casting(view: &View<'_>) -> bool {
        view.world.character.as_ref().is_some_and(|c| c.cast_lately)
    }

    /// The client is finishing an action: a stance change now would fail a cast.
    fn char_busy(view: &View<'_>) -> bool {
        view.world.character.as_ref().is_some_and(|c| c.busy)
    }

    /// A container is open that the looter neither claimed nor opened: the player's. Opening
    /// another would shut it.
    fn players_open(&self, inv: &Inventory) -> bool {
        inv.open.is_some_and(|o| {
            self.open_seen != Some((o, true)) && self.claim.as_ref().is_none_or(|c| c.id != o)
        })
    }

    /// Note whose the open container is. One the looter opened stays the looter's until it shuts,
    /// also while the next is asked for.
    fn note_open(&mut self, inv: &Inventory, now: Duration) {
        if let Some((seen, _)) = self.open_seen.filter(|(id, _)| inv.open != Some(*id)) {
            self.asked_open.remove(&seen);
        }
        self.asked_open
            .retain(|_, at| now.saturating_sub(*at) < OPEN_LATE);
        self.open_seen = inv.open.map(|o| {
            let ours = self.open_seen == Some((o, true))
                || self.asked_open.contains_key(&o)
                || self.claim.as_ref().is_some_and(|c| c.id == o);
            (o, ours)
        });
    }

    /// An open chest is to be looted: the one claimed, or the next to claim (OpenChestWaiting).
    fn open_chest_waiting(&self, inv: &Inventory, now: Duration) -> bool {
        let open_chest = |id: u32| {
            inv.containers
                .iter()
                .any(|c| c.id == id && c.open && c.source == Source::Chest)
        };
        match &self.claim {
            Some(claim) => open_chest(claim.id),
            None => self
                .claimable(inv, now)
                .is_some_and(|c| c.open && c.source == Source::Chest),
        }
    }

    /// Boost Loot's corpses first (RynthAiPlugin.BoostLootFirst): Boost Loot can run
    /// (BoostLootCanRun, rare corpses only off and the pack not blocking) and health is at or over
    /// Heal At, or not known. A monster close or fought then waits for the corpses. Under Heal At
    /// a monster on the character is fought as before.
    fn first_now(&self, view: &View<'_>) -> bool {
        self.settings.boost
            && !self.settings.only_rare_corpses
            && Self::inventory(view).is_none_or(|inv| !self.blocked_by_pack(inv))
            && !crate::fight::under_heal_at(view.world)
    }

    /// Whether the corpse of a kill just made may still be on its way.
    fn grace(&self, inv: &Inventory, now: Duration) -> bool {
        let wait = if self.settings.boost {
            BOOST_GRACE
        } else {
            GRACE
        };
        self.killed_at.is_some_and(|t| now.saturating_sub(t) < wait)
            && !self.settings.only_rare_corpses
            && !self.settings.rares_mode
            && !self.blocked_by_pack(inv)
    }

    fn act<C: From<Command>>(
        &mut self,
        sent: Sent,
        kind: ActionKind,
        domain: AutoDomain,
        c: Command,
        what: String,
    ) -> Step<C> {
        self.sent = Some(sent);
        self.sent_at = self.now;
        let timeout = match c {
            Command::Use(_) => USE_TIMEOUT,
            Command::Walk { .. } => WALK_TIMEOUT,
            _ => kind.default_timeout(),
        };
        Step::Act(Action::command(kind, Some(domain), C::from(c), what).with_timeout(timeout))
    }

    /// Send the looted items due for salvage, if any can go now.
    fn salvage_step<C: From<Command>>(
        &mut self,
        inv: &Inventory,
        now: Duration,
    ) -> Option<Step<C>> {
        if !inv.ready || inv.busy {
            return None;
        }
        let batch = self.salvager.batch(
            inv,
            now,
            self.settings.combine_during_salvage,
            self.settings.salvage_main_only,
            !self.settings.salvage_without_panel && !self.panel_failed,
            &mut self.notes,
        )?;
        Some(self.salvage(batch, now))
    }

    fn salvage<C: From<Command>>(&mut self, batch: Batch, now: Duration) -> Step<C> {
        let what = match &batch {
            Batch::Items { items, .. } if items.len() == 1 => "salvaging 1 item".to_owned(),
            Batch::Items { items, .. } => format!("salvaging {} items", items.len()),
            Batch::Bags(bags) => format!("combining {} salvage bags", bags.len()),
        };
        // Salvage Without The Panel off: the tool opens the panel first, as a player's double click
        // does, and the batch is salvaged from it. The server is sent the same request either way.
        let panel = !self.settings.salvage_without_panel && !self.panel_failed;
        if panel && !self.panel_open {
            return self.act(
                Sent::OpenPanel,
                ActionKind::Use,
                AutoDomain::Craft,
                Command::OpenSalvagePanel,
                "opening the salvage panel".to_owned(),
            );
        }
        self.panel_failed = false;
        self.salvager.sent(&batch, now);
        let command = if panel {
            Command::SalvageInPanel(batch.ids())
        } else {
            Command::Salvage(batch.ids())
        };
        self.act(
            Sent::Salvage(batch),
            ActionKind::Use,
            AutoDomain::Craft,
            command,
            what,
        )
    }

    /// Shut what the looter opened and is done with, so that others may open it. With another corpse
    /// next it is left: the server shuts it as that one opens.
    fn close_done<C: From<Command>>(
        &mut self,
        inv: &Inventory,
        view: &View<'_>,
    ) -> Option<Action<C>> {
        let id = self.to_close?;
        if inv.open != Some(id) {
            self.to_close = None;
            return None;
        }
        if self.claim.is_some()
            || self.sent.is_some()
            || inv.busy
            || view.now < self.standing_at
            || view.world.fight.on()
            || self.claimable(inv, view.now).is_some()
        {
            return None;
        }
        self.to_close = None;
        let what = "closing the looted container".to_owned();
        let close = C::from(Command::CloseContainer(id));
        Some(Action::command(ActionKind::Use, Some(AutoDomain::Loot), close, what).routine())
    }

    fn side_held(&self, now: Duration) -> bool {
        self.side_hold.is_some_and(|t| now < t)
    }

    fn salvage_due(&self, inv: &Inventory, now: Duration) -> bool {
        !self.side_held(now) && inv.salvage_tool.is_some() && self.salvager.items_due(now)
    }

    fn bags_due(&self, inv: &Inventory, now: Duration) -> Option<Vec<u32>> {
        if !self.settings.combine_salvage || self.side_held(now) {
            return None;
        }
        self.salvager.bags(inv, now)
    }

    /// Count the time spent on the claimed corpse.
    fn tick_claim(&mut self, now: Duration) {
        if let Some(claim) = self.claim.as_mut() {
            if let Some(last) = claim.last_turn {
                let gap = now.saturating_sub(last);
                if gap <= TURN_GAP {
                    claim.spent += gap;
                }
            }
            claim.last_turn = Some(now);
        }
    }

    /// One step with the claimed corpse: walking to it, opening it, looting it.
    fn claim_step<C: From<Command>>(&mut self, inv: &Inventory, view: &View<'_>) -> Step<C> {
        let now = view.now;
        let Some((id, spent)) = self.claim.as_ref().map(|c| (c.id, c.spent)) else {
            return Step::Working;
        };
        let Some(c) = inv.containers.iter().find(|c| c.id == id) else {
            return Step::Working;
        };
        if spent >= self.time_for(c) {
            self.abandon(inv, "it took too long", now);
            return Step::Working;
        }
        if c.open {
            return self.loot_open(inv, c, now);
        }
        let may_open = self.may_open(view) && !self.players_open(inv);
        let Some(claim) = self.claim.as_mut() else {
            return Step::Working;
        };
        if claim.opened && !claim.shut {
            claim.shut = true;
            claim.used_at = None;
            claim.taking = None;
            // Opened again, it gets its time afresh (RestartCorpseClockAfterClose).
            if claim
                .first_opened
                .is_some_and(|t| now.saturating_sub(t) < REOPEN_BUDGET)
            {
                claim.spent = Duration::ZERO;
            }
        }
        if !may_open {
            return Step::Working;
        }
        let at = format!("{} ({:.0} m)", claim.name, c.distance.max(0.0));
        if claim.walks < MOST_WALKS && self.settings.walk_to_corpse_min {
            if let Some(leg) = walk_leg(c, self.settings.range_min(), &self.hurt) {
                claim.walks += 1;
                claim.walked = true;
                let what = format!("walking to the {at}");
                return self.act(
                    Sent::Walk,
                    ActionKind::Move,
                    AutoDomain::Nav,
                    Command::Walk {
                        to: leg.to,
                        within: leg.within,
                        // Where the character goes down is its route's to say, not a corpse's.
                        drops: false,
                    },
                    what,
                );
            }
        }
        if in_hurt(&self.hurt, c) {
            let name = claim.name.clone();
            self.claim = None;
            self.done.insert(id, now);
            self.notes.push(format!(
                "The {name} lies where a floor hurt you, so it was left."
            ));
            return Step::Working;
        }
        let in_stance = view
            .world
            .character
            .as_ref()
            .is_some_and(|ch| ch.stance != Stance::Peace);
        if self.settings.peace_before_open && in_stance && !view.world.threat.engaged() {
            match claim.peace_at {
                None if Self::char_busy(view) => return Step::Working,
                None => {
                    claim.peace_at = Some(now);
                    return self.act(
                        Sent::Peace,
                        ActionKind::Mode,
                        AutoDomain::Loot,
                        Command::Fight(false),
                        format!("going to peace to open the {at}"),
                    );
                }
                Some(t) if now.saturating_sub(t) < PEACE_WAIT => return Step::Working,
                Some(_) => {}
            }
        }
        if claim
            .used_at
            .is_some_and(|t| now.saturating_sub(t) < self.settings.open_retry)
        {
            return Step::Working;
        }
        // The server refuses a use while the character still gets up from a pickup.
        if now < self.standing_at {
            return Step::Working;
        }
        self.asked_open.insert(id, now);
        self.act(
            Sent::Open,
            ActionKind::Use,
            AutoDomain::Loot,
            Command::Use(id),
            format!("opening the {at}"),
        )
    }

    fn update_report(&mut self, inv: Option<&Inventory>) {
        self.show_chest();
        self.show_salvage(inv);
        let profile = inv.and_then(|i| i.profile.clone());
        let mut settings = match &profile {
            Some(p) => format!("RynthAi's looter with {p}."),
            None => "RynthAi's looter with no loot profile.".to_owned(),
        };
        settings.push_str(match self.settings.loot_from {
            LootFrom::MyKills => " My kills.",
            LootFrom::Fellowship => " Fellowship kills.",
            LootFrom::AllCorpses => " All corpses.",
        });
        if self.settings.only_rare_corpses {
            settings.push_str(" Rare corpses only.");
        }
        if self.settings.rares_mode {
            settings.push_str(" Rares and needed mana stones only.");
        }
        let blocked = inv.is_some_and(|i| self.blocked_by_pack(i));
        if !blocked {
            self.full = None;
        }
        let doing = match (&self.claim, &self.sent) {
            (_, Some(Sent::Salvage(Batch::Bags(_)))) => "Combining salvage bags.".to_owned(),
            (_, Some(Sent::Salvage(_))) => "Salvaging.".to_owned(),
            (_, Some(Sent::OpenPanel)) => "Opening the salvage panel.".to_owned(),
            (_, Some(Sent::Read(_))) => "Reading a scroll.".to_owned(),
            (Some(c), _) if c.opened => format!("Looting the {}.", c.name),
            (Some(c), _) => format!("Opening the {}.", c.name),
            (None, _) if blocked => self
                .full
                .clone()
                .unwrap_or_else(|| "Your pack is full, so corpses wait.".to_owned()),
            (None, _) => "Waiting for a kill.".to_owned(),
        };
        let mut notes = Vec::new();
        if let Some(e) = inv.and_then(|i| i.profile_error.clone()) {
            notes.push(e);
        }
        if self.salvager.waiting() > 0 && inv.is_some_and(|i| i.salvage_tool.is_none()) {
            notes.push(
                "Items to salvage are kept because there is no salvaging tool in the pack."
                    .to_owned(),
            );
        }
        if self.chest_keys.chest_id().is_some() || self.chest_keys.running() {
            notes.push(self.chest_keys.status());
        }
        if let Some(line) = self.nearby.status() {
            notes.push(line);
        }
        notes.extend(self.recent.iter().cloned());
        self.report = Report {
            settings: Some(settings),
            doing: Some(doing),
            warning: self.claim.is_none() && blocked,
            notes,
            ..Report::default()
        };
    }
}

impl<C: From<Command>> Activity<C> for RynthLoot {
    fn log_cat(&self) -> LogCat {
        LogCat::Looting
    }

    fn id(&self) -> &str {
        "auto-loot"
    }

    fn name(&self) -> &str {
        "Auto-Loot"
    }

    /// A corpse waiting behind a fight gets a turn after a while, with no monster close. An open
    /// chest gets it at once, since a chest shuts when the character walks off
    /// (RynthAiPlugin.ChestLoot.cs, IsOpenChestTurn).
    fn starves_after(&self) -> Option<Duration> {
        Some(if self.chest_waiting {
            Duration::ZERO
        } else {
            STARVE_AFTER
        })
    }

    /// Ahead of combat while Boost Loot has a corpse to loot and no fight is engaged.
    fn priority(&self) -> Priority {
        if self.boosting {
            Priority::Buffs
        } else {
            Priority::Loot
        }
    }

    fn class(&self) -> Priority {
        Priority::Loot
    }

    fn gives_way_to_heals(&self) -> bool {
        true
    }

    fn gives_way_to_fights(&self) -> bool {
        true
    }

    // Boost Loot's corpses first keeps the turn from any monster. Boost Loot otherwise keeps it
    // from all but a fight engaged (ActivityArbiter.Decide).
    fn fight_cuts_in(&self, threat: &crate::fight::Threat, starved: bool) -> bool {
        if self.first && self.boosting {
            false
        } else if self.boosting {
            threat.engaged()
        } else {
            threat.pressing() || !starved
        }
    }

    fn lets_go(&mut self, view: &View<'_>) -> bool {
        matches!(self.sent, Some(Sent::Walk | Sent::Open)) && self.held_by_blows(view)
    }

    fn feature(&self) -> Option<BotFeature> {
        Some(BotFeature::Loot)
    }

    // With Auto-Loot off, the drains the looter took go on, and so do Auto Cram and Auto Stack
    // while the run goes, as RynthAi's heartbeat moves things whenever the macro runs. A pass the
    // player asked for goes with the run paused or both off (`RunManual`), and so does the chest
    // looter, which has the packs tidied as it goes (`KeepsPacksWithoutMacro`).
    fn off_duty(&mut self, view: &View<'_>) -> Option<Action<C>> {
        self.run_going = view.world.run_going;
        self.now = view.now;
        self.packs.begin(view.now);
        let asked = self.packs.asked(view.now);
        if view.world.run_going || !asked {
            if let Some(job) = self.drain_while_off(view) {
                self.packs_off = false;
                return Some(Action::command(
                    job.kind,
                    Some(job.domain),
                    C::from(job.command),
                    job.what,
                ));
            }
        }
        let inv = Arc::clone(Self::inventory(view)?);
        if let Some(step) = self.chest_while_off(&inv, view) {
            return Some(step);
        }
        let goes = (view.world.run_going || self.chest_keys.running())
            && (self.settings.auto_stack || self.settings.auto_cram);
        if self.sent_off || (!goes && !asked) {
            return None;
        }
        let action = self.packs_aside(&inv, view)?;
        self.packs_off = true;
        Some(action)
    }

    fn asked_pending(&self) -> bool {
        self.packs.asked(self.now) || self.chest_keys.running() || self.off_salvage
    }

    fn off_duty_answered(&mut self, answer: &Answer, view: &View<'_>) {
        // A pack move is looked for in the packs, not in its answer.
        if std::mem::take(&mut self.packs_off) {
            return;
        }
        if std::mem::take(&mut self.sent_off) {
            let _ = Activity::<C>::answered(self, answer, view);
            return;
        }
        self.drain_off_answered(answer, view.now);
    }

    fn off_duty_wanted(&self) -> bool {
        self.drains_while_off()
            || (self.run_going && (self.settings.auto_stack || self.settings.auto_cram))
    }

    // Each corpse near is appraised beside the turn, as RynthAi asks for a corpse's ID as it
    // scans, then the best one claimed: a corpse lying about is not a stop on the way. Nothing
    // goes in the host's queue beside a fight's attacks. Auto Cram and Auto Stack go beside the
    // turn too, as RynthAi's heartbeat moves things while the route goes on.
    fn aside(&mut self, view: &View<'_>) -> Option<Action<C>> {
        let inv = Arc::clone(Self::inventory(view)?);
        let now = view.now;
        if let Some(close) = self.close_done(&inv, view) {
            return Some(close);
        }
        let described = (!view.world.fight.on() && now >= self.halt_until)
            .then(|| self.to_describe(&inv, now))
            .flatten()
            .map(|c| (c.id, c.name.clone()));
        let Some((id, name)) = described else {
            return self.packs_aside(&inv, view);
        };
        let asked = self.descriptions.get(&id).map_or(0, |(n, _)| *n);
        self.descriptions.insert(id, (asked + 1, now));
        Some(
            Action::command(
                ActionKind::Use,
                Some(AutoDomain::Loot),
                C::from(Command::Appraise(id)),
                format!("assessing the {name} to see whose kill it was"),
            )
            .routine(),
        )
    }

    fn see(&mut self, view: &View<'_>) {
        if let Some(w) = view.world.wall {
            self.wall_ms = w.unix_ms;
        }
        self.jump_facts = JumpFacts {
            airborne: view.world.airborne,
            fight: view.world.threat.engaged(),
            vitals: view
                .world
                .character
                .as_ref()
                .map(|c| (c.stamina.0, c.health)),
        };
        // A pause in the middle of an action is not the corpse's time.
        if !view.world.run_going && !self.chest_keys.running() {
            if let Some(last) = self.claim.as_mut().and_then(|c| c.last_turn.as_mut()) {
                *last = view.now;
            }
        }
        // A trap set off on the way to the corpse goes off again on every walk there.
        if let Some(hit) = view.world.hazard_hits.iter().find(|h| h.set_off()) {
            if self.claim.as_ref().is_some_and(|c| c.walked && !c.opened) {
                self.leave_trapped(&hit.what, view.now);
            }
        }
        if !view.world.hazard_hits.is_empty() {
            if let Some(here) = view.world.position {
                if !self.hurt.iter().any(|h| h.distance(&here) < 1.0) {
                    self.hurt.push(here);
                }
            }
        }
        self.attacks.note(view);
        if view
            .world
            .combat
            .iter()
            .any(|e| matches!(e, CombatEvent::Kill { .. }))
        {
            self.killed_at = Some(view.now);
        }
        self.now = view.now;
        for line in &view.world.loot_lines {
            self.aetheria.line(line);
            self.scrolls.line(line, view.now, &mut self.notes);
        }
        let Some(inv) = Self::inventory(view) else {
            return;
        };
        self.note_open(inv, view.now);
        for line in &view.world.loot_lines {
            self.mana.line(inv, line, view.now);
            self.hear_no_right(inv, line, view.now);
        }
        self.mana.tick(inv, view.now, &mut self.notes);
        self.aetheria.tick(inv, view.now, &mut self.notes);
        self.by_name.tick(inv, view.now);
        self.ground_tick(inv, view.now);
        self.chest_tick(inv, view);
        self.show_looting(inv, view.world.run_going);
        self.nearby_tick(inv, view);
        if self
            .chest_done
            .is_some_and(|id| !inv.containers.iter().any(|c| c.id == id && c.open))
        {
            self.chest_done = None;
        }
        self.counted
            .retain(|id, _| inv.items.get(id).is_none_or(|t| t.judged.is_none()));
        self.salvager.tick(inv, view.now, &mut self.notes);
        self.look_tick(inv, view.now);
        self.show_salvage(Some(inv));
        self.scrolls.tick(
            inv,
            view.now,
            self.settings.read_unknown_scrolls,
            &mut self.notes,
        );
    }

    // What the chest looter reads with Auto-Loot off.
    fn see_off(&mut self, view: &View<'_>) {
        if !self.chest_keys.running() && !self.off_salvage {
            self.none_looting();
            return;
        }
        if let Some(w) = view.world.wall {
            self.wall_ms = w.unix_ms;
        }
        self.now = view.now;
        let Some(inv) = Self::inventory(view) else {
            return;
        };
        self.note_open(inv, view.now);
        self.chest_tick(inv, view);
        self.show_looting(inv, view.world.run_going);
        if self
            .chest_done
            .is_some_and(|id| !inv.containers.iter().any(|c| c.id == id && c.open))
        {
            self.chest_done = None;
        }
        self.counted
            .retain(|id, _| inv.items.get(id).is_none_or(|t| t.judged.is_none()));
        self.salvager.tick(inv, view.now, &mut self.notes);
        self.show_salvage(Some(inv));
    }

    fn want(&mut self, view: &View<'_>) -> Option<Want> {
        let inv = Self::inventory(view).cloned();
        self.update_report(inv.as_deref());
        self.boosting = false;
        self.off_salvage = false;
        let inv = inv?;
        let now = view.now;
        self.first = self.first_now(view);
        self.chest_waiting = self.open_chest_waiting(&inv, now);
        if self.hold.is_some_and(|t| now < t) || self.held_by_blows(view) {
            return None;
        }
        let boost = self.settings.boost && (!view.world.threat.engaged() || self.first);
        if let Some(claim) = &self.claim {
            let shut = inv.containers.iter().any(|c| c.id == claim.id && !c.open);
            // An open not made yet waits, wanting nothing, while a fight or the player's own open
            // container holds it.
            if shut && self.sent.is_none() && (!self.may_open(view) || self.players_open(&inv)) {
                return None;
            }
            self.boosting = boost;
            return Some(Want::looting(format!("The {} is being looted.", claim.name)).begun());
        }
        if self.sent.is_some() {
            return Some(Want::because("A looting job is under way."));
        }
        if inv.busy {
            return None;
        }
        if self.chest_job(&inv, view).is_some() {
            return Some(Want::looting("The chest looter has its next step."));
        }
        let facts = self.nearby_facts(&inv, view);
        if self.nearby.has_work(&inv, &facts, now) {
            return Some(Want::looting("A chest is near."));
        }
        if now >= self.halt_until {
            if let Some(c) = self.claimable(&inv, now) {
                if c.open || (self.may_open(view) && !self.players_open(&inv)) {
                    self.boosting = boost;
                    return Some(Want::looting(format!("The {} is near.", c.name)));
                }
            }
        }
        if self.grace(&inv, now) {
            self.boosting = boost;
            return Some(Want::looting("A corpse may be on its way."));
        }
        if self.ground_waiting(&inv, now) {
            return Some(Want::looting("Something on the ground is wanted."));
        }
        if self.by_name_waiting(&inv, now) {
            return Some(Want::looting("Something on the name list is near."));
        }
        if self.salvage_due(&inv, now) {
            return Some(Want::because("Looted items are waiting for salvage."));
        }
        if self.bags_due(&inv, now).is_some() {
            return Some(Want::because("Salvage bags can be combined."));
        }
        if !view.world.fight.on() && self.scrolls.due(&inv, now).is_some() {
            return Some(Want::because("A scroll teaches a spell you can learn."));
        }
        self.chore(&inv, view)
            .map(|j| Want::because(format!("Next: {}.", j.what)))
    }

    fn next(&mut self, view: &View<'_>, _budget: &mut Budget<'_>) -> Step<C> {
        let Some(inv) = Self::inventory(view).cloned() else {
            return Step::Working;
        };
        let now = view.now;
        if self.sent_off {
            return Step::Working;
        }
        // The engine asks for a step only with nothing of ours in flight or held, so an action
        // still unanswered was dropped (held when a pause came, say): it goes again.
        if let Some(sent) = self.sent.take() {
            self.put_back(&sent, now);
        }
        self.check_claim(&inv, now);
        self.claim_run_chest(&inv);
        // A drain goes before the next item or corpse, and the corpse's time stands still for it.
        if let Some(job) = self.drain_holds(&inv, view.world.threat.fight_is_on(), now) {
            if let Some(claim) = self.claim.as_mut() {
                claim.last_turn = Some(now);
            }
            let step = match job {
                Some(job) if !inv.busy => self.send_job(job, now),
                _ => Step::Working,
            };
            self.update_report(Some(&inv));
            return step;
        }
        self.tick_claim(now);
        if self.claim.is_none() && !inv.busy {
            if let Some(job) = self.chest_job(&inv, view) {
                return self.send_job(job, now);
            }
            if let Some(job) = self.nearby_job(&inv, view) {
                return self.send_job(job, now);
            }
        }
        if self.claim.is_none() && now >= self.halt_until && !inv.busy {
            let may_open = self.may_open(view) && !self.players_open(&inv);
            if let Some(c) = self.claimable(&inv, now).filter(|c| c.open || may_open) {
                self.claim(c);
                self.tick_claim(now);
            }
        }
        let step = if self.claim.is_some() {
            self.claim_step(&inv, view)
        } else if inv.busy || self.awaiting_description(&inv, now) || self.grace(&inv, now) {
            Step::Working
        } else if let Some(job) = self.ground_job(&inv, now) {
            self.send_job(job, now)
        } else if self.ground_waiting(&inv, now) {
            Step::Working
        } else if let Some(job) = self.by_name_job(&inv, now) {
            self.send_job(job, now)
        } else if let Some(step) = self.salvage_step(&inv, now) {
            step
        } else if let Some(bags) = self.bags_due(&inv, now) {
            if inv.ready {
                self.salvage(Batch::Bags(bags), now)
            } else {
                Step::Working
            }
        } else if self.salvage_due(&inv, now) {
            Step::Working
        } else if let Some(t) = (!view.world.fight.on())
            .then(|| self.scrolls.due(&inv, now))
            .flatten()
        {
            let (id, name) = (t.id, t.name.clone());
            let in_stance = view
                .world
                .character
                .as_ref()
                .is_some_and(|ch| ch.stance != Stance::Peace);
            // A stance change waits for the player's cast, or it fails.
            let casting = Self::char_busy(view) || Self::player_casting(view);
            if !inv.ready || (in_stance && casting) {
                Step::Working
            } else if in_stance
                && self.settings.peace_before_open
                && self
                    .reading_peace
                    .is_none_or(|t| now.saturating_sub(t) >= PEACE_WAIT * 2)
            {
                self.reading_peace = Some(now);
                self.act(
                    Sent::Peace,
                    ActionKind::Mode,
                    AutoDomain::Loot,
                    Command::Fight(false),
                    format!("going to peace to read the {name}"),
                )
            } else {
                self.scrolls.reading(id, now);
                self.act(
                    Sent::Read(id),
                    ActionKind::Use,
                    AutoDomain::Loot,
                    Command::Use(id),
                    format!("reading the {name}"),
                )
            }
        } else if let Some(job) = self.chore(&inv, view) {
            self.send_job(job, now)
        } else if self.by_name_waiting(&inv, now) || self.nearby.running() {
            Step::Working
        } else {
            Step::Done("nothing is left to loot".into())
        };
        self.update_report(Some(&inv));
        step
    }

    fn answered(&mut self, answer: &Answer, view: &View<'_>) -> After {
        let now = view.now;
        let Some(sent) = self.sent.take() else {
            return After::More;
        };
        // A walk the server or the player cut short is no blocked way: it goes again, up to
        // CUT_SHORT_MAX times for a corpse.
        let cut_short =
            matches!((&sent, answer), (Sent::Walk, Answer::Failed(w)) if w == INTERRUPTED);
        let cut_again = cut_short
            && self.claim.as_mut().is_some_and(|c| {
                c.cut_short += 1;
                c.cut_short <= CUT_SHORT_MAX
            });
        let stopped =
            answer.gave_way() || matches!(answer, Answer::Failed(w) if w == LET_GO) || cut_again;
        // A world that will not change the stance does not stop the looting.
        if matches!((&sent, answer), (Sent::Peace, Answer::Refused(_))) {
            return After::More;
        }
        if let Answer::Refused(why) = answer {
            // Salvage, mana and Aetheria work refused say nothing about corpses or chests.
            if matches!(
                sent,
                Sent::Salvage(_)
                    | Sent::OpenPanel
                    | Sent::Extra(Extra::Drain { .. } | Extra::Unbox(_) | Extra::Look(_))
            ) {
                self.side_hold = Some(now + REFUSED_HOLD);
                self.put_back(&sent, now);
                self.say_once(format!(
                    "Auto-Loot leaves its side jobs for a minute. {why}"
                ));
                return After::Done(String::new());
            }
            // The gate or the client refused: no looting for a minute, or every tick would ask.
            self.hold = Some(now + REFUSED_HOLD);
            if matches!(sent, Sent::Extra(_)) {
                self.chest_keys
                    .finish("the client refused", &mut self.chest_notes);
                self.ground.reset();
                self.mana.stop();
                self.aetheria.stop();
            }
            self.claim = None;
            self.say_once(format!("Auto-Loot waits a minute: {why}"));
            return After::Done(String::new());
        }
        // Stopped for a heal, a fight or the player: the same step goes again once it is done,
        // and the time it took is not the corpse's.
        if stopped {
            self.put_back(&sent, now);
            return After::More;
        }
        // The time the action took is the corpse's.
        if let Some(claim) = self.claim.as_mut() {
            if let Some(last) = claim.last_turn.replace(now) {
                claim.spent += now.saturating_sub(last);
            }
        }
        let failed = match answer {
            Answer::Failed(why) => Some(why.as_str()),
            Answer::TimedOut => Some(""),
            Answer::Done | Answer::Refused(_) => None,
        };
        let inv = Self::inventory(view).cloned().unwrap_or_default();
        match sent {
            Sent::Walk => {
                if let Some(why) = failed {
                    let because = if why.is_empty() {
                        "movement timed out"
                    } else {
                        "the way there was blocked"
                    };
                    self.abandon(&inv, because, now);
                }
            }
            Sent::Open => {
                if let Some(claim) = self.claim.as_mut() {
                    claim.used_at = Some(now);
                    // Too busy or no answer: sent again in a while. A refusal counts.
                    if failed.is_some_and(|w| !w.is_empty() && w != "busy" && !too_busy(w)) {
                        claim.refusals += 1;
                        if claim.refusals >= OPEN_REFUSALS {
                            let why = failed
                                .filter(|w| *w == BY_A_TRAP)
                                .unwrap_or("the server refused to open it");
                            self.abandon(&inv, why, now);
                        }
                    }
                }
            }
            Sent::Take => {
                self.standing_at = now + PICKUP_RETURN;
                self.take_answered(&inv, failed, now);
            }
            Sent::Salvage(batch) => {
                // A panel that was closed meanwhile is opened again for the next batch.
                if failed.is_some() {
                    self.panel_open = false;
                }
                self.salvager.answered(batch, now);
            }
            Sent::OpenPanel => match failed {
                None => self.panel_open = true,
                Some(why) => {
                    self.panel_failed = true;
                    let why = if why.is_empty() {
                        "no answer came"
                    } else {
                        why
                    };
                    self.notes.push(format!(
                        "The salvage panel did not open ({why}), so the next batch goes to the server without it."
                    ));
                }
            },
            Sent::Read(id) => match failed {
                None | Some("") => self.scrolls.answered(id, now),
                Some(why) if too_busy(why) => self.scrolls.busy(id, now, &mut self.notes),
                Some(_) => self.scrolls.refused(id, &mut self.notes),
            },
            Sent::Extra(extra) => self.extra_answered(&extra, failed, now),
            Sent::Peace | Sent::Appraise(_) | Sent::Jump => {}
        }
        self.update_report(Some(&inv));
        After::More
    }

    fn reset(&mut self) {
        if let Some(Sent::Salvage(batch)) = &self.sent {
            let batch = batch.clone();
            self.salvager.stopped(&batch, Duration::ZERO);
        }
        self.claim = None;
        self.sent = None;
        self.panel_open = false;
        self.boosting = false;
        self.chest_keys.stopped();
        self.none_looting();
        self.nearby.stopped();
        self.ground.reset();
        self.mana.stop();
        self.aetheria.stop();
    }

    fn switched_off(&mut self) {
        self.nearby
            .stand_down("looting was stopped", &mut self.notes);
        self.aetheria.cancel();
        self.packs.cancel();
        // Salvage asked for by command is not carried on later.
        self.look = None;
        self.salvager.drop_commanded();
        self.salvager.forget_all_unarrived();
        self.show_salvage(None);
    }

    fn run_ended(&mut self) {
        self.chest_keys
            .finish("automation was stopped", &mut self.chest_notes);
        self.off_salvage = false;
        self.show_chest();
    }

    fn take_notes(&mut self) -> Vec<String> {
        // Why loot was or wasn't taken: Show Loot Details shows them in the chat as well.
        let mut notes = std::mem::take(&mut self.notes);
        self.routine.extend(
            notes
                .iter()
                .map(|n| (crate::activity::Routine::LootDetail, n.clone())),
        );
        if !self.chest_notes.is_empty() {
            if let Ok(mut shown) = self.chest_shown.lock() {
                shown.said.extend(self.chest_notes.iter().cloned());
            }
            notes.append(&mut self.chest_notes);
        }
        notes
    }

    fn take_routine(&mut self) -> Vec<(crate::activity::Routine, String)> {
        std::mem::take(&mut self.routine)
    }

    fn report(&self) -> Report {
        self.report.clone()
    }

    fn set_option(&mut self, key: &str, value: &str) -> Result<(), String> {
        let done = self
            .command(key, value)
            .unwrap_or_else(|| self.settings.set(key, value));
        if !self.settings.salvage_carried {
            self.salvager.drop_commanded();
        }
        done
    }
}

#[cfg(test)]
mod tests;
