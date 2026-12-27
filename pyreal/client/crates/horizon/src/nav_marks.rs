//! The navigation marks: the route Hunting a route follows, or the rooms a dungeon patrol walks to
//! next, laid on the ground as rings, the selection ring's own drawing in colours of their own, so
//! a player sees where the character walks next and what it does there. Which of the route's
//! points are drawn, in which colour and picture, and whether a trail joins them, is decided here;
//! the world draws them ([`pyreal_client_contract::overlay::NavMark`]). The Navigation card's
//! route lines ([`card`]) are told here too.
//!
//! A long route is not drawn whole: the next few points always are, and the others within
//! [`REACH`] of where the character stands, a few of those passed among them, at most [`MOST`] in
//! all. The guide line, the breadcrumb trail and the lines of sight are drawn as the route's trail
//! is, the guide outdoors laid on the land however far its point is.
//!
//! The trail of the leg being walked, and the guide along it, follow the way the walker takes
//! ([`ways`]), and a leg walked before keeps the way it was walked. A leg of the route not walked
//! yet has no way known: its trail is straight, and thinner.

use pyreal_client_contract::overlay::{NavGlyph, NavMark};
use pyreal_client_model::cmd::waypoint::place_text;
use pyreal_primitives::num::math;
use pyreal_primitives::Position;

use crate::ui::colours::nav as colour;
use crate::ui::waypoint::distance_text;

pub mod ways;

use ways::{Corner, Ways};

/// The settings file's keys: RynthAi's marker display settings, the breadcrumb trail, Show Line of
/// Sight and the lines to the other monsters.
pub const RING_KEY: &str = "nav-marker-ring";
pub const LINE_KEY: &str = "nav-marker-line";
pub const LABELS_KEY: &str = "nav-marker-labels";
pub const GUIDE_KEY: &str = "nav-marker-guide";
pub const CRUMBS_KEY: &str = "nav-marker-crumbs";
pub const LOS_KEY: &str = "los-line";
pub const LOS_OTHERS_KEY: &str = "los-others";
/// RynthAi's range of ring and line thickness, and its usual, drawn as Pyreal draws its own.
pub const THICKNESS_RANGE: (f32, f32) = (1.0, 16.0);
pub const USUAL_THICKNESS: f32 = 6.0;
/// How near a point's label is shown, metres (RynthAi's 60 yd).
pub const LABEL_WITHIN: f32 = 54.9;
/// How far from the character a route's points are marked, metres.
pub const REACH: f32 = 60.0;

/// The most of a route's rings drawn at once.
pub const MOST: usize = 16;
/// The most points of the breadcrumb trail drawn, the newest within [`CRUMBS_WITHIN`] metres.
pub const CRUMBS_MOST: usize = 20;
pub const CRUMBS_WITHIN: f32 = 150.0;
/// The most other monsters given a line of sight.
pub const OTHERS_MOST: usize = 12;
/// The longest a label's words run.
const LABEL_CHARS: usize = 28;

/// The points ahead drawn however far they are (within [`ALWAYS_WITHIN`]): the next and the two
/// after it.
pub const ALWAYS_NEXT: usize = 3;
/// How far the next few points are drawn at most, metres: two landblocks.
pub const ALWAYS_WITHIN: f32 = 384.0;
/// The most points passed drawn while the route is walked.
pub const PASSED_MOST: usize = 3;
/// The longest trail drawn between two points that follow each other, metres: past it they stand
/// in different places (a dungeon's, another town's).
pub const JOIN_MOST: f32 = 120.0;
/// The rings' radii, metres: the point walked to next, the others, and those passed.
pub const NEXT_RADIUS: f32 = 1.2;
pub const POINT_RADIUS: f32 = 0.9;
pub const PASSED_RADIUS: f32 = 0.7;
/// The most corners of the legs' ways drawn, those of the leg being walked at most, and those of
/// it already passed.
pub const CORNERS_MOST: usize = 64;
const GOING_MOST: usize = 40;
const GOING_BEHIND: usize = 8;
/// How thick the trail of a leg not walked yet is drawn, as a share of one whose way is known.
pub const UNWALKED: f32 = 0.6;
/// The points of a circular route counted behind the next, at most.
const CIRCLE_BEHIND: usize = 8;

/// How the marks are drawn, as the player set them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    /// The rings' and the trails' thickness, on RynthAi's scale.
    pub ring: f32,
    pub line: f32,
    /// Text over the points near: 0 none, 1 numbers, 2 numbers and what is done there.
    pub labels: u8,
    /// A line from the character to the point walked to.
    pub guide: bool,
    /// Show Line of Sight, and the lines to the other monsters tested.
    pub los: bool,
    pub los_others: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            ring: USUAL_THICKNESS,
            line: USUAL_THICKNESS,
            labels: 1,
            guide: false,
            los: false,
            los_others: false,
        }
    }
}

impl Settings {
    /// Take the settings file's line `key` = `value` when it is one of these; whether it was.
    pub fn set(&mut self, key: &str, value: &str) -> bool {
        match key {
            RING_KEY => {
                if let Some(t) = crate::options::parse_in(value, THICKNESS_RANGE) {
                    self.ring = t;
                }
            }
            LINE_KEY => {
                if let Some(t) = crate::options::parse_in(value, THICKNESS_RANGE) {
                    self.line = t;
                }
            }
            LABELS_KEY => {
                if let Ok(n) = value.trim().parse::<u8>() {
                    self.labels = n.min(2);
                }
            }
            GUIDE_KEY => self.guide = crate::options::parse_switch(value),
            // The retired Breadcrumb Trail switch: Breadcrumbs keeps and draws the trail now.
            CRUMBS_KEY => {}
            LOS_KEY => self.los = crate::options::parse_switch(value),
            LOS_OTHERS_KEY => self.los_others = crate::options::parse_switch(value),
            _ => return false,
        }
        true
    }

    /// The settings file's lines for them.
    #[must_use]
    pub fn to_text(&self) -> String {
        format!(
            "{RING_KEY}={}\n{LINE_KEY}={}\n{LABELS_KEY}={}\n{GUIDE_KEY}={}\n\
             {LOS_KEY}={}\n{LOS_OTHERS_KEY}={}\n",
            self.ring, self.line, self.labels, self.guide, self.los, self.los_others
        )
    }
}

/// How a route goes on at its end, by RynthAi's names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Shape {
    /// It starts over.
    Circular,
    /// It turns back.
    Linear,
    /// It ends.
    #[default]
    Once,
}

/// What a route's point is.
#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    /// A point walked to.
    Point,
    /// A named point, such as a checkpoint.
    Named(String),
    /// A jump: its way in degrees clockwise from north, how long it is held, seconds, and whether
    /// it is a walking jump.
    Jump {
        heading: f32,
        hold: f32,
        walk: bool,
    },
    /// A recall cast, by the spell's name.
    Recall(String),
    /// An item used that sends the character somewhere, by name.
    Item(String),
    /// A wait, seconds.
    Pause(f32),
    /// A line said in chat.
    Chat(String),
    /// A vendor's shop opened, a portal used, someone talked to: by name.
    Vendor(String),
    Portal(String),
    Npc(String),
}

