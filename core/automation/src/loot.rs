//! Auto-Loot: the character's own kills looted by its loot profile and the player's Keep and Junk
//! marks (fellows' kills, every corpse and chests by option), the character's own corpse taken back
//! whole, items to salvage salvaged, salvage bags combined and the pack tidied.
//!
//! A scroll of a spell the character does not know and can learn is looted ahead of the profile,
//! one a spell, and read once it is in the pack, as is a scroll the profile says to read.
//!
//! With Boost Loot, corpses come before the fight: Auto-Loot takes its turn ahead of combat while it
//! has a container to loot. A chest is appraised for its lock, unlocked with a carried key, looted,
//! and looted again once it has reset.
//!
//! A container out of reach is walked to as Auto-Combat walks to a monster (the client's straight
//! body-tested walk, or a planned journey round walls, with the portals kept clear) and opened
//! once there. A walk that fails sets the container aside, as an open that fails does.
//!
//! Nothing is looted while anything is attacking the character: a blow, a miss or a spell at it
//! in the last few seconds, or a reachable monster that attacked it lately and still stands,
//! however far off. A walk or an open under way stops for it, and goes on after. With no monsters
//! known (Auto-Combat off) the blows alone tell. Combat comes first: a corpse waits behind a fight
//! for 8 seconds before it has a turn, and then only with no reachable monster close. Boost Loot
//! puts corpses first, but never ahead of a fight engaged.
//!
//! Each container is numbered the first time it is looted, and its lines give the number and how
//! far off it was ("opening the Corpse of Drudge (2 m, #3)"), so two of one name can be told apart.
//!
//! A corpse whose killer is only guessed (a fellow's kill, or one first seen after its death) is
//! appraised first: its "Killed by X." line says whose it is. A corpse that generated a rare, and
//! the character's own corpse, go before the others.
//!
//! Every corpse, chest and item is known by its object id, never by its name: two corpses of one
//! name are two jobs, and a corpse is looted once. Judging a container's items is a job spread
//! over ticks within the tick's budget. An item the character could not carry (too heavy, once
//! only, a quest's, or refused by the server) is left with a line and never tried again; one the
//! server was too busy to move is tried again. A container that does not open is tried again
//! after 30 seconds, three times in all. A rare is always taken, whatever the profile says, and
//! may fill the slots kept free for weapon swaps. Loot Mode's rares takes nothing else, but from
//! the character's own corpse, and opens no chest.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use pyreal_plugin_api::{AutoDomain, BotFeature};

use crate::action::{Action, ActionKind};
use crate::activity::{
    Activity, After, Answer, Priority, Report, Step, View, Want, INTERRUPTED, LET_GO,
};
use crate::clock::Budget;
use crate::command::Command;
use crate::inventory::{Container, Inventory, Mark, NeverSell, Room, Source, Thing, Verdict};
use crate::world::Place;

/// A workmanship range, both ends counted.
pub type Range = (u32, u32);

/// Workmanship ranges, both ends counted, by which salvage bags of one material are combined.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Combine {
    /// The ranges for a material with none of its own.
    pub default: Vec<(u32, u32)>,
    /// Each material's own ranges.
    pub materials: BTreeMap<u32, Vec<(u32, u32)>>,
}

impl Default for Combine {
    fn default() -> Self {
        Self {
            default: vec![(1, 6), (7, 7), (8, 8), (9, 9), (10, 10)],
            materials: BTreeMap::new(),
        }
    }
}

impl Combine {
    /// The range a bag of `material` at `workmanship` falls in, if any.
    #[must_use]
    pub fn range(&self, material: u32, workmanship: f32) -> Option<(u32, u32)> {
        let ranges = self.materials.get(&material).unwrap_or(&self.default);
        // Whole workmanship, as a profile writes its ranges.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let w = workmanship.max(0.0).floor() as u32;
        ranges.iter().copied().find(|(a, b)| (*a..=*b).contains(&w))
    }
}

/// The blows at the character, and the monsters that dealt them. Both looters keep one.
#[derive(Debug, Default)]
pub(crate) struct Attacks {
    /// When something last struck, missed or cast at the character.
    struck: Option<Duration>,
    /// The monsters that attacked it, and when each last did.
    engaged: BTreeMap<u32, Duration>,
}

impl Attacks {
    /// Note this tick's fight events.
    pub(crate) fn note(&mut self, view: &View<'_>) {
        use pyreal_plugin_api::combat::{CombatEvent, Side};
        let now = view.now;
        for e in &view.world.combat {
            match e {
                CombatEvent::Damage {
                    side: Side::Taken,
                    other,
                    ..
                }
                | CombatEvent::Evaded {
                    side: Side::Taken,
                    other,
                    ..
                }
                | CombatEvent::Resisted {
                    side: Side::Taken,
                    other,
                    ..
                } => {
                    self.struck = Some(now);
                    if let Some(id) = other {
                        self.engaged.insert(*id, now);
                    }
                }
                CombatEvent::Kill { id, .. } => {
                    self.engaged.remove(id);
                }
                _ => {}
            }
        }
        self.engaged
            .retain(|_, t| now.saturating_sub(*t) < ENGAGED_FOR);
    }

    /// Struck at lately, or a reachable monster that attacked it still standing in sight.
    pub(crate) fn attacked(&self, view: &View<'_>) -> bool {
        let now = view.now;
        if self
            .struck
            .is_some_and(|t| now.saturating_sub(t) < ATTACKED_QUIET)
        {
            return true;
        }
        let reachable = &view.world.threat.reachable;
        view.world.field.as_ref().is_some_and(|f| {
            f.monsters
                .iter()
                .any(|m| self.engaged.contains_key(&m.id) && m.seen() && reachable.contains(&m.id))
        })
    }
}

/// Whether `c` lies on a spot a floor hurt the character.
pub(crate) fn in_hurt(hurt: &[Place], c: &Container) -> bool {
    c.place
        .is_some_and(|p| hurt.iter().any(|h| h.distance(&p) <= HURT_NEAR))
}

/// One leg of the walk to a container.
#[derive(Debug, Clone, Copy)]
pub(crate) struct WalkLeg {
    pub(crate) to: Place,
    pub(crate) within: f32,
}

/// The walk toward `c`, ending `near` metres of it (nearer when its use radius is less): `None`
/// once it is in reach, its place is unknown or it lies where a floor hurt. A floor that hurt on
/// the way is not walked round, as RynthAi's looter walks straight to the corpse.
pub(crate) fn walk_leg(c: &Container, near: f32, hurt: &[Place]) -> Option<WalkLeg> {
    let place = c.place?;
    let within = c.use_radius.map_or(near, |r| r.min(near)).max(0.5);
    if c.distance <= within + REACH_SLACK || in_hurt(hurt, c) {
        return None;
    }
    Some(WalkLeg { to: place, within })
}

/// Auto-Loot's settings.
#[derive(Debug, Clone, PartialEq)]
pub struct LootSettings {
    /// Loot fellows' kills too.
    pub fellows: bool,
    /// Loot every corpse, whoever's kill it was.
    pub all_corpses: bool,
    /// Take back everything on the character's own corpse after a death.
    pub own_corpse: bool,
    /// Loot chests too.
    pub chests: bool,
    /// Corpses and chests within this many metres.
    pub range: f32,
    /// Combine salvage bags of one material.
    pub combine_bags: bool,
    /// Tidy the main pack after looting, as its Tidy button does.
    pub tidy: bool,
    pub combine: Combine,
    /// Free pack slots kept for weapon swaps: only a rare is looted into them.
    pub reserve: u32,
    /// Loot and read scrolls of spells the character does not know and can learn.
    pub learn_spells: bool,
    /// Boost Loot: corpses come before a monster near or fought, while there is loot work.
    pub boost: bool,
    /// Loot Mode's rares: only rares are taken, and no chest is looted.
    pub rares_only: bool,
    /// A looted chest is left this long to reset before it is looted again.
    pub chest_reset: Duration,
    /// How long a container is waited for to show its contents once it is used.
    pub open_wait: Duration,
    /// How long an appraised item is waited for to be judged again.
    pub appraisal_wait: Duration,
    /// How long a container that did not open waits before it is tried again.
    pub open_retry: Duration,
    /// How near a container the walk to it ends, metres (nearer when its use radius is less).
    pub walk_within: f32,
}

