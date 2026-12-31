use std::collections::{BTreeMap, HashMap};

use super::{strings, NOW};
use crate::feed::{self, Fetch};
use crate::guide::{Guide, GuideQuest};
use crate::wiki::{self, READER_VERSION};

const BASE: &str = "https://wiki.example/wiki/";

const QUEST: &str = "{{Quest Summary
| Level = 50+
| Recommended Level = 80+
| Quest Type = Solo
| Starts With = [[Sample Questgiver]]
| Starts At = [[Sampletown]]
| Repeat Timer = 20 Hours
}}
<!-- an editor's note that isn't shown -->
== Overview ==
Sample Questgiver wants a '''fang''' from the [[Sample Beast|beast]] in the hills.<ref>a footnote</ref>
== Walkthrough ==
# Talk to [[Sample Questgiver]] in Sampletown (12.3N, 45.6E).
#* {{stamped|TestErrandStarted}}
# Travel to the hills at 20.1s 30.2w and kill the Sample Beast to loot a {{Itemlink|Sample Fang}}.
#* It hits hard.
# Hand the {{Itemlink|Sample Fang}} to [[Sample Questgiver]].
== QB Stamps ==
{{stamped|TestErrandFang}} {{stamped|TestErrandDone on first completion}}
== Rewards ==
{{Rewards Table
| Quest Task = Hand in the fang
| Item Reward = * {{Itemlink|Sample Trinket}} (x2)
| XP Reward = 1,000,000
}}
[[Category:Quests]]
[[Category:Sample Quests]]";

const KILL: &str = "{{Quest Summary | Level = 30+ | Kill Task = Yes | Repeat Timer = Non Repeatable | Starts With = [[Sample Hunter]] }}
== Walkthrough ==
* Kill 50 [[Sample Beast]]s for the hunter. {{stamped|KillTaskSampleBeasts_0101 on first completion}}
* Return to the hunter.";

const CONTRACT: &str = "{{Intro | Related Quests = [[Test Daily Errand]], [[Test Story Quest|the story]] }}
{{Item | Name = Contract for Test Daily Errand | Description = Starts the errand again. | Recommended Level = 50 }}
== Notes ==
* Purchased from [[Sample Barkeep]] in the Sampletown inn.
[[Category:Contracts]]";

#[test]
fn a_quest_page_becomes_its_steps() {
    assert!(wiki::is_quest_page(QUEST) && !wiki::is_quest_page("just text"));
    let q = wiki::parse_quest("Test Daily Errand", QUEST, 77, BASE);
    assert_eq!(
        (q.url.as_str(), q.rev),
        ("https://wiki.example/wiki/Test_Daily_Errand", 77)
    );
    assert_eq!(
        [
            &q.level,
            &q.recommended_level,
            &q.kind,
            &q.starts_with,
            &q.starts_at
        ],
        ["50+", "80+", "Solo", "Sample Questgiver", "Sampletown"]
    );
    assert!(q.repeat_secs == 72_000 && q.is_daily() && !q.is_one_time());
    assert_eq!(
        q.overview,
        "Sample Questgiver wants a fang from the beast in the hills."
    );
    assert_eq!(q.steps.len(), 3);
    assert_eq!(q.steps[0].coords, ["12.3N, 45.6E"]);
    assert_eq!(q.steps[0].stamps, ["TestErrandStarted"]);
    assert_eq!(q.steps[1].coords, ["20.1S, 30.2W"]);
    assert_eq!(q.steps[1].notes, ["It hits hard."]);
    assert_eq!(q.steps[1].stamps, ["TestErrandFang"]);
    assert_eq!(q.steps[2].stamps, ["TestErrandDone"]);
    assert!(q.extra_stamps.is_empty() && q.stamps().len() == 3);
    assert_eq!(q.loot, ["Sample Fang"]);
    assert_eq!(
        q.rewards,
        [
            "For Hand in the fang:",
            "Sample Trinket (x2)",
            "XP: 1,000,000"
        ]
    );
    assert_eq!(q.categories, ["Quests", "Sample Quests"]);
}

