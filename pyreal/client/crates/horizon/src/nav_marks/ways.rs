//! The ways a route's legs are walked: the walker's own plan of the leg being walked, read as it
//! stands each frame, and the ways of the legs walked before. A leg is known by its ends, so what
//! is known of it lasts while the route is edited round it, and is read either way along.

use pyreal_primitives::num::math;
use pyreal_primitives::Position;

use super::{flat, global};

/// How far a walk's goal may lie from the route's point for the walk to be the leg to it, metres:
/// a walk stops short of a trap's plate and is taken to the nearest place to stand.
const GOAL_NEAR: f32 = 6.0;
/// How far from the line between a leg's ends the character may stand as the leg begins, metres,
/// for the leg to be walked from the point before it.
const LEG_NEAR: f32 = 15.0;
/// How far a corner left out may lie from the line drawn, metres: over the ground, and in height
/// indoors and outdoors, where the line lies on the land.
const OFF_LINE: f32 = 0.4;
const OFF_HEIGHT: f32 = 0.35;
const OFF_HEIGHT_OUTDOORS: f32 = 1.0;
/// The most corners kept behind the character, and the most places of the way ahead read at once,
/// so that working out a line never holds a frame.
const BEHIND_MOST: usize = 64;
const AHEAD_MOST: usize = 160;
/// The most legs whose ways are remembered, the newest.
pub const LEGS_MOST: usize = 256;

/// What the walker does this frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Walker<'a> {
    /// It stands, fights, or plans its way: the way known stays.
    Resting,
    /// It walks straight to the place.
    Straight(&'a Position),
    /// It walks `way` (from the corner passed last) to `goal`.
    Round {
        way: &'a [Position],
        goal: &'a Position,
    },
}

/// A corner of a leg's way, with how far along the leg it lies, metres.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Corner {
    pub at: Position,
    pub along: f32,
}

/// The leg being walked.
#[derive(Debug, Clone, PartialEq)]
struct Leg {
    /// The point before it, where it is walked from there.
    from: Option<Position>,
    to: Position,
    /// The corners passed, and the walker's way from the one passed last.
    behind: Vec<Position>,
    way: Vec<Position>,
    /// Whether the walker has set out on it.
    walked: bool,
    corners: Vec<Corner>,
    /// The first of `corners` still ahead.
    ahead: usize,
    /// How long the leg is along them, metres.
    length: f32,
}

/// A leg walked before: its corners between its ends.
#[derive(Debug, Clone, PartialEq)]
struct Walked {
    from: Position,
    to: Position,
    corners: Vec<Corner>,
    length: f32,
}

/// The ways of a route's legs.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Ways {
    leg: Option<Leg>,
    walked: std::collections::VecDeque<Walked>,
}

/// The way of the leg being walked, as it is drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Going<'a> {
    pub from: Option<Position>,
    pub corners: &'a [Corner],
    pub ahead: usize,
    pub length: f32,
}

impl Ways {
    /// The walker's frame: the point walked to next (`to`, none while the route is not walked) and
    /// the point `before` it, with the character at `here`.
    pub fn follow(
        &mut self,
        to: Option<Position>,
        before: Option<Position>,
        walker: Walker<'_>,
        here: &Position,
    ) {
        let Some(to) = to else {
            self.leg = None;
            return;
        };
        if self.leg.as_ref().is_none_or(|l| l.to != to) {
            let done = self.leg.take();
            let from = done.as_ref().map(|l| l.to).or(before);
            if let Some(l) = done {
                self.remember(l);
            }
            self.leg = Some(Leg {
                from: from.filter(|f| *f != to && off_line(here, f, &to).0 <= LEG_NEAR),
                to,
                behind: Vec::new(),
                way: Vec::new(),
                walked: false,
                corners: Vec::new(),
                ahead: 0,
                length: 0.0,
            });
        }
        if let Some(l) = self.leg.as_mut() {
            l.follow(walker, here);
        }
    }

    fn remember(&mut self, l: Leg) {
        let (Some(from), true) = (l.from, l.walked) else {
            return;
        };
        self.walked
            .retain(|w| (w.from, w.to) != (from, l.to) && (w.to, w.from) != (from, l.to));
        if self.walked.len() == LEGS_MOST {
            self.walked.pop_front();
        }
        self.walked.push_back(Walked {
            from,
            to: l.to,
            corners: l.corners,
            length: l.length,
        });
    }

