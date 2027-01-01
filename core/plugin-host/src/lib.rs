//! The plugin host: loads plugin packages into VMs, holds each to the world's policy, turns each
//! frame into events, runs timers, keeps each plugin's store and declared windows, and answers the server's
//! plugin audit.
//!
//! **Depends on** the interface (`pyreal-plugin-api`) and the frames and textures of a plugin's own
//! windows (`pyreal-plugin-immediate`), and on the game as the client reaches
//! it: the runtime's frame hook (`pyreal-client-runtime`), the object model
//! (`pyreal-client-model`), the view (`pyreal-client-contract`), the identifiers
//! (`pyreal-primitives`), the game rules
//! objects are classified by (`pyreal-rules`), the appraisal's wire types and the message codecs (`pyreal-protocol`),
//! the wield requirements the examine window shows (`pyreal-presentation`) and
//! the game-data decoders (`pyreal-assets`, for the landblocks and cells plugins read), the sound
//! decoders (`pyreal-audio`, for the sounds plugins play), the portal
//! store's types (`pyreal-navigation`, for journeys and what the store knows), the dungeon cells'
//! shapes the patrol's hazards are read from (`pyreal-physics`); on the packages
//! crate (`pyreal-plugin-package`) for packages and their manifests; on the automation engine
//! (`pyreal-automation`), which it runs each frame over the session ([`automation`]); `toml` reads the
//! world's policy document and `regex` matches loot profiles' patterns. **Used by** the client, which
//! loads plugins, and by the client shell, which reads the declared windows
//! for the plugin window renderer and hands back clicks.
//!
//! **Must never** name a crate under `pyreal/client/` (`cargo xtask seams`, `seam: plugin-host
//! names no client crate`), do I/O, or know which script engine it runs: packages arrive through
//! a [`PluginSource`], stores leave through a [`PluginStorage`], and the engine is a
//! [`ScriptEngine`].
//!
//! # A frame
//!
//! The host is installed into the runtime as its frame hook ([`PluginHook`]). Each frame, in
//! order:
//!
//! 1. loads, unloads and reloads asked for since the last frame are carried out;
//! 2. the frame's state becomes events ([`observe`]), then the frame's chat lines, the commands
//!    the player typed, the clicks on plugin windows and the timers that came due;
//! 3. each event is delivered to every running plugin that listens for it, in load order;
//! 4. what the plugins asked for goes back to the frame: lines to print and to hide, the command
//!    words claimed, and the next queued action's requests ([`actions`]).
//!
//! # Gestures and automation
//!
//! A click on a plugin's window or a command it registered is a player gesture: for
//! [`actions::ACTIVATION_SECS`] of the frame clock after it, the plugin's actions are interactive.
//! An action with no gesture behind it is automated. Every plugin may act either way; the world's
//! policy says which domains it allows with a gesture, without one, or not at all
//! ([`pyreal_plugin_api::WorldPolicy`]), and an action it does not allow fails as
//! `denied_by_world`. A world that publishes no policy allows everything.
//!
//! # Which plugins load
//!
//! The host has two kinds of source: the packages the player named to load (the explicit source,
//! [`PluginHost::new`]), which load at once; and the plugins it finds, each listed in the plugin
//! panel (`/plugin`) and loaded once the player enables it (ticks it), which the host remembers. A
//! found plugin from a plugins folder or among the ones that come with the client
//! ([`PluginHost::with_found`]) waits for its tick; one a launcher offers
//! ([`PluginHost::with_offered`]: its installs and the player's own folders) is ticked the first
//! time the host sees it. After that the player's tick decides, and a plugin they disable stays
//! off. A plugin's windows and HUDs open only when the player asks: from the plugin bar, or by the
//! plugin while answering the player; logging out closes them all.
//!
//! The chat says, one line each, when a plugin is loaded (at the start, or for any reason but the
//! player's Enable or Reload), reloaded, unloaded (for any reason but Disable), enabled and
//! disabled, by the name its manifest gives it.
//!
//! # Faults
//!
//! A failing handler's error is told in the chat, one line, and written with its traceback to the
//! client's log. Ten failures within a minute, or three entries stopped at their stop (the larger of
//! the budget and [`pyreal_plugin_api::Limits::stop_ms`]) within a minute, suspend the plugin; the
//! player is told, and `/plugin reload <id>` starts it again.
//!
//! # A frame's time
//!
//! Besides each entry's budget, a plugin's entries in one frame together have a share of the
//! frame ([`PLUGIN_FRAME_BUDGETS`] entries' budgets), and all plugins' together a larger one
//! ([`FRAME_BUDGETS`]). Past either, the events still due for a plugin wait, in order, for the
//! next frame, and are delivered before its new ones. A plugin's time past its own share is carried
//! into the frames after (at most [`MAX_DEBT_FRAMES`] shares), so a long entry costs it the frames
//! that follow. Loading a plugin is not held to its share (it has a budget of its own), though the
//! time is counted. The time is the machine's monotonic clock's, or that of the clock the host is
//! given ([`PluginHost::with_vm_clock`]).
//!
//! The runner of RynthSuite's metas is held to its budget itself: an entry is stopped there, no
//! time is carried over, and thirty frames past its share within a minute suspend it.

#![forbid(unsafe_code)]

pub mod actions;
mod audio;
pub mod automation;
pub mod ballistics;
pub mod batch;
pub mod bindings;
pub mod botwords;
pub mod calls;
/// A plugin's windows of its own drawing: their frames, textures and input.
pub use pyreal_plugin_immediate as immediate;
pub mod character;
pub mod chase;
pub mod clients;
pub mod clock;
pub mod combat_events;
pub mod gamedata;
pub mod import;
pub mod loot;
pub mod messages;
pub mod metfile;
pub mod nav;
pub mod navfile;
pub mod net;
pub mod notes;
pub mod observe;
pub mod overlay;
pub mod package;
pub mod pattern;
pub mod peers;
pub mod pictures;
pub mod places;
pub mod policy_doc;
pub mod policy_source;
pub mod quest_flags;
pub mod quests;
pub mod reads;
pub mod scripts;
pub mod search;
pub mod services;
pub mod session;
pub mod shown;
pub mod sights;
pub mod slot;
pub use pyreal_plugin_package::source;
pub mod status;
pub mod storage;
pub mod toolbar;
pub mod trail;
pub mod usdfile;

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use pyreal_client_contract::chat::interface::ChatMessage;
use pyreal_client_contract::panels::map::MapClick;
use pyreal_client_runtime::frame_hook::{FrameHook, HookFrame, PluginQueryAnswer, WorldLight};
use pyreal_client_runtime::perf_parts::{self, Part};
use pyreal_plugin_api::audit::{self, AuditEntry};
use pyreal_plugin_api::{
    ApiVersion, AutoDomain, Backing, Context, Event, Game, HostCapability, Limits, Manifest,
    ScriptEngine, ScriptError, ScriptErrorKind, ScriptInstance, Value, WorldPolicy,
};
use pyreal_plugin_api::{BotFeature, Gate, GateContext, PolicyOrigin, PolicySource};

use crate::calls::{Call, Shared};
pub use crate::clock::{MachineClock, VmClock};
pub use crate::net::{HttpRequest, HttpResponse, NoNet, PluginNet, TableNet};
pub use crate::notes::{Note, Suspension};
pub use crate::overlay::{OverlayView, Overlays};
pub use crate::package::{Package, PackageError, PluginSource, StaticSource};
pub use crate::peers::{BusEndpoint, LocalBus, NoPeers, PeerMessage, PluginPeers};
use crate::slot::{Scope, SlotState, Status, Window};
pub use crate::storage::{
    FolderLimit, MemoryFiles, MemoryStorage, NoFiles, PluginFiles, PluginStorage,
};

/// The host's own command verb: `/plugin`.
pub const HOST_VERB: &str = "plugin";

/// The shop window's command: `/shop Name` opens it on that player's Shop, `/shop` on the player
/// selected, `/shop close` closes it.
pub const SHOP_VERB: &str = "shop";

/// The owner id of the host's own window, the plugin panel, in [`PluginHost::windows`], and of its
/// own stores and data folder (the import folder). It is in the namespace no plugin may take
/// ([`pyreal_plugin_api::PluginId::is_reserved`]), so no plugin reaches what is kept under it.
pub const HOST_ID: &str = "dereth.plugins";

/// The host's store scope for the player's tick on each found plugin: plugin id to `true` where
/// it is ticked, `false` where it was unticked. A plugin with neither was never ticked or unticked.
pub const TICKED_SCOPE: &str = "ticked";

/// A plugin the host found, as it lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundInfo {
    pub id: String,
    pub name: String,
    pub version: String,
    /// Whether the player ticked it.
    pub on: bool,
}

/// A part of the client listed first among the plugins, its version [`BUILT_IN`]: the client keeps
/// its switch, and its id has no dot, so no plugin has it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuiltIn {
    pub id: &'static str,
    pub name: &'static str,
    /// What it does, shown while it is chosen on the panel.
    pub about: &'static str,
    pub on: bool,
}

/// What a [`BuiltIn`]'s version reads.
pub const BUILT_IN: &str = "Built-In";

/// The plugin panel's window id.
pub const PANEL: &str = "panel";

/// What the panel and `/plugin list` say while there is no plugin.
pub const NO_PLUGINS: &str = "No plugins yet.";

/// The window id of the toasts, under the host's own id.
pub const TOASTS: &str = "toasts";

/// How long, in seconds, the window over which failures are counted is.
const FAULT_WINDOW: f64 = 60.0;
/// Failures within the window that suspend a plugin.
const MAX_ERRORS: usize = 10;
/// Budget overruns within the window that suspend a plugin.
const MAX_OVERRUNS: usize = 3;
/// A plugin's share of one frame, in entries' budgets: all its entries in the frame together.
pub const PLUGIN_FRAME_BUDGETS: f64 = 2.0;
/// All plugins' share of one frame together, in entries' budgets.
pub const FRAME_BUDGETS: f64 = 3.0;
/// The share of the time from one frame to the next that a plugin's long work (`task.checkpoint`)
/// may take in a frame, up to the plugin's share of the frame.
pub const LONG_WORK_SHARE: f64 = 0.25;
/// The most rounds of long work carried on in one frame, each plugin's piece in turn.
pub const LONG_WORK_ROUNDS: usize = 256;
/// The most of a plugin's time past its share of a frame carried into the frames after, in shares.
const MAX_DEBT_FRAMES: u32 = 64;
/// Frames past its share within the window that suspend the runner of RynthSuite's metas.
const MAX_FRAME_OVERRUNS: usize = 30;
/// How long, in seconds, the runner suspended for its time stays so before it starts again: the
/// first time, and the most, twice as long each time in between until it runs that long.
const RUNNER_BACK: (f64, f64) = (10.0, 600.0);
/// The most events held for a plugin for later frames.
const MAX_BACKLOG: usize = 1000;
/// How often stores are written out, in seconds.
const FLUSH_INTERVAL: f64 = 60.0;
/// The prefix of the host's own lines in the chat window.
const PREFIX: &str = "[Plugins] ";

/// What a host is.
#[derive(Debug, Clone)]
pub struct HostConfig {
    /// `host.name`: `dereth-desktop`, `dereth-test`, …
    pub name: String,
    /// `host.version`.
    pub version: String,
    /// The contract version it implements (`host.info().api`): [`ApiVersion::CURRENT`], unless it
    /// is built to claim another.
    pub api: ApiVersion,
    pub capabilities: Vec<HostCapability>,
    /// Whether it can tell who changed the selection: where it cannot, `world.selection_changed`
    /// says `unknown`.
    pub selection_source: bool,
    /// Operations, events, actions and capabilities this host takes as added in a later contract
    /// version than the schema says, each by name with that version: a host built ahead of a
    /// minor not yet released, and the tests of how a plugin meets a newer contract.
    pub later: BTreeMap<String, ApiVersion>,
    pub limits: Limits,
    /// The world's policy for automation.
    pub policy: WorldPolicy,
    /// Where [`Self::policy`] came from, and when.
    pub policy_origin: PolicyOrigin,
    /// The most bytes one plugin's store may hold in one scope.
    pub store_quota: usize,
    /// Ask the source once a second which packages changed, and reload those plugins: the
    /// author's edit-and-see loop.
    pub watch: bool,
    /// The actions this host has no way to carry out (a host inside another client, which reaches
    /// the game only through that client's own add-on calls): each fails at once as
    /// `unavailable`.
    pub unavailable: Vec<&'static str>,
    /// The actions this host cannot carry out just now, each with why: each fails at once as
    /// `unavailable (why)`. A host whose means come and go changes them as they do
    /// ([`PluginHost::set_unavailable`]).
    pub unavailable_now: Vec<(&'static str, String)>,
    /// The host's own switches on the plugin panel, below the plugin list: each an id and its
    /// label. Each is off until the host or the player turns it on ([`PluginHost::switch`]).
    pub panel_switches: Vec<(&'static str, String)>,
    /// How far it backs the capabilities it offers, where that is less than fully: one it keeps
    /// and does not draw, or whose parts it keeps and does not draw. Any other it offers it backs
    /// fully.
    pub backing: BTreeMap<HostCapability, Backing>,
    /// The frame facts it fills (`frame.facts`): [`observe::GAME_FACTS`], and
    /// [`observe::SCREEN_FACTS`] where it draws a window.
    pub facts: Vec<&'static str>,
}

impl HostConfig {
    /// Whether a plugin of manifest `m` may use `name` (an operation, an event, an action or a
    /// capability), added in contract version `since`: from 1.0, only what is no newer than the
    /// version it declares, or what belongs to a capability its manifest lists; anything else is
    /// not there for it, as on an older host. Before 1.0 nothing is held back.
    #[must_use]
    pub fn admits(&self, m: &Manifest, name: &str, since: ApiVersion) -> bool {
        let since = self.later.get(name).copied().unwrap_or(since);
        self.api.admits(m.api, since) || m.lists_capability_of(name)
    }

    /// A host named `name` offering `capabilities`, with the default limits.
    #[must_use]
    pub fn new(name: &str, capabilities: Vec<HostCapability>) -> Self {
        Self {
            name: name.to_owned(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
            api: ApiVersion::CURRENT,
            capabilities,
            selection_source: true,
            later: BTreeMap::new(),
            limits: Limits::default(),
            policy: WorldPolicy::unpublished(),
            policy_origin: PolicyOrigin::unpublished(),
            store_quota: calls::SCOPE_QUOTA,
            watch: false,
            unavailable: Vec::new(),
            unavailable_now: Vec::new(),
            panel_switches: Vec::new(),
            backing: BTreeMap::new(),
            facts: observe::GAME_FACTS.to_vec(),
        }
    }

    /// Each capability it offers, by name, with how far it backs it (`host.info().capabilities`).
    #[must_use]
    pub fn backings(&self) -> Value {
        Value::Map(
            self.capabilities
                .iter()
                .map(|c| {
                    let b = self.backing.get(c).cloned().unwrap_or_default();
                    (c.name().to_owned(), b.to_value())
                })
                .collect(),
        )
    }
}

/// A click or a change on a plugin's window, from whatever renders it.
#[derive(Debug, Clone, PartialEq)]
pub enum UiInput {
    Click {
        node: String,
    },
    /// A toggle's new value, or another input's.
    Change {
        node: String,
        value: Value,
    },
    /// A list's selected rows, from 1; and the column the pointer chose them in, from 1, when
    /// it did.
    Select {
        node: String,
        rows: Vec<i64>,
        column: Option<i64>,
    },
    Close,
    /// The window's minimize button pressed: a window declared `minimize = true` rolls up to its
    /// title bar.
    Minimize,
    /// The minimize button of a window rolled up pressed again: it is shown whole.
    Restore,
    /// A resizable window given a new size, in character cells and lines.
    Resize {
        width: i64,
        height: i64,
    },
    /// The wheel turned over a canvas that takes the pointer (`wheel` notches, up positive), or
    /// the pointer dragged across it with its left button held (`dx`, `dy` this move); `x`, `y`
    /// where the pointer is. All in the canvas's own pixels.
    Canvas {
        node: String,
        x: f64,
        y: f64,
        wheel: f64,
        dx: f64,
        dy: f64,
    },
}

/// One hotkey a plugin declared (a `hotkey` node in one of its windows): the command it runs and
/// the key it asks for; the front end binds the key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hotkey {
    pub plugin: String,
    pub window: String,
    /// The node's id, which a press names.
    pub node: String,
    /// The command line it runs, as typed after the `/`.
    pub command: String,
    pub text: String,
    /// The key it asks for (`Ctrl+Shift+F5`), when it names one.
    pub key: Option<String>,
}

/// One command a plugin claimed (`commands.add`): the plugin, the verb typed after the `/`, and
/// what the plugin says it does. An interface may put it on a control of its own (a hotbar slot),
/// which runs it as the player typing it would ([`PluginHost::run_command`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    pub plugin: String,
    pub verb: String,
    pub help: String,
}

/// One plugin on the plugin bar: what it is called, what it is doing (`running`, `paused`, `idle`
/// as it says, or `error` when it has stopped on a fault), and its main window (`main`, else its
/// first) and whether that is open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BarEntry {
    pub id: String,
    pub name: String,
    pub state: String,
    pub window: Option<String>,
    pub open: bool,
}

/// The store scope, under the host's own id, of the interface's remembered places and sizes, by
/// character.
pub const LAYOUT_SCOPE: &str = "layout";

/// One loaded plugin as a list shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginInfo {
    pub id: String,
    pub name: String,
    pub version: String,
    pub status: String,
    /// The reason, for a faulted or suspended plugin.
    pub reason: Option<String>,
    /// The permissions its manifest names: what it says it uses.
    pub permissions: Vec<String>,
    /// Whether the session is in one of its contexts.
    pub active: bool,
    /// Its contexts, by name.
    pub contexts: Vec<String>,
}

/// Why a plugin starts or stops, for the line the chat is told of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Why {
    /// The client's start, or any other reason: `loaded.`, `unloaded.`.
    Other,
    /// The player's Enable: `enabled.`.
    Enable,
    /// The player's Disable: `disabled.`.
    Disable,
    /// A reload (the player's, or an edited plugin's files): `reloaded.`.
    Reload,
    /// The host's own package (the meta runner): said nowhere.
    Builtin,
}

#[derive(Debug)]
enum Pending {
    Load(Package, Why),
    Unload(String, Why),
    Reload(String, Why),
}

impl Pending {
    /// The plugin it is for.
    fn id(&self) -> Option<String> {
        match self {
            Self::Load(p, Why::Builtin) => p.host_manifest().ok().map(|m| m.id.to_string()),
            Self::Load(p, _) => p.manifest().ok().map(|m| m.id.to_string()),
            Self::Unload(id, _) | Self::Reload(id, _) => Some(id.clone()),
        }
    }
}

/// One row of the plugin panel: a plugin as the list shows it, whether it runs, and the player's
/// tick on it (none for a plugin named to load, which is not ticked).
#[derive(Debug, Clone)]
struct PanelRow {
    info: PluginInfo,
    running: bool,
    ticked: Option<bool>,
    /// What it does, for a part of the client ([`BuiltIn`]), which is not reloaded.
    built_in: Option<&'static str>,
}

/// A plugin's name as its notice on the character screen tells it: [`told_name`]'s, rid of the
/// characters nothing is drawn for, or its id where that leaves nothing.
fn notice_name(m: &pyreal_plugin_api::Manifest) -> String {
    let name = shown::bounded(&shown::seen(&m.name), shown::NAME);
    if name.is_empty() {
        m.id.to_string()
    } else {
        name
    }
}

/// A plugin's name as the host's lines tell it: its manifest's, on one line and cut to its length,
/// or its id where it has none.
fn told_name(m: &pyreal_plugin_api::Manifest) -> String {
    let name = shown::bounded(&m.name, shown::NAME);
    if name.is_empty() {
        m.id.to_string()
    } else {
        name
    }
}

/// A question put to the character's kind, as the plugins hear it.
fn put_question_type(confirmation_type: i32) -> &'static str {
    match confirmation_type {
        1 => "allegiance",
        4 => "fellowship",
        _ => "yes_no",
    }
}

/// A line of the host's own in the chat window.
pub(crate) fn host_line(text: &str) -> ChatMessage {
    let text = pyreal_plugin_api::engine::console_line(text);
    ChatMessage {
        feedback: pyreal_client_contract::feedback::Feedback::LOCAL,
        ty: observe::chat_type("system").unwrap_or(5),
        body: format!("{PREFIX}{text}"),
        prefix: None,
        window: 0,
        spell_words: false,
    }
}

/// The chat's line for an error the plugin of `st` met (`text`, its traceback after its first
/// line): the first line alone, under the plugin's name, and for an entry stopped by its time
/// budget (`budget`) without where it was running. The text goes to the client's log.
pub(crate) fn error_line(st: &mut SlotState, text: &str, budget: bool) -> String {
    st.write_log(tracing::Level::WARN, text);
    let mut first = text.lines().next().unwrap_or_default();
    if budget {
        first = first.split(" (at ").next().unwrap_or_default();
    }
    format!(
        "{}: {}",
        told_name(&st.manifest),
        shown::bounded(first, shown::LINE)
    )
}

/// The chat's line for a line plugin `m` printed: on one line, cut to its length, under the
/// plugin's name.
pub(crate) fn printed_line(m: &pyreal_plugin_api::Manifest, line: &str) -> ChatMessage {
    ChatMessage {
        feedback: pyreal_client_contract::feedback::Feedback::LOCAL,
        ty: 0,
        body: format!("[{}] {}", told_name(m), shown::one_line(line, shown::LINE)),
        prefix: None,
        window: 0,
        spell_words: false,
    }
}

/// One source of found plugins.
#[derive(Debug)]
struct FoundSource {
    source: Box<dyn PluginSource>,
    /// A launcher offers them: each is ticked the first time the host sees it.
    offered: bool,
}

struct Slot {
    state: SlotState,
    vm: Option<Box<dyn ScriptInstance>>,
    prints: usize,
}

impl std::fmt::Debug for Slot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Slot")
            .field("id", &self.state.manifest.id)
            .field("status", &self.state.status)
            .finish_non_exhaustive()
    }
}

/// Where an event goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    /// Every running plugin that listens for it.
    All,
    /// One plugin, by id index at the time the event was made.
    One(usize),
}

