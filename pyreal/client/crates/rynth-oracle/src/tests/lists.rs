use super::{held, NOW};
use crate::augs;
use crate::cantrips;
use crate::command::{Command, GuideList, Kind, Tab, WikiWord};
use crate::places;
use crate::society::{self, Standing};
use crate::time;
use crate::titles;
use crate::trackers::{self, LEGENDARY, MARKERS};
use crate::void::{family_of, Family, Tracker};

#[test]
fn the_lists_are_whole() {
    assert_eq!(augs::ALL.len(), 88);
    assert_eq!(augs::GEM_QUESTS.len(), 6);
    assert_eq!(society::ALL.len(), 54);
    assert_eq!(titles::ALL.len(), 831);
    assert_eq!(MARKERS.len(), 100);
    assert_eq!(LEGENDARY.len(), 40);
}

#[test]
fn a_markers_bit_says_it_was_found() {
    let flags = held(&[format!("{} - 129 solves (0)\"\" -1 0", MARKERS[0].flag)]);
    let found: Vec<bool> = MARKERS[..3].iter().map(|m| m.is_found(&flags)).collect();
    assert_eq!(found, [true, true, false]);
}

#[test]
fn legendary_quests_wait_on_their_longest_timer() {
    let list = trackers::parse_legendary(
        "Group,Quest,CommonName,Luminance,Flags,Url,Note,Video\nA,One,,x,first;second,,,\nA,,,,,,,\n",
    );
    assert_eq!((list.len(), list[0].luminance), (1, 0));
    let flags = held(&[
        format!("first - 1 solves ({})\"\" -1 7200", NOW - 3600),
        format!("second - 1 solves ({})\"\" -1 10800", NOW - 3600),
        "legendaryquestcounter_0913 - 7 solves (0)\"\" -1 0".into(),
    ]);
    assert_eq!(list[0].status(&flags, NOW), "2h 0m");
    assert_eq!(list[0].status(&held(&[]), NOW), "missing");
    assert_eq!(trackers::john_count(&flags), Some(7));
    assert_eq!(trackers::john_count(&held(&[])), None);
}

#[test]
fn luminance_auras_cost_more_each_time() {
    let aura = augs::ALL
        .iter()
        .find(|a| {
            a.category == "Luminance" && a.id > 0 && a.flag.is_empty() && a.id != 365 && a.id != 344
        })
        .unwrap();
    let id = aura.id.unsigned_abs();
    let two = move |p: u32| if p == id { 2 } else { 0 };
    let none = held(&[]);
    assert_eq!(aura.cost_text(&two, &none), "200k");
    assert_eq!(aura.luminance_spent(&two, &none), 250_000);
    assert_eq!(augs::total_luminance_spent(&two, &none), 250_000);
}

#[test]
fn a_ribbon_count_is_a_rank() {
    let s = Standing::new([0, 0, 350]);
    assert_eq!(
        (s.society, s.rank_name(), s.next_rank_name()),
        ("Radiant Blood", "Knight", "Lord")
    );
    assert_eq!((s.daily_limit(), s.ribbons_to_next()), (150, 245));
    assert_eq!(Standing::new([0; 3]).rank_name(), "None");
    let flags = held(&[
        format!(
            "societyribbonsperdaytimer - 1 solves ({})\"\" -1 72000",
            NOW - 60
        ),
        "societyribbonsperdaycounter - 30 solves (0)\"\" 200 0".into(),
    ]);
    assert_eq!(s.ribbons_today(&flags, NOW), 30);
    assert_eq!(s.ribbons_today(&flags, NOW + 90_000), 0);
}

#[test]
fn cantrips_pair_with_their_stats() {
    let spells = [
        (10, "Minor Strength"),
        (4, "Epic Strength"),
        (9, "Epic Strength"),
        (7, "Minor Creature Enchantment Aptitude"),
        (8, "Epic Creature Magic Aptitude"),
        (6, "Major Willpower"),
    ];
    let rows = cantrips::build(spells.into_iter());
    let lines: Vec<String> = rows.iter().map(|r| r.line()).collect();
    assert_eq!(
        lines,
        [
            "Strength: Minor Strength, Epic Strength",
            "Self: Major Willpower",
            "Creature Enchantment: Minor Creature Enchantment Aptitude, Epic Creature Magic Aptitude",
        ]
    );
    assert_eq!(rows[0].levels[1].2, 4);
    assert!(cantrips::matches(&rows[1], &crate::terms("self MAJOR")));
}

