//! Tests for the ammunition crafter, each against what RynthAi's `MissileCraftingManager` and
//! `KitAuto` do in the same case.

use std::sync::Arc;
use std::time::Duration;

use super::recipes::{self, Kind};
use super::when_low::{self, blocker, Block, Facts, Step as LowStep, WhenLow};
use super::*;
use crate::world::{Observation, Place};

const HEADS: u32 = 10;
const SHAFTS: u32 = 11;
const ARROWS: u32 = 20;

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

fn bundle(id: u32, name: &str, count: u32) -> Item {
    Item {
        id,
        name: name.into(),
        count,
        ..Item::default()
    }
}

fn arrows(name: &str, count: u32, held: bool) -> Item {
    Item {
        id: ARROWS,
        name: name.into(),
        count,
        held,
        slot: true,
        kind: 1,
    }
}

fn plain_pack(n: u32) -> Vec<Item> {
    vec![
        bundle(HEADS, "Bundle of Arrowheads", n),
        bundle(SHAFTS, "Bundle of Arrowshafts", n),
    ]
}

fn scene(at: u64, items: Vec<Item>) -> Scene {
    Scene {
        now: ms(at),
        items,
        launcher: Some(Launcher {
            id: 1,
            name: "Longbow".into(),
            ammo: 1,
        }),
        fletching: Some((true, 300)),
        in_peace: true,
        fight: false,
        swap: false,
        room: None,
        ..Scene::default()
    }
}

fn combine() -> Out {
    Out::Combine {
        head: HEADS,
        shaft: SHAFTS,
        output: "Arrow".into(),
    }
}

/// Everything clear for a top-off, with 40 arrows carried.
fn clear() -> Facts {
    Facts {
        carried: 40,
        ..Facts::default()
    }
}

fn said(f: &Fletcher, text: &str) -> bool {
    f.lines.iter().chain(&f.details).any(|l| l.contains(text))
}

const fn place(x: f32) -> Place {
    Place {
        cell: 0x1234_0001,
        x,
        y: 10.0,
        z: 0.0,
    }
}

fn world(health: u32, x: f32) -> Observation {
    let mut c = crate::sample_combat::fighter();
    c.health = (health, 100);
    Observation {
        character: Some(Arc::new(c)),
        position: Some(place(x)),
        ..Observation::default()
    }
}

fn low() -> AmmoCraft {
    AmmoCraft {
        when_low: true,
        ..AmmoCraft::default()
    }
}

/// A top-off of plain arrows started at 1 s with 40 carried, and its first combine sent.
fn topped_off(s: &AmmoCraft) -> Fletcher {
    let mut f = Fletcher::default();
    let pack = || {
        let mut p = plain_pack(20);
        p.push(arrows("Arrow", 40, true));
        p
    };
    let w = world(100, 0.0);
    f.see(&w, ms(0), Facts::default);
    assert_eq!(f.start_tick(&scene(0, pack()), s, clear, None), Hold::Still);
    let sc = scene(1000, pack());
    assert_eq!(f.start_tick(&sc, s, clear, None), Hold::Start);
    assert_eq!(
        f.work(Hold::Start, &sc, s, &w),
        None,
        "already in peace mode"
    );
    assert!(f.top_off_running());
    let sc = scene(1100, pack());
    let hold = f.start_tick(&sc, s, clear, None);
    assert_eq!(hold, Hold::Craft);
    assert_eq!(f.work(hold, &sc, s, &w), Some(combine()));
    f
}

/// One tick of a top-off going.
fn tick(f: &mut Fletcher, s: &AmmoCraft, sc: &Scene, macro_off: Option<&str>) -> Option<Out> {
    let hold = f.start_tick(sc, s, clear, macro_off);
    f.work(hold, sc, s, &world(100, 0.0))
}

fn top_pack(at: u64) -> Scene {
    let mut p = plain_pack(19);
    p.push(arrows("Arrow", 40, true));
    scene(at, p)
}

#[test]
fn a_full_pack_makes_no_ammunition_unless_a_bundle_ends_and_leaves_its_slot() {
    let s = AmmoCraft::default();
    let look = |room: Option<u32>, p: Vec<Item>| {
        let mut sc = scene(0, p);
        sc.room = room;
        Fletcher::default().look_top_off(&sc, &s)
    };
    assert_eq!(look(None, plain_pack(19)).combines, 19);
    assert_eq!(look(Some(1), plain_pack(19)).combines, 19);
    let full = look(Some(0), plain_pack(19));
    assert_eq!(full.combines, 0);
    assert_eq!(full.pack_why, "a free pack slot is required for the Arrow");
    assert_eq!(
        look(Some(0), plain_pack(1)).combines,
        1,
        "its bundles leave their slots"
    );
}

