//! The Navigation window's map: what lies under the route. Outdoors the World map's picture and
//! its places, never narrower than the radar zoomed all the way out; in a dungeon the shared
//! dungeon picture of the player's level, or the level chosen with its Up and Down keys. With no
//! route it is about the player. World, Dungeon (only in a dungeon) and Here across its top
//! choose the map and bring it back to the player. The route is drawn over either by the maps' shared
//! route layer ([`dv::route_on`]), with the trail, the hunt area outdoors and the player.

use std::sync::Arc;

use pyreal_primitives::num::math::{hypotf, logf};
use pyreal_rynthai_panel::flat::{self, Look};
use pyreal_rynthai_panel::glyphs::Glyph;
use pyreal_rynthai_panel::ui::Face;

use super::pen::Pen;
use super::{MapPick, MapZoom, NavEnd, NavKind, NavView};
use crate::art::Family;
use crate::draw::{with_alpha, Rect, WHITE};
use crate::ui::awareness as aw;
use crate::ui::discovery::Discovery;
use crate::ui::dungeon::{place_among, DungeonMap, Floors};
use crate::ui::dungeon_marks;
use crate::ui::dungeon_view::{self as dv, Placed, RouteMarks, Scene, Sheet, Shows, View};
use crate::ui::game::GameState;
use crate::ui::paint::{Align, TextStyle};
use crate::ui::panels::map::{self, MapView, Place, PlaceKind, TownStyle, MAP_SIZE};

/// Metres to a unit of the game's coordinates, and where 0N 0E stands from the world's corner.
const UNIT: f32 = 240.0;
const CORNER: f32 = 101.95;
/// Metres along one side of a landblock.
const BLOCK: f32 = 192.0;
/// How far outside a dungeon's edges a step or a crumb is still of it, in metres.
const EDGE: f32 = 24.0;
/// The least a dungeon is shown across, in metres.
const DUNGEON_LEAST: f32 = 40.0;
/// Room left round what is fitted, in RynthAi pixels: clear of the row of keys at each edge.
const ROOM: f32 = 16.0 + 2.0 * (KEY + KEY_GAP);
/// How near the pointer a step or a place is named, in RynthAi pixels.
const PICK: f32 = 8.0;
/// A town's icon and a place's mark, in RynthAi pixels.
const TOWN: f32 = 16.0;
const MARK: f32 = 5.0;
/// How much a notch of the wheel or a zoom key zooms, and the most notches out (in a dungeon;
/// outdoors the world map's width) and in from the fit.
pub(super) const NOTCH: f32 = 1.25;
pub(super) const NOTCHES: (i32, i32) = (-6, 9);
/// Metres along a side of the world map's landscape: 255 landblocks.
const WORLD_SIDE: f32 = 255.0 * BLOCK;
/// A zoom key's side and its gap from the map's edge, in RynthAi pixels.
const KEY: f32 = 18.0;
const KEY_GAP: f32 = 4.0;
/// The hunt area's colour.
const HUNT: u32 = 0xFFE0_6048;
/// The ring of a step that leads underground: the Map's dungeon colour.
const DOWN: u32 = 0xFFE0_8830;
/// How many metres across the map shows about the player in a dungeon with no route on its level.
const AROUND: f32 = 80.0;

/// What the map drew: how many metres across, whether the hunt area, and the steps left off the
/// world for being underground, by place in the route.
pub(super) struct Drawn {
    pub across: f32,
    pub hunt: bool,
    pub below: Vec<usize>,
    /// Whether a step leading underground is ringed.
    pub ringed: bool,
    /// The underground portal steps whose landings on the land are ringed.
    pub rises: Vec<usize>,
    /// In a dungeon: the level shown, the player's and how many there are.
    pub levels: Option<(usize, usize, usize)>,
}

/// Steps by place in the route as the legend names them: "Steps 4 to 7 and 10".
fn steps_named(steps: &[usize]) -> String {
    let mut runs: Vec<(usize, usize)> = Vec::new();
    for &i in steps {
        match runs.last_mut() {
            Some(run) if run.1 + 1 == i => run.1 = i,
            _ => runs.push((i, i)),
        }
    }
    let named: Vec<String> = runs
        .iter()
        .flat_map(|&(a, b)| match b - a {
            0 => vec![(a + 1).to_string()],
            1 => vec![(a + 1).to_string(), (b + 1).to_string()],
            _ => vec![format!("{} to {}", a + 1, b + 1)],
        })
        .collect();
    let word = if steps.len() == 1 { "Step" } else { "Steps" };
    match named.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{word} {} and {last}", rest.join(", ")),
        _ => format!("{word} {}", named.join("")),
    }
}

