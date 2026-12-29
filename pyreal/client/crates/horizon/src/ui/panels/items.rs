//! What an item tile does, wherever it is (a pack, the character's gear, a chest), the stack
//! splitter, and the loot window over a chest or corpse on the ground.
//!
//! A tile does what the game's item lists do: a click selects the item, a drag carries it (to
//! another slot, a pack, the character to wear it, a chest, the shortcut bar or the world), a
//! double-click uses it, and a right-click opens its menu. While a use is waiting for its target, a
//! click on a tile gives it that target.

use pyreal_client_contract::view::DropTarget;
use pyreal_client_contract::UiRequest;
use pyreal_primitives::ObjectId;

use super::{split, WindowId, Windows};
use crate::art::{AcArt as _, Family};
use crate::draw::{Rect, WHITE};
use crate::ui::game::{GameState, Item};
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Painter, TextStyle};
use crate::ui::Outcome;

/// The gauge along an item tile's foot: its track, and its fill.
pub const STRUCTURE_TRACK: u32 = 0xFF00_0000;
pub const STRUCTURE_FILL: u32 = 0xFF7C_D8F8;

/// The wash over a tile whose thing the game is still busy with.
pub const WAITING_WASH: u32 = 0xA010_0C08;

/// Whether the game is still busy with `item`: moving, dropping, giving or using it.
#[must_use]
pub fn waiting(item: &Item) -> bool {
    item.decoration.as_ref().is_some_and(|d| d.waiting)
}

/// How much of its structure `item` has, as a share of the most it holds; `None` for a thing
/// that has none.
#[must_use]
pub fn structure(item: &Item) -> Option<f32> {
    let d = item.decoration.as_ref()?;
    #[allow(clippy::cast_precision_loss)]
    (d.max_structure > 0).then(|| (d.structure as f32 / d.max_structure as f32).clamp(0.0, 1.0))
}

/// The share the gauge along `item`'s tile shows: its structure while it is not full; `None`
/// for a full one, which shows no gauge.
#[must_use]
pub fn gauge(item: &Item) -> Option<f32> {
    let d = item.decoration.as_ref()?;
    structure(item).filter(|_| d.structure < d.max_structure)
}

/// The colours of a Keep mark's check and a Junk mark's trash can.
pub const KEEP_MARK: u32 = 0xFF50_D860;
pub const JUNK_MARK: u32 = 0xFFE8_4040;

/// A mark's glyph over the square `r`: a green check for Keep, a red trash can for Junk, edged in black.
pub(super) fn mark_glyph(p: &mut Painter<'_>, r: Rect, mark: super::marks::Mark) {
    use crate::ui::hud::glyphs;
    let (glyph, colour) = match mark {
        super::marks::Mark::Keep => (glyphs::CHECK, KEEP_MARK),
        super::marks::Mark::Junk => (glyphs::TRASH_CAN, JUNK_MARK),
    };
    let edge = p.scale.round().max(1.0);
    glyphs::draw_edged(p, glyph, r, colour, 0xFF00_0000, edge, true);
}

/// Where the uses gauge stands on a tile `r`: upright along the icon's right edge, where the game
/// puts its 5 by 30 meter on a 32 pixel icon.
#[must_use]
pub fn gauge_rect(r: Rect) -> Rect {
    let icon = kit::icon_rect(r);
    let s = icon.w / 32.0;
    Rect::new(icon.x + 26.0 * s, icon.y + s, 5.0 * s, 30.0 * s)
}

/// An item's mark at its tile's top right, left of the uses gauge when it shows, above the
/// stack count.
fn mark_badge(p: &mut Painter<'_>, r: Rect, right: f32, mark: super::marks::Mark) {
    let k = p.scale;
    let side = 14.0 * k;
    mark_glyph(p, Rect::new(right - side, r.y + 3.0 * k, side, side), mark);
}

/// A mark at the top right of an item's picture in a list's row, as large against it as
/// on a tile.
pub(super) fn row_badge(p: &mut Painter<'_>, icon: Rect, mark: super::marks::Mark) {
    let side = (icon.w * 14.0 / 32.0).round();
    let r = Rect::new(icon.right() + p.scale - side, icon.y + p.scale, side, side);
    mark_glyph(p, r, mark);
}

