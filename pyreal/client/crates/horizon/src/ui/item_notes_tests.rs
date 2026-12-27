use super::*;

const LAUNCH: EraId = EraId::Launch;
const FEB_2005: EraId = EraId::Infiltration;
const EOR: EraId = EraId::Eor;

fn built_in(file: &str) -> ItemList {
    let pieces = crate::pieces::Pieces::built_in();
    let bytes = pieces.get(file).expect("built in");
    ItemList::read(String::from_utf8(bytes.to_vec()).expect("text"))
}

fn line(era: EraId, class: u32, name: &str) -> Option<String> {
    built_in(turn_ins_file(era))
        .find(class, name)
        .map(|said| TurnIn::read(said).line)
}

fn rumor(era: EraId, class: u32, name: &str) -> Option<String> {
    let list = built_in(crafting_file(era));
    list.find(class, name)
        .map(|types| crafting::rumor(class, types))
}

#[test]
fn one_two_three_and_more_takers_read_as_one_sentence() {
    for (takers, said) in [
        ("a Collector", "Give this to a Collector for a reward."),
        (
            "Jane Smith|John Doe",
            "Give this to Jane Smith or John Doe for a reward.",
        ),
        (
            "a Collector|Jane Smith|John Doe",
            "Give this to a Collector, Jane Smith, or John Doe for a reward.",
        ),
        (
            "a Collector|Jane Smith|John Doe|others",
            "Give this to a Collector, Jane Smith, John Doe, or others for a reward.",
        ),
    ] {
        assert_eq!(TurnIn::read(takers).line, said);
    }
}

#[test]
fn a_role_takes_a_or_an_and_a_person_s_name_takes_neither() {
    let said = |class, name| line(EOR, class, name).unwrap();
    assert_eq!(
        said(24935, "Brood Queen Elder Metathorax"),
        "Give this to an Olthoi Hunter for a reward."
    );
    assert_eq!(
        said(30201, "Pearl of Defending"),
        "Give this to a Rare Exchanger or a Colosseum Ticket Vendor for a reward."
    );
    assert_eq!(
        said(24259, "A Note from a Scout"),
        "Give this to a Royal Guard for a reward."
    );
    assert_eq!(
        said(14443, "Dame Tsaya's Letter to Sir Rylanan"),
        "Give this to Sir Rylanan for a reward."
    );
    assert_eq!(
        said(27514, "Painbringer's Head"),
        "Give this to Brighteyes, the Tailor for a reward."
    );
}

#[test]
fn an_item_s_line_is_its_era_s() {
    // A Drudge Charm in each era.
    assert_eq!(
        line(LAUNCH, 3669, "Drudge Charm").unwrap(),
        "Give this to a Collector, Hardunna, Lou Ka, or others for a reward."
    );
    let later = line(FEB_2005, 3669, "Drudge Charm").unwrap();
    assert!(later.starts_with("Give this to a Collector"), "{later}");
    assert!(!later.contains("Hardunna"), "{later}");
    // An end of retail hand-in, and one of 2005's.
    assert!(line(EOR, 51566, "Splinter of Hatred").is_some());
    assert_eq!(line(FEB_2005, 51566, "Splinter of Hatred"), None);
    assert_eq!(line(LAUNCH, 51566, "Splinter of Hatred"), None);
    assert!(line(FEB_2005, 14443, "Dame Tsaya's Letter to Sir Rylanan").is_some());
    assert_eq!(
        line(LAUNCH, 14443, "Dame Tsaya's Letter to Sir Rylanan"),
        None
    );
}

#[test]
fn nothing_is_said_of_an_item_no_one_takes_of_unknown_class_or_with_another_name() {
    assert_eq!(line(EOR, 273, "Pyreal"), None, "money");
    assert_eq!(line(EOR, 0, "Drudge Charm"), None, "no class");
    assert_eq!(line(EOR, 3669, "Steel Helm"), None, "numbered otherwise");
    assert!(line(EOR, 3669, "Drudge Charm").is_some());
    let (class, name) = (21041, "Salvaged Bloodstone");
    assert!(line(EOR, class, &format!("{name} (100)")).is_some());
}

