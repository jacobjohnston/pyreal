//! The waypoint's beacon: a pillar or a spiral of soft gold light standing on the land where the waypoint is.
//!
//! The tone map draws it (`tonemap.wgsl`'s `waypoint_beacon`), as it draws the waypoint's ring:
//! worked out for each pixel from the depth, with no picture, mesh or pass of its own. It stands at
//! its true place however far off that is. Past where it would thin to a line it keeps a least
//! width on screen and a height the hills before it don't cover ([`sizes`]), so nothing changes
//! hands on the way there; near by it fades ([`near_share`]). [`ground`] reads the height it stands
//! at from the dats, for a place whose land is not loaded.

use glam::{Vec2, Vec3};
use pyreal_assets::{CellLandblock, LandblockInfo, Region};
use pyreal_dat::{DbType, RetailDatStore};
use pyreal_primitives::num::math::tanf;
use pyreal_terrain::land::water::drawn_words;
use pyreal_world_data::landblock::{landblock_did, lbi_did};

use crate::lamps::decode;
use crate::land::{BlockLand, LandField};

/// Its glow's radius near by, metres, and the least it is on screen, a share of the view's height.
const RADIUS: f32 = 2.8;
const LEAST_WIDTH: f32 = 0.012;
/// Its height near by, metres, and the least of it seen from afar, a share of its distance (about
/// 17 degrees up).
const HEIGHT: f32 = 120.0;
const LEAST_RISE: f32 = 0.3;
/// The distances over which it fades as the eye comes near, metres: gone at the first.
const NEAR: (f32, f32) = (5.0, 50.0);
/// The distances over which it grows fainter far off, metres, and what is left of it there.
const FAR: (f32, f32) = (300.0, 6000.0);
const FAR_SHARE: f32 = 0.8;
/// How long it takes to appear or go, seconds, and how fast its foot settles on newly loaded land,
/// a share a second.
const FADE: f32 = 0.6;
const SETTLE: f32 = 6.0;

/// The beacon as a frame draws it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WaypointBeacon {
    /// Its foot, render space.
    pub at: Vec3,
    /// How much of it shows, 0 to 1, before its distance's share.
    pub shown: f32,
    /// Two strands winding round each other, instead of a straight pillar.
    pub spiral: bool,
}

