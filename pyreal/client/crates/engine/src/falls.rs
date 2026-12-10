//! Waterfalls drawn as sheets of falling water in place of retail's cards.
//!
//! Retail builds a waterfall of endless emitters along its lip, each throwing large blue cards
//! off the edge under a hard pull down ([`is_sheet`]: setups 0x02000859, 0x0200085A, 0x020003E4
//! and 0x02000B4E place them), and of emitters of growing white puffs at its foot ([`is_mist`]:
//! 0x020003C5, the lighthouses' wisps too). With falls on
//! ([`crate::particles::Particles::falls`]) their particles are not drawn. Each frame the lips the
//! eye sees are joined into runs along the edge, and each lip's water follows its emitter's path
//! down until it meets the land, then runs on down the slope until it meets the water; where the
//! pool above stops short of the edge, the water runs to the lip from it ([`frame_falls`]). `shaders/falls.wgsl` draws a run as a sheet of streaming water, a quad a
//! row, glassy at the lip and whitening as it falls; foam spreading over the pool where it lands;
//! a low bank of mist all along its foot, over the line the water meets the pool; and soft puffs
//! of mist rolling up from there, with a faint rainbow in them when the sun shines
//! on a clear day ([`bow_of`]).

use glam::{Vec2, Vec3, Vec4};
use pyreal_animation::data::{ParticleEmitterInfo, ParticleType};
use pyreal_animation::MotionDriver;
use pyreal_primitives::num::math::sin_cosf;

use crate::particles::Particles;

/// A piece's bytes on the GPU (`falls.wgsl`'s `Fall`).
const PIECE: usize = 112;
pub const FALL_SIZE: u64 = PIECE as u64;
/// The pieces a frame has room for besides the loaded models' own ([`fall_room`]): twice the most
/// the land's own falls make in any one place of the End of Retail world, 23,292 at the pit at
/// 0x1203 with nothing culled (`engine-view --bake-falls` prints each place's).
pub const RUNTIME_FALLS: usize = 46_584;

/// The most pieces a frame can hold with `models` loaded: every piece of every one of them drawn
/// at once ([`FallModel::pieces`]), and [`RUNTIME_FALLS`] for the falls no model holds.
#[must_use]
pub fn fall_room(models: &[FallModel]) -> usize {
    RUNTIME_FALLS + models.iter().map(FallModel::pieces).sum::<usize>()
}
/// The rows of a sheet down its water's path.
const ROWS: usize = 32;
/// How far from the eye a waterfall is drawn, metres, as a degrade level with this distance is
/// (the degrade's own allowance on top); its mist, nearer. Both at the game's own Object Detail:
/// [`reach_scale`] takes them as far as the degrade distances. A model's far curtain of a fall
/// takes over from a stand-in level of this distance.
const FALL_REACH: f32 = 800.0;
const MIST_REACH: f32 = 300.0;
/// How much farther than [`FALL_REACH`] across the ground a lip is still walked: its water may
/// arc this far out toward the eye.
const LIP_SLACK: f32 = 100.0;

/// How many times [`FALL_REACH`] and [`MIST_REACH`] the falls reach at the view's degrade scale
/// `lod_scale` ([`crate::renderer::lod_scale`]): as much farther as the degrade distances, so a
/// model's far curtain takes over where the falling water ends at any Object Detail. No end
/// where every near level is kept.
#[must_use]
pub fn reach_scale(lod_scale: f32) -> f32 {
    if lod_scale > 0.0 {
        1.0 / lod_scale
    } else {
        f32::INFINITY
    }
}
/// Lips joined into one run: at most this far apart, metres, facing within this cosine, and this
/// far apart in height.
const JOIN_GAP: f32 = 15.0;
const JOIN_FACING: f32 = 0.8;
const JOIN_RISE: f32 = 4.0;
/// How far past its end lips a run reaches, a share of a card's half width.
const RUN_END: f32 = 0.4;
/// The fall's path is walked this many seconds a step until it meets the ground, at most this
/// long; it must first clear the ground within `EMERGE` seconds.
const WALK_STEP: f32 = 0.04;
#[cfg(test)]
const WALK_MOST: f32 = 6.0;
const EMERGE: f32 = 0.5;
/// Water that lands on the slope runs on down it this many metres a step, this far over it, at
/// most this far, and no slower than this, metres a second.
const SLIDE_STEP: f32 = 0.75;
const SLIDE_LIFT: f32 = 1.0;
const SLIDE_SPEED: f32 = 6.0;
/// Running along the land it goes no faster than this, and stops where it slows under this on a
/// climb, metres a second, or where dry land drops less than this share of its way across.
const SLIDE_FASTEST: f32 = 14.0;
/// How much of its speed the rock takes from it each second it runs along it.
const SLIDE_DRAG: f32 = 1.5;
/// The most speed along the land it keeps where it lands, metres a second.
const LAND_KEEPS: f32 = 9.0;
const SLIDE_SLOWEST: f32 = 1.0;
const SLIDE_FLAT: f32 = 0.5;
/// A path is walked this many seconds and metres across at most, and kept each this many metres.
const PATH_MOST: f32 = 15.0;
const PATH_REACH: f32 = 250.0;
const PATH_KEEP: f32 = 0.5;
/// How far the foam spreads from where the water lands, a share of a card's half width.
const FOAM_REACH: f32 = 1.4;
/// One spot of mist each this many metres along where a run lands; a puff's radius, a share of a
/// card's half width.
const MIST_SPACING: f32 = 6.0;
const MIST_SIZE: f32 = 1.3;
/// The haze over the mist, which carries the rainbow: a spot each this many metres along where a
/// run lands, each this many times a mist puff's size and spread.
const HAZE_SPACING: f32 = 10.0;
const HAZE_WIDE: f32 = 2.0;
/// What sets a spot's second puff half a life after its first (`falls.wgsl` turns a seed into its
/// life by 0.618 of it).
const PUFF_APART: f32 = 0.809;
/// The bank of mist along where a run lands: how far out over the pool it lies and how tall it
/// stands, shares of a card's half width.
const BANK_OUT: f32 = 1.5;
const BANK_HEIGHT: f32 = 0.9;
/// A lone mist emitter (no water landing within this many metres) still makes its puffs, this
/// wide.
const MIST_ALONE: f32 = 20.0;
const MIST_ALONE_SIZE: f32 = 4.0;
/// The clock the shader's water runs by wraps at this many seconds.
const CLOCK_WRAP: f64 = 600.0;

/// What a piece draws (`falls.wgsl`'s kinds), in the order they are drawn.
const FOAM: u32 = 0;
const SHEET: u32 = 1;
const MIST: u32 = 2;
const BANK: u32 = 3;
const HAZE: u32 = 4;
/// A piece's flags: drawn in a room; its water starts under the pool above the lip.
const INDOOR: u32 = 1;
const FROM_POOL: u32 = 2;
/// A sheet that is a run's rounded end, its ways packed in its spare words.
const CAP: u32 = 4;
/// A sheet with the ways its top and bottom rows face packed in its spare word.
const SMOOTH: u32 = 8;
/// A sheet of water that has fallen before, down a cascade.
const CHURNED: u32 = 16;
/// A sheet modelled ahead of time: it rides the land it was made on, so it does not thin near it.
const MODELLED: u32 = 32;
/// How far water falls after a landing, metres, to be the next fall of its cascade.
const STAGE_DROP: f32 = 8.0;
/// How far from its lip a fall's water still runs on across a level shelf to a drop past it,
/// metres: nearer, the shelf is a step of its cascade; farther, a pool it ends in.
pub const SHELF_REACH: f32 = 72.0;
/// How high over a shelf's pool its water rides across it, metres.
const SHELF_LIFT: f32 = 0.2;
/// Where the pool above stops short of the lip, the water runs to the lip from the pool, found
/// within this many metres back from it, starting this far under the pool's surface.
const HEAD_MOST: f32 = 25.0;
const HEAD_SINK: f32 = 0.15;
/// Land or water more than this many metres under a lip is not its pool's bank: the lip stands
/// on an object high over it.
const HEAD_DROP: f32 = 6.0;
/// Water less than this many metres under a lip is the pool it leaves, not one it falls into;
/// nor is water more than `LYING` metres over its ground whose level changes more than
/// `STILL_RISE` metres across `STILL_STEP` either side.
const LEFT: f32 = 0.25;
const LYING: f32 = 2.0;
const STILL_STEP: f32 = 0.5;
const STILL_RISE: f32 = 0.25;
/// Where two lips' water lands further apart in height than this, metres, the foot between them
/// runs down the hillside: no foam or mist is laid along it.
const LAND_STEP: f32 = 3.0;
/// Where two lips' water lies further apart in height than this at one moment, metres, it has
/// parted into two tongues.
const TEAR: f32 = 9.0;
/// The same between two lips whose water both crosses a shelf of its cascade: they reach its
/// edge at different times, and stay one sheet.
const TEAR_CASCADE: f32 = 24.0;
/// A brink's lips: metres between them, how far past its ends they run and how far over its rim
/// they ride (the pool ends on the rim, level with it); how its water
/// leaves it, as retail's emitters throw theirs (metres a second out and up, its pull down, its
/// cards' life and half width); and how near an emitter stands, across and in height, to be the
/// brink's own.
const LIP_GAP: f32 = 3.0;
const BRINK_PAST: f32 = 1.0;
const BRINK_RIM: f32 = 0.05;
const BRINK_SPEED: f32 = 11.25;
const BRINK_RISE: f32 = 0.25;
const BRINK_PULL: f32 = 20.0;
const BRINK_LIFE: f32 = 3.0;
const BRINK_HALF: f32 = 5.44;
const BRINK_NEAR: f32 = 100.0;
const BRINK_OVER: f32 = 15.0;
/// The look a fall with no pool of its own takes ([`crate::water::WaterTable`]'s river).
const RIVER: usize = 1;
/// How deep a fall's water is, metres, its back behind its face; the steps round each end of a
/// run, and how far its water's ropes run on round it each step.
const THICK: f32 = 2.0;
/// How deep it is where it leaves the edge, and over how much drop it thickens, metres.
const THIN: f32 = 0.3;
const THICKENS: f32 = 4.0;
/// How far each end of a run rounds out past it, a share of half its depth.
const END_OUT: f32 = 0.5;
const END_STEPS: usize = 6;
const END_ROPE_STEP: f32 = 0.3;

/// Whether an emitter throws a waterfall's water: endless, its large cards thrown along its frame
/// and pulled hard down.
#[must_use]
pub fn is_sheet(e: &ParticleEmitterInfo) -> bool {
    let throw = Vec2::new(e.a.x, e.a.y).length() * e.max_a;
    e.total_particles <= 0
        && e.total_seconds <= 0.0
        && e.particle_type == ParticleType::ParabolicLvga
        && throw >= 5.0
        && e.b.z * e.max_b <= -10.0
        && e.start_scale.min(e.final_scale) >= 3.0
}

/// Whether an emitter makes a waterfall's mist: endless, slowly sinking puffs that swell to
/// several metres as they fade.
#[must_use]
pub fn is_mist(e: &ParticleEmitterInfo) -> bool {
    let sink = e.a.z * e.max_a + e.b.z * e.max_b;
    e.total_particles <= 0
        && e.total_seconds <= 0.0
        && e.particle_type == ParticleType::LocalVelocity
        && e.final_scale >= 8.0
        && e.final_scale >= e.start_scale * 2.0
        && e.final_trans > e.start_trans
        && (-1.5..0.0).contains(&sink)
}

/// Whether a host's particles are a waterfall's, which falls draw in their place.
#[must_use]
pub fn is_fall(driver: &MotionDriver) -> bool {
    driver
        .particles
        .iter()
        .any(|e| is_sheet(&e.info) || is_mist(&e.info))
}