    /// The leg being walked, where the walker goes round or has gone round something on it.
    #[must_use]
    pub fn going(&self) -> Option<Going<'_>> {
        let l = self.leg.as_ref().filter(|l| !l.corners.is_empty())?;
        Some(Going {
            from: l.from,
            corners: &l.corners,
            ahead: l.ahead,
            length: l.length,
        })
    }

    /// Whether the leg from `a` to `b` is the one being walked.
    #[must_use]
    pub fn walks(&self, a: &Position, b: &Position) -> bool {
        self.leg
            .as_ref()
            .is_some_and(|l| l.to == *b && l.from == Some(*a) || l.to == *a && l.from == Some(*b))
    }

    /// The corners between `a` and `b` as the leg was walked, from `a`, into `out` (emptied
    /// first), and how long it is; none for a leg not walked yet. The leg being walked is known
    /// too, one walked straight has no corners.
    pub fn known(&self, a: &Position, b: &Position, out: &mut Vec<Corner>) -> Option<f32> {
        out.clear();
        let now = self
            .leg
            .as_ref()
            .filter(|l| l.walked)
            .and_then(|l| Some((l.from?, l.to, l.corners.as_slice(), l.length)));
        let (from, _, corners, length) = now
            .into_iter()
            .chain(
                self.walked
                    .iter()
                    .rev()
                    .map(|w| (w.from, w.to, w.corners.as_slice(), w.length)),
            )
            .find(|(f, t, ..)| (f, t) == (a, b) || (f, t) == (b, a))?;
        if from == *a {
            out.extend_from_slice(corners);
        } else {
            out.extend(corners.iter().rev().map(|c| Corner {
                at: c.at,
                along: length - c.along,
            }));
        }
        Some(length)
    }
}

impl Leg {
    fn follow(&mut self, walker: Walker<'_>, here: &Position) {
        match walker {
            Walker::Round { way, goal } if flat(goal, &self.to) <= GOAL_NEAR => {
                self.walked = true;
                // While it plans, the way is its goal alone.
                if way.len() < 2 || way == self.way {
                    return;
                }
                let dropped = self.way.len().saturating_sub(way.len());
                if !self.way.is_empty() && self.way[dropped..] == *way {
                    self.behind.extend_from_slice(&self.way[..dropped]);
                } else {
                    // A new plan starts where the character stood as it was asked for.
                    self.behind.extend(self.way.first());
                }
                self.way = way.to_vec();
            }
            Walker::Straight(goal) if flat(goal, &self.to) <= GOAL_NEAR => {
                self.walked = true;
                if self.way.is_empty() {
                    return;
                }
                self.behind.extend(self.way.first());
                self.behind.push(*here);
                self.way.clear();
            }
            _ => return,
        }
        if self.behind.len() > BEHIND_MOST {
            let kept = simplified(&self.behind);
            let old = kept.len().saturating_sub(BEHIND_MOST / 2);
            self.behind = kept[old..].iter().map(|&i| self.behind[i]).collect();
        }
        self.lay();
    }

    /// Work out the corners from the way walked and the way ahead.
    fn lay(&mut self) {
        let lead = usize::from(self.from.is_some());
        let line: Vec<Position> = self
            .from
            .into_iter()
            .chain(self.behind.iter().copied())
            .chain(self.way.iter().take(AHEAD_MOST).copied())
            .chain([self.to])
            .collect();
        let kept = simplified(&line);
        // The corner passed last leads `way`.
        let ahead_from = if self.way.is_empty() {
            line.len()
        } else {
            lead + self.behind.len() + 1
        };
        self.corners.clear();
        self.length = 0.0;
        let mut last: Option<Position> = None;
        for &i in &kept {
            self.length += last.map_or(0.0, |p| flat(&p, &line[i]));
            last = Some(line[i]);
            if i >= lead && i + 1 < line.len() {
                self.corners.push(Corner {
                    at: line[i],
                    along: self.length,
                });
            }
        }
        self.ahead = kept
            .iter()
            .filter(|&&i| i >= lead && i + 1 < line.len() && i < ahead_from)
            .count();
    }
}

