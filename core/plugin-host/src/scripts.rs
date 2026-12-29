//! RynthLua scripts: found in the scripts folder, each run in a VM and a slot of its own, apart
//! from the plugins. The player starts each one, says once what it may do ([`rules`]), and only
//! then may it start by itself.
//!
//! **Must never** do I/O: the scripts come and are saved through a [`ScriptFolder`], and what the
//! player allowed is kept in the host's own store, where no script reaches.

pub mod rules;

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::time::Duration;

use pyreal_automation::script_spells::Kind;
use pyreal_plugin_api::{Limits, Permission, ScriptEngine, Value};
use sha2::{Digest, Sha256};

use crate::storage::PluginFiles;
pub use rules::Ability;

/// The scripts' command: `/lua`.
pub const VERB: &str = "lua";

/// The first label of a running script's id, kept from plugins.
pub const NAMESPACE: &str = "rynthlua";

/// The host's store scope for what the player allowed each script.
pub const SCOPE: &str = "scripts";

/// The events the engine that runs a script takes, beyond the interface's own.
pub(crate) const START: &str = "rynth.start";
pub(crate) const TICK: &str = "rynth.tick";
pub(crate) const EXEC: &str = "rynth.exec";
pub(crate) const STOP: &str = "rynth.stop";
pub(crate) const HUD: &str = "rynth.hud";

/// All scripts' time in one frame together, in milliseconds, as on Windows.
pub const FRAME_MS: f64 = 4.0;
/// The part of it their events may take, so that a flood of events leaves every script its turn.
pub const EVENTS_MS: f64 = 2.0;
/// One script's turn, in milliseconds.
pub const TURN_MS: f64 = 2.0;

/// The console's most lines, as on Windows, and most bytes.
pub const CONSOLE_LINES: usize = 400;
pub const CONSOLE_BYTES: usize = 256 << 10;

/// The most scripts running at once.
pub const MAX_RUNNING: usize = 32;
/// The most commands one script claims, and the most characters of a command's help.
pub const MAX_COMMANDS: usize = 64;
pub const HELP_CHARS: usize = 256;
/// The most huds of one script listed.
pub const MAX_HUDS: usize = 64;
/// The most bytes a script's data folder holds.
pub const DATA_BYTES: u64 = 64 << 20;
/// The most characters of a script's name.
pub const NAME_CHARS: usize = 100;
/// The most bytes of one script's text.
pub const SOURCE_BYTES: usize = 4 << 20;

/// How long, in seconds, after scripts start by themselves they count as started safely.
const SETTLED_SECS: f64 = 5.0;

/// The names code run from the window or `/lua exec` goes by when it is given none.
pub const EDITOR: &str = "editor";
const EXEC_NAME: &str = "exec";

/// A script as the folder lists it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FoundScript {
    pub name: String,
    /// A folder with an `index.lua`, rather than a single file.
    pub folder: bool,
    /// What its `script.json` says of it.
    pub description: String,
    pub author: String,
    pub version: String,
    /// The autostart its `script.json` asks for: only a suggestion.
    pub suggests: Option<Auto>,
}

/// A script's files, by `/`-separated path from its own folder.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScriptFiles {
    /// The file that runs: `index.lua`, or the single file's name.
    pub entry: String,
    pub files: BTreeMap<String, Vec<u8>>,
}

impl ScriptFiles {
    /// The hash the player's yes is for: every file's path and bytes.
    #[must_use]
    pub fn hash(&self) -> String {
        let mut h = Sha256::new();
        for (path, bytes) in &self.files {
            h.update((path.len() as u64).to_le_bytes());
            h.update(path.as_bytes());
            h.update((bytes.len() as u64).to_le_bytes());
            h.update(bytes);
        }
        h.finalize().iter().fold(String::new(), |mut s, b| {
            use std::fmt::Write;
            let _ = write!(s, "{b:02x}");
            s
        })
    }

    fn source(&self) -> &[u8] {
        self.files.get(&self.entry).map_or(&[], Vec::as_slice)
    }
}

