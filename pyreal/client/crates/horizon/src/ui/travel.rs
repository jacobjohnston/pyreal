//! Navigate: the way to a place by walking, the world's portals and the character's recalls,
//! worked out by the client's journey planner (the one plugins' journeys use) and handed to
//! RynthSuite's Navigation window as a new route to look at, edit, save and start. It is offered
//! only while the Navigation window is ([`crate::ui::panels::Windows::offers`]), and a world can
//! turn it off with the feature [`FEATURE`]. For the place the character is already on the way to it
//! reads [`NAVIGATION`] and shows that journey.

use crate::ui::panels::map::{Place, PlaceKind};
use crate::ui::panels::navigation::{MapSpot, NavPlanned, PlannedStep};
use crate::ui::waypoint::Waypoint;
use pyreal_client_runtime::travel::TravelLeg;
use pyreal_primitives::Position;

/// The world policy's key for Navigate.
pub const FEATURE: &str = "travel";
/// What the Map's menu, the Navigation card and the key binding call it.
pub const NAVIGATE: &str = "Navigate";
/// What they call it for the place the character is already on the way to.
pub const NAVIGATION: &str = "Navigation";
/// The tooltips of the two.
pub const NAVIGATE_SAYS: &str =
    "Plan a route to this location in Navigation. Select Start to begin travel.";
pub const NAVIGATION_SAYS: &str =
    "Travel to this location is in progress. Open Navigation to view the route and your progress.";
/// The most places the search lists.
pub const MOST_FOUND: usize = 6;
/// The tooltip of a Navigate a world turns off.
pub const REFUSED: &str = "Feature disabled by the server.";
/// Seconds a plan asked for may take before Navigate gives up on it.
pub const PLAN_WAIT: f64 = 30.0;
/// How long a route waits after `/lifestone` or `/marketplace`, milliseconds: the recall's
/// animation and the teleport.
pub const COMMAND_RECALL_MS: u32 = 20_000;
/// How near, in metres, the plan's last step must end to the place for it to stand as the last
/// step.
const DESTINATION_REACH: f64 = 5.0;
/// How far apart, in metres, two lists may put a place of one name: coordinates written to a tenth.
const SAME_NAME_REACH: f64 = 24.0;

/// A place to go to.
#[derive(Debug, Clone, PartialEq)]
pub struct Destination {
    pub name: String,
    pub ns: f64,
    pub ew: f64,
}

impl From<&Waypoint> for Destination {
    fn from(w: &Waypoint) -> Self {
        Self {
            name: w.label(),
            ns: w.ns,
            ew: w.ew,
        }
    }
}

impl Destination {
    /// Whether `other` is this place, from whichever list each came: the same spot, or a place of
    /// the same name as near as written coordinates tell.
    #[must_use]
    pub fn is_same_place(&self, other: &Self) -> bool {
        let apart = pyreal_primitives::num::math::hypot(self.ns - other.ns, self.ew - other.ew)
            * crate::ui::waypoint::METRES_PER_UNIT;
        // A spot with no name goes by its coordinates, which its neighbours share.
        let named = self.name != pyreal_client_model::cmd::waypoint::place_text(self.ns, self.ew);
        apart <= DESTINATION_REACH
            || (named && apart <= SAME_NAME_REACH && self.name.eq_ignore_ascii_case(&other.name))
    }
}

/// Navigate as a place's button or menu row shows it ([`crate::ui::panels::Windows::navigate_button`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NavigateButton {
    /// [`NAVIGATE`], or [`NAVIGATION`] while the character is on the way there.
    pub label: &'static str,
    pub enabled: bool,
    /// Its tooltip: what it does, or why it is greyed.
    pub says: &'static str,
}

/// Navigate waiting for the planner: where to, how many plans had been answered when it asked,
/// and when, and whether the route is walked once planned.
#[derive(Debug, Clone, PartialEq)]
pub struct Pending {
    pub to: Destination,
    pub answers: u32,
    pub asked_at: f64,
    pub start: bool,
}

/// How many times a trip is planned again before it stops (RynthNav's `MaxTripReplans`).
pub const MAX_REPLANS: u32 = 4;

