//! Players' files through the real client: a VTank profile put in the import folder is listed,
//! read into its report with nothing changed, imported into the running engine as one step with
//! the switches kept, undone, and exported as Pyreal settings.

use pyreal_plugin_api::{BotFeature, BotRule, WorldPolicy};
use pyreal_plugin_host::automation::files::desk::FilesAsk;
use pyreal_plugin_host::automation::files::export::ExportKind;
use pyreal_plugin_host::automation::files::import::RuleChip;
use pyreal_plugin_host::automation::Ask;
use pyreal_plugin_host::MemoryFiles;
use pyreal_testkit::plugins::PluginRun;

const PROFILE: &str =
    include_str!("../../../../../core/plugin-host/tests/fixtures/files/mira-hunting.usd");

/// The monster rules the engine fights by now, by name, with their priorities.
fn rules(run: &mut PluginRun) -> Vec<(String, i32)> {
    run.host()
        .automation()
        .expect("an engine")
        .combat
        .settings()
        .rules
        .rules
        .iter()
        .filter(|r| !r.name.is_empty())
        .map(|r| (r.name.clone(), r.priority))
        .collect()
}

#[test]
fn a_profile_from_the_import_folder_is_reported_imported_undone_and_exported() {
    let mut dir = pyreal_dat::testing::ScratchDir::new("players-files").expect("a scratch folder");
    let mut files = MemoryFiles::default();
    files.files.insert(
        ("dereth.plugins".into(), "import/mira-hunting.usd".into()),
        PROFILE.as_bytes().to_vec(),
    );
    let mut run = PluginRun::new().with_files(Box::new(files));
    run.host().set_automation_dir(Some(dir.path().to_owned()));
    let mut policy = WorldPolicy::unpublished();
    policy.published = true;
    policy
        .bots
        .rules
        .insert(BotFeature::Combat.key().into(), BotRule::Deny);
    run.host().set_world_policy(policy);
    run.scripted_world("Alba", Vec::new());
    run.advance(0.5);
    run.host()
        .ask_automation(Ask::Switch(BotFeature::Vitals, true));
    run.advance(0.5);
    // Listed, and read into its report: nothing changes yet.
    let v = run.host().import_view();
    assert_eq!(v.files, ["mira-hunting.usd"]);
    let into = v.into.clone().expect("the character");
    assert!(into.starts_with("Alba on "), "{into}");
    let before = std::fs::read_dir(dir.path().join("automation"))
        .map(|d| d.count())
        .unwrap_or(0);
    run.host()
        .files_ask(FilesAsk::Pick("mira-hunting.usd".into()));
    let v = run.host().import_view();
    let report = v.report.expect("the report");
    assert!(
        report
            .rows
            .iter()
            .any(|(l, n)| l == "Monster rules" && n == "4"),
        "{:?}",
        report.rows
    );
    let combat = report
        .rules
        .iter()
        .find(|(f, ..)| *f == BotFeature::Combat)
        .expect("Auto-Combat's line");
    assert_eq!(combat.2, RuleChip::NotAllowed);
    assert!(
        combat.1.ends_with("so its switch stays greyed."),
        "{}",
        combat.1
    );
    assert!(report.left_out.iter().any(|l| l.name == "SplitPeas"));
    assert_eq!(
        std::fs::read_dir(dir.path().join("automation"))
            .map(|d| d.count())
            .unwrap_or(0),
        before,
        "reading the report wrote nothing"
    );
    assert!(rules(&mut run).is_empty());
    // Imported: the engine fights by the profile's rules, the switch left on stays on.
    run.host().files_ask(FilesAsk::Import);
    run.advance(0.5);
    let now = rules(&mut run);
    assert!(now.contains(&("Drudge Skulker".to_owned(), 2)), "{now:?}");
    assert!(
        now.contains(&("Mosswart Worshipper".to_owned(), -1)),
        "{now:?}"
    );
    let n = run.host().automation().expect("engine");
    assert!(n.engine.is_on(BotFeature::Vitals), "Auto-Heal stays on");
    assert!(!n.engine.is_on(BotFeature::Combat));
    assert!(run.host().import_view().undo.is_some());
    // The refused feature stays off when asked on.
    run.host()
        .ask_automation(Ask::Switch(BotFeature::Combat, true));
    run.advance(0.5);
    assert!(!run
        .host()
        .automation()
        .expect("engine")
        .engine
        .is_on(BotFeature::Combat));
    // Exported as Pyreal settings, to the export folder.
    run.host().files_ask(FilesAsk::Kind(ExportKind::Pyreal));
    run.host().files_ask(FilesAsk::Export);
    let line = run.host().export_view().line.expect("a line");
    assert!(line.starts_with("Exported to Alba.toml"), "{line}");
    let text =
        std::fs::read_to_string(dir.path().join("export").join("Alba.toml")).expect("the export");
    assert!(text.starts_with("format = 1\n"));
    assert!(text.contains("Drudge Skulker"));
    // Undone: the rules are gone and the engine reads its settings as before.
    run.host().files_ask(FilesAsk::Undo);
    run.advance(0.5);
    assert!(rules(&mut run).is_empty(), "{:?}", rules(&mut run));
    assert!(run
        .host()
        .automation()
        .expect("engine")
        .engine
        .is_on(BotFeature::Vitals));
    dir.cleanup().expect("cleaned up");
}

