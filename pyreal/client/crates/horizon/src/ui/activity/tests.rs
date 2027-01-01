//! The activity card's following, fed the lines DreamWeave sends as its players saw them, the
//! names changed.

use super::*;
use crate::ui::game::ChatLine;

/// 10:00 AM US Pacific on 2026-12-24, hours from the daily event.
const MORNING: u64 = 1_798_135_200;
/// 5:30 PM US Pacific that day.
const DAILY: u64 = 1_798_162_200;

const ALL: Shown = Shown {
    card: true,
    notices: true,
};

fn state() -> GameState {
    GameState {
        in_world: true,
        name: "Ardent".into(),
        wall: MORNING,
        ..GameState::default()
    }
}

/// A frame at `now` in which the server sends `lines`.
fn hear(a: &mut Activity, state: &mut GameState, now: f64, lines: &[&str]) -> Told {
    state.new_chat = lines
        .iter()
        .map(|text| ChatLine {
            chat_type: 0,
            text: (*text).to_owned(),
            window: 0,
        })
        .collect();
    let told = a.follow(state, now);
    state.new_chat.clear();
    told
}

/// The value of the row `name` in the section of `kind`.
fn value(a: &Activity, now: f64, kind: Kind, name: &str) -> Option<String> {
    a.sections(now, MORNING, ALL)
        .into_iter()
        .find(|s| s.kind == kind)?
        .rows
        .into_iter()
        .find(|r| r.name == name)
        .map(|r| r.value)
}

#[test]
fn times_left_are_written_by_their_size_and_a_said_clock_runs_on() {
    assert_eq!(span(0.0), "0:00");
    assert_eq!(span(41.2), "0:42");
    assert_eq!(span(597.0), "9:57");
    assert_eq!(span(600.0), "10 min");
    assert_eq!(span(3599.0), "60 min");
    assert_eq!(span(6000.0), "1 h 40 min");
    assert_eq!(span(10_800.0), "3 h");
    assert_eq!(span(-5.0), "0:00");
    assert_eq!(
        run_clock(
            "The warbands clash. The warlords step through in 5:00.",
            31.0
        ),
        "The warbands clash. The warlords step through in 4:29."
    );
    assert_eq!(
        run_clock("2 of 2 warlords stand. 0:20 to bring them down.", 45.0),
        "2 of 2 warlords stand. 0:00 to bring them down."
    );
    assert_eq!(
        run_clock("Marrow still stands.", 30.0),
        "Marrow still stands."
    );
}

