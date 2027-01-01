//! What passes between the interface and the panel: what the panel is shown ([`View`]), what it
//! keeps between frames ([`State`], held by the interface), and what it asks for ([`Request`],
//! in [`Output`]).
//!
//! These types, and the kit's, are the panel's whole contract with its host.

use pyreal_ui_kit::vector::Picture;

/// Where the run stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Run {
    /// Nothing is on.
    #[default]
    Off,
    Running,
    /// Running, but waiting while the player has the controls or is away.
    Held,
    /// Paused by the player.
    Paused,
    /// Stopped by the world's rules, Stop All, Panic or the watchdog.
    Stopped,
}

impl Run {
    /// Running, held or not: the key reads STOP and the LED breathes.
    #[must_use]
    pub const fn runs(self) -> bool {
        matches!(self, Self::Running | Self::Held)
    }
}

/// One of the panel's switches as the host has it: whether it is on, and whether the panel may
/// turn it (when not, why: its tooltip).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Switch {
    pub on: bool,
    /// Why the switch can't be used now, or `None` when it can.
    pub not: Option<String>,
}

impl Switch {
    #[must_use]
    pub fn on(on: bool) -> Self {
        Self { on, not: None }
    }

    /// A switch with nothing behind it in this host: drawn, greyed, and saying so.
    #[must_use]
    pub fn not(why: &str) -> Self {
        Self {
            on: false,
            not: Some(why.to_owned()),
        }
    }
}

/// The weapons the Combat key draws: the character's stance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Stance {
    #[default]
    Melee,
    Missile,
    Magic,
}

/// What the Navigation key draws: the way the bot gets about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NavKind {
    #[default]
    None,
    Circular,
    Linear,
    Once,
    Follow,
    Patrol,
    Hunt,
}

/// The panel's keys that switch something.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Key {
    Combat,
    Buffing,
    Navigation,
    Looting,
    Meta,
    Sort,
    /// The Hunt launcher: hunting outdoors from here.
    Hunt,
    /// The Patrol launcher and the Patrol drawer's Start: dungeon patrol.
    Patrol,
    /// The Camp launcher: a spot in this dungeon taken and held.
    Camp,
}

/// The windows the panel opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Window {
    /// The monsters' rules (Auto-Combat).
    Monsters,
    /// The buffing settings.
    Buffing,
    /// The routes.
    Routes,
    /// The loot profile's rules.
    LootRules,
    /// The meta.
    Meta,
    Settings,
    DungeonMap,
    /// The map of any dungeon, looked up.
    DungeonAtlas,
    WorldMap,
    Inventory,
    /// The Items panel: the weapons and consumables the automation uses.
    Items,
    Character,
    Lua,
    Spells,
    Quests,
    Fellowship,
    Skills,
    ItemCounts,
    ReportProblem,
    CommandButtons,
    TradeShop,
    /// RynthSort's window.
    RynthSort,
    /// RynthVision's window.
    RynthVision,
    TimedCommands,
    /// RynthSuite's Active Gear: the worn items' magic, mana and time left.
    ActiveGear,
    Crafting,
    FindFeature,
    GlobalInventory,
    Translate,
    /// Pyreal's Experience Tracker on the HUD: open while it shows.
    ExperienceTracker,
    /// The Day/Night timer on the HUD: open while it shows.
    DayNight,
    /// RynthCore's bar on the HUD: open while it shows.
    Bar,
    /// RynthOracle's Quest Timers window.
    QuestTimers,
    /// RynthSuite's Dirty Fighting: the rotation of attack heights and how it stands.
    DirtyFighting,
    /// RynthSuite's Camp: this dungeon's spots, and how far Camp fights and loots.
    Camp,
    /// The Items window at its Pets section, RynthAi's Pets tab.
    Pets,
    /// RynthSuite's DreamWeave window, which the host has only on DreamWeave.
    DreamWeave,
}

