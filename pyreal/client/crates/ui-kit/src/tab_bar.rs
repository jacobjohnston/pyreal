//! A row of tabs too narrow for its titles: it scrolls sideways under an arrow at each end, by the
//! arrows or the wheel, and brings the shown tab into view when another is shown or the row
//! changes width.

use std::hash::{Hash, Hasher};

use crate::draw::{with_alpha, Rect};
use crate::paint::Painter;
use crate::widgets::{side_arrow, Ctx};

/// The room each arrow takes, how much of the tab past the shown one stays in sight, and how far
/// a notch of the wheel goes, in layout units.
const ARROW: f32 = 22.0;
const PEEK: f32 = 22.0;
const NOTCH: f32 = 60.0;

/// How far tabs stand over each other, in layout units.
pub(crate) const OVERLAP: f32 = 4.0;

/// A scrolled row of tabs, kept from frame to frame while it is drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TabBar {
    key: u64,
    /// How far it is scrolled, in layout units.
    at: f32,
    /// The tab shown and the row's width when last drawn.
    shown: usize,
    width: f32,
    drawn: bool,
}

/// The rows of tabs that are scrolled.
#[derive(Debug, Clone, Default)]
pub struct TabBars(Vec<TabBar>);

impl TabBars {
    /// A new frame: a row no longer drawn is forgotten.
    pub(crate) fn next_frame(&mut self) {
        self.0.retain_mut(|b| std::mem::take(&mut b.drawn));
    }

    fn find(&self, key: u64) -> Option<&TabBar> {
        self.0.iter().find(|b| b.key == key)
    }

    fn keep(&mut self, bar: TabBar) {
        match self.0.iter_mut().find(|b| b.key == bar.key) {
            Some(b) => *b = bar,
            None => self.0.push(bar),
        }
    }
}

/// The row of `labels` on surface `surface`; a count in a title may change.
fn key(surface: u64, labels: &[&str]) -> u64 {
    let mut h = std::hash::DefaultHasher::new();
    surface.hash(&mut h);
    for l in labels {
        l.chars()
            .filter(|c| c.is_alphabetic())
            .for_each(|c| c.hash(&mut h));
        0_u8.hash(&mut h);
    }
    h.finish()
}

/// Where a row's tabs stand: across all of it, or moved by `offset` behind `view` between arrows.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Laid {
    /// Where the tabs show.
    pub view: Rect,
    /// How far they are moved left, in screen pixels.
    pub offset: f32,
    /// How wide they are together, in screen pixels.
    whole: f32,
    pub scrolls: bool,
}

impl Laid {
    /// How far the tabs can be moved.
    fn most(&self) -> f32 {
        (self.whole - self.view.w).max(0.0)
    }

    /// Where the tab at `place` along the row, of `widths`, is drawn.
    pub fn tab(&self, r: Rect, widths: &[f32], place: usize, k: f32) -> Rect {
        let x = starts(widths, k).nth(place).unwrap_or(0.0);
        let w = widths.get(place).copied().unwrap_or(0.0);
        Rect::new(self.view.x + x - self.offset, r.y, w, r.h)
    }
}

/// Where each tab starts along the row.
fn starts(widths: &[f32], k: f32) -> impl Iterator<Item = f32> + '_ {
    widths.iter().scan(0.0, move |x, w| {
        let at = *x;
        *x += w - OVERLAP * k;
        Some(at)
    })
}

/// How the tabs `widths` wide stand over `r`, before this frame's input moves them.
fn place(r: Rect, widths: &[f32], k: f32, at: f32) -> Laid {
    let whole = starts(widths, k).last().unwrap_or(0.0) + widths.last().copied().unwrap_or(0.0);
    let scrolls = widths.len() > 1 && whole > r.w + 0.5;
    let arrow = if scrolls { ARROW * k } else { 0.0 };
    let mut laid = Laid {
        view: Rect::new(r.x + arrow, r.y, (r.w - 2.0 * arrow).max(0.0), r.h),
        offset: 0.0,
        whole,
        scrolls,
    };
    if scrolls {
        laid.offset = (at * k).clamp(0.0, laid.most());
    }
    laid
}

/// How a row of tabs drawn this frame over `r` stands.
pub(crate) fn stands(
    input: &crate::input::InputFrame,
    r: Rect,
    labels: &[&str],
    widths: &[f32],
    k: f32,
) -> Laid {
    let bar = input.tab_bars.find(key(input.surface.key, labels));
    place(r, widths, k, bar.map_or(0.0, |b| b.at))
}

