//! Auto-Loot over recorded inventories and the fake clock: Keep and Junk marks, profile rules
//! matched and not, items too heavy or refused left once with a line, stacks joined, corpses by
//! id, the work spread over ticks, salvage and bags, the pack filling up, the gate and the row.

use pyreal_plugin_api::{AutoDomain, BotFeature, BotRule, DomainRule};

use crate::inventory::{Mark, Source, Verdict};
use crate::sample_loot::{
    add_corpse, bag, corpse, inventory, judged, put, thing, Errands, ME, SIDE, UST,
};
use crate::{Command, HardStop, LineKind, LootSettings, Pack, Phase, SellSettings, Settings};

const CORPSE: u32 = 0x8000_2000;
const SECOND: u32 = 0x8000_2001;
const THIRD: u32 = 0x8000_2002;

fn errands(inv: crate::Inventory) -> Errands {
    with(LootSettings::default(), inv)
}

fn with(loot: LootSettings, inv: crate::Inventory) -> Errands {
    let mut e = Errands::new(loot, SellSettings::default(), inv, Settings::default());
    e.switch(BotFeature::Loot, true).expect("allowed");
    e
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

fn notes(e: &Errands) -> Vec<String> {
    e.engine
        .log()
        .lines()
        .filter(|l| l.kind == LineKind::Note)
        .map(|l| l.text.clone())
        .collect()
}

fn in_pack(e: &Errands, id: u32) -> bool {
    e.inv.items.get(&id).is_some_and(|t| t.container == ME)
}

#[test]
fn keep_and_junk_marks_and_the_profiles_rules_decide_what_is_taken() {
    let mut inv = inventory(20);
    // One carried Mana Charge already.
    put(&mut inv, thing(0x5000_0100, "Mana Charge", ME));
    let mut keep_marked = thing(0x8000_0001, "Black Opal", CORPSE);
    keep_marked.mark = Some(Mark::Keep);
    let mut junk_marked = judged(
        thing(0x8000_0002, "Rusty Sword", CORPSE),
        Verdict::Keep,
        "Weapons",
    );
    junk_marked.mark = Some(Mark::Junk);
    let kept = judged(
        thing(0x8000_0003, "Silver Ring", CORPSE),
        Verdict::Keep,
        "Rings",
    );
    let not_matched = thing(0x8000_0004, "Torn Cloak", CORPSE);
    let mut up_to = judged(
        thing(0x8000_0005, "Mana Charge", CORPSE),
        Verdict::KeepUpTo(1),
        "Charges",
    );
    up_to.class = 0x0100;
    let mut up_to_short = judged(
        thing(0x8000_0006, "Pyreal Mote", CORPSE),
        Verdict::KeepUpTo(3),
        "Motes",
    );
    up_to_short.class = 0x0200;
    let sell = judged(
        thing(0x8000_0007, "Gold Bracelet", CORPSE),
        Verdict::Sell,
        "Sell",
    );
    let salvage = judged(
        thing(0x8000_0008, "Iron Mace", CORPSE),
        Verdict::Salvage,
        "Salvage",
    );
    let no_loot = judged(
        thing(0x8000_0009, "Dirty Rag", CORPSE),
        Verdict::Leave,
        "Trash",
    );
    // The carried charge is of the Mana Charge's class.
    inv.items.get_mut(&0x5000_0100).expect("charge").class = 0x0100;
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge Skulker", 5.0),
        vec![
            keep_marked,
            junk_marked,
            kept,
            not_matched,
            up_to,
            up_to_short,
            sell,
            salvage,
            no_loot,
        ],
    );
    let mut e = errands(inv);
    e.engine.add(Box::new(crate::IdleActivity));
    e.run(60);
    assert_eq!(
        e.commands().first(),
        Some(&Command::Use(CORPSE)),
        "the corpse is opened first"
    );
    assert_eq!(
        taken(&e),
        [
            0x8000_0001,
            0x8000_0003,
            0x8000_0006,
            0x8000_0007,
            0x8000_0008
        ]
    );
    for id in [0x8000_0002, 0x8000_0004, 0x8000_0005, 0x8000_0009] {
        assert!(!in_pack(&e, id), "{id:#x} stays in the corpse");
    }
    assert!(notes(&e)
        .contains(&"Auto-Loot: Took 5 items from the Corpse of Drudge Skulker (#1).".to_owned()));
    assert!(
        !notes(&e).iter().any(|l| l.contains("was wanted")),
        "looted once, not judged again: {:#?}",
        notes(&e)
    );
    // Once done, the corpse is not opened again.
    let opens = e
        .commands()
        .iter()
        .filter(|c| **c == Command::Use(CORPSE))
        .count();
    e.run(30);
    assert_eq!(
        e.commands()
            .iter()
            .filter(|c| **c == Command::Use(CORPSE))
            .count(),
        opens
    );
}

#[test]
fn an_item_the_profile_cannot_decide_unseen_is_appraised_first() {
    let mut inv = inventory(20);
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Banderling", 4.0),
        vec![judged(
            thing(0x8000_0001, "Bone Wand", CORPSE),
            Verdict::Appraise,
            "",
        )],
    );
    let mut e = errands(inv);
    e.run(5);
    assert_eq!(
        e.commands(),
        [Command::Use(CORPSE), Command::Appraise(0x8000_0001)]
    );
    // Judged once the appraisal is in: the profile keeps it.
    let w = e.inv.items.get_mut(&0x8000_0001).expect("wand");
    *w = judged(w.clone(), Verdict::Keep, "Wands");
    e.run(10);
    assert_eq!(taken(&e), [0x8000_0001]);
    assert_eq!(
        e.commands()
            .iter()
            .filter(|c| matches!(c, Command::Appraise(_)))
            .count(),
        1,
        "appraised once"
    );
}

#[test]
fn an_item_too_heavy_or_refused_is_left_once_with_its_line() {
    let mut inv = inventory(20);
    let mut heavy = judged(
        thing(0x8000_0001, "Lugian Hammer", CORPSE),
        Verdict::Keep,
        "All",
    );
    heavy.burden = 3000;
    let unique = judged(
        thing(0x8000_0002, "Quest Key", CORPSE),
        Verdict::Keep,
        "All",
    );
    let quest = judged(
        thing(0x8000_0003, "Ancient Tome", CORPSE),
        Verdict::Keep,
        "All",
    );
    let silent = judged(
        thing(0x8000_0004, "Odd Stone", CORPSE),
        Verdict::Keep,
        "All",
    );
    let fine = judged(
        thing(0x8000_0005, "Silver Ring", CORPSE),
        Verdict::Keep,
        "All",
    );
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge Skulker", 3.0),
        vec![heavy, unique, quest, silent, fine],
    );
    let mut e = errands(inv);
    e.refuse.push((0x8000_0002, "refused (0x0584)".into()));
    e.refuse.push((0x8000_0003, "refused (0x043E)".into()));
    e.silent.push(0x8000_0004);
    // Long enough for the silent move to time out three times.
    for _ in 0..900 {
        e.run(1);
    }
    let lines = notes(&e);
    for line in [
        "Auto-Loot: Left the Lugian Hammer in the Corpse of Drudge Skulker (#1) because it is too heavy to carry.",
        "Auto-Loot: Left the Quest Key in the Corpse of Drudge Skulker (#1) because you can carry only one.",
        "Auto-Loot: Left the Ancient Tome in the Corpse of Drudge Skulker (#1) because you finished its quest too recently.",
        "Auto-Loot: Left the Odd Stone in the Corpse of Drudge Skulker (#1) because the server did not answer.",
    ] {
        assert_eq!(lines.iter().filter(|l| *l == line).count(), 1, "{line}: {lines:#?}");
    }
    let t = taken(&e);
    assert!(!t.contains(&0x8000_0001), "never sent: {t:x?}");
    assert_eq!(t.iter().filter(|i| **i == 0x8000_0002).count(), 1);
    assert_eq!(t.iter().filter(|i| **i == 0x8000_0003).count(), 1);
    assert_eq!(
        t.iter().filter(|i| **i == 0x8000_0004).count(),
        3,
        "two more tries after no answer"
    );
    assert!(in_pack(&e, 0x8000_0005));
    // Looting another corpse with the same items left never tries them again.
    assert_eq!(
        e.engine.state_of("auto-loot").map(|s| s.name()),
        Some("Idle")
    );
    let row = e
        .status()
        .feature(BotFeature::Loot)
        .expect("row")
        .report
        .clone();
    assert!(
        row.notes.iter().any(|n| n.contains("Odd Stone")),
        "the row shows the last lines: {row:?}"
    );
}

