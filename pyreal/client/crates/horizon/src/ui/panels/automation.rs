//! The Automation window, and what the chat window's Automation tab reads.
//!
//! The window has eight tabs: Play Assistance, Buff Others, Shop and Auto-Combat list their
//! features as rows, Metas runs a VTank or RynthAi meta ([`metas`]), Command Buttons holds the player's buttons ([`super::command_buttons`]),
//! Server Rules lists every feature with what the world allows of it, and Log shows what ran. Each row's state comes from the policy gate ([`pyreal_plugin_api::gate`])
//! against the world's policy and where it came from ([`GameState::world_policy`],
//! [`GameState::policy_origin`]), and reads Unknown when the gate allows a feature only because no
//! rule the world published covers it ([`pyreal_plugin_api::published_rule`]). While anything runs
//! the chat window has an Automation tab ([`crate::ui::chat`]) with the log and the Pause glyph.
//!
//! Horizon only draws: the run controller fills an [`AutomationView`] (each feature's switch and
//! what it is doing, where the run stands, the log) and takes the player's [`AutomationRequest`]s
//! ([`Automation::take_requests`]). Nothing here runs a feature.

pub mod combat;
pub mod files;
pub mod loot;
pub mod metas;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use pyreal_client_contract::UiRequest;
use pyreal_plugin_api::{
    gate, published_rule, BotFeature, Gate, GateContext, PolicyOrigin, PolicySource,
};

use super::{WindowId, Windows};
use crate::art::Family;
use crate::draw::Rect;
use crate::ui::game::GameState;
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Align, Painter, TextStyle};
use crate::ui::Outcome;

pub use combat::{
    CombatPage, CombatRequest, HuntAsk, HuntView, RuleView, SafeChoice, SafeView, WeaponPick,
};
pub use loot::{LootAsk, LootView, RuleLine, SellAsk, SellView};
pub use metas::{MetaRequest, MetaRule, MetaState, MetasView};

/// The window's tabs, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    PlayAssistance,
    BuffOthers,
    Shop,
    AutoCombat,
    Metas,
    CommandButtons,
    ServerRules,
    Log,
}

impl Tab {
    pub const ALL: [Self; 8] = [
        Self::PlayAssistance,
        Self::BuffOthers,
        Self::Shop,
        Self::AutoCombat,
        Self::Metas,
        Self::CommandButtons,
        Self::ServerRules,
        Self::Log,
    ];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::PlayAssistance => "Play Assistance",
            Self::BuffOthers => "Buff Others",
            Self::Shop => "Shop",
            Self::AutoCombat => "Auto-Combat",
            Self::Metas => "Metas",
            Self::CommandButtons => "Command Buttons",
            Self::ServerRules => "Server Rules",
            Self::Log => "Log",
        }
    }

    /// The features a tab has a row for; none for Command Buttons, Server Rules and Log.
    #[must_use]
    pub const fn features(self) -> &'static [BotFeature] {
        use BotFeature::{
            BuffBot, BuffBotAdvertise, BuffBotAi, Combat, CombatRoam, CombatRoute,
            CombatUnattended, Follow, Loot, SelfBuff, Shop, ShopAdvertise, ShopAi, VendorTrip,
            Vitals,
        };
        match self {
            Self::PlayAssistance => &[SelfBuff, Vitals, Loot, VendorTrip, Follow],
            Self::BuffOthers => &[BuffBot, BuffBotAi, BuffBotAdvertise],
            Self::Shop => &[Shop, ShopAi, ShopAdvertise],
            Self::AutoCombat => &[Combat, CombatRoute, CombatRoam, CombatUnattended],
            Self::Metas | Self::CommandButtons | Self::ServerRules | Self::Log => &[],
        }
    }

    const fn index(self) -> usize {
        self as usize
    }

    /// Its number in the character's file, kept from before Command Buttons and Metas were tabs.
    #[must_use]
    pub const fn saved(self) -> usize {
        match self {
            Self::PlayAssistance => 0,
            Self::BuffOthers => 1,
            Self::Shop => 2,
            Self::AutoCombat => 3,
            Self::ServerRules => 4,
            Self::Log => 5,
            Self::CommandButtons => 6,
            Self::Metas => 7,
        }
    }

    /// The tab saved as `n`.
    #[must_use]
    pub fn from_saved(n: usize) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.saved() == n)
    }
}

/// Whether a feature has anything behind its switch in this version: every one has. A feature
/// whose switch comes before its engine side is listed here, and its switch is greyed.
#[must_use]
pub const fn built(_feature: BotFeature) -> bool {
    true
}

/// The tooltip of the AI row's button to the Connect Claude window.
pub const CLAUDE_TIP: &str =
    "Opens Connect Claude, where you paste your own Claude API key and set its limits.";

/// The tooltip of a switch with nothing behind it yet.
pub const NOT_BUILT_TIP: &str = "This feature isn't in this version of Pyreal yet, so its switch \
     does nothing.";

/// What a feature does, under its name on its row.
#[must_use]
pub const fn description(feature: BotFeature) -> &'static str {
    match feature {
        BotFeature::SelfBuff => "Keeps your own buffs up and casts each again before it ends.",
        BotFeature::Vitals => "Heals you and restores mana and stamina when they run low.",
        BotFeature::Loot => "Loots your own kills by your Keep marks and your loot profile.",
        BotFeature::VendorTrip => "Sells Junk-marked items at the nearest vendor and walks back.",
        BotFeature::Follow => "Follows a leader and helps with heals and buffs.",
        BotFeature::Macros => "Sends a chat command again and again.",
        BotFeature::BuffBot => "Casts buffs on players who ask for them.",
        BotFeature::BuffBotAi => "Answers players' tells with AI on your own key.",
        BotFeature::BuffBotAdvertise => "Says in town now and then that you are buffing.",
        BotFeature::Shop => "Sells your stock to players by trade at your prices.",
        BotFeature::ShopAi => "Answers buyers' tells with AI on your own key.",
        BotFeature::ShopAdvertise => "Says in town now and then what you are selling.",
        BotFeature::MultiClient => "Plays several of your characters at once.",
        BotFeature::Combat => "Fights the monsters near you by your monster rules.",
        BotFeature::CombatRoute => "Follows a route and fights what it meets.",
        BotFeature::CombatRoam => "Roams an area and fights what it finds.",
        BotFeature::CombatUnattended => "Goes on hunting when you leave the keyboard.",
    }
}

/// What the run controller says of one feature.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FeatureView {
    /// The player's switch for it.
    pub on: bool,
    /// What it is doing now, on its row, while it runs.
    pub doing: Option<String>,
    /// What it is doing is a problem, drawn in the warning colour.
    pub warning: bool,
    /// Its settings ("Profile Standard. Rebuff 5 minutes before a buff ends."), in its row's info
    /// tooltip while it is on; a line each.
    pub detail: Option<String>,
    /// What stops it working now: its row's one warning line, while it is on.
    pub problem: Option<String>,
    /// How long what it uses lasts: in its row's info tooltip, after what it is doing on the
    /// Low-Power card.
    pub supplies: Option<String>,
    /// What it can't do and why, and the rest of its detail: its row's info tooltip.
    pub notes: Vec<String>,
    /// The plugin running it or that turned it on, and what that plugin says it is doing.
    pub holder: Option<String>,
    /// A plugin runs it: its switch is held, greyed, until the plugin lets go.
    pub held: bool,
    /// Buttons on its row that stay pressed in, while it is on (Auto-Heal's hold on each vital).
    pub toggles: Vec<RowToggle>,
    /// The feature that keeps it on ("Auto-Combat", "the meta"): a link mark in place of its
    /// switch, and "for Auto-Combat" by its name.
    pub kept_for: Option<String>,
    /// Why the meta rests it, its status line: "Resting: the meta's state Sell turned fighting off."
    pub resting: Option<String>,
}

/// A button on a feature's row that stays pressed in until pressed again.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RowToggle {
    pub label: String,
    /// Pressed in.
    pub on: bool,
    /// Its tooltip.
    pub tip: String,
}

/// Where the run stands, for the chat window's Automation tab.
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
    /// Something is on, or a stop is still to be read: the Automation tab shows.
    #[must_use]
    pub const fn is_on(self) -> bool {
        !matches!(self, Self::Off)
    }

    /// Running, held or not: the glyph pauses.
    #[must_use]
    pub const fn runs(self) -> bool {
        matches!(self, Self::Running | Self::HeldByControls | Self::HeldAway)
    }
}

