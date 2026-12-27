//! Ambiences: stretches of land an art pack gives a look of their own (`[[variant.ambience]]`),
//! held on their landblocks and faded in over the land around them as the eye walks in.
//!
//! The look is laid over what the region draws: the light and fog here ([`apply`]), the sky's
//! colour and swirl, the clouds' cover and colour and the picture's grade in the frame's words
//! ([`Now::frame_words`]), the stops the eye adapts to ([`Now::stops`]), the lamps' glow
//! ([`Now::lamp`], [`Now::flame_colour`]) and a mist on the ground in the air pass. The emitters
//! an ambience stands in for are not drawn ([`crate::particles::Particles::replaced`]). Its rooms'
//! light holds wherever the eye stands in it, sealed rooms too ([`Ambience::rooms`], [`room_words`]).
//!
//! An ambience holds on whole landblocks, round the places its landblocks put the setups it names
//! ([`places`]), or, with an outline, inside the one polygon through the outermost of them
//! ([`outline`]); past that it holds within its reach and fades out over its edge.

use glam::{Vec2, Vec3};
use pyreal_assets::art_pack::{AmbienceLook, ManifestAmbience, RoomLight, MID_GREY};
use pyreal_primitives::DataId;

use crate::sky::SkyLight;

/// A landblock's side, metres.
pub const BLOCK: f32 = 192.0;

/// Fire's own colour, linear, which a flame turns from toward an ambience's glow.
const FIRE: Vec3 = Vec3::new(1.0, 0.42, 0.1);

/// The pack's ambiences and the one the eye stands in.
#[derive(Debug, Clone, Default)]
pub struct Ambience {
    pub zones: Vec<ManifestAmbience>,
    /// Each zone's places it holds round, world metres east and north ([`places`]); empty for one
    /// that holds on its whole landblocks.
    pub places: Vec<Vec<Vec2>>,
    /// Each zone's outline round its places ([`outline`]); empty for one with none.
    pub outlines: Vec<Vec<Vec2>>,
    /// What each zone's own sky turns about ([`eye`]), world metres; none where nothing says.
    pub eyes: Vec<Option<Vec2>>,
    /// The ambience in force this frame, if any.
    pub now: Option<Now>,
}

/// An ambience in force: its look and how far it has faded in, 0 to 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Now {
    pub look: AmbienceLook,
    pub weight: f32,
    /// What its own sky turns about, world metres east and north ([`Ambience::eyes`]).
    pub centre: Vec2,
}

impl Ambience {
    /// Finds the ambience the eye stands in at `at`, world metres east and north, and how far
    /// in it is: of those it stands in, the one most faded in.
    pub fn weigh(&mut self, at: Vec2) -> Option<Now> {
        self.now = self
            .zones
            .iter()
            .enumerate()
            .map(|(k, z)| (k, z, self.zone_weight(k, at)))
            .filter(|(_, _, w)| *w > 0.0)
            .max_by(|a, b| a.2.total_cmp(&b.2))
            .map(|(k, z, weight)| Now {
                look: z.look,
                weight,
                centre: self.centre(k),
            });
        self.now
    }

    /// What zone `k`'s own sky turns about, world metres east and north: its eye, else the middle
    /// of its outline, of its places or of its landblocks.
    fn centre(&self, k: usize) -> Vec2 {
        let blocks: Vec<Vec2> = self.zones.get(k).map_or_else(Vec::new, |z| {
            z.blocks
                .iter()
                .map(|b| Vec2::new(f32::from(b >> 8) + 0.5, f32::from(b & 0xFF) + 0.5) * BLOCK)
                .collect()
        });
        self.eyes
            .get(k)
            .copied()
            .flatten()
            .or_else(|| self.outlines.get(k).and_then(|o| mean(o)))
            .or_else(|| self.places.get(k).and_then(|p| mean(p)))
            .or_else(|| mean(&blocks))
            .unwrap_or_default()
    }