/// The scripts folder, as the host reaches it.
pub trait ScriptFolder: std::fmt::Debug {
    /// The scripts there, by name.
    fn list(&mut self) -> Vec<FoundScript>;

    /// One script's files; none when there is no such script.
    fn read(&mut self, name: &str) -> Option<ScriptFiles>;

    /// Write `text` as the script's entry file: a new single file, or the one it has.
    ///
    /// # Errors
    /// It could not be written.
    fn save(&mut self, name: &str, text: &str) -> Result<(), String>;

    /// Set a single-file script aside, where the player can still get it back.
    ///
    /// # Errors
    /// It is a folder, or could not be moved.
    fn delete(&mut self, name: &str) -> Result<(), String>;

    /// The folder on the disk, to show the player.
    fn path(&self) -> Option<std::path::PathBuf> {
        None
    }
}

/// Scripts in memory, for tests.
#[derive(Debug, Clone, Default)]
pub struct MemoryScripts {
    pub scripts: BTreeMap<String, (FoundScript, ScriptFiles)>,
}

impl MemoryScripts {
    /// The same scripts with single-file script `name`.
    #[must_use]
    pub fn with(mut self, name: &str, text: &str) -> Self {
        let _ = self.save(name, text);
        self
    }
}

impl ScriptFolder for MemoryScripts {
    fn list(&mut self) -> Vec<FoundScript> {
        self.scripts.values().map(|(f, _)| f.clone()).collect()
    }

    fn read(&mut self, name: &str) -> Option<ScriptFiles> {
        self.scripts.get(name).map(|(_, f)| f.clone())
    }

    fn save(&mut self, name: &str, text: &str) -> Result<(), String> {
        let (_, files) = self.scripts.entry(name.to_owned()).or_insert_with(|| {
            let found = FoundScript {
                name: name.to_owned(),
                ..FoundScript::default()
            };
            let files = ScriptFiles {
                entry: format!("{name}.lua"),
                files: BTreeMap::new(),
            };
            (found, files)
        });
        files
            .files
            .insert(files.entry.clone(), text.as_bytes().to_vec());
        Ok(())
    }

    fn delete(&mut self, name: &str) -> Result<(), String> {
        self.scripts
            .remove(name)
            .map(|_| ())
            .ok_or_else(|| format!("No script named '{name}'."))
    }
}

/// When a script starts by itself.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Auto {
    #[default]
    Off,
    /// On every character's login.
    Global,
    /// On this character's login.
    Character,
}

impl Auto {
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Off => "none",
            Self::Global => "global",
            Self::Character => "character",
        }
    }

    #[must_use]
    pub fn parse(word: &str) -> Option<Self> {
        [Self::Off, Self::Global, Self::Character]
            .into_iter()
            .find(|a| a.word().eq_ignore_ascii_case(word))
    }
}

/// Whether a script waits for the player's yes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Yes {
    Given,
    /// It never ran here.
    New,
    /// Its files are not the ones the player said yes to.
    Changed,
}

/// One of a script's huds, as the script lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hud {
    pub id: i64,
    pub name: String,
    /// What its title bar shows, where that is not its name.
    pub title: Option<String>,
    pub shown: bool,
    /// It asks for a button on the bar (`ShowInBar`).
    pub bar: bool,
    /// It has no title bar of its own: the host's shows while the pointer is over it.
    pub frameless: bool,
    /// It stays in the game's window (`NoPopOut`).
    pub no_pop_out: bool,
    pub error: Option<String>,
}

/// What a script printed, kept after it stops.
#[derive(Debug, Clone, Default)]
pub struct Console {
    lines: VecDeque<String>,
    bytes: usize,
    /// Raised on every change, so the window rebuilds only then.
    seq: u64,
}

impl Console {
    pub fn print(&mut self, text: &str) {
        self.seq += 1;
        for line in text.split('\n') {
            let line = pyreal_plugin_api::engine::console_line(line.trim_end_matches('\r'));
            self.bytes += line.len();
            self.lines.push_back(line.into_owned());
        }
        while self.lines.len() > CONSOLE_LINES || self.bytes > CONSOLE_BYTES {
            let Some(old) = self.lines.pop_front() else {
                break;
            };
            self.bytes -= old.len();
        }
    }