/// Society Agents give guide books to anyone who shows them a letter or a Town Stamp, and hand it
/// back: that is no turn-in.
#[test]
fn a_guide_book_for_showing_an_item_is_no_reward() {
    let takers = "Give this to a Collector or a Black Hill Collector for a reward.";
    for (era, class) in [(FEB_2005, 8702), (EOR, 45876)] {
        let said = line(era, class, "Scarlet Red Letter");
        assert_eq!(said.as_deref(), Some(takers), "{era:?}");
        assert_eq!(line(era, 8735, "Holtburg Town Stamp"), None, "{era:?}");
    }
    // Stamped, it is the agents' to take.
    let stamped = line(EOR, 8720, "Stamped Holtburg Scarlet Red Letter");
    assert_eq!(
        stamped.as_deref(),
        Some("Give this to Mara al-Luq or Oi-Tong Ye for a reward.")
    );
}

/// The lists are the released worlds': whole, and with none of a server's own classes, which are
/// numbered from a million, nor its people.
#[test]
fn the_built_in_lists_are_whole_and_hold_only_the_released_worlds() {
    for (era, items) in [(LAUNCH, 105), (FEB_2005, 1703), (EOR, 3054)] {
        let list = built_in(turn_ins_file(era));
        assert_eq!(list.len(), items, "{era:?}");
        for (class, (name, takers)) in &list.by_class {
            let (name, takers) = (&list.text[name.clone()], &list.text[takers.clone()]);
            let (takers, classes) = takers.split_once('\t').expect("their classes");
            let named = takers.split('|').filter(|t| *t != "others").count();
            assert_eq!(classes.split('|').count(), named, "{class} {takers}");
            assert!(*class < 1_000_000, "{class} {name}");
            assert!(!name.is_empty() && !takers.is_empty(), "{class}");
            assert!(
                (1..=4).contains(&takers.split('|').count()),
                "{class} {takers}"
            );
            for own in ["Ethangar", "DreamWeave", "Advocate"] {
                assert!(
                    !name.contains(own) && !takers.contains(own),
                    "{class} {name}"
                );
            }
        }
    }
}

/// Every built-in crafting line, as it is said: `(class, name, line)`.
fn rumors(era: EraId) -> Vec<(u32, String, String)> {
    let list = built_in(crafting_file(era));
    let mut all: Vec<_> = list
        .by_class
        .iter()
        .map(|(class, (name, said))| {
            let said = crafting::rumor(*class, &list.text[said.clone()]);
            let name = list.text[name.clone()].to_owned();
            (*class, name, said)
        })
        .collect();
    all.sort();
    all
}

/// Whether a rumor tells of `kind`, by its name or by who does it.
fn tells_of(rumor: &str, kind: &str, who: &str) -> bool {
    rumor.ends_with(&format!(" {kind}.")) || rumor.contains(&format!(" {who}"))
}

#[test]
fn an_item_used_in_crafting_says_of_what_type() {
    for (era, class, name, kind, who) in [
        (LAUNCH, 4763, "Honey", "cooking", "cook"),
        (LAUNCH, 2413, "Agate", "alchemy", "alchemist"),
        (
            LAUNCH,
            4585,
            "Bundle of Arrowshafts",
            "fletching",
            "fletcher",
        ),
        (EOR, 29204, "Tusker Spit", "cooking", "cook"),
        (EOR, 32274, "Moarsmuck", "cooking", "cook"),
        (
            EOR,
            34580,
            "Stone Axe",
            "weapon tinkering",
            "weapon tinkerer",
        ),
        // Of two types, of several tinkerings, and of no type.
        (
            EOR,
            5778,
            "Whittling Knife",
            "fletching and weapon tinkering",
            "-",
        ),
        (EOR, 11368, "Strand Siraluun Claw", "tinkering", "tinkerer"),
        (
            EOR,
            6171,
            "Peerless Atlan Claw",
            "crafting",
            "you can make something",
        ),
        // It takes the Cooking skill, and is no food.
        (
            EOR,
            11647,
            "Advanced Cooking Skill Puzzle Piece",
            "crafting",
            "you can make something",
        ),
    ] {
        let said = rumor(era, class, name).unwrap();
        assert!(tells_of(&said, kind, who), "{name}: {said}");
    }
}

