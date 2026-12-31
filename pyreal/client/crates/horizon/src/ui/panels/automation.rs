//! What every automation window reads of the run controller, and what they ask of it.
//!
//! Horizon only draws: the run controller fills an [`AutomationView`] (each feature's switch and
//! what it is doing, where the run stands) and takes the player's [`AutomationRequest`]s
//! ([`Automation::take_requests`]). The RynthAi windows, the Travel window, the Low-Power card and
//! the HUD's Stop All and Panic keys go through it. Nothing here runs a feature.

pub mod combat;
pub mod loot;
pub mod metas;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use pyreal_automation::rynth_sort::screen::{Screen, ScreenAsk};
use pyreal_automation::rynth_sort::SortSettings;
use pyreal_plugin_api::{gate, BotFeature, Gate, GateContext};

use super::{WindowId, Windows};
use crate::ui::game::GameState;

pub use combat::{
    CombatPage, CombatRequest, HuntAsk, HuntView, PetsAsk, ReachAsk, ReachView, RuleView,
    SafeChoice, SafeView, WeaponPick,
};
pub use loot::{LootAsk, LootView};
pub use metas::{
    MetaCmd, MetaEditView, MetaRequest, MetaResult, MetaRule, MetaRuleDto, MetaScheduleCmd,
    MetaScheduleRule, MetaScheduleView, MetaState, MetasView,
};

impl Windows {
    /// Ask the run controller to do one of the `/ra` words, as if it were typed.
    pub(in crate::ui::panels) fn automation_word(&mut self, words: &[&str]) {
        self.automation.request(AutomationRequest::Word(
            words.iter().map(|w| (*w).to_owned()).collect(),
        ));
    }
}

/// What the run controller says of one feature.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FeatureView {
    /// The player's switch for it.
    pub on: bool,
    /// What it is doing now, while it runs.
    pub doing: Option<String>,
    /// What stops it working now, while it is on.
    pub problem: Option<String>,
    /// How long what it uses lasts, after what it is doing on the Low-Power card.
    pub supplies: Option<String>,
    /// What it can't do and why, and the rest of its detail.
    pub notes: Vec<String>,
    /// The plugin running it or that turned it on, and what that plugin says it is doing.
    pub holder: Option<String>,
    /// A plugin runs it: its switch is held until the plugin lets go.
    pub held: bool,
}

/// Where the run stands.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum RunState {
    /// Nothing is on.
    #[default]
    Off,
    Running,
    /// Running, but waiting while the player has the controls.
    HeldByControls,
    /// Running, but waiting until the player is back at the keyboard.
    HeldAway,
    /// Paused by the player.
    Paused,
    /// Stopped by the world's rules, Stop All, Panic or the watchdog, with nothing left on.
    Stopped,
}

impl RunState {
    /// Something is on, or a stop is still to be read.
    #[must_use]
    pub const fn is_on(self) -> bool {
        !matches!(self, Self::Off)
    }

    /// Running, held or not.
    #[must_use]
    pub const fn runs(self) -> bool {
        matches!(self, Self::Running | Self::HeldByControls | Self::HeldAway)
    }
}

/// One timed command as the Timed Commands window shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TimedRow {
    pub command: String,
    pub seconds: u32,
    pub first_after: u32,
    pub enabled: bool,
    pub macro_only: bool,
    /// When it runs next, in words.
    pub next: String,
}

/// Whether a worn item's magic is on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum GearState {
    #[default]
    Unknown,
    On,
    Off,
}

/// One worn item as the Active Gear window shows it, in words.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GearRow {
    pub name: String,
    pub slot: String,
    pub state: GearState,
    /// Why its magic is on, off or not known; empty with nothing to say.
    pub reason: String,
    pub mana: String,
    /// Its mana is under a quarter.
    pub mana_low: bool,
    pub time_left: String,
    /// Its mana lasts under half an hour.
    pub time_short: bool,
    /// How many of its spells are on.
    pub spells: String,
    /// Its spells by name, and whether each is on.
    pub spell_list: Vec<(String, bool)>,
}

