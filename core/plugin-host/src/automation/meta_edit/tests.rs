use super::*;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/metas")
        .join(name)
}

/// What RynthAi 2026.12.12.2 wrote for `name` after reading it (its own `AfFileParser` or
/// `MetFileParser`, then `AfFileWriter.SaveToString`), kept beside it as `<name>.rynthai`.
fn rynthai_text(name: &str) -> String {
    String::from_utf8(std::fs::read(fixture(&format!("{name}.rynthai"))).unwrap()).unwrap()
}

#[test]
fn every_fixture_reads_and_writes_back_as_rynthai_writes_it() {
    // test.met is left out. Its lines end in a lone line feed, which RynthAi's byte counts
    // misread and this reader counts as main's does.
    for name in [
        "every-word.af",
        "blank.af",
        "navdata.af",
        "hunt.af",
        "hunt.met",
    ] {
        let meta = load(&fixture(name));
        let ours = af_write::write(&meta.rules, &meta.navs);
        // RynthAi loses a name with a comma in it and what follows a `~~` in an expression, which
        // are kept here.
        let rynthai = rynthai_text(name)
            .replace(
                "MobsInDist_Name 5.5  Sneaker {Drudge}",
                "MobsInDist_Name 3 5.5 {Drudge, Sneaker}",
            )
            .replace(
                "Expr getcharintprop[25]<30 ~~ inside",
                "Expr {getcharintprop[25]<30 ~~ inside}",
            );
        assert_eq!(ours, rynthai, "{name}");
    }
}

#[test]
fn what_is_written_reads_back_and_writes_the_same_text() {
    for name in ["hunt.af", "hunt.met", "navdata.af"] {
        let meta = load(&fixture(name));
        let text = af_write::write(&meta.rules, &meta.navs);
        let again = af_read::read(&text);
        assert_eq!(again.rules.len(), meta.rules.len(), "{name}");
        assert_eq!(af_write::write(&again.rules, &again.navs), text, "{name}");
    }
}

#[test]
fn unknown_words_are_warned_of_by_rule_in_plain_sentences() {
    let meta = load(&fixture("every-word.af"));
    assert_eq!(
        meta.warnings,
        [
            "Rule 21 of state Hunt has the unknown condition word 'Bogus', which never matches.",
            "Rule 21 of state Hunt has the unknown action word 'Mystery', which does nothing.",
        ]
    );
    assert_eq!(meta.rules.len(), 28);
    assert_eq!(meta.start_state(), "Default");
    assert!(load(&fixture("blank.af")).is_blank());
}

#[test]
fn a_rule_s_name_and_disabled_mark_come_back_from_their_comment_lines() {
    let meta = load(&fixture("every-word.af"));
    assert_eq!(meta.rules[0].name, "First rule");
    assert!(!meta.rules[1].enabled);
    assert_eq!(af_read::rule_name("~~ @names x"), None);
    assert_eq!(af_read::rule_name("~~ @name"), None);
    assert_eq!(af_read::rule_name("~~ @NAME  Go "), Some("Go".into()));
}

#[test]
fn the_data_keeps_rynthai_s_encodings() {
    let meta = load(&fixture("every-word.af"));
    let all = &meta.rules[2];
    let not_all = &all.children[4].children[2];
    assert_eq!(not_all.condition, Cond::Not);
    assert_eq!(not_all.children[0].condition, Cond::All);
    assert_eq!(
        not_all.children[0].children[0].condition_data,
        "Mana Stone,5"
    );
    let acts = &all.action_children;
    assert_eq!(acts[5].action_data, "Default;10;60");
    assert_eq!(acts[7].action_data, "doors;OpenDoors");
    assert_eq!(acts[8].action_data, "EnableCombat;true");
    assert_eq!(acts[9].action_data, "Remote;<view/>");
    assert_eq!(meta.rules[4].condition_data, "2,20");
}

#[test]
fn route_names_lose_stray_brackets_and_keep_inner_ones() {
    assert_eq!(clean_nav_name(" [None] "), "None");
    assert_eq!(clean_nav_name("None]"), "None");
    assert_eq!(clean_nav_name("[None"), "None");
    assert_eq!(clean_nav_name("Hive [East]"), "Hive [East]");
    assert_eq!(clean_nav_name("[a] [b]"), "[a] [b]");
    assert!(is_none_route("[none]"));
}

