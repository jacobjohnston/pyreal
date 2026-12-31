//! Loot sorting: new items that come into the main pack go into the side pack a rule names, once
//! the player is done looting and trading, in any stance. A rule is made from an item's menu (Sort
//! Into), names the item's kind or its name, and is kept per world and character in a small text
//! file. Nothing moves until a rule is made, and an item the player moves by hand is left alone.
//! An item automation (Auto Cram) puts in a side pack still goes on to the pack its rule names.
//! What the player makes by using one item on another moves as soon as the use is over.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use pyreal_client_contract::view::{ItemRunKind, ItemStep};
use pyreal_client_contract::UiRequest;
use pyreal_plugin_api::{AutoDomain, DomainRule};
use pyreal_primitives::ObjectId;
use pyreal_rules::weenie::{bitfield, item_type as t};

use super::file_exchange::{self, FileRequest, Subject};
use super::marks::Mark;
use super::Windows;
use crate::art::Family;
use crate::draw::Rect;
use crate::ui::game::{GameState, Item};
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Align, Painter, TextStyle};
use crate::ui::Outcome;

/// The world policy's key for this feature.
pub const FEATURE: &str = "auto_sort";

/// How long a new item sits in the main pack before it moves, in seconds.
pub const SETTLE: f64 = 3.0;

/// How long the player must have been done looting and trading before anything moves.
pub const QUIET: f64 = 1.5;

/// How long an item the player made sits, and the player must have been done, before it moves.
pub const MADE_SETTLE: f64 = 0.5;

/// How long after a combine is sent a new item counts as made by it, in seconds.
pub const MADE_WINDOW: f64 = 5.0;

/// How long new loot that automation is moving out of the main pack is waited for, in seconds.
pub const MOVE_WAIT: f64 = 10.0;

/// The colour of the mark on a pack with rules.
pub const RULED_MARK: u32 = 0xFF8C_D878;

/// A kind of item a rule can name: the item types it covers or the description bits it reads,
/// and its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Kind {
    pub types: u32,
    pub bits: u32,
    pub name: &'static str,
}

impl Kind {
    const fn of_types(types: u32, name: &'static str) -> Self {
        Self {
            types,
            bits: 0,
            name,
        }
    }

    const fn of_bits(bits: u32, name: &'static str) -> Self {
        Self {
            types: 0,
            bits,
            name,
        }
    }

    /// The rule that picks this kind.
    #[must_use]
    pub const fn by(&self) -> SortBy {
        if self.types != 0 {
            SortBy::Kind(self.types)
        } else {
            SortBy::Bits(self.bits)
        }
    }
}

/// The kinds a rule can name. Food also takes anything the description flags as food.
const KINDS: &[Kind] = &[
    Kind::of_types(t::TINKERING_MATERIAL, "Salvage"),
    Kind::of_types(t::GEM, "Gems"),
    Kind::of_types(t::SPELL_COMPONENTS, "Spell Components"),
    Kind::of_types(t::MANASTONE, "Mana Stones"),
    Kind::of_types(t::KEY, "Keys"),
    Kind::of_types(t::FOOD, "Food and Potions"),
    Kind::of_types(t::ARMOR, "Armor"),
    Kind::of_types(t::CLOTHING, "Clothing"),
    Kind::of_types(t::JEWELRY, "Jewelry"),
    Kind::of_types(t::MELEE_WEAPON, "Melee Weapons"),
    Kind::of_types(t::MISSILE_WEAPON, "Missile Weapons"),
    Kind::of_types(t::CASTER, "Casters"),
    Kind::of_types(t::WRITABLE, "Books and Scrolls"),
    Kind::of_types(t::MONEY, "Money"),
    Kind::of_types(t::PROMISSORY_NOTE, "Trade Notes"),
    Kind::of_types(t::TINKERING_TOOL, "Tinkering Tools"),
    Kind::of_bits(bitfield::HEALER, "Healing Kits"),
    Kind::of_bits(bitfield::LOCKPICK, "Lockpicks"),
    Kind::of_types(
        t::CRAFT_ALCHEMY_BASE | t::CRAFT_ALCHEMY_INTERMEDIATE,
        "Alchemy Ingredients",
    ),
    Kind::of_types(
        t::CRAFT_FLETCHING_BASE | t::CRAFT_FLETCHING_INTERMEDIATE,
        "Fletching Ingredients",
    ),
    Kind::of_types(t::CRAFT_COOKING_BASE, "Cooking Ingredients"),
    Kind::of_types(t::MISC, "Miscellaneous"),
];

/// The kinds a rule can name, in the panel's order.
#[must_use]
pub fn kinds() -> &'static [Kind] {
    KINDS
}

/// The item types a Food rule also takes by the description's food bit.
fn takes_food_bit(types: u32) -> bool {
    types & t::FOOD != 0
}

/// The kind `item` is, as a rule names it, and the kind's name: a description kind first (a
/// healing kit is one whatever its type), then the first type kind it has, Miscellaneous last.
#[must_use]
pub fn kind_of(item: &Item) -> Option<(SortBy, &'static str)> {
    let d = item.decoration.as_ref()?;
    KINDS
        .iter()
        .filter(|k| k.types == 0)
        .chain(KINDS.iter().filter(|k| k.types != 0))
        .find(|k| kind_picks(&k.by(), d.obj_type, d.bitfield))
        .map(|k| (k.by(), k.name))
}

/// Whether the kind rule `by` picks an item with these types and description bits.
fn kind_picks(by: &SortBy, obj_type: u32, bitfield: u32) -> bool {
    match by {
        SortBy::Kind(mask) => {
            obj_type & mask != 0 || (takes_food_bit(*mask) && bitfield & bitfield::FOOD != 0)
        }
        SortBy::Bits(bits) => bitfield & bits != 0,
        _ => false,
    }
}

/// What a rule picks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SortBy {
    /// Items of these types.
    Kind(u32),
    /// Items whose description has any of these bits: healing kits and lockpicks.
    Bits(u32),
    /// Items with this name, ignoring case.
    Name(String),
    /// Items with this text in their name, ignoring case.
    Has(String),
    /// Items with this mark.
    Mark(Mark),
}

impl SortBy {
    /// The kind of rule it is in the panel's first list: 0 Kind, 1 Name, 2 Name Has, 3 Mark.
    #[must_use]
    pub const fn attr(&self) -> usize {
        match self {
            Self::Kind(_) | Self::Bits(_) => 0,
            Self::Name(_) => 1,
            Self::Has(_) => 2,
            Self::Mark(_) => 3,
        }
    }
}