/// How a log line reads.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LogKind {
    #[default]
    Plain,
    /// A pause or a stop, and why: amber.
    Stop,
    /// Something the world's rules refused: red.
    Refusal,
}

/// One line of the Log tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogLine {
    /// When, in seconds since 1970.
    pub at: u64,
    pub kind: LogKind,
    pub text: String,
    /// Routine detail: shown here, left off the chat's Automation tab.
    pub routine: bool,
}

/// What the run controller hands the window each frame. The gate is not here: each row reads it
/// from the world's policy with [`AutomationView::gate_context`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AutomationView {
    /// Each feature's switch and what it is doing; a feature not here is off.
    pub features: BTreeMap<BotFeature, FeatureView>,
    /// Where the run stands.
    pub run: RunState,
    /// While the player holds the controls, when they last acted, on the engine's clock: it
    /// changes with each action, and the hold ends
    /// [`pyreal_plugin_api::pace::PLAYER_YIELD_SECS`] after it.
    pub held_since: Option<std::time::Duration>,
    /// How much of that hold is left, on the engine's clock.
    pub held_left: Option<std::time::Duration>,
    /// The run's one line: what it does, or why it paused or stopped. The Low-Power card shows it.
    pub run_line: String,
    /// The Log tab's lines, oldest first.
    pub log: Vec<LogLine>,
    /// How many older lines were left out before them.
    pub log_dropped: usize,
    /// The player killer status and session time the gate is asked with.
    pub gate_context: GateContext,
    /// The Auto-Combat tab's own parts.
    pub combat: CombatPage,
    /// Buff Others' page, under its row.
    pub buff_others: Option<super::buff_others::BuffOthersView>,
    /// The Shop's page, under its row.
    pub shop: Option<super::shop::ShopView>,
    /// Auto-Loot's settings, under its row.
    pub loot: Option<LootView>,
    /// Auto-Sell's settings, under its row.
    pub sell: Option<SellView>,
    /// The Metas tab's content, while a character is in the world.
    pub metas: Option<MetasView>,
}

/// What the player asked of the run controller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AutomationRequest {
    Pause,
    Resume,
    /// End the player's hold now (the Automation tab's Go).
    HandBack,
    /// Stop every activity (Stop All, or the Stop All Automation key).
    StopAll,
    /// Stop everything and put the character at peace (the Panic key).
    Panic,
    /// The player turned a feature's switch on or off.
    Switch {
        feature: BotFeature,
        on: bool,
    },
    /// The player pressed a toggle on a feature's row in or out, by its place on the row.
    Toggle {
        feature: BotFeature,
        index: u8,
        on: bool,
    },
    /// A control on the Buff Others page.
    BuffOthers(BuffOthersAsk),
    /// A control on the Shop page.
    Shop(super::shop::ShopAsk),
    /// A setting on Auto-Loot's row.
    Loot(LootAsk),
    /// A setting on Auto-Sell's row.
    Sell(SellAsk),
    /// A control on the Metas tab.
    Meta(MetaRequest),
}

/// What the Buff Others page asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BuffOthersAsk {
    /// Take requests where the character stands now.
    SetPostHere,
    /// One request per player in this many minutes.
    Cooldown(u32),
    /// The line holds at most this many.
    LineMax(u32),
    FriendsFirst(bool),
    /// Advertise this often, in minutes.
    AdvertiseMinutes(u32),
    /// The advert's own words; empty for the line made from the profiles.
    Advert(String),
}

/// The window's state: the view, the requests waiting, the tab and the window's place for the
/// character.
#[derive(Debug, Default)]
pub struct Automation {
    pub view: AutomationView,
    requests: Vec<AutomationRequest>,
    pub tab: Tab,
    scroll: f32,
    /// The player scrolled the Log up from its newest line.
    log_scrolled_up: bool,
    path: Option<PathBuf>,
    loaded_for: Option<String>,
    /// Where the window stood for this character, in layout units, and whether it was open.
    pub place: Option<(f32, f32)>,
    pub shown: bool,
    /// The Log tab's switch: Low-Power Mode turns on by itself while Auto-Buff, Buff Others, the
    /// Shop or unattended Auto-Combat runs and the window isn't the active one.
    pub low_power_switch: bool,
    /// The window's controls this frame by name, for tests.
    pub controls: Vec<(String, Rect)>,
    /// Every line of text the window and its tooltips showed this frame, for tests.
    pub texts: Vec<String>,
    /// Each row's line of what it is doing this frame, with the colour it was drawn in, for tests.
    pub doing_colours: Vec<(String, u32)>,
    /// The player's changes to Auto-Combat's rules and its Test presses, oldest first.
    combat_requests: Vec<CombatRequest>,
    /// The Import Settings and Export Settings windows.
    pub files: files::FilesWindows,
    /// The Auto-Combat tab shows its monster rules editor.
    pub editing: bool,
    /// The rule chosen in the editor.
    pub rule_at: usize,
    /// Each row's name this frame, the colour it was drawn in and whether its switch was greyed,
    /// for tests.
    pub rows_drawn: Vec<(String, u32, bool)>,
    /// Each row's text lines under its name this frame, and its info tooltip's lines, for tests.
    pub row_lines: Vec<(String, Vec<String>)>,
    pub row_details: Vec<(String, Vec<String>)>,
    /// The While You Were Away report the window shows, and whether it is to open.
    pub report: Option<super::away_report::AwayReportView>,
    pub open_report: bool,
    /// Auto-Loot's row lists its profile's rules.
    pub loot_rules_shown: bool,
    /// The ware's name typed on Auto-Sell's row, to add to its restock list.
    pub restock_name: String,
    /// How far the Buff Others page's profile box is scrolled.
    pub profiles_scroll: f32,
    /// The advert's words as typed on the Buff Others page, while its box has the keyboard.
    pub advert_typed: Option<String>,
    /// The Metas tab's own state: Choose a Meta open, the state chosen, a file to add.
    pub metas: metas::MetasTab,
}

/// The file, in the settings folder, that keeps the window's place for a character.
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