/// One emitter's lip: where its water leaves the edge (render space), which way along the ground,
/// how fast across and up, its pull down (m/s², positive), its cards' life and half width, metres.
#[derive(Debug, Clone, Copy)]
struct Lip {
    at: Vec3,
    dir: Vec2,
    speed: f32,
    rise: f32,
    pull: f32,
    #[cfg_attr(not(test), allow(dead_code))]
    life: f32,
    half: f32,
    cell: u32,
    /// Its water's own colour and what a metre of it takes of each colour, as its pool's
    /// ([`pack_water`]).
    water: (u32, u32),
    /// How far back from it its pool is looked for ([`head`]), metres; nought where it stands on
    /// its pool's very edge.
    head: f32,
    /// How far over the land its water runs, metres.
    lift: f32,
    /// Its pool's look ([`crate::water::WaterTable`]'s index).
    look: u8,
    /// The way its water runs on once it has landed: its fall's as a whole, so the water off a
    /// corner of the edge joins the stream below rather than crossing it.
    then: Vec2,
}

impl Lip {
    #[cfg(test)]
    fn at_time(&self, t: f32) -> Vec3 {
        self.at + (self.dir * self.speed * t).extend(self.rise * t - 0.5 * self.pull * t * t)
    }
}

fn mid(lo: f32, hi: f32) -> f32 {
    0.5 * (lo + hi)
}

/// What the land is at a place, where known: the ground's height, and the water's level where it
/// is water.
type Ground<'a> = &'a dyn Fn(Vec2) -> Option<(f32, Option<f32>)>;
/// Whether the land at a place is painted as a fall's ground or as water (its face, its steps
/// or its foot).
type Painted<'a> = &'a dyn Fn(Vec2) -> bool;

/// Which way a sheet faces at each of its rows, square to its path (which runs out along `dir`):
/// out where it falls, up where it runs level over the lip.
fn faces(rows: &[(Vec3, f32, f32)], dir: Vec2) -> Vec<Vec3> {
    let last = rows.len() - 1;
    (0..rows.len())
        .map(|i| {
            let t = rows[(i + 1).min(last)].0 - rows[i.saturating_sub(1)].0;
            let along = Vec2::new(t.truncate().dot(dir), t.z).normalize_or(Vec2::NEG_Y);
            dir.extend(0.0) * -along.y + Vec3::Z * along.x
        })
        .collect()
}

/// A sheet's rows moved behind its face (`faces`): [`THIN`] deep where it leaves the edge,
/// thickening to [`THICK`] over its first [`THICKENS`] metres of drop.
fn behind(rows: &[(Vec3, f32, f32)], faces: &[Vec3]) -> Vec<(Vec3, f32, f32)> {
    let top = rows.iter().map(|r| r.0.z).fold(f32::MIN, f32::max);
    rows.iter()
        .zip(faces)
        .map(|(r, f)| {
            let t = ((top - r.0.z) / THICKENS).clamp(0.0, 1.0);
            let deep = THIN + (THICK - THIN) * t * (2.0 - t);
            (r.0 - *f * deep, r.1, r.2)
        })
        .collect()
}

/// A run's end from its face at `front` round a half ellipse out along `outward` to its back at
/// `back`: each point and which way it faces.
fn end_round(front: Vec3, back: Vec3, outward: Vec2) -> [(Vec3, Vec3); END_STEPS + 1] {
    let middle = (front + back) * 0.5;
    let half = front - middle;
    let r = half.length();
    let side = outward.extend(0.0) * r * END_OUT;
    std::array::from_fn(|j| {
        #[allow(clippy::cast_precision_loss)] // a few steps
        let (sin, cos) = sin_cosf(std::f32::consts::PI * j as f32 / END_STEPS as f32);
        // Facing square to the half ellipse: its radius over each axis.
        let facing = half * (cos / r.max(1e-4)) + side * (sin / (r * END_OUT).max(1e-4));
        (
            middle + half * cos + side * sin,
            facing.normalize_or(outward.extend(0.0)),
        )
    })
}

/// Two ways packed in a float exactly, each folded onto an octahedron and kept to six bits a
/// part, for the shader's `end_facing`.
fn pack_facing(a: Vec3, b: Vec3) -> f32 {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // 0..=63
    let q = |v: f32| ((v.clamp(-1.0, 1.0) + 1.0) * 31.5).round() as u32;
    let fold = |v: Vec3| {
        let v = v / (v.x.abs() + v.y.abs() + v.z.abs()).max(1e-6);
        let f = if v.z >= 0.0 {
            v.truncate()
        } else {
            Vec2::new(
                (1.0 - v.y.abs()) * v.x.signum(),
                (1.0 - v.x.abs()) * v.y.signum(),
            )
        };
        q(f.x) * 64 + q(f.y)
    };
    #[allow(clippy::cast_precision_loss)] // 24 bits, exact
    let packed = (fold(a) * 4096 + fold(b)) as f32;
    packed
}

/// The top of the land at `p` for water falling at `under` metres, and whether it is water. The
/// pool above, carried out over the cliff metres over its slope, is not landed in; water lying on
/// its slope (retail's painted falls) is.
fn top(ground: Ground, p: Vec2, under: f32) -> Option<(f32, bool)> {
    let (g, water) = ground(p)?;
    let level = |q: Vec2| ground(q).and_then(|l| l.1);
    let still = |w: f32| {
        w - g <= LYING
            || [Vec2::X, Vec2::Y].iter().all(|&d| {
                match (level(p + d * STILL_STEP), level(p - d * STILL_STEP)) {
                    (Some(a), Some(b)) => (a - b).abs() <= STILL_RISE,
                    (Some(a), None) | (None, Some(a)) => (a - w).abs() * 2.0 <= STILL_RISE,
                    (None, None) => true,
                }
            })
    };
    Some(match water.filter(|w| *w < under && still(*w)) {
        Some(w) => (w.max(g), true),
        None => (g, false),
    })
}

/// Where a fall's water ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Landing {
    Water,
    Ground,
    Unknown,
}

/// Seconds the water from `lip` falls before it meets `ground`, and what it meets; retail's
/// cards' life where the ground is not known.
#[cfg(test)]
fn landing(lip: &Lip, ground: Ground) -> (f32, Landing) {
    let under = lip.at.z - LEFT;
    let mut clear = false;
    let mut t = 0.0;
    let mut last = 0.0;
    while t < WALK_MOST {
        t += WALK_STEP;
        let p = lip.at_time(t);
        let Some((g, _)) = top(ground, p.truncate(), under) else {
            return (lip.life, Landing::Unknown);
        };
        if p.z > g + 0.2 {
            clear = true;
        } else if clear || t > EMERGE {
            // Halve the step down to where it meets.
            let (mut lo, mut hi) = (last, t);
            for _ in 0..6 {
                let m = 0.5 * (lo + hi);
                let q = lip.at_time(m);
                if top(ground, q.truncate(), under).is_some_and(|(g, _)| q.z > g) {
                    lo = m;
                } else {
                    hi = m;
                }
            }
            let wet = top(ground, lip.at_time(hi).truncate(), under).is_some_and(|(_, w)| w);
            return (hi, if wet { Landing::Water } else { Landing::Ground });
        }
        last = t;
    }
    (lip.life, Landing::Unknown)
}

/// The water running to `lip` from the pool above it where the pool stops short of it (where,
/// seconds before the lip, the pool's end first), from under the pool's surface over the ground
/// between; none where no pool lies close behind it.
fn head(lip: &Lip, ground: Ground) -> Vec<(Vec3, f32)> {
    let speed = lip.speed.max(SLIDE_SPEED);
    let mut back = Vec::new();
    let mut d = 0.0;
    let pool = loop {
        d += SLIDE_STEP;
        if d > lip.head {
            return Vec::new();
        }
        let at = lip.at.truncate() - lip.dir * d;
        let Some((g, water)) = ground(at) else {
            return Vec::new();
        };
        if water.unwrap_or(g).max(g) < lip.at.z - HEAD_DROP {
            return Vec::new();
        }
        if let Some(w) = water {
            break at.extend(w.max(g) - HEAD_SINK);
        }
        back.push((at, g));
    };
    let mut points = vec![(pool, -d / speed)];
    for (at, g) in back.into_iter().rev() {
        let behind = lip.at.truncate().distance(at);
        points.push((at.extend(g + lip.lift), -behind / speed));
    }
    points
}

/// The path the water from `lip` takes: where it is and how many seconds past the lip it is,
/// from the pool behind it where the pool stops short ([`head`]), then on as water moves: flying
/// while the land falls away under it, running along the land where it meets it (faster down a
/// slope, on across a level step of the fall's own ground, off again over the next edge), until
/// it meets a pool or runs out on level land that is not the fall's; and where it ends.
fn path(lip: &Lip, ground: Ground, _painted: Painted) -> Walked {
    let mut points = head(lip, ground);
    let from_pool = !points.is_empty() || lip.head <= 0.0;
    // Whether the land drops away within the shelf's reach of the lip, on from `p` at `level`.
    let drops = |p: Vec2, level: f32| {
        let left = SHELF_REACH - p.distance(lip.at.truncate());
        let mut s = SLIDE_STEP;
        while s <= left {
            match ground(p + lip.then * s) {
                Some((g, _)) if g < level - STAGE_DROP => return true,
                Some((g, _)) if g > level + 1.0 => return false,
                None => return false,
                _ => {}
            }
            s += SLIDE_STEP;
        }
        false
    };
    // Water from the pool leaves the edge at the bank's height, not over it.
    let mut at = match points.last() {
        Some(&(bank, _)) if bank.z < lip.at.z => lip.at.truncate().extend(bank.z),
        _ => lip.at,
    };
    let under = at.z - LEFT;
    let (mut out, mut up) = (lip.speed, lip.rise);
    let mut dir = lip.dir;
    let (mut time, mut run, mut flying, mut clear) = (0.0f32, 0.0f32, true, false);
    let mut end = Landing::Ground;
    // Whether it rests on the land at each point: on it, where it does not drop steeply away.
    let mut on_land = vec![true; points.len()];
    let (mut resting, mut floor) = (false, None::<f32>);
    // How far over the land it has flown at most: a fall onto a shelf, or a slide down a face.
    let mut flown = 0.0f32;
    points.push((at, 0.0));
    on_land.push(false);
    while time < PATH_MOST && run < PATH_REACH {
        // Where a step's flight takes it, and the land there.
        let falling = up - lip.pull * WALK_STEP;
        let step = out * WALK_STEP;
        let to = at + (dir * step).extend((up + falling) * 0.5 * WALK_STEP);
        let Some((g, wet)) = top(ground, to.truncate(), under) else {
            end = Landing::Unknown;
            break;
        };
        time += WALK_STEP;
        run += step;
        // It meets a pool where it comes down to it, riding as high over it as over the land.
        if wet && to.z <= g + if flying { 0.0 } else { lip.lift } {
            if flown <= STAGE_DROP || !drops(to.truncate(), g) {
                at = to.truncate().extend(g);
                end = Landing::Water;
                break;
            }
            // A shelf of its cascade: on across its pool to the drop past it.
            let speed = (out * out + up * up).sqrt().clamp(SLIDE_SPEED, LAND_KEEPS);
            (out, up) = (speed, 0.0);
            at = to.truncate().extend(g + SHELF_LIFT);
            (flying, resting, clear) = (false, true, true);
            dir = lip.then;
            floor = Some(g);
            if points.last().is_some_and(|l| l.0.distance(at) >= PATH_KEEP) {
                points.push((at, time));
                on_land.push(resting);
            }
            continue;
        }
        // Off the lip it flies until it has first cleared the land (or `EMERGE` seconds).
        if to.z > g + lip.lift || !(clear || time > EMERGE) {
            clear |= to.z > g + lip.lift;
            flown = flown.max(to.z - g);
            (at, up, flying, resting) = (to, falling, true, false);
        } else {
            // It runs along the land: what it had along the slope, and what the slope gives it.
            let rise = g + lip.lift - at.z;
            let along = (step * step + rise * rise).sqrt().max(1e-4);
            // Landing spends most of what it fell with; running, the rock drags on it.
            let had = if flying {
                ((out * step + up * rise) / along).min(LAND_KEEPS)
            } else {
                (out * out + up * up).sqrt()
            };
            let speed = had - (lip.pull * rise / along + SLIDE_DRAG * had) * WALK_STEP;
            let level = rise > -SLIDE_FLAT * step;
            // Level along its way after sliding down onto a face sloping to one side: it turns
            // down the face.
            let p = to.truncate();
            let h = |d: Vec2| ground(p + d).map_or(g, |l| l.0);
            let down = -Vec2::new(h(Vec2::X) - h(-Vec2::X), h(Vec2::Y) - h(-Vec2::Y)) * 0.5;
            let turns = level
                && flown <= STAGE_DROP
                && down.length() > SLIDE_FLAT
                && down.normalize().dot(dir) < 0.9;
            // On over a level shelf it fell onto, to the drop past it, never uphill; else it ends
            // where it rests.
            let shelf = flown > STAGE_DROP
                && floor.is_none_or(|f| g - f <= 0.1 * step)
                && drops(to.truncate(), g);
            if (level || speed < SLIDE_SLOWEST) && !shelf && !turns {
                // It ends where it comes to rest, on the land, not over it.
                at = to.truncate().extend(g);
                resting = true;
                break;
            }
            let speed = speed.clamp(SLIDE_SPEED, SLIDE_FASTEST);
            (out, up) = (speed * step / along, speed * rise / along);
            at = to.truncate().extend(g + lip.lift);
            flying = false;
            resting = floor.is_none_or(|f| g - f > -SLIDE_FLAT * step);
            dir = if turns { down.normalize() } else { lip.then };
        }
        floor = Some(g);
        if points.last().is_some_and(|l| l.0.distance(at) >= PATH_KEEP) {
            points.push((at, time));
            on_land.push(resting);
        }
    }
    if points.last().is_some_and(|l| l.0 != at) {
        points.push((at, time));
        on_land.push(resting);
    }
    (points, end, from_pool, on_land)
}