/// Navigate's state across frames.
#[derive(Debug, Default)]
pub struct Navigate {
    /// The plan asked for and not yet made into a route.
    pub pending: Option<Pending>,
    /// What `@travel` named, to look up when the interface next draws.
    pub typed: Option<String>,
    /// To Waypoint was picked in the Navigation window's route list: planned afresh, on the way
    /// there or not.
    pub replan: bool,
    /// Where the route to the waypoint last made leads.
    pub journey: Option<Destination>,
    /// The last plan was walked once made, without a press of Start (Go To My Corpse).
    pub walks: bool,
    /// The trips stopped to be planned again, as last seen in the automation's view, and how many
    /// times this one was.
    pub seen_again: u32,
    pub replans: u32,
    /// Navigate's controls this frame by name, and the lines they showed, for tests.
    pub controls: Vec<(String, crate::draw::Rect)>,
    pub texts: Vec<String>,
}

/// How early a kind of place comes in the search: towns first.
const fn rank(kind: PlaceKind) -> u8 {
    match kind {
        PlaceKind::Town => 0,
        PlaceKind::Dungeon => 1,
        PlaceKind::Landmark => 2,
        PlaceKind::Lifestone | PlaceKind::Bindstone => 3,
        PlaceKind::Portal => 4,
        _ => 5,
    }
}

/// The places `typed` finds: the coordinates it is, if it is some, then the places whose names
/// have it, towns first, at most [`MOST_FOUND`].
#[must_use]
pub fn find(places: &[Place], typed: &str) -> Vec<Destination> {
    let typed = typed.trim();
    if typed.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    if let Some(((ns, ew), rest)) = pyreal_client_model::cmd::waypoint::read_place(typed) {
        if rest.trim().is_empty() {
            out.push(Destination {
                name: pyreal_client_model::cmd::waypoint::place_text(ns, ew),
                ns,
                ew,
            });
            return out;
        }
    }
    let low = typed.to_lowercase();
    let mut hits: Vec<&Place> = places
        .iter()
        .filter(|p| p.name.to_lowercase().contains(&low))
        .collect();
    hits.sort_by(|a, b| {
        rank(a.kind)
            .cmp(&rank(b.kind))
            .then_with(|| a.name.len().cmp(&b.name.len()))
            .then_with(|| a.name.cmp(&b.name))
    });
    hits.dedup_by(|a, b| a.name == b.name && a.kind == b.kind);
    out.extend(hits.into_iter().take(MOST_FOUND).map(|p| Destination {
        name: p.name.clone(),
        ns: p.ns,
        ew: p.ew,
    }));
    out
}

/// The interface's plans, as the travel last told them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TravelState {
    /// The last plan answered: its legs, or why there was no way.
    pub plan: Option<Result<Vec<TravelLeg>, String>>,
    /// Where that plan ends: a place to stand at the place asked for, beside a portal it lies on.
    pub to: Option<Position>,
    /// How many of the interface's plans have been answered.
    pub answers: u32,
}

impl TravelState {
    /// Keep up with what the travel told this frame: only the answers to the plans the
    /// interface asked for ([`NATIVE_TRIP`]).
    pub fn follow(&mut self, status: &pyreal_client_runtime::travel::TravelStatus) {
        use pyreal_client_runtime::travel::TravelEvent as E;
        for e in &status.events {
            let E::Answer { id, plan } = e else { continue };
            if id & NATIVE_TRIP == 0 {
                continue;
            }
            self.answers += 1;
            self.to = plan.as_ref().ok().and_then(|p| p.to);
            self.plan = Some(match plan {
                Ok(plan) => Ok(plan.legs.clone()),
                Err(why) => Err(no_way(why)),
            });
        }
    }
}

/// The bit the travel marks the interface's journeys with.
pub const NATIVE_TRIP: u64 = pyreal_client_runtime::travel::NATIVE_TRIP;

