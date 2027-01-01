//! The Rynth looter over a world that answers as a server would, with RynthAi's own cases for
//! whose corpses it loots, its own death corpse and what it salvages.

use pyreal_plugin_api::BotFeature;

use super::{LootFrom, RynthSettings};
use crate::inventory::{Judgement, Mark, NeverSell, Pack, Source, Thing, Verdict};
use crate::sample_loot::{
    add_corpse, bag, corpse, inventory, judged, put, thing, Errands, ME, UST,
};
use crate::{Command, Inventory, LineKind};

mod random;

const CORPSE: u32 = 0x8000_2000;
const SECOND: u32 = 0x8000_2001;
const THIRD: u32 = 0x8000_2002;
const SWORD: u32 = 0x8000_0001;
const RING: u32 = 0x8000_0002;
const CLOAK: u32 = 0x8000_0003;
const GOLD: u32 = 64;

fn with(settings: RynthSettings, inv: Inventory) -> Errands {
    let mut e = Errands::rynth(settings, inv);
    e.switch(BotFeature::Loot, true).expect("allowed");
    e
}

fn errands(inv: Inventory) -> Errands {
    with(RynthSettings::default(), inv)
}

/// A pack with a salvaging tool in it.
fn tooled() -> Inventory {
    let mut inv = inventory(20);
    put(&mut inv, thing(UST, "Ust", ME));
    inv.salvage_tool = Some(UST);
    inv
}

fn taken(e: &Errands) -> Vec<u32> {
    e.commands()
        .iter()
        .filter_map(|c| match c {
            Command::Take { item, .. } | Command::Join { item, .. } => Some(*item),
            _ => None,
        })
        .collect()
}

fn opened(e: &Errands) -> Vec<u32> {
    e.commands()
        .iter()
        .filter_map(|c| match c {
            Command::Use(id) if (CORPSE..=THIRD).contains(id) => Some(*id),
            _ => None,
        })
        .collect()
}

fn salvaged(e: &Errands) -> Vec<Vec<u32>> {
    e.commands()
        .iter()
        .filter_map(|c| match c {
            Command::Salvage(ids) => Some(ids.clone()),
            _ => None,
        })
        .collect()
}

fn notes(e: &Errands) -> Vec<String> {
    e.engine
        .log()
        .lines()
        .filter(|l| l.kind == LineKind::Note)
        .map(|l| l.text.clone())
        .collect()
}

fn keep(id: u32, name: &str, container: u32) -> Thing {
    judged(thing(id, name, container), Verdict::Keep, "Keep it")
}

fn salvage(id: u32, name: &str, container: u32) -> Thing {
    let mut t = judged(thing(id, name, container), Verdict::Salvage, "Salvage it");
    t.extra.material = GOLD;
    t.extra.workmanship = 5.0;
    t
}

/// A corpse whose description names the character as its killer.
fn my_kill(id: u32, name: &str, metres: f32) -> crate::Container {
    crate::Container {
        described: true,
        killer: Some("Me".into()),
        ..corpse(id, name, metres)
    }
}

#[test]
fn an_own_kill_is_opened_looted_by_the_profile_and_left_done() {
    let mut inv = inventory(20);
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge", 5.0),
        vec![keep(SWORD, "Sword", CORPSE), thing(CLOAK, "Cloak", CORPSE)],
    );
    let mut e = errands(inv);
    e.run(60);
    assert_eq!(opened(&e), [CORPSE]);
    assert_eq!(taken(&e), [SWORD]);
    assert!(e.inv.items[&CLOAK].container == CORPSE);
    assert!(
        notes(&e).iter().any(|n| n.contains("Took 1 item")),
        "{:?}",
        notes(&e)
    );
}

/// Corpse Timeout counts from the last item taken: a corpse with many to take is not left half way.
#[test]
fn a_corpse_with_many_items_is_looted_to_the_end_past_the_corpse_timeout() {
    let mut inv = inventory(60);
    let items = (0..40).map(|i| keep(0x5000 + i, "Sword", CORPSE)).collect();
    add_corpse(&mut inv, corpse(CORPSE, "Corpse of Drudge", 1.0), items);
    let settings = RynthSettings {
        corpse_timeout: std::time::Duration::from_secs(2),
        ..RynthSettings::default()
    };
    let mut e = with(settings, inv);
    e.run(300);
    assert_eq!(taken(&e).len(), 40, "{:?}", notes(&e));
}

#[test]
fn a_walk_to_a_corpse_cut_short_goes_again_and_the_corpse_is_not_given_up() {
    let mut inv = inventory(20);
    let mut c = corpse(CORPSE, "Corpse of Drudge", 5.0);
    c.place = Some(crate::Place {
        cell: 0xA9B4_0021,
        x: 65.0,
        y: 60.0,
        z: 0.0,
    });
    add_corpse(&mut inv, c, vec![keep(SWORD, "Sword", CORPSE)]);
    let mut e = errands(inv);
    e.walks_cut = 1;
    e.run(60);
    let walks = e
        .commands()
        .iter()
        .filter(|c| matches!(c, Command::Walk { .. }))
        .count();
    assert_eq!(walks, 2, "{:?}", e.commands());
    assert!(
        !e.commands()
            .iter()
            .any(|c| matches!(c, Command::Walk { drops: true, .. })),
        "never down a ledge for a corpse: {:?}",
        e.commands()
    );
    assert_eq!(opened(&e), [CORPSE], "{:?}", e.commands());
    assert_eq!(taken(&e), [SWORD]);
    assert!(
        !notes(&e).iter().any(|n| n.contains("blocked")),
        "{:?}",
        notes(&e)
    );
}

#[test]
fn with_walk_to_corpse_min_off_a_corpse_is_opened_from_where_the_character_stands() {
    let mut inv = inventory(20);
    let mut c = corpse(CORPSE, "Corpse of Drudge", 5.0);
    c.place = Some(crate::Place {
        cell: 0xA9B4_0021,
        x: 65.0,
        y: 60.0,
        z: 0.0,
    });
    add_corpse(&mut inv, c, vec![keep(SWORD, "Sword", CORPSE)]);
    let mut e = errands(inv);
    option(&mut e, "rynth_walk_to_corpse_min", "off");
    e.run(60);
    assert!(
        !e.commands()
            .iter()
            .any(|c| matches!(c, Command::Walk { .. })),
        "{:?}",
        e.commands()
    );
    assert_eq!(opened(&e), [CORPSE], "{:?}", e.commands());
}

/// A corpse whose walk is cut short by a hurt on the way, then the rest of the looting.
fn hurt_on_the_way(amount: u32, what: &str) -> Errands {
    let mut inv = inventory(20);
    let mut c = corpse(CORPSE, "Corpse of Rampager", 5.0);
    c.place = Some(crate::Place {
        cell: 0xA9B4_0021,
        x: 65.0,
        y: 60.0,
        z: 0.0,
    });
    add_corpse(&mut inv, c, vec![keep(SWORD, "Sword", CORPSE)]);
    let mut e = errands(inv);
    e.walks_cut = 1;
    for _ in 0..60 {
        e.run(1);
        if e.commands()
            .iter()
            .any(|c| matches!(c, Command::Walk { .. }))
        {
            break;
        }
    }
    e.world.obs.hazard_hits = vec![crate::hazard::HazardHit {
        amount,
        what: what.into(),
    }];
    e.run(80);
    e
}

#[test]
fn a_corpse_whose_way_set_off_a_trap_is_left_and_one_past_lava_is_still_looted() {
    let e = hurt_on_the_way(0, "Tusker's Friend");
    let walks = e
        .commands()
        .iter()
        .filter(|c| matches!(c, Command::Walk { .. }))
        .count();
    assert_eq!(walks, 1, "{:?}", e.commands());
    assert!(opened(&e).is_empty(), "{:?}", e.commands());
    assert!(
        notes(&e)
            .iter()
            .any(|n| n.ends_with("after triggering the Tusker's Friend on approach.")),
        "{:?}",
        notes(&e)
    );
    // Lava on the way is walked across, as RynthAi's looter walks straight to the corpse.
    let e = hurt_on_the_way(12, "lava");
    assert_eq!(opened(&e), [CORPSE], "{:?}", e.commands());
    assert_eq!(taken(&e), [SWORD]);
}

#[test]
fn only_the_looted_salvage_is_salvaged_never_what_was_already_carried() {
    let mut inv = tooled();
    put(&mut inv, salvage(0x5000_0100, "Old Goblet", ME));
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge", 5.0),
        vec![
            salvage(SWORD, "Gold Goblet", CORPSE),
            salvage(RING, "Gold Ring", CORPSE),
        ],
    );
    let mut e = errands(inv);
    e.run(80);
    assert_eq!(salvaged(&e), [vec![SWORD, RING]], "one batch");
    assert!(e.inv.items.contains_key(&0x5000_0100));
}

#[test]
fn worn_retained_foolproof_and_kept_items_are_not_salvaged() {
    let mut inv = tooled();
    let mut retained = salvage(SWORD, "Retained Sword", CORPSE);
    retained.extra.retained = true;
    let mut listed = salvage(CORPSE + 100, "Listed Blade", CORPSE);
    listed.extra.listed = true;
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge", 5.0),
        vec![
            retained,
            salvage(RING, "Foolproof Aquamarine", CORPSE),
            salvage(CLOAK, "Salvage (20)", CORPSE),
            listed,
        ],
    );
    let mut e = errands(inv);
    e.run(80);
    assert_eq!(taken(&e).len(), 4);
    assert!(salvaged(&e).is_empty(), "{:?}", salvaged(&e));
}

/// A server's crafting item of the salvage type, which no tool breaks down.
#[test]
fn a_tinkering_material_that_is_no_bag_never_goes_to_the_salvaging_tool() {
    let mut inv = tooled();
    let mut hammer = salvage(SWORD, "Tourmaline Hammer", CORPSE);
    hammer.bag = Some(crate::inventory::Bag {
        material: GOLD,
        workmanship: 5.0,
        units: 0,
    });
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge", 5.0),
        vec![hammer, salvage(RING, "Gold Ring", CORPSE)],
    );
    let mut e = errands(inv);
    e.run(80);
    assert_eq!(salvaged(&e), [vec![RING]]);
    assert!(e.inv.items.contains_key(&SWORD));
}

#[test]
fn without_a_salvaging_tool_salvage_stays_on_the_corpse() {
    let mut inv = inventory(20);
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge", 5.0),
        vec![salvage(SWORD, "Gold Goblet", CORPSE)],
    );
    let mut e = errands(inv);
    e.run(60);
    assert!(taken(&e).is_empty());
    assert!(notes(&e).iter().any(|n| n.contains("no salvaging tool")));
}

#[test]
fn with_loot_salvage_without_a_ust_salvage_is_taken_and_kept_in_the_pack() {
    let mut inv = inventory(20);
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge", 5.0),
        vec![salvage(SWORD, "Gold Goblet", CORPSE)],
    );
    let mut e = errands(inv);
    option(&mut e, "rynth_loot_salvage_without_ust", "on");
    e.run(60);
    assert_eq!(taken(&e), [SWORD]);
    assert!(salvaged(&e).is_empty());
    assert!(!notes(&e).iter().any(|n| n.contains("no salvaging tool")));
}

#[test]
fn part_full_bags_of_one_material_are_combined_and_others_left() {
    let mut inv = tooled();
    put(&mut inv, bag(0x5000_0201, GOLD, 5.0, 30));
    put(&mut inv, bag(0x5000_0202, GOLD, 8.0, 40));
    put(&mut inv, bag(0x5000_0203, 61, 5.0, 40));
    put(&mut inv, bag(0x5000_0204, GOLD, 5.0, 100));
    let mut e = errands(inv);
    e.run(60);
    // With no ranges in the profile, a material's bags go together whatever their workmanship.
    assert_eq!(salvaged(&e).first(), Some(&vec![0x5000_0201, 0x5000_0202]));
    assert!(e.inv.items.contains_key(&0x5000_0203));
    assert!(e.inv.items.contains_key(&0x5000_0204));
}

#[test]
fn bags_are_not_combined_across_the_profiles_workmanship_ranges() {
    let mut inv = tooled();
    inv.combine = Some(crate::loot::Combine::default());
    put(&mut inv, bag(0x5000_0201, GOLD, 5.0, 30));
    put(&mut inv, bag(0x5000_0202, GOLD, 8.0, 40));
    let mut e = errands(inv);
    e.run(60);
    assert!(salvaged(&e).is_empty());
}

#[test]
fn a_part_full_bag_of_the_material_goes_in_with_the_items() {
    let mut inv = tooled();
    put(&mut inv, bag(0x5000_0201, GOLD, 5.0, 30));
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge", 5.0),
        vec![salvage(SWORD, "Gold Goblet", CORPSE)],
    );
    let mut e = errands(inv);
    e.run(100);
    assert_eq!(
        salvaged(&e).first(),
        Some(&vec![SWORD, 0x5000_0201]),
        "{:?} {:?}",
        e.commands(),
        notes(&e)
    );
}

#[test]
fn an_item_of_no_material_is_never_sent_to_salvage() {
    let mut inv = tooled();
    let mut kit = salvage(RING, "Gifted Healing Kit", CORPSE);
    kit.extra.material = 0;
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge", 5.0),
        vec![salvage(SWORD, "Gold Goblet", CORPSE), kit],
    );
    let mut e = errands(inv);
    e.run(200);
    assert_eq!(salvaged(&e), [vec![SWORD]], "{:?}", notes(&e));
    assert!(notes(&e).iter().any(|n| n.contains("has no material")));
    assert!(e.inv.items.contains_key(&RING));
}

#[test]
fn an_item_or_bag_in_a_trade_or_on_the_sell_list_is_not_salvaged_until_it_is_free() {
    let mut inv = tooled();
    put(&mut inv, bag(0x5000_0201, GOLD, 5.0, 30));
    put(&mut inv, bag(0x5000_0202, GOLD, 5.0, 40));
    put(&mut inv, bag(0x5000_0203, GOLD, 5.0, 20));
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge", 5.0),
        vec![
            salvage(SWORD, "Gold Goblet", CORPSE),
            salvage(RING, "Gold Ring", CORPSE),
        ],
    );
    inv.held = [SWORD, 0x5000_0202, 0x5000_0203].into();
    let mut e = errands(inv);
    e.run(400);
    let sent: Vec<u32> = salvaged(&e).concat();
    assert_eq!(sent, [RING, 0x5000_0201], "{:?}", notes(&e));
    // Meanwhile it takes no turn.
    let turns = e
        .engine
        .log()
        .lines()
        .filter(|l| l.text.contains("waiting for salvage"))
        .count();
    assert!(turns <= 2, "it took {turns} turns");
    e.inv.held.clear();
    e.run(100);
    assert!(salvaged(&e).concat().contains(&SWORD), "{:?}", notes(&e));
}

#[test]
fn loot_is_not_joined_to_a_stack_in_a_trade() {
    let mut inv = inventory(20);
    put(&mut inv, part_stack(PEA, 90));
    let peas = part_stack(PEA + 1, 5);
    inv.held = [PEA].into();
    assert_eq!(
        inv.room_for(&peas),
        inv.packs
            .first()
            .map(|p| crate::inventory::Room::Pack(p.id))
    );
}

fn killed_by(mut c: crate::Container, source: Source, killer: &str) -> crate::Container {
    c.source = source;
    c.killer = Some(killer.to_owned());
    c.described = true;
    c
}

#[test]
fn loot_from_decides_whose_corpses_are_opened() {
    let inv = || {
        let mut inv = inventory(20);
        for (id, source, killer) in [
            (CORPSE, Source::Other, "Stranger"),
            (SECOND, Source::Fellow, "Friend"),
            (THIRD, Source::Own, "Me"),
        ] {
            add_corpse(
                &mut inv,
                killed_by(corpse(id, "Corpse of Drudge", 5.0), source, killer),
                Vec::new(),
            );
        }
        inv
    };
    for (from, expected) in [
        (LootFrom::MyKills, vec![THIRD]),
        (LootFrom::Fellowship, vec![SECOND, THIRD]),
        (LootFrom::AllCorpses, vec![CORPSE, SECOND, THIRD]),
    ] {
        let mut e = with(
            RynthSettings {
                loot_from: from,
                ..RynthSettings::default()
            },
            inv(),
        );
        e.run(120);
        assert_eq!(opened(&e), expected, "{from:?}");
    }
}

#[test]
fn another_players_corpse_is_never_opened_or_read_and_ones_own_still_is() {
    const FOURTH: u32 = THIRD + 1;
    for from in [
        LootFrom::MyKills,
        LootFrom::Fellowship,
        LootFrom::AllCorpses,
    ] {
        let mut inv = inventory(20);
        // Killed by the character, by a monster, and not described yet.
        let mine = killed_by(corpse(CORPSE, "Corpse of Vessa", 1.0), Source::Player, "Me");
        let monsters = killed_by(
            corpse(SECOND, "Corpse of Vessa", 2.0),
            Source::Player,
            "Drudge Skulker",
        );
        let mut unread = corpse(THIRD, "Corpse of Vessa", 3.0);
        (unread.source, unread.described) = (Source::Player, false);
        for c in [mine, monsters, unread] {
            let sword = keep(c.id + 0x100, "Sword", c.id);
            add_corpse(&mut inv, c, vec![sword]);
        }
        let own = killed_by(
            corpse(FOURTH, "Corpse of Me", 5.0),
            Source::Mine,
            "Drudge Skulker",
        );
        add_corpse(&mut inv, own, vec![keep(SWORD, "Sword", FOURTH)]);
        let mut e = with(
            RynthSettings {
                loot_from: from,
                ..RynthSettings::default()
            },
            inv,
        );
        e.run(300);
        assert!(opened(&e).is_empty(), "{from:?} {:?}", notes(&e));
        assert_eq!(taken(&e), [SWORD], "{from:?} {:?}", notes(&e));
        assert!(
            !e.commands()
                .iter()
                .any(|c| matches!(c, Command::Appraise(id) if *id != FOURTH)),
            "{from:?}"
        );
    }
}

