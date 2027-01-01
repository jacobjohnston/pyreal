//! Missile ammunition crafting, as RynthAi's `MissileCraftingManager.cs` does it, with Make ammo
//! when low and Make ammo now from `RynthAiPlugin.Ammo.cs`.
//!
//! With a bow, crossbow or atlatl in hand and nothing in the ammunition slot, it looks every
//! 5 s. Better ammunition than the pack's that the bundles make is crafted, two combines at most,
//! and then wielded. Else the best ammunition carried is wielded. Else what the bundles make is
//! crafted. A combine is a head used on a shaft in peace mode. The server's "You make" line moves
//! it on to the next one, and a combine with no answer is sent again every 2 s for up to 15 s.
//! In a fight it does only what the fight needs. Ammunition carried is wielded at once, and a
//! craft under way stops as soon as there is ammunition to shoot.
//!
//! Make ammo when low tops the ammunition up between fights. With fewer than its line carried for
//! the launcher in hand and the character safe ([`when_low`]), it makes enough combines of the
//! best recipe the pack and Fletching make reliably to reach Make up to, ten at most. A fight, a
//! launcher swap, leaving peace mode, a monster near, a hit or a move stops it at once. Make ammo
//! now does the same when asked, with the run going or not, waiting up to a minute for a safe
//! moment.
//!
//! RynthAi runs this ahead of combat in its tick with the macro on, and holds combat, navigation
//! and looting while it crafts. Here Auto-Combat runs it first in its turn, which holds looting
//! and travel the same way, and Make ammo now runs with Auto-Combat off or the run paused as work
//! with the feature off.

pub mod data;
pub mod recipes;
pub mod when_low;

use std::collections::VecDeque;
use std::time::Duration;

use recipes::{Kind, Recipe};
use when_low::{Facts, Step as LowStep, StopKind, WhenLow};

use crate::character::Stance;
use crate::world::{Observation, Place};

/// The skill table's number for Fletching.
pub const FLETCHING: u32 = 37;

/// Make ammo when low's line, by default. A plain bundle makes 100.
pub const DEFAULT_BELOW: u32 = 100;
/// What Make ammo when low makes up to, by default.
pub const DEFAULT_UP_TO: u32 = 500;
pub const MAX_BELOW: u32 = 5000;
pub const MAX_UP_TO: u32 = 10000;
/// The most combines one top-off makes.
pub const MAX_TOP_OFF_COMBINES: u32 = 10;

/// The empty slot is looked at this often.
const CHECK_EVERY: Duration = Duration::from_secs(5);
/// A combine with no answer is sent again after this.
const APPLY_RETRY: Duration = Duration::from_secs(2);
/// A combine, or ammunition to show up, waits this long at most.
const CRAFT_TIMEOUT: Duration = Duration::from_secs(15);
/// The wield waits this long after the last combine.
const EQUIP_DELAY: Duration = Duration::from_millis(500);
/// Wields of one item within this long count as repeats.
const EQUIP_REPEAT_WINDOW: Duration = Duration::from_secs(30);
const MAX_EQUIP_REPEATS: u32 = 2;
/// Ammunition the server would not wield is left alone this long.
const EQUIP_IGNORED_BACKOFF: Duration = Duration::from_secs(120);
/// Peace mode is waited for this long before the combine goes anyway.
const PEACE_WAIT_MOST: Duration = Duration::from_millis(2500);
/// Make ammo now waits this long for a safe moment.
pub const MAKE_NOW_WAIT: Duration = Duration::from_secs(60);
/// Moving further than this from where a top-off started stops it, in metres.
const MOVE_LIMIT: f32 = 1.5;
/// Moving more than this between two ticks counts as moving, in metres.
const MOVE_EPSILON: f32 = 0.15;
/// Combat leaves the ammunition slot alone this long after the crafter wields ammunition.
pub const WIELDED_ELSEWHERE_GRACE: Duration = Duration::from_secs(3);
/// Other ammunition that shows on this soon after the crafter wields some went on for a kind that
/// ran out.
pub const WIELDED_FOR_ONE_THAT_RAN_OUT: Duration = Duration::from_secs(10);
/// The pack is looked at this often for a kind that ran out.
const OWED_LOOK_EVERY: Duration = Duration::from_secs(1);

/// The ammunition settings, as RynthAi keeps them in its profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AmmoCraft {
    /// Enable Missile Crafting.
    pub craft: bool,
    /// Ammo to make. Empty for the highest available, else one kind only.
    pub kind: String,
    /// Make ammo when low.
    pub when_low: bool,
    /// It starts with fewer than this carried.
    pub below: u32,
    /// It makes up to this.
    pub up_to: u32,
}

impl Default for AmmoCraft {
    fn default() -> Self {
        Self {
            craft: true,
            kind: String::new(),
            when_low: false,
            below: DEFAULT_BELOW,
            up_to: DEFAULT_UP_TO,
        }
    }
}

impl AmmoCraft {
    /// The start line, within its limits.
    #[must_use]
    pub fn below(&self) -> u32 {
        self.below.clamp(1, MAX_BELOW)
    }

    /// The top-off's target, never under the start line.
    #[must_use]
    pub fn up_to(&self) -> u32 {
        self.up_to.clamp(1, MAX_UP_TO).max(self.below())
    }

    /// The kind pinned, empty for the highest available.
    #[must_use]
    pub fn tier(&self) -> String {
        recipes::resolve_tier(&self.kind).unwrap_or_default()
    }
}

/// An item the crafter reads, as RynthAi's scan of the pack has it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Item {
    pub id: u32,
    pub name: String,
    pub count: u32,
    /// In the ammunition slot.
    pub held: bool,
    /// It goes in the ammunition slot.
    pub slot: bool,
    /// The game's ammunition type, 0 when not known.
    pub kind: u32,
}

/// A head, shaft or loose ammunition carried, which the client lists for the crafter.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Bundle {
    pub id: u32,
    pub name: String,
    pub count: u32,
}

/// The launcher in hand.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Launcher {
    pub id: u32,
    pub name: String,
    /// The game's ammunition type it shoots, 0 when not known.
    pub ammo: u32,
}

/// What the crafter sees this tick.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Scene {
    pub now: Duration,
    pub items: Vec<Item>,
    pub launcher: Option<Launcher>,
    /// Fletching trained, and its buffed value. None where the skills are not known.
    pub fletching: Option<(bool, u32)>,
    pub in_peace: bool,
    /// A fight is on (RynthAi's FightIsOn).
    pub fight: bool,
    /// A launcher swap is under way.
    pub swap: bool,
    /// Free pack slots, `None` for not known.
    pub room: Option<u32>,
    /// The Universal Quiver charm is on, so no ammunition is made or wielded.
    pub quiver: bool,
    /// The name of the ammunition the launcher was last shooting, empty when not known.
    pub kind_wanted: String,
    /// The name of the ammunition that ran out while other stands in for it, empty for none.
    pub owed: String,
}

impl Scene {
    /// The scene from what the world says. `fight` and `swap` are Auto-Combat's.
    #[must_use]
    pub fn of(world: &Observation, now: Duration, fight: bool, swap: bool) -> Self {
        let mut items = Vec::new();
        let mut launcher = None;
        if let Some(f) = world.field.as_deref() {
            items.extend(f.ammo.iter().map(|a| Item {
                id: a.id,
                name: a.name.clone(),
                count: a.count,
                held: a.held,
                slot: true,
                kind: a.kind,
            }));
            items.extend(
                f.fletching
                    .iter()
                    .filter(|b| !f.ammo.iter().any(|a| a.id == b.id))
                    .map(|b| Item {
                        id: b.id,
                        name: b.name.clone(),
                        count: b.count,
                        ..Item::default()
                    }),
            );
            items.sort_by_key(|i| i.id);
            launcher = f
                .weapons
                .iter()
                .find(|w| w.held && !w.off_hand && w.arm == super::Arm::Missile)
                .map(|w| Launcher {
                    id: w.id,
                    name: w.name.clone(),
                    ammo: w.ammo,
                });
        }
        let c = world.character.as_deref();
        Self {
            now,
            items,
            launcher,
            fletching: c
                .and_then(|c| c.skills.get(&FLETCHING))
                .map(|s| (s.trained, s.current)),
            in_peace: c.is_none_or(|c| c.stance == Stance::Peace),
            fight,
            swap,
            room: None,
            quiver: world.field.as_deref().is_some_and(|f| f.quiver),
            ..Self::default()
        }
    }
}

/// What the crafter sends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Out {
    /// Into peace mode, for a combine.
    Peace,
    /// The head used on the shaft.
    Combine {
        head: u32,
        shaft: u32,
        output: String,
    },
    /// Ammunition into the slot.
    Wield { id: u32, name: String },
}

/// Where the crafter is (RynthAi's `CraftState`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CraftState {
    #[default]
    Idle,
    Evaluating,
    Combining,
    Equipping,
}

