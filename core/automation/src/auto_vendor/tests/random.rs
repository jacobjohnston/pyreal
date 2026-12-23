//! Runs over random packs, wares and answers: what is sold, split and merged is only what the
//! profile sells and nothing protects, the money and the units add up, and every run ends.

use super::*;

/// A tiny splitmix64: the same runs every time.
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn to(&mut self, n: u32) -> u32 {
        u32::try_from(self.next() % u64::from(n)).unwrap_or(0)
    }
    fn one_in(&mut self, n: u32) -> bool {
        self.to(n) == 0
    }
}

/// How the profile reads one kind of item: a stack at least `from` in size sells.
#[derive(Clone, Copy)]
struct Kind {
    from: u32,
    /// What a Sell rule that is not to be trusted looks like: 1 uncertain, 2 kept by a rule.
    doubt: u32,
    max: u32,
    unit: u32,
    note: bool,
}

struct World {
    dice: Dice,
    kinds: Vec<Kind>,
    seen: Seen,
    next_id: u32,
    slots: u32,
    /// Stacks split off one that was sold by a rule: sold whatever a rule says of them.
    split: BTreeSet<u32>,
    /// Units of each kind gone to the vendor and come from it.
    sold: Vec<u64>,
    bought: Vec<u64>,
}

const CLASS: u32 = 700;

impl World {
    fn new(seed: u64) -> Self {
        let mut dice = Dice(seed);
        let kinds: Vec<Kind> = (0..6)
            .map(|k| {
                let note = k == 5;
                Kind {
                    from: [1, 1, 1, 20, 1000][dice.to(5) as usize],
                    doubt: [0, 0, 0, 0, 1, 2][dice.to(6) as usize],
                    max: if note {
                        100
                    } else {
                        [1, 100, 1000][dice.to(3) as usize]
                    },
                    unit: if note {
                        [100, 50_000, 250_000][dice.to(3) as usize]
                    } else {
                        [0, 1, 50, 3000, 200_000][dice.to(5) as usize]
                    },
                    note,
                }
            })
            .collect();
        let mut listings: Vec<Listing> = Vec::new();
        for (k, kind) in kinds.iter().enumerate() {
            if dice.one_in(2) {
                let k32 = u32::try_from(k).unwrap_or(0);
                let mut l = listing(900 + k32, &format!("Kind {k}"), kind.unit.max(1), kind.max);
                l.item_type = if kind.note { NOTE } else { 0x1000 };
                l.amount = dice.one_in(4).then(|| dice.to(20));
                if dice.one_in(2) {
                    let keep = (!dice.one_in(4)).then(|| dice.to(300));
                    l = wanted(l, keep);
                }
                listings.push(l);
            }
        }
        let mut s = seen(inventory(0), listings);
        s.funds = u64::from(dice.to(200_000));
        if let Some(c) = s.counter.as_mut() {
            c.buy_rate = [0.5, 0.9, 1.0][dice.to(3) as usize];
            c.sell_rate = [1.0, 1.4, 2.0][dice.to(3) as usize];
        }
        let mut w = Self {
            slots: 6 + dice.to(30),
            dice,
            sold: vec![0; kinds.len()],
            bought: vec![0; kinds.len()],
            kinds,
            seen: s,
            next_id: 0x5000_0000,
            split: BTreeSet::new(),
        };
        for _ in 0..w.dice.to(20) {
            let k = w.dice.to(6);
            let max = w.kinds[k as usize].max;
            let stack = if w.dice.one_in(3) {
                max
            } else {
                1 + w.dice.to(max)
            };
            let id = w.add(k, stack);
            w.change(|d, inv| {
                let Some(t) = inv.items.get_mut(&id) else {
                    return;
                };
                match d.to(16) {
                    0 => t.mark = Some(Mark::Keep),
                    1 => t.never_sell = Some(NeverSell::Rare),
                    2 => t.never_sell = Some(NeverSell::Inscribed),
                    3 => t.attuned = true,
                    4 => t.worn = true,
                    5 => t.sellable = false,
                    6 => t.appraised = false,
                    _ => {}
                }
            });
        }
        w.refresh();
        w
    }

    fn change(&mut self, f: impl FnOnce(&mut Dice, &mut Inventory)) {
        let dice = &mut self.dice;
        change(&mut self.seen, |inv| f(dice, inv));
    }

    fn judge(kinds: &[Kind], t: &mut Thing) {
        let k = kinds[(t.class - CLASS) as usize];
        let sells = t.stack >= k.from;
        let verdict = if sells { Verdict::Sell } else { Verdict::Keep };
        let mut j = crate::inventory::Judgement::new(verdict, Some("rule".into()));
        j.certain = !(sells && k.doubt == 1);
        j.kept_by = (sells && k.doubt == 2).then(|| KeptBy {
            rule: "keeps it".into(),
            how: KeepMatch::Matches,
        });
        t.judged = Some(j);
    }

