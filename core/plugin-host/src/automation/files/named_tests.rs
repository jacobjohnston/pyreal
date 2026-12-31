//! The Loaded files drawer's files: named profiles and layouts, and Save As, New, Rename, Move
//! to Deleted and Reload for them and for routes, loot profiles and metas.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

use pyreal_automation::{Clock, FakeClock, Log, WallTime};

use super::layout::{self, Files};
use super::named::{self, Act, Kind, LayoutDoc};
use crate::automation::Native;

/// A folder of its own under the system's temporary folder, removed after.
struct Scratch(PathBuf);

impl Scratch {
    fn new(tag: &str) -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let p = std::env::temp_dir().join(format!(
            "pyreal-named-{tag}-{}-{}",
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

/// 2026-12-06 15:30:12 UTC.
const WHEN: u64 = 1_796_571_012_000;

const NAV: &str = "uTank2 NAV 1.2\n2\n3\n0\n33.8\n42.2\n0.05\n0\n3\n33.9\n42.3\n0\n0\n1500\n4\n34\n42.4\n0\n0\n/say hi\n";

fn files(root: &Path) -> Files {
    Files::new(root, "Thistledown", "Mira")
}

/// The character's engine over `root`, as a login opens it.
fn login(root: &Path) -> Native {
    let clock: Arc<dyn Clock> = Arc::new(FakeClock::new(WallTime {
        unix_ms: WHEN,
        utc_offset_secs: 0,
    }));
    Native::with(clock, Log::in_memory(), "Mira", Some(files(root)))
}

fn write(p: &Path, text: &str) {
    std::fs::create_dir_all(p.parent().expect("folder")).expect("folder");
    std::fs::write(p, text).expect("written");
}

fn read(p: &Path) -> String {
    std::fs::read_to_string(p).unwrap_or_default()
}

/// A character whose file sets Auto-Heal's line at `heal` and has a monster rule named `monster`.
fn character(root: &Path, heal: u32, monster: &str) {
    write(
        &files(root).character_path(),
        &format!(
            "format = 1\n[auto_heal]\nhealth_below = {heal}\n[kept.automation]\non = [\"vitals\"]\n"
        ),
    );
    write(
        &files(root).list_path("monsters", "default"),
        &format!(
            "format = 1\n[[monster]]\nname = \"{monster}\"\npriority = 3\n[[monster]]\nname = \"\"\npriority = 1\n"
        ),
    );
}

fn set_heal(root: &Path, heal: i64) {
    let mut doc = files(root).load();
    let mut t = doc.section("auto_heal");
    t.insert("health_below".into(), heal.into());
    doc.set_section("auto_heal", t);
    doc.save(&files(root)).expect("saved");
}

fn heal_line(n: &Native) -> Option<i64> {
    n.doc
        .section("auto_heal")
        .get("health_below")
        .and_then(toml::Value::as_integer)
}

fn monsters(doc: &layout::Doc) -> Vec<String> {
    doc.section("auto_combat")
        .get("monster")
        .and_then(toml::Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter_map(|r| r.get("name").and_then(toml::Value::as_str))
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn act(n: &mut Native, kind: Kind, a: Act) -> named::Done {
    n.named(kind, a, None).expect("done")
}

fn save_as(name: &str) -> Act {
    Act::SaveAs {
        name: name.into(),
        replace: false,
    }
}

#[test]
fn a_name_typed_is_made_safe_and_never_leaves_its_folder() {
    assert_eq!(
        named::clean_name("  Swamp Run.toml "),
        Ok("Swamp Run".into())
    );
    assert_eq!(named::clean_name("farm.NAV"), Ok("farm".into()));
    assert_eq!(named::clean_name("../../evil"), Ok("______evil".into()));
    assert_eq!(named::clean_name("..\\x"), Ok("___x".into()));
    assert!(named::clean_name("").is_err());
    assert!(named::clean_name("   ").is_err());
    assert!(named::clean_name("../..").is_err(), "no letter or digit");
    assert!(
        named::clean_name("deleted").is_err(),
        "the Deleted folder's name"
    );
    let dir = Path::new("/s/automation/profiles");
    let p = named::named_path(dir, &named::clean_name("../../../x").expect("safe"));
    assert_eq!(p.parent(), Some(dir));
}

#[test]
fn a_file_moved_to_deleted_keeps_its_time_and_never_replaces_an_earlier_copy() {
    let s = Scratch::new("deleted");
    let stamp = named::stamp(WallTime {
        unix_ms: WHEN,
        utc_offset_secs: 0,
    });
    assert_eq!(stamp, "2026-12-06_153012");
    let f = s.0.join("Thistledown/Nav/farm.nav");
    for round in 1..=3 {
        write(&f, &format!("round {round}"));
        let to = named::move_to_deleted(&f, &stamp).expect("moved");
        assert!(!f.exists());
        assert_eq!(read(&to), format!("round {round}"));
    }
    let mut kept: Vec<String> = std::fs::read_dir(s.0.join("Thistledown/Nav/Deleted"))
        .expect("Deleted")
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    kept.sort();
    assert_eq!(
        kept,
        [
            "farm.2026-12-06_153012 (2).nav",
            "farm.2026-12-06_153012 (3).nav",
            "farm.2026-12-06_153012.nav"
        ]
    );
    assert!(named::move_to_deleted(&f, &stamp).is_err(), "nothing there");
}

#[test]
fn a_profile_holds_the_settings_and_lists_but_nothing_of_the_character_own() {
    let s = Scratch::new("snapshot");
    character(&s.0, 55, "Drudge");
    write(
        &files(&s.0).character_path(),
        "format = 1\n[auto_heal]\nhealth_below = 55\n[metas]\nchosen = \"x.af\"\non = true\n[files]\nprofile = \"Old\"\n[kept.automation]\non = [\"vitals\"]\n",
    );
    let doc = files(&s.0).load();
    let t = named::snapshot(&doc);
    assert!(!t.contains_key("kept"));
    assert!(!t.contains_key("lists"));
    assert!(!t.contains_key("files"));
    assert_eq!(
        t["metas"].get("on"),
        None,
        "whether the meta is on is the character's"
    );
    assert_eq!(t["metas"]["chosen"].as_str(), Some("x.af"));
    let monster = t["auto_combat"]["monster"].as_array().expect("rules");
    assert_eq!(monster.len(), 2, "the monster list is written in");
}

/// RynthAi's `metamanager.json` is the character's: a countdown goes on, and one a profile was
/// saved with does not run out again.
#[test]
fn a_profile_loaded_leaves_the_meta_managers_rules_and_countdowns() {
    let s = Scratch::new("manager");
    let rules = |ends: u32| {
        format!("[meta_schedule]\nenabled = true\n[[meta_schedule.rules]]\nmeta = \"Quest\"\ntrigger = \"countdown\"\ncountdown_ends_unix_ms = {ends}\n")
    };
    write(
        &files(&s.0).character_path(),
        &format!("format = 1\n[auto_heal]\nhealth_below = 55\n{}", rules(7)),
    );
    write(
        &s.0.join("Thistledown/Character/Profiles/Swamp.toml"),
        &format!("format = 1\n[auto_heal]\nhealth_below = 70\n{}", rules(3)),
    );
    let mut n = login(&s.0);
    act(&mut n, Kind::Profile, Act::Choose("Swamp".into()));
    let back = files(&s.0).load();
    let kept = back.section("meta_schedule");
    let ends = kept["rules"][0]["countdown_ends_unix_ms"].as_integer();
    assert_eq!(ends, Some(7));
    assert!(!named::snapshot(&back).contains_key("meta_schedule"));
}

/// Settings under no profile have no file of their own to be saved to.
#[test]
fn a_profile_chosen_over_settings_under_no_profile_keeps_a_copy_of_them() {
    let s = Scratch::new("under-none");
    character(&s.0, 55, "Drudge");
    write(
        &s.0.join("Thistledown/Character/Profiles/Swamp.toml"),
        "format = 1\n[auto_heal]\nhealth_below = 70\n",
    );
    let mut n = login(&s.0);
    let d = act(&mut n, Kind::Profile, Act::Choose("Swamp".into()));
    assert!(d.line.contains("Deleted/Mira."), "{}", d.line);
    let copy = std::fs::read_dir(s.0.join("Thistledown/Character/Profiles/Deleted"))
        .expect("Deleted")
        .filter_map(Result::ok)
        .map(|e| read(&e.path()))
        .collect::<String>();
    assert!(
        copy.contains("health_below = 55") && copy.contains("Drudge"),
        "{copy}"
    );
}

#[test]
fn save_as_names_a_profile_written_format_one_and_the_character_keeps_its_name() {
    let s = Scratch::new("saveas");
    character(&s.0, 55, "Drudge");
    let mut n = login(&s.0);
    let d = act(&mut n, Kind::Profile, save_as("Swamp"));
    assert!(d.line.contains("Swamp"), "{}", d.line);
    let text = read(&s.0.join("Thistledown/Character/Profiles/Swamp.toml"));
    assert!(text.starts_with("format = 1\n"), "{text}");
    assert!(text.contains("health_below = 55"), "{text}");
    assert!(text.contains("Drudge"), "{text}");
    let back = files(&s.0).load();
    assert_eq!(named::in_use(&back, "profile").as_deref(), Some("Swamp"));
    assert_eq!(
        back.list_name("monsters"),
        "Swamp",
        "its own lists from now"
    );
    assert_eq!(monsters(&back), ["Drudge", ""]);
    assert_eq!(
        n.named_list(Kind::Profile),
        Some((vec!["Swamp".to_owned()], Some("Swamp".to_owned())))
    );
}

#[test]
fn loading_a_profile_puts_its_settings_in_saves_the_one_left_and_survives_a_relog() {
    let s = Scratch::new("switch");
    character(&s.0, 55, "Drudge");
    write(
        &s.0.join("Thistledown/Character/Profiles/Swamp.toml"),
        "format = 1\n[auto_heal]\nhealth_below = 80\n[[auto_combat.monster]]\nname = \"Mosswart\"\npriority = 5\n",
    );
    let mut n = login(&s.0);
    act(&mut n, Kind::Profile, save_as("Town"));
    // A change after Save As lives in the character's file; leaving the profile saves it.
    set_heal(&s.0, 60);
    let mut n = login(&s.0);
    let d = act(&mut n, Kind::Profile, Act::Choose("Swamp".into()));
    assert!(d.reload, "the engine reads the settings again");
    assert!(d.line.contains("Town was saved first"), "{}", d.line);
    assert!(
        read(&s.0.join("Thistledown/Character/Profiles/Town.toml")).contains("health_below = 60")
    );
    // The character's file is the profile's now, its switches kept, and a relog reads it so.
    let again = login(&s.0);
    assert_eq!(heal_line(&again), Some(80));
    assert_eq!(monsters(&again.doc), ["Mosswart"]);
    assert_eq!(
        named::in_use(&again.doc, "profile").as_deref(),
        Some("Swamp")
    );
    assert!(
        read(&files(&s.0).character_path()).contains("[kept.automation]"),
        "the character's own state stays"
    );
    assert_eq!(
        files(&s.0).load().list_name("monsters"),
        "Swamp",
        "in the list named after the profile"
    );
    assert!(read(&files(&s.0).list_path("monsters", "Town")).contains("Drudge"));
    assert!(n
        .named(Kind::Profile, Act::Choose("Swamp".into()), None)
        .is_err_and(|e| e.contains("in use")));
}

#[test]
fn save_as_over_another_profile_asks_first_and_keeps_its_old_copy() {
    let s = Scratch::new("replace");
    character(&s.0, 55, "Drudge");
    write(
        &s.0.join("Thistledown/Character/Profiles/Swamp.toml"),
        "format = 1\n[auto_heal]\nhealth_below = 80\n",
    );
    let mut n = login(&s.0);
    let asked = n.named(Kind::Profile, save_as("Swamp"), None);
    assert!(asked.is_err_and(|e| e.contains("Replace")));
    assert!(
        read(&s.0.join("Thistledown/Character/Profiles/Swamp.toml")).contains("80"),
        "untouched"
    );
    act(
        &mut n,
        Kind::Profile,
        Act::SaveAs {
            name: "Swamp".into(),
            replace: true,
        },
    );
    assert!(read(&s.0.join("Thistledown/Character/Profiles/Swamp.toml")).contains("55"));
    assert!(
        read(&s.0.join("Thistledown/Character/Profiles/Deleted/Swamp.2026-12-06_153012.toml"))
            .contains("80")
    );
}

#[test]
fn a_profile_from_a_newer_pyreal_is_never_written_over_or_loaded() {
    let s = Scratch::new("newer");
    character(&s.0, 55, "Drudge");
    let newer = "format = 9\n[auto_heal]\nhealth_below = 99\n";
    write(
        &s.0.join("Thistledown/Character/Profiles/Future.toml"),
        newer,
    );
    let mut n = login(&s.0);
    let e = n
        .named(Kind::Profile, Act::Choose("Future".into()), None)
        .expect_err("refused");
    assert!(e.contains("newer version of Pyreal"), "{e}");
    let e = n
        .named(
            Kind::Profile,
            Act::SaveAs {
                name: "Future".into(),
                replace: true,
            },
            None,
        )
        .expect_err("refused");
    assert!(e.contains("cannot be overwritten"), "{e}");
    assert_eq!(
        read(&s.0.join("Thistledown/Character/Profiles/Future.toml")),
        newer
    );
    assert_eq!(heal_line(&login(&s.0)), Some(55), "nothing changed");
}

#[test]
fn new_makes_a_fresh_profile_without_monster_rules_or_items_and_uses_it() {
    let s = Scratch::new("new");
    character(&s.0, 55, "Drudge");
    let mut n = login(&s.0);
    let d = act(&mut n, Kind::Profile, Act::New("Fresh".into()));
    assert!(d.reload);
    let text = read(&s.0.join("Thistledown/Character/Profiles/Fresh.toml"));
    assert!(!text.contains("Drudge"), "{text}");
    assert!(
        text.contains("health_below = 55"),
        "every other setting as it is: {text}"
    );
    let back = files(&s.0).load();
    assert_eq!(named::in_use(&back, "profile").as_deref(), Some("Fresh"));
    assert_eq!(
        monsters(&back),
        [""],
        "the rule for any other monster stays"
    );
    assert!(n
        .named(Kind::Profile, Act::New("Fresh".into()), None)
        .is_err_and(|e| e.contains("there already")));
}

#[test]
fn rename_and_move_to_deleted_keep_the_settings_and_never_delete_a_file() {
    let s = Scratch::new("rename");
    character(&s.0, 55, "Drudge");
    let mut n = login(&s.0);
    act(&mut n, Kind::Profile, save_as("Swamp"));
    act(&mut n, Kind::Profile, Act::Rename("Marsh".into()));
    assert!(!s
        .0
        .join("Thistledown/Character/Profiles/Swamp.toml")
        .exists());
    assert!(s
        .0
        .join("Thistledown/Character/Profiles/Marsh.toml")
        .exists());
    assert_eq!(
        named::in_use(&files(&s.0).load(), "profile").as_deref(),
        Some("Marsh")
    );
    act(&mut n, Kind::Profile, Act::Delete);
    assert!(!s
        .0
        .join("Thistledown/Character/Profiles/Marsh.toml")
        .exists());
    assert!(s
        .0
        .join("Thistledown/Character/Profiles/Deleted/Marsh.2026-12-06_153012.toml")
        .exists());
    let back = login(&s.0);
    assert_eq!(named::in_use(&back.doc, "profile"), None);
    assert_eq!(heal_line(&back), Some(55), "the settings stay");
    assert_eq!(back.named_list(Kind::Profile), Some((Vec::new(), None)));
    assert!(n
        .named(Kind::Profile, Act::Delete, None)
        .is_err_and(|e| e.contains("No profile")));
}

#[test]
fn a_rename_of_case_alone_keeps_the_file() {
    let s = Scratch::new("case");
    let from = s.0.join("Thistledown/Character/Profiles/swamp.toml");
    write(&from, "format = 1\n");
    named::rename_file(
        &from,
        &s.0.join("Thistledown/Character/Profiles/Swamp.toml"),
    )
    .expect("renamed");
    let names = named::list(&s.0.join("Thistledown/Character/Profiles"), &["toml"], true);
    assert_eq!(names, ["Swamp"]);
    assert_eq!(
        read(&s.0.join("Thistledown/Character/Profiles/Swamp.toml")),
        "format = 1\n"
    );
}

#[test]
fn reload_reads_the_profile_again_and_puts_back_changes_since_it_was_saved() {
    let s = Scratch::new("reload");
    character(&s.0, 55, "Drudge");
    let mut n = login(&s.0);
    act(&mut n, Kind::Profile, save_as("Swamp"));
    set_heal(&s.0, 20);
    let mut n = login(&s.0);
    assert_eq!(heal_line(&n), Some(20));
    let d = act(&mut n, Kind::Profile, Act::Reload);
    assert!(d.reload);
    assert_eq!(heal_line(&login(&s.0)), Some(55));
}

#[test]
fn a_layout_saved_comes_back_as_it_went_and_the_character_keeps_its_name() {
    let s = Scratch::new("layout");
    character(&s.0, 55, "Drudge");
    let mut n = login(&s.0);
    let mut now = LayoutDoc::default();
    now.hud.insert("minimap".into(), [-40.0, 12.5, 1.25]);
    now.panel.insert("left".into(), "files".into());
    now.panel.insert("at".into(), "412,-3".into());
    n.named(Kind::Layout, save_as("Hunting"), Some(&now))
        .expect("saved");
    let text = read(&s.0.join("Thistledown/Layout/Hunting.toml"));
    assert!(text.starts_with("format = 1\n"), "{text}");
    let mut n = login(&s.0);
    assert_eq!(
        n.named_list(Kind::Layout),
        Some((vec!["Hunting".to_owned()], Some("Hunting".to_owned())))
    );
    let d = act(&mut n, Kind::Layout, Act::Choose("Hunting".into()));
    assert_eq!(d.layout, Some(now.clone()));
    assert!(!d.reload, "a layout leaves the settings alone");
    assert!(n
        .named(Kind::Layout, Act::Save, None)
        .is_err_and(|e| e.contains("isn't to hand")));
    act(&mut n, Kind::Layout, Act::Delete);
    assert!(s
        .0
        .join("Thistledown/Layout/Deleted/Hunting.2026-12-06_153012.toml")
        .exists());
    assert_eq!(named::in_use(&login(&s.0).doc, "layout"), None);
}

#[test]
fn a_route_copied_renamed_and_moved_to_deleted_follows_the_route_in_use() {
    let s = Scratch::new("route");
    character(&s.0, 55, "Drudge");
    write(&s.0.join("Thistledown/Nav/farm.nav"), NAV);
    let mut n = login(&s.0);
    let mut w = n.where_to_hunt.clone();
    w.route = Some("farm.nav".into());
    n.set_where_to_hunt(w);
    act(&mut n, Kind::Nav, save_as("farm copy"));
    assert_eq!(read(&s.0.join("Thistledown/Nav/farm copy.nav")), NAV);
    assert_eq!(n.where_to_hunt.route.as_deref(), Some("farm copy.nav"));
    act(&mut n, Kind::Nav, Act::Rename("East".into()));
    assert!(!s.0.join("Thistledown/Nav/farm copy.nav").exists());
    assert_eq!(n.where_to_hunt.route.as_deref(), Some("East.nav"));
    assert_eq!(
        login(&s.0).where_to_hunt.route.as_deref(),
        Some("East.nav"),
        "kept in the character's file"
    );
    act(&mut n, Kind::Nav, Act::Delete);
    assert_eq!(n.where_to_hunt.route, None);
    assert!(s
        .0
        .join("Thistledown/Nav/Deleted/East.2026-12-06_153012.nav")
        .exists());
    assert!(
        s.0.join("Thistledown/Nav/farm.nav").exists(),
        "the other routes stay"
    );
    assert!(n
        .named(Kind::Nav, Act::Save, None)
        .is_err_and(|e| e.contains("recorded")));
}

#[test]
fn a_loot_profile_copied_and_moved_to_deleted_follows_the_profile_in_use() {
    let s = Scratch::new("loot");
    write(&s.0.join("Thistledown/Loot/Rares.utl"), "UTL\n1\n0\n");
    write(
        &files(&s.0).character_path(),
        "format = 1\n[auto_loot]\nprofile = \"Rares.utl\"\n",
    );
    let mut n = login(&s.0);
    act(&mut n, Kind::Loot, save_as("Rares two"));
    assert!(s.0.join("Thistledown/Loot/Rares two.utl").exists());
    assert_eq!(n.loot_profile().as_deref(), Some("Rares two.utl"));
    act(&mut n, Kind::Loot, Act::Delete);
    assert_eq!(n.loot_profile(), None);
    assert_eq!(login(&s.0).loot_profile(), None);
    assert!(s.0.join("Thistledown/Loot/Rares.utl").exists());
}

#[test]
fn what_pyreal_cannot_do_for_a_row_says_why_and_changes_nothing() {
    let s = Scratch::new("cannot");
    character(&s.0, 55, "Drudge");
    let before = read(&files(&s.0).character_path());
    let mut n = login(&s.0);
    for (kind, a) in [
        (Kind::Loot, Act::Save),
        (Kind::Loot, Act::New("x".into())),
        (Kind::Meta, Act::Save),
        (Kind::Meta, Act::New("x".into())),
        (Kind::Nav, Act::New("x".into())),
        (Kind::Buffs, Act::Rename("x".into())),
        (Kind::Nav, Act::Rename("x".into())),
    ] {
        let e = n.named(kind, a.clone(), None).expect_err("refused");
        assert!(!e.is_empty(), "{kind:?} {a:?}");
    }
    assert_eq!(read(&files(&s.0).character_path()), before);
    assert!(
        n.named(Kind::Buffs, Act::Reload, None)
            .expect("reload")
            .reload
    );
}

#[test]
fn with_no_settings_folder_nothing_is_offered() {
    let clock: Arc<dyn Clock> = Arc::new(FakeClock::new(WallTime {
        unix_ms: WHEN,
        utc_offset_secs: 0,
    }));
    let mut n = Native::with(clock, Log::in_memory(), "Mira", None);
    assert_eq!(n.named_list(Kind::Profile), None);
    assert_eq!(n.named_folder(Kind::Layout), None);
    assert!(n.named(Kind::Profile, Act::Save, None).is_err());
}

/// A settings file cut in the middle, as a crash or a hand edit leaves one.
const DAMAGED: &str = "format = 1\n[auto_heal]\nhealth_below = 33\n[[monster\n";

#[test]
fn a_damaged_character_file_or_list_is_never_written_over_by_a_profile() {
    let s = Scratch::new("damaged");
    let f = files(&s.0);
    character(&s.0, 55, "Drudge");
    let swamp = f.profiles_dir().join("Swamp.toml");
    write(&swamp, "format = 1\n[auto_heal]\nhealth_below = 80\n");
    write(&f.character_path(), DAMAGED);
    let mut n = login(&s.0);
    let e = n
        .named(Kind::Profile, Act::Choose("Swamp".into()), None)
        .expect_err("refused");
    assert!(e.contains("Mira.toml"), "{e}");
    assert_eq!(read(&f.character_path()), DAMAGED);
    assert!(n.named(Kind::Profile, save_as("Other"), None).is_err());
    assert!(!f.profiles_dir().join("Other.toml").exists());

    // The list the profile goes into.
    character(&s.0, 55, "Drudge");
    let list = f.list_path("monsters", "Swamp");
    write(&list, DAMAGED);
    let mut n = login(&s.0);
    let e = n
        .named(Kind::Profile, Act::Choose("Swamp".into()), None)
        .expect_err("refused");
    assert!(e.contains("Swamp.toml"), "{e}");
    assert_eq!(read(&list), DAMAGED);
    assert_eq!(heal_line(&login(&s.0)), Some(55), "nothing changed");
}

#[test]
fn a_profile_keeps_its_monster_rules_when_the_list_of_the_character_is_damaged() {
    let s = Scratch::new("damagedlist");
    let f = files(&s.0);
    character(&s.0, 55, "Drudge");
    write(
        &f.profiles_dir().join("Swamp.toml"),
        "format = 1\n[auto_heal]\nhealth_below = 80\n",
    );
    let mut n = login(&s.0);
    act(&mut n, Kind::Profile, save_as("Town"));
    let town = f.profiles_dir().join("Town.toml");
    let kept = read(&town);
    assert!(kept.contains("Drudge"));
    write(&f.list_path("monsters", "Town"), DAMAGED);
    let mut n = login(&s.0);
    for a in [Act::Save, Act::Choose("Swamp".into())] {
        assert!(n.named(Kind::Profile, a.clone(), None).is_err(), "{a:?}");
        assert_eq!(read(&town), kept, "{a:?}");
    }
    // Read again, the profile has nothing to lose, but the damaged list stays as it is.
    assert!(n.named(Kind::Profile, Act::Reload, None).is_err());
    assert_eq!(read(&f.list_path("monsters", "Town")), DAMAGED);
}

#[test]
fn a_damaged_profile_is_not_saved_over_and_a_replace_keeps_its_copy() {
    let s = Scratch::new("damagedprofile");
    let f = files(&s.0);
    character(&s.0, 55, "Drudge");
    let mut n = login(&s.0);
    act(&mut n, Kind::Profile, save_as("Town"));
    let town = f.profiles_dir().join("Town.toml");
    write(&town, DAMAGED);
    assert!(n.named(Kind::Profile, Act::Save, None).is_err());
    assert_eq!(read(&town), DAMAGED);
    act(&mut n, Kind::Profile, save_as("Other"));
    act(
        &mut n,
        Kind::Profile,
        Act::SaveAs {
            name: "Town".into(),
            replace: true,
        },
    );
    assert!(read(&town).contains("Drudge"));
    assert_eq!(
        read(&f.profiles_dir().join("Deleted/Town.2026-12-06_153012.toml")),
        DAMAGED
    );
}

#[test]
fn a_file_of_a_newer_format_is_not_renamed_and_a_rename_that_cannot_be_kept_changes_nothing() {
    let s = Scratch::new("renamenewer");
    let f = files(&s.0);
    character(&s.0, 55, "Drudge");
    let mut n = login(&s.0);
    act(&mut n, Kind::Profile, save_as("Swamp"));
    n.named(
        Kind::Layout,
        save_as("Hunting"),
        Some(&LayoutDoc::default()),
    )
    .expect("saved");
    let profile = f.profiles_dir().join("Swamp.toml");
    let layout = f.layouts_dir().join("Hunting.toml");
    let newer = "format = 9\n";
    write(&profile, newer);
    write(&layout, newer);
    for kind in [Kind::Profile, Kind::Layout] {
        let e = n
            .named(kind, Act::Rename("Marsh".into()), None)
            .expect_err("refused");
        assert!(e.contains("newer version of Pyreal"), "{e}");
    }
    assert_eq!(read(&profile), newer);
    assert_eq!(read(&layout), newer);
    // The character's file is a newer Pyreal's by now, so it can't take the new name.
    write(&profile, "format = 1\n");
    write(&layout, "format = 1\n");
    write(&f.character_path(), newer);
    for kind in [Kind::Profile, Kind::Layout] {
        assert!(n.named(kind, Act::Rename("Marsh".into()), None).is_err());
        assert!(n.named(kind, Act::Delete, None).is_err());
    }
    assert!(profile.exists() && layout.exists());
    assert_eq!(read(&f.character_path()), newer);
}

#[test]
fn a_file_copied_in_by_hand_loads_whatever_its_name() {
    let s = Scratch::new("handnames");
    let f = files(&s.0);
    character(&s.0, 55, "Drudge");
    write(
        &f.profiles_dir().join("Main.v2 (old).toml"),
        "format = 1\n[auto_heal]\nhealth_below = 80\n",
    );
    write(&f.layouts_dir().join("Wide 3.5.toml"), "format = 1\n");
    write(
        &f.loot_dir().join("Main.v2 (old).utl"),
        "UTL\n1\n1\nKeep\n\n0;1;1003\n5\n100\n",
    );
    let mut n = login(&s.0);
    act(&mut n, Kind::Profile, Act::Choose("Main.v2 (old)".into()));
    act(&mut n, Kind::Layout, Act::Choose("Wide 3.5".into()));
    let mut n = login(&s.0);
    assert_eq!(heal_line(&n), Some(80));
    n.point_loot_at(Some("Main.v2 (old).utl")).expect("chosen");
    assert_eq!(n.looting.profile_name(), Some("Main.v2 (old).utl"));
    act(&mut n, Kind::Loot, Act::Reload);
    assert_eq!(n.looting.profile_name(), Some("Main.v2 (old).utl"));
    assert_eq!(
        login(&s.0).looting.profile_name(),
        Some("Main.v2 (old).utl")
    );
}

#[test]
fn a_loot_profile_in_latin_1_still_loots_after_it_is_read_again_or_renamed() {
    let s = Scratch::new("latinloot");
    let path = files(&s.0).loot_dir().join("Old.utl");
    write(&path, "");
    std::fs::write(
        &path,
        b"UTL\r\n1\r\n1\r\nCaf\xE9\r\n\r\n0;1;1003\r\n5\r\n100\r\n",
    )
    .expect("written");
    write(
        &files(&s.0).character_path(),
        "format = 1\n[auto_loot]\nprofile = \"Old.utl\"\n",
    );
    let mut n = login(&s.0);
    assert_eq!(n.looting.profile_name(), Some("Old.utl"));
    act(&mut n, Kind::Loot, Act::Reload);
    assert_eq!(n.looting.profile_name(), Some("Old.utl"));
    act(&mut n, Kind::Loot, Act::Rename("Older".into()));
    assert_eq!(n.looting.profile_name(), Some("Older.utl"));
}

/// A disk whose names differ by case, as on Linux, holding what a test writes.
mod cased {
    use pyreal_client_runtime::platform::files::{install, FileHost, DISK};
    use std::cell::RefCell;
    use std::collections::BTreeMap;
    use std::io;
    use std::path::{Path, PathBuf};

    thread_local! {
        static KEPT: RefCell<BTreeMap<PathBuf, Vec<u8>>> = const { RefCell::new(BTreeMap::new()) };
    }

    /// Whether writing `p` fails: a file named Full.
    fn full(p: &Path) -> bool {
        p.file_stem().is_some_and(|s| s == "FULL")
    }

    pub fn get(p: &Path) -> Option<Vec<u8>> {
        KEPT.with_borrow(|k| k.get(p).cloned())
    }

    /// Runs `f` with these files alone.
    pub fn with(files: &[(&Path, &[u8])], f: impl FnOnce()) {
        KEPT.with_borrow_mut(|k| {
            *k = files
                .iter()
                .map(|(p, b)| (p.to_path_buf(), b.to_vec()))
                .collect();
        });
        install(FileHost {
            read: |p| get(p).ok_or_else(|| io::ErrorKind::NotFound.into()),
            write: |p, b| {
                if full(p) {
                    return Err(io::ErrorKind::StorageFull.into());
                }
                KEPT.with_borrow_mut(|k| k.insert(p.to_owned(), b.to_vec()));
                Ok(())
            },
            list: |_| Ok(KEPT.with_borrow(|k| k.keys().cloned().collect())),
            exists: |p| get(p).is_some(),
            is_file: |p| get(p).is_some(),
            remove_file: |p| {
                KEPT.with_borrow_mut(|k| k.remove(p))
                    .map(|_| ())
                    .ok_or_else(|| io::ErrorKind::NotFound.into())
            },
            make_dirs: |_| Ok(()),
            ..DISK
        });
        f();
        install(DISK);
    }
}

#[test]
fn a_rename_of_case_alone_never_replaces_another_file_or_loses_this_one() {
    let (a, b, full) = (
        Path::new("/x/swamp.nav"),
        Path::new("/x/Swamp.nav"),
        Path::new("/x/FULL.nav"),
    );
    cased::with(&[(a, b"mine"), (b, b"another")], || {
        assert!(named::rename_file(a, b).is_err_and(|e| e.contains("there already")));
        assert_eq!(cased::get(a).as_deref(), Some(b"mine".as_slice()));
        assert_eq!(cased::get(b).as_deref(), Some(b"another".as_slice()));
    });
    let small = Path::new("/x/full.nav");
    cased::with(&[(small, b"mine")], || {
        assert!(named::rename_file(small, full).is_err());
        assert_eq!(cased::get(small).as_deref(), Some(b"mine".as_slice()));
    });
}

#[test]
fn a_metas_loot_load_is_read_on_the_next_frame_not_in_the_metas_turn() {
    let s = Scratch::new("loot-later");
    write(&s.0.join("Thistledown/Loot/Rares.utl"), "UTL\n1\n0\n");
    write(&s.0.join("Thistledown/Loot/Hunt.utl"), "UTL\n1\n0\n");
    write(
        &files(&s.0).character_path(),
        "format = 1\n[auto_loot]\nprofile = \"Rares.utl\"\n",
    );
    let mut n = login(&s.0);
    assert_eq!(
        n.loot_load("hunt"),
        Ok("Auto-Loot loots by Hunt.utl.".into())
    );
    // The meta's turn only names it.
    assert_eq!(n.loot_profile().as_deref(), Some("Rares.utl"));
    n.load_loot_later();
    assert_eq!(n.loot_profile().as_deref(), Some("Hunt.utl"));
    // Nothing waits after it.
    n.load_loot_later();
    assert_eq!(n.loot_profile().as_deref(), Some("Hunt.utl"));
    assert!(n.loot_load("nowhere").is_err());
}
