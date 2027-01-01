//! The swap of an install's files for an update's, and the way back.
//!
//! It is done by the new program, started with [`FINISH_ARG`](crate::FINISH_ARG) from the update's
//! folder, while no client of the install runs. The old files are kept until the new client shows
//! its first screen.
//!
//! In a folder each file is moved aside and the new one moved in, by name, the program itself last
//! and in one step, so an install always has a program that starts: one that finds a swap half
//! done puts the old files back ([`recover`]). Nothing else in the folder is touched. A Mac app is
//! exchanged whole in one step.
//!
//! The files in the update's folder say how far it is:
//!
//! | file | says |
//! |---|---|
//! | `update.json` | the update is ready ([`Plan`]) |
//! | `swapping` | the files are being moved |
//! | `swapped` | the new files are in place |
//! | `started` | the new client shows its first screen |
//! | `failed` | the old files are back, and why |

use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::in_use;
use crate::place::{Install, Kind, PROGRAM};

/// The unpacked update's folder in the update's folder, and the old files'.
pub const NEW_DIR: &str = "new";
const OLD_DIR: &str = "old";

const PLAN: &str = "update.json";
const SWAPPING: &str = "swapping";
const SWAPPED: &str = "swapped";
const STARTED: &str = "started";
const FAILED: &str = "failed";

/// How long the clients of the install may take to close.
const CLOSE_WITHIN: Duration = Duration::from_secs(120);

/// How long a move waits for another program, such as a virus scanner, to let go of a file.
const MOVE_WITHIN: Duration = Duration::from_secs(if cfg!(windows) { 20 } else { 0 });

/// What the new client is given to show its first screen; one still running then is left alone.
const START_WITHIN: Duration = Duration::from_secs(300);

/// A swap to be done.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    pub install: Install,
    /// The installed version, and the update's.
    pub from: String,
    pub version: String,
    /// The update's files, below its folder; none for an app, which is one.
    pub files: Vec<PathBuf>,
    /// The install's lock file, the new client's switches and the folder it starts in.
    #[serde(default)]
    pub lock: Option<PathBuf>,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub start_in: Option<PathBuf>,
}

impl Plan {
    pub(crate) fn new(install: &Install, from: &str, version: &str, files: Vec<PathBuf>) -> Self {
        Self {
            install: install.clone(),
            from: from.to_owned(),
            version: version.to_owned(),
            files,
            lock: None,
            args: Vec::new(),
            start_in: None,
        }
    }

    fn work(&self) -> PathBuf {
        self.install.work_dir()
    }

    fn mark(&self, name: &str) -> PathBuf {
        self.work().join(name)
    }

    pub(crate) fn save(&self) -> Result<(), String> {
        let bytes = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        let part = self.mark("update.json.part");
        std::fs::write(&part, bytes)
            .and_then(|()| std::fs::rename(&part, self.mark(PLAN)))
            .map_err(|e| crate::trouble("save the update", &e))
    }

    fn load(work: &Path) -> Option<Self> {
        serde_json::from_slice(&std::fs::read(work.join(PLAN)).ok()?).ok()
    }

    /// Where the update's file `name` goes: the program keeps the name the player gave it.
    fn place_of(&self, name: &Path) -> PathBuf {
        if name == Path::new(PROGRAM) {
            self.install.program_path()
        } else {
            self.install.root.join(name)
        }
    }

    /// The files but the program, which goes last.
    fn others(&self) -> impl Iterator<Item = &PathBuf> {
        self.files.iter().filter(|f| *f != Path::new(PROGRAM))
    }
}

/// What an earlier run left of an update.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Found {
    Nothing,
    /// This version waits for a restart.
    Ready(String),
    /// The old version is back, and why.
    Failed(String),
    /// This client is the update, started for the first time.
    Updated,
}

/// What is in the update's folder of `install`, for a client of version `current`.
pub(crate) fn found(install: &Install, current: &str) -> Found {
    let work = install.work_dir();
    if let Ok(why) = std::fs::read_to_string(work.join(FAILED)) {
        return Found::Failed(why);
    }
    let Some(plan) = Plan::load(&work) else {
        return Found::Nothing;
    };
    if plan.version == current {
        Found::Updated
    } else if plan.from == current
        && !work.join(SWAPPED).exists()
        && plan.install.program_in(&work.join(NEW_DIR)).is_file()
    {
        Found::Ready(plan.version)
    } else {
        // Left by a version that was replaced by hand.
        clean(install);
        Found::Nothing
    }
}

