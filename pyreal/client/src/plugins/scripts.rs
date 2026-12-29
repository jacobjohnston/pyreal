//! RynthLua's folder on the desktop, `RynthLua` in the suite folder, laid out as on Windows:
//! `Scripts` holds the scripts (`Name.lua`, or a folder with `index.lua` and maybe `script.json`)
//! and `Data/<script>` what each saves.
//!
//! Nothing is read or written through a link that leads out of the script's own place, and a
//! running script only ever reaches its own `Data` folder.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use pyreal_plugin_host::scripts::{
    check_name, Auto, FoundScript, ScriptFiles, ScriptFolder, SOURCE_BYTES,
};
use pyreal_plugin_host::PluginFiles;

use super::DirFiles;

/// RynthLua's folder in the suite folder.
pub const FOLDER: &str = "RynthLua";

/// The most files a folder script may hold, and the most bytes; one with more is not listed.
const MAX_FILES: usize = 1_000;
const MAX_BYTES: u64 = 16 << 20;

const INDEX: &str = "index.lua";

/// RynthLua's starter scripts (RynthSuite, MIT, Copyright (c) 2025 tombohar).
pub const EXAMPLES: [(&str, &str); 3] = [
    (
        "Example - Hello",
        include_str!("lua-examples/Example - Hello.lua"),
    ),
    (
        "Example - Wisp Essence",
        include_str!("lua-examples/Example - Wisp Essence.lua"),
    ),
    (
        "Example - Tells",
        include_str!("lua-examples/Example - Tells.lua"),
    ),
];

/// Whether `path`, links followed, is inside `root`, links followed too.
fn inside(root: &Path, path: &Path) -> bool {
    match (root.canonicalize(), path.canonicalize()) {
        (Ok(root), Ok(path)) => path.starts_with(root),
        _ => false,
    }
}

/// Whether `path` may be made or replaced: what there is of it is inside `root`.
fn may_write(root: &Path, path: &Path) -> bool {
    let mut at = path;
    loop {
        // A link to nowhere is there, though what it leads to is not.
        if at.symlink_metadata().is_ok() {
            return inside(root, at);
        }
        match at.parent() {
            Some(p) if p.starts_with(root) => at = p,
            _ => return false,
        }
    }
}

/// The scripts folder.
#[derive(Debug, Clone)]
pub struct ScriptDir {
    root: PathBuf,
    /// Each script's file or folder, as last listed.
    paths: BTreeMap<String, PathBuf>,
}

impl ScriptDir {
    /// The `Scripts` folder of the suite folder `suite`. Made when there is none yet, with the
    /// scripts of RynthAi's older folder, else with `examples`.
    #[must_use]
    pub fn open(suite: &Path, examples: &[(&str, &str)]) -> Self {
        let root = suite.join(FOLDER).join("Scripts");
        if !root.exists() {
            if let Err(e) = Self::begin(suite, &root, examples) {
                tracing::warn!("the scripts folder could not be made: {e}");
            }
        }
        Self {
            root,
            paths: BTreeMap::new(),
        }
    }

    fn begin(suite: &Path, root: &Path, examples: &[(&str, &str)]) -> std::io::Result<()> {
        std::fs::create_dir_all(root)?;
        let mut copied = false;
        if let Ok(old) = std::fs::read_dir(suite.join("RynthAi").join("LuaScripts")) {
            for e in old.flatten().filter(|e| is_lua(&e.path())) {
                std::fs::copy(e.path(), root.join(e.file_name()))?;
                copied = true;
            }
        }
        if !copied {
            for (name, text) in examples {
                std::fs::write(root.join(format!("{name}.lua")), text)?;
            }
        }
        Ok(())
    }

    /// Every file of folder script `dir`, by path; none when it holds too much or a link leads out.
    fn folder_files(&self, dir: &Path) -> Option<BTreeMap<String, Vec<u8>>> {
        let mut out = BTreeMap::new();
        let mut size = 0;
        let mut stack = vec![(dir.to_owned(), String::new())];
        while let Some((at, prefix)) = stack.pop() {
            for e in std::fs::read_dir(&at).ok()?.flatten() {
                let Ok(name) = e.file_name().into_string() else {
                    continue;
                };
                if name.starts_with('.') {
                    continue;
                }
                let path = e.path();
                if !inside(dir, &path) {
                    return None;
                }
                let meta = path.metadata().ok()?;
                if meta.is_dir() {
                    // A link to a folder above would go round for ever.
                    if !path.symlink_metadata().ok()?.is_symlink() {
                        stack.push((path, format!("{prefix}{name}/")));
                    }
                    continue;
                }
                size += meta.len();
                if size > MAX_BYTES || out.len() >= MAX_FILES {
                    return None;
                }
                out.insert(format!("{prefix}{name}"), std::fs::read(&path).ok()?);
            }
        }
        Some(out)
    }
}