// ---- Recipes ----

const PACK: [&str; 6] = [
    "Bundle of Deadly Prismatic Arrowheads",
    "Bundle of Greater Prismatic Arrowheads",
    "Bundle of Arrowheads",
    "Bundle of Arrowshafts",
    "Bundle of Quarrelshafts",
    "Bundle of Atlatl Dart Shafts",
];

fn best(kind: Kind, skill: u32, tier: &str) -> (Option<&'static str>, Option<&'static str>) {
    let (b, h) = recipes::best_craftable(PACK, kind, skill, tier, "");
    (b.map(|r| r.output), h.map(|r| r.output))
}

#[test]
fn the_best_recipe_fletching_makes_nine_times_in_ten_is_chosen_for_each_launcher() {
    assert_eq!(
        best(Kind::Bow, 460, ""),
        (Some("Deadly Prismatic Arrow"), None)
    );
    assert_eq!(
        best(Kind::Crossbow, 460, ""),
        (Some("Deadly Prismatic Quarrel"), None)
    );
    assert_eq!(
        best(Kind::Atlatl, 460, ""),
        (Some("Deadly Prismatic Atlatl Dart"), None)
    );
    assert_eq!(
        best(Kind::Bow, 450, ""),
        (
            Some("Greater Prismatic Arrow"),
            Some("Deadly Prismatic Arrow")
        ),
        "a skill under the line passes the hardest over and says which"
    );
    assert_eq!(
        best(Kind::Bow, 100, ""),
        (Some("Arrow"), Some("Deadly Prismatic Arrow"))
    );
    assert_eq!(
        best(Kind::Bow, 50, ""),
        (None, Some("Deadly Prismatic Arrow"))
    );
    assert!(recipes::chance(459, 385) >= recipes::MIN_CHANCE);
    assert!(recipes::chance(458, 385) < recipes::MIN_CHANCE);
}

#[test]
fn ammo_to_make_pinned_to_one_kind_leaves_the_other_bundles_alone() {
    assert_eq!(
        best(Kind::Bow, 460, "Greater Prismatic"),
        (Some("Greater Prismatic Arrow"), None)
    );
    assert_eq!(best(Kind::Bow, 460, "Deadly Fire"), (None, None));
    assert_eq!(
        recipes::resolve_tier("deadly prismatic").as_deref(),
        Some("Deadly Prismatic")
    );
    assert_eq!(recipes::resolve_tier("highest").as_deref(), Some(""));
    assert_eq!(
        recipes::resolve_tier("Highest available").as_deref(),
        Some("")
    );
    assert_eq!(
        recipes::resolve_tier("frog-crotch").as_deref(),
        Some("Frog Crotch")
    );
    assert_eq!(recipes::resolve_tier("pointy sticks"), None);
}

#[test]
fn the_launcher_is_told_by_its_ammunition_type_and_else_by_its_name() {
    assert_eq!(Kind::of_type(1), Kind::Bow);
    assert_eq!(Kind::of_type(2), Kind::Crossbow);
    assert_eq!(Kind::of_type(4), Kind::Atlatl);
    assert_eq!(Kind::of_name("Heavy Crossbow"), Kind::Crossbow);
    assert_eq!(Kind::of_name("Atlatl of Fire"), Kind::Atlatl);
    assert_eq!(Kind::of_name("Yumi"), Kind::Bow);
    assert!(recipes::is_fletching_name("Bundle of Arrowheads"));
    assert!(recipes::is_fletching_name("Deadly Prismatic Quarrel"));
    assert!(!recipes::is_fletching_name("Jagged Sword"));
    assert!(!recipes::is_loose_ammo_name(
        "Bundle of Arrowshafts",
        Kind::Bow
    ));
}

/// A herb, a bone or a bolt of cloth is no ammunition, whatever letters its name holds.
#[test]
fn only_whole_words_make_ammunition_of_a_name() {
    for (name, kind) in [
        ("Yarrow", Kind::Bow),
        ("Yarrow Pea", Kind::Bow),
        ("Black Marrow Key", Kind::Bow),
        ("Wheelbarrow", Kind::Bow),
        ("Bolt of Velvet", Kind::Crossbow),
        ("Grievver Darter", Kind::Atlatl),
        ("Split Arrow Charm", Kind::Bow),
    ] {
        assert!(!recipes::is_loose_ammo_name(name, kind), "{name}");
        assert!(!recipes::is_fletching_name(name), "{name}");
    }
    for r in recipes::all() {
        assert!(
            recipes::is_loose_ammo_name(r.output, r.kind),
            "{}",
            r.output
        );
    }
}