/// What the map draws from, lent by the windows for the frame.
pub(in crate::ui::panels) struct Ground<'g> {
    pub state: &'g GameState,
    pub map: &'g mut MapView,
    pub dungeon: &'g mut DungeonMap,
    pub discovery: &'g mut Discovery,
    /// The world's places, as the Map has them.
    pub places: Arc<Vec<Place>>,
    pub time: f64,
}

/// East and north metres from the world's south-west corner of map coordinates `(ns, ew)`.
#[must_use]
pub fn metres((ns, ew): (f32, f32)) -> (f32, f32) {
    ((ew + CORNER) * UNIT, (ns + CORNER) * UNIT)
}

/// The landblock metres in the dungeon of landblock `block` of map coordinates `at`.
fn in_block(at: (f32, f32), block: u16) -> (f32, f32) {
    let (e, n) = metres(at);
    (
        e - f32::from(block >> 8) * BLOCK,
        n - f32::from(block & 0xFF) * BLOCK,
    )
}

/// Whether `(x, y)` landblock metres is of the dungeon `floors`.
fn of_dungeon(floors: &Floors, (x, y): (f32, f32)) -> bool {
    let (west, south, east, north) = floors.bounds;
    x >= west - EDGE && x <= east + EDGE && y >= south - EDGE && y <= north + EDGE
}

/// What the map is drawn over this frame.
enum Under {
    World,
    /// The dungeon's floors, the player's level.
    Dungeon(Arc<Floors>, usize),
}

/// The bounds of `spots`: west, south, east and north.
fn bounds(spots: &[(f32, f32)]) -> Option<(f32, f32, f32, f32)> {
    spots.iter().fold(None, |b, &(x, y)| {
        Some(
            b.map_or((x, y, x, y), |(w, s, e, n): (f32, f32, f32, f32)| {
                (w.min(x), s.min(y), e.max(x), n.max(y))
            }),
        )
    })
}

impl Pen<'_, '_, '_, '_> {
    /// The dungeon the player stands in and their level, once its rooms are read.
    fn floors_here(&self) -> Option<(Arc<Floors>, usize)> {
        let state = self.g.state;
        let floors = self.g.dungeon.floors.clone().filter(|f| {
            state.in_dungeon && state.cell.is_some_and(|c| u32::from(f.block) == c >> 16)
        })?;
        let (_, _, z) = state.local.unwrap_or((0.0, 0.0, 0.0));
        Some((floors, self.g.dungeon.level_of_player(state.cell, z)))
    }

    /// The map chosen with World or Dungeon; otherwise the dungeon the player stands in, when
    /// the route is in it or nowhere outdoors.
    fn under(&self) -> Under {
        let Some((floors, level)) = self.floors_here() else {
            return Under::World;
        };
        match self.s.map_zoom.pick {
            Some(MapPick::World) => return Under::World,
            Some(MapPick::Dungeon) => return Under::Dungeon(floors, level),
            None => {}
        }
        let v = &self.s.view;
        let here = v
            .points
            .iter()
            .filter_map(|p| p.spot)
            .any(|s| of_dungeon(&floors, dv::local(s, floors.block).0));
        let outdoors = !here && v.points.iter().any(|p| p.at.is_some());
        if outdoors {
            Under::World
        } else {
            Under::Dungeon(floors, level)
        }
    }

    /// The map of the route in `r`: what lies under it, the trail, the hunt area, the route and
    /// the player; a step named on hover and selected on a click. How many metres it shows
    /// across, and whether it drew the hunt area; `None` when there is nothing to show.
    pub(super) fn ground(&mut self, r: Rect) -> Option<Drawn> {
        let v = self.s.view.clone();
        self.ui.flush_text();
        // Everything chosen is let go when a route opens or ends, so the map fits the route or
        // the player again; the zoom and the level when the map changes between the world and a
        // dungeon.
        let routed = !v.points.is_empty();
        if self.s.map_zoom.routed != Some(routed) {
            self.s.map_zoom = MapZoom {
                routed: Some(routed),
                ..MapZoom::default()
            };
        }
        // Dungeon is chosen only while the player is in one.
        if self.s.map_zoom.pick == Some(MapPick::Dungeon) && self.floors_here().is_none() {
            self.s.map_zoom.pick = None;
        }
        let under = self.under();
        let indoors = matches!(under, Under::Dungeon(..));
        if self.s.map_zoom.indoors != Some(indoors) {
            let was = self.s.map_zoom;
            self.s.map_zoom = MapZoom {
                indoors: Some(indoors),
                routed: was.routed,
                pick: was.pick,
                follow: was.follow,
                ..MapZoom::default()
            };
        }
        let mut keys = None;
        let drawn = match under {
            Under::World => self.world(r, &v),
            Under::Dungeon(floors, player) => {
                let count = floors.levels.len();
                let open = self.g.dungeon.levels_open(&floors, player);
                let shown = self
                    .s
                    .map_zoom
                    .level
                    .map_or(player, |l| l.min(count.saturating_sub(1)));
                let (count, at) = place_among(&open, shown);
                let stands = place_among(&open, player).1;
                keys = Some((shown, open));
                Some(Drawn {
                    across: self.dungeon(r, &v, &floors, (shown, player)),
                    hunt: false,
                    below: Vec::new(),
                    ringed: false,
                    rises: Vec::new(),
                    levels: Some((at, stands, count)),
                })
            }
        };
        if let Some(d) = &drawn {
            self.zoom_keys(r);
            self.view_keys(r, indoors);
            if let (Some((shown, open)), Some(_)) = (keys, d.levels.filter(|l| l.2 > 1)) {
                self.level_keys(r, shown, &open);
            }
        }
        drawn
    }

