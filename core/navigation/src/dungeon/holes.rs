//! RynthAi's walk round holes and placed objects (`DungeonPathfinder.Holes`). The walks are laid
//! on the dungeon map from opening to opening, and nothing there looks at the floor inside a
//! cell, so a leg could run straight over a pit or through an altar. Each leg whose straight line
//! leaves the floor it is on, or goes through something the cells place, is replaced by a walk
//! round on the floor: an A* over floor samples half a metre apart in a box round the leg, at the
//! floor's own height and clear of walls and floor edges, pulled straight wherever a leg stays on
//! the floor and keeps that clearance. A walk round may start inside something placed and cross
//! its samples on the way out. With no way round the leg stays as laid and the count says so.

use super::geometry::DungeonGeometry;
use super::order::NetHeap;
use super::pathfinder::{PatrolLog, PatrolPoint};
use pyreal_primitives::num::to_i32_f64;

/// A test every leg of a walk round must pass.
pub(crate) type LegCheck<'a> = &'a dyn Fn(&PatrolPoint, &PatrolPoint) -> bool;

/// A diagonal step's length in samples, as RynthAi writes it.
#[allow(clippy::approx_constant)]
const DIAGONAL: f64 = 1.414_213_56;

/// The grid, and the samples along a leg, in metres (`HoleSample`).
pub(crate) const HOLE_SAMPLE: f64 = 0.5;
/// Floor heights this far apart are one walkable step (`HoleStep`).
pub(crate) const HOLE_STEP: f64 = 0.6;
/// A grid sample keeps this clear of walls and floor edges (`HoleKeepOff`).
const HOLE_KEEP_OFF: f64 = 0.6;
/// The box round the leg, each way (`HolePad`).
const HOLE_PAD: f64 = 10.0;
/// The most samples a walk round looks at (`HoleMaxGrid`).
const HOLE_MAX_GRID: i64 = 160 * 160;
/// A walk point's floor is looked for this far above or below it (`HoleStartBand`).
pub(crate) const HOLE_START_BAND: f64 = 3.0;

/// Replaces each leg of `pts` that leaves the floor, or with `objects_only` each leg through
/// something placed, by a walk round on the floor (`WalkRoundHoles`). Returns how many legs it
/// walked round, and adds them and the legs with no way round to the log's counts. `accept`, when
/// given, must take every leg of a walk round or the leg stays as laid with no way round.
pub(crate) fn walk_round_holes(
    pts: &mut Vec<PatrolPoint>,
    geo: &DungeonGeometry,
    objects_only: bool,
    accept: Option<LegCheck<'_>>,
    log: &mut PatrolLog,
) -> i32 {
    log.begin_holes();
    let walked = walk_round_holes_counted(pts, geo, objects_only, accept, log);
    log.end_holes();
    walked
}

fn walk_round_holes_counted(
    pts: &mut Vec<PatrolPoint>,
    geo: &DungeonGeometry,
    objects_only: bool,
    accept: Option<LegCheck<'_>>,
    log: &mut PatrolLog,
) -> i32 {
    if !log.holes_enabled || pts.len() < 2 || (objects_only && geo.placed_count() == 0) {
        return 0;
    }
    let mut walked = 0;
    let mut out = Vec::with_capacity(pts.len() + 16);
    out.push(pts[0]);
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let straight = if objects_only {
            !super::pathfinder::leg_meets_placed(geo, a.x, a.y, a.z, b.x, b.y, b.z)
        } else {
            on_floor_all(geo, a.x, a.y, a.z, b.x, b.y, b.z)
        };
        if straight {
            out.push(b);
            continue;
        }
        let mut laid: Option<Vec<PatrolPoint>> =
            floor_path(geo, a.x, a.y, a.z, b.x, b.y, b.z).map(|round| {
                round
                    .into_iter()
                    .map(|(x, y, z)| log.point(x, y, z, false))
                    .collect()
            });
        if let (Some(l), Some(acc)) = (&laid, accept) {
            let mut from = a;
            let mut ok = true;
            for p in l.iter().copied().chain(std::iter::once(b)) {
                if !acc(&from, &p) {
                    ok = false;
                    break;
                }
                from = p;
            }
            if !ok {
                laid = None;
            }
        }
        let Some(laid) = laid else {
            log.holes_left += 1;
            out.push(b);
            continue;
        };
        log.holes_walked_round += 1;
        walked += 1;
        out.extend(laid);
        out.push(b);
    }
    if walked > 0 {
        *pts = out;
    }
    walked
}

