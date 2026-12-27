//! The loot editor's side in the engine: the loot profiles in `loot/` opened, saved, saved as,
//! made, renamed and moved to `loot/Deleted/`, and a profile being edited tried on the items
//! carried and in the open corpse or chest.
//!
//! A profile is read and written line for line ([`super::files::utl`]): what the editor did not
//! change is written back as it was read, requirements it cannot show included. Before a profile
//! is written it must read back as one Auto-Loot can use. A file is written in the text it was
//! read in (UTF-8, with its byte order mark if it had one, or Latin-1), and the file it replaces
//! is kept beside it as `<name>.bak`. A save over a file that changed on disk since it was opened
//! asks first. The profile Auto-Loot uses is in force again at once after a save, a rename follows
//! it, and moving it to Deleted leaves Auto-Loot on the Keep marks only.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use pyreal_client_runtime::platform::files as disk;

use super::files::utl::{self, Utl};
use super::Native;
use crate::loot::{Decided, Profile};

/// The folder under `loot/` profiles are moved to instead of being deleted.
pub const DELETED: &str = "Deleted";

/// What the window asks of the profiles.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LootEdit {
    /// Read the profile of this file name.
    Open(String),
    /// Write the profile under its own file name; `force` writes over a change made on disk
    /// since it was opened.
    Save { name: String, utl: Utl, force: bool },
    /// Write the profile under a name typed; `replace` moves a file already of that name to
    /// Deleted first.
    SaveAs {
        name: String,
        utl: Utl,
        replace: bool,
    },
    /// Make an empty profile of a name typed.
    New(String),
    /// Give a profile's file a name typed.
    Rename { from: String, to: String },
    /// Move a profile's file to `loot/Deleted/`.
    Delete(String),
    /// Try the profile on the items carried and in the open container, and on the item `focus`.
    Test { utl: Utl, focus: Option<u32> },
}

/// A profile as read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loaded {
    pub name: String,
    pub utl: Utl,
}

/// What came of a [`LootEdit`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LootEdited {
    /// The profile now open, as written or read.
    pub file: Option<Loaded>,
    /// The sentence the window shows.
    pub said: String,
    /// It was refused: `said` says why.
    pub failed: bool,
    /// A save was refused because the file changed on disk since it was opened.
    pub conflict: bool,
    /// A Save As was refused because a file of that name is already there.
    pub exists: bool,
    /// The profile of this name is no longer in the folder (moved to Deleted or renamed).
    pub gone: Option<String>,
}

impl LootEdited {
    fn said(said: impl Into<String>) -> Self {
        Self {
            said: said.into(),
            ..Self::default()
        }
    }

    fn refused(said: impl Into<String>) -> Self {
        Self {
            said: said.into(),
            failed: true,
            ..Self::default()
        }
    }
}

/// One item the test tried.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestedItem {
    pub id: u32,
    pub name: String,
    /// Where it is: "Main pack", "Side pack 2", or the open corpse's or chest's name.
    pub place: String,
    pub decided: Decided,
}

/// The selected item tried rule by rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FocusTest {
    pub id: u32,
    pub name: String,
    pub appraised: bool,
    pub decided: Decided,
    /// Each rule's requirements in its order: met, not, or only an appraisal can tell.
    pub reqs: Vec<Vec<Option<bool>>>,
}

/// What the test found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LootTested {
    pub items: Vec<TestedItem>,
    pub focus: Option<FocusTest>,
    /// Why the profile could not be tried.
    pub error: Option<String>,
}

/// The text a profile file was written in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Encoding {
    #[default]
    Utf8,
    /// UTF-8 starting with its byte order mark.
    Utf8Bom,
    /// One byte a character, as the retail client's tools wrote.
    Latin1,
}

const BOM: &[u8] = b"\xEF\xBB\xBF";

/// A file's bytes as text, and the text they were in.
#[must_use]
pub fn decode(bytes: &[u8]) -> (String, Encoding) {
    if let Some(rest) = bytes.strip_prefix(BOM) {
        if let Ok(t) = std::str::from_utf8(rest) {
            return (t.to_owned(), Encoding::Utf8Bom);
        }
    }
    match std::str::from_utf8(bytes) {
        Ok(t) => (t.to_owned(), Encoding::Utf8),
        Err(_) => (
            bytes.iter().map(|b| char::from(*b)).collect(),
            Encoding::Latin1,
        ),
    }
}

