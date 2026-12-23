//! Looting over random packs, corpses and refusals: what is salvaged or drained is only what was
//! looted for it and nothing protects, Keep # is never passed, and nothing is asked for ever.

use std::collections::{BTreeMap, BTreeSet};

use super::*;

/// A tiny splitmix64: the same runs every time.
struct Dice(u64);

impl Dice {
    fn to(&mut self, n: u32) -> u32 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        u32::try_from((z ^ (z >> 31)) % u64::from(n)).unwrap_or(0)
    }
    fn one_in(&mut self, n: u32) -> bool {
        self.to(n) == 0
    }
}

const TAPERS: &str = "Tapers";

/// An item of a random kind, with something that protects it now and then.
fn any(d: &mut Dice, id: u32, to: u32, cap: u32) -> Thing {
    let mut t = match d.to(7) {
        0 | 1 => salvage(id, "Gold Ring", to),
        2 => keep(id, "Sword", to),
        3 => judged(
            thing(id, "Prismatic Taper", to),
            Verdict::KeepUpTo(cap),
            TAPERS,
        ),
        4 => judged(thing(id, "Trinket", to), Verdict::Sell, "Sell it"),
        5 => {
            let mut t = thing(id, "Glowing Ring", to);
            (t.extra.magic, t.extra.mana) = (true, 3000);
            t
        }
        _ => {
            let mut t = bag(id, GOLD, 5.0, 1 + d.to(99));
            t.container = to;
            t
        }
    };
    match d.to(24) {
        0 | 1 => t.mark = Some(Mark::Keep),
        2 => t.mark = Some(Mark::Junk),
        3 => t.extra.retained = true,
        4 => t.extra.listed = true,
        5 => t.attuned = true,
        6 => (t.never_sell, t.extra.rare) = (Some(NeverSell::Rare), true),
        7 => t.never_sell = Some(NeverSell::Imbued),
        _ => {}
    }
    t
}

/// The id of the `n`th item of the corpse `c`.
const fn item_of(c: u32, n: u32) -> u32 {
    c + 0x100 * (n + 1)
}

/// How many tapers that only the Keep # rule wants are carried.
fn tapers(inv: &Inventory) -> u32 {
    inv.carried()
        .filter(|t| t.name == "Prismatic Taper" && t.mark.is_none() && !t.extra.rare)
        .map(|t| t.stack)
        .sum()
}

