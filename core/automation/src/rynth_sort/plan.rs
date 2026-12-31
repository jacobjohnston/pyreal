//! Which items move where, one pass at a time.
//!
//! Each item has one place: the pack of the rule or job it follows, or where it is when none
//! wants it (Clean sends it back to the main pack). A full pack takes an item only into a stack
//! there; otherwise the item goes to the next pack with a rule for it, or waits. Once nothing has
//! to change packs, stacks are joined and each pack is put in order, side packs first and the main
//! pack once nothing in it is new.
//!
//! It settles: a move takes an item to its one place and nothing sends it back. As a stop against
//! an order the server sees differently, an item is put in order only so often in a while.

use std::collections::{BTreeMap, BTreeSet};

use super::handy::Handy;
use super::jobs::JobPlan;
use super::order::{all_named, front_move, front_run, handy_behind, Order};
use super::packs::{Packs, SortItem, SortPack, MAIN_NAME};
use super::rules::{rule_for, rules_for, SortRule};

/// The most times one item is put in order within [`REORDER_WINDOW_MS`].
pub const MAX_REORDERS: u32 = 6;
pub const REORDER_WINDOW_MS: i64 = 10 * 60_000;

/// What a pass looks at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// Only the main pack's items to their packs.
    Main,
    /// Every pack: Auto-sort and Sort now.
    All,
    /// As `All`, and what no rule wants goes back to the main pack.
    Clean,
    /// Side pack `n` (from 1), or each of them, emptied into the main pack.
    Unpack(Option<usize>),
    /// What the last sort moved goes back.
    PutBack,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveKind {
    /// To another pack.
    Route,
    /// Into another stack in its own pack.
    Stack,
    /// To another slot in its own pack.
    Reorder,
}

/// One item's move.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SortMove {
    pub item: SortItem,
    pub kind: MoveKind,
    /// The pack it goes to: its number (0 is the main pack) and object id.
    pub dest: usize,
    pub dest_id: u32,
    /// The stack it joins, or 0.
    pub merge_into: u32,
    /// The slot it ends at, counted without it; `None` for the first free one.
    pub place: Option<usize>,
    pub from: usize,
    pub from_id: u32,
}

impl SortMove {
    /// "-> pack 2", "stacked in pack 2", "put in order in pack 2", for a pack called `dest`.
    #[must_use]
    pub fn done(&self, dest: &str) -> String {
        match self.kind {
            MoveKind::Route => format!("-> {dest}"),
            MoveKind::Stack => format!("stacked in {dest}"),
            MoveKind::Reorder => format!("put in order in {dest}"),
        }
    }

    /// "main pack" or "pack 2".
    #[must_use]
    pub fn dest_number(&self) -> String {
        if self.dest == 0 {
            MAIN_NAME.to_owned()
        } else {
            format!("pack {}", self.dest)
        }
    }
}

/// A move RynthSort made, kept so Put Back can undo it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MadeMove {
    pub item: u32,
    pub from_id: u32,
    pub to_id: u32,
    pub at: i64,
}

/// What a pass may do beyond moving items to their packs.
#[derive(Debug, Clone, Copy, Default)]
pub struct Options<'a> {
    /// Items are put in order inside each pack.
    pub order: bool,
    pub kind_first: bool,
    /// Handy items go to the front of the main pack.
    pub handy: Option<&'a Handy>,
    pub jobs: Option<&'a JobPlan>,
}

/// An item that stays where it is: in pack `from`, though it would go to pack `to`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Staying {
    pub item: SortItem,
    pub from: usize,
    pub to: usize,
}

/// A rule whose own pack is not carried: `used` is the pack its number names, or 0 for none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Issue {
    pub rule: SortRule,
    pub used: usize,
}