#[test]
fn a_rumor_does_not_say_what_the_item_makes_or_what_goes_with_it() {
    for era in [LAUNCH, FEB_2005, EOR] {
        let all = rumors(era);
        // The words are the tellers', the ways' and the types': the same few for all the items.
        let said: std::collections::HashSet<_> = all.iter().map(|(.., l)| l).collect();
        assert!(said.len() < all.len(), "{era:?}: {}", said.len());
        for (class, _, line) in &all {
            let names = line.split(' ').skip(1);
            let capitals = names.filter(|w| w.starts_with(char::is_uppercase));
            assert_eq!(capitals.count(), 0, "{class} {line}");
        }
    }
}

#[test]
fn a_rumor_is_the_same_each_time_and_varies_from_item_to_item() {
    for era in [LAUNCH, FEB_2005, EOR] {
        let all = rumors(era);
        assert_eq!(all, rumors(era));
        let opening = |l: &str| l.split(' ').take(2).collect::<Vec<_>>().join(" ");
        let openings: std::collections::HashSet<_> = all.iter().map(|(.., l)| opening(l)).collect();
        assert_eq!(openings.len(), 12, "{era:?}: all who tell them");
        for told in openings {
            let count = all.iter().filter(|(.., l)| l.starts_with(&told)).count();
            assert!(count * 5 < all.len(), "{era:?} {told}: {count}");
        }
    }
    // Fixed for good: other words or another hash would change what players have read.
    assert_eq!(
        rumor(LAUNCH, 4763, "Honey").as_deref(),
        Some("The old folks say this comes in handy for cooking.")
    );
}

#[test]
fn no_rumor_of_an_item_not_used_in_crafting_or_not_the_list_s() {
    assert_eq!(rumor(EOR, 3669, "Drudge Charm"), None, "no recipe");
    assert_eq!(rumor(EOR, 21041, "Salvaged Bloodstone"), None, "salvage");
    assert_eq!(rumor(EOR, 0, "Tusker Spit"), None, "no class");
    assert_eq!(rumor(EOR, 29204, "Steel Helm"), None, "numbered otherwise");
    assert_eq!(rumor(LAUNCH, 29204, "Tusker Spit"), None, "not in 1999");
}

/// As the turn-in lists, and no line has a gap, a stray mark or a placeholder's name.
#[test]
fn the_crafting_lists_are_whole_and_hold_only_the_released_worlds() {
    for (era, items) in [(LAUNCH, 150), (FEB_2005, 1438), (EOR, 2280)] {
        let all = rumors(era);
        assert_eq!(all.len(), items, "{era:?}");
        for (class, name, line) in &all {
            assert!(*class < 1_000_000, "{class} {name}");
            assert!(!name.is_empty() && line.ends_with('.'), "{class} {line}");
            for wrong in [
                "  ",
                "\t",
                "|",
                " .",
                " ,",
                " a a ",
                " a the ",
                "Name Me",
                "Ethangar",
                "DreamWeave",
            ] {
                assert!(!line.contains(wrong), "{class} {line}");
            }
        }
    }
}

#[test]
fn the_lists_are_read_off_the_frame_and_change_with_the_era() {
    let art = Art::new(std::sync::Arc::new(crate::pieces::Pieces::built_in()));
    let item = |name: &str, wcid| Item {
        name: name.into(),
        wcid,
        ..Item::default()
    };
    let charm = item("Drudge Charm", 3669);
    let letter = item("Scarlet Red Letter", 45876);
    let mut kept = ItemNotes::default();
    let mut said = Vec::new();
    for era in [LAUNCH, EOR] {
        kept.follow(&art, era);
        while kept.reading.is_some() {
            std::thread::yield_now();
            kept.follow(&art, era);
        }
        said.push(kept.of(&charm));
    }
    assert_eq!((said[0].len(), said[1].len()), (1, 1));
    assert_ne!(said[0], said[1]);
    // An item with both: what it is good for, then who takes it.
    let both = kept.of(&letter);
    assert_eq!(both.len(), 2, "{both:?}");
    assert!(
        tells_of(&both[0], "crafting", "you can make something")
            && both[1].starts_with("Give this to ")
    );
    let mut none = ItemNotes::default();
    none.follow(&Art::empty(), EOR);
    assert!(none.of(&charm).is_empty(), "no files");
}