/// The straight walk `a` to `b` stays on the floor all the way (`LegOnFloor`).
#[must_use]
pub fn leg_on_floor(geo: &DungeonGeometry, a: &PatrolPoint, b: &PatrolPoint) -> bool {
    on_floor_all(geo, a.x, a.y, a.z, b.x, b.y, b.z)
}

/// The straight walk goes through something the cells place on the floor it follows
/// (`ThroughPlaced`). A stretch with no floor under it is no concern here.
pub(crate) fn through_placed(
    geo: &DungeonGeometry,
    ax: f64,
    ay: f64,
    az: f64,
    bx: f64,
    by: f64,
    bz: f64,
) -> bool {
    let (dx, dy) = (bx - ax, by - ay);
    let len = (dx * dx + dy * dy).sqrt();
    if len < HOLE_SAMPLE {
        return false;
    }
    let mut zf = geo
        .try_floor_height(ax, ay, az, HOLE_START_BAND)
        .unwrap_or(az);
    let steps = to_i32_f64((len / HOLE_SAMPLE).ceil());
    for s in 1..steps {
        let t = f64::from(s) / f64::from(steps);
        let (x, y) = (ax + dx * t, ay + dy * t);
        let Some(h) = geo
            .try_floor_height(x, y, zf, HOLE_STEP)
            .or_else(|| geo.try_floor_height(x, y, az + (bz - az) * t, HOLE_STEP))
        else {
            continue;
        };
        zf = h;
        if geo.inside_placed(x, y, h) {
            return true;
        }
    }
    false
}

/// The straight walk stays on the floor all the way, every sample with a floor within a step of
/// the last one's, and goes through nothing placed (`OnFloorAll`).
pub(crate) fn on_floor_all(
    geo: &DungeonGeometry,
    ax: f64,
    ay: f64,
    az: f64,
    bx: f64,
    by: f64,
    bz: f64,
) -> bool {
    let (dx, dy) = (bx - ax, by - ay);
    let len = (dx * dx + dy * dy).sqrt();
    if len < HOLE_SAMPLE {
        return true;
    }
    // A point's height can be off a little.
    let mut zf = geo
        .try_floor_height(ax, ay, az, HOLE_START_BAND)
        .unwrap_or(az);
    let steps = to_i32_f64((len / HOLE_SAMPLE).ceil());
    for s in 1..=steps {
        let t = f64::from(s) / f64::from(steps);
        let (x, y) = (ax + dx * t, ay + dy * t);
        let Some(h) = geo.try_floor_height(x, y, zf, HOLE_STEP) else {
            // The far end on another level, the leg's own end: a stair the samples skipped.
            return s == steps
                && (bz - zf).abs() <= 1.5
                && geo.try_floor_height(x, y, bz, HOLE_STEP).is_some();
        };
        if s < steps && geo.inside_placed(x, y, h) {
            return false;
        }
        zf = h;
    }
    true
}

/// Grid states: not looked at, floor and clear, no.
const UNKNOWN: u8 = 0;
const FLOOR: u8 = 1;
const NO: u8 = 2;