/// A lip's path (where, seconds past the lip), where it ends, whether it starts in the pool
/// above, and whether it rests on the land at each point, neither flying nor sliding steeply
/// down it ([`path`]).
type Walked = (Vec<(Vec3, f32)>, Landing, bool, Vec<bool>);

/// Where a lip's water first rests part way down, when it falls on from there: the shelf of its
/// cascade.
fn shelf_of(w: &Walked) -> Option<Vec3> {
    let i = w.3.iter().position(|r| *r)?;
    w.3[i..].iter().any(|r| !r).then(|| w.0[i].0)
}

/// Each stretch between two lips' rows, each row of it: whether the sheet is whole there, or
/// torn open where their water parts. `cascade` says which lips' water crosses a shelf.
fn whole_rows(rows: &[Vec<(Vec3, f32, f32)>], cascade: &[bool]) -> Vec<Vec<bool>> {
    (0..rows.len().saturating_sub(1))
        .map(|k| {
            let tear = if cascade[k] && cascade[k + 1] {
                TEAR_CASCADE
            } else {
                TEAR
            };
            (0..ROWS)
                .map(|r| (r..=r + 1).all(|i| (rows[k][i].0.z - rows[k + 1][i].0.z).abs() <= tear))
                .collect()
        })
        .collect()
}

/// Each lip's path down, by where it stands and which way it throws, kept while the land under it
/// is known: the lips stand still, so a path is walked once.
#[derive(Debug, Default)]
pub struct Paths {
    // ORDER-OK: looked up by lip, never iterated.
    known: std::collections::HashMap<[u32; 4], Walked>,
}

/// The most paths kept before they are all walked again.
const PATHS_KEPT: usize = 8192;

impl Paths {
    fn of(&mut self, lip: &Lip, ground: Ground, painted: Painted) -> Walked {
        let key = [
            lip.at.x.to_bits(),
            lip.at.y.to_bits(),
            lip.at.z.to_bits(),
            lip.dir.x.to_bits(),
        ];
        if let Some(p) = self.known.get(&key) {
            return p.clone();
        }
        let p = path(lip, ground, painted);
        if p.1 != Landing::Unknown {
            if self.known.len() >= PATHS_KEPT {
                self.known.clear();
            }
            self.known.insert(key, p.clone());
        }
        p
    }
}

/// `points` (where, seconds) at `ROWS + 1` moments from `from` to `to` seconds past the lip
/// (closer together early, where it bends over the edge), holding at its end once it has landed,
/// each with its share of its own fall (its seconds over its last's: before the lip, below
/// nought). Lips side by side sampled at the same moments stay side by side all the way down.
fn rows_of(points: &[(Vec3, f32)], from: f32, to: f32) -> Vec<(Vec3, f32, f32)> {
    let last = points[points.len() - 1].1.max(1e-4);
    let mut k = 0;
    (0..=ROWS)
        .map(|i| {
            #[allow(clippy::cast_precision_loss)] // a few rows
            let s = i as f32 / ROWS as f32;
            let t = from + (to - from) * s * s.sqrt();
            while k + 2 < points.len() && points[k + 1].1 < t {
                k += 1;
            }
            if points.len() < 2 {
                return (points[0].0, t, (t / last).min(1.0));
            }
            let (a, b) = (points[k], points[k + 1]);
            let f = ((t - a.1) / (b.1 - a.1).max(1e-6)).clamp(0.0, 1.0);
            (a.0.lerp(b.0, f), t, (t / last).min(1.0))
        })
        .collect()
}

/// The frame's word for every piece: the wrapped clock, and how strongly the sun makes a bow in
/// the spray ([`bow_of`]).
#[derive(Debug, Clone, Copy)]
struct Now {
    clock: f32,
    bow: f32,
    /// How far the water and its mist are drawn, metres.
    fall: f32,
    mist: f32,
}

impl Now {
    /// The reaches at the game's own Object Detail.
    const PLAIN: Self = Self {
        clock: 0.0,
        bow: 0.0,
        fall: FALL_REACH,
        mist: MIST_REACH,
    };
}

/// One piece as `falls.wgsl` reads it.
fn piece(rows: [[f32; 4]; 6], kind: u32, flags: u32, now: Now) -> [u8; PIECE] {
    let mut out = [0u8; PIECE];
    let words = rows.iter().flatten().map(|v| v.to_bits()).chain([
        kind,
        flags,
        now.clock.to_bits(),
        now.bow.to_bits(),
    ]);
    for (k, w) in words.enumerate() {
        out[k * 4..k * 4 + 4].copy_from_slice(&w.to_le_bytes());
    }
    out
}

/// Where a bank of mist stands over water from `lip` landing at `landed`, and how tall.
fn bank_end(landed: Vec3, lip: &Lip) -> (Vec3, f32) {
    (
        landed + (lip.dir * lip.half * BANK_OUT).extend(0.0),
        lip.half * BANK_HEIGHT,
    )
}

fn sees(planes: &[Vec4], at: Vec3, r: f32) -> bool {
    planes.iter().all(|q| q.truncate().dot(at) + q.w >= -r)
}

/// The lips of the waterfalls' emitters the eye can see, and the waterfalls' mist emitters.
fn lips_of(
    particles: &Particles,
    eye: Vec3,
    reach: f32,
    seen: impl Fn(u32) -> bool,
) -> (Vec<Lip>, Vec<(Vec3, u32)>) {
    let mut lips = Vec::new();
    let mut mists = Vec::new();
    for h in &particles.hosts {
        if !h.fall || !seen(h.cell) {
            continue;
        }
        let frame = crate::asset::object::frame_affine(&h.driver.particle_parent_frame());
        if Vec3::from(frame.translation)
            .truncate()
            .distance(eye.truncate())
            > reach + LIP_SLACK
        {
            continue;
        }
        for e in h.driver.particles.iter() {
            let info = &e.info;
            let offset = frame.transform_vector3(
                Vec3::new(info.offset_dir.x, info.offset_dir.y, info.offset_dir.z)
                    * mid(info.min_offset, info.max_offset),
            );
            let at = Vec3::from(frame.translation) + offset;
            if is_mist(info) {
                mists.push((at, h.cell));
                continue;
            }
            if !is_sheet(info) {
                continue;
            }
            let v = frame.transform_vector3(Vec3::new(info.a.x, info.a.y, info.a.z))
                * mid(info.min_a, info.max_a);
            let across = v.truncate();
            let half = particles
                .sprites
                .get(&crate::particles::sprite_of(info).0)
                .and_then(Option::as_ref)
                .map_or(crate::puffs::STEAM_HALF, |s| s.half)
                * mid(info.start_scale, info.final_scale);
            #[allow(clippy::cast_possible_truncation)] // seconds of a card's life
            lips.push(Lip {
                at,
                dir: across.normalize_or(Vec2::Y),
                speed: across.length(),
                rise: v.z,
                pull: -info.b.z * mid(info.min_b, info.max_b),
                life: info.lifespan as f32,
                half,
                cell: h.cell,
                water: pack_water(&crate::water::WaterTable::default().looks[RIVER]),
                head: HEAD_MOST,
                then: across.normalize_or(Vec2::Y),
                lift: SLIDE_LIFT,
                look: RIVER as u8,
            });
        }
    }
    (lips, mists)
}

/// A look's own colour and what a metre of it takes, each packed eight bits a colour for the
/// shader (`fall_tint`, `fall_drink`): the colour's root, and the root of a quarter of the take.
fn pack_water(look: &crate::water::WaterLook) -> (u32, u32) {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // 0..=255
    let pack = |c: [f32; 3], most: f32| {
        c.iter().fold(0u32, |p, v| {
            p << 8 | ((v / most).clamp(0.0, 1.0).sqrt() * 255.0).round() as u32
        })
    };
    (pack(look.colour, 1.0), pack(look.absorb, 4.0))
}

/// Whether `brink` lies within the falls' `reach` of `eye`.
fn near(brink: &crate::land::Brink, eye: Vec3, reach: f32) -> bool {
    let length = brink.length();
    brink
        .along(length * 0.5)
        .0
        .extend(brink.level)
        .distance(eye)
        <= reach + length
}

/// Whether an emitter at `at` belongs to the fall over `brink`: within [`BRINK_NEAR`] of its
/// edge and no more than [`BRINK_OVER`] over its level (at its lip, or down its steps).
fn beside(brink: &crate::land::Brink, at: Vec3) -> bool {
    brink.distance(at.truncate()) <= BRINK_NEAR && at.z <= brink.level + BRINK_OVER
}

/// The lips along `brink`, a run in order along it: one each `gap` metres at most, their water
/// running `lift` over the land, its ends
/// [`BRINK_PAST`] past each of its ends, so the run's rounded ends cover the pool's corners; none
/// for a brink too short.
fn brink_run(brink: &crate::land::Brink, gap: f32, lift: f32) -> Option<Vec<Lip>> {
    let looks = crate::water::WaterTable::default().looks;
    let water = pack_water(&looks[brink.look.min(looks.len() - 1)]);
    if brink.length() + 2.0 * BRINK_PAST < gap {
        return None;
    }
    let then = brink
        .line
        .windows(2)
        .zip(&brink.dirs)
        .fold(Vec2::ZERO, |s, (p, d)| s + *d * p[0].distance(p[1]))
        .normalize_or(brink.dirs[0]);
    // A lip at each corner of its line, and between them one each `gap` at most.
    let last = brink.dirs.len() - 1;
    let mut along = vec![-BRINK_PAST];
    let mut from = 0.0;
    for (k, p) in brink.line.windows(2).enumerate() {
        let to = from + p[0].distance(p[1]) + if k == last { BRINK_PAST } else { 0.0 };
        let start = along[along.len() - 1];
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // a few lips
        let n = ((to - start) / gap).ceil().max(1.0) as usize;
        #[allow(clippy::cast_precision_loss)] // a few lips
        along.extend((1..=n).map(|i| start + (to - start) * i as f32 / n as f32));
        from = to;
    }
    Some(
        along
            .into_iter()
            .map(|s| {
                let (at, dir) = brink.along(s);
                Lip {
                    at: at.extend(brink.level_at(s.clamp(0.0, brink.length())) + BRINK_RIM),
                    dir,
                    speed: BRINK_SPEED,
                    rise: BRINK_RISE,
                    pull: BRINK_PULL,
                    life: BRINK_LIFE,
                    half: BRINK_HALF,
                    cell: 0,
                    water,
                    head: 0.0,
                    then,
                    lift,
                    #[allow(clippy::cast_possible_truncation)] // a handful of looks
                    look: brink.look.min(looks.len() - 1) as u8,
                }
            })
            .collect(),
    )
}

