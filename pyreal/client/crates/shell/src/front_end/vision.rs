//! RynthVision in the world each frame: the dungeon light handed to the frame hook, and the radar
//! range ring and the markers laid out by [`pyreal_horizon::rynth_vision`]. The markers' rings and
//! names go in with the navigation marks'.

use pyreal_client_contract::overlay::NavMark;
use pyreal_horizon::rynth_vision as vision;
use pyreal_horizon::rynth_vision::light::Place;
use pyreal_horizon::ui::panels::rynth_vision::Here;
use pyreal_horizon::ui::waypoint::distance_text;
use pyreal_primitives::Position;

use super::plugins::host_mut;
use super::{ClientShell, Cx};
use crate::platform::host::Host;

/// The markers of the frame, until the navigation marks take them.
#[derive(Debug, Default)]
pub(crate) struct VisionSurface {
    pub(super) rings: Vec<NavMark>,
    /// The markers' names and how far off each is, with where each stands.
    pub(super) labels: Vec<(Position, String)>,
}

impl<H: Host> ClientShell<H> {
    /// `/rv` and where the character is given to RynthVision, and its light to the world.
    pub(super) fn follow_vision(&mut self, cx: &mut Cx<'_, H>) {
        let Some(ui) = self.horizon.ui.as_mut() else {
            return;
        };
        let Some(host) = host_mut(cx) else { return };
        let words = host.take_vision_words();
        let suite = host.suite_root();
        let at = host.overlays().player;
        let ambient = host.world_light().map(|l| (l.without_floor, l.ambient));
        let selected = host.selected_at().map(|at| (String::new(), at));
        let (_, world) = cx.present_with_world();
        let place = match (at, world) {
            (Some(at), Some(ws)) => Place::of(at.cell.0, ws.cell_seen_outside(at.cell)),
            _ => Place::Nowhere,
        };
        let here = Here {
            at,
            place,
            ambient,
            selected,
        };
        ui.rynth_vision(words, suite.as_deref(), here);
        let floor = ui.vision_light(place);
        if let Some(host) = host_mut(cx) {
            host.set_own_light(floor);
        }
    }

    /// Lay the radar's rings, and lay out the markers for this frame before the navigation marks are set.
    pub(super) fn vision_marks(&mut self, cx: &mut Cx<'_, H>) {
        self.vision.rings.clear();
        self.vision.labels.clear();
        let shown = self.horizon.ui.as_ref().and_then(|ui| ui.vision_shown());
        let here = host_mut(cx).and_then(|h| h.overlays().player);
        let rings = self.horizon.ui.as_ref().zip(here).and_then(|(ui, at)| {
            let (settings, _) = shown.as_ref()?;
            let look = ui.ui.options.land_view.look;
            vision::rings(&at, settings, look, ui.radar_rings())
        });
        cx.present_mut().set_range_rings(rings);
        let Some((_, near)) = shown else { return };
        self.vision.rings = vision::marker_rings(&near);
        // The nearest last, over the others.
        self.vision.labels = near
            .iter()
            .rev()
            .map(|(m, far)| {
                let text = format!("{}  {}", m.name, distance_text(f64::from(*far)));
                (m.position(), text)
            })
            .collect();
    }
}
