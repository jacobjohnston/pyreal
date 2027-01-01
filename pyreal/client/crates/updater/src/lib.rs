//! Updates an installed Pyreal in place: the release downloaded, its signature checked, and its
//! files swapped for the old ones once Pyreal has closed.
//!
//! **Depends on** no other crate of Pyreal's. **Used by** the client, which shows the steps and
//! starts them. Its example `release-key` signs a release as this crate checks it ([`sums`]).
//!
//! **Must never** touch a file it did not install, or change anything while a Pyreal of the same
//! install runs.
//!
//! 1. [`Updater::begin`] downloads the release ([`fetch`]) into a folder beside the install
//!    ([`place`]), checks it against the release's signed checksums ([`sums`]), unpacks it
//!    ([`unpack`]) and starts it once for its version.
//! 2. [`Updater::restart`] starts the new program with [`FINISH_ARG`], and the client quits.
//! 3. That program waits until every client of the install has closed ([`in_use`]), swaps the files
//!    and starts the new client ([`swap`]). A new client that ends before its first screen is
//!    swapped back for the old one, and so is a swap that could not finish.

pub mod fetch;
pub mod in_use;
pub mod place;
pub mod sums;
pub mod swap;
pub mod unpack;

#[cfg(test)]
mod tests;

use std::cell::OnceCell;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;

use in_use::InUse;
use place::{Blocked, Install};
use swap::{Found, Plan};

/// The argument the new program is started with to finish an update; the plan's path follows it.
pub const FINISH_ARG: &str = "--finish-update";

/// Where releases are downloaded from, and the key their checksums are signed with.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Source {
    /// The addresses that hold a folder for each release, in the order they are asked.
    pub bases: Vec<String>,
    /// The fingerprint of the key releases are signed with, in hex ([`sums`]).
    pub key: String,
}

impl Source {
    /// The website's copies at `downloads`, then the releases of the repository at `repo`, signed
    /// with `key`; none without a key or an address.
    #[must_use]
    pub fn new(downloads: Option<&str>, repo: Option<&str>, key: Option<&str>) -> Option<Self> {
        let named = |u: Option<&str>| {
            u.map(|u| u.trim().trim_end_matches('/').to_owned())
                .filter(|u| !u.is_empty())
        };
        let bases: Vec<String> = [
            named(downloads),
            named(repo).map(|r| format!("{r}/releases/download")),
        ]
        .into_iter()
        .flatten()
        .collect();
        let key = named(key)?;
        (!bases.is_empty()).then_some(Self { bases, key })
    }
}

/// How far an update is.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Step {
    /// Nothing asked for yet.
    #[default]
    Idle,
    Downloading {
        percent: u8,
    },
    /// Downloaded: being checked and unpacked.
    Preparing,
    /// The player's Cancel is being followed.
    Stopping,
    /// Waiting for a restart.
    Ready,
    /// Why it did not work, and whether trying again may; the installed client is as it was.
    Failed {
        why: String,
        again: bool,
    },
}

/// What the preparing thread and the client share.
#[derive(Debug, Default)]
pub(crate) struct Progress {
    pub(crate) done: AtomicU64,
    pub(crate) total: AtomicU64,
    pub(crate) preparing: AtomicBool,
    pub(crate) cancel: AtomicBool,
}

impl Progress {
    fn percent(&self) -> u8 {
        let total = self.total.load(Ordering::Relaxed).max(1);
        let done = self.done.load(Ordering::Relaxed).min(total);
        u8::try_from(done * 100 / total).unwrap_or(100)
    }
}

/// The thread preparing an update, and its answer.
#[derive(Debug)]
struct Working {
    progress: Arc<Progress>,
    answer: mpsc::Receiver<Result<Plan, String>>,
}

/// The updates of the install this client runs from.
#[derive(Debug)]
pub struct Updater {
    install: Result<Install, Blocked>,
    /// [`Install::writable`], tried once it is asked.
    writable: OnceCell<Result<(), Blocked>>,
    source: Option<Source>,
    /// The running client's version.
    current: String,
    step: Step,
    /// The version [`Step::Ready`] holds.
    ready: Option<String>,
    working: Option<Working>,
    in_use: Option<InUse>,
    /// Whether this is the first start after an update.
    updated: bool,
}

impl Updater {
    /// The updates of the install `exe` is the program of, with what an earlier run left beside
    /// it. `in_use` is this client's hold on the install.
    #[must_use]
    pub fn open(exe: &Path, source: Option<Source>, current: &str, in_use: Option<InUse>) -> Self {
        let install = if source.is_some() {
            Install::of(exe)
        } else {
            Err(Blocked::NotOffered)
        };
        let mut me = Self {
            install,
            writable: OnceCell::new(),
            source,
            current: current.to_owned(),
            step: Step::Idle,
            ready: None,
            working: None,
            in_use,
            updated: false,
        };
        if let Ok(install) = &me.install {
            match swap::found(install, current) {
                Found::Nothing => {}
                Found::Ready(version) => {
                    me.step = Step::Ready;
                    me.ready = Some(version);
                }
                Found::Failed(why) => {
                    tracing::warn!("the last update did not finish: {why}");
                    me.step = Step::Failed { why, again: false };
                    swap::clean(install);
                }
                Found::Updated => me.updated = true,
            }
        }
        me
    }