/// What a kind rule covers as the kinds it is made of: "all Money and Trade Notes", "all Gems and
/// some Alchemy Ingredients". A mask no kind covers is "other kinds of item".
#[must_use]
pub fn describe_kinds(types: u32, bits: u32) -> String {
    let mut all = Vec::new();
    let mut some = Vec::new();
    let mut named = 0;
    for k in KINDS {
        let (have, want) = if k.types != 0 {
            (types & k.types, k.types)
        } else {
            (bits & k.bits, k.bits)
        };
        named |= if k.types != 0 { k.types } else { 0 };
        if have == want {
            all.push(k.name);
        } else if have != 0 {
            some.push(k.name);
        }
    }
    let mut parts = Vec::new();
    if !all.is_empty() {
        parts.push(format!("all {}", join_words(&all)));
    }
    if !some.is_empty() {
        parts.push(format!("some {}", join_words(&some)));
    }
    if types & !named != 0 {
        parts.push("other kinds of item".to_owned());
    }
    if parts.is_empty() {
        "no kind of item".to_owned()
    } else {
        join_words(&parts)
    }
}

/// "A", "A and B", "A, B and C".
fn join_words<S: AsRef<str>>(words: &[S]) -> String {
    match words {
        [] => String::new(),
        [one] => one.as_ref().to_owned(),
        [init @ .., last] => format!(
            "{} and {}",
            init.iter()
                .map(AsRef::as_ref)
                .collect::<Vec<_>>()
                .join(", "),
            last.as_ref()
        ),
    }
}

/// A kind rule's name in the panel's list: the kind's own name, or what the rule covers.
fn kind_label(by: &SortBy) -> String {
    match KINDS.iter().find(|k| &k.by() == by) {
        Some(k) => k.name.to_owned(),
        None => match by {
            SortBy::Kind(m) => describe_kinds(*m, 0),
            SortBy::Bits(b) => describe_kinds(0, *b),
            _ => "Kind".to_owned(),
        },
    }
}

/// One rule: what it picks and the side pack it sends it to; no pack (`ObjectId(0)`) until one
/// is chosen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SortRule {
    pub pack: ObjectId,
    pub by: SortBy,
}

impl SortRule {
    /// The rule as a pack's foot and tooltip say it: "all Salvage", "Ruby", "items marked Junk".
    #[must_use]
    pub fn words(&self) -> String {
        match &self.by {
            SortBy::Kind(mask) => describe_kinds(*mask, 0),
            SortBy::Bits(bits) => describe_kinds(0, *bits),
            SortBy::Name(name) => name.clone(),
            SortBy::Has(text) => format!("names with {text}"),
            SortBy::Mark(Mark::Keep) => "items marked Keep".to_owned(),
            SortBy::Mark(Mark::Junk) => "items marked Junk".to_owned(),
        }
    }

    /// Whether the rule picks `item`, which carries `mark`.
    #[must_use]
    pub fn picks(&self, item: &Item, mark: Option<Mark>) -> bool {
        match &self.by {
            SortBy::Kind(_) | SortBy::Bits(_) => item
                .decoration
                .as_ref()
                .is_some_and(|d| kind_picks(&self.by, d.obj_type, d.bitfield)),
            SortBy::Name(name) => {
                !name.trim().is_empty() && item.name.eq_ignore_ascii_case(name.trim())
            }
            SortBy::Has(text) => {
                !text.trim().is_empty()
                    && item
                        .name
                        .to_lowercase()
                        .contains(&text.trim().to_lowercase())
            }
            SortBy::Mark(m) => mark == Some(*m),
        }
    }
}

/// The rules, in order, and where they are kept.
#[derive(Debug, Default)]
pub struct SortRules {
    pub rules: Vec<SortRule>,
    path: Option<PathBuf>,
    loaded_for: Option<String>,
}

impl SortRules {
    /// The first rule with a pack that picks `item`, which carries `mark`.
    #[must_use]
    pub fn rule_for(&self, item: &Item, mark: Option<Mark>) -> Option<usize> {
        self.rules
            .iter()
            .position(|r| r.pack.0 != 0 && r.picks(item, mark))
    }

    /// The side pack `item` goes to: the first rule that picks it wins.
    #[must_use]
    pub fn pack_for(&self, item: &Item, mark: Option<Mark>) -> Option<ObjectId> {
        self.rule_for(item, mark).map(|i| self.rules[i].pack)
    }

    /// The rules sending items to `pack`.
    pub fn of(&self, pack: ObjectId) -> impl Iterator<Item = &SortRule> {
        self.rules.iter().filter(move |r| r.pack == pack)
    }

    /// Send what `by` picks to `pack`, in place of any rule picking the same.
    pub fn set(&mut self, pack: ObjectId, by: SortBy) {
        self.rules.retain(|r| r.by != by);
        self.rules.push(SortRule { pack, by });
        self.save();
    }

    /// Take away the rule picking `by`.
    pub fn clear(&mut self, by: &SortBy) {
        self.rules.retain(|r| &r.by != by);
        self.save();
    }

    /// Sort Into: `item` goes to `pack`. The rule that picks it now is sent there; with none, a
    /// rule for its kind, or for its name where it has no kind, is added at the end.
    pub fn send_to(&mut self, item: &Item, mark: Option<Mark>, pack: ObjectId) {
        if let Some(i) = self.rule_for(item, mark) {
            self.rules[i].pack = pack;
        } else {
            let by = kind_of(item).map_or_else(|| SortBy::Name(item.name.clone()), |(by, _)| by);
            self.rules.retain(|r| r.by != by);
            self.rules.push(SortRule { pack, by });
        }
        self.save();
    }

    /// Take away the rule that sends `item` to a pack.
    pub fn stop(&mut self, item: &Item, mark: Option<Mark>) {
        if let Some(i) = self.rule_for(item, mark) {
            self.rules.remove(i);
            self.save();
        }
    }

    /// Put rule `i` in place of what it was, and keep the rules.
    pub fn replace(&mut self, i: usize, rule: SortRule) {
        if let Some(r) = self.rules.get_mut(i) {
            *r = rule;
            self.save();
        }
    }

    /// Add `rules` after the ones there are.
    pub fn extend(&mut self, rules: Vec<SortRule>) {
        self.rules.extend(rules);
        self.save();
    }

    /// Add `rule` at the end.
    pub fn add(&mut self, rule: SortRule) {
        self.rules.push(rule);
        self.save();
    }

    /// Take rule `i` away.
    pub fn remove(&mut self, i: usize) {
        if i < self.rules.len() {
            self.rules.remove(i);
            self.save();
        }
    }

    /// Move rule `i` one place up, ahead of the rule before it.
    pub fn raise(&mut self, i: usize) {
        if i > 0 && i < self.rules.len() {
            self.rules.swap(i - 1, i);
            self.save();
        }
    }

    /// The rules for character `name` on the world at `address`, read from `dir` once per
    /// character.
    pub fn load_for(&mut self, dir: Option<&Path>, address: &str, name: &str) {
        let key = format!("{address}|{name}");
        if name.is_empty() || self.loaded_for.as_deref() == Some(key.as_str()) {
            return;
        }
        self.path = dir.map(|d| d.join(file_name(address, name)));
        self.rules = self
            .path
            .as_ref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .map(|t| parse(&t))
            .unwrap_or_default();
        self.loaded_for = Some(key);
    }

