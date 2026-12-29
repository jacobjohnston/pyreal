//! What every part of the panel draws with: RynthAi's pixel measures at the panel's size, the
//! skin's colours, the pointer, the text waiting to go over the shapes, and the panel's names for
//! its controls and lines (for tests).

use pyreal_ui_kit::art::Family;
use pyreal_ui_kit::draw::{Argb, Rect};
use pyreal_ui_kit::paint::{Painter, TextStyle};
use pyreal_ui_kit::widgets::{paragraphs, tooltip_spaced, Ctx};

use crate::glyphs::{glyph, Glyph};
use crate::icons::{Canvas, Pt};
use crate::theme::Theme;

/// RynthAi's type faces, by its names, as the kit's families and sizes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Face {
    /// Barlow Semi Condensed Bold 13: the RYNTH word.
    NarrowBold13,
    /// The keys' words.
    NarrowBold11,
    /// Labels.
    Narrow11,
    Narrow10,
    Narrow9,
    /// Cascadia Mono 10 and 9: the activity line and the numbers.
    Dash10,
    Dash9,
    /// Source text, for RynthCore's Cascadia Mono 12.
    Code12,
    /// A console's lines.
    Code10,
}

impl Face {
    const fn of(self) -> (Family, f32) {
        match self {
            Self::NarrowBold13 => (Family::Heading, 13.0),
            Self::NarrowBold11 => (Family::Heading, 11.0),
            Self::Narrow11 => (Family::Body, 11.0),
            Self::Narrow10 => (Family::Body, 10.0),
            Self::Narrow9 => (Family::Body, 9.0),
            Self::Dash10 => (Family::Numerals, 10.0),
            Self::Dash9 => (Family::Numerals, 9.0),
            Self::Code12 => (Family::Code, 12.0),
            Self::Code10 => (Family::Code, 10.0),
        }
    }
}

/// A line of text waiting to be drawn over the shapes.
#[derive(Debug, Clone)]
struct Line {
    style: TextStyle,
    x: f32,
    y: f32,
    text: String,
    clip: Option<Rect>,
}

/// The pointer on a control this frame.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Hit {
    pub over: bool,
    pub click: bool,
    pub right: bool,
}

/// What a frame leaves: its controls by name, its lines, and its tooltip.
pub type Finished = (
    Vec<(String, Rect)>,
    Vec<String>,
    Option<(String, Vec<String>)>,
);

/// One frame's drawing state.
#[derive(Debug)]
pub struct Ui<'x, 'p, 'a> {
    pub p: &'x mut Painter<'p>,
    pub ctx: &'x mut Ctx<'a>,
    pub t: Theme,
    /// Screen pixels per RynthAi pixel.
    pub k: f32,
    /// The panel's size, 1 at 100%.
    pub size: f32,
    lines: Vec<Line>,
    tip: Option<(String, Vec<String>)>,
    controls: Vec<(String, Rect)>,
    texts: Vec<String>,
    spans: Vec<(String, Rect)>,
}

impl<'x, 'p, 'a> Ui<'x, 'p, 'a> {
    pub fn new(
        p: &'x mut Painter<'p>,
        ctx: &'x mut Ctx<'a>,
        size: u32,
        custom: Option<&crate::theme::Custom>,
    ) -> Self {
        let t = Theme::of(ctx, custom);
        let size = f32::from(u16::try_from(size.clamp(50, 200)).unwrap_or(100)) / 100.0;
        let k = p.scale * size;
        Self {
            p,
            ctx,
            t,
            k,
            size,
            lines: Vec::new(),
            tip: None,
            controls: Vec::new(),
            texts: Vec::new(),
            spans: Vec::new(),
        }
    }

    /// A frame in the colours `t`, at `size` percent: for a window that has its theme already.
    pub fn with_theme(p: &'x mut Painter<'p>, ctx: &'x mut Ctx<'a>, size: u32, t: Theme) -> Self {
        let size = f32::from(u16::try_from(size.clamp(50, 200)).unwrap_or(100)) / 100.0;
        let k = p.scale * size;
        Self {
            p,
            ctx,
            t,
            k,
            size,
            lines: Vec::new(),
            tip: None,
            controls: Vec::new(),
            texts: Vec::new(),
            spans: Vec::new(),
        }
    }

    /// `v` RynthAi pixels at this size.
    #[must_use]
    pub fn px(&self, v: f32) -> f32 {
        v * self.k
    }

    /// The panel's clock.
    #[must_use]
    pub fn time(&self) -> f64 {
        self.ctx.time
    }

    /// `face` in `colour`, its letters spaced `track` of its size apart.
    #[must_use]
    pub fn style(&self, face: Face, colour: Argb, track: f32) -> TextStyle {
        let (family, points) = face.of();
        let points = points * self.size;
        TextStyle::new(family, points, self.t.text_colour(self.p.art, colour))
            .tracking(track * points)
            .as_is(self.t.as_is)
    }

    /// `r` filled with `colour`, in the theme's way (recoloured to the scheme, or as it is).
    pub fn fill(&mut self, r: Rect, colour: Argb) {
        if self.t.fills_as_is(colour) {
            self.p.fill_as_is(r, colour);
        } else {
            self.p.fill(r, colour);
        }
    }

