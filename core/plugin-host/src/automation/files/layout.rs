//! Where the engine keeps its settings, in the settings folder's `automation/`:
//!
//! ```text
//! automation/
//!   <world>/<character>.toml      one character's settings, chosen lists and kept switches
//!   defaults.toml                 what a character with no file of its own starts from
//!   lists/<kind>/<name>.toml      lists shared between characters (monsters, buff-profiles,
//!                                 heal, buff-others, shop)
//!   loot/*.utl                    loot profiles, as other tools write them
//!   routes/*.nav                  routes, as other tools write them
//!   metas/*.met, *.af             metas, as other tools write them
//!   old/                          the files of earlier versions, moved aside once read
//! ```
//!
//! Every TOML file starts with `format = 1`. A file of a newer format is refused with a line
//! saying so, and never written over. A character's file has a table per feature, named after the
//! file earlier versions kept it in (`auto-combat.toml` is `[auto_combat]`), so the feature reads
//! it as it read that file; the keys that are lists ([`LIST_KEYS`]) live in the list the
//! character's `[lists]` table names (`default` when it names none).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use pyreal_client_runtime::platform::files;

/// The format of every file this version writes.
pub const FORMAT: i64 = 1;

/// The most bytes a settings file read here may hold.
pub const MAX_BYTES: usize = 1 << 20;

/// A key of a feature's table kept in a shared list: the feature's table, the key, and the list's
/// kind (its folder under `lists/`).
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
    ListKey {
        section: "buff_others",
        key: "profiles",
        kind: "buff-others",
    },
    ListKey {
        section: "shop",
        key: "stock",
        kind: "shop",
    },
];

/// The list kinds, in the order the files are written.
pub const LIST_KINDS: [&str; 5] = ["monsters", "buff-profiles", "heal", "buff-others", "shop"];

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
    let mut doc: toml::Table = text.parse().map_err(|e| format!("it does not read: {e}"))?;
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

/// One character's place in the `automation` folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Files {
    /// The settings folder's `automation/`.
    pub root: PathBuf,
    pub world: String,
    pub character: String,
}

impl Files {
    #[must_use]
    pub fn new(root: &Path, world: &str, character: &str) -> Self {
        Self {
            root: root.to_owned(),
            world: world.to_owned(),
            character: character.to_owned(),
        }
    }

    #[must_use]
    pub fn character_path(&self) -> PathBuf {
        self.root
            .join(safe_name(&self.world))
            .join(format!("{}.toml", safe_name(&self.character)))
    }

    #[must_use]
    pub fn defaults_path(&self) -> PathBuf {
        self.root.join("defaults.toml")
    }

    #[must_use]
    pub fn list_path(&self, kind: &str, name: &str) -> PathBuf {
        self.root
            .join("lists")
            .join(kind)
            .join(format!("{}.toml", safe_name(name)))
    }

    #[must_use]
    pub fn loot_dir(&self) -> PathBuf {
        self.root.join("loot")
    }

    #[must_use]
    pub fn routes_dir(&self) -> PathBuf {
        self.root.join("routes")
    }

    #[must_use]
    pub fn metas_dir(&self) -> PathBuf {
        self.root.join("metas")
    }

    #[must_use]
    pub fn old_dir(&self) -> PathBuf {
        self.root.join("old")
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
        if let Some(t) = doc.read(&from) {
            doc.character = t;
        }
        for kind in LIST_KINDS {
            let name = doc.list_name(kind);
            let path = self.list_path(kind, &name);
            if let Some(t) = doc.read(&path) {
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
}

impl Doc {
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
        tracing::warn!("{} was not read: {why}", path.display());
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

    /// Write the character's file and the lists it uses: each file written, or why none was.
    ///
    /// # Errors
    /// A file refused when it was read (written by a newer Pyreal, say) is not written over; or
    /// a file could not be written.
    pub fn save(&self, f: &Files) -> Result<Vec<PathBuf>, String> {
        let mut out = vec![(f.character_path(), write_doc(&self.character))];
        for kind in LIST_KINDS {
            if let Some(l) = self.lists.get(kind) {
                out.push((f.list_path(kind, &self.list_name(kind)), write_doc(l)));
            }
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
            write_file(&p, text.as_bytes())?;
            written.push(p);
        }
        Ok(written)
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

/// The name of the file a character's Buff Others state was kept in before this layout.
#[must_use]
pub fn old_kept_name(character: &str) -> String {
    let safe: String = character
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    format!("{safe}.buff-others.txt")
}

/// Earlier versions' files in `automation/` moved into this layout, once: the settings files
/// (`auto-buff.toml` and the rest, shared by every character) become `defaults.toml` and the
/// default lists, loot profiles go to `loot/`, routes to `routes/`, and this character's Buff
/// Others state into its own file. The old files are moved to `old/`. Answers a line for each
/// thing done or refused.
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
    // This character's Buff Others state, into its own file.
    let kept_old = f.root.join(old_kept_name(&f.character));
    if files::exists(&kept_old) {
        let text = files::read_to_string(&kept_old).unwrap_or_default();
        let mut doc = f.load();
        let mut t = toml::Table::new();
        for line in text.lines() {
            if let Some((k, v)) = line.split_once('\t') {
                let v = v.trim();
                match k {
                    "on" => {
                        t.insert("on".into(), (v == "yes").into());
                    }
                    _ if !v.is_empty() => {
                        t.insert(k.to_owned(), v.into());
                    }
                    _ => {}
                }
            }
        }
        doc.set_kept("buff_others", t);
        match doc.save(f) {
            Ok(_) => {
                let _ = move_file(&kept_old, &f.old_dir().join(old_kept_name(&f.character)));
                lines.push(format!(
                    "{} moved into {}",
                    old_kept_name(&f.character),
                    name_of(&f.character_path())
                ));
            }
            Err(e) => lines.push(e),
        }
    }
    for l in &lines {
        tracing::info!("automation files: {l}");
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
