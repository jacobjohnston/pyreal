//! What the loot window offers beside Loot All: Loot Pack for one of the packs in the chest or
//! corpse open, and in a chest the player stores things in, Deposit and Tidy.
//!
//! Deposit joins what the player carries to the stacks of the same thing in the chest and its
//! packs, one stack at a time as an item run. Items marked Keep or Junk, attuned or on a sell list
//! stay with the player. A tidy is the inventory's own
//! ([`super::tidy::plan`]), over the chest's slots or one of its packs.

use pyreal_client_contract::view::{ItemRunKind, ItemRunProgress, ItemStep};
use pyreal_client_contract::UiRequest;
use pyreal_primitives::ObjectId;

use super::pad_items::ItemAct;
use super::tidy::{plan, FEATURE};
use super::Windows;
use crate::draw::Rect;
use crate::ui::game::{GameState, Item};
use crate::ui::hud::glyphs;
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::Painter;
use crate::ui::Outcome;

/// A foot button's width in layout units, Loot Pack's, and the room between two.
const BUTTON_W: f32 = 88.0;
const LOOT_PACK_W: f32 = 104.0;
const BUTTON_GAP: f32 = 6.0;

/// Whether the open chest is one the player stores things in, on a world that allows tidying.
#[must_use]
pub fn stores(state: &GameState) -> bool {
    state.loot_stores && state.loot.is_some() && state.allows_feature(FEATURE)
}

/// The run going in the open chest.
#[must_use]
pub fn running(state: &GameState) -> Option<ItemRunProgress> {
    state
        .item_run
        .filter(|r| matches!(r.kind, ItemRunKind::Deposit | ItemRunKind::TidyChest))
}

/// How far the run in the chest has got, for the foot of the window.
#[must_use]
pub fn progress_line(state: &GameState) -> Option<String> {
    running(state).map(|r| {
        let doing = match r.kind {
            ItemRunKind::Deposit => "Depositing",
            _ => "Tidying",
        };
        format!("{doing} {} of {}", (r.done + 1).min(r.total), r.total)
    })
}

/// Whether nothing else is moving items.
const fn idle(state: &GameState) -> bool {
    !state.looting_all && state.item_run.is_none()
}

/// What Loot Pack asks for `pack`, one of the packs in the open chest or corpse.
#[must_use]
pub fn loot_pack_request(state: &GameState, pack: ObjectId) -> Option<UiRequest> {
    let (_, held) = state.loot_packs.iter().find(|(p, _)| p.id == pack)?;
    (idle(state) && !held.is_empty()).then_some(UiRequest::LootAll(pack))
}

/// Which of the player's packs a Deposit takes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum From {
    /// The pack at this place in the inventory's column, 0 the main pack.
    Pack(usize),
    All,
}

impl Windows {
    /// What a Deposit from `from` asks, `None` while there is nothing to deposit or something
    /// else is moving items.
    #[must_use]
    pub fn deposit_request(&self, state: &GameState, from: From) -> Option<UiRequest> {
        if !stores(state) || !idle(state) {
            return None;
        }
        let bags = match from {
            From::Pack(i) => i..i + 1,
            From::All => 0..state.side_packs.len() + 1,
        };
        let steps: Vec<ItemStep> = bags
            .flat_map(|i| self.bag(state, i).0)
            .filter(|it| state.deposits.contains(&it.id) && self.may_deposit(state, it))
            .map(|it| ItemStep::Deposit { item: it.id })
            .collect();
        (!steps.is_empty()).then_some(UiRequest::ItemRun {
            kind: ItemRunKind::Deposit,
            steps,
        })
    }

    /// Whether `item` is the player's to put away: not marked, attuned or on a sell list.
    fn may_deposit(&self, state: &GameState, item: &Item) -> bool {
        let selling = state
            .shop
            .as_ref()
            .is_some_and(|s| s.sell_list.iter().any(|r| r.item == item.id));
        self.marks.get(item).is_none() && !item.attuned && !selling
    }

    /// What a tidy of `container` asks, the open chest or one of its packs.
    #[must_use]
    pub fn chest_tidy_request(&self, state: &GameState, container: ObjectId) -> Option<UiRequest> {
        self.tidy_run(state, |id| id == container)
    }

