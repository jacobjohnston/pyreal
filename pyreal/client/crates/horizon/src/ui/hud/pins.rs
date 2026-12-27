//! DreamWeave's pins on the radar: each in its color where it stands while it is in reach, else on
//! the rim the way to it.

use pyreal_primitives::num::math::{cosf, sinf};

use super::Hud;
use crate::draw::Rect;
use crate::ui::game::GameState;
use crate::ui::kit::Ctx;
use crate::ui::paint::Painter;
use crate::ui::panels::dreamweave::native::pins_page::draw_pin;
use crate::ui::panels::dreamweave::pins::TIP;
use crate::ui::waypoint::distance_text;

impl Hud {
    /// The shown pins on the minimap `r` turned to `heading` with `range` metres to its rim.
    pub(super) fn minimap_pins(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        (r, heading, range): (Rect, f32, f32),
    ) {
        self.pin_marks.clear();
        let Some(here) = state.here.filter(|_| !state.in_dungeon) else {
            return;
        };
        let k = p.scale;
        let centre = (r.x + r.w / 2.0, r.y + r.h / 2.0);
        // The blips' own scale in reach; on the rim, just outside them.
        let (radius, rim) = (r.w / 2.0 - 16.0 * k, r.w / 2.0 - 10.0 * k);
        let mut named = None;
        for (pin, w) in &self.pins {
            let (bearing, metres) = w.way_from(here);
            let a = bearing - heading.to_radians();
            #[allow(clippy::cast_possible_truncation)] // LINT-OK: metres within the world.
            let reach = metres as f32 / range;
            let out = if reach < 1.0 { reach * radius } else { rim };
            let (x, y) = (centre.0 + sinf(a) * out, centre.1 - cosf(a) * out);
            // In reach its tip is on the place; on the rim its middle is.
            let (side, tip) = if reach < 1.0 {
                (18.0 * k, TIP)
            } else {
                (13.0 * k, 0.5)
            };
            let at = Rect::new(x - side / 2.0, y - side * tip, side, side);
            draw_pin(p, pin, at, 1.0);
            self.pin_marks.push((pin.slot, at));
            if ctx.over(&at) {
                let lines = vec![format!("{} away.", distance_text(metres))];
                named = Some((pin.name(), lines));
            }
        }
        if let Some((name, lines)) = named {
            self.tip(name, lines);
        }
    }
}
