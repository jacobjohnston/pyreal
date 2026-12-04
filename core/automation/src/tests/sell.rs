//! Auto-Sell over recorded inventories and the fake clock: when a trip is planned and its sell
//! list, the walk there, the sale, the restock and the walk back, a vendor that won't buy, the
//! list spread over ticks, the gate and the player taking the controls, and the row.

use pyreal_plugin_api::{
    AutoDomain, BotFeature, BotRule, DomainRule, PolicyOrigin, PolicySource, WorldPolicy,
};

use crate::inventory::{KeepMatch, KeptBy, Mark, Verdict, Ware};
use crate::sample_loot::{inventory, judged, put, take_out, thing, vendor, Errands, ME, VENDOR};
use crate::{Command, LineKind, LootSettings, Place, Restock, SellSettings, Settings};

/// A pack of 10 slots with 8 used: junk, profile sell items and things never sold.
fn filling() -> crate::Inventory {
    let mut inv = inventory(10);
    let mut junk = thing(0x5000_0101, "Rusty Sword", ME);
    junk.mark = Some(Mark::Junk);
    put(&mut inv, junk);
    put(
        &mut inv,
        judged(
            thing(0x5000_0102, "Gold Bracelet", ME),
            Verdict::Sell,
            "Sell",
        ),
    );
    let mut keep = judged(
        thing(0x5000_0103, "Silver Bracelet", ME),
        Verdict::Sell,
        "Sell",
    );
    keep.mark = Some(Mark::Keep);
    put(&mut inv, keep);
    let mut worn = thing(0x5000_0104, "Leather Cap", ME);
    worn.mark = Some(Mark::Junk);
    worn.worn = true;
    put(&mut inv, worn);
    let mut pack = thing(0x5000_0105, "Sack", ME);
    pack.mark = Some(Mark::Junk);
    pack.pack = true;
    put(&mut inv, pack);
    let mut worthless = thing(0x5000_0106, "Pebble", ME);
    worthless.mark = Some(Mark::Junk);
    worthless.value = 0;
    put(&mut inv, worthless);
    let mut attuned = thing(0x5000_0107, "Shadow Ring", ME);
    attuned.mark = Some(Mark::Junk);
    attuned.sellable = false;
    put(&mut inv, attuned);
    put(
        &mut inv,
        judged(thing(0x5000_0108, "Silver Ring", ME), Verdict::Keep, "Keep"),
    );
    inv.vendors.push(vendor(30.0));
    inv
}

fn errands(inv: crate::Inventory, sell: SellSettings) -> Errands {
    let mut e = Errands::new(LootSettings::default(), sell, inv, Settings::default());
    e.wares = vec![
        Ware {
            id: 0x7000_0001,
            name: "Mana Charge".into(),
            price: 50,
        },
        Ware {
            id: 0x7000_0002,
            name: "Healing Kit".into(),
            price: 2000,
        },
    ];
    e.switch(BotFeature::VendorTrip, true).expect("allowed");
    e
}

fn notes(e: &Errands) -> Vec<String> {
    e.engine
        .log()
        .lines()
        .filter(|l| l.kind == LineKind::Note)
        .map(|l| l.text.clone())
        .collect()
}

fn home() -> Place {
    Place {
        cell: 0xA9B4_0021,
        x: 60.0,
        y: 60.0,
        z: 0.0,
    }
}