#[test]
fn the_tier_list_has_every_kind_once_best_first() {
    let t = recipes::tiers();
    assert_eq!(t.first().map(String::as_str), Some("Deadly Prismatic"));
    assert_eq!(t.last().map(String::as_str), Some("Plain"));
    let mut seen = std::collections::BTreeSet::new();
    assert!(t.iter().all(|k| seen.insert(k.to_lowercase())));
}

// ---- The empty slot ----

#[test]
fn an_empty_slot_crafts_two_combines_in_peace_mode_then_wields_what_was_made() {
    let mut f = Fletcher::default();
    let s = AmmoCraft::default();
    let mut sc = scene(0, plain_pack(5));
    sc.in_peace = false;
    assert_eq!(f.process(&sc, &s), None);
    assert_eq!(f.state, CraftState::Evaluating);
    sc.now = ms(100);
    assert_eq!(f.process(&sc, &s), Some(Out::Peace));
    assert_eq!(f.state, CraftState::Combining);
    sc.in_peace = true;
    sc.now = ms(200);
    assert_eq!(f.process(&sc, &s), Some(combine()));
    sc.now = ms(300);
    assert_eq!(f.process(&sc, &s), None, "the combine waits for its line");
    f.hear(ms(400), "Your shield absorbs the blow.");
    f.hear(ms(400), "You make 100 Arrows.");
    sc.now = ms(500);
    assert_eq!(
        f.process(&sc, &s),
        Some(combine()),
        "the next combine goes at once"
    );
    f.hear(ms(600), "You make 100 Arrows.");
    sc.now = ms(700);
    assert_eq!(f.process(&sc, &s), None);
    assert_eq!(f.state, CraftState::Equipping);
    let mut made = plain_pack(3);
    made.push(arrows("Arrow", 200, false));
    let sc = scene(900, made.clone());
    assert_eq!(f.process(&sc, &s), None, "the wield waits half a second");
    let sc = scene(1200, made);
    assert_eq!(
        f.process(&sc, &s),
        Some(Out::Wield {
            id: ARROWS,
            name: "Arrow".into()
        })
    );
    assert_eq!(f.state, CraftState::Idle);
    assert!(said(&f, "Crafting Arrow, 2 combines."));
    assert!(said(&f, "Combine 2 of 2 made."));
    assert!(
        f.lines.is_empty(),
        "routine steps go to the log: {:?}",
        f.lines
    );
}

#[test]
fn mid_fight_an_empty_slot_makes_one_combine_and_wields_it() {
    let mut f = Fletcher::default();
    let s = AmmoCraft::default();
    let mut combines = 0;
    let mut wielded = None;
    for at in (0..3000).step_by(100) {
        let mut items = plain_pack(5);
        if combines > 0 {
            items.push(arrows("Arrow", 100, false));
        }
        let mut sc = scene(at, items);
        sc.fight = true;
        sc.in_peace = at >= 200;
        match f.process(&sc, &s) {
            Some(Out::Combine { .. }) => {
                combines += 1;
                f.hear(ms(at + 50), "You make 100 Arrows.");
            }
            Some(Out::Wield { id, .. }) => {
                wielded = Some(id);
                break;
            }
            _ => {}
        }
    }
    assert_eq!(combines, 1);
    assert_eq!(wielded, Some(ARROWS));
    assert!(said(
        &f,
        "A fight is on, so crafting Arrow stopped after 1 combine"
    ));
}

#[test]
fn in_a_fight_the_ammunition_carried_goes_on_before_better_is_crafted() {
    let mut f = Fletcher::default();
    let s = AmmoCraft::default();
    let items = vec![
        bundle(HEADS, "Bundle of Deadly Arrowheads", 5),
        bundle(SHAFTS, "Bundle of Arrowshafts", 5),
        arrows("Arrow", 50, false),
    ];
    let mut sc = scene(0, items.clone());
    sc.fight = true;
    f.process(&sc, &s);
    sc.now = ms(100);
    assert_eq!(f.process(&sc, &s), None);
    assert_eq!(f.state, CraftState::Equipping);
    assert!(said(
        &f,
        "A fight is on, so Arrow is wielded now in place of crafting Deadly Arrow."
    ));
    // Arrows by name that the bow's type can't shoot are none: ammunition is crafted.
    let mut f = Fletcher::default();
    let mut wrong = items.clone();
    wrong[2].kind = 2;
    let mut sc = scene(0, wrong);
    sc.fight = true;
    f.process(&sc, &s);
    sc.now = ms(100);
    f.process(&sc, &s);
    assert_eq!(f.state, CraftState::Combining);
    assert_eq!(f.count_ammo(&sc, Kind::Bow, ""), 0);
    // Out of the fight the better kind is crafted first.
    let mut f = Fletcher::default();
    f.process(&scene(0, items.clone()), &s);
    assert_eq!(
        f.process(&scene(100, items), &s),
        None,
        "already in peace mode, so nothing goes before the combine"
    );
    assert_eq!(f.state, CraftState::Combining);
    assert!(said(&f, "Crafting Deadly Arrow, 2 combines."));
}

