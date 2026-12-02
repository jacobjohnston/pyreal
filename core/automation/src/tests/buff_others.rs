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
        assert_eq!(read(line, &keys()), Asked::Profile(want.into()), "{line}");
    }
}

#[test]
fn help_list_cancel_and_place_are_keywords() {
    assert_eq!(read("help", &keys()), Asked::Help);
    assert_eq!(read("?", &keys()), Asked::Help);
    assert_eq!(read("help please", &keys()), Asked::Help);
    assert_eq!(read("list", &keys()), Asked::List);
    assert_eq!(read("profiles?", &keys()), Asked::List);
    assert_eq!(read("cancel", &keys()), Asked::Cancel);
    assert_eq!(read("stop pls", &keys()), Asked::Cancel);
    assert_eq!(read("place", &keys()), Asked::Place);
    assert_eq!(read("status?", &keys()), Asked::Place);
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
        assert_eq!(read(line, &keys()), Asked::Unknown, "{line:?}");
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
        ["Tell me buffs, melee or mage to join the line for those buffs. Tell me list for each one's spells, place for your place in line, or cancel to leave it."]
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
    s.run(4, 0.5);
    assert!(s.told("Alba").contains(
        &"I was killed. I will be back at my post shortly, and you are next.".to_owned()
    ));
    assert!(whats(&s).iter().any(|w| w == "walking back to its post"));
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

#[test]
fn its_own_buffs_are_kept_up_between_players_and_left_to_auto_buff_when_that_is_on() {
    let mut s = bot_with(|st| st.own_profile = Some("Standard".into()));
    s.run(30, 0.5);
    let own = s.casts().iter().filter(|(_, t)| t.is_none()).count();
    assert!(own >= 1, "its own buffs went on: {:?}", s.casts());
    // With Auto-Buff on as well, Buff Others leaves the character's own buffs to it.
    let mut s = bot_with(|st| st.own_profile = Some("Standard".into()));
    let _ = s
        .sample
        .engine
        .set_feature(&mut s.sample.world, BotFeature::SelfBuff, true);
    s.run(2, 0.5);
    assert!(s
        .status()
        .activity("buff-others-own")
        .is_some_and(|a| a.state == crate::ActivityState::Idle));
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