#[test]
fn void_spells_are_timed_from_their_first_tick() {
    let mut v = Tracker::default();
    let now = 1_000_000;
    let family = |name: &str| match name {
        "Corrosion VII" => family_of(5393),
        "Corruption III" => family_of(5397),
        _ => None,
    };
    let slinker = Some((0x5000_0001, "Drudge Slinker"));
    assert!(v.on_chat_line(
        "You cast Corrosion VII on Drudge Slinker",
        now,
        family,
        slinker,
        true
    ));
    let left = |v: &Tracker, at| v.on_target(0x5000_0001, "Drudge Slinker", Family::Corrosion, at);
    assert_eq!(left(&v, now + 1000), Some((16, true)));
    let scar = "You scar Drudge Slinker for 120 points of periodic nether damage!";
    v.on_chat_line(scar, now + 2000, family, None, false);
    assert_eq!(left(&v, now + 3000), Some((14, true)));
    v.on_chat_line(
        "You cast Corruption III on Mosswart",
        now,
        family,
        None,
        false,
    );
    assert_eq!(
        v.on_target(0x123, "Mosswart", Family::Corruption, now + 1000),
        Some((31, false))
    );
    assert!(!v.on_chat_line(
        "You cast Strength Self VI on yourself",
        now,
        family,
        None,
        false
    ));
    v.remove_expired(now + 60_000);
    assert!(v.dots().is_empty());
}

#[test]
fn places_take_the_words_before_them() {
    let text = "Start at Sampletown 59.6S 88.0W - Kill the Beast at 86.5n, 57.3e (59.6S, 88.0W)";
    let stops = places::stops(text);
    let shown: Vec<String> = stops.iter().map(places::Stop::display).collect();
    assert_eq!(
        shown,
        [
            "Start at Sampletown - 59.6S, 88.0W",
            "Kill the Beast - 86.5N, 57.3E"
        ]
    );
    assert_eq!(stops[0].position(), Some((-59.6, -88.0)));
}

#[test]
fn times_read_and_write_alike() {
    assert_eq!(time::friendly(183_900), "2d 3h 5m");
    assert_eq!(
        (time::friendly(724), time::friendly(0)),
        ("12m 4s".into(), "0s".into())
    );
    assert_eq!(
        (time::clock(3723), time::clock(65)),
        ("1:02:03".into(), "1:05".into())
    );
    assert_eq!(
        (time::short(273_600), time::short(61)),
        ("3d 4h".into(), "2m".into())
    );
    assert_eq!(
        (time::number(-1_234_567), time::number(999)),
        ("-1,234,567".into(), "999".into())
    );
    assert_eq!(time::iso(NOW), "2026-10-13T12:00:00Z");
    assert_eq!(time::from_iso(&time::iso(NOW)), Some(NOW));
    assert_eq!(
        time::from_iso("2026-10-13T14:00:00.1234567+02:00"),
        Some(NOW)
    );
    assert_eq!(time::from_iso("0001-01-01T00:00:00Z"), None);
    assert_eq!(time::date_time(NOW, -7 * 3600), "2026-10-13 05:00");
}

#[test]
fn commands_name_their_tabs_and_lists() {
    let is = |words: &str, c: Command| assert_eq!(Command::parse(words), c, "/ro {words}");
    is("", Command::Window);
    is(" Char ", Command::Tab(Tab::Character));
    is("skills", Command::Tab(Tab::Skills));
    is("john", Command::Trackers(Some(Kind::Legendary)));
    is("trackers", Command::Trackers(None));
    is("guide  society", Command::Guide(GuideList::Society));
    is("killtasks", Command::Guide(GuideList::KillTasks));
    is("wiki", Command::Wiki(WikiWord::Status));
    is("wiki on", Command::Wiki(WikiWord::On));
    is("about", Command::About);
    is("dance", Command::Unknown("dance".into()));
    assert_eq!(Tab::named("Leaderboards"), Tab::Quests);
}
