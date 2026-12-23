//! RynthAi's two hazard files, read and written as RynthAi does so the files a player has carry
//! over. `HazardTextures.txt` lists the lava and acid floor pictures (`DungeonHazardSurfaces`'s
//! list). `DungeonHazards\XXXX.txt` keeps one dungeon's hazard cells, sighted pools, cells the
//! character was hurt in and cells marked by hand (`DungeonHazardStore`). Both are one hex id to
//! a line, with `#` lines and blank lines skipped and a `0x` before an id allowed. Both live in
//! the suite folder for every server, as hazards are the same for every character. Every read
//! and write does its best, and one that fails reads as empty or leaves the file as it was.

use crate::trace::cat_log;
use pyreal_plugin_api::LogCat;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use pyreal_client_runtime::platform::files;
use pyreal_navigation::dungeon::hazards::HazardStore;

use super::layout::{write_file, Files};

/// The ids in a hazard file's text, in the order the file has them, each once.
fn parse_ids(text: &str) -> Vec<u32> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    // A mark of the encoding before the first line is no part of it, as the original's reader
    // drops it.
    for raw in text.trim_start_matches('\u{feff}').lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let hex = match (line.get(..2), line.get(2..)) {
            (Some(x), Some(rest)) if x.eq_ignore_ascii_case("0x") => rest.trim(),
            _ => line,
        };
        // A hex number as the original reads one, which takes no sign.
        if hex.starts_with(['+', '-']) {
            continue;
        }
        if let Ok(id) = u32::from_str_radix(hex, 16) {
            if seen.insert(id) {
                out.push(id);
            }
        }
    }
    out
}

/// The ids in the file at `path`, empty when it is not there or cannot be read.
fn read_ids(path: &Path) -> Vec<u32> {
    if !files::exists(path) {
        return Vec::new();
    }
    files::read(path)
        .map(|b| parse_ids(&String::from_utf8_lossy(&b)))
        .unwrap_or_default()
}

/// `lines` as a file's text, each ended as the original's writer ends a line on Windows.
fn text_of(lines: &[String]) -> String {
    lines.iter().map(|l| format!("{l}\r\n")).collect()
}

/// The lava and acid floor pictures listed at `path` (`DungeonHazardSurfaces.Textures`).
#[must_use]
pub fn read_hazard_textures(path: &Path) -> Vec<u32> {
    read_ids(path)
}

/// The text the picture list is written as (`DungeonHazardSurfaces.Persist`), three lines that
/// say what it is and then the ids in order.
#[must_use]
pub fn hazard_textures_text(textures: &BTreeSet<u32>) -> String {
    let mut lines = vec![
        "# Lava and acid floor textures, one hex id per line."
            .to_owned(),
        "# Flag a lava/acid floor with: /ra hazard surfaces  then  /ra hazard learnhere (or texture add 0x<id>)."
            .to_owned(),
        "# Only a texture on a cell's walkable floor marks it; the same texture on walls or ceilings does not."
            .to_owned(),
    ];
    lines.extend(textures.iter().map(|t| format!("0x{t:08X}")));
    text_of(&lines)
}

/// Write the picture list to `path` (`DungeonHazardSurfaces.Persist`), making its folder.
///
/// # Errors
/// The folder or the file could not be written.
pub fn write_hazard_textures(path: &Path, textures: &BTreeSet<u32>) -> Result<(), String> {
    write_file(path, hazard_textures_text(textures).as_bytes())
}

/// The hazard cells of each dungeon, one file per landblock (`DungeonHazardStore`). A file is
/// merged with what is on disk on every write, so two characters in the same dungeon both keep
/// what they found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DungeonHazardStore {
    folder: PathBuf,
}

impl DungeonHazardStore {
    /// The store in `folder`.
    #[must_use]
    pub fn new(folder: &Path) -> Self {
        Self {
            folder: folder.to_owned(),
        }
    }

    /// The store of the suite folder, `DungeonHazards/` in it.
    #[must_use]
    pub fn of(f: &Files) -> Self {
        Self::new(&f.dungeon_hazards_dir())
    }

    /// The folder the files are in.
    #[must_use]
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// The file of one landblock (`PathFor`).
    #[must_use]
    pub fn path_for(&self, landblock_key: u16) -> PathBuf {
        self.folder.join(format!("{landblock_key:04X}.txt"))
    }

    /// Write `cells` as the file of `landblock_key`.
    fn write(&self, landblock_key: u16, cells: &[u32]) {
        let lines: Vec<String> = cells.iter().map(|c| format!("0x{c:08X}")).collect();
        if let Err(e) = write_file(&self.path_for(landblock_key), text_of(&lines).as_bytes()) {
            cat_log!(
                warn,
                "automation",
                LogCat::Navigation,
                "hazard cells were not kept: {e}"
            );
        }
    }

    /// The cells kept for a landblock, in the file's order, empty when none are (`Load`).
    #[must_use]
    pub fn load(&self, landblock_key: u16) -> Vec<u32> {
        read_ids(&self.path_for(landblock_key))
    }

