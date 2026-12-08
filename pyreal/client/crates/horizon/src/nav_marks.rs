//! The navigation marks: the route Hunting a route follows (or the one being recorded) laid on the
//! ground as rings, the selection ring's own drawing in colours of their own, so a player sees
//! where the character walks next and what it does there. Which of the route's points are drawn,
//! in which colour and picture, and whether a trail joins them, is decided here; the world draws
//! them ([`pyreal_client_contract::overlay::NavMark`]).
//!
//! A long route is not drawn whole: the next few points always are, and the others within the
//! reach the player set of where the character stands, a few of those passed among them, at most
//! [`MOST`] in all.

use pyreal_client_contract::overlay::{NavGlyph, NavMark};
use pyreal_primitives::Position;

use crate::ui::colours::nav as colour;

/// The settings file's keys: the marks shown, how far from the character they are drawn, and
/// RynthAi's marker display settings.
pub const ON_KEY: &str = "nav-markers";
pub const REACH_KEY: &str = "nav-marker-reach";
pub const RING_KEY: &str = "nav-marker-ring";
pub const LINE_KEY: &str = "nav-marker-line";
pub const LABELS_KEY: &str = "nav-marker-labels";
pub const GUIDE_KEY: &str = "nav-marker-guide";
/// RynthAi's range of ring and line thickness, and its usual, drawn as Pyreal draws its own.
pub const THICKNESS_RANGE: (f32, f32) = (1.0, 16.0);
pub const USUAL_THICKNESS: f32 = 6.0;
/// How near a point's label is shown, metres (RynthAi's 60 yd).
pub const LABEL_WITHIN: f32 = 54.9;
/// The reach's range and its default, metres.
pub const REACH_RANGE: (f32, f32) = (10.0, 400.0);
pub const DEFAULT_REACH: f32 = 60.0;

/// The most marks drawn at once: the world's frame holds this many.
pub const MOST: usize = 16;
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
/// The points of a circular route counted behind the next, at most.
const CIRCLE_BEHIND: usize = 8;

/// Whether the marks are drawn, and how far from the character.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    pub on: bool,
    /// Metres.
    pub reach: f32,
    /// The rings' and the trails' thickness, on RynthAi's scale.
    pub ring: f32,
    pub line: f32,
    /// Text over the points near: 0 none, 1 numbers, 2 numbers and what is done there.
    pub labels: u8,
    /// A line from the character to the point walked to.
    pub guide: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            on: true,
            reach: DEFAULT_REACH,
            ring: USUAL_THICKNESS,
            line: USUAL_THICKNESS,
            labels: 1,
            guide: false,
        }
    }
}

impl Settings {
    /// Take the settings file's line `key` = `value` when it is one of these; whether it was.
    pub fn set(&mut self, key: &str, value: &str) -> bool {
        match key {
            ON_KEY => self.on = crate::options::parse_switch(value),
            REACH_KEY => {
                if let Some(m) = crate::options::parse_in(value, REACH_RANGE) {
                    self.reach = m.round();
                }
            }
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
            _ => return false,
        }
        true
    }

    /// The settings file's lines for them.
    #[must_use]
    pub fn to_text(&self) -> String {
        format!(
            "{ON_KEY}={}\n{REACH_KEY}={}\n{RING_KEY}={}\n{LINE_KEY}={}\n{LABELS_KEY}={}\n\
             {GUIDE_KEY}={}\n",
            self.on, self.reach, self.ring, self.line, self.labels, self.guide
        )
    }
}

/// The change to the interface's settings that turns the marks on or off: what a switch for them
/// elsewhere (a dashboard's) hands to
/// [`crate::runtime::HorizonFrontEnd::apply_settings`], or pushes to its frame's settings.
#[must_use]
pub fn setting(on: bool) -> (String, String) {
    (ON_KEY.to_owned(), on.to_string())
}

/// The change that sets the reach to `metres`, held to [`REACH_RANGE`].
#[must_use]
pub fn reach_setting(metres: f32) -> (String, String) {
    let m = metres.clamp(REACH_RANGE.0, REACH_RANGE.1).round();
    (REACH_KEY.to_owned(), m.to_string())
}

/// How a route goes on at its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Shape {
    /// It starts over.
    Circular,
    /// It turns back.
    BackAndForth,
    /// It ends.
    #[default]
    Once,
}