impl LootSettings {
    /// Loot From by name: my kills, fellowship or all corpses. `false` for any other.
    pub fn set_loot_from(&mut self, value: &str) -> bool {
        let (fellows, all) = match value.trim().to_ascii_lowercase().as_str() {
            "my kills" | "mine" => (false, false),
            "fellowship" => (true, false),
            "all corpses" | "all" => (true, true),
            _ => return false,
        };
        self.fellows = fellows;
        self.all_corpses = all;
        true
    }
}

impl Default for LootSettings {
    fn default() -> Self {
        Self {
            fellows: false,
            all_corpses: false,
            own_corpse: true,
            chests: false,
            range: 20.0,
            combine_bags: true,
            tidy: true,
            combine: Combine::default(),
            reserve: 2,
            learn_spells: true,
            boost: false,
            rares_only: false,
            chest_reset: CHEST_RESET,
            open_wait: OPEN_WAIT,
            appraisal_wait: APPRAISAL_WAIT,
            open_retry: OPEN_RETRY,
            walk_within: WALK_WITHIN,
        }
    }
}

/// How long a container is waited for to show its contents once it is used.
const OPEN_WAIT: Duration = Duration::from_secs(3);
/// How long a use of a container may take: the server walks the character to it first.
pub(crate) const USE_TIMEOUT: Duration = Duration::from_secs(20);
/// How long an appraised item is waited for to be judged again.
const APPRAISAL_WAIT: Duration = Duration::from_secs(5);
/// The most items one salvage takes.
const SALVAGE_BATCH: usize = 10;
/// Units a salvage bag holds.
const BAG_UNITS: u32 = 100;
/// The least time between tidies.
const TIDY_GAP: Duration = Duration::from_secs(60);
/// How long salvaging waits after the server refuses it.
const SALVAGE_HOLD: Duration = Duration::from_secs(300);
/// How long looting waits after the policy or the client refuses an action.
pub(crate) const REFUSED_HOLD: Duration = Duration::from_secs(60);
/// How many lines of what was left the row shows.
const ROW_LINES: usize = 3;
/// How long after a blow, a miss or a spell at the character it counts as under attack.
const ATTACKED_QUIET: Duration = Duration::from_secs(4);
/// How long a monster that attacked the character counts as engaged with it while it stands in
/// sight.
const ENGAGED_FOR: Duration = Duration::from_secs(30);
/// How near a container the walk to it ends, metres (nearer when its use radius is less).
pub(crate) const WALK_WITHIN: f32 = 1.5;
/// How much past the walk's end a container still counts as reached, metres.
const REACH_SLACK: f32 = 0.75;
/// The most walks toward one container before the server's own walk is left to finish it.
pub(crate) const MOST_WALKS: u32 = 4;
/// How long a walk to a container may take.
pub(crate) const WALK_TIMEOUT: Duration = Duration::from_secs(60);
/// How near a spot that hurt a container counts as lying in it, metres.
const HURT_NEAR: f32 = 2.0;
/// How long a container that did not open waits before it is tried again.
const OPEN_RETRY: Duration = Duration::from_secs(30);
/// How many times a container is tried before it is left.
const OPEN_TRIES: u32 = 3;
/// How many tries an item gets when no answer comes.
const TAKE_TRIES: u32 = 3;
/// How many times an item the server was too busy to move is sent again.
pub(crate) const BUSY_TRIES: u32 = 20;
/// How long a corpse's description is waited for before its guessed owner stands.
const DESCRIBE_WAIT: Duration = Duration::from_secs(5);
/// How long a looted chest waits to reset and refill (the server's default) before it is looted again.
const CHEST_RESET: Duration = Duration::from_secs(120);
/// How long a chest no key opened is left before it is tried again.
const CHEST_SKIP: Duration = Duration::from_secs(600);
/// The most keys tried on one chest a round.
const KEY_TRIES: usize = 4;
/// How long a container waits behind a fight before Auto-Loot takes a turn, with no monster close.
pub const STARVE_AFTER: Duration = Duration::from_secs(8);
/// How many times a scroll is read before it is kept unread.
const READ_TRIES: u32 = 2;
/// How long after a read the scroll is waited for to be used up.
const READ_WAIT: Duration = Duration::from_secs(3);

#[derive(Debug, Clone)]
enum Job {
    /// Opening a container; once the use is answered, waiting until then for its contents.
    Open {
        container: u32,
        name: String,
        until: Option<Duration>,
    },
    /// Deciding which of its items to take, a few each tick.
    Judge {
        container: u32,
        name: String,
        cursor: usize,
        take: Vec<u32>,
        /// Items appraised, and when.
        asked: BTreeMap<u32, Duration>,
    },
    /// Taking them, one at a time.
    Take {
        container: u32,
        name: String,
        plan: VecDeque<u32>,
        total: u32,
        taken: u32,
        /// A move the server said was done, to see it really left the container.
        check: Option<u32>,
        /// Tries after no answer, and sends after the server was too busy, by item.
        retried: BTreeMap<u32, (u32, u32)>,
    },
    Salvage(Vec<u32>),
    Combine(u32, u32),
    Tidy,
    /// Appraising a corpse to read whose kill it was.
    Describe {
        container: u32,
        name: String,
    },
    /// Reading a carried scroll.
    Read(u32),
    /// Trying carried keys on a locked chest.
    Unlock {
        container: u32,
        name: String,
    },
}

#[derive(Debug, Clone)]
enum Sent {
    Open,
    Appraise,
    Describe,
    /// A walk toward a container.
    Walk,
    /// A scroll read, by id and name.
    Read(u32, String),
    /// A key tried on a chest.
    Key {
        container: u32,
    },
    Take(u32),
    Salvage,
    Combine(u32, u32),
    Tidy,
}

/// The Auto-Loot activity.
#[derive(Debug)]
pub struct AutoLoot {
    pub settings: LootSettings,
    /// Containers finished, by id.
    done: BTreeSet<u32>,
    /// Containers left part looted because the pack was full, by id.
    unfinished: BTreeSet<u32>,
    /// Containers that did not open: how many times, and when they are tried again.
    unopened: BTreeMap<u32, (u32, Duration)>,
    /// Corpses appraised for their killer, and when.
    describing: BTreeMap<u32, Duration>,
    /// Scrolls read: how many times, and when last.
    reads: BTreeMap<u32, (u32, Duration)>,
    /// Chests looted, and when: each is looted again once it has reset.
    chests_done: BTreeMap<u32, Duration>,
    /// Chests a key of ours turned in, and when: the lock is read again before it is opened.
    keyed: BTreeMap<u32, Duration>,
    /// Keys tried on each chest this round, by name.
    keys_tried: BTreeMap<u32, BTreeSet<String>>,
    /// Boost Loot has the turn: there is a container to loot and no fight engaged.
    boosting: bool,
    /// Boost Loot puts corpses ahead of a fight engaged, as the last ask saw (RynthAi's
    /// BoostLootFirst).
    first: bool,
    /// Each container's number in the lines, by id, and the next number.
    numbers: BTreeMap<u32, u32>,
    next_number: u32,
    /// Walks sent toward each container this try.
    walks: BTreeMap<u32, u32>,
    /// The spots a floor hurt the character at this session: a corpse lying on one is left.
    hurt: Vec<Place>,
    /// The blows at the character.
    attacks: Attacks,
    /// Items left for good, by id, and why.
    left: BTreeMap<u32, String>,
    job: Option<Job>,
    sent: Option<Sent>,
    /// Items taken since the last tidy.
    since_tidy: u32,
    last_tidy: Option<Duration>,
    /// No salvaging until then.
    salvage_hold: Option<Duration>,
    /// Bag pairs the server would not combine.
    no_combine: BTreeSet<(u32, u32)>,
    /// No looting until then: the policy or the client refused.
    hold: Option<Duration>,
    /// Lines for the log.
    notes: Vec<String>,
    /// What was said once.
    said: BTreeSet<String>,
    /// The last lines of what was left, for the row.
    recent: VecDeque<String>,
    /// What the pack filling up left behind, while it is full.
    full: Option<String>,
    report: Report,
}

