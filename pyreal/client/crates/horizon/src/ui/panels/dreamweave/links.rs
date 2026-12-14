//! Places written in DreamWeave's text (`12.3N, 45.6E`), drawn as links that set the waypoint
//! there, as a place in a chat line does.

use super::DreamWeave;
use crate::draw::Rect;
use crate::ui::kit::Ctx;
use crate::ui::paint::{Painter, TextStyle};
use crate::ui::Outcome;
use pyreal_client_model::cmd::waypoint::find_places;

/// A link's colour, and its colour under the pointer: the chat's.
pub const LINK: u32 = 0xFFB0_D8FF;
pub const LINK_LIT: u32 = 0xFFFF_F0B0;

/// A place link's tooltip title.
pub const SET_WAYPOINT: &str = "Set Waypoint";

/// `text` broken into lines no wider than `w` at spaces, never inside a place.
#[must_use]
pub fn wrap(p: &Painter<'_>, style: &TextStyle, text: &str, w: f32) -> Vec<String> {
    let mut lines = Vec::new();
    for para in text.split('\n') {
        // The words, a place kept as one.
        let places = find_places(para);
        let mut words: Vec<String> = vec![String::new()];
        for (i, c) in para.chars().enumerate() {
            if c == ' ' && !places.iter().any(|(s, _)| s.start < i && i < s.end) {
                words.push(String::new());
            } else if let Some(last) = words.last_mut() {
                last.push(c);
            }
        }
        let mut line = String::new();
        for word in words {
            let candidate = if line.is_empty() {
                word.clone()
            } else {
                format!("{line} {word}")
            };
            if p.measure(style, &candidate) <= w {
                line = candidate;
                continue;
            }
            if !line.is_empty() {
                lines.push(std::mem::take(&mut line));
            }
            if p.measure(style, &word) <= w {
                line = word;
                continue;
            }
            let mut pieces = p.wrap(style, &word, w);
            line = pieces.pop().unwrap_or_default();
            lines.extend(pieces);
        }
        lines.push(line);
    }
    lines
}

impl DreamWeave {
    /// One line of `text` at `x`, `y` in a row `line_h` tall, each place in it a link that sets
    /// the waypoint there.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn linked_line(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        style: &TextStyle,
        x: f32,
        y: f32,
        line_h: f32,
        text: &str,
        out: &mut Outcome,
    ) {
        let places = find_places(text);
        if places.is_empty() {
            p.text(style, x, y, text);
            return;
        }
        let k = p.scale;
        // The underline sits where the chat's does: under the text's own line.
        let under = y + p.line_height(style) - 2.0 * k;
        let chars: Vec<char> = text.chars().collect();
        let (mut x, mut at) = (x, 0);
        for (span, (ns, ew)) in places {
            let plain: String = chars[at..span.start].iter().collect();
            p.text(style, x, y, &plain);
            x += p.measure(style, &plain);
            let place: String = chars[span.clone()].iter().collect();
            let w = p.measure(style, &place);
            let r = Rect::new(x, y, w, line_h);
            let over = ctx.over(&r);
            let lit = if over { LINK_LIT } else { LINK };
            p.text(&style.colour(lit), x, y, &place);
            p.fill(Rect::new(x, under, w, k.max(1.0)), lit);
            if over {
                self.tip = Some((
                    SET_WAYPOINT.to_owned(),
                    vec![format!("Click to set the waypoint at {place}.")],
                ));
                if ctx.input.clicked(&r) {
                    out.waypoint_to = Some((ns, ew));
                }
            }
            self.links.push((place, r));
            x += w;
            at = span.end;
        }
        let rest: String = chars[at..].iter().collect();
        p.text(style, x, y, &rest);
    }

    /// `text` wrapped to `w` from `x`, `y`, a line every `line_h`, each place in it a link. How
    /// many lines it took.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn linked_text(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        style: &TextStyle,
        x: f32,
        y: f32,
        w: f32,
        line_h: f32,
        text: &str,
        out: &mut Outcome,
    ) -> usize {
        let lines = wrap(p, style, text, w);
        for (i, line) in lines.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            self.linked_line(p, ctx, style, x, y + line_h * i as f32, line_h, line, out);
        }
        lines.len()
    }
}
