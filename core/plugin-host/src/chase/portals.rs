//! Portals while following, as RynthAi's follow keeps to them (`NavigationEngine.Follow.cs`,
//! 2026-12-20): the way after the leader passes portals it did not take [`PASS`] wide, a run a
//! slide would carry into one is braked short of it, and the portal the leader took is found by
//! what they clicked, where they came out and the way they were going ([`find`]) and taken after
//! them ([`Lead`]).
//!
//! Places here are metres across the whole world ([`crate::places::global`]).

use pyreal_primitives::ObjectId;

/// How wide of a portal the way after the leader passes, metres (the hunt walks' keep-out).
pub const PASS: f64 = crate::nav::PORTAL_KEEP_OUT;
/// How near a portal takes whoever comes, metres (`FlPortalTouchYd`).
pub const TOUCH: f64 = 2.0;
/// How far above or below the character a portal is passed wide of, and braked for, metres.
pub const PASS_LEVEL: f64 = 6.0;
pub const TOUCH_LEVEL: f64 = 3.0;
/// The way to the aim is looked along at least this far for a portal to pass, metres: an aim a
/// step or two ahead turns the run round a portal before the brake would stop it.
pub const PASS_LOOK: f64 = 10.0;
/// The brake looks this long ahead at the run's speed, past its slide, and between these many
/// metres (`FlBrakeSec`).
pub const BRAKE_SECS: f64 = 0.3;
pub const BRAKE_LEAST: f64 = 2.0;
pub const BRAKE_MOST: f64 = 6.0;

/// The leader's portal lies this near the way they were going, metres, and within this height
/// of where they were (`FlPortalFindYd`).
pub const FIND: f64 = 15.0;
pub const FIND_LEVEL: f64 = 6.0;
/// The portal they clicked counts this far from where they were, metres (`FlJumpYd`).
pub const CLICKED_NEAR: f64 = 30.0;
/// A town's portals come out this near it, metres (`FlPlaceYd`).
pub const PLACE_NEAR: f64 = 1000.0;

/// A portal the client knows: its object, where it stands and its name.
#[derive(Debug, Clone, PartialEq)]
pub struct Portal {
    pub id: ObjectId,
    pub at: (f64, f64, f64),
    pub name: String,
}

fn apart(a: (f64, f64), b: (f64, f64)) -> f64 {
    ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt()
}

/// The flat distance from `p` to the segment `a`–`b`.
#[must_use]
pub fn off_segment(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    let t = if len2 < 1e-12 {
        0.0
    } else {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0)
    };
    apart((a.0 + dx * t, a.1 + dy * t), p)
}

/// How much farther out than [`PASS`] a spot of the leader's way is laid: the way between two
/// spots cuts in toward a portal beside them.
pub const LAY_OUT: f64 = 0.75;

/// `p` moved out to [`PASS`] and [`LAY_OUT`] from each portal on its level it lies within that of:
/// a spot of the leader's way right past a portal is walked wide of it.
#[must_use]
pub fn clear_of(p: (f64, f64, f64), portals: &[Portal]) -> (f64, f64) {
    let out = PASS + LAY_OUT;
    let mut spot = (p.0, p.1);
    for q in portals {
        if (q.at.2 - p.2).abs() > PASS_LEVEL {
            continue;
        }
        let d = apart(spot, (q.at.0, q.at.1));
        if d < out && d > 0.01 {
            let k = out / d;
            spot = (
                q.at.0 + (spot.0 - q.at.0) * k,
                q.at.1 + (spot.1 - q.at.1) * k,
            );
        }
    }
    spot
}