#[test]
fn a_met_route_named_with_a_letter_outside_ascii_reads_without_a_panic() {
    // "Walk" with its second letter a Latin-1 byte: read lossily, the name's last 4 bytes start
    // inside a character.
    let mut data = std::fs::read(fixture("test.met")).unwrap();
    let nav = data
        .windows(10)
        .position(|w| w == b"uTank2 NAV")
        .expect("the fixture's route");
    let name = data[..nav]
        .windows(4)
        .rposition(|w| w == b"Walk")
        .expect("the route's name");
    data[name + 1] = 0xF1;
    let meta = met_read::read(&data);
    assert!(!meta.rules.is_empty());
}

#[test]
fn a_met_whose_counts_run_past_its_end_stops_at_the_end() {
    // Column and row counts of two thousand million with nothing after them.
    let _ = met_read::read(b"1\nCondAct\n2147483647\n");
    let _ = met_read::read(b"1\nCondAct\n1\nK\nV\n1\nTABLE\n2147483647\n2147483647\n");
}

#[test]
fn states_go_in_net_s_order_letters_by_the_alphabet_whatever_their_case() {
    let mut s = vec!["Hunt", "apple", "Default", "1 Start", "_x", "default"];
    s.sort_by(|a, b| culture_order(a, b));
    assert_eq!(s, ["_x", "1 Start", "apple", "default", "Default", "Hunt"]);
}

#[test]
fn an_edit_keeps_the_return_state_and_chat_types_the_panel_cannot_send() {
    let mut rules = vec![MetaRule {
        condition: Cond::ChatCapture,
        chat_colors: "2;4".into(),
        action: Act::CallState,
        action_data: "Buff".into(),
        call_return_state: "Hunt".into(),
        ..MetaRule::default()
    }];
    let edited = MetaRule {
        condition: Cond::ChatCapture,
        condition_data: "x".into(),
        action: Act::CallState,
        action_data: "Rest".into(),
        ..MetaRule::default()
    };
    assert!(replace_rule(&mut rules, 0, edited));
    assert_eq!(rules[0].chat_colors, "2;4");
    assert_eq!(rules[0].call_return_state, "Hunt");
    assert_eq!(rules[0].action_data, "Rest");
    assert!(!replace_rule(&mut rules, 1, MetaRule::default()));
}