#[test]
fn a_world_event_is_followed_from_its_warning_to_the_claim() {
    let mut a = Activity::default();
    let mut s = state();
    let told = hear(
        &mut a,
        &mut s,
        0.0,
        &["[World Event] A low rumble can be felt coming from Shoushi (33.4S, 72.6E). Roughly a minute out."],
    );
    assert_eq!(
        told,
        Told {
            notices: vec!["A World Event starts near Shoushi in about a minute.".into()],
            chime: true
        }
    );
    let sections = a.sections(18.0, MORNING, ALL);
    assert_eq!(sections.len(), 1);
    assert_eq!(sections[0].title, "World Event");
    let place = sections[0].place.as_ref().expect("the town is a link");
    assert_eq!(
        (place.town.as_str(), place.at),
        ("Shoushi", Some((-33.4, 72.6)))
    );
    assert_eq!(
        value(&a, 18.0, Kind::Event, "Starts in").as_deref(),
        Some("0:42")
    );
    // The scene opens, then the monsters come: no second notice.
    let told = hear(
        &mut a,
        &mut s,
        61.0,
        &["[World Event] The weave knots itself into a spiral near Shoushi (33.4S, 72.6E). (the Bonehides and the Ghosts)"],
    );
    assert_eq!(told, Told::default());
    assert_eq!(
        value(&a, 62.0, Kind::Event, "Starts").as_deref(),
        Some("Any moment")
    );
    // The character arrives.
    s.here = Some((-33.4, 72.6));
    hear(
        &mut a,
        &mut s,
        91.0,
        &["[World Event] Slay the Champion at Shoushi (33.4S, 72.6E) - the Bonehides and the Ghosts pour in!"],
    );
    hear(
        &mut a,
        &mut s,
        151.0,
        &["[World Event] Slay the Champion at Shoushi (33.4S, 72.6E): Marrow the Tall has not yet appeared Wave 3. 13m59s remain."],
    );
    let sections = a.sections(151.0, MORNING, ALL);
    assert_eq!(sections[0].about.as_deref(), Some("Slay the Champion"));
    assert_eq!(
        sections[0].said.as_deref(),
        Some("Marrow the Tall has not yet appeared")
    );
    assert_eq!(value(&a, 151.0, Kind::Event, "Wave").as_deref(), Some("3"));
    // 13:59 at the line, counted on between lines; under ten minutes it shows its seconds.
    assert_eq!(
        value(&a, 151.0, Kind::Event, "Time left").as_deref(),
        Some("14 min")
    );
    assert_eq!(
        value(&a, 151.0 + 300.0, Kind::Event, "Time left").as_deref(),
        Some("8:59")
    );
    hear(
        &mut a,
        &mut s,
        392.0,
        &[
            "[World Event] Marrow the Tall has arrived at Shoushi (33.4S, 72.6E)!",
            "[World Event] Slay the Champion at Shoushi (33.4S, 72.6E): Marrow the Tall still stands. Wave 13. 9m57s remain.",
        ],
    );
    assert_eq!(
        value(&a, 392.0, Kind::Event, "Marrow the Tall").as_deref(),
        Some("Arrived")
    );
    assert_eq!(
        value(&a, 400.0, Kind::Event, "Time left").as_deref(),
        Some("9:49")
    );
    hear(
        &mut a,
        &mut s,
        420.0,
        &["[World Event] Marrow the Tall is at 75% health!"],
    );
    let boss = a.sections(420.0, MORNING, ALL)[0]
        .rows
        .iter()
        .find(|r| r.name == "Marrow the Tall")
        .cloned()
        .expect("the boss's row");
    assert_eq!((boss.value.as_str(), boss.share), ("75%", Some(0.75)));
    // It ends: five minutes to claim, told once, then the pay.
    let told = hear(
        &mut a,
        &mut s,
        440.0,
        &["[World Event] Marrow the Tall has been slain at Shoushi (33.4S, 72.6E)! Brisa struck the killing blow, top damage: Corvin. Most kills: Brisa (34). 23 defenders took part."],
    );
    assert_eq!(
        told.notices,
        ["The World Event is over. Claim your reward at the Weave Cache within 5 minutes."]
    );
    assert!(!told.chime);
    assert_eq!(
        value(&a, 440.0, Kind::Event, "Event").as_deref(),
        Some("Won")
    );
    assert_eq!(
        value(&a, 488.0, Kind::Event, "Claim within").as_deref(),
        Some("4:12")
    );
    assert_eq!(value(&a, 488.0, Kind::Event, "Time left"), None);
    hear(
        &mut a,
        &mut s,
        490.0,
        &[
            "You were present for 100% of the event. Your Event Crate carries a 2x reward.",
            "You participated for 100% of the event: 474,723,360 experience, 94,945 luminance and 20 legendary key uses.",
        ],
    );
    assert_eq!(value(&a, 491.0, Kind::Event, "Claim within"), None);
    assert_eq!(
        value(&a, 491.0, Kind::Event, "Present").as_deref(),
        Some("100%")
    );
    assert_eq!(
        value(&a, 491.0, Kind::Event, "Event Crate").as_deref(),
        Some("2x reward")
    );
    // A minute after the claim the card is put away.
    hear(&mut a, &mut s, 551.0, &[]);
    assert!(a.sections(551.0, MORNING, ALL).is_empty());
}

