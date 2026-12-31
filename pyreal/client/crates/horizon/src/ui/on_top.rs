//! The parts of the HUD the player keeps always on top: over every window, and so first to the
//! pointer there.
//!
//! The HUD draws before the windows and answers the pointer before them. A part on top draws in
//! its turn, and what it drew is lifted out of the list ([`OnTop::close`]) and laid back once the
//! windows are drawn ([`OnTop::lay`]), in the order the HUD draws its parts. What it covers is
//! the shape of what it drew, not the box round it, so a window is still seen and used through a
//! gap in it.
//!
//! One division of the screen, made as the frame begins ([`OnTop::begin_frame`]) from the shapes
//! and the popups of the frame before, says for the whole frame which surface has the pointer: a
//! part on top where its shape is, but for the lists and menus still in sight ([`in_sight`]),
//! which stand over it. The same popups are cut out of the part as it is laid.

use crate::draw::{Lifted, Quad, Rect};
use crate::ui::input::Popup;
use crate::ui::kit::{Ctx, Drop};
use crate::ui::paint::Painter;
use crate::ui::surface;

/// The layers of the chat's suggestions and menus, which go on top with the log window they are of.
pub const LOG_SUGGESTIONS: &str = "chat suggestions";
pub const LOG_MENUS: &str = "chat menus";
/// The layout name of the list the popped-out windows' icon opens.
pub const POPPED_LIST: &str = "popouts list";

/// The most rectangles a part's shape is told by; one of more is the box round it.
const MOST: usize = 256;

/// A part as drawn this frame, waiting for the windows to be drawn.
#[derive(Debug)]
struct Part {
    name: String,
    drawn: Lifted,
    drops: Vec<(Rect, Option<Drop>)>,
}

/// A part on top being drawn: where it began, and what it was lent in place of.
#[derive(Debug)]
pub struct Open {
    name: String,
    quads: usize,
    backdrops: usize,
    drops: usize,
    popups: usize,
    occluders: Vec<Rect>,
    surface: crate::ui::input::Surface,
}

/// The parts on top, from frame to frame.
#[derive(Debug, Default)]
pub struct OnTop {
    /// None is on top for now: the HUD Layout window is open, or the plugins' HUDs are unlocked.
    pub held: bool,
    parts: Vec<Part>,
    /// Each part's shape this frame, in drawing order, and the frame before's.
    shapes: Vec<(String, Vec<Rect>)>,
    last: Vec<(String, Vec<Rect>)>,
    /// What stands over the parts this frame: popups in sight, and what is over every window.
    over: Vec<Rect>,
    windows: Vec<Rect>,
    cover: Vec<Rect>,
    /// The part that has the pointer.
    owner: Option<String>,
    /// The quads laid last, in the frame's list.
    laid: std::ops::Range<usize>,
}

/// The parts of `popups` in sight, with `windows` the open ones, bottom to top: a window's popup
/// under the windows over it, any other under every window.
#[must_use]
pub fn in_sight(popups: &[Popup], windows: &[(u64, Rect)]) -> Vec<Rect> {
    popups
        .iter()
        .filter(|p| !p.modal && p.by.z < surface::ON_TOP_Z)
        .flat_map(|p| {
            let from = windows
                .iter()
                .rposition(|(key, _)| *key == p.by.key)
                .map_or(0, |at| at + 1);
            let over: Vec<Rect> = windows[from..].iter().map(|(_, r)| *r).collect();
            p.rect.less(&over)
        })
        .collect()
}

/// What `rects` cover, in as few rectangles as tell it closely: the gaps between letters and
/// between slots are covered too.
fn shape(rects: impl Iterator<Item = Rect>, k: f32) -> Vec<Rect> {
    let holds = |o: &Rect, r: &Rect| {
        o.x <= r.x && o.y <= r.y && r.right() <= o.right() && r.bottom() <= o.bottom()
    };
    // The box round the two, when it covers little that neither does.
    let joined = |a: &Rect, b: &Rect| {
        let (x, y) = (a.x.min(b.x), a.y.min(b.y));
        let both = Rect::new(
            x,
            y,
            a.right().max(b.right()) - x,
            a.bottom().max(b.bottom()) - y,
        );
        let shared = a.intersect(b).map_or(0.0, |s| s.w * s.h);
        let more = both.w * both.h - (a.w * a.h + b.w * b.h - shared);
        let least = (a.w * a.h).min(b.w * b.h);
        (more <= (256.0 * k * k).max(least * 0.5)).then_some(both)
    };
    let mut out: Vec<Rect> = Vec::new();
    for mut r in rects.filter(|r| r.w > 0.0 && r.h > 0.0) {
        if out.iter().any(|o| holds(o, &r)) {
            continue;
        }
        while let Some((i, both)) = out
            .iter()
            .enumerate()
            .find_map(|(i, o)| joined(o, &r).map(|b| (i, b)))
        {
            out.swap_remove(i);
            r = both;
        }
        out.push(r);
    }
    if out.len() > MOST {
        return out
            .iter()
            .copied()
            .reduce(|a, b| {
                let (x, y) = (a.x.min(b.x), a.y.min(b.y));
                let (x1, y1) = (a.right().max(b.right()), a.bottom().max(b.bottom()));
                Rect::new(x, y, x1 - x, y1 - y)
            })
            .into_iter()
            .collect();
    }
    out
}

