//! Players' files: each reader against shared or documented files, the writers read back equal,
//! the report, the undo step, Pyreal's own layout and the move of earlier files, the export's
//! privacy, and a hostile set.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use pyreal_plugin_api::{BotFeature, BotRule, PolicyOrigin, PolicySource, Value, WorldPolicy};

use super::bundle::{Kind, Part, WorldNames};
use super::export::{self, ExportKind};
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

/// Every file under `dir` with its bytes.
fn tree(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![dir.to_owned()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else {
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
        Path::new("/s/automation").components().count() + 2
    );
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
    assert!(s.0.join("Thistledown/Mira.toml").exists());
    assert!(s.0.join("lists/monsters/default.toml").exists());
    assert!(s.0.join("lists/buff-profiles/default.toml").exists());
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
fn a_file_from_a_newer_pyreal_is_refused_with_a_line_and_never_written_over() {
    let s = Scratch::new("newer");
    let f = Files::new(&s.0, "Thistledown", "Mira");
    let newer = "format = 2\n[auto_combat]\nrange = 9.0\n";
    layout::write_file(&f.character_path(), newer.as_bytes()).expect("written");
    let mut doc = f.load();
    assert_eq!(doc.refused.len(), 1);
    let lines = doc.refusals();
    assert!(lines[0].contains("Mira.toml was not read"), "{lines:?}");
    assert!(lines[0].contains("newer Pyreal (format 2)"), "{lines:?}");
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
        .contains("does not read"));
    assert!(layout::read_doc("format = 1\n").is_ok());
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
    std::fs::write(
        s.0.join("Mira.buff-others.txt"),
        "on\tyes\npost\tthe Holtburg Lifestone\nline_max\t5\n",
    )
    .expect("old kept");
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
    assert!(s.0.join("lists/monsters/default.toml").exists());
    assert!(s.0.join("lists/buff-profiles/default.toml").exists());
    assert!(s.0.join("lists/heal/default.toml").exists());
    assert!(s.0.join("lists/buff-others/default.toml").exists());
    assert!(s.0.join("loot/academy.utl").exists());
    assert!(s.0.join("routes/home.nav").exists());
    for (n, _) in olds {
        assert!(!s.0.join(n).exists(), "{n} moved aside");
        assert!(s.0.join("old").join(n).exists(), "{n} kept in old/");
    }
    // The character's Buff Others state is its own.
    let kept = crate::automation::buff_others::Kept::from_table(&doc.kept("buff_others"));
    assert!(kept.on);
    assert_eq!(kept.post.as_deref(), Some("the Holtburg Lifestone"));
    assert_eq!(kept.options.get("line_max").map(String::as_str), Some("5"));
    assert!(!s.0.join("Mira.buff-others.txt").exists());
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
    let list = std::fs::read_to_string(auto.join("lists/monsters/default.toml")).expect("kept");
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
    assert!(b.left_out.iter().any(|l| l.name == "MinimumRingTargets"));
    assert!(b
        .left_out
        .iter()
        .any(|l| l.name.starts_with("Ring on 1 monster rule")));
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
    assert_eq!(b.sections["auto_combat"]["height"].as_str(), Some("high"));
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
    assert_eq!(b.sections["auto_loot"]["fellows"].as_bool(), Some(true));
    assert!((b.sections["auto_loot"]["range"].as_float().unwrap_or(0.0) - 12.0).abs() < 1e-6);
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
            Some(&"Pyreal has no setting for this yet"),
            "{name}"
        );
    }
    assert_eq!(
        left.get("EnableCombat"),
        Some(&"Which features are switched on stays with your character")
    );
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
        .filter(|l| !l.name.contains(" on "))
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
    let skip: Vec<&str> = buff["skip"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(toml::Value::as_str)
        .collect();
    assert_eq!(
        skip,
        ["spell 1234"],
        "a spell the world doesn't have is kept by its id"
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

#[test]
fn an_exported_profile_imports_back_to_the_same_settings() {
    let names = dereth();
    let b = usd::bundle(
        &usd::read(&fixture("files/mira-hunting.usd")).expect("reads"),
        &names,
    );
    let s = Scratch::new("usd-round");
    let f = Files::new(&s.0, "Thistledown", "Mira");
    let plan = import::Plan {
        file: "mira-hunting.usd".into(),
        content: Content::Settings(b),
        text: String::new(),
    };
    let mut sink = seed::SeedFile::for_world(&s.0, "Thistledown");
    let p = sink.path.clone();
    import::apply(&plan, &f, &mut sink, &p).expect("imported");
    let doc = f.load();
    let all: BTreeSet<Part> = Part::ALL.into_iter().collect();
    let text = export::text(&doc, ExportKind::Usd, &all, &names);
    let again = usd::bundle(&usd::read(&text).expect("reads"), &names);
    let first = export::sections(&doc);
    for (section, key) in [
        ("auto_combat", "monster"),
        ("auto_buff", "extra"),
        ("auto_buff", "item"),
        ("auto_heal", "item"),
        ("items", "assist"),
        ("items", "use"),
    ] {
        assert_eq!(
            again.sections.get(section).and_then(|t| t.get(key)),
            first.get(section).and_then(|t| t.get(key)),
            "{section}.{key}"
        );
    }
    for (section, key) in [
        ("auto_combat", "range"),
        ("auto_combat", "height"),
        ("auto_heal", "health_below"),
        ("auto_buff", "rebuff_minutes"),
        ("auto_loot", "fellows"),
    ] {
        assert_eq!(
            again.sections[section].get(key),
            first[section].get(key),
            "{section}.{key}"
        );
    }
    // The plugins' reader and the Tank's layout: a count, eight tables.
    assert!(text.starts_with("8\r\n"));
    assert!(crate::usdfile::parse(&text).is_ok());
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
        .expect_err("no route");
    assert!(e.contains("no NAV: block"), "{e}");
    // A keyword this reader doesn't know is kept by its name.
    let m = metaf::parse("STATE: {S} ~~ {\n\tIF:\tMainLuckGE 50\n\t\tDO:\tNone\n~~ }\n")
        .expect("reads");
    let r = &m.get("rules").as_list().expect("rules")[0];
    assert_eq!(
        r.get("condition").get("kind").as_str(),
        Some("unknown:MainLuckGE")
    );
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
    assert!(
        metaf::parse("STATE: {S} ~~ {\n\tIF:\tNoKillsInMins -1\n\t\tDO:\tNone\n~~ }\n").is_err()
    );
}

// ---- RynthAi ----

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
            ("Mattekar", 9)
        ]
    );
    assert_eq!(
        rules[3]["attack"].as_bool(),
        Some(false),
        "UseBolt off is attack off"
    );
    assert!(b
        .left_out
        .iter()
        .any(|l| l.name == "Kite on 1 monster rule"));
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
    assert_eq!(b.sections["auto_loot"]["fellows"].as_bool(), Some(true));
    assert_eq!(
        b.sections["auto_loot"]["combine_bags"].as_bool(),
        Some(false)
    );
    assert_eq!(rows_of(&b.sections["auto_buff"], "item").len(), 2);
    assert_eq!(
        rows_of(&b.sections["items"], "assist")[0]["kind"].as_str(),
        Some("kit")
    );
    let left: Vec<&str> = b.left_out.iter().map(|l| l.name.as_str()).collect();
    for n in [
        "EnableCombat",
        "WindowX",
        "UseRecklessness",
        "DfHeightRotation",
        "UseRing on 1 monster rule",
    ] {
        assert!(left.contains(&n), "{n} in {left:?}");
    }
    // The Shop's ledger and buyers are never read.
    assert!(!left.iter().any(|l| l.contains("TradeShop")));
    assert!(!format!("{:?}", b.sections).contains("Someone"));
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
    let left: Vec<&str> = b.left_out.iter().map(|l| l.name.as_str()).collect();
    assert!(left.contains(&"TargetLock"), "{left:?}");
    assert!(left.contains(&"BlacklistTimeoutSec"), "{left:?}");
    // RynthAi's 0 turns the no-progress timeout off, which isn't carried as ten seconds.
    let b = read(r#"{"TargetNoProgressTimeoutSec": 0}"#);
    assert!(!b
        .sections
        .get("auto_combat")
        .is_some_and(|t| t.contains_key("give_up_seconds")));
    assert!(b
        .left_out
        .iter()
        .any(|l| l.name == "TargetNoProgressTimeoutSec"));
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
        r#"{"ApproachRange": 4, "HealOthersAt": 50, "T2Speed": 1.0, "MineOnly": true,
            "AmmoRules": [], "MacroSettingsIdx": 1, "WindowX": 3}"#,
    )
    .expect("reads");
    let b = rynth::bundle(kind, &v, &dereth());
    let left: Vec<&str> = b.left_out.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(left, ["WindowX"]);
    assert!(b.sections.is_empty(), "{:?}", b.sections);
}

