//! Where the engine keeps its settings: RynthSuite's folder, one folder per server in it.
//!
//! ```text
//! <suite>/                         C:\Games\Pyreal\RynthSuite, or where [`super::suite`] says
//!   defaults.toml                  what a character with no file of its own starts from (shared)
//!   old/                           the files of earlier versions, moved aside once read (shared)
//!   HazardTextures.txt             the lava and acid floor pictures, as RynthAi keeps it (shared)
//!   DungeonHazards/XXXX.txt        each dungeon's hazard cells, as RynthAi keeps them (shared)
//!   <ServerName>/                  one server; every folder below is made at login
//!     Character/<name>.toml        one character's settings, chosen lists and kept switches
//!     Character/Profiles/          named settings profiles, each with a Deleted/
//!     Character/Lists/<kind>/      the lists the settings name (monsters, heal)
//!     Meta/                        metas, *.met and *.af, as other tools write them
//!     Nav/                         routes, *.nav, as other tools write them
//!     Layout/                      named layouts, each with a Deleted/
//!     Loot/                        loot profiles, *.utl, as other tools write them
//!     Buffs/<name>.toml            the buff profiles (the `buff-profiles` list)
//!     AutoTrade/                   AutoTrade's profiles and auto-accept lists
//!     AutoVendor/                  AutoVendor's loot profiles, *.utl, one per vendor
//! ```
//!
//! `<ServerName>` is the world's name as the server gave it, made safe as one folder name
//! ([`safe_name`]). Where `<suite>` is, and how the files of the earlier `automation/` folder come
//! across once, is [`super::suite`].
//!
//! Each save keeps the file it writes over as `<file>.bak`, and the first of a day as
//! `<file>.yyyy-MM-dd.bak`, the last [`DAILY_KEPT`] days of them, as RynthAi does. A file cut off
//! or emptied goes back to its `.bak`.
//!
//! Every TOML file starts with `format = 1`. A file of a newer format is refused with a line
//! saying so, and never written over. A character's file has a table per feature, named after the
//! file earlier versions kept it in (`auto-combat.toml` is `[auto_combat]`), so the feature reads
//! it as it read that file; the keys that are lists ([`LIST_KEYS`]) live in the list the
//! character's `[lists]` table names (`default` when it names none).

use crate::trace::cat_log;
use pyreal_plugin_api::LogCat;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use pyreal_client_runtime::platform::files;

/// The format of every file this version writes.
pub const FORMAT: i64 = 1;

/// The most bytes a settings file read here may hold.
pub const MAX_BYTES: usize = 1 << 20;

/// A key of a feature's table kept in a shared list: the feature's table, the key, and the list's
/// kind (its folder under `Character/Lists/`, the buff profiles' being `Buffs/`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ListKey {
    pub section: &'static str,
    pub key: &'static str,
    pub kind: &'static str,
}

/// The keys kept in shared lists.
pub const LIST_KEYS: &[ListKey] = &[
    ListKey {
        section: "auto_combat",
        key: "monster",
        kind: "monsters",
    },
    ListKey {
        section: "auto_buff",
        key: "profiles",
        kind: "buff-profiles",
    },
    ListKey {
        section: "auto_buff",
        key: "extra",
        kind: "buff-profiles",
    },
    ListKey {
        section: "auto_buff",
        key: "skip",
        kind: "buff-profiles",
    },
    ListKey {
        section: "auto_heal",
        key: "methods",
        kind: "heal",
    },
    ListKey {
        section: "auto_heal",
        key: "item",
        kind: "heal",
    },
];

/// The list kinds, in the order the files are written.
pub const LIST_KINDS: [&str; 3] = ["monsters", "buff-profiles", "heal"];

/// The list a character uses when its file names none.
pub const DEFAULT_LIST: &str = "default";