/// A setting a drawer has a row for, by what it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Setting {
    MonsterRange,
    NavReach,
    RingRange,
    ApproachRange,
    Blast,
    CorpseRange,
    Coverage,
    SightDistance,
    SkipDeadEnds,
    AvoidHazards,
    DistanceFromWalls,
    WalkIntoRooms,
    HealAt,
    EmergencyHealAt,
    StaminaToHealthAt,
    StaminaToHealthStamina,
    RestamAt,
    RestamTo,
    GetManaAt,
    TopHp,
    TopStam,
    TopMana,
    ReplenishHealth,
    ReplenishStamina,
    ReplenishMana,
    HealOthers,
    RestamOthers,
    InfuseOthers,
    RecoveryRetry,
    FailsafeRecall,
    /// The Options menu's Fight Selected Monster First: 1 on, 0 off. Not in a drawer.
    FightSelected,
    /// The Options menu's Debuff Monsters First: 1 on, 0 off. Not in a drawer.
    DebuffAll,
    /// The Options menu's Dirty Fighting Heights: 1 on, 0 off. Not in a drawer.
    DirtyFighting,
    /// The Options menu's Low-Power Background Mode: 1 on, 0 off. Not in a drawer.
    LowPowerBackground,
}

/// The Loaded files drawer's rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum FileKind {
    Profile,
    Nav,
    Loot,
    Meta,
    Buffs,
    Layout,
}

/// What a Loaded files row's file menu holds, in its order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum FileVerb {
    Save,
    SaveAs,
    New,
    Rename,
    /// Move to Deleted.
    Delete,
    /// Open folder.
    Folder,
    Reload,
    /// A file of another tool's made into a new profile (the Profile row's alone).
    Import,
}

impl FileVerb {
    pub const ALL: [Self; 8] = [
        Self::Save,
        Self::SaveAs,
        Self::New,
        Self::Rename,
        Self::Delete,
        Self::Folder,
        Self::Reload,
        Self::Import,
    ];
}

/// What a file menu asks of the host for the file in use (Open folder and Reload are their own
/// requests).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileAct {
    Save,
    /// Under the name typed, which is then the one in use; over another file only with `replace`
    /// (the player said yes), its old copy kept in Deleted.
    SaveAs {
        name: String,
        replace: bool,
    },
    New(String),
    Rename(String),
    /// Move the file in use to the Deleted folder.
    Delete,
    /// Pick a RynthAi or VTank profile and make a new profile of it.
    Import,
}

/// A row of the Loaded files drawer: the files there are, the one in use, and what the host can
/// do with them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileRow {
    pub items: Vec<String>,
    pub chosen: Option<usize>,
    /// Why a file can't be chosen here, or `None` when it can.
    pub not: Option<String>,
    /// The file menu's verbs the host has: `None` when it can carry one out now, else why not. A
    /// verb not here is greyed as not in Pyreal yet.
    pub verbs: Vec<(FileVerb, Option<String>)>,
}

impl FileRow {
    /// Whether the file menu's `v` can be used now.
    #[must_use]
    pub fn can(&self, v: FileVerb) -> bool {
        self.verbs.iter().any(|(k, why)| *k == v && why.is_none())
    }

    /// Why the file menu's `v` can't be used, when the host says.
    #[must_use]
    pub fn why_not(&self, v: FileVerb) -> Option<&str> {
        self.verbs
            .iter()
            .find(|(k, _)| *k == v)
            .and_then(|(_, why)| why.as_deref())
    }

    /// The name of the file in use, when there is one.
    #[must_use]
    pub fn current(&self) -> Option<&str> {
        self.chosen
            .and_then(|i| self.items.get(i))
            .map(String::as_str)
    }
}

/// The Mini Remote drawer's numbers and lines.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Remote {
    /// The session's numbers, by RynthAi's labels: Time, XP/h, Lum/h, Lum 5m, Pass-up, Kills/h.
    /// A missing one reads "--".
    pub stats: Vec<(String, String)>,
    /// The session's numbers can be reset.
    pub can_reset: bool,
    /// The selected creature: its name and how far it is.
    pub target: Option<(String, Option<f32>)>,
    /// The character's pet out by name, else the next combat essence's.
    pub pet: Option<String>,
    /// Beside it: the time the pet has left, or how the next essence stands, and its colour.
    pub pet_note: Option<(String, PetTone)>,
    /// Auto-Combat summons combat pets: the row's Pet switch. None hides it.
    pub pet_summon: Option<bool>,
    /// Chat Translate: whether it translates, and its key's tooltip; `None` where the host has
    /// none.
    pub translate: Option<(bool, String)>,
}