/// Why a plan found no way, in a sentence.
fn no_way(reason: &str) -> String {
    let words: Vec<&str> = reason.splitn(4, ':').collect();
    match words[0] {
        "no_path" if words.get(1) == Some(&"out") => {
            "No known route leads out of your current area.".to_owned()
        }
        "no_path" if words.get(1) == Some(&"in") => {
            "No known route leads into that area.".to_owned()
        }
        "no_path" if words.len() == 4 => {
            let asks = match words[2].split_once(' ') {
                Some(("not", _)) => "who previously did not send your character on".to_owned(),
                Some(("min", level)) => format!("which requires level {level} or higher"),
                Some(("max", level)) => format!("which accepts characters up to level {level}"),
                Some(("status", "pk")) => "which excludes Player Killers".to_owned(),
                Some(("status", "pklite")) => {
                    "which excludes Player Killer Lite characters".to_owned()
                }
                Some(("status", _)) => "which only Player Killers can use".to_owned(),
                Some(("turned", _)) => "which previously denied your character entry".to_owned(),
                _ => match words[2] {
                    "temporary" => "which opens only at certain times",
                    _ => "which is closed",
                }
                .to_owned(),
            };
            format!("The route goes through {}, {asks}.", words[3])
        }
        "no_path" => "No known route to this destination.".to_owned(),
        "no_route" => "No walking route to this destination.".to_owned(),
        "only_by_drop" => "The only route involves fall damage.".to_owned(),
        "no_position" | "no_world" => "The current location could not be determined.".to_owned(),
        _ => format!("Route planning failed ({}).", reason.replace('_', " ")),
    }
}

/// Whether the world lets Navigate plan a way; and whether the plan may cast recall spells.
#[must_use]
pub fn navigate_allowed(state: &crate::ui::game::GameState) -> (bool, bool) {
    (
        state.allows_feature(FEATURE),
        state
            .world_policy
            .allows(pyreal_plugin_api::AutoDomain::Buff, true),
    )
}

/// The planner's request for the way to `to`, which stands `at` when that is known and else on the
/// land there: portals and recalls, and recall spells when `spells`.
#[must_use]
pub fn plan_request(
    to: &Destination,
    at: Option<Position>,
    spells: bool,
) -> Option<pyreal_client_contract::UiRequest> {
    Some(pyreal_client_contract::UiRequest::TravelPlan {
        target: at.or_else(|| crate::ui::panels::map::position_at(to.ns, to.ew))?,
        portals: true,
        recalls: true,
        spells,
    })
}

/// Where `p` is as a route keeps it, with `ground` giving the height of the land outdoors.
#[must_use]
pub fn spot_of(p: &Position, ground: &dyn Fn(&Position) -> Option<f32>) -> MapSpot {
    let (cell, local) = (p.cell.0, p.frame.origin);
    let outdoors = cell & 0xFFFF < 0x0100;
    let up = outdoors.then(|| ground(p)).flatten().unwrap_or(local.z);
    let block = |b: u32, m: f32| f64::from(b) * 192.0 + f64::from(m);
    MapSpot::of(
        block(cell >> 24, local.x),
        block((cell >> 16) & 0xFF, local.y),
        f64::from(up),
    )
}

/// How near a walk's end to the portal after it is onto it, and how far short the walk stops,
/// metres: a portal walked into takes the character before the route's portal step uses it.
const ONTO_PORTAL: f64 = 3.0;
const SHORT_OF_PORTAL: f64 = 6.0;

/// The walk ending last in `steps`, from `from`, stopped short of the portal at `portal` when it
/// ends on it: at `stand` and its cell when the plan found one, else on the line to it. Left out
/// when it is no longer than that.
fn stop_short(
    steps: &mut Vec<PlannedStep>,
    from: MapSpot,
    portal: MapSpot,
    stand: Option<(MapSpot, Option<u32>)>,
) {
    let Some((NavPlanned::Point, end, _)) = steps.last() else {
        return;
    };
    let across = |a: MapSpot, b: MapSpot| {
        let ((ae, an, _), (be, bn, _)) = (a.metres(), b.metres());
        (be - ae, bn - an)
    };
    let (de, dn) = across(portal, *end);
    if pyreal_primitives::num::math::hypot(de, dn) > ONTO_PORTAL {
        return;
    }
    let (we, wn) = across(from, portal);
    let walk = pyreal_primitives::num::math::hypot(we, wn);
    if walk <= SHORT_OF_PORTAL + 1.0 {
        steps.pop();
        return;
    }
    let (_, _, up) = end.metres();
    if let Some((at, cell)) = stand {
        if let Some(last) = steps.last_mut() {
            (last.1, last.2) = (at, cell);
        }
        return;
    }
    let (pe, pn, _) = portal.metres();
    let back = SHORT_OF_PORTAL / walk;
    let short = MapSpot::of(pe - we * back, pn - wn * back, up);
    if let Some(last) = steps.last_mut() {
        last.1 = short;
    }
}