/// What a pass found out.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlanView {
    /// Items a rule wants moved that can't go yet, by why.
    pub wait_settle: usize,
    pub wait_full: usize,
    pub wait_no_pack: usize,
    pub wait_main_full: usize,
    /// Side packs a rule wants to fill that are full.
    pub full: BTreeSet<usize>,
    pub issues: Vec<Issue>,
    pub main_full: bool,
    /// Items whose pack and overflow packs are full (`to` is their own pack).
    pub no_fit: Vec<Staying>,
    /// Items the player is using.
    pub held: Vec<Staying>,
    /// New items still settling in the main pack.
    pub settling: BTreeSet<u32>,
    /// Items out of place inside their packs.
    pub to_order: usize,
    /// Those are only handy items on their way to the front.
    pub only_handy: bool,
}

impl PlanView {
    #[must_use]
    pub const fn waiting(&self) -> usize {
        self.wait_settle + self.wait_full + self.wait_no_pack + self.wait_main_full
    }
}

/// The planner: what it remembers from one pass to the next.
#[derive(Debug, Clone, Default)]
pub struct Planner {
    first_seen: BTreeMap<u32, i64>,
    blocked: BTreeMap<u32, i64>,
    reorders: BTreeMap<u32, (u32, i64)>,
    pub view: PlanView,
}

/// What a pass is asked.
#[derive(Clone, Copy)]
pub struct Pass<'a> {
    pub packs: &'a Packs,
    pub rules: &'a [SortRule],
    pub scope: Scope,
    /// New items need not settle.
    pub force: bool,
    pub now: i64,
    pub settle_ms: i64,
    pub options: Options<'a>,
    /// Whether the player is using the item.
    pub held: &'a dyn Fn(u32) -> bool,
}

impl std::fmt::Debug for Pass<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pass")
            .field("scope", &self.scope)
            .field("force", &self.force)
            .field("now", &self.now)
            .finish_non_exhaustive()
    }
}

/// A pass under way.
struct Working<'a> {
    pass: Pass<'a>,
    /// How many items each pack holds, with the moves planned so far.
    used: Vec<usize>,
    moves: Vec<SortMove>,
    view: PlanView,
    /// Items left alone after a failed move.
    blocked: BTreeSet<u32>,
}

impl Planner {
    /// Leaves the item alone until `until`.
    pub fn block(&mut self, id: u32, until: i64) {
        self.blocked.insert(id, until);
    }

    #[must_use]
    pub fn is_blocked(&self, id: u32, now: i64) -> bool {
        self.blocked.get(&id).is_some_and(|until| *until > now)
    }

    /// An item was put in order.
    pub fn note_reorder(&mut self, id: u32, now: i64) {
        let r = self.reorders.entry(id).or_insert((0, now));
        if now - r.1 >= REORDER_WINDOW_MS {
            *r = (0, now);
        }
        r.0 += 1;
    }

    fn reorder_limited(&self, id: u32, now: i64) -> bool {
        self.reorders
            .get(&id)
            .is_some_and(|(n, since)| now - since < REORDER_WINDOW_MS && *n >= MAX_REORDERS)
    }

    /// The moves to make now, first one first, for a scope of `Main`, `All` or `Clean`.
    pub fn plan(&mut self, pass: Pass<'_>) -> Vec<SortMove> {
        let packs = pass.packs;
        self.blocked.retain(|_, until| *until > pass.now);
        let mut w = Working {
            pass,
            used: packs.all().map(|(_, p)| p.items.len()).collect(),
            moves: Vec::new(),
            view: PlanView::default(),
            blocked: self.blocked.keys().copied().collect(),
        };
        let mut main_settled = true;
        for it in &packs.main.items {
            let seen = *self.first_seen.entry(it.id).or_insert(pass.now);
            let settled = pass.force || pass.now - seen >= pass.settle_ms;
            main_settled &= settled;
            w.consider(it, 0, settled);
        }
        let in_main: BTreeSet<u32> = packs.main.items.iter().map(|i| i.id).collect();
        self.first_seen.retain(|id, _| in_main.contains(id));
        if pass.scope != Scope::Main {
            for (n, p) in packs.all().skip(1) {
                for it in &p.items {
                    w.consider(it, n, true);
                }
            }
            if w.moves.is_empty() {
                self.tidy(&mut w, main_settled);
            }
        }
        self.finish(w)
    }