/// Where to steer from `me` for `aim` past the portals on the way: [`PASS`] to the side of the
/// first one the line comes within that of, looked along [`PASS_LOOK`] at least: along the line
/// that grazes its keep-out on the near side and a keep-out's length on past, so the turn round it
/// stays gentle; and an aim right by one moved to [`TOUCH`] and half a metre from it, on its side
/// (`FollowPassPortals`).
#[must_use]
pub fn pass(me: (f64, f64, f64), aim: (f64, f64), portals: &[Portal]) -> (f64, f64) {
    let (mut vx, mut vy) = (aim.0 - me.0, aim.1 - me.1);
    let mut l2 = vx * vx + vy * vy;
    if l2 < 1.0 {
        return aim;
    }
    let length = l2.sqrt();
    if length < PASS_LOOK {
        (vx, vy) = (vx * PASS_LOOK / length, vy * PASS_LOOK / length);
        l2 = PASS_LOOK * PASS_LOOK;
    }
    let mut aim = aim;
    for q in portals {
        if (q.at.2 - me.2).abs() > PASS_LEVEL {
            continue;
        }
        let (px, py) = (q.at.0, q.at.1);
        let t = ((px - me.0) * vx + (py - me.1) * vy) / l2;
        if t <= 0.0 || t >= 1.0 {
            continue;
        }
        let by = apart(aim, (px, py));
        if by < PASS {
            let safe = TOUCH + 0.5;
            if by < safe && by > 0.01 {
                aim = (px + (aim.0 - px) * safe / by, py + (aim.1 - py) * safe / by);
            }
            continue;
        }
        let (cx, cy) = (me.0 + vx * t, me.1 + vy * t);
        let d = apart((cx, cy), (px, py));
        if d >= PASS {
            continue;
        }
        let l = l2.sqrt();
        let (ux, uy) = (vx / l, vy / l);
        // Dead on, it goes to the portal's right.
        let (ox, oy) = if d > 0.01 {
            ((cx - px) / d, (cy - py) / d)
        } else {
            (uy, -ux)
        };
        let (tx, ty) = (px - me.0, py - me.1);
        let far = (tx * tx + ty * ty).sqrt();
        if far <= PASS + 0.01 {
            // Inside the keep-out already: out to its edge, and on.
            return (px + (ox + ux) * PASS, py + (oy + uy) * PASS);
        }
        // The line from `me` that grazes the keep-out on the side `o`.
        let sin = PASS / far;
        let cos = (1.0 - sin * sin).sqrt();
        let sin = if tx * oy - ty * ox > 0.0 { sin } else { -sin };
        let (dx, dy) = ((tx * cos - ty * sin) / far, (tx * sin + ty * cos) / far);
        let along = (far * far - PASS * PASS).sqrt() + PASS;
        return (me.0 + dx * along, me.1 + dy * along);
    }
    aim
}

/// How far ahead the brake looks, metres: [`BRAKE_SECS`] at `speed` past the slide `run_on`.
#[must_use]
pub fn brake_ahead(speed: f64, run_on: f64) -> f64 {
    (speed * BRAKE_SECS + run_on).clamp(BRAKE_LEAST, BRAKE_MOST)
}

/// The portal a run from `me` on `heading` (degrees clockwise from north) would touch within
/// `ahead` metres, before it could stop (`FollowIntoPortal`).
#[must_use]
pub fn into(me: (f64, f64, f64), heading: f64, ahead: f64, portals: &[Portal]) -> Option<&Portal> {
    let r = heading.to_radians();
    let (vx, vy) = (
        pyreal_primitives::num::math::sin(r) * ahead,
        pyreal_primitives::num::math::cos(r) * ahead,
    );
    let end = (me.0 + vx, me.1 + vy);
    portals.iter().find(|q| {
        (q.at.2 - me.2).abs() <= TOUCH_LEVEL
            // Behind: running away from it.
            && (q.at.0 - me.0) * vx + (q.at.1 - me.1) * vy > 0.0
            && off_segment((q.at.0, q.at.1), (me.0, me.1), end) < TOUCH
    })
}

/// The place a portal's name names: "Portal to Holtburg" and "Lin Portal" give "Holtburg" and
/// "Lin" (`PortalPlace`).
#[must_use]
pub fn place_in_name(name: &str) -> &str {
    let mut n = name.trim();
    if n.len() > 10 && n[..10].eq_ignore_ascii_case("portal to ") {
        n = &n[10..];
    }
    if n.len() > 7 && n[n.len() - 7..].eq_ignore_ascii_case(" portal") {
        n = &n[..n.len() - 7];
    }
    n.trim()
}