/// `lips` joined into runs along their edge, each in order along it, its ends reaching past its
/// end lips.
fn runs_of(mut left: Vec<Lip>) -> Vec<Vec<Lip>> {
    let mut runs = Vec::new();
    while let Some(first) = left.pop() {
        let mut run = vec![first];
        let mut k = 0;
        while k < run.len() {
            let a = run[k];
            let mut i = 0;
            while i < left.len() {
                let b = left[i];
                if a.dir.dot(b.dir) >= JOIN_FACING
                    && (a.at.z - b.at.z).abs() <= JOIN_RISE
                    && a.at.truncate().distance(b.at.truncate()) <= JOIN_GAP
                {
                    run.push(left.swap_remove(i));
                } else {
                    i += 1;
                }
            }
            k += 1;
        }
        let dir = run
            .iter()
            .fold(Vec2::ZERO, |s, l| s + l.dir)
            .normalize_or(first.dir);
        let axis = Vec2::new(-dir.y, dir.x);
        run.sort_by(|a, b| {
            a.at.truncate()
                .dot(axis)
                .total_cmp(&b.at.truncate().dot(axis))
        });
        let (head, tail) = (run[0], run[run.len() - 1]);
        run.insert(
            0,
            Lip {
                at: head.at - (axis * head.half * RUN_END).extend(0.0),
                ..head
            },
        );
        run.push(Lip {
            at: tail.at + (axis * tail.half * RUN_END).extend(0.0),
            ..tail
        });
        runs.push(run);
    }
    runs
}

/// How the falls are heard from somewhere ([`heard`]): how loud (0 to 1), where they lie (-1 at
/// the left to 1 at the right) and how near the nearest stands (0 far off to 1 at its foot).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Heard {
    pub level: f32,
    pub pan: f32,
    pub near: f32,
}

/// A fall is heard at half its loudness this far off, metres, and not at all past `HEAR_FAR`; one
/// of `HEAR_SIZE` square metres of falling water (its width by its drop) is as loud as any; and
/// within `HEAR_NEAR` its spray and churn are heard too.
const HEAR_HALF: f32 = 25.0;
const HEAR_FAR: f32 = 400.0;
const HEAR_SIZE: f32 = 1800.0;
const HEAR_NEAR: f32 = 70.0;

/// How the falls over `brinks`, and those of retail's emitters (`loud`), are heard from `eye`,
/// whose right hand lies toward `right`: each by its size and how far its water (from its lip
/// down its drop) is, their loudness added as sound adds.
#[must_use]
pub fn heard(brinks: &[crate::land::Brink], loud: &[Loud], eye: Vec3, right: Vec2) -> Heard {
    let (mut power, mut side, mut near) = (0.0f32, 0.0f32, 0.0f32);
    let falls = brinks
        .iter()
        .map(|b| (&b.line[..], b.level, b.drop, b.length()))
        .chain(loud.iter().map(|l| {
            let length = l.line.windows(2).map(|p| p[0].distance(p[1])).sum();
            (&l.line[..], l.level, l.drop, length)
        }));
    for (line, level, drop, length) in falls {
        let Some((to, d)) = line
            .windows(2)
            .map(|l| {
                let along = l[1] - l[0];
                let t = ((eye.truncate() - l[0]).dot(along) / along.length_squared().max(1e-6))
                    .clamp(0.0, 1.0);
                let to = l[0] + along * t - eye.truncate();
                let up = eye.z - eye.z.clamp(level - drop, level);
                (to, (to.length_squared() + up * up).sqrt())
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
        else {
            continue;
        };
        if d >= HEAR_FAR {
            continue;
        }
        let size = (length * drop / HEAR_SIZE).clamp(0.02, 1.0);
        let fade = 1.0 - ((d - HEAR_FAR * 0.6) / (HEAR_FAR * 0.4)).clamp(0.0, 1.0);
        let loud = size.sqrt() * HEAR_HALF / (HEAR_HALF + d) * fade;
        power += loud * loud;
        side += loud * loud * to.normalize_or_zero().dot(right);
        near = near.max(1.0 - d / HEAR_NEAR);
    }
    Heard {
        level: power.sqrt().min(1.0),
        pan: if power > 0.0 { side / power } else { 0.0 },
        near,
    }
}

/// How strongly the sun makes a rainbow in the falls' spray: only on a clear or sunny day with
/// nothing falling (`wet`, the rain's or the snow's share), fading out as the sun sets and by night.
#[must_use]
pub fn bow_of(light: &crate::sky::SkyLight, wet: f32) -> f32 {
    let clear = matches!(
        light.weather,
        crate::sky::Weather::Clear | crate::sky::Weather::Sunny
    );
    let s = |lo: f32, hi: f32, x: f32| {
        let t = ((x - lo) / (hi - lo)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    f32::from(u8::from(clear))
        * s(0.5, 0.9, light.daylight)
        * s(0.02, 0.12, light.sun_dir.z)
        * (1.0 - wet.clamp(0.0, 1.0))
}

/// A stretch of a fall drawn as one sheet: its lips side by side, each one's path (where it ends
/// and whether it starts in a pool), its rows down the fall, and its sheets' flags ([`CHURNED`],
/// [`MODELLED`]).
type Stretch = (Vec<Lip>, Vec<Walked>, Vec<Vec<(Vec3, f32, f32)>>, u32);

/// The stretches of `runs`: each run's lips walked down the land, parted into the falls of its
/// cascade, and split where a lip's water never falls.
fn stretches_of(
    runs: Vec<Vec<Lip>>,
    paths: &mut Paths,
    ground: Ground,
    painted: Painted,
) -> Vec<Stretch> {
    // Each run split where its lips' water never falls (it slides off along the top or down a
    // slope), so no sheet twists out flat to them: each stretch that falls its own run.
    let falls = |r: &Vec<(Vec3, f32, f32)>| r[0].0.z - r[ROWS].0.z > LAND_STEP;
    let mut stretches: Vec<Stretch> = Vec::new();
    for run in runs {
        let walked: Vec<Vec<Walked>> = run
            .iter()
            .map(|l| vec![paths.of(l, ground, painted)])
            .collect();
        // Each fall of a cascade its own run of lips: those side by side that have it, leaving
        // the land within `TEAR` of one another in height.
        let most = walked.iter().map(Vec::len).max().unwrap_or(0);
        let mut parts: Vec<(Vec<Lip>, Vec<Walked>, u32)> = Vec::new();
        for stage in 0..most {
            let off = |k: usize| {
                let p = &walked[k][stage].0;
                p.iter().find(|p| p.1 >= 0.0).map_or(p[0].0, |p| p.0)
            };
            let mut k = 0;
            while k < run.len() {
                if walked[k].len() <= stage {
                    k += 1;
                    continue;
                }
                let start = k;
                k += 1;
                while k < run.len()
                    && walked[k].len() > stage
                    && (stage == 0 || (off(k).z - off(k - 1).z).abs() <= TEAR)
                {
                    k += 1;
                }
                parts.push((
                    (start..k)
                        .map(|i| Lip {
                            at: if stage == 0 { run[i].at } else { off(i) },
                            dir: if stage == 0 { run[i].dir } else { run[i].then },
                            ..run[i]
                        })
                        .collect(),
                    (start..k).map(|i| walked[i][stage].clone()).collect(),
                    if stage > 0 { CHURNED } else { 0 },
                ));
            }
        }
        for (run, walked, churned) in parts {
            let ends = |pick: fn(f32, f32) -> f32, of: fn(&Walked) -> f32, start: f32| {
                walked.iter().map(of).fold(start, pick)
            };
            let from = ends(f32::min, |p| p.0[0].1, f32::MAX);
            let to = ends(f32::max, |p| p.0[p.0.len() - 1].1, f32::MIN);
            let laid: Vec<Vec<(Vec3, f32, f32)>> =
                walked.iter().map(|p| rows_of(&p.0, from, to)).collect();
            let mut k = 0;
            while k < run.len() {
                if !falls(&laid[k]) {
                    k += 1;
                    continue;
                }
                let start = k;
                k += 1;
                while k < run.len() && falls(&laid[k]) {
                    k += 1;
                }
                if k - start >= 2 {
                    stretches.push((
                        run[start..k].to_vec(),
                        walked[start..k].to_vec(),
                        laid[start..k].to_vec(),
                        churned,
                    ));
                }
            }
        }
    }
    stretches
}

/// A place's falls modelled ahead of time (the art pack's `[[fall]]`): its sheets as they were
/// worked out on retail's land, in world metres (a landblock 192 across, east then north). Where
/// one stands, the land's own falls and retail's emitters are left out and Landscape Smoothing
/// leaves the ground as retail has it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FallModel {
    /// The landblocks it stands for, east then north.
    pub blocks: Vec<(u8, u8)>,
    /// The land it was made on: each block's 81 heights (`x * 9 + y`), metres. It is drawn on no
    /// other.
    pub heights: Vec<f32>,
    pub sheets: Vec<Sheet>,
}

/// One sheet of a [`FallModel`]: a fall, or one drop of a cascade.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Sheet {
    /// Whether its water has fallen before.
    pub churned: bool,
    /// Its pool's look ([`crate::water::WaterTable`]'s index).
    pub look: u8,
    pub columns: Vec<Column>,
}

/// One lip of a [`Sheet`] and its water's rows down the fall.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Column {
    pub at: Vec3,
    pub dir: Vec2,
    pub half: f32,
    /// Whether it ends in water, and whether it starts in a pool.
    pub into_water: bool,
    pub from_pool: bool,
    /// Where its water first rests on a shelf of its cascade, when it falls on from there.
    pub shelf: Option<Vec3>,
    /// Where, seconds past the lip, and its share of its fall: `ROWS + 1` of them.
    pub rows: Vec<(Vec3, f32, f32)>,
}

/// A baked model's lips stand this close, metres, and its water runs this far over the land: the
/// land under it is retail's own, with nothing smoothed up through it.
const MODEL_GAP: f32 = 1.5;
const MODEL_LIFT: f32 = 0.5;
/// How far round a model's sheets the ground is kept as retail has it, metres.
const MODEL_PIN: f32 = 12.0;
const MODEL_MAGIC: &[u8; 4] = b"PFAL";
const MODEL_FORMAT: u32 = 2;

impl FallModel {
    /// The falls of `land` in `blocks`, worked out on retail's land.
    #[must_use]
    pub fn bake(land: &crate::land::LandField, blocks: &[(u8, u8)]) -> Self {
        Self::bake_at(land, blocks, MODEL_GAP, MODEL_LIFT)
    }

    /// The same as the frame works them out where no model holds the land: its pieces are the
    /// most that land's own falls make ([`RUNTIME_FALLS`]).
    #[must_use]
    pub fn bake_as_drawn(land: &crate::land::LandField, blocks: &[(u8, u8)]) -> Self {
        Self::bake_at(land, blocks, LIP_GAP, SLIDE_LIFT)
    }

    fn bake_at(land: &crate::land::LandField, blocks: &[(u8, u8)], gap: f32, lift: f32) -> Self {
        #[allow(clippy::cast_precision_loss)] // vertex counts
        let world = Vec2::new(land.first.0 as f32, land.first.1 as f32) * 24.0 - land.origin;
        let held = |p: Vec2| {
            let b = ((p + world) / 192.0).floor();
            blocks
                .iter()
                .any(|&(x, y)| (f32::from(x), f32::from(y)) == (b.x, b.y))
        };
        let runs: Vec<Vec<Lip>> = land
            .brinks
            .iter()
            .filter(|b| held(b.along(b.length() * 0.5).0))
            .filter_map(|b| brink_run(b, gap, lift))
            .collect();
        let ground = |p: Vec2| Some((land.height_at(p)?, land.pool_at(p)));
        let painted =
            |p: Vec2| land.fall_ground_at(p) || land.water_at(p).is_some_and(|w| w.1 > 0.5);
        let sheets = stretches_of(runs, &mut Paths::default(), &ground, &painted)
            .into_iter()
            .map(|(run, walked, rows, flags)| Sheet {
                churned: flags & CHURNED != 0,
                look: run[0].look,
                columns: run
                    .iter()
                    .zip(&walked)
                    .zip(rows)
                    .map(|((lip, w), rows)| Column {
                        at: lip.at + world.extend(0.0),
                        dir: lip.dir,
                        half: lip.half,
                        into_water: w.1 == Landing::Water,
                        from_pool: w.2,
                        shelf: shelf_of(w).map(|p| p + world.extend(0.0)),
                        rows: rows
                            .into_iter()
                            .map(|(p, t, share)| (p + world.extend(0.0), t, share))
                            .collect(),
                    })
                    .collect(),
            })
            .collect();
        let mut heights = Vec::with_capacity(blocks.len() * 81);
        for &(bx, by) in blocks {
            for x in 0..9 {
                for y in 0..9 {
                    let i = land.index(i32::from(bx) * 8 + x, i32::from(by) * 8 + y);
                    heights.push(i.map_or(f32::NAN, |i| land.height[i]));
                }
            }
        }
        Self {
            blocks: blocks.to_vec(),
            heights,
            sheets,
        }
    }

    /// The most pieces its sheets make in a frame, all of them drawn at once and none culled:
    /// two for each whole stretch of a row (its face and its back), a half round at each open
    /// end of a row, and the foam and the mist along each stretch's foot and shelf.
    #[must_use]
    pub fn pieces(&self) -> usize {
        self.sheets
            .iter()
            .filter(|s| s.columns.len() >= 2)
            .map(|s| {
                let rows: Vec<Vec<(Vec3, f32, f32)>> =
                    s.columns.iter().map(|c| c.rows.clone()).collect();
                let cascade: Vec<bool> = s.columns.iter().map(|c| c.shelf.is_some()).collect();
                let whole = whole_rows(&rows, &cascade);
                let n = s.columns.len();
                let quads = whole.iter().flatten().filter(|w| **w).count() * 2;
                let ends: usize = (0..n)
                    .map(|k| {
                        (0..ROWS)
                            .map(|r| {
                                usize::from(k + 1 == n || !whole[k][r])
                                    + usize::from(k == 0 || !whole[k - 1][r])
                            })
                            .sum::<usize>()
                    })
                    .sum::<usize>()
                    * END_STEPS;
                // A stretch's foam, and a bank, two puffs of mist and two of haze at its foot
                // and again at its shelf.
                quads + ends + (n - 1) * (1 + 2 * 5)
            })
            .sum()
    }

    /// Whether `land` is the land it was made on, where `land` holds its blocks: every height
    /// the same.
    #[must_use]
    pub fn fits(&self, land: &crate::land::LandField) -> bool {
        let mut any = false;
        for (k, &(bx, by)) in self.blocks.iter().enumerate() {
            for x in 0..9 {
                for y in 0..9 {
                    #[allow(clippy::cast_sign_loss)] // 0..9
                    let h = self.heights.get(k * 81 + (x * 9 + y) as usize);
                    let i = land.index(i32::from(bx) * 8 + x, i32::from(by) * 8 + y);
                    if let (Some(h), Some(i)) = (h, i) {
                        if (land.height[i] - h).abs() > 0.01 {
                            return false;
                        }
                        any = true;
                    }
                }
            }
        }
        any
    }

    /// The ground it keeps as retail has it: each sheet's rectangle and [`MODEL_PIN`] round it.
    #[must_use]
    pub fn pins(&self) -> Vec<pyreal_terrain::land::drawn::Pin> {
        self.sheets
            .iter()
            .filter_map(|s| {
                let points = s
                    .columns
                    .iter()
                    .flat_map(|c| c.rows.iter().map(|r| r.0.truncate()));
                let (lo, hi) = points.fold(
                    (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)),
                    |(lo, hi), p| (lo.min(p), hi.max(p)),
                );
                (lo.x <= hi.x).then_some(pyreal_terrain::land::drawn::Pin {
                    x: (lo.x + hi.x) * 0.5,
                    y: (lo.y + hi.y) * 0.5,
                    half: ((hi.x - lo.x) * 0.5, (hi.y - lo.y) * 0.5),
                    axis: (1.0, 0.0),
                    margin: MODEL_PIN,
                })
            })
            .collect()
    }

    /// Its bytes, as the pack keeps it.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut out = MODEL_MAGIC.to_vec();
        #[allow(clippy::cast_possible_truncation)] // far under 2^32 of anything
        let count = |n: usize| (n as u32).to_le_bytes();
        let floats = |out: &mut Vec<u8>, v: &[f32]| {
            for f in v {
                out.extend_from_slice(&f.to_le_bytes());
            }
        };
        out.extend_from_slice(&MODEL_FORMAT.to_le_bytes());
        out.extend_from_slice(&count(self.blocks.len()));
        for &(x, y) in &self.blocks {
            out.extend_from_slice(&[x, y]);
        }
        floats(&mut out, &self.heights);
        out.extend_from_slice(&count(self.sheets.len()));
        for s in &self.sheets {
            out.extend_from_slice(&[u8::from(s.churned), s.look]);
            out.extend_from_slice(&count(s.columns.len()));
            for c in &s.columns {
                floats(
                    &mut out,
                    &[c.at.x, c.at.y, c.at.z, c.dir.x, c.dir.y, c.half],
                );
                out.extend_from_slice(&[
                    u8::from(c.into_water),
                    u8::from(c.from_pool),
                    u8::from(c.shelf.is_some()),
                ]);
                floats(&mut out, &c.shelf.unwrap_or(Vec3::ZERO).to_array());
                for r in &c.rows {
                    floats(&mut out, &[r.0.x, r.0.y, r.0.z, r.1, r.2]);
                }
            }
        }
        out
    }

    /// The model `bytes` hold, or none where they are not one of this format.
    #[must_use]
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        struct Read<'a>(&'a [u8]);
        impl Read<'_> {
            fn take(&mut self, n: usize) -> Option<&[u8]> {
                let (a, b) = self.0.split_at_checked(n)?;
                self.0 = b;
                Some(a)
            }
            fn count(&mut self) -> Option<usize> {
                let n = u32::from_le_bytes(self.take(4)?.try_into().ok()?) as usize;
                (n <= self.0.len()).then_some(n)
            }
            fn float(&mut self) -> Option<f32> {
                Some(f32::from_le_bytes(self.take(4)?.try_into().ok()?))
            }
        }
        let mut r = Read(bytes);
        if r.take(4)? != MODEL_MAGIC || r.count()? != MODEL_FORMAT as usize {
            return None;
        }
        let blocks: Vec<(u8, u8)> = (0..r.count()?)
            .map(|_| r.take(2).map(|b| (b[0], b[1])))
            .collect::<Option<_>>()?;
        let heights = (0..blocks.len() * 81)
            .map(|_| r.float())
            .collect::<Option<_>>()?;
        let mut sheets = Vec::new();
        for _ in 0..r.count()? {
            let head = r.take(2)?;
            let (churned, look) = (head[0] != 0, head[1]);
            let mut columns = Vec::new();
            for _ in 0..r.count()? {
                let at = Vec3::new(r.float()?, r.float()?, r.float()?);
                let dir = Vec2::new(r.float()?, r.float()?);
                let half = r.float()?;
                let ends = r.take(3)?;
                let (into_water, from_pool, cascade) = (ends[0] != 0, ends[1] != 0, ends[2] != 0);
                let shelf = Vec3::new(r.float()?, r.float()?, r.float()?);
                let rows = (0..=ROWS)
                    .map(|_| {
                        Some((
                            Vec3::new(r.float()?, r.float()?, r.float()?),
                            r.float()?,
                            r.float()?,
                        ))
                    })
                    .collect::<Option<_>>()?;
                columns.push(Column {
                    at,
                    dir,
                    half,
                    into_water,
                    from_pool,
                    shelf: cascade.then_some(shelf),
                    rows,
                });
            }
            sheets.push(Sheet {
                churned,
                look,
                columns,
            });
        }
        Some(Self {
            blocks,
            heights,
            sheets,
        })
    }
}

