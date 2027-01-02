//! The automation engine (`pyreal-automation`) in the game: its world is this frame's session,
//! its actions go through the host's own action queue (so they are settled as a plugin's are),
//! and its log opens for each character at login.
//!
//! Each frame the host builds an [`Observation`] from the frame (the character's spells, buffs,
//! skills, components and worn items read from the object model, and for Auto-Loot and Auto-Sell
//! the [`inventory`]), ticks the controller, and turns the commands it sent into the host's
//! actions and movements. The Automation window reads [`Native::status`] and its requests come
//! back through [`Native::ask`].
//!
//! Auto-Combat reads the fights' typed events ([`crate::combat_events`]) and the [`combat`]
//! field: the monsters about, the weapons carried and the combat spells known. It picks its
//! damage by the [`weakness`] tables, which learn from the character's own blows.
//!
//! Follow and Assist finds its leader among the fellows and the player's characters in the other
//! clients on the machine: each client says where its character is, its vitals and its buffs on
//! the host's local peers once a second, under the name [`NATIVE`], which no plugin hears.
//!
//! Every other switch, the rows' toggles and the pause are kept per character too ([`kept`]):
//! asked again through the gate at the next login, all off after Stop All or Panic, and paused
//! after the watchdog's stop.
//!
//! The buyer's side of a shop window between two Pyreal clients runs here too
//! ([`shop`](mod@shop)), hiding its compact lines from chat.

pub mod active_gear;
pub mod ammo_words;
mod areas;
pub mod auto_vendor;
pub mod autotrade;
pub mod away;
pub mod buff_bot;
mod camp;
pub mod cast_warning;
pub mod combat;
pub mod crafting;
mod deaths;
pub mod diag;
pub mod dirty_fighting;
pub mod dun_explore;
pub mod dun_hunt;
mod dun_nav_to;
pub mod dun_patrol;
pub mod dun_routes;
pub mod dun_sidecar;
pub mod end_rules;
pub mod fellow;
pub mod files;
pub mod following;
pub mod hazard_words;
pub mod hunt;
pub mod hunt_words;
pub mod inventory;
pub mod items;
pub mod kept;
pub mod knobs;
pub mod loot_edit;
mod meta_cast;
pub mod meta_cmds;
pub mod meta_edit;
pub mod meta_schedule;
pub mod metas;
pub mod metawords;
pub mod navwords;
mod pack_fill;
mod packs_here;
pub mod per_day_file;
pub mod pets;
mod pickup;
pub mod ra_words;
pub mod recall;
pub mod route_edit;
pub mod rynth_sort;
pub mod scribe;
pub mod shop;
pub(crate) mod stance_hold;
mod threads;
pub mod through_doors;
pub mod timed;
pub mod tinkering;
pub mod trade_shop;
pub mod trip_again;
mod walks;
pub mod weakness;

use crate::trace::cat_log;
use pyreal_plugin_api::LogCat;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use pyreal_assets::tables::{SpellBase, SpellTable};
use pyreal_automation::{
    follow_and_assist, Action, ActionId, ActionKind, Aim, AutoBuff, AutoHeal, AutoSell, Automation,
    Body, BuffSettings, Catalogue, Character, Clock, Command, Effect, FamilyKey, FollowSettings,
    HealSettings, InputKind, Item, KitRules, Log, ManaSource, Mark, Mate, MateBuff, Method,
    Observation, Party, Place, Restorative, RestorativeKind, RynthLoot, School, Settings, Signal,
    Skill, Spell, Spellbook, Stance, Status, Vital, VitalEffect, VitalSpell, Vitals, World,
};
use pyreal_client_runtime::frame_hook::HookFrame;
use pyreal_plugin_api::{BotFeature, PolicyOrigin, Value, WorldPolicy};
use pyreal_primitives::{CellId, Frame, ObjectId, Position, Quat, Vec3};
use pyreal_rules::slots::loc;

use crate::peers::PeerMessage;
use pyreal_rules::weenie::item_type;

/// The engine's clock in the game: the frame clock, which a replay simulates, plus the real time
/// since the frame began, so a tick's work budget still runs out in real time. It never goes
/// back. The time of day for the log is the machine's, in its own time zone.
#[derive(Debug)]
pub struct FrameClock {
    state: std::sync::Mutex<(f64, std::time::Instant, Duration)>,
    utc_offset_secs: i32,
    /// For a run on a simulated clock: the time of day at frame time 0, so the log's times
    /// follow the frames.
    wall_start_ms: Option<u64>,
    /// The frame time alone, with no real time added, so a run gives the same result at any pace.
    steady: std::sync::atomic::AtomicBool,
}

impl FrameClock {
    #[must_use]
    pub fn new(utc_offset_secs: i32) -> Self {
        Self {
            state: std::sync::Mutex::new((0.0, std::time::Instant::now(), Duration::ZERO)),
            utc_offset_secs,
            wall_start_ms: None,
            steady: std::sync::atomic::AtomicBool::new(false),
        }
    }

    /// The same, its time of day `start_ms` at frame time 0 and following the frames after.
    #[must_use]
    pub fn simulated(start_ms: u64, utc_offset_secs: i32) -> Self {
        Self {
            wall_start_ms: Some(start_ms),
            ..Self::new(utc_offset_secs)
        }
    }

    /// Read the frame time alone from now on (`on`), as a simulation at any pace needs.
    pub fn set_steady(&self, on: bool) {
        self.steady.store(on, std::sync::atomic::Ordering::Relaxed);
    }

    /// A frame began at `secs` of the frame clock.
    pub fn set_frame(&self, secs: f64) {
        let mut s = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        s.0 = secs.max(0.0);
        s.1 = std::time::Instant::now();
    }
}

impl Clock for FrameClock {
    fn now(&self) -> Duration {
        let mut s = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let real = if self.steady.load(std::sync::atomic::Ordering::Relaxed) {
            Duration::ZERO
        } else {
            s.1.elapsed()
        };
        let t = Duration::from_secs_f64(s.0) + real;
        s.2 = s.2.max(t);
        s.2
    }

    fn wall(&self) -> pyreal_automation::WallTime {
        if let Some(start) = self.wall_start_ms {
            let since = u64::try_from(self.now().as_millis()).unwrap_or(u64::MAX);
            return pyreal_automation::WallTime {
                unix_ms: start.saturating_add(since),
                utc_offset_secs: self.utc_offset_secs,
            };
        }
        let unix_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
        pyreal_automation::WallTime {
            unix_ms,
            utc_offset_secs: self.utc_offset_secs,
        }
    }
}

/// The name the engine's actions are queued under in the host's action queue: no plugin's id
/// can be it (ids have no spaces).
pub const NATIVE: &str = "native automation";

/// What the player asked of the engine from the Automation window or a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    Pause,
    /// A typed stop command, or the meta's (`by_meta`): a pause whose line says who asked
    /// (RynthAi's MacroStopWho).
    PauseByCommand {
        by_meta: bool,
    },
    /// Pause for this many seconds; it resumes by itself.
    PauseFor(u32),
    Resume,
    StopAll,
    Panic,
    Switch(BotFeature, bool),
    /// A toggle on a feature's row pressed in or out, by its place on the row.
    Toggle(BotFeature, u8, bool),
    /// RynthAi's one navigation switch, typed: see [`following`].
    Navigation(bool),
    /// The player ended navigation: Hunting a route off, with no route or patrol kept.
    EndNavigation,
}

/// The engine's world in the game: what the frame said, filled before each tick, and what the
/// engine asked for, carried out after it.
#[derive(Debug)]
pub struct ClientWorld {
    policy: WorldPolicy,
    origin: PolicyOrigin,
    obs: Observation,
    next_id: u64,
    /// Actions sent this tick, to be queued in the host.
    pub(crate) outbox: Vec<(ActionId, Action<Command>)>,
    pub(crate) halted: bool,
    /// The halt stops the engine's action in flight for another, or ends the fight for a pause or
    /// a stop: its attack is aborted too.
    pub(crate) cancelled: bool,
    /// The engine's actions that had no answer in its time, for the host's queue to let go of.
    pub(crate) timed_out: Vec<ActionId>,
    pub(crate) peace: bool,
    pub(crate) told: Vec<String>,
    pub(crate) log_out: bool,
    /// The watchdog asked to get unstuck, or to go back to a place.
    pub(crate) unstick: bool,
    pub(crate) go_to: Option<Place>,
    /// The engine turns to a stuck cast's target, or jumps to break the cast.
    pub(crate) face: Option<f32>,
    pub(crate) jump: bool,
    /// How the character recalls, when it was chosen, and the watchdog asked for it.
    pub(crate) recall_way: recall::Way,
    pub(crate) recall_asked: bool,
}

/// The switches `on` turned on again, and off again what comes with one and was off beside it.
fn switches_again(on: &BTreeSet<BotFeature>) -> Vec<Ask> {
    let brought: BTreeSet<_> = on.iter().flat_map(|f| f.brings()).collect();
    let off = brought.into_iter().filter(|f| !on.contains(f));
    on.iter()
        .map(|f| Ask::Switch(*f, true))
        .chain(off.map(|f| Ask::Switch(*f, false)))
        .collect()
}

/// What Start goes on with after automation stopped itself, beside the switches kept in
/// `[kept.automation]` and the meta's ([`metas::Metas::stopped_on`]).
#[derive(Debug, Default)]
struct StoppedRun {
    patrol: bool,
    route: Option<std::sync::Arc<pyreal_automation::Route>>,
    meta: pyreal_automation::MetaKept,
}

/// The log's line at a login the macro doesn't start at (Start Macro On Login).
const LOGIN_PAUSED: &str =
    "Automation is paused at login. Select Start to resume or enable Start Macro On Login for future sessions.";

/// A number no engine's settings had before.
fn next_serial() -> u64 {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// One of Auto-Combat's ranges the player changed, in metres.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RangeChange {
    /// How far off a monster is fought.
    Monster(f32),
    /// How near monsters stand for a ring; 0 casts none.
    Ring(f32),
    /// How far out a blast counts monsters; 0 sets no limit of its own.
    Blast(f32),
}

/// A change to Auto-Loot's settings from its row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LootChange {
    /// The loot profile, a file in `loot/`; `None` loots by the Keep marks only.
    Profile(Option<String>),
    Fellows(bool),
    CombineBags(bool),
    Tidy(bool),
}

/// Auto-Heal's settings as they are in force, for the window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HealInForce {
    /// Each line in percent, by its name in the character's file.
    pub lines: Vec<(&'static str, u32)>,
    /// With the failsafe, Lifestone Recall is cast too.
    pub failsafe_recall: bool,
    /// Held recharges (Replenish Vitals): health, stamina and mana.
    pub held: [bool; 3],
}

/// Auto-Heal's and Auto-Buff's settings the window shows and changes.
#[derive(Debug, Default)]
struct InForce {
    heal: HealSettings,
    /// Held recharges (Replenish Vitals): health, stamina and mana. Never kept.
    held: [bool; 3],
    buff: BuffSettings,
}

/// Settings asked of the engine for the next tick, and the chat limit its lines keep to, as a
/// plugin's do.
#[derive(Debug, Default)]
struct Asked {
    options: Vec<(BotFeature, String, String)>,
    pace: Option<pyreal_plugin_api::pace::Pace>,
}

/// Why a chat line of the engine's did not go.
const CHAT_LIMIT: &str = "the chat limit is reached";

impl ClientWorld {
    fn new() -> Self {
        Self {
            policy: WorldPolicy::unpublished(),
            origin: PolicyOrigin::unpublished(),
            obs: Observation::default(),
            next_id: 0,
            outbox: Vec::new(),
            halted: false,
            cancelled: false,
            timed_out: Vec::new(),
            peace: false,
            told: Vec::new(),
            log_out: false,
            unstick: false,
            go_to: None,
            face: None,
            jump: false,
            recall_way: recall::Way::Off,
            recall_asked: false,
        }
    }
}

/// Whether another player could have written the line, so the looter must not act on it.
fn players_words(ty: u8, body: &str) -> bool {
    use pyreal_client_model::chat::text_type as t;
    matches!(
        u32::from(ty),
        t::SPEECH
            | t::SPEECH_DIRECT
            | t::SPEECH_DIRECT_SEND
            | t::CHANNEL
            | t::CHANNEL_SEND
            | t::SOCIAL
            | t::SOCIAL_SEND
            | t::EMOTE
            | t::ALLEGIANCE
            | t::FELLOWSHIP
    ) || body.contains(", \"")
}

impl World for ClientWorld {
    type Command = Command;

    fn policy(&self) -> &WorldPolicy {
        &self.policy
    }

    fn policy_origin(&self) -> &PolicyOrigin {
        &self.origin
    }

    fn observe(&mut self) -> Observation {
        let o = self.obs.clone();
        self.obs.answers.clear();
        self.obs.signals.clear();
        self.obs.combat.clear();
        self.obs.fight_lines.clear();
        self.obs.loot_lines.clear();
        self.obs.hazard_hits.clear();
        self.obs.kit_results.clear();
        self.obs.portal_too_soon = false;
        self.obs.open_cast.take_if(|c| c.answered.is_some());
        self.obs.pet_lines.clear();
        self.obs.craft_lines.clear();
        self.obs.journeys.clear();
        o
    }

    fn send(&mut self, action: &Action<Command>) -> Result<ActionId, String> {
        if let Body::Line(l) = &action.body {
            // A route's lines go out as a tell or as one line said aloud.
            if !tell_line_ok(l) && !say_line_ok(l) {
                return Err("only a tell to a player or a line said aloud goes out".into());
            }
        }
        self.next_id += 1;
        let id = ActionId(self.next_id);
        self.outbox.push((id, action.clone()));
        Ok(id)
    }

    fn halt(&mut self) {
        self.halted = true;
    }

    fn cancel(&mut self, _id: ActionId) {
        self.halted = true;
        self.cancelled = true;
    }

    // An attack sent this tick and not yet queued stays unsent.
    fn end_fight(&mut self) {
        self.halted = true;
        self.end_attack();
    }

    fn end_attack(&mut self) {
        self.cancelled = true;
        self.outbox.retain(|(_, a)| a.kind != ActionKind::Attack);
    }

    fn timed_out(&mut self, id: ActionId) {
        self.timed_out.push(id);
    }

    fn peace(&mut self) {
        self.peace = true;
    }

    fn unstick(&mut self) {
        self.unstick = true;
    }

    fn go_to(&mut self, place: &Place) {
        self.go_to = Some(*place);
    }

    fn face(&mut self, heading: f32) {
        self.face = Some(heading);
    }

    fn jump(&mut self) {
        self.jump = true;
    }

    // The recall the player chose for after a death; none chosen, the watchdog passes over it.
    fn recall(&mut self) -> bool {
        self.recall_asked = self.recall_way != recall::Way::Off;
        self.recall_asked
    }

    fn can_recall(&self) -> bool {
        self.recall_way != recall::Way::Off
    }

    fn refusal_words(&self, code: u32) -> Option<String> {
        let (_, arm) = pyreal_client_contract::chat::failure::arm_for(code)?;
        let line = arm.render("")?;
        let line = line.trim();
        (!line.is_empty() && !line.contains("  ")).then(|| line.to_owned())
    }

    fn log_out(&mut self) {
        self.log_out = true;
    }

    fn tell(&mut self, line: &str) {
        self.told.push(line.to_owned());
    }
}

/// A tell line from the engine, checked before it goes: `/t Name, words` to a plain name, one
/// line within the chat limit.
fn tell_line_ok(line: &str) -> bool {
    let Some(rest) = line.strip_prefix("/t ") else {
        return false;
    };
    let Some((name, text)) = rest.split_once(", ") else {
        return false;
    };
    shop::tellable(name) && !text.trim().is_empty() && pyreal_plugin_api::pace::chat_line_fits(line)
}

/// A line said aloud, checked before it goes: `/s` and one line of at most 200 characters, with
/// nothing that starts another command.
fn say_line_ok(line: &str) -> bool {
    let Some(text) = line.strip_prefix("/s ") else {
        return false;
    };
    !text.trim().is_empty()
        && text.chars().count() <= 200
        && !text.chars().any(char::is_control)
        && !text.trim_start().starts_with(['/', '@'])
}

/// The spell table's spells that last, as the engine's catalogue: each spell's family (its
/// category, school and where it lands), level, difficulty and time, and the components' names.
///
/// A category can hold several families of a school and aim (Blood Drinker and Spirit Drinker
/// share one, with an item's own spells), so a family is also its stem: a numbered spell's name
/// without its level, and an unnumbered spell (Might of the Lugians) joins the stem whose highest
/// numbered spell's description reads the same, numbers aside.
#[must_use]
pub fn catalogue(table: &SpellTable, component_name: &dyn Fn(u32) -> Option<String>) -> Catalogue {
    catalogue_with_burn(table, component_name, &|_| None)
}

/// [`catalogue`] with each component's destruction modifier in ten-thousandths, for how often a
/// cast burns it.
#[must_use]
pub fn catalogue_with_burn(
    table: &SpellTable,
    component_name: &dyn Fn(u32) -> Option<String>,
    component_burn: &dyn Fn(u32) -> Option<u32>,
) -> Catalogue {
    let mut spells = Vec::new();
    let mut comps = BTreeSet::new();
    for (id, b) in &table.spells {
        if let Some(s) = spell_of(*id, b) {
            comps.extend(b.comps.iter().copied());
            spells.push(s);
        }
    }
    let shared: Vec<Spell> = table
        .spells
        .iter()
        .filter(|(_, b)| is_fellowship(b))
        .filter_map(|(id, b)| lasting_spell(*id, b))
        .collect();
    for b in shared.iter().filter_map(|s| table.spells.get(&s.id)) {
        comps.extend(b.comps.iter().copied());
    }
    let shape = |text: &str| -> String {
        text.chars()
            .map(|c| if c.is_ascii_digit() { '#' } else { c })
            .collect::<String>()
            .to_lowercase()
    };
    // Each group's stems: their name and the shape of their highest numbered spell's description.
    let group = |s: &Spell| (s.family.category, s.family.school, s.family.aim);
    let numbered = |s: &Spell| pyreal_automation::character::base_name(&s.name) != s.name.trim();
    let mut stems: BTreeMap<_, BTreeMap<String, (u32, u32, String)>> = BTreeMap::new();
    for s in spells.iter().filter(|s| numbered(s)) {
        let base = pyreal_automation::character::base_name(&s.name).to_lowercase();
        let desc = table
            .spells
            .get(&s.id)
            .map_or("", |b| b.description.as_str());
        let e = stems
            .entry(group(s))
            .or_default()
            .entry(base)
            .or_insert((s.id, 0, String::new()));
        e.0 = e.0.min(s.id);
        if s.difficulty >= e.1 {
            e.1 = s.difficulty;
            e.2 = shape(desc);
        }
    }
    for s in &mut spells {
        let in_group = stems.get(&group(s));
        let stem = if numbered(s) {
            let base = pyreal_automation::character::base_name(&s.name).to_lowercase();
            in_group.and_then(|g| g.get(&base)).map(|e| e.0)
        } else {
            let desc = shape(
                table
                    .spells
                    .get(&s.id)
                    .map_or("", |b| b.description.as_str()),
            );
            in_group.and_then(|g| {
                g.values()
                    .find(|e| !desc.is_empty() && e.2 == desc)
                    .map(|e| e.0)
            })
        };
        s.family.stem = stem.unwrap_or(s.id);
    }
    let vitals: Vec<VitalSpell> = table
        .spells
        .iter()
        .filter_map(|(id, b)| vital_spell_of(*id, b))
        .collect();
    let others: Vec<VitalSpell> = table
        .spells
        .iter()
        .filter_map(|(id, b)| other_vital_spell_of(*id, b))
        .collect();
    let dispels: Vec<pyreal_automation::heal::DispelSpell> = table
        .spells
        .iter()
        .filter_map(|(id, b)| dispel_spell_of(*id, b))
        .collect();
    let debuffs = table
        .spells
        .iter()
        .filter_map(|(id, b)| debuff_of(*id, b))
        .collect();
    for b in vitals
        .iter()
        .chain(&others)
        .map(|v| v.id)
        .chain(dispels.iter().map(|d| d.id))
        .filter_map(|id| table.spells.get(&id))
    {
        comps.extend(b.comps.iter().copied());
    }
    // The taper a focus adds to every formula is in no formula of the table.
    comps.insert(pyreal_rules::magic::SCARAB_ONLY_FILLER_SCID);
    let burn = comps
        .iter()
        .filter_map(|c| component_burn(*c).map(|b| (*c, b)))
        .collect();
    let names = comps
        .into_iter()
        .filter_map(|c| component_name(c).map(|n| (c, n)))
        .collect();
    Catalogue::new(spells, names)
        .with_burn(burn)
        .with_vital_spells(vitals)
        .with_other_vital_spells(others)
        .with_dispels(dispels)
        .with_debuffs(debuffs)
        .with_fellowship_spells(shared)
}

/// The spell table's kind of spell that takes others off.
const META_DISPEL: u32 = 9;

/// A spell that reaches a whole fellowship.
fn is_fellowship(b: &SpellBase) -> bool {
    b.bitfield & pyreal_client_model::magic::spell_index::FELLOWSHIP_SPELL != 0
}

/// One spell table row as a spell Follow and Assist casts on its leader: a Life Magic boost cast
/// on another that restores one of its vitals, by what its description says it does.
#[must_use]
pub fn other_vital_spell_of(id: u32, b: &SpellBase) -> Option<VitalSpell> {
    use pyreal_client_model::magic::spell_index;
    if b.meta_spell_type != 3
        || b.bitfield & spell_index::SELF_TARGETED != 0
        || School::from_table(b.school) != Some(School::Life)
    {
        return None;
    }
    Some(VitalSpell {
        id,
        name: b.name.clone(),
        level: level_of(b),
        difficulty: u32::try_from(b.power.max(0)).unwrap_or(0),
        mana: u32::try_from(b.base_mana.max(0)).unwrap_or(0),
        effect: VitalEffect::read_other(&b.description)?,
        component_loss: pyreal_rules::magic::ten_thousandths(b.component_loss),
    })
}

/// One spell table row as a spell Auto-Heal casts: a Life Magic spell on the caster that restores
/// a vital or moves points between vitals, by what its description says it does.
#[must_use]
pub fn vital_spell_of(id: u32, b: &SpellBase) -> Option<VitalSpell> {
    use pyreal_client_model::magic::spell_index;
    // A boost (3) or a transfer (4), cast on oneself, of Life Magic.
    if !matches!(b.meta_spell_type, 3 | 4)
        || b.bitfield & spell_index::SELF_TARGETED == 0
        || School::from_table(b.school) != Some(School::Life)
    {
        return None;
    }
    let effect = VitalEffect::read(&b.description)?;
    Some(VitalSpell {
        id,
        name: b.name.clone(),
        level: level_of(b),
        difficulty: u32::try_from(b.power.max(0)).unwrap_or(0),
        mana: u32::try_from(b.base_mana.max(0)).unwrap_or(0),
        effect,
        component_loss: pyreal_rules::magic::ten_thousandths(b.component_loss),
    })
}

/// Whether a spell takes only harmful spells off. Three dispels share each name (harmful spells,
/// helpful ones, or both), so it goes by the description (RynthAi's `IsHarmfulDispel`).
#[must_use]
pub fn is_harmful_dispel(b: &SpellBase) -> bool {
    b.meta_spell_type == META_DISPEL && b.description.contains(" negative ")
}

/// One spell table row as a dispel Cast Dispel Self casts.
#[must_use]
pub fn dispel_spell_of(id: u32, b: &SpellBase) -> Option<pyreal_automation::heal::DispelSpell> {
    use pyreal_client_model::magic::spell_index;
    let school = School::from_table(b.school)?;
    // An Item Magic dispel is cast on an item.
    let on_caster = b.bitfield & spell_index::SELF_TARGETED != 0 && school != School::Item;
    if !is_harmful_dispel(b) || !on_caster {
        return None;
    }
    let difficulty = u32::try_from(b.power.max(0)).unwrap_or(0);
    Some(pyreal_automation::heal::DispelSpell {
        id,
        name: b.name.trim().to_owned(),
        school,
        level: pyreal_automation::heal::level_by_power(difficulty),
        difficulty,
        mana: u32::try_from(b.base_mana.max(0)).unwrap_or(0),
    })
}

/// One spell table row as a debuff: a spell that lasts on a character and is not beneficial, as
/// Imperil and the Void spells that hurt over time.
#[must_use]
pub fn debuff_of(id: u32, b: &SpellBase) -> Option<pyreal_automation::heal::Debuff> {
    use pyreal_client_model::magic::spell_index;
    let lasts = b.is_enchantment_bolt() || b.lasts().is_some_and(|s| s > 0.0);
    if !lasts || b.bitfield & spell_index::BENEFICIAL != 0 {
        return None;
    }
    Some(pyreal_automation::heal::Debuff {
        id,
        name: b.name.trim().to_owned(),
        school: School::from_table(b.school)?,
        level: pyreal_automation::heal::level_by_power(u32::try_from(b.power.max(0)).unwrap_or(0)),
    })
}

/// Whether using an item in the pack dispels: a rune named for it, or one whose spell takes only
/// harmful spells off. Never a scroll, whose use reads it, nor anything worn or wielded, whose
/// spell isn't cast by using it (RynthAi's `IsPackDispelItem`).
fn is_dispel_item(w: &pyreal_client_model::weenie::Weenie, casts: Option<&SpellBase>) -> bool {
    const NEVER: u32 = item_type::WEAPON
        | item_type::CASTER
        | item_type::ARMOR
        | item_type::CLOTHING
        | item_type::JEWELRY
        | item_type::WRITABLE
        | item_type::SPELL_COMPONENTS
        | item_type::CONTAINER;
    let name = w.pwd.name.trim();
    if pyreal_automation::heal::DISPEL_ITEMS
        .iter()
        .any(|(n, _)| n.eq_ignore_ascii_case(name))
    {
        return true;
    }
    if w.inq_type() & NEVER != 0 || name.to_ascii_lowercase().starts_with("scroll") {
        return false;
    }
    pyreal_automation::heal::is_dispel_rune(name) || casts.is_some_and(is_harmful_dispel)
}

/// How many scarabs a spell's formula has, each a windup; one for a spell cast without any.
fn scarabs_of(frame: &HookFrame<'_>, spell: u32) -> u32 {
    use pyreal_client_model::magic;
    let table = frame.world.magic.spell_table.as_ref();
    let Some(b) = table
        .and_then(|t| t.spells.get(&spell))
        .filter(|b| b.bitfield & magic::spell_index::FAST_CAST == 0)
    else {
        return 1;
    };
    let n = (b.comps.iter())
        .filter(|c| pyreal_rules::magic::scarab_power_level(**c) > 0)
        .count();
    u32::try_from(n).unwrap_or(1)
}

/// A spell's level, I to VIII, from its power component as the spell bar shows it.
pub(crate) fn level_of(b: &SpellBase) -> u32 {
    let power = pyreal_rules::magic::scarab_power_level(
        pyreal_client_contract::spellbook::power_component(b.raw_comps[0], b.comp_key),
    );
    pyreal_rules::magic::spell_level_by_rough_heuristic(power)
}

/// A settings file's `level_skills`: the skill each spell level asks for, level I first. None
/// unless it holds eight whole numbers.
pub(crate) fn spell_levels(doc: &toml::Table) -> Option<pyreal_automation::SpellLevels> {
    let list = doc.get("level_skills")?.as_array()?;
    let numbers: Option<Vec<i64>> = list.iter().map(toml::Value::as_integer).collect();
    let words: Vec<String> = numbers?.iter().map(|n| n.max(&0).to_string()).collect();
    pyreal_automation::SpellLevels::parse(&words.join(" ")).ok()
}

/// Whether the client's last appraisal of item `id` tells a spell cast on it.
fn tells_a_cast(view: &dyn pyreal_client_contract::GameView, id: ObjectId) -> bool {
    view.appraisal(id)
        .is_some_and(|a| a.magic.spells.iter().flatten().any(|s| s.enchantment))
}

/// What the client's last appraisal of item `id` says is on it: the enchantments on it and, while
/// it is `worn`, its own spells, with how long ago the appraisal came. An appraisal kept from an
/// earlier session counts as old. None before it was appraised.
fn appraised_of(
    view: &dyn pyreal_client_contract::GameView,
    world: &pyreal_client_model::World,
    table: &SpellTable,
    id: ObjectId,
    worn: bool,
) -> Option<pyreal_automation::Appraised> {
    let a = view.appraisal(id)?;
    let spells = a
        .magic
        .spells
        .iter()
        .flatten()
        .filter(|s| s.enchantment || worn)
        .filter_map(|s| {
            let spell = s.raw_id & 0x7FFF_FFFF;
            let b = table.spells.get(&spell)?;
            Some(pyreal_automation::ItemSpell {
                spell,
                category: b.category,
                difficulty: u32::try_from(b.power.max(0)).unwrap_or(0),
            })
        })
        .collect();
    // The appraisals' own clock, which stamped `assessed_at`.
    let wall = world.appraisal.kept.wall;
    let ago = if a.remembered || a.assessed_at == 0 {
        // Old enough to be read again before an item buff goes on.
        Duration::from_secs(24 * 3600)
    } else {
        Duration::from_secs(wall.saturating_sub(a.assessed_at))
    };
    Some(pyreal_automation::Appraised { spells, ago })
}

/// Whether item `id` is Unenchantable: its `ResistMagic` (int 0x24) at 9999 or more, as its
/// appraisal says.
fn unenchantable(world: &pyreal_client_model::World, id: ObjectId) -> bool {
    crate::reads::int(world, id, 0x24).is_some_and(|v| v >= 9999)
}

/// One spell table row as the engine's spell, when it is an enchantment of a school.
#[must_use]
pub fn spell_of(id: u32, b: &SpellBase) -> Option<Spell> {
    // A fellowship's are kept apart, in no family.
    if is_fellowship(b) {
        return None;
    }
    lasting_spell(id, b)
}

fn lasting_spell(id: u32, b: &SpellBase) -> Option<Spell> {
    use pyreal_client_model::magic::spell_index;
    // Enchantments only: a buff that lasts (not a boost or a bolt).
    if b.meta_spell_type != 1 {
        return None;
    }
    let school = School::from_table(b.school)?;
    let target = pyreal_client_model::magic::spell_target_type(b);
    let aim = if b.bitfield & spell_index::SELF_TARGETED != 0 {
        Aim::Caster
    } else if target & item_type::CREATURE != 0 {
        Aim::Other
    } else if target & item_type::ITEM_ENCHANTABLE_TARGET != 0 {
        Aim::Item
    } else {
        Aim::Other
    };
    let lasts = b.duration.map(|d| d.0).filter(|d| *d > 0.0);
    Some(Spell {
        id,
        name: b.name.clone(),
        family: FamilyKey {
            category: b.category,
            school,
            aim,
            stem: id,
        },
        level: level_of(b),
        difficulty: u32::try_from(b.power.max(0)).unwrap_or(0),
        duration: lasts.map(Duration::from_secs_f64),
        item_types: if b.non_component_target_type != 0 {
            b.non_component_target_type
        } else {
            target
        },
        mana: u32::try_from(b.base_mana.max(0)).unwrap_or(0),
        component_loss: pyreal_rules::magic::ten_thousandths(b.component_loss),
        on_all_armor: aim == Aim::Item && b.description.contains("all of your equipped armor"),
    })
}