/// How far `p` lies from the line `a` to `b`: over the ground, and in height, metres.
fn off_line(p: &Position, a: &Position, b: &Position) -> (f32, f32) {
    let (p, a, b) = (global(p), global(a), global(b));
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 1e-6 {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (
        math::hypotf(p.0 - a.0 - dx * t, p.1 - a.1 - dy * t),
        (p.2 - a.2 - (b.2 - a.2) * t).abs(),
    )
}

/// The places of `line` that keep its shape (Douglas and Peucker's way), by index: its ends, and
/// each corner farther off the line drawn without it than [`OFF_LINE`] and the heights allow.
fn simplified(line: &[Position]) -> Vec<usize> {
    if line.is_empty() {
        return Vec::new();
    }
    let mut kept = vec![0];
    let mut spans = vec![(0, line.len() - 1)];
    while let Some((a, b)) = spans.pop() {
        let worst = (a + 1..b)
            .map(|i| {
                let (off, high) = off_line(&line[i], &line[a], &line[b]);
                let most = if line[i].cell.is_outdoor() {
                    OFF_HEIGHT_OUTDOORS
                } else {
                    OFF_HEIGHT
                };
                (i, (off / OFF_LINE).max(high / most))
            })
            .max_by(|x, y| x.1.total_cmp(&y.1));
        match worst.filter(|w| w.1 > 1.0) {
            // The nearer half is done first, so the places come in order.
            Some((i, _)) => spans.extend([(i, b), (a, i)]),
            None if b > a => kept.push(b),
            None => {}
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;
    use pyreal_primitives::{CellId, Frame, Quat, Vec3};

    fn at(x: f32, y: f32) -> Position {
        Position {
            cell: CellId(0xA9B4_0001),
            frame: Frame::new(Vec3::new(x, y, 50.0), Quat::IDENTITY),
        }
    }

    fn places(corners: &[Corner]) -> Vec<(f32, f32)> {
        corners
            .iter()
            .map(|c| (c.at.frame.origin.x, c.at.frame.origin.y))
            .collect()
    }

    fn round<'a>(way: &'a [Position], goal: &'a Position) -> Walker<'a> {
        Walker::Round { way, goal }
    }

    #[test]
    fn a_leg_shows_the_walkers_way_and_keeps_its_line_as_the_corners_are_passed() {
        let (a, b) = (at(0.0, 0.0), at(40.0, 0.0));
        let mut ways = Ways::default();
        // Still planning: nothing to show but the straight leg.
        ways.follow(Some(b), Some(a), round(&[b], &b), &a);
        assert!(ways.going().is_none() && ways.walks(&a, &b));
        // Round something: the step at 5 m lies on the line and is left out.
        let way = [
            at(0.0, 0.0),
            at(5.0, 5.0),
            at(10.0, 10.0),
            at(30.0, 10.0),
            b,
        ];
        ways.follow(Some(b), Some(a), round(&way, &b), &a);
        let first = ways.going().expect("a way").corners.to_vec();
        assert_eq!(places(&first), [(10.0, 10.0), (30.0, 10.0)]);
        assert_eq!(ways.going().expect("a way").ahead, 0);
        assert!((first[1].along - 34.142).abs() < 0.01);
        ways.follow(Some(b), Some(a), round(&way[2..], &b), &at(12.0, 10.0));
        let now = ways.going().expect("a way");
        assert_eq!(now.corners, first, "the line stays where it was");
        assert_eq!(now.ahead, 1);
    }

    #[test]
    fn a_new_plan_takes_the_old_ones_place_from_where_the_character_stood() {
        let (a, b) = (at(0.0, 0.0), at(40.0, 0.0));
        let mut ways = Ways::default();
        let old = [at(0.0, 0.0), at(10.0, 10.0), b];
        ways.follow(Some(b), Some(a), round(&old, &b), &a);
        let new = [at(8.0, 8.0), at(8.0, -10.0), b];
        ways.follow(Some(b), Some(a), round(&new, &b), &at(8.0, 8.0));
        let now = ways.going().expect("a way");
        assert_eq!(places(now.corners), [(8.0, 8.0), (8.0, -10.0)]);
        assert_eq!(now.ahead, 1);
        // Resting, or walking elsewhere (to loot), it stays; walking straight on, the rest goes.
        ways.follow(Some(b), Some(a), Walker::Resting, &at(8.0, -9.0));
        let loot = at(20.0, 60.0);
        ways.follow(Some(b), Some(a), Walker::Straight(&loot), &at(8.0, -9.0));
        assert_eq!(ways.going().expect("a way").corners.len(), 2);
        ways.follow(Some(b), Some(a), Walker::Straight(&b), &at(8.0, 0.0));
        let now = ways.going().expect("the way walked");
        assert_eq!(places(now.corners), [(8.0, 8.0), (8.0, 0.0)]);
        assert_eq!(now.ahead, 2);
    }

    #[test]
    fn a_leg_walked_is_known_both_ways_along_and_one_not_walked_is_not() {
        let (a, b, c) = (at(0.0, 0.0), at(40.0, 0.0), at(80.0, 0.0));
        let mut ways = Ways::default();
        let way = [at(0.0, 0.0), at(10.0, 10.0), b];
        ways.follow(Some(b), Some(a), round(&way, &b), &a);
        ways.follow(Some(c), Some(b), Walker::Resting, &b);
        let mut out = Vec::new();
        let length = ways.known(&a, &b, &mut out).expect("walked");
        assert_eq!(places(&out), [(10.0, 10.0)]);
        let first = out[0].along;
        ways.known(&b, &a, &mut out).expect("walked");
        assert!((out[0].along - (length - first)).abs() < 1e-4);
        assert!(ways.known(&b, &c, &mut out).is_none(), "not set out yet");
        ways.follow(Some(c), Some(b), Walker::Straight(&c), &b);
        ways.follow(Some(a), Some(c), Walker::Resting, &c);
        assert!(ways.known(&b, &c, &mut out).is_some() && out.is_empty());
        // The route stopped: what was walked stays known, and no leg is walked.
        ways.follow(None, None, Walker::Resting, &c);
        assert!(ways.going().is_none() && ways.known(&a, &b, &mut out).is_some());
    }

    #[test]
    fn a_way_of_very_many_corners_is_read_a_part_at_a_time() {
        let zigzag: Vec<Position> = (0..800u16)
            .map(|i| at(f32::from(i) * 10.0, f32::from(i % 2) * 8.0))
            .collect();
        let goal = zigzag[799];
        let mut ways = Ways::default();
        for i in 0..799 {
            ways.follow(
                Some(goal),
                Some(zigzag[0]),
                round(&zigzag[i..], &goal),
                &zigzag[i],
            );
            let now = ways.going().expect("a way");
            assert!(now.corners.len() <= BEHIND_MOST + AHEAD_MOST);
            // The next corner is always the one the walker heads for.
            assert_eq!(
                now.corners.get(now.ahead).map_or(goal, |c| c.at),
                zigzag[i + 1]
            );
        }
    }

    #[test]
    fn a_leg_joined_from_elsewhere_starts_where_its_way_does() {
        let (a, b) = (at(0.0, 0.0), at(40.0, 0.0));
        let here = at(20.0, 60.0);
        let mut ways = Ways::default();
        let way = [here, at(35.0, 40.0), b];
        ways.follow(Some(b), Some(a), round(&way, &b), &here);
        let now = ways.going().expect("a way");
        assert_eq!(now.from, None);
        assert_eq!(places(now.corners), [(20.0, 60.0), (35.0, 40.0)]);
        assert_eq!(now.ahead, 1);
        assert!(!ways.walks(&a, &b));
    }

    #[test]
    fn a_stair_keeps_its_foot_and_head_indoors_and_a_rise_of_the_land_is_left_out() {
        let step = |x: f32, z: f32, cell: u32| Position {
            cell: CellId(cell),
            frame: Frame::new(Vec3::new(x, 0.0, z), Quat::IDENTITY),
        };
        let stair = |cell: u32| {
            [(0.0, 0.0), (10.0, 0.0), (13.0, 0.9), (23.0, 0.9)].map(|(x, z)| step(x, z, cell))
        };
        assert_eq!(simplified(&stair(0x01D9_0105)), [0, 1, 2, 3]);
        assert_eq!(simplified(&stair(0xA9B4_0001)), [0, 3]);
        assert!(simplified(&[]).is_empty());
    }
}
