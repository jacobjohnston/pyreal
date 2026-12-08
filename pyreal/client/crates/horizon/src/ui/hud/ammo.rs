//! The ammunition slot over the stance button in the missile stance: the arrows, bolts or darts
//! equipped and how many are left, or a thrown weapon's own stack. Part of the stance element, so
//! it moves with the button. Show Ammunition in Combat turns it off.

use super::Hud;
use crate::art::AcArt as _;
use crate::draw::{Rect, WHITE};
use crate::ui::game::{GameState, Item};
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::Painter;
use crate::ui::panels::Windows;
use pyreal_rules::slots::loc;

/// The slot's side, in layout units, and its gap over the stance button.
pub const SIDE: f32 = 40.0;
pub const GAP: f32 = 4.0;

/// What the ammunition slot shows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Shown<'a> {
    /// The ammunition equipped, or a thrown weapon, which is its own.
    Item(&'a Item),
    /// A launcher with no ammunition equipped, and what it shoots, as "arrows".
    Empty(&'static str),
}

/// What the slot shows for `state`: in the missile stance only, with a missile weapon wielded.
#[must_use]
pub fn shown(state: &GameState) -> Option<Shown<'_>> {
    if state.combat_mode != pyreal_client_contract::combat_mode::MISSILE {
        return None;
    }
    let weapon = state
        .equipped
        .iter()
        .find(|e| e.worn & loc::MISSILE_WEAPON != 0)?;
    if weapon.ammo_type == 0 {
        return Some(Shown::Item(weapon));
    }
    Some(
        state
            .equipped
            .iter()
            .find(|e| e.worn & loc::MISSILE_AMMO != 0)
            .map_or(Shown::Empty(ammo_word(weapon.ammo_type)), Shown::Item),
    )
}

/// What a launcher of `ammo_type` shoots, as a sentence names it.
#[must_use]
pub const fn ammo_word(ammo_type: u16) -> &'static str {
    // Plain, crystal and chorizite: arrows 0x1, 0x8, 0x40; bolts 0x2, 0x10, 0x80; darts the rest.
    if ammo_type & 0x49 != 0 {
        "arrows"
    } else if ammo_type & 0x92 != 0 {
        "bolts"
    } else if ammo_type & 0x124 != 0 {
        "darts"
    } else {
        "ammunition"
    }
}

/// The lines its tooltip shows: the count left, or that none is equipped.
#[must_use]
pub fn tip(shown: Shown<'_>) -> (String, String) {
    match shown {
        Shown::Item(item) => (
            item.name.clone(),
            format!("You have {} left.", item.stack.unwrap_or(1).max(1)),
        ),
        Shown::Empty(word) => ("Ammunition".into(), format!("You have no {word} equipped.")),
    }
}

/// The slot's place centred over `button`, at `k` screen pixels a layout unit.
pub(super) fn over(button: Rect, k: f32) -> Rect {
    let side = SIDE * k;
    Rect::new(
        button.x + button.w / 2.0 - side / 2.0,
        button.y - GAP * k - side,
        side,
        side,
    )
}

impl Hud {
    /// Whether the slot is up this frame, for what stands over the stance button to make room.
    pub(super) fn ammo_up(&self, state: &GameState) -> bool {
        self.combat_ammo && shown(state).is_some()
    }

    /// The slot at `r`.
    pub(super) fn ammo_slot(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        windows: &Windows,
        r: Rect,
    ) {
        if !self.combat_ammo {
            return;
        }
        let Some(what) = shown(state) else {
            return;
        };
        p.backdrop(kit::slot_bounds(p, r));
        let icon = match what {
            Shown::Item(item) => p.art.ac_item(item),
            Shown::Empty(_) => None,
        };
        kit::icon_slot(p, ctx, r, icon.as_ref(), WHITE);
        match what {
            // As the shortcut bar's tile shows it: its marks and its stack's size.
            Shown::Item(item) => {
                windows.tile_marks(p, state, r, item, ctx.colours.edge());
            }
            // An empty slot shows faintly what goes in it, as the Character window's does.
            Shown::Empty(_) => {
                if let Some(ghost) = p.piece("slot.placeholder.ammo") {
                    p.sprite(
                        &ghost,
                        kit::icon_rect(r),
                        crate::draw::with_alpha(WHITE, 0.6),
                    );
                }
            }
        }
        // Ammunition dropped on it is equipped.
        ctx.drops.push((
            r,
            Some(
                pyreal_client_contract::view::DropTarget::EquipLocation {
                    mask: loc::MISSILE_AMMO,
                    side: 0,
                }
                .into(),
            ),
        ));
        if ctx.over(&r) {
            let (title, line) = tip(what);
            self.tip(title, vec![line]);
        }
    }
}
