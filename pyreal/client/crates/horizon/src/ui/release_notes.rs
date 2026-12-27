//! The Release Notes window, from the sign-in screen: what each release changed, the newest first,
//! with a Download button beside the newest while it is newer than the player's own.

use crate::art::Family;
use crate::draw::Rect;
use crate::front_door::{FrontDoorRequest, ReleaseNotesView, ReleaseRow};
use crate::ui::clients::Drawn;
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Painter, TextStyle};

/// The window's name, and the button that opens it.
pub const TITLE: &str = "Release Notes";
/// The button that opens the newest release's download page.
pub const DOWNLOAD: &str = "Download";
/// The button that opens Pyreal's website.
pub const WEBSITE: &str = "Pyreal Website";
/// While nothing has been read yet.
pub const LOADING: &str = "Loading release notes...";
/// When nothing could be read.
pub const FAILED: &str =
    "The release notes failed to load. Check your internet connection and open this window again.";

/// A release's heading, its lines' height, the room between notes and under the release, and the
/// window's widest, unscaled.
const HEADING_H: f32 = 38.0;
const LINE_H: f32 = 21.0;
const NOTE_GAP: f32 = 5.0;
const AFTER: f32 = 18.0;
const WIDEST: f32 = 980.0;

/// What each release's notes wrap to at a width.
#[derive(Debug, Default)]
struct Laid {
    /// The releases, width and scale they were wrapped for.
    of: Option<(std::sync::Arc<[ReleaseRow]>, f32, f32)>,
    /// Each release's lines, and whether each starts a note.
    lines: Vec<Vec<(bool, String)>>,
}

/// The window's state across frames.
#[derive(Debug, Default)]
pub struct ReleaseNotes {
    pub open: bool,
    scroll: f32,
    laid: Laid,
    /// What it drew last frame, for tests.
    pub drawn: Drawn,
}

/// `2026-12-24` as `December 24, 2026`; as it is when it is no such day.
fn day(date: &str) -> String {
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let mut parts = date.splitn(3, '-').map(str::parse::<usize>);
    let (Some(Ok(y)), Some(Ok(m)), Some(Ok(d))) = (parts.next(), parts.next(), parts.next()) else {
        return date.to_owned();
    };
    match m.checked_sub(1).and_then(|m| MONTHS.get(m)) {
        Some(month) => format!("{month} {d}, {y}"),
        None => date.to_owned(),
    }
}

impl ReleaseNotes {
    /// Open the window at its top.
    pub fn show(&mut self) {
        self.open = true;
        self.scroll = 0.0;
    }

    /// Draw the window, and close it when the player asks.
    pub fn frame(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        view: &ReleaseNotesView,
        requests: &mut Vec<FrontDoorRequest>,
    ) {
        let k = p.scale;
        let (sw, sh) = p.screen;
        let mut drawn = Drawn::default();
        let w = (sw - 80.0 * k).min(WIDEST * k);
        let r = Rect::new((sw - w) / 2.0, 120.0 * k, w, sh - 180.0 * k);
        kit::grounded_panel(p, r, 0.92, 2);
        let head = TextStyle::new(Family::Heading, 22.0, ctx.colours.heading()).edge(0xFF00_0000);
        let dim = TextStyle::new(Family::Body, 13.0, 0xFFC8_D8E8).edge(0xFF00_0000);
        let x = r.x + 16.0 * k;
        p.text(&head, x, r.y + 10.0 * k, TITLE);
        drawn.texts.push(TITLE.to_owned());
        let area = Rect::new(x, r.y + 48.0 * k, r.w - 32.0 * k, r.h - 112.0 * k);
        p.fill(area, 0x4010_1820);
        if view.releases.is_empty() {
            let text = if view.failed { FAILED } else { LOADING };
            for (i, line) in p.wrap(&dim, text, area.w - 16.0 * k).iter().enumerate() {
                #[allow(clippy::cast_precision_loss)]
                let y = area.y + (8.0 + LINE_H * i as f32) * k;
                p.text(&dim, area.x + 8.0 * k, y, line);
            }
            drawn.texts.push(text.to_owned());
        } else {
            self.releases(p, ctx, view, area, requests, &mut drawn);
        }
        let foot = r.bottom() - 50.0 * k;
        let close = Rect::new(r.right() - 136.0 * k, foot, 120.0 * k, 32.0 * k);
        let site = Rect::new(x, foot, 170.0 * k, 32.0 * k);
        if kit::button(p, ctx, site, WEBSITE, true) {
            requests.push(FrontDoorRequest::OpenWebsite);
        }
        if ctx.input.hover(&site) {
            kit::tooltip(p, ctx, "Opens pyrealclient.app in your browser.", &[]);
        }
        ctx.input.nav.cancel(close);
        if kit::button(p, ctx, close, "Done", true)
            || ctx.input.take_key(crate::ui::input::vk::ESCAPE)
        {
            self.open = false;
        }
        drawn.controls.push((WEBSITE.to_owned(), site));
        drawn.controls.push(("Done".to_owned(), close));
        self.drawn = drawn;
    }

