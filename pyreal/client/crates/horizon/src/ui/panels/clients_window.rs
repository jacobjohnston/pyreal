//! The Clients window: every Pyreal running on this machine ([`crate::ui::clients`]), Play
//! Several's switch, Client Monitor and Log Out All. Opened from the Automation window's Log tab.

use super::{WindowId, Windows};
use crate::art::Family;
use crate::clients::ClientsRequest;
use crate::draw::Rect;
use crate::ui::clients;
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Painter, TextStyle};

/// What the window says before the host has handed the list over.
pub const WAITING: &str = "The list shows a second after the client starts.";

impl Windows {
    /// The Clients window: the rows, the switch for every client, and its buttons.
    pub(super) fn clients_window(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>, body: Rect) {
        let k = p.scale;
        let dim = TextStyle::new(Family::Body, 13.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let left = body.x + 10.0 * k;
        let width = body.w - 20.0 * k;
        let mut drawn = clients::Drawn::default();
        p.text(&dim, left, body.y + 4.0 * k, clients::INTRO);
        drawn.texts.push(clients::INTRO.to_owned());
        let Some(view) = self.clients.clone() else {
            p.text(&dim, left, body.y + 30.0 * k, WAITING);
            drawn.texts.push(WAITING.to_owned());
            self.clients_drawn = drawn;
            return;
        };
        let foot = body.bottom() - 40.0 * k;
        let area = Rect::new(
            left,
            body.y + 30.0 * k,
            width,
            foot - 34.0 * k - body.y - 30.0 * k,
        );
        let mut requests = Vec::new();
        clients::rows(
            p,
            ctx,
            area,
            &view,
            &mut self.clients_scroll,
            &mut requests,
            &mut drawn,
        );
        clients::switch(
            p,
            ctx,
            Rect::new(left, foot - 28.0 * k, width, 24.0 * k),
            &view,
            &mut requests,
            &mut drawn,
        );
        let monitor = Rect::new(left, foot, 150.0 * k, 30.0 * k);
        if kit::button(p, ctx, monitor, "Client Monitor", true) {
            self.open(WindowId::ClientMonitor, ctx.time);
        }
        let all = Rect::new(
            body.right() - 10.0 * k - 130.0 * k,
            foot,
            130.0 * k,
            30.0 * k,
        );
        if kit::button(p, ctx, all, "Log Out All", clients::any_signed_in(&view)) {
            requests.push(ClientsRequest::LogOutAll);
        }
        drawn
            .texts
            .extend(["Client Monitor", "Log Out All"].map(str::to_owned));
        drawn.controls.push(("Client Monitor".to_owned(), monitor));
        drawn.controls.push(("Log Out All".to_owned(), all));
        self.clients_requests.extend(requests);
        self.clients_drawn = drawn;
        if ctx.input.hover(&body) && (ctx.input.pressed[0] || ctx.input.pressed[1]) {
            ctx.input.captured = true;
        }
    }
}