#[test]
fn a_corpse_the_server_gives_no_right_to_is_left_after_one_try() {
    let no_right = "You do not yet have the right to loot the Corpse of Drudge.";
    let rare = "You may not loot the Corpse of Drudge because the Corpse of Drudge has generated a rare item.";
    for (from, line, opens) in [
        (LootFrom::MyKills, no_right, 1),
        (LootFrom::Fellowship, rare, 1),
        // Anyone may loot it once its killer has, or it is half gone.
        (LootFrom::AllCorpses, no_right, 3),
    ] {
        let mut inv = inventory(20);
        // Its description names no killer.
        let mut c = corpse(CORPSE, "Corpse of Drudge", 3.0);
        c.source = Source::Other;
        c.described = true;
        add_corpse(&mut inv, c, vec![keep(SWORD, "Sword", CORPSE)]);
        let mut e = with(
            RynthSettings {
                loot_from: from,
                ..RynthSettings::default()
            },
            inv,
        );
        e.kept_shut.push((CORPSE, line.to_owned()));
        e.run(1500);
        assert_eq!(opened(&e).len(), opens, "{from:?} {:?}", notes(&e));
    }
}

#[test]
fn a_fellow_who_does_not_share_loot_is_learned_from_one_corpse() {
    let mut inv = inventory(20);
    for id in [CORPSE, SECOND] {
        let c = killed_by(
            corpse(id, "Corpse of Drudge", 5.0),
            Source::Fellow,
            "Friend",
        );
        add_corpse(&mut inv, c, Vec::new());
    }
    let mut e = with(
        RynthSettings {
            loot_from: LootFrom::Fellowship,
            ..RynthSettings::default()
        },
        inv,
    );
    let line = "You do not yet have the right to loot the Corpse of Drudge.";
    e.kept_shut
        .extend([(CORPSE, line.to_owned()), (SECOND, line.to_owned())]);
    e.run(200);
    assert_eq!(opened(&e), [CORPSE], "{:?}", notes(&e));
    e.kept_shut.clear();
    e.said
        .push("Friend has given you permission to loot his or her kills.".into());
    e.run(50);
    assert_eq!(opened(&e), [CORPSE, SECOND], "{:?}", notes(&e));
}

#[test]
fn a_corpse_whose_killer_is_not_known_is_asked_about_beside_the_turn() {
    use crate::activity::{Activity, View};
    let mut inv = inventory(20);
    let mut c = corpse(CORPSE, "Corpse of Olthoi Slayer", 4.0);
    c.source = Source::Other;
    add_corpse(&mut inv, c, Vec::new());
    let obs = crate::Observation {
        inventory: Some(std::sync::Arc::new(inv)),
        ..crate::Observation::default()
    };
    let view = View {
        now: std::time::Duration::from_secs(100),
        world: &obs,
    };
    let mut loot = super::RynthLoot::default();
    // Not a turn of its own: the route walks on while the description comes.
    assert!(Activity::<Command>::want(&mut loot, &view).is_none());
    let asked = Activity::<Command>::aside(&mut loot, &view).expect("asked about");
    assert!(
        matches!(
            asked.body,
            crate::action::Body::Command(Command::Appraise(CORPSE))
        ),
        "{asked:?}"
    );
    assert!(
        Activity::<Command>::aside(&mut loot, &view).is_none(),
        "asked once"
    );
    assert!(Activity::<Command>::want(&mut loot, &view).is_none());
}

#[test]
fn a_description_that_never_came_is_asked_for_again_while_the_corpse_is_claimed() {
    let mut inv = inventory(20);
    let mut c = corpse(CORPSE, "Corpse of Drudge", 3.0);
    c.source = Source::Other;
    add_corpse(&mut inv, c, Vec::new());
    let mut e = errands(inv);
    e.silent.push(CORPSE);
    e.run(120);
    let asked = e
        .commands()
        .iter()
        .filter(|c| **c == Command::Appraise(CORPSE))
        .count();
    assert_eq!(asked, 3);
}

#[test]
fn corpses_by_a_trap_are_left_as_such_and_the_next_one_looted_at_once() {
    let mut inv = inventory(20);
    let trapped = [CORPSE, SECOND, THIRD];
    for id in trapped {
        add_corpse(&mut inv, corpse(id, "Corpse of Drudge", 2.0), Vec::new());
    }
    add_corpse(
        &mut inv,
        corpse(0x8000_2003, "Corpse of Banderling", 5.0),
        vec![keep(SWORD, "Sword", 0x8000_2003)],
    );
    let mut e = errands(inv);
    e.refuse
        .extend(trapped.map(|id| (id, "it is near a trap".to_owned())));
    e.run(150);
    assert_eq!(taken(&e), [SWORD], "{:?}", notes(&e));
    assert!(notes(&e)
        .iter()
        .any(|n| n.contains("failed because it is near a trap")));
}

#[test]
fn a_corpse_out_of_range_is_left_alone() {
    let mut inv = inventory(20);
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge", 12.0),
        Vec::new(),
    );
    let mut e = errands(inv);
    e.run(40);
    assert!(opened(&e).is_empty());
}

#[test]
fn camps_loot_reach_leaves_corpses_and_ground_items_far_from_the_spot() {
    let spot = crate::sample_combat::HERE;
    let off = |x: f32| {
        Some(crate::Place {
            x: spot.x + x,
            ..spot
        })
    };
    let look = |leash| {
        let mut inv = inventory(20);
        for (id, x) in [(CORPSE, 9.0), (SECOND, 4.0)] {
            let mut c = corpse(id, "Corpse of Drudge", 3.0);
            c.place = off(x);
            add_corpse(&mut inv, c, Vec::new());
        }
        for (id, x) in [(LYING, 9.0), (LYING + 1, 4.0)] {
            lies(&mut inv, keep(id, "Sword", 0), 3.0, true);
            inv.ground.last_mut().expect("it lies there").place = off(x);
        }
        inv.leash = leash;
        let settings = RynthSettings {
            ground_loot: true,
            ..RynthSettings::default()
        };
        let mut e = with(settings, inv);
        e.run(200);
        (opened(&e), taken(&e))
    };
    let (mut corpses, mut ground) = look(None);
    corpses.sort_unstable();
    corpses.dedup();
    ground.sort_unstable();
    assert_eq!(corpses, [CORPSE, SECOND]);
    assert_eq!(ground, [LYING, LYING + 1]);
    let (corpses, ground) = look(Some((spot, 6.0)));
    assert!(!corpses.is_empty() && corpses.iter().all(|c| *c == SECOND));
    assert_eq!(ground, [LYING + 1]);
}

#[test]
fn the_own_death_corpse_is_taken_back_whole_and_nothing_of_it_salvaged() {
    let mut inv = tooled();
    let mut mine = corpse(CORPSE, "Corpse of Me", 5.0);
    mine.source = Source::Mine;
    // An ordinary corpse nearer: the character's own goes first.
    add_corpse(
        &mut inv,
        corpse(SECOND, "Corpse of Drudge", 2.0),
        Vec::new(),
    );
    add_corpse(
        &mut inv,
        mine,
        vec![
            thing(SWORD, "Sword", CORPSE),
            salvage(RING, "Gold Ring", CORPSE),
        ],
    );
    let mut e = errands(inv);
    e.run(100);
    assert_eq!(opened(&e).first(), Some(&CORPSE));
    assert_eq!(taken(&e), [SWORD, RING]);
    assert!(salvaged(&e).is_empty());
}

/// Auto-Combat with nothing it will fight.
struct PassesOver;

impl crate::Activity<Command> for PassesOver {
    fn id(&self) -> &str {
        "combat"
    }
    fn name(&self) -> &str {
        "Auto-Combat"
    }
    fn priority(&self) -> crate::Priority {
        crate::Priority::Combat
    }
    fn feature(&self) -> Option<BotFeature> {
        Some(BotFeature::Combat)
    }
    fn monster_range(&self) -> Option<f32> {
        Some(20.0)
    }
    fn want(&mut self, _: &crate::View<'_>) -> Option<crate::Want> {
        None
    }
    fn next(&mut self, _: &crate::View<'_>, _: &mut crate::Budget<'_>) -> crate::Step<Command> {
        crate::Step::Done(String::new())
    }
    fn answered(&mut self, _: &crate::Answer, _: &crate::View<'_>) -> crate::After {
        crate::After::More
    }
}

#[test]
fn the_own_death_corpse_is_emptied_under_the_blows_of_a_monster_nothing_fights() {
    const DRUDGE: u32 = 0x8000_5000;
    for own in [false, true] {
        let mut inv = inventory(20);
        let mut c = corpse(CORPSE, "Corpse of Me", 5.0);
        c.described = true;
        if own {
            c.source = Source::Mine;
        }
        add_corpse(&mut inv, c, vec![keep(SWORD, "Sword", CORPSE)]);
        let mut e = errands(inv);
        e.engine.add(Box::new(PassesOver));
        e.switch(BotFeature::Combat, true).expect("allowed");
        e.world.obs.field = Some(std::sync::Arc::new(crate::combat::Field {
            monsters: vec![crate::sample_combat::monster(DRUDGE, "Drudge", 2.0)],
            ..crate::combat::Field::default()
        }));
        for _ in 0..10 {
            e.world.obs.combat = vec![pyreal_plugin_api::CombatEvent::Evaded {
                side: pyreal_plugin_api::combat::Side::Taken,
                other: Some(DRUDGE),
                name: "Drudge".into(),
            }];
            e.run(1);
            e.world.obs.combat.clear();
            e.run(19);
        }
        let want: &[u32] = if own { &[SWORD] } else { &[] };
        assert_eq!(taken(&e), want, "{:?}", e.commands());
    }
}

#[test]
fn the_blows_of_a_monster_that_died_hold_no_looting_and_those_of_a_living_one_do() {
    use pyreal_plugin_api::combat::{CombatEvent, Side};
    const DRUDGE: u32 = 0x8000_5000;
    const RAT: u32 = 0x8000_5001;
    let blow = |other: Option<u32>, name: &str| CombatEvent::Evaded {
        side: Side::Taken,
        other,
        name: name.into(),
    };
    let killed = || CombatEvent::Kill {
        id: DRUDGE,
        name: "Drudge".into(),
        own: true,
    };
    let looted_at_once = |events: Vec<CombatEvent>| {
        let mut inv = inventory(20);
        add_corpse(
            &mut inv,
            corpse(CORPSE, "Corpse of Drudge", 2.0),
            vec![keep(SWORD, "Sword", CORPSE)],
        );
        let mut e = errands(inv);
        e.world.obs.combat = events;
        e.run(1);
        e.world.obs.combat.clear();
        e.run(30);
        !opened(&e).is_empty()
    };
    assert!(looted_at_once(vec![blow(Some(DRUDGE), "Drudge"), killed()]));
    assert!(looted_at_once(vec![blow(None, "Drudge"), killed()]));
    // A last blow that lands after the death.
    assert!(looted_at_once(vec![killed(), blow(Some(DRUDGE), "Drudge")]));
    assert!(looted_at_once(vec![killed(), blow(None, "Drudge")]));
    assert!(!looted_at_once(vec![killed(), blow(None, "Rat")]));
    assert!(!looted_at_once(vec![blow(Some(DRUDGE), "Drudge")]));
    assert!(!looted_at_once(vec![
        blow(Some(DRUDGE), "Drudge"),
        blow(Some(RAT), "Rat"),
        killed()
    ]));
}

#[test]
fn a_rare_corpse_goes_first_and_a_rare_is_taken_into_the_kept_slots() {
    let mut inv = inventory(20);
    inv.packs = vec![Pack {
        id: ME,
        slots: 1,
        used: 0,
    }];
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge", 2.0),
        vec![keep(SWORD, "Sword", CORPSE)],
    );
    let mut rare_corpse = corpse(SECOND, "Corpse of Olthoi", 5.0);
    rare_corpse.rare = true;
    rare_corpse.described = true;
    let mut rare = thing(RING, "Hunter's Crystal", SECOND);
    rare.extra.rare = true;
    rare.never_sell = Some(NeverSell::Rare);
    add_corpse(&mut inv, rare_corpse, vec![rare]);
    let mut e = errands(inv);
    e.run(80);
    assert_eq!(opened(&e), [SECOND], "no room for an ordinary corpse");
    assert_eq!(taken(&e), [RING]);
}

#[test]
fn marks_decide_before_the_profile() {
    let mut inv = inventory(20);
    let mut wanted = thing(SWORD, "Sword", CORPSE);
    wanted.mark = Some(Mark::Keep);
    let mut junk = keep(RING, "Ring", CORPSE);
    junk.mark = Some(Mark::Junk);
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge", 5.0),
        vec![wanted, junk],
    );
    let mut e = errands(inv);
    e.run(60);
    assert_eq!(taken(&e), [SWORD]);
}

#[test]
fn each_pickup_and_its_rule_are_chat_messages_lines() {
    use crate::activity::Routine;
    let mut inv = inventory(20);
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge", 5.0),
        vec![judged(
            thing(SWORD, "Prismatic Taper", CORPSE),
            Verdict::Keep,
            "Tapers",
        )],
    );
    let mut e = errands(inv);
    e.run(80);
    assert_eq!(taken(&e), [SWORD]);
    let lines = e.engine.take_routine();
    assert!(
        lines.contains(&(
            Routine::LootRule,
            "Loot rule: Prismatic Taper -> [Keep] Tapers".to_owned()
        )),
        "{lines:?}"
    );
    assert!(
        lines.contains(&(
            Routine::LootPickup,
            "Looted [Keep] Prismatic Taper".to_owned()
        )),
        "{lines:?}"
    );
}

#[test]
fn keep_up_to_counts_the_items_that_meet_the_rule() {
    let mut inv = inventory(20);
    let mut carried = thing(0x5000_0100, "Prismatic Taper", ME);
    carried.judged = Some(Judgement {
        counts_for: vec!["Tapers".to_owned()],
        ..Judgement::new(Verdict::Keep, Some("Something else".to_owned()))
    });
    put(&mut inv, carried);
    let item = |id| {
        judged(
            thing(id, "Prismatic Taper", CORPSE),
            Verdict::KeepUpTo(2),
            "Tapers",
        )
    };
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge", 5.0),
        vec![item(SWORD), item(RING)],
    );
    let mut e = errands(inv);
    e.run(80);
    assert_eq!(taken(&e), [SWORD]);
}

#[test]
fn a_corpse_left_at_a_keep_up_to_count_says_so() {
    let mut inv = inventory(20);
    let glyph = |id, name, to| judged(thing(id, name, to), Verdict::KeepUpTo(50), "Components");
    let mut had = glyph(0x5000_0100, "Quill of Infliction", ME);
    had.stack = 50;
    if let Some(j) = had.judged.as_mut() {
        j.counts_for = vec!["Components".to_owned()];
    }
    put(&mut inv, had);
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge", 5.0),
        vec![glyph(SWORD, "Glyph of Creature Enchantment", CORPSE)],
    );
    let mut e = errands(inv);
    e.run(80);
    assert!(taken(&e).is_empty());
    let said = notes(&e);
    for line in [
        "Keep # \"Components\" has 50 of 50 in your packs, so Glyph of Creature Enchantment is left.",
        "Nothing in the Corpse of Drudge (#1) was taken. You already have enough of 1 item in it.",
    ] {
        let times = said.iter().filter(|n| n.contains(line)).count();
        assert_eq!(times, 1, "{line}: {said:?}");
    }
    assert!(!said.iter().any(|n| n.contains("was wanted")), "{said:?}");
}

#[test]
fn keep_up_to_leaves_out_a_stack_only_the_whole_of_which_meets_the_rule() {
    let mut inv = inventory(20);
    let pricey = |id, to| judged(thing(id, "Pyreal", to), Verdict::KeepUpTo(5), "Pricey");
    let mut stack = pricey(0x5000_0100, ME);
    stack.stack = 25_000;
    if let Some(j) = stack.judged.as_mut() {
        j.counts_for.clear();
    }
    put(&mut inv, stack);
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge", 5.0),
        vec![pricey(SWORD, CORPSE)],
    );
    let mut e = errands(inv);
    e.run(80);
    assert_eq!(taken(&e), [SWORD]);
}

#[test]
fn keep_up_to_waits_for_the_pack_to_be_judged() {
    let mut inv = inventory(20);
    let taper = |id, to| {
        judged(
            thing(id, "Prismatic Taper", to),
            Verdict::KeepUpTo(1),
            "Tapers",
        )
    };
    let mut had = taper(0x5000_0100, ME);
    let judgement = had.judged.take();
    put(&mut inv, had);
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge", 5.0),
        vec![taper(SWORD, CORPSE)],
    );
    let mut e = errands(inv);
    e.run(20);
    assert!(taken(&e).is_empty(), "one may be carried already");
    if let Some(t) = e.inv.items.get_mut(&0x5000_0100) {
        t.judged = judgement;
    }
    e.run(60);
    assert!(taken(&e).is_empty(), "one is");
}

#[test]
fn keep_per_day_counts_the_pickups_in_its_window_not_the_pack() {
    let mut inv = inventory(20);
    let item = |id| {
        let mut t = judged(
            thing(id, "Treasure Map", CORPSE),
            Verdict::KeepUpTo(2),
            "Maps",
        );
        if let Some(j) = t.judged.as_mut() {
            j.per_day = Some(("Maps".to_owned(), 24));
        }
        t
    };
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge", 5.0),
        vec![item(SWORD), item(RING)],
    );
    let loot = super::RynthLoot::default();
    let store = loot.per_day_shared();
    // One was picked up an hour ago and has since been used: it still counts.
    let now = 1_796_040_000_000;
    store.lock().unwrap().record("Maps", 1, now - 3_600_000);
    let mut e = crate::sample_loot::Errands::looter(loot, inv);
    e.switch(BotFeature::Loot, true).expect("allowed");
    e.run(80);
    assert_eq!(taken(&e), [SWORD]);
    assert_eq!(store.lock().unwrap().count("maps", 24, now + 60_000), 2);
    assert!(
        notes(&e)
            .iter()
            .any(|n| n.contains("2 of 2 picked up in the last 24 h") && n.contains("is left")),
        "{:?}",
        notes(&e)
    );
}

#[test]
fn an_item_the_rule_cannot_decide_is_appraised_and_then_left_with_a_line() {
    let mut inv = inventory(20);
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge", 5.0),
        vec![judged(
            thing(SWORD, "Wand", CORPSE),
            Verdict::Appraise,
            "Wands",
        )],
    );
    let mut e = errands(inv);
    e.run(200);
    assert!(e.commands().contains(&Command::AppraiseAll(vec![SWORD])));
    assert!(taken(&e).is_empty());
    assert!(
        notes(&e).iter().any(|n| n.contains("appraisal never came")),
        "{:?}",
        notes(&e)
    );
}