/// One point of a route as the marks read it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NavPoint {
    /// Where it is; a point with no place (a wait, a recall, a line said) happens at the point
    /// before it, and its picture is that point's.
    pub at: Option<Position>,
    pub glyph: NavGlyph,
    /// A jump's way, radians clockwise from north.
    pub heading: f32,
}

/// The route the marks show.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct NavRoute {
    pub points: Vec<NavPoint>,
    pub shape: Shape,
    /// The point walked to next, while the route is walked.
    pub next: Option<usize>,
    /// A route that turns back is walked back toward its first point.
    pub backward: bool,
    /// The route being recorded, its newest point last.
    pub recording: bool,
}

impl NavRoute {
    /// The route being recorded through `points`, its newest last.
    #[must_use]
    pub fn recorded(points: impl IntoIterator<Item = Position>) -> Self {
        let points: Vec<NavPoint> = points
            .into_iter()
            .map(|at| NavPoint {
                at: Some(at),
                glyph: NavGlyph::Point,
                heading: 0.0,
            })
            .collect();
        Self {
            next: points.len().checked_sub(1),
            points,
            shape: Shape::Once,
            backward: true,
            recording: true,
        }
    }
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

/// The route's points in the order the character meets them: step `k` of the walk is point
/// `at(k)`, and the walk reaches its next point at step `ahead_from`.
struct Travel {
    n: usize,
    shape: Shape,
    next: usize,
    backward: bool,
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
            backward: route.backward && shape != Shape::Circular,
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
            _ if self.backward => self.n - 1 - k,
            _ => k,
        }
    }

    const fn ahead_from(&self) -> usize {
        match self.shape {
            Shape::Circular => self.behind,
            _ if self.backward => self.n - 1 - self.next,
            _ => self.next,
        }
    }
}

/// What point `i` shows: its own picture, or when it is a plain point the picture of the first
/// thing done there (the points with no place after it), a jump's way, and whether the walk goes
/// on from it elsewhere (a portal used or a recall cast there), so no trail leaves it.
fn look(route: &NavRoute, i: usize) -> (NavGlyph, f32, bool) {
    let n = route.points.len();
    let own = route.points[i];
    let (mut glyph, mut heading) = (own.glyph, own.heading);
    let mut breaks = glyph == NavGlyph::Portal;
    let mut j = i;
    for _ in 1..n {
        j = if j + 1 < n {
            j + 1
        } else if route.shape == Shape::Circular {
            0
        } else {
            break;
        };
        let q = route.points[j];
        if q.at.is_some() {
            break;
        }
        if glyph == NavGlyph::Point {
            (glyph, heading) = (q.glyph, q.heading);
        }
        breaks |= q.glyph == NavGlyph::Recall;
    }
    (glyph, heading, breaks)
}