/// The Active Gear window's facts.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GearView {
    pub rows: Vec<GearRow>,
    /// The line over the list; empty until the gear is first read.
    pub summary: String,
    /// The player's enchantments can be read.
    pub readable: bool,
    /// Check Items under way: how many are asked, of how many.
    pub checking: Option<(usize, usize)>,
}

/// One kit as the Crafting window's table shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KitRow {
    pub name: String,
    pub can_make: u32,
    /// What the pack holds for it, in words.
    pub parts: String,
    /// Each combine's chance in words, and whether it is under the floor.
    pub chances: Vec<(String, bool)>,
    /// Why no combine can go now, empty when one can.
    pub blocked: String,
}

/// The tinkering calculator's benches, in its tab order.
pub const TINKER_BENCHES: [&str; 6] = ["Armor", "Melee", "Missile", "Caster", "Jewelry", "Items"];

/// One salvage the bench applies, as the calculator's table shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TinkerRow {
    /// The salvage's material id, as `/ra tinker count` takes it.
    pub material: u32,
    pub name: String,
    pub effect: String,
    /// Repeatable, so the count goes up to 10; otherwise it is on or off.
    pub tink: bool,
    pub imbue: bool,
    pub count: u32,
    /// The full bags of it in the pack.
    pub bags: u32,
}

/// One of the bench's items in the pack.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TinkerItemRow {
    pub id: u32,
    pub name: String,
    /// Its workmanship and tinks, in words.
    pub about: String,
    /// Its tinks are not known until it is assessed.
    pub unassessed: bool,
}

/// One planned application: what, at how many tinks, with which bag, and its chance or why it
/// has none.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TinkerStepRow {
    pub name: String,
    pub tinks: u32,
    pub bag: String,
    pub chance: String,
    /// It has no chance.
    pub blocked: bool,
    /// Its chance is under Min Chance, so Apply leaves it out.
    pub under: bool,
}

/// The Crafting window's tinkering calculator.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TinkerView {
    /// The bench, by its place in [`TINKER_BENCHES`].
    pub bench: usize,
    pub items: Vec<TinkerItemRow>,
    pub item: Option<usize>,
    pub rows: Vec<TinkerRow>,
    pub steps: Vec<TinkerStepRow>,
    /// The chance the whole plan works, in a sentence; empty with one step or none.
    pub all: String,
    /// The bench's skills, in words.
    pub skills: String,
    /// Assessments still to ask.
    pub assessing: usize,
    /// Min Chance: Apply tries no step under it.
    pub floor: u32,
    /// Tinkering goes, what it does and how the last run went.
    pub running: bool,
    pub status: String,
    pub last: String,
    /// Why Apply can't be used now, empty when it can.
    pub apply_off: String,
}

/// RynthSuite's Crafting window: Auto-confirm crafting, Make Kits and the tinkering calculator.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CraftingView {
    pub auto_confirm: bool,
    pub percent: u32,
    /// What Auto-confirm crafting is doing, and how many it said Yes to this session.
    pub confirm_status: String,
    pub confirmed: u32,
    pub floor: u32,
    pub count: u32,
    pub kits: Vec<KitRow>,
    pub running: bool,
    pub status: String,
    pub last: String,
    /// The run is going, so kits are not made by hand.
    pub run_on: bool,
    pub when_low: bool,
    pub below: u32,
    pub up_to: u32,
    pub auto_status: String,
    pub tinker: TinkerView,
}

/// One Trade Shop listing as its window shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TradeShopRow {
    pub label: String,
    pub price: u64,
    /// For sale; off, listed but not sold.
    pub enabled: bool,
    /// The ways to pay it, in words.
    pub pays: String,
    /// For a text listing, who holds it.
    pub held_by: String,
}

/// The Trade Shop's sale waiting for the player's Accept Sale.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TradeShopSale {
    pub buyer: String,
    pub item: String,
    pub price: u64,
    /// The ways to pay it, in words.
    pub price_words: String,
    pub paid: String,
    /// A text listing, handed over by the player after the trade.
    pub text_listing: bool,
}

