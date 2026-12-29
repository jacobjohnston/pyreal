//! One loaded plugin's state on the host side: everything the host keeps for it except the VM.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use pyreal_plugin_api::{Manifest, Permission, UiNode, Value};

use crate::package::Package;

/// Where a loaded plugin is in its life.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    /// Loaded and receiving events.
    Running,
    /// Its entry chunk failed; it holds no VM.
    Faulted(String),
    /// Stopped by the host (too many errors, or over its budget too often); it holds its VM but
    /// hears nothing until reloaded.
    Suspended(String),
}

impl Status {
    #[must_use]
    pub fn word(&self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Faulted(_) => "faulted",
            Self::Suspended(_) => "suspended",
        }
    }
}

/// A timer: when it next fires, on the host's local clock in seconds, and its period if it repeats.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Timer {
    pub due: f64,
    pub every: Option<f64>,
    /// Long work waiting between its pieces (`task.soon`): it may go on in the frame it was set
    /// in, while the plugin has time left for long work there.
    pub soon: bool,
}

/// One declared window.
#[derive(Debug, Clone, PartialEq)]
pub struct Window {
    pub tree: UiNode,
    /// Whether the player sees it. Closing a window keeps its tree.
    pub open: bool,
    /// Raised on every change, so a renderer rebuilds only what changed.
    pub revision: u64,
    /// The size the player gave a resizable window, in character cells and lines; kept when the
    /// plugin declares the window again.
    pub size: Option<(i64, i64)>,
    /// The player opened it, the last time it opened: from the plugin bar, or by the plugin while
    /// answering one of the player's gestures (a press on its window, one of its commands typed,
    /// bound to a key or put on a slot). Only the host's own toasts open otherwise: a plugin's
    /// window opens only when the player asks.
    pub by_player: bool,
    /// The player rolled it up to its title bar with its minimize button (a window declared
    /// `minimize = true`); kept when the plugin declares the window again, and remembered for the
    /// character with the window's place and size.
    pub minimized: bool,
}

/// One store scope's values.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Scope {
    pub values: BTreeMap<String, Value>,
    pub dirty: bool,
    /// About the bytes the scope takes as JSON: each entry's key and value text, kept up to date
    /// as entries change so a quota check does not write the whole scope out.
    pub size: usize,
}

impl Scope {
    /// A scope holding `values`, with its size counted.
    #[must_use]
    pub fn new(values: BTreeMap<String, Value>) -> Self {
        let size = values.iter().map(|(k, v)| entry_size(k, v)).sum();
        Self {
            values,
            dirty: false,
            size,
        }
    }
}

/// The bytes one entry adds to a scope's JSON: its key, its value and the punctuation.
#[must_use]
pub fn entry_size(key: &str, value: &Value) -> usize {
    key.len() + value.json_len() + 4
}

/// The most lines of a plugin's record (what it printed, the errors it met) kept.
pub const CONSOLE_LINES: usize = 200;

/// The most bytes a plugin's record keeps: the oldest lines go first.
pub const CONSOLE_BYTES: usize = 256 << 10;

/// The most lines and bytes one plugin adds to the client's log in a minute, and the most bytes of
/// one of its lines there.
pub const LOG_LINES: usize = 1000;
pub const LOG_BYTES: usize = 256 << 10;
pub const LOG_LINE_BYTES: usize = 16 << 10;

/// The seconds a [`LogShare`] is for.
const LOG_SECS: f64 = 60.0;

/// What a plugin may still add to the client's log this minute.
#[derive(Debug, Clone, PartialEq)]
pub struct LogShare {
    most: (usize, usize),
    /// When the minute began, on the clock [`Self::turn`] is given.
    since: f64,
    lines: usize,
    bytes: usize,
    left_out: usize,
}

impl LogShare {
    /// At most `lines` lines and `bytes` bytes a minute, the first beginning at `now`.
    #[must_use]
    pub fn new(lines: usize, bytes: usize, now: f64) -> Self {
        Self {
            most: (lines, bytes),
            since: now,
            lines: 0,
            bytes: 0,
            left_out: 0,
        }
    }