#[test]
fn a_stack_joins_a_carried_stack_with_room_and_otherwise_takes_a_slot() {
    let mut inv = inventory(20);
    let mut carried = thing(0x5000_0100, "Pyreal Mote", ME);
    carried.class = 0x0200;
    carried.max_stack = 25;
    carried.stack = 20;
    put(&mut inv, carried);
    let mut fits = judged(
        thing(0x8000_0001, "Pyreal Mote", CORPSE),
        Verdict::Keep,
        "Motes",
    );
    fits.class = 0x0200;
    fits.max_stack = 25;
    fits.stack = 5;
    let mut too_many = judged(
        thing(0x8000_0002, "Pyreal Mote", CORPSE),
        Verdict::Keep,
        "Motes",
    );
    too_many.class = 0x0200;
    too_many.max_stack = 25;
    too_many.stack = 10;
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Mite", 2.0),
        vec![fits, too_many],
    );
    let mut e = errands(inv);
    e.run(20);
    let moves: Vec<Command> = e
        .commands()
        .into_iter()
        .filter(|c| matches!(c, Command::Take { .. } | Command::Join { .. }))
        .collect();
    assert_eq!(
        moves,
        [
            Command::Join {
                item: 0x8000_0001,
                target: 0x5000_0100
            },
            Command::Take {
                item: 0x8000_0002,
                container: ME
            }
        ]
    );
    assert_eq!(e.inv.items[&0x5000_0100].stack, 25);
}

#[test]
fn two_monsters_of_one_name_are_two_corpses_looted_once_each_by_id() {
    let mut inv = inventory(20);
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge Skulker", 3.0),
        vec![judged(
            thing(0x8000_0001, "Silver Ring", CORPSE),
            Verdict::Keep,
            "All",
        )],
    );
    let mut e = errands(inv);
    e.run(20);
    assert_eq!(taken(&e), [0x8000_0001]);
    // The second drudge of the same name dies later, close by.
    add_corpse(
        &mut e.inv,
        corpse(SECOND, "Corpse of Drudge Skulker", 4.0),
        vec![judged(
            thing(0x8000_0002, "Gold Ring", SECOND),
            Verdict::Keep,
            "All",
        )],
    );
    e.run(20);
    assert_eq!(taken(&e), [0x8000_0001, 0x8000_0002]);
    let opened: Vec<Command> = e
        .commands()
        .into_iter()
        .filter(|c| matches!(c, Command::Use(_)))
        .collect();
    assert_eq!(opened, [Command::Use(CORPSE), Command::Use(SECOND)]);
}

#[test]
fn a_cleave_killing_three_loots_three_corpses_nearest_first() {
    let mut inv = inventory(20);
    for (i, (id, metres)) in [(CORPSE, 6.0), (SECOND, 2.0), (THIRD, 4.0)]
        .into_iter()
        .enumerate()
    {
        let item = 0x8000_0001 + u32::try_from(i).unwrap_or(0);
        add_corpse(
            &mut inv,
            corpse(id, "Corpse of Mattekar", metres),
            vec![judged(
                thing(item, "Mattekar Hide", id),
                Verdict::Keep,
                "Hides",
            )],
        );
    }
    // The client lists them nearest first.
    inv.containers
        .sort_by(|a, b| a.distance.total_cmp(&b.distance));
    let mut e = errands(inv);
    e.run(60);
    let opened: Vec<Command> = e
        .commands()
        .into_iter()
        .filter(|c| matches!(c, Command::Use(_)))
        .collect();
    assert_eq!(
        opened,
        [
            Command::Use(SECOND),
            Command::Use(THIRD),
            Command::Use(CORPSE)
        ]
    );
    assert_eq!(taken(&e).len(), 3);
}

#[test]
fn a_corpse_job_is_spread_over_ticks_inside_the_budget() {
    let mut inv = inventory(40);
    let items = (0..20)
        .map(|i| thing(0x8000_0100 + i, "Torn Cloak", CORPSE))
        .chain(std::iter::once(judged(
            thing(0x8000_0200, "Silver Ring", CORPSE),
            Verdict::Keep,
            "All",
        )))
        .collect();
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge Skulker", 3.0),
        items,
    );
    let settings = Settings {
        tick_units: 4,
        ..Settings::default()
    };
    let mut e = Errands::new(
        LootSettings::default(),
        SellSettings::default(),
        inv,
        settings,
    );
    e.switch(BotFeature::Loot, true).expect("allowed");
    // Open the corpse.
    e.after(0.1);
    e.serve();
    e.after(0.1);
    // 21 items at 4 a tick: the take comes on the sixth tick of judging, not before.
    let mut ticks = 1;
    while taken(&e).is_empty() {
        e.after(0.1);
        ticks += 1;
        assert!(ticks < 20, "the take never came");
    }
    assert_eq!(ticks, 6, "21 items judged 4 a tick");
    // Items the client has not judged yet hold the job where it is.
    let mut inv = inventory(40);
    let mut unjudged = thing(0x8000_0001, "Silver Ring", SECOND);
    unjudged.judged = None;
    add_corpse(
        &mut inv,
        corpse(SECOND, "Corpse of Mite", 3.0),
        vec![unjudged],
    );
    let mut e = errands(inv);
    e.run(20);
    assert!(taken(&e).is_empty(), "waits for the verdict");
    let t = e.inv.items.get_mut(&0x8000_0001).expect("ring");
    *t = judged(t.clone(), Verdict::Keep, "All");
    e.run(10);
    assert_eq!(taken(&e), [0x8000_0001]);
}

#[test]
fn a_pack_filling_up_leaves_the_rest_with_a_line_and_comes_back_when_there_is_room() {
    let mut inv = inventory(1);
    let mut heavy = judged(
        thing(0x8000_0009, "Lugian Hammer", CORPSE),
        Verdict::Keep,
        "All",
    );
    heavy.burden = 5000;
    let items = std::iter::once(heavy)
        .chain((0..3).map(|i| {
            judged(
                thing(0x8000_0001 + i, "Silver Ring", CORPSE),
                Verdict::Keep,
                "All",
            )
        }))
        .collect();
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge Skulker", 3.0),
        items,
    );
    // No slots kept for weapon swaps: the pack fills to the last slot.
    let mut e = with(
        LootSettings {
            reserve: 0,
            ..LootSettings::default()
        },
        inv,
    );
    // Auto-Sell on, so the watchdog lets a full pack be.
    e.switch(BotFeature::VendorTrip, true).expect("allowed");
    e.run(30);
    assert_eq!(taken(&e), [0x8000_0001]);
    assert!(e.inv.pack_full());
    assert!(e.world.obs.pack_full, "the world says so to the watchdog");
    assert!(notes(&e).contains(
        &"Auto-Loot: Your pack is full, so 2 items were left in the Corpse of Drudge Skulker (#1)."
            .to_owned()
    ));
    let row = e
        .status()
        .feature(BotFeature::Loot)
        .expect("row")
        .report
        .clone();
    // Said once, as a warning: what was left where.
    assert_eq!(
        row.doing.as_deref(),
        Some("Your pack is full, so 2 items were left in the Corpse of Drudge Skulker (#1).")
    );
    assert!(row.warning);
    assert!(
        !row.notes.iter().any(|n| n.contains("pack is full")),
        "{:?}",
        row.notes
    );
    // Room again (a side pack): the corpse is looted on.
    e.inv.packs.push(Pack {
        id: SIDE,
        slots: 24,
        used: 0,
    });
    e.run(30);
    assert_eq!(taken(&e), [0x8000_0001, 0x8000_0002, 0x8000_0003]);
    let hammer = "Auto-Loot: Left the Lugian Hammer in the Corpse of Drudge Skulker (#1) because it is too heavy to carry.";
    assert_eq!(
        notes(&e).iter().filter(|l| *l == hammer).count(),
        1,
        "left once, not judged again when the corpse is looted on"
    );
}

#[test]
fn salvage_goes_by_the_profile_and_bags_of_one_material_and_range_are_combined() {
    let mut inv = inventory(30);
    put(
        &mut inv,
        judged(
            thing(0x5000_0201, "Iron Mace", ME),
            Verdict::Salvage,
            "Salvage",
        ),
    );
    let mut kept = judged(
        thing(0x5000_0202, "Steel Mace", ME),
        Verdict::Salvage,
        "Salvage",
    );
    kept.mark = Some(Mark::Keep);
    put(&mut inv, kept);
    // Iron (64): 30 and 40 units at 5 combine; 70 does not fit with either; workmanship 8 is
    // another range.
    put(&mut inv, bag(0x5000_0301, 64, 5.2, 30));
    put(&mut inv, bag(0x5000_0302, 64, 3.0, 40));
    put(&mut inv, bag(0x5000_0303, 64, 4.0, 70));
    put(&mut inv, bag(0x5000_0304, 64, 8.0, 10));
    let mut e = errands(inv.clone());
    e.run(20);
    assert!(
        !e.commands()
            .iter()
            .any(|c| matches!(c, Command::Salvage(_))),
        "no salvaging without a tool"
    );
    assert!(notes(&e).contains(
        &"Auto-Loot: Items to salvage are kept because there is no salvaging tool in the pack."
            .to_owned()
    ));
    let mut ust = thing(UST, "Ust", ME);
    ust.sellable = false;
    put(&mut inv, ust);
    inv.salvage_tool = Some(UST);
    let mut e = errands(inv);
    e.run(30);
    let cmds = e.commands();
    assert_eq!(
        cmds.first(),
        Some(&Command::Salvage(vec![0x5000_0201])),
        "the Keep-marked mace stays"
    );
    assert!(cmds.contains(&Command::UseOn {
        item: 0x5000_0301,
        target: 0x5000_0302
    }));
    assert!(
        !cmds.iter().any(|c| matches!(
            c,
            Command::UseOn {
                item: 0x5000_0304,
                ..
            } | Command::UseOn {
                target: 0x5000_0304,
                ..
            }
        )),
        "another range: {cmds:?}"
    );
    // The salvage's new bag (10 units at 5) then joins the 70.
    let units: Vec<u32> = e
        .inv
        .items
        .values()
        .filter_map(|t| t.bag.map(|b| b.units))
        .collect();
    assert!(units.contains(&70) && units.contains(&80), "{units:?}");
    assert_eq!(
        cmds.last(),
        Some(&Command::Tidy),
        "the pack is tidied after salvage"
    );
}