    fn save(&self) {
        let Some(path) = &self.path else {
            return;
        };
        let written = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(path, to_text(&self.rules)));
        if let Err(e) = written {
            tracing::warn!("the loot sorting rules were not kept: {e}");
        }
    }
}

/// The file a character's sorting rules are kept in, beside its marks.
#[must_use]
pub fn file_name(address: &str, name: &str) -> String {
    super::marks::file_name(address, name).replacen("horizon-marks-", "horizon-sort-", 1)
}

/// The rules as the file keeps them, in order: `pack kind types`, `pack bits bits`, `pack name
/// Name`, `pack has text` or `pack mark keep`, a line each. An older build passes over the `bits`
/// and `has` lines.
#[must_use]
pub fn to_text(rules: &[SortRule]) -> String {
    rules
        .iter()
        .map(|r| match &r.by {
            SortBy::Kind(mask) => format!("{:08x} kind {mask:x}\n", r.pack.0),
            SortBy::Bits(bits) => format!("{:08x} bits {bits:x}\n", r.pack.0),
            SortBy::Name(name) => format!("{:08x} name {name}\n", r.pack.0),
            SortBy::Has(text) => format!("{:08x} has {text}\n", r.pack.0),
            SortBy::Mark(m) => format!("{:08x} mark {}\n", r.pack.0, m.word()),
        })
        .collect()
}

/// The rules in a file's text; a line it cannot read is passed over.
#[must_use]
pub fn parse(text: &str) -> Vec<SortRule> {
    text.lines()
        .filter_map(|line| {
            let mut parts = line.trim_end().splitn(3, ' ');
            let pack = ObjectId(u32::from_str_radix(parts.next()?, 16).ok()?);
            // A name rule not yet given its name is kept with none.
            let by = match (parts.next()?, parts.next().unwrap_or("").trim()) {
                ("kind", mask) => SortBy::Kind(u32::from_str_radix(mask, 16).ok()?),
                ("bits", bits) => SortBy::Bits(u32::from_str_radix(bits, 16).ok()?),
                ("name", name) => SortBy::Name(name.to_owned()),
                ("has", text) => SortBy::Has(text.to_owned()),
                ("mark", "keep") => SortBy::Mark(Mark::Keep),
                ("mark", "junk") => SortBy::Mark(Mark::Junk),
                _ => return None,
            };
            Some(SortRule { pack, by })
        })
        .collect()
}

/// What the switch says while RynthSort's Auto-sort has the packs.
pub const RYNTH_SORTS: &str =
    "New loot waits here while RynthSort's Auto-sort is on: RynthSort keeps your packs sorted.";

/// Why the world does not let loot be sorted without a click, or `None` when it does.
#[must_use]
pub fn refusal(state: &GameState) -> Option<String> {
    if let Some(why) = state.feature_refusal(FEATURE) {
        return Some(why);
    }
    let policy = &state.world_policy;
    let pk_stop = !policy.pk_automation && state.pk_lite;
    if policy.rule(AutoDomain::Loot) != DomainRule::Allow || pk_stop {
        let mut why = "This server requires a click to move items.".to_owned();
        if let Some(note) = policy
            .notes
            .as_deref()
            .map(str::trim)
            .filter(|n| !n.is_empty())
        {
            why.push(' ');
            why.push_str(note);
        }
        return Some(why);
    }
    None
}

/// The open Sort Into list: the item it is for, and the tile it hangs from.
#[derive(Debug, Clone, PartialEq)]
pub struct SortMenu {
    pub item: Item,
    pub at: Rect,
}

/// What the loot sorter watches between frames.
#[derive(Debug, Default)]
pub struct Sorter {
    /// Every item carried last frame, so an item new to the character is told from one moved
    /// into the main pack from elsewhere.
    carried: BTreeSet<ObjectId>,
    /// New items in the main pack, with when each came.
    pub new_loot: BTreeMap<ObjectId, f64>,
    /// When the player was last busy looting, trading or carrying an item.
    busy_at: f64,
    /// How many of each name were carried last frame, so a stack split in two is not new.
    totals: BTreeMap<String, u32>,
    /// Whether `carried` has been filled since the character came in.
    watching: bool,
    /// The combines sent by last frame, and when the latest was seen to go.
    combines: u32,
    combined_at: Option<f64>,
    /// New items a combine made, which do not wait to settle.
    pub made: BTreeSet<ObjectId>,
    /// Items automation sent out of the main pack, and when: still new loot in a side pack.
    pub moved: BTreeMap<ObjectId, f64>,
}

impl Sorter {
    /// Items automation sent out of the main pack at `now`.
    pub fn note_moved(&mut self, items: &[u32], now: f64) {
        for id in items {
            self.moved.insert(ObjectId(*id), now);
        }
    }
}

/// Every item the character has, and its side packs.
fn carried(state: &GameState) -> BTreeSet<ObjectId> {
    super::marks::carried(state).map(|i| i.id).collect()
}

/// How many of each name the character carries, by lowercase name.
fn totals(state: &GameState) -> BTreeMap<String, u32> {
    let mut totals = BTreeMap::new();
    for it in super::marks::carried(state) {
        *totals.entry(it.name.to_lowercase()).or_insert(0) += it.stack.unwrap_or(1).max(1);
    }
    totals
}

/// Whether the player is busy with something loot sorting waits for.
fn busy(state: &GameState, dragging: bool) -> bool {
    dragging
        || state.loot.is_some()
        || state.looting_all
        || state.trade.is_some()
        || state.teleporting
        || state.targeting
        || state.item_run.is_some()
}

impl Windows {
    /// Whether loot is sorted without a click: the setting is on and the world allows it.
    #[must_use]
    pub fn sorting_loot(&self, state: &GameState) -> bool {
        self.sort_loot && refusal(state).is_none()
    }

