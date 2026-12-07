//! The suite folder: where it is, the folders a login makes, and the copy of the earlier
//! `automation/` folder into it.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use super::layout::{self, Files};
use super::named::Kind;
use super::suite::{self, suite_dir_with, MARKER};
use crate::automation::Native;

/// A folder of its own under the system's temporary folder, removed after.
struct Scratch(PathBuf);

impl Scratch {
    fn new(tag: &str) -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let p = std::env::temp_dir().join(format!(
            "pyreal-suite-{tag}-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).expect("scratch folder");
        Self(p)
    }

    /// The settings folder, as the player's `dev-settings`, with a folder of its own beside it for
    /// the suite to be made in.
    fn settings(&self) -> PathBuf {
        let s = self.0.join("dev-settings");
        std::fs::create_dir_all(&s).expect("settings");
        s
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().expect("parent")).expect("folder");
    std::fs::write(path, text).expect("written");
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// Every file under `dir` with its text, by its path from `dir`.
fn tree(dir: &Path) -> BTreeMap<String, String> {
    fn walk(base: &Path, dir: &Path, out: &mut BTreeMap<String, String>) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(base, &p, out);
            } else {
                let rel = p.strip_prefix(base).expect("under");
                out.insert(
                    rel.to_string_lossy().replace('\\', "/"),
                    String::from_utf8_lossy(&std::fs::read(&p).expect("read")).into_owned(),
                );
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(dir, dir, &mut out);
    out
}

// ---- Where the suite is ----

#[test]
fn the_suite_is_where_the_environment_names_it_when_it_is_set() {
    let s = Scratch::new("env");
    let settings = s.settings();
    let named = s.0.join("elsewhere/Suite");
    let got = suite_dir_with(&settings, Some(named.as_os_str()));
    assert_eq!(got, named);
    assert!(named.is_dir(), "it is made");
    assert!(!s.0.join("RynthSuite").exists(), "beside is not made");
}

#[test]
fn with_no_environment_the_suite_is_beside_the_settings_folder() {
    let s = Scratch::new("beside");
    let settings = s.settings();
    let got = suite_dir_with(&settings, None);
    assert_eq!(got, s.0.join("RynthSuite"));
    assert!(got.is_dir());
    // An empty or blank variable is no variable.
    let again = suite_dir_with(&settings, Some(OsStr::new("  ")));
    assert_eq!(again, got);
    let empty = suite_dir_with(&settings, Some(OsStr::new("")));
    assert_eq!(empty, got);
}

#[test]
fn a_suite_that_cannot_be_made_gives_way_to_the_next_choice() {
    // The variable names a place a file is in the way of: beside is used.
    let s = Scratch::new("fallback");
    let settings = s.settings();
    write(&s.0.join("blocked"), "a file");
    let blocked = s.0.join("blocked/Suite");
    let got = suite_dir_with(&settings, Some(blocked.as_os_str()));
    assert_eq!(got, s.0.join("RynthSuite"));
    // Beside is blocked too: inside the settings folder.
    let t = Scratch::new("fallback-inside");
    let settings = t.settings();
    write(&t.0.join("RynthSuite"), "a file in the way");
    let got = suite_dir_with(&settings, None);
    assert_eq!(got, settings.join("RynthSuite"));
    assert!(got.is_dir());
    assert_eq!(got, suite::inside(&settings));
}

// ---- The folders ----

#[test]
fn each_kind_of_file_has_its_folder_in_the_servers() {
    let f = Files::new(Path::new("/suite"), "Thistle/down", "Sir O'Brien");
    let server = Path::new("/suite/Thistle_down");
    assert_eq!(f.server_dir(), server);
    assert_eq!(
        f.character_path(),
        server.join("Character/Sir O'Brien.toml")
    );
    assert_eq!(f.profiles_dir(), server.join("Character/Profiles"));
    assert_eq!(
        f.list_path("monsters", "Swamp"),
        server.join("Character/Lists/monsters/Swamp.toml")
    );
    assert_eq!(
        f.list_path("heal", "default"),
        server.join("Character/Lists/heal/default.toml")
    );
    assert_eq!(
        f.list_path("buff-profiles", "Fight"),
        server.join("Buffs/Fight.toml")
    );
    assert_eq!(f.metas_dir(), server.join("Meta"));
    assert_eq!(f.routes_dir(), server.join("Nav"));
    assert_eq!(f.layouts_dir(), server.join("Layout"));
    assert_eq!(f.loot_dir(), server.join("Loot"));
    assert_eq!(f.buffs_dir(), server.join("Buffs"));
    assert_eq!(f.trade_dir(), server.join("AutoTrade"));
    assert_eq!(f.vendor_dir(), server.join("AutoVendor"));
    // What the servers share stays at the suite's root.
    assert_eq!(f.defaults_path(), Path::new("/suite/defaults.toml"));
    assert_eq!(f.old_dir(), Path::new("/suite/old"));
    // The logs are in the settings folder, which a Files on a folder alone takes to be its parent.
    assert_eq!(f.settings_dir(), Some(Path::new("/")));
    let g = Files::new(Path::new("/suite"), "W", "C").with_settings(Path::new("/s"));
    assert_eq!(g.settings_dir(), Some(Path::new("/s")));
}

const FOLDERS: [&str; 8] = [
    "Character",
    "Meta",
    "Nav",
    "Layout",
    "Loot",
    "Buffs",
    "AutoTrade",
    "AutoVendor",
];

#[test]
fn a_login_against_an_empty_settings_folder_makes_every_folder() {
    let s = Scratch::new("login");
    let settings = s.settings();
    let n = Native::open_in(
        Some(&settings),
        Some(&s.0.join("RynthSuite")),
        "Thistledown",
        "Mira",
        None,
    );
    let server = s.0.join("RynthSuite/Thistledown");
    for d in FOLDERS {
        assert!(server.join(d).is_dir(), "{d} is made");
    }
    assert!(server.join("Character/Profiles").is_dir());
    assert!(server.join("Character/Lists").is_dir());
    for kind in layout::LIST_KINDS {
        assert!(n.files().expect("files").lists_dir(kind).is_dir(), "{kind}");
    }
    // Nothing is written but the folders and the markers of what was copied.
    let files: Vec<String> = tree(&s.0.join("RynthSuite")).into_keys().collect();
    assert!(files.iter().all(|f| f.ends_with(MARKER)), "{files:?}");
    // And Open folder opens each kind's.
    for (kind, folder) in [
        (Kind::Profile, "Character/Profiles"),
        (Kind::Layout, "Layout"),
        (Kind::Nav, "Nav"),
        (Kind::Loot, "Loot"),
        (Kind::Meta, "Meta"),
        (Kind::Buffs, "Buffs"),
    ] {
        assert_eq!(n.named_folder(kind), Some(server.join(folder)), "{folder}");
    }
    assert_eq!(n.server_folder(), Some(server));
    // A second login, and one on another server, make theirs and leave the first as it is.
    let _ = Native::open_in(
        Some(&settings),
        Some(&s.0.join("RynthSuite")),
        "Frostfell",
        "Mira",
        None,
    );
    for d in FOLDERS {
        assert!(s.0.join("RynthSuite/Frostfell").join(d).is_dir(), "{d}");
        assert!(s.0.join("RynthSuite/Thistledown").join(d).is_dir(), "{d}");
    }
}

#[test]
fn a_login_with_no_suite_named_keeps_it_inside_the_settings_folder() {
    let s = Scratch::new("inside");
    let settings = s.settings();
    let n = Native::open(Some(&settings), "Thistledown", "Mira");
    assert!(settings.join("RynthSuite/Thistledown/Nav").is_dir());
    assert!(!s.0.join("RynthSuite").exists());
    assert_eq!(
        n.files().map(|f| f.root.clone()),
        Some(settings.join("RynthSuite"))
    );
    // The log stays where it was.
    assert!(n
        .engine
        .log()
        .file_path()
        .is_some_and(|p| p.starts_with(settings.join("automation"))));
}

#[test]
fn a_folder_that_cannot_be_made_is_said_in_the_log_and_does_not_stop_the_login() {
    let s = Scratch::new("blocked");
    let settings = s.settings();
    let suite = s.0.join("RynthSuite");
    write(
        &suite.join("Thistledown"),
        "a file where the server folder goes",
    );
    let n = Native::open_in(Some(&settings), Some(&suite), "Thistledown", "Mira", None);
    assert!(n.files().is_some());
    let log: Vec<String> = n.engine.log().lines().map(|l| l.text.clone()).collect();
    assert!(
        log.iter().any(|l| l.contains("could not be made")),
        "{log:?}"
    );
}

// ---- The copy of the earlier folder ----

/// An earlier `automation/` folder in `settings`, as test builds before the suite kept it.
fn old_folder(settings: &Path) -> PathBuf {
    let old = settings.join("automation");
    write(
        &old.join("Thistledown/Mira.toml"),
        "format = 1\n[auto_heal]\nhealth_below = 55\n[lists]\nmonsters = \"Swamp\"\n",
    );
    write(
        &old.join("Thistledown/Borin.toml"),
        "format = 1\n[auto_heal]\nhealth_below = 33\n",
    );
    write(&old.join("Thistledown/Mira.shop-ledger.txt"), "ledger\n");
    write(&old.join("Thistledown/weakness-learned.tsv"), "learned\n");
    write(
        &old.join("Frostfell/Mira.toml"),
        "format = 1\n[auto_heal]\nhealth_below = 11\n",
    );
    write(&old.join("routes/farm.nav"), "uTank2 NAV 1.2\n2\n0\n");
    write(&old.join("routes/Deleted/gone.nav"), "deleted route\n");
    write(&old.join("loot/Rares.utl"), "UTL\n1\n0\n");
    write(&old.join("metas/hunt.af"), "meta\n");
    write(
        &old.join("lists/monsters/Swamp.toml"),
        "format = 1\n[[monster]]\nname = \"Mosswart\"\n",
    );
    write(&old.join("lists/buff-profiles/Fight.toml"), "format = 1\n");
    write(&old.join("lists/heal/default.toml"), "format = 1\n");
    write(&old.join("profiles/Swamp.toml"), "format = 1\n");
    write(&old.join("layouts/Hunting.toml"), "format = 1\n");
    write(
        &old.join("defaults.toml"),
        "format = 1\n[auto_heal]\nhealth_below = 70\n",
    );
    write(&old.join("claude-spend.txt"), "spend\n");
    write(&old.join("claude-spend.lock"), "lock\n");
    write(&old.join("Mira.log"), "a log line\n");
    old
}

#[test]
fn the_earlier_folder_is_copied_into_the_suite_once_and_left_as_it_was() {
    let s = Scratch::new("copy");
    let settings = s.settings();
    let old = old_folder(&settings);
    let before = tree(&old);
    let suite = s.0.join("RynthSuite");
    let n = Native::open_in(Some(&settings), Some(&suite), "Thistledown", "Mira", None);
    let server = suite.join("Thistledown");
    // This character's file, the server's kinds, and what the servers share.
    assert!(read(&server.join("Character/Mira.toml")).contains("health_below = 55"));
    // The shop's old ledger stays behind.
    assert!(!server.join("AutoTrade/Mira.shop-ledger.txt").exists());
    assert_eq!(read(&server.join("Nav/farm.nav")), "uTank2 NAV 1.2\n2\n0\n");
    assert_eq!(read(&server.join("Loot/Rares.utl")), "UTL\n1\n0\n");
    assert_eq!(read(&server.join("Meta/hunt.af")), "meta\n");
    assert!(server.join("Character/Lists/monsters/Swamp.toml").exists());
    assert!(server.join("Buffs/Fight.toml").exists());
    assert!(server.join("Character/Lists/heal/default.toml").exists());
    assert!(server.join("Character/Profiles/Swamp.toml").exists());
    assert!(server.join("Layout/Hunting.toml").exists());
    assert_eq!(read(&server.join("weakness-learned.tsv")), "learned\n");
    assert!(read(&suite.join("defaults.toml")).contains("health_below = 70"));
    // The old AI spend stays behind.
    assert!(!suite.join("claude-spend.txt").exists());
    // Not the other characters', not the Deleted folders, not the locks and logs.
    assert!(!server.join("Character/Borin.toml").exists());
    assert!(!suite.join("Frostfell").exists());
    assert!(!server.join("Nav/Deleted").exists());
    assert!(!suite.join("claude-spend.lock").exists(), "nor its lock");
    assert!(!suite.join("Mira.log").exists());
    // The old folder is as it was (its log has grown, which is the engine's own).
    let mut after = tree(&old);
    after.remove("Mira.log");
    let mut was = before;
    was.remove("Mira.log");
    assert_eq!(after, was, "the old files are untouched");
    // The marker says what was done, and the log says it.
    let marked = read(&server.join(MARKER));
    assert!(
        marked.contains("server\n") && marked.contains("character Mira\n"),
        "{marked}"
    );
    assert!(read(&suite.join(MARKER)).contains("shared\n"));
    let log: Vec<String> = n.engine.log().lines().map(|l| l.text.clone()).collect();
    let said = log
        .iter()
        .filter(|l| l.starts_with("Copied "))
        .cloned()
        .collect::<Vec<_>>()
        .join(" | ");
    for part in [
        "1 shared files",
        "1 routes",
        "1 loot profiles",
        "1 metas",
        "1 buff profiles",
        "1 character settings file",
        "the old folder is as it was",
    ] {
        assert!(said.contains(part), "{part}: {said}");
    }
    // The settings read from the new place.
    let doc = n.files().expect("files").load();
    assert!(doc
        .feature_text("auto-heal.toml")
        .contains("health_below = 55"));
    assert!(doc.feature_text("auto-combat.toml").contains("Mosswart"));
    assert!(doc.refused.is_empty(), "{:?}", doc.refused);
    // A later login on the new settings brings the same.
    let again = Native::open_in(Some(&settings), Some(&suite), "Thistledown", "Mira", None);
    assert!(again
        .files()
        .expect("files")
        .load()
        .feature_text("auto-heal.toml")
        .contains("health_below = 55"));
}

#[test]
fn what_the_player_deletes_or_changes_is_never_brought_back_or_written_over() {
    let s = Scratch::new("never");
    let settings = s.settings();
    let old = old_folder(&settings);
    let suite = s.0.join("RynthSuite");
    let server = suite.join("Thistledown");
    let login =
        |who: &str| Native::open_in(Some(&settings), Some(&suite), "Thistledown", who, None);
    drop(login("Mira"));
    // Changed and deleted on purpose.
    write(
        &server.join("Character/Borin.toml"),
        "format = 1\n[auto_heal]\nhealth_below = 99\n",
    );
    std::fs::remove_file(server.join("Character/Mira.toml")).expect("deleted");
    std::fs::remove_file(server.join("Nav/farm.nav")).expect("deleted");
    std::fs::remove_file(suite.join("defaults.toml")).expect("deleted");
    // The old folder changes after: what it holds now is not copied over either.
    write(&old.join("routes/new.nav"), "new\n");
    write(
        &old.join("Thistledown/Mira.toml"),
        "format = 1\n[auto_heal]\nhealth_below = 1\n",
    );
    let n = login("Mira");
    let mira = std::fs::read_to_string(server.join("Character/Mira.toml")).unwrap_or_default();
    assert!(!mira.contains("health_below"), "not brought back: {mira}");
    assert!(!server.join("Nav/farm.nav").exists());
    assert!(!server.join("Nav/new.nav").exists());
    assert!(!suite.join("defaults.toml").exists());
    let log: Vec<String> = n.engine.log().lines().map(|l| l.text.clone()).collect();
    assert!(!log.iter().any(|l| l.starts_with("Copied ")), "{log:?}");
    // Another character of the server, later, has its own file brought across, and only it.
    // (A file of its own there already is kept.)
    let borin = login("Borin");
    assert!(read(&server.join("Character/Borin.toml")).contains("health_below = 99"));
    assert!(!server.join("Nav/farm.nav").exists());
    assert!(borin
        .files()
        .expect("files")
        .load()
        .feature_text("auto-heal.toml")
        .contains("health_below = 99"));
    assert!(read(&server.join(MARKER)).contains("character Borin\n"));
    // Another server of the same settings has its own, from the same old folder.
    let _ = Native::open_in(Some(&settings), Some(&suite), "Frostfell", "Mira", None);
    assert!(read(&suite.join("Frostfell/Character/Mira.toml")).contains("health_below = 11"));
    assert!(suite.join("Frostfell/Nav/farm.nav").exists());
}

#[test]
fn a_kind_the_server_has_files_of_is_left_alone_and_nothing_is_written_over() {
    let s = Scratch::new("kinds");
    let settings = s.settings();
    old_folder(&settings);
    let suite = s.0.join("RynthSuite");
    let server = suite.join("Thistledown");
    write(&server.join("Loot/Mine.utl"), "mine\n");
    write(&server.join("Character/Mira.toml"), "format = 1\n");
    write(&suite.join("defaults.toml"), "format = 1\n");
    drop(Native::open_in(
        Some(&settings),
        Some(&suite),
        "Thistledown",
        "Mira",
        None,
    ));
    assert!(
        !server.join("Loot/Rares.utl").exists(),
        "Loot had a file already"
    );
    assert_eq!(read(&server.join("Loot/Mine.utl")), "mine\n");
    assert_eq!(read(&server.join("Character/Mira.toml")), "format = 1\n");
    assert_eq!(read(&suite.join("defaults.toml")), "format = 1\n");
    // The kinds with none were brought.
    assert!(server.join("Nav/farm.nav").exists());
    assert!(server.join("Meta/hunt.af").exists());
}

#[test]
fn no_earlier_folder_means_nothing_to_copy_and_no_trouble() {
    let s = Scratch::new("none");
    let f = Files::new(&s.0.join("RynthSuite"), "Thistledown", "Mira");
    assert!(f.make_tree().is_empty());
    assert!(suite::bring_across(&f, &s.0.join("automation")).is_empty());
    assert!(!f.server_dir().join(MARKER).exists());
    // An earlier folder with nothing in it makes only its markers.
    std::fs::create_dir_all(s.0.join("automation")).expect("folder");
    assert!(suite::bring_across(&f, &s.0.join("automation")).is_empty());
    assert!(f.server_dir().join(MARKER).exists());
}

#[test]
fn loose_files_of_the_earliest_builds_are_copied_and_moved_into_the_new_layout() {
    let s = Scratch::new("loose");
    let settings = s.settings();
    let old = settings.join("automation");
    write(&old.join("auto-heal.toml"), "health_below = 44\n");
    write(&old.join("home.nav"), "uTank2 NAV 1.2\n2\n0\n");
    let suite = s.0.join("RynthSuite");
    let n = Native::open_in(Some(&settings), Some(&suite), "Thistledown", "Mira", None);
    assert!(n
        .files()
        .expect("files")
        .load()
        .feature_text("auto-heal.toml")
        .contains("health_below = 44"));
    assert!(suite.join("Thistledown/Nav/home.nav").exists());
    assert!(suite.join("old/auto-heal.toml").exists());
    assert!(old.join("auto-heal.toml").exists(), "the old file stays");
}