/// As RynthAi does: one step asks about them all, and what needs no answer goes meanwhile.
#[test]
fn a_corpses_items_are_asked_about_at_once_and_decided_ones_taken_while_the_answers_come() {
    let mut inv = inventory(20);
    let unsure = |id, name: &str| judged(thing(id, name, CORPSE), Verdict::Appraise, "Wands");
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge", 5.0),
        vec![
            unsure(SWORD, "Wand"),
            keep(RING, "Ring", CORPSE),
            unsure(OLD, "Orb"),
        ],
    );
    let mut e = errands(inv);
    e.silent = vec![SWORD, OLD];
    e.run(30);
    let asks: Vec<Vec<u32>> = e
        .commands()
        .iter()
        .filter_map(|c| match c {
            Command::AppraiseAll(ids) => Some(ids.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(asks, [vec![SWORD, OLD]], "{:?}", e.commands());
    assert_eq!(taken(&e), [RING], "{:?}", e.commands());
    // The unanswered are asked about again, together.
    e.run(20);
    let again = Command::AppraiseAll(vec![SWORD, OLD]);
    let twice = e.commands().iter().filter(|c| **c == again).count();
    assert_eq!(twice, 2, "{:?}", e.commands());
}

#[test]
fn a_quest_refusal_drops_the_item_at_once_and_another_refusal_after_three_tries() {
    let mut inv = inventory(20);
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge", 5.0),
        vec![keep(SWORD, "Token", CORPSE), keep(RING, "Ring", CORPSE)],
    );
    let mut e = errands(inv);
    e.refuse = vec![
        (
            SWORD,
            "You have solved this quest too recently (0x043E)".into(),
        ),
        (RING, "failed".into()),
    ];
    e.run(120);
    let sent = |id| taken(&e).iter().filter(|t| **t == id).count();
    assert_eq!(sent(SWORD), 1);
    assert_eq!(sent(RING), 3);
    assert_eq!(
        notes(&e).iter().filter(|n| n.contains("Left the")).count(),
        2
    );
}

#[test]
fn a_scroll_of_a_spell_to_learn_is_taken_once_and_read() {
    let mut inv = inventory(20);
    let scroll = |id| {
        let mut t = thing(id, "Scroll of Strength Self I", CORPSE);
        t.learn = Some(2);
        t
    };
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge", 5.0),
        vec![scroll(SWORD), scroll(RING)],
    );
    let mut e = errands(inv);
    e.run(100);
    assert_eq!(taken(&e), [SWORD]);
    assert!(e.commands().contains(&Command::Use(SWORD)));
    assert!(!e.inv.items.contains_key(&SWORD));
}

#[test]
fn a_scroll_the_server_was_too_busy_to_read_is_read_later() {
    let mut inv = inventory(20);
    let mut t = thing(SWORD, "Scroll of Strength Self I", ME);
    t.learn = Some(2);
    put(&mut inv, t);
    let mut e = errands(inv);
    e.refuse
        .push((SWORD, "You're too busy! (0x001D)".to_owned()));
    e.run(150);
    let reads = e.commands().len();
    assert!((3..=6).contains(&reads), "3 s apart: {reads}");
    e.refuse.clear();
    e.run(50);
    assert!(!e.inv.items.contains_key(&SWORD), "{:?}", notes(&e));
}

#[test]
fn a_read_answered_with_a_too_busy_line_is_sent_again() {
    let mut inv = inventory(20);
    let mut t = thing(SWORD, "Scroll of Strength Self I", ME);
    t.learn = Some(2);
    put(&mut inv, t);
    let mut e = errands(inv);
    e.kept_shut.push((SWORD, "You're too busy!".to_owned()));
    e.run(150);
    let reads = e.commands().len();
    assert!((3..=6).contains(&reads), "3 s apart: {reads}");
    e.kept_shut.clear();
    e.run(50);
    assert!(!e.inv.items.contains_key(&SWORD), "{:?}", notes(&e));
}

#[test]
fn a_scroll_a_slow_server_is_still_reading_is_not_given_up() {
    let mut inv = inventory(20);
    let mut t = thing(SWORD, "Scroll of Strength Self I", ME);
    t.learn = Some(2);
    put(&mut inv, t);
    let mut e = errands(inv);
    e.silent.push(SWORD);
    while e.commands().len() < 2 {
        e.run(1);
    }
    // The second read is answered with nothing after 20 s, and lands 4 s later.
    e.run(120);
    assert!(
        !notes(&e).iter().any(|n| n.contains("could not be read")),
        "{:?}",
        notes(&e)
    );
    e.inv.items.remove(&SWORD);
    e.run(10);
    assert!(
        notes(&e).iter().any(|n| n.contains("Read the Scroll")),
        "{:?}",
        notes(&e)
    );
}

#[test]
fn only_an_open_chest_is_looted() {
    let mut inv = inventory(20);
    let mut shut = corpse(CORPSE, "Chest", 3.0);
    shut.source = Source::Chest;
    add_corpse(&mut inv, shut, vec![keep(SWORD, "Sword", CORPSE)]);
    let mut open = corpse(SECOND, "Runed Chest", 3.0);
    open.source = Source::Chest;
    open.open = true;
    add_corpse(&mut inv, open, vec![keep(RING, "Ring", SECOND)]);
    let mut e = errands(inv);
    e.run(80);
    assert!(opened(&e).is_empty());
    assert_eq!(taken(&e), [RING]);
}

#[test]
fn the_open_chest_being_looted_is_shown_until_it_is_done_and_no_corpse_is() {
    for source in [Source::Chest, Source::Own] {
        let mut inv = inventory(20);
        let mut open = corpse(CORPSE, "Runed Chest", 3.0);
        open.source = source;
        open.open = true;
        add_corpse(&mut inv, open, vec![keep(RING, "Ring", CORPSE)]);
        let mut looter = super::RynthLoot::new(RynthSettings::default());
        looter.settings.walk_to_corpse_min = false;
        let shown = looter.chest_shown();
        looter.claim(&inv.containers[0]);
        let looting = || shown.lock().expect("shown").looting;
        looter.show_looting(&inv, true);
        assert_eq!(looting(), (source == Source::Chest).then_some(CORPSE));
        // The run paused, the chest shut, and the looter reset each let it go.
        looter.show_looting(&inv, false);
        assert_eq!(looting(), None);
        looter.show_looting(&inv, true);
        inv.containers[0].open = false;
        looter.show_looting(&inv, true);
        assert_eq!(looting(), None);
        inv.containers[0].open = true;
        looter.show_looting(&inv, true);
        crate::activity::Activity::<Command>::reset(&mut looter);
        assert_eq!(looting(), None);
    }
}

#[test]
fn a_corpse_that_never_opens_is_given_up_and_the_next_one_looted() {
    let mut inv = inventory(20);
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge", 2.0),
        Vec::new(),
    );
    add_corpse(
        &mut inv,
        corpse(SECOND, "Corpse of Banderling", 5.0),
        vec![keep(SWORD, "Sword", SECOND)],
    );
    let mut e = errands(inv);
    e.refuse = vec![(CORPSE, "You can't open that (0x0036)".into())];
    e.run(150);
    assert_eq!(taken(&e), [SWORD]);
    assert!(
        notes(&e)
            .iter()
            .any(|n| n.contains("Retrying in 30 seconds")),
        "{:?}",
        notes(&e)
    );
}

#[test]
fn the_looter_takes_only_its_own_options_while_it_runs() {
    let mut inv = inventory(20);
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge", 5.0),
        vec![keep(SWORD, "Sword", CORPSE)],
    );
    let mut e = errands(inv);
    let set = |e: &mut Errands, key, value| e.engine.set_option(BotFeature::Loot, key, value);
    set(&mut e, "rynth_boost", "yes").expect("the looter's own");
    // There is one looter now: nothing picks another.
    assert!(set(&mut e, "looter", "pyreal").is_err());
    assert!(set(&mut e, "tidy", "no").is_err());
    assert!(set(&mut e, "rynth_nothing", "yes").is_err());
    e.run(60);
    assert_eq!(taken(&e), [SWORD]);
}

#[test]
fn settings_take_rynthais_ranges() {
    let mut s = RynthSettings::default();
    for key in super::KEYS {
        let value = match key {
            "rynth_loot_from" => "fellowship",
            "rynth_loot_mode" => "rares",
            "rynth_walk_to_corpse_min" => "yes",
            k if ["_ms", "_yards", "_seconds", "_min", "_keep"]
                .iter()
                .any(|end| k.ends_with(end)) =>
            {
                "1000000"
            }
            _ => "yes",
        };
        s.set(key, value).expect(key);
    }
    assert_eq!(s.loot_from, LootFrom::Fellowship);
    assert!(s.range_min() <= s.range_max());
    assert!(s.set("rynth_open_retry_ms", "soon").is_err());
}

#[test]
fn a_filling_pack_keeps_two_slots_for_weapon_swaps() {
    let mut inv = inventory(20);
    inv.packs = vec![Pack {
        id: ME,
        slots: 4,
        used: 0,
    }];
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge", 5.0),
        vec![keep(SWORD, "Sword", CORPSE), keep(RING, "Ring", CORPSE)],
    );
    let mut e = errands(inv);
    e.run(80);
    assert_eq!(taken(&e), [SWORD, RING]);
    assert_eq!(e.inv.free_slots(), 2, "one for each hand");

    let mut inv = e.inv.clone();
    add_corpse(
        &mut inv,
        corpse(SECOND, "Corpse of Drudge", 5.0),
        vec![keep(CLOAK, "Cloak", SECOND)],
    );
    let mut e = errands(inv);
    e.run(60);
    assert!(
        opened(&e).is_empty(),
        "two free slots: no corpse is claimed"
    );
}

// The chest looter with keys.

const CHEST: u32 = 0x8000_4000;
const KEY: u32 = 0x5000_0200;

fn locked_chest() -> crate::Container {
    let mut c = corpse(CHEST, "Chest", 2.0);
    c.source = Source::Chest;
    c.locked = true;
    c.locked_now = true;
    c.described = true;
    c
}

/// A chest holding one wanted item, a key carried, both picked.
fn keyed(relock: u32) -> Errands {
    let mut inv = inventory(20);
    put(&mut inv, thing(KEY, "Legendary Key", ME));
    add_corpse(&mut inv, locked_chest(), vec![keep(SWORD, "Sword", CHEST)]);
    let settings = RynthSettings {
        chest_relock_seconds: relock,
        ..RynthSettings::default()
    };
    let mut e = with(settings, inv);
    pick(&mut e);
    e
}

fn pick(e: &mut Errands) {
    option(e, "rynth_chest", &format!("{CHEST} Chest"));
    option(e, "rynth_key", &format!("{KEY} Legendary Key"));
}

fn option(e: &mut Errands, key: &str, value: &str) {
    e.engine
        .set_option(BotFeature::Loot, key, value)
        .expect("taken");
}

fn keyings(e: &Errands) -> usize {
    e.commands()
        .iter()
        .filter(|c| {
            matches!(
                c,
                Command::UseOn {
                    item: KEY,
                    target: CHEST
                }
            )
        })
        .count()
}

#[test]
fn a_chest_is_unlocked_opened_looted_shut_and_keyed_again_after_the_wait() {
    let mut e = keyed(20);
    e.fits.push((KEY, CHEST));
    option(&mut e, "rynth_chest_run", "start");
    e.run(100);
    assert_eq!(keyings(&e), 1, "{:?}", e.commands());
    assert_eq!(taken(&e), [SWORD]);
    assert!(!e.inv.containers[0].open, "{:?}", e.commands());
    // Read unlocked and now locked: it has reset, and is keyed at once.
    e.inv.containers[0].locked_now = true;
    e.run(40);
    assert_eq!(keyings(&e), 2, "{:?}", notes(&e));
    // With nothing read, the next key waits the re-lock wait out.
    e.run(100);
    assert_eq!(keyings(&e), 2, "{:?}", notes(&e));
    e.run(150);
    assert_eq!(keyings(&e), 3, "{:?}", notes(&e));
}

#[test]
fn a_chest_never_appraised_is_keyed_again_as_soon_as_it_locks() {
    let mut e = keyed(125);
    e.inv.containers[0].described = false;
    e.inv.containers[0].locked = false;
    e.fits.push((KEY, CHEST));
    option(&mut e, "rynth_chest_run", "start");
    e.run(100);
    assert_eq!(keyings(&e), 1, "{:?}", e.commands());
    // It locks again as it closes, long before the re-lock wait is out.
    e.inv.containers[0].locked_now = true;
    e.run(40);
    assert_eq!(keyings(&e), 2, "{:?}", notes(&e));
}

#[test]
fn an_appraisal_taken_before_the_unlock_does_not_count_as_the_chest_locking_again() {
    let mut e = keyed(60);
    e.fits.push((KEY, CHEST));
    option(&mut e, "rynth_chest_run", "start");
    e.run(100);
    e.inv.containers[0].locked = true;
    e.run(200);
    assert_eq!(keyings(&e), 1, "{:?}", notes(&e));
}

#[test]
fn keys_the_server_keeps_calling_unusable_stop_the_run() {
    let mut e = keyed(20);
    put(&mut e.inv, thing(KEY + 1, "Legendary Key", ME));
    e.keys_unusable = true;
    option(&mut e, "rynth_chest_run", "start");
    e.run(300);
    let used = e
        .commands()
        .iter()
        .filter(|c| matches!(c, Command::UseOn { target: CHEST, .. }))
        .count();
    assert_eq!(used, 3, "{:?}", notes(&e));
    assert!(
        notes(&e).iter().any(|n| n.contains("can't be used")),
        "{:?}",
        notes(&e)
    );
}

#[test]
fn a_key_that_does_not_fit_stops_the_run_with_the_reason() {
    let mut e = keyed(20);
    option(&mut e, "rynth_chest_run", "start");
    e.run(60);
    assert_eq!(keyings(&e), 1);
    assert!(
        notes(&e)
            .iter()
            .any(|n| n.contains("that key does not fit")),
        "{:?}",
        notes(&e)
    );
}

#[test]
fn the_chest_run_needs_a_chest_and_a_key_and_ends_when_the_keys_are_gone() {
    let mut e = errands(inventory(20));
    let start = e
        .engine
        .set_option(BotFeature::Loot, "rynth_chest_run", "start");
    assert_eq!(start, Err("Pick a chest first.".to_owned()));
    let mut e = keyed(20);
    crate::sample_loot::take_out(&mut e.inv, KEY);
    option(&mut e, "rynth_chest_run", "start");
    e.run(10);
    assert_eq!(keyings(&e), 0);
    assert!(
        notes(&e).iter().any(|n| n.contains("out of keys")),
        "{:?}",
        notes(&e)
    );
}

// Loot by name and ground loot.

const LYING: u32 = 0x8000_5000;

fn lies(inv: &mut Inventory, t: Thing, metres: f32, carried: bool) {
    inv.ground.push(crate::GroundObject {
        id: t.id,
        name: t.name.clone(),
        distance: metres,
        place: None,
        carried,
    });
    if carried {
        put(inv, t);
    }
}

#[test]
fn a_name_is_the_whole_name_unless_a_star_makes_it_a_part() {
    use super::byname::{clean_list, matches};
    assert!(matches("scarab", "Scarab"));
    assert!(!matches("scarab", "Lead Scarab"));
    assert!(matches("*scarab", "Lead Scarab"));
    assert!(matches("lead*", "Lead Scarab"));
    assert!(matches("*ad sc*", "Lead Scarab"));
    assert!(!matches("*", "Lead Scarab"));
    assert_eq!(clean_list(" Chest |chest|| \"Key\" "), "Chest | Key");
}

#[test]
fn a_named_thing_is_picked_up_and_a_fixed_one_used_a_few_times_only() {
    let mut inv = inventory(20);
    lies(&mut inv, thing(LYING, "Lead Scarab", 0), 3.0, true);
    lies(&mut inv, thing(LYING + 1, "Old Shrine", 0), 4.0, false);
    lies(&mut inv, thing(LYING + 2, "Lead Pea", 0), 3.0, true);
    lies(&mut inv, thing(LYING + 3, "Far Scarab", 0), 90.0, true);
    let settings = RynthSettings {
        loot_names: "*scarab | Old Shrine".to_owned(),
        ..RynthSettings::default()
    };
    let mut e = with(settings, inv);
    e.run(600);
    assert_eq!(taken(&e), [LYING]);
    let uses = e
        .commands()
        .iter()
        .filter(|c| matches!(c, Command::Use(id) if *id == LYING + 1))
        .count();
    assert_eq!(uses, 4, "{:?}", e.commands());
}

#[test]
fn ground_loot_takes_what_the_profile_wants_within_range_and_is_off_by_default() {
    let ground = || {
        let mut inv = inventory(20);
        lies(&mut inv, keep(LYING, "Sword", 0), 3.0, true);
        lies(&mut inv, thing(LYING + 1, "Rock", 0), 3.0, true);
        lies(&mut inv, keep(LYING + 2, "Ring", 0), 40.0, true);
        inv
    };
    let mut off = errands(ground());
    off.run(30);
    assert!(taken(&off).is_empty());
    let settings = RynthSettings {
        ground_loot: true,
        ..RynthSettings::default()
    };
    let mut on = with(settings, ground());
    on.run(60);
    assert_eq!(taken(&on), [LYING]);
}

/// The turn is kept while the answer is waited for, then the item is passed over.
#[test]
fn ground_loot_whose_appraisal_never_comes_is_passed_over_without_turn_after_turn() {
    let mut inv = inventory(20);
    let unread = judged(thing(LYING, "Dagger", 0), Verdict::Appraise, "Good daggers");
    lies(&mut inv, unread, 3.0, true);
    lies(&mut inv, thing(LYING + 1, "Rock", 0), 3.0, true);
    let settings = RynthSettings {
        ground_loot: true,
        ..RynthSettings::default()
    };
    let mut e = with(settings, inv);
    e.run(500);
    assert_eq!(e.commands(), [Command::Appraise(LYING)]);
    let turns = e.engine.log().lines();
    let turns = turns.filter(|l| l.text.contains("Something on the ground"));
    assert_eq!(turns.count(), 1);
}

// Rares mode and mana stones.

const STONE: u32 = 0x5000_0300;

