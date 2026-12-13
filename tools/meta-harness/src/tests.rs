// ORACLE: the metas here are written for these tests (none is anyone's real meta); what each must be
// found to ask follows from the compare note's findings and Pyreal's own code at the time of
// writing. The conformance cases' answers are RynthAi's, from `conformance.tsv`.

use pyreal_plugin_api::Value;

use crate::conform::{self, Case, Outcome};
use crate::corpus::{self, Category, Finding, Harness, MetaResult};
use crate::report;
use crate::vm::Vm;

/// A meta that asks Pyreal for one thing of each kind it can't do.
const ASKS_TOO_MUCH: &str = "\
STATE: {Default} ~~ {
\tIF:\tAlways
\t\tDO:\tDoAll
\t\t\t\t\tChat {/mt usep mana cluster on mana cluster}
\t\t\t\t\tChat {/vt opt set enablecombat true}
\t\t\t\t\tChat {/vt opt set approachdistance 5}
\t\t\t\t\tChat {/vt opt set dooropenrange 5}
\t\t\t\t\tChat {/ub opt set autofellow true}
\t\t\t\t\tChat {/say hello}
\t\t\t\t\tSetOpt {lootonlyrarecorpses} {True}
\t\t\t\t\tDoExpr {nosuchfn[1]+1}
\t\t\t\t\tDoExpr {chatbox[`/ub myquests`]}
\t\t\t\t\tCreateView {panel} {<view title=\"T\"><control type=\"button\" name=\"b\" left=\"0\" top=\"0\" text=\"Go\"/><control type=\"slider\" name=\"s\" left=\"0\" top=\"30\"/></view>}
\tIF:\tNeedToBuff
\t\tDO:\tSetState {Buff}
\tIF:\tExpr {1+}
\t\tDO:\tNone
\tIF:\tChatMatch {(unclosed}
\t\tDO:\tNone
\tIF:\tMobsInDist_Priority {2} {10}
\t\tDO:\tNone
\tIF:\tFlyingPigs {3}
\t\tDO:\tNone
\tIF:\tExpr getcharintprop[25] >= 1
\t\tDO:\tNone
~~ }
";

/// A meta Pyreal runs as written.
const RUNS: &str = "\
STATE: {Default} ~~ {
\tIF:\tExpr {getcharintprop[25]>=1 && listcount[listcreate[a,b]]==2}
\t\tDO:\tDoAll
\t\t\t\t\tChat {/vt opt set enablecombat false}
\t\t\t\t\tSetState {Sell}
~~ }
STATE: {Sell} ~~ {
\tIF:\tAlways
\t\tDO:\tSetOpt {EnableLooting} {True}
~~ }
";

fn has(r: &MetaResult, c: Category, item: &str) -> bool {
    r.findings.iter().any(|f| f.category == c && f.item == item)
}

fn harness() -> Harness {
    Harness::new().expect("the harness's VMs")
}

#[test]
fn a_meta_asking_too_much_shows_each_kind_of_finding() {
    let mut h = harness();
    let r = h.measure("asks.af", ASKS_TOO_MUCH);
    let all = format!("{:#?}", r.findings);
    // Command words nothing answers, from a Chat action and from `chatbox[...]`.
    // `/mt usep` and `/ub myquests` are answered now (a missing object is a refusal, not a gap).
    assert!(!has(&r, Category::Command, "/mt usep"), "{all}");
    assert!(!has(&r, Category::Command, "/ub myquests"), "{all}");
    assert!(has(&r, Category::Command, "/ub opt set"), "{all}");
    // An option line the runner answers is no command finding; its option is judged on its own.
    assert!(!has(&r, Category::Command, "/vt opt set"), "{all}");
    // Approach Range is Auto-Combat's now; the door range is still not Pyreal's.
    assert!(!has(&r, Category::Option, "approachdistance"), "{all}");
    assert!(has(&r, Category::Option, "dooropenrange"), "{all}");
    assert!(!has(&r, Category::Option, "enablecombat"), "{all}");
    assert!(has(&r, Category::Option, "lootonlyrarecorpses"), "{all}");
    assert!(has(&r, Category::Option, "ub:autofellow"), "{all}");
    // A plain line to the world is not a finding.
    assert!(
        !r.findings.iter().any(|f| f.detail.contains("/say hello")),
        "{all}"
    );
    assert!(has(&r, Category::Function, "nosuchfn"), "{all}");
    assert!(
        r.findings
            .iter()
            .any(|f| f.category == Category::Compile && f.detail == "1+"),
        "{all}"
    );
    assert!(
        has(&r, Category::Pattern, "a chat pattern does not compile"),
        "{all}"
    );
    assert!(
        has(&r, Category::View, "slider control shown as a label"),
        "{all}"
    );
    assert!(
        !has(&r, Category::View, "button control shown as a label"),
        "{all}"
    );
    assert!(has(&r, Category::Watch, "NeedToBuff"), "{all}");
    // What the runner itself listed. Monster priorities are counted by the rules now, and an
    // unbraced argument is read whole, so neither is a finding.
    assert!(
        !has(
            &r,
            Category::Runner,
            "monster priorities (counted as any monster)"
        ),
        "{all}"
    );
    assert!(
        has(&r, Category::Runner, "condition unknown:FlyingPigs"),
        "{all}"
    );
    assert!(
        !r.findings
            .iter()
            .any(|f| f.category == Category::Lossy && f.detail == "getcharintprop[25]"),
        "{all}"
    );
    assert!(r.blocked());
    assert_eq!(r.states, 2, "Default, and Buff named by an action");
}

