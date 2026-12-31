use super::sample_guide;
use crate::ai;
use crate::ask::{corpus, stem, tokenize, Index, Note, Opens};
use crate::catalog::Catalog;

fn note(title: &str, text: &str) -> Note {
    Note {
        title: title.into(),
        section: String::new(),
        text: text.into(),
        opens: Opens::Quest(title.into()),
    }
}

fn titles(index: &Index, question: &str) -> Vec<String> {
    index
        .search(question)
        .into_iter()
        .map(|h| h.note.title)
        .collect()
}

#[test]
fn a_question_is_cut_to_its_words() {
    assert_eq!(
        tokenize("Where do I get the Shiny Keys for Asheron's Castle? (12.3N)"),
        ["shiny", "key", "asheron", "castle", "12", "3n"]
    );
    assert_eq!(
        [stem("bodies"), stem("glass"), stem("status")],
        ["body", "glass", "status"]
    );
    assert!(tokenize("how do you do it?").is_empty());
}

#[test]
fn notes_rank_by_the_words_they_share() {
    let index = Index::new(vec![
        note(
            "Gem Quest",
            "Bring the red gem to the sage. The sage lives in Sampletown.",
        ),
        note("Sage Errand", "Visit the sage."),
        note(
            "Long Walk",
            &("walk far through the hills ".repeat(40) + "gem"),
        ),
        note("Unrelated", "Nothing about that here."),
    ]);
    assert_eq!(titles(&index, "red gem"), ["Gem Quest", "Long Walk"]);
    assert_eq!(
        index.search("red gem")[0].snippet,
        "Bring the red gem to the sage."
    );
    assert_eq!(titles(&index, "sage")[0], "Sage Errand");
    for nothing in ["dragon", "", "the of and"] {
        assert!(index.search(nothing).is_empty());
    }
    let same = Index::new(vec![
        note("One", "gem"),
        note("One", "gem"),
        note("One", "gem"),
        note("Two", "gem"),
    ]);
    assert_eq!(titles(&same, "gem"), ["One", "One", "Two"]);
    let long = Index::new(vec![note("Accent", &"é".repeat(500))]);
    assert_eq!(long.search("accent")[0].snippet.chars().count(), 260);
}

#[test]
fn the_quest_list_and_the_guide_answer() {
    let mut catalog = Catalog::default();
    catalog.load(None, None);
    let notes = corpus(&catalog, &sample_guide());
    let of = |title: &str| notes.iter().filter(|n| n.title == title).count();
    assert_eq!(
        of("Broker Contracts"),
        1,
        "the rows of one name are one note"
    );
    assert_eq!(of("Test Daily Errand"), 3);
    let index = Index::new(notes);
    let fang = &index.search("where do I loot the sample fang?")[0].note;
    assert_eq!(fang.opens, Opens::Guide("Test Daily Errand".into()));
    assert_eq!(
        titles(&index, "attribute redistribution")[0],
        "Attribute and Skill Redistribution"
    );
}

#[test]
fn questions_go_only_to_a_safe_address() {
    let to = |base: &str| ai::endpoint(base);
    let whole = Some("https://host.example/v1/chat/completions".to_owned());
    assert_eq!(to("https://host.example/v1/"), whole);
    assert_eq!(to("https://host.example/v1/chat/completions"), whole);
    for bad in [
        "http://host.example/v1",
        "",
        "not a url",
        "ftp://localhost/v1",
        "http://localhost@host.example/v1",
        "http://127.0.0.1.host.example/v1",
        "https://a b/v1",
    ] {
        assert_eq!(to(bad), None, "{bad}");
    }
    assert!(to("http://localhost:11434/v1").is_some() && to("http://127.0.0.1:8080/v1").is_some());
    assert_eq!(ai::host_of(ai::DEFAULT_URL), "openrouter.ai");
}

#[test]
fn a_request_holds_the_notes_and_the_reply_is_read() {
    let index = Index::new(vec![note("Fang", &"fang ".repeat(1000))]);
    let hits = index.search("fang");
    let body: serde_json::Value =
        serde_json::from_str(&ai::body(" ", "Where is the fang?", &hits)).unwrap();
    assert_eq!(body["model"], ai::DEFAULT_MODEL);
    let user = body["messages"][1]["content"].as_str().unwrap();
    assert!(user.contains("[1] Fang") && user.ends_with("Question: Where is the fang?"));
    assert!(user.len() < 1700);

    let reply =
        |content: &str| format!("{{\"choices\":[{{\"message\":{{\"content\":{content}}}}}]}}");
    assert_eq!(
        ai::parse_reply(200, &reply("\" Loot it. \"")),
        Ok("Loot it.".into())
    );
    let parts = r#"[{"type":"thinking","text":"hm"},{"type":"text","text":"Loot "},"it."]"#;
    assert_eq!(ai::parse_reply(200, &reply(parts)), Ok("Loot it.".into()));
    assert!(ai::parse_reply(200, &reply("\"\""))
        .unwrap_err()
        .contains("empty"));
    assert_eq!(
        ai::parse_reply(401, r#"{"error":{"message":"bad key"}}"#),
        Err("The provider said (401): bad key".into())
    );
    assert_eq!(
        ai::parse_reply(500, "<html>"),
        Err("The provider answered 500.".into())
    );
}