#[test]
fn a_combine_with_no_answer_is_sent_every_two_seconds_and_given_up_after_fifteen() {
    let mut f = Fletcher::default();
    let s = AmmoCraft::default();
    f.process(&scene(0, plain_pack(5)), &s);
    let mut sent = 0;
    for at in (100..=15_200).step_by(100) {
        if f.process(&scene(at, plain_pack(5)), &s) == Some(combine()) {
            sent += 1;
        }
    }
    assert_eq!(
        sent, 8,
        "at 0.2 s and every 2 s after, until 15 s from the start"
    );
    assert_eq!(f.state, CraftState::Idle);
    assert!(f
        .lines
        .iter()
        .any(|l| l == "A combine timed out with no answer from the server."));
}

#[test]
fn a_combine_the_client_refused_says_why_and_waits_its_two_seconds() {
    let mut f = Fletcher::default();
    let s = AmmoCraft::default();
    f.process(&scene(0, plain_pack(5)), &s);
    assert_eq!(
        f.process(&scene(100, plain_pack(5)), &s),
        None,
        "the craft starts"
    );
    assert_eq!(f.process(&scene(200, plain_pack(5)), &s), Some(combine()));
    f.combine_refused(ms(250), "you are too busy");
    assert!(f
        .lines
        .iter()
        .any(|l| l == "The combine of 0x0000000A on 0x0000000B was not sent. You are too busy."));
    assert_eq!(f.process(&scene(2100, plain_pack(5)), &s), None);
    assert_eq!(f.process(&scene(2300, plain_pack(5)), &s), Some(combine()));
}

#[test]
fn ammunition_the_server_will_not_wield_is_tried_twice_then_left_alone_two_minutes() {
    let mut f = Fletcher::default();
    let s = AmmoCraft::default();
    let mut wields = 0;
    for at in (0..125_000).step_by(100) {
        if let Some(Out::Wield { id, .. }) =
            f.process(&scene(at, vec![arrows("Arrow", 50, false)]), &s)
        {
            assert_eq!(id, ARROWS);
            wields += 1;
        }
    }
    assert_eq!(wields, 2);
    assert!(said(
        &f,
        "The server didn't wield Arrow after 2 tries, so the ammunition is left alone for 2 \
         minutes."
    ));
}

#[test]
fn untrained_fletching_or_no_bundles_crafts_nothing_and_says_why() {
    let s = AmmoCraft::default();
    let mut f = Fletcher::default();
    let mut sc = scene(0, plain_pack(5));
    sc.fletching = Some((false, 0));
    f.process(&sc, &s);
    sc.now = ms(100);
    assert_eq!(f.process(&sc, &s), None);
    assert_eq!(f.state, CraftState::Idle);
    assert!(said(
        &f,
        "Fletching is untrained, so the bundles for Arrow can't be combined."
    ));

    let mut f = Fletcher::default();
    f.process(&scene(0, Vec::new()), &s);
    f.process(&scene(100, Vec::new()), &s);
    assert!(said(&f, "There is no ammunition and there are no bundles."));

    let mut f = Fletcher::default();
    let pinned = AmmoCraft {
        kind: "Deadly Prismatic".into(),
        ..AmmoCraft::default()
    };
    f.process(&scene(0, plain_pack(5)), &pinned);
    f.process(&scene(100, plain_pack(5)), &pinned);
    assert!(said(
        &f,
        "Out of ammunition and Deadly Prismatic bundles. Crafting is limited to Deadly Prismatic."
    ));
}

#[test]
fn with_nothing_to_shoot_and_only_risky_bundles_a_combine_is_tried_anyway() {
    let mut f = Fletcher::default();
    let s = AmmoCraft::default();
    let items = vec![
        bundle(HEADS, "Bundle of Deadly Prismatic Arrowheads", 1),
        bundle(SHAFTS, "Bundle of Arrowshafts", 1),
    ];
    let mut sc = scene(0, items);
    sc.fletching = Some((true, 400));
    f.process(&sc, &s);
    sc.now = ms(100);
    f.process(&sc, &s);
    assert_eq!(f.state, CraftState::Combining);
    assert!(said(
        &f,
        "so Deadly Prismatic Arrow is made anyway at about"
    ));
}