    /// What a tidy of the open chest and every pack in it asks.
    #[must_use]
    pub fn whole_chest_tidy_request(&self, state: &GameState) -> Option<UiRequest> {
        self.tidy_run(state, |_| true)
    }

    fn tidy_run(&self, state: &GameState, picked: impl Fn(ObjectId) -> bool) -> Option<UiRequest> {
        if !stores(state) || !idle(state) {
            return None;
        }
        let (chest, _, loose) = state.loot.as_ref()?;
        let steps: Vec<ItemStep> = std::iter::once((*chest, loose))
            .chain(state.loot_packs.iter().map(|(p, held)| (p.id, held)))
            .filter(|(id, _)| picked(*id))
            .flat_map(|(id, held)| plan(id, held, |i| self.marks.get(i)))
            .collect();
        (!steps.is_empty()).then_some(UiRequest::ItemRun {
            kind: ItemRunKind::TidyChest,
            steps,
        })
    }

    /// The buttons at the loot window's foot, right to left from `right`: Loot All, Loot Pack
    /// where there are packs, and Deposit in a chest the player stores things in. Answers the
    /// left edge of the last.
    pub(super) fn loot_buttons(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        (right, y): (f32, f32),
        out: &mut Outcome,
    ) -> f32 {
        let k = p.scale;
        let before = |x: f32, w: f32| Rect::new(x - w * k, y, w * k, 22.0 * k);
        let r = before(right, BUTTON_W);
        let request = super::items::loot_all_request(state)
            .filter(|_| state.looting_all || running(state).is_none());
        let label = if state.looting_all {
            "Stop"
        } else {
            "Loot All"
        };
        if kit::button(p, ctx, r, label, request.is_some()) {
            out.requests.extend(request);
        }
        if ctx.input.hover(&r) {
            let line = if state.looting_all {
                "Stop moving items to your pack."
            } else {
                "Move everything in this container to your pack."
            };
            self.tip = Some(("Loot All".into(), vec![line.into()]));
        }
        let mut last = r;
        if !state.loot_packs.is_empty() {
            let r = before(last.x - BUTTON_GAP * k, LOOT_PACK_W);
            last = r;
            let request = self.loot_bag.and_then(|b| loot_pack_request(state, b));
            if kit::button(p, ctx, r, "Loot Pack", request.is_some()) {
                out.requests.extend(request);
            }
            if ctx.input.hover(&r) {
                let line = if self.loot_bag.is_some() {
                    "Move everything in the pack shown to your pack."
                } else {
                    "Click a pack on the left to loot only that one."
                };
                self.tip = Some(("Loot Pack".into(), vec![line.into()]));
            }
        }
        if stores(state) {
            let r = before(last.x - BUTTON_GAP * k, BUTTON_W);
            last = r;
            let going = running(state).is_some_and(|r| r.kind == ItemRunKind::Deposit);
            let request = if going {
                Some(UiRequest::StopItemRun)
            } else {
                self.deposit_request(state, From::Pack(0))
            };
            let label = if going { "Stop" } else { "Deposit" };
            if kit::button(p, ctx, r, label, request.is_some()) {
                out.requests.extend(request);
            }
            if ctx.input.hover(&r) {
                let lines = if going {
                    vec!["Stops depositing.".to_owned()]
                } else {
                    deposit_tip()
                };
                self.tip = Some(("Deposit".into(), lines));
            }
        }
        last.x
    }

    /// The broom at the loot window's head, a stop square while a tidy goes: it tidies the slots
    /// shown.
    pub(super) fn chest_tidy_button(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        r: Rect,
        shown: ObjectId,
        out: &mut Outcome,
    ) {
        let going = running(state).is_some_and(|r| r.kind == ItemRunKind::TidyChest);
        let request = if going {
            Some(UiRequest::StopItemRun)
        } else {
            self.chest_tidy_request(state, shown)
        };
        let enabled = request.is_some();
        if kit::button_lit(p, ctx, r, "", enabled, going) {
            out.requests.extend(request);
        }
        let glyph = if going { glyphs::STOP } else { glyphs::BROOM };
        kit::glyph_label(p, ctx, r, glyph, "", enabled, going);
        if ctx.input.hover(&r) {
            let in_pack = self.loot_bag.is_some();
            let lines = if going {
                vec!["Stops tidying.".to_owned()]
            } else {
                tidy_tip(in_pack)
            };
            let title = if in_pack { "Tidy Pack" } else { "Tidy Chest" };
            self.tip = Some((title.into(), lines));
        }
    }