impl Windows {
    /// One item tile: drawn as the game composes it, and answering the pointer as its lists do.
    pub(super) fn item_tile(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        r: Rect,
        item: Option<&Item>,
        out: &mut Outcome,
    ) {
        // What the pad has picked up stands empty in its slot while it is carried.
        let carried = ctx.input.pad.carrying
            && item.is_some_and(|it| ctx.drag.as_ref().is_some_and(|d| d.item == it.id));
        let item = item.filter(|_| !carried);
        if let Some(it) = item {
            // Alt-click puts the item's name and main numbers on the chat line.
            if ctx.input.alt && ctx.input.pad.mode.is_none() && ctx.input.clicked(&r) {
                self.paste_item(ctx, state, it, out);
            }
            if ctx.input.double_clicked(&r) {
                // The first press of the pair started a drag that never moved; it goes.
                *ctx.drag = None;
                self.use_item(state, it, ctx.time, out);
                self.item_slot(p, ctx, r, item);
                self.tile_marks(p, state, r, it, ctx.colours.edge());
                return;
            }
            if ctx.input.right_clicked(&r) {
                // A right-click on an item, or X in gamepad mode, opens what can be done with it.
                self.open_item_menu(it, Self::menu_anchor(ctx, r));
            }
        }
        let pressed = self.item_slot(p, ctx, r, item);
        if let Some(it) = item.filter(|_| ctx.input.hover(&r)) {
            self.hover_item(ctx, it);
        }
        if let Some(it) = item {
            self.tile_marks(p, state, r, it, ctx.colours.edge());
        }
        if pressed && item.is_none() && !ctx.input.ctrl && !ctx.input.shift {
            self.picked.clear();
        }
        if pressed {
            if let Some(it) = item {
                if state.targeting {
                    out.requests.push(UiRequest::ExecuteTargetItem(it.id));
                } else {
                    // A Ctrl or Shift click picks it into the group (or out) and leaves the
                    // selection in the world be; a drag still carries it.
                    let picked = self.pick_on_press(ctx, state, it);
                    *ctx.drag = Some(crate::ui::Drag {
                        item: it.id,
                        look: Some(it.clone()),
                        spell_look: None,
                        from_shortcut: None,
                        icon: it.ac_icon,
                        origin: ctx.input.mouse,
                        active: false,
                        on_click: (!picked).then_some(UiRequest::Select(it.id)),
                        spell: None,
                        from_spell_slot: None,
                        component: false,
                        stance: None,
                        command: None,
                        button: None,
                    });
                }
            }
        }
    }

    /// What an item tile draws over `it`'s picture in the slot `r`, wherever the item is shown (a
    /// pack or the shortcut bar): the busy wash, the glow of the selection and of a group's picked
    /// items, the Loot Sorting light, the stack's size, its mark, and the uses gauge.
    pub fn tile_marks(
        &self,
        p: &mut Painter<'_>,
        state: &GameState,
        r: Rect,
        it: &Item,
        edge: u32,
    ) {
        // A thing the game is still moving, dropping, giving or using is dimmed until it
        // answers, as its own tiles ghost one.
        if waiting(it) {
            p.fill(Rect::new(r.x, r.y, r.w, r.w), WAITING_WASH);
        }
        // The selection glows in Sense's amber, and a group's picked items a little less.
        let selected = state.target.as_ref().is_some_and(|t| t.id == it.id);
        if selected || self.in_group(it.id) {
            let strength = if selected { 1.0 } else { kit::GROUP_GLOW };
            kit::select_glow(
                p,
                Rect::new(r.x, r.y, r.w, r.w),
                self.select_pulse,
                strength,
            );
        }
        // An item the rule the pointer rests on in Loot Sorting would move.
        if self.sort_lights(state, it) {
            let k = p.scale;
            p.outline(
                Rect::new(r.x, r.y, r.w, r.w),
                2.0 * k,
                super::sort::RULED_MARK,
            );
        }
        // The stack's size, over the glow.
        crate::ui::panels::stack_count(p, r, it, edge);
        // How full a thing that fills is (a salvage bag), or how much is left of one that
        // is used up: an upright gauge filled from the foot, as the game draws it, with no number.
        let k = p.scale;
        let tile = Rect::new(r.x, r.y, r.w, r.w);
        let mut right = r.right() - 3.0 * k;
        if let Some(full) = gauge(it) {
            let bar = gauge_rect(tile);
            p.fill(bar.inset(-k), STRUCTURE_TRACK);
            p.fill(bar, 0xFF30_3030);
            let h = bar.h * full;
            p.fill(Rect::new(bar.x, bar.bottom() - h, bar.w, h), STRUCTURE_FILL);
            right = bar.x - 2.0 * k;
        }
        if let Some(mark) = self.marks.get(it) {
            mark_badge(p, tile, right, mark);
        }
    }

