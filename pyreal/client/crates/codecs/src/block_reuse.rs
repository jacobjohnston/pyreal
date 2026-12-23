//! Blocks chosen to pack small: the blocks [`crate::block_codec::encode`] made of a picture, each
//! made to repeat one before it where that loses little, so a zstd frame of them is shorter. They
//! are ordinary blocks of the same format and number, and decode as any others do.
//!
//! A block is its end values and its texels' indices between them. [`reuse`] weighs, for each block
//! in turn, keeping it as it is, taking a recent block whole, and taking a recent block's indices
//! with end values of its own fitted to them: the squared error each has against the picture, and
//! the bits each takes once packed. A smooth block shows a small error where a rough one hides it,
//! so the bits weigh less there. The sums are plain arithmetic in a fixed order, so the same
//! picture gives the same blocks on every machine.

use std::collections::VecDeque;

use crate::block_codec::BlockFormat;

/// About what a byte seen nowhere before takes in a zstd frame, bits.
const LITERAL: f32 = 7.4;
/// About what a repeat of bytes seen before takes in a zstd frame, bits.
const REPEAT: f32 = 21.0;
/// How many different blocks before a block it may repeat.
const RECENT: usize = 256;
/// The variance a texel has (levels squared) in a block rough enough to take the whole error.
const ROUGH: f32 = 12.0;
/// More than the rounding of a fit's error, which is worked out from far larger sums.
const SLACK: f32 = 1.0;
/// The least share of the error a smooth block takes.
const SMOOTH_SHARE: f32 = 0.05;

/// One channel of a block's texels, rows top first.
type Values = [f32; 16];

/// The sum of `f` over a block's texels, in eight running sums the processor adds side by side.
#[inline]
fn over_texels(f: impl Fn(usize) -> f32) -> f32 {
    let mut lanes = [0.0f32; 8];
    for (l, sum) in lanes.iter_mut().enumerate() {
        *sum = f(l) + f(l + 8);
    }
    lanes[0] + lanes[1] + lanes[2] + lanes[3] + lanes[4] + lanes[5] + lanes[6] + lanes[7]
}

/// A block's indices for some of its channels, as each texel's share of the second end value, with
/// the sums that fit end values to them.
#[derive(Clone)]
struct Shares {
    of: Values,
    s00: f32,
    s01: f32,
    s11: f32,
    /// One over the sums' determinant; nought where every texel has one share.
    inverse: f32,
}

impl Shares {
    fn new(of: Values) -> Self {
        let s00 = over_texels(|k| (1.0 - of[k]) * (1.0 - of[k]));
        let s01 = over_texels(|k| of[k] * (1.0 - of[k]));
        let s11 = over_texels(|k| of[k] * of[k]);
        let det = s00 * s11 - s01 * s01;
        let inverse = if det.abs() < 1e-5 { 0.0 } else { 1.0 / det };
        Self {
            of,
            s00,
            s01,
            s11,
            inverse,
        }
    }

    /// The end values that fit `values` best by least squares, and the squared error they leave
    /// before they are brought to bytes.
    #[inline]
    fn fitted(&self, values: &Values, spread: &Spread) -> ([f32; 2], f32) {
        let r1 = over_texels(|k| self.of[k] * values[k]);
        let r0 = spread.sum - r1;
        let (a, b) = if self.inverse == 0.0 {
            (spread.sum / 16.0, spread.sum / 16.0)
        } else {
            (
                (self.s11 * r0 - self.s01 * r1) * self.inverse,
                (self.s00 * r1 - self.s01 * r0) * self.inverse,
            )
        };
        ([a, b], spread.squares - a * r0 - b * r1)
    }

    /// The squared error `values` read with between the end values `a` and `b`.
    #[inline]
    fn error(&self, values: &Values, [a, b]: [f32; 2]) -> f32 {
        over_texels(|k| {
            let off = a + (b - a) * self.of[k] - values[k];
            off * off
        })
    }
}

/// A channel's sum over a block, the sum of its squares, and of its squared distances from its mean.
struct Spread {
    sum: f32,
    squares: f32,
    variance: f32,
}

impl Spread {
    fn of(values: &Values) -> Self {
        let sum = over_texels(|k| values[k]);
        let squares = over_texels(|k| values[k] * values[k]);
        Self {
            sum,
            squares,
            variance: (squares - sum * sum / 16.0).max(0.0),
        }
    }
}