    /// Nothing changes packs: joins stacks, then puts packs in order.
    fn tidy(&self, w: &mut Working<'_>, main_settled: bool) {
        let Pass {
            packs,
            now,
            options: opt,
            held,
            ..
        } = w.pass;
        let movable = |it: &SortItem| it.sortable() && !self.is_blocked(it.id, now) && !held(it.id);
        let orderable = |it: &SortItem| movable(it) && !self.reorder_limited(it.id, now);
        let mut orders = Vec::new();
        for n in (1..=packs.sides.len()).chain(main_settled.then_some(0)) {
            let Some(pack) = packs.pack(n) else { continue };
            if let Some((from, into)) = stack_join(pack, movable, |it| !held(it.id)) {
                w.moves.push(SortMove {
                    item: from.clone(),
                    kind: MoveKind::Stack,
                    dest: n,
                    dest_id: pack.id,
                    merge_into: into.id,
                    place: None,
                    from: n,
                    from_id: pack.id,
                });
                continue;
            }
            let handy = opt.handy.filter(|_| n == 0);
            let next = if opt.order {
                all_named(&pack.items)
                    .then(|| w.order_of(n).next_move(&pack.items, orderable))
                    .flatten()
            } else {
                handy.and_then(|h| front_move(&pack.items, h, orderable))
            };
            if let Some((at, place)) = next {
                orders.push(SortMove {
                    item: pack.items[at].clone(),
                    kind: MoveKind::Reorder,
                    dest: n,
                    dest_id: pack.id,
                    merge_into: 0,
                    place: Some(place),
                    from: n,
                    from_id: pack.id,
                });
            }
        }
        w.moves.append(&mut orders);
    }

    fn finish(&mut self, mut w: Working<'_>) -> Vec<SortMove> {
        let Pass {
            packs,
            rules,
            now,
            options: opt,
            held,
            ..
        } = w.pass;
        if opt.order {
            w.view.to_order = packs
                .all()
                .map(|(n, p)| w.order_of(n).out_of_place(&p.items))
                .sum();
        } else if let Some(h) = opt.handy {
            w.view.only_handy = true;
            w.view.to_order = handy_behind(&packs.main.items, h, |it| {
                it.sortable() && !self.is_blocked(it.id, now) && !held(it.id)
            });
        }
        for r in rules.iter().filter(|r| r.on) {
            let (used, fell_back) = r.resolve(packs);
            if used == 0 || fell_back {
                w.view.issues.push(Issue {
                    rule: r.clone(),
                    used,
                });
            }
        }
        self.view = w.view;
        w.moves
    }

    /// Emptying side pack `which`, or each of them, into the main pack while there is room.
    pub fn plan_unpack(&mut self, packs: &Packs, which: Option<usize>, now: i64) -> Vec<SortMove> {
        let mut moves = Vec::new();
        let mut used = packs.main.items.len();
        let mut waiting = 0;
        for (n, p) in packs.all().skip(1) {
            if which.is_some_and(|w| w != n) {
                continue;
            }
            for it in &p.items {
                if !it.sortable() || self.is_blocked(it.id, now) {
                    continue;
                }
                let joins = stack_target(it, &packs.main, &|_| false);
                if used >= packs.capacity(0) && joins == 0 {
                    waiting += 1;
                    continue;
                }
                used += usize::from(joins == 0);
                moves.push(route(packs, it, n, 0, joins, None));
            }
        }
        self.view = PlanView {
            wait_main_full: waiting,
            main_full: waiting > 0,
            ..PlanView::default()
        };
        moves
    }