#[test]
fn random_looting_salvages_and_drains_only_what_was_looted_for_it() {
    let (mut salvages, mut drains) = (0, 0);
    for seed in 0..150u64 {
        let mut d = Dice(seed);
        let cap = d.to(4);
        let mut inv = tooled();
        put(&mut inv, thing(0x5000_0002, "Mana Stone", ME));
        let mut hidden = BTreeMap::new();
        for n in 0..d.to(14) {
            let mut t = any(&mut d, 0x5000_0100 + n, ME, cap);
            t.worn = d.one_in(8);
            // Not judged yet, as after a change of profile.
            if d.one_in(3) {
                hidden.insert(t.id, t.judged.take());
            }
            put(&mut inv, t);
        }
        let had: BTreeSet<u32> = inv.items.keys().copied().collect();
        for c in [CORPSE, SECOND] {
            let items = (0..d.to(9))
                .map(|n| any(&mut d, item_of(c, n), c, cap))
                .collect();
            add_corpse(&mut inv, my_kill(c, "Corpse of Drudge", 3.0), items);
        }
        let rares: BTreeSet<u32> = inv
            .items
            .values()
            .filter(|t| t.extra.rare)
            .map(|t| t.container)
            .collect();
        let from: BTreeMap<u32, u32> = inv.items.values().map(|t| (t.id, t.container)).collect();
        let mut e = errands(inv);
        for c in [CORPSE, SECOND] {
            for n in 0..9 {
                match d.to(14) {
                    0 => e.refuse.push((item_of(c, n), "refused".into())),
                    1 => e.silent.push(item_of(c, n)),
                    _ => {}
                }
            }
        }
        let judged_at = d.to(60);
        let most = cap.max(tapers(&e.inv));
        let mut sent = 0;
        for tick in 0..500 {
            if tick == judged_at {
                for (id, j) in std::mem::take(&mut hidden) {
                    if let Some(t) = e.inv.items.get_mut(&id) {
                        t.judged = j;
                    }
                }
            }
            if d.one_in(40) {
                let at = d.to(u32::try_from(e.inv.items.len()).unwrap_or(1).max(1)) as usize;
                if let Some(t) = e.inv.items.values_mut().nth(at) {
                    if t.name != "Prismatic Taper" {
                        t.mark = Some(Mark::Keep);
                    }
                }
            }
            let before = e.inv.clone();
            e.run(1);
            let all = e.commands();
            for c in &all[sent..] {
                match c {
                    Command::Salvage(ids) | Command::SalvageInPanel(ids) => {
                        salvages += 1;
                        for id in ids {
                            let t = &before.items[id];
                            assert!(
                                t.mark != Some(Mark::Keep)
                                    && !t.worn
                                    && (t.bag.is_some()
                                        || !had.contains(id)
                                            && !t.extra.retained
                                            && !t.extra.listed
                                            && t.verdict() == Some(Verdict::Salvage)),
                                "seed {seed} salvaged {t:?}"
                            );
                        }
                    }
                    Command::UseOn { target, .. } => {
                        drains += 1;
                        let t = &before.items[target];
                        assert!(
                            !had.contains(target)
                                && t.mark != Some(Mark::Keep)
                                && !t.attuned
                                && !t.extra.retained
                                && !t.extra.listed
                                && t.never_sell.is_none()
                                && t.verdict() == Some(Verdict::Leave),
                            "seed {seed} drained {t:?}"
                        );
                    }
                    Command::Sell(_) | Command::Buy(_) | Command::Split { .. } => {
                        panic!("seed {seed}: {c:?}")
                    }
                    _ => {}
                }
            }
            sent = all.len();
            assert!(
                tapers(&e.inv) <= most,
                "seed {seed}, tick {tick}: {} of at most {most}",
                tapers(&e.inv)
            );
        }
        assert!(sent < 250, "seed {seed} sent {sent}: {:?}", e.commands());
        for (id, n) in taken(&e).iter().fold(BTreeMap::new(), |mut m, id| {
            *m.entry(*id).or_insert(0) += 1;
            m
        }) {
            // A corpse that still holds a rare is opened again.
            let rare = rares.contains(&from[&id]);
            assert!(rare || n <= 3, "seed {seed} tried {id:X} {n} times");
        }
    }
    assert!(salvages > 50 && drains > 20, "{salvages} and {drains}");
}

/// Opens refused, too busy or unanswered, the player's casts, corpses shut by the server: once it
/// all settles, each corpse is looted or was left with a word, and none keeps the rest waiting.
#[test]
fn no_trouble_while_looting_stops_the_looting_for_good() {
    for seed in 0..40u64 {
        let mut d = Dice(seed);
        let corpses: Vec<u32> = (0..6).map(|n| CORPSE + n).collect();
        let mut inv = inventory(90);
        for &c in &corpses {
            let items = (0..1 + d.to(3))
                .map(|n| keep(item_of(c, n), "Sword", c))
                .collect();
            #[allow(clippy::cast_precision_loss)]
            let metres = 1.0 + d.to(5) as f32;
            add_corpse(&mut inv, my_kill(c, "Corpse of Drudge", metres), items);
        }
        let mut e = errands(inv);
        for _ in 0..d.to(400) {
            if d.one_in(8) {
                e.refuse.clear();
                e.silent.clear();
                e.kept_shut.clear();
                for &c in &corpses {
                    match d.to(8) {
                        0 => e.refuse.push((c, "You're too busy!".into())),
                        1 => e.silent.push(c),
                        2 => e.kept_shut.push((c, "You're too busy!".into())),
                        3 => e.refuse.push((c, "refused".into())),
                        _ => {}
                    }
                }
                let casts = d.one_in(5);
                e.world.obs.character = Some(std::sync::Arc::new(character(|c| {
                    c.cast_lately = casts;
                })));
            }
            if d.one_in(50) {
                e.inv.open = None;
                e.inv.containers.iter_mut().for_each(|c| c.open = false);
            }
            e.run(1);
        }
        e.refuse.clear();
        e.silent.clear();
        e.kept_shut.clear();
        e.world.obs.character = None;
        e.run(2000);
        let said = notes(&e);
        let left = said.iter().filter(|n| n.contains("was left because"));
        let full = corpses.iter().filter(|c| {
            e.inv
                .items
                .values()
                .any(|t| t.container == **c && t.verdict() == Some(Verdict::Keep))
        });
        assert!(
            full.count() <= left.count(),
            "seed {seed}: {said:?} {:?}",
            e.commands()
        );
    }
}

