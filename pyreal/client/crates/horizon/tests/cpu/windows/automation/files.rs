//! The Import Settings and Export Settings windows: opened from the Log tab, the import folder's
//! files listed and one picked, the report in each state (what comes in, left out, the world's
//! rules with their chips), Import, Undo Import, Cancel and the folders each asking once, the
//! export's kinds, ticks and name, and every line held to the interface's text rules.

use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::panels::automation::files::{
    left_out_lines, ExportPage, ExportPart, FilesRequest, FilesView, ImportPage, ImportReport,
    EXPORT_TIP, IMPORT_TIP, NOT_CHANGED,
};
use pyreal_horizon::ui::panels::automation::{Chip, Tab};
use pyreal_horizon::ui::panels::WindowId;
use pyreal_plugin_api::{BotFeature, BotRule};

use super::{breaks_text_rules, click, opened, ruled, texts};
use crate::Harness;

/// The report the host gives for the developer's hand-made `mira-hunting.usd`.
pub(crate) fn mira_report(combat: Chip) -> ImportReport {
    let combat_line = match combat {
        Chip::NotAllowed => "The monster rules are saved for Auto-Combat. Thistledown doesn't allow Auto-Combat, so its switch stays greyed.",
        Chip::AtTheKeyboard => "The monster rules are saved for Auto-Combat. Thistledown allows Auto-Combat only while you are at the keyboard.",
        _ => "The monster rules are saved for Auto-Combat. Thistledown allows Auto-Combat.",
    };
    let why = "Pyreal has no setting for this yet";
    ImportReport {
        kind: "A Virindi Tank settings profile".into(),
        rows: vec![
            ("Monster rules".into(), "4".into()),
            ("Buffs added and left out".into(), "2".into()),
            ("Items to keep buffed".into(), "2".into()),
            ("Kits, potions and food for Auto-Heal".into(), "1".into()),
            ("Item lists".into(), "4".into()),
            ("Options, by their Virindi Tank names".into(), "9".into()),
        ],
        left_out: vec![
            ("EnableCombat".into(), "Which features are switched on stays with your character".into()),
            ("SplitPeas".into(), why.into()),
            ("UseDispelDrum".into(), why.into()),
            ("NotAnOption".into(), "This isn't a Virindi Tank option Pyreal knows".into()),
            ("AutoCraftItems".into(), why.into()),
            ("IdleCraftCount_HealthKits".into(), why.into()),
            ("SpellCompMin-Critical".into(), why.into()),
            ("Ring on 1 monster rule".into(), "Auto-Combat doesn't cast rings yet".into()),
            ("Streak on 1 monster rule".into(), "Auto-Combat doesn't cast streaks yet".into()),
        ],
        not_in_world: vec![
            ("monster".into(), "Olthoi Queen of the Hidden Isle".into()),
            ("spell".into(), "spell 1234".into()),
        ],
        rules: vec![
            (combat_line.into(), combat),
            ("The buff settings are saved for Auto-Buff. Thistledown allows Auto-Buff.".into(), Chip::Allowed),
            ("The healing settings and item lists are saved for Auto-Heal. Thistledown hasn't published a rule for Auto-Heal.".into(), Chip::Unknown),
        ],
    }
}

pub(crate) fn import_page(report: Option<ImportReport>) -> ImportPage {
    ImportPage {
        files: vec![
            "Mira-hunting.usd".into(),
            "rynthai-settings.json".into(),
            "academy.utl".into(),
        ],
        picked: report.as_ref().map(|_| "Mira-hunting.usd".into()),
        into: Some("Mira on Thistledown".into()),
        report,
        folder: Some("/settings/plugin-data/dereth.plugins/import".into()),
        ..ImportPage::default()
    }
}

pub(crate) fn export_page(pyreal: bool) -> ExportPage {
    let part = |part: u8, label: &str, count: &str, ticked: bool| ExportPart {
        part,
        label: label.into(),
        count: count.into(),
        ticked,
    };
    ExportPage {
        from: "Mira on Thistledown".into(),
        kinds: vec!["A Virindi Tank settings profile".into(), "Pyreal settings".into()],
        kind: usize::from(pyreal),
        ticks: pyreal,
        name: if pyreal { "Mira.toml" } else { "Mira.usd" }.into(),
        parts: if pyreal {
            vec![
                part(0, "Monster rules", "42", true),
                part(1, "Auto-Buff profiles", "3", true),
                part(4, "Kits, potions and food for Auto-Heal", "4", true),
                part(6, "Buff Others profiles", "5", true),
                part(7, "Shop stock and prices", "4 items", false),
                part(8, "Options", "118", true),
            ]
        } else {
            vec![
                part(0, "Monster rules", "42", true),
                part(3, "Items to keep buffed", "6", true),
                part(4, "Kits, potions and food for Auto-Heal", "4", true),
                part(8, "Options, by their Virindi Tank names", "102", true),
            ]
        },
        left_out: vec![
            if pyreal {
                "Which features are switched on stays with Mira. The player who imports this chooses that for their own character."
            } else {
                "Shop stock and Buff Others profiles have no place in a Virindi Tank profile. Pyreal settings can carry them."
            }
            .into(),
            "Loot profiles and routes are already files other tools read.".into(),
        ],
        never: "An export never holds your Claude key, the Shop ledger, buyers' names, tells or chat.".into(),
        folder: Some("/settings/export".into()),
        kept: Some("/settings/automation".into()),
        ..ExportPage::default()
    }
}