fn is_lua(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("lua"))
        && path.is_file()
}

/// What `script.json` in `dir` says of the script.
fn described(dir: &Path, found: &mut FoundScript) {
    let file = dir.join("script.json");
    if !inside(dir, &file) || file.metadata().map_or(true, |m| m.len() > 64 << 10) {
        return;
    }
    let Ok(text) = std::fs::read_to_string(file) else {
        return;
    };
    let text = text.trim_start_matches('\u{FEFF}');
    let Ok(v) = serde_json::from_str::<serde_json::Value>(text) else {
        return;
    };
    let word = |key: &str| v[key].as_str().unwrap_or_default().trim().to_owned();
    found.description = word("description");
    found.author = word("author");
    found.version = word("version");
    found.suggests = Auto::parse(&word("autostart")).filter(|a| *a != Auto::Off);
}

impl ScriptFolder for ScriptDir {
    fn list(&mut self) -> Vec<FoundScript> {
        self.paths.clear();
        let mut out: Vec<FoundScript> = Vec::new();
        let Ok(entries) = std::fs::read_dir(&self.root) else {
            return out;
        };
        let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        // A folder comes before a file of its name, as on Windows.
        paths.sort_by_key(|p| (!p.is_dir(), p.clone()));
        for path in paths {
            let folder = path.is_dir();
            let name = if folder {
                path.file_name()
            } else {
                path.file_stem()
            };
            let Some(name) = name.and_then(|n| n.to_str()).map(str::to_owned) else {
                continue;
            };
            let there = if folder {
                path.join(INDEX).is_file()
            } else {
                is_lua(&path)
            };
            let taken = |f: &FoundScript| f.name.to_lowercase() == name.to_lowercase();
            if !there
                || check_name(&name).is_err()
                || !inside(&self.root, &path)
                || out.iter().any(taken)
            {
                continue;
            }
            let mut found = FoundScript {
                name: name.clone(),
                folder,
                ..FoundScript::default()
            };
            if folder {
                described(&path, &mut found);
            }
            self.paths.insert(name, path);
            out.push(found);
        }
        out
    }

    fn read(&mut self, name: &str) -> Option<ScriptFiles> {
        let path = self.paths.get(name)?;
        if !inside(&self.root, path) {
            return None;
        }
        if path.is_dir() {
            return Some(ScriptFiles {
                entry: INDEX.to_owned(),
                files: self.folder_files(path).filter(|f| f.contains_key(INDEX))?,
            });
        }
        if path.metadata().ok()?.len() > SOURCE_BYTES as u64 {
            return None;
        }
        let entry = path.file_name()?.to_str()?.to_owned();
        let text = std::fs::read(path).ok()?;
        Some(ScriptFiles {
            files: [(entry.clone(), text)].into(),
            entry,
        })
    }

    fn save(&mut self, name: &str, text: &str) -> Result<(), String> {
        check_name(name)?;
        let path = match self.paths.get(name) {
            Some(p) if p.is_dir() => p.join(INDEX),
            Some(p) => p.clone(),
            None => self.root.join(format!("{name}.lua")),
        };
        std::fs::create_dir_all(&self.root).map_err(|e| e.to_string())?;
        if !may_write(&self.root, &path) {
            return Err(format!("{name} is a link out of the scripts folder."));
        }
        // Written beside it and put in its place, so a full disk never leaves half a script.
        let beside = path.with_extension("lua.new");
        std::fs::write(&beside, text)
            .and_then(|()| std::fs::rename(&beside, &path))
            .map_err(|e| {
                let _ = std::fs::remove_file(&beside);
                format!("{name} could not be saved: {e}")
            })
    }