    /// The zoom keys' places at the map's top right: in, then out under it.
    fn key_rects(&self, r: Rect) -> (Rect, Rect) {
        let (side, gap) = (self.u(KEY).round(), self.u(KEY_GAP).round());
        let zoom_in = Rect::new(r.right() - side - gap, r.y + gap, side, side);
        let zoom_out = Rect::new(zoom_in.x, zoom_in.bottom() + gap / 2.0, side, side);
        (zoom_in, zoom_out)
    }

    /// The World, Dungeon (only in a dungeon) and Here keys' places across the map's top middle.
    fn view_rects(&self, r: Rect) -> Vec<Rect> {
        let (side, gap) = (self.u(KEY).round(), self.u(KEY_GAP).round());
        let count: u8 = if self.floors_here().is_some() { 3 } else { 2 };
        let n = f32::from(count);
        let left = (r.x + (r.w - n * side - (n - 1.0) * gap) / 2.0).round();
        (0..count)
            .map(|i| Rect::new(left + f32::from(i) * (side + gap), r.y + gap, side, side))
            .collect()
    }

    /// World, Dungeon while the player is in one, and Here: the map shown, `indoors` the
    /// dungeon's, and back to the player.
    fn view_keys(&mut self, r: Rect, indoors: bool) {
        let rects = self.view_rects(r);
        let dungeon = self.floors_here().is_some();
        let state = self.g.state;
        let known = if dungeon {
            state.local.is_some()
        } else {
            self.s.view.here.is_some()
        };
        let lit = |on: bool| if on { Look::Lit } else { Look::Plain };
        let z = self.s.map_zoom;
        let centred = z.follow && z.pan == (0.0, 0.0) && z.level.is_none();
        let mut keys = vec![(
            "world",
            Glyph::Globe,
            lit(!indoors),
            "World\nShows the land, even while you are in a dungeon.",
        )];
        if dungeon {
            keys.push((
                "dungeon",
                Glyph::Stairs,
                lit(indoors),
                "Dungeon\nShows the dungeon you are in, a level at a time.",
            ));
        }
        let here = if known {
            lit(centred)
        } else {
            Look::Off("Where you are isn't known yet.")
        };
        keys.push((
            "here",
            Glyph::Locate,
            here,
            "Here\nShows the map you are on, centered on you and on your own level.",
        ));
        for ((name, glyph, look, tip), at) in keys.into_iter().zip(rects) {
            if !flat::icon_key(&mut self.ui, name, at, glyph, look, None, tip)
                || matches!(look, Look::Off(_))
            {
                continue;
            }
            let zoom = &mut self.s.map_zoom;
            match name {
                "world" => (zoom.pick, zoom.follow) = (Some(MapPick::World), false),
                "dungeon" => (zoom.pick, zoom.follow) = (Some(MapPick::Dungeon), false),
                _ => {
                    *zoom = MapZoom {
                        indoors: zoom.indoors,
                        routed: zoom.routed,
                        pick: Some(if dungeon {
                            MapPick::Dungeon
                        } else {
                            MapPick::World
                        }),
                        follow: true,
                        ..MapZoom::default()
                    };
                }
            }
        }
    }

    /// The level keys' places at the map's top left: up, then down under it.
    fn level_rects(&self, r: Rect) -> (Rect, Rect) {
        let (side, gap) = (self.u(KEY).round(), self.u(KEY_GAP).round());
        let up = Rect::new(r.x + gap, r.y + gap, side, side);
        let down = Rect::new(up.x, up.bottom() + gap / 2.0, side, side);
        (up, down)
    }

    /// The level keys in a dungeon with the levels `open`: the one above or below `shown`, from
    /// the next frame.
    fn level_keys(&mut self, r: Rect, shown: usize, open: &[usize]) {
        let above = open.iter().find(|l| **l > shown).copied();
        let below = open.iter().rev().find(|l| **l < shown).copied();
        let (up, down) = self.level_rects(r);
        for (name, at, glyph, to, rise, tip) in [
            ("level up", up, Glyph::CaretUp, above, true, "Up one level"),
            (
                "level down",
                down,
                Glyph::CaretDown,
                below,
                false,
                "Down one level",
            ),
        ] {
            let why = if rise {
                "This is the top level."
            } else {
                "This is the bottom level."
            };
            let look = if to.is_some() {
                Look::Plain
            } else {
                Look::Off(why)
            };
            if flat::icon_key(&mut self.ui, name, at, glyph, look, None, tip) && to.is_some() {
                self.s.map_zoom.level = to;
            }
        }
    }