fn smooth((from, to): (f32, f32), v: f32) -> f32 {
    let t = ((v - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Its glow's radius and its height, metres, seen from `distance` metres off (level) with vertical
/// field of view `fov_y`.
#[must_use]
pub fn sizes(distance: f32, fov_y: f32) -> (f32, f32) {
    let across = distance * 2.0 * tanf(fov_y * 0.5) * LEAST_WIDTH;
    // The two widths added as squares, so one takes over from the other without a corner.
    let radius = (RADIUS * RADIUS + across * across).sqrt();
    let rise = distance * LEAST_RISE;
    (radius, (HEIGHT * HEIGHT + rise * rise).sqrt())
}

/// The share of it left with the eye `distance` metres off (level): none within a few metres.
#[must_use]
pub fn near_share(distance: f32) -> f32 {
    smooth(NEAR, distance)
}

impl WaypointBeacon {
    /// Its rows in the frame uniform: its foot and its glow's radius (0: none), then its height,
    /// its strength, how strongly it lights the ground at its foot, and 1 for the spiral.
    #[must_use]
    pub fn frame_rows(&self, eye: Vec3, fov_y: f32) -> [[f32; 4]; 2] {
        let distance = self.at.truncate().distance(eye.truncate());
        let near = near_share(distance);
        let shown = self.shown.clamp(0.0, 1.0);
        let strength = shown * near * (1.0 - (1.0 - FAR_SHARE) * smooth(FAR, distance));
        // The light on the ground stays as the pillar fades, and is too small to see from afar.
        let pool = shown * (1.0 - smooth((60.0, 200.0), distance));
        if strength <= 0.0 && pool <= 0.0 {
            return [[0.0; 4]; 2];
        }
        let (radius, height) = sizes(distance, fov_y);
        [
            self.at.extend(radius).to_array(),
            [height, strength, pool, f32::from(u8::from(self.spiral))],
        ]
    }
}

/// The height the beacon stands at `x`, `y` metres into landblock `block`: its ground's, or its
/// water's where it lies under water. `None` where there is no land, as in a dungeon's block.
/// It reads the dats, so it is asked for away from the frame.
#[must_use]
pub fn ground(store: &RetailDatStore, region: &Region, block: u16, x: f32, y: f32) -> Option<f32> {
    let info = decode::<LandblockInfo>(store, DbType::Lbi, lbi_did(block));
    let rooms = info.is_some_and(|i| i.num_cells > 0 && i.buildings.is_empty());
    let table = pyreal_terrain::land::mesh::height_table(region);
    let (bx, by) = (i32::from(block >> 8), i32::from(block & 0xFF));
    // The blocks round it too: a shore's water may lie in the next.
    let mut field = LandField::new((bx - 1, by - 1), (3, 3), Vec2::splat(-192.0));
    for i in 0..9 {
        let at = (bx - 1 + i / 3, by - 1 + i % 3);
        let land = (0..=0xFE)
            .contains(&at.0)
            .then_some(at.1)
            .filter(|y| (0..=0xFE).contains(y))
            .and_then(|_| u16::try_from(at.0 << 8 | at.1).ok())
            .and_then(|id| decode::<CellLandblock>(store, DbType::LandBlock, landblock_did(id)));
        let own = at == (bx, by);
        let Some(land) = land else {
            if own {
                return None;
            }
            continue;
        };
        // A dungeon's block: rooms with no building, and flat land nobody stands on.
        if own && rooms && land.height.iter().all(|&h| h == 0) {
            return None;
        }
        field.add_block(&BlockLand {
            block: at,
            heights: land.height.map(|h| table[usize::from(h)]),
            terrain: drawn_words(&land.terrain, &land.height),
            buildings: Vec::new(),
            footprints: Vec::new(),
            clearings: Vec::new(),
            drawn: None,
        });
    }
    field.finish(&crate::water::WaterTable::default());
    height_on(&field, Vec2::new(x, y))
}

/// The beacon's height at render-space `p` on loaded land: the drawn ground's, or the water's.
#[must_use]
pub fn height_on(land: &LandField, p: Vec2) -> Option<f32> {
    let ground = land.drawn_height(p)?;
    Some(land.over_water(p.extend(ground)).z)
}

/// A place in the world: a landblock and the metres into it, east and north.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spot {
    pub block: u16,
    pub x: f32,
    pub y: f32,
}

/// The beacon over time: it appears and goes smoothly, a new place's after the old one's, and its
/// foot settles onto the land as that loads.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Beacon {
    /// Where it stands now, the height it stands at and how much of it shows.
    standing: Option<(Spot, f32)>,
    shown: f32,
}

impl Beacon {
    /// `dt` seconds on, wanted at `wanted` where the height is `height` when known: where it stands,
    /// how high, and how much of it shows; `None` while there is none.
    pub fn step(
        &mut self,
        wanted: Option<Spot>,
        height: Option<f32>,
        dt: f32,
    ) -> Option<(Spot, f32, f32)> {
        let dt = dt.clamp(0.0, 0.25);
        let at_it = self
            .standing
            .is_some_and(|(s, _)| wanted.is_some_and(|w| w == s));
        if at_it {
            self.shown = (self.shown + dt / FADE).min(1.0);
            if let (Some((_, z)), Some(h)) = (self.standing.as_mut(), height) {
                *z += (h - *z) * (dt * SETTLE).min(1.0);
            }
        } else {
            self.shown = (self.shown - dt / FADE).max(0.0);
            if self.shown <= 0.0 {
                self.standing = wanted.zip(height);
            }
        }
        self.standing
            .filter(|_| self.shown > 0.0)
            .map(|(s, z)| (s, z, smooth((0.0, 1.0), self.shown)))
    }

    /// Gone at once: the world it stood in is left.
    pub fn forget(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pyreal_primitives::num::math::atanf;

    const FOV: f32 = 1.0;

    /// Walked to from 30 km away, its size on screen, strength and place never jump.
    #[test]
    fn the_beacon_comes_near_without_a_jump() {
        let at = Vec3::new(0.0, 0.0, 40.0);
        let b = WaypointBeacon {
            at,
            shown: 1.0,
            spiral: false,
        };
        let mut last: Option<[f32; 4]> = None;
        let mut d = 30_000.0f32;
        while d > 0.5 {
            let [foot, look] = b.frame_rows(Vec3::new(0.0, -d, 42.0), FOV);
            if foot[3] > 0.0 {
                assert_eq!([foot[0], foot[1], foot[2]], at.to_array(), "at {d} m");
            }
            // Its width and height as angles, its strength and its light on the ground.
            let (r, h) = sizes(d, FOV);
            let now = [atanf(r / d), atanf(h / d), look[1], look[2]];
            if let Some(was) = last {
                for k in 0..4 {
                    assert!((now[k] - was[k]).abs() < 0.03, "{k} jumps at {d} m");
                }
            }
            last = Some(now);
            d *= 0.99;
        }
    }

    #[test]
    fn it_shows_far_off_and_fades_at_hand() {
        let b = WaypointBeacon {
            at: Vec3::ZERO,
            shown: 1.0,
            spiral: true,
        };
        assert_eq!(b.frame_rows(Vec3::new(90.0, 0.0, 2.0), FOV)[1][3], 1.0);
        let strength = |d: f32| b.frame_rows(Vec3::new(d, 0.0, 2.0), FOV)[1][1];
        assert_eq!(strength(3.0), 0.0);
        assert!(strength(15.0) < 0.2, "{}", strength(15.0));
        assert!(strength(150.0) > 0.99);
        assert!((strength(20_000.0) - FAR_SHARE).abs() < 1e-3);
        // Far off it keeps its least width and stands well over the horizon.
        let (r, h) = sizes(20_000.0, FOV);
        assert!((r / (20_000.0 * 2.0 * tanf(0.5)) - LEAST_WIDTH).abs() < 1e-4);
        assert!(atanf(h / 20_000.0).to_degrees() > 15.0);
    }

    #[test]
    fn it_waits_for_its_height_and_goes_before_a_new_place_shows() {
        let spot = |x: f32| Spot {
            block: 0xA9B4,
            x,
            y: 90.0,
        };
        let (one, two) = (spot(10.0), spot(20.0));
        let mut b = Beacon::default();
        assert_eq!(b.step(Some(one), None, 0.1), None, "no height yet");
        for _ in 0..20 {
            b.step(Some(one), Some(50.0), 0.1);
        }
        assert_eq!(b.step(Some(one), None, 0.1), Some((one, 50.0, 1.0)));
        // The land loads a metre higher: its foot settles there, not at once.
        let (_, z, _) = b.step(Some(one), Some(51.0), 0.05).expect("it stands");
        assert!(z > 50.0 && z < 51.0, "{z}");
        // A new place: the old one fades where it stood, then the new one appears.
        let (at, _, shown) = b.step(Some(two), Some(70.0), 0.1).expect("still going");
        assert!(at == one && shown < 1.0);
        for _ in 0..20 {
            b.step(Some(two), Some(70.0), 0.1);
        }
        assert_eq!(b.step(Some(two), None, 0.1), Some((two, 70.0, 1.0)));
        // Taken away, it fades out.
        assert!(b.step(None, None, 0.1).is_some());
        for _ in 0..10 {
            b.step(None, None, 0.1);
        }
        assert_eq!(b.step(None, None, 0.1), None);
    }
}
