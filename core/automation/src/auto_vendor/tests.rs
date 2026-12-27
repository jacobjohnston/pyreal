//! AutoVendor's planning, as RynthAi's own tests have it, its refusals to sell, and its runs:
//! Test Mode sending nothing, a run to its end, a refused trade, the lists and the vendor opener.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use crate::inventory::{Inventory, KeepMatch, KeptBy, Mark, NeverSell, Thing, Verdict};
use crate::sample_loot::{inventory, judged, put, take_out, thing, ME, SIDE, VENDOR};
use crate::Command;

use super::planner::{
    self, add_sell_plan, estimate_cost, next_trade, next_trade_with, player_pays, vendor_pays,
    ForSale, SplitOffs, Trade, Wish,
};
use super::{
    grouped, AutoVendor, Carried, Counter, Listing, Out, Seen, VendorSettings, Wanted, MAX_FAILURES,
};

mod random;

const NOTE: u32 = 0x0004_0000;

fn secs(s: u64) -> Duration {
    Duration::from_secs(s)
}

fn listing(id: u32, name: &str, value: u32, max_stack: u32) -> Listing {
    Listing {
        id,
        name: name.to_owned(),
        item_type: 0x1000,
        stack: 1,
        max_stack,
        value,
        ..Listing::default()
    }
}

fn wanted(mut l: Listing, keep: Option<u32>) -> Listing {
    l.wanted = Some(Wanted {
        keep,
        rule: format!("B: {}", l.name),
    });
    l
}

fn counter(listings: Vec<Listing>) -> Counter {
    Counter {
        vendor: VENDOR,
        name: "Test Vendor".into(),
        buy_rate: 1.0,
        sell_rate: 1.0,
        types: u32::MAX,
        currency: None,
        listings,
    }
}

fn seen(inv: Inventory, listings: Vec<Listing>) -> Seen {
    let carried = inv
        .items
        .keys()
        .map(|id| {
            (
                *id,
                Carried {
                    takes: true,
                    place: "Main Pack".into(),
                    order: id & 0xFFFF,
                    ..Carried::default()
                },
            )
        })
        .collect();
    Seen {
        counter: Some(counter(listings)),
        inventory: Arc::new(inv),
        carried,
        funds: 100_000,
        free_main: 50,
        free_packs: 2,
        pyreal_stack: 25_000,
        judged: true,
        ready: true,
        listed: (false, false),
        own_profile: false,
    }
}

/// An item a Sell rule surely sells.
fn junk(id: u32, name: &str) -> Thing {
    judged(thing(id, name, ME), Verdict::Sell, "S: junk")
}

fn pack_of(items: Vec<Thing>) -> Inventory {
    let mut inv = inventory(100);
    for t in items {
        put(&mut inv, t);
    }
    inv
}

fn live() -> VendorSettings {
    VendorSettings {
        enabled: true,
        test_mode: false,
        ..VendorSettings::default()
    }
}

fn sold(seen: &Seen, settings: &VendorSettings) -> Vec<String> {
    let c = seen.counter.as_ref().expect("a vendor");
    planner::for_sale(c, seen, settings, &BTreeSet::new(), &SplitOffs::default())
        .into_iter()
        .map(|s| s.name)
        .collect()
}

fn lines(out: &[Out]) -> Vec<&str> {
    out.iter()
        .filter_map(|o| match o {
            Out::Say(l) => Some(l.as_str()),
            _ => None,
        })
        .collect()
}

fn sends(out: &[Out]) -> Vec<&Out> {
    out.iter().filter(|o| !matches!(o, Out::Say(_))).collect()
}

#[test]
fn autovendor_starts_off_and_in_test_mode_with_rynthais_defaults() {
    let d = VendorSettings::default();
    assert!(!d.enabled && d.test_mode && d.buying && d.selling && d.merchant_info);
    assert!(!d.think && !d.main_pack_only);
    assert_eq!((d.tries, d.tries_ms), (4, 5000));
}

#[test]
fn prices_round_as_the_server_does_and_a_limited_listing_costs_at_least_itself() {
    assert_eq!(player_pays(1.5, false, 10), 15);
    assert_eq!(player_pays(0.5, true, 100), 115);
    assert_eq!(vendor_pays(0.5, false, 101), 50);
    assert_eq!(vendor_pays(0.5, true, 100), 100);
    assert_eq!(vendor_pays(0.001, false, 1), 1);
    let c = counter(Vec::new());
    let mut l = listing(1, "Taper", 10, 100);
    assert_eq!(estimate_cost(&c, &l, 250), 2500);
    l.stack = 50;
    l.value = 500;
    l.amount = Some(50);
    assert_eq!(estimate_cost(&c, &l, 1), 500);
}

#[test]
fn keep_counts_buy_only_the_shortfall_and_notes_come_last() {
    let mut note = wanted(listing(12, "Trade Note", 250_000, 100), None);
    note.item_type = NOTE;
    let mut pack = wanted(listing(13, "Pack", 100, 1), Some(3));
    (pack.container, pack.pack_slot) = (true, true);
    let mut bag = wanted(listing(14, "Bag", 50, 1), Some(5));
    (bag.container, bag.pack_slot) = (true, true);
    let listings = vec![
        note,
        wanted(listing(10, "Prismatic Taper", 5, 100), Some(1000)),
        wanted(listing(11, "Mana Scarab", 40, 100), Some(50)),
        pack,
        bag,
    ];
    let mut tapers = thing(0x5000_0001, "Prismatic Taper", ME);
    tapers.stack = 150;
    // Worn ammunition counts as held.
    let mut worn = thing(0x5000_0002, "Prismatic Taper", ME);
    (worn.stack, worn.worn) = (100, true);
    let mut scarabs = thing(0x5000_0003, "Mana Scarab", ME);
    scarabs.stack = 60;
    let mut packs: Vec<Thing> = (4..6).map(|n| thing(0x5000_0000 + n, "Pack", ME)).collect();
    for p in &mut packs {
        p.pack = true;
    }
    let mut items = vec![tapers, worn, scarabs];
    items.extend(packs);
    let s = seen(pack_of(items), listings);
    let c = s.counter.as_ref().expect("a vendor");
    let got: Vec<(&str, u64)> = planner::wishes(c, &s)
        .iter()
        .map(|w| (c.listings[w.listing].name.as_str(), w.amount))
        .collect();
    assert_eq!(
        got,
        [
            ("Prismatic Taper", 750),
            ("Pack", 1),
            ("Trade Note", u64::MAX)
        ]
    );
}

fn wish(listing: usize, amount: u64) -> Wish {
    Wish {
        listing,
        amount,
        rule: "w".into(),
    }
}