impl Kind {
    /// The ring's picture for it, and a jump's way in radians clockwise from north.
    fn glyph(&self) -> (NavGlyph, f32) {
        match self {
            Self::Point | Self::Named(_) => (NavGlyph::Point, 0.0),
            Self::Jump { heading, .. } => (NavGlyph::Jump, heading.to_radians()),
            Self::Recall(_) | Self::Item(_) => (NavGlyph::Recall, 0.0),
            Self::Pause(_) => (NavGlyph::Pause, 0.0),
            Self::Chat(_) => (NavGlyph::Chat, 0.0),
            Self::Vendor(_) | Self::Npc(_) => (NavGlyph::Use, 0.0),
            Self::Portal(_) => (NavGlyph::Portal, 0.0),
        }
    }

    /// What is done at a step that has no place of its own, as a sentence without its stop.
    fn done(&self) -> Option<String> {
        match self {
            Self::Point | Self::Jump { .. } => None,
            Self::Named(what) => Some(what.clone()),
            Self::Recall(spell) => Some(format!("Cast {spell}")),
            Self::Pause(s) => Some(format!("Wait {} seconds", tenths(*s))),
            Self::Chat(line) => Some(format!("Say \"{line}\"")),
            Self::Vendor(name) => Some(format!("Visit {name}")),
            Self::Portal(name) | Self::Item(name) => Some(format!("Use {name}")),
            Self::Npc(name) => Some(format!("Talk to {name}")),
        }
    }
}

/// `s` to a tenth, without a trailing `.0`.
fn tenths(s: f32) -> String {
    let t = (s * 10.0).round() / 10.0;
    if (t - t.round()).abs() < 1e-6 {
        format!("{t:.0}")
    } else {
        format!("{t:.1}")
    }
}

/// `s` with its first letter in lower case.
fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map_or_else(String::new, |f| f.to_lowercase().chain(c).collect())
}

/// One point of a route as the marks read it.
#[derive(Debug, Clone, PartialEq)]
pub struct NavPoint {
    /// Where it is on the ground: a point walked to, a named point or a jump. The steps done where
    /// the character stands (a portal or someone used, a recall, a wait, a line said) have none,
    /// and their picture is the point's before them.
    pub at: Option<Position>,
    pub kind: Kind,
    /// A point centred in a narrow opening.
    pub doorway: bool,
    /// Its map coordinates, north-south and east-west, where it has a place.
    pub coords: Option<(f32, f32)>,
}

impl NavPoint {
    /// A point walked to at `at`.
    #[must_use]
    pub const fn walk(at: Position) -> Self {
        Self {
            at: Some(at),
            kind: Kind::Point,
            doorway: false,
            coords: None,
        }
    }
}

/// The route the marks show.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct NavRoute {
    /// Its name, the file's without `.nav`.
    pub name: String,
    pub points: Vec<NavPoint>,
    pub shape: Shape,
    /// The point navigation heads for (RynthAi's `ActiveNavIndex`), once the route has begun.
    pub active: Option<usize>,
    /// Navigate's To Waypoint, worked out from where the character stands: its first step is
    /// walked to next before Start too.
    pub to_waypoint: bool,
    /// The ways its legs are walked, as far as they are known.
    pub ways: Ways,
}

impl NavRoute {
    /// The active point, the first before the route has begun as RynthAi's index starts.
    #[must_use]
    pub fn active(&self) -> usize {
        self.active.unwrap_or(0)
    }

    /// The point walked to next, if any: the active one, or To Waypoint's first.
    fn heading_to(&self) -> Option<usize> {
        self.active.or(self.to_waypoint.then_some(0))
    }

    fn circular(&self) -> bool {
        self.shape == Shape::Circular
    }

    /// Where the leg being walked goes, and the point before it in the route's order; none while
    /// the route is not walked.
    #[must_use]
    pub fn leg(&self) -> (Option<Position>, Option<Position>) {
        let n = self.points.len();
        let Some(next) = self.heading_to().filter(|_| n > 0) else {
            return (None, None);
        };
        let travel = Travel::new(self, next);
        let placed = |k: usize| self.points[travel.at(k)].at;
        let start = travel.ahead_from();
        let Some(first) = (start..n).find(|&k| placed(k).is_some()) else {
            return (None, None);
        };
        let before = (0..first).rev().find_map(placed);
        (placed(first), before)
    }
}

/// A monster combat tested the line of sight to, for Show Line of Sight.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sight {
    /// Where it stands.
    pub at: Position,
    /// Whether the line to it was clear, or `None` where no wall was looked for.
    pub clear: Option<bool>,
}

/// What the frame knows beyond the route.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Frame {
    /// The combat target's line of sight, and the other monsters', nearest first.
    pub target: Option<Sight>,
    pub others: Vec<Sight>,
    /// The breadcrumb trail while Breadcrumbs is on, oldest first, each crumb with whether a
    /// teleport came just before it.
    pub crumbs: Vec<(Position, bool)>,
    /// The route is being recorded: its points are drawn in the recording's colour.
    pub recording: bool,
}

/// What a mark stands for, which its colour says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// The point walked to next.
    Next,
    /// A point after it.
    Ahead,
    /// A point already passed.
    Passed,
    /// A point of a route chosen but not walked.
    Shown,
    /// A point of the route being recorded.
    Recorded,
}

/// The colour of a mark of `role` whose point does `glyph`, packed `0xAARRGGBB`: the next point
/// its own, those passed and those recorded theirs whatever they do, and the others by what they
/// do.
#[must_use]
pub const fn colour(role: Role, glyph: NavGlyph) -> u32 {
    match role {
        Role::Next => colour::NEXT,
        Role::Passed => colour::PASSED,
        Role::Recorded => colour::RECORDED,
        Role::Ahead | Role::Shown => match glyph {
            NavGlyph::Point => colour::AHEAD,
            NavGlyph::Pause | NavGlyph::Chat => colour::PAUSE,
            NavGlyph::Portal => colour::PORTAL,
            NavGlyph::Recall => colour::RECALL,
            NavGlyph::Jump => colour::JUMP,
            NavGlyph::Use => colour::USE,
        },
    }
}

/// The radius of a mark of `role`, metres.
#[must_use]
pub const fn radius(role: Role) -> f32 {
    match role {
        Role::Next => NEXT_RADIUS,
        Role::Passed => PASSED_RADIUS,
        _ => POINT_RADIUS,
    }
}

/// A place in metres from the world's corner, across landblocks.
fn global(p: &Position) -> (f32, f32, f32) {
    let block = p.cell.0 >> 16;
    #[allow(clippy::cast_precision_loss)] // a block index, at most 255
    let (bx, by) = (((block >> 8) & 0xFF) as f32, (block & 0xFF) as f32);
    let o = p.frame.origin;
    (bx * 192.0 + o.x, by * 192.0 + o.y, o.z)
}

