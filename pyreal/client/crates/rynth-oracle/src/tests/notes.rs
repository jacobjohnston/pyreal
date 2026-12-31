use super::folder;
use crate::book::Book;
use crate::files::{self, Files};
use crate::rewards::{parse_count, parse_percent, percent, Reward, MAX_PERCENT};
use crate::settings::Settings;

fn reward() -> Reward {
    Reward {
        xp_percent: 1.5,
        lum_percent: 2.0,
        level: 275,
        counts: [3, 1, 2, 1, 1, 1, 2],
    }
}

#[test]
fn rewards_read_as_utilitybelt_writes_them() {
    let r = reward();
    assert_eq!(r.short_summary(), "1.5%XP 2%Lum 3C 1T 2M 1Y 1R 1B 2D L275");
    assert_eq!(
        [percent(12.345), percent(0.1234), percent(1.234)],
        ["12.3", "0.123", "1.23"]
    );
    assert_eq!(parse_percent("2,5%"), Some(2.5));
    assert_eq!(parse_percent("5000"), Some(MAX_PERCENT));
    assert_eq!((parse_percent("abc"), parse_count("1.5")), (None, None));
    assert_eq!((parse_count("-4"), parse_count("")), (Some(0), Some(0)));
    assert!(Reward::default().is_empty() && !r.is_empty());
}

#[test]
fn a_percentage_keeps_the_level_it_was_noted_at() {
    let r = reward();
    let mut fields = r.fields();
    fields[2] = "9".into();
    assert_eq!(
        Reward::from_fields(&fields, Some(&r), 126).unwrap().level,
        275
    );
    fields[0] = "3".into();
    assert_eq!(
        Reward::from_fields(&fields, Some(&r), 126).unwrap().level,
        126
    );
    fields[8] = "x".into();
    assert_eq!(
        Reward::from_fields(&fields, None, 1),
        Err("MMDs isn't a whole number.".into())
    );
}

#[test]
fn notes_are_kept_for_each_character() {
    let root = folder("notes");
    let files = Files::new(&root);
    let path = files.book("Some World", "Test \"Char\"");
    let mut book = Book::default();
    book.set_tracked("early", true);
    assert!(
        book.tracked().is_empty(),
        "nothing is kept with no character"
    );
    assert_eq!(book.load(path.clone(), "Some World", "Test \"Char\""), None);
    for flag in ["killtaskdrudges", "30minattributes", "KillTaskDrudges"] {
        book.set_tracked(flag, true);
    }
    book.set_reward("30minattributes", reward());

    let mut again = Book::default();
    again.load(path.clone(), "Some World", "Test \"Char\"");
    assert_eq!(again.tracked(), ["killtaskdrudges", "30minattributes"]);
    assert_eq!(again.reward("30MinAttributes"), Some(&reward()));
    again.set_reward("30minattributes", Reward::default());
    again.set_tracked("KILLTASKDRUDGES", false);
    assert_eq!((again.reward_count(), again.tracked().len()), (0, 1));

    files::write(&path, "{ not json").unwrap();
    assert!(again.load(path.clone(), "", "").is_some() && again.tracked().is_empty());
    assert!(path.with_extension("json.bak").is_file());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn utilitybelts_rewards_come_in() {
    let root = folder("import");
    let ub = root.join("quest_rewards.json");
    files::write(
        &ub,
        r#"{"SchemaVersion":2,"Rewards":{"stipendtimer_0812":{"XpPercent":1.25,"RecordedLevel":300,"Coins":5},"emptyone":{"XpPercent":0}}}"#,
    )
    .unwrap();
    let mut book = Book::default();
    book.load(Files::new(&root).book("W", "Kelp"), "W", "Kelp");
    assert_eq!(book.import(&ub), 1);
    let r = book.reward("stipendtimer_0812").unwrap();
    assert_eq!((r.counts[0], r.level), (5, 300));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn settings_keep_what_they_do_not_know() {
    let fresh = Settings::default();
    let on = [
        fresh.hide_replies,
        fresh.auto_void_window,
        fresh.alert_timers,
        fresh.alert_all,
        fresh.check_list_daily,
        fresh.wiki_on,
        fresh.wiki_daily,
        fresh.guide_hide_done,
        fresh.ai_on,
    ];
    assert_eq!(on, [false; 9]);
    let s = Settings::parse(
        r#"{"askAiOn":true,"askAiKey":"AQAA","tabName":"Guide","someday":3,"lastQuestListCheck":"2026-10-13T12:00:00Z"}"#,
    );
    assert!(s.ai_on && s.tab == "Guide" && s.last_list_check == Some(super::NOW));
    let text = s.to_json();
    assert!(text.contains("\"askAiKey\": \"AQAA\"") && text.contains("\"someday\": 3"));
    assert_eq!(Settings::parse(&text), s);
    assert_eq!(Settings::parse("junk"), fresh);
}

#[test]
fn a_name_never_leaves_its_folder() {
    assert_eq!(files::safe_name("../..\\x"), "_.._x");
    assert_eq!(files::safe_name(" . "), "_");
    let pack = Files::new("/suite".as_ref()).pack("My/Server");
    assert!(pack.ends_with("RynthOracle/packs/quests.my_server.csv"));
}

#[test]
fn a_file_from_before_the_switches_started_off_starts_them_off_once() {
    let old = Settings::parse(
        r#"{"readQuestsAtLogin":true,"hideOwnQuestReplies":true,"autoShowVoidWindow":true,"alertTimers":true,"mainWindowOpen":true}"#,
    );
    assert!(!old.hide_replies && !old.auto_void_window && !old.alert_timers && old.main_open);
    // The daily read stays on only for a player who turned the feed on.
    let daily = |on: bool| {
        let text =
            format!(r#"{{"readQuestsAtLogin":true,"wikiFeedOn":{on},"wikiFeedDaily":true}}"#);
        Settings::parse(&text).wiki_daily
    };
    assert!(daily(true) && !daily(false));
    let mut chosen = old;
    chosen.auto_void_window = true;
    let text = chosen.to_json();
    assert!(!text.contains("readQuestsAtLogin"));
    assert!(Settings::parse(&text).auto_void_window);
}