fn bought(s: &Seen, wishes: &[Wish]) -> Vec<(usize, u64)> {
    match next_trade(s.counter.as_ref().expect("a vendor"), s, wishes, &[]) {
        Trade::Buy { lines, total } => {
            assert!(total <= s.funds);
            lines
        }
        Trade::Done(_) => Vec::new(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_buy_keeps_to_the_money_the_stock_the_slots_and_5000() {
    let mut s = seen(inventory(100), vec![listing(1, "Taper", 10, 5000)]);
    assert_eq!(bought(&s, &[wish(0, 750)]), [(0, 750)]);
    s.funds = 1005;
    assert_eq!(bought(&s, &[wish(0, 750)]), [(0, 100)]);
    s.funds = 10_000_000;
    assert_eq!(bought(&s, &[wish(0, u64::MAX)]), [(0, 5000)]);

    let mut l = listing(2, "Rare Thing", 10, 1);
    l.amount = Some(3);
    let s = seen(inventory(100), vec![l]);
    assert_eq!(bought(&s, &[wish(0, 10)]), [(0, 3)]);

    let mut s = seen(inventory(100), vec![listing(3, "Arrow", 1, 100)]);
    s.free_main = 3;
    assert_eq!(
        bought(&s, &[wish(0, 500)]),
        [(0, 100)],
        "two slots are kept"
    );
    s.free_main = 1;
    assert_eq!(bought(&s, &[wish(0, 5)]), [], "one slot is always kept");

    // A part filled ends the batch; what can't be paid for is passed over while it is empty.
    let mut s = seen(
        inventory(100),
        vec![listing(4, "A", 10, 1), listing(5, "B", 11, 1)],
    );
    s.funds = 300;
    assert_eq!(bought(&s, &[wish(0, 50), wish(1, 5)]), [(0, 30)]);
    let mut s = seen(
        inventory(100),
        vec![listing(6, "Dear", 1, 1), listing(7, "Cheap", 5, 1)],
    );
    s.counter.as_mut().expect("a vendor").listings[0].value = 1;
    s.funds = 4;
    assert_eq!(bought(&s, &[wish(1, 2), wish(0, 2)]), [(0, 2)]);

    let mut pack = listing(8, "Pack", 50, 1);
    pack.pack_slot = true;
    let mut s = seen(inventory(100), vec![pack]);
    s.free_main = 0;
    assert_eq!(bought(&s, &[wish(0, 5)]), [(0, 2)], "pack slots");

    let s = seen(inventory(100), vec![listing(9, "Broken", 0, 1)]);
    let c = s.counter.as_ref().expect("a vendor");
    assert!(matches!(
        next_trade(c, &s, &[wish(0, 1)], &[]),
        Trade::Fatal(m) if m.starts_with("AutoVendor Fatal - No vendor price found")
    ));
}

fn sale(id: u32, value: u32, stack: u32) -> ForSale {
    ForSale {
        id,
        name: "Gem".into(),
        class: 0,
        item_type: 0x800,
        stack,
        max_stack: 1,
        value,
        rule: "S".into(),
        place: "Main Pack".into(),
        order: id,
    }
}

#[test]
fn a_sale_takes_99_at_most_and_leaves_room_for_its_pyreals() {
    let mut s = seen(inventory(100), Vec::new());
    let c = counter(Vec::new());
    let many: Vec<ForSale> = (1..=120).map(|i| sale(i, 100, 1)).collect();
    let Trade::Sell { items, total } = next_trade(&c, &s, &[], &many) else {
        panic!("a sale");
    };
    assert_eq!((items.len(), total), (99, 9900));

    s.free_main = 3;
    assert!(matches!(
        next_trade(&c, &s, &[], &[sale(1, 100_000, 100)]),
        Trade::Split { count: 25, .. }
    ));
    let three = [sale(1, 20_000, 1), sale(2, 20_000, 1), sale(3, 20_000, 1)];
    assert!(
        matches!(next_trade(&c, &s, &[], &three), Trade::Sell { items, .. } if items.len() == 2)
    );
    s.free_main = 2;
    assert!(matches!(
        next_trade(&c, &s, &[], &[sale(1, 100_000, 100)]),
        Trade::Fatal(m) if m.contains("No inventory room to sell Gem")
    ));
    assert_eq!(next_trade(&c, &s, &[], &[]), Trade::Done(None));
    // A trade note is not sold with nothing to buy.
    let mut note = sale(4, 100, 1);
    note.item_type = NOTE;
    assert_eq!(next_trade(&c, &s, &[], &[note]), Trade::Done(None));
}

#[test]
fn nothing_auto_sell_keeps_is_sold_whatever_the_rule_says() {
    let change = |name: &str, f: &dyn Fn(&mut Thing)| {
        let mut t = junk(0x5000_0010, name);
        f(&mut t);
        t
    };
    let kept: Vec<(Thing, &str)> = vec![
        (
            change("rare", &|t| t.never_sell = Some(NeverSell::Rare)),
            "a rare",
        ),
        (
            change("tinkered", &|t| t.never_sell = Some(NeverSell::Tinkered)),
            "tinkered",
        ),
        (
            change("imbued", &|t| t.never_sell = Some(NeverSell::Imbued)),
            "imbued",
        ),
        (
            change("retained", &|t| t.never_sell = Some(NeverSell::Retained)),
            "retained",
        ),
        (
            change("inscribed", &|t| t.never_sell = Some(NeverSell::Inscribed)),
            "inscribed",
        ),
        (
            change("money", &|t| t.never_sell = Some(NeverSell::Money)),
            "money",
        ),
        (
            change("unappraised", &|t| t.appraised = false),
            "not identified",
        ),
        (
            change("marked", &|t| t.mark = Some(Mark::Keep)),
            "marked Keep",
        ),
        (change("worn", &|t| t.worn = true), "equipped"),
        (change("side pack", &|t| t.pack = true), "a container"),
        (change("worthless", &|t| t.value = 0), "of no value"),
        (
            change("attuned", &|t| (t.attuned, t.sellable) = (true, false)),
            "attuned",
        ),
        (
            change("unsellable", &|t| t.sellable = false),
            "not sellable",
        ),
        (change("elsewhere", &|t| t.container = 77), "not carried"),
    ];
    let settings = live();
    for (t, why) in kept {
        let id = t.id;
        let name = t.name.clone();
        let s = seen(pack_of(vec![t]), Vec::new());
        assert_eq!(sold(&s, &settings), Vec::<String>::new(), "{name}");
        let t = &s.inventory.items[&id];
        assert_eq!(planner::never_sold(&s, t, false), Some(why), "{name}");
    }

    // A Keep rule that matches or might, a Sell rule that is not sure, and no Sell rule at all.
    let mut might = junk(0x5000_0011, "might keep");
    might.judged.as_mut().expect("judged").kept_by = Some(KeptBy {
        rule: "K".into(),
        how: KeepMatch::Unreadable,
    });
    let mut unsure = junk(0x5000_0012, "unsure");
    unsure.judged.as_mut().expect("judged").certain = false;
    let kept = judged(thing(0x5000_0013, "kept", ME), Verdict::Keep, "K");
    let s = seen(pack_of(vec![might, unsure, kept]), Vec::new());
    assert_eq!(sold(&s, &settings), Vec::<String>::new());
    assert_eq!(planner::held_back(&s, &settings).len(), 2);

    // A focus, a thing with room inside, and what the vendor won't take.
    let mut s = seen(
        pack_of(vec![
            junk(0x5000_0021, "focus"),
            junk(0x5000_0022, "holds"),
            junk(0x5000_0023, "refused"),
            junk(0x5000_0024, "plain"),
        ]),
        Vec::new(),
    );
    s.carried.get_mut(&0x5000_0021).expect("carried").focus = true;
    s.carried.get_mut(&0x5000_0022).expect("carried").holds = true;
    s.carried.get_mut(&0x5000_0023).expect("carried").takes = false;
    assert_eq!(sold(&s, &settings), ["plain"]);
}

#[test]
fn a_salvage_bag_sells_with_no_rule_or_only_its_salvage_rule_unless_a_keep_rule_may_match() {
    let bag = |id, name: &str, verdict, rule: Option<&str>| {
        let mut t = judged(thing(id, name, ME), verdict, rule.unwrap_or("none"));
        let j = t.judged.as_mut().expect("judged");
        j.rule = rule.map(str::to_owned);
        t.bag = Some(crate::inventory::Bag {
            material: 60,
            workmanship: 5.0,
            units: 100,
        });
        t
    };
    let mut kept = bag(0x5000_0033, "Kept Salvage (100)", Verdict::Leave, None);
    kept.judged.as_mut().expect("judged").kept_by = Some(crate::inventory::KeptBy {
        rule: "K: bags".to_owned(),
        how: crate::inventory::KeepMatch::Matches,
    });
    let mut unsure = bag(
        0x5000_0034,
        "Unsure Salvage (100)",
        Verdict::Salvage,
        Some("S: low"),
    );
    unsure.judged.as_mut().expect("judged").certain = false;
    let mut plain = judged(thing(0x5000_0036, "not a bag", ME), Verdict::Leave, "none");
    plain.judged.as_mut().expect("judged").rule = None;
    let s = seen(
        pack_of(vec![
            bag(0x5000_0031, "Gold Salvage (91)", Verdict::Leave, None),
            bag(
                0x5000_0032,
                "Salvage (100)",
                Verdict::Salvage,
                Some("S: low"),
            ),
            kept,
            unsure,
            bag(
                0x5000_0035,
                "Ruled Out Salvage (100)",
                Verdict::Leave,
                Some("No loot"),
            ),
            plain,
        ]),
        Vec::new(),
    );
    let mut names = sold(&s, &live());
    names.sort_unstable();
    assert_eq!(names, ["Gold Salvage (91)", "Salvage (100)"]);
}

#[test]
fn a_crafting_item_of_the_salvage_type_is_not_sold_as_a_salvage_bag() {
    let material = |id, name: &str, verdict, rule: Option<&str>| {
        let mut t = judged(thing(id, name, ME), verdict, "none");
        t.judged.as_mut().expect("judged").rule = rule.map(str::to_owned);
        t.bag = Some(crate::inventory::Bag {
            material: 60,
            workmanship: 5.0,
            units: 0,
        });
        t
    };
    let salvage = Some("S: Tourmaline");
    let s = seen(
        pack_of(vec![
            material(0x5000_0031, "Tourmaline Hammer", Verdict::Leave, None),
            material(0x5000_0032, "Tourmaline Hammer", Verdict::Salvage, salvage),
            material(0x5000_0033, "Foolproof Salvage", Verdict::Leave, None),
            material(0x5000_0034, "Salvaged Iron", Verdict::Leave, None),
            material(0x5000_0035, "Ruled Hammer", Verdict::Sell, Some("Sell it")),
        ]),
        Vec::new(),
    );
    let mut names = sold(&s, &live());
    names.sort_unstable();
    assert_eq!(names, ["Ruled Hammer", "Salvaged Iron"]);
}

#[test]
fn bonded_sells_side_pack_contents_sell_and_main_pack_only_keeps_them() {
    let mut bonded = junk(0x5000_0001, "bonded pea");
    bonded.bonded = true;
    let mut aside = junk(0x5000_0002, "aside");
    aside.container = SIDE;
    let mut inv = inventory(100);
    inv.packs.push(crate::inventory::Pack {
        id: SIDE,
        slots: 24,
        used: 0,
    });
    put(&mut inv, bonded);
    put(&mut inv, aside);
    let s = seen(inv, Vec::new());
    let mut settings = live();
    assert_eq!(sold(&s, &settings).len(), 2);
    settings.main_pack_only = true;
    assert_eq!(sold(&s, &settings), ["bonded pea"]);
    settings.selling = false;
    assert!(sold(&s, &settings).is_empty());
}

/// A pack with something to appraise, something to sell, and a vendor with something wanted.
fn busy_vendor() -> Seen {
    let mut unknown = junk(0x5000_0002, "Gold Ring");
    unknown.appraised = false;
    seen(
        pack_of(vec![junk(0x5000_0001, "Bracelet"), unknown]),
        vec![wanted(listing(0x7000_0001, "Taper", 10, 100), Some(100))],
    )
}

#[test]
fn test_mode_prints_what_it_would_do_and_sends_nothing() {
    let mut av = AutoVendor::new(VendorSettings {
        enabled: true,
        think: true,
        ..VendorSettings::default()
    });
    let s = busy_vendor();
    av.start(VENDOR, "Test Vendor", secs(0));
    let mut out = av.tick(secs(1), Some(&s));
    for t in 2..90 {
        out.extend(av.tick(secs(t), Some(&s)));
    }
    assert_eq!(sends(&out), Vec::<&Out>::new());
    let said = lines(&out).join("\n");
    for line in [
        "AutoVendor test mode",
        "Spell Components -> Taper * 100 - B: Taper",
        "Main Pack: Bracelet - S: junk",
        "Main Pack: Gold Ring",
        "Next step: buy 100x Taper",
        "nothing was bought or sold",
        "AutoVendor finished: Test Vendor",
    ] {
        assert!(said.contains(line), "{line}\n{said}");
    }
    assert_eq!(av.running(), None);

    // The lists and the commands send nothing in Test Mode either.
    let mut out = av.add_buy(5, "taper", false, s.counter.as_ref());
    out.extend(av.buy_all(&s));
    out.extend(av.add_sell(1, "bracelet", false, secs(100), &s));
    for t in 101..120 {
        out.extend(av.tick(secs(t), Some(&s)));
    }
    out.extend(av.sell_all(&s));
    // A stack too big for addsell is not split.
    let mut big = junk(0x5000_0009, "Pea");
    (big.stack, big.max_stack) = (50, 100);
    let s = seen(pack_of(vec![big]), Vec::new());
    out.extend(av.add_sell(10, "pea", false, secs(130), &s));
    out.extend(av.tick(secs(131), Some(&s)));
    assert_eq!(sends(&out), Vec::<&Out>::new());
    assert!(lines(&out).iter().any(|l| l.contains("no stack was split")));
}

#[test]
fn a_run_identifies_buys_sells_and_says_it_finished() {
    let mut av = AutoVendor::new(VendorSettings {
        think: true,
        ..live()
    });
    let mut s = busy_vendor();
    av.start(VENDOR, "Test Vendor", secs(0));
    assert!(av.holds(secs(0)));
    let out = av.tick(secs(1), Some(&s));
    assert_eq!(lines(&out), ["AutoVendor: identifying 1 item(s)..."]);
    let out = av.tick(secs(2), Some(&s));
    assert_eq!(out, [Out::Act(Command::Appraise(0x5000_0002))]);
    // The appraisal comes.
    let mut inv = (*s.inventory).clone();
    inv.items.get_mut(&0x5000_0002).expect("the ring").appraised = true;
    s.inventory = Arc::new(inv);
    assert!(av.tick(secs(3), Some(&s)).is_empty());

    let out = av.tick(secs(4), Some(&s));
    assert!(out.contains(&Out::Act(Command::Buy(vec![(0x7000_0001, 100)]))));
    assert!(av.answered(&Ok(()), secs(5)).is_empty());
    // The tapers arrive.
    let mut inv = (*s.inventory).clone();
    let mut tapers = thing(0x5000_0050, "Taper", ME);
    tapers.stack = 100;
    put(&mut inv, tapers);
    s.carried.insert(0x5000_0050, Carried::default());
    s.inventory = Arc::new(inv);
    assert!(av.tick(secs(6), Some(&s)).is_empty());

    // Not while the vendor window's own lists have rows.
    s.listed = (false, true);
    assert!(sends(&av.tick(secs(7), Some(&s))).is_empty());
    s.listed = (false, false);
    let out = av.tick(secs(8), Some(&s));
    assert!(out.contains(&Out::Act(Command::Sell(vec![0x5000_0001, 0x5000_0002]))));
    av.answered(&Ok(()), secs(9));
    let mut inv = (*s.inventory).clone();
    take_out(&mut inv, 0x5000_0001);
    take_out(&mut inv, 0x5000_0002);
    s.inventory = Arc::new(inv);
    assert!(av.tick(secs(10), Some(&s)).is_empty());
    assert_eq!(
        av.tick(secs(11), Some(&s)),
        [Out::Think("AutoVendor finished: Test Vendor".into())]
    );
    assert!(!av.holds(secs(11)));
}

#[test]
fn a_ware_that_never_arrives_is_not_bought_again() {
    let mut av = AutoVendor::new(live());
    let mut s = busy_vendor();
    let mut inv = (*s.inventory).clone();
    inv.items.get_mut(&0x5000_0002).expect("the ring").appraised = true;
    s.inventory = Arc::new(inv);
    av.start(VENDOR, "Test Vendor", secs(0));
    let mut buys = 0;
    let mut said = Vec::new();
    let mut t = 1;
    while av.running().is_some() && t < 200 {
        let out = av.tick(secs(t), Some(&s));
        said.extend(lines(&out).iter().map(|l| (*l).to_owned()));
        // The server says yes and nothing comes.
        if out.iter().any(|o| matches!(o, Out::Act(Command::Buy(_)))) {
            buys += 1;
            av.answered(&Ok(()), secs(t));
        }
        if out.iter().any(|o| matches!(o, Out::Act(Command::Sell(_)))) {
            av.answered(&Ok(()), secs(t));
            let mut inv = (*s.inventory).clone();
            take_out(&mut inv, 0x5000_0001);
            take_out(&mut inv, 0x5000_0002);
            s.inventory = Arc::new(inv);
        }
        t += 1;
    }
    assert_eq!(buys, 1, "{said:?}");
    assert!(said.iter().any(|l| l.contains("didn't arrive")), "{said:?}");
    assert!(av.running().is_none());
}

#[test]
fn three_refused_trades_end_the_run_and_clear_what_was_listed() {
    let mut av = AutoVendor::new(live());
    let s = seen(pack_of(vec![junk(0x5000_0001, "Bracelet")]), Vec::new());
    av.start(VENDOR, "Test Vendor", secs(0));
    let mut t = 1;
    let mut last = Vec::new();
    let mut tries = 0;
    while av.running().is_some() && t < 40 {
        let out = av.tick(secs(t), Some(&s));
        if out.iter().any(|o| matches!(o, Out::Act(Command::Sell(_)))) {
            tries += 1;
            last = av.answered(&Err("refused (0x001D)".into()), secs(t));
            assert!(last.contains(&Out::Clear { sell: true }));
        }
        t += 2;
    }
    assert_eq!(tries, MAX_FAILURES);
    assert!(lines(&last)
        .iter()
        .any(|l| l.starts_with("AutoVendor Fatal - refused")));
}

#[test]
fn disabling_stops_a_run_and_a_closed_vendor_says_so() {
    let mut av = AutoVendor::new(live());
    let s = busy_vendor();
    av.start(VENDOR, "Test Vendor", secs(0));
    av.settings.enabled = false;
    let out = av.tick(secs(1), Some(&s));
    assert_eq!(lines(&out), ["AutoVendor finished: Test Vendor"]);
    assert!(sends(&out).is_empty());

    av.settings.enabled = true;
    av.start(VENDOR, "Test Vendor", secs(2));
    assert_eq!(
        lines(&av.closed("Test Vendor")),
        [
            "Vendor closed: Test Vendor",
            "AutoVendor finished: Test Vendor"
        ]
    );
}

#[test]
fn addsell_takes_whole_stacks_and_splits_the_smallest_bigger_one() {
    assert_eq!(add_sell_plan(&[(1, 10), (2, 5)], 15), (vec![1, 2], 0, None));
    assert_eq!(
        add_sell_plan(&[(1, 100), (2, 5), (3, 20)], 12),
        (vec![2], 7, Some(3))
    );
    assert_eq!(add_sell_plan(&[(1, 3)], 10), (vec![1], 7, None));
}

#[test]
fn sellall_sends_only_what_may_be_sold_and_addsell_says_why_not() {
    let mut av = AutoVendor::new(live());
    let mut rare = thing(0x5000_0001, "Rare Bracelet", ME);
    rare.never_sell = Some(NeverSell::Rare);
    let mut s = seen(
        pack_of(vec![rare, thing(0x5000_0002, "Sword", ME)]),
        Vec::new(),
    );
    av.add_sell(1, "rare bracelet", true, secs(0), &s);
    let out = av.tick(secs(1), Some(&s));
    assert!(sends(&out).is_empty());
    assert!(lines(&out).contains(&"AutoVendor: addsell: not selling Rare Bracelet: a rare"));

    av.add_sell(1, "sword", false, secs(2), &s);
    assert_eq!(
        lines(&av.tick(secs(3), Some(&s))),
        ["Added item to sell list: Sword * 1"]
    );
    // Marked Keep since: it does not go.
    let mut inv = (*s.inventory).clone();
    inv.items.get_mut(&0x5000_0002).expect("the sword").mark = Some(Mark::Keep);
    s.inventory = Arc::new(inv);
    let out = av.sell_all(&s);
    assert!(sends(&out).is_empty());
    assert_eq!(lines(&out)[0], "AutoVendor: not selling Sword: marked Keep");
}

#[test]
fn buyall_asks_for_single_items_one_at_a_time() {
    let mut av = AutoVendor::new(live());
    let s = seen(inventory(100), vec![listing(0x7000_0002, "Kit", 100, 1)]);
    av.add_buy(3, "kit", false, s.counter.as_ref());
    assert_eq!(
        av.buy_all(&s),
        [Out::Do(Command::Buy(vec![(0x7000_0002, 1); 3]))]
    );
    assert_eq!(lines(&av.buy_all(&s)), ["AutoVendor: buy list is empty"]);
}

#[test]
fn a_vendor_that_will_not_open_is_tried_as_often_as_set() {
    let mut av = AutoVendor::new(VendorSettings {
        tries: 3,
        tries_ms: 1000,
        ..live()
    });
    av.open(VENDOR, secs(0));
    assert!(av.holds(secs(0)));
    let mut out = Vec::new();
    for ms in (0..6000).step_by(100) {
        out.extend(av.tick(Duration::from_millis(ms), None));
    }
    let uses = out
        .iter()
        .filter(|o| **o == Out::Do(Command::Use(VENDOR)))
        .count();
    assert_eq!(uses, 3);
    assert!(out.contains(&Out::LetGo));
    assert!(lines(&out).contains(&"AutoVendor failed to open vendor"));
    assert!(!av.holds(secs(6)));

    // One that opens is not tried again, and walking waits a while longer.
    av.open(VENDOR, secs(10));
    av.tick(secs(11), None);
    av.opened(VENDOR);
    assert!(av.tick(secs(14), None).is_empty());
    assert!(av.holds(secs(12)));
    assert!(!av.holds(secs(20)));
}

#[test]
fn numbers_are_grouped_by_thousands() {
    assert_eq!(grouped(0), "0");
    assert_eq!(grouped(999), "999");
    assert_eq!(grouped(1_234_567), "1,234,567");
}

fn note(id: u32, value: u32, stack: u32) -> ForSale {
    ForSale {
        name: "Trade Note (250,000)".into(),
        item_type: NOTE,
        ..sale(id, value, stack)
    }
}

/// A vendor with a Taper the character can't pay for, and no money.
fn broke_at_taper() -> (Counter, Seen) {
    let mut s = seen(
        inventory(100),
        vec![wanted(
            listing(0x7000_0001, "Prismatic Taper", 500, 5000),
            None,
        )],
    );
    s.funds = 0;
    (s.counter.clone().expect("a vendor"), s)
}

#[test]
fn a_note_is_sold_on_its_own_to_pay_for_a_ware_and_never_for_nothing() {
    let (c, s) = broke_at_taper();
    let wants = [wish(0, u64::MAX)];
    // Nothing wanted: kept, as RynthAi keeps it.
    assert_eq!(
        next_trade(&c, &s, &[], &[note(1, 250_000, 1)]),
        Trade::Done(None)
    );
    // A ware wanted: the single note goes, and on its own.
    let Trade::Sell { items, total } =
        next_trade(&c, &s, &wants, &[sale(2, 100, 1), note(1, 250_000, 1)])
    else {
        panic!("a sale");
    };
    assert_eq!(items.iter().map(|i| i.id).collect::<Vec<_>>(), [2]);
    assert_eq!(total, 100);
    let Trade::Sell { items, total } = next_trade(&c, &s, &wants, &[note(1, 250_000, 1)]) else {
        panic!("the note");
    };
    assert_eq!((items[0].id, total), (1, 250_000));
}

#[test]
fn from_a_stack_of_notes_one_is_split_off_unless_a_loose_one_is_carried() {
    let (c, s) = broke_at_taper();
    let wants = [wish(0, u64::MAX)];
    let stack = note(1, 1_250_000, 5);
    match next_trade(&c, &s, &wants, std::slice::from_ref(&stack)) {
        Trade::Split { item, count, why } => {
            assert_eq!((item.id, count), (1, 1));
            assert_eq!(why, "one Trade Note (250,000) to afford Prismatic Taper");
        }
        other => panic!("{other:?}"),
    }
    let loose = note(2, 250_000, 1);
    let Trade::Sell { items, .. } = next_trade_with(&c, &s, &wants, &[stack], &[loose]) else {
        panic!("the loose note");
    };
    assert_eq!(items[0].id, 2);
}

#[test]
fn notes_never_buy_notes_nor_pay_a_vendor_of_another_currency() {
    let (mut c, mut s) = broke_at_taper();
    c.listings[0].item_type = NOTE;
    s.counter = Some(c.clone());
    let wants = [wish(0, u64::MAX)];
    assert_eq!(
        next_trade(&c, &s, &wants, &[note(1, 250_000, 1)]),
        Trade::Done(None)
    );
    let (mut c, _) = broke_at_taper();
    c.currency = Some("Conquest Coin".into());
    assert_eq!(
        next_trade(&c, &s, &wants, &[note(1, 250_000, 1)]),
        Trade::Done(None)
    );
}

#[test]
fn a_trade_note_a_sell_rule_takes_is_on_the_sell_list_and_a_loose_kept_one_is_spare() {
    let mut sold_note = junk(0x5000_0001, "Trade Note (250,000)");
    sold_note.item_type = NOTE;
    sold_note.stack = 4;
    sold_note.never_sell = Some(NeverSell::TradeNote);
    let mut kept = judged(
        thing(0x5000_0002, "Trade Note (250,000)", ME),
        Verdict::Keep,
        "K: notes",
    );
    kept.item_type = NOTE;
    kept.never_sell = Some(NeverSell::TradeNote);
    let s = seen(pack_of(vec![sold_note, kept]), Vec::new());
    assert_eq!(sold(&s, &live()), ["Trade Note (250,000)"]);
    let spare = planner::spare_notes(&s, &live(), &BTreeSet::new(), &SplitOffs::default());
    assert_eq!(spare.len(), 1);
    assert_eq!(spare[0].id, 0x5000_0002);
    assert_eq!(spare[0].rule, "loose note, rule 'K: notes' alone keeps it");
}

/// The class of a Gold Pea, worth 10,000 each and 100 to a stack.
const PEA: u32 = 0x0777;

/// A stack of Gold Peas a Sell rule takes.
fn peas(id: u32, stack: u32) -> Thing {
    let mut t = judged(thing(id, "Gold Pea", ME), Verdict::Sell, "S: peas");
    (t.class, t.item_type, t.stack, t.max_stack, t.value) =
        (PEA, 0x800, stack, 100, stack * 10_000);
    t
}

fn pea_sale(id: u32, stack: u32) -> ForSale {
    ForSale {
        name: "Gold Pea".into(),
        class: PEA,
        max_stack: 100,
        ..sale(id, stack * 10_000, stack)
    }
}

/// A pack with four free slots: the pyreals of more than 7 peas don't fit.
fn tight(items: Vec<Thing>) -> Seen {
    let mut s = seen(pack_of(items), Vec::new());
    s.free_main = 4;
    s
}

/// The pack changed: what is new in it is carried, and the vendor takes it.
fn change(s: &mut Seen, f: impl FnOnce(&mut Inventory)) {
    let mut inv = (*s.inventory).clone();
    f(&mut inv);
    for id in inv.items.keys() {
        s.carried.entry(*id).or_insert_with(|| Carried {
            takes: true,
            place: "Main Pack".into(),
            order: id & 0xFFFF,
            ..Carried::default()
        });
    }
    s.inventory = Arc::new(inv);
}

fn acts(out: &[Out]) -> Vec<&Command> {
    out.iter()
        .filter_map(|o| match o {
            Out::Act(c) => Some(c),
            _ => None,
        })
        .collect()
}

#[test]
fn part_stacks_are_merged_down_to_one_before_a_split_and_one_that_fits_is_sold_whole() {
    let c = counter(Vec::new());
    let why = || "w".to_owned();
    let full = pea_sale(1, 100);
    // Two part stacks too big to sell whole: the smaller goes onto the bigger.
    let sales = [pea_sale(2, 20), pea_sale(3, 30), full.clone()];
    match planner::split_clean(&c, &sales, &sales[0], 5, why(), Some(7)) {
        Trade::Merge { source, target, .. } => assert_eq!((source.id, target.id), (2, 3)),
        other => panic!("{other:?}"),
    }
    // A part stack that fits is sold whole, up to the most a whole sale holds.
    let sales = [pea_sale(2, 7), pea_sale(3, 30)];
    assert!(matches!(
        planner::split_clean(&c, &sales, &sales[1], 5, why(), Some(7)),
        Trade::Sell { items, total: 70_000 } if items[0].id == 2
    ));
    assert!(matches!(
        planner::split_clean(&c, &sales, &sales[1], 5, why(), None),
        Trade::Merge { .. }
    ));
    // One part stack left: the split is made from it, so the new stack has no part to join.
    let sales = [pea_sale(3, 30), full.clone()];
    assert!(matches!(
        planner::split_clean(&c, &sales, &sales[1], 5, why(), None),
        Trade::Split { item, count: 5, .. } if item.id == 3
    ));
    // Only full stacks: the split is made as asked.
    let sales = [full.clone()];
    assert!(matches!(
        planner::split_clean(&c, &sales, &full, 5, why(), None),
        Trade::Split { item, .. } if item.id == 1
    ));
    // Another item by the same name is not merged with it.
    let mut other = pea_sale(4, 20);
    other.class = PEA + 1;
    let sales = [other, pea_sale(3, 30)];
    assert!(matches!(
        planner::split_clean(&c, &sales, &sales[1], 5, why(), None),
        Trade::Split { item, .. } if item.id == 3
    ));
    // An item whose most to a stack is unknown is split plainly.
    let plain = sale(5, 100_000, 100);
    assert!(matches!(
        planner::split_clean(&c, std::slice::from_ref(&plain), &plain, 5, why(), None),
        Trade::Split { item, .. } if item.id == 5
    ));

    // The planner asks for the merge when the pyreals of neither part fit.
    let s = tight(Vec::new());
    let sales = [pea_sale(2, 20), pea_sale(3, 30)];
    assert!(matches!(
        next_trade(&c, &s, &[], &sales),
        Trade::Merge { source, target, why }
            if (source.id, target.id) == (2, 3)
                && why == "one partial Gold Pea stack, so the split makes a new stack"
    ));
}

#[test]
fn a_split_is_found_as_a_new_stack_or_on_a_stack_it_joined() {
    use planner::{resolve_split, SplitOutcome};
    let siblings = BTreeMap::from([(1, 30), (2, 10)]);
    let none = BTreeSet::new();
    // The stack it made, holding the amount.
    assert_eq!(
        resolve_split(
            5,
            30,
            25,
            &siblings,
            &BTreeSet::from([9]),
            &[(1, 25, true), (9, 5, false)],
            false
        ),
        SplitOutcome::NewStack { id: 9, count: 5 }
    );
    // A new stack of another count is the split's once the source shrank by the amount.
    let created = BTreeSet::from([9]);
    assert_eq!(
        resolve_split(
            5,
            30,
            30,
            &siblings,
            &created,
            &[(1, 30, true), (9, 1, false)],
            false
        ),
        SplitOutcome::Pending
    );
    assert_eq!(
        resolve_split(
            5,
            30,
            25,
            &siblings,
            &created,
            &[(1, 25, true), (9, 1, false)],
            false
        ),
        SplitOutcome::NewStack { id: 9, count: 1 }
    );
    assert_eq!(
        resolve_split(
            5,
            30,
            30,
            &siblings,
            &created,
            &[(1, 30, true), (9, 1, false)],
            true
        ),
        SplitOutcome::NewStack { id: 9, count: 1 }
    );
    // Nothing new: the units went onto a stack that was there.
    assert_eq!(
        resolve_split(
            5,
            30,
            25,
            &siblings,
            &none,
            &[(1, 25, true), (2, 15, true)],
            false
        ),
        SplitOutcome::JoinedStack { id: 2, count: 15 }
    );
    // Nothing moved, and the wait is over.
    let still = [(1, 30, true), (2, 10, true)];
    assert_eq!(
        resolve_split(5, 30, 30, &siblings, &none, &still, false),
        SplitOutcome::Pending
    );
    assert_eq!(
        resolve_split(5, 30, 30, &siblings, &none, &still, true),
        SplitOutcome::Failed
    );
}

#[test]
fn a_stack_a_split_made_waits_for_its_appraisal_and_is_sold_whatever_a_rule_says_of_it() {
    let mut av = AutoVendor::new(live());
    let mut s = tight(vec![peas(0x5000_0001, 30)]);
    av.start(VENDOR, "Test Vendor", secs(0));
    av.tick(secs(1), Some(&s));
    let out = av.tick(secs(2), Some(&s));
    assert_eq!(
        acts(&out),
        [&Command::Split {
            item: 0x5000_0001,
            count: 5
        }]
    );
    // The split comes. A rule reads the five peas as ones to keep.
    change(&mut s, |inv| {
        let a = inv.items.get_mut(&0x5000_0001).expect("the peas");
        (a.stack, a.value) = (25, 250_000);
        let mut five = judged(peas(0x5000_0002, 5), Verdict::Keep, "K: a few peas");
        five.appraised = false;
        put(inv, five);
    });
    // It is appraised, and no other split goes while it is.
    let out = av.tick(secs(3), Some(&s));
    assert_eq!(out, [Out::Do(Command::Appraise(0x5000_0002))]);
    assert!(acts(&av.tick(secs(4), Some(&s))).is_empty());
    change(&mut s, |inv| {
        inv.items.get_mut(&0x5000_0002).expect("the five").appraised = true;
    });
    let out = av.tick(secs(5), Some(&s));
    assert_eq!(acts(&out), [&Command::Sell(vec![0x5000_0002])]);
    let c = s.counter.as_ref().expect("a vendor");
    let sales = planner::for_sale(c, &s, &live(), &BTreeSet::new(), &av.offs);
    assert_eq!(sales[0].rule, "S: peas (split off to sell)");
    // Once it is gone it is forgotten.
    change(&mut s, |inv| {
        take_out(inv, 0x5000_0002);
    });
    av.tick(secs(6), Some(&s));
    assert!(av.offs.made.is_empty());
}

#[test]
fn a_split_is_waited_for_over_the_end_of_a_run_and_its_stack_appraised_in_the_next() {
    let mut av = AutoVendor::new(live());
    let mut s = tight(vec![peas(0x5000_0001, 30)]);
    av.start(VENDOR, "Test Vendor", secs(0));
    av.tick(secs(1), Some(&s));
    assert_eq!(acts(&av.tick(secs(2), Some(&s))).len(), 1);
    av.stop();
    assert!(av.looking() && !av.holds(secs(2)));
    // A run started again does not split while the first split has not come.
    av.start(VENDOR, "Test Vendor", secs(3));
    for t in 4..8 {
        assert!(acts(&av.tick(secs(t), Some(&s))).is_empty());
    }
    av.stop();
    // It comes with no run, and its stack is appraised all the same.
    change(&mut s, |inv| {
        let a = inv.items.get_mut(&0x5000_0001).expect("the peas");
        (a.stack, a.value) = (25, 250_000);
        let mut five = judged(peas(0x5000_0002, 5), Verdict::Keep, "K: a few peas");
        five.appraised = false;
        put(inv, five);
    });
    assert_eq!(
        av.tick(secs(9), Some(&s)),
        [Out::Do(Command::Appraise(0x5000_0002))]
    );
    assert!(!av.looking());
    // The next run appraises it first whatever rule reads it, since it is to be sold.
    av.start(VENDOR, "Test Vendor", secs(10));
    let out = av.tick(secs(11), Some(&s));
    assert_eq!(lines(&out), ["AutoVendor: identifying 1 item(s)..."]);
}

#[test]
fn a_split_that_never_shows_up_three_times_ends_the_run() {
    let mut av = AutoVendor::new(VendorSettings {
        think: true,
        ..live()
    });
    let s = tight(vec![peas(0x5000_0001, 30)]);
    av.start(VENDOR, "Test Vendor", secs(0));
    let mut out = Vec::new();
    let mut t = 1;
    while av.running().is_some() && t < 100 {
        out.extend(av.tick(secs(t), Some(&s)));
        t += 1;
    }
    let splits = out
        .iter()
        .filter(|o| matches!(o, Out::Act(Command::Split { .. })))
        .count();
    assert_eq!(splits, 3);
    assert!(out.contains(&Out::Think(
        "AutoVendor Fatal - splitting 5 off Gold Pea changed nothing, as the server didn't split it (still x30), 3 consecutive times".into()
    )));
}

#[test]
fn a_merge_waits_for_a_count_to_move_and_one_that_never_moves_three_times_ends_the_run() {
    let mut av = AutoVendor::new(live());
    let mut s = tight(vec![peas(0x5000_0001, 30), peas(0x5000_0002, 20)]);
    av.start(VENDOR, "Test Vendor", secs(0));
    av.tick(secs(1), Some(&s));
    let out = av.tick(secs(2), Some(&s));
    assert_eq!(
        acts(&out),
        [&Command::JoinSome {
            item: 0x5000_0002,
            target: 0x5000_0001,
            count: 20
        }]
    );
    assert!(lines(&out)[0].starts_with("AutoVendor: merging Gold Pea stacks"));
    // It lands: one part stack is left, and the split is made from it.
    change(&mut s, |inv| {
        take_out(inv, 0x5000_0002);
        let a = inv.items.get_mut(&0x5000_0001).expect("the peas");
        (a.stack, a.value) = (50, 500_000);
    });
    av.tick(secs(3), Some(&s));
    assert_eq!(
        acts(&av.tick(secs(4), Some(&s))),
        [&Command::Split {
            item: 0x5000_0001,
            count: 5
        }]
    );

    let mut av = AutoVendor::new(live());
    let s = tight(vec![peas(0x5000_0001, 30), peas(0x5000_0002, 20)]);
    av.start(VENDOR, "Test Vendor", secs(0));
    let mut out = Vec::new();
    let mut t = 1;
    while av.running().is_some() && t < 100 {
        out.extend(av.tick(secs(t), Some(&s)));
        t += 1;
    }
    let merges = out
        .iter()
        .filter(|o| matches!(o, Out::Act(Command::JoinSome { .. })))
        .count();
    assert_eq!(merges, 3);
    assert!(lines(&out).contains(
        &"AutoVendor Fatal - merging Gold Pea stacks moved nothing, 3 consecutive times"
    ));
}

#[test]
fn eight_splits_and_merges_with_no_sale_between_end_the_run() {
    let mut av = AutoVendor::new(live());
    let mut s = tight(vec![peas(0x5000_0001, 30), peas(0x5000_0002, 20)]);
    av.start(VENDOR, "Test Vendor", secs(0));
    let mut out = Vec::new();
    let mut t = 1;
    while av.running().is_some() && t < 100 {
        let now = av.tick(secs(t), Some(&s));
        // Each merge moves one pea, and both stacks stay too big to sell whole.
        if let Some(Command::JoinSome { item, target, .. }) = acts(&now).first().copied() {
            let (item, target) = (*item, *target);
            change(&mut s, |inv| {
                for (id, by) in [(item, -1), (target, 1)] {
                    let p = inv.items.get_mut(&id).expect("a stack");
                    p.stack = p.stack.saturating_add_signed(by);
                    p.value = p.stack * 10_000;
                }
            });
        }
        out.extend(now);
        t += 1;
    }
    let merges = out
        .iter()
        .filter(|o| matches!(o, Out::Act(Command::JoinSome { .. })))
        .count();
    assert_eq!(merges, 8);
    assert!(
        lines(&out).contains(&"AutoVendor Fatal - 8 splits and merges of Gold Pea without a sale")
    );
}

#[test]
fn a_stack_is_valued_at_the_unit_most_of_its_kind_carry_or_at_a_fresh_split_reading() {
    use planner::{fresh_split_reading, most_carried_unit};
    assert_eq!(
        most_carried_unit(&BTreeMap::from([(10, 90), (100, 10)])),
        10
    );
    assert_eq!(
        most_carried_unit(&BTreeMap::from([(10, 50), (100, 50)])),
        100
    );
    assert!(fresh_split_reading(10, 10));
    assert!(!fresh_split_reading(10, 5) && !fresh_split_reading(0, 0));

    // Ten peas keep the value of a hundred after a split.
    let mut stale = peas(0x5000_0002, 10);
    stale.value = 1_000_000;
    let s = seen(pack_of(vec![peas(0x5000_0001, 90), stale]), Vec::new());
    let c = s.counter.as_ref().expect("a vendor");
    let value = |offs: &SplitOffs, id: u32| {
        planner::for_sale(c, &s, &live(), &BTreeSet::new(), offs)
            .into_iter()
            .find(|f| f.id == id)
            .map(|f| f.value)
    };
    let mut offs = SplitOffs::default();
    offs.read(&s.inventory);
    assert_eq!(value(&offs, 0x5000_0002), Some(100_000));
    // A stack a split has just made reads fresh, and its unit wins.
    offs.made.insert(0x5000_0002, ("S: peas".into(), 10));
    offs.read(&s.inventory);
    assert_eq!(value(&offs, 0x5000_0001), Some(9_000_000));
}

#[test]
fn a_run_ends_saying_why_a_ware_a_keep_count_wants_was_not_bought() {
    let (c, mut s) = broke_at_taper();
    let wants = [Wish {
        listing: 0,
        amount: 5,
        rule: "B: tapers".into(),
    }];
    assert_eq!(
        next_trade(&c, &s, &wants, &[]),
        Trade::Done(Some(
            "can't buy 5x Prismatic Taper (rule 'B: tapers'). It costs 500 pyreals each and you \
             have 0. Nothing the profile sells is here to pay for it."
                .into()
        ))
    );
    let loose = ForSale {
        rule: "loose note".into(),
        ..note(2, 250_000, 1)
    };
    assert!(matches!(
        next_trade_with(&c, &s, &wants, &[], &[loose]),
        Trade::Done(Some(why)) if why.ends_with("No Sell rule matches a note stack here, so the loose Trade Note (250,000) (loose note) stays.")
    ));
    s.free_main = 1;
    assert_eq!(
        next_trade(&c, &s, &wants, &[]),
        Trade::Done(Some(
            "can't buy 5x Prismatic Taper (rule 'B: tapers') with only 1 free main-pack slot(s), \
             as one always stays free."
                .into()
        ))
    );
    // A Keep rule that ran out of money is how it ends: nothing is said.
    assert_eq!(
        next_trade(&c, &s, &[wish(0, u64::MAX)], &[]),
        Trade::Done(None)
    );

    // A run says it as it ends.
    let mut av = AutoVendor::new(live());
    let mut s = seen(
        inventory(100),
        vec![wanted(
            listing(0x7000_0001, "Prismatic Taper", 500, 5000),
            Some(5),
        )],
    );
    s.funds = 0;
    av.start(VENDOR, "Test Vendor", secs(0));
    av.tick(secs(1), Some(&s));
    let said = lines(&av.tick(secs(2), Some(&s))).join("\n");
    assert!(
        said.contains("AutoVendor: can't buy 5x Prismatic Taper (rule 'B: Prismatic Taper')."),
        "{said}"
    );
    assert!(said.contains("AutoVendor finished: Test Vendor"));
}

#[test]
fn a_run_with_a_ware_still_wanted_waits_for_a_loose_note_to_be_appraised() {
    let mut av = AutoVendor::new(live());
    let mut n = junk(0x5000_0001, "Trade Note (250,000)");
    (n.item_type, n.value, n.appraised) = (NOTE, 250_000, false);
    n.never_sell = Some(NeverSell::TradeNote);
    let mut s = seen(
        pack_of(vec![n]),
        vec![wanted(
            listing(0x7000_0001, "Prismatic Taper", 500, 5000),
            None,
        )],
    );
    s.funds = 0;
    // Not a type this vendor buys, so the run's first round of appraisals leaves it.
    s.counter.as_mut().expect("a vendor").types = 0x1000;
    av.start(VENDOR, "Test Vendor", secs(0));
    av.tick(secs(1), Some(&s));
    let mut out = Vec::new();
    for ms in (2000..7000).step_by(250) {
        out.extend(av.tick(Duration::from_millis(ms), Some(&s)));
    }
    let asked = out
        .iter()
        .filter(|o| **o == Out::Do(Command::Appraise(0x5000_0001)))
        .count();
    assert_eq!(asked, 3, "{out:?}");
    // Three asked and none answered: the run ends.
    assert!(av.running().is_none());
}

#[test]
fn a_vendor_that_pays_nothing_is_sold_nothing_with_the_default_profile() {
    assert_eq!(vendor_pays(0.0, true, 250_000), 0);
    assert_eq!(player_pays(0.0, false, 100), 0);
    let mut s = seen(pack_of(vec![junk(0x5000_0001, "Bracelet")]), Vec::new());
    s.counter.as_mut().expect("a vendor").buy_rate = 0.0;
    assert!(sold(&s, &live()).is_empty());
    assert_eq!(
        planner::held_back(&s, &live()),
        [(
            "everything".to_owned(),
            "Test Vendor pays nothing (buy rate 0) and the profile is default.utl".to_owned()
        )]
    );
    let mut av = AutoVendor::new(live());
    av.start(VENDOR, "Test Vendor", secs(0));
    let out = av.tick(secs(1), Some(&s));
    assert!(lines(&out)[0].starts_with(
        "AutoVendor: Test Vendor pays nothing for items (buy rate 0), so nothing is sold to it"
    ));
    assert!(acts(&av.tick(secs(2), Some(&s))).is_empty());
    // Its own profile sells to it as written.
    s.own_profile = true;
    assert_eq!(sold(&s, &live()), ["Bracelet"]);
}

#[test]
fn a_sale_refused_for_one_item_it_names_leaves_that_item_out() {
    let mut av = AutoVendor::new(live());
    let s = seen(
        pack_of(vec![
            junk(0x5000_0001, "Bracelet"),
            junk(0x5000_0002, "Necklace"),
        ]),
        Vec::new(),
    );
    av.start(VENDOR, "Test Vendor", secs(0));
    av.tick(secs(1), Some(&s));
    assert_eq!(
        acts(&av.tick(secs(2), Some(&s))),
        [&Command::Sell(vec![0x5000_0001, 0x5000_0002])]
    );
    av.answered(&Err("0x50000001 is not in your packs".into()), secs(2));
    // It is not counted as a failure: two refusals more leave the run going.
    let mut t = 4;
    for _ in 1..MAX_FAILURES {
        assert_eq!(
            acts(&av.tick(secs(t), Some(&s))),
            [&Command::Sell(vec![0x5000_0002])]
        );
        av.answered(&Err("refused (0x001D)".into()), secs(t));
        assert!(av.running().is_some());
        t += 2;
    }
}