#[test]
fn a_meta_pyreal_runs_as_written_has_no_findings() {
    let mut h = harness();
    let r = h.measure("runs.af", RUNS);
    assert_eq!(r.findings, Vec::<Finding>::new());
    assert!(!r.blocked());
    assert_eq!(
        (r.states, r.rules, r.expressions, r.chat_lines),
        (2, 2, 1, 1)
    );
}

#[test]
fn a_file_that_does_not_read_is_one_read_finding() {
    let mut h = harness();
    let r = h.measure(
        "broken.af",
        "STATE: {Default} ~~ {\n\tIF:\tExpr {unclosed\n",
    );
    assert_eq!(r.findings.len(), 1, "{:?}", r.findings);
    assert_eq!(r.findings[0].category, Category::Read);
    // The harness goes on with the next meta.
    assert!(h.measure("runs.af", RUNS).findings.is_empty());
}

#[test]
fn expressions_are_read_for_their_functions_and_typed_lines() {
    let f = corpus::functions_in("getvar[x]+$v[0]+listmap[$l, `wobjectgetname[$1]`]+a\\[b");
    let names: Vec<&str> = f.iter().map(String::as_str).collect();
    assert_eq!(names, ["getvar", "listmap", "wobjectgetname"]);
    assert_eq!(
        corpus::chatbox_lines(
            "chatbox[`/mt give `+$item] && chatbox[\\/ub fellow open] && chatbox[`hi`]"
        ),
        ["/mt give", "/ub fellow open"]
    );
    assert_eq!(
        corpus::command_key("/vt opt set NavPriorityBoost 5"),
        "/vt opt set"
    );
    assert_eq!(corpus::command_key("/VT Nav Load hunt"), "/vt nav load");
    assert_eq!(corpus::command_key("/mt usep a on b"), "/mt usep");
    assert_eq!(corpus::command_key("@ub jumpsw 90 0"), "/ub jumpsw");
}

#[test]
fn reader_errors_group_by_their_message() {
    assert_eq!(
        corpus::read_error_kind("line 20: EmbedNav names \"empty\", which no NAV: block has"),
        "EmbedNav names \"empty\", which no NAV: block has"
    );
    assert_eq!(
        corpus::read_error_kind(
            "line 65: EmbedNav names \"CowsSandPickUp\", which no NAV: block has"
        ),
        "EmbedNav names \"…\", which no NAV: block has"
    );
    assert_eq!(
        corpus::read_error_kind("Not takes one condition"),
        "Not takes one condition"
    );
    assert!(corpus::cut_unbraced("\tIF:\tExpr a[1] == 2\n", "a[1]"));
    assert!(!corpus::cut_unbraced(
        "\tIF:\tExpr {a[1] == 2}\n",
        "a[1] == 2"
    ));
    assert!(!corpus::cut_unbraced("\tIF:\tExpr a[1]\n", "a[1]"));
}

#[test]
fn a_command_is_also_judged_as_the_player_would_type_it() {
    assert_eq!(report::typed_answer("/vt meta load Hunt"), "answered");
    assert_eq!(report::typed_answer("/mt usep a on b"), "not answered");
    assert_eq!(
        report::typed_answer("/vt opt set LootOnlyRareCorpses true"),
        "LootOnlyRareCorpses is not available here: Auto-Loot has no rares-only mode."
    );
}

