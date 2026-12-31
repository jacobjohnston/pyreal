//! Players' files: each reader against shared or documented files, the writers read back equal,
//! the report, the undo step, Pyreal's own layout and the move of earlier files, the export's
//! privacy, and a hostile set.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use pyreal_plugin_api::{BotFeature, BotRule, PolicyOrigin, PolicySource, Value, WorldPolicy};

use super::bundle::{Kind, Part, WorldNames};
use super::import::{self, Content, RuleChip};
use super::layout::{self, Files};
use super::{metaf, nav, rynth, seed, usd, utl};

/// A folder of its own under the system's temporary folder, removed after.
struct Scratch(PathBuf);

impl Scratch {
    fn new(tag: &str) -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let p = std::env::temp_dir().join(format!(
            "pyreal-files-{tag}-{}-{}",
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

/// Each file under `dir` with its bytes, but for the backup copies the saves keep.
fn tree(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![dir.to_owned()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_none_or(|e| e != "bak") {
                let rel = p
                    .strip_prefix(dir)
                    .unwrap_or(&p)
                    .to_string_lossy()
                    .into_owned();
                out.insert(rel, std::fs::read(&p).unwrap_or_default());
            }
        }
    }
    out
}

/// What a world and a character know, for the tests.
#[derive(Default)]
struct Names {
    creatures: Vec<&'static str>,
    families: Vec<&'static str>,
    spells: BTreeMap<i64, &'static str>,
    items: BTreeMap<i64, &'static str>,
}

impl WorldNames for Names {
    fn creature(&self, name: &str) -> Option<bool> {
        Some(self.creatures.iter().any(|c| c.eq_ignore_ascii_case(name)))
    }
    fn family(&self, name: &str) -> Option<bool> {
        Some(self.families.iter().any(|f| f.eq_ignore_ascii_case(name)))
    }
    fn family_of_spell(&self, id: i64) -> Option<String> {
        self.spells.get(&id).map(|s| (*s).to_owned())
    }
    fn families_of_category(&self, id: i64) -> Vec<String> {
        // Blood Drinker's category, and none other known.
        let found = (id == 4).then(|| "Blood Drinker".to_owned());
        found.into_iter().collect()
    }
    fn spell_of_family(&self, name: &str) -> Option<i64> {
        self.spells
            .iter()
            .find(|(_, f)| f.eq_ignore_ascii_case(name))
            .map(|(i, _)| *i)
    }
    fn item_name(&self, id: i64) -> Option<String> {
        self.items.get(&id).map(|s| (*s).to_owned())
    }
    fn item_id(&self, name: &str) -> Option<i64> {
        self.items
            .iter()
            .find(|(_, n)| n.eq_ignore_ascii_case(name))
            .map(|(i, _)| *i)
    }
}

/// The world of the tests: Dereth's usual creatures and families, Mira's items.
fn dereth() -> Names {
    Names {
        creatures: vec![
            "Drudge Skulker",
            "Mosswart Worshipper",
            "Banderling Guard",
            "Tusker Slave",
        ],
        families: vec![
            "Blood Drinker",
            "Defender",
            "Leadership Mastery Self",
            "Focus Self",
        ],
        spells: [
            (2483, "Blood Drinker"),
            (2484, "Defender"),
            (4321, "Focus Self"),
        ]
        .into_iter()
        .collect(),
        items: [(-2_147_000_123, "Iron Sword")].into_iter().collect(),
    }
}

fn fixture(name: &str) -> String {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name);
    String::from_utf8_lossy(&std::fs::read(&p).expect("fixture")).into_owned()
}

fn policy_with(rules: &[(BotFeature, BotRule)]) -> WorldPolicy {
    let mut p = WorldPolicy {
        published: true,
        ..WorldPolicy::default()
    };
    for (f, r) in rules {
        p.bots.rules.insert(f.key().to_owned(), *r);
    }
    p
}

fn origin() -> PolicyOrigin {
    PolicyOrigin::new(PolicySource::Server, None, Some(1_700_000_000))
}

fn rows_of<'a>(t: &'a toml::Table, key: &str) -> Vec<&'a toml::Table> {
    t.get(key)
        .and_then(toml::Value::as_array)
        .map(|a| a.iter().filter_map(toml::Value::as_table).collect())
        .unwrap_or_default()
}

// ---- Pyreal's own files ----

#[test]
fn names_with_paths_become_one_safe_name() {
    assert_eq!(layout::safe_name("Mira"), "Mira");
    assert_eq!(layout::safe_name("Sir O'Brien"), "Sir O'Brien");
    assert_eq!(layout::safe_name("../../etc/passwd"), "______etc_passwd");
    assert_eq!(layout::safe_name("..\\x"), "___x");
    assert_eq!(layout::safe_name(""), "_");
    assert_eq!(layout::safe_name("\u{0}\n"), "_");
    assert_eq!(layout::safe_name(&"x".repeat(500)).len(), 64);
    let f = Files::new(Path::new("/s/automation"), "../Thistle/down", "../../Mira");
    let p = f.character_path();
    assert!(p.starts_with("/s/automation"), "{}", p.display());
    assert_eq!(
        p.components().count(),
        Path::new("/s/automation").components().count() + 3,
        "the server's folder, Character and the file"
    );
    for p in [
        f.loot_dir(),
        f.routes_dir(),
        f.metas_dir(),
        f.layouts_dir(),
        f.buffs_dir(),
        f.profiles_dir(),
        f.lists_dir("monsters"),
        f.trade_dir(),
        f.vendor_dir(),
        f.list_path("heal", "../../x"),
    ] {
        assert!(p.starts_with("/s/automation"), "{}", p.display());
        assert!(
            !p.components().any(|c| c.as_os_str() == ".."),
            "{}",
            p.display()
        );
    }
    assert_eq!(
        import::kept_name("../../evil/../../x.utl", "utl"),
        "x.utl",
        "a loot profile is kept under its own name alone"
    );
}

#[test]
fn every_file_written_starts_with_format_one_and_reads_back_as_it_was() {
    let s = Scratch::new("format");
    let f = Files::new(&s.0, "Thistledown", "Mira");
    let mut doc = f.load();
    doc.set_feature_text(
        "auto-combat.toml",
        "range = 30.0\n[[monster]]\nname = \"Drudge\"\npriority = 2\n",
    )
    .expect("reads");
    doc.set_feature_text(
        "auto-buff.toml",
        "profile = \"Fight\"\nextra = [\"Focus Self\"]\n",
    )
    .expect("reads");
    let written = doc.save(&f).expect("written");
    assert!(written.len() >= 3);
    for p in &written {
        let text = std::fs::read_to_string(p).expect("text");
        assert!(text.starts_with("format = 1\n"), "{}: {text}", p.display());
    }
    assert!(s.0.join("Thistledown/Character/Mira.toml").exists());
    assert!(s
        .0
        .join("Thistledown/Character/Lists/monsters/default.toml")
        .exists());
    assert!(s.0.join("Thistledown/Buffs/default.toml").exists());
    let back = f.load();
    assert_eq!(
        back.feature_text("auto-combat.toml"),
        doc.feature_text("auto-combat.toml")
    );
    assert_eq!(
        back.feature_text("auto-buff.toml"),
        doc.feature_text("auto-buff.toml")
    );
    assert!(back.refused.is_empty());
}

#[test]
fn a_save_keeps_the_file_before_it_and_one_a_day_for_a_week() {
    let s = Scratch::new("copies");
    let f = Files::new(&s.0, "Thistledown", "Mira");
    let mut doc = f.load();
    let mut save = |range: u32, day: &str| {
        doc.today = Some(day.to_owned());
        doc.set_feature_text("auto-heal.toml", &format!("range = {range}"))
            .expect("reads");
        doc.save(&f).expect("saved");
    };
    save(0, "2026-12-01");
    for day in 1..=9 {
        save(day * 10, &format!("2026-12-{day:02}"));
        save(day * 10 + 1, &format!("2026-12-{day:02}"));
    }
    let at = |suffix: &str| {
        let p = f.character_path();
        let name = p
            .file_name()
            .expect("a name")
            .to_string_lossy()
            .into_owned();
        std::fs::read_to_string(p.with_file_name(format!("{name}{suffix}"))).ok()
    };
    assert!(at("").expect("the file").contains("range = 91"));
    assert!(at(".bak").expect("the save before").contains("range = 90"));
    // The day's first save, and nothing of the days before the last seven.
    let ninth = at(".2026-12-09.bak").expect("the day's");
    assert!(ninth.contains("range = 81"), "{ninth}");
    assert!(at(".2026-12-03.bak").is_some());
    assert!(at(".2026-12-02.bak").is_none());
}

#[test]
fn a_file_cut_off_or_emptied_goes_back_to_its_backup_copy() {
    let s = Scratch::new("cut-off");
    let f = Files::new(&s.0, "Thistledown", "Mira");
    let path = f.character_path();
    for broken in ["format = 1\n[auto_heal]\nrange = ", "", "\0\0\0"] {
        let mut doc = f.load();
        for range in [4, 5] {
            doc.set_feature_text("auto-heal.toml", &format!("range = {range}"))
                .expect("reads");
            doc.save(&f).expect("saved");
        }
        layout::write_file(&path, broken.as_bytes()).expect("written");
        let mut back = f.load();
        assert_eq!(back.section("auto_heal")["range"].as_integer(), Some(4));
        assert!(back.refused.is_empty(), "{:?}", back.refused);
        assert!(
            back.restored[0].contains("Mira.toml"),
            "{:?}",
            back.restored
        );
        back.save(&f).expect("changes are kept again");
        assert!(f.load().restored.is_empty());
    }
    assert!(path.with_file_name("Mira.toml.damaged").exists());
}

#[test]
fn a_file_from_a_newer_pyreal_is_refused_with_a_line_and_never_written_over() {
    let s = Scratch::new("newer");
    let f = Files::new(&s.0, "Thistledown", "Mira");
    let newer = "format = 2\n[auto_combat]\nrange = 9.0\n";
    layout::write_file(&f.character_path(), newer.as_bytes()).expect("written");
    let mut doc = f.load();
    assert_eq!(doc.refused.len(), 1);
    let lines = doc.refusals();
    assert!(lines[0].contains("Mira.toml was not read"), "{lines:?}");
    assert!(
        lines[0].contains("newer version of Pyreal (format 2)"),
        "{lines:?}"
    );
    // Read as nothing: the defaults.
    assert_eq!(doc.feature_text("auto-combat.toml"), "");
    doc.set_feature_text("auto-combat.toml", "range = 3.0")
        .expect("reads");
    let e = doc.save(&f).expect_err("refused");
    assert!(e.contains("not written over"), "{e}");
    assert_eq!(
        std::fs::read_to_string(f.character_path()).expect("kept"),
        newer
    );
    // No format line, or a broken one, is refused too.
    assert!(layout::read_doc("[auto_combat]\n")
        .unwrap_err()
        .contains("no format line"));
    assert!(layout::read_doc("format = \"one\"\n").is_err());
    assert!(layout::read_doc("format = 1\n[x\n")
        .unwrap_err()
        .contains("could not read it"));
    assert!(layout::read_doc("format = 1\n").is_ok());
}

/// Two Play Several clients share the default lists: one adds a monster rule, the other changes
/// a setting and a buff key, and neither writes over what the other changed.
#[test]
fn a_shared_list_keeps_another_clients_edits() {
    let s = Scratch::new("shared");
    let mira = Files::new(&s.0, "Thistledown", "Mira");
    let tess = Files::new(&s.0, "Thistledown", "Tess");
    let mut seed = mira.load();
    seed.set_feature_text(
        "auto-buff.toml",
        "extra = [\"Focus Self\"]\nskip = [\"Armor Self\"]\n",
    )
    .expect("reads");
    seed.save(&mira).expect("written");
    let monsters = mira.list_path("monsters", "default");
    let buffs = mira.list_path("buff-profiles", "default");

    let mut a = mira.load();
    let mut b = tess.load();
    a.set_feature_text("auto-combat.toml", "[[monster]]\nname = \"Drudge\"\n")
        .expect("reads");
    let mut t = a.section("auto_buff");
    t.insert("extra".into(), vec![toml::Value::from("Heal Self")].into());
    a.set_section("auto_buff", t);
    a.save(&mira).expect("written");

    let mut t = b.section("auto_combat");
    t.insert("range".into(), 25.0.into());
    b.set_section("auto_combat", t);
    let written = b.save(&tess).expect("written");
    assert!(
        !written.contains(&monsters),
        "a list this client did not change is not written"
    );
    let mut t = b.section("auto_buff");
    t.insert("skip".into(), toml::Value::Array(Vec::new()));
    b.set_section("auto_buff", t);
    let written = b.save(&tess).expect("written");
    assert!(written.contains(&buffs));

    let back = tess.load();
    let combat = back.section("auto_combat");
    assert_eq!(combat.get("range"), Some(&25.0.into()));
    let rules = combat.get("monster").and_then(toml::Value::as_array);
    assert_eq!(
        rules.map(Vec::len),
        Some(1),
        "the other client's rule is kept"
    );
    let buff = back.section("auto_buff");
    assert_eq!(
        buff.get("extra"),
        Some(&vec![toml::Value::from("Heal Self")].into()),
        "the other client's key in the same list is kept"
    );
    assert_eq!(buff.get("skip"), Some(&toml::Value::Array(Vec::new())));
}

#[test]
fn a_character_with_no_file_starts_from_the_defaults_and_its_own_file_wins() {
    let s = Scratch::new("defaults");
    let mira = Files::new(&s.0, "Thistledown", "Mira");
    layout::write_file(
        &mira.defaults_path(),
        b"format = 1\n[auto_heal]\nhealth_below = 70\n",
    )
    .expect("written");
    assert!(mira
        .load()
        .feature_text("auto-heal.toml")
        .contains("health_below = 70"));
    layout::write_file(
        &mira.character_path(),
        b"format = 1\n[auto_heal]\nhealth_below = 40\n",
    )
    .expect("written");
    assert!(mira
        .load()
        .feature_text("auto-heal.toml")
        .contains("health_below = 40"));
    // A character file naming another list reads that one.
    layout::write_file(
        &mira.character_path(),
        b"format = 1\n[lists]\nmonsters = \"Swamp\"\n",
    )
    .expect("written");
    layout::write_file(
        &mira.list_path("monsters", "Swamp"),
        b"format = 1\n[[monster]]\nname = \"Mosswart\"\n",
    )
    .expect("written");
    assert!(mira
        .load()
        .feature_text("auto-combat.toml")
        .contains("Mosswart"));
}

#[test]
fn the_earlier_steps_toml_files_move_into_the_new_layout_and_read_the_same() {
    let s = Scratch::new("migrate");
    let combat = "range = 25.0\nheight = \"low\"\n[stay_alive]\ndrop_percent = 30\n[[monster]]\nname = \"Drudge Skulker\"\npriority = 3\nattack = true\ndamage = \"fire\"\n[[monster]]\nname = \"Mosswart\"\npriority = -1\n";
    let buff = "profile = \"Fight\"\nrebuff_minutes = 4\n[[profiles]]\nname = \"Fight\"\nfamilies = [\"Strength Self\"]\n[recharge]\non = true\n";
    let heal = "health_below = 55\nmethods = [\"potions\", \"kits\"]\n";
    let loot = "profile = \"academy.utl\"\nfellows = true\n";
    let sell = "junk = true\n[[restock]]\nname = \"Taper\"\ncount = 50\n";
    let follow = "leader = \"Borin\"\nrange = 4.0\n";
    let others =
        "cooldown_minutes = 12\n[[profiles]]\nname = \"buffs\"\nfamilies = [\"Strength Other\"]\n";
    let olds = [
        ("auto-combat.toml", combat),
        ("auto-buff.toml", buff),
        ("auto-heal.toml", heal),
        ("auto-loot.toml", loot),
        ("auto-sell.toml", sell),
        ("follow.toml", follow),
        ("buff-others.toml", others),
    ];
    for (n, t) in olds {
        std::fs::write(s.0.join(n), t).expect("old file");
    }
    std::fs::write(s.0.join("academy.utl"), fixture("loot/academy.utl")).expect("old profile");
    std::fs::write(s.0.join("home.nav"), "uTank2 NAV 1.2\n2\n0\n").expect("old route");
    let f = Files::new(&s.0, "Thistledown", "Mira");
    let lines = layout::migrate(&f);
    assert!(
        lines.iter().any(|l| l.contains("moved into defaults.toml")),
        "{lines:?}"
    );
    // Each feature reads the same settings from the new layout.
    let doc = f.load();
    let same = |file: &str, old: &str| {
        let a: toml::Table = old.parse().expect("old");
        let b: toml::Table = doc.feature_text(file).parse().expect("new");
        assert_eq!(a, b, "{file}");
    };
    for (n, t) in olds {
        same(n, t);
    }
    let (c, why) =
        crate::automation::combat::combat_settings(&doc.feature_text("auto-combat.toml"));
    assert!(why.is_none());
    let named: Vec<&pyreal_automation::MonsterRule> = c
        .rules
        .rules
        .iter()
        .filter(|r| !r.name.is_empty())
        .collect();
    assert_eq!(named.len(), 2);
    assert_eq!(named[1].priority, -1);
    // The lists, the profile and the route are where they belong; the old files aside.
    let server = s.0.join("Thistledown");
    assert!(server
        .join("Character/Lists/monsters/default.toml")
        .exists());
    assert!(server.join("Buffs/default.toml").exists());
    assert!(server.join("Character/Lists/heal/default.toml").exists());
    assert!(server.join("Loot/academy.utl").exists());
    assert!(server.join("Nav/home.nav").exists());
    for (n, _) in olds {
        assert!(!s.0.join(n).exists(), "{n} moved aside");
        assert!(s.0.join("old").join(n).exists(), "{n} kept in old/");
    }
    // Once only: a second run moves nothing more.
    assert!(layout::migrate(&f).is_empty());
    let other = Files::new(&s.0, "Thistledown", "Borin");
    assert_eq!(
        other.load().feature_text("auto-combat.toml"),
        doc.feature_text("auto-combat.toml")
    );
}

#[test]
fn the_engine_reads_its_settings_from_the_new_layout_and_keeps_its_rules_there() {
    let s = Scratch::new("native");
    let auto = s.0.join("automation");
    std::fs::create_dir_all(&auto).expect("folder");
    std::fs::write(
        auto.join("auto-combat.toml"),
        "[[monster]]\nname = \"Drudge\"\npriority = 2\n",
    )
    .expect("old");
    let mut n = crate::automation::Native::open(Some(&s.0), "Thistledown", "Mira");
    let named = |n: &crate::automation::Native| {
        n.combat
            .settings()
            .rules
            .rules
            .iter()
            .filter(|r| !r.name.is_empty())
            .count()
    };
    assert_eq!(named(&n), 1, "the old file was moved and read");
    let mut rules = n.combat.settings().rules.clone();
    rules.rules.push(pyreal_automation::MonsterRule {
        name: "Mosswart".into(),
        priority: -1,
        ..pyreal_automation::MonsterRule::default()
    });
    n.set_combat_rules(rules);
    let list = std::fs::read_to_string(
        s.0.join("RynthSuite/Thistledown/Character/Lists/monsters/default.toml"),
    )
    .expect("kept");
    assert!(list.starts_with("format = 1\n"));
    assert!(list.contains("Mosswart"), "{list}");
    let again = crate::automation::Native::open(Some(&s.0), "Thistledown", "Mira");
    assert_eq!(named(&again), 2);
}

// ---- VTank settings profiles ----

#[test]
fn a_tank_profile_reads_every_table_and_writes_back_equal() {
    let text = fixture("files/mira-hunting.usd");
    let u = usd::read(&text).expect("reads");
    let names: Vec<&str> = u.tables.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(
        names,
        [
            "AntiExtraBuffSpells",
            "AssistItems",
            "BuffedItems",
            "ExtraBuffSpells",
            "GemFoodItems",
            "ItemUseSpecifiers",
            "MyMonsters",
            "Settings"
        ]
    );
    let back = usd::read(&usd::write(&u)).expect("reads back");
    assert_eq!(back, u);
    assert_eq!(usd::write(&back), usd::write(&u));
    // The plugins' reader reads what the writer writes.
    let v = crate::usdfile::parse(&usd::write(&u)).expect("plugins read it");
    assert_eq!(v.get("MyMonsters").as_list().map(<[_]>::len), Some(4));
}

#[test]
fn a_profile_without_a_count_reads_its_loose_options_as_settings() {
    let u = usd::read(&fixture("files/rings-loose.usd")).expect("reads");
    let s = u.table("Settings").expect("options");
    assert_eq!(s.rows.len(), 4);
    let b = usd::bundle(&u, &dereth());
    let combat = &b.sections["auto_combat"];
    assert!(
        (combat["range"].as_float().unwrap_or(0.0) - 72.0).abs() < 1e-6,
        "0.3 map units are 72 metres"
    );
    assert_eq!(combat["ring_targets"].as_integer(), Some(2));
    assert!(b.left_out.is_empty(), "{:?}", b.left_out);
    assert!(rows_of(combat, "monster").iter().any(|r| {
        r["shapes"]
            .as_array()
            .is_some_and(|s| s.contains(&"ring".into()))
    }));
    assert_eq!(usd::read(&usd::write(&u)).expect("reads back"), u);
}