    /// The rows a menu opened on `item` gains from the open chest: on the chest or one of its
    /// packs, and on one of the player's own packs. Placed before the menu's others.
    pub(super) fn chest_rows(&self, state: &GameState, item: ObjectId) -> Vec<(ItemAct, bool)> {
        let Some((chest, _, _)) = &state.loot else {
            return Vec::new();
        };
        let store = stores(state);
        let mut rows = Vec::new();
        if *chest == item {
            let loot = super::items::loot_all_request(state).is_some() && idle(state);
            rows.push((ItemAct::LootAll, loot));
            if store {
                let from = |f| self.deposit_request(state, f).is_some();
                rows.push((ItemAct::DepositMain, from(From::Pack(0))));
                rows.push((ItemAct::DepositAll, from(From::All)));
                let tidy = self.chest_tidy_request(state, item).is_some();
                rows.push((ItemAct::TidyChest, tidy));
                if !state.loot_packs.is_empty() {
                    let tidy = self.whole_chest_tidy_request(state).is_some();
                    rows.push((ItemAct::TidyWholeChest, tidy));
                }
            }
        } else if state.loot_packs.iter().any(|(p, _)| p.id == item) {
            rows.push((ItemAct::LootPack, loot_pack_request(state, item).is_some()));
            if store {
                let tidy = self.chest_tidy_request(state, item).is_some();
                rows.push((ItemAct::TidyChestPack, tidy));
            }
        } else if let Some(i) = Self::pack_index(state, item).filter(|_| store) {
            let deposit = self.deposit_request(state, From::Pack(i)).is_some();
            rows.push((ItemAct::Deposit, deposit));
        }
        rows
    }

    /// What a row of [`Self::chest_rows`] asks when it is chosen on `item`.
    pub(super) fn chest_act(
        &self,
        state: &GameState,
        act: ItemAct,
        item: ObjectId,
    ) -> Option<UiRequest> {
        match act {
            ItemAct::LootAll => super::items::loot_all_request(state).filter(|_| idle(state)),
            ItemAct::LootPack => loot_pack_request(state, item),
            ItemAct::TidyChest | ItemAct::TidyChestPack => self.chest_tidy_request(state, item),
            ItemAct::TidyWholeChest => self.whole_chest_tidy_request(state),
            ItemAct::Deposit | ItemAct::DepositMain => {
                let index = Self::pack_index(state, item).unwrap_or(0);
                self.deposit_request(state, From::Pack(index))
            }
            ItemAct::DepositAll => self.deposit_request(state, From::All),
            _ => None,
        }
    }
}

/// A tooltip's first line and the list under it.
fn listed(first: &str, rest: &[&str]) -> Vec<String> {
    std::iter::once(first.to_owned())
        .chain(
            rest.iter()
                .map(|entry| format!("{}{entry}", kit::TOOLTIP_BULLET)),
        )
        .collect()
}

/// What the Deposit button's tooltip says it does.
#[must_use]
pub fn deposit_tip() -> Vec<String> {
    listed(
        "Adds the items in your main pack to the stacks of the same item in this chest and its packs.",
        &[
            "Items that do not fit on a stack stay with you.",
            "Items marked Keep or Junk stay with you.",
            "Right-click one of your packs, or the chest, to deposit from your other packs.",
            "Stops if you go into combat, move away or close the chest.",
        ],
    )
}

/// What the broom's tooltip says it does, on one of the chest's packs or on its own slots.
#[must_use]
pub fn tidy_tip(in_pack: bool) -> Vec<String> {
    listed(
        if in_pack {
            "Tidies the pack shown, one item at a time."
        } else {
            "Tidies the items lying in the chest, one item at a time."
        },
        &[
            "Joins part stacks of the same item.",
            "Sorts the items by kind and then by name.",
            "Right-click the chest to tidy its packs too.",
            "Stops if you go into combat, move away or close the chest.",
        ],
    )
}