/// The plugin host.
#[derive(Debug)]
pub struct PluginHost {
    config: HostConfig,
    /// The engines, the first that handles a package's entry running it.
    engines: Vec<Box<dyn ScriptEngine>>,
    source: Box<dyn PluginSource>,
    /// The ids the explicit source offered when it was last read: the plugins named to load.
    explicit: BTreeSet<String>,
    /// The sources of the plugins the host finds, in the order they were given: listed, and
    /// loaded only once ticked ([`Self::with_found`], [`Self::with_offered`]).
    found: Vec<FoundSource>,
    /// What [`Self::found`] offered when it was last read: id, name, version.
    found_known: Vec<(String, String, String)>,
    /// The found packages whose manifest does not read, each told once: where, and why.
    found_unread: BTreeSet<(String, String)>,
    /// The player's tick on each found plugin, as the host's store keeps it: on, or off where
    /// they unticked it; a plugin with none is off.
    ticks: std::collections::BTreeMap<String, bool>,
    /// The windows each reloading plugin had open, for it to open again as it declares them.
    carried_open: std::collections::BTreeMap<String, BTreeSet<String>>,
    storage: Box<dyn PluginStorage>,
    plugins: Vec<Slot>,
    pending: VecDeque<Pending>,
    /// `/ra` words a window's buttons asked for, answered with the next frame's game.
    window_words: Vec<Vec<String>>,
    /// The files picked for the Profile file menu's Import, by name, with the text or why it could
    /// not be read, for the next frame.
    imports: Vec<(String, Result<String, String>)>,
    /// What an import set for this computer, for the interface to take.
    imported_display: Vec<(&'static str, f64)>,
    /// A route's chat lines that are no bot's command, taken as typed with the next frame.
    route_lines: Vec<String>,
    observer: observe::Observer,
    /// The fights' typed events, decoded from the frame's messages.
    fights: combat_events::CombatTracker,
    /// The player's input since the last frame, in the order it came: each on a plugin's own
    /// window or bar button for that plugin, and each press on the game's map (no plugin's) for
    /// every plugin listening.
    ui_inbox: VecDeque<(Option<String>, Event)>,
    /// The area plugins' windows of their own drawing are drawn in, as the presentation last
    /// said: its width and height in their logical pixels, and the screen's pixels to one.
    immediate_screen: Option<(f64, f64, f64)>,
    /// The scripts' windows are hidden: a question of Pyreal's is on the screen.
    scripts_covered: bool,
    /// The script's window whose close button is held.
    close_held: Option<(String, u32, scripts::windows::Key)>,
    /// Textures of plugins since unloaded, which the presentation is yet to let go.
    immediate_gone: Vec<(String, u32)>,
    /// Events told one plugin at the next frame that are no gesture of the player's (the screen
    /// its own windows are drawn on, as it starts).
    told: VecDeque<(String, Event)>,
    shared: Shared,
    last_flush: Option<f64>,
    now: f64,
    claimed_once: bool,
    /// When the source was last asked what changed.
    last_watch: f64,
    /// The plugin panel: the plugins, their state, and the buttons that act on the chosen one.
    panel: Option<Window>,
    /// The panel's chosen plugin, by id.
    panel_chosen: Option<String>,
    /// The client's own parts listed among the plugins, and the switches the player asked of them.
    built_in: Vec<BuiltIn>,
    built_in_asks: Vec<(&'static str, bool)>,
    /// The player has unlocked the plugins' HUDs (`/plugin huds`): a press on one moves it, and its
    /// controls take no input until they are locked again.
    huds_unlocked: bool,
    /// The host's panel switches that are on, by id.
    switches_on: BTreeSet<String>,
    /// The other clients on this machine.
    peers: Box<dyn PluginPeers>,
    /// The Clients list: the other Pyreal clients on this machine and the requests meant for
    /// this one.
    clients: clients::Clients,
    /// The plugins' HTTPS requests.
    net: Box<dyn PluginNet>,
    /// The plugins' data folders.
    files: Box<dyn PluginFiles>,
    /// Every marker, resolved at the last frame.
    overlays: Overlays,
    /// Each running plugin's batch of world drawing at the last frame, by the plugin's id.
    batches: Vec<(String, std::sync::Arc<batch::Batch>)>,
    /// The journey trail as last drawn: its trip, the way it was drawn along, its line and since
    /// when (frame time) it has been coming in.
    trail_drawn: Option<trail::Drawn>,
    /// The journey trail going out, replaced or ended: its line as last drawn, and since when.
    trail_going: Option<(Vec<pyreal_primitives::Position>, f64, f32)>,
    /// The plugins' paths drawn last frame, and since when (frame time) each has been coming in.
    paths_drawn: Vec<(overlay::OverlayView, f64)>,
    /// The plugins' paths removed, going out where they were last drawn, and since when.
    paths_going: Vec<(overlay::OverlayView, f64)>,
    /// Whether the policy changed since plugins last heard it.
    policy_changed: bool,
    /// The world's policy on its way ([`Self::world_policy_coming`]): nothing loads or runs till
    /// it comes.
    policy_coming: Option<std::sync::mpsc::Receiver<(WorldPolicy, PolicyOrigin)>>,
    /// Chat lines read since the login for a `Client rules:` line
    /// ([`policy_source::WELCOME_LINES`]).
    welcome_lines: usize,
    /// The address a `Client rules:` line named since the login, once its fetch has begun.
    welcome_fetch: Option<String>,
    /// Whether that fetch is still on its way.
    welcome_in_flight: bool,
    /// The id of the host's last fetch of the policy a `Client rules:` line named: each fetch has
    /// its own, counting down from -1 (plugins' requests count up from 1), so an answer to an
    /// earlier session's fetch is never read as the new one's.
    welcome_request: i64,
    /// The part of the session the last frame was in; none before the first frame.
    context: Option<Context>,
    /// The toasts' window, while any shows.
    toasts: Option<Window>,
    /// Hotkeys pressed since the last frame: plugin and node.
    hotkeys_pressed: Vec<(String, String)>,
    /// Commands the player ran from the interface's own controls, `(plugin, verb)`, for the next
    /// frame.
    commands_run: Vec<(String, String)>,
    /// The files plugins asked the player for, and the files the one in front is offered.
    import: import::Import,
    /// The game's data files, for the plugins that read landblocks and cells.
    game_data: Box<dyn gamedata::PluginGameData>,
    /// Whether the interface shown draws the plugin windows (the toasts among them).
    windows_shown: bool,
    /// All plugins' time in the VMs this frame.
    frame_spent: std::time::Duration,
    /// When the metas' runner, suspended for its time, starts again.
    runner_back: Option<f64>,
    /// How long it waits the next time, and when it was last suspended.
    runner_wait: (f64, f64),
    /// When the last frame began, and the time from it to this one, in seconds.
    last_frame: Option<f64>,
    /// The world's light, and where the selected object is, as the last frame had them.
    light: Option<WorldLight>,
    selected_at: Option<pyreal_primitives::Position>,
    frame_gap: f64,
    /// What the time in the VMs is read from.
    vm_clock: Box<dyn VmClock>,
    /// A plugin is being loaded: its entry is not held to its share of the frame.
    loading: bool,
    /// A plugin's entry chunk is running: a failure there is told as its failure to load.
    entry_chunk: bool,
    /// The toasts the chat has been told of, while the interface shown draws none.
    toasts_told: Vec<(String, String, f64)>,
    /// The settings folder: the automation log and settings live in its `automation` folder.
    automation_dir: Option<std::path::PathBuf>,
    /// The suite folder the settings are kept in; `RynthSuite` inside `automation_dir` when none.
    suite_dir: Option<std::path::PathBuf>,
    /// For a run on a simulated clock: the automation log's time of day at frame time 0.
    automation_wall: Option<u64>,
    /// For a simulation: the engine reads the frame time alone, with no real time added.
    automation_steady: bool,
    /// The player's Keep and Junk marks, for each engine made this session.
    automation_marks: std::collections::BTreeMap<u32, pyreal_automation::Mark>,
    /// The interface's Automations switch, for the engines opened after.
    automations_allowed: bool,
    /// The next login's engine waits for Start, with this line in the log (a reconnect's).
    automation_login_hold: Option<String>,
    /// Leases the automation engine ended, for their plugins at the next frame.
    lease_events: Vec<(String, Event)>,
    /// The address of the world's own weakness table, from its list entry.
    weakness_url: Option<String>,
    /// The id of the host's last fetch of that table, counting down from [`WEAKNESS_REQUESTS`].
    weakness_request: i64,
    /// The creature selected and its weakness table row in a sentence, for its tooltip.
    selected_weakness: Option<(u32, String)>,
    /// The session's era by name, for Pyreal's weakness table.
    weakness_era: &'static str,
    /// RynthLua's scripts, in a host that runs them.
    scripts: Option<Box<scripts::Scripts>>,
}

/// The host's own fetches of a world's weakness table have ids from here down, apart from the
/// plugins' (from 1 up) and the welcome line's (from -1 down).
const WEAKNESS_REQUESTS: i64 = -(1 << 40);

/// The part of the session a frame is in: the world while a character is in it, the character
/// creation screens while they are up, and before the world otherwise.
#[must_use]
pub fn context_of(frame: &HookFrame<'_>) -> Context {
    // In the world once the character is there and named: a plugin finds its character's store
    // open as it begins there.
    if frame.view.player().is_some() && frame.view.character_name().is_some() {
        Context::World
    } else if frame.session.creating_character {
        Context::Chargen
    } else {
        Context::Pregame
    }
}

/// Whether event `e` answers one of the player's gestures: an input on the plugin's own window or
/// its bar button, or one of its commands typed, bound to a key or put on a slot.
fn answers_the_player(e: &Event) -> bool {
    e.name == "command" || e.name.starts_with("ui.")
}

/// Whether input on a plugin's own window is the player's gesture: a click or a change on it.
/// The pointer moving over a window of its own drawing or leaving it, and its focus coming or
/// going, are not; nor is the end of a drag it started, which is a gesture only as a drop on its
/// own window (`ui.dropped`).
fn is_gesture(e: &Event) -> bool {
    match e.name.as_str() {
        "ui.drag_ended" => false,
        pyreal_plugin_immediate::route::INPUT_EVENT => !matches!(
            e.data.get("kind").as_str(),
            Some("move" | "left" | "focus" | "blur")
        ),
        _ => true,
    }
}

/// The active plugins' windows of their own drawing, each frame with the textures it is drawn
/// with, in the order `router` draws them: back to front. An inactive plugin's are left out.
fn immediate_stack<'a>(
    plugins: &'a [Slot],
    router: &pyreal_plugin_immediate::Router,
    covered: bool,
) -> Vec<(String, pyreal_plugin_immediate::route::Drawn<'a>)> {
    let mut stack: Vec<_> = plugins
        .iter()
        .filter(|s| s.state.active && !(covered && s.state.script.is_some()))
        .filter_map(|s| {
            s.state.immediate.as_ref().map(|f| {
                (
                    s.state.manifest.id.to_string(),
                    (f, &s.state.immediate_textures),
                )
            })
        })
        .collect();
    router.order(&mut stack);
    stack
}

impl PluginHost {
    #[must_use]
    pub fn new(
        config: HostConfig,
        engine: Box<dyn ScriptEngine>,
        source: Box<dyn PluginSource>,
        mut storage: Box<dyn PluginStorage>,
    ) -> Self {
        let command_keys =
            bindings::Bindings::read(storage.load(HOST_ID, bindings::SCOPE).as_deref());
        Self {
            config,
            engines: vec![engine],
            source,
            explicit: BTreeSet::new(),
            found: Vec::new(),
            found_known: Vec::new(),
            found_unread: BTreeSet::new(),
            ticks: std::collections::BTreeMap::new(),
            carried_open: std::collections::BTreeMap::new(),
            storage,
            plugins: Vec::new(),
            pending: VecDeque::new(),
            window_words: Vec::new(),
            imports: Vec::new(),
            imported_display: Vec::new(),
            route_lines: Vec::new(),
            observer: observe::Observer::default(),
            fights: combat_events::CombatTracker::new(),
            ui_inbox: VecDeque::new(),
            immediate_screen: None,
            scripts_covered: false,
            close_held: None,
            immediate_gone: Vec::new(),
            told: VecDeque::new(),
            shared: Shared {
                bindings: bindings::Bindings::with_commands(command_keys),
                ..Shared::default()
            },
            last_flush: None,
            now: 0.0,
            claimed_once: false,
            last_watch: 0.0,
            panel: None,
            panel_chosen: None,
            built_in: Vec::new(),
            built_in_asks: Vec::new(),
            huds_unlocked: false,
            switches_on: BTreeSet::new(),
            peers: Box::new(NoPeers),
            clients: clients::Clients::new(std::process::id()),
            net: Box::new(NoNet::default()),
            files: Box::new(NoFiles),
            overlays: Overlays::default(),
            batches: Vec::new(),
            trail_drawn: None,
            trail_going: None,
            paths_drawn: Vec::new(),
            paths_going: Vec::new(),
            policy_changed: false,
            policy_coming: None,
            welcome_lines: 0,
            welcome_fetch: None,
            welcome_in_flight: false,
            welcome_request: 0,
            context: None,
            toasts: None,
            hotkeys_pressed: Vec::new(),
            commands_run: Vec::new(),
            import: import::Import::default(),
            game_data: Box::new(gamedata::NoGameData),
            windows_shown: true,
            toasts_told: Vec::new(),
            frame_spent: std::time::Duration::ZERO,
            runner_back: None,
            runner_wait: (RUNNER_BACK.0, 0.0),
            last_frame: None,
            light: None,
            selected_at: None,
            frame_gap: 0.0,
            vm_clock: Box::new(MachineClock::default()),
            loading: false,
            entry_chunk: false,
            automation_dir: None,
            suite_dir: None,
            automation_wall: None,
            automation_steady: false,
            automation_marks: std::collections::BTreeMap::new(),
            automations_allowed: true,
            automation_login_hold: None,
            lease_events: Vec::new(),
            weakness_url: None,
            weakness_request: WEAKNESS_REQUESTS,
            selected_weakness: None,
            weakness_era: "eor",
            scripts: None,
        }
    }

    /// The same host, keeping the automation log and settings under `dir` (the settings
    /// folder).
    #[must_use]
    pub fn with_automation_dir(mut self, dir: std::path::PathBuf) -> Self {
        self.automation_dir = Some(dir);
        self
    }

    /// The same host, keeping the automation settings in the suite folder `dir` (see
    /// [`automation::files::suite::suite_dir`]); with none, `RynthSuite` inside the settings
    /// folder.
    #[must_use]
    pub fn with_suite_dir(mut self, dir: std::path::PathBuf) -> Self {
        self.suite_dir = Some(dir);
        self
    }

    /// Keep the automation log and settings under `dir` from the next login on; `None` keeps
    /// the log in memory.
    pub fn set_automation_dir(&mut self, dir: Option<std::path::PathBuf>) {
        self.automation_dir = dir;
    }

    /// For a run on a simulated clock: the automation log's times follow the frame clock from
    /// `unix_ms` (UTC) at frame time 0, for the engines opened after.
    pub fn set_automation_wall(&mut self, unix_ms: Option<u64>) {
        self.automation_wall = unix_ms;
    }

    /// The engine opened at the next login waits for the player's Start, with `why` in the log,
    /// whatever its settings start by themselves; `None` takes the hold back.
    pub fn hold_automation_at_login(&mut self, why: Option<String>) {
        self.automation_login_hold = why;
    }

    /// The interface's Automations switch: off stops the engine's runs and refuses every start.
    pub fn set_automations_allowed(&mut self, on: bool) {
        self.automations_allowed = on;
        if let Some(n) = self.shared.automation.as_mut() {
            n.set_allowed(on);
        }
    }

    /// For a simulation run at any pace: the engines opened after read the frame time alone,
    /// so a tick's work and timers never depend on how fast the machine runs the frames.
    pub fn set_automation_steady(&mut self, on: bool) {
        self.automation_steady = on;
        if let Some(n) = self.shared.automation.as_ref() {
            n.set_steady_clock(on);
        }
    }

    /// The `https://` address of the world's own weakness table, from its list entry, for the
    /// next login; `None` when it names none.
    pub fn set_weakness_table(&mut self, url: Option<String>) {
        self.weakness_url = url;
    }

    /// The creature selected and its weakness table row in a sentence, as of the last frame.
    #[must_use]
    pub fn selected_weakness(&self) -> Option<(u32, &str)> {
        self.selected_weakness
            .as_ref()
            .map(|(id, w)| (*id, w.as_str()))
    }

    /// The weakness table row for creatures named `name` in a sentence, while a character is in
    /// the world.
    #[must_use]
    pub fn weakness_words(&self, name: &str) -> Option<String> {
        self.shared
            .automation
            .as_ref()
            .and_then(|n| n.weakness.words_for_name(name))
    }

    /// The settings folder the automation keeps its files in, when there is one.
    #[must_use]
    pub fn automation_folder(&self) -> Option<&std::path::Path> {
        self.automation_dir.as_deref()
    }

    /// The suite folder itself, whichever server the character is on.
    #[must_use]
    pub fn suite_root(&self) -> Option<std::path::PathBuf> {
        let inside = automation::files::suite::inside;
        self.suite_dir
            .clone()
            .or_else(|| self.automation_dir.as_deref().map(inside))
    }

    /// The folder the automation's files are in: the folder of the server the character is on in
    /// the suite, else the suite folder itself (`RynthSuite` inside the settings folder when the
    /// host was not told another).
    #[must_use]
    pub fn rynthsuite_folder(&self) -> Option<std::path::PathBuf> {
        self.shared
            .automation
            .as_ref()
            .and_then(automation::Native::server_folder)
            .or_else(|| self.suite_dir.clone())
            .or_else(|| {
                self.automation_dir
                    .as_deref()
                    .map(automation::files::suite::inside)
            })
    }

    /// Read the character's settings into a new engine, the features that were on asked on
    /// again (through the world's rules).
    pub fn reload_automation(&mut self) {
        let Some(mut old) = self.shared.automation.take() else {
            return;
        };
        let world = self.shared.world.clone().unwrap_or_default();
        let character = old.character.clone();
        old.flush_learned();
        // Its actions and walks were judged by the settings it had.
        self.release_character(automation::NATIVE);
        let mut n = automation::Native::open_in(
            self.automation_dir.as_deref(),
            self.suite_dir.as_deref(),
            &world,
            &character,
            self.automation_wall,
        );
        n.set_steady_clock(self.automation_steady);
        n.set_allowed(self.automations_allowed);
        n.weakness.set_world(
            &world,
            Some(self.weakness_era),
            self.weakness_url.as_deref(),
        );
        n.set_marks(self.automation_marks.clone());
        n.go_on_from(&mut old);
        self.shared.automation = Some(n);
    }

    /// The profiles or layouts to choose from and the one in use, while a character is in the
    /// world ([`automation::files::named`]).
    #[must_use]
    pub fn named_list(
        &self,
        kind: automation::files::named::Kind,
    ) -> Option<(Vec<String>, Option<String>)> {
        self.shared.automation.as_ref()?.named_list(kind)
    }

    /// The folder a Loaded files row's files are in, while a character is in the world.
    #[must_use]
    pub fn named_folder(&self, kind: automation::files::named::Kind) -> Option<std::path::PathBuf> {
        self.shared.automation.as_ref()?.named_folder(kind)
    }

    /// A Loaded files row's file menu or list, carried out and told in the chat. A profile loaded
    /// is read into a new engine as an import is, the features that were on staying on. The
    /// layout to put in place, when one was loaded; `layout_now` is the HUD and panel as they
    /// are, for a layout saved.
    pub fn named_file(
        &mut self,
        kind: automation::files::named::Kind,
        act: automation::files::named::Act,
        layout_now: Option<&automation::files::named::LayoutDoc>,
    ) -> Option<automation::files::named::LayoutDoc> {
        let n = self.shared.automation.as_mut()?;
        match n.named(kind, act, layout_now) {
            Ok(done) => {
                if done.reload {
                    self.reload_automation();
                }
                if let Some(n) = self.shared.automation.as_mut() {
                    n.tell(done.line);
                }
                done.layout
            }
            Err(why) => {
                n.tell(why);
                None
            }
        }
    }

    /// Import the file `file` as a new settings profile at the next frame, which knows the
    /// character's items and the world's spells: what came of it is told in the chat.
    pub fn import_profile(&mut self, file: String, text: Result<String, String>) {
        self.imports.push((file, text));
    }

    fn import_profile_now(
        &mut self,
        file: &str,
        text: Result<String, String>,
        frame: &HookFrame<'_>,
    ) {
        let Some(n) = self.shared.automation.as_mut() else {
            return;
        };
        let names = n.names_for_import(frame);
        let text = text.map_err(|why| {
            let file = automation::files::import::shown(file);
            format!("{file}: {why} No settings were changed.")
        });
        match text.and_then(|t| n.import_profile(file, &t, &names)) {
            Ok(done) => {
                self.reload_automation();
                if let Some(n) = self.shared.automation.as_mut() {
                    n.tell(done.line);
                    for l in done.notes {
                        n.tell(l);
                    }
                }
                self.imported_display.extend(done.display);
            }
            Err(why) => n.tell(why),
        }
    }

    /// What an import set for this computer since the last call, by RynthAi's name.
    pub fn take_imported_display(&mut self) -> Vec<(&'static str, f64)> {
        std::mem::take(&mut self.imported_display)
    }

    /// The player's Keep and Junk marks on the items carried, for automation; kept for an
    /// engine made later in the session.
    pub fn set_automation_marks(
        &mut self,
        marks: std::collections::BTreeMap<u32, pyreal_automation::Mark>,
    ) {
        if let Some(n) = self.shared.automation.as_mut() {
            n.set_marks(marks.clone());
        }
        self.automation_marks = marks;
    }

    /// The items automation sent out of the main pack since the last call.
    pub fn take_automation_moved_out(&mut self) -> Vec<u32> {
        self.shared
            .automation
            .as_mut()
            .map(automation::Native::take_moved_out)
            .unwrap_or_default()
    }

    /// What `/ra pets` asked of the Pets tab's window since the last call: `show`, `hide` or
    /// `toggle`.
    pub fn take_pets_window(&mut self) -> Option<String> {
        self.shared
            .automation
            .as_mut()
            .and_then(automation::Native::take_pets_window)
    }

    /// What `/rsort`, or the character's own settings at login, asked of RynthSort's window since
    /// the last call.
    pub fn take_sort_window(&mut self) -> Option<automation::rynth_sort::WindowAsk> {
        self.shared
            .automation
            .as_mut()
            .and_then(automation::Native::take_sort_window)
    }

    /// Whether RynthSort's window is open, which the character's settings keep.
    pub fn set_sort_shown(&mut self, shown: bool) {
        if let Some(n) = self.shared.automation.as_mut() {
            n.set_sort_shown(shown);
        }
    }

    /// A change made in RynthSort's window.
    pub fn sort_ask(&mut self, ask: pyreal_automation::rynth_sort::ScreenAsk) {
        if let Some(n) = self.shared.automation.as_mut() {
            n.sort_ask(ask);
        }
    }

    /// Whether `/ra tradeshop` asked the Trade Shop window open or closed since the last call.
    pub fn take_trade_shop_window(&mut self) -> Option<bool> {
        self.shared
            .automation
            .as_mut()
            .and_then(automation::Native::take_trade_shop_window)
    }

    /// Whether `/ra gear` asked the Active Gear window open or closed since the last call.
    pub fn take_gear_window(&mut self) -> Option<bool> {
        self.shared
            .automation
            .as_mut()
            .and_then(automation::Native::take_gear_window)
    }

    /// Whether `/ra ammo show` asked for the Settings window at its Combat tab since the last
    /// call.
    pub fn take_ammo_window(&mut self) -> bool {
        self.shared
            .automation
            .as_mut()
            .is_some_and(automation::Native::take_ammo_window)
    }

    /// The lines sent for a window to answer (`/ra ginv` from a button or a meta) since the last
    /// call.
    pub fn take_window_lines(&mut self) -> Vec<String> {
        self.shared
            .automation
            .as_mut()
            .map(|n| std::mem::take(&mut n.window_lines))
            .unwrap_or_default()
    }

    /// The words after each `/ro` since the last call, for RynthOracle's windows.
    pub fn take_oracle_words(&mut self) -> Vec<String> {
        self.shared
            .automation
            .as_mut()
            .map(|n| std::mem::take(&mut n.oracle_words))
            .unwrap_or_default()
    }

    /// The words after each `/rv` since the last call, for RynthVision's window.
    pub fn take_vision_words(&mut self) -> Vec<String> {
        self.shared
            .automation
            .as_mut()
            .map(|n| std::mem::take(&mut n.vision_words))
            .unwrap_or_default()
    }

    /// The ambient light the world was drawn with in the last frame.
    #[must_use]
    pub const fn world_light(&self) -> Option<WorldLight> {
        self.light
    }

    /// Where the selected object stood in the last frame, while it is out in the world.
    #[must_use]
    pub const fn selected_at(&self) -> Option<pyreal_primitives::Position> {
        self.selected_at
    }

    /// The client's own floor under the world's ambient light, `0xRRGGBB`; 0 for none. A plugin's
    /// floor and this one light together, each channel the brighter of the two.
    pub fn set_own_light(&mut self, floor: u32) {
        self.shared.own_light = floor;
    }

    /// Whether Auto-Loot asked for the main pack to be tidied since the last call.
    pub fn take_automation_tidy(&mut self) -> bool {
        self.shared
            .automation
            .as_mut()
            .is_some_and(automation::Native::take_tidy)
    }

    /// The items Auto-Loot picked up by a Sell rule to be marked Junk since the last call, by id.
    pub fn take_automation_junk(&mut self) -> Vec<u32> {
        self.shared
            .automation
            .as_mut()
            .map(automation::Native::take_to_junk)
            .unwrap_or_default()
    }

    /// The player changed Auto-Combat's rules in the Automation window.
    pub fn set_combat_rules(&mut self, rules: pyreal_automation::MonsterRules) {
        if let Some(n) = self.shared.automation.as_mut() {
            n.set_combat_rules(rules);
        }
    }

    /// The player changed the summoner's or the pull's settings in the Monsters window.
    pub fn set_pets_and_kite(&mut self, change: &automation::combat::PetsAndKite) {
        if let Some(n) = self.shared.automation.as_mut() {
            n.set_pets_and_kite(change);
        }
    }

    /// The Items window's lists as they are in force, while a character is in the world.
    #[must_use]
    pub fn item_lists(&self) -> Option<automation::items::ItemLists> {
        self.shared
            .automation
            .as_ref()
            .map(automation::Native::item_lists)
    }

    /// The player changed the Items window's lists; a refusal is told in the chat.
    pub fn set_item_lists(&mut self, change: automation::items::ItemsChange) {
        if let Some(n) = self.shared.automation.as_mut() {
            if let Err(why) = n.set_item_lists(change) {
                n.tell(why);
            }
        }
    }

    /// A button of a window that is one of the `/ra` words (about what is selected or carried):
    /// done as if typed, with the next frame.
    pub fn automation_word(&mut self, words: Vec<String>) {
        self.window_words.push(words);
    }

    /// The player changed a setting on Auto-Loot's row; a refusal is told in the chat.
    pub fn set_automation_loot(&mut self, change: automation::LootChange) {
        if let Some(n) = self.shared.automation.as_mut() {
            if let Err(why) = n.set_loot(change) {
                n.tell(why);
            }
        }
    }

    /// The player changed an Auto-Heal setting in the window (see
    /// [`automation::Native::set_heal`]); a refusal is told in the chat.
    pub fn set_automation_heal(&mut self, key: &str, value: &str) {
        if let Some(n) = self.shared.automation.as_mut() {
            if let Err(why) = n.set_heal(key, value) {
                n.tell(why);
            }
        }
    }

    /// The player changed a setting by its name (see [`automation::Native::set_knob`]); a
    /// refusal is told in the chat.
    pub fn set_automation_knob(&mut self, key: &str, value: &str) {
        if let Some(n) = self.shared.automation.as_mut() {
            if let Err(why) = n.set_knob(key, value) {
                n.tell(why);
            }
        }
    }

    /// The player chose a buff profile in the window; a refusal is told in the chat.
    pub fn set_automation_buff_profile(&mut self, name: &str) {
        if let Some(n) = self.shared.automation.as_mut() {
            if let Err(why) = n.set_buff_profile(name) {
                n.tell(why);
            }
        }
    }

    /// The player changed the Auto-Combat tab's Staying Safe section.
    pub fn set_stay_safe(&mut self, s: automation::away::StaySafe) {
        if let Some(n) = self.shared.automation.as_mut() {
            n.set_stay_safe(s);
        }
    }

    /// The player changed the Auto-Combat tab's Where to Hunt section.
    pub fn set_where_to_hunt(&mut self, w: automation::hunt::WhereToHunt) {
        if let Some(n) = self.shared.automation.as_mut() {
            n.set_where_to_hunt(w);
        }
    }

    /// The Hunt key pressed in a dungeon: the Dungeon Patrol started, and said so.
    pub fn hunt_patrol(&mut self) {
        if let Some(n) = self.shared.automation.as_mut() {
            n.hunt_patrol();
        }
    }

    /// Start on the Navigation window: its route followed, Hunting a route on, a pause ended.
    pub fn start_navigation(&mut self) {
        if let Some(n) = self.shared.automation.as_mut() {
            n.start_navigation();
        }
    }

    /// Hunting a route set to no route, which drops the route it holds with no file behind it.
    pub fn drop_route(&mut self) {
        if let Some(n) = self.shared.automation.as_mut() {
            n.drop_route();
        }
    }

    /// The player changed one of Auto-Combat's ranges.
    pub fn set_combat_range(&mut self, change: automation::RangeChange) {
        if let Some(n) = self.shared.automation.as_mut() {
            n.set_combat_range(change);
        }
    }

    /// The player changed how near a nav point is reached, in metres.
    pub fn set_nav_reach(&mut self, metres: f32) {
        if let Some(n) = self.shared.automation.as_mut() {
            n.set_nav_reach(metres);
        }
    }

    /// What the Navigation window asked of the route open in it; why not is kept for the window.
    pub fn nav_ask(&mut self, ask: automation::route_edit::NavAsk) {
        if let Some(n) = self.shared.automation.as_mut() {
            n.nav_ask(ask);
        }
    }

    /// The While You Were Away report of a run that just ended without the player, once.
    pub fn take_away_report(&mut self) -> Option<pyreal_automation::AwayReport> {
        self.shared
            .automation
            .as_mut()
            .and_then(automation::Native::take_away_report)
    }

    /// The player pressed Test on monster `id`: what Auto-Combat would do with it.
    pub fn test_combat(&mut self, id: u32) -> Vec<String> {
        self.shared
            .automation
            .as_mut()
            .map(|n| n.test_monster(id))
            .unwrap_or_default()
    }

    /// A request of the loot editor's; with no character in the world there are no profiles to
    /// edit, and it is refused.
    pub fn loot_edit(
        &mut self,
        ask: automation::loot_edit::LootEdit,
    ) -> automation::loot_edit::LootEdited {
        match self.shared.automation.as_mut() {
            Some(n) => n.loot_edit(ask),
            None => automation::loot_edit::LootEdited {
                said: "Loot profiles are edited once you are in the world.".into(),
                failed: true,
                ..Default::default()
            },
        }
    }

    /// The loot editor's test, once carried out.
    pub fn take_loot_tested(&mut self) -> Option<automation::loot_edit::LootTested> {
        self.shared
            .automation
            .as_mut()
            .and_then(automation::Native::take_loot_tested)
    }

    /// Whether the Auto-Combat tab is shown, which wants the monsters about and the weapons
    /// carried while Auto-Combat is off.
    pub fn show_combat_page(&mut self, shown: bool) {
        if let Some(n) = self.shared.automation.as_mut() {
            n.page_shown = shown;
        }
    }

    /// Whether the Active Gear window is open, which has the worn items read.
    pub fn show_gear(&mut self, shown: bool) {
        if let Some(n) = self.shared.automation.as_mut() {
            n.gear.shown = shown;
        }
    }

    /// Whether the Dirty Fighting window is open, which has its line written.
    pub fn show_dirty_fighting(&mut self, shown: bool) {
        if let Some(n) = self.shared.automation.as_mut() {
            n.dirty.shown = shown;
        }
    }

    /// Whether the Camp window is open, which has its spots looked for and learned.
    pub fn show_camp(&mut self, shown: bool) {
        if let Some(n) = self.shared.automation.as_mut() {
            n.camp.window = shown;
        }
    }

    /// Whether `/ra camp panel` asked for the Camp window since the last call.
    pub fn take_camp_window(&mut self) -> bool {
        self.shared
            .automation
            .as_mut()
            .is_some_and(automation::Native::take_camp_window)
    }

    /// The Out of components window's OK.
    pub fn close_cast_warning(&mut self) {
        if let Some(n) = self.shared.automation.as_mut() {
            n.close_cast_warning();
        }
    }