impl Default for AutoLoot {
    fn default() -> Self {
        Self::new(LootSettings::default())
    }
}

impl AutoLoot {
    #[must_use]
    pub fn new(settings: LootSettings) -> Self {
        Self {
            settings,
            done: BTreeSet::new(),
            unfinished: BTreeSet::new(),
            unopened: BTreeMap::new(),
            describing: BTreeMap::new(),
            reads: BTreeMap::new(),
            chests_done: BTreeMap::new(),
            keyed: BTreeMap::new(),
            keys_tried: BTreeMap::new(),
            boosting: false,
            first: false,
            numbers: BTreeMap::new(),
            next_number: 1,
            walks: BTreeMap::new(),
            hurt: Vec::new(),
            attacks: Attacks::default(),
            left: BTreeMap::new(),
            job: None,
            sent: None,
            since_tidy: 0,
            last_tidy: None,
            salvage_hold: None,
            no_combine: BTreeSet::new(),
            hold: None,
            notes: Vec::new(),
            said: BTreeSet::new(),
            recent: VecDeque::new(),
            full: None,
            report: Report::default(),
        }
    }

    /// Items left for good, by id, and why.
    #[must_use]
    pub fn left(&self) -> &BTreeMap<u32, String> {
        &self.left
    }

    /// Containers finished, by id.
    #[must_use]
    pub fn done(&self) -> &BTreeSet<u32> {
        &self.done
    }