#[test]
fn fellows_kills_and_chests_are_looted_only_by_option_and_only_within_range() {
    let mut inv = inventory(20);
    let mut fellow = corpse(CORPSE, "Corpse of Mite", 3.0);
    fellow.source = Source::Fellow;
    let mut chest = corpse(SECOND, "Chest", 4.0);
    chest.source = Source::Chest;
    let far = corpse(THIRD, "Corpse of Mite", 40.0);
    for (c, item) in [
        (fellow, 0x8000_0001),
        (chest, 0x8000_0002),
        (far, 0x8000_0003),
    ] {
        let id = c.id;
        add_corpse(
            &mut inv,
            c,
            vec![judged(thing(item, "Silver Ring", id), Verdict::Keep, "All")],
        );
    }
    let mut e = errands(inv.clone());
    e.run(30);
    assert!(e.commands().is_empty(), "{:?}", e.commands());
    let mut e = Errands::new(
        LootSettings {
            fellows: true,
            chests: true,
            ..LootSettings::default()
        },
        SellSettings::default(),
        inv,
        Settings::default(),
    );
    e.switch(BotFeature::Loot, true).expect("allowed");
    e.run(40);
    assert_eq!(taken(&e), [0x8000_0001, 0x8000_0002]);
    let row = e
        .status()
        .feature(BotFeature::Loot)
        .expect("row")
        .report
        .clone();
    assert_eq!(
        row.settings.as_deref(),
        Some("Items you marked Keep, and Loot.utl. Fellows' kills too. Chests too.")
    );
}

#[test]
fn opening_waits_while_fighting_and_moves_wait_only_for_the_clients_readiness() {
    let mut inv = inventory(20);
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge Skulker", 3.0),
        vec![judged(
            thing(0x8000_0001, "Silver Ring", CORPSE),
            Verdict::Keep,
            "All",
        )],
    );
    let mut e = errands(inv);
    let mut c = crate::sample::caster(crate::sample::catalogue(1800), 300);
    c.fighting = true;
    c.stance = crate::Stance::Melee;
    e.world.obs.character = Some(std::sync::Arc::new(c.clone()));
    e.run(20);
    assert!(e.commands().is_empty(), "no walk to a corpse mid-fight");
    // The fight is over; the melee stance stays.
    c.fighting = false;
    e.world.obs.character = Some(std::sync::Arc::new(c));
    e.inv.ready = false;
    e.run(20);
    assert_eq!(
        e.commands(),
        [Command::Use(CORPSE)],
        "opened in the melee stance"
    );
    assert!(
        taken(&e).is_empty(),
        "the client is not ready for items: an attack swing"
    );
    e.inv.ready = true;
    e.run(10);
    assert_eq!(taken(&e), [0x8000_0001]);
}

fn published(
    loot: BotRule,
    domains: &[(AutoDomain, DomainRule)],
) -> pyreal_plugin_api::WorldPolicy {
    let mut p = pyreal_plugin_api::WorldPolicy::published(domains.iter().copied().collect());
    p.default = DomainRule::Allow;
    p.pk_automation = true;
    p.bots.rules.insert(BotFeature::Loot.key().into(), loot);
    p
}

#[test]
fn the_gate_is_checked_on_switching_on_and_before_each_action() {
    let mut inv = inventory(20);
    let items = (0..3)
        .map(|i| {
            judged(
                thing(0x8000_0001 + i, "Silver Ring", CORPSE),
                Verdict::Keep,
                "All",
            )
        })
        .collect();
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge Skulker", 3.0),
        items,
    );
    let mut e = Errands::new(
        LootSettings::default(),
        SellSettings::default(),
        inv,
        Settings::default(),
    );
    e.world.origin = pyreal_plugin_api::PolicyOrigin::new(
        pyreal_plugin_api::PolicySource::Server,
        None,
        Some(1),
    );
    e.world.policy = published(BotRule::Deny, &[]);
    let err = e.switch(BotFeature::Loot, true).expect_err("refused");
    assert_eq!(err, "This server does not allow Auto-Loot.");
    // Salvaging and combining are crafting, which Auto-Loot needs too.
    e.world.policy = published(BotRule::Allow, &[(AutoDomain::Craft, DomainRule::Deny)]);
    assert!(e.switch(BotFeature::Loot, true).is_err());
    e.world.policy = published(BotRule::Allow, &[]);
    e.switch(BotFeature::Loot, true).expect("allowed");
    e.serving = false;
    while taken(&e).is_empty() {
        e.run(1);
        e.serve();
    }
    // The server stops it between two items: nothing more is taken.
    e.world.policy = published(BotRule::Deny, &[]);
    e.serve();
    e.run(10);
    e.serving = true;
    e.run(20);
    assert_eq!(taken(&e), [0x8000_0001]);
    let row = e.status().feature(BotFeature::Loot).expect("row").clone();
    assert!(!row.on);
    assert!(e
        .world_told()
        .contains(&"This server no longer allows Auto-Loot. It has stopped.".to_owned()));
}

#[test]
fn at_the_keyboard_only_auto_loot_waits_while_the_player_is_away() {
    let mut e = errands(inventory(20));
    e.world.origin = pyreal_plugin_api::PolicyOrigin::new(
        pyreal_plugin_api::PolicySource::Server,
        None,
        Some(1),
    );
    e.world.policy = published(BotRule::Attended, &[]);
    e.run(1);
    // Eleven minutes with no key or click, then a kill.
    e.after(660.0);
    add_corpse(
        &mut e.inv,
        corpse(CORPSE, "Corpse of Drudge Skulker", 3.0),
        vec![judged(
            thing(0x8000_0001, "Silver Ring", CORPSE),
            Verdict::Keep,
            "All",
        )],
    );
    e.run(20);
    assert!(e.commands().is_empty(), "{:?}", e.commands());
    e.engine.note_input(crate::InputKind::Other);
    e.run(20);
    assert_eq!(taken(&e), [0x8000_0001]);
}

#[test]
fn a_full_pack_with_no_vendor_trip_allowed_is_a_hard_stop() {
    let full = || {
        let mut inv = inventory(1);
        put(&mut inv, thing(0x5000_0100, "Silver Ring", ME));
        inv
    };
    // Auto-Sell off, with the stop set: the watchdog stops the run.
    let stops = crate::Limits {
        pack_full_stops: true,
        ..crate::Limits::default()
    };
    let mut e = errands(full());
    e.engine.set_limits(stops.clone());
    e.run(15);
    assert_eq!(
        e.status().phase,
        Phase::Stopped(HardStop::PackFull.sentence()),
        "stopped once the watchdog looked"
    );
    // Auto-Sell on: it may make room, so the run goes on.
    let mut e = errands(full());
    e.engine.set_limits(stops);
    e.switch(BotFeature::VendorTrip, true).expect("allowed");
    e.run(15);
    assert_eq!(e.status().phase, Phase::Running);
    // Auto-Sell on but the server stops vendor trips: stopped again.
    let mut policy = pyreal_plugin_api::WorldPolicy::published(Default::default());
    policy.default = DomainRule::Allow;
    policy.pk_automation = true;
    policy
        .bots
        .rules
        .insert(BotFeature::VendorTrip.key().into(), BotRule::Deny);
    e.world.policy = policy;
    e.run(15);
    assert_eq!(
        e.status().phase,
        Phase::Stopped(HardStop::PackFull.sentence())
    );
}

#[test]
fn the_row_says_its_profile_and_what_it_is_doing() {
    let mut inv = inventory(20);
    let items = (0..3)
        .map(|i| {
            judged(
                thing(0x8000_0001 + i, "Silver Ring", CORPSE),
                Verdict::Keep,
                "All",
            )
        })
        .collect();
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge Skulker", 3.0),
        items,
    );
    let mut e = errands(inv);
    e.serving = false;
    let row = |e: &Errands| {
        e.status()
            .feature(BotFeature::Loot)
            .expect("row")
            .report
            .clone()
    };
    e.run(1);
    assert_eq!(
        row(&e).settings.as_deref(),
        Some("Items you marked Keep, and Loot.utl.")
    );
    assert_eq!(
        row(&e).doing.as_deref(),
        Some("Opening the Corpse of Drudge Skulker (#1).")
    );
    e.serve();
    e.run(2);
    e.serve();
    e.run(1);
    assert_eq!(
        row(&e).doing.as_deref(),
        Some("Looting the Corpse of Drudge Skulker (#1): 2 of 3 items.")
    );
    e.serving = true;
    e.run(30);
    assert_eq!(row(&e).doing.as_deref(), Some("Waiting for a kill."));
    // No profile: only the Keep marks.
    e.inv.profile = None;
    e.inv.profile_error = Some("Loot.utl could not be read: line 3 is not a number.".into());
    e.run(2);
    assert_eq!(row(&e).settings.as_deref(), Some("Items you marked Keep."));
    assert_eq!(
        row(&e).notes.first().map(String::as_str),
        Some("Loot.utl could not be read: line 3 is not a number.")
    );
}

