//! A pane beside a list whose words scroll where they are taller than it.

use std::hash::{BuildHasher as _, BuildHasherDefault, DefaultHasher, Hash};

use crate::draw::Rect;
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::Painter;

/// How far a pane is scrolled, and how tall what it shows was when last drawn.
#[derive(Debug, Default, Clone, Copy)]
pub(super) struct ReadingPane {
    of: Option<u64>,
    offset: f32,
    height: f32,
}

impl ReadingPane {
    /// Begin drawing what `of` names in `area`, from its top when it was not what was shown
    /// before: where to draw it, its width clear of the scroll bar while there is one.
    pub(super) fn begin(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        area: Rect,
        of: impl Hash,
    ) -> Rect {
        let of = BuildHasherDefault::<DefaultHasher>::default().hash_one(of);
        if self.of != Some(of) {
            *self = Self {
                of: Some(of),
                ..Self::default()
            };
        }
        let offset = kit::scroll(p, ctx, area, self.height, &mut self.offset);
        let bar = if self.height > area.h {
            (kit::scrollbar_width(p).unwrap_or(4.0) + 6.0) * p.scale
        } else {
            0.0
        };
        p.list.push_clip(area);
        Rect::new(area.x, area.y - offset, area.w - bar, area.h)
    }

    /// End what was drawn from `inner`'s top down to `bottom`.
    pub(super) fn end(&mut self, p: &mut Painter<'_>, inner: Rect, bottom: f32) {
        p.list.pop_clip();
        self.height = bottom - inner.y;
    }
}
