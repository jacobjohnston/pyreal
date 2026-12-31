//! A picture drawn a row at a time ([`Rows`]), any window of it shared among the machine's threads
//! ([`window`]), and the sums a map's drawing is made of.

use std::sync::{Mutex, PoisonError};

use super::Pixels;

/// A picture drawn a row at a time.
pub trait Rows: Sync {
    /// Its width and height, in its pixels.
    fn size(&self) -> (usize, usize);

    /// Row `row` (from the top), from column `first` on, into `out` at four bytes a pixel in blue,
    /// green, red, alpha order: as many pixels as `out` holds.
    fn draw_row(&self, row: usize, first: usize, out: &mut [u8]);
}

/// The `w`×`h` window of `picture` at pixel `(x0, y0)`, cut short at its east and south edges.
#[must_use]
pub fn window<R: Rows + ?Sized>(
    picture: &R,
    (x0, y0): (usize, usize),
    (w, h): (usize, usize),
) -> Pixels {
    let (width, height) = picture.size();
    let (w, h) = (w.min(width - x0.min(width)), h.min(height - y0.min(height)));
    let mut bgra = vec![0u8; w * h * 4];
    in_bands(&mut bgra, w * 4, 64, &|row, band| {
        for (r, out) in band.chunks_mut(w * 4).enumerate() {
            picture.draw_row(y0 + row + r, x0, out);
        }
    });
    Pixels {
        width: u32::try_from(w).unwrap_or(0),
        height: u32::try_from(h).unwrap_or(0),
        bgra,
    }
}

/// Fill `out`, rows of `row_len` bytes, by `rows(first_row, band)` over bands of `band` rows,
/// shared among the machine's threads (on the calling thread alone where it has none to share).
pub fn in_bands(
    out: &mut [u8],
    row_len: usize,
    band: usize,
    rows: &(dyn Fn(usize, &mut [u8]) + Sync),
) {
    let threads = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get);
    let len = row_len * band;
    let bands = out.len().div_ceil(len.max(1));
    if threads <= 1 || bands <= 1 {
        for (b, chunk) in out.chunks_mut(len.max(1)).enumerate() {
            rows(b * band, chunk);
        }
        return;
    }
    let queue = Mutex::new(out.chunks_mut(len).enumerate());
    std::thread::scope(|scope| {
        for _ in 0..threads.min(bands) {
            scope.spawn(|| loop {
                let next = queue.lock().unwrap_or_else(PoisonError::into_inner).next();
                let Some((b, chunk)) = next else { break };
                rows(b * band, chunk);
            });
        }
    });
}

/// The smooth step from 0 at `e0` to 1 at `e1`.
#[must_use]
pub fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// `a` mixed toward `b` by `t`.
#[must_use]
pub fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}