#[test]
fn a_champion_rush_counts_its_champions_and_a_spent_day_asks_for_no_claim() {
    let (mut a, mut s) = (Activity::default(), state());
    let town = "Shoushi (33.4S, 72.6E)";
    let none = "You have already taken 3 allegiance event rewards today, so this event will not give you one. You can take another in 3h 5m.";
    hear(
        &mut a,
        &mut s,
        0.0,
        &[
            &format!("[World Event] {none}"),
            &format!("[World Event] A low rumble near {town}. Roughly a minute out."),
        ],
    );
    let row = |a: &Activity, now: f64, name: &str| value(a, now, Kind::Event, name);
    assert_eq!(row(&a, 1.0, "Next reward in").as_deref(), Some("3h 5m"));
    hear(
        &mut a,
        &mut s,
        200.0,
        &["[World Event] Champion 5 of 6: The Violet Wake has come."],
    );
    assert_eq!(row(&a, 201.0, "Champion").as_deref(), Some("5 of 6"));
    assert_eq!(
        row(&a, 201.0, "The Violet Wake").as_deref(),
        Some("Arrived")
    );
    hear(
        &mut a,
        &mut s,
        300.0,
        &["[World Event] The Violet Wake has fallen. The final champion comes now."],
    );
    assert_eq!(row(&a, 301.0, "The Violet Wake"), None);
    hear(
        &mut a,
        &mut s,
        302.0,
        &[&format!(
            "[World Event] The final champion, The Ashen Herald, has arrived at {town}!"
        )],
    );
    assert_eq!(row(&a, 303.0, "Champion").as_deref(), Some("6 of 6"));
    assert_eq!(
        row(&a, 303.0, "The Ashen Herald").as_deref(),
        Some("Arrived")
    );
    a.event.as_mut().expect("an event").took_part = true;
    let told = hear(
        &mut a,
        &mut s,
        400.0,
        &[&format!("[World Event] The Ashen Herald has been slain at {town}! Ardent struck the final blow. Most kills: Ardent (56). 27 defenders took part.")],
    );
    assert!(told.notices.is_empty(), "{:?}", told.notices);
    assert_eq!(row(&a, 401.0, "Claim within"), None);
    assert_eq!(row(&a, 401.0, "Event").as_deref(), Some("Won"));
}

#[test]
fn an_allegiance_event_s_claim_says_how_many_rewards_the_day_has_had() {
    let (mut a, mut s) = (Activity::default(), state());
    hear(
        &mut a,
        &mut s,
        0.0,
        &[
            "[Allegiance Event] A low rumble near Shoushi (33.4S, 72.6E). Roughly a minute out.",
            "Allegiance event rewards today: 1 of 3.",
        ],
    );
    let rewards = value(&a, 1.0, Kind::Event, "Rewards today");
    assert_eq!(rewards.as_deref(), Some("1 of 3"));
}

#[test]
fn an_event_some_clicks_from_its_town_is_one_event_with_one_notice() {
    for (words, at) in [
        ("Qalaba'r (74.6S, 19.4E)", Some((-74.6, 19.4))),
        ("Qalaba'r", None),
    ] {
        let mut a = Activity::default();
        let mut s = state();
        let far = format!("a spot 18 clicks from {words}");
        let warning = format!(
            "[World Event] The stones underfoot are humming near {far}. Roughly a minute out."
        );
        let told = hear(&mut a, &mut s, 0.0, &[&warning]);
        assert_eq!(
            told.notices,
            ["A World Event starts 18 clicks from Qalaba'r in about a minute."]
        );
        let opening = format!("[World Event] The weave knots itself into a spiral near {far}. (the Bonehides and the Ghosts)");
        let start = format!(
            "[World Event] Slay the Champion at {far} - the Bonehides and the Ghosts pour in!"
        );
        let progress = format!("[World Event] Slay the Champion at {far}: Marrow the Tall still stands. Wave 9. 9m57s remain.");
        for (now, line) in [(61.0, &opening), (91.0, &start), (151.0, &progress)] {
            assert_eq!(
                hear(&mut a, &mut s, now, &[line]),
                Told::default(),
                "{line}"
            );
        }
        let place = a.sections(151.0, MORNING, ALL)[0].place.clone();
        let place = place.expect("its place");
        assert_eq!((place.town.as_str(), place.at), ("Qalaba'r", at));
        // Another town's line is another event.
        let other = "[World Event] Slay the Champion at Shoushi (33.4S, 72.6E) - the Bonehides and the Ghosts pour in!";
        assert_eq!(hear(&mut a, &mut s, 200.0, &[other]).notices.len(), 1);
    }
}