/// The text of the profile `name` in the loot folder `dir`: the file of that very name when it
/// is there, as one copied in by hand has, else its safe name's.
#[must_use]
pub fn text_in(dir: &Path, name: &str) -> Option<String> {
    let own = path_in(dir, name).ok().filter(|p| disk::exists(p));
    let path = own.unwrap_or_else(|| dir.join(super::files::import::kept_name(name, "utl")));
    disk::read(&path).ok().map(|b| decode(&b).0)
}

/// `text` in `enc`; a character Latin-1 has not makes the file UTF-8.
#[must_use]
pub fn encode(text: &str, enc: Encoding) -> Vec<u8> {
    match enc {
        Encoding::Utf8 => text.as_bytes().to_vec(),
        Encoding::Utf8Bom => [BOM, text.as_bytes()].concat(),
        Encoding::Latin1 => text
            .chars()
            .map(|c| u8::try_from(u32::from(c)).ok())
            .collect::<Option<Vec<u8>>>()
            .unwrap_or_else(|| text.as_bytes().to_vec()),
    }
}

/// A profile's file name from a name typed: safe, ending in `.utl`.
///
/// # Errors
/// Nothing usable was typed.
pub fn file_name(typed: &str) -> Result<String, String> {
    let t = typed.trim();
    let stem = t
        .len()
        .checked_sub(4)
        .filter(|i| t.is_char_boundary(*i) && t[*i..].eq_ignore_ascii_case(".utl"))
        .map_or(t, |i| &t[..i]);
    let name = super::files::layout::safe_name(stem);
    if stem.trim().is_empty() || name.chars().all(|c| c == '_') {
        return Err("Type a name for the profile: letters, numbers, spaces, - or _.".into());
    }
    Ok(format!("{name}.utl"))
}

/// A version 0 profile that now holds what only version 1 writes (a requirement type it has no
/// line count for, a custom expression) becomes version 1.
pub fn fit_version(u: &mut Utl) {
    if u.version >= 1 {
        return;
    }
    let needs = u.rules.iter().any(|r| {
        r.head.iter().skip(2).any(|t| utl::req_lines(*t).is_none())
            || r.expr.as_deref().is_some_and(|e| !e.is_empty())
    });
    if needs {
        u.version = 1;
        for r in &mut u.rules {
            r.expr.get_or_insert_with(String::new);
        }
    }
}

/// The profile's text as it will be written, read back first as Auto-Loot reads it.
///
/// # Errors
/// It would not read back: the reader's words.
pub fn text_of(u: &Utl) -> Result<String, String> {
    let mut u = u.clone();
    fit_version(&mut u);
    let text = utl::write(&u);
    Profile::read(&text).map_err(|e| format!("It wasn't written: {e}."))?;
    Ok(text)
}

/// The engine's share of the loot editor between frames.
#[derive(Debug, Default)]
pub struct Desk {
    /// Each profile's bytes as the editor last read or wrote them, and their text, by file name
    /// in lower case.
    seen: BTreeMap<String, (Vec<u8>, Encoding)>,
    /// A test asked for, carried out at the next frame.
    pub(super) test: Option<(Profile, Option<u32>)>,
    tested: Option<LootTested>,
}

/// `name` in `dir`, unless it names another folder.
fn path_in(dir: &Path, name: &str) -> Result<PathBuf, String> {
    if name.is_empty() || name.contains(['/', '\\']) || name.starts_with('.') {
        return Err(format!("{name:?} is not a loot profile's file name."));
    }
    Ok(dir.join(name))
}

/// Moves `path` into `dir/Deleted/`, under a name not taken there: where it went.
fn to_deleted(dir: &Path, path: &Path, name: &str) -> Result<String, String> {
    let bin = dir.join(DELETED);
    disk::make_dirs(&bin).map_err(|e| format!("The Deleted folder couldn't be made: {e}."))?;
    let (stem, ext) = name.rsplit_once('.').unwrap_or((name, "utl"));
    let mut to = name.to_owned();
    let mut n = 2;
    while disk::exists(&bin.join(&to)) {
        to = format!("{stem} ({n}).{ext}");
        n += 1;
    }
    let bytes = disk::read(path).map_err(|e| format!("{name} couldn't be read: {e}."))?;
    disk::write(&bin.join(&to), bytes).map_err(|e| format!("{name} couldn't be moved: {e}."))?;
    disk::remove_file(path).map_err(|e| format!("{name} couldn't be moved: {e}."))?;
    Ok(format!("{DELETED}/{to}"))
}