    pub fn clear(&mut self) {
        self.seq += 1;
        self.lines.clear();
        self.bytes = 0;
    }

    #[must_use]
    pub const fn seq(&self) -> u64 {
        self.seq
    }

    pub fn lines(&self) -> impl DoubleEndedIterator<Item = &str> {
        self.lines.iter().map(String::as_str)
    }

    /// The last line that tells an error.
    #[must_use]
    pub fn last_error(&self) -> Option<&str> {
        self.lines().rev().find(|l| l.starts_with("error"))
    }
}

/// What a slot keeps when it is a script's.
#[derive(Debug, Default)]
pub struct ScriptSlot {
    /// Its name, which is its file's or folder's.
    pub name: String,
    /// What the player ticked for it.
    pub grants: BTreeSet<Ability>,
    /// What it tried this run without the player's tick.
    pub denied: BTreeSet<Ability>,
    pub console: Console,
    /// Why it ended, once it has.
    pub ended: Option<String>,
    /// Its code came from the window or `/lua exec`, not from its file.
    pub transient: bool,
    pub huds: Vec<Hud>,
    /// The huds the player closed that the script has not hidden itself yet.
    pub closed: BTreeSet<i64>,
    /// The huds in windows of their own, out of the game's.
    pub out: BTreeSet<i64>,
    /// The names of those that stood so when it last ran.
    pub kept_out: BTreeSet<String>,
    /// The events only scripts hear that it asked for.
    pub hears: BTreeSet<String>,
    /// The spells it chooses.
    pub chooses: BTreeSet<Kind>,
    /// While it is told of a line the player typed: whether it ate it.
    pub input: Option<bool>,
}

/// The permissions the player's ticks stand for, for the checks plugins' manifests answer.
#[must_use]
pub(crate) fn permissions(grants: &BTreeSet<Ability>) -> BTreeMap<Permission, String> {
    use pyreal_plugin_api::AutoDomain as D;
    let of = |a: Ability| -> &'static [D] {
        match a {
            Ability::Act => &[
                D::Buff,
                D::Combat,
                D::Heal,
                D::Nav,
                D::Loot,
                D::Craft,
                D::Support,
            ],
            Ability::Items => &[D::Trade, D::Vendor],
            Ability::Social => &[D::Social],
            Ability::Talk | Ability::Logout => &[],
        }
    };
    grants
        .iter()
        .flat_map(|a| of(*a))
        .map(|d| (Permission::Auto(*d), "ticked by the player".to_owned()))
        .collect()
}

/// Whether `id` is a script's, never a package of the client's own.
#[must_use]
pub fn is_script(id: &str) -> bool {
    id.strip_prefix(NAMESPACE)
        .is_some_and(|rest| rest.starts_with('.'))
}

/// The id a script named `name` runs under: its name in lower case where that is plain, else what
/// is plain of it and a few digits of the name's hash, so no two names share one.
#[must_use]
pub fn id_of(name: &str) -> String {
    let lower = name.to_lowercase();
    let mut plain: String = lower
        .chars()
        .map(|c| match c {
            'a'..='z' | '0'..='9' => c,
            _ => '-',
        })
        .take(60)
        .collect();
    if !plain.starts_with(|c: char| c.is_ascii_lowercase()) {
        plain.insert_str(0, "s-");
    }
    if plain != lower {
        let digits = Sha256::digest(lower.as_bytes());
        plain = format!(
            "{plain}-{:02x}{:02x}{:02x}{:02x}",
            digits[0], digits[1], digits[2], digits[3]
        );
    }
    format!("{NAMESPACE}.{plain}")
}

