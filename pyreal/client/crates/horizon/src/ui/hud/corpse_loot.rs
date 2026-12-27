//! The loot icon after a selected corpse's name: a tied bag until this client has opened the
//! corpse, then an open one with things in it or an empty one, as the corpse was last seen.

use pyreal_client_contract::view::CorpseLoot;

use super::Hud;
use crate::draw::{Rect, WHITE};
use crate::ui::kit::Ctx;
use crate::ui::paint::Painter;

/// The room the icon and the gap before it take after the name, in layout units.
pub const WIDTH: f32 = 40.0;

/// The icon's side, in layout units.
const SIDE: f32 = 32.0;

/// The icon's picture.
#[must_use]
pub const fn piece(loot: CorpseLoot) -> &'static str {
    match loot {
        CorpseLoot::Unopened => "icon.loot-tied",
        CorpseLoot::Items(_) => "icon.loot-items",
        CorpseLoot::Empty => "icon.loot-empty",
    }
}

/// The icon's tooltip: whether the player has opened the corpse. The icon shows what was left.
#[must_use]
pub const fn words(loot: CorpseLoot) -> &'static str {
    match loot {
        CorpseLoot::Unopened => "Unlooted",
        CorpseLoot::Items(_) | CorpseLoot::Empty => "Looted",
    }
}

impl Hud {
    /// The icon for `loot` after a name ending at `name_end`, over a target bar at `y`.
    pub(super) fn loot_icon(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        loot: CorpseLoot,
        (name_end, y): (f32, f32),
    ) {
        let k = p.scale;
        let r = Rect::new(name_end + 8.0 * k, y - 31.0 * k, SIDE * k, SIDE * k);
        if let Some(icon) = p.piece(piece(loot)) {
            p.sprite(&icon, r, WHITE);
        }
        if ctx.over(&r) {
            ctx.hot = true;
            self.tip(words(loot).to_owned(), Vec::new());
        }
    }
}