/// A name made safe as one file or folder name: letters, digits, spaces, `-`, `_` and `'` kept,
/// anything else (a path's separators and dots among them) made `_`, at most 64 characters, never
/// empty.
#[must_use]
pub fn safe_name(name: &str) -> String {
    let out: String = name
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(64)
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '\'') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let out = out.trim().to_owned();
    if out.is_empty() {
        "_".to_owned()
    } else {
        out
    }
}

/// A feature's table name for the file earlier versions kept it in: `auto-combat.toml` is
/// `auto_combat`.
#[must_use]
pub fn section_of(file: &str) -> String {
    file.trim_end_matches(".toml").replace('-', "_")
}

/// A settings file's text read: its table without `format`, or why it is refused.
///
/// # Errors
/// It does not read as TOML, holds no `format`, or its format is newer than [`FORMAT`].
pub fn read_doc(text: &str) -> Result<toml::Table, String> {
    let mut doc: toml::Table = text
        .parse()
        .map_err(|e| format!("could not read it: {e}"))?;
    match doc.remove("format") {
        Some(toml::Value::Integer(f)) if f > FORMAT => Err(format!(
            "it was written by a newer Pyreal (format {f}); this version reads format {FORMAT}"
        )),
        Some(toml::Value::Integer(f)) if f >= 1 => Ok(doc),
        Some(_) => Err("its format line is not a number from 1 up".into()),
        None => Err("it has no format line".into()),
    }
}

/// A table as a settings file's text, `format = 1` first.
#[must_use]
pub fn write_doc(doc: &toml::Table) -> String {
    let body = toml::to_string(doc).unwrap_or_default();
    format!(
        "format = {FORMAT}\n{}{body}",
        if body.is_empty() { "" } else { "\n" }
    )
}

/// The folders of a server, made at login: the settings of a character, the files the features
/// read, and the two RynthSuite's trade and vendor keep theirs in.
pub const CHARACTER: &str = "Character";
pub const META: &str = "Meta";
pub const NAV: &str = "Nav";
pub const LAYOUT: &str = "Layout";
pub const LOOT: &str = "Loot";
pub const BUFFS: &str = "Buffs";
pub const AUTO_TRADE: &str = "AutoTrade";
pub const AUTO_VENDOR: &str = "AutoVendor";
/// RynthAi's hazard files, shared by every server and named as RynthAi names them in its own
/// folder, so the files a player has carry over.
pub const HAZARD_TEXTURES: &str = "HazardTextures.txt";
pub const DUNGEON_HAZARDS: &str = "DungeonHazards";
/// Inside `Character/`: the named settings profiles, and the lists its settings name.
pub const PROFILES: &str = "Profiles";
pub const LISTS: &str = "Lists";
/// The list kind kept in `Buffs/` rather than under `Character/Lists/`.
pub const BUFF_KIND: &str = "buff-profiles";

/// One character's place in the suite folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Files {
    /// The suite folder, where each server's folder goes and what servers share is kept.
    pub root: PathBuf,
    pub world: String,
    pub character: String,
    /// The settings folder, where the logs are; unknown for a `Files` built on a folder alone, which
    /// then takes the suite folder's parent for it.
    pub settings: Option<PathBuf>,
}

impl Files {
    #[must_use]
    pub fn new(root: &Path, world: &str, character: &str) -> Self {
        Self {
            root: root.to_owned(),
            world: world.to_owned(),
            character: character.to_owned(),
            settings: None,
        }
    }

    /// The same, the logs being in the settings folder `dir`.
    #[must_use]
    pub fn with_settings(mut self, dir: &Path) -> Self {
        self.settings = Some(dir.to_owned());
        self
    }

    /// The settings folder, where the logs are.
    #[must_use]
    pub fn settings_dir(&self) -> Option<&Path> {
        self.settings.as_deref().or_else(|| self.root.parent())
    }

    /// The server's folder in the suite.
    #[must_use]
    pub fn server_dir(&self) -> PathBuf {
        self.root.join(safe_name(&self.world))
    }

