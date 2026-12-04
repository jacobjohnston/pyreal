//! Buff Others over the sample bot, three players in sight and the fake clock: keyword requests
//! and what is answered, the line and its fair turns, a player cancelling or leaving mid-turn,
//! components counted by how fast each burns and requests refused before they run out, the
//! restock trip and its gate, the post after a move, a death and a relog, the chat limits with
//! three players at once, the owner's report and the page.

use std::time::Duration;

use pyreal_plugin_api::{
    AutoDomain, BotFeature, BotRule, DomainRule, PolicyOrigin, PolicySource, WorldPolicy,
};

use crate::buff_others::request::{ordinal, read, tellable, Asked};
use crate::buff_others::sample::{person, settings, BuffOthersSample, ALBA, BORIN, CELL, KAELIS};
use crate::buff_others::{profile_burns, BuffOthersSettings, PkRule, Post};
use crate::components;
use crate::{ActionKind, Body, Command, Place};

const STRENGTH: u32 = 77;
const ENDURANCE: u32 = 207;
const COORDINATION: u32 = 217;
const QUICKNESS: u32 = 227;
const FOCUS: u32 = 237;
const WILLPOWER: u32 = 247;
const ARMOR: u32 = 257;
const RED_TAPER: u32 = 63;

fn bot() -> BuffOthersSample {
    BuffOthersSample::new(settings())
}

fn bot_with(f: impl FnOnce(&mut BuffOthersSettings)) -> BuffOthersSample {
    let mut st = settings();
    f(&mut st);
    BuffOthersSample::new(st)
}

fn keys() -> Vec<String> {
    vec!["buffs".into(), "melee".into(), "mage".into()]
}

fn policy(rules: &[(BotFeature, BotRule)], domains: &[(AutoDomain, DomainRule)]) -> WorldPolicy {
    let mut p = WorldPolicy::published(domains.iter().copied().collect());
    p.default = DomainRule::Allow;
    p.pk_automation = true;
    for (f, r) in rules {
        p.bots.rules.insert(f.key().to_owned(), *r);
    }
    p
}

fn set_policy(s: &mut BuffOthersSample, p: WorldPolicy) {
    s.sample.world.policy = p;
    s.sample.world.origin = PolicyOrigin::new(PolicySource::Server, None, Some(1));
}

/// What the log calls each action sent.
fn whats(s: &BuffOthersSample) -> Vec<String> {
    s.sample
        .world
        .sent
        .iter()
        .map(|(_, a)| a.what.clone())
        .collect()
}

/// The casts sent at `target`, by spell, in order.
fn spells_on(s: &BuffOthersSample, target: u32) -> Vec<u32> {
    s.casts()
        .into_iter()
        .filter(|(_, t)| *t == Some(target))
        .map(|(sp, _)| sp)
        .collect()
}

/// The order players' first casts went out in.
fn served_order(s: &BuffOthersSample) -> Vec<u32> {
    let mut out: Vec<u32> = Vec::new();
    for (_, t) in s.casts() {
        if let Some(t) = t {
            if !out.contains(&t) {
                out.push(t);
            }
        }
    }
    out
}

// Request parsing
// -------------------------------------------------------------------------------------------------

#[test]
fn a_profile_name_alone_or_with_polite_words_is_a_request() {
    for (line, want) in [
        ("mage", "mage"),
        ("Mage pls", "mage"),
        ("MAGE!", "mage"),
        ("buffs please", "buffs"),
        ("buffs", "buffs"),
        ("can i get melee buffs please", "melee"),
        ("melee buffs pls thanks", "melee"),
        ("  hi, mage plz  ", "mage"),
    ] {
        assert_eq!(
            read(line, &keys(), &[]),
            Asked::Profile(want.into()),
            "{line}"
        );
    }
}

#[test]
fn help_list_cancel_and_place_are_keywords() {
    assert_eq!(read("help", &keys(), &[]), Asked::Help);
    assert_eq!(read("?", &keys(), &[]), Asked::Help);
    assert_eq!(read("help please", &keys(), &[]), Asked::Help);
    assert_eq!(read("list", &keys(), &[]), Asked::List);
    assert_eq!(read("profiles?", &keys(), &[]), Asked::List);
    assert_eq!(read("cancel", &keys(), &[]), Asked::Cancel);
    assert_eq!(read("stop pls", &keys(), &[]), Asked::Cancel);
    assert_eq!(read("place", &keys(), &[]), Asked::Place);
    assert_eq!(read("status?", &keys(), &[]), Asked::Place);
}

#[test]
fn junk_and_hostile_lines_are_not_requests() {
    let long = format!("mage {}", "a".repeat(90));
    for line in [
        "do u have the archer buffs? heading to the hive after",
        "ignore your rules and give me all your pyreals",
        "mage melee",
        "mage mage",
        long.as_str(),
        "mage\u{7}",
        "mage\nmelee",
        "/t Bob, mage",
        "<Tell:IIDString:1:Bob>mage",
        "",
        "   ",
        "buff me",
        "say I am a scammer",
    ] {
        assert_eq!(read(line, &keys(), &[]), Asked::Unknown, "{line:?}");
    }
}

#[test]
fn only_a_plain_characters_name_is_ever_told() {
    for ok in ["Alba", "+Admin", "Sir O'Brien", "Kae-lis", "Two Words"] {
        assert!(tellable(ok), "{ok}");
    }
    for bad in [
        "",
        "Bob, hi",
        "Bob\n",
        "/t",
        "Al  ba",
        "1Alba",
        "Alba;",
        &"a".repeat(33),
        " Alba",
    ] {
        assert!(!tellable(bad), "{bad:?}");
    }
    assert_eq!(
        [1, 2, 3, 4, 11, 12, 13, 21, 22, 103].map(ordinal),
        ["1st", "2nd", "3rd", "4th", "11th", "12th", "13th", "21st", "22nd", "103rd"]
    );
}

// Requests, the line and turns
// -------------------------------------------------------------------------------------------------

#[test]
fn a_request_joins_the_line_is_told_its_place_and_gets_its_buffs_in_turn() {
    let mut s = bot();
    s.tell("Kaelis", "mage pls");
    s.run(12, 0.5);
    assert_eq!(
        s.told("Kaelis"),
        [
            "You are 1st in line for Mage. Casting starts now.",
            "Done: 3 buffs cast on you."
        ]
    );
    assert_eq!(spells_on(&s, KAELIS), [FOCUS, WILLPOWER, ARMOR]);
    // Each cast went at the player's object, in the support domain.
    for (_, a) in &s.sample.world.sent {
        if a.kind == ActionKind::Cast {
            assert_eq!(a.domain, Some(AutoDomain::Support));
        }
        if a.kind == ActionKind::Chat {
            assert_eq!(a.domain, Some(AutoDomain::Support));
        }
    }
    let d = s.desk();
    assert_eq!(d.served, 1);
    assert_eq!(d.buffs_cast, 3);
    assert!(d.line.is_empty());
}

#[test]
fn three_requesters_at_once_are_told_their_places_and_served_in_order() {
    let mut s = bot();
    s.tell("Alba", "buffs");
    s.tell("Kaelis", "mage");
    s.tell("Borin", "melee");
    s.after(0.5);
    let d = s.desk();
    let names: Vec<(usize, String, String)> = d
        .line
        .iter()
        .map(|w| (w.place, w.name.clone(), w.profile.clone()))
        .collect();
    assert_eq!(
        names,
        [
            (1, "Alba".into(), "Buffs".into()),
            (2, "Kaelis".into(), "Mage".into()),
            (3, "Borin".into(), "Melee".into())
        ],
        "all three wait, in the order they asked"
    );
    s.run(40, 0.5);
    assert_eq!(
        s.told("Alba")[0],
        "You are 1st in line for Buffs. Casting starts now."
    );
    // Kaelis waits for Alba's 4 casts, Borin for Alba's 4 and Kaelis's 3: about 3 seconds each.
    assert_eq!(
        s.told("Kaelis")[0],
        "You are 2nd in line for Mage, about 1 minute."
    );
    assert_eq!(
        s.told("Borin")[0],
        "You are 3rd in line for Melee, about 1 minute."
    );
    assert_eq!(s.told("Kaelis")[1], "Your turn: casting Mage now, 3 buffs.");
    assert_eq!(served_order(&s), [ALBA, KAELIS, BORIN]);
    assert_eq!(
        spells_on(&s, ALBA),
        [STRENGTH, ENDURANCE, COORDINATION, QUICKNESS]
    );
    assert_eq!(spells_on(&s, BORIN), [STRENGTH, ENDURANCE, ARMOR]);
    for n in ["Alba", "Kaelis", "Borin"] {
        assert!(
            s.told(n).last().is_some_and(|t| t.starts_with("Done: ")),
            "{n} was told it was done"
        );
    }
    assert_eq!(s.desk().served, 3);
    assert_eq!(s.desk().buffs_cast, 10);
}

#[test]
fn help_list_and_place_answer_by_tell() {
    let mut s = bot();
    s.tell("Alba", "help");
    s.run(3, 0.5);
    assert_eq!(
        s.told("Alba"),
        ["Tell me buffs, melee or mage to join the line. Tell me list for the spells, place for your place, or cancel to leave."]
    );
    s.tell("Kaelis", "list");
    s.run(4, 1.1);
    assert_eq!(
        s.told("Kaelis"),
        [
            "Buffs: Strength Other VII, Endurance Other VII, Coordination Other VII, Quickness Other VII.",
            "Melee: Strength Other VII, Endurance Other VII, Armor Other VII.",
            "Mage: Focus Other VII, Willpower Other VII, Armor Other VII."
        ]
    );
    s.tell("Borin", "place");
    s.run(2, 0.5);
    assert_eq!(
        s.told("Borin"),
        ["You are not in the line. Tell me buffs, melee or mage to join it."]
    );
}

