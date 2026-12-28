//! Soft vapour summed, not marched: every soft body in one small pass.
//!
//! `shaders/vapour.wgsl` lights each ball once a frame into a table a column a ball, sums the balls
//! a pixel's view crosses in closed form at a quarter of the frame's size (a half at 1080 lines),
//! and lays that over the frame by depth. The kinds it does not draw ([`soft`]) are marched
//! ([`crate::puffs`]), as are all of them where `diagnose.txt` says `marched`
//! ([`crate::diagnose`]), under order-independent translucency, and a body lit by a strike.
//!
//! The bodies are drawn in groups ([`groups`]): those with no other translucent draw between them
//! are one, whatever their number, so a pixel sums them all at once.

use crate::puffs;

/// The most balls the table holds, the most groups a frame draws, and the table's rows.
pub const BALLS: usize = 3072;
pub const GROUPS: usize = 8;
pub const ROWS: u32 = 8;
/// The noise: cells a side before it repeats, texels a side, a tile's texels with its border, and
/// tiles across and down (`vapour.wgsl`).
const CELLS: usize = 8;
const SIDE: usize = 96;
const TILE: usize = SIDE + 2;
const ACROSS: usize = 12;
/// How many balls a row of the map holds, and its rows.
const MAP_WIDE: usize = 1024;
const MAP_ROWS: usize = BALLS / MAP_WIDE;
/// The noise's picture: its tiles, and the balls' map on the rows after them.
#[allow(clippy::cast_possible_truncation)] // under two thousand
pub const NOISE: (u32, u32) = (
    (ACROSS * TILE) as u32,
    (SIDE / ACROSS * TILE + MAP_ROWS) as u32,
);

/// Whether a kind is summed: the soft ones, that could be marched at half size.
#[must_use]
pub fn soft(kind: u8) -> bool {
    puffs::halves(kind)
}

/// How many of the frame's pixels a side of the small picture's is (`vapour.wgsl`'s
/// `vapour_block`), for a frame `height` pixels high.
#[must_use]
pub fn block(height: u32) -> u32 {
    ((height + 270) / 540).clamp(2, 4)
}

/// The small picture's size: [`GROUPS`] slots, four across.
#[must_use]
pub fn size(width: u32, height: u32) -> (u32, u32) {
    let b = block(height);
    let rows = u32::try_from(GROUPS.div_ceil(4)).unwrap_or(1);
    (
        width.div_ceil(b).max(1) * 4,
        height.div_ceil(b).max(1) * rows,
    )
}

/// Where group `g`'s slot of the small picture lies: its left, top, width and height.
#[must_use]
#[allow(clippy::cast_precision_loss)] // a frame's size
pub fn slot(width: u32, height: u32, g: usize) -> (f32, f32, f32, f32) {
    let b = block(height);
    let (w, h) = (
        width.div_ceil(b).max(1) as f32,
        height.div_ceil(b).max(1) as f32,
    );
    ((g % 4) as f32 * w, (g / 4) as f32 * h, w, h)
}

/// The group each of the soft bodies `bodies` (their distances, farthest first) is drawn in, 0 the
/// farthest: a new one where one of `others` (other translucent draws' distances) stands between
/// two; at most `most`, the farthest ones together past that.
#[must_use]
pub fn groups(bodies: &[f32], others: &[f32], most: usize) -> Vec<usize> {
    let mut of = Vec::with_capacity(bodies.len());
    let mut group = 0usize;
    for (k, &d) in bodies.iter().enumerate() {
        if k > 0 && others.iter().any(|&o| o < bodies[k - 1] && o > d) {
            group += 1;
        }
        of.push(group);
    }
    let past = (group + 1).saturating_sub(most.max(1));
    of.iter().map(|g| g.saturating_sub(past)).collect()
}