    /// `Character/`: the characters' settings.
    #[must_use]
    pub fn character_dir(&self) -> PathBuf {
        self.server_dir().join(CHARACTER)
    }

    #[must_use]
    pub fn character_path(&self) -> PathBuf {
        self.character_dir()
            .join(format!("{}.toml", safe_name(&self.character)))
    }

    /// What the character's attack spells were learned to do to each monster, for the kill shot.
    #[must_use]
    pub fn damage_book_path(&self) -> PathBuf {
        self.character_dir()
            .join(format!("{} damage.txt", safe_name(&self.character)))
    }

    #[must_use]
    pub fn defaults_path(&self) -> PathBuf {
        self.root.join("defaults.toml")
    }

    /// The folder of the lists of `kind`: the buff profiles' own, else a folder of the kind under
    /// `Character/Lists/`.
    #[must_use]
    pub fn lists_dir(&self, kind: &str) -> PathBuf {
        if kind == BUFF_KIND {
            self.buffs_dir()
        } else {
            self.character_dir().join(LISTS).join(kind)
        }
    }

    #[must_use]
    pub fn list_path(&self, kind: &str, name: &str) -> PathBuf {
        self.lists_dir(kind)
            .join(format!("{}.toml", safe_name(name)))
    }

    /// `Character/Profiles/`: the named settings profiles.
    #[must_use]
    pub fn profiles_dir(&self) -> PathBuf {
        self.character_dir().join(PROFILES)
    }

    /// `Layout/`: the named layouts.
    #[must_use]
    pub fn layouts_dir(&self) -> PathBuf {
        self.server_dir().join(LAYOUT)
    }

    #[must_use]
    pub fn loot_dir(&self) -> PathBuf {
        self.server_dir().join(LOOT)
    }

    #[must_use]
    pub fn routes_dir(&self) -> PathBuf {
        self.server_dir().join(NAV)
    }

    /// `HazardTextures.txt`: the lava and acid floor pictures, for every server.
    #[must_use]
    pub fn hazard_textures_path(&self) -> PathBuf {
        self.root.join(HAZARD_TEXTURES)
    }

    /// `DungeonHazards/`: each dungeon's hazard cells, for every server.
    #[must_use]
    pub fn dungeon_hazards_dir(&self) -> PathBuf {
        self.root.join(DUNGEON_HAZARDS)
    }

    #[must_use]
    pub fn metas_dir(&self) -> PathBuf {
        self.server_dir().join(META)
    }

    /// `Buffs/`: the buff profiles.
    #[must_use]
    pub fn buffs_dir(&self) -> PathBuf {
        self.server_dir().join(BUFFS)
    }

    /// `AutoTrade/`: the trade's files.
    #[must_use]
    pub fn trade_dir(&self) -> PathBuf {
        self.server_dir().join(AUTO_TRADE)
    }

    /// `AutoVendor/`: the vendor's files.
    #[must_use]
    pub fn vendor_dir(&self) -> PathBuf {
        self.server_dir().join(AUTO_VENDOR)
    }

    #[must_use]
    pub fn old_dir(&self) -> PathBuf {
        self.root.join("old")
    }

    /// Every folder the server has, made at login.
    #[must_use]
    pub fn tree(&self) -> Vec<PathBuf> {
        let mut dirs = vec![
            self.character_dir(),
            self.profiles_dir(),
            self.character_dir().join(LISTS),
            self.metas_dir(),
            self.routes_dir(),
            self.layouts_dir(),
            self.loot_dir(),
            self.buffs_dir(),
            self.trade_dir(),
            self.vendor_dir(),
        ];
        dirs.extend(LIST_KINDS.iter().map(|k| self.lists_dir(k)));
        dirs.sort();
        dirs.dedup();
        dirs
    }