/// Whether a swap of `install` is under way or stopped halfway.
pub(crate) fn halfway(install: &Install) -> bool {
    install.work_dir().join(SWAPPING).exists()
}

/// Puts back the old files of a swap that stopped halfway. `current` is the running program's
/// version.
pub(crate) fn recover(install: &Install, current: &str) -> Result<(), String> {
    if !halfway(install) {
        return Ok(());
    }
    let work = install.work_dir();
    let Some(plan) = Plan::load(&work) else {
        return Ok(());
    };
    if plan.version == current {
        // The program moves last, so all of it did.
        return std::fs::rename(work.join(SWAPPING), work.join(SWAPPED)).map_err(|e| e.to_string());
    }
    put_back(&plan).map_err(|e| e.to_string())?;
    fail(&plan, "The update was interrupted.");
    Ok(())
}

/// Starts the new program to finish the update `install` has ready, and then the new client with
/// `args`.
pub(crate) fn start_finishing(
    install: &Install,
    args: &[String],
    lock: Option<&Path>,
) -> Result<(), String> {
    let work = install.work_dir();
    let mut plan = Plan::load(&work).ok_or("The update is gone. Download it again.")?;
    // Where the folder is now.
    plan.install = install.clone();
    plan.lock = lock.map(Path::to_path_buf);
    plan.args = args.to_vec();
    plan.start_in = std::env::current_dir().ok();
    plan.save()?;
    let new = install.program_in(&work.join(NEW_DIR));
    let program = match install.kind {
        Kind::Bundle => new,
        Kind::Folder => {
            // A copy, so the program itself can be moved into place.
            let copy = work.join(format!("finish{}", std::env::consts::EXE_SUFFIX));
            std::fs::copy(&new, &copy).map_err(|e| crate::trouble("start the update", &e))?;
            copy
        }
    };
    let mut cmd = quiet(&program);
    cmd.arg(crate::FINISH_ARG).arg(work.join(PLAN));
    // Not in the update's folder, which is removed.
    cmd.current_dir(std::env::temp_dir());
    cmd.spawn()
        .map(|_| ())
        .map_err(|e| crate::trouble("start the update", &e))
}

/// `program` started apart from this one, with nothing read or written.
fn quiet(program: &Path) -> Command {
    let mut cmd = Command::new(program);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
    cmd
}

/// The whole of what the program started with [`FINISH_ARG`](crate::FINISH_ARG) does with the plan
/// at `path`: whether the new client runs.
#[must_use]
pub fn finish(path: &Path) -> bool {
    let Some(plan) = path.parent().and_then(Plan::load) else {
        return false;
    };
    finish_using(&plan, CLOSE_WITHIN, START_WITHIN, |plan| {
        let mut cmd = quiet(&plan.install.program_path());
        cmd.args(&plan.args);
        if let Some(dir) = &plan.start_in {
            cmd.current_dir(dir);
        }
        cmd.spawn()
    })
}

/// [`finish`], with `start` starting the installed program.
pub(crate) fn finish_using(
    plan: &Plan,
    close_within: Duration,
    start_within: Duration,
    start: impl Fn(&Plan) -> io::Result<Child>,
) -> bool {
    let hold = || match &plan.lock {
        Some(path) => in_use::closed(path, close_within).map(Some),
        None => Ok(None),
    };
    // The update stays ready when a client never closed.
    let Ok(held) = hold() else {
        return false;
    };
    if let Err(e) = swap(plan) {
        let why = crate::trouble("replace Pyreal's files", &e);
        if put_back(plan).is_ok() {
            fail(plan, &why);
        }
        drop(held);
        let _ = start(plan);
        return false;
    }
    drop(held);
    let why = match start(plan) {
        Ok(child) => match watch(plan, child, start_within) {
            None => return true,
            Some(status) => format!("The new version closed as it started ({status})."),
        },
        Err(e) => format!("The new version did not start: {e}"),
    };
    let Ok(held) = hold() else {
        return false;
    };
    if put_back(plan).is_ok() {
        fail(plan, &why);
    }
    drop(held);
    let _ = start(plan);
    false
}

