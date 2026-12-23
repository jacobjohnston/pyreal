//! A graphics device the driver reset (a Windows TDR), remembered in the settings folder.
//!
//! [`record`] writes what was known at the loss to `gpu-reset.txt`. The next [`start`] finds it
//! and renames it `gpu-reset-seen.txt`. While either file is under a week old, Direct3D 12 keeps
//! its own record of where a removed device's work stopped ([`crate::gpu::keep_removal_record`]),
//! and object draws go out one at a time ([`crate::bulk`]).

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, SystemTime};

/// The last run's loss, not yet seen by a start.
pub const FRESH: &str = "gpu-reset.txt";
/// A loss a start has seen.
pub const SEEN: &str = "gpu-reset-seen.txt";
/// How long after a loss Direct3D's removal record stays on.
pub const WATCH: Duration = Duration::from_secs(7 * 24 * 3600);

/// The settings folder [`start`] was given.
static DIR: OnceLock<PathBuf> = OnceLock::new();
/// Whether [`start`] found a loss within [`WATCH`].
static LATELY: OnceLock<bool> = OnceLock::new();

/// What a start does after a loss.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Start {
    /// The last run lost its device.
    pub last_lost: bool,
    /// A loss within [`WATCH`]: Direct3D's removal record is on.
    pub watching: bool,
}

/// What a start in `dir` at `now` does, with [`FRESH`] renamed to [`SEEN`] once read.
#[must_use]
pub fn decide(dir: &Path, now: SystemTime) -> Start {
    let fresh = dir.join(FRESH);
    let seen = dir.join(SEEN);
    let recent = |p: &Path| {
        std::fs::metadata(p)
            .and_then(|m| m.modified())
            .is_ok_and(|t| now.duration_since(t).unwrap_or_default() < WATCH)
    };
    let last_lost = fresh.is_file();
    let watching = recent(&fresh) || recent(&seen);
    // A file that won't move is read again next start, which only reports the loss again.
    if last_lost {
        let _ = std::fs::rename(&fresh, &seen);
    }
    Start {
        last_lost,
        watching,
    }
}

/// Reads the last run's loss and [`crate::diagnose`]'s switches from the settings folder `dir`
/// and sets this run up for them. Called once, before the device is made.
pub fn start(dir: impl Into<PathBuf>) -> Start {
    let dir = dir.into();
    let s = decide(&dir, SystemTime::now());
    let labels = crate::diagnose::read_in(&dir).labels;
    let _ = DIR.set(dir);
    let _ = LATELY.set(s.watching);
    let asked = std::env::var_os("PYREAL_DX12_REMOVAL_RECORD").is_some_and(|v| v == "1");
    if s.watching || asked || labels {
        crate::gpu::keep_removal_record();
    }
    s
}

/// Whether a device was lost within [`WATCH`]: false until [`start`].
#[must_use]
pub fn lately() -> bool {
    LATELY.get().copied().unwrap_or_default()
}

/// Writes this run's loss, `report`, for the next [`start`]. Nothing without a settings folder.
///
/// # Errors
/// The file couldn't be written.
pub fn record(report: &str) -> std::io::Result<()> {
    let Some(dir) = DIR.get() else {
        return Ok(());
    };
    std::fs::write(dir.join(FRESH), report)
}