/// Move the row by this frame's input and draw its arrows; where its tabs stand. `stepped`: the
/// pad's shoulder buttons turn it, so its arrows are no stops for the pad's focus.
pub(crate) fn scroll(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    r: Rect,
    labels: &[&str],
    widths: &[f32],
    selected: usize,
    stepped: bool,
) -> Laid {
    let k = p.scale;
    let mut laid = stands(ctx.input, r, labels, widths, k);
    if !laid.scrolls {
        return laid;
    }
    let key = key(ctx.input.surface.key, labels);
    let was = ctx.input.tab_bars.find(key).copied();
    let most = laid.most();
    let (view, peek) = (laid.view, PEEK * k);
    let span = |i: usize| {
        let from = starts(widths, k).nth(i).unwrap_or(0.0);
        (from, from + widths.get(i).copied().unwrap_or(0.0))
    };
    // Another tab shown, or the row another width: the shown tab is in sight, and a part of the
    // tab beside it.
    if was.is_none_or(|b| b.shown != selected || (b.width - r.w / k).abs() > 0.01) {
        let (from, to) = span(selected.min(widths.len() - 1));
        laid.offset = laid
            .offset
            .max(to + peek - view.w)
            .min(from - peek)
            .clamp(0.0, most);
    }
    if ctx.input.hover(&r) && ctx.input.wheel != 0.0 {
        laid.offset = (laid.offset - ctx.input.wheel * NOTCH * k).clamp(0.0, most);
        ctx.input.wheel = 0.0;
    }
    for back in [true, false] {
        let x = if back { r.x } else { view.right() };
        let at = Rect::new(x, r.y, ARROW * k, r.h);
        let more = if back {
            laid.offset > 0.5
        } else {
            laid.offset < most - 0.5
        };
        let over = if stepped {
            ctx.over_quiet(&at)
        } else {
            ctx.over(&at)
        };
        // To the next tab not whole in sight.
        if ctx.input.clicked(&at) && more {
            let mut tabs = (0..widths.len()).map(span);
            laid.offset = if back {
                let before = tabs.rfind(|(from, _)| *from < laid.offset - 1.0);
                before.map_or(0.0, |(from, _)| from - peek)
            } else {
                let after = tabs.find(|(_, to)| *to > laid.offset + view.w + 1.0);
                after.map_or(most, |(_, to)| to + peek - view.w)
            }
            .clamp(0.0, most);
        }
        let colour = match (more, over) {
            (true, true) => p.art.palette().tab_on,
            (true, false) => p.art.palette().tab_off,
            (false, _) => with_alpha(p.art.palette().tab_off, 0.3),
        };
        let (w, h) = (7.0 * k, 11.0 * k);
        let mark = Rect::new(at.x + (at.w - w) / 2.0, at.y + (at.h - h) / 2.0, w, h);
        side_arrow(p, mark, back, colour);
    }
    ctx.input.tab_bars.keep(TabBar {
        key,
        at: laid.offset / k,
        shown: selected,
        width: r.w / k,
        drawn: true,
    });
    laid
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::art::Art;
    use crate::colours::Colours;
    use crate::draw::DrawList;
    use crate::input::InputFrame;
    use crate::widgets::{tab_rects, tab_rects_shown, tabs, tabs_filling};

    const LABELS: [&str; 6] = [
        "Contracts",
        "Notebook",
        "Timers",
        "Deaths",
        "Sense",
        "Spawns",
    ];

    struct Bar {
        input: InputFrame,
        selected: usize,
        width: f32,
        fill: bool,
    }

    impl Bar {
        fn new(width: f32) -> Self {
            Self {
                input: InputFrame::default(),
                selected: 0,
                width,
                fill: false,
            }
        }

        fn row(&self) -> Rect {
            Rect::new(10.0, 10.0, self.width, 26.0)
        }

        /// One frame: where the tabs showed, and where they would stand in a row with room.
        fn frame(&mut self, labels: &[&str]) -> (Vec<Option<Rect>>, Vec<Rect>) {
            let (art, colours) = (Art::empty(), Colours::default());
            let mut list = DrawList::default();
            let r = self.row();
            let mut p = Painter {
                list: &mut list,
                art: &art,
                scale: 1.0,
                screen: (2000.0, 600.0),
                fade: 1.0,
            };
            let mut ctx = Ctx {
                time: 0.0,
                dt: 1.0 / 60.0,
                input: &mut self.input,
                colours: &colours,
                hot: false,
            };
            if self.fill {
                tabs_filling(&mut p, &mut ctx, r, labels, &mut self.selected);
            } else {
                tabs(&mut p, &mut ctx, r, labels, &mut self.selected);
            }
            let shown = tab_rects_shown(&p, ctx.input, r, labels);
            let whole = tab_rects(&p, r, labels);
            self.input.next_frame();
            (shown, whole)
        }

        fn click(&mut self, at: (f32, f32)) {
            self.input.mouse = at;
            self.input.down[0] = true;
            self.input.pressed[0] = true;
            self.frame(&LABELS);
            self.input.down[0] = false;
            self.input.released[0] = true;
            self.frame(&LABELS);
        }

        fn scrolled(&self) -> Option<f32> {
            self.input.tab_bars.0.first().map(|b| b.at)
        }
    }

    /// Whether tab `i` shows whole.
    fn whole(bar: &mut Bar, i: usize) -> bool {
        let (shown, whole) = bar.frame(&LABELS);
        shown[i].is_some_and(|r| (r.w - whole[i].w).abs() < 0.01)
    }

    #[test]
    fn a_row_with_room_for_its_titles_stands_as_it_did() {
        let mut bar = Bar::new(900.0);
        let (shown, whole) = bar.frame(&LABELS);
        assert_eq!(shown, whole.into_iter().map(Some).collect::<Vec<_>>());
        assert_eq!(bar.scrolled(), None);
        bar.width = 30.0;
        bar.frame(&["Alone in a narrow row"]);
        assert_eq!(bar.scrolled(), None, "a lone tab has nothing to scroll to");
    }

    #[test]
    fn a_narrow_row_scrolls_by_its_arrows_to_each_end_and_keeps_the_titles_whole() {
        let mut bar = Bar::new(220.0);
        assert!(whole(&mut bar, 0) && !whole(&mut bar, 5));
        let (back, on) = ((20.0, 20.0), (220.0, 20.0));
        let mut seen = [false; 6];
        for _ in 0..8 {
            for (i, seen) in seen.iter_mut().enumerate() {
                *seen |= whole(&mut bar, i);
            }
            bar.click(on);
        }
        assert_eq!(seen, [true; 6], "each title is whole in its turn");
        assert!(whole(&mut bar, 5) && !whole(&mut bar, 0));
        for _ in 0..8 {
            bar.click(back);
        }
        assert_eq!(bar.scrolled(), Some(0.0));
        assert_eq!(bar.selected, 0, "an arrow shows no other tab");
    }

    #[test]
    fn the_wheel_over_the_row_scrolls_it_and_elsewhere_does_not() {
        let mut bar = Bar::new(220.0);
        bar.frame(&LABELS);
        bar.input.mouse = (100.0, 300.0);
        bar.input.wheel = -1.0;
        bar.frame(&LABELS);
        assert_eq!(bar.scrolled(), Some(0.0));
        bar.input.mouse = (100.0, 20.0);
        bar.input.wheel = -1.0;
        bar.frame(&LABELS);
        assert_eq!(bar.scrolled(), Some(NOTCH));
        bar.input.wheel = -50.0;
        bar.frame(&LABELS);
        assert!(whole(&mut bar, 5));
    }

    #[test]
    fn the_shown_tab_is_brought_into_view_and_stays_where_the_player_scrolls_from_it() {
        let mut bar = Bar::new(220.0);
        bar.frame(&LABELS);
        bar.selected = 4;
        bar.frame(&LABELS);
        assert!(whole(&mut bar, 4));
        bar.input.mouse = (100.0, 20.0);
        bar.input.wheel = 50.0;
        bar.frame(&LABELS);
        assert!(!whole(&mut bar, 4) && whole(&mut bar, 0));
        // Narrowed or widened, the row shows it again.
        bar.width = 240.0;
        bar.frame(&LABELS);
        assert!(whole(&mut bar, 4));
    }

    #[test]
    fn a_click_on_a_tab_partly_in_sight_shows_it_whole() {
        let mut bar = Bar::new(220.0);
        bar.frame(&LABELS);
        let (shown, all) = bar.frame(&LABELS);
        let i = (0..6)
            .find(|&i| shown[i].is_some_and(|r| r.w > 4.0 && r.w < all[i].w - 1.0))
            .expect("one is partly in sight");
        let r = shown[i].expect("in sight");
        bar.click((r.x + r.w - 2.0, 20.0));
        assert_eq!(bar.selected, i);
        assert!(whole(&mut bar, i));
    }

    #[test]
    fn a_count_in_a_title_keeps_the_row_where_it_is_scrolled() {
        let mut bar = Bar::new(200.0);
        let with = |n: &'static str| ["Running and ready", n, "Kill tasks", "Done"];
        bar.frame(&with("Quests (9)"));
        bar.input.mouse = (100.0, 20.0);
        bar.input.wheel = -1.0;
        bar.frame(&with("Quests (9)"));
        bar.frame(&with("Quests (10)"));
        assert_eq!(bar.scrolled(), Some(NOTCH));
    }

    #[test]
    fn a_filled_row_too_narrow_for_its_titles_scrolls_too() {
        let mut bar = Bar::new(60.0);
        bar.fill = true;
        bar.frame(&LABELS);
        assert_eq!(bar.scrolled(), Some(0.0));
        bar.width = 900.0;
        bar.frame(&LABELS);
        bar.frame(&LABELS);
        assert_eq!(bar.scrolled(), None);
    }
}