#[test]
fn a_filled_slot_a_swap_under_way_or_no_launcher_leaves_the_crafter_idle() {
    let mut f = Fletcher::default();
    let s = AmmoCraft::default();
    let mut items = plain_pack(5);
    items.push(arrows("Arrow", 50, true));
    f.process(&scene(0, items), &s);
    assert_eq!(f.state, CraftState::Idle);
    let mut sc = scene(10_000, plain_pack(5));
    sc.swap = true;
    f.process(&sc, &s);
    assert_eq!(f.state, CraftState::Idle);
    let mut sc = scene(10_000, plain_pack(5));
    sc.launcher = None;
    f.process(&sc, &s);
    assert_eq!(f.state, CraftState::Idle);
}

// ---- Make ammo when low: the start ----

#[test]
fn a_top_off_starts_only_with_everything_clear_and_each_block_says_why() {
    let check = |f: Facts| blocker(&f);
    assert_eq!(check(clear()).0, Block::None);
    assert_eq!(
        check(Facts {
            enabled: false,
            ..clear()
        })
        .0,
        Block::Off
    );
    assert_eq!(
        check(Facts {
            macro_on: false,
            ..clear()
        })
        .0,
        Block::MacroOff
    );
    assert_eq!(
        check(Facts {
            carried: 100,
            ..clear()
        }),
        (
            Block::Enough,
            "100 arrows are carried and it makes more under 100".into()
        )
    );
    assert_eq!(
        check(Facts {
            busy_why: "looting is under way".into(),
            ..clear()
        })
        .0,
        Block::Busy
    );
    assert_eq!(
        check(Facts {
            vitals_why: "health is at 40%, with Heal At 60%".into(),
            ..clear()
        })
        .0,
        Block::Vitals
    );
    assert_eq!(
        check(Facts {
            nearest: Some(35.0),
            ..clear()
        }),
        (Block::Monster, "a monster is 35 m away".into())
    );
    assert_eq!(
        check(Facts {
            nearest: Some(35.5),
            ..clear()
        })
        .0,
        Block::None
    );
    assert_eq!(
        check(Facts {
            nearest: Some(40.0),
            radius: safe_radius(50.0),
            ..clear()
        })
        .0,
        Block::Monster,
        "Monster Range over 35 m widens the radius"
    );
    assert_eq!(
        check(Facts {
            since_hurt: Some(ms(19_000)),
            ..clear()
        }),
        (Block::Hurt, "a hit came 19 s ago".into())
    );
    assert_eq!(
        check(Facts {
            since_hurt: Some(ms(20_000)),
            ..clear()
        })
        .0,
        Block::None
    );
    assert_eq!(
        check(Facts {
            pack_why: "no heads and shafts for arrows are carried".into(),
            ..clear()
        })
        .0,
        Block::Pack
    );
}

#[test]
fn getting_ready_asks_for_peace_waits_for_stillness_then_starts() {
    let mut w = WhenLow::default();
    let not_peace = || Facts {
        in_peace: false,
        ..clear()
    };
    assert_eq!(w.decide(ms(0), not_peace), LowStep::GoPeace);
    assert_eq!(w.decide(ms(1000), not_peace), LowStep::Hold);
    assert_eq!(
        w.decide(ms(2000), not_peace),
        LowStep::GoPeace,
        "asked again after 2 s"
    );
    let moving = || Facts {
        moving: true,
        ..clear()
    };
    assert_eq!(w.decide(ms(2500), moving), LowStep::Hold);
    assert_eq!(w.status(), "Stopping to make ammo.");
    assert_eq!(w.decide(ms(3000), clear), LowStep::Hold);
    assert_eq!(w.decide(ms(3900), clear), LowStep::Hold);
    assert_eq!(
        w.decide(ms(4000), clear),
        LowStep::Start,
        "a second still in peace mode"
    );

    let mut w = WhenLow::default();
    for at in (0..=6000).step_by(500) {
        assert_ne!(w.decide(ms(at), not_peace), LowStep::Start);
    }
    assert_eq!(w.decide(ms(6500), not_peace), LowStep::Wait);
    assert_eq!(w.status(), "Waiting because it couldn't go to peace mode.");
    assert_eq!(w.next_check_at(), ms(66_500));
}

#[test]
fn a_danger_while_getting_ready_waits_a_minute_and_a_busy_character_five_seconds() {
    let mut w = WhenLow::default();
    assert_eq!(w.decide(ms(0), clear), LowStep::Hold);
    let near = || Facts {
        nearest: Some(10.0),
        ..clear()
    };
    assert_eq!(w.decide(ms(500), near), LowStep::Wait);
    assert_eq!(w.next_check_at(), ms(60_500));
    let mut w = WhenLow::default();
    let busy = || Facts {
        busy_why: "a fight is on".into(),
        ..clear()
    };
    assert_eq!(w.decide(ms(0), busy), LowStep::Wait);
    assert_eq!(w.next_check_at(), ms(5000));
    assert_eq!(w.status(), "Waiting because a fight is on.");
}

