//! The plugin store's backing: where each plugin's saved values live between sessions.
//!
//! The host keeps a plugin's store in memory while it runs and writes it out through a
//! [`PluginStorage`] on logout, on unload and every 60 seconds. The product implements the trait
//! over its own storage (a per-user folder, memory for tests);
//! what it stores is JSON text.

use std::collections::BTreeMap;

/// Where stores are kept. Keys are opaque strings the host builds: a plugin id and a scope key
/// (`character:<name>`).
pub trait PluginStorage: std::fmt::Debug {
    /// The saved text of one store, if any.
    fn load(&mut self, plugin: &str, scope: &str) -> Option<String>;

    /// Save one store's text.
    fn save(&mut self, plugin: &str, scope: &str, text: &str);
}

/// A store in memory: nothing survives the process. For tests and hosts with nowhere to write.
#[derive(Debug, Default, Clone)]
pub struct MemoryStorage {
    pub saved: BTreeMap<(String, String), String>,
    /// How many saves were made, for tests of the flush schedule.
    pub saves: usize,
}

impl PluginStorage for MemoryStorage {
    fn load(&mut self, plugin: &str, scope: &str) -> Option<String> {
        self.saved
            .get(&(plugin.to_owned(), scope.to_owned()))
            .cloned()
    }

    fn save(&mut self, plugin: &str, scope: &str, text: &str) {
        self.saves += 1;
        self.saved
            .insert((plugin.to_owned(), scope.to_owned()), text.to_owned());
    }
}

/// What a plugin's data folder may hold: its files, and the bytes they take together (`None`: any).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FolderLimit {
    pub files: usize,
    pub bytes: Option<u64>,
}

/// A plugin's data folder: files the player puts there for it (profiles, routes in other
/// programs' formats) and files it saves there for the player. Each plugin sees only its own;
/// paths are `/`-separated and relative.
pub trait PluginFiles: std::fmt::Debug {
    /// Every file in the plugin's folder, by path.
    fn list(&mut self, plugin: &str) -> Vec<String>;

    /// The bytes of one file, if it is there.
    fn file_size(&mut self, plugin: &str, path: &str) -> Option<u64> {
        self.read(plugin, path).map(|b| b.len() as u64)
    }

    /// The bytes of every file in the plugin's folder together.
    fn size(&mut self, plugin: &str) -> u64 {
        self.list(plugin)
            .iter()
            .filter_map(|f| self.file_size(plugin, f))
            .sum()
    }

    /// Whether `path` may be written with `len` bytes in a folder held to `limit`. A file that
    /// grows no larger always may, even in a folder the player filled past its limit.
    ///
    /// # Errors
    /// The limit the write would pass, in words for the plugin.
    fn check_room(
        &mut self,
        plugin: &str,
        path: &str,
        len: usize,
        limit: FolderLimit,
    ) -> Result<(), String> {
        let old = self.file_size(plugin, path);
        let len = len as u64;
        // The folder is walked only when the write takes more room.
        if old.is_some_and(|old| len <= old) {
            return Ok(());
        }
        if old.is_none() && self.list(plugin).len() >= limit.files {
            return Err(format!("a data folder holds at most {} files", limit.files));
        }
        let Some(most) = limit.bytes else {
            return Ok(());
        };
        if self.size(plugin).saturating_sub(old.unwrap_or(0)) + len > most {
            return Err(format!(
                "the data folder is full: its files may take at most {} MiB together",
                most >> 20
            ));
        }
        Ok(())
    }

    /// One file's bytes, if it is there.
    fn read(&mut self, plugin: &str, path: &str) -> Option<Vec<u8>>;

    /// Write one file, replacing what was there.
    ///
    /// # Errors
    /// The host could not write it.
    fn write(&mut self, plugin: &str, path: &str, bytes: &[u8]) -> Result<(), String>;

    /// Delete one file.
    ///
    /// # Errors
    /// The host keeps no such file, or could not delete it.
    fn delete(&mut self, plugin: &str, path: &str) -> Result<(), String> {
        let _ = plugin;
        Err(format!("{path} could not be deleted"))
    }