    fn inventory<'a>(view: &View<'a>) -> Option<&'a Arc<Inventory>> {
        view.world.inventory.as_ref()
    }

    /// Whether the character is in a fight, as the controller judges it.
    fn fighting(view: &View<'_>) -> bool {
        view.world.fight.on()
    }

    /// Whether a corpse may be opened now: no fight, or a fight with no reachable monster within
    /// a few metres (the turn it gets once it has waited [`STARVE_AFTER`]), or Boost Loot with no
    /// fight engaged.
    fn may_open(&self, view: &View<'_>) -> bool {
        !Self::fighting(view)
            || Self::clear(view)
            || (self.settings.boost && (!view.world.threat.engaged() || Self::first(self, view)))
    }

    /// Boost Loot's corpses first (RynthAiPlugin.BoostLootFirst.cs): with Boost Loot on and health
    /// at or over Heal At (or not known), a monster close or fought waits for the corpses. Under
    /// Heal At a monster on the character is fought as before.
    fn first(&self, view: &View<'_>) -> bool {
        self.settings.boost && !crate::fight::under_heal_at(view.world)
    }

    /// The container's number in the lines, given the first time it is asked for.
    fn number(&mut self, id: u32) -> u32 {
        let next = &mut self.next_number;
        *self.numbers.entry(id).or_insert_with(|| {
            *next += 1;
            *next - 1
        })
    }

    /// The container's name with its number: "Corpse of Drudge (#3)".
    fn label(&mut self, c: &Container) -> String {
        format!("{} (#{})", c.name, self.number(c.id))
    }

    /// The container's name with how far off it is and its number: "Corpse of Drudge (2 m, #3)".
    fn placed(&mut self, c: &Container) -> String {
        format!(
            "{} ({:.0} m, #{})",
            c.name,
            c.distance.max(0.0),
            self.number(c.id)
        )
    }

    /// Note the fights' blows at the character, and the monsters that dealt them.
    fn note_attacks(&mut self, view: &View<'_>) {
        self.attacks.note(view);
    }

    /// Whether anything is attacking the character: struck at lately, or a reachable monster
    /// that attacked it still standing in sight.
    fn attacked(&self, view: &View<'_>) -> bool {
        self.attacks.attacked(view)
    }

    /// No reachable monster within a few metres, as far as the client knows.
    fn clear(view: &View<'_>) -> bool {
        view.world.threat.clear()
    }

    fn say_once(&mut self, line: String) {
        if self.said.insert(line.clone()) {
            self.notes.push(line);
        }
    }

    fn leave(&mut self, thing: &Thing, container: &str, because: &str) {
        self.left.insert(thing.id, because.to_owned());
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

    /// Whether the packs are full but for the slots kept for weapon swaps.
    fn short_of_room(&self, inv: &Inventory) -> bool {
        inv.pack_full() || (!inv.packs.is_empty() && inv.free_slots() <= self.settings.reserve)
    }

    /// A container that did not open, waiting to be tried again.
    fn resting(&self, c: u32, now: Duration) -> bool {
        self.unopened.get(&c).is_some_and(|(_, t)| now < *t)
    }

    /// Whether the corpse `c`'s owner is only guessed and its description could tell: a fellow's
    /// kill when only fellows' kills are looted, or one of no known killer when not every corpse is.
    fn guessed(&self, c: &Container) -> bool {
        !c.described
            && !self.settings.all_corpses
            && match c.source {
                Source::Fellow => self.settings.fellows,
                Source::Other => true,
                _ => false,
            }
    }

    /// When the shut chest `c`'s lock last changed as far as Auto-Loot knows: it was looted, or a
    /// key of ours turned in it.
    fn lock_changed(&self, c: u32) -> Option<Duration> {
        self.chests_done
            .get(&c)
            .copied()
            .max(self.keyed.get(&c).copied())
    }

    /// Whether the shut chest `c`'s lock is to be read: it has not been appraised since it was
    /// last looted or a key turned in it.
    fn lock_unread(&self, c: &Container) -> bool {
        c.source == Source::Chest
            && !c.open
            && match (self.describing.get(&c.id), self.lock_changed(c.id)) {
                (None, None) => !c.described,
                (None, Some(_)) => true,
                (Some(asked), Some(since)) => *asked < since,
                (Some(_), None) => false,
            }
    }

    /// Whether the chest `c`'s appraisal was asked for and is still awaited: a first one until it
    /// comes, a later one (whose answer can't be told from the last) for the whole wait.
    fn lock_awaited(&self, c: &Container, now: Duration) -> bool {
        c.source == Source::Chest
            && !c.open
            && self.describing.get(&c.id).is_some_and(|t| {
                now < *t + DESCRIBE_WAIT && (self.lock_changed(c.id).is_some() || !c.described)
            })
    }

    /// A chest in range to appraise for its lock, a turn of its own.
    fn to_describe<'a>(&self, inv: &'a Inventory, now: Duration) -> Option<&'a Container> {
        inv.containers.iter().find(|c| {
            self.settings.chests
                && self.lock_unread(c)
                && self.chest_due(c, now)
                && self.describable(c, now)
        })
    }

    /// A corpse in range to appraise for its killer, beside the turn: its owner only guessed,
    /// and not asked about yet.
    fn corpse_to_describe<'a>(&self, inv: &'a Inventory, now: Duration) -> Option<&'a Container> {
        inv.containers.iter().find(|c| {
            self.guessed(c) && !self.describing.contains_key(&c.id) && self.describable(c, now)
        })
    }

    fn describable(&self, c: &Container, now: Duration) -> bool {
        c.distance <= self.settings.range && !self.done.contains(&c.id) && !self.resting(c.id, now)
    }

    /// Whether the chest `c` has reset since it was last looted.
    fn chest_due(&self, c: &Container, now: Duration) -> bool {
        self.chests_done
            .get(&c.id)
            .is_none_or(|t| now >= *t + self.settings.chest_reset)
    }

    /// A container looted to the end: a chest is looted again once it resets.
    fn finished(&mut self, inv: &Inventory, container: u32, now: Duration) {
        self.walks.remove(&container);
        let chest = inv
            .containers
            .iter()
            .any(|c| c.id == container && c.source == Source::Chest);
        if chest {
            self.chests_done.insert(container, now);
            self.keyed.remove(&container);
            self.keys_tried.remove(&container);
        } else {
            self.done.insert(container);
        }
        self.unfinished.remove(&container);
    }

    /// A carried key not yet tried on `chest`, one of each name.
    fn next_key<'a>(&self, inv: &'a Inventory, chest: u32) -> Option<&'a Thing> {
        let tried = self.keys_tried.get(&chest);
        if tried.is_some_and(|t| t.len() >= KEY_TRIES) {
            return None;
        }
        inv.carried()
            .find(|t| t.key && tried.is_none_or(|n| !n.contains(&t.name)))
    }

    /// Whether `c` is to be looted.
    fn wanted(&self, inv: &Inventory, c: &Container, now: Duration) -> bool {
        let source = match c.source {
            Source::Own => true,
            Source::Fellow => self.settings.fellows || self.settings.all_corpses,
            Source::Other => self.settings.all_corpses,
            Source::Chest => self.settings.chests && !self.settings.rares_only,
            Source::Mine => self.settings.own_corpse,
        };
        // A guessed corpse waits for its description, a while; a chest for its lock and reset.
        let waiting = self.guessed(c)
            && self
                .describing
                .get(&c.id)
                .is_none_or(|t| now < *t + DESCRIBE_WAIT);
        // A chest still open from its last looting waits for the server to shut it on its reset.
        let chest_waits = c.source == Source::Chest
            && (!self.chest_due(c, now)
                || self.lock_unread(c)
                || self.lock_awaited(c, now)
                || (c.open && self.chests_done.contains_key(&c.id)));
        source
            && !waiting
            && !chest_waits
            && c.distance <= self.settings.range
            && !self.done.contains(&c.id)
            && !self.resting(c.id, now)
            && (!self.unfinished.contains(&c.id) || !self.short_of_room(inv) || c.rare)
    }

    /// The next container to loot: the character's own corpse, then a corpse that generated a
    /// rare, then the nearest one wanted.
    fn next_container<'a>(&self, inv: &'a Inventory, now: Duration) -> Option<&'a Container> {
        let mut wanted = inv.containers.iter().filter(|c| self.wanted(inv, c, now));
        let first = wanted.clone().find(|c| c.source == Source::Mine);
        let rare = wanted.clone().find(|c| c.rare);
        first.or(rare).or_else(|| wanted.next())
    }

    /// Whether `c` lies on a spot a floor hurt the character.
    fn in_hurt(&self, c: &Container) -> bool {
        in_hurt(&self.hurt, c)
    }

    /// A walk toward `c` when it is out of reach. `None` once it is in reach, its place unknown,
    /// it lies where a floor hurt, or the walks are used up (the server's own walk then finishes
    /// the way).
    fn walk_to<C: From<Command>>(&mut self, c: &Container) -> Option<Step<C>> {
        let leg = walk_leg(c, self.settings.walk_within, &self.hurt)?;
        let walks = self.walks.entry(c.id).or_insert(0);
        if *walks >= MOST_WALKS {
            return None;
        }
        *walks += 1;
        let at = self.placed(c);
        let (to, within) = (leg.to, leg.within);
        let what = format!("walking to the {at}");
        Some(self.act(
            Sent::Walk,
            ActionKind::Move,
            AutoDomain::Nav,
            Command::Walk { to, within },
            what,
        ))
    }

    /// A container did not open: tried again in a while, or left after the last try.
    fn not_opened(&mut self, container: u32, name: &str, because: &str, now: Duration) {
        self.walks.remove(&container);
        let tries = self.unopened.get(&container).map_or(0, |(n, _)| *n) + 1;
        if tries >= OPEN_TRIES {
            self.unopened.remove(&container);
            self.done.insert(container);
            self.notes.push(format!(
                "The {name} could not be opened after {tries} tries because {because}, so it was left."
            ));
        } else {
            let retry = self.settings.open_retry;
            self.unopened.insert(container, (tries, now + retry));
            self.notes.push(format!(
                "The {name} could not be opened because {because}, so it is tried again in {} seconds.",
                retry.as_secs()
            ));
        }
    }

    /// Carried items to salvage, at most a batch.
    fn to_salvage(&self, inv: &Inventory, now: Duration) -> Vec<u32> {
        if self.salvage_hold.is_some_and(|t| now < t) {
            return Vec::new();
        }
        inv.carried()
            .filter(|t| {
                t.verdict() == Some(Verdict::Salvage)
                    && t.mark != Some(Mark::Keep)
                    && t.bag.is_none()
                    && !t.pack
                    && !self.left.contains_key(&t.id)
            })
            .map(|t| t.id)
            .take(SALVAGE_BATCH)
            .collect()
    }

    /// Two carried bags of one material and range whose units fit in one bag: the smaller and
    /// the larger.
    fn to_combine(&self, inv: &Inventory) -> Option<(u32, u32)> {
        if !self.settings.combine_bags {
            return None;
        }
        let mut groups: BTreeMap<(u32, Range), Vec<(u32, u32)>> = BTreeMap::new();
        for t in inv.carried() {
            let Some(b) = t.bag else { continue };
            if b.units >= BAG_UNITS {
                continue;
            }
            // The profile's own combining, else the settings'.
            let combine = inv.combine.as_ref().unwrap_or(&self.settings.combine);
            if let Some(range) = combine.range(b.material, b.workmanship) {
                groups
                    .entry((b.material, range))
                    .or_default()
                    .push((b.units, t.id));
            }
        }
        for bags in groups.values_mut() {
            bags.sort_unstable();
            for (i, (units, small)) in bags.iter().enumerate() {
                if let Some((_, big)) = bags[i + 1..].iter().rev().find(|(u, big)| {
                    units + u <= BAG_UNITS && !self.no_combine.contains(&(*small, *big))
                }) {
                    return Some((*small, *big));
                }
            }
        }
        None
    }

    /// A carried scroll to read: one teaching a spell the character can learn, which the
    /// setting or the profile's Read says to read, not read too often already.
    fn to_read<'a>(&self, inv: &'a Inventory, now: Duration) -> Option<&'a Thing> {
        inv.carried().find(|t| {
            t.learn.is_some()
                && (self.settings.learn_spells || t.verdict() == Some(Verdict::Read))
                && !self.left.contains_key(&t.id)
                && self
                    .reads
                    .get(&t.id)
                    .is_none_or(|(n, at)| *n < READ_TRIES && now >= *at + READ_WAIT)
        })
    }

    fn tidy_due(&self, now: Duration) -> bool {
        self.settings.tidy
            && self.since_tidy > 0
            && self
                .last_tidy
                .is_none_or(|t| now.saturating_sub(t) >= TIDY_GAP)
    }

    /// The next job, in order: a chest to appraise, a container, salvage, a bag to combine, a
    /// tidy.
    fn pick(
        &mut self,
        inv: &Inventory,
        now: Duration,
        fighting: bool,
        may_open: bool,
    ) -> Option<Job> {
        if let Some(c) = self.to_describe(inv, now) {
            return Some(Job::Describe {
                container: c.id,
                name: self.label(c),
            });
        }
        if let Some(c) = self.next_container(inv, now) {
            // Open with nothing listed yet: its contents are waited for a while.
            if c.open && c.items.is_empty() {
                return Some(Job::Open {
                    container: c.id,
                    name: self.label(c),
                    until: Some(now + self.settings.open_wait),
                });
            }
            if c.open {
                return Some(Job::Judge {
                    container: c.id,
                    name: self.label(c),
                    cursor: 0,
                    take: Vec::new(),
                    asked: BTreeMap::new(),
                });
            }
            // Opening walks to it: not while fighting, unless Boost Loot puts corpses first or no
            // monster is close.
            if may_open {
                if c.source == Source::Chest && c.locked {
                    return Some(Job::Unlock {
                        container: c.id,
                        name: self.label(c),
                    });
                }
                return Some(Job::Open {
                    container: c.id,
                    name: self.label(c),
                    until: None,
                });
            }
        }
        if !fighting {
            if let Some(t) = self.to_read(inv, now) {
                return Some(Job::Read(t.id));
            }
        }
        let salvage = self.to_salvage(inv, now);
        if !salvage.is_empty() {
            if inv.salvage_tool.is_some() {
                return Some(Job::Salvage(salvage));
            }
            self.say_once(
                "Items to salvage are kept because there is no salvaging tool in the pack."
                    .to_owned(),
            );
        }
        if let Some((a, b)) = self.to_combine(inv) {
            return Some(Job::Combine(a, b));
        }
        self.tidy_due(now).then_some(Job::Tidy)
    }

    /// Whether an item in a container is to be taken, from the marks and the profile; `None`
    /// while the profile has not judged it yet. `approved` are the items already to be taken
    /// from this container. A rare is always taken.
    fn takes(&self, inv: &Inventory, t: &Thing, approved: &[u32]) -> Option<Decision> {
        if self.left.contains_key(&t.id) {
            return Some(Decision::Leave);
        }
        if t.never_sell == Some(NeverSell::Rare) {
            return Some(Decision::Take);
        }
        if self.settings.rares_only {
            return Some(Decision::Leave);
        }
        // A scroll to learn from, one a spell: none carried, none taken from here yet.
        if let Some(spell) = t.learn.filter(|_| self.settings.learn_spells) {
            let same = |o: &Thing| o.learn == Some(spell);
            let had = inv.carried().any(same)
                || approved.iter().any(|i| inv.items.get(i).is_some_and(same));
            if !had {
                return Some(Decision::Take);
            }
        }
        match t.mark {
            Some(Mark::Keep) => return Some(Decision::Take),
            Some(Mark::Junk) => return Some(Decision::Leave),
            None => {}
        }
        let j = t.judged.as_ref()?;
        Some(match j.verdict {
            Verdict::Appraise => Decision::Appraise,
            Verdict::KeepUpTo(n) => {
                if Self::kept_count(inv, t, approved) < n {
                    Decision::Take
                } else {
                    Decision::Leave
                }
            }
            v if v.loots() => Decision::Take,
            _ => Decision::Leave,
        })
    }

    /// How many units a Keep # rule counts toward its number for `t`: those carried that its
    /// rule decided (or of its class, whichever is more), and those already to be taken.
    fn kept_count(inv: &Inventory, t: &Thing, approved: &[u32]) -> u32 {
        let rule = t.judged.as_ref().and_then(|j| j.rule.as_deref());
        let same = |o: &Thing| match (rule, o.judged.as_ref().and_then(|j| j.rule.as_deref())) {
            (Some(a), Some(b)) => a == b,
            _ => o.class == t.class && t.class != 0,
        };
        let by_rule: u32 = inv
            .carried()
            .filter(|o| rule.is_some() && same(o))
            .map(|o| o.stack)
            .sum();
        let carried = by_rule.max(inv.carried_of_class(t.class));
        let taking: u32 = approved
            .iter()
            .filter_map(|id| inv.items.get(id))
            .filter(|o| same(o))
            .map(|o| o.stack)
            .sum();
        carried + taking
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
        let timeout = match c {
            Command::Use(_) => USE_TIMEOUT,
            Command::Walk { .. } => WALK_TIMEOUT,
            _ => kind.default_timeout(),
        };
        Step::Act(Action::command(kind, Some(domain), C::from(c), what).with_timeout(timeout))
    }

    /// One step of the job in hand.
    #[allow(clippy::too_many_lines)]
    fn step<C: From<Command>>(
        &mut self,
        inv: &Inventory,
        view: &View<'_>,
        budget: &mut Budget<'_>,
    ) -> Step<C> {
        let now = view.now;
        let Some(job) = self.job.take() else {
            return Step::Done("nothing is left to loot".into());
        };
        let open = |c: u32| inv.containers.iter().find(|x| x.id == c);
        match job {
            Job::Open {
                container,
                name,
                until,
            } => {
                // Open, and its contents listed or waited for long enough.
                let waited = until.is_some_and(|t| now >= t);
                if open(container).is_some_and(|c| c.open && (!c.items.is_empty() || waited)) {
                    self.job = Some(Job::Judge {
                        container,
                        name,
                        cursor: 0,
                        take: Vec::new(),
                        asked: BTreeMap::new(),
                    });
                    return self.step(inv, view, budget);
                }
                match until {
                    Some(t) if now >= t => {
                        self.not_opened(container, &name, "it showed nothing", now);
                        Step::Working
                    }
                    Some(_) => {
                        self.job = Some(Job::Open {
                            container,
                            name,
                            until,
                        });
                        Step::Working
                    }
                    None if open(container).is_none() => Step::Working,
                    None if !self.may_open(view) => Step::Working,
                    None => {
                        if let Some(walk) = open(container).and_then(|c| self.walk_to(c)) {
                            self.job = Some(Job::Open {
                                container,
                                name,
                                until: None,
                            });
                            return walk;
                        }
                        if let Some(c) = open(container).filter(|c| self.in_hurt(c)) {
                            self.done.insert(c.id);
                            self.notes.push(format!(
                                "The {name} lies where a floor hurt you, so it was left."
                            ));
                            return Step::Working;
                        }
                        let what = match open(container) {
                            Some(c) => format!("opening the {}", self.placed(c)),
                            None => format!("opening the {name}"),
                        };
                        self.job = Some(Job::Open {
                            container,
                            name,
                            until: None,
                        });
                        self.act(
                            Sent::Open,
                            ActionKind::Use,
                            AutoDomain::Loot,
                            Command::Use(container),
                            what,
                        )
                    }
                }
            }
            Job::Judge {
                container,
                name,
                mut cursor,
                mut take,
                mut asked,
            } => {
                let Some(c) = open(container).filter(|c| c.open) else {
                    // Closed under it: opened again from the start.
                    return Step::Working;
                };
                let items = c.items.clone();
                let mine = c.source == Source::Mine;
                while cursor < items.len() {
                    let id = items[cursor];
                    let Some(t) = inv.items.get(&id) else {
                        cursor += 1;
                        continue;
                    };
                    if !budget.spend() {
                        self.job = Some(Job::Judge {
                            container,
                            name,
                            cursor,
                            take,
                            asked,
                        });
                        return Step::Working;
                    }
                    let decision = if mine && !self.left.contains_key(&id) {
                        Some(Decision::Take)
                    } else {
                        self.takes(inv, t, &take)
                    };
                    match decision {
                        // The client judges a few items a frame: this one next frame.
                        None => {
                            self.job = Some(Job::Judge {
                                container,
                                name,
                                cursor,
                                take,
                                asked,
                            });
                            return Step::Working;
                        }
                        Some(Decision::Appraise) if !asked.contains_key(&id) => {
                            asked.insert(id, now);
                            let what = format!("appraising the {}", t.name);
                            self.job = Some(Job::Judge {
                                container,
                                name,
                                cursor,
                                take,
                                asked,
                            });
                            return self.act(
                                Sent::Appraise,
                                ActionKind::Use,
                                AutoDomain::Loot,
                                Command::Appraise(id),
                                what,
                            );
                        }
                        // Appraised: the client judges it again once the appraisal is in.
                        Some(Decision::Appraise)
                            if asked
                                .get(&id)
                                .is_some_and(|t| now < *t + self.settings.appraisal_wait) =>
                        {
                            self.job = Some(Job::Judge {
                                container,
                                name,
                                cursor,
                                take,
                                asked,
                            });
                            return Step::Working;
                        }
                        Some(Decision::Take) => take.push(id),
                        Some(Decision::Leave | Decision::Appraise) => {}
                    }
                    cursor += 1;
                }
                if take.is_empty() {
                    self.finished(inv, container, now);
                    self.notes
                        .push(format!("Nothing in the {name} was wanted."));
                    return Step::Working;
                }
                let total = u32::try_from(take.len()).unwrap_or(u32::MAX);
                self.job = Some(Job::Take {
                    container,
                    name,
                    plan: take.into(),
                    total,
                    taken: 0,
                    check: None,
                    retried: BTreeMap::new(),
                });
                self.step(inv, view, budget)
            }
            Job::Take {
                container,
                name,
                mut plan,
                mut total,
                mut taken,
                check,
                retried,
            } => {
                let Some(c) = open(container) else {
                    self.done.insert(container);
                    self.notes.push(format!(
                        "The {name} is gone, with {} items not taken.",
                        plan.len()
                    ));
                    return Step::Working;
                };
                if let Some(id) = check {
                    match inv.items.get(&id) {
                        // Still there: the server would not let it go.
                        Some(t) if t.container == container => {
                            let t = t.clone();
                            self.leave(&t, &name, "the server would not let it go to the pack");
                            total = total.saturating_sub(1);
                        }
                        _ => taken += 1,
                    }
                }
                if !c.open {
                    // Closed under it: opened again, and the rest judged again.
                    self.job = Some(Job::Open {
                        container,
                        name,
                        until: None,
                    });
                    return Step::Working;
                }
                if !inv.ready {
                    self.job = Some(Job::Take {
                        container,
                        name,
                        plan,
                        total,
                        taken,
                        check: None,
                        retried,
                    });
                    return Step::Working;
                }
                while let Some(id) = plan.pop_front() {
                    let Some(t) = inv.items.get(&id).filter(|t| t.container == container) else {
                        continue;
                    };
                    if self.left.contains_key(&id) {
                        continue;
                    }
                    if inv.too_heavy(t) {
                        let t = t.clone();
                        self.leave(&t, &name, "it is too heavy to carry");
                        total = total.saturating_sub(1);
                        continue;
                    }
                    let rare = t.never_sell == Some(NeverSell::Rare) || c.source == Source::Mine;
                    let room = inv.room_for(t).filter(|r| {
                        rare || matches!(r, Room::Join(_))
                            || inv.free_slots() > self.settings.reserve
                    });
                    let Some(room) = room else {
                        plan.push_front(id);
                        // A rare further on still goes into the kept slots.
                        let rare_next = plan.iter().position(|i| {
                            inv.items.get(i).is_some_and(|r| {
                                r.container == container
                                    && r.never_sell == Some(NeverSell::Rare)
                                    && !self.left.contains_key(i)
                                    && inv.room_for(r).is_some()
                            })
                        });
                        if let Some(at) = rare_next.filter(|_| !inv.pack_full()) {
                            if let Some(r) = plan.remove(at) {
                                plan.push_front(r);
                            }
                            continue;
                        }
                        self.unfinished.insert(container);
                        self.done.remove(&container);
                        let line = if inv.pack_full() {
                            format!(
                                "Your pack is full, so {} items were left in the {name}.",
                                plan.len()
                            )
                        } else {
                            format!(
                                "Your pack is full but for the slots kept for weapon swaps, so {} items were left in the {name}.",
                                plan.len()
                            )
                        };
                        self.notes.push(line.clone());
                        self.full = Some(line);
                        return Step::Working;
                    };
                    let what = format!("taking the {} from the {name}", t.name);
                    let command = match room {
                        Room::Join(target) => Command::Join { item: id, target },
                        Room::Pack(pack) => Command::Take {
                            item: id,
                            container: pack,
                        },
                    };
                    self.job = Some(Job::Take {
                        container,
                        name,
                        plan,
                        total,
                        taken,
                        check: None,
                        retried,
                    });
                    return self.act(
                        Sent::Take(id),
                        ActionKind::PickUp,
                        AutoDomain::Loot,
                        command,
                        what,
                    );
                }
                self.finished(inv, container, now);
                self.since_tidy += taken;
                self.notes.push(match taken {
                    1 => format!("Took 1 item from the {name}."),
                    n => format!("Took {n} items from the {name}."),
                });
                Step::Working
            }
            Job::Salvage(items) => {
                let items: Vec<u32> = items
                    .into_iter()
                    .filter(|i| inv.items.get(i).is_some_and(|t| inv.is_pack(t.container)))
                    .collect();
                if items.is_empty() {
                    return Step::Working;
                }
                if !inv.ready {
                    self.job = Some(Job::Salvage(items));
                    return Step::Working;
                }
                let what = match items.len() {
                    1 => "salvaging 1 item".to_owned(),
                    n => format!("salvaging {n} items"),
                };
                self.job = Some(Job::Salvage(items.clone()));
                self.act(
                    Sent::Salvage,
                    ActionKind::Use,
                    AutoDomain::Craft,
                    Command::Salvage(items),
                    what,
                )
            }
            Job::Combine(a, b) => {
                if !inv.items.contains_key(&a) || !inv.items.contains_key(&b) {
                    return Step::Working;
                }
                if !inv.ready {
                    self.job = Some(Job::Combine(a, b));
                    return Step::Working;
                }
                let what = format!(
                    "combining the {} with the {}",
                    inv.items[&a].name, inv.items[&b].name
                );
                self.job = Some(Job::Combine(a, b));
                self.act(
                    Sent::Combine(a, b),
                    ActionKind::Use,
                    AutoDomain::Craft,
                    Command::UseOn { item: a, target: b },
                    what,
                )
            }
            Job::Describe { container, name } => {
                let Some(c) = open(container) else {
                    return Step::Working;
                };
                let at = self.placed(c);
                let what = format!("appraising the {at} to see whether it is locked");
                self.describing.insert(container, now);
                self.job = Some(Job::Describe { container, name });
                self.act(
                    Sent::Describe,
                    ActionKind::Use,
                    AutoDomain::Loot,
                    Command::Appraise(container),
                    what,
                )
            }
            Job::Unlock { container, name } => {
                if open(container).is_none() || !inv.ready {
                    return Step::Working;
                }
                let Some(key) = self.next_key(inv, container) else {
                    self.keys_tried.remove(&container);
                    self.unopened.insert(container, (0, now + CHEST_SKIP));
                    self.notes.push(format!(
                        "The {name} is locked and no key you carry opens it, so it is tried again in 10 minutes."
                    ));
                    return Step::Working;
                };
                self.keys_tried
                    .entry(container)
                    .or_default()
                    .insert(key.name.clone());
                let what = format!("unlocking the {name} with the {}", key.name);
                let c = Command::UseOn {
                    item: key.id,
                    target: container,
                };
                self.job = Some(Job::Unlock { container, name });
                self.act(
                    Sent::Key { container },
                    ActionKind::Use,
                    AutoDomain::Loot,
                    c,
                    what,
                )
            }
            Job::Read(id) => {
                let Some(t) = inv.items.get(&id).filter(|t| t.learn.is_some()) else {
                    return Step::Working;
                };
                if !inv.ready || Self::fighting(view) {
                    return Step::Working;
                }
                let n = self.reads.get(&id).map_or(0, |(n, _)| *n) + 1;
                self.reads.insert(id, (n, now));
                let what = format!("reading the {}", t.name);
                self.job = Some(Job::Read(id));
                self.act(
                    Sent::Read(id, t.name.clone()),
                    ActionKind::Use,
                    AutoDomain::Loot,
                    Command::Use(id),
                    what,
                )
            }
            Job::Tidy => {
                self.job = Some(Job::Tidy);
                self.act(
                    Sent::Tidy,
                    ActionKind::Use,
                    AutoDomain::Loot,
                    Command::Tidy,
                    "tidying the pack".to_owned(),
                )
            }
        }
    }

    fn update_report(&mut self, inv: Option<&Inventory>) {
        let profile = inv.and_then(|i| i.profile.clone());
        let mut settings = match &profile {
            Some(p) => format!("Items you marked Keep, and {p}."),
            None => "Items you marked Keep.".to_owned(),
        };
        if self.settings.all_corpses {
            settings.push_str(" Every corpse too.");
        } else if self.settings.fellows {
            settings.push_str(" Fellows' kills too.");
        }
        if self.settings.chests {
            settings.push_str(" Chests too.");
        }
        let pack_full = inv.is_some_and(|i| self.short_of_room(i));
        if !pack_full {
            self.full = None;
        }
        let warning = self.job.is_none() && pack_full;
        let doing = match &self.job {
            Some(Job::Open { name, .. }) => format!("Opening the {name}."),
            Some(Job::Judge { name, .. }) => format!("Looking through the {name}."),
            Some(Job::Take {
                name, total, taken, ..
            }) => format!("Looting the {name}: {} of {total} items.", taken + 1),
            Some(Job::Salvage(items)) if items.len() == 1 => "Salvaging 1 item.".to_owned(),
            Some(Job::Salvage(items)) => format!("Salvaging {} items.", items.len()),
            Some(Job::Combine(..)) => "Combining two salvage bags.".to_owned(),
            Some(Job::Tidy) => "Tidying the pack.".to_owned(),
            Some(Job::Describe { name, .. }) => format!("Appraising the {name}."),
            Some(Job::Read(_)) => "Reading a scroll.".to_owned(),
            Some(Job::Unlock { name, .. }) => format!("Unlocking the {name}."),
            None if pack_full => self
                .full
                .clone()
                .unwrap_or_else(|| "Your pack is full, so nothing more is looted.".to_owned()),
            None => "Waiting for a kill.".to_owned(),
        };
        let mut notes = Vec::new();
        if let Some(e) = inv.and_then(|i| i.profile_error.clone()) {
            notes.push(e);
        }
        if inv.is_some_and(|i| {
            i.salvage_tool.is_none() && !self.to_salvage(i, Duration::ZERO).is_empty()
        }) {
            notes.push(
                "Items to salvage are kept because there is no salvaging tool in the pack."
                    .to_owned(),
            );
        }
        notes.extend(self.recent.iter().cloned());
        self.report = Report {
            settings: Some(settings),
            doing: Some(doing),
            warning,
            notes,
            ..Report::default()
        };
    }
}

