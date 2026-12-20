//! Character Backup: a record of the character and everything it carries, written a short while
//! after it comes into the world and again as it leaves, while the world still holds it.
//!
//! Each character has one record, the newest, zipped: `Character Backups/<world>/<character>.zip`
//! in the settings folder. What a record holds is [`record`]'s, and `docs/character-backup.md`
//! describes it.

pub mod names;
pub mod record;
pub(crate) mod zip;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;

use pyreal_client_model::World;
use pyreal_primitives::ObjectId;

pub use record::{About, Left, Occasion};

use crate::app::App;
use crate::platform::files;
use crate::shell::Shell;

/// The folder in the settings folder the records go in.
pub const FOLDER: &str = "Character Backups";

/// How long after the character comes into the world its log-in record is made, in seconds: time
/// for the descriptions of what it carries to arrive.
pub const SETTLE: f64 = 10.0;

/// Where one character's record goes and what it says it came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// The world's folder.
    pub folder: PathBuf,
    /// The character's name as a file's: the record is `<file>.zip`, holding `<file>.json`.
    pub file: String,
    pub about: About,
}

/// The character's records and the writes under way. The object stream holds it, so the
/// record of a character leaving is made before its world is cleared.
#[derive(Debug, Default)]
pub struct Writer {
    /// The character in the world, while backups are on.
    pub target: Option<Target>,
    writes: Vec<JoinHandle<()>>,
    /// How many characters have left, so a character coming back at once is a new entry.
    pub leavings: u64,
    /// What servers' own windows keep of the character, by name ([`Self::set_part`]).
    pub parts: BTreeMap<String, serde_json::Value>,
}

impl Writer {
    /// Record `world`'s character on `occasion`, over its last record. The record is made now
    /// and written on a thread of its own, after any write still under way. Whether one was made.
    pub fn write(&mut self, world: &World, occasion: Occasion) -> bool {
        let Some(target) = &self.target else {
            return false;
        };
        let wall = crate::platform::clock::system_unix_time().map_or(0, |d| d.as_secs());
        let Some(mut value) =
            record::record(world, &target.about, occasion, wall, world.appraisal.clock)
        else {
            return false;
        };
        record::add_parts(&mut value, world, &self.parts);
        let folder = target.folder.clone();
        let file = target.file.clone();
        let host = files::host();
        let job = move || {
            files::install(host);
            save(&folder, &file, wall, &value);
        };
        // The newest record is the one left, so the writes land in turn.
        self.finish();
        match std::thread::Builder::new()
            .name("character-backup".into())
            .spawn(job)
        {
            Ok(h) => self.writes.push(h),
            Err(error) => tracing::warn!(%error, "the character backup could not be written"),
        }
        true
    }

    /// The character is leaving `world`: its last record is made, and no more for it.
    pub fn leave(&mut self, world: &World, left: Left) {
        if self.target.is_some() {
            self.write(world, Occasion::LogOut(left));
            self.target = None;
        }
        self.parts.clear();
        self.leavings += 1;
    }

    /// Keep `json` under `server_data.<name>` in the character's records; empty or not JSON, take
    /// it out.
    pub fn set_part(&mut self, name: &str, json: &str) {
        match serde_json::from_str(json) {
            Ok(v) if !json.is_empty() => {
                self.parts.insert(name.to_owned(), v);
            }
            _ => {
                self.parts.remove(name);
            }
        }
    }

    /// Wait for every write under way.
    pub fn finish(&mut self) {
        for h in self.writes.drain(..) {
            let _ = h.join();
        }
    }

    /// Let go of the writes that are done.
    fn reap(&mut self) {
        let (done, going): (Vec<_>, Vec<_>) =
            self.writes.drain(..).partition(JoinHandle::is_finished);
        self.writes = going;
        for h in done {
            let _ = h.join();
        }
    }
}

/// The app's half: whether backups are on, and when the character in the world came in.
#[derive(Debug, Default)]
pub struct Backup {
    pub on: bool,
    /// The character in the world, when it came in, and the writer's leavings then.
    entered: Option<(ObjectId, f64, u64)>,
    logged_in: bool,
}