/// The squared error a bit is worth in a block whose texels vary by `variance` together, where a
/// bit is worth `worth` in a rough block.
fn worth_in(variance: f32, worth: f32) -> f32 {
    worth * (variance / 16.0 / ROUGH).clamp(SMOOTH_SHARE, 1.0)
}

/// `block` put among the `recent` ones, unless it is there, the oldest let go when they are full.
fn remember<T>(recent: &mut VecDeque<T>, block: T, same: impl Fn(&T) -> bool) {
    if recent.iter().any(same) {
        return;
    }
    if recent.len() >= RECENT {
        recent.pop_front();
    }
    recent.push_back(block);
}

/// `v`, a value from 0 to `most`, rounded.
fn rounded(v: f32, most: f32) -> u8 {
    // LINT-OK: a value clamped inside a byte.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let b = v.round().clamp(0.0, most) as u8;
    b
}

/// The blocks of `rgba` (`width` by `height`, four bytes a texel) in `format`, as
/// [`crate::block_codec::encode`] made them, changed to pack smaller. A bit saved is worth a
/// squared error of `worth`, summed over a block's texels and channels: 0 changes next to nothing,
/// and more packs smaller and loses more.
///
/// # Panics
/// `rgba` or `blocks` is shorter than the picture.
pub fn reuse(
    format: BlockFormat,
    width: u32,
    height: u32,
    rgba: &[u8],
    blocks: &mut [u8],
    worth: f32,
) {
    let (w, h) = (width.max(1) as usize, height.max(1) as usize);
    let across = w.div_ceil(4);
    let values = |block: usize, channel: usize| -> Values {
        let (bx, by) = (block % across, block / across);
        std::array::from_fn(|k| {
            let x = (bx * 4 + k % 4).min(w - 1);
            let y = (by * 4 + k / 4).min(h - 1);
            f32::from(rgba[(y * w + x) * 4 + channel])
        })
    };
    match format {
        BlockFormat::Bc4 => {
            let mut recent = VecDeque::with_capacity(RECENT);
            for (i, block) in blocks.as_chunks_mut::<8>().0.iter_mut().enumerate() {
                reuse_bc4(block, &values(i, 0), worth, &mut recent);
            }
        }
        BlockFormat::Bc5 => {
            // Red's and green's blocks repeat each other's too.
            let mut recent = VecDeque::with_capacity(RECENT);
            for (i, block) in blocks.as_chunks_mut::<8>().0.iter_mut().enumerate() {
                reuse_bc4(block, &values(i / 2, i % 2), worth, &mut recent);
            }
        }
        BlockFormat::Bc7 => {
            let mut recent = VecDeque::with_capacity(RECENT);
            for (i, block) in blocks.as_chunks_mut::<16>().0.iter_mut().enumerate() {
                let texels = [0, 1, 2, 3].map(|c| values(i, c));
                reuse_bc7(block, &texels, worth, &mut recent);
            }
        }
    }
}

// --- BC4 ----------------------------------------------------------------------------------------

/// A BC4 block of the eight-value form: its bytes and what its indices say.
struct Bc4 {
    bytes: [u8; 8],
    shares: Shares,
}

impl Bc4 {
    fn new(bytes: [u8; 8]) -> Self {
        /// The share of the second end value in each of a block's eight values.
        const SHARE: [f32; 8] = [
            0.0,
            1.0,
            1.0 / 7.0,
            2.0 / 7.0,
            3.0 / 7.0,
            4.0 / 7.0,
            5.0 / 7.0,
            6.0 / 7.0,
        ];
        let bits = u64::from_le_bytes(bytes) >> 16;
        // One value at both ends: every index is the first.
        let bits = if bytes[0] == bytes[1] { 0 } else { bits };
        Self {
            bytes,
            shares: Shares::new(std::array::from_fn(|k| {
                SHARE[((bits >> (3 * k)) & 7) as usize]
            })),
        }
    }

    fn ends(&self) -> [f32; 2] {
        [f32::from(self.bytes[0]), f32::from(self.bytes[1])]
    }
}