#[test]
fn a_trip_is_planned_only_once_the_pack_fills_and_its_list_is_junk_and_profile_sell_items() {
    let mut inv = filling();
    // Three free slots: not yet.
    inv.packs[0].slots = 11;
    let mut e = errands(inv, SellSettings::default());
    e.run(20);
    assert!(e.commands().is_empty(), "{:?}", e.commands());
    let row = e
        .status()
        .feature(BotFeature::VendorTrip)
        .expect("row")
        .report
        .clone();
    assert_eq!(
        row.doing.as_deref(),
        Some("Goes when the pack has 2 free slots or fewer.")
    );
    // Two free slots: the trip goes, and its list is the junk and the profile's sell item.
    e.inv.packs[0].slots = 10;
    e.run(40);
    let sold: Vec<Command> = e
        .commands()
        .into_iter()
        .filter(|c| matches!(c, Command::Sell(_)))
        .collect();
    assert_eq!(sold, [Command::Sell(vec![0x5000_0101, 0x5000_0102])]);
    for id in [
        0x5000_0103,
        0x5000_0104,
        0x5000_0105,
        0x5000_0106,
        0x5000_0107,
        0x5000_0108,
    ] {
        assert!(e.inv.items.contains_key(&id), "{id:#x} is never sold");
    }
    // Junk only.
    let mut e = errands(
        filling(),
        SellSettings {
            profile: false,
            ..SellSettings::default()
        },
    );
    e.run(40);
    assert!(e.commands().contains(&Command::Sell(vec![0x5000_0101])));
    // Nothing to sell: no trip, however full.
    let mut inv = inventory(1);
    put(&mut inv, thing(0x5000_0108, "Silver Ring", ME));
    inv.vendors.push(vendor(30.0));
    let mut e = errands(inv, SellSettings::default());
    e.run(20);
    assert!(e.commands().is_empty());
    let row = e
        .status()
        .feature(BotFeature::VendorTrip)
        .expect("row")
        .report
        .clone();
    // The pack calls for a trip and nothing can make room: a warning.
    assert_eq!(
        row.doing.as_deref(),
        Some("Nothing carried is marked to sell, so no trip is made.")
    );
    assert!(row.warning);
    // With room to spare, nothing to sell is no problem.
    e.inv.packs[0].slots = 20;
    e.run(2);
    let row = e
        .status()
        .feature(BotFeature::VendorTrip)
        .expect("row")
        .report
        .clone();
    assert_eq!(
        row.doing.as_deref(),
        Some("Nothing carried is marked to sell.")
    );
    assert!(!row.warning);
}

#[test]
fn the_trip_walks_there_sells_buys_the_restock_list_and_walks_back() {
    let mut inv = filling();
    let mut charges = thing(0x5000_0110, "Mana Charge", ME);
    charges.stack = 2;
    charges.max_stack = 100;
    put(&mut inv, charges);
    inv.packs[0].slots = 11;
    let mut e = errands(
        inv,
        SellSettings {
            restock: vec![
                Restock {
                    name: "Mana Charge".into(),
                    count: 5,
                },
                Restock {
                    name: "Healing Kit".into(),
                    count: 1,
                },
                Restock {
                    name: "Lockpick".into(),
                    count: 3,
                },
            ],
            ..SellSettings::default()
        },
    );
    e.inv.coins = 1000;
    e.run(80);
    assert_eq!(
        e.commands(),
        [
            Command::WalkTo {
                object: VENDOR,
                metres: 3.0
            },
            Command::Use(VENDOR),
            Command::Sell(vec![0x5000_0101, 0x5000_0102]),
            // 3 more charges; the 2,000 pyreal kit is more than the 1,050 carried after selling.
            Command::Buy(vec![(0x7000_0001, 3)]),
            Command::CloseShop,
            Command::WalkBack(home()),
        ]
    );
    assert_eq!(e.world.obs.position, Some(home()));
    let lines = notes(&e);
    assert!(
        lines.contains(
            &"Auto-Sell: There were pyreals for 0 Healing Kit of the 1 wanted.".to_owned()
        ),
        "{lines:#?}"
    );
    assert!(lines.contains(&"Auto-Sell: Thomas the Shopkeeper does not sell Lockpick.".to_owned()));
    let done = e
        .engine
        .log()
        .lines()
        .filter(|l| l.text.starts_with("Auto-Sell finished"))
        .map(|l| l.text.clone())
        .collect::<Vec<_>>();
    assert_eq!(
        done,
        ["Auto-Sell finished: Sold 2 items to Thomas the Shopkeeper for 200 pyreals. Bought 3 Mana Charge."]
    );
    let row = e
        .status()
        .feature(BotFeature::VendorTrip)
        .expect("row")
        .report
        .clone();
    assert_eq!(
        row.settings.as_deref(),
        Some("Sells Junk-marked items and Loot.utl's sell items at the nearest vendor and walks back. Restocks Mana Charge to 5. Restocks Healing Kit to 1. Restocks Lockpick to 3.")
    );
    // The pack has room now: no second trip.
    let sent = e.commands().len();
    e.run(40);
    assert_eq!(e.commands().len(), sent);
}