    fn add(&mut self, k: u32, stack: u32) -> u32 {
        self.next_id += 1;
        let (id, kind) = (self.next_id, self.kinds[k as usize]);
        let mut t = thing(id, &format!("Kind {k}"), ME);
        t.class = CLASS + k;
        t.item_type = if kind.note { NOTE } else { 0x1000 };
        t.never_sell = kind.note.then_some(NeverSell::TradeNote);
        (t.stack, t.max_stack, t.value) = (stack, kind.max, kind.unit * stack);
        Self::judge(&self.kinds, &mut t);
        self.change(|_, inv| put(inv, t));
        id
    }

    fn units(&self, k: u32) -> u64 {
        let items = self.seen.inventory.items.values();
        items
            .filter(|t| t.class == CLASS + k)
            .map(|t| u64::from(t.stack))
            .sum()
    }

    /// The room left once the pyreals are in the pack.
    fn refresh(&mut self) {
        let items = self
            .seen
            .inventory
            .items
            .values()
            .filter(|t| !t.worn)
            .count();
        let coins = self.seen.funds.div_ceil(u64::from(self.seen.pyreal_stack));
        let used = u32::try_from(items).unwrap_or(0) + u32::try_from(coins).unwrap_or(u32::MAX);
        self.seen.free_main = self.slots.max(10).saturating_sub(used);
    }

    /// Why `id` must not be sold, split or merged.
    fn protected(&self, id: u32) -> Option<String> {
        let t = self.seen.inventory.items.get(&id)?;
        let note = t.never_sell == Some(NeverSell::TradeNote);
        let shielded = t.mark == Some(Mark::Keep)
            || t.never_sell.is_some() && !note
            || t.attuned
            || t.worn
            || !t.sellable
            || !t.appraised
            || t.value == 0;
        let sells = t
            .judged
            .as_ref()
            .is_some_and(|j| j.verdict == Verdict::Sell && j.certain && j.kept_by.is_none());
        // One loose note may pay for a ware, whatever rule keeps it.
        let spare = note && t.stack == 1;
        (shielded || !(sells || spare || self.split.contains(&id))).then(|| format!("{t:?}"))
    }

    fn act(&mut self, c: &Command) -> Result<(), String> {
        for id in match c {
            Command::Sell(ids) => ids.clone(),
            Command::Split { item, .. } => vec![*item],
            Command::JoinSome { item, target, .. } => vec![*item, *target],
            _ => Vec::new(),
        } {
            assert_eq!(self.protected(id), None, "{c:?}");
        }
        if self.dice.one_in(12) {
            return Err(match (c, self.dice.to(3)) {
                (Command::Sell(ids), 0) => format!("the server refused 0x{:08X}", ids[0]),
                (_, 1) => "timeout".into(),
                _ => "refused".into(),
            });
        }
        let lost = self.dice.one_in(20);
        match c {
            Command::Appraise(id) => self.change(|_, inv| {
                if let Some(t) = inv.items.get_mut(id) {
                    t.appraised = true;
                }
            }),
            Command::Sell(ids) => {
                assert!(!ids.is_empty() && ids.len() <= planner::MAX_SELL_LINES);
                // The server knows each stack's true value, whatever the client still shows, and
                // takes nothing it can't pay for.
                let rate = self.seen.counter.as_ref().expect("open").buy_rate;
                let sold: Vec<(u32, u32, u64)> = ids
                    .iter()
                    .map(|id| {
                        let t = &self.seen.inventory.items[id];
                        let k = self.kinds[(t.class - CLASS) as usize];
                        let value = u64::from(k.unit) * u64::from(t.stack);
                        (*id, t.class - CLASS, vendor_pays(rate, k.note, value))
                    })
                    .collect();
                let coins = |funds: u64| funds.div_ceil(u64::from(self.seen.pyreal_stack));
                let funds = self.seen.funds + sold.iter().map(|s| s.2).sum::<u64>();
                let room = u64::from(self.seen.free_main) + sold.len() as u64;
                if coins(funds) - coins(self.seen.funds) > room {
                    return Err("no room for the pyreals".into());
                }
                self.seen.funds = funds;
                for (id, k, _) in sold {
                    self.sold[k as usize] += u64::from(self.seen.inventory.items[&id].stack);
                    self.change(|_, inv| drop(take_out(inv, id)));
                }
            }
            Command::Buy(rows) => {
                assert!(!rows.is_empty());
                let mut slots = 0;
                let c2 = self.seen.counter.clone().expect("open");
                let mut lines: BTreeMap<u32, u64> = BTreeMap::new();
                for (id, n) in rows {
                    assert!(*n > 0, "{c:?}");
                    *lines.entry(*id).or_default() += u64::from(*n);
                }
                for (id, n) in lines {
                    let l = c2.listings.iter().find(|l| l.id == id).expect("listed");
                    let w = l.wanted.as_ref().expect("only what is wanted");
                    let k = id - 900;
                    if let Some(keep) = w.keep {
                        assert!(self.units(k) + n <= u64::from(keep), "over Keep #: {c:?}");
                    }
                    let cost = estimate_cost(&c2, l, n);
                    assert!(cost <= self.seen.funds, "{c:?} costs {cost}");
                    slots += planner::slots_for(l, n);
                    assert!(slots <= u64::from(self.seen.free_main), "no room for {c:?}");
                    if lost {
                        continue;
                    }
                    self.seen.funds -= cost;
                    self.bought[k as usize] += n;
                    let mut left = u32::try_from(n).expect("few");
                    while left > 0 {
                        let take = left.min(l.max_stack.max(1));
                        self.add(k, take);
                        left -= take;
                    }
                }
            }
            Command::Split { item, count } => {
                let t = self.seen.inventory.items[item].clone();
                assert!(*count > 0 && *count < t.stack, "{c:?} of {}", t.stack);
                if !lost {
                    let new = self.add(t.class - CLASS, *count);
                    self.split.insert(new);
                    self.take_units(*item, *count);
                }
            }
            Command::JoinSome {
                item,
                target,
                count,
            } => {
                let onto = self.seen.inventory.items[target].clone();
                assert!(*count > 0 && onto.stack + count <= onto.max_stack, "{c:?}");
                if !lost {
                    self.take_units(*item, *count);
                    let kinds = self.kinds.clone();
                    self.change(|_, inv| {
                        if let Some(t) = inv.items.get_mut(target) {
                            t.stack += count;
                            Self::judge(&kinds, t);
                        }
                    });
                }
            }
            other => panic!("not asked for: {other:?}"),
        }
        self.refresh();
        Ok(())
    }