    /// Write a report the next one replaces, in a folder held to `limit`. A host may
    /// write it later and keep only the newest; `false` when an earlier one of this path failed.
    ///
    /// # Errors
    /// The host could not take it.
    fn publish(
        &mut self,
        plugin: &str,
        path: &str,
        bytes: &[u8],
        limit: FolderLimit,
    ) -> Result<bool, String> {
        self.check_room(plugin, path, bytes.len(), limit)?;
        self.write(plugin, path, bytes).map(|()| true)
    }

    /// The plugin's folder on the disk, to show the player; none where it has no place there.
    fn folder(&self, _plugin: &str) -> Option<std::path::PathBuf> {
        None
    }
}

/// The extensions of files a system runs, installs or follows as a shortcut when they are opened:
/// Windows', macOS's, Linux's, then scripts, wherever their language is installed.
const RUNS: &str = "\
    appinstaller application appref-ms appx appxbundle bat chm cmd com cpl diagcab dll exe \
    gadget hlp hta inf ins isp jar jnlp js jse library-ms lnk msc msi msix msixbundle msp \
    mst ocx pif ps1 ps1xml ps2 psc1 psd1 psm1 reg scf scr sct search-ms searchconnector-ms \
    settingcontent-ms sys url vb vbe vbs ws wsc wsf wsh xll \
    action app applescript command dmg fileloc inetloc mobileconfig mpkg pkg scpt scptd \
    terminal tool webloc workflow \
    appimage deb desktop rpm run \
    bash csh fish ksh pl py pyc pyw pyz rb sh zsh";

/// Whether a file or folder of `name` is one a system runs when it is opened. Windows drops the
/// dots and spaces a name ends with, so they are left out here.
#[must_use]
pub fn runs_when_opened(name: &str) -> bool {
    name.trim_end_matches(['.', ' '])
        .rsplit_once('.')
        .is_some_and(|(_, ext)| RUNS.split(' ').any(|r| r.eq_ignore_ascii_case(ext.trim())))
}

/// No data folder: nothing to read and nowhere to write.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoFiles;

impl PluginFiles for NoFiles {
    fn list(&mut self, _plugin: &str) -> Vec<String> {
        Vec::new()
    }

    fn read(&mut self, _plugin: &str, _path: &str) -> Option<Vec<u8>> {
        None
    }

    fn write(&mut self, _plugin: &str, _path: &str, _bytes: &[u8]) -> Result<(), String> {
        Err("this host keeps no plugin data folder".into())
    }
}

/// Data folders in memory, for tests.
#[derive(Debug, Default, Clone)]
pub struct MemoryFiles {
    pub files: BTreeMap<(String, String), Vec<u8>>,
}

impl PluginFiles for MemoryFiles {
    fn list(&mut self, plugin: &str) -> Vec<String> {
        self.files
            .keys()
            .filter(|(p, _)| p == plugin)
            .map(|(_, f)| f.clone())
            .collect()
    }

    fn read(&mut self, plugin: &str, path: &str) -> Option<Vec<u8>> {
        self.files
            .get(&(plugin.to_owned(), path.to_owned()))
            .cloned()
    }

    fn file_size(&mut self, plugin: &str, path: &str) -> Option<u64> {
        self.files
            .get(&(plugin.to_owned(), path.to_owned()))
            .map(|b| b.len() as u64)
    }

    fn write(&mut self, plugin: &str, path: &str, bytes: &[u8]) -> Result<(), String> {
        self.files
            .insert((plugin.to_owned(), path.to_owned()), bytes.to_vec());
        Ok(())
    }

    fn delete(&mut self, plugin: &str, path: &str) -> Result<(), String> {
        self.files
            .remove(&(plugin.to_owned(), path.to_owned()))
            .map(|_| ())
            .ok_or_else(|| format!("there is no {path}"))
    }
}