/// A file's `place x y`, `shown yes|no` and `tab n`; a line it cannot read is passed over.
#[must_use]
pub fn parse(text: &str) -> (Option<(f32, f32)>, bool, Tab) {
    let (mut place, mut shown, mut tab) = (None, false, Tab::default());
    for line in text.lines() {
        let mut f = line.split('\t');
        match f.next() {
            Some("place") => {
                let x = f.next().and_then(|v| v.trim().parse().ok());
                let y = f.next().and_then(|v| v.trim().parse().ok());
                if let (Some(x), Some(y)) = (x, y) {
                    place = Some((x, y));
                }
            }
            Some("shown") => shown = f.next().is_some_and(|v| v.trim() == "yes"),
            Some("tab") => {
                if let Some(t) = f.next().and_then(|v| v.trim().parse::<usize>().ok()) {
                    tab = Tab::from_saved(t).unwrap_or_default();
                }
            }
            _ => {}
        }
    }
    (place, shown, tab)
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

    /// Forget last frame's controls and lines, before the window draws again.
    pub fn begin_frame(&mut self) {
        self.controls.clear();
        self.texts.clear();
        self.doing_colours.clear();
        self.rows_drawn.clear();
        self.row_lines.clear();
        self.row_details.clear();
    }

    /// The requests waiting, for tests.
    #[must_use]
    pub fn requests(&self) -> &[AutomationRequest] {
        &self.requests
    }

    /// The changes to Auto-Combat's rules and the Test presses since the last call.
    pub fn take_combat_requests(&mut self) -> Vec<CombatRequest> {
        std::mem::take(&mut self.combat_requests)
    }

    /// The combat requests waiting, for tests.
    #[must_use]
    pub fn combat_requests(&self) -> &[CombatRequest] {
        &self.combat_requests
    }

    /// Add `rule` before the rule for anything else, and choose it.
    pub fn add_rule(&mut self, rule: RuleView) {
        let rules = &mut self.view.combat.rules;
        let at = rules
            .iter()
            .position(|r| r.name.trim().is_empty())
            .unwrap_or(rules.len());
        rules.insert(at, rule.clone());
        self.rule_at = at;
        self.combat_requests
            .push(CombatRequest::SetRule { at: None, rule });
    }

    /// Read the window's place for character `name` on the world at `address`, once per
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
        (self.place, self.shown, self.tab) = text.as_deref().map(parse).unwrap_or_default();
        self.low_power_switch = text.as_deref().is_some_and(parse_low_power);
        self.loaded_for = Some(key);
        true
    }

    /// Note where the window stands, in layout units, whether it is open and its tab; kept when
    /// changed.
    pub fn note_window(&mut self, place: Option<(f32, f32)>, shown: bool) {
        let place = place.map(|(x, y)| (x.round(), y.round()));
        if (place, shown) != (self.place, self.shown) && self.loaded_for.is_some() {
            self.place = place;
            self.shown = shown;
            self.save();
        }
    }

    fn save(&self) {
        let Some(path) = &self.path else {
            return;
        };
        let mut text = String::new();
        if let Some((x, y)) = self.place {
            text.push_str(&format!("place\t{x:.0}\t{y:.0}\n"));
        }
        text.push_str(if self.shown {
            "shown\tyes\n"
        } else {
            "shown\tno\n"
        });
        text.push_str(&format!("tab\t{}\n", self.tab.saved()));
        text.push_str(if self.low_power_switch {
            "lowpower\tyes\n"
        } else {
            "lowpower\tno\n"
        });
        let written = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(path, text));
        if let Err(e) = written {
            tracing::warn!("the Automation window's place was not kept: {e}");
        }
    }

    /// Show `tab` the next time the window draws.
    pub fn show_tab(&mut self, tab: Tab) {
        self.editing = false;
        self.set_tab(tab);
    }

    /// The While You Were Away report to show, and open its window.
    pub fn show_report(&mut self, report: Option<super::away_report::AwayReportView>) {
        self.report = report;
        self.open_report = true;
    }

    fn set_tab(&mut self, tab: Tab) {
        if tab != self.tab {
            self.tab = tab;
            self.scroll = 0.0;
            self.log_scrolled_up = false;
            self.save();
        }
    }

    /// Tick or untick the Low-Power switch, kept for the character.
    pub fn set_low_power_switch(&mut self, on: bool) {
        if on != self.low_power_switch {
            self.low_power_switch = on;
            self.save();
        }
    }

    fn switch(&mut self, feature: BotFeature) -> bool {
        self.view.features.get(&feature).is_some_and(|f| f.on)
    }
}

/// The world's name, or "this server".
fn world_name(state: &GameState) -> String {
    state
        .world
        .as_deref()
        .map(str::trim)
        .filter(|w| !w.is_empty())
        .unwrap_or("this server")
        .to_owned()
}

/// Whether the world published no rules the client could read.
fn unpublished(origin: &PolicyOrigin) -> bool {
    origin.refused.is_some() || origin.source == PolicySource::Unpublished
}

/// Where the rules came from and when they were read, as a sentence.
#[must_use]
pub fn origin_line(origin: &PolicyOrigin, wall: u64, utc_offset: i32) -> String {
    let from = origin.describe();
    if unpublished(origin) {
        return from;
    }
    match origin.read_at {
        Some(at) if wall.saturating_sub(at) < 12 * 3600 => {
            let local = i64::try_from(at).unwrap_or(0) + i64::from(utc_offset);
            let time = crate::chat_settings::Timestamps::TwelveHour
                .write(local)
                .unwrap_or_default();
            format!("{from}, read at {time}.")
        }
        Some(at) => format!(
            "{from}, read {}.",
            super::monsters_tab::ago(wall.saturating_sub(at))
        ),
        None => format!("{from}."),
    }
}

/// The gate for `feature` on this world, as the window shows it.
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

/// A feature's state as its chip shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Chip {
    Allowed,
    /// Allowed by the gate, with no rule the world published behind it.
    Unknown,
    AtTheKeyboard,
    NotAllowed,
}

impl Chip {
    /// The chip for `feature`, whose gate on this world answered `g`.
    #[must_use]
    pub fn of(state: &GameState, g: &Gate, feature: BotFeature) -> Self {
        match g {
            Gate::Allowed if published_rule(&state.world_policy, feature) => Self::Allowed,
            Gate::Allowed => Self::Unknown,
            Gate::AtTheKeyboard { .. } => Self::AtTheKeyboard,
            Gate::NotAllowed { .. } => Self::NotAllowed,
        }
    }

    /// Its words.
    #[must_use]
    pub const fn text(self) -> &'static str {
        match self {
            Self::Allowed => "Allowed",
            Self::Unknown => "Unknown",
            Self::AtTheKeyboard => "At the keyboard",
            Self::NotAllowed => "Not allowed",
        }
    }
}

/// What an Unknown chip's tooltip says of `feature`.
#[must_use]
pub fn unknown_tip(feature: BotFeature) -> String {
    format!(
        "This server has not published a rule for {}, so Pyreal can't tell whether it allows it. \
         You can use it. Check the server's own rules before you leave it running.",
        feature.name()
    )
}

/// The lines a row shows under its description for its state: none when allowed.
#[must_use]
pub fn gate_lines(state: &GameState, g: &Gate) -> Vec<String> {
    let Some(sentence) = g.sentence() else {
        return Vec::new();
    };
    match g {
        Gate::AtTheKeyboard { .. } => {
            let minutes = state.world_policy.bots.attended_minutes;
            let wait = if minutes == 1 {
                "1 minute".to_owned()
            } else {
                format!("{minutes} minutes")
            };
            vec![format!(
                "{sentence} It pauses after {wait} with no key or click."
            )]
        }
        _ => {
            let mut lines = vec![sentence];
            if let Some(says) = server_says(state) {
                lines.push(says);
            }
            lines
        }
    }
}

impl Automation {
    /// A row's lines of what the world allows: for a feature kept to the keyboard that a feature
    /// running unattended inside it carries (Auto-Combat under Keep Hunting While I Am Away), the
    /// line says it goes on while the player is away.
    fn row_gate_lines(&self, state: &GameState, f: BotFeature, g: &Gate) -> Vec<String> {
        let carrier = BotFeature::ALL.into_iter().find(|u| {
            u.runs_unattended()
                && u.needs() == Some(f)
                && self.view.features.get(u).is_some_and(|v| v.on)
                && feature_gate(state, &self.view.gate_context, *u).is_allowed()
        });
        match (g, carrier, g.sentence()) {
            (Gate::AtTheKeyboard { .. }, Some(u), Some(sentence)) => vec![format!(
                "{sentence} {} keeps it going while you are away.",
                u.name()
            )],
            _ => gate_lines(state, g),
        }
    }
}

/// The server's own words, quoted, when it gave any.
fn server_says(state: &GameState) -> Option<String> {
    let note = state.world_policy.notes.as_deref().map(str::trim)?;
    (!note.is_empty()).then(|| format!("{} says: \"{note}\"", world_name(state)))
}

/// What a running feature is doing.
pub const OK: u32 = 0xFF7C_C47A;
/// At the keyboard, and what a running feature is doing that the player should see.
pub const AT: u32 = 0xFFE6_B45A;
pub const NO: u32 = 0xFFE0_6A58;
/// A feature the meta rests.
pub const REST: u32 = 0xFF8C_C3EE;
/// A feature another keeps on: its link mark and "for ...".
pub const KEPT: u32 = 0xFFD9_B86F;
/// The `[Meta]` tag's colour.
pub const META: u32 = 0xFFD7_A8FF;

/// A chip's colour; `dim` is the scheme's, for Unknown.
const fn chip_colour(c: Chip, dim: u32) -> u32 {
    match c {
        Chip::Allowed => OK,
        Chip::Unknown => dim,
        Chip::AtTheKeyboard => AT,
        Chip::NotAllowed => NO,
    }
}

/// A small padlock in `colour` in the square `r`.
fn lock_mark(p: &mut Painter<'_>, r: Rect, colour: u32) {
    let k = p.scale;
    let body = Rect::new(r.x + r.w * 0.15, r.y + r.h * 0.45, r.w * 0.7, r.h * 0.5);
    let shackle = Rect::new(r.x + r.w * 0.3, r.y + r.h * 0.08, r.w * 0.4, r.h * 0.45);
    p.outline(shackle, (1.5 * k).max(1.0), colour);
    p.fill(body, colour);
}