/// A [`FallModel`] where the frame's land lies: `offset` from world metres to render space.
#[derive(Debug, Clone, Copy)]
pub struct Placed<'a> {
    pub model: &'a FallModel,
    pub offset: Vec2,
}

impl Placed<'_> {
    /// Whether render-space `p` lies in one of its landblocks.
    fn holds(&self, p: Vec2) -> bool {
        let b = ((p - self.offset) / 192.0).floor();
        self.model
            .blocks
            .iter()
            .any(|&(x, y)| (f32::from(x), f32::from(y)) == (b.x, b.y))
    }

    /// Its sheets within the falls' `reach` of `eye`, as the frame draws a stretch.
    fn stretches(&self, eye: Vec3, reach: f32) -> impl Iterator<Item = Stretch> + '_ {
        let looks = crate::water::WaterTable::default().looks;
        let offset = self.offset.extend(0.0);
        self.model
            .sheets
            .iter()
            .filter(move |s| {
                s.columns.len() >= 2
                    && s.columns
                        .iter()
                        .any(|c| (c.at + offset).distance(eye) <= reach + 100.0)
            })
            .map(move |s| {
                let water = pack_water(&looks[usize::from(s.look).min(looks.len() - 1)]);
                let lips = s
                    .columns
                    .iter()
                    .map(|c| Lip {
                        at: c.at + offset,
                        dir: c.dir,
                        speed: BRINK_SPEED,
                        rise: BRINK_RISE,
                        pull: BRINK_PULL,
                        life: BRINK_LIFE,
                        half: c.half,
                        cell: 0,
                        water,
                        head: 0.0,
                        lift: MODEL_LIFT,
                        look: s.look,
                        then: c.dir,
                    })
                    .collect();
                let walked = s
                    .columns
                    .iter()
                    .map(|c| {
                        let end = if c.into_water {
                            Landing::Water
                        } else {
                            Landing::Ground
                        };
                        // Its shelf, as a path that rests there and falls on.
                        match c.shelf {
                            Some(p) => (
                                vec![(p + offset, 0.0), (p + offset, 0.0)],
                                end,
                                c.from_pool,
                                vec![true, false],
                            ),
                            None => (Vec::new(), end, c.from_pool, Vec::new()),
                        }
                    })
                    .collect();
                let rows = s
                    .columns
                    .iter()
                    .map(|c| c.rows.iter().map(|r| (r.0 + offset, r.1, r.2)).collect())
                    .collect();
                (
                    lips,
                    walked,
                    rows,
                    MODELLED | if s.churned { CHURNED } else { 0 },
                )
            })
    }
}

/// A frame's pieces, far to near: as `falls.wgsl` reads them, and each one's distance from the
/// eye, by which the renderer draws them among the other translucent draws.
#[derive(Debug, Default)]
pub struct Framed {
    pub bytes: Vec<u8>,
    pub distances: Vec<f32>,
    /// The falls made of retail's emitters, which no brink of the land stands for ([`heard`]).
    pub loud: Vec<Loud>,
}

/// A fall heard that no brink of the land stands for: its lips along its edge, their height and
/// how far its water drops, metres.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Loud {
    pub line: Vec<Vec2>,
    pub level: f32,
    pub drop: f32,
}

impl Loud {
    /// A stretch's, from its lips and where their water lands.
    fn of(run: &[Lip], rows: &[Vec<(Vec3, f32, f32)>]) -> Self {
        let level = run.iter().map(|l| l.at.z).fold(f32::MIN, f32::max);
        let foot = rows.iter().map(|r| r[ROWS].0.z).fold(f32::MAX, f32::min);
        Self {
            line: run.iter().map(|l| l.at.truncate()).collect(),
            level,
            drop: (level - foot).max(0.0),
        }
    }
}