#[test]
fn a_profiles_monster_rules_keep_minus_one_and_the_default_rule() {
    let b = usd::bundle(
        &usd::read(&fixture("files/mira-hunting.usd")).expect("reads"),
        &dereth(),
    );
    let rules = rows_of(&b.sections["auto_combat"], "monster");
    let names: Vec<&str> = rules
        .iter()
        .map(|r| r["name"].as_str().unwrap_or("?"))
        .collect();
    assert_eq!(
        names,
        [
            "",
            "Drudge Skulker",
            "Mosswart Worshipper",
            "Olthoi Queen of the Hidden Isle"
        ]
    );
    assert_eq!(rules[2]["priority"].as_integer(), Some(-1));
    assert_eq!(rules[1]["damage"].as_str(), Some("fire"));
    assert_eq!(rules[0]["damage"].as_str(), Some("auto"));
    let debuffs: Vec<&str> = rules[1]["debuffs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(toml::Value::as_str)
        .collect();
    assert_eq!(debuffs, ["imperil", "vulnerability"]);
    // Read by Auto-Combat as its own rules.
    let mut t = toml::Table::new();
    t.insert(
        "monster".into(),
        b.sections["auto_combat"]["monster"].clone(),
    );
    let (s, why) = crate::automation::combat::combat_settings(&toml::to_string(&t).expect("text"));
    assert!(why.is_none(), "{why:?}");
    assert_eq!(s.rules.rules[2].priority, -1);
}

#[test]
fn settings_go_to_options_by_vtank_name_and_every_option_left_out_is_named() {
    let b = usd::bundle(
        &usd::read(&fixture("files/mira-hunting.usd")).expect("reads"),
        &dereth(),
    );
    assert_eq!(b.sections["auto_combat"]["height"].as_str(), Some("low"));
    assert_eq!(
        b.sections["auto_heal"]["health_below"].as_integer(),
        Some(55)
    );
    assert_eq!(b.sections["auto_heal"]["min_chance"].as_integer(), Some(70));
    assert_eq!(
        b.sections["auto_buff"]["rebuff_minutes"].as_integer(),
        Some(5)
    );
    assert_eq!(
        b.sections["auto_buff"]["recharge"]["below_percent"].as_integer(),
        Some(30)
    );
    assert_eq!(
        b.sections["auto_loot"]["rynth_loot_from"].as_str(),
        Some("fellowship")
    );
    // 12 metres, as the looter's yards.
    assert_eq!(
        b.sections["auto_loot"]["rynth_range_max_yards"].as_float(),
        Some(13.12)
    );
    let left: BTreeMap<&str, &str> = b
        .left_out
        .iter()
        .map(|l| (l.name.as_str(), l.why.as_str()))
        .collect();
    for name in [
        "SplitPeas",
        "UseDispelDrum",
        "AutoCraftItems",
        "IdleCraftCount_HealthKits",
        "SpellCompMin-Critical",
    ] {
        assert_eq!(
            left.get(name),
            Some(&"Pyreal does not support this Virindi Tank option"),
            "{name}"
        );
    }
    assert!(b.switches.iter().any(|(f, _)| *f == BotFeature::Combat));
    assert_eq!(
        left.get("NotAnOption"),
        Some(&"This isn't a Virindi Tank option Pyreal knows")
    );
    // Every option the profile gives either came in or is named as left out.
    let u = usd::read(&fixture("files/mira-hunting.usd")).expect("reads");
    let given = u.table("Settings").expect("settings").rows.len();
    let named = b
        .left_out
        .iter()
        .filter(|l| !l.name.contains(" on ") && !l.name.starts_with("Spell "))
        .count();
    assert_eq!(b.options.len() + named, given);
    // The report carries every one of them.
    let plan = import::Plan {
        file: "mira-hunting.usd".into(),
        content: Content::Settings(b.clone()),
        text: String::new(),
    };
    let r = import::report(
        &plan,
        "Mira",
        "Thistledown",
        &WorldPolicy::default(),
        &origin(),
        &dereth(),
    );
    assert_eq!(r.left_out, b.left_out);
    // The Tank's 21 options with nothing behind them are all left out, by name.
    for name in [
        "AutoCraftItems",
        "IdleCraftCount_HealthKits",
        "IdleCraftCount_StamKits",
        "IdleCraftCount_ManaKits",
        "IdleCraftCount_HealthFood",
        "IdleCraftCount_StamFood",
        "IdleCraftCount_ManaFood",
        "SpellCompMin-Critical",
        "SpellCompMin-Normal",
        "SpellCompMin-Idle",
        "ArrowheadFletchDiffExcessThreshold",
        "UseSpecialAmmo",
        "PetRefillCount-Idle",
        "PetRefillCount-Normal",
        "UseDispelDrum",
        "SplitPeas",
        "UsePortalDistance",
        "DebuffSelectionMethod",
        "WhoYouGonnaCall",
        "DropToPeaceModeRetryCount",
        "RechargeHandlerSet",
    ] {
        let u = usd::Usd {
            tables: vec![(
                "Settings".into(),
                usd::Table {
                    columns: vec!["Setting".into(), "Value".into()],
                    rows: vec![vec![usd::Cell::Str(name.into()), usd::Cell::Int(1)]],
                },
            )],
        };
        let b = usd::bundle(&u, &dereth());
        assert_eq!(b.left_out.len(), 1, "{name}");
        assert_eq!(b.left_out[0].name, name);
        assert!(b.options.is_empty(), "{name}");
    }
}

#[test]
fn buffed_items_buff_lists_gem_food_and_item_lists_come_in() {
    let b = usd::bundle(
        &usd::read(&fixture("files/mira-hunting.usd")).expect("reads"),
        &dereth(),
    );
    let buff = &b.sections["auto_buff"];
    let extra: Vec<&str> = buff["extra"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(toml::Value::as_str)
        .collect();
    assert_eq!(extra, ["Focus Self"]);
    assert!(!buff.contains_key("skip"));
    assert!(
        b.left_out.iter().any(|l| l.name == "Spell 1234"),
        "a spell the world doesn't have is named"
    );
    let items = rows_of(buff, "item");
    assert_eq!(items[0]["name"].as_str(), Some("Iron Sword"));
    let fams: Vec<&str> = items[0]["families"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(toml::Value::as_str)
        .collect();
    assert_eq!(fams, ["Blood Drinker", "Defender"]);
    assert_eq!(
        items[1]["id"].as_integer(),
        Some(5555),
        "another character's item is kept by id"
    );
    assert_eq!(items[1]["never"].as_bool(), Some(true));
    let heal = rows_of(&b.sections["auto_heal"], "item");
    assert_eq!(heal[0]["name"].as_str(), Some("Pumpkin Pie"));
    assert_eq!(heal[0]["spell"].as_integer(), Some(2345));
    let assist = rows_of(&b.sections["items"], "assist");
    let kinds: Vec<(&str, &str)> = assist
        .iter()
        .map(|r| {
            (
                r["name"].as_str().unwrap_or("?"),
                r["kind"].as_str().unwrap_or("?"),
            )
        })
        .collect();
    assert_eq!(
        kinds,
        [
            ("Handy Healing Kit", "kit"),
            ("Mana Stone", "stone"),
            ("Stamina Elixir", "stamina")
        ]
    );
    assert_eq!(
        rows_of(&b.sections["items"], "use")[0]["uses"].as_integer(),
        Some(3)
    );
    for p in [
        Part::Monsters,
        Part::BuffChanges,
        Part::BuffedItems,
        Part::Heal,
        Part::ItemLists,
    ] {
        assert!(b.count(p) > 0, "{p:?}");
    }
    // Into the engine: the buff lists and named items in Auto-Buff, the kits first in Auto-Heal.
    let mut t = buff.clone();
    t.remove("recharge");
    let (s, _) = crate::automation::buff_settings(&toml::to_string(&t).expect("text"));
    assert_eq!(s.extra, ["Focus Self"]);
    assert_eq!(s.buffed.len(), 2);
    assert!(s.buffed[1].never);
}

// ---- Loot profiles and routes ----

#[test]
fn every_shared_loot_profile_writes_back_line_for_line_and_matches_the_same() {
    let files = [
        fixture("loot/academy.utl"),
        fixture("loot/basic.utl"),
        fixture("loot/litmus.utl"),
        fixture("loot/looter.utl"),
        fixture("loot/mao-newb.utl"),
        fixture("loot/mao-small.utl"),
        std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../docs/plugins/conformance/core/trade-and-salvage/rules.utl"),
        )
        .expect("profile"),
        std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../docs/plugins/conformance/core/loot-by-hand/rules.utl"),
        )
        .expect("profile"),
    ];
    for text in &files {
        let u = utl::read(text).expect("reads");
        let written = utl::write(&u);
        assert_eq!(utl::read(&written).expect("reads back"), u);
        let a = crate::loot::Profile::read(text).expect("matcher reads it");
        let b = crate::loot::Profile::read(&written).expect("matcher reads it written");
        assert_eq!(a.rules.len(), b.rules.len());
        for (x, y) in a.rules.iter().zip(&b.rules) {
            assert_eq!(x.name, y.name);
            assert_eq!(x.action, y.action);
            assert_eq!(x.conditions(), y.conditions());
        }
        assert_eq!(a.salvage_combine, b.salvage_combine);
        // With the file's own line ends, the text itself comes back.
        if text.contains("\r\n") {
            assert_eq!(written.trim_end(), text.trim_end());
        }
    }
}

#[test]
fn every_shared_route_writes_back_and_reads_the_same() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/routes");
    let mut n = 0;
    for e in std::fs::read_dir(&dir).expect("routes").flatten() {
        let text = String::from_utf8_lossy(&std::fs::read(e.path()).expect("route")).into_owned();
        let r = crate::navfile::parse(&text).expect("reads");
        let written = nav::write(&r).expect("writes");
        let back = crate::navfile::parse(&written).expect("reads back");
        assert!(same_value(&r, &back), "{}", e.path().display());
        n += 1;
    }
    assert!(n >= 9);
    // Every kind of waypoint, and a follow route.
    let all = "uTank2 NAV 1.2\n1\n9\n0\n1\n2\n0.01\n0\n8\n1\n2\n0\n0\n1\n1\n2\n0\n0\n77\n6\n1\n2\n0\n0\nA Portal\n14\nFalse\n3\n4\n0.02\n2\n1\n2\n0\n0\n1635\n3\n1\n2\n0\n0\n900\n4\n1\n2\n0\n0\n/say hi\n5\n1\n2\n0\n0\n55\nA Vendor\n7\n1\n2\n0\n0\nAn NPC\n37\nFalse\n5\n6\n0\n9\n1\n2\n0\n0\n90\nTrue\n400\n";
    let r = crate::navfile::parse(all).expect("reads");
    assert!(same_value(
        &r,
        &crate::navfile::parse(&nav::write(&r).expect("writes")).expect("back")
    ));
    let f = crate::navfile::parse("uTank2 NAV 1.2\n3\nLeader\n1342177281\n").expect("reads");
    assert!(same_value(
        &f,
        &crate::navfile::parse(&nav::write(&f).expect("writes")).expect("back")
    ));
}

/// Values equal, numbers within a millionth (heights pass through map units).
fn same_value(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Num(x), Value::Num(y)) => (x - y).abs() < 1e-6,
        (Value::List(x), Value::List(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same_value(p, q))
        }
        (Value::Map(x), Value::Map(y)) => {
            x.len() == y.len()
                && x.iter()
                    .all(|(k, v)| y.get(k).is_some_and(|w| same_value(v, w)))
        }
        _ => a == b,
    }
}

// ---- Metaf ----

#[test]
fn a_metaf_meta_reads_into_the_same_form_as_its_met() {
    let af = metaf::parse(&fixture("files/hunt.af")).expect("reads");
    let met = crate::metfile::parse(&fixture("files/hunt.met")).expect("reads");
    let af_rules = af.get("rules").as_list().expect("rules");
    let met_rules = met.get("rules").as_list().expect("rules");
    assert_eq!(af_rules.len(), 4);
    // The .met holds the three rules without the embedded route; the route is checked below.
    let without_walk: Vec<&Value> = af_rules
        .iter()
        .filter(|r| r.get("action").get("kind").as_str() != Some("walk"))
        .collect();
    assert_eq!(without_walk.len(), met_rules.len());
    for (a, m) in without_walk.iter().zip(met_rules) {
        assert!(same_value(a, m), "{a:?}\n!=\n{m:?}");
    }
    let walk = af_rules
        .iter()
        .find(|r| r.get("action").get("kind").as_str() == Some("walk"))
        .expect("the route");
    assert_eq!(
        walk.get("condition").get("data").as_i64(),
        Some(0x8B37_0000)
    );
    let route = walk.get("action").get("data").get("route");
    assert_eq!(route.get("kind").as_str(), Some("linear"));
    let pts = route.get("points").as_list().expect("points");
    assert_eq!(pts.len(), 3);
    assert_eq!(pts[0].get("position").get("ew").as_f64(), Some(33.8));
    assert_eq!(pts[0].get("position").get("ns").as_f64(), Some(42.2));
    assert_eq!(pts[1].get("ms").as_i64(), Some(1500));
    assert_eq!(pts[2].get("text").as_str(), Some("/say hi"));
    // The plugins' meta.parse takes either.
    assert!(metaf::is_metaf(&fixture("files/hunt.af")));
    assert!(!metaf::is_metaf(&fixture("files/hunt.met")));
}

#[test]
fn metaf_reads_an_unbraced_text_argument_to_the_end_of_its_line() {
    let m = metaf::parse(
        "STATE: {S} ~~ {\n\
         \tIF:\tAll\n\
         \t\t\tExpr getobjectinternaltype[wobjectfindnearestbynameandobjectclass[14, Lever]]==7\n\
         \t\t\tMobsInDist_Name 2 15 Mosswart Elder ~~ a comment\n\
         \t\tDO:\tDoAll\n\
         \t\t\tChat /mt usep mana cluster on mana cluster\n\
         \t\t\tSetWatchdog 10 30 Stuck State\n\
         ~~ }\n",
    )
    .expect("reads");
    let r = &m.get("rules").as_list().expect("rules")[0];
    let conds = r.get("condition").get("data").as_list().expect("all");
    assert_eq!(
        conds[0].get("data").get("e").as_str(),
        Some("getobjectinternaltype[wobjectfindnearestbynameandobjectclass[14, Lever]]==7")
    );
    assert_eq!(
        conds[1].get("data").get("n").as_str(),
        Some("Mosswart Elder")
    );
    let acts = r.get("action").get("data").as_list().expect("all");
    assert_eq!(
        acts[0].get("data").as_str(),
        Some("/mt usep mana cluster on mana cluster")
    );
    assert_eq!(acts[1].get("data").get("s").as_str(), Some("Stuck State"));
}

#[test]
fn metaf_reads_a_view_s_xml_over_several_lines_and_still_refuses_other_open_braces() {
    let text = "STATE: {S} ~~ {\r\n\tIF:\tAlways\r\n\t\tDO:\tDoAll\r\n\t\t\t\t\tCreateView {Remote} {<view>\r\n<a b=\"{c}\" />\n</view>}\r\n\t\t\t\t\tSetState {T}\r\n\tIF:\tNever\r\n\t\tDO:\tCreateView {One} {<view/>}\r\n~~ }\r\n";
    let m = metaf::parse(text).expect("reads");
    let rules = m.get("rules").as_list().expect("rules");
    assert_eq!(rules.len(), 2);
    let acts = rules[0].get("action").get("data").as_list().expect("two");
    assert_eq!(acts.len(), 2);
    assert_eq!(acts[0].get("data").get("n").as_str(), Some("Remote"));
    assert_eq!(
        acts[0].get("data").get("x").as_str(),
        Some("<view>\r\n<a b=\"{c}\" />\n</view>")
    );
    assert_eq!(acts[1].get("data").as_str(), Some("T"));
    assert_eq!(
        rules[1].get("action").get("data").get("x").as_str(),
        Some("<view/>")
    );
    // A view that is never closed, and an open brace in any other line, stop the reading.
    let e = metaf::parse("STATE: {S} ~~ {\n\tIF:\tAlways\n\t\tDO:\tCreateView {V} {<view>\n")
        .expect_err("never closed");
    assert!(
        e.starts_with("line 3:") && e.contains("never closed"),
        "{e}"
    );
    let e = metaf::parse("STATE: {S} ~~ {\n\tIF:\tAlways\n\t\tDO:\tChat {a\nb}\n~~ }\n")
        .expect_err("a chat line is one line");
    assert!(
        e.starts_with("line 3:") && e.contains("never closed"),
        "{e}"
    );
    // The line a later mistake is on is counted past the view's lines.
    let e = metaf::parse("STATE: {S} ~~ {\n\tIF:\tAlways\n\t\tDO:\tCreateView {V} {<v>\n</v>}\n\tIF:\tItemCountLE x {y}\n\t\tDO:\tNone\n~~ }\n")
        .expect_err("bad");
    assert!(e.starts_with("line 5:"), "{e}");
}

#[test]
fn metaf_keeps_braces_whole_and_says_the_line_where_it_stopped() {
    let m = metaf::parse("STATE: {S} ~~ {\n\tIF:\tExpr {a{b}c ~~ d}\n\t\tDO:\tChat {x}\n~~ }\n")
        .expect("reads");
    let r = &m.get("rules").as_list().expect("rules")[0];
    assert_eq!(
        r.get("condition").get("data").get("e").as_str(),
        Some("a{b}c ~~ d")
    );
    let e = metaf::parse("STATE: {S} ~~ {\n\tIF:\tItemCountLE x {y}\n\t\tDO:\tNone\n~~ }\n")
        .expect_err("bad");
    assert!(e.starts_with("line 2:"), "{e}");
    let e = metaf::parse("STATE: {S} ~~ {\n\tIF:\tAlways\n~~ }\n").expect_err("no DO");
    assert!(e.contains("no DO:"), "{e}");
    let e = metaf::parse("\tIF:\tAlways\n\t\tDO:\tNone\n").expect_err("no state");
    assert!(e.contains("outside a state"), "{e}");
    let e = metaf::parse("STATE: {S} ~~ {\n\tIF:\tAlways\n\t\tDO:\tEmbedNav nope {x}\n~~ }\n")
        .expect("reads");
    // An EmbedNav with no NAV: block names a route for the routes folder, as RynthAi reads it.
    let walk = e.get("rules").as_list().expect("rules")[0]
        .get("action")
        .clone();
    assert_eq!(walk.get("data").get("name").as_str(), Some("x"));
    assert!(walk.get("data").get("route").is_nil());
    // A keyword this reader doesn't know is kept by its name.
    let m = metaf::parse("STATE: {S} ~~ {\n\tIF:\tMainLuckGE 50\n\t\tDO:\tNone\n~~ }\n")
        .expect("reads");
    let r = &m.get("rules").as_list().expect("rules")[0];
    assert_eq!(
        r.get("condition").get("kind").as_str(),
        Some("unknown:MainLuckGE")
    );
}

/// Embedded routes keep their whole names, so two that begin alike are two routes.
#[test]
fn metaf_keeps_an_embedded_routes_whole_name() {
    let route = |x: u32| format!("uTank2 NAV 1.2\n1\n1\n0\n{x}\n42.2\n0\n0\n");
    let m = metaf::parse(&format!(
        "STATE: {{S}} ~~ {{\n\tIF:\tAlways\n\t\tDO:\tDoAll\n\t\t\tEmbedNav Hive North {{[none]}}\n\
         \t\t\tEmbedNav hive south {{[none]}}\n\t\t\tEmbedNav walk {{[none]}}\n\
         \t\t\tEmbedNav Hive West {{[none]}}\n~~ }}\n\
         NAVDATA: Hive North 8 ~~ {{\n{}~~ }}\nNAVDATA: Hive South 8 ~~ {{\n{}~~ }}\n\
         NAVDATA: walk 8 ~~ {{\n{}~~ }}\n",
        route(1),
        route(2),
        route(3)
    ))
    .expect("reads");
    let all = m.get("rules").as_list().expect("rules")[0]
        .get("action")
        .get("data")
        .as_list()
        .expect("actions")
        .to_vec();
    let of = |i: usize| {
        let d = all[i].get("data");
        (
            d.get("name").as_str().unwrap_or_default().to_owned(),
            d.get("text").as_str().map(str::to_owned),
        )
    };
    assert_eq!(of(0), ("Hive North".into(), Some(route(1))));
    assert_eq!(of(1), ("hive south".into(), Some(route(2))));
    assert_eq!(of(2), ("walk".into(), Some(route(3))));
    // A route the meta doesn't carry is still missed by its own name.
    assert_eq!(of(3), ("Hive West".into(), None));
}

#[test]
fn metaf_reads_a_rule_marked_disabled_as_disabled_and_only_that_rule() {
    let m = metaf::parse(
        "STATE: {S} ~~ {\n\t~~ @name Off\n\t~~ @disabled\n\tIF:\tAlways\n\t\tDO:\tChat {/vt stop}\n\
         \tIF:\tNever\n\t\tDO:\tNone\n\t~~ @disabled\n~~ }\nSTATE: {T} ~~ {\n\tIF:\tAlways\n\t\tDO:\tNone\n~~ }\n",
    )
    .expect("reads");
    let rules = m.get("rules").as_list().expect("rules");
    let disabled: Vec<bool> = rules
        .iter()
        .map(|r| r.get("disabled").as_bool() == Some(true))
        .collect();
    // A marker at a state's end doesn't carry into the next state.
    assert_eq!(disabled, [true, false, false]);
}