/// Two links of a chain in `colour` in the square `r`: a feature another keeps on.
fn link_mark(p: &mut Painter<'_>, r: Rect, colour: u32) {
    let k = p.scale;
    let t = (2.0 * k).max(1.0);
    for x in [0.0, 0.42] {
        let link = Rect::new(r.x + r.w * x, r.y + r.h * 0.22, r.w * 0.58, r.h * 0.56);
        kit::pill(p, link, colour);
        kit::pill(p, link.inset(t), 0xFF20_2420);
    }
    // The first link over the second where they cross, as a chain lies.
    kit::pill(
        p,
        Rect::new(r.x + r.w * 0.42, r.y + r.h * 0.22, t, r.h * 0.56),
        colour,
    );
}

/// A small clock face in `colour` in the square `r`.
fn clock_mark(p: &mut Painter<'_>, r: Rect, colour: u32) {
    let k = p.scale;
    kit::pill(p, r, colour);
    kit::pill(p, r.inset(1.5 * k), 0xFF20_2420);
    let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    let t = (1.5 * k).max(1.0);
    p.fill(
        Rect::new(cx - t / 2.0, r.y + r.h * 0.22, t, cy - r.y - r.h * 0.22),
        colour,
    );
    p.fill(Rect::new(cx - t / 2.0, cy - t / 2.0, r.w * 0.28, t), colour);
}

impl Windows {
    /// Read the Automation window's place for the character, and put it there, open if it was;
    /// then note where it stands now. `scale` is the layout scale.
    pub fn follow_automation(
        &mut self,
        dir: Option<&Path>,
        address: &str,
        name: &str,
        scale: f32,
        mouse_down: bool,
    ) {
        let id = WindowId::Automation;
        if self.automation.load_for(dir, address, name) {
            let s = self.states.entry(id).or_default();
            s.pos = self.automation.place.map(|(x, y)| (x * scale, y * scale));
            if self.automation.shown {
                self.pending.push(id);
            } else {
                self.close(id);
            }
            return;
        }
        if mouse_down || scale <= 0.0 {
            return;
        }
        let s = self.state(id);
        let place = s.pos.map(|(x, y)| (x / scale, y / scale));
        self.automation.note_window(place, s.open);
    }

    /// Open the Automation window at `tab`.
    pub fn show_automation_tab(&mut self, tab: Tab, now: f64) {
        self.automation.set_tab(tab);
        if !self.is_open(WindowId::Automation) {
            self.open(WindowId::Automation, now);
        }
    }

    /// Note a line the window shows, for tests.
    fn said(&mut self, text: &str) {
        self.automation.texts.push(text.to_owned());
    }

    /// Set the windows' tooltip, noting its lines.
    fn automation_tip(&mut self, title: &str, lines: Vec<String>) {
        self.said(title);
        for l in &lines {
            self.said(l);
        }
        self.tip = Some((title.to_owned(), lines));
    }

    /// The Automation window: its tabs, and the one shown.
    pub(super) fn automation_window(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        body: Rect,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        let strip = Rect::new(body.x, body.y, body.w, 26.0 * k);
        let labels: Vec<&str> = Tab::ALL.iter().map(|t| t.name()).collect();
        for (t, r) in Tab::ALL.iter().zip(kit::tab_rects_for(
            p,
            strip,
            &labels,
            self.automation.tab.index(),
        )) {
            self.automation
                .controls
                .push((format!("tab {}", t.name()), r));
        }
        let mut selected = self.automation.tab.index();
        if kit::tabs_on(
            p,
            ctx,
            strip,
            kit::window_page(p, body),
            &labels,
            &mut selected,
        ) {
            self.automation.set_tab(Tab::ALL[selected]);
        }
        let page = Rect::new(body.x, body.y + 34.0 * k, body.w, body.h - 34.0 * k);
        if self.automation.tab != Tab::CommandButtons {
            self.buttons_list = None;
        }
        match self.automation.tab {
            Tab::CommandButtons => self.command_buttons_window(p, ctx, state, page),
            Tab::Metas => self.metas_tab(p, ctx, state, page, out),
            Tab::ServerRules => self.automation_rules(p, ctx, state, page, out),
            Tab::Log => self.automation_log(p, ctx, state, page),
            Tab::AutoCombat if self.automation.editing => self.combat_editor(p, ctx, page),
            tab => self.automation_features(p, ctx, state, page, tab, out),
        }
        if ctx.input.hover(&body) && (ctx.input.pressed[0] || ctx.input.pressed[1]) {
            ctx.input.captured = true;
        }
    }

    /// A state chip ending at `right`, centred on `cy`: its mark and its words. Its rect.
    fn automation_chip(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &Ctx<'_>,
        c: Chip,
        right: f32,
        cy: f32,
    ) -> Rect {
        let k = p.scale;
        let colour = chip_colour(c, ctx.colours.dim());
        let style = TextStyle::new(Family::Body, 12.0, colour);
        let text = c.text();
        let mark = if c == Chip::Allowed { 0.0 } else { 14.0 * k };
        let w = p.measure(&style, text) + mark + 20.0 * k;
        let r = Rect::new(right - w, cy - 11.0 * k, w, 22.0 * k);
        kit::pill(p, r, (colour & 0x00FF_FFFF) | 0x3000_0000);
        let m = Rect::new(r.x + 9.0 * k, cy - 6.0 * k, 12.0 * k, 12.0 * k);
        match c {
            Chip::AtTheKeyboard => clock_mark(p, m, colour),
            Chip::NotAllowed => lock_mark(p, m, colour),
            Chip::Unknown => {
                let q = TextStyle::new(Family::Body, 13.0, colour);
                p.text_in(&q, Rect::new(m.x, r.y, m.w, r.h), Align::Centre, "?");
            }
            Chip::Allowed => {}
        }
        p.text_in(
            &style,
            Rect::new(r.x + 10.0 * k + mark, r.y, w - 20.0 * k - mark, r.h),
            Align::Centre,
            text,
        );
        self.said(text);
        r
    }

    /// The line at the top of a feature tab: whose rules, from where.
    fn automation_rules_line(&mut self, state: &GameState) -> String {
        let origin = &state.policy_origin;
        let line = origin_line(origin, state.wall, state.utc_offset);
        if unpublished(origin) {
            return line;
        }
        let mut c = line.chars();
        let lower: String = c
            .next()
            .map(|f| f.to_lowercase().chain(c).collect())
            .unwrap_or_default();
        format!("Rules for automation on {}: {lower}", world_name(state))
    }

