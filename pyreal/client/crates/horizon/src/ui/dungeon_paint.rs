//! A dungeon's floors painted as the world map paints the land: the ground of each room in its own
//! floor's color, walls and slopes shaded from a light in the north-west, a dark outline, and the
//! rock round it darkening from the walls with two rings, as the sea does from the coast. Stairs
//! run from dark at the foot to light at the top, and fade into the light where they leave the
//! level going up and into the dark going down. What stands in the rooms is drawn as the world map
//! draws roofs.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

use pyreal_assets::Decode as _;
use pyreal_dat::{DbType, RetailDatStore};
use pyreal_primitives::frame::localtoglobal;
use pyreal_primitives::num::math::hypotf;
use pyreal_primitives::{DataId, Vec3};
use pyreal_world_data::env_cells::{dungeon_cell, DecodedCell};

use super::dungeon::{Floors, Look, Seen, FAR_LEVEL, NEAR_LEVEL};
use crate::art::Image;

type Rgb = [f32; 3];
type At = (f32, f32);

/// The rock beside a wall, the rock away from it, and a ring's color.
const ROCK: Rgb = [74.0, 63.0, 51.0];
pub const DEEP: Rgb = [45.0, 40.0, 37.0];
const RING: Rgb = [112.0, 97.0, 76.0];
/// The rings' distances from the wall in metres, and their strengths.
const RINGS: [(f32, f32); 2] = [(1.5, 0.5), (3.6, 0.34)];
/// How far from the wall the rock is as dark as it gets, and where it fades out of the picture.
const ROCK_ENDS: f32 = 7.0;
/// The walls' outline and the ledges'.
const EDGE: Rgb = [50.0, 42.0, 32.0];
const LEVEL: Rgb = [104.0, 92.0, 74.0];
/// What stands in a room: its side toward the light, its side away and its edge.
const THING: [Rgb; 2] = [[168.0, 124.0, 80.0], [120.0, 82.0, 54.0]];
const THING_EDGE: Rgb = [44.0, 32.0, 26.0];
const GRID: Rgb = [24.0, 28.0, 34.0];
/// Metres between grid lines, and between the treads drawn across a ramp.
const GRID_METRES: f32 = 10.0;
const TREAD: f32 = 0.5;
/// How far past a doorway an unexplored room is seen into, in metres, and the fog's color.
const FOG: f32 = 5.0;
const MIST: Rgb = [96.0, 92.0, 88.0];
/// What a stair off the level fades into: the light going up, the dark going down.
const ABOVE: Rgb = [250.0, 238.0, 206.0];
const BELOW: Rgb = [14.0, 11.0, 10.0];
/// A floor whose color can't be read.
const UNREAD: Rgb = [138.0, 126.0, 106.0];
/// How much of one level may lie over another for the two to share a drawing.
const OVERLAP: f32 = 0.04;
/// The most pixels worked on; a larger picture is drawn without smoothing.
const MOST_SMOOTHED: usize = 11_000_000;

/// A drawn floor polygon in landblock metres.
#[derive(Debug, Clone)]
struct Ground {
    pts: Vec<Vec3>,
    /// Its slope east and north, in metres a metre.
    slope: At,
    cell: u16,
    color: Rgb,
    ramp: bool,
}

/// What stands in a room, by its outline from above and how high it stands.
#[derive(Debug, Clone)]
struct Thing {
    outline: Vec<At>,
    top: f32,
    cell: u16,
}

/// What the painting needs of a dungeon beyond its floors.
#[derive(Debug, Clone, Default)]
pub struct Rooms {
    ground: Vec<Ground>,
    things: Vec<Thing>,
}

/// A bridge: something placed in a room that is walked on, clear of the ground, from a floor at its
/// own height.
#[derive(Debug, Clone)]
pub(super) struct Deck {
    /// The room it is placed in, and which of what is placed there it is.
    of: (u16, usize),
    /// What is walked on of it.
    tops: Vec<Vec<Vec3>>,
    color: Rgb,
    /// The rooms whose floors it is walked onto from.
    pub(super) joins: BTreeSet<u16>,
}

impl Deck {
    /// The room it is placed in.
    pub(super) const fn cell(&self) -> u16 {
        self.of.0
    }

    /// The middle of its lowest top and of its highest, railings and the like left out.
    pub(super) fn ends(&self) -> (Vec3, Vec3) {
        let sized = |t: &&Vec<Vec3>| area(&t.iter().map(|v| (v.x, v.y)).collect::<Vec<_>>());
        let widest = self.tops.iter().map(|t| sized(&t)).fold(0.0, f32::max);
        let mut middles: Vec<Vec3> = self
            .tops
            .iter()
            .filter(|t| sized(t) >= widest.min(RAILING))
            .map(|t| {
                #[allow(clippy::cast_precision_loss)] // LINT-OK: a few corners.
                let n = t.len() as f32;
                t.iter().fold(Vec3::new(0.0, 0.0, 0.0), |m, v| {
                    Vec3::new(m.x + v.x / n, m.y + v.y / n, m.z + v.z / n)
                })
            })
            .collect();
        middles.sort_by(|a, b| a.z.total_cmp(&b.z));
        let none = Vec3::new(0.0, 0.0, 0.0);
        (
            middles.first().copied().unwrap_or(none),
            middles.last().copied().unwrap_or(none),
        )
    }

    /// Whether it climbs from floor to floor, as a spiral stair does.
    pub(super) fn climbs(&self) -> bool {
        let (foot, top) = self.ends();
        top.z - foot.z > DECK_CLIMBS
    }

    /// What is walked on of it, each with whether it slopes or is a step.
    pub(super) fn tops(&self) -> impl Iterator<Item = (&[Vec3], bool)> + '_ {
        let climbs = self.climbs();
        self.tops.iter().map(move |t| {
            let slopes = normal(t).is_some_and(|n| n.z < super::dungeon::FLAT_UP);
            (&t[..], climbs || slopes)
        })
    }
}

/// A bridge has at least so much flat top this far clear of the ground, in square metres and
/// metres, and meets a floor within so far along and so far up or down.
const DECK_AREA: f32 = 3.0;
const DECK_CLEAR: f32 = 1.0;
const DECK_MEETS: (f32, f32) = (0.6, 0.45);
/// A top smaller than this, in square metres, is a railing where the bridge has a larger one, and
/// a bridge that climbs more than this is a stair.
const RAILING: f32 = 1.5;
const DECK_CLIMBS: f32 = 2.0;
/// What stands in a room without walls of its own is solid up to this size, in square metres.
const WALKED_THROUGH: f32 = 4.0;
/// A step at least this high shows its edge, in metres.
const STEP: f32 = 0.15;

/// Whether `at` is inside the outline `p`.
fn inside(p: &[Vec3], at: At) -> bool {
    let mut within = false;
    for (a, b) in p.iter().zip(p.iter().cycle().skip(1)) {
        if (a.y > at.1) != (b.y > at.1) && at.0 < a.x + (at.1 - a.y) / (b.y - a.y) * (b.x - a.x) {
            within = !within;
        }
    }
    within
}

/// How far `at` is from the outline `p` along the ground, none inside it.
fn apart(p: &[Vec3], at: At) -> f32 {
    if inside(p, at) {
        return 0.0;
    }
    p.iter()
        .zip(p.iter().cycle().skip(1))
        .map(|(a, b)| {
            let (dx, dy) = (b.x - a.x, b.y - a.y);
            let t = ((at.0 - a.x) * dx + (at.1 - a.y) * dy) / (dx * dx + dy * dy).max(1e-6);
            let t = t.clamp(0.0, 1.0);
            hypotf(at.0 - a.x - t * dx, at.1 - a.y - t * dy)
        })
        .fold(f32::MAX, f32::min)
}

