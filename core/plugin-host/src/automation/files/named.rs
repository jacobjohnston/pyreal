//! The RynthAi panel's Loaded files: what its rows list and what their file menus do.
//!
//! ```text
//! <suite>/<ServerName>/
//!   Character/Profiles/<name>.toml  named settings profiles: a character's settings, whole
//!   Character/Profiles/Deleted/     profiles moved to Deleted, the time in their names
//!   Layout/<name>.toml              named layouts: the HUD's placements and the panel's look
//!   Layout/Deleted/
//!   Nav/, Loot/, Meta/              routes, loot profiles and metas, each with its own Deleted/
//!   Buffs/                          the buff profiles: entries of one list, so no file menu
//! ```
//!
//! (The folders are [`super::layout::Files`]'s; each row's Open folder opens the one it lists.)
//!
//! A **profile** is a character's settings with a name, as RynthAi's settings profiles are: every
//! feature's table of the character's file, with the lists it uses written in (its monster rules,
//! buff profiles and the rest), and nothing that is the character's own (`[kept]`, which lists it
//! names, which files it has in use, whether its meta is on). The character's file stays its live
//! settings and says which profile is in use (`[files] profile`), so it survives a relog. Loading
//! a profile saves the one in use first (RynthAi's profiles save every change; here, every switch),
//! then puts the profile's tables in the character's file and its lists into lists named after it
//! (`Character/Lists/<kind>/<profile>.toml`, the buff profiles' in `Buffs/`), so two profiles never share a monster list by accident; the
//! engine then reads the settings again as an import does, the features that were on staying on.
//!
//! A **layout** is the HUD layout's placements (where each element and chat window stands, and its
//! size) and the RynthAi panel's prefs (its drawers, pins, size, opacity and place), with a name,
//! shared between characters; the one a character last loaded or saved is `[files] layout` in its
//! file.
//!
//! Nothing is ever deleted: Move to Deleted moves the file into a `Deleted` folder beside it, the
//! time in its name (`farm.nav` becomes `Deleted/farm.2026-12-06_153012.nav`), and Save As over
//! another file keeps that file's old copy there first, as RynthAi does. A name typed is made safe
//! as [`super::layout::safe_name`] makes a character's. A TOML file written by a newer Pyreal is
//! never written over.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use pyreal_client_runtime::platform::files;

use super::layout::{self, safe_name, Doc, Files, FORMAT, LIST_KEYS, LIST_KINDS, MAX_BYTES};

/// The folder, beside the files of each kind, that files moved to Deleted go to.
pub const DELETED: &str = "Deleted";

/// Named settings profiles' folder, in `Character/`.
pub const PROFILES: &str = layout::PROFILES;

/// Named layouts' folder, in the server's.
pub const LAYOUTS: &str = layout::LAYOUT;

/// The character's table naming the files it has in use.
pub const FILES_TABLE: &str = "files";

/// The Meta Manager's table.
const META_MANAGER: &str = super::super::meta_schedule::SECTION;

/// A character's tables that are never part of a profile: its kept state, the lists it names, the
/// files it has in use and its Meta Manager (RynthAi's `metamanager.json`).
pub const OWN_TABLES: [&str; 4] = ["kept", "lists", FILES_TABLE, META_MANAGER];

/// A Loaded files row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Profile,
    Nav,
    Loot,
    Meta,
    Buffs,
    Layout,
}

impl Kind {
    /// The kind in words, for the lines said.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Profile => "profile",
            Self::Nav => "route",
            Self::Loot => "loot profile",
            Self::Meta => "meta",
            Self::Buffs => "buff profile",
            Self::Layout => "layout",
        }
    }
}

/// What a row's list or file menu asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Act {
    /// Load the profile or layout of this name.
    Choose(String),
    /// Write the one in use to its file.
    Save,
    /// Write the one in use under `name`, which is then the one in use; over another file only
    /// with `replace`, that file's old copy kept in Deleted first.
    SaveAs {
        name: String,
        replace: bool,
    },
    /// A new one of this name, then in use.
    New(String),
    Rename(String),
    /// Move the one in use to Deleted.
    Delete,
    /// Read the one in use again from its file.
    Reload,
}

/// A layout's contents: each HUD element's placement (`dx`, `dy`, `scale`) and the RynthAi
/// panel's prefs, by their names in its own file.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LayoutDoc {
    pub hud: BTreeMap<String, [f32; 3]>,
    pub panel: BTreeMap<String, String>,
}

/// What an act came to: the line to tell the player, whether the engine reads the character's
/// settings again, and a layout to put in place.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Done {
    pub line: String,
    pub reload: bool,
    pub layout: Option<LayoutDoc>,
    /// Lines told after it, for an import.
    pub notes: Vec<String>,
    /// What an import sets for this computer, by RynthAi's name.
    pub display: Vec<(&'static str, f64)>,
}

impl Done {
    fn said(line: String) -> Self {
        Self {
            line,
            ..Self::default()
        }
    }
}

/// The extensions a name typed may end in, dropped from it.
const EXTENSIONS: [&str; 5] = [".toml", ".nav", ".utl", ".met", ".af"];