#[test]
fn an_item_the_vendor_would_not_buy_is_kept_and_not_offered_again() {
    let mut inv = filling();
    inv.items.get_mut(&0x5000_0102).expect("bracelet").item_type = crate::sample_loot::GEM;
    let mut e = errands(inv, SellSettings::default());
    // This vendor buys weapons only.
    e.buys = crate::sample_loot::WEAPON;
    e.run(60);
    assert!(e.commands().contains(&Command::Sell(vec![0x5000_0101])));
    assert!(notes(&e).contains(
        &"Auto-Sell: Thomas the Shopkeeper does not buy 1 of the items, so they were kept."
            .to_owned()
    ));
    // A whole sale refused: those items are not offered again.
    let mut e = errands(filling(), SellSettings::default());
    e.serving = false;
    for _ in 0..10 {
        e.run(1);
        let out = e.world.outstanding().to_vec();
        for id in out {
            let is_sell =
                e.world.sent.iter().any(|(i, a)| {
                    *i == id && matches!(a.body, crate::Body::Command(Command::Sell(_)))
                });
            if is_sell {
                e.world.answer(id, Err("refused (0x0410)".into()));
            } else {
                e.serve();
            }
        }
    }
    e.serving = true;
    e.run(40);
    let sells = e
        .commands()
        .iter()
        .filter(|c| matches!(c, Command::Sell(_)))
        .count();
    assert_eq!(sells, 1, "{:?}", e.commands());
    assert!(notes(&e).contains(
        &"Auto-Sell: Thomas the Shopkeeper would not buy 2 items, so they were kept.".to_owned()
    ));
}

#[test]
fn a_big_sell_list_is_made_over_ticks_inside_the_budget_and_sold_in_batches() {
    let mut inv = inventory(62);
    for i in 0..60 {
        let mut t = thing(0x5000_0200 + i, "Rusty Sword", ME);
        t.mark = Some(Mark::Junk);
        put(&mut inv, t);
    }
    inv.vendors.push(vendor(10.0));
    let settings = Settings {
        tick_units: 8,
        ..Settings::default()
    };
    let mut e = Errands::new(
        LootSettings::default(),
        SellSettings::default(),
        inv,
        settings,
    );
    e.switch(BotFeature::VendorTrip, true).expect("allowed");
    let mut ticks = 0;
    while e.commands().is_empty() {
        e.after(0.1);
        ticks += 1;
        assert!(ticks < 20);
    }
    assert_eq!(ticks, 8, "60 items judged 8 a tick, then the walk");
    e.run(60);
    let batches: Vec<usize> = e
        .commands()
        .iter()
        .filter_map(|c| match c {
            Command::Sell(v) => Some(v.len()),
            _ => None,
        })
        .collect();
    assert_eq!(batches, [25, 25, 10]);
}

