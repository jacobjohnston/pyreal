//! The dungeon maps close up: squares of a level's picture painted off the frame at the zoom they
//! are looked at, where the picture of the whole would be stretched. A square is kept while it is
//! one of the last looked at, and painted again once more of it is explored.

use std::sync::Arc;
use std::time::{Duration, Instant};

use super::dungeon::{Floors, Look, Seen};
use super::dungeon_paint::{self, Painted, Square};
use super::dungeon_view::View;
use crate::art::{Art, Image, Sprite};
use crate::draw::Rect;

/// The pixels a metre squares are painted at, each twice the one before.
const CLOSE: [u16; 5] = [3, 6, 12, 24, 48];
/// How many times larger than it is a picture is drawn before one painted closer takes its place:
/// the whole picture, and a square.
const STRETCHED: (f32, f32) = (1.25, 1.5);
/// The most squares one map is drawn of, and how many are kept.
const MOST: usize = 24;
const KEPT: usize = 32;
/// How many are painted at once.
const AT_ONCE: usize = 2;
/// How long a square is kept from making room for others, and how long it is kept unused.
const IN_USE: Duration = Duration::from_secs(1);
const UNUSED: Duration = Duration::from_secs(20);

/// Which square: of which part of which landblock, as which look draws it, under the fog or not.
type Of = ((u16, u16), Look, bool, Square);

#[derive(Debug)]
struct Kept {
    of: Of,
    /// Its picture's key with the art, or none where nothing is in it.
    key: Option<String>,
    /// How many rooms were known when what it shows of them, `near`, was last looked at.
    known: usize,
    near: Vec<(u16, bool)>,
    used: Instant,
}

/// A square being painted.
#[derive(Debug)]
struct Job {
    of: Of,
    known: usize,
    near: Vec<(u16, bool)>,
    job: std::thread::JoinHandle<Option<Image>>,
}

/// What a map's squares are painted from.
#[derive(Debug, Clone, Copy)]
pub(super) struct From<'f> {
    pub floors: &'f Arc<Floors>,
    pub look: Look,
    pub seen: Option<&'f Arc<Seen>>,
    /// The level painted whole as it is explored now; none while that is being painted.
    pub painted: Option<&'f Arc<Painted>>,
    /// What its pictures' keys start with.
    pub keys: &'static str,
}

/// The squares kept and those being painted.
#[derive(Debug, Default)]
pub(super) struct Close {
    kept: Vec<Kept>,
    jobs: Vec<Job>,
    serial: u64,
}

/// A piece of a map: its picture, or none for a piece of the whole's, and the part of the floors
/// it covers, in metres east and south of their north-west corner.
pub(super) type Piece = (Option<Sprite>, Rect);

impl Close {
    pub(super) const fn at_work(&self) -> bool {
        !self.jobs.is_empty()
    }

    /// Lets the squares go that no map has shown for a while.
    pub(super) fn rest(&mut self, art: &Art) {
        self.kept.retain(|k| {
            let keep = k.used.elapsed() < UNUSED;
            if let Some(key) = k.key.as_ref().filter(|_| !keep) {
                art.let_go(key);
            }
            keep
        });
    }