/// The portal the leader took, from where they were last seen (`from`) and where they were
/// going (`toward`), where they came out (`landed`, when known) and the portal they clicked
/// (`clicked`): the one they clicked within [`CLICKED_NEAR`] unless it is named for another place
/// than they came out at; else of those within [`FIND`] of their way, the nearest named for the
/// place they came out at, else the nearest named for no known place, else the nearest
/// (`FollowFindPortal`). `place_of` answers where a place a portal names stands.
#[must_use]
pub fn find(
    from: (f64, f64, f64),
    toward: (f64, f64),
    landed: Option<(f64, f64)>,
    clicked: Option<ObjectId>,
    portals: &[Portal],
    place_of: impl Fn(&str) -> Option<(f64, f64)>,
) -> Option<ObjectId> {
    let here = (from.0, from.1);
    let named_elsewhere = |q: &Portal| match (landed, place_of(place_in_name(&q.name))) {
        (Some(l), Some(p)) => apart(l, p) > PLACE_NEAR,
        _ => false,
    };
    if let Some(q) = clicked.and_then(|c| portals.iter().find(|q| q.id == c)) {
        if apart(here, (q.at.0, q.at.1)) <= CLICKED_NEAR && !named_elsewhere(q) {
            return Some(q.id);
        }
    }
    let mut best: Option<(f64, ObjectId)> = None;
    let mut there: Option<(f64, ObjectId)> = None;
    let mut open: Option<(f64, ObjectId)> = None;
    let nearer = |slot: &mut Option<(f64, ObjectId)>, d: f64, id: ObjectId| {
        if slot.is_none_or(|(b, _)| d < b) {
            *slot = Some((d, id));
        }
    };
    for q in portals {
        if (q.at.2 - from.2).abs() > FIND_LEVEL {
            continue;
        }
        let d = off_segment((q.at.0, q.at.1), here, toward);
        if d >= FIND {
            continue;
        }
        nearer(&mut best, d, q.id);
        let Some(l) = landed else {
            continue;
        };
        match place_of(place_in_name(&q.name)) {
            None => nearer(&mut open, d, q.id),
            Some(p) if apart(p, l) <= PLACE_NEAR => nearer(&mut there, d, q.id),
            Some(_) => {}
        }
    }
    there.or(open).or(best).map(|(_, id)| id)
}

/// A jump this far, metres, is a portal's or a recall's (`FlJumpYd`).
pub const JUMP: f64 = 30.0;
/// The leader seen farther off than this, metres, came out of a portal or a recall
/// (`FlFarAwayYd`).
pub const FAR_AWAY: f64 = 300.0;
/// Out of sight this long before they are seen far off, seconds, they went through a portal
/// (`FlGoneMs`).
pub const GONE_SECS: f64 = 5.0;
/// Gone with no portal known, their last spot is walked to and looked at for one this long,
/// seconds (`FlSeekMs`).
pub const SEEK_SECS: f64 = 10.0;
/// The portal is used from this near, metres, again every [`USE_AGAIN`] seconds, [`TRIES`]
/// times, and given up on after [`GIVE_UP`] seconds (`FlPortalUseYd`, `FlPortalRetryMs`,
/// `FlPortalTries`, `FlPortalGiveUpMs`).
pub const USE_NEAR: f64 = 5.0;
pub const USE_AGAIN: f64 = 3.0;
pub const TRIES: u32 = 4;
pub const GIVE_UP: f64 = 40.0;
/// What they clicked counts this long, seconds (`FlClickedMs`).
pub const CLICKED_SECS: f64 = 20.0;
/// Their spot moved within this long, seconds, they were still running: their way is carried on
/// at their pace that long at most (`FlLeaderRunMs`, `FlReckonSec`).
pub const RUNNING_SECS: f64 = 1.5;
/// A running leader's portal is looked for this far on their way at least, metres: their last
/// spot the client heard can be a few steps short of it.
pub const RAN_ON: f64 = 6.0;

fn apart3(a: (f64, f64, f64), b: (f64, f64, f64)) -> f64 {
    ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2) + (a.2 - b.2).powi(2)).sqrt()
}