/// The waterfalls' pieces seen from `eye` inside `planes` (their cells' rectangles not empty, as
/// `seen` says): the foam, the sheets' rows and the mist, far to near. `ground` is the land's
/// height at a place (the water's where it is water) and whether it is water, where known;
/// `paths` keeps the paths walked; `bow` how strongly the sun makes a rainbow in the spray
/// ([`bow_of`]).
#[must_use]
#[allow(clippy::too_many_lines, clippy::too_many_arguments)] // one pass from lips to pieces
pub fn frame_falls(
    paths: &mut Paths,
    particles: &Particles,
    eye: Vec3,
    planes: &[Vec4],
    seen: impl Fn(u32) -> bool,
    ground: Ground,
    painted: Painted,
    brinks: &[crate::land::Brink],
    models: &[Placed<'_>],
    bow: f32,
    room: usize,
) -> Framed {
    if !particles.falls {
        return Framed::default();
    }
    // As far as a degrade level made for FALL_REACH reaches: its distance and the degrade's own
    // allowance, so a model's curtain from there on takes over where the water ends.
    let scale = particles.fall_scale;
    let allowance = pyreal_animation::parts::DegradeSettings::default().degrade_distance;
    #[allow(clippy::cast_possible_truncation)] // a wrapped clock
    let now = Now {
        clock: (particles.clock % CLOCK_WRAP) as f32,
        bow,
        fall: (FALL_REACH + allowance) * scale,
        mist: MIST_REACH * scale,
    };
    // The land says where water falls: off each stretch of a pool's edge onto painted water below
    // it. Retail's emitters only hint that a fall is near, so theirs are kept where the land
    // names none (indoors, or by no pool).
    let (mut lips, mists) = lips_of(particles, eye, now.fall, seen);
    let modelled = |p: Vec2| models.iter().any(|m| m.holds(p));
    lips.retain(|l| !modelled(l.at.truncate()) && !brinks.iter().any(|b| beside(b, l.at)));
    let mut runs = runs_of(lips);
    runs.extend(
        brinks
            .iter()
            .filter(|b| near(b, eye, now.fall) && !modelled(b.along(b.length() * 0.5).0))
            .filter_map(|b| brink_run(b, LIP_GAP, SLIDE_LIFT)),
    );
    let (mut sheets, mut foam, mut mist) = (Vec::new(), Vec::new(), Vec::new());
    let mut bank_pieces = Vec::new();
    let mut landed: Vec<Vec3> = Vec::new();
    let mut stretches = stretches_of(runs, paths, ground, painted);
    // An emitter's lip looks back for its pool; a brink's stands on it.
    let loud = stretches
        .iter()
        .filter(|s| s.0[0].head > 0.0)
        .map(|s| Loud::of(&s.0, &s.2))
        .collect();
    stretches.extend(models.iter().flat_map(|m| m.stretches(eye, now.fall)));
    lay(
        stretches,
        eye,
        planes,
        now,
        (
            &mut sheets,
            &mut foam,
            &mut mist,
            &mut bank_pieces,
            &mut landed,
        ),
    );
    // A mist emitter with no water landing near it keeps its puffs, but for those a model
    // stands in for.
    for (at, cell) in mists {
        if modelled(at.truncate())
            || landed.iter().any(|p| p.distance(at) < MIST_ALONE)
            || at.distance(eye) > now.mist
            || !sees(planes, at, MIST_ALONE_SIZE * 3.0)
        {
            continue;
        }
        let seed = (at.x * 0.37 + at.y * 0.61).rem_euclid(97.0);
        for (kind, wide) in [(MIST, 1.0), (HAZE, HAZE_WIDE)] {
            let radius = MIST_ALONE_SIZE * wide;
            for apart in [0.0, PUFF_APART] {
                mist.push((
                    at.distance(eye),
                    piece(
                        [
                            at.extend(radius).to_array(),
                            [0.0; 4],
                            [0.0, 1.0, 0.0, 0.0],
                            [0.0; 4],
                            [0.0; 4],
                            [0.0, radius, seed + wide * 13.7 + apart, 0.0],
                        ],
                        kind,
                        if cell != 0 { INDOOR } else { 0 },
                        now,
                    ),
                ));
            }
        }
    }
    mist.extend(bank_pieces);
    Framed {
        loud,
        ..far_to_near(foam, sheets, mist, room)
    }
}

/// The middle of a run's water: halfway across what its rows cover, and halfway down from its
/// lips to where it lands.
fn middle_of(rows: &[Vec<(Vec3, f32, f32)>]) -> Vec3 {
    let (lo, hi) = rows
        .iter()
        .flatten()
        .fold((Vec3::MAX, Vec3::MIN), |(lo, hi), r| {
            (lo.min(r.0), hi.max(r.0))
        });
    (lo + hi) * 0.5
}

/// A frame's pieces by kind, with where its water landed.
type Laid<'a> = (
    &'a mut Vec<(f32, [u8; PIECE])>,
    &'a mut Vec<(f32, [u8; PIECE])>,
    &'a mut Vec<(f32, [u8; PIECE])>,
    &'a mut Vec<(f32, [u8; PIECE])>,
    &'a mut Vec<Vec3>,
);

/// Lays `stretches` as pieces seen from `eye` inside `planes`: their sheets, foam, mist and banks
/// of mist, and where each landed.
#[allow(clippy::too_many_lines)] // one pass from stretches to pieces
fn lay(stretches: Vec<Stretch>, eye: Vec3, planes: &[Vec4], now: Now, laid: Laid<'_>) {
    let (sheets, foam, mist, mut bank_pieces, landed) = laid;
    let mut mist = mist;
    for (run, paths, rows, churned) in stretches {
        // The run is drawn whole while its water's middle is within reach, as a model's curtain
        // of the same fall is measured from its own centre: the two hand over at one distance.
        if middle_of(&rows).distance(eye) > now.fall {
            continue;
        }
        let mut u = vec![0.0f32];
        for w in run.windows(2) {
            u.push(u[u.len() - 1] + w[0].at.distance(w[1].at));
        }
        let length = u[u.len() - 1];
        // Each stretch of the run its bank of mist lies unbroken along (from, to): it frays at
        // both ends where a step between landings breaks it, not only at the run's.
        let laid: Vec<bool> = (0..run.len() - 1)
            .map(|k| {
                paths[k].1 != Landing::Unknown
                    && paths[k + 1].1 != Landing::Unknown
                    && (rows[k][ROWS].0.z - rows[k + 1][ROWS].0.z).abs() <= LAND_STEP
            })
            .collect();
        let mut stretch = vec![(0.0f32, length); laid.len()];
        let mut k = 0;
        while k < laid.len() {
            let start = k;
            while k + 1 < laid.len() && laid[k] == laid[k + 1] {
                k += 1;
            }
            for s in &mut stretch[start..=k] {
                *s = (u[start], u[k + 1]);
            }
            k += 1;
        }
        let head = run[0];
        let seed = (head.at.x * 0.37 + head.at.y * 0.61).rem_euclid(97.0);
        let flags = if head.cell != 0 { INDOOR } else { 0 } | churned;
        // The water a slab `THICK` deep: its back `THICK` behind its face, square to its path,
        // and each end of the run closed by a half round from face to back.
        let facing: Vec<Vec<Vec3>> = run
            .iter()
            .zip(&rows)
            .map(|(lip, r)| faces(r, lip.dir))
            .collect();
        let backs: Vec<Vec<(Vec3, f32, f32)>> = rows
            .iter()
            .zip(&facing)
            .map(|(r, f)| behind(r, f))
            .collect();
        // The sheet between two lips is whole down the rows their water keeps together, and torn
        // open below where it parts (one lands on a shelf, the next falls on past it): each side
        // of a tear closed by its own half round, as the run's ends are.
        let cascade: Vec<bool> = paths.iter().map(|w| shelf_of(w).is_some()).collect();
        let whole = whole_rows(&rows, &cascade);
        let axis = (run[run.len() - 1].at - run[0].at)
            .truncate()
            .normalize_or(Vec2::ZERO);
        for k in 0..run.len() {
            for sign in [-1.0f32, 1.0] {
                let open = |r: usize| {
                    if sign > 0.0 {
                        k + 1 == run.len() || !whole[k][r]
                    } else {
                        k == 0 || !whole[k - 1][r]
                    }
                };
                if !(0..ROWS).any(open) {
                    continue;
                }
                let lip = run[k];
                let outward = axis * sign;
                let pooled =
                    CAP | lip.water.1 << 8 | if paths[k].2 { flags | FROM_POOL } else { flags };
                let at_u = u[k];
                let rounds: Vec<[(Vec3, Vec3); END_STEPS + 1]> = rows[k]
                    .iter()
                    .zip(&backs[k])
                    .map(|(f, b)| end_round(f.0, b.0, outward))
                    .collect();
                for r in (0..ROWS).filter(|&r| open(r)) {
                    let (top, low) = (rows[k][r], rows[k][r + 1]);
                    for j in 0..END_STEPS {
                        let ((a, na), (b, nb)) = (rounds[r][j], rounds[r][j + 1]);
                        let ((c, nc), (d, nd)) = (rounds[r + 1][j], rounds[r + 1][j + 1]);
                        // Its water's ropes run on round it.
                        #[allow(clippy::cast_precision_loss)] // a few steps
                        let (ua, ub) = (
                            at_u + sign * END_ROPE_STEP * j as f32,
                            at_u + sign * END_ROPE_STEP * (j + 1) as f32,
                        );
                        let centre = (a + b + c + d) * 0.25;
                        let reach = a.distance(d).max(b.distance(c));
                        if !sees(planes, centre, reach) {
                            continue;
                        }
                        sheets.push((
                            centre.distance(eye),
                            piece(
                                [
                                    a.extend(ua).to_array(),
                                    b.extend(ub).to_array(),
                                    c.extend(low.1).to_array(),
                                    d.extend(low.1).to_array(),
                                    [top.1, pack_facing(nc, nd), top.2, low.2],
                                    #[allow(clippy::cast_precision_loss)] // 24 bits, exact
                                    [length, lip.water.0 as f32, seed, pack_facing(na, nb)],
                                ],
                                SHEET,
                                pooled,
                                now,
                            ),
                        ));
                    }
                }
            }
        }
        for k in 0..run.len() - 1 {
            let (a, b) = (run[k], run[k + 1]);
            let (ra, rb) = (&rows[k], &rows[k + 1]);
            let half = mid(a.half, b.half);
            let pooled = SMOOTH
                | a.water.1 << 8
                | if paths[k].2 && paths[k + 1].2 {
                    flags | FROM_POOL
                } else {
                    flags
                };
            for (ra, rb) in [(ra, rb), (&backs[k], &backs[k + 1])] {
                for r in (0..ROWS).filter(|&r| whole[k][r]) {
                    let centre = (ra[r].0 + rb[r].0 + ra[r + 1].0 + rb[r + 1].0) * 0.25;
                    let reach = ra[r]
                        .0
                        .distance(rb[r + 1].0)
                        .max(rb[r].0.distance(ra[r + 1].0));
                    if !sees(planes, centre, reach) {
                        continue;
                    }
                    sheets.push((
                        centre.distance(eye),
                        piece(
                            [
                                ra[r].0.extend(u[k]).to_array(),
                                rb[r].0.extend(u[k + 1]).to_array(),
                                ra[r + 1].0.extend(ra[r + 1].1).to_array(),
                                rb[r + 1].0.extend(rb[r + 1].1).to_array(),
                                [
                                    ra[r].1,
                                    rb[r].1,
                                    mid(ra[r].2, rb[r].2),
                                    mid(ra[r + 1].2, rb[r + 1].2),
                                ],
                                #[allow(clippy::cast_precision_loss)] // 24 bits, exact
                                [
                                    length,
                                    a.water.0 as f32,
                                    seed,
                                    pack_facing(
                                        (facing[k][r] + facing[k + 1][r]).normalize_or(Vec3::Z),
                                        (facing[k][r + 1] + facing[k + 1][r + 1])
                                            .normalize_or(Vec3::Z),
                                    ),
                                ],
                            ],
                            SHEET,
                            pooled,
                            now,
                        ),
                    ));
                }
            }
            let (ea, eb) = (paths[k].1, paths[k + 1].1);
            let (pa, pb) = (ra[ROWS].0, rb[ROWS].0);
            if ea != Landing::Unknown && eb != Landing::Unknown {
                landed.push(pa);
            }
            let reach = half * FOAM_REACH;
            let middle = (pa + pb) * 0.5;
            if ea == Landing::Water
                && eb == Landing::Water
                && (pa.z - pb.z).abs() <= LAND_STEP
                && sees(planes, middle, reach + pa.distance(pb))
            {
                foam.push((
                    middle.distance(eye),
                    piece(
                        [
                            pa.extend(u[k]).to_array(),
                            pb.extend(u[k + 1]).to_array(),
                            [a.dir.x, a.dir.y, 0.0, 0.0],
                            [b.dir.x, b.dir.y, 0.0, 0.0],
                            [0.0; 4],
                            [length, reach, seed, 0.0],
                        ],
                        FOAM,
                        flags,
                        now,
                    ),
                ));
            }
            // Mist along a line the water meets: where it lands, and where the first part of a
            // cascade hits its shelf.
            let mut misted = |pa: Vec3, pb: Vec3| {
                let (banks, puffs) = (&mut bank_pieces, &mut mist);
                // A low bank of mist all along where it lands, over the line the water meets.
                // Each end by its own lip, so the banks of a run meet.
                let ((ba, ha), (bb, hb)) = (bank_end(pa, &a), bank_end(pb, &b));
                let bank = (ba + bb) * 0.5;
                if bank.distance(eye) <= now.mist
                    && sees(planes, bank, ba.distance(bb) + ha.max(hb) * 2.0)
                {
                    let (from, to) = stretch[k];
                    banks.push((
                        bank.distance(eye),
                        piece(
                            [
                                ba.extend(u[k] - from).to_array(),
                                bb.extend(u[k + 1] - from).to_array(),
                                [a.dir.x, a.dir.y, ha, 0.0],
                                [b.dir.x, b.dir.y, hb, 0.0],
                                [0.0; 4],
                                [to - from, half, seed + from, 0.0],
                            ],
                            BANK,
                            flags,
                            now,
                        ),
                    ));
                }
                // Its mist: a spot each `MIST_SPACING` along where the run lands, two puffs at each,
                // half a life apart, so it never thins; and its haze over that, a spot each
                // `HAZE_SPACING`, each `HAZE_WIDE` times as wide and far-spread, which carries the bow.
                for (kind, spacing, wide) in
                    [(MIST, MIST_SPACING, 1.0), (HAZE, HAZE_SPACING, HAZE_WIDE)]
                {
                    // The spot this stretch of the run holds: where its way along crosses a spacing.
                    let mark = (u[k + 1] / spacing).floor() * spacing;
                    if mark < u[k] && k > 0 {
                        continue;
                    }
                    let s = ((mark - u[k]) / (u[k + 1] - u[k]).max(1e-4)).clamp(0.0, 1.0);
                    let radius = half * MIST_SIZE * wide;
                    let at = pa.lerp(pb, s);
                    if at.distance(eye) > now.mist || !sees(planes, at, radius * 3.0) {
                        continue;
                    }
                    let dir = a.dir.lerp(b.dir, s).normalize_or(a.dir);
                    for apart in [0.0, PUFF_APART] {
                        puffs.push((
                            at.distance(eye),
                            piece(
                                [
                                    at.extend(radius).to_array(),
                                    [0.0; 4],
                                    [dir.x, dir.y, 0.0, 0.0],
                                    [0.0; 4],
                                    [0.0; 4],
                                    [0.0, radius, seed + mark + wide * 13.7 + apart, 0.0],
                                ],
                                kind,
                                flags,
                                now,
                            ),
                        ));
                    }
                }
            };
            if let (Some(ma), Some(mb)) = (shelf_of(&paths[k]), shelf_of(&paths[k + 1])) {
                misted(ma, mb);
            }
            let (ea, eb) = (paths[k].1, paths[k + 1].1);
            if ea == Landing::Unknown || eb == Landing::Unknown {
                continue;
            }
            let (pa, pb) = (ra[ROWS].0, rb[ROWS].0);
            if (pa.z - pb.z).abs() <= LAND_STEP {
                misted(pa, pb);
            }
        }
    }
}