/// What becomes of an item in a container.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Decision {
    Take,
    Leave,
    Appraise,
}

/// The refusal's code, from the `(0x....)` that ends it.
pub(crate) fn code_of(why: &str) -> Option<u32> {
    why.rsplit_once("0x")
        .and_then(|(_, c)| u32::from_str_radix(c.trim_end_matches(')'), 16).ok())
}

/// The server said the character is too busy (0x001D).
pub(crate) fn too_busy(why: &str) -> bool {
    code_of(why) == Some(0x001D)
}

/// Why the server refused to let an item go to the pack, from its refusal's code.
#[must_use]
pub fn refusal(why: &str) -> String {
    match code_of(why) {
        Some(0x0584) => "you can carry only one".into(),
        Some(0x043E) => "you finished its quest too recently".into(),
        Some(0x043F) => "you have finished its quest as many times as you can".into(),
        Some(0x0445) => "it needs a quest you have not finished".into(),
        Some(0x002A) => "it is too heavy to carry".into(),
        _ => "the server would not let it go to the pack".into(),
    }
}

impl<C: From<Command>> Activity<C> for AutoLoot {
    fn id(&self) -> &str {
        "auto-loot"
    }

    fn name(&self) -> &str {
        "Auto-Loot"
    }

    /// A container waiting behind a fight gets a turn after a while, with no monster close.
    fn starves_after(&self) -> Option<Duration> {
        Some(STARVE_AFTER)
    }