/// The launcher in hand and its ammunition, and what a top-off would make and why not (RynthAi's
/// `AmmoLook`).
#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    pub launcher: bool,
    pub kind: Kind,
    pub carried: u32,
    pub wielded: bool,
    pub recipe: Option<&'static Recipe>,
    pub combines: u32,
    /// Why the pack makes nothing now, as a clause.
    pub pack_why: String,
    /// The better kind passed over for the skill, as a sentence.
    pub skip_note: String,
}

/// A top-off under way.
#[derive(Debug, Clone, PartialEq, Eq)]
struct TopOff {
    manual: bool,
    yields: u32,
    failed: u32,
    kind: Kind,
    output: String,
    end: Option<StopKind>,
    why: String,
}

/// "1 combine", "3 combines".
fn combines(n: u32) -> String {
    if n == 1 {
        "1 combine".into()
    } else {
        format!("{n} combines")
    }
}

/// `s` with its first letter a capital, to start a sentence.
#[must_use]
pub fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or_else(String::new, |f| {
        f.to_uppercase().chain(c).collect::<String>()
    })
}

/// The better kind passed over for the skill, said as a sentence.
#[must_use]
pub fn skipped_for_skill(skipped: &Recipe, made: &Recipe, skill: u32) -> String {
    format!(
        "{} is about {} with Fletching {skill}, under the 90% line, so {} is made instead. \
         Ammo to make pins one kind.",
        skipped.output,
        recipes::percent(skill, skipped.difficulty),
        made.output
    )
}

/// Missile ammunition crafting and Make ammo when low.
#[derive(Debug, Clone, Default)]
pub struct Fletcher {
    pub state: CraftState,
    /// What it is doing or last did, for the status.
    pub status: String,
    phase_start: Duration,
    last_check: Option<Duration>,
    last_apply: Option<Duration>,
    last_equip_sent: Option<(u32, Duration)>,
    equip_repeats: u32,
    head: u32,
    shaft: u32,
    recipe: Option<&'static Recipe>,
    equip_target: u32,
    /// The kind the empty slot's craft makes more of, wielded once made whatever else is carried.
    craft_kind: String,
    /// The kind that ran out and can be made now, empty for none, and when it was looked at.
    owed: String,
    owed_looked: Option<(Duration, bool)>,
    all_done: bool,
    last_kind: Kind,
    pending: VecDeque<(u32, u32)>,
    total: u32,
    made: u32,
    upgrade: bool,
    peace_sent: bool,
    peace_asked_at: Duration,
    launcher_type: u32,
    /// When the crafter last wielded ammunition. Combat's own step waits a moment after it.
    pub last_equip_at: Option<Duration>,
    top: Option<TopOff>,
    quiet: bool,
    /// The last top-off's summary line, empty for none this session.
    pub last_summary: String,
    /// The last look at the launcher and its ammunition.
    pub last_look: Option<Look>,
    /// Make ammo now was asked, and waits until then for a safe moment.
    pub make_now_until: Option<Duration>,
    pub auto: WhenLow,
    auto_was_on: bool,
    run_started_at: Option<Duration>,
    start_place: Option<Place>,
    last_health: u32,
    hurt_at: Option<Duration>,
    pose: Option<Place>,
    moving: bool,
    /// The tick the top-off's start was last looked at, so a second want in one tick holds as
    /// the first did.
    looked: Option<(Duration, Hold)>,
    /// Lines for the chat.
    pub lines: Vec<String>,
    /// Lines for the log only.
    pub details: Vec<String>,
    /// The words typed while the weapons and the pack were not read, answered once they are.
    unread: Vec<Unread>,
    /// Those answers, for the chat.
    pub answers: Vec<String>,
}

/// An `/ra ammo` word that needs the weapons and the pack read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Unread {
    /// `status`, with the run going or not.
    Status(bool),
    Make,
}

/// What the start of a tick decided, for the turn that follows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hold {
    /// Nothing. The fight goes on.
    No,
    /// Hold the turn and work the craft.
    Craft,
    /// Hold the turn still while a top-off gets ready.
    Still,
    /// Hold the turn and ask for peace mode.
    Peace,
    /// Hold the turn and start the top-off.
    Start,
}

impl Fletcher {
    /// A craft is under way.
    #[must_use]
    pub fn crafting(&self) -> bool {
        self.state != CraftState::Idle
    }

    /// A top-off is under way.
    #[must_use]
    pub fn top_off_running(&self) -> bool {
        self.top.is_some() && self.state != CraftState::Idle
    }

    /// The top-off going was asked for with Make ammo now.
    #[must_use]
    pub fn top_off_manual(&self) -> bool {
        self.top.as_ref().is_some_and(|t| t.manual)
    }

    /// Combines made in the top-off going.
    #[must_use]
    pub fn top_off_made(&self) -> u32 {
        if self.top.is_some() {
            self.made
        } else {
            0
        }
    }

    /// Combines the top-off going plans.
    #[must_use]
    pub fn top_off_planned(&self) -> u32 {
        if self.top.is_some() {
            self.total
        } else {
            0
        }
    }

    // RynthAi's ChatLog. A top-off says one line when it starts and one when it stops, so the
    // crafter's own lines go to the log while one goes.
    fn chat_log(&mut self, msg: impl Into<String>) {
        let msg = msg.into();
        if self.top.is_some() || self.quiet {
            self.details.push(format!("{}: {msg}", when_low::NAME));
        } else {
            self.lines.push(msg);
        }
    }

    // RynthAi's ChatNote, a routine step. Pyreal has no Show Progress Notes, so it goes to the
    // log as RynthAi's does with that off.
    fn chat_note(&mut self, msg: impl Into<String>) {
        if self.top.is_some() || self.quiet {
            self.chat_log(msg);
        } else {
            self.details.push(msg.into());
        }
    }

    fn set_state(&mut self, state: CraftState, now: Duration) {
        self.state = state;
        self.phase_start = now;
    }

    /// RynthAi's `ProcessCrafting`, one step of the craft under way.
    pub fn process(&mut self, scene: &Scene, s: &AmmoCraft) -> Option<Out> {
        let now = scene.now;
        if !s.craft {
            if let Some(t) = self.top.as_mut() {
                t.end = Some(StopKind::Other);
            }
            if self.state != CraftState::Idle {
                self.reset(now, "Missile crafting was turned off.", false);
            }
            return None;
        }
        match self.state {
            CraftState::Idle => {
                self.idle(scene);
                None
            }
            CraftState::Evaluating => self.evaluate(scene, s),
            CraftState::Combining => self.combine(scene),
            CraftState::Equipping => self.equip(scene),
        }
    }

    /// The launcher in hand and its kind. RynthAi reads the launcher's ammunition type when
    /// known, else its name.
    fn launcher_kind(&mut self, scene: &Scene) -> Option<Kind> {
        let Some(l) = scene.launcher.as_ref() else {
            self.launcher_type = 0;
            return None;
        };
        self.launcher_type = l.ammo;
        Some(if l.ammo != 0 {
            Kind::of_type(l.ammo)
        } else {
            Kind::of_name(&l.name)
        })
    }

    fn resolve_kind(&mut self, scene: &Scene) -> Kind {
        if let Some(k) = self.launcher_kind(scene) {
            self.last_kind = k;
            return k;
        }
        self.last_kind
    }

    /// Loose ammunition for the launcher. By its name, unless its own type is one the launcher
    /// can't shoot, or an item for the ammunition slot whose type fits the launcher's, or that has
    /// no type.
    fn is_loose_ammo(&self, item: &Item, kind: Kind) -> bool {
        if recipes::is_loose_ammo_name(&item.name, kind) {
            return item.kind == 0 || self.launcher_type == 0 || item.kind == self.launcher_type;
        }
        if !item.slot {
            return false;
        }
        if item.kind == 0 {
            return true;
        }
        if self.launcher_type != 0 {
            item.kind == self.launcher_type
        } else {
            Kind::of_type(item.kind) == kind
        }
    }

    fn has_wielded_ammo(&self, scene: &Scene, kind: Kind) -> bool {
        scene
            .items
            .iter()
            .any(|i| i.held && self.is_loose_ammo(i, kind))
    }

    fn count_ammo(&self, scene: &Scene, kind: Kind, only: &str) -> u32 {
        scene
            .items
            .iter()
            .filter(|i| self.is_loose_ammo(i, kind))
            .filter(|i| only.is_empty() || super::same_ammo(&i.name, only))
            .map(|i| i.count.max(1))
            .sum()
    }

