//! A graphics device the driver reset (a Windows TDR), remembered in the settings folder so the
//! next start plays it safe.
//!
//! [`record`] writes what was known at the loss to `gpu-reset.txt`. The next [`start`] finds it,
//! turns ray queries off for that run (no Global Illumination and no lamp shadows), and renames it
//! `gpu-reset-seen.txt`. While either file is under a week old, Direct3D 12 keeps its own record
//! of where a removed device's work stopped ([`crate::gpu::keep_removal_record`]).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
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
/// Whether [`record`] wrote this run's loss.
static RECORDED: AtomicBool = AtomicBool::new(false);

/// What a start does after a loss.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Start {
    /// The last run lost its device: ray queries stay off for this one.
    pub rays_off: bool,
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
    let rays_off = fresh.is_file();
    let watching = recent(&fresh) || recent(&seen);
    // A file that won't move is read again next start, which only leaves ray queries off again.
    if rays_off {
        let _ = std::fs::rename(&fresh, &seen);
    }
    Start { rays_off, watching }
}

/// Reads the last run's loss from the settings folder `dir` and sets this run up for it. Called
/// once, before the device is made.
pub fn start(dir: impl Into<PathBuf>) -> Start {
    let dir = dir.into();
    let s = decide(&dir, SystemTime::now());
    let _ = DIR.set(dir);
    if s.rays_off {
        crate::gpu::turn_off_ray_queries();
    }
    let asked = std::env::var_os("PYREAL_DX12_REMOVAL_RECORD").is_some_and(|v| v == "1");
    if s.watching || asked {
        crate::gpu::keep_removal_record();
    }
    s
}

/// Writes this run's loss, `report`, for the next [`start`]. Nothing without a settings folder.
///
/// # Errors
/// The file couldn't be written.
pub fn record(report: &str) -> std::io::Result<()> {
    let Some(dir) = DIR.get() else {
        return Ok(());
    };
    std::fs::write(dir.join(FRESH), report)?;
    RECORDED.store(true, Ordering::Relaxed);
    Ok(())
}

/// Whether [`record`] wrote this run's loss, so the next start plays it safe.
#[must_use]
pub fn recorded() -> bool {
    RECORDED.load(Ordering::Relaxed)
}
