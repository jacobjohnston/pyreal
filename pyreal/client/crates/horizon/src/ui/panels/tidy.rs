//! Tidy Pack: one pack's part stacks joined, then its items put in order by kind and then name,
//! sent as an item run one step at a time that Stop halts.
//!
//! One pack at a time, the one the inventory shows. While loot sorting is on, the items there a
//! sorting rule sends to another side pack go to it first; nothing else leaves the pack. Junk items go together at the end of the pack; a Keep
//! item sorts with its kind. A stack joins only stacks with the same mark, so no mark is lost.
//! The run stops when the inventory closes or another pack is opened.

use pyreal_client_contract::view::{ItemRunKind, ItemStep};
use pyreal_client_contract::UiRequest;
use pyreal_primitives::ObjectId;
use pyreal_rules::weenie::item_type as t;

use super::marks::Mark;
use super::{WindowId, Windows};
use crate::draw::Rect;
use crate::ui::game::{GameState, Item};
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::Painter;
use crate::ui::Outcome;

/// The key a world's policy turns Tidy Pack off by.
pub const FEATURE: &str = "tidy_pack";

/// The kinds in the order a tidy puts them, by the item types each covers; anything else after.
const ORDER: &[u32] = &[
    t::MELEE_WEAPON,
    t::MISSILE_WEAPON,
    t::CASTER,
    t::ARMOR,
    t::CLOTHING,
    t::JEWELRY,
    t::FOOD,
    t::MANASTONE,
    t::SPELL_COMPONENTS,
    t::GEM,
    t::TINKERING_MATERIAL,
    t::TINKERING_TOOL,
    t::KEY,
    t::WRITABLE,
    t::MONEY | t::PROMISSORY_NOTE,
];

/// Where items of `obj_type` stand in [`ORDER`].
fn kind_rank(obj_type: u32) -> usize {
    ORDER
        .iter()
        .position(|m| obj_type & m != 0)
        .unwrap_or(ORDER.len())
}

/// A stack in a tidy's plan: its size, its place in the pack and its id.
type Stack = (u32, usize, ObjectId);

/// The stacks of one class and mark.
type Group = ((u32, Option<Mark>), Vec<Stack>);

/// Whether a tidy moves `item`: loose in the pack, not worn and not a pack itself.
const fn tidied(item: &Item) -> bool {
    item.worn == 0 && !item.container
}

/// The steps that tidy `pack`, whose loose items are `items` in their order there: first each
/// part stack poured into the larger stacks of its class and mark, smallest first, then every
/// item put in order from the first place. A step the game makes needless (a stack already full,
/// one merged away, an item already in its place) is passed over without a message.
#[must_use]
pub fn plan(pack: ObjectId, items: &[Item], mark: impl Fn(&Item) -> Option<Mark>) -> Vec<ItemStep> {
    let mut steps = Vec::new();
    // Stacks of a class and mark, largest first, so the largest fill up.
    let mut groups: Vec<Group> = Vec::new();
    for (i, it) in items.iter().enumerate() {
        let Some(n) = it.stack.filter(|_| tidied(it)) else {
            continue;
        };
        let key = (it.wcid, mark(it));
        match groups.iter_mut().find(|(k, _)| *k == key) {
            Some((_, g)) => g.push((n, i, it.id)),
            None => groups.push((key, vec![(n, i, it.id)])),
        }
    }
    for (_, g) in &mut groups {
        g.sort_by_key(|&(n, i, _)| (std::cmp::Reverse(n), i));
        for from in (1..g.len()).rev() {
            for into in 0..from {
                steps.push(ItemStep::Merge {
                    item: g[from].2,
                    into: g[into].2,
                });
            }
        }
    }
    let mut order: Vec<(usize, &Item)> = items
        .iter()
        .enumerate()
        .filter(|(_, it)| tidied(it))
        .collect();
    order.sort_by_cached_key(|&(i, it)| {
        (
            mark(it) == Some(Mark::Junk),
            kind_rank(it.decoration.as_ref().map_or(0, |d| d.obj_type)),
            it.name.to_lowercase(),
            it.wcid,
            std::cmp::Reverse(it.stack.unwrap_or(1)),
            i,
        )
    });
    steps.extend(order.into_iter().map(|(_, it)| ItemStep::Arrange {
        item: it.id,
        container: pack,
    }));
    steps
}

/// Whether a tidy is going.
#[must_use]
pub fn tidying(state: &GameState) -> bool {
    state.item_run.is_some_and(|r| r.kind == ItemRunKind::Tidy)
}