/// `block`, whose texels are `values`, made to repeat one of the `recent` where that is worth it.
fn reuse_bc4(block: &mut [u8; 8], values: &Values, worth: f32, recent: &mut VecDeque<Bc4>) {
    let spread = Spread::of(values);
    let bit = worth_in(spread.variance, worth);
    let own = Bc4::new(*block);
    let mut best = *block;
    let mut least = own.shares.error(values, own.ends()) + bit * 8.0 * LITERAL;
    for r in recent.iter().rev() {
        let whole = r.shares.error(values, r.ends()) + bit * REPEAT;
        if whole < least {
            (best, least) = (r.bytes, whole);
        }
        let ends_cost = bit * (REPEAT + 2.0 * LITERAL);
        let (ends, lost) = r.shares.fitted(values, &spread);
        if lost + ends_cost > least + SLACK {
            continue;
        }
        let [a, b] = ends.map(|v| rounded(v, 255.0));
        // The first end value the larger says the block is of the eight-value form.
        if a <= b {
            continue;
        }
        let refitted = r.shares.error(values, [f32::from(a), f32::from(b)]) + ends_cost;
        if refitted < least {
            least = refitted;
            best = r.bytes;
            best[..2].copy_from_slice(&[a, b]);
        }
    }
    *block = best;
    if best[0] > best[1] {
        remember(recent, Bc4::new(best), |r| r.bytes == best);
    }
}

// --- BC7 ----------------------------------------------------------------------------------------

/// The `n` bits of `bits` from bit `at`, eight at most.
fn field(bits: u128, at: usize, n: u32) -> u8 {
    // LINT-OK: eight bits at most.
    #[allow(clippy::cast_possible_truncation)]
    let v = ((bits >> at) & ((1 << n) - 1)) as u8;
    v
}

/// A BC7 block of mode 5 or 6, the two the encoder writes: its bytes and what its indices say. Its
/// end values are in its first eight bytes, but for mode 6's second low bit and the two top bits of
/// mode 5's second alpha, which lie with the indices in the last eight.
struct Bc7 {
    bytes: [u8; 16],
    mode6: bool,
    color: Shares,
    /// Mode 5's own indices for alpha; mode 6's are the colour's.
    alpha: Shares,
    /// The end values of each channel.
    ends: [[f32; 2]; 4],
}

impl Bc7 {
    fn new(bytes: [u8; 16]) -> Self {
        const WEIGHTS4: [f32; 16] = [
            0.0, 4.0, 9.0, 13.0, 17.0, 21.0, 26.0, 30.0, 34.0, 38.0, 43.0, 47.0, 51.0, 55.0, 60.0,
            64.0,
        ];
        const WEIGHTS2: [f32; 4] = [0.0, 21.0, 43.0, 64.0];
        let bits = u128::from_le_bytes(bytes);
        let mode6 = bits & 0x7F == 0x40;
        // The first texel's index is a bit shorter than the rest.
        let index = |k: usize, at: usize, n: u32| {
            if k == 0 {
                field(bits, at, n - 1)
            } else {
                field(bits, at + k * n as usize - 1, n)
            }
        };
        let two = |at: usize| {
            Shares::new(std::array::from_fn(|k| {
                WEIGHTS2[usize::from(index(k, at, 2))] / 64.0
            }))
        };
        let (color, alpha) = if mode6 {
            let four = Shares::new(std::array::from_fn(|k| {
                WEIGHTS4[usize::from(index(k, 65, 4))] / 64.0
            }));
            (four.clone(), four)
        } else {
            (two(66), two(97))
        };
        Self {
            bytes,
            mode6,
            color,
            alpha,
            ends: Self::ends(mode6, bits),
        }
    }

    /// Channel `c`'s indices.
    fn shares(&self, c: usize) -> &Shares {
        if c == 3 {
            &self.alpha
        } else {
            &self.color
        }
    }

    /// The end values of each channel of the block `bits`, of mode 6 or 5, as the device widens them.
    fn ends(mode6: bool, bits: u128) -> [[f32; 2]; 4] {
        std::array::from_fn(|c| {
            let pair = if mode6 {
                let at = 7 + c * 14;
                [
                    field(bits, at, 7) << 1 | field(bits, 63, 1),
                    field(bits, at + 7, 7) << 1 | field(bits, 64, 1),
                ]
            } else if c == 3 {
                [field(bits, 50, 8), field(bits, 58, 8)]
            } else {
                let at = 8 + c * 14;
                [field(bits, at, 7), field(bits, at + 7, 7)].map(|v| v << 1 | v >> 6)
            };
            pair.map(f32::from)
        })
    }

