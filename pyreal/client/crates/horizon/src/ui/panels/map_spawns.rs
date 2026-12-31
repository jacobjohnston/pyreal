//! The map's spawn regions: the monsters and things on the ground picked in the Journal, each
//! drawn over where it was seen in its own colour, every area a rounded outline and a name's areas
//! one shape, with a list of them in the picture's corner to clear them by.

use super::map::map_pixel;
use super::Windows;
use crate::art::Family;
use crate::draw::Rect;
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Align, Painter, TextStyle};
use crate::ui::spawns::{self, Area};

/// How far round its sightings an area is drawn, in map coordinates.
const PAD: f32 = 0.04;
/// The least it is drawn round them, in layout units.
const PAD_UNITS: f32 = 5.0;
/// The points on the round drawn about each corner.
const ROUND_POINTS: u16 = 20;
/// How wide a shape is drawn, in layout units, before its name is written on it.
const NAMED_FROM: f32 = 40.0;
/// The list's heading.
pub const CAPTION: &str = "Spawn regions";
/// The button on each of the list's rows, and the one under them.
pub const CLEAR: &str = "Clear";
pub const CLEAR_ALL: &str = "Clear All";
/// The list's width, the height of its heading and of a row, and its margin, in layout units.
const LIST_W: f32 = 230.0;
const HEAD_H: f32 = 22.0;
const ROW_H: f32 = 24.0;
const LIST_PAD: f32 = 6.0;

/// Where the list of the regions shown stands over the map's picture `area`, clear of the
/// coordinates along its edges, and how many of its `rows` are named: on a map too low for all of
/// them the last line counts the rest.
#[must_use]
pub fn list_rect(area: Rect, k: f32, rows: usize) -> Option<(Rect, usize)> {
    if rows == 0 {
        return None;
    }
    // At the top left, in from the grid's numbers.
    let y = area.y + super::map::OVER_Y * k;
    let room = (area.bottom() - y) / k - super::map::OVER_Y;
    #[allow(clippy::cast_precision_loss)] // LINT-OK: five rows at most.
    let tall = |lines: usize| {
        let all = if rows >= 2 { ROW_H + 2.0 } else { 0.0 };
        HEAD_H + lines as f32 * ROW_H + all + 2.0 * LIST_PAD
    };
    let named = if tall(rows) <= room {
        rows
    } else {
        (0..rows).rev().find(|n| tall(n + 1) <= room).unwrap_or(0)
    };
    let lines = if named < rows { named + 1 } else { rows };
    Some((
        Rect::new(
            area.x + super::map::OVER_X * k,
            y,
            LIST_W * k,
            tall(lines) * k,
        ),
        named,
    ))
}

/// An area drawn: its outline on the screen, how many were seen there, and when last.
type Shape = (Vec<(f32, f32)>, u32, u64);

/// Whose region: a monster's or a thing's, and its name.
struct Region {
    name: String,
    thing: bool,
    colour: u32,
    shapes: Vec<Shape>,
}

/// The rounded outline on the screen of an area whose corners stand at `corners`, `r` round.
fn rounded(corners: &[(f32, f32)], r: f32) -> Vec<(f32, f32)> {
    let mut points = Vec::with_capacity(corners.len() * usize::from(ROUND_POINTS));
    for &(x, y) in corners {
        for i in 0..ROUND_POINTS {
            let a = f32::from(i) / f32::from(ROUND_POINTS) * std::f32::consts::TAU;
            let (s, c) = (
                pyreal_primitives::num::math::sinf(a),
                pyreal_primitives::num::math::cosf(a),
            );
            // The outline is worked as (y, x).
            points.push((y + s * r, x + c * r));
        }
    }
    spawns::outline(points)
        .into_iter()
        .map(|(y, x)| (x, y))
        .collect()
}

/// Where the row at `y` crosses the rounded outline `shape`: its left and right ends.
fn row_span(shape: &[(f32, f32)], y: f32) -> Option<(f32, f32)> {
    let n = shape.len();
    let mut ends: Option<(f32, f32)> = None;
    for i in 0..n {
        let (a, b) = (shape[i], shape[(i + 1) % n]);
        if (a.1 > y) == (b.1 > y) {
            continue;
        }
        let x = a.0 + (y - a.1) / (b.1 - a.1) * (b.0 - a.0);
        ends = Some(ends.map_or((x, x), |(l, r)| (l.min(x), r.max(x))));
    }
    ends
}