    /// The Active Gear window's Check Items.
    pub fn check_gear(&mut self) {
        if let Some(n) = self.shared.automation.as_mut() {
            n.check_gear();
        }
    }

    /// The automation engine for the character in the world, if one is.
    #[must_use]
    pub fn automation(&self) -> Option<&automation::Native> {
        self.shared.automation.as_ref()
    }

    /// A request from the Automation window or a key, for the engine's next tick. With no
    /// character in the world there is no engine, and it is dropped.
    pub fn ask_automation(&mut self, ask: automation::Ask) {
        if let Some(n) = self.shared.automation.as_mut() {
            n.ask(ask);
        }
    }

    /// A request of the Metas tab's; a refusal is told in the chat too.
    ///
    /// # Errors
    /// No character is in the world, or the meta's own refusal.
    pub fn meta_ask(&mut self, ask: automation::metas::MetaAsk) -> Result<(), String> {
        let r = match self.shared.automation.as_mut() {
            Some(n) => n.meta_ask(ask),
            None => Err("Metas start once you are in the world.".into()),
        };
        if let Err(why) = &r {
            self.tell(why);
        }
        r
    }

    /// A command of the Meta panel's Schedule view, RynthAi's `mm_*` ops.
    ///
    /// # Errors
    /// No character is in the world, or the Meta Manager's refusal.
    pub fn meta_schedule_cmd(
        &mut self,
        c: automation::meta_schedule::ScheduleCmd,
    ) -> Result<(), String> {
        let r = match self.shared.automation.as_mut() {
            Some(n) => n.meta_schedule_cmd(c),
            None => Err("Metas start once you are in the world.".into()),
        };
        if let Err(why) = &r {
            self.tell(why);
        }
        r
    }

    /// What the Metas tab shows, while a character is in the world.
    #[must_use]
    pub fn meta_view(&self) -> Option<automation::metas::MetaView> {
        self.shared
            .automation
            .as_ref()
            .map(automation::Native::meta_view)
    }

    /// A setting of `feature` changed in the Automation window, for the engine's next tick (see
    /// [`automation::Native::set_option`]).
    pub fn set_automation_option(
        &mut self,
        feature: pyreal_plugin_api::BotFeature,
        key: &str,
        value: &str,
    ) {
        if let Some(n) = self.shared.automation.as_mut() {
            n.set_option(feature, key, value);
        }
    }

    /// Open the shop window on `shop`'s stock (the player asked to browse another Pyreal's
    /// Shop): its first tell goes at the next frame.
    pub fn open_shop_window(&mut self, shop: &str) {
        let now = self.now;
        if let Some(n) = self.shared.automation.as_mut() {
            n.open_shop_window(shop, now);
        }
    }

    /// The shop window's Refresh.
    pub fn refresh_shop_window(&mut self) {
        let now = self.now;
        if let Some(n) = self.shared.automation.as_mut() {
            n.refresh_shop_window(now);
        }
    }

    /// `/shop`, `/shop Name` or `/shop close`.
    fn shop_command(&mut self, args: &str, frame: &HookFrame<'_>) {
        if args.eq_ignore_ascii_case("close") {
            self.close_shop_window();
            return;
        }
        let name = if args.is_empty() {
            frame
                .view
                .selection()
                .and_then(|id| frame.world.weenie(id))
                .filter(|w| w.pwd.bitfield & pyreal_rules::weenie::bitfield::PLAYER != 0)
                .map(|w| w.pwd.name.clone())
        } else {
            Some(args.to_owned())
        };
        match name {
            Some(n) if automation::shop::tellable(&n) => {
                self.open_shop_window(&n);
            }
            _ => self.tell("Select a player or name one to see their shop: /shop Name"),
        }
    }

    /// A route's chat line as the extension command it is, when it is one: the host's own verbs
    /// or a plugin's.
    fn extension_line(
        &self,
        line: &str,
    ) -> Option<pyreal_client_runtime::frame_hook::ExtensionCommand> {
        let line = line.trim();
        let rest = line.strip_prefix(['/', '@'])?;
        let (verb, args) = match rest.find(char::is_whitespace) {
            Some(i) => (&rest[..i], rest[i..].trim()),
            None => (rest, ""),
        };
        let verb = verb.to_ascii_lowercase();
        let known = verb == HOST_VERB
            || verb == SHOP_VERB
            || verb == scripts::VERB
            || self
                .plugins
                .iter()
                .any(|s| s.state.commands.contains_key(&verb));
        known.then(|| pyreal_client_runtime::frame_hook::ExtensionCommand {
            words: pyreal_client_model::cmd::interp::find_all_words(args),
            args: args.to_owned(),
            verb,
        })
    }

    /// A bot's command word the player typed, answered by the client's automation.
    fn bot_command(&mut self, verb: &str, words: &[String], frame: &HookFrame<'_>) {
        let word = match botwords::read(verb, words) {
            Ok(w) => w,
            Err(why) => {
                self.tell(&why);
                return;
            }
        };
        let runner = self
            .slot(automation::metas::RUNNER)
            .is_some_and(|s| s.state.status == Status::Running);
        let Some(n) = self.shared.automation.as_mut() else {
            self.tell("The client's automation starts once you are in the world.");
            return;
        };
        let said = match word {
            // Unloaded by the player: a stop of its own is told by `run_line`.
            botwords::Word::MetaLine(line) if !runner && !n.metas.runner_stopped() => {
                let id = automation::metas::RUNNER;
                self.tell(&format!(
                    "{line} could not run because the {id} plugin is not loaded. Enter /plugin reload {id} to load it."
                ));
                return;
            }
            // The meta runner's words, at the player's own asking.
            botwords::Word::MetaLine(line) => {
                if let Err(why) = n.metas.run_line(&line, true) {
                    self.tell(&why);
                    return;
                }
                if let Some(i) = self.index(automation::metas::RUNNER) {
                    self.plugins[i].state.activation_until = self.now + actions::ACTIVATION_SECS;
                }
                return;
            }
            // About what the player has selected.
            botwords::Word::Loot(word) => n.loot_word(word, Some(frame)),
            // About what the character carries.
            botwords::Word::Scribe(word) => n.scribe_word(word, Some(frame)),
            // About where the character stands, and what is near.
            botwords::Word::Hazard(args) => {
                n.hazard_word(&args, Some(frame), Some(self.game_data.as_ref()))
            }
            word => n.answer_word(verb, word, false),
        };
        // Empty: what comes of it is said as it happens.
        for line in said.unwrap_or_else(|why| why).lines() {
            self.tell(line);
        }
    }

    /// Close the shop window.
    pub fn close_shop_window(&mut self) {
        if let Some(n) = self.shared.automation.as_mut() {
            n.close_shop_window();
        }
    }

    /// What the shop window shows, while one is open.
    #[must_use]
    pub fn shop_window(&self) -> Option<automation::shop::ShopWindowView> {
        self.shared.automation.as_ref()?.shop_window()
    }

    /// The shop window's Buy button: one `buy <count> <item>` tell to the shop, sent as typed.
    /// Whether it went.
    pub fn shop_window_buy(&mut self, number: u32, count: u32) -> bool {
        let line = self
            .shared
            .automation
            .as_ref()
            .and_then(|n| n.shop_window_buy(number, count));
        match line {
            Some(l) => {
                self.shared.chat_out.push(l);
                true
            }
            None => false,
        }
    }

    /// The player's input the frame does not carry (a key, a click on the world), for the
    /// engine's next tick.
    pub fn note_automation_input(&mut self, kind: pyreal_automation::InputKind) {
        if let Some(n) = self.shared.automation.as_mut() {
            n.note_input(kind);
        }
    }

    /// The same host, also running packages whose entry `engine` handles (a compiled plugin's
    /// `.wasm`, say). The engine given to [`PluginHost::new`] is asked first.
    #[must_use]
    pub fn with_engine(mut self, engine: Box<dyn ScriptEngine>) -> Self {
        self.engines.push(engine);
        self
    }

    /// The same host, talking to the other clients on this machine through `peers`.
    #[must_use]
    pub fn with_peers(mut self, peers: Box<dyn PluginPeers>) -> Self {
        self.peers = peers;
        self
    }

    /// Be known on the Clients list by `id` in place of the process id: for hosts that share one
    /// process.
    pub fn set_client_id(&mut self, id: u32) {
        self.clients = clients::Clients::new(id);
    }

    /// Say this client's `record` to the other clients, when it is due (once a second).
    pub fn tell_clients(&mut self, record: &clients::ClientRecord) {
        if self.clients.due(self.now) {
            let mut record = record.clone();
            record.pid = self.clients.me();
            self.peers.send(&record.message());
        }
    }

    /// The other clients on this machine heard lately.
    #[must_use]
    pub fn clients(&self) -> Vec<clients::ClientRecord> {
        self.clients.others()
    }

    /// This client's id on the Clients list.
    #[must_use]
    pub fn client_id(&self) -> u32 {
        self.clients.me()
    }

    /// Send the player's request to another client: one message, which only that client (or
    /// every client, for a request to all) takes.
    pub fn ask_client(&mut self, ask: clients::ClientAsk) {
        self.peers.send(&ask.message());
    }

    /// The requests the other clients sent this one since the last call.
    pub fn take_client_asks(&mut self) -> Vec<clients::Wish> {
        self.clients.take_asks()
    }

    /// Talk to the other clients on this machine through `peers` from now on, in place of the
    /// transport the host had.
    pub fn set_peers(&mut self, peers: Box<dyn PluginPeers>) {
        self.peers = peers;
    }

    /// Offer `capability` from now on, as the host learns it can back it (a server's offer, say):
    /// `host.has` answers it at once; a plugin that required it and was refused for it stays
    /// refused until it is loaded again.
    pub fn offer(&mut self, capability: HostCapability) {
        if !self.config.capabilities.contains(&capability) {
            self.config.capabilities.push(capability);
        }
    }

    /// The same host, reading the game's data files through `data` for the plugins that ask
    /// (`game.data`).
    #[must_use]
    pub fn with_game_data(mut self, data: Box<dyn gamedata::PluginGameData>) -> Self {
        self.game_data = data;
        self
    }

    /// Read the game's data files through `data` from now on: the same files, laid again with a
    /// world's records over them. Nothing else of the host changes.
    pub fn set_game_data(&mut self, data: Box<dyn gamedata::PluginGameData>) {
        self.game_data = data;
    }

    /// The game object the player carries on the pointer (in the host's windows or from a plugin's
    /// `ui.drag`), or none: the frame fact `drag`, on a host with `ui.drag`. Told each frame.
    pub fn set_dragging(&mut self, object: Option<u32>) {
        self.shared.dragging = object;
    }

    /// The objects plugins put on the pointer (`ui.drag`) since the last call, each with the plugin
    /// that started it: the host carries each as the player's own drag, and ends it with
    /// [`Self::drop_object`] or [`Self::drag_ended`].
    pub fn take_drag_requests(&mut self) -> Vec<(String, u32)> {
        std::mem::take(&mut self.shared.drag_requests)
    }

    /// The player let go of `object` at `(x, y)` in the screen's pixels. Where a plugin's window of
    /// its own drawing takes the pointer (drawn there, and not wholly transparent), that plugin
    /// hears `ui.dropped` at the next frame and the drop is its: true (and a plugin's drag ends
    /// `plugin`). Elsewhere: false, the host's to carry out, and to end with
    /// [`Self::drag_ended`].
    pub fn drop_object(&mut self, object: u32, x: f32, y: f32) -> bool {
        if !self.config.capabilities.contains(&HostCapability::UiDrag) {
            return false;
        }
        let s = self.immediate_scale();
        let (x, y) = (x / s, y / s);
        let stack = self.drawn_stack();
        let Some(t) = pyreal_plugin_immediate::Router::window_at(&stack, x, y) else {
            return false;
        };
        let round = |n: f32| (f64::from(n) * 1000.0).round() / 1000.0;
        self.ui_inbox.push_back((
            Some(t.plugin.clone()),
            Event::new(
                "ui.dropped",
                Value::map()
                    .with("window", i64::from(t.window))
                    .with("object", object)
                    .with("x", round(x))
                    .with("y", round(y)),
            ),
        ));
        self.drag_ended_as(object, "plugin");
        true
    }

    /// A drag ended where no plugin's window took it: `host`, the host's own window or the world
    /// took it, or none (it was given up). The plugin that started it hears `ui.drag_ended`.
    pub fn drag_ended(&mut self, object: u32, host: bool) {
        self.drag_ended_as(object, if host { "host" } else { "cancelled" });
    }

    fn drag_ended_as(&mut self, object: u32, outcome: &str) {
        if let Some(plugin) = self.shared.dragged_by.remove(&object) {
            self.ui_inbox.push_back((
                Some(plugin),
                Event::new(
                    "ui.drag_ended",
                    Value::map().with("object", object).with("outcome", outcome),
                ),
            ));
        }
    }

    /// The game's pages this interface has ([`calls::RETAIL_PAGES`], as it maps them), and whether
    /// each is open: told each frame, before the plugins run, by a host that draws the game's
    /// interface. A page not told is one it doesn't have.
    pub fn set_retail_pages(&mut self, pages: impl IntoIterator<Item = (String, bool)>) {
        self.shared.retail_pages = pages
            .into_iter()
            .filter(|(p, _)| calls::RETAIL_PAGES.contains(&p.as_str()))
            .collect();
    }

    /// The pages plugins asked to open (true) or close since the last call, in order: the host
    /// carries them out, as the player's own toggles would.
    pub fn take_page_requests(&mut self) -> Vec<(String, bool)> {
        std::mem::take(&mut self.shared.page_requests)
    }

    /// What plugins have asked of the game's own panels: each panel's state as the last plugin
    /// to set it left it, `(panel, plugin, hidden, at)`.
    #[must_use]
    pub fn retail_ui(&self) -> Vec<calls::RetailRequest> {
        self.shared
            .retail_ui
            .iter()
            .map(|(k, (p, h, a))| (k.clone(), p.clone(), *h, *a))
            .collect()
    }

    /// The same host, reading the time the plugins take in their VMs, for their shares of a frame,
    /// from `clock` rather than the machine's own.
    #[must_use]
    pub fn with_vm_clock(mut self, clock: Box<dyn VmClock>) -> Self {
        self.vm_clock = clock;
        self
    }

    /// The same host, making the plugins' HTTPS requests through `net`.
    #[must_use]
    pub fn with_files(mut self, files: Box<dyn PluginFiles>) -> Self {
        self.files = files;
        self
    }

    /// The same host, keeping the plugins' stores in `storage`.
    #[must_use]
    pub fn with_storage(mut self, storage: Box<dyn PluginStorage>) -> Self {
        self.storage = storage;
        self
    }

    /// The same host, with the plugins' HTTPS requests made through `net`.
    #[must_use]
    pub fn with_net(mut self, net: Box<dyn PluginNet>) -> Self {
        self.net = net;
        self
    }

    /// The world's policy, as its world entry published it (or the policy of a world that
    /// publishes none, which allows everything).
    pub fn set_world_policy(&mut self, policy: WorldPolicy) {
        if policy != self.config.policy {
            self.config.policy = policy;
            self.policy_changed = true;
        }
    }

    /// The world's policy and where it came from ([`policy_source`]).
    pub fn set_world_policy_from(&mut self, policy: WorldPolicy, origin: PolicyOrigin) {
        if let Some(why) = &origin.refused {
            tracing::warn!("the world's policy was refused: {why}; everything is allowed");
        }
        self.config.policy_origin = origin;
        self.set_world_policy(policy);
    }

    /// A new session's start: the last world's policy, its origin, a fetch still on its way and
    /// its welcome message's rules are forgotten, and the defaults apply until the new world's
    /// policy is set.
    pub fn forget_world_policy(&mut self) {
        self.policy_coming = None;
        self.welcome_lines = 0;
        self.welcome_fetch = None;
        self.welcome_in_flight = false;
        self.set_world_policy_from(WorldPolicy::unpublished(), PolicyOrigin::unpublished());
    }

    /// The world's policy, still being fetched: no plugin loads or runs until it comes, and if it
    /// will not come the defaults apply.
    pub fn world_policy_coming(
        &mut self,
        coming: std::sync::mpsc::Receiver<(WorldPolicy, PolicyOrigin)>,
    ) {
        self.policy_coming = Some(coming);
    }

    /// The policy in force: the world's.
    #[must_use]
    pub fn policy(&self) -> &WorldPolicy {
        &self.config.policy
    }

    /// Where the policy in force came from, and when.
    #[must_use]
    pub fn policy_origin(&self) -> &PolicyOrigin {
        &self.config.policy_origin
    }

    /// The policy gate ([`pyreal_plugin_api::gate`]) against the policy in force: whether
    /// `feature` may run, and `action` in that domain with it.
    #[must_use]
    pub fn gate(&self, feature: BotFeature, action: Option<AutoDomain>, ctx: &GateContext) -> Gate {
        pyreal_plugin_api::gate(
            &self.config.policy,
            &self.config.policy_origin,
            feature,
            action,
            ctx,
        )
    }

    /// Read one of the session's first chat lines for a `Client rules: <url>` line, and fetch the
    /// document it names when no stronger source gave a policy.
    fn read_welcome_line(&mut self, line: &ChatMessage) {
        if self.welcome_lines >= policy_source::WELCOME_LINES || self.welcome_fetch.is_some() {
            return;
        }
        self.welcome_lines += 1;
        if !PolicySource::WelcomeMessage.outranks(&self.config.policy_origin.source) {
            return;
        }
        if let Some(url) = policy_source::welcome_rules_url(line.ty, &line.body) {
            self.welcome_request -= 1;
            self.net.start(
                self.welcome_request,
                net::HttpRequest {
                    method: "GET".into(),
                    url: url.clone(),
                    headers: Vec::new(),
                    body: None,
                },
            );
            self.welcome_fetch = Some(url);
            self.welcome_in_flight = true;
        }
    }

    /// The policy a `Client rules:` line named, as its fetch ended. One that did not come or was
    /// refused leaves the policy in force as it was.
    fn welcome_policy_came(&mut self, id: i64, result: Result<net::HttpResponse, String>) {
        // The answer to an earlier fetch, asked for in a session since ended.
        if id != self.welcome_request {
            return;
        }
        self.welcome_in_flight = false;
        let url = self.welcome_fetch.clone();
        // Asked for in a session since ended ([`Self::forget_world_policy`]).
        if url.is_none() {
            return;
        }
        let text = result.and_then(|r| {
            if r.status != 200 {
                return Err(format!("the server answered {}", r.status));
            }
            String::from_utf8(r.body).map_err(|_| "the document is not UTF-8".to_owned())
        });
        let (policy, origin) = policy_source::read(
            PolicySource::WelcomeMessage,
            text,
            url,
            policy_source::now_unix(),
        );
        if let Some(why) = &origin.refused {
            tracing::warn!("the welcome message's rules were not used: {why}");
            return;
        }
        // A stronger source may have come while it was fetched.
        if origin.source.outranks(&self.config.policy_origin.source) {
            self.set_world_policy_from(policy, origin);
        }
    }

    /// Every marker as it stood at the last frame, for whatever draws them.
    #[must_use]
    pub fn overlays(&self) -> &Overlays {
        &self.overlays
    }

    /// Each plugin's batch of world drawing as it stood at the last frame, by the plugin's id, for
    /// whatever draws the world.
    #[must_use]
    pub fn batches(&self) -> &[(String, std::sync::Arc<batch::Batch>)] {
        &self.batches
    }

    /// The bytes of image `src` of plugin `plugin`: a file of its package (`maps/town.png`) or an
    /// image it fetched (`net:<n>`). Only PNG files are answered.
    #[must_use]
    pub fn image(&self, plugin: &str, src: &str) -> Option<(&[u8], u64)> {
        let slot = self.slot(plugin)?;
        // Only a picture kept as it arrived, with the hash it was given then.
        let hash = *slot.state.pictures.kept.get(src)?;
        let bytes = if src.starts_with("net:") {
            slot.state.images.get(src)?
        } else {
            slot.state.package.files.get(src)?
        };
        Some((bytes.as_slice(), hash))
    }

    #[must_use]
    pub fn config(&self) -> &HostConfig {
        &self.config
    }

    /// Keep a record of what the host does with its plugins from now on ([`Note`]), as a
    /// conformance fixture asks: none is kept otherwise.
    pub fn keep_notes(&mut self) {
        self.shared.notes.get_or_insert_with(Vec::new);
    }

    /// The notes kept since the last call, in order ([`PluginHost::keep_notes`]).
    pub fn take_notes(&mut self) -> Vec<Note> {
        self.shared
            .notes
            .as_mut()
            .map(std::mem::take)
            .unwrap_or_default()
    }

    /// The same host, offering the plugins it finds in `source` (a plugins folder, the plugins
    /// that come with the client): each is listed (in the panel and by `/plugin list`) and stays
    /// off until the player enables it (`/plugin enable <id>`, or the panel's Enable), which the
    /// host remembers. A plugin named to load is that plugin instead of a found one of the same
    /// id, and of two found ones of an id, the first offered is listed: the sources are read in
    /// the order they are given, this one's and [`Self::with_offered`]'s alike.
    #[must_use]
    pub fn with_found(mut self, source: Box<dyn PluginSource>) -> Self {
        self.found.push(FoundSource {
            source,
            offered: false,
        });
        self
    }

    /// The same host, offering the plugins a launcher offers in `source` (the ones it installed,
    /// and the ones in the player's own folders it lists): found plugins as
    /// [`Self::with_found`]'s are, each ticked the first time the host sees it (by its id, so the
    /// copy listed is ticked whichever source lists it first). After that the player's tick
    /// decides: one they untick stays off at every start, though it is offered still.
    #[must_use]
    pub fn with_offered(mut self, source: Box<dyn PluginSource>) -> Self {
        self.found.push(FoundSource {
            source,
            offered: true,
        });
        self
    }

    /// Queue every package the explicit source offers for loading at the next frame, and the
    /// found ones that are ticked.
    pub fn load_all(&mut self) {
        let own = self.source.list();
        self.explicit = own
            .iter()
            .filter_map(|p| p.manifest().ok())
            .map(|m| m.id.to_string())
            .collect();
        for p in own {
            self.pending.push_back(Pending::Load(p, Why::Other));
        }
        self.ticks = self.read_ticks();
        let found = self.read_found();
        self.queue_ticked(found);
    }

    /// Read the found plugins afresh: each one listed (the explicit source's own ids and a second
    /// of an id left out), in the order the sources were given. One the player has no tick on is
    /// ticked where it replaces a plugin they had ticked, and where a launcher offers its id and it
    /// replaces no plugin they had a tick on. Answers the packages listed, in order.
    fn read_found(&mut self) -> Vec<Package> {
        let mut packages = Vec::new();
        let mut offered = BTreeSet::new();
        for f in &mut self.found {
            for p in f.source.list() {
                if f.offered {
                    if let Ok(m) = p.manifest() {
                        offered.insert(m.id.to_string());
                    }
                }
                packages.push(p);
            }
        }
        self.found_known.clear();
        let mut out = Vec::new();
        for p in packages {
            let m = match p.manifest() {
                Ok(m) => m,
                Err(e) => {
                    // Said once, so a plugin that does not read is not passed over in silence.
                    if self.found_unread.insert((p.origin.clone(), e.to_string())) {
                        self.refuse(&p.origin, &e.to_string());
                    }
                    continue;
                }
            };
            let id = m.id.to_string();
            if self.explicit.contains(&id) || self.found_known.iter().any(|(k, ..)| *k == id) {
                continue;
            }
            self.found_known
                .push((id.clone(), m.name.clone(), m.version.to_string()));
            if !self.ticks.contains_key(&id) {
                let earlier: Vec<bool> = m
                    .replaces
                    .iter()
                    .filter_map(|old| self.ticks.get(old.as_str()).copied())
                    .collect();
                if earlier.contains(&true) || (earlier.is_empty() && offered.contains(&id)) {
                    self.ticks.insert(id.clone(), true);
                    self.remember_tick(&id, true);
                }
            }
            out.push(p);
        }
        out
    }

    /// Whether the found plugin `id` is ticked.
    fn ticked(&self, id: &str) -> bool {
        self.ticks.get(id).copied().unwrap_or(false)
    }

    /// Queue the ticked ones of `found` that are not loaded.
    fn queue_ticked(&mut self, found: Vec<Package>) {
        for p in found {
            let Ok(m) = p.manifest() else { continue };
            if self.ticked(m.id.as_str()) && self.index(m.id.as_str()).is_none() {
                self.pending.push_back(Pending::Load(p, Why::Other));
            }
        }
    }

    /// The player's tick on each found plugin, read from the host's store.
    fn read_ticks(&mut self) -> std::collections::BTreeMap<String, bool> {
        self.storage
            .load(HOST_ID, TICKED_SCOPE)
            .and_then(|t| Value::from_json(&t).ok())
            .and_then(|v| v.as_map().cloned())
            .unwrap_or_default()
            .into_iter()
            .filter_map(|(id, on)| on.as_bool().map(|on| (id, on)))
            .collect()
    }

    /// The plugins the host found, in the order they are offered, each with whether it is ticked.
    #[must_use]
    pub fn found(&self) -> Vec<FoundInfo> {
        self.found_known
            .iter()
            .map(|(id, name, version)| FoundInfo {
                id: id.clone(),
                name: name.clone(),
                version: version.clone(),
                on: self.ticked(id),
            })
            .collect()
    }

    /// Enable plugin `id` (`on`: tick it, and load it at the next frame, or start it again where it
    /// is loaded but stopped on a fault) or disable it (untick it, and unload it at the next
    /// frame); the host remembers a found plugin's tick, an untick as much as a tick. A plugin
    /// named to load is enabled again but never disabled: it is not ticked. The chat says what
    /// happened as it happens. A part of the client's own is asked of the client
    /// ([`Self::take_built_in_asks`]).
    ///
    /// # Errors
    /// No such plugin was found or named to load, its package could not be read, or it was named
    /// to load and so is not disabled: the answer is for the player.
    pub fn set_ticked(&mut self, id: &str, on: bool) -> Result<(), String> {
        if let Some(b) = self
            .built_in
            .iter()
            .copied()
            .find(|b| b.id.eq_ignore_ascii_case(id))
        {
            let word = if on { "enabled" } else { "disabled" };
            if b.on == on {
                self.tell(&format!("{} is already {word}.", b.name));
            } else {
                self.built_in_asks.push((b.id, on));
                self.tell(&format!("{} is {word}.", b.name));
            }
            return Ok(());
        }
        let found = self.found_known.iter().any(|(k, ..)| k == id);
        if !found && !self.explicit.contains(id) {
            return Err(format!("no plugin {id} was found"));
        }
        if !on && !found {
            return Err(format!(
                "{} was named to load, and is not disabled",
                self.name_of(id)
            ));
        }
        if found {
            self.remember_tick(id, on);
            self.ticks.insert(id.to_owned(), on);
        }
        // What was asked for this plugin and not yet done gives way to this.
        self.pending.retain(|p| p.id().as_deref() != Some(id));
        let running = self.slot(id).map(|s| s.state.status == Status::Running);
        match (on, running) {
            (true, Some(true)) => {
                let name = self.name_of(id);
                self.tell(&format!("{name} is enabled already."));
            }
            (true, Some(false)) => self
                .pending
                .push_back(Pending::Reload(id.to_owned(), Why::Enable)),
            (true, None) => {
                let package = pyreal_plugin_api::PluginId::parse(id)
                    .and_then(|pid| {
                        if found {
                            self.fetch_found(&pid)
                        } else {
                            self.source.fetch(&pid)
                        }
                    })
                    .ok_or_else(|| format!("{id} could not be read"))?;
                self.pending.push_back(Pending::Load(package, Why::Enable));
            }
            (false, Some(_)) => self
                .pending
                .push_back(Pending::Unload(id.to_owned(), Why::Disable)),
            (false, None) => {
                let name = self.name_of(id);
                self.tell_life(id, &name, "disabled");
            }
        }
        Ok(())
    }