/// The colour of the Mini Remote's pet note, as RynthAi colours it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PetTone {
    /// Out with time to spare, or ready to summon.
    Good,
    /// Healing, or under a minute and a half left.
    Busy,
    /// Empty, or under half a minute left.
    Low,
    /// Its time is not known yet.
    Quiet,
}

/// The Patrol drawer's dungeon and routes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Patrol {
    /// The dungeon the character is in, by its landblock in hex.
    pub dungeon: Option<String>,
    /// The saved routes, by name.
    pub routes: Vec<String>,
}

/// The Outdoor Hunt window (RynthAi's, from a right-click on the Hunt launcher): what the hunt
/// is doing and its settings as the host has them. A setting the host has none of is `None`, and
/// its control is greyed.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HuntWindow {
    /// What the hunt does now: "Off.", "Walking to a monster.", "Roaming the area for monsters."
    /// or "Waiting for a monster in range."
    pub status: String,
    /// The hunt's last note, shown under the status while it hunts.
    pub note: Option<String>,
    /// Hunt Range: how far it goes for the next monster, yards (metres, as RynthAi's are).
    pub range: Option<f32>,
    /// Hunt Radius: how far from where it started it may roam; 0 for anywhere.
    pub radius: Option<f32>,
    /// Roam when nothing is in range.
    pub roam: Option<bool>,
    /// Go for: 0 the nearest, 1 the biggest pack, 2 the most XP.
    pub pick: Option<usize>,
    /// Hunt On Login.
    pub on_login: Switch,
    /// Keep Hunting After Death.
    pub after_death: Switch,
}

/// A change made in the Outdoor Hunt window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum HuntSet {
    Range(f32),
    Radius(f32),
    Roam(bool),
    Pick(usize),
    OnLogin(bool),
    AfterDeath(bool),
}

/// The target bar: the monster being fought, or what the player has selected.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Target {
    pub name: String,
    /// Its health, 0 to 1, once the server has told it.
    pub health: Option<f32>,
    /// It is the monster being fought, which need not be selected.
    pub fought: bool,
}

/// What the host shows the panel each frame.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct View {
    /// A character is in the world.
    pub in_world: bool,
    /// The player's own colours, while the Theme is Custom.
    pub colours: Option<crate::theme::Custom>,
    pub run: Run,
    /// Why Run can't be pressed, or `None` when it can.
    pub run_not: Option<String>,
    /// The run's one line: what it does, or why it paused or stopped.
    pub run_line: String,
    /// The activity with the turn, by its id ("auto-combat"), and what it says it is doing.
    pub acting: Option<(String, Option<String>)>,
    pub combat: Switch,
    pub buffing: Switch,
    pub navigation: Switch,
    pub looting: Switch,
    pub meta: Switch,
    /// RynthSort's Auto-sort; `None` where the host has no RynthSort.
    pub sort: Option<Switch>,
    /// RynthSort is moving items now.
    pub sorting: bool,
    pub hunt: Switch,
    pub patrol_start: Switch,
    pub camp: Switch,
    pub stance: Stance,
    pub nav_kind: NavKind,
    pub nav_priority: bool,
    pub loot_priority: bool,
    /// A meta is loaded, and its state.
    pub meta_loaded: bool,
    pub meta_state: String,
    /// The windows open now.
    pub open: Vec<Window>,
    /// The windows the host has; the panel's others are greyed.
    pub has: Vec<Window>,
    /// The host's version, in the footer.
    pub version: String,
    /// When the run began and when the client came up, on the panel's clock (`Ctx::time`).
    pub run_since: Option<f64>,
    pub client_since: f64,
    pub files: Vec<(FileKind, FileRow)>,
    /// Loot Mode's rares, the star by the loot profile; `None` where the host has none.
    pub loot_rares: Option<Switch>,
    /// Each setting the host has, and its value; the rows of the others are greyed.
    pub settings: Vec<(Setting, f32)>,
    pub remote: Remote,
    pub patrol: Patrol,
    /// The running scripts' own windows, script by script.
    pub script_windows: Vec<ScriptWindow>,
    /// The character's health, stamina and mana, each with its most; `(0, 0)` when unknown.
    pub vitals: [(u32, u32); 3],
    /// What the target bar shows.
    pub target: Option<Target>,
    /// The monster the player has selected, its name, for the Ranges drawer.
    pub selected: Option<String>,
    /// The Outdoor Hunt window's status and settings.
    pub hunt_window: HuntWindow,
    /// The dashboard is out in a window of its own (`on`), or why it can't be (`not`).
    pub pop_out: Switch,
    /// What isn't ported yet is shown, greyed ([`crate::Unported`]); otherwise it is left out.
    pub unported: bool,
}