    /// What a drop on slot `index` of `container`'s grid asks for: the item placed there, in
    /// front of whatever is in that slot now, as the game's item lists place a drop.
    pub(super) fn slot_drop(
        ctx: &Ctx<'_>,
        state: &GameState,
        container: ObjectId,
        items: &[Item],
        index: usize,
    ) -> DropTarget {
        let dragged = ctx.drag.as_ref().map(|d| d.item);
        let dragged_is_container = dragged.is_some_and(|id| {
            state.side_packs.iter().any(|(pack, _)| pack.id == id)
                || state.loot_items().any(|i| i.id == id && i.container)
        });
        let index = index.min(items.len());
        // With the pad, a thing carried further along its own pack takes the slot it is put
        // down on, what was there moving along after it: the game places a drop in front of
        // the slot's thing once the carried one has left its old place, so the place asked for
        // is one further on.
        let old = dragged.and_then(|d| items.iter().position(|i| i.id == d));
        let place = if ctx.input.pad.mode.is_some() && old.is_some_and(|o| o < index) {
            (index + 1).min(items.len())
        } else {
            index
        };
        DropTarget::ItemListSlot {
            container,
            under: items.get(index).map(|i| i.id),
            index: u32::try_from(place).unwrap_or(0),
            num_ui_items: u32::try_from(items.len()).unwrap_or(0),
            dragged_is_container,
            container_list: false,
        }
    }

    /// The split follows the selection, as the game's toolbar seeds it: a newly selected stack
    /// (or one whose size changed) is split whole, and anything else is one. A stack is split
    /// wherever it is: in a pack, worn, in a chest or corpse, or on the ground. The splitter
    /// stays shut until the player asks for it, and shuts when the stack changes.
    pub(super) fn follow_split(&mut self, state: &GameState, out: &mut Outcome) {
        let stack = state.target.as_ref().and_then(|t| {
            let n = t.look.as_ref().and_then(|l| l.stack).or_else(|| {
                state
                    .pack
                    .iter()
                    .chain(state.side_packs.iter().flat_map(|(_, items)| items.iter()))
                    .chain(state.equipped.iter())
                    .chain(state.loot_items())
                    .find(|i| i.id == t.id)
                    .and_then(|i| i.stack)
            })?;
            (n > 1).then_some((t.id, n))
        });
        let (mut next, mut request) = split::follow(stack, self.split);
        // A stack on the Sell list has its number there: the splitter lets it go whole.
        if let Some((id, n, max)) = next.filter(|_| self.split_asked) {
            if self.sell_listed.iter().any(|(listed, _)| *listed == id) {
                self.split_asked = false;
                if n != max {
                    next = Some((id, max, max));
                    request = Some(UiRequest::StackSliderChanged { split: max, max });
                }
            }
        }
        if next != self.split {
            self.split = next;
            self.split_asked = false;
            if self.typing_field == split::FIELD {
                self.typing_field = 0;
            }
        }
        out.requests.extend(request);
    }

    /// Open the stack splitter on the selected stack and put the keyboard in its number, while
    /// there is a stack to split: what is typed next is the number, in place of the one shown. A
    /// stack on the Sell list takes it in its number there instead.
    pub fn focus_splitter(&mut self) {
        let selected = self.split.map(|(id, _, _)| id);
        let picked = self.basket_selected.filter(|_| self.vendor_tab == 1);
        if let Some(id) = selected.or(picked).filter(|id| {
            self.sell_listed
                .iter()
                .any(|(listed, stack)| listed == id && *stack)
        }) {
            self.vendor_tab = 1;
            self.basket_selected = Some(id);
            self.sell_number_wanted = true;
            return;
        }
        if self.split.is_some() {
            self.split_asked = true;
            self.typing_field = split::FIELD;
            self.split_typed.clear();
        }
    }