fn state() -> GameState {
    ruled(&[
        (BotFeature::Combat, BotRule::Attended),
        (BotFeature::SelfBuff, BotRule::Allow),
    ])
}

/// The window `id` open on its own, with `view`.
pub(crate) fn with_window(id: WindowId, view: FilesView, state: &GameState) -> Harness {
    let mut h = Harness::with_built_in_art();
    h.frame(state);
    h.ui.windows.automation.files.view = view;
    h.ui.windows.open(id, 0.0);
    h.frame(state);
    h.frame(state);
    assert!(h.ui.windows.is_open(id));
    h
}

fn said(h: &Harness) -> Vec<String> {
    h.ui.windows.automation.files.texts.clone()
}

fn labels(h: &Harness) -> Vec<String> {
    h.ui.windows
        .automation
        .files
        .controls
        .iter()
        .map(|(l, _)| l.clone())
        .collect()
}

fn control(h: &Harness, label: &str) -> Rect {
    h.ui.windows
        .automation
        .files
        .controls
        .iter()
        .find(|(l, _)| l == label)
        .unwrap_or_else(|| panic!("no {label:?} in {:?}", labels(h)))
        .1
}

/// Click a control of the files windows.
fn press(h: &mut Harness, state: &GameState, label: &str) {
    let r = control(h, label);
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.frame(state);
    h.press();
    h.frame(state);
    h.release();
    h.frame(state);
    h.frame(state);
}

#[test]
fn the_log_tab_opens_import_settings_and_export_settings() {
    let s = state();
    let mut h = opened(&s, Tab::Log);
    let shown = texts(&h);
    assert!(shown.iter().any(|t| t == "Import Settings"), "{shown:?}");
    assert!(shown.iter().any(|t| t == "Export Settings"));
    super::hover(&mut h, &s, "Import Settings");
    assert!(texts(&h).iter().any(|t| t == IMPORT_TIP));
    super::hover(&mut h, &s, "Export Settings");
    assert!(texts(&h).iter().any(|t| t == EXPORT_TIP));
    click(&mut h, &s, "Import Settings");
    assert!(h.ui.windows.is_open(WindowId::ImportSettings));
    click(&mut h, &s, "Export Settings");
    assert!(h.ui.windows.is_open(WindowId::ExportSettings));
    assert!(
        h.ui.windows.automation.files.requests().is_empty(),
        "opening asks nothing"
    );
}

#[test]
fn with_no_files_the_window_says_where_to_put_one_and_import_is_greyed() {
    let s = state();
    let page = ImportPage {
        into: Some("Mira on Thistledown".into()),
        folder: Some("/import".into()),
        ..ImportPage::default()
    };
    let mut h = with_window(
        WindowId::ImportSettings,
        FilesView {
            import: page,
            ..FilesView::default()
        },
        &s,
    );
    assert!(
        said(&h)
            .iter()
            .any(|t| t.starts_with("No files in the import folder yet")),
        "{:?}",
        said(&h)
    );
    press(&mut h, &s, "Import");
    assert!(
        h.ui.windows.automation.files.requests().is_empty(),
        "nothing to import"
    );
    press(&mut h, &s, "Show the Import Folder");
    assert_eq!(
        h.ui.windows.automation.files.take_requests(),
        [FilesRequest::ShowFolder("/import".into())]
    );
}

#[test]
fn the_files_are_listed_and_picking_one_asks_for_its_report_and_changes_nothing() {
    let s = state();
    let mut h = with_window(
        WindowId::ImportSettings,
        FilesView {
            import: import_page(None),
            ..FilesView::default()
        },
        &s,
    );
    assert!(said(&h).iter().any(|t| t == "Pick a file"));
    press(&mut h, &s, "file");
    let list = control(&h, "file list");
    // The second file in the list.
    let row = list.h / 3.0;
    h.move_to(list.x + list.w / 2.0, list.y + row * 1.5);
    h.frame(&s);
    h.press();
    h.frame(&s);
    h.release();
    h.frame(&s);
    assert_eq!(
        h.ui.windows.automation.files.take_requests(),
        [FilesRequest::Pick("rynthai-settings.json".into())],
        "a pick asks for the report and nothing else"
    );
}