/// The pieces of `span` no span of `row` covers.
fn uncovered(span: (f32, f32), row: &[(f32, f32)]) -> Vec<(f32, f32)> {
    let mut left = vec![span];
    for &(a, b) in row {
        left = left
            .into_iter()
            .flat_map(|(x0, x1)| {
                let mut out = Vec::new();
                if a > x0 {
                    out.push((x0, x1.min(a)));
                }
                if b < x1 {
                    out.push((x0.max(b), x1));
                }
                out.into_iter().filter(|(l, r)| r > l)
            })
            .collect();
    }
    left
}

/// The shapes filled as one, a row of pixels at a time, with an edge round all of them.
fn fill_as_one(p: &mut Painter<'_>, shapes: &[&[(f32, f32)]], clip: Rect, colour: u32, k: f32) {
    let (top, bottom) = shapes
        .iter()
        .flat_map(|s| s.iter())
        .fold((f32::INFINITY, f32::NEG_INFINITY), |(t, b), &(_, y)| {
            (t.min(y), b.max(y))
        });
    let (top, bottom) = (top.max(clip.y).floor(), bottom.min(clip.bottom()).ceil());
    if top >= bottom {
        return;
    }
    let mut rows: Vec<Vec<(f32, f32)>> = Vec::new();
    let mut y = top;
    while y < bottom {
        let mut spans: Vec<(f32, f32)> = shapes
            .iter()
            .filter_map(|s| row_span(s, y + 0.5))
            .map(|(l, r)| (l.max(clip.x), r.min(clip.right())))
            .filter(|(l, r)| r > l)
            .collect();
        spans.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut merged: Vec<(f32, f32)> = Vec::with_capacity(spans.len());
        for s in spans {
            match merged.last_mut() {
                Some(m) if s.0 <= m.1 => m.1 = m.1.max(s.1),
                _ => merged.push(s),
            }
        }
        rows.push(merged);
        y += 1.0;
    }
    let fill = (colour & 0x00FF_FFFF) | 0x4C00_0000;
    let edge = (colour & 0x00FF_FFFF) | 0xE000_0000;
    let w = (1.5 * k).max(1.0);
    for (i, row) in rows.iter().enumerate() {
        #[allow(clippy::cast_precision_loss)] // LINT-OK: rows on a screen.
        let y = top + i as f32;
        let none = Vec::new();
        let above = if i > 0 { &rows[i - 1] } else { &none };
        let below = rows.get(i + 1).unwrap_or(&none);
        for &(l, r) in row {
            p.fill(Rect::new(l, y, r - l, 1.0), fill);
            p.fill(Rect::new(l, y, w.min(r - l), 1.0), edge);
            p.fill(Rect::new((r - w).max(l), y, w.min(r - l), 1.0), edge);
            for (a, b) in uncovered((l, r), above)
                .into_iter()
                .chain(uncovered((l, r), below))
            {
                p.fill(Rect::new(a, y, b - a, 1.0), edge);
            }
        }
    }
}