    /// The landblocks with a file, in order (`ListLandblocks`). A file whose name is no hex
    /// number is left out.
    #[must_use]
    pub fn list_landblocks(&self) -> Vec<u32> {
        let Ok(paths) = files::list(&self.folder) else {
            return Vec::new();
        };
        let mut out: Vec<u32> = paths
            .iter()
            .filter(|p| {
                p.extension()
                    .is_some_and(|e| e.to_string_lossy().eq_ignore_ascii_case("txt"))
            })
            .filter_map(|p| p.file_stem())
            .map(|s| s.to_string_lossy().into_owned())
            .filter(|s| !s.starts_with(['+', '-']))
            .filter_map(|s| u32::from_str_radix(s.trim(), 16).ok())
            .collect();
        out.sort_unstable();
        out
    }

    /// How many cells are kept for a landblock (`Count`).
    #[must_use]
    pub fn count(&self, landblock_key: u16) -> usize {
        self.load(landblock_key).len()
    }

    /// Drop one cell from a landblock's file (`RemoveCell`). The file goes with its last cell.
    pub fn remove_cell(&self, landblock_key: u16, cell_id: u32) {
        let mut existing = self.load(landblock_key);
        let before = existing.len();
        existing.retain(|&c| c != cell_id);
        if existing.len() == before {
            return;
        }
        if existing.is_empty() {
            self.clear(landblock_key);
            return;
        }
        self.write(landblock_key, &existing);
    }

    /// Delete one landblock's file (`Clear`).
    pub fn clear(&self, landblock_key: u16) {
        let path = self.path_for(landblock_key);
        if files::exists(&path) {
            let _ = files::remove_file(&path);
        }
    }

    /// Delete every landblock's file (`ClearAll`).
    pub fn clear_all(&self) {
        let Ok(paths) = files::list(&self.folder) else {
            return;
        };
        for p in paths.iter().filter(|p| {
            p.extension()
                .is_some_and(|e| e.to_string_lossy().eq_ignore_ascii_case("txt"))
        }) {
            let _ = files::remove_file(p);
        }
    }

    /// Keep a newly found hazard cell (`Append`). The file is read and the cell added to what it
    /// has, so another character's finds are kept too. A cell kept already writes nothing.
    pub fn append(&self, landblock_key: u16, cell_id: u32) {
        if let Err(e) = files::make_dirs(&self.folder) {
            cat_log!(
                warn,
                "automation",
                LogCat::Navigation,
                "{} was not made: {e}",
                self.folder.display()
            );
            return;
        }
        let mut existing = self.load(landblock_key);
        if existing.contains(&cell_id) {
            return;
        }
        existing.push(cell_id);
        self.write(landblock_key, &existing);
    }
}

impl HazardStore for DungeonHazardStore {
    fn load(&self, block: u16) -> Vec<u32> {
        Self::load(self, block)
    }
    fn append(&self, block: u16, cell: u32) {
        Self::append(self, block, cell);
    }
    fn remove_cell(&self, block: u16, cell: u32) {
        Self::remove_cell(self, block, cell);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use pyreal_navigation::dungeon::hazards::{DungeonHazardSurfaces, HazardSet};

    use super::*;

    /// A folder of its own under the system's temporary folder, removed after.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(tag: &str) -> Self {
            static N: AtomicU32 = AtomicU32::new(0);
            let p = std::env::temp_dir().join(format!(
                "pyreal-hazards-{tag}-{}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::Relaxed)
            ));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).expect("scratch folder");
            Self(p)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_files_are_where_rynthai_keeps_them_in_its_own_folder() {
        let f = Files::new(
            Path::new("C:/Games/Pyreal/RynthSuite"),
            "Conquest",
            "Someone",
        );
        assert!(f
            .hazard_textures_path()
            .ends_with("RynthSuite/HazardTextures.txt"));
        assert!(f
            .dungeon_hazards_dir()
            .ends_with("RynthSuite/DungeonHazards"));
        assert_eq!(
            DungeonHazardStore::of(&f).path_for(0x0199),
            f.dungeon_hazards_dir().join("0199.txt")
        );
    }