    /// Make the suite folder and the server's folders, those there already left as they are: a line
    /// for each folder that could not be made (the engine then runs without it, and writes of
    /// its files say why they failed).
    pub fn make_tree(&self) -> Vec<String> {
        let mut failed = Vec::new();
        for d in std::iter::once(self.server_dir()).chain(self.tree()) {
            if let Err(e) = files::make_dirs(&d) {
                cat_log!(
                    warn,
                    "automation",
                    LogCat::General,
                    "{} was not made: {e}",
                    d.display()
                );
                failed.push(format!("{} could not be made: {e}", d.display()));
            }
        }
        failed
    }

    /// The character's settings: its file, else the defaults, with the lists they name, and a
    /// line for each file refused.
    #[must_use]
    pub fn load(&self) -> Doc {
        let mut doc = Doc::default();
        let own = self.character_path();
        let from = if files::exists(&own) {
            own
        } else {
            self.defaults_path()
        };
        if let Some(t) = doc.read_mended(&from) {
            doc.character = t;
        }
        for kind in LIST_KINDS {
            let name = doc.list_name(kind);
            let path = self.list_path(kind, &name);
            let read = doc.read_mended(&path);
            if !doc.refused.iter().any(|(r, _)| *r == path) {
                let seen = read.clone().unwrap_or_default();
                doc.seen.insert(kind.to_owned(), (path, seen));
            }
            if let Some(t) = read {
                doc.lists.insert(kind.to_owned(), t);
            }
        }
        doc
    }
}

/// A character's settings as read: its table, the lists it uses, and the files refused, which
/// are never written over.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Doc {
    pub character: toml::Table,
    /// Each list used, by kind.
    pub lists: BTreeMap<String, toml::Table>,
    /// The files refused, with why.
    pub refused: Vec<(PathBuf, String)>,
    /// Each list as this client last read or wrote it, with its file: what it changed since.
    seen: BTreeMap<String, (PathBuf, toml::Table)>,
    /// A line for each damaged file its backup copy took the place of.
    pub restored: Vec<String>,
    /// The day for the daily copies, as `yyyy-MM-dd`; none is made without it.
    pub today: Option<String>,
}

/// The copy of a file as it was before the last save (RynthAi's BackupSuffix).
const BACKUP: &str = ".bak";
/// Daily copies kept of each file.
pub const DAILY_KEPT: usize = 7;

/// `path` with `suffix` after its whole name.
fn beside(path: &Path, suffix: &str) -> PathBuf {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    path.with_file_name(format!("{name}{suffix}"))
}

/// Keep `path` as it is before `text` is written over it: the save before, and the first of
/// `today`. A copy that fails never stops the save.
fn keep_copies(path: &Path, text: &str, today: Option<&str>) {
    let Ok(was) = files::read(path) else {
        return;
    };
    if was == text.as_bytes() {
        return;
    }
    let _ = files::write(&beside(path, BACKUP), &was);
    let Some(daily) = today.map(|d| beside(path, &format!(".{d}{BACKUP}"))) else {
        return;
    };
    if files::exists(&daily) {
        return;
    }
    let _ = files::write(&daily, &was);
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let mut days: Vec<PathBuf> = path
        .parent()
        .and_then(|d| files::list(d).ok())
        .unwrap_or_default()
        .into_iter()
        .filter(|p| {
            let n = p.file_name().unwrap_or_default().to_string_lossy();
            n.strip_prefix(&format!("{name}."))
                .and_then(|n| n.strip_suffix(BACKUP))
                .is_some_and(is_day)
        })
        .collect();
    days.sort();
    let over = days.len().saturating_sub(DAILY_KEPT);
    for p in &days[..over] {
        let _ = files::remove_file(p);
    }
}

/// Whether `s` is a day as `yyyy-MM-dd`.
fn is_day(s: &str) -> bool {
    s.len() == 10
        && s.char_indices().all(|(i, c)| match i {
            4 | 7 => c == '-',
            _ => c.is_ascii_digit(),
        })
}