/// The name typed for a file, made safe: one known extension dropped, then [`safe_name`].
///
/// # Errors
/// Nothing is typed, the name has no letter or digit, or it is the Deleted folder's.
pub fn clean_name(raw: &str) -> Result<String, String> {
    let mut name = raw.trim().trim_matches('"').trim();
    for ext in EXTENSIONS {
        if name.len() > ext.len() && name.to_ascii_lowercase().ends_with(ext) {
            name = name[..name.len() - ext.len()].trim_end();
            break;
        }
    }
    if name.is_empty() {
        return Err("Type a name first.".into());
    }
    if !name.chars().any(char::is_alphanumeric) {
        return Err(format!(
            "{name} can't be a name: it needs a letter or a digit."
        ));
    }
    let safe = safe_name(name);
    if safe.eq_ignore_ascii_case(DELETED) {
        return Err(format!(
            "{DELETED} is the folder files are moved to; pick another name."
        ));
    }
    Ok(safe)
}

/// The time in a Deleted file's name: `2026-12-06_153012`, from [`pyreal_automation::clock::format_wall`].
#[must_use]
pub fn stamp(t: pyreal_automation::WallTime) -> String {
    let wall = pyreal_automation::clock::format_wall(t);
    let mut parts = wall.split(' ');
    let date = parts.next().unwrap_or_default();
    let time: String = parts
        .next()
        .unwrap_or_default()
        .split('.')
        .next()
        .unwrap_or_default()
        .chars()
        .filter(char::is_ascii_digit)
        .collect();
    format!("{date}_{time}")
}

fn file_name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Where `path` goes in its Deleted folder: its name with `stamp` before the extension, and
/// ` (2)`, ` (3)` ... when that is taken, so an earlier copy is never replaced.
#[must_use]
pub fn deleted_path(path: &Path, stamp: &str) -> PathBuf {
    let dir = path.parent().unwrap_or(Path::new(".")).join(DELETED);
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = path
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    let first = dir.join(format!("{stem}.{stamp}{ext}"));
    if !files::exists(&first) {
        return first;
    }
    (2..10_000)
        .map(|n| dir.join(format!("{stem}.{stamp} ({n}){ext}")))
        .find(|p| !files::exists(p))
        .unwrap_or(first)
}

/// Move `path` into its Deleted folder: where it went. On any failure it stays where it was.
///
/// # Errors
/// It isn't there, or it could not be copied or removed.
pub fn move_to_deleted(path: &Path, stamp: &str) -> Result<PathBuf, String> {
    let to = copy_to_deleted(path, stamp)?
        .ok_or_else(|| format!("{} isn't there any more", file_name(path)))?;
    files::remove_file(path).map_err(|e| {
        let _ = files::remove_file(&to);
        format!("{} could not be moved: {e}", file_name(path))
    })?;
    Ok(to)
}

/// A copy of `path` kept in its Deleted folder before it is replaced: where it went, or `None`
/// when there is no such file.
///
/// # Errors
/// It could not be read or the copy written.
pub fn copy_to_deleted(path: &Path, stamp: &str) -> Result<Option<PathBuf>, String> {
    if !files::exists(path) {
        return Ok(None);
    }
    let bytes = files::read(path).map_err(|e| format!("{}: {e}", file_name(path)))?;
    let to = deleted_path(path, stamp);
    layout::write_file(&to, &bytes)?;
    Ok(Some(to))
}

/// The same path but for the case of its letters.
fn same_but_case(a: &Path, b: &Path) -> bool {
    a.to_string_lossy()
        .eq_ignore_ascii_case(&b.to_string_lossy())
}

/// Whether `path`'s folder lists its very name, case and all.
fn listed(path: &Path) -> bool {
    path.parent()
        .and_then(|d| files::list(d).ok())
        .is_some_and(|l| l.iter().any(|p| p.file_name() == path.file_name()))
}