fn flat(a: (f64, f64, f64)) -> (f64, f64) {
    (a.0, a.1)
}

/// The portal being taken.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Take {
    id: ObjectId,
    until: f64,
    tries: u32,
    used: Option<f64>,
}

/// The leader gone and no portal known by where they were: their last spot is walked to, and
/// looked at for one.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Seek {
    from: (f64, f64, f64),
    toward: (f64, f64),
    landed: Option<(f64, f64)>,
    since: f64,
}

/// What a follow does this frame for the leader's portal.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Do {
    /// Follow the leader in sight, as ever.
    Chase,
    /// Walk on to where the leader was last seen.
    ToLast,
    /// Walk to the leader's portal.
    ToPortal(ObjectId),
    /// Stand at the leader's portal, and use it when `send`.
    Use { portal: ObjectId, send: bool },
    /// Stand: nothing of the leader to go on.
    Wait,
}

/// The leader's portal, as a follow takes it after them (RynthAi's `FollowTarget`, its portal
/// half): when the leader vanishes, or is seen far off, the portal they took is found by
/// [`find`], walked to by their way and used.
#[derive(Debug, Clone, Default)]
pub struct Lead {
    /// Where the leader was last seen standing or moving: where, the place as the client has it,
    /// and when.
    last: Option<((f64, f64, f64), pyreal_primitives::Position, f64)>,
    /// The way they were going: which way, metres a second, and when their spot last moved.
    way: Option<((f64, f64), f64, f64)>,
    /// They were in sight last frame.
    seen: bool,
    /// Out of sight since then, going toward there.
    gone: Option<(f64, (f64, f64))>,
    /// What they last clicked, and since when.
    clicked: Option<(ObjectId, f64)>,
    /// Where the character was last frame.
    me: Option<(f64, f64, f64)>,
    take: Option<Take>,
    seek: Option<Seek>,
    /// Lines for the log.
    notes: Vec<String>,
}

impl Lead {
    /// The lines for the log since the last call.
    pub fn take_notes(&mut self) -> Vec<String> {
        std::mem::take(&mut self.notes)
    }

    /// The portal it is taking, if any.
    #[must_use]
    pub fn portal(&self) -> Option<ObjectId> {
        self.take.map(|t| t.id)
    }

    /// Whether it walks or waits for the leader's portal: their way gone, or a portal under way.
    #[must_use]
    pub const fn busy(&self) -> bool {
        self.take.is_some() || self.seek.is_some()
    }

    /// Whether the leader is in sight where the follow can go after them.
    #[must_use]
    pub const fn sees(&self) -> bool {
        self.seen
    }

    /// Where the leader was last seen, as the client has it.
    #[must_use]
    pub fn last(&self) -> Option<pyreal_primitives::Position> {
        self.last.map(|(_, p, _)| p)
    }

    /// Where the leader running has got to by `now`: their last spot carried on their way, at
    /// most [`RUNNING_SECS`] (`FollowReckon`).
    /// With `ran_on`, no less than [`RAN_ON`] on: where their portal is looked for.
    fn reckon(&self, now: f64, ran_on: bool) -> (f64, f64) {
        let Some((at, _, when)) = self.last else {
            return (0.0, 0.0);
        };
        match self.way {
            Some(((ux, uy), pace, moved)) if now - moved < RUNNING_SECS => {
                let mut m = pace * (now - when).clamp(0.0, RUNNING_SECS);
                if ran_on {
                    m = m.max(RAN_ON);
                }
                (at.0 + ux * m, at.1 + uy * m)
            }
            _ => flat(at),
        }
    }

    fn start_take(&mut self, id: ObjectId, now: f64) {
        self.take = Some(Take {
            id,
            until: now + GIVE_UP,
            tries: 0,
            used: None,
        });
        self.way = None;
    }