/// The dungeon cell `p` is in; `None` outdoors and in a building's inside on the land.
#[must_use]
pub fn dungeon_cell(p: &Position) -> Option<u32> {
    (p.cell.0 & 0xFFFF >= 0x0100).then_some(p.cell.0)
}

/// A plan made into a route's steps.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlannedRoute {
    pub steps: Vec<PlannedStep>,
    /// What the route does differently from the plan, in sentences.
    pub notes: Vec<String>,
}

/// The plan's `legs` to `to` as a route's steps, from `here` where the character stands: each walk
/// a waypoint where it ends, each portal used where it stands and each person who sends the
/// character on talked to there, each recall cast, or its
/// item used, where the character is then, and the place itself last. A door is left to the walk, which opens doors on
/// its way; the Academy's token is handed back by the player.
#[must_use]
pub fn route_of(
    legs: &[TravelLeg],
    here: Option<MapSpot>,
    to: MapSpot,
    ground: &dyn Fn(&Position) -> Option<f32>,
) -> PlannedRoute {
    let spot = |p: &Position| spot_of(p, ground);
    let mut out = PlannedRoute::default();
    let mut at = here.unwrap_or(to);
    // The interior cell `at` is in, when the plan says.
    let mut cell = None;
    // Where the last walk set out from.
    let mut walked_from = at;
    for leg in legs {
        match leg {
            TravelLeg::Walk { to, .. } | TravelLeg::Drop { to, .. } => {
                walked_from = at;
                (at, cell) = (spot(to), dungeon_cell(to));
                out.steps.push((NavPlanned::Point, at, cell));
            }
            TravelLeg::Door { .. } => {}
            TravelLeg::Portal {
                name,
                from,
                to,
                stand,
                sender,
                ..
            } => {
                (at, cell) = (spot(from), dungeon_cell(from));
                let stand = stand.as_ref().map(|s| (spot(s), dungeon_cell(s)));
                stop_short(&mut out.steps, walked_from, at, stand);
                let exit = to.as_ref().map_or(at, spot);
                out.steps.push((
                    NavPlanned::Portal {
                        name: name.clone(),
                        exit,
                        sender: *sender,
                    },
                    at,
                    cell,
                ));
                if let Some(to) = to {
                    cell = dungeon_cell(to);
                }
                at = exit;
            }
            TravelLeg::Recall {
                name,
                recall,
                item,
                to,
            } => {
                let lands = spot(to);
                match (recall, item, recall.command()) {
                    (_, Some(_), _) => {
                        let step = NavPlanned::Item {
                            name: name.clone(),
                            recall: *recall,
                            lands,
                        };
                        out.steps.push((step, at, cell));
                    }
                    (pyreal_navigation::Recall::Spell(spell), None, _) => {
                        let step = NavPlanned::Recall {
                            spell: *spell,
                            lands,
                        };
                        out.steps.push((step, at, cell));
                    }
                    (_, None, Some(line)) => {
                        out.steps
                            .push((NavPlanned::Chat(line.to_owned()), at, cell));
                        out.steps
                            .push((NavPlanned::Pause(COMMAND_RECALL_MS), lands, cell));
                    }
                    // A hub with no command is only ever offered by its gem.
                    (_, None, None) => {}
                }
                (at, cell) = (spot(to), dungeon_cell(to));
            }
            TravelLeg::HandBack { name, at: by, .. } => {
                out.steps
                    .push((NavPlanned::Point, spot(by), dungeon_cell(by)));
                out.notes.push(format!(
                    "The route ends at {name}. Return the token manually, then select Navigate again."
                ));
                // What comes after the Academy is planned again from outside it.
                return out;
            }
        }
    }
    let near = out
        .steps
        .iter()
        .rev()
        .find_map(|(s, at, _)| matches!(s, NavPlanned::Point).then_some(*at));
    let ends_there = near.is_some_and(|at| {
        let (e, n, _) = at.metres();
        let (te, tn, _) = to.metres();
        pyreal_primitives::num::math::hypot(e - te, n - tn) <= DESTINATION_REACH
    }) && matches!(out.steps.last(), Some((NavPlanned::Point, _, _)));
    if !ends_there {
        out.steps.push((NavPlanned::Point, to, None));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use pyreal_client_runtime::travel::{TravelEvent, TravelPlan, TravelStatus};
    use pyreal_navigation::EdgeSource;

    fn place(kind: PlaceKind, name: &str) -> Place {
        Place {
            kind,
            name: name.into(),
            ns: 1.0,
            ew: 2.0,
            detail: None,
            on_era_map: false,
            at: None,
            to: None,
        }
    }

    fn at(ns: f64, ew: f64) -> Position {
        crate::ui::panels::map::position_at(ns, ew).expect("on the map")
    }

    /// No land under the test's places: heights are as the plan gives them.
    fn flat(_: &Position) -> Option<f32> {
        None
    }

    #[test]
    fn only_the_interface_s_plans_are_kept_and_a_plan_with_no_way_says_why() {
        let plan = TravelPlan {
            legs: vec![TravelLeg::Walk {
                to: at(31.8, 27.4),
                path: Vec::new(),
            }],
            seconds: 30.0,
            to: None,
        };
        let mut t = TravelState::default();
        t.follow(&TravelStatus {
            events: vec![TravelEvent::Answer {
                id: 3,
                plan: Ok(plan.clone()),
            }],
            trip: None,
        });
        assert_eq!((t.answers, t.plan.is_none()), (0, true), "a plugin's plan");
        t.follow(&TravelStatus {
            events: vec![TravelEvent::Answer {
                id: NATIVE_TRIP | 1,
                plan: Ok(plan),
            }],
            trip: None,
        });
        assert_eq!(t.answers, 1);
        assert!(matches!(&t.plan, Some(Ok(legs)) if legs.len() == 1));
        t.follow(&TravelStatus {
            events: vec![TravelEvent::Answer {
                id: NATIVE_TRIP | 2,
                plan: Err("no_path".into()),
            }],
            trip: None,
        });
        assert_eq!(t.answers, 2);
        assert_eq!(
            t.plan,
            Some(Err("No known route to this destination.".to_owned()))
        );
    }

    #[test]
    fn a_plan_with_no_way_says_what_is_in_it() {
        for (why, says) in [
            (
                "no_path:out",
                "No known route leads out of your current area.",
            ),
            ("no_path:in", "No known route leads into that area."),
            (
                "no_path:refused:min 130:Vissidal: North",
                "The route goes through Vissidal: North, which requires level 130 or higher.",
            ),
            (
                "no_path:refused:max 40:Training Hall",
                "The route goes through Training Hall, which accepts characters up to level 40.",
            ),
            (
                "no_path:refused:status npk:Arena",
                "The route goes through Arena, which only Player Killers can use.",
            ),
            (
                "no_path:refused:closed:Old Gate",
                "The route goes through Old Gate, which is closed.",
            ),
            (
                "no_path:refused:not sent on:Aun Firanauri the Gate Keeper",
                "The route goes through Aun Firanauri the Gate Keeper, who previously did not send your character on.",
            ),
            ("no_path", "No known route to this destination."),
        ] {
            assert_eq!(no_way(why), says);
        }
    }

    #[test]
    fn a_walk_onto_a_portal_ends_where_the_plan_found_to_stand() {
        let here = spot_of(&at(29.0, 26.0), &flat);
        let target = spot_of(&at(10.0, 10.0), &flat);
        let portal = at(29.94, 26.36);
        // Past the portal, not on the way to it.
        let stand = at(29.965, 26.36);
        let legs = vec![
            TravelLeg::Walk {
                to: portal,
                path: Vec::new(),
            },
            TravelLeg::Portal {
                name: "Portal to Town Network".into(),
                wcid: None,
                from: portal,
                to: Some(at(10.0, 10.0)),
                source: EdgeSource::Published,
                stand: Some(stand),
                sender: false,
            },
        ];
        let r = route_of(&legs, Some(here), target, &flat);
        assert_eq!(
            r.steps[0],
            (NavPlanned::Point, spot_of(&stand, &flat), None)
        );
        assert_eq!(
            r.steps[1].1,
            spot_of(&portal, &flat),
            "used where it stands"
        );
    }

    #[test]
    fn a_person_who_sends_the_character_on_is_a_step_talked_to_where_they_stand() {
        let (from, top, target) = (at(29.94, 26.36), at(29.8, 26.5), at(29.7, 26.8));
        let legs = vec![
            TravelLeg::Walk {
                to: from,
                path: Vec::new(),
            },
            TravelLeg::Portal {
                name: "Aun Firanauri the Gate Keeper".into(),
                wcid: Some(11_406),
                from,
                to: Some(top),
                source: EdgeSource::Hint,
                stand: None,
                sender: true,
            },
            TravelLeg::Walk {
                to: target,
                path: Vec::new(),
            },
        ];
        let to = spot_of(&target, &flat);
        let r = route_of(&legs, Some(spot_of(&at(29.0, 26.0), &flat)), to, &flat);
        let talk = NavPlanned::Portal {
            name: "Aun Firanauri the Gate Keeper".into(),
            exit: spot_of(&top, &flat),
            sender: true,
        };
        assert_eq!(r.steps[1], (talk, spot_of(&from, &flat), None));
        assert_eq!(r.steps[2], (NavPlanned::Point, to, None));
    }

    #[test]
    fn a_plan_becomes_waypoints_a_portal_by_name_and_recalls_with_the_place_last() {
        let here = spot_of(&at(42.0, 33.0), &flat);
        let target = spot_of(&at(-21.0, 2.0), &flat);
        let legs = vec![
            TravelLeg::Recall {
                name: "Portal Recall".into(),
                recall: pyreal_navigation::Recall::Spell(2645),
                item: None,
                to: at(40.0, 30.0),
            },
            TravelLeg::Walk {
                to: at(40.1, 30.1),
                path: Vec::new(),
            },
            TravelLeg::Door {
                object: pyreal_primitives::ObjectId(9),
                at: at(40.1, 30.1),
            },
            TravelLeg::Portal {
                name: "Portal to Yaraq".into(),
                wcid: None,
                from: at(40.1, 30.2),
                to: Some(at(-21.5, 1.8)),
                source: EdgeSource::Learned,
                stand: None,
                sender: false,
            },
            TravelLeg::Recall {
                name: "Lifestone".into(),
                recall: pyreal_navigation::Recall::Lifestone,
                item: None,
                to: at(-21.6, 1.9),
            },
            TravelLeg::Walk {
                to: at(-21.0, 2.0),
                path: Vec::new(),
            },
        ];
        let r = route_of(&legs, Some(here), target, &flat);
        let kinds: Vec<&NavPlanned> = r.steps.iter().map(|(s, _, _)| s).collect();
        assert_eq!(
            kinds,
            [
                &NavPlanned::Recall {
                    spell: 2645,
                    lands: spot_of(&at(40.0, 30.0), &flat),
                },
                &NavPlanned::Point,
                &NavPlanned::Portal {
                    name: "Portal to Yaraq".into(),
                    exit: spot_of(&at(-21.5, 1.8), &flat),
                    sender: false,
                },
                &NavPlanned::Chat("/lifestone".into()),
                &NavPlanned::Pause(COMMAND_RECALL_MS),
                &NavPlanned::Point,
            ]
        );
        // The first recall is cast where the character stands; the portal used where it stands;
        // the command recall after the portal where it lets out; the place itself last.
        assert_eq!(r.steps[0].1, here);
        assert_eq!(r.steps[2].1, spot_of(&at(40.1, 30.2), &flat));
        assert_eq!(r.steps[3].1, spot_of(&at(-21.5, 1.8), &flat));
        assert_eq!(r.steps[5].1, target);
        assert!(r.notes.is_empty());
    }

    /// The Town Network on the way from Kryst to East Morntide: its walk and portal keep their
    /// cells, as their map coordinates fall in the landblock beside the dungeon's.
    #[test]
    fn a_step_in_a_dungeon_keeps_its_cell_and_a_step_on_the_land_has_none() {
        let inside = |cell: u32, x: f32, y: f32| {
            Position::new(
                pyreal_primitives::CellId(cell),
                pyreal_primitives::Frame::new(
                    pyreal_primitives::Vec3::new(x, y, 0.0),
                    pyreal_primitives::Quat::IDENTITY,
                ),
            )
        };
        let portal = |name: &str, from: Position, to: Position| TravelLeg::Portal {
            name: name.into(),
            wcid: None,
            from,
            to: Some(to),
            source: EdgeSource::Hint,
            stand: None,
            sender: false,
        };
        let walk = |to: Position| TravelLeg::Walk {
            to,
            path: Vec::new(),
        };
        let (kryst, plateau) = (at(-21.0, 74.0), inside(0x0007_012D, 60.0, -3.482));
        let legs = vec![
            walk(kryst),
            portal(
                "Portal to Town Network",
                kryst,
                inside(0x0007_0156, 80.0, -70.0),
            ),
            walk(plateau),
            portal("Plateau Portal", plateau, at(45.3, -42.6)),
        ];
        let target = spot_of(&at(41.9, -11.1), &flat);
        let r = route_of(&legs, None, target, &flat);
        let cells: Vec<Option<u32>> = r.steps.iter().map(|(_, _, c)| *c).collect();
        assert_eq!(
            cells,
            [None, None, Some(0x0007_012D), Some(0x0007_012D), None],
            "{r:?}"
        );
    }

    #[test]
    fn a_walk_onto_a_portal_stops_short_of_it_and_a_walk_no_longer_than_that_is_left_out() {
        let here = spot_of(&at(29.0, 26.0), &flat);
        let target = spot_of(&at(10.0, 10.0), &flat);
        let portal = |name: &str, from: Position, to: Position| TravelLeg::Portal {
            name: name.into(),
            wcid: None,
            from,
            to: Some(to),
            source: EdgeSource::Learned,
            stand: None,
            sender: false,
        };
        let walk = |to: Position| TravelLeg::Walk {
            to,
            path: Vec::new(),
        };
        let exit = at(0.0, 0.0);
        let legs = vec![
            walk(at(29.94, 26.36)),
            portal("Glenden Wood Dungeon", at(29.94, 26.36), exit),
            walk(exit),
            portal("Portal to Yaraq", exit, at(10.0, 10.0)),
        ];
        let r = route_of(&legs, Some(here), target, &flat);
        let kinds: Vec<&NavPlanned> = r.steps.iter().map(|(s, _, _)| s).collect();
        assert!(matches!(
            kinds[..],
            [
                NavPlanned::Point,
                NavPlanned::Portal { .. },
                NavPlanned::Portal { .. },
                NavPlanned::Point
            ]
        ));
        let metres = |s: MapSpot| {
            let (e, n, _) = s.metres();
            (e, n)
        };
        let (pe, pn) = metres(r.steps[1].1);
        let (we, wn) = metres(r.steps[0].1);
        let (he, hn) = metres(here);
        let short = pyreal_primitives::num::math::hypot(pe - we, pn - wn);
        assert!((short - SHORT_OF_PORTAL).abs() < 0.05, "{short} m short");
        // On the way from where the character stood.
        let gone = pyreal_primitives::num::math::hypot(we - he, wn - hn);
        let whole = pyreal_primitives::num::math::hypot(pe - he, pn - hn);
        assert!((gone + short - whole).abs() < 0.05);
    }

    #[test]
    fn the_place_is_added_when_the_plan_stops_short_and_an_item_recall_uses_the_item() {
        let target = spot_of(&at(10.0, 10.0), &flat);
        let legs = vec![TravelLeg::Recall {
            name: "Lifestone Recall".into(),
            recall: pyreal_navigation::Recall::Spell(1635),
            item: Some(pyreal_primitives::ObjectId(77)),
            to: at(12.0, 12.0),
        }];
        let r = route_of(&legs, None, target, &flat);
        assert_eq!(r.steps.len(), 2);
        assert_eq!(r.steps[1], (NavPlanned::Point, target, None));
        assert_eq!(
            r.steps[0].0,
            NavPlanned::Item {
                name: "Lifestone Recall".into(),
                recall: pyreal_navigation::Recall::Spell(1635),
                lands: spot_of(&at(12.0, 12.0), &flat),
            }
        );
        assert!(r.notes.is_empty());
        // The Academy's token ends the route at the person to hand it to.
        let legs = vec![
            TravelLeg::HandBack {
                name: "Academy Guide".into(),
                token: "Token".into(),
                at: at(1.0, 1.0),
                to: at(5.0, 5.0),
            },
            TravelLeg::Walk {
                to: at(10.0, 10.0),
                path: Vec::new(),
            },
        ];
        let r = route_of(&legs, None, target, &flat);
        assert_eq!(
            r.steps,
            [(NavPlanned::Point, spot_of(&at(1.0, 1.0), &flat), None)]
        );
        assert!(r.notes[0].starts_with("The route ends at Academy Guide."));
    }

    #[test]
    fn a_hub_is_gone_to_by_its_gem_or_its_command() {
        use pyreal_navigation::{hubs::Hub, Recall};
        let target = spot_of(&at(10.0, 10.0), &flat);
        let town = Recall::Hub(Hub::TownNetwork);
        let leg = |item| TravelLeg::Recall {
            name: "Stamped Town Network Gem".into(),
            recall: town,
            item,
            to: at(12.0, 12.0),
        };
        let lands = spot_of(&at(12.0, 12.0), &flat);
        let gem = route_of(
            &[leg(Some(pyreal_primitives::ObjectId(9)))],
            None,
            target,
            &flat,
        );
        assert_eq!(
            gem.steps[0].0,
            NavPlanned::Item {
                name: "Stamped Town Network Gem".into(),
                recall: town,
                lands,
            }
        );
        let typed = route_of(&[leg(None)], None, target, &flat);
        assert_eq!(typed.steps[0].0, NavPlanned::Chat("/tn".into()));
        assert_eq!(
            (&typed.steps[1].0, typed.steps[1].1),
            (&NavPlanned::Pause(COMMAND_RECALL_MS), lands)
        );
    }

    #[test]
    fn outdoor_steps_stand_on_the_land() {
        let s = spot_of(&at(42.0, 33.0), &|_| Some(55.5));
        assert_eq!(s.up, 5550);
    }

    #[test]
    fn a_spot_on_the_map_is_a_position_that_reads_back_as_itself() {
        let p = crate::ui::panels::map::position_at(42.27, 33.31).expect("on the map");
        let (ns, ew) = crate::ui::panels::map::spot(&p);
        assert!((ns - 42.27).abs() < 1e-6 && (ew - 33.31).abs() < 1e-6);
        assert_eq!(p.cell.0 >> 16, 0xA9B4);
        assert!(crate::ui::panels::map::position_at(200.0, 0.0).is_none());
    }

    #[test]
    fn a_place_is_the_same_from_any_list_and_its_neighbours_are_not() {
        let to = |name: &str, ns: f64, ew: f64| Destination {
            name: name.into(),
            ns,
            ew,
        };
        let well = to("The Well", 42.13, 33.57);
        assert!(well.is_same_place(&to("the well", 42.1, 33.6)), "a tenth");
        assert!(well.is_same_place(&to("42.1N 33.6E", 42.14, 33.57)), "2 m");
        assert!(!well.is_same_place(&to("The Smith", 42.1, 33.6)));
        assert!(!well.is_same_place(&to("The Well", 42.3, 33.57)));
        // Two spots with no name share their written coordinates.
        assert!(!to("42.1N 33.6E", 42.13, 33.57).is_same_place(&to("42.1N 33.6E", 42.1, 33.6)));
    }

    #[test]
    fn coordinates_are_a_place_and_names_find_towns_first() {
        let places = [
            place(PlaceKind::Portal, "Holtburg Portal"),
            place(PlaceKind::Town, "Holtburg"),
            place(PlaceKind::Dungeon, "Holtburg Dungeon"),
        ];
        let found = find(&places, "holt");
        assert_eq!(
            found.iter().map(|d| d.name.as_str()).collect::<Vec<_>>(),
            ["Holtburg", "Holtburg Dungeon", "Holtburg Portal"]
        );
        let spot = find(&places, "42.1N 33.6E");
        assert_eq!(spot.len(), 1);
        assert!((spot[0].ns - 42.1).abs() < 1e-9 && (spot[0].ew - 33.6).abs() < 1e-9);
        assert!(find(&places, "  ").is_empty());
    }
}