#[test]
fn no_vendor_in_sight_waits_a_while_and_says_so() {
    let mut inv = filling();
    inv.vendors.clear();
    let mut e = errands(inv, SellSettings::default());
    e.run(20);
    assert!(e.commands().is_empty());
    let row = e
        .status()
        .feature(BotFeature::VendorTrip)
        .expect("row")
        .report
        .clone();
    assert_eq!(
        row.doing.as_deref(),
        Some("No vendor is in sight, so nothing was sold.")
    );
    assert!(row.warning);
    // A named vendor not in sight.
    let mut e = errands(
        filling(),
        SellSettings {
            vendor: Some("Agnes the Grocer".into()),
            ..SellSettings::default()
        },
    );
    e.run(20);
    assert!(e.commands().is_empty());
    let row = e
        .status()
        .feature(BotFeature::VendorTrip)
        .expect("row")
        .report
        .clone();
    assert_eq!(
        row.doing.as_deref(),
        Some("Agnes the Grocer is not in sight, so nothing was sold.")
    );
    // Two minutes on, Agnes in sight: the trip goes.
    e.inv.vendors[0].name = "Agnes the Grocer".into();
    e.run(1);
    assert!(
        !e.commands().contains(&Command::Use(VENDOR)),
        "waits out its two minutes"
    );
    e.after(121.0);
    e.run(30);
    assert!(e.commands().contains(&Command::Use(VENDOR)));
}

#[test]
fn the_gate_refuses_the_trip_on_switching_on_and_stops_it_between_two_actions() {
    let published = |f: BotRule, domains: &[(AutoDomain, DomainRule)]| {
        let mut p = WorldPolicy::published(domains.iter().copied().collect());
        p.default = DomainRule::Allow;
        p.pk_automation = true;
        p.bots.rules.insert(BotFeature::VendorTrip.key().into(), f);
        p
    };
    let mut e = Errands::new(
        LootSettings::default(),
        SellSettings::default(),
        filling(),
        Settings::default(),
    );
    e.world.origin = PolicyOrigin::new(PolicySource::Server, None, Some(1));
    e.world.policy = published(BotRule::Deny, &[]);
    assert_eq!(
        e.switch(BotFeature::VendorTrip, true).expect_err("refused"),
        "This server does not allow Auto-Sell."
    );
    // The walk there is movement, which the trip needs too.
    e.world.policy = published(BotRule::Allow, &[(AutoDomain::Nav, DomainRule::Deny)]);
    assert!(e.switch(BotFeature::VendorTrip, true).is_err());
    e.world.policy = published(BotRule::Allow, &[(AutoDomain::Vendor, DomainRule::Deny)]);
    assert!(e.switch(BotFeature::VendorTrip, true).is_err());
    e.world.policy = published(BotRule::Allow, &[]);
    e.switch(BotFeature::VendorTrip, true).expect("allowed");
    e.serving = false;
    e.run(2);
    assert_eq!(
        e.commands(),
        [Command::WalkTo {
            object: VENDOR,
            metres: 3.0
        }]
    );
    // The server stops vendor trips while the character walks: nothing is sold.
    e.world.policy = published(BotRule::Deny, &[]);
    e.serve();
    e.serving = true;
    e.run(30);
    assert_eq!(e.commands().len(), 1, "{:?}", e.commands());
    assert!(e
        .world_told()
        .contains(&"This server no longer allows Auto-Sell. It has stopped.".to_owned()));
}

#[test]
fn the_player_taking_the_controls_ends_the_walk_without_walking_back() {
    let mut e = errands(filling(), SellSettings::default());
    e.serving = false;
    e.run(2);
    assert_eq!(e.commands().len(), 1, "the walk went");
    let id = e.world.outstanding()[0];
    e.world.answer(id, Err("interrupted".into()));
    e.serving = true;
    e.run(30);
    assert_eq!(
        e.commands().len(),
        1,
        "no walk back, no second try: {:?}",
        e.commands()
    );
    let row = e
        .status()
        .feature(BotFeature::VendorTrip)
        .expect("row")
        .report
        .clone();
    assert_eq!(
        row.doing.as_deref(),
        Some("Auto-Sell could not reach Thomas the Shopkeeper, so nothing was sold.")
    );
}