/// Where `q` shows, or `None` where it is all but clear.
fn seen(q: &Quad) -> Option<Rect> {
    if q.colour >> 24 < 0x10 {
        return None;
    }
    match q.clip {
        Some(c) => q.dst.intersect(&c),
        None => Some(q.dst),
    }
}

fn has(rects: &[Rect], (x, y): (f32, f32)) -> bool {
    rects.iter().any(|r| r.contains(x, y))
}

impl OnTop {
    /// A frame begins, with `windows` open, bottom to top, last frame's `popups`, and `fixed` over
    /// every window.
    pub fn begin_frame(
        &mut self,
        windows: &[(u64, Rect)],
        popups: &[Popup],
        fixed: impl Iterator<Item = Rect>,
        mouse: (f32, f32),
    ) {
        self.parts.clear();
        self.last = std::mem::take(&mut self.shapes);
        if self.held {
            self.last.clear();
        }
        self.windows = windows.iter().map(|(_, r)| *r).collect();
        self.over = in_sight(popups, windows);
        self.over.extend(fixed);
        self.cover = self
            .last
            .iter()
            .flat_map(|(_, s)| s)
            .flat_map(|r| r.less(&self.over))
            .collect();
        // A list a part on top opened is over the other parts.
        let by_list = popups
            .iter()
            .rev()
            .filter(|p| p.by.z == surface::ON_TOP_Z && p.rect.contains(mouse.0, mouse.1))
            .find_map(|p| {
                self.last
                    .iter()
                    .find(|(n, _)| surface::on_top(n).key == p.by.key)
            });
        self.owner = has(&self.cover, mouse)
            .then(|| {
                by_list
                    .or_else(|| self.last.iter().rev().find(|(_, s)| has(s, mouse)))
                    .map(|(n, _)| n.clone())
            })
            .flatten();
    }

    /// Where the parts on top have the pointer this frame, from every window and from the rest of
    /// the HUD.
    #[must_use]
    pub fn cover(&self) -> &[Rect] {
        &self.cover
    }

    /// The part on top that has the pointer.
    #[must_use]
    pub fn owner(&self) -> Option<&str> {
        self.owner.as_deref()
    }

    /// Which of the frame's quads are the parts on top, laid over the windows.
    #[must_use]
    pub fn laid(&self) -> std::ops::Range<usize> {
        self.laid.clone()
    }

    /// What takes the pointer from part `name`: the popups over it, the parts on top drawn after
    /// it, and the windows where it shows nothing.
    fn above(&self, name: &str, popups: &[Popup]) -> Vec<Rect> {
        let at = self.last.iter().position(|(n, _)| n == name);
        let own = at.map_or(&[][..], |i| &self.last[i].1);
        let key = surface::on_top(name).key;
        let lists: Vec<Rect> = popups
            .iter()
            .filter(|p| p.by.key == key)
            .map(|p| p.rect)
            .collect();
        let later = self.last.iter().skip(at.map_or(0, |i| i + 1));
        self.over
            .iter()
            .copied()
            .chain(later.flat_map(|(_, s)| s).flat_map(|r| r.less(&lists)))
            .chain(self.windows.iter().flat_map(|w| w.less(own)))
            .collect()
    }

    /// Part `name`, on top, begins to draw.
    pub fn open(&self, name: &str, p: &Painter<'_>, ctx: &mut Ctx<'_>) -> Open {
        let above = self.above(name, &ctx.input.popups_last);
        let open = Open {
            name: name.to_owned(),
            quads: p.list.quads.len(),
            backdrops: p.list.backdrops.len(),
            drops: ctx.drops.len(),
            popups: ctx.input.popups.len(),
            occluders: std::mem::replace(&mut ctx.input.occluders, above),
            surface: ctx.input.surface,
        };
        ctx.input.surface = surface::on_top(name);
        open
    }