    /// How wide `text` is in `style`, in screen pixels.
    #[must_use]
    pub fn measure(&self, style: &TextStyle, text: &str) -> f32 {
        self.p.measure(style, text)
    }

    /// `text` at `x`, its letters centred down the band from `y`, `h` tall; its width.
    pub fn text(&mut self, style: TextStyle, x: f32, y: f32, h: f32, text: &str) -> f32 {
        let top = self.p.text_top(&style, y, h);
        self.lines.push(Line {
            style,
            x: x.round(),
            y: top,
            text: text.to_owned(),
            clip: None,
        });
        self.texts.push(text.to_owned());
        let w = self.p.measure(&style, text);
        self.spans
            .push((text.to_owned(), Rect::new(x.round(), y, w, h)));
        w
    }

    /// [`Self::text`] cut to `clip`.
    pub fn text_clipped(
        &mut self,
        style: TextStyle,
        x: f32,
        y: f32,
        h: f32,
        text: &str,
        clip: Rect,
    ) {
        self.text(style, x, y, h, text);
        if let Some(l) = self.lines.last_mut() {
            l.clip = Some(clip);
        }
    }

    /// The text queued so far and its colour, for tests.
    #[cfg(test)]
    pub(crate) fn queued(&self) -> Vec<(String, Argb)> {
        self.lines
            .iter()
            .map(|l| (l.text.clone(), l.style.colour))
            .collect()
    }

    /// The text queued so far, drawn now (over the shapes drawn before it).
    pub fn flush_text(&mut self) {
        for l in std::mem::take(&mut self.lines) {
            if let Some(c) = l.clip {
                self.p.list.push_clip(c);
            }
            self.p.text(&l.style, l.x, l.y, &l.text);
            if l.clip.is_some() {
                self.p.list.pop_clip();
            }
        }
    }

    /// The pointer on the control `name` over `r`: over it, a left click, a right click. A
    /// control with `usable` false is offered to the pad's focus but takes no click.
    pub fn hit(&mut self, name: &str, r: Rect, usable: bool) -> Hit {
        self.controls.push((name.to_owned(), r));
        if !usable {
            self.ctx.stop(&r);
            return Hit {
                over: self.ctx.over_quiet(&r),
                ..Hit::default()
            };
        }
        let over = self.ctx.over(&r);
        let click = over && self.ctx.input.clicked(&r);
        let right = over && self.ctx.input.right_clicked(&r);
        Hit { over, click, right }
    }

    /// Notes a control the kit's own widget draws and handles, for tests.
    pub fn note(&mut self, name: &str, r: Rect) {
        self.controls.push((name.to_owned(), r));
    }

    /// Forget the tooltip asked for so far: an open popup's own are the only ones shown.
    pub fn clear_tip(&mut self) {
        self.tip = None;
    }

    /// The tooltip for this frame: the first asked for wins. A line holding `\n` is text written
    /// for a fixed-width box, shown as its [`paragraphs`], set apart as [`tooltip_spaced`] says.
    pub fn tip(&mut self, title: &str, lines: &[&str]) {
        if self.tip.is_none() {
            self.tip = Some((
                title.to_owned(),
                tooltip_spaced(
                    self.p,
                    lines
                        .iter()
                        .flat_map(|l| {
                            if l.contains('\n') {
                                paragraphs(l)
                            } else {
                                vec![(*l).to_owned()]
                            }
                        })
                        .collect(),
                ),
            ));
        }
    }

    /// The tooltip asked for so far this frame.
    #[must_use]
    pub const fn tooltip(&self) -> Option<&(String, Vec<String>)> {
        self.tip.as_ref()
    }

    /// A tooltip whose text RynthAi gives as lines joined by `\n`: its first line the title, the
    /// rest its [`paragraphs`], set apart as [`tooltip_spaced`] says.
    pub fn tip_text(&mut self, text: &str) {
        let (title, rest) = text.split_once('\n').unwrap_or((text, ""));
        if self.tip.is_none() {
            self.tip = Some((title.to_owned(), tooltip_spaced(self.p, paragraphs(rest))));
        }
    }

    /// Each line so far and where it lies: its width along its band, for tests.
    pub fn take_spans(&mut self) -> Vec<(String, Rect)> {
        std::mem::take(&mut self.spans)
    }

    /// The controls, the lines and the tooltip of the frame.
    pub fn finish(self) -> Finished {
        (self.controls, self.texts, self.tip)
    }

    /// A small line icon centred in the box at `min` of `size`, `px` RynthAi pixels across.
    pub fn glyph(&self, c: &mut Canvas, g: Glyph, min: Pt, size: Pt, px: f32, colour: Argb) {
        glyph(c, g, min, size, self.px(px), colour);
    }
}

/// A rectangle from two points.
#[must_use]
pub fn rect(min: Pt, max: Pt) -> Rect {
    Rect::new(min.0, min.1, max.0 - min.0, max.1 - min.1)
}
