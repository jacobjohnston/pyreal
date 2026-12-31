//! The item menu's rows as keys (Item Actions on the Key Bindings page): a key does what its row
//! does, on the group picked or the selection as the Mark keys do. A row the item has not, or that
//! is greyed out, says why in one line instead.

use pyreal_client_contract::actions::pyreal as own;
use pyreal_primitives::ObjectId;

use super::pad_items::{carried, ust, ItemAct, ItemMenu, UST};
use super::{WindowId, Windows};
use crate::draw::Rect;
use crate::ui::game::{GameState, Item};
use crate::ui::kit::Ctx;
use crate::ui::Outcome;

/// How many items left out of a group's sale or salvage are named.
const NAMED: usize = 3;

/// Whether `action` is one of the item keys.
#[must_use]
pub const fn is_item_key(action: u32) -> bool {
    action >= own::ITEM_SELL.0 && action <= own::ITEM_PASTE.0
}

/// What an item key acts on.
enum Subject {
    One(Box<Item>),
    Group(Vec<Item>),
}

/// Item `id` wherever a window shows it: carried, worn, or in the chest or corpse open.
fn shown(state: &GameState, id: ObjectId) -> Option<&Item> {
    super::marks::carried(state)
        .chain(state.main_pack.iter())
        .chain(state.loot_items())
        .chain(state.loot_look.iter())
        .find(|i| i.id == id)
}

/// `names` as a list, the last few only counted.
fn named(names: &[String]) -> String {
    let mut parts: Vec<String> = names.iter().take(NAMED).cloned().collect();
    if names.len() > NAMED {
        parts.push(format!("{} more", names.len() - NAMED));
    }
    match parts.pop() {
        Some(last) if !parts.is_empty() => format!("{} and {last}", parts.join(", ")),
        Some(only) => only,
        None => String::new(),
    }
}

impl Windows {
    /// An item key was pressed: it acts once this frame's windows are drawn. Nothing while a
    /// question waits for its answer.
    pub fn press_item_key(&mut self, action: u32) {
        if !self.questions_open() {
            self.item_keys_pressed.push(action);
        }
    }

    /// Carry out the item keys pressed this frame. `middle` is the middle of the screen.
    pub(super) fn follow_item_keys(
        &mut self,
        ctx: &Ctx<'_>,
        state: &GameState,
        middle: (f32, f32),
        out: &mut Outcome,
    ) {
        for action in std::mem::take(&mut self.item_keys_pressed) {
            if let Err(why) = self.item_key(ctx, state, middle, action, out) {
                self.item_key_said = Some(why);
            }
        }
    }

    /// What an item key acts on now, wherever the pointer rests: the open item menu's item, the
    /// group picked (sold or salvaged as one), or the selection.
    fn item_key_subject(&self, state: &GameState, action: u32) -> Result<Subject, String> {
        if let Some(menu) = self.item_menu.as_ref().filter(|m| !m.world) {
            let item = shown(state, menu.item.id).unwrap_or(&menu.item).clone();
            return Ok(Subject::One(Box::new(item)));
        }
        if action == own::ITEM_SELL.0 || action == own::ITEM_SALVAGE.0 {
            let group = self.picked_items(state);
            if group.len() >= 2 {
                return Ok(Subject::Group(group.into_iter().cloned().collect()));
            }
        }
        match &state.target {
            Some(t) => shown(state, t.id)
                .map(|i| Subject::One(Box::new(i.clone())))
                .ok_or_else(|| format!("{} is not in your packs.", t.name)),
            None => Err("Select an item first.".to_owned()),
        }
    }

    /// Do what `action`'s menu row does, or say why not.
    fn item_key(
        &mut self,
        ctx: &Ctx<'_>,
        state: &GameState,
        middle: (f32, f32),
        action: u32,
        out: &mut Outcome,
    ) -> Result<(), String> {
        match self.item_key_subject(state, action)? {
            Subject::One(item) => {
                // A list the row opens hangs from the pointer, or the screen's middle for the pad.
                let at = Self::menu_anchor(ctx, Rect::new(middle.0, middle.1, 1.0, 1.0));
                let act = self.item_key_row(state, &item, action)?;
                let menu = ItemMenu {
                    item: *item,
                    at,
                    world: false,
                    window: None,
                };
                self.item_menu = None;
                self.do_act(ctx, state, &menu, act, out);
                Ok(())
            }
            Subject::Group(items) => self.item_key_on_group(ctx, state, &items, action, out),
        }
    }