#[test]
fn kill_tasks_and_contracts_are_read() {
    let k = wiki::parse_quest("Sample Beast Kill Task", KILL, 5, BASE);
    assert_eq!(
        (k.kill_target(), k.kill_creature().as_str()),
        (50, "samplebeast")
    );
    assert!(Guide::default().is_kill_task(&k) && k.is_one_time());
    assert_eq!(
        (k.steps.len(), k.steps[0].stamps[0].as_str()),
        (2, "KillTaskSampleBeasts_0101")
    );

    let title = "Contract for Test Daily Errand";
    assert!(wiki::is_contract_page(title, CONTRACT));
    let c = wiki::parse_contract(title, CONTRACT, 9, BASE);
    assert_eq!(
        [&c.name, &c.level, &c.description],
        [title, "50", "Starts the errand again."]
    );
    assert_eq!(c.quests, ["Test Daily Errand", "Test Story Quest"]);
    assert_eq!(c.npc, "Sample Barkeep");
    assert_eq!(
        c.source,
        "Purchased from Sample Barkeep in the Sampletown inn."
    );
}

#[test]
fn paragraphs_timers_and_markup_are_understood() {
    let page = "{{Quest Summary}}\n== Walkthrough ==\nFirst go here.\nStill the first.\n\nThen go there 1.0N 2.0E.";
    let q = wiki::parse_quest("P", page, 0, BASE);
    assert_eq!(
        (q.steps.len(), q.steps[1].coords[0].as_str()),
        (2, "1.0N, 2.0E")
    );
    for (text, secs) in [
        ("7 days", 604_800),
        ("3d 12h", 302_400),
        ("1.5 hours", 5400),
        ("Weekly", 604_800),
        ("None", 0),
        ("whenever", -1),
    ] {
        assert_eq!(wiki::repeat_seconds(text), secs, "{text}");
    }
    let marked = "[[File:x.png|thumb|a [[link]]]] [[Foo|bar]] {{Itemlink|Baz}} &amp; <br/>end";
    assert_eq!(wiki::clean(marked), "bar Baz & end");
    // Text that isn't well formed comes through without harm.
    for odd in [
        "{{Quest Summary",
        "{{Quest Summary | a = [[b",
        "}}{{é|",
        "== ==",
        "#",
        "{{{{",
    ] {
        wiki::parse_quest(
            "é",
            &format!("{odd}\n== Rewards ==\n{odd}{{{{Rewards Table"),
            0,
            BASE,
        );
    }
}

#[test]
fn the_wikis_answers_are_read() {
    let m = wiki::members(
        r#"{"continue":{"cmcontinue":"page|X","continue":"-||"},"query":{"categorymembers":[{"ns":0,"title":"A"},{"ns":14,"title":"Category:B"},{"ns":6,"title":"File:C"}]}}"#,
        "categorymembers",
    )
    .unwrap();
    assert_eq!(
        (m.pages, m.categories, m.more.len()),
        (strings(&["A"]), strings(&["Category:B"]), 2)
    );
    let revs = wiki::last_revisions(
        r#"{"query":{"pages":[{"title":"A","lastrevid":12},{"title":"Gone","missing":true}]}}"#,
    );
    assert_eq!(revs, HashMap::from([("A".into(), 12)]));
    let text = wiki::contents(
        r#"{"query":{"pages":[{"title":"A","revisions":[{"revid":12,"slots":{"main":{"content":"hello"}}}]}]}}"#,
    );
    assert_eq!(text, [("A".to_owned(), 12, "hello".to_owned())]);
    assert!(wiki::members("not json", "x").is_none() && wiki::last_revisions("[").is_empty());
    assert_eq!(
        wiki::api_url(
            "https://a/api.php",
            &[("action", "query"), ("titles", "A B|C&D")]
        ),
        "https://a/api.php?format=json&formatversion=2&action=query&titles=A%20B%7CC%26D"
    );
}

#[test]
fn only_edited_pages_are_read_again() {
    assert_eq!(
        feed::rank_of("Category:Society Quests: Knight Rank"),
        "Knight"
    );
    assert_eq!(
        feed::rank_of("Category:Joining a Society Quests"),
        "Joining"
    );
    assert!(
        feed::skip_category("Category:Quest Items")
            && !feed::skip_category("Category:Society Quests")
    );
    let quest = |title: &str, rev| GuideQuest {
        title: title.into(),
        rev,
        ..GuideQuest::default()
    };
    let old = Guide {
        reader: READER_VERSION,
        updated: Some(NOW),
        quests: vec![quest("Same", 1), quest("Edited", 1), quest("Dropped", 1)],
        ..Guide::default()
    };
    let listed = BTreeMap::from([("Same".into(), 1), ("Edited".into(), 2), ("New".into(), 3)]);
    assert_eq!(feed::pages_to_read(&old, &listed), ["Edited", "New"]);
    let older = Guide {
        reader: 0,
        ..old.clone()
    };
    assert_eq!(feed::pages_to_read(&older, &listed).len(), 3);
    let fresh = HashMap::from([
        ("Edited".into(), quest("Edited", 2)),
        ("New".into(), quest("New", 3)),
    ]);
    let g = feed::merge(&old, &listed, fresh, HashMap::new(), NOW);
    let kept: Vec<_> = g.quests.iter().map(|q| (q.title.as_str(), q.rev)).collect();
    assert_eq!(kept, [("Edited", 2), ("New", 3), ("Same", 1)]);
    assert!(!feed::due(&old, NOW + 3600) && feed::due(&old, NOW + 86_400));
    assert!(feed::due(&Guide::default(), NOW));
}

