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

/// A plugin's data folder: files the player puts there for it (profiles, routes in other
/// programs' formats) and files it saves there for the player. Each plugin sees only its own;
/// paths are `/`-separated and relative.
pub trait PluginFiles: std::fmt::Debug {
    /// Every file in the plugin's folder, by path.
    fn list(&mut self, plugin: &str) -> Vec<String>;

    /// Whether `path` may be written in a folder of at most `limit` files: a file already there
    /// takes no more room.
    fn fits_file_limit(&mut self, plugin: &str, path: &str, limit: usize) -> bool {
        let known = self.list(plugin);
        known.len() < limit || known.iter().any(|entry| entry == path)
    }

    /// One file's bytes, if it is there.
    fn read(&mut self, plugin: &str, path: &str) -> Option<Vec<u8>>;

    /// Write one file, replacing what was there.
    ///
    /// # Errors
    /// The host could not write it.
    fn write(&mut self, plugin: &str, path: &str, bytes: &[u8]) -> Result<(), String>;

    /// Write a report the next one replaces, in a folder of at most `limit` files. A host may
    /// write it later and keep only the newest; `false` when an earlier one of this path failed.
    ///
    /// # Errors
    /// The host could not take it.
    fn publish(
        &mut self,
        plugin: &str,
        path: &str,
        bytes: &[u8],
        limit: usize,
    ) -> Result<bool, String> {
        if !self.fits_file_limit(plugin, path, limit) {
            return Err(format!("a data folder holds at most {limit} files"));
        }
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

    fn write(&mut self, plugin: &str, path: &str, bytes: &[u8]) -> Result<(), String> {
        self.files
            .insert((plugin.to_owned(), path.to_owned()), bytes.to_vec());
        Ok(())
    }
}