    /// Ahead of combat while Boost Loot has a container to loot and no fight is engaged.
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

    // A walk to a container or its open stops while something attacks the character; the job
    // goes on after. Boost Loot's corpses first goes on.
    fn lets_go(&mut self, view: &View<'_>) -> bool {
        matches!(self.sent, Some(Sent::Walk | Sent::Open))
            && self.attacked(view)
            && !Self::first(self, view)
    }

    fn feature(&self) -> Option<BotFeature> {
        Some(BotFeature::Loot)
    }

    /// Every tick, whoever has the turn: the spots a floor hurts at, where a corpse is left,
    /// and the blows at the character.
    fn see(&mut self, view: &View<'_>) {
        if !view.world.hazard_hits.is_empty() {
            if let Some(here) = view.world.position {
                if !self.hurt.iter().any(|h| h.distance(&here) < 1.0) {
                    self.hurt.push(here);
                }
            }
        }
        self.note_attacks(view);
    }

    // A corpse whose killer is only guessed is appraised beside the turn, as RynthAi asks for
    // a corpse's ID as it scans: a corpse lying about is not a stop on the way. Nothing goes in
    // the host's queue beside a fight's attacks.
    fn aside(&mut self, view: &View<'_>) -> Option<Action<C>> {
        if Self::fighting(view) {
            return None;
        }
        let inv = Arc::clone(Self::inventory(view)?);
        let now = view.now;
        let c = self.corpse_to_describe(&inv, now)?;
        let (id, at) = (c.id, self.placed(c));
        self.describing.insert(id, now);
        Some(
            Action::command(
                ActionKind::Use,
                Some(AutoDomain::Loot),
                C::from(Command::Appraise(id)),
                format!("appraising the {at} to see whose kill it was"),
            )
            .routine(),
        )
    }

