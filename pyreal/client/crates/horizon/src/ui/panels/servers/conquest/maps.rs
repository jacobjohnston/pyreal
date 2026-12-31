//! The treasure maps the character carries: where each leads, with a waypoint to it, under the
//! Overview's cards. A map's details hold its place, so each is assessed once as the list is first
//! shown, and once more after a reroll, whose line names the place it had.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use pyreal_client_model::cmd::waypoint::place_text;
use pyreal_primitives::ObjectId;
use regex::Regex;

use super::super::hollowtide::table::{self, Column, Row, Tone};
use super::super::shell::View;
use super::re;
use crate::draw::Rect;
use crate::ui::appraisals::{known, Appraisals, Appraised, NO_REPLY_AFTER};
use crate::ui::game::{Examined, GameState, Item};
use crate::ui::paint::Align;
use crate::ui::panels::marks::carried;
use crate::ui::waypoint::{compass_word, distance_text, Waypoint};

/// Seconds between two of the list's own assessments.
const SPACING: f64 = 0.5;

/// How far apart a place and the server's words for it, written to a tenth, can be.
const TENTH: f64 = 0.051;

static REROLLED: LazyLock<Regex> = LazyLock::new(|| {
    re(r"^\[Treasure Map\] Coordinates updated from ([\d.]+)([NS]), ([\d.]+)([EW]) to ")
});

/// Whether an item called `name` is a treasure map: `Drudge Slinker's Treasure Map`.
fn is_map(name: &str) -> bool {
    name.to_lowercase().contains("treasure map")
}

/// The place a reroll's `line` says its map had.
fn rerolled(line: &str) -> Option<(f64, f64)> {
    let c = REROLLED.captures(line)?;
    let part = |n: usize, minus: &str| -> Option<f64> {
        let v: f64 = c[n].parse().ok()?;
        Some(if &c[n + 1] == minus { -v } else { v })
    };
    Some((part(1, "S")?, part(3, "W")?))
}

/// What the list says of a map.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Spot {
    At(f64, f64),
    Reading,
    /// It was not asked about, or no reply came.
    Unread,
    /// Its details name no place.
    Nowhere,
}

#[derive(Debug, Default)]
pub struct Maps {
    /// The maps the list asked about, and when.
    asked: BTreeMap<ObjectId, f64>,
    /// The maps rerolled since the reply, by its number, that still gives their old place.
    moved: BTreeMap<ObjectId, u64>,
    /// Those of them to ask about again.
    again: Vec<ObjectId>,
    /// The place a map had, of a reroll heard this frame.
    was: Option<(f64, f64)>,
    /// The maps carried last frame, whose replies are at hand by now.
    watched: Vec<ObjectId>,
    asked_at: Option<f64>,
    scroll: f32,
    /// Each row's text and each button drawn this frame, for tests.
    pub rows_drawn: Vec<String>,
    pub controls: Vec<(String, Rect)>,
}

impl Maps {
    pub fn hear(&mut self, line: &str) {
        self.was = rerolled(line).or(self.was);
    }

    /// Where the map `details` are of leads; `None` for anything else, and for a map rerolled
    /// until it was read again.
    pub fn leads_to(&self, details: &Examined) -> Option<(f64, f64)> {
        let map = details.look.as_ref().filter(|i| is_map(&i.name))?;
        details
            .leads_to
            .filter(|_| !self.moved.contains_key(&map.id))
    }

    /// Follows the maps carried at `now`, the list `shown` or not: the ones to keep the details of
    /// at hand, and the one to ask about.
    pub fn follow(
        &mut self,
        state: &GameState,
        book: &mut Appraisals,
        shown: bool,
        now: f64,
    ) -> (Vec<ObjectId>, Option<ObjectId>) {
        let items: Vec<&Item> = carried(state).filter(|i| is_map(&i.name)).collect();
        let maps: Vec<ObjectId> = items.iter().map(|i| i.id).collect();
        if let Some((ns, ew)) = self.was.take() {
            for id in &maps {
                let had = known(state, *id).and_then(|a| Some((a.delivery, a.detail.leads_to?)));
                if let Some((reply, at)) = had {
                    if (at.0 - ns).abs() < TENTH && (at.1 - ew).abs() < TENTH {
                        self.moved.insert(*id, reply);
                        self.again.push(*id);
                    }
                }
            }
        }
        self.moved
            .retain(|id, reply| known(state, *id).is_none_or(|a| a.delivery <= *reply));
        self.again.retain(|id| maps.contains(id));
        let mut ask = None;
        if self.asked_at.is_none_or(|t| now - t >= SPACING) {
            let unread = |i: &&&Item| {
                !self.asked.contains_key(&i.id)
                    && self.watched.contains(&i.id)
                    && known(state, i.id).is_none_or(Appraised::out_of_date)
            };
            if let Some(id) = self.again.pop() {
                ask = Some(id);
                self.asked.insert(id, now);
            } else if let Some(i) = items.iter().find(unread).filter(|_| shown) {
                // Assess Looted Items or a hover may have asked already.
                ask = book.want(i, known(state, i.id), now).then_some(i.id);
                self.asked.insert(i.id, now);
            }
            if ask.is_some() {
                self.asked_at = Some(now);
            }
        }
        self.watched.clone_from(&maps);
        (maps, ask)
    }