/// Rename `from` to `to` in its folder. A change of case alone goes through a copy kept beside
/// it until the new name is written.
///
/// # Errors
/// `from` isn't there, `to` is its name already or is another file, or a write failed.
pub fn rename_file(from: &Path, to: &Path) -> Result<(), String> {
    if !files::exists(from) {
        return Err(format!("{} isn't there any more", file_name(from)));
    }
    if from == to {
        return Err(format!("{} is its name already", file_name(to)));
    }
    let case_only = same_but_case(from, to);
    // On a disk whose names differ by case, the other case may be another file.
    let another = !case_only || listed(from) && listed(to);
    if files::exists(to) && another {
        return Err(format!("{} is there already", file_name(to)));
    }
    let bytes = files::read(from).map_err(|e| format!("{}: {e}", file_name(from)))?;
    if case_only {
        let keep = from.with_file_name(format!(".{}.renaming", file_name(from)));
        layout::write_file(&keep, &bytes)?;
        files::remove_file(from).map_err(|e| {
            let _ = files::remove_file(&keep);
            e.to_string()
        })?;
        if let Err(e) = layout::write_file(to, &bytes) {
            if layout::write_file(from, &bytes).is_ok() {
                let _ = files::remove_file(&keep);
            }
            return Err(e);
        }
        let _ = files::remove_file(&keep);
    } else {
        layout::write_file(to, &bytes)?;
        files::remove_file(from).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Whether `text` is a settings file of a newer format than this version writes.
#[must_use]
pub fn newer(text: &str) -> bool {
    text.parse::<toml::Table>()
        .ok()
        .and_then(|t| t.get("format").and_then(toml::Value::as_integer))
        .is_some_and(|f| f > FORMAT)
}

/// Whether `path` may be written: it isn't there, or it isn't a newer Pyreal's.
///
/// # Errors
/// A newer Pyreal wrote it: it is never written over.
pub fn writable(path: &Path) -> Result<(), String> {
    if !files::exists(path) {
        return Ok(());
    }
    let text = files::read(path)
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default();
    if newer(&text) {
        return Err(format!(
            "{} was saved by a newer version of Pyreal and cannot be overwritten",
            file_name(path)
        ));
    }
    Ok(())
}

/// Whether `path` isn't there or reads: a damaged file is no more written over than a newer
/// Pyreal's.
///
/// # Errors
/// [`writable`]'s, or why it does not read.
pub fn intact(path: &Path) -> Result<(), String> {
    writable(path)?;
    if files::exists(path) {
        read_table(path).map_err(|why| {
            format!(
                "{why}. Pyreal will not overwrite the file. Repair it or move it out of the folder"
            )
        })?;
    }
    Ok(())
}

/// Whether the profile or layout at `path` may be renamed.
///
/// # Errors
/// A newer Pyreal wrote it.
fn renamable(path: &Path) -> Result<(), String> {
    writable(path).map_err(|_| {
        format!(
            "{} was saved by a newer version of Pyreal and cannot be renamed",
            file_name(path)
        )
    })
}

/// Write `table` as a settings file at `path`, `format = 1` first, never over a file that does
/// not read or a newer Pyreal's.
///
/// # Errors
/// [`intact`]'s, or the write's.
pub fn write_table(path: &Path, table: &toml::Table) -> Result<(), String> {
    intact(path)?;
    put_table(path, table)
}

/// [`write_table`] over whatever is there, once its copy is kept.
fn put_table(path: &Path, table: &toml::Table) -> Result<(), String> {
    layout::write_file(path, layout::write_doc(table).as_bytes())
}

/// The settings file at `path`, read as the character's file is.
///
/// # Errors
/// It isn't there, is over 1 MB, does not read, or is a newer Pyreal's.
pub fn read_table(path: &Path) -> Result<toml::Table, String> {
    let name = file_name(path);
    if !files::exists(path) {
        return Err(format!("{name} isn't there any more"));
    }
    let bytes = files::read(path).map_err(|e| format!("{name} could not be read: {e}"))?;
    if bytes.len() > MAX_BYTES {
        return Err(format!("{name} is over {MAX_BYTES} bytes"));
    }
    layout::read_doc(&String::from_utf8_lossy(&bytes)).map_err(|why| format!("{name}: {why}"))
}

/// The files directly in `dir` ending in one of `exts` (without the dot, any case), sorted by
/// name whatever the case: their stems when `stems`, else their file names.
#[must_use]
pub fn list(dir: &Path, exts: &[&str], stems: bool) -> Vec<String> {
    let mut out: Vec<String> = files::list(dir)
        .unwrap_or_default()
        .into_iter()
        .filter(|p| {
            p.extension().is_some_and(|e| {
                exts.iter()
                    .any(|x| e.to_string_lossy().eq_ignore_ascii_case(x))
            })
        })
        .filter_map(|p| {
            let n = if stems { p.file_stem() } else { p.file_name() };
            n.map(|n| n.to_string_lossy().into_owned())
        })
        .filter(|n| !n.starts_with('.'))
        .collect();
    out.sort_by_key(|n| n.to_lowercase());
    out
}

/// The profiles folder.
#[must_use]
pub fn profiles_dir(f: &Files) -> PathBuf {
    f.profiles_dir()
}

/// The layouts folder.
#[must_use]
pub fn layouts_dir(f: &Files) -> PathBuf {
    f.layouts_dir()
}

/// The file of the profile or layout `name` in `dir`: the one of that very name when it is
/// there, as a file copied in by hand has, else the safe name's.
#[must_use]
pub fn named_path(dir: &Path, name: &str) -> PathBuf {
    let own = dir.join(format!("{name}.toml"));
    if !name.contains(['/', '\\', ':']) && files::exists(&own) {
        return own;
    }
    dir.join(format!("{}.toml", safe_name(name)))
}

/// The profile (`key` `profile`) or layout (`layout`) the character has in use.
#[must_use]
pub fn in_use(doc: &Doc, key: &str) -> Option<String> {
    doc.character
        .get(FILES_TABLE)
        .and_then(toml::Value::as_table)
        .and_then(|t| t.get(key))
        .and_then(toml::Value::as_str)
        .filter(|n| !n.trim().is_empty())
        .map(str::to_owned)
}

/// Note the profile or layout in use, or none.
pub fn set_in_use(doc: &mut Doc, key: &str, name: Option<&str>) {
    let mut t = doc
        .character
        .get(FILES_TABLE)
        .and_then(toml::Value::as_table)
        .cloned()
        .unwrap_or_default();
    match name {
        Some(n) => {
            t.insert(key.into(), n.into());
        }
        None => {
            t.remove(key);
        }
    }
    if t.is_empty() {
        doc.character.remove(FILES_TABLE);
    } else {
        doc.character.insert(FILES_TABLE.into(), t.into());
    }
}

/// The feature tables a profile holds: the character's own, and those of its lists.
fn sections_of(t: &toml::Table) -> BTreeSet<String> {
    let mut s: BTreeSet<String> = t
        .iter()
        .filter(|(k, v)| v.is_table() && !OWN_TABLES.contains(&k.as_str()))
        .map(|(k, _)| k.clone())
        .collect();
    s.extend(LIST_KEYS.iter().map(|k| k.section.to_owned()));
    s
}

/// The character's settings as a profile: each feature's table with its lists written in, and
/// nothing of the character's own ([`OWN_TABLES`], and whether its meta is on).
#[must_use]
pub fn snapshot(doc: &Doc) -> toml::Table {
    let mut out = toml::Table::new();
    for s in sections_of(&doc.character) {
        let mut t = doc.section(&s);
        if s == "metas" {
            t.remove("on");
        }
        if !t.is_empty() {
            out.insert(s, t.into());
        }
    }
    out
}

/// A fresh profile from `t`, as RynthAi's New makes one: every setting as it is, but no monster
/// rule but the one for any other monster, and no items.
#[must_use]
pub fn fresh(mut t: toml::Table) -> toml::Table {
    t.remove("items");
    for (section, key) in [("auto_buff", "item"), ("auto_heal", "item")] {
        if let Some(s) = t.get_mut(section).and_then(toml::Value::as_table_mut) {
            s.remove(key);
        }
    }
    if let Some(c) = t.get_mut("auto_combat").and_then(toml::Value::as_table_mut) {
        let keep: Vec<toml::Value> = c
            .get("monster")
            .and_then(toml::Value::as_array)
            .map(|rows| {
                rows.iter()
                    .filter(|r| {
                        r.get("name")
                            .and_then(toml::Value::as_str)
                            .is_none_or(|n| n.trim().is_empty())
                    })
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        if keep.is_empty() {
            c.remove("monster");
        } else {
            c.insert("monster".into(), keep.into());
        }
    }
    t.retain(|_, v| !v.as_table().is_some_and(toml::Table::is_empty));
    t
}

/// Point the character's lists at the lists named `name`, keeping what they hold: written under
/// that name at the next save.
pub fn point_lists(doc: &mut Doc, name: &str) {
    let mut lists = toml::Table::new();
    for kind in LIST_KINDS {
        lists.insert(kind.into(), name.into());
        doc.lists.entry(kind.to_owned()).or_default();
    }
    doc.character.insert("lists".into(), lists.into());
}

/// The character's settings with profile `name` (`profile`, its tables) put in: its tables in
/// place of the character's, its lists into lists named after it, and the character's own tables
/// and its meta's switch kept.
#[must_use]
pub fn apply(doc: &Doc, profile: &toml::Table, name: &str) -> Doc {
    let mut out = Doc::default();
    for key in ["kept", FILES_TABLE, META_MANAGER] {
        if let Some(v) = doc.character.get(key) {
            out.character.insert(key.into(), v.clone());
        }
    }
    point_lists(&mut out, name);
    for s in sections_of(profile) {
        let t = profile
            .get(&s)
            .and_then(toml::Value::as_table)
            .cloned()
            .unwrap_or_default();
        out.set_section(&s, t);
    }
    if let Some(on) = doc.section("metas").get("on").cloned() {
        let mut m = out.section("metas");
        if m.contains_key("chosen") {
            m.insert("on".into(), on);
            out.set_section("metas", m);
        }
    }
    set_in_use(&mut out, "profile", Some(name));
    out
}

/// Every file `doc.save` writes may be written.
///
/// # Errors
/// One is a newer Pyreal's, or does not read.
pub fn doc_writable(doc: &Doc, f: &Files) -> Result<(), String> {
    intact(&f.character_path())?;
    for kind in LIST_KINDS {
        if doc.lists.contains_key(kind) {
            intact(&f.list_path(kind, &doc.list_name(kind)))?;
        }
    }
    Ok(())
}

/// The character's settings were all read, so a profile made of them is whole.
fn doc_whole(doc: &Doc) -> Result<(), String> {
    match doc.refused.first() {
        Some((p, why)) => Err(format!(
            "Pyreal could not read {}. Saving would omit its contents ({why})",
            file_name(p)
        )),
        None => Ok(()),
    }
}

/// A layout as its file's table.
#[must_use]
pub fn layout_table(l: &LayoutDoc) -> toml::Table {
    let mut hud = toml::Table::new();
    for (name, [dx, dy, scale]) in &l.hud {
        let v: Vec<toml::Value> = [dx, dy, scale]
            .into_iter()
            .map(|x| toml::Value::Float((f64::from(*x) * 100.0).round() / 100.0))
            .collect();
        hud.insert(name.clone(), v.into());
    }
    let panel: toml::Table = l
        .panel
        .iter()
        .map(|(k, v)| (k.clone(), toml::Value::String(v.clone())))
        .collect();
    let mut t = toml::Table::new();
    t.insert("hud".into(), hud.into());
    t.insert("panel".into(), panel.into());
    t
}

/// A layout from its file's table; what does not read is left out.
#[must_use]
pub fn layout_of(t: &toml::Table) -> LayoutDoc {
    let num = |v: &toml::Value| {
        #[allow(clippy::cast_possible_truncation)]
        // LINT-OK: placements and scales, small numbers.
        v.as_float()
            .or_else(|| v.as_integer().map(|i| i as f64))
            .map(|f| f as f32)
    };
    let mut l = LayoutDoc::default();
    if let Some(hud) = t.get("hud").and_then(toml::Value::as_table) {
        for (name, v) in hud {
            let xs: Vec<f32> = v
                .as_array()
                .map(|a| a.iter().filter_map(num).collect())
                .unwrap_or_default();
            if let [dx, dy, scale] = xs[..] {
                if dx.is_finite() && dy.is_finite() && scale.is_finite() {
                    l.hud.insert(name.clone(), [dx, dy, scale]);
                }
            }
        }
    }
    if let Some(panel) = t.get("panel").and_then(toml::Value::as_table) {
        for (k, v) in panel {
            if let Some(s) = v.as_str() {
                l.panel.insert(k.clone(), s.to_owned());
            }
        }
    }
    l
}

impl super::super::Native {
    /// The profiles (`Kind::Profile`) or layouts (`Kind::Layout`) to choose from, and the one the
    /// character has in use; `None` for the other rows or with no settings folder.
    #[must_use]
    pub fn named_list(&self, kind: Kind) -> Option<(Vec<String>, Option<String>)> {
        let f = self.files.as_ref()?;
        let (dir, key) = match kind {
            Kind::Profile => (profiles_dir(f), "profile"),
            Kind::Layout => (layouts_dir(f), "layout"),
            _ => return None,
        };
        Some((list(&dir, &["toml"], true), in_use(&self.doc, key)))
    }

    /// The folder a row's files are in, for Open folder.
    #[must_use]
    pub fn named_folder(&self, kind: Kind) -> Option<PathBuf> {
        let f = self.files.as_ref()?;
        Some(match kind {
            Kind::Profile => profiles_dir(f),
            Kind::Layout => layouts_dir(f),
            Kind::Nav => f.routes_dir(),
            Kind::Loot => f.loot_dir(),
            Kind::Meta => f.metas_dir(),
            Kind::Buffs => f.buffs_dir(),
        })
    }

    fn stamp_now(&self) -> String {
        stamp(self.clock.wall())
    }

    /// A row's file menu or list: what it came to. `layout_now` is the HUD and panel as they are,
    /// for a layout saved.
    ///
    /// # Errors
    /// What to tell the player: why nothing (or what little) was done.
    pub fn named(
        &mut self,
        kind: Kind,
        act: Act,
        layout_now: Option<&LayoutDoc>,
    ) -> Result<Done, String> {
        let f = self
            .files
            .clone()
            .ok_or("The RynthSuite folder is missing. File operations are unavailable.")?;
        // A route saved, renamed or moved out, in a subfolder too, is listed at once.
        if matches!(kind, Kind::Nav) {
            self.route_listing.forget();
        }
        match kind {
            Kind::Profile => self.profile_act(&f, act),
            Kind::Layout => self.layout_act(&f, act, layout_now),
            Kind::Buffs => match act {
                Act::Reload => Ok(Done {
                    line: "Read the buff profiles again.".into(),
                    reload: true,
                    ..Done::default()
                }),
                _ => Err("Buff profiles share a list in character settings. They have no separate files. Pyreal cannot edit them yet.".into()),
            },
            Kind::Nav | Kind::Loot | Kind::Meta => self.plain_act(&f, kind, act),
        }
    }

    /// Save the character's settings as profile `name`'s file.
    fn write_profile(&self, f: &Files, name: &str) -> Result<PathBuf, String> {
        let path = named_path(&profiles_dir(f), name);
        doc_whole(&self.doc)?;
        write_table(&path, &snapshot(&self.doc))?;
        Ok(path)
    }

    /// Load profile `name`, saving the one in use first when `save_left`; settings under no
    /// profile are kept in Deleted.
    fn load_profile(&mut self, f: &Files, name: &str, save_left: bool) -> Result<Done, String> {
        let path = named_path(&profiles_dir(f), name);
        let table = read_table(&path)?;
        let mut new = apply(&self.doc, &table, name);
        doc_writable(&new, f)?;
        let mut saved = String::new();
        if save_left {
            if let Some(left) = in_use(&self.doc, "profile").filter(|l| l != name) {
                self.write_profile(f, &left).map_err(|e| {
                    format!("Profile {left} could not be saved first, so nothing changed: {e}.")
                })?;
                saved = format!(" Profile {left} was saved first.");
            } else if in_use(&self.doc, "profile").is_none() {
                let own = snapshot(&self.doc);
                if !own.is_empty() {
                    doc_whole(&self.doc)?;
                    let copy = deleted_path(
                        &profiles_dir(f).join(file_name(&f.character_path())),
                        &self.stamp_now(),
                    );
                    put_table(&copy, &own)?;
                    saved = format!(
                        " Previous settings were saved to {PROFILES}/{DELETED}/{}.",
                        file_name(&copy)
                    );
                }
            }
        }
        new.save(f)?;
        self.doc = new;
        self.settings_serial = super::super::next_serial();
        Ok(Done {
            line: format!("Loaded profile {name}: your settings are its now.{saved}"),
            reload: true,
            ..Done::default()
        })
    }

    /// The character's settings as a profile, all of them read.
    pub(super) fn settings_as_profile(&self) -> Result<toml::Table, String> {
        doc_whole(&self.doc)?;
        Ok(snapshot(&self.doc))
    }

    /// Load an imported profile; with a meta of its own, that meta stays off.
    pub(super) fn load_imported(
        &mut self,
        f: &Files,
        name: &str,
        meta: bool,
    ) -> Result<Done, String> {
        let was = self.doc.clone();
        if meta {
            let mut m = self.doc.section("metas");
            m.insert("on".into(), false.into());
            self.doc.set_section("metas", m);
        }
        self.load_profile(f, name, true)
            .inspect_err(|_| self.doc = was)
    }

    fn profile_act(&mut self, f: &Files, act: Act) -> Result<Done, String> {
        let dir = profiles_dir(f);
        let cur = in_use(&self.doc, "profile");
        let need = |what: &str| format!("No profile is in use to {what}.");
        match act {
            Act::Choose(name) => {
                if cur.as_deref() == Some(name.as_str()) {
                    return Err(format!(
                        "{name} is the profile in use. Reload reads its file again."
                    ));
                }
                self.load_profile(f, &name, true)
            }
            Act::Reload => {
                let cur = cur.ok_or_else(|| need("read again"))?;
                let mut d = self.load_profile(f, &cur, false)?;
                d.line = format!("Read profile {cur} again: changes since it was saved are gone.");
                Ok(d)
            }
            Act::Save => {
                let cur = cur.ok_or("No profile is in use: Save As names one.")?;
                let p = self.write_profile(f, &cur)?;
                Ok(Done::said(format!(
                    "Saved profile {cur} ({}).",
                    file_name(&p)
                )))
            }
            Act::SaveAs { name, replace } => {
                let name = clean_name(&name)?;
                let target = named_path(&dir, &name);
                let is_cur = cur
                    .as_deref()
                    .is_some_and(|c| named_path(&dir, c) == target);
                let replaces = files::exists(&target) && !is_cur;
                if replaces && !replace {
                    return Err(format!(
                        "A profile called {name} is there already: Save As again and choose Replace."
                    ));
                }
                let mut doc = self.doc.clone();
                point_lists(&mut doc, &name);
                set_in_use(&mut doc, "profile", Some(&name));
                doc_whole(&doc)?;
                doc_writable(&doc, f)?;
                let mut kept = String::new();
                if replaces {
                    writable(&target)?;
                    if let Some(k) = copy_to_deleted(&target, &self.stamp_now())? {
                        kept = format!(" Its old copy is {DELETED}/{}.", file_name(&k));
                    }
                    put_table(&target, &snapshot(&self.doc))?;
                } else {
                    self.write_profile(f, &name)?;
                }
                doc.save(f)?;
                self.doc = doc;
                let from =
                    cur.map_or_else(|| "your settings".to_owned(), |c| format!("profile {c}"));
                Ok(Done::said(format!(
                    "Saved {from} as profile {name}; it is the profile in use now.{kept}"
                )))
            }
            Act::New(name) => {
                let name = clean_name(&name)?;
                let path = named_path(&dir, &name);
                if files::exists(&path) {
                    return Err(format!(
                        "A profile called {name} is there already: pick it in the list, or use another name."
                    ));
                }
                doc_whole(&self.doc)?;
                write_table(&path, &fresh(snapshot(&self.doc)))?;
                match self.load_profile(f, &name, true) {
                    Ok(mut d) => {
                        d.line = format!(
                            "Made profile {name}: your settings as they are, without monster rules or items, as RynthAi's New makes one. The new profile is active.{}",
                            d.line.split_once("now.").map_or("", |(_, rest)| rest)
                        );
                        Ok(d)
                    }
                    Err(e) => {
                        let _ = files::remove_file(&path);
                        Err(e)
                    }
                }
            }
            Act::Rename(name) => {
                let cur = cur.ok_or_else(|| need("rename"))?;
                let name = clean_name(&name)?;
                let from = named_path(&dir, &cur);
                let to = dir.join(format!("{name}.toml"));
                let mut doc = self.doc.clone();
                set_in_use(&mut doc, "profile", Some(&name));
                point_lists(&mut doc, &name);
                doc_whole(&doc)?;
                doc_writable(&doc, f)?;
                renamable(&from)?;
                rename_file(&from, &to)?;
                doc.save(f)?;
                self.doc = doc;
                Ok(Done::said(format!(
                    "Renamed profile {cur} to {name}; it is still the profile in use."
                )))
            }
            Act::Delete => {
                let cur = cur.ok_or_else(|| need("move to Deleted"))?;
                intact(&f.character_path())?;
                let moved = move_to_deleted(&named_path(&dir, &cur), &self.stamp_now())?;
                set_in_use(&mut self.doc, "profile", None);
                self.save()?;
                Ok(Done::said(format!(
                    "Moved profile {cur} to {PROFILES}/{DELETED}/{}. Your settings stay as they are, under no profile; move the file back out of {DELETED} to have it again.",
                    file_name(&moved)
                )))
            }
        }
    }

    fn layout_act(&mut self, f: &Files, act: Act, now: Option<&LayoutDoc>) -> Result<Done, String> {
        let dir = layouts_dir(f);
        let cur = in_use(&self.doc, "layout");
        let need = |what: &str| format!("No layout is in use to {what}.");
        let now = || now.ok_or("The interface's layout isn't to hand.");
        let note = |n: &mut Self, name: Option<&str>| -> Result<(), String> {
            set_in_use(&mut n.doc, "layout", name);
            n.save()
        };
        match act {
            Act::Choose(name) => {
                let l = layout_of(&read_table(&named_path(&dir, &name))?);
                note(self, Some(&name))?;
                Ok(Done {
                    line: format!("Loaded layout {name}."),
                    reload: false,
                    layout: Some(l),
                    ..Done::default()
                })
            }
            Act::Reload => {
                let cur = cur.ok_or_else(|| need("read again"))?;
                let l = layout_of(&read_table(&named_path(&dir, &cur))?);
                Ok(Done {
                    line: format!("Read layout {cur} again."),
                    reload: false,
                    layout: Some(l),
                    ..Done::default()
                })
            }
            Act::Save => {
                let cur = cur.ok_or("No layout is in use: Save As names one.")?;
                write_table(&named_path(&dir, &cur), &layout_table(now()?))?;
                Ok(Done::said(format!("Saved layout {cur}.")))
            }
            Act::SaveAs { name, replace } => {
                let name = clean_name(&name)?;
                let target = named_path(&dir, &name);
                let is_cur = cur
                    .as_deref()
                    .is_some_and(|c| named_path(&dir, c) == target);
                let table = layout_table(now()?);
                let mut kept = String::new();
                if files::exists(&target) && !is_cur {
                    if !replace {
                        return Err(format!(
                            "A layout called {name} is there already: Save As again and choose Replace."
                        ));
                    }
                    writable(&target)?;
                    if let Some(k) = copy_to_deleted(&target, &self.stamp_now())? {
                        kept = format!(" Its old copy is {DELETED}/{}.", file_name(&k));
                    }
                    put_table(&target, &table)?;
                } else {
                    write_table(&target, &table)?;
                }
                note(self, Some(&name))?;
                Ok(Done::said(format!(
                    "Saved this layout as {name}; it is the layout in use now.{kept}"
                )))
            }
            Act::New(name) => {
                let name = clean_name(&name)?;
                let target = named_path(&dir, &name);
                if files::exists(&target) {
                    return Err(format!(
                        "A layout called {name} is there already: pick it in the list, or use another name."
                    ));
                }
                write_table(&target, &layout_table(now()?))?;
                note(self, Some(&name))?;
                Ok(Done::said(format!(
                    "Made layout {name} of the HUD and panel as they are; it is in use now."
                )))
            }
            Act::Rename(name) => {
                let cur = cur.ok_or_else(|| need("rename"))?;
                let name = clean_name(&name)?;
                let from = named_path(&dir, &cur);
                intact(&f.character_path())?;
                renamable(&from)?;
                rename_file(&from, &dir.join(format!("{name}.toml")))?;
                note(self, Some(&name))?;
                Ok(Done::said(format!(
                    "Renamed layout {cur} to {name}; it is still the layout in use."
                )))
            }
            Act::Delete => {
                let cur = cur.ok_or_else(|| need("move to Deleted"))?;
                intact(&f.character_path())?;
                let moved = move_to_deleted(&named_path(&dir, &cur), &self.stamp_now())?;
                note(self, None)?;
                Ok(Done::said(format!(
                    "Moved layout {cur} to {LAYOUTS}/{DELETED}/{}. The HUD and panel stay as they are.",
                    file_name(&moved)
                )))
            }
        }
    }

    /// The file in use of a route, loot profile or meta row, by its file name.
    fn chosen_file(&self, kind: Kind) -> Option<String> {
        match kind {
            Kind::Nav => self.where_to_hunt.route.clone(),
            Kind::Loot => self.loot_profile(),
            Kind::Meta => self.metas.chosen.clone(),
            _ => None,
        }
    }

    /// Use the route, loot profile or meta in `file` (none with `None`), kept in the character's
    /// file. Choosing a file is no action in the world, so no world's rule refuses it.
    fn use_file(&mut self, kind: Kind, file: Option<&str>) -> Result<(), String> {
        match kind {
            Kind::Nav => {
                let mut w = self.where_to_hunt.clone();
                w.route = file.map(str::to_owned);
                self.set_where_to_hunt(w);
                Ok(())
            }
            Kind::Loot => {
                let text = file.and_then(|n| {
                    let f = self.files.as_ref()?;
                    super::super::loot_edit::text_in(&f.loot_dir(), n)
                });
                match file {
                    Some(n) => self.looting.set_profile(n, text.as_deref()),
                    None => self.looting.clear_profile(),
                }
                self.stocked = None;
                let mut t = self.doc.section("auto_loot");
                match file {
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
            Kind::Meta => {
                use super::super::metas::MetaAsk;
                match file {
                    Some(n) => self.meta_ask(MetaAsk::Choose(n.to_owned())),
                    None => {
                        if self.engine.meta().is_some() {
                            self.engine.set_meta(&mut self.world, "", false)?;
                        }
                        self.metas.chosen = None;
                        self.metas.parsed = None;
                        self.metas.loaded = None;
                        self.metas.want_on = false;
                        self.metas.last_change = None;
                        self.metas
                            .to_runner
                            .push_back(pyreal_plugin_api::Value::map().with("kind", "clear"));
                        self.metas.relist();
                        Ok(())
                    }
                }
            }
            _ => Ok(()),
        }
    }

    /// Save As, Rename, Move to Deleted and Reload for a route, a loot profile or a meta.
    fn plain_act(&mut self, f: &Files, kind: Kind, act: Act) -> Result<Done, String> {
        let dir = match kind {
            Kind::Nav => f.routes_dir(),
            Kind::Loot => f.loot_dir(),
            _ => f.metas_dir(),
        };
        let word = kind.word();
        let cur = self.chosen_file(kind);
        let need = |what: &str| format!("No {word} is in use to {what}.");
        let ext_of = |file: &str| {
            Path::new(file)
                .extension()
                .map_or_else(|| "nav".to_owned(), |e| e.to_string_lossy().into_owned())
        };
        let done = |n: &mut Self, line: String| {
            if kind == Kind::Meta {
                n.metas.relist();
            }
            n.settings_serial = super::super::next_serial();
            Ok(Done::said(line))
        };
        match act {
            Act::SaveAs { name, replace } => {
                let cur = cur.ok_or_else(|| need("copy"))?;
                let name = clean_name(&name)?;
                let from = dir.join(&cur);
                let new_file = format!("{name}.{}", ext_of(&cur));
                let to = dir.join(&new_file);
                if same_but_case(&from, &to) {
                    return Err(format!(
                        "{cur} is the {word} in use already: Save As needs another name."
                    ));
                }
                let bytes = files::read(&from).map_err(|e| format!("{cur}: {e}"))?;
                let mut kept = String::new();
                if files::exists(&to) {
                    if !replace {
                        return Err(format!(
                            "{new_file} is there already: Save As again and choose Replace."
                        ));
                    }
                    if let Some(k) = copy_to_deleted(&to, &self.stamp_now())? {
                        kept = format!(" Its old copy is {DELETED}/{}.", file_name(&k));
                    }
                }
                layout::write_file(&to, &bytes)?;
                if kind == Kind::Meta {
                    self.metas.relist();
                }
                self.use_file(kind, Some(&new_file))?;
                done(
                    self,
                    format!("Copied {cur} to {new_file}; it is the {word} in use now.{kept}"),
                )
            }
            Act::Rename(name) => {
                let cur = cur.ok_or_else(|| need("rename"))?;
                let name = clean_name(&name)?;
                let new_file = format!("{name}.{}", ext_of(&cur));
                rename_file(&dir.join(&cur), &dir.join(&new_file))?;
                if kind == Kind::Meta {
                    self.metas.relist();
                }
                self.use_file(kind, Some(&new_file))?;
                let again = if kind == Kind::Meta {
                    " It was read again from its first state; turn it on again if it was on."
                } else {
                    ""
                };
                done(
                    self,
                    format!("Renamed {cur} to {new_file}; it is still the {word} in use.{again}"),
                )
            }
            Act::Delete => {
                let cur = cur.ok_or_else(|| need("move to Deleted"))?;
                let moved = move_to_deleted(&dir.join(&cur), &self.stamp_now())?;
                self.use_file(kind, None)?;
                let folder = file_name(&dir);
                done(
                    self,
                    format!(
                        "Moved {cur} to {folder}/{DELETED}/{}; no {word} is in use now. Move it back out of {DELETED} to have it again.",
                        file_name(&moved)
                    ),
                )
            }
            Act::Reload => {
                match (kind, cur.as_deref()) {
                    (Kind::Nav, Some(r)) => {
                        self.route_trouble = None;
                        match super::super::hunt::load_route(&f.routes_dir(), r) {
                            Ok(route) => self.hunt.set_route(Some(route)),
                            Err(why) => self.route_trouble = Some(why),
                        }
                    }
                    (Kind::Loot, Some(p)) => {
                        let p = p.to_owned();
                        self.use_file(kind, Some(&p))?;
                    }
                    (Kind::Meta, Some(_)) => {
                        self.meta_ask(super::super::metas::MetaAsk::Reload)?;
                    }
                    _ => {}
                }
                let line = cur.map_or_else(
                    || format!("Listed the {word}s again."),
                    |c| format!("Read {c} again."),
                );
                done(self, line)
            }
            Act::Choose(_) => Err(format!("Pick a {word} in its list.")),
            Act::Save => Err(match kind {
                Kind::Nav => "Routes are kept as they are recorded: there is nothing unsaved.",
                Kind::Loot => "Use the Loot Editor to edit and save loot profiles.",
                _ => "The meta saves on its own after every change in the Meta window.",
            }
            .into()),
            Act::New(_) => Err(match kind {
                Kind::Nav => "Record a route in the Navigation window to make a new one.",
                Kind::Loot => "Select New in the Loot Editor to create a profile, or copy a profile from VTClassic or RynthAi into the Loot folder.",
                _ => "Make a new meta in the Meta window. Pick -- None -- in its file list and Save As a new name.",
            }
            .into()),
        }
    }
}