    /// Reload every plugin that runs, at the next frame, each as the panel's Reload does.
    pub fn reload_all(&mut self) {
        let running: Vec<String> = self
            .plugins
            .iter()
            .filter(|s| s.state.status == Status::Running)
            .filter(|s| !s.state.builtin && s.state.script.is_none())
            .map(|s| s.state.manifest.id.to_string())
            .collect();
        for id in running {
            self.pending.push_back(Pending::Reload(id, Why::Reload));
        }
    }

    /// Plugin `id`'s name as the host's lines tell it: its manifest's (a loaded plugin's, else the
    /// one found), else its id.
    fn name_of(&self, id: &str) -> String {
        if let Some(s) = self.slot(id) {
            return told_name(&s.state.manifest);
        }
        self.found_known
            .iter()
            .find(|(k, ..)| k == id)
            .map(|(_, name, _)| shown::bounded(name, shown::NAME))
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| id.to_owned())
    }

    /// Tell the chat that the plugin `id`, named `name`, was `done`: `[Plugins] XP Meter loaded.`
    fn tell_life(&mut self, id: &str, name: &str, done: &str) {
        let id = id.to_owned();
        self.shared.note(match done {
            "unloaded" | "disabled" => Note::Unloaded(id),
            "reloaded" => Note::Reloaded(id),
            _ => Note::Loaded(id),
        });
        self.tell(&format!("{name} {done}."));
    }

    /// Keep the player's tick on the found plugin `id`, in the host's store.
    fn remember_tick(&mut self, id: &str, on: bool) {
        let mut all = self
            .storage
            .load(HOST_ID, TICKED_SCOPE)
            .and_then(|t| Value::from_json(&t).ok())
            .and_then(|v| v.as_map().cloned())
            .unwrap_or_default();
        all.insert(id.to_owned(), Value::Bool(on));
        self.storage
            .save(HOST_ID, TICKED_SCOPE, &Value::Map(all).to_json());
    }

    /// The current files of found plugin `id`: the first source's that has it, as it is listed.
    fn fetch_found(&mut self, id: &pyreal_plugin_api::PluginId) -> Option<Package> {
        self.found.iter_mut().find_map(|f| f.source.fetch(id))
    }

    /// The current files of plugin `id`: the explicit source's, else the found sources'.
    fn fetch_any(&mut self, id: &str) -> Option<Package> {
        let pid = pyreal_plugin_api::PluginId::parse(id)?;
        self.source.fetch(&pid).or_else(|| self.fetch_found(&pid))
    }

    /// Queue one package for loading at the next frame.
    pub fn request_load(&mut self, package: Package) {
        self.pending.push_back(Pending::Load(package, Why::Other));
    }

    /// Queue an unload at the next frame (the plugin stays ticked: this is the client's own stop,
    /// not the player's Disable).
    pub fn request_unload(&mut self, id: &str) {
        self.pending
            .push_back(Pending::Unload(id.to_owned(), Why::Other));
    }

    /// Queue a reload (unload, read the package again, load, and hand the old state to the new
    /// instance) at the next frame.
    pub fn request_reload(&mut self, id: &str) {
        self.pending
            .push_back(Pending::Reload(id.to_owned(), Why::Reload));
    }

    /// The loaded plugins, in load order.
    #[must_use]
    pub fn plugins(&self) -> Vec<PluginInfo> {
        self.plugins
            .iter()
            .filter(|s| !s.state.builtin && s.state.script.is_none())
            .map(|s| {
                let st = &s.state;
                PluginInfo {
                    id: st.manifest.id.to_string(),
                    name: st.manifest.name.clone(),
                    version: st.manifest.version.to_string(),
                    status: st.status.word().to_owned(),
                    reason: match &st.status {
                        Status::Running => None,
                        Status::Faulted(r) | Status::Suspended(r) => Some(r.clone()),
                    },
                    permissions: st.manifest.permissions.keys().map(|p| p.name()).collect(),
                    active: st.active,
                    contexts: st
                        .manifest
                        .contexts
                        .iter()
                        .map(|c| c.name().to_owned())
                        .collect(),
                }
            })
            .collect()
    }

    /// What plugin `id` printed and the errors it met, oldest first: its record, for a test or a
    /// tool to read (the player reads each line in the chat as it comes).
    #[must_use]
    pub fn console(&self, id: &str) -> Option<Vec<String>> {
        self.slot(id)
            .map(|s| s.state.console.iter().cloned().collect())
    }

    /// Every plugin's record that holds lines, the host's own meta runner among them, in load
    /// order: `(plugin id, lines oldest first)`, for a bug report.
    #[must_use]
    pub fn consoles(&self) -> Vec<(String, Vec<String>)> {
        self.plugins
            .iter()
            .filter(|s| !s.state.console.is_empty())
            .map(|s| {
                (
                    s.state.manifest.id.to_string(),
                    s.state.console.iter().cloned().collect(),
                )
            })
            .collect()
    }

    /// Every declared window of every active plugin, and the host's own: `(plugin id, window id,
    /// window)`. An inactive plugin's windows are left out (hidden) and come back as they were
    /// when it is active again.
    #[must_use]
    pub fn windows(&self) -> Vec<(String, String, &Window)> {
        self.plugins
            .iter()
            .filter(|s| s.state.active)
            .flat_map(|s| {
                let id = s.state.manifest.id.to_string();
                s.state
                    .windows
                    .iter()
                    .map(move |(w, win)| (id.clone(), w.clone(), win))
            })
            .chain(
                self.panel
                    .iter()
                    .map(|p| (HOST_ID.to_owned(), PANEL.to_owned(), p)),
            )
            .chain(
                self.toasts
                    .iter()
                    .map(|p| (HOST_ID.to_owned(), TOASTS.to_owned(), p)),
            )
            .collect()
    }

    /// Whether a window is the host's own, drawn above every plugin window: the plugin panel,
    /// whose buttons enable, disable and reload plugins, so that no plugin can cover or imitate
    /// it.
    #[must_use]
    pub fn is_host_window(plugin: &str, window: &str) -> bool {
        plugin == HOST_ID && window == PANEL
    }

    /// One window.
    #[must_use]
    pub fn window(&self, plugin: &str, window: &str) -> Option<&Window> {
        if plugin == HOST_ID && window == PANEL {
            return self.panel.as_ref();
        }
        if plugin == HOST_ID && window == TOASTS {
            return self.toasts.as_ref();
        }
        self.slot(plugin)?.state.windows.get(window)
    }

    /// Whether the player has unlocked the plugins' HUDs: while they are, a press on a HUD moves
    /// it (the interface keeps its place for the character, on the screen), and its controls take
    /// no input.
    #[must_use]
    pub fn huds_unlocked(&self) -> bool {
        self.huds_unlocked
    }

    /// Unlock or lock the plugins' HUDs, as `/plugin huds` does.
    pub fn set_huds_unlocked(&mut self, on: bool) {
        self.huds_unlocked = on;
    }

    /// Whether the host's panel switch `id` is on.
    #[must_use]
    pub fn switch(&self, id: &str) -> bool {
        self.switches_on.contains(id)
    }

    /// Turn the host's panel switch `id` on or off, as the player's tick on the panel does.
    pub fn set_switch(&mut self, id: &str, on: bool) {
        let changed = if on {
            self.switches_on.insert(id.to_owned())
        } else {
            self.switches_on.remove(id)
        };
        if changed {
            self.refresh_panel();
        }
    }

    /// The client's own parts to list first among the plugins, as their switches stand.
    pub fn set_built_in(&mut self, list: &[BuiltIn]) {
        if self.built_in != list {
            self.built_in = list.to_vec();
            self.refresh_panel();
        }
    }

    /// The switches of the client's own parts the player asked for since the last call, by id, for
    /// the client to set.
    pub fn take_built_in_asks(&mut self) -> Vec<(&'static str, bool)> {
        std::mem::take(&mut self.built_in_asks)
    }

