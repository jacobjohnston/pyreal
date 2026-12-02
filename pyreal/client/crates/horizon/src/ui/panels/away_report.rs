//! The While You Were Away window: what a run of Keep Hunting While I Am Away did, with its
//! experience each hour as bars. It opens by itself when such a run stops without the player, and
//! from the Automation window's Log tab.
//!
//! Horizon only draws: the run controller reads the report from the log (the automation
//! engine's `AwayReport`) and hands its sentences over as an [`AwayReportView`].

use super::{WindowId, Windows};
use crate::art::Family;
use crate::draw::Rect;
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Painter, TextStyle};

/// The report as the window shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AwayReportView {
    /// What ran, for how long, where, and why it stopped.
    pub headline: String,
    /// Experience earned in each hour.
    pub hours: Vec<u64>,
    /// The line under the bars.
    pub hours_line: String,
    /// Each row's name and its lines.
    pub rows: Vec<(String, Vec<String>)>,
}

/// What the window says with no run to report.
pub const NO_RUN: &str = "No run of Keep Hunting While I Am Away is in this character's log yet.";

/// The button on a shop's row that opens the Shop tab.
pub const LEDGER: &str = "Ledger";

/// The bars' colour.
const BAR: u32 = 0xFFC8_A050;

impl Windows {
    /// The While You Were Away window over `body`.
    pub(super) fn away_report_window(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        body: Rect,
    ) {
        let k = p.scale;
        let text = TextStyle::new(Family::Body, 14.0, ctx.colours.text()).edge(ctx.colours.edge());
        let name = TextStyle::new(Family::Body, 14.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let small = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let left = body.x + 10.0 * k;
        let width = body.w - 20.0 * k;
        let mut y = body.y + 4.0 * k;
        let buttons_y = body.bottom() - 34.0 * k;
        match self.automation.report.clone() {
            None => {
                for l in p.wrap(&text, NO_RUN, width) {
                    p.text(&text, left, y, &l);
                    y += 20.0 * k;
                }
                self.automation.texts.push(NO_RUN.to_owned());
            }
            Some(r) => {
                for l in p.wrap(&text, &r.headline, width) {
                    p.text(&text, left, y, &l);
                    y += 20.0 * k;
                }
                self.automation.texts.push(r.headline.clone());
                y += 8.0 * k;
                // The bars: each hour's experience against the best hour's.
                let most = r.hours.iter().copied().max().unwrap_or(0).max(1);
                let chart = Rect::new(left, y, width, 56.0 * k);
                kit::well(p, chart);
                #[allow(clippy::cast_precision_loss)]
                let n = r.hours.len().max(1) as f32;
                let gap = 6.0 * k;
                let bw = ((chart.w - gap) / n - gap).max(2.0 * k);
                for (i, xp) in r.hours.iter().enumerate() {
                    #[allow(clippy::cast_precision_loss)]
                    let h = (chart.h - 8.0 * k) * (*xp as f32 / most as f32);
                    #[allow(clippy::cast_precision_loss)]
                    let bx = chart.x + gap + (bw + gap) * i as f32;
                    let bar = Rect::new(bx, chart.bottom() - 4.0 * k - h, bw, h.max(1.0));
                    p.fill(bar, BAR);
                    self.automation
                        .controls
                        .push((format!("hour {}", i + 1), bar));
                }
                y = chart.bottom() + 4.0 * k;
                for l in p.wrap(&small, &r.hours_line, width) {
                    p.text(&small, left, y, &l);
                    y += 16.0 * k;
                }
                self.automation.texts.push(r.hours_line.clone());
                y += 8.0 * k;
                // The names' column is as wide as its longest name.
                let names_w = r
                    .rows
                    .iter()
                    .map(|(n, _)| p.measure(&name, n))
                    .fold(0.0_f32, f32::max)
                    + 16.0 * k;
                let value_x = left + names_w;
                let value_w = width - names_w;
                p.list
                    .push_clip(Rect::new(body.x, y, body.w, buttons_y - 6.0 * k - y));
                let mut ledger = false;
                for (row, lines) in &r.rows {
                    p.text(&name, left, y, row);
                    self.automation.texts.push(row.clone());
                    let top = y;
                    // A shop's row has its Ledger: the Shop tab, with today's sales.
                    let shop = row == "Shop";
                    let lw = if shop {
                        kit::button_label_width(p, LEDGER) + 20.0 * k
                    } else {
                        0.0
                    };
                    for line in lines {
                        for l in p.wrap(&text, line, value_w - lw - 8.0 * k) {
                            p.text(&text, value_x, y, &l);
                            y += 20.0 * k;
                        }
                        self.automation.texts.push(line.clone());
                    }
                    if shop {
                        let b = Rect::new(body.right() - 10.0 * k - lw, top, lw, 22.0 * k);
                        self.automation.controls.push((LEDGER.into(), b));
                        self.automation.texts.push(LEDGER.to_owned());
                        let shown = b.bottom() <= buttons_y - 6.0 * k;
                        if kit::button(p, ctx, b, LEDGER, shown) && shown {
                            ledger = true;
                        }
                        y = y.max(top + 26.0 * k);
                    }
                    y += 4.0 * k;
                }
                p.list.pop_clip();
                if ledger {
                    self.automation.show_tab(super::automation::Tab::Shop);
                    self.open(WindowId::Automation, ctx.time);
                }
            }
        }
        // Open the Log, and Close.
        let close = "Close";
        let cw = kit::button_label_width(p, close) + 28.0 * k;
        let close_r = Rect::new(body.right() - 10.0 * k - cw, buttons_y, cw, 26.0 * k);
        let log = "Open the Log";
        let lw = kit::button_label_width(p, log) + 28.0 * k;
        let log_r = Rect::new(close_r.x - 8.0 * k - lw, buttons_y, lw, 26.0 * k);
        self.automation.controls.push((log.into(), log_r));
        self.automation.controls.push((close.into(), close_r));
        self.automation.texts.push(log.to_owned());
        self.automation.texts.push(close.to_owned());
        if kit::button(p, ctx, log_r, log, true) {
            self.automation.show_tab(super::automation::Tab::Log);
            self.open(WindowId::Automation, ctx.time);
        }
        if kit::button(p, ctx, close_r, close, true) {
            self.close(WindowId::AwayReport);
        }
    }
}
