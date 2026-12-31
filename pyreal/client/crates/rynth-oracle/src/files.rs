//! Where RynthOracle's files are, in the RynthSuite folder as RynthSuite keeps them, and their
//! reading and writing.

use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// A file larger than this is not one of RynthOracle's.
const MAX_BYTES: u64 = 32 * 1024 * 1024;

/// RynthOracle's files under the RynthSuite folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Files {
    root: PathBuf,
}

impl Files {
    pub fn new(suite: &Path) -> Self {
        Self { root: suite.into() }
    }

    pub fn settings(&self) -> PathBuf {
        self.root.join("rynthoracle.json")
    }

    fn folder(&self) -> PathBuf {
        self.root.join("RynthOracle")
    }

    /// The master quest list, once a newer one was downloaded.
    pub fn quest_list(&self) -> PathBuf {
        self.folder().join("quests.csv")
    }

    /// The file that stands in for a server's quest pack.
    pub fn pack(&self, server: &str) -> PathBuf {
        let name: String = server
            .to_lowercase()
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        self.folder()
            .join("packs")
            .join(format!("quests.{name}.csv"))
    }

    pub fn wiki_guide(&self) -> PathBuf {
        self.folder().join("community-wiki-guide.json")
    }

    /// A character's quest notes.
    pub fn book(&self, world: &str, character: &str) -> PathBuf {
        let world = if world.is_empty() { "default" } else { world };
        self.folder()
            .join("characters")
            .join(safe_name(world))
            .join(format!("{}.json", safe_name(character)))
    }
}

/// A name as one part of a path.
pub(crate) fn safe_name(name: &str) -> String {
    let safe: String = name
        .trim()
        .chars()
        .map(|c| {
            if c < ' ' || r#"<>:"/\|?*"#.contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let safe = safe.trim_matches(['.', ' ']);
    if safe.is_empty() { "_" } else { safe }.into()
}

/// A text file, or `None` when there is none to read.
pub fn read(path: &Path) -> Option<String> {
    let size = std::fs::metadata(path).ok()?.len();
    if size > MAX_BYTES {
        return None;
    }
    std::fs::read_to_string(path).ok()
}

/// Writes a file whole or not at all.
///
/// # Errors
/// The folder or the file could not be written.
pub fn write(path: &Path, text: &str) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    let mut file = std::fs::File::create(&tmp)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(&tmp, path)
}