    /// One frame: the character at `me`, the leader seen at `leader` (`None` out of sight),
    /// what they clicked as the client has it, the portals about, and where a place a portal
    /// names stands.
    #[allow(clippy::too_many_lines)]
    pub fn step(
        &mut self,
        now: f64,
        me: (f64, f64, f64),
        leader: Option<pyreal_primitives::Position>,
        clicked: Option<ObjectId>,
        portals: &[Portal],
        place_of: impl Fn(&str) -> Option<(f64, f64)>,
    ) -> Do {
        // Our own jump: through a portal. The old way is no use: the leader is looked for here.
        if self.me.is_some_and(|m| apart3(m, me) > JUMP) {
            if self.take.is_some() {
                self.notes
                    .push("portal travel complete, searching for the leader".to_owned());
            }
            *self = Self {
                clicked: self.clicked,
                notes: std::mem::take(&mut self.notes),
                ..Self::default()
            };
        }
        self.me = Some(me);
        match clicked {
            Some(c) if self.clicked.map(|(id, _)| id) != Some(c) => self.clicked = Some((c, now)),
            Some(_) => {}
            None => self.clicked = None,
        }
        let clicked = self
            .clicked
            .filter(|&(_, t)| now - t <= CLICKED_SECS)
            .map(|(id, _)| id);

        let mut seen = leader.map(|p| (crate::places::global(&p), p));
        let far = seen.is_some_and(|(l, _)| apart(flat(l), flat(me)) > FAR_AWAY);
        if far && !self.seen {
            // The far side of a portal or a recall, not a walk.
            if let (Some((t, toward)), Some((from, _, _)), Some((l, _))) =
                (self.gone, self.last, seen)
            {
                if now - t <= GONE_SECS && self.take.is_none() {
                    self.notes.push(
                        "leader out of view with a sudden change in distance, possible teleport"
                            .to_owned(),
                    );
                    self.seek = Some(Seek {
                        from,
                        toward,
                        landed: Some(flat(l)),
                        since: now,
                    });
                    self.seen = false;
                }
            }
            self.gone = None;
            seen = None;
        }
        // Going for their portal, the choice stands: their spot on the far side says nothing.
        if let (Some(_), Some((l, _)), Some((at, _, _))) = (self.take, seen, self.last) {
            if apart3(l, at) > JUMP {
                seen = None;
            }
        }
        if let Some(k) = self.seek {
            let back = seen.is_some_and(|(l, _)| {
                !far && (apart3(l, k.from) <= JUMP || now - k.since > SEEK_SECS)
            });
            if back {
                self.seek = None;
            } else {
                seen = None;
                if let Some(p) = find(k.from, k.toward, k.landed, clicked, portals, &place_of) {
                    self.seek = None;
                    self.start_take(p, now);
                    self.notes
                        .push(format!("leader's portal detected: {:08X}", p.0));
                } else if now - k.since > SEEK_SECS {
                    self.seek = None;
                    self.notes.push(format!(
                        "no portal found at the leader's last location within {SEEK_SECS:.0} s, waiting"
                    ));
                }
            }
        }
        if let Some((l, place)) = seen {
            if self.take.is_some()
                && self.seen
                && self.last.is_some_and(|(at, _, _)| apart3(l, at) <= JUMP)
            {
                self.take = None;
                self.notes
                    .push("leader visible again, resuming follow without portal travel".to_owned());
            }
            // In sight last frame, or out of sight a moment (the client let them go, then has
            // them again on the far side).
            let lately = self.gone.is_some_and(|(t, _)| now - t <= GONE_SECS);
            let had = self.last.filter(|_| self.seen || lately);
            if let Some((at, _, when)) = had {
                let moved = apart(flat(l), flat(at));
                if moved > 0.3 && moved <= JUMP {
                    let dir = ((l.0 - at.0) / moved, (l.1 - at.1) / moved);
                    let secs = now - when;
                    let pace = if secs > 0.2 && secs < 2.5 {
                        (moved / secs).clamp(1.0, 15.0)
                    } else {
                        self.way.map_or(4.0, |w| w.1)
                    };
                    self.way = Some((dir, pace, now));
                }
                if apart3(l, at) > JUMP {
                    // They jumped: a portal by where they jumped from.
                    let toward = self
                        .gone
                        .map_or_else(|| self.reckon(now, true), |(_, to)| to);
                    match find(at, toward, Some(flat(l)), clicked, portals, &place_of) {
                        Some(p) => {
                            if self.portal() != Some(p) {
                                self.start_take(p, now);
                                self.notes
                                    .push(format!("leader traveled through portal {:08X}", p.0));
                            }
                        }
                        None => {
                            self.notes.push(format!(
                                "leader relocated, no known portal within {FIND:.0} m. Moving to the previous location"
                            ));
                            self.seek = Some(Seek {
                                from: at,
                                toward,
                                landed: Some(flat(l)),
                                since: now,
                            });
                            self.seen = false;
                        }
                    }
                    self.way = None;
                }
            }
            self.gone = None;
            if self.busy() {
                seen = None;
            } else {
                let moved = self
                    .last
                    .is_none_or(|(at, _, _)| apart(flat(l), flat(at)) > 0.05 || at.2 != l.2);
                if moved || !self.seen {
                    self.last = Some((l, place, now));
                }
                self.seen = true;
            }
        } else if self.seen && !self.busy() {
            // Out of sight isn't through a portal: they may have logged out beside one. On to
            // where they were; a portal is looked for once they are seen somewhere else.
            self.seen = false;
            self.gone = Some((now, self.reckon(now, true)));
            self.notes
                .push("leader out of view, moving to the last known location".to_owned());
        }

        if let Some(mut t) = self.take {
            let at = portals.iter().find(|q| q.id == t.id).map(|q| q.at);
            match at {
                Some(at) if now <= t.until && t.tries < TRIES => {
                    if apart3(me, at) > USE_NEAR {
                        return Do::ToPortal(t.id);
                    }
                    let send = t.used.is_none_or(|u| now - u >= USE_AGAIN);
                    if send {
                        t.used = Some(now);
                        t.tries += 1;
                        self.notes.push(format!(
                            "using the leader's portal {:08X} ({:.1} m, attempt {})",
                            t.id.0,
                            apart3(me, at),
                            t.tries
                        ));
                    }
                    self.take = Some(t);
                    return Do::Use { portal: t.id, send };
                }
                _ => {
                    self.notes
                        .push(format!("portal attempts stopped after {} tries", t.tries));
                    self.take = None;
                }
            }
        }
        if self.seek.is_some() || (self.last.is_some() && seen.is_none() && self.gone.is_some()) {
            return Do::ToLast;
        }
        if seen.is_some() {
            Do::Chase
        } else {
            Do::Wait
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn portal(id: u32, x: f64, y: f64, name: &str) -> Portal {
        Portal {
            id: ObjectId(id),
            at: (x, y, 0.0),
            name: name.to_owned(),
        }
    }

    #[test]
    fn the_place_in_a_portals_name() {
        let got: Vec<&str> = [
            "Portal to Holtburg",
            "Lin Portal",
            "Facility Hub",
            " portal to Kara ",
        ]
        .into_iter()
        .map(place_in_name)
        .collect();
        assert_eq!(got, ["Holtburg", "Lin", "Facility Hub", "Kara"]);
    }

    /// The leader ran north from 24 m and was gone, with a portal 5 m ahead of them on their way
    /// and another off it, nearer their last spot (RynthAi's `FollowPortalChoice`).
    #[test]
    fn the_leaders_portal_is_the_one_on_the_way_they_were_running() {
        let ahead = portal(1, 0.0, 29.0, "Portal to Holtburg");
        let beside = portal(2, 4.0, 22.0, "Portal to Kryst");
        let ps = [beside, ahead];
        let got = find((0.0, 24.0, 0.0), (0.0, 33.0), None, None, &ps, |_| None);
        assert_eq!(got, Some(ObjectId(1)));
        // Nothing within 15 m of their way: no portal.
        let far = [portal(3, 30.0, 24.0, "Portal to Holtburg")];
        assert_eq!(
            find((0.0, 24.0, 0.0), (0.0, 33.0), None, None, &far, |_| None),
            None
        );
    }

    /// They ran for Kara's portal and turned off into Holtburg's beside it: where they came out
    /// says which (`FollowPortalByPlace`). With the towns not known, the one ahead as before.
    #[test]
    fn where_the_leader_came_out_says_which_portal_they_took() {
        let kara = portal(1, 0.0, 29.0, "Portal to Kara");
        let holtburg = portal(2, 5.0, 27.0, "Portal to Holtburg");
        let ps = [kara, holtburg];
        let landed = Some((3000.0, 6000.0));
        let towns = |n: &str| match n {
            "Holtburg" => Some((3000.0, 6000.0)),
            "Kara" => Some((0.0, -6000.0)),
            _ => None,
        };
        let from = (0.0, 24.5, 0.0);
        assert_eq!(
            find(from, (0.0, 30.0), landed, None, &ps, towns),
            Some(ObjectId(2))
        );
        assert_eq!(
            find(from, (0.0, 30.0), landed, None, &ps, |_| None),
            Some(ObjectId(1))
        );
    }

    /// The portal they clicked wins, named for no town too, unless it is named for another town
    /// than they came out at (`FollowClickedPortal`).
    #[test]
    fn the_portal_the_leader_clicked_is_the_one_unless_named_for_elsewhere() {
        let hub = portal(1, 0.0, 29.0, "Facility Hub");
        let cave = portal(2, 6.0, 23.0, "Deep Cave");
        let kara = portal(2, 6.0, 23.0, "Portal to Kara");
        let towns = |n: &str| (n == "Kara").then_some((0.0, -6000.0));
        let from = (0.0, 24.5, 0.0);
        let landed = Some((3000.0, 6000.0));
        let got = |ps: &[Portal], clicked| find(from, (0.0, 30.0), landed, clicked, ps, towns);
        assert_eq!(
            got(&[hub.clone(), cave.clone()], Some(ObjectId(2))),
            Some(ObjectId(2))
        );
        assert_eq!(got(&[hub.clone(), cave], None), Some(ObjectId(1)));
        assert_eq!(got(&[hub, kara], Some(ObjectId(2))), Some(ObjectId(1)));
    }

    /// A way that runs within the keep-out of a portal is steered past it on the near side; one
    /// clear of it is left as it is; an aim right by one is moved out to a safe step from it.
    #[test]
    fn the_way_passes_portals_wide() {
        let ps = [portal(1, 1.0, 10.0, "Portal to Holtburg")];
        let me = (0.0, 0.0, 0.0);
        let aim = pass(me, (0.0, 20.0), &ps);
        let graze = off_segment((1.0, 10.0), (0.0, 0.0), aim);
        assert!(aim.0 < 0.0 && aim.1 > 10.0, "{aim:?}");
        assert!((graze - PASS).abs() < 1e-6, "{graze}");
        assert_eq!(pass(me, (-6.0, 20.0), &ps), (-6.0, 20.0));
        let by = pass(me, (1.0, 11.0), &ps);
        assert!(
            (apart(by, (1.0, 10.0)) - (TOUCH + 0.5)).abs() < 1e-6,
            "{by:?}"
        );
        // A spot of the leader's way right past it is laid out at the keep-out.
        let laid = clear_of((1.0, 11.0, 0.0), &ps);
        assert!(
            (apart(laid, (1.0, 10.0)) - PASS - LAY_OUT).abs() < 1e-6,
            "{laid:?}"
        );
    }

    /// Running at a portal within the brake's reach stops; one behind, to the side or on
    /// another floor doesn't.
    #[test]
    fn the_brake_finds_a_portal_a_slide_would_run_into() {
        let ps = [portal(1, 0.0, 3.5, "Portal to Holtburg")];
        let ahead = brake_ahead(8.5, 0.8);
        assert!((ahead - 3.35).abs() < 1e-9);
        assert!(into((0.0, 0.0, 0.0), 0.0, ahead, &ps).is_some());
        assert!(into((0.0, 0.0, 0.0), 180.0, ahead, &ps).is_none());
        assert!(into((0.0, 0.0, 0.0), 90.0, ahead, &ps).is_none());
        assert!(into((0.0, 0.0, 5.0), 0.0, ahead, &ps).is_none());
        assert!(into((0.0, -5.0, 0.0), 0.0, BRAKE_LEAST, &ps).is_none());
    }
}