    #[test]
    fn the_picture_list_reads_as_rynthai_writes_it_and_writes_back_the_same() {
        let s = Scratch::new("textures");
        let path = s.0.join("HazardTextures.txt");
        assert!(read_hazard_textures(&path).is_empty(), "no file");
        // The player's own file.
        let theirs = "# RynthAi Detector C \u{2014} hazard floor textures (0x05 OrigTextureId), one hex id per line.\r\n\
                      # Flag a lava/acid floor with: /ra hazard surfaces  then  /ra hazard learnhere (or texture add 0x<id>).\r\n\
                      0x0500279C\r\n0x0500279D\r\n";
        std::fs::write(&path, theirs).expect("written");
        assert_eq!(read_hazard_textures(&path), vec![0x0500_279C, 0x0500_279D]);
        // Hand edits with no 0x, lower case, blanks, a comment, a repeat, junk and a sign.
        std::fs::write(&path, "\u{feff}  0500279c \n\n#0x05000001\n0X0500279D\n0500279C\nlava\n+0500AAAA\n\u{2014}x\n")
            .expect("written");
        assert_eq!(read_hazard_textures(&path), vec![0x0500_279C, 0x0500_279D]);

        let mut hz = DungeonHazardSurfaces::new(read_hazard_textures(&path));
        assert!(hz.add_hazard_texture(0x0500_0001));
        write_hazard_textures(&path, hz.textures()).expect("written");
        let text = std::fs::read_to_string(&path).expect("read");
        assert!(text.starts_with("# Lava and acid floor textures"));
        assert!(text.ends_with("# Only a texture on a cell's walkable floor marks it; the same texture on walls or ceilings does not.\r\n0x05000001\r\n0x0500279C\r\n0x0500279D\r\n"));
        assert_eq!(
            read_hazard_textures(&path),
            vec![0x0500_0001, 0x0500_279C, 0x0500_279D]
        );
    }

    #[test]
    fn a_dungeons_cells_are_merged_on_every_write() {
        let s = Scratch::new("store");
        let store = DungeonHazardStore::new(&s.0.join("DungeonHazards"));
        assert!(store.load(0x0199).is_empty(), "no folder yet");
        assert!(store.list_landblocks().is_empty());
        store.append(0x0199, 0x0199_0110);
        store.append(0x0199, 0x0199_0105);
        store.append(0x0199, 0x0199_0110);
        let path = store.path_for(0x0199);
        assert_eq!(
            std::fs::read_to_string(&path).expect("read"),
            "0x01990110\r\n0x01990105\r\n",
            "in the order found, once each"
        );
        // Another character wrote one meanwhile.
        std::fs::write(&path, "0x01990110\r\n0x01990105\r\n0x01990120\r\n").expect("written");
        store.append(0x0199, 0x0199_0130);
        assert_eq!(
            store.load(0x0199),
            vec![0x0199_0110, 0x0199_0105, 0x0199_0120, 0x0199_0130]
        );
        assert_eq!(store.count(0x0199), 4);
        store.append(0x586B, 0x586B_0101);
        std::fs::write(store.folder().join("notes.md"), "x").expect("written");
        std::fs::write(store.folder().join("ZZZZ.txt"), "x").expect("written");
        assert_eq!(store.list_landblocks(), vec![0x0199, 0x586B]);

        store.remove_cell(0x0199, 0x0199_0105);
        assert_eq!(
            store.load(0x0199),
            vec![0x0199_0110, 0x0199_0120, 0x0199_0130]
        );
        store.remove_cell(0x586B, 0x586B_0101);
        assert!(
            !path.with_file_name("586B.txt").exists(),
            "the file goes with its last cell"
        );
        store.clear(0x0199);
        assert!(!path.exists());
        store.append(0x0199, 0x0199_0110);
        store.clear_all();
        assert!(store.list_landblocks().is_empty());
        assert!(
            store.folder().join("notes.md").exists(),
            "only the cell files"
        );
    }

    #[test]
    fn the_live_set_keeps_its_finds_in_the_store() {
        let s = Scratch::new("live");
        let store = DungeonHazardStore::new(&s.0.join("DungeonHazards"));
        let mut live = HazardSet::new();
        live.maybe_register_hazard(0x7000_0001, "Pool of Acid", Some(0x6146_0233), &store);
        assert!(live.add_hazard_cell(0x6146_0240, &store));
        live.seed_surface_hazards([0x6146_0250]);
        assert_eq!(store.load(0x6146), vec![0x6146_0233, 0x6146_0240]);
        let mut next = HazardSet::new();
        next.seed_hazards_from_store(0x6146, &store);
        assert_eq!(
            next.get_hazard_cells_for_landblock(0x6146),
            vec![0x6146_0233, 0x6146_0240]
        );
        assert!(next.remove_hazard_cell(0x6146_0233, &store));
        assert_eq!(store.load(0x6146), vec![0x6146_0240]);
    }

    /// The player's own RynthAi files read, when they are on this computer.
    #[test]
    fn the_players_rynthai_files_read() {
        let dir = Path::new("C:/Games/RynthSuite/RynthAi");
        let textures = dir.join("HazardTextures.txt");
        if !textures.exists() {
            return;
        }
        let ids = read_hazard_textures(&textures);
        assert!(!ids.is_empty(), "{} lists pictures", textures.display());
        assert!(
            ids.iter().all(|t| t >> 24 == 0x05),
            "pictures are 0x05 ids: {ids:08X?}"
        );
        let store = DungeonHazardStore::new(&dir.join("DungeonHazards"));
        for block in store.list_landblocks() {
            let Ok(block) = u16::try_from(block) else {
                continue;
            };
            assert!(
                store
                    .load(block)
                    .iter()
                    .all(|c| c >> 16 == u32::from(block)),
                "{block:04X}.txt holds its own landblock's cells"
            );
        }
    }
}