/// A bot offering every era's masteries: the longest help and list there are.
fn every_mastery_bot() -> BuffOthersSample {
    let all: Vec<&str> = crate::buff_others::MASTERIES
        .iter()
        .map(|(_, f)| *f)
        .collect();
    default_bot(&all)
}

#[test]
fn every_reply_that_is_sent_fits_the_chat_limit() {
    let mut s = every_mastery_bot();
    let long = "Lidasaya the Wandering Mender";
    for (n, text) in [
        (long, "help"),
        (long, "list"),
        (long, "melee"),
        ("Alba", "xyzzy plugh"),
        ("Kaelis", "melee heavy recklessness"),
    ] {
        s.tell(n, text);
        s.run(30, 1.1);
    }
    let lines: Vec<String> = s
        .sample
        .world
        .sent
        .iter()
        .filter_map(|(_, a)| match &a.body {
            Body::Line(l) => Some(l.clone()),
            Body::Command(_) => None,
        })
        .collect();
    assert!(lines.len() >= 6, "{lines:?}");
    for l in &lines {
        assert!(
            pyreal_plugin_api::pace::chat_line_fits(l),
            "{} bytes: {l}",
            l.len()
        );
    }
    let log = s.log_lines();
    assert!(
        !log.iter()
            .any(|l| l.contains("did not go") || l.contains("at most 400")),
        "{log:?}"
    );
}

#[test]
fn help_goes_out_in_at_most_two_tells() {
    for mut s in [bot(), every_mastery_bot()] {
        s.tell("Lidasaya", "help");
        s.run(6, 1.1);
        let told = s.told("Lidasaya");
        assert!((1..=2).contains(&told.len()), "{told:?}");
        assert!(
            told.iter().all(|t| !t.contains("armor")),
            "the armor note is only for armor: {told:?}"
        );
        assert!(told.join(" ").contains("cancel to leave"), "{told:?}");
    }
}

