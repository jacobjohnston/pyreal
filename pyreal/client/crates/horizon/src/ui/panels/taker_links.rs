//! The names in the examine window's `Give this to` line as links: a click sets the waypoint to
//! where that person stands. So does the place a treasure map leads to.

use std::ops::Range;

use pyreal_client_model::cmd::waypoint::place_text;

use super::Windows;
use crate::art::{AcArt as _, Art};
use crate::draw::Rect;
use crate::ui::game::{Examined, GameState, Item};
use crate::ui::item_notes::takers::Way;
use crate::ui::item_notes::TurnIn;
use crate::ui::kit::Ctx;
use crate::ui::paint::{Painter, TextStyle};

/// A name, or the part of one on one line of the wrapped text.
pub(super) struct TakerLink {
    pub line: usize,
    pub at: Range<usize>,
    way: Way,
    /// How many spots there are, and whether this is the one nearest the player.
    of: usize,
    nearest: bool,
}

impl Windows {
    /// The names of `turn_in` that lead somewhere, by the lines it `wrapped` to. None in
    /// Exploration Mode, which has no waypoints.
    pub(super) fn taker_links<'a>(
        &mut self,
        art: &Art,
        state: &GameState,
        item: Option<&Item>,
        turn_in: &TurnIn,
        wrapped: impl Iterator<Item = &'a str>,
    ) -> Vec<TakerLink> {
        let Some(item) = item.filter(|_| !self.waypoints.exploring()) else {
            return Vec::new();
        };
        let store = art.ac_data();
        let below = |cell: u32| {
            let store = store.as_deref()?;
            super::map::cell_underground(store, cell)
        };
        self.taker_ways.follow(
            &self.item_notes,
            (state.era_id, item.wcid, store.is_some()),
            turn_in,
            self.map_view.places_read(),
            &below,
        );
        // Where each line stands in the text it was wrapped from.
        let mut from = 0;
        let lines: Vec<Range<usize>> = wrapped
            .map(|l| {
                let start = turn_in.line[from..].find(l).map_or(from, |at| from + at);
                from = (start + l.len()).min(turn_in.line.len());
                start..from
            })
            .collect();
        // A dungeon's coordinates are not where it lies.
        let here = state.here.filter(|_| !state.in_dungeon);
        let mut out = Vec::new();
        for (name, way, of) in self.taker_ways.links(here) {
            for (line, text) in lines.iter().enumerate() {
                let (start, end) = (name.start.max(text.start), name.end.min(text.end));
                if start < end {
                    out.push(TakerLink {
                        line,
                        at: start - text.start..end - text.start,
                        way: way.clone(),
                        of,
                        nearest: here.is_some(),
                    });
                }
            }
        }
        out
    }

    /// The line of `item`'s details that says where a treasure map leads, on the server whose maps
    /// say so, and the line's link. No link in Exploration Mode, which has no waypoints.
    pub(super) fn treasure_line(&self, details: &Examined) -> Option<(String, Option<TakerLink>)> {
        let (ns, ew) = self.server_window.leads_to(details)?;
        let place = place_text(ns, ew);
        let line = format!("Treasure: {place}");
        let link = (!self.waypoints.exploring()).then(|| TakerLink {
            line: 0,
            at: line.len() - place.len()..line.len(),
            way: Way {
                who: details.title.clone(),
                ns,
                ew,
                inside: None,
            },
            of: 1,
            nearest: false,
        });
        Some((line, link))
    }

    /// `line` drawn from the left of `area` at `y`, its `links` as links.
    pub(super) fn taker_line(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        text: &TextStyle,
        (area, y): (Rect, f32),
        line: &str,
        links: &[&TakerLink],
    ) {
        let mut x = area.x;
        let mut from = 0;
        for link in links {
            let before = &line[from..link.at.start];
            p.text(text, x, y, before);
            x += p.measure(text, before);
            x += self.taker_link(p, ctx, text, (area, x, y), line, link);
            from = link.at.end;
        }
        p.text(text, x, y, &line[from..]);
    }

    /// One link, how wide it is; its tooltip under the pointer, and the waypoint set by a click.
    fn taker_link(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        text: &TextStyle,
        (area, x, y): (Rect, f32, f32),
        line: &str,
        link: &TakerLink,
    ) -> f32 {
        let style = text.colour(ctx.colours.heading());
        let name = &line[link.at.clone()];
        let r = Rect::new(x, y, p.measure(&style, name), p.line_height(&style));
        p.text(&style, x, y, name);
        let rule = Rect::new(x, r.bottom() - 2.0 * p.scale, r.w, p.scale.max(1.0));
        p.fill(rule, style.colour);
        // Only what the scrolled pane shows of it takes the pointer.
        let top = r.y.max(area.y);
        let shown = Rect::new(r.x, top, r.w, r.bottom().min(area.bottom()) - top);
        if shown.h <= 0.0 {
            return r.w;
        }
        let way = link.way.waypoint();
        self.taker_links.push((shown, way.clone()));
        if ctx.input.hover(&shown) {
            let active = self.waypoints.active.as_ref();
            let followed = active.is_some_and(|a| a.ns == way.ns && a.ew == way.ew);
            let says = link.way.says(link.of, link.nearest, followed);
            self.tip = Some((crate::ui::waypoint::set_text(&way), says));
        }
        if ctx.over(&shown) && ctx.input.clicked(&shown) {
            self.waypoints.set(way);
        }
        r.w
    }
}