    /// The zoom keys: a notch in or out about the map's middle, from the next frame.
    fn zoom_keys(&mut self, r: Rect) {
        let (zoom_in, zoom_out) = self.key_rects(r);
        let (z, least) = (self.s.map_zoom.notches, self.s.map_zoom.least);
        let edge = if self.s.map_zoom.indoors == Some(false) {
            "Zoomed out further, the map would show past the edge of the world map."
        } else {
            "The map is zoomed out as far as it goes."
        };
        let look = |on: bool, why| if on { Look::Plain } else { Look::Off(why) };
        if flat::icon_key(
            &mut self.ui,
            "zoom in",
            zoom_in,
            Glyph::Plus,
            look(z < NOTCHES.1, "The map is zoomed in as far as it goes."),
            None,
            "Zoom In\nThe mouse wheel over the map zooms too, and a drag moves it.",
        ) && z < NOTCHES.1
        {
            self.s.map_zoom.notch(1);
        }
        if flat::icon_key(
            &mut self.ui,
            "zoom out",
            zoom_out,
            Glyph::Minus,
            look(z > least, edge),
            None,
            "Zoom Out\nZoomed back to where it started, the map fits the route again.",
        ) && z > least
        {
            self.s.map_zoom.notch(-1);
        }
    }

    /// `fitted` as the player has zoomed and moved it: the wheel over the map zooms about the
    /// pointer, and a drag moves the map while it is zoomed.
    /// Following the player, the map is about `you` rather than the fit's middle.
    fn look(&mut self, r: Rect, fitted: View, world: bool, you: Option<(f32, f32)>) -> View {
        let pointer = self.pointer(r);
        let input = &mut *self.ui.ctx.input;
        let zoom = &mut self.s.map_zoom;
        // Outdoors it shows nothing past the world map's edges: zoomed out no further than its
        // width, the last notch out showing it whole, and moved no further than its edges.
        let least_scale = if world {
            r.w.max(r.h) / WORLD_SIDE
        } else {
            0.0
        };
        zoom.least = if world {
            #[allow(clippy::cast_possible_truncation)] // LINT-OK: a few dozen notches.
            let n = (logf(least_scale / fitted.scale) / logf(NOTCH)).floor() as i32;
            n.min(0)
        } else {
            NOTCHES.0
        };
        zoom.notches = zoom.notches.max(zoom.least);
        let base = you.filter(|_| zoom.follow).unwrap_or(fitted.centre);
        let at = |z: &MapZoom| {
            let scale = (fitted.scale * z.times()).max(least_scale);
            let mut centre = (base.0 + z.pan.0, base.1 + z.pan.1);
            if world {
                let hold = |c: f32, half: f32| {
                    if 2.0 * half >= WORLD_SIDE {
                        WORLD_SIDE / 2.0
                    } else {
                        c.clamp(half, WORLD_SIDE - half)
                    }
                };
                centre = (
                    hold(centre.0, r.w / 2.0 / scale),
                    hold(centre.1, r.h / 2.0 / scale),
                );
            }
            View::new(centre, scale, fitted.middle, 0.0)
        };
        if let Some(m) = pointer {
            let turned = input.wheel;
            if turned != 0.0 {
                input.wheel = 0.0;
                let spot = at(zoom).under(m);
                let by = zoom.whole(turned);
                zoom.notch(by);
                if zoom.notches != 0 {
                    // The spot under the pointer stays under it.
                    let now = at(zoom).under(m);
                    zoom.pan.0 += spot.0 - now.0;
                    zoom.pan.1 += spot.1 - now.1;
                }
            }
            if input.pressed[0] {
                zoom.drag = Some(m);
            }
        }
        match zoom.drag {
            Some(was) if input.down[0] => {
                let m = input.mouse;
                if zoom.notches != 0 && m != was {
                    let scale = at(zoom).scale;
                    zoom.pan.0 -= (m.0 - was.0) / scale;
                    zoom.pan.1 += (m.1 - was.1) / scale;
                }
                zoom.drag = Some(m);
            }
            _ => zoom.drag = None,
        }
        // Held at the edges, so a drag past them comes straight back.
        let view = at(zoom);
        if zoom.notches != 0 {
            zoom.pan = (view.centre.0 - base.0, view.centre.1 - base.1);
        }
        view
    }

