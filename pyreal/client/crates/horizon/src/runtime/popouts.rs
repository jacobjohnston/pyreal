//! The popped-out panels' windows carried between the interface and the window host: before the
//! interface's frame what the player did to each and what the host has of it; after it, what
//! windows there are to be and what they show ([`crate::ui::panels::popout`]).

use pyreal_client_contract::overlay::{PopoutPicture, PreviewSpace};
use pyreal_client_contract::window::{PopoutEvent, PopoutRequest, PopoutWindow};
use pyreal_client_runtime::shell::Shell;

use super::{Cx, HorizonFrontEnd};
use crate::draw::Rect;
use crate::ui::panels::{popout, WindowId};

/// The first of the numbers the scripts' windows go by, over every panel's.
pub const SCRIPT_PANES: u32 = 0x1_0000;

/// The window the host has for popped-out panel `id`, if it has opened it.
fn hosted(windows: &[PopoutWindow], id: WindowId) -> Option<&PopoutWindow> {
    let n = popout::host_id(id)?;
    windows.iter().find(|w| w.id == n)
}

/// `w` as the interface has it.
fn host_of(w: &PopoutWindow) -> popout::Host {
    popout::Host {
        size: w.size,
        pixels_per_unit: w.pixels_per_unit,
        origin: w.origin,
        screen: w.screen,
        in_front: w.in_front,
    }
}

impl HorizonFrontEnd {
    /// Before the interface's frame, at `time_ms`: whether panels can be popped out here, what
    /// the player did to the popped-out windows, and how the host has each.
    pub(super) fn popout_input<S: Shell>(&mut self, cx: &mut Cx<'_, S>, time_ms: u32) {
        self.ui.popouts_offered = cx.popouts_offered();
        if !self.ui.popouts_offered {
            return;
        }
        // A window nothing can be drawn on puts its panel back in the game's.
        for n in cx.take_popout_failures() {
            if n >= SCRIPT_PANES {
                self.script_pane_events.push((n, PopoutEvent::Refused));
            }
            if let Some(id) = popout::panel_of(n) {
                self.ui.windows.dock(id);
            }
        }
        for (n, event) in cx.take_popout_events() {
            if n >= SCRIPT_PANES {
                let asked = &self.frame_input.questions_last;
                let heard = self.ui.panes.script_heard(n, event, time_ms, asked);
                self.script_pane_events.extend(heard.map(|e| (n, e)));
            } else {
                self.ui.popout_heard(n, event, time_ms);
            }
        }
        let windows = cx.popouts();
        for (id, pane) in &mut self.ui.panes.by_id {
            let window = hosted(&windows, *id);
            pane.host = window.map(host_of);
            // One just docked is still closing, and its place is not taken up again.
            let out = self.ui.windows.is_popped(*id);
            if let Some(at) = window.filter(|w| w.shown && out).and_then(|w| w.at) {
                self.ui.windows.popout_places.insert(*id, at);
            }
        }
        let scripts = &mut self.ui.panes.scripts;
        scripts.retain(|n, _| windows.iter().any(|w| w.id == *n));
        for w in windows.iter().filter(|w| w.id >= SCRIPT_PANES) {
            scripts.entry(w.id).or_default().host = Some(host_of(w));
        }
        self.ui.panes.game_origin = cx.window_origin();
    }

    /// Once the game window's picture is composed: the windows there are to be, and the picture
    /// of each one open, `doll` the paper doll's preview in the panel that shows it.
    pub(super) fn popout_pictures<S: Shell>(
        &mut self,
        cx: &mut Cx<'_, S>,
        doll: Option<(WindowId, (PreviewSpace, Rect, usize))>,
    ) {
        if !cx.popouts_offered() {
            return;
        }
        let windows = cx.popouts();
        let art = std::sync::Arc::clone(&self.ui.art);
        let mut wanted = Vec::new();
        let mut pictures = Vec::new();
        for (id, pane) in &self.ui.panes.by_id {
            let Some(n) = popout::host_id(*id) else {
                continue;
            };
            wanted.push(PopoutRequest {
                id: n,
                title: pane.title.clone(),
                size: pane.size,
                at: self.ui.windows.popout_places.get(id).copied(),
                moving: pane.moving,
                shift: pane.shift,
            });
            if let Some(window) = hosted(&windows, *id).filter(|_| pane.host.is_some()) {
                let spaces: Vec<_> = doll
                    .filter(|(shown_in, _)| shown_in == id)
                    .map(|(_, space)| space)
                    .into_iter()
                    .collect();
                let items = self.overlay.compose_popout(
                    cx.present_mut(),
                    &art,
                    &pane.list,
                    window.size,
                    &spaces,
                );
                pictures.push(PopoutPicture {
                    window: window.clone(),
                    items,
                });
            }
        }
        let lua = &mut self.ui.windows.lua;
        let lists = std::mem::take(&mut lua.pane_lists);
        for (pane, list) in std::mem::take(&mut lua.panes).into_iter().zip(&lists) {
            wanted.push(pane.request);
            let Some(window) = pane.window else {
                continue;
            };
            let mut items = pane.under;
            let present = cx.present_mut();
            let strip = self
                .overlay
                .compose_popout(present, &art, list, window.size, &[]);
            items.extend(strip);
            items.extend(pane.over);
            // The game's question over it.
            if let Some(asked) = self.ui.panes.scripts.get(&window.id) {
                if !asked.list.quads.is_empty() {
                    let asked = self.overlay.compose_popout(
                        cx.present_mut(),
                        &art,
                        &asked.list,
                        window.size,
                        &[],
                    );
                    items.extend(asked);
                }
            }
            pictures.push(PopoutPicture { window, items });
        }
        cx.set_popouts(&wanted, pictures);
    }

    /// Close every popped-out window, as the interface is let go of, keeping where they and the
    /// windows in the game's window stood.
    pub fn close_popouts<S: Shell>(&mut self, cx: &mut Cx<'_, S>) {
        self.ui.windows.keep_popouts_now();
        self.ui.windows.keep_places_now();
        self.ui.panes.by_id.clear();
        if cx.popouts_offered() {
            cx.set_popouts(&[], Vec::new());
        }
    }
}