#[test]
#[ignore = "an instrument: run in release under the quiet lock"]
fn timing_a_big_corpse_and_a_big_sell_list() {
    use std::time::{Duration, Instant};
    let mut inv = inventory(600);
    for i in 0..400 {
        let mut t = thing(0x5000_0200 + i, "Rusty Sword", ME);
        t.mark = Some(if i % 2 == 0 { Mark::Junk } else { Mark::Keep });
        put(&mut inv, t);
    }
    let items = (0..500)
        .map(|i| {
            let v = if i % 5 == 0 {
                Verdict::Keep
            } else {
                Verdict::Leave
            };
            judged(thing(0x8000_0100 + i, "Torn Cloak", CORPSE), v, "All")
        })
        .collect();
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge Skulker", 3.0),
        items,
    );
    inv.packs[0].slots = 1000;
    // A strong character: nothing is too heavy.
    inv.capacity = 1_000_000;
    let mut e = errands(inv);
    let mut corpse_ticks: Vec<Duration> = Vec::new();
    while taken(&e).len() < 100 {
        e.clock.advance(Duration::from_secs_f64(1.0 / 60.0));
        e.set();
        let t = Instant::now();
        e.engine.tick(&mut e.world);
        corpse_ticks.push(t.elapsed());
        e.serve();
        assert!(corpse_ticks.len() < 100_000);
    }
    // A sell list of 200 junk items: Auto-Sell on, the pack nearly full.
    let mut inv = inventory(400);
    for i in 0..398 {
        let mut t = thing(0x5000_0200 + i, "Rusty Sword", ME);
        t.mark = Some(if i % 2 == 0 { Mark::Junk } else { Mark::Keep });
        put(&mut inv, t);
    }
    inv.vendors.push(crate::sample_loot::vendor(20.0));
    let mut e = Errands::new(
        LootSettings::default(),
        SellSettings::default(),
        inv,
        Settings::default(),
    );
    e.switch(BotFeature::VendorTrip, true).expect("allowed");
    let mut ticks: Vec<Duration> = Vec::new();
    for _ in 0..600 {
        e.clock.advance(Duration::from_secs_f64(1.0 / 60.0));
        e.set();
        let t = Instant::now();
        e.engine.tick(&mut e.world);
        ticks.push(t.elapsed());
        e.serve();
    }
    let sell_ticks = ticks;
    let sold: usize = e
        .commands()
        .iter()
        .filter_map(|c| match c {
            Command::Sell(v) => Some(v.len()),
            _ => None,
        })
        .sum();
    let report = |name: &str, t: &[Duration]| {
        let total: Duration = t.iter().sum();
        let most = t.iter().max().copied().unwrap_or_default();
        let mean = total / u32::try_from(t.len().max(1)).unwrap_or(1);
        println!("{name}: {} ticks, mean {mean:?}, slowest {most:?}", t.len());
    };
    report(
        "a corpse of 500 items, 100 taken, 400 carried",
        &corpse_ticks,
    );
    report("a sell list of 199 of 398 carried, the trip", &sell_ticks);
    println!("sold {sold}");
}

#[test]
fn the_profiles_own_combining_goes_with_it_and_the_rows_settings_are_taken_while_running() {
    use crate::activity::Activity;
    let both = |combine: Option<crate::Combine>| {
        let mut inv = inventory(30);
        put(&mut inv, bag(0x5000_0301, 64, 5.0, 30));
        put(&mut inv, bag(0x5000_0302, 64, 8.0, 40));
        inv.combine = combine;
        let mut e = errands(inv);
        e.run(20);
        e.commands().contains(&Command::UseOn {
            item: 0x5000_0301,
            target: 0x5000_0302,
        })
    };
    assert!(!both(None), "the default ranges keep 5 and 8 apart");
    let wide = crate::Combine {
        default: vec![(1, 10)],
        materials: std::collections::BTreeMap::new(),
    };
    assert!(both(Some(wide)), "the profile's one range joins them");
    let mut a = crate::AutoLoot::new(LootSettings::default());
    let set = |a: &mut crate::AutoLoot, k: &str, v: &str| Activity::<Command>::set_option(a, k, v);
    set(&mut a, "fellows", "yes").expect("taken");
    set(&mut a, "tidy", "no").expect("taken");
    set(&mut a, "range", "900").expect("taken");
    assert!(a.settings.fellows && !a.settings.tidy);
    assert!(
        (a.settings.range - 60.0).abs() < f32::EPSILON,
        "held to 60 metres"
    );
    assert!(set(&mut a, "range", "far").is_err());
    assert!(
        set(&mut a, "profile", "Loot.utl").is_err(),
        "the host's to set"
    );
}

/// A heal by kit that wants a turn urgently while `low` is set, and is done once answered.
struct Kit(std::rc::Rc<std::cell::Cell<bool>>);

impl crate::Activity<Command> for Kit {
    fn id(&self) -> &str {
        "kit"
    }

    fn name(&self) -> &str {
        "Kit"
    }

    fn priority(&self) -> crate::Priority {
        crate::Priority::Vitals
    }

    fn feature(&self) -> Option<BotFeature> {
        Some(BotFeature::Loot)
    }

    fn want(&mut self, _: &crate::View<'_>) -> Option<crate::Want> {
        self.0.get().then(|| crate::Want::urgent("health is low"))
    }

    fn next(&mut self, _: &crate::View<'_>, _: &mut crate::Budget<'_>) -> crate::Step<Command> {
        crate::Step::Act(crate::Action::command(
            crate::ActionKind::Use,
            Some(AutoDomain::Heal),
            Command::UseOn {
                item: 1,
                target: ME,
            },
            "using a kit",
        ))
    }

    fn answered(&mut self, _: &crate::Answer, _: &crate::View<'_>) -> crate::After {
        self.0.set(false);
        crate::After::Done(String::new())
    }
}

#[test]
fn a_corpse_opening_stopped_for_a_heal_is_opened_again_and_looted() {
    let mut inv = inventory(20);
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge Skulker", 3.0),
        vec![judged(
            thing(0x8000_0001, "Silver Ring", CORPSE),
            Verdict::Keep,
            "All",
        )],
    );
    let mut e = errands(inv);
    let low = std::rc::Rc::new(std::cell::Cell::new(false));
    e.engine.add(Box::new(Kit(std::rc::Rc::clone(&low))));
    e.serving = false;
    e.run(3);
    assert_eq!(e.commands(), [Command::Use(CORPSE)]);
    low.set(true);
    e.run(1);
    assert_eq!(
        e.commands(),
        [
            Command::Use(CORPSE),
            Command::UseOn {
                item: 1,
                target: ME
            }
        ]
    );
    let kit = e.world.sent.last().expect("the kit").0;
    e.world.answer(kit, Ok(()));
    e.serving = true;
    e.run(30);
    let opened = e
        .commands()
        .iter()
        .filter(|c| **c == Command::Use(CORPSE))
        .count();
    assert_eq!(opened, 2, "{:?}", e.commands());
    assert_eq!(taken(&e), [0x8000_0001]);
    assert!(
        !notes(&e).iter().any(|n| n.contains("could not be opened")),
        "{:?}",
        notes(&e)
    );
}

#[test]
fn a_corpse_that_does_not_open_is_tried_again_after_30_seconds_and_left_after_three_tries() {
    let mut inv = inventory(20);
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge Skulker", 3.0),
        vec![judged(
            thing(0x8000_0001, "Silver Ring", CORPSE),
            Verdict::Keep,
            "All",
        )],
    );
    let mut e = errands(inv);
    e.refuse.push((CORPSE, "refused (0x0401)".into()));
    let opens = |e: &Errands| {
        e.commands()
            .iter()
            .filter(|c| **c == Command::Use(CORPSE))
            .count()
    };
    e.run(10);
    assert_eq!(opens(&e), 1);
    // Not again before 30 seconds.
    e.run(250);
    assert_eq!(opens(&e), 1);
    e.run(60);
    assert_eq!(opens(&e), 2);
    // The server lets it open on the third try.
    e.refuse.clear();
    e.run(320);
    assert_eq!(opens(&e), 3);
    assert_eq!(taken(&e), [0x8000_0001]);
    assert!(notes(&e).contains(
        &"Auto-Loot: The Corpse of Drudge Skulker (#1) could not be opened because the server refused, so it is tried again in 30 seconds."
            .to_owned()
    ));
    // One that never opens is left after the third try.
    let mut inv = inventory(20);
    add_corpse(
        &mut inv,
        corpse(SECOND, "Corpse of Drudge Slinker", 3.0),
        vec![],
    );
    let mut e = errands(inv);
    e.refuse.push((SECOND, "refused (0x0401)".into()));
    for _ in 0..4 {
        e.run(320);
    }
    let n = e
        .commands()
        .iter()
        .filter(|c| **c == Command::Use(SECOND))
        .count();
    assert_eq!(n, 3);
    assert!(notes(&e).contains(
        &"Auto-Loot: The Corpse of Drudge Slinker (#1) could not be opened after 3 tries because the server refused, so it was left."
            .to_owned()
    ));
}