/// Waits for the new client's first screen: how it ended when it failed before it.
fn watch(plan: &Plan, mut child: Child, within: Duration) -> Option<ExitStatus> {
    let until = Instant::now() + within;
    while Instant::now() < until {
        if plan.mark(STARTED).exists() || !plan.work().exists() {
            return None;
        }
        if let Ok(Some(status)) = child.try_wait() {
            // Closed by the player before it was up.
            return (!status.success() && !plan.mark(STARTED).exists()).then_some(status);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    None
}

/// Notes that the old files are back, and why.
fn fail(plan: &Plan, why: &str) {
    let _ = std::fs::write(plan.mark(FAILED), why);
}

/// Moves the new files in and the old ones aside.
fn swap(plan: &Plan) -> io::Result<()> {
    let (new, old) = (plan.mark(NEW_DIR), plan.mark(OLD_DIR));
    std::fs::write(plan.mark(SWAPPING), b"")?;
    match plan.install.kind {
        Kind::Bundle => exchange(&new.join("Pyreal.app"), &plan.install.root)?,
        Kind::Folder => {
            std::fs::create_dir_all(&old)?;
            // The old program is copied, so there is one in place the whole time.
            let program = plan.install.program_path();
            std::fs::copy(&program, old.join(PROGRAM))?;
            for name in plan.others() {
                let place = plan.place_of(name);
                if place.exists() {
                    move_to(&place, &old.join(name))?;
                }
                move_to(&new.join(name), &place)?;
            }
            move_to(&new.join(PROGRAM), &program)?;
        }
    }
    std::fs::rename(plan.mark(SWAPPING), plan.mark(SWAPPED))
}

/// Puts the old files back, whether the swap was done or stopped anywhere in it.
fn put_back(plan: &Plan) -> io::Result<()> {
    let (new, old) = (plan.mark(NEW_DIR), plan.mark(OLD_DIR));
    match plan.install.kind {
        Kind::Bundle => {
            if plan.mark(SWAPPED).exists() {
                exchange(&new.join("Pyreal.app"), &plan.install.root)?;
            }
        }
        Kind::Folder => {
            // Half done again until the last file is back.
            if plan.mark(SWAPPED).exists() {
                std::fs::rename(plan.mark(SWAPPED), plan.mark(SWAPPING))?;
            }
            let program = plan.install.program_path();
            if !new.join(PROGRAM).exists() && old.join(PROGRAM).exists() {
                move_to(&old.join(PROGRAM), &program)?;
            }
            for name in plan.others() {
                let place = plan.place_of(name);
                // The new file goes back first, so this can stop and start again anywhere.
                if !new.join(name).exists() && place.exists() {
                    move_to(&place, &new.join(name))?;
                }
                if old.join(name).exists() {
                    move_to(&old.join(name), &place)?;
                }
            }
        }
    }
    for done in [SWAPPING, SWAPPED, PLAN] {
        crate::remove(&plan.mark(done));
    }
    Ok(())
}

/// Moves `from` to `to`, over what is there, waiting for a program that holds either.
fn move_to(from: &Path, to: &Path) -> io::Result<()> {
    if let Some(dir) = to.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let until = Instant::now() + MOVE_WITHIN;
    loop {
        match std::fs::rename(from, to) {
            Err(e) if from.exists() && Instant::now() < until => {
                tracing::debug!("{}: {e}", from.display());
                std::thread::sleep(Duration::from_millis(100));
            }
            done => return done,
        }
    }
}

/// Exchanges two app bundles in one step.
#[cfg(target_os = "macos")]
fn exchange(a: &Path, b: &Path) -> io::Result<()> {
    use rustix::fs::{renameat_with, RenameFlags, CWD};
    renameat_with(CWD, a, CWD, b, RenameFlags::EXCHANGE).map_err(io::Error::from)
}

#[cfg(not(target_os = "macos"))]
fn exchange(_: &Path, _: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

/// Tells the program that swapped the files that the new client is up.
pub(crate) fn say_started(install: &Install) {
    let _ = std::fs::write(install.work_dir().join(STARTED), b"");
}

/// Removes the update's folder.
pub(crate) fn clean(install: &Install) {
    crate::remove(&install.work_dir());
}

/// [`clean`], once the program that swapped the files has ended and its own file can go.
pub(crate) fn clean_when_free(install: &Install) {
    for _ in 0..60 {
        std::thread::sleep(Duration::from_millis(500));
        clean(install);
        if !install.work_dir().exists() {
            return;
        }
    }
}