impl Native {
    /// A request of the loot editor's.
    pub fn loot_edit(&mut self, ask: LootEdit) -> LootEdited {
        self.loot_edit_inner(ask)
            .unwrap_or_else(LootEdited::refused)
    }

    /// The test the loot editor asked for, once it has been carried out.
    pub fn take_loot_tested(&mut self) -> Option<LootTested> {
        self.loot_edit.tested.take()
    }

    /// Carries out a test asked for, on this frame's world.
    pub(super) fn serve_loot_test(
        &mut self,
        frame: &pyreal_client_runtime::frame_hook::HookFrame<'_>,
    ) {
        let Some((profile, focus)) = self.loot_edit.test.take() else {
            return;
        };
        let (items, focus) =
            self.looting
                .test_items(frame, &profile, focus.map(pyreal_primitives::ObjectId));
        self.loot_edit.tested = Some(LootTested {
            items,
            focus,
            error: None,
        });
    }

    /// The loot folder, made when missing.
    fn loot_folder(&self) -> Result<PathBuf, String> {
        let f = self
            .files
            .as_ref()
            .ok_or("There is no RynthSuite folder, so loot profiles can't be kept.")?;
        let dir = f.loot_dir();
        disk::make_dirs(&dir).map_err(|e| format!("The loot folder couldn't be made: {e}."))?;
        Ok(dir)
    }

    /// Whether `name` is the profile the character's file says Auto-Loot uses.
    fn in_use(&self, name: &str) -> bool {
        self.loot_profile()
            .is_some_and(|p| p.eq_ignore_ascii_case(name))
    }

    /// Writes `u` as `name` in `enc`, keeping the file it replaces as `<name>.bak`.
    fn write_loot_profile(
        &mut self,
        dir: &Path,
        name: &str,
        u: &Utl,
        enc: Encoding,
    ) -> Result<Loaded, String> {
        let text = text_of(u)?;
        let path = path_in(dir, name)?;
        if let Ok(old) = disk::read(&path) {
            let bak = dir.join(format!("{name}.bak"));
            disk::write(&bak, old)
                .map_err(|e| format!("{name}'s backup couldn't be kept: {e}."))?;
        }
        let bytes = encode(&text, enc);
        disk::write(&path, &bytes).map_err(|e| format!("{name} couldn't be written: {e}."))?;
        self.loot_edit
            .seen
            .insert(name.to_lowercase(), (bytes, enc));
        if self.in_use(name) {
            self.looting.set_profile(name, Some(text.as_str()));
            self.stocked = None;
            self.settings_serial = super::next_serial();
        }
        let utl = utl::read(&text).map_err(|e| format!("{name} doesn't read back: {e}."))?;
        Ok(Loaded {
            name: name.to_owned(),
            utl,
        })
    }

