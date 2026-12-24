//! The loot icon after a selected corpse's name: a tied bag until this client has opened the
//! corpse, then an open one with things in it and how many in a badge, or an empty one.

use pyreal_client_contract::view::CorpseLoot;

use super::Hud;
use crate::art::Family;
use crate::draw::{Rect, WHITE};
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Align, Painter, TextStyle};

/// The room the icon, its badge and the gap before it take after the name, in layout units.
pub const WIDTH: f32 = 76.0;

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

/// The icon's tooltip.
#[must_use]
pub fn words(loot: CorpseLoot) -> String {
    match loot {
        CorpseLoot::Unopened => "Loot Not Opened".to_owned(),
        CorpseLoot::Items(1) => "Loot Opened (1 Item to Loot)".to_owned(),
        CorpseLoot::Items(n) => format!("Loot Opened ({n} Items to Loot)"),
        CorpseLoot::Empty => "Loot Opened (Empty)".to_owned(),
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
        if let CorpseLoot::Items(n) = loot {
            let style = TextStyle::new(Family::Numerals, 11.0, kit::SELECT_CORE).edge(0xFF00_0000);
            let text = n.to_string();
            let w = p.measure(&style, &text).max(7.0 * k) + 7.0 * k;
            let h = 14.0 * k;
            let badge = Rect::new(r.right() - 6.0 * k, r.bottom() - h, w, h);
            p.fill_as_is(badge, crate::ui::GROUP_BADGE);
            p.outline(badge, k, kit::SELECT_GLOW);
            p.text_in(&style, badge, Align::Centre, &text);
        }
        if ctx.over(&r) {
            ctx.hot = true;
            self.tip(words(loot), Vec::new());
        }
    }
}