    fn want(&mut self, view: &View<'_>) -> Option<Want> {
        let inv = Self::inventory(view).cloned();
        self.update_report(inv.as_deref());
        let Some(inv) = inv else {
            self.boosting = false;
            return None;
        };
        let now = view.now;
        if self.hold.is_some_and(|t| now < t) {
            self.boosting = false;
            return None;
        }
        self.first = Self::first(self, view);
        // Nothing while anything attacks the character, unless Boost Loot puts corpses first.
        if self.attacked(view) && !self.first {
            self.boosting = false;
            return None;
        }
        let looting = matches!(
            self.job,
            Some(Job::Open { .. } | Job::Judge { .. } | Job::Take { .. } | Job::Unlock { .. })
        );
        // Boost Loot: corpses first, ahead of a fight engaged only at or over Heal At.
        self.boosting = self.settings.boost
            && (!view.world.threat.engaged() || self.first)
            && (looting || self.next_container(&inv, now).is_some());
        // An open not sent yet waits, wanting nothing, while the fight holds it.
        if matches!(
            self.job,
            Some(Job::Open { until: None, .. } | Job::Unlock { .. })
        ) && !self.may_open(view)
        {
            return None;
        }
        if let Some(job) = &self.job {
            let (why, looting) = match job {
                Job::Open { name, .. } | Job::Judge { name, .. } | Job::Take { name, .. } => {
                    (format!("The {name} is being looted."), true)
                }
                Job::Describe { name, .. } => (format!("The {name} is being appraised."), true),
                Job::Unlock { name, .. } => (format!("The {name} is being unlocked."), true),
                Job::Salvage(_) => ("Items are being salvaged.".to_owned(), false),
                Job::Combine(..) => ("Salvage bags are being combined.".to_owned(), false),
                Job::Tidy => ("The pack is being tidied.".to_owned(), false),
                Job::Read(_) => ("A scroll is being read.".to_owned(), false),
            };
            return Some(if looting {
                Want::looting(why).begun()
            } else {
                Want::because(why)
            });
        }
        if inv.busy {
            return None;
        }
        if let Some(c) = self.to_describe(&inv, now) {
            return Some(Want::looting(format!(
                "Whether the {} is locked is not known.",
                c.name
            )));
        }
        if let Some(c) = self.next_container(&inv, now) {
            if c.open || self.may_open(view) {
                return Some(Want::looting(format!("The {} is near.", c.name)));
            }
        }
        if !Self::fighting(view) && self.to_read(&inv, now).is_some() {
            return Some(Want::because("A scroll teaches a spell you can learn."));
        }
        if !self.to_salvage(&inv, now).is_empty() && inv.salvage_tool.is_some() {
            return Some(Want::because("Items are marked for salvage."));
        }
        if self.to_combine(&inv).is_some() {
            return Some(Want::because("Two salvage bags can be combined."));
        }
        self.tidy_due(now)
            .then(|| Want::because("Loot came in since the pack was tidied."))
    }

    fn next(&mut self, view: &View<'_>, budget: &mut Budget<'_>) -> Step<C> {
        let Some(inv) = Self::inventory(view).cloned() else {
            return Step::Working;
        };
        if self.sent.is_some() {
            return Step::Working;
        }
        if self.job.is_none() {
            if inv.busy {
                return Step::Working;
            }
            let may_open = self.may_open(view);
            self.job = self.pick(&inv, view.now, Self::fighting(view), may_open);
            if self.job.is_none() {
                return Step::Done("nothing is left to loot".into());
            }
        }
        let step = self.step(&inv, view, budget);
        self.update_report(Some(&inv));
        step
    }