    /// Change which actions this host cannot carry out: each of `plain` fails at once as
    /// `unavailable`, and each of `now` as `unavailable (why)`.
    pub fn set_unavailable(&mut self, plain: Vec<&'static str>, now: Vec<(&'static str, String)>) {
        self.config.unavailable = plain;
        self.config.unavailable_now = now;
    }

    /// Open the plugin panel (it is built at the next frame).
    pub fn show_panel(&mut self) {
        let tree = self.panel_tree();
        let revision = self.panel.as_ref().map_or(1, |p| p.revision + 1);
        self.panel = Some(Window {
            tree,
            open: true,
            revision,
            size: None,
            by_player: true,
            minimized: false,
        });
    }

    /// Close every plugin window and HUD that is open, and the plugin panel: the player logged out.
    /// Each opens again only when the player asks, as at the start.
    fn close_windows(&mut self) {
        for s in &mut self.plugins {
            for w in s.state.windows.values_mut() {
                if w.open {
                    w.open = false;
                    w.by_player = false;
                    w.revision += 1;
                }
            }
        }
        if let Some(p) = &mut self.panel {
            if p.open {
                p.open = false;
                p.revision += 1;
            }
        }
    }

    /// The panel's rows: the client's own parts, the loaded plugins, in load order, then the found
    /// plugins that are not loaded: `disabled` where the player unticked them (or never ticked
    /// them), `not loaded` where they are ticked but did not load.
    fn panel_rows(&self) -> Vec<PanelRow> {
        let found = self.found();
        let tick = |id: &str| -> Option<bool> { found.iter().find(|b| b.id == id).map(|b| b.on) };
        let mut list: Vec<PanelRow> = self
            .built_in
            .iter()
            .map(|b| PanelRow {
                info: PluginInfo {
                    id: b.id.to_owned(),
                    name: b.name.to_owned(),
                    version: BUILT_IN.to_owned(),
                    status: if b.on { "running" } else { "disabled" }.to_owned(),
                    reason: None,
                    permissions: Vec::new(),
                    active: true,
                    contexts: Vec::new(),
                },
                running: b.on,
                ticked: Some(b.on),
                built_in: Some(b.about),
            })
            .collect();
        list.extend(self.plugins().into_iter().map(|info| PanelRow {
            running: info.status == "running",
            ticked: tick(&info.id),
            info,
            built_in: None,
        }));
        for b in found {
            if !list.iter().any(|r| r.info.id == b.id) {
                list.push(PanelRow {
                    info: PluginInfo {
                        id: b.id,
                        name: b.name,
                        version: b.version,
                        status: if b.on { "not loaded" } else { "disabled" }.to_owned(),
                        reason: None,
                        permissions: Vec::new(),
                        active: false,
                        contexts: Vec::new(),
                    },
                    running: false,
                    ticked: Some(b.on),
                    built_in: None,
                });
            }
        }
        list
    }

    /// The panel's tree from the host's state: a list of the client's own parts, the loaded plugins
    /// and the found ones (their names taking the width their version and state leave), the chosen
    /// one's reason (why it stopped, or what a part of the client does), the host's own switches, and the buttons: Enable (lit for a plugin that
    /// is not running), Disable (one that is ticked), Reload (one running) and Reload All (lit
    /// while any runs).
    fn panel_tree(&self) -> pyreal_plugin_api::UiNode {
        let list = self.panel_rows();
        let chosen = self
            .panel_chosen
            .as_deref()
            .and_then(|id| list.iter().position(|r| r.info.id == id));
        let row = chosen.map(|i| &list[i]);
        // What a plugin wrote (its name, the error it faulted on) is shown as its words, quoted
        // and in their own colour, never as the client's.
        let rows: Vec<Value> = list
            .iter()
            .map(|r| {
                let p = &r.info;
                Value::List(vec![
                    if r.built_in.is_some() {
                        Value::from(p.name.as_str())
                    } else {
                        shown::plugin_cell(&p.name, shown::NAME)
                    },
                    Value::from(p.version.as_str()),
                    // A running plugin outside its contexts waits for one of them.
                    if p.status == "running" && !p.active {
                        Value::from(format!("idle ({})", p.contexts.join(", ")))
                    } else {
                        Value::from(p.status.as_str())
                    },
                ])
            })
            .collect();
        let faulted = row.is_some_and(|r| r.info.status == "faulted");
        let reloads = |r: &PanelRow| r.running && r.built_in.is_none();
        let node = |kind: &str| Value::map().with("kind", kind);
        // With no plugin to list, the panel says so.
        let none: Vec<Value> = if list.is_empty() {
            vec![node("label").with("text", NO_PLUGINS)]
        } else {
            Vec::new()
        };
        let button = |id: &str, text: &str, lit: bool| {
            node("button")
                .with("id", id)
                .with("text", text)
                .with("enabled", lit)
        };
        let reason = {
            let why = row.and_then(|r| r.info.reason.clone()).unwrap_or_default();
            let label = node("label").with("id", "reason");
            // A fault's reason is the plugin's error, its own words.
            if let Some(about) = row.and_then(|r| r.built_in) {
                label.with("text", about).with("tooltip", about)
            } else if faulted {
                label
                    .with("text", shown::quoted(&why, shown::LINE))
                    .with("color", shown::PLUGIN_COLOUR)
            } else {
                label.with("text", shown::bounded(&why, shown::LINE))
            }
        };
        let buttons = node("row").with(
            "children",
            vec![
                button("enable", "Enable", row.is_some_and(|r| !r.running)),
                button(
                    "disable",
                    "Disable",
                    row.is_some_and(|r| r.ticked == Some(true)),
                ),
                button("reload", "Reload", row.is_some_and(reloads)),
                button("reload_all", "Reload All", list.iter().any(reloads)),
            ],
        );
        let v = node("window")
            .with("id", PANEL)
            .with("title", "Plugins")
            .with("width", 60_i64)
            .with(
                "children",
                none.into_iter()
                    .chain([
                        node("list")
                            .with("id", "plugins")
                            .with(
                                "columns",
                                vec![
                                    Value::map().with("title", "Plugin").with("grow", 1_i64),
                                    Value::map().with("title", "Version").with("width", 8_i64),
                                    Value::map().with("title", "State").with("width", 16_i64),
                                ],
                            )
                            .with("rows", rows)
                            .with(
                                "selected",
                                chosen.map_or(Value::Nil, |i| {
                                    Value::Int(i64::try_from(i).unwrap_or(0) + 1)
                                }),
                            )
                            .with("height", 10_i64)
                            .with("grow", 1_i64),
                        reason,
                    ])
                    .chain(self.config.panel_switches.iter().map(|(id, text)| {
                        node("toggle")
                            .with("id", *id)
                            .with("text", text.as_str())
                            .with("value", self.switch(id))
                    }))
                    .chain([buttons])
                    .collect::<Vec<_>>(),
            );
        pyreal_plugin_api::UiNode::window_from_value(&v)
            .unwrap_or_else(|e| panic!("the plugin panel's own tree is valid: {e}"))
    }

    /// Rebuild the open panel when what it shows has changed.
    fn refresh_panel(&mut self) {
        let Some(p) = &self.panel else { return };
        if !p.open {
            return;
        }
        let tree = self.panel_tree();
        if let Some(p) = &mut self.panel {
            if p.tree != tree {
                p.tree = tree;
                p.revision += 1;
            }
        }
    }

    /// The player's input on the plugin panel.
    fn panel_input(&mut self, input: UiInput) -> Result<(), String> {
        match input {
            UiInput::Select { node, rows, .. } if node == "plugins" => {
                let list = self.panel_rows();
                self.panel_chosen = rows
                    .first()
                    .and_then(|r| usize::try_from(*r).ok())
                    .and_then(|r| list.get(r.wrapping_sub(1)))
                    .map(|r| r.info.id.clone());
            }
            UiInput::Click { node } if node == "enable" || node == "disable" => {
                if let Some(id) = self.panel_chosen.clone() {
                    if let Err(why) = self.set_ticked(&id, node == "enable") {
                        self.tell(&why);
                    }
                }
            }
            UiInput::Click { node } if node == "reload" => {
                if let Some(id) = self.panel_chosen.clone() {
                    self.request_reload(&id);
                }
            }
            UiInput::Click { node } if node == "reload_all" => self.reload_all(),
            UiInput::Change { node, value }
                if self.config.panel_switches.iter().any(|(id, _)| *id == node) =>
            {
                if value.as_bool().unwrap_or(false) {
                    self.switches_on.insert(node);
                } else {
                    self.switches_on.remove(&node);
                }
            }
            UiInput::Close => {
                if let Some(p) = &mut self.panel {
                    p.open = false;
                    p.revision += 1;
                }
                return Ok(());
            }
            other => return Err(format!("the plugin panel takes no {other:?}")),
        }
        self.refresh_panel();
        Ok(())
    }

    /// A player's input on a plugin window, delivered to the plugin at the next frame. A change
    /// or a close is applied to the window at once, so it is drawn as the player left it.
    ///
    /// # Errors
    /// No such plugin, window or node.
    pub fn ui_input(&mut self, plugin: &str, window: &str, input: UiInput) -> Result<(), String> {
        if plugin == HOST_ID && window == PANEL {
            return self.panel_input(input);
        }
        let unlocked = self.huds_unlocked;
        let slot = self
            .plugins
            .iter_mut()
            .find(|s| s.state.manifest.id.as_str() == plugin)
            .ok_or_else(|| format!("no plugin {plugin:?}"))?;
        if !slot.state.active {
            return Err(format!("{plugin} is not active here"));
        }
        let win = slot
            .state
            .windows
            .get_mut(window)
            .ok_or_else(|| format!("no window {window:?}"))?;
        // While the HUDs are unlocked a press on one moves it: its controls take no input.
        if unlocked
            && win.tree.kind == pyreal_plugin_api::NodeKind::Hud
            && matches!(
                input,
                UiInput::Click { .. } | UiInput::Change { .. } | UiInput::Select { .. }
            )
        {
            return Ok(());
        }
        let base = Value::map().with("window", window);
        let event = match input {
            UiInput::Click { node } => {
                win.tree
                    .find(&node)
                    .ok_or_else(|| format!("no node {node:?}"))?;
                Event::new("ui.clicked", base.with("id", node))
            }
            UiInput::Change { node, value } => {
                win.tree
                    .set_prop(&node, "value", value.clone())
                    .map_err(|e| e.to_string())?;
                // Text the player is typing is already shown as typed: the window is not built
                // again under the caret.
                let typed = win.tree.find(&node).is_some_and(|n| {
                    matches!(
                        n.kind,
                        pyreal_plugin_api::NodeKind::Input | pyreal_plugin_api::NodeKind::TextBox
                    )
                });
                if !typed {
                    win.revision += 1;
                }
                Event::new("ui.changed", base.with("id", node).with("value", value))
            }
            UiInput::Select { node, rows, column } => {
                let first = rows.first().copied().map_or(Value::Nil, Value::Int);
                win.tree
                    .set_prop(&node, "selected", first)
                    .map_err(|e| e.to_string())?;
                win.revision += 1;
                Event::new(
                    "ui.selected",
                    base.with("id", node)
                        .with(
                            "rows",
                            Value::List(rows.into_iter().map(Value::Int).collect()),
                        )
                        .with("column", column.map_or(Value::Nil, Value::Int)),
                )
            }
            UiInput::Close => {
                win.open = false;
                win.revision += 1;
                Event::new("ui.closed", base)
            }
            asked @ (UiInput::Minimize | UiInput::Restore) => {
                if win.tree.props.get("minimize").and_then(Value::as_bool) != Some(true) {
                    return Err(format!("window {window:?} has no minimize button"));
                }
                let minimized = matches!(asked, UiInput::Minimize);
                if win.minimized == minimized {
                    return Ok(());
                }
                win.minimized = minimized;
                win.revision += 1;
                let key = format!("minimized/{plugin}/{window}");
                if minimized {
                    self.shared.layout.insert(key, Value::Bool(true));
                } else {
                    self.shared.layout.remove(&key);
                }
                self.shared.layout_dirty = true;
                Event::new(
                    if minimized {
                        "ui.minimized"
                    } else {
                        "ui.restored"
                    },
                    base,
                )
            }
            UiInput::Resize { width, height } => {
                if win.tree.props.get("resizable").and_then(Value::as_bool) != Some(true) {
                    return Err(format!("window {window:?} is not resizable"));
                }
                // Within the bounds the plugin declared, and never below one cell and one line.
                let bound = |k: &str| win.tree.props.get(k).and_then(Value::as_i64);
                let clamp = |v: i64, lo: Option<i64>, hi: Option<i64>| {
                    let v = hi.map_or(v, |h| v.min(h));
                    lo.map_or(v, |l| v.max(l)).max(1)
                };
                let w = clamp(width, bound("min_width"), bound("max_width"));
                let h = clamp(height, bound("min_height"), bound("max_height"));
                win.size = Some((w, h));
                win.revision += 1;
                let key = format!("size/{plugin}/{window}");
                self.shared
                    .layout
                    .insert(key, Value::map().with("width", w).with("height", h));
                self.shared.layout_dirty = true;
                Event::new("ui.resized", base.with("width", w).with("height", h))
            }
            UiInput::Canvas {
                node,
                x,
                y,
                wheel,
                dx,
                dy,
            } => {
                let takes = win.tree.find(&node).is_some_and(|n| {
                    n.kind == pyreal_plugin_api::NodeKind::Canvas
                        && n.props.get("pointer").and_then(Value::as_bool) == Some(true)
                });
                if !takes {
                    return Err(format!("no canvas {node:?} that takes the pointer"));
                }
                let round = |v: f64| (v * 100.0).round() / 100.0;
                Event::new(
                    "ui.canvas",
                    base.with("id", node)
                        .with("x", round(x))
                        .with("y", round(y))
                        .with("wheel", round(wheel))
                        .with("dx", round(dx))
                        .with("dy", round(dy)),
                )
            }
        };
        self.ui_inbox.push_back((Some(plugin.to_owned()), event));
        Ok(())
    }

    /// Every active plugin's windows of its own drawing, as its last frame drew them: `(plugin id,
    /// frame)`. An inactive plugin's are left out (hidden) and come back as they were.
    #[must_use]
    pub fn immediate_frames(&self) -> Vec<(String, &pyreal_plugin_immediate::Frame)> {
        let mut frames: Vec<_> = self
            .plugins
            .iter()
            .filter(|s| s.state.active && !(self.scripts_covered && s.state.script.is_some()))
            .filter_map(|s| {
                s.state
                    .immediate
                    .as_ref()
                    .map(|f| (s.state.manifest.id.to_string(), f))
            })
            .collect();
        self.shared.immediate.order(&mut frames);
        frames
    }

    /// The active plugins' windows of their own drawing as they are drawn, back to front, for the
    /// router.
    fn drawn_stack(&self) -> Vec<(String, pyreal_plugin_immediate::route::Drawn<'_>)> {
        immediate_stack(&self.plugins, &self.shared.immediate, self.scripts_covered)
    }

    /// Route one input among the plugins' windows of their own drawing: each plugin's input is
    /// heard at the next frame, a gesture of the player's. Answers whether the game is kept from it.
    fn route_immediate(
        &mut self,
        f: impl FnOnce(
            &mut pyreal_plugin_immediate::Router,
            &pyreal_plugin_immediate::route::Stack<'_>,
        ) -> pyreal_plugin_immediate::route::Routed,
    ) -> bool {
        if !self
            .config
            .capabilities
            .contains(&HostCapability::UiImmediate)
        {
            return false;
        }
        let stack = immediate_stack(&self.plugins, &self.shared.immediate, self.scripts_covered);
        let (told, taken) = f(&mut self.shared.immediate, &stack);
        for (plugin, e) in told {
            self.ui_inbox.push_back((Some(plugin), e));
        }
        taken
    }

    /// A logical pixel's size in the screen's pixels.
    fn immediate_scale(&self) -> f32 {
        #[allow(clippy::cast_possible_truncation)] // a scale
        self.immediate_screen
            .map_or(1.0, |(_, _, s)| s as f32)
            .max(f32::EPSILON)
    }

    /// The pointer moved to `(x, y)` in the screen's pixels: whether the plugins' windows keep it
    /// from the game.
    pub fn immediate_pointer_moved(&mut self, x: f32, y: f32) -> bool {
        let s = self.immediate_scale();
        self.pointer_goes_to(None);
        let taken = self.route_immediate(|r, st| r.moved(st, x / s, y / s));
        self.settle_script_windows();
        taken
    }

    /// The pointer left the game's window.
    pub fn immediate_pointer_left(&mut self) {
        self.route_immediate(|r, _| r.left());
    }

    /// A mouse button went down or came up where the pointer is: whether the plugins' windows
    /// keep it from the game.
    pub fn immediate_button(
        &mut self,
        button: pyreal_plugin_immediate::Button,
        down: bool,
    ) -> bool {
        if self.script_strip_button(button, down) {
            return true;
        }
        self.route_immediate(|r, st| r.button(st, button, down))
    }

    /// The wheel turned `notches` (up positive) where the pointer is: whether the plugins' windows
    /// keep it from the game.
    pub fn immediate_wheel(&mut self, notches: f32) -> bool {
        self.route_immediate(|r, st| r.wheel(st, notches))
    }

    /// Key `key`, by the name the plugins know it by, went down or came up: whether a plugin's
    /// window keeps it from the game.
    pub fn immediate_key(
        &mut self,
        key: &str,
        down: bool,
        mods: pyreal_plugin_immediate::Mods,
    ) -> bool {
        self.route_immediate(|r, st| r.key(st, key, down, mods))
    }

    /// Whether the host offers typed text to the plugins' windows.
    fn immediate_text_offered(&self) -> bool {
        self.config
            .capabilities
            .contains(&HostCapability::UiImmediateText)
    }

    /// The player typed `text`: whether a plugin's window keeps it from the game.
    pub fn immediate_text(&mut self, text: &str) -> bool {
        self.immediate_text_offered() && self.route_immediate(|r, st| r.text(st, text))
    }

    /// Whether a plugin's window takes text now, so the player's paste keystroke is its: then the
    /// host reads the clipboard and calls [`Self::immediate_paste`].
    #[must_use]
    pub fn immediate_wants_paste(&self) -> bool {
        self.immediate_text_offered() && self.immediate_text_wanted().is_some()
    }

    /// The player pasted `text` on their own keystroke.
    pub fn immediate_paste(&mut self, text: &str) -> bool {
        self.immediate_text_offered() && self.route_immediate(|r, st| r.paste(st, text))
    }

    /// While a plugin's window takes text: where an input method's box goes, if it says, in the
    /// plugin's logical pixels.
    #[must_use]
    pub fn immediate_text_wanted(&self) -> Option<Option<pyreal_plugin_immediate::Rect>> {
        self.shared.immediate.text_wanted(&self.drawn_stack())
    }

    /// The pointer's shape a plugin's window asks for where the pointer is.
    #[must_use]
    pub fn immediate_cursor(&self) -> Option<pyreal_plugin_immediate::Cursor> {
        self.shared.immediate.cursor(&self.drawn_stack())
    }

    /// The plugins' windows of their own drawing as a host with no screen keeps them, as text:
    /// `screen <w>x<h> scale=<s>` once it is told, then for each plugin with a frame or textures,
    /// `plugin <id>`, its textures (`texture <id> <w>x<h>`), its last frame (the frame's own text
    /// form) and, while one of its windows has the focus, `focus <window>`.
    #[must_use]
    pub fn immediate_dump(&self) -> String {
        use std::fmt::Write;
        let mut out = String::new();
        if let Some((w, h, s)) = self.immediate_screen {
            let _ = writeln!(out, "screen {w}x{h} scale={s}");
        }
        for slot in &self.plugins {
            let st = &slot.state;
            let ids: Vec<u32> = st.immediate_textures.ids().collect();
            if st.immediate.is_none() && ids.is_empty() {
                continue;
            }
            let id = st.manifest.id.as_str();
            let _ = writeln!(out, "plugin {id}");
            for t in ids {
                if let Some(tex) = st.immediate_textures.get(t) {
                    let _ = writeln!(out, "texture {t} {}x{}", tex.width, tex.height);
                }
            }
            if let Some(f) = &st.immediate {
                out.push_str(&f.dump());
            }
            if let Some(f) = self.shared.immediate.focus().filter(|f| f.plugin == id) {
                let _ = writeln!(out, "focus {}", f.window);
            }
        }
        out
    }

    /// The text plugins copied since the last call, for the clipboard, the last last.
    pub fn take_immediate_copies(&mut self) -> Vec<String> {
        std::mem::take(&mut self.shared.copied)
    }

    /// The game's window lost the focus: no press is held any more.
    pub fn immediate_unfocused(&mut self) {
        self.shared.immediate.unfocused();
        self.close_held = None;
    }

    /// What changed of the plugins' textures since the last call, for the presentation: each
    /// texture made or changed, as it is now, and each one let go (`None`), a plugin's all of
    /// them once it is unloaded. `seen` is called once for each, with the plugin's id and the
    /// texture's.
    pub fn take_immediate_textures(
        &mut self,
        seen: &mut dyn FnMut(&str, u32, Option<&pyreal_plugin_immediate::Texture>),
    ) {
        for (plugin, id) in std::mem::take(&mut self.immediate_gone) {
            seen(&plugin, id, None);
        }
        for s in &mut self.plugins {
            let plugin = s.state.manifest.id.to_string();
            let (made, released) = s.state.immediate_textures.take_changes();
            for (id, t) in made {
                seen(&plugin, id, Some(t));
            }
            for id in released {
                seen(&plugin, id, None);
            }
        }
    }

    /// The area plugins' windows of their own drawing are drawn in: `width` by `height` of their
    /// logical pixels, `scale` of the screen's pixels to one. When it changes, every plugin
    /// listening hears `ui.immediate.screen` at the next frame; a plugin that becomes active later
    /// (loaded later, or its context begun) hears it then. A host without
    /// [`HostCapability::UiImmediate`] tells nobody.
    pub fn set_immediate_screen(&mut self, width: f64, height: f64, scale: f64) {
        if !self
            .config
            .capabilities
            .contains(&HostCapability::UiImmediate)
        {
            return;
        }
        let round = |v: f64| (v * 1000.0).round() / 1000.0;
        let now = (round(width), round(height), round(scale));
        if self.immediate_screen == Some(now) {
            return;
        }
        self.immediate_screen = Some(now);
        #[allow(clippy::cast_possible_truncation)] // screen pixels
        let area = (now.0 as f32, now.1 as f32);
        self.shared.immediate_area = area;
        // Each active plugin here now hears it; one that becomes active later hears it then.
        let active: Vec<String> = self
            .plugins
            .iter()
            .filter(|s| s.state.active)
            .map(|s| s.state.manifest.id.to_string())
            .collect();
        for id in active {
            self.tell_screen(id);
        }
    }

    /// Tell `id` the area its own windows are drawn in at the next frame, once: in place of a
    /// telling already waiting for it.
    fn tell_screen(&mut self, id: String) {
        let Some(screen) = self.immediate_screen else {
            return;
        };
        self.told
            .retain(|(p, e)| !(*p == id && e.name == "ui.immediate.screen"));
        self.told.push_back((id, immediate_screen_event(screen)));
    }

    /// The player pressed the game's world map: at the next frame every plugin active here that
    /// listens hears `map.clicked`, with the place under the pointer, the button and the
    /// modifiers held. It is no gesture, the map being the game's and no plugin's own. A host
    /// without [`HostCapability::MapClicks`] tells no plugin, and a press off the world (on the
    /// map's margin) is not told.
    pub fn map_click(&mut self, click: &MapClick) {
        let round = |v: f64| (v * 1000.0).round() / 1000.0;
        let (ns, ew) = (round(click.ns), round(click.ew));
        if !self
            .config
            .capabilities
            .contains(&HostCapability::MapClicks)
            || places::from_coords(ns, ew, 0.0).is_none()
        {
            return;
        }
        let event = Event::new(
            "map.clicked",
            Value::map()
                .with("position", Value::map().with("ns", ns).with("ew", ew))
                .with("button", click.button.name())
                .with(
                    "modifiers",
                    Value::map()
                        .with("ctrl", click.ctrl)
                        .with("shift", click.shift)
                        .with("alt", click.alt),
                ),
        );
        self.ui_inbox.push_back((None, event));
    }

    /// The player picked `object` in the world for the plugins (the host's key for it): at the
    /// next frame every plugin active here that listens hears `world.picked`. It is no gesture,
    /// the key being the host's. A host without [`HostCapability::WorldPicks`] tells no plugin.
    pub fn world_pick(&mut self, object: pyreal_primitives::ObjectId) {
        if object.0 == 0
            || !self
                .config
                .capabilities
                .contains(&HostCapability::WorldPicks)
        {
            return;
        }
        let event = Event::new("world.picked", Value::map().with("object", object.0));
        self.ui_inbox.push_back((None, event));
    }

    /// The key a plugin asked the player for whose prompt is up: the action's id. While there is
    /// one, the client takes the player's next key for it ([`Self::bindings_captured`]) and lets it
    /// reach nothing else.
    #[must_use]
    pub fn bindings_capturing(&self) -> Option<i64> {
        self.shared.bindings.capturing().map(|c| c.id)
    }

    /// The player pressed a key for the capture `id`: its name, and the token the client keeps it
    /// by. `None`: the player cancelled.
    pub fn bindings_captured(&mut self, id: i64, key: Option<(String, u64)>) {
        self.shared.bindings.captured(id, key);
    }

    /// What the plugins asked the client to do with the player's keys, in the order asked: each
    /// to carry out and answer ([`Self::bindings_answer`]).
    pub fn take_bindings_requests(&mut self) -> Vec<bindings::Request> {
        self.shared.bindings.take_requests()
    }

    /// The client carried out request `id`: what it answers.
    pub fn bindings_answer(&mut self, id: i64, result: Result<Value, String>) {
        self.shared.bindings.answer(id, result);
    }

    /// The client's keys now, as the plugins may read them.
    pub fn set_bindings_view(&mut self, view: bindings::View) {
        self.shared.bindings.set_view(view);
    }

    /// The tokens the plugins hold for keys the player gave them.
    #[must_use]
    pub fn bindings_tokens(&self) -> Vec<u64> {
        self.shared.bindings.tokens()
    }

    /// What a key was taken from, as a plugin reads it.
    #[must_use]
    pub fn bindings_holders(&self, holders: &[bindings::Holder]) -> Value {
        self.shared.bindings.holders_value(holders)
    }

    /// The plugin command keys given out: by index, the plugin and command line each stands for.
    #[must_use]
    pub fn command_keys(&self) -> &std::collections::BTreeMap<u32, (String, String)> {
        &self.shared.bindings.commands
    }

    /// The player pressed the key given to plugin command `index`: at the next frame its command
    /// runs as the player typing it would, a gesture.
    pub fn press_command_key(&mut self, index: u32) {
        if self.config.capabilities.contains(&HostCapability::Bindings) {
            self.shared.bindings.press(index);
        }
    }

    /// The player's answer to the file a plugin asks for: the file picked given, or the request
    /// refused.
    fn import_reply(
        &mut self,
        reply: &pyreal_client_runtime::dialogs::HostReply,
    ) -> Result<(), String> {
        let Some(r) = self.import.queue.front().cloned() else {
            return Err("no plugin is asking for a file".into());
        };
        let answer = if reply.yes {
            let Some(name) = reply.picked.and_then(|i| self.import.files.get(i)).cloned() else {
                return Err("no file is chosen".into());
            };
            match self
                .files
                .read(HOST_ID, &format!("{}{name}", import::FOLDER))
            {
                Some(b) if b.len() <= import::MAX_BYTES => Ok(Value::map()
                    .with("name", name.as_str())
                    .with("text", String::from_utf8_lossy(&b).into_owned())),
                Some(_) => Err("the file is too large".to_owned()),
                None => Err("the file could not be read".to_owned()),
            }
        } else {
            self.import.refused(&r.plugin, self.now);
            Err("refused".to_owned())
        };
        self.import.queue.pop_front();
        self.host_log(format!(
            "{} {} a file",
            r.plugin,
            if answer.is_ok() {
                "was given"
            } else {
                "was refused"
            }
        ));
        self.shared.actions.settle_later(actions::Settled {
            plugin: r.plugin,
            id: r.id,
            action: "files.import",
            result: answer,
        });
        self.put_import();
        Ok(())
    }

    /// Put the request in front before the player with the files it may be given, or take the
    /// question down when none waits.
    fn put_import(&mut self) {
        let files = match self.import.queue.front() {
            Some(r) => import::Import::matching(&self.files.list(HOST_ID), r),
            None => Vec::new(),
        };
        self.import.put(files);
    }

    /// Whether the interface shown draws the plugin windows. While it does not, each toast is told
    /// in the chat once instead.
    pub fn set_windows_shown(&mut self, shown: bool) {
        self.windows_shown = shown;
    }

    /// The question the host is putting to the player now: a file a plugin asked for, picked
    /// from the list. Only the host raises it, and only [`Self::reply`] answers it.
    #[must_use]
    pub fn question(&self) -> Option<pyreal_client_runtime::dialogs::HostQuestion> {
        if let Some(q) = self.shared.bindings.question() {
            return Some(q);
        }
        let r = self.import.queue.front()?;
        let asker = match self.slot(&r.plugin) {
            Some(s) => format!(
                "{} {} ({})",
                shown::bounded(&s.state.manifest.name, shown::NAME),
                shown::bounded(&s.state.manifest.version.to_string(), shown::NAME),
                r.plugin,
            ),
            None => r.plugin.clone(),
        };
        self.import.question(asker)
    }

    /// The player's answer to the question [`Self::question`] put as `reply.id`: the file picked
    /// given, or the request refused. An answer to a question no longer put answers nothing.
    ///
    /// # Errors
    /// `reply.id` is not the question put, or it gives a file with none picked.
    pub fn reply(
        &mut self,
        reply: &pyreal_client_runtime::dialogs::HostReply,
    ) -> Result<(), String> {
        if reply.id >= bindings::QUESTION_IDS {
            return self.shared.bindings.reply(reply.id);
        }
        if self.question().map(|q| q.id) != Some(reply.id) {
            return Err("that question is no longer asked".to_owned());
        }
        self.import_reply(reply)
    }

    /// [`Self::reply`] with the question numbered `id` answered as it was put: `yes` gives no
    /// file (none is picked), `false` refuses it.
    ///
    /// # Errors
    /// As [`Self::reply`].
    pub fn answer_question(&mut self, id: u64, yes: bool) -> Result<(), String> {
        let q = self
            .question()
            .filter(|q| q.id == id)
            .ok_or_else(|| "that question is no longer asked".to_owned())?;
        self.reply(&pyreal_client_runtime::dialogs::HostReply::to(&q, yes))
    }

    /// The audit's view of the loaded plugins.
    #[must_use]
    pub fn audit_entries(&self) -> Vec<AuditEntry> {
        self.plugins
            .iter()
            .filter(|s| !s.state.builtin)
            .map(|s| {
                let m = &s.state.manifest;
                AuditEntry {
                    id: m.id.to_string(),
                    name: m.name.clone(),
                    version: m.version.to_string(),
                    authors: m.authors.clone(),
                    homepage: m.homepage.clone(),
                    permissions: m.permissions.keys().map(|p| p.name()).collect(),
                }
            })
            .collect()
    }

    /// Write every changed store out now.
    pub fn flush(&mut self) {
        let Self {
            plugins, storage, ..
        } = self;
        for s in plugins.iter_mut() {
            flush_slot(&mut s.state, storage.as_mut());
        }
        self.save_layout();
        if let Some(n) = self.shared.automation.as_mut() {
            n.flush_learned();
        }
    }

    /// Every hotkey of every running plugin active here, in load order: the `hotkey` nodes of its
    /// windows, open or closed.
    #[must_use]
    pub fn hotkeys(&self) -> Vec<Hotkey> {
        fn walk(
            n: &pyreal_plugin_api::UiNode,
            out: &mut Vec<(String, String, String, Option<String>)>,
        ) {
            if n.kind == pyreal_plugin_api::NodeKind::Hotkey {
                if let Some(id) = &n.id {
                    let key = n.text("key");
                    out.push((
                        id.clone(),
                        n.text("command").to_owned(),
                        n.text("text").to_owned(),
                        (!key.is_empty()).then(|| key.to_owned()),
                    ));
                }
            }
            for c in &n.children {
                walk(c, out);
            }
        }
        let mut out = Vec::new();
        for s in &self.plugins {
            if s.state.status != Status::Running || !s.state.active {
                continue;
            }
            for (w, win) in &s.state.windows {
                let mut found = Vec::new();
                walk(&win.tree, &mut found);
                out.extend(found.into_iter().map(|(node, command, text, key)| Hotkey {
                    plugin: s.state.manifest.id.to_string(),
                    window: w.clone(),
                    node,
                    command,
                    text,
                    key,
                }));
            }
        }
        out
    }

    /// The player pressed a plugin's hotkey: at the next frame its command runs as if the player
    /// had typed it, a gesture.
    ///
    /// # Errors
    /// No such hotkey of a plugin active here.
    pub fn press_hotkey(&mut self, plugin: &str, node: &str) -> Result<(), String> {
        if !self
            .hotkeys()
            .iter()
            .any(|h| h.plugin == plugin && h.node == node)
        {
            return Err(format!("{plugin} has no hotkey {node:?} here"));
        }
        self.hotkeys_pressed
            .push((plugin.to_owned(), node.to_owned()));
        Ok(())
    }

    /// Every command claimed by a running plugin active here, in load order and by verb.
    #[must_use]
    pub fn commands(&self) -> Vec<Command> {
        self.plugins
            .iter()
            .filter(|s| s.state.status == Status::Running && s.state.active)
            .flat_map(|s| {
                let plugin = s.state.manifest.id.to_string();
                s.state.commands.iter().map(move |(verb, help)| Command {
                    plugin: plugin.clone(),
                    verb: verb.clone(),
                    help: help.clone(),
                })
            })
            .collect()
    }

    /// The player ran plugin `plugin`'s command `verb` from one of the interface's own controls:
    /// at the next frame it runs as if the player had typed `/verb`, a gesture.
    ///
    /// # Errors
    /// No such command of a plugin running and active here.
    pub fn run_command(&mut self, plugin: &str, verb: &str) -> Result<(), String> {
        let verb = verb.to_ascii_lowercase();
        if !self
            .commands()
            .iter()
            .any(|c| c.plugin == plugin && c.verb == verb)
        {
            return Err(format!("{plugin} has no command /{verb} here"));
        }
        self.commands_run.push((plugin.to_owned(), verb));
        Ok(())
    }

    /// The plugin bar: each plugin active here, in load order, with its main window: `main`, else
    /// its first window, else its first HUD.
    #[must_use]
    pub fn bar(&self) -> Vec<BarEntry> {
        self.plugins
            .iter()
            .filter(|s| s.state.active && s.state.script.is_none())
            .map(|s| {
                let st = &s.state;
                let first = |kind: pyreal_plugin_api::NodeKind| {
                    st.windows
                        .iter()
                        .find(|(_, w)| w.tree.kind == kind)
                        .map(|(k, _)| k.clone())
                };
                let window = if st.windows.contains_key("main") {
                    Some("main".to_owned())
                } else {
                    first(pyreal_plugin_api::NodeKind::Window)
                        .or_else(|| first(pyreal_plugin_api::NodeKind::Hud))
                };
                let open = window
                    .as_ref()
                    .and_then(|w| st.windows.get(w))
                    .is_some_and(|w| w.open);
                BarEntry {
                    id: st.manifest.id.to_string(),
                    name: st.manifest.name.clone(),
                    state: if st.status == Status::Running {
                        st.bar_state.clone()
                    } else {
                        "error".to_owned()
                    },
                    window,
                    open,
                }
            })
            .collect()
    }

    /// The player clicked a plugin on the bar: its main window opens, or closes when open. The
    /// plugin hears `ui.opened` or `ui.closed`.
    ///
    /// # Errors
    /// No such plugin active here, or it has no window.
    pub fn toggle_window(&mut self, plugin: &str) -> Result<(), String> {
        let entry = self
            .bar()
            .into_iter()
            .find(|e| e.id == plugin)
            .ok_or_else(|| format!("{plugin} is not on the bar"))?;
        let window = entry
            .window
            .ok_or_else(|| format!("{plugin} has no window"))?;
        let slot = self
            .plugins
            .iter_mut()
            .find(|s| s.state.manifest.id.as_str() == plugin)
            .ok_or_else(|| format!("no plugin {plugin:?}"))?;
        let w = slot
            .state
            .windows
            .get_mut(&window)
            .ok_or_else(|| format!("no window {window:?}"))?;
        w.open = !w.open;
        w.by_player = w.open;
        w.revision += 1;
        let name = if w.open { "ui.opened" } else { "ui.closed" };
        self.ui_inbox.push_back((
            Some(plugin.to_owned()),
            Event::new(name, Value::map().with("window", window.as_str())),
        ));
        Ok(())
    }

    /// A remembered place or size of the interface, for the character in the world.
    #[must_use]
    pub fn layout(&self, key: &str) -> Option<&Value> {
        self.shared.layout.get(key)
    }

    /// Remember a place or size of the interface for the character in the world (kept with the
    /// stores, at the next save).
    pub fn remember(&mut self, key: &str, value: Value) {
        if self.shared.layout.get(key) != Some(&value) {
            self.shared.layout.insert(key.to_owned(), value);
            self.shared.layout_dirty = true;
        }
    }

    /// Forget where the player left each plugin window and the size they gave it, open or not, for
    /// the character in the world.
    pub fn forget_window_places(&mut self) {
        let before = self.shared.layout.len();
        self.shared
            .layout
            .retain(|k, _| !k.starts_with("size/") && !k.starts_with("at/"));
        self.shared.layout_dirty |= self.shared.layout.len() != before;
        for slot in &mut self.plugins {
            for win in slot.state.windows.values_mut() {
                if win.size.take().is_some() {
                    win.revision += 1;
                }
            }
        }
    }

    fn layout_key(&self) -> Option<String> {
        Some(format!(
            "{}:{}:{}",
            self.shared.world.as_deref()?,
            self.shared.account.as_deref().unwrap_or(""),
            self.shared.character.as_deref()?
        ))
    }

    fn load_layout(&mut self) {
        let Some(key) = self.layout_key() else {
            return;
        };
        self.shared.layout = self
            .storage
            .load(HOST_ID, LAYOUT_SCOPE)
            .and_then(|t| Value::from_json(&t).ok())
            .and_then(|v| v.get(&key).as_map().cloned())
            .unwrap_or_default();
        self.shared.layout_dirty = false;
    }

    fn save_layout(&mut self) {
        if !self.shared.layout_dirty {
            return;
        }
        let Some(key) = self.layout_key() else {
            return;
        };
        let mut all = self
            .storage
            .load(HOST_ID, LAYOUT_SCOPE)
            .and_then(|t| Value::from_json(&t).ok())
            .and_then(|v| v.as_map().cloned())
            .unwrap_or_default();
        all.insert(key, Value::Map(self.shared.layout.clone()));
        self.storage
            .save(HOST_ID, LAYOUT_SCOPE, &Value::Map(all).to_json());
        self.shared.layout_dirty = false;
    }

    fn slot(&self, id: &str) -> Option<&Slot> {
        self.plugins
            .iter()
            .find(|s| s.state.manifest.id.as_str() == id)
    }

    fn index(&self, id: &str) -> Option<usize> {
        self.plugins
            .iter()
            .position(|s| s.state.manifest.id.as_str() == id)
    }

    fn host_log(&mut self, line: String) {
        // A line can carry a plugin's own text (a failure's message, a manifest's key).
        let line = pyreal_plugin_api::engine::console_line(&line).into_owned();
        tracing::info!(target: "dereth::plugins", "{line}");
    }

    /// A line in the chat window from the host itself.
    fn tell(&mut self, text: &str) {
        self.shared.tell(text);
    }

    // ---------------------------------------------------------------------------------------------
    // The frame
    // ---------------------------------------------------------------------------------------------

    /// One frame (see the crate documentation).
    pub fn step(&mut self, frame: &mut HookFrame<'_>) {
        self.now = frame.local_time;
        self.frame_gap = self
            .last_frame
            .replace(frame.local_time)
            .map_or(0.0, |t| (frame.local_time - t).max(0.0));
        self.light = frame.light;
        self.selected_at = frame.world.selected.and_then(|id| frame.places.object(id));
        // The status board's changes before this frame are heard in it; this frame's, in the next.
        self.shared.status.begin_frame();
        // What was kept of the last frame's game.
        self.shared.held_items = None;
        if let Some(coming) = &self.policy_coming {
            match coming.try_recv() {
                Ok((policy, origin)) => self.set_world_policy_from(policy, origin),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    tracing::warn!("--plugin-policy did not come; the defaults apply");
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => return,
            }
            self.policy_coming = None;
        }
        self.frame_spent = std::time::Duration::ZERO;
        // The places a plugin searches, kept up with the client's stores here, outside every
        // plugin's share of the frame: from the first frame a plugin that plans journeys is
        // active, so its first search does not make the index in its own share.
        let searching = self.plugins.iter().any(|s| {
            s.state.status == Status::Running
                && s.state.active
                && (s
                    .state
                    .manifest
                    .required
                    .contains(&HostCapability::NavJourney)
                    || s.state
                        .manifest
                        .optional
                        .contains(&HostCapability::NavJourney))
        });
        self.shared.index.refresh(
            &crate::search::Stores {
                portals: frame.travel_store,
                places: frame.world_places,
                map: frame.map_places,
            },
            searching,
        );
        let (mine, _) = self.frame_budgets();
        if let Some(s) = self.scripts.as_deref_mut() {
            s.spent = std::time::Duration::ZERO;
        }
        for (id, verb) in std::mem::take(&mut self.shared.verbs_taken) {
            if let Some(i) = self.index(&id) {
                self.plugins[i].state.commands.remove(&verb);
            }
        }
        for s in &mut self.plugins {
            s.prints = 0;
            s.state.turn_log(self.now, false);
            s.state.frame_spent = if s.state.is_runner() || s.state.script.is_some() {
                std::time::Duration::ZERO
            } else {
                let past = s.state.frame_spent.saturating_sub(mine);
                past.min(mine * MAX_DEBT_FRAMES)
            };
        }
        if !frame.outcomes.is_empty() {
            tracing::debug!(target: "dereth::plugin::actions", "at {:.2}: {:?}", self.now, frame.outcomes);
        }
        if self.config.watch && self.now - self.last_watch >= 1.0 {
            self.last_watch = self.now;
            let mut changed = self.source.changed();
            for f in &mut self.found {
                changed.extend(f.source.changed());
            }
            for id in changed {
                if self.index(id.as_str()).is_some() {
                    self.pending
                        .push_back(Pending::Reload(id.to_string(), Why::Reload));
                }
            }
        }
        if self.runner_back.is_some_and(|t| self.now >= t) {
            self.runner_back = None;
            if self
                .slot(automation::metas::RUNNER)
                .is_some_and(|s| s.state.status != Status::Running)
            {
                self.pending.push_back(Pending::Reload(
                    automation::metas::RUNNER.to_owned(),
                    Why::Builtin,
                ));
            }
        }
        while let Some(op) = self.pending.pop_front() {
            match op {
                Pending::Load(p, why) => {
                    let id = p.manifest().map(|m| m.id.to_string()).unwrap_or_default();
                    if let Some(name) = self
                        .load_as(p, Some(frame), None, why == Why::Builtin)
                        .filter(|_| why != Why::Builtin)
                    {
                        let done = if why == Why::Enable {
                            "enabled"
                        } else {
                            "loaded"
                        };
                        self.tell_life(&id, &name, done);
                    }
                }
                Pending::Unload(id, why) => {
                    let done = if why == Why::Disable {
                        "disabled"
                    } else {
                        "unloaded"
                    };
                    if let Some(i) = self
                        .index(&id)
                        .filter(|i| self.plugins[*i].state.script.is_none())
                    {
                        let name = self.name_of(&id);
                        self.unload(i, Some(frame));
                        self.tell_life(&id, &name, done);
                    } else if why != Why::Disable {
                        self.tell(&format!("no plugin {id} is loaded"));
                    }
                }
                Pending::Reload(id, why) => self.reload(&id, Some(frame), why),
            }
        }
        self.reconcile_contexts(frame);
        self.note_appraisals(frame);

        // The contracts' records anchored to the game's clock before anything reads them.
        self.shared.quests.refresh(frame);

        // The frame's messages first: the state changes below are what they did.
        let mut events: Vec<(Target, Event)> = self.message_events(frame);
        events.extend(
            self.shared
                .session
                .observe(frame)
                .into_iter()
                .map(|e| (Target::All, e)),
        );
        let subscribed: std::collections::BTreeSet<String> = self
            .plugins
            .iter()
            .filter(|s| s.state.status == Status::Running && s.state.active)
            .flat_map(|s| s.state.subscriptions.iter().cloned())
            .collect();
        // Who changed the selection, where the host can tell.
        let source = if self.config.selection_source {
            frame.world.selection_source
        } else {
            pyreal_client_model::selection::SelectionSource::Unknown
        };
        let actions = &self.shared.actions;
        events.extend(
            self.observer
                .observe(frame, &|name| subscribed.contains(name))
                .into_iter()
                .map(|mut e| {
                    if e.name == "world.selection_changed" {
                        e.data = observe::with_selection_source(e.data, source, |mark| {
                            actions.sent_by(mark).map(str::to_owned)
                        });
                    }
                    (Target::All, e)
                }),
        );
        // The fights' events, after the state changes their messages made.
        let fights = self
            .fights
            .feed(frame.messages, &combat_events::FrameSight(frame), self.now);
        for e in &fights {
            let ev = e.to_event();
            if subscribed.contains(&ev.name) {
                events.push((Target::All, ev));
            }
        }
        if let Some(n) = self.shared.automation.as_mut() {
            n.fight_events(&fights, frame);
        }
        // The actions this frame settled, after the state changes that settled them.
        let mut settled = self.shared.actions.settle(frame);
        settled.extend(self.shared.session.settle(frame));
        // The travel's news: journeys' progress to the plugins that asked, and their ends.
        let (journeys, progress) = self.shared.nav.travel_news(frame);
        settled.extend(journeys);
        for (plugin, name, data) in progress {
            if let Some(i) = self.index(&plugin) {
                events.push((Target::One(i), Event::new(name, data)));
            }
        }
        settled.extend(self.net_answers());
        // A question about a plugin's own combine, give or use, to that plugin alone.
        for (plugin, q) in self.shared.actions.new_questions(frame) {
            let Some(i) = self.index(&plugin) else {
                continue;
            };
            let event = match q {
                actions::Question::Craft(q) => {
                    let mut data = Value::map()
                        .with("question", q.context)
                        .with("item", q.item.0)
                        .with("target", q.target.0)
                        .with("text", q.text.as_str());
                    if let Some(c) = q.chance {
                        data = data.with("chance", f64::from(c));
                    }
                    Event::new("craft.confirm", data)
                }
                actions::Question::AfterAct(q) => Event::new(
                    "game.confirm",
                    Value::map()
                        .with("question", q.context)
                        .with(
                            "type",
                            if q.confirmation_type == 6 {
                                "augmentation"
                            } else {
                                "yes_no"
                            },
                        )
                        .with("after", q.after.name())
                        .with("object", q.object.0)
                        .with("text", q.text.as_str()),
                ),
            };
            events.push((Target::One(i), event));
        }
        // The questions put to the character, to every plugin, and their endings with who ended
        // each; the player hears which plugin answered for them.
        let (asked, ended) = self.shared.actions.put_news(frame);
        for q in asked {
            events.push((
                Target::All,
                Event::new(
                    "social.question",
                    Value::map()
                        .with("question", q.context)
                        .with("type", put_question_type(q.confirmation_type))
                        .with("text", q.text.as_str()),
                ),
            ));
        }
        for (e, plugin) in ended {
            use pyreal_client_model::questions::Ender;
            let by = match e.by {
                Ender::Player => "player",
                Ender::Plugin => "plugin",
                Ender::Server => "server",
            };
            let mut data = Value::map().with("question", e.context).with("by", by);
            if let Some(yes) = e.yes {
                data = data.with("yes", yes);
            }
            if let Some(p) = &plugin {
                data = data.with("plugin", p.as_str());
                if let (Some(i), Some(yes)) = (self.index(p), e.yes) {
                    let name = told_name(&self.plugins[i].state.manifest);
                    let answer = if yes { "Yes" } else { "No" };
                    self.tell(&format!("{name} answered {answer}: {}", e.text));
                }
            }
            events.push((Target::All, Event::new("social.question_ended", data)));
        }
        for s in settled {
            if s.plugin == automation::NATIVE {
                if let Some(n) = self.shared.automation.as_mut() {
                    if let (Ok(how), "nav.path_to") = (&s.result, s.action) {
                        n.journey_done(how);
                    }
                    n.settled.push((s.id, s.result.map(|_| ())));
                }
                continue;
            }
            let Some(i) = self.index(&s.plugin) else {
                continue;
            };
            let base = Value::map().with("id", s.id).with("action", s.action);
            let e = match s.result {
                Ok(v) => Event::new("action.completed", base.with("value", v)),
                Err(r) => {
                    let mut v = base.with("reason", r);
                    // A move along a door stopped: which door, and what the client knows of it.
                    if let Some(door) = self.shared.nav.take_shut_door(&s.plugin, s.id) {
                        v = v.with("door", door);
                    }
                    // Or a creature.
                    if let Some(creature) = self.shared.nav.take_blocker(&s.plugin, s.id) {
                        v = v.with("creature", creature);
                    }
                    Event::new("action.failed", v)
                }
            };
            events.push((Target::One(i), e));
        }
        for (_, e) in &events {
            match e.name.as_str() {
                "session.login" => {
                    if let Some(s) = self.scripts.as_deref_mut() {
                        s.login = true;
                    }
                    self.welcome_lines = 0;
                    if !self.welcome_in_flight {
                        self.welcome_fetch = None;
                    }
                    self.shared.character = e.data.get("character").as_str().map(str::to_owned);
                    self.shared.world = Some(frame.world_name.unwrap_or("unknown").to_owned());
                    self.shared.account = frame.account.map(str::to_owned);
                    self.open_session_scopes();
                    self.load_layout();
                    let name = self.shared.character.clone().unwrap_or_default();
                    self.fights = combat_events::CombatTracker::new();
                    let world = self.shared.world.clone().unwrap_or_default();
                    let mut n = automation::Native::open_in(
                        self.automation_dir.as_deref(),
                        self.suite_dir.as_deref(),
                        &world,
                        &name,
                        self.automation_wall,
                    );
                    n.set_steady_clock(self.automation_steady);
                    n.set_allowed(self.automations_allowed);
                    if let Some(why) = self.automation_login_hold.take() {
                        n.hold_at_login(&why);
                    }
                    // A view with no era plays the end of retail's, as the client does.
                    self.weakness_era = frame.view.era().map_or("eor", |e| e.era.name());
                    n.weakness.set_world(
                        &world,
                        Some(self.weakness_era),
                        self.weakness_url.as_deref(),
                    );
                    n.set_marks(self.automation_marks.clone());
                    self.shared.automation = Some(n);
                    // The meta runner, the host's own package, comes with the first character, and
                    // one that was stopped starts again.
                    if let Some(i) = self.index(automation::metas::RUNNER) {
                        if self.plugins[i].state.status != Status::Running {
                            self.pending.push_back(Pending::Reload(
                                automation::metas::RUNNER.to_owned(),
                                Why::Builtin,
                            ));
                        }
                    } else if !self
                        .pending
                        .iter()
                        .any(|p| matches!(p, Pending::Load(_, Why::Builtin)))
                    {
                        self.pending.push_back(Pending::Load(
                            automation::metas::runner_package(),
                            Why::Builtin,
                        ));
                    }
                }
                "session.logout" => {
                    if let Some(s) = self.scripts.as_deref_mut() {
                        s.logout = true;
                    }
                    if let Some(n) = self.shared.automation.as_mut() {
                        n.flush_learned();
                    }
                    self.shared.automation = None;
                    // A weakness table still on its way is that world's.
                    self.weakness_request -= 1;
                    // What the character left asked for is never carried out by the next.
                    self.release_character(automation::NATIVE);
                    self.route_lines.clear();
                    self.window_words.clear();
                    self.imports.clear();
                    self.automation_marks.clear();
                    self.selected_weakness = None;
                    self.flush();
                    self.close_windows();
                    self.shared.character = None;
                    self.shared.layout.clear();
                    for s in &mut self.plugins {
                        s.state.stores.retain(|k, _| {
                            !k.starts_with("character:") && !k.starts_with("world:")
                        });
                    }
                }
                _ => {}
            }
        }
        // The server's quest flags: the answer to the host's own request kept out of the chat
        // window, read once for every plugin that asked; then the frame's lines.
        if events.iter().any(|(_, e)| e.name == "session.logout") {
            for (plugin, id) in self.shared.quest_flags.clear() {
                self.shared.actions.settle_later(actions::Settled {
                    plugin,
                    id,
                    action: "quests.refresh_flags",
                    result: Err("logged out".into()),
                });
            }
        }
        if self
            .config
            .capabilities
            .contains(&HostCapability::QuestsFlags)
        {
            let heard = self.shared.quest_flags.hear(
                frame.local_time,
                frame.world.scroll.now_unix,
                frame.chat.iter().map(|l| {
                    (
                        l.ty,
                        pyreal_client_contract::chat::interface::add_text_to_scroll_trim(&l.body),
                    )
                }),
            );
            for i in heard.hide {
                if !self.shared.hidden.contains(&i) {
                    self.shared.hidden.push(i);
                }
            }
            for ((plugin, id), value) in heard.settled {
                self.shared.actions.settle_later(actions::Settled {
                    plugin,
                    id,
                    action: "quests.refresh_flags",
                    result: Ok(value),
                });
            }
            if heard.changed {
                let state = self.shared.quest_flags.value().get("state").clone();
                events.push((
                    Target::All,
                    Event::new("quests.flags_changed", Value::map().with("state", state)),
                ));
            }
        }
        // A line the client printed as it carried out an action's request (a spell's "Casting"
        // line), or as it answered one the client ties to it, carries the request's mark: it is
        // that action's.
        for (i, line) in frame.chat.iter().enumerate() {
            self.read_welcome_line(line);
            let action = line.feedback.cause.and_then(actions::marked_action);
            events.push((Target::All, observe::chat_event(i, line, action)));
        }
        for (file, text) in std::mem::take(&mut self.imports) {
            self.import_profile_now(&file, text, frame);
        }
        for words in std::mem::take(&mut self.window_words) {
            self.bot_command("ra", &words, frame);
        }
        let asked = self
            .shared
            .automation
            .as_mut()
            .map(|n| std::mem::take(&mut n.profile_asks))
            .unwrap_or_default();
        for act in asked {
            self.named_file(automation::files::named::Kind::Profile, act, None);
        }
        // The Chat Messages lines kept out of the chat, heard by the meta runner alone, as
        // RynthAi's meta engine hears them.
        let heard = self
            .shared
            .automation
            .as_mut()
            .map(|n| std::mem::take(&mut n.meta_heard))
            .unwrap_or_default();
        if let Some(i) = self.index(automation::metas::RUNNER) {
            for line in heard {
                let line = automation::line_of_for_metas(&line);
                events.push((Target::One(i), observe::chat_event(usize::MAX, &line, None)));
            }
        }
        // The Meta Manager hears the lines the player typed, as RynthAi's chat bar does.
        if let Some(n) = self.shared.automation.as_mut() {
            for line in frame.sent {
                n.meta_schedule_note_sent(line);
            }
        }
        // The scripts' own command is the player's alone: only what they typed is taken here.
        let (lua, mut typed): (Vec<_>, Vec<_>) = frame
            .typed
            .iter()
            .cloned()
            .partition(|c| c.verb == scripts::VERB);
        if let Some(s) = self.scripts.as_deref_mut() {
            s.lines.extend(lua.into_iter().map(|c| c.args));
        }
        // A route's chat lines, as typed: another extension's command runs as one typed would,
        // and anything else goes where a typed line goes (the game's own commands run, the rest
        // is said).
        for line in std::mem::take(&mut self.route_lines) {
            match self.extension_line(&line) {
                // Which plugins run is the player's to say, not a shared route's.
                Some(c) if c.verb == scripts::VERB => self.tell(
                    "A route or timed command attempted to use /lua. Only you can: type it, or use the Lua window.",
                ),
                Some(c) if turns_a_plugin_on(&c) => self.tell(
                    "A route or timed command attempted to enable a plugin. Enable plugins manually with /plugin or in the Plugins window.",
                ),
                Some(c) => typed.push(c),
                None => self.shared.chat_out.push(line),
            }
        }
        for c in typed {
            if c.verb == HOST_VERB {
                self.host_command(&c.words, Some(frame));
                continue;
            }
            if c.verb == SHOP_VERB {
                self.shop_command(c.args.trim(), frame);
                continue;
            }
            if botwords::BOT_VERBS.contains(&c.verb.as_str()) {
                self.bot_command(&c.verb, &c.words, frame);
                continue;
            }
            if let Some(i) = self
                .plugins
                .iter()
                .position(|s| s.state.commands.contains_key(&c.verb))
            {
                if !self.plugins[i].state.active {
                    let id = self.plugins[i].state.manifest.id.to_string();
                    self.tell(&format!(
                        "/{} belongs to {id}, which is not active here",
                        c.verb
                    ));
                    continue;
                }
                self.plugins[i].state.activation_until = self.now + actions::ACTIVATION_SECS;
                events.push((
                    Target::One(i),
                    Event::new(
                        "command",
                        Value::map()
                            .with("name", c.verb.as_str())
                            .with("args", c.args.as_str())
                            .with(
                                "words",
                                Value::List(
                                    c.words.iter().map(|w| Value::from(w.as_str())).collect(),
                                ),
                            ),
                    ),
                ));
            }
        }
        self.shared.service_index = self
            .plugins
            .iter()
            .filter(|s| s.state.status == Status::Running && s.state.active)
            .flat_map(|s| {
                let id = s.state.manifest.id.to_string();
                s.state
                    .services
                    .iter()
                    .map(move |(n, a)| (id.clone(), n.clone(), a.clone()))
            })
            .collect();
        events.extend(self.service_events());
        events.extend(self.status_events());
        // The command lines the player ran with a key: a plugin's hotkey, or a key the player gave
        // one of its commands.
        let keys = self.hotkeys();
        let mut lines: Vec<(String, String, &str)> = Vec::new();
        for (plugin, node) in std::mem::take(&mut self.hotkeys_pressed) {
            if let Some(h) = keys.iter().find(|h| h.plugin == plugin && h.node == node) {
                lines.push((plugin, h.command.clone(), "hotkey"));
            }
        }
        for (plugin, line) in self.shared.bindings.take_pressed() {
            lines.push((plugin, line, "key"));
        }
        for (plugin, line, what) in lines {
            let line = line.trim().trim_start_matches(['/', '@']);
            let (verb, args) = match line.find([' ', '\t']) {
                Some(i) => (&line[..i], line[i..].trim()),
                None => (line, ""),
            };
            let verb = verb.to_ascii_lowercase();
            let Some(i) = self.index(&plugin) else {
                continue;
            };
            if !self.plugins[i].state.commands.contains_key(&verb) {
                self.shared.note(Note::Unclaimed {
                    plugin: plugin.clone(),
                    by: what,
                    verb: verb.clone(),
                });
                self.tell(&format!(
                    "{plugin}'s {what} runs /{verb}, which it has not claimed"
                ));
                continue;
            }
            self.plugins[i].state.activation_until = self.now + actions::ACTIVATION_SECS;
            let words = pyreal_client_model::cmd::interp::find_all_words(args);
            events.push((
                Target::One(i),
                Event::new(
                    "command",
                    Value::map()
                        .with("name", verb.as_str())
                        .with("args", args)
                        .with(
                            "words",
                            Value::List(words.iter().map(|w| Value::from(w.as_str())).collect()),
                        ),
                ),
            ));
        }
        for (plugin, verb) in std::mem::take(&mut self.commands_run) {
            let Some(i) = self.index(&plugin) else {
                continue;
            };
            if !self.plugins[i].state.commands.contains_key(&verb) {
                continue;
            }
            self.plugins[i].state.activation_until = self.now + actions::ACTIVATION_SECS;
            events.push((
                Target::One(i),
                Event::new(
                    "command",
                    Value::map()
                        .with("name", verb.as_str())
                        .with("args", "")
                        .with("words", Value::List(Vec::new())),
                ),
            ));
        }
        if std::mem::take(&mut self.policy_changed) {
            events.push((Target::All, self.policy_event()));
        }
        for (plugin, e) in std::mem::take(&mut self.lease_events) {
            if let Some(i) = self.index(&plugin) {
                events.push((Target::One(i), e));
            }
        }
        events.extend(self.peer_events());
        while let Some((id, e)) = self.ui_inbox.pop_front() {
            match id {
                Some(id) => {
                    if let Some(i) = self.index(&id) {
                        // A click or a change on the plugin's own window is a gesture; the
                        // pointer passing over it, or the focus coming and going, is not.
                        if is_gesture(&e) {
                            self.plugins[i].state.activation_until =
                                self.now + actions::ACTIVATION_SECS;
                        }
                        events.push((Target::One(i), e));
                    }
                }
                // A press on the game's map reaches every plugin listening, and is no gesture.
                None => events.push((Target::All, e)),
            }
        }
        while let Some((id, e)) = self.told.pop_front() {
            if let Some(i) = self.index(&id) {
                events.push((Target::One(i), e));
            }
        }
        events.extend(self.due_timers(frame.local_time));
        // Last, what the frame's messages do not say, for a plugin that keeps its own copy of the
        // game.
        if self
            .plugins
            .iter()
            .any(|s| s.state.subscriptions.contains(observe::FRAME_FACTS))
        {
            let mut facts = observe::frame_facts(frame, &self.config.facts);
            if self.config.facts.contains(&observe::DRAG_FACT) {
                facts = facts.with(
                    observe::DRAG_FACT,
                    self.shared.dragging.map(|o| Value::map().with("object", o)),
                );
            }
            events.push((Target::All, Event::new(observe::FRAME_FACTS, facts)));
        }

        // What waited from earlier frames first, then this frame's.
        let began = std::time::Instant::now();
        self.drain_backlogs(frame);
        for (target, e) in &events {
            self.dispatch(*target, e, frame);
        }
        self.carry_on_long_work(frame);
        self.step_scripts(frame);
        self.tell_scripts(frame);
        perf_parts::add(Part::Plugins, began);
        let attacking = {
            let c = &frame.world.combat;
            c.repeat_attacking
                || c.attack_in_progress
                || c.attack_server_response_pending
                || c.build_in_progress
        };
        let released_attack =
            std::mem::take(&mut self.shared.abort_attack_if_attacking) && attacking;
        // An attack whose target stopped being selected: its swing must not land elsewhere.
        let misdirected = self.shared.actions.take_abort_swing();
        if std::mem::take(&mut self.shared.abort_attack) || released_attack || misdirected {
            frame.request(pyreal_client_contract::UiRequest::CombatAbortAttack);
        }
        // The world's own weakness table, fetched at login and again while playing; and the
        // selected creature's row for its tooltip.
        if let Some(n) = self.shared.automation.as_mut() {
            if let Some(req) = n.weakness.due(frame.local_time) {
                self.weakness_request -= 1;
                self.net.start(self.weakness_request, req);
            }
            self.selected_weakness = frame
                .world
                .selected
                .filter(|id| {
                    frame.world.weenie(*id).is_some_and(|w| {
                        w.pwd.obj_type & pyreal_rules::weenie::item_type::CREATURE != 0
                            && w.pwd.bitfield & pyreal_rules::weenie::bitfield::PLAYER == 0
                    })
                })
                .and_then(|id| {
                    n.weakness
                        .words_for_object(frame.world, id)
                        .map(|w| (id.0, w))
                });
        }
        // The automation engine's tick: its actions join the queue before it starts this frame.
        let began = std::time::Instant::now();
        let sh = &mut self.shared;
        if let Some(n) = sh.automation.as_mut() {
            if context_of(frame) == Context::World {
                n.read_landblocks(self.game_data.as_ref());
                n.step(
                    frame,
                    &self.config.policy,
                    &self.config.policy_origin,
                    &mut sh.actions,
                    &mut sh.nav,
                    &mut sh.printed,
                    &mut sh.chat_out,
                    &mut sh.hidden,
                );
                for m in n.take_peers_out() {
                    self.peers.send(&m);
                }
                self.route_lines.extend(n.take_route_lines());
            }
        }
        perf_parts::add(Part::RynthSuite, began);
        self.lease_news();
        let standing_first = self.shared.nav.take_standing_first();
        if !standing_first {
            self.shared.actions.start(frame);
        }
        self.shared.actions.expire_questions(frame);
        if let Some(s) = self.shared.nav.step(frame) {
            self.shared.actions.settle_later(s);
        }
        for s in self.shared.nav.take_ended() {
            self.shared.actions.settle_later(s);
        }
        self.shared.nav.flush_travel(frame);
        let said = if standing_first {
            // A typed command (a recall, say) waits with the actions.
            Vec::new()
        } else {
            std::mem::take(&mut self.shared.chat_out)
        };
        for text in said {
            // The Meta Manager hears every line sent, as RynthAi's chat bar does.
            if let Some(n) = self.shared.automation.as_mut() {
                n.meta_schedule_note_sent(&text);
            }
            // Sent on the player's behalf: the client never takes it for a line they typed.
            frame.request(pyreal_client_contract::UiRequest::ChatLineOnBehalf { text, window: 0 });
        }
        for (target, text) in std::mem::take(&mut self.shared.tells_out) {
            frame.request(pyreal_client_contract::UiRequest::Tell { target, text });
        }
        for r in self.shared.session.take_requests() {
            frame.session_request(r);
        }
        if let Some(notice) = self.shared.session.take_notice() {
            frame.logout_notice(notice);
        }
        for m in std::mem::take(&mut self.shared.peers_out) {
            self.peers.send(&m);
        }
        for (key, down) in std::mem::take(&mut self.shared.camera_out) {
            frame.camera(key, down);
        }
        let floor = self.shared.light_floor.as_ref().map_or(0, |(_, f)| *f);
        frame.light_floor(WorldLight::floored(floor, self.shared.own_light).ambient);
        for sound in std::mem::take(&mut self.shared.sounds_out) {
            frame.play_sound(sound);
        }
        for (id, r) in std::mem::take(&mut self.shared.net_out) {
            self.net.start(id, r);
        }
        self.resolve_overlays(frame);

        if self
            .last_flush
            .is_none_or(|t| frame.local_time - t >= FLUSH_INTERVAL)
        {
            if self.last_flush.is_some() {
                self.flush();
            }
            self.last_flush = Some(frame.local_time);
        }

        for i in std::mem::take(&mut self.shared.hidden) {
            frame.hide_chat(i);
        }
        for line in std::mem::take(&mut self.shared.printed) {
            frame.print_chat(line);
        }
        self.refresh_panel();
        self.refresh_toasts();
        let asked = std::mem::take(&mut self.shared.import_requests);
        let before = self.import.queue.len();
        let turned = self.import.take(asked, self.now);
        for (r, why) in turned {
            self.shared.actions.settle_later(actions::Settled {
                plugin: r.plugin,
                id: r.id,
                action: "files.import",
                result: Err(why),
            });
        }
        if self.import.release_held(self.now) || self.import.queue.len() != before {
            self.put_import();
        }
        for (plugin, id, action, result) in self.shared.bindings.take_answers() {
            self.shared.actions.settle_later(actions::Settled {
                plugin,
                id,
                action,
                result,
            });
        }
        if std::mem::take(&mut self.shared.bindings.dirty) {
            let kept = self.shared.bindings.write();
            self.storage.save(HOST_ID, bindings::SCOPE, &kept);
        }
        if self.shared.verbs_changed || !self.claimed_once {
            self.shared.verbs_changed = false;
            self.claimed_once = true;
            let mut verbs: Vec<String> = self.shared.verbs.keys().cloned().collect();
            verbs.push(HOST_VERB.to_owned());
            verbs.push(SHOP_VERB.to_owned());
            if self.scripts.is_some() {
                verbs.push(scripts::VERB.to_owned());
            }
            for v in botwords::BOT_VERBS {
                if !verbs.iter().any(|x| x == v) {
                    verbs.push(v.to_owned());
                }
            }
            frame.claim_verbs(verbs);
        }
    }

    /// Note when each appraisal arrived (a plugin reads it as `obj.appraised_at`).
    fn note_appraisals(&mut self, frame: &HookFrame<'_>) {
        let a = &frame.world.appraisal;
        if a.delivered == self.shared.appraisals_seen {
            return;
        }
        self.shared.appraisals_seen = a.delivered;
        for id in frame.world.tables.weenies.keys() {
            let d = a.delivery(id);
            if d != 0 && self.shared.appraised_at.get(&id.0).map(|x| x.0) != Some(d) {
                self.shared.appraised_at.insert(id.0, (d, self.now));
            }
        }
    }

    /// Whether a plugin is running and active: the client then keeps ticking at the tick's pace
    /// where its window's limit draws fewer frames.
    #[must_use]
    pub fn wants_ticks(&self) -> bool {
        self.plugins
            .iter()
            .any(|s| s.state.status == Status::Running && s.state.active)
    }

    /// Whether the frame's messages are wanted: a running, active plugin listens to the
    /// message stream or to the fights' events, or Auto-Combat or Auto-Loot is on, which read
    /// the fights' events.
    #[must_use]
    pub fn wants_messages(&self) -> bool {
        let fights = self.shared.automation.as_ref().is_some_and(|n| {
            n.engine.is_on(BotFeature::Combat) || n.engine.is_on(BotFeature::Loot)
        }) || self.plugins.iter().any(|s| {
            s.state.status == Status::Running
                && s.state.active
                && s.state
                    .subscriptions
                    .iter()
                    .any(|e| e.starts_with("combat."))
        });
        fights || self.scripts_hear_trades() || self.listens_to_messages()
    }

    /// Whether a running, active plugin listens to the message stream.
    fn listens_to_messages(&self) -> bool {
        self.config.capabilities.contains(&HostCapability::Messages)
            && self.plugins.iter().any(|s| {
                s.state.status == Status::Running
                    && s.state.active
                    && s.state
                        .subscriptions
                        .iter()
                        .any(|e| e.starts_with(messages::PREFIX))
            })
    }

    /// This frame's messages as events: each as its bytes (`messages.raw.received` or
    /// `messages.raw.sent`), where a plugin listens to them, then under its own name and again as
    /// `messages.any`, where a plugin listens to those.
    fn message_events(&self, frame: &HookFrame<'_>) -> Vec<(Target, Event)> {
        if frame.messages.is_empty() || !self.listens_to_messages() {
            return Vec::new();
        }
        let listens = |raw: bool| {
            self.plugins.iter().any(|s| {
                s.state.subscriptions.iter().any(|e| {
                    e.starts_with(messages::PREFIX) && e.starts_with(messages::RAW_PREFIX) == raw
                })
            })
        };
        let (raw, decoded) = (listens(true), listens(false));
        let mut out = Vec::new();
        for m in frame.messages {
            if raw {
                let name = match m.dir {
                    pyreal_protocol::codecs::Dir::S2c => messages::RAW_RECEIVED,
                    pyreal_protocol::codecs::Dir::C2s => messages::RAW_SENT,
                };
                out.push((Target::All, Event::new(name, Value::Bytes(m.blob.clone()))));
            }
            if !decoded {
                continue;
            }
            if let Some(e) = messages::event_of(m) {
                // A plugin that named the message by its type hears it by that name as well.
                let mtype = e.data.get("opcode").as_i64();
                let mut by_type = Vec::new();
                for (i, s) in self.plugins.iter().enumerate() {
                    for sub in &s.state.subscriptions {
                        if *sub != e.name
                            && mtype.is_some()
                            && messages::hex_type(sub).map(i64::from) == mtype
                        {
                            by_type.push((Target::One(i), Event::new(sub, e.data.clone())));
                        }
                    }
                }
                let any = Event::new(messages::ANY, e.data.clone());
                out.push((Target::All, e));
                out.extend(by_type);
                out.push((Target::All, any));
            }
        }
        out
    }

    /// The service calls made last frame, each to its provider as a `service.call` event (or
    /// failed at once when there is no such service it may call); and the calls unanswered past
    /// their time, failed as `timeout`.
    fn service_events(&mut self) -> Vec<(Target, Event)> {
        let now = self.now;
        let late: Vec<i64> = self
            .shared
            .service_pending
            .iter()
            .filter(|(_, p)| p.deadline <= now)
            .map(|(id, _)| *id)
            .collect();
        for id in late {
            if let Some(p) = self.shared.service_pending.remove(&id) {
                self.shared.actions.settle_later(actions::Settled {
                    plugin: p.caller,
                    id,
                    action: "services.call",
                    result: Err("timeout".to_owned()),
                });
            }
        }
        let mut out = Vec::new();
        for c in std::mem::take(&mut self.shared.service_calls) {
            let provider = self.index(&c.provider).filter(|&i| {
                let st = &self.plugins[i].state;
                st.status == Status::Running && st.active
            });
            let allowed = provider
                .and_then(|i| self.plugins[i].state.services.get(&c.service))
                .map(|allow| allow.as_ref().is_none_or(|a| a.contains(&c.caller)));
            let refusal = match (provider, allowed) {
                (None, _) => Some("no_plugin"),
                (_, None) => Some("no_service"),
                (_, Some(false)) => Some("not_allowed"),
                _ => None,
            };
            if let Some(why) = refusal {
                self.shared.actions.settle_later(actions::Settled {
                    plugin: c.caller,
                    id: c.id,
                    action: "services.call",
                    result: Err(why.to_owned()),
                });
                continue;
            }
            let i = provider.expect("checked above");
            self.shared.service_pending.insert(
                c.id,
                services::Pending {
                    caller: c.caller.clone(),
                    provider: c.provider.clone(),
                    deadline: now + services::REPLY_SECS,
                },
            );
            out.push((
                Target::One(i),
                Event::new(
                    "service.call",
                    Value::map()
                        .with("id", c.id)
                        .with("from", c.caller.as_str())
                        .with("service", c.service.as_str())
                        .with("args", c.args)
                        .with("gesture", c.gesture),
                ),
            ));
        }
        out
    }

    /// The status board's changes due this frame, each to the running plugins that subscribe to
    /// its publisher.
    fn status_events(&mut self) -> Vec<(Target, Event)> {
        let mut out = Vec::new();
        for (plugin, key, value) in self.shared.status.take_due() {
            let data = Value::map()
                .with("plugin", plugin.as_str())
                .with("key", key.as_str())
                .with("value", value);
            for (i, s) in self.plugins.iter().enumerate() {
                let st = &s.state;
                let id = st.manifest.id.as_str();
                if st.status == Status::Running && self.shared.status.subscribes(id, &plugin) {
                    out.push((
                        Target::One(i),
                        Event::new(status::STATUS_CHANGED, data.clone()),
                    ));
                }
            }
        }
        out
    }

    /// Take down toasts whose time is up, and build the toasts' window again when they changed: a
    /// HUD at the top of the screen, a line a toast, each with its plugin's name.
    fn refresh_toasts(&mut self) {
        let now = self.now;
        // Where no plugin window is drawn, each toast is a line in the chat, once.
        let new: Vec<String> = self
            .shared
            .toasts
            .iter()
            .filter(|t| !self.toasts_told.contains(t))
            .map(|(name, text, _)| format!("{name}: {text}"))
            .collect();
        self.toasts_told.clone_from(&self.shared.toasts);
        if !self.windows_shown {
            for line in new {
                self.tell(&line);
            }
        }
        let before = self.shared.toasts.len();
        self.shared.toasts.retain(|t| t.2 > now);
        let changed =
            std::mem::take(&mut self.shared.toasts_changed) || self.shared.toasts.len() != before;
        if !changed {
            return;
        }
        if self.shared.toasts.is_empty() {
            self.toasts = None;
            return;
        }
        let node = |kind: &str| Value::map().with("kind", kind);
        let lines: Vec<Value> = self
            .shared
            .toasts
            .iter()
            .map(|(name, text, _)| node("label").with("text", format!("{name}: {text}")))
            .collect();
        let v = node("hud")
            .with("id", TOASTS)
            .with("anchor", "top")
            .with("children", lines);
        let Ok(tree) = pyreal_plugin_api::UiNode::window_from_value(&v) else {
            return;
        };
        let revision = self.toasts.as_ref().map_or(1, |w| w.revision + 1);
        self.toasts = Some(Window {
            tree,
            open: true,
            revision,
            size: None,
            by_player: false,
            minimized: false,
        });
    }

    /// The policy in force, as plugins hear it.
    fn policy_event(&self) -> Event {
        let p = &self.config.policy;
        let mut rules = Value::map();
        for d in AutoDomain::ALL {
            rules = rules.with(d.name(), p.rule(d).name());
        }
        Event::new(
            "session.world_policy",
            Value::map()
                .with("published", p.published)
                .with("rules", rules.with("session", p.session.name())),
        )
    }

    /// The leases the automation engine ended without their plugin letting go, each told to its
    /// plugin as `automation.lease_lost`; a plugin holding one when the run was paused or stopped
    /// has its actions and movement stopped.
    fn lease_news(&mut self) {
        let Some(n) = self.shared.automation.as_mut() else {
            return;
        };
        let stops = n.engine.take_lease_stops();
        let news = n.engine.take_lease_news();
        for id in stops {
            self.stop_character(&id);
        }
        for news in news {
            self.lease_events.push((
                news.plugin.clone(),
                Event::new(
                    "automation.lease_lost",
                    Value::map()
                        .with("activity", news.feature.key())
                        .with("reason", news.why.as_str()),
                ),
            ));
        }
    }

    /// Messages from the other clients, each to the running plugins of the id that sent it which
    /// may talk to peers, within the world's cap on how many clients a plugin coordinates.
    fn peer_events(&mut self) -> Vec<(Target, Event)> {
        let cap = self.config.policy.peers_local;
        let now = self.now;
        let mut out = Vec::new();
        self.clients.forget_gone(now);
        for m in self.peers.receive() {
            if self.clients.hear(&m, now) {
                continue;
            }
            if m.plugin == automation::NATIVE {
                if let Some(n) = self.shared.automation.as_mut() {
                    n.hear(&m, now, cap);
                }
                continue;
            }
            let Some(i) = self.index(&m.plugin) else {
                continue;
            };
            let st = &mut self.plugins[i].state;
            if st.status != Status::Running {
                continue;
            }
            // A client counts against the cap as the transport tells it apart, not by the name it
            // gives, and stops counting once it has been silent a while.
            st.peers_heard
                .retain(|_, at| now - *at < peers::PEER_QUIET_SECS);
            if !st.peers_heard.contains_key(&m.client)
                && cap.is_some_and(|c| st.peers_heard.len() >= c as usize)
            {
                continue;
            }
            st.peers_heard.insert(m.client.clone(), now);
            let data = Value::from_json(&m.data).unwrap_or_default();
            out.push((
                Target::One(i),
                Event::new(
                    "peers.message",
                    Value::map()
                        .with("from", m.from.as_str())
                        .with("channel", m.channel.as_str())
                        .with("data", data),
                ),
            ));
        }
        out
    }

    /// The HTTPS requests that ended, as settlements for the plugins that made them.
    fn net_answers(&mut self) -> Vec<actions::Settled> {
        let mut out = Vec::new();
        for (id, result) in self.net.poll() {
            if id <= WEAKNESS_REQUESTS {
                if id == self.weakness_request {
                    if let Some(n) = self.shared.automation.as_mut() {
                        n.weakness.came(result);
                    }
                }
                continue;
            }
            if id < 0 {
                self.welcome_policy_came(id, result);
                continue;
            }
            let Some((plugin, image)) = self.shared.net_pending.remove(&id) else {
                continue;
            };
            let Some(i) = self.index(&plugin) else {
                continue;
            };
            let st = &mut self.plugins[i].state;
            st.net_in_flight = st.net_in_flight.saturating_sub(1);
            let result = match result {
                Err(e) => Err(e),
                Ok(r) if r.body.len() > net::MAX_BODY => {
                    Err(format!("the answer is over {} bytes", net::MAX_BODY))
                }
                Ok(r) if image => {
                    if r.body.starts_with(b"\x89PNG\r\n\x1a\n") {
                        self.shared.next_image += 1;
                        let name = format!("net:{}", self.shared.next_image);
                        // Looked at once as it arrives: kept within its bounds, hashed now.
                        match st.pictures.take(&name, &r.body) {
                            Ok(()) => {
                                st.images.insert(name.clone(), r.body);
                                Ok(Value::from(name))
                            }
                            Err(why) => Err(why),
                        }
                    } else {
                        Err("the answer is not a PNG image".to_owned())
                    }
                }
                Ok(r) => Ok(Value::map()
                    .with("status", i64::from(r.status))
                    .with("type", r.content_type)
                    .with("body", String::from_utf8_lossy(&r.body).into_owned())),
            };
            out.push(actions::Settled {
                plugin,
                id,
                action: "net.fetch",
                result,
            });
        }
        out
    }

    /// Drop markers whose time is up, then resolve every marker against this frame's places.
    fn resolve_overlays(&mut self, frame: &HookFrame<'_>) {
        let now = self.now;
        for s in &mut self.plugins {
            s.state
                .markers
                .retain(|_, m| m.until.is_none_or(|u| u > now));
        }
        self.overlays = Overlays::resolve(
            frame.places,
            frame.world.player,
            self.plugins
                .iter()
                .filter(|s| s.state.status == Status::Running && s.state.active)
                .map(|s| (s.state.manifest.id.as_str(), &s.state.markers)),
        );
        self.overlays.walk = self.shared.nav.own_walk().and_then(|w| match w {
            nav::OwnWalk::Straight(to) => Some(overlay::Walk::Straight(to)),
            nav::OwnWalk::Journey(travel) => {
                let trip = frame.travel.trip.as_ref().filter(|t| t.id == travel)?;
                Some(overlay::Walk::Round {
                    way: trip.way.clone(),
                    goal: trip.goal,
                })
            }
        });
        self.batches = self
            .plugins
            .iter()
            .filter(|s| s.state.status == Status::Running && s.state.active)
            .filter_map(|s| {
                Some((
                    s.state.manifest.id.as_str().to_owned(),
                    s.state.batch.clone()?,
                ))
            })
            .collect();
        // The nametags layers, one tag per object of the kinds each names within its range, the
        // nearest first and no more than its limit.
        let me = frame.places.player();
        for s in &self.plugins {
            if s.state.status != Status::Running || !s.state.active {
                continue;
            }
            for (&id, m) in &s.state.markers {
                let Some(n) = m.nametags else { continue };
                let mut tags: Vec<(f64, overlay::OverlayView)> = Vec::new();
                for (oid, w) in frame.world.tables.weenies.iter() {
                    if Some(oid) == frame.world.player {
                        continue;
                    }
                    let (class, _) = crate::reads::class_of(w);
                    let wanted = match class {
                        24 => n.players,
                        5 => n.monsters,
                        37 | 25 => n.npcs,
                        14 => n.portals,
                        _ => false,
                    };
                    if !wanted {
                        continue;
                    }
                    let Some(at) = frame.places.object(oid) else {
                        continue;
                    };
                    let Some(distance) = me.map(|p| places::distance(&p, &at)) else {
                        continue;
                    };
                    if distance > n.within {
                        continue;
                    }
                    let mut label = w.pwd.name.clone();
                    if n.health {
                        if let Some(f) = reads::health_now(frame.world, frame.view, oid)
                            .get("fraction")
                            .as_f64()
                        {
                            label = format!("{label} {:.0}%", f * 100.0);
                        }
                    }
                    let mut at = at;
                    at.frame.origin.z += 2.2;
                    tags.push((
                        distance,
                        overlay::OverlayView {
                            plugin: s.state.manifest.id.to_string(),
                            id,
                            kind: overlay::Kind::Nametag,
                            label,
                            color: m.color,
                            icon: None,
                            object: Some(oid),
                            at: Some(at),
                            points: Vec::new(),
                            line: false,
                            shape: None,
                            path: Vec::new(),
                            width: 1,
                            on_top: m.on_top,
                            reach: Some(n.within),
                            style: None,
                            along: 0.0,
                        },
                    ));
                }
                tags.sort_by(|a, b| a.0.total_cmp(&b.0));
                self.overlays
                    .markers
                    .extend(tags.into_iter().take(n.limit).map(|(_, v)| v));
            }
        }
        self.journey_overlays(frame);
        self.journey_trail(frame);
        self.fade_paths(frame.local_time);
    }

    /// The way a shown journey goes next, drawn in the world (with `overlay.world`): the way
    /// still to walk from where the character stands, through each walk to where the route next
    /// leaves the ground, at most [`trail::TRAIL_LENGTH`] metres, as places [`trail::TRAIL_STEP`]
    /// metres apart; and, once the journey's end is within [`trail::GOAL_SIGHT`] metres, its place.
    /// A trail along a new way (a new plan, a new journey) comes in over [`trail::CROSS_FADE`]
    /// seconds while the one it replaces goes out, as does a trail whose journey ends: how strongly
    /// each is drawn is the top byte of its colour, none there meaning fully.
    fn journey_trail(&mut self, frame: &HookFrame<'_>) {
        /// The colour a journey is drawn in.
        const JOURNEY: u32 = 0x40_C0_FF;
        let now = frame.local_time;
        self.overlays.time = now;
        // The trail this frame, where there is one: the trip, the way, the line, the goal.
        let current = self
            .journey_way(frame)
            .map(|(plugin, trip, way, here, goal)| {
                (
                    plugin,
                    trip,
                    trail::resampled(&trail::ahead(&here, &way)),
                    way,
                    here,
                    goal,
                )
            });
        // A trail along the way drawn last, walked on, carries on; anything else is new, and the
        // one drawn last goes out.
        // A plugin that draws its own path for its journey draws the way itself: the host's
        // trail goes out, and only the journey's end is marked.
        let own_path = current.as_ref().is_some_and(|(plugin, ..)| {
            self.plugins.iter().any(|s| {
                s.state.manifest.id.as_str() == plugin
                    && s.state.markers.values().any(|m| m.style.is_some())
            })
        });
        let last = self.trail_drawn.take();
        let last_drawn = last.clone();
        let (since, goes) = trail::carried(
            last.as_ref(),
            current
                .as_ref()
                .filter(|_| !own_path)
                .map(|(_, trip, _, way, ..)| (*trip, way.as_slice())),
            now,
        );
        if let (true, Some(d)) = (goes, last) {
            self.trail_going = Some((d.line, now, d.along));
        }
        let strength = |s: f64| -> u32 {
            if s >= 1.0 {
                JOURNEY
            } else {
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // 1 to 254
                let a = (s.clamp(0.0, 1.0) * 255.0).round().clamp(1.0, 254.0) as u32;
                a << 24 | JOURNEY
            }
        };
        let view = |plugin: &str,
                    id: i64,
                    shape: overlay::ShapeKind,
                    path: Vec<pyreal_primitives::Position>,
                    color: u32,
                    along: f32| {
            overlay::OverlayView {
                plugin: plugin.to_owned(),
                id,
                kind: overlay::Kind::Shape,
                label: String::new(),
                color,
                icon: None,
                object: None,
                at: path.first().copied(),
                points: Vec::new(),
                line: false,
                shape: Some(shape),
                path,
                width: 2,
                on_top: false,
                reach: None,
                style: None,
                along,
            }
        };
        let mut out = Vec::new();
        if let Some((plugin, trip, line, way, here, goal)) = current {
            // Where the line starts along the way, from a place that stays put as the corners
            // behind drop from its front: the pattern drawn along it stays on the ground.
            let origin = trail::origin_after(last_drawn.as_ref(), trip, &way);
            let along = origin + trail::path_along(&here, &way);
            if line.len() > 1 && !own_path {
                out.push(view(
                    &plugin,
                    -100,
                    overlay::ShapeKind::Trail,
                    line.clone(),
                    strength((now - since) / trail::CROSS_FADE),
                    along,
                ));
            }
            if let Some((going, from, going_along)) = &self.trail_going {
                let left = 1.0 - (now - from) / trail::CROSS_FADE;
                if left > 0.0 && going.len() > 1 {
                    out.push(view(
                        &plugin,
                        -102,
                        overlay::ShapeKind::Trail,
                        going.clone(),
                        strength(left),
                        *going_along,
                    ));
                }
            }
            if pyreal_navigation::global_distance(&goal, &here) <= trail::GOAL_SIGHT {
                out.push(view(
                    &plugin,
                    -101,
                    overlay::ShapeKind::Goal,
                    vec![goal],
                    JOURNEY,
                    0.0,
                ));
            }
            if !own_path {
                self.trail_drawn = Some(trail::Drawn {
                    trip,
                    way,
                    line,
                    since,
                    origin,
                    along,
                });
            }
        } else if let Some((going, from, going_along)) = &self.trail_going {
            // The journey is over, or no longer shown: its trail goes out where it was.
            let left = 1.0 - (now - from) / trail::CROSS_FADE;
            if let (true, Some((plugin, _))) = (
                left > 0.0 && going.len() > 1,
                self.shared.nav.shown_journey(),
            ) {
                out.push(view(
                    plugin,
                    -102,
                    overlay::ShapeKind::Trail,
                    going.clone(),
                    strength(left),
                    *going_along,
                ));
            }
        }
        if self
            .trail_going
            .as_ref()
            .is_some_and(|(_, from, _)| now - from >= trail::CROSS_FADE)
        {
            self.trail_going = None;
        }
        self.overlays.markers.extend(out);
    }

    /// The plugins' paths come in and go out over [`trail::CROSS_FADE`] seconds: one new this
    /// frame (a plugin drawing the way again after its route changed) comes in, and one removed
    /// goes out where it was last drawn, so a plugin that replaces a path has the two cross-fade.
    /// How strongly each is drawn is the top byte of its colour, none there meaning fully.
    fn fade_paths(&mut self, now: f64) {
        let fraction = |s: f64| -> u32 {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // 1 to 254
            let a = (s.clamp(0.0, 1.0) * 255.0).round().clamp(1.0, 254.0) as u32;
            a << 24
        };
        let same = |a: &overlay::OverlayView, b: &overlay::OverlayView| {
            a.plugin == b.plugin && a.id == b.id
        };
        let mut drawn = Vec::new();
        for v in self
            .overlays
            .markers
            .iter_mut()
            .filter(|v| v.style.is_some())
        {
            let since = self
                .paths_drawn
                .iter()
                .find(|(d, _)| same(d, v))
                .map_or(now, |(_, since)| *since);
            drawn.push((v.clone(), since));
            let s = (now - since) / trail::CROSS_FADE;
            if s < 1.0 {
                v.color = fraction(s) | (v.color & 0x00FF_FFFF);
            }
        }
        for (gone, _) in std::mem::take(&mut self.paths_drawn) {
            if !drawn.iter().any(|(d, _)| same(d, &gone)) {
                self.paths_going.push((gone, now));
            }
        }
        self.paths_drawn = drawn;
        self.paths_going
            .retain(|(_, from)| now - from < trail::CROSS_FADE);
        for (v, from) in &self.paths_going {
            let mut v = v.clone();
            v.color = fraction(1.0 - (now - from) / trail::CROSS_FADE) | (v.color & 0x00FF_FFFF);
            self.overlays.markers.push(v);
        }
    }

    /// The shown journey's way this frame, where the host draws it: its plugin, its trip, the way
    /// still to walk, where the character stands and the journey's end. `None` without
    /// `overlay.world`, without a shown journey of a running plugin, or where the character is not
    /// known.
    fn journey_way(
        &self,
        frame: &HookFrame<'_>,
    ) -> Option<(
        String,
        u64,
        Vec<pyreal_primitives::Position>,
        pyreal_primitives::Position,
        pyreal_primitives::Position,
    )> {
        if !self
            .config
            .capabilities
            .contains(&overlay::Kind::World.capability())
        {
            return None;
        }
        let (plugin, travel) = self.shared.nav.shown_journey()?;
        let trip = frame.travel.trip.as_ref().filter(|t| t.id == travel)?;
        if !self.plugins.iter().any(|s| {
            s.state.manifest.id.as_str() == plugin
                && s.state.status == Status::Running
                && s.state.active
        }) {
            return None;
        }
        let here = frame.places.player()?;
        Some((
            plugin.to_owned(),
            trip.id,
            trip.way.clone(),
            here,
            trip.goal,
        ))
    }

    /// The journey a plugin shows, drawn as its markers: an arrow to where the leg being carried
    /// out goes, the way still to go on the map, and each portal and recall ahead as a point on
    /// the map and a blip on the radar with the portal's or the spell's icon.
    fn journey_overlays(&mut self, frame: &HookFrame<'_>) {
        use pyreal_client_runtime::travel::TravelLeg;
        /// The colour a journey is drawn in.
        const JOURNEY: u32 = 0x40_C0_FF;
        let Some((plugin, travel)) = self.shared.nav.shown_journey() else {
            return;
        };
        let Some(trip) = frame.travel.trip.as_ref().filter(|t| t.id == travel) else {
            return;
        };
        let Some(slot) = self.plugins.iter().find(|s| {
            s.state.manifest.id.as_str() == plugin
                && s.state.status == Status::Running
                && s.state.active
        }) else {
            return;
        };
        let plugin = slot.state.manifest.id.to_string();
        let can = |k: overlay::Kind| self.config.capabilities.contains(&k.capability());
        let view = |id: i64,
                    kind: overlay::Kind,
                    label: String,
                    at: Option<pyreal_primitives::Position>| {
            overlay::OverlayView {
                plugin: plugin.clone(),
                id,
                kind,
                label,
                color: JOURNEY,
                icon: None,
                object: None,
                at,
                points: Vec::new(),
                line: false,
                shape: None,
                path: Vec::new(),
                width: 2,
                on_top: false,
                reach: None,
                style: None,
                along: 0.0,
            }
        };
        let label = |leg: &TravelLeg| match leg {
            TravelLeg::Walk { .. } => String::from("Walk"),
            TravelLeg::Door { .. } => String::from("Door"),
            TravelLeg::Portal { name, .. } => format!("Portal: {name}"),
            TravelLeg::Recall { name, .. } => format!("Recall: {name}"),
            TravelLeg::HandBack { name, .. } => format!("Hand back: {name}"),
            TravelLeg::Drop { height, .. } => format!("Drop: {height:.0} m"),
        };
        let mut out = Vec::new();
        if can(overlay::Kind::Arrow) {
            if let Some(target) = trip.target {
                let current = trip.legs.get(trip.leg).map_or_else(String::new, label);
                out.push(view(-1, overlay::Kind::Arrow, current, Some(target)));
            }
        }
        if can(overlay::Kind::Map) && !trip.route.is_empty() {
            let mut line = view(-2, overlay::Kind::Map, String::from("Journey"), None);
            line.points = frame
                .places
                .player()
                .into_iter()
                .chain(trip.route.iter().copied())
                .collect();
            line.line = true;
            out.push(line);
        }
        let mut next_id = -3;
        for leg in trip.legs.iter().skip(trip.leg) {
            let (at, icon) = match leg {
                TravelLeg::Portal { from, wcid, .. } => (
                    *from,
                    wcid.and_then(|w| {
                        frame
                            .world
                            .tables
                            .weenies
                            .iter()
                            .find(|(_, x)| x.pwd.wcid == w)
                            .map(|(_, x)| x.pwd.icon_id)
                    }),
                ),
                TravelLeg::Recall { to, recall, .. } => (
                    *to,
                    match recall {
                        pyreal_navigation::Recall::Spell(s) => frame
                            .world
                            .magic
                            .spell_table
                            .as_deref()
                            .and_then(|t| t.spells.get(s))
                            .map(|b| b.icon),
                        _ => None,
                    },
                ),
                _ => continue,
            };
            for kind in [overlay::Kind::Map, overlay::Kind::Radar] {
                if can(kind) {
                    let mut v = view(next_id, kind, label(leg), Some(at));
                    v.icon = icon.filter(|i| *i != 0);
                    if kind == overlay::Kind::Map {
                        v.points = vec![at];
                    }
                    out.push(v);
                    next_id -= 1;
                }
            }
        }
        self.overlays.markers.extend(out);
    }

    fn due_timers(&mut self, now: f64) -> Vec<(Target, Event)> {
        let mut due: Vec<(f64, usize, i64)> = Vec::new();
        for (i, s) in self.plugins.iter_mut().enumerate() {
            if s.state.status != Status::Running || !s.state.active {
                continue;
            }
            let mut fired = Vec::new();
            for (&id, t) in &mut s.state.timers {
                if t.due <= now {
                    due.push((t.due, i, id));
                    match t.every {
                        // At most one catch-up: a stalled repeating timer fires once and resumes
                        // its period from now.
                        Some(every) => {
                            t.due = if t.due + every <= now {
                                now + every
                            } else {
                                t.due + every
                            }
                        }
                        None => fired.push(id),
                    }
                }
            }
            for id in fired {
                s.state.timers.remove(&id);
            }
        }
        due.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
        due.into_iter()
            .map(|(_, i, id)| {
                (
                    Target::One(i),
                    Event::new("task.timer", Value::map().with("id", id)),
                )
            })
            .collect()
    }

    fn dispatch(&mut self, target: Target, e: &Event, frame: &HookFrame<'_>) {
        let internal = matches!(
            e.name.as_str(),
            "command" | "task.timer" | "action.completed" | "action.failed" | "service.call"
        );
        // An inactive plugin hears its life and the session's, and its promises settle.
        let heard_inactive = pyreal_plugin_api::event::LIFECYCLE.contains(&e.name.as_str())
            || matches!(e.name.as_str(), "action.completed" | "action.failed");
        for i in 0..self.plugins.len() {
            let wanted = match target {
                Target::One(j) => i == j,
                Target::All => true,
            };
            // The events of a plugin's own windows (told it alone) reach it without subscribing.
            let own_window = matches!(target, Target::One(_)) && e.name.starts_with("ui.");
            if !wanted
                || !(internal
                    || own_window
                    || self.plugins[i].state.subscriptions.contains(&e.name))
            {
                continue;
            }
            if !self.plugins[i].state.active && !heard_inactive {
                continue;
            }
            // An event newer than the contract the plugin declares is not there for it.
            let since = pyreal_plugin_api::schema::events::def(Game::Dereth, &e.name)
                .map_or(ApiVersion::FIRST_RELEASED, |d| d.since);
            if !self
                .config
                .admits(&self.plugins[i].state.manifest, &e.name, since)
            {
                continue;
            }
            if self.plugins[i].state.status != Status::Running {
                continue;
            }
            // Past its share of the frame, or the plugins past theirs, or with events still
            // waiting before this one: it waits for a later frame.
            if !self.plugins[i].state.backlog.is_empty() || !self.may_enter(i) {
                let told = self.as_told(i, e);
                self.hold(i, told.unwrap_or_else(|| e.clone()));
                continue;
            }
            self.shared.answering = answers_the_player(e);
            let told = self.as_told(i, e);
            let e = told.as_ref().unwrap_or(e);
            let _ = self.enter(i, Some(frame), |vm, call| vm.deliver(call, e));
            self.shared.answering = false;
        }
    }

    /// `e` as plugin `i` is told it, when that is not `e` itself: the account's name is told only
    /// to a plugin whose manifest asks for it.
    fn as_told(&self, i: usize, e: &Event) -> Option<Event> {
        if self.plugins[i].state.knows_account() {
            None
        } else {
            session::without_account(e)
        }
    }

    /// A plugin's share of one frame, and all plugins' together.
    fn frame_budgets(&self) -> (std::time::Duration, std::time::Duration) {
        let entry = self.config.limits.call_budget_ms.max(0.0) / 1000.0;
        (
            std::time::Duration::from_secs_f64(entry * PLUGIN_FRAME_BUDGETS),
            std::time::Duration::from_secs_f64(entry * FRAME_BUDGETS),
        )
    }

    /// Whether plugin `i` may enter its VM again this frame: neither it nor the plugins together
    /// are past their share of it.
    fn may_enter(&self, i: usize) -> bool {
        if self.plugins[i].state.script.is_some() {
            return self.script_may_enter(i);
        }
        let (mine, all) = self.frame_budgets();
        self.plugins[i].state.frame_spent < mine && self.frame_spent < all
    }

    /// Keep `e` for plugin `i` for a later frame; past [`MAX_BACKLOG`] the oldest goes, and the
    /// log says so once.
    fn hold(&mut self, i: usize, e: Event) {
        let st = &mut self.plugins[i].state;
        if st.backlog.len() >= MAX_BACKLOG {
            st.backlog.pop_front();
            if !std::mem::replace(&mut st.backlog_dropped, true) {
                st.warn(format!(
                    "more than {MAX_BACKLOG} events waited for a later frame; the oldest were let go"
                ));
            }
        }
        st.backlog.push_back(e);
    }

    /// Deliver the events that waited from earlier frames, each plugin's in order, while the frame
    /// has time for them.
    fn drain_backlogs(&mut self, frame: &HookFrame<'_>) {
        for i in 0..self.plugins.len() {
            while self.plugins[i].state.status == Status::Running && self.may_enter(i) {
                let Some(e) = self.plugins[i].state.backlog.pop_front() else {
                    break;
                };
                self.shared.answering = answers_the_player(&e);
                let _ = self.enter(i, Some(frame), |vm, call| vm.deliver(call, &e));
                self.shared.answering = false;
            }
            if self.plugins[i].state.backlog.is_empty() {
                self.plugins[i].state.backlog_dropped = false;
            }
        }
    }

    /// Carry the plugins' long work on in this frame ([`LONG_WORK_SHARE`]): while a plugin has
    /// time left for it, and the plugins together have time left in the frame, its long work
    /// waiting between pieces goes on, a piece an entry, each plugin's in turn.
    fn carry_on_long_work(&mut self, frame: &HookFrame<'_>) {
        let (mine, all) = self.frame_budgets();
        let share = std::time::Duration::from_secs_f64(LONG_WORK_SHARE * self.frame_gap).min(mine);
        for _ in 0..LONG_WORK_ROUNDS {
            let mut carried = false;
            for i in 0..self.plugins.len() {
                let st = &self.plugins[i].state;
                if st.status != Status::Running
                    || !st.active
                    || !st.backlog.is_empty()
                    || st.frame_spent >= share
                    || self.frame_spent >= all
                    || (st.script.is_some() && !self.script_may_enter(i))
                {
                    continue;
                }
                let now = self.now;
                let due = st.timers.iter().filter(|(_, t)| t.soon && t.due <= now);
                let Some(id) = due.map(|(id, _)| *id).min() else {
                    continue;
                };
                self.plugins[i].state.timers.remove(&id);
                let e = Event::new("task.timer", Value::map().with("id", id));
                self.dispatch(Target::One(i), &e, frame);
                carried = true;
            }
            if !carried {
                break;
            }
        }
    }

    /// Run one entry into plugin `i`'s VM, and account for a failure.
    fn enter<R>(
        &mut self,
        i: usize,
        frame: Option<&HookFrame<'_>>,
        body: impl FnOnce(&mut Box<dyn ScriptInstance>, &mut Call<'_, '_>) -> Result<R, ScriptError>,
    ) -> Option<R> {
        let (mine, _) = self.frame_budgets();
        let (outcome, suspended) = {
            let Self {
                plugins,
                shared,
                config,
                now,
                files,
                game_data,
                frame_spent,
                vm_clock,
                loading,
                entry_chunk,
                scripts,
                ..
            } = self;
            let slot = &mut plugins[i];
            if slot.state.status != Status::Running {
                return None;
            }
            let mut vm = slot.vm.take()?;
            // A script's data is kept apart from every plugin's.
            let files = match scripts.as_deref_mut() {
                Some(s) if slot.state.script.is_some() => &mut s.files,
                _ => files,
            };
            let mut call = Call {
                slot: &mut slot.state,
                frame,
                shared,
                config,
                prints: slot.prints,
                chat_lines: frame.map_or(0, |f| f.chat.len()),
                files: files.as_mut(),
                data: game_data.as_ref(),
            };
            let started = vm_clock.now();
            let result = body(&mut vm, &mut call);
            let took = vm_clock.now().saturating_sub(started);
            slot.prints = call.prints;
            slot.vm = Some(vm);
            let st = &mut slot.state;
            // The entry's time, the host's answers to its calls included, is the plugin's share
            // of the frame.
            let before = st.frame_spent;
            st.frame_spent += took;
            if st.script.is_some() {
                // The scripts have a share of the frame of their own, and end on their own faults.
                if let Some(s) = scripts.as_deref_mut() {
                    s.spent += took;
                }
                return match result {
                    Ok(r) => Some(r),
                    Err(err) => {
                        st.log(format!("error: {err}"));
                        if let Some(sc) = st.script.as_deref_mut() {
                            sc.ended = Some("stopped by an error".to_owned());
                        }
                        None
                    }
                };
            }
            // A plugin's entry past its budget is its own debt, never the runner's wait.
            *frame_spent += if st.is_runner() || *loading {
                took
            } else {
                took.min(mine.div_f64(PLUGIN_FRAME_BUDGETS))
            };
            if before < mine && st.frame_spent >= mine && !*loading {
                if st.is_runner() {
                    st.frame_overruns.push_back(*now);
                }
                tracing::debug!(target: "dereth::plugin", "{}: over its share of a frame ({:.1} ms); what is still due waits for the next",
                    st.manifest.id, mine.as_secs_f64() * 1000.0);
            }
            let outcome = match result {
                Ok(r) => Some(r),
                Err(err) => {
                    let text = err.to_string();
                    // Told in the chat, one line, the traceback in the log; a failure of the entry
                    // chunk is told as the plugin's failure to load.
                    if !*entry_chunk {
                        let budget = err.kind == ScriptErrorKind::Budget;
                        let plugin = st.manifest.id.to_string();
                        shared.note(if budget {
                            Note::StoppedOverBudget(plugin)
                        } else {
                            let message = err.message.lines().next().unwrap_or_default();
                            Note::Fault {
                                plugin,
                                message: message.to_owned(),
                            }
                        });
                        shared.tell(&error_line(st, &text, budget));
                    }
                    st.log(text);
                    if err.kind == ScriptErrorKind::Budget {
                        st.overruns.push_back(*now);
                    } else {
                        st.errors.push_back(*now);
                    }
                    None
                }
            };
            while st.errors.front().is_some_and(|t| *now - t > FAULT_WINDOW) {
                st.errors.pop_front();
            }
            while st.overruns.front().is_some_and(|t| *now - t > FAULT_WINDOW) {
                st.overruns.pop_front();
            }
            while st
                .frame_overruns
                .front()
                .is_some_and(|t| *now - t > FAULT_WINDOW)
            {
                st.frame_overruns.pop_front();
            }
            let reason = if st.errors.len() >= MAX_ERRORS {
                Some((
                    Suspension::Faults,
                    format!("{MAX_ERRORS} errors within a minute"),
                ))
            } else if st.overruns.len() >= MAX_OVERRUNS {
                Some((
                    Suspension::Budget,
                    format!("over its time budget {MAX_OVERRUNS} times within a minute"),
                ))
            } else if st.frame_overruns.len() >= MAX_FRAME_OVERRUNS {
                Some((
                    Suspension::Frame,
                    format!("over its share of a frame {MAX_FRAME_OVERRUNS} times within a minute"),
                ))
            } else {
                None
            };
            let suspended = reason.map(|(why, reason)| {
                shared.note(Note::Suspended {
                    plugin: st.manifest.id.to_string(),
                    why,
                });
                st.status = Status::Suspended(reason.clone());
                st.backlog.clear();
                st.log(format!("suspended: {reason}"));
                (st.manifest.id.to_string(), reason, why)
            });
            (outcome, suspended)
        };
        if let Some((id, reason, why)) = suspended {
            self.release(&id);
            // A busy machine, more often than the meta, takes the runner's time.
            let back = (id == automation::metas::RUNNER && why != Suspension::Faults).then(|| {
                let (mut wait, last) = self.runner_wait;
                if self.now - last > wait + RUNNER_BACK.1 {
                    wait = RUNNER_BACK.0;
                }
                self.runner_wait = ((wait * 2.0).min(RUNNER_BACK.1), self.now);
                self.runner_back = Some(self.now + wait);
                format!("It will restart in {wait:.0} seconds.")
            });
            let back = back.unwrap_or_else(|| format!("/plugin reload {id} restarts it."));
            self.tell(&format!("{id} was suspended ({reason}). {back}"));
            self.host_log(format!("{id} suspended: {reason}"));
            if id == automation::metas::RUNNER {
                if let Some(n) = self.shared.automation.as_mut() {
                    n.metas_runner_stopped(&reason);
                }
            }
        }
        outcome
    }

    // ---------------------------------------------------------------------------------------------
    // Load, unload, reload
    // ---------------------------------------------------------------------------------------------

    /// Refuse to load `what`, telling the player why. Answers nothing: nothing loaded.
    fn refuse(&mut self, what: &str, why: &str) -> Option<String> {
        self.host_log(format!("refused {what}: {why}"));
        self.tell(&format!("{what} was not loaded: {why}"));
        None
    }

    /// Load a package, if it passes the checks; answers the plugin's name as the chat tells it
    /// when it loaded and runs.
    fn load(
        &mut self,
        package: Package,
        frame: Option<&HookFrame<'_>>,
        state: Option<Value>,
    ) -> Option<String> {
        self.load_as(package, frame, state, false)
    }

    /// [`Self::load`], `builtin` for the host's own package, whose id is one kept for the host.
    fn load_as(
        &mut self,
        package: Package,
        frame: Option<&HookFrame<'_>>,
        state: Option<Value>,
        builtin: bool,
    ) -> Option<String> {
        let origin = package.origin.clone();
        // The game and the contract version first: a plugin for another game or a newer contract
        // is refused for that, whatever else its manifest holds.
        let declared = package.declared();
        let early = declared
            .id
            .map_or_else(|| origin.clone(), |id| id.to_string());
        if let Some(g) = declared.game.filter(|g| *g != Game::Dereth) {
            return self.refuse(
                &early,
                &format!("it is written for another game ({})", g.name()),
            );
        }
        if let Some(why) = declared.api.and_then(|api| self.config.api.refusal(api)) {
            return self.refuse(&early, &why);
        }
        let read = if builtin {
            package.host_manifest()
        } else {
            package.manifest()
        };
        let m = match read {
            Ok(m) => m,
            Err(e) => return self.refuse(&origin, &e.to_string()),
        };
        let what = m.id.to_string();
        let missing: Vec<String> = m
            .required
            .iter()
            .filter(|c| !self.config.capabilities.contains(c))
            .map(ToString::to_string)
            .chain(m.required_unknown.iter().cloned())
            .collect();
        if !missing.is_empty() {
            return self.refuse(
                &what,
                &format!(
                    "this host ({}) has no {}",
                    self.config.name,
                    missing.join(", ")
                ),
            );
        }
        if m.exclude_hosts.contains(&self.config.name) {
            return self.refuse(&what, &format!("it does not run in {}", self.config.name));
        }
        if self.index(m.id.as_str()).is_some() {
            return self.refuse(&what, "a plugin with that id is already loaded");
        }
        self.load_checked(package, frame, state, builtin)
    }

    /// Load a package that passed the checks; answers as [`Self::load`].
    fn load_checked(
        &mut self,
        package: Package,
        frame: Option<&HookFrame<'_>>,
        state: Option<Value>,
        builtin: bool,
    ) -> Option<String> {
        let origin = package.origin.clone();
        let read = if builtin {
            package.host_manifest()
        } else {
            package.manifest()
        };
        let m = match read {
            Ok(m) => m,
            Err(e) => return self.refuse(&origin, &e.to_string()),
        };
        let what = m.id.to_string();
        if self.index(m.id.as_str()).is_some() {
            return self.refuse(&what, "a plugin with that id is already loaded");
        }
        let entry = m.entry.clone();
        let Some(engine) = self.engines.iter().find(|e| e.handles(&entry)) else {
            return self.refuse(&what, &format!("no engine here runs its entry {entry}"));
        };
        let mut limits = self.config.limits;
        if builtin && what == automation::metas::RUNNER {
            limits.stop_ms = 0.0;
        }
        let vm = match engine.instantiate(limits) {
            Ok(vm) => vm,
            Err(e) => return self.refuse(&what, &e.to_string()),
        };
        let source = if m.ubscript {
            ubscript_bootstrap(&entry, &m.name)
        } else {
            package.files.get(&entry).cloned().unwrap_or_default()
        };
        let mut state_slot = SlotState::new(m, package, self.now);
        state_slot.builtin = builtin;
        state_slot.reopen = self.carried_open.remove(&what).unwrap_or_default();
        // Its package's pictures, each looked at once: kept within their bounds, hashed now.
        let pngs: Vec<(String, Vec<u8>)> = state_slot
            .package
            .files
            .iter()
            .filter(|(name, _)| name.to_ascii_lowercase().ends_with(".png"))
            .map(|(name, bytes)| (name.clone(), bytes.clone()))
            .collect();
        for (name, bytes) in pngs {
            if let Err(why) = state_slot.pictures.take(&name, &bytes) {
                state_slot.warn(format!("{why}: it is not shown"));
            }
        }
        for key in self.shared.scope_keys() {
            open_scope(self.storage.as_mut(), &mut state_slot, &key);
        }
        self.plugins.push(Slot {
            state: state_slot,
            vm: Some(vm),
            prints: 0,
        });
        let i = self.plugins.len() - 1;
        self.loading = true;
        self.entry_chunk = true;
        let loaded = self.enter(i, frame, |vm, call| vm.load_bytes(call, &entry, &source));
        self.entry_chunk = false;
        self.loading = false;
        let slot = &mut self.plugins[i];
        if loaded.is_none() && slot.state.status == Status::Running {
            let why = slot.state.console.back().cloned().unwrap_or_default();
            slot.state.status = Status::Faulted(why.clone());
            slot.vm = None;
            // What the entry chunk set up before it failed goes with it.
            slot.state.windows.clear();
            slot.state.timers.clear();
            for verb in std::mem::take(&mut slot.state.commands).into_keys() {
                self.shared.verbs.remove(&verb);
                self.shared.verbs_changed = true;
            }
            self.host_log(format!("{what} failed to load: {why}"));
            // The error's first line; the whole of it, its traceback too, is in the log.
            let first = why.lines().next().unwrap_or_default();
            self.tell(&format!(
                "{what} failed to load: {}",
                shown::bounded(first, shown::LINE)
            ));
            return None;
        }
        self.host_log(format!("loaded {what}"));
        if let Some(state) = state {
            let e = Event::new("plugin.reload", state);
            let _ = self.enter(i, frame, |vm, call| vm.deliver(call, &e));
        }
        if self.plugins[i]
            .state
            .subscriptions
            .contains("plugin.loaded")
        {
            let e = Event::new("plugin.loaded", Value::map());
            let _ = self.enter(i, frame, |vm, call| vm.deliver(call, &e));
        }
        Some(told_name(&self.plugins[i].state.manifest))
    }

    /// The part of the session the last frame was in.
    #[must_use]
    pub fn context(&self) -> Option<Context> {
        self.context
    }

    /// Bring each running plugin's activity in line with the frame's context: a plugin whose
    /// contexts hold it becomes active and hears `context.begin`; one that was active and is not
    /// now hears `context.end` and lets go of the character (its queued actions, its attack, its
    /// movement and run lock), as a stopped plugin does.
    fn reconcile_contexts(&mut self, frame: &HookFrame<'_>) {
        let now = context_of(frame);
        let previous = self.context.replace(now);
        // A plugin becoming active in the world finds its character's store open, though the
        // login is only heard later in the frame.
        if now == Context::World && self.shared.character.is_none() {
            if let Some(name) = frame.view.character_name() {
                self.shared.character = Some(name.to_owned());
                self.shared.world = Some(frame.world_name.unwrap_or("unknown").to_owned());
                self.shared.account = frame.account.map(str::to_owned);
                self.open_session_scopes();
                self.load_layout();
            }
        }
        for i in 0..self.plugins.len() {
            let st = &self.plugins[i].state;
            if st.status != Status::Running {
                continue;
            }
            let wants = st.manifest.contexts.contains(&now);
            if st.active == wants {
                continue;
            }
            let id = st.manifest.id.to_string();
            self.plugins[i].state.active = wants;
            // The area its own windows are drawn in, told as it becomes active: only an active
            // plugin hears it.
            if wants {
                self.tell_screen(id.clone());
            }
            let e = if wants {
                let before = previous.filter(|p| *p != now).map(|p| p.name().to_owned());
                self.host_log(format!("{id} is active ({})", now.name()));
                Event::new(
                    "context.begin",
                    Value::map()
                        .with("context", now.name())
                        .with("previous", before),
                )
            } else {
                self.stop_character(&id);
                self.host_log(format!("{id} is inactive ({})", now.name()));
                Event::new(
                    "context.end",
                    Value::map()
                        .with("context", previous.unwrap_or(now).name())
                        .with("next", now.name()),
                )
            };
            if self.plugins[i].state.subscriptions.contains(&e.name) {
                // Becoming active, a plugin sets itself up as it does loading: it is not held to
                // its share of the frame.
                self.loading = wants;
                let _ = self.enter(i, Some(frame), |vm, call| vm.deliver(call, &e));
                self.loading = false;
            }
        }
    }

    /// Stop what `id` (going inactive) holds of the character: its queued and running actions and
    /// its movement fail `stopped`, its attack is cancelled, the run lock it set is let go.
    fn stop_character(&mut self, id: &str) {
        let (stopped, attacking) = self.shared.actions.stop_all(id);
        if attacking {
            self.shared.abort_attack_if_attacking = true;
        }
        for s in stopped {
            self.shared.actions.settle_later(s);
        }
        if let Some(s) = self.shared.nav.stop(id) {
            self.shared.actions.settle_later(s);
        }
    }

    /// Let go of what `id` holds of the character: its queued and running actions (cancelling its
    /// attack) and its movement and run lock, without settling them (it is going away).
    fn release_character(&mut self, id: &str) {
        if self.shared.actions.forget(id) {
            self.shared.abort_attack_if_attacking = true;
        }
        self.shared.nav.forget(id);
    }

    /// Let go of everything `id` holds in the game, because it is unloading or was suspended and
    /// can no longer let go itself: its queued actions, its attack (cancelled), its movement and
    /// the run lock it set, its pre-game requests, its HTTPS requests and its markers.
    fn release(&mut self, id: &str) {
        // Calls waiting on it fail; its own calls are forgotten.
        let waiting: Vec<i64> = self
            .shared
            .service_pending
            .iter()
            .filter(|(_, p)| p.provider == id)
            .map(|(k, _)| *k)
            .collect();
        for k in waiting {
            if let Some(p) = self.shared.service_pending.remove(&k) {
                self.shared.actions.settle_later(actions::Settled {
                    plugin: p.caller,
                    id: k,
                    action: "services.call",
                    result: Err("no_plugin".to_owned()),
                });
            }
        }
        self.shared.service_pending.retain(|_, p| p.caller != id);
        // Its status is withdrawn, and its subscriptions end.
        self.shared.status.forget(id);
        self.shared.bindings.forget(id);
        self.shared.service_calls.retain(|c| c.caller != id);
        self.shared.retail_ui.retain(|_, (p, ..)| p != id);
        // The camera controls it holds are let go of.
        for key in self.shared.camera_held.remove(id).unwrap_or_default() {
            self.shared.camera_out.push((key, false));
        }
        // The floor it set under the world's light goes; one another plugin set since stays.
        if self
            .shared
            .light_floor
            .as_ref()
            .is_some_and(|(p, _)| p == id)
        {
            self.shared.light_floor = None;
        }
        self.shared.import_requests.retain(|r| r.plugin != id);
        self.import.forget(id);
        let front = self.import.queue.front().map(|r| r.plugin.clone());
        self.import.queue.retain(|r| r.plugin != id);
        if front.as_deref() == Some(id) {
            self.put_import();
        }
        self.release_character(id);
        if let Some(n) = self.shared.automation.as_mut() {
            n.release_plugin(id);
        }
        self.shared.session.forget(id);
        self.shared.net_pending.retain(|_, (p, _)| p != id);
        self.overlays.markers.retain(|m| m.plugin != id);
    }

    /// Unload plugin `i`: its `on_unload` runs, its store is written, its windows, timers and
    /// commands go; answers what `on_unload` returned.
    fn unload(&mut self, i: usize, frame: Option<&HookFrame<'_>>) -> Option<Value> {
        let e = Event::new("plugin.unload", Value::Nil);
        let state = self.enter(i, frame, |vm, call| vm.deliver(call, &e));
        self.take_out(i);
        state.filter(|v| !v.is_nil())
    }

    /// Take slot `i` out with everything it holds, its store written.
    fn take_out(&mut self, i: usize) -> Slot {
        let mut slot = self.plugins.remove(i);
        let id = slot.state.manifest.id.to_string();
        self.release(&id);
        // Its textures go with it: the presentation lets each one go.
        let gone: Vec<u32> = slot.state.immediate_textures.ids().collect();
        self.immediate_gone
            .extend(gone.into_iter().map(|t| (id.clone(), t)));
        self.shared.immediate.forget(&id);
        flush_slot(&mut slot.state, self.storage.as_mut());
        slot.state.turn_log(self.now, true);
        for verb in slot.state.commands.keys() {
            self.shared.verbs.remove(verb);
            self.shared.verbs_changed = true;
        }
        self.host_log(format!("unloaded {id}"));
        slot
    }

    /// Reload plugin `id` (`why`: the player's Reload, or their Enable of a plugin stopped on a
    /// fault), telling the chat once it runs again.
    fn reload(&mut self, id: &str, frame: Option<&HookFrame<'_>>, why: Why) {
        let done = if why == Why::Enable {
            "enabled"
        } else {
            "reloaded"
        };
        let Some(i) = self.index(id) else {
            // Not loaded: a reload loads it, if the source has it.
            match pyreal_plugin_api::PluginId::parse(id).and_then(|pid| self.source.fetch(&pid)) {
                Some(p) => {
                    if let Some(name) = self.load(p, frame, None) {
                        self.tell_life(id, &name, done);
                    }
                }
                None => self.tell(&format!("no plugin {id} is loaded or available")),
            }
            return;
        };
        if self.plugins[i].state.script.is_some() {
            self.tell("That is a Lua script. /lua restart starts it again.");
            return;
        }
        let old_package = self.plugins[i].state.package.clone();
        let builtin = self.plugins[i].state.builtin;
        // The windows the player had open open again as the new instance declares them.
        let open: BTreeSet<String> = self.plugins[i]
            .state
            .windows
            .iter()
            .filter(|(_, w)| w.open)
            .map(|(k, _)| k.clone())
            .collect();
        let state = self.unload(i, frame);
        let package = if builtin {
            old_package
        } else {
            self.fetch_any(id).unwrap_or(old_package)
        };
        self.carried_open.insert(id.to_owned(), open);
        let loaded = self.load_as(package, frame, state, builtin);
        self.carried_open.remove(id);
        if let Some(name) = loaded.filter(|_| why != Why::Builtin) {
            self.tell_life(id, &name, done);
        }
    }

    fn open_session_scopes(&mut self) {
        let keys = self.shared.scope_keys();
        let Self {
            plugins, storage, ..
        } = self;
        for s in plugins.iter_mut() {
            for key in &keys {
                open_scope(storage.as_mut(), &mut s.state, key);
            }
        }
    }

    // ---------------------------------------------------------------------------------------------
    // The host's command
    // ---------------------------------------------------------------------------------------------

    fn host_command(&mut self, words: &[String], frame: Option<&HookFrame<'_>>) {
        let arg = words.get(1).map(String::as_str);
        match (words.first().map(String::as_str), arg) {
            (None | Some("show"), _) => self.show_panel(),
            (Some("list"), _) => {
                let list = self.plugins();
                let found = self.found();
                let off: Vec<FoundInfo> = found
                    .into_iter()
                    .filter(|b| !list.iter().any(|p| p.id == b.id))
                    .collect();
                if list.is_empty() && off.is_empty() && self.built_in.is_empty() {
                    let none = NO_PLUGINS.to_owned();
                    self.tell(&none);
                }
                for b in self.built_in.clone() {
                    self.tell(&if b.on {
                        format!("{} {BUILT_IN} running", b.name)
                    } else {
                        format!("{} {BUILT_IN} disabled (/plugin enable {})", b.name, b.id)
                    });
                }
                for b in off {
                    let state = if b.on { "not loaded" } else { "disabled" };
                    self.tell(&format!(
                        "{} {} {state} (/plugin enable {})",
                        b.id, b.version, b.id
                    ));
                }
                for p in list {
                    let why = p.reason.map(|r| format!(": {r}")).unwrap_or_default();
                    self.tell(&format!("{} {} {}{why}", p.id, p.version, p.status));
                }
            }
            (Some("reload"), Some(id)) => self.reload(id, frame, Why::Reload),
            // `on` and `off` are the words these had before they were Enable and Disable.
            (Some(word @ ("enable" | "disable" | "on" | "off")), Some(id)) => {
                if let Err(why) = self.set_ticked(id, matches!(word, "enable" | "on")) {
                    self.tell(&why);
                }
            }
            (Some("policy"), None) => {
                self.tell(&format!("{}.", self.config.policy_origin.describe().trim_end_matches('.')));
                for line in self.config.policy.describe() {
                    self.tell(&line);
                }
            }
            (Some("huds"), word @ (None | Some("unlock" | "lock"))) => {
                let on = word.map_or(!self.huds_unlocked, |w| w == "unlock");
                self.set_huds_unlocked(on);
                self.tell(if on {
                    "the plugins' HUDs are unlocked: drag one to move it (/plugin huds lock when done)"
                } else {
                    "the plugins' HUDs are locked"
                });
            }
            _ => self.tell(
                "usage: /plugin [show | list | enable <id> | disable <id> | reload <id> | policy | huds [unlock | lock]]",
            ),
        }
    }
}

