//! A tab with its top corners rounded, for the spell bar: the two corners are the halves of a
//! white half disc and half ring made once per size and tinted, the rest plain fills.

use pyreal_ui_kit::art::{Sprite, TexId, TexRef};
use pyreal_ui_kit::vector::{rasterise, Canvas};

use crate::draw::{Argb, Rect, WHITE};
use crate::ui::paint::Painter;

/// The corners' two pictures, made again only for another art, radius or edge width.
#[derive(Debug, Default)]
pub struct RoundedTab {
    /// The art they belong to (by address), their radius and edge width, the fill and the edge.
    made: Option<(usize, u32, u32, TexId, TexId)>,
}

impl RoundedTab {
    /// A tab over `r` in `ground`, edged `width` wide in `edge`, its top corners `radius` round.
    pub fn draw(
        &mut self,
        p: &mut Painter<'_>,
        r: Rect,
        (radius, width): (f32, f32),
        (ground, edge): (Argb, Argb),
    ) {
        let radius = radius.round().max(1.0);
        let (fill, line) = self.corners(p, radius, width);
        let flat = r.w - 2.0 * radius;
        let side = r.h - radius;
        p.fill(Rect::new(r.x, r.y + radius, r.w, side), ground);
        p.fill(Rect::new(r.x + radius, r.y, flat, radius), ground);
        Self::pair(p, fill, r, radius, ground);
        p.fill(Rect::new(r.x + radius, r.y, flat, width), edge);
        p.fill(Rect::new(r.x, r.bottom() - width, r.w, width), edge);
        p.fill(Rect::new(r.x, r.y + radius, width, side), edge);
        p.fill(
            Rect::new(r.right() - width, r.y + radius, width, side),
            edge,
        );
        Self::pair(p, line, r, radius, edge);
    }

    /// Both top corners of `r` from the halves of picture `tex`, in `colour` as a fill takes it.
    fn pair(p: &mut Painter<'_>, tex: TexId, r: Rect, radius: f32, colour: Argb) {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let side = radius as u32;
        let whole = Sprite::whole(&TexRef {
            id: tex,
            scale: 1.0,
            width: 2 * side,
            height: side,
        });
        let colour = p.art.fill_colour(colour);
        for (from, x) in [(0.0, r.x), (radius, r.right() - radius)] {
            let half = whole.sub(from, 0.0, radius, radius);
            p.sprite(&half, Rect::new(x, r.y, radius, radius), colour);
        }
    }

    fn corners(&mut self, p: &mut Painter<'_>, radius: f32, width: f32) -> (TexId, TexId) {
        let art = std::ptr::from_ref(p.art) as usize;
        let size = (radius.to_bits(), width.to_bits());
        if let Some((of, r, w, fill, line)) = self.made {
            if (of, r, w) == (art, size.0, size.1) {
                return (fill, line);
            }
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let side = radius as u32;
        let picture = |c: &Canvas| rasterise(&c.ops, (0.0, 0.0), 2 * side, side);
        let mut disc = Canvas::new();
        disc.add_circle_filled((radius, radius), radius, WHITE, 64);
        let mut ring = Canvas::new();
        // The ring's stroke is centred half a pixel inside the radius given.
        let outer = radius - (width - 1.0) / 2.0;
        ring.add_circle((radius, radius), outer, WHITE, 64, width);
        let (fill, line) = match self.made {
            Some((of, _, _, fill, line)) if of == art => {
                p.art.replace_image(fill, picture(&disc));
                p.art.replace_image(line, picture(&ring));
                (fill, line)
            }
            _ => (
                p.art.add_image(picture(&disc)),
                p.art.add_image(picture(&ring)),
            ),
        };
        self.made = Some((art, size.0, size.1, fill, line));
        (fill, line)
    }
}