/// A script's name as the player wrote it: trimmed, and without its `.lua`.
#[must_use]
pub fn trimmed(name: &str) -> &str {
    let n = name.trim();
    match n.len().checked_sub(4) {
        Some(at) if n.is_char_boundary(at) && n[at..].eq_ignore_ascii_case(".lua") => {
            n[..at].trim_end()
        }
        _ => n,
    }
}

/// Whether `name` can be a script's: a file name on every system, on one plain line.
///
/// # Errors
/// Why it cannot.
pub fn check_name(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("Type a script name first.".to_owned());
    }
    if name.chars().count() > NAME_CHARS {
        return Err(format!("A script name is at most {NAME_CHARS} characters."));
    }
    let odd = |c: char| c.is_control() || r#"/\:*?"<>|"#.contains(c);
    if name.contains(odd)
        || name.starts_with('.')
        || name.ends_with(['.', ' '])
        || name.starts_with(' ')
        || crate::shown::one_line(name, NAME_CHARS) != name
        || crate::automation::dun_routes::reserved_on_windows(name)
    {
        return Err(format!(
            "'{}' can't be a script's name.",
            crate::shown::bounded(name, crate::shown::NAME)
        ));
    }
    Ok(())
}

/// What the player allowed one script.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Allowed {
    /// The hash of the files the player said yes to.
    hash: String,
    grants: BTreeSet<Ability>,
    global: bool,
    /// The characters it starts with, each `server|character`.
    characters: BTreeSet<String>,
    /// Its huds the player put in windows of their own, by name.
    windows: BTreeMap<String, Placed>,
}

/// Where a hud's own window stands.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Placed {
    /// It is in a window of its own now.
    out: bool,
    at: Option<(i32, i32)>,
}

impl Placed {
    fn read(v: &Value) -> Self {
        let n = |key: &str| i32::try_from(v.get(key).as_i64()?).ok();
        Self {
            out: v.get("out").as_bool().unwrap_or(false),
            at: n("x").zip(n("y")),
        }
    }

    fn write(self) -> Value {
        let v = Value::map().with("out", self.out);
        match self.at {
            Some((x, y)) => v.with("x", i64::from(x)).with("y", i64::from(y)),
            None => v,
        }
    }
}

/// Everything the host's store keeps of the scripts, by name in lower case.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Kept {
    scripts: BTreeMap<String, Allowed>,
    /// Scripts were starting by themselves, and nothing said since that they had started.
    starting: bool,
}

impl Kept {
    fn read(text: Option<&str>) -> Self {
        let v = text
            .and_then(|t| Value::from_json(t).ok())
            .unwrap_or_default();
        let words = |v: &Value| -> Vec<String> {
            v.as_list()
                .unwrap_or_default()
                .iter()
                .filter_map(|w| w.as_str().map(str::to_owned))
                .collect()
        };
        let scripts = v.get("scripts").as_map().cloned().unwrap_or_default();
        Self {
            scripts: scripts
                .into_iter()
                .map(|(name, s)| {
                    let allowed = Allowed {
                        hash: s.get("hash").as_str().unwrap_or_default().to_owned(),
                        grants: words(s.get("grants"))
                            .iter()
                            .filter_map(|w| Ability::parse(w))
                            .collect(),
                        global: s.get("global").as_bool().unwrap_or(false),
                        characters: words(s.get("characters")).into_iter().collect(),
                        windows: s
                            .get("windows")
                            .as_map()
                            .into_iter()
                            .flatten()
                            .map(|(name, w)| (name.clone(), Placed::read(w)))
                            .collect(),
                    };
                    (name, allowed)
                })
                .collect(),
            starting: v.get("starting").as_bool().unwrap_or(false),
        }
    }

    fn write(&self) -> String {
        let list = |words: Vec<&str>| Value::List(words.into_iter().map(Value::from).collect());
        let scripts = self
            .scripts
            .iter()
            .map(|(name, a)| {
                let v = Value::map()
                    .with("hash", a.hash.as_str())
                    .with("grants", list(a.grants.iter().map(|g| g.key()).collect()))
                    .with("global", a.global)
                    .with(
                        "characters",
                        list(a.characters.iter().map(String::as_str).collect()),
                    )
                    .with(
                        "windows",
                        Value::Map(
                            a.windows
                                .iter()
                                .map(|(name, w)| (name.clone(), w.write()))
                                .collect(),
                        ),
                    );
                (name.clone(), v)
            })
            .collect();
        Value::map()
            .with("scripts", Value::Map(scripts))
            .with("starting", self.starting)
            .to_json()
    }
}