fn distance(a: &Position, b: &Position) -> f32 {
    let (ax, ay, az) = global(a);
    let (bx, by, bz) = global(b);
    ((ax - bx).powi(2) + (ay - by).powi(2) + (az - bz).powi(2)).sqrt()
}

/// How far apart two places are over the ground, metres.
#[must_use]
pub fn flat(a: &Position, b: &Position) -> f32 {
    let (ax, ay, _) = global(a);
    let (bx, by, _) = global(b);
    math::hypotf(ax - bx, ay - by)
}

/// The way from `a` to `b`, radians clockwise from north.
fn bearing(a: &Position, b: &Position) -> f32 {
    let (ax, ay, _) = global(a);
    let (bx, by, _) = global(b);
    math::atan2f(bx - ax, by - ay)
}

/// The route's points in the order the character meets them: step `k` of the walk is point
/// `at(k)`, and the walk reaches its next point at step `ahead_from`.
struct Travel {
    n: usize,
    shape: Shape,
    next: usize,
    behind: usize,
}

impl Travel {
    fn new(route: &NavRoute, next: usize) -> Self {
        let n = route.points.len();
        let shape = route.shape;
        Self {
            n,
            shape,
            next: next.min(n - 1),
            behind: if shape == Shape::Circular {
                CIRCLE_BEHIND.min((n - 1) / 3)
            } else {
                0
            },
        }
    }

    const fn at(&self, k: usize) -> usize {
        match self.shape {
            Shape::Circular => (self.next + self.n - self.behind + k) % self.n,
            _ => k,
        }
    }

    const fn ahead_from(&self) -> usize {
        match self.shape {
            Shape::Circular => self.behind,
            _ => self.next,
        }
    }
}

/// What point `i` shows: its own picture, or when it is a plain point the picture of the first
/// thing done there (the points with no place after it), a jump's way, and whether the walk goes
/// on from it elsewhere (a portal used or a recall cast there), so no trail leaves it.
fn look(route: &NavRoute, i: usize) -> (NavGlyph, f32, bool) {
    let n = route.points.len();
    let (mut glyph, mut heading) = route.points[i].kind.glyph();
    let mut breaks = glyph == NavGlyph::Portal;
    let mut j = i;
    for _ in 1..n {
        j = if j + 1 < n {
            j + 1
        } else if route.circular() {
            0
        } else {
            break;
        };
        let q = &route.points[j];
        if q.at.is_some() {
            break;
        }
        let (g, h) = q.kind.glyph();
        if glyph == NavGlyph::Point {
            (glyph, heading) = (g, h);
        }
        breaks |= matches!(g, NavGlyph::Recall | NavGlyph::Portal);
    }
    (glyph, heading, breaks)
}

/// The marks of the frame into `out` (emptied first): the breadcrumb trail, the route's rings in
/// the order the walk meets them, the guide line and the lines of sight. The route's are the point
/// walked to next and the [`ALWAYS_NEXT`] from it however far they are (within [`ALWAYS_WITHIN`]),
/// the other points ahead within [`REACH`], then up to [`PASSED_MOST`] passed within it, at most
/// [`MOST`], the points ahead first. A route not walked is shown from the point nearest the
/// character. Each line takes two marks, its ends, with no rings of their own. The guide reaches a
/// point past [`ALWAYS_WITHIN`] when both ends are outdoors, and outdoors lies on the land.
pub fn marks(
    route: Option<&NavRoute>,
    here: &Position,
    frame: &Frame,
    settings: Settings,
    out: &mut Vec<NavMark>,
) {
    out.clear();
    let weights = (
        settings.ring / USUAL_THICKNESS,
        settings.line / USUAL_THICKNESS,
    );
    // A line's end, joined to the mark before it, drawn `weight` of the route's trail.
    let end = |at: Position, colour: u32, joined: bool, weight: f32| NavMark {
        at,
        radius: 0.0,
        colour,
        glyph: NavGlyph::Point,
        heading: 0.0,
        next: false,
        joined,
        draped: false,
        along: 0.0,
        ring_weight: weights.0,
        trail_weight: weights.1 * weight,
    };
    crumb_marks(&frame.crumbs, here, |at, joined| {
        out.push(end(at, colour::BREADCRUMB, joined, 0.8));
    });
    let to = route
        .filter(|r| !r.points.is_empty())
        .and_then(|route| route_marks(route, here, frame.recording, weights, out));
    let outdoors = |p: &Position| p.cell.is_outdoor();
    // Along the walker's way the guide reaches its next corner, and the leg's trail goes on.
    let to = to.map(|to| {
        route
            .and_then(|r| r.ways.going())
            .and_then(|g| g.corners.get(g.ahead))
            .map_or(to, |c| c.at)
    });
    if let Some(to) = to.filter(|to| {
        settings.guide && (distance(here, to) <= ALWAYS_WITHIN || outdoors(here) && outdoors(to))
    }) {
        out.push(end(*here, colour::NEXT, false, 1.0));
        out.push(NavMark {
            draped: outdoors(here) && outdoors(&to),
            ..end(to, colour::NEXT, true, 1.0)
        });
    }
    if let Some(s) = frame.target.filter(|_| settings.los) {
        let c = if s.clear == Some(false) {
            colour::LOS_BLOCKED
        } else {
            colour::LOS_CLEAR
        };
        out.push(end(*here, c, false, 1.0));
        out.push(end(s.at, c, true, 1.0));
    }
    if settings.los_others {
        for s in frame.others.iter().take(OTHERS_MOST) {
            let c = if s.clear == Some(false) {
                colour::LOS_OTHER_BLOCKED
            } else {
                colour::LOS_OTHER_CLEAR
            };
            out.push(end(*here, c, false, 0.55));
            out.push(end(s.at, c, true, 0.55));
        }
    }
}

/// The breadcrumb trail's points drawn, oldest first, each with whether it joins the one before:
/// the crumbs within [`CRUMBS_WITHIN`] of the character, at most [`CRUMBS_MOST`] spread evenly
/// through them with the newest kept, broken where a teleport came between two.
fn crumb_marks(crumbs: &[(Position, bool)], here: &Position, mut lay: impl FnMut(Position, bool)) {
    let near: Vec<&(Position, bool)> = crumbs
        .iter()
        .filter(|(at, _)| flat(here, at) <= CRUMBS_WITHIN)
        .collect();
    let n = near.len();
    let step = n.div_ceil(CRUMBS_MOST).max(1);
    let mut picked: Vec<usize> = (0..n).rev().step_by(step).collect();
    picked.reverse();
    let mut before: Option<usize> = None;
    for i in picked {
        let teleported = before.is_some_and(|b| near[b + 1..=i].iter().any(|c| c.1));
        lay(near[i].0, before.is_some() && !teleported);
        before = Some(i);
    }
}

