//! Game objects dragged between Horizon and the plugins' windows of their own drawing. Each frame
//! the host is told what the player carries on the pointer once Horizon has handled the frame's
//! input, and an object a plugin puts there is picked up as the player's own pick-up would, while
//! the button is held on the plugin's window; Horizon carries it from then on. Let go over a
//! plugin's window, what the pointer carries is that plugin's and Horizon drops it nowhere;
//! anywhere else Horizon's own drop takes it.

use pyreal_plugin_host::PluginHost;
use pyreal_primitives::ObjectId;

use super::{ClientShell, Cx};
use crate::platform::host::Host;

/// What the shell keeps of the drags from one frame to the next.
#[derive(Debug, Default)]
pub(crate) struct Drags {
    /// What Horizon carried when the host was last told.
    carried: Option<ObjectId>,
    /// Whether the left button is down.
    pub(super) left_down: bool,
}

impl<H: Host> ClientShell<H> {
    /// The game object Horizon carries on the pointer.
    pub(super) fn carried(&self) -> Option<ObjectId> {
        self.horizon.ui.as_ref().and_then(|ui| ui.carried())
    }

    /// Put `object` on the pointer, as the player's own pick-up of it: whether it was taken up.
    /// Only one of the player's own, while the button is held.
    fn carry(&mut self, cx: &Cx<'_, H>, object: ObjectId) -> bool {
        if !self.plugins.drag.left_down || !cx.model().is_owned_by_player(object) {
            return false;
        }
        match self.horizon.ui.as_mut() {
            Some(ui) => {
                ui.carry(object);
                true
            }
            None => false,
        }
    }

    /// Each frame, before Horizon handles the frame's input: what was carried and is no longer was
    /// given up, and what plugins put on the pointer is picked up.
    pub(super) fn follow_drags(&mut self, cx: &mut Cx<'_, H>) {
        let mut now = self.carried();
        let was = std::mem::replace(&mut self.plugins.drag.carried, now);
        let asked = match super::plugins::host_mut(cx) {
            Some(host) => {
                if let Some(was) = was.filter(|w| Some(*w) != now) {
                    host.drag_ended(was.0, false);
                }
                host.take_drag_requests()
            }
            None => return,
        };
        let mut refused = Vec::new();
        for (_, object) in asked {
            let object = ObjectId(object);
            if now.is_none() && self.carry(cx, object) {
                now = Some(object);
            } else {
                refused.push(object);
            }
        }
        self.plugins.drag.carried = now;
        if let Some(host) = super::plugins::host_mut(cx) {
            for object in refused {
                host.drag_ended(object.0, false);
            }
        }
    }

    /// Each frame, once Horizon has handled the frame's input: the host is told what the pointer
    /// carries now, so the plugins hear of a pick-up with the next frame's facts.
    pub(super) fn report_drag(&mut self, cx: &mut Cx<'_, H>) {
        let now = self.carried();
        if let Some(host) = super::plugins::host_mut(cx) {
            host.set_dragging(now.map(|o| o.0));
        }
    }

    /// The left button was let go, before Horizon sees it: the plugins' windows hear it, and what
    /// the pointer carries is dropped there, over a plugin's window, or left to Horizon's own drop.
    /// Horizon sees the release whatever took the drop, so nothing stays held.
    pub(super) fn drag_released(&mut self, host: &mut PluginHost) -> bool {
        let _ = host.immediate_button(pyreal_plugin_immediate::Button::Left, false);
        let Some(object) = self.carried() else {
            return false;
        };
        let (x, y) = self.plugins.pointer;
        if host.drop_object(object.0, x, y) {
            if let Some(ui) = self.horizon.ui.as_mut() {
                ui.carried_taken();
            }
        } else {
            host.drag_ended(object.0, true);
        }
        false
    }
}