impl View {
    #[must_use]
    pub fn is_open(&self, w: Window) -> bool {
        self.open.contains(&w)
    }

    #[must_use]
    pub fn has(&self, w: Window) -> bool {
        self.has.contains(&w)
    }

    #[must_use]
    pub fn setting(&self, s: Setting) -> Option<f32> {
        self.settings.iter().find(|(k, _)| *k == s).map(|(_, v)| *v)
    }

    #[must_use]
    pub fn file(&self, kind: FileKind) -> Option<&FileRow> {
        self.files.iter().find(|(k, _)| *k == kind).map(|(_, r)| r)
    }
}

/// What the player asked of the host.
#[derive(Debug, Clone, PartialEq)]
pub enum Request {
    /// Run (`true`) or pause (`false`) the bot.
    Run(bool),
    /// Turn a key's feature on or off.
    Switch(Key, bool),
    /// Open or close a window.
    Toggle(Window),
    /// Open a window, or bring it up on the tab asked for when it is open.
    Open(Window),
    /// Say why the bot is doing what it does.
    Why,
    /// Clear the client's busy state when it sticks.
    ClearBusy,
    /// Choose a file of a Loaded files row, by its place in the row's list.
    Choose(FileKind, usize),
    OpenFolder(FileKind),
    Reload(FileKind),
    /// A Loaded files row's Save, Save As, New, Rename or Move to Deleted.
    File(FileKind, FileAct),
    /// A drawer's setting set to a value.
    Set(Setting, f32),
    /// Replenish health, stamina and mana (true), or stop restoring all three.
    Replenish(bool),
    /// Cast every buff again now (true), or stop doing so.
    ForceRebuff(bool),
    /// The Mini Remote's Reset: the session's numbers start again.
    ResetRates,
    /// A setting of the Outdoor Hunt window changed.
    Hunt(HuntSet),
    /// Loot only rares (`true`), or what the loot profile keeps.
    LootRares(bool),
    /// Mark (`true`) or unmark the cell the character stands in as a hazard.
    Hazard(bool),
    /// Pop the dashboard out into a window of its own (`true`), or put it back in the game's.
    PopOut(bool),
    /// Summon combat pets (`true`), or no more.
    SummonPets(bool),
    /// Show or hide a script's own window: the script, the window's number.
    ScriptWindow(String, i64, bool),
}

/// One of a running script's own windows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScriptWindow {
    pub script: String,
    pub id: i64,
    pub name: String,
    pub shown: bool,
    /// Why it stopped drawing.
    pub error: Option<String>,
}

/// A side of the panel: where a drawer's tab stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Side {
    #[default]
    Left,
    Right,
}

/// The drawers, and the Report tab under them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Drawer {
    Ranges,
    Files,
    Patrol,
    Remote,
    Recharge,
    Pinned,
    /// The scripts' own windows, while a script has one.
    Scripts,
    /// The Report tab: it opens Report a Bug and slides nothing out.
    Report,
}

impl Drawer {
    pub const ALL: [Self; 8] = [
        Self::Ranges,
        Self::Files,
        Self::Patrol,
        Self::Remote,
        Self::Recharge,
        Self::Pinned,
        Self::Scripts,
        Self::Report,
    ];

    /// Its name in the panel's file.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Ranges => "ranges",
            Self::Files => "files",
            Self::Patrol => "patrol",
            Self::Remote => "remote",
            Self::Recharge => "recharge",
            Self::Pinned => "quick",
            Self::Scripts => "scripts",
            Self::Report => "report",
        }
    }

    /// Its tab slides a drawer out: each one's but Report's.
    #[must_use]
    pub const fn slides(self) -> bool {
        !matches!(self, Self::Report)
    }

    /// The side its tab starts on: Recharge, My settings and Report on the right, the others on
    /// the left. Recharge is wide: on the right it fits beside the panel where it first opens.
    #[must_use]
    pub const fn starts(self) -> Side {
        match self {
            Self::Recharge | Self::Pinned | Self::Report => Side::Right,
            _ => Side::Left,
        }
    }
}