    /// The part is drawn: it is taken out of the list until the windows are.
    pub fn close(&mut self, open: Open, p: &mut Painter<'_>, ctx: &mut Ctx<'_>) {
        ctx.input.occluders = open.occluders;
        ctx.input.surface = open.surface;
        let drawn = p.list.lift(open.quads, open.backdrops);
        let drops: Vec<_> = ctx.drops.drain(open.drops.min(ctx.drops.len())..).collect();
        let popups = ctx.input.popups.iter().skip(open.popups).map(|p| p.rect);
        let rects = popups.chain(drawn.quads().iter().filter_map(seen));
        self.shapes.push((open.name.clone(), shape(rects, p.scale)));
        self.parts.push(Part {
            name: open.name,
            drawn,
            drops,
        });
    }

    /// The windows are drawn: the parts on top go over them, under the popups in sight and what is
    /// in sight of `menus`, drawn under the windows.
    pub fn lay(
        &mut self,
        windows: &[(u64, Rect)],
        menus: &[Rect],
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
    ) {
        self.laid = p.list.quads.len()..p.list.quads.len();
        if self.parts.is_empty() {
            return;
        }
        let mouse = ctx.input.mouse;
        let mut over = in_sight(&ctx.input.popups, windows);
        let open: Vec<Rect> = windows.iter().map(|(_, r)| *r).collect();
        over.extend(menus.iter().flat_map(|m| m.less(&open)));
        let on_window = has(&self.windows, mouse);
        let mut under = false;
        for (i, part) in std::mem::take(&mut self.parts).into_iter().enumerate() {
            let key = surface::on_top(&part.name).key;
            // The lists of the parts before it stand over it.
            let lists = ctx.input.popups.iter().filter(|p| {
                p.by.key != key
                    && self.shapes[..i.min(self.shapes.len())]
                        .iter()
                        .any(|(n, _)| surface::on_top(n).key == p.by.key)
            });
            let holes: Vec<Rect> = over.iter().copied().chain(lists.map(|p| p.rect)).collect();
            p.list.lay(part.drawn, &holes);
            // What it covers takes no drop but its own: a window, a part or a slot of the HUD.
            let takes = |d: &(Rect, Option<Drop>)| d.0.contains(mouse.0, mouse.1);
            if self.owner.as_deref() == Some(part.name.as_str())
                && (on_window || under || ctx.drops.iter().any(takes))
            {
                self.block(mouse, ctx);
            }
            under |= self
                .last
                .iter()
                .any(|(n, s)| *n == part.name && has(s, mouse));
            ctx.drops.extend(part.drops);
        }
        self.laid.end = p.list.quads.len();
        if under && self.owner.is_none() {
            // A list over the part takes the drop.
            let on: Vec<Rect> = self.over.clone();
            ctx.drops.extend(
                on.into_iter()
                    .filter(|r| r.contains(mouse.0, mouse.1))
                    .map(|r| (r, None)),
            );
        }
        // Nor does the world see the pointer through a part laid over a window.
        if self.owner.is_some() && on_window {
            ctx.hot = true;
        }
    }

    fn block(&self, (x, y): (f32, f32), ctx: &mut Ctx<'_>) {
        let on = self.cover.iter().filter(|r| r.contains(x, y));
        ctx.drops.extend(on.map(|r| (*r, None)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::input::Surface;

    #[test]
    fn a_shape_closes_the_gaps_between_letters_and_leaves_a_window_s_worth_of_gap_open() {
        let letters = (0..6u8).map(|i| Rect::new(f32::from(i) * 10.0, 0.0, 7.0, 12.0));
        assert_eq!(shape(letters, 1.0), [Rect::new(0.0, 0.0, 57.0, 12.0)]);
        let apart = [
            Rect::new(0.0, 0.0, 50.0, 50.0),
            Rect::new(150.0, 0.0, 50.0, 50.0),
        ];
        assert_eq!(shape(apart.into_iter(), 1.0).len(), 2);
    }

    #[test]
    fn a_popup_is_in_sight_where_no_window_over_its_own_covers_it() {
        let popup = |key: u64, z: u32| Popup {
            rect: Rect::new(0.0, 0.0, 10.0, 10.0),
            by: Surface { key, z },
            modal: false,
        };
        let windows = [
            (1, Rect::new(0.0, 0.0, 5.0, 10.0)),
            (2, Rect::new(5.0, 0.0, 5.0, 10.0)),
        ];
        let seen = |p: Popup| in_sight(&[p], &windows);
        assert_eq!(seen(popup(1, 3)), [Rect::new(0.0, 0.0, 5.0, 10.0)]);
        assert_eq!(seen(popup(2, 4)), [Rect::new(0.0, 0.0, 10.0, 10.0)]);
        assert!(seen(popup(9, surface::HUD_Z)).is_empty(), "the HUD's own");
        let over = popup(9, surface::OVER_WINDOWS.z);
        assert!(seen(over).is_empty(), "drawn after the parts on top");
    }
}