    /// What is known of `map` at `now`.
    pub fn spot(&self, state: &GameState, map: &Item, now: f64) -> Spot {
        let moved = self.moved.contains_key(&map.id);
        match known(state, map.id).filter(|_| !moved) {
            Some(a) => a
                .detail
                .leads_to
                .map_or(Spot::Nowhere, |(ns, ew)| Spot::At(ns, ew)),
            None => match self.asked.get(&map.id) {
                Some(t) if now - t >= NO_REPLY_AFTER && !self.again.contains(&map.id) => {
                    Spot::Unread
                }
                _ => Spot::Reading,
            },
        }
    }

    /// The list, in `r`; nothing where no map is carried.
    pub fn draw(&mut self, v: &mut View<'_, '_, '_>, r: Rect) {
        self.rows_drawn.clear();
        self.controls.clear();
        let maps: Vec<&Item> = carried(v.state).filter(|i| is_map(&i.name)).collect();
        if maps.is_empty() {
            return;
        }
        let k = v.k();
        v.titled(r.x, r.y, "menu.map", "Treasure Maps");
        // A dungeon's coordinates are not where it lies.
        let here = v.state.here.filter(|_| !v.state.in_dungeon);
        let exploring = v.state.explore.is_some();
        let mut places = Vec::new();
        let rows: Vec<Row> = maps
            .iter()
            .map(|m| {
                let spot = self.spot(v.state, m, v.now());
                let at = match spot {
                    Spot::At(ns, ew) => Some((ns, ew)),
                    _ => None,
                };
                places.push(at);
                let place = match spot {
                    Spot::At(ns, ew) => place_text(ns, ew),
                    Spot::Reading => "Reading".to_owned(),
                    Spot::Unread => "Examine it to read it".to_owned(),
                    Spot::Nowhere => "It names no place".to_owned(),
                };
                let way = at.zip(here).map_or_else(String::new, |((ns, ew), here)| {
                    let name = None;
                    let (bearing, metres) = Waypoint { ns, ew, name }.way_from(here);
                    format!("{} {}", distance_text(metres), compass_word(bearing))
                });
                let row = Row::of([m.name.clone(), place, way])
                    .button((at.is_some() && !exploring).then_some("Set Waypoint"));
                if at.is_none() {
                    row.tone(1, Tone::Dim)
                } else {
                    row
                }
            })
            .collect();
        self.rows_drawn = rows
            .iter()
            .map(|r| {
                let cells: Vec<&str> = r.cells.iter().map(|c| c.0.as_str()).collect();
                cells.join(" | ")
            })
            .collect();
        let columns = [
            Column("Map", 0.0, Align::Left),
            Column("Leads To", 150.0, Align::Left),
            Column("From You", 150.0, Align::Left),
        ];
        let list = Rect::new(r.x, r.y + 24.0 * k, r.w, r.h - 46.0 * k);
        let (bottom, pressed) = table::draw(
            v,
            &columns,
            &rows,
            &mut self.scroll,
            &mut self.controls,
            list,
        );
        if let Some(at) = pressed.and_then(|i| places.get(i).copied().flatten()) {
            v.out.waypoint_to = Some(at);
        }
        // The server rerolls the map assessed last, which the list's own reading may have changed.
        let note = "To reroll a map, examine it first, then type /rrtm.";
        let dim = v.st.dim;
        let at = Rect::new(r.x, bottom + 4.0 * k, r.w, 16.0 * k);
        v.cut(&dim, at, Align::Left, note);
    }
}