impl Doc {
    /// `path`'s table, a file cut off or emptied going back to its backup copy first, with the
    /// damaged one kept beside it.
    fn read_mended(&mut self, path: &Path) -> Option<toml::Table> {
        let damaged = files::read(path)
            .ok()
            .filter(|b| b.len() <= MAX_BYTES)
            .is_some_and(|b| {
                let text = String::from_utf8_lossy(&b).into_owned();
                text.trim().is_empty() || text.parse::<toml::Table>().is_err()
            });
        if damaged {
            let copy = files::read(&beside(path, BACKUP))
                .ok()
                .filter(|b| read_doc(&String::from_utf8_lossy(b)).is_ok());
            if let Some(copy) = copy {
                keep_damaged(path);
                if write_file(path, &copy).is_ok() {
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    self.restored.push(format!(
                        "Your settings file {name} could not be read, so its backup copy was put back."
                    ));
                }
            }
        }
        self.read(path)
    }

    /// `path`'s table when it is there and reads; a refusal is noted.
    fn read(&mut self, path: &Path) -> Option<toml::Table> {
        if !files::exists(path) {
            return None;
        }
        let text = match files::read(path) {
            Ok(b) if b.len() > MAX_BYTES => {
                self.refuse(path, format!("it is over {} bytes", MAX_BYTES));
                return None;
            }
            Ok(b) => String::from_utf8_lossy(&b).into_owned(),
            Err(e) => {
                self.refuse(path, format!("it could not be read: {e}"));
                return None;
            }
        };
        match read_doc(&text) {
            Ok(t) => Some(t),
            Err(why) => {
                self.refuse(path, why);
                None
            }
        }
    }

    fn refuse(&mut self, path: &Path, why: String) {
        cat_log!(
            warn,
            "automation",
            LogCat::General,
            "{} was not read: {why}",
            path.display()
        );
        self.refused.push((path.to_owned(), why));
    }

    /// The lines saying which files were refused and why.
    #[must_use]
    pub fn refusals(&self) -> Vec<String> {
        self.refused
            .iter()
            .map(|(p, why)| {
                let name = p
                    .file_name()
                    .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                format!("{name} was not read: {why}.")
            })
            .collect()
    }

    /// The name of the list of `kind` the character uses.
    #[must_use]
    pub fn list_name(&self, kind: &str) -> String {
        self.character
            .get("lists")
            .and_then(toml::Value::as_table)
            .and_then(|t| t.get(kind))
            .and_then(toml::Value::as_str)
            .filter(|n| !n.trim().is_empty())
            .map_or_else(|| DEFAULT_LIST.to_owned(), str::to_owned)
    }

    /// A feature's table with its list keys filled from the lists.
    #[must_use]
    pub fn section(&self, section: &str) -> toml::Table {
        let mut t = self
            .character
            .get(section)
            .and_then(toml::Value::as_table)
            .cloned()
            .unwrap_or_default();
        for k in LIST_KEYS.iter().filter(|k| k.section == section) {
            if let Some(v) = self.lists.get(k.kind).and_then(|l| l.get(k.key)) {
                t.insert(k.key.to_owned(), v.clone());
            }
        }
        t
    }

    /// A feature's settings as the text of the file earlier versions kept them in.
    #[must_use]
    pub fn feature_text(&self, file: &str) -> String {
        toml::to_string(&self.section(&section_of(file))).unwrap_or_default()
    }

    /// Set a feature's table, its list keys going to the lists.
    pub fn set_section(&mut self, section: &str, mut table: toml::Table) {
        for k in LIST_KEYS.iter().filter(|k| k.section == section) {
            let list = self.lists.entry(k.kind.to_owned()).or_default();
            match table.remove(k.key) {
                Some(v) => {
                    list.insert(k.key.to_owned(), v);
                }
                None => {
                    list.remove(k.key);
                }
            }
        }
        if table.is_empty() {
            self.character.remove(section);
        } else {
            self.character.insert(section.to_owned(), table.into());
        }
    }