/// The player's choices for the panel, kept in its file.
#[derive(Debug, Clone, PartialEq)]
pub struct Prefs {
    /// Rolled up to the header, the activity line, the keys and the bars.
    pub minimized: bool,
    pub show_activity: bool,
    pub show_footer: bool,
    /// The bars at the bottom: the character's vitals, and the target's health.
    pub show_vitals: bool,
    pub show_target: bool,
    /// The panel stays where it is: its header doesn't drag it.
    pub locked: bool,
    /// How opaque its ground is, 0.1 to 1.
    pub opacity: f32,
    /// Its size, in percent of the interface's.
    pub size: u32,
    /// The drawer open on each side.
    pub left: Option<Drawer>,
    pub right: Option<Drawer>,
    /// The drawers moved to the side they don't start on.
    pub moved: Vec<Drawer>,
    /// The settings pinned to My settings, in order.
    pub pinned: Vec<Setting>,
    /// Where the host last left the dashboard, in screen pixels.
    pub at: Option<(i32, i32)>,
    /// The Lua window's size as the player left it, in RynthAi pixels.
    pub lua: Option<(i32, i32)>,
    /// RynthSort's, likewise.
    pub sort: Option<(i32, i32)>,
    /// RynthOracle's, its Quest Timers' and its Void window's, likewise.
    pub oracle: [Option<(i32, i32)>; 3],
    /// The Day/Night timer on the HUD, and its dark box.
    pub day_night: bool,
    pub day_night_box: bool,
    /// RynthCore's bar on the HUD.
    pub bar: crate::bar::Bar,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            minimized: false,
            show_activity: true,
            show_footer: true,
            show_vitals: true,
            show_target: true,
            locked: false,
            opacity: 1.0,
            size: 100,
            left: None,
            right: None,
            moved: Vec::new(),
            pinned: Vec::new(),
            at: None,
            lua: None,
            sort: None,
            oracle: [None; 3],
            day_night: false,
            day_night_box: false,
            bar: crate::bar::Bar::default(),
        }
    }
}

impl Setting {
    /// The drawers' settings, which My settings can pin.
    pub const ALL: [Self; 30] = [
        Self::MonsterRange,
        Self::NavReach,
        Self::RingRange,
        Self::ApproachRange,
        Self::Blast,
        Self::CorpseRange,
        Self::Coverage,
        Self::SightDistance,
        Self::SkipDeadEnds,
        Self::AvoidHazards,
        Self::DistanceFromWalls,
        Self::WalkIntoRooms,
        Self::HealAt,
        Self::EmergencyHealAt,
        Self::StaminaToHealthAt,
        Self::StaminaToHealthStamina,
        Self::RestamAt,
        Self::RestamTo,
        Self::GetManaAt,
        Self::TopHp,
        Self::TopStam,
        Self::TopMana,
        Self::ReplenishHealth,
        Self::ReplenishStamina,
        Self::ReplenishMana,
        Self::HealOthers,
        Self::RestamOthers,
        Self::InfuseOthers,
        Self::RecoveryRetry,
        Self::FailsafeRecall,
    ];