#[test]
fn a_pack_that_makes_nothing_is_said_once_and_looked_at_every_thirty_seconds() {
    let mut w = WhenLow::default();
    let empty = || Facts {
        pack_why: "no heads and shafts for arrows are carried".into(),
        ..clear()
    };
    assert_eq!(w.decide(ms(0), empty), LowStep::Wait);
    assert_eq!(w.next_check_at(), ms(30_000));
    assert_eq!(w.decide(ms(10_000), empty), LowStep::Wait);
    assert_eq!(w.decide(ms(30_000), empty), LowStep::Wait);
    assert_eq!(
        w.lines,
        vec![
            "Make ammo when low has 40 arrows left, and none can be made now because no heads \
             and shafts for arrows are carried."
                .to_owned()
        ]
    );
}

#[test]
fn a_top_off_plans_enough_combines_to_reach_make_up_to_and_says_so() {
    let f = topped_off(&low());
    assert_eq!(f.top_off_planned(), 5, "460 to go at about 100 a combine");
    assert!(f.lines.iter().any(|l| l
        == "Make ammo when low has 40 arrows carried (under 100) and makes 5 combines of Arrow, \
            about 500, toward 500."));
}

#[test]
fn a_top_off_stops_when_the_pack_fills() {
    let s = low();
    let mut f = topped_off(&s);
    let mut full = top_pack(1300);
    full.room = Some(0);
    f.hear(ms(1200), "You make 100 Arrows.");
    tick(&mut f, &s, &full, None);
    assert!(!f.top_off_running());
    assert!(
        f.lines.iter().any(|l| l.contains(
            "made 1 combine of Arrow, about 100 arrows, and stopped because a free pack slot is \
             required for the Arrow."
        )),
        "{:?}",
        f.lines
    );
}

#[test]
fn a_top_off_makes_ten_combines_at_most() {
    let s = AmmoCraft {
        up_to: 5000,
        ..low()
    };
    let f = topped_off(&s);
    assert_eq!(f.top_off_planned(), 10);
}

// ---- Make ammo when low: the stops ----

#[test]
fn a_top_off_that_makes_its_plan_stops_and_looks_again_in_thirty_seconds() {
    let s = low();
    let mut f = topped_off(&s);
    let mut at = 1200;
    for _ in 0..5 {
        f.hear(ms(at), "You make 100 Arrows.");
        at += 100;
        tick(&mut f, &s, &top_pack(at), None);
        at += 100;
    }
    assert!(!f.top_off_running());
    // The fifth line finished it on the last tick.
    at -= 100;
    assert_eq!(
        f.last_summary,
        "Make ammo when low made 5 combines of Arrow, about 500 arrows, and stopped because it \
         made the 5 combines planned."
    );
    assert_eq!(f.auto.next_check_at(), ms(at) + when_low::PACK_CHECK);
}

#[test]
fn a_failed_combine_is_counted_and_the_top_off_goes_on() {
    let s = low();
    let mut f = topped_off(&s);
    f.hear(ms(1200), "You fail to make Arrow.");
    assert_eq!(tick(&mut f, &s, &top_pack(1300), None), Some(combine()));
    assert!(f.top_off_running());
    f.stop(ms(1400));
    assert!(f
        .last_summary
        .contains(" 1 combine failed, and a failed combine destroys both bundles."));
}

#[test]
fn a_fight_a_swap_or_leaving_peace_mode_stops_a_top_off_at_once_and_waits_a_minute() {
    for (change, why) in [
        (0, "a fight began"),
        (1, "a launcher swap began"),
        (2, "the character left peace mode"),
    ] {
        let s = low();
        let mut f = topped_off(&s);
        let mut sc = top_pack(1500);
        match change {
            0 => sc.fight = true,
            1 => sc.swap = true,
            _ => sc.in_peace = false,
        }
        assert_eq!(tick(&mut f, &s, &sc, None), None);
        assert!(!f.top_off_running(), "{why}");
        assert_eq!(
            f.last_summary,
            format!(
                "Make ammo when low made nothing and stopped because {why}. Next try in 60 s at \
                 the earliest."
            )
        );
        assert_eq!(f.auto.next_check_at(), ms(1500) + when_low::COOLDOWN);
    }
}

