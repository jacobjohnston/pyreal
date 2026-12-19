//! The RynthAi panel: RynthAi's dashboard drawn with the client's widget kit, in the skin's
//! colours, over what the interface shows it.
//!
//! The panel is RynthAi's (RynthSuite `rc/2026.11.next` at `88a02e28`,
//! `Plugins/RynthCore.Plugin.RynthAi/Dashboard`): the header with the run's light, the activity
//! line, RUN and the feature keys with their moving icons, the window launchers, the footer, the
//! report key, the options and character menus, and the drawers on its edges (Ranges, Loaded
//! files, Patrol, Mini Remote, My settings, and this client's Recharge), and the Outdoor Hunt
//! window. It reads a [`View`] the interface fills from the
//! game and its automation, keeps its own [`State`], and gives back an [`Output`] of
//! [`Request`]s; it does nothing itself.
//!
//! **Depends on** `pyreal-ui-kit` (the painter, the widgets, the vector pictures) and
//! `pyreal-primitives` (its sines). **Used by** the Horizon interface (`pyreal-horizon`), which
//! opens it as a window.
//!
//! **Must never** reach the game, the runtime, the automation or the platform: what it shows
//! comes in a [`View`] and what it asks goes out as a [`Request`], so the interface decides what
//! each control does; and it keeps nothing in globals, all of its state being the [`State`] its
//! host holds.
//!
//! [`code`] is the coloured source editor the Meta panel's Source view uses.
//!
//! [`icons`] holds the keys' icons, [`glyphs`] the small line icons, [`theme`] the colours,
//! [`flat`] the look every RynthSuite view shares, [`dash`] the panel, [`drawers`] its drawers, [`menus`] its popups and [`hunt`] the Outdoor
//! Hunt window.

pub mod code;
pub mod dash;
pub mod drawers;
pub mod flat;
pub mod glyphs;
pub mod hunt;
pub mod icons;
pub mod interface;
pub mod menus;
pub mod theme;
pub mod ui;

pub use interface::{
    Drawer, FileAct, FileKind, FileRow, FileVerb, HuntSet, HuntWindow, Key, Masked, NavKind,
    Output, Patrol, PetTone, Popup, Prefs, Remote, Request, Run, Setting, Side, Stance, State,
    Switch, View, Window,
};

use pyreal_ui_kit::draw::Rect;

/// Whether the RynthSuite windows show what Pyreal hasn't ported yet: greyed rows and controls,
/// the counts of what is ported, and menu items with nothing behind them. Its default is this
/// build's `unported` feature; tests turn it either way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unported(pub bool);

#[allow(clippy::derivable_impls)]
// LINT-OK: derivable only in builds without the feature.
impl Default for Unported {
    fn default() -> Self {
        Self(cfg!(feature = "unported"))
    }
}
use pyreal_ui_kit::paint::Painter;
use pyreal_ui_kit::widgets::Ctx;

/// One frame of the panel in the window body `body` (screen pixels): it is drawn, and what the
/// player did comes back.
pub fn frame(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    body: Rect,
    view: &View,
    state: &mut State,
) -> Output {
    let mut out = Output::default();
    // The pointer over the open popup is the popup's, not the panel's or a drawer's under it:
    // nothing there lights, shows a tooltip, takes a press or scrolls. A press elsewhere closes
    // it (unless what it pressed opens another).
    state.masked = None;
    state.popup_close = None;
    if let (Some((popup, _)), Some(r)) = (state.popup, state.popup_rect) {
        let (x, y) = ctx.input.mouse;
        let pressed = ctx.input.pressed;
        if r.contains(x, y) {
            state.masked = Some(Masked {
                pressed,
                mouse: ctx.input.mouse,
                wheel: ctx.input.wheel,
            });
            ctx.input.pressed = [false; 3];
            ctx.input.mouse = (-1.0e6, -1.0e6);
            ctx.input.wheel = 0.0;
        } else if pressed[0] || pressed[1] {
            state.popup_close = Some(popup);
        }
    }
    let mut ui = ui::Ui::new(p, ctx, state.prefs.size, view.colours.as_ref());
    dash::frame(&mut ui, body, view, state, &mut out);
    state.text_spans = ui.take_spans();
    let (controls, texts, tip) = ui.finish();
    state.controls = controls;
    state.texts = texts;
    out.tip = tip;
    out
}