    /// Its name in the panel's file.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::MonsterRange => "monster-range",
            Self::NavReach => "nav-reach",
            Self::RingRange => "ring-range",
            Self::ApproachRange => "approach-range",
            Self::Blast => "blast",
            Self::CorpseRange => "corpse-range",
            Self::Coverage => "coverage",
            Self::SightDistance => "sight-distance",
            Self::SkipDeadEnds => "skip-dead-ends",
            Self::AvoidHazards => "avoid-hazards",
            Self::DistanceFromWalls => "distance-from-walls",
            Self::WalkIntoRooms => "walk-into-rooms",
            Self::HealAt => "heal-at",
            Self::EmergencyHealAt => "emergency-heal-at",
            Self::StaminaToHealthAt => "stamina-to-health-at",
            Self::StaminaToHealthStamina => "stamina-to-health-min-stamina",
            Self::RestamAt => "restam-at",
            Self::RestamTo => "restam-to",
            Self::GetManaAt => "get-mana-at",
            Self::TopHp => "top-hp",
            Self::TopStam => "top-stam",
            Self::TopMana => "top-mana",
            Self::ReplenishHealth => "no-health-recharge",
            Self::ReplenishStamina => "no-stamina-recharge",
            Self::ReplenishMana => "no-mana-recharge",
            Self::HealOthers => "heal-others",
            Self::RestamOthers => "restam-others",
            Self::InfuseOthers => "infuse-others",
            Self::RecoveryRetry => "recovery-retry",
            Self::FailsafeRecall => "hp-failsafe-recall",
            Self::FightSelected => "fight-selected",
            Self::DebuffAll => "debuff-all",
            Self::DirtyFighting => "dirty-fighting",
            Self::LowPowerBackground => "low-power-background",
        }
    }
}

impl Prefs {
    /// The prefs as the panel's file keeps them: a `name = value` line each.
    #[must_use]
    pub fn to_text(&self) -> String {
        let drawer = |d: Option<Drawer>| d.map_or("", Drawer::key);
        let list = |v: Vec<&str>| v.join(",");
        let pair = |v: Option<(i32, i32)>| v.map_or_else(String::new, |(x, y)| format!("{x},{y}"));
        let lines = [
            ("minimized", self.minimized.to_string()),
            ("show-activity", self.show_activity.to_string()),
            ("show-footer", self.show_footer.to_string()),
            ("show-vitals", self.show_vitals.to_string()),
            ("show-target", self.show_target.to_string()),
            ("locked", self.locked.to_string()),
            ("opacity", self.opacity.to_string()),
            ("size", self.size.to_string()),
            ("left", drawer(self.left).to_owned()),
            ("right", drawer(self.right).to_owned()),
            ("moved", list(self.moved.iter().map(|d| d.key()).collect())),
            (
                "pinned",
                list(self.pinned.iter().map(|s| s.key()).collect()),
            ),
            ("at", pair(self.at)),
            ("lua", pair(self.lua)),
            ("rynth-sort", pair(self.sort)),
            ("rynth-oracle", pair(self.oracle[0])),
            ("quest-timers", pair(self.oracle[1])),
            ("void-timers", pair(self.oracle[2])),
            ("day-night", self.day_night.to_string()),
            ("day-night-box", self.day_night_box.to_string()),
            (
                "bar",
                self.bar.shown.map_or_else(String::new, |on| on.to_string()),
            ),
            ("bar-folded", self.bar.folded.to_string()),
            ("bar-layout", self.bar.layout_text()),
        ];
        lines.iter().map(|(k, v)| format!("{k} = {v}\n")).collect()
    }

    /// The prefs a file of [`Self::to_text`] keeps; what it lacks or can't be read stays as it
    /// starts.
    #[must_use]
    pub fn from_text(text: &str) -> Self {
        let mut p = Self::default();
        let drawer = |v: &str| Drawer::ALL.into_iter().find(|d| d.key() == v);
        let setting = |v: &str| Setting::ALL.into_iter().find(|s| s.key() == v);
        let pair = |v: &str| {
            v.split_once(',')
                .and_then(|(x, y)| Some((x.trim().parse().ok()?, y.trim().parse().ok()?)))
        };
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let (k, v) = (k.trim(), v.trim());
            let flag = v == "true";
            match k {
                "minimized" => p.minimized = flag,
                "show-activity" => p.show_activity = flag,
                "show-footer" => p.show_footer = flag,
                "show-vitals" => p.show_vitals = flag,
                "show-target" => p.show_target = flag,
                "locked" => p.locked = flag,
                "opacity" => {
                    if let Ok(o) = v.parse::<f32>() {
                        p.opacity = o.clamp(0.1, 1.0);
                    }
                }
                "size" => {
                    if let Ok(s) = v.parse::<u32>() {
                        p.size = s.clamp(50, 200);
                    }
                }
                "left" => p.left = drawer(v).filter(|d| d.slides()),
                "right" => p.right = drawer(v).filter(|d| d.slides()),
                "moved" => p.moved = v.split(',').filter_map(drawer).collect(),
                "pinned" => p.pinned = v.split(',').filter_map(setting).collect(),
                "at" => p.at = pair(v),
                "lua" => p.lua = pair(v),
                "rynth-sort" => p.sort = pair(v),
                "rynth-oracle" => p.oracle[0] = pair(v),
                "quest-timers" => p.oracle[1] = pair(v),
                "void-timers" => p.oracle[2] = pair(v),
                "day-night" => p.day_night = flag,
                "day-night-box" => p.day_night_box = flag,
                "bar" => p.bar.shown = v.parse().ok(),
                "bar-folded" => p.bar.folded = flag,
                "bar-layout" => p.bar.read_layout(v),
                _ => {}
            }
        }
        p
    }
}