impl Windows {
    /// The pack at `index` in the inventory's column, 0 the main pack.
    pub(super) fn pack_at(state: &GameState, index: usize) -> Option<ObjectId> {
        if index == 0 {
            state.player_id
        } else {
            state.side_packs.get(index - 1).map(|(p, _)| p.id)
        }
    }

    /// Where the pack `id` stands in the inventory's column; the main pack is the character.
    pub(super) fn pack_index(state: &GameState, id: ObjectId) -> Option<usize> {
        if state.player_id == Some(id) || state.main_pack.as_ref().is_some_and(|m| m.id == id) {
            return Some(0);
        }
        state
            .side_packs
            .iter()
            .position(|(p, _)| p.id == id)
            .map(|i| i + 1)
    }

    /// What a Tidy button, menu row or key asks for the pack at `index`: a tidy of it, or the
    /// end of the one going. `None` while it cannot start.
    #[must_use]
    pub fn tidy_request(&self, state: &GameState, index: usize) -> Option<UiRequest> {
        if tidying(state) {
            return Some(UiRequest::StopItemRun);
        }
        if !state.allows_feature(FEATURE) || state.looting_all || state.item_run.is_some() {
            return None;
        }
        let pack = Self::pack_at(state, index)?;
        let (items, _) = self.bag(state, index);
        let mut steps = self.ruled_moves(state, pack, items);
        let staying: Vec<Item> = items
            .iter()
            .filter(|it| !steps.iter().any(|s| s.item() == it.id))
            .cloned()
            .collect();
        steps.extend(plan(pack, &staying, |i| self.marks.get(i)));
        (!steps.is_empty()).then_some(UiRequest::ItemRun {
            kind: ItemRunKind::Tidy,
            steps,
        })
    }

    /// While loot sorting is on, a move for each loose item in `pack` that a rule sends to
    /// another side pack.
    fn ruled_moves(&self, state: &GameState, pack: ObjectId, items: &[Item]) -> Vec<ItemStep> {
        if !self.sort_loot || !state.allows_feature(super::sort::FEATURE) {
            return Vec::new();
        }
        items
            .iter()
            .filter(|it| tidied(it))
            .filter_map(|it| {
                let to = self.sort_rules.pack_for(it, self.marks.get(it))?;
                let known = state.side_packs.iter().any(|(p, _)| p.id == to);
                (known && to != pack).then_some(ItemStep::Move {
                    item: it.id,
                    container: to,
                })
            })
            .collect()
    }

    /// Whether the broom and its key are RynthSort's: chosen in the options, RynthSuite on, and
    /// the world allows it. A tidy already going is still the broom's to stop.
    fn rynth_sorts_bags(&self, state: &GameState) -> bool {
        self.rynthsort_bags
            && self.rynthsuite
            && state.allows_feature(super::sort::FEATURE)
            && !tidying(state)
    }

    /// Tidy the pack at `index`, showing it, or stop the tidy going.
    pub fn tidy(&mut self, state: &GameState, index: usize, out: &mut Outcome) {
        let Some(request) = self.tidy_request(state, index) else {
            return;
        };
        if matches!(request, UiRequest::ItemRun { .. }) {
            self.inventory_bag = index;
            self.tidying = Self::pack_at(state, index).map(|p| (p, false));
        } else {
            self.tidying = None;
        }
        out.requests.push(request);
    }

    /// The Tidy Pack key: the pack the inventory shows, opening it first when it is shut.
    pub fn tidy_key(&mut self, state: &GameState, now: f64, out: &mut Outcome) {
        if self.rynth_sorts_bags(state) {
            out.chat.push(RYNTHSORT_NOW.to_owned());
            return;
        }
        if !tidying(state) && !self.is_open(WindowId::Inventory) {
            self.open(WindowId::Inventory, now);
        }
        self.tidy(state, self.inventory_bag, out);
    }

    /// A tidy stops when the inventory closes or shows another pack.
    pub(super) fn follow_tidy(&mut self, state: &GameState, out: &mut Outcome) {
        let Some((pack, _)) = self.tidying else {
            return;
        };
        if !tidying(state) {
            // Ended, or not begun yet: the game starts it a frame after it is asked for.
            if self.tidying.is_some_and(|(_, seen)| seen) {
                self.tidying = None;
            }
            return;
        }
        self.tidying = Some((pack, true));
        let shown = self.is_open(WindowId::Inventory)
            && Self::pack_at(state, self.inventory_bag) == Some(pack);
        if !shown {
            out.requests.push(UiRequest::StopItemRun);
            self.tidying = None;
        }
    }