/// `era`'s notes, read, and the places its map has built in.
fn world(era: EraId) -> (ItemNotes, Vec<crate::ui::panels::map::Place>) {
    use crate::ui::panels::map::{places_file, read_places};
    let art = Art::new(std::sync::Arc::new(crate::pieces::Pieces::built_in()));
    let mut notes = ItemNotes::default();
    notes.follow(&art, era);
    while notes.reading.is_some() {
        std::thread::yield_now();
        notes.follow(&art, era);
    }
    let places = read_places(art.file(places_file(era)).expect("built in"));
    (notes, places)
}

/// The ways to each name in the line of the item of `class`, with no word of its rooms.
fn ways(era: EraId, class: u32, name: &str) -> (TurnIn, takers::TakerWays) {
    let (notes, places) = world(era);
    let item = Item {
        name: name.into(),
        wcid: class,
        ..Item::default()
    };
    let line = notes.turn_in(&item).expect("a line");
    let mut ways = takers::TakerWays::default();
    ways.follow(&notes, (era, class, false), &line, &places, &|_| None);
    (line, ways)
}

#[test]
fn a_name_in_the_line_is_told_from_its_article_and_from_others() {
    let t = TurnIn::read("a Collector|an Olthoi Hunter|Jane|others\t5,6|7|8");
    let names: Vec<_> = t
        .takers
        .iter()
        .map(|(at, c)| (&t.line[at.clone()], c.len()))
        .collect();
    assert_eq!(names, [("Collector", 2), ("Olthoi Hunter", 1), ("Jane", 1)]);
    assert_eq!(
        t.line,
        "Give this to a Collector, an Olthoi Hunter, Jane, or others for a reward."
    );
}

#[test]
fn a_name_leads_to_the_nearest_of_the_people_who_take_the_item() {
    let (line, ways) = ways(LAUNCH, 3669, "Drudge Charm");
    let named: Vec<_> = ways
        .links(None)
        .map(|(at, ..)| line.line[at].to_owned())
        .collect();
    assert_eq!(named, ["Collector", "Hardunna", "Lou Ka"]);
    let collector = |here| {
        ways.links(Some(here))
            .next()
            .map(|(_, w, n)| (w.clone(), n))
            .unwrap()
    };
    // Each is the nearest to someone standing by it.
    let (first, of) = collector((0.0, 0.0));
    assert!(of > 1);
    let (far, _) = collector((90.0, 90.0));
    let (other, _) = collector((-90.0, -90.0));
    assert!(far != other || far != first);
    for w in [first, far, other] {
        assert_eq!(collector((w.ns, w.ew)).0, w);
        assert_eq!(w.inside, None);
        assert_eq!(w.waypoint().name.as_deref(), Some(w.who.as_str()));
    }
}

#[test]
fn someone_in_a_dungeon_is_reached_by_its_entrance() {
    let (_, ways) = ways(EOR, 30201, "Pearl of Defending");
    let (_, vendor, _) = ways
        .links(None)
        .last()
        .expect("the Colosseum Ticket Vendor");
    assert_eq!(vendor.who, "Colosseum Ticket Vendor");
    let inside = vendor.inside.clone().expect("a dungeon");
    let way = vendor.waypoint();
    assert_eq!(way.name.as_deref(), Some(inside.as_str()));
    let says = vendor.says(1, true, false);
    assert_eq!(says[0], "Colosseum Ticket Vendor is inside.");
    assert_eq!(says[1], "Click to set a waypoint at the entrance.");
    let (_, places) = world(EOR);
    assert!(places
        .iter()
        .any(|p| p.name == inside && p.ns == way.ns && p.ew == way.ew));
}

/// Most names lead somewhere; one that does not is written plain.
#[test]
fn nearly_all_the_names_lead_somewhere() {
    for era in [LAUNCH, FEB_2005, EOR] {
        let (notes, places) = world(era);
        let (mut all, mut led) = (0, 0);
        for (class, (_, said)) in &notes.lists.turn_ins.by_class {
            let line = TurnIn::read(&notes.lists.turn_ins.text[said.clone()]);
            let mut ways = takers::TakerWays::default();
            ways.follow(&notes, (era, *class, false), &line, &places, &|_| None);
            all += line.takers.len();
            led += ways.links(None).count();
        }
        assert!(led * 100 >= all * 95, "{era:?}: {led} of {all}");
    }
}