/// Whether a command is the host's own and would enable a plugin.
fn turns_a_plugin_on(c: &pyreal_client_runtime::frame_hook::ExtensionCommand) -> bool {
    c.verb == HOST_VERB && matches!(c.words.first().map(String::as_str), Some("enable" | "on"))
}

/// The entry chunk of a script written for UtilityBelt's scripting: the host's library runs the
/// script's own entry file with UtilityBelt's script API as its globals, under the plugin's name.
fn ubscript_bootstrap(entry: &str, name: &str) -> Vec<u8> {
    format!(
        "require(\"dereth.ubscript\").run({}, {})",
        Value::from(entry).to_json(),
        Value::from(name).to_json()
    )
    .into_bytes()
}

fn open_scope(storage: &mut dyn PluginStorage, slot: &mut SlotState, key: &str) {
    if slot.stores.contains_key(key) {
        return;
    }
    let read = |storage: &mut dyn PluginStorage, id: &str| {
        storage
            .load(id, key)
            .and_then(|t| Value::from_json(&t).ok())
            .and_then(|v| v.as_map().cloned())
    };
    // A plugin that replaces an earlier one, with nothing of its own kept here yet, takes the
    // earlier one's store, and keeps it under its own id from then on.
    let mut carried = false;
    let values = read(storage, slot.manifest.id.as_str())
        .or_else(|| {
            let old = slot
                .manifest
                .replaces
                .iter()
                .find_map(|old| read(storage, old.as_str()));
            carried = old.is_some();
            old
        })
        .unwrap_or_default();
    let mut scope = Scope::new(values);
    scope.dirty = carried;
    slot.stores.insert(key.to_owned(), scope);
}