    /// The best loose ammunition carried: the kind crafted more of, else the first of the best
    /// rank.
    fn best_ammo<'a>(&self, scene: &'a Scene, kind: Kind) -> Option<&'a Item> {
        let mut best: Option<(&Item, u32)> = None;
        for item in &scene.items {
            if !self.is_loose_ammo(item, kind) {
                continue;
            }
            if !self.craft_kind.is_empty() && super::same_ammo(&item.name, &self.craft_kind) {
                return Some(item);
            }
            let pri = recipes::output_rank(&item.name, kind);
            if pri > best.map_or(0, |(_, p)| p) {
                best = Some((item, pri));
            }
        }
        best.map(|(i, _)| i)
    }

    // ── Idle ───────────────────────────────────────────────────────────────

    fn idle(&mut self, scene: &Scene) {
        let now = scene.now;
        if self.last_check.is_some_and(|t| now < t + CHECK_EVERY) || scene.swap || scene.quiver {
            return;
        }
        self.last_check = Some(now);
        let Some(kind) = self.launcher_kind(scene) else {
            return;
        };
        self.last_kind = kind;
        if self.has_wielded_ammo(scene, kind) {
            return;
        }
        self.chat_note(format!(
            "No {} is in the ammunition slot, so the pack is looked at.",
            kind.noun(1)
        ));
        self.set_state(CraftState::Evaluating, now);
    }

    // ── Evaluating ─────────────────────────────────────────────────────────

    fn evaluate(&mut self, scene: &Scene, s: &AmmoCraft) -> Option<Out> {
        let now = scene.now;
        let kind = self.resolve_kind(scene);
        let tier = s.tier();
        let names = || scene.items.iter().map(|i| i.name.as_str());
        // Fletching can't be used untrained. Past that, the recipe's difficulty against the
        // buffed skill decides, as a failed combine destroys both bundles.
        let skill = scene.fletching.map_or(250, |(_, v)| v);
        let trained = scene.fletching.is_none_or(|(t, _)| t);
        let (best, too_hard) = if trained {
            recipes::best_craftable(names(), kind, skill, &tier, "")
        } else {
            (None, None)
        };
        if let (Some(b), Some(h)) = (best, too_hard) {
            self.chat_log(skipped_for_skill(h, b, skill));
        }
        // More of the kind the launcher was shooting comes first: carried, then made. In a fight
        // none is made, and it is made between fights.
        let wanted = scene.kind_wanted.as_str();
        if !wanted.is_empty() {
            let mut loose = scene.items.iter().filter(|i| self.is_loose_ammo(i, kind));
            if let Some(more) = loose.find(|i| super::same_ammo(&i.name, wanted)) {
                self.equip_target = more.id;
                self.chat_note(format!("Wielding {}.", more.name));
                self.set_state(CraftState::Equipping, now);
                return None;
            }
            let again = if trained && !scene.fight {
                recipes::best_craftable(names(), kind, skill, &tier, wanted).0
            } else {
                None
            };
            if let Some(r) = again.filter(|r| pairs_carried(r, scene) > 0) {
                wanted.clone_into(&mut self.craft_kind);
                let other = scene.items.iter().any(|i| self.is_loose_ammo(i, kind));
                return self.start_crafting(scene, r, other, 0);
            }
        }
        let existing = self.best_ammo(scene, kind).cloned();
        let existing_rank = existing
            .as_ref()
            .map_or(0, |i| recipes::output_rank(&i.name, kind));
        if let Some(b) = best.filter(|b| b.rank > existing_rank) {
            // In a fight better ammunition waits, and the ammunition carried goes on now.
            match existing.as_ref() {
                Some(e) if scene.fight => self.chat_note(format!(
                    "A fight is on, so {} is wielded now in place of crafting {}.",
                    e.name, b.output
                )),
                _ => return self.start_crafting(scene, b, existing.is_some(), 0),
            }
        }
        if let Some(e) = existing {
            self.equip_target = e.id;
            self.chat_note(format!("Wielding {}.", e.name));
            self.set_state(CraftState::Equipping, now);
            return None;
        }
        if let Some(b) = best {
            return self.start_crafting(scene, b, false, 0);
        }
        // No ammunition at all, and only bundles the skill check calls risky. A launcher with
        // nothing to shoot can't fight, so a combine that may fail beats standing there.
        if let Some(h) = too_hard {
            self.chat_log(format!(
                "No ammunition is carried, so {} is made anyway at about {} with Fletching \
                 {skill}. A failed combine destroys both bundles.",
                h.output,
                recipes::percent(skill, h.difficulty)
            ));
            return self.start_crafting(scene, h, false, 0);
        }
        let carried = if trained {
            None
        } else {
            match recipes::best_craftable(names(), kind, 0, &tier, "") {
                (None, carried) => carried,
                (Some(_), _) => None,
            }
        };
        if let Some(c) = carried {
            self.reset(
                now,
                &format!(
                    "No ammunition is carried, and Fletching is untrained, so the bundles for {} \
                     can't be combined.",
                    c.output
                ),
                false,
            );
        } else if !tier.is_empty() {
            self.reset(
                now,
                &format!("Out of ammunition and {tier} bundles. Crafting is limited to {tier}."),
                false,
            );
        } else {
            self.reset(
                now,
                "There is no ammunition and there are no bundles.",
                false,
            );
        }
        None
    }

    /// `pairs` is a top-off's count of combines. 0 is the empty slot's, two at most.
    fn start_crafting(
        &mut self,
        scene: &Scene,
        recipe: &'static Recipe,
        upgrade: bool,
        pairs: u32,
    ) -> Option<Out> {
        let now = scene.now;
        self.upgrade = upgrade;
        self.recipe = Some(recipe);
        self.pending.clear();
        self.made = 0;
        self.all_done = false;
        self.peace_sent = false;
        // The wait for peace mode counts from the first ask.
        self.peace_asked_at = now;
        let peace = self.try_peace(scene);
        let heads: Vec<&Item> = scene
            .items
            .iter()
            .filter(|i| recipe.is_head(&i.name))
            .collect();
        let shafts: Vec<&Item> = scene
            .items
            .iter()
            .filter(|i| recipe.is_shaft(&i.name))
            .collect();
        let (Some(head), Some(shaft)) = (heads.first(), shafts.first()) else {
            let why = format!(
                "There are no bundles for {} ({} head stacks and {} shaft stacks).",
                recipe.output,
                heads.len(),
                shafts.len()
            );
            self.reset(now, &why, false);
            return peace;
        };
        if !fits(head, shaft, scene.room) {
            let why = format!("A free pack slot is required for the {}.", recipe.output);
            self.reset(now, &why, false);
            return peace;
        }
        let count = if pairs > 0 {
            pairs
        } else {
            2.min(head.count.min(shaft.count)).max(1)
        };
        // The same ids each time, as the server takes one from each stack.
        for _ in 0..count {
            self.pending.push_back((head.id, shaft.id));
        }
        self.total = count;
        if let Some((h, sh)) = self.pending.pop_front() {
            self.head = h;
            self.shaft = sh;
        }
        self.chat_note(format!("Crafting {}, {}.", recipe.output, combines(count)));
        self.status = format!("Crafting {}.", recipe.output);
        self.last_apply = None;
        self.set_state(CraftState::Combining, now);
        peace
    }

    /// Asks for peace mode until it goes out. One the client refuses is asked again.
    fn try_peace(&mut self, scene: &Scene) -> Option<Out> {
        if self.peace_sent {
            return None;
        }
        self.peace_sent = true;
        if scene.in_peace {
            return None;
        }
        Some(Out::Peace)
    }

    /// The peace mode asked for was refused before it went out.
    pub fn peace_refused(&mut self) {
        self.peace_sent = false;
    }

    // ── Combining ──────────────────────────────────────────────────────────

    fn combine(&mut self, scene: &Scene) -> Option<Out> {
        let now = scene.now;
        // A top-off never holds the character into a fight, a launcher swap or out of peace
        // mode. It stops at once, and a combine already sent finishes on the server.
        if self.top.is_some() {
            let danger = if scene.fight {
                "a fight began"
            } else if scene.swap {
                "a launcher swap began"
            } else if self.peace_sent && !scene.in_peace {
                "the character left peace mode"
            } else {
                ""
            };
            if !danger.is_empty() {
                self.stop_top_off(now, danger, StopKind::Danger);
                return None;
            }
        }
        // In a fight, with ammunition to shoot, stop holding combat and wield the best carried.
        if !self.all_done && (self.upgrade || self.made > 0) && scene.fight {
            let making = self.recipe.map_or("ammunition", |r| r.output);
            let line = format!(
                "A fight is on, so crafting {making} stopped after {} and the ammunition \
                 carried is wielded.",
                combines(self.made)
            );
            self.chat_note(line);
            self.pending.clear();
            self.recipe = None;
            self.upgrade = false;
            self.equip_target = 0;
            self.set_state(CraftState::Equipping, now);
            return None;
        }
        if self.all_done {
            // A top-off wields only into an empty slot, and the ammunition there stays.
            if self.top.is_some() && self.slot_filled(scene) {
                self.reset(now, "Done.", false);
                return None;
            }
            if let Some(r) = self.recipe {
                self.status = format!("Wielding {}.", r.output);
            }
            self.equip_target = 0;
            self.set_state(CraftState::Equipping, now);
            return None;
        }
        if now.saturating_sub(self.phase_start) > CRAFT_TIMEOUT {
            let failed = self.top.as_ref().map_or(0, |t| t.failed);
            if self.top.is_some() && (self.made > 0 || failed > 0) {
                let why = format!(
                    "the next combine had no answer after {}",
                    combines(self.made + failed)
                );
                if let Some(t) = self.top.as_mut() {
                    t.why = why;
                }
                if self.made == 0 || self.slot_filled(scene) {
                    self.reset(now, "A combine timed out.", false);
                    return None;
                }
                self.equip_target = 0;
                self.set_state(CraftState::Equipping, now);
            } else if self.made > 0 {
                self.chat_log(format!(
                    "No answer after {}. Wielding what was made.",
                    combines(self.made)
                ));
                self.equip_target = 0;
                self.set_state(CraftState::Equipping, now);
            } else {
                self.reset(
                    now,
                    "A combine timed out with no answer from the server.",
                    false,
                );
            }
            return None;
        }
        // Peace mode is asked for until it goes out, within its wait. Past the wait the combine
        // goes anyway.
        if !self.peace_sent && now.saturating_sub(self.peace_asked_at) < PEACE_WAIT_MOST {
            if let Some(out) = self.try_peace(scene) {
                return Some(out);
            }
        }
        if self
            .last_apply
            .is_none_or(|t| now.saturating_sub(t) >= APPLY_RETRY)
        {
            let output = self.recipe.map_or("ammunition", |r| r.output).to_owned();
            let of = |id: u32| scene.items.iter().find(|i| i.id == id);
            if let (Some(h), Some(sh)) = (of(self.head), of(self.shaft)) {
                if !fits(h, sh, scene.room) {
                    let why = format!("a free pack slot is required for the {output}");
                    self.stop_for_room(now, &why);
                    return None;
                }
            }
            self.last_apply = Some(now);
            self.status = format!(
                "Combining for {output}, {} of {}.",
                self.made + 1,
                self.total
            );
            return Some(Out::Combine {
                head: self.head,
                shaft: self.shaft,
                output,
            });
        }
        None
    }

    /// The pack filled on the way: a top-off ends, and the empty slot's craft wields what it made.
    fn stop_for_room(&mut self, now: Duration, why: &str) {
        if self.top.is_some() {
            let kind = if self.made > 0 {
                StopKind::Finished
            } else {
                StopKind::Refused
            };
            self.stop_top_off(now, why, kind);
        } else if self.made > 0 {
            self.pending.clear();
            self.all_done = true;
        } else {
            self.reset(now, &format!("{}.", capital(why)), false);
        }
    }

    /// The combine was not sent (RynthAi's UseObjectOn returning false).
    pub fn combine_refused(&mut self, now: Duration, why: &str) {
        self.chat_log(
            format!(
                "The combine of 0x{:08X} on 0x{:08X} was not sent. {}",
                self.head,
                self.shaft,
                capital(why.trim_end_matches('.'))
            ) + ".",
        );
        self.last_apply = Some(now);
    }

    /// The game's chat line, read while a combine is waited for (RynthAi's `HandleChat`).
    pub fn hear(&mut self, now: Duration, text: &str) {
        if self.state != CraftState::Combining || text.is_empty() {
            return;
        }
        let lower = text.to_lowercase();
        let made = lower.contains("you make");
        // A top-off counts a failed combine and goes on with the next. The empty slot's craft
        // reads no failures and waits for its timeout.
        let failed = self.top.is_some() && !made && lower.contains("you fail to make");
        if !made && !failed {
            return;
        }
        if made {
            self.made += 1;
        } else if let Some(t) = self.top.as_mut() {
            t.failed += 1;
        }
        if self.top.is_some() {
            // Each combine of a top-off has its own timeout.
            self.phase_start = now;
        }
        if made {
            self.chat_note(format!("Combine {} of {} made.", self.made, self.total));
        } else {
            let n = self.top.as_ref().map_or(0, |t| t.failed);
            self.chat_log(format!("A combine failed, {n} so far."));
        }
        if let Some((h, sh)) = self.pending.pop_front() {
            self.head = h;
            self.shaft = sh;
            self.last_apply = None;
            if let Some(r) = self.recipe {
                self.status = format!("Crafting {}, combine {}.", r.output, self.made + 1);
            }
        } else {
            self.all_done = true;
        }
    }

    // ── Equipping ──────────────────────────────────────────────────────────

    fn equip(&mut self, scene: &Scene) -> Option<Out> {
        let now = scene.now;
        if now.saturating_sub(self.phase_start) < EQUIP_DELAY {
            return None;
        }
        let mut target = self.equip_target;
        if target == 0 {
            let kind = self.resolve_kind(scene);
            if let Some(a) = self.best_ammo(scene, kind) {
                target = a.id;
            }
        }
        if target != 0 {
            let name = scene
                .items
                .iter()
                .find(|i| i.id == target)
                .map_or_else(|| format!("0x{target:08X}"), |i| i.name.clone());
            if !self.note_equip_sent(target, now) {
                let why = format!(
                    "The server didn't wield {name} after {MAX_EQUIP_REPEATS} tries, so the \
                     ammunition is left alone for {} minutes.",
                    EQUIP_IGNORED_BACKOFF.as_secs() / 60
                );
                self.reset(now, &why, false);
                self.equip_repeats = 0;
                self.last_check = Some(now + EQUIP_IGNORED_BACKOFF - CHECK_EVERY);
                return None;
            }
            self.last_equip_at = Some(now);
            self.chat_note(format!("Wielded the ammunition 0x{target:08X}."));
            let done = match self.recipe {
                Some(r) => format!("Done with {}.", r.output),
                None => "Done with the ammunition.".to_owned(),
            };
            self.reset(now, &done, true);
            return Some(Out::Wield { id: target, name });
        }
        if now.saturating_sub(self.phase_start) < CRAFT_TIMEOUT {
            let what = self.recipe.map_or_else(
                || self.last_kind.noun(2).to_owned(),
                |r| r.output.to_owned(),
            );
            self.status = format!("Waiting for {what} to show up.");
            return None;
        }
        self.chat_log("No ammunition was found to wield.");
        self.reset(now, "No ammunition showed up to wield.", false);
        None
    }

    /// Counts a wield about to go out. False once the same item went out
    /// [`MAX_EQUIP_REPEATS`] times within [`EQUIP_REPEAT_WINDOW`].
    fn note_equip_sent(&mut self, id: u32, now: Duration) -> bool {
        match self.last_equip_sent {
            Some((last, at)) if last == id && now.saturating_sub(at) < EQUIP_REPEAT_WINDOW => {
                self.equip_repeats += 1;
            }
            _ => self.equip_repeats = 1,
        }
        self.last_equip_sent = Some((id, now));
        self.equip_repeats <= MAX_EQUIP_REPEATS
    }

    fn slot_filled(&mut self, scene: &Scene) -> bool {
        let kind = self.resolve_kind(scene);
        self.has_wielded_ammo(scene, kind)
    }

    fn reset(&mut self, now: Duration, reason: &str, routine: bool) {
        if self.top.is_some() {
            self.finish_top_off(now, reason);
        } else if self.state != CraftState::Idle || reason.to_lowercase().contains("bundle") {
            if routine {
                self.chat_note(reason);
            } else {
                self.chat_log(reason);
            }
        }
        reason.clone_into(&mut self.status);
        self.state = CraftState::Idle;
        self.recipe = None;
        self.head = 0;
        self.shaft = 0;
        self.equip_target = 0;
        self.craft_kind.clear();
        self.all_done = false;
        self.made = 0;
        self.total = 0;
        self.upgrade = false;
        self.pending.clear();
    }

    // ── Make ammo when low ─────────────────────────────────────────────────

    /// The launcher in hand, the ammunition carried for it and what a top-off would make.
    pub fn look_top_off(&mut self, scene: &Scene, s: &AmmoCraft) -> Look {
        let look = self.look(scene, s, "");
        self.last_look = Some(look.clone());
        look
    }

    /// An `only` that is not empty counts and makes only the ammunition of that name.
    fn look(&mut self, scene: &Scene, s: &AmmoCraft, only: &str) -> Look {
        let Some(kind) = self.launcher_kind(scene) else {
            return Look {
                launcher: false,
                kind: self.last_kind,
                carried: 0,
                wielded: false,
                recipe: None,
                combines: 0,
                pack_why: "there is no bow, crossbow or atlatl in hand".into(),
                skip_note: String::new(),
            };
        };
        self.last_kind = kind;
        let carried = self.count_ammo(scene, kind, only);
        let wielded = self.has_wielded_ammo(scene, kind);
        let mut look = Look {
            launcher: true,
            kind,
            carried,
            wielded,
            recipe: None,
            combines: 0,
            pack_why: String::new(),
            skip_note: String::new(),
        };
        if scene.fletching.is_some_and(|(t, _)| !t) {
            look.pack_why = "Fletching is untrained".into();
            return look;
        }
        let skill = scene.fletching.map_or(250, |(_, v)| v);
        let tier = s.tier();
        let names = scene.items.iter().map(|i| i.name.as_str());
        let (best, too_hard) = recipes::best_craftable(names, kind, skill, &tier, only);
        let Some(best) = best else {
            look.pack_why = match too_hard {
                Some(h) => format!(
                    "{} is about {} with Fletching {skill}, under the 90% line, and a failed \
                     combine destroys both bundles",
                    h.output,
                    recipes::percent(skill, h.difficulty)
                ),
                None if !tier.is_empty() => format!(
                    "no heads and shafts for {tier} {} are carried, and Ammo to make is {tier} \
                     only",
                    kind.noun(2)
                ),
                None => format!("no heads and shafts for {} are carried", kind.noun(2)),
            };
            return look;
        };
        let pairs = pairs_carried(best, scene);
        look.recipe = Some(best);
        look.combines = pairs;
        if pairs == 0 {
            look.pack_why = if scene.room == Some(0) {
                format!("a free pack slot is required for the {}", best.output)
            } else {
                format!("there are no bundles for {}", best.output)
            };
        }
        if let Some(h) = too_hard {
            look.skip_note = skipped_for_skill(h, best, skill);
        }
        look
    }

    /// Starts a top-off toward `target`, once the caller found it safe. `why` is the start
    /// line's reason ("under 100"). An `only` that is not empty makes only the ammunition of that
    /// name, which `target` then counts alone. Ok with what goes out first, or why not.
    ///
    /// # Errors
    /// Why it can't start, as a clause.
    pub fn start_top_off(
        &mut self,
        scene: &Scene,
        s: &AmmoCraft,
        target: u32,
        manual: bool,
        why: &str,
        only: &str,
    ) -> Result<Option<Out>, String> {
        if !s.craft {
            return Err("Enable Missile Crafting is off".into());
        }
        if self.state != CraftState::Idle {
            return Err("ammo crafting is already under way".into());
        }
        if scene.swap {
            return Err("a launcher swap is under way".into());
        }
        if scene.quiver {
            return Err("the Universal Quiver charm is on, so no ammunition is needed".into());
        }
        if scene.fight {
            return Err("a fight is on".into());
        }
        let look = if only.is_empty() {
            self.look_top_off(scene, s)
        } else {
            self.look(scene, s, only)
        };
        let Some(recipe) = look.recipe.filter(|_| look.launcher && look.combines > 0) else {
            return Err(look.pack_why);
        };
        if look.carried >= target {
            let are = if look.carried == 1 { "is" } else { "are" };
            return Err(format!(
                "{} {are} carried already and it makes up to {target}",
                look.kind.count(look.carried)
            ));
        }
        let yields = recipes::estimated_yield(recipe);
        let count = (target - look.carried)
            .div_ceil(yields)
            .clamp(1, MAX_TOP_OFF_COMBINES.min(look.combines).max(1));
        self.quiet = true;
        let out = self.start_crafting(scene, recipe, false, count);
        self.quiet = false;
        if self.state != CraftState::Combining {
            let why = if self.status.is_empty() {
                "the bundles couldn't be read".to_owned()
            } else {
                lower_first(self.status.trim_end_matches('.'))
            };
            return Err(why);
        }
        self.top = Some(TopOff {
            manual,
            yields,
            failed: 0,
            kind: look.kind,
            output: recipe.output.to_owned(),
            end: None,
            why: String::new(),
        });
        let mut line = format!(
            "{} has {} carried ({why}) and makes {} of {}, about {}, toward {target}.",
            when_low::NAME,
            look.kind.count(look.carried),
            combines(count),
            recipe.output,
            count * yields
        );
        if !look.skip_note.is_empty() {
            line.push(' ');
            line.push_str(&look.skip_note);
        }
        self.lines.push(line);
        Ok(out)
    }

    /// Stops the top-off going, with one summary line.
    pub fn stop_top_off(&mut self, now: Duration, why: &str, kind: StopKind) {
        let Some(t) = self.top.as_mut() else {
            return;
        };
        t.end = Some(kind);
        why.clone_into(&mut t.why);
        self.reset(now, why, false);
    }

    /// The top-off's summary line and the wait after it, before the craft is cleared.
    fn finish_top_off(&mut self, now: Duration, reason: &str) {
        let Some(t) = self.top.take() else {
            return;
        };
        let (made, planned) = (self.made, self.total);
        let kind = t.end.unwrap_or(if made > 0 {
            StopKind::Finished
        } else {
            StopKind::Refused
        });
        let mut why = if t.why.is_empty() {
            reason.trim_end_matches('.').to_owned()
        } else {
            t.why.clone()
        };
        if why.starts_with("Done") {
            why = if made >= planned {
                format!("it made the {} planned", combines(planned))
            } else {
                "it is done".to_owned()
            };
        }
        let tail = self.auto.run_ended(now, kind, made);
        let noun = t.kind.noun(2);
        let what = if made == 0 {
            "made nothing".to_owned()
        } else {
            format!(
                "made {} of {}, about {} {noun},",
                combines(made),
                t.output,
                made * t.yields
            )
        };
        // The feature's own name keeps its capital.
        if !why.starts_with(when_low::NAME) {
            why = lower_first(&why);
        }
        let mut line = format!("{} {what} and stopped because {why}.", when_low::NAME);
        if t.failed > 0 {
            line.push_str(&format!(
                " {} failed, and a failed combine destroys both bundles.",
                capital(&combines(t.failed))
            ));
        }
        line.push_str(&tail);
        self.last_summary.clone_from(&line);
        self.lines.push(line);
    }

    /// Notes a hit and a move, for no hit for 20 s and standing still.
    fn track_hurt_and_move(&mut self, world: &Observation, now: Duration) {
        if let Some(c) = world.character.as_deref() {
            let h = c.health.0;
            if self.last_health > 0 && h > 0 && h < self.last_health {
                self.hurt_at = Some(now);
            }
            self.last_health = h;
        }
        if let Some(p) = world.position {
            self.moving = self
                .pose
                .is_some_and(|was| was.cell != p.cell || distance(&was, &p) > MOVE_EPSILON);
            self.pose = Some(p);
        }
    }

    fn moved_since_start(&self, world: &Observation) -> bool {
        let (Some(start), Some(p)) = (self.start_place, world.position) else {
            return false;
        };
        (p.cell >> 16) != (start.cell >> 16) || distance(&start, &p) > MOVE_LIMIT
    }

    /// The panel's or the player's Make ammo now, checked. The line to say, and whether it
    /// worked.
    pub fn ask_make_now(&mut self, scene: &Scene, s: &AmmoCraft, radius: f64) -> (String, bool) {
        let name = "Make ammo now";
        if !s.craft {
            return (
                format!("{name} can't start because Enable Missile Crafting is off."),
                false,
            );
        }
        if self.top_off_running() {
            return (
                format!(
                    "{name} is already making ammunition, {} of {} made. /ra ammo stop stops it.",
                    self.top_off_made(),
                    combines(self.top_off_planned())
                ),
                true,
            );
        }
        if self.crafting() {
            return (
                format!(
                    "{name} can't start because ammo crafting is already under way for an \
                     empty slot."
                ),
                false,
            );
        }
        let look = self.look_top_off(scene, s);
        if !look.launcher {
            return (
                format!("{name} can't start because {}.", look.pack_why),
                false,
            );
        }
        let count = look.kind.count(look.carried);
        let Some(recipe) = look.recipe.filter(|_| look.combines > 0) else {
            return (
                format!(
                    "{name} has {count} carried, and none can be made now because {}.",
                    look.pack_why
                ),
                false,
            );
        };
        let target = s.up_to();
        if look.carried >= target {
            return (
                format!(
                    "{name} has {count} carried, already at Make up to {target}, so there is \
                     nothing to make."
                ),
                true,
            );
        }
        self.make_now_until = Some(scene.now + MAKE_NOW_WAIT);
        self.auto.look_now();
        (
            format!(
                "{name} makes {} up to {target} as soon as it is safe, with no monster within \
                 {radius:.0} m, no fight and peace mode. It waits up to {} s. /ra ammo stop \
                 stops it.",
                recipe.output,
                MAKE_NOW_WAIT.as_secs()
            ),
            true,
        )
    }

    /// The player's Stop. The line to say, empty where the summary line says it.
    pub fn stop(&mut self, now: Duration) -> String {
        if self.top_off_running() {
            self.stop_top_off(now, "you stopped it", StopKind::User);
            String::new()
        } else if self.make_now_until.take().is_some() | self.drop_unread_make() {
            "Make ammo now was canceled.".into()
        } else {
            "Nothing is making ammunition.".into()
        }
    }

    /// Logged out: the words typed are not answered on the next character.
    pub(in crate::combat) fn forget_unread(&mut self) {
        self.unread.clear();
    }

    fn drop_unread_make(&mut self) -> bool {
        let before = self.unread.len();
        self.unread.retain(|u| *u != Unread::Make);
        self.unread.len() < before
    }

    /// The setting was turned on or off by the player.
    pub fn when_low_switched(&mut self, on: bool, now: Duration) {
        self.auto_was_on = on;
        if on {
            self.auto.look_now();
        } else {
            if self.top_off_running() && !self.top_off_manual() {
                self.stop_top_off(now, "Make ammo when low was turned off", StopKind::Other);
            }
            self.auto.off();
        }
    }

    /// What Make ammo when low is doing, as a sentence.
    #[must_use]
    pub fn auto_status(&self, s: &AmmoCraft, run_going: bool) -> String {
        if self.top_off_running() {
            let mut t = format!(
                "Running, {} of {} made.",
                self.top_off_made(),
                combines(self.top_off_planned())
            );
            if self.top_off_manual() {
                t.push_str(" Make ammo now asked for it.");
            }
            return t;
        }
        if self.make_now_until.is_some() {
            return format!("Make ammo now is waiting. {}", self.auto.status());
        }
        if !s.when_low {
            return "Off.".into();
        }
        if !s.craft {
            return "Waiting because Enable Missile Crafting is off.".into();
        }
        if !run_going {
            return "Waiting because the run is stopped.".into();
        }
        self.auto.status().to_owned()
    }

    /// One look at the pack and the launcher in words (RynthAi's `AmmoLookLine`).
    #[must_use]
    pub fn look_line(look: &Look) -> String {
        if !look.launcher {
            return format!("{}.", capital(&look.pack_why));
        }
        let head = format!(
            "{} {} carried for the launcher in hand, in the quiver and pack.",
            look.kind.count(look.carried),
            if look.carried == 1 { "is" } else { "are" }
        );
        let Some(r) = look.recipe.filter(|_| look.combines > 0) else {
            return format!("{head} None can be made now because {}.", look.pack_why);
        };
        let n = if look.combines >= 1000 {
            "many combines".to_owned()
        } else {
            combines(look.combines)
        };
        format!(
            "{head} The pack makes {}, about {} a combine, with bundles for {n}.",
            r.output,
            recipes::estimated_yield(r)
        )
    }

    /// RynthAi's `TickAutoAmmo` and the empty slot's look, at the start of a tick. What the turn
    /// holds for. Looked at once a tick, so a second want in one tick holds as the first did.
    pub fn start_tick(
        &mut self,
        scene: &Scene,
        s: &AmmoCraft,
        facts: impl FnOnce() -> Facts,
        macro_off: Option<&str>,
    ) -> Hold {
        let now = scene.now;
        if let Some((at, hold)) = self.looked {
            if at == now {
                return hold;
            }
        }
        let hold = self.look_tick(scene, s, facts, macro_off);
        self.looked = Some((now, hold));
        hold
    }

    fn look_tick(
        &mut self,
        scene: &Scene,
        s: &AmmoCraft,
        facts: impl FnOnce() -> Facts,
        macro_off: Option<&str>,
    ) -> Hold {
        let now = scene.now;
        // The setting changed, by a window, a profile or a meta. Look now, or let go.
        if s.when_low != self.auto_was_on {
            self.when_low_switched(s.when_low, now);
        }
        if !s.craft && self.state != CraftState::Idle {
            return Hold::Craft;
        }
        if self.top_off_running() {
            if let Some(why) = macro_off.filter(|_| !self.top_off_manual()) {
                self.stop_top_off(now, why, StopKind::MacroOff);
                return Hold::No;
            }
            self.auto
                .running(self.top_off_made(), self.top_off_planned());
            return Hold::Craft;
        }
        let mut manual = self.make_now_until.is_some();
        if self.make_now_until.is_some_and(|t| now >= t) {
            self.make_now_until = None;
            manual = false;
            self.lines.push(format!(
                "Make ammo now gave up after {} s. {}",
                MAKE_NOW_WAIT.as_secs(),
                self.auto.status()
            ));
            if !s.when_low {
                self.auto.off();
            }
        }
        if self.state != CraftState::Idle {
            // The empty slot's craft is going and holds the turn itself.
            return Hold::Craft;
        }
        if manual || s.when_low || !self.owed.is_empty() {
            match self.auto.decide(now, facts) {
                LowStep::GoPeace => return Hold::Peace,
                LowStep::Hold => return Hold::Still,
                LowStep::Start => return Hold::Start,
                LowStep::Wait => {}
            }
        } else if self.auto.status() != "Off." {
            self.auto.off();
        }
        // The empty slot, with the run going.
        if macro_off.is_some() || !s.craft {
            return Hold::No;
        }
        self.idle(scene);
        if self.state == CraftState::Idle {
            Hold::No
        } else {
            Hold::Craft
        }
    }

    /// The kind that ran out and can be made now, looked at once a second. It is made with Make
    /// ammo when low off too.
    fn look_owed(&mut self, scene: &Scene, s: &AmmoCraft, macro_on: bool) {
        self.owed.clear();
        if scene.owed.is_empty()
            || !macro_on
            || !s.craft
            || self.make_now_until.is_some()
            || self.state != CraftState::Idle
        {
            return;
        }
        let can = match self.owed_looked {
            Some((at, can)) if scene.now < at + OWED_LOOK_EVERY => can,
            _ => {
                let more = self.look(scene, s, &scene.owed);
                let can = more.carried == 0 && more.recipe.is_some() && more.combines > 0;
                self.owed_looked = Some((scene.now, can));
                can
            }
        };
        if can {
            self.owed.clone_from(&scene.owed);
        }
    }

    /// The turn's work for what [`Self::start_tick`] decided.
    pub fn work(
        &mut self,
        hold: Hold,
        scene: &Scene,
        s: &AmmoCraft,
        world: &Observation,
    ) -> Option<Out> {
        let now = scene.now;
        match hold {
            Hold::No | Hold::Still => None,
            Hold::Peace => Some(Out::Peace),
            Hold::Start => {
                let manual = self.make_now_until.is_some();
                let owed = std::mem::take(&mut self.owed);
                let mut target = s.up_to();
                let why = if manual {
                    "Make ammo now".to_owned()
                } else if owed.is_empty() {
                    format!("under {}", s.below())
                } else {
                    // Two combines, as with an empty slot.
                    if let Some(r) = self.look(scene, s, &owed).recipe {
                        target = 2 * recipes::estimated_yield(r);
                    }
                    format!("the {owed} ran out")
                };
                match self.start_top_off(scene, s, target, manual, &why, &owed) {
                    Err(refused) => {
                        self.auto.start_refused(now, &refused);
                        if manual {
                            self.make_now_until = None;
                            self.lines
                                .push(format!("Make ammo now can't start because {refused}."));
                        }
                        None
                    }
                    Ok(out) => {
                        self.make_now_until = None;
                        self.run_started_at = Some(now);
                        self.start_place = world.position;
                        self.auto.running(0, self.top_off_planned());
                        out
                    }
                }
            }
            Hold::Craft => self.process(scene, s),
        }
    }

    /// RynthAi's `CheckAutoAmmoDanger` and the chat, every tick whoever has the turn. Stops a
    /// top-off at once on a monster within the radius, buffing or a heal line, a fight, a portal,
    /// a launcher swap, a hit since it started, or a move away from where it started.
    pub fn see(&mut self, world: &Observation, now: Duration, facts: impl FnOnce() -> Facts) {
        for line in &world.craft_lines {
            self.hear(now, line);
        }
        self.track_hurt_and_move(world, now);
        if !self.top_off_running() {
            return;
        }
        let f = facts();
        let mut why = when_low::stop_reason(&f);
        if why.is_empty()
            && self
                .hurt_at
                .is_some_and(|h| self.run_started_at.is_some_and(|r| h >= r))
        {
            why = "you were hit".into();
        }
        if why.is_empty() && self.moved_since_start(world) {
            why = "you moved".into();
        }
        if !why.is_empty() {
            self.stop_top_off(now, &why, StopKind::Danger);
        }
    }

    /// Since health last went down.
    #[must_use]
    pub fn since_hurt(&self, now: Duration) -> Option<Duration> {
        self.hurt_at.map(|h| now.saturating_sub(h))
    }

    /// The character moved since the last tick.
    #[must_use]
    pub const fn moving(&self) -> bool {
        self.moving
    }
}

