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
\t\t\t\t\tSetOpt {dooridrange} {.05}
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
    assert!(has(&r, Category::Option, "dooridrange"), "{all}");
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
    // The meta runner's words are given to it, whoever types them.
    assert_eq!(report::typed_answer("/mt usep a on b"), "answered");
    assert_eq!(report::typed_answer("/mt nosuchword"), "not answered");
    assert_eq!(
        report::typed_answer("/vt opt set DoorIDRange .05"),
        "DoorIDRange is not available here: Pyreal knows every door near without a range."
    );
}

#[test]
fn every_word_the_runner_answers_is_no_command_nothing_answers() {
    let mut lines: Vec<String> = pyreal_plugin_host::botwords::RUNNERS
        .iter()
        .map(|(verb, word)| format!("/{verb} {word} a 1"))
        .collect();
    lines.extend(["/mt usep a on b", "/ub givexp a to b", "/ra loot a"].map(str::to_owned));
    let mut asks = "STATE: {Default} ~~ {\n\tIF:\tAlways\n\t\tDO:\tDoAll\n".to_owned();
    for line in lines.iter().map(String::as_str).chain(["/mt nosuchword"]) {
        asks.push_str(&format!("\t\t\t\t\tChat {{{line}}}\n"));
    }
    asks.push_str("~~ }\n");
    let r = harness().measure("words.af", &asks);
    let refused: Vec<&str> = r
        .findings
        .iter()
        .filter(|f| f.category == Category::Command)
        .map(|f| f.item.as_str())
        .collect();
    assert_eq!(refused, ["/mt nosuchword"], "{:?}", r.findings);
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

#[test]
fn an_option_with_a_setting_here_is_taken() {
    for name in ["EnableCombat", "OpenDoors", "LootPriorityBoost"] {
        assert!(crate::vm::option_answered(name), "{name}");
    }
    assert!(!crate::vm::option_answered("VendorBuy"));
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

/// Answers the table has no row for, read from RynthAi's code (`ExpressionEngine.cs`):
/// expression, answer.
fn answers(rows: &[(&str, &str)]) {
    let mut vm = Vm::new().expect("vm");
    let cases: Vec<Case> = rows.iter().map(|(e, r)| case(e, r, None)).collect();
    for r in conform::run(&mut vm, &cases).expect("ran") {
        assert_eq!(r.outcome, Outcome::Pass, "{}: {}", r.case.expr, r.pyreal);
    }
}

#[test]
fn sums_come_out_as_rynthais_do() {
    answers(&[
        ("1/0", "0"),
        ("5%0", "0"),
        ("0/0", "0"),
        ("1/0 > 5", "0"),
        ("-7%3", "-1"),
        ("7%-3", "1"),
        ("7.5%2", "1.5"),
        ("7-3-2", "2"),
        ("16/4/2", "2"),
        ("2+3*4-5", "9"),
        ("~0", "-1"),
        ("~5", "-6"),
        ("~~5", "5"),
        ("-5.9|0", "-5"),
        ("5.9|0", "5"),
        ("-1&255", "255"),
        ("-1|0", "-1"),
        ("-1^0", "-1"),
        ("4294967296|1", "4294967297"),
        ("1<<40", "1099511627776"),
        ("1<<64", "1"),
        ("1<<63<0", "1"),
        ("-16>>2", "-4"),
        ("1099511627776>>40", "1"),
        ("hexstr[4294967296]", "0x100000000"),
        ("hexstr[-1]", "0xFFFFFFFFFFFFFFFF"),
    ]);
}

#[test]
fn a_set_variable_takes_its_value_up_to_the_next_part() {
    answers(&[
        ("$a=1;$b=$a+1;$b", "2"),
        ("$found=listcreate[a,b] && listcount[$found]>0", "1"),
        ("$found=0 || 1;$found", "0"),
        ("1 && $later=7;$later", "7"),
        ("$x=2>1;$x", "1"),
        ("$x=$y=4;$x+$y", "8"),
        ("@kept=2;@kept*3", "6"),
        ("listcreate[$a=1,$b=2]", "[1,2]"),
        ("setvar[a,1];;setvar[b,2];", "2"),
        (";1+1", "2"),
    ]);
}

#[test]
fn bare_text_ends_at_its_last_word() {
    answers(&[
        ("setvar[nav, Hunt Loop];getvar[nav] == Hunt Loop && 1", "1"),
        ("setvar[nav, Hunt Loop ];strlen[$nav]", "9"),
        ("Hunt Loop == getvar[none] || 2", "1"),
        (
            "setvar[nav, Hunt Loop];\\/vt nav load +getvar[nav]",
            "/vt nav load Hunt Loop",
        ),
        ("load +stop", "load stop"),
        ("two words +more", "two words more"),
        ("strlen[ab\\ ]", "3"),
        ("hello+world", "helloworld"),
        ("1 + abc", "1abc"),
    ]);
}

#[test]
fn a_backslash_in_quoted_text_stays_with_its_pattern() {
    answers(&[
        ("getregexmatch[`test 123`,`\\d+`]", "123"),
        ("getregexmatch[`test 123`,`\\\\d+`]", "123"),
        ("getregexmatch[`Lead Pea x5`,`\\w+$`]", "x5"),
        ("strlen[`a\\\\b`]", "3"),
        ("strlen[`a\\b`]", "3"),
        ("`a\\`b`", "a`b"),
        ("exec[`strlen[\\/say hi]`]", "7"),
        ("exec[`strlen[\\`a b\\`]`]", "3"),
    ]);
}

#[test]
fn touching_and_clearing_a_variable_answer_whether_it_was_there() {
    answers(&[
        ("touchvar[fresh]", "0"),
        ("touchvar[n];touchvar[n]", "1"),
        ("touchvar[n];$n", "0"),
        ("setvar[n,5];touchvar[n]", "1"),
        ("setvar[n,5];touchvar[n];$n", "5"),
        ("clearvar[n]", "0"),
        ("setvar[n,5];clearvar[n]", "1"),
        ("setvar[n,5];clearvar[n];testvar[n]", "0"),
        ("touchpvar[n]", "0"),
        ("touchgvar[n]", "0"),
        ("clearpvar[n]", "0"),
        ("setgvar[n,5];cleargvar[n]", "1"),
        ("$d=dictcreate[a,1];dictadditem[$d,a,9]", "1"),
        ("$d=dictcreate[a,1];dictadditem[$d,b,9]", "0"),
        ("$d=dictcreate[a,1];dictadditem[$d,a,9];$d{a}", "9"),
        ("dictadditem[5,a,9]", "0"),
    ]);
}

#[test]
fn ifthen_runs_the_branch_it_picks() {
    answers(&[
        ("ifthen[1, `1+1`, `2+2`]", "2"),
        ("ifthen[0, `1+1`, `2+2`]", "4"),
        (
            "ifthen[1, `setvar[a,1]`, `setvar[b,1]`];testvar[a]+testvar[b]*2",
            "1",
        ),
        (
            "ifthen[0, `setvar[a,1]`, `setvar[b,1]`];testvar[a]+testvar[b]*2",
            "2",
        ),
        ("ifthen[1, setvar[a,1], setvar[b,1]];testvar[b]", "0"),
        ("ifthen[1, Hunt Loop, 5]", "Hunt Loop"),
    ]);
}

#[test]
fn a_variables_name_ignores_case() {
    answers(&[
        ("setvar[n,3];getvar[N]", "3"),
        ("$Kills=1;$kills=$KILLS+1;$Kills", "2"),
        ("$Kills=1;clearvar[kills];testvar[Kills]", "0"),
        ("$a=1;$B=2;$A+$b", "3"),
        ("@Total=4;getpvar[TOTAL]", "4"),
    ]);
}

#[test]
fn rynthais_other_names_answer_as_the_functions_they_name() {
    answers(&[
        ("createlist[1,2,3]", "[1,2,3]"),
        ("listcontains[createlist[5,6], 6]", "1"),
        ("if[1, yes]", "yes"),
        ("if[0, yes]", ""),
        ("if[0, setvar[x,1]];testvar[x]", "0"),
        ("getmonthname[0]==getgamemonthname[0]", "1"),
        ("getcellid[]", "0xA9B4001C"),
        ("wobjectgetobjclass[5]", "0"),
        ("getmetastate[]", ""),
        ("raoptset[a,1]", "0"),
        ("raoptget[a]", "0"),
        ("getcharburden_total[]", "0"),
    ]);
}

#[test]
fn an_argument_out_of_range_gives_an_answer_not_an_error() {
    answers(&[
        ("chr[-1]", ""),
        ("chr[55296]", ""),
        ("chr[1e30]", ""),
        ("chr[233]", "\u{e9}"),
        ("ord[chr[233]]", "233"),
        ("ord[``]", "0"),
        ("strlen[chr[233]]", "1"),
        ("setvar[s,`a`+chr[233]+`b`];$s{1}", "\u{e9}"),
        ("setvar[s,`a`+chr[233]+`b`];$s{2}", "b"),
        ("setvar[s,`a`+chr[233]+`b`];$s{1:}", "\u{e9}b"),
        ("setvar[s,`abc`];$s{9:12}", ""),
        ("setvar[s,`abc`];$s{2:1}", ""),
        ("strlen[cstrf[1,`F500`]]>90", "1"),
        ("strlen[cstrf[1,`D999999999`]]>90", "1"),
        ("cstrf[1e308*10,`0.00`]==cstrf[1e308*10,`N2`]", "1"),
        ("cstrf[5000000000,`X`]", "12A05F200"),
        ("cstrf[2.5,`0`]", "3"),
        ("cstrf[2.675,`#,##0.00`]", "2.68"),
        ("cstrf[-99.96,`x0.0`]", "-x100.0"),
        ("cstrf[0.04,`0.0`]", "0.0"),
        ("cstrf[1234.5,``]", "1234.5"),
        ("randint[-1e30,1e30]<1e30", "1"),
        ("randint[5,5]", "5"),
        ("randint[5,1]>=1", "1"),
        (
            "listsort[listcreate[3,1,2,5,4,9,8,7,6,1,2,3,4,5,6,7,8,9,0,1], `-1`]{0}>=0",
            "1",
        ),
        ("listsort[listcreate[3,1,2], `$2 - $1`]", "[3,2,1]"),
        ("listcount[listfromrange[1,1000]]", "1000"),
        ("listcreate[a,b]{1e30}", "0"),
        ("coordinategetns[coordinateparse[1.5N, 2.5E]]", "1.5"),
        ("coordinategetwe[coordinateparse[`1.5S, 2.5W`]]", "-2.5"),
        ("coordinategetz[coordinateparse[1.5S, 2.5W, 0.2Z]]", "0.2"),
        ("coordinategetns[coordinateparse[nowhere]]", "0"),
    ]);
    // A list the client has no room for is refused rather than built.
    let mut vm = Vm::new().expect("vm");
    let r = conform::run(&mut vm, &[case("listfromrange[0,1e12]", "", None)]).expect("ran");
    assert!(r[0].pyreal.contains("at most 65536"), "{}", r[0].pyreal);
}

#[test]
fn an_equality_is_taken_after_the_comparisons_beside_it() {
    answers(&[
        ("5>3==2>1", "1"),
        ("5>3!=2>1", "0"),
        ("1==2<3", "1"),
        ("0==0==1", "1"),
        ("2==1+1", "1"),
    ]);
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