    /// Whether an update can be installed here, or why not.
    ///
    /// # Errors
    /// What stops it.
    pub fn can_install(&self) -> Result<(), Blocked> {
        let install = self.install.as_ref().map_err(|b| *b)?;
        *self.writable.get_or_init(|| install.writable())
    }

    /// How far the update to `version` is.
    #[must_use]
    pub fn step(&self, version: &str) -> Step {
        match &self.step {
            // One made ready for an older release is not this one.
            Step::Ready if self.ready.as_deref() != Some(version) => Step::Idle,
            step => step.clone(),
        }
    }

    /// The first screen is up: the program that swapped the files is told the new client works,
    /// and what the update left is removed.
    pub fn started(&mut self) {
        if !std::mem::take(&mut self.updated) {
            return;
        }
        if let Ok(install) = self.install.clone() {
            swap::say_started(&install);
            let _ = std::thread::Builder::new()
                .name("update-clean".into())
                .spawn(move || swap::clean_when_free(&install));
        }
    }

    /// Download and prepare `version`, off this thread.
    pub fn begin(&mut self, version: &str) {
        if self.working.is_some() {
            return;
        }
        let (Ok(install), Some(source)) = (self.install.clone(), self.source.clone()) else {
            return;
        };
        let progress = Arc::new(Progress::default());
        let (tx, rx) = mpsc::channel();
        let (shared, version, current) = (
            Arc::clone(&progress),
            version.to_owned(),
            self.current.clone(),
        );
        let spawned = std::thread::Builder::new()
            .name("update".into())
            .spawn(move || {
                // Plain http only from this computer, which a test's release is served on.
                let here = |b: &String| b.starts_with("http://127.0.0.1:");
                let web = fetch::Web::new(&current, !source.bases.iter().any(here));
                let _ = tx.send(prepare(
                    &install, &source, &web, &current, &version, &shared,
                ));
            });
        self.ready = None;
        match spawned {
            Ok(_) => {
                self.step = Step::Downloading { percent: 0 };
                self.working = Some(Working {
                    progress,
                    answer: rx,
                });
            }
            Err(e) => {
                self.step = Step::Failed {
                    why: format!("The update did not start: {e}"),
                    again: true,
                }
            }
        }
    }

    /// Stop the download and throw it away.
    pub fn cancel(&mut self) {
        if let Some(work) = &self.working {
            work.progress.cancel.store(true, Ordering::Relaxed);
            self.step = Step::Stopping;
        }
    }

    /// Take in how far the work is.
    pub fn poll(&mut self) {
        let Some(Working { progress, answer }) = &self.working else {
            return;
        };
        let got = match answer.try_recv() {
            Ok(got) => got,
            Err(mpsc::TryRecvError::Empty) => {
                if self.step != Step::Stopping {
                    self.step = if progress.preparing.load(Ordering::Relaxed) {
                        Step::Preparing
                    } else {
                        Step::Downloading {
                            percent: progress.percent(),
                        }
                    };
                }
                return;
            }
            Err(mpsc::TryRecvError::Disconnected) => Err("The update stopped.".to_owned()),
        };
        let cancelled = progress.cancel.load(Ordering::Relaxed);
        self.working = None;
        if cancelled {
            if let Ok(install) = &self.install {
                swap::clean(install);
            }
            self.step = Step::Idle;
            return;
        }
        self.step = match got {
            Ok(plan) => {
                tracing::info!("Pyreal {} is ready to install", plan.version);
                self.ready = Some(plan.version);
                Step::Ready
            }
            Err(e) => {
                tracing::warn!("the update failed: {e}");
                Step::Failed {
                    why: e,
                    again: true,
                }
            }
        };
    }

    /// Start the program that swaps the files once this client has closed, and then the new client
    /// with `args`. The client must quit next.
    ///
    /// # Errors
    /// Another client of this install is open, or the program did not start.
    pub fn restart(&mut self, args: &[String]) -> Result<(), String> {
        let Ok(install) = &self.install else {
            return Err("This copy of Pyreal cannot be updated in place.".to_owned());
        };
        if let Some(hold) = &mut self.in_use {
            if !hold.alone() {
                return Err("Close your other Pyreal windows, then restart to update.".to_owned());
            }
        }
        let lock = self.in_use.as_ref().map(|h| h.path().to_path_buf());
        swap::start_finishing(install, args, lock.as_deref())
    }
}