    /// One frame of the loot sorter: note the items new to the main pack, and once they have
    /// settled and the player is not busy, send the ones a rule names to their packs as one run.
    /// An item that comes within [`MADE_WINDOW`] of a combine settles in [`MADE_SETTLE`].
    /// `settled` is whether the character's items have had time to come since it came in.
    pub fn follow_sort(
        &mut self,
        state: &GameState,
        now: f64,
        settled: bool,
        dragging: bool,
        out: &mut Outcome,
    ) {
        if !state.in_world || !state.allows_feature(FEATURE) {
            self.sorter = Sorter::default();
            return;
        }
        let now_carried = carried(state);
        let now_totals = totals(state);
        // The count the sorter starts with is not a combine.
        if state.combines != self.sorter.combines && self.sorter.watching {
            self.sorter.combined_at = Some(now);
        }
        self.sorter.combines = state.combines;
        let making = self
            .sorter
            .combined_at
            .is_some_and(|at| now - at <= MADE_WINDOW);
        if settled && self.sorter.watching {
            for it in &state.pack {
                // New to the character, and more of its name than before: not a stack split.
                let name = it.name.to_lowercase();
                let more = now_totals.get(&name) > self.sorter.totals.get(&name);
                if !self.sorter.carried.contains(&it.id) && more {
                    self.sorter.new_loot.insert(it.id, now);
                    if making {
                        self.sorter.made.insert(it.id);
                    }
                }
            }
        }
        self.sorter.watching = settled;
        self.sorter.carried = now_carried;
        self.sorter.totals = now_totals;
        // An item that left the main pack is no longer new, unless automation moved it to a
        // side pack.
        let in_side = |id: &ObjectId| {
            state
                .side_packs
                .iter()
                .any(|(_, items)| items.iter().any(|i| i.id == *id))
        };
        let moved = &self.sorter.moved;
        self.sorter.new_loot.retain(|id, _| {
            state.pack.iter().any(|i| i.id == *id) || (moved.contains_key(id) && in_side(id))
        });
        let new_loot = &self.sorter.new_loot;
        self.sorter.made.retain(|id| new_loot.contains_key(id));
        self.sorter.moved.retain(|id, _| new_loot.contains_key(id));
        if busy(state, dragging) {
            self.sorter.busy_at = now;
        }
        // A stopped macro sorts nothing, nor does this while RynthSort's Auto-sort has the packs;
        // what came in waits.
        let stopped = self.automation.view.run == super::automation::RunState::Paused
            || self.automation.view.auto_sort;
        let quiet = now - self.sorter.busy_at;
        if stopped || !self.sorting_loot(state) || quiet < MADE_SETTLE {
            return;
        }
        let packs: Vec<ObjectId> = state.side_packs.iter().map(|(p, _)| p.id).collect();
        let mut steps = Vec::new();
        let mut done = Vec::new();
        for (id, came) in &self.sorter.new_loot {
            let (settle, rest) = if self.sorter.made.contains(id) {
                (MADE_SETTLE, MADE_SETTLE)
            } else {
                (SETTLE, QUIET)
            };
            if now - came < settle || quiet < rest {
                continue;
            }
            // An item put up for sale waits until it is sold or taken off the list.
            if state
                .shop
                .as_ref()
                .is_some_and(|s| s.sell_list.iter().any(|r| r.item == *id))
            {
                continue;
            }
            // Automation's move out of the main pack is waited for, so the rule's comes last.
            let in_main = state.pack.iter().any(|i| i.id == *id);
            if in_main
                && self
                    .sorter
                    .moved
                    .get(id)
                    .is_some_and(|at| now - at < MOVE_WAIT)
            {
                continue;
            }
            done.push(*id);
            // Packs go only in the main pack.
            let side = state
                .side_packs
                .iter()
                .find_map(|(p, items)| Some((p.id, items.iter().find(|i| i.id == *id)?)));
            let (it, from) = match state.pack.iter().find(|i| i.id == *id) {
                Some(it) => (it, None),
                None => match side {
                    Some((p, it)) => (it, Some(p)),
                    None => continue,
                },
            };
            if it.container {
                continue;
            }
            let mark = self.marks.get(it);
            if let Some(pack) = self
                .sort_rules
                .pack_for(it, mark)
                .filter(|p| packs.contains(p) && from != Some(*p))
            {
                steps.push(ItemStep::Move {
                    item: *id,
                    container: pack,
                });
            }
        }
        // A settled item no rule names stays where it is.
        for id in done {
            self.sorter.new_loot.remove(&id);
            self.sorter.made.remove(&id);
            self.sorter.moved.remove(&id);
        }
        if !steps.is_empty() {
            out.requests.push(UiRequest::ItemRun {
                kind: ItemRunKind::Sort,
                steps,
            });
        }
    }

    /// The run that sends every item in the main pack a rule names to its pack: Sort Now.
    #[must_use]
    pub fn sort_now(&self, state: &GameState) -> Option<UiRequest> {
        let packs: Vec<ObjectId> = state.side_packs.iter().map(|(p, _)| p.id).collect();
        let steps: Vec<ItemStep> = state
            .pack
            .iter()
            .filter(|it| !it.container)
            .filter_map(|it| {
                self.sort_rules
                    .pack_for(it, self.marks.get(it))
                    .filter(|p| packs.contains(p))
                    .map(|container| ItemStep::Move {
                        item: it.id,
                        container,
                    })
            })
            .collect();
        (!steps.is_empty()).then_some(UiRequest::ItemRun {
            kind: ItemRunKind::Sort,
            steps,
        })
    }

    /// How many items in the main pack a rule would send to a pack now.
    #[must_use]
    pub fn sort_waiting(&self, state: &GameState) -> usize {
        match self.sort_now(state) {
            Some(UiRequest::ItemRun { steps, .. }) => steps.len(),
            _ => 0,
        }
    }

    /// The words for what `pack` takes: "all Gems and Prismatic Taper"; `None` with no rules.
    #[must_use]
    pub fn pack_takes(&self, state: &GameState, pack: ObjectId) -> Option<String> {
        if !state.allows_feature(FEATURE) {
            return None;
        }
        let words: Vec<String> = self.sort_rules.of(pack).map(SortRule::words).collect();
        match words.len() {
            0 => None,
            1 => Some(words[0].clone()),
            n => Some(format!(
                "{} and {}",
                words[..n - 1].join(", "),
                words[n - 1]
            )),
        }
    }

    /// The lines a side pack's tooltip adds for its rules.
    #[must_use]
    pub fn pack_rule_lines(&self, state: &GameState, pack: ObjectId) -> Vec<String> {
        self.pack_takes(state, pack).map_or_else(Vec::new, |list| {
            vec![
                format!("New loot sorted here: {list}."),
                "Loot Sorting, under the packs, changes its rules.".to_owned(),
            ]
        })
    }

    /// The mark at the top right of a side pack's tile that has rules: an arrow into a tray.
    pub(super) fn pack_rule_mark(
        &self,
        p: &mut Painter<'_>,
        state: &GameState,
        pack: ObjectId,
        r: Rect,
    ) {
        if !state.allows_feature(FEATURE) || self.sort_rules.of(pack).next().is_none() {
            return;
        }
        let k = p.scale;
        let side = 14.0 * k;
        let at = Rect::new(r.right() - 3.0 * k - side, r.y + 3.0 * k, side, side);
        let edge = k.round().max(1.0);
        crate::ui::hud::glyphs::draw_edged(
            p,
            crate::ui::hud::glyphs::INTO_TRAY,
            at,
            RULED_MARK,
            0xFF00_0000,
            edge,
            true,
        );
    }