    fn delete(&mut self, name: &str) -> Result<(), String> {
        let path = self
            .paths
            .get(name)
            .ok_or_else(|| format!("No script named '{name}'."))?;
        if path.is_dir() {
            return Err(format!(
                "{name} is a folder. Delete it from the scripts folder."
            ));
        }
        let aside = (1..1000)
            .map(|n| match n {
                1 => path.with_extension("lua.bak"),
                n => path.with_extension(format!("lua.{n}.bak")),
            })
            .find(|p| p.symlink_metadata().is_err())
            .ok_or("There are too many deleted copies of it.")?;
        std::fs::rename(path, aside).map_err(|e| format!("{name} could not be deleted: {e}"))
    }

    fn path(&self) -> Option<PathBuf> {
        Some(self.root.clone())
    }
}

/// Each script's `Data` folder, by the script's name.
#[derive(Debug, Clone)]
pub struct ScriptData(DirFiles);

impl ScriptData {
    #[must_use]
    pub fn open(suite: &Path) -> Self {
        Self(DirFiles {
            root: suite.join(FOLDER).join("Data"),
        })
    }

    fn at(&self, script: &str, path: &str) -> (PathBuf, PathBuf) {
        let own = self.0.root.join(script);
        let path = own.join(path);
        (own, path)
    }
}

impl PluginFiles for ScriptData {
    fn list(&mut self, script: &str) -> Vec<String> {
        if check_name(script).is_err() {
            return Vec::new();
        }
        self.0.list(script)
    }

    fn read(&mut self, script: &str, path: &str) -> Option<Vec<u8>> {
        check_name(script).ok()?;
        let (own, at) = self.at(script, path);
        (inside(&own, &at) && at.metadata().ok()?.len() <= MAX_BYTES)
            .then(|| self.0.read(script, path))
            .flatten()
    }

    fn write(&mut self, script: &str, path: &str, bytes: &[u8]) -> Result<(), String> {
        check_name(script)?;
        let (own, at) = self.at(script, path);
        std::fs::create_dir_all(&own).map_err(|e| e.to_string())?;
        if !may_write(&own, &at) {
            return Err(format!("{path} leads out of the script's data folder"));
        }
        // The error names no folder of the player's.
        self.0
            .write(script, path, bytes)
            .map_err(|_| format!("{path} could not be written"))
    }

    fn delete(&mut self, script: &str, path: &str) -> Result<(), String> {
        check_name(script)?;
        let (own, at) = self.at(script, path);
        if !at.symlink_metadata().is_ok_and(|m| m.is_file()) || !inside(&own, &at) {
            return Err(format!("there is no {path}"));
        }
        std::fs::remove_file(&at).map_err(|_| format!("{path} could not be deleted"))
    }

    fn file_size(&mut self, script: &str, path: &str) -> Option<u64> {
        check_name(script).ok()?;
        let (own, at) = self.at(script, path);
        let m = inside(&own, &at).then(|| at.metadata().ok()).flatten()?;
        m.is_file().then_some(m.len())
    }

    fn size(&mut self, script: &str) -> u64 {
        self.list(script)
            .iter()
            .filter_map(|f| self.at(script, f).1.symlink_metadata().ok())
            .map(|m| m.len())
            .sum()
    }