    /// Set a feature's settings from the text of its earlier file.
    ///
    /// # Errors
    /// The text does not read as TOML.
    pub fn set_feature_text(&mut self, file: &str, text: &str) -> Result<(), String> {
        let t: toml::Table = text.parse().map_err(|e| format!("{file}: {e}"))?;
        self.set_section(&section_of(file), t);
        Ok(())
    }

    /// The `[kept.<name>]` table: what a feature keeps per character between logins.
    #[must_use]
    pub fn kept(&self, name: &str) -> toml::Table {
        self.character
            .get("kept")
            .and_then(toml::Value::as_table)
            .and_then(|t| t.get(name))
            .and_then(toml::Value::as_table)
            .cloned()
            .unwrap_or_default()
    }

    pub fn set_kept(&mut self, name: &str, table: toml::Table) {
        let kept = self
            .character
            .entry("kept")
            .or_insert_with(|| toml::Table::new().into());
        if let Some(k) = kept.as_table_mut() {
            k.insert(name.to_owned(), table.into());
        }
    }

    /// Write the character's file and the lists it uses that this client changed: each file
    /// written, or why none was. A changed list is read again first and only the keys this client
    /// changed are written over, so another client's edits to the same list are kept.
    ///
    /// # Errors
    /// A file refused when it was read (written by a newer Pyreal, say) is not written over; or
    /// a file could not be written.
    pub fn save(&mut self, f: &Files) -> Result<Vec<PathBuf>, String> {
        let mut out = vec![(f.character_path(), write_doc(&self.character))];
        let mut seen = Vec::new();
        for kind in LIST_KINDS {
            let Some(l) = self.lists.get(kind) else {
                continue;
            };
            let p = f.list_path(kind, &self.list_name(kind));
            let base = self.seen.get(kind).filter(|(at, _)| *at == p).map(|s| &s.1);
            if base == Some(l) {
                continue;
            }
            let table = match base {
                Some(base) if files::exists(&p) => merge_list(&p, base, l)?,
                _ => l.clone(),
            };
            out.push((p.clone(), write_doc(&table)));
            seen.push((kind.to_owned(), (p, l.clone())));
        }
        for (p, _) in &out {
            if let Some((_, why)) = self.refused.iter().find(|(r, _)| r == p) {
                return Err(format!(
                    "{} was not written over: {why}",
                    p.file_name().unwrap_or_default().to_string_lossy()
                ));
            }
        }
        let mut written = Vec::new();
        for (p, text) in out {
            keep_copies(&p, &text, self.today.as_deref());
            write_file(&p, text.as_bytes())?;
            written.push(p);
        }
        self.seen.extend(seen);
        Ok(written)
    }
}

/// The list at `path` as it is now, with the keys `ours` changed from `base` put in.
///
/// # Errors
/// The file is there and is refused (another client's newer Pyreal wrote it, say).
fn merge_list(path: &Path, base: &toml::Table, ours: &toml::Table) -> Result<toml::Table, String> {
    let mut scratch = Doc::default();
    let mut now = scratch.read(path).unwrap_or_default();
    if let Some((_, why)) = scratch.refused.first() {
        return Err(format!(
            "{} was not written over: {why}",
            path.file_name().unwrap_or_default().to_string_lossy()
        ));
    }
    for k in base.keys().chain(ours.keys()) {
        if base.get(k) != ours.get(k) {
            match ours.get(k) {
                Some(v) => now.insert(k.clone(), v.clone()),
                None => now.remove(k),
            };
        }
    }
    Ok(now)
}

/// Keep a copy of `path`, which did not read and is written over later, beside it as
/// `<name>.damaged`. An earlier copy stays; the same file is kept once.
pub fn keep_damaged(path: &Path) {
    let Ok(bytes) = files::read(path) else {
        return;
    };
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    for n in 1..100 {
        let to = path.with_file_name(if n == 1 {
            format!("{name}.damaged")
        } else {
            format!("{name}.damaged ({n})")
        });
        match files::read(&to) {
            Ok(b) if b == bytes => return,
            Ok(_) => {}
            Err(_) => {
                if let Err(e) = write_file(&to, &bytes) {
                    cat_log!(
                        warn,
                        "automation",
                        LogCat::General,
                        "{name}'s copy was not kept: {e}"
                    );
                }
                return;
            }
        }
    }
}