#[test]
fn the_row_says_where_the_trip_stands() {
    let mut e = errands(filling(), SellSettings::default());
    e.serving = false;
    let row = |e: &Errands| {
        e.status()
            .feature(BotFeature::VendorTrip)
            .expect("row")
            .report
            .doing
            .clone()
    };
    e.run(2);
    assert_eq!(
        row(&e).as_deref(),
        Some("Walking to Thomas the Shopkeeper to sell 2 items.")
    );
    e.serve();
    e.run(1);
    assert_eq!(
        row(&e).as_deref(),
        Some("Asking Thomas the Shopkeeper for their wares.")
    );
    e.serve();
    e.run(2);
    assert_eq!(
        row(&e).as_deref(),
        Some("Selling 2 items to Thomas the Shopkeeper.")
    );
    // The vendor's wares closed, then the walk back (vendor actions go two a second).
    let mut seen = Vec::new();
    for _ in 0..30 {
        e.serve();
        e.run(1);
        let r = row(&e).unwrap_or_default();
        if seen.last() != Some(&r) {
            seen.push(r);
        }
    }
    assert_eq!(
        seen,
        [
            "Closing Thomas the Shopkeeper's wares.",
            "Walking back.",
            "Nothing carried is marked to sell."
        ]
    );
    assert_eq!(
        e.status()
            .feature(BotFeature::VendorTrip)
            .expect("row")
            .report
            .notes,
        ["Sold 2 items to Thomas the Shopkeeper for 200 pyreals."]
    );
}

#[test]
fn the_rows_settings_change_what_sells_and_the_restock_list_by_name() {
    use crate::activity::Activity;
    use crate::AutoSell;
    let mut a = AutoSell::new(SellSettings::default());
    let set = |a: &mut AutoSell, k: &str, v: &str| Activity::<Command>::set_option(a, k, v);
    set(&mut a, "junk", "no").expect("taken");
    set(&mut a, "free_slots", "5").expect("taken");
    set(&mut a, "restock", "10\tMana Scarab").expect("taken");
    set(&mut a, "restock", "3\tHealing Kit").expect("taken");
    // A count for a ware on the list changes it, whatever its case; 0 takes it off.
    set(&mut a, "restock", "20\tmana scarab").expect("taken");
    set(&mut a, "restock", "0\tHealing Kit").expect("taken");
    assert!(!a.settings.junk && a.settings.free_slots == 5);
    assert_eq!(
        a.settings.restock,
        [Restock {
            name: "Mana Scarab".into(),
            count: 20
        }]
    );
    for (k, v) in [
        ("junk", "maybe"),
        ("restock", "ten\tKit"),
        ("restock", "5\t "),
        ("vendor", "x"),
    ] {
        assert!(set(&mut a, k, v).is_err(), "{k} {v}");
    }
}

/// A pack of 10 with 9 used: a plain Sell item, and items marked or ruled to sell that are
/// never sold, each with what makes it so.
fn guarded() -> crate::Inventory {
    use crate::NeverSell;
    let mut inv = inventory(10);
    put(
        &mut inv,
        judged(thing(0x5000_0201, "Plain Sword", ME), Verdict::Sell, "Sell"),
    );
    for (i, (name, never)) in [
        ("Ring of Rares", NeverSell::Rare),
        ("Tinkered Axe", NeverSell::Tinkered),
        ("Imbued Mace", NeverSell::Imbued),
        ("Retained Staff", NeverSell::Retained),
        ("Inscribed Robe", NeverSell::Inscribed),
        ("Trade Note (250,000)", NeverSell::TradeNote),
        ("Pyreal", NeverSell::Money),
    ]
    .into_iter()
    .enumerate()
    {
        let id = 0x5000_0210 + u32::try_from(i).expect("small");
        let mut t = judged(thing(id, name, ME), Verdict::Sell, "Sell");
        // The rare is marked Junk as well: the mark does not sell it either.
        if never == NeverSell::Rare {
            t.mark = Some(Mark::Junk);
        }
        t.never_sell = Some(never);
        put(&mut inv, t);
    }
    // A rare not appraised yet is known by its icon's underlay alone.
    let mut rare = judged(
        thing(0x5000_0220, "Pearl of Spell Purging", ME),
        Verdict::Sell,
        "Sell",
    );
    rare.appraised = false;
    rare.never_sell = Some(NeverSell::Rare);
    put(&mut inv, rare);
    inv.vendors.push(vendor(30.0));
    inv
}