    /// The stack splitter, once the player has asked for it on a selected stack: how many a drag
    /// of it moves, from one to the whole stack, set on the slider, typed, or stepped with the
    /// wheel over either.
    pub(super) fn split_row(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        r: Rect,
        out: &mut Outcome,
    ) {
        let Some((id, amount, max)) = self.part_of_stack() else {
            return;
        };
        let k = p.scale;
        let label = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let value = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(ctx.colours.edge());
        p.text(&label, r.x, r.y + 5.0 * k, "Split");
        let all = Rect::new(r.right() - 44.0 * k, r.y, 44.0 * k, r.h);
        let of = format!("/ {max}");
        let of_w = p.measure(&value, &of);
        let typed = Rect::new(all.x - 18.0 * k - of_w - 64.0 * k, r.y, 64.0 * k, r.h);
        let track = Rect::new(
            r.x + 44.0 * k,
            r.y,
            (typed.x - 12.0 * k - (r.x + 44.0 * k)).max(20.0 * k),
            r.h,
        );
        let mut next = amount;
        // The slider: one at the left, the whole stack at the right.
        #[allow(clippy::cast_precision_loss)]
        let t = if max > 1 {
            (amount - 1) as f32 / (max - 1) as f32
        } else {
            1.0
        };
        if let Some(t) = kit::track_slider(p, ctx, track, t) {
            next = split::at(t, max);
        }
        // The box shows the split, but while it is being typed in.
        if self.typing_field != split::FIELD {
            self.split_typed = amount.to_string();
        }
        // Enter takes the count and lets the keyboard go, for the keys of the world.
        if kit::text_box(
            p,
            ctx,
            typed,
            &mut self.split_typed,
            &mut self.typing_field,
            split::FIELD,
        ) {
            self.typing_field = 0;
        }
        if self.typing_field == split::FIELD {
            self.split_typed.retain(|c| c.is_ascii_digit());
            if let Some(n) = split::typed(&self.split_typed, max) {
                next = n;
            }
        }
        p.text(&value, typed.right() + 6.0 * k, r.y + 4.0 * k, &of);
        if kit::button(p, ctx, all, "All", amount < max) {
            next = max;
        }
        // The wheel over the slider or the box steps by one, or ten with Shift.
        if (ctx.input.hover(&track) || ctx.input.hover(&typed)) && ctx.input.wheel != 0.0 {
            let step = if ctx.input.shift { 10 } else { 1 };
            next = if ctx.input.wheel > 0.0 {
                amount.saturating_add(step).min(max)
            } else {
                amount.saturating_sub(step).max(1)
            };
            ctx.input.wheel = 0.0;
        }
        if next != amount {
            self.split = Some((id, next, max));
            out.requests
                .push(UiRequest::StackSliderChanged { split: next, max });
        }
    }

    /// The stack the open splitter holds, how many of it a drag moves, and its size; none while
    /// the player has not asked to split, and a drag then moves the whole stack.
    #[must_use]
    pub fn part_of_stack(&self) -> Option<split::Split> {
        self.split.filter(|_| self.split_asked)
    }

    /// Whether the stack being split is one of `items`.
    pub(super) fn splitting_one_of(&self, items: &[Item]) -> bool {
        self.part_of_stack()
            .is_some_and(|(id, _, _)| items.iter().any(|i| i.id == id))
    }

