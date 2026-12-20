//! Where the suite folder is, and how the files of the earlier `automation/` folder come across.
//!
//! The suite folder ([`super::layout`] draws what is in it) is, in order:
//!
//! 1. the folder `PYREAL_RYNTHSUITE_DIR` names, when it is set;
//! 2. `RynthSuite` beside the settings folder (`C:\Games\Pyreal\dev-settings` has
//!    `C:\Games\Pyreal\RynthSuite`);
//! 3. `RynthSuite` inside the settings folder, when the first could not be made.
//!
//! Earlier versions kept the same files in the settings folder's `automation/`. At login, once
//! for each thing, what is there is **copied** into the suite: the old folder is never changed, a
//! file already in the suite is never written over, and `.migrated` (in the suite folder for what
//! the servers share, in a server's folder for that server and its characters) names what was done,
//! so a file the player deletes later is not brought back.

use crate::trace::cat_log;
use pyreal_plugin_api::LogCat;
use std::path::{Path, PathBuf};

use pyreal_client_runtime::platform::files;

use super::layout::{self, safe_name, Files, LIST_KINDS};

/// The suite folder's name beside, or inside, the settings folder.
pub const FOLDER: &str = "RynthSuite";

/// The environment variable that names the suite folder.
pub const ENV: &str = "PYREAL_RYNTHSUITE_DIR";

/// The earlier versions' folder, in the settings folder.
pub const OLD_FOLDER: &str = "automation";

/// The file saying what was copied from the earlier folder.
pub const MARKER: &str = ".migrated";

/// The suite folder for the settings folder `settings`, as the environment names it or as it is
/// found; the folder is made.
#[must_use]
pub fn suite_dir(settings: &Path) -> PathBuf {
    suite_dir_with(settings, std::env::var_os(ENV).as_deref())
}

/// [`suite_dir`] with the variable's value given: it, else `RynthSuite` beside the settings folder,
/// else `RynthSuite` inside it. The first of these that can be made is the one used (the last is
/// returned whatever comes of making it).
#[must_use]
pub fn suite_dir_with(settings: &Path, env: Option<&std::ffi::OsStr>) -> PathBuf {
    let named = env
        .filter(|v| !v.is_empty() && !v.to_string_lossy().trim().is_empty())
        .map(PathBuf::from);
    let beside = settings.parent().map(|p| p.join(FOLDER));
    for dir in named.into_iter().chain(beside) {
        match files::make_dirs(&dir) {
            Ok(()) => return dir,
            Err(e) => cat_log!(
                warn,
                "automation",
                LogCat::General,
                "{} cannot be made, so it is not used: {e}",
                dir.display()
            ),
        }
    }
    let inside = inside(settings);
    if let Err(e) = files::make_dirs(&inside) {
        cat_log!(
            warn,
            "automation",
            LogCat::General,
            "{} was not made: {e}",
            inside.display()
        );
    }
    inside
}

/// `RynthSuite` inside the settings folder: where a host that was not told another keeps it.
#[must_use]
pub fn inside(settings: &Path) -> PathBuf {
    settings.join(FOLDER)
}

/// What a marker file says was done, a line to each thing.
fn marks(path: &Path) -> Vec<String> {
    files::read_to_string(path)
        .map(|t| t.lines().map(|l| l.trim().to_owned()).collect())
        .unwrap_or_default()
}

/// Note in the marker file at `path` that `what` is done.
fn mark(path: &Path, what: &str) -> Result<(), String> {
    let mut lines = marks(path);
    if !lines.iter().any(|l| l == what) {
        lines.push(what.to_owned());
    }
    let mut text = "# What was copied from the earlier automation folder, once each.\n".to_owned();
    for l in lines
        .iter()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
    {
        text.push_str(l);
        text.push('\n');
    }
    layout::write_file(path, text.as_bytes())
}

/// The files directly in `dir` (not its folders, not the files hidden by a leading dot).
fn files_in(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = files::list(dir)
        .unwrap_or_default()
        .into_iter()
        .filter(|p| files::is_file(p))
        .filter(|p| {
            p.file_name()
                .is_some_and(|n| !n.to_string_lossy().starts_with('.'))
        })
        .collect();
    out.sort();
    out
}

/// Whether `dir` holds a file of its own.
fn has_files(dir: &Path) -> bool {
    !files_in(dir).is_empty()
}

/// `from` copied to `to` unless something is at `to` already: whether it was copied.
fn copy_new(from: &Path, to: &Path) -> Result<bool, String> {
    if files::exists(to) {
        return Ok(false);
    }
    let bytes = files::read(from).map_err(|e| format!("{}: {e}", from.display()))?;
    layout::write_file(to, &bytes)?;
    Ok(true)
}

/// Whether a loose file of the earlier folder is one the servers share: the defaults, and the
/// settings, loot and route files of the versions before those, which the move into the new
/// layout reads. Not the logs.
fn shared_file(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".toml") || lower.ends_with(".utl") || lower.ends_with(".nav")
}

