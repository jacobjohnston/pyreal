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
//! Buff Others hears the tells in each frame's chat and sees the players in sight
//! ([`buff_others`](mod@buff_others)); its replies go out as tell lines within the chat limits, and its post and
//! switch are kept per character between logins.
//!
//! Every other switch, the rows' toggles and the pause are kept per character too ([`kept`]):
//! asked again through the gate at the next login, all off after Stop All or Panic, and paused
//! after the watchdog's stop.
//!
//! The Shop ([`shop`](mod@shop)) hears the same tells, reads the pack and the trade window, keeps its
//! prices and ledger per character, and hides the compact lines of a shop window between two
//! Pyreal clients; the buyer's side of that window runs here too.

pub mod away;
pub mod buff_others;
pub mod claude;
pub mod combat;
pub mod files;
pub mod hunt;
pub mod inventory;
pub mod kept;
pub mod metas;
pub mod recall;
pub mod shop;
pub mod spend;
pub mod weakness;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use pyreal_assets::tables::{SpellBase, SpellTable};
use pyreal_automation::{
    follow_and_assist, Action, ActionId, Aim, AutoBuff, AutoHeal, AutoLoot, AutoSell, Automation,
    Body, BuffSettings, Catalogue, Character, Clock, Command, Effect, FamilyKey, FollowSettings,
    HealSettings, InputKind, Item, KitRules, Log, ManaSource, Mark, Mate, MateBuff, Method,
    Observation, Party, Place, Restorative, RestorativeKind, School, Settings, Signal, Skill,
    Spell, Spellbook, Stance, Status, Vital, VitalEffect, VitalSpell, Vitals, World,
};
use pyreal_client_runtime::frame_hook::HookFrame;
use pyreal_plugin_api::{BotFeature, PolicyOrigin, Value, WorldPolicy};
use pyreal_primitives::{CellId, Frame, ObjectId, Position, Quat, Vec3};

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
    /// Pause for this many seconds; it resumes by itself.
    PauseFor(u32),
    Resume,
    /// End the player's hold now (the Automation tab's Go).
    HandBack,
    StopAll,
    Panic,
    Switch(BotFeature, bool),
    /// A toggle on a feature's row pressed in or out, by its place on the row.
    Toggle(BotFeature, u8, bool),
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
    /// The halt stops the engine's action in flight for another: its attack is aborted too.
    pub(crate) cancelled: bool,
    pub(crate) peace: bool,
    pub(crate) told: Vec<String>,
    pub(crate) log_out: bool,
    /// Requests for Claude this tick, for the courier.
    pub(crate) claude_out: Vec<pyreal_automation::ai::Outgoing>,
    /// A courier is installed, so requests can go.
    reaches_claude: bool,
    /// The watchdog asked to get unstuck, or to go back to a place.
    pub(crate) unstick: bool,
    pub(crate) go_to: Option<Place>,
    /// How the character recalls, when it was chosen, and the watchdog asked for it.
    pub(crate) recall_way: recall::Way,
    pub(crate) recall_asked: bool,
}

/// A number no engine's settings had before.
fn next_serial() -> u64 {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// A change to Auto-Loot's settings from its row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LootChange {
    /// The loot profile, a file in `loot/`; `None` loots by the Keep marks only.
    Profile(Option<String>),
    Fellows(bool),
    Chests(bool),
    Salvage(bool),
    CombineBags(bool),
    Tidy(bool),
    /// Keep scrolls of unknown spells the character can't learn yet.
    KeepUnlearned(bool),
    /// Loot the level VIII components unknown spells need.
    ViiiComponents(bool),
    /// Corpses and chests within this many metres.
    Range(u32),
}

/// A change to Auto-Sell's settings from its row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SellChange {
    Junk(bool),
    /// Sell what the loot profile says to sell.
    Profile(bool),
    /// Go when this many slots or fewer are free.
    FreeSlots(u32),
    /// Carry `count` of the ware `name`; 0 takes it off the restock list.
    Restock {
        name: String,
        count: u32,
    },
}