#[test]
fn metaf_reads_rynthais_own_vital_vitae_and_kill_conditions() {
    let cond = |line: &str| {
        let m = metaf::parse(&format!(
            "STATE: {{S}} ~~ {{\n\tIF:\t{line}\n\t\tDO:\tNone\n~~ }}\n"
        ))
        .expect("reads");
        m.get("rules").as_list().expect("rules")[0]
            .get("condition")
            .clone()
    };
    let c = cond("MainHealthLE 50");
    assert_eq!(c.get("kind").as_str(), Some("vital_value_le"));
    assert_eq!(c.get("data").get("v").as_str(), Some("health"));
    assert_eq!(c.get("data").get("n").as_i64(), Some(50));
    assert_eq!(
        cond("MainStamLE 9").get("data").get("v").as_str(),
        Some("stamina")
    );
    assert_eq!(
        cond("MainManaLE 9").get("data").get("v").as_str(),
        Some("mana")
    );
    let c = cond("MainManaPHE 80");
    assert_eq!(c.get("kind").as_str(), Some("vital_percent_ge"));
    assert_eq!(c.get("data").get("v").as_str(), Some("mana"));
    assert_eq!(c.get("data").get("p").as_i64(), Some(80));
    assert_eq!(
        cond("MainHealthPHE 95").get("data").get("v").as_str(),
        Some("health")
    );
    let c = cond("VitaePHE 10");
    assert_eq!(c.get("kind").as_str(), Some("vitae_ge"));
    assert_eq!(c.get("data").as_i64(), Some(10));
    let c = cond("NoKillsInMins 2,5");
    assert_eq!(c.get("kind").as_str(), Some("no_kills_for"));
    assert_eq!(c.get("data").as_f64(), Some(2.5));
    let c = cond("SecsOnSpellLE 2087 60");
    assert_eq!(c.get("kind").as_str(), Some("spell_time_le"));
    assert_eq!(c.get("data").get("sec").as_i64(), Some(60));
    // Seconds may have a fraction, as RynthAi takes them.
    let c = cond("SecsOnSpellLE 1000 2.5");
    assert_eq!(c.get("data").get("sec").as_f64(), Some(2.5));
    for line in ["SecsInStateGE 2.5", "PSecsInStateGE 2.5"] {
        assert_eq!(cond(line).get("data").as_f64(), Some(2.5), "{line}");
    }
    // A watchdog whose numbers don't read watches 5 meters for 5 seconds.
    let rules =
        metaf::parse("STATE: {S} ~~ {\n\tIF:\tAlways\n\t\tDO:\tSetWatchdog x y {S}\n~~ }\n")
            .expect("reads");
    let text = format!("{rules:?}");
    assert!(text.contains("5.0"), "{text}");
    let c = cond("NoMobsInDist ");
    assert_eq!(c.get("data").get("r").as_f64(), Some(0.0));
    assert!(
        metaf::parse("STATE: {S} ~~ {\n\tIF:\tNoKillsInMins -1\n\t\tDO:\tNone\n~~ }\n").is_err()
    );
}

// ---- RynthAi ----

/// A RynthAi file's Auto-Combat settings as the engine reads them once imported, with the names
/// of what was left out.
fn rynth_combat(json: &str) -> (pyreal_automation::CombatSettings, Vec<String>) {
    let (kind, v) = rynth::read(json).expect("reads");
    let b = rynth::bundle(kind, &v, &dereth());
    let t = b.sections.get("auto_combat").cloned().unwrap_or_default();
    let (s, why) = crate::automation::combat::combat_settings(&toml::to_string(&t).expect("text"));
    assert_eq!(why, None);
    (s, b.left_out.iter().map(|l| l.name.clone()).collect())
}

/// Whether the rule for `name` attacks, and the shapes it may cast, by name.
fn casts(s: &pyreal_automation::CombatSettings, name: &str) -> (bool, Vec<&'static str>) {
    let r = s.rules.rule_for(name);
    let mut shapes: Vec<&str> = r.shapes.iter().map(|sh| sh.key()).collect();
    shapes.sort_unstable();
    (r.attack, shapes)
}

const SHAPED_RULES: &str = r#"[
    {"Name": "Streaker", "UseStreak": true, "UseBolt": false},
    {"Name": "Mute", "UseBolt": false},
    {"Name": "Plain", "UseBolt": true},
    {"Name": "Arcer", "UseArc": true, "UseStreak": true, "UseBlast": true, "UseBolt": true},
    {"Name": "Ringer", "UseRing": true, "UseBolt": false},
    {"Name": "Blaster", "UseBlast": true, "UseBolt": false},
    {"Name": "Both", "UseBlast": true, "UseBolt": true},
    {"Name": "Waller", "UseWall": true, "UseBolt": false}
]"#;

#[test]
fn rynthai_attack_and_shapes_come_from_the_shape_flags_as_rynthai_picks_them() {
    // Its own defaults: rings within 5, blast a plain shape, no walls.
    let (s, left) = rynth_combat(&format!(
        r#"{{"RingRange": 5, "BlastRange": 0, "WallRange": 0, "MonsterRules": {SHAPED_RULES}}}"#
    ));
    assert_eq!(casts(&s, "Streaker"), (true, vec!["streak"]));
    // No shape on: nothing is cast at it, though a melee or missile weapon still swings.
    assert_eq!(casts(&s, "Mute"), (true, vec![]));
    assert!(!s.rules.rule_for("Mute").spells);
    assert!(s.rules.rule_for("Plain").spells);
    assert_eq!(casts(&s, "Plain"), (true, vec!["bolt"]));
    assert_eq!(casts(&s, "Arcer"), (true, vec!["arc"]));
    assert_eq!(casts(&s, "Ringer"), (true, vec!["bolt", "ring"]));
    // A blast is cast with a bolt behind it, for a monster standing alone.
    assert_eq!(casts(&s, "Blaster"), (true, vec!["blast", "bolt"]));
    assert_eq!(casts(&s, "Both"), (true, vec!["blast", "bolt"]));
    assert_eq!(casts(&s, "Waller"), (true, vec!["bolt"]), "walls are off");
    assert!(left.iter().all(|l| !l.contains("spell shape")), "{left:?}");
    // Rings off, a blast only for a crowd, walls on.
    let (s, _) = rynth_combat(&format!(
        r#"{{"RingRange": 0, "BlastRange": 12, "WallRange": 10, "MonsterRules": {SHAPED_RULES}}}"#
    ));
    assert_eq!(casts(&s, "Ringer"), (true, vec!["bolt"]), "rings are off");
    assert_eq!(casts(&s, "Arcer"), (true, vec!["arc", "blast"]));
    assert_eq!(casts(&s, "Waller"), (true, vec!["bolt", "wall"]));
    // A monster list says nothing of ranges: rings and walls stay, a blast is a plain shape.
    let (s, _) = rynth_combat(SHAPED_RULES);
    assert_eq!(casts(&s, "Ringer"), (true, vec!["bolt", "ring"]));
    assert_eq!(casts(&s, "Arcer"), (true, vec!["arc"]));
    assert_eq!(casts(&s, "Waller"), (true, vec!["bolt", "wall"]));
}

#[test]
fn rynthai_rules_cover_every_monster_whose_name_holds_theirs_the_longest_name_first() {
    let (s, _) = rynth_combat(
        r#"[{"Name": "Default", "Priority": 1}, {"Name": "Olthoi", "Priority": 2},
            {"Name": "Olthoi Soldier", "Priority": 7}]"#,
    );
    assert_eq!(
        s.rules.rule_for("Olthoi Soldier").priority,
        7,
        "the longest"
    );
    assert_eq!(s.rules.rule_for("Acid olthoi Worker").priority, 2);
    assert!(s.rules.rule_for("Drudge Skulker").is_default());
    // It is kept so when the settings are written again.
    let (again, why) =
        crate::automation::combat::combat_settings(&crate::automation::combat::combat_toml(&s));
    assert_eq!(why, None);
    assert_eq!(again.rules.rule_for("Olthoi Soldier").priority, 7);
    // A rule written in Pyreal still names one monster, and wins over a part of a name.
    let (own, _) = crate::automation::combat::combat_settings(
        "[[monster]]\nname = \"Olthoi\"\npriority = 3\nmatch = \"part\"\n\
         [[monster]]\nname = \"Olthoi Soldier\"\npriority = 8\n\
         [[monster]]\nname = \"Drudge\"\npriority = 4\n",
    );
    assert_eq!(own.rules.rule_for("Olthoi Soldier").priority, 8);
    assert!(own.rules.rule_for("Drudge Skulker").is_default());
}

#[test]
fn a_rynthai_rule_with_no_name_never_becomes_the_rule_for_anything_else() {
    for (json, nameless) in [
        (
            r#"[{"Name": "", "MatchExpression": "wobjectfindnearest[]", "Priority": 0},
            {"Name": "Default", "Priority": 4}]"#,
            false,
        ),
        (
            r#"[{"Name": "", "MatchExpression": "wobjectfindnearest[]", "Priority": 0}]"#,
            false,
        ),
        (r#"[{"Name": "  ", "Priority": 0}]"#, true),
    ] {
        let (s, left) = rynth_combat(json);
        assert!(!s.rules.default_rule().ignores(), "{json}");
        assert_eq!(
            s.rules.rules.iter().filter(|r| r.is_default()).count(),
            1,
            "{json}"
        );
        // One with an expression comes in as a rule matched by it alone.
        assert_eq!(
            s.rules
                .rules
                .iter()
                .any(|r| r.expression == "wobjectfindnearest[]" && r.ignores()),
            !nameless,
            "{json}"
        );
        assert_eq!(
            left.iter().any(|l| l == "1 monster rule with no name"),
            nameless,
            "{left:?}"
        );
    }
}

#[test]
fn rynthai_kite_pets_expressions_own_debuffs_and_off_hand_items_come_in() {
    use pyreal_plugin_api::combat::DamageType;
    let json = r#"{"ItemRules": [{"Id": 1000, "Name": "Kite Shield", "Action": "Shield"}],
        "ConsumableRules": [{"Id": 7, "Name": "Frost K'nath Essence (50)", "Type": "Pet"},
            {"Id": 8, "Name": "Healing Kit", "Type": "HealthKit"}],
        "SummonPets": true, "CustomPetRange": 8, "PetMinMonsters": 2, "PetAutoRefill": false,
        "PetRefillAtCharges": 4000, "KitePullMeters": 15, "KiteTagFirst": false,
        "MonsterRules": [
            {"Name": "Default", "Kite": "Pull away", "OffhandId": 1000},
            {"Name": "Drudge", "MatchExpression": "maxhp>100", "Kite": "Off",
             "PetDamage": "Electric", "CustomDebuffs": "Clumsiness Other, Bafflement Other VI"},
            {"Name": "Mosswart", "PetDamage": "PAuto", "Kite": "Default",
             "OffhandId": -2147000123},
            {"Name": "", "MatchExpression": "name#Banderling", "Priority": 5},
            {"Name": "* species==Olthoi", "MatchExpression": "species==Olthoi"}]}"#;
    let (s, left) = rynth_combat(json);
    assert!(left.is_empty(), "{left:?}");
    assert!(s.summon && !s.pet_refill);
    assert!((s.pet_range - 8.0).abs() < 0.01);
    assert_eq!(s.pet_monsters, 2);
    assert_eq!(s.pet_refill_at, 999, "within RynthAi's bounds");
    assert_eq!(s.pets, vec!["Frost K'nath Essence (50)".to_owned()]);
    assert!((s.kite_metres - 15.0).abs() < 0.01);
    assert!(!s.kite_tag_first);
    let d = s.rules.default_rule();
    assert_eq!(d.kite, Some(true));
    assert_eq!(d.off_hand_item.as_deref(), Some("Kite Shield"));
    let drudge = s
        .rules
        .rules
        .iter()
        .find(|r| r.name == "Drudge")
        .expect("the Drudge rule");
    assert_eq!(drudge.expression, "maxhp>100");
    assert_eq!(drudge.kite, Some(false));
    assert_eq!(drudge.pet_damage, Some(DamageType::Lightning));
    assert_eq!(
        drudge.custom_debuffs,
        ["Clumsiness Other", "Bafflement Other VI"]
    );
    let moss = s.rules.rule_for("Mosswart");
    assert_eq!((moss.kite, moss.pet_damage), (None, None));
    // The character's carried item is named for it; the Default row's item fills the others.
    assert_eq!(moss.off_hand_item.as_deref(), Some("Iron Sword"));
    assert_eq!(
        s.rules.fought_by("Gromnie").off_hand_item.as_deref(),
        Some("Kite Shield")
    );
    let banderling = s
        .rules
        .rules
        .iter()
        .find(|r| r.expression == "name#Banderling")
        .expect("the expression rule");
    assert_eq!(banderling.priority, 5);
    // The label RynthAi 2026.12.22.1 gave a rule by expression alone is no name.
    assert!(s
        .rules
        .rules
        .iter()
        .any(|r| r.name.is_empty() && r.expression == "species==Olthoi"));
    // The kit stays a kit.
    let (kind, v) = rynth::read(json).expect("reads");
    let b = rynth::bundle(kind, &v, &dereth());
    assert_eq!(
        b.sections["items"]["assist"].as_array().map(Vec::len),
        Some(1)
    );
}

#[test]
fn rynthai_items_tab_weapons_and_every_consumable_type_come_in() {
    let json = r#"{"ItemRules": [
            {"Id": 1, "Name": "Frost Bow", "Action": "Weapon", "Element": "Cold"},
            {"Id": 2, "Name": "Bone Wand", "Action": "Weapon"},
            {"Id": 3, "Name": "frost bow", "Action": "Weapon"},
            {"Id": 4, "Name": "Aegis", "Action": "Shield", "KeepBuffed": false}],
        "ConsumableRules": [
            {"Name": "Healing Kit", "Type": "HealthKit"},
            {"Name": "Stamina Kit", "Type": "StaminaKit"},
            {"Name": "Health Potion", "Type": "HealthPotion"},
            {"Name": "Stamina Elixir", "Type": "StaminaPotion"},
            {"Name": "Mana Potion", "Type": "ManaPotion"},
            {"Name": "Mana Stone", "Type": "ManaStone"},
            {"Name": "Intricate Lockpick", "Type": "Lockpick"},
            {"Name": "Pumpkin Pie", "Type": "General"},
            {"Name": "Frost K'nath Essence (50)", "Type": "Pet"}]}"#;
    let (kind, v) = rynth::read(json).expect("reads");
    let b = rynth::bundle(kind, &v, &dereth());
    let weapons: Vec<&str> = b.sections["auto_combat"]["weapons"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(toml::Value::as_str)
        .collect();
    assert_eq!(
        weapons,
        ["Frost Bow", "Bone Wand", "Aegis"],
        "in order, once each"
    );
    let kinds: Vec<&str> = rows_of(&b.sections["items"], "assist")
        .iter()
        .map(|r| r["kind"].as_str().unwrap_or("?"))
        .collect();
    assert_eq!(
        kinds,
        ["kit", "kit", "health", "stamina", "mana", "stone", "lockpick", "general"]
    );
    assert!(b.options.contains(&"ItemRules".to_owned()));
    let left: Vec<&str> = b.left_out.iter().map(|l| l.name.as_str()).collect();
    assert!(!left.contains(&"ItemRules") && !left.contains(&"ConsumableRules"));
    // Into the engine: the list is Auto-Combat's weapons list.
    let (s, _) = crate::automation::combat::combat_settings(
        &toml::to_string(&b.sections["auto_combat"]).expect("text"),
    );
    assert_eq!(s.weapons, ["Frost Bow", "Bone Wand", "Aegis"]);
    assert_eq!(s.pets, ["Frost K'nath Essence (50)"]);
}

#[test]
fn rynthai_target_lock_and_targeting_come_in() {
    use pyreal_automation::Ranking;
    let (s, left) = rynth_combat(r#"{"TargetLock": false, "TargetSelection": 0}"#);
    assert!(!s.target_lock);
    assert_eq!(s.ranking, Ranking::Weakest, "its lowest health");
    assert!(left.is_empty(), "{left:?}");
    let (kind, v) = rynth::read(r#"{"TargetSelection": 1, "TargetLock": true}"#).expect("reads");
    let b = rynth::bundle(kind, &v, &dereth());
    assert_eq!(
        b.sections["auto_combat"]["ranking"].as_str(),
        Some("nearest")
    );
    assert_eq!(
        b.sections["auto_combat"]["target_lock"].as_bool(),
        Some(true)
    );
    for (n, ranking) in [(2, Ranking::Farthest), (3, Ranking::LeastTurning)] {
        let (s, left) = rynth_combat(&format!("{{\"TargetSelection\": {n}}}"));
        assert_eq!(s.ranking, ranking);
        assert!(left.is_empty(), "{left:?}");
    }
    let (kind, v) = rynth::read(r#"{"TargetSelection": 4}"#).expect("reads");
    let b = rynth::bundle(kind, &v, &dereth());
    assert!(b.left_out.iter().any(|l| l.name == "TargetSelection"));
}

#[test]
fn rynthai_rule_weapons_come_in_by_name_and_the_unknown_are_listed() {
    use pyreal_automation::WeaponChoice;
    // The profile's own item list names one; the character carries another.
    let (s, left) = rynth_combat(
        r#"{"ItemRules": [{"Id": 1000, "Name": "Frost Bow", "Action": "Weapon"}],
            "MonsterRules": [{"Name": "Default", "WeaponId": 1000},
                {"Name": "Gromnie", "WeaponId": 1000},
                {"Name": "Tusker", "WeaponId": -2147000123},
                {"Name": "Mosswart", "WeaponId": 4242, "PreferredAmmoItemId": 77}]}"#,
    );
    let weapon = |n: &str| s.rules.rule_for(n).weapon.clone();
    assert_eq!(weapon("Gromnie"), WeaponChoice::Named("Frost Bow".into()));
    assert_eq!(weapon("Tusker"), WeaponChoice::Named("Iron Sword".into()));
    assert_eq!(weapon("Mosswart"), WeaponChoice::Default);
    // The Default row's weapon is the one fought with when a rule names none.
    assert_eq!(s.weapon.as_deref(), Some("Frost Bow"));
    assert_eq!(
        s.rules.default_rule().weapon,
        WeaponChoice::Named("Frost Bow".into())
    );
    for n in [
        "WeaponId on 1 monster rule",
        "PreferredAmmoItemId on 1 monster rule",
    ] {
        assert!(left.iter().any(|l| l == n), "{n} in {left:?}");
    }
}

#[test]
fn rynthai_priorities_preferred_damage_and_debuffs_come_in_as_its_monsters_panel_has_them() {
    use pyreal_automation::{Debuff, Style, TOP_PRIORITY};
    let (s, left) = rynth_combat(
        r#"{"MonsterRules": [
            {"Name": "Gromnie", "Priority": 250, "PreferredDamage": "War Magic",
             "Corrosion": true, "GravityWell": true, "Imperil": true, "Fester": true},
            {"Name": "Tusker", "Priority": 5000, "PreferredDamage": "Missile"},
            {"Name": "Mosswart", "PreferredDamage": "Auto"},
            {"Name": "Virindi", "PreferredDamage": "VoidMagic"},
            {"Name": "Default", "PreferredDamage": "melee"}]}"#,
    );
    assert!(left.is_empty(), "{left:?}");
    let gromnie = s.rules.rule_for("Gromnie");
    assert_eq!((gromnie.priority, gromnie.style), (250, Style::War));
    // In the order RynthAi casts them.
    assert_eq!(
        gromnie.debuffs,
        [
            Debuff::Imperil,
            Debuff::Fester,
            Debuff::Gravity,
            Debuff::Corrosion
        ]
    );
    assert_eq!(s.rules.rule_for("Tusker").priority, TOP_PRIORITY);
    assert_eq!(s.rules.rule_for("Tusker").style, Style::Missile);
    assert_eq!(s.rules.rule_for("Virindi").style, Style::Void);
    // A rule that says nothing of it is fought as the Default row says.
    assert_eq!(s.rules.rule_for("Mosswart").style, Style::Auto);
    assert_eq!(s.rules.fought_by("Mosswart").style, Style::Melee);
}

#[test]
fn rynthai_rules_second_vulnerability_comes_in() {
    use pyreal_plugin_api::combat::DamageType;
    let (s, left) = rynth_combat(
        r#"{"MonsterRules": [{"Name": "Gromnie", "ExVuln": "Cold"},
            {"Name": "Tusker", "ExVuln": "None"}, {"Name": "Mosswart", "ExVuln": "Gravel"}]}"#,
    );
    let second = |n: &str| s.rules.rule_for(n).second_vulnerability;
    assert_eq!(second("Gromnie"), Some(DamageType::Cold));
    assert_eq!(second("Tusker"), None);
    assert_eq!(second("Mosswart"), None);
    assert!(
        left.iter().any(|l| l == "ExVuln on 1 monster rule"),
        "{left:?}"
    );
}