fn magical(id: u32, name: &str, container: u32, mana: u32) -> Thing {
    let mut t = thing(id, name, container);
    t.extra.mana = mana;
    t
}

fn drains(e: &Errands) -> Vec<(u32, u32)> {
    e.commands()
        .iter()
        .filter_map(|c| match c {
            Command::UseOn { item, target } => Some((*item, *target)),
            _ => None,
        })
        .collect()
}

#[test]
fn rares_mode_takes_rares_and_needed_mana_stones_only() {
    let mut inv = inventory(20);
    let mut rare = thing(RING, "Rare Ring", CORPSE);
    rare.extra.rare = true;
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of a Drudge", 2.0),
        vec![
            keep(SWORD, "Sword", CORPSE),
            rare,
            thing(CLOAK, "Greater Mana Stone", CORPSE),
        ],
    );
    let settings = RynthSettings {
        rares_mode: true,
        ..RynthSettings::default()
    };
    let mut e = with(settings, inv);
    e.run(80);
    let mut got = taken(&e);
    got.sort_unstable();
    assert_eq!(got, [RING, CLOAK]);
}

#[test]
fn rares_mode_takes_only_the_stones_the_items_list_names_with_tapping_off_too() {
    let mut inv = inventory(20);
    put(&mut inv, thing(STONE, "Aligned Mana Stone", ME));
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of a Drudge", 2.0),
        vec![
            thing(SWORD, "Aligned Mana Stone", CORPSE),
            thing(CLOAK, "Greater Mana Stone", CORPSE),
        ],
    );
    let settings = RynthSettings {
        rares_mode: true,
        mana_tapping: false,
        mana_stones_keep: 2,
        ..RynthSettings::default()
    };
    let mut e = with(settings.clone(), inv.clone());
    e.engine
        .set_option(
            BotFeature::Loot,
            "rynth_stone_names",
            "Aligned Mana Stone\nMana Charge",
        )
        .expect("taken");
    e.run(80);
    assert_eq!(taken(&e), [SWORD], "the named stone, under the keep count");

    // At the keep count of named stones, none; with none named and tapping off, none either.
    let mut e = with(
        RynthSettings {
            mana_stones_keep: 1,
            ..settings.clone()
        },
        inv.clone(),
    );
    e.engine
        .set_option(BotFeature::Loot, "rynth_stone_names", "Aligned Mana Stone")
        .expect("taken");
    e.run(80);
    assert!(taken(&e).is_empty(), "{:?}", taken(&e));
    let mut e = with(settings, inv);
    e.run(80);
    assert!(taken(&e).is_empty(), "{:?}", taken(&e));
}

#[test]
fn rares_mode_still_takes_the_own_death_corpse_back_whole() {
    let mut inv = inventory(20);
    let mut mine = corpse(CORPSE, "Corpse of Me", 2.0);
    mine.source = Source::Mine;
    add_corpse(
        &mut inv,
        mine,
        vec![thing(SWORD, "Sword", CORPSE), thing(CLOAK, "Cloak", CORPSE)],
    );
    let settings = RynthSettings {
        rares_mode: true,
        ..RynthSettings::default()
    };
    let mut e = with(settings, inv);
    e.run(80);
    let mut got = taken(&e);
    got.sort_unstable();
    assert_eq!(got, [SWORD, CLOAK]);
}

#[test]
fn a_mana_stone_is_left_at_the_keep_count() {
    let mut inv = inventory(20);
    put(&mut inv, thing(STONE, "Mana Stone", ME));
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of a Drudge", 2.0),
        vec![thing(CLOAK, "Greater Mana Stone", CORPSE)],
    );
    let settings = RynthSettings {
        mana_stones_keep: 1,
        ..RynthSettings::default()
    };
    let mut e = with(settings, inv);
    e.run(60);
    assert!(taken(&e).is_empty());
}

#[test]
fn only_an_item_taken_for_its_mana_is_drained_one_at_a_time() {
    let mut inv = inventory(20);
    put(&mut inv, thing(STONE, "Mana Stone", ME));
    // Carried before: never drained, whatever it holds.
    put(&mut inv, magical(SWORD, "Heirloom", ME, 9000));
    add_corpse(
        &mut inv,
        my_kill(CORPSE, "Corpse of a Drudge", 2.0),
        vec![
            magical(RING, "Glowing Ring", CORPSE, 3000),
            magical(CLOAK, "Glowing Cloak", CORPSE, 3000),
        ],
    );
    let mut e = errands(inv);
    e.run(150);
    assert_eq!(taken(&e), [RING], "{:?}", e.commands());
    assert_eq!(drains(&e), [(STONE, RING)], "{:?}", e.commands());
    assert!(e.inv.items.contains_key(&SWORD));
}

#[test]
fn an_item_whose_mana_shows_only_when_appraised_is_appraised_taken_and_drained() {
    let mut inv = inventory(20);
    put(&mut inv, thing(STONE, "Mana Stone", ME));
    let mut ring = thing(RING, "Glowing Ring", CORPSE);
    ring.appraised = false;
    add_corpse(
        &mut inv,
        my_kill(CORPSE, "Corpse of a Drudge", 2.0),
        vec![ring],
    );
    let mut e = errands(inv);
    e.hidden_mana.push((RING, 3000));
    e.run(150);
    assert!(
        e.commands().contains(&Command::AppraiseAll(vec![RING])),
        "{:?}",
        e.commands()
    );
    assert_eq!(taken(&e), [RING], "{:?}", e.commands());
    assert_eq!(drains(&e), [(STONE, RING)], "{:?}", e.commands());
}

#[test]
fn nothing_is_taken_to_drain_from_your_own_corpse_or_one_whose_killer_is_unknown() {
    for source in [Source::Mine, Source::Other] {
        let mut inv = inventory(20);
        put(&mut inv, thing(STONE, "Mana Stone", ME));
        let mut c = corpse(CORPSE, "Corpse of Drakkon", 2.0);
        c.source = source;
        c.described = true;
        add_corpse(
            &mut inv,
            c,
            vec![magical(RING, "Glowing Ring", CORPSE, 3000)],
        );
        // Recover Own Corpse off, and every corpse looted: the corpse is judged as any other.
        let settings = RynthSettings {
            own_corpse: false,
            loot_from: LootFrom::AllCorpses,
            ..RynthSettings::default()
        };
        let mut e = with(settings, inv);
        e.run(150);
        assert!(taken(&e).is_empty(), "{source:?}: {:?}", e.commands());
        assert!(drains(&e).is_empty(), "{source:?}: {:?}", e.commands());
    }
}

#[test]
fn something_you_wore_is_never_taken_to_drain_wherever_it_turns_up() {
    let mut inv = inventory(20);
    put(&mut inv, thing(STONE, "Mana Stone", ME));
    let mut ring = magical(RING, "Glowing Ring", ME, 3000);
    ring.worn = true;
    put(&mut inv, ring);
    let mut e = errands(inv);
    e.run(5);
    // It falls onto a corpse the character's kill left, as gear does at a death.
    crate::sample_loot::take_out(&mut e.inv, RING);
    add_corpse(
        &mut e.inv,
        corpse(CORPSE, "Corpse of a Drudge", 2.0),
        vec![magical(RING, "Glowing Ring", CORPSE, 3000)],
    );
    e.run(150);
    assert!(taken(&e).is_empty(), "{:?}", e.commands());
    assert!(drains(&e).is_empty(), "{:?}", e.commands());
}

#[test]
fn the_drain_goes_before_the_next_item_on_the_corpse() {
    let mut inv = inventory(20);
    put(&mut inv, thing(STONE, "Mana Stone", ME));
    add_corpse(
        &mut inv,
        my_kill(CORPSE, "Corpse of a Drudge", 2.0),
        vec![
            magical(RING, "Glowing Ring", CORPSE, 3000),
            keep(CLOAK, "Cloak", CORPSE),
        ],
    );
    let mut e = errands(inv);
    e.run(150);
    let order: Vec<&str> = e
        .commands()
        .iter()
        .filter_map(|c| match c {
            Command::Take { item, .. } if *item == RING => Some("ring"),
            Command::Take { item, .. } if *item == CLOAK => Some("cloak"),
            Command::UseOn { .. } => Some("drain"),
            _ => None,
        })
        .collect();
    assert_eq!(order, ["ring", "drain", "cloak"], "{:?}", e.commands());
}

#[test]
fn a_drain_goes_into_the_stone_the_items_list_names_and_no_other() {
    let mut inv = inventory(20);
    put(&mut inv, thing(STONE, "Mana Stone", ME));
    put(&mut inv, thing(STONE + 1, "Aligned Mana Stone", ME));
    add_corpse(
        &mut inv,
        my_kill(CORPSE, "Corpse of a Drudge", 2.0),
        vec![magical(RING, "Glowing Ring", CORPSE, 3000)],
    );
    let mut e = errands(inv);
    option(&mut e, "rynth_stone_names", "Aligned Mana Stone");
    e.run(150);
    assert_eq!(drains(&e), [(STONE + 1, RING)], "{:?}", e.commands());
}

#[test]
fn a_stone_the_server_calls_full_is_passed_over_for_the_next_at_once() {
    let mut inv = inventory(20);
    put(&mut inv, thing(STONE, "Mana Stone", ME));
    put(&mut inv, thing(STONE + 1, "Greater Mana Stone", ME));
    add_corpse(
        &mut inv,
        my_kill(CORPSE, "Corpse of a Drudge", 2.0),
        vec![magical(RING, "Glowing Ring", CORPSE, 3000)],
    );
    let mut e = errands(inv);
    e.full_stones.push(STONE);
    for _ in 0..300 {
        e.run(1);
        if !drains(&e).is_empty() {
            break;
        }
    }
    assert_eq!(drains(&e), [(STONE, RING)], "{:?}", e.commands());
    // Well inside the 8 s a drain with no answer is given.
    e.run(30);
    assert_eq!(
        drains(&e),
        [(STONE, RING), (STONE + 1, RING)],
        "{:?}",
        e.commands()
    );
    assert!(!e.inv.items.contains_key(&RING));
}

/// The ring is taken to drain, and Auto-Loot goes off before its drain goes out.
fn ring_taken_then_looting_off(settings: RynthSettings) -> Errands {
    let mut inv = inventory(20);
    put(&mut inv, thing(STONE, "Mana Stone", ME));
    add_corpse(
        &mut inv,
        my_kill(CORPSE, "Corpse of a Drudge", 2.0),
        vec![magical(RING, "Glowing Ring", CORPSE, 3000)],
    );
    let mut e = with(settings, inv);
    for _ in 0..300 {
        e.run(1);
        if taken(&e).contains(&RING) {
            break;
        }
    }
    assert!(taken(&e).contains(&RING), "{:?}", e.commands());
    assert!(drains(&e).is_empty(), "{:?}", e.commands());
    e.switch(BotFeature::Loot, false).expect("allowed");
    e
}

#[test]
fn an_item_taken_to_drain_is_drained_with_auto_loot_off() {
    let mut e = ring_taken_then_looting_off(RynthSettings::default());
    e.run(60);
    assert!(!e.engine.is_on(BotFeature::Loot));
    assert_eq!(drains(&e), [(STONE, RING)], "{:?}", e.commands());
    assert!(!e.inv.items.contains_key(&RING));
}

#[test]
fn with_macro_off_unticked_the_drain_waits_for_auto_loot() {
    let settings = RynthSettings {
        mana_tap_macro_off: false,
        ..RynthSettings::default()
    };
    let mut e = ring_taken_then_looting_off(settings);
    e.run(60);
    assert!(drains(&e).is_empty(), "{:?}", e.commands());
    e.switch(BotFeature::Loot, true).expect("allowed");
    e.run(60);
    assert_eq!(drains(&e), [(STONE, RING)], "{:?}", e.commands());
}

#[test]
fn a_pause_holds_the_drain_with_auto_loot_off() {
    let mut e = ring_taken_then_looting_off(RynthSettings::default());
    e.engine.pause(&mut e.world);
    e.run(60);
    assert!(drains(&e).is_empty(), "{:?}", e.commands());
}

#[test]
fn with_rynthsuite_off_the_drain_waits_with_auto_loot_off() {
    let mut e = ring_taken_then_looting_off(RynthSettings::default());
    e.engine.set_allowed(&mut e.world, false);
    e.run(60);
    assert!(drains(&e).is_empty(), "{:?}", e.commands());
    e.engine.set_allowed(&mut e.world, true);
    e.run(60);
    assert_eq!(drains(&e), [(STONE, RING)], "{:?}", e.commands());
}

#[test]
fn the_players_own_casts_hold_the_drain_with_auto_loot_off() {
    let mut e = ring_taken_then_looting_off(RynthSettings::default());
    e.world.obs.character = Some(std::sync::Arc::new(character(|c| {
        c.cast_lately = true;
    })));
    e.run(60);
    assert!(drains(&e).is_empty(), "{:?}", e.commands());
    e.world.obs.character = None;
    e.run(60);
    assert_eq!(drains(&e), [(STONE, RING)], "{:?}", e.commands());
}

#[test]
fn with_auto_loot_off_nothing_the_looter_did_not_take_is_drained() {
    let mut inv = inventory(20);
    put(&mut inv, thing(STONE, "Mana Stone", ME));
    put(&mut inv, magical(RING, "Glowing Ring", ME, 3000));
    put(
        &mut inv,
        judged(
            magical(RING + 1, "Glowing Amulet", ME, 5000),
            Verdict::Leave,
            "no rule",
        ),
    );
    let mut e = crate::sample_loot::Errands::rynth(RynthSettings::default(), inv);
    e.run(100);
    // And with a run of Auto-Loot and back off, on items it never took.
    e.switch(BotFeature::Loot, true).expect("allowed");
    e.run(20);
    e.switch(BotFeature::Loot, false).expect("allowed");
    e.run(100);
    assert!(drains(&e).is_empty(), "{:?}", e.commands());
}

// Aetheria.

const GEMSTONE: u32 = 0x5000_0400;
const PIECE: u32 = 0x5000_0401;

fn boxed() -> Inventory {
    let mut inv = inventory(20);
    put(&mut inv, thing(GEMSTONE, "Aetheria Mana Stone", ME));
    for id in [PIECE, PIECE + 1] {
        let mut t = thing(id, "Coalesced Aetheria", ME);
        t.class = 42_635;
        put(&mut inv, t);
    }
    inv
}

#[test]
fn aetheria_is_unboxed_one_at_a_time_when_on_or_asked_and_not_otherwise() {
    let mut off = errands(boxed());
    off.run(50);
    assert!(drains(&off).is_empty());
    option(&mut off, "rynth_unbox_now", "now");
    off.run(100);
    assert_eq!(drains(&off), [(GEMSTONE, PIECE), (GEMSTONE, PIECE + 1)]);
    assert!(
        notes(&off)
            .iter()
            .any(|n| n.ends_with("Aetheria unboxed: 2 revealed.")),
        "{:?}",
        notes(&off)
    );
}

#[test]
fn a_piece_refused_waits_longer_each_time_and_is_given_up_after_three() {
    let mut inv = boxed();
    crate::sample_loot::take_out(&mut inv, PIECE + 1);
    let settings = RynthSettings {
        unbox_aetheria: true,
        ..RynthSettings::default()
    };
    let mut e = with(settings, inv);
    e.refuse
        .push((PIECE, "You can't use that (0x058D)".to_owned()));
    e.run(90);
    assert_eq!(drains(&e).len(), 1, "10 s before the next try");
    e.run(1500);
    assert_eq!(drains(&e).len(), 3);
}

#[test]
fn a_piece_the_server_was_too_busy_for_is_not_given_up() {
    let mut inv = boxed();
    crate::sample_loot::take_out(&mut inv, PIECE + 1);
    let settings = RynthSettings {
        unbox_aetheria: true,
        ..RynthSettings::default()
    };
    let mut e = with(settings, inv);
    e.refuse
        .push((PIECE, "You're too busy! (0x001D)".to_owned()));
    e.run(1500);
    assert_eq!(drains(&e).len(), 4);
    e.refuse.clear();
    e.run(1500);
    assert_eq!(e.inv.items[&PIECE].name, "Aetheria");
}

// Auto Cram and Auto Stack.

const PEA: u32 = 0x5000_0500;

fn part_stack(id: u32, stack: u32) -> Thing {
    let mut t = thing(id, "Lead Pea", ME);
    t.class = 77;
    t.stack = stack;
    t.max_stack = 100;
    t
}

#[test]
fn the_smallest_part_stack_goes_onto_the_largest_as_far_as_it_fits() {
    let mut inv = inventory(20);
    put(&mut inv, part_stack(PEA, 90));
    put(&mut inv, part_stack(PEA + 1, 30));
    let mut e = errands(inv);
    e.run(60);
    assert_eq!(
        e.commands(),
        [Command::JoinSome {
            item: PEA + 1,
            target: PEA,
            count: 10
        }]
    );
}

#[test]
fn cramming_is_off_until_asked_and_moves_loose_items_to_a_side_pack() {
    let mut inv = inventory(20);
    inv.packs.push(Pack {
        id: ME + 1,
        slots: 10,
        used: 0,
    });
    put(&mut inv, thing(SWORD, "Sword", ME));
    put(&mut inv, thing(RING, "Foci of Strife", ME));
    let mut e = errands(inv);
    e.run(30);
    assert!(e.commands().is_empty());
    option(&mut e, "rynth_cram_now", "now");
    e.run(60);
    assert_eq!(
        e.commands(),
        [Command::Take {
            item: SWORD,
            container: ME + 1
        }]
    );
}

#[test]
fn a_cram_asked_for_goes_with_the_run_paused_or_auto_loot_off() {
    for paused in [true, false] {
        let mut inv = inventory(20);
        inv.packs.push(Pack {
            id: ME + 1,
            slots: 10,
            used: 0,
        });
        put(&mut inv, thing(SWORD, "Sword", ME));
        let mut e = errands(inv);
        e.run(300);
        if paused {
            e.engine.pause(&mut e.world);
        } else {
            e.switch(BotFeature::Loot, false).expect("off");
        }
        e.run(30);
        assert!(e.commands().is_empty());
        option(&mut e, "rynth_cram_now", "now");
        e.run(60);
        assert_eq!(
            e.commands(),
            [Command::Take {
                item: SWORD,
                container: ME + 1
            }],
            "paused: {paused}"
        );
    }
}