    /// The loot window follows the chest or corpse the game has open on the ground: it opens
    /// with one, closes when the game closes it, and closing it closes the chest.
    pub(super) fn follow_loot(&mut self, ctx: &mut Ctx<'_>, state: &GameState, out: &mut Outcome) {
        let ground = state.loot.as_ref().map(|(id, _, _)| *id);
        // Another chest opens on its own slots.
        if ground != self.loot_open {
            self.loot_bag = None;
            self.loot_packs_scroll = 0.0;
            self.loot_column_bar = 0.0;
        }
        // Wider by the pack column and the room its scroll bar took last frame.
        let column = state
            .loot_shows_packs()
            .then_some(LOOT_COLUMN + self.loot_column_bar);
        self.loot_size = loot_size(state.loot_capacity, column);
        // A chest the player closed stays shut while the game is still closing it.
        if self.loot_closed.is_some() && self.loot_closed != ground {
            self.loot_closed = None;
        }
        match (ground, self.loot_open) {
            (Some(id), _) if self.loot_closed == Some(id) => {}
            (Some(id), open) if open != Some(id) => {
                // Auto-Loot's corpse opens out of the way; one the player opens comes up in front.
                if state.loot_on_behalf {
                    self.open_behind(WindowId::Loot, ctx.time);
                } else {
                    self.open(WindowId::Loot, ctx.time);
                }
                self.loot_open = Some(id);
            }
            (None, Some(_)) => {
                self.close(WindowId::Loot);
                self.loot_open = None;
            }
            (Some(id), Some(_)) if !self.is_open(WindowId::Loot) => {
                out.requests.push(UiRequest::CloseExternalContainer(id));
                self.loot_open = None;
                self.loot_closed = Some(id);
            }
            _ => {}
        }
    }