/// A half float's bits of `v`.
pub(crate) fn half(v: f32) -> u16 {
    let b = v.to_bits();
    let sign = ((b >> 16) & 0x8000) as u16;
    let e = i32::try_from((b >> 23) & 0xFF).unwrap_or(0) - 112;
    if e <= 0 {
        return sign;
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // 1 to 30, and ten bits
    let bits = ((e.min(30) as u16) << 10) | ((b >> 13) & 0x3FF) as u16;
    sign | bits
}

/// The map for the bodies `runs` (each its first particle and its balls), a texel a ball, in whole
/// rows.
#[must_use]
pub fn map(runs: &[(u32, u32)]) -> Vec<u8> {
    let mut out = Vec::new();
    #[allow(clippy::cast_precision_loss)] // under 2048 each, whole in a half float
    for &(first, count) in runs {
        for k in 0..count {
            for v in [first / 128, first % 128, k, count] {
                out.extend_from_slice(&half(v as f32).to_le_bytes());
            }
        }
    }
    out.resize(out.len().next_multiple_of(MAP_WIDE * 8), 0);
    out
}

/// Where the map's `bytes` go in the noise's picture: its first row, its width and its rows.
#[must_use]
pub fn map_place(bytes: &[u8]) -> (u32, u32, u32) {
    let rows = u32::try_from(MAP_ROWS).unwrap_or(1);
    let row = MAP_WIDE * 8;
    (
        NOISE.1 - rows,
        1024,
        u32::try_from(bytes.len() / row).unwrap_or(0).min(rows),
    )
}

/// The baked noise's texels: in each of a tile's, two of three octaves of value noise at its slice
/// and at the next.
#[must_use]
#[allow(clippy::cast_precision_loss)] // a texel's place
pub fn noise() -> Vec<u8> {
    let hash = |x: usize, y: usize, z: usize, seed: u32| {
        let mut h =
            u32::try_from(x | y << 8 | z << 16).unwrap_or(0) ^ seed.wrapping_mul(0x9E37_79B9);
        h = (h ^ (h >> 16)).wrapping_mul(0x045D_9F3B);
        h = (h ^ (h >> 16)).wrapping_mul(0x045D_9F3B);
        ((h ^ (h >> 16)) & 0xFFFF) as f32 / 65535.0
    };
    let fbm = |seed: u32| -> Vec<f32> {
        let mut out = vec![0.0; SIDE * SIDE * SIDE];
        for (octave, share) in [(1usize, 4.0f32 / 7.0), (2, 2.0 / 7.0), (4, 1.0 / 7.0)] {
            let n = CELLS * octave;
            let s = seed + u32::try_from(octave).unwrap_or(0);
            let lattice: Vec<f32> = (0..n * n * n)
                .map(|i| hash(i % n, i / n % n, i / (n * n), s))
                .collect();
            let at: Vec<(usize, usize, f32)> = (0..SIDE)
                .map(|t| {
                    let p = t as f32 * n as f32 / SIDE as f32;
                    let i = t * n / SIDE;
                    let f = p - i as f32;
                    (i, (i + 1) % n, f * f * (3.0 - 2.0 * f))
                })
                .collect();
            for (z, &(z0, z1, wz)) in at.iter().enumerate() {
                for (y, &(y0, y1, wy)) in at.iter().enumerate() {
                    let row = |z: usize, y: usize, x: usize| lattice[(z * n + y) * n + x];
                    for (x, &(x0, x1, wx)) in at.iter().enumerate() {
                        let mix = |a: f32, b: f32, w: f32| a + (b - a) * w;
                        let line = |z, y| mix(row(z, y, x0), row(z, y, x1), wx);
                        let plane = |z| mix(line(z, y0), line(z, y1), wy);
                        out[(z * SIDE + y) * SIDE + x] += share * mix(plane(z0), plane(z1), wz);
                    }
                }
            }
        }
        out
    };
    let (a, b) = (fbm(1), fbm(101));
    let wide = NOISE.0 as usize;
    let mut out = vec![0u8; wide * NOISE.1 as usize * 8];
    for z in 0..SIDE {
        let (tx, ty) = (z % ACROSS * TILE, z / ACROSS * TILE);
        for y in 0..TILE {
            for x in 0..TILE {
                let (sx, sy) = ((x + SIDE - 1) % SIDE, (y + SIDE - 1) % SIDE);
                let i = |z: usize| (z % SIDE * SIDE + sy) * SIDE + sx;
                let texel = [a[i(z)], a[i(z + 1)], b[i(z)], b[i(z + 1)]];
                let at = ((ty + y) * wide + tx + x) * 8;
                for (k, v) in texel.into_iter().enumerate() {
                    out[at + k * 2..at + k * 2 + 2].copy_from_slice(&half(v).to_le_bytes());
                }
            }
        }
    }
    out
}

/// Which of the soft bodies (each its number of balls, farthest first) the table holds: the nearest,
/// as many as fit.
#[must_use]
pub fn held(balls: &[u32]) -> Vec<bool> {
    let mut left = u32::try_from(BALLS).unwrap_or(0);
    let mut out: Vec<bool> = balls
        .iter()
        .rev()
        .map(|&n| {
            let fits = n > 0 && n <= left;
            left -= if fits { n } else { 0 };
            fits
        })
        .collect();
    out.reverse();
    out
}