#[test]
fn rynthai_loot_ownership_sets_auto_loots_loot_from() {
    for (ownership, fellows, all) in [(0, false, false), (1, true, false), (2, true, true)] {
        let (kind, v) = rynth::read(&format!("{{\"LootOwnership\": {ownership}}}")).expect("reads");
        let b = rynth::bundle(kind, &v, &dereth());
        let loot = &b.sections["auto_loot"];
        assert_eq!(loot["fellows"].as_bool(), Some(fellows), "{ownership}");
        assert_eq!(loot["all_corpses"].as_bool(), Some(all), "{ownership}");
        let (s, _, _) =
            crate::automation::inventory::loot_settings(&toml::to_string(loot).expect("text"));
        assert_eq!((s.fellows, s.all_corpses), (fellows, all), "{ownership}");
    }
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
    assert_eq!(safe["after_death"].as_str(), Some("go_back"));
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

#[test]
fn vtank_target_lock_and_blacklist_timeout_are_left_out_not_mapped_to_other_settings() {
    let u = usd::Usd {
        tables: vec![(
            "Settings".into(),
            usd::Table {
                columns: vec!["Setting".into(), "Value".into()],
                rows: vec![
                    vec![usd::Cell::Str("TargetLock".into()), usd::Cell::Bool(true)],
                    vec![
                        usd::Cell::Str("BlacklistMonsterTimeoutSeconds".into()),
                        usd::Cell::Int(45),
                    ],
                ],
            },
        )],
    };
    let b = usd::bundle(&u, &dereth());
    let combat = b.sections.get("auto_combat");
    assert!(!combat.is_some_and(|t| t.contains_key("selected_first")));
    assert!(!combat.is_some_and(|t| t.contains_key("give_up_seconds")));
    let left: Vec<&str> = b.left_out.iter().map(|l| l.name.as_str()).collect();
    assert!(left.contains(&"TargetLock"), "{left:?}");
    assert!(left.contains(&"BlacklistMonsterTimeoutSeconds"), "{left:?}");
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
    assert_eq!(rows.get("Options, by their Virindi Tank names"), Some(&"9"));
    let marked: Vec<(&str, &str)> = r
        .not_in_world
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    assert!(
        marked.contains(&("monster", "Olthoi Queen of the Hidden Isle")),
        "{marked:?}"
    );
    assert!(marked.contains(&("spell", "spell 1234")), "{marked:?}");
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
    assert!(s.0.join("loot/looter.utl").exists());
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
            .any(|l| l.name == "Blue things" && l.why.contains("colour")),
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

#[test]
fn a_pyreal_export_imports_with_its_report_and_never_carries_switches() {
    let names = dereth();
    let s = Scratch::new("pyreal-round");
    let f = Files::new(&s.0, "Thistledown", "Mira");
    let plan = plan_of("files/mira-hunting.usd", &names);
    let mut sink = seed::SeedFile::for_world(&s.0, "Thistledown");
    let p = sink.path.clone();
    import::apply(&plan, &f, &mut sink, &p).expect("imported");
    let mut doc = f.load();
    doc.set_kept(
        "buff_others",
        toml::Table::from_iter([("on".to_owned(), true.into())]),
    );
    let text = export::text(
        &doc,
        ExportKind::Pyreal,
        &export::ticked_at_first(ExportKind::Pyreal),
        &names,
    );
    assert!(text.starts_with("format = 1\n"));
    assert!(!text.contains("[kept"), "{text}");
    assert!(!text.contains("on = true"), "{text}");
    let back = import::read("Mira.toml", text.as_bytes(), &names).expect("reads");
    let Content::Settings(b) = &back.content else {
        panic!("settings")
    };
    assert_eq!(b.kind, Kind::Pyreal);
    assert_eq!(b.count(Part::Monsters), 4);
    let r = import::report(
        &back,
        "Borin",
        "Thistledown",
        &WorldPolicy::default(),
        &origin(),
        &names,
    );
    assert!(r.rows.iter().any(|(l, n)| l == "Monster rules" && n == "4"));
    assert!(r.rows.iter().any(|(l, _)| l == "Options"));
    // A newer Pyreal's export is refused with a line.
    let newer = text.replacen("format = 1", "format = 7", 1);
    let e = import::read("new.toml", newer.as_bytes(), &names).expect_err("newer");
    assert!(e.contains("newer Pyreal (format 7)"), "{e}");
}

#[test]
fn shop_stock_starts_unticked_and_the_ticks_choose_what_goes() {
    let mut doc = layout::Doc::default();
    doc.set_feature_text(
        "shop.toml",
        "[[stock]]\nname = \"Taper\"\ncount = 50\nprice = 20\n",
    )
    .expect("reads");
    doc.set_feature_text("auto-heal.toml", "health_below = 50\n")
        .expect("reads");
    let first = export::ticked_at_first(ExportKind::Pyreal);
    assert!(!first.contains(&Part::Shop));
    assert!(first.contains(&Part::Monsters) && first.contains(&Part::Options));
    let names = super::bundle::NoNames;
    assert!(!export::text(&doc, ExportKind::Pyreal, &first, &names).contains("Taper"));
    let mut all = first.clone();
    all.insert(Part::Shop);
    assert!(export::text(&doc, ExportKind::Pyreal, &all, &names).contains("Taper"));
    let only_shop: BTreeSet<Part> = [Part::Shop].into_iter().collect();
    assert!(!export::text(&doc, ExportKind::Pyreal, &only_shop, &names).contains("health_below"));
    // A VTank profile has no place for the Shop: it never goes, ticked or not.
    assert!(!export::text(&doc, ExportKind::Usd, &all, &names).contains("Taper"));
}

#[test]
fn an_export_holds_no_key_ledger_buyers_tells_or_chat() {
    const SALTS: [&str; 7] = [
        "sk-ant-api03-SALT",
        "LEDGER-SALT",
        "Buyer Zed SALT",
        "tell SALT",
        "chat SALT",
        "Friend SALT",
        "Ignored SALT",
    ];
    let mut doc = layout::Doc::default();
    doc.set_feature_text(
        "shop.toml",
        "ai_key = \"sk-ant-api03-SALT\"\n[[stock]]\nname = \"Taper\"\ncount = 5\nprice = 9\nbuyer = \"Buyer Zed SALT\"\n[[ledger]]\nentry = \"LEDGER-SALT\"\n",
    )
    .expect("reads");
    doc.set_feature_text(
        "buff-others.toml",
        "friends = [\"Friend SALT\"]\nignore = [\"Ignored SALT\"]\nlast_tells = [\"tell SALT\"]\nline_max = 4\n",
    )
    .expect("reads");
    doc.set_feature_text(
        "auto-combat.toml",
        "chat_log = \"chat SALT\"\nrange = 20.0\napi_token = \"sk-ant-api03-SALT\"\n",
    )
    .expect("reads");
    doc.set_kept(
        "buff_others",
        toml::Table::from_iter([("post".to_owned(), "tell SALT".into())]),
    );
    let names = super::bundle::NoNames;
    let all: BTreeSet<Part> = Part::ALL.into_iter().collect();
    for kind in [ExportKind::Usd, ExportKind::Pyreal] {
        let bytes = export::text(&doc, kind, &all, &names).into_bytes();
        for salt in SALTS {
            assert!(
                !bytes.windows(salt.len()).any(|w| w == salt.as_bytes()),
                "{kind:?} holds {salt}"
            );
        }
    }
    // What may go, goes.
    let t = export::text(&doc, ExportKind::Pyreal, &all, &names);
    assert!(t.contains("Taper") && t.contains("line_max"));
    // An imported Pyreal file can't bring them either.
    let salted = "format = 1\n[buff_others]\nfriends = [\"Friend SALT\"]\nline_max = 3\n[auto_combat]\nchat_log = \"chat SALT\"\n[kept.buff_others]\non = true\n";
    let p = import::read("x.toml", salted.as_bytes(), &names).expect("reads");
    let Content::Settings(b) = &p.content else {
        panic!("settings")
    };
    let shown = format!("{:?}", b.sections);
    assert!(!shown.contains("SALT"), "{shown}");
    assert!(b.left_out.iter().any(|l| l.name == "buff_others.friends"));
    assert!(b.left_out.iter().any(|l| l.name == "kept"));
}

#[test]
fn an_export_goes_to_the_export_folder_beside_any_of_its_name() {
    let s = Scratch::new("export");
    let a = export::save(&s.0.join("export"), "Mira", ExportKind::Usd, "8\r\n").expect("saved");
    assert!(a.ends_with("export/Mira.usd"));
    let b = export::save(&s.0.join("export"), "Mira.usd", ExportKind::Usd, "8\r\n").expect("saved");
    assert!(b.ends_with("export/Mira (2).usd"));
    let c = export::save(
        &s.0.join("export"),
        "../../evil",
        ExportKind::Pyreal,
        "format = 1\n",
    )
    .expect("saved");
    assert!(c.starts_with(s.0.join("export")), "{}", c.display());
    assert_eq!(
        export::offered_name("Sir O'Brien", ExportKind::Pyreal),
        "Sir O'Brien.toml"
    );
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
    assert!(s.0.join("automation/loot/escape.utl").exists());
    assert!(s.0.join("automation/routes/escape.nav").exists());
    // The profile named with a path is looked for in loot/ under its own name only.
    let n = crate::automation::Native::open(Some(&s.0), "../../World", "../Mira");
    assert!(n.files().is_some());
}

// ---- The windows' side ----

#[test]
fn the_desk_waits_longer_after_each_file_that_does_not_read() {
    use super::desk::{Desk, FilesAsk, Scene};
    let policy = WorldPolicy::default();
    let o = origin();
    let scene = Scene {
        native: None,
        world: "Thistledown",
        policy: &policy,
        origin: &o,
        settings: None,
    };
    let mut d = Desk::default();
    let mut read = |_: &str| Some(b"not a profile at all".to_vec());
    d.ask(FilesAsk::Pick("bad.usd".into()), 0.0, &scene, &mut read);
    let v = d.import_view(
        &[
            "import/bad.usd".into(),
            "import/sub/x.usd".into(),
            "other.txt".into(),
        ],
        None,
        &scene,
    );
    assert_eq!(v.files, ["bad.usd"]);
    assert!(
        v.line
            .as_deref()
            .is_some_and(|l| l.contains("could not be read")),
        "{:?}",
        v.line
    );
    d.ask(FilesAsk::Pick("bad.usd".into()), 10.0, &scene, &mut read);
    let v = d.import_view(&[], None, &scene);
    assert!(
        v.line
            .as_deref()
            .is_some_and(|l| l.contains("tried again in 20 seconds")),
        "{:?}",
        v.line
    );
    d.ask(FilesAsk::Pick("bad.usd".into()), 31.0, &scene, &mut read);
    d.ask(FilesAsk::Pick("bad.usd".into()), 60.0, &scene, &mut read);
    let v = d.import_view(&[], None, &scene);
    assert!(
        v.line
            .as_deref()
            .is_some_and(|l| l.contains("2 times") && l.contains("31 seconds")),
        "{:?}",
        v.line
    );
    assert_eq!(super::desk::wait_after(1), crate::import::REFUSED_WAIT);
    assert_eq!(
        super::desk::wait_after(3),
        crate::import::REFUSED_WAIT * 4.0
    );
    // A name with a path is refused before anything is read.
    let mut never = |_: &str| -> Option<Vec<u8>> { panic!("read") };
    d.ask(FilesAsk::Pick("../x.usd".into()), 100.0, &scene, &mut never);
    assert!(d
        .import_view(&[], None, &scene)
        .line
        .is_some_and(|l| l.contains("isn't a file in the import folder")));
    // Import with no character logged in changes nothing.
    assert!(!d.ask(FilesAsk::Import, 100.0, &scene, &mut read));
}

/// Keep Hunting's Staying Safe settings live in the character's own file of this layout, read
/// back at the next login, and go out in a Pyreal export as options; its switch never does.
#[test]
fn keep_huntings_settings_are_kept_in_the_characters_file_and_exported_without_its_switch() {
    use crate::automation::away::{AfterDeath, StaySafe};
    use crate::automation::Native;
    let s = Scratch::new("keep-hunting");
    let safe = StaySafe {
        after_death: AfterDeath::LeaveCorpse,
        deaths: 5,
        within_minutes: 60,
        hours: 6,
        log_out_minutes: 15,
    };
    let mut n = Native::open(Some(&s.0), "Thistledown", "Ethangar");
    n.set_stay_safe(safe);
    n.engine
        .set_feature(&mut n.world, BotFeature::CombatUnattended, true)
        .expect("allowed");
    let path = s.0.join("automation/Thistledown/Ethangar.toml");
    let text = std::fs::read_to_string(&path).expect("the character's file");
    assert!(text.starts_with("format = 1\n"), "{text}");
    let doc = layout::read_doc(&text).expect("reads");
    let t = doc
        .get("keep_hunting")
        .and_then(toml::Value::as_table)
        .expect("a [keep_hunting] table");
    assert_eq!(t.get("deaths").and_then(toml::Value::as_integer), Some(5));
    assert_eq!(
        t.get("after_death").and_then(toml::Value::as_str),
        Some("leave_corpse")
    );
    assert!(!t.contains_key("on"));
    assert!(
        !text.contains("combat_unattended"),
        "the switch is not kept: {text}"
    );
    // The next login reads them back, and the engine's limits follow.
    let again = Native::open(Some(&s.0), "Thistledown", "Ethangar");
    assert_eq!(again.away_host.stay_safe, safe);
    assert_eq!(again.engine.watchdog().limits.deaths, 5);
    assert!(!again.away.settings().corpse);
    // A Pyreal export carries them as options, never a switch.
    let f = Files::new(&s.0.join("automation"), "Thistledown", "Ethangar");
    let doc = f.load();
    let sections = export::sections(&doc);
    assert!(sections.contains_key("keep_hunting"));
    assert!(export::count(&sections, Part::Options) >= 5);
    let text = export::text(
        &doc,
        ExportKind::Pyreal,
        &export::ticked_at_first(ExportKind::Pyreal),
        &super::bundle::NoNames,
    );
    let out = layout::read_doc(&text).expect("the export reads");
    let kept = out
        .get("keep_hunting")
        .and_then(toml::Value::as_table)
        .expect("exported");
    assert_eq!(kept.get("hours").and_then(toml::Value::as_integer), Some(6));
    assert!(!text.contains("on = "), "{text}");
    // Without Options ticked it stays out.
    let without: BTreeSet<Part> = export::ticked_at_first(ExportKind::Pyreal)
        .into_iter()
        .filter(|p| *p != Part::Options)
        .collect();
    let text = export::text(&doc, ExportKind::Pyreal, &without, &super::bundle::NoNames);
    assert!(!text.contains("keep_hunting"), "{text}");
}

// ---- Auto-Loot's and Auto-Sell's rows ----

#[test]
fn a_rows_settings_take_effect_at_once_are_kept_as_import_keeps_them_and_are_refused_where_denied()
{
    use crate::automation::{LootChange, Native, SellChange};
    let s = Scratch::new("rows");
    let loot = s.0.join("automation/loot");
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
    assert_eq!(n.loot_choice().1, None);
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
    n.set_loot(LootChange::Range(35)).expect("taken");
    n.set_sell(SellChange::Junk(false)).expect("taken");
    n.set_sell(SellChange::FreeSlots(5)).expect("taken");
    for (name, count) in [
        ("Mana Scarab", 10),
        ("Healing Kit", 3),
        ("mana scarab", 20),
        ("Healing Kit", 0),
    ] {
        n.set_sell(SellChange::Restock {
            name: name.into(),
            count,
        })
        .expect("taken");
    }
    let log: Vec<String> = n.engine.log().lines().map(|l| l.text.clone()).collect();
    assert!(
        log.iter()
            .any(|l| l == "Auto-Loot: fellows was set to yes."),
        "the engine took it: {log:?}"
    );
    let file = std::fs::read_to_string(s.0.join("automation/Thistledown/Mira.toml")).expect("kept");
    assert!(file.starts_with("format = 1\n"), "{file}");
    // Read back as a new login reads it.
    let again = Native::open(Some(&s.0), "Thistledown", "Mira");
    let (l, profile) = again.loot_choice();
    assert_eq!(profile.as_deref(), Some("Rares.utl"));
    assert!(l.fellows && (l.range - 35.0).abs() < f32::EPSILON);
    assert_eq!(again.looting.profile_name(), Some("Rares.utl"));
    let sell = again.sell_choice();
    assert!(!sell.junk && sell.free_slots == 5);
    assert_eq!(
        sell.restock,
        [pyreal_automation::Restock {
            name: "Mana Scarab".into(),
            count: 20
        }]
    );
    // None: the Keep marks only, the key gone from the file.
    n.set_loot(LootChange::Profile(None)).expect("taken");
    assert_eq!(n.looting.profile_name(), None);
    assert!(n.loot_rules().is_empty());
    let file = std::fs::read_to_string(s.0.join("automation/Thistledown/Mira.toml")).expect("kept");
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
        "This server does not allow Auto-Loot. The server says: \"No looting bots.\""
    );
    assert!(n.set_sell(SellChange::Junk(true)).is_err());
    let after =
        std::fs::read_to_string(s.0.join("automation/Thistledown/Mira.toml")).expect("kept");
    assert_eq!(after, file, "nothing written");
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
        "A meta. It goes to your metas folder, and nothing turns it on"
    );
    let mut sink = seed::SeedFile::for_world(&s.0, "Thistledown");
    let p = s.0.join("seed.json");
    import::apply(&plan, &f, &mut sink, &p).expect("imported");
    assert!(f.metas_dir().join("hunt.af").exists());
    assert!(!f.character_path().exists(), "no settings change");
}