/// A folder of its own in the temp folder for the test `tag`.
fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("pyreal-meta-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn a_save_backs_the_file_up_once_and_a_met_is_saved_as_the_af_beside_it() {
    let dir = scratch("save");
    std::fs::copy(fixture("hunt.met"), dir.join("hunt.met")).unwrap();
    let meta = load(&dir.join("hunt.met"));
    let mut navs = meta.navs.clone();
    let mut saver = MetaSaver::default();
    let mut path = dir.join("hunt.met").to_string_lossy().into_owned();
    assert!(saver.save_current(&mut path, &meta.rules, &mut navs, &dir, "update_rule 0"));
    assert!(path.ends_with("hunt.af"));
    assert_eq!(
        saver.last.text,
        "Saved hunt.af (3 rules) (converted from the .met, which is left untouched)"
    );
    assert_eq!(saver.last.seq, 1);
    assert!(!dir.join("hunt.af.bak").exists());
    // A file that was there when it was loaded is backed up at its first save, and only then.
    std::fs::write(dir.join("hunt.af"), "as it was loaded").unwrap();
    saver.loaded(&dir.join("hunt.af"));
    assert!(saver.save_current(&mut path, &meta.rules, &mut navs, &dir, "x"));
    assert_eq!(
        std::fs::read_to_string(dir.join("hunt.af.bak")).unwrap(),
        "as it was loaded"
    );
    std::fs::write(dir.join("hunt.af.bak"), "first").unwrap();
    assert!(saver.save_current(&mut path, &meta.rules, &mut navs, &dir, "x"));
    assert_eq!(
        std::fs::read_to_string(dir.join("hunt.af.bak")).unwrap(),
        "first"
    );
    assert_eq!(
        std::fs::read(dir.join("hunt.af")).unwrap(),
        std::fs::read(fixture("hunt.met.rynthai")).unwrap()
    );
    let mut none = String::new();
    assert!(!saver.save_current(&mut none, &meta.rules, &mut navs, &dir, "add_rule"));
    assert!(!saver.last.ok);
    assert_eq!(saver.last.seq, 4);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_save_goes_through_a_file_beside_the_meta_and_a_failed_one_leaves_the_meta_whole() {
    let dir = scratch("atomic");
    let rules = vec![MetaRule::default()];
    let mut navs = Navs::default();
    let mut saver = MetaSaver::default();
    let file = dir.join("m.af");
    // A piece left by a write that was cut short is not the meta, and goes with the next save.
    std::fs::write(dir.join("m.af.tmp"), "half a me").unwrap();
    assert!(saver.save_to(&file.to_string_lossy(), &rules, &mut navs, &dir, "x", ""));
    assert!(!dir.join("m.af.tmp").exists());
    let whole = std::fs::read_to_string(&file).unwrap();
    assert!(whole.starts_with("STATE: {Default}"), "{whole}");
    // A folder with something in it can't be replaced: nothing is left beside it.
    let taken = dir.join("taken.af");
    std::fs::create_dir_all(&taken).unwrap();
    std::fs::write(taken.join("kept"), "x").unwrap();
    assert!(!saver.save_to(&taken.to_string_lossy(), &rules, &mut navs, &dir, "x", ""));
    assert!(!saver.last.ok);
    assert!(!dir.join("taken.af.tmp").exists());
    assert!(taken.join("kept").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_edit_is_not_written_over_a_file_changed_on_disk_since_it_was_loaded() {
    let dir = scratch("changed");
    std::fs::copy(fixture("hunt.af"), dir.join("hunt.af")).unwrap();
    let file = dir.join("hunt.af");
    let meta = load(&file);
    let mut navs = meta.navs.clone();
    let mut saver = MetaSaver::default();
    saver.loaded(&file);
    let mut path = file.to_string_lossy().into_owned();
    std::fs::write(&file, "changed by another program").unwrap();
    assert!(!saver.save_current(&mut path, &meta.rules, &mut navs, &dir, "update_rule 1"));
    let text = "Not saved, because hunt.af changed on disk after it was loaded. Load it again to take that change, or use Save As to write these rules.";
    assert_eq!(saver.last.text, text);
    assert_eq!(
        saver.to_say.take(),
        Some(text.replacen("Not saved", "The meta was not saved", 1))
    );
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "changed by another program"
    );
    assert!(!dir.join("hunt.af.bak").exists());
    // The next edit is held back too, and chat is not told again.
    assert!(!saver.save_current(&mut path, &meta.rules, &mut navs, &dir, "update_rule 1"));
    assert_eq!(saver.to_say, None);
    // Loaded again, an edit is written.
    saver.loaded(&file);
    assert!(saver.save_current(&mut path, &meta.rules, &mut navs, &dir, "update_rule 1"));
    assert!(saver.save_current(&mut path, &meta.rules, &mut navs, &dir, "update_rule 2"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_met_is_saved_under_the_first_free_name_when_the_af_beside_it_is_already_there() {
    let dir = scratch("free-name");
    std::fs::copy(fixture("hunt.met"), dir.join("Hunt.met")).unwrap();
    std::fs::write(dir.join("Hunt.af"), "another meta").unwrap();
    std::fs::write(dir.join("Hunt 2.af"), "and another").unwrap();
    let meta = load(&dir.join("Hunt.met"));
    let mut navs = meta.navs.clone();
    let mut saver = MetaSaver::default();
    saver.loaded(&dir.join("Hunt.met"));
    let mut path = dir.join("Hunt.met").to_string_lossy().into_owned();
    assert!(saver.save_current(&mut path, &meta.rules, &mut navs, &dir, "update_rule 0"));
    assert!(path.ends_with("Hunt 3.af"), "{path}");
    assert_eq!(
        std::fs::read_to_string(dir.join("Hunt.af")).unwrap(),
        "another meta"
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("Hunt 2.af")).unwrap(),
        "and another"
    );
    assert!(!dir.join("Hunt.af.bak").exists());
    // The next edit goes to the same file.
    assert!(saver.save_current(&mut path, &meta.rules, &mut navs, &dir, "update_rule 0"));
    assert!(path.ends_with("Hunt 3.af"), "{path}");
    assert!(!dir.join("Hunt 4.af").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_meta_is_read_by_what_it_holds_before_its_name() {
    let dir = scratch("by-content");
    std::fs::copy(fixture("hunt.met"), dir.join("met-inside.af")).unwrap();
    std::fs::copy(fixture("hunt.af"), dir.join("af-inside.met")).unwrap();
    assert_eq!(load(&dir.join("met-inside.af")), load(&fixture("hunt.met")));
    assert_eq!(load(&dir.join("af-inside.met")), load(&fixture("hunt.af")));
    assert!(!load(&fixture("hunt.met")).rules.is_empty());
    // A byte order mark before the first state is still .af text.
    let mut marked = "\u{feff}".as_bytes().to_vec();
    marked.extend(std::fs::read(fixture("hunt.af")).unwrap());
    assert!(!reads_as_met(Path::new("x.met"), &marked));
    // What is neither goes by its name.
    assert!(reads_as_met(Path::new("x.MET"), b"nothing known"));
    assert!(!reads_as_met(Path::new("x.af"), b"nothing known"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A `.met` of one rule whose condition is numbered `ctype` and holds `cdata`.
fn met_of(ctype: i32, atype: i32, cdata: &str) -> Vec<u8> {
    format!(
        "1\nCondAct\n5\nCType\nAType\nCData\nAData\nState\nn\nn\nn\nn\nn\n1\ni\n{ctype}\ni\n{atype}\n{cdata}i\n0\ns\nHunt\n"
    )
    .into_bytes()
}

/// Two routes of a `.met` whose names begin alike are still two in the text the runner reads.
#[test]
fn a_mets_embedded_routes_keep_their_whole_names_for_the_runner() {
    let nav = |name: &str, x: u32| {
        format!("{name}\r\n1\r\nuTank2 NAV 1.2\r\n1\r\n1\r\n0\r\n{x}\r\n42.2\r\n0\r\n0\r\n")
    };
    let mut met =
        String::from("1\nCondAct\n5\nCType\nAType\nCData\nAData\nState\nn\nn\nn\nn\nn\n3\n");
    let names = ["Hive North.nav", "Hive South", "walk"];
    for (i, name) in names.iter().enumerate() {
        let blob = nav(name, 30 + u32::try_from(i).unwrap());
        met += &format!("i\n1\ni\n4\ni\n0\nba\n{}\n{blob}s\nHunt\n", blob.len());
    }
    let meta = met_read::read(met.as_bytes());
    assert!(meta.warnings.is_empty(), "{:?}", meta.warnings);
    let text = af_write::write(&meta.rules, &meta.navs);
    let run = crate::automation::files::metaf::parse(&text).expect("reads");
    let seen: Vec<(String, bool)> = run
        .get("rules")
        .as_list()
        .expect("rules")
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let d = r.get("action").get("data");
            let text = d.get("text").as_str().unwrap_or_default();
            (
                d.get("name").as_str().unwrap_or_default().to_owned(),
                text.lines().any(|l| l == (30 + i).to_string()),
            )
        })
        .collect();
    assert_eq!(
        seen,
        [
            ("Hive North".to_owned(), true),
            ("Hive South".to_owned(), true),
            ("walk".to_owned(), true)
        ],
        "{text}"
    );
}

#[test]
fn a_met_nested_deeper_than_sixteen_tables_stops_there_and_says_so() {
    let cut =
        "A table in the .met is nested more than 16 deep, so the rest of the file was not read.";
    // Conditions inside conditions, a hundred thousand deep.
    let deep = "TABLE\n2\nK\nV\nn\nn\n1\ni\n2\n".repeat(100_000);
    let meta = met_read::read(&met_of(2, 0, &deep));
    assert_eq!(meta.warnings, [cut]);
    let mut depth = 0;
    let mut at = &meta.rules[0];
    while let Some(c) = at.children.first() {
        depth += 1;
        at = c;
    }
    assert_eq!(depth, 16);
    // Tables inside a value that is passed over, as deep.
    let skipped = "TABLE\n1\nK\nn\n1\n".repeat(100_000);
    assert_eq!(met_read::read(&met_of(0, 0, &skipped)).warnings, [cut]);
    // Actions inside actions.
    let mut acts = met_of(1, 3, "i\n0\n");
    acts.truncate(acts.len() - "i\n0\ns\nHunt\n".len());
    acts.extend("TABLE\n2\nK\nV\nn\nn\n1\ni\n3\n".repeat(100_000).bytes());
    assert_eq!(met_read::read(&acts).warnings, [cut]);
    // Ten deep reads whole.
    let ten = format!("{}i\n0\n", "TABLE\n2\nK\nV\nn\nn\n1\ni\n2\n".repeat(10));
    let meta = met_read::read(&met_of(2, 0, &ten));
    assert!(meta.warnings.is_empty(), "{:?}", meta.warnings);
    assert_eq!(meta.rules[0].state, "Hunt");
}

#[test]
fn an_af_nested_without_end_stops_there_and_says_so() {
    let head = "STATE: {Hunt} ~~ {\n\tIF:\t";
    let tail = "\t\tDO:\tNone\n~~ }\n";
    // A Not of a Not, and an All in an All, thousands deep.
    let nots = format!("{head}{}Always\n{tail}", "Not ".repeat(20_000));
    let mut alls = format!("{head}All\n");
    for i in 0..2_000 {
        alls.push_str(&"\t".repeat(i + 2));
        alls.push_str("All\n");
    }
    alls.push_str(tail);
    for text in [nots, alls] {
        let meta = af_read::read(&text);
        assert!(
            meta.warnings[0].contains("nested more than 64 levels deep"),
            "{:?}",
            meta.warnings
        );
        assert_eq!(meta.rules.len(), 1);
    }
}

#[test]
fn a_comment_with_a_letter_outside_ascii_where_a_name_s_mark_ends_is_a_comment() {
    assert_eq!(af_read::rule_name("~~ abcd\u{e9}f"), None);
    assert_eq!(
        af_read::rule_name("~~ @name \u{e9}t\u{e9}").as_deref(),
        Some("\u{e9}t\u{e9}")
    );
}

#[test]
fn a_number_a_met_holds_that_is_not_known_is_warned_of_by_rule() {
    let meta = met_read::read(&met_of(40, 99, "i\n0\n"));
    assert_eq!(meta.rules[0].condition, Cond::Never);
    assert_eq!(meta.rules[0].action, Act::None);
    assert_eq!(
        meta.warnings,
        [
            "Rule 1 of state Hunt has the unknown condition number 40, which never matches.",
            "Rule 1 of state Hunt has the unknown action number 99, which does nothing.",
        ]
    );
    let w = load(&fixture("hunt.met")).warnings;
    assert!(w.is_empty(), "{w:?}");
}

#[test]
fn a_met_s_client_dialog_condition_reaches_the_runner_as_main_names_it_and_an_edit_keeps_it() {
    let meta = met_read::read(&met_of(27, 0, "i\n0\n"));
    assert_eq!(meta.rules[0].condition, Cond::Never);
    assert!(meta.rules[0].dialog_popup);
    assert_eq!(
        meta.warnings,
        ["Rule 1 of state Hunt has VTank's client dialog condition, which RynthSuite never matches."]
    );
    // The .af text is RynthAi's, and the runner is given main's name.
    let (text, parsed) = runner_meta(&meta.rules, &meta.navs).unwrap();
    assert!(text.contains("\tIF:\tNever\r\n"), "{text}");
    let kind = |v: &pyreal_plugin_api::Value| {
        let rules = v.get("rules").as_list().unwrap_or_default();
        rules[0]
            .get("condition")
            .get("kind")
            .as_str()
            .map(str::to_owned)
    };
    assert_eq!(kind(&parsed).as_deref(), Some("dialog_popup"));
    // Inside an All it is named the same.
    let nested = "TABLE\n2\nK\nV\nn\nn\n2\ni\n1\ni\n0\ni\n27\ni\n0\n";
    assert_eq!(
        met_read::read(&met_of(2, 0, nested)).rules[0]
            .children
            .len(),
        2
    );
    let [old, new] = both_readers(&met_of(2, 0, nested));
    assert_eq!(old["Hunt"], ["all(always,dialog_popup) -> none"]);
    assert_eq!(old, new);
    // An edit that leaves the condition Never keeps the mark, and one that changes it drops it.
    let mut rules = met_read::read(&met_of(27, 0, "i\n0\n")).rules;
    assert!(replace_rule(&mut rules, 0, MetaRule::in_state("Hunt")));
    assert!(rules[0].dialog_popup);
    let always = MetaRule {
        condition: Cond::Always,
        ..MetaRule::in_state("Hunt")
    };
    assert!(replace_rule(&mut rules, 0, always));
    assert!(!rules[0].dialog_popup);
}

#[test]
fn a_met_whose_lines_end_in_a_lone_line_feed_reads_as_its_copy_with_windows_line_ends_does() {
    let lf = std::fs::read(fixture("test.met")).unwrap();
    let crlf = String::from_utf8_lossy(&lf).replace('\n', "\r\n");
    let [a, b] = [lf.as_slice(), crlf.as_bytes()].map(met_read::read);
    let states = |m: &LoadedMeta| m.rules.iter().map(|r| r.state.clone()).collect::<Vec<_>>();
    assert_eq!(
        states(&a),
        ["Default", "Default", "Default", "Walk", "Walking", "Arrived", "Clicked"]
    );
    assert_eq!(states(&a), states(&b));
    assert_eq!(a.navs, b.navs);
    assert!(a.navs.get("Walk").is_some());
    // The view's XML keeps the file's own line ends, and nothing after it is swallowed.
    let xml = |m: &LoadedMeta| m.rules[0].action_children[2].action_data.clone();
    assert!(xml(&a).ends_with("</view>"), "{}", xml(&a));
    assert_eq!(xml(&a), xml(&b).replace("\r\n", "\n"));
    // A counted run that is passed over ends at the same place.
    let skipped = "ba\n4\na\nb";
    let meta = met_read::read(&met_of(0, 0, skipped));
    assert_eq!(meta.rules[0].state, "Hunt");
}

/// What the runner is given of a parsed meta: each state's rules in order, a rule as the kinds
/// of its condition and action with the kinds they hold.
fn runner_shape(v: &pyreal_plugin_api::Value) -> std::collections::BTreeMap<String, Vec<String>> {
    fn kinds(e: &pyreal_plugin_api::Value) -> String {
        let kind = e.get("kind").as_str().unwrap_or("?").to_owned();
        match (kind.as_str(), e.get("data").as_list()) {
            ("all" | "any" | "no" | "multiple", Some(inner)) => {
                let inner: Vec<String> = inner.iter().map(kinds).collect();
                format!("{kind}({})", inner.join(","))
            }
            _ => kind,
        }
    }
    let mut out = std::collections::BTreeMap::<String, Vec<String>>::new();
    for r in v.get("rules").as_list().unwrap_or_default() {
        let state = r.get("state").as_str().unwrap_or("Default").to_owned();
        out.entry(state).or_default().push(format!(
            "{} -> {}",
            kinds(r.get("condition")),
            kinds(r.get("action"))
        ));
    }
    out
}

/// A `.met`'s bytes as main's reader gives them to the runner, and as the new reader does.
fn both_readers(bytes: &[u8]) -> [std::collections::BTreeMap<String, Vec<String>>; 2] {
    let old = crate::metfile::parse(&String::from_utf8_lossy(bytes)).expect("main's reader");
    let meta = met_read::read(bytes);
    let (_, new) = runner_meta(&meta.rules, &meta.navs).expect("the new reader");
    [runner_shape(&old), runner_shape(&new)]
}

#[test]
fn the_runner_gets_the_same_states_and_rules_from_a_met_through_main_s_reader_and_the_new_one() {
    let [old, new] = both_readers(&std::fs::read(fixture("hunt.met")).unwrap());
    assert_eq!(old.len(), 2);
    assert_eq!(old, new);
}

/// The data of every Create View a parsed meta holds.
fn views(v: &pyreal_plugin_api::Value) -> Vec<pyreal_plugin_api::Value> {
    fn collect(a: &pyreal_plugin_api::Value, out: &mut Vec<pyreal_plugin_api::Value>) {
        match a.get("kind").as_str() {
            Some("create_view") => out.push(a.get("data").clone()),
            Some("multiple") => {
                for x in a.get("data").as_list().unwrap_or_default() {
                    collect(x, out);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    for r in v.get("rules").as_list().unwrap_or_default() {
        collect(r.get("action"), &mut out);
    }
    out
}

#[test]
fn a_met_with_a_view_reaches_the_runner_the_same_through_both_readers() {
    let lf = std::fs::read(fixture("test.met")).unwrap();
    let crlf = String::from_utf8_lossy(&lf).replace('\n', "\r\n");
    for bytes in [crlf.as_bytes(), lf.as_slice()] {
        let [old, new] = both_readers(bytes);
        assert_eq!(old.len(), 5);
        assert_eq!(old["Default"][1], "dialog_popup -> none");
        assert_eq!(old, new);
        // The view's XML is the same text, its line ends as the file has them.
        let main = crate::metfile::parse(&String::from_utf8_lossy(bytes)).unwrap();
        let meta = met_read::read(bytes);
        let (_, ours) = runner_meta(&meta.rules, &meta.navs).unwrap();
        assert_eq!(views(&main).len(), 1);
        assert_eq!(views(&main), views(&ours));
        assert!(views(&ours)[0].get("x").as_str().unwrap().contains('\n'));
    }
}

#[test]
fn a_met_with_a_view_whose_xml_spans_lines_is_chosen_and_handed_to_the_runner() {
    let dir = scratch("view");
    let lf = std::fs::read(fixture("test.met")).unwrap();
    let crlf = String::from_utf8_lossy(&lf).replace('\n', "\r\n");
    std::fs::write(dir.join("lf.met"), &lf).unwrap();
    std::fs::write(dir.join("crlf.met"), crlf).unwrap();
    let mut m = crate::automation::metas::Metas::default();
    m.dir = Some(dir.clone());
    m.routes = Some(dir.clone());
    m.relist();
    for file in ["crlf.met", "lf.met"] {
        m.choose(file).unwrap_or_else(|e| panic!("{file}: {e}"));
        assert_eq!(m.edit.rules.len(), 7, "{file}");
        let ask = m.to_runner.back().unwrap();
        let rules = ask.get("meta").get("rules").as_list().unwrap().len();
        assert_eq!(rules, 7, "{file}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The player's own metas, read but never written: each writes back as RynthAi wrote it when
/// checked by hand, and writing what was written changes nothing. The folder is the one
/// `PYREAL_TEST_METAS` names.
#[test]
#[ignore = "reads the Meta folder PYREAL_TEST_METAS names"]
fn the_player_s_metas_read_and_write_back_steadily() {
    let dir = std::env::var_os("PYREAL_TEST_METAS").expect("PYREAL_TEST_METAS names a folder");
    let files = std::fs::read_dir(&dir).expect("the folder reads");
    let mut read = 0;
    for f in files.flatten() {
        let p = f.path();
        let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase());
        if !matches!(ext.as_deref(), Some("af" | "met")) {
            continue;
        }
        read += 1;
        let meta = load(&p);
        let text = af_write::write(&meta.rules, &meta.navs);
        let again = af_read::read(&text);
        assert_eq!(
            af_write::write(&again.rules, &again.navs),
            text,
            "{}",
            p.display()
        );
    }
    assert!(read > 0, "the folder holds no meta");
}

#[test]
fn a_view_of_several_lines_is_kept_when_the_af_is_edited_again() {
    let met = std::fs::read(fixture("test.met")).unwrap();
    let meta = met_read::read(&met);
    let once = af_write::write(&meta.rules, &meta.navs);
    assert!(once.contains("Stop"), "{once}");
    let back = af_read::read(&once);
    assert!(back.warnings.is_empty(), "{:?}", back.warnings);
    assert_eq!(af_write::write(&back.rules, &back.navs), once);
}

#[test]
fn a_met_with_a_rule_left_empty_still_reads_and_texts_keep_their_spaces_and_commas() {
    let read = |ctype: i32, cdata: &str| {
        let meta = met_read::read(&met_of(ctype, 0, cdata));
        assert!(meta.warnings.is_empty(), "{:?}", meta.warnings);
        let (_, parsed) = runner_meta(&meta.rules, &meta.navs).unwrap_or_else(|e| panic!("{e}"));
        parsed.get("rules").as_list().unwrap_or_default()[0]
            .get("condition")
            .clone()
    };
    let fields = |rows: &str, n: usize| format!("TABLE\n2\nk\nv\nn\nn\n{n}\n{rows}");
    // An expression, a chat pattern and a Not with nothing in them.
    let empty = read(26, &fields("s\ne\ns\n\n", 1));
    assert_eq!(empty.get("kind").as_str(), Some("expr"));
    assert_eq!(empty.get("data").get("e").as_str(), Some(""));
    assert_eq!(read(4, "s\n\n").get("data").as_str(), Some(""));
    assert_eq!(
        read(21, "TABLE\n2\nK\nV\nn\nn\n0\n").get("data").as_list(),
        Some(&[][..])
    );
    assert_eq!(
        read(4, "s\n says, \"go\" \n").get("data").as_str(),
        Some(" says, \"go\" ")
    );
    let named = read(12, &fields("s\nn\ns\nMug, Large\ns\nc\ni\n5\n", 2));
    assert_eq!(named.get("data").get("n").as_str(), Some("Mug, Large"));
    assert_eq!(named.get("data").get("c").as_i64(), Some(5));
    let mobs = "s\nn\ns\n^Drudge (A,B){1,2}$\ns\nc\ni\n3\ns\nr\nd\n12.5\n";
    let mobs = read(13, &fields(mobs, 3));
    assert_eq!(
        mobs.get("data").get("n").as_str(),
        Some("^Drudge (A,B){1,2}$")
    );
    assert_eq!(mobs.get("data").get("c").as_i64(), Some(3));
}

/// A `.met`'s text holds one brace alone; the runner takes the rule as it is.
#[test]
fn a_mets_lone_braces_reach_the_runner() {
    let say = |line: &str| MetaRule {
        state: "Default".into(),
        condition: Cond::Always,
        action: Act::Chat,
        action_data: line.into(),
        ..MetaRule::default()
    };
    let rules = [say("say {go"), say("go} now"), say("a {b} c")];
    let navs = Navs::default();
    assert!(runner_meta(&rules, &navs).is_err());
    let (_, parsed) = runner_meta_with_lone_braces(&rules, &navs).expect("read");
    let read = parsed.get("rules").as_list().unwrap_or_default();
    let line = |i: usize| read[i].get("action").get("data").as_str();
    assert_eq!(line(0), Some("say {go"));
    assert_eq!(line(1), Some("go} now"));
    assert_eq!(line(2), Some("a {b} c"));
    assert!(runner_meta_with_lone_braces(&rules[2..], &navs).is_none());
}

/// A `.met` that writes an option's value as true or false, not text, keeps it.
#[test]
fn a_mets_true_and_false_are_read_as_an_options_value() {
    let text = "1\nCondAct\n5\nCType\nAType\nCData\nAData\nState\nn\nn\nn\nn\nn\n1\n\
                i\n1\ni\n12\ni\n0\nTABLE\n2\nk\nv\nn\nn\n2\ns\no\ns\nOpenDoors\n\
                s\nv\nb\nTrue\ns\nDefault\n";
    let meta = met_read::read(text.as_bytes());
    let written = af_write::write(&meta.rules, &meta.navs);
    assert!(written.contains("SetOpt {OpenDoors} {True}"), "{written}");
}

/// A route's recalls are the spells they name, to the runner and the editor alike.
#[test]
fn an_afs_route_recalls_are_the_spells_they_name() {
    for (name, spell) in [
        ("Facility Hub Recall", "5175"),
        ("Colosseum Recall", "4213"),
        ("Call of the Mhoire Forge", "4128"),
        ("Lost City of Neftet Recall", "5541"),
        ("Recall Aphus Lassel", "2931"),
        ("rynthid recall", "6150"),
        ("No Such Recall", "0"),
    ] {
        let af = format!(
            "STATE: {{Default}}\n\tIF:\tAlways\n\t\tDO:\tEmbedNav Way {{Way}}\n\
             NAV: Way once\n\trcl 42.2 33.8 0 {{{name}}}\n"
        );
        let edited = af_read::read(&af);
        let lines = edited.navs.get("Way").expect("a route");
        assert_eq!(lines.last().map(String::as_str), Some(spell), "{name}");
        let run = format!(
            "{:?}",
            crate::automation::files::metaf::parse(&af).expect("read")
        );
        assert!(run.contains(&format!("\\n{spell}\\n")), "{name}: {run}");
    }
}