/// The height of the plane of `p` at `at`.
fn height(p: &[Vec3], at: At) -> Option<f32> {
    let (n, o) = (normal(p)?, p.first()?);
    (n.z > 1e-3).then(|| o.z - ((at.0 - o.x) * n.x + (at.1 - o.y) * n.y) / n.z)
}

/// The bridges among what is placed in the cells `cells`, whose floors are `floors`, by room.
pub(super) fn read_decks<'a>(
    store: &RetailDatStore,
    cells: impl Iterator<Item = &'a DecodedCell>,
    floors: &[(Vec<Vec3>, u16)],
) -> Vec<Deck> {
    let mut models: HashMap<u32, Vec<Part>> = HashMap::new();
    let mut maybe: Vec<Deck> = Vec::new();
    for d in cells {
        let cell = u16::try_from(d.id.0 & 0xFFFF).unwrap_or(0);
        for (i, s) in pyreal_world_data::env_cells::cell_statics(d)
            .into_iter()
            .enumerate()
        {
            let parts = models
                .entry(s.id.0)
                .or_insert_with(|| parts_of(store, s.id));
            let tops: Vec<Vec<Vec3>> = parts
                .iter()
                .flat_map(|p| &p.walls)
                .map(|w| w.iter().map(|v| localtoglobal(&s.frame, *v)).collect())
                .filter(|w: &Vec<Vec3>| normal(w).is_some_and(|n| n.z >= super::dungeon::FLOOR_UP))
                .collect();
            let clear: f32 = tops
                .iter()
                .filter(|t| normal(t).is_some_and(|n| n.z >= super::dungeon::FLAT_UP))
                .filter(|t| {
                    #[allow(clippy::cast_precision_loss)] // LINT-OK: a few corners.
                    let n = t.len() as f32;
                    let at = t
                        .iter()
                        .fold((0.0, 0.0), |m, v| (m.0 + v.x / n, m.1 + v.y / n));
                    let Some(top) = height(t, at) else {
                        return false;
                    };
                    floors
                        .iter()
                        .filter(|f| inside(&f.0, at))
                        .filter_map(|f| height(&f.0, at))
                        .all(|z| z > top + DECK_CLEAR || z < top - DECK_CLEAR)
                })
                .map(|t| area(&t.iter().map(|v| (v.x, v.y)).collect::<Vec<_>>()))
                .sum();
            if clear < DECK_AREA {
                continue;
            }
            let color = parts
                .iter()
                .find_map(|p| p.surface.and_then(|id| surface_color(store, id)))
                .unwrap_or(UNREAD);
            maybe.push(Deck {
                of: (cell, i),
                tops,
                color: as_ground(color),
                joins: BTreeSet::new(),
            });
        }
    }
    // From the floors out, as one bridge can be walked onto from another.
    let meets = |a: &[Vec3], b: &[Vec3]| {
        a.iter()
            .zip(a.iter().cycle().skip(1))
            .flat_map(|(v, w)| {
                [
                    *v,
                    Vec3::new((v.x + w.x) / 2.0, (v.y + w.y) / 2.0, (v.z + w.z) / 2.0),
                ]
            })
            .any(|v| {
                let at = (v.x, v.y);
                height(b, at).is_some_and(|z| (z - v.z).abs() <= DECK_MEETS.1)
                    && apart(b, at) <= DECK_MEETS.0
            })
    };
    let touch = |a: &[Vec3], b: &[Vec3]| meets(a, b) || meets(b, a);
    for d in &mut maybe {
        d.joins = floors
            .iter()
            .filter(|f| d.tops.iter().any(|t| touch(t, &f.0)))
            .map(|f| f.1)
            .collect();
    }
    let (mut decks, mut left): (Vec<Deck>, Vec<Deck>) =
        maybe.into_iter().partition(|d| !d.joins.is_empty());
    let mut next = 0;
    while let Some(on) = decks.get(next).cloned() {
        next += 1;
        let (joined, others): (Vec<Deck>, Vec<Deck>) = left
            .into_iter()
            .partition(|d| d.tops.iter().any(|t| on.tops.iter().any(|o| touch(t, o))));
        decks.extend(joined.into_iter().map(|d| Deck {
            joins: on.joins.clone(),
            ..d
        }));
        left = others;
    }
    decks
}

/// The normal of a polygon, a unit long.
fn normal(p: &[Vec3]) -> Option<Vec3> {
    let (a, b, c) = (p.first()?, p.get(1)?, p.get(2)?);
    let (u, w) = (
        (b.x - a.x, b.y - a.y, b.z - a.z),
        (c.x - a.x, c.y - a.y, c.z - a.z),
    );
    let n = Vec3::new(
        u.1 * w.2 - u.2 * w.1,
        u.2 * w.0 - u.0 * w.2,
        u.0 * w.1 - u.1 * w.0,
    );
    let len = (n.x * n.x + n.y * n.y + n.z * n.z).sqrt();
    (len > 1e-6).then(|| Vec3::new(n.x / len, n.y / len, n.z / len))
}

/// The drawn ground of the cells `cells`.
pub(super) fn read_ground<'a>(
    store: &RetailDatStore,
    cells: impl Iterator<Item = &'a DecodedCell>,
) -> Rooms {
    let mut colors: HashMap<u32, Rgb> = HashMap::new();
    let mut rooms = Rooms::default();
    for d in cells {
        let cell = u16::try_from(d.id.0 & 0xFFFF).unwrap_or(0);
        let c = dungeon_cell(d);
        for p in c.drawn.iter().filter(|p| !p.portal) {
            let pts: Vec<Vec3> = p
                .vertices
                .iter()
                .map(|v| localtoglobal(&c.frame, *v))
                .collect();
            let Some(n) = normal(&pts).filter(|n| n.z >= super::dungeon::FLOOR_UP) else {
                continue;
            };
            let color = p.surface.map_or(UNREAD, |s| {
                *colors
                    .entry(s)
                    .or_insert_with(|| surface_color(store, DataId(s)).unwrap_or(UNREAD))
            });
            rooms.ground.push(Ground {
                pts,
                slope: (-n.x / n.z, -n.y / n.z),
                cell,
                color: as_ground(color),
                ramp: n.z < super::dungeon::FLAT_UP,
            });
        }
    }
    rooms
}

impl Rooms {
    /// The cells with ground drawn in them.
    pub(super) fn cells(&self) -> BTreeSet<u16> {
        self.ground.iter().map(|g| g.cell).collect()
    }

    /// Adds the bridge `deck` to the ground, as of the room `cell`.
    pub(super) fn bridge(&mut self, deck: &Deck, cell: u16) {
        self.ground.extend(deck.tops().filter_map(|(t, ramp)| {
            let n = normal(t)?;
            Some(Ground {
                pts: t.to_vec(),
                slope: (-n.x / n.z, -n.y / n.z),
                cell,
                color: deck.color,
                ramp,
            })
        }));
    }