    /// Putting back what the last sort moved, newest first: an item still in the pack it was sent
    /// to goes back while that pack is carried and has room.
    pub fn plan_put_back(&mut self, packs: &Packs, made: &[MadeMove], now: i64) -> Vec<SortMove> {
        let mut moves = Vec::new();
        let mut used: Vec<usize> = packs.all().map(|(_, p)| p.items.len()).collect();
        let mut taken = BTreeSet::new();
        let mut view = PlanView::default();
        for m in made.iter().rev() {
            if !taken.insert(m.item) {
                continue;
            }
            let Some((at, it)) = packs.find(m.item) else {
                continue;
            };
            let moved_since = packs.pack(at).is_none_or(|p| p.id != m.to_id);
            if moved_since || !it.sortable() || self.is_blocked(it.id, now) {
                continue;
            }
            let to = packs.number_of(m.from_id);
            if to == 0 && m.from_id != packs.main.id {
                view.wait_no_pack += 1;
            } else if used[to] < packs.capacity(to) {
                used[to] += 1;
                used[at] -= 1;
                moves.push(route(packs, it, at, to, 0, None));
            } else if to == 0 {
                view.main_full = true;
                view.wait_main_full += 1;
            } else {
                view.full.insert(to);
                view.wait_full += 1;
            }
        }
        self.view = view;
        moves
    }
}

/// A move of the item from pack `from` to pack `to`.
pub(super) fn route(
    packs: &Packs,
    it: &SortItem,
    from: usize,
    to: usize,
    merge_into: u32,
    place: Option<usize>,
) -> SortMove {
    let id_of = |n| packs.pack(n).map_or(0, |p| p.id);
    SortMove {
        item: it.clone(),
        kind: MoveKind::Route,
        dest: to,
        dest_id: id_of(to),
        merge_into,
        place,
        from,
        from_id: id_of(from),
    }
}