#[test]
fn the_report_shows_what_comes_in_left_out_by_name_and_the_rules_with_their_chips() {
    let s = state();
    let mut h = with_window(
        WindowId::ImportSettings,
        FilesView {
            import: import_page(Some(mira_report(Chip::AtTheKeyboard))),
            ..FilesView::default()
        },
        &s,
    );
    let t = said(&h);
    for want in [
        "A Virindi Tank settings profile",
        "Mira on Thistledown",
        "What Comes In",
        "Monster rules",
        "Options, by their Virindi Tank names",
        "9",
        "Left Out",
        "Server Rules",
        "At the keyboard",
        "Allowed",
        "Unknown",
        NOT_CHANGED,
    ] {
        assert!(t.iter().any(|x| x == want), "{want} in {t:?}");
    }
    let lines = left_out_lines(&mira_report(Chip::AtTheKeyboard));
    assert_eq!(
        lines[0],
        "7 things aren't brought in, such as EnableCombat and SplitPeas."
    );
    assert!(lines.iter().any(
        |l| l == "Ring on 1 monster rule isn't brought in. Auto-Combat doesn't cast rings yet."
    ));
    assert!(lines.iter().any(|l| l == "1 monster rule names creatures this world doesn't have. They are kept and used on worlds that have them."));
    for l in &lines {
        assert!(t.contains(l), "{l}");
    }
    // Show All names every one, and each name this world doesn't have.
    assert!(!t.iter().any(|x| x.starts_with("SpellCompMin-Critical:")));
    press(&mut h, &s, "Show All");
    let t = said(&h);
    for (n, why) in &mira_report(Chip::AtTheKeyboard).left_out {
        assert!(t.contains(&format!("{n}: {why}.")), "{n}");
    }
    assert!(t
        .iter()
        .any(|x| x == "Olthoi Queen of the Hidden Isle: Not in this world."));
    assert!(t.iter().any(|x| x == "spell 1234: Not in this world."));
    assert!(
        h.ui.windows.automation.files.requests().is_empty(),
        "showing more asks nothing"
    );
}

#[test]
fn import_asks_once_by_its_button_and_undo_import_shows_after() {
    let s = state();
    let mut h = with_window(
        WindowId::ImportSettings,
        FilesView {
            import: import_page(Some(mira_report(Chip::Allowed))),
            ..FilesView::default()
        },
        &s,
    );
    press(&mut h, &s, "Import");
    assert_eq!(
        h.ui.windows.automation.files.take_requests(),
        [FilesRequest::Import]
    );
    // The host's view after: done, and the undo offered.
    h.ui.windows.automation.files.view.import = ImportPage {
        line: Some(
            "Mira-hunting.usd was imported. The file isn't changed; Pyreal keeps its own copy."
                .into(),
        ),
        undo: Some("Mira-hunting.usd".into()),
        ..import_page(None)
    };
    h.frame(&s);
    h.frame(&s);
    assert!(said(&h)
        .iter()
        .any(|t| t.ends_with("Pyreal keeps its own copy.")));
    press(&mut h, &s, "Undo Import");
    assert_eq!(
        h.ui.windows.automation.files.take_requests(),
        [FilesRequest::Undo]
    );
    press(&mut h, &s, "Cancel");
    assert_eq!(
        h.ui.windows.automation.files.take_requests(),
        [FilesRequest::Cancel]
    );
    assert!(!h.ui.windows.is_open(WindowId::ImportSettings));
}

#[test]
fn with_no_character_import_is_greyed_and_the_window_says_to_log_in() {
    let s = state();
    let mut page = import_page(Some(mira_report(Chip::Allowed)));
    page.into = None;
    let mut h = with_window(
        WindowId::ImportSettings,
        FilesView {
            import: page,
            ..FilesView::default()
        },
        &s,
    );
    assert!(said(&h)
        .iter()
        .any(|t| t == "Log in with the character to import into."));
    press(&mut h, &s, "Import");
    assert!(h.ui.windows.automation.files.requests().is_empty());
}

#[test]
fn a_refused_features_rules_say_not_allowed_and_its_switch_stays_greyed() {
    let s = ruled(&[(BotFeature::Combat, BotRule::Deny)]);
    let h = with_window(
        WindowId::ImportSettings,
        FilesView {
            import: import_page(Some(mira_report(Chip::NotAllowed))),
            ..FilesView::default()
        },
        &s,
    );
    let t = said(&h);
    assert!(t.iter().any(|x| x == "Not allowed"));
    assert!(t.iter().any(|x| x.ends_with("so its switch stays greyed.")));
    // On the Automation window the imported feature's switch is greyed, and a click asks nothing.
    let mut a = opened(&s, Tab::AutoCombat);
    let row =
        a.ui.windows
            .automation
            .rows_drawn
            .iter()
            .find(|(n, ..)| n == "Auto-Combat")
            .cloned()
            .expect("the row");
    assert!(row.2, "greyed");
    let _ = click(&mut a, &s, "switch Auto-Combat");
    assert!(
        a.ui.windows.automation.requests().is_empty(),
        "a refused switch asks nothing"
    );
}