/// The pieces `model` makes with every sheet of it drawn whole, none culled: what a frame can
/// make of it at most. Never over [`FallModel::pieces`].
#[must_use]
pub fn drawn_at_once(model: &FallModel) -> usize {
    let now = Now::PLAIN;
    model
        .sheets
        .iter()
        .map(|s| {
            // Each sheet seen from its own middle, so none of it is out of reach.
            let one = FallModel {
                blocks: Vec::new(),
                heights: Vec::new(),
                sheets: vec![s.clone()],
            };
            let eye = s
                .columns
                .get(s.columns.len() / 2)
                .map_or(Vec3::ZERO, |c| c.at);
            let placed = Placed {
                model: &one,
                offset: Vec2::ZERO,
            };
            let (mut sheets, mut foam, mut mist) = (Vec::new(), Vec::new(), Vec::new());
            let (mut banks, mut landed) = (Vec::new(), Vec::new());
            lay(
                placed.stretches(eye, now.fall).collect(),
                eye,
                &[],
                now,
                (&mut sheets, &mut foam, &mut mist, &mut banks, &mut landed),
            );
            sheets.len() + foam.len() + mist.len() + banks.len()
        })
        .sum()
}

/// The foam, sheets and mist as one list far to near, so the pieces sort in among the other
/// translucent draws; at one distance foam goes under its sheet and mist over it.
fn far_to_near(
    foam: Vec<(f32, [u8; PIECE])>,
    sheets: Vec<(f32, [u8; PIECE])>,
    mist: Vec<(f32, [u8; PIECE])>,
    room: usize,
) -> Framed {
    let mut all: Vec<(usize, (f32, [u8; PIECE]))> = foam
        .into_iter()
        .chain(sheets)
        .chain(mist)
        .enumerate()
        .collect();
    // The nearest kept, then drawn far to near, in their kinds' order at one distance.
    all.sort_by(|a, b| a.1 .0.total_cmp(&b.1 .0).then(b.0.cmp(&a.0)));
    all.truncate(room);
    all.reverse();
    let all: Vec<(f32, [u8; PIECE])> = all.into_iter().map(|(_, p)| p).collect();
    Framed {
        distances: all.iter().map(|(d, _)| *d).collect(),
        bytes: all.into_iter().flat_map(|(_, p)| p).collect(),
        loud: Vec::new(),
    }
}