/// Combines the first head and shaft stacks allow. An Infinite head is never used up.
fn pairs_carried(r: &Recipe, scene: &Scene) -> u32 {
    let head = scene.items.iter().find(|i| r.is_head(&i.name));
    let shaft = scene.items.iter().find(|i| r.is_shaft(&i.name));
    let (Some(head), Some(shaft)) = (head, shaft) else {
        return 0;
    };
    let heads = if recipes::head_is_infinite(r) {
        u32::MAX
    } else {
        head.count.max(1)
    };
    if fits(head, shaft, scene.room) {
        heads.min(shaft.count.max(1))
    } else {
        0
    }
}

/// Whether what a combine makes has a place. The last of a stack used up leaves its own slot, and
/// the server drops what doesn't fit.
fn fits(head: &Item, shaft: &Item, room: Option<u32>) -> bool {
    room != Some(0) || head.count <= 1 || shaft.count <= 1
}

fn distance(a: &Place, b: &Place) -> f32 {
    let (dx, dy, dz) = (a.x - b.x, a.y - b.y, a.z - b.z);
    (dx * dx + dy * dy + dz * dz).sqrt()
}

fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or_else(String::new, |f| {
        f.to_lowercase().chain(c).collect::<String>()
    })
}

/// The radius no monster may be within, in metres. 35, or Monster Range when that is more.
#[must_use]
pub fn safe_radius(range: f32) -> f64 {
    when_low::RADIUS.max(f64::from(range))
}