#[test]
fn a_monster_near_buffing_a_low_vital_a_hit_or_a_move_stops_a_top_off() {
    let cases: [(Facts, Observation, &str); 5] = [
        (
            Facts {
                nearest: Some(20.0),
                ..Facts::default()
            },
            world(100, 0.0),
            "a monster came within 20 m",
        ),
        (
            Facts {
                busy_why: "buffing or healing is under way".into(),
                ..Facts::default()
            },
            world(100, 0.0),
            "buffing or healing is under way",
        ),
        (
            Facts {
                vitals_why: "health is at 40%, with Heal At 60%".into(),
                ..Facts::default()
            },
            world(100, 0.0),
            "health is at 40%, with Heal At 60%",
        ),
        (Facts::default(), world(90, 0.0), "you were hit"),
        (Facts::default(), world(100, 2.0), "you moved"),
    ];
    for (facts, w, why) in cases {
        let mut f = topped_off(&low());
        f.see(&world(100, 0.0), ms(1150), Facts::default);
        assert!(f.top_off_running());
        f.see(&w, ms(1200), || facts);
        assert!(!f.top_off_running(), "{why}");
        assert!(
            f.last_summary.contains(&format!("stopped because {why}.")),
            "{}",
            f.last_summary
        );
    }
    // A small shuffle in place is no move.
    let mut f = topped_off(&low());
    f.see(&world(100, 1.0), ms(1200), Facts::default);
    assert!(f.top_off_running());
}

#[test]
fn the_run_stopping_the_players_stop_or_either_setting_off_stops_a_top_off() {
    let s = low();
    let mut f = topped_off(&s);
    assert_eq!(
        tick(&mut f, &s, &top_pack(1300), Some("the run was stopped")),
        None
    );
    assert_eq!(
        f.last_summary,
        "Make ammo when low made nothing and stopped because the run was stopped."
    );
    assert_eq!(f.auto.status(), "Waiting because the run is stopped.");

    let mut f = topped_off(&s);
    assert_eq!(f.stop(ms(1300)), "", "the summary line says it");
    assert_eq!(
        f.last_summary,
        "Make ammo when low made nothing and stopped because you stopped it. Next try in 10 \
         min. Turn Make ammo when low off to stop it for good."
    );
    assert_eq!(f.auto.next_check_at(), ms(1300) + when_low::BACKOFF);

    let mut f = topped_off(&s);
    let off = AmmoCraft {
        when_low: false,
        ..s.clone()
    };
    tick(&mut f, &off, &top_pack(1300), None);
    assert!(f
        .last_summary
        .contains("stopped because Make ammo when low was turned off."));

    let mut f = topped_off(&s);
    let off = AmmoCraft { craft: false, ..s };
    tick(&mut f, &off, &top_pack(1300), None);
    assert!(!f.crafting());
    assert!(
        f.last_summary
            .contains("stopped because missile crafting was turned off."),
        "{}",
        f.last_summary
    );
}

#[test]
fn a_top_off_whose_combines_go_unanswered_ends_and_waits_ten_minutes() {
    let s = low();
    let mut f = topped_off(&s);
    let mut at = 1200;
    while f.top_off_running() && at < 30_000 {
        tick(&mut f, &s, &top_pack(at), None);
        at += 100;
    }
    assert!(!f.top_off_running());
    assert!(
        f.last_summary
            .starts_with("Make ammo when low made nothing and stopped because a combine timed out"),
        "{}",
        f.last_summary
    );
    assert!(f.last_summary.ends_with("Next try in 10 min."));
}

// ---- Make ammo now ----

#[test]
fn make_ammo_now_waits_for_a_safe_moment_with_the_run_stopped_then_tops_off() {
    let s = AmmoCraft::default();
    let mut f = Fletcher::default();
    let pack = |at: u64| {
        let mut p = plain_pack(20);
        p.push(arrows("Arrow", 40, true));
        scene(at, p)
    };
    let (line, ok) = f.ask_make_now(&pack(0), &s, 35.0);
    assert!(ok);
    assert_eq!(
        line,
        "Make ammo now makes Arrow up to 500 as soon as it is safe, with no monster within 35 \
         m, no fight and peace mode. It waits up to 60 s. /ra ammo stop stops it."
    );
    let off = Some("the run was stopped");
    let near = || Facts {
        nearest: Some(12.0),
        ..clear()
    };
    assert_eq!(f.start_tick(&pack(100), &s, near, off), Hold::No);
    assert_eq!(f.auto.status(), "Waiting because a monster is 12 m away.");
    assert_eq!(
        f.start_tick(&pack(5000), &s, near, off),
        Hold::No,
        "it looks every 5 s"
    );
    assert_eq!(f.start_tick(&pack(5100), &s, clear, off), Hold::Still);
    let sc = pack(6100);
    assert_eq!(f.start_tick(&sc, &s, clear, off), Hold::Start);
    let w = world(100, 0.0);
    f.work(Hold::Start, &sc, &s, &w);
    assert!(f.top_off_running());
    assert!(f.top_off_manual());
    assert_eq!(f.make_now_until, None);
    assert!(f.lines.iter().any(|l| l.contains("(Make ammo now)")));
    let sc = pack(6200);
    let hold = f.start_tick(&sc, &s, clear, off);
    assert_eq!(
        hold,
        Hold::Craft,
        "the run stopped does not stop what the player asked for"
    );
    assert_eq!(f.work(hold, &sc, &s, &w), Some(combine()));
}