/// Where the pieces from `from` on (`distances` far to near) that are no nearer than a
/// translucent draw `at` metres away end: those drawn before it.
#[must_use]
pub fn drawn_before(distances: &[f32], from: usize, at: f32) -> usize {
    from + distances
        .get(from..)
        .unwrap_or(&[])
        .iter()
        .take_while(|d| **d >= at)
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet() -> ParticleEmitterInfo {
        // 0x320004A4, a lip of 0x0200085A.
        ParticleEmitterInfo {
            emitter_type: 1,
            particle_type: ParticleType::ParabolicLvga,
            max_particles: 20,
            lifespan: 1.8,
            a: pyreal_primitives::Vec3::new(0.0, 22.5, 0.5),
            min_a: 0.5,
            max_a: 0.5,
            b: pyreal_primitives::Vec3::new(0.0, 0.0, -32.0),
            min_b: 0.5,
            max_b: 0.5,
            start_scale: 6.0,
            final_scale: 9.0,
            ..ParticleEmitterInfo::default()
        }
    }

    fn mist() -> ParticleEmitterInfo {
        // 0x3200000C, 0x020003C5's.
        ParticleEmitterInfo {
            emitter_type: 1,
            particle_type: ParticleType::LocalVelocity,
            max_particles: 24,
            lifespan: 2.75,
            a: pyreal_primitives::Vec3::new(0.0, 0.0, -0.3),
            min_a: 0.5,
            max_a: 1.5,
            b: pyreal_primitives::Vec3::new(0.0, 0.0, -0.3),
            min_b: 0.5,
            max_b: 1.5,
            start_scale: 3.0,
            final_scale: 10.0,
            start_trans: 0.0,
            final_trans: 1.0,
            ..ParticleEmitterInfo::default()
        }
    }

    /// A waterfall's lip and its mist are told by how their particles behave; a fountain's spray
    /// and rising steam are not.
    /// The foam, sheets and mist of every fall make one list far to near, and a translucent draw
    /// between them comes after the pieces beyond it and before those nearer: a lamp's glow near
    /// the eye is not drawn under a waterfall far off.
    #[test]
    fn the_falls_reach_as_far_again_as_object_detail_takes_the_degrades() {
        // The game's own detail: as far as a degrade level made for FALL_REACH.
        assert!((reach_scale(1.0) - 1.0).abs() < 1e-6);
        // High halves the degrade measure, so the water reaches twice as far.
        assert!((reach_scale(0.5) - 2.0).abs() < 1e-6);
        // Every near level kept: the water is never handed over.
        assert!(reach_scale(0.0).is_infinite());
    }

    #[test]
    fn a_falls_pieces_sort_in_among_the_other_translucent_draws() {
        let p = |d: f32, kind: u32| {
            let now = Now::PLAIN;
            (d, piece([[0.0; 4]; 6], kind, 0, now))
        };
        let framed = far_to_near(
            vec![p(90.0, FOAM), p(30.0, FOAM)],
            vec![p(100.0, SHEET), p(30.0, SHEET), p(12.0, SHEET)],
            vec![p(95.0, MIST), p(30.0, MIST)],
            usize::MAX,
        );
        assert_eq!(
            framed.distances,
            [100.0, 95.0, 90.0, 30.0, 30.0, 30.0, 12.0]
        );
        assert_eq!(framed.bytes.len(), framed.distances.len() * PIECE);
        let kind = |i: usize| framed.bytes[i * PIECE + 96];
        // At one distance: foam, then the sheet, then the mist.
        assert_eq!([kind(3), kind(4), kind(5)], [0, 1, 2]);
        let d = &framed.distances;
        // A glow 5 m away comes after every piece; one 50 m away after the far fall only; one past
        // them all before any.
        assert_eq!(drawn_before(d, 0, 5.0), 7);
        assert_eq!(drawn_before(d, 0, 50.0), 3);
        assert_eq!(drawn_before(d, 0, 200.0), 0);
        assert_eq!(drawn_before(d, 3, 20.0), 6);
        assert_eq!(drawn_before(d, 7, 1.0), 7);
    }

    /// The bank of mist at a fall's foot lies out over the pool in front of where the water
    /// lands, so from in front it hides the line the sheet meets the water at, and stands about as
    /// tall as the water is wide; each end is its own lip's, so a run's banks meet.
    #[test]
    fn the_bank_of_mist_lies_out_over_the_pool_in_front_of_the_fall() {
        let lip = Lip {
            at: Vec3::new(0.0, 0.0, 30.0),
            dir: Vec2::new(0.0, 1.0),
            speed: 11.0,
            rise: 0.0,
            pull: 16.0,
            life: 1.8,
            half: 3.5,
            cell: 0,
            water: (0, 0),
            head: HEAD_MOST,
            lift: SLIDE_LIFT,
            look: 0,
            then: Vec2::Y,
        };
        let landed = Vec3::new(0.0, 6.0, 0.0);
        let (at, tall) = bank_end(landed, &lip);
        assert!(at.y > landed.y + 3.0 && at.y < landed.y + 8.0, "{at}");
        assert!((at.x, at.z) == (landed.x, landed.z), "{at}");
        assert!(tall > 2.0 && tall < 5.0, "{tall}");
        let wider = Lip { half: 4.5, ..lip };
        assert_ne!(bank_end(landed, &wider), (at, tall));
    }

    #[test]
    fn a_waterfall_is_told_by_its_emitters() {
        assert!(is_sheet(&sheet()));
        assert!(!is_mist(&sheet()));
        assert!(is_mist(&mist()));
        assert!(!is_sheet(&mist()));
        let spray = ParticleEmitterInfo {
            start_scale: 0.1,
            final_scale: 0.5,
            ..sheet()
        };
        assert!(!is_sheet(&spray));
        let steam = ParticleEmitterInfo {
            a: pyreal_primitives::Vec3::new(0.0, 0.0, 0.5),
            b: pyreal_primitives::Vec3::new(0.0, 0.0, 0.5),
            ..mist()
        };
        assert!(!is_mist(&steam));
        let once = ParticleEmitterInfo {
            total_particles: 30,
            ..sheet()
        };
        assert!(!is_sheet(&once));
    }

    /// A model's sheet of `n` lips a metre and a half apart falling 30 m, the lips from `torn` on
    /// a shelf 20 m lower when it is given; `shelf` whether its water crosses a shelf.
    fn model_sheet(n: usize, torn: Option<usize>, shelf: bool) -> Sheet {
        #[allow(clippy::cast_precision_loss)] // a few lips and rows
        let columns = (0..n)
            .map(|k| {
                let top = if torn.is_some_and(|t| k >= t) {
                    10.0
                } else {
                    30.0
                };
                let at = Vec3::new(k as f32 * 1.5, 0.0, top);
                Column {
                    at,
                    dir: Vec2::Y,
                    half: 1.5,
                    into_water: true,
                    from_pool: true,
                    shelf: shelf.then_some(at + Vec3::new(0.0, 4.0, -15.0)),
                    rows: (0..=ROWS)
                        .map(|r| {
                            let s = r as f32 / ROWS as f32;
                            (at + Vec3::new(0.0, 6.0 * s, -30.0 * s * s), 2.5 * s, s)
                        })
                        .collect(),
                }
            })
            .collect();
        Sheet {
            churned: false,
            look: 0,
            columns,
        }
    }

    /// A frame has room for every piece of every loaded model at once: a model's count is what
    /// the frame makes of it with nothing culled, whole, torn or over a shelf, and never less;
    /// and its file keeps the shelf.
    #[test]
    fn a_models_pieces_are_what_the_frame_makes_of_it_at_most() {
        let model = FallModel {
            blocks: vec![(1, 2)],
            heights: vec![0.0; 81],
            sheets: vec![
                model_sheet(9, None, false),
                model_sheet(12, Some(5), false),
                model_sheet(7, Some(3), true),
            ],
        };
        let (made, most) = (drawn_at_once(&model), model.pieces());
        // Its sheets' own pieces to the last one; only foam and mist may be fewer.
        let stretches: usize = model.sheets.iter().map(|s| s.columns.len() - 1).sum();
        assert!(
            made <= most && made + stretches * 11 >= most,
            "{made} of {most}"
        );
        // A whole sheet of nine lips: eight stretches of 32 rows, face and back, and two ends.
        let whole = FallModel {
            sheets: vec![model_sheet(9, None, false)],
            ..model.clone()
        };
        assert_eq!(whole.pieces(), 8 * ROWS * 2 + 2 * ROWS * END_STEPS + 8 * 11);
        // A tear costs its two sides' half rounds in place of the stretch's face and back.
        let torn = FallModel {
            sheets: vec![model_sheet(9, Some(4), false)],
            ..model.clone()
        };
        assert_eq!(torn.pieces(), whole.pieces() + ROWS * (2 * END_STEPS - 2));
        assert_eq!(
            fall_room(&[model.clone(), whole.clone()]),
            RUNTIME_FALLS + most + whole.pieces()
        );
        assert_eq!(FallModel::decode(&model.encode()), Some(model));
    }

    /// Water thrown off a lip falls until it meets the ground under it, after clearing the bank
    /// it leaves from.
    #[test]
    fn the_water_lands_where_its_path_meets_the_ground() {
        let lip = Lip {
            at: Vec3::new(0.0, 0.0, 30.0),
            dir: Vec2::Y,
            speed: 11.25,
            rise: 0.25,
            pull: 16.0,
            life: 1.8,
            half: 5.0,
            cell: 0,
            water: (0, 0),
            head: HEAD_MOST,
            lift: SLIDE_LIFT,
            look: 0,
            then: Vec2::Y,
        };
        // A bank as high as the lip behind it, a pool at nought beyond.
        let ground = |p: Vec2| {
            Some(if p.y < 0.5 {
                (30.5, None)
            } else {
                (0.0, Some(0.0))
            })
        };
        let (t, landed) = landing(&lip, &ground);
        assert_eq!(landed, Landing::Water);
        assert!(
            (lip.at_time(t).z).abs() < 0.2,
            "lands at {:?}",
            lip.at_time(t)
        );
        let unknown = |_: Vec2| None;
        assert_eq!(landing(&lip, &unknown), (1.8, Landing::Unknown));
    }

    /// The land's water carries the pool above out over the brink of a fall: water from a lip
    /// falls through it, down the cliff to the pool below, and lands on no water higher than the
    /// lip.
    #[test]
    fn water_falls_through_the_pool_it_leaves_to_the_one_below() {
        let lip = Lip {
            at: Vec3::new(0.0, 0.0, 29.85),
            dir: Vec2::Y,
            speed: 11.25,
            rise: 0.25,
            pull: 20.0,
            life: 3.0,
            half: 5.0,
            cell: 0,
            water: (0, 0),
            head: HEAD_MOST,
            lift: SLIDE_LIFT,
            look: 0,
            then: Vec2::Y,
        };
        // The pool at 30 m reaches 12 m out over a cliff that falls to a pool at nought, at its own
        // level or sloping down towards the pool below.
        for slope in [0.0, 0.8] {
            let ground = move |p: Vec2| {
                let h = (30.0 - p.y.max(0.0) * 2.5).max(0.0);
                let band = 30.0 - p.y.max(0.0) * slope;
                Some((
                    h,
                    if p.y < 12.0 {
                        Some(band)
                    } else {
                        (h <= 0.0).then_some(0.0)
                    },
                ))
            };
            let (t, landed) = landing(&lip, &ground);
            assert_eq!(landed, Landing::Water);
            assert!(
                lip.at_time(t).z.abs() < 0.3,
                "{slope}: lands at {:?}",
                lip.at_time(t)
            );
            let (points, end, _, _) = path(&lip, &ground, &|_| false);
            assert_eq!(end, Landing::Water);
            assert!(points[points.len() - 1].0.z.abs() < 0.3);
        }
        // A slope painted as water lying on it is landed on where the water meets it.
        let painted = |p: Vec2| {
            let h = (30.0 - p.y.max(0.0) * 0.8).max(0.0);
            Some((h, Some(h)))
        };
        let (t, landed) = landing(&lip, &painted);
        assert_eq!(landed, Landing::Water);
        let at = lip.at_time(t);
        assert!(
            at.z > 1.0 && (at.z - painted(at.truncate()).unwrap().0).abs() < 0.3,
            "{at}"
        );
    }

    /// Water that lands on the slope runs on down it to the pool.
    #[test]
    fn water_landing_on_the_slope_runs_down_it_to_the_pool() {
        let lip = Lip {
            at: Vec3::new(0.0, 0.0, 30.0),
            dir: Vec2::Y,
            speed: 11.25,
            rise: 0.25,
            pull: 16.0,
            life: 1.8,
            half: 5.0,
            cell: 0,
            water: (0, 0),
            head: HEAD_MOST,
            lift: SLIDE_LIFT,
            look: 0,
            then: Vec2::Y,
        };
        // A slope falling a metre a metre from the lip to a pool at nought, 30 m out.
        let ground = |p: Vec2| {
            let h = 30.0 - p.y.max(0.0) - 0.5;
            Some((h, (h <= 0.0).then_some(0.0)))
        };
        let (points, end, from_pool, _) = path(&lip, &ground, &|_| false);
        assert!(!from_pool);
        assert_eq!(end, Landing::Water);
        let last = points[points.len() - 1].0;
        assert!(last.z.abs() < 0.01 && last.y > 25.0, "ends at {last:?}");
        assert!(points.windows(2).all(|w| w[1].1 >= w[0].1), "time runs on");
        let rows = rows_of(&points, 0.0, points[points.len() - 1].1);
        assert_eq!(rows.len(), ROWS + 1);
        assert!(rows[0].0.distance(lip.at) < 1e-4 && rows[ROWS].0.distance(last) < 1e-3);
    }
    /// Where the pool above stops short of the lip, the water runs to the lip from under the
    /// pool's surface; where the lip stands in dry land far from any pool, it starts at the lip.
    #[test]
    fn water_runs_to_the_lip_from_a_pool_that_stops_short() {
        let lip = Lip {
            at: Vec3::new(0.0, 0.0, 31.0),
            dir: Vec2::Y,
            speed: 11.0,
            rise: 0.0,
            pull: 16.0,
            life: 1.8,
            half: 5.0,
            cell: 0,
            water: (0, 0),
            head: HEAD_MOST,
            lift: SLIDE_LIFT,
            look: 0,
            then: Vec2::Y,
        };
        // A pool at 30 m behind y = -8, a dry beach at 30.2 m up to the lip, a drop to nought.
        let ground = |p: Vec2| {
            Some(if p.y < -8.0 {
                (29.0, Some(30.0))
            } else if p.y < 0.5 {
                (30.2, None)
            } else {
                (0.0, Some(0.0))
            })
        };
        let (points, end, from_pool, _) = path(&lip, &ground, &|_| false);
        assert!(from_pool);
        assert_eq!(end, Landing::Water);
        let (start, t0) = points[0];
        assert!(start.y < -8.0 && start.z < 30.0, "starts at {start:?}");
        assert!(t0 < 0.0);
        let to_lip: Vec<_> = points.iter().take_while(|p| p.1 < 0.0).collect();
        assert!(to_lip
            .windows(2)
            .all(|w| w[1].1 > w[0].1 && w[1].0.z >= w[0].0.z - 1e-4));
        assert!(to_lip.iter().all(|p| p.0.z >= 30.0 - 0.2));
        let far = |_: Vec2| Some((30.2, None));
        assert!(head(&lip, &far).is_empty());
    }

    /// A lip on an object high over the sea takes the sea under it for no pool of its own: its
    /// water leaves at the lip and falls all the way down to the sea.
    #[test]
    fn water_from_a_lip_high_over_the_sea_falls_to_the_sea() {
        let lip = Lip {
            at: Vec3::new(0.0, 0.0, 254.0),
            dir: Vec2::Y,
            speed: 8.5,
            rise: 0.25,
            pull: 30.0,
            life: 6.0,
            half: 6.5,
            cell: 0,
            water: (0, 0),
            head: HEAD_MOST,
            lift: SLIDE_LIFT,
            look: 0,
            then: Vec2::Y,
        };
        let sea = |_: Vec2| Some((-20.0, Some(0.0)));
        assert!(head(&lip, &sea).is_empty());
        let (points, end, _, _) = path(&lip, &sea, &|_| false);
        assert_eq!(end, Landing::Water);
        assert!(points[0].0.distance(lip.at) < 1e-4, "{:?}", points[0]);
        let last = points[points.len() - 1];
        assert!(last.0.z.abs() < 1e-3 && last.1 > 4.0, "{last:?}");
    }

    /// A fall of retail's emitters is heard as a brink's is: from its lips and its foot, louder
    /// near, and not at all far off.
    #[test]
    fn a_fall_of_emitters_is_heard() {
        let loud = [Loud {
            line: vec![Vec2::new(-5.0, 0.0), Vec2::new(5.0, 0.0)],
            level: 250.0,
            drop: 250.0,
        }];
        let at = |p: Vec3| heard(&[], &loud, p, Vec2::X);
        let foot = at(Vec3::new(0.0, -30.0, 2.0));
        let lip = at(Vec3::new(0.0, -30.0, 250.0));
        let off = at(Vec3::new(0.0, -200.0, 2.0));
        assert!(foot.level > 0.3 && foot.near > 0.0, "{foot:?}");
        assert!((lip.level - foot.level).abs() < 1e-4, "{lip:?}");
        assert!(off.level > 0.0 && off.level < foot.level, "{off:?}");
        assert_eq!(at(Vec3::new(0.0, -500.0, 2.0)).level, 0.0);
        assert_eq!(heard(&[], &[], Vec3::ZERO, Vec2::X), Heard::default());
    }
}