#[test]
fn rynthai_off_hand_comes_from_the_default_row_else_its_setting() {
    use pyreal_automation::OffHand;
    let (s, left) = rynth_combat(
        r#"{"OffhandDefault": "Weapon",
            "MonsterRules": [{"Name": "Default", "OffhandId": 0},
                {"Name": "Gromnie", "OffhandId": 4}, {"Name": "Tusker", "OffhandId": 5000}]}"#,
    );
    assert_eq!(s.off_hand, OffHand::Weapon);
    // A rule keeps its own; one naming an item no one names is left out.
    assert_eq!(s.rules.rule_for("Gromnie").off_hand, Some(OffHand::None));
    assert_eq!(s.rules.rule_for("Tusker").off_hand, None);
    assert!(
        left.iter().any(|l| l == "OffhandId on 1 monster rule"),
        "{left:?}"
    );
    // RynthAi's Default row chooses over the setting.
    let (s, left) = rynth_combat(
        r#"{"MonsterRules": [{"Name": "Default", "OffhandId": 2}], "OffhandDefault": "None"}"#,
    );
    assert_eq!(s.off_hand, OffHand::Shield);
    assert!(left.is_empty(), "{left:?}");
    for (id, want) in [(1, OffHand::Auto), (3, OffHand::Weapon), (4, OffHand::None)] {
        let (s, _) = rynth_combat(&format!(r#"[{{"Name": "Default", "OffhandId": {id}}}]"#));
        assert_eq!(s.off_hand, want, "{id}");
    }
}

#[test]
fn rynthai_nav_reach_is_metres_and_corpse_reach_is_converted_from_yards() {
    let read = |json: &str| {
        let (kind, v) = rynth::read(json).expect("reads");
        rynth::bundle(kind, &v, &dereth())
    };
    let b = read(r#"{"FollowNavMin": 4.0, "MonsterRange": 35}"#);
    assert_eq!(b.sections["follow"]["range"].as_float(), Some(4.0));
    assert_eq!(b.sections["hunt"]["arrive"].as_float(), Some(4.0));
    assert_eq!(b.sections["auto_combat"]["range"].as_float(), Some(35.0));
    assert!(b.left_out.is_empty(), "{:?}", b.left_out);
    // The field profiles saved before FollowNavMin meant something else, and was mostly 0.
    let b = read(r#"{"NavCloseStopRange": 0.0}"#);
    assert!(!b.sections.contains_key("follow"), "{:?}", b.sections);
    // Yards; a value up to 1 is in map units of 240 yards, and none is RynthAi's 10.
    for (yards, kept) in [("10", 10.0), ("18.5", 18.5), ("0.05", 12.0), ("0", 10.0)] {
        let b = read(&format!("{{\"CorpseApproachRangeMax\": {yards}}}"));
        assert_eq!(
            b.sections["auto_loot"]["rynth_range_max_yards"].as_float(),
            Some(kept),
            "{yards}"
        );
    }
}

#[test]
fn rynthai_ranges_and_target_counts_come_in_as_metres() {
    let (s, left) = rynth_combat(
        r#"{"MonsterRange": 40, "MonsterDisengageRange": 55, "RingRange": 7.5, "MinRingTargets": 3,
            "BlastRange": 14, "MinBlastTargets": 2, "WallRange": 18, "MinWallTargets": 5}"#,
    );
    assert!(left.is_empty(), "{left:?}");
    assert!((s.range - 40.0).abs() < 0.01 && (s.disengage - 55.0).abs() < 0.01);
    assert!((s.ring_range - 7.5).abs() < 0.01 && (s.blast_range - 14.0).abs() < 0.01);
    assert!((s.wall_range - 18.0).abs() < 0.01);
    assert_eq!((s.ring_targets, s.blast_targets, s.wall_targets), (3, 2, 5));
    // With no blast or wall range RynthAi never counts for them, so Auto-Combat's counts stand.
    let (s, left) = rynth_combat(
        r#"{"BlastRange": 0, "MinBlastTargets": 7, "WallRange": 0, "MinWallTargets": 7,
            "MonsterDisengageRange": 0}"#,
    );
    assert!(left.is_empty(), "{left:?}");
    assert_eq!((s.blast_targets, s.wall_targets), (3, 3));
    assert!(s.disengage.abs() < f32::EPSILON);
    // A range past what RynthAi's own window offers is still carried, up to Pyreal's most.
    let (s, _) = rynth_combat(r#"{"MonsterRange": 150}"#);
    assert!((s.range - 150.0).abs() < 0.01, "{}", s.range);
}

#[test]
fn rynthai_priority_zero_or_less_becomes_minus_one() {
    let (kind, v) = rynth::read(&fixture("files/rynthai-monsters.json")).expect("reads");
    assert_eq!(kind, Kind::RynthMonsters);
    let b = rynth::bundle(kind, &v, &dereth());
    let rules = rows_of(&b.sections["auto_combat"], "monster");
    let p: Vec<(&str, i64)> = rules
        .iter()
        .map(|r| {
            (
                r["name"].as_str().unwrap_or("?"),
                r["priority"].as_integer().unwrap_or(99),
            )
        })
        .collect();
    assert_eq!(
        p,
        [
            ("", 1),
            ("Drudge Slinker", -1),
            ("Gromnie", -1),
            ("Mattekar", 12)
        ]
    );
    assert_eq!(rules[3]["attack"].as_bool(), Some(true));
    assert_eq!(
        rules[3]["spells"].as_bool(),
        Some(false),
        "no shape on casts no attack spell"
    );
    // Its pull-away comes in as the rule's kite.
    assert_eq!(rules[3]["kite"].as_str(), Some("pull"));
    assert!(
        !b.left_out.iter().any(|l| l.name.starts_with("Kite")),
        "{:?}",
        b.left_out
    );
}

#[test]
fn rynthai_settings_bring_rules_lists_and_options_and_name_what_is_left_out() {
    let (kind, v) = rynth::read(&fixture("files/rynthai-settings.json")).expect("reads");
    assert_eq!(kind, Kind::RynthSettings);
    let b = rynth::bundle(kind, &v, &dereth());
    assert_eq!(b.count(Part::Monsters), 3);
    let rules = rows_of(&b.sections["auto_combat"], "monster");
    assert_eq!(
        rules[1]["priority"].as_integer(),
        Some(-1),
        "Banderling Guard at 0 is left alone"
    );
    assert_eq!(b.sections["auto_combat"]["height"].as_str(), Some("low"));
    assert_eq!(
        b.sections["auto_heal"]["health_below"].as_integer(),
        Some(65)
    );
    assert_eq!(
        b.sections["auto_buff"]["rebuff_minutes"].as_integer(),
        Some(4)
    );
    assert_eq!(
        b.sections["auto_loot"]["rynth_loot_from"].as_str(),
        Some("fellowship")
    );
    assert_eq!(
        b.sections["auto_loot"]["rynth_combine_salvage"].as_bool(),
        Some(false)
    );
    // Its blocked consumables and its kept-buffed weapon say nothing of a worn item.
    assert_eq!(rows_of(&b.sections["auto_buff"], "item").len(), 0);
    assert_eq!(
        rows_of(&b.sections["items"], "assist")[0]["kind"].as_str(),
        Some("kit")
    );
    let left: Vec<&str> = b.left_out.iter().map(|l| l.name.as_str()).collect();
    assert!(left.contains(&RYNTH_WINDOWS), "{left:?}");
    assert!(b.switches.iter().any(|(f, _)| *f == BotFeature::Combat));
    assert_eq!(
        rules[2]["shapes"].as_array().map(Vec::len),
        Some(2),
        "Tusker Slave casts bolts and, in a crowd, rings: {rules:?}"
    );
    // The Shop's ledger and buyers are never read.
    assert!(!format!("{:?}", b.sections).contains("Someone"));
}

/// How a file's own window settings are named among what is left out.
const RYNTH_WINDOWS: &str = "RynthAi window, map, radar and chat settings";

#[test]
fn a_whole_rynthai_profile_comes_in_and_no_setting_is_dropped_without_a_word() {
    let text = fixture("files/rynthai-full.json");
    let (kind, v) = rynth::read(&text).expect("reads");
    let b = rynth::bundle(kind, &v, &dereth());
    let left: Vec<&str> = b.left_out.iter().map(|l| l.name.as_str()).collect();
    let mut sorted = left.clone();
    sorted.sort_unstable();
    assert_eq!(sorted, NOT_HERE, "{left:?}");
    // Its switches and the marks this computer keeps.
    let mut on = b.switches.clone();
    on.sort_unstable();
    assert_eq!(
        on,
        [
            (BotFeature::SelfBuff, true),
            (BotFeature::Loot, true),
            (BotFeature::Combat, true),
            (BotFeature::CombatRoute, true),
            (BotFeature::CombatUnattended, true),
        ]
        .into_iter()
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>()
    );
    let marks: BTreeMap<&str, f64> = b.display.iter().copied().collect();
    for (name, want) in [
        ("NavRingThickness", 3.0),
        ("NavLineThickness", 16.0),
        ("NavLabelMode", 2.0),
        ("NavGuideLine", 1.0),
        ("ShowLosLine", 1.0),
    ] {
        assert_eq!(marks.get(name), Some(&want), "{name}");
    }
    use super::bundle::Loaded;
    assert_eq!(
        b.loaded,
        [
            Loaded::Route("Holtburg Loop.nav".into()),
            Loaded::Loot("Keepers.utl".into())
        ]
    );
    // A table by table look at what the others hold.
    for (section, key, want) in [
        ("hunt", "on_login", true),
        ("keep_hunting", "start_on_login", true),
        ("auto_heal", "use_dispel_items", true),
        ("auto_heal", "failsafe_recall", true),
        ("auto_loot", "rynth_unbox_aetheria", true),
        ("auto_loot", "rynth_mana_tapping", true),
        ("crafting", "auto_confirm", true),
        ("crafting", "kits_when_low", true),
        ("diagnostics", "show_casting", true),
        ("diagnostics", "show_progress", false),
        ("auto_trade", "enabled", true),
        ("auto_trade", "auto_accept", true),
        ("auto_vendor", "enabled", true),
        ("auto_vendor", "test_mode", false),
        ("routes", "record_portals", false),
        ("routes", "breadcrumbs", true),
        ("trade_shop", "confirm_each_sale", false),
        ("trade_shop", "notes", false),
        ("trade_shop", "advertise", true),
        ("buff_bot", "enabled", true),
        ("buff_bot", "anyone_may_ask", false),
        ("buff_bot", "allow_allegiance", true),
    ] {
        assert_eq!(
            b.sections[section][key].as_bool(),
            Some(want),
            "{section}.{key}"
        );
    }
    for (section, key, want) in [
        ("auto_loot", "rynth_mana_tap_min", 1200),
        ("auto_loot", "rynth_mana_stones_keep", 7),
        ("crafting", "auto_confirm_percent", 80),
        ("crafting", "kits_below", 3),
        ("crafting", "kits_up_to", 8),
        // RynthAi's old 150 is its 0 of now.
        ("auto_trade", "give_interval_ms", 0),
        ("auto_vendor", "tries", 6),
        ("auto_vendor", "tries_ms", 500),
        ("routes", "portal_pause_ms", 2500),
        ("routes", "breadcrumbs_most", 600),
        ("trade_shop", "pyreals_per_key", 400_000),
        ("trade_shop", "advertise_seconds", 300),
        ("buff_bot", "max_queue", 4),
        ("keep_hunting", "low_tapers", 1000),
    ] {
        assert_eq!(
            b.sections[section][key].as_integer(),
            Some(want),
            "{section}.{key}"
        );
    }
    assert_eq!(b.sections["auto_combat"]["height"].as_str(), Some("high"));
    assert_eq!(
        b.sections["auto_combat"]["sight"]["log"].as_bool(),
        Some(true)
    );
    assert_eq!(b.sections["routes"]["record_spacing"].as_float(), Some(8.0));
    // The Trade Shop reads its own table back, and is not open.
    let shop = crate::automation::trade_shop::ShopSettings::from_table(&b.sections["trade_shop"]);
    assert!(!shop.enabled);
    assert_eq!(shop.listings.len(), 1);
    assert_eq!(
        (shop.listings[0].price, shop.listings[0].stack),
        (50_000, 10)
    );
    // The blacklist goes before every rule, and stands over a rule for a longer name.
    let rules = rows_of(&b.sections["auto_combat"], "monster");
    assert_eq!(rules.len(), 4);
    assert_eq!(rules[0]["name"].as_str(), Some("Olthoi"));
    assert_eq!(rules[0]["match"].as_str(), Some("part"));
    assert_eq!(rules[3]["name"].as_str(), Some("Olthoi Soldier"));
    assert_eq!(rules[3]["priority"].as_integer(), Some(-1));
    // The blacklisted family stands over an extra spell of it.
    let buff = &b.sections["auto_buff"];
    assert_eq!(buff["extra"], vec!["Defender"].into());
    assert_eq!(buff["skip"], vec!["Focus Self", "Blood Drinker"].into());
    // Nobody else's words: the shop's ledger.
    let all = format!("{b:?}");
    assert!(!all.contains("Someone Else") && !all.contains("thanks"));
    // Each field alone comes in or is named, but for the quiet ones.
    let mut quiet = Vec::new();
    for (name, value) in v.as_object().expect("a profile") {
        let one = serde_json::json!({ name: value });
        let b = rynth::bundle(kind, &one, &dereth());
        let said = !b.options.is_empty()
            || !b.sections.is_empty()
            || !b.left_out.is_empty()
            || !b.loaded.is_empty();
        if !said {
            quiet.push(name.as_str());
        }
    }
    assert_eq!(quiet, QUIET);
}

/// What the whole profile names as left out.
const NOT_HERE: [&str; 36] = [
    "AllowMetaKeystrokes",
    "BuffShield",
    "DayNightBox",
    "Elixir of Testing in CustomBuffItems",
    "EnableFPSLimit",
    "EnableMeta",
    "EnableVaultedDungeons",
    "Family 161 in BlacklistedBuffFamilies",
    "FastBuffChain",
    "ItemInfoSettings",
    "MetaDebug",
    "NavHeightOffset",
    "NavMaxDetourAttempts",
    "NavOffTrackYards",
    "NavRecoveryEnabled",
    "NavRingStyle",
    "NavSlopeSink",
    "NavTier1TurnSpeed",
    "PetRefillWhileManual",
    "PreferDualWield",
    "ResumeMetaOnReload",
    RYNTH_WINDOWS,
    "SalvageAddDelayFastMs",
    "SalvageAddDelayFirstMs",
    "SalvageOpenDelayFastMs",
    "SalvageOpenDelayFirstMs",
    "SalvageResultDelayFastMs",
    "SalvageResultDelayFirstMs",
    "SalvageSalvageDelayMs",
    "ShowNoComponentsWarning",
    "ShowTargetStaminaMana",
    "Spell 999999 in ExtraBuffSpellIds",
    "TargetFPSBackground",
    "TargetFPSFocused",
    "TrackMobLocations",
    "UseNativeAttack",
];

/// The whole profile's fields that say nothing on their own: the ones RynthAi never reads, its own
/// setup, the empty ones and those read beside another.
const QUIET: [&str; 41] = [
    "AdvancedOptions",
    "AmmoRules",
    "BlockedBuffItems",
    "BuffRules",
    "CurrentBuffProfilePath",
    "CurrentMetaPath",
    "DunPatrolWallOneMetre",
    "EmbeddedNavs",
    "FeatureServerNames",
    "FirstRunSetupDone",
    "ForceServerFeatures",
    "HandlerRingEvade",
    "HealOthersAt",
    "InfuseOthersAt",
    "LootClosingDelayMs",
    "LootInterItemDelayMs",
    "LootJumpHeight",
    "MChargesWhenOff",
    "MacroSettingsIdx",
    "MaxMonRange",
    "MetaRules",
    "MetaUnsaved",
    "MinBlastTargets",
    "MinWallTargets",
    "MineOnly",
    "MissileCraftAmmoThreshold",
    "MovementMode",
    "NavShortcutYards",
    "PetElement",
    "RebuffIdleMarginMinutes",
    "RestamOthersAt",
    "ShowEditor",
    "ShowTerrainPassability",
    "T11ItemAugsOverride",
    "T2DistanceTo",
    "T2MaxLandblocks",
    "T2MaxRangeYd",
    "T2ReissueMs",
    "T2Speed",
    "T2WalkWithinYd",
    "YieldToVTank",
];

#[test]
fn rynthais_window_marks_are_held_in_their_range() {
    let read = |json: &str| {
        let (kind, v) = rynth::read(json).expect("reads");
        rynth::bundle(kind, &v, &dereth()).display
    };
    assert_eq!(
        read(r#"{"NavLabelMode": 9}"#),
        [("NavLabelMode", 0.0)],
        "a number RynthAi has no labels for"
    );
    assert_eq!(
        read(r#"{"NavRingThickness": -4}"#),
        [("NavRingThickness", 1.0)]
    );
    assert_eq!(read(r#"{"NavGuideLine": "x"}"#), []);
}

#[test]
fn a_long_monster_blacklist_is_refused_whole() {
    let names: Vec<String> = (0..1001).map(|n| format!("Monster {n}")).collect();
    let v = serde_json::json!({ "MonsterNameBlacklist": names });
    let b = rynth::bundle(Kind::RynthSettings, &v, &dereth());
    assert!(b.sections.is_empty());
    assert_eq!(b.left_out[0].name, "MonsterNameBlacklist");
}

#[test]
fn rynthai_buff_lists_and_switches_come_in_by_their_meaning() {
    let read = |json: &str| {
        let (kind, v) = rynth::read(json).expect("reads");
        rynth::bundle(kind, &v, &dereth())
    };
    let b = read(
        r#"{"DisabledBuffs": ["Bludgeoning Bane", "Focus Self"],
            "BlockedBuffItems": ["Blue Gem"],
            "ItemRules": [
                {"Name": "Twin Ward Bow", "Action": "Weapon", "KeepBuffed": true},
                {"Name": "Old Axe", "Action": "Weapon", "KeepBuffed": false},
                {"Name": "Buckler", "Action": "Shield", "KeepBuffed": true},
                {"Name": "Aegis", "Action": "Shield", "KeepBuffed": false}],
            "CastBuffsOverItemBuffs": true, "RebuffWhenIdle": false,
            "RebuffTopOffSecondsRemaining": 1500,
            "RebuffSecondsRemaining": 300, "RebuffIdleMarginMinutes": 2}"#,
    );
    let buff = &b.sections["auto_buff"];
    let (s, why) = crate::automation::buff_settings(&toml::to_string(buff).expect("text"));
    assert_eq!(why, None);
    assert_eq!(s.skip, ["Bludgeon Bane", "Focus Self"]);
    // Only a shield marked No buff is an item to leave alone.
    assert_eq!(
        s.buffed,
        [pyreal_automation::BuffedItem {
            name: Some("Aegis".into()),
            never: true,
            ..pyreal_automation::BuffedItem::default()
        }]
    );
    assert!(s.cast_over_item_buffs);
    assert_eq!(s.refresh_under, std::time::Duration::from_secs(25 * 60));
    // Rebuff When Idle off: no earlier line between fights.
    assert_eq!(s.idle_top_up, std::time::Duration::ZERO);
    let left: Vec<&str> = b.left_out.iter().map(|l| l.name.as_str()).collect();
    assert!(left.contains(&"BlockedBuffItems"), "{left:?}");
    for n in ["RebuffWhenIdle", "RebuffIdleMarginMinutes", "ItemRules"] {
        assert!(!left.contains(&n), "{n} in {left:?}");
    }
    // On: the rebuff line and the margin on it.
    let idle = |json: &str| read(json).sections["auto_buff"]["idle_minutes"].as_integer();
    assert_eq!(
        idle(
            r#"{"RebuffWhenIdle": true, "RebuffSecondsRemaining": 300, "RebuffIdleMarginMinutes": 5}"#
        ),
        Some(10)
    );
    assert_eq!(idle(r#"{"RebuffWhenIdle": true}"#), Some(7));
    // Off: the margin is kept for when it is turned on.
    let off = read(r#"{"RebuffWhenIdle": false, "RebuffIdleMarginMinutes": 6}"#);
    assert_eq!(
        off.sections["auto_buff"]["idle_margin_minutes"].as_integer(),
        Some(6)
    );
    let b = read(r#"{"BlockedBuffItems": [], "CastBuffsOverItemBuffs": false}"#);
    assert!(b.left_out.is_empty(), "{:?}", b.left_out);
}

#[test]
fn a_vtank_profile_with_idle_topoff_off_leaves_rebuff_when_idle_off() {
    let read = |on: &str| {
        let text = format!(
            "1\r\nSettings\r\n2\r\nSetting\r\nValue\r\ny\r\nn\r\n3\r\n\
             s\r\nIdleBuffTopoff\r\nb\r\n{on}\r\n\
             s\r\nIdleBuffTopoffTimeSeconds\r\ni\r\n1200\r\n\
             s\r\nRebuffTimeRemainingSeconds\r\ni\r\n300\r\n"
        );
        usd::bundle(&usd::read(&text).expect("reads"), &dereth())
    };
    let b = read("True");
    assert_eq!(
        b.sections["auto_buff"]["idle_minutes"].as_integer(),
        Some(20)
    );
    let b = read("False");
    let buff = &b.sections["auto_buff"];
    assert_eq!(buff["idle_minutes"].as_integer(), Some(0));
    assert_eq!(buff["rebuff_minutes"].as_integer(), Some(5));
    // Kept for when it is turned on.
    assert_eq!(buff["idle_margin_minutes"].as_integer(), Some(15));
    assert!(b.left_out.is_empty(), "{:?}", b.left_out);
}

#[test]
fn a_vtank_profile_that_loots_all_corpses_comes_in_as_all_corpses() {
    let from = |rows: [(&str, &str); 2]| {
        let mut text = "1\r\nSettings\r\n2\r\nSetting\r\nValue\r\ny\r\nn\r\n2\r\n".to_owned();
        for (name, on) in rows {
            text.push_str(&format!("s\r\n{name}\r\nb\r\n{on}\r\n"));
        }
        let b = usd::bundle(&usd::read(&text).expect("reads"), &dereth());
        assert!(b.left_out.is_empty(), "{:?}", b.left_out);
        b.sections["auto_loot"]["rynth_loot_from"]
            .as_str()
            .map(str::to_owned)
    };
    for (all, fellows, want) in [
        ("True", "False", "all corpses"),
        ("True", "True", "all corpses"),
        ("False", "True", "fellowship"),
        ("False", "False", "my kills"),
    ] {
        let rows = [("LootAllCorpses", all), ("LootFellowCorpses", fellows)];
        assert_eq!(from(rows).as_deref(), Some(want), "{rows:?}");
        assert_eq!(from([rows[1], rows[0]]).as_deref(), Some(want), "{rows:?}");
    }
}

#[test]
fn a_vtank_profiles_nav_close_stop_range_is_the_nav_point_reach_too() {
    // 0.0125 map units: 3 m.
    let text = "1\r\nSettings\r\n2\r\nSetting\r\nValue\r\ny\r\nn\r\n1\r\n\
                s\r\nNavCloseStopRange\r\nd\r\n0.0125\r\n";
    let b = usd::bundle(&usd::read(text).expect("reads"), &dereth());
    let reach = |section: &str, key: &str| {
        b.sections
            .get(section)
            .and_then(|t| t.get(key))
            .and_then(toml::Value::as_float)
    };
    assert_eq!(reach("follow", "range"), Some(3.0));
    assert_eq!(reach("hunt", "arrive"), Some(3.0));
}

#[test]
fn rynthai_sight_debuff_swap_and_blacklist_settings_come_in() {
    let (kind, v) = rynth::read(
        r#"{"EnableRaycasting": false, "UseArcs": false, "BowArcVelocity": 30,
            "CrossbowArcVelocity": 90, "AtlatlArcVelocity": 20, "MagicArcVelocity": 25,
            "MissileArcClearance": 1.2, "MeleeThroughWalls": false,
            "DebuffAllBeforeAttacking": true, "DebuffsOnly": true, "VulnedFirst": true, "WeaponSwapMinGainPct": 35,
            "BlacklistAttempts": 4, "BlacklistCastSettleMs": 2000, "BlacklistTimeoutSec": 45,
            "PetElement": "Electric", "SlayerMatchesElement": true,
            "FastWeaponSwapOn": false, "WeaponSwapsPerMinute": 6, "DebuffWithWandInMelee": false,
            "DebuffWandSkipWhenHit": false,
            "WieldUnlistedWandWhenNoneListed": false}"#,
    )
    .expect("reads");
    let b = rynth::bundle(kind, &v, &dereth());
    assert!(b.left_out.is_empty(), "{:?}", b.left_out);
    let combat = &b.sections["auto_combat"];
    let sight = combat["sight"].as_table().expect("a sight table");
    assert_eq!(sight["check"].as_bool(), Some(false));
    assert_eq!(sight["missile_arcs"].as_bool(), Some(false));
    assert_eq!(sight["melee_through_walls"].as_bool(), Some(false));
    assert_eq!(sight["bow"].as_float(), Some(30.0));
    assert_eq!(
        sight["crossbow"].as_float(),
        Some(80.0),
        "kept within reach"
    );
    assert_eq!(sight["thrown"].as_float(), Some(20.0));
    assert_eq!(
        sight["arc_spell"].as_float(),
        Some(40.0),
        "the old default moved on"
    );
    assert_eq!(sight["arrow_height"].as_float(), Some(1.2));
    assert_eq!(combat["debuff_all"].as_bool(), Some(true));
    assert_eq!(combat["debuffs_only"].as_bool(), Some(true));
    assert_eq!(combat["vulned_first"].as_bool(), Some(true));
    assert_eq!(combat["swap_gain_percent"].as_integer(), Some(35));
    assert_eq!(combat["tries"].as_integer(), Some(4));
    assert_eq!(combat["attack_settle_ms"].as_integer(), Some(2000));
    assert_eq!(combat["unreached_seconds"].as_integer(), Some(45));
    assert_eq!(combat["summons"]["element"].as_str(), Some("lightning"));
    assert_eq!(combat["slayer_element"].as_bool(), Some(true));
    assert_eq!(combat["unlisted_casters"].as_bool(), Some(false));
    assert_eq!(combat["fast_swap"].as_bool(), Some(false));
    assert_eq!(combat["swaps_per_minute"].as_integer(), Some(6));
    // And Auto-Combat reads them back.
    let text = toml::to_string(&toml::Value::Table(combat.clone())).expect("written");
    let (s, problem) = crate::automation::combat::combat_settings(&text);
    assert!(problem.is_none(), "{problem:?}");
    assert!(!s.sight.on && !s.sight.melee_through_walls && s.debuff_all);
    assert!(s.slayer_element && !s.unlisted_casters);
    assert!(!s.fast_swap && !s.debuff_swap && !s.debuff_swap_unhit);
    assert_eq!(s.swaps_per_minute, 6);
    assert_eq!(s.tries, 4);
}

#[test]
fn rynthai_height_target_lock_and_timeouts_come_in_by_their_meaning() {
    let read = |json: &str| {
        let (kind, v) = rynth::read(json).expect("reads");
        rynth::bundle(kind, &v, &dereth())
    };
    let height = |n: i64| {
        read(&format!("{{\"MeleeAttackHeight\": {n}}}")).sections["auto_combat"]["height"]
            .as_str()
            .map(str::to_owned)
    };
    assert_eq!(height(0).as_deref(), Some("low"));
    assert_eq!(height(1).as_deref(), Some("medium"));
    assert_eq!(height(2).as_deref(), Some("high"));
    let b = read(
        r#"{"TargetLock": true, "FightSelectedTarget": false, "BlacklistTimeoutSec": 30,
            "TargetNoProgressTimeoutSec": 120}"#,
    );
    let combat = &b.sections["auto_combat"];
    assert_eq!(
        combat["selected_first"].as_bool(),
        Some(false),
        "from FightSelectedTarget"
    );
    assert_eq!(combat["give_up_seconds"].as_integer(), Some(120));
    assert_eq!(combat["target_lock"].as_bool(), Some(true));
    assert_eq!(combat["unreached_seconds"].as_integer(), Some(30));
    // RynthAi's 0 turns the no-progress timeout off, as it does here.
    let b = read(r#"{"TargetNoProgressTimeoutSec": 0}"#);
    assert_eq!(
        b.sections["auto_combat"]["give_up_seconds"].as_integer(),
        Some(0)
    );
    assert!(b.left_out.is_empty());
}

#[test]
fn rynthai_top_off_emergency_and_stamina_to_health_lines_come_into_auto_heal() {
    let (kind, v) = rynth::read(
        r#"{"TopOffHP": 95, "TopOffStam": 90, "TopOffMana": 85, "EmergencyHealAt": 30,
            "StaminaToHealthAt": 40, "StaminaToHealthMinStamina": 20, "RestamTo": 70}"#,
    )
    .expect("reads");
    let b = rynth::bundle(kind, &v, &dereth());
    let heal = &b.sections["auto_heal"];
    for (key, want) in [
        ("health_idle_below", 95),
        ("stamina_idle_below", 90),
        ("mana_idle_below", 85),
        ("health_emergency_below", 30),
        ("stamina_to_health_below", 40),
        ("stamina_to_health_stamina", 20),
        ("restam_to", 70),
    ] {
        assert_eq!(heal[key].as_integer(), Some(want), "{key}");
    }
    assert!(b.left_out.is_empty(), "{:?}", b.left_out);
}

#[test]
fn rynthai_settings_it_never_reads_itself_are_neither_carried_nor_listed() {
    let (kind, v) = rynth::read(
        r#"{"MChargesWhenOff": true, "T2Speed": 1.0, "MineOnly": true,
            "AmmoRules": [], "MacroSettingsIdx": 1, "WindowX": 3}"#,
    )
    .expect("reads");
    let b = rynth::bundle(kind, &v, &dereth());
    let left: Vec<&str> = b.left_out.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(left, [RYNTH_WINDOWS]);
    assert!(b.sections.is_empty(), "{:?}", b.sections);
}

#[test]
fn rynthai_kit_modes_and_field_rations_come_in() {
    let (kind, v) = rynth::read(
        r#"{"UseKitsInMagicMode": false, "PeaceModeForKits": true, "MakeRationsBelow": 12}"#,
    )
    .expect("reads");
    let b = rynth::bundle(kind, &v, &dereth());
    assert!(b.left_out.is_empty(), "{:?}", b.left_out);
    let heal = &b.sections["auto_heal"];
    assert_eq!(heal["kits_in_magic"].as_bool(), Some(false));
    assert_eq!(heal["peace_for_kits"].as_bool(), Some(true));
    assert_eq!(
        b.sections["auto_buff"]["make_rations_below"].as_integer(),
        Some(12)
    );
}

#[test]
fn rynthai_heal_others_comes_into_auto_heal_with_its_switch() {
    let (kind, v) = rynth::read(
        r#"{"HealOthersOn": false, "HealOthersAt": 50, "RestamOthersAt": 10,
            "InfuseOthersAt": 15, "HealOthersRange": 300, "InfuseOthersMinOwnMana": 40,
            "HealOthersTo": 80, "RestamOthersTo": 0, "InfuseOthersTo": 60}"#,
    )
    .expect("reads");
    let b = rynth::bundle(kind, &v, &dereth());
    assert!(b.left_out.is_empty(), "{:?}", b.left_out);
    let heal = &b.sections["auto_heal"];
    let (s, why) = crate::automation::heal_settings(&toml::to_string(heal).expect("text"));
    assert!(why.is_none());
    assert!(!s.heal_others);
    assert_eq!(
        (
            s.health_others_below,
            s.stamina_others_below,
            s.mana_others_below,
            s.others_range,
            s.infuse_own_mana_above
        ),
        (50, 10, 15, 200, 40)
    );
    assert_eq!(
        (s.health_others_to, s.stamina_others_to, s.mana_others_to),
        (80, 0, 60)
    );
}

#[test]
fn rynthai_helper_lines_stay_out_and_recovery_retry_comes_into_auto_heal() {
    // A RynthAi without Heal Others' switch kept these percents but never acted on them.
    let (kind, v) = rynth::read(
        r#"{"HealOthersAt": 50, "RestamOthersAt": 10, "InfuseOthersAt": 15,
            "RecoveryRetryMs": 200}"#,
    )
    .expect("reads");
    let b = rynth::bundle(kind, &v, &dereth());
    let heal = &b.sections["auto_heal"];
    for key in [
        "health_others_below",
        "stamina_others_below",
        "mana_others_below",
    ] {
        assert!(heal.get(key).is_none(), "{key}");
    }
    // Pyreal casts at most once a second.
    assert_eq!(heal["recovery_retry_ms"].as_integer(), Some(1000));
    assert!(b.left_out.is_empty(), "{:?}", b.left_out);
    let (s, why) = crate::automation::heal_settings(&toml::to_string(heal).expect("text"));
    assert!(why.is_none());
    assert!(!s.heal_others);
    assert_eq!(
        (
            s.health_others_below,
            s.stamina_others_below,
            s.mana_others_below,
            s.recovery_retry_ms
        ),
        (50, 10, 10, 1000)
    );
    let (kind, v) = rynth::read(r#"{"RecoveryRetryMs": 3500}"#).expect("reads");
    let b = rynth::bundle(kind, &v, &dereth());
    assert_eq!(
        b.sections["auto_heal"]["recovery_retry_ms"].as_integer(),
        Some(3500)
    );
}

#[test]
fn rynthai_use_potions_and_failsafe_recall_come_into_auto_heal() {
    let (kind, v) =
        rynth::read(r#"{"UsePotions": false, "HpFailsafeRecallOptIn": true}"#).expect("reads");
    let b = rynth::bundle(kind, &v, &dereth());
    assert!(b.left_out.is_empty(), "{:?}", b.left_out);
    let heal = &b.sections["auto_heal"];
    assert_eq!(heal["use_potions"].as_bool(), Some(false));
    assert_eq!(heal["failsafe_recall"].as_bool(), Some(true));
    let (s, why) = crate::automation::heal_settings(&toml::to_string(heal).expect("text"));
    assert!(why.is_none());
    assert!(!s.use_potions && s.failsafe_recall);
}

#[test]
fn rynthai_loot_ownership_sets_auto_loots_loot_from() {
    use pyreal_automation::LootFrom;
    for (ownership, from) in [
        (0, LootFrom::MyKills),
        (1, LootFrom::Fellowship),
        (2, LootFrom::AllCorpses),
    ] {
        let (kind, v) = rynth::read(&format!("{{\"LootOwnership\": {ownership}}}")).expect("reads");
        let b = rynth::bundle(kind, &v, &dereth());
        let loot = &b.sections["auto_loot"];
        let (s, problems) =
            crate::automation::inventory::rynth_settings(&toml::to_string(loot).expect("text"));
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(s.loot_from, from, "{ownership}");
    }
}

#[test]
fn rynthai_settings_with_a_row_here_come_in() {
    use pyreal_automation::combat::EnvResponse;
    let (kind, v) = rynth::read(
        r#"{"CorpseApproachRangeMin": 3.5, "WalkToCorpseMin": false, "LootOnlyRareCorpses": true,
            "LootOwnCorpse": false, "BoostLootPriority": true, "LootOpenRetryMs": 2000,
            "LootCorpseTimeoutMs": 9000, "LootEmptyCorpseMs": 400, "LootContentSettleMs": 200,
            "LootAssessWindowMs": 500, "LootRetryTimeoutMs": 700, "StopLootingWhenPackFull": false,
            "ReadUnknownScrolls": false, "CombineBagsDuringSalvage": false, "LootMode": 1,
            "EnableGroundLoot": true, "LootNearbyChests": true, "LootJumpEnabled": true,
            "LootByNames": "Pyreal; Gem", "LootByNameRadius": 45, "ChestRelockWaitSec": 90,
            "EnableAutocram": true, "EnableAutostack": false, "UnboxAetheriaWhenIdle": false,
            "OutdoorHuntRange": 120.0, "OutdoorHuntRadius": 0, "OutdoorHuntPick": 2,
            "OutdoorHuntRoam": false, "HuntOnLogin": false, "PatrolOnLogin": false,
            "EscapeHazards": false, "StopMacroOnNoComponents": true, "StopMacroWhenPackFull": true,
            "EmergencyHealAt": 30, "EmergencyHealOn": false, "StaminaToHealthAt": 40,
            "StaminaToHealthOn": false, "MissileEnvironmentResponse": 1,
            "MagicEnvironmentResponse": 3, "EnvironmentImpactLimit": 4,
            "EnvironmentImpactWindowSec": 30, "EnvironmentApproachMeters": 8,
            "EnvironmentMinDistance": 5, "EnvironmentSkipSec": 60}"#,
    )
    .expect("reads");
    let b = rynth::bundle(kind, &v, &dereth());
    assert!(b.left_out.is_empty(), "{:?}", b.left_out);
    let text = |t: &str| toml::to_string(&b.sections[t]).expect("text");
    let (loot, problems) = crate::automation::inventory::rynth_settings(&text("auto_loot"));
    assert!(problems.is_empty(), "{problems:?}");
    assert!((loot.range_min_yards - 3.5).abs() < 1e-3);
    assert!(!loot.walk_to_corpse_min && loot.only_rare_corpses && !loot.own_corpse && loot.boost);
    assert_eq!(
        [
            loot.open_retry,
            loot.corpse_timeout,
            loot.empty_corpse,
            loot.content_settle,
            loot.assess_window,
            loot.retry_timeout
        ]
        .map(|d| d.as_millis()),
        [2000, 9000, 400, 200, 500, 700]
    );
    assert!(!loot.stop_when_pack_full && !loot.read_unknown_scrolls);
    assert!(!loot.combine_during_salvage && loot.rares_mode && loot.ground_loot);
    assert!(loot.nearby_chests && loot.jump_loot && loot.auto_cram && !loot.auto_stack);
    assert!(loot.loot_names.contains("Pyreal") && loot.loot_names.contains("Gem"));
    assert!((loot.loot_name_radius_yards - 45.0).abs() < 1e-3);
    assert_eq!(loot.chest_relock_seconds, 90);
    let (hunt, why) = crate::automation::hunt::where_to_hunt(&text("hunt"));
    assert_eq!(why, None);
    assert_eq!((hunt.range, hunt.radius, hunt.roam), (120, 0, false));
    assert_eq!(hunt.pick.word(), "experience");
    let (safe, why) = crate::automation::away::stay_safe(&text("keep_hunting"));
    assert_eq!(why, None);
    assert!(!safe.escape_hazards && safe.components_stop && safe.pack_full_stops);
    // A line switched off in RynthAi is 0 here.
    let heal = &b.sections["auto_heal"];
    assert_eq!(heal["health_emergency_below"].as_integer(), Some(0));
    assert_eq!(heal["stamina_to_health_below"].as_integer(), Some(0));
    let env = &b.sections["auto_combat"]["environment"];
    assert_eq!(env["missile"].as_str(), Some(EnvResponse::Closer.key()));
    assert_eq!(
        env["magic"].as_str(),
        Some(EnvResponse::CloserThenNew.key())
    );
    for (key, n) in [
        ("hits", 4),
        ("window_seconds", 30),
        ("step_metres", 8),
        ("closest_metres", 5),
        ("skip_seconds", 60),
    ] {
        assert_eq!(env[key].as_integer(), Some(n), "{key}");
    }
    // What acts on its own comes in as saved, and what has no setting is named.
    let (kind, v) = rynth::read(
        r#"{"HuntOnLogin": true, "AutoVendorEnabled": true, "KeepHuntingAfterDeath": true,
            "UseNativeAttack": true}"#,
    )
    .expect("reads");
    let b = rynth::bundle(kind, &v, &dereth());
    assert_eq!(b.sections["hunt"]["on_login"].as_bool(), Some(true));
    assert_eq!(b.sections["auto_vendor"]["enabled"].as_bool(), Some(true));
    assert_eq!(b.switches, [(BotFeature::CombatUnattended, true)]);
    assert_eq!(b.left_out.len(), 1);
    assert_eq!(b.left_out[0].name, "UseNativeAttack");
    assert!(b.left_out[0].why.contains("does not support"));
}

#[test]
fn rynthai_death_and_recall_settings_come_into_staying_safe() {
    let (kind, v) = rynth::read(
        r#"{"StopMacroOnDeath": false, "DeathRecallMode": 2, "DeathRecallSpellId": 48,
            "DeathRecallItem": " Portal Recall Gem ", "LowCompsRecall": true,
            "LowCompsTaperMin": 12, "LowCompsScarabMin": 3}"#,
    )
    .expect("reads");
    let b = rynth::bundle(kind, &v, &dereth());
    let safe = &b.sections["keep_hunting"];
    assert_eq!(safe["after_death"].as_str(), Some("leave_corpse"));
    assert_eq!(safe["recall_after_death"].as_str(), Some("item"));
    assert_eq!(safe["recall_spell"].as_integer(), Some(48));
    assert_eq!(safe["recall_item"].as_str(), Some("Portal Recall Gem"));
    assert_eq!(safe["recall_low_components"].as_bool(), Some(true));
    assert_eq!(safe["low_tapers"].as_integer(), Some(12));
    assert_eq!(safe["low_scarabs"].as_integer(), Some(3));
    let (r, why) = crate::automation::recall::settings(&toml::to_string(safe).expect("text"));
    assert_eq!(why, None);
    assert_eq!(
        r.after_death,
        crate::automation::recall::Way::Item("Portal Recall Gem".into())
    );
    let (kind, v) =
        rynth::read(r#"{"StopMacroOnDeath": true, "DeathRecallMode": 1}"#).expect("reads");
    let b = rynth::bundle(kind, &v, &dereth());
    assert_eq!(
        b.sections["keep_hunting"]["after_death"].as_str(),
        Some("stop")
    );
    assert_eq!(
        b.sections["keep_hunting"]["recall_after_death"].as_str(),
        Some("spell")
    );
}

#[test]
fn rynthais_corpse_and_leave_game_choices_come_into_staying_safe() {
    use crate::automation::away::{stay_safe, AfterDeath};
    let read = |json: &str| {
        let (kind, v) = rynth::read(json).expect("reads");
        let b = rynth::bundle(kind, &v, &dereth());
        assert!(b.left_out.is_empty(), "{:?}", b.left_out);
        let text = toml::to_string(&b.sections["keep_hunting"]).expect("text");
        let (s, why) = stay_safe(&text);
        assert_eq!(why, None);
        (s.after_death, s.log_out_minutes, s.close_game)
    };
    for (json, want) in [
        (
            r#"{"TravelToOwnCorpse": true, "LeaveGameOnDeath": 0}"#,
            (AfterDeath::GoBack, 0, false),
        ),
        (
            r#"{"TravelToOwnCorpse": false}"#,
            (AfterDeath::LeaveCorpse, 0, false),
        ),
        (
            r#"{"TravelToOwnCorpse": true, "StopMacroOnDeath": true}"#,
            (AfterDeath::Stop, 0, false),
        ),
        (r#"{"LeaveGameOnDeath": 1}"#, (AfterDeath::Stop, 1, false)),
        (r#"{"LeaveGameOnDeath": 7}"#, (AfterDeath::Stop, 1, true)),
    ] {
        assert_eq!(read(json), want, "{json}");
    }
}

#[test]
fn vtank_top_off_lines_and_stop_on_death_come_in() {
    let u = usd::Usd {
        tables: vec![(
            "Settings".into(),
            usd::Table {
                columns: vec!["Setting".into(), "Value".into()],
                rows: vec![
                    vec![
                        usd::Cell::Str("StopMacroOnDeath".into()),
                        usd::Cell::Bool(true),
                    ],
                    vec![
                        usd::Cell::Str("Recharge-NoTarg-HitP".into()),
                        usd::Cell::Int(90),
                    ],
                    vec![
                        usd::Cell::Str("Recharge-NoTarg-Mana".into()),
                        usd::Cell::Num(0.6),
                    ],
                ],
            },
        )],
    };
    let b = usd::bundle(&u, &dereth());
    assert_eq!(
        b.sections["auto_heal"]["health_idle_below"].as_integer(),
        Some(90)
    );
    assert_eq!(
        b.sections["auto_heal"]["mana_idle_below"].as_integer(),
        Some(60)
    );
    assert_eq!(
        b.sections["keep_hunting"]["after_death"].as_str(),
        Some("stop")
    );
}

/// A VTank profile of these options alone: the type and the value of each.
fn vtank_options(rows: &[(&str, &str, &str)]) -> super::bundle::Bundle {
    let mut text = format!(
        "1\r\nSettings\r\n2\r\nSetting\r\nValue\r\ny\r\nn\r\n{}\r\n",
        rows.len()
    );
    for (name, tag, value) in rows {
        text.push_str(&format!("s\r\n{name}\r\n{tag}\r\n{value}\r\n"));
    }
    usd::bundle(&usd::read(&text).expect("reads"), &dereth())
}

#[test]
fn every_vtank_option_pyreal_has_a_setting_for_comes_in_by_its_meaning() {
    let b = vtank_options(&[
        ("ApproachDistance", "d", "0.025"),
        ("RingDistance", "d", "0.025"),
        ("MinimumRingTargets", "i", "3"),
        ("TargetLock", "b", "False"),
        ("TargetSelectMethod", "i", "2"),
        ("IdlePeaceMode", "b", "False"),
        ("UseRecklessness", "b", "True"),
        ("DebuffEachFirst", "i", "3"),
        ("BlacklistMonsterAttemptCount", "i", "5"),
        ("BlacklistMonsterTimeoutSeconds", "i", "45"),
        ("AutoAttackPower", "b", "True"),
        ("UseArcs", "i", "0"),
        ("SummonPets", "b", "True"),
        ("PetCustomRange", "d", "0.05"),
        ("CastDispelSelf", "b", "True"),
        ("UseDispelItems", "b", "True"),
        ("UseKitsInMagicMode", "b", "False"),
        ("GoToPeaceModeToUseKits", "b", "True"),
        ("DoHelp", "b", "True"),
        ("Recharge-Helper-HitP", "i", "45"),
        ("Recharge-Helper-Stam", "i", "25"),
        ("Recharge-Helper-Mana", "i", "15"),
        ("CorpseApproachRange-Min", "d", "0.0125"),
        ("AutoCram", "b", "True"),
        ("AutoStack", "b", "False"),
        ("ReadUnknownScrolls", "b", "False"),
        ("LootOnlyRareCorpses", "b", "True"),
        ("LootPriorityBoost", "b", "True"),
        ("ManaStoneLootCount", "i", "9"),
        ("ManaTankMinimumMana", "i", "3000"),
        ("ManaChargesWhenOff", "b", "False"),
        ("AutoFellowManagement", "b", "True"),
        ("OpenDoors", "b", "True"),
        ("DoorOpenRange", "d", "0.025"),
        ("NavPriorityBoost", "b", "True"),
        ("EnableBuffing", "b", "True"),
        ("EnableNav", "b", "False"),
        ("EnableMeta", "b", "False"),
    ]);
    assert!(b.left_out.is_empty(), "{:?}", b.left_out);
    assert_eq!(
        b.switches,
        [
            (BotFeature::SelfBuff, true),
            (BotFeature::CombatRoute, false)
        ]
    );
    let text = |t: &str| toml::to_string(&b.sections[t]).expect("text");
    let (s, why) = crate::automation::combat::combat_settings(&text("auto_combat"));
    assert!(why.is_none(), "{why:?}");
    // Map units are 240 meters each.
    assert!((s.approach - 6.0).abs() < 1e-3 && (s.ring_range - 6.0).abs() < 1e-3);
    assert_eq!((s.ring_targets, s.tries), (3, 5));
    assert!(!s.target_lock && !s.peace_when_idle && s.use_recklessness && s.debuff_all);
    assert_eq!(s.leave_unreached.as_secs(), 45);
    assert_eq!(s.ranking.key(), "least_turning");
    assert_eq!(b.sections["auto_combat"]["power"].as_str(), Some("auto"));
    assert_eq!(
        b.sections["auto_combat"]["missile_power"].as_str(),
        Some("auto")
    );
    assert!(!s.sight.missile_arcs && s.summon);
    assert!((s.pet_range - 12.0).abs() < 1e-3);
    let (h, why) = crate::automation::heal_settings(&text("auto_heal"));
    assert_eq!(why, None);
    assert!(h.cast_dispel_self && h.use_dispel_items);
    let heal = &b.sections["auto_heal"];
    for (key, want) in [
        ("health_others_below", 45),
        ("stamina_others_below", 25),
        ("mana_others_below", 15),
    ] {
        assert_eq!(heal[key].as_integer(), Some(want), "{key}");
    }
    for (key, want) in [
        ("kits_in_magic", false),
        ("peace_for_kits", true),
        ("heal_others", true),
    ] {
        assert_eq!(heal[key].as_bool(), Some(want), "{key}");
    }
    let (loot, problems) = crate::automation::inventory::rynth_settings(&text("auto_loot"));
    assert!(problems.is_empty(), "{problems:?}");
    // 3 meters, as the looter's yards.
    assert!((loot.range_min_yards - 3.28).abs() < 1e-3);
    assert!(loot.auto_cram && !loot.auto_stack && !loot.read_unknown_scrolls);
    assert!(loot.only_rare_corpses && loot.boost && !loot.mana_tap_macro_off);
    assert_eq!((loot.mana_stones_keep, loot.mana_tap_min), (9, 3000));
    assert_eq!(b.sections["fellowship"]["manage"].as_bool(), Some(true));
    let (hunt, why) = crate::automation::hunt::where_to_hunt(&text("hunt"));
    assert_eq!(why, None);
    assert_eq!(b.sections["hunt"]["open_doors"].as_bool(), Some(true));
    assert_eq!(b.sections["hunt"]["door_range"].as_float(), Some(6.0));
    assert_eq!(b.sections["hunt"]["boost_nav"].as_bool(), Some(true));
    drop(hunt);
}

#[test]
fn a_vtank_attack_height_counts_up_from_low() {
    for (n, want) in [("1", "low"), ("2", "medium"), ("3", "high"), ("0", "low")] {
        let b = vtank_options(&[("DefaultMeleeAttackHeight", "i", n)]);
        assert_eq!(
            b.sections["auto_combat"]["height"].as_str(),
            Some(want),
            "{n}"
        );
    }
}

#[test]
fn a_vtank_choice_with_no_equal_here_is_named_and_changes_nothing() {
    let b = vtank_options(&[
        ("TargetSelectMethod", "i", "3"),
        ("DebuffEachFirst", "i", "2"),
        ("EnableMeta", "b", "True"),
    ]);
    assert!(b.sections.is_empty(), "{:?}", b.sections);
    let left: Vec<&str> = b.left_out.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(
        left,
        ["TargetSelectMethod", "DebuffEachFirst", "EnableMeta"]
    );
    // Off leaves the attack powers as they are.
    let b = vtank_options(&[("AutoAttackPower", "b", "False")]);
    assert!(
        b.sections.is_empty() && b.left_out.is_empty(),
        "{:?}",
        b.sections
    );
}

#[test]
fn a_vtank_rules_shapes_pet_off_hand_and_second_vulnerability_come_in() {
    let columns = [
        "MonsterName",
        "Ring",
        "Streak",
        "SecondaryVuln",
        "SecondaryEquip",
        "PetDamageType",
        "WeaponToUse",
    ];
    let row = |name: &str, ring: bool, streak: bool, ints: [i64; 4]| {
        let mut r = vec![
            usd::Cell::Str(name.into()),
            usd::Cell::Bool(ring),
            usd::Cell::Bool(streak),
        ];
        r.extend(ints.map(usd::Cell::Int));
        r
    };
    let u = usd::Usd {
        tables: vec![(
            "MyMonsters".into(),
            usd::Table {
                columns: columns.map(str::to_owned).to_vec(),
                rows: vec![
                    row("<DEFAULT>", false, false, [98, 0, 101, -1]),
                    row("Drudge", true, true, [5, -2_147_000_123, 5, 0]),
                    row("Tusker", true, false, [98, 77, 0, 78]),
                ],
            },
        )],
    };
    let b = usd::bundle(&u, &dereth());
    let mut t = toml::Table::new();
    t.insert(
        "monster".into(),
        b.sections["auto_combat"]["monster"].clone(),
    );
    let (s, why) = crate::automation::combat::combat_settings(&toml::to_string(&t).expect("text"));
    assert!(why.is_none(), "{why:?}");
    let [plain, drudge, tusker] = &s.rules.rules[..] else {
        panic!("three rules")
    };
    use pyreal_automation::combat::Shape;
    use pyreal_plugin_api::combat::DamageType;
    assert_eq!(plain.shapes, [Shape::Bolt]);
    assert_eq!((plain.pet_damage, plain.second_vulnerability), (None, None));
    assert_eq!(drudge.shapes, [Shape::Streak, Shape::Ring]);
    // A pet's elements are numbered apart from a weapon's: 5 is cold there and fire here.
    assert_eq!(drudge.pet_damage, Some(DamageType::Cold));
    assert_eq!(drudge.second_vulnerability, Some(DamageType::Fire));
    assert_eq!(drudge.off_hand_item.as_deref(), Some("Iron Sword"));
    assert_eq!(tusker.shapes, [Shape::Bolt, Shape::Ring]);
    let left: Vec<&str> = b.left_out.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(
        left,
        [
            "WeaponToUse on 1 monster rule",
            "SecondaryEquip on 1 monster rule"
        ]
    );
}

// ---- The damage seed ----

#[test]
fn the_damage_seed_reads_into_learned_rows_marked_with_their_source() {
    let (rows, world) = seed::read(&fixture("files/ub-mob-seed.json")).expect("reads");
    assert_eq!(world, "Thistledown");
    assert_eq!(rows.len(), 2, "a creature with one element is no row");
    assert_eq!(rows[0].wcid, Some(3));
    assert_eq!(
        rows[0].elements[0].damage,
        pyreal_plugin_api::combat::DamageType::Fire,
        "best first"
    );
    assert_eq!(rows[0].source, "seed: RynthSuite damage data (UtilityBelt)");
    assert_eq!(rows[1].wcid, None);
    assert_eq!(rows[1].source, "seed: RynthSuite damage data (Mag-Tools)");
    let s = Scratch::new("seed");
    let mut sink = seed::SeedFile::for_world(&s.0, "Thistledown");
    use seed::LearnedRows as _;
    assert_eq!(sink.learn(&rows).expect("kept"), 2);
    let kept = std::fs::read_to_string(&sink.path).expect("file");
    let doc = layout::read_doc(&kept).expect("format 1");
    assert_eq!(rows_of(&doc, "row").len(), 2);
    assert!(kept.contains("seed: RynthSuite damage data (UtilityBelt)"));
    // As the weakness table counts them: fire's 120 blows at 41.5 are 4980 in all.
    let t = rows[0].tallies();
    assert_eq!(t[3], (120, 4980));
    assert_eq!(t[1], (40, 1200));
    assert_eq!(t[0], (0, 0));
    let newer = r#"{"Version": 2, "Entries": []}"#;
    assert!(seed::read(newer).unwrap_err().contains("version 2"));
}

// ---- The import: report, rules, undo ----

fn plan_of(name: &str, names: &dyn WorldNames) -> import::Plan {
    let bytes = std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name),
    )
    .expect("fixture");
    let file = name.rsplit('/').next().unwrap_or(name);
    import::read(file, &bytes, names).expect("reads")
}

#[test]
fn the_report_says_what_comes_in_how_much_and_marks_names_not_in_this_world() {
    let names = dereth();
    let plan = plan_of("files/mira-hunting.usd", &names);
    let r = import::report(
        &plan,
        "Mira",
        "Thistledown",
        &WorldPolicy::default(),
        &origin(),
        &names,
    );
    assert_eq!(r.kind, "A Virindi Tank settings profile");
    assert_eq!(r.into, "Mira on Thistledown");
    let rows: BTreeMap<&str, &str> = r
        .rows
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    assert_eq!(rows.get("Monster rules"), Some(&"4"));
    assert_eq!(rows.get("Items to keep buffed"), Some(&"2"));
    assert_eq!(rows.get("Kits, potions and food for Auto-Heal"), Some(&"1"));
    assert_eq!(
        rows.get("Options, by their Virindi Tank names"),
        Some(&"10")
    );
    let marked: Vec<(&str, &str)> = r
        .not_in_world
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    assert!(
        marked.contains(&("monster", "Olthoi Queen of the Hidden Isle")),
        "{marked:?}"
    );
    assert!(r.left_out.iter().any(|l| l.name == "Spell 1234"));
    assert!(!marked.iter().any(|(_, n)| *n == "Drudge Skulker"));
    // Kept all the same: the rule is in what comes in.
    let Content::Settings(b) = &plan.content else {
        panic!("settings")
    };
    assert!(rows_of(&b.sections["auto_combat"], "monster")
        .iter()
        .any(|r| r["name"].as_str() == Some("Olthoi Queen of the Hidden Isle")));
    // A world that can't tell marks nothing.
    let r = import::report(
        &plan,
        "Mira",
        "Thistledown",
        &WorldPolicy::default(),
        &origin(),
        &super::bundle::NoNames,
    );
    assert!(r.not_in_world.iter().all(|(w, _)| w == "spell"));
}

#[test]
fn the_rules_lines_follow_the_world_and_a_refused_features_settings_are_saved_greyed() {
    let names = dereth();
    let plan = plan_of("files/mira-hunting.usd", &names);
    let policy = policy_with(&[
        (BotFeature::Combat, BotRule::Deny),
        (BotFeature::SelfBuff, BotRule::Attended),
        (BotFeature::Vitals, BotRule::Allow),
    ]);
    let r = import::report(&plan, "Mira", "Thistledown", &policy, &origin(), &names);
    let chip = |f: BotFeature| {
        r.rules
            .iter()
            .find(|(g, ..)| *g == f)
            .map(|(_, l, c)| (l.clone(), *c))
    };
    let (line, c) = chip(BotFeature::Combat).expect("combat");
    assert_eq!(c, RuleChip::NotAllowed);
    assert_eq!(
        line,
        "The monster rules are saved for Auto-Combat. Thistledown doesn't allow Auto-Combat, so its switch stays greyed."
    );
    assert_eq!(
        chip(BotFeature::SelfBuff).expect("buff").1,
        RuleChip::AtTheKeyboard
    );
    assert_eq!(chip(BotFeature::Vitals).expect("heal").1, RuleChip::Allowed);
    assert_eq!(chip(BotFeature::Loot).expect("loot").1, RuleChip::Unknown);
    for (_, l, _) in &r.rules {
        assert!(!l.contains('\u{2014}'), "{l}");
    }
    // Imported all the same: the refused feature's rules are in the character's settings.
    let s = Scratch::new("refused");
    let f = Files::new(&s.0, "Thistledown", "Mira");
    let mut sink = seed::SeedFile::for_world(&s.0, "Thistledown");
    let p = sink.path.clone();
    import::apply(&plan, &f, &mut sink, &p).expect("imported");
    let (c, _) =
        crate::automation::combat::combat_settings(&f.load().feature_text("auto-combat.toml"));
    assert_eq!(c.rules.rules.len(), 4);
}

#[test]
fn nothing_changes_until_import_and_the_import_is_one_undo_step() {
    let names = dereth();
    let s = Scratch::new("undo");
    let f = Files::new(&s.0, "Thistledown", "Mira");
    // Settings there before: an earlier rule list and a heal line.
    layout::write_file(
        &f.character_path(),
        b"format = 1\n[auto_heal]\nhealth_below = 40\nstamina_below = 20\n",
    )
    .expect("written");
    layout::write_file(
        &f.list_path("monsters", "default"),
        b"format = 1\n[[monster]]\nname = \"Gromnie\"\n",
    )
    .expect("written");
    let before = tree(&s.0);
    let plan = plan_of("files/mira-hunting.usd", &names);
    let _ = import::report(
        &plan,
        "Mira",
        "Thistledown",
        &WorldPolicy::default(),
        &origin(),
        &names,
    );
    assert_eq!(tree(&s.0), before, "reading and reporting change nothing");
    let mut sink = seed::SeedFile::for_world(&s.0, "Thistledown");
    let p = sink.path.clone();
    let undo = import::apply(&plan, &f, &mut sink, &p).expect("imported");
    let doc = f.load();
    assert!(doc
        .feature_text("auto-heal.toml")
        .contains("health_below = 55"));
    assert!(
        doc.feature_text("auto-heal.toml")
            .contains("stamina_below = 20"),
        "what the file doesn't set stays"
    );
    assert!(
        !doc.feature_text("auto-combat.toml").contains("Gromnie"),
        "the rule list is the file's"
    );
    assert_ne!(tree(&s.0), before);
    undo.restore().expect("undone");
    assert_eq!(
        tree(&s.0),
        before,
        "the undo puts back every byte and removes what was new"
    );
    // The same for a loot profile and a route.
    for name in ["loot/academy.utl", "routes/EmpyreanGrotto.nav"] {
        let plan = plan_of(name, &names);
        let undo = import::apply(&plan, &f, &mut sink, &p).expect("imported");
        assert_ne!(tree(&s.0), before, "{name}");
        undo.restore().expect("undone");
        assert_eq!(tree(&s.0), before, "{name}");
    }
    // And for the seed.
    let plan = plan_of("files/ub-mob-seed.json", &names);
    let undo = import::apply(&plan, &f, &mut sink, &p).expect("imported");
    assert!(p.exists());
    undo.restore().expect("undone");
    assert_eq!(tree(&s.0), before);
}

#[test]
fn a_loot_profile_goes_to_auto_loot_and_its_never_matching_rules_are_named() {
    let names = dereth();
    let plan = plan_of("loot/looter.utl", &names);
    let Content::Loot { rules, .. } = &plan.content else {
        panic!("a loot profile")
    };
    assert!(*rules > 0);
    let s = Scratch::new("utl");
    let f = Files::new(&s.0, "Thistledown", "Mira");
    let mut sink = seed::SeedFile::for_world(&s.0, "Thistledown");
    let p = sink.path.clone();
    import::apply(&plan, &f, &mut sink, &p).expect("imported");
    assert!(s.0.join("Thistledown/Loot/looter.utl").exists());
    assert!(f
        .load()
        .feature_text("auto-loot.toml")
        .contains("profile = \"looter.utl\""));
    // A rule with a colour says so in the report.
    let colour = "UTL\n1\n1\nBlue things\n\n0;1;14\n5\n1\n2\n3\n4\n5\n";
    let plan = import::read("blue.utl", colour.as_bytes(), &names).expect("reads");
    let r = import::report(
        &plan,
        "Mira",
        "Thistledown",
        &WorldPolicy::default(),
        &origin(),
        &names,
    );
    assert!(
        r.left_out
            .iter()
            .any(|l| l.name == "Blue things" && l.why.contains("color")),
        "{:?}",
        r.left_out
    );
}

#[test]
fn kinds_no_import_takes_are_refused_with_why() {
    let names = super::bundle::NoNames;
    let e = import::read("Mag.dll", b"MZ\x90\x00", &names).expect_err("never");
    assert!(e.contains("Decal plugins"), "{e}");
    assert!(import::read("settings.xml", b"<x/>", &names)
        .expect_err("not yet")
        .contains(".utl"));
    assert!(import::read("notes.txt", b"hello", &names)
        .expect_err("unknown")
        .contains("isn't a kind"));
}

// ---- Hostile files ----

/// A small repeatable random source.
struct Noise(u64);

impl Noise {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn bytes(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| (self.next() & 0xFF) as u8).collect()
    }
}

/// The hostile set: each read ends in a value or a line, never a panic, within the time a
/// frame can spare a file.
fn hostile() -> Vec<(String, Vec<u8>)> {
    let mut out: Vec<(String, Vec<u8>)> = Vec::new();
    let mut add = |n: &str, b: Vec<u8>| out.push((n.to_owned(), b));
    // Huge counts.
    add("count.usd", b"999999999\r\nMyMonsters\r\n".to_vec());
    add(
        "rows.usd",
        b"1\r\nT\r\n1\r\nA\r\ny\r\n2147483647\r\n".to_vec(),
    );
    add("cols.usd", b"1\r\nT\r\n99999\r\n".to_vec());
    add("rules.utl", b"UTL\r\n1\r\n999999999999\r\n".to_vec());
    add(
        "reqs.utl",
        format!("1\r\nr\r\n0;1{}\r\n", ";0".repeat(5000)).into_bytes(),
    );
    add("points.nav", b"uTank2 NAV 1.2\n1\n99999999999\n".to_vec());
    add(
        "seed.json",
        format!(
            "{{\"Version\":1,\"Entries\":[{}]}}",
            "{\"Name\":\"x\",\"Elements\":[]},"
                .repeat(20000)
                .trim_end_matches(',')
        )
        .into_bytes(),
    );
    // Deep nesting.
    add("deep.json", "[".repeat(100_000).into_bytes());
    add(
        "deep2.json",
        format!("{}{}", "{\"a\":".repeat(5000), "1").into_bytes(),
    );
    let mut af = String::from("STATE: {S} ~~ {\n\tIF:\tAll\n");
    for d in 0..2000 {
        af.push_str(&"\t".repeat(d + 4));
        af.push_str("Not\n");
    }
    af.push_str("\t\tDO:\tNone\n~~ }\n");
    add("deep.af", af.into_bytes());
    let mut met = String::from(
        "1\nCondAct\n5\nCType\nAType\nCData\nAData\nState\nn\nn\nn\nn\nn\n1\ni\n2\ni\n0\n",
    );
    met.push_str(&"TABLE\n2\nK\nV\nn\nn\n1\ni\n2\n".repeat(5000));
    add("deep.met", met.into_bytes());
    add(
        "deep.toml",
        format!("format = 1\n{}", "[a".repeat(3000)).into_bytes(),
    );
    add(
        "deeparr.toml",
        format!("format = 1\nx = {}", "[".repeat(100_000)).into_bytes(),
    );
    // Names with paths, and lines that are not text.
    add(
        "../../etc/passwd.usd",
        b"1\r\nMyMonsters\r\n1\r\nMonsterName\r\ny\r\n1\r\ns\r\n../../etc/passwd\r\n".to_vec(),
    );
    add(
        "profile.toml",
        b"format = 1\n[auto_loot]\nprofile = \"../../../outside.utl\"\n".to_vec(),
    );
    add(
        "nul.usd",
        b"1\r\nMy\0Monsters\r\n1\r\n\0\r\ny\r\n1\r\ns\r\n\xff\xfe\r\n".to_vec(),
    );
    add(
        "crlf.af",
        b"STATE: {\xff} ~~ {\r\n\tIF:\tChatMatch {\r\n".to_vec(),
    );
    add(
        "braces.af",
        format!("STATE: {{S}} ~~ {{\n\tIF:\tExpr {}\n", "{".repeat(100_000)).into_bytes(),
    );
    add(
        "long.usd",
        format!("1\r\n{}\r\n", "A".repeat(200_000)).into_bytes(),
    );
    // Random bytes, and random bytes after a valid start, in every kind.
    let mut n = Noise(0x5EED_1234_ABCD_0001);
    for ext in ["usd", "json", "toml", "utl", "nav", "af"] {
        for i in 0..40 {
            let len = (n.next() % 4096) as usize;
            add(&format!("noise{i}.{ext}"), n.bytes(len));
            let start: &[u8] = match ext {
                "usd" => b"8\r\nMyMonsters\r\n21\r\n",
                "json" => b"{\"MonsterRules\":[{\"Name\":",
                "toml" => b"format = 1\n[auto_combat]\n",
                "utl" => b"UTL\r\n1\r\n3\r\nKeep\r\n\r\n0;1;7\r\n",
                "nav" => b"uTank2 NAV 1.2\n2\n4\n0\n",
                _ => b"STATE: {S} ~~ {\n\tIF:\tAll\n",
            };
            let mut b = start.to_vec();
            b.extend(n.bytes(len));
            add(&format!("start{i}.{ext}"), b);
        }
    }
    out
}

#[test]
fn hostile_files_never_panic_stay_under_the_cap_and_say_why() {
    let names = dereth();
    for (name, bytes) in hostile() {
        let started = std::time::Instant::now();
        let got = std::panic::catch_unwind(|| import::read(&name, &bytes, &names));
        let got = got.unwrap_or_else(|_| panic!("{name} panicked"));
        if let Err(e) = &got {
            assert!(!e.is_empty(), "{name}");
            assert!(!e.contains("panicked"), "{name}: {e}");
        }
        if let Ok(plan) = &got {
            let _ = import::report(
                plan,
                "Mira",
                "Thistledown",
                &WorldPolicy::default(),
                &origin(),
                &names,
            );
        }
        // Each reader on its own, past the import's choice by extension.
        let text = String::from_utf8_lossy(&bytes);
        std::panic::catch_unwind(|| {
            let _ = usd::read(&text);
            let _ = utl::read(&text);
            let _ = metaf::parse(&text);
            let _ = rynth::read(&text);
            let _ = seed::read(&text);
            let _ = layout::read_doc(&text);
            let _ = crate::navfile::parse(&text);
            let _ = crate::metfile::parse(&text);
            let _ = crate::usdfile::parse(&text);
        })
        .unwrap_or_else(|_| panic!("a reader panicked on {name}"));
        assert!(
            started.elapsed() < std::time::Duration::from_secs(5),
            "{name} took {:?}",
            started.elapsed()
        );
    }
    // The deep files are refused by their depth.
    assert!(rynth::read(&"[".repeat(100_000))
        .unwrap_err()
        .contains("nests"));
    let mut af = String::from("STATE: {S} ~~ {\n\tIF:\tAll\n");
    for d in 0..40 {
        af.push_str(&"\t".repeat(d + 4));
        af.push_str("Not\n");
    }
    af.push_str("\t\tDO:\tNone\n~~ }\n");
    assert!(metaf::parse(&af).unwrap_err().contains("nested more than"));
    // Over the cap: refused before it is read.
    let big = vec![b'a'; import::MAX_BYTES + 1];
    let e = import::read("big.usd", &big, &names).expect_err("over the cap");
    assert!(e.contains("over 4 MB"), "{e}");
    assert!(import::read("ok.usd", &vec![b'\n'; import::MAX_BYTES], &names).is_err());
}

#[test]
fn a_hostile_name_never_reaches_outside_the_settings() {
    let names = dereth();
    let s = Scratch::new("paths");
    let f = Files::new(&s.0.join("automation"), "../../World", "../Mira");
    for (name, text) in [
        ("../../escape.utl", fixture("loot/basic.utl")),
        ("..\\..\\escape.nav", fixture("routes/holtburg-loop.nav")),
        (
            "profile.toml",
            "format = 1\n[auto_loot]\nprofile = \"../../../outside.utl\"\n".to_owned(),
        ),
    ] {
        let plan = import::read(name, text.as_bytes(), &names).expect("reads");
        let mut sink = seed::SeedFile::for_world(&f.root, &f.world);
        let p = sink.path.clone();
        import::apply(&plan, &f, &mut sink, &p).expect("imported");
    }
    for (p, _) in tree(&s.0) {
        assert!(Path::new(&p).starts_with("automation"), "{p} is outside");
    }
    assert!(f.loot_dir().join("escape.utl").exists());
    assert!(f.routes_dir().join("escape.nav").exists());
    assert!(f.loot_dir().starts_with(s.0.join("automation")));
    assert!(f.loot_dir().starts_with(s.0.join("automation/______World")));
    // The profile named with a path is looked for in Loot/ under its own name only.
    let n = crate::automation::Native::open(Some(&s.0), "../../World", "../Mira");
    assert!(n.files().is_some());
}

// ---- The windows' side ----

/// Keep Hunting's Staying Safe settings live in the character's own file of this layout and are
/// read back at the next login; its switch never is.
#[test]
fn keep_huntings_settings_are_kept_in_the_characters_file_without_its_switch() {
    use crate::automation::away::{AfterDeath, StaySafe};
    use crate::automation::Native;
    let s = Scratch::new("keep-hunting");
    let safe = StaySafe {
        after_death: AfterDeath::LeaveCorpse,
        log_out_minutes: 15,
        start_on_login: true,
        close_game: false,
        escape_hazards: false,
        components_stop: false,
        pack_full_stops: true,
        stop_after_deaths: 3,
        stop_after_hours: 8,
    };
    let mut n = Native::open(Some(&s.0), "Thistledown", "Ethangar");
    n.set_stay_safe(safe);
    n.engine
        .set_feature(&mut n.world, BotFeature::CombatUnattended, true)
        .expect("allowed");
    let path = s.0.join("RynthSuite/Thistledown/Character/Ethangar.toml");
    let text = std::fs::read_to_string(&path).expect("the character's file");
    assert!(text.starts_with("format = 1\n"), "{text}");
    let doc = layout::read_doc(&text).expect("reads");
    let t = doc
        .get("keep_hunting")
        .and_then(toml::Value::as_table)
        .expect("a [keep_hunting] table");
    assert_eq!(
        t.get("after_death").and_then(toml::Value::as_str),
        Some("leave_corpse")
    );
    assert!(!t.contains_key("on") && !t.contains_key("deaths"));
    assert!(
        !text.contains("combat_unattended"),
        "the switch is not kept: {text}"
    );
    // The next login reads them back, and the engine's limits follow.
    let again = Native::open(Some(&s.0), "Thistledown", "Ethangar");
    assert_eq!(again.away_host.stay_safe, safe);
    assert_eq!(again.engine.watchdog().limits.deaths, 3);
    assert!(!again.away.settings().corpse);
}

// ---- Auto-Loot's and Auto-Sell's rows ----

#[test]
fn a_rows_settings_take_effect_at_once_are_kept_as_import_keeps_them_and_are_refused_where_denied()
{
    use crate::automation::{LootChange, Native};
    let s = Scratch::new("rows");
    let loot = s.0.join("RynthSuite/Thistledown/Loot");
    std::fs::create_dir_all(&loot).expect("folder");
    let rule = |name: &str, action: i32| {
        let body = "5000\r\n19\r\n";
        format!("{name}\r\n\r\n0;{action};3\r\n{}\r\n{body}", body.len())
    };
    std::fs::write(
        loot.join("Rares.utl"),
        format!("UTL\r\n1\r\n1\r\n{}", rule("Valuable", 1)),
    )
    .expect("profile");
    std::fs::write(
        loot.join("Loot.utl"),
        format!("UTL\r\n1\r\n1\r\n{}", rule("Sell", 3)),
    )
    .expect("profile");
    std::fs::write(loot.join("notes.txt"), "not a profile").expect("other");
    let mut n = Native::open(Some(&s.0), "Thistledown", "Mira");
    assert_eq!(n.loot_profiles(), ["Loot.utl", "Rares.utl"]);
    assert_eq!(n.loot_profile(), None);
    n.set_loot(LootChange::Profile(Some("Rares.utl".into())))
        .expect("taken");
    assert_eq!(
        n.looting.profile_name(),
        Some("Rares.utl"),
        "in force at once"
    );
    let rules = n.loot_rules();
    assert_eq!(rules.len(), 1);
    assert_eq!(
        (rules[0].name.as_str(), rules[0].action.as_str()),
        ("Valuable", "Keep")
    );
    assert_eq!(rules[0].conditions, ["its value at least 5000"]);
    n.set_loot(LootChange::Fellows(true)).expect("taken");
    let log: Vec<String> = n.engine.log().lines().map(|l| l.text.clone()).collect();
    assert!(
        log.iter()
            .any(|l| l == "Auto-Loot: rynth_loot_from was set to fellowship."),
        "the engine took it: {log:?}"
    );
    let file = std::fs::read_to_string(s.0.join("RynthSuite/Thistledown/Character/Mira.toml"))
        .expect("kept");
    assert!(file.starts_with("format = 1\n"), "{file}");
    // Read back as a new login reads it.
    let again = Native::open(Some(&s.0), "Thistledown", "Mira");
    assert_eq!(again.loot_profile().as_deref(), Some("Rares.utl"));
    let l = again.rynth_loot_choice();
    assert_eq!(l.loot_from, pyreal_automation::LootFrom::Fellowship);
    assert_eq!(again.looting.profile_name(), Some("Rares.utl"));
    // None: the Keep marks only, the key gone from the file.
    n.set_loot(LootChange::Profile(None)).expect("taken");
    assert_eq!(n.looting.profile_name(), None);
    assert!(n.loot_rules().is_empty());
    let file = std::fs::read_to_string(s.0.join("RynthSuite/Thistledown/Character/Mira.toml"))
        .expect("kept");
    assert!(!file.contains("Rares.utl"), "{file}");
    // A world that refuses the feature refuses its settings, in its own words, and keeps the file.
    let mut policy = WorldPolicy::unpublished();
    policy.published = true;
    policy
        .bots
        .rules
        .insert(BotFeature::Loot.key().into(), BotRule::Deny);
    policy
        .bots
        .rules
        .insert(BotFeature::VendorTrip.key().into(), BotRule::Deny);
    policy.notes = Some("No looting bots.".into());
    n.world.policy = policy;
    n.world.origin = PolicyOrigin::new(PolicySource::Server, None, Some(0));
    let why = n.set_loot(LootChange::Tidy(false)).expect_err("refused");
    assert_eq!(
        why,
        "This server blocks Auto-Loot. The server says: \"No looting bots.\""
    );
    let after = std::fs::read_to_string(s.0.join("RynthSuite/Thistledown/Character/Mira.toml"))
        .expect("kept");
    assert_eq!(after, file, "nothing written");
}

#[test]
fn the_looters_settings_are_in_force_and_kept() {
    use crate::automation::Native;
    let s = Scratch::new("looter");
    let mut n = Native::open(Some(&s.0), "Thistledown", "Mira");
    n.set_rynth_loot("rynth_boost", true.into()).expect("taken");
    n.set_rynth_loot("rynth_loot_from", "all corpses".into())
        .expect("taken");
    assert!(n.set_rynth_loot("tidy", true.into()).is_err());
    assert!(n.set_rynth_loot("rynth_nothing", true.into()).is_err());
    let again = Native::open(Some(&s.0), "Thistledown", "Mira");
    let settings = again.rynth_loot_choice();
    assert!(settings.boost);
    assert_eq!(settings.loot_from, pyreal_automation::LootFrom::AllCorpses);
}

#[test]
fn the_row_s_controls_set_the_looter() {
    use crate::automation::{LootChange, Native};
    let s = Scratch::new("looter-row");
    let mut n = Native::open(Some(&s.0), "Thistledown", "Mira");
    let before = n.rynth_loot_choice().auto_stack;
    n.set_loot(LootChange::Fellows(true)).expect("taken");
    n.set_loot(LootChange::Tidy(!before)).expect("taken");
    n.set_loot(LootChange::CombineBags(false)).expect("taken");
    let settings = n.rynth_loot_choice();
    assert_eq!(settings.loot_from, pyreal_automation::LootFrom::Fellowship);
    assert_eq!(settings.auto_stack, !before);
    assert!(!settings.combine_salvage);
}

#[test]
fn recharge_lines_and_the_buff_profile_from_the_window_are_in_force_and_kept() {
    use crate::automation::Native;
    let s = Scratch::new("recharge");
    // A character with a buff profile of its own.
    let mut n = Native::open(Some(&s.0), "Thistledown", "Mira");
    let mine: toml::Table = "[[profiles]]
name = \"Mine\"
families = [\"Strength\"]
"
    .parse()
    .expect("toml");
    n.doc.set_section("auto_buff", mine);
    n.save().expect("kept");
    let mut n = Native::open(Some(&s.0), "Thistledown", "Mira");
    let line = |n: &Native, key: &str| {
        n.heal_in_force()
            .lines
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| *v)
            .expect("a line")
    };
    assert_eq!(line(&n, "health_below"), 60);
    assert_eq!(line(&n, "mana_below"), 40, "none set");
    assert_eq!(
        n.buff_profiles(),
        (vec!["Mine".into(), "Standard".into()], "Standard".into())
    );
    let before = n.settings_serial();
    n.set_heal("health_below", "75").expect("taken");
    n.set_heal("restam_to", "250").expect("taken");
    n.set_heal("failsafe_recall", "yes").expect("taken");
    n.set_buff_profile("Mine").expect("taken");
    assert!(n.set_heal("no_such", "1").is_err());
    assert_ne!(n.settings_serial(), before, "the window reads them again");
    assert_eq!(line(&n, "health_below"), 75);
    assert_eq!(line(&n, "restam_to"), 100);
    assert!(n.heal_in_force().failsafe_recall);
    assert_eq!(n.buff_profiles().1, "Mine");
    n.set_heal("hold_recharge", "all").expect("taken");
    n.set_heal("resume_recharge", "health").expect("taken");
    assert_eq!(n.heal_in_force().held, [false, true, true]);
    // A recharge or a one-touch heal asked for is taken and never kept.
    n.set_heal("recharge_now", "").expect("taken");
    n.set_heal("one_touch", "health").expect("taken");
    assert!(n.set_heal("one_touch", "all").is_err());
    // Heal, Re-stam and Infuse Others, and Recovery Retry in milliseconds.
    assert_eq!(line(&n, "health_others_below"), 50);
    assert_eq!(line(&n, "recovery_retry_ms"), 1000);
    n.set_heal("health_others_below", "45").expect("taken");
    n.set_heal("stamina_others_below", "20").expect("taken");
    n.set_heal("mana_others_below", "25").expect("taken");
    n.set_heal("recovery_retry_ms", "2500").expect("taken");
    // The file keeps the lines and the profile, and never the hold.
    let n = Native::open(Some(&s.0), "Thistledown", "Mira");
    assert_eq!(line(&n, "health_others_below"), 45);
    assert_eq!(line(&n, "stamina_others_below"), 20);
    assert_eq!(line(&n, "mana_others_below"), 25);
    assert_eq!(line(&n, "recovery_retry_ms"), 2500, "not cut to a percent");
    assert_eq!(line(&n, "health_below"), 75);
    assert_eq!(line(&n, "restam_to"), 100);
    assert!(n.heal_in_force().failsafe_recall);
    assert_eq!(n.buff_profiles().1, "Mine");
    assert_eq!(n.heal_in_force().held, [false; 3]);
}

#[test]
fn ra_norecharge_holds_and_releases_the_recharge_as_rynthai_does() {
    use crate::automation::Native;
    use crate::botwords::read;
    let s = Scratch::new("norecharge");
    let mut n = Native::open(Some(&s.0), "Thistledown", "Mira");
    let say = |n: &mut Native, text: &str| {
        let words: Vec<String> = text.split_whitespace().map(str::to_owned).collect();
        let word = read("ra", &words).expect("reads");
        n.answer_word("ra", word, false).expect("answered")
    };
    // A toggle of all three with none held holds them all.
    let said = say(&mut n, "norecharge");
    assert_eq!(n.heal_in_force().held, [true; 3]);
    assert!(
        said.starts_with("Health, stamina and mana won't be recharged for now."),
        "{said}"
    );
    assert!(said.contains("Recharge drawer"), "{said}");
    // One vital turns over: mana is let go, and the rest are said to be still held.
    let said = say(&mut n, "norecharge mn");
    assert_eq!(n.heal_in_force().held, [true, true, false]);
    assert_eq!(
        said,
        "Recharge is back on for mana, with your settings as they were. Health and stamina are \
         still held."
    );
    // A toggle of all three with any held lets them all go.
    let said = say(&mut n, "rechargehold");
    assert_eq!(n.heal_in_force().held, [false; 3]);
    assert_eq!(
        said,
        "Recharge is back on for health, stamina and mana, with your settings as they were."
    );
    say(&mut n, "norecharge stam on");
    say(&mut n, "norecharge stam on");
    assert_eq!(n.heal_in_force().held, [false, true, false], "on stays on");
    say(&mut n, "norecharge hp");
    assert_eq!(n.heal_in_force().held, [true, true, false]);
    let said = say(&mut n, "norecharge health off");
    assert_eq!(said.matches("still held").count(), 1, "{said}");
    assert!(said.ends_with("Stamina is still held."), "{said}");
    say(&mut n, "norecharge off");
    assert_eq!(n.heal_in_force().held, [false; 3]);
    say(&mut n, "norecharge on");
    assert_eq!(n.heal_in_force().held, [true; 3]);
    // Never kept: a new start has nothing held.
    let n = Native::open(Some(&s.0), "Thistledown", "Mira");
    assert_eq!(n.heal_in_force().held, [false; 3]);
}

#[test]
fn ra_recharge_and_the_one_touch_words_go_to_auto_heal_with_its_keys() {
    use crate::automation::Native;
    use crate::botwords::read;
    let s = Scratch::new("one-touch");
    let mut n = Native::open(Some(&s.0), "Thistledown", "Mira");
    for (typed, key, value) in [
        ("recharge", "recharge_now", ""),
        ("heal", "one_touch", "health"),
        ("onetouchheal", "one_touch", "health"),
        ("restam", "one_touch", "stamina"),
        ("remana", "one_touch", "mana"),
    ] {
        let words: Vec<String> = vec![typed.to_owned()];
        let word = read("ra", &words).expect("reads");
        // Auto-Heal says what came of it later: the word itself says nothing.
        assert_eq!(
            n.answer_word("ra", word, false).as_deref(),
            Ok(""),
            "{typed}"
        );
        // It waits for the next tick as Auto-Heal's own setting, with these keys. Whether
        // Auto-Heal takes the keys is for Auto-Heal's own tests.
        let asked = std::mem::take(&mut n.asked_options.options);
        assert_eq!(
            asked,
            [(BotFeature::Vitals, key.to_owned(), value.to_owned())],
            "{typed}"
        );
    }
}

#[test]
fn the_items_windows_lists_are_in_force_at_once_and_kept() {
    use crate::automation::items::ItemsChange as C;
    use crate::automation::Native;
    let s = Scratch::new("item-lists");
    let mut n = Native::open(Some(&s.0), "Thistledown", "Mira");
    let fresh = n.item_lists();
    assert!(fresh.weapons.is_empty() && fresh.consumables.is_empty());
    assert_eq!(fresh.recharge_below, 25);
    let own_sources = n.in_force.buff.recharge.sources.clone();
    for c in [
        C::Weapons(vec![
            "Frost Bow".into(),
            " Bone Wand ".into(),
            "frost bow".into(),
            "Kite Shield".into(),
        ]),
        C::NoBuff("Kite Shield".into(), true),
        C::Consumables(vec![
            ("Plentiful Healing Kit".into(), "kit".into()),
            ("Mana Potion".into(), "mana".into()),
            ("Mana Stone".into(), "stone".into()),
            ("Frost K'nath Essence (50)".into(), "pet".into()),
            ("Intricate Lockpick".into(), "lockpick".into()),
        ]),
        C::Recharge(true),
        C::RechargeBelow(140),
    ] {
        n.set_item_lists(c).expect("taken");
    }
    assert!(n
        .set_item_lists(C::Consumables(vec![("Pie".into(), "dessert".into())]))
        .is_err());
    assert!(n.set_item_lists(C::NoBuff(" ".into(), true)).is_err());
    // In force: Auto-Combat's list, Auto-Heal's kits and potions, Recharge Items' stones.
    let want = |n: &Native| {
        let l = n.item_lists();
        assert_eq!(l.weapons, ["Frost Bow", "Bone Wand", "Kite Shield"]);
        assert_eq!(
            n.combat.settings().weapons,
            l.weapons,
            "Auto-Combat's own list"
        );
        assert_eq!(l.no_buff, ["Kite Shield"]);
        assert_eq!(l.consumables.len(), 5);
        assert_eq!(
            l.consumables.last(),
            Some(&("Frost K'nath Essence (50)".into(), "pet".into())),
            "the essences follow the rest"
        );
        assert!(l.recharge);
        assert_eq!(l.recharge_below, 99);
        assert_eq!(n.combat.settings().pets, ["Frost K'nath Essence (50)"]);
        let heal = &n.in_force.heal.items;
        assert!(
            heal.contains(&"Plentiful Healing Kit".to_owned()),
            "{heal:?}"
        );
        assert!(heal.contains(&"Mana Potion".to_owned()), "{heal:?}");
        assert!(!heal.contains(&"Intricate Lockpick".to_owned()), "{heal:?}");
        assert_eq!(n.in_force.buff.recharge.sources, ["Mana Stone"]);
    };
    want(&n);
    // Kept: opened again, all of it holds.
    let mut n = Native::open(Some(&s.0), "Thistledown", "Mira");
    want(&n);
    // Buffed again, and no stones listed: the file's own sources once more.
    n.set_item_lists(C::NoBuff("kite shield".into(), false))
        .expect("taken");
    n.set_item_lists(C::Consumables(vec![(
        "Plentiful Healing Kit".into(),
        "kit".into(),
    )]))
    .expect("taken");
    assert!(n.item_lists().no_buff.is_empty());
    assert_eq!(n.in_force.buff.recharge.sources, own_sources);
    assert!(n.combat.settings().pets.is_empty());
    let n = Native::open(Some(&s.0), "Thistledown", "Mira");
    assert_eq!(
        n.item_lists().consumables,
        [("Plentiful Healing Kit".to_owned(), "kit".to_owned())]
    );
}

#[test]
fn a_meta_imports_into_the_metas_folder_and_is_never_turned_on() {
    let names = dereth();
    let s = Scratch::new("meta-import");
    let f = Files::new(&s.0, "Thistledown", "Mira");
    let plan = plan_of("files/hunt.af", &names);
    let Content::Meta { states, rules, .. } = &plan.content else {
        panic!("a meta")
    };
    assert!(*states >= 1 && *rules >= 1);
    let r = import::report(
        &plan,
        "Mira",
        "Thistledown",
        &WorldPolicy::default(),
        &origin(),
        &names,
    );
    assert_eq!(
        r.kind,
        "A meta. It goes to your Meta folder, and nothing turns it on"
    );
    let mut sink = seed::SeedFile::for_world(&s.0, "Thistledown");
    let p = s.0.join("seed.json");
    import::apply(&plan, &f, &mut sink, &p).expect("imported");
    assert!(f.metas_dir().join("hunt.af").exists());
    assert!(!f.character_path().exists(), "no settings change");
}

#[test]
fn rynthai_attack_power_and_dirty_fighting_come_in() {
    use pyreal_automation::{Power, PowerMode};
    use pyreal_plugin_api::combat::Height;
    let (s, left) = rynth_combat(
        r#"{"MeleeAttackPower": -1, "MissileAttackPower": 70, "UseRecklessness": true,
            "MeleeAttackHeight": 1, "MissileAttackHeight": 0,
            "VariablePowerMin": 40, "VariablePowerMax": 90, "DfHeightRotation": true,
            "DfHeightOrder": "lh", "DfDefaultHeight": 2,
            "MonsterRules": [
                {"Name": "Default", "AttackPower": "Reckless"},
                {"Name": "Olthoi", "AttackPower": "High"},
                {"Name": "Drudge", "AttackPower": "Reckless + Variable"},
                {"Name": "Wisp", "AttackPower": "Variable"},
                {"Name": "Rat", "AttackPower": "Default"}]}"#,
    );
    assert!(
        !left.iter().any(|l| l.contains("Power") || l.contains("Df")),
        "{left:?}"
    );
    assert_eq!(s.fight_power(false), Power::Auto);
    assert_eq!(s.fight_power(true), Power::At(70));
    assert!(s.use_recklessness && s.dirty_fighting);
    assert_eq!(
        (s.height, s.missile_height),
        (Height::Medium, Some(Height::Low))
    );
    assert_eq!(s.varied_power, (40, 90));
    assert_eq!(s.dirty_fighting_order, [Height::Low, Height::High]);
    assert_eq!(s.dirty_fighting_then, Some(Height::High));
    let mode = |name| s.rules.rule_for(name).power_mode;
    assert_eq!(s.rules.default_rule().power_mode, PowerMode::Reckless);
    assert_eq!(mode("Olthoi"), PowerMode::High);
    assert_eq!(mode("Drudge"), PowerMode::RecklessVariable);
    assert_eq!(mode("Wisp"), PowerMode::Variable);
    assert_eq!(mode("Rat"), PowerMode::Set);
    // All of it is kept when the settings are written again.
    let (again, why) =
        crate::automation::combat::combat_settings(&crate::automation::combat::combat_toml(&s));
    assert_eq!(why, None);
    assert_eq!(again, s);
    let (s, left) = rynth_combat(r#"{"WeaponSwapMinHealthPct": 40}"#);
    assert!(!left.iter().any(|l| l.contains("WeaponSwap")), "{left:?}");
    assert!((s.keep_weapon_under - 0.4).abs() < 1e-6);
    let (again, _) =
        crate::automation::combat::combat_settings(&crate::automation::combat::combat_toml(&s));
    assert_eq!(again, s);
    // RynthAi's -1 aims at the attack height once the effects are on; an order it can't have
    // saved is its own "HML".
    let (s, _) = rynth_combat(r#"{"DfDefaultHeight": -1, "DfHeightOrder": "HHH"}"#);
    assert_eq!(s.dirty_fighting_then, None);
    assert_eq!(
        s.dirty_fighting_order,
        [Height::High, Height::Medium, Height::Low]
    );
}

#[test]
fn rynthai_navigation_settings_come_into_the_hunts_file() {
    let json = r#"{"NavStopTurnAngle": 25.5, "NavResumeTurnAngle": 8, "NavDeadZone": 3,
        "NavSweepMult": 3.5, "NavLookaheadYards": 6, "NavTurnRateDegPerSec": 360,
        "PostPortalDelaySec": 2.5, "NavResumeNearest": false, "BoostNavPriority": true,
        "OpenDoors": true, "OpenDoorRange": 8, "OpenDoorsOnPathOnly": true,
        "AutoUnlockDoors": false, "DunPatrolCoverage": 3, "DunPatrolSkipDeadEnds": 4,
        "DunPatrolLookInSize": 15, "DunPatrolSightYd": 99, "DunPatrolAvoidFloors": false,
        "DunPatrolWallDistance": 1.25, "NavUseNames": " Crystal, Lever ",
        "NavUseReachYards": 7.5, "CampEmptyRadiusYd": 15, "CampFightRadiusYd": 0,
        "CampLootReachYd": 50, "CampFellowsCount": false}"#;
    let (kind, v) = rynth::read(json).expect("reads");
    let b = rynth::bundle(kind, &v, &dereth());
    let t = b.sections.get("hunt").cloned().expect("a hunt section");
    let (w, why) = crate::automation::hunt::where_to_hunt(&toml::to_string(&t).expect("text"));
    assert_eq!(why, None);
    let s = w.steering;
    assert_eq!(
        (
            s.stop_turn,
            s.resume_turn,
            s.dead_zone,
            s.sweep,
            s.lookahead,
            s.turn_rate
        ),
        (25.5, 8.0, 3.0, 3.5, 6.0, 360.0)
    );
    assert_eq!(w.post_portal, 2.5);
    assert!(!w.closest_waypoint && w.boost_nav);
    assert!(w.open_doors && w.doors_on_path && !w.unlock_doors);
    assert_eq!(w.door_range, 8.0);
    assert_eq!(w.coverage, pyreal_automation::Coverage::Sweep);
    // Held to RynthAi's own bounds.
    assert_eq!((w.dead_ends, w.look_in, w.sight), (4, 15.0, 60.0));
    assert!(!w.avoid_floors, "Avoid Lava/Acid Floors off");
    assert_eq!(w.wall_distance, 1.25);
    // Use When Passing.
    assert_eq!(w.use_names, "Crystal, Lever");
    assert_eq!(w.use_reach, 7.5);
    // Camp, its Loot Reach held to 30.
    let c = w.camp;
    assert_eq!(
        (c.empty, c.fight, c.loot, c.fellows),
        (15.0, 0.0, 30.0, false)
    );
    // Distance From Walls out of RynthAi's 0.5 to 4 (2 before the floor map, 2026-12-14), and
    // the floors left on.
    let (kind, v) = rynth::read(r#"{"DunPatrolAvoidFloors": true, "DunPatrolWallDistance": 9}"#)
        .expect("reads");
    let b = rynth::bundle(kind, &v, &dereth());
    let t = b.sections.get("hunt").cloned().expect("a hunt section");
    let (w, _) = crate::automation::hunt::where_to_hunt(&toml::to_string(&t).expect("text"));
    assert!(w.avoid_floors);
    assert_eq!(w.wall_distance, 4.0);
    assert!(
        w.follows_monsters,
        "Patrol Follows Monsters on when not said"
    );
    // Patrol Follows Monsters off: the fixed lap.
    let (kind, v) = rynth::read(r#"{"PatrolFollowsMonsters": false}"#).expect("reads");
    let b = rynth::bundle(kind, &v, &dereth());
    let t = b.sections.get("hunt").cloned().expect("a hunt section");
    let (w, _) = crate::automation::hunt::where_to_hunt(&toml::to_string(&t).expect("text"));
    assert!(!w.follows_monsters);
    // Attack Through Doors: on when not said, as RynthAi's older profiles leave it.
    assert!(w.attack_through_doors);
    let (kind, v) = rynth::read(r#"{"AttackThroughDoors": false}"#).expect("reads");
    let b = rynth::bundle(kind, &v, &dereth());
    let t = b.sections.get("hunt").cloned().expect("a hunt section");
    let (w, _) = crate::automation::hunt::where_to_hunt(&toml::to_string(&t).expect("text"));
    assert!(!w.attack_through_doors);
}

// PatrolSettingsTests.OldWallDistanceMovesOnce: RynthAi's old default wall distance, 1.0 m, comes
// in as the new one, 2.5 m; a 1.0 m its window marks as chosen, and any other value, stay.
#[test]
fn rynthais_old_wall_distance_comes_in_as_the_new_default() {
    let walls = |json: &str| {
        let (kind, v) = rynth::read(json).expect("reads");
        let b = rynth::bundle(kind, &v, &dereth());
        let t = b.sections.get("hunt").cloned().expect("a hunt section");
        let (w, why) = crate::automation::hunt::where_to_hunt(&toml::to_string(&t).expect("text"));
        assert_eq!(why, None, "{json}");
        assert!(
            !b.left_out.iter().any(|l| l.name == "DunPatrolWallOneMetre"),
            "{json}: {:?}",
            b.left_out
        );
        w.wall_distance
    };
    assert_eq!(
        walls(r#"{"DunPatrolWallDistance": 1.0}"#),
        2.5,
        "the old default"
    );
    assert_eq!(walls(r#"{"DunPatrolWallDistance": 1.4}"#), 1.4, "chosen");
    assert_eq!(walls(r#"{"DunPatrolWallDistance": 0}"#), 2.5, "nonsense");
    assert_eq!(
        walls(r#"{"DunPatrolWallDistance": 1.0, "DunPatrolWallOneMetre": true}"#),
        1.0,
        "1.0 m chosen in the window"
    );
    assert_eq!(
        walls(r#"{"DunPatrolWallDistance": 1.0, "DunPatrolWallOneMetre": false}"#),
        2.5
    );
}

#[test]
fn rynthai_spell_difficulty_rows_come_in_as_each_features_levels() {
    let (kind, v) = rynth::read(
        r#"{"MinSkillLevelTier7": 320, "BuffMinSkillLevelTier8": 420,
            "CastBuffsOverItemBuffs": true}"#,
    )
    .expect("reads");
    let b = rynth::bundle(kind, &v, &dereth());
    let levels = |section: &str| -> Vec<i64> {
        b.sections[section]["level_skills"]
            .as_array()
            .expect("a list")
            .iter()
            .filter_map(toml::Value::as_integer)
            .collect()
    };
    assert_eq!(
        levels("auto_combat"),
        [35, 85, 135, 185, 235, 285, 320, 435]
    );
    assert_eq!(levels("auto_buff"), [35, 85, 135, 185, 235, 285, 335, 420]);
    assert!(b.left_out.is_empty(), "{:?}", b.left_out);
}

#[test]
fn rynthai_casting_fellowship_and_pickup_options_come_in() {
    let read = |json: &str| {
        let (kind, v) = rynth::read(json).expect("reads");
        rynth::bundle(kind, &v, &dereth())
    };
    let b = read(
        r#"{"PeaceModeWhenIdle": false, "AttackSpellIntervalMs": 9000,
            "RecastDispelledInFight": false, "SkipUnusableBuffs": false,
            "SpellCastIntervalMs": 600, "StuckCastBreakMs": 6500, "UseFellowshipBuffs": true,
            "AutoFellowMgmt": true, "OpenFellowOnCreate": false,
            "UseBuffItems": true, "LootChestsMacroOff": true,
            "LootChestsMacroOffLeaveOpen": true}"#,
    );
    let text = |s: &str| toml::to_string(&b.sections[s]).expect("text");
    let (buff, why) = crate::automation::buff_settings(&text("auto_buff"));
    assert_eq!(why, None);
    assert!(!buff.recast_dispelled && !buff.skip_unusable && buff.fellowship);
    assert!(buff.use_items);
    assert_eq!(buff.cast_interval, std::time::Duration::from_millis(600));
    assert_eq!(
        buff.stuck_cast_break,
        std::time::Duration::from_millis(6500)
    );
    let combat = &b.sections["auto_combat"];
    assert_eq!(combat["peace_when_idle"].as_bool(), Some(false));
    assert_eq!(combat["spell_delay_ms"].as_integer(), Some(5000));
    let fellow = crate::automation::fellow::FellowSettings::read(&b.sections["fellowship"]);
    assert!(fellow.manage && !fellow.open_on_create);
    let loot = &b.sections["auto_loot"];
    assert_eq!(loot["rynth_pickup_leave_open"].as_bool(), Some(true));
    assert_eq!(loot["rynth_pickup_chests"].as_bool(), Some(true));
    assert!(b.left_out.is_empty(), "{:?}", b.left_out);
    // Off comes in as off.
    let b = read(r#"{"UseBuffItems": false, "LootChestsMacroOff": false}"#);
    assert!(b.left_out.is_empty(), "{:?}", b.left_out);
    assert_eq!(
        b.sections["auto_buff"]["use_buff_items"].as_bool(),
        Some(false)
    );
    assert_eq!(
        b.sections["auto_loot"]["rynth_pickup_chests"].as_bool(),
        Some(false)
    );
}

#[test]
fn rynthai_weapons_back_dispels_approach_and_the_salvage_panel_come_in() {
    let (kind, v) = rynth::read(
        r#"{"RearmAfterVitals": true, "CastDispelSelf": true, "ApproachRange": 6,
            "SalvageWithoutPanel": false, "UseDispelItems": true}"#,
    )
    .expect("reads");
    let b = rynth::bundle(kind, &v, &dereth());
    let heal = &b.sections["auto_heal"];
    assert_eq!(heal["weapons_back"].as_bool(), Some(true));
    assert_eq!(heal["cast_dispel_self"].as_bool(), Some(true));
    assert_eq!(heal["use_dispel_items"].as_bool(), Some(true));
    assert!(b.left_out.is_empty(), "{:?}", b.left_out);
    // RynthAi's combat yards are the game's metres.
    assert_eq!(b.sections["auto_combat"]["approach"].as_float(), Some(6.0));
    assert_eq!(
        b.sections["auto_loot"]["rynth_salvage_without_panel"].as_bool(),
        Some(false)
    );
    let text = toml::to_string(heal).expect("text");
    let (s, why) = crate::automation::heal_settings(&text);
    assert_eq!(why, None);
    assert!(s.weapons_back && s.cast_dispel_self && s.use_dispel_items);
}

#[test]
fn rynthais_missile_crafting_settings_come_in_within_its_limits() {
    let json = r#"{"EnableMissileCrafting": false, "MissileCraftTier": " deadly prismatic ",
        "MakeAmmoWhenLow": true, "MakeAmmoBelow": 9000, "MakeAmmoUpTo": 0}"#;
    let (s, left) = rynth_combat(json);
    assert!(left.is_empty(), "{left:?}");
    assert!(!s.ammo.craft && s.ammo.when_low);
    assert_eq!(s.ammo.tier(), "Deadly Prismatic");
    assert_eq!((s.ammo.below, s.ammo.up_to), (5000, 1));
    assert_eq!(s.ammo.up_to(), 5000, "never under the start line");
    let (plain, _) = rynth_combat("{}");
    assert_eq!(
        plain.ammo,
        pyreal_automation::combat::fletching::AmmoCraft::default()
    );
}

#[test]
fn ra_ammo_reads_and_sets_ammo_to_make_and_make_ammo_when_low() {
    use crate::automation::Native;
    use crate::botwords::read;
    let s = Scratch::new("ra-ammo");
    let mut n = Native::open(Some(&s.0), "Thistledown", "Mira");
    let say = |n: &mut Native, text: &str| {
        let words: Vec<String> = text.split_whitespace().map(str::to_owned).collect();
        let word = read("ra", &words).expect("reads");
        n.answer_word("ra", word, false)
    };
    let said = say(&mut n, "ammo").expect("answered");
    assert_eq!(
        said,
        "There is no bow, crossbow or atlatl in hand.\nMake ammo when low is off, under 100 and \
         making up to 500, with no monster within 50 m. Off. /ra ammo auto on or off switches it."
    );
    assert_eq!(
        say(&mut n, "ammo kind"),
        Ok(
            "Ammo to make is Highest available. /ra ammo kind highest, or /ra ammo kind with a \
            kind such as deadly prismatic, changes it."
                .to_owned()
        )
    );
    assert_eq!(
        say(&mut n, "ammo kind greater  prismatic"),
        Ok(
            "Ammo to make is Greater Prismatic only, and bundles of other kinds in the pack are \
            left alone."
                .to_owned()
        )
    );
    assert!(say(&mut n, "ammo kind pointy sticks")
        .is_err_and(|e| e.starts_with("There is no kind of ammunition called pointy sticks.")));
    assert_eq!(
        say(&mut n, "ammo auto on"),
        Ok(
            "Make ammo when low is on, under 100 and making up to 500. It works while \
            Auto-Combat runs."
                .to_owned()
        )
    );
    assert_eq!(
        say(&mut n, "ammo auto below 250"),
        Ok("Make ammo when low starts when you carry fewer than 250.".to_owned())
    );
    assert_eq!(
        say(&mut n, "ammo auto upto 200"),
        Ok(
            "Make ammo when low makes up to 250 a top-off. It never makes up to less than the \
            start line, 250."
                .to_owned()
        )
    );
    assert!(say(&mut n, "ammo auto upto 0").is_err_and(|e| e.contains("from 1 to 10000")));
    assert!(say(&mut n, "ammo auto sideways").is_err());
    assert!(say(&mut n, "ammo sideways").is_err_and(|e| e.contains("/ra ammo [status")));
    assert_eq!(
        say(&mut n, "ammo stop"),
        Ok("Nothing is making ammunition.".to_owned())
    );
    assert!(say(&mut n, "ammo make").is_err(), "no bow in hand");
    assert_eq!(
        say(&mut n, "ammo show"),
        Ok("Make ammo is in the Settings window, on its Combat tab.".to_owned())
    );
    assert!(n.take_ammo_window());
    // The settings are kept for the next login.
    let n = Native::open(Some(&s.0), "Thistledown", "Mira");
    let a = n.combat.settings().ammo;
    assert!(a.when_low);
    assert_eq!(
        (a.tier().as_str(), a.below, a.up_to),
        ("Greater Prismatic", 250, 200)
    );
}

/// A list file gone from the disk is written whole again at the next change, not with only what
/// was changed since.
#[test]
fn a_list_file_removed_while_in_use_is_written_back_whole() {
    let s = Scratch::new("listgone");
    let f = Files::new(&s.0, "Thistledown", "Mira");
    let mut doc = f.load();
    doc.set_feature_text(
        "auto-buff.toml",
        "extra = [\"Focus Self\"]\nskip = [\"Armor Self\"]\n",
    )
    .expect("reads");
    doc.save(&f).expect("written");
    std::fs::remove_file(f.list_path("buff-profiles", "default")).expect("removed");
    doc.set_feature_text(
        "auto-buff.toml",
        "extra = [\"Heal Self\"]\nskip = [\"Armor Self\"]\n",
    )
    .expect("reads");
    doc.save(&f).expect("written");
    let back = f.load().feature_text("auto-buff.toml");
    assert!(back.contains("Heal Self"), "{back}");
    assert!(back.contains("Armor Self"), "{back}");
}

/// The format has no kind for an item's use: it is saved as the chat line that uses it.
#[test]
fn a_step_that_uses_an_item_is_saved_as_the_line_that_uses_it() {
    use crate::automation::route_edit::{step_value, Step};
    let here = crate::places::from_coords(42.0, 33.0, 0.0).expect("on the map");
    let step = step_value(&Step::Item("Stamped Town Network Gem".into()), &here);
    let route = Value::map()
        .with("kind", "once")
        .with("points", Value::from(vec![step]));
    let back = crate::navfile::parse(&nav::write(&route).expect("writes")).expect("reads");
    let p = &back.get("points").as_list().expect("points")[0];
    assert_eq!(p.get("kind").as_str(), Some("chat"));
    assert_eq!(
        p.get("text").as_str(),
        Some("/mt usei Stamped Town Network Gem")
    );
}