/// The route's rings, at most [`MOST`]; where the point walked to next lies, however far, while
/// the route is walked.
fn route_marks(
    route: &NavRoute,
    here: &Position,
    recording: bool,
    weights: (f32, f32),
    out: &mut Vec<NavMark>,
) -> Option<Position> {
    let most = MOST;
    let n = route.points.len();
    let placed = |i: usize| route.points[i].at;
    let walking = route.heading_to().is_some() && !recording;
    // A route not walked is shown about the point nearest the character; one recorded about its
    // newest.
    let next = route
        .heading_to()
        .filter(|_| !recording)
        .unwrap_or_else(|| {
            if recording {
                return n - 1;
            }
            (0..n)
                .filter_map(|i| placed(i).map(|at| (i, distance(here, &at))))
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map_or(0, |(i, _)| i)
        });
    let travel = Travel::new(route, next);
    let start = travel.ahead_from();
    // The steps chosen, the points behind first (nearest the next first), then those ahead.
    let mut behind = [0usize; MOST];
    let mut nb = 0;
    let behind_most = if walking { PASSED_MOST } else { MOST / 2 };
    for k in (0..start).rev() {
        if nb == behind_most.min(most) {
            break;
        }
        if placed(travel.at(k)).is_some_and(|at| distance(here, &at) <= REACH) {
            behind[nb] = k;
            nb += 1;
        }
    }
    // Only a route walked has next points to keep however far they are.
    let always = if walking { ALWAYS_NEXT } else { 0 };
    let mut ahead = [0usize; MOST];
    let mut na = 0;
    let mut met = 0;
    let mut first = None;
    for k in start..n {
        if nb + na == most {
            break;
        }
        let Some(at) = placed(travel.at(k)) else {
            continue;
        };
        first.get_or_insert(k);
        let d = distance(here, &at);
        if (met < always && d <= ALWAYS_WITHIN) || d <= REACH {
            ahead[na] = k;
            na += 1;
        }
        met += 1;
    }
    let steps = behind[..nb].iter().rev().chain(&ahead[..na]);
    // The step and place of the mark laid last, and whether the walk goes on from it elsewhere.
    let mut last: Option<(usize, Position, bool)> = None;
    // The leg being walked where it goes round something, and the corners left to the others.
    // (Turned back on a linear route, it is the trail to the point after, drawn with that one.)
    let place = |k: Option<usize>| k.and_then(|k| placed(travel.at(k)));
    let from_before = place(first.and_then(|f| (0..f).rev().find(|&k| place(Some(k)).is_some())));
    let from_after = place(first.and_then(|f| (f + 1..n).find(|&k| place(Some(k)).is_some())));
    let going = route
        .ways
        .going()
        .filter(|g| walking && (g.from.is_none() || g.from == from_before || g.from != from_after));
    let mut room = CORNERS_MOST - going.map_or(0, |g| g.corners.len().min(GOING_MOST));
    let mut corners: Vec<Corner> = Vec::new();
    // A line's corner: a mark with no ring, the trail to it in the colour of the point it leads to.
    let corner = |c: &Corner, colour: u32, joined: bool| NavMark {
        at: c.at,
        radius: 0.0,
        colour,
        glyph: NavGlyph::Point,
        heading: 0.0,
        next: false,
        joined,
        draped: c.at.cell.is_outdoor(),
        along: 0.0,
        ring_weight: weights.0,
        trail_weight: weights.1,
    };
    for &k in steps {
        let i = travel.at(k);
        let Some(at) = placed(i) else { continue };
        let role = if recording {
            Role::Recorded
        } else if !walking {
            Role::Shown
        } else if Some(k) == first {
            Role::Next
        } else if k >= start {
            Role::Ahead
        } else {
            Role::Passed
        };
        let (glyph, heading, breaks) = look(route, i);
        // The step met before this one with a place: joined when it is the mark laid last.
        let before = (0..k).rev().find(|&b| placed(travel.at(b)).is_some());
        let from = last
            .filter(|&(lk, _, lbreaks)| Some(lk) == before && !lbreaks)
            .map(|(_, lat, _)| lat);
        let mut joined = from.is_some_and(|lat| distance(&lat, &at) <= JOIN_MOST);
        let (mut along, mut weight) = (0.0, weights.1);
        if let Some(g) = going.filter(|_| Some(k) == first) {
            // The walker's way, from the point before where that is drawn, or from the first of
            // its corners near.
            let start = g.from.filter(|f| from == Some(*f) && near_leg(f, &g));
            (joined, along) = lay_going(&g, here, start.is_some(), out, |c, joined| {
                corner(c, colour(role, glyph), joined)
            });
        } else if let Some(lat) = from {
            match route.ways.known(&lat, &at, &mut corners) {
                Some(_) if corners.len() <= room => {
                    room -= corners.len();
                    joined |= !corners.is_empty();
                    for c in &corners {
                        out.push(NavMark {
                            along,
                            ..corner(c, colour(role, glyph), true)
                        });
                        along = c.along;
                    }
                }
                Some(_) => {}
                // The leg being walked goes straight until its way is planned.
                None if walking && Some(k) != first && !route.ways.walks(&lat, &at) => {
                    weight *= UNWALKED;
                }
                None => {}
            }
        }
        out.push(NavMark {
            at,
            radius: radius(role),
            colour: colour(role, glyph),
            glyph,
            heading,
            next: role == Role::Next,
            joined,
            draped: at.cell.is_outdoor(),
            along,
            ring_weight: weights.0,
            trail_weight: weight,
        });
        last = Some((k, at, breaks));
    }
    // A point too far to be ringed has its way there drawn as far as it is near.
    if let Some(g) = going.filter(|_| first.is_none_or(|f| !ahead[..na].contains(&f))) {
        lay_going(&g, here, false, out, |c, joined| {
            corner(c, colour::NEXT, joined)
        });
    }
    first.filter(|_| walking).and_then(|k| placed(travel.at(k)))
}

/// Whether the leg's way begins near enough to the point `from` before it to be joined to it.
fn near_leg(from: &Position, g: &ways::Going<'_>) -> bool {
    g.corners
        .first()
        .is_some_and(|c| distance(from, &c.at) <= JOIN_MOST)
}

/// The corners of the leg being walked, each made a mark by `mark` with whether it is joined to
/// the one before: from a few passed, `joined` to the mark laid before them where all are laid, to
/// the last within [`ALWAYS_WITHIN`]. Whether the leg's end is joined to them, and how far along
/// the leg its last stretch starts.
fn lay_going(
    g: &ways::Going<'_>,
    here: &Position,
    joined: bool,
    out: &mut Vec<NavMark>,
    mark: impl Fn(&Corner, bool) -> NavMark,
) -> (bool, f32) {
    let start = if g.corners.len() <= GOING_MOST {
        0
    } else {
        g.ahead.saturating_sub(GOING_BEHIND)
    };
    let near = |c: &Corner| flat(here, &c.at) <= ALWAYS_WITHIN;
    let mut before: Option<usize> = None;
    for (i, c) in g.corners.iter().enumerate().skip(start).take(GOING_MOST) {
        // One stretch past the reach is laid, so a long one is not cut short.
        if !near(c) && !before.is_some_and(|b| near(&g.corners[b])) {
            before = None;
            continue;
        }
        let run = i.checked_sub(1).map_or(0.0, |b| g.corners[b].along);
        out.push(NavMark {
            along: run,
            ..mark(c, before.is_some() || i == 0 && joined)
        });
        before = Some(i);
    }
    let last = g.corners.len() - 1;
    (before == Some(last), g.corners[last].along)
}

