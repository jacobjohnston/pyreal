//! Whether a client of an install is running: each holds a shared lock on the install's own file
//! for as long as it lives, however it ends, and the swap waits to hold it alone.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// How often a lock held elsewhere is asked for again.
const AGAIN: Duration = Duration::from_millis(50);

/// A running client's hold on its install.
#[derive(Debug)]
pub struct InUse {
    file: File,
    path: PathBuf,
}

fn opened(path: &Path) -> std::io::Result<File> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
}

impl InUse {
    /// Hold the install whose lock file is `path`, waiting at most `patience` for a swap under way.
    ///
    /// # Errors
    /// The file could not be made, or a swap held it all that time.
    pub fn hold(path: &Path, patience: Duration) -> std::io::Result<Self> {
        let file = opened(path)?;
        let until = Instant::now() + patience;
        while let Err(e) = file.try_lock_shared() {
            if Instant::now() >= until {
                return Err(e.into());
            }
            std::thread::sleep(AGAIN);
        }
        Ok(Self {
            file,
            path: path.to_path_buf(),
        })
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Whether no other client of the install runs.
    pub fn alone(&mut self) -> bool {
        let _ = self.file.unlock();
        let alone = self.file.try_lock().is_ok();
        let _ = self.file.unlock();
        let _ = self.file.try_lock_shared();
        alone
    }
}

/// Wait at most `patience` until no client of the install whose lock file is `path` runs, and
/// keep the others from starting until the file given back is dropped.
///
/// # Errors
/// A client still ran at the end, or the file could not be made.
pub fn closed(path: &Path, patience: Duration) -> std::io::Result<File> {
    let file = opened(path)?;
    let until = Instant::now() + patience;
    while let Err(e) = file.try_lock() {
        if Instant::now() >= until {
            return Err(e.into());
        }
        std::thread::sleep(AGAIN);
    }
    Ok(file)
}