/// The marks for `route` with the character at `here`, in the order the walk meets them, into
/// `out` (emptied first): the point walked to next and the [`ALWAYS_NEXT`] from it however far
/// they are (within [`ALWAYS_WITHIN`]), the other points ahead within the reach, then up to
/// [`PASSED_MOST`] passed within it, at most [`MOST`] in all, the points ahead first. A route
/// not walked is shown from the point nearest the character. None while the marks are off, or
/// with nowhere to stand.
pub fn marks(
    route: &NavRoute,
    here: Option<&Position>,
    settings: Settings,
    out: &mut Vec<NavMark>,
) {
    out.clear();
    let (Some(here), true) = (here, settings.on) else {
        return;
    };
    let n = route.points.len();
    let placed = |i: usize| route.points[i].at;
    let walking = route.next.is_some();
    // A route not walked is shown about the point nearest the character.
    let next = route.next.unwrap_or_else(|| {
        (0..n)
            .filter_map(|i| placed(i).map(|at| (i, distance(here, &at))))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map_or(0, |(i, _)| i)
    });
    if n == 0 {
        return;
    }
    let travel = Travel::new(route, next);
    let start = travel.ahead_from();
    // The guide line takes two of the frame's marks: its ends, with no rings of their own.
    let guided = settings.guide && walking && !route.recording;
    let most = if guided { MOST - 2 } else { MOST };
    let weights = (
        settings.ring / USUAL_THICKNESS,
        settings.line / USUAL_THICKNESS,
    );
    let reach = settings.reach;
    // The steps chosen, the points behind first (nearest the next first), then those ahead.
    let mut behind = [0usize; MOST];
    let mut nb = 0;
    let behind_most = if walking && !route.recording {
        PASSED_MOST
    } else {
        MOST / 2
    };
    for k in (0..start).rev() {
        if nb == behind_most {
            break;
        }
        if placed(travel.at(k)).is_some_and(|at| distance(here, &at) <= reach) {
            behind[nb] = k;
            nb += 1;
        }
    }
    // Only a route walked has next points to keep however far they are.
    let always = if walking && !route.recording {
        ALWAYS_NEXT
    } else {
        0
    };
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
        if (met < always && d <= ALWAYS_WITHIN) || d <= reach {
            ahead[na] = k;
            na += 1;
        }
        met += 1;
    }
    let steps = behind[..nb].iter().rev().chain(&ahead[..na]);
    // The step and place of the mark laid last, and whether the walk goes on from it elsewhere.
    let mut last: Option<(usize, Position, bool)> = None;
    for &k in steps {
        let i = travel.at(k);
        let Some(at) = placed(i) else { continue };
        let role = if route.recording {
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
        let joined = last.is_some_and(|(lk, lat, lbreaks)| {
            Some(lk) == before && !lbreaks && distance(&lat, &at) <= JOIN_MOST
        });
        out.push(NavMark {
            at,
            radius: radius(role),
            colour: colour(role, glyph),
            glyph,
            heading,
            next: role == Role::Next,
            joined,
            ring_weight: weights.0,
            trail_weight: weights.1,
        });
        last = Some((k, at, breaks));
    }
    let to = out.iter().find(|m| m.next).map(|m| m.at);
    if let Some(to) = to.filter(|to| guided && distance(here, to) <= ALWAYS_WITHIN) {
        let end = |at: Position, joined: bool| NavMark {
            at,
            radius: 0.0,
            colour: colour::NEXT,
            glyph: NavGlyph::Point,
            heading: 0.0,
            next: false,
            joined,
            ring_weight: weights.0,
            trail_weight: weights.1,
        };
        out.push(end(*here, false));
        out.push(end(to, true));
    }
}