    fn loot_edit_inner(&mut self, ask: LootEdit) -> Result<LootEdited, String> {
        match ask {
            LootEdit::Test { utl, focus } => {
                match Profile::read(&utl::write(&utl)) {
                    Ok(p) => self.loot_edit.test = Some((p, focus)),
                    Err(e) => {
                        self.loot_edit.tested = Some(LootTested {
                            error: Some(format!("The profile can't be tried: {e}.")),
                            ..LootTested::default()
                        });
                    }
                }
                Ok(LootEdited::default())
            }
            LootEdit::Open(name) => {
                let dir = self.loot_folder()?;
                let path = path_in(&dir, &name)?;
                let bytes =
                    disk::read(&path).map_err(|e| format!("{name} couldn't be opened: {e}."))?;
                let (text, enc) = decode(&bytes);
                let u = utl::read(&text)
                    .map_err(|e| format!("{name} isn't a loot profile Pyreal reads: {e}."))?;
                self.loot_edit
                    .seen
                    .insert(name.to_lowercase(), (bytes, enc));
                Ok(LootEdited {
                    file: Some(Loaded { name, utl: u }),
                    ..LootEdited::default()
                })
            }
            LootEdit::Save { name, utl, force } => {
                let dir = self.loot_folder()?;
                let path = path_in(&dir, &name)?;
                let seen = self.loot_edit.seen.get(&name.to_lowercase()).cloned();
                let now = disk::read(&path).ok();
                let changed = match (&seen, &now) {
                    (Some((was, _)), Some(now)) => was != now,
                    (None, Some(_)) => true,
                    _ => false,
                };
                if changed && !force {
                    return Ok(LootEdited {
                        conflict: true,
                        failed: true,
                        said: format!(
                            "{name} changed on disk since you opened it. Save anyway, or \
                             Reload to see the file as it is."
                        ),
                        ..LootEdited::default()
                    });
                }
                let enc = seen.map_or(Encoding::Utf8, |(_, e)| e);
                let file = self.write_loot_profile(&dir, &name, &utl, enc)?;
                let mut said = format!("Saved {name}.");
                if self.in_use(&name) {
                    said.push_str(" Auto-Loot uses it now.");
                }
                Ok(LootEdited {
                    file: Some(file),
                    said,
                    ..LootEdited::default()
                })
            }
            LootEdit::SaveAs { name, utl, replace } => {
                let dir = self.loot_folder()?;
                let name = file_name(&name)?;
                let path = path_in(&dir, &name)?;
                let mut said = String::new();
                // Before the old one is moved: a profile that would not read back replaces none.
                text_of(&utl)?;
                if disk::exists(&path) {
                    if !replace {
                        return Ok(LootEdited {
                            exists: true,
                            failed: true,
                            said: format!(
                                "{name} is already there. Replace it? The old one goes to \
                                 Deleted."
                            ),
                            ..LootEdited::default()
                        });
                    }
                    let to = to_deleted(&dir, &path, &name)?;
                    said = format!(" The old {name} is in {to}.");
                }
                let file = self.write_loot_profile(&dir, &name, &utl, Encoding::Utf8)?;
                Ok(LootEdited {
                    file: Some(file),
                    said: format!("Saved as {name}.{said}"),
                    ..LootEdited::default()
                })
            }
            LootEdit::New(typed) => {
                let dir = self.loot_folder()?;
                let name = file_name(&typed)?;
                if disk::exists(&path_in(&dir, &name)?) {
                    return Err(format!("{name} is already there. Choose another name."));
                }
                let empty = Utl {
                    version: 1,
                    ..Utl::default()
                };
                let file = self.write_loot_profile(&dir, &name, &empty, Encoding::Utf8)?;
                Ok(LootEdited {
                    file: Some(file),
                    said: format!("Made {name}. Add its rules, then Save."),
                    ..LootEdited::default()
                })
            }
            LootEdit::Rename { from, to } => {
                let dir = self.loot_folder()?;
                let to = file_name(&to)?;
                let old = path_in(&dir, &from)?;
                let new = path_in(&dir, &to)?;
                if to == from {
                    return Ok(LootEdited::said(format!("It is already {to}.")));
                }
                if !to.eq_ignore_ascii_case(&from) && disk::exists(&new) {
                    return Err(format!("{to} is already there. Choose another name."));
                }
                let bytes =
                    disk::read(&old).map_err(|e| format!("{from} couldn't be read: {e}."))?;
                let (text, enc) = decode(&bytes);
                let u = utl::read(&text)
                    .map_err(|e| format!("The profile {from} could not be read ({e})."))?;
                super::files::named::rename_file(&old, &new)
                    .map_err(|e| format!("{from} couldn't be renamed: {e}."))?;
                let enc = self
                    .loot_edit
                    .seen
                    .remove(&from.to_lowercase())
                    .map_or(enc, |(_, e)| e);
                self.loot_edit.seen.insert(to.to_lowercase(), (bytes, enc));
                let mut said = format!("Renamed {from} to {to}.");
                if self.in_use(&from) {
                    self.point_loot_at(Some(&to))?;
                    said.push_str(" Auto-Loot uses it under its new name.");
                }
                Ok(LootEdited {
                    file: Some(Loaded { name: to, utl: u }),
                    said,
                    gone: Some(from),
                    ..LootEdited::default()
                })
            }
            LootEdit::Delete(name) => {
                let dir = self.loot_folder()?;
                let path = path_in(&dir, &name)?;
                if !disk::exists(&path) {
                    return Err(format!("{name} isn't in the loot folder."));
                }
                let to = to_deleted(&dir, &path, &name)?;
                self.loot_edit.seen.remove(&name.to_lowercase());
                let mut said = format!("Moved {name} to {to}.");
                if self.in_use(&name) {
                    self.point_loot_at(None)?;
                    said.push_str(" Auto-Loot now loots by your Keep marks only.");
                }
                Ok(LootEdited {
                    said,
                    gone: Some(name),
                    ..LootEdited::default()
                })
            }
        }
    }
}

#[cfg(test)]
mod tests;