/// Auto-Buff's settings for the character, from its `[auto_buff]` table: `profile`,
/// `rebuff_minutes`, `idle_minutes`, `idle_margin_minutes` (kept while `idle_minutes` is 0),
/// `refresh_minutes`, `items`, `cast_over_item_buffs`,
/// `swap_to_caster`, `recast_dispelled`, `skip_unusable`, `cast_interval_ms`, `stuck_cast_break_ms`,
/// `use_buff_items`, `fellowship_buffs`, `[[profiles]]` with `name` and `families`, `[recharge]` with `on`,
/// `below_percent` and `sources`, `extra` and `skip` families, and `[[item]]` rows of `name` or
/// `id`, `families` and `never`.
#[must_use]
pub fn buff_settings(text: &str) -> (BuffSettings, Option<String>) {
    let mut s = BuffSettings::default();
    let doc: toml::Table = match text.parse() {
        Ok(d) => d,
        Err(e) => return (s, Some(format!("auto-buff.toml could not be read: {e}"))),
    };
    let int = |t: &toml::Table, k: &str| t.get(k).and_then(toml::Value::as_integer);
    let strings = |v: Option<&toml::Value>| -> Vec<String> {
        v.and_then(toml::Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default()
    };
    if let Some(p) = doc.get("profile").and_then(toml::Value::as_str) {
        s.profile = p.to_owned();
    }
    let minutes = |m: i64| Duration::from_secs(u64::try_from(m.clamp(0, 600)).unwrap_or(0) * 60);
    if let Some(m) = int(&doc, "rebuff_minutes") {
        s.rebuff_before = minutes(m);
    }
    if let Some(m) = int(&doc, "idle_minutes") {
        s.idle_top_up = minutes(m);
    }
    if let Some(m) = int(&doc, "refresh_minutes") {
        s.refresh_under = minutes(m);
    }
    if let Some(m) = int(&doc, "skill_margin") {
        s.skill_margin = u32::try_from(m.clamp(0, 200)).unwrap_or(20);
    }
    if let Some(m) = int(&doc, "max_level") {
        s.max_level = u32::try_from(m.clamp(1, 8)).ok();
    }
    if let Some(levels) = spell_levels(&doc) {
        s.levels = Some(levels);
    }
    if let Some(b) = doc.get("items").and_then(toml::Value::as_bool) {
        s.items = b;
    }
    if let Some(b) = doc
        .get("cast_over_item_buffs")
        .and_then(toml::Value::as_bool)
    {
        s.cast_over_item_buffs = b;
    }
    if let Some(b) = doc.get("swap_to_caster").and_then(toml::Value::as_bool) {
        s.swap_to_caster = b;
    }
    let flag = |k: &str, d: bool| doc.get(k).and_then(toml::Value::as_bool).unwrap_or(d);
    s.recast_dispelled = flag("recast_dispelled", s.recast_dispelled);
    s.skip_unusable = flag("skip_unusable", s.skip_unusable);
    s.use_items = flag("use_buff_items", s.use_items);
    s.wand_defense = flag("wand_defense", s.wand_defense);
    if let Some(n) = int(&doc, "make_rations_below") {
        s.make_rations_below = u32::try_from(n.clamp(0, 100)).unwrap_or(5);
    }
    s.fellowship = flag("fellowship_buffs", s.fellowship);
    if let Some(ms) = int(&doc, "cast_interval_ms") {
        s.cast_interval = Duration::from_millis(u64::try_from(ms.clamp(100, 1500)).unwrap_or(400));
    }
    if let Some(ms) = int(&doc, "stuck_cast_break_ms") {
        let ms = u64::try_from(ms.max(0)).unwrap_or(0);
        s.stuck_cast_break =
            Duration::from_millis(ms).min(pyreal_automation::stuck_cast::BREAK_AFTER_MOST);
    }
    if let Some(list) = doc.get("profiles").and_then(toml::Value::as_array) {
        for p in list.iter().filter_map(toml::Value::as_table) {
            if let Some(name) = p.get("name").and_then(toml::Value::as_str) {
                s.profiles.push(pyreal_automation::Profile {
                    name: name.to_owned(),
                    families: strings(p.get("families")),
                });
            }
        }
    }
    if let Some(r) = doc.get("recharge").and_then(toml::Value::as_table) {
        if let Some(b) = r.get("on").and_then(toml::Value::as_bool) {
            s.recharge.on = b;
        }
        if let Some(p) = int(r, "below_percent") {
            s.recharge.below_percent = u32::try_from(p.clamp(1, 99)).unwrap_or(25);
        }
        let src = strings(r.get("sources"));
        if !src.is_empty() {
            s.recharge.sources = src;
        }
    }
    s.extra = strings(doc.get("extra"));
    s.skip = strings(doc.get("skip"));
    for t in doc
        .get("item")
        .and_then(toml::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(toml::Value::as_table)
    {
        let item = pyreal_automation::BuffedItem {
            name: t
                .get("name")
                .and_then(toml::Value::as_str)
                .map(str::to_owned),
            id: int(t, "id").and_then(|i| u32::try_from(i).ok()),
            families: strings(t.get("families")),
            never: t.get("never").and_then(toml::Value::as_bool) == Some(true),
        };
        if item.name.is_some() || item.id.is_some() {
            s.buffed.push(item);
        }
    }
    (s, None)
}

/// Follow and Assist's settings for the character, from `<settings>/automation/follow.toml` where
/// it is: `leader`, `lead`, `range`, `reach`, `assist`, `heal_below`, `stamina_below`,
/// `mana_below`, `buffs`, `rebuff_minutes`.
#[must_use]
pub fn follow_settings(text: &str) -> (FollowSettings, Option<String>) {
    let mut s = FollowSettings::default();
    let doc: toml::Table = match text.parse() {
        Ok(d) => d,
        Err(e) => return (s, Some(format!("follow.toml could not be read: {e}"))),
    };
    let int = |k: &str| doc.get(k).and_then(toml::Value::as_integer);
    let num = |k: &str| {
        doc.get(k)
            .and_then(|v| v.as_float().or_else(|| v.as_integer().map(|i| i as f64)))
    };
    let percent =
        |k: &str, d: u32| int(k).map_or(d, |p| u32::try_from(p.clamp(0, 100)).unwrap_or(d));
    if let Some(n) = doc.get("leader").and_then(toml::Value::as_str) {
        s.leader = Some(n.trim().to_owned()).filter(|n| !n.is_empty());
    }
    if let Some(b) = doc.get("lead").and_then(toml::Value::as_bool) {
        s.lead = b;
    }
    if let Some(b) = doc.get("assist").and_then(toml::Value::as_bool) {
        s.assist = b;
    }
    #[allow(clippy::cast_possible_truncation)]
    if let Some(r) = num("range") {
        s.range = r.clamp(0.5, 30.0) as f32;
    }
    #[allow(clippy::cast_possible_truncation)]
    if let Some(r) = num("reach") {
        s.reach = r.clamp(10.0, 500.0) as f32;
    }
    s.heal_below = percent("heal_below", s.heal_below);
    s.stamina_below = percent("stamina_below", s.stamina_below);
    s.mana_below = percent("mana_below", s.mana_below);
    if let Some(list) = doc.get("buffs").and_then(toml::Value::as_array) {
        s.buffs = list
            .iter()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect();
    }
    if let Some(m) = int("rebuff_minutes") {
        s.rebuff_before = Duration::from_secs(u64::try_from(m.clamp(0, 600)).unwrap_or(5) * 60);
    }
    (s, None)
}

/// The other players about, by name and object id.
fn people(frame: &HookFrame<'_>) -> Vec<(String, u32)> {
    let me = frame.world.player;
    frame
        .world
        .tables
        .weenies
        .iter()
        .filter(|(id, w)| Some(*id) != me && w.is_player() && frame.places.object(*id).is_some())
        .map(|(id, w)| (w.pwd.name.trim().to_owned(), id.0))
        .collect()
}

/// Auto-Heal's settings for the character, from its `[auto_heal]` table: `health_below`,
/// `stamina_below` and `mana_below` in percent (the fight lines), the `_idle_below` and
/// `_emergency_below` lines of each, `stamina_to_health_below`, `stamina_to_health_stamina` and
/// `restam_to` in percent, `swap_to_caster`, `kits_in_magic`, `weapons_back`, `cast_dispel_self`,
/// `use_dispel_items`, `failsafe`, `failsafe_recall`,
/// `methods` (an order of "kits", "spells", "potions" and "food"), `min_chance` and
/// `stamina_kit_min_chance` in percent, `skill_margin`, `[[item]]` rows naming the kits,
/// potions and food to use first, `health_others_below`, `stamina_others_below` and
/// `mana_others_below` in percent (Heal, Re-stam and Infuse Others; 0 off), `heal_others`,
/// `others_range` in metres, `infuse_own_mana_above` and the `_others_to` lines in percent, and
/// `recovery_retry_ms` (1000 to 5000). A file without the newer keys keeps their defaults.
#[must_use]
pub fn heal_settings(text: &str) -> (HealSettings, Option<String>) {
    let mut s = HealSettings::default();
    let doc: toml::Table = match text.parse() {
        Ok(d) => d,
        Err(e) => return (s, Some(format!("auto-heal.toml could not be read: {e}"))),
    };
    let percent = |k: &str| {
        doc.get(k)
            .and_then(toml::Value::as_integer)
            .and_then(|v| u32::try_from(v.clamp(0, 100)).ok())
    };
    if let Some(p) = percent("health_below") {
        s.health_below = p;
    }
    if let Some(p) = percent("stamina_below") {
        s.stamina_below = p;
    }
    if let Some(p) = percent("mana_below") {
        s.mana_below = Some(p);
    }
    for (key, line) in [
        ("health_idle_below", &mut s.health_idle_below),
        ("stamina_idle_below", &mut s.stamina_idle_below),
        ("mana_idle_below", &mut s.mana_idle_below),
        ("health_emergency_below", &mut s.health_emergency_below),
        ("stamina_emergency_below", &mut s.stamina_emergency_below),
        ("mana_emergency_below", &mut s.mana_emergency_below),
        ("stamina_to_health_below", &mut s.stamina_to_health_below),
        (
            "stamina_to_health_stamina",
            &mut s.stamina_to_health_stamina,
        ),
        ("restam_to", &mut s.restam_to),
        ("health_others_below", &mut s.health_others_below),
        ("stamina_others_below", &mut s.stamina_others_below),
        ("mana_others_below", &mut s.mana_others_below),
        ("health_others_to", &mut s.health_others_to),
        ("stamina_others_to", &mut s.stamina_others_to),
        ("mana_others_to", &mut s.mana_others_to),
        ("infuse_own_mana_above", &mut s.infuse_own_mana_above),
    ] {
        if let Some(p) = percent(key) {
            *line = p;
        }
    }
    // A file from before the switch heals others by its lines alone, those it has not at 0.
    let lines = [
        "health_others_below",
        "stamina_others_below",
        "mana_others_below",
    ]
    .map(percent);
    if !doc.contains_key("heal_others") && lines.iter().flatten().any(|p| *p > 0) {
        s.heal_others = true;
        [
            s.health_others_below,
            s.stamina_others_below,
            s.mana_others_below,
        ] = lines.map(|p| p.unwrap_or(0));
    }
    if let Some(m) = doc.get("others_range").and_then(toml::Value::as_integer) {
        let (lo, hi) = pyreal_automation::heal::OTHERS_RANGE_BOUNDS.into_inner();
        s.others_range = u32::try_from(m.clamp(i64::from(lo), i64::from(hi))).unwrap_or(lo);
    }
    if let Some(ms) = doc
        .get("recovery_retry_ms")
        .and_then(toml::Value::as_integer)
    {
        let (lo, hi) = pyreal_automation::heal::RECOVERY_RETRY_MS.into_inner();
        s.recovery_retry_ms = u32::try_from(ms.clamp(i64::from(lo), i64::from(hi))).unwrap_or(lo);
    }
    for (key, on) in [
        ("swap_to_caster", &mut s.swap_to_caster),
        ("use_potions", &mut s.use_potions),
        ("kits_in_magic", &mut s.kits_in_magic),
        ("peace_for_kits", &mut s.peace_for_kits),
        ("weapons_back", &mut s.weapons_back),
        ("cast_dispel_self", &mut s.cast_dispel_self),
        ("use_dispel_items", &mut s.use_dispel_items),
        ("heal_others", &mut s.heal_others),
        ("failsafe", &mut s.failsafe),
        ("failsafe_recall", &mut s.failsafe_recall),
    ] {
        if let Some(b) = doc.get(key).and_then(toml::Value::as_bool) {
            *on = b;
        }
    }
    if let Some(p) = percent("min_chance") {
        s.min_chance = p;
    }
    if let Some(p) = percent("stamina_kit_min_chance") {
        s.stamina_kit_min_chance = p;
    }
    if let Some(m) = doc.get("skill_margin").and_then(toml::Value::as_integer) {
        s.skill_margin = u32::try_from(m.clamp(0, 200)).unwrap_or(20);
    }
    s.items = doc
        .get("item")
        .and_then(toml::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|v| v.get("name").and_then(toml::Value::as_str))
        .map(str::to_owned)
        .collect();
    if let Some(list) = doc.get("methods").and_then(toml::Value::as_array) {
        let order: Vec<Method> = list
            .iter()
            .filter_map(toml::Value::as_str)
            .filter_map(Method::of_key)
            .collect();
        if !order.is_empty() {
            s.order = Some(order);
        }
    }
    (s, None)
}

/// What another client on the machine last said of its character.
#[derive(Debug, Clone, PartialEq)]
struct Heard {
    /// When, in frame time.
    at: f64,
    client: String,
    name: String,
    id: Option<u32>,
    place: Option<Place>,
    leads: bool,
    vitals: Option<Vitals>,
    buffs: Vec<MateBuff>,
}

/// How often this client says where its character is, in seconds.
pub const SAY_EVERY: f64 = 1.0;
/// The channel it says it on.
pub const WHERE: &str = "where";

/// A feature's settings from the character's file (`name` is the file earlier versions kept them
/// in), read by `parse`, with its problem logged; the defaults without a file.
fn settings_file<T: Default>(
    doc: Option<&files::layout::Doc>,
    name: &str,
    parse: fn(&str) -> (T, Option<String>),
) -> T {
    let text = doc.map(|d| d.feature_text(name));
    match text.as_deref().map(parse) {
        Some((s, None)) => s,
        Some((s, Some(why))) => {
            cat_log!(warn, "automation", LogCat::General, "{why}");
            s
        }
        None => T::default(),
    }
}

/// The spells taught, and by school whether a scarab alone casts them.
type BookKey = (Vec<u32>, [bool; 5]);

/// The engine for one character's session, with its world and what it keeps of the frames.
pub struct Native {
    pub engine: Automation<ClientWorld>,
    pub world: ClientWorld,
    /// The character the log was opened for.
    pub character: String,
    /// The world the character is on, which other clients say of theirs.
    world_name: String,
    clock: Arc<dyn Clock>,
    /// The host's action ids of the engine's actions still queued or out, and the engine's.
    pub(crate) in_flight: BTreeMap<i64, ActionId>,
    /// The route leg last handed to the navigation: the host's id and the engine's.
    leg_walk: Option<(i64, ActionId)>,
    /// Where floors hurt the character since the travel was last told.
    /// The rooms found of each dungeon, by landblock, and the search under way: its dungeon and
    /// when it was asked. A search holds no action and nothing stops it.
    rooms_found: BTreeMap<u16, Arc<pyreal_automation::hunt::Rooms>>,
    rooms_asking: Option<(u16, f64)>,
    /// A route's chat lines that are no bot's command, to go where a typed line goes.
    route_lines: Vec<String>,
    /// The walks the area hunt weighs monsters by, being found.
    walks: walks::WalkAsking,
    /// Answers the host settled since the last tick.
    pub(crate) settled: Vec<(i64, Result<(), String>)>,
    /// Input since the last tick.
    inputs: Vec<pyreal_automation::PlayerInput>,
    catalogue: Option<(usize, Arc<Catalogue>)>,
    /// Built for these spells and, by school, this kind of formula.
    book: Option<(BookKey, Arc<Spellbook>)>,
    /// The last character built, and when (frame time).
    built: Option<(f64, Arc<Character>)>,
    /// Each buff's time left at the last frame, to see one land.
    last_effects: BTreeMap<u32, f64>,
    last_health: Option<u32>,
    /// The character's deaths since it logged in.
    deaths: deaths::DeathCount,
    hurt_at: Option<f64>,
    /// When a cast none of automation's was last seen under way: the player's.
    player_cast_at: Option<f64>,
    /// The player's casts by hand counted at the last frame.
    hand_casts: u64,
    /// Items automation sent out of the main pack since the shell last asked.
    moved_out: Vec<u32>,
    /// Requests asked since the last tick, each carried out once.
    asks: Vec<Ask>,
    /// The loot profile `/vt loot load` chose, read on the next frame: reading one can take longer
    /// than a plugin's turn, and a meta's line runs inside the Metas runner's.
    loot_load_later: Option<String>,
    /// The frame clock the engine reads, set each frame; none when it was given another.
    frames: Option<Arc<FrameClock>>,
    /// Auto-Loot's and Auto-Sell's share of the frames.
    pub looting: inventory::Looting,
    /// Level VIII scroll crafting.
    scribe: scribe::Desk,
    /// What the Rynth looter's chest looter is at.
    chest_shown: pyreal_automation::ChestShown,
    salvage_shown: pyreal_automation::SalvageShown,
    /// Keep # per day's pickups, shared with the looter, and the file they are kept in with the
    /// revision last saved, once a character is in the world.
    per_day: pyreal_automation::rynth_loot::per_day::PerDayShared,
    per_day_file: Option<(std::path::PathBuf, u64)>,
    /// What Sell rules picked up, shared with the looter, and what has arrived to be marked Junk,
    /// by id.
    sell_marks: pyreal_automation::rynth_loot::sell_marks::SellMarksShared,
    to_junk: Vec<u32>,
    /// VTank's LootFellowCorpses and LootAllCorpses as a meta last set them, which together
    /// make the looter's Loot From.
    vtank_loot_from: (Option<bool>, Option<bool>),
    /// RynthAi's watch on a character busy long after its fight ended (`AnimStuckWatch`).
    anim_stuck: pyreal_automation::anim_stuck::AnimStuckWatch,
    /// AutoVendor: its settings, its run at the open vendor and its command words.
    vendoring: auto_vendor::Vendoring,
    /// The loot editor's profiles and its test.
    loot_edit: loot_edit::Desk,
    /// Changes when Auto-Loot's or Auto-Sell's settings do; no two engines share one.
    settings_serial: u64,
    in_force: InForce,
    /// The inventory last built, and when (frame time).
    stocked: Option<f64>,
    /// Auto-Loot asked for the main pack to be tidied, for the interface to carry out.
    tidy_asked: bool,
    /// Follow and Assist's settings, for whether this client leads.
    follow: FollowSettings,
    following: following::Following,
    /// What each other client said last, by its character's name in lower case.
    heard: BTreeMap<String, Heard>,
    /// The clients heard from lately, for a world's cap on them.
    clients: BTreeMap<String, f64>,
    /// What this client says to the others, to be sent.
    peers_out: Vec<PeerMessage>,
    said_at: Option<f64>,
    /// Auto-Combat's rules and its Test button.
    pub combat: pyreal_automation::CombatHandle,
    /// Auto-Combat's share of the frames.
    pub fighting: combat::Fighting,
    /// The weakness tables Auto-Combat picks its damage by.
    pub weakness: weakness::Tables,
    /// The field last built, and when (frame time).
    fielded: Option<f64>,
    /// Where the character's settings are kept, and what they hold.
    files: Option<files::layout::Files>,
    /// The `Nav/` folder's routes as the windows list them, looked at once a second.
    route_listing: files::listing::Listing,
    doc: files::layout::Doc,
    /// What the last Test button said, for the window.
    pub tested: Vec<String>,
    /// The Auto-Combat tab is shown: the field is built while Auto-Combat is off too.
    pub page_shown: bool,
    /// What the client was sent of each pet essence, read with the field.
    pet_reads: Vec<pyreal_automation::combat::stats::PetReads>,
    /// The pet out and its time left.
    pet_life: Option<pets::PetLife>,
    /// What `/ra pets` asked of the Pets tab's window.
    pets_window: Option<String>,
    /// `/ra ammo show` asked for the Settings window at its Combat tab.
    ammo_window: bool,
    /// What `/ra settings` asked of the settings profiles, for the host to carry out.
    pub(crate) profile_asks: Vec<files::named::Act>,
    /// The lines sent for a window to answer (`/ra find`), for the interface.
    pub(crate) window_lines: Vec<String>,
    /// The words after each `/ro`, for RynthOracle's windows.
    pub(crate) oracle_words: Vec<String>,
    /// The words after each `/rv`, for RynthVision's window.
    pub(crate) vision_words: Vec<String>,
    asked_options: Asked,
    /// Whether Auto-Buff has a buff due now, for a meta's NeedToBuff.
    buff_need: pyreal_automation::BuffNeed,
    /// The buffs cast on worn items, kept in `[kept.item_buffs]` over a login.
    kept_casts: pyreal_automation::KeptCasts,
    played: Played,
    /// An appraisal has told a spell cast on an item ([`Character::reads_tell_casts`]).
    reads_tell_casts: bool,
    /// A meta asked NeedToBuff: the character is read for it though nothing is switched on.
    need_asked: std::sync::atomic::AtomicBool,
    /// The buffs left out were asked for: said once the character is read.
    left_out_asked: bool,
    pickup: pickup::Pickup,
    chest_hold: pickup::ChestHold,
    fellow: fellow::Fellow,
    /// The shop window opened on another player's shop.
    browsing: Option<shop::Browsing>,
    autotrade: autotrade::AutoTrade,
    /// RynthSuite's Trade Shop: off at each login.
    trade_shop: trade_shop::TradeShop,
    /// The game was asked to keep the fellows' vitals up to date.
    watching_fellows: bool,
    /// RynthSuite's buff bot.
    buff_bot: buff_bot::BuffBotHost,
    /// A meta's spell on its way.
    meta_casts: meta_cast::MetaCast,
    /// RynthAi's Diagnostics settings, and the levels last handed to the log.
    diag: diag::DiagSettings,
    /// RynthAi's Crafting tab: its settings, and Auto-confirm crafting's state.
    crafting: crafting::CraftSettings,
    pub auto_confirm: crafting::AutoConfirm,
    /// When the Crafting window's pack was last read.
    kits_looked: f64,
    /// The tinkering calculator's reads of the pack.
    pub tinker: tinkering::Tinkering,
    /// RynthAi's Active Gear: what is worn, and what `/ra gear` asked.
    pub(crate) gear: active_gear::ActiveGear,
    /// RynthAi's Dirty Fighting window: the skills as last read.
    pub(crate) dirty: dirty_fighting::DirtyFighting,
    /// RynthAi's Out of components window.
    cast_warning: cast_warning::CastWarning,
    /// Chat Messages lines left out of the chat, for the metas to hear.
    pub meta_heard: Vec<String>,
    /// RynthAi's Timed Commands: the three lists and when each runs; loaded at the first frame
    /// in the world.
    pub timed: timed::TimedCommandSet,
    pub timed_run: timed::TimedCommandScheduler,
    /// The last frame's time in milliseconds, for Timed Commands' words.
    timed_now_ms: u64,
    traced: Option<(pyreal_plugin_api::TraceLevels, bool)>,
    /// Dead, or stopped by Staying Safe, at the last frame.
    downed: bool,
    /// Hunting a route was on at the last frame.
    routing: bool,
    /// RynthAi's Dungeon Patrol: the patrol laid by the travel and walked as Hunting a route.
    pub dun_patrol: dun_patrol::DunPatrol,
    /// RynthAi's Attack Through Doors: a fight or a walk stuck at a closed door opens it.
    through_doors: through_doors::ThroughDoors,
    /// RynthAi's Dungeon Explore: every room walked once, laid by the travel.
    pub dun_explore: dun_explore::DunExplore,
    /// RynthAi's dungeon hunt, and the Dungeon Patrol that follows the monsters (Patrol Follows
    /// Monsters): its walks laid by the travel.
    pub dun_hunt: dun_hunt::DunHunt,
    /// Hunt On Login (RynthAi's Patrol On Login with it) waits for the character's place, which
    /// says whether it patrols a dungeon or hunts outdoors.
    login_start: bool,
    /// The Items lists' fill from the pack, waiting for the pack to arrive.
    pack_fill: Option<pack_fill::PackFill>,
    /// The character is read, and its supplies counted, once the packs are here.
    packs_here: packs_here::PacksHere,
    /// Whether Hunting an area began outdoors, once its place is known, and whether it went
    /// through a portal since it was last seen there.
    hunt_outdoors: Option<bool>,
    hunt_ported: bool,
    /// When the objects were last looked through for lava and acid pools (frame time).
    hazards_seen_at: Option<f64>,
    /// Keep Hunting While I Am Away: the engine's hold on it and the client's share.
    pub away: pyreal_automation::AwayHandle,
    pub away_host: away::AwayHost,
    /// The recalls automation makes by itself, and their settings (beside Staying Safe's).
    pub recall_settings: recall::RecallSettings,
    death_recall: recall::DeathRecall,
    low_components: recall::LowComponents,
    /// The stops of Pyreal's own, and the recall after a stop, tried until it lands.
    end_watch: end_rules::EndWatch,
    recall_after: Option<end_rules::Recall>,
    /// A recall asked for once waits until then for the wand it took up.
    recall_again: Option<f64>,
    /// How many times the recall under way took up a wand.
    recall_wields: usize,
    /// The watchdog had stopped the run at the last frame, and a dungeon explore was done.
    hard_seen: bool,
    explore_seen: bool,
    /// Hunting a route, an area or a dungeon's rooms: the engine's hold on it, Where to Hunt's
    /// settings, and why the route could not be read.
    pub hunt: pyreal_automation::HuntHandle,
    pub where_to_hunt: hunt::WhereToHunt,
    pub route_trouble: Option<String>,
    /// The route open in the Navigation window, the object selected in the game as it saw it,
    /// and the dungeon of the patrol's lap it was last given.
    pub route_edit: route_edit::RouteEdit,
    nav_picked: Option<route_edit::Picked>,
    nav_lap_landblock: Option<u16>,
    /// RynthAi's dungeon route maker (`/ra dunroute`, `/ra dunpatrol-save`).
    pub dun_routes: dun_routes::DunRoutes,
    /// RynthAi's `/ra dunnav-to` and its walk-only trip.
    dun_nav_to: dun_nav_to::DunNavTo,
    /// RynthAi's Camp, off at every login.
    pub camp: camp::Camp,
    /// `/ra camp panel` was typed: the Camp window, for the interface.
    camp_window: bool,
    /// Whether the character is in a Thread on DreamWeave, where the patrol is off.
    threads: threads::Threads,
    /// Navigate's trip, planned again when a portal refuses the character.
    trip: trip_again::Trip,
    /// RynthAi's recall spells with their names in the world's spell table, once it is read.
    pub nav_recalls: Vec<(u32, String)>,
    /// The switches, toggles and pause kept in `[kept.automation]`, and what the file holds.
    kept: kept::Kept,
    kept_written: kept::Kept,
    /// The run automation ended itself, until Start goes on with it or the player ends it.
    stopped_run: Option<StoppedRun>,
    /// The Patrol key and the meta's route as the step began: a stop in it drops both.
    before_stop: (bool, Option<std::sync::Arc<pyreal_automation::Route>>),
    /// The run was stopped at the last frame: ammunition still being made is the player's own
    /// Make ammo now, to end too.
    end_ammo: bool,
    /// Why the run comes back paused at login, for its log line.
    pause_why: Option<String>,
    /// The run is paused only because Start Macro On Login is off, for Hunt On Login to end.
    login_paused: bool,
    /// A combat stance the player took by hand.
    stance_hold: stance_hold::StanceHold,
    /// When a Dereth Network world is told what runs; kept across a settings reload.
    pub server_status: pyreal_automation::StatusOutbox,
    /// The metas folder, the chosen meta and its runner's word.
    pub metas: metas::Metas,
    /// The chosen meta and its switch as the character's `[metas]` table holds them.
    metas_kept: (Option<String>, bool),
    /// RynthAi's Meta Manager, kept in the character's `[meta_schedule]` table.
    meta_schedule: meta_schedule::MetaSchedule,
    rynth_sort: rynth_sort::RynthSort,
}

impl std::fmt::Debug for Native {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Native")
            .field("character", &self.character)
            .field("engine", &self.engine)
            .finish_non_exhaustive()
    }
}

/// How often the character's facts are read again, in seconds of the frame clock.
const REBUILD: f64 = 0.25;

/// How long after the player's own cast the character counts as casting, in seconds.
const PLAYER_CAST_SECS: f64 = 4.0;

/// Seconds a search for a dungeon's rooms may take before it counts as failed.
const ROOMS_TOO_LONG: f64 = 120.0;

impl Native {
    /// A trap the server lists and never shows going off on the character: a chat line of one
    /// of this landblock's listed spots casting on it, with the character within reach of that
    /// spot. Told to Escape Hazards as a hurt of nothing.
    fn trap_fired(&self, frame: &HookFrame<'_>) -> Option<pyreal_automation::hazard::HazardHit> {
        let me = frame.places.player()?;
        let block = u16::try_from(me.cell.0 >> 16).ok()?;
        let world = dun_patrol::hazard_world_of(frame);
        let spots = pyreal_navigation::dungeon::known_hazards::spots(
            world,
            self.dun_patrol.learned.rows(),
            block,
        );
        let (mx, my, mz) = crate::places::global(&me);
        let near = |s: &pyreal_navigation::dungeon::portals::PatrolPortal| {
            #[allow(clippy::cast_possible_truncation)]
            let at = Position::new(
                CellId(s.cell),
                Frame::new(
                    Vec3::new(s.x as f32, s.y as f32, s.z as f32),
                    Quat::IDENTITY,
                ),
            );
            let (x, y, z) = crate::places::global(&at);
            (z - mz).abs() < 3.0
                && pyreal_primitives::num::math::hypot(x - mx, y - my)
                    < s.radius + crate::nav::TRAP_SWAY + 1.0
        };
        let spot = frame.chat.iter().find_map(|l| {
            spots.iter().find(|s| {
                !s.name.is_empty() && l.body.starts_with(&format!("{} cast", s.name)) && near(s)
            })
        })?;
        Some(pyreal_automation::hazard::HazardHit {
            amount: 0,
            what: spot.name.clone(),
        })
    }

    /// The engine for `character` on `world`, its log in `dir`'s `automation` folder and its
    /// settings in the suite folder `RynthSuite` inside `dir` (in memory with none, and the
    /// defaults). The suite's folders are made, and the files of the earlier `automation` folder
    /// are copied into it, once ([`files::suite`]).
    #[must_use]
    pub fn open(dir: Option<&Path>, world: &str, character: &str) -> Self {
        Self::open_on(dir, world, character, None)
    }

    /// The same; with `wall_start_ms`, the log's times follow the frame clock from that time of
    /// day (UTC) at frame time 0, for a run on a simulated clock.
    #[must_use]
    pub fn open_on(
        dir: Option<&Path>,
        world: &str,
        character: &str,
        wall_start_ms: Option<u64>,
    ) -> Self {
        Self::open_in(dir, None, world, character, wall_start_ms)
    }

    /// The same, the settings kept in the suite folder `suite` (`RynthSuite` inside `dir` when
    /// none is given).
    #[must_use]
    pub fn open_in(
        dir: Option<&Path>,
        suite: Option<&Path>,
        world: &str,
        character: &str,
        wall_start_ms: Option<u64>,
    ) -> Self {
        let now_unix = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0));
        let offset = pyreal_client_runtime::platform::clock::local_utc_offset_secs(now_unix);
        let frames = Arc::new(match wall_start_ms {
            Some(start) => FrameClock::simulated(start, 0),
            None => FrameClock::new(offset),
        });
        let clock: Arc<dyn Clock> = frames.clone();
        let mut log = dir.map_or_else(Log::in_memory, |d| Log::for_character(d, character));
        let files = dir.map(|d| {
            let root = suite.map_or_else(|| files::suite::inside(d), Path::to_owned);
            files::layout::Files::new(&root, world, character).with_settings(d)
        });
        if let (Some(f), Some(d)) = (&files, dir) {
            // Every folder of the server, then what the earlier folder had, then the loose files
            // of still earlier versions.
            let mut said = f.make_tree();
            said.extend(files::suite::bring_across(
                f,
                &d.join(files::suite::OLD_FOLDER),
            ));
            files::layout::migrate(f);
            for line in said {
                log.push(pyreal_automation::LogLine::new(
                    clock.wall(),
                    pyreal_automation::LineKind::Note,
                    &line,
                ));
            }
        }
        let mut n = Self::with(clock, log, character, files);
        n.frames = Some(frames);
        world.clone_into(&mut n.world_name);
        n
    }

    /// The engine on `clock` with `log`, its settings read from the character's `files` where
    /// given.
    #[must_use]
    pub fn with(
        clock: Arc<dyn Clock>,
        log: Log,
        character: &str,
        files: Option<files::layout::Files>,
    ) -> Self {
        let mut engine = Automation::new(Arc::clone(&clock), Settings::default(), log);
        let doc = files
            .as_ref()
            .map(files::layout::Files::load)
            .unwrap_or_default();
        let dir = files.is_some().then_some(&doc);
        let mut buff: BuffSettings = settings_file(dir, "auto-buff.toml", buff_settings);
        let mut heal: HealSettings = settings_file(dir, "auto-heal.toml", heal_settings);
        heal.items.extend(files::import::assist_names(&doc));
        // The vital spells go by Auto-Buff's spell levels.
        heal.levels = buff.levels.unwrap_or_default();
        // The Items window's mana stones and charges are what Recharge Items refills from.
        let listed = items::assist_rows(&doc.section("items"));
        buff.recharge.sources = items::recharge_sources(&listed, &buff.recharge.sources);
        let mut looting = inventory::Looting::new();
        let text = dir.map(|d| d.feature_text("auto-loot.toml"));
        let (profile, why) = text
            .as_deref()
            .map_or((None, None), inventory::loot_profile);
        if let Some(why) = why {
            cat_log!(warn, "automation", LogCat::General, "{why}");
        }
        let (rynth, problems) = text.as_deref().map_or_else(
            || (pyreal_automation::RynthSettings::default(), Vec::new()),
            inventory::rynth_settings,
        );
        for why in problems {
            cat_log!(warn, "automation", LogCat::General, "{why}");
        }
        // The Rynth looter's Mana tap with macro off is Recharge Items' too.
        buff.recharge.macro_off = rynth.mana_tap_macro_off;
        let fight = settings_file(dir, "auto-combat.toml", combat::combat_settings);
        let (fights, combat_handle) = pyreal_automation::auto_combat::<Command>(fight);
        let in_force = InForce {
            heal: heal.clone(),
            held: [false; 3],
            buff: buff.clone(),
        };
        let buff_need = pyreal_automation::BuffNeed::default();
        let kept_casts = pyreal_automation::KeptCasts::new(kept_casts_of(&doc.kept("item_buffs")));
        engine.add(Box::new(
            AutoBuff::new(buff)
                .with_need(buff_need.clone())
                .with_kept(kept_casts.clone()),
        ));
        engine.add(Box::new(
            AutoHeal::new(heal)
                .with_drain(Box::new(combat_handle.clone()))
                .with_scripts(combat_handle.scripts()),
        ));
        if let Some(name) = profile {
            let text = files
                .as_ref()
                .and_then(|f| loot_edit::text_in(&f.loot_dir(), &name));
            looting.set_profile(&name, text.as_deref());
        }
        let vendoring = auto_vendor::Vendoring::new(settings_file(
            dir,
            "auto-vendor.toml",
            auto_vendor::settings,
        ));
        let rynth = RynthLoot::new(rynth).with_stone_names(items::stone_names(&listed));
        let chest_shown = rynth.chest_shown();
        let salvage_shown = rynth.salvage_shown();
        let per_day = rynth.per_day_shared();
        let sell_marks = rynth.sell_marks_shared();
        let sort = rynth_sort::RynthSort::new(files.as_ref(), character, rynth.cram_aside());
        engine.add(Box::new(rynth));
        // Auto-Sell keeps its settings at their defaults; an older file's are passed over.
        engine.add(Box::new(AutoSell::default()));
        let tables = weakness::Tables::new(files.as_ref().map(|f| f.root.as_path()));
        combat_handle.set_weaknesses(tables.handle());
        looting.set_tables(std::rc::Rc::clone(&tables.shared));
        combat_handle.set_patterns(combat::match_patterns());
        if let Some(text) = files
            .as_ref()
            .and_then(|f| std::fs::read_to_string(f.damage_book_path()).ok())
        {
            combat_handle.set_damage_book(pyreal_automation::combat::kill_shot::DamageBook::read(
                &text,
            ));
        }
        for a in fights {
            engine.add(a);
        }
        let mut where_to_hunt: hunt::WhereToHunt =
            settings_file(dir, hunt::FILE, hunt::where_to_hunt);
        // A patrol does not outlast the session: Patrol On Login starts one afresh.
        where_to_hunt.patrol = false;
        let (hunts, hunt_handle) = pyreal_automation::hunting::<Command>(
            where_to_hunt.settings(),
            Some(combat_handle.clone()),
        );
        for a in hunts {
            engine.add(a);
        }
        hunt_handle.set_area(where_to_hunt.area());
        let mut route_trouble = None;
        if let (Some(name), Some(f)) = (&where_to_hunt.route, &files) {
            match hunt::load_route(&f.routes_dir(), name) {
                Ok(r) => hunt_handle.set_route(Some(r)),
                Err(why) => route_trouble = Some(why),
            }
        }
        let mut follow: FollowSettings = settings_file(dir, "follow.toml", follow_settings);
        follow.take_portals = where_to_hunt.follow_portals;
        for a in follow_and_assist::<Command>(follow.clone()) {
            engine.add(a);
        }
        let asked_options = Asked {
            pace: Some(pyreal_plugin_api::pace::Pace::chat()),
            ..Asked::default()
        };
        // Last, so Auto-Buff and Auto-Heal go before death recovery at its priority.
        let away_host = away::AwayHost::new(settings_file(dir, away::FILE, away::stay_safe));
        let recall_settings = settings_file(dir, away::FILE, recall::settings);
        engine.set_limits(away_host.stay_safe.limits());
        hunt_handle.set_escape_hazards(away_host.stay_safe.escape_hazards);
        let (hunting, away) =
            pyreal_automation::keep_hunting::<Command>(away_host.stay_safe.away());
        for a in hunting {
            engine.add(a);
        }
        away.set_resume(hunt_handle.resume());
        engine.add(Box::new(pyreal_automation::Rewear::new(away.clone())));
        engine.add(Box::new(pyreal_automation::WeaponLost::new(
            combat_handle.clone(),
            away.clone(),
        )));
        let autotrade = autotrade::AutoTrade::new(&doc);
        let trade_shop = trade_shop::TradeShop::new(&doc);
        let buff_bot = buff_bot::BuffBotHost::new(&doc);
        engine.add(buff_bot.holder());
        let meta_casts = meta_cast::MetaCast::default();
        engine.add(meta_casts.holder());
        let diag = diag::DiagSettings::from_table(&doc.section(diag::SECTION));
        let crafting = crafting::CraftSettings::from_table(&doc.section(crafting::SECTION));
        combat_handle.set_kit_settings(crafting.kits(), Duration::ZERO);
        let fellow = fellow::Fellow::new(&doc.section("fellowship"));
        engine.add(autotrade.holder());
        let mt = doc.section("metas");
        let chosen = mt
            .get("chosen")
            .and_then(toml::Value::as_str)
            .map(str::to_owned);
        let meta_on = mt.get("on").and_then(toml::Value::as_bool) == Some(true);
        let mut asks = Vec::new();
        let mut kept_automation = kept::Kept::default();
        let mut pause_why = None;
        let mut login_paused = false;
        if let Some(d) = dir {
            // Every other switch, the rows' toggles and the pause, asked again through the gate.
            let mut k = kept::Kept::from_table(&d.kept("automation"));
            asks.extend(switches_again(&k.on));
            for (f, pressed) in &k.toggles {
                asks.extend(pressed.iter().map(|i| Ask::Toggle(*f, *i, true)));
            }
            // One a safety stop ended waits for the player, whatever Start Macro On Login says.
            let start = away_host.stay_safe.start_on_login;
            let lost_link = pyreal_automation::HardStop::Disconnected.paused_line();
            let safety = k.paused && k.why.as_ref().is_some_and(|w| *w != lost_link);
            if start && !safety {
                k.set_paused(false);
            } else if k.why.is_some() {
                asks.push(Ask::Pause);
                pause_why = k.why.clone();
            } else if k.paused || (meta_on && chosen.is_some()) || !k.on.is_empty() {
                asks.push(Ask::Pause);
                pause_why = Some(LOGIN_PAUSED.to_owned());
                login_paused = true;
            }
            kept_automation = k;
        }
        // Hunt On Login and Patrol On Login start once the character's place is known
        // ([`Native::login_start`]).
        let login_start = where_to_hunt.on_login || where_to_hunt.patrol_on_login;
        let _ = character;
        let mut metas_host = metas::Metas::default();
        metas_host.dir = files.as_ref().map(files::layout::Files::metas_dir);
        metas_host.routes = files.as_ref().map(files::layout::Files::routes_dir);
        metas_host.relist();
        // The runner forgets the meta it had, for this character's own.
        metas_host
            .to_runner
            .push_back(Value::map().with("kind", "clear"));
        metas_host.edit.debug = mt.get("debug").and_then(toml::Value::as_bool) == Some(true);
        metas_host.debug_kept = metas_host.edit.debug;
        metas_host.on_kept = meta_on;
        if let Some(c) = &chosen {
            match metas_host.choose(c) {
                Ok(()) => metas_host.want_on = meta_on,
                Err(e) => cat_log!(warn, "automation", LogCat::General, "{e}"),
            }
        }
        let kept_schedule = meta_schedule::MetaSchedule::read(&doc.section(meta_schedule::SECTION));
        let mut native = Self {
            engine,
            world: ClientWorld {
                recall_way: recall_settings.after_death.clone(),
                ..ClientWorld::new()
            },
            character: character.to_owned(),
            world_name: String::new(),
            clock,
            in_flight: BTreeMap::new(),
            leg_walk: None,
            rooms_found: BTreeMap::new(),
            rooms_asking: None,
            route_lines: Vec::new(),
            walks: walks::WalkAsking::default(),
            server_status: pyreal_automation::StatusOutbox::new(),
            settled: Vec::new(),
            inputs: Vec::new(),
            catalogue: None,
            book: None,
            built: None,
            last_effects: BTreeMap::new(),
            last_health: None,
            deaths: deaths::DeathCount::default(),
            hurt_at: None,
            player_cast_at: None,
            hand_casts: 0,
            moved_out: Vec::new(),
            asks,
            loot_load_later: None,
            frames: None,
            looting,
            scribe: scribe::Desk::default(),
            chest_shown,
            salvage_shown,
            per_day,
            per_day_file: None,
            sell_marks,
            to_junk: Vec::new(),
            vtank_loot_from: (None, None),
            anim_stuck: pyreal_automation::anim_stuck::AnimStuckWatch::default(),
            vendoring,
            loot_edit: loot_edit::Desk::default(),
            settings_serial: next_serial(),
            in_force,
            stocked: None,
            tidy_asked: false,
            follow,
            following: following::Following::default(),
            heard: BTreeMap::new(),
            clients: BTreeMap::new(),
            peers_out: Vec::new(),
            said_at: None,
            combat: combat_handle,
            fighting: combat::Fighting::new(),
            weakness: tables,
            fielded: None,
            files,
            route_listing: files::listing::Listing::default(),
            doc,
            tested: Vec::new(),
            page_shown: false,
            pet_reads: Vec::new(),
            pet_life: None,
            pets_window: None,
            profile_asks: Vec::new(),
            ammo_window: false,
            window_lines: Vec::new(),
            oracle_words: Vec::new(),
            vision_words: Vec::new(),
            asked_options,
            buff_need,
            kept_casts,
            played: Played::default(),
            reads_tell_casts: false,
            need_asked: std::sync::atomic::AtomicBool::new(false),
            left_out_asked: false,
            pickup: pickup::Pickup::default(),
            chest_hold: pickup::ChestHold::default(),
            fellow,
            browsing: None,
            autotrade,
            trade_shop,
            watching_fellows: false,
            buff_bot,
            meta_casts,
            diag,
            crafting,
            auto_confirm: crafting::AutoConfirm::default(),
            kits_looked: f64::NEG_INFINITY,
            tinker: tinkering::Tinkering::default(),
            cast_warning: cast_warning::CastWarning::default(),
            meta_heard: Vec::new(),
            traced: None,
            gear: active_gear::ActiveGear::default(),
            dirty: dirty_fighting::DirtyFighting::default(),
            timed: timed::TimedCommandSet::default(),
            timed_run: timed::TimedCommandScheduler::default(),
            timed_now_ms: 0,
            downed: false,
            routing: false,
            dun_patrol: dun_patrol::DunPatrol::default(),
            through_doors: through_doors::ThroughDoors::default(),
            dun_explore: dun_explore::DunExplore::default(),
            dun_hunt: dun_hunt::DunHunt::default(),
            login_start,
            pack_fill: None,
            packs_here: packs_here::PacksHere::default(),
            hunt_outdoors: None,
            hunt_ported: false,
            hazards_seen_at: None,
            away,
            away_host,
            recall_settings,
            death_recall: recall::DeathRecall::default(),
            low_components: recall::LowComponents::default(),
            end_watch: end_rules::EndWatch::default(),
            recall_after: None,
            recall_again: None,
            recall_wields: 0,
            hard_seen: false,
            explore_seen: false,
            hunt: hunt_handle,
            where_to_hunt,
            route_trouble,
            route_edit: route_edit::RouteEdit::default(),
            nav_picked: None,
            nav_lap_landblock: None,
            dun_routes: dun_routes::DunRoutes::default(),
            dun_nav_to: dun_nav_to::DunNavTo::default(),
            camp: camp::Camp::default(),
            camp_window: false,
            threads: threads::Threads::default(),
            trip: trip_again::Trip::default(),
            nav_recalls: Vec::new(),
            kept_written: kept_automation.clone(),
            stopped_run: None,
            before_stop: (false, None),
            kept: kept_automation,
            end_ammo: false,
            pause_why,
            login_paused,
            stance_hold: stance_hold::StanceHold::default(),
            metas: metas_host,
            metas_kept: (chosen, meta_on),
            meta_schedule: kept_schedule,
            rynth_sort: sort,
        };
        // The Navigation window opens on the route Hunting a route follows.
        native.nav_settings_read();
        // VirindiTank routes left where the route list can't see them, said once.
        let strays = native.nav_strays_notice();
        if !strays.is_empty() {
            native.world.told.push(strays);
        }
        native.nav_route_chosen();
        let restored = std::mem::take(&mut native.doc.restored);
        native.world.told.extend(restored);
        native.pack_fill_begin();
        native
    }

    /// The route files in the server's `Nav/` folder, by name, as the windows list them: the
    /// folder is looked at again once a second, so a route added, renamed or taken out shows
    /// within a second.
    #[must_use]
    pub fn route_names(&self) -> Vec<String> {
        self.files
            .as_ref()
            .map(|f| self.route_listing.get(&f.routes_dir(), hunt::route_names))
            .unwrap_or_default()
    }

    /// The route files in `Nav/` as they are this moment, for a command that names one.
    #[must_use]
    pub fn route_names_now(&self) -> Vec<String> {
        self.route_listing.forget();
        self.route_names()
    }

    /// Where to Hunt changed in the window: the route read, the area and the revisit time set,
    /// and all of it kept.
    pub fn set_where_to_hunt(&mut self, w: hunt::WhereToHunt) {
        // The Patrol key lays the patrol afresh from where the character stands, with Explore
        // chosen starts the explore, and with Patrol Follows Monsters on starts the hunt's
        // rounds. Turned off, the patrol following the monsters ends, and so does its wait for
        // the next dungeon.
        let pressed = w.patrol && !self.where_to_hunt.patrol;
        let released = !w.patrol && self.where_to_hunt.patrol;
        self.apply_where_to_hunt(w);
        if pressed {
            self.want_patrol();
        } else if released {
            self.dun_patrol.cancel_start();
            self.dun_hunt.cancel_patrol_start();
            if self.dun_hunt.is_patrol() || self.dun_hunt.follows() {
                let dos = self
                    .dun_hunt
                    .end("the Patrol key was turned off", true, true);
                let said = self.said_of(dos);
                if !said.is_empty() {
                    self.world.told.push(said);
                }
            }
        }
    }

    /// The Hunt key pressed in a dungeon: the Dungeon Patrol, started as the Patrol key starts
    /// it, and a line that says so. RynthAi's hunt is for outdoors and names the patrol there
    /// (`StartBlock.InDungeon`).
    pub fn hunt_patrol(&mut self) {
        if !self.dun_patrol.patrol_off {
            self.tell(hunt::HUNT_KEY_PATROLS.to_owned());
        }
        let mut w = self.where_to_hunt.clone();
        w.patrol = true;
        self.set_where_to_hunt(w);
    }

    /// Hunting an area that began outdoors and went through a portal into a dungeon is switched
    /// off once it takes the turn there, as RynthAi's hunt ends in a dungeon (`StopHunt("went
    /// into a dungeon")`). A building walked into is hunted on, and so is a hunt begun indoors.
    fn hunt_in_dungeon_step(&mut self) {
        if !self.engine.is_on(BotFeature::CombatRoam) {
            self.hunt_outdoors = None;
            self.hunt_ported = false;
            return;
        }
        if self.world.obs.portal_space {
            self.hunt_ported = true;
            return;
        }
        let Some(here) = self.world.obs.position else {
            return;
        };
        let began_outdoors = *self.hunt_outdoors.get_or_insert(!here.indoors());
        if !here.indoors() {
            self.hunt_ported = false;
            return;
        }
        if began_outdoors && self.hunt_ported && self.engine.current() == Some("hunt-area") {
            self.hunt_outdoors = None;
            self.hunt_ported = false;
            self.asks.push(Ask::Switch(BotFeature::CombatRoam, false));
            self.tell(hunt::HUNT_WENT_INTO_DUNGEON.to_owned());
        }
    }

    /// The run was stopped (Stop All, the panic key, RynthSuite off, the watchdog): a patrol being
    /// laid is dropped, the dungeon hunt ends with its wait for the next dungeon, Camp ends, and
    /// the Patrol key shows off, so nothing of theirs turns the run back on.
    fn stop_patrols(&mut self, why: &str) {
        self.dun_patrol.cancel_start();
        self.dun_nav_to.cancel_start();
        self.dun_explore.cancel_start();
        let dos = self.dun_hunt.halt(why);
        let said = self.said_of(dos);
        if !said.is_empty() {
            self.world.told.push(said);
        }
        self.end_camp(why);
        self.set_patrol_flag(false);
    }

    /// Show the Patrol key on or off, kept as the rest of Where to Hunt is, with no start.
    fn set_patrol_flag(&mut self, on: bool) {
        if self.where_to_hunt.patrol == on {
            return;
        }
        let mut w = self.where_to_hunt.clone();
        w.patrol = on;
        self.apply_where_to_hunt(w);
    }

    /// Where to Hunt set, read and kept.
    fn apply_where_to_hunt(&mut self, w: hunt::WhereToHunt) {
        if w == self.where_to_hunt {
            return;
        }
        if w.route != self.where_to_hunt.route {
            self.route_trouble = None;
            let route = match (&w.route, &self.files) {
                (Some(name), Some(f)) => match hunt::load_route(&f.routes_dir(), name) {
                    Ok(r) => Some(r),
                    Err(why) => {
                        self.route_trouble = Some(why);
                        None
                    }
                },
                _ => None,
            };
            self.hunt.set_route(route);
        }
        let chosen = w.route != self.where_to_hunt.route;
        if w.follow_portals != self.where_to_hunt.follow_portals {
            let on = if w.follow_portals { "yes" } else { "no" };
            if let Err(why) = self.engine.set_option(BotFeature::Follow, "portals", on) {
                cat_log!(warn, "automation", LogCat::General, "{why}");
            }
        }
        self.hunt.set_area(w.area());
        self.hunt.set_settings(w.settings());
        self.where_to_hunt = w;
        if chosen {
            self.nav_route_chosen();
        }
        if let Err(e) = self
            .doc
            .set_feature_text(hunt::FILE, &hunt::where_to_hunt_toml(&self.where_to_hunt))
        {
            cat_log!(warn, "automation", LogCat::General, "{e}");
            return;
        }
        if let Err(e) = self.save() {
            cat_log!(
                warn,
                "automation",
                LogCat::General,
                "The hunt settings could not be kept: {e}"
            );
        }
    }

    /// How near a nav point is reached, in metres: a leader followed and a route's points both,
    /// as RynthAi's one nav reach was.
    #[must_use]
    pub fn nav_reach(&self) -> f32 {
        self.where_to_hunt.arrive
    }

    /// The player changed the nav reach: in force at once, and kept in the character's follow and
    /// hunt settings.
    pub fn set_nav_reach(&mut self, metres: f32) {
        let (near, far) = hunt::NAV_REACH;
        let metres = metres.clamp(near, far);
        let tenths = (f64::from(metres) * 100.0).round() / 100.0;
        self.follow.range = metres;
        if let Err(why) = self
            .engine
            .set_option(BotFeature::Follow, "range", &tenths.to_string())
        {
            cat_log!(warn, "automation", LogCat::General, "{why}");
        }
        self.where_to_hunt.arrive = metres;
        self.hunt.set_settings(self.where_to_hunt.settings());
        let mut follow: toml::Table = self
            .doc
            .feature_text("follow.toml")
            .parse()
            .unwrap_or_default();
        follow.insert("range".into(), tenths.into());
        let kept = self
            .doc
            .set_feature_text("follow.toml", &follow.to_string())
            .and_then(|()| {
                let hunt = hunt::where_to_hunt_toml(&self.where_to_hunt);
                self.doc.set_feature_text(hunt::FILE, &hunt)
            })
            .and_then(|()| self.save().map_err(|e| e.to_string()));
        if let Err(e) = kept {
            cat_log!(
                warn,
                "automation",
                LogCat::General,
                "The nav reach could not be kept: {e}"
            );
        }
    }

    /// The Staying Safe settings changed in the window: kept, and the run's limits follow.
    pub fn set_stay_safe(&mut self, s: away::StaySafe) {
        if s == self.away_host.stay_safe {
            return;
        }
        self.away_host.stay_safe = s;
        self.engine.set_limits(s.limits());
        self.away.set_settings(s.away());
        self.hunt.set_escape_hazards(s.escape_hazards);
        if let Err(e) = self.keep_stay_safe() {
            cat_log!(warn, "automation", LogCat::General, "{e}");
            return;
        }
        if let Err(e) = self.save() {
            cat_log!(
                warn,
                "automation",
                LogCat::General,
                "Keep Hunting's settings could not be kept: {e}"
            );
        }
    }

    /// Staying Safe's and the recalls' settings into the character's `[keep_hunting]` table.
    fn keep_stay_safe(&mut self) -> Result<(), String> {
        let mut doc: toml::Table = away::stay_safe_toml(&self.away_host.stay_safe)
            .parse()
            .unwrap_or_default();
        recall::write_into(&self.recall_settings, &mut doc);
        self.doc
            .set_feature_text(away::FILE, &doc.to_string())
            .map_err(|e| e.to_string())
    }

    /// The recall settings changed: kept, and the watchdog's recall follows.
    pub fn set_recall_settings(&mut self, s: recall::RecallSettings) {
        if s == self.recall_settings {
            return;
        }
        self.world.recall_way = s.after_death.clone();
        self.recall_settings = s;
        if let Err(e) = self.keep_stay_safe() {
            cat_log!(warn, "automation", LogCat::General, "{e}");
            return;
        }
        if let Err(e) = self.save() {
            cat_log!(
                warn,
                "automation",
                LogCat::General,
                "The recall settings could not be kept: {e}"
            );
        }
    }

    /// Recall On Death, the watchdog's recall and Recall When Low On Components, after the
    /// engine's own actions.
    fn recalls(
        &mut self,
        frame: &HookFrame<'_>,
        actions: &mut crate::actions::ActionQueue,
        chat_out: &mut Vec<String>,
    ) {
        let Some(me) = frame.world.player else {
            self.recall_after = None;
            return;
        };
        let running = self.engine.phase() == pyreal_automation::Phase::Running;
        let seen = recall::Seen {
            now: frame.local_time,
            deaths: self.world.obs.deaths,
            alive: frame
                .view
                .vital(me, pyreal_client_contract::Vital::Health)
                .is_some_and(|(cur, _)| cur > 0),
            portal: frame.session.portal_space,
            landblock: frame.places.player().map(|p| p.cell.0 >> 16),
            running,
        };
        let nav_allowed = self.world.policy.rule(pyreal_plugin_api::AutoDomain::Nav)
            != pyreal_plugin_api::DomainRule::Deny;
        for o in frame.outcomes {
            use pyreal_client_runtime::frame_hook::Outcome;
            if let Outcome::WeenieError { code } | Outcome::UseDone { failure: code } = o {
                self.world.told.extend(self.death_recall.refused(*code));
            }
        }
        let mut fire = std::mem::take(&mut self.world.recall_asked);
        // A new recall, or one a death begins again, counts its wands afresh.
        let under_way = self.death_recall.pending() || self.recall_again.is_some();
        if fire || !seen.alive || !under_way {
            self.recall_wields = 0;
        }
        if self.recall_again.is_some_and(|t| seen.now >= t) {
            self.recall_again = None;
            fire = true;
        }
        match self
            .death_recall
            .step(&self.recall_settings.after_death, &seen)
        {
            recall::Step::Fire => fire = true,
            recall::Step::Say(line) => self.world.told.push(line),
            recall::Step::Wait => {}
        }
        if fire && nav_allowed {
            if let Some(why) = self.fire_recall(frame, actions) {
                self.death_recall.give_up();
                self.world.told.push(why);
            }
        }
        if running {
            // The player, or a meta, has gone on.
            self.recall_after = None;
        }
        self.recall_step(frame, &seen, actions, chat_out);
        // Half a pack at sign-in would read as low on everything.
        if !self.packs_here.look(frame.world, frame.local_time) {
            return;
        }
        let held = crate::observe::held_items(frame);
        let counts = recall::component_counts(held.keys().filter_map(|id| {
            let w = frame.world.weenie(ObjectId(*id))?;
            (w.pwd.obj_type & item_type::SPELL_COMPONENTS != 0)
                .then(|| (w.pwd.name.as_str(), w.pwd.stack_size.map_or(1, u32::from)))
        }));
        let low = self
            .low_components
            .check(&self.recall_settings, running, &counts);
        if let recall::Low::Still(low) = &low {
            self.world.told.push(format!(
                "Components remain low ({low}). The macro will stop for low components again only after you restock and supplies fall back to the threshold."
            ));
        }
        if let recall::Low::Stop(low) = low {
            let home = if nav_allowed {
                self.recall_settings.ends.low_components
            } else {
                end_rules::Home::Stay
            };
            // RynthAi stops the macro here, so the run stays off until the player starts it.
            self.engine.stop_because(
                &mut self.world,
                &format!("Low components ({low}). Macro stopped{}.", home.then()),
            );
            self.recall_after = end_rules::Recall::new(home, &seen);
            // The command needs no halt carried out first, as a spell does.
            if home == end_rules::Home::Lifestone {
                self.recall_step(frame, &seen, actions, chat_out);
            }
            return;
        }
        self.end_step(frame, &seen, nav_allowed);
    }

    /// The stops of Pyreal's own, and the recall after one of the watchdog's.
    fn end_step(&mut self, frame: &HookFrame<'_>, seen: &recall::Seen, nav_allowed: bool) {
        use end_rules::{Ended, Home};
        let explored = self.dun_explore.is_done();
        let explored_now = !std::mem::replace(&mut self.explore_seen, explored) && explored;
        let hard = self.engine.hard_stop().cloned();
        let hard_now = hard.filter(|_| !self.hard_seen);
        self.hard_seen = self.engine.hard_stop().is_some();
        let rules = self.recall_settings.ends;
        if let Some(stop) = hard_now {
            let home = rules.after(&stop);
            if home != Home::Stay {
                if self.end_watch.ran(seen.now) < end_rules::JUST_STARTED {
                    self.world.told.push(
                        "Recall skipped because the macro stopped within 10 seconds of starting."
                            .to_owned(),
                    );
                } else if nav_allowed {
                    self.world
                        .told
                        .push(format!("Macro stopped{}.", home.then()));
                    self.recall_after = end_rules::Recall::new(home, seen);
                } else {
                    self.world.told.push(end_rules::NOT_ALLOWED.to_owned());
                }
            }
        }
        if matches!(self.engine.phase(), pyreal_automation::Phase::Paused { .. }) {
            return;
        }
        // An explore that was all that ran ends the run as it is done.
        let going = seen.running
            || (explored_now
                && !matches!(self.engine.phase(), pyreal_automation::Phase::Stopped(_)));
        if !going {
            self.end_watch.over();
            return;
        }
        let obs = &self.world.obs;
        if !seen.alive
            || seen.portal
            || obs.arriving
            || obs.travelling
            || self.death_recall.pending()
            || self.engine.on_vendor_trip()
        {
            return;
        }
        let facts = self.end_facts(frame, explored_now, &rules);
        match self.end_watch.look(&rules, seen.now, &facts) {
            Ended::No => {}
            Ended::Note(line) => self.world.told.push(line),
            Ended::Stop(why, home) => {
                let line = if nav_allowed || home == Home::Stay {
                    format!("{why}. Macro stopped{}.", home.then())
                } else {
                    format!("{why}. Macro stopped. {}", end_rules::NOT_ALLOWED)
                };
                self.engine.stop_because(&mut self.world, &line);
                self.world.told.push(line);
                if nav_allowed {
                    self.recall_after = end_rules::Recall::new(home, seen);
                }
            }
        }
    }

    /// What the stops of Pyreal's own look at.
    fn end_facts(
        &self,
        frame: &HookFrame<'_>,
        explored_now: bool,
        rules: &end_rules::EndRules,
    ) -> end_rules::Facts {
        let obs = &self.world.obs;
        let burden = frame
            .world
            .player_qualities()
            .map(|q| inventory::burden_of(frame.world, q))
            .filter(|(_, most)| *most > 0)
            .map(|(b, most)| {
                u32::try_from(u64::from(b) * 100 / u64::from(most)).unwrap_or(u32::MAX)
            });
        let kits = obs.character.as_ref().map(|c| {
            c.restoratives
                .iter()
                .filter(|r| r.kind == RestorativeKind::Kit && r.vital == Some(Vital::Health))
                .map(|r| r.count)
                .sum()
        });
        let ammo = obs.field.as_ref().and_then(|f| {
            let kind = f.held().map(|w| w.ammo).filter(|k| *k != 0)?;
            let count = f.ammo.iter().filter(|a| a.kind == kind).map(|a| a.count);
            Some((kind, count.sum()))
        });
        let ammo_makes = rules.ammo.on
            && ammo.is_some_and(|(_, n)| n <= rules.ammo.at)
            && self.combat.ammo_from_bundles(obs, self.clock.now());
        // The dungeon hunt, the patrol and a walk of theirs lay one route after another.
        let own_route = self.engine.is_on(BotFeature::CombatRoute)
            && !self.dun_explore.is_active()
            && !self.dun_hunt.is_active()
            && !self.dun_patrol.is_active()
            && !self.dun_nav_to.on_trip()
            && !self.camp.is_active();
        end_rules::Facts {
            burden,
            kits,
            ammo,
            ammo_makes,
            vitae: Some(obs.vitae),
            route_done: Some(explored_now || (own_route && self.hunt.route_finished())),
        }
    }

    /// The recall after a stop, one frame of it.
    fn recall_step(
        &mut self,
        frame: &HookFrame<'_>,
        seen: &recall::Seen,
        actions: &mut crate::actions::ActionQueue,
        chat_out: &mut Vec<String>,
    ) {
        use end_rules::Go;
        use pyreal_client_runtime::frame_hook::Outcome;
        let Some(mut r) = self.recall_after.take() else {
            return;
        };
        if self.world.policy.rule(pyreal_plugin_api::AutoDomain::Nav)
            == pyreal_plugin_api::DomainRule::Deny
        {
            return;
        }
        let refused = frame.outcomes.iter().find_map(|o| match o {
            Outcome::WeenieError { code } | Outcome::UseDone { failure: code } => r.refused(*code),
            _ => None,
        });
        let busy = frame.world.magic.busy_count > 0 || self.engine.player_has_controls();
        let spell = match r.home() {
            end_rules::Home::Spell(id) => id,
            _ => 0,
        };
        let go = refused.unwrap_or_else(|| r.step(seen, busy, || self.recall_caster(frame, spell)));
        let cmd = match go {
            Go::Wait => None,
            Go::Lifestone => {
                chat_out.push("/lifestone".into());
                None
            }
            Go::Wield(n) => self
                .character(frame)
                .and_then(|c| c.pack_casters.get(n).copied())
                .map(Command::Wield),
            Go::MagicMode => Some(Command::Fight(true)),
            Go::Cast(spell) => Some(Command::Cast {
                spell,
                target: None,
            }),
            Go::Over(line) => {
                self.world.told.push(line);
                return;
            }
            Go::Landed => return,
        };
        self.recall_after = Some(r);
        if let Some(cmd) = cmd {
            self.send_recall(cmd, frame, actions);
        }
    }

    /// What the character has to cast `spell` with.
    fn recall_caster(&mut self, frame: &HookFrame<'_>, spell: u32) -> Option<end_rules::Caster> {
        let c = self.character(frame)?;
        let world = frame.world;
        Some(end_rules::Caster {
            knows: world
                .player_qualities()
                .and_then(|q| q.spell_book.as_ref())
                .is_some_and(|b| b.contains_key(&spell)),
            trained: c.skill(School::Item.skill()).trained,
            held: c.caster.is_some(),
            in_pack: c.pack_casters.len(),
            magic_mode: frame.view.combat_mode() == pyreal_client_contract::combat_mode::MAGIC,
            mana: c.mana.0,
            cost: world
                .magic
                .spell_table
                .as_ref()
                .and_then(|t| t.spells.get(&spell))
                .map_or(0, |b| u32::try_from(b.base_mana).unwrap_or(0)),
        })
    }

    /// The player stopped or paused: a recall after a stop under way goes no further.
    fn call_off_recall(&mut self) {
        self.recall_again = None;
        if self.recall_after.take().is_some() {
            self.world.told.push("Recall canceled.".to_owned());
        }
    }

    /// One try of the chosen recall: the spell from the magic stance, or the item used. Why, where
    /// no try can work.
    fn fire_recall(
        &mut self,
        frame: &HookFrame<'_>,
        actions: &mut crate::actions::ActionQueue,
    ) -> Option<String> {
        let now = frame.local_time;
        let cmd = match &self.recall_settings.after_death.clone() {
            recall::Way::Off => return None,
            recall::Way::Spell(id) => {
                let caster = self.recall_caster(frame, *id)?;
                match recall::spell_try(*id, &caster, &mut self.recall_wields) {
                    recall::SpellTry::Cast => {}
                    recall::SpellTry::Cannot(why) => return Some(why),
                    recall::SpellTry::Wield(n) => {
                        let wand = self.character(frame)?.pack_casters.get(n).copied()?;
                        self.send_recall(Command::Wield(wand), frame, actions);
                        if !self.death_recall.pending() {
                            self.recall_again = Some(now + recall::WIELD_WAIT);
                        }
                        return None;
                    }
                }
                if frame.view.combat_mode() != pyreal_client_contract::combat_mode::MAGIC {
                    let args = Value::map().with("mode", "combat");
                    if let Ok(plan) = crate::actions::plan("combat.set_mode", &args, frame) {
                        let _ = actions.push(NATIVE, plan, now);
                    }
                }
                Command::Cast {
                    spell: *id,
                    target: None,
                }
            }
            recall::Way::Item(name) => {
                let held = crate::observe::held_items(frame);
                let named = |exact: bool| {
                    held.keys().copied().find(|id| {
                        frame.world.weenie(ObjectId(*id)).is_some_and(|w| {
                            if exact {
                                w.pwd.name.eq_ignore_ascii_case(name)
                            } else {
                                w.pwd.name.to_lowercase().contains(&name.to_lowercase())
                            }
                        })
                    })
                };
                match named(true).or_else(|| named(false)) {
                    Some(id) => Command::Use(id),
                    None => return Some(format!("You need {name} in your pack to recall.")),
                }
            }
        };
        self.send_recall(cmd, frame, actions);
        None
    }

    /// One of a recall's commands into the host's queue.
    fn send_recall(
        &self,
        cmd: Command,
        frame: &HookFrame<'_>,
        actions: &mut crate::actions::ActionQueue,
    ) {
        let now = frame.local_time;
        match plan_of(cmd, frame) {
            Ok(mut p) => {
                p.domain = Some(pyreal_plugin_api::AutoDomain::Nav);
                if let Err(e) = actions.push(NATIVE, p, now) {
                    cat_log!(
                        warn,
                        "automation",
                        LogCat::General,
                        "the recall was not sent: {e}"
                    );
                }
            }
            Err(e) => cat_log!(
                warn,
                "automation",
                LogCat::General,
                "the recall was not sent: {e}"
            ),
        }
    }

    /// The folder of the server this character is on, in the suite: where its routes, loot
    /// profiles and the rest are. `None` with no settings folder.
    #[must_use]
    pub fn server_folder(&self) -> Option<PathBuf> {
        self.files.as_ref().map(files::layout::Files::server_dir)
    }

    /// The patrol's search for a dungeon's rooms, in the background: asked of the travel once,
    /// kept by dungeon when found, and the rooms of the dungeon the character is in put in the
    /// observation.
    fn rooms_answered(&mut self, frame: &HookFrame<'_>, nav: &mut crate::nav::Nav) {
        let now = frame.local_time;
        let here = frame
            .places
            .player()
            .filter(|p| p.cell.0 & 0xFFFF >= 0x0100)
            .and_then(|p| u16::try_from(p.cell.0 >> 16).ok());
        for (asked, rooms) in nav.take_rooms() {
            let asked = u16::try_from(asked).unwrap_or(0);
            if self.rooms_asking.is_some_and(|(d, _)| d == asked) {
                self.rooms_asking = None;
            }
            match rooms {
                Ok(g) => {
                    // The dungeon the rooms are in, whatever the character did meanwhile.
                    let dungeon = g
                        .rooms
                        .get(g.start as usize)
                        .and_then(|r| r.cells.first())
                        .and_then(|c| u16::try_from(c.0 >> 16).ok())
                        .unwrap_or(asked);
                    self.rooms_found
                        .insert(dungeon, Arc::new(hunt::rooms_of(&g, dungeon)));
                }
                // Said only of the dungeon the character still stands in; elsewhere it is asked again.
                Err(why) if here == Some(asked) => {
                    self.hunt.rooms_not_found(asked, &why);
                }
                Err(_) => {}
            }
        }
        if let Some(r) = here.and_then(|d| self.rooms_found.get(&d)) {
            if !self
                .world
                .obs
                .rooms
                .as_ref()
                .is_some_and(|o| Arc::ptr_eq(o, r))
            {
                self.world.obs.rooms = Some(Arc::clone(r));
            }
        }
        let Some(wanted) = self.hunt.rooms_wanted().filter(|d| Some(*d) == here) else {
            return;
        };
        if self.rooms_found.contains_key(&wanted) {
            return;
        }
        match self.rooms_asking {
            Some((d, at)) if d == wanted && now - at >= ROOMS_TOO_LONG => {
                self.rooms_asking = None;
                self.hunt.rooms_not_found(wanted, "it took too long");
            }
            Some((d, _)) if d == wanted => {}
            _ => {
                self.rooms_asking = Some((wanted, now));
                nav.ask_rooms(i64::from(wanted));
            }
        }
    }

    /// A journey of the engine's arrived: how it went, for the line that says so.
    pub(crate) fn journey_done(&mut self, how: &Value) {
        self.world.obs.journeys.push(away::journey_of(how));
    }

    /// The While You Were Away report of the run that just ended, once.
    pub fn take_away_report(&mut self) -> Option<pyreal_automation::AwayReport> {
        self.away_host.take_report()
    }

    /// A setting of `feature` asked of the engine, for the next tick.
    pub fn set_option(&mut self, feature: BotFeature, key: &str, value: &str) {
        self.asked_options
            .options
            .push((feature, key.to_owned(), value.to_owned()));
    }

    /// The fights' events this frame: for Auto-Combat at the next tick, each monster's health,
    /// and Auto-Loot's kills.
    pub fn fight_events(
        &mut self,
        events: &[pyreal_plugin_api::CombatEvent],
        frame: &HookFrame<'_>,
    ) {
        self.fighting.note_effects(frame.effects, frame.local_time);
        if events.is_empty() {
            return;
        }
        use pyreal_plugin_api::combat::{CombatEvent as E, Side};
        self.fighting.note(events, frame.local_time);
        self.weakness.note(events, frame, frame.local_time);
        if events
            .iter()
            .any(|e| matches!(e, E::Kill { own: true, .. }))
        {
            self.keep_damage_book();
        }
        self.looting.note_kills(events, frame);
        if events.iter().any(|e| {
            matches!(
                e,
                E::Damage {
                    side: Side::Dealt,
                    ..
                } | E::Kill { own: true, .. }
            )
        }) {
            self.world.obs.signals.push(Signal::TargetHealth);
        }
        self.world.obs.combat.extend(events.iter().cloned());
        self.fielded = None;
    }

    /// What was learned from the fights, the weakness rows and the damage book, written at logout
    /// and shutdown, with the timed commands' edits and Keep # per day's counts not yet written.
    pub fn flush_learned(&mut self) {
        self.weakness.flush();
        self.keep_damage_book();
        self.keep_per_day();
        self.save_timed();
        self.keep_recording();
        self.rynth_sort.flush();
    }

    /// The damage book written to the character's folder when it learned anything.
    fn keep_damage_book(&mut self) {
        let Some(path) = self
            .files
            .as_ref()
            .map(files::layout::Files::damage_book_path)
        else {
            return;
        };
        let Some(text) = self.combat.damage_book_to_keep() else {
            return;
        };
        if let Some(d) = path.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        if let Err(e) = pyreal_client_runtime::platform::files::write(&path, text.as_bytes()) {
            cat_log!(
                warn,
                "automation",
                LogCat::Combat,
                "the damage book was not kept: {e}"
            );
        }
    }

    /// The player changed Auto-Combat's rules: in force at once, and kept in the character's
    /// monster rules list.
    pub fn set_combat_rules(&mut self, rules: pyreal_automation::MonsterRules) {
        self.combat.set_rules(rules);
        // The attack on a monster now left alone would repeat until it dies.
        let target = self.combat.target();
        let left_alone = self.world.obs.field.as_deref().is_some_and(|f| {
            f.monsters
                .iter()
                .any(|m| Some(m.id) == target && self.combat.rule_of(m).ignores())
        });
        if left_alone && self.engine.is_on(BotFeature::Combat) {
            pyreal_automation::World::end_attack(&mut self.world);
        }
        self.keep_combat_settings();
    }

    /// The player changed one of Auto-Combat's ranges: in force at once, and kept in the
    /// character's settings.
    pub fn set_combat_range(&mut self, change: RangeChange) {
        let mut s = self.combat.settings();
        match change {
            RangeChange::Monster(m) => s.range = m.clamp(2.0, combat::MAX_RANGE),
            RangeChange::Ring(m) => s.ring_range = m.clamp(0.0, combat::MAX_RANGE),
            RangeChange::Blast(m) => s.blast_range = m.clamp(0.0, combat::MAX_RANGE),
        }
        self.combat.set_settings(s);
        self.keep_combat_settings();
    }

    /// The player changed the summoner's or the pull's settings in the Monsters window: in force
    /// at once, and kept in the character's settings.
    pub fn set_pets_and_kite(&mut self, change: &combat::PetsAndKite) {
        let mut s = self.combat.settings();
        change.apply(&mut s);
        self.combat.set_settings(s);
        self.keep_combat_settings();
    }

    /// Auto-Combat's settings kept in the character's files, but for what a meta's options set.
    fn keep_combat_settings(&mut self) {
        let mut t = combat::by_key(&self.combat.settings());
        self.metas.combat_set.retain(|k, (meta, kept)| {
            // One the player changed since is the player's.
            if t.get(k) != meta.as_ref() {
                return false;
            }
            match kept {
                Some(v) => t.insert(k.clone(), v.clone()),
                None => t.remove(k),
            };
            true
        });
        let text = combat::of_keys(t).to_string();
        if let Err(e) = self.doc.set_feature_text("auto-combat.toml", &text) {
            cat_log!(warn, "automation", LogCat::Combat, "{e}");
            return;
        }
        if let Err(e) = self.save() {
            cat_log!(
                warn,
                "automation",
                LogCat::Combat,
                "Auto-Combat's rules could not be kept: {e}"
            );
        }
    }

    /// Why the world refuses `f` now, in its own words, or `None` when it allows it.
    fn refusal(&self, f: BotFeature) -> Option<String> {
        let ctx = self.engine.status().context;
        let g = pyreal_plugin_api::gate(
            self.world.policy(),
            self.world.policy_origin(),
            f,
            None,
            &ctx,
        );
        if !g.is_refused() {
            return None;
        }
        let mut why = g.sentence().unwrap_or_default();
        if let Some(n) = self.world.policy().notes.as_deref().map(str::trim) {
            if !n.is_empty() {
                why.push_str(&format!(" The server says: \"{n}\""));
            }
        }
        Some(why)
    }

    /// The loot profiles in the server's `Loot/` folder, by file name, sorted.
    #[must_use]
    pub fn loot_profiles(&self) -> Vec<String> {
        let Some(f) = &self.files else {
            return Vec::new();
        };
        let mut names: Vec<String> = std::fs::read_dir(f.loot_dir())
            .map(|d| {
                d.filter_map(Result::ok)
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .filter(|n| {
                        std::path::Path::new(n)
                            .extension()
                            .is_some_and(|e| e.eq_ignore_ascii_case("utl"))
                    })
                    .collect()
            })
            .unwrap_or_default();
        names.sort_by_key(|n| n.to_lowercase());
        names
    }

    /// The loot profile Auto-Loot uses, as the character's file holds it.
    #[must_use]
    pub fn loot_profile(&self) -> Option<String> {
        inventory::loot_profile(&self.doc.feature_text("auto-loot.toml")).0
    }

    /// The looter's settings as the character's file holds them.
    #[must_use]
    pub fn rynth_loot_choice(&self) -> pyreal_automation::RynthSettings {
        inventory::rynth_settings(&self.doc.feature_text("auto-loot.toml")).0
    }

    /// What the chest looter has picked and how its run stands.
    #[must_use]
    pub fn chest_seen(&self) -> pyreal_automation::ChestSeen {
        self.chest_shown
            .lock()
            .map(|s| s.clone())
            .unwrap_or_default()
    }

    /// How salvaging stands under the Rynth looter.
    #[must_use]
    pub fn salvage_seen(&self) -> pyreal_automation::SalvageSeen {
        self.salvage_shown
            .lock()
            .map(|s| s.clone())
            .unwrap_or_default()
    }

    /// Change one of the Rynth looter's settings, by its `rynth_` key: in force at once and
    /// kept in the character's file.
    ///
    /// # Errors
    /// The world does not allow Auto-Loot, the key or the value is not taken, or the file was
    /// not kept.
    pub fn set_rynth_loot(&mut self, key: &str, value: toml::Value) -> Result<(), String> {
        if !key.starts_with("rynth_") {
            return Err(format!("Auto-Loot has no setting {key}."));
        }
        self.keep_loot_option(key, value)
    }

    /// Give the engine's Auto-Loot a setting and keep it in the character's file.
    fn keep_loot_option(&mut self, key: &str, value: toml::Value) -> Result<(), String> {
        if let Some(why) = self.refusal(BotFeature::Loot) {
            return Err(why);
        }
        let engine_value = value
            .as_str()
            .map_or_else(|| value.to_string(), ToOwned::to_owned);
        self.engine
            .set_option(BotFeature::Loot, key, &engine_value)?;
        // Mana tap with macro off is Recharge Items' too.
        if key == "rynth_mana_tap_macro_off" {
            let on = matches!(engine_value.as_str(), "true" | "yes" | "on");
            self.engine.set_option(
                BotFeature::SelfBuff,
                "recharge_macro_off",
                if on { "yes" } else { "no" },
            )?;
        }
        let mut t = self.doc.section("auto_loot");
        t.insert(key.into(), value);
        self.doc.set_section("auto_loot", t);
        self.keep_settings("Auto-Loot")
    }

    /// The loot profile's rules in plain words, and why it could not be read.
    #[must_use]
    pub fn loot_rules(&self) -> Vec<inventory::RuleWords> {
        self.looting.rules()
    }

    /// The player changed an Auto-Loot setting on its row: in force at once and kept in the
    /// character's file as Import keeps it.
    ///
    /// # Errors
    /// The world does not allow Auto-Loot (its words), or the setting was not taken.
    pub fn set_loot(&mut self, change: LootChange) -> Result<(), String> {
        if let Some(why) = self.refusal(BotFeature::Loot) {
            return Err(why);
        }
        let (key, value): (&str, toml::Value) = match &change {
            LootChange::Profile(name) => return self.point_loot_at(name.as_deref()),
            LootChange::CombineBags(on) => ("rynth_combine_salvage", (*on).into()),
            LootChange::Tidy(on) => ("rynth_auto_stack", (*on).into()),
            LootChange::Fellows(on) => {
                let from = if *on { "fellowship" } else { "my kills" };
                ("rynth_loot_from", from.into())
            }
        };
        self.set_rynth_loot(key, value)
    }

    /// The loot profile chosen since the last frame, read now (see `loot_load_later`).
    pub(crate) fn load_loot_later(&mut self) {
        if let Some(file) = self.loot_load_later.take() {
            if let Err(why) = self.set_loot(LootChange::Profile(Some(file))) {
                self.tell(why);
            }
        }
    }

    /// Auto-Loot's profile is the file `name` in `loot/` (`None`: the Keep marks only), in force at
    /// once and kept in the character's file. The loot editor's rename and Move to Deleted follow
    /// the profile in use through here too.
    fn point_loot_at(&mut self, name: Option<&str>) -> Result<(), String> {
        match name {
            Some(n) => {
                let text = self
                    .files
                    .as_ref()
                    .and_then(|f| loot_edit::text_in(&f.loot_dir(), n));
                self.looting.set_profile(n, text.as_deref());
            }
            None => self.looting.clear_profile(),
        }
        self.stocked = None;
        let mut t = self.doc.section("auto_loot");
        match name {
            Some(n) => {
                t.insert("profile".into(), n.into());
            }
            None => {
                t.remove("profile");
            }
        }
        self.doc.set_section("auto_loot", t);
        self.keep_settings("Auto-Loot")
    }

    /// Auto-Heal's settings as they are in force.
    #[must_use]
    pub fn heal_in_force(&self) -> HealInForce {
        let s = &self.in_force.heal;
        // Mana's line follows the character's skills when the settings give none.
        let mana = match &self.built {
            Some((_, c)) => s.fight_line(Vital::Mana, c).unwrap_or(0),
            None => s.mana_below.unwrap_or(pyreal_automation::heal::MANA_BELOW),
        };
        HealInForce {
            lines: vec![
                ("health_below", s.health_below),
                ("health_emergency_below", s.health_emergency_below),
                ("stamina_to_health_below", s.stamina_to_health_below),
                ("stamina_to_health_stamina", s.stamina_to_health_stamina),
                ("stamina_below", s.stamina_below),
                ("restam_to", s.restam_to),
                ("mana_below", mana),
                ("health_idle_below", s.health_idle_below),
                ("stamina_idle_below", s.stamina_idle_below),
                ("mana_idle_below", s.mana_idle_below),
                ("health_others_below", s.health_others_below),
                ("stamina_others_below", s.stamina_others_below),
                ("mana_others_below", s.mana_others_below),
                ("recovery_retry_ms", s.recovery_retry_ms),
            ],
            failsafe_recall: s.failsafe_recall,
            held: self.in_force.held,
        }
    }

    /// The player changed an Auto-Heal setting in the window: in force at once and kept in the
    /// character's file. `key` is its name there and `value` a percent, or `yes` or `no`.
    /// `hold_recharge` and `resume_recharge` (`health`, `stamina`, `mana` or `all`) are
    /// Replenish Vitals, which is never kept. Nor are `recharge_now` (RynthAi's /ra recharge)
    /// and `one_touch` (`health`, `stamina` or `mana`), which ask for one pass.
    ///
    /// # Errors
    /// The world does not allow Auto-Heal (its words), or the setting was not taken.
    pub fn set_heal(&mut self, key: &str, value: &str) -> Result<(), String> {
        if let Some(why) = self.refusal(BotFeature::Vitals) {
            return Err(why);
        }
        self.engine.set_option(BotFeature::Vitals, key, value)?;
        // A recharge or a one-touch heal the player asked for is one pass, never kept.
        if key == "recharge_now" || key == "one_touch" {
            return Ok(());
        }
        if key == "hold_recharge" || key == "resume_recharge" {
            for (held, name) in self
                .in_force
                .held
                .iter_mut()
                .zip(["health", "stamina", "mana"])
            {
                if value == "all" || value == name {
                    *held = key == "hold_recharge";
                }
            }
            self.settings_serial = next_serial();
            return Ok(());
        }
        self.in_force.heal.set(key, value)?;
        let kept: toml::Value = match value {
            "yes" | "true" => true.into(),
            "no" | "false" => false.into(),
            // Milliseconds, as the setting took them.
            _ if key == "recovery_retry_ms" => {
                i64::from(self.in_force.heal.recovery_retry_ms).into()
            }
            _ if key == "others_range" => i64::from(self.in_force.heal.others_range).into(),
            n => i64::from(n.parse::<u32>().map_or(0, |p| p.min(100))).into(),
        };
        let mut t = self.doc.section("auto_heal");
        // A Heal Others line kept with no switch beside it reads as on.
        if !t.contains_key("heal_others") {
            t.insert("heal_others".into(), self.in_force.heal.heal_others.into());
        }
        t.insert(key.into(), kept);
        self.doc.set_section("auto_heal", t);
        self.keep_settings("Auto-Heal")
    }

    /// The buff profiles to choose from and the one in use.
    #[must_use]
    pub fn buff_profiles(&self) -> (Vec<String>, String) {
        let s = &self.in_force.buff;
        (s.names(), s.chosen().name)
    }

    /// The player chose a buff profile in the window: in force at once and kept in the
    /// character's file.
    ///
    /// # Errors
    /// The world does not allow Auto-Buff (its words), or the name was not taken.
    pub fn set_buff_profile(&mut self, name: &str) -> Result<(), String> {
        if let Some(why) = self.refusal(BotFeature::SelfBuff) {
            return Err(why);
        }
        self.engine
            .set_option(BotFeature::SelfBuff, "profile", name)?;
        self.in_force.buff.profile = name.to_owned();
        let mut t = self.doc.section("auto_buff");
        t.insert("profile".into(), name.into());
        self.doc.set_section("auto_buff", t);
        self.keep_settings("Auto-Buff")
    }

    /// Tell the player `line` in the chat, as the engine's own lines are.
    pub fn tell(&mut self, line: String) {
        self.world.told.push(line);
    }

    /// Carry out a bot's command line, as though the player typed it: what came of it.
    /// The landblocks Hunting a route's area check asks about, read from the game's data.
    pub fn read_landblocks(&mut self, data: &dyn crate::gamedata::PluginGameData) {
        // A few a frame: a dungeon's is hundreds of cells.
        for block in self.hunt.blocks_wanted().into_iter().take(8) {
            self.hunt.learn_block(block, areas::landblock(data, block));
        }
    }

    /// A route's chat lines that go where a typed line goes, since the last ask.
    pub fn take_route_lines(&mut self) -> Vec<String> {
        std::mem::take(&mut self.route_lines)
    }

    fn run_bot_line(&mut self, line: &str) -> String {
        let mut words = line.split_whitespace().map(str::to_owned);
        let verb = words
            .next()
            .unwrap_or_default()
            .trim_start_matches('/')
            .to_lowercase();
        let words: Vec<String> = words.collect();
        crate::botwords::read(&verb, &words)
            .and_then(|word| match word {
                // A route is not the player typing, which AutoTrade's accepting asks for.
                crate::botwords::Word::AutoTrade(args) => self.trade_command(&args, false),
                crate::botwords::Word::TradeShop(args) => self.trade_shop_word(&args, false),
                word => self.answer_word(&verb, word, false),
            })
            .unwrap_or_else(|why| why)
    }

    /// Changes whenever Auto-Loot's or Auto-Sell's settings change, and differs between engines.
    #[must_use]
    pub const fn settings_serial(&self) -> u64 {
        self.settings_serial
    }

    /// Write the character's file after a row's change.
    /// RynthAi's Diagnostics settings.
    #[must_use]
    pub const fn diag_settings(&self) -> diag::DiagSettings {
        self.diag
    }

    /// Change the Diagnostics settings, in force at once and kept in the character's file.
    ///
    /// # Errors
    /// The settings could not be written.
    pub fn set_diag_settings(&mut self, s: diag::DiagSettings) -> Result<(), String> {
        self.doc.set_section(diag::SECTION, s.to_table());
        self.diag = s;
        self.keep_settings("Diagnostics")
    }

    /// The trace levels to the log and the host's sink, the host's trace lines into the log, and
    /// the traced lines for the chat out.
    fn trace_step(
        &mut self,
        printed: &mut Vec<pyreal_client_contract::chat::interface::ChatMessage>,
    ) {
        let levels = self.diag.levels(self.combat.sight_rules().log);
        let now = (levels, self.diag.debug_to_chat);
        if self.traced != Some(now) {
            self.traced = Some(now);
            crate::trace::set_levels(levels);
            self.engine
                .log_mut()
                .set_tracing(levels, self.diag.debug_to_chat);
        }
        if !levels.any() {
            return;
        }
        let wall = self.engine.wall();
        for (cat, text) in crate::trace::take() {
            self.engine.log_mut().trace(
                pyreal_automation::log::LogLine::new(
                    wall,
                    pyreal_automation::log::LineKind::Note,
                    &text,
                )
                .in_cat(cat),
            );
        }
        for l in self.engine.log_mut().take_chat() {
            printed.push(line_of(&format!("[{}] {}", l.cat.name(), l.text)));
        }
    }

    /// The frame's milliseconds, for Timed Commands.
    fn timed_now(frame: &HookFrame<'_>) -> u64 {
        u64::try_from(pyreal_primitives::num::to_i64_f64(
            (frame.local_time * 1000.0).max(0.0),
        ))
        .unwrap_or(0)
    }

    /// Timed Commands: the lists loaded once the character is in the world, edits saved a second
    /// after the last one, and what is due sent as a script's line. Nothing goes with Enable
    /// RynthSuite off.
    /// Keep # per day's file: read at the first frame in the world, written after each change.
    fn per_day_step(&mut self, frame: &HookFrame<'_>) {
        if frame.world.player.is_none() {
            return;
        }
        let now_ms = self.engine.wall().unix_ms;
        if self.per_day_file.is_none() {
            let Some(f) = &self.files else {
                return;
            };
            let path = f
                .character_dir()
                .join(files::layout::safe_name(&f.character))
                .join(per_day_file::FILE_NAME);
            let loaded = per_day_file::load(&path, now_ms).unwrap_or_else(|why| {
                cat_log!(
                    warn,
                    "automation",
                    LogCat::Looting,
                    "Keep # per day could not read {}: {why}",
                    path.display()
                );
                Default::default()
            });
            let Ok(mut s) = self.per_day.lock() else {
                return;
            };
            *s = loaded;
            self.per_day_file = Some((path, s.revision));
            return;
        }
        self.keep_per_day();
    }

    /// Mark Sell Loot As Junk: what has arrived goes to the interface. A chest looted with Auto-Loot
    /// off is waited for with a look of its own.
    fn sell_marks_step(&mut self, frame: &HookFrame<'_>) {
        if !self.sell_marks.lock().is_ok_and(|m| m.waits()) {
            return;
        }
        let inv = match self.world.obs.inventory.clone() {
            Some(inv) => inv,
            None => {
                let due = |t: f64| frame.local_time - t >= REBUILD || frame.local_time < t;
                if !self.stocked.is_none_or(due) && self.looting.backlog == 0 {
                    return;
                }
                self.stocked = Some(frame.local_time);
                Arc::new(self.looting.build(frame))
            }
        };
        let now = self.clock.now();
        if let Ok(mut marks) = self.sell_marks.lock() {
            self.to_junk.extend(marks.arrived(&inv, now));
        }
    }

    /// Keep # per day's counts written when they changed.
    fn keep_per_day(&mut self) {
        let Ok(s) = self.per_day.lock() else {
            return;
        };
        let Some((path, saved)) = self.per_day_file.as_mut() else {
            return;
        };
        if s.revision == *saved {
            return;
        }
        *saved = s.revision;
        let text = per_day_file::write(&s);
        if let Err(e) = files::layout::write_file(path, text.as_bytes()) {
            cat_log!(
                warn,
                "automation",
                LogCat::Looting,
                "Keep # per day could not keep its counts in {e}"
            );
        }
    }

    fn timed_step(&mut self, frame: &HookFrame<'_>) {
        let now = Self::timed_now(frame);
        self.timed_now_ms = now;
        let in_world = frame.world.player.is_some();
        if !self.timed.loaded() && in_world {
            if let Some(f) = &self.files {
                let character = f
                    .character_dir()
                    .join(files::layout::safe_name(&f.character));
                let problems = self.timed.load(&character, &f.server_dir(), &f.root);
                self.timed_run.on_login(&mut self.timed, now);
                for p in problems {
                    self.world.told.push(format!(
                        "Timed commands: the list for {p} could not be read."
                    ));
                }
            }
        }
        if self.timed.any_dirty() && now.saturating_sub(self.timed.changed_at_ms) >= 1000 {
            self.save_timed();
        }
        if !self.engine.is_allowed() {
            return;
        }
        let st = timed::TimedRunState {
            now_ms: now,
            in_world,
            portaling: self.world.obs.portal_space,
            macro_running: matches!(self.engine.phase(), pyreal_automation::Phase::Running),
        };
        if let Some((command, scope)) = self.timed_run.try_next(&mut self.timed, st) {
            self.send_timed(&command, scope);
        }
    }

    /// A timed command, sent as a route's chat line is: a bot's word carried out here, anything
    /// else where a typed line goes.
    pub(crate) fn send_timed(&mut self, command: &str, scope: timed::TimedScope) {
        cat_log!(
            info,
            "automation",
            LogCat::Commands,
            "Timed command ({}): {command}",
            scope.name()
        );
        if bot_line(command) {
            let said = self.run_bot_line(command);
            if !said.is_empty() {
                self.world.told.push(said);
            }
        } else {
            self.route_lines.push(command.to_owned());
        }
    }

    pub(crate) fn save_timed(&mut self) {
        for p in self.timed.save_dirty() {
            self.world.told.push(format!(
                "Timed commands: the list for {p} could not be saved."
            ));
        }
    }

    fn keep_settings(&mut self, feature: &str) -> Result<(), String> {
        self.settings_serial = next_serial();
        self.save().map_err(|e| {
            let why = format!("{feature}'s settings could not be kept: {e}");
            cat_log!(warn, "automation", LogCat::General, "{why}");
            why
        })
    }

    /// Write the character's settings, when it has a settings folder.
    fn save(&mut self) -> Result<(), String> {
        match &self.files {
            Some(f) => {
                let day = pyreal_automation::clock::format_wall(self.clock.wall());
                self.doc.today = day.split(' ').next().map(str::to_owned);
                self.doc.save(f).map(|_| ())
            }
            None => Ok(()),
        }
    }

    /// Where the character's settings are kept, when there is a settings folder.
    #[must_use]
    pub fn files(&self) -> Option<&files::layout::Files> {
        self.files.as_ref()
    }

    /// The character's settings as they were read or last kept.
    #[must_use]
    pub fn doc(&self) -> &files::layout::Doc {
        &self.doc
    }

    /// The monsters about, the weapons carried and the combat spells known, as last built.
    #[must_use]
    pub fn field(&self) -> Option<&pyreal_automation::Field> {
        self.world.obs.field.as_deref()
    }

    /// What Auto-Combat would do with monster `id`, as the Test button says it.
    pub fn test_monster(&mut self, id: u32) -> Vec<String> {
        let field = self.world.obs.field.clone().unwrap_or_default();
        let c = self.world.obs.character.clone();
        self.tested = match field.monster(id) {
            Some(m) => self.combat.test(m, &field, c.as_deref()),
            None => vec!["Select a monster in sight to test the rules on it.".to_owned()],
        };
        self.world.told.extend(self.tested.iter().cloned());
        self.tested.clone()
    }

    /// The player's Keep and Junk marks, by item id, as the interface keeps them.
    pub fn set_marks(&mut self, marks: BTreeMap<u32, Mark>) {
        self.vendoring.set_marks(&marks);
        self.rynth_sort.set_marks(&marks);
        self.looting.set_marks(marks);
        self.stocked = None;
    }

    /// The items to mark Junk since the last call: what a Sell rule picked up, with Mark Sell Loot
    /// As Junk on.
    pub fn take_to_junk(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.to_junk)
    }

    /// Whether Auto-Loot asked for the main pack to be tidied since the last call.
    pub fn take_tidy(&mut self) -> bool {
        std::mem::take(&mut self.tidy_asked)
    }

    /// The items automation sent out of the main pack since the last call.
    pub fn take_moved_out(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.moved_out)
    }

    /// Who Follow and Assist saw about at its last look.
    #[must_use]
    pub fn world_party(&self) -> Option<&Party> {
        self.world.obs.party.as_deref()
    }

    /// What this client said to the others since the last call.
    pub fn take_peers_out(&mut self) -> Vec<PeerMessage> {
        std::mem::take(&mut self.peers_out)
    }

    /// Plugin `id` stopped or unloaded: what it held of the engine is let go.
    pub fn release_plugin(&mut self, id: &str) {
        self.engine.release_plugin(&mut self.world, id);
    }

    /// Another client's word, at `now` in frame time, within a world's cap on how many other
    /// clients are heard.
    pub fn hear(&mut self, m: &PeerMessage, now: f64, cap: Option<u32>) {
        if m.channel != WHERE || m.from.is_empty() {
            return;
        }
        let Ok(v) = Value::from_json(&m.data) else {
            return;
        };
        // Places and object ids are a world's own. An older client does not say its world.
        if v.get("world")
            .as_str()
            .is_some_and(|w| w != self.world_name)
        {
            self.heard.retain(|_, h| h.client != m.client);
            return;
        }
        self.clients
            .retain(|_, at| now - *at < crate::peers::PEER_QUIET_SECS);
        if !self.clients.contains_key(&m.client)
            && cap.is_some_and(|c| self.clients.len() >= c as usize)
        {
            return;
        }
        self.clients.insert(m.client.clone(), now);
        let num = |k: &str| v.get(k).as_f64();
        let count = |k: &str| v.get(k).as_i64().and_then(|n| u32::try_from(n).ok());
        #[allow(clippy::cast_possible_truncation)]
        let place = count("cell").map(|cell| Place {
            cell,
            x: num("x").unwrap_or(0.0) as f32,
            y: num("y").unwrap_or(0.0) as f32,
            z: num("z").unwrap_or(0.0) as f32,
        });
        let pair = |a: &str, b: &str| (count(a).unwrap_or(0), count(b).unwrap_or(0));
        let vitals = count("hm").filter(|m| *m > 0).map(|_| Vitals {
            health: pair("h", "hm"),
            stamina: pair("s", "sm"),
            mana: pair("m", "mm"),
        });
        let buffs = v
            .get("buffs")
            .as_list()
            .map(|l| {
                l.iter()
                    .filter_map(|b| {
                        let b = b.as_list()?;
                        let n = |i: usize| b.get(i).and_then(Value::as_f64);
                        Some(MateBuff {
                            category: u32::try_from(b.first()?.as_i64()?).ok()?,
                            difficulty: u32::try_from(b.get(1)?.as_i64()?).ok()?,
                            left: n(2).filter(|l| *l >= 0.0).map(Duration::from_secs_f64),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        self.heard.insert(
            m.from.to_lowercase(),
            Heard {
                at: now,
                client: m.client.clone(),
                name: m.from.clone(),
                id: count("id"),
                place,
                leads: v.get("leads").as_bool().unwrap_or(false),
                vitals,
                buffs,
            },
        );
    }

    /// The player's characters heard from in the other clients.
    #[cfg(test)]
    pub(crate) fn heard_from(&self) -> Vec<&str> {
        self.heard.values().map(|h| h.name.as_str()).collect()
    }

    /// Say where the character is, its vitals and its buffs, to the other clients.
    fn say(&mut self, frame: &HookFrame<'_>, policy: &WorldPolicy) {
        let now = frame.local_time;
        if policy.peers_local == Some(0) {
            return;
        }
        if self
            .said_at
            .is_some_and(|t| now - t < SAY_EVERY && now >= t)
        {
            return;
        }
        let (view, world) = (frame.view, frame.world);
        let (Some(me), Some(name)) = (world.player, view.character_name()) else {
            return;
        };
        self.said_at = Some(now);
        let vital = |v| view.vital(me, v).unwrap_or_default();
        let (h, hm) = vital(pyreal_client_contract::Vital::Health);
        let (st, sm) = vital(pyreal_client_contract::Vital::Stamina);
        let (m, mm) = vital(pyreal_client_contract::Vital::Mana);
        let cat = self.catalogue.as_ref().map(|(_, c)| Arc::clone(c));
        let buffs: Vec<Value> = view
            .active_effects()
            .into_iter()
            .filter(|e| e.beneficial)
            .map(|e| {
                let diff = cat
                    .as_ref()
                    .and_then(|c| c.spells.get(&e.spell))
                    .map_or(i64::from(e.power_level.max(0)), |s| i64::from(s.difficulty));
                Value::List(vec![
                    Value::from(i64::from(e.category)),
                    Value::from(diff),
                    Value::from(if e.permanent {
                        -1.0
                    } else {
                        e.remaining.max(0.0)
                    }),
                ])
            })
            .collect();
        let mut data = Value::map()
            .with("world", self.world_name.as_str())
            .with("id", i64::from(me.0))
            .with("leads", self.follow.lead)
            .with("h", i64::from(h))
            .with("hm", i64::from(hm))
            .with("s", i64::from(st))
            .with("sm", i64::from(sm))
            .with("m", i64::from(m))
            .with("mm", i64::from(mm))
            .with("buffs", Value::List(buffs));
        if let Some(p) = frame.places.player() {
            data = data
                .with("cell", i64::from(p.cell.0))
                .with("x", f64::from(p.frame.origin.x))
                .with("y", f64::from(p.frame.origin.y))
                .with("z", f64::from(p.frame.origin.z));
        }
        self.peers_out.push(PeerMessage {
            from: name.to_owned(),
            client: String::new(),
            plugin: NATIVE.to_owned(),
            channel: WHERE.to_owned(),
            data: data.to_json(),
        });
    }

    /// Keeps the fellows' vitals coming while Heal Others or Follow and Assist runs in a
    /// fellowship: the server sends them only to a client that asked.
    fn watch_fellows(&mut self, frame: &mut HookFrame<'_>) {
        let wanted = self.engine.is_on(BotFeature::Follow)
            || (self.engine.is_on(BotFeature::Vitals) && self.in_force.heal.heals_others());
        let on = wanted && frame.view.fellowship().is_some();
        if on != self.watching_fellows {
            self.watching_fellows = on;
            frame.request(pyreal_client_contract::UiRequest::FellowshipWatch { on });
        }
    }

    /// Who is about: the fellows, the player's characters the other clients said they are, where
    /// each is and what is known of it; and the heals on others the character knows.
    fn party(&self, frame: &HookFrame<'_>) -> Party {
        let (view, world) = (frame.view, frame.world);
        let now = frame.local_time;
        let me = world.player;
        let mut mates: Vec<Mate> = Vec::new();
        if let Some(f) = view.fellowship() {
            for e in f.members.iter().filter(|e| Some(e.id) != me) {
                mates.push(Mate {
                    name: e.name.clone(),
                    id: Some(e.id.0),
                    vitals: Some(Vitals {
                        health: (e.current_health, e.max_health),
                        stamina: (e.current_stamina, e.max_stamina),
                        mana: (e.current_mana, e.max_mana),
                    }),
                    fellow: true,
                    fellowship_leader: e.id == f.leader,
                    ..Mate::default()
                });
            }
        }
        let own = view.character_name().unwrap_or_default().to_lowercase();
        for (key, h) in &self.heard {
            if *key == own || now - h.at >= crate::peers::PEER_QUIET_SECS {
                continue;
            }
            let i = match mates
                .iter()
                .position(|m| m.name.eq_ignore_ascii_case(&h.name))
            {
                Some(i) => i,
                None => {
                    mates.push(Mate {
                        name: h.name.clone(),
                        ..Mate::default()
                    });
                    mates.len() - 1
                }
            };
            let m = &mut mates[i];
            m.local = true;
            m.leads = h.leads;
            m.id = m.id.or(h.id);
            m.place = h.place;
            m.vitals = h.vitals.or(m.vitals);
            m.buffs = Some(h.buffs.clone());
            m.quiet_for = Some(Duration::from_secs_f64((now - h.at).max(0.0)));
        }
        if let Some(m) = self.named_leader(frame) {
            if !mates.iter().any(|o| o.name.eq_ignore_ascii_case(&m.name)) {
                mates.push(m);
            }
        }
        for m in &mut mates {
            if let Some(p) = m.id.and_then(|id| frame.places.object(ObjectId(id))) {
                m.in_view = true;
                m.place = Some(Place {
                    cell: p.cell.0,
                    x: p.frame.origin.x,
                    y: p.frame.origin.y,
                    z: p.frame.origin.z,
                });
            }
        }
        Party { mates }
    }

    /// The snapshot for the Automation window and the chat window's Automation tab.
    #[must_use]
    pub fn status(&self) -> Status {
        self.engine.status()
    }

    /// What the automation is doing, for the Clients list: the features on, "paused" after them
    /// while it is paused; none while nothing runs.
    #[must_use]
    pub fn doing_words(&self) -> Option<String> {
        let s = self.engine.status();
        if !matches!(
            s.phase,
            pyreal_automation::Phase::Running | pyreal_automation::Phase::Paused { .. }
        ) {
            return None;
        }
        let on: Vec<&str> = s
            .features
            .iter()
            .filter(|f| f.on)
            .map(|f| f.feature.name())
            .collect();
        if on.is_empty() {
            return None;
        }
        let list = on.join(", ");
        Some(
            if matches!(s.phase, pyreal_automation::Phase::Paused { .. }) {
                format!("{list}, paused")
            } else {
                list
            },
        )
    }

    /// The scripts' hold on the spells, and the engine's time now.
    pub(crate) fn script_spells(
        &self,
    ) -> (pyreal_automation::script_spells::ScriptSpells, Duration) {
        (self.combat.scripts(), self.clock.now())
    }

    /// Whether the frame clock reads the frame time alone ([`FrameClock::set_steady`]).
    pub(crate) fn set_steady_clock(&self, on: bool) {
        if let Some(f) = &self.frames {
            f.set_steady(on);
        }
    }

    /// The engine's clock.
    #[must_use]
    pub fn clock(&self) -> &Arc<dyn Clock> {
        &self.clock
    }

    /// The player's input, for the next tick.
    pub fn note_input(&mut self, input: impl Into<pyreal_automation::PlayerInput>) {
        self.inputs.push(input.into());
    }

    /// The Automations switch of the interface's Options: off, everything running stops with a
    /// line saying why and nothing starts; on, nothing starts by itself. What the features keep
    /// is not cleared.
    pub fn set_allowed(&mut self, allowed: bool) {
        if self.engine.is_allowed() == allowed {
            return;
        }
        let was_on = self.engine.any_on();
        let ran = was_on
            || matches!(self.engine.phase(), pyreal_automation::Phase::Paused { .. })
            || self.engine.meta().is_some()
            || BotFeature::ALL
                .iter()
                .any(|f| self.engine.lease(*f).is_some());
        self.engine.set_allowed(&mut self.world, allowed);
        if !allowed {
            self.call_off_recall();
            self.stop_patrols("RynthSuite was turned off");
            self.end_jobs(was_on);
        }
        // A run that ends here keeps nothing to start again; a login with the switch off keeps
        // what was kept.
        if !allowed && ran {
            self.kept.ended();
            self.stopped_run = None;
        }
    }

    /// The features automation's own stop turned off and Start turns on again.
    #[must_use]
    pub fn waiting(&self) -> BTreeSet<BotFeature> {
        if self.stopped_run.is_none() {
            return BTreeSet::new();
        }
        let on = |f: &BotFeature| !self.engine.is_on(*f);
        self.kept.on.iter().copied().filter(on).collect()
    }

    /// Whether the meta automation's own stop turned off goes on with Start.
    #[must_use]
    pub const fn meta_waits(&self) -> bool {
        self.metas.stopped_on
    }

    /// Whether Start goes on with a run automation stopped.
    #[must_use]
    pub fn run_waits(&self) -> bool {
        self.stopped_run.as_ref().is_some_and(|r| r.patrol)
            || !self.waiting().is_empty()
            || self.metas.stopped_on
    }

    /// Start after automation stopped itself: the features, the patrol and the meta it turned
    /// off go on, as RynthAi's stop leaves its switches.
    fn go_on_after_stop(&mut self) {
        let Some(run) = self.stopped_run.take() else {
            return;
        };
        let on = self.kept.on.clone();
        for ask in switches_again(&on) {
            match ask {
                Ask::Switch(f, on) if self.engine.is_on(f) != on => self.carry_ask(ask),
                _ => {}
            }
        }
        if run.patrol {
            let mut w = self.where_to_hunt.clone();
            w.patrol = true;
            self.set_where_to_hunt(w);
        }
        if std::mem::take(&mut self.metas.stopped_on) && self.engine.meta().is_none() {
            if let Err(why) = self.meta_ask(metas::MetaAsk::Switch(true)) {
                self.world.told.push(why);
            }
            // One the runner has yet to load starts from its first state.
            if self.engine.meta().is_some() {
                self.engine.meta_goes_on(&mut self.world, &run.meta);
                if run.route.is_some() {
                    self.hunt.set_route(run.route);
                }
            }
        }
    }

    /// Go on from `old`, the character's engine before its settings were read again: what was on
    /// is asked on again through the world's rules, a timed pause runs out when it would have,
    /// the Trade Shop stays open, the timed commands and the worn items keep their times, and
    /// nothing starts as at a login. What the meta turned on is left to the meta.
    pub(crate) fn go_on_from(&mut self, old: &mut Self) {
        if std::mem::take(&mut self.login_paused) {
            self.asks.retain(|a| *a != Ask::Pause);
            self.pause_why = None;
        }
        let trip = old.dun_nav_to.take_trip();
        let mut on = old.kept_on();
        on.extend(trip.iter().flat_map(dun_nav_to::WalkTrip::features));
        // After a stop of its own, some of it running again: the rest still waits for Start.
        if old.engine.any_on() && old.run_waits() {
            self.asks.retain(|a| matches!(a, Ask::Toggle(..)));
            self.pause_why = None;
            self.stopped_run = old.stopped_run.take();
            self.metas.want_on &= !old.metas.stopped_on;
            self.metas.stopped_on = old.metas.stopped_on;
        }
        self.asks.extend(switches_again(&on));
        if trip.is_some_and(|t| !t.run_was_on) {
            self.ask(Ask::Pause);
        }
        match old.engine.phase() {
            pyreal_automation::Phase::Paused { until: Some(t) } => {
                let left = t.saturating_sub(old.clock.now());
                let secs = u32::try_from(left.as_secs()).unwrap_or(u32::MAX);
                self.ask(Ask::PauseFor(secs.saturating_add(1)));
            }
            // A pause automation made itself, but for a crafting job's, which ends with the job.
            pyreal_automation::Phase::Paused { until: None }
                if !old.scribe.paused && !self.asks.contains(&Ask::Pause) =>
            {
                self.pause_why = Some("Automation is still paused.".to_owned());
                self.ask(Ask::Pause);
            }
            _ => {}
        }
        self.engine.go_on_run(&old.engine);
        self.deaths = std::mem::take(&mut old.deaths);
        self.reads_tell_casts |= old.reads_tell_casts;
        self.asks.append(&mut old.asks);
        self.login_start &= old.login_start;
        self.login_paused = old.login_paused;
        self.hunt_outdoors = old.hunt_outdoors;
        self.hunt_ported = old.hunt_ported;
        self.threads = old.threads;
        self.server_status = std::mem::take(&mut old.server_status);
        self.trade_shop
            .go_on_from(std::mem::take(&mut old.trade_shop));
        self.gear = std::mem::take(&mut old.gear);
        self.dirty = old.dirty;
        self.packs_here = old.packs_here;
        self.timed = std::mem::take(&mut old.timed);
        self.timed_run = std::mem::take(&mut old.timed_run);
        self.rynth_sort
            .go_on_from(std::mem::take(&mut old.rynth_sort));
    }

    /// A request from the window or a key, carried out at the next tick.
    pub fn ask(&mut self, ask: Ask) {
        // Hunting a route turned off by the player ends navigation.
        let ask = match ask {
            Ask::Switch(BotFeature::CombatRoute, false) => Ask::EndNavigation,
            a => a,
        };
        // One way to move at a time: the last one the player turned on.
        match ask {
            Ask::Switch(BotFeature::CombatRoute | BotFeature::CombatRoam, true) => {
                self.follow_gives_way();
            }
            Ask::Switch(BotFeature::Follow, true) => self.end_rounds(),
            _ => {}
        }
        self.asks.push(ask);
    }

    /// Start on the Navigation window: the saved route open there made the one Hunting a route
    /// follows, Hunting a route turned on, and a paused run resumed.
    pub fn start_navigation(&mut self) {
        if self.engine.meta().is_none() && !self.nav_is_hunts() {
            if let Some(file) = self.route_edit.file.clone() {
                self.nav_follow(&file);
            }
        }
        self.follow_gives_way();
        // Hunting an area and Hunting a route are not on together.
        if self.engine.is_on(BotFeature::CombatRoam) {
            self.asks.push(Ask::Switch(BotFeature::CombatRoam, false));
        }
        self.asks.push(Ask::Switch(BotFeature::CombatRoute, true));
        if matches!(self.engine.phase(), pyreal_automation::Phase::Paused { .. }) {
            self.asks.push(Ask::Resume);
        }
    }

    /// Navigation ended: no route chosen, the Patrol key off, and the route held dropped.
    fn end_navigation(&mut self) {
        let mut w = self.where_to_hunt.clone();
        w.route = None;
        w.patrol = false;
        self.set_where_to_hunt(w);
        self.drop_route();
    }

    /// One frame: the requests and the input since the last, the frame's facts, the policy, one
    /// tick; then what the engine asked for, as the host's actions.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn step(
        &mut self,
        frame: &mut HookFrame<'_>,
        policy: &WorldPolicy,
        origin: &PolicyOrigin,
        actions: &mut crate::actions::ActionQueue,
        nav: &mut crate::nav::Nav,
        printed: &mut Vec<pyreal_client_contract::chat::interface::ChatMessage>,
        chat_out: &mut Vec<String>,
        hidden: &mut Vec<usize>,
    ) {
        if let Some(f) = &self.frames {
            f.set_frame(frame.local_time);
        }
        self.before_stop = (self.where_to_hunt.patrol, self.hunt.route());
        if self.world.policy != *policy {
            self.world.policy = policy.clone();
        }
        if self.world.origin != *origin {
            self.world.origin = origin.clone();
        }
        // The player's own movement of the character or the camera, as the client tagged it.
        if let Some(c) = frame.player_control {
            let kind = if c.is_camera() {
                InputKind::Camera
            } else {
                InputKind::Movement
            };
            self.inputs.push(kind.from_source(c.describe()));
        }
        if !self.inputs.is_empty() {
            self.autotrade.note_input(frame.local_time);
            self.trade_shop.note_input(frame.local_time);
            self.buff_bot.note_input(frame.local_time);
        }
        for input in std::mem::take(&mut self.inputs) {
            self.engine.note_input(input);
        }
        // A switch turned reads the character afresh, so its first look is of now.
        if !self.asks.is_empty() {
            self.built = None;
        }
        actions.set_own_give_gap(f64::from(self.autotrade.give_interval_ms()) / 1000.0);
        self.trace_step(printed);
        self.timed_step(frame);
        self.per_day_step(frame);
        let by_hand = frame.world.magic.hand_casts > self.hand_casts;
        self.hand_casts = frame.world.magic.hand_casts;
        if by_hand {
            self.engine.note_hand_cast();
        }
        if by_hand || (frame.world.magic.casting && !actions.casting(NATIVE)) {
            self.player_cast_at = Some(frame.local_time);
        }
        self.observe(frame);
        self.sell_marks_step(frame);
        self.stance_hold.step(
            frame.local_time,
            frame.view.combat_mode(),
            self.engine.phase() == pyreal_automation::Phase::Running,
            (self.world.obs.deaths, self.world.obs.portal_space),
            &actions.ours,
        );
        self.world.obs.stance_held = self.stance_hold.is_active();
        self.see_open_cast(frame, actions);
        self.engine
            .set_stuck_cast_break(self.in_force.buff.stuck_cast_break);
        self.say_left_out();
        self.serve_loot_test(frame);
        self.rooms_answered(frame, nav);
        self.walks_answered(frame, nav);
        self.nav_frame(frame);
        self.say(frame, policy);
        self.threads_step(frame);
        self.login_start_step();
        self.load_loot_later();
        self.pack_fill_step(frame);
        self.hunt_in_dungeon_step();
        if self.end_ammo {
            self.ammo_ended();
        }
        for ask in std::mem::take(&mut self.asks) {
            self.carry_ask(ask);
        }
        self.follow_step(frame);
        for (f, key, value) in std::mem::take(&mut self.asked_options.options) {
            if let Err(why) = self.engine.set_option(f, &key, &value) {
                cat_log!(warn, "automation", LogCat::General, "{why}");
            }
        }
        self.world.obs.recalling = self.death_recall.pending();
        // A route leg has no timeout while the navigation still walks it.
        self.leg_walk = self
            .leg_walk
            .filter(|(h, _)| self.in_flight.contains_key(h) && nav.works_on(NATIVE, *h));
        self.world.obs.working = self.leg_walk.map(|(_, id)| id);
        self.engine.tick(&mut self.world);
        self.attack_through_doors(frame, nav);
        self.trip_again_step(frame, nav);
        // A death or a safety stop ends a visit to a vendor and a trade under way. Both are
        // looked at again once the player starts them.
        let dead = frame
            .world
            .player
            .and_then(|p| frame.view.vital(p, pyreal_client_contract::Vital::Health))
            .is_some_and(|(now, _)| now == 0);
        let downed = dead || self.engine.hard_stop().is_some();
        if downed && !self.downed {
            self.vendoring.cancel();
            self.stop_trading();
        }
        self.downed = downed;
        let routing = self.engine.is_on(BotFeature::CombatRoute);
        // A run that ended under the route walk, however it was stopped, ends the dungeon hunt.
        if self.routing
            && !routing
            && matches!(self.engine.phase(), pyreal_automation::Phase::Stopped(_))
        {
            self.stop_patrols("automation was stopped");
        }
        // The Patrol key goes off when Hunting a route does, whatever turned it off, unless the
        // patrol is being started. The patrol keeps its route and goes on when it is on again.
        if self.routing
            && !routing
            && self.where_to_hunt.patrol
            && !self.dun_patrol.is_starting()
            && !self.dun_explore.is_active()
            && !self.dun_hunt.is_starting()
        {
            self.set_patrol_flag(false);
        }
        self.routing = routing;
        self.dun_patrol_step(frame, nav, actions);
        let root = self
            .files
            .as_ref()
            .and_then(|f| f.settings_dir().map(Path::to_owned));
        self.away_host.follow(
            self.engine.is_on(BotFeature::CombatUnattended),
            root.as_deref(),
            &self.character,
            self.engine.log(),
        );
        self.carry_out(frame, actions, nav, printed, chat_out);
        self.auto_vendor_step(frame, actions, nav, printed, chat_out);
        // After `carry_out`, as AutoTrade is, so the engine's halt drops nothing of theirs.
        self.pickup_step(frame, actions);
        self.hold_chest(frame);
        self.rynth_sort_step(frame, actions);
        let asked = actions.take_meta_fellowship();
        self.fellow_step(asked, frame, actions);
        // After `carry_out`, whose halt would drop what AutoTrade had just queued.
        self.trade_step(frame, actions, chat_out);
        self.trade_shop_step(frame, chat_out);
        self.watch_fellows(frame);
        self.buff_bot_step(frame, actions, chat_out);
        self.meta_cast_step(frame);
        self.recalls(frame, actions, chat_out);
        // After the engine's halt from the pause is carried out, so it drops nothing of the job's.
        self.scribe_step(frame, actions);
        self.scribe_look(frame);
        self.auto_confirm_step(frame);
        self.tinker_step(frame);
        self.gear_step(frame);
        self.dirty_fighting_step(frame);
        // RynthAi's Chat Messages: a kind shown in the chat while its switch is on; the metas
        // hear every line either way.
        for (kind, line) in self.engine.take_routine() {
            if self.diag.chat.shows(kind) {
                self.world.told.push(line);
            } else if self.meta_heard.len() < 64 {
                self.meta_heard.push(line);
            }
        }
        self.cast_warning_step();
        let kit_lines = self.combat.take_kit_lines();
        self.world.told.extend(kit_lines);
        self.tell_server(frame);
        self.keep_automation();
        self.meta_schedule_step(frame, chat_out, hidden);
        self.keep_metas();
        self.browse(frame, chat_out);
        let browsing = self.browsing.as_ref().map(|b| b.browse.shop.clone());
        hidden.extend(shop::hidden(frame, browsing.as_deref()));
    }

    /// Attack Through Doors, after the tick has given the turn (RynthAi runs it after the
    /// arbiter's decision): stuck at a closed door in a fight or on a walk, the door is asked for,
    /// and Auto-Combat holds while it is opened.
    fn attack_through_doors(&mut self, frame: &mut HookFrame<'_>, nav: &mut crate::nav::Nav) {
        let target = self.combat.target();
        nav.door_turn(
            self.engine.current() == Some("auto-combat"),
            self.engine.is_allowed() && self.engine.phase() == pyreal_automation::Phase::Running,
        );
        let watch = through_doors::Watch {
            on: self.where_to_hunt.attack_through_doors,
            // Not while the player has the controls: nothing is walked or used then.
            running: self.engine.is_allowed()
                && self.engine.phase() == pyreal_automation::Phase::Running
                && !self.engine.player_has_controls(),
            fighting: self.engine.current() == Some("auto-combat") && target.is_some(),
            walking: nav.holds_forward(NATIVE),
            target: target.map(pyreal_primitives::ObjectId),
            since_landed: self
                .combat
                .since_landed(self.clock.now())
                .map(|d| d.as_secs_f64()),
        };
        if let Some(line) = self.through_doors.tick(watch, nav, frame) {
            self.world.told.push(line);
        }
        if self.through_doors.holds(frame.local_time) && self.pressed_at_door(frame) {
            self.through_doors.let_go(frame.local_time);
        }
        let holds = self.through_doors.holds(frame.local_time);
        if holds != self.combat.door_hold_asked() {
            self.combat.hold_for_door(holds);
        }
    }

    /// Whether the fight can't wait for the door it is held for ([`through_doors::pressed`]): a
    /// monster struck at the character a moment ago, or one it would fight stands at hand.
    fn pressed_at_door(&self, frame: &HookFrame<'_>) -> bool {
        let xy = |p: Position| {
            let (x, y, _) = crate::places::global(&p);
            (x, y)
        };
        let door = self.through_doors.door();
        let (Some(me), Some(door)) = (
            frame.places.player(),
            door.and_then(|d| frame.places.object(d)),
        ) else {
            return false;
        };
        #[allow(clippy::cast_possible_truncation)]
        let at_hand = through_doors::AT_HAND as f32;
        let monsters: Vec<(f64, f64)> = self
            .world
            .obs
            .field
            .as_deref()
            .map(|f| {
                f.monsters
                    .iter()
                    .filter(|m| m.health != Some(0.0) && m.distance <= at_hand)
                    .filter(|m| self.combat.hunt_priority(m).is_some())
                    .filter_map(|m| frame.places.object(ObjectId(m.id)))
                    .map(xy)
                    .collect()
            })
            .unwrap_or_default();
        let struck = self.combat.struck_lately(self.clock.now());
        through_doors::pressed(xy(me), xy(door), struck, &monsters)
    }

    /// Wait for the player's Start at this login, with `why` in the log: nothing the settings
    /// start by themselves starts. A stop already waiting for the player keeps its own reason.
    pub(crate) fn hold_at_login(&mut self, why: &str) {
        self.login_start = false;
        if self.asks.contains(&Ask::Pause) {
            if std::mem::take(&mut self.login_paused) {
                self.pause_why = Some(why.to_owned());
            }
            return;
        }
        let starts =
            self.metas.want_on || self.asks.iter().any(|a| matches!(a, Ask::Switch(_, true)));
        if starts {
            self.asks.push(Ask::Pause);
            self.pause_why = Some(why.to_owned());
        }
    }

    /// Hunt On Login and Patrol On Login start the macro themselves, as RynthAi's do.
    pub(super) fn end_login_pause(&mut self) {
        if std::mem::take(&mut self.login_paused) {
            self.asks.retain(|a| *a != Ask::Pause);
            self.pause_why = None;
            self.kept.set_paused(false);
            self.engine.resume_because("Automation started at login.");
        }
    }

    /// One request of a window's or a key's, with what it changed kept in the character's file.
    fn carry_ask(&mut self, ask: Ask) {
        let was_on = self.engine.any_on();
        match ask {
            Ask::Pause => {
                self.call_off_recall();
                // The player's pause is not the crafting job's to end.
                self.scribe.paused = false;
                self.login_paused &= self.pause_why.is_some();
                // Paused at login after the watchdog's stop: the log says which.
                match self.pause_why.take() {
                    Some(why) => self.engine.pause_because(&mut self.world, &why),
                    None => {
                        self.engine.pause(&mut self.world);
                        if matches!(
                            self.engine.phase(),
                            pyreal_automation::Phase::Paused { until: None }
                        ) && self.stopped_run.is_none()
                        {
                            self.kept.set_paused(true);
                        }
                    }
                }
            }
            Ask::PauseByCommand { by_meta } => {
                self.scribe.paused = false;
                let who = if by_meta {
                    "the meta"
                } else {
                    "a typed stop command"
                };
                self.engine.pause_by(&mut self.world, who, !by_meta);
                if matches!(
                    self.engine.phase(),
                    pyreal_automation::Phase::Paused { until: None }
                ) && self.stopped_run.is_none()
                {
                    self.kept.set_paused(true);
                }
            }
            Ask::PauseFor(secs) => {
                self.scribe.paused = false;
                let d = std::time::Duration::from_secs(u64::from(secs));
                // In place of a pause with no end, it is over at the next login.
                if matches!(
                    self.engine.phase(),
                    pyreal_automation::Phase::Paused { until: None }
                ) && self.stopped_run.is_none()
                {
                    self.kept.set_paused(false);
                }
                self.engine.pause_for(&mut self.world, d);
            }
            Ask::Resume => {
                self.engine.resume();
                self.login_paused = false;
                self.go_on_after_stop();
                self.kept.set_paused(false);
            }
            Ask::StopAll => {
                self.call_off_recall();
                self.scribe_abort("everything was stopped");
                self.engine.stop_all(&mut self.world);
                self.stop_patrols("everything was stopped");
                self.end_navigation();
            }
            Ask::Panic => {
                self.call_off_recall();
                self.scribe_abort("everything was stopped");
                self.engine.panic(&mut self.world);
                self.stop_patrols("everything was stopped");
                self.end_navigation();
            }
            Ask::Switch(f, on) => {
                // A route walked to its end starts over at step 1 when turned on again.
                if f == BotFeature::CombatRoute && on && self.hunt.route_finished() {
                    self.hunt.restart();
                }
                let before = self.kept_on();
                let r = self.engine.set_feature(&mut self.world, f, on);
                // Hunting a route switched off ends the dungeon hunt and its wait for the next
                // dungeon. The hunt's own switch comes after it has ended.
                if f == BotFeature::CombatRoute
                    && !on
                    && (self.dun_hunt.is_active() || self.dun_hunt.follows())
                {
                    let dos = self
                        .dun_hunt
                        .end("Hunting a route was turned off", true, true);
                    let said = self.said_of(dos);
                    if !said.is_empty() {
                        self.world.told.push(said);
                    }
                }
                if f == BotFeature::CombatRoute && !on {
                    let dos = self.camp.route_off();
                    let said = self.said_of(dos);
                    if !said.is_empty() {
                        self.world.told.push(said);
                    }
                }
                let after = self.kept_on();
                self.kept.switched(f, on, r.is_ok(), &before, &after);
                // All of the stopped run on again, or switched off: nothing waits for Start.
                if self.stopped_run.is_some() && !self.run_waits() {
                    self.stopped_run = None;
                    self.kept.set_paused(false);
                }
                if let Err(why) = r {
                    // Several kept switches refused at login say it once.
                    if self.world.told.last() != Some(&why) {
                        self.world.told.push(why);
                    }
                }
            }
            Ask::Toggle(f, i, on) => {
                self.engine.set_toggle(f, usize::from(i), on);
                self.kept.toggled(f, i, on);
            }
            Ask::Navigation(on) => self.switch_navigation(on),
            Ask::EndNavigation => {
                self.carry_ask(Ask::Switch(BotFeature::CombatRoute, false));
                self.end_navigation();
            }
        }
        if matches!(ask, Ask::StopAll | Ask::Panic) {
            self.end_jobs(was_on);
            self.kept.ended();
            self.stopped_run = None;
        }
    }

    /// What goes on beside the run ended with it (`was_on`): a vendor's visit, a pickup, the
    /// fellowship's, a trade, and what is crafted by hand.
    fn end_jobs(&mut self, was_on: bool) {
        self.vendoring.cancel();
        self.pickup.cancel();
        self.rynth_sort.cancel();
        self.fellow.cancel();
        self.stop_trading();
        self.combat.tinker_stop();
        if was_on {
            self.end_ammo = true;
        } else {
            self.combat.kits_stop(self.clock.now());
            self.ammo_ended();
        }
    }

    /// Make ammo now and what it makes ended, for a stop.
    fn ammo_ended(&mut self) {
        self.end_ammo = false;
        if self.combat.ammo_asked() {
            let _ = self.combat.ammo_stop(self.clock.now());
        }
    }

    /// The features on that `[kept.automation]` keeps: the player's own switches, not what the
    /// meta turned on, which it turns on again.
    fn kept_on(&self) -> BTreeSet<BotFeature> {
        BotFeature::ALL
            .into_iter()
            .filter(|f| self.engine.is_on(*f) && !self.engine.turned_on_by_meta(*f))
            .collect()
    }

    /// The switches, toggles and pause, written to `[kept.automation]` when they changed. A run
    /// automation stopped itself keeps its switches, and comes back paused at the next login.
    fn keep_automation(&mut self) {
        if let Some(casts) = self.kept_casts.take_changed() {
            self.doc.set_kept("item_buffs", kept_casts_table(&casts));
            if let Err(e) = self.save() {
                cat_log!(
                    warn,
                    "automation",
                    LogCat::General,
                    "The buffs on worn items were not kept: {e}"
                );
            }
        }
        if let Some(end) = self.engine.take_ended_itself() {
            // A link lost after a safety stop leaves the run waiting for what it waited for.
            let lost_link = pyreal_automation::HardStop::Disconnected.paused_line();
            if end.paused_line != lost_link || self.kept.why.is_none() {
                self.kept.stopped(end.paused_line);
            }
            self.metas.stopped_on |= self.metas_kept.1;
            let (patrol, route) = std::mem::take(&mut self.before_stop);
            self.stopped_run = Some(StoppedRun {
                patrol,
                route: route.filter(|_| self.metas_kept.1),
                meta: end.meta,
            });
        }
        let kept = self.dun_nav_to.as_before(self.kept.clone());
        if kept == self.kept_written {
            return;
        }
        self.kept_written = kept;
        if self.files.is_none() {
            return;
        }
        self.doc
            .set_kept("automation", self.kept_written.to_table());
        if let Err(e) = self.save() {
            cat_log!(
                warn,
                "automation",
                LogCat::General,
                "The automation's switches were not kept: {e}"
            );
        }
    }

    /// The features running and the keyboard, for a world that agreed to hear them; the client
    /// drops the request for any other.
    fn tell_server(&mut self, frame: &mut HookFrame<'_>) {
        let now = self.clock.now();
        if let Some(s) = self.server_status.offer(now, &self.engine.server_status()) {
            frame.request(pyreal_client_contract::UiRequest::AutomationStatus {
                at_keyboard: s.at_keyboard,
                features: s.keys(),
            });
        }
    }

    /// The buyer's shop window: this frame's tells read and the line it sends, within the chat
    /// limit.
    fn browse(&mut self, frame: &HookFrame<'_>, chat_out: &mut Vec<String>) {
        let Some(b) = self.browsing.as_mut() else {
            return;
        };
        let pace = self
            .asked_options
            .pace
            .get_or_insert_with(pyreal_plugin_api::pace::Pace::chat);
        if !pace.ready(frame.local_time) {
            return;
        }
        if let Some(line) = b.step(frame) {
            pace.note(frame.local_time);
            chat_out.push(line);
        }
    }

    /// Open the shop window on `shop`'s stock: the first tell goes at the next frame.
    pub fn open_shop_window(&mut self, shop: &str, now: f64) {
        if shop::tellable(shop) {
            self.browsing = Some(shop::Browsing::open(shop, now));
        }
    }

    /// Ask the open window's shop again, the same kind of shop as before.
    pub fn refresh_shop_window(&mut self, now: f64) {
        if let Some(b) = self.browsing.as_mut() {
            *b = shop::Browsing {
                browse: b.browse.again(Duration::ZERO),
                opened_at: now,
            };
        }
    }

    pub fn close_shop_window(&mut self) {
        self.browsing = None;
    }

    /// What the buyer's shop window shows, while one is open.
    #[must_use]
    pub fn shop_window(&self) -> Option<shop::ShopWindowView> {
        self.browsing.as_ref().map(shop::Browsing::view)
    }

    /// The window's Buy button for `count` of item `number`: the one `buy` tell it sends.
    #[must_use]
    pub fn shop_window_buy(&self, number: u32, count: u32) -> Option<String> {
        let b = &self.browsing.as_ref()?.browse;
        let row = b.rows().into_iter().find(|r| r.number == number)?;
        Some(format!("/t {}, {}", b.shop, b.buy_line(&row, count)))
    }

    /// What the engine asked for, into the host's queue and the frame.
    fn carry_out(
        &mut self,
        frame: &mut HookFrame<'_>,
        actions: &mut crate::actions::ActionQueue,
        nav: &mut crate::nav::Nav,
        printed: &mut Vec<pyreal_client_contract::chat::interface::ChatMessage>,
        chat_out: &mut Vec<String>,
    ) {
        let now = frame.local_time;
        let cancelled = std::mem::take(&mut self.world.cancelled);
        let halted = std::mem::take(&mut self.world.halted);
        if halted || cancelled {
            // Whatever is queued and not yet sent is dropped, and its movement stops.
            let attacking = if halted {
                actions.stop_all(NATIVE).1
            } else {
                for s in actions.stop_attacks(NATIVE) {
                    actions.settle_later(s);
                }
                actions.take_last_attacker(NATIVE)
            };
            // A cast or a use already sent runs on in the server; an attack the client can abort.
            let c = &frame.world.combat;
            if cancelled
                && attacking
                && (c.repeat_attacking
                    || c.attack_in_progress
                    || c.attack_server_response_pending
                    || c.build_in_progress)
            {
                frame.request(pyreal_client_contract::UiRequest::CombatAbortAttack);
            }
        }
        if halted {
            if nav.owner() == Some(NATIVE) {
                if let Some(s) = nav.stop(NATIVE) {
                    actions.settle_later(s);
                }
            }
            self.in_flight.clear();
        }
        // An action the engine stopped waiting for leaves the host's queue, so the next is not
        // held behind it, and a walk of its own stops, else it would pull the character from the
        // next. The rest of the queue and any other movement are left alone.
        for id in std::mem::take(&mut self.world.timed_out) {
            let host = self
                .in_flight
                .iter()
                .find_map(|(h, e)| (*e == id).then_some(*h));
            if let Some(h) = host {
                self.in_flight.remove(&h);
                actions.drop_action(NATIVE, h);
                if nav.works_on(NATIVE, h) {
                    let _ = nav.stop(NATIVE);
                }
            }
        }
        if std::mem::take(&mut self.world.peace) {
            let args = Value::map().with("mode", "peace");
            if let Ok(plan) = crate::actions::plan("combat.set_mode", &args, frame) {
                let _ = actions.push(NATIVE, plan, now);
            }
        }
        // What a salvage command came to, and the chest looter's lines.
        if let Ok(mut shown) = self.salvage_shown.lock() {
            self.world.told.append(&mut shown.said);
        }
        if let Ok(mut shown) = self.chest_shown.lock() {
            self.world.told.append(&mut shown.said);
        }
        self.world.told.extend(nav.take_said());
        // Busy long after the fight with nothing to fight: said in the log (`TickAnimStuck`). The
        // client's busy count stands in for RynthAi's animation queue.
        let step = self.anim_stuck.sample(
            now,
            frame.world.magic.busy_count > 0,
            self.combat.target().is_some(),
        );
        if let Some(line) = pyreal_automation::anim_stuck::AnimStuckWatch::line(step) {
            cat_log!(info, "automation", LogCat::General, "{line}");
        }
        for line in std::mem::take(&mut self.world.told) {
            printed.push(line_of(&line));
        }
        if std::mem::take(&mut self.world.log_out) {
            use pyreal_client_runtime::frame_hook::SessionRequest;
            frame.session_request(if self.away_host.stay_safe.close_game {
                SessionRequest::Quit
            } else {
                SessionRequest::LogOff
            });
        }
        // A stuck cast's target faced; the server's walk to something used keeps its own heading.
        if let Some(heading) = self.world.face.take() {
            if !nav.trip_under_way() && !frame.server_control {
                frame.nav(pyreal_client_runtime::frame_hook::NavRequest::Heading(
                    heading,
                ));
            }
        }
        // The engine's own moves: the jump that breaks a stuck cast, and the watchdog's jump
        // backwards or run back to a place.
        let watchdog = if std::mem::take(&mut self.world.unstick) {
            Some(crate::nav::Goal::Jump {
                heading: None,
                hold: 0.3,
                walk: false,
                direction: Some(pyreal_client_runtime::frame_hook::NavKey::Backward),
                settle: false,
            })
        } else if std::mem::take(&mut self.world.jump) {
            Some(crate::nav::Goal::Jump {
                heading: None,
                hold: 0.0,
                walk: false,
                direction: None,
                settle: false,
            })
        } else {
            self.world.go_to.take().map(|p| crate::nav::Goal::MoveTo {
                target: crate::overlay::Anchor::Place(inventory::position_of(&p)),
                range: 2.0,
            })
        };
        if let Some(goal) = watchdog.filter(|_| !nav.trip_under_way()) {
            let host_id = actions.allocate();
            if let Some(s) = nav.start(NATIVE, host_id, goal, now) {
                actions.settle_later(s);
            }
        }
        // The harmful spots of this landblock the server places and never shows, with those
        // learned: walks go round them.
        let traps = crate::nav::traps(
            frame,
            dun_patrol::hazard_world_of(frame),
            self.dun_patrol.learned.rows(),
        );
        nav.keep_off_traps = !self.where_to_hunt.traverse_traps;
        nav.unlock_doors = self.where_to_hunt.unlock_doors;
        nav.walk_by.clone_from(&traps);
        // And the cells the list floors with lava or acid, kept off with them.
        let pools = frame.places.player().map_or_else(Default::default, |me| {
            pyreal_navigation::dungeon::known_hazards::floor_cells(
                dun_patrol::hazard_world_of(frame),
                self.dun_patrol.learned.rows(),
                u16::try_from(me.cell.0 >> 16).unwrap_or(0),
            )
        });
        for (id, action) in std::mem::take(&mut self.world.outbox) {
            let cmd = match action.body {
                Body::Command(c) => c,
                Body::Line(line) => {
                    // A chat line from a route, sent as typed, within the chat limit plugins keep.
                    let pace = self
                        .asked_options
                        .pace
                        .get_or_insert_with(pyreal_plugin_api::pace::Pace::chat);
                    let r = if pace.ready(now) {
                        pace.note(now);
                        chat_out.push(line);
                        Ok(())
                    } else {
                        Err(CHAT_LIMIT.to_owned())
                    };
                    self.world.obs.answers.push((id, r));
                    continue;
                }
            };
            // A route's chat line, as if typed: a bot's command is carried out here and said what
            // came of it; anything else goes where a typed line goes, with the next frame.
            if let Command::BotLine(line) = &cmd {
                if bot_line(line) {
                    let said = self.run_bot_line(line);
                    // Empty: what comes of it is said as it happens.
                    if !said.is_empty() {
                        self.world.told.push(said);
                    }
                } else {
                    self.route_lines.push(line.clone());
                }
                self.world.obs.answers.push((id, Ok(())));
                continue;
            }
            // The stop after a teleport: the walk under way and the run lock let go.
            if matches!(cmd, Command::Stop) {
                if nav.owner() == Some(NATIVE) {
                    if let Some(s) = nav.stop(NATIVE) {
                        actions.settle_later(s);
                    }
                }
                self.world.obs.answers.push((id, Ok(())));
                continue;
            }
            // A journey is the travel's, over walking, portals and recalls, as a plugin's is.
            if let Command::Journey(p) = &cmd {
                if nav.trip_under_way() {
                    self.world.obs.answers.push((id, Err("travelling".into())));
                    continue;
                }
                let host_id = actions.allocate();
                self.in_flight.insert(host_id, id);
                let target =
                    pyreal_client_runtime::travel::TravelTarget::Place(inventory::position_of(p));
                let allow = pyreal_client_runtime::travel::TravelAllow::default();
                for s in nav.start_journey(NATIVE, host_id, target, allow, true) {
                    actions.settle_later(s);
                }
                continue;
            }
            // A turn to face a monster: at once, as the host steers; a trip of the player's keeps
            // its own heading, and the server's walk to something used its own.
            if let Command::Face(heading) = cmd {
                let answer = if nav.trip_under_way() {
                    Err("travelling".to_owned())
                } else if frame.server_control {
                    Err(pyreal_automation::GAVE_WAY.to_owned())
                } else {
                    frame.nav(pyreal_client_runtime::frame_hook::NavRequest::Heading(
                        heading,
                    ));
                    Ok(())
                };
                self.world.obs.answers.push((id, answer));
                continue;
            }
            // A hunt's walk: straight where the body walks the line, else a journey on foot, which
            // walks the route round walls and portals and opens the doors on the way.
            let walked = match &cmd {
                Command::Walk { to, within, .. } => Some((*to, *within, None)),
                Command::Leg(leg) => Some((leg.to, leg.within, Some(**leg))),
                _ => None,
            };
            let drops = !matches!(&cmd, Command::Walk { drops: false, .. });
            if let Some((to, within, leg)) = walked {
                if nav.trip_under_way() {
                    self.world.obs.answers.push((id, Err("travelling".into())));
                    continue;
                }
                let here = frame.places.player();
                let sealed = here.and_then(|h| frame.places.sealed(h.cell)) == Some(true);
                let target = hunt::walk_target(here.as_ref(), &to, sealed);
                // A point on a plate is stopped short of; the next leg passes it as far off as it can.
                // A walk that stops at its point stops further off: the body runs on past it.
                let stops = leg.is_none_or(|l| l.next.is_none());
                let short = here.as_ref().and_then(|h| {
                    if stops {
                        crate::nav::stop_short_of_trap(&traps, h, &target)
                    } else {
                        crate::nav::short_of_trap(&traps, h, &target)
                    }
                });
                let shortened = short.is_some();
                let target = short.unwrap_or(target);
                let host_id = actions.allocate();
                self.in_flight.insert(host_id, id);
                let straight = here.is_some_and(|h| {
                    (if leg.is_some() {
                        nav.leg_goes_straight(frame, &h, &target, now)
                    } else {
                        nav.goes_straight(frame, &h, &target, now)
                    }) && !crate::nav::crosses_trap(&traps, &h, &target)
                });
                // A route's leg is RynthAi's walk to its waypoint: where it can't go straight it
                // goes round by a journey that ends when stuck, and the walk's ladder takes over
                // from there (`NavigationEngine`'s watchdog and detours).
                if leg.is_some() {
                    self.leg_walk = Some((host_id, id));
                }
                if leg.is_some() && sealed {
                    // The ways back on the dungeon's floor map keep out of the hazards the patrol
                    // keeps out of (RynthAi's `PlanOnFloor` takes the patrol's avoid set).
                    if let Some(h) = here {
                        let block = u16::try_from(h.cell.0 >> 16).unwrap_or(0);
                        let world = frame.view.era().map_or_else(Default::default, |e| {
                            pyreal_navigation::dungeon::known_hazards::HazardWorld::of(
                                e.era,
                                e.wire_1999,
                            )
                        });
                        let learned = self.dun_patrol.learned.rows();
                        let mut cells = self.dun_patrol.hazards.get_hazard_cells();
                        cells.extend(self.dun_patrol.hazards.sheet_cells());
                        cells.extend(pyreal_navigation::dungeon::known_hazards::floor_cells(
                            world, learned, block,
                        ));
                        let circles = if self.where_to_hunt.avoid_floors {
                            pyreal_navigation::dungeon::known_hazards::spots(world, learned, block)
                                .iter()
                                .map(|s| (s.x, s.y, s.z, s.radius))
                                .collect()
                        } else {
                            Vec::new()
                        };
                        let openings = self.dun_patrol.shut_openings(block);
                        nav.floor_hazards(block, cells, circles, openings);
                    }
                }
                if straight || leg.is_some() {
                    let mut portals = crate::nav::portals(frame);
                    portals.extend(traps.iter().map(|(p, _)| *p));
                    let range = f64::from(within);
                    let settled = nav.start_walk(NATIVE, host_id, target, range, portals, now);
                    if let Some(leg) = leg {
                        let next = leg
                            .next
                            .map(|n| hunt::walk_target(Some(&target), &n, sealed))
                            .and_then(|n| crate::nav::runs_on_to(&traps, shortened, &target, n));
                        nav.steer_as_route(
                            leg.steering,
                            next,
                            leg.round,
                            leg.tight,
                            leg.turn_first,
                        );
                        // The dungeon patrol's own route passes a plain point it is stuck beside
                        // (RynthAi's `PatrolBlockedYd`); the player's routes keep every point.
                        let patrol = self.dun_patrol.is_active()
                            && matches!(
                                (self.dun_patrol.route(), self.hunt.route().as_ref()),
                                (Some(a), Some(b)) if Arc::ptr_eq(a, b)
                            );
                        if patrol {
                            nav.pass_blocked_points();
                        }
                    } else {
                        nav.steer_as_walk(self.where_to_hunt.steering);
                    }
                    if !drops {
                        nav.keep_off_drops();
                    }
                    if here.is_some_and(|h| crate::nav::walks_up_to_trap(&traps, &h, &target)) {
                        nav.walk_up();
                    }
                    // The dungeon hunt's and Camp's walks open a closed door near on their way, Open Doors on
                    // or not (`AskForDoorAhead`).
                    let route = self.hunt.route();
                    let own =
                        self.dun_hunt.walks(route.as_ref()) || self.camp.walks(route.as_ref());
                    let hunt_walk = own.then_some(crate::nav::OpensDoors {
                        range: dun_hunt::DOOR_AHEAD_M,
                        on_path: true,
                    });
                    if let Some(doors) = self.where_to_hunt.opens_doors().or(hunt_walk) {
                        nav.open_doors_on_walk(doors);
                    }
                    if let Some(s) = settled {
                        actions.settle_later(s);
                    }
                    if !straight {
                        for s in nav.go_round() {
                            actions.settle_later(s);
                        }
                    }
                } else {
                    let goal = pyreal_client_runtime::travel::TravelTarget::Place(target);
                    let on_foot = pyreal_client_runtime::travel::TravelAllow {
                        drops,
                        ..crate::nav::on_foot()
                    };
                    for s in nav.start_journey(NATIVE, host_id, goal, on_foot, false) {
                        actions.settle_later(s);
                    }
                    nav.journey_ends_within(target, f64::from(within));
                }
                continue;
            }
            // Make kits' answer to the server's chance question, straight to the client as scroll
            // crafting's is: the question is about the engine's own combine.
            if let Command::Confirm { question, yes } = cmd {
                frame.request(pyreal_client_contract::UiRequest::AnswerCraft {
                    context: question,
                    yes,
                });
                self.world.obs.answers.push((id, Ok(())));
                continue;
            }
            // A jump: a route's jump point, facing its heading with the forward key held, or
            // Auto-Heal's failsafe, in place, which breaks a cast the server is stuck on.
            // A tap jump before a pickup: answered as the character leaves the ground.
            if matches!(cmd, Command::TapJump) {
                if nav.trip_under_way() {
                    self.world.obs.answers.push((id, Err("travelling".into())));
                    continue;
                }
                let host_id = actions.allocate();
                self.in_flight.insert(host_id, id);
                let goal = crate::nav::Goal::Jump {
                    heading: None,
                    hold: 0.0,
                    walk: false,
                    direction: None,
                    settle: false,
                };
                if let Some(s) = nav.start(NATIVE, host_id, goal, now) {
                    actions.settle_later(s);
                }
                continue;
            }
            if let Command::Jump {
                heading,
                hold,
                walk,
            } = &cmd
            {
                if nav.trip_under_way() {
                    self.world.obs.answers.push((id, Err("travelling".into())));
                    continue;
                }
                let host_id = actions.allocate();
                self.in_flight.insert(host_id, id);
                let goal = crate::nav::Goal::Jump {
                    heading: heading.map(f64::from),
                    hold: f64::from(hold.clamp(0.0, 1.0)),
                    walk: *walk,
                    direction: heading.map(|_| pyreal_client_runtime::frame_hook::NavKey::Forward),
                    settle: true,
                };
                if let Some(s) = nav.start(NATIVE, host_id, goal, now) {
                    actions.settle_later(s);
                }
                continue;
            }
            if let Command::Sidestep { left } = cmd {
                use pyreal_client_runtime::frame_hook::NavKey;
                if nav.trip_under_way() {
                    self.world.obs.answers.push((id, Err("travelling".into())));
                    continue;
                }
                let host_id = actions.allocate();
                self.in_flight.insert(host_id, id);
                let goal = crate::nav::Goal::Motion {
                    key: if left {
                        NavKey::StrafeLeft
                    } else {
                        NavKey::StrafeRight
                    },
                    also: None,
                    secs: Some(Command::SIDESTEP_FOR),
                    walk: false,
                };
                if let Some(s) = nav.start(NATIVE, host_id, goal, now) {
                    actions.settle_later(s);
                }
                continue;
            }
            // A route's person to talk to: the nearest of that name, used. A carried item by name.
            let cmd = match cmd {
                Command::UseCarried(name) => match recall::carried(
                    frame.world,
                    crate::observe::held_items(frame).into_keys(),
                    |c| frame.view.cooldown_held(c, frame.view.now()),
                    &name,
                ) {
                    Ok(item) => Command::Use(item),
                    Err(why) => {
                        self.world.obs.answers.push((id, Err(why)));
                        continue;
                    }
                },
                Command::UseNamed { name, within, spot } => {
                    match crate::nav::nearest_named(frame, &name, f64::from(within), spot.as_ref())
                    {
                        Some(object) => Command::Use(object.0),
                        None => {
                            let why = if within.is_finite() {
                                format!("no {name} within {within:.0} meters")
                            } else {
                                format!("no {name} in sight")
                            };
                            self.world.obs.answers.push((id, Err(why)));
                            continue;
                        }
                    }
                }
                c => c,
            };
            // With Traverse Known Traps off, nothing by a trap or in a listed pool is walked to or
            // used, nor used across a trap: the server walks the body to it straight.
            let object = match &cmd {
                Command::Use(o) | Command::WalkTo { object: o, .. } => Some(*o),
                Command::MoveTo {
                    object: Some(o), ..
                } => Some(*o),
                _ => None,
            };
            let across = |at: &Position| {
                matches!(cmd, Command::Use(_))
                    && frame
                        .places
                        .player()
                        .is_some_and(|me| crate::nav::crosses_trap(&traps, &me, at))
            };
            if nav.keep_off_traps
                && object
                    .and_then(|o| frame.places.object(ObjectId(o)))
                    .is_some_and(|at| {
                        crate::nav::by_trap(&traps, &at)
                            || across(&at)
                            || pools.contains(&at.cell.0)
                    })
            {
                self.world
                    .obs
                    .answers
                    .push((id, Err("it is near a trap".into())));
                continue;
            }
            // A patrol's rooms in turn, without stopping between them: the travel's.
            if let Command::WalkThrough(points) = &cmd {
                if nav.trip_under_way() || points.is_empty() {
                    self.world.obs.answers.push((id, Err("travelling".into())));
                    continue;
                }
                let host_id = actions.allocate();
                self.in_flight.insert(host_id, id);
                // A room's point on a plate is stopped short of, from the point before it.
                let mut before = frame.places.player();
                let places = points
                    .iter()
                    .map(|p| {
                        let at = inventory::position_of(p);
                        let at = before
                            .as_ref()
                            .and_then(|b| crate::nav::short_of_trap(&traps, b, &at))
                            .unwrap_or(at);
                        before = Some(at);
                        at
                    })
                    .collect();
                for s in nav.start_through(NATIVE, host_id, places, crate::nav::on_foot()) {
                    actions.settle_later(s);
                }
                continue;
            }
            // A fight's run is straight at its place, with no route to keep it off a ledge.
            if let Command::MoveTo {
                place,
                range,
                drops: false,
                ..
            } = &cmd
            {
                let to = inventory::position_of(place);
                let off = frame.places.player().and_then(|here| {
                    frame
                        .places
                        .ledge(&here, &crate::nav::short_by(&here, &to, *range))
                });
                if off == Some(true) {
                    self.world
                        .obs
                        .answers
                        .push((id, Err("a ledge is in the way".into())));
                    continue;
                }
            }
            // A walk is the host's own movement; the player's own trip from Travel comes first,
            // as it does for plugins. A follow is nav.follow's: it steers and keeps pace.
            let walk = match &cmd {
                Command::Follow { object, range } => {
                    Some((crate::overlay::Anchor::Object(ObjectId(*object)), *range))
                }
                Command::MoveTo {
                    object,
                    place,
                    range,
                    ..
                } => Some((
                    match object {
                        Some(o) => crate::overlay::Anchor::Object(ObjectId(*o)),
                        None => crate::overlay::Anchor::Place(Position::new(
                            CellId(place.cell),
                            Frame::new(Vec3::new(place.x, place.y, place.z), Quat::IDENTITY),
                        )),
                    },
                    *range,
                )),
                Command::WalkTo { object, metres } => {
                    Some((crate::overlay::Anchor::Object(ObjectId(*object)), *metres))
                }
                Command::WalkBack(p) => Some((
                    crate::overlay::Anchor::Place(inventory::position_of(p)),
                    2.0,
                )),
                _ => None,
            };
            if let Some((target, range)) = walk {
                if nav.trip_under_way() {
                    self.world.obs.answers.push((id, Err("travelling".into())));
                    continue;
                }
                let host_id = actions.allocate();
                self.in_flight.insert(host_id, id);
                // A move whose straight line crosses a harmful spot goes round it by a journey on
                // foot to where it was going.
                let over_trap = match (&cmd, frame.places.player()) {
                    (Command::Follow { .. }, _) | (_, None) => None,
                    (_, Some(here)) => {
                        let to = match target {
                            crate::overlay::Anchor::Place(p) => Some(p),
                            crate::overlay::Anchor::Object(o) => frame.places.object(o),
                        };
                        to.filter(|to| crate::nav::crosses_trap(&traps, &here, to))
                    }
                };
                if let Some(to) = over_trap {
                    let target = pyreal_client_runtime::travel::TravelTarget::Place(to);
                    let on_foot = pyreal_client_runtime::travel::TravelAllow {
                        drops: !matches!(&cmd, Command::MoveTo { drops: false, .. }),
                        ..crate::nav::on_foot()
                    };
                    for s in nav.start_journey(NATIVE, host_id, target, on_foot, false) {
                        actions.settle_later(s);
                    }
                    continue;
                }
                let goal = match (&cmd, target) {
                    (Command::Follow { .. }, crate::overlay::Anchor::Object(object)) => {
                        crate::nav::Goal::Follow {
                            object,
                            range: f64::from(range),
                            portals: self.where_to_hunt.follow_portals,
                        }
                    }
                    _ => crate::nav::Goal::MoveTo {
                        target,
                        range: f64::from(range),
                    },
                };
                let follows = matches!(goal, crate::nav::Goal::Follow { .. });
                if let Some(s) = nav.start(NATIVE, host_id, goal, now) {
                    actions.settle_later(s);
                }
                // With Open Doors on, a follow opens a door shut right in front of it.
                if let Some(doors) = self.where_to_hunt.opens_doors().filter(|_| follows) {
                    nav.open_doors_on_walk(doors);
                }
                continue;
            }
            if cmd == Command::Tidy {
                self.tidy_asked = true;
                self.world.obs.answers.push((id, Ok(())));
                continue;
            }
            // An item sent out of the main pack stays new loot for the Sort Into rules.
            if let Command::Take { item, container } = &cmd {
                let main = frame.world.player;
                let w = frame.world.weenie(ObjectId(*item));
                if main.is_some()
                    && w.is_some_and(|w| w.pwd.container_id == main)
                    && main != Some(ObjectId(*container))
                {
                    self.moved_out.push(*item);
                }
            }
            let planned = plan_of(cmd, frame).map(|mut p| {
                // The engine has gated it in its domain already.
                p.domain = action.domain;
                p
            });
            match planned.and_then(|p| actions.push(NATIVE, p, now).map_err(|e| e.to_string())) {
                Ok(host_id) => {
                    self.in_flight.insert(host_id, id);
                }
                Err(why) => self.world.obs.answers.push((id, Err(why))),
            }
        }
    }

    /// An answer the host settled for one of the engine's actions.
    pub(crate) fn settle(&mut self, host_id: i64, result: Result<(), String>) {
        if self.scribe_answered(host_id, &result)
            || self.vendoring.settle(host_id, &result)
            || self.pickup.settle(host_id, &result)
            || self.rynth_sort.settle(host_id, &result)
        {
            return;
        }
        if let Some(id) = self.in_flight.remove(&host_id) {
            self.world.obs.answers.push((id, result));
        }
    }

    /// The engine's cast the server has yet to answer, for its breaker. An answer stays until the
    /// engine has seen it.
    fn see_open_cast(&mut self, frame: &HookFrame<'_>, actions: &crate::actions::ActionQueue) {
        let obs = &mut self.world.obs;
        let Some(c) = actions.open_cast() else {
            obs.open_cast.take_if(|c| c.answered.is_none());
            return;
        };
        let target = c.target.filter(|t| Some(*t) != frame.world.player);
        obs.open_cast = Some(pyreal_automation::OpenCast {
            serial: u64::try_from(c.id).unwrap_or(0),
            spell: c.spell,
            scarabs: scarabs_of(frame, c.spell),
            target: target.and_then(|t| frame.places.object(t)).map(|p| Place {
                cell: p.cell.0,
                x: p.frame.origin.x,
                y: p.frame.origin.y,
                z: p.frame.origin.z,
            }),
            age: Duration::try_from_secs_f64(frame.local_time - c.at).unwrap_or_default(),
            answered: c.answered,
        });
    }

    /// This frame's facts into the world's observation.
    fn observe(&mut self, frame: &HookFrame<'_>) {
        let view = frame.view;
        let world = frame.world;
        let obs = &mut self.world.obs;
        // A dropped session is a disconnect even while the world still holds the character.
        obs.connected = match frame.session.phase {
            pyreal_client_runtime::frame_hook::SessionPhase::InWorld => true,
            pyreal_client_runtime::frame_hook::SessionPhase::Disconnected => false,
            _ => frame.view.player().is_some(),
        };
        #[allow(clippy::cast_possible_truncation)]
        {
            obs.heading = frame
                .places
                .player()
                .map(|p| crate::places::heading(&p) as f32);
        }
        obs.airborne = frame.body.is_some_and(|b| b.airborne);
        obs.on_foot = frame.body.is_some_and(|b| b.on_foot);
        obs.position = frame.places.player().map(|p| Place {
            cell: p.cell.0,
            x: p.frame.origin.x,
            y: p.frame.origin.y,
            z: p.frame.origin.z,
        });
        if let Some((total, _)) = crate::observe::experience(world) {
            obs.experience = u64::try_from(total).unwrap_or(0);
        }
        obs.luminance = u64::try_from(view.luminance().0).unwrap_or(0);
        if let Some(me) = world.player {
            let name = world.weenie(me).map_or("", |w| w.pwd.name.as_str());
            // The character's row is made with no properties; its description fills them.
            let described = world.login_player_desc().and(world.player_qualities());
            if let Some(n) = self.deaths.since_login(me, name, described) {
                obs.deaths = n;
            }
        }
        obs.vitae = view.vitae().map_or(0, |m| {
            let percent =
                pyreal_primitives::num::to_i32(((1.0 - m.clamp(0.0, 1.0)) * 100.0).round());
            u32::try_from(percent).unwrap_or(0)
        });
        obs.portal_space = frame.session.portal_space;
        obs.arriving = frame.session.arriving;
        obs.portal_too_soon |= frame.outcomes.iter().any(|o| {
            use pyreal_client_runtime::frame_hook::Outcome;
            let (Outcome::WeenieError { code } | Outcome::UseDone { failure: code }) = o else {
                return false;
            };
            *code == pyreal_client_runtime::travel::TELEPORTED_TOO_RECENTLY
        });
        obs.travelling = frame
            .travel
            .trip
            .as_ref()
            .is_some_and(|t| t.id & pyreal_client_runtime::travel::NATIVE_TRIP != 0);
        obs.lagging_for = frame
            .session
            .link_quiet_ms
            .map_or(Duration::ZERO, Duration::from_millis);
        obs.player_killer = world.player.and_then(|p| world.weenie(p)).is_some_and(|w| {
            w.pwd.bitfield & pyreal_rules::weenie::bitfield::PLAYER_KILLER_ANY != 0
        });
        let health = world
            .player
            .and_then(|p| view.vital(p, pyreal_client_contract::Vital::Health))
            .map(|(c, _)| c);
        if let (Some(h), Some(was)) = (health, self.last_health) {
            if h < was {
                self.hurt_at = Some(frame.local_time);
            }
        }
        self.last_health = health;
        for (host_id, r) in std::mem::take(&mut self.settled) {
            self.trade_settled(host_id, &r);
            self.buff_bot_settled(host_id, &r);
            self.settle(host_id, r);
        }
        // The character is read only while automation is in use: the era's catalogue costs a
        // few milliseconds to build, once, and a player who never turns anything on never pays.
        let in_use = self.engine.any_on() || !self.asks.is_empty();
        // The healing and cosmetic pets watch the chat and the pets with nothing on too.
        let pets_wanted = self.combat.pets_wanted();
        // Make ammo now works with nothing on, as RynthAi's does with the macro off, and so
        // does Make kits.
        let ammo_asked = self.combat.ammo_asked() || self.kits_wanted();
        // The Crafting window's plan reads the pack once a second with nothing wanted.
        if frame.world.player.is_some()
            && (self.kits_wanted() || (frame.local_time - self.kits_looked).abs() >= 1.0)
        {
            self.kits_looked = frame.local_time;
            self.kits_observe(frame);
            self.tinker_observe(frame);
        }
        let due = self
            .built
            .as_ref()
            .is_none_or(|(t, _)| frame.local_time - t >= REBUILD || frame.local_time < *t)
            || !self.world.obs.answers.is_empty();
        if in_use {
            // What lava or acid did to the character: Escape Hazards walks back out of it. As in
            // RynthAi, a hit marks no floor for the routes.
            self.world.obs.hazard_hits.extend(
                frame
                    .chat
                    .iter()
                    .filter_map(|l| pyreal_automation::hazard::HazardHit::read(&l.body)),
            );
            // A listed trap the character stands by casting on it: walked back out of as well.
            if let Some(hit) = self.trap_fired(frame) {
                self.world.obs.hazard_hits.push(hit);
            }
            // The game's line for a kit used on the character: Auto-Heal settles the kit by it.
            self.world.obs.kit_results.extend(
                frame
                    .chat
                    .iter()
                    .filter(|l| !l.spell_words)
                    .filter_map(|l| pyreal_automation::heal::KitResult::read(&l.body)),
            );
        }
        if in_use || pets_wanted {
            // The server's lines about pet summons and essence refills. The summoner reads what
            // came of a use from them, as the server answers a refused one as one that worked.
            self.world.obs.pet_lines.extend(
                frame
                    .chat
                    .iter()
                    .filter(|l| !l.spell_words)
                    .filter_map(|l| pyreal_automation::PetLine::read(&l.body)),
            );
        }
        if in_use || ammo_asked {
            // Every chat line goes to the ammunition crafter, which reads the server's line for
            // each combine as RynthAi's reads its chat.
            self.world
                .obs
                .craft_lines
                .extend(frame.chat.iter().map(|l| l.body.clone()));
        }
        // A meta's NeedToBuff reads the character too.
        // Recharge Items with the macro off reads it too.
        let read = in_use
            || ammo_asked
            || self.tell_features_on()
            || self.need_asked.load(std::sync::atomic::Ordering::Relaxed)
            || self.engine.off_duty_wanted();
        if read && due && self.packs_here.look(frame.world, frame.local_time) {
            if let Some(c) = self.character(frame) {
                // Follow and Assist's leader, and Auto-Heal's Heal, Re-stam and Infuse Others.
                let others =
                    self.engine.is_on(BotFeature::Vitals) && self.in_force.heal.heals_others();
                if self.engine.is_on(BotFeature::Follow)
                    || others
                    || !self.asks.is_empty()
                    || !self.following.asks.is_empty()
                {
                    self.world.obs.party = Some(Arc::new(self.party(frame)));
                }
                // Whom a follow route may name.
                self.world.obs.people = if self.engine.is_on(BotFeature::CombatRoute) {
                    people(frame)
                } else {
                    Vec::new()
                };
                let c = Arc::new(c);
                self.world.obs.components_out =
                    self.away_host.components_out(&c, self.engine.any_on());
                self.built = Some((frame.local_time, Arc::clone(&c)));
                self.world.obs.character = Some(c);
            }
        }
        // The field, only while Auto-Combat or hunting is in use (a route opens its doors and
        // takes its portals from it): again after the fights' events.
        let reads_field = |f: BotFeature| {
            matches!(
                f,
                BotFeature::Combat | BotFeature::CombatRoute | BotFeature::CombatRoam
            )
        };
        let fighting = BotFeature::ALL
            .into_iter()
            .any(|f| reads_field(f) && self.engine.is_on(f))
            || self.page_shown
            || pets_wanted
            || ammo_asked
            || self.pack_fill_due()
            || self
                .asks
                .iter()
                .any(|a| matches!(a, Ask::Switch(f, true) if reads_field(*f)));
        let due = self
            .fielded
            .is_none_or(|t| frame.local_time - t >= REBUILD || frame.local_time < t)
            || !self.world.obs.answers.is_empty();
        if fighting && due {
            self.fighting
                .set_reach(self.field_look(), self.combat.kept_range());
            self.fighting.set_sight_rules(self.combat.sight_rules());
            self.fighting.watch(self.combat.watched());
            let obs = &self.world.obs;
            let aims = obs
                .field
                .as_deref()
                .map(|f| self.combat.missile_aims(f, obs.character.as_deref()));
            self.fighting.aim_missiles(aims.unwrap_or_default());
            // The essences the Items list and the Pets tab name, whatever they are called.
            let s = self.combat.settings();
            let care = &s.pet_care;
            let names: Vec<String> = s
                .pets
                .iter()
                .chain(care.roles.iter().map(|(n, _)| n))
                .chain([&care.heal_pet, &care.cosmetic_pet])
                .cloned()
                .collect();
            self.fighting.set_pet_names(&names);
            let hunt = self.where_to_hunt.settings();
            self.fighting.set_use_names(
                &hunt.use_names,
                pyreal_automation::hunt::use_passing::reach_metres(hunt.use_reach),
            );
            let mut field = self.fighting.build(frame);
            // Not appraised yet, or 40 "Unknown": the weakness tables' species, as RynthAi's.
            {
                let t = self.weakness.shared.borrow();
                for m in &mut field.monsters {
                    m.species = t.species_of(m.wcid, &m.name, m.species);
                }
            }
            field.hazard_cells = self.dun_patrol.hazards.get_hazard_cells();
            field
                .hazard_cells
                .extend(self.dun_patrol.hazards.sheet_cells());
            // And the sheets the world's server list puts in this landblock.
            if let Some(p) = frame.places.player() {
                let world = frame.view.era().map_or_else(Default::default, |e| {
                    pyreal_navigation::dungeon::known_hazards::HazardWorld::of(e.era, e.wire_1999)
                });
                let block = u16::try_from(p.cell.0 >> 16).unwrap_or(0);
                field
                    .hazard_cells
                    .extend(pyreal_navigation::dungeon::known_hazards::floor_cells(
                        world,
                        self.dun_patrol.learned.rows(),
                        block,
                    ));
            }
            // The Pets tab's stat lines, and the time the pet out has left.
            self.pet_reads = combat::pet_reads(frame.world, &field);
            self.pet_life = field.pets_out.first().map(|p| {
                pets::PetLife::read(
                    self.pet_life,
                    p.id,
                    frame.local_time,
                    combat::pet_lifespan(frame.world, p.id),
                )
            });
            self.world.obs.field = Some(Arc::new(field));
            self.fielded = Some(frame.local_time);
        } else if !fighting && self.world.obs.field.is_some() {
            self.world.obs.field = None;
            self.fielded = None;
        }
        if self.engine.is_on(BotFeature::Combat) {
            self.world.obs.fight_lines.extend(
                frame
                    .chat
                    .iter()
                    .filter(|l| {
                        l.body.starts_with(pyreal_automation::power::EFFECT_LINE)
                            || l.body
                                .starts_with(pyreal_automation::combat::MISSILE_ENV_LINE)
                            || l.body
                                .contains(pyreal_automation::combat::CAST_REFUSED_LINE)
                    })
                    .map(|l| l.body.clone()),
            );
        }
        // Mana tap with macro off reads the pack and the drain's lines with Auto-Loot off too.
        // Recharge Items reads what the server says of the worn items' mana and the stone used.
        let draining_off = self.engine.off_duty_wanted();
        if self.engine.is_on(BotFeature::Loot)
            || self.engine.is_on(BotFeature::SelfBuff)
            || self.engine.is_on(BotFeature::Vitals)
            || draining_off
        {
            self.world.obs.loot_lines.extend(
                frame
                    .chat
                    .iter()
                    .filter(|l| !l.spell_words && !players_words(l.ty, &l.body))
                    .map(|l| l.body.clone()),
            );
        }
        // The inventory, only while Auto-Loot or Auto-Sell is in use:
        // again each frame while items wait to be judged, a few a frame.
        let stocking = self.engine.is_on(BotFeature::Loot)
            || draining_off
            || self.engine.is_on(BotFeature::VendorTrip)
            || self.engine.is_on(BotFeature::CombatUnattended)
            || self.asks.iter().any(|a| {
                matches!(
                    a,
                    Ask::Switch(BotFeature::Loot | BotFeature::VendorTrip, true)
                )
            });
        let due = self
            .stocked
            .is_none_or(|t| frame.local_time - t >= REBUILD || frame.local_time < t)
            || self.looting.backlog > 0
            || !self.world.obs.answers.is_empty();
        if stocking && due {
            let listed = self.looter_listed();
            self.looting.set_listed(listed);
            self.looting
                .set_like_kept(self.rynth_loot_choice().loot_like_kept);
            let inv = self.looting.build(frame);
            self.world.obs.pack_full = inv.loot_full();
            self.world.obs.inventory = Some(Arc::new(inv));
            self.stocked = Some(frame.local_time);
        } else if !stocking && self.world.obs.inventory.is_some() {
            self.world.obs.inventory = None;
            self.world.obs.pack_full = false;
            self.stocked = None;
        }
    }

    /// The names of the items in use, which the Rynth looter neither salvages nor drains.
    fn looter_listed(&self) -> Vec<String> {
        self.items_in_use().into_iter().collect()
    }

    /// Reads the era's spells into the catalogue, once.
    pub(crate) fn read_catalogue(&mut self, frame: &HookFrame<'_>) {
        let world = frame.world;
        let Some(table) = world.magic.spell_table.as_ref() else {
            return;
        };
        let key = Arc::as_ptr(table) as usize;
        if self.catalogue.as_ref().is_none_or(|(k, _)| *k != key) {
            let comps = &world.magic.catalogue;
            let cat = catalogue_with_burn(
                table,
                &|scid| {
                    comps
                        .inq_spell_component_base(scid)
                        .map(|b| b.name.clone())
                        .filter(|n| !n.is_empty())
                },
                &|scid| comps.inq_spell_component_base(scid).map(|b| b.burn),
            );
            self.catalogue = Some((key, Arc::new(cat)));
            self.book = None;
        }
    }

    /// What the client knows of the character now.
    fn character(&mut self, frame: &HookFrame<'_>) -> Option<Character> {
        let view = frame.view;
        let world = frame.world;
        let me = world.player?;
        let table = world.magic.spell_table.as_ref()?;
        self.read_catalogue(frame);
        let cat = Arc::clone(&self.catalogue.as_ref()?.1);
        let taught: Vec<u32> = world
            .player_qualities()
            .and_then(|q| q.spell_book.as_ref())
            .map(|b| b.keys().copied().collect())
            .unwrap_or_default();
        // A focus or an infusion gained or lost changes what a school's spells take.
        let scarab_only = [1, 2, 3, 4, 5].map(|school| {
            let owned = world.magic_pack_is_owned(world.school_of_magic_to_wcid(school));
            world.get_appropriate_spell_formula(school, owned)
                == pyreal_client_model::magic::SpellFormulaKind::ScarabOnly
        });
        let key = (taught, scarab_only);
        if self.book.as_ref().is_none_or(|(k, _)| *k != key) {
            // Auto-Combat's spells have their formulas here too.
            let formulas = key
                .0
                .iter()
                .filter_map(|id| table.spells.get(id).map(|b| (*id, b)))
                .map(|(id, b)| {
                    let f = world.spell_formula(b);
                    (id, f.iter().copied().filter(|c| *c != 0).collect())
                })
                .collect();
            let book = Spellbook {
                catalogue: Arc::clone(&cat),
                known: key
                    .0
                    .iter()
                    .copied()
                    .filter(|id| {
                        cat.spells.contains_key(id)
                            || cat.vital_spells.contains_key(id)
                            || cat.other_vital_spells.contains_key(id)
                            || *id == pyreal_automation::heal::LIFESTONE_RECALL
                    })
                    .collect(),
                formulas,
            };
            self.book = Some((key, Arc::new(book)));
        }
        let book = Arc::clone(&self.book.as_ref()?.1);
        // The schools' skills and Healing by their names too, wherever a list numbers them its
        // own way.
        let school_skill = |name: &str| {
            if name == "Healing" {
                return Some(pyreal_automation::heal::HEALING);
            }
            [
                School::War,
                School::Life,
                School::Item,
                School::Creature,
                School::Void,
            ]
            .into_iter()
            .find(|sc| sc.skill_name() == name)
            .map(School::skill)
        };
        let specialized = view
            .skills()
            .iter()
            .filter(|s| s.sac >= 3)
            .map(|s| school_skill(&s.name).unwrap_or(s.id))
            .collect();
        let skills = view
            .skills()
            .iter()
            .map(|s| {
                (
                    school_skill(&s.name).unwrap_or(s.id),
                    Skill {
                        name: s.name.clone(),
                        current: u32::try_from(s.effective.max(0)).unwrap_or(0),
                        trained: s.sac >= 2,
                    },
                )
            })
            .collect();
        let mut signals = Vec::new();
        let mut now_effects = BTreeMap::new();
        // Who cast each enchantment: a worn item's own spells have the item as their caster.
        let casters: BTreeMap<u32, u32> = world
            .player_qualities()
            .map(|q| {
                q.enchantments
                    .enchantments_in_effect()
                    .iter()
                    .map(|e| (e.id, e.caster.0))
                    .collect()
            })
            .unwrap_or_default();
        let effects: Vec<Effect> = view
            .active_effects()
            .into_iter()
            .map(|e| {
                let left = (!e.permanent).then(|| Duration::from_secs_f64(e.remaining.max(0.0)));
                let was = self.last_effects.get(&e.id).copied();
                if was.is_none_or(|w| e.remaining > w + 2.0) && e.beneficial {
                    signals.push(Signal::BuffLanded);
                }
                now_effects.insert(e.id, e.remaining);
                Effect {
                    spell: e.spell,
                    category: u32::from(e.category),
                    difficulty: cat
                        .spells
                        .get(&e.spell)
                        .map_or(u32::try_from(e.power_level.max(0)).unwrap_or(0), |s| {
                            s.difficulty
                        }),
                    left,
                    source: casters
                        .get(&e.id)
                        .copied()
                        .filter(|c| *c != 0 && *c != me.0),
                }
            })
            .collect();
        // The first reading after login sees every buff: no landing.
        if !self.last_effects.is_empty() || self.built.is_some() {
            self.world.obs.signals.extend(signals.into_iter().take(1));
        }
        self.last_effects = now_effects;
        let mut wanted_comps: BTreeSet<u32> = BTreeSet::new();
        for f in book.formulas.values() {
            wanted_comps.extend(f.iter().copied());
        }
        let components = wanted_comps
            .into_iter()
            .map(|scid| {
                let wcid = world.magic.catalogue.scid_to_wcid(scid);
                let n = world
                    .magic
                    .components
                    .num_component(&world.magic.catalogue, wcid);
                (scid, u32::try_from(n.max(0)).unwrap_or(0))
            })
            .collect();
        let mut equipped = Vec::new();
        let (mut caster, mut weapon, mut off_hand) = (None, None, None);
        let mut pack_casters = Vec::new();
        let wand_defense = self.in_force.buff.wand_defense;
        // Casters not yet appraised, whose wield requirements aren't known: after the rest.
        let mut unread_casters = Vec::new();
        let mut stowed = Vec::new();
        let mut mana_sources = Vec::new();
        let mut restoratives = Vec::new();
        let mut buff_items = Vec::new();
        let mut ration_items = Vec::new();
        let mut dispel_items = Vec::new();
        let combat_settings = self.combat.settings();
        let listed = combat_settings.weapons.clone();
        // Where a caster stands on the weapons list, for the order casters are held in.
        let listed_at = |name: &str| {
            listed
                .iter()
                .position(|n| n.trim().eq_ignore_ascii_case(name))
        };
        let mut caster_listed = false;
        // A weapon in hand, or one carried that is listed to fight with (any, with no list).
        let mut carried_weapon = false;
        let in_pack = |w: &pyreal_client_model::weenie::Weenie| {
            let holder = w.pwd.container_id;
            holder == Some(me)
                || holder
                    .is_some_and(|c| world.weenie(c).and_then(|c| c.pwd.container_id) == Some(me))
        };
        for (id, w) in world.tables.weenies.iter() {
            let t = w.inq_type();
            if w.pwd.wielder_id == Some(me) {
                self.reads_tell_casts = self.reads_tell_casts || tells_a_cast(view, id);
                let mana = mana_of(world, id);
                equipped.push(Item {
                    id: id.0,
                    name: w.pwd.name.clone(),
                    item_type: t,
                    mana,
                    appraised: appraised_of(view, world, table, id, true),
                    unenchantable: unenchantable(world, id),
                    worn: w.pwd.location.unwrap_or(0),
                });
                let at = w.pwd.location.unwrap_or(0);
                if t & item_type::CASTER != 0 {
                    caster = Some(id.0);
                    caster_listed |= listed_at(&w.pwd.name).is_some();
                } else if at & loc::SHIELD != 0 {
                    off_hand = Some(id.0);
                } else if t & item_type::WEAPON != 0 && at & loc::MISSILE_AMMO == 0 {
                    // Arrows worn are of a weapon's type, and no weapon in hand.
                    weapon = Some(id.0);
                }
            } else if in_pack(w) {
                if t & item_type::CASTER != 0 {
                    let at = listed_at(&w.pwd.name);
                    // A caster with no wield requirement is the surest, as RynthAi's BuffWandRank.
                    let plain =
                        crate::reads::int(world, id, WIELD_REQUIREMENT).is_none_or(|r| r == 0);
                    // With Buff with the best melee-defense wand, the most melee defense first,
                    // to a tenth of a percent (RynthAi's WandRanking); unknown counts as none.
                    let defense = if wand_defense {
                        crate::reads::float(world, id, WEAPON_DEFENSE).map_or(0, defense_tenths)
                    } else {
                        0
                    };
                    let rank = (
                        std::cmp::Reverse(defense),
                        at.unwrap_or(usize::MAX),
                        !plain,
                        id.0,
                    );
                    // A listed caster the character can't wield leaves the others to be held.
                    let wields = may_wield(view.appraisal(id).as_ref());
                    match wields {
                        Some(true) => pack_casters.push((rank, at.is_some())),
                        Some(false) => {}
                        None => unread_casters.push((rank, at.is_some())),
                    }
                    if wields != Some(false) {
                        caster_listed |= at.is_some();
                    }
                } else if t & item_type::WEAPON != 0 || w.pwd.combat_use == Some(4) {
                    stowed.push(Item {
                        id: id.0,
                        name: w.pwd.name.clone(),
                        item_type: t,
                        mana: mana_of(world, id),
                        appraised: appraised_of(view, world, table, id, false),
                        unenchantable: unenchantable(world, id),
                        worn: 0,
                    });
                }
                if t & item_type::WEAPON != 0
                    && (listed.is_empty()
                        || listed.iter().any(|n| n.eq_ignore_ascii_case(&w.pwd.name)))
                {
                    carried_weapon = true;
                }
                if pyreal_automation::buff::BUFF_ITEMS
                    .iter()
                    .any(|(n, _)| n.eq_ignore_ascii_case(&w.pwd.name))
                {
                    let mut casts = crate::reads::spells(world, id);
                    casts.extend(w.pwd.spell_id.map(u32::from));
                    buff_items.push(pyreal_automation::buff::BuffItem {
                        id: id.0,
                        name: w.pwd.name.clone(),
                        casts,
                    });
                }
                if pyreal_automation::buff::is_ration_item(&w.pwd.name) {
                    ration_items.push((
                        id.0,
                        w.pwd.name.clone(),
                        w.pwd.stack_size.map_or(1, u32::from),
                    ));
                }
                let casts = w.pwd.spell_id.and_then(|s| table.spells.get(&u32::from(s)));
                if is_dispel_item(w, casts) {
                    dispel_items.push((id.0, w.pwd.name.clone()));
                }
                if let Some(r) = restorative_of(world, id, w) {
                    restoratives.push(r);
                }
                if t & item_type::MANASTONE != 0 {
                    // An appraised stone with no charge in it is empty: the server leaves the
                    // charge out of an empty stone (RynthAi's RequestStoneId).
                    let mana = crate::reads::int(world, id, 107)
                        .and_then(|m| u32::try_from(m).ok())
                        .or_else(|| world.appraisal.get(id).map(|_| 0));
                    mana_sources.push(ManaSource {
                        id: id.0,
                        name: w.pwd.name.clone(),
                        mana,
                    });
                }
            }
        }
        let pack_casters = caster_order(
            pack_casters,
            unread_casters,
            caster_listed,
            combat_settings.unlisted_casters,
        );
        let arms = pyreal_automation::Arms {
            physical: weapon.is_some() || carried_weapon,
            caster: caster.is_some() || !pack_casters.is_empty(),
        };
        // With nothing seen to fight with, nothing is known and no buff is left out.
        let arms = (arms.physical || arms.caster).then_some(arms);
        buff_items.sort_unstable();
        dispel_items.sort_unstable();
        let vital = |v| view.vital(me, v).unwrap_or_default();
        let mana = vital(pyreal_client_contract::Vital::Mana);
        let kit_rules = match view.era().map(|e| e.era) {
            Some(pyreal_primitives::EraId::Launch | pyreal_primitives::EraId::Infiltration) => {
                KitRules::BEFORE_2014
            }
            _ => KitRules::END_OF_RETAIL,
        };
        let stance = match view.combat_mode() {
            pyreal_client_contract::combat_mode::MELEE => Stance::Melee,
            pyreal_client_contract::combat_mode::MISSILE => Stance::Missile,
            pyreal_client_contract::combat_mode::MAGIC => Stance::Magic,
            _ => Stance::Peace,
        };
        let c = &world.combat;
        let fighting = c.repeat_attacking
            || c.attack_in_progress
            || self.hurt_at.is_some_and(|t| frame.local_time - t < 10.0);
        Some(Character {
            name: view.character_name().unwrap_or_default().to_owned(),
            id: me.0,
            health: vital(pyreal_client_contract::Vital::Health),
            stamina: vital(pyreal_client_contract::Vital::Stamina),
            endurance: crate::reads::int(world, me, ARCHMAGE_ENDURANCE)
                .and_then(|n| u32::try_from(n).ok())
                .unwrap_or(0),
            played: self.played.seconds(
                crate::reads::int(world, me, PLAYED_SECONDS),
                frame.local_time,
            ),
            specialized,
            restoratives,
            kit_rules,
            book,
            skills,
            effects,
            components,
            components_required: world.server_may_need_components(),
            equipped,
            caster,
            weapon,
            off_hand,
            pack_casters,
            stowed,
            mana_sources,
            mana,
            stance,
            fighting,
            busy: world.magic.busy_count > 0,
            animating: frame.body.is_some_and(|b| b.motions_pending),
            cast_lately: self
                .player_cast_at
                .is_some_and(|t| frame.local_time - t < PLAYER_CAST_SECS),
            items_ready: world.ready_for_inventory_request().is_ok(),
            arms,
            buff_items,
            ration_items,
            dispel_items,
            in_fellowship: view.fellowship().is_some(),
            reads_tell_casts: self.reads_tell_casts,
        })
    }
}

/// A caster in the pack: where it stands on the weapons list (`usize::MAX` off it), whether it has
/// a wield requirement, and its id; and whether it is on the list.
type PackCaster = ((std::cmp::Reverse<u32>, usize, bool, u32), bool);

/// Int property 125, the seconds a character has played, as the server said at login.
const PLAYED_SECONDS: u32 = 125;

/// The played seconds the server last said, and when.
#[derive(Debug, Default)]
struct Played(std::cell::Cell<Option<(i64, f64)>>);

impl Played {
    /// The played seconds at `now`: `said`, run on since it was first heard.
    fn seconds(&self, said: Option<i64>, now: f64) -> Option<u64> {
        let said = said.filter(|s| *s > 0)?;
        let at = match self.0.get() {
            Some((s, at)) if s == said && now >= at => at,
            _ => {
                self.0.set(Some((said, now)));
                now
            }
        };
        u64::try_from(said + pyreal_primitives::num::to_i64_f64(now - at)).ok()
    }
}

/// The `[kept.item_buffs]` table: each buff on a worn item as its item, spell and end.
fn kept_casts_of(t: &toml::Table) -> Vec<pyreal_automation::KeptCast> {
    let casts = t.get("casts").and_then(toml::Value::as_array);
    casts
        .into_iter()
        .flatten()
        .filter_map(|c| {
            let n = |i: usize| c.as_array()?.get(i)?.as_integer();
            Some(pyreal_automation::KeptCast {
                item: u32::try_from(n(0)?).ok()?,
                spell: u32::try_from(n(1)?).ok()?,
                until: u64::try_from(n(2)?).ok()?,
            })
        })
        .collect()
}

fn kept_casts_table(casts: &[pyreal_automation::KeptCast]) -> toml::Table {
    let row = |k: &pyreal_automation::KeptCast| {
        let until = i64::try_from(k.until).unwrap_or(i64::MAX);
        toml::Value::from(vec![i64::from(k.item), i64::from(k.spell), until])
    };
    let mut t = toml::Table::new();
    t.insert(
        "casts".into(),
        casts.iter().map(row).collect::<Vec<_>>().into(),
    );
    t
}

/// Int property 238, the ranks of Archmage's Endurance.
const ARCHMAGE_ENDURANCE: u32 = 238;

/// Float property 29, a weapon's or caster's melee defense multiplier (1.15 for +15%).
const WEAPON_DEFENSE: u32 = 29;

/// A melee defense multiplier's bonus in tenths of a percent: 1.15 is 150, and 1.0 or less none.
fn defense_tenths(d: f64) -> u32 {
    if !d.is_finite() || d <= 1.0 {
        return 0;
    }
    u32::try_from(pyreal_primitives::num::to_i64_f64(
        ((d - 1.0) * 1000.0).round(),
    ))
    .unwrap_or(0)
}

/// The pack's casters in the order they are held to cast, as RynthAi's FindWand: the listed ones
/// in the list's order, then the plain before those with a requirement, the read before the
/// unread. Casters not on the list only when the list names none (`listed`, a caster on it
/// carried) and `unlisted` lets them.
fn caster_order(
    mut read: Vec<PackCaster>,
    mut unread: Vec<PackCaster>,
    listed: bool,
    unlisted: bool,
) -> Vec<u32> {
    read.sort_unstable();
    unread.sort_unstable();
    read.into_iter()
        .chain(unread)
        .filter(|(_, on_list)| *on_list || (!listed && unlisted))
        .map(|((_, _, _, id), _)| id)
        .collect()
}

/// Int property 158, the first of an item's wield requirements; none or 0 for an item anyone wields.
const WIELD_REQUIREMENT: u32 = 158;

/// Whether the character meets an item's wield requirements; `None` before its appraisal.
fn may_wield(p: Option<&pyreal_client_contract::AppraisalView>) -> Option<bool> {
    p.map(|p| !pyreal_presentation::equip::unmet(p).cannot_equip())
}

/// A healing kit, potion or food in the pack, with what its appraisal says it restores; before the
/// appraisal is read, what its name says.
fn restorative_of(
    world: &pyreal_client_model::World,
    id: ObjectId,
    w: &pyreal_client_model::weenie::Weenie,
) -> Option<Restorative> {
    use pyreal_rules::weenie::bitfield;
    let bits = w.pwd.bitfield;
    let name = w.pwd.name.clone();
    let lower = name.to_lowercase();
    let kind = if bits & bitfield::HEALER != 0 {
        RestorativeKind::Kit
    } else if w.inq_type() & item_type::FOOD != 0 || bits & bitfield::FOOD != 0 {
        if ["potion", "elixir", "draught", "tonic"]
            .iter()
            .any(|p| lower.contains(p))
        {
            RestorativeKind::Potion
        } else {
            RestorativeKind::Food
        }
    } else {
        return None;
    };
    let read = world.appraisal.get(id).is_some();
    let named = if lower.contains("mana") {
        Some(Vital::Mana)
    } else if lower.contains("stamina") {
        Some(Vital::Stamina)
    } else if kind == RestorativeKind::Kit || lower.contains("health") || lower.contains("healing")
    {
        Some(Vital::Health)
    } else {
        None
    };
    let vital = crate::reads::int(world, id, 0x59)
        .and_then(Vital::of_booster)
        .or(named);
    let boost = crate::reads::int(world, id, 0x5A).and_then(|v| u32::try_from(v).ok());
    // The restoration bonus is a fraction: 1.5 is 150 percent.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let restoration = crate::reads::float(world, id, 0x64)
        .filter(|f| f.is_finite() && *f > 0.0)
        .map(|f| (f * 100.0).round() as u32);
    Some(Restorative {
        id: id.0,
        name,
        kind,
        vital,
        boost,
        restoration,
        count: w.pwd.stack_size.map_or(1, u32::from),
        read,
        one_click: kind == RestorativeKind::Kit && one_click(w.pwd.useability),
    })
}

/// Whether an item's useability (int 16) names a use and no target, as a one-click kit's does.
fn one_click(useability: Option<u32>) -> bool {
    useability
        .is_some_and(|u| u != 0 && u & pyreal_client_model::weenie::item_useable::TARGET_MASK == 0)
}

/// A worn item's mana and the most it holds, as last appraised.
fn mana_of(world: &pyreal_client_model::World, id: ObjectId) -> Option<(u32, u32)> {
    let cur = crate::reads::int(world, id, 107)?;
    let most = crate::reads::int(world, id, 108).unwrap_or(0);
    Some((
        u32::try_from(cur.max(0)).ok()?,
        u32::try_from(most.max(0)).ok()?,
    ))
}

/// The host's action for one of the engine's commands.
fn plan_of(cmd: Command, frame: &HookFrame<'_>) -> Result<crate::actions::Plan, String> {
    let (name, args) = match cmd {
        Command::Cast { spell, target } => {
            let mut a = Value::map().with("spell", spell);
            if let Some(t) = target {
                a = a.with("target", t);
            }
            ("magic.cast", a)
        }
        Command::Use(id) => ("act.use", Value::map().with("id", id)),
        Command::UseOn { item, target } => (
            "act.use_on",
            Value::map().with("item", item).with("target", target),
        ),
        Command::Confirm { question, yes } => (
            "act.confirm",
            Value::map().with("question", question).with("yes", yes),
        ),
        Command::Appraise(id) => ("act.appraise", Value::map().with("id", id)),
        Command::AppraiseAll(ids) => return Ok(crate::actions::appraise_all(&ids)),
        Command::Wield(id) => ("items.wield", Value::map().with("id", id)),
        Command::WieldOff(id) => return Ok(crate::actions::wield_off_hand(ObjectId(id))),
        Command::Wear { item, slots } => {
            return Ok(crate::actions::wear(ObjectId(item), slots, frame));
        }
        Command::MoveTo { .. } | Command::Follow { .. } => {
            return Err("a movement goes to the host's navigation".into())
        }
        Command::Fight(fight) => (
            "combat.set_mode",
            Value::map()
                .with("mode", if fight { "combat" } else { "peace" })
                .with("purpose", "buff"),
        ),
        Command::Ready => ("combat.set_mode", Value::map().with("mode", "combat")),
        Command::CancelAttack => return Ok(crate::actions::cancel_attack()),
        Command::Attack {
            target,
            height,
            power,
        } => (
            "combat.attack",
            Value::map()
                .with("target", target)
                .with("height", height.key())
                .with("power", f64::from(power.clamp(0.0, 1.0))),
        ),
        Command::Take { item, container } => {
            let Some(into) = frame
                .world
                .put_away_target(ObjectId(item), ObjectId(container))
            else {
                return Err("No free pack space is available.".into());
            };
            (
                "items.move",
                Value::map().with("id", item).with("container", into.0),
            )
        }
        Command::Join { item, target } => (
            "items.merge",
            Value::map().with("id", item).with("target", target),
        ),
        Command::JoinSome {
            item,
            target,
            count,
        } => (
            "items.merge",
            Value::map()
                .with("id", item)
                .with("target", target)
                .with("count", count),
        ),
        Command::Salvage(items) => ("items.salvage", Value::map().with("ids", ids(&items))),
        Command::OpenSalvagePanel => ("items.open_salvage", Value::map()),
        Command::SalvageInPanel(items) => (
            "items.salvage",
            Value::map().with("ids", ids(&items)).with("panel", true),
        ),
        Command::Sell(items) => ("vendor.sell", Value::map().with("ids", ids(&items))),
        Command::Buy(rows) => (
            "vendor.buy",
            Value::map().with(
                "items",
                Value::from(
                    rows.iter()
                        .map(|(id, n)| Value::map().with("id", *id).with("count", *n))
                        .collect::<Vec<_>>(),
                ),
            ),
        ),
        Command::CloseContainer(id) => ("act.close_container", Value::map().with("id", id)),
        Command::CloseShop => ("vendor.close", Value::map()),
        Command::Split { item, count } => (
            "items.split",
            Value::map().with("id", item).with("count", count),
        ),
        Command::TradeOpen(id) => ("trade.open", Value::map().with("id", id)),
        Command::TradeAdd(id) => ("trade.add", Value::map().with("id", id)),
        Command::TradeAccept => ("trade.accept", Value::map()),
        Command::TradeReset => ("trade.reset", Value::map()),
        Command::TradeClose => ("trade.close", Value::map()),
        Command::Tidy
        | Command::WalkTo { .. }
        | Command::WalkBack(_)
        | Command::Journey(_)
        | Command::Walk { .. }
        | Command::Leg(_)
        | Command::BotLine(_)
        | Command::Jump { .. }
        | Command::TapJump
        | Command::Sidestep { .. }
        | Command::Face(_)
        | Command::Stop
        | Command::UseNamed { .. }
        | Command::UseCarried(_)
        | Command::WalkThrough(_) => {
            return Err("not an action of the host's queue".into());
        }
    };
    crate::actions::plan(name, &args, frame).map_err(|e| e.to_string())
}

/// A list of object ids as the host's actions take it.
fn ids(items: &[u32]) -> Value {
    Value::from(items.iter().map(|i| Value::from(*i)).collect::<Vec<_>>())
}

/// A Chat Messages line as the metas hear it, as automation's lines print.
#[must_use]
pub fn line_of_for_metas(text: &str) -> pyreal_client_contract::chat::interface::ChatMessage {
    line_of(text)
}

/// A line in chat from automation, sent to no one.
fn line_of(text: &str) -> pyreal_client_contract::chat::interface::ChatMessage {
    pyreal_client_contract::chat::interface::ChatMessage {
        feedback: pyreal_client_contract::feedback::Feedback::LOCAL,
        ty: crate::observe::chat_type("system").unwrap_or(5),
        body: text.to_owned(),
        prefix: None,
        window: 0,
        spell_words: false,
    }
}

/// Whether a route's chat line is a bot's command (`/ra`, `/vt`, `/mt`, `/ub`), which the client
/// carries out itself.
fn bot_line(line: &str) -> bool {
    let line = line.trim_start();
    line.starts_with(['/', '@'])
        && line
            .split_whitespace()
            .next()
            .map(|w| w.trim_start_matches(['/', '@']).to_lowercase())
            .is_some_and(|verb| crate::botwords::BOT_VERBS.contains(&verb.as_str()))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use pyreal_assets::tables::SpellBase;
    use pyreal_automation::{Clock, FakeClock, Log, Method, Vital, VitalEffect, Vitals, WallTime};
    use pyreal_plugin_api::{BotFeature, Value};

    use super::{
        follow_settings, heal_settings, may_wield, one_click, vital_spell_of, Native, NATIVE, WHERE,
    };
    use crate::peers::PeerMessage;

    #[test]
    fn a_kit_whose_use_names_no_target_is_one_click() {
        // A retail kit is used from the pack on oneself or another.
        assert!(!one_click(Some(0x000A_0008)));
        assert!(one_click(Some(0x0000_0008)));
        assert!(!one_click(Some(0)));
        assert!(!one_click(None));
    }

    fn native() -> Native {
        let clock: Arc<dyn Clock> = Arc::new(FakeClock::new(WallTime {
            unix_ms: 1_796_040_000_000,
            utc_offset_secs: 0,
        }));
        Native::with(clock, Log::in_memory(), "Alba", None)
    }

    #[test]
    fn a_pause_automation_made_itself_goes_on_when_the_settings_are_read_again() {
        use pyreal_automation::Phase;
        let (mut old, mut n) = (native(), native());
        old.engine
            .set_feature(&mut old.world, BotFeature::Vitals, true)
            .expect("on");
        old.engine.pause_because(&mut old.world, "Low on health.");
        n.go_on_from(&mut old);
        for a in std::mem::take(&mut n.asks) {
            n.carry_ask(a);
        }
        assert_eq!(n.engine.phase(), Phase::Paused { until: None });
        assert!(!n.kept.paused, "not the player's pause");
    }

    #[test]
    fn a_pause_rynthsuite_off_ended_is_not_kept_for_the_next_login() {
        let mut n = native();
        n.carry_ask(super::Ask::Pause);
        assert!(n.kept.paused);
        n.set_allowed(false);
        n.set_allowed(true);
        assert_eq!(n.engine.phase(), pyreal_automation::Phase::Off);
        assert!(!n.kept.paused);
    }

    #[test]
    fn a_recall_after_a_stop_is_called_off_by_stop_all_the_panic_key_and_rynthsuite_off() {
        use super::{end_rules, recall};
        let stops: [fn(&mut Native); 3] = [
            |n| n.carry_ask(super::Ask::StopAll),
            |n| n.carry_ask(super::Ask::Panic),
            |n| n.set_allowed(false),
        ];
        for (i, stop) in stops.into_iter().enumerate() {
            let mut n = native();
            let seen = recall::Seen {
                now: 1.0,
                deaths: 0,
                alive: true,
                portal: false,
                landblock: Some(0xA9B4),
                running: false,
            };
            n.recall_after = end_rules::Recall::new(end_rules::Home::Lifestone, &seen);
            assert!(n.recall_after.is_some());
            stop(&mut n);
            assert!(n.recall_after.is_none(), "stop {i}");
        }
    }

    /// A profile's settings are the shop's, its switch and a sale under way stay.
    #[test]
    fn an_open_trade_shop_stays_open_when_the_settings_are_read_again() {
        let words = |s: &str| s.split(' ').map(str::to_owned).collect::<Vec<_>>();
        let (mut old, mut n) = (native(), native());
        old.trade_shop.settings.enabled = true;
        assert!(old.trade_shop_word(&words("add 100 Alpha"), true).is_ok());
        n.go_on_from(&mut old);
        let shop = n.trade_shop_facts();
        assert!(shop.on && shop.listings.is_empty(), "{shop:?}");
    }

    /// The meta starts again with the settings and turns its own on; the player's stay theirs.
    #[test]
    fn what_a_meta_turned_on_is_not_the_players_after_the_settings_are_read_again() {
        let mut old = native();
        old.engine
            .set_feature(&mut old.world, BotFeature::Vitals, true)
            .expect("on");
        old.engine
            .set_meta(&mut old.world, "Hunt", true)
            .expect("on");
        old.engine
            .meta_option(&mut old.world, BotFeature::Loot, true)
            .expect("on");
        let mut n = native();
        n.go_on_from(&mut old);
        assert_eq!(n.asks, [super::Ask::Switch(BotFeature::Vitals, true)]);
    }

    #[test]
    fn salvage_by_command_waits_for_auto_loot() {
        let mut n = native();
        assert_eq!(
            n.run_bot_line("/ub autosalvage force"),
            "Switch Auto-Loot on first. It does the salvaging."
        );
        assert!(n
            .run_bot_line("/ra salvstate")
            .starts_with("Salvage is idle."));
        // Both switches start off, and the command sets only the one for the main pack.
        let s = n.rynth_loot_choice();
        assert!(!s.salvage_carried && !s.salvage_main_only);
        n.run_bot_line("/ub opt set AutoSalvage.OnlyFromMainPack true");
        assert!(n.rynth_loot_choice().salvage_main_only);
        // A meta's CombineSalvage reaches the Rynth looter's own switch.
        n.meta_setting("CombineSalvage", "false").expect("taken");
    }

    /// A meta's VTank loot options reach the looter's own settings.
    #[test]
    fn a_metas_vtank_loot_options_set_the_looter() {
        let mut n = native();
        assert_eq!(
            n.meta_setting("LootAllCorpses", "true").as_deref(),
            Ok("Auto-Loot's rynth_loot_from is all corpses.")
        );
        // All corpses holds while it is on, whatever the fellowship switch says.
        assert_eq!(
            n.meta_setting("LootFellowCorpses", "true").as_deref(),
            Ok("Auto-Loot's rynth_loot_from is all corpses.")
        );
        assert_eq!(
            n.meta_setting("LootAllCorpses", "false").as_deref(),
            Ok("Auto-Loot's rynth_loot_from is fellowship.")
        );
        assert_eq!(
            n.meta_setting("LootFellowCorpses", "false").as_deref(),
            Ok("Auto-Loot's rynth_loot_from is my kills.")
        );
        assert!(n.meta_setting("LootPriorityBoost", "true").is_ok());
        assert!(n.meta_setting("ReadUnknownScrolls", "false").is_ok());
        assert!(n.meta_setting("CorpseApproachRange-Max", "10").is_ok());
    }

    /// A `/mt drop` sent as the runner stops doesn't drop the item minutes later.
    #[test]
    fn a_world_word_is_refused_and_not_kept_while_the_meta_runner_is_stopped() {
        let mut n = native();
        let word = || crate::botwords::Word::MetaLine("/mt drop Sword".to_owned());
        let kept = |n: &mut Native| {
            let polled = n.metas_poll();
            let asks = polled.get("asks").as_list().unwrap_or_default().to_vec();
            asks.iter()
                .filter(|a| a.get("kind").as_str() == Some("line"))
                .count()
        };
        assert!(n.answer_word("mt", word(), false).is_ok());
        n.metas_runner_stopped("over its time budget");
        let why = n.answer_word("mt", word(), false).unwrap_err();
        assert!(why.starts_with("/mt drop Sword could not run:"), "{why}");
        assert_eq!(kept(&mut n), 0, "neither runs once it is back");
        assert!(n.answer_word("mt", word(), false).is_ok());
        assert_eq!(kept(&mut n), 1);
    }

    /// `/ra navlootprio` turns both boosts on unless both are on already, as RynthAi's.
    #[test]
    fn the_boost_words_set_or_turn_over_the_boosts() {
        let mut n = native();
        let mut say = |line: &str| {
            let words: Vec<String> = line.split(' ').map(str::to_owned).collect();
            let word = crate::botwords::read("ra", &words).unwrap();
            n.answer_word("ra", word, false).unwrap()
        };
        let both = |on| format!("Boost Nav Priority is {on}. Boost Loot Priority is {on}.");
        assert_eq!(say("navprio on"), "Boost Nav Priority is on.");
        assert_eq!(say("navlootprio"), both("on"));
        assert_eq!(say("navlootprio"), both("off"));
        assert_eq!(say("lootprio"), "Boost Loot Priority is on.");
        assert_eq!(say("lootprio off"), "Boost Loot Priority is off.");
    }

    /// The player's changed row is kept, and not what a meta's options set beside it.
    #[test]
    fn a_changed_combat_row_keeps_none_of_what_a_meta_set() {
        let mut n = native();
        let kept = |n: &Native, key: &str| n.doc().section("auto_combat").get(key).cloned();
        n.set_knob("combat.tries", "5").expect("taken");
        let (range, summons) = (kept(&n, "range"), kept(&n, "summons"));
        assert!(range.is_some() && summons.is_some());
        n.meta_setting("AttackDistance", "0.2").expect("taken");
        n.meta_setting("SummonPets", "true").expect("taken");
        n.meta_setting("PetElement", "fire").expect("taken");
        n.set_knob("combat.tries", "7").expect("taken");
        assert_eq!(kept(&n, "tries"), Some(7.into()));
        assert_eq!(kept(&n, "range"), range);
        assert_eq!(kept(&n, "summons"), summons);
        let s = n.combat.settings();
        assert!(s.summon && s.pet_element.is_some(), "in force");
        // The player's own range is kept from then on.
        n.set_combat_range(super::RangeChange::Monster(33.0));
        n.set_knob("combat.tries", "8").expect("taken");
        assert_eq!(kept(&n, "range"), Some(33.0.into()));
        assert_eq!(kept(&n, "summons"), summons);
    }

    /// A meta's ApproachDistance, CastDispelSelf and UseDispelItems are Pyreal's own now.
    #[test]
    fn a_metas_approach_distance_and_dispels_set_combat_and_auto_heal() {
        let mut n = native();
        assert_eq!(
            n.meta_setting("ApproachDistance", "7").as_deref(),
            Ok("Auto-Combat's approach range is 7 meters.")
        );
        assert!((n.combat.settings().approach - 7.0).abs() < f32::EPSILON);
        assert_eq!(
            n.meta_setting("DebuffsOnly", "true").as_deref(),
            Ok("Debuffs Only is on.")
        );
        assert!(n.combat.settings().debuffs_only && !n.combat.settings().vulned_first);
        assert_eq!(
            n.meta_setting("VulnedFirst", "1").as_deref(),
            Ok("Vulned Monsters First is on.")
        );
        assert!(n.combat.settings().vulned_first);
        assert!(n.meta_setting("CastDispelSelf", "true").is_ok());
        assert!(n.meta_setting("UseDispelItems", "true").is_ok());
        let heal = &n.in_force.heal;
        assert!(heal.cast_dispel_self && heal.use_dispel_items);
    }

    /// The engine's world takes only a tell to a plain name for a chat line: no other command,
    /// no second line.
    #[test]
    fn the_engine_speaks_only_by_tell_to_a_player() {
        use pyreal_automation::{Action, World};
        let mut n = native();
        let line = |t: &str| Action::<super::Command>::say(t, "test");
        assert!(n
            .world
            .send(&line("/t Alba, Done: 3 buffs cast on you."))
            .is_ok());
        for bad in ["/quit", "/t Alba, hi\n/quit", "hello", "/t Bob, ", "/a hi"] {
            assert!(n.world.send(&line(bad)).is_err(), "{bad}");
        }
        assert_eq!(n.world.outbox.len(), 1);
    }

    fn said(from: &str, client: &str, data: &Value) -> PeerMessage {
        PeerMessage {
            from: from.into(),
            client: client.into(),
            plugin: NATIVE.into(),
            channel: WHERE.into(),
            data: data.to_json(),
        }
    }

    fn row(meta: u32, school: u32, bitfield: u32, description: &str) -> SpellBase {
        SpellBase {
            name: "Heal Self VI".into(),
            description: description.into(),
            school,
            icon: 0,
            category: 67,
            bitfield,
            base_mana: 70,
            base_range_constant: 0.0,
            base_range_mod: 0.0,
            power: 250,
            spell_economy_mod: 1.0,
            formula_version: 1,
            component_loss: 0.0,
            meta_spell_type: meta,
            meta_spell_id: 1161,
            duration: None,
            portal_lifetime: None,
            raw_comps: [6, 0, 0, 0, 0, 0, 0, 0],
            comp_key: 0,
            comps: Vec::new(),
            caster_effect: 0,
            target_effect: 0,
            fizzle_effect: 0,
            recovery_interval: 0.0,
            recovery_amount: 0.0,
            display_order: 0,
            non_component_target_type: 0,
            mana_mod: 0,
        }
    }

    /// A gem whose spell takes only harmful spells off is one, never one that takes buffs off, nor
    /// a scroll of the first; a rune is told by its name.
    #[test]
    fn the_packs_dispel_items_are_told_by_their_spell_and_a_scroll_is_none() {
        use super::{dispel_spell_of, is_dispel_item, item_type, ObjectId};
        let harmful = row(
            9,
            2,
            8,
            "Dispels all negative enchantments of level 6 or lower.",
        );
        let all = row(9, 2, 8, "Dispels all enchantments of level 6 or lower.");
        let is = |name: &str, kind: u32, casts: Option<&SpellBase>| {
            let mut w = pyreal_client_model::Weenie::new(ObjectId(1));
            w.pwd.name = name.into();
            w.pwd.obj_type = kind;
            is_dispel_item(&w, casts)
        };
        assert!(is("Cleansing Gem", item_type::GEM, Some(&harmful)));
        assert!(!is("Gem of Unmaking", item_type::GEM, Some(&all)));
        assert!(!is("Blue Gem", item_type::GEM, None));
        let scroll = "Scroll of Nullify All Magic Self";
        assert!(!is(scroll, item_type::WRITABLE, Some(&harmful)));
        assert!(!is("Orb of Cleansing", item_type::CASTER, Some(&harmful)));
        assert!(is("Rune of Dispel", item_type::GEM, None));
        assert!(dispel_spell_of(1, &harmful).is_some() && dispel_spell_of(1, &all).is_none());
    }

    #[test]
    fn follow_toml_sets_every_setting_and_keeps_numbers_in_bounds() {
        let (s, why) = follow_settings(
            "leader = \" Hamar \"\nlead = false\nrange = 50\nreach = 5\nassist = false\n\
             heal_below = 150\nstamina_below = 20\nmana_below = 0\n\
             buffs = [\"Strength Other\"]\nrebuff_minutes = 3\n",
        );
        assert_eq!(why, None);
        assert_eq!(s.leader.as_deref(), Some("Hamar"));
        assert!((s.range - 30.0).abs() < 1e-6, "at most 30 metres");
        let near = follow_settings("range = 0\n").0.range;
        assert!((near - 0.5).abs() < 1e-6, "at least half a metre");
        assert!((s.reach - 10.0).abs() < 1e-6, "at least 10 metres");
        assert!(!s.assist);
        assert_eq!((s.heal_below, s.stamina_below, s.mana_below), (100, 20, 0));
        assert_eq!(s.buffs, ["Strength Other"]);
        assert_eq!(s.rebuff_before, Duration::from_secs(180));
        let (s, why) = follow_settings("lead = \"yes\nbroken");
        assert!(why.is_some_and(|w| w.starts_with("follow.toml could not be read")));
        assert!(!s.lead, "the defaults stand");
    }

    #[test]
    fn another_clients_word_is_read_into_who_is_about() {
        let mut n = native();
        let data = Value::map()
            .with("id", 0x5000_0A01_i64)
            .with("leads", true)
            .with("cell", 0xA9B4_0031_i64)
            .with("x", 10.5)
            .with("y", 20.0)
            .with("z", 0.0)
            .with("h", 100)
            .with("hm", 400)
            .with("s", 300)
            .with("sm", 300)
            .with("m", 50)
            .with("mm", 200)
            .with(
                "buffs",
                Value::List(vec![
                    Value::List(vec![Value::from(1), Value::from(300), Value::from(1200.0)]),
                    Value::List(vec![Value::from(2), Value::from(50), Value::from(-1.0)]),
                ]),
            );
        n.hear(&said("Hamar", "endpoint 1", &data), 1.0, None);
        let h = n.heard.get("hamar").expect("heard");
        assert_eq!(h.id, Some(0x5000_0A01));
        assert!(h.leads);
        let p = h.place.expect("a place");
        assert_eq!(p.cell, 0xA9B4_0031);
        assert!((p.x - 10.5).abs() < 1e-6);
        assert_eq!(
            h.vitals,
            Some(Vitals {
                health: (100, 400),
                stamina: (300, 300),
                mana: (50, 200),
            })
        );
        assert_eq!(h.buffs.len(), 2);
        assert_eq!(h.buffs[0].left, Some(Duration::from_secs(1200)));
        assert_eq!(h.buffs[1].left, None, "one that does not run out");
        // Another channel, or a client with no character yet, is not taken.
        let mut other = said("Bren", "endpoint 2", &data);
        other.channel = "chat".into();
        n.hear(&other, 1.0, None);
        n.hear(&said("", "endpoint 3", &data), 1.0, None);
        assert_eq!(n.heard.len(), 1);
    }

    #[test]
    fn a_world_that_caps_local_clients_is_heard_only_from_that_many() {
        let mut n = native();
        let data = Value::map().with("leads", true);
        n.hear(&said("Hamar", "endpoint 1", &data), 1.0, Some(1));
        n.hear(&said("Bren", "endpoint 2", &data), 1.0, Some(1));
        assert!(n.heard.contains_key("hamar"));
        assert!(!n.heard.contains_key("bren"), "beyond the cap of one");
        // The first one quiet for a minute no longer counts.
        n.hear(&said("Bren", "endpoint 2", &data), 62.0, Some(1));
        assert!(n.heard.contains_key("bren"));
    }

    #[test]
    fn vtank_options_name_the_clients_own_features() {
        use crate::calls::vtank_option;
        assert_eq!(vtank_option("EnableBuffing"), Some(BotFeature::SelfBuff));
        assert_eq!(vtank_option(" enablenav "), Some(BotFeature::CombatRoute));
        assert_eq!(vtank_option("EnableCombat"), Some(BotFeature::Combat));
        assert_eq!(vtank_option("EnableLooting"), Some(BotFeature::Loot));
        assert_eq!(vtank_option("EnableMeta"), None);
    }

    #[test]
    fn only_a_life_magic_boost_or_transfer_on_oneself_that_restores_is_a_heal() {
        let heal = "Restores 51-100 points of the caster's Health.";
        let s = vital_spell_of(1161, &row(3, 2, 0xC, heal)).expect("a heal");
        assert_eq!(
            s.effect,
            VitalEffect::Restore {
                vital: Vital::Health,
                low: 51,
                high: 100
            }
        );
        assert_eq!((s.difficulty, s.mana, s.level), (250, 70, 6));
        let mv = "Drains one-half of the caster's Stamina and gives 150% of that to his/her Mana.";
        assert!(vital_spell_of(1681, &row(4, 2, 0xE, mv)).is_some());
        // An enchantment, another school, one cast on another, one that harms: none.
        assert!(vital_spell_of(1, &row(1, 2, 0xC, heal)).is_none());
        assert!(vital_spell_of(1, &row(3, 4, 0xC, heal)).is_none());
        assert!(vital_spell_of(1, &row(3, 2, 0x4, heal)).is_none());
        let harm = "Drains 31-60 points of the caster's Health.";
        assert!(vital_spell_of(1171, &row(3, 2, 0x1B, harm)).is_none());
    }

    #[test]
    fn auto_heal_toml_sets_the_lines_the_order_and_the_chance() {
        let (s, why) = heal_settings(
            "health_below = 70\nstamina_below = 20\nmana_below = 35\nmethods = [\"potions\", \"kits\", \"nonsense\"]\nmin_chance = 80\nskill_margin = 10\n",
        );
        assert!(why.is_none());
        assert_eq!(
            (s.health_below, s.stamina_below, s.mana_below),
            (70, 20, Some(35))
        );
        assert_eq!(s.order, Some(vec![Method::Potions, Method::Kits]));
        assert_eq!((s.min_chance, s.skill_margin), (80, 10));
        // A file from before the top-off and emergency lines keeps their defaults.
        let d = pyreal_automation::HealSettings::default();
        assert_eq!(
            (
                s.health_idle_below,
                s.health_emergency_below,
                s.swap_to_caster
            ),
            (
                d.health_idle_below,
                d.health_emergency_below,
                d.swap_to_caster
            )
        );
        // Out of range is clamped; nothing given keeps the defaults.
        let (s, _) = heal_settings("health_below = 500\n");
        assert_eq!(s.health_below, 100);
        let (s, why) = heal_settings("");
        assert!(why.is_none());
        assert_eq!(s, pyreal_automation::HealSettings::default());
        let (s, why) = heal_settings("health_below = ");
        assert!(why
            .expect("why")
            .starts_with("auto-heal.toml could not be read"));
        assert_eq!(s, pyreal_automation::HealSettings::default());
    }

    #[test]
    fn a_caster_whose_wield_requirements_are_unmet_is_never_held() {
        use pyreal_client_contract::{AppraisalView, WieldRequirementView, WielderView};
        let at_level = |level: i32| AppraisalView {
            wield_requirements: vec![WieldRequirementView {
                requirement: 7,
                difficulty: 100,
                ..WieldRequirementView::default()
            }],
            wielder: Some(WielderView {
                level,
                ..WielderView::default()
            }),
            ..AppraisalView::default()
        };
        assert_eq!(may_wield(Some(&at_level(50))), Some(false));
        assert_eq!(may_wield(Some(&at_level(100))), Some(true));
        assert_eq!(may_wield(Some(&AppraisalView::default())), Some(true));
        assert_eq!(may_wield(None), None, "not appraised yet");
    }

    /// A file from before Heal Others had its switch heals others by its lines alone, and goes on
    /// doing so.
    #[test]
    fn item_buffs_are_kept_by_the_characters_played_time() {
        let casts = vec![pyreal_automation::KeptCast {
            item: 0x8000_0001,
            spell: 4407,
            until: 90_000,
        }];
        let t = super::kept_casts_table(&casts);
        let text = toml::to_string(&t).expect("text");
        assert_eq!(super::kept_casts_of(&text.parse().expect("table")), casts);
        assert!(super::kept_casts_of(&toml::Table::new()).is_empty());
        // The server says the time once, at login: it runs on by the clock.
        let p = super::Played::default();
        assert_eq!(p.seconds(None, 5.0), None);
        assert_eq!(p.seconds(Some(600), 10.0), Some(600));
        assert_eq!(p.seconds(Some(600), 70.0), Some(660));
        assert_eq!(p.seconds(Some(700), 80.0), Some(700));
    }

    #[test]
    fn heal_others_starts_off_and_stays_on_where_a_line_was_set_before_its_switch() {
        for (text, on) in [
            ("", false),
            ("health_others_below = 0\n", false),
            ("health_others_below = 40\n", true),
            ("mana_others_below = 20\n", true),
            ("heal_others = false\nhealth_others_below = 40\n", false),
            ("heal_others = true\n", true),
        ] {
            assert_eq!(heal_settings(text).0.heal_others, on, "{text:?}");
        }
        // A line from before the switch leaves the others off; with the switch they start as
        // RynthAi's.
        let lines = |text: &str| {
            let s = heal_settings(text).0;
            (
                s.health_others_below,
                s.stamina_others_below,
                s.mana_others_below,
            )
        };
        assert_eq!(lines("health_others_below = 40\n"), (40, 0, 0));
        assert_eq!(lines("heal_others = true\n"), (50, 10, 10));
        assert_eq!(
            lines("heal_others = true\nmana_others_below = 0\n"),
            (50, 10, 0)
        );
    }

    #[test]
    fn auto_heal_toml_sets_the_top_off_emergency_and_stamina_lines() {
        let (s, why) = heal_settings(
            "health_idle_below = 90\nstamina_idle_below = 80\nmana_idle_below = 70\n\
             health_emergency_below = 25\nstamina_emergency_below = 10\nmana_emergency_below = 5\n\
             stamina_to_health_below = 0\nstamina_to_health_stamina = 40\nrestam_to = 300\n\
             swap_to_caster = false\nfailsafe = true\nfailsafe_recall = true\n",
        );
        assert!(why.is_none());
        assert_eq!(
            (s.health_idle_below, s.stamina_idle_below, s.mana_idle_below),
            (90, 80, 70)
        );
        assert_eq!(
            (
                s.health_emergency_below,
                s.stamina_emergency_below,
                s.mana_emergency_below
            ),
            (25, 10, 5)
        );
        assert_eq!(
            (
                s.stamina_to_health_below,
                s.stamina_to_health_stamina,
                s.restam_to
            ),
            (0, 40, 100)
        );
        assert!(!s.swap_to_caster);
        assert!(s.failsafe && s.failsafe_recall);
        let d = pyreal_automation::HealSettings::default();
        assert!(
            d.failsafe && !d.failsafe_recall,
            "the jump on, the recall off"
        );
    }

    #[test]
    fn the_client_world_says_a_refusal_code_as_the_game_does_and_has_no_recall() {
        use pyreal_automation::World;
        let w = super::ClientWorld::new();
        assert_eq!(
            w.refusal_words(0x0402).as_deref(),
            Some("Your spell fizzled.")
        );
        assert_eq!(w.refusal_words(0xFFFF), None);
        assert!(!w.can_recall());
    }

    #[test]
    fn the_watchdogs_recall_is_the_one_chosen_for_after_a_death() {
        use pyreal_automation::World;
        let mut w = super::ClientWorld::new();
        assert!(!w.recall(), "none chosen");
        assert!(!w.recall_asked);
        w.recall_way = super::recall::Way::Spell(48);
        assert!(w.can_recall());
        assert!(w.recall());
        assert!(w.recall_asked);
    }

    /// A route's chat line is a bot's command only when its verb is one; anything else goes
    /// where a typed line goes (RynthAi's `ChatSubmit`).
    #[test]
    fn a_route_line_is_a_bots_command_only_by_its_verb() {
        assert!(super::bot_line("/vt nav load Mine"));
        assert!(super::bot_line("  @RA start"));
        assert!(super::bot_line("/ub"));
        assert!(!super::bot_line("/tell Bob hi"));
        assert!(!super::bot_line("/vtank"));
        assert!(!super::bot_line("Hello there"));
        assert!(!super::bot_line("vt nav load Mine"));
    }

    #[test]
    fn listed_casters_are_held_in_the_lists_order_and_unlisted_ones_only_with_none_listed() {
        let off = usize::MAX;
        let none = std::cmp::Reverse(0);
        // Two unlisted casters, one with a wield requirement, and one read late.
        let read = vec![
            ((none, off, true, 3), false),
            ((none, off, false, 4), false),
        ];
        let unread = vec![((none, off, false, 2), false)];
        assert_eq!(
            super::caster_order(read.clone(), unread.clone(), false, true),
            [4, 3, 2]
        );
        assert!(super::caster_order(read.clone(), unread.clone(), false, false).is_empty());
        // A caster on the list: it alone, the second listed before the third.
        let mut with = read.clone();
        with.push(((none, 2, true, 9), true));
        with.push(((none, 1, true, 8), true));
        assert_eq!(
            super::caster_order(with, unread.clone(), true, true),
            [8, 9]
        );
        // One listed in hand turns the unlisted ones off too.
        assert!(super::caster_order(read, unread, true, true).is_empty());
    }

    #[test]
    fn with_the_best_melee_defense_wand_the_most_defense_goes_first_to_a_tenth_of_a_percent() {
        use std::cmp::Reverse;
        assert_eq!(super::defense_tenths(1.15), 150);
        assert_eq!(super::defense_tenths(1.0), 0);
        assert_eq!(super::defense_tenths(0.9), 0);
        assert_eq!(super::defense_tenths(f64::NAN), 0);
        // The second listed has more defense, so it goes first; a tie keeps the list's order.
        let listed = vec![
            ((Reverse(100), 1, false, 7), true),
            ((Reverse(150), 2, false, 8), true),
            ((Reverse(100), 3, false, 9), true),
        ];
        assert_eq!(
            super::caster_order(listed, Vec::new(), true, true),
            [8, 7, 9]
        );
    }
}
