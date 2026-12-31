//! The Profile file menu's Import: another tool's settings profile made into a new one and loaded.

use super::*;
use crate::automation::files::named::Kind;
use crate::automation::files::usd;
use pyreal_automation::Phase;
use pyreal_client_model::Weenie;
use pyreal_plugin_api::BotFeature;

const ME: u32 = 0x5000_0001;
const WAND: ObjectId = ObjectId(1001);

fn fixture(name: &str) -> String {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/files")
        .join(name);
    std::fs::read_to_string(p).expect("fixture")
}

fn bare() -> PluginHost {
    PluginHost::new(
        HostConfig::new("dereth-test", Vec::new().into_iter().collect()),
        Box::new(LuauEngine),
        Box::new(StaticSource::default()),
        Box::new(MemoryStorage::default()),
    )
}

/// A character in the world with a wand in its pack, and its settings folder.
struct Rig {
    h: Harness,
    dir: std::path::PathBuf,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Rig {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("pyreal-import-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a folder");
        let mut h = Harness::new(Vec::new());
        let host = std::mem::replace(&mut h.host, bare());
        h.host = host.with_automation_dir(dir.clone());
        h.host.set_world_policy(
            crate::policy_doc::parse("policy_version = 1\n[automation]\ndefault = \"allow\"\n")
                .expect("a policy"),
        );
        h.world.player = Some(ObjectId(ME));
        let mut w = Weenie::new(WAND);
        w.pwd.name = "Fire Wand".into();
        w.pwd.container_id = Some(ObjectId(ME));
        w.valid = true;
        h.world.tables.weenies.insert(WAND, w);
        h.view.player = Some(ME);
        h.view.name = Some("Alba".into());
        h.view.health = (50, 100);
        h.frame();
        Self { h, dir }
    }

    /// What the menu's Import comes to: `file` picked with `text`, and what is told.
    fn import(&mut self, file: &str, text: &str) -> Vec<String> {
        let from = self.h.printed.len();
        self.h.host.import_profile(file.into(), Ok(text.to_owned()));
        self.h.frame();
        self.h.printed_text().split_off(from)
    }

    fn native(&self) -> &crate::automation::Native {
        self.h.host.automation().expect("automation")
    }

    fn files(&self) -> crate::automation::files::layout::Files {
        self.native().files().cloned().expect("files")
    }

    fn profiles(&self) -> (Vec<String>, Option<String>) {
        self.native()
            .named_list(Kind::Profile)
            .expect("the profiles")
    }

    fn setting(&self, section: &str, key: &str) -> Option<toml::Value> {
        self.native().doc().section(section).get(key).cloned()
    }

    fn set(&mut self, section: &str, key: &str, v: toml::Value) {
        let f = self.files();
        let mut doc = f.load();
        let mut t = doc.section(section);
        t.insert(key.into(), v);
        doc.set_section(section, t);
        doc.save(&f).expect("saved");
        self.h.host.reload_automation();
        self.h.frame();
    }
}

fn has(lines: &[String], what: &str) -> bool {
    lines.iter().any(|l| l.contains(what))
}

#[test]
fn a_whole_rynthai_profile_becomes_a_new_profile_in_use_and_starts_nothing() {
    let mut r = Rig::new("rynth");
    let said = r.import("Mira.json", &fixture("rynthai-full.json"));
    assert!(
        has(&said, "Imported Mira.json as Mira with") && has(&said, "The new profile is active."),
        "{said:?}"
    );
    assert_eq!(r.profiles(), (vec!["Mira".to_owned()], Some("Mira".into())));
    assert_eq!(r.setting("auto_heal", "health_below"), Some(65.into()));
    assert_eq!(r.setting("hunt", "on_login"), Some(true.into()));
    // An item the file only numbers is one of the pack's.
    let rules = r.setting("auto_combat", "monster").expect("rules");
    assert!(
        rules.as_array().is_some_and(|a| a
            .iter()
            .any(|m| m.get("weapon").and_then(toml::Value::as_str) == Some("Fire Wand"))),
        "{rules}"
    );
    // What it had on is on, and waits for the player.
    let features = r.native().status().features;
    for f in [
        BotFeature::Combat,
        BotFeature::Loot,
        BotFeature::SelfBuff,
        BotFeature::CombatRoute,
        BotFeature::CombatUnattended,
    ] {
        assert!(
            features.iter().any(|s| s.feature == f && s.on),
            "{f:?} is off"
        );
    }
    for _ in 0..100 {
        r.h.frame();
    }
    assert!(
        matches!(r.native().status().phase, Phase::Paused { .. }),
        "{:?}",
        r.native().status().phase
    );
    assert!(has(&said, "The macro is stopped"), "{said:?}");
    // What has no place here is named, with the files it had loaded.
    for what in ["UseNativeAttack", "Holtburg Loop.nav", "Keepers.utl"] {
        assert!(has(&said, what), "{what} in {said:?}");
    }
    assert!(!has(&said, "Someone Else"));
    let marks = r.h.host.take_imported_display();
    assert!(marks.contains(&("NavRingThickness", 3.0)), "{marks:?}");
    assert!(r.h.host.take_imported_display().is_empty());
}

