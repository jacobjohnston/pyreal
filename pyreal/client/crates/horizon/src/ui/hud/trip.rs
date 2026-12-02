//! The trip under way on the radar: the way still to go as a gold line from the middle, cut at the
//! rim with a dot where it leaves, and a ring on the trip's end while it is in reach.

use super::Hud;
use crate::draw::Rect;
use crate::ui::awareness::{ring, stroke};
use crate::ui::game::GameState;
use crate::ui::paint::Painter;
use crate::ui::waypoint::METRES_PER_UNIT;

/// The way's gold, and the dark under it.
const GOLD: u32 = 0xFFF3_D36C;
const DARK: u32 = 0xFF20_1808;

impl Hud {
    /// The trip on the minimap `r` turned to `heading` with `range` metres to its rim. Each piece
    /// drawn is kept in [`Hud::trip_on_radar`].
    pub(super) fn minimap_trip(
        &mut self,
        p: &mut Painter<'_>,
        state: &GameState,
        (r, heading, range): (Rect, f32, f32),
    ) {
        self.trip_on_radar.clear();
        let t = &state.travel;
        let Some(here) = state.here else {
            return;
        };
        if !t.going || t.route.is_empty() || state.in_dungeon || state.teleporting {
            return;
        }
        let k = p.scale;
        let centre = (r.x + r.w / 2.0, r.y + r.h / 2.0);
        let radius = r.w / 2.0 - 16.0 * k;
        let turn = heading.to_radians();
        let on_radar = |(ns, ew): (f64, f64)| {
            let north = (ns - here.0) * METRES_PER_UNIT;
            let east = (ew - here.1) * METRES_PER_UNIT;
            #[allow(clippy::cast_possible_truncation)] // LINT-OK: within the world.
            let (a, reach) = (
                pyreal_primitives::num::math::atan2(east, north) as f32 - turn,
                (pyreal_primitives::num::math::hypot(north, east) as f32) / range,
            );
            (
                centre.0 + pyreal_primitives::num::math::sinf(a) * reach * radius,
                centre.1 - pyreal_primitives::num::math::cosf(a) * reach * radius,
            )
        };
        let mut points = vec![centre];
        points.extend(t.route.iter().copied().map(on_radar));
        for pair in points.windows(2) {
            let Some((a, b, leaves)) = in_disc(pair[0], pair[1], centre, radius) else {
                continue;
            };
            stroke(p, a, b, 3.5 * k, DARK);
            stroke(p, a, b, 2.0 * k, GOLD);
            self.trip_on_radar.push([a, b]);
            if leaves {
                ring(p, b, 3.0 * k, 2.5 * k, GOLD, false);
                break;
            }
        }
        // The trip's end, while it is on the radar.
        if let Some(end) = points.last().copied() {
            let d = pyreal_primitives::num::math::hypotf(end.0 - centre.0, end.1 - centre.1);
            if points.len() > 1 && d <= radius {
                ring(p, end, 6.0 * k, 2.0 * k, GOLD, false);
            }
        }
    }
}

/// A point on the screen.
type Point = (f32, f32);

/// The part of the line from `a` to `b` inside the disc at `c` of radius `rad`, and whether it
/// leaves the disc at its end.
fn in_disc(a: Point, b: Point, c: Point, rad: f32) -> Option<(Point, Point, bool)> {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let (fx, fy) = (a.0 - c.0, a.1 - c.1);
    let qa = dx * dx + dy * dy;
    let qb = 2.0 * (fx * dx + fy * dy);
    let qc = fx * fx + fy * fy - rad * rad;
    if qa <= f32::EPSILON {
        return None;
    }
    let disc = qb * qb - 4.0 * qa * qc;
    if disc < 0.0 {
        return None;
    }
    let root = disc.sqrt();
    let t0 = ((-qb - root) / (2.0 * qa)).max(0.0);
    let t1 = (-qb + root) / (2.0 * qa);
    if t0 >= 1.0 || t1 <= 0.0 || t1 <= t0 {
        return None;
    }
    let at = |t: f32| (a.0 + dx * t, a.1 + dy * t);
    Some((at(t0), at(t1.min(1.0)), t1 < 1.0))
}

#[cfg(test)]
mod tests {
    use super::in_disc;

    #[test]
    fn a_line_is_cut_where_it_leaves_the_disc() {
        let (a, b, leaves) = in_disc((0.0, 0.0), (0.0, -20.0), (0.0, 0.0), 10.0).expect("inside");
        assert_eq!(a, (0.0, 0.0));
        assert!((b.1 + 10.0).abs() < 1e-4 && leaves);
        let (_, b, leaves) = in_disc((0.0, 0.0), (3.0, 4.0), (0.0, 0.0), 10.0).expect("inside");
        assert_eq!(b, (3.0, 4.0));
        assert!(!leaves);
        assert!(in_disc((20.0, 0.0), (30.0, 0.0), (0.0, 0.0), 10.0).is_none());
    }
}