/// The question before a script's first run, and again once its files change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    pub name: String,
    /// It ran before, with other files.
    pub changed: bool,
    /// What the player ticked for it before.
    pub ticked: BTreeSet<Ability>,
    /// The files the player is asked about.
    hash: String,
}

/// What the player asks of the scripts from the window, done with the next frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScriptAsk {
    Start(String),
    Stop(String),
    StopAll,
    Autostart(String, Auto),
    /// Run a line in a running script, or on its own where that one does not run.
    Exec(String, String),
    /// Run the editor's text as a script of this name.
    Run {
        name: String,
        code: String,
    },
    Save {
        name: String,
        code: String,
    },
    Delete(String),
    ClearConsole(String),
    /// The question's Run, with what is ticked.
    Allow(BTreeSet<Ability>),
    /// The question's Not now.
    Refuse,
    /// Tick or untick one thing for a script.
    Grant(String, Ability, bool),
    /// Show or hide a script's hud, by its number.
    ShowHud(String, i64, bool),
    /// Read the folder again.
    Refresh,
}

/// One script as the window lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptRow {
    pub name: String,
    /// The file or folder it is, none for code run from the window or `/lua exec`.
    pub found: Option<FoundScript>,
    pub running: bool,
    /// The running code is not its file's.
    pub transient: bool,
    pub auto: Auto,
    pub yes: Yes,
    /// Why it last ended, and the last error it told.
    pub ended: Option<String>,
    pub error: Option<String>,
    pub grants: BTreeSet<Ability>,
    pub denied: BTreeSet<Ability>,
    pub huds: Vec<Hud>,
    pub console_seq: u64,
}

/// A script that is not running any more.
#[derive(Debug, Default)]
pub(crate) struct Past {
    pub name: String,
    pub console: Console,
    pub ended: Option<String>,
    pub denied: BTreeSet<Ability>,
}

/// The scripts, apart from the slots of those running.
#[derive(Debug)]
pub(crate) struct Scripts {
    pub engine: Box<dyn ScriptEngine>,
    pub folder: Box<dyn ScriptFolder>,
    pub files: Box<dyn PluginFiles>,
    pub found: Vec<FoundScript>,
    /// The hash of each found script's files as last read, by name in lower case.
    pub hashes: BTreeMap<String, String>,
    kept: Kept,
    pub past: BTreeMap<String, Past>,
    pub asks: Vec<ScriptAsk>,
    pub question: Option<Question>,
    /// The window is to open: a question waits in it.
    pub open_window: bool,
    /// What the window tells the player of the last thing asked, and whether it is an error.
    pub said: Option<(String, bool)>,
    /// `/lua` lines typed this frame.
    pub lines: Vec<String>,
    pub login: bool,
    pub logout: bool,
    /// When the scripts started by themselves count as started.
    pub settles: Option<f64>,
    /// The last launch did not live through its scripts' start.
    pub crashed: bool,
    pub rotation: usize,
    /// A trade was open at the last frame.
    pub trading: bool,
    /// All scripts' time this frame.
    pub spent: Duration,
}

impl Scripts {
    pub fn new(
        engine: Box<dyn ScriptEngine>,
        folder: Box<dyn ScriptFolder>,
        files: Box<dyn PluginFiles>,
        kept: Option<&str>,
    ) -> Self {
        let kept = Kept::read(kept);
        let mut s = Self {
            engine,
            folder,
            files,
            found: Vec::new(),
            hashes: BTreeMap::new(),
            crashed: kept.starting,
            kept,
            past: BTreeMap::new(),
            asks: Vec::new(),
            question: None,
            open_window: false,
            said: None,
            lines: Vec::new(),
            login: false,
            logout: false,
            settles: None,
            rotation: 0,
            trading: false,
            spent: Duration::ZERO,
        };
        s.refresh();
        s
    }