#[test]
fn a_vtank_profile_comes_in_over_the_characters_settings_and_reads_back() {
    let mut r = Rig::new("usd");
    r.set("auto_heal", "restam_to", 91.into());
    r.set(
        "auto_combat",
        "monster",
        toml::Value::Array(vec![
            toml::toml! { name = "Drudge Skulker" priority = 9 }.into(),
            toml::toml! { name = "Banderling" priority = 2 }.into(),
        ]),
    );
    let text = fixture("mira-hunting.usd");
    let said = r.import("Mira Hunting.usd", &text);
    assert!(has(&said, "as Mira Hunting with"), "{said:?}");
    assert_eq!(r.profiles().1.as_deref(), Some("Mira Hunting"));
    assert_eq!(r.setting("auto_heal", "health_below"), Some(55.into()));
    assert_eq!(
        r.setting("auto_heal", "restam_to"),
        Some(91.into()),
        "what the file says nothing of stays"
    );
    // A rule of the same name is the file's now, and the others stay.
    let rules = r.setting("auto_combat", "monster").expect("rules");
    let prio = |name: &str| -> Vec<i64> {
        rules
            .as_array()
            .into_iter()
            .flatten()
            .filter(|m| m["name"].as_str() == Some(name))
            .filter_map(|m| m["priority"].as_integer())
            .collect()
    };
    assert_eq!(prio("Banderling"), [2]);
    assert_eq!(prio("Drudge Skulker").len(), 1);
    assert_ne!(prio("Drudge Skulker"), [9]);
    // The same file written back out comes in the same, under the next name.
    let before = r.setting("auto_combat", "monster");
    let again = usd::write(&usd::read(&text).expect("reads"));
    let said = r.import("Mira Hunting.usd", &again);
    assert!(has(&said, "as Mira Hunting 2 with"), "{said:?}");
    assert_eq!(r.setting("auto_combat", "monster"), before);
    assert_eq!(r.profiles().0.len(), 2);
}

#[test]
fn a_profile_that_is_neither_kind_or_is_broken_changes_nothing_and_says_so() {
    let mut r = Rig::new("broken");
    r.set("auto_heal", "health_below", 42.into());
    let path = r.files().character_path();
    let was = std::fs::read_to_string(&path).expect("the file");
    let whole = fixture("mira-hunting.usd");
    let deep = format!("{}1{}", "[".repeat(200_000), "]".repeat(200_000));
    for (file, text) in [
        ("Mira.usd", &whole[..whole.len() / 2]),
        ("Mira.usd", "not a profile"),
        ("Mira.json", "{\"EnableCombat\": tr"),
        ("Mira.json", "[1, 2, 3]"),
        ("Mira.json", ""),
        ("Mira.json", deep.as_str()),
        ("Mira.json", &fixture("ub-mob-seed.json")),
        ("Keepers.utl", "UTL\n1\n0\n"),
        ("Mira", "{}"),
        ("..\\..\\Mira.exe", "{}"),
    ] {
        let said = r.import(file, text);
        assert!(has(&said, "No settings were changed."), "{file}: {said:?}");
        assert_eq!(r.profiles(), (Vec::new(), None), "{file}");
        assert_eq!(r.setting("auto_heal", "health_below"), Some(42.into()));
        assert_eq!(std::fs::read_to_string(&path).expect("the file"), was);
    }
    // A file the picker could not read says why.
    let from = r.h.printed.len();
    r.h.host
        .import_profile("Mira.json".into(), Err("That file is too large.".into()));
    r.h.frame();
    let said = r.h.printed_text().split_off(from);
    assert!(has(&said, "That file is too large."), "{said:?}");
}