impl<S: Shell> App<S> {
    /// Keep the character's records: on, a target for the character that comes into the world
    /// and its log-in record [`SETTLE`] seconds later; off, nothing. Each frame.
    pub fn service_character_backup(&mut self, on: bool) {
        self.backup.on = on;
        self.objects.backup.reap();
        let now = self.timer.cur_time;
        let Some(player) = self.objects.world.player.filter(|_| on) else {
            self.objects.backup.target = None;
            self.backup.entered = None;
            return;
        };
        let leavings = self.objects.backup.leavings;
        if self.backup.entered.map(|(p, _, l)| (p, l)) != Some((player, leavings)) {
            self.backup.entered = Some((player, now, leavings));
            self.backup.logged_in = false;
            self.objects.backup.target = None;
        }
        if self.objects.backup.target.is_none() && !self.backup.logged_in {
            self.objects.backup.target = self.backup_target();
        }
        let since = self.backup.entered.map_or(0.0, |(_, at, _)| now - at);
        if !self.backup.logged_in && since >= SETTLE && self.objects.backup.target.is_some() {
            let world = &self.objects.world;
            self.backup.logged_in = self.objects.backup.write(world, Occasion::LogIn);
        }
    }

    /// The character's records' folder and what they say of where they came from; `None` until
    /// the character and its name are known, and with no settings folder.
    fn backup_target(&self) -> Option<Target> {
        let settings = self
            .cfg
            .preferences_file
            .parent()
            .filter(|d| !d.as_os_str().is_empty())?;
        let world = &self.objects.world;
        let me = world.weenie(world.player?)?;
        let character = Some(me.pwd.name.as_str())
            .filter(|s| !s.is_empty())
            .or(self.host_state.entered_character.as_deref())
            .filter(|s| !s.is_empty())?;
        let world_name = self.host_state.world_name.clone().unwrap_or_default();
        let place = if world_name.is_empty() {
            format!("{} {}", self.cfg.host, self.cfg.port)
        } else {
            format!("{world_name} ({} {})", self.cfg.host, self.cfg.port)
        };
        let account = Some(world.player_system.account.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(&self.cfg.account);
        let id = self.interaction.client_build_id;
        Some(Target {
            folder: settings.join(FOLDER).join(folder_name(&place)),
            file: folder_name(character),
            about: About {
                world: world_name,
                host: self.cfg.host.clone(),
                port: self.cfg.port,
                era: self.host_state.era.name().to_owned(),
                wire: if self.cfg.wire_1999 { "1999" } else { "later" }.to_owned(),
                account: account.to_owned(),
                client_version: id.rsplit(' ').next().unwrap_or(id).to_owned(),
            },
        })
    }
}

/// `name` as a folder's name: no separators or characters a file system refuses, no leading or
/// trailing dots and spaces.
#[must_use]
pub fn folder_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let trimmed = cleaned.trim_matches(|c: char| c == '.' || c.is_whitespace());
    if trimmed.is_empty() {
        "_".to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// The record's file: `<folder>/<file>.zip`.
#[must_use]
pub fn record_path(folder: &Path, file: &str) -> PathBuf {
    folder.join(format!("{file}.zip"))
}

/// Write one record, zipped, over the character's last.
fn save(folder: &Path, file: &str, wall: u64, value: &serde_json::Value) {
    let path = record_path(folder, file);
    let written = serde_json::to_vec_pretty(value)
        .map_err(std::io::Error::other)
        .and_then(|json| zip::one_file(&format!("{file}.json"), &json, wall))
        .and_then(|bytes| {
            files::make_dirs(folder)?;
            files::write(&path, bytes)
        });
    match written {
        Ok(()) => tracing::info!("character backup written: {}", path.display()),
        Err(error) => tracing::warn!(%error, "the character backup could not be written"),
    }
}

#[cfg(test)]
mod tests;