    /// The Loot Sorting button at the inventory's foot, under the packs: lit while new loot is
    /// sorted.
    pub(super) fn sort_button(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        r: Rect,
    ) {
        let allowed = state.allows_feature(FEATURE);
        let on = allowed && self.sorting_loot(state);
        let open = self.is_open(super::WindowId::LootSorting);
        if kit::button_lit(p, ctx, r, "", allowed, on || open) {
            self.toggle(super::WindowId::LootSorting, ctx.time);
        }
        kit::glyph_label(
            p,
            ctx,
            r,
            crate::ui::hud::glyphs::SORT_INTO_PACKS,
            "",
            allowed,
            on || open,
        );
        if ctx.input.hover(&r) {
            let lines = state.feature_refusal(FEATURE).map_or_else(
                || {
                    let mut lines =
                        vec!["Moves new loot into your side packs, one item at a time.".to_owned()];
                    lines.extend(
                        [
                            "Each rule sends a kind of item, a name or a Keep or Junk mark to a pack.",
                            "The first rule that fits an item wins.",
                            "Waits until you are done looting and trading, and works in any stance.",
                            "Leaves items you move yourself where you put them.",
                            "Click to see and change the rules.",
                        ]
                        .map(|entry| format!("{}{entry}", kit::TOOLTIP_BULLET)),
                    );
                    lines
                },
                |refused| vec![refused],
            );
            self.tip = Some((
                if on {
                    "Loot Sorting: On"
                } else {
                    "Loot Sorting: Off"
                }
                .into(),
                lines,
            ));
        }
    }