/// An A* round on the floor from `a` to `b`, the points between pulled straight, or `None` with no
/// way (`FloorPath`).
#[allow(clippy::too_many_lines)]
fn floor_path(
    geo: &DungeonGeometry,
    ax: f64,
    ay: f64,
    az: f64,
    bx: f64,
    by: f64,
    bz: f64,
) -> Option<Vec<(f64, f64, f64)>> {
    let pad = HOLE_PAD;
    let (x0, y0) = (ax.min(bx) - pad, ay.min(by) - pad);
    let nx = to_i32_f64((((bx - ax).abs() + 2.0 * pad) / HOLE_SAMPLE).ceil()) + 1;
    let ny = to_i32_f64((((by - ay).abs() + 2.0 * pad) / HOLE_SAMPLE).ceil()) + 1;
    if i64::from(nx) * i64::from(ny) > HOLE_MAX_GRID || nx <= 0 || ny <= 0 {
        return None;
    }
    let (nxu, nyu) = (usize::try_from(nx).ok()?, usize::try_from(ny).ok()?);
    let len = nxu * nyu;
    let gx = |i: usize| x0 + f64::from(u32::try_from(i).unwrap_or(0)) * HOLE_SAMPLE;
    let gy = |j: usize| y0 + f64::from(u32::try_from(j).unwrap_or(0)) * HOLE_SAMPLE;
    let round_idx = |v: f64| to_i32_f64(v.round_ties_even());
    let (si, sj) = (
        round_idx((ax - x0) / HOLE_SAMPLE),
        round_idx((ay - y0) / HOLE_SAMPLE),
    );
    let (ti, tj) = (
        round_idx((bx - x0) / HOLE_SAMPLE),
        round_idx((by - y0) / HOLE_SAMPLE),
    );
    let idx = |i: i32, j: i32| -> Option<usize> {
        if i < 0 || j < 0 || i >= nx || j >= ny {
            None
        } else {
            usize::try_from(j * nx + i).ok()
        }
    };
    let (start, goal) = (idx(si, sj)?, idx(ti, tj)?);

    let mut height = vec![0.0f64; len];
    let mut state = vec![UNKNOWN; len];
    let mut g = vec![f64::MAX; len];
    let mut from: Vec<Option<usize>> = vec![None; len];

    let sh = geo
        .try_floor_height(ax, ay, az, HOLE_START_BAND)
        .unwrap_or(az);
    height[start] = sh;
    state[start] = FLOOR;
    g[start] = 0.0;

    // A start inside something placed: the boxes of what it stands in, with the ring a sample keeps
    // off them, where the walk may cross their samples on its way out.
    let mut esc: Option<Vec<bool>> = None;
    let mut esc_state: Option<Vec<u8>> = None;
    let (mut ex0, mut ey0, mut ex1, mut ey1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    if geo.placed_count() > 0 && geo.inside_placed(ax, ay, sh) {
        for o in geo.placed_near(ax, ay, 0.0) {
            ex0 = ex0.min(o.2);
            ey0 = ey0.min(o.3);
            ex1 = ex1.max(o.4);
            ey1 = ey1.max(o.5);
        }
        if ex0 <= ex1 {
            let ring = HOLE_KEEP_OFF + HOLE_SAMPLE;
            ex0 -= ring;
            ey0 -= ring;
            ex1 += ring;
            ey1 += ring;
            let mut e = vec![false; len];
            e[start] = true;
            esc = Some(e);
            esc_state = Some(vec![UNKNOWN; len]);
        }
    }

    // Floor at a step from `from_h` and clear of walls and edges, the goal only its floor.
    let walkable = |state: &mut Vec<u8>,
                    height: &mut Vec<f64>,
                    i: i32,
                    j: i32,
                    from_h: f64,
                    is_goal: bool|
     -> Option<f64> {
        let k = idx(i, j)?;
        let (x, y) = (gx(k % nxu), gy(k / nxu));
        let h = geo.try_floor_height(x, y, from_h, HOLE_STEP)?;
        if is_goal {
            return Some(h);
        }
        if state[k] == NO {
            return None;
        }
        if state[k] == FLOOR && (height[k] - h).abs() < 0.05 {
            return Some(h);
        }
        if geo.clearance_memo(x, y, h, HOLE_KEEP_OFF + 0.1) < HOLE_KEEP_OFF {
            state[k] = NO;
            return None;
        }
        state[k] = FLOOR;
        height[k] = h;
        Some(h)
    };
    // On the way out of what the start stands in: a floor sample in its box, not in a wall.
    let escapes = |esc_state: &mut Option<Vec<u8>>, i: i32, j: i32, from_h: f64| -> Option<f64> {
        let es = esc_state.as_mut()?;
        let k = idx(i, j)?;
        let (x, y) = (gx(k % nxu), gy(k / nxu));
        if x < ex0 || x > ex1 || y < ey0 || y > ey1 {
            return None;
        }
        let h = geo.try_floor_height(x, y, from_h, HOLE_STEP)?;
        if es[k] == UNKNOWN {
            es[k] = if geo.inside_placed(x, y, h)
                || geo.clearance_memo(x, y, h, HOLE_KEEP_OFF + 0.1) > 0.05
            {
                FLOOR
            } else {
                NO
            };
        }
        (es[k] == FLOOR).then_some(h)
    };

    let mut open = NetHeap::new();
    open.enqueue(start, hole_dist(ax, ay, bx, by));
    let mut closed = vec![false; len];
    const DI: [i32; 8] = [1, -1, 0, 0, 1, 1, -1, -1];
    const DJ: [i32; 8] = [0, 0, 1, -1, 1, -1, 1, -1];
    let mut reached = false;
    let mut expanded: i64 = 0;
    while let Some((k, _)) = open.dequeue() {
        if closed[k] {
            continue;
        }
        closed[k] = true;
        if k == goal {
            reached = true;
            break;
        }
        expanded += 1;
        if expanded > HOLE_MAX_GRID {
            break;
        }
        let (ci, cj) = (
            i32::try_from(k % nxu).unwrap_or(0),
            i32::try_from(k / nxu).unwrap_or(0),
        );
        for d in 0..8 {
            let (i2, j2) = (ci + DI[d], cj + DJ[d]);
            let Some(k2) = idx(i2, j2) else {
                continue;
            };
            if closed[k2] {
                continue;
            }
            let is_goal = k2 == goal;
            // Still on the way out of what the start stands in.
            let leaving = esc.as_ref().is_some_and(|e| e[k]);
            let mut via_escape = false;
            let hk = height[k];
            let h2 = match walkable(&mut state, &mut height, i2, j2, hk, is_goal) {
                Some(h) => h,
                None => {
                    if !leaving {
                        continue;
                    }
                    let Some(h) = escapes(&mut esc_state, i2, j2, hk) else {
                        continue;
                    };
                    via_escape = true;
                    h
                }
            };
            if is_goal {
                height[k2] = h2;
            }
            // A diagonal step only between two floor samples, not across a corner of the hole.
            if d >= 4 {
                let mut side = |i: i32, j: i32| {
                    walkable(&mut state, &mut height, i, j, hk, false).is_some()
                        || (leaving && escapes(&mut esc_state, i, j, hk).is_some())
                };
                if !(side(ci + DI[d], cj) && side(ci, cj + DJ[d])) {
                    continue;
                }
            }
            let ng = g[k] + if d >= 4 { DIAGONAL } else { 1.0 } * HOLE_SAMPLE;
            if ng >= g[k2] {
                continue;
            }
            g[k2] = ng;
            from[k2] = Some(k);
            if let Some(e) = esc.as_mut() {
                if via_escape {
                    height[k2] = h2;
                    e[k2] = true;
                } else {
                    e[k2] = false;
                }
            }
            open.enqueue(k2, ng + hole_dist(gx(k2 % nxu), gy(k2 / nxu), bx, by));
        }
    }
    if !reached {
        return None;
    }

    let mut cells = Vec::new();
    let mut at = Some(goal);
    while let Some(k) = at {
        cells.push(k);
        at = from[k];
    }
    cells.reverse();
    let mut path: Vec<(f64, f64, f64)> = cells
        .iter()
        .map(|&k| (gx(k % nxu), gy(k / nxu), height[k]))
        .collect();
    path[0] = (ax, ay, az);
    let last = path.len() - 1;
    path[last] = (bx, by, bz);

    // Pulled straight: from each point the farthest one a straight leg reaches on the floor, clear.
    let mut kept = Vec::new();
    let mut at = 0;
    if let Some(e) = &esc {
        // Out of what the start stands in: straight to the first sample clear of it.
        let mut x = 0;
        while x + 1 < cells.len() - 1 && e[cells[x + 1]] {
            x += 1;
        }
        if x > 0 {
            at = x + 1;
            if at < path.len() - 1 {
                kept.push(path[at]);
            }
        }
    }
    while at < path.len() - 1 {
        let mut best = at + 1;
        let mut j = path.len() - 1;
        while j > at + 1 {
            let (p, q) = (path[at], path[j]);
            if on_floor_all(geo, p.0, p.1, p.2, q.0, q.1, q.2)
                && geo
                    .leg_clearance(p.0, p.1, p.2, q.0, q.1, q.2, HOLE_KEEP_OFF, 0.3)
                    .0
                    >= HOLE_KEEP_OFF - 0.15
            {
                best = j;
                break;
            }
            j -= 1;
        }
        if best < path.len() - 1 {
            kept.push(path[best]);
        }
        at = best;
    }
    Some(kept)
}

fn hole_dist(ax: f64, ay: f64, bx: f64, by: f64) -> f64 {
    ((bx - ax) * (bx - ax) + (by - ay) * (by - ay)).sqrt()
}