#[test]
fn cramming_leaves_the_listed_weapons_in_the_main_pack() {
    let mut inv = inventory(20);
    inv.packs.push(Pack {
        id: ME + 1,
        slots: 10,
        used: 0,
    });
    let mut listed = thing(SWORD, "Listed Sword", ME);
    listed.extra.listed = true;
    put(&mut inv, listed);
    put(&mut inv, thing(SWORD + 1, "Spare Sword", ME));
    // A kit on the consumables list goes: RynthAi keeps only what its weapons list has.
    let mut kit = thing(SWORD + 2, "Healing Kit", ME);
    kit.extra.listed = true;
    kit.item_type = 0x80;
    put(&mut inv, kit);
    let mut e = errands(inv);
    option(&mut e, "rynth_auto_cram", "yes");
    e.run(120);
    let crammed: Vec<u32> = e
        .commands()
        .iter()
        .filter_map(|c| match c {
            Command::Take { item, .. } => Some(*item),
            _ => None,
        })
        .collect();
    assert_eq!(crammed, [SWORD + 1, SWORD + 2]);
}

#[test]
fn stacking_goes_beside_the_turn_and_never_takes_it() {
    let mut inv = inventory(20);
    put(&mut inv, part_stack(PEA, 90));
    put(&mut inv, part_stack(PEA + 1, 5));
    let mut e = errands(inv);
    e.run(30);
    assert_eq!(e.inv.items[&PEA].stack, 95, "{:?}", e.commands());
    assert!(!e.inv.items.contains_key(&(PEA + 1)));
    let chose = e
        .engine
        .log()
        .lines()
        .any(|l| l.text.contains("Chose Auto-Loot"));
    assert!(!chose, "the stacking took no turn");
}

/// Part stacks of one kind with Auto-Loot off, as Conquest Coins that the server puts in the pack
/// one by one while the character only fights.
fn coins_with_auto_loot_off() -> Errands {
    let mut inv = inventory(20);
    put(&mut inv, part_stack(PEA, 90));
    put(&mut inv, part_stack(PEA + 1, 5));
    crate::sample_loot::Errands::rynth(RynthSettings::default(), inv)
}

#[test]
fn stacks_are_joined_while_the_run_goes_with_auto_loot_off() {
    let mut e = coins_with_auto_loot_off();
    e.switch(BotFeature::VendorTrip, true).expect("allowed");
    e.run(30);
    assert_eq!(e.inv.items[&PEA].stack, 95, "{:?}", e.commands());
    assert!(!e.inv.items.contains_key(&(PEA + 1)));
}

#[test]
fn with_nothing_on_or_the_run_paused_no_stack_is_joined() {
    let mut e = coins_with_auto_loot_off();
    e.run(30);
    assert!(e.commands().is_empty(), "nothing on: {:?}", e.commands());
    e.switch(BotFeature::VendorTrip, true).expect("allowed");
    e.engine.pause(&mut e.world);
    e.run(30);
    assert!(e.commands().is_empty(), "paused: {:?}", e.commands());
    e.engine.resume();
    e.run(30);
    assert_eq!(e.inv.items[&PEA].stack, 95, "{:?}", e.commands());
}

#[test]
fn with_auto_stack_off_and_auto_loot_off_no_stack_is_joined() {
    let mut inv = inventory(20);
    put(&mut inv, part_stack(PEA, 90));
    put(&mut inv, part_stack(PEA + 1, 5));
    let settings = RynthSettings {
        auto_stack: false,
        auto_cram: false,
        ..RynthSettings::default()
    };
    let mut e = crate::sample_loot::Errands::rynth(settings, inv);
    e.switch(BotFeature::VendorTrip, true).expect("allowed");
    e.run(30);
    assert!(e.commands().is_empty(), "{:?}", e.commands());
}

#[test]
fn nothing_is_stacked_while_the_client_is_busy() {
    let mut inv = inventory(20);
    put(&mut inv, part_stack(PEA, 90));
    put(&mut inv, part_stack(PEA + 1, 5));
    let mut e = errands(inv);
    e.world.obs.character = Some(std::sync::Arc::new(crate::character::Character {
        busy: true,
        ..Default::default()
    }));
    e.run(40);
    assert!(opened(&e).is_empty(), "{:?}", e.commands());
    e.world.obs.character = None;
    e.run(30);
    assert_eq!(e.commands().len(), 1);
}

#[test]
fn a_merge_that_never_lands_waits_and_the_next_pair_goes_meanwhile() {
    let mut inv = inventory(20);
    put(&mut inv, part_stack(PEA, 90));
    put(&mut inv, part_stack(PEA + 1, 30));
    put(&mut inv, part_stack(PEA + 2, 20));
    let mut e = errands(inv);
    e.silent.push(PEA + 2);
    e.run(120);
    let merges: Vec<(u32, u32)> = e
        .commands()
        .iter()
        .filter_map(|c| match c {
            Command::JoinSome { item, target, .. } => Some((*item, *target)),
            _ => None,
        })
        .collect();
    assert_eq!(merges[0], (PEA + 2, PEA), "the smallest onto the largest");
    assert_eq!(merges[1], (PEA + 1, PEA), "{merges:?}");
    assert_eq!(
        merges.iter().filter(|m| **m == (PEA + 2, PEA)).count(),
        1,
        "not sent again in its time: {merges:?}"
    );
    assert_eq!(e.inv.items[&PEA].stack, 100);
}

/// At the carry limit the server refuses every merge of a kind, whatever the pair.
#[test]
fn a_kind_whose_every_merge_is_refused_waits_longer_and_stacks_once_one_lands() {
    let mut inv = inventory(30);
    for n in 0..10 {
        put(&mut inv, part_stack(PEA + n, 20 + n));
    }
    let mut e = errands(inv);
    e.silent = (PEA..PEA + 10).collect();
    e.run(6000);
    let sent = e.commands().len();
    assert!((3..12).contains(&sent), "{sent} in 10 minutes");
    e.silent.clear();
    e.run(3600);
    let parts = e.inv.carried().filter(|t| t.stack < 100).count();
    assert!(parts <= 1, "{parts} part stacks: {:?}", e.commands());
}

#[test]
fn cramming_that_never_lands_waits_longer_and_goes_on_once_it_does() {
    let mut inv = inventory(30);
    inv.packs.push(Pack {
        id: ME + 1,
        slots: 24,
        used: 0,
    });
    for n in 0..10 {
        put(&mut inv, thing(SWORD + n, "Sword", ME));
    }
    let mut e = with(
        RynthSettings {
            auto_cram: true,
            ..RynthSettings::default()
        },
        inv,
    );
    e.silent = (SWORD..SWORD + 10).collect();
    e.run(6000);
    let sent = e.commands().len();
    assert!((3..12).contains(&sent), "{sent} in 10 minutes");
    e.silent.clear();
    e.run(3600);
    let loose = e.inv.carried().filter(|t| t.container == ME).count();
    assert_eq!(loose, 0, "{:?}", e.commands());
}

#[test]
fn cramming_puts_an_item_in_the_side_pack_with_the_most_room() {
    let mut inv = inventory(20);
    inv.packs.push(Pack {
        id: ME + 1,
        slots: 10,
        used: 8,
    });
    inv.packs.push(Pack {
        id: ME + 2,
        slots: 10,
        used: 1,
    });
    put(&mut inv, thing(SWORD, "Sword", ME));
    let mut e = with(
        RynthSettings {
            auto_cram: true,
            ..RynthSettings::default()
        },
        inv,
    );
    e.run(30);
    assert_eq!(
        e.commands(),
        [Command::Take {
            item: SWORD,
            container: ME + 2
        }]
    );
}

// What a review of the port found.

/// How the run stands when the chest looter goes: on, paused, Auto-Loot off with nothing on, or
/// Auto-Loot off beside another feature.
fn set_run(e: &mut Errands, how: &str) {
    match how {
        "paused" => e.engine.pause(&mut e.world),
        // Auto-Heal, which came on with it, stays on.
        "beside" => e.switch(BotFeature::Loot, false).expect("off"),
        "off" => {
            e.switch(BotFeature::Loot, false).expect("off");
            e.switch(BotFeature::Vitals, false).expect("off");
            assert!(!e.engine.any_on());
        }
        _ => {}
    }
}

#[test]
fn the_chest_looter_runs_with_the_macro_stopped_and_auto_loot_off() {
    for how in ["on", "paused", "off", "beside"] {
        let mut e = keyed(20);
        e.fits.push((KEY, CHEST));
        set_run(&mut e, how);
        option(&mut e, "rynth_chest_run", "start");
        e.run(100);
        assert_eq!(keyings(&e), 1, "{how}: {:?}", e.commands());
        assert_eq!(taken(&e), [SWORD], "{how}");
        assert!(!e.inv.containers[0].open, "{how}: {:?}", e.commands());
        e.inv.containers[0].locked_now = true;
        e.run(40);
        assert_eq!(keyings(&e), 2, "{how}: {:?}", notes(&e));
    }
}

/// Several keys of `uses` uses each, on a chest that locks and fills again `ticks` after it shuts:
/// how many times it was looted, and every use of a key on it.
fn all_keys(how: &str, keys: u32, uses: u32, ticks: u32) -> (Errands, Vec<u32>) {
    let mut e = keyed(125);
    for k in 0..keys {
        if k > 0 {
            put(&mut e.inv, thing(KEY + k, "Legendary Key", ME));
        }
        e.fits.push((KEY + k, CHEST));
    }
    set_run(&mut e, how);
    option(&mut e, "rynth_chest_run", "start");
    let mut left = vec![uses; keys as usize];
    let (mut filled, mut shut, mut opened) = (0, 0, false);
    for _ in 0..(keys * uses * (ticks + 120)) {
        let locked = e.inv.containers[0].locked_now;
        e.run(1);
        if locked && !e.inv.containers[0].locked_now {
            let used = *keys_used(&e).last().expect("a key");
            let n = &mut left[(used - KEY) as usize];
            *n -= 1;
            let line = if *n == 0 {
                crate::sample_loot::take_out(&mut e.inv, used);
                "Your key is used up.".to_owned()
            } else {
                format!("Your key has {n} uses left.")
            };
            e.said.push(line);
        }
        opened |= e.inv.containers[0].open;
        shut = if opened && !e.inv.containers[0].open {
            shut + 1
        } else {
            0
        };
        if shut > ticks {
            opened = false;
            filled += 1;
            e.inv.containers[0].locked = true;
            e.inv.containers[0].locked_now = true;
            // The packs are kept from filling up.
            for id in taken(&e) {
                crate::sample_loot::take_out(&mut e.inv, id);
            }
            put(&mut e.inv, keep(SWORD + 0x100 + filled, "Sword", CHEST));
        }
    }
    let used = keys_used(&e);
    (e, used)
}

fn keys_used(e: &Errands) -> Vec<u32> {
    e.commands()
        .iter()
        .filter_map(|c| match c {
            Command::UseOn {
                item,
                target: CHEST,
            } => Some(*item),
            _ => None,
        })
        .collect()
}

#[test]
fn one_start_loots_and_shuts_the_chest_until_the_last_use_of_the_last_key() {
    for how in ["on", "paused", "off"] {
        // It locks as it shuts, or on a timer.
        for ticks in [0, 3, 600] {
            let (e, used) = all_keys(how, 3, 4, ticks);
            let each: Vec<u32> = (0..3).flat_map(|k| [KEY + k; 4]).collect();
            assert_eq!(used, each, "{how} {ticks}: {:?}", notes(&e));
            assert_eq!(taken(&e).len(), 12, "{how} {ticks}: {:?}", notes(&e));
            assert!(!e.inv.containers[0].open, "{how} {ticks}");
            assert!(
                notes(&e)
                    .iter()
                    .any(|n| n.contains("out of keys (12 looted)")),
                "{how} {ticks}: {:?}",
                notes(&e)
            );
        }
    }
}

#[test]
fn a_chest_the_server_shuts_a_second_time_is_still_looted_with_the_same_key() {
    // From the first shut to the second, in tenths of a second.
    for gap in 0..30 {
        let mut e = keyed(125);
        e.fits.push((KEY, CHEST));
        option(&mut e, "rynth_chest_run", "start");
        while !e.inv.containers[0].open {
            e.run(1);
        }
        while e.inv.containers[0].open {
            e.run(1);
        }
        e.inv.containers[0].locked = true;
        e.inv.containers[0].locked_now = true;
        put(&mut e.inv, keep(RING, "Ring", CHEST));
        e.run(gap);
        let c = &mut e.inv.containers[0];
        c.open = false;
        e.inv.open = None;
        e.run(100);
        assert_eq!(taken(&e), [SWORD, RING], "{gap}: {:?}", notes(&e));
        assert_eq!(keyings(&e), 2, "{gap}: {:?}", notes(&e));
        assert!(!e.inv.containers[0].open, "{gap}: {:?}", e.commands());
    }
}

#[test]
fn a_chest_already_open_at_start_is_looted_and_shut_before_its_first_key() {
    for how in ["on", "paused", "off"] {
        let mut e = keyed(125);
        e.fits.push((KEY, CHEST));
        set_run(&mut e, how);
        let c = &mut e.inv.containers[0];
        (c.open, c.locked, c.locked_now) = (true, false, false);
        e.inv.open = Some(CHEST);
        option(&mut e, "rynth_chest_run", "start");
        e.run(60);
        assert_eq!(taken(&e), [SWORD], "{how}: {:?}", notes(&e));
        assert!(!e.inv.containers[0].open, "{how}");
        assert_eq!(keyings(&e), 0, "{how}");
        let c = &mut e.inv.containers[0];
        (c.locked, c.locked_now) = (true, true);
        put(&mut e.inv, keep(RING, "Ring", CHEST));
        e.run(60);
        assert_eq!(keyings(&e), 1, "{how}: {:?}", notes(&e));
        assert_eq!(taken(&e), [SWORD, RING], "{how}: {:?}", notes(&e));
    }
}

#[test]
fn a_chest_that_refills_as_it_shuts_is_opened_after_its_second_shut() {
    let mut e = keyed(125);
    e.fits.push((KEY, CHEST));
    option(&mut e, "rynth_chest_run", "start");
    while !e.inv.containers[0].open {
        e.run(1);
    }
    while e.inv.containers[0].open {
        e.run(1);
    }
    e.inv.containers[0].locked = true;
    e.inv.containers[0].locked_now = true;
    let mut ticks = 0;
    while !e.inv.containers[0].open {
        e.run(1);
        ticks += 1;
    }
    assert!((11..=16).contains(&ticks), "{ticks}");
}

#[test]
fn the_chest_looter_says_once_what_it_waits_for() {
    let mut e = keyed(60);
    e.fits.push((KEY, CHEST));
    option(&mut e, "rynth_chest_run", "start");
    e.run(200);
    let told = |e: &Errands, what: &str| notes(e).iter().filter(|n| n.contains(what)).count();
    assert_eq!(told(&e, "has not locked again yet"), 1, "{:?}", notes(&e));

    let mut e = keyed(60);
    e.fits.push((KEY, CHEST));
    e.inv.packs[0].used = e.inv.packs[0].slots - 1;
    option(&mut e, "rynth_chest_run", "start");
    e.run(200);
    assert_eq!(told(&e, "waits for room"), 1, "{:?}", notes(&e));
    assert_eq!(keyings(&e), 0);
}

#[test]
fn a_chest_run_goes_on_through_a_pause_a_switch_and_a_resume_at_any_moment() {
    for how in ["paused", "off"] {
        for at in 0..40 {
            let mut e = keyed(600);
            e.fits.push((KEY, CHEST));
            option(&mut e, "rynth_chest_run", "start");
            e.run(at);
            set_run(&mut e, how);
            e.run(at / 2);
            if at % 2 == 0 {
                e.engine.resume();
                e.switch(BotFeature::Loot, true).expect("allowed");
            }
            e.run(300);
            assert_eq!(taken(&e), [SWORD], "{how} at {at}: {:?}", e.commands());
            assert!(
                !e.inv.containers[0].open,
                "{how} at {at}: {:?}",
                e.commands()
            );
            assert!(keyings(&e) <= 2, "{how} at {at}: {:?}", e.commands());
            assert!(
                notes(&e).iter().all(|n| !n.contains("stopped:")),
                "{how} at {at}: {:?}",
                notes(&e)
            );
        }
    }
}

#[test]
fn with_auto_loot_off_only_the_chest_is_looted_and_its_salvage_is_salvaged() {
    for how in ["paused", "off"] {
        let mut inv = tooled();
        put(&mut inv, thing(KEY, "Legendary Key", ME));
        add_corpse(
            &mut inv,
            locked_chest(),
            vec![salvage(SWORD, "Sword", CHEST)],
        );
        add_corpse(
            &mut inv,
            my_kill(CORPSE, "Corpse of a Drudge", 2.0),
            vec![keep(RING, "Ring", CORPSE)],
        );
        let mut e = errands(inv);
        e.fits.push((KEY, CHEST));
        set_run(&mut e, how);
        pick(&mut e);
        option(&mut e, "rynth_chest_run", "start");
        e.run(80);
        // Its only key is gone, and what it took is still salvaged.
        e.inv.items.remove(&KEY);
        e.run(200);
        assert_eq!(taken(&e), [SWORD], "{how}");
        assert!(
            !e.inv.items.contains_key(&SWORD),
            "{how}: {:?}",
            e.commands()
        );
        assert!(e.inv.items.contains_key(&UST), "{how}");
        assert!(!e.engine.off_duty_wanted(), "{how}: {:?}", notes(&e));
    }
}

#[test]
fn stop_all_ends_a_chest_run_with_the_run_on_paused_or_off() {
    for how in ["on", "paused", "off"] {
        let mut e = keyed(20);
        e.fits.push((KEY, CHEST));
        set_run(&mut e, how);
        option(&mut e, "rynth_chest_run", "start");
        e.run(100);
        e.engine.stop_all(&mut e.world);
        e.inv.containers[0].locked_now = true;
        e.run(400);
        assert_eq!(keyings(&e), 1, "{how}: {:?}", notes(&e));
    }
}

#[test]
fn switching_looting_off_ends_an_unboxing_asked_for() {
    let mut e = errands(boxed());
    option(&mut e, "rynth_unbox_now", "now");
    e.switch(BotFeature::Loot, false).expect("allowed");
    e.switch(BotFeature::Loot, true).expect("allowed");
    e.run(100);
    assert!(drains(&e).is_empty(), "{:?}", e.commands());
}