/// RynthSuite's Trade Shop window.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TradeShopView {
    pub on: bool,
    pub status: String,
    pub sale: Option<TradeShopSale>,
    pub text_listings: bool,
    pub confirm_each_sale: bool,
    pub rows: Vec<TradeShopRow>,
    pub take_pyreals: bool,
    pub take_notes: bool,
    pub take_keys: bool,
    pub pyreals_per_key: u64,
    /// What it takes, in words.
    pub rates_line: String,
    pub advertise: bool,
    /// The channel's place in the window's list: Trade, General, LFG, Roleplay, Society, Local.
    pub channel: usize,
    pub advertise_minutes: u32,
    pub prefix: String,
    /// The last sales, newest last.
    pub sales: Vec<String>,
    /// Why the world doesn't allow the shop, or its adverts.
    pub refused: Option<String>,
    pub adverts_refused: Option<String>,
}

/// What the run controller hands the windows each frame. The gate is not here: each window reads
/// it from the world's policy with [`AutomationView::gate_context`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AutomationView {
    /// Each feature's switch and what it is doing; a feature not here is off.
    pub features: BTreeMap<BotFeature, FeatureView>,
    /// The features automation's own stop turned off, while nothing runs: Start turns them on.
    pub waiting: BTreeSet<BotFeature>,
    /// The meta is on again with Start too.
    pub meta_waits: bool,
    /// Where the run stands.
    pub run: RunState,
    /// The run's one line: what it does, or why it paused or stopped. The Low-Power card shows it.
    pub run_line: String,
    /// The activity the controller gave the turn, by its id, and what it says it does.
    pub turn: Option<(String, Option<String>)>,
    /// The player killer status and session time the gate is asked with.
    pub gate_context: GateContext,
    /// Auto-Combat's rules, ranges and hunt.
    pub combat: CombatPage,
    /// Auto-Loot's settings.
    pub loot: Option<LootView>,
    /// Auto-Heal's lines, for the RynthAi panel's Recharge drawer.
    pub recharge: Option<RechargeView>,
    /// Auto-Buff's profiles, for the RynthAi panel's Loaded files drawer.
    pub buffs: Option<BuffsView>,
    /// The meta, while a character is in the world.
    pub metas: Option<MetasView>,
    /// Level VIII scroll crafting, while a character is in the world.
    pub scribe: Option<super::scribe::ScribeView>,
    /// The character's named settings profiles, while it has a settings folder.
    pub profiles: Option<NamedRow>,
    /// The named layouts, while the character has a settings folder.
    pub layouts: Option<NamedRow>,
    /// The engine's settings the RynthSuite Settings window edits, each by its name and as the
    /// engine words it; empty with no character.
    pub knobs: BTreeMap<&'static str, String>,
    /// The Mini Remote's pet line, while a character is in the world.
    pub pet: Option<PetRemoteView>,
    /// RynthSuite's Timed Commands: this character's list, this server's and every character's.
    pub timed: [Vec<TimedRow>; 3],
    /// RynthSuite's Active Gear window, once a character is in the world.
    pub gear: Option<GearView>,
    /// The Dirty Fighting window's line on how the rotation stands, while it is open.
    pub dirty_fighting: Option<String>,
    /// RynthSuite's Camp, once a character is in the world.
    pub camp: Option<CampView>,
    /// The Out of components window: the spell passed over, and what is done instead.
    pub cast_warning: Option<(String, String)>,
    /// RynthSuite's Crafting window, once a character is in the world.
    pub crafting: Option<CraftingView>,
    /// RynthSuite's Trade Shop window, once a character is in the world.
    pub trade_shop: Option<TradeShopView>,
    /// RynthSort's window, while it is open with a character in the world.
    pub sort: Option<Arc<Screen>>,
    /// RynthSort's settings, once a character is in the world.
    pub sort_settings: Option<SortSettingsView>,
    /// RynthSort's Auto-sort is on: it owns the packs, and Loot Sorting moves nothing by itself.
    pub auto_sort: bool,
    /// RynthSort is moving items.
    pub sort_moving: bool,
}