    /// The route outdoors, over the World map's picture and its places.
    fn world(&mut self, r: Rect, v: &NavView) -> Option<Drawn> {
        let k = self.ui.k;
        let state = self.g.state;
        let outdoors = !state.in_dungeon;
        // A dungeon's steps stand where its landblock is on the world grid, mostly out at sea:
        // they are left off, and the step before them is ringed as the way down.
        let below: Vec<usize> = v
            .points
            .iter()
            .enumerate()
            .filter(|(_, p)| {
                p.at.is_some_and(|at| {
                    let z = p.spot.map_or(0.0, |s| s.up as f32 / 100.0);
                    self.s.underground.holds(at, z)
                })
            })
            .map(|(i, _)| i)
            .collect();
        let on_land = |i: usize| !below.contains(&i);
        // Each portal step's landing, where it is on the land.
        let landings: Vec<Option<(f32, f32)>> = v
            .points
            .iter()
            .map(|p| {
                let (east, north, up) = p.exit?.metres();
                #[allow(clippy::cast_possible_truncation)] // LINT-OK: metres across the world.
                let (east, north, up) = (east as f32, north as f32, up as f32);
                let at = (north / UNIT - CORNER, east / UNIT - CORNER);
                (!self.s.underground.holds(at, up)).then_some((east, north))
            })
            .collect();
        // The steps on the land, and where the route comes back up from underground: an
        // underground portal step leading out onto the land stands at its landing.
        let mut placed: Vec<Placed> = Vec::new();
        for (index, p) in v.points.iter().enumerate() {
            let Some(at) = p.at else { continue };
            let step = Placed {
                index,
                spot: metres(at),
                alpha: 1.0,
                level: None,
                exit: landings[index],
                rises: false,
            };
            if on_land(index) {
                placed.push(step);
            } else if let Some(up) =
                landings[index].filter(|_| p.kind == NavKind::Portal && on_land(index + 1))
            {
                placed.push(Placed {
                    spot: up,
                    exit: None,
                    rises: true,
                    ..step
                });
            }
        }
        // While a route walked once is hunted, the map is fitted to what is left of it.
        let from = v
            .next
            .filter(|_| v.hunts && v.end == NavEnd::Once)
            .and_then(|next| placed.iter().position(|s| s.index >= next))
            .map_or(0, |j| j.saturating_sub(1));
        let mut spots: Vec<(f32, f32)> = placed[from..]
            .iter()
            .flat_map(|s| [Some(s.spot), s.exit])
            .flatten()
            .collect();
        let crumbs: Vec<(f32, f32)> = if v.crumbs_on && outdoors {
            v.crumbs.iter().map(|c| metres((c.0, c.1))).collect()
        } else {
            Vec::new()
        };
        let here = v.here.filter(|_| outdoors).map(metres);
        // With no route, the map is about the player; the trail is drawn where it falls.
        if from == 0 && (!spots.is_empty() || here.is_none()) {
            spots.extend(&crumbs);
        }
        spots.extend(here);
        let hunt = v
            .hunt_area
            .filter(|_| outdoors)
            .map(|a| (metres(a.at), a.radius_metres));
        if let Some(((e, n), radius)) = hunt {
            spots.extend([(e - radius, n - radius), (e + radius, n + radius)]);
        }
        // The world chosen from a dungeon with nothing outdoors to show: all of it.
        if spots.is_empty() && self.s.map_zoom.pick == Some(MapPick::World) {
            spots.extend([(0.0, 0.0), (WORLD_SIDE, WORLD_SIDE)]);
        }
        let (west, south, east, north) = bounds(&spots)?;
        // Fitted to the route, but never narrower than a few of the radar's reaches.
        let side = r.w.min(r.h);
        let extent = (east - west).max(north - south).max(1.0);
        let scale = ((side - self.u(ROOM)) / extent)
            .min(side / crate::ui::hud::nav_map_least(state))
            .max(1e-3);
        let centre = ((west + east) / 2.0, (south + north) / 2.0);
        let fitted = View::new(centre, scale, (r.x + r.w / 2.0, r.y + r.h / 2.0), 0.0);
        let view = self.look(r, fitted, true, here);
        let sheet = Sheet { view, area: r, k };
        let pointer = self.pointer(r);
        let hovered = pointer.and_then(|m| dv::nearest(&placed, &view, m, self.u(PICK)));

        self.ui.p.list.push_clip(r);
        self.picture(r, &view);
        let place = self.places(r, &view, pointer.filter(|_| hovered.is_none()));
        if let Some((at, radius)) = hunt {
            dv::hunt_ring(self.ui.p, &sheet, at, radius, HUNT);
        }
        self.trail(&view, &crumbs);
        self.route(&sheet, v, &placed, hovered);
        let ways_down = self.ways_down(&sheet, &placed, &below);
        if let Some(at) = here {
            dv::arrow(self.ui.p, view.on(at), k, state.heading.to_radians());
        }
        self.ui.p.list.pop_clip();

        if let Some(s) = hovered {
            let step = &v.points[s.index];
            let mut lines = vec![step.detail.clone()];
            if v.hunts && v.next == Some(s.index) {
                lines.push("Walking here next.".to_owned());
            }
            if let Some((_, under)) = ways_down.iter().find(|(i, _)| *i == s.index) {
                lines.push(format!(
                    "It leads underground to {}.",
                    steps_named(under).to_lowercase()
                ));
            }
            lines.retain(|l| !l.is_empty());
            let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
            self.tip(&format!("Step {}, {}", s.index + 1, step.label), &lines);
        } else if let Some(place) = place {
            let lines: Vec<&str> = place.detail.iter().flat_map(|d| d.lines()).collect();
            self.tip(&place.name, &lines);
        }
        self.pick(&view, hovered);
        self.s.map_view = Some(view);
        Some(Drawn {
            across: side / view.scale,
            hunt: hunt.is_some(),
            below,
            ringed: !ways_down.is_empty(),
            rises: placed.iter().filter(|s| s.rises).map(|s| s.index).collect(),
            levels: None,
        })
    }