#[test]
fn an_item_listed_or_wanted_after_it_was_taken_is_not_drained() {
    for listed in [true, false] {
        let mut inv = inventory(20);
        put(&mut inv, thing(STONE, "Mana Stone", ME));
        add_corpse(
            &mut inv,
            my_kill(CORPSE, "Corpse of a Drudge", 2.0),
            vec![magical(RING, "Glowing Ring", CORPSE, 3000)],
        );
        let mut e = errands(inv);
        for _ in 0..200 {
            e.run(1);
            if e.inv.items.get(&RING).is_some_and(|t| t.container == ME) {
                break;
            }
        }
        let ring = e.inv.items.get_mut(&RING).expect("taken");
        assert_eq!(ring.container, ME);
        if listed {
            ring.extra.listed = true;
        } else {
            ring.judged = Some(Judgement::new(Verdict::Keep, Some("New".to_owned())));
        }
        e.set();
        e.run(100);
        assert!(drains(&e).is_empty(), "{listed}: {:?}", e.commands());
    }
}

#[test]
fn a_scroll_waiting_only_to_be_learned_is_dropped_with_learning_off() {
    let mut inv = inventory(20);
    for id in [SWORD, RING] {
        let mut t = thing(id, "Scroll of Strength Self I", ME);
        t.learn = Some(id);
        put(&mut inv, t);
    }
    let mut scrolls = super::scrolls::Scrolls::default();
    let now = std::time::Duration::from_secs(100);
    scrolls.add(SWORD, "Learned", Some(SWORD), false, now);
    scrolls.add(RING, "By a rule", Some(RING), true, now);
    scrolls.tick(&inv, now, false, &mut Vec::new());
    assert_eq!(scrolls.due(&inv, now).map(|t| t.id), Some(RING));
    // A Keep mark leaves even that one unread.
    inv.items.get_mut(&RING).expect("carried").mark = Some(Mark::Keep);
    assert!(scrolls.due(&inv, now).is_none());
}

#[test]
fn one_request_takes_one_workmanship_range_of_a_material() {
    let mut inv = tooled();
    inv.combine = Some(crate::loot::Combine::default());
    let mut fine = salvage(RING, "Fine Goblet", CORPSE);
    fine.extra.workmanship = 8.0;
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge", 5.0),
        vec![salvage(SWORD, "Gold Goblet", CORPSE), fine],
    );
    let mut e = errands(inv);
    e.run(200);
    assert_eq!(salvaged(&e), [vec![SWORD], vec![RING]]);
}

#[test]
fn a_named_item_with_no_room_is_not_used() {
    let mut inv = inventory(20);
    lies(&mut inv, thing(LYING, "Lead Scarab", 0), 3.0, true);
    for p in &mut inv.packs {
        p.slots = p.used;
    }
    let settings = RynthSettings {
        loot_names: "*scarab".to_owned(),
        stop_when_pack_full: false,
        ..RynthSettings::default()
    };
    let mut e = with(settings, inv);
    e.run(100);
    assert!(e.commands().is_empty(), "{:?}", e.commands());
}

#[test]
fn a_pack_the_looter_fills_stops_the_run_where_it_is_set_to() {
    let mut inv = inventory(4);
    let items = [SWORD, RING, CLOAK].map(|id| keep(id, "Sword", CORPSE));
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge", 5.0),
        items.to_vec(),
    );
    let mut e = errands(inv);
    e.engine.set_limits(crate::Limits {
        pack_full_stops: true,
        ..crate::Limits::default()
    });
    e.run(60);
    // The last two slots stay free for a weapon swap.
    assert_eq!(taken(&e).len(), 2);
    assert!(
        matches!(e.engine.phase(), crate::Phase::Stopped(_)),
        "{:?}",
        e.engine.phase()
    );
}

#[test]
fn an_action_dropped_without_an_answer_does_not_stop_the_looter() {
    use crate::activity::{Activity, Step, View};
    let clock = crate::FakeClock::new(crate::WallTime {
        unix_ms: 1_796_040_000_000,
        utc_offset_secs: 0,
    });
    let obs = crate::Observation {
        inventory: Some(std::sync::Arc::new(inventory(20))),
        ..crate::Observation::default()
    };
    let view = View {
        now: std::time::Duration::from_secs(100),
        world: &obs,
    };
    let mut loot = super::RynthLoot {
        sent: Some(super::Sent::Appraise(vec![0])),
        ..super::RynthLoot::default()
    };
    let mut budget = crate::clock::Budget::new(&clock, std::time::Duration::from_secs(1), 100);
    let step: Step<Command> = loot.next(&view, &mut budget);
    assert!(matches!(step, Step::Done(_)), "{step:?}");
}

#[test]
fn an_appraisal_stopped_by_a_fight_is_asked_for_again_first() {
    use crate::activity::{Activity, Answer, Step, View, GAVE_WAY};
    let clock = crate::FakeClock::new(crate::WallTime {
        unix_ms: 1_796_040_000_000,
        utc_offset_secs: 0,
    });
    let mut inv = inventory(20);
    let mut c = corpse(CORPSE, "Corpse of Drudge", 1.0);
    c.open = true;
    add_corpse(
        &mut inv,
        c,
        vec![
            judged(thing(SWORD, "Wand", CORPSE), Verdict::Appraise, "Wands"),
            keep(RING, "Ring", CORPSE),
        ],
    );
    let obs = crate::Observation {
        inventory: Some(std::sync::Arc::new(inv)),
        ..crate::Observation::default()
    };
    let mut loot = super::RynthLoot::default();
    let mut asked = 0;
    for tenth in 0..50 {
        let view = View {
            now: std::time::Duration::from_millis(100_000 + tenth * 100),
            world: &obs,
        };
        let mut budget = crate::clock::Budget::new(&clock, std::time::Duration::from_secs(1), 100);
        let step: Step<Command> = loot.next(&view, &mut budget);
        let Step::Act(a) = step else { continue };
        assert!(a.what.starts_with("assessing the Wand"), "{}", a.what);
        asked += 1;
        if asked == 2 {
            return;
        }
        Activity::<Command>::answered(&mut loot, &Answer::Failed(GAVE_WAY.into()), &view);
    }
    panic!("asked for {asked} times");
}

/// A tooled pack with salvage already carried: `things` in the main pack.
fn carrying(things: Vec<Thing>) -> Inventory {
    let mut inv = tooled();
    for t in things {
        put(&mut inv, t);
    }
    inv
}

/// The looter with Salvage Carried Items as `on` says.
fn salvaging(on: bool, inv: Inventory) -> Errands {
    let settings = RynthSettings {
        salvage_carried: on,
        ..RynthSettings::default()
    };
    with(settings, inv)
}

fn said(e: &Errands, part: &str) -> bool {
    notes(e).iter().any(|n| n.contains(part))
}

const OLD: u32 = 0x5000_0100;

#[test]
fn carried_items_are_listed_and_salvaged_only_when_forced_with_the_switch_on() {
    let goblet = || carrying(vec![salvage(OLD, "Old Goblet", ME)]);
    for (on, how) in [(false, "list"), (false, "force"), (true, "list")] {
        let mut e = salvaging(on, goblet());
        option(&mut e, "rynth_salvage_now", how);
        e.run(40);
        assert!(salvaged(&e).is_empty(), "{on} {how}");
        assert!(said(&e, "Salvage would take 1 item you carry. Old Goblet."));
        assert_eq!(!on, said(&e, "Salvage Carried Items is off"), "{on} {how}");
    }
    let mut e = salvaging(true, goblet());
    option(&mut e, "rynth_salvage_now", "force");
    e.run(40);
    assert_eq!(salvaged(&e), [vec![OLD]]);
}

#[test]
fn salvage_by_command_keeps_everything_a_protection_covers() {
    let guarded = |n: u32, name: &str, change: fn(&mut Thing)| {
        let mut t = salvage(OLD + n, name, ME);
        change(&mut t);
        t
    };
    let judgement = |t: &mut Thing, change: fn(&mut Judgement)| {
        change(t.judged.as_mut().expect("judged"));
    };
    let mut kept_by = guarded(13, "Also Kept", |_| {});
    judgement(&mut kept_by, |j| {
        j.kept_by = Some(crate::inventory::KeptBy {
            rule: "Keep it".into(),
            how: crate::inventory::KeepMatch::Unreadable,
        });
    });
    let mut unsure = guarded(14, "Unsure", |_| {});
    judgement(&mut unsure, |j| j.certain = false);
    let inv = carrying(vec![
        guarded(1, "Marked", |t| t.mark = Some(Mark::Keep)),
        guarded(2, "Listed", |t| t.extra.listed = true),
        guarded(3, "Retained", |t| t.extra.retained = true),
        guarded(4, "Tinkered", |t| t.never_sell = Some(NeverSell::Tinkered)),
        guarded(5, "Imbued", |t| t.never_sell = Some(NeverSell::Imbued)),
        guarded(6, "Inscribed", |t| {
            t.never_sell = Some(NeverSell::Inscribed);
        }),
        guarded(7, "Rare", |t| t.extra.rare = true),
        guarded(8, "Attuned", |t| t.attuned = true),
        guarded(9, "Bonded", |t| t.bonded = true),
        guarded(10, "Plain", |t| t.extra.material = 0),
        guarded(11, "Worn", |t| t.worn = true),
        guarded(12, "Foolproof Opal", |_| {}),
        kept_by,
        unsure,
        keep(OLD + 15, "Wanted", ME),
        guarded(16, "Gold Goblet", |_| {}),
    ]);
    let mut e = salvaging(true, inv);
    option(&mut e, "rynth_salvage_now", "force");
    e.run(40);
    assert_eq!(salvaged(&e), [vec![OLD + 16]]);
    assert!(said(
        &e,
        "The Also Kept is not salvaged because the rule Keep it may keep it."
    ));
}

#[test]
fn salvage_by_command_appraises_first_and_leaves_what_no_appraisal_came_for() {
    let unseen = |id, name| {
        let mut t = salvage(id, name, ME);
        t.appraised = false;
        t
    };
    let inv = carrying(vec![
        unseen(OLD, "Seen Goblet"),
        unseen(OLD + 1, "Dim Goblet"),
    ]);
    let mut e = salvaging(true, inv);
    e.silent.push(OLD + 1);
    option(&mut e, "rynth_salvage_now", "force");
    e.run(100);
    assert!(e.commands().contains(&Command::Appraise(OLD)));
    assert_eq!(salvaged(&e), [vec![OLD]]);
    assert!(said(&e, "1 item could not be appraised"));
}

#[test]
fn salvage_by_command_can_be_held_to_the_main_pack() {
    const SIDE: u32 = 0x5000_0900;
    let mut inv = carrying(vec![salvage(OLD, "Main Goblet", ME)]);
    inv.packs.push(Pack {
        id: SIDE,
        slots: 24,
        used: 0,
    });
    put(&mut inv, salvage(OLD + 1, "Side Goblet", SIDE));
    let mut e = salvaging(true, inv);
    option(&mut e, "rynth_salvage_main_only", "yes");
    option(&mut e, "rynth_salvage_now", "force");
    e.run(40);
    assert_eq!(salvaged(&e), [vec![OLD]]);
}

#[test]
fn stopping_looting_or_the_switch_drops_salvage_asked_for() {
    for by_switch in [false, true] {
        let mut e = salvaging(true, carrying(vec![salvage(OLD, "Old Goblet", ME)]));
        option(&mut e, "rynth_salvage_now", "force");
        e.run(3);
        assert!(said(&e, "Salvaging 1 item."), "{:?}", notes(&e));
        if by_switch {
            option(&mut e, "rynth_salvage_carried", "no");
            option(&mut e, "rynth_salvage_carried", "yes");
        } else {
            e.switch(BotFeature::Loot, false).expect("allowed");
            e.switch(BotFeature::Loot, true).expect("allowed");
        }
        e.run(60);
        assert!(salvaged(&e).is_empty(), "{by_switch}");
    }
}

#[test]
fn salvage_by_command_waits_for_nothing_without_a_tool() {
    let mut inv = carrying(vec![salvage(OLD, "Old Goblet", ME)]);
    inv.salvage_tool = None;
    let mut e = salvaging(true, inv);
    option(&mut e, "rynth_salvage_now", "force");
    e.run(20);
    assert!(said(&e, "there is no salvaging tool"));
    e.inv.salvage_tool = Some(UST);
    e.run(60);
    assert!(salvaged(&e).is_empty());
}

/// A corpse with one item to salvage, whose pickup is not answered or is refused.
fn on_the_way(refuse: Option<&str>) -> Errands {
    let mut inv = tooled();
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge", 5.0),
        vec![salvage(SWORD, "Gold Goblet", CORPSE)],
    );
    let mut e = errands(inv);
    match refuse {
        Some(why) => e.refuse.push((SWORD, why.to_owned())),
        None => e.silent.push(SWORD),
    }
    for _ in 0..100 {
        e.run(1);
        if !taken(&e).is_empty() {
            break;
        }
    }
    assert_eq!(taken(&e), [SWORD]);
    e.run(1);
    e
}

/// The item turns up in the pack with its corpse gone.
fn turns_up(e: &mut Errands) {
    let mut t = crate::sample_loot::take_out(&mut e.inv, SWORD).expect("there");
    t.container = ME;
    put(&mut e.inv, t);
    e.inv.containers.clear();
}

#[test]
fn salvage_that_arrives_after_its_corpse_is_gone_is_still_salvaged() {
    let mut e = on_the_way(None);
    turns_up(&mut e);
    e.run(400);
    assert_eq!(salvaged(&e), [vec![SWORD]]);
}

#[test]
fn salvage_whose_pickup_was_refused_is_not_salvaged_if_the_player_takes_it() {
    let mut e = on_the_way(Some("You must complete a quest first (0x043E)"));
    turns_up(&mut e);
    e.run(80);
    assert!(salvaged(&e).is_empty(), "{:?}", salvaged(&e));
}

#[test]
fn looted_salvage_put_on_before_it_goes_is_kept_with_a_line() {
    let mut inv = tooled();
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge", 5.0),
        vec![salvage(SWORD, "Gold Goblet", CORPSE)],
    );
    let mut e = errands(inv);
    for _ in 0..100 {
        e.run(1);
        if e.inv.items[&SWORD].container == ME {
            break;
        }
    }
    e.inv.items.get_mut(&SWORD).expect("taken").worn = true;
    e.run(80);
    assert!(salvaged(&e).is_empty());
    assert!(said(
        &e,
        "The Gold Goblet is not salvaged because you are wearing it."
    ));
}

#[test]
fn a_chest_picked_up_with_looting_off_is_only_taken_from() {
    use crate::sample_loot::take_out;
    use std::time::Duration;

    let mut inv = tooled();
    let mut chest = corpse(CORPSE, "Chest", 2.0);
    chest.source = Source::Chest;
    chest.open = true;
    add_corpse(
        &mut inv,
        chest,
        vec![
            keep(SWORD, "Sword", CORPSE),
            salvage(RING, "Gold Ring", CORPSE),
            thing(CLOAK, "Cloak", CORPSE),
        ],
    );
    let mut pickup = super::ChestPickup::new(&RynthSettings::default(), CORPSE, Duration::ZERO);
    let (mut sent, mut done) = (Vec::new(), None);
    for tick in 0..200 {
        let now = Duration::from_millis(tick * 100);
        match pickup.step(&inv, now) {
            super::PickupStep::Wait => {}
            super::PickupStep::Send(command, _) => {
                if let Command::Take { item, container } = command {
                    let mut t = take_out(&mut inv, item).expect("in the chest");
                    t.container = container;
                    put(&mut inv, t);
                    sent.push(item);
                } else {
                    panic!("only takes: {command:?}");
                }
                pickup.answered(&inv, None, now);
            }
            super::PickupStep::Done { took, .. } => {
                done = Some(took);
                break;
            }
        }
    }
    sent.sort_unstable();
    assert_eq!(sent, [SWORD, RING]);
    assert_eq!(done, Some(2));
}

#[test]
fn a_full_chest_picked_up_from_a_slow_server_is_taken_whole() {
    use crate::sample_loot::take_out;
    use std::time::Duration;
    let mut inv = inventory(100);
    inv.capacity = 10_000;
    let mut chest = corpse(CORPSE, "Chest", 2.0);
    (chest.source, chest.open) = (Source::Chest, true);
    let items = (0..60).map(|n| keep(SWORD + n, "Sword", CORPSE)).collect();
    add_corpse(&mut inv, chest, items);
    let mut pickup = super::ChestPickup::new(&RynthSettings::default(), CORPSE, Duration::ZERO);
    let (mut asked, mut took) = (None, None);
    for tick in 0..4000 {
        let now = Duration::from_millis(tick * 100);
        if let Some((item, container, _)) = asked.take_if(|(_, _, at)| tick >= *at + 25) {
            let mut t = take_out(&mut inv, item).expect("in the chest");
            t.container = container;
            put(&mut inv, t);
            pickup.answered(&inv, None, now);
        }
        match pickup.step(&inv, now) {
            super::PickupStep::Send(Command::Take { item, container }, _) => {
                asked = Some((item, container, tick));
            }
            super::PickupStep::Done { took: n, .. } => {
                took = Some(n);
                break;
            }
            _ => {}
        }
    }
    assert_eq!(took, Some(60));
}

#[test]
fn pickup_with_macro_off_counts_a_keep_per_day_rule_over_every_chest() {
    use crate::sample_loot::take_out;
    use std::time::Duration;
    let store = super::per_day::PerDayShared::default();
    let now_ms = 1_796_040_000_000;
    let mut took = 0;
    for _ in 0..2 {
        let mut inv = inventory(20);
        let mut chest = corpse(CORPSE, "Chest", 2.0);
        (chest.source, chest.open) = (Source::Chest, true);
        let mut map = judged(
            thing(SWORD, "Treasure Map", CORPSE),
            Verdict::KeepUpTo(1),
            "Maps",
        );
        if let Some(j) = map.judged.as_mut() {
            j.per_day = Some(("Maps".to_owned(), 24));
        }
        add_corpse(&mut inv, chest, vec![map]);
        let mut pickup = super::ChestPickup::new(&RynthSettings::default(), CORPSE, Duration::ZERO)
            .counting(store.clone(), now_ms);
        for tick in 0..200 {
            let now = Duration::from_millis(tick * 100);
            match pickup.step(&inv, now) {
                super::PickupStep::Send(Command::Take { item, container }, _) => {
                    let mut t = take_out(&mut inv, item).expect("in the chest");
                    t.container = container;
                    put(&mut inv, t);
                    took += 1;
                    pickup.answered(&inv, None, now);
                }
                super::PickupStep::Done { .. } => break,
                _ => {}
            }
        }
    }
    assert_eq!(took, 1);
    assert_eq!(store.lock().unwrap().count("Maps", 24, now_ms + 1), 1);
}