#[test]
fn an_event_the_character_was_not_at_asks_for_no_claim() {
    let mut a = Activity::default();
    let mut s = state();
    // Heard first in mid run, from the other side of the world.
    s.here = Some((40.0, -40.0));
    let told = hear(
        &mut a,
        &mut s,
        0.0,
        &["[World Event] The Battle at Yaraq (21.6S, 1.8W): The warbands clash. The warlords step through in 3:59. Wave 5. 9m58s remain."],
    );
    assert_eq!(told, Told::default(), "an event under way is not announced");
    let sections = a.sections(30.0, MORNING, ALL);
    assert_eq!(
        sections[0].said.as_deref(),
        Some("The warbands clash. The warlords step through in 3:29.")
    );
    let told = hear(
        &mut a,
        &mut s,
        500.0,
        &["[World Event] Both warlords have fallen near Yaraq (21.6S, 1.8W). Brisa secured the most kills. Most kills: Brisa (134). 28 defenders took part."],
    );
    assert_eq!(told, Told::default());
    assert_eq!(value(&a, 501.0, Kind::Event, "Claim within"), None);
    hear(&mut a, &mut s, 531.0, &[]);
    assert!(a.event.is_none(), "put away half a minute after its end");
    // With the card off the notices' part shows an event only until it starts.
    let notices = Shown {
        card: false,
        notices: true,
    };
    hear(
        &mut a,
        &mut s,
        600.0,
        &["[World Event] The stones underfoot are humming near Yaraq (21.6S, 1.8W). Roughly a minute out."],
    );
    assert_eq!(a.sections(601.0, MORNING, notices).len(), 1);
    hear(
        &mut a,
        &mut s,
        690.0,
        &["[World Event] The Battle at Yaraq (21.6S, 1.8W) - the Winter Snowmen and the Snow Tuskers pour in!"],
    );
    assert!(a.sections(691.0, MORNING, notices).is_empty());
    assert_eq!(a.sections(691.0, MORNING, ALL).len(), 1);
}

#[test]
fn a_death_at_the_event_counts_down_two_minutes_until_the_character_is_back() {
    let mut a = Activity::default();
    let mut s = state();
    s.here = Some((-33.4, 72.6));
    hear(
        &mut a,
        &mut s,
        0.0,
        &["[World Event] Slay the Champion at Shoushi (33.4S, 72.6E): Marrow the Tall still stands. Wave 9. 9m57s remain."],
    );
    let back = "Back in the ring within";
    assert_eq!(value(&a, 0.0, Kind::Event, back), None);
    s.own_deaths = vec![None];
    hear(&mut a, &mut s, 10.0, &[]);
    s.own_deaths.clear();
    // At the lifestone, far off.
    s.here = Some((-30.0, 70.0));
    hear(&mut a, &mut s, 40.0, &[]);
    assert_eq!(value(&a, 40.0, Kind::Event, back).as_deref(), Some("1:30"));
    // Near the event is not yet back at it.
    s.here = Some((-33.4 + 100.0 / 240.0, 72.6));
    hear(&mut a, &mut s, 70.0, &[]);
    assert_eq!(value(&a, 70.0, Kind::Event, back).as_deref(), Some("1:00"));
    s.here = Some((-33.4, 72.6));
    hear(&mut a, &mut s, 80.0, &[]);
    assert_eq!(value(&a, 80.0, Kind::Event, back), None);
    // A death that is not answered in time stops being counted down.
    s.own_deaths = vec![None];
    hear(&mut a, &mut s, 90.0, &[]);
    s.own_deaths.clear();
    s.here = Some((-30.0, 70.0));
    hear(&mut a, &mut s, 100.0, &[]);
    assert_eq!(value(&a, 100.0, Kind::Event, back).as_deref(), Some("1:50"));
    hear(&mut a, &mut s, 211.0, &[]);
    assert_eq!(value(&a, 211.0, Kind::Event, back), None);
    // A death far from the event starts nothing.
    s.own_deaths = vec![None];
    hear(&mut a, &mut s, 220.0, &[]);
    assert_eq!(value(&a, 220.0, Kind::Event, back), None);
}

