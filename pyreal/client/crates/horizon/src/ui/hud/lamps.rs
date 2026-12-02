//! The status row's lamps after the effects: spell components carried at or below their warning,
//! vitae while death's penalty lasts, and burden while more is carried than can be, each opening
//! its window on a click.

use super::Hud;
use crate::art::AcArt as _;
use crate::art::Family;
use crate::draw::{Rect, WHITE};
use crate::ui::game::GameState;
use crate::ui::kit::Ctx;
use crate::ui::paint::{Align, Painter, TextStyle};
use crate::ui::panels::info::{self, Ask};

impl Hud {
    /// The lamps, leftwards from `x` (the left edge of the next icon), `size` tall.
    pub(super) fn lamps(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        x: f32,
        size: f32,
        pitch: f32,
    ) {
        let k = p.scale;
        let mut x = x;
        let label = TextStyle::new(Family::Numerals, 12.0, 0xFFFF_FFFF).edge(0xFF00_0000);
        for c in state.low_components.iter().take(MOST_COMPONENTS) {
            let r = Rect::new(x, 44.0 * k, size, size);
            p.fill(r, 0xC020_1810);
            if let Some(icon) = c.icon.and_then(|d| p.art.ac_component(d.0)) {
                p.sprite(&icon, r, WHITE);
            }
            let rim = if c.carried > 0 { LOW_RIM } else { OUT_RIM };
            p.fill(Rect::new(r.x, r.bottom() - 3.0 * k, r.w, 3.0 * k), rim);
            p.text_in(
                &label,
                Rect::new(r.x - 8.0 * k, r.bottom(), r.w + 16.0 * k, 16.0 * k),
                Align::Centre,
                &c.carried.to_string(),
            );
            if ctx.over(&r) {
                self.tip(c.name.clone(), component_tip(c));
                if ctx.input.clicked(&r) {
                    self.asks.push(Ask::Components);
                }
            }
            x -= pitch;
        }
        if let Some(v) = state.vitae.filter(|v| *v < 1.0) {
            let pct = pyreal_primitives::num::to_i32(((1.0 - v) * 100.0).round());
            let r = lamp(p, x, size, "status.vitae", info::VITAE_ICON, 0xC060_1818);
            p.text_in(
                &label,
                Rect::new(r.x - 8.0 * k, r.bottom(), r.w + 16.0 * k, 16.0 * k),
                Align::Centre,
                &format!("{pct}%"),
            );
            if ctx.over(&r) {
                self.tip(
                    "Vitae",
                    vec![format!("{pct}% vitae penalty. Click for details.")],
                );
                if ctx.input.clicked(&r) {
                    self.asks.push(Ask::Vitae);
                }
            }
            x -= pitch;
        }
        if let Some(icon) = info::burden_icon(state.burden) {
            let load = state.burden.unwrap_or(0.0);
            let own = if load >= 2.0 {
                "status.overburden"
            } else {
                "status.burden"
            };
            let r = lamp(p, x, size, own, icon, 0xC060_4018);
            p.text_in(
                &label,
                Rect::new(r.x - 8.0 * k, r.bottom(), r.w + 16.0 * k, 16.0 * k),
                Align::Centre,
                &crate::ui::panels::burden_percent(load),
            );
            if ctx.over(&r) {
                let what = if load >= 2.0 {
                    "Overburdened"
                } else {
                    "Burdened"
                };
                self.tip(
                    what,
                    vec![format!(
                        "Carrying {} of what you can. Click for details.",
                        crate::ui::panels::burden_percent(load)
                    )],
                );
                if ctx.input.clicked(&r) {
                    self.asks.push(Ask::Burden);
                }
            }
        }
    }
}

/// A lamp whose right edge is where the next effect icon's would be (`x + size`): the
/// interface's own icon `own`, square; else the game's picture `icon` at its own proportions and
/// `size` tall, or a plain square of `ground` without it. Where it was drawn.
/// The most low components shown on the status row.
pub const MOST_COMPONENTS: usize = 8;

/// The foot of a low component's icon, and of one there is none of.
const LOW_RIM: u32 = 0xFFE8_A040;
const OUT_RIM: u32 = 0xFFE0_4040;

/// A low component's tooltip lines.
#[must_use]
pub fn component_tip(c: &crate::ui::panels::component_watch::LowComponent) -> Vec<String> {
    let carried = match c.carried {
        0 => "You have none left.".to_owned(),
        1 => "You have 1 left.".to_owned(),
        n => format!("You have {n} left."),
    };
    vec![
        carried,
        format!("You asked to be warned at {}.", c.warn),
        "Click to see your spell components.".to_owned(),
    ]
}

fn lamp(p: &mut Painter<'_>, x: f32, size: f32, own: &str, icon: u32, ground: u32) -> Rect {
    let right = x + size;
    let at = |w: f32| Rect::new(right - w, 44.0 * p.scale, w, size);
    if let Some(s) = p.piece(own) {
        let r = at(size);
        p.sprite(&s, r, WHITE);
        return r;
    }
    match p.art.ac_icon(icon) {
        Some(s) => {
            let w = if s.h > 0.0 { size * s.w / s.h } else { size };
            let r = at(w);
            p.sprite(&s, r, WHITE);
            r
        }
        None => {
            let r = at(size);
            p.fill(r, ground);
            r
        }
    }
}