#[test]
fn an_attuned_item_or_one_from_a_corpse_whose_killer_is_not_known_is_never_drained() {
    let mut inv = inventory(20);
    put(&mut inv, thing(STONE, "Mana Stone", ME));
    let mut ring = magical(RING, "Glowing Ring", CORPSE, 3000);
    ring.attuned = true;
    add_corpse(
        &mut inv,
        my_kill(CORPSE, "Corpse of a Drudge", 2.0),
        vec![ring],
    );
    let mut e = errands(inv);
    e.run(150);
    assert!(drains(&e).is_empty(), "{:?}", e.commands());

    let mut inv = inventory(20);
    put(&mut inv, thing(STONE, "Mana Stone", ME));
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of a Drudge", 2.0),
        vec![magical(RING, "Glowing Ring", CORPSE, 3000)],
    );
    let mut e = errands(inv);
    e.run(150);
    assert!(drains(&e).is_empty(), "{:?}", e.commands());
}

// What the audit of RynthSuite against Pyreal's own item features found.

fn character(set: impl FnOnce(&mut crate::character::Character)) -> crate::character::Character {
    let mut c = crate::character::Character {
        stance: crate::character::Stance::Magic,
        ..Default::default()
    };
    set(&mut c);
    c
}

fn peace_asked(e: &Errands) -> usize {
    e.commands()
        .iter()
        .filter(|c| matches!(c, Command::Fight(false)))
        .count()
}

#[test]
fn the_switch_to_peace_waits_for_a_cast_under_way() {
    let mut inv = inventory(20);
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge", 1.0),
        vec![keep(SWORD, "Sword", CORPSE)],
    );
    let mut e = errands(inv);
    e.world.obs.character = Some(std::sync::Arc::new(character(|c| c.busy = true)));
    e.run(40);
    assert_eq!(peace_asked(&e), 0, "{:?}", e.commands());
    assert!(opened(&e).is_empty());
    e.world.obs.character = Some(std::sync::Arc::new(character(|_| {})));
    e.run(60);
    assert_eq!(peace_asked(&e), 1, "{:?}", e.commands());
    assert_eq!(opened(&e), [CORPSE]);
}

#[test]
fn the_players_own_casts_count_as_fighting_and_hold_the_corpse_shut() {
    let mut inv = inventory(20);
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge", 1.0),
        vec![keep(SWORD, "Sword", CORPSE)],
    );
    let mut e = errands(inv);
    e.world.obs.character = Some(std::sync::Arc::new(character(|c| {
        c.stance = crate::character::Stance::Peace;
        c.cast_lately = true;
    })));
    e.run(40);
    assert!(opened(&e).is_empty(), "{:?}", e.commands());
    e.world.obs.character = None;
    e.run(40);
    assert_eq!(opened(&e), [CORPSE]);
}

#[test]
fn a_corpse_left_for_its_weight_is_not_called_unwanted() {
    let mut inv = inventory(20);
    let mut heavy = keep(SWORD, "Sword", CORPSE);
    heavy.burden = 5000;
    (inv.burden, inv.capacity) = (29_000, 10_000);
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge", 1.0),
        vec![heavy],
    );
    let mut e = errands(inv);
    e.run(60);
    let said = notes(&e);
    assert!(
        said.iter().any(|n| n.contains("any more weight")),
        "{said:?}"
    );
    assert!(!said.iter().any(|n| n.contains("was wanted")), "{said:?}");
}

#[test]
fn a_pause_in_the_middle_of_a_pickup_is_not_the_corpses_time() {
    let mut inv = inventory(20);
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge", 1.0),
        vec![keep(SWORD, "Sword", CORPSE), keep(RING, "Ring", CORPSE)],
    );
    let mut e = errands(inv);
    e.silent = vec![SWORD, RING];
    for _ in 0..100 {
        if taken(&e).is_empty() {
            e.run(1);
        }
    }
    e.engine.pause_because(&mut e.world, "You paused it.");
    e.run(300);
    e.silent.clear();
    e.engine.resume();
    e.run(100);
    assert!(e.inv.items[&SWORD].container == ME, "{:?}", notes(&e));
    assert!(e.inv.items[&RING].container == ME, "{:?}", notes(&e));
}

/// A looted corpse left open stays the looter's while the next one, asked for, does not open.
#[test]
fn an_open_that_fails_does_not_make_the_last_corpse_the_players() {
    let mut inv = inventory(20);
    for (id, item, metres) in [(CORPSE, SWORD, 1.0), (SECOND, RING, 1.5)] {
        add_corpse(
            &mut inv,
            corpse(id, "Corpse of Drudge", metres),
            vec![keep(item, "Sword", id)],
        );
    }
    let mut e = errands(inv);
    e.refuse = vec![(SECOND, "You're too busy!".to_owned())];
    for _ in 0..100 {
        if !opened(&e).contains(&SECOND) {
            e.run(1);
        }
    }
    assert_eq!(e.inv.open, Some(CORPSE));
    e.refuse.clear();
    e.run(200);
    assert_eq!(taken(&e), [SWORD, RING], "{:?}", e.commands());
}

/// A slow server opens a corpse only once the looter has given it up and asked for the next.
#[test]
fn a_corpse_that_opens_late_is_not_the_players() {
    let mut inv = inventory(20);
    for (id, item, metres) in [(CORPSE, SWORD, 1.0), (SECOND, RING, 1.5)] {
        add_corpse(
            &mut inv,
            corpse(id, "Corpse of Drudge", metres),
            vec![keep(item, "Sword", id)],
        );
    }
    let mut e = errands(inv);
    e.silent = vec![CORPSE];
    e.refuse = vec![(SECOND, "You're too busy!".to_owned())];
    for _ in 0..600 {
        if !opened(&e).contains(&SECOND) {
            e.run(1);
        }
    }
    assert!(opened(&e).contains(&SECOND), "{:?}", e.commands());
    e.inv.open = Some(CORPSE);
    e.inv.containers[0].open = true;
    e.refuse.clear();
    e.run(900);
    let mut got = taken(&e);
    got.sort_unstable();
    assert_eq!(got, [SWORD, RING], "{:?} {:?}", notes(&e), e.commands());
}

#[test]
fn a_container_the_player_opened_is_never_shut_by_the_looters_open() {
    let mut inv = inventory(20);
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge", 1.0),
        vec![keep(SWORD, "Sword", CORPSE)],
    );
    let mut fellows = killed_by(
        corpse(SECOND, "Corpse of Mite", 1.0),
        Source::Fellow,
        "Friend",
    );
    fellows.open = true;
    add_corpse(&mut inv, fellows, Vec::new());
    inv.open = Some(SECOND);
    let mut e = errands(inv);
    e.run(60);
    assert!(opened(&e).is_empty(), "{:?}", e.commands());
    // The player shuts it.
    e.inv.open = None;
    e.inv.containers.iter_mut().for_each(|c| c.open = false);
    e.run(60);
    assert_eq!(opened(&e), [CORPSE]);
    assert_eq!(taken(&e), [SWORD]);
}

#[test]
fn stacks_marked_differently_are_never_joined() {
    let mut inv = inventory(20);
    let marked = |id, stack, mark| {
        let mut t = part_stack(id, stack);
        t.mark = mark;
        t
    };
    put(&mut inv, marked(PEA, 90, Some(Mark::Keep)));
    put(&mut inv, marked(PEA + 1, 30, Some(Mark::Junk)));
    put(&mut inv, marked(PEA + 2, 5, Some(Mark::Junk)));
    put(&mut inv, marked(PEA + 3, 20, None));
    let mut e = errands(inv);
    e.run(60);
    assert_eq!(
        e.commands(),
        [Command::JoinSome {
            item: PEA + 2,
            target: PEA + 1,
            count: 5
        }]
    );
}

#[test]
fn items_on_the_sell_list_in_a_trade_or_a_split_are_never_stacked_or_crammed() {
    let mut inv = inventory(20);
    inv.packs.push(Pack {
        id: ME + 1,
        slots: 10,
        used: 0,
    });
    put(&mut inv, part_stack(PEA, 90));
    put(&mut inv, part_stack(PEA + 1, 30));
    put(&mut inv, thing(SWORD, "Sword", ME));
    inv.held = [PEA + 1, SWORD].into();
    let mut e = with(
        RynthSettings {
            auto_cram: true,
            ..RynthSettings::default()
        },
        inv,
    );
    e.run(60);
    let moved: Vec<u32> = e
        .commands()
        .iter()
        .filter_map(|c| match c {
            Command::Take { item, .. } | Command::JoinSome { item, .. } => Some(*item),
            _ => None,
        })
        .collect();
    assert_eq!(moved, [PEA], "only the free stack is crammed");
}

#[test]
fn nothing_is_stacked_or_crammed_while_a_shop_a_trade_or_any_container_is_open() {
    let setups: [fn(&mut Inventory); 3] = [
        |inv| {
            inv.shop = Some(crate::inventory::Shop {
                vendor: 0x8000_0950,
                buys: 0,
                wares: Vec::new(),
            });
        },
        |inv| inv.trading = true,
        |inv| inv.open = Some(0x8000_0960),
    ];
    for setup in setups {
        let mut inv = inventory(20);
        put(&mut inv, part_stack(PEA, 90));
        put(&mut inv, part_stack(PEA + 1, 5));
        setup(&mut inv);
        let mut e = errands(inv);
        e.run(40);
        assert!(e.commands().is_empty(), "{:?}", e.commands());
        e.inv.shop = None;
        e.inv.trading = false;
        e.inv.open = None;
        e.run(30);
        assert_eq!(e.commands().len(), 1, "{:?}", e.commands());
    }
}

#[test]
fn cramming_never_takes_an_item_back_out_of_a_side_pack() {
    let mut inv = inventory(20);
    inv.packs.push(Pack {
        id: ME + 1,
        slots: 10,
        used: 1,
    });
    inv.packs.push(Pack {
        id: ME + 2,
        slots: 10,
        used: 0,
    });
    put(&mut inv, thing(SWORD, "Sword", ME + 1));
    let mut e = with(
        RynthSettings {
            auto_cram: true,
            ..RynthSettings::default()
        },
        inv,
    );
    e.run(60);
    assert!(e.commands().is_empty(), "{:?}", e.commands());
}

/// What went to the salvage panel and what went straight to the server, in order.
fn salvage_route(e: &Errands) -> Vec<String> {
    e.commands()
        .iter()
        .filter_map(|c| match c {
            Command::OpenSalvagePanel => Some("open".to_owned()),
            Command::SalvageInPanel(ids) => Some(format!("panel {}", ids.len())),
            Command::Salvage(ids) => Some(format!("direct {}", ids.len())),
            _ => None,
        })
        .collect()
}

fn two_goblets() -> Inventory {
    let mut inv = tooled();
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge", 5.0),
        vec![
            salvage(SWORD, "Gold Goblet", CORPSE),
            salvage(RING, "Gold Ring", CORPSE),
        ],
    );
    inv
}

#[test]
fn salvage_without_the_panel_is_on_by_default_and_never_opens_the_panel() {
    assert!(RynthSettings::default().salvage_without_panel);
    let mut e = errands(two_goblets());
    e.run(80);
    assert_eq!(salvage_route(&e), ["direct 2"]);
}

#[test]
fn with_salvage_without_the_panel_off_the_panel_opens_and_the_batch_goes_through_it() {
    let settings = RynthSettings {
        salvage_without_panel: false,
        ..RynthSettings::default()
    };
    let mut e = with(settings, two_goblets());
    e.run(80);
    assert_eq!(salvage_route(&e), ["open", "panel 2"]);
    assert!(!e.inv.items.contains_key(&SWORD));
    assert!(!e.inv.items.contains_key(&RING));
}

#[test]
fn through_the_panel_a_batch_holds_one_material() {
    let mut inv = two_goblets();
    inv.items.get_mut(&RING).expect("ring").extra.material = GOLD + 1;
    let settings = RynthSettings {
        salvage_without_panel: false,
        ..RynthSettings::default()
    };
    let mut e = with(settings, inv);
    e.run(120);
    // The goblet and the ring of another material go in two batches (the second with the bag
    // the first made, of its own material).
    let route = salvage_route(&e);
    assert_eq!(
        route.iter().filter(|r| r.starts_with("panel")).count(),
        2,
        "{route:?}"
    );
    assert_eq!(
        route.iter().filter(|r| *r == "open").count(),
        1,
        "{route:?}"
    );
    assert!(!route.iter().any(|r| r.starts_with("direct")), "{route:?}");
}

#[test]
fn a_salvage_panel_that_does_not_open_sends_the_batch_to_the_server_instead() {
    let settings = RynthSettings {
        salvage_without_panel: false,
        ..RynthSettings::default()
    };
    let mut e = with(settings, two_goblets());
    e.refuse.push((UST, "You can't do that now".into()));
    e.run(80);
    assert_eq!(salvage_route(&e), ["open", "direct 2"]);
    assert!(
        notes(&e)
            .iter()
            .any(|n| n.contains("salvage panel did not open")),
        "{:?}",
        notes(&e)
    );
}

// Loot Nearby Chests.

const PICK: u32 = 0x5000_0300;

fn nearby_on() -> RynthSettings {
    RynthSettings {
        nearby_chests: true,
        chest_relock_seconds: 60,
        ..RynthSettings::default()
    }
}

fn opens(e: &Errands) -> usize {
    e.commands()
        .iter()
        .filter(|c| matches!(c, Command::Use(CHEST)))
        .count()
}

fn uses_on_chest(e: &Errands) -> Vec<u32> {
    e.commands()
        .iter()
        .filter_map(|c| match c {
            Command::UseOn {
                item,
                target: CHEST,
            } => Some(*item),
            _ => None,
        })
        .collect()
}

#[test]
fn a_nearby_chest_is_opened_looted_and_left_alone_until_it_resets() {
    let mut inv = inventory(20);
    let mut chest = locked_chest();
    chest.locked = false;
    chest.described = false;
    add_corpse(&mut inv, chest, vec![keep(SWORD, "Sword", CHEST)]);
    let mut e = with(nearby_on(), inv);
    e.run(100);
    assert!(
        e.commands().contains(&Command::Appraise(CHEST)),
        "{:?}",
        e.commands()
    );
    assert_eq!(taken(&e), [SWORD], "{:?}", notes(&e));
    assert!(notes(&e).iter().any(|n| n.contains("looted the Chest")));
    // It keeps its turn while the lock's answer settles.
    let ends = e
        .engine
        .log()
        .lines()
        .filter(|l| l.text.contains("finished"))
        .count();
    assert_eq!(ends, 0);
    // Left alone: not opened again inside the re-lock wait.
    let opened = opens(&e);
    e.run(200);
    assert_eq!(opens(&e), opened, "{:?}", e.commands());
}

#[test]
fn a_locked_nearby_chest_tries_each_key_once_then_a_lockpick() {
    let mut inv = inventory(20);
    put(&mut inv, thing(KEY, "Legendary Key", ME));
    put(&mut inv, thing(KEY + 1, "Rusted Key", ME));
    let mut pick = thing(PICK, "Reliable Lockpick", ME);
    pick.lockpick = true;
    put(&mut inv, pick);
    for k in [KEY, KEY + 1] {
        if let Some(t) = inv.items.get_mut(&k) {
            t.key = true;
        }
    }
    let mut chest = locked_chest();
    chest.resist = Some(100);
    chest.pick_percent = Some(80);
    add_corpse(&mut inv, chest, vec![keep(SWORD, "Sword", CHEST)]);
    let mut e = with(nearby_on(), inv);
    e.fits.push((PICK, CHEST));
    e.run(200);
    assert_eq!(uses_on_chest(&e), [KEY, KEY + 1, PICK], "{:?}", notes(&e));
    assert_eq!(taken(&e), [SWORD], "{:?}", notes(&e));
}

#[test]
fn a_nearby_chest_no_key_fits_and_no_lockpick_opens_is_skipped_for_ten_minutes() {
    let mut inv = inventory(20);
    put(&mut inv, thing(KEY, "Legendary Key", ME));
    if let Some(t) = inv.items.get_mut(&KEY) {
        t.key = true;
    }
    let mut chest = locked_chest();
    chest.resist = Some(100);
    chest.pick_percent = Some(80);
    add_corpse(&mut inv, chest, vec![keep(SWORD, "Sword", CHEST)]);
    let mut e = with(nearby_on(), inv);
    e.run(100);
    assert_eq!(uses_on_chest(&e), [KEY]);
    assert!(
        notes(&e)
            .iter()
            .any(|n| n.contains("skipped the Chest because no key fits and you carry no lockpick")),
        "{:?}",
        notes(&e)
    );
    // The key that did not fit is never tried on it again, and nothing is tried for a while.
    e.run(300);
    assert_eq!(uses_on_chest(&e), [KEY]);
    assert_eq!(opens(&e), 0);
}

#[test]
fn with_loot_nearby_chests_off_a_shut_chest_is_left_alone() {
    let mut inv = inventory(20);
    let mut chest = locked_chest();
    chest.locked = false;
    add_corpse(&mut inv, chest, vec![keep(SWORD, "Sword", CHEST)]);
    let mut e = errands(inv);
    e.run(100);
    assert_eq!(opens(&e), 0, "{:?}", e.commands());
    assert!(!e.commands().contains(&Command::Appraise(CHEST)));
}