#[test]
fn a_folder_is_measured_meta_by_meta() {
    let dir = std::env::temp_dir().join(format!("meta-harness-folder-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    std::fs::write(dir.join("Asks.af"), ASKS_TOO_MUCH).expect("write");
    std::fs::write(dir.join("runs.af"), RUNS).expect("write");
    std::fs::write(dir.join("notes.txt"), "not a meta").expect("write");
    let results = crate::measure_folder(&dir).expect("measured");
    let _ = std::fs::remove_dir_all(&dir);
    let files: Vec<&str> = results.iter().map(|r| r.file.as_str()).collect();
    assert_eq!(files, ["Asks.af", "runs.af"]);
    let s = report::summary(&results);
    assert_eq!(
        (s.metas, s.read, s.loaded, s.clean, s.blocked),
        (2, 2, 2, 1, 1)
    );
}

fn result(file: &str, findings: &[(Category, &str)]) -> MetaResult {
    MetaResult {
        file: file.to_owned(),
        findings: findings
            .iter()
            .map(|(c, i)| Finding {
                category: *c,
                item: (*i).to_owned(),
                detail: format!("{i} in {file}"),
            })
            .collect(),
        ..MetaResult::default()
    }
}

#[test]
fn the_ranking_puts_what_blocks_the_most_metas_first() {
    let results = [
        result(
            "a.af",
            &[
                (Category::Command, "/mt usep"),
                (Category::Option, "opendoors"),
            ],
        ),
        result(
            "b.af",
            &[(Category::Command, "/mt usep"), (Category::Function, "pi")],
        ),
        result(
            "c.af",
            &[
                (Category::Command, "/mt usep"),
                (Category::Option, "opendoors"),
            ],
        ),
        result(
            "d.af",
            &[(Category::View, "slider control shown as a label")],
        ),
    ];
    let r = report::ranking(&results, None);
    let order: Vec<(&str, usize)> = r.iter().map(|x| (x.item.as_str(), x.metas.len())).collect();
    assert_eq!(
        order,
        [
            ("/mt usep", 3),
            ("opendoors", 2),
            ("pi", 1),
            ("slider control shown as a label", 1)
        ]
    );
    let s = report::summary(&results);
    assert_eq!((s.clean, s.blocked, s.only_commands_and_options), (1, 3, 2));
    let page = report::markdown("four test metas", &results, None);
    assert!(
        page.contains("| 1 | command | /mt usep | 3 | 75.0% |"),
        "{page}"
    );
    let findings = report::findings_tsv(&results);
    assert_eq!(findings.lines().count(), 1 + 7);
}

fn case(expr: &str, rynth: &str, known: Option<&str>) -> Case {
    Case {
        line: 1,
        group: "t".into(),
        setup: Vec::new(),
        expr: expr.into(),
        rynth: rynth.into(),
        known: known.map(str::to_owned),
        note: String::new(),
    }
}

#[test]
fn an_answer_is_judged_with_true_and_false_read_as_one_and_zero() {
    let c = case("3>2", "1", None);
    assert_eq!(
        conform::judge(&c, true, "True", "boolean"),
        (Outcome::Pass, true)
    );
    assert_eq!(
        conform::judge(&c, true, "1", "number"),
        (Outcome::Pass, false)
    );
    assert_eq!(
        conform::judge(&c, true, "False", "boolean").0,
        Outcome::Mismatch
    );
    assert_eq!(conform::judge(&c, false, "boom", "error").0, Outcome::Error);
    let k = case("abc==ABC", "1", Some("text-equality-case"));
    assert_eq!(
        conform::judge(&k, true, "False", "boolean").0,
        Outcome::Known("text-equality-case".into())
    );
    assert_eq!(conform::judge(&k, true, "True", "boolean").0, Outcome::Pass);
}

#[test]
fn the_table_reads_and_names_only_known_differences() {
    let cases = conform::parse(conform::TABLE).expect("the table reads");
    assert!(cases.len() > 200, "{} cases", cases.len());
    for (k, _) in conform::KNOWN {
        assert!(
            cases.iter().any(|c| c.known.as_deref() == Some(*k)),
            "no row shows {k}"
        );
    }
    let bad = conform::parse("g\t-\t1\t1\tsomething-else\t-\n").expect_err("unknown difference");
    assert!(bad.contains("something-else"), "{bad}");
    assert!(conform::parse("only\ttwo\n").is_err());
    let c =
        &conform::parse("g\tsetvar[a,1] ~then~ setvar[b,2]\t$a+$b\t<empty>\t-\t-\n").unwrap()[0];
    assert_eq!(c.setup, ["setvar[a,1]", "setvar[b,2]"]);
    assert_eq!(c.rynth, "");
    assert_eq!(c.known, None);
}

#[test]
fn the_two_known_differences_show_as_known_not_as_failures() {
    let cases = conform::parse(conform::TABLE).expect("the table reads");
    let mut vm = Vm::new().expect("vm");
    let results = conform::run(&mut vm, &cases).expect("ran");
    let find = |e: &str| {
        results
            .iter()
            .find(|r| r.case.expr == e)
            .unwrap_or_else(|| panic!("no case {e}"))
    };
    // As Pyreal stands: its `==` on text minds case, and its `#` takes the left side as the pattern.
    assert_eq!(
        find("abc==ABC").outcome,
        Outcome::Known("text-equality-case".into())
    );
    assert_eq!(find("abc#b").outcome, Outcome::Known("regex-order".into()));
    // No row of a known difference is ever a mismatch or an error.
    for r in &results {
        if r.case.known.is_some() {
            assert!(
                matches!(r.outcome, Outcome::Pass | Outcome::Known(_)),
                "{r:?}"
            );
        }
    }
    // The engine answers the plain cases as RynthAi does.
    assert_eq!(find("1+2*3").outcome, Outcome::Pass);
    assert_eq!(find("listcreate[a,b,c]").outcome, Outcome::Pass);
    // The made-up world reaches the engine.
    assert_eq!(find("getcharstringprop[1]").pyreal, "Test Toon");
    assert_eq!(find("getcharintprop[25]").outcome, Outcome::Pass);
    let page = report::markdown("no folder", &[], Some(&results));
    assert!(
        page.contains("needs the Pyreal author's decision"),
        "{page}"
    );
}

#[test]
fn a_wrong_expectation_is_a_mismatch() {
    let mut vm = Vm::new().expect("vm");
    let r = conform::run(
        &mut vm,
        &[case("1+1", "3", None), case("nosuchfn[1]", "", None)],
    )
    .expect("ran");
    assert_eq!(r[0].outcome, Outcome::Mismatch);
    assert_eq!(r[0].pyreal, "2");
    assert_eq!(r[1].outcome, Outcome::Error);
    assert!(r[1].pyreal.contains("nosuchfn"), "{}", r[1].pyreal);
}

#[test]
fn the_vm_runs_jobs_one_after_another() {
    let mut vm = Vm::new().expect("vm");
    let f = vm
        .run(Value::map().with("kind", "functions"))
        .expect("functions");
    let names = f.get("names").as_list().expect("a list").len();
    assert!(names > 200, "{names} functions");
    let c = vm
        .run(
            Value::map()
                .with("kind", "compile")
                .with("exprs", Value::List(vec!["1+1".into(), "(".into()])),
        )
        .expect("compile");
    let errors = c.get("errors").as_list().expect("a list");
    assert_eq!(errors[0].as_str(), Some(""));
    assert!(!errors[1].as_str().unwrap_or_default().is_empty());
}

#[test]
fn the_command_line_reads_its_switches() {
    let o = crate::parse_args(&[]).expect("defaults");
    assert_eq!(o.metas, None);
    assert!(o.conformance);
    assert_eq!(
        o.out,
        std::path::PathBuf::from("target").join("meta-harness")
    );
    let args: Vec<String> = [
        "--metas",
        "m",
        "--out",
        "o",
        "--no-conformance",
        "--report",
        "r.md",
    ]
    .iter()
    .map(|s| (*s).to_owned())
    .collect();
    let o = crate::parse_args(&args).expect("switches");
    assert_eq!(o.metas, Some("m".into()));
    assert_eq!(o.out, std::path::PathBuf::from("o"));
    assert_eq!(o.report, Some("r.md".into()));
    assert!(!o.conformance);
    assert!(crate::parse_args(&["--metas".to_owned()]).is_err());
    assert!(crate::parse_args(&["--fast".to_owned()]).is_err());
}

#[test]
fn with_no_folder_only_the_conformance_table_runs() {
    let out = std::env::temp_dir().join(format!("meta-harness-out-{}", std::process::id()));
    let o = crate::Options {
        metas: None,
        out: out.clone(),
        report: None,
        conformance: true,
    };
    let run = crate::run(&o).expect("ran");
    assert!(run.metas.is_empty());
    assert!(run.page.contains("No metas were measured"));
    assert!(out.join("report.md").is_file());
    assert!(out.join("conformance.tsv").is_file());
    assert!(!out.join("metas.tsv").exists());
    let _ = std::fs::remove_dir_all(&out);
}