/// Buff Others' share of the host: what is kept per character, the settings asked from the
/// window, and its tell lines.
#[derive(Debug, Default)]
struct BuffHost {
    kept: buff_others::Kept,
    /// What the file holds now.
    written: buff_others::Kept,
    /// It is kept in the character's file, there being a settings folder.
    keeps: bool,
    /// A vendor is set, so the pack is read for restocking.
    restocks: bool,
    /// Settings asked from the window, for the next tick.
    options: Vec<(BotFeature, String, String)>,
    /// The chat limit the engine's lines keep to, as a plugin's do.
    pace: Option<pyreal_plugin_api::pace::Pace>,
}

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
            peace: false,
            told: Vec::new(),
            log_out: false,
            claude_out: Vec::new(),
            reaches_claude: false,
            unstick: false,
            go_to: None,
            recall_way: recall::Way::Off,
            recall_asked: false,
        }
    }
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
        self.obs.tells.clear();
        self.obs.hazard_hits.clear();
        self.obs.kit_results.clear();
        self.obs.claude.clear();
        self.obs.journeys.clear();
        o
    }

    fn send(&mut self, action: &Action<Command>) -> Result<ActionId, String> {
        if let Body::Line(l) = &action.body {
            // Buff Others and the Shop speak by tell; only the Shop's advert says a line aloud.
            if !buff_others::tell_line_ok(l) && !shop::say_line_ok(l) {
                return Err("only a tell to a player or the shop's advert goes out".into());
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

    fn peace(&mut self) {
        self.peace = true;
    }

    fn unstick(&mut self) {
        self.unstick = true;
    }

    fn go_to(&mut self, place: &Place) {
        self.go_to = Some(*place);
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

    fn ask_claude(&mut self, request: &pyreal_automation::ai::Outgoing) -> Result<(), String> {
        if !self.reaches_claude {
            return Err("This client can't reach Claude.".into());
        }
        self.claude_out.push(request.clone());
        Ok(())
    }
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
    for b in vitals
        .iter()
        .chain(&others)
        .filter_map(|v| table.spells.get(&v.id))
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

/// A spell's level, I to VIII, from its power component as the spell bar shows it.
pub(crate) fn level_of(b: &SpellBase) -> u32 {
    let power = pyreal_rules::magic::scarab_power_level(
        pyreal_client_contract::spellbook::power_component(b.raw_comps[0], b.comp_key),
    );
    pyreal_rules::magic::spell_level_by_rough_heuristic(power)
}

/// What the client's last appraisal of item `id` says is on it: the enchantments on it and, while
/// it is `worn`, its own spells, with how long ago the appraisal came. An appraisal kept from an
/// earlier session counts as old. None before it was appraised.
fn appraised_of(
    view: &dyn pyreal_client_contract::GameView,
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
    let wall = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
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
    use pyreal_client_model::magic::spell_index;
    // Enchantments only: a buff that lasts (not a fellowship's, not a boost or a bolt).
    if b.meta_spell_type != 1 || b.bitfield & spell_index::FELLOWSHIP_SPELL != 0 {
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
/// `rebuff_minutes`, `idle_minutes`, `items`, `swap_to_caster`, `[[profiles]]` with `name` and
/// `families`, `[recharge]` with `on`, `below_percent` and `sources`, `extra` and `skip`
/// families, and `[[item]]` rows of `name` or `id`, `families` and `never`.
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
    if let Some(m) = int(&doc, "skill_margin") {
        s.skill_margin = u32::try_from(m.clamp(0, 200)).unwrap_or(20);
    }
    if let Some(m) = int(&doc, "max_level") {
        s.max_level = u32::try_from(m.clamp(1, 8)).ok();
    }
    if let Some(b) = doc.get("items").and_then(toml::Value::as_bool) {
        s.items = b;
    }
    if let Some(b) = doc.get("swap_to_caster").and_then(toml::Value::as_bool) {
        s.swap_to_caster = b;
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
        s.range = r.clamp(1.0, 30.0) as f32;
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

/// Auto-Heal's settings for the character, from its `[auto_heal]` table: `health_below`,
/// `stamina_below` and `mana_below` in percent (the fight lines), the `_idle_below` and
/// `_emergency_below` lines of each, `stamina_to_health_below`, `stamina_to_health_stamina` and
/// `restam_to` in percent, `swap_to_caster`, `failsafe`, `failsafe_recall`, `methods` (an order of "kits", "spells", "potions"
/// and "food"), `min_chance` in percent, `skill_margin`, and `[[item]]` rows naming the kits,
/// potions and food to use first. A file without the newer keys keeps their defaults.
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
    ] {
        if let Some(p) = percent(key) {
            *line = p;
        }
    }
    for (key, on) in [
        ("swap_to_caster", &mut s.swap_to_caster),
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
            tracing::warn!("{why}");
            s
        }
        None => T::default(),
    }
}

/// The engine for one character's session, with its world and what it keeps of the frames.
pub struct Native {
    pub engine: Automation<ClientWorld>,
    pub world: ClientWorld,
    /// The character the log was opened for.
    pub character: String,
    clock: Arc<dyn Clock>,
    /// The host's action ids of the engine's actions still queued or out, and the engine's.
    in_flight: BTreeMap<i64, ActionId>,
    /// Where floors hurt the character since the travel was last told.
    hazards_hurt: Vec<Position>,
    /// The rooms found of each dungeon, by landblock, and the search under way: its dungeon and
    /// when it was asked. A search holds no action and nothing stops it.
    rooms_found: BTreeMap<u16, Arc<pyreal_automation::hunt::Rooms>>,
    rooms_asking: Option<(u16, f64)>,
    /// Answers the host settled since the last tick.
    pub(crate) settled: Vec<(i64, Result<(), String>)>,
    /// Input since the last tick.
    inputs: Vec<pyreal_automation::PlayerInput>,
    catalogue: Option<(usize, Arc<Catalogue>)>,
    book: Option<(Vec<u32>, Arc<Spellbook>)>,
    /// The last character built, and when (frame time).
    built: Option<(f64, Arc<Character>)>,
    /// Each buff's time left at the last frame, to see one land.
    last_effects: BTreeMap<u32, f64>,
    last_health: Option<u32>,
    hurt_at: Option<f64>,
    /// Requests asked since the last tick, each carried out once.
    asks: Vec<Ask>,
    /// The frame clock the engine reads, set each frame; none when it was given another.
    frames: Option<Arc<FrameClock>>,
    /// Auto-Loot's and Auto-Sell's share of the frames.
    pub looting: inventory::Looting,
    /// Changes when Auto-Loot's or Auto-Sell's settings do; no two engines share one.
    settings_serial: u64,
    /// The inventory last built, and when (frame time).
    stocked: Option<f64>,
    /// Auto-Loot asked for the main pack to be tidied, for the interface to carry out.
    tidy_asked: bool,
    /// Follow and Assist's settings, for whether this client leads.
    follow: FollowSettings,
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
    doc: files::layout::Doc,
    /// What the last Test button said, for the window.
    pub tested: Vec<String>,
    /// The Auto-Combat tab is shown: the field is built while Auto-Combat is off too.
    pub page_shown: bool,
    buff: BuffHost,
    shop: ShopHost,
    /// When the players in sight were last read (frame time).
    people_at: Option<f64>,
    /// Buff Others' AI answers: the key's state, the limits and the spend.
    pub ai: pyreal_automation::buff_others::AiHandle,
    /// The courier's key version last told to the bridge.
    key_version: u64,
    /// The owner's spend, shared with every Pyreal on this computer through the settings folder.
    spend: Option<spend::SharedSpend>,
    /// The Shop's AI answers, on the same key, settings and spend.
    pub shop_ai: pyreal_automation::shop::ai::ShopAiHandle,
    shop_spend: Option<spend::SharedSpend>,
    /// Keep Hunting While I Am Away: the engine's hold on it and the client's share.
    pub away: pyreal_automation::AwayHandle,
    pub away_host: away::AwayHost,
    /// The recalls automation makes by itself, and their settings (beside Staying Safe's).
    pub recall_settings: recall::RecallSettings,
    death_recall: recall::DeathRecall,
    low_components: recall::LowComponents,
    /// The lifestone recall low components asked for, tried until it lands.
    lifestone: Option<recall::Tries>,
    /// Hunting a route, an area or a dungeon's rooms: the engine's hold on it, Where to Hunt's
    /// settings, why the route could not be read, and the route being recorded.
    pub hunt: pyreal_automation::HuntHandle,
    pub where_to_hunt: hunt::WhereToHunt,
    pub route_trouble: Option<String>,
    pub recorder: Option<hunt::Recorder>,
    /// What the last recording came to, for the window.
    pub recorded: Option<String>,
    /// The way of hunting Test Mode turned on, to turn off with it.
    test_switched: Option<BotFeature>,
    /// Test Mode's switches, carried out as the player's are but never kept.
    quiet: Vec<Ask>,
    /// The switches, toggles and pause kept in `[kept.automation]`, and what the file holds.
    kept: kept::Kept,
    kept_written: kept::Kept,
    /// The run had ended (Stop All, Panic or the watchdog) at the last frame.
    ended: bool,
    /// Why the run comes back paused at login, for its log line.
    pause_why: Option<String>,
    /// When a Dereth Network world is told what runs; kept across a settings reload.
    pub server_status: pyreal_automation::StatusOutbox,
    /// The metas folder, the chosen meta and its runner's word.
    pub metas: metas::Metas,
    /// The chosen meta and its switch as the character's `[metas]` table holds them.
    metas_kept: (Option<String>, bool),
}

impl std::fmt::Debug for Native {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Native")
            .field("character", &self.character)
            .field("engine", &self.engine)
            .finish_non_exhaustive()
    }
}

/// The Shop's share of the host: what is kept per character, its files, the trades the server
/// finished, and the buyer's side of a shop window.
#[derive(Debug, Default)]
struct ShopHost {
    kept: shop::Kept,
    written: shop::Kept,
    /// There is a character's file to keep it in.
    keeps: bool,
    ledger_file: Option<PathBuf>,
    /// The stock as last written to the `[shop]` table.
    prices_written: Option<toml::Value>,
    /// Sales since it was turned on that are in the ledger file.
    sold_written: u32,
    /// Trades the server finished since login.
    completed: u32,
    /// The shop window opened on another player's shop.
    browsing: Option<shop::Browsing>,
}

/// How often the character's facts are read again, in seconds of the frame clock.
const REBUILD: f64 = 0.25;

/// Seconds a search for a dungeon's rooms may take before it counts as failed.
const ROOMS_TOO_LONG: f64 = 120.0;

impl Native {
    /// The engine for `character` on `world`, its log and settings in `dir`'s `automation` folder
    /// (in memory with none, and the defaults), on the machine's clock with the local time's
    /// offset. Earlier versions' settings files there are moved into the new layout first.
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
        let now_unix = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0));
        let offset = pyreal_client_runtime::platform::clock::local_utc_offset_secs(now_unix);
        let frames = Arc::new(match wall_start_ms {
            Some(start) => FrameClock::simulated(start, 0),
            None => FrameClock::new(offset),
        });
        let clock: Arc<dyn Clock> = frames.clone();
        let log = dir.map_or_else(Log::in_memory, |d| Log::for_character(d, character));
        let files = dir.map(|d| files::layout::Files::new(&d.join("automation"), world, character));
        if let Some(f) = &files {
            files::layout::migrate(f);
        }
        let mut n = Self::with(clock, log, character, files);
        n.frames = Some(frames);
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
        let buff: BuffSettings = settings_file(dir, "auto-buff.toml", buff_settings);
        let mut heal: HealSettings = settings_file(dir, "auto-heal.toml", heal_settings);
        heal.items.extend(files::import::assist_names(&doc));
        let fight = settings_file(dir, "auto-combat.toml", combat::combat_settings);
        let (fights, combat_handle) = pyreal_automation::auto_combat::<Command>(fight);
        engine.add(Box::new(AutoBuff::new(buff)));
        engine.add(Box::new(
            AutoHeal::new(heal).with_drain(Box::new(combat_handle.clone())),
        ));
        let mut looting = inventory::Looting::new();
        let text = dir.map(|d| d.feature_text("auto-loot.toml"));
        let (loot, profile, why) = text.as_deref().map_or(
            (pyreal_automation::LootSettings::default(), None, None),
            inventory::loot_settings,
        );
        if let Some(why) = why {
            tracing::warn!("{why}");
        }
        if let Some(name) = profile {
            let text = files.as_ref().and_then(|f| {
                let kept = f.loot_dir().join(files::import::kept_name(&name, "utl"));
                pyreal_client_runtime::platform::files::read_to_string(&kept).ok()
            });
            looting.set_profile(&name, text.as_deref());
        }
        let sell = settings_file(dir, "auto-sell.toml", inventory::sell_settings);
        engine.add(Box::new(AutoLoot::new(loot)));
        engine.add(Box::new(AutoSell::new(sell)));
        let tables = weakness::Tables::new(files.as_ref().map(|f| f.root.as_path()));
        combat_handle.set_weaknesses(tables.handle());
        for a in fights {
            engine.add(a);
        }
        let where_to_hunt: hunt::WhereToHunt = settings_file(dir, hunt::FILE, hunt::where_to_hunt);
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
        let follow: FollowSettings = settings_file(dir, "follow.toml", follow_settings);
        for a in follow_and_assist::<Command>(follow.clone()) {
            engine.add(a);
        }
        let bot: pyreal_automation::BuffOthersSettings =
            settings_file(dir, "buff-others.toml", buff_others::settings);
        let ai_file = dir.map_or_else(pyreal_automation::ai::AiSettings::default, |d| {
            buff_others::ai_settings(&d.feature_text("buff-others.toml"))
        });
        let mut buff = BuffHost {
            restocks: bot.vendor.is_some(),
            pace: Some(pyreal_plugin_api::pace::Pace::chat()),
            ..BuffHost::default()
        };
        let (bots, ai) = pyreal_automation::buff_others::buff_others_with::<Command>(
            bot,
            ai_file.clone(),
            Arc::clone(&clock),
        );
        for a in bots {
            engine.add(a);
        }
        let sells: pyreal_automation::ShopSettings =
            settings_file(dir, "shop.toml", shop::settings);
        // The Shop's AI answers share the owner's AI settings and daily spend with Buff Others'.
        let (sales, shop_ai) =
            pyreal_automation::shop_with::<Command>(sells, ai_file, Arc::clone(&clock));
        for a in sales {
            engine.add(a);
        }
        let spend = files
            .as_ref()
            .map(|f| spend::SharedSpend::open(&f.root, &ai));
        let shop_spend = files
            .as_ref()
            .map(|f| spend::SharedSpend::open(&f.root, &shop_ai));
        // Last, so Auto-Buff and Auto-Heal go before death recovery at its priority.
        let away_host = away::AwayHost::new(settings_file(dir, away::FILE, away::stay_safe));
        let recall_settings = settings_file(dir, away::FILE, recall::settings);
        engine.set_limits(away_host.stay_safe.limits());
        let (hunting, away) =
            pyreal_automation::keep_hunting::<Command>(away_host.stay_safe.away());
        for a in hunting {
            engine.add(a);
        }
        away.set_resume(hunt_handle.resume());
        let mut asks = Vec::new();
        let mut shop_host = ShopHost::default();
        let mut kept_automation = kept::Kept::default();
        let mut pause_why = None;
        if let Some(d) = dir {
            let kept = buff_others::Kept::from_table(&d.kept("buff_others"));
            if let Some(p) = &kept.post {
                buff.options
                    .push((BotFeature::BuffBot, "post".into(), p.clone()));
            }
            for (k, v) in &kept.options {
                let f = if k.starts_with("ai_") {
                    BotFeature::BuffBotAi
                } else {
                    BotFeature::BuffBot
                };
                buff.options.push((f, k.clone(), v.clone()));
            }
            // It was on when the character last left: it goes on again, through the gate.
            if kept.on {
                asks.push(Ask::Switch(BotFeature::BuffBot, true));
                if kept.options.get("ai_on").is_some_and(|v| v == "yes") {
                    asks.push(Ask::Switch(BotFeature::BuffBotAi, true));
                }
            }
            buff.written = kept.clone();
            buff.kept = kept;
            buff.keeps = true;
            // The Shop's switch, post and settings, and the last days of its ledger.
            let kept = shop::Kept::from_table(&d.kept("shop"));
            if let Some(p) = &kept.post {
                buff.options
                    .push((BotFeature::Shop, "post".into(), p.clone()));
            }
            for (k, v) in kept.options.iter().filter(|(k, _)| *k != "ai_on") {
                buff.options.push((BotFeature::Shop, k.clone(), v.clone()));
            }
            if kept.on {
                asks.push(Ask::Switch(BotFeature::Shop, true));
                if kept.options.get("ai_on").is_some_and(|v| v == "yes") {
                    asks.push(Ask::Switch(BotFeature::ShopAi, true));
                }
            }
            shop_host.written = kept.clone();
            shop_host.kept = kept;
            shop_host.keeps = true;
            // Every other switch, the rows' toggles and the pause, asked again through the gate.
            let k = kept::Kept::from_table(&d.kept("automation"));
            asks.extend(k.on.iter().map(|f| Ask::Switch(*f, true)));
            for (f, pressed) in &k.toggles {
                asks.extend(pressed.iter().map(|i| Ask::Toggle(*f, *i, true)));
            }
            if k.paused {
                asks.push(Ask::Pause);
            }
            pause_why = k.why.clone();
            kept_automation = k;
            shop_host.prices_written = d.section("shop").get("stock").cloned();
            if let Some(f) = &files {
                let ledger_file = shop::ledger_file(f);
                if let Ok(t) = pyreal_client_runtime::platform::files::read_to_string(&ledger_file)
                {
                    let now_ms = clock.wall().unix_ms;
                    buff.options.push((
                        BotFeature::Shop,
                        "ledger".into(),
                        shop::recent_ledger(&t, now_ms),
                    ));
                }
                shop_host.ledger_file = Some(ledger_file);
            }
        }
        let _ = character;
        let mut metas_host = metas::Metas::default();
        metas_host.dir = files.as_ref().map(files::layout::Files::metas_dir);
        metas_host.relist();
        // The runner forgets the meta it had, for this character's own.
        metas_host
            .to_runner
            .push_back(Value::map().with("kind", "clear"));
        let mt = doc.section("metas");
        let chosen = mt
            .get("chosen")
            .and_then(toml::Value::as_str)
            .map(str::to_owned);
        let meta_on = mt.get("on").and_then(toml::Value::as_bool) == Some(true);
        if let Some(c) = &chosen {
            match metas_host.choose(c) {
                Ok(()) => metas_host.want_on = meta_on,
                Err(e) => tracing::warn!("{e}"),
            }
        }
        Self {
            engine,
            world: ClientWorld {
                recall_way: recall_settings.after_death.clone(),
                ..ClientWorld::new()
            },
            character: character.to_owned(),
            clock,
            in_flight: BTreeMap::new(),
            hazards_hurt: Vec::new(),
            rooms_found: BTreeMap::new(),
            rooms_asking: None,
            server_status: pyreal_automation::StatusOutbox::new(),
            settled: Vec::new(),
            inputs: Vec::new(),
            catalogue: None,
            book: None,
            built: None,
            last_effects: BTreeMap::new(),
            last_health: None,
            hurt_at: None,
            asks,
            frames: None,
            looting,
            settings_serial: next_serial(),
            stocked: None,
            tidy_asked: false,
            follow,
            heard: BTreeMap::new(),
            clients: BTreeMap::new(),
            peers_out: Vec::new(),
            said_at: None,
            combat: combat_handle,
            fighting: combat::Fighting::new(),
            weakness: tables,
            fielded: None,
            files,
            doc,
            tested: Vec::new(),
            page_shown: false,
            buff,
            shop: shop_host,
            people_at: None,
            ai,
            key_version: 0,
            spend,
            shop_ai,
            shop_spend,
            away,
            away_host,
            recall_settings,
            death_recall: recall::DeathRecall::default(),
            low_components: recall::LowComponents::default(),
            lifestone: None,
            hunt: hunt_handle,
            where_to_hunt,
            route_trouble,
            recorder: None,
            recorded: None,
            test_switched: None,
            quiet: Vec::new(),
            kept_written: kept_automation.clone(),
            kept: kept_automation,
            ended: false,
            pause_why,
            metas: metas_host,
            metas_kept: (chosen, meta_on),
        }
    }

    /// Test Mode on or off: Auto-Combat says what it would fight and fights nothing, and with
    /// neither way of hunting on, the route (when one is chosen) or the area goes on with it.
    pub fn set_test_mode(&mut self, on: bool) {
        self.hunt.set_test(on);
        if on {
            let hunting = self.engine.is_on(BotFeature::CombatRoute)
                || self.engine.is_on(BotFeature::CombatRoam);
            if !hunting {
                let f = if self.hunt.route().is_some() {
                    BotFeature::CombatRoute
                } else {
                    BotFeature::CombatRoam
                };
                self.quiet.push(Ask::Switch(f, true));
                self.test_switched = Some(f);
            }
        } else if let Some(f) = self.test_switched.take() {
            self.quiet.push(Ask::Switch(f, false));
        }
    }

    /// The area's middle where the character stood at the last frame.
    pub fn centre_where_standing(&mut self) {
        let mut w = self.where_to_hunt.clone();
        w.centre = self.world.obs.position;
        self.set_where_to_hunt(w);
    }

    /// The route files in the automation folder, by name.
    #[must_use]
    pub fn route_names(&self) -> Vec<String> {
        self.files
            .as_ref()
            .map(|f| hunt::route_names(&f.routes_dir()))
            .unwrap_or_default()
    }

    /// Where to Hunt changed in the window: the route read, the area and the revisit time set,
    /// and all of it kept.
    pub fn set_where_to_hunt(&mut self, w: hunt::WhereToHunt) {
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
        self.hunt.set_area(w.area());
        self.hunt.set_settings(w.settings());
        self.where_to_hunt = w;
        if let Err(e) = self
            .doc
            .set_feature_text(hunt::FILE, &hunt::where_to_hunt_toml(&self.where_to_hunt))
        {
            tracing::warn!("{e}");
            return;
        }
        if let Err(e) = self.save() {
            tracing::warn!("Where to Hunt could not be kept: {e}");
        }
    }

    /// Start recording a route where the character stands, or stop and keep it as a file in
    /// `routes/`: its name, or why it was not kept.
    ///
    /// # Errors
    /// Fewer than two points were recorded, there is no settings folder, or the file could not be
    /// written.
    pub fn record(&mut self, on: bool) -> Result<Option<String>, String> {
        if on {
            self.recorder = Some(hunt::Recorder::default());
            self.recorded = None;
            return Ok(None);
        }
        let Some(r) = self.recorder.take() else {
            return Ok(None);
        };
        if r.points.len() < 2 {
            return Err("Walk farther before stopping: a route needs two points.".into());
        }
        let f = self
            .files
            .as_ref()
            .ok_or("There is no settings folder to keep the route in.")?;
        let dir = f.routes_dir();
        let name = hunt::recorded_name(&dir);
        let text = files::nav::write(&r.route())?;
        files::layout::write_file(&dir.join(&name), text.as_bytes())?;
        Ok(Some(name))
    }

    /// The Staying Safe settings changed in the window: kept, and the run's limits follow.
    pub fn set_stay_safe(&mut self, s: away::StaySafe) {
        if s == self.away_host.stay_safe {
            return;
        }
        self.away_host.stay_safe = s;
        self.engine.set_limits(s.limits());
        self.away.set_settings(s.away());
        if let Err(e) = self.keep_stay_safe() {
            tracing::warn!("{e}");
            return;
        }
        if let Err(e) = self.save() {
            tracing::warn!("Keep Hunting's settings could not be kept: {e}");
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
            tracing::warn!("{e}");
            return;
        }
        if let Err(e) = self.save() {
            tracing::warn!("The recall settings could not be kept: {e}");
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
        let mut fire = std::mem::take(&mut self.world.recall_asked);
        match self
            .death_recall
            .step(&self.recall_settings.after_death, &seen)
        {
            recall::Step::Fire => fire = true,
            recall::Step::Say(line) => self.world.told.push(line),
            recall::Step::Wait => {}
        }
        if fire && nav_allowed {
            self.fire_recall(frame, actions);
        }
        // The lifestone recall again while it is refused (too busy with a cast, say).
        if let Some(t) = self.lifestone.as_mut() {
            match t.step(recall::LIFESTONE_RETRY, &seen) {
                recall::TryStep::Wait => {}
                recall::TryStep::Fire if nav_allowed => chat_out.push("/lifestone".into()),
                recall::TryStep::Fire => self.lifestone = None,
                recall::TryStep::Landed => self.lifestone = None,
                recall::TryStep::GaveUp(n) => {
                    self.lifestone = None;
                    self.world.told.push(format!(
                        "The recall to the lifestone did not take the character anywhere in {n} tries."
                    ));
                }
            }
        }
        let held = crate::observe::held_items(frame);
        let counts = recall::component_counts(held.keys().filter_map(|id| {
            let w = frame.world.weenie(ObjectId(*id))?;
            (w.pwd.obj_type & item_type::SPELL_COMPONENTS != 0)
                .then(|| (w.pwd.name.as_str(), w.pwd.stack_size.map_or(1, u32::from)))
        }));
        if let Some(low) = self
            .low_components
            .check(&self.recall_settings, running, &counts)
        {
            let then = if nav_allowed {
                chat_out.push("/lifestone".into());
                self.lifestone = Some(recall::Tries::start(&seen));
                ", recalling to the lifestone"
            } else {
                ""
            };
            self.engine.pause_because(
                &mut self.world,
                &format!("Low on components ({low}): paused{then}."),
            );
        }
    }

    /// One try of the chosen recall: the spell from the magic stance, or the item used.
    fn fire_recall(&mut self, frame: &HookFrame<'_>, actions: &mut crate::actions::ActionQueue) {
        let now = frame.local_time;
        let cmd = match &self.recall_settings.after_death {
            recall::Way::Off => return,
            recall::Way::Spell(id) => {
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
                    None => {
                        self.world
                            .told
                            .push(format!("There is no {name} in the pack to recall with."));
                        return;
                    }
                }
            }
        };
        match plan_of(cmd, frame) {
            Ok(mut p) => {
                p.domain = Some(pyreal_plugin_api::AutoDomain::Nav);
                if let Err(e) = actions.push(NATIVE, p, now) {
                    tracing::warn!("the recall was not sent: {e}");
                }
            }
            Err(e) => tracing::warn!("the recall was not sent: {e}"),
        }
    }

    /// The settings folder, where the logs are, when there is one.
    fn settings_root(&self) -> Option<&Path> {
        self.files.as_ref().and_then(|f| f.root.parent())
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
                Err(why) if here == Some(asked) => self.hunt.rooms_not_found(asked, &why),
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

    /// The last run's report, read now.
    #[must_use]
    pub fn away_report(&self) -> Option<pyreal_automation::AwayReport> {
        away::report(self.settings_root(), &self.character, self.engine.log())
    }

    /// A setting of `feature` changed in the window, for the next tick: for Buff Others the
    /// post (`here` for where the character stands), `cooldown_minutes`, `line_max` and
    /// `friends_first`.
    pub fn set_option(&mut self, feature: BotFeature, key: &str, value: &str) {
        self.buff
            .options
            .push((feature, key.to_owned(), value.to_owned()));
    }

    /// What is kept of Buff Others for this character, written out when it changed.
    fn keep_buff_others(&mut self) {
        let desk = self
            .engine
            .status()
            .feature(BotFeature::BuffBot)
            .and_then(|f| f.report.page.clone())
            .and_then(|p| match p {
                pyreal_automation::Page::BuffOthers(d) => Some(d.post_place),
                pyreal_automation::Page::Shop(_) => None,
            });
        if let Some(post) = desk {
            self.buff.kept.post = post;
        }
        if self.buff.kept == self.buff.written {
            return;
        }
        self.buff.written = self.buff.kept.clone();
        if !self.buff.keeps {
            return;
        }
        self.doc.set_kept("buff_others", self.buff.kept.to_table());
        if let Err(e) = self.save() {
            tracing::warn!("Buff Others' post and settings were not kept: {e}");
        }
    }

    /// The fights' events this frame: for Auto-Combat at the next tick, each monster's health,
    /// and Auto-Loot's kills.
    pub fn fight_events(
        &mut self,
        events: &[pyreal_plugin_api::CombatEvent],
        frame: &HookFrame<'_>,
    ) {
        if events.is_empty() {
            return;
        }
        use pyreal_plugin_api::combat::{CombatEvent as E, Side};
        self.fighting.note(events, frame.local_time);
        self.weakness.note(events, frame, frame.local_time);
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

    /// The player changed Auto-Combat's rules: in force at once, and kept in the character's
    /// monster rules list.
    pub fn set_combat_rules(&mut self, rules: pyreal_automation::MonsterRules) {
        self.combat.set_rules(rules);
        self.keep_combat_settings();
    }

    /// The player changed the health line Drain Health counts its healing under, in percent.
    pub fn set_drain_under(&mut self, percent: u32) {
        let mut s = self.combat.settings();
        #[allow(clippy::cast_precision_loss)]
        let f = percent.min(100) as f32 / 100.0;
        s.drain_under = f;
        self.combat.set_settings(s);
        self.keep_combat_settings();
    }

    /// Auto-Combat's settings kept in the character's files.
    fn keep_combat_settings(&mut self) {
        let text = combat::combat_toml(&self.combat.settings());
        if let Err(e) = self.doc.set_feature_text("auto-combat.toml", &text) {
            tracing::warn!("{e}");
            return;
        }
        if let Err(e) = self.save() {
            tracing::warn!("Auto-Combat's rules could not be kept: {e}");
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

    /// The loot profiles in the automation folder, by file name, sorted.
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

    /// Auto-Loot's settings and profile as the character's file holds them.
    #[must_use]
    pub fn loot_choice(&self) -> (pyreal_automation::LootSettings, Option<String>) {
        let (s, profile, _) = inventory::loot_settings(&self.doc.feature_text("auto-loot.toml"));
        (s, profile)
    }

    /// Auto-Sell's settings as the character's file holds them.
    #[must_use]
    pub fn sell_choice(&self) -> pyreal_automation::SellSettings {
        inventory::sell_settings(&self.doc.feature_text("auto-sell.toml")).0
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
        let yes = |on: bool| if on { "yes" } else { "no" }.to_owned();
        let (key, value): (&str, toml::Value) = match &change {
            LootChange::Profile(name) => {
                match name {
                    Some(n) => {
                        let text = self.files.as_ref().and_then(|f| {
                            pyreal_client_runtime::platform::files::read_to_string(
                                &f.loot_dir().join(files::import::kept_name(n, "utl")),
                            )
                            .ok()
                        });
                        self.looting.set_profile(n, text.as_deref());
                    }
                    None => self.looting.clear_profile(),
                }
                self.stocked = None;
                let mut t = self.doc.section("auto_loot");
                match name {
                    Some(n) => {
                        t.insert("profile".into(), n.as_str().into());
                    }
                    None => {
                        t.remove("profile");
                    }
                }
                self.doc.set_section("auto_loot", t);
                return self.keep_settings("Auto-Loot");
            }
            LootChange::Fellows(on) => ("fellows", (*on).into()),
            LootChange::Chests(on) => ("chests", (*on).into()),
            LootChange::Salvage(on) => ("salvage", (*on).into()),
            LootChange::CombineBags(on) => ("combine_bags", (*on).into()),
            LootChange::Tidy(on) => ("tidy", (*on).into()),
            LootChange::KeepUnlearned(on) => ("keep_unlearned", (*on).into()),
            LootChange::ViiiComponents(on) => ("viii_components", (*on).into()),
            LootChange::Range(m) => ("range", f64::from((*m).clamp(1, 60)).into()),
        };
        let engine_value = match &value {
            toml::Value::Boolean(b) => yes(*b),
            v => v.to_string(),
        };
        self.engine
            .set_option(BotFeature::Loot, key, &engine_value)?;
        let mut t = self.doc.section("auto_loot");
        t.insert(key.into(), value);
        self.doc.set_section("auto_loot", t);
        self.keep_settings("Auto-Loot")
    }

    /// The player changed an Auto-Sell setting on its row: in force at once and kept in the
    /// character's file as Import keeps it.
    ///
    /// # Errors
    /// The world does not allow Auto-Sell (its words), or the setting was not taken.
    pub fn set_sell(&mut self, change: SellChange) -> Result<(), String> {
        if let Some(why) = self.refusal(BotFeature::VendorTrip) {
            return Err(why);
        }
        let yes = |on: bool| if on { "yes" } else { "no" }.to_owned();
        let mut t = self.doc.section("auto_sell");
        match &change {
            SellChange::Junk(on) | SellChange::Profile(on) => {
                let key = if matches!(change, SellChange::Junk(_)) {
                    "junk"
                } else {
                    "profile"
                };
                self.engine
                    .set_option(BotFeature::VendorTrip, key, &yes(*on))?;
                t.insert(key.into(), (*on).into());
            }
            SellChange::FreeSlots(n) => {
                self.engine
                    .set_option(BotFeature::VendorTrip, "free_slots", &n.to_string())?;
                t.insert("free_slots".into(), i64::from(*n).into());
            }
            SellChange::Restock { name, count } => {
                let name = name.trim();
                self.engine.set_option(
                    BotFeature::VendorTrip,
                    "restock",
                    &format!("{count}\t{name}"),
                )?;
                let mut rows: Vec<toml::Value> = t
                    .get("restock")
                    .and_then(toml::Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                let at = rows.iter().position(|r| {
                    r.get("name")
                        .and_then(toml::Value::as_str)
                        .is_some_and(|n| n.eq_ignore_ascii_case(name))
                });
                let mut row = toml::Table::new();
                row.insert("name".into(), name.into());
                row.insert("count".into(), i64::from(*count).into());
                match (at, count) {
                    (Some(i), 0) => {
                        rows.remove(i);
                    }
                    // The ware keeps the name it was added under.
                    (Some(i), _) => {
                        if let Some(t) = rows[i].as_table_mut() {
                            t.insert("count".into(), i64::from(*count).into());
                        }
                    }
                    (None, 0) => {}
                    (None, _) => rows.push(row.into()),
                }
                if rows.is_empty() {
                    t.remove("restock");
                } else {
                    t.insert("restock".into(), rows.into());
                }
            }
        }
        self.doc.set_section("auto_sell", t);
        self.keep_settings("Auto-Sell")
    }

    /// Tell the player `line` in the chat, as the engine's own lines are.
    pub fn tell(&mut self, line: String) {
        self.world.told.push(line);
    }

    /// Changes whenever Auto-Loot's or Auto-Sell's settings change, and differs between engines.
    #[must_use]
    pub const fn settings_serial(&self) -> u64 {
        self.settings_serial
    }

    /// Write the character's file after a row's change.
    fn keep_settings(&mut self, feature: &str) -> Result<(), String> {
        self.settings_serial = next_serial();
        self.save().map_err(|e| {
            let why = format!("{feature}'s settings could not be kept: {e}");
            tracing::warn!("{why}");
            why
        })
    }

    /// Write the character's settings, when it has a settings folder.
    fn save(&self) -> Result<(), String> {
        match &self.files {
            Some(f) => self.doc.save(f).map(|_| ()),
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
        self.looting.set_marks(marks);
        self.stocked = None;
    }

    /// Whether Auto-Loot asked for the main pack to be tidied since the last call.
    pub fn take_tidy(&mut self) -> bool {
        std::mem::take(&mut self.tidy_asked)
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
        self.clients
            .retain(|_, at| now - *at < crate::peers::PEER_QUIET_SECS);
        if !self.clients.contains_key(&m.client)
            && cap.is_some_and(|c| self.clients.len() >= c as usize)
        {
            return;
        }
        self.clients.insert(m.client.clone(), now);
        let Ok(v) = Value::from_json(&m.data) else {
            return;
        };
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
        let ran = self.engine.any_on()
            || self.engine.meta().is_some()
            || BotFeature::ALL
                .iter()
                .any(|f| self.engine.lease(*f).is_some());
        self.engine.set_allowed(&mut self.world, allowed);
        // A run that ends here keeps nothing to start again; a login with the switch off keeps
        // what was kept.
        if !allowed && ran {
            self.buff.kept.on = false;
            self.shop.kept.on = false;
            self.kept.ended();
        }
    }

    /// A request from the window or a key, carried out at the next tick.
    pub fn ask(&mut self, ask: Ask) {
        self.asks.push(ask);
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
        mut courier: Option<&mut claude::Courier>,
    ) {
        if let Some(f) = &self.frames {
            f.set_frame(frame.local_time);
        }
        self.from_courier(courier.as_deref_mut());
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
        for input in std::mem::take(&mut self.inputs) {
            self.engine.note_input(input);
        }
        // A switch turned reads the character afresh, so its first look is of now.
        if !self.asks.is_empty() || !self.quiet.is_empty() {
            self.built = None;
        }
        self.observe(frame);
        self.rooms_answered(frame, nav);
        if let (Some(r), Some(p)) = (self.recorder.as_mut(), frame.places.player()) {
            r.take(p);
        }
        self.say(frame, policy);
        for ask in std::mem::take(&mut self.quiet) {
            self.carry_ask(ask, false);
        }
        for ask in std::mem::take(&mut self.asks) {
            self.carry_ask(ask, true);
        }
        for (f, key, value) in std::mem::take(&mut self.buff.options) {
            if f == BotFeature::BuffBotAi {
                self.ai_option(&key, &value);
                continue;
            }
            let value = if key == "post" && value == "here" {
                match buff_others::post_here(frame) {
                    Some(v) => v,
                    None => continue,
                }
            } else {
                value
            };
            match self.engine.set_option(f, &key, &value) {
                Ok(())
                    if f == BotFeature::BuffBot
                        && buff_others::KEPT_OPTIONS.contains(&key.as_str()) =>
                {
                    self.buff.kept.options.insert(key, value);
                }
                Ok(()) if f == BotFeature::Shop && shop::KEPT_OPTIONS.contains(&key.as_str()) => {
                    self.shop.kept.options.insert(key, value);
                }
                Ok(()) => {}
                // The Shop tab's own refusals (an attuned item priced) are the player's to read.
                Err(why) if f == BotFeature::Shop => self.world.told.push(why),
                Err(why) => tracing::warn!("{why}"),
            }
        }
        self.world.obs.recalling = self.death_recall.pending();
        self.engine.tick(&mut self.world);
        for out in std::mem::take(&mut self.world.claude_out) {
            if let Some(c) = courier.as_deref_mut() {
                c.send(out);
            }
        }
        let root = self
            .files
            .as_ref()
            .and_then(|f| f.root.parent().map(Path::to_owned));
        self.away_host.follow(
            self.engine.is_on(BotFeature::CombatUnattended),
            root.as_deref(),
            &self.character,
            self.engine.log(),
        );
        self.carry_out(frame, actions, nav, printed, chat_out);
        self.recalls(frame, actions, chat_out);
        self.tell_server(frame);
        self.keep_automation();
        self.keep_metas();
        self.keep_buff_others();
        self.keep_spend(frame.local_time);
        self.keep_shop();
        self.browse(frame, chat_out);
        let shop_on = self.engine.is_on(BotFeature::Shop);
        let browsing = self.shop.browsing.as_ref().map(|b| b.browse.shop.clone());
        hidden.extend(shop::hidden(frame, shop_on, browsing.as_deref()));
    }

    /// One request of the window's or a key's; `keep` writes what it changed to the character's
    /// file (Test Mode's switches are not kept).
    fn carry_ask(&mut self, ask: Ask, keep: bool) {
        match ask {
            Ask::Pause => {
                // Paused at login after the watchdog's stop: the log says which.
                match self.pause_why.take() {
                    Some(why) => self.engine.pause_because(&mut self.world, &why),
                    None => {
                        self.engine.pause(&mut self.world);
                        if keep
                            && matches!(
                                self.engine.phase(),
                                pyreal_automation::Phase::Paused { until: None }
                            )
                        {
                            self.kept.set_paused(true);
                        }
                    }
                }
            }
            Ask::PauseFor(secs) => {
                let d = std::time::Duration::from_secs(u64::from(secs));
                self.engine.pause_for(&mut self.world, d);
            }
            Ask::Resume => {
                self.engine.resume();
                self.kept.set_paused(false);
            }
            Ask::HandBack => self.engine.hand_back(),
            Ask::StopAll => self.engine.stop_all(&mut self.world),
            Ask::Panic => self.engine.panic(&mut self.world),
            Ask::Switch(f, on) => {
                let before = self.kept_on();
                let was_stopped =
                    matches!(self.engine.phase(), pyreal_automation::Phase::Stopped(_));
                let r = self.engine.set_feature(&mut self.world, f, on);
                // A refused switch on leaves what is kept, so a refusal at login is asked again.
                let taken = r.is_ok() || !on;
                if keep && taken {
                    let flag = if on { "yes" } else { "no" };
                    match f {
                        BotFeature::BuffBot => self.buff.kept.on = on,
                        BotFeature::Shop => self.shop.kept.on = on,
                        BotFeature::ShopAi => {
                            self.shop.kept.options.insert("ai_on".into(), flag.into());
                        }
                        BotFeature::BuffBotAi => {
                            self.buff.kept.options.insert("ai_on".into(), flag.into());
                        }
                        _ => {}
                    }
                }
                if keep && was_stopped && on && r.is_ok() {
                    // A new run after a stop: what was kept of the stopped one goes.
                    self.kept.begun(self.kept_on());
                    self.buff.kept.on = self.engine.is_on(BotFeature::BuffBot);
                    self.shop.kept.on = self.engine.is_on(BotFeature::Shop);
                } else if keep {
                    let after = self.kept_on();
                    self.kept.switched(f, on, r.is_ok(), &before, &after);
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
                if keep {
                    self.kept.toggled(f, i, on);
                }
            }
        }
        if matches!(ask, Ask::StopAll | Ask::Panic) {
            self.buff.kept.on = false;
            self.shop.kept.on = false;
            self.kept.ended();
        }
    }

    /// The features on that `[kept.automation]` keeps: the player's own switches, not what a
    /// keeper turned on with it, which comes back with the keeper.
    fn kept_on(&self) -> BTreeSet<BotFeature> {
        BotFeature::ALL
            .into_iter()
            .filter(|f| {
                kept::keeps(*f) && self.engine.is_on(*f) && self.engine.kept_by(*f).is_none()
            })
            .collect()
    }

    /// The switches, toggles and pause, written to `[kept.automation]` when they changed. A run
    /// the watchdog stopped keeps its switches, and comes back paused at the next login.
    fn keep_automation(&mut self) {
        let ended = matches!(self.engine.phase(), pyreal_automation::Phase::Stopped(_));
        if ended && !self.ended {
            if let Some(stop) = self.engine.hard_stop() {
                self.kept.stopped(stop.paused_line());
            }
        }
        self.ended = ended;
        if self.kept == self.kept_written {
            return;
        }
        self.kept_written = self.kept.clone();
        if self.files.is_none() {
            return;
        }
        self.doc.set_kept("automation", self.kept.to_table());
        if let Err(e) = self.save() {
            tracing::warn!("The automation's switches were not kept: {e}");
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

    /// The Shop's tab as the engine last drew it.
    fn shop_desk(&self) -> Option<pyreal_automation::ShopDesk> {
        match self
            .engine
            .status()
            .feature(BotFeature::Shop)
            .and_then(|f| f.report.page.clone())
        {
            Some(pyreal_automation::Page::Shop(d)) => Some(*d),
            _ => None,
        }
    }

    /// What is kept of the Shop for this character (`[kept.shop]`), its stock and prices (the
    /// `[shop]` table's `stock`) and its new sales (the ledger file), written when they changed.
    fn keep_shop(&mut self) {
        let Some(desk) = self.shop_desk() else {
            return;
        };
        if let Some(p) = desk.post_place.clone() {
            self.shop.kept.post = Some(p);
        }
        let mut changed = false;
        if self.shop.kept != self.shop.written {
            self.shop.written = self.shop.kept.clone();
            self.doc.set_kept("shop", self.shop.kept.to_table());
            changed = true;
        }
        let names = desk
            .stock
            .iter()
            .map(|r| (r.item, r.name.clone()))
            .collect();
        let stock = shop::stock_rows(&desk.prices_text, &names);
        if Some(&stock) != self.shop.prices_written.as_ref() {
            let mut t = self.doc.section("shop");
            match &stock {
                toml::Value::Array(rows) if rows.is_empty() => {
                    t.remove("stock");
                }
                v => {
                    t.insert("stock".into(), v.clone());
                }
            }
            self.doc.set_section("shop", t);
            self.shop.prices_written = Some(stock);
            changed = true;
        }
        if changed && self.shop.keeps {
            if let Err(e) = self.save() {
                tracing::warn!("The Shop's post, settings and prices were not kept: {e}");
            }
        }
        // Sales since the last write go on the end of the ledger file.
        if desk.sold > self.shop.sold_written {
            let new = usize::try_from(desk.sold - self.shop.sold_written).unwrap_or(usize::MAX);
            let from = desk.session_sales.len().saturating_sub(new);
            let text: String = desk.session_sales[from..]
                .iter()
                .map(pyreal_automation::shop::ledger::Sale::write)
                .collect();
            self.shop.sold_written = desk.sold;
            if let Some(file) = &self.shop.ledger_file {
                use std::io::Write as _;
                let done = file
                    .parent()
                    .map_or(Ok(()), std::fs::create_dir_all)
                    .and_then(|()| {
                        std::fs::OpenOptions::new()
                            .create(true)
                            .append(true)
                            .open(file)
                    })
                    .and_then(|mut f| f.write_all(text.as_bytes()));
                if let Err(e) = done {
                    tracing::warn!("The Shop's ledger was not kept: {e}");
                }
            }
        }
    }

    /// The buyer's shop window: this frame's tells read and the line it sends, within the chat
    /// limit.
    fn browse(&mut self, frame: &HookFrame<'_>, chat_out: &mut Vec<String>) {
        let Some(b) = self.shop.browsing.as_mut() else {
            return;
        };
        let pace = self
            .buff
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
        if pyreal_automation::buff_others::request::tellable(shop) {
            self.shop.browsing = Some(shop::Browsing::open(shop, now));
        }
    }

    /// Ask the open window's shop again, the same kind of shop as before.
    pub fn refresh_shop_window(&mut self, now: f64) {
        if let Some(b) = self.shop.browsing.as_mut() {
            *b = shop::Browsing {
                browse: b.browse.again(Duration::ZERO),
                opened_at: now,
            };
        }
    }

    pub fn close_shop_window(&mut self) {
        self.shop.browsing = None;
    }

    /// What the buyer's shop window shows, while one is open.
    #[must_use]
    pub fn shop_window(&self) -> Option<shop::ShopWindowView> {
        self.shop.browsing.as_ref().map(shop::Browsing::view)
    }

    /// The window's Buy button for `count` of item `number`: the one `buy` tell it sends.
    #[must_use]
    pub fn shop_window_buy(&self, number: u32, count: u32) -> Option<String> {
        let b = &self.shop.browsing.as_ref()?.browse;
        let row = b.rows().into_iter().find(|r| r.number == number)?;
        Some(pyreal_automation::buff_others::tell_line(
            &b.shop,
            &b.buy_line(&row, count),
        ))
    }

    /// The courier's answers for this tick, and its key's state when it changed.
    pub fn from_courier(&mut self, courier: Option<&mut claude::Courier>) {
        self.world.reaches_claude = courier.is_some();
        let Some(c) = courier else {
            if self.key_version != 0 {
                self.key_version = 0;
                self.ai.set_key(pyreal_automation::ai::KeyState::Missing);
                self.shop_ai
                    .set_key(pyreal_automation::ai::KeyState::Missing);
            }
            return;
        };
        self.world.obs.claude.extend(c.poll());
        if c.version() != self.key_version {
            self.key_version = c.version();
            self.ai.set_key(c.key_state());
            self.shop_ai.set_key(c.key_state());
        }
    }

    /// One of the window's AI choices, laid over the file's and kept per character.
    fn ai_option(&mut self, key: &str, value: &str) {
        if key == "ai_on" {
            return;
        }
        let mut a = self.ai.settings();
        match buff_others::ai_option(&mut a, key, value) {
            Ok(()) => {
                self.shop_ai.set_settings(a.clone());
                self.ai.set_settings(a);
                self.buff.kept.options.insert(key.into(), value.into());
            }
            Err(why) => tracing::warn!("{why}"),
        }
    }

    /// The AI's settings as the window shows them.
    #[must_use]
    pub fn ai_settings(&self) -> pyreal_automation::ai::AiSettings {
        self.ai.settings()
    }

    /// What the AI answers spent, added to the spend every Pyreal here shares, and their total
    /// taken back, so the daily limit holds across characters.
    fn keep_spend(&mut self, now: f64) {
        if let Some(sp) = self.spend.as_mut() {
            if let Err(e) = sp.sync(&self.ai, now) {
                tracing::warn!("the AI answers' spend was not kept: {e}");
            }
        }
        if let Some(sp) = self.shop_spend.as_mut() {
            if let Err(e) = sp.sync(&self.shop_ai, now) {
                tracing::warn!("the Shop's AI answers' spend was not kept: {e}");
            }
        }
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
        if std::mem::take(&mut self.world.halted) {
            // Whatever is queued and not yet sent is dropped, and its movement stops.
            let (_, attacking) = actions.stop_all(NATIVE);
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
            if nav.owner() == Some(NATIVE) {
                if let Some(s) = nav.stop(NATIVE) {
                    actions.settle_later(s);
                }
            }
            self.in_flight.clear();
        }
        if std::mem::take(&mut self.world.peace) {
            let args = Value::map().with("mode", "peace");
            if let Ok(plan) = crate::actions::plan("combat.set_mode", &args, frame) {
                let _ = actions.push(NATIVE, plan, now);
            }
        }
        for line in std::mem::take(&mut self.world.told) {
            printed.push(line_of(&line));
        }
        if std::mem::take(&mut self.world.log_out) {
            frame.session_request(pyreal_client_runtime::frame_hook::SessionRequest::LogOff);
        }
        for at in std::mem::take(&mut self.hazards_hurt) {
            nav.tell_hazard(at);
        }
        // The watchdog's own moves: a jump backwards, or a run back to a place.
        let watchdog = if std::mem::take(&mut self.world.unstick) {
            Some(crate::nav::Goal::Jump {
                heading: None,
                hold: 0.3,
                walk: false,
                direction: Some(pyreal_client_runtime::frame_hook::NavKey::Backward),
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
        for (id, action) in std::mem::take(&mut self.world.outbox) {
            let cmd = match action.body {
                Body::Command(c) => c,
                Body::Line(line) => {
                    // A tell from Buff Others, sent as typed, within the chat limit plugins keep.
                    let pace = self
                        .buff
                        .pace
                        .get_or_insert_with(pyreal_plugin_api::pace::Pace::chat);
                    let r = if pace.ready(now) {
                        pace.note(now);
                        chat_out.push(line);
                        Ok(())
                    } else {
                        Err(pyreal_automation::buff_others::CHAT_LIMIT.to_owned())
                    };
                    self.world.obs.answers.push((id, r));
                    continue;
                }
            };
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
            // A hunt's walk: straight where the body walks the line, else a journey on foot, which
            // walks the route round walls and portals and opens the doors on the way.
            if let Command::Walk { to, within } = &cmd {
                if nav.trip_under_way() {
                    self.world.obs.answers.push((id, Err("travelling".into())));
                    continue;
                }
                let here = frame.places.player();
                let target = hunt::walk_target(here.as_ref(), to);
                let host_id = actions.allocate();
                self.in_flight.insert(host_id, id);
                if here.is_some_and(|h| nav.goes_straight(frame, &h, &target, now)) {
                    let portals = crate::nav::portals(frame);
                    let range = f64::from(*within);
                    if let Some(s) = nav.start_walk(NATIVE, host_id, target, range, portals, now) {
                        actions.settle_later(s);
                    }
                } else {
                    let target = pyreal_client_runtime::travel::TravelTarget::Place(target);
                    let on_foot = crate::nav::on_foot();
                    for s in nav.start_journey(NATIVE, host_id, target, on_foot, false) {
                        actions.settle_later(s);
                    }
                }
                continue;
            }
            // A jump: a route's jump point, facing its heading with the forward key held, or
            // Auto-Heal's failsafe, in place, which breaks a cast the server is stuck on.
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
                };
                if let Some(s) = nav.start(NATIVE, host_id, goal, now) {
                    actions.settle_later(s);
                }
                continue;
            }
            // A route's person to talk to: the nearest of that name, used.
            let cmd = match cmd {
                Command::UseNamed { name, within } => {
                    match crate::nav::nearest_named(frame, &name, f64::from(within)) {
                        Some(object) => Command::Use(object.0),
                        None => {
                            let why = format!("no {name} within {within:.0} metres");
                            self.world.obs.answers.push((id, Err(why)));
                            continue;
                        }
                    }
                }
                c => c,
            };
            // A patrol's rooms in turn, without stopping between them: the travel's.
            if let Command::WalkThrough(points) = &cmd {
                if nav.trip_under_way() || points.is_empty() {
                    self.world.obs.answers.push((id, Err("travelling".into())));
                    continue;
                }
                let host_id = actions.allocate();
                self.in_flight.insert(host_id, id);
                let places = points.iter().map(inventory::position_of).collect();
                for s in nav.start_through(NATIVE, host_id, places, crate::nav::on_foot()) {
                    actions.settle_later(s);
                }
                continue;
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
                let goal = match (&cmd, target) {
                    (Command::Follow { .. }, crate::overlay::Anchor::Object(object)) => {
                        crate::nav::Goal::Follow {
                            object,
                            range: f64::from(range),
                        }
                    }
                    _ => crate::nav::Goal::MoveTo {
                        target,
                        range: f64::from(range),
                    },
                };
                if let Some(s) = nav.start(NATIVE, host_id, goal, now) {
                    actions.settle_later(s);
                }
                continue;
            }
            if cmd == Command::Tidy {
                self.tidy_asked = true;
                self.world.obs.answers.push((id, Ok(())));
                continue;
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
        if let Some(id) = self.in_flight.remove(&host_id) {
            self.world.obs.answers.push((id, result));
        }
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
        // Integer property 43, the character's count of deaths, which the server raises at each.
        if let Some(q) = world.player_qualities() {
            obs.deaths = u32::try_from(q.inq_int(43)).unwrap_or(0);
        }
        obs.vitae = view.vitae().map_or(0, |m| {
            let percent =
                pyreal_primitives::num::to_i32(((1.0 - m.clamp(0.0, 1.0)) * 100.0).round());
            u32::try_from(percent).unwrap_or(0)
        });
        obs.portal_space = frame.session.portal_space;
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
            self.settle(host_id, r);
        }
        // The character is read only while automation is in use: the era's catalogue costs a
        // few milliseconds to build, once, and a player who never turns anything on never pays.
        let in_use = self.engine.any_on() || !self.asks.is_empty();
        let due = self
            .built
            .as_ref()
            .is_none_or(|(t, _)| frame.local_time - t >= REBUILD || frame.local_time < *t)
            || !self.world.obs.answers.is_empty();
        if in_use {
            // What lava or acid did to the character: Escape Hazards walks back out of it, and
            // the travel learns the floor.
            let hits = frame
                .chat
                .iter()
                .filter_map(|l| pyreal_automation::hazard::HazardHit::read(&l.body))
                .collect::<Vec<_>>();
            if !hits.is_empty() {
                if let Some(at) = frame.places.player() {
                    self.hazards_hurt.push(at);
                }
            }
            self.world.obs.hazard_hits.extend(hits);
            // The game's line for a kit used on the character: Auto-Heal settles the kit by it.
            self.world.obs.kit_results.extend(
                frame
                    .chat
                    .iter()
                    .filter(|l| !l.spell_words)
                    .filter_map(|l| pyreal_automation::heal::KitResult::read(&l.body)),
            );
        }
        if in_use && due {
            if let Some(c) = self.character(frame) {
                if self.engine.is_on(BotFeature::Follow) || !self.asks.is_empty() {
                    self.world.obs.party = Some(Arc::new(self.party(frame)));
                }
                let c = Arc::new(c);
                self.world.obs.components_out =
                    self.away_host.components_out(&c, self.engine.any_on());
                self.built = Some((frame.local_time, Arc::clone(&c)));
                self.world.obs.character = Some(c);
            }
        }
        // The field, only while Auto-Combat is in use: again after the fights' events.
        let fighting = self.engine.is_on(BotFeature::Combat)
            || self.page_shown
            || self
                .asks
                .iter()
                .any(|a| matches!(a, Ask::Switch(BotFeature::Combat, true)));
        let due = self
            .fielded
            .is_none_or(|t| frame.local_time - t >= REBUILD || frame.local_time < t)
            || !self.world.obs.answers.is_empty();
        if fighting && due {
            self.fighting
                .set_reach(if self.engine.is_on(BotFeature::CombatRoam) {
                    combat::HUNT_LOOK
                } else {
                    combat::LOOK_RANGE
                });
            self.world.obs.field = Some(Arc::new(self.fighting.build(frame)));
            self.fielded = Some(frame.local_time);
        } else if !fighting && self.world.obs.field.is_some() {
            self.world.obs.field = None;
            self.fielded = None;
        }
        // Buff Others and the Shop hear every tell, and read the players in sight as the
        // character is read.
        let switching = |f: BotFeature| {
            self.asks
                .iter()
                .any(|a| matches!(a, Ask::Switch(g, true) if *g == f))
        };
        let selling = self.engine.is_on(BotFeature::Shop) || switching(BotFeature::Shop);
        let bot = self.engine.is_on(BotFeature::BuffBot) || switching(BotFeature::BuffBot);
        self.shop.completed = self
            .shop
            .completed
            .saturating_add(shop::trades_completed(frame));
        if selling {
            self.world.obs.trade = Some(Arc::new(shop::trade_seen(frame, self.shop.completed)));
        } else if self.world.obs.trade.is_some() {
            self.world.obs.trade = None;
        }
        if bot || selling {
            self.world.obs.tells.extend(buff_others::tells(frame));
            let due = self
                .people_at
                .is_none_or(|t| frame.local_time - t >= REBUILD || frame.local_time < t);
            if due {
                let mut people = buff_others::people(frame);
                // A player whose own Pyreal on this computer says its buffs: those are known.
                let now = frame.local_time;
                for p in &mut people.players {
                    if let Some(h) = self
                        .heard
                        .get(&p.name.to_lowercase())
                        .filter(|h| now - h.at < crate::peers::PEER_QUIET_SECS)
                    {
                        p.buffs = Some(h.buffs.clone());
                    }
                }
                self.world.obs.people = Some(Arc::new(people));
                self.people_at = Some(frame.local_time);
            }
        } else if self.world.obs.people.is_some() {
            self.world.obs.people = None;
            self.people_at = None;
        }
        // The inventory, only while Auto-Loot or Auto-Sell is in use, or Buff Others restocks:
        // again each frame while items wait to be judged, a few a frame.
        let stocking = self.engine.is_on(BotFeature::Loot)
            || self.engine.is_on(BotFeature::VendorTrip)
            || self.engine.is_on(BotFeature::CombatUnattended)
            || (bot && self.buff.restocks)
            || selling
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
            let inv = self.looting.build(frame);
            self.world.obs.pack_full = inv.pack_full();
            self.world.obs.inventory = Some(Arc::new(inv));
            self.stocked = Some(frame.local_time);
        } else if !stocking && self.world.obs.inventory.is_some() {
            self.world.obs.inventory = None;
            self.world.obs.pack_full = false;
            self.stocked = None;
        }
    }

    /// What the client knows of the character now.
    fn character(&mut self, frame: &HookFrame<'_>) -> Option<Character> {
        let view = frame.view;
        let world = frame.world;
        let me = world.player?;
        let table = world.magic.spell_table.as_ref()?;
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
        let cat = Arc::clone(&self.catalogue.as_ref()?.1);
        let known: Vec<u32> = world
            .player_qualities()
            .and_then(|q| q.spell_book.as_ref())
            .map(|b| {
                b.keys()
                    .copied()
                    .filter(|id| {
                        cat.spells.contains_key(id)
                            || cat.vital_spells.contains_key(id)
                            || cat.other_vital_spells.contains_key(id)
                            || *id == pyreal_automation::heal::LIFESTONE_RECALL
                    })
                    .collect()
            })
            .unwrap_or_default();
        if self.book.as_ref().is_none_or(|(k, _)| *k != known) {
            let formulas = known
                .iter()
                .filter_map(|id| table.spells.get(id).map(|b| (*id, b)))
                .map(|(id, b)| {
                    let f = world.spell_formula(b);
                    (id, f.iter().copied().filter(|c| *c != 0).collect())
                })
                .collect();
            let book = Spellbook {
                catalogue: Arc::clone(&cat),
                known: known.iter().copied().collect(),
                formulas,
            };
            self.book = Some((known, Arc::new(book)));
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
        let (mut caster, mut weapon) = (None, None);
        let mut pack_casters = Vec::new();
        // Casters not yet appraised, whose wield requirements aren't known: after the rest.
        let mut unread_casters = Vec::new();
        let mut stowed = Vec::new();
        let mut mana_sources = Vec::new();
        let mut restoratives = Vec::new();
        let in_pack = |w: &pyreal_client_model::weenie::Weenie| {
            let holder = w.pwd.container_id;
            holder == Some(me)
                || holder
                    .is_some_and(|c| world.weenie(c).and_then(|c| c.pwd.container_id) == Some(me))
        };
        for (id, w) in world.tables.weenies.iter() {
            let t = w.inq_type();
            if w.pwd.wielder_id == Some(me) {
                let mana = mana_of(world, id);
                equipped.push(Item {
                    id: id.0,
                    name: w.pwd.name.clone(),
                    item_type: t,
                    mana,
                    appraised: appraised_of(view, table, id, true),
                    unenchantable: unenchantable(world, id),
                });
                if t & item_type::CASTER != 0 {
                    caster = Some(id.0);
                } else if t & item_type::WEAPON != 0 {
                    weapon = Some(id.0);
                }
            } else if in_pack(w) {
                if t & item_type::CASTER != 0 {
                    match may_wield(view.appraisal(id).as_ref()) {
                        Some(true) => pack_casters.push(id.0),
                        Some(false) => {}
                        None => unread_casters.push(id.0),
                    }
                } else if t & item_type::WEAPON != 0 {
                    stowed.push(Item {
                        id: id.0,
                        name: w.pwd.name.clone(),
                        item_type: t,
                        mana: mana_of(world, id),
                        appraised: appraised_of(view, table, id, false),
                        unenchantable: unenchantable(world, id),
                    });
                }
                if let Some(r) = restorative_of(world, id, w) {
                    restoratives.push(r);
                }
                if t & item_type::MANASTONE != 0 {
                    mana_sources.push(ManaSource {
                        id: id.0,
                        name: w.pwd.name.clone(),
                        mana: crate::reads::int(world, id, 107).and_then(|m| u32::try_from(m).ok()),
                    });
                }
            }
        }
        pack_casters.extend(unread_casters);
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
            specialized,
            restoratives,
            kit_rules,
            book,
            skills,
            effects,
            components,
            components_required: world.are_spell_components_required(),
            equipped,
            caster,
            weapon,
            pack_casters,
            stowed,
            mana_sources,
            mana,
            stance,
            fighting,
            busy: world.magic.busy_count > 0,
            items_ready: world.ready_for_inventory_request().is_ok(),
        })
    }
}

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
    })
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
        Command::Appraise(id) => ("act.appraise", Value::map().with("id", id)),
        Command::Wield(id) => ("items.wield", Value::map().with("id", id)),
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
        Command::Take { item, container } => (
            "items.move",
            Value::map().with("id", item).with("container", container),
        ),
        Command::Join { item, target } => (
            "items.merge",
            Value::map().with("id", item).with("target", target),
        ),
        Command::Salvage(items) => ("items.salvage", Value::map().with("ids", ids(&items))),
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
        | Command::Jump { .. }
        | Command::UseNamed { .. }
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

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use pyreal_assets::tables::SpellBase;
    use pyreal_automation::{Clock, FakeClock, Log, Method, Vital, VitalEffect, Vitals, WallTime};
    use pyreal_plugin_api::{BotFeature, Value};

    use super::{follow_settings, heal_settings, may_wield, vital_spell_of, Native, NATIVE, WHERE};
    use crate::peers::PeerMessage;

    fn native() -> Native {
        let clock: Arc<dyn Clock> = Arc::new(FakeClock::new(WallTime {
            unix_ms: 1_796_040_000_000,
            utc_offset_secs: 0,
        }));
        Native::with(clock, Log::in_memory(), "Alba", None)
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
        assert_eq!(vtank_option(" enablenav "), Some(BotFeature::Follow));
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
}