#[test]
fn the_export_lists_what_goes_and_ticks_only_pyreal_settings_with_shop_unticked() {
    let s = state();
    let mut h = with_window(
        WindowId::ExportSettings,
        FilesView {
            export: export_page(false),
            ..FilesView::default()
        },
        &s,
    );
    assert!(
        !labels(&h).iter().any(|l| l.starts_with("tick ")),
        "a VTank profile takes what it has a place for"
    );
    assert!(said(&h)
        .iter()
        .any(|t| t == "Options, by their Virindi Tank names"));
    h.ui.windows.automation.files.view.export = export_page(true);
    h.frame(&s);
    h.frame(&s);
    let ticks: Vec<String> = labels(&h)
        .into_iter()
        .filter(|l| l.starts_with("tick "))
        .collect();
    assert_eq!(ticks.len(), 6);
    let t = said(&h);
    assert!(t.iter().any(|x| x == "4 items"));
    assert!(t
        .iter()
        .any(|x| x.starts_with("Which features are switched on stays with Mira")));
    assert!(t.iter().any(|x| {
        x == "An export never holds your Claude key, the Shop ledger, buyers' names, tells or chat."
    }));
    press(&mut h, &s, "tick Shop stock and prices");
    assert_eq!(
        h.ui.windows.automation.files.take_requests(),
        [FilesRequest::Tick(7, true)]
    );
    press(&mut h, &s, "tick Monster rules");
    assert_eq!(
        h.ui.windows.automation.files.take_requests(),
        [FilesRequest::Tick(0, false)]
    );
}

#[test]
fn the_exports_kind_export_and_folders_each_ask_once_and_cancel_closes() {
    let s = state();
    let mut h = with_window(
        WindowId::ExportSettings,
        FilesView {
            export: export_page(false),
            ..FilesView::default()
        },
        &s,
    );
    press(&mut h, &s, "kind");
    let list = control(&h, "kind list");
    h.move_to(list.x + list.w / 2.0, list.y + list.h * 0.75);
    h.frame(&s);
    h.press();
    h.frame(&s);
    h.release();
    h.frame(&s);
    assert_eq!(
        h.ui.windows.automation.files.take_requests(),
        [FilesRequest::Kind(1)]
    );
    press(&mut h, &s, "Export");
    assert_eq!(
        h.ui.windows.automation.files.take_requests(),
        [FilesRequest::Export]
    );
    press(&mut h, &s, "Show the Export Folder");
    assert_eq!(
        h.ui.windows.automation.files.take_requests(),
        [FilesRequest::ShowFolder("/settings/export".into())]
    );
    press(&mut h, &s, "Show Them");
    assert_eq!(
        h.ui.windows.automation.files.take_requests(),
        [FilesRequest::ShowFolder("/settings/automation".into())]
    );
    // The name typed is the host's to keep.
    press(&mut h, &s, "file name");
    h.input.chars.push('x');
    h.frame(&s);
    let asked = h.ui.windows.automation.files.take_requests();
    assert_eq!(asked, [FilesRequest::Name("Mira.usdx".into())], "{asked:?}");
    press(&mut h, &s, "Cancel");
    assert!(!h.ui.windows.is_open(WindowId::ExportSettings));
    assert!(h.ui.windows.automation.files.requests().is_empty());
}

#[test]
fn every_line_the_files_windows_show_follows_the_text_rules() {
    let s = state();
    let mut all: Vec<String> = Vec::new();
    for c in [
        Chip::Allowed,
        Chip::AtTheKeyboard,
        Chip::NotAllowed,
        Chip::Unknown,
    ] {
        let mut h = with_window(
            WindowId::ImportSettings,
            FilesView {
                import: import_page(Some(mira_report(c))),
                ..FilesView::default()
            },
            &s,
        );
        press(&mut h, &s, "Show All");
        all.extend(said(&h));
    }
    for pyreal in [false, true] {
        let h = with_window(
            WindowId::ExportSettings,
            FilesView {
                export: export_page(pyreal),
                ..FilesView::default()
            },
            &s,
        );
        all.extend(said(&h));
    }
    all.extend([IMPORT_TIP.to_owned(), EXPORT_TIP.to_owned()]);
    let broken: Vec<(&str, &String)> = all
        .iter()
        .filter_map(|t| breaks_text_rules(t).map(|why| (why, t)))
        .collect();
    assert!(broken.is_empty(), "{broken:?}");
}
