//! The navigation marks fed each frame: the route Hunting a route follows, or the rooms a dungeon
//! patrol walks to next, with the breadcrumb trail and combat's lines of sight, read from the
//! automation engine and laid out by [`pyreal_horizon::nav_marks`]. The marks go to the world to paint on the ground, the labels
//! and the Navigation card's route lines to the interface.

use std::sync::Arc;

use pyreal_automation::{Route, RouteKind, Waypoint};
use pyreal_client_contract::overlay::NavMark;
use pyreal_client_runtime::app::PlaceMark;
use pyreal_horizon::nav_marks::ways::{Walker, Ways};
use pyreal_horizon::nav_marks::{self, Frame, Kind, NavPoint, NavRoute, Shape, Sight};
use pyreal_plugin_api::BotFeature;
use pyreal_plugin_host::automation::inventory::position_of;
use pyreal_plugin_host::overlay::Walk;
use pyreal_plugin_host::places;

use super::plugins::host_mut;
use super::{ClientShell, Cx};
use crate::platform::host::Host;

/// How far over a route's point its text stands, metres.
const LABEL_RISE: f32 = 1.0;

/// The route last read, kept while it stays the same so a frame builds nothing new.
#[derive(Debug, Default)]
pub(crate) struct NavMarksSurface {
    /// What the route was read from: the engine's route, by its address.
    key: Option<Key>,
    route: Option<NavRoute>,
    /// The marks of the frame, kept to reuse their room.
    marks: Vec<NavMark>,
    /// The text over the points of the frame, with where each stands.
    labels: Vec<(pyreal_primitives::Position, String)>,
}

/// Held, the route cannot be dropped and another made at its address while it is the key.
#[derive(Debug, Clone)]
enum Key {
    Route(Arc<Route>),
}

impl PartialEq for Key {
    fn eq(&self, other: &Self) -> bool {
        let (Self::Route(a), Self::Route(b)) = (self, other);
        Arc::ptr_eq(a, b)
    }
}

#[allow(clippy::cast_possible_truncation)]
fn narrow(v: f64) -> f32 {
    v as f32
}

/// One of a route's points as the overlay reads it, recall spells named from `recalls`
/// (RynthAi's `NavPoint`). The steps done in place have no place on the ground, as RynthAi's
/// markers leave their coordinates out (`HasGroundCoords`).
pub(crate) fn nav_point(w: &Waypoint, recalls: &[(u32, String)]) -> NavPoint {
    let place = w.place().map(position_of);
    let (kind, ground) = match w {
        Waypoint::Walk(_) | Waypoint::Doorway(_) => (Kind::Point, true),
        Waypoint::Other { what, .. } => (Kind::Named(what.clone()), true),
        Waypoint::Jump {
            heading,
            hold,
            walk,
            ..
        } => (
            Kind::Jump {
                heading: *heading,
                hold: *hold,
                walk: *walk,
            },
            true,
        ),
        Waypoint::Recall { spell, .. } => (
            Kind::Recall(
                recalls
                    .iter()
                    .find(|(id, _)| id == spell)
                    .map_or_else(|| format!("spell {spell}"), |(_, n)| n.clone()),
            ),
            false,
        ),
        Waypoint::UseItem { name, .. } => (Kind::Item(name.clone()), false),
        Waypoint::Pause(d) => (Kind::Pause(d.as_secs_f32()), false),
        Waypoint::Chat(line) => (Kind::Chat(line.clone()), false),
        Waypoint::Vendor { name, .. } => (Kind::Vendor(name.clone()), false),
        Waypoint::Portal { name, .. } => (Kind::Portal(name.clone()), false),
        Waypoint::Npc { name, .. } => (Kind::Npc(name.clone()), false),
        Waypoint::Follow { name, .. } => (Kind::Named(format!("Follow {name}")), false),
    };
    NavPoint {
        at: place.filter(|_| ground),
        kind,
        doorway: matches!(w, Waypoint::Doorway(_)),
        coords: place
            .as_ref()
            .and_then(places::coords)
            .map(|(ns, ew)| (narrow(ns), narrow(ew))),
    }
}

/// The route as the overlay reads it.
pub(crate) fn nav_route(route: &Route, recalls: &[(u32, String)]) -> NavRoute {
    NavRoute {
        name: route.name.clone(),
        points: route.points.iter().map(|w| nav_point(w, recalls)).collect(),
        shape: match route.kind {
            RouteKind::Circular => Shape::Circular,
            RouteKind::Linear => Shape::Linear,
            RouteKind::Once | RouteKind::Follow => Shape::Once,
        },
        active: None,
        to_waypoint: false,
        ways: Ways::default(),
    }
}

