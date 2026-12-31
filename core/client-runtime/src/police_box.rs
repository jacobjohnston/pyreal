//! When and where the Police Box comes, a rare visitor of the early game's brought back.
//!
//! It comes [`VISITS`] times a day, stands five minutes and goes. The server knows nothing of it:
//! each client works out the visits from the date alone, so all who are near see the same box at
//! the same moment, on every world. A visit's place is one of [`SPOTS`], level and open ground far
//! from the towns that is there in every era's files. What it looks like is the drawing's
//! (`pyreal_engine::police_box`).

use std::sync::OnceLock;

use pyreal_primitives::{CellId, Frame, Position, Vec3};

/// Visits a day (UTC), one in each equal part of it.
pub const VISITS: u64 = 5;
/// Seconds from the first of its coming to the last of its going: four to come, five minutes
/// standing and four to go.
pub const LASTS: f64 = 308.0;

const DAY: u64 = 86_400;
const PART: u64 = DAY / VISITS;

/// The places it may come to (`tools/engine-view/examples/police_box_spots.rs` writes them).
const SPOTS: &str = include_str!("police_box/spots.tsv");

/// A visit under way.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Visit {
    /// Where it stands, at height 0: the ground there is the land's to say.
    pub at: Position,
    /// The way its door faces, degrees.
    pub heading: f32,
    /// Seconds since it began to come, under [`LASTS`].
    pub age: f64,
}

/// The visit under way at Unix time `now`, if there is one.
#[must_use]
pub fn visit(now: f64) -> Option<Visit> {
    if !now.is_finite() || now < 0.0 {
        return None;
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let part = now as u64 / PART;
    let age = now - begins(part);
    if !(0.0..LASTS).contains(&age) {
        return None;
    }
    let spots = spots();
    let word = mix(part ^ 0x5EED);
    let at = *spots.get(usize::try_from(word % spots.len().max(1) as u64).ok()?)?;
    #[allow(clippy::cast_precision_loss)] // under 360
    let heading = (mix(word) % 360) as f32;
    Some(Visit { at, heading, age })
}

/// The Unix time at which the visit of part `part` of the days since 1970 begins; over before the
/// part is.
fn begins(part: u64) -> f64 {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let room = PART - LASTS as u64;
    #[allow(clippy::cast_precision_loss)] // whole seconds, far under 2^52
    let at = (part * PART + mix(part) % room) as f64;
    at
}

/// A word scattered over all its bits (SplitMix64's).
const fn mix(word: u64) -> u64 {
    let z = word.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    let z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// The places, read once.
fn spots() -> &'static [Position] {
    static READ: OnceLock<Vec<Position>> = OnceLock::new();
    READ.get_or_init(|| SPOTS.lines().filter_map(spot).collect())
}

fn spot(line: &str) -> Option<Position> {
    let mut f = line.split('\t');
    let cell = u32::from_str_radix(f.next()?.strip_prefix("0x")?, 16).ok()?;
    let (x, y) = (f.next()?.parse().ok()?, f.next()?.parse().ok()?);
    Some(Position {
        cell: CellId(cell),
        frame: Frame {
            origin: Vec3::new(x, y, 0.0),
            ..Frame::default()
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-12-29, 00:00 UTC.
    const A_DAY: u64 = 1_798_502_400;

    /// Each day has five visits, each lasting its whole time and none running into the next.
    #[test]
    fn it_comes_five_times_a_day() {
        assert_eq!(A_DAY % DAY, 0);
        for day in 0..40 {
            let mut began = Vec::new();
            let mut last = None;
            for s in 0..DAY {
                #[allow(clippy::cast_precision_loss)]
                let v = visit((A_DAY + day * DAY + s) as f64);
                if v.is_some() && last.is_none() {
                    began.push(s);
                }
                last = v;
            }
            assert_eq!(began.len(), 5, "day {day}: {began:?}");
        }
    }

    /// A visit keeps its place and facing from its first moment to its last.
    #[test]
    fn a_visit_stands_in_one_place() {
        for part in (A_DAY / PART)..(A_DAY / PART + 50) {
            let from = begins(part);
            let first = visit(from).expect("it has begun");
            let last = visit(from + LASTS - 0.01).expect("not yet gone");
            assert_eq!((first.at, first.heading), (last.at, last.heading));
            assert!(visit(from - 0.01).is_none() && visit(from + LASTS).is_none());
        }
    }

    /// The list is whole: about three thousand places, each the middle of its own land cell.
    #[test]
    fn the_places_are_read() {
        let lines = SPOTS.lines().filter(|l| !l.starts_with('#')).count();
        assert_eq!(spots().len(), lines);
        assert_eq!(lines, 3000);
        for p in spots() {
            let o = p.frame.origin;
            let index = pyreal_terrain::scenery::outside_cell_index(o.x, o.y);
            assert_eq!(p.cell.0 & 0xFFFF, u32::from(index), "{p:?}");
            assert!((o.x % 24.0 - 12.0).abs() < 1e-3 && (o.y % 24.0 - 12.0).abs() < 1e-3);
        }
    }
}