    /// Ring each step of `placed` that leads to steps of `below`, in the dungeon colour; each one
    /// with the steps it leads to.
    fn ways_down(
        &mut self,
        sheet: &Sheet,
        placed: &[Placed],
        below: &[usize],
    ) -> Vec<(usize, Vec<usize>)> {
        let mut out = Vec::new();
        for s in placed.iter().filter(|s| !s.rises) {
            let under: Vec<usize> = (s.index + 1..).take_while(|i| below.contains(i)).collect();
            if under.is_empty() {
                continue;
            }
            let at = sheet.view.on(s.spot);
            if sheet.area.contains(at.0, at.1) {
                aw::ring(self.ui.p, at, 10.0 * sheet.k, 2.0 * sheet.k, DOWN, false);
            }
            out.push((s.index, under));
        }
        out
    }

    /// The route in a dungeon, over the shared picture of the level shown fitted to the route's
    /// steps on it, or about the player where none are; steps on the levels beside it fainter.
    fn dungeon(
        &mut self,
        r: Rect,
        v: &NavView,
        floors: &Arc<Floors>,
        (level, player): (usize, usize),
    ) -> f32 {
        let k = self.ui.k;
        let state = self.g.state;
        let shows = Shows {
            legend: false,
            all_levels: false,
            route: true,
            rotate: false,
        };
        let (west, south, east, north) = floors.bounds;
        let whole = ((west + east) / 2.0, (south + north) / 2.0);
        let seen = self.g.dungeon.seen(floors);
        let mut scene = Scene {
            floors,
            view: View::of(floors, r, whole, 1.0, 0.0),
            area: r,
            level,
            player,
            shows,
            seen: seen.as_deref(),
            k,
            pointer: None,
        };
        let placed = dv::placed(&scene, v);
        let (x, y, _) = state.local.unwrap_or((0.0, 0.0, 0.0));
        let mut spots: Vec<(f32, f32)> = placed
            .iter()
            .filter(|s| s.level.is_some_and(|(l, _)| l == level))
            .map(|s| s.spot)
            .collect();
        let side = r.w.min(r.h);
        let middle = (r.x + r.w / 2.0, r.y + r.h / 2.0);
        if spots.is_empty() {
            // No route here: the player and the rooms about them, on their level.
            if level == player && state.local.is_some() {
                let scale = scene.view.scale.max(side / AROUND);
                scene.view = View::new((x, y), scale, middle, 0.0);
            }
        } else {
            if level == player {
                spots.push((x, y));
            }
            if let Some((west, south, east, north)) = bounds(&spots) {
                let extent = (east - west).max(north - south).max(1.0);
                let scale = ((side - self.u(ROOM)) / extent).min(side / DUNGEON_LEAST);
                let centre = ((west + east) / 2.0, (south + north) / 2.0);
                scene.view = View::new(centre, scale, middle, 0.0);
            }
        }
        let view = self.look(r, scene.view, false, state.local.map(|(x, y, _)| (x, y)));
        scene.view = view;
        scene.pointer = self.pointer(r);
        let hovered = scene
            .pointer
            .and_then(|m| dv::nearest(&placed, &view, m, self.u(PICK)));
        let crumbs: Vec<(f32, f32)> = if v.crumbs_on {
            v.crumbs
                .iter()
                .map(|c| in_block((c.0, c.1), floors.block))
                .filter(|c| of_dungeon(floors, *c))
                .collect()
        } else {
            Vec::new()
        };

        self.ui.p.list.push_clip(r);
        let mut turned = dv::Turned::default();
        dv::picture(self.ui.p, self.g.dungeon, &scene, &mut turned);
        let stair = dv::stairs(&scene);
        self.trail(&view, &crumbs);
        let place = dungeon_marks::draw(
            self.ui.p,
            &scene,
            &self.g.dungeon.places,
            &[],
            state.standing(),
        );
        let sheet = Sheet { view, area: r, k };
        self.route(&sheet, v, &placed, hovered);
        dv::you(self.ui.p, &scene, state);
        self.ui.p.list.pop_clip();

        if let Some(s) = hovered {
            let (title, lines) = dv::step_tip(v, floors, &s);
            let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
            self.tip(&title, &lines);
        } else if let Some((title, lines)) = place {
            let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
            self.tip(&title, &lines);
        } else if let Some(name) = stair {
            self.tip(&name, &[]);
        }
        self.pick(&view, hovered);
        self.s.map_view = Some(view);
        r.w.min(r.h) / view.scale
    }