#[test]
fn a_thread_run_shows_its_kills_boss_entries_closing_time_and_cache() {
    let mut a = Activity::default();
    let mut s = state();
    hear(
        &mut a,
        &mut s,
        0.0,
        &["The Thread Gem opens a way into Daiklos Dungeon. It will bring you back 3 more time(s) while the dungeon stands."],
    );
    s.in_thread = Some(true);
    hear(
        &mut a,
        &mut s,
        51.0,
        &["Monsters killed 1/35. Boss still remaining."],
    );
    assert!(a.inside());
    let sections = a.sections(60.0, MORNING, ALL);
    assert_eq!(sections.len(), 1);
    assert_eq!(sections[0].title, "Thread");
    assert_eq!(sections[0].about.as_deref(), Some("Daiklos Dungeon"));
    let thread = |a: &Activity, now: f64, name: &str| value(a, now, Kind::Thread, name);
    assert_eq!(thread(&a, 60.0, "Monsters").as_deref(), Some("1 of 35"));
    assert_eq!(thread(&a, 60.0, "Boss").as_deref(), Some("Alive"));
    assert_eq!(thread(&a, 60.0, "Entries left").as_deref(), Some("3"));
    assert_eq!(thread(&a, 60.0, "Closes in").as_deref(), Some("2 h 59 min"));
    assert_eq!(thread(&a, 60.0, "Surveys today"), None, "not known yet");
    hear(&mut a, &mut s, 500.0, &["Monsters killed 33/35."]);
    assert_eq!(thread(&a, 500.0, "Monsters").as_deref(), Some("33 of 35"));
    assert_eq!(thread(&a, 500.0, "Boss").as_deref(), Some("Slain"));
    hear(
        &mut a,
        &mut s,
        564.0,
        &[
            "Daiklos Dungeon is cleared. Your gem will bring you back if you fall; it crumbles when you leave by recall or the exit portal.",
            "A Thread Exit opens beside you.",
            "Your survey is filed. The ledger counts 1 under your name today.",
            "Your Thread Cache has formed nearby.",
        ],
    );
    assert_eq!(thread(&a, 565.0, "Monsters").as_deref(), Some("Cleared"));
    assert_eq!(thread(&a, 565.0, "Thread Cache").as_deref(), Some("Formed"));
    assert_eq!(
        thread(&a, 565.0, "Surveys today").as_deref(),
        Some("1 of 5")
    );
    assert_eq!(
        thread(&a, 565.0, "Entries left"),
        None,
        "a cleared Thread costs none"
    );
    // Leaving a cleared Thread starts no collapse; the gem's end is the Thread's.
    s.in_thread = Some(false);
    hear(&mut a, &mut s, 700.0, &[]);
    assert_eq!(thread(&a, 700.0, "Collapses in"), None);
    hear(
        &mut a,
        &mut s,
        703.0,
        &["Your Thread Gem crumbles to dust."],
    );
    assert!(a.sections(703.0, MORNING, ALL).is_empty());
}