    /// Adds what stands in the cells `cells`, whose floors' lowest heights are `low`, but the
    /// bridges `decks`.
    pub(super) fn furnish<'a>(
        &mut self,
        store: &RetailDatStore,
        cells: impl Iterator<Item = &'a DecodedCell>,
        low: &BTreeMap<u16, f32>,
        decks: &[Deck],
    ) {
        let mut models: HashMap<u32, Vec<Part>> = HashMap::new();
        for d in cells {
            let cell = u16::try_from(d.id.0 & 0xFFFF).unwrap_or(0);
            let Some(floor) = low.get(&cell).copied() else {
                continue;
            };
            for (i, s) in pyreal_world_data::env_cells::cell_statics(d)
                .into_iter()
                .enumerate()
            {
                if decks.iter().any(|d| d.of == (cell, i)) {
                    continue;
                }
                let parts = models
                    .entry(s.id.0)
                    .or_insert_with(|| parts_of(store, s.id));
                for part in parts.iter() {
                    let at: Vec<Vec3> = part
                        .points
                        .iter()
                        .map(|v| localtoglobal(&s.frame, *v))
                        .collect();
                    let bottom = at.iter().map(|v| v.z).fold(f32::MAX, f32::min);
                    let top = at.iter().map(|v| v.z).fold(f32::MIN, f32::max);
                    // Not what hangs overhead, nor a mat lying on the floor.
                    if bottom > floor + 2.2 || top < floor + 0.25 {
                        continue;
                    }
                    let outline = hull(at.iter().map(|v| (v.x, v.y)).collect());
                    // Something large that is walked through is an arch, a crown or a haze.
                    let solid = part.solid || area(&outline) <= WALKED_THROUGH;
                    if solid && (0.08..=60.0).contains(&area(&outline)) {
                        self.things.push(Thing { outline, top, cell });
                    }
                }
            }
        }
        self.things.sort_by(|a, b| a.top.total_cmp(&b.top));
    }
}

/// A part of a model where the model rests: its corners, what is collided with, whether anything
/// of it is, and its first surface.
struct Part {
    points: Vec<Vec3>,
    walls: Vec<Vec<Vec3>>,
    solid: bool,
    surface: Option<DataId>,
}

/// The parts of a model.
fn parts_of(store: &RetailDatStore, id: DataId) -> Vec<Part> {
    let part = |id: DataId, place: &dyn Fn(Vec3) -> Vec3| -> Option<Part> {
        let bytes = store.read_typed(DbType::GfxObj, id).ok()?;
        let g = pyreal_assets::GfxObj::decode_payload_in(store.era_of(id), id, &bytes).ok()?;
        let corners: BTreeMap<u16, Vec3> = g
            .vertex_array
            .vertices
            .iter()
            .map(|v| (v.id.cast_unsigned(), place(v.position)))
            .collect();
        Some(Part {
            points: corners.values().copied().collect(),
            walls: g
                .physics_polygons
                .iter()
                .map(|p| {
                    p.vertex_ids
                        .iter()
                        .filter_map(|v| corners.get(v).copied())
                        .collect()
                })
                .collect(),
            solid: !g.physics_polygons.is_empty(),
            surface: g.surfaces.first().copied(),
        })
    };
    if id.0 >> 24 == 0x01 {
        return part(id, &|v| v).into_iter().collect();
    }
    let Some(s) = store
        .read_typed(DbType::Setup, id)
        .ok()
        .and_then(|b| pyreal_assets::Setup::decode_payload_in(store.era_of(id), id, &b).ok())
    else {
        return Vec::new();
    };
    let rest = s
        .placement_frames
        .get(&0x65)
        .or_else(|| s.placement_frames.get(&0));
    let bodied = !s.cylspheres.is_empty() || !s.spheres.is_empty();
    s.parts
        .iter()
        .enumerate()
        .filter_map(|(i, of)| {
            let scale = s.default_scale.as_ref().and_then(|d| d.get(i)).copied();
            let frame = rest.and_then(|r| r.frames.get(i));
            part(*of, &|v| {
                let v = scale.map_or(v, |s| Vec3::new(v.x * s.x, v.y * s.y, v.z * s.z));
                frame.map_or(v, |f| localtoglobal(f, v))
            })
            .map(|p| Part {
                solid: p.solid || bodied,
                ..p
            })
        })
        .collect()
}

/// The middling color of a surface's picture.
fn surface_color(store: &RetailDatStore, id: DataId) -> Option<Rgb> {
    let bytes = store.read_typed(DbType::Surface, id).ok()?;
    let s = pyreal_assets::Surface::decode_payload_in(store.era_of(id), id, &bytes).ok()?;
    if let Some(v) = s.color_value {
        let [_, r, g, b] = v.to_be_bytes();
        return Some([f32::from(r), f32::from(g), f32::from(b)]);
    }
    let picture = pyreal_scene::textures::TextureStore::new(store)
        .bgra8(s.orig_texture_id?)
        .ok()?;
    let mut sum = [0.0f64; 3];
    let mut n = 0.0f64;
    for px in picture.pixels.iter().step_by(7) {
        for (s, c) in sum.iter_mut().zip([px[2], px[1], px[0]]) {
            *s += f64::from(c) * f64::from(c);
        }
        n += 1.0;
    }
    #[allow(clippy::cast_possible_truncation)] // LINT-OK: a color.
    (n > 0.0).then(|| sum.map(|s| (s / n).sqrt() as f32))
}

/// A floor's own color as light as the world map's ground.
fn as_ground(c: Rgb) -> Rgb {
    let light = (0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]).max(1.0);
    let k = (104.0 + 0.42 * light) / light;
    c.map(|v| (v * k).clamp(0.0, 255.0))
}

/// The outline round points, by their outermost.
fn hull(mut p: Vec<At>) -> Vec<At> {
    p.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    p.dedup();
    let half = |p: &mut dyn Iterator<Item = At>| {
        let mut o: Vec<At> = Vec::new();
        for q in p {
            while let [.., a, b] = o[..] {
                if (b.0 - a.0) * (q.1 - a.1) - (b.1 - a.1) * (q.0 - a.0) > 0.0 {
                    break;
                }
                o.pop();
            }
            o.push(q);
        }
        o.pop();
        o
    };
    let mut out = half(&mut p.iter().copied());
    out.extend(half(&mut p.iter().rev().copied()));
    out
}

fn area(p: &[At]) -> f32 {
    let twice: f32 = p
        .iter()
        .zip(p.iter().cycle().skip(1))
        .map(|(a, b)| a.0 * b.1 - b.0 * a.1)
        .sum();
    twice.abs() / 2.0
}

/// Which level each of `levels` levels is part of once those that hardly lie over each other are
/// one, counted from the highest.
#[must_use]
pub fn joined(levels: usize, tiles: impl Iterator<Item = (usize, At, At, At)>) -> Vec<usize> {
    const SIDE: f32 = 2.0;
    let mut cover: Vec<BTreeSet<(i32, i32)>> = vec![BTreeSet::new(); levels];
    let tile = |v: f32| pyreal_primitives::num::to_i32((v / SIDE).floor());
    for (level, a, b, c) in tiles {
        let Some(cover) = cover.get_mut(level) else {
            continue;
        };
        let (w, e) = (a.0.min(b.0).min(c.0), a.0.max(b.0).max(c.0));
        let (s, n) = (a.1.min(b.1).min(c.1), a.1.max(b.1).max(c.1));
        for y in tile(s)..=tile(n) {
            for x in tile(w)..=tile(e) {
                #[allow(clippy::cast_precision_loss)] // LINT-OK: a landblock's metres.
                let at = ((x as f32 + 0.5) * SIDE, (y as f32 + 0.5) * SIDE);
                let side = |p: At, q: At| (q.0 - p.0) * (at.1 - p.1) - (q.1 - p.1) * (at.0 - p.0);
                let (d, e, f) = (side(a, b), side(b, c), side(c, a));
                if (d >= 0.0 && e >= 0.0 && f >= 0.0) || (d <= 0.0 && e <= 0.0 && f <= 0.0) {
                    cover.insert((x, y));
                }
            }
        }
    }
    let mut out = vec![0; levels];
    let mut sheet = 0;
    let mut on: BTreeSet<(i32, i32)> = BTreeSet::new();
    for level in (0..levels).rev() {
        let over = cover[level].intersection(&on).count();
        #[allow(clippy::cast_precision_loss)] // LINT-OK: thousands of tiles.
        let clear = over as f32 <= OVERLAP * cover[level].len().max(1) as f32;
        if !on.is_empty() && !clear {
            sheet += 1;
            on.clear();
        }
        on.extend(&cover[level]);
        out[level] = sheet;
    }
    out
}