/// What a client does first, before it reads any of its files: wait for a swap under way, undo one
/// that stopped halfway, and hold the install `exe` is the program of while the client runs.
/// `dir` is the settings folder and `current` the client's version.
#[must_use]
pub fn enter(exe: &Path, dir: &Path, current: &str) -> Option<InUse> {
    const PATIENCE: Duration = Duration::from_secs(60);
    let lock = lock_path(dir, exe);
    if let Ok(install) = Install::of(exe) {
        if swap::halfway(&install) {
            let undone = in_use::closed(&lock, PATIENCE)
                .map_err(|e| e.to_string())
                .and_then(|_alone| swap::recover(&install, current));
            if let Err(e) = undone {
                tracing::error!("the update that stopped halfway was not undone: {e}");
            }
        }
    }
    match InUse::hold(&lock, PATIENCE) {
        Ok(hold) => Some(hold),
        Err(e) => {
            tracing::warn!("{}: {e}", lock.display());
            None
        }
    }
}

/// Download, check and unpack `version` for `install`, and keep the plan of its swap.
fn prepare(
    install: &Install,
    source: &Source,
    web: &fetch::Web,
    current: &str,
    version: &str,
    progress: &Progress,
) -> Result<Plan, String> {
    let file = place::release_file(version).ok_or("This system has no release.")?;
    let work = install.work_dir();
    std::fs::create_dir_all(&work).map_err(|e| trouble("make the update's folder", &e))?;
    // One client of the install at a time.
    let busy = std::fs::File::create(work.join("busy"))
        .map_err(|e| trouble("make the update's folder", &e))?;
    if busy.try_lock().is_err() {
        return Err("Another Pyreal window is already updating.".to_owned());
    }
    let sums = sums::signed(web, source, version)?;
    let want = sums
        .get(&file)
        .ok_or_else(|| format!("The release does not list {file}."))?;
    let archive = work.join(&file);
    forget_others(&work, &file);
    let got = fetch::file(
        web,
        &source.at(version, &file),
        &archive,
        &progress.done,
        &progress.total,
        &progress.cancel,
    )
    .inspect_err(|e| {
        // What arrived is kept to carry on from, unless it fills the disk.
        if e == NO_ROOM {
            remove(&archive);
        }
    })?;
    if got != *want {
        let _ = std::fs::remove_file(&archive);
        return Err("The download is damaged. Try again.".to_owned());
    }
    progress.preparing.store(true, Ordering::Relaxed);
    let new = work.join(swap::NEW_DIR);
    let unpacked = unpack::release(&archive, &new, install).and_then(|files| {
        unpack::says_version(&install.program_in(&new), version)?;
        Ok(files)
    });
    remove(&archive);
    let files = unpacked.inspect_err(|_| remove(&new))?;
    if progress.cancel.load(Ordering::Relaxed) {
        return Err("Cancelled.".to_owned());
    }
    let plan = Plan::new(install, current, version, files);
    plan.save()?;
    Ok(plan)
}

impl Source {
    /// The addresses of `version`'s file `name`.
    fn at(&self, version: &str, name: &str) -> Vec<String> {
        self.bases
            .iter()
            .map(|b| format!("{b}/v{version}/{name}"))
            .collect()
    }
}

/// Removes what an earlier update left in `work`, all but its lock and a download of `keep`.
fn forget_others(work: &Path, keep: &str) {
    let Ok(entries) = std::fs::read_dir(work) else {
        return;
    };
    for path in entries.filter_map(Result::ok).map(|e| e.path()) {
        let name = path.file_name().unwrap_or_default();
        if name == keep || name == "busy" {
            continue;
        }
        remove(&path);
    }
}

/// Removes the file or folder at `path`, when it is there.
fn remove(path: &Path) {
    let gone = match std::fs::symlink_metadata(path) {
        Ok(m) if m.is_dir() => std::fs::remove_dir_all(path),
        Ok(_) => std::fs::remove_file(path),
        Err(_) => return,
    };
    if let Err(e) = gone {
        tracing::debug!("{} was not removed: {e}", path.display());
    }
}

const NO_ROOM: &str = "There is not enough room on the disk for the update.";

/// What the player is told when `doing` failed with `e`.
fn trouble(doing: &str, e: &std::io::Error) -> String {
    match e.kind() {
        std::io::ErrorKind::StorageFull => NO_ROOM.to_owned(),
        _ => format!("Could not {doing}: {e}"),
    }
}

/// The path of the lock file for the install `exe` is the program of, kept in `dir`.
#[must_use]
pub fn lock_path(dir: &Path, exe: &Path) -> PathBuf {
    use sha2::{Digest, Sha256};
    let root = place::root_of(exe);
    let hash = Sha256::digest(root.as_os_str().as_encoded_bytes());
    let name: String = hash.iter().take(8).map(|b| format!("{b:02x}")).collect();
    dir.join("running").join(format!("{name}.lock"))
}