    /// The squared error `texels` read with from this block's indices between `ends`; infinite once
    /// it is `limit` or more.
    #[inline]
    fn error(&self, ends: &[[f32; 2]; 4], texels: &[Values; 4], limit: f32) -> f32 {
        let mut error = 0.0;
        for c in 0..4 {
            error += self.shares(c).error(&texels[c], ends[c]);
            if error >= limit {
                return f32::INFINITY;
            }
        }
        error
    }

    /// This block with end values fitted to `texels`, and the squared error they read with; none
    /// where that is `limit` or more.
    fn refitted(
        &self,
        texels: &[Values; 4],
        spreads: &[Spread; 4],
        limit: f32,
    ) -> Option<([u8; 16], f32)> {
        let mut ends = [[0.0; 2]; 4];
        let mut lost = 0.0;
        for c in 0..4 {
            let (fitted, left) = self.shares(c).fitted(&texels[c], &spreads[c]);
            ends[c] = fitted.map(|v| v.clamp(0.0, 255.0));
            lost += left;
            if lost > limit + SLACK {
                return None;
            }
        }
        let kept = u128::from_le_bytes(self.bytes) >> 64;
        let mut bits = kept << 64;
        let mut put = |v: u8, at: usize| bits |= u128::from(v) << at;
        if self.mode6 {
            // Seven bits of a value whose low bit is `low`.
            let seven = |v: f32, low: u8| rounded((v - f32::from(low)) / 2.0, 127.0);
            let off = |low: u8| -> f32 {
                ends.iter()
                    .map(|e| {
                        let d = f32::from(seven(e[0], low) << 1 | low) - e[0];
                        d * d
                    })
                    .sum()
            };
            let low = [u8::from(off(1) < off(0)), field(kept, 0, 1)];
            put(1, 6);
            put(low[0], 63);
            for (c, e) in ends.iter().enumerate() {
                put(seven(e[0], low[0]), 7 + c * 14);
                put(seven(e[1], low[1]), 14 + c * 14);
            }
        } else {
            let seven = |v: f32| rounded(v / 255.0 * 127.0, 127.0);
            put(1, 5);
            for (c, e) in ends.iter().take(3).enumerate() {
                put(seven(e[0]), 8 + c * 14);
                put(seven(e[1]), 15 + c * 14);
            }
            // The second alpha keeps the two top bits that lie with the indices.
            let top = f32::from(field(kept, 0, 2)) * 64.0;
            put(rounded(ends[3][0], 255.0), 50);
            put(rounded(ends[3][1].clamp(top, top + 63.0), 255.0) & 63, 58);
        }
        let error = self.error(&Self::ends(self.mode6, bits), texels, limit);
        (error < limit).then(|| (bits.to_le_bytes(), error))
    }
}