/// Write `bytes` to `path`, making its folder first.
///
/// # Errors
/// The folder or the file could not be written.
pub fn write_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        files::make_dirs(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    files::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

/// Earlier versions' loose files in the suite folder (copied there from `automation/`) moved into this layout, once: the settings files
/// (`auto-buff.toml` and the rest, shared by every character) become `defaults.toml` and the
/// default lists, loot profiles go to `Loot/` and routes to `Nav/`. The old files are moved to
/// `old/`. Answers a line for each thing done or refused.
pub fn migrate(f: &Files) -> Vec<String> {
    let mut lines = Vec::new();
    let Ok(entries) = files::list(&f.root) else {
        return lines;
    };
    let mut entries: Vec<PathBuf> = entries.into_iter().filter(|p| files::is_file(p)).collect();
    entries.sort();
    let name_of = |p: &Path| {
        p.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    let ext = |p: &Path| {
        p.extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default()
    };
    // Loot profiles and routes, by their kind.
    for p in &entries {
        let to = match ext(p).as_str() {
            "utl" => f.loot_dir(),
            "nav" => f.routes_dir(),
            _ => continue,
        };
        if let Err(e) = move_file(p, &to.join(name_of(p))) {
            lines.push(format!("{} was not moved: {e}", name_of(p)));
        }
    }
    // The settings files, into the defaults (once).
    let old: Vec<&PathBuf> = entries
        .iter()
        .filter(|p| ext(p) == "toml" && name_of(p) != "defaults.toml")
        .collect();
    if !old.is_empty() && !files::exists(&f.defaults_path()) {
        let mut doc = Doc::default();
        let mut moved = Vec::new();
        for p in old {
            let name = name_of(p);
            let text = files::read(p).map(|b| String::from_utf8_lossy(&b).into_owned());
            match text
                .map_err(|e| e.to_string())
                .and_then(|t| t.parse::<toml::Table>().map_err(|e| e.to_string()))
            {
                Ok(t) => {
                    doc.set_section(&section_of(&name), t);
                    moved.push(name.clone());
                }
                Err(e) => lines.push(format!(
                    "{name} could not be read, so it was moved aside: {e}"
                )),
            }
            let _ = move_file(p, &f.old_dir().join(&name));
        }
        doc.lists.retain(|_, l| !l.is_empty());
        let mut out = vec![(f.defaults_path(), write_doc(&doc.character))];
        for (kind, l) in &doc.lists {
            out.push((f.list_path(kind, DEFAULT_LIST), write_doc(l)));
        }
        for (p, text) in out {
            if let Err(e) = write_file(&p, text.as_bytes()) {
                lines.push(format!("the new settings were not written: {e}"));
            }
        }
        if !moved.is_empty() {
            lines.push(format!(
                "{} moved into defaults.toml and the lists",
                moved.join(", ")
            ));
        }
    }
    for l in &lines {
        cat_log!(info, "automation", LogCat::General, "automation files: {l}");
    }
    lines
}

/// Move `from` to `to`, keeping one already there.
fn move_file(from: &Path, to: &Path) -> Result<(), String> {
    if files::exists(to) {
        let stem = to
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let ext = to
            .extension()
            .map(|e| format!(".{}", e.to_string_lossy()))
            .unwrap_or_default();
        let other = (2..100)
            .map(|n| to.with_file_name(format!("{stem} ({n}){ext}")))
            .find(|p| !files::exists(p))
            .ok_or("too many files of that name")?;
        return move_file(from, &other);
    }
    let bytes = files::read(from).map_err(|e| e.to_string())?;
    write_file(to, &bytes)?;
    files::remove_file(from).map_err(|e| e.to_string())
}