    /// The Tidy button at the inventory's head: a broom, a stop square while a tidy goes. Drawn only where the world allows it; answers whether it was.
    pub(super) fn tidy_button(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        r: Rect,
        out: &mut Outcome,
    ) -> bool {
        if self.rynth_sorts_bags(state) {
            self.rynthsort_broom(p, ctx, state, r, out);
            return true;
        }
        if !state.allows_feature(FEATURE) {
            return false;
        }
        let going = tidying(state);
        let enabled = self.tidy_request(state, self.inventory_bag).is_some();
        // A broom, lit gold as a stop square while a tidy goes.
        if kit::button_lit(p, ctx, r, "", enabled, going) {
            self.tidy(state, self.inventory_bag, out);
        }
        let glyph = if going {
            crate::ui::hud::glyphs::STOP
        } else {
            crate::ui::hud::glyphs::BROOM
        };
        kit::glyph_label(p, ctx, r, glyph, "", enabled, going);
        if ctx.input.hover(&r) {
            let lines = if going {
                vec!["Stops tidying this pack.".into()]
            } else {
                let mut lines = tip_lines();
                lines.extend(key_line(state));
                lines
            };
            self.tip = Some(("Tidy Pack".into(), lines));
        }
        true
    }

    /// The broom while it is RynthSort's, lit while RynthSort moves items: a click sorts now, a
    /// right-click opens or closes RynthSort's window.
    fn rynthsort_broom(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        r: Rect,
        out: &mut Outcome,
    ) {
        let going = self.automation.view.sort_moving;
        if kit::button_lit(p, ctx, r, "", true, going) {
            out.chat.push(RYNTHSORT_NOW.to_owned());
        }
        if ctx.input.right_clicked(&r) {
            self.toggle(WindowId::RynthSort, ctx.time);
        }
        let broom = crate::ui::hud::glyphs::BROOM;
        kit::glyph_label(p, ctx, r, broom, "", true, going);
        if ctx.input.hover(&r) {
            let mut lines = vec!["Sorts all your packs by RynthSort's rules.".to_owned()];
            if going {
                lines.push("Moving items now.".to_owned());
            }
            lines.push("Right-click: RynthSort's window.".to_owned());
            lines.extend(key_line(state));
            self.tip = Some(("RynthSort".into(), lines));
        }
    }
}

/// RynthSort's own word for sorting every pack.
const RYNTHSORT_NOW: &str = "/rsort now";

/// The key that does what the broom does, when one is bound.
fn key_line(state: &GameState) -> Option<String> {
    let tidy = pyreal_client_contract::actions::pyreal::TIDY_PACK.0;
    crate::ui::hud::bound_key(state.key_bindings.as_ref(), tidy)
        .map(|key| format!("{key} does the same."))
}

/// What the Tidy button's tooltip says it does, a line and then a list.
#[must_use]
pub fn tip_lines() -> Vec<String> {
    let mut lines = vec!["Tidies the pack you have open, one item at a time.".to_owned()];
    lines.extend(
        [
            "Joins part stacks of the same item.",
            "Sorts the items by kind and then by name.",
            "Puts items marked Junk together at the end.",
            "Sends the items a Loot Sorting rule names to their packs first.",
            "Leaves worn items alone.",
            "Stops if you go into combat, close the inventory or open another pack.",
        ]
        .map(|entry| format!("{}{entry}", kit::TOOLTIP_BULLET)),
    );
    lines
}