/// A name that climbs out of the profiles folder is only a name.
#[test]
fn an_imported_files_name_never_leaves_the_profiles_folder() {
    let mut r = Rig::new("name");
    for file in ["../../../up.json", "..json", "CON.json", "a:b*c?.json"] {
        r.import(file, r#"{"HealAt": 50}"#);
    }
    let dir = crate::automation::files::named::profiles_dir(&r.files());
    let (names, _) = r.profiles();
    assert_eq!(names.len(), 4, "{names:?}");
    for n in names {
        assert!(dir.join(format!("{n}.toml")).is_file(), "{n}");
    }
}

/// The route the file had loaded is chosen when the Nav folder has it.
#[test]
fn a_file_the_profile_had_loaded_is_chosen_when_it_is_in_its_folder() {
    let mut r = Rig::new("loaded");
    let routes = r.files().routes_dir();
    std::fs::create_dir_all(&routes).expect("folder");
    std::fs::write(routes.join("holtburg loop.nav"), "uTank2 NAV 1.2\n1\n0\n").expect("a route");
    let said = r.import("Mira.json", &fixture("rynthai-full.json"));
    assert_eq!(r.setting("hunt", "route"), Some("holtburg loop.nav".into()));
    assert!(!has(&said, "Holtburg Loop.nav"), "{said:?}");
    assert!(has(&said, "Keepers.utl"));
    // With navigation off the route is still the one chosen.
    r.import(
        "Off.json",
        r#"{"EnableNavigation": false, "CurrentNavPath": "C:/Nav/Holtburg Loop.nav"}"#,
    );
    r.h.frame();
    assert_eq!(r.setting("hunt", "route"), Some("holtburg loop.nav".into()));
    let features = r.native().status().features;
    assert!(!features
        .iter()
        .any(|s| s.feature == BotFeature::CombatRoute && s.on));
}

/// A run that goes on with the file's switches is left alone; one the file adds to is held.
#[test]
fn an_import_in_a_run_never_starts_what_was_not_going() {
    let mut r = Rig::new("run");
    let on = |f| crate::automation::Ask::Switch(f, true);
    r.h.host.ask_automation(on(BotFeature::Vitals));
    r.h.host.ask_automation(on(BotFeature::Loot));
    r.h.frame();
    assert_eq!(r.native().status().phase, Phase::Running);
    let said = r.import("Same.json", r#"{"EnableLooting": true, "HealAt": 50}"#);
    r.h.frame();
    assert_eq!(r.native().status().phase, Phase::Running, "{said:?}");
    assert!(!has(&said, "The macro is stopped"), "{said:?}");
    let said = r.import("More.json", r#"{"EnableCombat": true}"#);
    r.h.frame();
    assert!(matches!(r.native().status().phase, Phase::Paused { .. }));
    assert!(has(&said, "The macro is stopped"), "{said:?}");
}

/// A chest opened with Looting off is held open while Pickup with macro off loots it, asked for
/// again each second, and let go when it is done.
#[test]
fn the_chest_being_looted_is_held_open_and_let_go_when_done() {
    use pyreal_client_contract::UiRequest;
    let chest = ObjectId(0x8000_0C01);
    let mut r = Rig::new("chest-hold");
    let mut w = Weenie::new(chest);
    w.pwd.name = "Runed Chest".into();
    w.pwd.bitfield = pyreal_rules::weenie::bitfield::STUCK;
    w.valid = true;
    r.h.world.tables.weenies.insert(chest, w);
    r.h.world.ground_object = Some(chest);
    let mut holds = Vec::new();
    for _ in 0..200 {
        r.h.frame();
        for (q, _) in r.h.requests.drain(..) {
            if let UiRequest::HoldExternalContainer { container, seconds } = q {
                assert_eq!(container, chest);
                holds.push(seconds);
            }
        }
    }
    assert!(holds.len() >= 2, "{holds:?}");
    assert_eq!(holds.pop(), Some(0.0), "let go");
    assert!(holds.iter().all(|s| *s == 5.0), "{holds:?}");
    assert!(holds.len() < 10, "once a second: {holds:?}");
}