#[test]
fn an_unfinished_thread_left_empty_counts_down_to_its_collapse() {
    let mut a = Activity::default();
    let mut s = state();
    hear(
        &mut a,
        &mut s,
        0.0,
        &["The Thread Gem opens a way into Blighted Rank Moarsman Tunnels. It will bring you back 4 more time(s) while the dungeon stands."],
    );
    s.in_thread = Some(true);
    hear(
        &mut a,
        &mut s,
        30.0,
        &["Monsters killed 1/69. Boss still remaining."],
    );
    // Killed, and back at the lifestone nine seconds later.
    s.own_deaths = vec![None];
    s.in_thread = None;
    hear(&mut a, &mut s, 100.0, &[]);
    s.own_deaths.clear();
    s.in_thread = Some(false);
    hear(&mut a, &mut s, 109.0, &[]);
    let collapses = |a: &Activity, now: f64| value(a, now, Kind::Thread, "Collapses in");
    // Ten minutes from the death, said as about until the server gives its own time.
    assert_eq!(collapses(&a, 109.0).as_deref(), Some("About 9:51"));
    assert_eq!(collapses(&a, 200.0).as_deref(), Some("About 8:20"));
    hear(
        &mut a,
        &mut s,
        401.0,
        &["Your Thread in Blighted Rank Moarsman Tunnels collapses in 5 minutes. Use your Thread Gem to step back in before then."],
    );
    assert_eq!(collapses(&a, 401.0).as_deref(), Some("5:00"));
    assert_eq!(collapses(&a, 641.0).as_deref(), Some("1:00"));
    // Stepping back in ends the countdown and spends an entry.
    hear(
        &mut a,
        &mut s,
        650.0,
        &["You step back into Blighted Rank Moarsman Tunnels. Entries left: 3."],
    );
    assert_eq!(collapses(&a, 650.0), None);
    assert_eq!(
        value(&a, 650.0, Kind::Thread, "Entries left").as_deref(),
        Some("3")
    );
    assert_eq!(
        value(&a, 650.0, Kind::Thread, "Monsters").as_deref(),
        Some("1 of 69"),
        "the same Thread"
    );
    // Left again and never returned to: the Thread goes with its time.
    s.in_thread = Some(false);
    hear(&mut a, &mut s, 660.0, &[]);
    s.in_thread = Some(true);
    hear(&mut a, &mut s, 661.0, &[]);
    s.in_thread = Some(false);
    hear(&mut a, &mut s, 700.0, &[]);
    assert_eq!(collapses(&a, 700.0).as_deref(), Some("About 10 min"));
    hear(&mut a, &mut s, 700.0 + 621.0, &[]);
    assert!(a.thread.is_none());
    // In a fellowship others may still stand in it: no time is reckoned.
    let mut a = Activity::default();
    s.in_thread = Some(true);
    s.fellowship = vec![Default::default()];
    hear(
        &mut a,
        &mut s,
        0.0,
        &["Monsters killed 1/69. Boss still remaining."],
    );
    s.in_thread = Some(false);
    hear(&mut a, &mut s, 10.0, &[]);
    assert_eq!(collapses(&a, 10.0), None);
}

#[test]
fn a_world_event_stops_a_thread_s_clock_until_the_time_to_return_is_out() {
    const OPENED: &str =
        "The Thread Gem opens a way into Old Mine. It will bring you back 3 times.";
    const SAFE: &str =
        "[World Event] A World Event is starting at Shoushi. Your Thread is safe: it waits.";
    const OVER: &str =
        "[World Event] The World Event is over. Your Thread is held for 15 more minutes: go back.";
    let closes = |a: &Activity, now| value(a, now, Kind::Thread, "Closes in");
    let collapses = |a: &Activity, now| value(a, now, Kind::Thread, "Collapses in");
    let run = |back: bool| {
        let (mut a, mut s) = (Activity::default(), state());
        s.in_thread = Some(true);
        hear(&mut a, &mut s, 0.0, &[OPENED]);
        hear(&mut a, &mut s, 3_600.0, &[SAFE]);
        // Out of it to the event: nothing counts down.
        s.in_thread = Some(false);
        hear(&mut a, &mut s, 3_700.0, &[]);
        hear(&mut a, &mut s, 5_400.0, &[]);
        assert_eq!(closes(&a, 5_400.0).as_deref(), Some("2 h, held"));
        assert_eq!(collapses(&a, 5_400.0), None);
        hear(&mut a, &mut s, 5_400.0, &[OVER]);
        assert_eq!(collapses(&a, 5_400.0).as_deref(), Some("15 min"));
        if back {
            s.in_thread = Some(true);
        }
        hear(&mut a, &mut s, 6_000.0, &[]);
        (a, s)
    };
    // Back in time, all of the time it stood still is given back.
    let (mut a, mut s) = run(true);
    assert_eq!(collapses(&a, 6_000.0), None);
    hear(&mut a, &mut s, 6_300.0, &[]);
    assert_eq!(closes(&a, 6_300.0).as_deref(), Some("2 h"));
    hear(&mut a, &mut s, 9_900.0, &[]);
    assert_eq!(closes(&a, 9_900.0).as_deref(), Some("1 h"));
    // Not back, it is gone with that time.
    let (mut a, mut s) = run(false);
    hear(&mut a, &mut s, 6_330.0, &[]);
    assert_eq!(a.thread, None);
    // With no word of its start the closing time is not known.
    let (mut a, mut s) = (Activity::default(), state());
    s.in_thread = Some(true);
    hear(&mut a, &mut s, 0.0, &[OPENED]);
    hear(&mut a, &mut s, 600.0, &[OVER]);
    assert_eq!(closes(&a, 600.0).as_deref(), Some("Held"));
    hear(&mut a, &mut s, 1_500.0, &[]);
    assert_eq!(closes(&a, 1_500.0), None);
}