    /// Take `count` off `id`, whose value stays as it was, as the server leaves it.
    fn take_units(&mut self, id: u32, count: u32) {
        let kinds = self.kinds.clone();
        self.change(|_, inv| {
            let Some(t) = inv.items.get_mut(&id) else {
                return;
            };
            if t.stack <= count {
                take_out(inv, id);
            } else {
                t.stack -= count;
                Self::judge(&kinds, t);
            }
        });
    }
}

#[test]
fn random_runs_sell_only_what_the_profile_sells_and_always_end() {
    let mut kinds_sent = [0; 4];
    for seed in 0..500u64 {
        let mut w = World::new(seed);
        let before: Vec<u64> = (0..6).map(|k| w.units(k)).collect();
        let mut v = AutoVendor::new(live());
        v.start(VENDOR, "Test Vendor", Duration::ZERO);
        let mut asked = 0;
        let mut waiting: Vec<Command> = Vec::new();
        let mut ended = false;
        for tick in 0..6000u64 {
            let now = Duration::from_millis(tick * 250);
            let mut out = Vec::new();
            for c in std::mem::take(&mut waiting) {
                let answer = w.act(&c);
                out.extend(v.answered(&answer, now));
            }
            // The player marks an item in the middle of it.
            if w.dice.one_in(40) {
                w.change(|d, inv| {
                    let n = inv.items.len().max(1);
                    let at = d.to(u32::try_from(n).unwrap_or(1)) as usize;
                    if let Some(t) = inv.items.values_mut().nth(at) {
                        t.mark = Some(Mark::Keep);
                    }
                });
            }
            out.extend(v.tick(now, Some(&w.seen)));
            for o in &out {
                match o {
                    Out::Act(c) => {
                        match c {
                            Command::Buy(_) => kinds_sent[0] += 1,
                            Command::Sell(_) => kinds_sent[1] += 1,
                            Command::Split { .. } => kinds_sent[2] += 1,
                            Command::JoinSome { .. } => kinds_sent[3] += 1,
                            _ => {}
                        }
                        waiting.push(c.clone());
                    }
                    Out::Do(c @ Command::Appraise(_)) => {
                        let _ = w.act(c);
                    }
                    Out::Do(c) => panic!("seed {seed}: {c:?}"),
                    _ => {}
                }
            }
            asked += waiting.len();
            assert!(waiting.len() <= 1, "seed {seed}: one thing at a time");
            if v.running().is_none() {
                ended = true;
                break;
            }
        }
        assert!(ended, "seed {seed} never ended after {asked} asks");
        assert!(asked < 400, "seed {seed} asked {asked} times");
        for k in 0..6u32 {
            let i = k as usize;
            assert_eq!(
                before[i] + w.bought[i],
                w.units(k) + w.sold[i],
                "seed {seed}: kind {k}'s units"
            );
        }
    }
    assert!(kinds_sent.iter().all(|n| *n > 20), "{kinds_sent:?}");
}