/// The nearest live monster about, in metres.
pub(in crate::combat) fn nearest_monster(world: &Observation) -> Option<f64> {
    world
        .field
        .as_deref()?
        .monsters
        .iter()
        .filter(|m| m.health != Some(0.0))
        .map(|m| f64::from(m.distance))
        .min_by(f64::total_cmp)
}

/// Why a vital is under its line, empty when none is (RynthAi's `KitVitalsWhy`).
pub(in crate::combat) fn vitals_why(world: &Observation) -> String {
    let (Some(c), Some(l)) = (world.character.as_deref(), world.vital_lines) else {
        return String::new();
    };
    let pct = |(v, most): (u32, u32)| {
        (most > 0).then(|| u32::try_from(u64::from(v) * 100 / u64::from(most)).unwrap_or(100))
    };
    if let Some(hp) = pct(c.health).filter(|hp| *hp <= l.health) {
        return format!("health is at {hp}%, with Heal At {}%", l.health);
    }
    if let Some(sp) = pct(c.stamina).filter(|sp| *sp <= l.stamina) {
        return format!("stamina is at {sp}%, with Re-stam At {}%", l.stamina);
    }
    if let Some(line) = l.mana_for(c) {
        if let Some(mp) = pct(c.mana).filter(|mp| *mp <= line) {
            return format!("mana is at {mp}%, with Get Mana At {line}%");
        }
    }
    String::new()
}

