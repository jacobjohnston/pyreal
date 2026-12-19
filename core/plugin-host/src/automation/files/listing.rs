//! The file lists the windows offer in their dropdowns, kept in step with their folders.
//!
//! Every list of files a window offers (routes, loot profiles, settings profiles, layouts and
//! metas) is looked at again once a [`LOOK_EVERY`], so a file added, renamed or taken out of its
//! folder shows in the list within a second, with no reopening or logging in again. The window
//! is handed a list only when it changed. A folder whose own time changed (a file put in, renamed
//! or taken out at its top, by this client or another program) is read again at once.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

/// How often a folder behind a window's list is looked at again.
pub const LOOK_EVERY: Duration = Duration::from_secs(1);

/// A folder's list as last read: read again once it is [`LOOK_EVERY`] old, when the folder's own
/// time changed, or for another folder (another character or server).
#[derive(Debug, Default)]
pub struct Listing {
    last: Mutex<Option<Last>>,
}

/// The folder, its time, when it was read and what it held.
type Last = (PathBuf, Option<SystemTime>, Instant, Vec<String>);

/// When `dir` last changed, as the file system keeps it.
fn folder_time(dir: &Path) -> Option<SystemTime> {
    std::fs::metadata(dir).and_then(|m| m.modified()).ok()
}

impl Listing {
    /// `dir`'s list, by `list`, as read within the last [`LOOK_EVERY`].
    pub fn get(&self, dir: &Path, list: impl FnOnce(&Path) -> Vec<String>) -> Vec<String> {
        self.get_at(dir, Instant::now(), list)
    }

    /// [`Self::get`] at `now`.
    pub fn get_at(
        &self,
        dir: &Path,
        now: Instant,
        list: impl FnOnce(&Path) -> Vec<String>,
    ) -> Vec<String> {
        let mut last = self
            .last
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let time = folder_time(dir);
        if let Some((at_dir, at_time, at, names)) = last.as_ref() {
            if at_dir == dir && *at_time == time && now.saturating_duration_since(*at) < LOOK_EVERY
            {
                return names.clone();
            }
        }
        let names = list(dir);
        *last = Some((dir.to_path_buf(), time, now, names.clone()));
        names
    }

    /// Read the folder again at the next look: this client just wrote to it.
    pub fn forget(&self) {
        *self
            .last
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn a_folder_is_looked_at_again_once_a_second_and_for_another_folder() {
        let listing = Listing::default();
        let reads = Cell::new(0);
        let list = |_: &Path| {
            reads.set(reads.get() + 1);
            vec![format!("read {}", reads.get())]
        };
        let t0 = Instant::now();
        let a = Path::new("Nav");
        assert_eq!(listing.get_at(a, t0, list), ["read 1"]);
        assert_eq!(
            listing.get_at(a, t0 + Duration::from_millis(900), list),
            ["read 1"]
        );
        assert_eq!(listing.get_at(a, t0 + LOOK_EVERY, list), ["read 2"]);
        let b = Path::new("Other/Nav");
        assert_eq!(listing.get_at(b, t0 + LOOK_EVERY, list), ["read 3"]);
        listing.forget();
        assert_eq!(listing.get_at(b, t0 + LOOK_EVERY, list), ["read 4"]);
    }

    #[test]
    fn a_file_put_in_or_taken_out_is_listed_at_once() {
        let dir = std::env::temp_dir().join(format!("pyreal-listing-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let names = |d: &Path| {
            let mut v: Vec<String> = std::fs::read_dir(d)
                .unwrap()
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect();
            v.sort();
            v
        };
        let listing = Listing::default();
        let t0 = Instant::now();
        assert!(listing.get_at(&dir, t0, names).is_empty());
        // Folder times are coarse on some file systems: wait until a change shows in it.
        let before = folder_time(&dir);
        let mut tries = 0;
        loop {
            let _ = std::fs::remove_file(dir.join("Hives.nav"));
            std::fs::write(dir.join("Hives.nav"), "uTank2 NAV 1.2").unwrap();
            if folder_time(&dir) != before || tries > 40 {
                break;
            }
            tries += 1;
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(listing.get_at(&dir, t0, names), ["Hives.nav"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