    /// The Sort Into list under an item: each side pack, the one it goes to now ticked, then
    /// Stop Sorting It and Loot Sorting. A pack makes the rule that picks the item send it there,
    /// or a rule for its kind. Making a rule turns loot sorting on.
    pub(super) fn sort_menu_box(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        out: &mut Outcome,
    ) {
        #[derive(Clone, Copy)]
        enum Row {
            Pack(ObjectId),
            Stop,
            Panel,
            None,
        }
        let Some(menu) = self.sort_menu.clone() else {
            return;
        };
        let k = p.scale;
        let item = &menu.item;
        let mark = self.marks.get(item);
        let now = self.sort_rules.pack_for(item, mark);
        let mut rows: Vec<(String, Row)> = state
            .side_packs
            .iter()
            .filter(|(pack, _)| {
                pack.decoration
                    .as_ref()
                    .is_some_and(|d| d.items_capacity > 0)
            })
            .map(|(pack, _)| (self.pack_label(state, pack.id), Row::Pack(pack.id)))
            .collect();
        if rows.is_empty() {
            rows.push(("You have no side pack to sort into.".to_owned(), Row::None));
        }
        if now.is_some() {
            rows.push(("Stop Sorting It".to_owned(), Row::Stop));
        }
        rows.push(("Loot Sorting".to_owned(), Row::Panel));
        let row_h = 26.0 * k;
        let style = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(ctx.colours.edge());
        let gutter = 22.0 * k;
        let w = rows
            .iter()
            .map(|(l, _)| p.measure(&style, l))
            .fold(150.0 * k, f32::max)
            + 24.0 * k
            + gutter;
        #[allow(clippy::cast_precision_loss)]
        let h = row_h * rows.len() as f32 + 6.0 * k;
        let below = menu.at.bottom() + 2.0 * k;
        let y = if below + h <= p.screen.1 {
            below
        } else {
            (menu.at.y - h - 2.0 * k).max(0.0)
        };
        let rect = Rect::new(menu.at.x.min(p.screen.0 - w), y, w, h);
        ctx.input.popup(rect);
        p.fill(rect, 0xFF12_161C);
        kit::plain_ground(p, rect);
        let mut chosen = None;
        for (i, (label, row)) in rows.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let r = Rect::new(
                rect.x + 3.0 * k,
                rect.y + 3.0 * k + i as f32 * row_h,
                w - 6.0 * k,
                row_h,
            );
            if ctx.over(&r) {
                kit::list_highlight(p, r, true);
            }
            if matches!(row, Row::Pack(id) if Some(*id) == now) {
                let side = 14.0 * k;
                super::items::mark_glyph(
                    p,
                    Rect::new(r.x + 6.0 * k, r.y + (r.h - side) / 2.0, side, side),
                    Mark::Keep,
                );
            }
            p.text_in(&style, r.offset(8.0 * k + gutter, 0.0), Align::Left, label);
            if ctx.input.clicked(&r) {
                chosen = Some(*row);
            }
        }
        if let Some(row) = chosen {
            self.sort_menu = None;
            match row {
                Row::Pack(pack) => {
                    self.sort_rules.send_to(item, mark, pack);
                    if !self.sort_loot {
                        out.settings.push(("sort-loot".into(), "true".into()));
                    }
                }
                Row::Stop => self.sort_rules.stop(item, mark),
                Row::Panel => self.open(super::WindowId::LootSorting, ctx.time),
                Row::None => {}
            }
        } else if self.press_at.is_some_and(|(px, py)| !rect.contains(px, py))
            || ctx.input.pad.close.is_some()
        {
            self.sort_menu = None;
        } else if ctx.input.hover(&rect) && (ctx.input.pressed[0] || ctx.input.pressed[1]) {
            ctx.input.captured = true;
        }
    }

    /// The rule the pointer rested on in the Loot Sorting panel last frame.
    fn lit_rule(&self) -> Option<&SortRule> {
        self.sort_lit.and_then(|i| self.sort_rules.rules.get(i))
    }

    /// Whether `item` in the main pack is one the rule the pointer rests on would move.
    #[must_use]
    pub(super) fn sort_lights(&self, state: &GameState, item: &Item) -> bool {
        self.lit_rule().is_some_and(|r| {
            r.pack.0 != 0
                && state.pack.iter().any(|i| i.id == item.id)
                && self.sort_rules.rule_for(item, self.marks.get(item)) == self.sort_lit
        })
    }

    /// Whether `pack` is where the rule the pointer rests on sends items.
    #[must_use]
    pub(super) fn sort_lights_pack(&self, pack: ObjectId) -> bool {
        self.lit_rule().is_some_and(|r| r.pack == pack)
    }

    /// The Loot Sorting window's body `panel`: the switch, every rule in order (what it picks and
    /// the pack it sends it to) in a list that scrolls, Add Rule, and Sort Now with how many items
    /// it would move.
    pub(super) fn loot_sorting_window(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        panel: Rect,
        out: &mut Outcome,
    ) {
        // The rule the pointer rests on this frame; the inventory draws its outlines next frame.
        self.sort_lit = None;
        if !state.allows_feature(FEATURE) {
            self.close(super::WindowId::LootSorting);
            return;
        }
        self.sort_files(state, ctx.time);
        let k = p.scale;
        let row_h = 32.0 * k;
        let w = panel.w;
        let n = self.sort_rules.rules.len();
        let body = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(ctx.colours.edge());
        let small = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        // The switch, greyed with the world's reason where it does not let items move.
        let switch = Rect::new(
            panel.x + 12.0 * k,
            panel.y + 8.0 * k,
            w - 24.0 * k,
            24.0 * k,
        );
        let label = "Sort new loot into packs";
        if let Some(why) = refusal(state) {
            kit::check_row_greyed(p, switch, false, &small, label);
            if ctx.input.hover(&switch) {
                self.tip = Some(("Loot Sorting".into(), vec![why]));
            }
        } else {
            if let Some(on) = kit::check_row(p, ctx, switch, self.sort_loot, &body, label) {
                out.settings
                    .push(("sort-loot".into(), if on { "true" } else { "false" }.into()));
            }
            if self.automation.view.auto_sort && ctx.input.hover(&switch) {
                self.tip = Some(("Loot Sorting".into(), vec![RYNTH_SORTS.into()]));
            }
        }
        p.text(
            &small,
            panel.x + 12.0 * k,
            panel.y + 42.0 * k,
            "When an item is",
        );
        p.text(
            &small,
            panel.x + 256.0 * k,
            panel.y + 42.0 * k,
            "it goes to",
        );
        // The rules, scrolling where there are more than fit.
        let area = Rect::new(
            panel.x,
            panel.y + 62.0 * k,
            w,
            panel.bottom() - 108.0 * k - (panel.y + 62.0 * k),
        );
        #[allow(clippy::cast_precision_loss)]
        let content = row_h * n as f32 + 6.0 * k;
        let packs: Vec<(ObjectId, String)> = state
            .side_packs
            .iter()
            .filter(|(pack, _)| {
                pack.decoration
                    .as_ref()
                    .is_some_and(|d| d.items_capacity > 0)
            })
            .map(|(pack, _)| (pack.id, self.pack_label(state, pack.id)))
            .collect();
        // Rule `i`'s boxes with the rules scrolled to `offset`: its kind of rule, what it picks and
        // its pack.
        let boxes_at = |offset: f32, i: usize| {
            #[allow(clippy::cast_precision_loss)]
            let y = area.y + 3.0 * k - offset + i as f32 * row_h;
            let attr_r = Rect::new(panel.x + 12.0 * k, y, 88.0 * k, 26.0 * k);
            let value_r = Rect::new(attr_r.right() + 6.0 * k, y, 124.0 * k, 26.0 * k);
            (
                attr_r,
                value_r,
                Rect::new(panel.x + 256.0 * k, y, 128.0 * k, 26.0 * k),
            )
        };
        let shown = |r: Rect| r.bottom() + 3.0 * k >= area.y && r.y - 3.0 * k <= area.bottom();
        // The open list, where it was drawn last frame, takes the presses and the wheel over it
        // before the rules scroll or draw; a press off it only closes it. A list scrolled out of
        // sight is not drawn, so it covers nothing.
        let occluders = ctx.input.occluders.len();
        if let Some(list) = self.sort_list.filter(|l| {
            let (SortList::Attr(i) | SortList::Value(i) | SortList::Pack(i)) = *l;
            i < n && shown(boxes_at(self.sort_scroll, i).0)
        }) {
            let boxes = |i| boxes_at(self.sort_scroll, i);
            let (anchor, count) = match list {
                SortList::Attr(i) => (boxes(i).0, 4),
                SortList::Value(i) => (
                    boxes(i).1,
                    match self.sort_rules.rules.get(i).map(|r| &r.by) {
                        Some(SortBy::Mark(_)) => 2,
                        _ => KINDS.len(),
                    },
                ),
                SortList::Pack(i) => (boxes(i).2, packs.len()),
            };
            if kit::dropdown_dismissed(p, ctx, anchor, count) {
                self.sort_list = None;
            } else {
                ctx.input
                    .occluders
                    .push(kit::dropdown_list_rect(p, anchor, count));
            }
        }
        let offset = kit::scroll(p, ctx, area, content, &mut self.sort_scroll);
        if n == 0 {
            p.text(
                &body,
                panel.x + 12.0 * k,
                area.y + 4.0 * k,
                "No rules yet. Add one, or use Sort Into in an item's menu.",
            );
        }
        p.list.push_clip(area);
        let mut lists: Vec<(SortList, Rect)> = Vec::new();
        let mut remove = None;
        let mut raise = None;
        let open = self.sort_list;
        let boxes = |i| boxes_at(offset, i);
        for i in 0..n {
            let (attr_r, value_r, pack_r) = boxes(i);
            let y = attr_r.y;
            let rule = self.sort_rules.rules[i].clone();
            let row = Rect::new(panel.x + 6.0 * k, y - 3.0 * k, w - 24.0 * k, row_h);
            if !shown(attr_r) {
                ctx.input.nav.note_hidden(row);
                continue;
            }
            if open.is_none() && ctx.input.hover(&row) {
                self.sort_lit = Some(i);
                kit::list_highlight(p, row, true);
            }
            let up_r = Rect::new(pack_r.right() + 8.0 * k, y, 34.0 * k, 26.0 * k);
            let gone_r = Rect::new(up_r.right() + 6.0 * k, y, 26.0 * k, 26.0 * k);
            p.text(&small, value_r.right() + 7.0 * k, y + 5.0 * k, "to");
            let attr = ["Kind", "Name", "Name Has", "Mark"][rule.by.attr()];
            if kit::dropdown_box(p, ctx, attr_r, attr, open == Some(SortList::Attr(i)), true) {
                self.sort_list = (open != Some(SortList::Attr(i))).then_some(SortList::Attr(i));
            }
            lists.push((SortList::Attr(i), attr_r));
            match &rule.by {
                SortBy::Kind(_) | SortBy::Bits(_) => {
                    let name = kind_label(&rule.by);
                    if kit::dropdown_box(
                        p,
                        ctx,
                        value_r,
                        &name,
                        open == Some(SortList::Value(i)),
                        true,
                    ) {
                        self.sort_list =
                            (open != Some(SortList::Value(i))).then_some(SortList::Value(i));
                    }
                    lists.push((SortList::Value(i), value_r));
                }
                SortBy::Mark(m) => {
                    if kit::dropdown_box(
                        p,
                        ctx,
                        value_r,
                        m.name(),
                        open == Some(SortList::Value(i)),
                        true,
                    ) {
                        self.sort_list =
                            (open != Some(SortList::Value(i))).then_some(SortList::Value(i));
                    }
                    lists.push((SortList::Value(i), value_r));
                    let side = 14.0 * k;
                    super::items::mark_glyph(
                        p,
                        Rect::new(
                            value_r.right() - 30.0 * k - side,
                            value_r.y + 6.0 * k,
                            side,
                            side,
                        ),
                        *m,
                    );
                }
                SortBy::Name(name) | SortBy::Has(name) => {
                    let mut text = name.clone();
                    kit::text_box(
                        p,
                        ctx,
                        value_r,
                        &mut text,
                        &mut self.typing_field,
                        SORT_NAME_FIELD + u32::try_from(i).unwrap_or(0),
                    );
                    if text != *name {
                        self.sort_rules.replace(
                            i,
                            SortRule {
                                pack: rule.pack,
                                by: if matches!(rule.by, SortBy::Has(_)) {
                                    SortBy::Has(text)
                                } else {
                                    SortBy::Name(text)
                                },
                            },
                        );
                    }
                }
            }
            let pack_label = if rule.pack.0 == 0 {
                "Choose".to_owned()
            } else if packs.iter().any(|(id, _)| *id == rule.pack) {
                self.pack_label(state, rule.pack)
            } else {
                "Missing".to_owned()
            };
            if kit::dropdown_box(
                p,
                ctx,
                pack_r,
                &pack_label,
                open == Some(SortList::Pack(i)),
                true,
            ) {
                self.sort_list = (open != Some(SortList::Pack(i))).then_some(SortList::Pack(i));
            }
            lists.push((SortList::Pack(i), pack_r));
            if rule.pack.0 != 0
                && !packs.iter().any(|(id, _)| *id == rule.pack)
                && ctx.input.hover(&pack_r)
            {
                self.tip = Some((
                    "Missing".into(),
                    vec!["The pack this rule fills is not with you. The rule works again when it is.".into()],
                ));
            }
            if kit::button(p, ctx, up_r, "", i > 0) {
                raise = Some(i);
            }
            let side = 12.0 * k;
            let fade = p.fade;
            if i == 0 {
                p.fade *= 0.4;
            }
            crate::ui::hud::glyphs::draw(
                p,
                crate::ui::hud::glyphs::UP_ARROW,
                Rect::new(
                    up_r.x + (up_r.w - side) / 2.0,
                    up_r.y + (up_r.h - side) / 2.0,
                    side,
                    side,
                ),
                0xFFEF_E6D2,
                0xFF00_0000,
            );
            p.fade = fade;
            if i > 0 && ctx.input.hover(&up_r) {
                self.tip = Some((
                    "Move Up".into(),
                    vec!["The first rule that fits an item wins.".into()],
                ));
            }
            if kit::button(p, ctx, gone_r, "x", true) {
                remove = Some(i);
            }
        }
        p.list.pop_clip();
        let y = panel.bottom() - 96.0 * k;
        if kit::button(
            p,
            ctx,
            Rect::new(panel.x + 12.0 * k, y, 110.0 * k, 28.0 * k),
            "Add Rule",
            true,
        ) {
            self.sort_rules.add(SortRule {
                pack: ObjectId(0),
                by: KINDS[0].by(),
            });
        }
        let files = Rect::new(panel.right() - 182.0 * k, y, 170.0 * k, 28.0 * k);
        match self.exchange.buttons(p, ctx, files) {
            file_exchange::Click::Import => self
                .exchange
                .requests
                .push(FileRequest::Import(Subject::Sort, &["json"])),
            file_exchange::Click::Export => {
                let got = crate::interchange::sort_rules::export(
                    &self.sort_rules.rules,
                    &self.numbered_packs(state),
                );
                let r = &got.report;
                let name = if state.name.is_empty() {
                    "rules.json".to_owned()
                } else {
                    format!("{}.json", state.name)
                };
                self.exchange.requests.push(FileRequest::Export {
                    subject: Subject::Sort,
                    text: got.text,
                    name,
                    done: file_exchange::exported(
                        r.kept + r.changed.len(),
                        r.skipped.len(),
                        "rules",
                    ),
                });
            }
            file_exchange::Click::None => {}
        }
        let waiting = self.sort_waiting(state);
        let note = match waiting {
            0 => "No items in the main pack fit a rule.".to_owned(),
            1 => "1 item in the main pack fits a rule.".to_owned(),
            n => format!("{n} items in the main pack fit a rule."),
        };
        let foot = panel.bottom() - 44.0 * k;
        let note = self
            .exchange
            .note(Subject::Sort, ctx.time)
            .map_or(note, str::to_owned);
        let note = p.fit(&small, &note, panel.w - 146.0 * k);
        p.text(&small, panel.x + 12.0 * k, foot + 7.0 * k, &note);
        if kit::button(
            p,
            ctx,
            Rect::new(panel.right() - 122.0 * k, foot, 110.0 * k, 28.0 * k),
            "Sort Now",
            waiting > 0,
        ) {
            out.requests.extend(self.sort_now(state));
        }
        let _ = &body;
        if let Some(i) = remove {
            self.sort_rules.remove(i);
            self.sort_list = None;
        }
        if let Some(i) = raise {
            self.sort_rules.raise(i);
            self.sort_list = None;
        }
        ctx.input.occluders.truncate(occluders);
        // The open list, over the rows below it.
        if let Some((list, anchor)) = lists
            .iter()
            .find(|(l, _)| Some(*l) == self.sort_list)
            .copied()
        {
            let i = match list {
                SortList::Attr(i) | SortList::Value(i) | SortList::Pack(i) => i,
            };
            let Some(rule) = self.sort_rules.rules.get(i).cloned() else {
                self.sort_list = None;
                return;
            };
            let names: Vec<String> = match list {
                SortList::Attr(_) => vec![
                    "Kind".into(),
                    "Name".into(),
                    "Name Has".into(),
                    "Mark".into(),
                ],
                SortList::Value(_) => match rule.by {
                    SortBy::Mark(_) => vec!["Keep".into(), "Junk".into()],
                    _ => KINDS.iter().map(|k| k.name.to_owned()).collect(),
                },
                SortList::Pack(_) => packs.iter().map(|(_, l)| l.clone()).collect(),
            };
            let at = match (list, &rule.by) {
                (SortList::Attr(_), by) => by.attr(),
                (SortList::Value(_), SortBy::Mark(m)) => usize::from(*m == Mark::Junk),
                (SortList::Value(_), by) => KINDS.iter().position(|k| &k.by() == by).unwrap_or(0),
                (SortList::Pack(_), _) => packs
                    .iter()
                    .position(|(id, _)| *id == rule.pack)
                    .unwrap_or(0),
            };
            let refs: Vec<&str> = names.iter().map(String::as_str).collect();
            if refs.is_empty() {
                self.sort_list = None;
            } else if let Some(c) =
                kit::dropdown_list(p, ctx, anchor, &refs, at, &mut self.sort_list_top)
            {
                let by = match list {
                    SortList::Attr(_) => match c {
                        0 => KINDS[0].by(),
                        1 => SortBy::Name(String::new()),
                        2 => SortBy::Has(String::new()),
                        _ => SortBy::Mark(Mark::Junk),
                    },
                    SortList::Value(_) => match rule.by {
                        SortBy::Mark(_) => {
                            SortBy::Mark(if c == 1 { Mark::Junk } else { Mark::Keep })
                        }
                        _ => KINDS[c].by(),
                    },
                    SortList::Pack(_) => rule.by.clone(),
                };
                let pack = match list {
                    SortList::Pack(_) => packs[c].0,
                    _ => rule.pack,
                };
                // A new kind of rule keeps its place; the same kind keeps what it picked.
                let same = by.attr() == rule.by.attr() && matches!(list, SortList::Attr(_));
                self.sort_rules.replace(
                    i,
                    SortRule {
                        pack,
                        by: if same { rule.by } else { by },
                    },
                );
                if pack.0 != 0 && !self.sort_loot {
                    out.settings.push(("sort-loot".into(), "true".into()));
                }
                self.sort_list = None;
            } else if kit::dropdown_dismissed(p, ctx, anchor, refs.len()) {
                self.sort_list = None;
            }
        }
        if ctx.input.hover(&panel) && (ctx.input.pressed[0] || ctx.input.pressed[1]) {
            ctx.input.captured = true;
        }
    }
}