#[test]
fn a_lock_is_picked_at_half_a_chance_or_better_as_rynthai_judges_it() {
    use super::nearby::pick_tries;
    assert_eq!(
        pick_tries(Some((200, true)), true, true, Some(200), None),
        Ok(3)
    );
    assert!(pick_tries(Some((199, true)), true, true, Some(200), None).is_err());
    assert_eq!(
        pick_tries(Some((300, true)), true, true, Some(100), None),
        Ok(3)
    );
    assert!(pick_tries(Some((100, true)), true, true, Some(200), None)
        .is_err_and(|w| w.contains("too low")));
    // The server's own chance comes first.
    assert_eq!(
        pick_tries(Some((100, true)), true, true, Some(200), Some(60)),
        Ok(3)
    );
    assert!(pick_tries(Some((300, false)), true, true, Some(10), None)
        .is_err_and(|w| w.contains("isn't trained")));
    assert!(pick_tries(Some((300, true)), true, true, Some(9999), None).is_err());
    assert!(
        pick_tries(Some((300, true)), true, true, None, None).is_err(),
        "appraised, locked and no resistance"
    );
    assert_eq!(
        pick_tries(Some((300, true)), false, true, None, None),
        Ok(2),
        "not appraised"
    );
}

#[test]
fn a_nearby_chest_whose_way_set_off_a_trap_is_left_for_good() {
    let mut inv = inventory(20);
    let mut chest = locked_chest();
    chest.locked = false;
    add_corpse(&mut inv, chest, vec![keep(SWORD, "Sword", CHEST)]);
    let mut e = with(nearby_on(), inv);
    e.world.obs.hazard_hits = vec![crate::hazard::HazardHit {
        amount: 0,
        what: "Tusker's Friend".into(),
    }];
    e.run(1);
    e.world.obs.hazard_hits.clear();
    e.run(300);
    assert!(
        notes(&e).iter().any(|n| n
            .ends_with("the Chest was left because approaching it triggered the Tusker's Friend.")),
        "{:?}",
        notes(&e)
    );
    assert!(taken(&e).is_empty(), "{:?}", e.commands());
}

// Jump When Looting.

fn jumping(inv: Inventory) -> Errands {
    let settings = RynthSettings {
        jump_loot: true,
        ..RynthSettings::default()
    };
    let mut e = with(settings, inv);
    e.world.obs.character = Some(std::sync::Arc::new(crate::sample_combat::fighter()));
    e
}

fn two_items() -> Inventory {
    let mut inv = inventory(20);
    add_corpse(
        &mut inv,
        my_kill(CORPSE, "Corpse of Drudge", 2.0),
        vec![keep(SWORD, "Sword", CORPSE), keep(RING, "Ring", CORPSE)],
    );
    inv
}

/// The jumps and pickups sent, in order: `J` a jump, an item's id a pickup.
fn jumps_and_takes(e: &Errands) -> Vec<Option<u32>> {
    e.commands()
        .iter()
        .filter_map(|c| match c {
            Command::TapJump => Some(None),
            Command::Take { item, .. } => Some(Some(*item)),
            _ => None,
        })
        .collect()
}

#[test]
fn with_jump_when_looting_each_corpse_item_is_taken_just_after_a_jump() {
    let mut e = jumping(two_items());
    e.run(100);
    assert_eq!(
        jumps_and_takes(&e),
        [None, Some(SWORD), None, Some(RING)],
        "{:?}",
        e.commands()
    );
    assert_eq!(taken(&e), [SWORD, RING]);
}

#[test]
fn jump_when_looting_is_off_by_default_and_never_jumps_in_a_fight_or_with_health_low() {
    let mut e = errands(two_items());
    e.world.obs.character = Some(std::sync::Arc::new(crate::sample_combat::fighter()));
    e.run(100);
    assert!(!e.commands().contains(&Command::TapJump), "off by default");
    // Health under 80 percent: the pickups go without a jump.
    let mut e = jumping(two_items());
    let mut hurt = crate::sample_combat::fighter();
    hurt.health = (hurt.health.1 / 2, hurt.health.1);
    e.world.obs.character = Some(std::sync::Arc::new(hurt));
    e.run(100);
    assert!(
        !e.commands().contains(&Command::TapJump),
        "{:?}",
        e.commands()
    );
    assert_eq!(taken(&e), [SWORD, RING]);
}

#[test]
fn a_pickup_refused_after_a_jump_leaves_the_rest_of_the_corpse_without_one() {
    let mut e = jumping(two_items());
    e.refuse
        .push((SWORD, "You are too far away (0x0584)".into()));
    e.run(100);
    let seen = jumps_and_takes(&e);
    assert_eq!(seen.first(), Some(&None), "{seen:?}");
    assert_eq!(seen.get(1), Some(&Some(SWORD)), "{seen:?}");
    // The ring is taken with no jump before it.
    let ring = seen
        .iter()
        .position(|s| *s == Some(RING))
        .expect("the ring");
    assert_ne!(seen[ring - 1], None, "{seen:?}");
}

fn closes(e: &Errands) -> Vec<u32> {
    e.commands()
        .iter()
        .filter_map(|c| match c {
            Command::CloseContainer(id) => Some(*id),
            _ => None,
        })
        .collect()
}

#[test]
fn a_looted_corpse_is_shut_once_no_other_is_next() {
    let mut inv = inventory(20);
    for (c, item) in [(CORPSE, SWORD), (SECOND, RING)] {
        let near = corpse(c, "Corpse of Drudge", 1.0);
        add_corpse(&mut inv, near, vec![keep(item, "Sword", c)]);
    }
    let mut e = errands(inv);
    e.run(100);
    assert_eq!(taken(&e).len(), 2, "{:?}", e.commands());
    assert_eq!(closes(&e), [opened(&e)[1]], "{:?}", e.commands());
    assert_eq!(e.inv.open, None);
    // Shut, it is done with.
    e.run(100);
    assert_eq!(opened(&e).len(), 2, "{:?}", e.commands());
}

#[test]
fn a_corpse_the_player_opened_is_left_open() {
    let mut inv = inventory(20);
    let mut mine = corpse(CORPSE, "Corpse of Drudge", 1.0);
    mine.open = true;
    add_corpse(&mut inv, mine, vec![keep(SWORD, "Sword", CORPSE)]);
    inv.open = Some(CORPSE);
    let mut e = errands(inv);
    e.run(100);
    assert_eq!(taken(&e), [SWORD]);
    assert!(closes(&e).is_empty(), "{:?}", e.commands());
}

#[test]
fn a_nearby_chest_is_left_shut_while_the_pack_is_full() {
    let mut inv = inventory(20);
    let mut key = thing(KEY, "Rusted Key", ME);
    key.key = true;
    put(&mut inv, key);
    add_corpse(&mut inv, locked_chest(), vec![keep(SWORD, "Sword", CHEST)]);
    inv.packs[0].used = 20;
    let mut e = with(nearby_on(), inv);
    e.run(100);
    assert!(e.commands().is_empty(), "{:?}", e.commands());
    e.inv.packs[0].used = 5;
    e.run(100);
    assert_eq!(uses_on_chest(&e), [KEY], "{:?}", notes(&e));
}

/// The packs each pickup of `e` went for, in order.
fn packs_used(e: &Errands) -> Vec<(u32, u32)> {
    e.commands()
        .iter()
        .filter_map(|c| match c {
            Command::Take { item, container } => Some((*item, *container)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_pack_is_ruled_out_by_two_items_and_never_by_one() {
    let side = ME + 1;
    let world = |refused: &[u32]| {
        let mut inv = inventory(20);
        inv.packs.push(Pack {
            id: side,
            slots: 24,
            used: 0,
        });
        let items = vec![
            keep(SWORD, "Sword", CORPSE),
            keep(RING, "Ring", CORPSE),
            keep(CLOAK, "Cloak", CORPSE),
        ];
        add_corpse(&mut inv, corpse(CORPSE, "Corpse of Drudge", 1.0), items);
        let mut e = errands(inv);
        e.refuse = refused.iter().map(|i| (*i, "no".to_owned())).collect();
        e.run(150);
        e
    };
    // One item no pack takes: the others still go to the main pack.
    let one = world(&[SWORD]);
    let used = packs_used(&one);
    assert_eq!(used[..2], [(SWORD, ME), (SWORD, side)], "{used:?}");
    assert!(used.contains(&(RING, ME)) && used.contains(&(CLOAK, ME)));
    // Two items the main pack would not take: it is the pack.
    let pack = world(&[ME]);
    let used = packs_used(&pack);
    let tries = [(SWORD, ME), (SWORD, side), (RING, ME), (RING, side)];
    assert_eq!(used[..4], tries, "{used:?}");
    assert_eq!(used[4..], [(CLOAK, side)], "{used:?}");
}

#[test]
fn a_corpse_that_shuts_and_opens_again_gets_its_time_afresh() {
    let mut inv = inventory(20);
    let wand = judged(thing(SWORD, "Wand", CORPSE), Verdict::Appraise, "Wands");
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge", 1.0),
        vec![wand],
    );
    let mut e = errands(inv);
    e.silent = vec![SWORD];
    let mut left = |shut: bool| {
        e.run(80);
        if shut {
            e.inv.open = None;
            e.inv.containers.iter_mut().for_each(|c| c.open = false);
        }
        notes(&e).iter().any(|n| n.contains("appraisal never came"))
    };
    // The 12 s a corpse is given run from the last time it opened.
    assert!(!left(true));
    assert!(!left(true));
    assert!(!left(false));
    assert!(left(false));
}

#[test]
fn a_kill_holds_the_character_for_no_corpse_in_the_rare_modes() {
    for (rares_mode, only_rare_corpses, waits) in [
        (false, false, true),
        (true, false, false),
        (false, true, false),
    ] {
        let settings = RynthSettings {
            rares_mode,
            only_rare_corpses,
            ..RynthSettings::default()
        };
        let mut e = with(settings, inventory(20));
        e.world.obs.combat = vec![pyreal_plugin_api::CombatEvent::Kill {
            id: 7,
            name: "Drudge".into(),
            own: true,
        }];
        e.run(1);
        e.world.obs.combat.clear();
        e.run(5);
        let on_way = e
            .engine
            .log()
            .lines()
            .any(|l| l.text.contains("corpse may be on its way"));
        assert_eq!(on_way, waits, "{rares_mode} {only_rare_corpses}");
    }
}

#[test]
fn a_ground_item_refused_is_tried_three_times_and_a_quests_once() {
    for (why, sent) in [("no", 3), ("too recently (0x043E)", 1)] {
        let mut inv = inventory(20);
        lies(&mut inv, keep(LYING, "Sword", 0), 3.0, true);
        let settings = RynthSettings {
            ground_loot: true,
            ..RynthSettings::default()
        };
        let mut e = with(settings, inv);
        e.refuse.push((LYING, why.to_owned()));
        e.run(400);
        assert_eq!(taken(&e).len(), sent, "{why}: {:?}", e.commands());
    }
}

#[test]
fn another_copy_of_a_scroll_that_would_not_be_read_is_left() {
    let scroll = |id, container| {
        let mut t = thing(id, "Scroll of Strength Self I", container);
        t.learn = Some(2);
        t
    };
    let mut inv = inventory(20);
    put(&mut inv, scroll(SWORD, ME));
    let mut e = errands(inv);
    e.refuse.push((SWORD, "failed".to_owned()));
    e.run(300);
    assert!(notes(&e).iter().any(|n| n.contains("could not be read")));
    // The player gives the first away.
    crate::sample_loot::take_out(&mut e.inv, SWORD);
    let near = corpse(CORPSE, "Corpse of Drudge", 1.0);
    add_corpse(&mut e.inv, near, vec![scroll(RING, CORPSE)]);
    e.run(100);
    assert!(taken(&e).is_empty(), "{:?}", e.commands());
}

#[test]
fn the_next_corpse_opens_once_the_character_stands_again_after_a_pickup() {
    let mut inv = inventory(20);
    for (id, item) in [(CORPSE, SWORD), (CORPSE + 1, RING)] {
        add_corpse(
            &mut inv,
            my_kill(id, "Corpse of a Drudge", 2.0),
            vec![keep(item, "Thing", id)],
        );
    }
    let mut e = errands(inv);
    let (mut took, mut next) = (None, None);
    for tick in 0..400 {
        e.run(1);
        if took.is_none() && !taken(&e).is_empty() {
            took = Some(tick);
        }
        if next.is_none() && opened(&e).len() > 1 {
            next = Some(tick);
        }
    }
    let ticks = next.expect("opened") - took.expect("taken");
    let waited = std::time::Duration::from_millis(100) * ticks;
    assert!(waited >= super::PICKUP_RETURN, "{waited:?}");
    assert!(waited < super::PICKUP_RETURN * 3, "{waited:?}");
}

/// A glyph the first rule sells, stacking to a hundred. A wider Keep rule matches it too.
fn sell(id: u32, name: &str, container: u32) -> Thing {
    let mut t = judged(
        thing(id, name, container),
        Verdict::Sell,
        "Untrained glyphs",
    );
    t.class = 7;
    t.max_stack = 100;
    if let Some(j) = t.judged.as_mut() {
        j.kept_by = Some(crate::inventory::KeptBy {
            rule: "Every other glyph".to_owned(),
            how: crate::inventory::KeepMatch::Matches,
        });
    }
    t
}

/// A looter with Mark Sell Loot As Junk `on`, over a corpse of `spoils` and a pack of `had`, and
/// its notes of what to mark.
fn marking(
    on: bool,
    had: Vec<Thing>,
    spoils: Vec<Thing>,
) -> (Errands, super::sell_marks::SellMarksShared) {
    let mut inv = inventory(20);
    for t in had {
        put(&mut inv, t);
    }
    add_corpse(&mut inv, corpse(CORPSE, "Corpse of Drudge", 5.0), spoils);
    let loot = super::RynthLoot::new(RynthSettings {
        mark_sell_junk: on,
        ..RynthSettings::default()
    });
    let marks = loot.sell_marks_shared();
    let mut e = Errands::looter(loot, inv);
    e.switch(BotFeature::Loot, true).expect("allowed");
    (e, marks)
}

fn to_mark(e: &Errands, marks: &super::sell_marks::SellMarksShared) -> Vec<u32> {
    let now = crate::Clock::now(&*e.clock);
    marks.lock().unwrap().arrived(&e.inv, now)
}

#[test]
fn sell_loot_is_marked_junk_once_and_only_with_the_setting_on() {
    for on in [true, false] {
        let (mut e, marks) = marking(
            on,
            Vec::new(),
            vec![
                sell(SWORD, "Glyph of Shield", CORPSE),
                keep(RING, "Ring", CORPSE),
            ],
        );
        e.run(60);
        assert_eq!(taken(&e).len(), 2);
        let want = if on { vec![SWORD] } else { Vec::new() };
        assert_eq!(to_mark(&e, &marks), want, "{on}");
        assert!(to_mark(&e, &marks).is_empty(), "each pickup marks once");
        assert!(!marks.lock().unwrap().waits());
    }
}

/// The mark the player took off a stack stays off when more join it.
#[test]
fn a_joined_stack_is_marked_by_the_same_sell_rule_alone_and_never_again() {
    let glyph = "Glyph of Shield";
    let run = |had: Thing| {
        let (mut e, marks) = marking(true, vec![had], vec![sell(SWORD, glyph, CORPSE)]);
        e.run(60);
        assert_eq!(taken(&e), [SWORD]);
        assert_eq!(e.inv.items[&CLOAK].stack, 2, "joined");
        (to_mark(&e, &marks), e, marks)
    };
    let (marked, mut e, marks) = run(sell(CLOAK, glyph, ME));
    assert_eq!(marked, [CLOAK]);
    add_corpse(
        &mut e.inv,
        corpse(SECOND, "Corpse of Mite", 5.0),
        vec![sell(RING, glyph, SECOND)],
    );
    e.run(60);
    assert_eq!(e.inv.items[&CLOAK].stack, 3, "joined");
    assert!(to_mark(&e, &marks).is_empty(), "the player took it off");

    let mut other = sell(CLOAK, glyph, ME);
    other.judged = Some(Judgement::new(Verdict::Sell, Some("Another".into())));
    assert!(run(other).0.is_empty(), "another Sell rule's");
    let mut kept = sell(CLOAK, glyph, ME);
    kept.mark = Some(Mark::Keep);
    assert!(run(kept).0.is_empty(), "marked Keep");
}

/// The Junk mark on a carried item, which its kind on a corpse shows too, leaves the next ones
/// only with the setting off.
#[test]
fn a_junk_mark_does_not_leave_what_a_sell_rule_takes_with_the_setting_on() {
    let junk = |mut t: Thing| {
        t.mark = Some(Mark::Junk);
        t
    };
    for on in [true, false] {
        let (mut e, marks) = marking(
            on,
            vec![junk(sell(CLOAK, "Glyph of Shield", ME))],
            vec![
                junk(sell(SWORD, "Glyph of Shield", CORPSE)),
                junk(keep(RING, "Ring", CORPSE)),
            ],
        );
        e.run(60);
        let want = if on { vec![SWORD] } else { Vec::new() };
        assert_eq!(taken(&e), want, "{on}");
        assert!(
            to_mark(&e, &marks).is_empty(),
            "the stack is marked already"
        );
    }
}

#[test]
fn a_rare_a_refused_pickup_and_one_that_never_comes_are_not_marked() {
    let mut rare = sell(SWORD, "Rare", CORPSE);
    rare.never_sell = Some(NeverSell::Rare);
    let (mut e, marks) = marking(true, Vec::new(), vec![rare]);
    e.run(60);
    assert_eq!(taken(&e), [SWORD]);
    assert!(to_mark(&e, &marks).is_empty(), "a rare");

    let (mut e, marks) = marking(
        true,
        Vec::new(),
        vec![sell(SWORD, "Glyph of Shield", CORPSE)],
    );
    e.refuse = vec![(SWORD, "It is stuck.".to_owned())];
    e.run(200);
    assert!(to_mark(&e, &marks).is_empty(), "refused");
    assert!(!marks.lock().unwrap().waits());
}

/// One that reaches the pack after its corpse is gone is marked all the same.
#[test]
fn a_sell_pickup_that_arrives_after_its_corpse_closed_is_marked() {
    let glyph = sell(SWORD, "Glyph of Shield", CORPSE);
    let (mut e, marks) = marking(true, Vec::new(), vec![glyph.clone()]);
    e.silent.push(SWORD);
    for _ in 0..60 {
        if !taken(&e).is_empty() {
            break;
        }
        e.run(1);
    }
    assert_eq!(taken(&e), [SWORD]);
    e.inv.containers.clear();
    e.inv.items.remove(&SWORD);
    e.run(5);
    assert!(to_mark(&e, &marks).is_empty(), "not here yet");
    put(
        &mut e.inv,
        Thing {
            container: ME,
            ..glyph
        },
    );
    e.run(5);
    assert_eq!(to_mark(&e, &marks), [SWORD]);
}