impl Windows {
    /// The marks of the items carried, for the engine, always: AutoVendor and AutoTrade read them
    /// too. While Auto-Loot or Auto-Sell is on, a tidy of the main pack when Auto-Loot asks for
    /// one (with the inventory shut or open).
    pub(super) fn follow_auto_loot(&mut self, state: &GameState, out: &mut Outcome) {
        use pyreal_plugin_api::BotFeature;
        if !self.to_junk.is_empty() {
            let ids = std::mem::take(&mut self.to_junk);
            let unmarked: Vec<Item> = super::marks::carried(state)
                .filter(|it| ids.contains(&it.id.0) && self.marks.get(it).is_none())
                .cloned()
                .collect();
            self.marks
                .set_all(&unmarked, Some(super::marks::Mark::Junk));
        }
        let marks: std::collections::BTreeMap<u32, super::marks::Mark> =
            super::marks::carried(state)
                .filter_map(|it| self.marks.get(it).map(|m| (it.id.0, m)))
                .collect();
        if marks != self.automation_marks.1 {
            self.automation_marks.0 += 1;
            self.automation_marks.1 = marks;
        }
        let on = |f| self.automation.view.features.get(&f).is_some_and(|v| v.on);
        if !on(BotFeature::Loot) && !on(BotFeature::VendorTrip) {
            self.auto_tidy = false;
            return;
        }
        if self.auto_tidy && !tidying(state) && state.item_run.is_none() && !state.looting_all {
            self.auto_tidy = false;
            if let Some(r @ UiRequest::ItemRun { .. }) = self.tidy_request(state, 0) {
                out.requests.push(r);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pyreal_client_contract::view::SlotDecoration;

    const PACK: ObjectId = ObjectId(0x5000_0001);

    fn item(id: u32, name: &str, obj_type: u32, wcid: u32, stack: Option<u32>) -> Item {
        Item {
            id: ObjectId(id),
            name: name.into(),
            wcid,
            stack,
            decoration: Some(SlotDecoration {
                obj_type,
                ..SlotDecoration::default()
            }),
            ..Item::default()
        }
    }

    fn arranged(steps: &[ItemStep]) -> Vec<u32> {
        steps
            .iter()
            .filter_map(|s| match s {
                ItemStep::Arrange { item, container } => {
                    assert_eq!(*container, PACK);
                    Some(item.0)
                }
                _ => None,
            })
            .collect()
    }

    fn merges(steps: &[ItemStep]) -> Vec<(u32, u32)> {
        steps
            .iter()
            .filter_map(|s| match s {
                ItemStep::Merge { item, into } => Some((item.0, into.0)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_tidy_merges_part_stacks_smallest_first_into_the_largest_before_any_item_moves() {
        let items = [
            item(1, "Scarab", t::SPELL_COMPONENTS, 10, Some(5)),
            item(2, "Taper", t::SPELL_COMPONENTS, 20, Some(40)),
            item(3, "Scarab", t::SPELL_COMPONENTS, 10, Some(30)),
            item(4, "Scarab", t::SPELL_COMPONENTS, 10, Some(12)),
        ];
        let steps = plan(PACK, &items, |_| None);
        // Scarabs largest first are 3, 4, 1: 1 pours into 3 then 4, then 4 into 3.
        assert_eq!(merges(&steps), [(1, 3), (1, 4), (4, 3)]);
        let first_arrange = steps
            .iter()
            .position(|s| matches!(s, ItemStep::Arrange { .. }))
            .unwrap();
        assert!(steps[..first_arrange]
            .iter()
            .all(|s| matches!(s, ItemStep::Merge { .. })));
        assert_eq!(steps.len(), first_arrange + 4);
    }

    #[test]
    fn a_tidy_sorts_by_kind_then_name_with_junk_at_the_end() {
        let items = [
            item(1, "Ruby", t::GEM, 1, Some(1)),
            item(2, "Yumi", t::MISSILE_WEAPON, 2, None),
            item(3, "amuli coat", t::ARMOR, 3, None),
            item(4, "Axe", t::MELEE_WEAPON, 4, None),
            item(5, "Bread", t::FOOD, 5, Some(1)),
            item(6, "Old Axe", t::MELEE_WEAPON, 6, None),
            item(7, "Amuli Leggings", t::ARMOR, 7, None),
            item(8, "Bucket", t::MISC, 8, None),
        ];
        let junk = |i: &Item| (i.id.0 == 6 || i.id.0 == 1).then_some(Mark::Junk);
        let steps = plan(PACK, &items, junk);
        assert_eq!(arranged(&steps), [4, 2, 3, 7, 5, 8, 6, 1]);
    }

    #[test]
    fn a_keep_item_sorts_with_its_kind_and_stacks_join_only_with_the_same_mark() {
        let items = [
            item(1, "Peas", t::FOOD, 9, Some(3)),
            item(2, "Peas", t::FOOD, 9, Some(8)),
            item(3, "Peas", t::FOOD, 9, Some(2)),
            item(4, "Axe", t::MELEE_WEAPON, 4, None),
        ];
        let keep = |i: &Item| (i.id.0 == 3 || i.id.0 == 4).then_some(Mark::Keep);
        let steps = plan(PACK, &items, keep);
        assert_eq!(merges(&steps), [(1, 2)]);
        assert_eq!(arranged(&steps), [4, 2, 1, 3]);
    }

    #[test]
    fn a_tidy_leaves_worn_items_and_packs_alone() {
        let mut worn = item(1, "Axe", t::MELEE_WEAPON, 4, Some(2));
        worn.worn = 0x0010_0000;
        let mut sack = item(2, "Sack", t::CONTAINER, 5, None);
        sack.container = true;
        let items = [
            worn,
            sack,
            item(3, "Axe", t::MELEE_WEAPON, 4, Some(1)),
            item(4, "Bread", t::FOOD, 5, None),
        ];
        let steps = plan(PACK, &items, |_| None);
        assert!(merges(&steps).is_empty());
        assert_eq!(arranged(&steps), [3, 4]);
    }

    #[test]
    fn an_empty_pack_has_nothing_to_tidy() {
        assert!(plan(PACK, &[], |_| None).is_empty());
    }
}