/// One drawing: the picture with every room lit, and what each pixel is of.
pub struct Painted {
    size: (usize, usize),
    rgb: Vec<[u8; 3]>,
    alpha: Vec<u8>,
    /// The room each pixel is in, or none.
    cell: Vec<u16>,
    /// The run of stairs each pixel is on, counted from 1, and how low and high each run goes.
    run: Vec<u16>,
    runs: Vec<(f32, f32)>,
}

impl std::fmt::Debug for Painted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Painted").field("size", &self.size).finish()
    }
}

/// A color's part as a byte.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // LINT-OK: held to a byte.
fn byte(v: f32) -> u8 {
    v.clamp(0.0, 255.0) as u8
}

/// A number of pixels, cut short.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // LINT-OK: pixels, held past 0.
fn whole(v: f32) -> usize {
    v.max(0.0) as usize
}

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * t)
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The picture being worked on: its size, its pixels a metre, and its north-west corner.
#[derive(Clone, Copy)]
struct Page {
    w: usize,
    h: usize,
    ppm: f32,
    corner: At,
}

impl Page {
    /// Each pixel inside the polygon `p` (landblock metres).
    fn fill(self, p: &[At], mut each: impl FnMut(usize, usize, usize)) {
        let q: Vec<At> = p
            .iter()
            .map(|v| {
                (
                    (v.0 - self.corner.0) * self.ppm,
                    (self.corner.1 - v.1) * self.ppm,
                )
            })
            .collect();
        let top = q.iter().map(|v| v.1).fold(f32::MAX, f32::min);
        let end = q.iter().map(|v| v.1).fold(f32::MIN, f32::max);
        let mut cuts: Vec<f32> = Vec::with_capacity(8);
        for y in whole((top - 0.5).ceil())..whole(end + 0.5).min(self.h) {
            #[allow(clippy::cast_precision_loss)] // LINT-OK: pixels.
            let yc = y as f32 + 0.5;
            cuts.clear();
            for (a, b) in q.iter().zip(q.iter().cycle().skip(1)) {
                if (a.1 <= yc) != (b.1 <= yc) {
                    cuts.push(a.0 + (yc - a.1) / (b.1 - a.1) * (b.0 - a.0));
                }
            }
            cuts.sort_by(f32::total_cmp);
            for pair in cuts.as_chunks::<2>().0 {
                let from = whole((pair[0] - 0.5).ceil());
                let to = whole((pair[1] + 0.5).floor()).min(self.w);
                for x in from..to {
                    each(y * self.w + x, x, y);
                }
            }
        }
    }

    /// The pixels beside the pixel `i`.
    fn beside(self, i: usize) -> [Option<usize>; 4] {
        let (w, h) = (self.w, self.h);
        [
            (!i.is_multiple_of(w)).then(|| i.wrapping_sub(1)),
            (i % w + 1 < w).then_some(i + 1),
            (i >= w).then(|| i.wrapping_sub(w)),
            (i + w < w * h).then_some(i + w),
        ]
    }

    /// The landblock metres of a pixel's middle.
    #[allow(clippy::cast_precision_loss)] // LINT-OK: pixels.
    fn at(self, x: usize, y: usize) -> At {
        (
            self.corner.0 + (x as f32 + 0.5) / self.ppm,
            self.corner.1 - (y as f32 + 0.5) / self.ppm,
        )
    }

    /// `of` averaged over `r` pixels each way.
    fn blurred(self, of: &[u8], r: usize) -> Vec<u8> {
        let (w, h) = (self.w, self.h);
        let n = u32::try_from(2 * r + 1).unwrap_or(1);
        let mut across = vec![0u8; w * h];
        for (row, out) in of.chunks(w).zip(across.chunks_mut(w)) {
            let mut sum: u32 = row[..=r.min(w - 1)].iter().map(|v| u32::from(*v)).sum();
            sum += u32::from(row[0]) * u32::try_from(r).unwrap_or(0);
            for x in 0..w {
                out[x] = u8::try_from(sum / n).unwrap_or(u8::MAX);
                sum += u32::from(row[(x + r + 1).min(w - 1)]);
                sum -= u32::from(row[x.saturating_sub(r)]);
            }
        }
        let mut out = vec![0u8; w * h];
        let mut sum: Vec<u32> = (0..w)
            .map(|x| {
                (0..=2 * r)
                    .map(|y| u32::from(across[y.saturating_sub(r).min(h - 1) * w + x]))
                    .sum()
            })
            .collect();
        for y in 0..h {
            let (add, less) = ((y + r + 1).min(h - 1) * w, y.saturating_sub(r) * w);
            for x in 0..w {
                out[y * w + x] = u8::try_from(sum[x] / n).unwrap_or(u8::MAX);
                sum[x] += u32::from(across[add + x]);
                sum[x] -= u32::from(across[less + x]);
            }
        }
        out
    }

    /// How far each pixel is from the nearest one that is `want`, in metres, up to about `most`.
    #[allow(clippy::cast_precision_loss)] // LINT-OK: pixels.
    fn distance(self, mask: &[bool], want: bool, most: f32) -> Vec<f32> {
        let (w, h) = (self.w, self.h);
        let far = most * self.ppm + 2.0;
        // Down each column first, then the nearest of the columns within reach along each row.
        let mut down = vec![far; w * h];
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                down[i] = if mask[i] == want {
                    0.0
                } else if y > 0 {
                    (down[i - w] + 1.0).min(far)
                } else {
                    far
                };
            }
        }
        for y in (0..h.saturating_sub(1)).rev() {
            for x in 0..w {
                let i = y * w + x;
                down[i] = down[i].min(down[i + w] + 1.0);
            }
        }
        let mut out = vec![0.0f32; w * h];
        in_bands(w, h, &mut out, |rows, band| {
            let mut hull: Vec<usize> = Vec::with_capacity(w);
            let mut from: Vec<f32> = Vec::with_capacity(w);
            for (row, y) in band.chunks_mut(w).zip(rows) {
                let g: Vec<f32> = down[y * w..(y + 1) * w].iter().map(|d| d * d).collect();
                hull.clear();
                from.clear();
                for q in 0..w {
                    let mut s = f32::MIN;
                    while let Some(&k) = hull.last() {
                        let (a, b) = (k as f32, q as f32);
                        s = ((g[q] + b * b) - (g[k] + a * a)) / (2.0 * (b - a));
                        if s > from[from.len() - 1] {
                            break;
                        }
                        hull.pop();
                        from.pop();
                        s = f32::MIN;
                    }
                    hull.push(q);
                    from.push(s);
                }
                let mut k = 0;
                for (x, out) in row.iter_mut().enumerate() {
                    while k + 1 < hull.len() && from[k + 1] < x as f32 {
                        k += 1;
                    }
                    let d = x as f32 - hull[k] as f32;
                    *out = (d * d + g[hull[k]]).sqrt() / self.ppm;
                }
            }
        });
        out
    }
}