/// The text over the route's points near the character, with where each stands, into `out`
/// (emptied first): each point's number as the Navigation window counts them, and with names also
/// what is done there. A point with no place is told over the point before it.
pub fn labels(
    route: &NavRoute,
    here: Option<&Position>,
    settings: Settings,
    out: &mut Vec<(Position, String)>,
) {
    out.clear();
    let (Some(here), true) = (here, settings.on && settings.labels > 0 && !route.recording) else {
        return;
    };
    for (i, point) in route.points.iter().enumerate() {
        let Some(at) = point.at.filter(|at| distance(here, at) <= LABEL_WITHIN) else {
            continue;
        };
        let mut text = (i + 1).to_string();
        let (glyph, ..) = look(route, i);
        let does = match glyph {
            NavGlyph::Point => None,
            NavGlyph::Pause => Some("pause"),
            NavGlyph::Chat => Some("chat"),
            NavGlyph::Portal => Some("portal"),
            NavGlyph::Recall => Some("recall"),
            NavGlyph::Jump => Some("jump"),
            NavGlyph::Use => Some("use"),
        };
        if let Some(does) = does.filter(|_| settings.labels > 1) {
            text = format!("{text} {does}");
        }
        out.push((at, text));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pyreal_primitives::{CellId, Frame, Quat, Vec3};

    /// A place in Holtburg's block, `x` metres east.
    fn at(x: f32) -> Position {
        Position {
            cell: CellId(0xA9B4_0001),
            frame: Frame::new(Vec3::new(x, 10.0, 50.0), Quat::IDENTITY),
        }
    }

    fn walk(x: f32) -> NavPoint {
        NavPoint {
            at: Some(at(x)),
            glyph: NavGlyph::Point,
            heading: 0.0,
        }
    }

    fn east(xs: &[f32], next: Option<usize>, shape: Shape) -> NavRoute {
        NavRoute {
            points: xs.iter().map(|x| walk(*x)).collect(),
            shape,
            next,
            backward: false,
            recording: false,
        }
    }

    fn xs(out: &[NavMark]) -> Vec<f32> {
        out.iter().map(|m| m.at.frame.origin.x).collect()
    }

    fn laid(route: &NavRoute, here: f32, settings: Settings) -> Vec<NavMark> {
        let mut out = Vec::new();
        marks(route, Some(&at(here)), settings, &mut out);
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
        assert!(out
            .iter()
            .all(|m| (m.ring_weight - 2.0).abs() < 1e-6 && (m.trail_weight - 0.5).abs() < 1e-6));
        // The guide's two ends come last: from the character to the next point, with no rings.
        let guide = &out[out.len() - 2..];
        assert_eq!(xs(guide), [4.0, 10.0]);
        assert!(guide.iter().all(|m| m.radius == 0.0));
        assert!(!guide[0].joined && guide[1].joined);
        let mut said = Vec::new();
        labels(&route, Some(&at(4.0)), set, &mut said);
        let words: Vec<&str> = said.iter().map(|(_, t)| t.as_str()).collect();
        assert_eq!(words, ["1", "2", "3"], "the fourth is too far off");
        labels(
            &route,
            Some(&at(4.0)),
            Settings { labels: 0, ..set },
            &mut said,
        );
        assert!(said.is_empty());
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
    fn the_reach_leaves_out_far_points_but_never_the_next_few() {
        // Points every 50 m east; the character at the first, walking to the sixth, 250 m off.
        let xs_all: Vec<f32> = (0..12).map(|i| i as f32 * 50.0).collect();
        let route = east(&xs_all, Some(5), Shape::Once);
        let out = laid(
            &route,
            0.0,
            Settings {
                on: true,
                reach: 60.0,
                ..Settings::default()
            },
        );
        // The two passed within 60 m, and the next three however far.
        assert_eq!(xs(&out), [0.0, 50.0, 250.0, 300.0, 350.0]);
        assert!(out[2].next);
        // The next three are drawn only within two landblocks.
        let far = east(&[0.0, 500.0, 900.0], Some(1), Shape::Once);
        assert_eq!(xs(&laid(&far, 0.0, Settings::default())), [0.0]);
        // A wider reach draws more ahead.
        let wide = laid(
            &route,
            0.0,
            Settings {
                on: true,
                reach: 400.0,
                ..Settings::default()
            },
        );
        assert_eq!(
            xs(&wide),
            [100.0, 150.0, 200.0, 250.0, 300.0, 350.0, 400.0],
            "the three passed nearest the next, and the four ahead within 400 m"
        );
    }

    #[test]
    fn a_long_route_draws_at_most_the_frames_marks_the_points_ahead_first() {
        let xs_all: Vec<f32> = (0..100).map(|i| i as f32).collect();
        let route = east(&xs_all, Some(50), Shape::Once);
        let out = laid(
            &route,
            50.0,
            Settings {
                on: true,
                reach: 400.0,
                ..Settings::default()
            },
        );
        assert_eq!(out.len(), MOST);
        assert_eq!(
            MOST,
            pyreal_engine::renderer::NAV_MARKS,
            "as many as the world's frame holds"
        );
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
        assert_eq!(*xs(&out).last().unwrap(), 62.0);
    }

    #[test]
    fn what_a_point_does_gives_its_colour_and_picture_and_a_portal_ends_its_trail() {
        let place = |x: f32, glyph: NavGlyph| NavPoint {
            at: Some(at(x)),
            glyph,
            heading: 0.0,
        };
        let route = NavRoute {
            points: vec![
                place(0.0, NavGlyph::Point),
                place(10.0, NavGlyph::Point),
                // A wait at the point before it.
                NavPoint {
                    at: None,
                    glyph: NavGlyph::Pause,
                    heading: 0.0,
                },
                NavPoint {
                    at: Some(at(20.0)),
                    glyph: NavGlyph::Jump,
                    heading: 1.0,
                },
                place(30.0, NavGlyph::Use),
                place(40.0, NavGlyph::Portal),
                place(50.0, NavGlyph::Point),
                NavPoint {
                    at: None,
                    glyph: NavGlyph::Recall,
                    heading: 0.0,
                },
                place(60.0, NavGlyph::Point),
            ],
            shape: Shape::Once,
            next: Some(0),
            backward: false,
            recording: false,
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
        assert!((out[2].heading - 1.0).abs() < 1e-6);
        let joined: Vec<bool> = out.iter().map(|m| m.joined).collect();
        // No trail leaves the portal, nor the point the recall is cast at.
        assert_eq!(joined, [false, true, true, true, true, false, false]);
    }

    #[test]
    fn a_route_walked_back_runs_toward_its_first_point() {
        let route = NavRoute {
            backward: true,
            ..east(&[0.0, 10.0, 20.0, 30.0, 40.0], Some(2), Shape::BackAndForth)
        };
        let out = laid(&route, 25.0, Settings::default());
        assert_eq!(xs(&out), [40.0, 30.0, 20.0, 10.0, 0.0]);
        assert!(out[2].next);
        assert_eq!(out[0].colour, colour::PASSED);
        assert_eq!(out[4].colour, colour::AHEAD);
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
        let out = laid(
            &route,
            22.0,
            Settings {
                on: true,
                reach: 40.0,
                ..Settings::default()
            },
        );
        assert_eq!(xs(&out), [0.0, 10.0, 20.0, 30.0]);
        assert!(out.iter().all(|m| m.colour == colour::AHEAD && !m.next));
    }

    #[test]
    fn the_route_being_recorded_is_drawn_newest_first_in_its_own_colour() {
        let route = NavRoute::recorded([at(0.0), at(5.0), at(10.0), at(500.0)]);
        let out = laid(
            &route,
            12.0,
            Settings {
                on: true,
                reach: 600.0,
                ..Settings::default()
            },
        );
        assert_eq!(xs(&out), [500.0, 10.0, 5.0, 0.0]);
        assert!(out.iter().all(|m| m.colour == colour::RECORDED && !m.next));
        assert!(!out[1].joined, "490 m is no trail");
        assert!(out[2].joined && out[3].joined);
        let near = laid(
            &route,
            12.0,
            Settings {
                on: true,
                reach: 30.0,
                ..Settings::default()
            },
        );
        assert_eq!(xs(&near), [10.0, 5.0, 0.0]);
    }

    #[test]
    fn nothing_is_drawn_while_off_or_with_nowhere_to_stand() {
        let route = east(&[0.0, 10.0], Some(0), Shape::Once);
        let off = Settings {
            on: false,
            ..Settings::default()
        };
        assert!(laid(&route, 0.0, off).is_empty());
        let mut out = vec![];
        marks(&route, None, Settings::default(), &mut out);
        assert!(out.is_empty());
        assert!(laid(&NavRoute::default(), 0.0, Settings::default()).is_empty());
    }

    #[test]
    fn the_marks_colours_are_their_own_and_not_the_selections() {
        use crate::ui::game::Relation;
        let ours = [
            colour::NEXT,
            colour::AHEAD,
            colour::PASSED,
            colour::PORTAL,
            colour::RECALL,
            colour::JUMP,
            colour::USE,
            colour::PAUSE,
            colour::RECORDED,
        ];
        for r in [
            Relation::Hostile,
            Relation::Engaged,
            Relation::Npc,
            Relation::Player,
        ] {
            let theirs = crate::ring::tint(r);
            for c in ours {
                // Far apart in at least one channel.
                let far = [16, 8, 0]
                    .iter()
                    .any(|s| ((theirs >> s) & 0xFF).abs_diff((c >> s) & 0xFF) > 60);
                assert!(far, "{c:08X} against {theirs:08X}");
            }
        }
        let mut sorted = ours.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), ours.len(), "each its own");
    }

    #[test]
    fn the_settings_read_back_and_hold_the_reach_to_its_range() {
        let mut s = Settings::default();
        assert!(s.on && (s.reach - DEFAULT_REACH).abs() < 1e-6);
        assert!(s.set(ON_KEY, "false") && !s.on);
        assert!(s.set(REACH_KEY, "120"));
        assert!((s.reach - 120.0).abs() < 1e-6);
        assert!(s.set(REACH_KEY, "9000"));
        assert!((s.reach - REACH_RANGE.1).abs() < 1e-6);
        assert!(!s.set("waypoints", "both"));
        let mut back = Settings::default();
        for line in s.to_text().lines() {
            let (k, v) = line.split_once('=').unwrap();
            assert!(back.set(k, v));
        }
        assert_eq!(back, s);
        assert_eq!(setting(true), (ON_KEY.to_owned(), "true".to_owned()));
        assert_eq!(reach_setting(3.0).1, "10");
    }
}