    /// The pointer, where it is over the map `r`.
    fn pointer(&mut self, r: Rect) -> Option<(f32, f32)> {
        let m = self.ui.ctx.input.mouse;
        let (zoom_in, zoom_out) = self.key_rects(r);
        let (up, down) = self.level_rects(r);
        let levels = if self.s.map_zoom.indoors == Some(true) {
            [up, down]
        } else {
            [Rect::default(); 2]
        };
        let views = self.view_rects(r);
        let on_keys = [zoom_in, zoom_out]
            .iter()
            .chain(&levels)
            .chain(&views)
            .any(|k| k.contains(m.0, m.1));
        (self.ui.ctx.over_quiet(&r) && !on_keys).then_some(m)
    }

    /// The World map's picture of what `view` shows in `r`, once there is one.
    fn picture(&mut self, r: Rect, view: &View) {
        let art = self.ui.p.art;
        if !self.g.map.is_ready() && art.lookup(map::OVERVIEW_KEY).flatten().is_none() {
            return;
        }
        // The picture draws an eighth of a metre a pixel, north up.
        let per_metre = 1.0 / 8.0;
        let (e, n) = view.centre;
        let at = map::map_pixel(f64::from(n / UNIT - CORNER), f64::from(e / UNIT - CORNER));
        let (w, h) = (r.w / view.scale * per_metre, r.h / view.scale * per_metre);
        let shown = Rect::new(at.0 - w / 2.0, at.1 - h / 2.0, w, h);
        self.g.map.draw_part(self.ui.p, self.g.time, r, shown);
    }

    /// The places over the picture, as the World tab marks them at this zoom: the towns' icons
    /// and names, then the other places' marks. The place under `pointer`.
    fn places(&mut self, r: Rect, view: &View, pointer: Option<(f32, f32)>) -> Option<Place> {
        let state = self.g.state;
        let places = Arc::clone(&self.g.places);
        // The World tab's zoom that shows as much.
        let zoom = MAP_SIZE / (r.w.min(r.h) / view.scale / 8.0).max(1.0);
        let k = self.ui.k;
        let p = &mut *self.ui.p;
        let size = k / p.scale;
        let town = TextStyle::new(Family::Heading, 12.0 * size, 0xFFF3_EAD2).edge(0xFF00_0000);
        let small = TextStyle::new(Family::Body, 10.0 * size, 0xFFF3_EAD2).edge(0xFF00_0000);
        let found = (!state.is_admin).then(|| self.g.discovery.found(&places).to_vec());
        #[allow(clippy::cast_possible_truncation)] // LINT-OK: a coordinate within the world.
        let on = |place: &Place| view.on(metres((place.ns as f32, place.ew as f32)));
        let mut taken: Vec<Rect> = Vec::new();
        let mut nearest: Option<(f32, usize)> = None;
        let mut near = |d: f32, i: usize| {
            if d <= PICK * k && nearest.is_none_or(|(best, _)| d < best) {
                nearest = Some((d, i));
            }
        };
        for (i, place) in places.iter().enumerate() {
            if place.kind != PlaceKind::Town {
                continue;
            }
            let at = on(place);
            if !r.contains(at.0, at.1) {
                continue;
            }
            let style = TownStyle::of(&place.name);
            let side = TOWN * k * style.size();
            let icon = Rect::new(at.0 - side / 2.0, at.1 - side / 2.0, side, side);
            match p.art.cached(style.key(), || Some(map::town_icon(style))) {
                Some(sprite) => p.sprite(&sprite, icon, WHITE),
                None => p.fill(icon, PlaceKind::Town.colour()),
            }
            taken.push(icon);
            let (w, h) = (p.measure(&town, &place.name), p.line_height(&town));
            let name = Rect::new(at.0 - w / 2.0, icon.bottom(), w, h);
            if !taken.iter().any(|t| t.intersect(&name).is_some()) {
                p.text(&town, name.x, name.y, &place.name);
                taken.push(name);
            }
            if let Some(m) = pointer {
                near(hypotf(m.0 - at.0, m.1 - at.1), i);
            }
        }
        let mark = MARK * k;
        for (i, place) in places.iter().enumerate() {
            let kind = place.kind;
            let shown = kind != PlaceKind::Town
                && (state.is_admin
                    || kind.players_see()
                    || place.on_era_map
                    || found
                        .as_ref()
                        .is_some_and(|f| f.get(i).copied().unwrap_or(false)))
                && zoom >= kind.marked_from();
            if !shown {
                continue;
            }
            let at = on(place);
            if !r.contains(at.0, at.1) {
                continue;
            }
            let square = Rect::new(at.0 - mark / 2.0, at.1 - mark / 2.0, mark, mark);
            p.fill(square, 0xFF10_1010);
            p.fill(square.inset(k), kind.colour());
            if kind.named_at(zoom) {
                let (w, h) = (p.measure(&small, &place.name), p.line_height(&small));
                let name = Rect::new(at.0 + mark, at.1 - h / 2.0, w, h);
                if !taken.iter().any(|t| t.intersect(&name).is_some()) {
                    p.text(&small, name.x, name.y, &place.name);
                    taken.push(name);
                }
            }
            if let Some(m) = pointer {
                near(hypotf(m.0 - at.0, m.1 - at.1), i);
            }
        }
        nearest.and_then(|(_, i)| places.get(i).cloned())
    }

