//! The navigation marks fed to the world each frame: the route Hunting a route follows, read from
//! the automation engine and laid out by
//! [`pyreal_horizon::nav_marks::marks`], then handed to the world to draw on the ground.

use std::sync::Arc;

use pyreal_automation::{Route, RouteKind, Waypoint};
use pyreal_client_contract::overlay::{NavGlyph, NavMark};
use pyreal_horizon::nav_marks::{self, NavPoint, NavRoute, Shape};
use pyreal_plugin_host::automation::inventory::position_of;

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
    route: NavRoute,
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

/// One of a route's points as the marks read it.
pub(crate) fn nav_point(w: &Waypoint) -> NavPoint {
    let glyph = match w {
        Waypoint::Walk(_) | Waypoint::Other { .. } => NavGlyph::Point,
        Waypoint::Pause(_) => NavGlyph::Pause,
        Waypoint::Portal { .. } => NavGlyph::Portal,
        Waypoint::Recall { .. } => NavGlyph::Recall,
        Waypoint::Chat(_) => NavGlyph::Chat,
        Waypoint::Jump { .. } => NavGlyph::Jump,
        Waypoint::Vendor { .. } | Waypoint::Npc { .. } => NavGlyph::Use,
    };
    let heading = match w {
        Waypoint::Jump { heading, .. } => heading.to_radians(),
        _ => 0.0,
    };
    NavPoint {
        at: w.place().map(position_of),
        glyph,
        heading,
    }
}

/// The route as the marks read it.
pub(crate) fn nav_route(route: &Route) -> NavRoute {
    NavRoute {
        points: route.points.iter().map(nav_point).collect(),
        shape: match route.kind {
            RouteKind::Circular => Shape::Circular,
            RouteKind::Linear => Shape::BackAndForth,
            RouteKind::Once => Shape::Once,
        },
        next: None,
        backward: false,
        recording: false,
    }
}

impl<H: Host> ClientShell<H> {
    /// Each frame: the marks of the route shown, or none while they are off, the interface is
    /// hidden or no route is chosen.
    pub(super) fn follow_nav_marks(&mut self, cx: &mut Cx<'_, H>) {
        let shown = self.horizon.ui.as_ref().and_then(|ui| ui.nav_marks_shown());
        let surface = &mut self.nav_marks;
        surface.marks.clear();
        surface.labels.clear();
        if let Some(settings) = shown {
            if let Some(host) = host_mut(cx) {
                let here = host.overlays().player;
                if let Some(n) = host.automation() {
                    if let Some(route) = n.hunt.route() {
                        let key = Key::Route(route);
                        if surface.key.as_ref() != Some(&key) {
                            let Key::Route(r) = &key;
                            surface.route = nav_route(r);
                            surface.key = Some(key);
                        }
                        surface.route.next =
                            n.hunt.progress().point.and_then(|(i, _)| i.checked_sub(1));
                    } else {
                        surface.key = None;
                        surface.route = NavRoute::default();
                    }
                    if surface.key.is_some() {
                        nav_marks::marks(
                            &surface.route,
                            here.as_ref(),
                            settings,
                            &mut surface.marks,
                        );
                        nav_marks::labels(
                            &surface.route,
                            here.as_ref(),
                            settings,
                            &mut surface.labels,
                        );
                    }
                }
            }
        }
        cx.present_mut().set_nav_marks(&surface.marks);
        // RynthSuite's colouring of the land a character can't cross.
        let shade = self
            .horizon
            .ui
            .as_ref()
            .and_then(|ui| ui.land_shade_shown());
        cx.present_mut().set_land_shade(shade);
        // The text stands a little over each point.
        let labels = surface
            .labels
            .iter()
            .filter_map(|(at, text)| {
                let mut over = *at;
                over.frame.origin.z += LABEL_RISE;
                cx.screen_point(&over).map(|(x, y)| (x, y, text.clone()))
            })
            .collect();
        if let Some(ui) = self.horizon.ui.as_mut() {
            ui.set_nav_labels(labels);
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
    fn a_routes_points_keep_what_they_do_and_where() {
        let route = Route {
            name: "r".into(),
            kind: RouteKind::Linear,
            points: vec![
                Waypoint::Walk(place(10.0)),
                Waypoint::Portal {
                    at: place(20.0),
                    name: "Portal".into(),
                },
                Waypoint::Recall { spell: 1 },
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
                Waypoint::Pause(std::time::Duration::from_secs(1)),
            ],
        };
        let r = nav_route(&route);
        assert_eq!(r.shape, Shape::BackAndForth);
        let glyphs: Vec<NavGlyph> = r.points.iter().map(|p| p.glyph).collect();
        assert_eq!(
            glyphs,
            [
                NavGlyph::Point,
                NavGlyph::Portal,
                NavGlyph::Recall,
                NavGlyph::Jump,
                NavGlyph::Use,
                NavGlyph::Chat,
                NavGlyph::Pause
            ]
        );
        assert!(r.points[2].at.is_none() && r.points[5].at.is_none());
        let jump = r.points[3];
        assert!((jump.heading - std::f32::consts::FRAC_PI_2).abs() < 1e-5);
        let at = jump.at.expect("a jump with a place");
        assert_eq!(at.cell.0, 0xA9B4_0001);
        assert!((at.frame.origin.x - 30.0).abs() < f32::EPSILON);
    }
}