impl Windows {
    /// The spawn regions of the monsters and things picked, over the map.
    pub(super) fn map_spawns(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        now: u64,
        area: Rect,
    ) {
        if self.monsters.picks.list.is_empty() || !self.monsters_allowed {
            return;
        }
        let k = p.scale;
        let view = &self.map_view;
        let a = view.on_screen(area, map_pixel(0.0, 0.0));
        let b = view.on_screen(area, map_pixel(0.0, 1.0));
        let r = (PAD * (b.0 - a.0).abs()).max(PAD_UNITS * k);
        let on_screen = |a: &Area| -> Vec<(f32, f32)> {
            let corners: Vec<(f32, f32)> = a
                .corners
                .iter()
                .map(|&(ns, ew)| view.on_screen(area, map_pixel(f64::from(ns), f64::from(ew))))
                .collect();
            rounded(&corners, r)
        };
        let seen = |shape: &[(f32, f32)]| {
            shape.iter().any(|&(x, y)| {
                x > area.x - r && x < area.right() + r && y > area.y - r && y < area.bottom() + r
            })
        };
        let mut regions: Vec<Region> = Vec::new();
        for pick in &self.monsters.picks.list {
            let key = pick.name.to_lowercase();
            let (name, areas): (&str, Vec<&Area>) = if pick.thing {
                match self.monsters.ground.by_name.get(&key) {
                    Some(t) => (&t.name, t.areas.iter().filter(|a| a.shown()).collect()),
                    None => continue,
                }
            } else {
                match self.monsters.by_name.get(&key) {
                    Some(m) => (&m.name, m.regions.iter().collect()),
                    None => continue,
                }
            };
            let shapes: Vec<_> = areas
                .into_iter()
                .map(|a| (on_screen(a), a.seen, a.last))
                .filter(|(s, _, _)| seen(s))
                .collect();
            if !shapes.is_empty() {
                regions.push(Region {
                    name: name.to_owned(),
                    thing: pick.thing,
                    colour: pick.argb(),
                    shapes,
                });
            }
        }
        let small = TextStyle::new(Family::Body, 11.0, ctx.colours.text()).edge(ctx.colours.edge());
        let mouse = ctx.input.mouse;
        let rows = self.monsters.picks.list.len();
        let on_list = list_rect(area, k, rows).is_some_and(|(r, _)| r.contains(mouse.0, mouse.1));
        let pointed = ctx.input.hover(&area) && !on_list;
        let mut under: Vec<(&Region, u32, u64)> = Vec::new();
        p.list.push_clip(area);
        for region in &regions {
            let shapes: Vec<&[(f32, f32)]> =
                region.shapes.iter().map(|(s, _, _)| s.as_slice()).collect();
            fill_as_one(p, &shapes, area, region.colour, k);
            if let Some((s, _, _)) = region.shapes.iter().max_by(|a, b| a.1.cmp(&b.1)) {
                let (l, rt) = s
                    .iter()
                    .fold((f32::INFINITY, f32::NEG_INFINITY), |(l, r), &(x, _)| {
                        (l.min(x), r.max(x))
                    });
                if rt - l >= NAMED_FROM * k {
                    let (t, bt) = s
                        .iter()
                        .fold((f32::INFINITY, f32::NEG_INFINITY), |(t, b), &(_, y)| {
                            (t.min(y), b.max(y))
                        });
                    let band = Rect::new(l, (t + bt) / 2.0 - 7.0 * k, rt - l, 14.0 * k);
                    p.text_in(&small, band, Align::Centre, &region.name);
                }
            }
            if pointed {
                for (s, n, last) in &region.shapes {
                    if row_span(s, mouse.1).is_some_and(|(l, r)| mouse.0 >= l && mouse.0 <= r) {
                        under.push((region, *n, *last));
                        break;
                    }
                }
            }
        }
        p.list.pop_clip();
        let Some(&(top, n, last)) = under.last() else {
            return;
        };
        let mut lines = vec![
            match n {
                0 | 1 => "Seen once in this area.".to_owned(),
                n => format!("Seen {n} times in this area."),
            },
            format!(
                "Last seen {}.",
                super::monsters_tab::ago(now.saturating_sub(last))
            ),
        ];
        if top.thing {
            lines.insert(0, "Found lying on the ground.".to_owned());
        }
        let others: Vec<&str> = under
            .iter()
            .rev()
            .skip(1)
            .map(|(r, _, _)| r.name.as_str())
            .take(5)
            .collect();
        if !others.is_empty() {
            lines.push(format!("Also seen here: {}.", others.join(", ")));
        }
        self.map_view.waypoint_tip = Some((top.name.clone(), lines));
    }