    /// A feature tab: one row per feature, with its switch, what it does, what it is doing and
    /// its state.
    fn automation_features(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        page: Rect,
        tab: Tab,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        let name = TextStyle::new(Family::Body, 14.0, ctx.colours.text()).edge(ctx.colours.edge());
        let small = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let doing = small.colour(OK);
        let warn = small.colour(AT);
        let refused = small.colour(NO);
        let left = page.x + 8.0 * k;
        let top_line = self.automation_rules_line(state);
        let width = page.w - 16.0 * k;
        let mut y = page.y;
        for l in p.wrap(&small, &top_line, width) {
            p.text(&small, left, y, &l);
            y += 16.0 * k;
        }
        self.said(&top_line);
        if tab == Tab::AutoCombat {
            y += 6.0 * k;
            y += self.combat_sections(p, ctx, left, y, width);
        }
        let foot_text = FOOT;
        let foot = Rect::new(page.x, page.bottom() - 20.0 * k, page.w, 20.0 * k);
        p.text(&small, left, foot.y + 2.0 * k, foot_text);
        self.said(foot_text);
        let area = Rect::new(
            page.x,
            y + 6.0 * k,
            page.w,
            foot.y - 6.0 * k - (y + 6.0 * k),
        );
        let offset = self.automation.scroll;
        let mut at = area.y - offset;
        let text_w = area.w - 190.0 * k;
        p.list.push_clip(area);
        for &f in tab.features() {
            let g = feature_gate(state, &self.automation.view.gate_context, f);
            let on = self.automation.switch(f);
            let row_top = at;
            let fv = self
                .automation
                .view
                .features
                .get(&f)
                .cloned()
                .unwrap_or_default();
            let live = on && !g.is_refused();
            // Buff Others' and the Shop's pages say what each is doing in a headline.
            let paged = (tab == Tab::BuffOthers
                && f == BotFeature::BuffBot
                && self.automation.view.buff_others.is_some())
                || (tab == Tab::Shop
                    && f == BotFeature::Shop
                    && self.automation.view.shop.is_some());
            let running = fv
                .doing
                .clone()
                .filter(|d| live && !paged && !d.trim().is_empty());
            let holder = fv
                .holder
                .clone()
                .filter(|h| !g.is_refused() && !h.trim().is_empty());
            // The row: one status line, and one warning when something stops it working. The
            // rest is the info icon's tooltip.
            let resting = fv.resting.clone().filter(|_| live);
            let kept_for = fv.kept_for.clone().filter(|_| on && !g.is_refused());
            let (status, status_style) = match (&holder, &running, &resting) {
                (_, _, Some(r)) => (r.clone(), small.colour(REST)),
                (Some(h), _, _) if fv.held || running.is_none() => (h.clone(), doing),
                (_, Some(d), _) => (d.clone(), if fv.warning { warn } else { doing }),
                _ => (description(f).to_owned(), small),
            };
            let gate_lines = self.automation.row_gate_lines(state, f, &g);
            let problem = fv.problem.clone().filter(|p| live && !p.trim().is_empty());
            let warning = gate_lines
                .first()
                .map(|l| {
                    let style = match g {
                        Gate::NotAllowed { .. } => refused,
                        _ => warn,
                    };
                    (l.clone(), style)
                })
                .or_else(|| problem.clone().map(|p| (p, warn)));
            let mut details: Vec<String> = Vec::new();
            if live {
                details.extend(
                    fv.detail
                        .iter()
                        .flat_map(|d| d.lines())
                        .map(str::trim)
                        .filter(|l| !l.is_empty())
                        .map(str::to_owned),
                );
                if let (Some(h), Some(_)) = (&holder, &running) {
                    if !fv.held {
                        details.push(h.clone());
                    }
                }
                details.extend(fv.supplies.clone());
                // The warning line says its own; the tooltip doesn't say it again.
                details.extend(
                    fv.notes
                        .iter()
                        .filter(|n| !n.trim().is_empty() && Some(*n) != problem.as_ref())
                        .cloned(),
                );
            }
            details.extend(gate_lines.iter().skip(1).cloned());
            let icon_room = 22.0 * k;
            let status_shown = p.fit(&small, &status, text_w - icon_room);
            if status_shown != status {
                details.insert(0, status.clone());
            }
            let mut lines: Vec<(String, TextStyle)> = vec![(status_shown, status_style)];
            if let Some((l, style)) = &warning {
                let shown = p.fit(&small, l, area.w - 60.0 * k);
                if shown != *l {
                    details.push(l.clone());
                }
                lines.push((shown, *style));
            }
            let link = g
                .is_refused()
                .then(|| state.world_policy.notes_url.clone())
                .flatten()
                .filter(|u| !u.trim().is_empty());
            let toggles: Vec<RowToggle> = if live { fv.toggles.clone() } else { Vec::new() };
            // The AI row's button to the Connect Claude window, under its chip.
            let claude_button = (matches!(f, BotFeature::BuffBotAi | BotFeature::ShopAi)
                && !g.is_refused())
            .then(|| {
                if self
                    .automation
                    .view
                    .buff_others
                    .as_ref()
                    .is_some_and(|b| b.ai_key)
                {
                    "Claude Settings"
                } else {
                    "Connect Claude"
                }
            });
            let buttons = toggles.len() + usize::from(claude_button.is_some());
            let h = (10.0 * k
                + 20.0 * k
                + 16.0 * k * lines.len() as f32
                + if link.is_some() { 24.0 * k } else { 0.0 }
                + 8.0 * k)
                .max(36.0 * k + 26.0 * k * buttons as f32 + 6.0 * k);
            let row = Rect::new(area.x, row_top, area.w, h);
            let seen = row.y >= area.y - 1.0 && row.bottom() <= area.bottom() + 1.0;
            if g.is_refused() {
                p.fill(row.inset(2.0 * k), 0x2810_0C0A);
            }
            p.fill(
                Rect::new(row.x + 4.0 * k, row.bottom() - 1.0, row.w - 8.0 * k, 1.0),
                0x40C8_B080,
            );
            let sw = Rect::new(left, row.y + 10.0 * k, 22.0 * k, 20.0 * k);
            self.automation
                .controls
                .push((format!("switch {}", f.name()), sw));
            let x = left + 32.0 * k;
            // A row that can't be used, refused or not in this version yet, reads dim.
            let unavailable = g.is_refused() || !built(f);
            let name_style = if unavailable {
                name.colour(ctx.colours.dim())
            } else {
                name
            };
            let name_w = p.text(&name_style, x, row.y + 10.0 * k, f.name());
            self.said(f.name());
            if let Some(kf) = &kept_for {
                let words = format!("for {kf}");
                let gilt = TextStyle::new(Family::Body, 11.0, KEPT).edge(ctx.colours.edge());
                p.text(&gilt, x + name_w + 6.0 * k, row.y + 12.0 * k, &words);
                self.said(&words);
            }
            let state_chip = Chip::of(state, &g, f);
            let chip =
                self.automation_chip(p, ctx, state_chip, row.right() - 12.0 * k, row.y + 20.0 * k);
            self.automation
                .controls
                .push((format!("chip {}", f.name()), chip));
            let mut ly = row.y + 32.0 * k;
            for (l, st) in &lines {
                p.text(st, x, ly, l);
                ly += 16.0 * k;
            }
            // What the row draws; a line cut short is whole in the tooltip.
            for (l, _) in &lines {
                self.said(l);
            }
            if let Some(d) = &running {
                let colour = if fv.warning { AT } else { OK };
                self.automation.doing_colours.push((d.clone(), colour));
            }
            self.automation.row_lines.push((
                f.name().to_owned(),
                lines.iter().map(|(l, _)| l.clone()).collect(),
            ));
            // The info icon after the status line, its tooltip every detail.
            if seen {
                let after = x + p.measure(&small, &lines[0].0) + 6.0 * k;
                self.info_icon(p, ctx, after, row.y + 32.0 * k, f.name(), &details);
            }
            self.automation
                .row_details
                .push((f.name().to_owned(), details));
            if let Some(url) = &link {
                let label = "Read the server's rules";
                let lr = Rect::new(
                    x,
                    ly + 2.0 * k,
                    kit::button_label_width(p, label) + 24.0 * k,
                    22.0 * k,
                );
                self.automation.controls.push((label.into(), lr));
                self.said(label);
                if kit::button(p, ctx, lr, label, seen) {
                    out.requests.push(UiRequest::ChatLinkClicked(url.clone()));
                }
                if seen && ctx.input.hover(&lr) {
                    self.automation_tip(label, vec![format!("Opens {url}")]);
                }
            }
            // The row's toggles, under its chip.
            for (i, tg) in toggles.iter().enumerate() {
                let bw = 132.0 * k;
                let tr = Rect::new(
                    row.right() - 12.0 * k - bw,
                    row.y + 36.0 * k + 26.0 * k * i as f32,
                    bw,
                    22.0 * k,
                );
                self.automation
                    .controls
                    .push((format!("toggle {} {}", f.name(), tg.label), tr));
                self.said(&tg.label);
                if kit::button_lit(p, ctx, tr, &tg.label, seen, tg.on) && seen {
                    if let Some(t) = self
                        .automation
                        .view
                        .features
                        .get_mut(&f)
                        .and_then(|v| v.toggles.get_mut(i))
                    {
                        t.on = !tg.on;
                    }
                    self.automation.request(AutomationRequest::Toggle {
                        feature: f,
                        index: u8::try_from(i).unwrap_or(u8::MAX),
                        on: !tg.on,
                    });
                }
                if seen && ctx.input.hover(&tr) {
                    self.automation_tip(&tg.label, vec![tg.tip.clone()]);
                }
                if !seen {
                    ctx.input.nav.note_hidden(tr);
                }
            }
            if let Some(label) = claude_button {
                let bw = 132.0 * k;
                let tr = Rect::new(
                    row.right() - 12.0 * k - bw,
                    row.y + 36.0 * k + 26.0 * k * toggles.len() as f32,
                    bw,
                    22.0 * k,
                );
                self.automation.controls.push((label.into(), tr));
                self.said(label);
                if kit::button(p, ctx, tr, label, seen) && seen {
                    self.open(WindowId::ConnectClaude, ctx.time);
                }
                if seen && ctx.input.hover(&tr) {
                    self.automation_tip(label, vec![CLAUDE_TIP.to_owned()]);
                }
                if !seen {
                    ctx.input.nav.note_hidden(tr);
                }
            }
            let held_by = holder.clone().filter(|_| fv.held);
            self.automation.rows_drawn.push((
                f.name().to_owned(),
                name_style.colour,
                unavailable || held_by.is_some(),
            ));
            if !built(f) {
                // Nothing runs behind it yet: the switch is greyed and a click starts nothing.
                kit::checkbox_greyed(p, sw, false);
            } else if let Some(kf) = &kept_for {
                // Kept on by another: a link in place of the switch, and a click says why.
                let m = Rect::new(sw.x + 2.0 * k, sw.y + 2.0 * k, 16.0 * k, 16.0 * k);
                link_mark(p, m, KEPT);
                if seen && ctx.over(&sw) && ctx.input.clicked(&sw) {
                    out.requests.push(UiRequest::DisplayChatText {
                        feedback: pyreal_client_contract::feedback::Feedback::LOCAL,
                        channel: pyreal_client_model::chat::text_type::DEFAULT,
                        text: kept_sentence(kf),
                    });
                }
            } else if g.is_refused() || held_by.is_some() {
                kit::checkbox_greyed(p, sw, on);
                if seen && ctx.over(&sw) && ctx.input.clicked(&sw) {
                    let said = if g.is_refused() {
                        g.sentence()
                    } else {
                        held_by.clone().map(|h| format!("{h} {HELD_TIP}"))
                    };
                    if let Some(s) = said {
                        out.requests.push(UiRequest::DisplayChatText {
                            feedback: pyreal_client_contract::feedback::Feedback::LOCAL,
                            channel: pyreal_client_model::chat::text_type::DEFAULT,
                            text: s,
                        });
                    }
                }
            } else if let Some(now) = kit::checkbox(p, ctx, sw, on) {
                if seen {
                    self.automation.view.features.entry(f).or_default().on = now;
                    self.automation.request(AutomationRequest::Switch {
                        feature: f,
                        on: now,
                    });
                }
            }
            if seen && (ctx.input.hover(&sw) || ctx.input.hover(&chip)) {
                let mut tip = self.automation.row_gate_lines(state, f, &g);
                if state_chip == Chip::Unknown {
                    tip.push(unknown_tip(f));
                } else if tip.is_empty() {
                    tip.push(description(f).to_owned());
                }
                if !built(f) {
                    tip.push(NOT_BUILT_TIP.to_owned());
                } else if let Some(kf) = &kept_for {
                    tip.push(kept_sentence(kf));
                } else if let Some(h) = held_by.as_ref().filter(|_| !g.is_refused()) {
                    tip.push(h.clone());
                    tip.push(HELD_TIP.to_owned());
                } else if !g.is_refused() {
                    tip.push(
                        if on {
                            "Click to turn it off."
                        } else {
                            "Click to turn it on."
                        }
                        .to_owned(),
                    );
                }
                self.automation_tip(f.name(), tip);
            }
            if !seen {
                ctx.input.nav.note_hidden(sw);
            }
            at += h;
            if tab == Tab::BuffOthers && f == BotFeature::BuffBot && !g.is_refused() {
                // Clear of the scroll bar at the right.
                at += self.buff_others_page(p, ctx, left, at, area.w - 40.0 * k, area);
            }
            if tab == Tab::Shop && f == BotFeature::Shop && !g.is_refused() {
                at += self.shop_page(p, ctx, left, at, area.w - 40.0 * k, area);
            }
            // Auto-Loot's and Auto-Sell's settings, greyed where the world refuses them.
            if matches!(f, BotFeature::Loot | BotFeature::VendorTrip) {
                let refused: loot::Refused = g.is_refused().then(|| {
                    (
                        g.sentence().unwrap_or_default(),
                        self.automation.row_gate_lines(state, f, &g),
                    )
                });
                let page = loot::PageAt {
                    left: x,
                    top: at,
                    width: area.w - 40.0 * k - (x - left),
                    area,
                };
                at += if f == BotFeature::Loot {
                    self.loot_page(p, ctx, &page, &refused, out)
                } else {
                    self.sell_page(p, ctx, &page, &refused, out)
                };
            }
        }
        p.list.pop_clip();
        let content = at + offset - area.y;
        let mut scroll = self.automation.scroll;
        kit::scroll(p, ctx, area, content, &mut scroll);
        self.automation.scroll = scroll;
    }