impl Windows {
    /// A sort rules file the host read for Loot Sorting, added to the rules, and a save's result.
    fn sort_files(&mut self, state: &GameState, now: f64) {
        self.exchange.follow_save(Subject::Sort, now);
        let Some(read) = self.exchange.take_reply(Subject::Sort) else {
            return;
        };
        let line = match read.and_then(|text| {
            crate::interchange::sort_rules::import(&text, &self.numbered_packs(state))
        }) {
            Ok(got) => {
                let r = &got.report;
                let line =
                    file_exchange::imported(r.kept + r.changed.len(), r.skipped.len(), "rules");
                let new: Vec<SortRule> = got
                    .rules
                    .into_iter()
                    .filter(|n| !self.sort_rules.rules.contains(n))
                    .collect();
                if new.is_empty() {
                    "Those rules are here already.".to_owned()
                } else {
                    self.sort_rules.extend(new);
                    line
                }
            }
            Err(why) => why,
        };
        self.exchange.tell(Subject::Sort, line, now);
    }

    /// The character's side packs that hold items, top first: what sort rules files' pack numbers count.
    fn numbered_packs(&self, state: &GameState) -> Vec<ObjectId> {
        state
            .side_packs
            .iter()
            .filter(|(pack, _)| {
                pack.decoration
                    .as_ref()
                    .is_some_and(|d| d.items_capacity > 0)
            })
            .map(|(pack, _)| pack.id)
            .collect()
    }
}