    /// Whether a line of `len` bytes may be written; one that may not is counted.
    pub fn take(&mut self, len: usize) -> bool {
        let fits = self.lines < self.most.0 && self.bytes + len <= self.most.1;
        if fits {
            self.lines += 1;
            self.bytes += len;
        } else {
            self.left_out += 1;
        }
        fits
    }

    /// Begin a new minute at `now` if this one is over, and answer the lines it left out.
    pub fn turn(&mut self, now: f64) -> usize {
        if (0.0..LOG_SECS).contains(&(now - self.since)) {
            return 0;
        }
        self.end(now)
    }

    /// End the minute at `now`, and answer the lines it left out.
    pub fn end(&mut self, now: f64) -> usize {
        let next = Self::new(self.most.0, self.most.1, now);
        std::mem::replace(self, next).left_out
    }
}

/// The host's state for one plugin, apart from its VM.
#[derive(Debug)]
pub struct SlotState {
    /// What the plugin bar shows of it while it runs: `running`, `paused` or `idle` (its own word,
    /// `ui.status`).
    pub bar_state: String,
    pub manifest: Manifest,
    pub package: Package,
    pub status: Status,
    pub subscriptions: BTreeSet<String>,
    pub timers: BTreeMap<i64, Timer>,
    /// Claimed command verbs, with their help text.
    pub commands: BTreeMap<String, String>,
    pub windows: BTreeMap<String, Window>,
    /// Its windows of its own drawing, as its last frame drew them, and their textures.
    pub immediate: Option<pyreal_plugin_immediate::Frame>,
    pub immediate_textures: pyreal_plugin_immediate::Textures,
    pub stores: BTreeMap<String, Scope>,
    /// The local-clock times of recent errors, of recent budget overruns, and of recent frames
    /// the plugin ran past its share of.
    pub errors: VecDeque<f64>,
    pub overruns: VecDeque<f64>,
    pub frame_overruns: VecDeque<f64>,
    /// Its time in the VM this frame, all its entries together.
    pub frame_spent: std::time::Duration,
    /// Events held for a later frame, in order, while it is over its share of a frame or the
    /// plugins together are over theirs; and whether some were let go because there were too
    /// many.
    pub backlog: VecDeque<pyreal_plugin_api::Event>,
    pub backlog_dropped: bool,
    /// Its record: what it printed and the errors it met, for a test or a tool to read.
    pub console: VecDeque<String>,
    /// The bytes of the record's lines.
    pub console_bytes: usize,
    /// What it may still add to the client's log this minute.
    pub log_share: LogShare,
    /// When the plugin was loaded, on the local clock.
    pub loaded_at: f64,
    /// Until when, on the local clock, the player's last gesture on the plugin's own surface
    /// (a click on its window, a command it registered) covers its actions.
    pub activation_until: f64,
    /// The loot profiles the plugin has read, by handle (index).
    pub loot_profiles: Vec<crate::loot::Profile>,
    /// Its markers, by id.
    pub markers: BTreeMap<i64, crate::overlay::Marker>,
    /// Its batch of world drawing (`draw.batch`), the last it handed over.
    pub batch: Option<std::sync::Arc<crate::batch::Batch>>,
    /// Images it fetched, by the name `ui.image` shows them by (`net:<n>`).
    pub images: BTreeMap<String, Vec<u8>>,
    /// The pictures kept, its package's and those it fetched, each with its hash.
    pub pictures: crate::pictures::Pictures,
    /// Its HTTPS requests outstanding.
    pub net_in_flight: usize,
    /// When it sent its recent messages to its peers, on the local clock.
    pub peer_sends: VecDeque<f64>,
    /// The other clients it has heard from, as the transport tells them apart, and when it last
    /// heard each, on the local clock.
    pub peers_heard: BTreeMap<String, f64>,
    /// Its recent chat lines, on the local clock, against the chat limit.
    pub chat_pace: pyreal_plugin_api::pace::Pace,
    /// The lines of sight it tested this frame: the frame's time and how many.
    pub sights: (f64, usize),
    /// When it started its recent sounds, on the local clock.
    pub sound_starts: VecDeque<f64>,
    /// Its package's sound files it has played, decoded, by path.
    pub sounds: BTreeMap<String, std::sync::Arc<pyreal_audio::wave::Sample>>,
    /// The patterns it has matched with (`text.match`), compiled.
    pub patterns: crate::pattern::Patterns,
    /// Whether it is active: the session is in one of its contexts. An inactive plugin hears
    /// only the lifecycle events, shows no windows and fires no timers.
    pub active: bool,
    /// The services it offers other plugins, each with the plugins it lets call it (`None`:
    /// any).
    pub services: BTreeMap<String, Option<BTreeSet<String>>>,
    /// When it last called a service, for the rate limit.
    pub service_calls: VecDeque<f64>,
    /// The windows the player had open when it was last reloaded: each opens again as it is
    /// declared again.
    pub reopen: BTreeSet<String>,
    /// Whether it is the host's own package (the meta runner), loaded by the host itself.
    pub builtin: bool,
    /// What it keeps as one of RynthLua's scripts; none for a plugin.
    pub script: Option<Box<crate::scripts::ScriptSlot>>,
}