#[test]
fn auto_sell_never_sells_a_rare_whatever_the_profile_says() {
    let mut e = errands(guarded(), SellSettings::default());
    e.run(80);
    let sold: Vec<Command> = e
        .commands()
        .into_iter()
        .filter(|c| matches!(c, Command::Sell(_)))
        .collect();
    assert_eq!(sold, [Command::Sell(vec![0x5000_0201])]);
    assert!(
        !e.commands().contains(&Command::Appraise(0x5000_0220)),
        "a known rare needs no appraisal"
    );
    for id in 0x5000_0210..=0x5000_0216 {
        assert!(e.inv.items.contains_key(&id), "{id:#x} is never sold");
    }
    assert!(e.inv.items.contains_key(&0x5000_0220));
    let lines = notes(&e);
    for line in [
        "Auto-Sell: Auto-Sell keeps the Ring of Rares: it is a rare.",
        "Auto-Sell: Auto-Sell keeps the Tinkered Axe: it is tinkered.",
        "Auto-Sell: Auto-Sell keeps the Imbued Mace: it is imbued.",
        "Auto-Sell: Auto-Sell keeps the Retained Staff: it is retained.",
        "Auto-Sell: Auto-Sell keeps the Inscribed Robe: it is inscribed.",
        "Auto-Sell: Auto-Sell keeps the Trade Note (250,000): it is a trade note.",
        "Auto-Sell: Auto-Sell keeps the Pyreal: it is money.",
        "Auto-Sell: Auto-Sell keeps the Pearl of Spell Purging: it is a rare.",
    ] {
        assert!(lines.contains(&line.to_owned()), "{line}: {lines:#?}");
    }
    // Each is said once, not on every trip.
    let said = lines.iter().filter(|l| l.contains("Ring of Rares")).count();
    assert_eq!(said, 1);
    // Only never-sold items left to sell: no trip, however full.
    let mut inv = guarded();
    take_out(&mut inv, 0x5000_0201);
    inv.packs[0].slots = 8;
    let mut e = errands(inv, SellSettings::default());
    e.run(40);
    assert!(e.commands().is_empty(), "{:?}", e.commands());
}

#[test]
fn a_keep_rule_that_matches_or_might_match_keeps_a_profile_sell_item_from_the_vendor() {
    let mut inv = inventory(5);
    put(
        &mut inv,
        judged(thing(0x5000_0301, "Plain Sword", ME), Verdict::Sell, "Sell"),
    );
    // A later Keep rule might match it, once an appraisal or what the client can't read tells.
    let mut maybe = judged(thing(0x5000_0302, "Gold Sword", ME), Verdict::Sell, "Sell");
    maybe.judged.as_mut().expect("judged").kept_by =
        Some(kept("Good swords", KeepMatch::Unreadable));
    put(&mut inv, maybe);
    // A rule before the Sell rule might match it: the Sell rule is not sure.
    let mut unsure = judged(
        thing(0x5000_0303, "Silver Sword", ME),
        Verdict::Sell,
        "Sell",
    );
    unsure.judged.as_mut().expect("judged").certain = false;
    put(&mut inv, unsure);
    // The player's own Junk mark sells it all the same.
    let mut junk = judged(thing(0x5000_0304, "Iron Sword", ME), Verdict::Sell, "Sell");
    junk.judged.as_mut().expect("judged").kept_by = Some(kept("Good swords", KeepMatch::Matches));
    junk.mark = Some(Mark::Junk);
    put(&mut inv, junk);
    inv.vendors.push(vendor(30.0));
    let mut e = errands(inv, SellSettings::default());
    e.run(80);
    assert!(
        e.commands()
            .contains(&Command::Sell(vec![0x5000_0301, 0x5000_0304])),
        "{:?}",
        e.commands()
    );
    assert!(e.inv.items.contains_key(&0x5000_0302));
    assert!(e.inv.items.contains_key(&0x5000_0303));
    let lines = notes(&e);
    for line in [
        "Auto-Sell: Auto-Sell keeps the Gold Sword. The rule Sell would sell it, but the rule Good swords might match it too, since it asks about something Pyreal can't read, such as an item's colours, and a Keep rule always wins when selling.",
        "Auto-Sell: Auto-Sell keeps the Silver Sword: a rule before its Sell rule may match it.",
    ] {
        assert!(lines.contains(&line.to_owned()), "{line}: {lines:#?}");
    }
}