    fn answered(&mut self, answer: &Answer, view: &View<'_>) -> After {
        let now = view.now;
        let Some(sent) = self.sent.take() else {
            return After::More;
        };
        if let Answer::Refused(why) = answer {
            // The gate or the client refused: no looting for a minute, or every tick would ask.
            self.hold = Some(now + REFUSED_HOLD);
            self.job = None;
            self.say_once(format!("Auto-Loot waits a minute: {why}"));
            return After::Done(String::new());
        }
        // Stopped for a heal, a fight or the player: the same step goes again once it is done.
        if answer.gave_way() || matches!(answer, Answer::Failed(w) if w == LET_GO) {
            let mut job = self.job.take();
            if let (Sent::Take(id), Some(Job::Take { plan, .. })) = (&sent, job.as_mut()) {
                plan.push_front(*id);
            }
            self.job = job;
            return After::More;
        }
        let failed = match answer {
            Answer::Done => None,
            Answer::Failed(why) => Some(why.clone()),
            Answer::TimedOut => Some(String::new()),
            Answer::Refused(_) => unreachable!("handled above"),
        };
        let inv = Self::inventory(view).cloned().unwrap_or_default();
        match (sent, self.job.take()) {
            (
                Sent::Open,
                Some(Job::Open {
                    container, name, ..
                }),
            ) => match failed {
                None => {
                    self.job = Some(Job::Open {
                        container,
                        name,
                        until: Some(now + self.settings.open_wait),
                    });
                }
                Some(why) => {
                    let because = if why.is_empty() {
                        "no answer came"
                    } else {
                        "the server refused"
                    };
                    self.not_opened(container, &name, because, now);
                }
            },
            (Sent::Appraise, job) => self.job = job,
            (Sent::Describe, _) => {}
            // Walked there, or part of the way: the open goes on. A walk that failed or stuck
            // sets the container aside, as an open that fails does.
            (
                Sent::Walk,
                Some(Job::Open {
                    container,
                    name,
                    until,
                }),
            ) => match failed {
                None => {
                    self.job = Some(Job::Open {
                        container,
                        name,
                        until,
                    });
                }
                // A walk the server or the player cut short goes again.
                Some(why) if why == INTERRUPTED => {
                    self.job = Some(Job::Open {
                        container,
                        name,
                        until,
                    });
                }
                Some(why) => {
                    let because = if why.is_empty() {
                        "the walk there took too long"
                    } else {
                        "the way there was blocked"
                    };
                    self.not_opened(container, &name, because, now);
                }
            },
            // The key turned, or the chest was unlocked already: its lock is read again, and
            // it is opened once it reads unlocked.
            (Sent::Key { container }, _) => match failed {
                None => {
                    self.keyed.insert(container, now);
                }
                Some(why) if code_of(&why) == Some(0x04AF) => {
                    self.keyed.insert(container, now);
                }
                Some(_) => {}
            },
            (Sent::Read(id, name), _) => {
                let tries = self.reads.get(&id).map_or(0, |(n, _)| *n);
                match failed {
                    None => self.notes.push(format!("Read the {name}.")),
                    Some(_) if tries >= READ_TRIES => {
                        self.left.insert(id, "it could not be read".to_owned());
                        self.notes
                            .push(format!("The {name} could not be read, so it is kept."));
                    }
                    Some(_) => {}
                }
            }
            (
                Sent::Take(id),
                Some(Job::Take {
                    container,
                    name,
                    mut plan,
                    mut total,
                    taken,
                    mut retried,
                    ..
                }),
            ) => {
                let mut check = None;
                let (tries, busy) = retried.get(&id).copied().unwrap_or((0, 0));
                match failed {
                    None => check = Some(id),
                    Some(why) if why.is_empty() && tries + 1 < TAKE_TRIES => {
                        retried.insert(id, (tries + 1, busy));
                        plan.push_front(id);
                    }
                    // The server was too busy: sent again, which is no try.
                    Some(why) if too_busy(&why) && busy < BUSY_TRIES => {
                        retried.insert(id, (tries, busy + 1));
                        plan.push_front(id);
                    }
                    Some(why) => {
                        let because = if why.is_empty() {
                            "the server did not answer".to_owned()
                        } else {
                            refusal(&why)
                        };
                        if let Some(t) = inv.items.get(&id).cloned() {
                            self.leave(&t, &name, &because);
                        } else {
                            self.left.insert(id, because);
                        }
                        total = total.saturating_sub(1);
                    }
                }
                self.job = Some(Job::Take {
                    container,
                    name,
                    plan,
                    total,
                    taken,
                    check,
                    retried,
                });
            }
            (Sent::Salvage, Some(Job::Salvage(items))) => {
                if failed.is_some() {
                    self.salvage_hold = Some(now + SALVAGE_HOLD);
                    self.notes.push(format!(
                        "Salvaging {} items was refused, so salvaging waits 5 minutes.",
                        items.len()
                    ));
                } else {
                    self.since_tidy += 1;
                    self.notes.push(match items.len() {
                        1 => "Salvaged 1 item.".to_owned(),
                        n => format!("Salvaged {n} items."),
                    });
                }
            }
            (Sent::Combine(a, b), _) => {
                // A pair is tried once: a combine the server says was done but left both bags
                // as they were is not tried again.
                self.no_combine.insert((a, b));
                if failed.is_some() {
                    self.notes.push(
                        "Two salvage bags could not be combined, so they are left as they are."
                            .to_owned(),
                    );
                } else {
                    self.since_tidy += 1;
                    self.notes.push("Combined two salvage bags.".to_owned());
                }
            }
            (Sent::Tidy, _) => {
                self.since_tidy = 0;
                self.last_tidy = Some(now);
            }
            (_, job) => self.job = job,
        }
        self.update_report(Some(&inv));
        After::More
    }

    fn reset(&mut self) {
        self.job = None;
        self.sent = None;
        self.boosting = false;
    }

    fn take_notes(&mut self) -> Vec<String> {
        std::mem::take(&mut self.notes)
    }

    fn report(&self) -> Report {
        self.report.clone()
    }

    fn set_option(&mut self, key: &str, value: &str) -> Result<(), String> {
        let flag = || yes_no(key, value);
        match key {
            "fellows" => self.settings.fellows = flag()?,
            "all_corpses" => self.settings.all_corpses = flag()?,
            "own_corpse" => self.settings.own_corpse = flag()?,
            "learn_spells" => self.settings.learn_spells = flag()?,
            "boost" => self.settings.boost = flag()?,
            "rares_only" => self.settings.rares_only = flag()?,
            "chest_reset_seconds" => {
                self.settings.chest_reset =
                    Duration::from_secs(u64::from(whole(key, value)?.clamp(5, 600)));
            }
            "empty_wait_ms" => {
                self.settings.open_wait =
                    Duration::from_millis(u64::from(whole(key, value)?.clamp(500, 10_000)));
            }
            "assess_wait_ms" => {
                self.settings.appraisal_wait =
                    Duration::from_millis(u64::from(whole(key, value)?.clamp(500, 10_000)));
            }
            "open_retry_ms" => {
                self.settings.open_retry =
                    Duration::from_millis(u64::from(whole(key, value)?.clamp(1000, 60_000)));
            }
            "walk_within" => {
                let r = value
                    .trim()
                    .parse::<f32>()
                    .ok()
                    .filter(|r| r.is_finite())
                    .ok_or_else(|| format!("{key} takes a number of metres."))?;
                self.settings.walk_within = r.clamp(0.5, 20.0);
            }
            // Loot From: my kills, fellowship or all corpses.
            "loot_from" => {
                if !self.settings.set_loot_from(value) {
                    return Err(format!("{key} takes my kills, fellowship or all corpses."));
                }
            }
            "chests" => self.settings.chests = flag()?,
            "combine_bags" => self.settings.combine_bags = flag()?,
            "tidy" => self.settings.tidy = flag()?,
            "reserve" => {
                let n = value
                    .trim()
                    .parse::<u32>()
                    .map_err(|_| format!("{key} takes a whole number."))?;
                self.settings.reserve = n.min(10);
            }
            "range" => {
                let r = value
                    .trim()
                    .parse::<f32>()
                    .ok()
                    .filter(|r| r.is_finite())
                    .ok_or_else(|| format!("{key} takes a number of metres."))?;
                self.settings.range = r.clamp(1.0, 60.0);
            }
            _ => return Err(format!("Auto-Loot has no setting {key}.")),
        }
        Ok(())
    }
}

/// A setting's whole number.
fn whole(key: &str, value: &str) -> Result<u32, String> {
    value
        .trim()
        .parse::<u32>()
        .map_err(|_| format!("{key} takes a whole number."))
}

/// A setting's `yes` or `no`.
///
/// # Errors
/// The value is neither.
pub fn yes_no(key: &str, value: &str) -> Result<bool, String> {
    match value.trim() {
        "yes" | "on" | "true" => Ok(true),
        "no" | "off" | "false" => Ok(false),
        _ => Err(format!("{key} takes yes or no.")),
    }
}