#[test]
fn a_typed_status_fills_a_thread_the_client_did_not_see_open() {
    let mut a = Activity::default();
    let mut s = state();
    s.in_thread = Some(true);
    hear(&mut a, &mut s, 0.0, &[]);
    assert!(a.sections(0.0, MORNING, ALL).is_empty(), "nothing is known");
    hear(
        &mut a,
        &mut s,
        5.0,
        &["Daiklos Dungeon: Active, trash=12/60 (need 35), boss alive, progress=34%/58%, closes in 104 min."],
    );
    let thread = |name: &str| value(&a, 5.0, Kind::Thread, name);
    assert_eq!(thread("Monsters").as_deref(), Some("12 of 35"));
    assert_eq!(thread("Boss").as_deref(), Some("Alive"));
    assert_eq!(thread("Closes in").as_deref(), Some("1 h 45 min"));
    hear(&mut a, &mut s, 9.0, &["You have no dungeon open."]);
    assert!(a.thread.is_none());
}

#[test]
fn the_surveys_counted_are_today_s_by_the_eastern_day() {
    let mut a = Activity::default();
    let mut s = state();
    // The quest list's count was last raised four days ago: none today.
    hear(
        &mut a,
        &mut s,
        0.0,
        &["dyndungeonsurveycount - 2 solves (1797803068)\"Dynamic Dungeons: filed surveys inside the current window (server-incremented).\" -1 0"],
    );
    assert_eq!(a.surveys(MORNING), Some(0));
    hear(
        &mut a,
        &mut s,
        1.0,
        &["Your survey is filed. The ledger counts 1 under your name today."],
    );
    assert_eq!(a.surveys(MORNING), Some(1));
    // The list read again, raised an hour ago: the larger count stands.
    let stamp = MORNING - 3600;
    let line = format!("dyndungeonsurveycount - 5 solves ({stamp})\"Dynamic Dungeons: filed surveys inside the current window (server-incremented).\" -1 0");
    hear(&mut a, &mut s, 2.0, &[&line]);
    assert_eq!(a.surveys(MORNING), Some(5));
    // Midnight Eastern is 9:00 PM Pacific: 11 hours on, the count starts over.
    assert_eq!(a.surveys(MORNING + 10 * 3600), Some(5));
    assert_eq!(a.surveys(MORNING + 11 * 3600), Some(0));
    // The count shows with a Thread, against the next number that pays.
    hear(
        &mut a,
        &mut s,
        3.0,
        &["Monsters killed 1/35. Boss still remaining."],
    );
    assert_eq!(
        value(&a, 3.0, Kind::Thread, "Surveys today").as_deref(),
        Some("5 of 10")
    );
    assert_eq!(next_survey_mark(0), Some(1));
    assert_eq!(next_survey_mark(4), Some(5));
    assert_eq!(next_survey_mark(10), None);
}