impl<'a> Working<'a> {
    fn order_of(&self, number: usize) -> Order<'a> {
        Order {
            kind_first: self.pass.options.kind_first,
            handy: self.pass.options.handy.filter(|_| number == 0),
        }
    }

    /// The slot an item arriving in pack `to` takes.
    fn place_in(&self, to: usize, it: &SortItem) -> Option<usize> {
        let pack = self.pass.packs.pack(to)?;
        match self.pass.options.handy {
            Some(h) if to == 0 && !self.pass.options.order => h.takes(it).then(|| {
                front_run(&pack.items, h, |i| {
                    i.sortable() && !(self.pass.held)(i.id) && !self.blocked.contains(&i.id)
                })
            }),
            _ => Some(self.order_of(to).insert_at(&pack.items, it)),
        }
    }

    /// The stack the item can join in pack `to`, or 0.
    fn joins(&self, it: &SortItem, to: usize) -> u32 {
        self.pass
            .packs
            .pack(to)
            .map_or(0, |p| stack_target(it, p, self.pass.held))
    }

    /// Pack `to` takes the item: the stack it joins, or 0 for a free slot.
    fn takes(&self, it: &SortItem, to: usize) -> Option<u32> {
        let joins = self.joins(it, to);
        (joins != 0 || self.used[to] < self.pass.packs.capacity(to)).then_some(joins)
    }

    fn stays(it: &SortItem, from: usize, to: usize) -> Staying {
        Staying {
            item: it.clone(),
            from,
            to,
        }
    }

    fn go(&mut self, it: &SortItem, from: usize, to: usize, joins: u32, settled: bool) {
        if !settled {
            self.view.wait_settle += 1;
            self.view.settling.insert(it.id);
            return;
        }
        let place = if joins == 0 {
            self.place_in(to, it)
        } else {
            None
        };
        self.moves
            .push(route(self.pass.packs, it, from, to, joins, place));
        self.used[to] += usize::from(joins == 0);
    }

    fn full(&mut self, it: &SortItem, from: usize, to: usize) {
        self.view.full.insert(to);
        self.view.wait_full += 1;
        self.view.no_fit.push(Self::stays(it, from, to));
    }

    /// Whether the item in pack `from` goes somewhere.
    fn consider(&mut self, it: &SortItem, from: usize, settled: bool) {
        if !it.sortable() || self.blocked.contains(&it.id) {
            return;
        }
        let Pass {
            packs, rules, held, ..
        } = self.pass;
        let held = held(it.id);
        let rule = rule_for(rules, it);
        if let Some(jobs) = self.pass.options.jobs {
            if rule.is_none_or(|r| !r.matches_name(it)) {
                if jobs.frozen(from) {
                    return;
                }
                let picked: Vec<usize> = jobs.packs_for(it).map(|(n, _)| n).collect();
                if picked.contains(&from) {
                    return;
                }
                if let Some(first) = picked.first().copied() {
                    if held {
                        self.view.held.push(Self::stays(it, from, first));
                        return;
                    }
                    let room = picked
                        .into_iter()
                        .find_map(|n| self.takes(it, n).map(|j| (n, j)));
                    match room {
                        None => self.full(it, from, first),
                        Some((to, joins)) => {
                            if to != first {
                                self.view.full.insert(first);
                            }
                            self.go(it, from, to, joins, settled);
                        }
                    }
                    return;
                }
            }
        }
        let Some(rule) = rule else {
            if self.pass.scope == Scope::Clean && from > 0 {
                self.evict(it, from, held);
            }
            return;
        };
        let (to, _) = rule.resolve(packs);
        if to == 0 {
            self.view.wait_no_pack += 1;
            return;
        }
        if to == from {
            return;
        }
        if held {
            self.view.held.push(Self::stays(it, from, to));
            return;
        }
        if let Some(joins) = self.takes(it, to) {
            self.go(it, from, to, joins, settled);
            return;
        }
        // Its pack is full: the next pack with a rule for it.
        self.view.full.insert(to);
        for other in rules_for(rules, it) {
            let (n, _) = other.resolve(packs);
            if n == 0 || n == to {
                continue;
            }
            if n == from {
                return;
            }
            if let Some(joins) = self.takes(it, n) {
                self.go(it, from, n, joins, settled);
                return;
            }
        }
        self.full(it, from, to);
    }

    /// No rule wants it: back to the main pack while there is room.
    fn evict(&mut self, it: &SortItem, from: usize, held: bool) {
        if held {
            self.view.held.push(Self::stays(it, from, 0));
        } else if let Some(joins) = self.takes(it, 0) {
            self.go(it, from, 0, joins, true);
        } else {
            self.view.main_full = true;
            self.view.wait_main_full += 1;
        }
    }
}

/// A stack in the pack the item can join, or 0; `skip` names stacks it leaves alone.
fn stack_target(it: &SortItem, pack: &SortPack, skip: &dyn Fn(u32) -> bool) -> u32 {
    if it.max_stack <= 1 {
        return 0;
    }
    pack.items
        .iter()
        .find(|o| {
            let max = if o.max_stack > 1 {
                o.max_stack
            } else {
                it.max_stack
            };
            o.id != it.id && it.same_kind(o) && o.stack < max && !skip(o.id)
        })
        .map_or(0, |o| o.id)
}

/// Two part stacks of one kind in the pack: the smallest joins the largest.
fn stack_join(
    pack: &SortPack,
    movable: impl Fn(&SortItem) -> bool,
    joinable: impl Fn(&SortItem) -> bool,
) -> Option<(&SortItem, &SortItem)> {
    let part: Vec<&SortItem> = pack
        .items
        .iter()
        .filter(|i| i.has_room() && i.sortable() && joinable(i))
        .collect();
    part.iter().enumerate().find_map(|(i, first)| {
        if part[..i].iter().any(|p| p.same_kind(first)) {
            return None;
        }
        let same = || part[i..].iter().filter(|p| p.same_kind(first));
        let into = same().max_by_key(|p| (p.stack, std::cmp::Reverse(p.id)))?;
        let from = same()
            .filter(|p| p.id != into.id && movable(p))
            .min_by_key(|p| (p.stack, std::cmp::Reverse(p.id)))?;
        Some((*from, *into))
    })
}