    /// Server Rules: whose rules, from where and when, the server's words, and every feature with
    /// its state.
    fn automation_rules(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        page: Rect,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        let heading =
            TextStyle::new(Family::Body, 15.0, ctx.colours.heading()).edge(ctx.colours.edge());
        let body = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(ctx.colours.edge());
        let small = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let left = page.x + 8.0 * k;
        let width = page.w - 16.0 * k;
        let mut y = page.y;
        let title = format!("Rules for Automation on {}", world_name(state));
        p.text(&heading, left, y, &title);
        self.said(&title);
        y += 22.0 * k;
        let origin = origin_line(&state.policy_origin, state.wall, state.utc_offset);
        for l in p.wrap(&small, &origin, width) {
            p.text(&small, left, y, &l);
            y += 16.0 * k;
        }
        self.said(&origin);
        let published = !unpublished(&state.policy_origin);
        if published {
            if let Some(note) = state
                .world_policy
                .notes
                .as_deref()
                .map(str::trim)
                .filter(|n| !n.is_empty())
            {
                let quoted = format!("\"{note}\"");
                y += 4.0 * k;
                for l in p.wrap(&body.colour(AT), &quoted, width - 12.0 * k) {
                    p.text(&body.colour(AT), left + 12.0 * k, y, &l);
                    y += 18.0 * k;
                }
                self.said(&quoted);
            }
            if let Some(url) = state
                .world_policy
                .notes_url
                .clone()
                .filter(|u| !u.trim().is_empty())
            {
                let label = "Read the server's rules";
                let r = Rect::new(
                    left + 12.0 * k,
                    y + 2.0 * k,
                    kit::button_label_width(p, label) + 24.0 * k,
                    22.0 * k,
                );
                self.automation.controls.push((label.into(), r));
                self.said(label);
                if kit::button(p, ctx, r, label, true) {
                    out.requests.push(UiRequest::ChatLinkClicked(url.clone()));
                }
                if ctx.input.hover(&r) {
                    self.automation_tip(label, vec![format!("Opens {url}")]);
                }
                y += 28.0 * k;
            }
        }
        let foot_text = if published {
            let minutes = state.world_policy.bots.attended_minutes;
            format!(
                "At the keyboard means you pressed a key or clicked in the last {} {}. Low-Power \
                 Mode, the log and the reports are always allowed.",
                minutes,
                if minutes == 1 { "minute" } else { "minutes" }
            )
        } else {
            "Where rules can come from: this server, the world list, the server's welcome \
             message, or Pyreal's list of server rules."
                .to_owned()
        };
        let foot_lines = p.wrap(&small, &foot_text, width);
        let foot_h = 16.0 * k * foot_lines.len() as f32;
        let foot_y = page.bottom() - foot_h;
        for (i, l) in foot_lines.iter().enumerate() {
            p.text(&small, left, foot_y + 16.0 * k * i as f32, l);
        }
        self.said(&foot_text);
        let area = Rect::new(
            page.x,
            y + 8.0 * k,
            page.w,
            foot_y - 8.0 * k - (y + 8.0 * k),
        );
        let row_h = 24.0 * k;
        let offset = self.automation.scroll;
        p.list.push_clip(area);
        for (i, f) in BotFeature::ALL.iter().enumerate() {
            let r = Rect::new(area.x, area.y - offset + row_h * i as f32, area.w, row_h);
            if i % 2 == 0 {
                p.fill(r.inset(1.0), 0x1CFF_F0D0);
            }
            let g = feature_gate(state, &self.automation.view.gate_context, *f);
            p.text_in(
                &body,
                Rect::new(left + 8.0 * k, r.y, r.w * 0.6, r.h),
                Align::Left,
                f.name(),
            );
            self.said(f.name());
            let state_chip = Chip::of(state, &g, *f);
            let chip =
                self.automation_chip(p, ctx, state_chip, r.right() - 16.0 * k, r.y + r.h / 2.0);
            self.automation
                .controls
                .push((format!("rule {}", f.name()), r));
            let seen = r.y >= area.y - 1.0 && r.bottom() <= area.bottom() + 1.0;
            if seen && (ctx.input.hover(&r) || ctx.input.hover(&chip)) {
                let mut tip = vec![description(*f).to_owned()];
                tip.extend(gate_lines(state, &g));
                if state_chip == Chip::Unknown {
                    tip.push(unknown_tip(*f));
                }
                self.automation_tip(f.name(), tip);
            }
        }
        p.list.pop_clip();
        let content = row_h * BotFeature::ALL.len() as f32;
        let mut scroll = self.automation.scroll;
        kit::scroll(p, ctx, area, content, &mut scroll);
        self.automation.scroll = scroll;
    }

