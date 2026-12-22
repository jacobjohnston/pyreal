//! The files: one a character, `horizon-inventory-<server>-<name>.json` beside the character's
//! other files in the settings folder, and the window's settings, shared by every character, in
//! `horizon-global-inventory.json`. Each client writes only its own character's file, through a
//! file beside it that then takes its place, so a reader never sees half of one. A character
//! forgotten has its file moved to `Forgotten inventory`, not deleted.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::record::{Snapshot, FORMAT};

const PREFIX: &str = "horizon-inventory-";
const SETTINGS: &str = "horizon-global-inventory.json";
pub const FORGOTTEN: &str = "Forgotten inventory";
/// The largest file read, in bytes.
const MAX_BYTES: u64 = 32 << 20;

/// The file character `name` on the server at `address` is kept in.
#[must_use]
pub fn file_name(address: &str, name: &str) -> String {
    super::super::marks::file_name(address, name)
        .replacen("horizon-marks-", PREFIX, 1)
        .replace(".txt", ".json")
}

/// Write `s` to `path`.
///
/// # Errors
/// The folder or the file can't be written.
pub fn save(path: &Path, s: &Snapshot) -> Result<(), String> {
    let mut s = s.clone();
    s.format = FORMAT;
    let text = serde_json::to_string(&s).map_err(|e| e.to_string())?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })
}

/// One file, or why it can't be read.
///
/// # Errors
/// It is missing, too large, not ours or of a newer format.
pub fn load(path: &Path) -> Result<Snapshot, String> {
    let len = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if len > MAX_BYTES {
        return Err("too large".into());
    }
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let s: Snapshot = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    if s.format > FORMAT {
        return Err(format!(
            "format {} requires a newer version of Pyreal",
            s.format
        ));
    }
    Ok(s)
}

/// Each character's file in `dir`, with when it was last written, sorted by path.
#[must_use]
pub fn list(dir: &Path) -> Vec<(PathBuf, std::time::SystemTime)> {
    let Ok(read) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<_> = read
        .filter_map(Result::ok)
        .filter(|e| {
            let n = e.file_name();
            let n = n.to_string_lossy();
            n.starts_with(PREFIX) && n.ends_with(".json")
        })
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            m.is_file()
                .then(|| (e.path(), m.modified().unwrap_or(std::time::UNIX_EPOCH)))
        })
        .collect();
    out.sort();
    out
}

/// Every file in `dir` that reads, and how many didn't.
#[must_use]
pub fn load_all(dir: &Path) -> (Vec<(String, Snapshot)>, usize) {
    let mut broken = 0;
    let mut out = Vec::new();
    for (path, _) in list(dir) {
        match load(&path) {
            Ok(s) => out.push((path.display().to_string(), s)),
            Err(e) => {
                tracing::info!("Global Inventory: Failed to read {} ({e})", path.display());
                broken += 1;
            }
        }
    }
    (out, broken)
}

/// Move a character's file to the forgotten folder.
///
/// # Errors
/// It isn't one of the files in `dir`, or it can't be moved.
pub fn forget(dir: &Path, file: &Path) -> Result<(), String> {
    let name = file
        .file_name()
        .filter(|n| n.to_string_lossy().starts_with(PREFIX))
        .ok_or("not an inventory file")?;
    if file.parent() != Some(dir) {
        return Err("not an inventory file".into());
    }
    let to = dir.join(FORGOTTEN);
    std::fs::create_dir_all(&to).map_err(|e| e.to_string())?;
    std::fs::rename(file, to.join(name)).map_err(|e| e.to_string())
}

/// The window's settings, shared by every character.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// A record older than this many days is shown as stale.
    pub stale_days: u32,
    /// An opened container whose name holds one of these words is recorded as storage.
    pub storage_words: String,
    /// Containers recorded with `/ra ginv keep`: "server|id".
    pub kept: Vec<String>,
    pub wide: bool,
    pub storage: bool,
    pub equipped: bool,
    pub group: bool,
    pub sort: usize,
    pub descending: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            stale_days: 7,
            storage_words: "storage, vault, bank, locker, stash".into(),
            kept: Vec::new(),
            wide: false,
            storage: true,
            equipped: true,
            group: false,
            sort: 0,
            descending: false,
        }
    }
}

impl Settings {
    /// The storage words, lower case.
    #[must_use]
    pub fn words(&self) -> Vec<String> {
        self.storage_words
            .split([',', ';'])
            .map(|w| w.trim().to_lowercase())
            .filter(|w| !w.is_empty())
            .collect()
    }

    #[must_use]
    pub fn keep_key(server: &str, id: u32) -> String {
        format!("{}|{id}", super::record::server_key(server))
    }

    #[must_use]
    pub fn load(dir: &Path) -> Self {
        std::fs::read_to_string(dir.join(SETTINGS))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    /// Write them, keeping containers another client kept meanwhile.
    pub fn save(&mut self, dir: &Path) {
        let theirs = Self::load(dir);
        for k in theirs.kept {
            if !self.kept.contains(&k) {
                self.kept.push(k);
            }
        }
        let written = serde_json::to_string_pretty(self)
            .map_err(|e| e.to_string())
            .and_then(|t| std::fs::write(dir.join(SETTINGS), t).map_err(|e| e.to_string()));
        if let Err(e) = written {
            tracing::warn!("Global Inventory settings could not be saved ({e}).");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::panels::global_inventory::record::ItemRecord;

    #[test]
    fn a_file_is_written_listed_read_and_forgotten() {
        let dir = std::env::temp_dir().join(format!("pyreal-ginv-store-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let s = Snapshot {
            server: "Thistledown".into(),
            character: "Bob".into(),
            items: vec![ItemRecord {
                name: "Pyreal".into(),
                stack: 3,
                ..ItemRecord::default()
            }],
            ..Snapshot::default()
        };
        let path = dir.join(file_name("127.0.0.1:9000", "Bob"));
        save(&path, &s).unwrap();
        let (all, broken) = load_all(&dir);
        assert_eq!((all.len(), broken), (1, 0));
        assert_eq!(all[0].1.items[0].stack, 3);
        std::fs::write(dir.join(file_name("x", "Broken")), "not json").unwrap();
        assert_eq!(load_all(&dir).1, 1);
        forget(&dir, &path).unwrap();
        assert!(!path.exists() && dir.join(FORGOTTEN).join(path.file_name().unwrap()).exists());
        assert!(forget(&dir, &dir.join("other.txt")).is_err());
        let mut set = Settings::default();
        set.kept.push("a|1".into());
        set.save(&dir);
        let mut other = Settings::default();
        other.kept.push("b|2".into());
        other.save(&dir);
        assert_eq!(Settings::load(&dir).kept, ["b|2", "a|1"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