    /// The container the loot window's grid shows, the chest's own slots or one of its packs:
    /// its id, what it holds and its slot count.
    pub(super) fn loot_shown<'s>(
        &self,
        state: &'s GameState,
    ) -> Option<(ObjectId, &'s [Item], Option<i32>)> {
        let (id, _, items) = state.loot.as_ref()?;
        let pack = self
            .loot_bag
            .and_then(|b| state.loot_packs.iter().find(|(p, _)| p.id == b));
        Some(match pack {
            Some((pack, held)) => (pack.id, held.as_slice(), pack_capacity(pack)),
            None => (*id, items.as_slice(), state.loot_capacity),
        })
    }

    /// The chest's contents as a grid: take an item by dragging it to a pack (or double-click
    /// to use it), put one in by dropping it here. A chest holding packs lists them down the
    /// left, and the grid shows the one picked.
    pub(super) fn loot(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        body: Rect,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        let Some((id, name, _)) = &state.loot else {
            return;
        };
        // A pack taken out of the chest leaves the chest's own slots showing.
        if self
            .loot_bag
            .is_some_and(|b| !state.loot_packs.iter().any(|(pack, _)| pack.id == b))
        {
            self.loot_bag = None;
        }
        let Some((open, items, capacity)) = self.loot_shown(state) else {
            return;
        };
        let in_pack = open != *id;
        // The open pack's name, else the chest's.
        let name = state
            .loot_packs
            .iter()
            .find(|(pack, _)| pack.id == open)
            .map_or(name.as_str(), |(pack, _)| pack.name.as_str());
        let title = TextStyle::new(Family::Body, 15.0, 0xFFFF_FFFF).edge(ctx.colours.edge());
        // A hook takes its decoration's name, which can be longer than its small window.
        // The broom at the right, in a chest that can be tidied, and as much room at the left.
        let stores = super::chest::stores(state);
        let side = if stores { 46.0 } else { 8.0 } * k;
        let (shown, cut) = kit::end_ellipsis(p, &title, name, body.w - 2.0 * side);
        let x = body.x + (body.w - p.measure(&title, &shown)) / 2.0;
        p.text(&title, x, body.y + 4.0 * k, &shown);
        let at = Rect::new(
            body.x + side,
            body.y + 4.0 * k,
            body.w - 2.0 * side,
            19.0 * k,
        );
        self.tip_when_cut(ctx, at, name, cut);
        if stores {
            let broom = Rect::new(
                body.right() - 42.0 * k,
                body.y + 2.0 * k,
                34.0 * k,
                26.0 * k,
            );
            self.chest_tidy_button(p, ctx, state, broom, open, out);
        }
        let slot = 44.0 * k;
        let gap = 6.0 * k;
        let y0 = body.y + 36.0 * k;
        // The splitter at the foot while the stack being split is in here.
        let splitting = self.splitting_one_of(items);
        let foot = if splitting { 60.0 } else { 26.0 };
        let column_w = if !state.loot_shows_packs() {
            0.0
        } else {
            let column = Rect::new(body.x + 8.0 * k, y0, slot, body.bottom() - y0 - foot * k);
            self.loot_pack_column(p, ctx, state, column, out);
            (LOOT_COLUMN + self.loot_column_bar) * k
        };
        let area = Rect::new(
            body.x + column_w,
            y0,
            body.w - column_w,
            body.bottom() - y0 - foot * k,
        );
        ctx.drops
            .push((area, Some(DropTarget::Container(open).into())));
        // As many columns as fit the body with room for the frames round the tiles, up to eight,
        // and for the scroll bar while there are more rows than show.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let fit = |w: f32| (((w - 8.0 * k + gap) / (slot + gap)).floor() as usize).clamp(1, 8);
        let mut room = area.w;
        let mut cols = fit(room);
        #[allow(clippy::cast_precision_loss)]
        if items.len().div_ceil(cols) as f32 * (slot + gap) > area.h {
            room -= kit::scrollbar_width(p).unwrap_or(4.0) * k + 4.0 * k;
            cols = fit(room);
        }
        // A container that holds fewer than the grid shows only its own slots, centred.
        let slots = loot_slots(capacity, items.len(), cols);
        let cols = cols.min(slots.max(1));
        #[allow(clippy::cast_precision_loss)]
        let grid_w = cols as f32 * (slot + gap) - gap;
        // Centred, and never out past the body's left edge (the frames stand a little outside
        // their tiles).
        let x0 = area.x + ((room - grid_w) / 2.0).max(4.0 * k);
        let rows = slots.div_ceil(cols).max(1);
        // The grid scrolls a row of tiles at a time; the clip leaves the tiles' frames, which
        // stand a little outside them, whole.
        let margin = 4.0 * k;
        let grid = kit::ScrollList::begin(
            p,
            ctx,
            Rect::new(
                area.x - margin,
                area.y - margin,
                area.w + 2.0 * margin,
                area.h + 2.0 * margin,
            ),
            rows,
            slot + gap,
            &mut self.loot_scroll,
        );
        for i in 0..slots {
            let (c, r) = (i % cols, i / cols);
            #[allow(clippy::cast_precision_loss)]
            let rect = Rect::new(
                x0 + c as f32 * (slot + gap),
                grid.top(r) + margin,
                slot,
                slot + 2.0 * k,
            );
            if rect.bottom() < grid.area.y || rect.y > grid.area.bottom() {
                continue;
            }
            ctx.drops.push((
                rect,
                Some(Self::slot_drop(ctx, state, open, items, i).into()),
            ));
            // A thing in one of the chest's packs is taken to the backpack by a double-click,
            // as one in the chest is.
            let item = items.get(i);
            if let Some(it) = item.filter(|_| in_pack && !state.targeting) {
                if ctx.input.double_clicked(&rect) {
                    *ctx.drag = None;
                    out.requests.push(UiRequest::DragDrop {
                        item: it.id,
                        target: DropTarget::BackpackButton,
                    });
                    self.item_slot(p, ctx, rect, item);
                    continue;
                }
            }
            self.item_tile(p, ctx, state, rect, item, out);
        }
        grid.end(p, ctx);
        if splitting {
            self.split_row(
                p,
                ctx,
                Rect::new(
                    body.x + 8.0 * k,
                    body.bottom() - 54.0 * k,
                    body.w - 16.0 * k,
                    24.0 * k,
                ),
                out,
            );
        }
        let small = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let foot = (body.right() - 8.0 * k, body.bottom() - 24.0 * k);
        let buttons = self.loot_buttons(p, ctx, state, foot, out);
        let n = items.len();
        let count = super::chest::progress_line(state)
            .unwrap_or_else(|| format!("{n} item{}", if n == 1 { "" } else { "s" }));
        let left = body.x + 8.0 * k;
        let count = p.fit(&small, &count, buttons - left - 6.0 * k);
        p.text(&small, left, body.bottom() - 20.0 * k, &count);
    }

    /// The chest's pack column: the chest's own tile, then each pack in it. A click shows that
    /// one's contents in the grid, a drag carries a pack out, and a drop puts a thing in. While
    /// its tiles overflow `column`, its scroll bar stands to their right.
    fn loot_pack_column(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        column: Rect,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        let Some((chest, chest_name, chest_items)) = &state.loot else {
            return;
        };
        let tiles: Vec<_> = std::iter::once((
            *chest,
            state.loot_look.as_ref(),
            chest_name.as_str(),
            chest_items.len(),
            state.loot_capacity,
        ))
        .chain(state.loot_packs.iter().map(|(pack, held)| {
            (
                pack.id,
                Some(pack),
                pack.name.as_str(),
                held.len(),
                pack_capacity(pack),
            )
        }))
        .collect();
        // The chest's free pack places, after its packs.
        let free = state
            .loot_pack_slots()
            .map_or(0, |c| c.saturating_sub(state.loot_packs.len()));
        let packs_end = tiles.len();
        let pitch = column.w + 6.0 * k;
        #[allow(clippy::cast_precision_loss)]
        let content = (packs_end + free) as f32 * pitch - 6.0 * k;
        self.loot_column_bar = if content > column.h {
            kit::scrollbar_width(p).unwrap_or(4.0) + 4.0
        } else {
            0.0
        };
        let area = Rect::new(
            column.x,
            column.y,
            column.w + self.loot_column_bar * k,
            column.h,
        );
        let offset = kit::scroll(p, ctx, area, content, &mut self.loot_packs_scroll);
        // The clip leaves the tiles' frames, which stand a little outside them, whole.
        let margin = 4.0 * k;
        p.list.push_clip(Rect::new(
            column.x - margin,
            column.y - margin,
            column.w + 2.0 * margin,
            column.h + 2.0 * margin,
        ));
        // A pack can't go in a pack: one dropped on the column goes in the chest.
        let dragging_pack = ctx
            .drag
            .as_ref()
            .is_some_and(|d| d.look.as_ref().is_some_and(|l| l.container));
        for (i, (id, look, name, held, capacity)) in tiles.into_iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let r = Rect::new(
                column.x,
                column.y + i as f32 * pitch - offset,
                column.w,
                column.w,
            );
            if r.bottom() < column.y || r.y > column.bottom() {
                ctx.input.nav.note_hidden(r);
                continue;
            }
            let target = if dragging_pack { *chest } else { id };
            ctx.drops
                .push((r, Some(DropTarget::Container(target).into())));
            let icon = look.and_then(|l| p.art.ac_item(l));
            let pressed = kit::icon_slot(p, ctx, r, icon.as_ref(), WHITE);
            if look.is_some_and(waiting) {
                p.fill(r, WAITING_WASH);
            }
            if let Some(c) = capacity {
                #[allow(clippy::cast_precision_loss)]
                let full = (held as f32 / c as f32).min(1.0);
                let bar = Rect::new(r.x + 4.0 * k, r.bottom() - 6.0 * k, r.w - 8.0 * k, 3.0 * k);
                p.fill(bar, 0xC000_0000);
                p.fill(
                    Rect::new(bar.x, bar.y, bar.w * full, bar.h),
                    if full >= 1.0 {
                        0xFFE0_6040
                    } else {
                        0xFFC8_B27A
                    },
                );
            }
            let pack = (i > 0).then_some(id);
            if self.loot_bag == pack {
                p.outline(r, 2.0 * k, 0xFFF0_C860);
            }
            if pack.is_some() && state.target.as_ref().is_some_and(|t| t.id == id) {
                kit::select_glow(p, r, self.select_pulse, 1.0);
            }
            if ctx.input.double_clicked(&r) {
                // Showing a pack is a click; it is not used, which would close the chest.
                *ctx.drag = None;
            } else if ctx.input.right_clicked(&r) {
                if let Some(it) = look {
                    self.open_item_menu(it, Self::menu_anchor(ctx, r));
                }
            } else if pressed {
                self.loot_bag = pack;
                self.loot_scroll = 0.0;
                if let Some(it) = look.filter(|_| pack.is_some()) {
                    if state.targeting {
                        out.requests.push(UiRequest::ExecuteTargetItem(it.id));
                    } else if ctx.input.pad.mode.is_none() {
                        // With the pad, confirming on a pack shows it; only the mouse drags it.
                        *ctx.drag = Some(crate::ui::Drag {
                            item: it.id,
                            look: Some(it.clone()),
                            spell_look: None,
                            from_shortcut: None,
                            icon: it.ac_icon,
                            origin: ctx.input.mouse,
                            active: false,
                            on_click: Some(UiRequest::Select(it.id)),
                            spell: None,
                            from_spell_slot: None,
                            component: false,
                            stance: None,
                            command: None,
                            button: None,
                        });
                    }
                }
            }
            if self.item_menu.is_none() && ctx.input.hover(&r) {
                let line = match capacity {
                    Some(c) => format!("{held} / {c}"),
                    None if held == 0 => "Holds nothing".to_owned(),
                    None => format!("{held} items"),
                };
                self.tip = Some((name.to_owned(), vec![line]));
            }
        }
        for i in packs_end..packs_end + free {
            #[allow(clippy::cast_precision_loss)]
            let r = Rect::new(
                column.x,
                column.y + i as f32 * pitch - offset,
                column.w,
                column.w,
            );
            if r.bottom() < column.y || r.y > column.bottom() {
                continue;
            }
            ctx.drops
                .push((r, Some(DropTarget::Container(*chest).into())));
            kit::icon_slot(p, ctx, r, None, WHITE);
            if ctx.input.hover(&r) {
                self.tip = Some((
                    "Empty pack slot".to_owned(),
                    vec![format!("Drop a pack here to put it in the {chest_name}.")],
                ));
            }
        }
        p.list.pop_clip();
    }
}