    /// The limits of one script's VM.
    pub fn limits() -> Limits {
        Limits {
            call_budget_ms: TURN_MS,
            ..Limits::default()
        }
    }

    pub fn kept(&self) -> String {
        self.kept.write()
    }

    /// Read the folder again.
    pub fn refresh(&mut self) {
        let mut found = self.folder.list();
        found.retain(|f| check_name(&f.name).is_ok());
        found.sort_by_key(|f| f.name.to_lowercase());
        found.dedup_by_key(|f| f.name.to_lowercase());
        self.hashes = found
            .iter()
            .filter_map(|f| {
                let files = self.folder.read(&f.name)?;
                Some((f.name.to_lowercase(), files.hash()))
            })
            .collect();
        self.found = found;
    }

    /// The found script the player means by `name`.
    pub fn find(&self, name: &str) -> Option<&FoundScript> {
        let key = trimmed(name).to_lowercase();
        self.found.iter().find(|f| f.name.to_lowercase() == key)
    }

    fn allowed(&self, name: &str) -> Option<&Allowed> {
        self.kept.scripts.get(&name.to_lowercase())
    }

    fn allowed_mut(&mut self, name: &str) -> &mut Allowed {
        self.kept.scripts.entry(name.to_lowercase()).or_default()
    }

    /// Whether the player said yes to files of `hash` as script `name`.
    pub fn yes(&self, name: &str, hash: &str) -> Yes {
        match self.allowed(name) {
            Some(a) if !a.hash.is_empty() && a.hash == hash => Yes::Given,
            Some(a) if !a.hash.is_empty() => Yes::Changed,
            _ => Yes::New,
        }
    }

    pub fn grants(&self, name: &str) -> BTreeSet<Ability> {
        self.allowed(name)
            .map(|a| a.grants.clone())
            .unwrap_or_default()
    }

    /// Ask the player about script `name`, whose files are `files`.
    pub fn ask(&mut self, name: &str, files: &ScriptFiles) {
        let hash = files.hash();
        self.question = Some(Question {
            changed: self.yes(name, &hash) == Yes::Changed,
            ticked: self.grants(name),
            name: name.to_owned(),
            hash,
        });
        self.open_window = true;
    }

    /// The player's yes to the question, with `ticked`: the script to start, unless its files are
    /// no longer the ones asked about.
    pub fn allow(&mut self, ticked: BTreeSet<Ability>) -> Option<String> {
        let q = self.question.take()?;
        let files = self.folder.read(&q.name)?;
        if files.hash() != q.hash {
            self.ask(&q.name, &files);
            return None;
        }
        let a = self.allowed_mut(&q.name);
        a.hash = q.hash;
        a.grants = ticked;
        Some(q.name)
    }

    pub fn set_grant(&mut self, name: &str, ability: Ability, on: bool) -> BTreeSet<Ability> {
        let a = self.allowed_mut(name);
        if on {
            a.grants.insert(ability);
        } else {
            a.grants.remove(&ability);
        }
        a.grants.clone()
    }

    /// The player's own words are saved as `name`: their yes to the script as it was is one to it
    /// as it is now.
    pub fn save(&mut self, name: &str, code: &str) -> Result<String, String> {
        let name = trimmed(name).to_owned();
        check_name(&name)?;
        if code.len() > SOURCE_BYTES {
            return Err("The script is too long to save.".to_owned());
        }
        let name = self.find(&name).map_or(name, |f| f.name.clone());
        let before = self.folder.read(&name);
        let known = before
            .as_ref()
            .is_none_or(|f| self.yes(&name, &f.hash()) == Yes::Given);
        self.folder.save(&name, code)?;
        self.refresh();
        if known {
            if let Some(hash) = self.hashes.get(&name.to_lowercase()).cloned() {
                if before.is_none() {
                    // A name used before by a script since gone brings none of its ticks.
                    self.kept.scripts.remove(&name.to_lowercase());
                }
                self.allowed_mut(&name).hash = hash;
            }
        }
        Ok(name)
    }