impl SlotState {
    #[must_use]
    pub fn new(manifest: Manifest, package: Package, now: f64) -> Self {
        Self {
            bar_state: "running".to_owned(),
            manifest,
            package,
            status: Status::Running,
            subscriptions: BTreeSet::new(),
            timers: BTreeMap::new(),
            commands: BTreeMap::new(),
            windows: BTreeMap::new(),
            immediate: None,
            immediate_textures: pyreal_plugin_immediate::Textures::default(),
            stores: BTreeMap::new(),
            errors: VecDeque::new(),
            overruns: VecDeque::new(),
            frame_overruns: VecDeque::new(),
            frame_spent: std::time::Duration::ZERO,
            backlog: VecDeque::new(),
            backlog_dropped: false,
            console: VecDeque::new(),
            console_bytes: 0,
            log_share: LogShare::new(LOG_LINES, LOG_BYTES, now),
            loaded_at: now,
            activation_until: f64::NEG_INFINITY,
            loot_profiles: Vec::new(),
            markers: BTreeMap::new(),
            batch: None,
            images: BTreeMap::new(),
            pictures: crate::pictures::Pictures::default(),
            net_in_flight: 0,
            peer_sends: VecDeque::new(),
            peers_heard: BTreeMap::new(),
            chat_pace: pyreal_plugin_api::pace::Pace::chat(),
            sights: (f64::NEG_INFINITY, 0),
            sound_starts: VecDeque::new(),
            sounds: BTreeMap::new(),
            patterns: crate::pattern::Patterns::default(),
            active: false,
            services: BTreeMap::new(),
            service_calls: VecDeque::new(),
            reopen: BTreeSet::new(),
            builtin: false,
            script: None,
        }
    }

    /// A line of the host's about the plugin (a picture it does not show, events let go): kept in
    /// its record as [`Self::log`] keeps one, and written to the client's log as a warning.
    pub fn warn(&mut self, line: impl Into<String>) {
        let line = line.into();
        self.write_log(tracing::Level::WARN, &line);
        self.log(line);
    }

    /// Write a line of the plugin's to the client's log, within its share of the minute. The
    /// client's own meta runner is held to none.
    pub fn write_log(&mut self, level: tracing::Level, line: &str) {
        // A line the log's filter leaves out takes nothing of the share.
        let wanted = match level {
            tracing::Level::WARN => {
                tracing::enabled!(target: "dereth::plugin", tracing::Level::WARN)
            }
            tracing::Level::INFO => {
                tracing::enabled!(target: "dereth::plugin", tracing::Level::INFO)
            }
            _ => tracing::enabled!(target: "dereth::plugin", tracing::Level::DEBUG),
        };
        if !wanted {
            return;
        }
        let line = if self.is_runner() {
            std::borrow::Cow::Borrowed(line)
        } else {
            let line = pyreal_plugin_api::engine::cut_line(line, LOG_LINE_BYTES);
            if !self.log_share.take(line.len()) {
                return;
            }
            line
        };
        let id = &self.manifest.id;
        match level {
            tracing::Level::WARN => tracing::warn!(target: "dereth::plugin", "{id}: {line}"),
            tracing::Level::INFO => tracing::info!(target: "dereth::plugin", "{id}: {line}"),
            _ => tracing::debug!(target: "dereth::plugin", "{id}: {line}"),
        }
    }