/// `out`'s rows of `w` worked on in bands, a thread each.
fn in_bands<T: Send>(
    w: usize,
    h: usize,
    out: &mut [T],
    work: impl Fn(std::ops::Range<usize>, &mut [T]) + Sync,
) {
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get().clamp(1, 6));
    let rows = h.div_ceil(threads).max(1);
    std::thread::scope(|s| {
        for (i, band) in out.chunks_mut(rows * w).enumerate() {
            let work = &work;
            s.spawn(move || work(i * rows..i * rows + band.len() / w, band));
        }
    });
}

/// Smooth unevenness from −1 to 1, the same for the same place always.
struct Uneven(Vec<f32>);

impl Uneven {
    const SIDE: usize = 256;

    fn new() -> Self {
        let mut state = 0x9E37_79B9_7F4A_7C15u64;
        Self(
            (0..Self::SIDE * Self::SIDE)
                .map(|_| {
                    state ^= state << 13;
                    state ^= state >> 7;
                    state ^= state << 17;
                    f32::from(u16::try_from(state >> 48).unwrap_or(0)) / 32767.5 - 1.0
                })
                .collect(),
        )
    }

    fn one(&self, u: f32, v: f32) -> f32 {
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a few hundred.
        let part = |v: f32| {
            let v = v.rem_euclid(Self::SIDE as f32);
            let n = whole(v);
            let t = v - n as f32;
            (
                n % Self::SIDE,
                (n + 1) % Self::SIDE,
                t * t * (3.0 - 2.0 * t),
            )
        };
        let ((x0, x1, fx), (y0, y1, fy)) = (part(u), part(v));
        let of = |x: usize, y: usize| self.0[y * Self::SIDE + x];
        let a = of(x0, y0) + (of(x1, y0) - of(x0, y0)) * fx;
        let b = of(x0, y1) + (of(x1, y1) - of(x0, y1)) * fx;
        a + (b - a) * fy
    }

    fn at(&self, (x, y): At) -> f32 {
        0.5 * self.one(x * 0.09, y * 0.09)
            + 0.3 * self.one(x * 0.31 + 7.0, y * 0.31)
            + 0.35 * self.one(x * 1.7, y * 1.7 + 3.0)
    }
}

/// What a pixel's floor is: its height, its color, its room and whether it slopes.
#[derive(Clone, Copy)]
struct Spot {
    z: f32,
    color: [u8; 3],
    ramp: bool,
    cell: u16,
}

const NOWHERE: Spot = Spot {
    z: f32::MIN,
    color: [0; 3],
    ramp: false,
    cell: 0,
};

/// The level `level` of `floors`: the whole of it, or what is explored with the rest lost in fog.
#[must_use]
#[allow(clippy::cast_precision_loss)] // LINT-OK: pixels.
pub fn paint(floors: &Floors, level: usize, seen: Option<&Seen>) -> Painted {
    let (ppm, (w, h)) = floors.scale();
    let out = Page {
        w,
        h,
        ppm,
        corner: floors.origin(),
    };
    paint_on(floors, level, seen, out, 1.0 / ppm, None)
}

/// A square of a level's picture painted closer than the whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Square {
    /// Pixels a metre.
    pub ppm: u16,
    pub col: usize,
    pub row: usize,
}

impl Square {
    /// A square's side in pixels.
    pub const SIDE: usize = 1024;

    /// A square's side in metres.
    #[must_use]
    #[allow(clippy::cast_precision_loss)] // LINT-OK: 1024.
    pub fn metres(self) -> f32 {
        Self::SIDE as f32 / f32::from(self.ppm)
    }

    /// Its north-west corner on `floors`, in landblock metres.
    #[must_use]
    #[allow(clippy::cast_precision_loss)] // LINT-OK: dozens.
    pub fn corner(self, floors: &Floors) -> At {
        let (x, y) = floors.origin();
        let side = self.metres();
        (x + self.col as f32 * side, y - self.row as f32 * side)
    }
}

/// How far round a square what is painted in it may come from, in metres: the rock past a wall, and
/// the fog in it.
pub(super) const ROUND: f32 = 12.0;

/// The square `at` of the picture `look` draws, as `whole`, the level painted whole, has its stairs;
/// none where nothing is in it.
#[must_use]
pub fn close(
    floors: &Floors,
    whole_level: &Painted,
    look: Look,
    seen: Option<&Seen>,
    at: Square,
) -> Option<Image> {
    let ppm = f32::from(at.ppm);
    let round = whole(ROUND * ppm);
    let side = Square::SIDE + 2 * round;
    let (x, y) = at.corner(floors);
    let page = Page {
        w: side,
        h: side,
        ppm,
        corner: (x - ROUND, y + ROUND),
    };
    let line = 1.0 / ppm.min(super::dungeon::MOST_PER_METRE);
    let painted = paint_on(
        floors,
        look.level,
        seen,
        page,
        line,
        Some((floors, whole_level)),
    );
    let wide = picture_on(floors, &painted, look, seen, page);
    let mut bgra = Vec::with_capacity(Square::SIDE * Square::SIDE * 4);
    for row in wide.bgra.chunks(side * 4).skip(round).take(Square::SIDE) {
        bgra.extend_from_slice(&row[round * 4..(round + Square::SIDE) * 4]);
    }
    let drawn = bgra.as_chunks::<4>().0.iter().any(|px| px[3] > 0);
    let side = u32::try_from(Square::SIDE).unwrap_or(0);
    drawn.then_some(Image {
        width: side,
        height: side,
        bgra,
    })
}

/// The box round each room's ground in landblock metres: west, south, east and north.
pub(super) fn boxes(floors: &Floors) -> Vec<(u16, [f32; 4])> {
    let mut all: BTreeMap<u16, [f32; 4]> = BTreeMap::new();
    let mut take = |cell: u16, (x, y): At| {
        let b = all.entry(cell).or_insert([x, y, x, y]);
        *b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
    };
    for (pts, _, cell, _) in floors.walked_on() {
        pts.into_iter().for_each(|p| take(cell, p));
    }
    for g in &floors.rooms.ground {
        g.pts.iter().for_each(|p| take(g.cell, (p.x, p.y)));
    }
    all.into_iter().collect()
}