impl super::State {
    /// A fight is on (RynthAi's FightIsOn).
    fn ammo_fight(world: &Observation) -> bool {
        world.threat.fight_is_on()
    }

    /// A launcher or its ammunition is being taken up and has not shown in hand yet (RynthAi's
    /// `AmmoSwapInProgress`).
    fn ammo_swap(&self, world: &Observation) -> bool {
        let Some((id, _)) = self.taking_up else {
            return false;
        };
        world.field.as_deref().is_some_and(|f| {
            f.ammo.iter().any(|a| a.id == id)
                || f.weapons
                    .iter()
                    .any(|w| w.id == id && w.arm == super::Arm::Missile)
        })
    }

    /// Notes the kind the launcher in hand has ready.
    fn ammo_ready_seen(&mut self, world: &Observation, now: Duration) {
        let Some(f) = world.field.as_deref() else {
            return;
        };
        let Some(l) = f
            .weapons
            .iter()
            .find(|w| w.held && !w.off_hand && w.arm == super::Arm::Missile && w.ammo != 0)
        else {
            return;
        };
        if self.ammo_owed.as_ref().is_some_and(|(id, _)| *id != l.id) {
            self.ammo_owed = None;
        }
        let ready = |a: &&super::Ammo| a.held && a.kind == l.ammo && a.count > 0;
        if let Some(on) = f.ammo.iter().find(ready) {
            self.note_ammo_on(l.id, on, f, now);
        }
    }