#[test]
fn a_pickup_the_server_was_too_busy_for_is_sent_again() {
    let mut inv = inventory(20);
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge Skulker", 3.0),
        vec![judged(
            thing(0x8000_0001, "Silver Ring", CORPSE),
            Verdict::Keep,
            "All",
        )],
    );
    let mut e = errands(inv);
    e.refuse
        .push((0x8000_0001, "You're too busy! (0x001D)".into()));
    for _ in 0..40 {
        e.run(1);
        if taken(&e).len() == 3 {
            e.refuse.clear();
        }
    }
    assert_eq!(taken(&e).len(), 4, "{:?}", e.commands());
    assert!(in_pack(&e, 0x8000_0001));
    assert!(
        !notes(&e).iter().any(|n| n.contains("Left the")),
        "{:?}",
        notes(&e)
    );
}

#[test]
fn two_slots_are_kept_for_weapon_swaps_and_only_a_rare_fills_them() {
    let mut inv = inventory(3);
    let mut rare = thing(0x8000_0003, "Pearl of Spell Purging", CORPSE);
    rare.never_sell = Some(crate::NeverSell::Rare);
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge Skulker", 3.0),
        vec![
            judged(
                thing(0x8000_0001, "Silver Ring", CORPSE),
                Verdict::Keep,
                "All",
            ),
            judged(
                thing(0x8000_0002, "Gold Ring", CORPSE),
                Verdict::Keep,
                "All",
            ),
            rare,
        ],
    );
    let mut e = errands(inv);
    e.switch(BotFeature::VendorTrip, true).expect("allowed");
    e.run(40);
    // One taken leaves two free: the second ring waits, the rare goes in.
    assert_eq!(taken(&e), [0x8000_0001, 0x8000_0003]);
    assert!(in_pack(&e, 0x8000_0003));
    assert!(notes(&e).contains(
        &"Auto-Loot: Your pack is full but for the slots kept for weapon swaps, so 1 items were left in the Corpse of Drudge Skulker (#1)."
            .to_owned()
    ), "{:#?}", notes(&e));
}

#[test]
fn a_rare_is_taken_whatever_the_profile_says() {
    let mut inv = inventory(20);
    let mut rare = thing(0x8000_0001, "Pearl of Spell Purging", CORPSE);
    rare.never_sell = Some(crate::NeverSell::Rare);
    let mut junk_rare = thing(0x8000_0002, "Gelidite Ring", CORPSE);
    junk_rare.never_sell = Some(crate::NeverSell::Rare);
    junk_rare.mark = Some(Mark::Junk);
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge Skulker", 3.0),
        vec![rare, junk_rare, thing(0x8000_0003, "Torn Cloak", CORPSE)],
    );
    let mut e = errands(inv);
    e.run(30);
    assert_eq!(taken(&e), [0x8000_0001, 0x8000_0002]);
}

#[test]
fn keep_up_to_counts_what_this_corpse_already_gave_and_what_its_rule_holds() {
    let mut inv = inventory(30);
    // One gem of another kind the same rule decided is already carried.
    let mut carried = judged(thing(0x5000_0100, "Opal", ME), Verdict::KeepUpTo(3), "Gems");
    carried.class = 0x0900;
    put(&mut inv, carried);
    let gems: Vec<_> = (0..4)
        .map(|i| {
            let mut g = judged(
                thing(0x8000_0001 + i, "Black Opal", CORPSE),
                Verdict::KeepUpTo(3),
                "Gems",
            );
            g.class = 0x0901;
            g
        })
        .collect();
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge Skulker", 3.0),
        gems,
    );
    let mut e = errands(inv);
    e.run(30);
    assert_eq!(taken(&e), [0x8000_0001, 0x8000_0002], "3 in all");
}

/// A corpse of `source`, described as the host would once its appraisal names `killer`.
fn corpse_of(id: u32, source: Source, killer: Option<&str>, metres: f32) -> crate::Container {
    let mut c = corpse(id, "Corpse of Mite", metres);
    c.source = source;
    c.described = killer.is_some();
    c.killer = killer.map(str::to_owned);
    c
}

fn with_ring(inv: &mut crate::Inventory, c: crate::Container, item: u32) {
    let id = c.id;
    add_corpse(
        inv,
        c,
        vec![judged(thing(item, "Silver Ring", id), Verdict::Keep, "All")],
    );
}

#[test]
fn loot_from_my_kills_fellowship_or_all_corpses_decides_whose_corpses_are_looted() {
    let mut inv = inventory(20);
    with_ring(
        &mut inv,
        corpse_of(CORPSE, Source::Own, Some("Ethangar"), 3.0),
        0x8000_0001,
    );
    with_ring(
        &mut inv,
        corpse_of(SECOND, Source::Fellow, Some("Buffi"), 4.0),
        0x8000_0002,
    );
    with_ring(
        &mut inv,
        corpse_of(THIRD, Source::Other, Some("Stranger"), 5.0),
        0x8000_0003,
    );
    let mut got = Vec::new();
    for mode in ["my kills", "fellowship", "all corpses"] {
        let mut e = errands(inv.clone());
        e.engine
            .set_option(BotFeature::Loot, "loot_from", mode)
            .expect("taken");
        e.run(60);
        got.push(taken(&e));
    }
    assert_eq!(
        got,
        [
            vec![0x8000_0001],
            vec![0x8000_0001, 0x8000_0002],
            vec![0x8000_0001, 0x8000_0002, 0x8000_0003],
        ]
    );
    let mut a = crate::AutoLoot::new(LootSettings::default());
    assert!(crate::Activity::<Command>::set_option(&mut a, "loot_from", "nobody").is_err());
}

#[test]
fn a_corpse_whose_killer_is_not_known_is_appraised_first_and_looted_once_it_names_the_character() {
    let mut inv = inventory(20);
    // First seen after its death (out of sight when it died): no death claimed it.
    with_ring(
        &mut inv,
        corpse_of(CORPSE, Source::Other, None, 3.0),
        0x8000_0001,
    );
    let mut e = errands(inv);
    e.run(20);
    assert_eq!(e.commands(), [Command::Appraise(CORPSE)]);
    // The description names a stranger: left alone, and not asked about again.
    e.run(80);
    assert_eq!(e.commands(), [Command::Appraise(CORPSE)]);
    // The same corpse named the character: the host calls it its own kill.
    let mut inv = inventory(20);
    with_ring(
        &mut inv,
        corpse_of(CORPSE, Source::Other, None, 3.0),
        0x8000_0001,
    );
    let mut e = errands(inv);
    e.run(20);
    let c = &mut e.inv.containers[0];
    c.source = Source::Own;
    c.killer = Some("Ethangar".into());
    e.run(40);
    assert_eq!(taken(&e), [0x8000_0001]);
}

#[test]
fn strangers_corpses_are_asked_about_beside_the_turn_and_are_no_stop_on_the_way() {
    use crate::activity::{Activity, View};
    let mut inv = inventory(20);
    for (n, id) in [CORPSE, SECOND, THIRD].into_iter().enumerate() {
        let ring = 0x8000_0001 + u32::try_from(n).expect("few");
        with_ring(&mut inv, corpse_of(id, Source::Other, None, 3.0), ring);
    }
    // On 2026-12-09 Drakkon's route gave way to Auto-Loot for each one in turn, over 500 in 45
    // minutes in a busy olthoi lair.
    let obs = crate::Observation {
        inventory: Some(std::sync::Arc::new(inv.clone())),
        ..crate::Observation::default()
    };
    let view = View {
        now: std::time::Duration::from_secs(100),
        world: &obs,
    };
    let mut loot = crate::AutoLoot::new(LootSettings::default());
    assert!(Activity::<Command>::want(&mut loot, &view).is_none());
    let asked = Activity::<Command>::aside(&mut loot, &view).expect("asked about");
    assert!(
        matches!(
            asked.body,
            crate::action::Body::Command(Command::Appraise(CORPSE))
        ),
        "{asked:?}"
    );
    assert!(Activity::<Command>::want(&mut loot, &view).is_none());
    // Each is asked about as soon as the last is answered, not at the pace of uses.
    let mut e = errands(inv);
    e.run(5);
    assert_eq!(
        e.commands(),
        [
            Command::Appraise(CORPSE),
            Command::Appraise(SECOND),
            Command::Appraise(THIRD)
        ]
    );
    e.run(60);
    assert!(taken(&e).is_empty(), "{:?}", e.commands());
}