    /// The pieces `view` shows of the floors on `area`, and the squares it lacks begun; none where
    /// the whole's picture is close enough.
    pub(super) fn pieces(
        &mut self,
        art: &Art,
        from: From<'_>,
        view: &View,
        area: Rect,
    ) -> Option<Vec<Piece>> {
        self.take(art, from.keys);
        self.rest(art);
        let (n, squares) = squares(from.floors, view, area)?;
        let part = from.floors.part();
        let fog = from.seen.is_some();
        let mut out = Vec::with_capacity(squares.len());
        let mut lacking = Vec::new();
        for square in squares {
            let place = placed(square);
            let of = (part, from.look, fog, square);
            let found = self.find(of);
            if !found.is_some_and(|i| self.current(i, from)) {
                lacking.push(of);
            }
            if let Some(i) = found {
                if let Some(key) = &self.kept[i].key {
                    out.push((art.cached(key, || None), place));
                }
                continue;
            }
            // One painted less close stands in for it, or else the whole.
            let stands_in = (1..=n).find_map(|up| {
                let by = 1 << up;
                let wider = Square {
                    ppm: CLOSE[n - up],
                    col: square.col / by,
                    row: square.row / by,
                };
                let i = self.find((part, from.look, fog, wider))?;
                Some(self.kept[i].key.as_ref().and_then(|key| {
                    let sprite = art.cached(key, || None)?;
                    let share = |v: f32, of: f32, whole: f32| (v - of) / whole;
                    let round = placed(wider);
                    let (w, h) = (sprite.src.w, sprite.src.h);
                    let src = Rect::new(
                        share(place.x, round.x, round.w) * w,
                        share(place.y, round.y, round.h) * h,
                        place.w / round.w * w,
                        place.h / round.h * h,
                    );
                    Some(Sprite { src, ..sprite })
                }))
            });
            match stands_in {
                Some(Some(sprite)) => out.push((Some(sprite), place)),
                Some(None) => {}
                None => out.push((None, place)),
            }
        }
        self.begin(art, from, &lacking);
        Some(out)
    }

    /// The square `of` where it is kept, noted as used.
    fn find(&mut self, of: Of) -> Option<usize> {
        let i = self.kept.iter().position(|k| k.of == of)?;
        self.kept[i].used = Instant::now();
        Some(i)
    }

    /// Whether the `i`th square kept shows all that is explored of it.
    fn current(&mut self, i: usize, from: From<'_>) -> bool {
        let known = known(from.seen);
        let kept = &mut self.kept[i];
        if kept.known != known && kept.near == near(from.floors, from.seen, kept.of.3) {
            kept.known = known;
        }
        kept.known == known
    }

    /// Keeps a square that is done, one a frame.
    fn take(&mut self, art: &Art, keys: &str) {
        let Some(i) = self.jobs.iter().position(|j| j.job.is_finished()) else {
            return;
        };
        let Job {
            of,
            known,
            near,
            job,
        } = self.jobs.remove(i);
        let Ok(image) = job.join() else { return };
        if let Some(i) = self.kept.iter().position(|k| k.of == of) {
            if let Some(key) = self.kept.remove(i).key {
                art.let_go(&key);
            }
        }
        let key = image.and_then(|image| {
            self.serial += 1;
            let key = format!("dungeon.close.{keys}{}", self.serial);
            art.cached(&key, || Some(image)).map(|_| key)
        });
        self.kept.push(Kept {
            of,
            key,
            known,
            near,
            used: Instant::now(),
        });
    }

    /// Begins painting the first of `lacking` not begun, where there is room to keep them.
    fn begin(&mut self, art: &Art, from: From<'_>, lacking: &[Of]) {
        let Some(painted) = from.painted else { return };
        for of in lacking {
            if self.jobs.len() >= AT_ONCE {
                return;
            }
            if self.jobs.iter().any(|j| j.of == *of) {
                continue;
            }
            while self.kept.iter().filter(|k| k.key.is_some()).count() + self.jobs.len() >= KEPT {
                let oldest = self
                    .kept
                    .iter()
                    .enumerate()
                    .filter(|(_, k)| k.key.is_some() && k.used.elapsed() > IN_USE)
                    .min_by_key(|(_, k)| k.used)
                    .map(|(i, _)| i);
                let Some(oldest) = oldest else { return };
                if let Some(key) = self.kept.remove(oldest).key {
                    art.let_go(&key);
                }
            }
            let (floors, seen) = (Arc::clone(from.floors), from.seen.cloned());
            let (painted, look, square) = (Arc::clone(painted), from.look, of.3);
            let job = std::thread::Builder::new()
                .name("dungeon close".to_owned())
                .spawn(move || {
                    dungeon_paint::close(&floors, &painted, look, seen.as_deref(), square)
                });
            match job {
                Ok(job) => self.jobs.push(Job {
                    of: *of,
                    known: known(from.seen),
                    near: near(from.floors, from.seen, square),
                    job,
                }),
                Err(e) => tracing::warn!("the dungeon map's close thread did not start: {e}"),
            }
        }
    }
}