/// A server that falls silent, trades, a tool that comes and goes: once it settles, what was
/// looted for salvage is salvaged, or stays with a word.
#[test]
fn no_trouble_while_salvaging_leaves_loot_behind_without_a_word() {
    for seed in 0..40u64 {
        let mut d = Dice(seed);
        let mut inv = tooled();
        for c in [CORPSE, SECOND, THIRD] {
            let items = (0..1 + d.to(5))
                .map(|n| salvage(item_of(c, n), "Gold Ring", c))
                .collect();
            add_corpse(&mut inv, my_kill(c, "Corpse of Drudge", 2.0), items);
        }
        let mut e = errands(inv);
        for _ in 0..d.to(500) {
            if d.one_in(10) {
                e.serving = !d.one_in(4);
                let tool = !d.one_in(5);
                e.inv.salvage_tool = tool.then_some(UST);
                e.inv.trading = d.one_in(5);
                let trading = e.inv.trading;
                let ids: Vec<u32> = e.inv.carried().map(|t| t.id).collect();
                e.inv.held = ids.into_iter().filter(|_| trading && d.one_in(2)).collect();
            }
            e.run(1);
        }
        e.serving = true;
        e.inv.salvage_tool = Some(UST);
        e.inv.trading = false;
        e.inv.held.clear();
        e.run(6000);
        let said = notes(&e);
        let kept = said
            .iter()
            .filter(|n| n.contains("could not be salvaged"))
            .count();
        let left = e.inv.carried().filter(|t| t.name == "Gold Ring").count();
        assert!(
            left <= kept,
            "seed {seed}: {left} left, {said:?} {:?}",
            e.commands()
        );
    }
}

/// Auto Cram and Auto Stack over random stacks, marks, trades and refusals: nothing is lost, a
/// held item never moves, marks never mix, and once it settles the stacks and packs are tidy.
#[test]
fn random_tidying_loses_nothing_and_ends_tidy() {
    let mut moves = 0;
    for seed in 0..40u64 {
        let mut d = Dice(seed);
        let mut inv = inventory(60);
        for n in 1..=d.to(4) {
            inv.packs.push(Pack {
                id: ME + n,
                slots: 4 + d.to(21),
                used: 0,
            });
        }
        for n in 0..5 + d.to(30) {
            let kind = d.to(4);
            let name = ["Prismatic Taper", "Lead Pea", "Pyreal", "Sword"][kind as usize];
            let mut t = thing(0x5000_0100 + n, name, ME);
            t.class = 500 + kind;
            if kind < 3 {
                let most = if kind == 2 { 25_000 } else { 100 };
                t.max_stack = if d.one_in(4) { 0 } else { most };
                t.stack = 1 + d.to(most);
            }
            t.mark = [None, None, None, Some(Mark::Keep), Some(Mark::Junk)][d.to(5) as usize];
            put(&mut inv, t);
        }
        let total = |inv: &Inventory| {
            inv.carried().fold(BTreeMap::new(), |mut m, t| {
                *m.entry((t.class, t.mark)).or_insert(0) += t.stack.max(1);
                m
            })
        };
        let had = total(&inv);
        let mut e = with(
            RynthSettings {
                auto_cram: true,
                ..RynthSettings::default()
            },
            inv,
        );
        let mut sent = 0;
        let settles = 200 + d.to(400);
        for tick in 0..settles + 3500 {
            if tick < settles && d.one_in(15) {
                let ids: Vec<u32> = e.inv.carried().map(|t| t.id).collect();
                e.silent = ids.iter().filter(|_| d.one_in(6)).copied().collect();
                e.inv.held = ids.into_iter().filter(|_| d.one_in(6)).collect();
                e.inv.trading = d.one_in(4);
            }
            if tick == settles {
                e.silent.clear();
                e.inv.held.clear();
                e.inv.trading = false;
            }
            let before = e.inv.clone();
            e.run(1);
            let all = e.commands();
            for c in &all[sent..] {
                moves += 1;
                match c {
                    Command::Take { item, container } => {
                        assert!(!before.held.contains(item), "seed {seed}: {c:?}");
                        assert!(*container != ME, "seed {seed}: {c:?}");
                    }
                    Command::JoinSome {
                        item,
                        target,
                        count,
                    } => {
                        let (s, t) = (&before.items[item], &before.items[target]);
                        assert!(
                            !before.held.contains(item)
                                && !before.held.contains(target)
                                && s.mark == t.mark
                                && s.class == t.class
                                && *count > 0
                                && *count <= s.stack
                                && t.stack + count <= super::super::packs::most(t),
                            "seed {seed}: {c:?} {s:?} {t:?}"
                        );
                    }
                    _ => panic!("seed {seed}: {c:?}"),
                }
            }
            sent = all.len();
            assert_eq!(total(&e.inv), had, "seed {seed}, tick {tick}");
        }
        let mut parts = BTreeMap::new();
        for t in e.inv.carried() {
            if t.stack < super::super::packs::most(t) {
                *parts.entry((t.class, t.mark)).or_insert(0) += 1;
            }
        }
        assert!(parts.values().all(|n| *n < 2), "seed {seed}: {parts:?}");
        let loose = e.inv.carried().any(|t| t.container == ME);
        let room = e.inv.packs.iter().skip(1).any(|p| p.free() >= 2);
        assert!(!loose || !room, "seed {seed}: {:?}", e.inv.packs);
    }
    assert!(moves > 300, "{moves}");
}