    pub(in crate::combat) fn ammo_scene(&self, world: &Observation, now: Duration) -> Scene {
        let mut scene = Scene::of(world, now, Self::ammo_fight(world), self.ammo_swap(world));
        scene.room = self.kitting.room;
        if let Some(l) = scene.launcher.as_ref() {
            scene.kind_wanted = self.ammo_kind_of(l.id).to_owned();
            scene.owed = self.ammo_owed_for(l.id).to_owned();
        }
        scene
    }

    /// What else has the character, empty for nothing (RynthAi's `AmmoBusyWhy`).
    pub(in crate::combat) fn ammo_busy_why(
        &self,
        world: &Observation,
        scene: &Scene,
        starting: bool,
        readying: bool,
    ) -> String {
        let turn = world.turn.as_deref();
        let why = if world.buff_run.is_some()
            || matches!(
                turn,
                Some("auto-buff" | "assist-buff" | "auto-heal" | "assist-heal")
            ) {
            "buffing or healing is under way"
        } else if scene.fight || self.target.is_some() {
            "a fight is on"
        } else if world.portal_space {
            "the character is in portal space"
        } else if world.travelling {
            "a trip through a portal is under way"
        } else if matches!(turn, Some("auto-sell" | "auto-trade")) {
            "a vendor or a trade has the character"
        } else if !starting {
            ""
        } else if world.looting || turn == Some("auto-loot") {
            "looting is under way"
        } else if self.fletcher.crafting() {
            "ammunition is being crafted"
        } else if turn == Some("follow") {
            "following is under way"
        } else if turn == Some("corpse-recovery") {
            "the character is traveling back to its corpse"
        } else if !readying && world.character.as_deref().is_some_and(|c| c.busy) {
            "the client is busy"
        } else {
            ""
        };
        if !why.is_empty() {
            return why.to_owned();
        }
        if scene.swap {
            return "a launcher swap is under way".to_owned();
        }
        String::new()
    }

    /// One full look for a start (RynthAi's `AmmoStartFacts`).
    fn ammo_start_facts(&mut self, world: &Observation, scene: &Scene, macro_on: bool) -> Facts {
        let s = self.settings.ammo.clone();
        let manual = self.fletcher.make_now_until.is_some();
        let readying = self.fletcher.auto.readying();
        let owed = self.fletcher.owed.clone();
        let mut f = Facts {
            enabled: true,
            macro_on: macro_on || manual,
            below: if manual {
                s.up_to()
            } else if owed.is_empty() {
                s.below()
            } else {
                1
            },
            below_max: if manual { MAX_UP_TO } else { MAX_BELOW },
            radius: safe_radius(self.settings.range),
            ..Facts::default()
        };
        if !s.craft {
            f.idle_why = "Enable Missile Crafting is off".into();
            return f;
        }
        if !f.macro_on {
            return f;
        }
        let look = if owed.is_empty() {
            self.fletcher.look_top_off(scene, &s)
        } else {
            self.fletcher.look(scene, &s, &owed)
        };
        f.kind = look.kind;
        if !look.launcher {
            f.idle_why = look.pack_why;
            return f;
        }
        f.carried = look.carried;
        if f.carried >= f.below.clamp(1, f.below_max) {
            return f;
        }
        f.busy_why = self.ammo_busy_why(world, scene, true, readying);
        if f.busy_why.is_empty() && self.kits_under_way() {
            f.busy_why = "kit crafting is in progress".into();
        }
        f.vitals_why = vitals_why(world);
        f.nearest = nearest_monster(world);
        f.since_hurt = self.fletcher.since_hurt(scene.now);
        f.pack_why = look.pack_why;
        f.in_peace = scene.in_peace;
        f.moving = self.fletcher.moving();
        f
    }

    /// The chat, the hits and moves, and the top-off's danger check, every tick.
    pub(in crate::combat) fn ammo_see(&mut self, world: &Observation, now: Duration) {
        let scene = self.ammo_scene(world, now);
        let busy = self.ammo_busy_why(world, &scene, false, false);
        let vitals = vitals_why(world);
        let nearest = if busy.is_empty() && vitals.is_empty() {
            nearest_monster(world)
        } else {
            None
        };
        let facts = Facts {
            busy_why: busy,
            vitals_why: vitals,
            nearest,
            radius: safe_radius(self.settings.range),
            ..Facts::default()
        };
        self.fletcher.see(world, now, || facts);
        if world.field.is_some() && !self.fletcher.unread.is_empty() {
            for u in std::mem::take(&mut self.fletcher.unread) {
                let mut lines = match u {
                    Unread::Status(macro_on) => self.ammo_status_lines(&scene, macro_on),
                    Unread::Make => vec![self.ammo_ask_make(&scene).0],
                };
                self.fletcher.answers.append(&mut lines);
            }
        }
    }