    pub fn auto(&self, name: &str, character: Option<&str>) -> Auto {
        match self.allowed(name) {
            Some(a) if a.global => Auto::Global,
            Some(a) if character.is_some_and(|c| a.characters.contains(c)) => Auto::Character,
            _ => Auto::Off,
        }
    }

    pub fn set_auto(
        &mut self,
        name: &str,
        auto: Auto,
        character: Option<&str>,
    ) -> Result<(), String> {
        if auto == Auto::Character && character.is_none() {
            return Err("Log in first: this is for one character.".to_owned());
        }
        let a = self.allowed_mut(name);
        a.global = auto == Auto::Global;
        if let Some(c) = character {
            if auto == Auto::Character {
                a.characters.insert(c.to_owned());
            } else {
                a.characters.remove(c);
            }
        }
        Ok(())
    }

    /// The huds of script `name` that stand in windows of their own.
    pub fn huds_out(&self, name: &str) -> BTreeSet<String> {
        let windows = self.allowed(name).into_iter().flat_map(|a| &a.windows);
        windows
            .filter(|(_, w)| w.out)
            .map(|(n, _)| n.clone())
            .collect()
    }

    /// Where hud `hud` of script `name` stood in a window of its own.
    pub fn hud_place(&self, name: &str, hud: &str) -> Option<(i32, i32)> {
        self.allowed(name)?.windows.get(hud)?.at
    }

    /// Hud `hud` of script `name` as the player has it: in a window of its own or not, and where.
    pub fn place_hud(&mut self, name: &str, hud: &str, out: bool, at: Option<(i32, i32)>) {
        let windows = &mut self.allowed_mut(name).windows;
        if windows.len() >= MAX_HUDS && !windows.contains_key(hud) {
            return;
        }
        let w = windows.entry(hud.to_owned()).or_default();
        *w = Placed {
            out,
            at: at.or(w.at),
        };
    }

    /// Mark that scripts start by themselves now, or that they lived through it.
    pub fn set_starting(&mut self, on: bool) {
        self.kept.starting = on;
    }
}

/// The package a script's slot holds, and its manifest.
pub(crate) fn package(
    name: &str,
    found: Option<&FoundScript>,
    files: ScriptFiles,
    grants: &BTreeSet<Ability>,
) -> Option<(pyreal_plugin_api::Manifest, crate::Package)> {
    let toml = format!(
        "id = \"{}\"\nname = \"script\"\nversion = \"1.0.0\"\napi = \"{}\"\n\
         contexts = [\"world\", \"pregame\", \"chargen\"]\n",
        id_of(name),
        pyreal_plugin_api::ApiVersion::CURRENT,
    );
    let mut manifest = crate::Package {
        origin: name.to_owned(),
        files: [
            ("plugin.toml".to_owned(), toml.into_bytes()),
            ("main.lua".to_owned(), Vec::new()),
        ]
        .into(),
    }
    .host_manifest()
    .ok()?;
    manifest.name = name.to_owned();
    manifest.entry.clone_from(&files.entry);
    manifest.permissions = permissions(grants);
    if let Some(f) = found {
        manifest.description = crate::shown::bounded(&f.description, crate::shown::LINE);
        if !f.author.is_empty() {
            manifest.authors = vec![crate::shown::bounded(&f.author, crate::shown::NAME)];
        }
        if let Some(v) = pyreal_plugin_api::manifest::PluginVersion::parse(&f.version) {
            manifest.version = v;
        }
    }
    let package = crate::Package {
        origin: name.to_owned(),
        files: files.files,
    };
    Some((manifest, package))
}

pub(crate) mod events;
mod run;
pub mod windows;
pub use run::ScriptsView;
pub use windows::{HudOf, ScriptPopout, ScriptStrip, STRIP};