#[test]
fn make_ammo_now_gives_up_after_a_minute_without_a_safe_moment() {
    let s = AmmoCraft::default();
    let mut f = Fletcher::default();
    let mut items = plain_pack(20);
    items.push(arrows("Arrow", 40, true));
    assert!(f.ask_make_now(&scene(0, items.clone()), &s, 35.0).1);
    let near = || Facts {
        nearest: Some(12.0),
        ..clear()
    };
    for at in (100..=60_000).step_by(100) {
        f.start_tick(
            &scene(at, items.clone()),
            &s,
            near,
            Some("the run was stopped"),
        );
    }
    assert_eq!(f.make_now_until, None);
    assert!(f
        .lines
        .iter()
        .any(|l| l.starts_with("Make ammo now gave up after 60 s.")));
    assert_eq!(f.stop(ms(61_000)), "Nothing is making ammunition.");
}

#[test]
fn make_ammo_now_says_why_it_cannot_start() {
    let mut f = Fletcher::default();
    let off = AmmoCraft {
        craft: false,
        ..AmmoCraft::default()
    };
    assert_eq!(
        f.ask_make_now(&scene(0, plain_pack(5)), &off, 35.0),
        (
            "Make ammo now can't start because Enable Missile Crafting is off.".into(),
            false
        )
    );
    let s = AmmoCraft::default();
    let mut sc = scene(0, plain_pack(5));
    sc.launcher = None;
    assert_eq!(
        f.ask_make_now(&sc, &s, 35.0),
        (
            "Make ammo now can't start because there is no bow, crossbow or atlatl in hand.".into(),
            false
        )
    );
    let mut full = plain_pack(5);
    full.push(arrows("Arrow", 600, true));
    assert_eq!(
        f.ask_make_now(&scene(0, full), &s, 35.0),
        (
            "Make ammo now has 600 arrows carried, already at Make up to 500, so there is \
             nothing to make."
                .into(),
            true
        )
    );
    assert_eq!(
        f.ask_make_now(&scene(0, vec![arrows("Arrow", 30, true)]), &s, 35.0),
        (
            "Make ammo now has 30 arrows carried, and none can be made now because no heads \
             and shafts for arrows are carried."
                .into(),
            false
        )
    );
    assert!(f.ask_make_now(&scene(0, plain_pack(5)), &s, 35.0).1);
    assert_eq!(f.stop(ms(100)), "Make ammo now was cancelled.");
}

#[test]
fn the_look_line_says_what_is_carried_and_what_the_pack_makes() {
    let mut f = Fletcher::default();
    let s = AmmoCraft::default();
    let mut items = plain_pack(7);
    items.push(arrows("Arrow", 1, true));
    let look = f.look_top_off(&scene(0, items), &s);
    assert_eq!(
        Fletcher::look_line(&look),
        "1 arrow is carried for the launcher in hand, in the quiver and pack. The pack makes \
         Arrow, about 100 a combine, with bundles for 7 combines."
    );
}

#[test]
fn an_empty_slot_makes_more_of_the_kind_it_shot_before_better_ammunition() {
    let pack = || {
        let mut p = plain_pack(5);
        p.push(bundle(12, "Bundle of Greater Arrowheads", 5));
        p.push(arrows("Greater Arrow", 40, false));
        p
    };
    let s = AmmoCraft::default();
    let first = |wanted: &str, fight: bool| {
        let mut f = Fletcher::default();
        let at = |t: u64| Scene {
            kind_wanted: wanted.into(),
            fight,
            ..scene(t, pack())
        };
        let mut out = None;
        for t in 0..20 {
            out = out.or(tick(&mut f, &s, &at(t * 100), None));
        }
        out
    };
    let wield = Out::Wield {
        id: ARROWS,
        name: "Greater Arrow".into(),
    };
    assert_eq!(first("Arrow", false), Some(combine()));
    assert_eq!(first("Arrow", true), Some(wield.clone()), "a fight is on");
    assert_eq!(first("greater arrow", false), Some(wield));
}

#[test]
fn the_universal_quiver_charm_makes_no_ammunition() {
    let mut f = Fletcher::default();
    let sc = Scene {
        quiver: true,
        ..scene(0, plain_pack(5))
    };
    let s = AmmoCraft::default();
    assert_eq!(tick(&mut f, &s, &sc, None), None);
    assert!(!f.crafting());
    let refused = f.start_top_off(&sc, &s, 500, false, "under 100", "");
    assert_eq!(
        refused,
        Err("the Universal Quiver charm is on, so no ammunition is needed".into())
    );
}