    /// Begin the plugin's next minute in the client's log once this one is over (or at `last`,
    /// its end): one line says how many lines were left out.
    pub fn turn_log(&mut self, now: f64, last: bool) {
        let left_out = if last {
            self.log_share.end(now)
        } else {
            self.log_share.turn(now)
        };
        if left_out > 0 {
            tracing::warn!(target: "dereth::plugin",
                "{}: {left_out} more lines were left out of the log; a plugin may add {LOG_LINES} lines or {} KiB a minute",
                self.manifest.id, LOG_BYTES >> 10);
        }
    }

    /// What its data folder may hold. A script's has a smaller total, and the client's own meta
    /// runner's has none.
    #[must_use]
    pub fn folder_limit(&self) -> crate::storage::FolderLimit {
        let most = if self.script.is_some() {
            crate::scripts::DATA_BYTES
        } else {
            crate::calls::DATA_FOLDER_MAX
        };
        crate::storage::FolderLimit {
            files: crate::calls::DATA_FILES_MAX,
            bytes: (!self.is_runner()).then_some(most),
        }
    }

    /// Add a line to the plugin's record: cut to
    /// [`pyreal_plugin_api::engine::CONSOLE_LINE_BYTES`], and the oldest lines let go past
    /// [`CONSOLE_LINES`] lines or [`CONSOLE_BYTES`] bytes.
    pub fn log(&mut self, line: impl Into<String>) {
        let line = line.into();
        // A script's words stay in its own console, out of the client's log.
        if let Some(s) = self.script.as_deref_mut() {
            s.console.print(&line);
            return;
        }
        let line = match pyreal_plugin_api::engine::console_line(&line) {
            std::borrow::Cow::Borrowed(_) => line,
            std::borrow::Cow::Owned(cut) => cut,
        };
        // Also in the client's log, at debug level, for reading a plugin's run afterwards.
        self.write_log(tracing::Level::DEBUG, &line);
        self.console_bytes += line.len();
        self.console.push_back(line);
        while self.console.len() > CONSOLE_LINES || self.console_bytes > CONSOLE_BYTES {
            let Some(old) = self.console.pop_front() else {
                break;
            };
            self.console_bytes -= old.len();
        }
    }

    /// Whether it is the client's own meta runner: the host loaded it, under the runner's id.
    #[must_use]
    pub fn is_runner(&self) -> bool {
        self.builtin && self.manifest.id.as_str() == crate::automation::metas::RUNNER
    }

    /// Whether it is given the account's name: its manifest asks for it, or it is the client's own
    /// meta runner, whose metas know the account by a hash of it.
    #[must_use]
    pub fn knows_account(&self) -> bool {
        self.is_runner() || self.manifest.asks_for_account()
    }

    /// What its data folder goes by: its id, or a script's own name.
    #[must_use]
    pub fn folder(&self) -> String {
        self.script
            .as_deref()
            .map_or_else(|| self.manifest.id.to_string(), |s| s.name.clone())
    }

    /// Whether the plugin may do what `p` covers: everything, but HTTPS only when its manifest
    /// asks for `net.http` (and then only to the domains it lists), and the camera only when it
    /// names `ui.camera`.
    #[must_use]
    pub fn has(&self, p: Permission) -> bool {
        !matches!(
            p.availability(),
            pyreal_plugin_api::Availability::Declared | pyreal_plugin_api::Availability::Named
        ) || self.manifest.permissions.contains_key(&p)
    }
}