/// RynthSort's settings as RynthSuite Settings shows them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SortSettingsView {
    pub auto: bool,
    pub settle_secs: u32,
    pub gap_ms: u32,
    pub sort_in_combat: bool,
    pub order_in_packs: bool,
    pub kind_first: bool,
    pub hold_mins: u32,
    pub handy_front: bool,
}

impl From<&SortSettings> for SortSettingsView {
    fn from(s: &SortSettings) -> Self {
        Self {
            auto: s.auto,
            settle_secs: s.settle_secs,
            gap_ms: s.gap_ms,
            sort_in_combat: s.sort_in_combat,
            order_in_packs: s.order_in_packs,
            kind_first: s.kind_first,
            hold_mins: s.hold_mins,
            handy_front: s.handy_front,
        }
    }
}

/// RynthSuite's Camp as its key and its window show it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CampView {
    /// Camping, starting, or waiting for its dungeon after a death.
    pub on: bool,
    /// It stands on its spot.
    pub holding: bool,
    pub in_dungeon: bool,
    pub landblock: u16,
    /// What it is doing, and why.
    pub status: String,
    pub detail: String,
    pub spots: Vec<CampSpotView>,
    pub spawn_points: usize,
    pub sightings: u32,
    /// The dungeon's map is loaded.
    pub map: bool,
    /// Where the spots are kept.
    pub path: String,
}

/// A spot of the dungeon in the Camp window's list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CampSpotView {
    /// What `/ra camp forget` calls it.
    pub id: String,
    pub label: String,
    pub marked: bool,
    /// Camp holds it, or walks to it.
    pub chosen: bool,
    /// Other players within Empty Radius of it.
    pub players: usize,
    /// It couldn't be walked to this session.
    pub unreachable: bool,
    /// Meters from the character.
    pub distance: u32,
    pub note: String,
}

/// The Mini Remote's pet line.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PetRemoteView {
    /// The character's pet out.
    pub out: Option<PetOutView>,
    /// The next combat essence by name, and "Out", "Healing", "Ready" or "Empty".
    pub line: Option<(String, String)>,
    /// Auto-Combat summons combat pets.
    pub summon: bool,
}

/// The character's pet out, for the Mini Remote.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PetOutView {
    pub name: String,
    /// The seconds it has left and its whole lifespan, once its appraisal told them.
    pub left: Option<u32>,
    pub lifespan: Option<u32>,
    /// The seconds since it was first seen.
    pub out_for: u32,
}

/// What the player asked of the run controller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AutomationRequest {
    Pause,
    Resume,
    /// Stop every activity (Stop All, or the Stop All Automation key).
    StopAll,
    /// Stop everything and put the character at peace (the Panic key).
    Panic,
    /// The player turned a feature's switch on or off.
    Switch {
        feature: BotFeature,
        on: bool,
    },
    /// A setting of Auto-Loot's.
    Loot(LootAsk),
    /// A control for the meta.
    Meta(MetaRequest),
    /// A setting of Auto-Heal's.
    Recharge(RechargeAsk),
    /// Cast every buff again now, or stop doing so.
    Rebuff(bool),
    /// Cast the buffs of this profile.
    BuffProfile(String),
    /// A file menu or list of the RynthAi panel's Loaded files drawer.
    Named(NamedKind, NamedAct),
    /// A change in the Items window's lists.
    Items(super::item_rules::ItemsAsk),
    /// A setting of the engine's by its name (see [`AutomationView::knobs`]), and the value.
    Knob(&'static str, String),
    /// One of the `/ra` words, done as if typed: about what is selected or carried.
    Word(Vec<String>),
    /// Identify the worn items again: the Active Gear window's Check Items.
    CheckGear,
    /// The Out of components window's OK.
    CloseCastWarning,
    /// Open the plugin panel (`/plugin`), which lists the plugins.
    PluginPanel,
    /// Start on the Navigation window: its route walked, with RynthSuite running.
    NavStart,
    /// A change made in RynthSort's window.
    Sort(ScreenAsk),
    /// End Navigation: Hunting a route off, with no route or patrol kept.
    EndNavigation,
}