#[test]
fn a_fellows_guessed_kill_waits_for_its_description_and_goes_by_the_guess_when_none_comes() {
    let mut inv = inventory(20);
    with_ring(
        &mut inv,
        corpse_of(CORPSE, Source::Fellow, None, 3.0),
        0x8000_0001,
    );
    let mut e = with(
        LootSettings {
            fellows: true,
            ..LootSettings::default()
        },
        inv,
    );
    // The appraisal never comes.
    e.silent.push(CORPSE);
    e.run(20);
    assert_eq!(e.commands(), [Command::Appraise(CORPSE)]);
    e.silent.clear();
    e.run(60);
    assert_eq!(taken(&e), [0x8000_0001], "{:?}", e.commands());
}

#[test]
fn the_characters_own_corpse_is_taken_back_whole_and_before_the_others() {
    let mut inv = inventory(20);
    with_ring(
        &mut inv,
        corpse_of(CORPSE, Source::Own, Some("Ethangar"), 2.0),
        0x8000_0001,
    );
    let mut own = corpse(SECOND, "Corpse of Ethangar", 6.0);
    own.source = Source::Mine;
    let mut junk = thing(0x8000_0012, "Old Robe", SECOND);
    junk.mark = Some(Mark::Junk);
    add_corpse(
        &mut inv,
        own,
        vec![thing(0x8000_0011, "Bow of Mine", SECOND), junk],
    );
    let mut e = errands(inv.clone());
    e.run(60);
    assert_eq!(taken(&e), [0x8000_0011, 0x8000_0012, 0x8000_0001]);
    // Off: the corpse is left to the player.
    let mut e = with(
        LootSettings {
            own_corpse: false,
            ..LootSettings::default()
        },
        inv,
    );
    e.run(60);
    assert_eq!(taken(&e), [0x8000_0001]);
}

#[test]
fn a_corpse_that_generated_a_rare_goes_first_even_when_the_pack_is_short_of_room() {
    let mut inv = inventory(20);
    with_ring(
        &mut inv,
        corpse_of(CORPSE, Source::Own, Some("Ethangar"), 2.0),
        0x8000_0001,
    );
    let mut rare = corpse_of(SECOND, Source::Own, Some("Ethangar"), 8.0);
    rare.rare = true;
    let mut pearl = thing(0x8000_0002, "Pearl of Spell Purging", SECOND);
    pearl.never_sell = Some(crate::NeverSell::Rare);
    add_corpse(&mut inv, rare, vec![pearl]);
    let mut e = errands(inv);
    e.run(60);
    assert_eq!(taken(&e), [0x8000_0002, 0x8000_0001]);
}

/// A scroll of `spell`, which the character does not know and can learn, in `container`.
fn scroll(id: u32, name: &str, spell: u32, container: u32) -> crate::Thing {
    let mut t = thing(id, name, container);
    t.learn = Some(spell);
    t
}

#[test]
fn a_scroll_of_a_spell_to_learn_is_looted_ahead_of_the_profile_one_a_spell_and_read() {
    let mut inv = inventory(20);
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge Skulker", 3.0),
        vec![
            scroll(0x8000_0001, "Scroll of Strength Self VI", 1328, CORPSE),
            scroll(0x8000_0002, "Scroll of Strength Self VI", 1328, CORPSE),
            // Known, or not learnable: left to the profile, which leaves it.
            thing(0x8000_0003, "Scroll of Flame Bolt I", CORPSE),
        ],
    );
    let mut e = errands(inv);
    e.run(60);
    assert_eq!(taken(&e), [0x8000_0001], "one a spell");
    assert!(e.commands().contains(&Command::Use(0x8000_0001)), "read");
    assert!(!e.inv.items.contains_key(&0x8000_0001), "used up");
    assert!(notes(&e).contains(&"Auto-Loot: Read the Scroll of Strength Self VI.".to_owned()));
}

#[test]
fn with_learn_unknown_spells_off_only_the_profiles_read_scrolls_are_read() {
    let mut inv = inventory(20);
    put(
        &mut inv,
        scroll(0x5000_0201, "Scroll of Focus Self VI", 1404, ME),
    );
    put(
        &mut inv,
        judged(
            scroll(0x5000_0202, "Scroll of Willpower Self VI", 1452, ME),
            Verdict::Read,
            "Scrolls",
        ),
    );
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge Skulker", 3.0),
        vec![scroll(
            0x8000_0001,
            "Scroll of Strength Self VI",
            1328,
            CORPSE,
        )],
    );
    let mut e = with(
        LootSettings {
            learn_spells: false,
            ..LootSettings::default()
        },
        inv,
    );
    e.run(60);
    assert!(taken(&e).is_empty());
    assert!(e.commands().contains(&Command::Use(0x5000_0202)));
    assert!(!e.commands().contains(&Command::Use(0x5000_0201)));
}

#[test]
fn a_scroll_that_will_not_be_read_is_tried_twice_and_kept() {
    let mut inv = inventory(20);
    put(
        &mut inv,
        scroll(0x5000_0201, "Scroll of Focus Self VI", 1404, ME),
    );
    let mut e = errands(inv);
    e.refuse
        .push((0x5000_0201, "You are not skilled enough (0x0000)".into()));
    e.run(120);
    let reads = e
        .commands()
        .iter()
        .filter(|c| **c == Command::Use(0x5000_0201))
        .count();
    assert_eq!(reads, 2);
    assert!(notes(&e).contains(
        &"Auto-Loot: The Scroll of Focus Self VI could not be read, so it is kept.".to_owned()
    ));
}

/// A fight that wants every tick: an attack, answered at once.
struct Fight;

impl crate::Activity<Command> for Fight {
    fn id(&self) -> &str {
        "fight"
    }

    fn name(&self) -> &str {
        "Fight"
    }

    fn priority(&self) -> crate::Priority {
        crate::Priority::Combat
    }

    fn feature(&self) -> Option<BotFeature> {
        Some(BotFeature::Loot)
    }

    fn want(&mut self, _: &crate::View<'_>) -> Option<crate::Want> {
        Some(crate::Want::because("a monster is near"))
    }

    fn next(&mut self, _: &crate::View<'_>, _: &mut crate::Budget<'_>) -> crate::Step<Command> {
        crate::Step::Act(crate::Action::command(
            crate::ActionKind::Use,
            Some(AutoDomain::Combat),
            Command::Ready,
            "swinging",
        ))
    }

    fn answered(&mut self, _: &crate::Answer, _: &crate::View<'_>) -> crate::After {
        crate::After::Done(String::new())
    }
}

#[test]
fn boost_loot_opens_a_corpse_mid_fight_ahead_of_combat() {
    let mut inv = inventory(20);
    with_ring(
        &mut inv,
        corpse_of(CORPSE, Source::Own, Some("Ethangar"), 3.0),
        0x8000_0001,
    );
    let fighting = |e: &mut Errands| {
        let mut c = crate::sample::caster(crate::sample::catalogue(1800), 300);
        c.fighting = true;
        e.world.obs.character = Some(std::sync::Arc::new(c));
    };
    let mut e = errands(inv.clone());
    e.engine.add(Box::new(Fight));
    fighting(&mut e);
    e.run(30);
    assert!(taken(&e).is_empty(), "the fight comes first");
    let mut e = with(
        LootSettings {
            boost: true,
            ..LootSettings::default()
        },
        inv,
    );
    e.engine.add(Box::new(Fight));
    fighting(&mut e);
    e.run(30);
    assert!(e.commands().contains(&Command::Use(CORPSE)));
    assert_eq!(taken(&e), [0x8000_0001]);
}

#[test]
fn boost_loot_goes_ahead_of_a_fight_engaged_only_at_or_over_heal_at() {
    let mut inv = inventory(20);
    with_ring(
        &mut inv,
        corpse_of(CORPSE, Source::Own, Some("Ethangar"), 3.0),
        0x8000_0001,
    );
    let mut e = with(
        LootSettings {
            boost: true,
            ..LootSettings::default()
        },
        inv,
    );
    e.engine.add(Box::new(Fight));
    let mut c = crate::sample::caster(crate::sample::catalogue(1800), 300);
    c.fighting = true;
    c.health = (100, 300);
    e.world.obs.heal_at = Some(60);
    e.world.obs.character = Some(std::sync::Arc::new(c.clone()));
    // A drudge in sight 3 m off: the fight is engaged.
    e.world.obs.field = Some(std::sync::Arc::new(crate::combat::Field {
        monsters: vec![crate::sample_combat::monster(0x8000_5000, "Drudge", 3.0)],
        ..crate::combat::Field::default()
    }));
    e.run(30);
    assert!(taken(&e).is_empty(), "the fight comes first");
    assert!(!e.commands().contains(&Command::Use(CORPSE)));
    // Health at or over Heal At: the corpses first (RynthAiPlugin.BoostLootFirst.cs).
    c.health = (300, 300);
    e.world.obs.character = Some(std::sync::Arc::new(c));
    e.run(30);
    assert!(
        e.commands().contains(&Command::Use(CORPSE)),
        "{:?}",
        e.commands()
    );
}