/// The text over the route's points, with where each stands, into `out` (emptied first): over
/// every point with a place within [`LABEL_WITHIN`] of the character its number as the Navigation
/// window counts them, and with names also what is done there. Off leaves none.
pub fn labels(
    route: &NavRoute,
    here: &Position,
    settings: Settings,
    out: &mut Vec<(Position, String)>,
) {
    out.clear();
    if settings.labels == 0 {
        return;
    }
    for (i, point) in route.points.iter().enumerate() {
        let Some(at) = point.at.filter(|at| distance(here, at) <= LABEL_WITHIN) else {
            continue;
        };
        let mut text = (i + 1).to_string();
        if let Some(does) = action(route, i).filter(|_| settings.labels > 1) {
            text = format!("{text} {does}");
        }
        out.push((at, text));
    }
}

/// What is done at point `i` beyond walking there, in a few words: a jump, a named point's name,
/// or the first step done there with no place of its own.
fn action(route: &NavRoute, i: usize) -> Option<String> {
    let n = route.points.len();
    let words = match &route.points[i].kind {
        Kind::Jump { .. } => Some("Jump".to_owned()),
        Kind::Named(what) => Some(what.clone()),
        _ => {
            let j = if i + 1 < n {
                i + 1
            } else if route.circular() && n > 1 {
                0
            } else {
                return None;
            };
            let q = &route.points[j];
            if q.at.is_some() {
                None
            } else {
                q.kind.done()
            }
        }
    }?;
    Some(if words.chars().count() > LABEL_CHARS {
        let kept: String = words.chars().take(LABEL_CHARS - 2).collect();
        format!("{kept}..")
    } else {
        words
    })
}

/// The Navigation card's lines for a route: its name, the step walked to, where that is or what is
/// done there, the step after it and how far is left, with the way to the step's place.
#[derive(Debug, Clone, PartialEq)]
pub struct NavCard {
    pub route: String,
    /// "Waypoint 2 of 10", or how many points a recording has.
    pub step: String,
    /// "42.4N 33.6E. 18 m away.", or what is done at a step with no place.
    pub place: Option<String>,
    pub next: Option<String>,
    pub left: Option<String>,
    /// The way to the step's place, radians clockwise from north, and how far, metres.
    pub bearing: Option<f32>,
    pub metres: Option<f32>,
}

/// The Navigation card's lines for `route` with the character at `here`, or for a recording of
/// `recorded` points: none without either.
#[must_use]
pub fn card(route: Option<&NavRoute>, here: &Position, recorded: Option<usize>) -> Option<NavCard> {
    if let Some(n) = recorded {
        return Some(NavCard {
            route: "Recording a route".into(),
            step: if n == 1 {
                "1 point added.".into()
            } else {
                format!("{n} points added.")
            },
            place: None,
            next: None,
            left: None,
            bearing: None,
            metres: None,
        });
    }
    let route = route.filter(|r| !r.points.is_empty())?;
    let n = route.points.len();
    let idx = route.active().min(n - 1);
    let p = &route.points[idx];
    let name = if route.name.is_empty() {
        "Unsaved route".to_owned()
    } else {
        route.name.clone()
    };
    let place = match (p.at, p.kind.done()) {
        (Some(at), _) => {
            let away = format!("{} away.", distance_text(f64::from(flat(here, &at))));
            Some(match p.coords {
                Some((ns, ew)) => format!("{}. {away}", place_text(f64::from(ns), f64::from(ew))),
                None => away,
            })
        }
        (None, Some(done)) => Some(format!("{done}.")),
        (None, None) => None,
    };
    let next = if idx + 1 < n {
        Some(idx + 1)
    } else if route.circular() && n > 1 {
        Some(0)
    } else {
        None
    };
    let next = next.map(|ni| match route.points[ni].kind.done() {
        Some(done) => format!("Next, {}.", lower_first(&done)),
        None => format!("Next is waypoint {}.", ni + 1),
    });
    let remain = remaining(route, idx, here);
    let left = (remain > 0.0).then(|| {
        let d = distance_text(f64::from(remain));
        if route.circular() {
            format!("{d} left in the loop.")
        } else {
            format!("{d} left on the route.")
        }
    });
    Some(NavCard {
        route: name,
        step: format!("Waypoint {} of {n}", idx + 1),
        place,
        next,
        left,
        bearing: p.at.map(|at| bearing(here, &at)),
        metres: p.at.map(|at| flat(here, &at)),
    })
}