/// A popup the panel has open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Popup {
    /// The options menu, from the ⋯ button or a right-click on the header.
    Options,
    /// The character windows, from Char's right-click.
    Char,
    /// A tab's right-click: move its drawer to the other side.
    Side(Drawer),
    /// A Loaded files row's list.
    Pick(FileKind),
    /// A Loaded files row's file menu.
    Files(FileKind),
    /// A name typed for a file menu's Save As, New or Rename.
    Name(FileKind, FileVerb),
    /// A file menu's yes or no: Move to Deleted, Save As over another file, Reload over changes.
    Confirm(FileKind, FileVerb),
    /// My settings' + list.
    Pins,
    /// The Outdoor Hunt window, from the Hunt launcher's right-click.
    Hunt,
}

/// The pointer over the popup, held back from what lies under it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Masked {
    pub pressed: [bool; 3],
    pub mouse: (f32, f32),
    pub wheel: f32,
}

impl Masked {
    /// Holds the pointer back from what is drawn next.
    pub fn hold(input: &mut pyreal_ui_kit::input::InputFrame) -> Self {
        let held = Self {
            pressed: input.pressed,
            mouse: input.mouse,
            wheel: input.wheel,
        };
        input.pressed = [false; 3];
        input.mouse = (-1.0e6, -1.0e6);
        input.wheel = 0.0;
        held
    }

    /// Gives it back.
    pub fn give(self, input: &mut pyreal_ui_kit::input::InputFrame) {
        input.pressed = self.pressed;
        input.mouse = self.mouse;
        input.wheel = self.wheel;
    }
}

/// What the panel keeps between frames. The host holds it, so a panel loaded again carries on.
#[derive(Debug, Default)]
pub struct State {
    pub prefs: Prefs,
    /// A script has a window: the drawer of them has its tab.
    pub script_windows: bool,
    /// The open popup and where it hangs (screen pixels).
    pub popup: Option<(Popup, (f32, f32))>,
    /// How far each side's drawer is out (0 in, 1 out), and the drawer sliding on it.
    pub slide: [(f32, Option<Drawer>); 2],
    /// The room kept for each side's drawer, in units.
    pub room: [f32; 2],
    /// Where the player left the panel and where it stands having made room for its drawers, from
    /// the screen's left edge, and how long the drawers have been at rest.
    pub home: Option<f32>,
    pub stood: f32,
    pub rested: f32,
    /// In a window of its own, which may be left across the screen's edges, and how far past them
    /// it was.
    pub own_window: bool,
    pub edges: (f32, f32),
    /// The screen's left and right edges, in the pixels the panel is drawn in, where the host
    /// knows them.
    pub screen: Option<(f32, f32)>,
    /// The meta state last seen, the key's ringed state and when it last moved.
    pub meta_seen: Option<String>,
    pub meta_node: usize,
    pub meta_flash_at: f64,
    /// The frame rate, smoothed.
    pub fps: f32,
    /// The footer keeps room for a three-digit frame rate: from 100 until it falls under 90.
    pub fps_wide: bool,
    /// The panel's pictures: the ground and hairlines, the keys' icons, the LED.
    pub pictures: Vec<Picture>,
    /// How far each drawer's body is scrolled.
    pub scroll: [f32; 5],
    /// The pin list's search words.
    pub search: String,
    pub search_focus: u32,
    /// The size the window's body wants, in layout units, from the last frame.
    pub body: Option<(f32, f32)>,
    /// The left edge of the panel itself (its drawers aside), from the body's, last frame.
    pub dash_left: f32,
    /// The panel's own size (its drawers aside), in screen pixels, last frame: what stays on
    /// the screen when the window is kept there.
    pub dash_size: (f32, f32),
    /// The panel, its tabs and its open drawers last frame, in screen pixels from the panel's
    /// corner: the window is only there.
    pub parts: Vec<pyreal_ui_kit::draw::Rect>,
    /// Where each side's tabs were cut to this frame (screen pixels): nothing of them is drawn
    /// past it, over the panel.
    pub tab_areas: [Option<pyreal_ui_kit::draw::Rect>; 2],
    /// Where the run's light sits this frame (screen pixels).
    pub led_at: (f32, f32),
    /// Where the open popup stood last frame, its list's scroll, and the popup a press outside
    /// it this frame closes.
    pub popup_rect: Option<pyreal_ui_kit::draw::Rect>,
    pub popup_scroll: f32,
    pub popup_close: Option<Popup>,
    /// What the pointer did over the popup this frame, held back from the panel and drawers
    /// under it and given to the popup: its presses, where it is and the wheel.
    pub masked: Option<Masked>,
    /// A file list's search words, its box's focus, and the list they were typed for.
    pub pick_search: String,
    pub pick_focus: u32,
    pub pick_for: Option<FileKind>,
    /// The name being typed for a file menu, and its box's focus.
    pub file_name: String,
    pub file_focus: u32,
    /// The panel's controls this frame by name, its texts, and each text's width along its band,
    /// for tests.
    pub controls: Vec<(String, pyreal_ui_kit::draw::Rect)>,
    pub texts: Vec<String>,
    pub text_spans: Vec<(String, pyreal_ui_kit::draw::Rect)>,
}