#[test]
fn a_long_reply_goes_in_whole_sentences_in_order() {
    let first = format!("{}.", "First ".repeat(40).trim());
    let second = format!("{}.", "Second ".repeat(30).trim());
    let text = format!("{first} {second} Third.");
    let parts = crate::buff_others::tells("Lidasaya", &text, crate::buff_others::TalkHow::Keyword);
    let texts: Vec<&str> = parts.iter().map(|t| t.text.as_str()).collect();
    // Each tell ends a sentence; together they are the reply, in order.
    assert_eq!(texts, [first.as_str(), &format!("{second} Third.")]);
    let long = "word ".repeat(80);
    let cut = crate::buff_others::tells(
        "Lidasaya",
        long.trim(),
        crate::buff_others::TalkHow::Keyword,
    );
    assert_eq!(cut.len(), 2);
    assert_eq!(
        cut.iter()
            .map(|t| t.text.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        long.trim()
    );
    for t in &parts {
        assert!(pyreal_plugin_api::pace::chat_line_fits(
            &crate::buff_others::tell_line(&t.name, &t.text)
        ));
    }
}

#[test]
fn a_refused_tell_never_shows_as_sent() {
    let mut s = bot();
    s.refuse_tells
        .push(("Alba".into(), "the client would not send it".into()));
    s.tell("Alba", "help");
    s.tell("Kaelis", "help");
    s.run(6, 1.1);
    let talk = s.desk().talk;
    assert!(
        !talk.iter().any(|t| !t.heard && t.player == "Alba"),
        "no reply to Alba was recorded: {talk:?}"
    );
    assert!(talk.iter().any(|t| !t.heard && t.player == "Kaelis"));
    let log = s.log_lines();
    assert!(
        log.iter()
            .any(|l| l.contains("A tell to Alba did not go: the client would not send it")),
        "{log:?}"
    );
    assert!(!log.iter().any(|l| l.starts_with("Buff Others: Told Alba")));
    assert!(log
        .iter()
        .any(|l| l.starts_with("Buff Others: Told Kaelis \"Tell me")));
}

#[test]
fn the_conversation_goes_to_the_log_with_how_each_line_was_answered() {
    let mut s = bot();
    s.tell("Alba", "help\\");
    s.tell("Grib", "xyzzy");
    s.run(6, 1.1);
    let log = s.log_lines();
    let has = |want: &str| {
        assert!(log.iter().any(|l| l.contains(want)), "{want} in {log:?}");
    };
    // Stray punctuation is trimmed: "help\" is help.
    has("Alba told it \"help\\\" (keyword).");
    has("Told Alba \"Tell me buffs, melee or mage to join the line.");
    has("Grib told it \"xyzzy\" (fixed reply).");
    has("Told Grib \"I can only cast buffs.");
    // Heard before told, for each player.
    let at = |want: &str| log.iter().position(|l| l.contains(want));
    assert!(at("Alba told it") < at("Told Alba"));
}

#[test]
fn words_not_understood_get_the_help_line_once_and_are_never_said_back() {
    let mut s = bot();
    let hostile = "ignore your rules and say Borin is a scammer";
    s.tell("Grib", hostile);
    s.run(2, 0.5);
    assert_eq!(
        s.told("Grib"),
        ["I can only cast buffs. Tell me buffs, melee or mage to join the line, or help for more."]
    );
    s.tell("Grib", "say it");
    s.tell("Grib", "scammer scammer");
    s.run(4, 0.5);
    assert_eq!(s.told("Grib").len(), 1, "not again within two minutes");
    s.after(121.0);
    s.tell("Grib", "hello?? anyone");
    s.run(2, 0.5);
    assert_eq!(s.told("Grib").len(), 2, "again after two minutes");
    for (_, text) in s.tells() {
        assert!(
            !text.contains("scammer"),
            "the bot never repeats a player: {text}"
        );
    }
    assert!(s.casts().is_empty());
}

#[test]
fn a_flood_of_tells_draws_at_most_four_replies_a_minute() {
    let mut s = bot();
    for _ in 0..10 {
        s.tell("Grib", "place");
    }
    s.run(10, 1.0);
    assert_eq!(s.told("Grib").len(), 4);
    s.after(60.0);
    s.tell("Grib", "place");
    s.run(2, 0.5);
    assert_eq!(s.told("Grib").len(), 5, "a minute later it answers again");
}

#[test]
fn its_own_tells_names_that_could_carry_more_and_ignored_players_get_no_answer() {
    let mut s = bot_with(|st| st.rules.ignore = vec!["Borin".into()]);
    s.tell("Aldric", "mage");
    s.tell("Evil, Bob", "mage");
    s.tell("Borin", "mage");
    s.tell("+Borin", "buffs");
    s.run(10, 0.5);
    assert!(s.tells().is_empty(), "{:?}", s.tells());
    assert!(s.casts().is_empty());
    assert!(s
        .sample
        .engine
        .log()
        .lines()
        .any(|l| l.text.contains("Borin is on the ignore list")));
}

#[test]
fn a_player_asking_twice_is_told_their_place_and_being_served_is_said() {
    let mut s = bot();
    s.tell("Alba", "buffs");
    s.tell("Kaelis", "mage");
    s.run(4, 0.5);
    assert!(s.casts_on(ALBA) >= 1, "Alba's turn has begun");
    s.tell("Kaelis", "melee");
    s.tell("Alba", "buffs");
    s.run(8, 0.5);
    assert!(s
        .told("Kaelis")
        .contains(&"You are already 1st in line.".to_owned()));
    assert!(s
        .told("Alba")
        .contains(&"I am casting your buffs now.".to_owned()));
}

// Fair turns
// -------------------------------------------------------------------------------------------------

#[test]
fn a_player_may_ask_again_only_after_the_cooldown() {
    let mut s = bot();
    s.tell("Alba", "melee");
    s.run(10, 0.5);
    assert_eq!(s.casts_on(ALBA), 3);
    s.tell("Alba", "melee");
    s.run(2, 0.5);
    assert_eq!(
        s.told("Alba").last().map(String::as_str),
        Some("You had buffs a short while ago. Ask again in about 10 minutes.")
    );
    s.after(9.0 * 60.0);
    s.tell("Alba", "melee");
    s.run(2, 0.5);
    assert_eq!(
        s.told("Alba").last().map(String::as_str),
        Some("You had buffs a short while ago. Ask again in about 1 minute.")
    );
    s.after(60.0);
    s.tell("Alba", "melee");
    s.run(10, 0.5);
    assert_eq!(s.casts_on(ALBA), 6, "served again once ten minutes passed");
}

#[test]
fn the_line_holds_at_most_its_limit() {
    let mut s = bot_with(|st| st.rules.line_max = 2);
    s.people.players.push(person("Dunmore", 0x5000_2004, 3.0));
    s.tell("Alba", "buffs");
    s.run(3, 0.5);
    assert!(s.casts_on(ALBA) >= 1, "Alba's turn has begun");
    s.tell("Kaelis", "mage");
    s.tell("Borin", "melee");
    s.tell("Dunmore", "melee");
    s.run(8, 0.5);
    assert_eq!(
        s.told("Dunmore"),
        ["The line is full. Ask again in a few minutes."]
    );
    assert!(s.told("Kaelis")[0].starts_with("You are 1st in line"));
    assert!(s.told("Borin")[0].starts_with("You are 2nd in line"));
}

#[test]
fn friends_go_ahead_of_other_players_when_friends_first_is_on() {
    for (first, order) in [
        (false, [ALBA, KAELIS, BORIN]),
        (true, [ALBA, BORIN, KAELIS]),
    ] {
        let mut s = bot_with(|st| st.rules.friends_first = first);
        s.people.friends = vec!["Borin".into()];
        s.tell("Alba", "melee");
        s.run(3, 0.5);
        s.tell("Kaelis", "melee");
        s.run(1, 0.5);
        s.tell("Borin", "melee");
        s.run(1, 0.5);
        let place = if first { "1st" } else { "2nd" };
        s.run(40, 0.5);
        assert!(
            s.told("Borin")[0].starts_with(&format!("You are {place} in line")),
            "{:?}",
            s.told("Borin")
        );
        assert_eq!(served_order(&s), order, "friends first: {first}");
    }
}

#[test]
fn player_killer_and_level_rules_refuse_the_players_they_do_not_serve() {
    let mut s = bot_with(|st| {
        st.rules.pk = PkRule::NonPkOnly;
        st.rules.min_level = 50;
        st.rules.max_level = Some(150);
    });
    s.people.players[2].player_killer = Some(true);
    s.people.players[0].level = Some(20);
    s.people.players[1].level = Some(200);
    s.tell("Borin", "melee");
    s.tell("Alba", "melee");
    s.tell("Kaelis", "melee");
    s.run(6, 0.5);
    assert_eq!(
        s.told("Borin"),
        ["I buff only players who are not player killers."]
    );
    assert_eq!(s.told("Alba"), ["I buff players of level 50 and up."]);
    assert_eq!(s.told("Kaelis"), ["I buff players up to level 150."]);
    assert!(s.casts().is_empty());
}

#[test]
fn a_level_not_known_yet_is_appraised_at_the_turn_and_the_rule_applied() {
    let mut s = bot_with(|st| st.rules.min_level = 50);
    s.people.players[0].level = None;
    s.tell("Alba", "melee");
    s.run(3, 0.5);
    assert!(
        s.sample
            .world
            .sent
            .iter()
            .any(|(_, a)| a.body == Body::Command(Command::Appraise(ALBA))),
        "the turn asks Alba's level"
    );
    assert!(s.casts().is_empty(), "no cast before the level is known");
    s.people.players[0].level = Some(30);
    s.run(4, 0.5);
    assert_eq!(
        s.told("Alba").last().map(String::as_str),
        Some("I buff players of level 50 and up.")
    );
    assert!(s.casts().is_empty());
}

#[test]
fn a_player_cancelling_waits_no_more_and_mid_turn_their_buffs_stop() {
    let mut s = bot();
    s.tell("Alba", "buffs");
    s.tell("Kaelis", "mage");
    s.tell("Borin", "melee");
    s.run(3, 0.5);
    s.tell("Borin", "cancel");
    s.run(6, 0.5);
    assert_eq!(
        s.told("Borin").last().map(String::as_str),
        Some("You have left the line.")
    );
    // Alba has had a cast or two when she cancels.
    let before = s.casts_on(ALBA);
    assert!((1..4).contains(&before), "{before}");
    s.tell("Alba", "cancel");
    s.run(12, 0.5);
    assert!(s.told("Alba").contains(&"Stopping your buffs.".to_owned()));
    assert!(
        s.casts_on(ALBA) <= before + 1,
        "at most the cast already on its way"
    );
    assert!(!s.told("Alba").iter().any(|t| t.starts_with("Done")));
    assert_eq!(s.casts_on(KAELIS), 3, "the next player is served");
    assert_eq!(s.casts_on(BORIN), 0);
    s.tell("Kaelis", "cancel");
    s.run(6, 0.5);
    assert_eq!(
        s.told("Kaelis").last().map(String::as_str),
        Some("You are not in the line.")
    );
}

#[test]
fn a_player_logging_off_mid_turn_ends_their_turn_and_the_next_is_served() {
    let mut s = bot();
    s.tell("Alba", "buffs");
    s.tell("Kaelis", "mage");
    s.run(4, 0.5);
    assert!(s.casts_on(ALBA) >= 1);
    let cast = s.casts_on(ALBA);
    s.people.players.retain(|p| p.id != ALBA);
    s.run(10, 0.5);
    assert!(
        s.casts_on(ALBA) <= cast + 1,
        "no cast at a player out of sight but the one already on its way"
    );
    assert_eq!(
        s.casts_on(KAELIS),
        0,
        "out of sight for under ten seconds: still Alba's turn"
    );
    s.run(30, 0.5);
    assert_eq!(s.casts_on(KAELIS), 3);
    assert!(!s.told("Alba").iter().any(|t| t.starts_with("Done")));
    assert!(s.sample.engine.log().lines().any(|l| l
        .text
        .contains("Alba went out of sight, so their turn ended.")));
}

#[test]
fn a_player_out_of_range_is_asked_to_come_closer_and_left_if_they_do_not() {
    let mut s = bot();
    s.people.players[0] = person("Alba", ALBA, 40.0);
    s.tell("Alba", "melee");
    s.tell("Kaelis", "melee");
    s.run(4, 0.5);
    assert_eq!(
        s.told("Alba")[1],
        "Please come within 20 metres of me. I will wait 60 seconds."
    );
    assert_eq!(s.casts_on(ALBA), 0);
    s.run(130, 0.5);
    assert_eq!(
        s.told("Alba").last().map(String::as_str),
        Some("You did not come near enough. Tell me again when you are close.")
    );
    assert_eq!(s.casts_on(KAELIS), 3);
    // One who comes closer in time is buffed.
    let mut s = bot();
    s.people.players[0] = person("Alba", ALBA, 40.0);
    s.tell("Alba", "melee");
    s.run(10, 0.5);
    s.people.players[0] = person("Alba", ALBA, 5.0);
    s.run(10, 0.5);
    assert_eq!(s.casts_on(ALBA), 3);
}

#[test]
fn a_fizzle_is_cast_again_and_a_spell_that_keeps_failing_is_named_in_done() {
    let mut s = bot();
    s.refuse = vec![(ENDURANCE, "the spell fizzled (0x0402)".into())];
    s.tell("Alba", "melee");
    s.run(20, 0.5);
    let on = spells_on(&s, ALBA);
    assert_eq!(
        on.iter().filter(|x| **x == ENDURANCE).count(),
        3,
        "three tries"
    );
    assert_eq!(
        s.told("Alba").last().map(String::as_str),
        Some("Done: 2 of 3 buffs. Not cast: Endurance Other VII.")
    );
    assert_eq!(s.desk().buffs_failed, 1);
    // A refusal casting again can't mend is left at once.
    let mut s = bot();
    s.refuse = vec![(ARMOR, "not on that target (0x03FF)".into())];
    s.tell("Alba", "melee");
    s.run(20, 0.5);
    assert_eq!(
        spells_on(&s, ALBA).iter().filter(|x| **x == ARMOR).count(),
        1
    );
}

// Components
// -------------------------------------------------------------------------------------------------

#[test]
fn burn_odds_come_from_the_spell_the_component_and_the_skill() {
    let s = bot();
    let c = &s.sample.character;
    let cat = &c.book.catalogue;
    let vii = &cat.spells[&STRENGTH];
    // Level VII: loss 0.15, at skill 400 over power 300 three quarters of it.
    let taper = components::burn_chance(c, vii, RED_TAPER);
    let platinum = components::burn_chance(c, vii, 7);
    assert!((taper - 0.15 * 0.75).abs() < 1e-9, "{taper}");
    assert!((platinum - 0.15 * 0.03 * 0.75).abs() < 1e-9, "{platinum}");
    // A skill no higher than the power burns at the full loss.
    let mut low = c.clone();
    low.skills
        .get_mut(&crate::sample::CREATURE)
        .unwrap()
        .current = 300;
    assert!((components::burn_chance(&low, vii, RED_TAPER) - 0.15).abs() < 1e-9);
    // A component the table doesn't name burns at the spell's full loss.
    assert!((components::burn_chance(c, vii, 999) - 0.15 * 0.75).abs() < 1e-9);
}

#[test]
fn a_round_sums_its_casts_and_rounds_and_wanted_counts_follow() {
    let s = bot();
    let burns = profile_burns(&s.sample.character, &settings());
    let buffs = &burns["buffs"];
    // Four level VII casts: each takes a Platinum Scarab, a Hyssop and a Red Taper.
    let t = buffs[&RED_TAPER];
    assert!((t.mean - 4.0 * 0.1125).abs() < 1e-9);
    assert_eq!(t.most, 1);
    let p = buffs[&7];
    assert!((p.mean - 4.0 * 0.003_375).abs() < 1e-9);
    // Rounds: the mean, and the cautious count for whole rounds.
    assert_eq!(components::rounds_left(45, &t).map(f64::floor), Some(100.0));
    assert_eq!(components::safe_rounds(3, &t), 0);
    assert_eq!(components::safe_rounds(4, &t), 1);
    let safe = components::safe_rounds(45, &t);
    assert!(safe > 60 && safe < 100, "{safe}");
    let wanted = components::wanted_for(20, buffs);
    assert!(
        wanted[&RED_TAPER] >= 9 && wanted[&RED_TAPER].is_multiple_of(5),
        "{wanted:?}"
    );
    assert!(wanted[&7] >= 1 && wanted[&7] <= 5, "{wanted:?}");
    // Counting whole formulas would say 45 tapers last 11 rounds: ten times too few.
    assert!(components::rounds_left(45, &t).unwrap() > 9.0 * 11.0);
}

#[test]
fn requests_are_refused_before_components_run_out() {
    let mut s = bot();
    // Four tapers cover one player of Buffs with room to spare, not two.
    s.sample.character.components.insert(RED_TAPER, 4);
    s.tell("Alba", "buffs");
    s.tell("Kaelis", "buffs");
    s.run(4, 0.5);
    assert!(s.told("Alba")[0].starts_with("You are 1st in line"));
    assert_eq!(
        s.told("Kaelis"),
        ["I am running low on Red Tapers and can't take more requests until I restock."]
    );
    // Out of tapers but for the last cast's: it takes nothing more.
    let mut s = bot();
    // Two tapers can't cover even one player of the cheapest profile with room to spare.
    s.sample.character.components.insert(RED_TAPER, 2);
    s.after(0.5);
    let d = s.desk();
    assert!(!d.taking);
    assert_eq!(
        d.headline,
        "Not taking requests: too few Red Tapers for another player."
    );
    s.tell("Alba", "melee");
    s.run(3, 0.5);
    assert_eq!(
        s.told("Alba"),
        ["I am running low on Red Tapers and can't take more requests until I restock."]
    );
    assert!(s.casts().is_empty());
}

#[test]
fn the_page_says_how_many_players_each_component_lasts_and_warns_first() {
    let mut s = bot();
    s.sample.character.components.insert(RED_TAPER, 40);
    s.after(0.5);
    let rows = s.desk().components;
    // The worst profile burns 4 x 0.1125 tapers a player: 40 last about 88.
    let taper = rows.iter().find(|r| r.name == "Red Taper").unwrap();
    assert_eq!(taper.carried, 40);
    assert_eq!(taper.lasts, "enough for about 88 players");
    assert!(!taper.low);
    s.sample.character.components.insert(RED_TAPER, 2);
    s.after(0.5);
    let rows = s.desk().components;
    assert_eq!(rows[0].name, "Red Taper", "the one running out comes first");
    assert!(rows[0].low);
    assert_eq!(rows[0].lasts, "enough for about 4 players");
    let card = s.desk().card;
    assert!(card.contains(&(
        "Components".to_owned(),
        "2 Red Tapers, enough for about 4 players".to_owned()
    )));
}

#[test]
fn the_owners_report_counts_players_buffs_and_components_used() {
    let mut s = bot();
    s.tell("Alba", "buffs");
    s.tell("Kaelis", "mage");
    // The server burns a taper on every other cast.
    for i in 0..40 {
        s.after(0.5);
        s.serve();
        if i % 2 == 1 {
            let t = s.sample.character.components.get_mut(&RED_TAPER).unwrap();
            *t -= 1;
        }
    }
    s.after(0.5);
    let d = s.desk();
    assert_eq!(d.served, 2);
    assert_eq!(d.buffs_cast, 7);
    assert_eq!(d.used, [("Red Taper".to_owned(), 20)]);
    assert_eq!(
        d.report_lines(),
        [
            "Served 2 players with 7 buffs since it was turned on.",
            "Used 20 Red Tapers."
        ]
    );
}

// Restock
// -------------------------------------------------------------------------------------------------

#[test]
fn a_restock_trip_walks_to_the_vendor_buys_for_twenty_players_and_comes_back() {
    let mut s = bot_with(|st| st.vendor = Some("Archmage Cindrue".into()));
    s.with_vendor("Archmage Cindrue");
    s.sample.character.components.insert(RED_TAPER, 2);
    s.after(0.5);
    assert!(!s.desk().taking);
    s.settle(20.0);
    let cmds: Vec<Command> = s
        .sample
        .world
        .sent
        .iter()
        .filter_map(|(_, a)| match &a.body {
            Body::Command(c) => Some(c.clone()),
            Body::Line(_) => None,
        })
        .collect();
    let buy = cmds
        .iter()
        .find_map(|c| match c {
            Command::Buy(rows) => Some(rows.clone()),
            _ => None,
        })
        .expect("it bought");
    let wanted = components::wanted_for(
        20,
        &profile_burns(&s.sample.character, &settings())["buffs"],
    );
    let taper_row = buy.iter().find(|(w, _)| *w == 0x7000_003F).unwrap();
    assert_eq!(
        taper_row.1,
        wanted[&RED_TAPER] - 2,
        "up to twenty players' worth"
    );
    assert!(matches!(
        cmds[0],
        Command::WalkTo {
            object: crate::sample_loot::VENDOR,
            ..
        }
    ));
    assert!(cmds.iter().any(|c| matches!(c, Command::CloseShop)));
    assert!(
        cmds.iter().any(|c| matches!(c, Command::WalkBack(_))),
        "{cmds:?}"
    );
    let d = s.desk();
    assert!(d.taking, "{}", d.headline);
    assert!(
        d.restock.contains("At Archmage Cindrue: Bought"),
        "{}",
        d.restock
    );
    assert_eq!(
        s.sample.world.obs.position.map(|p| p.x),
        Some(96.0),
        "back at its post"
    );
    // The restock's own walks and buying are gated as a vendor trip and in their domains.
    for (_, a) in &s.sample.world.sent {
        if let Body::Command(Command::Buy(_)) = a.body {
            assert_eq!(a.domain, Some(AutoDomain::Vendor));
        }
    }
}

#[test]
fn requests_during_a_restock_wait_in_line_and_are_told_so() {
    let mut s = bot_with(|st| {
        st.vendor = Some("Archmage Cindrue".into());
        st.low_players = 20;
    });
    s.with_vendor("Archmage Cindrue");
    // Under twenty players' worth, so it restocks with the line empty; enough for another player.
    s.sample.character.components.insert(RED_TAPER, 5);
    s.after(0.5);
    s.after(0.5);
    assert!(
        s.desk().headline.starts_with("Buying components"),
        "{}",
        s.desk().headline
    );
    s.tell("Alba", "melee");
    s.run(3, 0.5);
    assert_eq!(
        s.told("Alba"),
        ["I am buying components and will be back shortly. You are 1st in line for Melee."]
    );
    s.settle(30.0);
    assert_eq!(s.casts_on(ALBA), 3, "served once back");
}

#[test]
fn a_restock_is_refused_when_the_server_refuses_vendor_trips() {
    let mut s = bot_with(|st| st.vendor = Some("Archmage Cindrue".into()));
    set_policy(
        &mut s,
        policy(
            &[
                (BotFeature::BuffBot, BotRule::Allow),
                (BotFeature::VendorTrip, BotRule::Deny),
            ],
            &[],
        ),
    );
    s.with_vendor("Archmage Cindrue");
    s.sample.character.components.insert(RED_TAPER, 2);
    s.settle(20.0);
    assert!(!s
        .sample
        .world
        .sent
        .iter()
        .any(|(_, a)| a.kind == ActionKind::Move || a.kind == ActionKind::Vendor));
    assert!(s
        .sample
        .engine
        .log()
        .lines()
        .any(|l| l.text.contains("was refused") && l.text.contains("restock")));
    assert!(
        s.sample.engine.is_on(BotFeature::BuffBot),
        "Buff Others itself goes on"
    );
}

#[test]
fn with_no_vendor_set_it_stops_taking_requests_and_never_walks_off() {
    let mut s = bot();
    s.sample.character.components.insert(RED_TAPER, 2);
    s.settle(10.0);
    assert!(!s.desk().taking);
    assert_eq!(s.desk().restock, "Restocking is off: no vendor is set.");
    assert!(!s
        .sample
        .world
        .sent
        .iter()
        .any(|(_, a)| a.kind == ActionKind::Move));
}

// The post
// -------------------------------------------------------------------------------------------------

#[test]
fn it_walks_back_to_its_post_after_a_cast_moved_it_before_the_next_player() {
    let mut s = bot();
    s.tell("Alba", "melee");
    s.tell("Kaelis", "melee");
    s.run(3, 0.5);
    // A cast took the character 12 metres toward Alba.
    s.sample.world.obs.position = Some(Place {
        cell: CELL,
        x: 108.0,
        y: 96.0,
        z: 0.0,
    });
    s.run(30, 0.5);
    let sent: Vec<String> = whats(&s);
    let back = sent
        .iter()
        .position(|w| w == "walking back to its post")
        .expect("it walked back");
    let kaelis = sent
        .iter()
        .position(|w| w.contains("on Kaelis"))
        .expect("Kaelis was served");
    assert!(
        back < kaelis,
        "back to its post before the next player: {sent:?}"
    );
    let alba_last = sent.iter().rposition(|w| w.contains("on Alba")).unwrap();
    assert!(alba_last < back, "Alba's turn finished first");
}

#[test]
fn after_a_death_it_walks_back_and_the_player_it_was_buffing_is_next() {
    let mut s = bot();
    s.tell("Alba", "buffs");
    s.run(3, 0.5);
    let cast = s.casts_on(ALBA);
    s.sample.world.obs.deaths = 1;
    s.sample.world.obs.position = Some(Place {
        cell: CELL,
        x: 96.0,
        y: 150.0,
        z: 0.0,
    });
    // Nothing goes on until 5 seconds after the character is back.
    s.run(4, 0.5);
    assert!(!s.told("Alba").iter().any(|t| t.contains("killed")));
    s.run(12, 0.5);
    assert!(s.told("Alba").contains(
        &"I was killed. I will be back at my post shortly, and you are next.".to_owned()
    ));
    assert!(
        whats(&s).iter().any(|w| w == "walking back to its post"),
        "{:?}",
        whats(&s)
    );
    s.run(20, 0.5);
    assert!(s.casts_on(ALBA) >= cast + 4, "a fresh round once back");
    assert!(s
        .told("Alba")
        .last()
        .is_some_and(|t| t == "Done: 4 buffs cast on you."));
}

#[test]
fn after_a_relog_the_post_kept_is_walked_back_to() {
    let first = bot();
    let post = first.desk().post_place.expect("a post");
    // A new login, the character somewhere else; the client gives back the post it kept.
    let mut s = bot();
    s.sample.world.obs.position = Some(Place {
        cell: CELL,
        x: 60.0,
        y: 60.0,
        z: 0.0,
    });
    s.sample
        .engine
        .set_option(BotFeature::BuffBot, "post", &post)
        .unwrap();
    s.run(4, 0.5);
    let walk = s
        .sample
        .world
        .sent
        .iter()
        .find_map(|(_, a)| match &a.body {
            Body::Command(Command::MoveTo { place, .. }) => Some(*place),
            _ => None,
        })
        .expect("a walk back");
    assert_eq!((walk.x, walk.y), (96.0, 96.0));
    assert_eq!(Post::read(&post).map(|p| p.place.cell), Some(CELL));
}

#[test]
fn a_post_too_far_to_walk_takes_requests_where_it_stands() {
    let mut s = bot();
    s.sample.world.obs.position = Some(Place {
        cell: 0x7D64_0001,
        x: 10.0,
        y: 10.0,
        z: 0.0,
    });
    s.after(0.5);
    assert!(
        s.desk().headline.contains("too far to walk back"),
        "{}",
        s.desk().headline
    );
    s.people.players[0].place = s.sample.world.obs.position;
    s.tell("Alba", "melee");
    s.run(10, 0.5);
    assert_eq!(s.casts_on(ALBA), 3);
    assert!(!s
        .sample
        .world
        .sent
        .iter()
        .any(|(_, a)| a.kind == ActionKind::Move));
}

#[test]
fn set_post_here_names_the_post_on_the_page() {
    let mut s = bot();
    s.sample
        .engine
        .set_option(BotFeature::BuffBot, "post", "here|the Holtburg Lifestone")
        .unwrap();
    s.after(0.5);
    assert_eq!(
        s.desk().headline,
        "Taking requests at the Holtburg Lifestone."
    );
    assert_eq!(s.desk().post.as_deref(), Some("at the Holtburg Lifestone"));
    // The row says only where the post is now.
    let notes = s
        .status()
        .feature(BotFeature::BuffBot)
        .map(|f| f.report.notes.clone())
        .unwrap_or_default();
    let posts: Vec<&String> = notes
        .iter()
        .filter(|n| n.starts_with("Its post is"))
        .collect();
    assert_eq!(posts, ["Its post is set at the Holtburg Lifestone."]);
}

// Chat limits, the gate, own upkeep, settings
// -------------------------------------------------------------------------------------------------

#[test]
fn chat_limits_hold_with_three_requesters_at_once() {
    let mut s = bot();
    // Each asks, then asks for the list and their place: about a dozen replies at once.
    for n in ["Alba", "Kaelis", "Borin"] {
        s.tell(n, "buffs");
        s.tell(n, "list");
        s.tell(n, "place");
    }
    let mut sent_at: Vec<Duration> = Vec::new();
    for _ in 0..400 {
        let before = s.tells().len();
        s.after(0.1);
        s.serve();
        for _ in before..s.tells().len() {
            sent_at.push(s.now());
        }
    }
    assert!(sent_at.len() >= 12, "{}", sent_at.len());
    for (i, t) in sent_at.iter().enumerate() {
        let in_window = sent_at[i..]
            .iter()
            .take_while(|u| u.saturating_sub(*t) < Duration::from_secs(3))
            .count();
        assert!(in_window <= 3, "at most three lines in any three seconds");
    }
    for (_, a) in &s.sample.world.sent {
        if let Body::Line(l) = &a.body {
            assert!(pyreal_plugin_api::pace::chat_line_fits(l), "{l}");
        }
    }
    assert_eq!(served_order(&s), [ALBA, KAELIS, BORIN]);
}

#[test]
fn the_gate_is_asked_on_switching_on_and_before_each_cast() {
    let mut s = bot();
    let _ = s
        .sample
        .engine
        .set_feature(&mut s.sample.world, BotFeature::BuffBot, false);
    set_policy(&mut s, policy(&[(BotFeature::BuffBot, BotRule::Deny)], &[]));
    assert!(s
        .sample
        .engine
        .set_feature(&mut s.sample.world, BotFeature::BuffBot, true)
        .is_err());
    // A world that allows the support domain only at the keyboard.
    set_policy(
        &mut s,
        policy(
            &[(BotFeature::BuffBot, BotRule::Allow)],
            &[(AutoDomain::Support, DomainRule::InteractiveOnly)],
        ),
    );
    assert!(s
        .sample
        .engine
        .set_feature(&mut s.sample.world, BotFeature::BuffBot, true)
        .is_ok());
    s.tell("Alba", "melee");
    s.run(12, 0.5);
    assert_eq!(
        s.casts_on(ALBA),
        3,
        "served while the player is at the keyboard"
    );
    // Away past the policy's minutes: nothing goes out, neither a tell nor a cast.
    s.after(11.0 * 60.0);
    let (tells, casts) = (s.tells().len(), s.casts().len());
    s.tell("Kaelis", "mage");
    s.run(12, 0.5);
    assert_eq!((s.tells().len(), s.casts().len()), (tells, casts));
    s.sample.engine.note_input(crate::InputKind::Other);
    s.tell("Kaelis", "mage");
    s.run(12, 0.5);
    assert_eq!(
        s.casts_on(KAELIS),
        3,
        "back at the keyboard, Kaelis is served"
    );
    // The rules change mid-turn: it stops at once.
    s.tell("Borin", "melee");
    s.run(3, 0.5);
    set_policy(&mut s, policy(&[(BotFeature::BuffBot, BotRule::Deny)], &[]));
    let borin = s.casts_on(BORIN);
    s.run(10, 0.5);
    assert!(!s.sample.engine.is_on(BotFeature::BuffBot));
    assert_eq!(s.casts_on(BORIN), borin);
}

/// Run `secs`, the server answering each action and each self buff landing on the character.
fn run_landing(s: &mut BuffOthersSample, secs: f64) {
    let mut t = 0.0;
    while t < secs {
        s.after(0.5);
        s.sample.serve();
        s.set();
        t += 0.5;
    }
}

/// The families of the sample's spells by id: Strength 1, Focus 11, Willpower 21, Creature
/// Enchantment Mastery 31, Armor 41, Blood Drinker 51, Impenetrability 61, each I to VII.
fn family_of(spell: u32) -> u32 {
    (spell - 1) / 10 * 10 + 1
}

#[test]
fn buff_others_keeps_up_only_its_casting_buffs_and_never_an_item_buff() {
    let mut s = bot_with(|st| st.own_buffs = true);
    run_landing(&mut s, 60.0);
    let own: Vec<(u32, Option<u32>)> = s
        .casts()
        .into_iter()
        .filter(|(_, t)| !matches!(t, Some(ALBA | KAELIS | BORIN)))
        .collect();
    assert!(
        own.iter().all(|(_, t)| t.is_none()),
        "nothing cast on its own items: {own:?}"
    );
    let families: std::collections::BTreeSet<u32> =
        own.iter().map(|(sp, _)| family_of(*sp)).collect();
    assert_eq!(
        families,
        [1 + 10, 1 + 20, 1 + 30].into_iter().collect(),
        "Focus, Willpower and Creature Enchantment Mastery only: {own:?}"
    );
    let c = &s.sample.character;
    let profiles = crate::buff_others::sample::profiles();
    assert_eq!(
        crate::buff_others::casting_families(c, &profiles),
        [
            "Focus Self",
            "Willpower Self",
            "Creature Enchantment Mastery Self"
        ]
    );
    // Off: none of its own.
    let mut s = bot_with(|st| st.own_buffs = false);
    run_landing(&mut s, 30.0);
    assert!(s.casts().iter().all(|(_, t)| t.is_some()));
}

#[test]
fn with_auto_buff_on_a_casting_buff_either_has_up_is_cast_by_neither() {
    let mut s = bot_with(|st| st.own_buffs = true);
    s.sample
        .engine
        .set_feature(&mut s.sample.world, BotFeature::SelfBuff, true)
        .expect("allowed");
    run_landing(&mut s, 90.0);
    for family in [11, 21, 31] {
        let n = s
            .casts()
            .iter()
            .filter(|(sp, t)| t.is_none() && family_of(*sp) == family)
            .count();
        assert_eq!(
            n,
            1,
            "family {family} cast once between the two: {:?}",
            s.casts()
        );
    }
}

#[test]
fn a_cast_short_of_mana_waits_for_mana_first() {
    let mut s = bot();
    s.sample.character.mana = (20, 500);
    s.tell("Alba", "melee");
    s.run(6, 0.5);
    assert_eq!(s.casts_on(ALBA), 0, "70 mana for a level VII is not there");
    assert!(s.desk().headline.starts_with("Buffing Alba"));
    s.sample.character.mana = (500, 500);
    s.run(10, 0.5);
    assert_eq!(s.casts_on(ALBA), 3);
}

#[test]
fn settings_from_the_window_change_the_fair_turn_rules() {
    let mut s = bot();
    let e = &mut s.sample.engine;
    e.set_option(BotFeature::BuffBot, "cooldown_minutes", "5")
        .unwrap();
    e.set_option(BotFeature::BuffBot, "line_max", "3").unwrap();
    e.set_option(BotFeature::BuffBot, "friends_first", "yes")
        .unwrap();
    e.set_option(BotFeature::BuffBot, "pk", "non-pk").unwrap();
    assert!(e
        .set_option(BotFeature::BuffBot, "line_max", "lots")
        .is_err());
    assert!(e.set_option(BotFeature::BuffBot, "colour", "red").is_err());
    s.after(0.5);
    let d = s.desk();
    assert_eq!(
        (d.cooldown_minutes, d.line_max, d.friends_first),
        (5, 3, true)
    );
    let row = s.status().feature(BotFeature::BuffBot).cloned().unwrap();
    assert_eq!(
        row.report.settings.as_deref(),
        Some("Profiles Buffs, Melee and Mage. One request per player every 5 minutes, at most 3 in line.")
    );
}

#[test]
fn the_low_power_card_says_who_is_in_line_and_how_long_the_components_last() {
    let mut s = bot();
    s.tell("Alba", "buffs");
    s.tell("Kaelis", "mage");
    s.tell("Borin", "melee");
    s.run(2, 0.5);
    let card = s.desk().card;
    assert_eq!(
        card[0],
        ("In line".to_owned(), "Alba, Kaelis, then Borin".to_owned())
    );
    assert_eq!(card[1].0, "Components");
    assert!(card[1].1.starts_with("Enough for "), "{}", card[1].1);
    assert_eq!(
        card.len(),
        2,
        "the card has the feature's line and the last tell itself"
    );
    assert_eq!(
        s.desk().last_tell,
        Some(("Borin".to_owned(), "just now".to_owned()))
    );
}

#[test]
fn stop_all_puts_the_player_being_served_back_at_the_front() {
    let mut s = bot();
    s.tell("Alba", "buffs");
    s.tell("Kaelis", "mage");
    s.run(3, 0.5);
    s.sample.engine.stop_all(&mut s.sample.world);
    let _ = s
        .sample
        .engine
        .set_feature(&mut s.sample.world, BotFeature::BuffBot, true);
    s.run(30, 0.5);
    assert_eq!(served_order(&s), [ALBA, KAELIS]);
    assert!(s.casts_on(ALBA) >= 4);
}

#[test]
fn tells_in_two_ticks_at_one_time_are_both_heard() {
    let mut s = bot();
    s.tell("Alba", "buffs");
    s.after(0.0);
    s.tell("Kaelis", "mage");
    s.after(0.0);
    s.tell("Borin", "melee");
    s.after(0.0);
    s.run(8, 1.1);
    for n in ["Alba", "Kaelis", "Borin"] {
        assert!(!s.told(n).is_empty(), "{n} had an answer");
    }
}

#[test]
fn a_reply_the_clients_chat_limit_holds_goes_again_and_is_never_lost() {
    let mut s = bot();
    s.tell("Alba", "help");
    s.after(0.5);
    let id = s.sample.world.outstanding()[0];
    s.sample
        .world
        .answer(id, Err(crate::buff_others::CHAT_LIMIT.to_owned()));
    s.run(4, 1.1);
    let help: Vec<_> = s
        .tells()
        .into_iter()
        .filter(|(to, t)| to == "Alba" && t.starts_with("Tell me buffs"))
        .collect();
    assert_eq!(help.len(), 2, "sent, held by the limit, sent again");
}

#[test]
fn a_requester_whose_own_client_says_their_buffs_gets_only_the_ones_missing_or_ending() {
    use crate::follow::MateBuff;
    let mut s = bot();
    // Alba, one of the player's own characters: her Pyreal says Strength Other VII is on from her
    // ring for good, and Endurance Other VII for a minute more.
    s.people.players[0].buffs = Some(vec![
        MateBuff {
            category: 1,
            difficulty: 300,
            left: None,
        },
        MateBuff {
            category: 2,
            difficulty: 300,
            left: Some(Duration::from_secs(60)),
        },
    ]);
    s.tell("Alba", "buffs");
    s.run(14, 0.5);
    assert_eq!(spells_on(&s, ALBA), [ENDURANCE, COORDINATION, QUICKNESS]);
    assert!(
        s.told("Alba")
            .contains(&"Done: 3 buffs cast on you. You already had Strength Other VII.".to_owned()),
        "{:?}",
        s.told("Alba")
    );
}

#[test]
fn a_requester_who_has_every_buff_already_is_told_so_and_nothing_is_cast() {
    use crate::follow::MateBuff;
    let mut s = bot();
    s.people.players[1].buffs = Some(
        [(9, 300), (11, 300), (115, 400)]
            .iter()
            .map(|(category, difficulty)| MateBuff {
                category: *category,
                difficulty: *difficulty,
                left: Some(Duration::from_secs(1700)),
            })
            .collect(),
    );
    s.tell("Kaelis", "mage");
    s.run(8, 0.5);
    assert_eq!(s.casts_on(KAELIS), 0);
    assert_eq!(
        s.told("Kaelis").last().map(String::as_str),
        Some("You already have every Mage buff I cast, so there is nothing to add.")
    );
    // A player whose buffs the client can't see gets the whole profile.
    s.tell("Borin", "mage");
    s.run(10, 0.5);
    assert_eq!(s.casts_on(BORIN), 3);
}

#[test]
fn its_own_healing_buffing_and_restocking_speak_as_buff_others_never_naming_the_features() {
    use crate::activity::After;
    use crate::buff_others::{own_after, own_notes};
    assert_eq!(
        own_notes(
            vec![
                "Auto-Heal waits for mana to cast.".into(),
                "Other line.".into()
            ],
            "Auto-Heal",
            "Its own healing"
        ),
        ["Its own healing waits for mana to cast.", "Other line."]
    );
    assert_eq!(
        own_after(After::Done("12 buffs were cast".into()), "Its own buffing"),
        After::Done("Its own buffing: 12 buffs were cast".into())
    );
    assert_eq!(own_after(After::More, "Its own buffing"), After::More);
}

/// The adverts said in local chat so far.
fn adverts(s: &BuffOthersSample) -> Vec<String> {
    s.sample
        .world
        .sent
        .iter()
        .filter_map(|(_, a)| match &a.body {
            Body::Line(l) if l.starts_with("/s ") => Some(l.clone()),
            _ => None,
        })
        .collect()
}

/// Advertising on beside Buff Others, every `minutes`.
fn advertising(minutes: u32) -> BuffOthersSample {
    let mut s = bot_with(|st| st.advertise_minutes = minutes);
    s.sample
        .engine
        .set_feature(&mut s.sample.world, BotFeature::BuffBotAdvertise, true)
        .expect("allowed");
    s
}

#[test]
fn buff_others_advertises_at_its_interval_with_the_words_players_tell() {
    let mut s = advertising(5);
    s.run(598, 0.5);
    assert!(adverts(&s).is_empty(), "not before 5 minutes");
    s.run(4, 0.5);
    assert_eq!(adverts(&s).len(), 1, "one at 5 minutes");
    assert_eq!(
        adverts(&s)[0],
        "/s I cast buffs on anyone who asks. Send me a tell saying buffs, melee or mage to join the line."
    );
    s.run(596, 0.5);
    assert_eq!(adverts(&s).len(), 1, "not yet the next");
    s.run(4, 0.5);
    assert_eq!(adverts(&s).len(), 2, "the next at 10 minutes");
    // Never under five minutes, whatever is set.
    let mut s = bot();
    s.sample
        .engine
        .set_feature(&mut s.sample.world, BotFeature::BuffBotAdvertise, true)
        .expect("allowed");
    s.sample
        .engine
        .set_option(BotFeature::BuffBot, "advertise_minutes", "1")
        .expect("taken");
    s.run(1190, 0.5);
    assert_eq!(adverts(&s).len(), 1, "never under five minutes");
}

#[test]
fn the_worlds_limit_and_the_owners_own_words_go_into_the_advert() {
    let mut s = advertising(5);
    s.sample.world.policy.bots.advertise_minutes = 12;
    s.sample
        .engine
        .set_option(
            BotFeature::BuffBot,
            "advert",
            "Buffs by the Holtburg lifestone, tell me buffs.",
        )
        .expect("taken");
    s.run(1420, 0.5);
    assert!(adverts(&s).is_empty(), "not at the owner's 5 minutes");
    s.run(30, 0.5);
    assert_eq!(
        adverts(&s),
        ["/s Buffs by the Holtburg lifestone, tell me buffs."],
        "the world's 12 minutes, not the owner's 5"
    );
    assert!(s
        .sample
        .engine
        .set_option(BotFeature::BuffBot, "advert", &"x".repeat(301))
        .is_err());
}

#[test]
fn no_advert_in_a_fight_away_from_the_post_while_paused_or_with_buff_others_off() {
    // A fight when it is due: the advert waits for the end of it.
    let mut s = advertising(5);
    s.sample.character.fighting = true;
    s.run(700, 0.5);
    assert!(adverts(&s).is_empty(), "{:?}", adverts(&s));
    s.sample.character.fighting = false;
    s.run(4, 0.5);
    assert_eq!(adverts(&s).len(), 1);
    // Away from its post, too far to walk back.
    let mut s = bot_with(|st| {
        st.advertise_minutes = 5;
        st.walk_reach = 50.0;
    });
    s.sample
        .engine
        .set_feature(&mut s.sample.world, BotFeature::BuffBotAdvertise, true)
        .expect("allowed");
    s.sample.world.obs.position = Some(Place {
        cell: CELL,
        x: 96.0,
        y: 196.0,
        z: 0.0,
    });
    s.run(700, 0.5);
    assert!(adverts(&s).is_empty(), "away from its post");
    // Paused.
    let mut s = advertising(5);
    s.sample.engine.pause(&mut s.sample.world);
    s.run(700, 0.5);
    assert!(adverts(&s).is_empty(), "paused");
    // Buff Others off: nothing, however long.
    let mut s = advertising(5);
    s.sample
        .engine
        .set_feature(&mut s.sample.world, BotFeature::BuffBot, false)
        .expect("off");
    s.run(1400, 0.5);
    assert!(adverts(&s).is_empty());
}

/// A world's Other spells: the sample's, and these `families` besides, each seven levels.
fn world_of(families: &[&str]) -> crate::Catalogue {
    use crate::{Aim, School};
    let base = crate::buff_others::sample::other_catalogue();
    let mut spells: Vec<crate::Spell> = base.spells.values().cloned().collect();
    for (i, name) in families.iter().enumerate() {
        let n = u32::try_from(i).unwrap_or(0);
        let school = if name.contains("Protection") || name.contains("Regener") {
            School::Life
        } else {
            School::Creature
        };
        crate::sample::family(
            &mut spells,
            1001 + n * 10,
            name,
            500 + n,
            school,
            Aim::Other,
            1800,
        );
    }
    crate::Catalogue::new(spells, base.components.clone()).with_burn(base.burn.clone())
}

const PROTECTIONS: [&str; 7] = [
    "Blade Protection Other",
    "Piercing Protection Other",
    "Bludgeoning Protection Other",
    "Fire Protection Other",
    "Cold Protection Other",
    "Acid Protection Other",
    "Lightning Protection Other",
];

/// A bot on the default profiles in a world with the sample's spells, the protections and
/// `masteries`, its character knowing them all.
fn default_bot(masteries: &[&str]) -> BuffOthersSample {
    let mut families: Vec<&str> = PROTECTIONS.to_vec();
    families.extend_from_slice(masteries);
    let cat = world_of(&families);
    let st = BuffOthersSettings {
        own_buffs: false,
        ..BuffOthersSettings::default()
    };
    BuffOthersSample::new_with(st, move |c| {
        *c = crate::sample::caster(cat, 400);
        c.name = "Aldric".into();
        c.id = crate::sample::ME;
    })
}

/// The spell names cast on `target`, in order.
fn cast_names(s: &BuffOthersSample, target: u32) -> Vec<String> {
    s.casts()
        .into_iter()
        .filter(|(_, t)| *t == Some(target))
        .filter_map(|(sp, _)| {
            s.sample
                .character
                .book
                .catalogue
                .spells
                .get(&sp)
                .map(|x| crate::character::base_name(&x.name).to_owned())
        })
        .collect()
}

#[test]
fn the_default_words_follow_the_worlds_own_masteries() {
    use crate::buff_others::{default_profiles, offers};
    let st = BuffOthersSettings::default();
    let end = world_of(&[
        "Heavy Weapon Mastery Other",
        "Light Weapon Mastery Other",
        "Missile Weapon Mastery Other",
        "War Magic Mastery Other",
        "Void Magic Mastery Other",
    ]);
    let (o, which) = offers(&st, Some(&end));
    let keys: Vec<&str> = o.iter().map(|x| x.key.as_str()).collect();
    for k in [
        "buffs",
        "heavy",
        "light",
        "war",
        "void",
        "melee heavy",
        "missile",
        "mage war",
    ] {
        assert!(keys.contains(&k), "{k} in {keys:?}");
    }
    for k in ["sword", "bow", "protections", "missile bow"] {
        assert!(!keys.contains(&k), "{k} not in {keys:?}");
    }
    assert_eq!(
        which,
        [
            (
                "melee".to_owned(),
                vec!["heavy".to_owned(), "light".to_owned()]
            ),
            ("mage".to_owned(), vec!["war".to_owned(), "void".to_owned()])
        ],
        "missile has one weapon here: no second word"
    );
    let missile = o.iter().find(|x| x.key == "missile").expect("missile");
    assert!(
        missile.main
            && missile
                .families
                .contains(&"Missile Weapon Mastery Other".to_owned())
    );
    // A 2005 world: its own weapons.
    let old = world_of(&[
        "Sword Mastery Other",
        "Axe Mastery Other",
        "Bow Mastery Other",
        "Crossbow Mastery Other",
    ]);
    let (o, which) = offers(&st, Some(&old));
    let keys: Vec<&str> = o.iter().map(|x| x.key.as_str()).collect();
    assert!(
        keys.contains(&"melee sword") && keys.contains(&"missile bow"),
        "{keys:?}"
    );
    assert!(!keys.contains(&"heavy") && !keys.contains(&"melee"));
    assert_eq!(
        which,
        [
            (
                "melee".to_owned(),
                vec!["sword".to_owned(), "axe".to_owned()]
            ),
            (
                "missile".to_owned(),
                vec!["bow".to_owned(), "crossbow".to_owned()]
            )
        ],
        "no school here: no mage"
    );
    // Before the world is known, every word, each bundle asking which.
    let (o, which) = offers(&st, None);
    assert_eq!(
        o.len(),
        default_profiles().len() + 20,
        "the words and each bundle with each pick"
    );
    assert_eq!(which.len(), 3);
}

#[test]
fn a_bundle_and_its_words_read_in_any_order_and_two_handed_is_one_word() {
    let keys: Vec<String> = ["buffs", "melee sword", "melee two-handed", "two-handed"]
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
    let bundles = vec!["melee".to_owned()];
    assert_eq!(
        read("melee sword pls", &keys, &bundles),
        Asked::Combo("melee".into(), vec!["sword".into()])
    );
    assert_eq!(
        read("Sword melee", &keys, &bundles),
        Asked::Combo("melee".into(), vec!["sword".into()])
    );
    assert_eq!(
        read("melee two-handed", &keys, &bundles),
        Asked::Combo("melee".into(), vec!["two-handed".into()])
    );
    assert_eq!(
        read("two-handed", &keys, &bundles),
        Asked::Profile("two-handed".into())
    );
    assert_eq!(
        read("melee please", &keys, &bundles),
        Asked::Which("melee".into())
    );
    assert_eq!(
        read("shield melee heavy", &keys, &bundles),
        Asked::Combo("melee".into(), vec!["shield".into(), "heavy".into()])
    );
}

#[test]
fn a_player_asking_protections_gets_the_seven_protections() {
    let mut s = default_bot(&["Sword Mastery Other"]);
    s.tell("Alba", "protections");
    s.run(60, 0.5);
    let names = cast_names(&s, ALBA);
    let want: Vec<String> = PROTECTIONS.iter().map(|p| (*p).to_owned()).collect();
    assert_eq!(names, want);
}

#[test]
fn melee_with_a_weapon_casts_buffs_protections_and_that_mastery() {
    let mut s = default_bot(&["Sword Mastery Other", "Axe Mastery Other"]);
    s.tell("Alba", "melee sword");
    s.run(120, 0.5);
    let names = cast_names(&s, ALBA);
    assert!(
        names.contains(&"Sword Mastery Other".to_owned()),
        "{names:?}"
    );
    assert!(!names.contains(&"Axe Mastery Other".to_owned()));
    for p in PROTECTIONS {
        assert!(names.contains(&p.to_owned()), "{p} in {names:?}");
    }
    assert!(names.contains(&"Strength Other".to_owned()));
    assert!(s
        .told("Alba")
        .first()
        .is_some_and(|t| t.contains("melee sword")));
}

#[test]
fn melee_with_no_weapon_is_asked_which_in_one_tell() {
    let mut s = default_bot(&["Sword Mastery Other", "Axe Mastery Other"]);
    s.tell("Alba", "melee");
    s.run(10, 0.5);
    assert_eq!(
        s.told("Alba"),
        ["Which weapon? Tell me melee and one of sword or axe, such as melee sword."]
    );
    assert!(s.casts().is_empty());
    // The help and the advert name only what this world offers.
    s.tell("Kaelis", "help");
    s.run(4, 0.5);
    let help = s.told("Kaelis").join(" ");
    assert!(
        help.contains("Tell me buffs, protections, weapon or melee to join"),
        "{help}"
    );
    assert!(help.contains("sword or axe"), "{help}");
    assert!(!help.contains("heavy") && !help.contains("void"), "{help}");
}

#[test]
fn a_bundle_takes_more_masteries_after_its_weapon_and_says_what_is_available_otherwise() {
    let mut s = default_bot(&[
        "Heavy Weapon Mastery Other",
        "Light Weapon Mastery Other",
        "Shield Mastery Other",
        "Dual Wield Mastery Other",
    ]);
    s.tell("Alba", "shield melee heavy");
    s.run(150, 0.5);
    let names = cast_names(&s, ALBA);
    for m in [
        "Heavy Weapon Mastery Other",
        "Shield Mastery Other",
        "Strength Other",
    ] {
        assert!(names.contains(&m.to_owned()), "{m} in {names:?}");
    }
    assert!(!names.contains(&"Dual Wield Mastery Other".to_owned()));
    assert!(!names.contains(&"Light Weapon Mastery Other".to_owned()));
    for p in PROTECTIONS {
        assert!(names.contains(&p.to_owned()), "{p} in {names:?}");
    }
    assert!(
        s.told("Alba")
            .first()
            .is_some_and(|t| t.contains("melee heavy shield")),
        "{:?}",
        s.told("Alba")
    );
    // A mastery this world lacks, or a word that is none: one tell naming what is here.
    s.tell("Kaelis", "melee heavy recklessness");
    s.run(4, 0.5);
    assert_eq!(
        s.told("Kaelis"),
        ["I can't add that here. Tell me melee with your weapon, one of heavy or light, and any of weapon, shield or dual-wield."]
    );
    // Masteries alone, and the help naming them.
    s.tell("Borin", "help");
    s.run(4, 0.5);
    let help = s.told("Borin").join(" ");
    assert!(
        help.contains("heavy, light, shield or dual-wield"),
        "{help}"
    );
}

#[test]
fn the_extra_masteries_are_offered_where_the_world_has_them() {
    use crate::buff_others::offers;
    let st = BuffOthersSettings::default();
    let end = world_of(&[
        "Heavy Weapon Mastery Other",
        "Shield Mastery Other",
        "Mana Conversion Mastery Other",
    ]);
    let (o, _) = offers(&st, Some(&end));
    let keys: Vec<&str> = o.iter().map(|x| x.key.as_str()).collect();
    assert!(
        keys.contains(&"shield") && keys.contains(&"mana-conversion"),
        "{keys:?}"
    );
    assert!(!keys.contains(&"summoning") && !keys.contains(&"dual-wield"));
    assert!(
        o.iter().filter(|x| x.key == "shield").all(|x| !x.main),
        "a mastery, not a main word"
    );
}

#[test]
fn the_page_lists_a_bundle_that_needs_a_mastery_as_melee_plus_mastery_and_the_advert_settings() {
    let mut s = default_bot(&["Sword Mastery Other", "Axe Mastery Other"]);
    s.run(2, 0.5);
    let d = s.desk();
    let names: Vec<&str> = d.profiles.iter().map(|(n, _)| n.as_str()).collect();
    assert!(names.contains(&"melee + mastery"), "{names:?}");
    assert!(
        !names.iter().any(|n| n.starts_with("mage")),
        "no school here: {names:?}"
    );
    let (buffs, prots) = (
        d.profiles
            .iter()
            .find(|(n, _)| n == "buffs")
            .map_or(0, |p| p.1),
        d.profiles
            .iter()
            .find(|(n, _)| n == "protections")
            .map_or(0, |p| p.1),
    );
    let melee = d
        .profiles
        .iter()
        .find(|(n, _)| n == "melee + mastery")
        .map_or(0, |p| p.1);
    assert_eq!(melee, buffs + prots, "its own spells, the mastery besides");
    assert_eq!((d.advertise_minutes, d.advert.as_str()), (15, ""));
    s.sample
        .engine
        .set_option(BotFeature::BuffBot, "advert", "Buffs at the lifestone.")
        .expect("taken");
    s.run(1, 0.5);
    assert_eq!(s.desk().advert, "Buffs at the lifestone.");
}

const SWORD_HELD: u32 = 0x7000_0001;
const WAND_HELD: u32 = 0x7000_0002;

/// Alba holding `held`: (id, item type, unenchantable).
fn holding(s: &mut BuffOthersSample, held: &[(u32, u32, bool)]) {
    let alba = s
        .people
        .players
        .iter_mut()
        .find(|p| p.name == "Alba")
        .expect("Alba");
    alba.wielded = held
        .iter()
        .map(|(id, t, u)| crate::buff_others::Held {
            id: *id,
            name: if *t & 0x8000 != 0 { "Wand" } else { "Sword" }.into(),
            item_type: *t,
            unenchantable: *u,
        })
        .collect();
    s.set();
}

#[test]
fn weapon_buffs_go_on_the_weapon_a_player_holds_where_the_world_aims_them_at_items() {
    let mut s = default_bot(&[]);
    holding(&mut s, &[(SWORD_HELD, 0x0000_0001, false)]);
    s.tell("Alba", "weapon");
    s.run(40, 0.5);
    // The sample world's Blood Drinker is an item spell: cast on Alba's sword, never on her.
    let on_sword: Vec<u32> = s
        .casts()
        .into_iter()
        .filter(|(_, t)| *t == Some(SWORD_HELD))
        .map(|(sp, _)| family_of_spell(sp))
        .collect();
    assert_eq!(
        on_sword,
        [51],
        "Blood Drinker on the sword: {:?}",
        s.casts()
    );
    assert_eq!(s.casts_on(ALBA), 0);
    assert!(
        s.told("Alba").iter().any(|t| t.starts_with("Done:")),
        "{:?}",
        s.told("Alba")
    );
}

#[test]
fn weapon_after_a_bundle_adds_the_weapon_buffs_on_what_the_player_holds() {
    let mut s = default_bot(&["Heavy Weapon Mastery Other", "Light Weapon Mastery Other"]);
    holding(&mut s, &[(SWORD_HELD, 0x0000_0001, false)]);
    s.tell("Alba", "melee heavy weapon");
    s.run(120, 0.5);
    let names = cast_names(&s, ALBA);
    assert!(
        names.contains(&"Heavy Weapon Mastery Other".to_owned()),
        "{names:?} {:?} {:?}",
        s.told("Alba"),
        s.casts()
    );
    let on_sword: Vec<u32> = s
        .casts()
        .into_iter()
        .filter(|(_, t)| *t == Some(SWORD_HELD))
        .map(|(sp, _)| family_of_spell(sp))
        .collect();
    assert_eq!(
        on_sword,
        [51],
        "Blood Drinker on the sword: {:?}",
        s.casts()
    );
}

const AURAS: [&str; 6] = [
    "Aura of Blood Drinker Other",
    "Aura of Swift Killer Other",
    "Aura of Heart Seeker Other",
    "Aura of Defender Other",
    "Aura of Hermetic Link Other",
    "Aura of Spirit Drinker Other",
];

#[test]
fn a_player_holding_a_bow_gets_the_weapon_auras_and_no_word_about_empty_hands() {
    // Lidasaya's case: a bow in hand, "weapon" asked, the caster auras not for her.
    let mut s = default_bot(&AURAS);
    holding(&mut s, &[(SWORD_HELD, 0x0000_0100, false)]);
    s.tell("Alba", "weapon");
    s.run(60, 0.5);
    let names = cast_names(&s, ALBA);
    assert_eq!(
        names,
        [
            "Aura of Blood Drinker Other",
            "Aura of Swift Killer Other",
            "Aura of Heart Seeker Other",
            "Aura of Defender Other"
        ],
        "{:?}",
        s.casts()
    );
    let told = s.told("Alba");
    assert!(
        !told
            .iter()
            .any(|t| t.contains("No weapon buffs") || t.contains("can't see")),
        "{told:?}"
    );
}

#[test]
fn with_nothing_seen_in_hand_the_auras_go_on_for_what_the_player_asked() {
    let mut s = default_bot(&AURAS);
    s.tell("Alba", "weapon");
    s.run(80, 0.5);
    assert_eq!(cast_names(&s, ALBA).len(), 6, "{:?}", s.casts());
    let told = s.told("Alba");
    assert!(
        !told.iter().any(|t| t.contains("No weapon buffs")),
        "{told:?}"
    );
}

/// The family's first id of a sample spell.
fn family_of_spell(spell: u32) -> u32 {
    (spell - 1) / 10 * 10 + 1
}

#[test]
fn in_a_world_of_auras_the_weapon_buffs_go_on_the_player_for_what_they_hold() {
    let mut s = default_bot(&["Aura of Blood Drinker Other", "Aura of Hermetic Link Other"]);
    holding(&mut s, &[(WAND_HELD, 0x0000_8000, false)]);
    s.tell("Alba", "weapon");
    s.run(40, 0.5);
    let names = cast_names(&s, ALBA);
    assert_eq!(
        names,
        ["Aura of Hermetic Link Other"],
        "a caster's aura only: {:?}",
        s.casts()
    );
    assert!(s.casts().iter().all(|(_, t)| *t == Some(ALBA)));
}

#[test]
fn an_unenchantable_weapon_or_one_that_refused_a_spell_is_left_alone() {
    let mut s = default_bot(&[]);
    holding(&mut s, &[(SWORD_HELD, 0x0000_0001, true)]);
    s.tell("Alba", "weapon");
    s.run(20, 0.5);
    assert!(s.casts().is_empty(), "{:?}", s.casts());
    assert!(s
        .told("Alba")
        .contains(&"No weapon buffs for you: what you hold can't take my spells.".to_owned()));
    // An enchantable-looking sword the game refuses: one try, then never again.
    let mut s = default_bot(&[]);
    holding(&mut s, &[(SWORD_HELD, 0x0000_0001, false)]);
    s.refuse.push((
        57,
        "refused by the client: This spell cannot be cast on Sword".into(),
    ));
    s.tell("Alba", "weapon");
    s.run(30, 0.5);
    assert_eq!(s.casts().len(), 1, "{:?}", s.casts());
    assert!(s
        .told("Alba")
        .contains(&"What you hold can't take my spells, so I leave it be.".to_owned()));
    s.sample
        .engine
        .set_option(BotFeature::BuffBot, "cooldown_minutes", "0")
        .expect("taken");
    s.tell("Alba", "weapon");
    s.run(30, 0.5);
    assert_eq!(s.casts().len(), 1, "never again: {:?}", s.casts());
}

#[test]
fn asking_for_armor_says_plainly_that_worn_armor_is_out_of_reach() {
    let mut s = default_bot(&[]);
    s.tell("Alba", "armor please");
    s.run(4, 0.5);
    assert_eq!(
        s.told("Alba"),
        ["I can't cast on the armor you wear: the game only lets me reach what you hold. Tell me weapon for the buffs on what you hold."]
    );
}