/// The rows of empty slots the loot grid shows at least, while there is room for them.
const LOOT_ROWS: usize = 4;

/// The slots the loot grid draws `cols` to a row: four rows, fewer when the container holds
/// fewer items (a house hook holds one), and every item it has.
fn loot_slots(capacity: Option<i32>, items: usize, cols: usize) -> usize {
    let grid = items.div_ceil(cols).max(LOOT_ROWS) * cols;
    capacity
        .and_then(|c| usize::try_from(c).ok())
        .map_or(grid, |c| c.clamp(items, grid))
}

/// The pack column's width in layout units: a tile and the room either side of it.
const LOOT_COLUMN: f32 = 60.0;

/// A pack's slot count, when it says.
fn pack_capacity(pack: &Item) -> Option<i32> {
    pack.decoration
        .as_ref()
        .map(|d| d.items_capacity)
        .filter(|c| *c > 0)
}

/// The loot window's size in layout units for a container whose items fill fewer than its four
/// rows of eight: wide enough for its slots, its name and the Loot All button. A chest holding
/// packs is wider by its pack column, `column` units.
fn loot_size(capacity: Option<i32>, column: Option<f32>) -> Option<(f32, f32)> {
    let ((w, h), _) = WindowId::Loot.geometry();
    if let Some(column) = column {
        return Some((w + column, h));
    }
    let c = usize::try_from(capacity?)
        .ok()
        .filter(|c| (1..=(LOOT_ROWS - 1) * 8).contains(c))?;
    #[allow(clippy::cast_precision_loss)]
    let width = if c < 8 {
        (c as f32 * 50.0 + 34.0).clamp(260.0, w)
    } else {
        w
    };
    #[allow(clippy::cast_precision_loss)]
    let fewer = (LOOT_ROWS - c.div_ceil(8)) as f32 * 50.0;
    Some((width, h - fewer))
}

