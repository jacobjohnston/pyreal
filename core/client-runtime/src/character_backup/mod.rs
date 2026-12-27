//! Character Backup: a record of the character and everything it carries, written a short while
//! after it comes into the world, every minute it stays, and again as it leaves, while the
//! world still holds it.
//!
//! Each character has one record, the newest, zipped: `Character Backups/<world>/<character>.zip`
//! in the settings folder. What a record holds is [`record`]'s, and `docs/character-backup.md`
//! describes it. The game's thread only copies what a record needs, a few objects a frame
//! ([`gather`]); the record is made, zipped and written on a thread of its own.

pub mod gather;
pub mod names;
pub mod record;
mod writer;
pub(crate) mod zip;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use pyreal_client_model::World;
use pyreal_primitives::ObjectId;

pub use record::{About, Left, Occasion};

use crate::app::App;
use crate::background::Queue;
use crate::shell::Shell;
use gather::{Gather, Parts, Work};
use writer::Job;

/// The folder in the settings folder the records go in.
pub const FOLDER: &str = "Character Backups";

/// How long after the character comes into the world its log-in record is made, in seconds: time
/// for the descriptions of what it carries to arrive.
pub const SETTLE: f64 = 10.0;

/// How long after one record the next is made while the character stays, in seconds.
pub const PERIOD: f64 = 60.0;

/// The first of those comes up to this much sooner, by the character's id, so clients started
/// together don't write together.
pub const STAGGER: u32 = 20;

/// How long after a portal or another world change a record waits, in seconds.
pub const CALM: f64 = 5.0;

/// Where one character's record goes and what it says it came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// The world's folder.
    pub folder: PathBuf,
    /// The character's name as a file's: the record is `<file>.zip`, holding `<file>.json`.
    pub file: String,
    pub about: About,
}

/// The character's records: the one being copied and those being written. The object stream holds
/// it, so the record of a character leaving is taken before its world is cleared.
#[derive(Debug, Default)]
pub struct Writer {
    /// The character in the world, while backups are on.
    pub target: Option<Target>,
    gather: Option<Gather>,
    queue: Queue<Job>,
    /// How many characters have left, so a character coming back at once is a new entry.
    pub leavings: u64,
    /// What servers' own windows keep of the character, by name ([`Self::set_part`]).
    pub parts: Parts,
}

impl Writer {
    /// Record `world`'s character on `occasion`, all in this call but the writing: it is copied
    /// now, and any copy under way is dropped. Whether one was made.
    pub fn write(&mut self, world: &World, occasion: Occasion) -> bool {
        self.gather = None;
        if self.target.is_none() {
            return false;
        }
        let Some(copy) = Gather::whole(world, &self.parts, occasion) else {
            return false;
        };
        self.send(copy, occasion, world.appraisal.clock);
        true
    }

    /// Start copying `world`'s character for a record on `occasion`, which [`Self::step`] goes on
    /// with. Whether it was started.
    pub fn begin(&mut self, world: &World, occasion: Occasion) -> bool {
        self.gather = self
            .target
            .as_ref()
            .and_then(|_| Gather::new(world, occasion));
        self.gather.is_some()
    }

    /// One frame's part of the copy under way, handed on to be written once it is whole.
    pub fn step(&mut self, world: &World) -> Work {
        let Some(gather) = self.gather.as_mut() else {
            return Work::default();
        };
        let (work, done) = gather.step(world, &self.parts);
        if done {
            if let Some(gather) = self.gather.take() {
                let occasion = gather.occasion;
                self.send(gather.done(), occasion, world.appraisal.clock);
            }
        }
        work
    }

    /// Whether a record is being copied.
    #[must_use]
    pub fn gathering(&self) -> bool {
        self.gather.is_some()
    }

    /// Whether a record is still being written.
    #[must_use]
    pub fn writing(&self) -> bool {
        self.queue.busy()
    }

    /// No more is recorded of the character in the world; a copy under way is dropped.
    fn stop(&mut self) {
        self.target = None;
        self.gather = None;
    }

    fn send(&mut self, (world, parts): (World, Parts), occasion: Occasion, now: f64) {
        let Some(target) = self.target.clone() else {
            return;
        };
        let job = Job {
            target,
            world,
            parts,
            occasion,
            wall: crate::platform::clock::system_unix_time().map_or(0, |d| d.as_secs()),
            now,
        };
        self.queue.send(job, "character-backup", writer::work());
    }

    /// The character is leaving `world`: its last record is made, and no more for it.
    pub fn leave(&mut self, world: &World, left: Left) {
        if self.target.is_some() {
            self.write(world, Occasion::LogOut(left));
        }
        self.stop();
        self.parts.clear();
        self.leavings += 1;
    }

    /// Keep `json` under `server_data.<name>` in the character's records; empty or not JSON, take
    /// it out.
    pub fn set_part(&mut self, name: &str, json: &str) {
        match serde_json::from_str(json) {
            Ok(v) if !json.is_empty() => {
                self.parts.insert(name.to_owned(), Arc::new(v));
            }
            _ => {
                self.parts.remove(name);
            }
        }
    }

    /// Wait for every write under way. Only as the client closes: never in play.
    pub fn finish(&mut self) {
        self.queue.finish();
    }
}

/// The app's half: whether backups are on, and when the character in the world came in.
#[derive(Debug, Default)]
pub struct Backup {
    pub on: bool,
    /// The character in the world, when it came in, and the writer's leavings then.
    entered: Option<(ObjectId, f64, u64)>,
    /// When the next record is due, once the log-in one is made.
    due: Option<f64>,
    /// When the character was last on its way through a portal.
    travelled: f64,
}

impl<S: Shell> App<S> {
    /// Keep the character's records: on, a target for the character that comes into the world,
    /// its log-in record [`SETTLE`] seconds later and one every [`PERIOD`] after; off, nothing.
    /// Each frame.
    pub fn service_character_backup(&mut self, on: bool) {
        self.backup.on = on;
        let now = self.timer.cur_time;
        let world = &self.objects.world;
        let Some(player) = world.player.filter(|_| on) else {
            self.objects.backup.stop();
            self.backup.entered = None;
            return;
        };
        let leavings = self.objects.backup.leavings;
        if self.backup.entered.map(|(p, _, l)| (p, l)) != Some((player, leavings)) {
            self.backup.entered = Some((player, now, leavings));
            self.backup.due = None;
            self.backup.travelled = f64::NEG_INFINITY;
            self.objects.backup.stop();
        }
        if self.objects.backup.target.is_none() {
            self.objects.backup.target = self.backup_target();
        }
        use pyreal_client_contract::teleport::TeleportAnimState;
        if self.teleport.anim.state != TeleportAnimState::Off {
            self.backup.travelled = now;
        }
        if now - self.backup.travelled < CALM {
            return;
        }
        let writer = &mut self.objects.backup;
        let world = &self.objects.world;
        if writer.gathering() {
            writer.step(world);
            return;
        }
        let entered = self.backup.entered.map_or(now, |(_, at, _)| at);
        let (due, occasion) = match self.backup.due {
            None => (entered + SETTLE, Occasion::LogIn),
            Some(due) => (due, Occasion::Periodic),
        };
        if now >= due && !writer.writing() && writer.begin(world, occasion) {
            let sooner = match occasion {
                Occasion::LogIn => f64::from(player.0 % STAGGER),
                _ => 0.0,
            };
            self.backup.due = Some(now + PERIOD - sooner);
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

#[cfg(test)]
pub(crate) mod tests;
