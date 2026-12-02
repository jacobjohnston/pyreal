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
    let mut e = Errands::new(
        LootSettings::default(),
        SellSettings::default(),
        inv,
        Settings::default(),
    );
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
        .contains(&"Auto-Loot: Took 5 items from the Corpse of Drudge Skulker.".to_owned()));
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
    // Long enough for the silent move to time out twice.
    for _ in 0..200 {
        e.run(1);
    }
    let lines = notes(&e);
    for line in [
        "Auto-Loot: Left the Lugian Hammer in the Corpse of Drudge Skulker because it is too heavy to carry.",
        "Auto-Loot: Left the Quest Key in the Corpse of Drudge Skulker because you can carry only one.",
        "Auto-Loot: Left the Ancient Tome in the Corpse of Drudge Skulker because you finished its quest too recently.",
        "Auto-Loot: Left the Odd Stone in the Corpse of Drudge Skulker because the server did not answer.",
    ] {
        assert_eq!(lines.iter().filter(|l| *l == line).count(), 1, "{line}: {lines:#?}");
    }
    let t = taken(&e);
    assert!(!t.contains(&0x8000_0001), "never sent: {t:x?}");
    assert_eq!(t.iter().filter(|i| **i == 0x8000_0002).count(), 1);
    assert_eq!(t.iter().filter(|i| **i == 0x8000_0003).count(), 1);
    assert_eq!(
        t.iter().filter(|i| **i == 0x8000_0004).count(),
        2,
        "one more try after no answer"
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
    let mut e = errands(inv);
    // Auto-Sell on, so the watchdog lets a full pack be.
    e.switch(BotFeature::VendorTrip, true).expect("allowed");
    e.run(30);
    assert_eq!(taken(&e), [0x8000_0001]);
    assert!(e.inv.pack_full());
    assert!(e.world.obs.pack_full, "the world says so to the watchdog");
    assert!(notes(&e).contains(
        &"Auto-Loot: Your pack is full, so 2 items were left in the Corpse of Drudge Skulker."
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
        Some("Your pack is full, so 2 items were left in the Corpse of Drudge Skulker.")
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
    let hammer = "Auto-Loot: Left the Lugian Hammer in the Corpse of Drudge Skulker because it is too heavy to carry.";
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
    // Auto-Sell off: the watchdog stops the run.
    let mut e = errands(full());
    e.run(15);
    assert_eq!(
        e.status().phase,
        Phase::Stopped(HardStop::PackFull.sentence()),
        "stopped once the watchdog looked"
    );
    // Auto-Sell on: it may make room, so the run goes on.
    let mut e = errands(full());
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
        Some("Opening the Corpse of Drudge Skulker.")
    );
    e.serve();
    e.run(2);
    e.serve();
    e.run(1);
    assert_eq!(
        row(&e).doing.as_deref(),
        Some("Looting the Corpse of Drudge Skulker: 2 of 3 items.")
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