/// A row of the RynthAi panel's Loaded files drawer, whose files have a file menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NamedKind {
    /// The character's whole settings, by name.
    Profile,
    /// The routes.
    Nav,
    /// The loot profiles.
    Loot,
    /// The metas.
    Meta,
    /// The buff profiles.
    Buffs,
    /// The HUD's and the panel's layout, by name.
    Layout,
}

/// What a Loaded files row's menu or list asks for its file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NamedAct {
    /// Use the file of this name (profiles and layouts; the others have their own asks).
    Choose(String),
    /// Write the one in use to its file.
    Save,
    /// Save the one in use under another name, replacing a file of that name when `replace`.
    SaveAs { name: String, replace: bool },
    /// Start a new one of this name.
    New(String),
    /// Rename the one in use.
    Rename(String),
    /// Move the one in use to the Deleted folder beside it.
    Delete,
    /// Read the one in use again from its file.
    Reload,
    /// Open the row's folder in the system's file window.
    OpenFolder,
    /// Make a new profile of a RynthAi or VTank one: the file's name, and its text or why it
    /// could not be read.
    Import {
        file: String,
        text: Result<String, String>,
    },
}

/// The named files of a Loaded files row the host keeps (profiles, layouts), and the one in use.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NamedRow {
    pub items: Vec<String>,
    pub chosen: Option<String>,
}

/// Auto-Heal's settings as they are in force.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RechargeView {
    /// Each line in percent (`recovery_retry_ms` in milliseconds), by its name in the character's
    /// file.
    pub lines: Vec<(&'static str, u32)>,
    /// With the failsafe, Lifestone Recall is cast too.
    pub failsafe_recall: bool,
    /// Held recharges (Replenish Vitals off): health, stamina and mana.
    pub held: [bool; 3],
}

/// The vitals Replenish Vitals switches, as [`RechargeAsk::Hold`] names them.
pub const RECHARGE_VITALS: [&str; 3] = ["health", "stamina", "mana"];

/// What the Recharge drawer asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RechargeAsk {
    /// The line of this name in the character's file, in percent (`recovery_retry_ms` in
    /// milliseconds).
    Line(&'static str, u32),
    FailsafeRecall(bool),
    /// Hold the recharge (true) for `health`, `stamina`, `mana` or `all`, or recharge again.
    Hold(&'static str, bool),
}

/// Auto-Buff's buff profiles.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BuffsView {
    /// The names to choose from.
    pub profiles: Vec<String>,
    /// The one in use.
    pub chosen: String,
}

/// The view, the requests waiting, the character's Low-Power switch and the away report.
#[derive(Debug, Default)]
pub struct Automation {
    pub view: AutomationView,
    requests: Vec<AutomationRequest>,
    path: Option<PathBuf>,
    loaded_for: Option<String>,
    /// Low-Power Mode turns on by itself while Pyreal isn't the active window: the Low-Power
    /// Background Mode switch.
    pub low_power_switch: bool,
    /// The player's changes to Auto-Combat's rules and hunt, oldest first.
    combat_requests: Vec<CombatRequest>,
    /// The While You Were Away report to show, and whether its window is to open.
    pub report: Option<super::away_report::AwayReportView>,
    pub open_report: bool,
}

/// The file, in the settings folder, that keeps the character's Low-Power switch.
#[must_use]
pub fn file_name(address: &str, name: &str) -> String {
    let safe = |t: &str| -> String {
        t.chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect()
    };
    format!("horizon-automation-{}-{}.txt", safe(address), safe(name))
}

/// A file's `lowpower yes|no`: the Low-Power switch, off when it is missing.
#[must_use]
pub fn parse_low_power(text: &str) -> bool {
    text.lines().any(|l| {
        let mut f = l.split('\t');
        f.next() == Some("lowpower") && f.next().is_some_and(|v| v.trim() == "yes")
    })
}

impl Automation {
    /// Queue a request for the run controller.
    pub fn request(&mut self, r: AutomationRequest) {
        self.requests.push(r);
    }