/// Corpses and items that go, a full pack, too much weight, a trade, a shop, pauses, Auto-Loot
/// off and on: whatever came before, a corpse that lies there afterward is looted.
#[test]
fn whatever_came_before_a_new_corpse_is_looted() {
    const NEW: u32 = CORPSE + 0x50;
    for seed in 0..120u64 {
        let mut d = Dice(seed);
        let mut e = errands(tooled());
        let (packs, capacity) = (e.inv.packs.clone(), e.inv.capacity);
        let mut next = CORPSE;
        for _ in 0..50 + d.to(600) {
            if d.one_in(12) {
                match d.to(18) {
                    0..=3 if next < NEW => {
                        let items = (0..1 + d.to(4))
                            .map(|n| any(&mut d, item_of(next, n), next, 2))
                            .collect();
                        #[allow(clippy::cast_precision_loss)]
                        let metres = d.to(12) as f32;
                        let c = my_kill(next, "Corpse of Drudge", metres);
                        add_corpse(&mut e.inv, c, items);
                        next += 1;
                    }
                    4 => {
                        // The nearest corpse decays with all it holds.
                        if let Some(c) = e.inv.containers.first().map(|c| c.id) {
                            e.inv.containers.remove(0);
                            e.inv.items.retain(|_, t| t.container != c);
                            e.inv.open = e.inv.open.filter(|o| *o != c);
                        }
                    }
                    5 => {
                        // Someone else takes an item.
                        let lying = e.inv.items.values().find(|t| t.container >= CORPSE);
                        if let Some(id) = lying.map(|t| t.id) {
                            crate::sample_loot::take_out(&mut e.inv, id);
                        }
                    }
                    6 => e.serving = !e.serving,
                    7 => e.inv.trading = !e.inv.trading,
                    8 => e.walks_cut = 1 + d.to(3),
                    9 => e.walks_fail = !e.walks_fail,
                    10 => e.inv.capacity = 1,
                    11 => e.inv.packs[0].used = e.inv.packs[0].slots,
                    12 => e.engine.pause_because(&mut e.world, "You paused it."),
                    13 => e.engine.resume(),
                    14 => {
                        e.switch(BotFeature::Loot, false).expect("allowed");
                        e.switch(BotFeature::Loot, true).expect("allowed");
                    }
                    15 | 16 => {
                        let busy = "You're too busy!".to_owned();
                        e.refuse = (CORPSE..next).map(|c| (c, busy.clone())).collect();
                        e.refuse.retain(|_| d.one_in(2));
                    }
                    _ => {
                        e.inv.open = None;
                        e.inv.containers.iter_mut().for_each(|c| c.open = false);
                    }
                }
            }
            e.run(1);
        }
        e.refuse.clear();
        (e.serving, e.inv.trading, e.walks_fail, e.walks_cut) = (true, false, false, 0);
        (e.inv.packs, e.inv.capacity) = (packs, capacity);
        e.engine.resume();
        let id = item_of(NEW, 0);
        add_corpse(
            &mut e.inv,
            my_kill(NEW, "Corpse of Drudge", 3.0),
            vec![keep(id, "Sword", NEW)],
        );
        for _ in 0..3000 {
            if e.inv.items[&id].container != ME {
                e.run(1);
            }
        }
        assert!(
            e.inv.items[&id].container == ME,
            "seed {seed}: {:?} {:?} {:?}",
            notes(&e),
            e.commands(),
            e.inv.containers
        );
    }
}