/// A shut chest `metres` away, its lock read or not, holding a ring.
fn chest(inv: &mut crate::Inventory, id: u32, locked: bool) {
    let mut c = corpse(id, "Chest", 3.0);
    c.source = Source::Chest;
    c.described = true;
    c.locked = locked;
    with_ring(inv, c, 0x8000_0001);
}

fn chests() -> LootSettings {
    LootSettings {
        chests: true,
        ..LootSettings::default()
    }
}

#[test]
fn a_locked_chest_is_unlocked_with_a_carried_key_that_fits_and_looted() {
    let mut inv = inventory(20);
    chest(&mut inv, CORPSE, true);
    for (id, name) in [(0x5000_0301, "Rusty Key"), (0x5000_0302, "Sturdy Iron Key")] {
        let mut k = thing(id, name, ME);
        k.key = true;
        put(&mut inv, k);
    }
    let mut e = with(chests(), inv);
    e.fits.push((0x5000_0302, CORPSE));
    e.run(60);
    let cmds = e.commands();
    // The lock is read again once a key turned, then the chest is opened.
    assert_eq!(
        cmds[..4],
        [
            Command::UseOn {
                item: 0x5000_0301,
                target: CORPSE
            },
            Command::UseOn {
                item: 0x5000_0302,
                target: CORPSE
            },
            Command::Appraise(CORPSE),
            Command::Use(CORPSE),
        ],
        "{cmds:?}"
    );
    assert_eq!(taken(&e), [0x8000_0001]);
}

#[test]
fn a_locked_chest_no_key_opens_is_left_for_10_minutes() {
    let mut inv = inventory(20);
    chest(&mut inv, CORPSE, true);
    let mut e = with(chests(), inv);
    e.run(30);
    assert!(e.commands().is_empty(), "{:?}", e.commands());
    assert!(notes(&e).contains(
        &"Auto-Loot: The Chest (#1) is locked and no key you carry opens it, so it is tried again in 10 minutes."
            .to_owned()
    ));
}

#[test]
fn a_looted_chest_is_looted_again_once_it_has_reset_and_its_lock_read_again() {
    let mut inv = inventory(20);
    chest(&mut inv, CORPSE, false);
    let mut e = with(chests(), inv);
    e.run(30);
    assert_eq!(taken(&e), [0x8000_0001]);
    // The chest closes and refills.
    let c = &mut e.inv.containers[0];
    c.open = false;
    put(
        &mut e.inv,
        judged(
            thing(0x8000_0002, "Gold Ring", CORPSE),
            Verdict::Keep,
            "All",
        ),
    );
    e.run(600);
    assert_eq!(taken(&e), [0x8000_0001], "not before it resets");
    e.run(700);
    let cmds = e.commands();
    let again = cmds
        .iter()
        .rposition(|c| *c == Command::Appraise(CORPSE))
        .expect("its lock read again");
    assert!(cmds[again..].contains(&Command::Use(CORPSE)));
    assert_eq!(taken(&e), [0x8000_0001, 0x8000_0002]);
}

#[test]
fn a_corpse_waiting_behind_a_fight_gets_a_turn_after_8_seconds_with_no_monster_close() {
    let run = |metres: f32| {
        let mut inv = inventory(20);
        with_ring(
            &mut inv,
            corpse_of(CORPSE, Source::Own, Some("Ethangar"), 3.0),
            0x8000_0001,
        );
        let mut e = errands(inv);
        e.engine.add(Box::new(Fight));
        let mut c = crate::sample::caster(crate::sample::catalogue(1800), 300);
        c.fighting = true;
        e.world.obs.character = Some(std::sync::Arc::new(c));
        e.world.obs.field = Some(std::sync::Arc::new(crate::combat::Field {
            monsters: vec![crate::sample_combat::monster(0x8000_5000, "Drudge", metres)],
            ..crate::combat::Field::default()
        }));
        e.run(70);
        let early = e.commands().contains(&Command::Use(CORPSE));
        e.run(200);
        (early, taken(&e))
    };
    assert_eq!(
        run(12.0),
        (false, vec![0x8000_0001]),
        "after 8 s, the monster far"
    );
    assert_eq!(
        run(3.0),
        (false, vec![]),
        "a monster close keeps it waiting"
    );
}

#[test]
fn a_chest_whose_lock_still_reads_locked_after_a_key_is_not_opened() {
    let mut inv = inventory(20);
    chest(&mut inv, CORPSE, true);
    let mut k = thing(0x5000_0301, "Glenden Key", ME);
    k.key = true;
    put(&mut inv, k);
    let mut e = with(chests(), inv);
    // The key's use is answered, but the chest stays locked.
    e.fits.push((0x5000_0301, CORPSE));
    e.run(2);
    e.fits.clear();
    e.inv.containers[0].locked = true;
    e.run(100);
    assert!(
        !e.commands().contains(&Command::Use(CORPSE)),
        "{:?}",
        e.commands()
    );
    assert!(notes(&e).contains(
        &"Auto-Loot: The Chest (#1) is locked and no key you carry opens it, so it is tried again in 10 minutes."
            .to_owned()
    ));
}

#[test]
fn an_open_container_with_nothing_listed_yet_waits_for_its_contents() {
    let mut inv = inventory(20);
    let mut c = corpse_of(CORPSE, Source::Own, Some("Ethangar"), 3.0);
    c.open = true;
    inv.containers.push(c);
    let mut e = errands(inv);
    e.run(10);
    // The contents come a second after the open.
    put(
        &mut e.inv,
        judged(
            thing(0x8000_0001, "Silver Ring", CORPSE),
            Verdict::Keep,
            "All",
        ),
    );
    e.run(30);
    assert_eq!(taken(&e), [0x8000_0001]);
    assert!(
        !notes(&e).iter().any(|n| n.contains("was wanted")),
        "{:?}",
        notes(&e)
    );
}

#[test]
fn a_chest_still_open_from_its_looting_waits_for_its_reset_to_shut_it() {
    let mut inv = inventory(20);
    chest(&mut inv, CORPSE, false);
    let mut e = with(chests(), inv);
    e.run(30);
    assert_eq!(taken(&e), [0x8000_0001]);
    // Still open in the client, and refilled: not judged again on stale contents.
    put(
        &mut e.inv,
        judged(
            thing(0x8000_0002, "Gold Ring", CORPSE),
            Verdict::Keep,
            "All",
        ),
    );
    e.run(1300);
    assert_eq!(taken(&e), [0x8000_0001]);
    // Its reset shuts it: its lock is read, and it is opened and looted again.
    e.inv.containers[0].open = false;
    e.run(100);
    assert_eq!(taken(&e), [0x8000_0001, 0x8000_0002]);
}

/// A corpse of the character's own kill `metres` off, lying at a known place.
fn far_corpse(metres: f32) -> (crate::Inventory, crate::Place) {
    let mut inv = inventory(20);
    let place = crate::Place {
        cell: 0xA9B4_0021,
        x: 60.0 + metres,
        y: 60.0,
        z: 0.0,
    };
    let mut c = corpse_of(CORPSE, Source::Own, Some("Ethangar"), metres);
    c.place = Some(place);
    with_ring(&mut inv, c, 0x8000_0001);
    (inv, place)
}

#[test]
fn a_corpse_out_of_reach_is_walked_to_as_combat_walks_and_then_opened() {
    let (inv, place) = far_corpse(12.0);
    let mut e = errands(inv);
    e.run(40);
    let cmds = e.commands();
    assert_eq!(
        cmds[..2],
        [
            Command::Walk {
                to: place,
                within: 1.5
            },
            Command::Use(CORPSE),
        ],
        "{cmds:?}"
    );
    assert_eq!(taken(&e), [0x8000_0001]);
    // Near enough already: opened at once, no walk.
    let (inv, _) = far_corpse(1.0);
    let mut e = errands(inv);
    e.run(20);
    assert_eq!(e.commands().first(), Some(&Command::Use(CORPSE)));
}

#[test]
fn a_walk_cut_short_goes_again_and_the_corpse_is_not_set_aside() {
    let (inv, _) = far_corpse(12.0);
    let mut e = errands(inv);
    e.walks_cut = 1;
    e.run(40);
    let walks = e
        .commands()
        .iter()
        .filter(|c| matches!(c, Command::Walk { .. }))
        .count();
    assert_eq!(walks, 2, "{:?}", e.commands());
    assert_eq!(taken(&e), [0x8000_0001]);
    assert!(
        !notes(&e).iter().any(|n| n.contains("blocked")),
        "{:#?}",
        notes(&e)
    );
}

#[test]
fn a_walk_that_fails_sets_the_corpse_aside_and_it_is_tried_again() {
    let (inv, _) = far_corpse(12.0);
    let mut e = errands(inv);
    e.walks_fail = true;
    e.run(20);
    assert!(notes(&e).contains(
        &"Auto-Loot: The Corpse of Mite (#1) could not be opened because the way there was blocked, so it is tried again in 30 seconds."
            .to_owned()
    ), "{:#?}", notes(&e));
    let walks = |e: &Errands| {
        e.commands()
            .iter()
            .filter(|c| matches!(c, Command::Walk { .. }))
            .count()
    };
    assert_eq!(walks(&e), 1, "not again before 30 seconds");
    e.run(250);
    assert_eq!(walks(&e), 1);
    // The way clears: the next try walks there and opens it.
    e.walks_fail = false;
    e.run(100);
    assert_eq!(walks(&e), 2);
    assert_eq!(taken(&e), [0x8000_0001]);
}