/// The Loot Sorting panel's open list: a rule's kind of rule, what it picks, or its pack.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortList {
    Attr(usize),
    Value(usize),
    Pack(usize),
}

/// The keyboard focus id of the panel's first Name box; the rest follow it, in a range of their
/// own so no number of rules reaches another box's id.
pub const SORT_NAME_FIELD: u32 = 0x0C4A_7300;

#[cfg(test)]
mod tests {
    use super::*;
    use pyreal_client_contract::view::SlotDecoration;

    fn thing(name: &str, obj_type: u32) -> Item {
        Item {
            name: name.into(),
            decoration: Some(SlotDecoration {
                obj_type,
                ..SlotDecoration::default()
            }),
            ..Item::default()
        }
    }

    #[test]
    fn the_first_rule_that_fits_wins_and_can_be_moved_up() {
        let mut rules = SortRules::default();
        rules.set(ObjectId(2), SortBy::Kind(t::GEM));
        rules.set(ObjectId(3), SortBy::Name("ruby".into()));
        assert_eq!(
            rules.pack_for(&thing("Ruby", t::GEM), None),
            Some(ObjectId(2))
        );
        rules.raise(1);
        assert_eq!(
            rules.pack_for(&thing("Ruby", t::GEM), None),
            Some(ObjectId(3))
        );
        assert_eq!(
            rules.pack_for(&thing("Sapphire", t::GEM), None),
            Some(ObjectId(2))
        );
        assert_eq!(rules.pack_for(&thing("Bread", t::FOOD), None), None);
        // A Junk mark rule picks marked items only, and a rule with no pack picks nothing.
        rules.add(SortRule {
            pack: ObjectId(5),
            by: SortBy::Mark(Mark::Junk),
        });
        rules.add(SortRule {
            pack: ObjectId(0),
            by: SortBy::Kind(t::FOOD),
        });
        assert_eq!(
            rules.pack_for(&thing("Bread", t::FOOD), Some(Mark::Junk)),
            Some(ObjectId(5))
        );
        assert_eq!(rules.pack_for(&thing("Bread", t::FOOD), None), None);
    }

    #[test]
    fn sort_now_leaves_side_packs_in_the_main_pack() {
        let mut w = crate::ui::panels::Windows::default();
        w.sort_rules.set(ObjectId(2), SortBy::Has("sack".into()));
        let sack = |id| Item {
            id: ObjectId(id),
            container: true,
            ..thing("Sack", t::CONTAINER)
        };
        let state = GameState {
            pack: vec![
                sack(3),
                Item {
                    id: ObjectId(4),
                    ..thing("Sackcloth", t::MISC)
                },
            ],
            side_packs: vec![(sack(2), Vec::new()), (sack(3), Vec::new())],
            ..GameState::default()
        };
        assert_eq!(w.sort_waiting(&state), 1);
    }

    #[test]
    fn a_rule_with_no_pack_lights_nothing() {
        let mut w = crate::ui::panels::Windows::default();
        w.sort_rules.add(SortRule {
            pack: ObjectId(0),
            by: SortBy::Kind(t::GEM),
        });
        w.sort_lit = Some(0);
        let bread = Item {
            id: ObjectId(9),
            ..thing("Bread", t::FOOD)
        };
        let state = GameState {
            pack: vec![bread.clone()],
            ..GameState::default()
        };
        assert!(!w.sort_lights(&state, &bread));
    }

    #[test]
    fn sort_into_moves_the_rule_that_picks_the_item_or_adds_one_for_its_kind() {
        let mut rules = SortRules::default();
        rules.send_to(&thing("Ruby", t::GEM), None, ObjectId(2));
        assert_eq!(
            rules.rules,
            [SortRule {
                pack: ObjectId(2),
                by: SortBy::Kind(t::GEM)
            }]
        );
        // A sapphire is picked by the gem rule, which goes with it.
        rules.send_to(&thing("Sapphire", t::GEM), None, ObjectId(3));
        assert_eq!(rules.rules.len(), 1);
        assert_eq!(
            rules.pack_for(&thing("Ruby", t::GEM), None),
            Some(ObjectId(3))
        );
        rules.stop(&thing("Ruby", t::GEM), None);
        assert!(rules.rules.is_empty());
    }

    #[test]
    fn the_rules_are_kept_as_text_and_read_back() {
        let rules = vec![
            SortRule {
                pack: ObjectId(0x8000_0205),
                by: SortBy::Kind(t::TINKERING_MATERIAL),
            },
            SortRule {
                pack: ObjectId(0x8000_0206),
                by: SortBy::Name("Prismatic Taper".into()),
            },
            SortRule {
                pack: ObjectId(0x8000_0207),
                by: SortBy::Mark(Mark::Junk),
            },
        ];
        let text = to_text(&rules);
        assert_eq!(parse(&text), rules);
        let unnamed = vec![SortRule {
            pack: ObjectId(2),
            by: SortBy::Name(String::new()),
        }];
        assert_eq!(parse(&to_text(&unnamed)), unnamed);
        assert!(text.ends_with("80000207 mark junk\n"), "{text}");
        assert_eq!(rules[0].words(), "all Salvage");
    }
}