    /// How far zone `k` holds at `at`, world metres east and north.
    fn zone_weight(&self, k: usize, at: Vec2) -> f32 {
        let empty = Vec::new();
        let Some(z) = self.zones.get(k) else {
            return 0.0;
        };
        let places = self.places.get(k).unwrap_or(&empty);
        let outline = self.outlines.get(k).unwrap_or(&empty);
        if z.around.is_empty() {
            weight(&z.blocks, z.edge, at)
        } else if outline.len() >= 3 {
            weight_outline(outline, z.reach, z.edge, at)
        } else {
            weight_round(places, z.reach, z.edge, at)
        }
    }

    /// How the rooms are lit with the eye at `at` (world metres east and north, when the land is
    /// known) or in a room of landblock `block` (`0xXXYY`), which a zone on whole landblocks
    /// holds wholly: of the ambiences with rooms it stands in, the most faded in, and how far.
    #[must_use]
    pub fn rooms(&self, at: Option<Vec2>, block: Option<u16>) -> Option<(RoomLight, f32)> {
        self.zones
            .iter()
            .enumerate()
            .filter_map(|(k, z)| {
                let rooms = z.look.rooms?;
                let w = if block.is_some_and(|b| z.around.is_empty() && z.blocks.contains(&b)) {
                    1.0
                } else {
                    at.map_or(0.0, |at| self.zone_weight(k, at))
                };
                (w > 0.0).then_some((rooms, w))
            })
            .max_by(|a, b| a.1.total_cmp(&b.1))
    }
}

/// A sealed room's flat light where no ambience lights the rooms, retail's scale: as retail's
/// dungeons read, not the client's bare 0.2.
pub const ROOM_AMBIENT: f32 = 0.52;
/// The metres a lamp's whole light reaches as an ambience's rooms fade in: past any lamp's.
const CORE_OUT: f32 = 20.0;

/// The frame's rooms rows (`frame.rooms`, `frame.rooms_sway`): x a sealed room's flat light, y
/// the share of its lamps' light kept between them, z a lamp's core (0: no limit), w how much
/// deeper flames flicker; then x their sway and y how much steady lamps flicker. As everywhere
/// with none, and faded toward `rooms` by its weight.
#[must_use]
pub fn room_words(rooms: Option<(RoomLight, f32)>) -> [[f32; 4]; 2] {
    let Some((r, w)) = rooms else {
        return [[ROOM_AMBIENT, 1.0, 0.0, 1.0], [0.0; 4]];
    };
    let mix = |a: f32, b: f32| a * (1.0 - w) + b * w;
    [
        [
            mix(ROOM_AMBIENT, r.ambient),
            mix(1.0, r.between),
            mix(CORE_OUT, r.core),
            mix(1.0, r.flicker),
        ],
        [r.sway * w, r.lamps * w, 0.0, 0.0],
    ]
}