    /// The Log: what ran, newest at the foot.
    fn automation_log(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        page: Rect,
    ) {
        let k = p.scale;
        let body = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(ctx.colours.edge());
        let small = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let left = page.x + 8.0 * k;
        let top = self.automation_power_row(p, ctx, page);
        let top = self.files_buttons(p, ctx, page, top);
        let page = Rect::new(page.x, top, page.w, page.bottom() - top);
        if self.automation.view.log.is_empty() {
            let note = "Nothing has run yet. What automation does shows here.";
            p.text(&small, left, page.y, note);
            self.said(note);
            return;
        }
        let row_h = 20.0 * k;
        let lines: Vec<(String, String)> = self
            .automation
            .view
            .log
            .iter()
            .map(|l| {
                let local = i64::try_from(l.at).unwrap_or(0) + i64::from(state.utc_offset);
                let time = crate::chat_settings::Timestamps::TwelveHour
                    .write(local)
                    .unwrap_or_default();
                (time, l.text.clone())
            })
            .collect();
        let content = row_h * lines.len() as f32;
        // Kept at the foot unless the player scrolled up.
        let max = (content - page.h).max(0.0);
        if !self.automation.log_scrolled_up {
            self.automation.scroll = max;
        }
        let offset = kit::scroll(p, ctx, page, content, &mut self.automation.scroll);
        self.automation.log_scrolled_up = offset < max - 0.5;
        p.list.push_clip(page);
        let mut cut_under_pointer = None;
        for (i, (time, text)) in lines.iter().enumerate() {
            let y = page.y - offset + row_h * i as f32;
            if y + row_h < page.y || y > page.bottom() {
                continue;
            }
            p.text(&small, left, y + 2.0 * k, time);
            let shown = p.fit(&body, text, page.w - 100.0 * k);
            p.text(&body, left + 76.0 * k, y + 1.0 * k, &shown);
            self.said(text);
            // A line too long for the tab shows whole in a tooltip.
            let r = Rect::new(page.x, y, page.w, row_h);
            if shown != *text && ctx.input.hover(&r) && ctx.input.hover(&page) {
                cut_under_pointer = Some((time.clone(), text.clone()));
            }
        }
        p.list.pop_clip();
        if let Some((time, text)) = cut_under_pointer {
            self.automation_tip(&time, vec![text]);
        }
    }

    /// The Log tab's top row: the Low-Power switch, and Client Monitor. Where the log starts.
    fn automation_power_row(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>, page: Rect) -> f32 {
        let k = p.scale;
        let name = TextStyle::new(Family::Body, 14.0, ctx.colours.text()).edge(ctx.colours.edge());
        let small = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let left = page.x + 8.0 * k;
        let label = "Client Monitor";
        let bw = kit::button_label_width(p, label) + 28.0 * k;
        let button = Rect::new(page.right() - 8.0 * k - bw, page.y, bw, 26.0 * k);
        let several = "Clients";
        let cw = kit::button_label_width(p, several) + 28.0 * k;
        let clients = Rect::new(button.x - 8.0 * k - cw, page.y, cw, 26.0 * k);
        let away = AWAY_REPORT;
        let aw = kit::button_label_width(p, away) + 28.0 * k;
        let away_r = Rect::new(button.right() - aw, page.y + 32.0 * k, aw, 26.0 * k);
        let sw = Rect::new(left, page.y + 3.0 * k, 22.0 * k, 20.0 * k);
        let x = left + 32.0 * k;
        let text_w = clients.x - 12.0 * k - x;
        p.text(&name, x, page.y + 3.0 * k, LOW_POWER_SWITCH);
        self.said(LOW_POWER_SWITCH);
        let mut y = page.y + 23.0 * k;
        for l in p.wrap(&small, LOW_POWER_NOTE, text_w) {
            p.text(&small, x, y, &l);
            y += 16.0 * k;
        }
        self.said(LOW_POWER_NOTE);
        self.automation
            .controls
            .push(("low-power switch".into(), sw));
        self.automation.controls.push((label.into(), button));
        if let Some(now) = kit::checkbox(p, ctx, sw, self.automation.low_power_switch) {
            self.automation.set_low_power_switch(now);
        }
        if ctx.input.hover(&sw) {
            self.automation_tip(
                LOW_POWER_SWITCH,
                vec![LOW_POWER_NOTE.to_owned(), LOW_POWER_TIP.to_owned()],
            );
        }
        self.said(label);
        if kit::button(p, ctx, button, label, true) {
            self.open(WindowId::ClientMonitor, ctx.time);
        }
        self.automation.controls.push((several.into(), clients));
        self.said(several);
        if kit::button(p, ctx, clients, several, true) {
            self.open(WindowId::Clients, ctx.time);
        }
        if ctx.input.hover(&clients) {
            self.automation_tip(several, vec![CLIENTS_TIP.to_owned()]);
        }
        self.automation.controls.push((away.into(), away_r));
        self.said(away);
        if kit::button(p, ctx, away_r, away, true) {
            self.automation
                .combat_requests
                .push(CombatRequest::ShowReport);
        }
        if ctx.input.hover(&away_r) {
            self.automation_tip(away, vec![AWAY_REPORT_TIP.to_owned()]);
        }
        let y = y.max(away_r.bottom() + 2.0 * k);
        if ctx.input.hover(&button) {
            self.automation_tip(label, vec![CLIENT_MONITOR_TIP.to_owned()]);
        }
        let rule = y + 6.0 * k;
        p.fill(
            Rect::new(page.x + 4.0 * k, rule, page.w - 8.0 * k, 1.0),
            0x40C8_B080,
        );
        rule + 8.0 * k
    }

    /// What the chat's Automation glyph asked: a pause or a resume, and with nothing left on
    /// after a stop, the window where features are switched on.
    pub fn automation_glyph(&mut self, ask: AutomationRequest, now: f64) {
        if ask == AutomationRequest::Resume && self.automation.view.run == RunState::Stopped {
            self.show_automation_tab(Tab::PlayAssistance, now);
        } else {
            self.automation.request(ask);
        }
    }

    /// An info icon at `x`, on a line of text whose top is `y`, whose tooltip titled `title` is
    /// `details`; nothing when there are none.
    pub(super) fn info_icon(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        x: f32,
        y: f32,
        title: &str,
        details: &[String],
    ) {
        if details.is_empty() {
            return;
        }
        // The Settings pages' own mark: a gold rim that brightens under the pointer.
        let k = p.scale;
        let r = (7.0 * k).round();
        let (cx, cy) = ((x + r).round(), (y + 8.0 * k).round());
        let icon = Rect::new(cx - r, cy - r, r * 2.0, r * 2.0);
        self.automation
            .controls
            .push((format!("info {title}"), icon));
        if kit::info_mark(p, ctx, cx, cy) {
            self.automation_tip(title, details.to_vec());
        }
    }

    /// The While You Were Away report opens when the run controller asked for it.
    pub fn follow_away_report(&mut self, now: f64) {
        if std::mem::take(&mut self.automation.open_report) {
            self.open(WindowId::AwayReport, now);
        }
    }
}

/// Activities whose names are not a feature's, and the feature each belongs to.
const ACTIVITY_FEATURES: [(&str, BotFeature); 3] = [
    ("Stay alive", BotFeature::Combat),
    ("Death recovery", BotFeature::CombatUnattended),
    ("Corpse recovery", BotFeature::CombatUnattended),
];

/// Why a kept feature's switch can't be turned off: "Auto-Combat keeps this on. Turn Auto-Combat
/// off first."
#[must_use]
pub fn kept_sentence(keeper: &str) -> String {
    let mut c = keeper.chars();
    let head: String = c
        .next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default();
    format!("{head} keeps this on. Turn {keeper} off first.")
}