#[test]
fn a_gambler_s_cache_wave_counts_down_in_the_thread_s_section() {
    let mut a = Activity::default();
    let mut s = state();
    s.in_thread = Some(true);
    hear(
        &mut a,
        &mut s,
        0.0,
        &["Monsters killed 20/37. Boss still remaining."],
    );
    hear(
        &mut a,
        &mut s,
        10.0,
        &["Ardent deepens the Gambler's Cache. Wave 1 of 4 pours through the portals! Clear it within 60 seconds!"],
    );
    let wave = "Cache wave 1 of 4";
    assert_eq!(value(&a, 22.0, Kind::Thread, wave).as_deref(), Some("0:48"));
    hear(
        &mut a,
        &mut s,
        62.0,
        &["10 seconds remain to clear the wave!"],
    );
    assert_eq!(value(&a, 62.0, Kind::Thread, wave).as_deref(), Some("0:10"));
    hear(
        &mut a,
        &mut s,
        65.0,
        &["Wave 1 of 4 cleared. The prize may grow. Use the cache to deepen again or take your winnings."],
    );
    assert_eq!(value(&a, 65.0, Kind::Thread, wave), None);
    // A wave that runs out with no word is put away too.
    hear(
        &mut a,
        &mut s,
        70.0,
        &["Ardent deepens the Gambler's Cache. Wave 2 of 4 pours through the portals! Clear it within 75 seconds!"],
    );
    assert!(a.wave.is_some());
    hear(&mut a, &mut s, 151.0, &[]);
    assert!(a.wave.is_none());
    // In a Thread the client did not see open, the wave is its section's one row.
    let mut a = Activity::default();
    hear(
        &mut a,
        &mut s,
        0.0,
        &["Ardent deepens the Gambler's Cache. Wave 1 of 4 pours through the portals! Clear it within 60 seconds!"],
    );
    assert_eq!(value(&a, 15.0, Kind::Thread, wave).as_deref(), Some("0:45"));
}

#[test]
fn the_daily_event_counts_down_in_its_last_half_hour_and_is_announced_once() {
    let mut a = Activity::default();
    let mut s = state();
    assert!(a.sections(0.0, MORNING, ALL).is_empty());
    assert!(a.sections(0.0, DAILY - 31 * 60, ALL).is_empty());
    let sections = a.sections(0.0, DAILY - 24 * 60, ALL);
    assert_eq!(sections.len(), 1);
    assert_eq!(
        (
            sections[0].title.as_str(),
            sections[0].rows[0].name.as_str()
        ),
        ("World Event", "Starts in")
    );
    assert_eq!(sections[0].rows[0].value, "24 min");
    assert_eq!(a.sections(0.0, DAILY - 90, ALL)[0].rows[0].value, "1:30");
    // With World Event notices off it is not shown.
    let card = Shown {
        card: true,
        notices: false,
    };
    assert!(a.sections(0.0, DAILY - 24 * 60, card).is_empty());
    // Ten minutes before, one notice.
    s.wall = DAILY - 11 * 60;
    assert_eq!(hear(&mut a, &mut s, 0.0, &[]), Told::default());
    s.wall = DAILY - 10 * 60;
    assert_eq!(
        hear(&mut a, &mut s, 60.0, &[]).notices,
        ["The daily World Event starts in 10 minutes."]
    );
    s.wall += 1;
    assert_eq!(hear(&mut a, &mut s, 61.0, &[]), Told::default());
    // After half past five the next one is a day away.
    assert!(a.sections(0.0, DAILY + 1, ALL).is_empty());
}

#[test]
fn only_the_server_s_own_lines_are_read_and_another_character_starts_over() {
    let mut a = Activity::default();
    let mut s = state();
    let said = |chat_type: u8, text: &str| ChatLine {
        chat_type,
        text: text.to_owned(),
        window: 0,
    };
    let warning = "[World Event] A low rumble can be felt coming from Shoushi (33.4S, 72.6E). Roughly a minute out.";
    // Speech, a tell and a channel carry a player's words.
    s.new_chat = vec![
        said(2, warning),
        said(3, warning),
        said(4, "Monsters killed 1/35. Boss still remaining."),
        said(18, "Monsters killed 1/35. Boss still remaining."),
    ];
    assert_eq!(a.follow(&s, 0.0), Told::default());
    assert!(a.event.is_none() && a.thread.is_none());
    // The server may send its event lines as the allegiance's type, and its own as any other.
    s.new_chat = vec![said(18, warning), said(5, "12:00:01 Monsters killed 1/35.")];
    assert!(a.follow(&s, 1.0).chime);
    assert!(a.event.is_some() && a.thread.is_some());
    s.new_chat.clear();
    // Another character, or the world left, starts over.
    s.name = "Brisa".into();
    a.follow(&s, 2.0);
    assert!(a.event.is_none() && a.thread.is_none());
    hear(&mut a, &mut s, 3.0, &["Monsters killed 1/35."]);
    s.in_world = false;
    a.follow(&s, 4.0);
    assert!(a.thread.is_none());
}