/// What the Loot All button or key asks: a run over the open chest or corpse, or the end of one.
#[must_use]
pub fn loot_all_request(state: &GameState) -> Option<UiRequest> {
    if state.looting_all {
        return Some(UiRequest::StopLootAll);
    }
    let (id, _, items) = state.loot.as_ref()?;
    (!items.is_empty() || !state.loot_packs.is_empty()).then_some(UiRequest::LootAll(*id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use pyreal_client_contract::view::SlotDecoration;

    fn with_structure(structure: u32, max_structure: u32) -> Item {
        Item {
            decoration: Some(SlotDecoration {
                structure,
                max_structure,
                ..SlotDecoration::default()
            }),
            ..Item::default()
        }
    }

    #[test]
    fn an_item_tile_shows_a_gauge_only_while_it_is_not_full() {
        assert_eq!(gauge(&with_structure(25, 100)), Some(0.25));
        assert_eq!(gauge(&with_structure(0, 100)), Some(0.0), "empty");
        assert_eq!(gauge(&with_structure(100, 100)), None, "full");
        assert_eq!(gauge(&with_structure(120, 100)), None, "over full");
        assert_eq!(gauge(&with_structure(5, 0)), None, "nothing to fill");
        assert_eq!(gauge(&Item::default()), None);
        assert_eq!(
            structure(&with_structure(100, 100)),
            Some(1.0),
            "a full one still has its count"
        );
    }
}