const SEED: &str =
    include_str!("../../../../../core/plugin-host/tests/fixtures/files/ub-mob-seed.json");

/// The weakness tables and the players' files together: a profile's monster rule for a creature
/// the world's tables do not have is named in the report, and an imported damage seed fills the
/// learned rows, marked as imported, until it is undone.
#[test]
fn an_imported_damage_seed_fills_learned_rows_and_unknown_monsters_are_named() {
    let mut dir = pyreal_dat::testing::ScratchDir::new("players-files-seed").expect("a scratch");
    let mut files = MemoryFiles::default();
    for (name, text) in [("mira-hunting.usd", PROFILE), ("ub-mob-seed.json", SEED)] {
        files.files.insert(
            ("dereth.plugins".into(), format!("import/{name}")),
            text.as_bytes().to_vec(),
        );
    }
    let mut run = PluginRun::new().with_files(Box::new(files));
    run.host().set_automation_dir(Some(dir.path().to_owned()));
    run.scripted_world("Alba", Vec::new());
    run.advance(0.5);
    // The profile: of its three monsters, End of Retail's table lacks the Olthoi Queen.
    run.host()
        .files_ask(FilesAsk::Pick("mira-hunting.usd".into()));
    let report = run.host().import_view().report.expect("the report");
    let monsters: Vec<&str> = report
        .not_in_world
        .iter()
        .filter(|(what, _)| what == "monster")
        .map(|(_, n)| n.as_str())
        .collect();
    assert_eq!(
        monsters,
        ["Olthoi Queen of the Hidden Isle"],
        "{:?}",
        report.not_in_world
    );
    run.host().files_ask(FilesAsk::Cancel);
    // The seed: imported, its two rows join the learned rows as a seed (the row of one element
    // is not read, so no table or seed knows it).
    run.host()
        .files_ask(FilesAsk::Pick("ub-mob-seed.json".into()));
    run.host().files_ask(FilesAsk::Import);
    run.advance(0.5);
    assert_eq!(run.host().weakness_words("One Element Only"), None);
    let seeded = run
        .host()
        .automation()
        .expect("an engine")
        .weakness
        .shared
        .borrow()
        .learned
        .seed()
        .len();
    assert_eq!(seeded, 2, "the seed's two rows");
    assert!(run.host().import_view().undo.is_some());
    // Undone: the seed goes with its file.
    run.host().files_ask(FilesAsk::Undo);
    run.advance(0.5);
    let seeded = run
        .host()
        .automation()
        .expect("an engine")
        .weakness
        .shared
        .borrow()
        .learned
        .seed()
        .len();
    assert_eq!(seeded, 0);
    dir.cleanup().expect("cleaned up");
}