/// `block`, whose texels are `texels` by channel, made to repeat one of the `recent` where that is
/// worth it.
fn reuse_bc7(block: &mut [u8; 16], texels: &[Values; 4], worth: f32, recent: &mut VecDeque<Bc7>) {
    let spreads = [0, 1, 2, 3].map(|c| Spread::of(&texels[c]));
    let bit = worth_in(spreads.iter().map(|s| s.variance).sum::<f32>() / 2.0, worth);
    let own = Bc7::new(*block);
    let mut best = *block;
    let mut least = own.error(&own.ends, texels, f32::INFINITY) + bit * 16.0 * LITERAL;
    let whole_cost = bit * REPEAT;
    let ends_cost = bit * (REPEAT + 8.0 * LITERAL);
    for r in recent.iter().rev() {
        let whole = r.error(&r.ends, texels, least - whole_cost) + whole_cost;
        if whole < least {
            (best, least) = (r.bytes, whole);
        }
        if ends_cost >= least {
            continue;
        }
        if let Some((bytes, error)) = r.refitted(texels, &spreads, least - ends_cost) {
            (best, least) = (bytes, error + ends_cost);
        }
    }
    *block = best;
    remember(recent, Bc7::new(best), |r| r.bytes == best);
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::block_codec::{decode, encode};

    /// A pseudo-random number under `most` for texel `(x, y)`.
    fn noise(x: u32, y: u32, most: u32) -> u32 {
        let h = x.wrapping_mul(0x8DA6_B343) ^ y.wrapping_mul(0xD816_3841);
        let h = (h ^ (h >> 13)).wrapping_mul(0x2C1B_3C6D);
        (h >> 16) % most
    }

    /// A rough 128 by 128 picture: steps of light and dark under a fine grain, its own in each
    /// channel.
    fn rough() -> Vec<u8> {
        (0..128 * 128)
            .flat_map(|i| {
                let (x, y) = (i % 128, i / 128);
                let step = 60 + 90 * ((x / 6 + y / 9) % 2);
                [0, 1, 2, 3].map(|c| u8::try_from(step + noise(x, y * 4 + c, 10)).unwrap_or(255))
            })
            .collect()
    }

    /// The mean squared difference of channel `c`.
    fn mean_error(a: &[u8], b: &[u8], c: usize) -> f32 {
        let (a, b) = (a.as_chunks::<4>().0, b.as_chunks::<4>().0);
        let sum: u32 = a
            .iter()
            .zip(b)
            .map(|(p, q)| u32::from(p[c].abs_diff(q[c])).pow(2))
            .sum();
        // LINT-OK: small sums.
        #[allow(clippy::cast_precision_loss)]
        let mean = sum as f32 / a.len() as f32;
        mean
    }

    /// The channels each format keeps.
    const KEPT: [(BlockFormat, usize); 3] = [
        (BlockFormat::Bc4, 1),
        (BlockFormat::Bc5, 2),
        (BlockFormat::Bc7, 4),
    ];

    #[test]
    fn blocks_repeat_more_and_lose_little() {
        let p = rough();
        for (format, channels) in KEPT {
            let nearest = encode(format, 128, 128, &p);
            let mut small = nearest.clone();
            reuse(format, 128, 128, &p, &mut small, 8.0);
            assert_eq!(small.len(), nearest.len());
            // The bytes that hold the indices, which a frame spells out once.
            let indices = |blocks: &[u8]| -> usize {
                let of: HashSet<&[u8]> = match format {
                    BlockFormat::Bc7 => blocks.chunks(16).map(|b| &b[8..]).collect(),
                    _ => blocks.chunks(8).map(|b| &b[2..]).collect(),
                };
                of.len()
            };
            let (was, now) = (indices(&nearest), indices(&small));
            assert!(now * 2 < was, "{format:?}: {was} kinds of indices to {now}");
            let back = decode(format, 128, 128, &small);
            for c in 0..channels {
                let e = mean_error(&p, &back, c);
                assert!(e < 40.0, "{format:?} channel {c}: {e}");
            }
        }
    }

    #[test]
    fn a_worth_of_nothing_never_loses_and_more_loses_more() {
        let p = rough();
        for (format, channels) in KEPT {
            let nearest = encode(format, 128, 128, &p);
            let lost = |worth: f32| -> f32 {
                let mut blocks = nearest.clone();
                reuse(format, 128, 128, &p, &mut blocks, worth);
                let back = decode(format, 128, 128, &blocks);
                (0..channels).map(|c| mean_error(&p, &back, c)).sum()
            };
            let back = decode(format, 128, 128, &nearest);
            let least: f32 = (0..channels).map(|c| mean_error(&p, &back, c)).sum();
            assert!(lost(0.0) <= least + 0.5, "{format:?}");
            assert!(
                lost(0.0) < lost(4.0) && lost(4.0) < lost(16.0),
                "{format:?}"
            );
        }
    }

    #[test]
    fn a_smooth_picture_keeps_its_ramp() {
        // A slow ramp shows a step that a rough picture hides.
        let p: Vec<u8> = (0..64 * 64)
            .flat_map(|i: u32| {
                let v = u8::try_from(80 + i % 64 / 2 + i / 64 / 2).unwrap_or(255);
                [v, v, v, 255]
            })
            .collect();
        for (format, _) in KEPT {
            let mut blocks = encode(format, 64, 64, &p);
            reuse(format, 64, 64, &p, &mut blocks, 8.0);
            let back = decode(format, 64, 64, &blocks);
            let worst = p
                .chunks(4)
                .zip(back.chunks(4))
                .map(|(a, b)| a[0].abs_diff(b[0]))
                .max();
            assert!(worst <= Some(4), "{format:?}: {worst:?}");
        }
    }

    #[test]
    fn a_picture_of_part_blocks_keeps_its_length() {
        let p = rough();
        for (format, _) in KEPT {
            for (w, h) in [(1, 1), (2, 1), (6, 3)] {
                let mut blocks = encode(format, w, h, &p);
                reuse(format, w, h, &p, &mut blocks, 8.0);
                assert_eq!(blocks.len(), format.len(w, h));
            }
        }
    }
}