/// What one pass copied, by what it was, and what could not be.
#[derive(Default)]
struct Copied {
    counts: Vec<(&'static str, usize)>,
    failed: Vec<String>,
}

impl Copied {
    /// Every file of `from` that `keep` names copied into `to`.
    fn dir(&mut self, what: &'static str, from: &Path, to: &Path, keep: impl Fn(&str) -> bool) {
        let mut n = 0;
        for p in files_in(from) {
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            if !keep(&name) {
                continue;
            }
            match copy_new(&p, &to.join(&name)) {
                Ok(true) => n += 1,
                Ok(false) => {}
                Err(e) => self.failed.push(e),
            }
        }
        self.add(what, n);
    }

    /// One file copied.
    fn one(&mut self, what: &'static str, from: &Path, to: &Path) {
        if !files::exists(from) {
            return;
        }
        match copy_new(from, to) {
            Ok(true) => self.add(what, 1),
            Ok(false) => {}
            Err(e) => self.failed.push(e),
        }
    }

    fn add(&mut self, what: &'static str, n: usize) {
        if n == 0 {
            return;
        }
        match self.counts.iter_mut().find(|(w, _)| *w == what) {
            Some((_, c)) => *c += n,
            None => self.counts.push((what, n)),
        }
    }

    /// The lines saying what was done, `into` being where it went.
    fn lines(&self, from: &Path, into: &str) -> Vec<String> {
        let mut lines = Vec::new();
        if !self.counts.is_empty() {
            let said: Vec<String> = self
                .counts
                .iter()
                .map(|(w, n)| format!("{n} {w}"))
                .collect();
            lines.push(format!(
                "Copied {} from {} into {into}; the old folder is as it was.",
                said.join(", "),
                from.display()
            ));
        }
        for e in &self.failed {
            lines.push(format!("Not copied from the earlier folder: {e}"));
        }
        lines
    }
}

/// The earlier folder's files copied into the suite, each thing once: the lines saying what was
/// brought across. `old` is the earlier folder (the settings folder's `automation/`).
///
/// - Once per suite: its loose files, `defaults.toml` and the shared spend among them.
/// - Once per server: its routes, loot profiles, metas, profiles, layouts and lists (those the
///   suite's folder has no file of yet), and the server's learned weakness rows.
/// - Once per character of a server: its settings file, and its shop ledger.
///
/// A copy that fails is told and tried again at the next login.
pub fn bring_across(f: &Files, old: &Path) -> Vec<String> {
    if files::list(old).is_err() {
        return Vec::new();
    }
    let mut lines = Vec::new();
    // What the servers share.
    let suite_marker = f.root.join(MARKER);
    if !marks(&suite_marker).iter().any(|l| l == "shared") {
        let mut c = Copied::default();
        c.dir("shared files", old, &f.root, shared_file);
        lines.extend(c.lines(old, &f.root.display().to_string()));
        if c.failed.is_empty() {
            if let Err(e) = mark(&suite_marker, "shared") {
                lines.push(e);
            }
        }
    }
    // This server's, and this character's.
    let server = f.server_dir();
    let server_marker = server.join(MARKER);
    let done = marks(&server_marker);
    let who = format!("character {}", safe_name(&f.character));
    let old_world = old.join(safe_name(&f.world));
    if !done.iter().any(|l| l == "server") {
        let mut c = Copied::default();
        for (what, from, to) in [
            ("routes", old.join("routes"), f.routes_dir()),
            ("loot profiles", old.join("loot"), f.loot_dir()),
            ("metas", old.join("metas"), f.metas_dir()),
            ("profiles", old.join("profiles"), f.profiles_dir()),
            ("layouts", old.join("layouts"), f.layouts_dir()),
        ] {
            if !has_files(&to) {
                c.dir(what, &from, &to, |_| true);
            }
        }
        for kind in LIST_KINDS {
            let to = f.lists_dir(kind);
            if !has_files(&to) {
                let what = if kind == layout::BUFF_KIND {
                    "buff profiles"
                } else {
                    "lists"
                };
                c.dir(what, &old.join("lists").join(kind), &to, |_| true);
            }
        }
        for name in [
            crate::automation::weakness::LEARNED_FILE,
            crate::automation::weakness::WORLD_FILE,
            crate::automation::weakness::SEED_FILE,
        ] {
            c.one("weakness files", &old_world.join(name), &server.join(name));
        }
        lines.extend(c.lines(old, &server.display().to_string()));
        if c.failed.is_empty() {
            if let Err(e) = mark(&server_marker, "server") {
                lines.push(e);
            }
        }
    }
    if !done.contains(&who) {
        let mut c = Copied::default();
        let name = safe_name(&f.character);
        c.one(
            "character settings file",
            &old_world.join(format!("{name}.toml")),
            &f.character_path(),
        );
        lines.extend(c.lines(old, &server.display().to_string()));
        if c.failed.is_empty() {
            if let Err(e) = mark(&server_marker, &who) {
                lines.push(e);
            }
        }
    }
    for l in &lines {
        cat_log!(info, "automation", LogCat::General, "automation files: {l}");
    }
    lines
}