    /// The breadcrumb trail at `crumbs`, a speck each.
    fn trail(&mut self, view: &View, crumbs: &[(f32, f32)]) {
        let colour = with_alpha(self.ui.t.text, 0.75);
        let s = self.u(2.0).max(1.0);
        let every = (crumbs.len() / 600).max(1);
        for c in crumbs.iter().step_by(every) {
            let (x, y) = view.on(*c);
            self.ui.p.fill(
                Rect::new((x - s / 2.0).round(), (y - s / 2.0).round(), s, s),
                colour,
            );
        }
    }

    /// The route by the maps' shared layer, the next step ringed in its colour, and every step
    /// selected ringed in white.
    fn route(&mut self, sheet: &Sheet, v: &NavView, placed: &[Placed], hovered: Option<Placed>) {
        let marks = RouteMarks {
            hovered: hovered.map(|s| s.index),
            ..RouteMarks::default()
        };
        let drawn = dv::route_on(self.ui.p, sheet, v, placed, marks, &|_| false);
        let k = sheet.k;
        for (id, q) in &drawn {
            if self.s.selected.contains(id) {
                aw::ring(self.ui.p, *q, 12.5 * k, 1.5 * k, WHITE, false);
            }
        }
        self.s.map_steps = drawn;
    }

    /// A click on the step `hovered` selects it as a click in the list does.
    fn pick(&mut self, view: &View, hovered: Option<Placed>) {
        let Some(s) = hovered else { return };
        let at = view.on(s.spot);
        let reach = self.u(PICK);
        let hit = Rect::new(at.0 - reach, at.1 - reach, 2.0 * reach, 2.0 * reach);
        if self.ui.ctx.input.clicked(&hit) {
            let ids: Vec<u64> = self.s.view.points.iter().map(|p| p.id).collect();
            if let Some(id) = ids.get(s.index).copied() {
                self.select(id, &ids);
            }
        }
    }

    /// The legend under the map from `at`: how far it shows across, the next step's ring, and
    /// the hunt area where drawn, and the steps underground and the way down; a line each.
    pub(super) fn legend(&mut self, at: Rect, drawn: &Drawn) {
        let dim = self.ui.t.dim;
        let line = self.u(14.0);
        let mut lines = vec![format!("{:.0} meters across.", drawn.across)];
        if !self.s.view.points.is_empty() {
            lines.push("The next step is ringed in yellow.".to_owned());
        }
        if drawn.hunt {
            lines.push("The shaded circle is the hunt area.".to_owned());
        }
        if let Some((shown, player, count)) = drawn.levels.filter(|l| l.2 > 1) {
            lines.push(format!("Level {} of {count} is shown.", count - shown));
            if shown != player {
                lines.push(format!("You are on level {}.", count - player));
            }
        }
        if !drawn.below.is_empty() {
            let verb = if drawn.below.len() == 1 { "is" } else { "are" };
            lines.push(format!("{} {verb} underground.", steps_named(&drawn.below)));
            if drawn.ringed {
                lines.push("The orange ring is the way down.".to_owned());
            }
        }
        if !drawn.rises.is_empty() {
            let (verb, ring) = if drawn.rises.len() == 1 {
                ("comes", "a purple ring")
            } else {
                ("come", "purple rings")
            };
            lines.push(format!(
                "{} {verb} up at {ring}.",
                steps_named(&drawn.rises)
            ));
        }
        for (i, words) in lines.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)] // LINT-OK: five lines.
            let r = Rect::new(at.x, at.y + line * i as f32, at.w, line);
            self.text(r, Face::Narrow10, dim, Align::Left, words);
        }
    }
}