#[test]
fn an_item_to_sell_is_appraised_first_and_kept_when_its_appraisal_never_comes() {
    let mut inv = inventory(4);
    let mut a = judged(thing(0x5000_0401, "Plain Sword", ME), Verdict::Sell, "Sell");
    a.appraised = false;
    put(&mut inv, a);
    let mut b = thing(0x5000_0402, "Rusty Mace", ME);
    b.mark = Some(Mark::Junk);
    b.appraised = false;
    put(&mut inv, b);
    inv.vendors.push(vendor(30.0));
    let mut e = errands(inv, SellSettings::default());
    // The mace's appraisal never comes.
    e.silent.push(0x5000_0402);
    e.run(120);
    let cmds = e.commands();
    let walk = cmds
        .iter()
        .position(|c| matches!(c, Command::WalkTo { .. }))
        .expect("the trip goes");
    for id in [0x5000_0401, 0x5000_0402] {
        let at = cmds
            .iter()
            .position(|c| *c == Command::Appraise(id))
            .unwrap_or_else(|| panic!("{id:#x} appraised: {cmds:?}"));
        assert!(at < walk, "appraised before the walk");
    }
    assert!(cmds.contains(&Command::Sell(vec![0x5000_0401])), "{cmds:?}");
    assert!(e.inv.items.contains_key(&0x5000_0402));
    assert!(notes(&e).contains(
        &"Auto-Sell: Auto-Sell keeps the Rusty Mace: it could not be appraised.".to_owned()
    ));
}

fn kept(rule: &str, how: KeepMatch) -> KeptBy {
    KeptBy {
        rule: rule.into(),
        how,
    }
}

#[test]
fn a_keep_rule_against_a_sell_rule_is_said_once_naming_both_rules_and_why() {
    let mut inv = inventory(5);
    for (id, name, how) in [
        (0x5000_0501, "Gold Bracelet", KeepMatch::Matches),
        (0x5000_0502, "Silver Bracelet", KeepMatch::Unappraised),
    ] {
        let mut t = judged(thing(id, name, ME), Verdict::Sell, "Sell Valuables");
        t.judged.as_mut().expect("judged").kept_by = Some(kept("Keep Jewelry", how));
        put(&mut inv, t);
    }
    // The Silver Bracelet's appraisal never comes.
    inv.items.get_mut(&0x5000_0502).expect("bracelet").appraised = false;
    inv.packs[0].slots = 4;
    inv.vendors.push(vendor(30.0));
    let mut e = errands(inv, SellSettings::default());
    e.silent.push(0x5000_0502);
    // A long while with the pack calling for a trip: each line comes once.
    e.run(400);
    let lines = notes(&e);
    for line in [
        "Auto-Sell: Auto-Sell keeps the Gold Bracelet. The rule Sell Valuables would sell it, but the rule Keep Jewelry also matches it, and a Keep rule always wins when selling.",
        "Auto-Sell: Auto-Sell keeps the Silver Bracelet. The rule Sell Valuables would sell it, but the rule Keep Jewelry might match it too, since what only an appraisal shows of it is not known, and a Keep rule always wins when selling.",
    ] {
        assert_eq!(
            lines.iter().filter(|l| *l == line).count(),
            1,
            "{line}: {lines:#?}"
        );
    }
    assert!(!e.commands().iter().any(|c| matches!(c, Command::Sell(_))));
}