    fn folder(&self, script: &str) -> Option<PathBuf> {
        self.0.folder(script)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A suite folder of a test's own, gone at its end.
    struct Suite(PathBuf);

    impl Suite {
        fn new(tag: &str) -> Self {
            let d = std::env::temp_dir().join(format!("pyreal-lua-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir_all(&d).unwrap();
            Self(d)
        }

        fn put(&self, path: &str, text: &str) {
            let p = self.0.join(path);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        }

        fn has(&self, path: &str) -> bool {
            self.0.join(path).exists()
        }
    }

    impl Drop for Suite {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn scripts_are_found_as_on_windows() {
        let s = Suite::new("found");
        s.put("RynthLua/Scripts/xp.lua", "print(1)");
        s.put("RynthLua/Scripts/notes.txt", "no");
        s.put("RynthLua/Scripts/Loot/index.lua", "require('lib.a')");
        s.put("RynthLua/Scripts/Loot/lib/a.lua", "return 1");
        s.put(
            "RynthLua/Scripts/Loot/script.json",
            "\u{FEFF}{\"description\": \"Loots\", \"autostart\": \"global\"}",
        );
        s.put("RynthLua/Scripts/loot.lua", "the folder comes first");
        s.put("RynthLua/Scripts/empty/readme.md", "no index");
        let mut dir = ScriptDir::open(&s.0, &[("Example", "")]);
        let found = dir.list();
        let names: Vec<&str> = found.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["Loot", "xp"], "no examples over the player's own");
        assert_eq!(found[0].description, "Loots");
        assert_eq!(found[0].suggests, Some(Auto::Global));
        let files = dir.read("Loot").unwrap();
        let paths: Vec<&str> = files.files.keys().map(String::as_str).collect();
        assert_eq!(paths, ["index.lua", "lib/a.lua", "script.json"]);
        let before = files.hash();
        s.put("RynthLua/Scripts/Loot/lib/a.lua", "return 2");
        assert_ne!(dir.read("Loot").unwrap().hash(), before);
    }

    #[test]
    fn a_first_folder_has_the_examples_or_the_older_scripts() {
        let s = Suite::new("first");
        assert_eq!(
            ScriptDir::open(&s.0, &[("Example", "print(1)")])
                .list()
                .len(),
            1
        );
        std::fs::remove_dir_all(s.0.join(FOLDER)).unwrap();
        s.put("RynthAi/LuaScripts/old.lua", "print(2)");
        let found = ScriptDir::open(&s.0, &[("Example", "print(1)")]).list();
        assert_eq!(found[0].name, "old");
        assert_eq!(found.len(), 1);
    }

    #[test]
    fn a_script_is_saved_and_set_aside() {
        let s = Suite::new("save");
        let mut dir = ScriptDir::open(&s.0, &[]);
        assert!(dir.save("../out", "x").is_err());
        dir.save("mine", "print(1)").unwrap();
        dir.list();
        dir.save("mine", "print(2)").unwrap();
        assert_eq!(dir.read("mine").unwrap().files["mine.lua"], b"print(2)");
        dir.delete("mine").unwrap();
        assert!(dir.list().is_empty());
        assert!(s.has("RynthLua/Scripts/mine.lua.bak"));
        dir.save("mine", "print(3)").unwrap();
        dir.list();
        dir.delete("mine").unwrap();
        assert!(
            s.has("RynthLua/Scripts/mine.lua.2.bak"),
            "the first is kept"
        );
    }

    /// A link out of the scripts folder or a script's data is followed by nothing.
    #[cfg(unix)]
    #[test]
    fn no_link_leads_out() {
        use std::os::unix::fs::symlink;
        let s = Suite::new("links");
        s.put("secret.lua", "secret");
        s.put("elsewhere/index.lua", "secret");
        s.put("RynthLua/Scripts/ok/index.lua", "");
        let root = s.0.join("RynthLua/Scripts");
        symlink(s.0.join("secret.lua"), root.join("a.lua")).unwrap();
        symlink(s.0.join("elsewhere"), root.join("b")).unwrap();
        symlink(s.0.join("secret.lua"), root.join("ok/c.lua")).unwrap();
        let mut dir = ScriptDir::open(&s.0, &[]);
        let names: Vec<String> = dir.list().into_iter().map(|f| f.name).collect();
        assert_eq!(names, ["ok"]);
        assert_eq!(dir.read("ok"), None);
        assert!(dir.save("a", "over it").is_err());

        let mut data = ScriptData::open(&s.0);
        data.write("x", "sub/a.txt", b"one").unwrap();
        assert_eq!(data.read("x", "sub/a.txt").unwrap(), b"one");
        assert_eq!((data.list("x").len(), data.size("x")), (1, 3));
        assert_eq!(data.file_size("x", "sub/a.txt"), Some(3));
        let own = s.0.join("RynthLua/Data/x");
        symlink(s.0.join("secret.lua"), own.join("b.txt")).unwrap();
        symlink(s.0.join("elsewhere"), own.join("dir")).unwrap();
        symlink(s.0.join("new.txt"), own.join("nowhere.txt")).unwrap();
        for path in ["b.txt", "dir/index.lua", "../../../secret.lua"] {
            assert_eq!(data.read("x", path), None, "{path}");
            assert_eq!(data.file_size("x", path), None, "{path}");
        }
        for path in ["b.txt", "dir/new.txt", "dir/more/new.txt", "nowhere.txt"] {
            assert!(data.write("x", path, b"over").is_err(), "{path}");
        }
        assert!(!s.has("new.txt") && !s.has("elsewhere/new.txt") && !s.has("elsewhere/more"));
        assert_eq!(std::fs::read(s.0.join("secret.lua")).unwrap(), b"secret");
        for name in ["..", "a/b", ""] {
            assert!(data.write(name, "a.txt", b"x").is_err(), "{name:?}");
        }
    }
}