    /// What the pack holds and makes, and what Make ammo when low is doing.
    fn ammo_status_lines(&mut self, scene: &Scene, macro_on: bool) -> Vec<String> {
        let s = self.settings.ammo.clone();
        let look = self.fletcher.look_top_off(scene, &s);
        vec![Fletcher::look_line(&look), self.ammo_auto_line(macro_on)]
    }

    fn ammo_ask_make(&mut self, scene: &Scene) -> (String, bool) {
        let s = self.settings.ammo.clone();
        let radius = safe_radius(self.settings.range);
        self.fletcher.ask_make_now(scene, &s, radius)
    }

    /// The start of the tick's crafting. `macro_off` says why the automatic parts don't run, for
    /// work with Auto-Combat off or the run paused, and is none with the run going.
    pub(in crate::combat) fn ammo_hold(
        &mut self,
        world: &Observation,
        now: Duration,
        macro_off: Option<&str>,
    ) -> (Hold, Scene) {
        self.ammo_ready_seen(world, now);
        let scene = self.ammo_scene(world, now);
        let s = self.settings.ammo.clone();
        self.fletcher.look_owed(&scene, &s, macro_off.is_none());
        let facts = self.ammo_start_facts(world, &scene, macro_off.is_none());
        let hold = self
            .fletcher
            .start_tick(&scene, &s, move || facts, macro_off);
        (hold, scene)
    }

    /// The turn's crafting work, as an action of `C`.
    pub(in crate::combat) fn ammo_work<C: From<crate::command::Command>>(
        &mut self,
        hold: Hold,
        scene: &Scene,
        world: &Observation,
    ) -> Option<crate::action::Action<C>> {
        let s = self.settings.ammo.clone();
        let out = self.fletcher.work(hold, scene, &s, world)?;
        let action = craft_action(&out);
        self.sent = Some(super::Sent::Craft(out));
        Some(action)
    }

    /// Why the turn is held for crafting, for the want.
    pub(in crate::combat) fn ammo_why(&self, hold: Hold) -> String {
        match hold {
            Hold::No => String::new(),
            Hold::Still | Hold::Peace | Hold::Start => "Getting ready to make ammunition.".into(),
            Hold::Craft => {
                if self.fletcher.top_off_running() {
                    "Making ammunition while it is low.".into()
                } else {
                    "Crafting ammunition for the launcher in hand.".into()
                }
            }
        }
    }

    /// An answer to the crafter's own action.
    pub(in crate::combat) fn ammo_answered(
        &mut self,
        out: &Out,
        answer: &crate::activity::Answer,
        now: Duration,
    ) {
        if let crate::activity::Answer::Refused(why) = answer {
            match out {
                Out::Peace => self.fletcher.peace_refused(),
                Out::Combine { .. } => self.fletcher.combine_refused(now, why),
                Out::Wield { .. } => {}
            }
        }
    }

    /// What the line for a launcher with nothing to shoot adds while crafting is on.
    pub(in crate::combat) fn crafting_will_try(&self) -> &'static str {
        if self.settings.ammo.craft {
            " Missile crafting will try to make some."
        } else {
            ""
        }
    }

    /// Make ammo now or its top-off is waiting or going.
    pub(in crate::combat) fn ammo_asked(&self) -> bool {
        self.fletcher.make_now_until.is_some()
            || self.fletcher.top_off_running()
            || !self.fletcher.unread.is_empty()
    }
}

/// What the windows show of the crafter.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AmmoView {
    /// The ammunition carried for the launcher in hand, in a sentence.
    pub carried: String,
    /// What the pack makes, or why none can be made, in a sentence.
    pub makes: String,
    /// What Make ammo when low is doing.
    pub status: String,
    /// The last top-off's summary line, empty for none.
    pub last: String,
    /// A top-off is going, or Make ammo now waits for one.
    pub running: bool,
}

impl super::CombatHandle {
    /// Make ammo now or its top-off is waiting or going, so the client reads the field and the
    /// chat with Auto-Combat off.
    #[must_use]
    pub fn ammo_asked(&self) -> bool {
        self.s.borrow().ammo_asked()
    }

    /// A craft is under way (RynthAi's `IsCrafting`), which a meta switch waits for.
    #[must_use]
    pub fn crafting(&self) -> bool {
        self.s.borrow().fletcher.crafting()
    }

    /// `/ra ammo status` says what the pack holds and makes, and what Make ammo when low is doing.
    /// `macro_on` is the run going with Auto-Combat on.
    #[must_use]
    pub fn ammo_status(&self, world: &Observation, now: Duration, macro_on: bool) -> Vec<String> {
        let mut st = self.s.borrow_mut();
        let scene = st.ammo_scene(world, now);
        st.ammo_status_lines(&scene, macro_on)
    }

    /// `/ra ammo status`, or `make`, typed while nothing reads the weapons and the pack: they are
    /// read for it, and the answer comes with [`Self::take_kit_lines`].
    pub fn ammo_ask_unread(&self, make: bool, macro_on: bool) {
        let ask = if make {
            Unread::Make
        } else {
            Unread::Status(macro_on)
        };
        let unread = &mut self.s.borrow_mut().fletcher.unread;
        if !unread.contains(&ask) {
            unread.push(ask);
        }
    }

    /// `/ra ammo auto status` says Make ammo when low in one line.
    #[must_use]
    pub fn ammo_auto_line(&self, macro_on: bool) -> String {
        self.s.borrow().ammo_auto_line(macro_on)
    }

    /// `/ra ammo make` and the Make ammo now button. The line to say, and whether it worked.
    #[must_use]
    pub fn ammo_make_now(&self, world: &Observation, now: Duration) -> (String, bool) {
        let mut st = self.s.borrow_mut();
        let scene = st.ammo_scene(world, now);
        st.ammo_ask_make(&scene)
    }

    /// Whether the pack's bundles make ammunition for the launcher in hand with Enable Missile
    /// Crafting on, by the same rules as Make ammo when low.
    #[must_use]
    pub fn ammo_from_bundles(&self, world: &Observation, now: Duration) -> bool {
        let mut st = self.s.borrow_mut();
        let s = st.settings.ammo.clone();
        if !s.craft {
            return false;
        }
        let scene = st.ammo_scene(world, now);
        !scene.quiver && st.fletcher.look(&scene, &s, "").combines > 0
    }

    /// `/ra ammo stop` and the Stop button. The line to say, empty where the top-off's summary
    /// line says it.
    #[must_use]
    pub fn ammo_stop(&self, now: Duration) -> String {
        self.s.borrow_mut().fletcher.stop(now)
    }

    /// A line or the setting changed, so Make ammo when low looks on its next tick.
    pub fn ammo_look_now(&self) {
        self.s.borrow_mut().fletcher.auto.look_now();
    }

    /// What the windows show.
    #[must_use]
    pub fn ammo_view(&self, world: &Observation, now: Duration, macro_on: bool) -> AmmoView {
        let mut st = self.s.borrow_mut();
        let scene = st.ammo_scene(world, now);
        let s = st.settings.ammo.clone();
        let look = st.fletcher.look_top_off(&scene, &s);
        let line = Fletcher::look_line(&look);
        let (carried, makes) = match line.split_once(". ") {
            Some((a, b)) if look.launcher => (format!("{a}."), b.to_owned()),
            _ => (line, String::new()),
        };
        AmmoView {
            carried,
            makes,
            status: st.fletcher.auto_status(&s, macro_on),
            last: st.fletcher.last_summary.clone(),
            running: st.ammo_asked(),
        }
    }
}

impl super::State {
    /// Make ammo when low in one line (RynthAi's `AmmoAutoStatusLine`).
    fn ammo_auto_line(&self, macro_on: bool) -> String {
        let s = &self.settings.ammo;
        format!(
            "{} is {}, under {} and making up to {}, with no monster within {:.0} m. {} \
             /ra ammo auto on or off switches it.",
            when_low::NAME,
            if s.when_low { "on" } else { "off" },
            s.below(),
            s.up_to(),
            safe_radius(self.settings.range),
            self.fletcher.auto_status(s, macro_on)
        )
    }
}

/// The action for what the crafter sends.
fn craft_action<C: From<crate::command::Command>>(out: &Out) -> crate::action::Action<C> {
    use crate::action::{Action, ActionKind};
    use crate::command::Command;
    use pyreal_plugin_api::AutoDomain;
    let (kind, command, what) = match out {
        Out::Peace => (
            ActionKind::Mode,
            Command::Fight(false),
            "to peace, to make ammunition".to_owned(),
        ),
        Out::Combine {
            head,
            shaft,
            output,
        } => (
            ActionKind::Use,
            Command::UseOn {
                item: *head,
                target: *shaft,
            },
            format!("combining heads and shafts for {output}"),
        ),
        Out::Wield { id, name } => (
            ActionKind::Use,
            Command::Wield(*id),
            format!("wielding the {name} made"),
        ),
    };
    Action::command(kind, Some(AutoDomain::Combat), C::from(command), what)
}

#[cfg(test)]
mod tests;