/// The rooms a dungeon patrol walks to next as the overlay reads them: walked once, the first
/// active.
pub(crate) fn patrol_route(rooms: &[pyreal_automation::Place]) -> NavRoute {
    NavRoute {
        name: "Patrol".into(),
        points: rooms
            .iter()
            .map(|p| NavPoint::walk(position_of(p)))
            .collect(),
        shape: Shape::Once,
        active: (!rooms.is_empty()).then_some(0),
        to_waypoint: false,
        ways: Ways::default(),
    }
}

/// What the engine's own walk does, as the legs' ways read it.
fn walker(walk: Option<&Walk>) -> Walker<'_> {
    match walk {
        Some(Walk::Straight(to)) => Walker::Straight(to),
        Some(Walk::Round { way, goal }) => Walker::Round { way, goal },
        None => Walker::Resting,
    }
}

/// A monster combat sees, for the line of sight, where it has a place.
fn sight(m: &pyreal_automation::Monster) -> Option<Sight> {
    m.place.as_ref().map(|p| Sight {
        at: position_of(p),
        clear: m.in_sight,
    })
}

impl<H: Host> ClientShell<H> {
    /// Each frame: the marks of the route shown, or of the rooms a patrol walks to next, and the
    /// line of sight; none while the interface is hidden.
    pub(super) fn follow_nav_marks(&mut self, cx: &mut Cx<'_, H>) {
        let shown = self.horizon.ui.as_ref().and_then(|ui| ui.nav_marks_shown());
        let surface = &mut self.nav_marks;
        surface.marks.clear();
        surface.labels.clear();
        let mut card = None;
        if let Some(settings) = shown {
            if let Some(host) = host_mut(cx) {
                let here = host.overlays().player;
                let walker = walker(host.overlays().walk.as_ref());
                if let (Some(n), Some(here)) = (host.automation(), here) {
                    if let Some(route) = n.hunt.route() {
                        let key = Key::Route(route);
                        if surface.key.as_ref() != Some(&key) || surface.route.is_none() {
                            let Key::Route(r) = &key;
                            let ways = surface.route.take().map(|r| r.ways).unwrap_or_default();
                            surface.route = Some(NavRoute {
                                ways,
                                ..nav_route(r, &n.nav_recalls)
                            });
                            surface.key = Some(key);
                        }
                        if let Some(r) = surface.route.as_mut() {
                            r.active = n.hunt.progress().point.and_then(|(i, _)| i.checked_sub(1));
                            r.to_waypoint = n.route_edit.to_waypoint && n.nav_is_hunts();
                        }
                    } else {
                        surface.key = None;
                        // Hunting an area's patrol walks a dungeon's rooms, not a route: the rooms
                        // ahead are drawn as the route's points would be.
                        let ahead = if n.engine.is_on(BotFeature::CombatRoam) {
                            n.hunt.patrol_ahead(nav_marks::MOST)
                        } else {
                            Vec::new()
                        };
                        let ways = surface.route.take().map(|r| r.ways).unwrap_or_default();
                        surface.route = (!ahead.is_empty()).then(|| NavRoute {
                            ways,
                            ..patrol_route(&ahead)
                        });
                    }
                    if let Some(r) = surface.route.as_mut() {
                        let (to, before) = r.leg();
                        r.ways.follow(to, before, walker, &here);
                    }
                    let route = surface.route.as_ref();
                    let target = n.combat.target();
                    let monsters = n.field().map_or(&[][..], |f| f.monsters.as_slice());
                    let recorded = n.route_edit.recording();
                    // The other monsters nearest first, and the trail, only while drawn.
                    let mut others: Vec<(f32, Sight)> = if settings.los_others {
                        monsters
                            .iter()
                            .filter(|m| Some(m.id) != target)
                            .filter_map(|m| sight(m).map(|s| (m.distance, s)))
                            .collect()
                    } else {
                        Vec::new()
                    };
                    others.sort_by(|a, b| a.0.total_cmp(&b.0));
                    let frame = Frame {
                        target: monsters
                            .iter()
                            .find(|m| Some(m.id) == target)
                            .and_then(sight),
                        others: others.into_iter().map(|(_, s)| s).collect(),
                        crumbs: if n.route_edit.crumbs_on {
                            n.route_edit
                                .crumbs()
                                .iter()
                                .map(|c| (c.at, c.after_teleport))
                                .collect()
                        } else {
                            Vec::new()
                        },
                        recording: recorded.is_some(),
                    };
                    nav_marks::marks(route, &here, &frame, settings, &mut surface.marks);
                    if let Some(r) = route {
                        nav_marks::labels(r, &here, settings, &mut surface.labels);
                    }
                    card = nav_marks::card(route, &here, recorded);
                }
            }
        }
        // RynthVision's markers after the route's, which the most drawn at once goes to first.
        surface.marks.append(&mut self.vision.rings);
        surface.labels.append(&mut self.vision.labels);
        cx.present_mut().set_nav_marks(&surface.marks);
        // RynthSuite's colouring of the land a character can't cross, and the traps navigation
        // goes round.
        let shade = self
            .horizon
            .ui
            .as_ref()
            .and_then(|ui| ui.land_shade_shown())
            .map(|mut s| {
                if s.trap >> 24 != 0 {
                    s.traps = cx.land_traps();
                    s.floors = cx.land_floors();
                }
                s
            });
        cx.present_mut().set_land_shade(shade);
        let labels = surface
            .labels
            .iter()
            .filter_map(|(at, text)| {
                let over = PlaceMark {
                    over: LABEL_RISE,
                    ..PlaceMark::at(at)
                };
                cx.screen_point(&over).map(|(x, y)| (x, y, text.clone()))
            })
            .collect();
        if let Some(ui) = self.horizon.ui.as_mut() {
            ui.set_nav_labels(labels);
            ui.set_nav_card(card);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pyreal_automation::Place;

    fn place(x: f32) -> Place {
        Place {
            cell: 0xA9B4_0001,
            x,
            y: 20.0,
            z: 0.0,
        }
    }

    #[test]
    fn a_patrols_rooms_ahead_are_drawn_as_a_route_walked_once_from_the_first() {
        let r = patrol_route(&[place(10.0), place(30.0)]);
        assert_eq!(r.shape, Shape::Once);
        assert_eq!(r.active, Some(0));
        assert_eq!(r.points.len(), 2);
        assert!(r
            .points
            .iter()
            .all(|p| p.kind == Kind::Point && p.at.is_some()));
        let at = r.points[1].at.expect("a room's middle");
        assert!((at.frame.origin.x - 30.0).abs() < f32::EPSILON);
        assert!(patrol_route(&[]).active.is_none());
    }

    #[test]
    fn a_routes_points_keep_what_they_do_and_only_the_walked_ones_a_place() {
        let route = Route {
            name: "Holtburg loop".into(),
            kind: RouteKind::Linear,
            points: vec![
                Waypoint::Walk(place(10.0)),
                Waypoint::Portal {
                    at: place(20.0),
                    name: "Portal".into(),
                    spot: None,
                },
                Waypoint::Recall {
                    spell: 48,
                    at: None,
                },
                Waypoint::Jump {
                    at: Some(place(30.0)),
                    heading: 90.0,
                    hold: 0.5,
                    walk: false,
                },
                Waypoint::Npc {
                    at: place(40.0),
                    name: "Someone".into(),
                },
                Waypoint::Chat("hi".into()),
                Waypoint::Pause(std::time::Duration::from_millis(1500)),
                Waypoint::Doorway(place(50.0)),
            ],
        };
        let r = nav_route(&route, &[(48, "Lifestone Recall".into())]);
        assert_eq!(r.shape, Shape::Linear);
        assert_eq!(r.name, "Holtburg loop");
        let words: Vec<&str> = r
            .points
            .iter()
            .map(|p| match p.kind {
                Kind::Point => "Point",
                Kind::Portal(_) => "Portal",
                Kind::Recall(_) => "Recall",
                Kind::Item(_) => "Item",
                Kind::Jump { .. } => "Jump",
                Kind::Npc(_) => "NPC",
                Kind::Chat(_) => "Chat",
                Kind::Pause(_) => "Pause",
                _ => "other",
            })
            .collect();
        assert_eq!(
            words,
            ["Point", "Portal", "Recall", "Jump", "NPC", "Chat", "Pause", "Point"]
        );
        let placed: Vec<bool> = r.points.iter().map(|p| p.at.is_some()).collect();
        assert_eq!(
            placed,
            [true, false, false, true, false, false, false, true]
        );
        assert_eq!(r.points[2].kind, Kind::Recall("Lifestone Recall".into()));
        assert_eq!(r.points[6].kind, Kind::Pause(1.5));
        assert!(r.points[7].doorway && !r.points[0].doorway);
        assert!(
            r.points[0].coords.is_some(),
            "a point outdoors has map coordinates"
        );
        let at = r.points[3].at.expect("a jump with a place");
        assert_eq!(at.cell.0, 0xA9B4_0001);
        assert!((at.frame.origin.x - 30.0).abs() < f32::EPSILON);
    }
}