fn flush_slot(slot: &mut SlotState, storage: &mut dyn PluginStorage) {
    let id = slot.manifest.id.to_string();
    for (key, scope) in &mut slot.stores {
        if scope.dirty {
            storage.save(&id, key, &Value::Map(scope.values.clone()).to_json());
            scope.dirty = false;
        }
    }
}

/// The host as the runtime's frame hook.
#[derive(Debug)]
pub struct PluginHook {
    pub host: PluginHost,
}

impl FrameHook for PluginHook {
    fn step(&mut self, frame: &mut HookFrame<'_>) {
        self.host.step(frame);
    }

    fn plugin_list(&self) -> Option<String> {
        Some(audit::list_text(&self.host.audit_entries()))
    }

    fn wants_messages(&self) -> bool {
        self.host.wants_messages()
    }

    fn wants_ticks(&self) -> bool {
        self.host.wants_ticks()
    }

    fn plugin_query(&self, asked: &str) -> Option<PluginQueryAnswer> {
        let (success, name, author, email, webpage) =
            audit::query_answer(&self.host.audit_entries(), asked);
        Some(PluginQueryAnswer {
            success,
            name,
            author,
            email,
            webpage,
        })
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

#[cfg(test)]
mod tests;
pub mod trace;

/// `ui.immediate.screen`: the area plugins' windows of their own drawing are drawn in.
fn immediate_screen_event((width, height, scale): (f64, f64, f64)) -> Event {
    Event::new(
        "ui.immediate.screen",
        Value::map()
            .with("width", width)
            .with("height", height)
            .with("scale", scale),
    )
}