/// A wiki of one quest, one kill task and one contract.
#[derive(Default)]
struct Wiki {
    asked: Vec<String>,
    said: Vec<String>,
}

impl Fetch for Wiki {
    fn get(&mut self, url: &str) -> Result<String, String> {
        self.asked.push(url.into());
        let member = |ns: u32, title: &str| serde_json::json!({ "ns": ns, "title": title });
        let list = |name: &str, all: Vec<serde_json::Value>| {
            Ok(serde_json::json!({ "query": { name: all } }).to_string())
        };
        if url.contains("list=embeddedin") {
            return list("embeddedin", vec![member(0, "Test Daily Errand")]);
        }
        if url.contains("cmtitle=") {
            let named = |c: &str| url.contains(&format!("cmtitle=Category%3A{c}&"));
            return list(
                "categorymembers",
                if named("Kill_Tasks") {
                    vec![member(0, "Sample Beast Kill Task")]
                } else if named("Society_Quests") {
                    vec![member(14, "Category:Knight Rank Quests")]
                } else if named("Knight%20Rank%20Quests") {
                    vec![member(0, "Test Daily Errand")]
                } else if named("Contracts") {
                    vec![member(0, "Contract for Test Daily Errand")]
                } else {
                    Vec::new()
                },
            );
        }
        let pages = [
            ("Test Daily Errand", QUEST),
            ("Sample Beast Kill Task", KILL),
            ("Contract for Test Daily Errand", CONTRACT),
        ]
        .map(|(title, text)| {
            serde_json::json!({ "title": title, "lastrevid": 4,
                "revisions": [{ "revid": 4, "slots": { "main": { "content": text } } }] })
        });
        Ok(serde_json::json!({ "query": { "pages": pages } }).to_string())
    }

    fn status(&mut self, text: String) {
        self.said.push(text);
    }
}

#[test]
fn a_read_lists_checks_and_fetches() {
    let mut web = Wiki::default();
    let (g, read) = feed::read_wiki(&Guide::default(), NOW, &mut web).unwrap();
    assert_eq!((g.quests.len(), g.contracts.len(), read), (2, 1, 3));
    assert_eq!(g.kill_tasks, ["Sample Beast Kill Task"]);
    assert_eq!(
        g.society_rank(g.find("test daily errand").unwrap()),
        "Knight"
    );
    assert!(web
        .asked
        .iter()
        .all(|u| u.starts_with("https://asheron.fandom.com/api.php?") && u.ends_with("&maxlag=5")));
    assert!(web.said.iter().any(|s| s.starts_with("reading pages")));
    let (again, read) = feed::read_wiki(&g, NOW + 9, &mut Wiki::default()).unwrap();
    assert_eq!((again.quests, read), (g.quests, 0));
}

struct List(Result<String, String>);

impl Fetch for List {
    fn get(&mut self, url: &str) -> Result<String, String> {
        assert_eq!(url, feed::QUEST_LIST_URL);
        self.0.clone()
    }
    fn status(&mut self, _: String) {}
}

#[test]
fn a_quest_list_is_taken_only_when_it_is_one() {
    let whole = format!("QuestFlag,Quest\n{}", "a,b\n".repeat(1200));
    let check = |answer, have| feed::check_quest_list(have, &mut List(answer));
    assert_eq!(check(Ok(whole.clone()), None).0, Some(whole.clone()));
    assert_eq!(
        check(Ok(whole.clone()), Some(whole.as_str())).1,
        "The quest list is up to date."
    );
    assert!(check(Ok("<html>".into()), None).0.is_none());
    assert!(check(Err("no network".into()), None)
        .1
        .ends_with("no network"));
}