    /// The requests since the last call, oldest first.
    pub fn take_requests(&mut self) -> Vec<AutomationRequest> {
        std::mem::take(&mut self.requests)
    }

    /// The requests waiting, for tests.
    #[must_use]
    pub fn requests(&self) -> &[AutomationRequest] {
        &self.requests
    }

    /// The changes to Auto-Combat's rules and hunt since the last call.
    pub fn take_combat_requests(&mut self) -> Vec<CombatRequest> {
        std::mem::take(&mut self.combat_requests)
    }

    /// Queue a change to Auto-Combat's rules or hunt.
    pub fn combat_request(&mut self, r: CombatRequest) {
        self.combat_requests.push(r);
    }

    /// The combat requests waiting, for tests.
    #[must_use]
    pub fn combat_requests(&self) -> &[CombatRequest] {
        &self.combat_requests
    }

    /// Read the Low-Power switch of character `name` on the world at `address`, once per
    /// character. Whether it was read now.
    pub fn load_for(&mut self, dir: Option<&Path>, address: &str, name: &str) -> bool {
        let key = format!("{address}|{name}");
        if name.is_empty() || self.loaded_for.as_deref() == Some(key.as_str()) {
            return false;
        }
        self.path = dir.map(|d| d.join(file_name(address, name)));
        let text = self
            .path
            .as_ref()
            .and_then(|p| pyreal_client_runtime::platform::files::read_to_string(p).ok());
        self.low_power_switch = text.as_deref().is_some_and(parse_low_power);
        self.loaded_for = Some(key);
        true
    }

    fn save(&self) {
        let Some(path) = &self.path else {
            return;
        };
        let text = if self.low_power_switch {
            "lowpower\tyes\n"
        } else {
            "lowpower\tno\n"
        };
        let written = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(path, text));
        if let Err(e) = written {
            tracing::warn!("the Low-Power switch was not kept: {e}");
        }
    }

    /// The While You Were Away report to show, and open its window.
    pub fn show_report(&mut self, report: Option<super::away_report::AwayReportView>) {
        self.report = report;
        self.open_report = true;
    }

    /// Tick or untick the Low-Power switch, kept for the character.
    pub fn set_low_power_switch(&mut self, on: bool) {
        if on != self.low_power_switch {
            self.low_power_switch = on;
            self.save();
        }
    }
}

/// The gate for `feature` on this world.
#[must_use]
pub fn feature_gate(state: &GameState, ctx: &GateContext, feature: BotFeature) -> Gate {
    gate(
        &state.world_policy,
        &state.policy_origin,
        feature,
        None,
        ctx,
    )
}

/// What a running feature is doing.
pub const OK: u32 = 0xFF7C_C47A;
/// At the keyboard, and what a running feature is doing that the player should see.
pub const AT: u32 = 0xFFE6_B45A;
pub const NO: u32 = 0xFFE0_6A58;
/// The `[Meta]` tag's colour.
pub const META: u32 = 0xFFD7_A8FF;

impl Windows {
    /// Read the character's Low-Power switch when a character comes in.
    pub fn follow_automation(&mut self, dir: Option<&Path>, address: &str, name: &str) {
        self.automation.load_for(dir, address, name);
    }

    /// The While You Were Away report opens when the run controller asked for it.
    pub fn follow_away_report(&mut self, now: f64) {
        if std::mem::take(&mut self.automation.open_report) {
            self.open(WindowId::AwayReport, now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{file_name, parse_low_power};

    #[test]
    fn the_low_power_line_reads_back_and_an_older_file_keeps_it() {
        assert!(parse_low_power("lowpower\tyes\n"));
        assert!(!parse_low_power("lowpower\tno\n"));
        // A file the Automation window wrote keeps the player's choice.
        assert!(parse_low_power(
            "place\t120\t80\nshown\tyes\ntab\t4\nlowpower\tyes\n"
        ));
        assert!(!parse_low_power("place\t120\t80\nshown\tyes\n"));
        assert_eq!(
            file_name("127.0.0.1:9000", "Sir Tester"),
            "horizon-automation-127_0_0_1_9000-Sir_Tester.txt"
        );
    }
}