#[test]
fn the_walk_to_a_corpse_goes_straight_past_a_floor_that_hurt_and_a_corpse_lying_in_one_is_left() {
    let (inv, place) = far_corpse(12.0);
    let mut e = errands(inv);
    // Hurt a third of the way there: the walk still goes straight to the corpse, as RynthAi's
    // looter walks.
    e.world.obs.position = Some(crate::Place { x: 64.0, ..place });
    e.world.obs.hazard_hits = vec![crate::hazard::HazardHit {
        amount: 12,
        what: "lava".into(),
    }];
    e.run(1);
    e.world.obs.hazard_hits.clear();
    e.world.obs.position = Some(crate::Place { x: 60.0, ..place });
    e.run(10);
    let first = e
        .commands()
        .into_iter()
        .find(|c| matches!(c, Command::Walk { .. }))
        .expect("a walk");
    assert!(
        matches!(first, Command::Walk { to, .. } if to == place),
        "straight to the corpse: {first:?}"
    );
    // A corpse lying where a floor hurt is left.
    let (inv, place) = far_corpse(12.0);
    let mut e = errands(inv);
    e.world.obs.position = Some(place);
    e.world.obs.hazard_hits = vec![crate::hazard::HazardHit {
        amount: 12,
        what: "lava".into(),
    }];
    e.run(1);
    e.world.obs.hazard_hits.clear();
    e.world.obs.position = Some(crate::Place { x: 60.0, ..place });
    e.run(20);
    assert!(!e
        .commands()
        .iter()
        .any(|c| matches!(c, Command::Walk { .. } | Command::Use(_))));
    assert!(notes(&e).contains(
        &"Auto-Loot: The Corpse of Mite (#1) lies where a floor hurt you, so it was left."
            .to_owned()
    ));
}

#[test]
fn a_walk_to_a_corpse_gives_way_to_a_heal_and_goes_on_after() {
    let (inv, place) = far_corpse(12.0);
    let mut e = errands(inv);
    let low = std::rc::Rc::new(std::cell::Cell::new(false));
    e.engine.add(Box::new(Kit(std::rc::Rc::clone(&low))));
    e.serving = false;
    e.run(2);
    assert!(matches!(e.commands().last(), Some(Command::Walk { .. })));
    low.set(true);
    e.run(1);
    assert!(
        matches!(e.commands().last(), Some(Command::UseOn { .. })),
        "{:?}",
        e.commands()
    );
    let kit = e.world.sent.last().expect("the kit").0;
    e.world.answer(kit, Ok(()));
    e.serving = true;
    e.run(40);
    let walks = e
        .commands()
        .iter()
        .filter(|c| {
            **c == Command::Walk {
                to: place,
                within: 1.5,
            }
        })
        .count();
    assert_eq!(walks, 2, "walked again after the heal: {:?}", e.commands());
    assert_eq!(taken(&e), [0x8000_0001]);
}

/// An archer's arrow landing on the character.
fn arrow(archer: u32) -> pyreal_plugin_api::CombatEvent {
    pyreal_plugin_api::CombatEvent::Damage {
        side: pyreal_plugin_api::combat::Side::Taken,
        other: Some(archer),
        name: "Tusker Archer".into(),
        amount: 12,
        damage_type: pyreal_plugin_api::combat::DamageType::Pierce,
        critical: false,
        share: None,
        location: None,
        spell: None,
    }
}

/// One tick with `events` from the fights, then none.
fn struck(e: &mut Errands, events: Vec<pyreal_plugin_api::CombatEvent>) {
    e.world.obs.combat = events;
    e.run(1);
    e.world.obs.combat.clear();
}

#[test]
fn a_ranged_monster_at_15_metres_still_hitting_the_character_holds_looting() {
    const ARCHER: u32 = 0x8000_5000;
    let mut inv = inventory(20);
    with_ring(
        &mut inv,
        corpse_of(CORPSE, Source::Own, Some("Ethangar"), 2.0),
        0x8000_0001,
    );
    let mut e = errands(inv);
    let mut archer = crate::sample_combat::monster(ARCHER, "Tusker Archer", 15.0);
    archer.in_sight = Some(true);
    e.world.obs.field = Some(std::sync::Arc::new(crate::combat::Field {
        monsters: vec![archer],
        ..crate::combat::Field::default()
    }));
    // An arrow every two seconds for a minute: nothing is opened.
    for _ in 0..30 {
        struck(&mut e, vec![arrow(ARCHER)]);
        e.run(19);
    }
    assert!(e.commands().is_empty(), "{:?}", e.commands());
    // It stops shooting but still stands in sight: still nothing.
    e.run(100);
    assert!(e.commands().is_empty(), "{:?}", e.commands());
    // It dies: the corpse is opened.
    struck(
        &mut e,
        vec![pyreal_plugin_api::CombatEvent::Kill {
            id: ARCHER,
            name: "Tusker Archer".into(),
            own: true,
        }],
    );
    e.world.obs.field = Some(std::sync::Arc::new(crate::combat::Field::default()));
    e.run(20);
    assert_eq!(taken(&e), [0x8000_0001]);
}

#[test]
fn looting_starts_a_few_seconds_after_the_last_hit_with_no_monsters_known() {
    let mut inv = inventory(20);
    with_ring(
        &mut inv,
        corpse_of(CORPSE, Source::Own, Some("Ethangar"), 2.0),
        0x8000_0001,
    );
    let mut e = errands(inv);
    // Auto-Combat off: no monster distances, only the blows.
    struck(&mut e, vec![arrow(0x8000_5000)]);
    e.run(30);
    assert!(e.commands().is_empty(), "held 3 seconds after the hit");
    e.run(20);
    assert_eq!(e.commands().first(), Some(&Command::Use(CORPSE)));
}

#[test]
fn neither_boost_loot_nor_the_waiting_turn_loots_while_something_attacks_under_heal_at() {
    const ARCHER: u32 = 0x8000_5000;
    let mut inv = inventory(20);
    with_ring(
        &mut inv,
        corpse_of(CORPSE, Source::Own, Some("Ethangar"), 2.0),
        0x8000_0001,
    );
    let mut e = with(
        LootSettings {
            boost: true,
            ..LootSettings::default()
        },
        inv,
    );
    e.engine.add(Box::new(Fight));
    // Boost Loot's corpses first gives way to an attacker only under Heal At.
    let mut c = crate::sample::caster(crate::sample::catalogue(1800), 300);
    c.health = (100, 300);
    e.world.obs.heal_at = Some(60);
    e.world.obs.character = Some(std::sync::Arc::new(c));
    let mut archer = crate::sample_combat::monster(ARCHER, "Tusker Archer", 15.0);
    archer.in_sight = Some(true);
    e.world.obs.field = Some(std::sync::Arc::new(crate::combat::Field {
        monsters: vec![archer],
        ..crate::combat::Field::default()
    }));
    for _ in 0..30 {
        struck(&mut e, vec![arrow(ARCHER)]);
        e.run(19);
    }
    assert!(!e.commands().contains(&Command::Use(CORPSE)));
}

#[test]
fn loot_mode_rares_takes_only_rares_and_what_is_on_the_characters_own_corpse() {
    let mut inv = inventory(20);
    let mut rare = thing(0x8000_0001, "Pearl of Spell Purging", CORPSE);
    rare.never_sell = Some(crate::NeverSell::Rare);
    let mut marked = thing(0x8000_0002, "Silver Ring", CORPSE);
    marked.mark = Some(Mark::Keep);
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge Skulker", 3.0),
        vec![
            rare,
            marked,
            judged(
                thing(0x8000_0003, "Gold Helm", CORPSE),
                Verdict::Keep,
                "All",
            ),
        ],
    );
    let mut chest = corpse(SECOND, "Chest", 4.0);
    chest.source = Source::Chest;
    add_corpse(
        &mut inv,
        chest,
        vec![judged(
            thing(0x8000_0004, "Silver Ring", SECOND),
            Verdict::Keep,
            "All",
        )],
    );
    let mut own = corpse(THIRD, "Corpse of Mira", 5.0);
    own.source = Source::Mine;
    add_corpse(&mut inv, own, vec![thing(0x8000_0005, "Torn Cloak", THIRD)]);
    let rares = LootSettings {
        rares_only: true,
        chests: true,
        ..LootSettings::default()
    };
    let mut e = with(rares, inv.clone());
    e.run(60);
    let mut got = taken(&e);
    got.sort_unstable();
    assert_eq!(got, [0x8000_0001, 0x8000_0005], "{:?}", e.commands());
    // The loot profile's mode takes the rest too.
    let profile = LootSettings {
        chests: true,
        ..LootSettings::default()
    };
    let mut e = with(profile, inv);
    e.run(80);
    let mut got = taken(&e);
    got.sort_unstable();
    assert_eq!(got, (0x8000_0001..=0x8000_0005).collect::<Vec<_>>());
}