    /// The releases down `area`, scrolled.
    fn releases(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        view: &ReleaseNotesView,
        area: Rect,
        requests: &mut Vec<FrontDoorRequest>,
        drawn: &mut Drawn,
    ) {
        let k = p.scale;
        let version = TextStyle::new(Family::Heading, 20.0, 0xFFFF_FFFF).edge(0xFF00_0000);
        let dim = TextStyle::new(Family::Body, 13.0, 0xFFC8_D8E8).edge(0xFF00_0000);
        let body = TextStyle::new(Family::Body, 15.0, ctx.colours.text()).edge(0xFF00_0000);
        let left = area.x + 12.0 * k;
        let indent = 16.0 * k;
        self.lay(p, &body, view, area.w - 24.0 * k - indent - 16.0 * k);
        let tall = |lines: &[(bool, String)]| {
            #[allow(clippy::cast_precision_loss)]
            let (n, notes) = (
                lines.len() as f32,
                lines.iter().filter(|l| l.0).count() as f32,
            );
            (HEADING_H + LINE_H * n + NOTE_GAP * notes + AFTER) * k
        };
        let content = 8.0 * k + self.laid.lines.iter().map(|l| tall(l)).sum::<f32>();
        let offset = kit::scroll(p, ctx, area, content, &mut self.scroll);
        p.list.push_clip(area);
        let mut top = area.y + 8.0 * k - offset;
        for (row, lines) in view.releases.iter().zip(&self.laid.lines) {
            let y = top;
            top += tall(lines);
            if top < area.y || y > area.bottom() {
                continue;
            }
            let title = format!("Pyreal {}", row.version);
            let end = left + p.text(&version, left, y + 4.0 * k, &title);
            let date = day(&row.date);
            let date_w = p.text(&dim, end + 14.0 * k, y + 10.0 * k, &date);
            drawn.texts.extend([title, date]);
            if view.newer.as_deref() == Some(row.version.as_str()) {
                let w = kit::button_label_width(p, DOWNLOAD) + 32.0 * k;
                let b = Rect::new(end + date_w + 30.0 * k, y + 2.0 * k, w, 30.0 * k);
                let inside = ctx.input.hover(&area);
                if kit::button_go(p, ctx, b, DOWNLOAD, true) && inside {
                    requests.push(FrontDoorRequest::OpenUpdate);
                }
                drawn.controls.push((DOWNLOAD.to_owned(), b));
            }
            let mut next = y + (HEADING_H - NOTE_GAP) * k;
            for (first, line) in lines {
                let ly = next + if *first { NOTE_GAP * k } else { 0.0 };
                next = ly + LINE_H * k;
                let row = Rect::new(left, ly, area.w - 40.0 * k, LINE_H * k);
                if row.bottom() < area.y || row.y > area.bottom() {
                    continue;
                }
                if *first {
                    p.text(&body, left, ly, "\u{2022}");
                }
                p.text(&body, left + indent, ly, line);
                // A pad's focus steps down the lines, and the list scrolls with it.
                ctx.stop(&row);
                drawn.texts.push(line.clone());
            }
        }
        p.list.pop_clip();
    }

    /// Wrap the notes to `width`, when they or it changed since they last were.
    fn lay(&mut self, p: &Painter<'_>, style: &TextStyle, view: &ReleaseNotesView, width: f32) {
        #[allow(clippy::float_cmp)]
        let same = self.laid.of.as_ref().is_some_and(|(of, w, k)| {
            std::sync::Arc::ptr_eq(of, &view.releases) && *w == width && *k == p.scale
        });
        if same {
            return;
        }
        self.laid.lines = view
            .releases
            .iter()
            .map(|r| {
                r.notes
                    .iter()
                    .flat_map(|n| {
                        p.wrap(style, n, width)
                            .into_iter()
                            .enumerate()
                            .map(|(i, l)| (i == 0, l))
                    })
                    .collect()
            })
            .collect();
        self.laid.of = Some((std::sync::Arc::clone(&view.releases), width, p.scale));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_day_is_written_out_and_anything_else_is_left_as_it_is() {
        assert_eq!(day("2026-12-24"), "December 24, 2026");
        assert_eq!(day("2026-01-05"), "January 5, 2026");
        for odd in ["", "2026-13-01", "soon", "2026-00-10"] {
            assert_eq!(day(odd), odd);
        }
    }
}