impl State {
    /// How far the panel stands from where the player left it, to make room for a drawer.
    #[must_use]
    pub fn aside(&self) -> f32 {
        self.home.map_or(0.0, |h| self.stood - h)
    }

    /// The player put the panel where it stands: it stays there.
    pub fn placed(&mut self) {
        self.home = None;
    }
}

/// What a frame of the panel gives back.
#[derive(Debug, Default)]
pub struct Output {
    pub requests: Vec<Request>,
    /// The tooltip to show over everything: its title and lines.
    pub tip: Option<(String, Vec<String>)>,
    /// The prefs changed: the host saves them.
    pub prefs_changed: bool,
    /// The window is to move this many screen pixels right (a drawer opening on the left keeps
    /// the panel where it was).
    pub shift: f32,
    /// The player took hold of the dashboard by its header this frame: the host moves it with
    /// the pointer until the button comes up.
    pub drag: bool,
    /// The player closed the dashboard.
    pub close: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_prefs_come_back_from_their_file_as_they_went() {
        let mut bar = crate::bar::Bar::default();
        (bar.shown, bar.folded) = (Some(true), true);
        bar.read_layout("2,5,v");
        let p = Prefs {
            minimized: true,
            show_activity: false,
            show_footer: true,
            show_vitals: false,
            show_target: true,
            locked: true,
            opacity: 0.6,
            size: 120,
            left: Some(Drawer::Files),
            right: None,
            moved: vec![Drawer::Remote, Drawer::Pinned, Drawer::Report],
            pinned: vec![Setting::Blast, Setting::NavReach],
            at: Some((412, -3)),
            lua: Some((430, 600)),
            sort: Some((700, 500)),
            oracle: [Some((720, 610)), None, Some((230, 160))],
            day_night: true,
            day_night_box: true,
            bar,
        };
        assert_eq!(Prefs::from_text(&p.to_text()), p);
        let unsaid = Prefs::default();
        assert_eq!(unsaid.bar.shown, None);
        assert_eq!(Prefs::from_text(&unsaid.to_text()), unsaid);
    }

    #[test]
    fn a_file_with_nonsense_keeps_the_prefs_it_starts_with() {
        let p = Prefs::from_text(
            "size = huge\nopacity = 9\nleft = nowhere\nright = report\nwhat = ever\n",
        );
        assert_eq!(p.size, 100);
        assert!((p.opacity - 1.0).abs() < f32::EPSILON);
        assert_eq!((p.left, p.right), (None, None));
    }
}