fn known(seen: Option<&Arc<Seen>>) -> usize {
    seen.map_or(usize::MAX, |s| s.rooms.len())
}

/// The part of the floors `square` covers, in metres from their north-west corner.
#[allow(clippy::cast_precision_loss)] // LINT-OK: dozens.
fn placed(square: Square) -> Rect {
    let side = square.metres();
    Rect::new(
        square.col as f32 * side,
        square.row as f32 * side,
        side,
        side,
    )
}

/// The rooms known that show in `square`, and whether each is explored or only seen into.
fn near(floors: &Floors, seen: Option<&Arc<Seen>>, square: Square) -> Vec<(u16, bool)> {
    let Some(seen) = seen else { return Vec::new() };
    let (x, y) = square.corner(floors);
    let (side, round) = (square.metres(), dungeon_paint::ROUND);
    floors
        .room_boxes()
        .iter()
        .filter(|(_, [w, s, e, n])| {
            *e > x - round && *w < x + side + round && *n > y - side - round && *s < y + round
        })
        .filter_map(|(room, _)| {
            let explored = seen.rooms.contains(room);
            (explored || seen.past.contains(room)).then_some((*room, explored))
        })
        .collect()
}

/// The squares `view` shows on `area`, those nearest its middle first, and the place of their
/// pixels a metre in [`CLOSE`]; none where the whole's picture is close enough.
fn squares(floors: &Floors, view: &View, area: Rect) -> Option<(usize, Vec<Square>)> {
    let (ppm, (w, h)) = floors.scale();
    let least = ppm * STRETCHED.0;
    if view.scale <= least {
        return None;
    }
    let enough = |c: &u16| f32::from(*c) > least && f32::from(*c) * STRETCHED.1 >= view.scale;
    let mut n = CLOSE.iter().position(enough).unwrap_or(CLOSE.len() - 1);
    let origin = floors.origin();
    loop {
        if f32::from(CLOSE[n]) <= least {
            return None;
        }
        let at = |col, row| Square {
            ppm: CLOSE[n],
            col,
            row,
        };
        let side = at(0, 0).metres();
        #[allow(
            clippy::cast_precision_loss,
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss
        )] // LINT-OK: dozens.
        let count = |pixels: usize| (pixels as f32 / ppm / side).ceil() as usize;
        let mut shown: Vec<(f32, Square)> = Vec::new();
        for (col, row) in (0..count(h)).flat_map(|row| (0..count(w)).map(move |col| (col, row))) {
            let square = at(col, row);
            let r = placed(square);
            let on = |x: f32, y: f32| view.on((origin.0 + x, origin.1 - y));
            let corners = [
                on(r.x, r.y),
                on(r.right(), r.y),
                on(r.x, r.bottom()),
                on(r.right(), r.bottom()),
            ];
            let over = |of: [f32; 4], from: f32, to: f32| {
                of.iter().any(|v| *v > from) && of.iter().any(|v| *v < to)
            };
            if over(corners.map(|c| c.0), area.x, area.right())
                && over(corners.map(|c| c.1), area.y, area.bottom())
            {
                let c = on(r.x + side / 2.0, r.y + side / 2.0);
                let (dx, dy) = (c.0 - view.middle.0, c.1 - view.middle.1);
                shown.push((dx * dx + dy * dy, square));
            }
        }
        if shown.len() <= MOST {
            shown.sort_by(|a, b| a.0.total_cmp(&b.0));
            return Some((n, shown.into_iter().map(|(_, s)| s).collect()));
        }
        n = n.checked_sub(1)?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    const LOOK: Look = Look {
        level: 0,
        all_levels: false,
    };
    const AREA: Rect = Rect {
        x: 0.0,
        y: 0.0,
        w: 1000.0,
        h: 800.0,
    };

    fn floors() -> Arc<Floors> {
        Arc::new(Floors::of_rooms(
            1,
            &[
                (0x100, (0.0, 0.0, 20.0, 20.0), 0.0),
                (0x101, (160.0, 0.0, 180.0, 20.0), 0.0),
            ],
        ))
    }

    fn at(centre: (f32, f32), scale: f32, heading: f32) -> View {
        View::new(centre, scale, (500.0, 400.0), heading)
    }

    fn seen(rooms: &[u16]) -> Arc<Seen> {
        Arc::new(Seen {
            rooms: rooms.iter().copied().collect(),
            past: BTreeSet::new(),
        })
    }

    #[test]
    fn a_closer_view_is_drawn_of_closer_squares_and_never_of_too_many() {
        let floors = floors();
        assert!(squares(&floors, &at((10.0, 10.0), 6.0, 0.0), AREA).is_none());
        let mut last = 0;
        for scale in [8.0, 17.0, 20.0, 40.0, 100.0] {
            for heading in [0.0, 45.0] {
                let view = at((10.0, 10.0), scale, heading);
                let (n, shown) = squares(&floors, &view, AREA).expect("closer than the whole");
                assert!(shown.len() <= MOST && !shown.is_empty());
                assert!(n >= last, "no less close at {scale}");
                last = n;
                let first = placed(shown[0]);
                let (x, y) = floors.origin();
                assert!(first.contains(10.0 - x, y - 10.0), "the middle's first");
            }
        }
        assert_eq!(CLOSE[last], 48);
        let vast = Rect::new(0.0, 0.0, 9000.0, 9000.0);
        let view = View::new((90.0, 10.0), 40.0, (4500.0, 4500.0), 0.0);
        let shown = squares(&floors, &view, vast).map_or(0, |(_, s)| s.len());
        assert!(shown <= MOST, "{shown} on a vast map");
    }

    #[test]
    fn a_square_is_painted_again_only_as_rooms_in_it_are_explored() {
        let floors = floors();
        let here = Square {
            ppm: 24,
            col: 0,
            row: 0,
        };
        let before = near(&floors, Some(&seen(&[0x100])), here);
        assert_eq!(before, [(0x100, true)]);
        assert_eq!(before, near(&floors, Some(&seen(&[0x100, 0x101])), here));
        assert_ne!(before, near(&floors, Some(&seen(&[])), here));
    }

    #[test]
    fn the_whole_stands_in_until_a_square_is_painted_and_few_are_kept() {
        let art = Art::new(Arc::new(crate::pieces::Pieces::built_in()));
        let floors = floors();
        let painted = Arc::new(dungeon_paint::paint(&floors, 0, None));
        let from = From {
            floors: &floors,
            look: LOOK,
            seen: None,
            painted: Some(&painted),
            keys: "",
        };
        let mut close = Close::default();
        let view = at((10.0, 10.0), 17.0, 0.0);
        let first = close.pieces(&art, from, &view, AREA).expect("squares");
        assert!(first.iter().all(|(sprite, _)| sprite.is_none()));
        let mut pieces = first;
        for _ in 0..4000 {
            pieces = close.pieces(&art, from, &view, AREA).expect("squares");
            if !close.at_work() {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(!pieces.is_empty() && pieces.iter().all(|(sprite, _)| sprite.is_some()));
        // Closer still, the squares kept stand in for those not painted yet.
        let closer = at((10.0, 10.0), 30.0, 0.0);
        let pieces = close.pieces(&art, from, &closer, AREA).expect("squares");
        assert!(pieces.iter().all(|(sprite, _)| sprite.is_some()));
        assert!(close.kept.len() <= KEPT);
    }
}
