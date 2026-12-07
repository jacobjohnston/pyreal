//! Where the automation keeps its files in a scratch settings folder: RynthSuite, one folder per
//! server in it.

use std::path::{Path, PathBuf};

/// The suite folder of the settings folder `settings`, as a host with no suite named keeps it.
pub(crate) fn root(settings: &Path) -> PathBuf {
    settings.join("RynthSuite")
}

/// The servers' folders in the suite.
pub(crate) fn servers(settings: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(root(settings))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir() && p.file_name().is_some_and(|n| n != "old"))
        .collect()
}

/// `rel` (as `Character/Mira.toml`) in the one server's folder that has it, or where it would be
/// in the first.
pub(crate) fn file(settings: &Path, rel: &str) -> PathBuf {
    let servers = servers(settings);
    servers
        .iter()
        .map(|s| s.join(rel))
        .find(|p| p.exists())
        .or_else(|| servers.first().map(|s| s.join(rel)))
        .unwrap_or_else(|| root(settings).join(rel))
}