/// The walked length from `here` through the route's placed points from `idx` to its end, or round
/// a circular route once, metres.
fn remaining(route: &NavRoute, idx: usize, here: &Position) -> f32 {
    let pts = &route.points;
    let n = pts.len();
    if idx >= n {
        return 0.0;
    }
    let steps = if route.circular() { n } else { n - idx };
    let mut total = 0.0;
    let mut prev: Option<Position> = None;
    for s in 0..steps {
        let p = &pts[(idx + s) % n];
        let Some(at) = p.at else {
            // A portal or a recall moves the character: the walk starts again after it.
            if matches!(p.kind, Kind::Portal(_) | Kind::Recall(_) | Kind::Item(_)) {
                prev = None;
            }
            continue;
        };
        total += match prev {
            Some(q) => flat(&q, &at),
            None if s == 0 => flat(here, &at),
            None => 0.0,
        };
        prev = Some(at);
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;

    // The rings, the ways' corners, the trail, the guide line and every line of sight fit the world's frame.
    const _: () = assert!(
        MOST + CORNERS_MOST + CRUMBS_MOST + 2 + 2 + 2 * OTHERS_MOST
            <= pyreal_engine::renderer::NAV_MARKS
    );
    use pyreal_primitives::{CellId, Frame as Place, Quat, Vec3};

    /// A place in Holtburg's block, `x` metres east.
    fn at(x: f32) -> Position {
        Position {
            cell: CellId(0xA9B4_0001),
            frame: Place::new(Vec3::new(x, 10.0, 50.0), Quat::IDENTITY),
        }
    }

    fn east(xs: &[f32], active: Option<usize>, shape: Shape) -> NavRoute {
        NavRoute {
            name: "East".into(),
            points: xs.iter().map(|x| NavPoint::walk(at(*x))).collect(),
            shape,
            active,
            to_waypoint: false,
            ways: Ways::default(),
        }
    }

    fn xs(out: &[NavMark]) -> Vec<f32> {
        out.iter().map(|m| m.at.frame.origin.x).collect()
    }

    fn laid(route: &NavRoute, here: f32, settings: Settings) -> Vec<NavMark> {
        let mut out = Vec::new();
        marks(
            Some(route),
            &at(here),
            &Frame::default(),
            settings,
            &mut out,
        );
        out
    }

    #[test]
    fn the_thickness_guide_line_and_labels_are_as_set() {
        let route = east(&[0.0, 10.0, 20.0, 200.0], Some(1), Shape::Once);
        let set = Settings {
            ring: 12.0,
            line: 3.0,
            guide: true,
            ..Settings::default()
        };
        let out = laid(&route, 4.0, set);
        // The leg to the third point is not walked yet, and thinner by its share.
        assert!(out.iter().all(|m| {
            let share = if m.colour == colour::AHEAD {
                UNWALKED
            } else {
                1.0
            };
            (m.trail_weight - 0.5 * share).abs() < 1e-6 || !m.joined
        }));
        assert!(out.iter().all(|m| (m.ring_weight - 2.0).abs() < 1e-6));
        // The guide's two ends come last: from the character to the next point, with no rings.
        let guide = &out[out.len() - 2..];
        assert_eq!(xs(guide), [4.0, 10.0]);
        assert!(guide.iter().all(|m| m.radius == 0.0));
        assert!(!guide[0].joined && guide[1].joined);
        let mut said = Vec::new();
        labels(&route, &at(4.0), set, &mut said);
        let words: Vec<&str> = said.iter().map(|(_, t)| t.as_str()).collect();
        // Each point near by its number, the far one none, whether passed or ahead.
        assert_eq!(words, ["1", "2", "3"]);
        labels(&route, &at(4.0), Settings { labels: 0, ..set }, &mut said);
        assert!(said.is_empty(), "Off leaves the next points unlabelled too");
    }

    #[test]
    fn the_next_point_is_drawn_turning_in_its_colour_the_passed_grey_and_those_ahead_teal() {
        let route = east(&[0.0, 10.0, 20.0, 30.0, 40.0], Some(2), Shape::Once);
        let out = laid(&route, 15.0, Settings::default());
        assert_eq!(xs(&out), [0.0, 10.0, 20.0, 30.0, 40.0]);
        let colours: Vec<u32> = out.iter().map(|m| m.colour).collect();
        assert_eq!(
            colours,
            [
                colour::PASSED,
                colour::PASSED,
                colour::NEXT,
                colour::AHEAD,
                colour::AHEAD
            ]
        );
        assert_eq!(
            out.iter().map(|m| m.next).collect::<Vec<_>>(),
            [false, false, true, false, false]
        );
        assert!(out[2].radius > out[3].radius && out[3].radius > out[0].radius);
        // In the walk's order, each joined to the one before.
        assert!(!out[0].joined && out[1..].iter().all(|m| m.joined));
    }

    #[test]
    fn far_points_are_left_out_but_never_the_next_few() {
        // Points every 50 m east; the character at the first, walking to the sixth, 250 m off.
        let xs_all: Vec<f32> = (0..12).map(|i| i as f32 * 50.0).collect();
        let route = east(&xs_all, Some(5), Shape::Once);
        let out = laid(&route, 0.0, Settings::default());
        // The two passed within 60 m, and the next three however far.
        assert_eq!(xs(&out), [0.0, 50.0, 250.0, 300.0, 350.0]);
        assert!(out[2].next);
        // The next three are drawn only within two landblocks.
        let far = east(&[0.0, 500.0, 900.0], Some(1), Shape::Once);
        assert_eq!(xs(&laid(&far, 0.0, Settings::default())), [0.0]);
    }

    /// A place in Holtburg's block, `x` metres east and `y` north.
    fn off(x: f32, y: f32) -> Position {
        let mut p = at(x);
        p.frame.origin.y = y;
        p
    }

    /// `route` with the walker going round by `way`, the character at `here`.
    fn walked(route: &mut NavRoute, way: &[Position], here: &Position) {
        let (to, before) = route.leg();
        let goal = to.expect("a point walked to");
        let walker = ways::Walker::Round { way, goal: &goal };
        route.ways.follow(to, before, walker, here);
    }

    #[test]
    fn the_leg_being_walked_and_the_guide_follow_the_walkers_way() {
        let mut route = east(&[0.0, 40.0, 80.0], Some(1), Shape::Once);
        let way = [at(0.0), off(10.0, 30.0), off(30.0, 30.0), at(40.0)];
        walked(&mut route, &way, &at(0.0));
        let guided = Settings {
            guide: true,
            ..Settings::default()
        };
        let out = laid(&route, 0.0, guided);
        // The first point, the way's corners, the point walked to, the one after; then the guide
        // from the character to the next corner.
        assert_eq!(xs(&out), [0.0, 10.0, 30.0, 40.0, 80.0, 0.0, 10.0]);
        assert!(out[1..5].iter().all(|m| m.joined && m.draped));
        assert!(out[1..3]
            .iter()
            .all(|m| m.radius == 0.0 && m.colour == colour::NEXT));
        // The dashes run on from stretch to stretch.
        assert_eq!(out[1].along, 0.0);
        assert!((out[2].along - out[1].along - flat(&at(0.0), &off(10.0, 30.0))).abs() < 1e-3);
        assert!((out[3].along - out[2].along - 20.0).abs() < 1e-3);
        // The leg after is not walked yet: straight, and thinner.
        assert!((out[3].trail_weight - 1.0).abs() < 1e-6);
        assert!((out[4].trail_weight - UNWALKED).abs() < 1e-6);
        // Past the first corner the line stays, and the guide goes on to the next.
        walked(&mut route, &way[1..], &off(12.0, 30.0));
        let mut on = Vec::new();
        marks(
            Some(&route),
            &off(12.0, 30.0),
            &Frame::default(),
            guided,
            &mut on,
        );
        assert_eq!(on[..5], out[..5]);
        assert_eq!(xs(&on[5..]), [12.0, 30.0]);
        // The point reached, its leg keeps the way it was walked.
        route.active = Some(2);
        let (to, before) = route.leg();
        route
            .ways
            .follow(to, before, ways::Walker::Resting, &at(40.0));
        let out = laid(&route, 40.0, Settings::default());
        assert_eq!(xs(&out), [0.0, 10.0, 30.0, 40.0, 80.0]);
        assert!(out[1..].iter().all(|m| m.trail_weight == 1.0));
        assert!(out[1].colour == colour::PASSED && out[4].colour == colour::NEXT);
    }

    #[test]
    fn a_leg_walked_back_on_a_linear_route_is_drawn_once() {
        let mut route = east(&[0.0, 40.0, 80.0], Some(2), Shape::Linear);
        route.ways.follow(
            Some(at(80.0)),
            Some(at(40.0)),
            ways::Walker::Resting,
            &at(80.0),
        );
        route.active = Some(1);
        let way = [at(80.0), off(60.0, 30.0), at(40.0)];
        walked(&mut route, &way, &at(80.0));
        let out = laid(&route, 80.0, Settings::default());
        assert_eq!(xs(&out), [40.0, 60.0, 80.0], "the corner between its ends");
        assert!(out[1].joined && out[2].joined);
    }

    #[test]
    fn a_far_points_way_is_drawn_as_far_as_it_is_near_and_no_way_is_more_than_its_corners() {
        // A journey's step 900 m off: nothing of the route stands near, the way does.
        let mut route = east(&[900.0], Some(0), Shape::Once);
        let zigzag: Vec<Position> = (0..90)
            .map(|i| off(i as f32 * 10.0, if i % 2 == 0 { 0.0 } else { 8.0 }))
            .chain([at(900.0)])
            .collect();
        walked(&mut route, &zigzag, &zigzag[0]);
        let out = laid(&route, 0.0, Settings::default());
        assert!(out.len() <= GOING_MOST && out.len() > 30, "{}", out.len());
        assert!(!out[0].joined && out[1..].iter().all(|m| m.joined));
        // Far along it, the corners round the character are the ones drawn.
        let here = zigzag[50];
        walked(&mut route, &zigzag[50..], &here);
        let mut out = Vec::new();
        marks(
            Some(&route),
            &here,
            &Frame::default(),
            Settings::default(),
            &mut out,
        );
        assert!(out.len() <= GOING_MOST);
        let first = xs(&out)[0];
        assert!((400.0..500.0).contains(&first), "{first}");
    }

    #[test]
    fn the_guide_line_reaches_a_far_point_outdoors_laid_on_the_land() {
        // The developer's desert walk: the one step 1.1 km off.
        let route = east(&[1100.0], Some(0), Shape::Once);
        let guided = Settings {
            guide: true,
            ..Settings::default()
        };
        let out = laid(&route, 0.0, guided);
        assert_eq!(xs(&out), [0.0, 1100.0], "the guide's two ends alone");
        assert!(out[1].joined && out[1].draped && !out[0].draped);
        // Near, outdoors, it is laid on the land too.
        let near = laid(&east(&[0.0, 30.0], Some(1), Shape::Once), 0.0, guided);
        assert!(near.last().is_some_and(|m| m.joined && m.draped));
        // Indoors a far point stays unguided, and a near one keeps its straight line.
        let inside = |mut r: NavRoute| {
            for p in &mut r.points {
                p.at.as_mut().expect("a place").cell = CellId(0x01D9_0105);
            }
            r
        };
        let mut here = at(0.0);
        here.cell = CellId(0x01D9_0105);
        let mut out = Vec::new();
        let far = inside(east(&[1100.0], Some(0), Shape::Once));
        marks(Some(&far), &here, &Frame::default(), guided, &mut out);
        assert!(out.is_empty());
        let near = inside(east(&[30.0], Some(0), Shape::Once));
        marks(Some(&near), &here, &Frame::default(), guided, &mut out);
        assert!(out.last().is_some_and(|m| m.joined && !m.draped));
    }

    #[test]
    fn to_waypoint_is_marked_from_its_first_step_before_start() {
        let mut route = east(&[200.0, 1100.0], None, Shape::Once);
        let guided = Settings {
            guide: true,
            ..Settings::default()
        };
        // Another route not walked shows only what is near.
        assert!(laid(&route, 0.0, guided).is_empty());
        route.to_waypoint = true;
        let out = laid(&route, 0.0, guided);
        // Its first step is the next, ringed and guided to; the far one past it is not ringed.
        assert_eq!(xs(&out), [200.0, 0.0, 200.0]);
        assert!(out[0].next && out[0].colour == colour::NEXT);
        assert!(out[2].draped);
        let mut said = Vec::new();
        labels(&route, &at(0.0), guided, &mut said);
        let words: Vec<&str> = said.iter().map(|(_, t)| t.as_str()).collect();
        assert!(
            words.is_empty(),
            "a point past the label range has none, next or not"
        );
    }

    #[test]
    fn a_long_route_draws_at_most_its_rings_the_points_ahead_first() {
        let xs_all: Vec<f32> = (0..100).map(|i| i as f32).collect();
        let route = east(&xs_all, Some(50), Shape::Once);
        let out = laid(&route, 50.0, Settings::default());
        assert_eq!(out.len(), MOST);
        assert_eq!(
            out.iter().filter(|m| m.colour == colour::PASSED).count(),
            PASSED_MOST
        );
        assert_eq!(
            xs(&out)[PASSED_MOST],
            50.0,
            "the next point first after the passed"
        );
        assert!(out[PASSED_MOST].next);
    }

    #[test]
    fn what_a_point_does_gives_its_colour_and_picture_and_a_portal_ends_its_trail() {
        let place = |x: f32, kind: Kind| NavPoint {
            at: Some(at(x)),
            kind,
            doorway: false,
            coords: None,
        };
        let step = |kind: Kind| NavPoint {
            at: None,
            kind,
            doorway: false,
            coords: None,
        };
        let route = NavRoute {
            name: String::new(),
            points: vec![
                place(0.0, Kind::Point),
                place(10.0, Kind::Point),
                // A wait at the point before it.
                step(Kind::Pause(5.0)),
                place(
                    20.0,
                    Kind::Jump {
                        heading: 90.0,
                        hold: 0.5,
                        walk: false,
                    },
                ),
                place(30.0, Kind::Point),
                step(Kind::Vendor("Bob".into())),
                place(40.0, Kind::Point),
                step(Kind::Portal("Holtburg Portal".into())),
                place(50.0, Kind::Point),
                step(Kind::Recall("Lifestone Recall".into())),
                place(60.0, Kind::Point),
            ],
            shape: Shape::Once,
            active: Some(0),
            to_waypoint: false,
            ways: Ways::default(),
        };
        let out = laid(&route, 0.0, Settings::default());
        let looks: Vec<(NavGlyph, u32)> = out.iter().map(|m| (m.glyph, m.colour)).collect();
        assert_eq!(
            looks,
            [
                (NavGlyph::Point, colour::NEXT),
                (NavGlyph::Pause, colour::PAUSE),
                (NavGlyph::Jump, colour::JUMP),
                (NavGlyph::Use, colour::USE),
                (NavGlyph::Portal, colour::PORTAL),
                (NavGlyph::Recall, colour::RECALL),
                (NavGlyph::Point, colour::AHEAD),
            ]
        );
        assert!((out[2].heading - 90f32.to_radians()).abs() < 1e-6);
        let joined: Vec<bool> = out.iter().map(|m| m.joined).collect();
        // No trail leaves the point a portal is used at, nor the one a recall is cast at.
        assert_eq!(joined, [false, true, true, true, true, false, false]);
    }

    #[test]
    fn a_circular_route_goes_on_past_its_end_and_joins_its_last_point_to_its_first() {
        let route = east(
            &[0.0, 10.0, 20.0, 30.0, 40.0, 50.0, 60.0],
            Some(5),
            Shape::Circular,
        );
        let out = laid(&route, 50.0, Settings::default());
        // Two behind (a third of seven, less one), then the next round past the end.
        assert_eq!(xs(&out), [30.0, 40.0, 50.0, 60.0, 0.0, 10.0, 20.0]);
        assert!(out[2].next);
        assert!(out[4].joined, "the last point joined to the first");
    }

    #[test]
    fn a_route_not_walked_is_shown_from_the_nearest_point_in_one_colour() {
        let route = east(&[0.0, 10.0, 20.0, 30.0, 300.0], None, Shape::Once);
        let out = laid(&route, 22.0, Settings::default());
        assert_eq!(xs(&out), [0.0, 10.0, 20.0, 30.0]);
        assert!(out.iter().all(|m| m.colour == colour::AHEAD && !m.next));
    }

    #[test]
    fn a_route_recorded_is_drawn_in_the_recordings_colour() {
        let route = east(&[0.0, 10.0, 20.0], None, Shape::Once);
        let mut out = Vec::new();
        let frame = Frame {
            recording: true,
            ..Frame::default()
        };
        marks(
            Some(&route),
            &at(20.0),
            &frame,
            Settings::default(),
            &mut out,
        );
        assert_eq!(xs(&out), [0.0, 10.0, 20.0]);
        assert!(out.iter().all(|m| m.colour == colour::RECORDED));
    }

    #[test]
    fn the_line_of_sight_is_drawn_while_set_in_its_verdicts_colour() {
        let mut out = Vec::new();
        let frame = Frame {
            target: Some(Sight {
                at: at(15.0),
                clear: Some(false),
            }),
            ..Frame::default()
        };
        marks(None, &at(0.0), &frame, Settings::default(), &mut out);
        assert!(out.is_empty(), "off at first");
        let los = Settings {
            los: true,
            ..Settings::default()
        };
        marks(None, &at(0.0), &frame, los, &mut out);
        assert_eq!(xs(&out), [0.0, 15.0]);
        assert!(out
            .iter()
            .all(|m| m.colour == colour::LOS_BLOCKED && m.radius == 0.0));
        assert!(out[1].joined);
    }

    #[test]
    fn the_card_tells_the_step_where_it_is_the_next_and_what_is_left() {
        let mut route = east(&[0.0, 10.0, 20.0], Some(1), Shape::Circular);
        route.name = "Holtburg Loop".into();
        route.points[1].coords = Some((42.4, 33.6));
        let c = card(Some(&route), &at(4.0), None).expect("a card");
        assert_eq!(c.route, "Holtburg Loop");
        assert_eq!(c.step, "Waypoint 2 of 3");
        assert_eq!(c.place.as_deref(), Some("42.4N 33.6E. 6 m away."));
        assert_eq!(c.next.as_deref(), Some("Next is waypoint 3."));
        // 6 m to the second, 10 to the third and 20 back to the first.
        assert_eq!(c.left.as_deref(), Some("36 m left in the loop."));
        assert!((c.bearing.expect("a way") - std::f32::consts::FRAC_PI_2).abs() < 1e-4);
        assert_eq!(c.metres, Some(6.0));
        route.points.push(NavPoint {
            at: None,
            kind: Kind::Portal("Holtburg Portal".into()),
            doorway: false,
            coords: None,
        });
        route.active = Some(2);
        let c = card(Some(&route), &at(4.0), None).expect("a card");
        assert_eq!(c.next.as_deref(), Some("Next, use Holtburg Portal."));
        route.active = Some(3);
        let c = card(Some(&route), &at(4.0), None).expect("a card");
        assert_eq!(c.place.as_deref(), Some("Use Holtburg Portal."));
        assert_eq!(c.bearing, None);
        assert!(card(None, &at(0.0), None).is_none());
        let rec = card(None, &at(0.0), Some(4)).expect("a recording's card");
        assert_eq!(rec.step, "4 points added.");
    }

    #[test]
    fn the_names_setting_says_what_is_done_at_every_point_near() {
        let mut route = east(&[0.0, 10.0, 20.0], Some(1), Shape::Once);
        route.points.insert(
            2,
            NavPoint {
                at: None,
                kind: Kind::Portal("Holtburg Portal".into()),
                doorway: false,
                coords: None,
            },
        );
        route.points[3].kind = Kind::Jump {
            heading: 0.0,
            hold: 0.5,
            walk: false,
        };
        let mut said = Vec::new();
        let names = Settings {
            labels: 2,
            ..Settings::default()
        };
        labels(&route, &at(4.0), names, &mut said);
        let words: Vec<&str> = said.iter().map(|(_, t)| t.as_str()).collect();
        assert_eq!(words, ["1", "2 Use Holtburg Portal", "4 Jump"]);
        labels(&route, &at(4.0), Settings::default(), &mut said);
        let words: Vec<&str> = said.iter().map(|(_, t)| t.as_str()).collect();
        assert_eq!(words, ["1", "2", "4"]);
    }

    #[test]
    fn the_breadcrumb_trail_is_drawn_while_kept_and_breaks_at_a_teleport() {
        let mut out = Vec::new();
        marks(
            None,
            &at(118.0),
            &Frame::default(),
            Settings::default(),
            &mut out,
        );
        assert!(out.is_empty(), "no trail while Breadcrumbs is off");
        let crumbs: Vec<(Position, bool)> =
            (0..60).map(|i| (at(i as f32 * 2.0), i == 40)).collect();
        let frame = Frame {
            crumbs,
            ..Frame::default()
        };
        marks(None, &at(118.0), &frame, Settings::default(), &mut out);
        assert!(out.len() <= CRUMBS_MOST && out.len() >= CRUMBS_MOST - 1);
        assert!(out
            .iter()
            .all(|m| m.colour == colour::BREADCRUMB && m.radius == 0.0));
        assert_eq!(*xs(&out).last().unwrap(), 118.0, "the newest kept");
        let breaks = out.iter().skip(1).filter(|m| !m.joined).count();
        assert_eq!(breaks, 1, "broken once, at the teleport");
    }

    #[test]
    fn the_lines_to_the_other_monsters_are_drawn_softer_while_set() {
        let sight = |x: f32, clear: bool| Sight {
            at: at(x),
            clear: Some(clear),
        };
        let frame = Frame {
            others: (0..15).map(|i| sight(5.0 + i as f32, i % 2 == 0)).collect(),
            ..Frame::default()
        };
        let mut out = Vec::new();
        marks(None, &at(0.0), &frame, Settings::default(), &mut out);
        assert!(out.is_empty(), "off at first");
        let on = Settings {
            los_others: true,
            ..Settings::default()
        };
        marks(None, &at(0.0), &frame, on, &mut out);
        assert_eq!(out.len(), 2 * OTHERS_MOST, "the twelve nearest");
        assert_eq!(out[1].colour, colour::LOS_OTHER_CLEAR);
        assert_eq!(out[3].colour, colour::LOS_OTHER_BLOCKED);
        assert!(out[1].joined && !out[2].joined);
        assert!(out[1].trail_weight < 1.0);
    }
}