/// A log line's tag, its colour and the rest of the line: "\[Meta\]" for the meta's own lines,
/// else the feature's ([`log_tag`]).
#[must_use]
pub fn line_tag(text: &str) -> (String, u32, &str) {
    if let Some(rest) = text.strip_prefix("Meta: ") {
        return ("[Meta]".to_owned(), META, rest);
    }
    let (f, rest) = log_tag(text);
    (tag_word(f), tag_colour(f), rest)
}

/// The feature a log line is about and the rest of the line: a line that starts with a feature's
/// (or one of its activities') name and a colon is that feature's, any other is automation's own.
/// A rest that names the feature again starts after the name.
#[must_use]
pub fn log_tag(text: &str) -> (Option<BotFeature>, &str) {
    let named = BotFeature::ALL
        .iter()
        .map(|f| (f.name(), *f))
        .chain(ACTIVITY_FEATURES)
        .filter_map(|(name, f)| {
            text.strip_prefix(name)
                .and_then(|r| r.strip_prefix(": "))
                .map(|r| (name, f, r))
        })
        .max_by_key(|(name, _, _)| name.len());
    let Some((name, f, rest)) = named else {
        return (None, text);
    };
    let again = [name, f.name()]
        .into_iter()
        .find_map(|n| rest.strip_prefix(n).and_then(|r| r.strip_prefix(' ')));
    (Some(f), again.unwrap_or(rest))
}

/// The tag before a log line: the feature's name in brackets, or "[Automation]".
#[must_use]
pub fn tag_word(feature: Option<BotFeature>) -> String {
    format!("[{}]", feature.map_or("Automation", BotFeature::name))
}

/// The colour of a log line's tag, one for each kind of feature.
#[must_use]
pub const fn tag_colour(feature: Option<BotFeature>) -> u32 {
    use BotFeature as F;
    match feature {
        Some(F::SelfBuff) => 0xFF8F_C7FF,
        Some(F::Vitals) => 0xFF7D_E3A0,
        Some(F::Loot) => 0xFFE8_CF73,
        Some(F::VendorTrip) => 0xFFE0_B070,
        Some(F::Follow) => 0xFFA9_A3FF,
        Some(F::Macros) => 0xFFC8_C8C8,
        Some(F::BuffBot | F::BuffBotAi | F::BuffBotAdvertise) => 0xFF8F_DCE8,
        Some(F::Shop | F::ShopAi | F::ShopAdvertise) => 0xFFF0_B8D8,
        Some(F::Combat | F::CombatRoute | F::CombatRoam | F::CombatUnattended) => 0xFFFF_9A6B,
        Some(F::MultiClient) | None => 0xFFC9_B8FF,
    }
}

/// The colour of a log line's text: amber for a pause or stop, red for a refusal.
#[must_use]
pub const fn line_colour(kind: LogKind, plain: u32) -> u32 {
    match kind {
        LogKind::Plain => plain,
        LogKind::Stop => AT,
        LogKind::Refusal => NO,
    }
}

/// The line at the foot of the feature tabs.
pub const FOOT: &str =
    "Pause from the chat's Automation tab, or stop everything with the Stop All Automation key.";

/// The Log tab's switch.
pub const LOW_POWER_SWITCH: &str = "Low-Power Mode in the background";

/// What the switch does, under it.
pub const LOW_POWER_NOTE: &str = "While Auto-Buff, Buff Others, the Shop or Keep Hunting While I \
     Am Away runs and another window is active, Pyreal draws a small card in place of the world.";

/// The switch's tooltip, after the note.
pub const LOW_POWER_TIP: &str = "This saves power and keeps your computer cooler. Click Pyreal \
     or press a key to see the world again.";

/// The Clients button's tooltip.
pub const CLIENTS_TIP: &str =
    "Every Pyreal running on this computer, with what each is doing and what it costs.";

/// The Log tab's button for the last run's report.
pub const AWAY_REPORT: &str = "While You Were Away";
/// Its tooltip.
pub const AWAY_REPORT_TIP: &str =
    "Opens the report of the last run of Keep Hunting While I Am Away, read from this character's log.";

/// The Client Monitor button's tooltip.
pub const CLIENT_MONITOR_TIP: &str =
    "Shows the processor, memory and power this client uses, and how many frames it draws.";

/// What a switch a plugin holds says of itself, after the plugin's line.
pub const HELD_TIP: &str =
    "Its switch comes back when the plugin lets go of it. The Stop All Automation key stops it now.";

#[cfg(test)]
mod tests {
    use super::{file_name, kept_sentence, line_tag, log_tag, origin_line, parse, Tab, META};
    use pyreal_plugin_api::{BotFeature, PolicyOrigin, PolicySource};

    #[test]
    fn the_place_file_reads_back_and_skips_what_it_cannot_read() {
        let (place, shown, tab) = parse("place\t120\t80\nshown\tyes\ntab\t4\nwhat\tever\n");
        assert_eq!(place, Some((120.0, 80.0)));
        assert!(shown);
        assert_eq!(tab, Tab::ServerRules);
        assert_eq!(
            parse("tab\t99\nplace\tx\t1\n"),
            (None, false, Tab::PlayAssistance)
        );
        assert_eq!(
            file_name("127.0.0.1:9000", "Sir Tester"),
            "horizon-automation-127_0_0_1_9000-Sir_Tester.txt"
        );
    }

    #[test]
    fn a_saved_tab_number_keeps_its_tab_with_command_buttons_added() {
        let read = |n: usize| parse(&format!("tab\t{n}\n")).2;
        assert_eq!(read(3), Tab::AutoCombat);
        assert_eq!(read(4), Tab::ServerRules);
        assert_eq!(read(5), Tab::Log);
        assert_eq!(read(6), Tab::CommandButtons);
        for t in Tab::ALL {
            assert_eq!(Tab::from_saved(t.saved()), Some(t));
        }
    }

    #[test]
    fn the_origin_says_where_from_and_when() {
        let wall = 1_800_000_000;
        let read = PolicyOrigin::new(PolicySource::Server, None, Some(wall - 60));
        assert_eq!(
            origin_line(&read, wall, 0),
            "From this server, read at 7:59 AM."
        );
        let old = PolicyOrigin::new(PolicySource::WorldList, None, Some(wall - 3 * 86_400));
        assert_eq!(
            origin_line(&old, wall, 0),
            "From the world list, read 3 days ago."
        );
        assert_eq!(
            origin_line(&PolicyOrigin::unpublished(), wall, 0),
            "This server has not published rules for automation. Every feature reads Unknown and \
             can be used."
        );
        let mut refused = read.clone();
        refused.refused = Some("bad".into());
        assert!(origin_line(&refused, wall, 0).contains("could not be read"));
    }

    #[test]
    fn a_log_line_is_tagged_by_its_feature_or_activity_and_never_names_it_twice() {
        let f = |t| log_tag(t);
        assert_eq!(
            f("Auto-Buff: casting Strength Self."),
            (Some(BotFeature::SelfBuff), "casting Strength Self.")
        );
        assert_eq!(
            f("Auto-Loot: Auto-Loot waits a minute: busy"),
            (Some(BotFeature::Loot), "waits a minute: busy")
        );
        assert_eq!(
            f("Stay alive: stepping back from the fight."),
            (Some(BotFeature::Combat), "stepping back from the fight.")
        );
        assert_eq!(
            f("Death recovery: Came back to life with 5 percent vitae."),
            (
                Some(BotFeature::CombatUnattended),
                "Came back to life with 5 percent vitae."
            )
        );
        assert_eq!(
            f("Auto-Buff was turned on."),
            (None, "Auto-Buff was turned on.")
        );
    }

    #[test]
    fn a_metas_line_is_tagged_meta_and_a_kept_switch_says_who_keeps_it() {
        let (tag, colour, rest) = line_tag("Meta: Went to state Sell.");
        assert_eq!(
            (tag.as_str(), colour, rest),
            ("[Meta]", META, "Went to state Sell.")
        );
        assert_eq!(line_tag("Auto-Combat: Fighting.").0, "[Auto-Combat]");
        assert_eq!(
            kept_sentence("the meta"),
            "The meta keeps this on. Turn the meta off first."
        );
    }
}