/// [`paint`] on the page `out`, its lines as wide as a pixel of `line` metres, with the stairs of
/// the whole level as `of` has them where `out` is a part of it.
#[allow(clippy::cast_precision_loss)] // LINT-OK: pixels.
fn paint_on(
    floors: &Floors,
    level: usize,
    seen: Option<&Seen>,
    out: Page,
    line: f32,
    of: Option<(&Floors, &Painted)>,
) -> Painted {
    let (ppm, fw, fh) = (out.ppm, out.w, out.h);
    // Closer than the whole is, a pixel is fine enough as it is.
    let smoothed = fw * fh * 4 <= MOST_SMOOTHED && ppm <= super::dungeon::MOST_PER_METRE;
    let ss = if smoothed { 2 } else { 1 };
    let page = Page {
        w: fw * ss,
        h: fh * ss,
        ppm: ppm * ss as f32,
        corner: out.corner,
    };
    let (w, h) = (page.w, page.h);
    let known = |cell: u16| seen.is_none_or(|s| s.rooms.contains(&cell));
    let own = |cell: u16| floors.floor_level(cell) == Some(level) && known(cell);
    let beyond = floors.beyond(level, known);
    let past = |cell: u16| {
        floors.floor_level(cell) == Some(level) && seen.is_some_and(|s| s.past.contains(&cell))
    };
    let mut spots = vec![NOWHERE; w * h];
    // The ground collided with first, for a floor the rooms don't draw, then the drawn ground:
    // the level's own, and round it the first of the rooms it leads to.
    for mine in [true, false] {
        let here =
            |cell: u16| own(cell) == mine && (mine || past(cell) || beyond.contains_key(&cell));
        let free: Vec<bool> = spots.iter().map(|s| s.cell == 0).collect();
        for (pts, z, cell, ramp) in floors.walked_on().filter(|t| mine && here(t.2)) {
            let color = as_ground(UNREAD).map(byte);
            page.fill(&pts, |i, _, _| {
                if free[i] {
                    spots[i] = Spot {
                        z,
                        color,
                        ramp,
                        cell,
                    };
                }
            });
        }
        let mut drawn = vec![false; w * h];
        for g in floors.rooms.ground.iter().filter(|g| here(g.cell)) {
            let flat: Vec<At> = g.pts.iter().map(|p| (p.x, p.y)).collect();
            let (o, color) = (g.pts[0], g.color.map(byte));
            page.fill(&flat, |i, x, y| {
                let at = page.at(x, y);
                let z = o.z + (at.0 - o.x) * g.slope.0 + (at.1 - o.y) * g.slope.1;
                if free[i] && (!drawn[i] || z > spots[i].z) {
                    drawn[i] = true;
                    spots[i] = Spot {
                        z,
                        color,
                        ramp: g.ramp,
                        cell: g.cell,
                    };
                }
            });
        }
    }
    // The outline rounded a little, the floor carried out to it.
    let raw: Vec<u8> = spots
        .iter()
        .map(|s| if s.cell == 0 { 0 } else { 255 })
        .collect();
    let soft = page.blurred(&page.blurred(&raw, whole(0.16 * page.ppm).max(1)), 1);
    let mask: Vec<bool> = soft.iter().map(|v| *v > 127).collect();
    for _ in 0..whole((0.4 * page.ppm).ceil()) {
        for i in w..(w * (h - 1)) {
            if mask[i] && spots[i].cell == 0 {
                if let Some(j) = [i - 1, i + 1, i - w, i + w]
                    .into_iter()
                    .find(|j| spots[*j].cell != 0)
                {
                    spots[i] = spots[j];
                }
            }
        }
    }
    let inside = page.distance(&mask, false, 1.6);
    let outside = page.distance(&mask, true, ROCK_ENDS);
    let full: Vec<u8> = mask.iter().map(|m| if *m { 255 } else { 0 }).collect();
    let shade = page.blurred(&full, whole(0.35 * page.ppm).max(1));
    let (low, high) = floors
        .walked_on()
        .filter(|t| floors.floor_level(t.2) == Some(level))
        .fold((f32::MAX, f32::MIN), |(l, h), t| (l.min(t.1), h.max(t.1)));
    let (middle, range) = ((low + high) / 2.0, (high - low).max(12.0));
    let (climbs, run, runs) = climbs(page, &spots, of);
    // How many pixels away a step or a ledge is told by.
    let reach = whole((0.5 * line * page.ppm).round()).max(1);
    let uneven = Uneven::new();
    let off = whole(0.75 * page.ppm);
    let mut px: Vec<Rgb> = vec![[0.0; 3]; w * h];
    in_bands(w, h, &mut px, |rows, band| {
        for (row, y) in band.chunks_mut(w).zip(rows) {
            for (x, out) in row.iter_mut().enumerate() {
                let i = y * w + x;
                let at = page.at(x, y);
                let n = uneven.at(at);
                let mut c = if mask[i] {
                    let s = spots[i];
                    // Lighter the higher it is, and each stair from dark at its foot.
                    let up = ((s.z - middle) / range).clamp(-0.5, 0.5);
                    let toward = if x >= off && y >= off {
                        f32::from(shade[(y - off) * w + x - off]) / 255.0
                    } else {
                        0.0
                    };
                    let mut lit = (1.0 + 0.075 * n)
                        * (0.98 + 0.26 * up)
                        * climbs[i]
                        * (0.66 + 0.34 * toward)
                        * (0.9 + 0.1 * smoothstep(0.0, 1.6, inside[i]));
                    let next = |j: usize| {
                        spots
                            .get(j)
                            .filter(|t| t.cell != 0)
                            .map_or(0.0, |t| t.z - s.z)
                    };
                    let (dx, dy) = (next(i + reach), next(i + w * reach));
                    let per = page.ppm / reach as f32;
                    let (gx, gy) = (dx * per, dy * per);
                    let steep = hypotf(gx, gy);
                    let mut tread = false;
                    if s.ramp && steep < 4.0 {
                        lit *= 1.0 + (0.16 * (gx + gy)).clamp(-0.2, 0.2);
                        let part = (s.z / TREAD).rem_euclid(1.0);
                        tread = part < (0.66 * steep * line / TREAD).min(0.4);
                    }
                    let mut c = s.color.map(|v| f32::from(v) * lit);
                    if tread {
                        c = mix(c, EDGE, 0.55);
                    }
                    if s.ramp && dx.abs().max(dy.abs()) > STEP {
                        c = mix(c, EDGE, 0.5);
                    }
                    if dx.abs() > 0.9 || dy.abs() > 0.9 {
                        c = mix(c, EDGE, 0.7);
                    }
                    c
                } else {
                    let d = outside[i];
                    let mut c = mix(ROCK, DEEP, smoothstep(0.0, ROCK_ENDS, d));
                    for (far, strength) in RINGS {
                        let ring = 1.0
                            - (d - far - 0.25 * n).abs()
                                / (0.16 + 0.4 * (0.5 * line).max(1.0 / page.ppm));
                        c = mix(c, RING, strength * ring.max(0.0));
                    }
                    let even = smoothstep(ROCK_ENDS, 0.0, d);
                    c.map(|v| v * (1.0 + 0.09 * n * even))
                };
                let edge = if mask[i] { inside[i] } else { outside[i] };
                let wide = 0.62 * line;
                c = mix(c, EDGE, 1.0 - smoothstep(wide, wide + 0.9 / page.ppm, edge));
                if mask[i] {
                    let off = |v: f32| (v - (v / GRID_METRES).round() * GRID_METRES).abs();
                    if off(at.0).min(off(at.1)) < 0.5 * line {
                        c = mix(c, GRID, 0.1);
                    }
                }
                *out = c;
            }
        }
    });
    for t in floors.rooms.things.iter().filter(|t| own(t.cell)) {
        thing(page, t, &mask, &mut px);
    }
    // Back to the picture's own size.
    let share = 1.0 / (ss * ss) as f32;
    let page_out = out;
    let mut out = Painted {
        size: (fw, fh),
        rgb: Vec::with_capacity(fw * fh),
        alpha: Vec::with_capacity(fw * fh),
        cell: Vec::with_capacity(fw * fh),
        run: Vec::with_capacity(fw * fh),
        runs,
    };
    for y in 0..fh {
        for x in 0..fw {
            let mut c = [0.0f32; 3];
            for j in 0..ss {
                for i in 0..ss {
                    let p = px[(y * ss + j) * w + x * ss + i];
                    for k in 0..3 {
                        c[k] += p[k] * share;
                    }
                }
            }
            let i = y * ss * w + x * ss;
            out.rgb.push(c.map(byte));
            out.cell.push(if mask[i] { spots[i].cell } else { 0 });
            out.run.push(run[i]);
            let clear = smoothstep(ROCK_ENDS, ROCK_ENDS - 3.0, outside[i]);
            out.alpha.push(byte(255.0 * clear));
        }
    }
    out.fade(page_out, &uneven, own, |cell| match beyond.get(&cell) {
        Some(true) => ABOVE,
        Some(false) => BELOW,
        None => MIST,
    });
    out
}

