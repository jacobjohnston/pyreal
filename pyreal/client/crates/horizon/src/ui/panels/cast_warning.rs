//! RynthSuite's Out of components window (RynthAi's `CastWarningHud`): at the top of the game's
//! window, over every other, the spell automation passed over and what it does instead. OK closes
//! it. It can't be moved, so it keeps no place.

use pyreal_rynthai_panel::flat::{self, Look};
use pyreal_rynthai_panel::theme::Theme;
use pyreal_rynthai_panel::ui::{Face, Ui};

use super::automation::AutomationRequest;
use super::Windows;
use crate::draw::Rect;
use crate::ui::kit::Ctx;
use crate::ui::paint::Painter;

/// RynthAi's color of the title line.
const TITLE: u32 = 0xFFFF_8C59;
const RESTOCK: &str = "Restock scarabs and tapers to cast it again.";
const TURN_OFF: &str = "(RynthSuite Settings > General turns this off)";
/// How far under the top of the game's window it stands: under the target bar and its debuffs,
/// where RynthAi's 60 would cover them.
const TOP: f32 = 176.0;

/// What the window drew this frame.
#[derive(Debug, Default)]
pub struct CastWarningWindow {
    pub rect: Option<Rect>,
    /// Its controls and texts, for tests.
    pub controls: Vec<(String, Rect)>,
    pub texts: Vec<String>,
}

impl Windows {
    /// The warning, while one is up.
    pub(super) fn cast_warning_window(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>) {
        self.cast_warning = CastWarningWindow::default();
        let Some((spell, instead)) = self.automation.view.cast_warning.clone() else {
            return;
        };
        let theme = Theme::of(ctx, self.options_page.rynth_colours.custom());
        let screen = p.screen;
        let top = TOP * p.scale;
        let mut ui = Ui::with_theme(p, &mut ctx.kit, self.rynthai.state.prefs.size, theme);
        let t = ui.t;
        let lines = [
            (
                ui.style(Face::Narrow11, TITLE, 0.0),
                format!("Out of components: {spell}"),
            ),
            (ui.style(Face::Narrow11, t.text, 0.0), instead),
            (ui.style(Face::Narrow11, t.dim, 0.0), RESTOCK.to_owned()),
        ];
        let off = ui.style(Face::Narrow11, t.faint, 0.0);
        let (pad, gap, line_h) = (ui.px(10.0), ui.px(6.0), ui.px(16.0));
        let (ok_w, ok_h) = (ui.px(44.0), ui.px(flat::CONTROL_H));
        let foot = ok_w + gap + ui.measure(&off, TURN_OFF);
        let wide = lines
            .iter()
            .map(|(s, l)| ui.measure(s, l))
            .fold(foot, f32::max);
        #[allow(clippy::cast_precision_loss)] // LINT-OK: three lines.
        let high = line_h * lines.len() as f32 + gap + ok_h;
        let (w, h) = (wide.ceil() + 2.0 * pad, high + 2.0 * pad);
        let r = Rect::new(((screen.0 - w) / 2.0).round(), top.round(), w, h);
        ui.ctx.input.popup(r);
        flat::fill(&mut ui, r, 4.0, t.bg);
        flat::edge(&mut ui, r, 4.0, t.line);
        let mut y = r.y + pad;
        for (style, line) in &lines {
            ui.text(*style, r.x + pad, y, line_h, line);
            y += line_h;
        }
        y += gap;
        let ok = Rect::new(r.x + pad, y, ok_w, ok_h);
        let close = flat::key(&mut ui, "OK", ok, "OK", Look::Plain);
        ui.text(off, ok.x + ok_w + gap, y, ok_h, TURN_OFF);
        ui.flush_text();
        let (controls, texts, _) = ui.finish();
        self.cast_warning = CastWarningWindow {
            rect: Some(r),
            controls,
            texts,
        };
        if ctx.input.hover(&r) && (ctx.input.pressed[0] || ctx.input.pressed[1]) {
            ctx.input.captured = true;
        }
        if close {
            self.automation.view.cast_warning = None;
            self.automation.request(AutomationRequest::CloseCastWarning);
        }
    }

    /// The boxes that stood over every window last frame: they have the pointer from what is
    /// under them.
    pub fn over_boxes(&self) -> impl Iterator<Item = Rect> {
        self.pad_box.into_iter().chain(self.cast_warning.rect)
    }
}