    /// The menu row of `item` that `action` chooses, or why there is none to choose.
    fn item_key_row(&self, state: &GameState, item: &Item, action: u32) -> Result<ItemAct, String> {
        self.menu_rows(state, item, false)
            .into_iter()
            .find(|(act, enabled)| *enabled && act.key_action() == Some(action))
            .map(|(act, _)| act)
            .ok_or_else(|| self.why_not(state, item, action))
    }

    /// Sell or salvage each item picked, leaving out those marked Keep or in an equipment set as
    /// the group's Give and Drop do.
    fn item_key_on_group(
        &mut self,
        ctx: &Ctx<'_>,
        state: &GameState,
        items: &[Item],
        action: u32,
        out: &mut Outcome,
    ) -> Result<(), String> {
        let mut going = Vec::new();
        let mut kept = Vec::new();
        let mut refused = None;
        for item in items {
            if super::marks::keep_in(state, &self.marks, item.id).is_some()
                || self.piece_in(state, item.id).is_some()
            {
                kept.push(item.name.clone());
                continue;
            }
            match self.item_key_row(state, item, action) {
                Ok(act) => going.push((item, act)),
                Err(why) => refused = refused.or(Some(why)),
            }
        }
        for (item, act) in &going {
            let menu = ItemMenu {
                item: (*item).clone(),
                at: Rect::default(),
                world: false,
                window: None,
            };
            self.do_act(ctx, state, &menu, *act, out);
        }
        if !going.is_empty() {
            self.picked.clear();
        }
        if let Some(why) = refused {
            return Err(why);
        }
        if !kept.is_empty() {
            return Err(format!(
                "Left out, marked Keep or in an equipment set: {}.",
                named(&kept)
            ));
        }
        Ok(())
    }

    /// Why the menu of `item` has no row for `action` that can be chosen.
    fn why_not(&self, state: &GameState, item: &Item, action: u32) -> String {
        let name = &item.name;
        let own_item = carried(state, item.id);
        let looted = state.loot_items().any(|i| i.id == item.id);
        let needs_shop = action == own::ITEM_SELL.0 && !self.is_open(WindowId::Vendor);
        let needs_chest = action == own::ITEM_TAKE_OR_PUT.0 && state.loot.is_none();
        let off = |feature: &str| !state.allows_feature(feature);
        if needs_shop {
            return "Open a shop to sell to first.".to_owned();
        }
        if needs_chest {
            return "Open a chest or corpse first.".to_owned();
        }
        if (action == own::ITEM_SORT_INTO.0 && off(super::sort::FEATURE))
            || (action == own::ITEM_COUNT.0 && off(super::item_counts::FEATURE))
        {
            return "This server does not allow that.".to_owned();
        }
        if looted {
            return format!("Take {name} first.");
        }
        if own_item && item.worn != 0 {
            return format!("Take {name} off first.");
        }
        if own_item && action == own::ITEM_SALVAGE.0 && item.wcid != UST {
            if ust(state).is_none() {
                return "You need an Ust to salvage.".to_owned();
            }
            if !super::pad_items::can_salvage(state, self.is_open(WindowId::Salvage)) {
                return "You have not trained Salvaging.".to_owned();
            }
        }
        if own_item && action == own::ITEM_TAKE_OR_PUT.0 && item.attuned {
            return format!("{name} is attuned and stays with you.");
        }
        if own_item && action == own::ITEM_COUNT.0 && !item.container {
            return "Item Counts is full.".to_owned();
        }
        let what = match action {
            a if a == own::ITEM_SELL.0 => "sold",
            a if a == own::ITEM_SALVAGE.0 => "salvaged",
            a if a == own::ITEM_EQUIP.0 => "worn or wielded",
            a if a == own::ITEM_TAKE_OR_PUT.0 => "put in a chest",
            a if a == own::ITEM_SORT_INTO.0 => "sorted into a pack",
            a if a == own::ITEM_COUNT.0 => "counted",
            _ => "pasted",
        };
        format!("{name} cannot be {what}.")
    }
}