/// How light each pixel of a stair is, from its foot up to its top, 1 off the stairs; the run of
/// stairs each is on, counted from 1, and how low and high each run goes: as `of` has it where it
/// goes on past the page.
fn climbs(
    page: Page,
    spots: &[Spot],
    of: Option<(&Floors, &Painted)>,
) -> (Vec<f32>, Vec<u16>, Vec<(f32, f32)>) {
    let n = spots.len();
    let mut on = vec![0u16; n];
    let mut runs = Vec::new();
    let mut light = vec![1.0f32; n];
    let mut done = vec![false; n];
    let mut run = Vec::new();
    for first in 0..n {
        if done[first] || !spots[first].ramp {
            continue;
        }
        done[first] = true;
        run.clear();
        run.push(first);
        let (mut low, mut high) = (f32::MAX, f32::MIN);
        let mut next = 0;
        while let Some(i) = run.get(next).copied() {
            next += 1;
            low = low.min(spots[i].z);
            high = high.max(spots[i].z);
            for j in page.beside(i).into_iter().flatten() {
                if !done[j] && spots[j].ramp && (spots[j].z - spots[i].z).abs() < 0.5 {
                    done[j] = true;
                    run.push(j);
                }
            }
        }
        if let Some((a, b)) = of.and_then(|(floors, whole)| whole.run_under(floors, page, &run)) {
            (low, high) = (low.min(a), high.max(b));
        }
        runs.push((low, high));
        let number = u16::try_from(runs.len()).unwrap_or(0);
        // A slope in a cave floor is no stair: the less it climbs the less it is shaded.
        let strength = smoothstep(0.5, 2.5, high - low);
        for i in &run {
            let up = (spots[*i].z - low) / (high - low).max(0.01);
            light[*i] = 1.0 + strength * (0.62 * up - 0.38);
            on[*i] = number;
        }
    }
    (light, on, runs)
}

impl Painted {
    /// How low and high the run of stairs goes that most of `pixels` of `page`, a part of it painted
    /// closer, are on.
    fn run_under(&self, floors: &Floors, page: Page, pixels: &[usize]) -> Option<(f32, f32)> {
        let (ppm, _) = floors.scale();
        let origin = floors.origin();
        let mut count: BTreeMap<u16, usize> = BTreeMap::new();
        for i in pixels {
            let (x, y) = page.at(i % page.w, i / page.w);
            let (x, y) = (whole((x - origin.0) * ppm), whole((origin.1 - y) * ppm));
            let number = self.run.get(y * self.size.0 + x).filter(|n| **n > 0);
            if let Some(number) = number.filter(|_| x < self.size.0) {
                *count.entry(*number).or_default() += 1;
            }
        }
        let (number, _) = count.into_iter().max_by_key(|(_, n)| *n)?;
        self.runs.get(usize::from(number) - 1).copied()
    }

    /// Fades the rooms that are not the level's `own` a little way past their doorways into the
    /// color `toward` gives them, fog or the light above or the dark below, and the rock beside
    /// them away.
    fn fade(
        &mut self,
        page: Page,
        uneven: &Uneven,
        own: impl Fn(u16) -> bool,
        toward: impl Fn(u16) -> Rgb,
    ) {
        let (w, h) = (page.w, page.h);
        // Metres into the fog along the floor, then from the floor out into the rock.
        let mut deep = vec![f32::MAX; w * h];
        let mut queue: VecDeque<usize> = VecDeque::new();
        for (i, cell) in self.cell.iter().enumerate() {
            if *cell != 0 && own(*cell) {
                deep[i] = 0.0;
                queue.push_back(i);
            }
        }
        let step = 1.0 / page.ppm;
        while let Some(i) = queue.pop_front() {
            for j in page.beside(i).into_iter().flatten() {
                if self.cell[j] != 0 && deep[j] == f32::MAX && deep[i] < FOG {
                    deep[j] = deep[i] + step;
                    queue.push_back(j);
                }
            }
        }
        queue.extend((0..w * h).filter(|i| deep[*i] != f32::MAX));
        while let Some(i) = queue.pop_front() {
            for j in page.beside(i).into_iter().flatten() {
                if self.cell[j] == 0 && deep[j] == f32::MAX {
                    deep[j] = deep[i];
                    queue.push_back(j);
                }
            }
        }
        let gone: Vec<f32> = deep
            .iter()
            .enumerate()
            .map(|(i, d)| {
                if *d == 0.0 {
                    return 0.0;
                }
                let foggy = self.cell[i] == 0 || toward(self.cell[i]) == MIST;
                let n = if foggy {
                    0.35 * uneven.at(page.at(i % w, i / w))
                } else {
                    0.0
                };
                smoothstep(0.0, FOG, d.min(FOG) * (1.0 + n))
            })
            .collect();
        // The rock's nearest floor changes all at once between a room and the fog beside it.
        let soft: Vec<u8> = gone.iter().map(|g| byte(255.0 * g)).collect();
        let soft = page.blurred(&page.blurred(&soft, whole(page.ppm)), whole(page.ppm));
        for (i, gone) in gone.into_iter().enumerate() {
            let floor = self.cell[i] != 0;
            let gone = if floor {
                gone
            } else {
                f32::from(soft[i]) / 255.0
            };
            if gone == 0.0 {
                continue;
            }
            if floor {
                self.rgb[i] = mix(
                    self.rgb[i].map(f32::from),
                    toward(self.cell[i]),
                    0.85 * gone,
                )
                .map(byte);
            }
            // The rock goes before the floor, so no wall is seen that has not been reached.
            let from = if floor { 0.4 } else { 0.1 };
            self.alpha[i] = byte(f32::from(self.alpha[i]) * smoothstep(1.0, from, gone));
            if gone >= 0.98 {
                self.cell[i] = 0;
            }
        }
    }
}

/// What stands in a room: a shadow, its edge, and its two sides toward the light and away.
fn thing(page: Page, t: &Thing, mask: &[bool], px: &mut [Rgb]) {
    #[allow(clippy::cast_precision_loss)] // LINT-OK: a few corners.
    let n = t.outline.len() as f32;
    let mid = t
        .outline
        .iter()
        .fold((0.0, 0.0), |m, p| (m.0 + p.0 / n, m.1 + p.1 / n));
    let mut lay = |p: &[At], strength: f32, color: &dyn Fn(At) -> Rgb| {
        page.fill(p, |i, x, y| {
            if mask[i] {
                px[i] = mix(px[i], color(page.at(x, y)), strength);
            }
        });
    };
    let moved: Vec<At> = t.outline.iter().map(|p| (p.0 + 0.22, p.1 - 0.22)).collect();
    lay(&moved, 0.45, &|_| EDGE);
    let wider: Vec<At> = t
        .outline
        .iter()
        .map(|p| {
            let (dx, dy) = (p.0 - mid.0, p.1 - mid.1);
            let l = hypotf(dx, dy).max(0.01);
            (p.0 + 0.1 * dx / l, p.1 + 0.1 * dy / l)
        })
        .collect();
    lay(&wider, 0.95, &|_| THING_EDGE);
    lay(&t.outline, 1.0, &|p| {
        THING[usize::from((p.0 - mid.0) >= (p.1 - mid.1))]
    });
}