/// How far the ambience on landblocks `blocks` (`0xXXYY`) holds at `at` (world metres east and
/// north): wholly on them, easing out to nothing `edge` metres away from them.
#[must_use]
pub fn weight(blocks: &[u16], edge: f32, at: Vec2) -> f32 {
    let of = |v: f32| (v / BLOCK).floor();
    let held = |x: f32, y: f32| {
        blocks
            .iter()
            .any(|&b| f32::from(b >> 8) == x && f32::from(b & 0xFF) == y)
    };
    let (bx, by) = (of(at.x), of(at.y));
    if held(bx, by) {
        return 1.0;
    }
    if edge <= 0.0 {
        return 0.0;
    }
    // The nearest landblock it holds, within reach of the edge.
    let reach = (edge / BLOCK).ceil();
    let mut nearest = edge;
    let mut dy = -reach;
    while dy <= reach {
        let mut dx = -reach;
        while dx <= reach {
            let (x, y) = (bx + dx, by + dy);
            if held(x, y) {
                let lo = Vec2::new(x, y) * BLOCK;
                nearest = nearest.min(at.clamp(lo, lo + Vec2::splat(BLOCK)).distance(at));
            }
            dx += 1.0;
        }
        dy += 1.0;
    }
    let t = 1.0 - (nearest / edge).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How far the ambience held within `reach` metres of `places` holds at `at` (world metres east
/// and north): wholly within reach of one, easing out to nothing `edge` metres past it.
#[must_use]
pub fn weight_round(places: &[Vec2], reach: f32, edge: f32, at: Vec2) -> f32 {
    let nearest = places
        .iter()
        .map(|p| p.distance_squared(at))
        .fold(f32::INFINITY, f32::min)
        .sqrt();
    let past = nearest - reach;
    if past <= 0.0 {
        return 1.0;
    }
    if edge <= 0.0 {
        return 0.0;
    }
    let t = 1.0 - (past / edge).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How far the ambience inside `outline` (a polygon, world metres east and north) holds at `at`:
/// wholly inside it and within `reach` metres of it, easing out to nothing `edge` metres past that.
#[must_use]
pub fn weight_outline(outline: &[Vec2], reach: f32, edge: f32, at: Vec2) -> f32 {
    let mut inside = false;
    let mut nearest = f32::INFINITY;
    for (k, &a) in outline.iter().enumerate() {
        let b = outline[(k + 1) % outline.len()];
        if (a.y > at.y) != (b.y > at.y) && at.x < a.x + (at.y - a.y) / (b.y - a.y) * (b.x - a.x) {
            inside = !inside;
        }
        let ab = b - a;
        let t = ((at - a).dot(ab) / ab.length_squared().max(1e-9)).clamp(0.0, 1.0);
        nearest = nearest.min((a + ab * t).distance(at));
    }
    if inside {
        return 1.0;
    }
    let past = nearest - reach;
    if past <= 0.0 {
        return 1.0;
    }
    if edge <= 0.0 {
        return 0.0;
    }
    let t = 1.0 - (past / edge).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The one polygon through the outermost of `places`, counter-clockwise: their Delaunay
/// triangulation's outer sides longer than `longest` metres cut in toward the places behind them
/// while the polygon stays whole and simple (a chi-shape). Fewer than three places, none.
#[must_use]
pub fn outline(places: &[Vec2], longest: f32) -> Vec<Vec2> {
    // One of places a few centimetres apart.
    let mut points: Vec<glam::DVec2> = Vec::new();
    for p in places {
        let p = p.as_dvec2();
        if points.iter().all(|q| q.distance_squared(p) > 0.0025) {
            points.push(p);
        }
    }
    let n = points.len();
    if n < 3 {
        return Vec::new();
    }
    let triangles = delaunay(&points);
    if triangles.is_empty() {
        return Vec::new();
    }
    let key = |a: usize, b: usize| (a.min(b), a.max(b));
    let sides = |t: &[usize; 3]| [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])];
    let mut on_edge = vec![false; n];
    let mut alive = vec![true; triangles.len()];
    let mut users: std::collections::BTreeMap<(usize, usize), Vec<usize>> =
        std::collections::BTreeMap::new();
    for (k, t) in triangles.iter().enumerate() {
        for (a, b) in sides(t) {
            users.entry(key(a, b)).or_default().push(k);
        }
    }
    let outer = |users: &std::collections::BTreeMap<(usize, usize), Vec<usize>>,
                 alive: &[bool]|
     -> Vec<((usize, usize), usize)> {
        users
            .iter()
            .filter_map(|(e, ts)| {
                let live: Vec<usize> = ts.iter().copied().filter(|&t| alive[t]).collect();
                (live.len() == 1).then(|| (*e, live[0]))
            })
            .collect()
    };
    for ((a, b), _) in outer(&users, &alive) {
        on_edge[a] = true;
        on_edge[b] = true;
    }
    let longest = f64::from(longest);
    let mut kept: std::collections::BTreeSet<(usize, usize)> = std::collections::BTreeSet::new();
    loop {
        let cut = outer(&users, &alive)
            .into_iter()
            .filter(|(e, _)| !kept.contains(e))
            .map(|(e, t)| (points[e.0].distance(points[e.1]), e, t))
            .filter(|(d, _, _)| *d > longest)
            .max_by(|x, y| x.0.total_cmp(&y.0));
        let Some((_, e, t)) = cut else {
            break;
        };
        let behind = triangles[t]
            .iter()
            .copied()
            .find(|&v| v != e.0 && v != e.1)
            .unwrap_or(e.0);
        if on_edge[behind] {
            kept.insert(e);
            continue;
        }
        alive[t] = false;
        on_edge[behind] = true;
    }
    // The outer sides walked round, each from its triangle's own winding (counter-clockwise).
    let mut next: std::collections::BTreeMap<usize, usize> = std::collections::BTreeMap::new();
    for (_, t) in triangles.iter().enumerate().filter(|(k, _)| alive[*k]) {
        for (a, b) in sides(t) {
            if users[&key(a, b)].iter().filter(|&&u| alive[u]).count() == 1 {
                next.insert(a, b);
            }
        }
    }
    let Some(&start) = next.keys().next() else {
        return Vec::new();
    };
    let mut ring = vec![start];
    let mut at = start;
    while let Some(&b) = next.get(&at) {
        if b == start || ring.len() > n {
            break;
        }
        ring.push(b);
        at = b;
    }
    #[allow(clippy::cast_possible_truncation)] // world metres, well inside f32
    ring.iter()
        .map(|&k| Vec2::new(points[k].x as f32, points[k].y as f32))
        .collect()
}

/// The Delaunay triangulation of `points` (Bowyer-Watson), each triangle counter-clockwise.
fn delaunay(points: &[glam::DVec2]) -> Vec<[usize; 3]> {
    use glam::DVec2;
    let n = points.len();
    let (lo, hi) = points.iter().fold(
        (DVec2::splat(f64::MAX), DVec2::splat(f64::MIN)),
        |(lo, hi), p| (lo.min(*p), hi.max(*p)),
    );
    let span = (hi - lo).max_element().max(1.0) * 20.0;
    let mid = (lo + hi) * 0.5;
    let mut all = points.to_vec();
    all.push(mid + DVec2::new(-span, -span));
    all.push(mid + DVec2::new(span, -span));
    all.push(mid + DVec2::new(0.0, span));
    let ccw = |t: [usize; 3], all: &[DVec2]| {
        let (a, b, c) = (all[t[0]], all[t[1]], all[t[2]]);
        if (b - a).perp_dot(c - a) < 0.0 {
            [t[0], t[2], t[1]]
        } else {
            t
        }
    };
    let circle = |t: &[usize; 3], all: &[DVec2]| {
        let (a, b, c) = (all[t[0]], all[t[1]], all[t[2]]);
        let d = 2.0 * (a.x * (b.y - c.y) + b.x * (c.y - a.y) + c.x * (a.y - b.y));
        if d.abs() < 1e-12 {
            return (a, f64::MAX);
        }
        let (a2, b2, c2) = (a.length_squared(), b.length_squared(), c.length_squared());
        let centre = DVec2::new(
            (a2 * (b.y - c.y) + b2 * (c.y - a.y) + c2 * (a.y - b.y)) / d,
            (a2 * (c.x - b.x) + b2 * (a.x - c.x) + c2 * (b.x - a.x)) / d,
        );
        (centre, centre.distance_squared(a))
    };
    let mut tris: Vec<[usize; 3]> = vec![ccw([n, n + 1, n + 2], &all)];
    for p in 0..n {
        let at = all[p];
        let (bad, good): (Vec<[usize; 3]>, Vec<[usize; 3]>) = tris.into_iter().partition(|t| {
            let (c, r2) = circle(t, &all);
            c.distance_squared(at) < r2
        });
        let mut hole: Vec<(usize, usize)> = Vec::new();
        for t in &bad {
            for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                let shared = bad.iter().any(|u| {
                    u != t && [(u[0], u[1]), (u[1], u[2]), (u[2], u[0])].contains(&(b, a))
                });
                if !shared {
                    hole.push((a, b));
                }
            }
        }
        tris = good;
        tris.extend(hole.into_iter().map(|(a, b)| ccw([a, b, p], &all)));
    }
    tris.retain(|t| t.iter().all(|&v| v < n));
    tris
}

/// Where `zone`'s landblocks place the setups it holds round, world metres east and north, as the
/// world's own files have them.
#[must_use]
pub fn places(zone: &ManifestAmbience, store: &pyreal_dat::RetailDatStore) -> Vec<Vec2> {
    placed(zone, store, |id| zone.around.contains(&id))
}

/// The red glow under the citadel that hangs over the Graveyard, which its sky turns about.
const EYES: &[u32] = &[0x0200_0C22];

/// Where `zone`'s landblocks place one of [`EYES`], world metres east and north.
#[must_use]
pub fn eye(zone: &ManifestAmbience, store: &pyreal_dat::RetailDatStore) -> Option<Vec2> {
    mean(&placed(zone, store, |id| EYES.contains(&id.0)))
}

/// The middle of `at`.
fn mean(at: &[Vec2]) -> Option<Vec2> {
    #[allow(clippy::cast_precision_loss)]
    let n = at.len() as f32;
    (!at.is_empty()).then(|| at.iter().copied().sum::<Vec2>() / n)
}

/// Where `zone`'s landblocks place the objects `wanted` picks, world metres east and north.
fn placed(
    zone: &ManifestAmbience,
    store: &pyreal_dat::RetailDatStore,
    wanted: impl Fn(DataId) -> bool,
) -> Vec<Vec2> {
    use pyreal_assets::world::LandblockInfo;
    let mut out = Vec::new();
    for &b in &zone.blocks {
        let id = DataId((u32::from(b) << 16) | 0xFFFE);
        let Some(info) = crate::lamps::decode::<LandblockInfo>(store, pyreal_dat::DbType::Lbi, id)
        else {
            continue;
        };
        let lo = Vec2::new(f32::from(b >> 8), f32::from(b & 0xFF)) * BLOCK;
        out.extend(
            info.objects
                .iter()
                .filter(|o| wanted(o.id))
                .map(|o| lo + Vec2::new(o.frame.origin.x, o.frame.origin.y)),
        );
    }
    out
}

/// `c`, a colour against mid grey, scaled to keep the brightness of `of`.
fn against(c: [f32; 3], of: Vec3) -> Vec3 {
    Vec3::from(c) / MID_GREY * luma(of)
}

pub(crate) fn luma(c: Vec3) -> f32 {
    c.dot(Vec3::new(0.2126, 0.7152, 0.0722))
}

/// `light` under the ambience `now`: its fog's colour, and its light dimmed and tinted.
#[must_use]
pub fn apply(light: &SkyLight, now: &Now) -> SkyLight {
    let w = now.weight;
    let mut l = *light;
    // Its reach is drawn as its own fog over the haze ([`Now::fog_row`]).
    if let Some((colour, _)) = now.look.fog {
        l.fog = l.fog.lerp(against(colour, light.fog), w);
    }
    if let Some((dim, colour)) = now.look.light {
        let k = Vec3::ONE.lerp(Vec3::from(colour) * (1.0 - dim), w);
        l.sun *= k;
        l.ambient *= k;
        l.sun_light *= k;
        l.sky_light *= k;
    }
    l
}

impl Now {
    /// The frame's four ambience rows: the sky overhead (rgb against mid grey, w its share) and
    /// at the horizon (w its swirl); the grade's colour (w its saturation); the clouds' colour
    /// against mid grey (w the cover they close to). Nought where the look leaves a part out.
    #[must_use]
    pub fn frame_words(&self) -> [[f32; 4]; 4] {
        let w = self.weight;
        let grey = [MID_GREY; 3];
        let unit = |c: [f32; 3]| Vec3::from(c) / MID_GREY;
        let (sky_share, zenith, horizon, swirl) =
            self.look.sky.map_or((0.0, grey, grey, 0.0), |s| {
                (w, s.zenith, s.horizon, s.swirl)
            });
        let (saturation, tint, _) = self.look.grade.unwrap_or((1.0, [1.0; 3], 0.0));
        let tint = Vec3::ONE.lerp(Vec3::from(tint), w);
        // The clouds darken late, once the sky behind them has: half dark against a bright
        // sky they would show as specks of dirt.
        let (cover, clouds) = self.look.clouds.unwrap_or((0.0, grey));
        let clouds = Vec3::ONE.lerp(unit(clouds), w * w);
        [
            unit(zenith).extend(sky_share).to_array(),
            unit(horizon).extend(swirl).to_array(),
            tint.extend(1.0 + (saturation - 1.0) * w).to_array(),
            clouds.extend(cover * w).to_array(),
        ]
    }

    /// Its own clouds, which stand in for the weather's: how much of the sky they cover, and how far
    /// they have taken it over, 0 to 1. None for one with no clouds of its own.
    #[must_use]
    pub fn own_clouds(&self) -> Option<(f32, f32)> {
        self.look.clouds.map(|(cover, _)| (cover, self.weight))
    }

    /// Its fog over the haze for `light` (already under the ambience, [`apply`]): its colour in
    /// scene units and how thick it is per metre, thick enough to hide most at its reach.
    #[must_use]
    pub fn fog_row(&self, light: &SkyLight) -> [f32; 4] {
        match self.look.fog {
            Some((_, reach)) if reach > 0.0 => (light.fog * light.sky_scale())
                .extend(self.weight * 2.0 / reach)
                .to_array(),
            _ => [0.0; 4],
        }
    }

    /// `lamp` under it: its light, physical and the client's, in the glow's colour at its own
    /// brightness, times the glow's strength.
    pub fn lamp(&self, lamp: &mut crate::lamps::Lamp) {
        let Some((glow, strength)) = self.look.glow else {
            return;
        };
        let glow = Vec3::from(glow);
        let w = self.weight;
        let hue = |c: Vec3| c.lerp(glow * (luma(c) / luma(glow).max(1e-6)), w);
        let k = 1.0 + (strength - 1.0) * w;
        lamp.colour = hue(lamp.colour);
        lamp.candela *= k;
        lamp.retail = (hue(lamp.retail.truncate()) * k).extend(lamp.retail.w);
    }

    /// The colour a candle's or torch's flame burns under it, linear bytes, red lowest: fire's own
    /// orange turning to the glow's as it fades in; nought (fire's own) with no glow or none of it.
    #[must_use]
    pub fn flame_colour(&self) -> u32 {
        let Some((glow, _)) = self.look.glow else {
            return 0;
        };
        if self.weight <= 0.0 {
            return 0;
        }
        let c = FIRE.lerp(Vec3::from(glow), self.weight);
        let c = c / c.max_element().max(1e-6);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // 0 to 255
        let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
        (byte(c.x) | byte(c.y) << 8 | byte(c.z) << 16).max(1)
    }

    /// The stops it darkens what the eye adapts to outdoors.
    #[must_use]
    pub fn stops(&self) -> f32 {
        self.look.grade.map_or(0.0, |g| g.2 * self.weight)
    }

    /// The mist on the ground: its density per metre, its height, and its colour against mid
    /// grey; none without one.
    #[must_use]
    pub fn mist(&self) -> Option<(f32, f32, Vec3)> {
        self.look
            .mist
            .map(|(density, height, c)| (density * self.weight, height, Vec3::from(c) / MID_GREY))
    }

    /// The frame's words with no ambience in force.
    #[must_use]
    pub fn none_words() -> [[f32; 4]; 4] {
        [
            [1.0, 1.0, 1.0, 0.0],
            [1.0, 1.0, 1.0, 0.0],
            [1.0, 1.0, 1.0, 1.0],
            [1.0, 1.0, 1.0, 0.0],
        ]
    }
}