    /// The list of the regions shown, over the picture's corner: each row its colour, its name
    /// and Clear, and Clear All under two or more.
    pub(super) fn map_spawn_list(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>, area: Rect) {
        if !self.monsters_allowed {
            return;
        }
        let k = p.scale;
        let picks = &self.monsters.picks.list;
        let Some((list, named)) = list_rect(area, k, picks.len()) else {
            return;
        };
        p.fill(list, 0xE01A_1610);
        let head =
            TextStyle::new(Family::Heading, 13.0, ctx.colours.heading()).edge(ctx.colours.edge());
        let style = TextStyle::new(Family::Body, 12.0, ctx.colours.text()).edge(ctx.colours.edge());
        let (x, w) = (list.x + LIST_PAD * k, list.w - 2.0 * LIST_PAD * k);
        p.text_in(
            &head,
            Rect::new(x, list.y + LIST_PAD * k, w, HEAD_H * k),
            Align::Left,
            CAPTION,
        );
        let clear_w = kit::button_label_width(p, CLEAR) + 16.0 * k;
        let mut cleared = None;
        let mut y = list.y + (LIST_PAD + HEAD_H) * k;
        for (i, pick) in picks.iter().take(named).enumerate() {
            let row = Rect::new(x, y, w, ROW_H * k);
            let swatch = 10.0 * k;
            p.fill(
                Rect::new(row.x, row.y + (row.h - swatch) / 2.0, swatch, swatch),
                pick.argb(),
            );
            let button = Rect::new(
                row.right() - clear_w,
                row.y + 2.0 * k,
                clear_w,
                row.h - 4.0 * k,
            );
            let tx = row.x + swatch + 6.0 * k;
            let name = Rect::new(tx, row.y, button.x - tx - 6.0 * k, row.h);
            p.text_in(
                &style,
                name,
                Align::Left,
                &p.fit(&style, &pick.name, name.w),
            );
            self.map_view.bar.push((CLEAR, button));
            if kit::button(p, ctx, button, CLEAR, true) {
                cleared = Some(i);
            }
            y += ROW_H * k;
        }
        if named < picks.len() {
            let r = Rect::new(x, y, w, ROW_H * k);
            let rest: Vec<String> = picks[named..].iter().map(|t| t.name.clone()).collect();
            p.text_in(&style, r, Align::Left, &format!("{} more", rest.len()));
            if ctx.input.hover(&r) {
                self.map_view.waypoint_tip = Some((CAPTION.to_owned(), rest));
            }
            y += ROW_H * k;
        }
        let mut all = false;
        if picks.len() >= 2 {
            let aw = kit::button_label_width(p, CLEAR_ALL) + 16.0 * k;
            let r = Rect::new(x + w - aw, y + 2.0 * k, aw, (ROW_H - 2.0) * k);
            self.map_view.bar.push((CLEAR_ALL, r));
            all = kit::button(p, ctx, r, CLEAR_ALL, true);
        }
        let picks = &mut self.monsters.picks;
        if all {
            picks.clear();
        } else if let Some(i) = cleared {
            let pick = picks.list[i].clone();
            picks.remove(&pick.name, pick.thing);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_ends_above_the_map_s_foot_and_counts_the_regions_it_has_no_room_for() {
        let area = Rect::new(16.0, 32.0, 305.0, 289.0);
        for k in [1.0, 1.5] {
            for tall in [140.0, 160.0, 200.0, 240.0, 400.0] {
                let area = Rect::new(area.x, area.y, area.w * k, tall * k);
                let foot = area.bottom() - crate::ui::panels::map::OVER_Y * k;
                for rows in 1..=5 {
                    let (list, named) = list_rect(area, k, rows).expect("a list");
                    assert!(named <= rows);
                    assert!(
                        list.bottom() <= foot,
                        "{rows} rows on {tall} at {k}: {list:?}"
                    );
                }
            }
            let high = Rect::new(0.0, 0.0, 300.0 * k, 400.0 * k);
            assert_eq!(list_rect(high, k, 5).expect("a list").1, 5);
        }
        assert!(list_rect(area, 1.0, 0).is_none());
    }

    #[test]
    fn a_single_sighting_is_drawn_as_a_round_and_a_row_through_it_crosses_it() {
        let shape = rounded(&[(100.0, 100.0)], 10.0);
        assert!(shape.len() >= 16);
        let (l, r) = row_span(&shape, 100.0).unwrap_or_default();
        assert!((l - 90.0).abs() < 0.5 && (r - 110.0).abs() < 0.5);
        assert!(row_span(&shape, 111.0).is_none());
    }

    #[test]
    fn the_part_of_a_row_the_next_row_leaves_out_is_edge() {
        assert_eq!(
            uncovered((0.0, 10.0), &[(2.0, 5.0)]),
            vec![(0.0, 2.0), (5.0, 10.0)]
        );
        assert!(uncovered((0.0, 10.0), &[(-1.0, 11.0)]).is_empty());
    }
}