/// `painted` with the other levels `look` shows faint in the rock, what `seen` holds of them.
#[must_use]
pub fn picture(floors: &Floors, painted: &Painted, look: Look, seen: Option<&Seen>) -> Image {
    let (ppm, (w, h)) = floors.scale();
    let page = Page {
        w,
        h,
        ppm,
        corner: floors.origin(),
    };
    picture_on(floors, painted, look, seen, page)
}

fn picture_on(
    floors: &Floors,
    painted: &Painted,
    look: Look,
    seen: Option<&Seen>,
    page: Page,
) -> Image {
    let (w, h) = painted.size;
    let mut bgra = Vec::with_capacity(w * h * 4);
    for (c, a) in painted.rgb.iter().zip(&painted.alpha) {
        bgra.extend([c[2], c[1], c[0], *a]);
    }
    // The other levels, nearer ones over farther.
    let mut behind = vec![0u8; w * h];
    for (pts, _, cell, _) in floors.walked_on() {
        let g = floors.level_of(cell, 0.0).abs_diff(look.level);
        let hidden = seen.is_some_and(|s| !s.rooms.contains(&cell));
        if g == 0 || hidden || (g > 1 && !look.all_levels) {
            continue;
        }
        let strength = if g == 1 { NEAR_LEVEL } else { FAR_LEVEL };
        let strength = byte(strength * 400.0);
        page.fill(&pts, |i, _, _| behind[i] = behind[i].max(strength));
    }
    for (i, strength) in behind.iter().enumerate() {
        if *strength == 0 || painted.cell[i] != 0 {
            continue;
        }
        // Laid over what is painted, whose color counts only as far as it shows.
        let t = f32::from(*strength) / 200.0;
        let px = &mut bgra[i * 4..i * 4 + 4];
        let under = f32::from(px[3]) / 255.0 * (1.0 - t);
        for (k, v) in [LEVEL[2], LEVEL[1], LEVEL[0]].into_iter().enumerate() {
            px[k] = byte((v * t + f32::from(px[k]) * under) / (t + under));
        }
        px[3] = byte(255.0 * (t + under));
    }
    Image {
        width: u32::try_from(w).unwrap_or(0),
        height: u32::try_from(h).unwrap_or(0),
        bgra,
    }
}

/// `of` at half its size, the last row and column of an odd one repeated.
#[must_use]
pub fn halved(of: &Image) -> Image {
    let (w, h) = (of.width as usize, of.height as usize);
    let (hw, hh) = (w.div_ceil(2), h.div_ceil(2));
    let mut bgra = Vec::with_capacity(hw * hh * 4);
    for (x, y) in (0..hh).flat_map(|y| (0..hw).map(move |x| (x * 2, y * 2))) {
        let (right, below) = ((x + 1).min(w - 1), (y + 1).min(h - 1));
        // Each color counts as far as it shows.
        let mut sum = [0u32; 4];
        for i in [y * w + x, y * w + right, below * w + x, below * w + right] {
            let px = &of.bgra[i * 4..i * 4 + 4];
            let a = u32::from(px[3]);
            for (s, v) in sum.iter_mut().zip(&px[..3]) {
                *s += u32::from(*v) * a;
            }
            sum[3] += a;
        }
        let a = sum[3];
        let share = |v: u32, of: u32| u8::try_from((v + of / 2) / of.max(1)).unwrap_or(255);
        bgra.extend([
            share(sum[0], a),
            share(sum[1], a),
            share(sum[2], a),
            share(a, 4),
        ]);
    }
    Image {
        width: u32::try_from(hw).unwrap_or(0),
        height: u32::try_from(hh).unwrap_or(0),
        bgra,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_level_behind_keeps_its_own_color_where_nothing_is_painted_over_it() {
        let floors = Floors::of_rooms(
            1,
            &[
                (0x100, (0.0, 0.0, 10.0, 10.0), 0.0),
                (0x101, (0.0, 0.0, 10.0, 10.0), 10.0),
            ],
        );
        let look = Look {
            level: 0,
            all_levels: false,
        };
        let mut painted = paint(&floors, 0, None);
        painted.cell.fill(0);
        painted.alpha.fill(0);
        let middle = |painted: &Painted| {
            let image = picture(&floors, painted, look, None);
            let i = (image.width * (image.height / 2) + image.width / 2) as usize * 4;
            <[u8; 4]>::try_from(&image.bgra[i..i + 4]).expect("a pixel")
        };
        painted.rgb.fill([255, 255, 255]);
        let light = middle(&painted);
        painted.rgb.fill([0, 0, 0]);
        assert_eq!(light, middle(&painted));
        assert!(light[3] > 0, "the level over it shows");
    }

    #[test]
    fn a_picture_halved_keeps_its_colors_at_a_clear_edge_and_its_last_odd_column() {
        let (red, clear, blue) = ([0, 0, 200, 255], [0u8; 4], [200, 0, 0, 255]);
        let rows = [[red, clear, blue], [red, clear, blue]];
        let of = Image {
            width: 3,
            height: 2,
            bgra: rows.as_flattened().as_flattened().to_vec(),
        };
        let half = halved(&of);
        assert_eq!((half.width, half.height), (2, 1));
        assert_eq!(half.bgra, [0, 0, 200, 128, 200, 0, 0, 255]);
    }

    /// A square painted closer, brought back to the whole picture's size, is that part of it: its
    /// fog, its lines and the level behind it too.
    #[test]
    fn a_square_painted_closer_is_the_same_part_of_the_picture() {
        let floors = Floors::of_rooms(
            1,
            &[
                (0x100, (0.0, 0.0, 60.0, 20.0), 0.0),
                (0x101, (60.0, 5.0, 130.0, 12.0), 0.0),
                (0x102, (20.0, -40.0, 30.0, 60.0), 10.0),
            ],
        );
        let look = Look {
            level: 0,
            all_levels: false,
        };
        let seen = Seen {
            rooms: BTreeSet::from([0x100, 0x102]),
            past: BTreeSet::from([0x101]),
        };
        for seen in [None, Some(&seen)] {
            let painted = paint(&floors, 0, seen);
            let whole = picture(&floors, &painted, look, seen);
            let at = Square {
                ppm: 12,
                col: 0,
                row: 0,
            };
            let close = halved(&close(&floors, &painted, look, seen, at).expect("something in it"));
            let (wide, side) = (whole.width as usize, close.width as usize);
            let (mut apart, mut worst, mut drawn) = (0.0f64, 0.0f64, 0u32);
            for (x, y) in (0..side).flat_map(|y| (0..side).map(move |x| (x, y))) {
                let of = |i: &Image, n: usize| {
                    let px = &i.bgra[n * 4..n * 4 + 4];
                    [0, 1, 2].map(|k| f64::from(px[k]) * f64::from(px[3]) / 255.0)
                };
                let (a, b) = (of(&whole, y * wide + x), of(&close, y * side + x));
                let d = (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0, f64::max);
                apart += d;
                worst = worst.max(d);
                drawn += u32::from(close.bgra[(y * side + x) * 4 + 3] > 0);
            }
            let apart = apart / f64::from(drawn);
            assert!(apart < 1.5, "{apart} apart, {worst} at most, {drawn} drawn");
        }
        let past = Square {
            ppm: 48,
            col: 6,
            row: 4,
        };
        let painted = paint(&floors, 0, None);
        assert!(close(&floors, &painted, look, None, past).is_none());
    }
}
