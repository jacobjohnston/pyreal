//! The kit's widgets, drawn from a skin's pieces where it has them and plainly where it has not:
//! windows, buttons, tabs, icon slots, gauges, check boxes, sliders, steppers, dropdowns,
//! scrolling areas, text boxes and tooltips. Each answers the pointer and notes itself for the
//! pad's focus ([`crate::nav`]) as it draws.

use crate::art::{Family, Sprite};
use crate::colours::Colours;
use crate::draw::{Argb, Rect, WHITE};
use crate::input::InputFrame;
use crate::paint::{Align, Painter, TextStyle};

/// The per-frame context every widget is drawn with.
#[derive(Debug)]
pub struct Ctx<'a> {
    /// Seconds since the interface came up.
    pub time: f64,
    /// Seconds since the last frame.
    pub dt: f64,
    pub input: &'a mut InputFrame,
    pub colours: &'a Colours,
    /// Set when the pointer is over any widget this frame.
    pub hot: bool,
}

impl Ctx<'_> {
    /// Note that the pointer is over `r`, if it is, and say so, without offering `r` to the pad's
    /// focus: a scrollbar, a label beside its box, a close button the pad's cancel stands for.
    pub fn over_quiet(&mut self, r: &Rect) -> bool {
        let over = self.input.hover(r);
        if over {
            self.hot = true;
        }
        over
    }

    /// Offer `r` to the pad's focus without answering the pointer: a control shown disabled,
    /// which the focus can still rest on (so moving it does not jump past controls as they
    /// enable and disable) though it does nothing.
    pub fn stop(&mut self, r: &Rect) {
        let input = &mut *self.input;
        input
            .nav
            .note(*r, crate::nav::Kind::Plain, &input.occluders);
    }

    /// Note that the pointer is over `r`, if it is, and say so; and offer `r` to the pad's focus.
    pub fn over(&mut self, r: &Rect) -> bool {
        let input = &mut *self.input;
        input
            .nav
            .note(*r, crate::nav::Kind::Plain, &input.occluders);
        let over = self.input.hover(r);
        if over {
            self.hot = true;
        }
        over
    }

    /// Ask for a tooltip near the pointer, drawn once everything else is ([`asked_tooltip`]):
    /// what a control under it shows, whatever clip it is drawn in. The last asked for shows.
    pub fn tip(&mut self, title: impl Into<String>, lines: Vec<String>) {
        self.input.tip = Some((title.into(), lines));
    }
}

/// How much of the window behind the frame shows through the interface's own window fill.
const OWN_FILL_ALPHA: f32 = 0.8;

/// The scale a panel inside a window draws a frame handed over whole at, against a window's:
/// slimmer bars and smaller plates, so a panel within a window does not weigh as much as the
/// window.
const PANEL_FRAME: f32 = 0.7;

/// The height of a window's title bar, in layout units: one measure for every window, at every
/// scale. The bar is where the window is dragged by, and its close button sits at its end.
pub const TITLE_BAR: f32 = 26.0;

/// How far below a window's top its contents start, in layout units: clear of its title bar.
pub const BODY_TOP: f32 = TITLE_BAR + 6.0;

/// The size of a window's title, in points.
pub const TITLE_POINTS: f32 = 18.0;

/// The style of a window's title.
#[must_use]
pub fn title_style(colours: &Colours) -> TextStyle {
    TextStyle::new(Family::Heading, TITLE_POINTS, colours.heading()).edge(0xFF00_0000)
}

/// The scale the skin's own frame is drawn at, against the layout's: the one that makes its
/// title bar [`TITLE_BAR`] tall. A panel's frame, with no title, is drawn at the same scale. A
/// frame handed over whole is drawn at the layout's scale.
#[must_use]
pub fn frame_scale(p: &Painter<'_>) -> f32 {
    p.art
        .piece_size("window.tl")
        .filter(|(_, h)| *h > 0.0)
        .map_or(1.0, |(_, h)| TITLE_BAR / h)
}

/// The scale a panel's frame, with no title, is drawn at against the layout's: a window's
/// ([`frame_scale`]) for the skin's own pieces, slimmer ([`PANEL_FRAME`]) for pieces handed over
/// whole.
fn panel_frame_scale(p: &Painter<'_>) -> f32 {
    if p.art.piece_size("window.tl").is_some() {
        frame_scale(p)
    } else {
        PANEL_FRAME
    }
}

/// A window background of the interface's own art over `r`: the fill, partly clear, under the
/// frame; with the title bar along its top when `titled`. Whether the pieces were there.
fn own_panel(p: &mut Painter<'_>, r: Rect, alpha: f32, titled: bool, grounds: u32) -> bool {
    if !p.art.has_piece(if titled {
        "window.tl"
    } else {
        "window.plain.tl"
    }) {
        return false;
    }
    let scale = p.scale;
    p.scale *= if titled {
        frame_scale(p)
    } else {
        panel_frame_scale(p)
    };
    let drawn = own_panel_at(p, r, alpha, titled, grounds);
    p.scale = scale;
    drawn
}

fn own_panel_at(p: &mut Painter<'_>, r: Rect, alpha: f32, titled: bool, grounds: u32) -> bool {
    let k = p.scale;
    let inset = p
        .art
        .piece_value(if titled {
            "window.fill_inset"
        } else {
            "window.plain_fill_inset"
        })
        .filter(|v| v.len() == 4)
        .unwrap_or_else(|| vec![0.0; 4]);
    if let Some(fill) = p.piece("window.fill") {
        let body = Rect::new(
            r.x + inset[0] * k,
            r.y + inset[1] * k,
            r.w - (inset[0] + inset[2]) * k,
            r.h - (inset[1] + inset[3]) * k,
        );
        p.backdrop(body);
        for _ in 0..grounds {
            p.tiled(
                &fill,
                body,
                k,
                crate::draw::with_alpha(WHITE, alpha * OWN_FILL_ALPHA),
            );
        }
    }
    p.frame(
        "window",
        if titled { "" } else { "plain." },
        r,
        crate::draw::with_alpha(WHITE, alpha),
    )
}

/// How far content inside a [`panel`] keeps from its edges, in screen pixels (left, top, right,
/// bottom): clear of the own frame's corner plates when it is drawn, else a small margin.
#[must_use]
pub fn panel_inset(p: &Painter<'_>) -> (f32, f32, f32, f32) {
    let k = p.scale;
    match p.art.piece_value("window.body").filter(|v| v.len() == 4) {
        Some(v) => {
            let k = k * panel_frame_scale(p);
            (v[0] * k, v[3] * k, v[2] * k, v[3] * k)
        }
        None => (10.0 * k, 8.0 * k, 10.0 * k, 8.0 * k),
    }
}

/// How far a [`panel`]'s frame reaches in from its edges, in screen pixels (left, top, right,
/// bottom): what a bar holding a row of buttons must add round them so they clear the frame.
#[must_use]
pub fn panel_rim(p: &Painter<'_>) -> (f32, f32, f32, f32) {
    let line = 1.0_f32.max(p.scale.floor());
    if p.art.has_piece("plate.fill") && p.art.has_piece("plate.rule") {
        return (line, line, line, line);
    }
    if p.art.has_piece("window.plain.tl") {
        let k = p.scale * panel_frame_scale(p);
        if let Some(v) = p
            .art
            .piece_value("window.plain_fill_inset")
            .filter(|v| v.len() == 4)
        {
            return (v[0] * k, v[1] * k, v[2] * k, v[3] * k);
        }
        return (0.0, 0.0, 0.0, 0.0);
    }
    if p.art.palette().panel_border >> 24 == 0 {
        return (0.0, 0.0, 0.0, 0.0);
    }
    (line, line, line, line)
}

/// The skin's plate over `r`, when it has one: its ground (`plate.fill`) repeated over it and its
/// rule (`plate.rule`) a pixel wide round it, as the game's tooltips and plain boxes are. Whether
/// the pieces were there.
fn own_plate(p: &mut Painter<'_>, r: Rect, alpha: f32, grounds: u32) -> bool {
    let (Some(fill), Some(rule)) = (p.piece("plate.fill"), p.piece("plate.rule")) else {
        return false;
    };
    let tint = crate::draw::with_alpha(WHITE, alpha);
    p.backdrop(r);
    for _ in 0..grounds {
        p.tiled(&fill, r, 1.0, tint);
    }
    let line = 1.0_f32.max(p.scale.floor());
    for edge in [
        Rect::new(r.x, r.y, r.w, line),
        Rect::new(r.x, r.bottom() - line, r.w, line),
        Rect::new(r.x, r.y, line, r.h),
        Rect::new(r.right() - line, r.y, line, r.h),
    ] {
        p.sprite(&rule, edge, tint);
    }
    true
}

/// A plain ground over `r`, as a tooltip's: dark, a fine bronze rule round it; a panel without
/// the own art.
pub fn plain_ground(p: &mut Painter<'_>, r: Rect) {
    p.surface();
    if own_plate(p, r, 1.0, 1) {
        return;
    }
    if p.art.has_piece("window.tl") {
        rimmed_ground(p, r);
    } else {
        panel(p, r, 0.97);
    }
}

/// The scale a HUD card's frame is drawn at against a panel's: the same gilt bars and corner
/// plates, slimmer, so a card on the HUD weighs less than a window.
const CARD_FRAME: f32 = 0.7;

/// How much of the panel's own fill a HUD card lays over its dark ground.
const CARD_FILL_ALPHA: f32 = 0.55;

/// A HUD card over `r` (a tracker, a list of effects): the skin's panel fill, lighter, over a dark
/// ground, in its untitled frame drawn slimmer; without the own frame, a [`plain_ground`].
pub fn card(p: &mut Painter<'_>, r: Rect) {
    if !p.art.has_piece("window.plain.tl") {
        plain_ground(p, r);
        return;
    }
    p.surface();
    let k = p.scale * panel_frame_scale(p);
    let (l, t, rr, b) = card_rim(p);
    let body = Rect::new(r.x + l, r.y + t, r.w - l - rr, r.h - t - b);
    p.backdrop(body);
    p.fill(body, 0xD812_161C);
    if let Some(fill) = p.piece("window.fill") {
        p.tiled(
            &fill,
            body,
            k,
            crate::draw::with_alpha(WHITE, CARD_FILL_ALPHA),
        );
    }
    let scale = p.scale;
    p.scale = k * CARD_FRAME;
    p.frame("window", "plain.", r, WHITE);
    p.scale = scale;
}

/// How far a [`card`]'s frame reaches in from its edges, in screen pixels (left, top, right,
/// bottom): content clear of it is clear of the gilt bars.
#[must_use]
pub fn card_rim(p: &Painter<'_>) -> (f32, f32, f32, f32) {
    if !p.art.has_piece("window.plain.tl") {
        let line = 1.0_f32.max(p.scale.floor());
        return (line, line, line, line);
    }
    let f = p.scale * panel_frame_scale(p) * CARD_FRAME;
    p.art
        .piece_value("window.plain_fill_inset")
        .filter(|v| v.len() == 4)
        .map_or((0.0, 0.0, 0.0, 0.0), |v| {
            (v[0] * f, v[1] * f, v[2] * f, v[3] * f)
        })
}

/// The own art's plain ground over `r`: dark, a fine bronze rim and a shadow inside it.
fn rimmed_ground(p: &mut Painter<'_>, r: Rect) {
    let line = 1.0_f32.max(p.scale);
    p.backdrop(r);
    p.fill(r, 0xEC12_161C);
    p.outline(r, line, 0xC0A0_7C48);
    p.outline(r.inset(line), line, 0x6000_0000);
}

/// A sunken ground over `r` for what a window holds in a box of its own (a list, a picture): the
/// skin's plate where it has one; where the skin's own untitled frame is too heavy for a box inside
/// a window, the plain ground of its tooltips; else plainly. What stands [`well_rim`] in from its
/// edges is clear of its rim.
pub fn well(p: &mut Painter<'_>, r: Rect) {
    if own_plate(p, r, 1.0, 1) {
        return;
    }
    if p.art.has_piece("window.plain.tl") {
        rimmed_ground(p, r);
    } else {
        panel(p, r, 1.0);
    }
}

/// How far in from a [`well`]'s edges its rim reaches, in layout units at a scale of one or more.
pub const WELL_RIM: f32 = 2.0;

/// How far in from a [`well`]'s edges its rim reaches at the painter's scale, in screen pixels:
/// never less than two, as its lines are never thinner than a pixel.
#[must_use]
pub fn well_rim(p: &Painter<'_>) -> f32 {
    WELL_RIM * 1.0_f32.max(p.scale)
}

/// The part of a [`figure_ground`] over `r` inside its frame's bars, where a figure standing on
/// it is seen.
#[must_use]
pub fn figure_inside(p: &Painter<'_>, r: Rect) -> Rect {
    let k = p.scale;
    let inset = if p.art.has_piece("window.tl") {
        p.art
            .piece_value("window.plain_fill_inset")
            .filter(|v| v.len() == 4)
            .map_or_else(
                || vec![0.0; 4],
                |v| v.iter().map(|d| d * k * panel_frame_scale(p)).collect(),
            )
    } else {
        vec![1.0_f32.max(k); 4]
    };
    Rect::new(
        r.x + inset[0],
        r.y + inset[1],
        r.w - inset[0] - inset[2],
        r.h - inset[1] - inset[3],
    )
}

/// A ground for a figure to stand on over `r`: a grey that darkens downward, in a panel's own
/// frame (a fine bronze rule without the own art).
pub fn figure_ground(p: &mut Painter<'_>, r: Rect) {
    const TOP: (f32, f32, f32) = (92.0, 96.0, 102.0);
    const BOTTOM: (f32, f32, f32) = (24.0, 26.0, 30.0);
    let k = p.scale;
    let own = p.art.has_piece("window.tl");
    // Halfway under the frame's bars, so no gap shows between the grey and the frame.
    let inset = if own {
        p.art
            .piece_value("window.plain_fill_inset")
            .filter(|v| v.len() == 4)
            .map_or_else(|| vec![0.0; 4], |v| v.iter().map(|d| d * 0.5).collect())
    } else {
        vec![0.0; 4]
    };
    let f = k * panel_frame_scale(p);
    let inner = Rect::new(
        r.x + inset[0] * f,
        r.y + inset[1] * f,
        r.w - (inset[0] + inset[2]) * f,
        r.h - (inset[1] + inset[3]) * f,
    );
    // Bands two pixels tall: smooth enough at any scale, few enough to cost nothing.
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss
    )]
    let bands = ((inner.h / 2.0).ceil().max(1.0) as u32).min(512);
    #[allow(clippy::cast_precision_loss)]
    let band_h = inner.h / bands as f32;
    let channel = |a: f32, b: f32, t: f32| -> u32 {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let v = (a + (b - a) * t).round().clamp(0.0, 255.0) as u32;
        v
    };
    for i in 0..bands {
        #[allow(clippy::cast_precision_loss)]
        let t = (i as f32 + 0.5) / bands as f32;
        // Eased, so the light holds through the upper half where the face is.
        let t = t * t;
        let colour = 0xFF00_0000
            | (channel(TOP.0, BOTTOM.0, t) << 16)
            | (channel(TOP.1, BOTTOM.1, t) << 8)
            | channel(TOP.2, BOTTOM.2, t);
        #[allow(clippy::cast_precision_loss)]
        let y = inner.y + i as f32 * band_h;
        // The last band ends on the ground's edge; the others reach a hair under the next.
        let h = if i + 1 == bands {
            inner.bottom() - y
        } else {
            band_h + 0.5
        };
        p.fill(Rect::new(inner.x, y, inner.w, h), colour);
    }
    if own {
        let scale = p.scale;
        p.scale *= panel_frame_scale(p);
        p.frame("window", "plain.", r, WHITE);
        p.scale = scale;
    } else {
        p.outline(r, 1.0_f32.max(k), 0xC0A0_7C48);
    }
}

/// A plain window background over `r`, no title: the skin's plate where it has one, else its
/// untitled frame, else plainly.
pub fn panel(p: &mut Painter<'_>, r: Rect, alpha: f32) {
    grounded_panel(p, r, alpha, 1);
}

/// A [`panel`] with its ground laid `grounds` times over, so less shows through it.
pub fn grounded_panel(p: &mut Painter<'_>, r: Rect, alpha: f32, grounds: u32) {
    if own_plate(p, r, alpha, grounds) || own_panel(p, r, alpha, false, grounds) {
        return;
    }
    let pal = *p.art.palette();
    p.backdrop(r);
    for _ in 0..grounds {
        p.fill(r, crate::draw::with_alpha(pal.panel, alpha));
    }
    if pal.panel_border >> 24 != 0 {
        let line = 1.0_f32.max(p.scale.floor());
        p.outline(r, line, crate::draw::with_alpha(pal.panel_border, alpha));
    }
}

/// A window that moves when its title bar is dragged.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct WindowState {
    pub open: bool,
    /// Top-left, in screen pixels; `None` until first placed.
    pub pos: Option<(f32, f32)>,
    /// Where in the title bar the drag took hold.
    pub grab: Option<(f32, f32)>,
    /// Seconds since it was opened, for the opening fade.
    pub opened_at: f64,
    /// A window closed by its own buttons (a notice), with no close button on its frame.
    pub no_close: bool,
    /// A window with a minimize pip on its frame, beside its close button.
    pub minimize: bool,
    /// The window is rolled up to its title bar: its minimize pip shows it whole again.
    pub minimized: bool,
    /// A window with a Pop Out pip on its frame, left of its close button (and of its minimize
    /// pip): it can be put in a window of the desktop's.
    pub pop_out: bool,
    /// The window is popped out: its Pop Out pip shows an arrow coming in, and docks it.
    pub popped: bool,
}

/// What a window's frame reports.
#[derive(Debug, Clone, Copy)]
pub struct WindowOut {
    /// The space inside the frame, below the title bar.
    pub body: Rect,
    /// The whole window.
    pub rect: Rect,
    pub closed: bool,
    /// Its minimize pip was pressed: the window is to be rolled up, or, rolled up, shown whole.
    pub minimize: bool,
    /// Its Pop Out pip was pressed.
    pub pop_out: bool,
    /// Where its Pop Out pip takes a press, if it has one.
    pub pop_out_at: Option<Rect>,
}

/// The size of the window whose body is `body` (both in layout units): the frame's insets round
/// it, the skin's own where it has its frame, else its palette's.
#[must_use]
pub fn window_size_for(p: &Painter<'_>, body: (f32, f32)) -> (f32, f32) {
    let inset = window_body_inset(p);
    (body.0 + inset[0] + inset[2], body.1 + inset[1] + inset[3])
}

/// The height of a window rolled up to its title bar, in layout units ([`WindowState::minimized`]):
/// the skin's own frame's top edge alone where that edge holds the whole title bar, else the bar
/// with the frame's bottom edge right under it; for a plain window, its title bar.
#[must_use]
pub fn window_rolled_height(p: &Painter<'_>) -> f32 {
    rolled_frame(p).0
}

/// A window rolled up to its title bar ([`window_rolled_height`]): its height in layout units, and
/// whether it is the skin's own frame's top edge alone.
fn rolled_frame(p: &Painter<'_>) -> (f32, bool) {
    let f = frame_scale(p);
    let foot = p
        .art
        .piece_value("window.band")
        .filter(|v| v.len() == 2 && p.art.has_piece("window.tl"))
        .map(|v| v[1] * f);
    let edge = |name: &str| p.piece(name).map_or(0.0, |s| s.h * f);
    match foot {
        Some(foot) if edge("window.tl") >= foot => (edge("window.tl"), true),
        Some(foot) => (foot + edge("window.bl"), false),
        None => (p.art.palette().header, false),
    }
}

/// The own frame's top edge alone over `r`: its corners at their own size and its edge repeated
/// between them, a window rolled up to the title bar the edge holds. Whether the pieces were there.
fn own_title_bar(p: &mut Painter<'_>, r: Rect) -> bool {
    let scale = p.scale;
    p.scale *= frame_scale(p);
    let drawn = own_title_bar_at(p, r);
    p.scale = scale;
    drawn
}

fn own_title_bar_at(p: &mut Painter<'_>, r: Rect) -> bool {
    let (Some(tl), Some(top), Some(tr)) = (
        p.piece("window.tl"),
        p.piece("window.top"),
        p.piece("window.tr"),
    ) else {
        return false;
    };
    let k = p.scale;
    // As the whole frame's top: the left corner takes up to half the width, the right what it
    // leaves, each keeping the part of it at the frame's own corner.
    let lw = (tl.w * k).min((r.w / 2.0).floor());
    let rw = (tr.w * k).min(r.w - lw);
    let tall = |s: &Sprite| (s.h * k).min(r.h);
    p.tiled(
        &top,
        Rect::new(r.x + lw, r.y, r.w - lw - rw, tall(&top)),
        k,
        WHITE,
    );
    p.sprite(
        &tl.sub(0.0, 0.0, lw / k, tall(&tl) / k),
        Rect::new(r.x, r.y, lw, tall(&tl)),
        WHITE,
    );
    p.sprite(
        &tr.sub(tr.w - rw / k, 0.0, rw / k, tall(&tr) / k),
        Rect::new(r.right() - rw, r.y, rw, tall(&tr)),
        WHITE,
    );
    true
}

/// How far a window's body keeps from its edges (left, top, right, bottom), in layout units: the
/// skin's own frame's where it has one, its contents below the one title bar every window keeps
/// ([`BODY_TOP`]); a frame handed over whole's own; else its palette's.
#[must_use]
pub fn window_body_inset(p: &Painter<'_>) -> [f32; 4] {
    let frame = p
        .art
        .piece_value("window.body")
        .filter(|v| v.len() == 4 && p.art.has_piece("window.tl"))
        .and_then(|v| <[f32; 4]>::try_from(v).ok());
    match frame {
        Some(v) if p.art.piece_size("window.tl").is_some() => {
            let f = frame_scale(p);
            [v[0] * f, BODY_TOP, v[2] * f, v[3] * f]
        }
        Some(v) => v,
        None => p.art.palette().body_inset,
    }
}

/// Draw a window's frame: the background, the title in the heading font, the hairline, the close
/// button and, where the state asks for one, the minimize pip beside it; drag it by its title bar.
/// `size` is in layout units.
pub fn window(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    state: &mut WindowState,
    title: &str,
    size: (f32, f32),
    default_pos: (f32, f32),
) -> WindowOut {
    p.surface();
    let k = p.scale;
    let pal = *p.art.palette();
    let (w, h) = (size.0 * k, size.1 * k);
    let (mut x, mut y) = state.pos.unwrap_or(default_pos);
    let header = Rect::new(x, y, w, pal.header * k);
    // Drag by the title bar.
    if let Some((gx, gy)) = state.grab {
        if ctx.input.down[0] {
            x = ctx.input.mouse.0 - gx;
            y = ctx.input.mouse.1 - gy;
            x = x.clamp(-w + 60.0, p.screen.0 - 60.0);
            y = y.clamp(0.0, p.screen.1 - 30.0);
            ctx.input.captured = true;
        } else {
            state.grab = None;
        }
    }
    // Whatever the scale, the window stays on the screen.
    if w < p.screen.0 {
        x = x.clamp(0.0, p.screen.0 - w);
    } else {
        x = 0.0;
    }
    if h < p.screen.1 {
        y = y.clamp(0.0, p.screen.1 - h);
    } else {
        y = 0.0;
    }
    state.pos = Some((x, y));
    let rect = Rect::new(x, y, w, h);
    ctx.input
        .nav
        .layer(rect, title, crate::nav::PanelKind::Window);
    let own = p.art.has_piece("window.tl");
    // The own frame is drawn at the scale that makes its title bar the measure every window
    // keeps to.
    let f = k * frame_scale(p);
    // The own frame's title bar: the band its title and close button are centred on, and the
    // close button's place, from the window's right edge.
    let band = p
        .art
        .piece_value("window.band")
        .filter(|v| v.len() == 2 && own)
        .map(|v| (v[0] * f, v[1] * f));
    let plate = p
        .art
        .piece_value("window.plate_tr")
        .filter(|v| v.len() == 3 && own);
    // Where the close button takes a press, and the button drawn there at its own size.
    let (close, button) = match (
        band,
        p.art
            .piece_value("window.close")
            .filter(|v| v.len() == 2 || v.len() == 3),
    ) {
        // Over the top-right corner plate, centered on it, inside the window: the whole plate
        // takes the press.
        (Some(_), _) if plate.is_some() => {
            let v = plate.unwrap_or_default();
            let s = v[2] * f;
            let at = Rect::new(
                rect.right() - (v[0] * f + s / 2.0).max(s),
                y + (v[1] * f - s / 2.0).max(0.0),
                s,
                s,
            );
            let (cx, cy) = (at.x + s / 2.0, at.y + s / 2.0);
            let b = p
                .art
                .piece_size("window.close.normal")
                .map_or(s, |(bw, _)| (bw * f).min(s));
            (at, Rect::new(cx - b / 2.0, cy - b / 2.0, b, b))
        }
        // From the window's right edge, its height, and its width where it is not square.
        (Some((b0, b1)), Some(c)) => {
            let r = Rect::new(
                rect.right() - c[0] * f,
                y + (b0 + b1 - c[1] * f) / 2.0,
                c.get(2).copied().unwrap_or(c[1]) * f,
                c[1] * f,
            );
            (r, r)
        }
        _ if pal.close_box => {
            let s = pal.close_side * k;
            let r = Rect::new(
                rect.right() - s - (pal.header * k - s) / 2.0,
                y + (pal.header * k - s) / 2.0,
                s,
                s,
            );
            (r, r)
        }
        _ => {
            let r = Rect::new(
                rect.right() - (pal.header + 2.0) * k,
                y + 2.0 * k,
                (pal.header - 4.0) * k,
                (pal.header - 4.0) * k,
            );
            (r, r)
        }
    };
    // The opening fade and scale-up.
    let age = (ctx.time - state.opened_at).max(0.0);
    let t = crate::narrow((age / 0.12).min(1.0));
    let fade_before = p.fade;
    p.fade *= t;
    let grow = 0.95 + 0.05 * t;
    let shown = Rect::new(
        rect.x + rect.w * (1.0 - grow) / 2.0,
        rect.y + rect.h * (1.0 - grow) / 2.0,
        rect.w * grow,
        rect.h * grow,
    );
    // Rolled up, a frame whose top edge holds the whole title bar is that edge alone.
    let bar_alone = state.minimize && state.minimized && rolled_frame(p).1;
    let own = own
        && if bar_alone {
            own_title_bar(p, shown)
        } else {
            own_panel(p, shown, 1.0, true, 1)
        };
    if !own {
        panel(p, shown, 1.0);
    }
    let title_plate = p
        .art
        .piece_value("window.title")
        .filter(|v| v.len() == 2 && own && p.art.has_piece("window.title.mid"));
    // The title's style: the skin's own, but on the own title bar with no plate.
    let heading = if title_plate.is_none() && own && band.is_some() {
        title_style(ctx.colours)
    } else {
        TextStyle::new(Family::Heading, pal.title_points, pal.title).edge(pal.edge)
    };
    if let (Some(v), Some((b0, b1))) = (&title_plate, band) {
        // A title plate along the band, from the frame's left edge to the close box, the title
        // centred on it in the skin's own title style.
        let plate = Rect::new(
            shown.x + v[0] * k,
            shown.y + b0,
            shown.w - (v[0] + v[1]) * k,
            b1 - b0,
        );
        p.halves("window.title", plate, WHITE);
        let room = plate.w - 8.0 * k;
        let shown_title = p.fit(&heading, title, room);
        p.text_in(&heading, plate, Align::Centre, &shown_title);
    } else if let (true, Some((b0, b1))) = (own, band) {
        // The own title bar carries its ornament at its ends: the title is centred on the bar's
        // band, between them.
        p.text_in(
            &heading,
            Rect::new(x, y + b0, w, b1 - b0),
            Align::Centre,
            title,
        );
    } else {
        if pal.title_strip >> 24 != 0 {
            let line = 1.0_f32.max(k.floor());
            p.fill(
                Rect::new(
                    shown.x + line,
                    shown.y + line,
                    shown.w - 2.0 * line,
                    pal.header * k - line,
                ),
                pal.title_strip,
            );
        }
        if pal.title_centred {
            p.text_in(
                &heading,
                Rect::new(
                    x + pal.title_at.0 * k,
                    y,
                    w - pal.title_at.0 * k,
                    pal.header * k,
                ),
                Align::Left,
                title,
            );
        } else {
            p.text(
                &heading,
                (x + pal.title_at.0 * k).round(),
                (y + pal.title_at.1 * k).round(),
                title,
            );
        }
    }
    let mut closed = false;
    let own_close = if own && state.no_close {
        Some(false)
    } else if own {
        let over = ctx.over_quiet(&close);
        let state = if over && ctx.input.down[0] {
            "pressed"
        } else if over {
            "hover"
        } else {
            "normal"
        };
        p.piece(&format!("window.close.{state}")).map(|b| {
            p.sprite(&b, button, WHITE);
            over
        })
    } else if pal.close_box && !state.no_close {
        // The palette's own close box: a small plain button with a cross.
        let over = ctx.over_quiet(&close);
        plain_face(p, close, &pal, over && ctx.input.down[0], over);
        let style = TextStyle::new(Family::Body, 13.0, pal.label).edge(pal.edge);
        p.text_in(&style, close, Align::Centre, "X");
        Some(over)
    } else {
        None
    };
    if let Some(over) = own_close {
        if over && ctx.input.clicked(&close) {
            closed = true;
        }
    }
    let minimize_at = minimize_rect(close, button, k);
    let mut minimize = false;
    if state.minimize {
        let over = ctx.over_quiet(&minimize_at);
        let color = if over { pal.pip_lit } else { pal.pip };
        let size = heading.points * p.scale;
        minimize_pip(p, minimize_at, size, color, state.minimized);
        minimize = over && ctx.input.clicked(&minimize_at);
    }
    let pop_out_at = state.pop_out.then(|| {
        if state.minimize {
            minimize_rect(minimize_at, button, k)
        } else {
            minimize_at
        }
    });
    let mut pop_out = false;
    if let Some(at) = pop_out_at {
        let over = ctx.over_quiet(&at);
        let color = if over { pal.pip_lit } else { pal.pip };
        if state.popped {
            dock_pip(p, at, heading.points * p.scale, color);
        } else {
            pop_out_pip(p, at, heading.points * p.scale, color);
        }
        pop_out = over && ctx.input.clicked(&at);
    }
    // The pad's cancel closes the window it has the focus in, as its close button does.
    if !state.no_close
        && ctx
            .input
            .pad
            .close
            .is_some_and(|r| (r.x - rect.x).abs() < 1.0 && (r.y - rect.y).abs() < 1.0)
    {
        ctx.input.pad.close = None;
        closed = true;
    }
    p.fade = fade_before;
    // Over the window, but not a place for the pad's focus to rest: what it holds is.
    if ctx.input.hover(&rect) {
        ctx.hot = true;
        // A press on the Pop Out pip is the pip's: it takes no hold of the title bar.
        let on_pip = pop_out_at.is_some_and(|at| at.contains(ctx.input.mouse.0, ctx.input.mouse.1));
        if ctx.input.pressed[0] && header.contains(ctx.input.mouse.0, ctx.input.mouse.1) && !on_pip
        {
            state.grab = Some((ctx.input.mouse.0 - x, ctx.input.mouse.1 - y));
        }
        if ctx.input.pressed[0] || ctx.input.pressed[1] {
            ctx.input.captured = true;
        }
    }
    if closed {
        state.open = false;
    }
    // The own frame's contents keep inside its side bars and clear of its bottom corner plates,
    // and every window's below its title bar.
    let inset = if own {
        window_body_inset(p)
    } else {
        pal.body_inset
    };
    WindowOut {
        body: Rect::new(
            x + inset[0] * k,
            y + inset[1] * k,
            w - (inset[0] + inset[2]) * k,
            (h - (inset[1] + inset[3]) * k).max(0.0),
        ),
        rect,
        closed,
        minimize,
        pop_out,
        pop_out_at,
    }
}

/// Where a window's minimize pip takes a press: left of its close button (`close`, where the close
/// button takes a press; `button`, the button drawn there), as big as the close button and a
/// little apart from it.
fn minimize_rect(close: Rect, button: Rect, k: f32) -> Rect {
    Rect::new(close.x - button.w - 2.0 * k, button.y, button.w, button.h)
}

/// Draw a window's Pop Out pip in the middle of `r`, bare on the title bar beside a title `size`
/// pixels high: a frame open at its top-right corner with an arrow leaving through it, in whole
/// pixels of `color`.
pub fn pop_out_pip(p: &mut Painter<'_>, r: Rect, size: f32, color: Argb) {
    let (long, _) = pip_size(size);
    let side = long.max(7.0);
    let line = (side / 8.0).round().max(1.0);
    let x = crate::draw::whole(r.x + (r.w - side) / 2.0);
    let y = crate::draw::whole(r.y + (r.h - side) / 2.0);
    let low = (side * 0.25).round();
    let mid = (side * 0.5).round();
    // The frame: its left and bottom sides, and as much of its top and right as the arrow leaves.
    p.fill(Rect::new(x, y + low, line, side - low), color);
    p.fill(Rect::new(x, y + side - line, side - low, line), color);
    p.fill(Rect::new(x, y + low, mid - low, line), color);
    p.fill(
        Rect::new(x + side - low - line, y + mid, line, side - mid),
        color,
    );
    // The arrow: its head's two sides at the corner, and its shaft down to the middle.
    p.fill(Rect::new(x + mid, y, side - mid, line), color);
    p.fill(Rect::new(x + side - line, y, line, side - mid), color);
    let mut at = line;
    while at <= mid {
        p.fill(Rect::new(x + side - line - at, y + at, line, line), color);
        at += line;
    }
}

/// Draw a popped-out window's Dock pip in the middle of `r`, as [`pop_out_pip`] draws its frame,
/// with the arrow coming in and its head at the middle.
pub fn dock_pip(p: &mut Painter<'_>, r: Rect, size: f32, color: Argb) {
    let (long, _) = pip_size(size);
    let side = long.max(7.0);
    let line = (side / 8.0).round().max(1.0);
    let x = crate::draw::whole(r.x + (r.w - side) / 2.0);
    let y = crate::draw::whole(r.y + (r.h - side) / 2.0);
    let low = (side * 0.25).round();
    let mid = (side * 0.5).round();
    p.fill(Rect::new(x, y + low, line, side - low), color);
    p.fill(Rect::new(x, y + side - line, side - low, line), color);
    p.fill(Rect::new(x, y + low, mid - low, line), color);
    p.fill(
        Rect::new(x + side - low - line, y + mid, line, side - mid),
        color,
    );
    // The shaft from the corner in to the middle, and the head's two sides there.
    let mut at = 0.0;
    while at <= mid {
        p.fill(Rect::new(x + side - line - at, y + at, line, line), color);
        at += line;
    }
    let (hx, hy) = (x + side - line - mid, y + mid);
    let head = (side * 0.375).round().max(2.0 * line);
    p.fill(Rect::new(hx, hy, head, line), color);
    p.fill(Rect::new(hx, hy + line - head, line, head), color);
}

/// Draw a window's minimize pip in the middle of `r`, bare on the title bar beside a title `size`
/// pixels high: a solid triangle in `color` with no edge, as the mark on a close box has none,
/// pointing down while the window is whole and right while it is `rolled_up`, as a list's
/// disclosure triangle does, and shaped as a font draws `▼` and `▶` ([`pip_size`]).
fn minimize_pip(p: &mut Painter<'_>, r: Rect, size: f32, color: Argb, rolled_up: bool) {
    let (long, short) = pip_size(size);
    let (w, h) = if rolled_up {
        (short, long)
    } else {
        (long, short)
    };
    let at = (
        crate::draw::whole(r.x + (r.w - w) / 2.0),
        crate::draw::whole(r.y + (r.h - h) / 2.0),
    );
    pip(p, at, (long, short), rolled_up, color);
}

/// How deep a font's `▼` and `▶` are for how long they are: their ink across the point against
/// along the base (Segoe UI Symbol and Cambria draw both 0.89, a little deeper than equilateral).
const PIP_DEPTH: f32 = 0.89;

/// A pip's long side, along its base, and its short side, base to point, in whole pixels, beside a
/// title `size` pixels high (its points at the painter's scale): the long side a little over half
/// the title's size and odd, so the point falls on a whole pixel, never under five; the short side
/// [`PIP_DEPTH`] of it.
fn pip_size(size: f32) -> (f32, f32) {
    let long = (((size * 0.55 - 1.0) / 2.0).round() * 2.0 + 1.0).max(5.0);
    (long, (long * PIP_DEPTH).round())
}

/// A solid triangle `long` pixels along its base and `short` from its base to its point, with its
/// top left at `at`, drawn a pixel line at a time: pointing down, its base along its top, or
/// `right`, its base down its left side. Each line is as long as the triangle is wide where it
/// starts, to the nearest odd pixel, so it stays centered on the point and the sides step evenly.
fn pip(p: &mut Painter<'_>, at: (f32, f32), (long, short): (f32, f32), right: bool, color: Argb) {
    let mut i = 0.0;
    while i < short {
        let wide = long * (1.0 - i / short);
        let line = (((wide - 1.0) / 2.0).round() * 2.0 + 1.0).max(1.0);
        let inset = (long - line) / 2.0;
        let line = if right {
            Rect::new(at.0 + i, at.1 + inset, 1.0, line)
        } else {
            Rect::new(at.0 + inset, at.1 + i, line, 1.0)
        };
        p.fill(line, color);
        i += 1.0;
    }
}

/// A rounded button with a label; `true` when clicked.
pub fn button(p: &mut Painter<'_>, ctx: &mut Ctx<'_>, r: Rect, label: &str, enabled: bool) -> bool {
    button_lit(p, ctx, r, label, enabled, false)
}

/// A [`button`] that stays lit while `lit` (the one chosen of several), its label in gold.
pub fn button_lit(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    r: Rect,
    label: &str,
    enabled: bool,
    lit: bool,
) -> bool {
    button_toned(p, ctx, r, label, enabled, lit, None)
}

/// A [`button`] for a step that cannot be taken back (a delete), its face red.
pub fn button_danger(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    r: Rect,
    label: &str,
    enabled: bool,
) -> bool {
    button_toned(p, ctx, r, label, enabled, false, Some(DANGER))
}

/// The red a danger button's own art is tinted by, and its face.
const DANGER: (Argb, Argb) = (0xFFFF_8070, 0xFFA0_3024);

/// A [`button`] that lets something go ahead now, its face green.
pub fn button_go(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    r: Rect,
    label: &str,
    enabled: bool,
) -> bool {
    button_toned(p, ctx, r, label, enabled, false, Some(GO))
}

/// The green a go button's own art is tinted by, and its face.
pub const GO: (Argb, Argb) = (0xFF80_F090, 0xFF2E_8A3C);

/// A [`button_lit`], its face tinted and filled by `tone` when given.
fn button_toned(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    r: Rect,
    label: &str,
    enabled: bool,
    lit: bool,
    tone: Option<(Argb, Argb)>,
) -> bool {
    let over = if enabled {
        ctx.over(&r)
    } else {
        ctx.stop(&r);
        false
    };
    let state = if !enabled {
        "disabled"
    } else if over && ctx.input.down[0] {
        "pressed"
    } else if over || lit {
        "hover"
    } else {
        "normal"
    };
    let pal = *p.art.palette();
    // The own button's states carry their own light.
    let own = p.halves(
        &format!("button.{state}"),
        r,
        tone.map_or(WHITE, |(tint, _)| tint),
    );
    // The face inside the art's rounded ends and rim.
    let (dx, dy) = (r.h * 0.3, 4.0 * p.scale);
    if let (true, Some((_, face))) = (own, tone) {
        let wash = Rect::new(r.x + dx, r.y + dy, r.w - 2.0 * dx, r.h - 2.0 * dy);
        p.fill(wash, (face & 0x00FF_FFFF) | 0x8000_0000);
    }
    if !own {
        let pal = tone.map_or(pal, |(_, face)| crate::palette::Palette {
            button: face,
            ..pal
        });
        plain_face(p, r, &pal, false, false);
    }
    if over && !own {
        // The amber inner glow of a lit button.
        p.fill(r.inset(3.0 * p.scale), pal.button_glow);
    }
    let colour = if !enabled {
        pal.label_disabled
    } else if lit {
        pal.label_lit
    } else {
        pal.label
    };
    let mut style = button_style(&pal, colour);
    // A label wider than the button is drawn smaller until it fits.
    let room = r.w - 2.0 * (dx + dy);
    let wide = p.measure(&style, label);
    if wide > room && wide > 0.0 {
        // The faces come in steps, so the size is stepped down until the label fits.
        let mut points = (BUTTON_POINTS * room / wide).max(9.0);
        loop {
            style = TextStyle::new(Family::Body, points, colour).edge(pal.edge);
            if points <= 9.0 || p.measure(&style, label) <= room {
                break;
            }
            points = (points - 0.5).max(9.0);
        }
    }
    let pressed_offset = if over && ctx.input.down[0] { 1.0 } else { 0.0 };
    p.text_in(&style, r.offset(0.0, pressed_offset), Align::Centre, label);
    enabled && over && ctx.input.clicked(&r)
}

/// The size of a button's label, in points.
const BUTTON_POINTS: f32 = 14.0;

/// The face a button's label is drawn in, in `colour`.
fn button_style(pal: &crate::palette::Palette, colour: Argb) -> TextStyle {
    TextStyle::new(Family::Body, BUTTON_POINTS, colour).edge(pal.edge)
}

/// How wide [`button`] draws `label`, in screen pixels: what a button laid out to fit its label
/// measures it by.
#[must_use]
pub fn button_label_width(p: &Painter<'_>, label: &str) -> f32 {
    p.measure(&button_style(p.art.palette(), WHITE), label)
}

/// The least height of a [`button`] about `h` tall whose label, its letters centred as the button
/// centres them and its edge round them, stays inside it: `h`, or more at a small scale.
#[must_use]
pub fn button_height(p: &Painter<'_>, h: f32) -> f32 {
    let style = button_style(p.art.palette(), WHITE);
    // The line, its edge and the pixel its top is rounded by.
    let line = p.line_height(&style) + p.scale.max(1.0) + 1.0;
    let need = p
        .letter_band(&style)
        .map_or(line, |(top, base)| 2.0 * line - top - base);
    h.max(need.ceil())
}

/// A plain button's face over `r`: the palette's face, its rule round it, and the glow of one
/// pressed or under the pointer where asked.
fn plain_face(
    p: &mut Painter<'_>,
    r: Rect,
    pal: &crate::palette::Palette,
    pressed: bool,
    over: bool,
) {
    p.fill(r, pal.button);
    if pal.button_border >> 24 != 0 {
        p.outline(r, 1.0_f32.max(p.scale.floor()), pal.button_border);
    }
    if pressed || over {
        p.fill(r.inset(2.0 * p.scale), pal.button_glow);
    }
}

/// A row of tabs over `r`; `selected` follows a click. Returns whether it changed.
/// Where [`tabs`] draws each tab.
#[must_use]
pub fn tab_rects(p: &Painter<'_>, r: Rect, labels: &[&str]) -> Vec<Rect> {
    let k = p.scale;
    let style =
        TextStyle::new(Family::Body, 12.0, p.art.palette().label).edge(p.art.palette().edge);
    let mut x = r.x;
    labels
        .iter()
        .map(|l| {
            let w = (p.measure(&style, l) + 34.0 * k).max(70.0 * k);
            let tr = Rect::new(x, r.y, w, r.h);
            x += w;
            tr
        })
        .collect()
}

/// Each tab's width in a row of tabs over `r`, `selected` the one shown: each as wide as its name
/// needs, unless they do not fit, when the selected keeps its width and the others share the rest.
/// A filled row shares `r` as [`filled_widths`] does.
fn tab_widths(p: &Painter<'_>, r: Rect, labels: &[&str], selected: usize, fill: bool) -> Vec<f32> {
    tab_widths_marked(p, r, labels, selected, fill, 0.0)
}

/// [`tab_widths`] with `room` more beside each name for its mark.
fn tab_widths_marked(
    p: &Painter<'_>,
    r: Rect,
    labels: &[&str],
    selected: usize,
    fill: bool,
    room: f32,
) -> Vec<f32> {
    let k = p.scale;
    let style =
        TextStyle::new(Family::Body, 12.0, p.art.palette().label).edge(p.art.palette().edge);
    if fill {
        return filled_widths(
            r.w,
            labels
                .iter()
                .map(|l| p.measure(&style, l) + room + 16.0 * k),
        );
    }
    let mut widths: Vec<f32> = labels
        .iter()
        .map(|l| (p.measure(&style, l) + room + 34.0 * k).max(70.0 * k))
        .collect();
    #[allow(clippy::cast_precision_loss)]
    let overlap = 4.0 * k * (labels.len().saturating_sub(1)) as f32;
    let total: f32 = widths.iter().sum::<f32>() - overlap;
    if total > r.w && labels.len() > 1 {
        let keep = widths.get(selected).copied().unwrap_or(0.0).min(r.w * 0.5);
        #[allow(clippy::cast_precision_loss)]
        let rest = ((r.w + overlap - keep) / (labels.len() - 1) as f32).max(28.0 * k);
        for (i, w) in widths.iter_mut().enumerate() {
            *w = if i == selected { keep } else { rest };
        }
    }
    widths
}

/// Tabs sharing `row` alike while every name fits its share, else each its name's `needs` and the
/// rest shared alike; all made smaller alike where even the names do not fit.
fn filled_widths(row: f32, needs: impl Iterator<Item = f32>) -> Vec<f32> {
    let needs: Vec<f32> = needs.collect();
    #[allow(clippy::cast_precision_loss)]
    let n = needs.len().max(1) as f32;
    let share = row / n;
    let total: f32 = needs.iter().sum();
    if needs.iter().all(|w| *w <= share) {
        vec![share; needs.len()]
    } else if total <= row {
        let more = (row - total) / n;
        needs.iter().map(|w| w + more).collect()
    } else {
        needs.iter().map(|w| w * row / total).collect()
    }
}

/// Where [`tabs_filling`] draws each tab across `r`.
#[must_use]
pub fn filled_tab_rects(p: &Painter<'_>, r: Rect, labels: &[&str]) -> Vec<Rect> {
    let k = p.scale;
    let mut x = r.x;
    tab_widths(p, r, labels, 0, true)
        .into_iter()
        .map(|w| {
            let tr = Rect::new(x, r.y, w, r.h);
            x += w - 4.0 * k;
            tr
        })
        .collect()
}

/// Where [`tabs`] draws each tab when `selected` is shown.
#[must_use]
pub fn tab_rects_for(p: &Painter<'_>, r: Rect, labels: &[&str], selected: usize) -> Vec<Rect> {
    let k = p.scale;
    let mut x = r.x;
    tab_widths(p, r, labels, selected, false)
        .into_iter()
        .map(|w| {
            let tr = Rect::new(x, r.y, w, r.h);
            x += w - 4.0 * k;
            tr
        })
        .collect()
}

/// The gold of the rule under a row of tabs, the shown tab's rim's.
const TAB_RULE: Argb = 0xFFC8_A862;
/// The dark line under it, as the frame's bevels have.
const TAB_RULE_SHADE: Argb = 0xFF5A_4020;

pub fn tabs(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    r: Rect,
    labels: &[&str],
    selected: &mut usize,
) -> bool {
    tabs_sized(p, ctx, r, labels, selected, Row::Sized, None)
}

/// [`tabs`] heading `page`, whose rule runs from its left edge to its right.
pub fn tabs_on(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    r: Rect,
    page: Rect,
    labels: &[&str],
    selected: &mut usize,
) -> bool {
    tabs_sized(p, ctx, r, labels, selected, Row::Sized, Some(page))
}

/// Draws tab `i`'s mark over the square given, in the colour its name takes.
pub type TabMark<'m> = &'m mut dyn FnMut(&mut Painter<'_>, usize, Rect, Argb);

/// The side of a tab's mark, in layout units, and the gap after it.
const TAB_MARK: f32 = 15.0;
const TAB_MARK_GAP: f32 = 5.0;

/// [`tabs_on`] with a mark before each tab's name, drawn by `mark`.
pub fn tabs_on_marked(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    r: Rect,
    page: Rect,
    labels: &[&str],
    selected: &mut usize,
    mark: TabMark<'_>,
) -> bool {
    tabs_sized_marked(
        p,
        ctx,
        r,
        labels,
        selected,
        Row::Sized,
        Some(page),
        Some(mark),
    )
}

/// A row of tabs sharing the whole of `r` between them.
pub fn tabs_filling(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    r: Rect,
    labels: &[&str],
    selected: &mut usize,
) -> bool {
    tabs_sized(p, ctx, r, labels, selected, Row::Filling, None)
}

/// [`tabs_filling`] heading `page`, whose rule runs from its left edge to its right.
pub fn tabs_filling_on(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    r: Rect,
    page: Rect,
    labels: &[&str],
    selected: &mut usize,
) -> bool {
    tabs_sized(p, ctx, r, labels, selected, Row::Filling, Some(page))
}

/// [`tabs_filling_on`] with each tab's mark drawn before its name by `mark`.
pub fn tabs_filling_on_marked(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    r: Rect,
    page: Rect,
    labels: &[&str],
    selected: &mut usize,
    mark: TabMark<'_>,
) -> bool {
    tabs_sized_marked(
        p,
        ctx,
        r,
        labels,
        selected,
        Row::Filling,
        Some(page),
        Some(mark),
    )
}

/// A row of tabs sharing `r` inside a page that has tabs of its own: the shoulder buttons leave
/// it to the outer row.
pub fn inner_tabs(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    r: Rect,
    labels: &[&str],
    selected: &mut usize,
) -> bool {
    tabs_sized(p, ctx, r, labels, selected, Row::Inner, None)
}

/// [`inner_tabs`] heading `page`, whose rule runs from its left edge to its right.
pub fn inner_tabs_on(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    r: Rect,
    page: Rect,
    labels: &[&str],
    selected: &mut usize,
) -> bool {
    tabs_sized(p, ctx, r, labels, selected, Row::Inner, Some(page))
}

/// How far the own frame's side bars reach in from its edges, in its pieces' units.
pub const FRAME_BORDER: f32 = 13.846;

/// The space between a window's side bars across its body `body`: the page a row of tabs at the
/// top of the window heads.
#[must_use]
pub fn window_page(p: &Painter<'_>, body: Rect) -> Rect {
    let k = p.scale;
    let (inset, border) = if p.art.has_piece("window.tl") {
        (window_body_inset(p), FRAME_BORDER * frame_scale(p))
    } else {
        (p.art.palette().body_inset, palette_rule(p) / k)
    };
    let (left, right) = ((inset[0] - border) * k, (inset[2] - border) * k);
    Rect::new(body.x - left, body.y, body.w + left + right, body.h)
}

/// The space inside a [`panel`] over `r`, between its side bars.
#[must_use]
pub fn panel_page(p: &Painter<'_>, r: Rect) -> Rect {
    let side = if p.art.has_piece("plate.fill") && p.art.has_piece("plate.rule") {
        1.0_f32.max(p.scale.floor())
    } else if p.art.has_piece("window.plain.tl") {
        FRAME_BORDER * p.scale * panel_frame_scale(p)
    } else {
        palette_rule(p)
    };
    Rect::new(r.x + side, r.y, r.w - 2.0 * side, r.h)
}

/// The width of the palette's panel border, in screen pixels: none when it has none.
fn palette_rule(p: &Painter<'_>) -> f32 {
    if p.art.palette().panel_border >> 24 == 0 {
        0.0
    } else {
        1.0_f32.max(p.scale.floor())
    }
}

/// One tab's face over `r`, shown or under the pointer; the colour its label takes.
pub fn tab_face(p: &mut Painter<'_>, r: Rect, on: bool, over: bool) -> Argb {
    let pal = *p.art.palette();
    let state = if on {
        "selected"
    } else if over {
        "hover"
    } else {
        "unselected"
    };
    // The own tab's states carry their own light.
    if !p.halves(&format!("tab.{state}"), r, WHITE) {
        let face = if on {
            pal.tab_face_on
        } else {
            pal.tab_face_off
        };
        if face >> 24 != 0 {
            p.fill(r, face);
            if pal.button_border >> 24 != 0 {
                p.outline(r, 1.0_f32.max(p.scale.floor()), pal.button_border);
            }
        }
    }
    if on {
        pal.tab_on
    } else {
        pal.tab_off
    }
}

/// How a row of tabs is laid out: each tab its label's width, or sharing the row; a filled row
/// inside a page with tabs of its own leaves the shoulder buttons to the outer row.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Row {
    Sized,
    Filling,
    Inner,
}

fn tabs_sized(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    r: Rect,
    labels: &[&str],
    selected: &mut usize,
    row: Row,
    page: Option<Rect>,
) -> bool {
    tabs_sized_marked(p, ctx, r, labels, selected, row, page, None)
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn tabs_sized_marked(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    r: Rect,
    labels: &[&str],
    selected: &mut usize,
    row: Row,
    page: Option<Rect>,
    mut mark: Option<TabMark<'_>>,
) -> bool {
    if labels.is_empty() {
        return false;
    }
    let fill = row != Row::Sized;
    let stepped = row != Row::Inner;
    let mut changed = false;
    let k = p.scale;
    if stepped {
        let input = &mut *ctx.input;
        input.nav.tabs(r, &input.occluders);
    }
    // A shoulder button of the pad steps to the tab beside the one shown.
    if let Some((bar, by)) = ctx.input.pad.tab_step {
        if (bar.x - r.x).abs() < 1.0 && (bar.y - r.y).abs() < 1.0 {
            ctx.input.pad.tab_step = None;
            let n = i32::try_from(labels.len()).unwrap_or(1);
            let at = i32::try_from(*selected).unwrap_or(0);
            *selected = usize::try_from((at + by).rem_euclid(n)).unwrap_or(0);
            changed = true;
        }
    }
    let pal = *p.art.palette();
    let style = TextStyle::new(Family::Body, 12.0, pal.label).edge(pal.edge);
    let room = if mark.is_some() {
        (TAB_MARK + TAB_MARK_GAP) * k
    } else {
        0.0
    };
    let widths = tab_widths_marked(p, r, labels, *selected, fill, room);
    let mut x = r.x;
    for (i, label) in labels.iter().enumerate() {
        let tr = Rect::new(x, r.y, widths[i], r.h);
        let on = i == *selected;
        // Not a place for the pad's focus to rest where the shoulder buttons turn the tabs.
        let over = if stepped {
            ctx.over_quiet(&tr)
        } else {
            ctx.over(&tr)
        };
        let c = tab_face(p, tr, on, over);
        if let Some(mark) = mark.as_mut() {
            // The mark and the name centred together; the mark alone where the name has no room.
            let shown = p.fit(&style, label, tr.w - 16.0 * k - room);
            let tw = if shown.is_empty() {
                0.0
            } else {
                p.measure(&style, &shown)
            };
            let side = TAB_MARK * k;
            let gap = if shown.is_empty() { 0.0 } else { room - side };
            let start = tr.x + (tr.w - side - gap - tw) / 2.0;
            mark(
                p,
                i,
                Rect::new(start, tr.y + (tr.h - side) / 2.0, side, side),
                c,
            );
            let text = Rect::new(start + side + gap, tr.y, tw, tr.h);
            p.text_in(&style.colour(c), text, Align::Left, &shown);
        } else {
            let shown = p.fit(&style, label, tr.w - 16.0 * k);
            p.text_in(&style.colour(c), tr, Align::Centre, &shown);
        }
        if over && ctx.input.clicked(&tr) && !on {
            *selected = i;
            changed = true;
        }
        x += widths[i] - 4.0 * k;
    }
    // A lone shown tab (one being dragged) stands on nothing.
    if labels.len() > 1 || *selected >= labels.len() {
        let at = widths
            .iter()
            .take(*selected)
            .map(|w| w - 4.0 * k)
            .sum::<f32>();
        let shown = widths
            .get(*selected)
            .map(|w| Rect::new(r.x + at, r.y, *w, r.h));
        // Across the page the row heads, else under the tabs: a filled row's last tab ends short
        // of `r` by the tabs' overlap.
        let (from, to) = page.map_or((r.x, if fill { x + 4.0 * k } else { r.right() }), |g| {
            (g.x, g.right())
        });
        tab_rule(p, Rect::new(from, r.y, to - from, r.h), shown);
    }
    changed
}

/// The rule along the foot of a tab row `row` that joins it to the page below, broken under the
/// shown tab `shown` so that tab opens onto the page.
pub fn tab_rule(p: &mut Painter<'_>, row: Rect, shown: Option<Rect>) {
    let k = p.scale;
    let line = 1.0_f32.max(k.floor());
    let own = p.art.has_piece("tab.selected.left");
    let border = p.art.palette().button_border;
    if !own && border >> 24 == 0 {
        return;
    }
    // Under the shown tab's side rims the rule meets them.
    let rim = 3.0 * k;
    let spans = match shown {
        Some(t) => [(row.x, t.x + rim), (t.right() - rim, row.right())],
        None => [(row.x, row.right()), (0.0, 0.0)],
    };
    let y = row.bottom() - line;
    for (a, b) in spans.into_iter().filter(|(a, b)| b > a) {
        if own {
            p.fill(Rect::new(a, y - line, b - a, line), TAB_RULE);
            p.fill(Rect::new(a, y, b - a, line), TAB_RULE_SHADE);
        } else {
            p.fill(Rect::new(a, y, b - a, line), border);
        }
    }
}

/// Where an icon sits inside a slot frame of `r`.
#[must_use]
pub fn icon_rect(r: Rect) -> Rect {
    let k = r.w / 44.0;
    Rect::new(r.x + 2.0 * k, r.y + 3.0 * k, 40.0 * k, 40.0 * k)
}

/// How far, in layout units, a slot's frame may stand outside the slot it frames: a grid that
/// cuts what scrolls out of sight keeps its slots this far inside its edge.
pub const SLOT_FRAME_ROOM: f32 = 4.0;

/// How an own-art slot is coloured: its recess, what its frame is multiplied by, and a rim drawn
/// round its opening.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlotLook {
    pub well: Argb,
    pub frame: Argb,
    pub rim: Option<Argb>,
}

/// The slot as the hotbars and packs draw it: a dark recess in the gold frame.
pub const PLAIN_SLOT: SlotLook = SlotLook {
    well: 0x9608_0A0C,
    frame: WHITE,
    rim: None,
};

/// An icon frame with an icon in it: the hotbar and inventory slot.
pub fn icon_slot(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    r: Rect,
    icon: Option<&Sprite>,
    tint: Argb,
) -> bool {
    icon_slot_as(p, ctx, r, icon, tint, PLAIN_SLOT)
}

/// [`icon_slot`] coloured as `look` says, where the own art draws it.
pub fn icon_slot_as(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    r: Rect,
    icon: Option<&Sprite>,
    tint: Argb,
    look: SlotLook,
) -> bool {
    let over = ctx.over(&r);
    let state = if over && ctx.input.down[0] {
        "pressed"
    } else if over {
        "hover"
    } else {
        "empty"
    };
    if own_slot(p, r, icon, tint, state, look) {
        return over && ctx.input.clicked(&r);
    }
    if let Some(i) = icon {
        p.sprite(i, icon_rect(r), tint);
    }
    over && ctx.input.clicked(&r)
}

/// The own slot's recess round icon `ir`, `u` pixels a frame unit: the frame's opening.
#[must_use]
pub fn well_rect(ir: Rect, u: f32) -> Rect {
    Rect::new(ir.x - u, ir.y - u, ir.w + 2.0 * u, ir.h + u)
}

/// What a slot over `r` covers, its frame included: the own frame's place, else `r`.
#[must_use]
pub fn slot_bounds(p: &Painter<'_>, r: Rect) -> Rect {
    p.piece("slot.empty")
        .map_or(r, |frame| own_slot_rect(p, r, &frame))
}

/// Where the own slot's frame goes for a slot over `r`: placed so its well is where the icon
/// sits.
fn own_slot_rect(p: &Painter<'_>, r: Rect, frame: &Sprite) -> Rect {
    let ir = icon_rect(r);
    let well = p
        .art
        .piece_value("slot.icon")
        .filter(|v| v.len() == 3)
        .unwrap_or_else(|| vec![4.0, 5.0, 40.0]);
    let s = ir.w / well[2].max(1.0);
    Rect::new(
        ir.x - well[0] * s,
        ir.y - well[1] * s,
        frame.w * s,
        frame.h * s,
    )
}

/// A slot of the interface's own art over `r`, in `state`: a dark recess, the icon in it, then
/// the frame over both. Whether the pieces were there.
fn own_slot(
    p: &mut Painter<'_>,
    r: Rect,
    icon: Option<&Sprite>,
    tint: Argb,
    state: &str,
    look: SlotLook,
) -> bool {
    let Some(frame) = p.piece(&format!("slot.{state}")) else {
        return false;
    };
    let ir = icon_rect(r);
    // The recess fills the frame's opening, a unit wider each side and taller than the icon.
    let u = ir.w / 40.0;
    p.fill(well_rect(ir, u), look.well);
    if let Some(i) = icon {
        p.sprite(i, ir, tint);
    }
    let fr = own_slot_rect(p, r, &frame);
    p.sprite(&frame, fr, look.frame);
    if let Some(rim) = look.rim {
        p.outline(well_rect(ir, u), u, rim);
    }
    true
}

/// The selection's glow, in Sense's amber.
pub const SELECT_GLOW: Argb = 0xFFFF_A030;
/// The glow's hot rim, as the light at the heart of Sense's ring.
pub const SELECT_CORE: Argb = 0xFFFF_E070;
/// A picked item of a group glows this much of the selection's light.
pub const GROUP_GLOW: f32 = 0.7;

/// The selection glow's breath at `time`, from `0` to `1` once in about 1.8 seconds; a steady
/// middle where `still`.
#[must_use]
pub fn select_pulse(time: f64, still: bool) -> f32 {
    if still {
        0.5
    } else {
        crate::wave(time, 3.5)
    }
}

/// The selection's glow on the square tile `r` at the breath `pulse`: a halo around it, a hot
/// rim, light fading in from its edge and a faint wash, all at `strength` (1 for the selection).
pub fn select_glow(p: &mut Painter<'_>, r: Rect, pulse: f32, strength: f32) {
    let k = r.w / 44.0;
    // The breath only dims the light a little: it never goes out or flashes.
    let a = strength * (0.75 + 0.25 * pulse.clamp(0.0, 1.0));
    let glow = |alpha: f32| crate::draw::with_alpha(SELECT_GLOW, alpha * a);
    glow_frame(p, r.inset(-2.0 * k), 2.0 * k, glow(0.55));
    glow_frame(
        p,
        r,
        2.0 * k,
        crate::draw::with_alpha(SELECT_CORE, 0.6 + 0.4 * a),
    );
    glow_frame(p, r.inset(2.0 * k), 2.0 * k, glow(0.9));
    glow_frame(p, r.inset(4.0 * k), 2.0 * k, glow(0.62));
    glow_frame(p, r.inset(6.0 * k), 3.0 * k, glow(0.38));
    glow_frame(p, r.inset(9.0 * k), 3.0 * k, glow(0.2));
    p.fill_as_is(r.inset(12.0 * k), glow(0.13));
}

/// A frame of `width` inside `dst` in `colour` as it is, its sides meeting without overlap.
fn glow_frame(p: &mut Painter<'_>, dst: Rect, width: f32, colour: Argb) {
    let side = dst.h - 2.0 * width;
    p.fill_as_is(Rect::new(dst.x, dst.y, dst.w, width), colour);
    p.fill_as_is(Rect::new(dst.x, dst.bottom() - width, dst.w, width), colour);
    p.fill_as_is(Rect::new(dst.x, dst.y + width, width, side), colour);
    p.fill_as_is(
        Rect::new(dst.right() - width, dst.y + width, width, side),
        colour,
    );
}

/// The busy mark's gold, as the menu icons' light face.
pub const BUSY_GOLD: Argb = 0xFFFF_CF6A;
/// The busy mark's points round its ring.
pub const BUSY_POINTS: usize = 8;
/// How often the busy mark's light goes round, in turns a second.
pub const BUSY_TURNS: f64 = 0.75;

/// How lit each of the busy mark's points is at `time`, from the top clockwise: the head full and
/// the rest fading behind it, at a steady rate whatever the frame rate.
#[must_use]
pub fn busy_light(time: f64) -> [f32; BUSY_POINTS] {
    #[allow(clippy::cast_precision_loss)]
    let n = BUSY_POINTS as f64;
    let head = (time * BUSY_TURNS).rem_euclid(1.0) * n;
    let mut lit = [0.0; BUSY_POINTS];
    for (i, l) in lit.iter_mut().enumerate() {
        #[allow(clippy::cast_precision_loss)]
        let behind = (head - i as f64).rem_euclid(n) / n;
        let tail = crate::narrow(1.0 - behind);
        *l = 0.22 + 0.78 * tail * tail;
    }
    lit
}

/// The busy mark in the square at the centre of `r` at `time`: gold diamonds round a ring, their
/// light going round. Points the clip would cut are left out.
pub fn busy_mark(p: &mut Painter<'_>, r: Rect, time: f64) {
    let side = r.w.min(r.h);
    if side < 2.0 {
        return;
    }
    let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    let ring = side * 0.36;
    let clip = crate::draw::current_clip();
    for (i, lit) in busy_light(time).into_iter().enumerate() {
        #[allow(clippy::cast_precision_loss)]
        let a = i as f32 * std::f32::consts::TAU / BUSY_POINTS as f32;
        let (s, c) = (
            pyreal_primitives::num::math::sinf(a),
            pyreal_primitives::num::math::cosf(a),
        );
        let (x, y) = (cx + ring * s, cy - ring * c);
        let d = side * (0.15 + 0.07 * lit);
        let dot = Rect::new(x - d / 2.0, y - d / 2.0, d, d);
        let edge = dot.inset(-side * 0.04);
        let inside = |c: Rect| {
            edge.x >= c.x
                && edge.y >= c.y
                && edge.right() <= c.right()
                && edge.bottom() <= c.bottom()
        };
        if clip.is_some_and(|c| !inside(c)) {
            continue;
        }
        let turn = std::f32::consts::FRAC_PI_4;
        p.fill_turned(edge, crate::draw::with_alpha(0xFF1A_1208, 0.55 * lit), turn);
        p.fill_turned(dot, crate::draw::with_alpha(BUSY_GOLD, lit), turn);
    }
}

/// The busy mark at the height of a line of `style`, then `text`, set in `r` as `align` says; the
/// area they cover.
pub fn busy_text_in(
    p: &mut Painter<'_>,
    style: &TextStyle,
    r: Rect,
    align: Align,
    time: f64,
    text: &str,
) -> Rect {
    let side = p.line_height(style).round();
    let gap = if text.is_empty() {
        0.0
    } else {
        (side * 0.4).round()
    };
    let w = side + gap + p.measure(style, text);
    let x = match align {
        Align::Left => r.x,
        Align::Centre => r.x + (r.w - w) / 2.0,
        Align::Right => r.right() - w,
    };
    let y = (r.y + (r.h - side) / 2.0).round();
    let mark = Rect::new(x.round(), y, side, side);
    busy_mark(p, mark, time);
    if !text.is_empty() {
        p.text_in(
            style,
            Rect::new(mark.right() + gap, r.y, w - side - gap, r.h),
            Align::Left,
            text,
        );
    }
    Rect::new(mark.x, y, w, side)
}

/// What starts a tooltip line that is an entry of a list: its wrapped lines hang under its text.
pub const TOOLTIP_BULLET: &str = "\u{2022} ";

/// A tooltip line that holds no text but the space between two paragraphs.
pub const TOOLTIP_GAP: &str = "\u{2029}";

/// `lines` [`spaced`] apart where one of them runs on to a second line of a [`tooltip`]; a
/// tooltip of short lines stays as it is.
#[must_use]
pub fn tooltip_spaced(p: &Painter<'_>, lines: Vec<String>) -> Vec<String> {
    let (_, body, measure) = tooltip_styles(p);
    if lines.iter().any(|l| p.wrap(&body, l, measure).len() > 1) {
        spaced(lines)
    } else {
        lines
    }
}

/// `lines` with [`TOOLTIP_GAP`] between each two, but between two entries of a list.
#[must_use]
pub fn spaced(lines: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(lines.len() * 2);
    for l in lines {
        if out
            .last()
            .is_some_and(|prev| !(starts_entry(prev) && starts_entry(&l)))
        {
            out.push(TOOLTIP_GAP.to_owned());
        }
        out.push(l);
    }
    out
}

/// Whether `line` ends a sentence: `.`, `!`, `?` or `:`, maybe inside closing quotes or brackets.
fn ends_sentence(line: &str) -> bool {
    let end = line.trim_end_matches(['"', '\'', ')', ']', '\u{201D}', '\u{2019}']);
    end.ends_with(['.', '!', '?', ':'])
}

/// Whether `line` starts a list entry or is set in, so the line break before it is kept.
fn starts_entry(line: &str) -> bool {
    line.starts_with(['\u{2022}', '-', '*', '\t', ' '])
}

/// `text` written for a fixed-width box, as its paragraphs to be wrapped anew: a line break
/// inside a sentence is a space; one after a sentence, before a list entry or a blank line, ends
/// the paragraph.
#[must_use]
pub fn paragraphs(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut open = false;
    for line in text.split('\n') {
        let line = line.trim_end_matches([' ', '\r']);
        if line.trim().is_empty() {
            open = false;
            continue;
        }
        let joins = open
            && !starts_entry(line)
            && out.last().is_some_and(|p| {
                !ends_sentence(p) || line.chars().next().is_some_and(char::is_lowercase)
            });
        match out.last_mut() {
            Some(p) if joins => {
                p.push(' ');
                p.push_str(line);
            }
            _ => out.push(line.to_owned()),
        }
        open = true;
    }
    out
}

/// Whether `rows`, wrapped from one paragraph to `measure` as `fits` measures, break a line
/// early: a row but the last that the next row's first word would still have fitted on.
#[must_use]
pub fn breaks_early(rows: &[String], measure: f32, fits: impl Fn(&str) -> f32) -> Option<usize> {
    rows.windows(2).position(|w| {
        let next = w[1].split(' ').next().unwrap_or_default();
        !next.is_empty() && fits(&format!("{} {next}", w[0])) <= measure
    })
}

/// `lines` broken to `measure` in `body`, each drawn line with how far it stands in: a list
/// entry's later lines stand under its text, past its bullet.
#[must_use]
pub fn tooltip_rows(
    p: &Painter<'_>,
    body: &TextStyle,
    lines: &[String],
    measure: f32,
) -> Vec<(String, f32)> {
    let hang = p.measure(body, TOOLTIP_BULLET);
    lines
        .iter()
        .flat_map(|l| match l.strip_prefix(TOOLTIP_BULLET) {
            _ if l == TOOLTIP_GAP => vec![(l.clone(), 0.0)],
            Some(entry) => p
                .wrap(body, entry, measure - hang)
                .into_iter()
                .enumerate()
                .map(|(i, part)| {
                    if i == 0 {
                        (format!("{TOOLTIP_BULLET}{part}"), 0.0)
                    } else {
                        (part, hang)
                    }
                })
                .collect::<Vec<_>>(),
            None => p
                .wrap(body, l, measure)
                .into_iter()
                .map(|part| (part, 0.0))
                .collect(),
        })
        .collect()
}

/// A tooltip's title and body styles, and the measure its lines are broken to: a readable width,
/// never wider than the screen allows.
#[must_use]
pub fn tooltip_styles(p: &Painter<'_>) -> (TextStyle, TextStyle, f32) {
    let k = p.scale;
    let pal = *p.art.palette();
    let head = TextStyle::new(Family::Body, 14.0, pal.label).edge(pal.edge);
    let body = TextStyle::new(Family::Body, 12.0, pal.tooltip_text).edge(pal.edge);
    let measure = (420.0 * k).min(p.screen.0 - 44.0 * k).max(80.0 * k);
    (head, body, measure)
}

/// Where a tooltip of `title` and `lines` breaks a line early as [`tooltip`] lays it out: the
/// line and the word that would have fitted after it, or `None` where it breaks none.
#[must_use]
pub fn tooltip_early_break(p: &Painter<'_>, title: &str, lines: &[String]) -> Option<String> {
    let (head, body, measure) = tooltip_styles(p);
    let hang = p.measure(&body, TOOLTIP_BULLET);
    let early = |rows: &[String], style: &TextStyle, width: f32| {
        breaks_early(rows, width, |s| p.measure(style, s)).map(|i| {
            let next = rows[i + 1].split(' ').next().unwrap_or_default();
            format!("{:?} could have held {next:?}", rows[i])
        })
    };
    early(&p.wrap(&head, title, measure), &head, measure).or_else(|| {
        lines
            .iter()
            .find_map(|l| match l.strip_prefix(TOOLTIP_BULLET) {
                _ if l == TOOLTIP_GAP => None,
                Some(entry) => early(&p.wrap(&body, entry, measure - hang), &body, measure - hang),
                None => early(&p.wrap(&body, l, measure), &body, measure),
            })
    })
}

/// A tooltip near the pointer: a title and lines of text. A line starting with
/// [`TOOLTIP_BULLET`] is a list entry.
pub fn tooltip(p: &mut Painter<'_>, ctx: &Ctx<'_>, title: &str, lines: &[String]) {
    tooltip_coloured(p, ctx, title, lines, &[]);
}

/// The tooltip a control asked for this frame ([`Ctx::tip`]), if one did: drawn after everything
/// it stands over, with no clip in force.
pub fn asked_tooltip(p: &mut Painter<'_>, ctx: &mut Ctx<'_>) {
    if let Some((title, lines)) = ctx.input.tip.take() {
        tooltip(p, ctx, &title, &lines);
    }
}

/// A [`tooltip`] whose line `i` is drawn in `colours[i]`; a missing or clear colour keeps the
/// tooltip's own.
pub fn tooltip_coloured(
    p: &mut Painter<'_>,
    ctx: &Ctx<'_>,
    title: &str,
    lines: &[String],
    colours: &[Argb],
) {
    tooltip_with_icons(p, ctx, title, lines, colours, &[]);
}

/// A picture before a tooltip's line, `dim`: faint and grey.
#[derive(Debug, Clone, Copy)]
pub struct TipIcon {
    pub sprite: Sprite,
    pub dim: bool,
}

/// The side of a [`TipIcon`] and the room it takes before its line, in layout units.
const TIP_ICON: (f32, f32) = (22.0, 28.0);

/// As [`tooltip_coloured`], line `i` after the picture `icons[i]` where it has one.
pub fn tooltip_with_icons(
    p: &mut Painter<'_>,
    ctx: &Ctx<'_>,
    title: &str,
    lines: &[String],
    colours: &[Argb],
    icons: &[Option<TipIcon>],
) {
    let k = p.scale;
    let pal = *p.art.palette();
    let (head, body, measure) = tooltip_styles(p);
    let lines: Vec<(String, f32, Argb, Option<TipIcon>)> = lines
        .iter()
        .enumerate()
        .flat_map(|(i, l)| {
            let colour = colours
                .get(i)
                .copied()
                .filter(|&c| c != 0)
                .unwrap_or(pal.tooltip_text);
            let icon = icons.get(i).copied().flatten();
            let room = if icon.is_some() { TIP_ICON.1 * k } else { 0.0 };
            tooltip_rows(p, &body, std::slice::from_ref(l), measure - room)
                .into_iter()
                .enumerate()
                .map(move |(n, (row, indent))| {
                    (row, room + indent, colour, icon.filter(|_| n == 0))
                })
        })
        .collect();
    // A title wider than the measure, such as a cut name shown whole, runs on to more lines.
    let heads = p.wrap(&head, title, measure);
    let mut w = 0.0_f32;
    for l in &heads {
        w = w.max(p.measure(&head, l));
    }
    for (l, indent, _, _) in &lines {
        if l != TOOLTIP_GAP {
            w = w.max(indent + p.measure(&body, l));
        }
    }
    let lh = p.line_height(&body);
    let hh = p.line_height(&head);
    // The space between two paragraphs.
    let gap = (lh * 0.5).round();
    let row_h = |l: &str, icon: Option<TipIcon>| match icon {
        _ if l == TOOLTIP_GAP => gap,
        Some(_) => lh.max((TIP_ICON.0 + 2.0) * k),
        None => lh,
    };
    #[allow(clippy::cast_precision_loss)]
    let h = hh * heads.len() as f32
        + lines.iter().map(|(l, _, _, i)| row_h(l, *i)).sum::<f32>()
        + 22.0 * k;
    let w = w + 28.0 * k;
    // Beside the pointer, on the other side where that runs off the screen, and held on it.
    let (sw, sh) = p.screen;
    let mut x = ctx.input.mouse.0 + 18.0 * k;
    let mut y = ctx.input.mouse.1 + 18.0 * k;
    if x + w > sw {
        x = ctx.input.mouse.0 - w - 8.0 * k;
    }
    if y + h > sh {
        y = ctx.input.mouse.1 - h - 8.0 * k;
    }
    let x = x.clamp(0.0, (sw - w).max(0.0));
    let y = y.clamp(0.0, (sh - h).max(0.0));
    tooltip_plate(p, Rect::new(x, y, w, h));
    let mut ly = y + 9.0 * k;
    for l in &heads {
        p.text(&head, x + 14.0 * k, ly, l);
        ly += hh;
    }
    for (l, indent, colour, icon) in &lines {
        let rh = row_h(l, *icon);
        if let Some(icon) = icon {
            let side = (TIP_ICON.0 * k).round();
            let at = ((x + 14.0 * k).round(), (ly + (rh - side) / 2.0).round());
            let from = p.list.mark();
            p.sprite(&icon.sprite, Rect::new(at.0, at.1, side, side), WHITE);
            if icon.dim {
                p.list.recede(from..p.list.mark(), 0.6, 1.0);
            }
        }
        if l != TOOLTIP_GAP {
            let body = TextStyle {
                colour: *colour,
                ..body
            };
            p.text(&body, x + 14.0 * k + indent, ly + (rh - lh) / 2.0, l);
        }
        ly += rh;
    }
}

/// The ground a tooltip is drawn on over `r`: the skin's own plate, or a dark ground with a fine
/// bronze rule round it.
pub fn tooltip_plate(p: &mut Painter<'_>, r: Rect) {
    p.surface();
    let k = p.scale;
    if own_plate(p, r, 1.0, 1) {
        // The skin's own plate, as the game's tooltips are drawn.
    } else if p.art.has_piece("window.tl") {
        p.backdrop(r);
        p.fill(r, 0xEC12_161C);
        p.outline(r, 1.0_f32.max(k), 0xC0A0_7C48);
        p.outline(r.inset(1.0_f32.max(k)), 1.0_f32.max(k), 0x6000_0000);
    } else {
        panel(p, r, 0.97);
    }
}

/// A gauge over `r`, filled to `fill` in `colour`: the own gauge, else a plain track and fill.
pub fn gauge(p: &mut Painter<'_>, r: Rect, fill: f32, colour: Argb) {
    if own_gauge(p, r, fill, colour) {
        return;
    }
    p.fill(r, p.art.palette().gauge_track);
    p.fill(Rect::new(r.x, r.y, r.w * fill.clamp(0.0, 1.0), r.h), colour);
}

/// A gauge of the interface's own art over `r`: a dark channel, the neutral fill coloured
/// `colour` to `fill` of it, then the frame over both. Whether the pieces were there.
pub fn own_gauge(p: &mut Painter<'_>, r: Rect, fill: f32, colour: Argb) -> bool {
    own_gauge_layers(p, r, &[(fill, colour)])
}

/// A gauge of the interface's own art with several fills over the one channel, each `(fill,
/// colour)` drawn over the one before (a drained chunk behind the value, a rested run ahead of
/// it). Whether the pieces were there.
pub fn own_gauge_layers(p: &mut Painter<'_>, r: Rect, layers: &[(f32, Argb)]) -> bool {
    let (Some(left), Some(strip)) = (
        p.art.piece("gauge.frame.left", 1.0),
        p.art.piece("gauge.fill", 1.0),
    ) else {
        return false;
    };
    let channel = p
        .art
        .piece_value("gauge.channel")
        .filter(|v| v.len() == 4)
        .unwrap_or_else(|| vec![14.0, 5.0, 14.0, 5.0]);
    let kk = r.h / left.h.max(1.0);
    let inner = Rect::new(
        r.x + channel[0] * kk,
        r.y + channel[1] * kk,
        r.w - (channel[0] + channel[2]) * kk,
        r.h - (channel[1] + channel[3]) * kk,
    );
    p.fill(inner, 0xAA08_0A0C);
    let fk = inner.h / strip.h.max(1.0);
    if let Some(strip) = p.art.piece("gauge.fill", fk) {
        for (fill, colour) in layers {
            let fill = fill.clamp(0.0, 1.0);
            if fill > 0.0 {
                let shown = Rect::new(inner.x, inner.y, inner.w * fill, inner.h);
                p.tiled(&strip, shown, fk, *colour);
            }
        }
    }
    p.halves("gauge.frame", r, WHITE)
}

/// A check box: a small dark box with a cream tick. The new state when it is clicked.
pub fn checkbox(p: &mut Painter<'_>, ctx: &mut Ctx<'_>, r: Rect, on: bool) -> Option<bool> {
    let k = p.scale;
    let pal = *p.art.palette();
    // On whole pixels, so the frame's edges each land on a full pixel.
    let side = (pal.check_side * k).round();
    let b = Rect::new(r.x.round(), (r.y + (r.h - side) / 2.0).round(), side, side);
    let over = ctx.over(&b);
    // The skin's own box drawn whole in each state, its mark in the picture: off and on, each
    // pressed while the pointer holds it.
    if let (Some(off), Some(lit)) = (p.piece("control.box"), p.piece("control.box-on")) {
        let held = over && ctx.input.down[0];
        let piece = match (on, held) {
            (false, true) => p.piece("control.box-pressed").unwrap_or(off),
            (true, true) => p.piece("control.box-on-pressed").unwrap_or(lit),
            (false, false) => off,
            (true, false) => lit,
        };
        p.sprite(&piece, b, WHITE);
        return (over && ctx.input.clicked(&b)).then_some(!on);
    }
    let frame = p
        .piece(if over {
            "control.box-hover"
        } else {
            "control.box"
        })
        .or_else(|| p.piece(if over { "slot.hover" } else { "slot.empty" }));
    if let Some(frame) = frame {
        // The own art: the slot's frame, small, its well dark, the check mark in it when on.
        p.fill(b.inset(2.0 * k), 0x9608_0A0C);
        p.sprite(&frame, b, WHITE);
        if on {
            if let Some(mark) = p.piece("control.check") {
                p.sprite(&mark, b.inset(2.0 * k), WHITE);
            }
        }
        return (over && ctx.input.clicked(&b)).then_some(!on);
    }
    p.fill(b, if over { pal.check_over } else { pal.check });
    p.fill(Rect::new(b.x, b.y, b.w, 1.0), pal.check_rule);
    if pal.check_frame >> 24 != 0 {
        p.outline(b, 1.0_f32.max(k.floor()), pal.check_frame);
    }
    if on {
        p.fill(b.inset(pal.check_inset * k), pal.check_mark);
    }
    (over && ctx.input.clicked(&b)).then_some(!on)
}

/// A check box that cannot be changed now, greyed: its box dim, and its tick, where it is
/// ticked, faint, since what it ticks is not drawn.
pub fn checkbox_greyed(p: &mut Painter<'_>, r: Rect, on: bool) {
    let k = p.scale;
    // The skin's own box drawn whole: its picture for a box that cannot be used, else its off or
    // on picture dimmed.
    if let (Some(off), Some(lit)) = (p.piece("control.box"), p.piece("control.box-on")) {
        let side = (p.art.palette().check_side * k).round();
        let b = Rect::new(r.x.round(), (r.y + (r.h - side) / 2.0).round(), side, side);
        match p.piece("control.box-disabled") {
            Some(greyed) if !on => p.sprite(&greyed, b, WHITE),
            _ => p.sprite(if on { &lit } else { &off }, b, 0x80FF_FFFF),
        }
        return;
    }
    let side = (20.0 * k).round();
    let b = Rect::new(r.x.round(), (r.y + (r.h - side) / 2.0).round(), side, side);
    if let Some(frame) = p.piece("control.box").or_else(|| p.piece("slot.empty")) {
        p.fill(b.inset(2.0 * k), 0x9608_0A0C);
        p.sprite(&frame, b, 0x80FF_FFFF);
        if on {
            if let Some(mark) = p.piece("control.check") {
                p.sprite(&mark, b.inset(2.0 * k), 0x50FF_FFFF);
            }
        }
        return;
    }
    p.fill(b, 0xFF18_1612);
    p.fill(Rect::new(b.x, b.y, b.w, 1.0), 0xFF64_5A40);
    if on {
        p.fill(b.inset(5.0 * k), 0xFF5A_554C);
    }
}

/// A slider: a thin track, its fill, the knob and the value. The new value while it is dragged.
pub fn slider(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    r: Rect,
    value: f32,
    lo: f32,
    hi: f32,
) -> Option<f32> {
    slider_shown(p, ctx, r, value, lo, hi, false)
}

/// A [`slider`] whose value is shown as a whole number, however short its range.
pub fn slider_whole(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    r: Rect,
    value: f32,
    lo: f32,
    hi: f32,
) -> Option<f32> {
    slider_shown(p, ctx, r, value, lo, hi, true)
}

fn slider_shown(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    r: Rect,
    value: f32,
    lo: f32,
    hi: f32,
    whole: bool,
) -> Option<f32> {
    let k = p.scale;
    let span = (hi - lo).max(f32::EPSILON);
    let t = ((value - lo) / span).clamp(0.0, 1.0);
    let track = Rect::new(r.x, r.y, r.w - 60.0 * k, r.h);
    let style = TextStyle::new(Family::Body, 12.0, ctx.colours.text()).edge(ctx.colours.edge());
    let shown = if whole || span > 20.0 {
        format!("{value:.0}")
    } else {
        format!("{value:.2}")
    };
    p.text_in(
        &style,
        Rect::new(track.right() + 10.0 * k, r.y, 50.0 * k, r.h),
        Align::Left,
        &shown,
    );
    let t = track_slider(p, ctx, track, t)?;
    let v = lo + t * span;
    ((v - value).abs() > span / 1000.0).then_some(v)
}

/// A slider's track, its fill and its knob across `r`, at `t` from `0` (left) to `1` (right).
/// Where along it the pointer holds it, while it does.
pub fn track_slider(p: &mut Painter<'_>, ctx: &mut Ctx<'_>, r: Rect, t: f32) -> Option<f32> {
    let k = p.scale;
    let t = t.clamp(0.0, 1.0);
    if let (Some(groove), Some(knob)) = (p.piece("slider.track"), p.piece("slider.knob")) {
        // The skin's own slider: its track stretched along, as tall as its picture, and its knob
        // standing on it at the value, keeping its shape.
        let gh = (groove.h * k).min(r.h);
        let kh = (knob.h * k).min(r.h);
        let kw = knob.w * kh / knob.h.max(1.0);
        let track = Rect::new(r.x, r.y + (r.h - gh) / 2.0, r.w, gh);
        p.sprite(&groove, track, WHITE);
        let (x0, x1) = (track.x + kw / 2.0, track.right() - kw / 2.0);
        let kx = x0 + (x1 - x0) * t;
        p.sprite(
            &knob,
            Rect::new(kx - kw / 2.0, r.y + (r.h - kh) / 2.0, kw, kh),
            WHITE,
        );
        let hit = Rect::new(track.x - 8.0 * k, r.y, track.w + 16.0 * k, r.h);
        note_slider(ctx, hit, x0, x1, t);
        if hold(ctx, hit) {
            return Some(((ctx.input.mouse.0 - x0) / (x1 - x0).max(1.0)).clamp(0.0, 1.0));
        }
        return None;
    }
    if p.art.has_piece("gauge.frame.left") && p.art.has_piece("control.knob") {
        // The own art: the gauge as the track, filled to the value in bronze, the knob on it.
        let gh = (r.h * 0.8).min(20.0 * k);
        let track = Rect::new(r.x, r.y + (r.h - gh) / 2.0, r.w, gh);
        own_gauge_layers(p, track, &[(t, 0xFFC8_A060)]);
        let channel = p
            .art
            .piece_value("gauge.channel")
            .filter(|v| v.len() == 4)
            .unwrap_or_else(|| vec![14.0, 5.0, 14.0, 5.0]);
        let kk = gh / 20.0;
        let (x0, x1) = (track.x + channel[0] * kk, track.right() - channel[2] * kk);
        let ks = gh * 1.2;
        if let Some(knob) = p.piece("control.knob") {
            let kx = x0 + (x1 - x0) * t;
            p.sprite(
                &knob,
                Rect::new(kx - ks / 2.0, r.y + r.h / 2.0 - ks / 2.0, ks, ks),
                WHITE,
            );
        }
        let hit = Rect::new(track.x - 8.0 * k, r.y, track.w + 16.0 * k, r.h);
        note_slider(ctx, hit, x0, x1, t);
        if hold(ctx, hit) {
            return Some(((ctx.input.mouse.0 - x0) / (x1 - x0).max(1.0)).clamp(0.0, 1.0));
        }
        return None;
    }
    let pal = *p.art.palette();
    let track = Rect::new(r.x, r.y + r.h / 2.0 - 3.0 * k, r.w, 6.0 * k);
    p.fill(track, pal.track);
    p.fill(
        Rect::new(track.x, track.y, track.w * t, track.h),
        pal.track_fill,
    );
    knob(
        p,
        (track.x + track.w * t, r.y + r.h / 2.0),
        (KNOB * k).round(),
    );
    let hit = Rect::new(track.x - 8.0 * k, r.y, track.w + 16.0 * k, r.h);
    note_slider(ctx, hit, track.x, track.right(), t);
    if hold(ctx, hit) {
        return Some(((ctx.input.mouse.0 - track.x) / track.w).clamp(0.0, 1.0));
    }
    None
}

/// A slider knob's most width and height, in points.
const KNOB: f32 = 16.0;

/// A slider's round knob `side` pixels across, centred at `at`: the art's own, else a disc.
fn knob(p: &mut Painter<'_>, at: (f32, f32), side: f32) {
    let r = Rect::new(
        (at.0 - side / 2.0).round(),
        (at.1 - side / 2.0).round(),
        side,
        side,
    );
    if let Some(piece) = p.piece("control.knob") {
        p.sprite(&piece, r, WHITE);
        return;
    }
    let colour = p.art.palette().knob;
    let disc = p.art.cached("kit.knob.disc", || {
        let mut c = crate::vector::Canvas::new();
        c.add_circle_filled((32.0, 32.0), 32.0, WHITE, 64);
        Some(crate::vector::rasterise(&c.ops, (0.0, 0.0), 64, 64))
    });
    match disc {
        Some(s) => p.sprite(&s, r, colour),
        None => p.fill(r, colour),
    }
}

/// Note a slider for the pad's focus: left and right move its knob along `x0` to `x1`.
fn note_slider(ctx: &mut Ctx<'_>, hit: Rect, x0: f32, x1: f32, t: f32) {
    let input = &mut *ctx.input;
    input.nav.note(
        hit,
        crate::nav::Kind::Slider { x0, x1, t },
        &input.occluders,
    );
}

/// Whether the control over `hit` holds the pointer this frame: from a press on it until the
/// left button comes up, wherever the pointer goes meanwhile.
fn hold(ctx: &mut Ctx<'_>, hit: Rect) -> bool {
    let key = (u64::from(hit.x.to_bits()) << 32) | u64::from(hit.y.to_bits() ^ hit.w.to_bits());
    if !ctx.input.down[0] && ctx.input.held == Some(key) {
        ctx.input.held = None;
    }
    let holding = ctx.input.held == Some(key) && ctx.input.down[0];
    if holding || (ctx.over(&hit) && ctx.input.pressed[0]) {
        ctx.input.held = Some(key);
        ctx.input.pressed[0] = false;
        ctx.input.captured = true;
        return true;
    }
    false
}

/// A choice stepped through with arrows at either end of its field. The index chosen when an
/// arrow is clicked.
pub fn stepper(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    r: Rect,
    names: &[&str],
    at: usize,
) -> Option<usize> {
    if names.is_empty() {
        return None;
    }
    let n = names.len();
    let at = at.min(n - 1);
    step_field(p, ctx, r, names[at], (true, true), false).map(|step| {
        if step < 0 {
            (at + n - 1) % n
        } else {
            (at + 1) % n
        }
    })
}

/// A value in a field over `r` between two square step boxes as tall as it, arrows on them, or
/// minus and plus with `signs`; each usable where `usable` says (left, right). -1 or 1 when the
/// left or right box is clicked.
pub fn step_field(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    r: Rect,
    text: &str,
    usable: (bool, bool),
    signs: bool,
) -> Option<i32> {
    let k = p.scale;
    let (field, tuck) = step_ground(p, ctx, r, usable);
    let any = usable.0 || usable.1;
    let colour = if any {
        ctx.colours.text()
    } else {
        p.art.palette().label_disabled
    };
    // The dropdown's size, stepped down to fit before the text is cut.
    let room = field.w - 2.0 * tuck - 6.0 * k;
    let mut points = 13.0;
    let mut style = TextStyle::new(Family::Body, points, colour).edge(ctx.colours.edge());
    while points > 11.0 && p.measure(&style, text) > room {
        points -= 0.5;
        style = TextStyle::new(Family::Body, points, colour).edge(ctx.colours.edge());
    }
    let shown = p.fit(&style, text, room);
    p.text_in(&style, field, Align::Centre, &shown);
    step_boxes(p, ctx, r, usable, signs)
}

/// A number over `r` within `range` ([`crate::number`]): a minus box, the number with `unit`
/// after it and a plus box, on the stepper's square boxes. The number to set, on the frame it
/// changes.
pub fn number_field(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    r: Rect,
    value: f64,
    range: crate::number::Range,
    unit: &str,
    usable: bool,
) -> Option<f64> {
    number_field_keyed(p, ctx, r, 0, value, range, unit, usable)
}

/// [`number_field`] known by `id` while it has the keyboard, wherever it is drawn, rather than by
/// its place.
#[allow(clippy::too_many_arguments)]
pub fn number_field_keyed(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    r: Rect,
    id: u32,
    value: f64,
    range: crate::number::Range,
    unit: &str,
    usable: bool,
) -> Option<f64> {
    step_ground(p, ctx, r, (usable, usable));
    let key = if id == 0 {
        crate::edit::line_key(r, NUMBER_KEY)
    } else {
        number_key(id)
    };
    let mut face = KitNumber { p, ctx };
    crate::number::field(&mut face, key, r, value, range, unit, usable)
}

/// What a kit number is known by, mixed into its place.
const NUMBER_KEY: u32 = 0x4E55_4D42;

/// What a [`number_field_keyed`] of `id` is known by while it has the keyboard, wherever it is
/// drawn ([`crate::number::take_typed`]).
#[must_use]
pub fn number_key(id: u32) -> u64 {
    (1 << 63) | u64::from(id ^ NUMBER_KEY)
}

/// The stepper's look for a [`crate::number`] field.
struct KitNumber<'s, 'p, 'c> {
    p: &'s mut Painter<'p>,
    ctx: &'s mut Ctx<'c>,
}

impl crate::number::Face for KitNumber<'_, '_, '_> {
    fn input(&mut self) -> &mut InputFrame {
        self.ctx.input
    }

    fn time(&self) -> f64 {
        self.ctx.time
    }

    fn parts(&self, r: Rect) -> (Rect, Rect, Rect) {
        let (left, field, right, _) = step_rects(r);
        (left, field, right)
    }

    fn step_box(&mut self, b: Rect, plus: bool, usable: bool, tip: Option<&str>) -> bool {
        let over = if usable {
            self.ctx.over(&b)
        } else {
            self.ctx.stop(&b);
            false
        };
        let pressed = over && self.ctx.input.down[0];
        step_box(self.p, b, !plus, true, usable, over, pressed);
        if let Some(t) = tip.filter(|_| over) {
            self.ctx.tip(t, Vec::new());
        }
        over && self.ctx.input.clicked(&b)
    }

    fn number_box(
        &mut self,
        r: Rect,
        text: &mut String,
        unit: &str,
        focused: &mut bool,
        usable: bool,
    ) -> bool {
        use crate::edit;
        use crate::input::vk;
        let (p, ctx) = (&mut *self.p, &mut *self.ctx);
        let k = p.scale;
        let tuck = (r.h / 16.0).round().max(1.0);
        let inner = r.inset(tuck + 3.0 * k);
        let inner = Rect::new(inner.x, r.y, inner.w, r.h);
        let colour = if usable {
            ctx.colours.text()
        } else {
            p.art.palette().label_disabled
        };
        let mut pressed_in = false;
        if usable {
            let input = &mut *ctx.input;
            input.nav.note(r, crate::nav::Kind::Text, &input.occluders);
            if ctx.input.pressed[0] {
                if ctx.input.hover(&r) {
                    *focused = true;
                    pressed_in = true;
                    ctx.input.pressed[0] = false;
                    ctx.input.captured = true;
                } else {
                    *focused = false;
                }
            }
            ctx.over_quiet(&r);
        }
        let unit_style =
            TextStyle::new(Family::Body, 11.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let unit_w = if unit.is_empty() {
            0.0
        } else {
            p.measure(&unit_style, unit) + 3.0 * k
        };
        if !*focused {
            // The dropdown's size, stepped down to fit before the text is cut.
            let room = inner.w - unit_w;
            let mut points = 13.0;
            let mut style = TextStyle::new(Family::Body, points, colour).edge(ctx.colours.edge());
            while points > 11.0 && p.measure(&style, text) > room {
                points -= 0.5;
                style = TextStyle::new(Family::Body, points, colour).edge(ctx.colours.edge());
            }
            let shown = p.fit(&style, text, room);
            let w = p.measure(&style, &shown);
            let x = (inner.x + (inner.w - w - unit_w) / 2.0).round();
            p.text_in(&style, Rect::new(x, r.y, w + 1.0, r.h), Align::Left, &shown);
            if unit_w > 0.0 {
                let ux = x + w + 3.0 * k;
                p.text_in(
                    &unit_style,
                    Rect::new(ux, r.y, unit_w, r.h),
                    Align::Left,
                    unit,
                );
            }
            return false;
        }
        ctx.input.text_focus = true;
        let style = TextStyle::new(Family::Body, 13.0, colour).edge(ctx.colours.edge());
        let w = p.measure(&style, text);
        let room = inner.w - unit_w;
        let area = if w + 3.0 * k >= room {
            Rect::new(inner.x, inner.y, room, inner.h)
        } else {
            Rect::new(
                (inner.x + (inner.w - w - unit_w) / 2.0).round(),
                inner.y,
                w + 3.0 * k,
                inner.h,
            )
        };
        edit::begin(ctx.input, edit::line_key(r, NUMBER_KEY), text);
        let double = pressed_in && ctx.input.double;
        edit::pointer(p, ctx.input, &style, text, area, pressed_in, double);
        edit::keys(ctx.input, text, 16);
        let entered = ctx.input.take_key(vk::ENTER);
        if ctx.input.take_key(vk::ESCAPE) {
            *focused = false;
        }
        let top = p.text_top(&style, r.y, r.h);
        let caret_top = (r.y + (r.h - p.line_height(&style)) / 2.0).round();
        let blink = (ctx.time * 2.0).fract() < 0.5;
        let drawn = edit::draw(
            p,
            &mut ctx.input.edit,
            &style,
            text,
            area,
            top,
            caret_top,
            blink,
        );
        if unit_w > 0.0 {
            let ux = (area.x + drawn.min(area.w) + 3.0 * k).round();
            p.text_in(
                &unit_style,
                Rect::new(ux, r.y, unit_w, r.h),
                Align::Left,
                unit,
            );
        }
        entered
    }
}

/// What a [`step_slider`] was asked for this frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum StepSlide {
    /// One step down (`-1`, the minus box) or up (`1`, the plus box).
    Step(i32),
    /// A place along the track, 0 at the left and 1 at the right, where the knob is held.
    To(f32),
}

/// A slider in a [`step_field`]'s frame over `r`: a minus box, a track in the field with its
/// knob at `t` (from 0 at the left to 1 at the right), and a plus box; each box usable where
/// `usable` says (left, right). A box clicked steps; the knob or the track pressed or dragged
/// goes there.
pub fn step_slider(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    r: Rect,
    t: f32,
    usable: (bool, bool),
) -> Option<StepSlide> {
    let k = p.scale;
    let t = t.clamp(0.0, 1.0);
    let (field, tuck) = step_ground(p, ctx, r, usable);
    let pal = *p.art.palette();
    // The track along the field's middle, filled to the knob, the round knob standing on it.
    let inner = field.inset(tuck + 6.0 * k);
    let groove_h = (4.0 * k).round().max(2.0);
    let side = (field.h - 2.0 * tuck - 6.0 * k)
        .min(KNOB * k)
        .max(groove_h * 2.0)
        .round();
    let (x0, x1) = (inner.x + side / 2.0, inner.right() - side / 2.0);
    let groove = Rect::new(
        x0,
        (field.y + (field.h - groove_h) / 2.0).round(),
        (x1 - x0).max(0.0),
        groove_h,
    );
    p.fill(groove, pal.track);
    p.fill(
        Rect::new(groove.x, groove.y, groove.w * t, groove.h),
        pal.track_fill,
    );
    let kx = x0 + (x1 - x0) * t;
    knob(p, (kx, field.y + field.h / 2.0), side);
    let step = step_boxes(p, ctx, r, usable, true).map(StepSlide::Step);
    let hit = Rect::new(field.x, r.y, field.w, r.h);
    note_slider(ctx, hit, x0, x1, t);
    if step.is_none() && hold(ctx, hit) {
        let at = ((ctx.input.mouse.0 - x0) / (x1 - x0).max(1.0)).clamp(0.0, 1.0);
        return Some(StepSlide::To(at));
    }
    step
}

/// Where a [`step_field`]'s or a [`step_slider`]'s boxes over `r` stand: the left (minus) box,
/// then the right (plus) one, for their tooltips.
#[must_use]
pub fn step_box_rects(r: Rect) -> (Rect, Rect) {
    let (left, _, right, _) = step_rects(r);
    (left, right)
}

/// Where a [`number_field`]'s number stands over `r`, between its boxes: what the pad's focus
/// rests on.
#[must_use]
pub fn number_box_rect(r: Rect) -> Rect {
    step_rects(r).1
}

/// The square boxes at either end of `r`, and the field between them.
fn step_rects(r: Rect) -> (Rect, Rect, Rect, f32) {
    // Whole pixels, so the boxes and the field share their top and foot exactly.
    let (x, y, h) = (r.x.round(), r.y.round(), r.h.round());
    let side = h.min((r.w / 3.0).floor());
    let left = Rect::new(x, y, side, h);
    let right = Rect::new((r.right() - side).round(), y, side, h);
    // The field runs from box to box, its own side rules tucked under their frames, so the three
    // read as one control.
    let tuck = (side / 16.0).round().max(1.0);
    let field = Rect::new(
        left.right() - tuck,
        y,
        (right.x - left.right() + 2.0 * tuck).max(0.0),
        h,
    );
    (left, field, right, tuck)
}

/// The field of a stepped control over `r`, lit under the pointer while a box is usable: where
/// it is, and how far its side rules tuck under the boxes.
fn step_ground(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    r: Rect,
    usable: (bool, bool),
) -> (Rect, f32) {
    let (_, field, _, tuck) = step_rects(r);
    let (y, h) = (field.y, field.h);
    // The field's art keeps clear rows above and below its frame (of its 24): drawn over them, so
    // its frame meets the boxes' top and foot.
    let ground = if p.art.has_piece("field.mid") {
        let unit = h / (24.0 - FIELD_CLEAR.0 - FIELD_CLEAR.1);
        Rect::new(
            field.x,
            y - FIELD_CLEAR.0 * unit,
            field.w,
            h + (FIELD_CLEAR.0 + FIELD_CLEAR.1) * unit,
        )
    } else {
        field
    };
    field_ground(p, ground, (usable.0 || usable.1) && ctx.input.hover(&r));
    (field, tuck)
}

/// The step boxes at either end of `r`, arrows on them or minus and plus with `signs`, each
/// usable where `usable` says. -1 or 1 when the left or right box is clicked.
fn step_boxes(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    r: Rect,
    usable: (bool, bool),
    signs: bool,
) -> Option<i32> {
    let (left, _, right, _) = step_rects(r);
    let mut step = None;
    for (b, back, on) in [(left, true, usable.0), (right, false, usable.1)] {
        let over = if on {
            ctx.over(&b)
        } else {
            ctx.stop(&b);
            false
        };
        step_box(p, b, back, signs, on, over, over && ctx.input.down[0]);
        if over && ctx.input.clicked(&b) {
            step = Some(if back { -1 } else { 1 });
        }
    }
    step
}

/// The clear rows above and below the frame of the own field's art, of its 24.
const FIELD_CLEAR: (f32, f32) = (0.85, 1.0);

/// A square step box over `b`: the scrollbar's arrow button turned to point left when `back`,
/// else right, or with `signs` the same box with a minus or a plus on its plain middle; a plain
/// button where the skin has no such art.
fn step_box(
    p: &mut Painter<'_>,
    b: Rect,
    back: bool,
    signs: bool,
    on: bool,
    over: bool,
    pressed: bool,
) {
    // Greyed by shade, not by fading, so nothing under the box shows through it.
    let tint = if !on {
        0xFF70_7070
    } else if pressed {
        0xFFB0_B0B0
    } else if over {
        0xFFFF_F0D0
    } else {
        WHITE
    };
    let piece = p
        .art
        .piece("scroll.down", 1.0)
        .and_then(|probe| p.art.piece("scroll.down", b.w / probe.w.max(1.0)));
    if let Some(piece) = piece {
        if !signs {
            let turn = if back {
                std::f32::consts::FRAC_PI_2
            } else {
                -std::f32::consts::FRAC_PI_2
            };
            p.sprite_turned(&piece, b, tint, turn);
            return;
        }
        p.sprite(&piece, b, tint);
        // The arrow hidden under the box's own ground, taken from the band just above it.
        let (u, v) = (b.w / piece.w.max(1.0), b.h / piece.h.max(1.0));
        let middle = Rect::new(b.x + 3.6 * u, b.y + 4.6 * v, 8.8 * u, 7.4 * v);
        p.sprite(&piece.sub(3.6, 4.2, 8.8, 0.5), middle, tint);
        let gold = if !on {
            0xFF6A_5838
        } else if over {
            0xFFF0_C070
        } else {
            0xFFC8_9650
        };
        sign_bars(p, b, back, gold, pressed);
        return;
    }
    let pal = *p.art.palette();
    plain_face(p, b, &pal, pressed, over);
    let colour = if !on {
        pal.label_disabled
    } else if over {
        pal.label_lit
    } else {
        pal.label
    };
    if signs {
        sign_bars(p, b, back, colour, pressed);
    } else {
        let h = (b.h * 0.42).round().max(3.0);
        let w = (h * 0.6).round().max(2.0);
        let dip = if pressed { 1.0 } else { 0.0 };
        let mark = Rect::new(
            (b.x + (b.w - w) / 2.0).round(),
            (b.y + (b.h - h) / 2.0 + dip).round(),
            w,
            h,
        );
        side_arrow(p, mark, back, colour);
    }
}

/// A minus (when `minus`) or a plus centred in `b`, in `colour` over a dark edge.
fn sign_bars(p: &mut Painter<'_>, b: Rect, minus: bool, colour: Argb, pressed: bool) {
    let long = (b.w * 0.44).round().max(3.0);
    let thick = (b.w * 0.14).round().max(1.0);
    let (cx, cy) = (
        (b.x + b.w / 2.0).round(),
        (b.y + b.h / 2.0 + if pressed { 1.0 } else { 0.0 }).round(),
    );
    let across = Rect::new(
        cx - (long / 2.0).round(),
        cy - (thick / 2.0).round(),
        long,
        thick,
    );
    let down = Rect::new(
        cx - (thick / 2.0).round(),
        cy - (long / 2.0).round(),
        thick,
        long,
    );
    let edge = 0xC010_0C08 & (colour | 0x00FF_FFFF);
    let bars: &[Rect] = if minus { &[across] } else { &[across, down] };
    for bar in bars {
        p.fill(bar.inset(-1.0), edge);
    }
    for bar in bars {
        p.fill(*bar, colour);
    }
}

/// An arrow filling `r` pointing left when `back`, else right: a triangle of columns.
pub fn side_arrow(p: &mut Painter<'_>, r: Rect, back: bool, colour: Argb) {
    let cols = r.w.round().max(1.0);
    let mut x = 0.0;
    while x < cols {
        let t = if back {
            (x + 1.0) / cols
        } else {
            1.0 - x / cols
        };
        let half = r.h / 2.0 * t;
        p.fill(
            Rect::new((r.x + x).round(), r.y + r.h / 2.0 - half, 1.0, half * 2.0),
            colour,
        );
        x += 1.0;
    }
}

/// A dropdown box over `r`: the field with `name` in it and the down arrow at its right end, lit
/// while its list is `open`. `true` when it is clicked (to open or close its list).
pub fn dropdown_box(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    r: Rect,
    name: &str,
    open: bool,
    enabled: bool,
) -> bool {
    let k = p.scale;
    let over = if enabled {
        ctx.over(&r)
    } else {
        ctx.stop(&r);
        false
    };
    let lit = open || over;
    let pal = *p.art.palette();
    field_ground(p, r, lit);
    let side = r.h;
    dropdown_arrow(
        p,
        Rect::new(r.right() - side, r.y, side, side),
        lit,
        enabled,
    );
    let colour = if enabled {
        ctx.colours.text()
    } else {
        pal.label_disabled
    };
    let style = TextStyle::new(Family::Body, 13.0, colour).edge(ctx.colours.edge());
    let room = Rect::new(r.x + 8.0 * k, r.y, r.w - side - 12.0 * k, r.h);
    let shown = p.fit(&style, name, room.w);
    p.text_in(&style, room, Align::Left, &shown);
    enabled && over && ctx.input.clicked(&r)
}

/// A dropdown's down arrow over the square `arrow` at a field's right end: the skin's own field
/// arrow, else its down-arrow button, else the track's lower cap, else a drawn mark.
fn dropdown_arrow(p: &mut Painter<'_>, arrow: Rect, lit: bool, enabled: bool) {
    let pal = *p.art.palette();
    let side = arrow.h;
    let tint = if !enabled {
        0x70FF_FFFF
    } else if lit {
        0xFFFF_F0D0
    } else {
        WHITE
    };
    let arrow_piece = if p.art.has_piece("field.arrow") {
        "field.arrow"
    } else {
        "scroll.down"
    };
    let drawn = p
        .art
        .piece(arrow_piece, 1.0)
        .and_then(|probe| p.art.piece(arrow_piece, side / probe.w.max(1.0)))
        .map(|piece| {
            let h = side * piece.h / piece.w.max(1.0);
            p.sprite(
                &piece,
                Rect::new(arrow.x, arrow.y + (side - h) / 2.0, side, h),
                tint,
            );
        });
    let drawn = drawn.or_else(|| {
        p.art.piece("scroll.track-bottom", 1.0).and_then(|probe| {
            let cap = p
                .art
                .piece_value("scroll.cap")
                .and_then(|v| v.first().copied())
                .unwrap_or(probe.w);
            let kk = side / probe.w.max(1.0);
            let piece = p.art.piece("scroll.track-bottom", kk)?;
            let part = piece.sub(0.0, piece.h - cap, piece.w, cap);
            p.sprite(&part, arrow, tint);
            Some(())
        })
    });
    if drawn.is_none() {
        if pal.drawn_arrows {
            down_arrow(p, arrow.inset(arrow.h * 0.3), pal.label);
        } else {
            let style = TextStyle::new(Family::Body, 11.0, pal.label).edge(pal.edge);
            p.text_in(&style, arrow, Align::Centre, "\u{25BC}");
        }
    }
}

/// What a [`combo_box`] did this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Combo {
    /// Enter was pressed in its text.
    pub enter: bool,
    /// Its arrow was clicked, or Down pressed in its text while its list is shut: open or shut it.
    pub toggle: bool,
}

/// A text box over `r` with a dropdown's down arrow inside its right end, lit while its list is
/// `open`: typing edits `text` as in [`text_box`], and a click on the arrow gives it the keyboard
/// and asks for its list. The list is the caller's ([`dropdown_list`] under `r`).
pub fn combo_box(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    r: Rect,
    text: &mut String,
    focus: &mut u32,
    id: u32,
    open: bool,
) -> Combo {
    let side = r.h;
    let arrow = Rect::new(r.right() - side, r.y, side, side);
    let over = ctx.over(&arrow);
    let mut toggle = false;
    if over && ctx.input.pressed[0] {
        // Taken here, so the text keeps the keyboard.
        ctx.input.pressed[0] = false;
        ctx.input.captured = true;
        *focus = id;
        toggle = true;
    }
    let enter = text_box_shown(p, ctx, r, text, focus, id, Align::Left, 64, false, side, "");
    if !open && *focus == id && ctx.input.take_key(crate::input::vk::DOWN) {
        toggle = true;
    }
    dropdown_arrow(p, arrow, open || over, true);
    Combo { enter, toggle }
}

/// A field's ground over `r`, as a dropdown's box is drawn: the skin's own field where it has
/// one, else the palette's field inside its rule; brighter while `lit`.
pub fn field_ground(p: &mut Painter<'_>, r: Rect, lit: bool) {
    if p.halves("field", r, if lit { WHITE } else { 0xD0FF_FFFF }) {
        return;
    }
    let pal = *p.art.palette();
    p.fill(r, if lit { pal.field_lit } else { pal.field });
    p.outline(
        r,
        1.0_f32.max(p.scale),
        if lit {
            pal.field_rule_lit
        } else {
            pal.field_rule
        },
    );
}

/// A down arrow filling `r`: a triangle of rows, widest at its top, drawn a pixel row at a time.
pub fn down_arrow(p: &mut Painter<'_>, r: Rect, colour: Argb) {
    let rows = r.h.round().max(1.0);
    let mut y = 0.0;
    while y < rows {
        let half = r.w / 2.0 * (1.0 - y / rows);
        p.fill(
            Rect::new(r.x + r.w / 2.0 - half, (r.y + y).round(), half * 2.0, 1.0),
            colour,
        );
        y += 1.0;
    }
}

/// An up arrow filling `r`: a [`down_arrow`] turned over, widest at its foot.
pub fn up_arrow(p: &mut Painter<'_>, r: Rect, colour: Argb) {
    let rows = r.h.round().max(1.0);
    let mut y = 0.0;
    while y < rows {
        let half = r.w / 2.0 * ((y + 1.0) / rows);
        p.fill(
            Rect::new(r.x + r.w / 2.0 - half, (r.y + y).round(), half * 2.0, 1.0),
            colour,
        );
        y += 1.0;
    }
}

/// The most rows a dropdown's list shows at once; a longer list scrolls.
pub const DROPDOWN_ROWS: usize = 10;

/// Where the list of a dropdown box over `anchor` opens with `count` choices: under the box, or
/// over it when there is not room below on the screen.
#[must_use]
pub fn dropdown_list_rect(p: &Painter<'_>, anchor: Rect, count: usize) -> Rect {
    let k = p.scale;
    let row = dropdown_row_height(p, anchor);
    #[allow(clippy::cast_precision_loss)]
    let h = row * count.clamp(1, DROPDOWN_ROWS) as f32 + 6.0 * k;
    let below = anchor.bottom() + 2.0 * k;
    let y = if below + h <= p.screen.1 || anchor.y - h - 2.0 * k < 0.0 {
        below
    } else {
        anchor.y - h - 2.0 * k
    };
    Rect::new(anchor.x, y, anchor.w, h)
}

fn dropdown_row_height(p: &Painter<'_>, anchor: Rect) -> f32 {
    anchor.h.max(24.0 * p.scale)
}

/// The open list of a dropdown box over `anchor`, drawn over everything drawn before it: the
/// plain dark ground, a row for each of `names`, `at` marked; the wheel moves `top`, the first
/// row shown, through a long list. The choice clicked; a press on the list is taken, so it acts
/// on nothing under it.
pub fn dropdown_list(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    anchor: Rect,
    names: &[&str],
    at: usize,
    top: &mut usize,
) -> Option<usize> {
    dropdown_list_greyed(p, ctx, anchor, names, at, top, &[]).0
}

/// [`dropdown_list`] with the rows `greyed` says drawn dim, still to be clicked; also the row
/// under the pointer, for its tooltip.
pub fn dropdown_list_greyed(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    anchor: Rect,
    names: &[&str],
    at: usize,
    top: &mut usize,
    greyed: &[bool],
) -> (Option<usize>, Option<usize>) {
    let k = p.scale;
    let r = dropdown_list_rect(p, anchor, names.len());
    // Past its window's edge it stands over the windows under that one too.
    ctx.input.popup(r);
    // The open list is a box of its own for the pad's focus, which starts on the choice shown;
    // the pad's cancel (Escape) closes it.
    ctx.input
        .nav
        .layer(r, "Dropdown", crate::nav::PanelKind::Box);
    let row_h = dropdown_row_height(p, anchor);
    let shown = names.len().min(DROPDOWN_ROWS);
    let last = names.len().saturating_sub(shown);
    if ctx.input.hover(&r) && ctx.input.wheel != 0.0 {
        let step = if ctx.input.wheel > 0.0 { -1 } else { 1 };
        *top = top.saturating_add_signed(step).min(last);
        ctx.input.wheel = 0.0;
    }
    if ctx.input.pad.fingers && last > 0 {
        // Swiped anywhere on it; a little past its right edge too, where a finger on the bar is.
        let area = Rect::new(r.x, r.y, r.w + 40.0 * k, r.h);
        if let Some((_, by)) = ctx.input.pad.scroll_list.filter(|(at, _)| *at == area) {
            ctx.input.pad.scroll_list = None;
            ctx.input.pad.swiped += by / row_h;
            #[allow(clippy::cast_possible_truncation)] // a few rows
            let rows = ctx.input.pad.swiped.trunc() as isize;
            #[allow(clippy::cast_precision_loss)] // a few rows
            {
                ctx.input.pad.swiped -= rows as f32;
            }
            *top = top.saturating_add_signed(rows).min(last);
        }
        ctx.input.nav.list(area, true, true, &[]);
    }
    *top = (*top).min(last);
    // Opaque, so nothing of the page under it shows through.
    let pal = *p.art.palette();
    p.fill(r, pal.list_ground);
    plain_ground(p, r);
    let style = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(ctx.colours.edge());
    let dim = TextStyle::new(Family::Body, 13.0, ctx.colours.dim()).edge(ctx.colours.edge());
    let mut act = None;
    let mut hovered = None;
    for (n, i) in (*top..*top + shown).enumerate() {
        #[allow(clippy::cast_precision_loss)]
        let row = Rect::new(
            r.x + 3.0 * k,
            r.y + 3.0 * k + n as f32 * row_h,
            r.w - 6.0 * k,
            row_h,
        );
        let over = ctx.over(&row);
        if i == at {
            ctx.input.nav.home(row);
        }
        if i == at {
            list_highlight(p, row, true);
        } else if over {
            p.fill(row, pal.row_hover);
        }
        let style = if greyed.get(i).copied().unwrap_or(false) {
            &dim
        } else {
            &style
        };
        let label = p.fit(style, names[i], row.w - 16.0 * k);
        p.text_in(style, row.offset(8.0 * k, 0.0), Align::Left, &label);
        if over {
            hovered = Some(i);
        }
        if over && ctx.input.clicked(&row) {
            act = Some(i);
        }
    }
    if names.len() > shown {
        // Where the rows shown are in the whole list: a thin bar down the right edge.
        let thick = if ctx.input.pad.fingers { 6.0 } else { 2.0 };
        #[allow(clippy::cast_precision_loss)]
        let (h, y) = (
            (r.h - 6.0 * k) * shown as f32 / names.len() as f32,
            (r.h - 6.0 * k) * *top as f32 / names.len() as f32,
        );
        p.fill(
            Rect::new(
                r.right() - (thick + 2.0) * k,
                r.y + 3.0 * k + y,
                thick * k,
                h,
            ),
            pal.scroll_thumb,
        );
    }
    if ctx.input.hover(&r) && (ctx.input.pressed[0] || ctx.input.pressed[1]) {
        ctx.input.pressed = [false; 3];
        ctx.input.captured = true;
    }
    ctx.input.nav.end_layer();
    (act, hovered)
}

/// Whether the open list of a dropdown box over `anchor` with `count` choices closes this frame:
/// a press anywhere off it, taken so it acts on nothing else (a press on the box itself closes
/// it too), or Escape. Asked before anything under the list is drawn.
pub fn dropdown_dismissed(p: &Painter<'_>, ctx: &mut Ctx<'_>, anchor: Rect, count: usize) -> bool {
    let r = dropdown_list_rect(p, anchor, count);
    let pressed = ctx.input.pressed[0] || ctx.input.pressed[1];
    if pressed && !r.contains(ctx.input.mouse.0, ctx.input.mouse.1) {
        ctx.input.pressed = [false; 3];
        ctx.input.captured = true;
        return true;
    }
    ctx.input.take_key(crate::input::vk::ESCAPE)
}

/// A round mark of `colour`, `radius` about `(cx, cy)`, drawn a pixel row at a time.
pub fn disc(p: &mut Painter<'_>, cx: f32, cy: f32, radius: f32, colour: Argb) {
    let mut y = (cy - radius).floor();
    while y < cy + radius {
        let dy = (y + 0.5 - cy).abs();
        let half = (radius * radius - dy * dy).max(0.0).sqrt();
        if half > 0.0 {
            p.fill(Rect::new(cx - half, y, half * 2.0, 1.0), colour);
        }
        y += 1.0;
    }
}

/// A mark of `colour` filling `r` with round ends: a circle when `r` is square.
pub fn pill(p: &mut Painter<'_>, r: Rect, colour: Argb) {
    let radius = r.h / 2.0;
    let (cy, left, right) = (r.y + radius, r.x + radius, r.right() - radius);
    if right > left {
        p.fill(Rect::new(left, r.y, right - left, r.h), colour);
    }
    let mut y = r.y.floor();
    while y < r.bottom() {
        let dy = (y + 0.5 - cy).abs();
        let half = (radius * radius - dy * dy).max(0.0).sqrt();
        if half > 0.0 {
            p.fill(Rect::new(left - half, y, half, 1.0), colour);
            p.fill(Rect::new(right.max(left), y, half, 1.0), colour);
        }
        y += 1.0;
    }
}

/// A radio button in `r` (its round mark centred down the left of `r`), set when `on`: a dark
/// well in a bronze ring, a cream dot in it when set. `true` when clicked.
pub fn radio(p: &mut Painter<'_>, ctx: &mut Ctx<'_>, r: Rect, on: bool) -> bool {
    let k = p.scale;
    let d = (18.0 * k).min(r.h).round();
    let b = Rect::new(r.x, (r.y + (r.h - d) / 2.0).round(), d, d);
    let over = ctx.over(&b);
    let (cx, cy, rr) = (b.x + d / 2.0, b.y + d / 2.0, d / 2.0);
    let rim = if over { 0xFFE8_C890 } else { 0xFFA0_7C48 };
    disc(p, cx, cy, rr, rim);
    disc(p, cx, cy, rr - 1.5_f32.max(1.5 * k), 0xFF08_0A0C);
    if on {
        disc(p, cx, cy, rr * 0.45, 0xFFEE_E1C5);
    }
    over && ctx.input.clicked(&b)
}

/// A small round "i" mark centred at `(cx, cy)`, a bronze ring round a dark well, which says a
/// tooltip is there; brightened while the pointer is over it. `true` while it is.
pub fn info_mark(p: &mut Painter<'_>, ctx: &mut Ctx<'_>, cx: f32, cy: f32) -> bool {
    let k = p.scale;
    let rr = (7.0 * k).round();
    let b = Rect::new(cx - rr, cy - rr, rr * 2.0, rr * 2.0);
    let over = ctx.over_quiet(&b);
    let (rim, ink) = if over {
        (0xFFE8_C890, 0xFFFF_F2D0)
    } else {
        (0xFFA0_7C48, 0xFFE0_C88E)
    };
    disc(p, cx, cy, rr, rim);
    disc(p, cx, cy, rr - 1.0_f32.max(k), 0xFF08_0A0C);
    // The "i" drawn, not set in a font: a round dot over a stem, both on whole pixels.
    let stem = (1.6 * k).round().max(1.0);
    let left = (cx - stem / 2.0).round();
    disc(
        p,
        left + stem / 2.0,
        (cy - 3.2 * k).round() + 0.5,
        stem * 0.65,
        ink,
    );
    p.fill(
        Rect::new(
            left,
            (cy - 1.4 * k).round(),
            stem,
            (4.6 * k).round().max(2.0),
        ),
        ink,
    );
    over
}

/// A row of radio buttons across `r`, one for each of `names`, each with its name beside its
/// mark; `at` is the one set, if any. The index clicked, mark or name.
pub fn radios(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    r: Rect,
    names: &[&str],
    at: Option<usize>,
) -> Option<usize> {
    if names.is_empty() {
        return None;
    }
    let k = p.scale;
    let style = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(ctx.colours.edge());
    #[allow(clippy::cast_precision_loss)]
    let each = r.w / names.len() as f32;
    let mut chosen = None;
    for (i, name) in names.iter().enumerate() {
        #[allow(clippy::cast_precision_loss)]
        let cell = Rect::new(r.x + i as f32 * each, r.y, each, r.h);
        if radio(p, ctx, cell, at == Some(i)) {
            chosen = Some(i);
        }
        let d = (18.0 * k).min(r.h).round();
        let label = Rect::new(cell.x + d + 6.0 * k, cell.y, cell.w - d - 6.0 * k, cell.h);
        p.text_in(&style, label, Align::Left, name);
        if ctx.over_quiet(&label) && ctx.input.clicked(&label) {
            chosen = Some(i);
        }
    }
    chosen
}

/// A check box at the left of `r` with `label` beside it, centred down `r` together. The new
/// state when the box or its label is clicked.
pub fn check_row(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    r: Rect,
    on: bool,
    style: &TextStyle,
    label: &str,
) -> Option<bool> {
    let k = p.scale;
    let changed = checkbox(p, ctx, Rect::new(r.x, r.y, 20.0 * k, r.h), on);
    let w = p.measure(style, label);
    let text = Rect::new(r.x + 28.0 * k, r.y, w.min(r.w - 28.0 * k), r.h);
    p.text_in(style, text, Align::Left, label);
    changed.or_else(|| (ctx.over_quiet(&text) && ctx.input.clicked(&text)).then_some(!on))
}

/// A [`check_row`] the player cannot change now, such as a feature the world turns off: its box
/// greyed with its tick kept, and `label` in `style` (a dim one). A click changes nothing.
pub fn check_row_greyed(p: &mut Painter<'_>, r: Rect, on: bool, style: &TextStyle, label: &str) {
    let k = p.scale;
    checkbox_greyed(p, Rect::new(r.x, r.y, 20.0 * k, r.h), on);
    let w = p.measure(style, label);
    let text = Rect::new(r.x + 28.0 * k, r.y, w.min(r.w - 28.0 * k), r.h);
    p.text_in(style, text, Align::Left, label);
}

/// What a press on the scrollbar asks for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ScrollAct {
    /// One step up (`-1`) or down (`1`): an arrow was clicked.
    Step(i32),
    /// A place along the content, 0 at the top and 1 at the end: the thumb or the track was
    /// pressed or dragged there.
    To(f32),
}

/// How wide the interface's own scrollbar is, in layout units, when its pieces are there.
#[must_use]
pub fn scrollbar_width(p: &Painter<'_>) -> Option<f32> {
    p.art.piece("scroll.track-top", 1.0).map(|s| s.w)
}

/// The interface's own scrollbar over `bar` (as tall as the area it scrolls): the track with its
/// arrow caps, and the thumb in its channel, `shown` of the content's height long and `at` of the
/// way down. `None` when its pieces are not there; else what a press on it asked for, if any.
pub fn own_scrollbar(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    bar: Rect,
    shown: f32,
    at: f32,
) -> Option<Option<ScrollAct>> {
    let top = p.art.piece("scroll.track-top", 1.0)?;
    let k = bar.w / top.w.max(1.0);
    let piece = |p: &Painter<'_>, n: &str| p.art.piece(n, k);
    let (top, mid, bottom) = (
        piece(p, "scroll.track-top")?,
        piece(p, "scroll.track-mid")?,
        piece(p, "scroll.track-bottom")?,
    );
    let (th, bh) = (top.h * k, bottom.h * k);
    p.tiled(
        &mid,
        Rect::new(bar.x, bar.y + th, bar.w, (bar.h - th - bh).max(0.0)),
        k,
        WHITE,
    );
    p.sprite(
        &top,
        Rect::new(bar.x, bar.y, bar.w, th.min(bar.h / 2.0)),
        WHITE,
    );
    p.sprite(
        &bottom,
        Rect::new(
            bar.x,
            bar.bottom() - bh.min(bar.h / 2.0),
            bar.w,
            bh.min(bar.h / 2.0),
        ),
        WHITE,
    );
    let cap = p
        .art
        .piece_value("scroll.cap")
        .and_then(|v| v.first().copied())
        .unwrap_or(top.w)
        * k;
    let side = p
        .art
        .piece_value("scroll.channel")
        .filter(|v| v.len() == 2)
        .unwrap_or_else(|| vec![top.w / 4.0, top.w / 4.0]);
    let up = Rect::new(bar.x, bar.y, bar.w, cap);
    let down = Rect::new(bar.x, bar.bottom() - cap, bar.w, cap);
    let channel = Rect::new(
        bar.x + side[0] * k,
        up.bottom(),
        bar.w - (side[0] + side[1]) * k,
        (down.y - up.bottom()).max(0.0),
    );
    // The thumb: its ends, its tile, its grip centred.
    let tk = channel.w
        / p.art
            .piece("scroll.thumb-mid", 1.0)
            .map_or(1.0, |s| s.w.max(1.0));
    let thumb_h = (channel.h * shown.clamp(0.0, 1.0))
        .max(channel.w * 3.0)
        .min(channel.h);
    let ty = channel.y + (channel.h - thumb_h) * at.clamp(0.0, 1.0);
    if let (Some(t), Some(m), Some(g), Some(b)) = (
        piece(p, "scroll.thumb-top"),
        piece(p, "scroll.thumb-mid"),
        piece(p, "scroll.thumb-grip"),
        piece(p, "scroll.thumb-bottom"),
    ) {
        let (eh, bh) = ((t.h * tk).min(thumb_h / 2.0), (b.h * tk).min(thumb_h / 2.0));
        p.tiled(
            &m,
            Rect::new(channel.x, ty + eh, channel.w, (thumb_h - eh - bh).max(0.0)),
            tk,
            WHITE,
        );
        p.sprite(
            &t.sub(0.0, 0.0, t.w, eh / tk),
            Rect::new(channel.x, ty, channel.w, eh),
            WHITE,
        );
        p.sprite(
            &b.sub(0.0, b.h - bh / tk, b.w, bh / tk),
            Rect::new(channel.x, ty + thumb_h - bh, channel.w, bh),
            WHITE,
        );
        let gh = (g.h * tk).min(thumb_h - eh - bh);
        if gh > 0.0 {
            p.sprite(
                &g,
                Rect::new(channel.x, ty + (thumb_h - gh) / 2.0, channel.w, gh),
                WHITE,
            );
        }
    }
    let mut act = None;
    // This bar, as the control that holds the pointer through a drag.
    let key = (u64::from(bar.x.to_bits()) << 32) | u64::from(bar.w.to_bits() ^ bar.h.to_bits());
    if !ctx.input.down[0] && ctx.input.held == Some(key) {
        ctx.input.held = None;
    }
    let holding = ctx.input.held == Some(key) && ctx.input.down[0];
    if holding || (ctx.over_quiet(&channel) && ctx.input.pressed[0]) {
        // Pressed on the channel, the bar keeps the pointer until the button comes up, wherever
        // the pointer goes.
        ctx.input.held = Some(key);
        ctx.input.pressed[0] = false;
        ctx.input.captured = true;
        if channel.h > thumb_h {
            let t = (ctx.input.mouse.1 - channel.y - thumb_h / 2.0) / (channel.h - thumb_h);
            act = Some(ScrollAct::To(t.clamp(0.0, 1.0)));
        }
    } else if ctx.over_quiet(&up) && ctx.input.clicked(&up) {
        act = Some(ScrollAct::Step(-1));
    } else if ctx.over_quiet(&down) && ctx.input.clicked(&down) {
        act = Some(ScrollAct::Step(1));
    }
    Some(act)
}

/// A scrolling area: the wheel over `area` moves `offset` through `content` pixels of height, and
/// a bar at the right shows where it is (the interface's own scrollbar when its pieces are there,
/// its arrows stepping and its thumb dragged). Returns the offset to draw at.
pub fn scroll(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    area: Rect,
    content: f32,
    offset: &mut f32,
) -> f32 {
    let k = p.scale;
    let max = (content - area.h).max(0.0);
    if ctx.input.hover(&area) && ctx.input.wheel != 0.0 {
        *offset -= ctx.input.wheel * 48.0 * k;
        ctx.input.wheel = 0.0;
    }
    // The pad's focus moving through the list scrolls it just as far as the focus needs.
    if let Some((r, by)) = ctx.input.pad.scroll_list {
        if (r.x - area.x).abs() < 1.0 && (r.y - area.y).abs() < 1.0 && (r.w - area.w).abs() < 1.0 {
            *offset += by;
            ctx.input.pad.scroll_list = None;
        }
    }
    *offset = offset.clamp(0.0, max);
    if max > 0.0 {
        // For the pad, the rows are stops, and the list scrolls with them.
        let input = &mut *ctx.input;
        input
            .nav
            .list(area, *offset > 0.0, *offset < max, &input.occluders);
        if let Some(w) = scrollbar_width(p) {
            let bar = Rect::new(area.right() - w * k, area.y, w * k, area.h);
            let shown = area.h / content;
            if let Some(act) = own_scrollbar(p, ctx, bar, shown, *offset / max).flatten() {
                *offset = match act {
                    ScrollAct::Step(n) => *offset + n as f32 * 48.0 * k,
                    ScrollAct::To(t) => t * max,
                }
                .clamp(0.0, max);
            }
            return *offset;
        }
        let pal = *p.art.palette();
        let track = Rect::new(area.right() - 4.0 * k, area.y, 3.0 * k, area.h);
        p.fill(track, pal.scroll_track);
        let h = (area.h * area.h / content).max(16.0 * k);
        let y = area.y + (area.h - h) * (*offset / max);
        p.fill(Rect::new(track.x, y, track.w, h), pal.scroll_thumb);
    }
    *offset
}

/// A step button: the scrollbar's arrow cap (up, or down when `up` is false) with `label`
/// beside it, over `r`; dimmed when it cannot be pressed. `true` when clicked. Without the own
/// art, a plain button reading the arrow and the label.
pub fn step_button(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    r: Rect,
    up: bool,
    label: &str,
    enabled: bool,
) -> bool {
    let k = p.scale;
    let cap_piece = if up {
        "scroll.track-top"
    } else {
        "scroll.track-bottom"
    };
    let Some(probe) = p.art.piece(cap_piece, 1.0) else {
        let glyph = if up { "\u{25B2}" } else { "\u{25BC}" };
        return button(p, ctx, r, &format!("{glyph} {label}"), enabled);
    };
    let cap = p
        .art
        .piece_value("scroll.cap")
        .and_then(|v| v.first().copied())
        .unwrap_or(probe.w);
    let side = r.h;
    let kk = side / probe.w.max(1.0);
    let over = if enabled {
        ctx.over(&r)
    } else {
        ctx.stop(&r);
        false
    };
    let tint = if !enabled {
        0x70FF_FFFF
    } else if over && ctx.input.down[0] {
        0xFFB0_B0B0
    } else if over {
        0xFFFF_F0D0
    } else {
        WHITE
    };
    let button = if up { "scroll.up" } else { "scroll.down" };
    if let Some(piece) = p.art.piece(button, kk) {
        // The arrow button cut out on its own, centred in the square, keeping its shape.
        let h = side * piece.h / piece.w.max(1.0);
        p.sprite(
            &piece,
            Rect::new(r.x, r.y + (side - h) / 2.0, side, h),
            tint,
        );
    } else if let Some(piece) = p.art.piece(cap_piece, kk) {
        // The cap is the square end of the track: its top for up, its bottom for down.
        let part = if up {
            piece.sub(0.0, 0.0, piece.w, cap)
        } else {
            piece.sub(0.0, piece.h - cap, piece.w, cap)
        };
        p.sprite(&part, Rect::new(r.x, r.y, side, side), tint);
    }
    let colour = if enabled { 0xFFEE_E1C5 } else { 0xFF80_8080 };
    let style = TextStyle::new(Family::Numerals, 13.0, colour).edge(0xFF00_0000);
    p.text_in(
        &style,
        Rect::new(r.x + side + 4.0 * k, r.y, r.w - side - 4.0 * k, r.h),
        Align::Left,
        label,
    );
    enabled && over && ctx.input.clicked(&r)
}

/// A text caret after text of `style` whose line starts at `(x, top)`: as tall as the face's
/// letters, not its whole line, so it sits on the text.
pub fn caret(p: &mut Painter<'_>, style: &TextStyle, x: f32, top: f32) {
    let lh = p.line_height(style);
    let w = (1.2 * p.scale).max(1.0);
    p.fill(Rect::new(x, top + lh * 0.2, w, lh * 0.62), style.colour);
}

/// A one-line text box, focused while `focus` holds its `id`: a click in it focuses it and a
/// click elsewhere lets it go; typing and the editing keys edit it ([`crate::edit`]), and
/// Escape lets it go. `true` when Enter is pressed in it.
pub fn text_box(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    r: Rect,
    text: &mut String,
    focus: &mut u32,
    id: u32,
) -> bool {
    text_box_aligned(p, ctx, r, text, focus, id, Align::Left)
}

/// [`text_box`] with its text placed by `align`: against its right end for [`Align::Right`]
/// (a number), while it fits; a line wider than the box scrolls as a left-aligned one does.
pub fn text_box_aligned(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    r: Rect,
    text: &mut String,
    focus: &mut u32,
    id: u32,
    align: Align,
) -> bool {
    text_box_holding(p, ctx, r, text, focus, id, align, 64)
}

/// [`text_box_aligned`] holding at most `max` characters.
#[allow(clippy::too_many_arguments)]
pub fn text_box_holding(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    r: Rect,
    text: &mut String,
    focus: &mut u32,
    id: u32,
    align: Align,
    max: usize,
) -> bool {
    text_box_shown(p, ctx, r, text, focus, id, align, max, false, 0.0, "")
}

/// [`text_box`] for a password: each character shown as a dot.
pub fn password_box(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    r: Rect,
    text: &mut String,
    focus: &mut u32,
    id: u32,
) -> bool {
    text_box_shown(p, ctx, r, text, focus, id, Align::Left, 64, true, 0.0, "")
}

/// A filter's box over `r`, as [`text_box`], with `hint` dim in it while it is empty and has not
/// the keyboard, and a Clear button inside its right end while it holds text ([`clear_control`]).
/// `true` when Enter is pressed in it.
pub fn filter_box(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    r: Rect,
    text: &mut String,
    focus: &mut u32,
    id: u32,
    hint: &str,
) -> bool {
    let clear = clear_control(ctx, r, text, focus, id);
    let trail = clear.at.map_or(0.0, |b| b.w);
    let entered = text_box_shown(
        p,
        ctx,
        r,
        text,
        focus,
        id,
        Align::Left,
        64,
        false,
        trail,
        hint,
    );
    if let Some(at) = clear.at.filter(|_| !text.is_empty()) {
        let colour = if clear.over {
            ctx.colours.text()
        } else {
            ctx.colours.dim()
        };
        clear_mark(p, at, colour);
        if clear.over {
            ctx.tip(CLEAR_TIP.0, vec![CLEAR_TIP.1.to_owned()]);
        }
    }
    entered
}

/// The Clear button's tooltip: its name and what it does.
pub const CLEAR_TIP: (&str, &str) = ("Clear", "Clear the search and show all results.");

/// What a filter box's Clear did this frame ([`clear_control`]).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Clear {
    /// The button's square, while the box holds text.
    pub at: Option<Rect>,
    /// The pointer is on the button.
    pub over: bool,
    /// The box was emptied.
    pub cleared: bool,
}

/// The square a filter box over `r` keeps for its Clear button, at its right end.
#[must_use]
pub fn clear_rect(r: Rect) -> Rect {
    Rect::new(r.right() - r.h, r.y, r.h, r.h)
}

/// A filter box's Clear, called before its box takes the frame's input: while `text` holds
/// anything, a press on its button ([`clear_rect`]) empties it; Escape while the box has the
/// keyboard (`focus` holds `id`) empties it too. Either lets the keyboard go.
pub fn clear_control(
    ctx: &mut Ctx<'_>,
    r: Rect,
    text: &mut String,
    focus: &mut u32,
    id: u32,
) -> Clear {
    let mut clear = Clear::default();
    if *focus == id && ctx.input.take_key(crate::input::vk::ESCAPE) {
        clear.cleared = !text.is_empty();
        text.clear();
        *focus = 0;
    }
    if text.is_empty() {
        return clear;
    }
    let at = clear_rect(r);
    clear.at = Some(at);
    clear.over = ctx.over(&at);
    if clear.over && ctx.input.pressed[0] {
        // Taken here, so the box under it does not take the keyboard.
        ctx.input.pressed[0] = false;
        ctx.input.captured = true;
        text.clear();
        *focus = 0;
        clear.cleared = true;
    }
    clear
}

/// The Clear button's X in the middle of `r`, in `colour` as given.
pub fn clear_mark(p: &mut Painter<'_>, r: Rect, colour: Argb) {
    let k = p.scale;
    let arm = (r.h * 0.45).min(11.0 * k);
    let w = (1.5 * k).max(1.0);
    let bar = Rect::new(r.x + (r.w - arm) / 2.0, r.y + (r.h - w) / 2.0, arm, w);
    p.fill_turned_as_is(bar, colour, std::f32::consts::FRAC_PI_4);
    p.fill_turned_as_is(bar, colour, -std::f32::consts::FRAC_PI_4);
}

/// `text` cut at the end with an ellipsis to fit `w`, so a name keeps its start, and whether it
/// was cut.
#[must_use]
pub fn end_ellipsis(p: &Painter<'_>, style: &TextStyle, text: &str, w: f32) -> (String, bool) {
    if p.measure(style, text) <= w {
        return (text.to_owned(), false);
    }
    let chars: Vec<char> = text.chars().collect();
    let cut = |n: usize| {
        format!(
            "{}\u{2026}",
            chars[..n].iter().collect::<String>().trim_end()
        )
    };
    // The most characters that fit with the ellipsis after them.
    let (mut lo, mut hi) = (0, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if p.measure(style, &cut(mid)) <= w {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    if lo == 0 && p.measure(style, "\u{2026}") > w {
        return (String::new(), true);
    }
    (cut(lo), true)
}

/// `text` shortened in the middle with an ellipsis to fit `w`: the end kept from a path separator
/// (its last folder whole) where it can be, as much of the start as then fits.
#[must_use]
pub fn middle_ellipsis(p: &Painter<'_>, style: &TextStyle, text: &str, w: f32) -> String {
    if p.measure(style, text) <= w {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    let tail = |from: usize| -> String { chars[from..].iter().collect() };
    let fits = |s: &str| p.measure(style, s) <= w;
    // The end: from the separator before the last folder, then earlier ones while they take no
    // more than three fifths of the room.
    let seps: Vec<usize> = (0..chars.len())
        .filter(|&i| matches!(chars[i], '/' | '\\'))
        .collect();
    let mut start = None;
    for &i in seps.iter().rev() {
        let t = format!("\u{2026}{}", tail(i));
        if (start.is_none() && fits(&t)) || p.measure(style, &t) <= w * 0.6 {
            start = Some(i);
        } else {
            break;
        }
    }
    let start = start.unwrap_or_else(|| {
        (0..chars.len())
            .find(|&j| fits(&format!("\u{2026}{}", tail(j))))
            .unwrap_or(chars.len())
    });
    let end = tail(start);
    let mut n = 0;
    while n < start
        && fits(&format!(
            "{}\u{2026}{end}",
            chars[..=n].iter().collect::<String>()
        ))
    {
        n += 1;
    }
    format!("{}\u{2026}{end}", chars[..n].iter().collect::<String>())
}

/// [`text_box_holding`], its characters shown as dots when `masked`, `trail` kept clear of text
/// at its right end, and `hint` dim in it while it is empty and has not the keyboard.
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn text_box_shown(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    r: Rect,
    text: &mut String,
    focus: &mut u32,
    id: u32,
    align: Align,
    max: usize,
    masked: bool,
    trail: f32,
    hint: &str,
) -> bool {
    use crate::edit;
    let dots = |t: &str| "\u{2022}".repeat(t.chars().count());
    use crate::input::vk;
    let k = p.scale;
    let mut pressed_in = false;
    {
        let input = &mut *ctx.input;
        input.nav.note(r, crate::nav::Kind::Text, &input.occluders);
    }
    if ctx.input.pressed[0] {
        if ctx.input.hover(&r) {
            *focus = id;
            pressed_in = true;
            ctx.input.pressed[0] = false;
            ctx.input.captured = true;
        } else if *focus == id {
            *focus = 0;
        }
    }
    ctx.over(&r);
    let focused = *focus == id;
    if !p.art.has_piece("field.left") {
        let pal = *p.art.palette();
        p.fill(
            r,
            if focused {
                pal.text_field_focus
            } else {
                pal.text_field
            },
        );
        p.fill(
            Rect::new(r.x, r.bottom() - 1.0 * k, r.w, 1.0 * k),
            if focused {
                pal.text_rule_focus
            } else {
                pal.text_rule
            },
        );
    }
    let style = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(ctx.colours.edge());
    // The own field under the text: its rim lit while it has the keyboard.
    let own_pad = if p.halves("field", r, if focused { WHITE } else { 0xD0FF_FFFF }) {
        p.art
            .piece("field.left", 1.0)
            .map_or(6.0 * k, |l| l.w * r.h / l.h.max(1.0) + 4.0 * k)
    } else {
        6.0 * k
    };
    let mut submitted = false;
    let inner = Rect::new(
        r.x + own_pad,
        r.y,
        (r.w - 2.0 * own_pad - trail).max(0.0),
        r.h,
    );
    // Where the text runs: the whole box, or for text placed against the right or the middle
    // and narrower than the box, just the text's own width there.
    let placed = |p: &Painter<'_>, text: &str| -> Rect {
        let w = p.measure(&style, text);
        if w + 3.0 * k >= inner.w {
            return inner;
        }
        match align {
            Align::Left => inner,
            // Room kept at the end for the caret after the last letter.
            Align::Right => Rect::new(inner.right() - w - 3.0 * k, inner.y, w, inner.h),
            Align::Centre => Rect::new(inner.x + (inner.w - w) / 2.0, inner.y, w, inner.h),
        }
    };
    if !focused {
        if text.is_empty() && !hint.is_empty() {
            let dim =
                TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
            let shown = p.fit(&dim, hint, inner.w);
            p.text_in(&dim, inner, Align::Left, &shown);
            return false;
        }
        let full = if masked { dots(text) } else { text.clone() };
        // Too long for the box: shortened in the middle, the end (a path's folder) kept whole.
        let shown = if masked {
            full.clone()
        } else {
            middle_ellipsis(p, &style, &full, inner.w)
        };
        let area = placed(p, &shown);
        p.list.push_clip(inner);
        p.text_in(&style, area, Align::Left, &shown);
        p.list.pop_clip();
        if shown != full && ctx.input.hover(&r) {
            ctx.tip(full, Vec::new());
        }
        return false;
    }
    ctx.input.text_focus = true;
    let shown = if masked { dots(text) } else { text.clone() };
    let area = placed(p, &shown);
    edit::begin(ctx.input, edit::line_key(r, id), text);
    let double = pressed_in && ctx.input.double;
    edit::pointer(p, ctx.input, &style, &shown, area, pressed_in, double);
    edit::keys(ctx.input, text, max);
    ctx.input.edit.masked = masked;
    if ctx.input.take_key(vk::ENTER) {
        submitted = true;
    }
    if ctx.input.take_key(vk::ESCAPE) {
        *focus = 0;
    }
    let top = p.text_top(&style, r.y, r.h);
    let caret_top = (r.y + (r.h - p.line_height(&style)) / 2.0).round();
    let blink = *focus == id && (ctx.time * 2.0).fract() < 0.5;
    let shown = if masked { dots(text) } else { text.clone() };
    let area = placed(p, &shown);
    edit::draw(
        p,
        &mut ctx.input.edit,
        &style,
        &shown,
        area,
        top,
        caret_top,
        blink,
    );
    submitted
}

/// A box of several lines over `r`: the text wrapped to the box and scrolled by its bar, the wheel
/// and the caret, its placeholder shown dim while it is empty. While `editable`, a click gives it
/// the keyboard (`focus` holding its `id`) and typing, Enter and the editing keys edit `text`, at
/// most `max` characters; Escape lets it go. `true` when the text changed this frame.
#[allow(clippy::too_many_arguments)]
pub fn text_area(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    r: Rect,
    text: &mut String,
    focus: &mut u32,
    id: u32,
    scroll: &mut f32,
    editable: bool,
    placeholder: &str,
    max: usize,
) -> bool {
    use crate::edit;
    use crate::input::vk;
    let k = p.scale;
    let pal = *p.art.palette();
    let mut pressed_in = false;
    if editable {
        let input = &mut *ctx.input;
        input.nav.note(r, crate::nav::Kind::Text, &input.occluders);
        if ctx.input.pressed[0] {
            if ctx.input.hover(&r) {
                *focus = id;
                pressed_in = true;
                ctx.input.pressed[0] = false;
                ctx.input.captured = true;
            } else if *focus == id {
                *focus = 0;
            }
        }
    }
    ctx.over_quiet(&r);
    let focused = editable && *focus == id;
    let style = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(ctx.colours.edge());
    p.fill(
        r,
        if focused {
            pal.text_field_focus
        } else {
            pal.text_field
        },
    );
    p.outline(
        r,
        1.0_f32.max(k.floor()),
        if focused {
            pal.text_rule_focus
        } else {
            pal.text_rule
        },
    );
    let inner = Rect::new(r.x + 6.0 * k, r.y + 4.0 * k, r.w - 12.0 * k, r.h - 8.0 * k);
    let line_h = p.line_height(&style);
    let bar = scrollbar_width(p).map_or(6.0, |w| w + 4.0) * k;
    let room = (inner.w - bar).max(1.0);
    let mut changed = false;
    let mut moved = false;
    if focused {
        ctx.input.text_focus = true;
        edit::begin(ctx.input, edit::line_key(r, id), text);
        let before = (ctx.input.edit.caret, ctx.input.edit.anchor);
        let laid = edit::rows(p, &style, text, room);
        edit::lines_pointer(
            p,
            ctx.input,
            &style,
            text,
            &laid,
            (inner.x, inner.y - *scroll),
            line_h,
            pressed_in,
        );
        changed = edit::lines_keys(p, &style, ctx.input, text, max, room);
        moved = changed || before != (ctx.input.edit.caret, ctx.input.edit.anchor);
        if ctx.input.take_key(vk::ESCAPE) {
            *focus = 0;
        }
    }
    if text.is_empty() && !focused {
        p.text(
            &style.colour(ctx.colours.dim()),
            inner.x,
            inner.y,
            placeholder,
        );
        return changed;
    }
    let laid = edit::rows(p, &style, text, room);
    #[allow(clippy::cast_precision_loss)]
    let content = line_h * laid.len() as f32;
    if focused && moved {
        *scroll = edit::follow_caret(&laid, ctx.input.edit.caret, line_h, inner.h, *scroll);
    }
    let offset = crate::widgets::scroll(
        p,
        ctx,
        Rect::new(inner.x, inner.y, inner.w + 4.0 * k, inner.h),
        content,
        scroll,
    );
    let blink = focused && (ctx.time * 2.0).fract() < 0.5;
    edit::draw_lines(
        p,
        focused.then_some(&ctx.input.edit),
        &style,
        text,
        &laid,
        (inner.x, inner.y - offset),
        line_h,
        inner,
        blink,
    );
    changed
}

/// A row's highlight, where it is chosen (`on`): with the skin's own art a warm band with fine
/// bronze lines along it, fading at both ends, drawn here rather than from a picture; plainly, a
/// flat band.
pub fn list_highlight(p: &mut Painter<'_>, r: Rect, on: bool) {
    if !on {
        return;
    }
    // The skin's own chosen row, stretched over it.
    if let Some(lit) = p.piece("list.selected") {
        p.sprite(&lit, r, WHITE);
        return;
    }
    if p.art.has_piece("window.tl") {
        const STEPS: u8 = 8;
        let end = (r.w / 6.0).min(48.0 * p.scale);
        let step = end / f32::from(STEPS);
        let line = p.scale.max(1.0);
        let band = |p: &mut Painter<'_>, x: f32, w: f32, a: f32| {
            p.fill(
                Rect::new(x, r.y, w, r.h),
                crate::draw::with_alpha(0x46C8_9646, a),
            );
            p.fill(
                Rect::new(x, r.y, w, line),
                crate::draw::with_alpha(0x96C8_9646, a),
            );
            p.fill(
                Rect::new(x, r.bottom() - line, w, line),
                crate::draw::with_alpha(0x96C8_9646, a),
            );
        };
        for i in 0..STEPS {
            let a = (f32::from(i) + 0.5) / f32::from(STEPS);
            band(p, r.x + step * f32::from(i), step, a);
            band(p, r.right() - step * f32::from(i + 1), step, a);
        }
        band(p, r.x + end, r.w - 2.0 * end, 1.0);
        return;
    }
    p.fill(r, p.art.palette().row_lit);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::art::Art;
    use crate::draw::DrawList;
    use crate::input::{vk, InputFrame};

    /// One frame of a text box at (10, 10, 200, 24) with no art behind it.
    fn frame(input: &mut InputFrame, text: &mut String, focus: &mut u32) -> bool {
        frame_aligned(input, text, focus, Align::Left).0
    }

    /// One frame of a text box placing its text by `align`, and the flat quads it drew.
    fn frame_aligned(
        input: &mut InputFrame,
        text: &mut String,
        focus: &mut u32,
        align: Align,
    ) -> (bool, Vec<Rect>) {
        let art = Art::empty();
        let colours = crate::colours::Colours::default();
        let mut list = DrawList::default();
        let mut p = Painter {
            list: &mut list,
            art: &art,
            scale: 1.0,
            screen: (800.0, 600.0),
            fade: 1.0,
        };
        let mut ctx = Ctx {
            time: 0.0,
            dt: 1.0 / 60.0,
            input,
            colours: &colours,
            hot: false,
        };
        let submitted = text_box_aligned(
            &mut p,
            &mut ctx,
            Rect::new(10.0, 10.0, 200.0, 24.0),
            text,
            focus,
            7,
            align,
        );
        input.next_frame();
        let flat = list
            .quads
            .iter()
            .filter(|q| q.tex.is_none())
            .map(|q| q.dst)
            .collect();
        (submitted, flat)
    }

    /// A control in a clipped list asks for its tooltip and draws none of it there; it is drawn
    /// with no clip once asked for, and once only.
    #[test]
    fn a_control_s_tooltip_waits_for_what_is_drawn_after_it() {
        let art = Art::empty();
        let colours = crate::colours::Colours::default();
        let mut list = DrawList::default();
        let mut p = Painter {
            list: &mut list,
            art: &art,
            scale: 1.0,
            screen: (800.0, 600.0),
            fade: 1.0,
        };
        let mut input = InputFrame {
            mouse: (200.0, 22.0),
            ..InputFrame::default()
        };
        let mut ctx = Ctx {
            time: 0.0,
            dt: 1.0 / 60.0,
            input: &mut input,
            colours: &colours,
            hot: false,
        };
        let r = Rect::new(10.0, 10.0, 200.0, 24.0);
        p.list.push_clip(r);
        filter_box(&mut p, &mut ctx, r, &mut "mana".into(), &mut 0, 7, "Search");
        p.list.pop_clip();
        let asked = ctx.input.tip.as_ref().map(|(t, _)| t.as_str());
        assert_eq!(asked, Some(CLEAR_TIP.0));
        let before = p.list.quads.len();
        asked_tooltip(&mut p, &mut ctx);
        let tip = &p.list.quads[before..];
        assert!(!tip.is_empty() && tip.iter().all(|q| q.clip.is_none()));
        let after = p.list.quads.len();
        asked_tooltip(&mut p, &mut ctx);
        assert_eq!(p.list.quads.len(), after, "drawn once");
    }

    /// One frame of a combo box at (10, 10, 200, 24), its list `open`, with no art behind it.
    fn combo_frame(
        input: &mut InputFrame,
        text: &mut String,
        focus: &mut u32,
        open: bool,
    ) -> Combo {
        let art = Art::empty();
        let colours = crate::colours::Colours::default();
        let mut list = DrawList::default();
        let mut p = Painter {
            list: &mut list,
            art: &art,
            scale: 1.0,
            screen: (800.0, 600.0),
            fade: 1.0,
        };
        let mut ctx = Ctx {
            time: 0.0,
            dt: 1.0 / 60.0,
            input,
            colours: &colours,
            hot: false,
        };
        let r = Rect::new(10.0, 10.0, 200.0, 24.0);
        let combo = combo_box(&mut p, &mut ctx, r, text, focus, 7, open);
        input.next_frame();
        combo
    }

    /// A click on a combo box's arrow asks for its list and gives its text the keyboard; typing
    /// edits it, Down asks for the list while it is shut, and Enter is the text's.
    #[test]
    fn a_combo_box_opens_from_its_arrow_or_down_and_still_takes_typing() {
        let mut input = InputFrame::default();
        let (mut text, mut focus) = ("lark".to_owned(), 0);
        input.mouse = (200.0, 20.0);
        input.pressed[0] = true;
        let combo = combo_frame(&mut input, &mut text, &mut focus, false);
        assert!(combo.toggle && !combo.enter, "{combo:?}");
        assert_eq!(focus, 7, "the arrow gives the text the keyboard");
        input.mouse = (40.0, 20.0);
        input.pressed[0] = true;
        let combo = combo_frame(&mut input, &mut text, &mut focus, false);
        assert!(!combo.toggle, "a click in the text is the text's");
        input.chars = vec!['s'];
        combo_frame(&mut input, &mut text, &mut focus, false);
        assert!(text.len() == 5 && text.contains('s'), "{text}");
        input.keys = vec![vk::DOWN];
        assert!(combo_frame(&mut input, &mut text, &mut focus, false).toggle);
        input.keys = vec![vk::DOWN];
        let combo = combo_frame(&mut input, &mut text, &mut focus, true);
        assert!(!combo.toggle, "Down is left to the open list");
        input.keys = vec![vk::ENTER];
        assert!(combo_frame(&mut input, &mut text, &mut focus, false).enter);
    }

    /// One frame of a filter box at (10, 10, 200, 24) with no art behind it.
    fn filter_frame(input: &mut InputFrame, text: &mut String, focus: &mut u32) {
        let art = Art::empty();
        let colours = crate::colours::Colours::default();
        let mut list = DrawList::default();
        let mut p = Painter {
            list: &mut list,
            art: &art,
            scale: 1.0,
            screen: (800.0, 600.0),
            fade: 1.0,
        };
        let mut ctx = Ctx {
            time: 0.0,
            dt: 1.0 / 60.0,
            input,
            colours: &colours,
            hot: false,
        };
        let r = Rect::new(10.0, 10.0, 200.0, 24.0);
        filter_box(&mut p, &mut ctx, r, text, focus, 7, "Search");
        input.next_frame();
    }

    /// A filter box's Clear button empties it without taking the keyboard, and shows only while
    /// it holds text; Escape in it empties it and lets the keyboard go.
    #[test]
    fn a_filter_box_is_emptied_by_its_clear_button_or_escape() {
        let mut input = InputFrame::default();
        let (mut text, mut focus) = ("pyreal".to_owned(), 0);
        input.mouse = (200.0, 20.0);
        input.pressed[0] = true;
        filter_frame(&mut input, &mut text, &mut focus);
        assert!(text.is_empty(), "{text}");
        assert_eq!(focus, 0, "the button does not take the keyboard");
        input.pressed[0] = true;
        filter_frame(&mut input, &mut text, &mut focus);
        assert_eq!(
            focus, 7,
            "an empty box has no button, so the press is the box's"
        );
        input.chars = vec!['m', 'o'];
        filter_frame(&mut input, &mut text, &mut focus);
        assert_eq!(text, "mo");
        input.keys = vec![vk::ESCAPE];
        filter_frame(&mut input, &mut text, &mut focus);
        assert!(text.is_empty() && focus == 0, "{text:?} {focus}");
    }

    /// No text fitted to no room stays none, so a dropdown box with no name shows no ellipsis.
    #[test]
    fn no_text_fits_as_none() {
        let art = Art::empty();
        let mut list = DrawList::default();
        let p = Painter {
            list: &mut list,
            art: &art,
            scale: 1.0,
            screen: (800.0, 600.0),
            fade: 1.0,
        };
        let style = TextStyle::new(Family::Body, 13.0, WHITE);
        assert_eq!(p.fit(&style, "", -12.0), "");
        assert_eq!(p.fit(&style, "", 0.0), "");
    }

    /// A marked row of tabs asks each tab for its mark once, a square inside the tab in the
    /// tab's own colour, and a click on a tab still shows it.
    #[test]
    fn a_marked_tab_row_draws_each_mark_inside_its_tab_and_still_turns() {
        let art = Art::empty();
        let colours = crate::colours::Colours::default();
        let mut input = InputFrame::default();
        let row = Rect::new(10.0, 10.0, 600.0, 26.0);
        let labels = ["Contracts", "Notebook", "Timers"];
        let mut selected = 0;
        let run = |input: &mut InputFrame, selected: &mut usize| {
            let mut list = DrawList::default();
            let mut p = Painter {
                list: &mut list,
                art: &art,
                scale: 1.0,
                screen: (800.0, 600.0),
                fade: 1.0,
            };
            let mut ctx = Ctx {
                time: 0.0,
                dt: 1.0 / 60.0,
                input,
                colours: &colours,
                hot: false,
            };
            let mut marks = Vec::new();
            tabs_on_marked(
                &mut p,
                &mut ctx,
                row,
                row,
                &labels,
                selected,
                &mut |_, i, r, _| marks.push((i, r)),
            );
            let tabs = tab_rects_for(&p, row, &labels, *selected);
            input.next_frame();
            (marks, tabs)
        };
        let (marks, tabs) = run(&mut input, &mut selected);
        assert_eq!(marks.iter().map(|(i, _)| *i).collect::<Vec<_>>(), [0, 1, 2]);
        for (i, r) in &marks {
            let t = tabs[*i];
            assert!(
                r.x >= t.x && r.bottom() <= t.bottom() && r.y >= t.y,
                "{r:?} in {t:?}"
            );
            assert!((r.w - r.h).abs() < 0.01, "a square: {r:?}");
        }
        let second = marks[1].1;
        input.mouse = (second.x + 2.0, second.y + 2.0);
        input.pressed[0] = true;
        run(&mut input, &mut selected);
        assert_eq!(selected, 1);
    }

    #[test]
    fn a_right_aligned_text_box_keeps_its_caret_at_the_right_end_and_edits_at_it() {
        let mut input = InputFrame::default();
        let (mut text, mut focus) = (String::from("12"), 0);
        input.mouse = (100.0, 20.0);
        input.pressed[0] = true;
        frame_aligned(&mut input, &mut text, &mut focus, Align::Right);
        let (_, flat) = frame_aligned(&mut input, &mut text, &mut focus, Align::Right);
        // The caret: a thin upright bar, at the box's right end, inside its padding.
        let caret = flat
            .iter()
            .find(|r| r.w <= 2.0 && r.h > 4.0)
            .expect("the caret is drawn");
        assert!(caret.x > 190.0 && caret.x < 210.0, "{caret:?}");
        input.keys = vec![vk::HOME];
        frame_aligned(&mut input, &mut text, &mut focus, Align::Right);
        input.chars = vec!['3'];
        frame_aligned(&mut input, &mut text, &mut focus, Align::Right);
        assert_eq!(text, "312");
        // Left-aligned, the same caret sits at the left end.
        let mut text = String::new();
        let mut focus = 7;
        let (_, flat) = frame_aligned(&mut input, &mut text, &mut focus, Align::Left);
        let caret = flat.iter().find(|r| r.w <= 2.0 && r.h > 4.0).unwrap();
        assert!(caret.x < 30.0, "{caret:?}");
    }

    #[test]
    fn a_text_box_takes_the_keyboard_on_a_click_and_answers_enter() {
        let mut input = InputFrame::default();
        let (mut text, mut focus) = (String::new(), 0);
        input.chars = vec!['x'];
        frame(&mut input, &mut text, &mut focus);
        assert!(
            text.is_empty(),
            "typing before it has the keyboard goes elsewhere"
        );
        input.mouse = (20.0, 20.0);
        input.pressed[0] = true;
        frame(&mut input, &mut text, &mut focus);
        assert_eq!(focus, 7);
        input.chars = "holt".chars().collect();
        frame(&mut input, &mut text, &mut focus);
        input.keys = vec![vk::BACK];
        frame(&mut input, &mut text, &mut focus);
        assert_eq!(text, "hol");
        input.keys = vec![vk::ENTER];
        assert!(frame(&mut input, &mut text, &mut focus));
        input.keys = vec![vk::ESCAPE];
        frame(&mut input, &mut text, &mut focus);
        assert_eq!(focus, 0, "Escape lets it go");
    }

    #[test]
    fn a_drag_in_a_text_box_selects_and_typing_replaces_the_selection() {
        let mut input = InputFrame::default();
        let (mut text, mut focus) = (String::from("Holtburg"), 0);
        input.mouse = (100.0, 20.0);
        input.down[0] = true;
        input.pressed[0] = true;
        frame(&mut input, &mut text, &mut focus);
        assert_eq!(focus, 7);
        // Dragged out past the box's left end: the selection runs to the start.
        input.mouse = (0.0, 20.0);
        frame(&mut input, &mut text, &mut focus);
        input.down[0] = false;
        frame(&mut input, &mut text, &mut focus);
        assert_eq!(input.edit.selection(), 0..8);
        input.chars = vec!['Y'];
        frame(&mut input, &mut text, &mut focus);
        assert_eq!(text, "Y");
    }

    /// One frame of a slider over (100, 100, 200, 24) at `value` in 0..1, with no art behind it.
    fn slider_frame(input: &mut InputFrame, value: f32) -> Option<f32> {
        let art = Art::empty();
        let colours = crate::colours::Colours::default();
        let mut list = DrawList::default();
        let mut p = Painter {
            list: &mut list,
            art: &art,
            scale: 1.0,
            screen: (800.0, 600.0),
            fade: 1.0,
        };
        let mut ctx = Ctx {
            time: 0.0,
            dt: 1.0 / 60.0,
            input,
            colours: &colours,
            hot: false,
        };
        let r = track_slider(
            &mut p,
            &mut ctx,
            Rect::new(100.0, 100.0, 200.0, 24.0),
            value,
        );
        input.next_frame();
        r
    }

    #[test]
    fn a_slider_keeps_the_pointer_from_its_press_until_the_button_comes_up() {
        let mut input = InputFrame {
            mouse: (150.0, 112.0),
            down: [true, false, false],
            pressed: [true, false, false],
            ..InputFrame::default()
        };
        let t = slider_frame(&mut input, 0.5).expect("a press on it takes it");
        assert!((t - 0.25).abs() < 0.01, "{t}");
        // Dragged well off the slider, below and past its right end: it still follows.
        input.mouse = (400.0, 300.0);
        assert_eq!(slider_frame(&mut input, t), Some(1.0));
        input.mouse = (100.0, 40.0);
        assert_eq!(slider_frame(&mut input, 1.0), Some(0.0));
        // The button up lets it go.
        input.down[0] = false;
        assert_eq!(slider_frame(&mut input, 0.0), None);
        // Pressed elsewhere and dragged over it, it does not take hold.
        input.mouse = (150.0, 300.0);
        input.down[0] = true;
        input.pressed[0] = true;
        slider_frame(&mut input, 0.0);
        input.mouse = (150.0, 112.0);
        assert_eq!(slider_frame(&mut input, 0.0), None);
    }

    /// A stepped slider's knob is a disc as wide as it is tall, the same size however long its
    /// track, at every scale.
    #[test]
    fn a_step_slider_s_knob_is_round_and_keeps_its_size_as_the_track_stretches() {
        let art = Art::empty();
        let colours = crate::colours::Colours::default();
        let knob_of = |scale: f32, w: f32| {
            let mut list = DrawList::default();
            let mut input = InputFrame::default();
            let mut p = Painter {
                list: &mut list,
                art: &art,
                scale,
                screen: (1600.0, 900.0),
                fade: 1.0,
            };
            let mut ctx = Ctx {
                time: 0.0,
                dt: 1.0 / 60.0,
                input: &mut input,
                colours: &colours,
                hot: false,
            };
            let r = Rect::new(40.0, 40.0, w * scale, 26.0 * scale);
            step_slider(&mut p, &mut ctx, r, 0.4, (true, true));
            let knob = art.palette().knob;
            let found: Vec<Rect> = list
                .quads
                .iter()
                .filter(|q| q.tex.is_some() && q.colour == knob)
                .map(|q| q.dst)
                .collect();
            assert_eq!(found.len(), 1, "one knob: {found:?}");
            found[0]
        };
        for scale in [1.0, 1.25, 1.8, 2.0] {
            let short = knob_of(scale, 120.0);
            let long = knob_of(scale, 400.0);
            assert!(
                (short.w - short.h).abs() < f32::EPSILON,
                "{scale}: {short:?}"
            );
            assert!(
                (short.w - (KNOB * scale).round()).abs() < f32::EPSILON,
                "{short:?}"
            );
            assert_eq!((short.w, short.h), (long.w, long.h), "{scale}");
            assert!(
                short.x.fract() == 0.0 && short.y.fract() == 0.0,
                "whole pixels"
            );
        }
    }

    /// The selection's glow breathes once in about 1.8 seconds and holds still when asked.
    #[test]
    fn the_selection_glow_breathes_slowly_and_holds_still_when_asked() {
        let period = std::f64::consts::TAU / 3.5;
        assert!((1.5..=2.0).contains(&period), "a calm breath: {period}");
        for t in [0.0, 0.3, 1.1, 7.25] {
            let now = select_pulse(t, false);
            assert!((0.0..=1.0).contains(&now));
            assert!((now - select_pulse(t + period, false)).abs() < 1e-4);
            assert!((select_pulse(t, true) - 0.5).abs() < f32::EPSILON);
        }
        let low = select_pulse(-period / 4.0, false);
        let high = select_pulse(period / 4.0, false);
        assert!(low < 0.01 && high > 0.99, "{low} {high}");
    }

    /// The glow's rim and light never go out at the low of its breath, and a group's picked
    /// item glows less than the selection.
    #[test]
    fn the_selection_glow_never_goes_out_and_a_group_s_glows_less() {
        let lit = |pulse: f32, strength: f32| {
            let art = Art::empty();
            let mut list = DrawList::default();
            let mut p = Painter {
                list: &mut list,
                art: &art,
                scale: 1.0,
                screen: (800.0, 600.0),
                fade: 1.0,
            };
            select_glow(&mut p, Rect::new(100.0, 100.0, 44.0, 44.0), pulse, strength);
            let most = |rgb: Argb| {
                list.quads
                    .iter()
                    .filter(|q| q.colour & 0x00FF_FFFF == rgb & 0x00FF_FFFF)
                    .map(|q| q.colour >> 24)
                    .max()
                    .unwrap_or(0)
            };
            (most(SELECT_CORE), most(SELECT_GLOW))
        };
        let (rim_low, glow_low) = lit(0.0, 1.0);
        let (rim_high, glow_high) = lit(1.0, 1.0);
        assert!(rim_low >= 200 && glow_low >= 100, "{rim_low} {glow_low}");
        assert!(rim_high > rim_low && glow_high > glow_low);
        assert!(glow_high - glow_low < 60, "a gentle breath, never a flash");
        let (rim_group, glow_group) = lit(1.0, GROUP_GLOW);
        assert!(rim_group < rim_high && glow_group < glow_high);
        assert!(
            rim_group >= 180,
            "a group's rim still stands out: {rim_group}"
        );
    }

    /// The busy mark's gold diamonds, drawn in a square of `side` at `time` under `clip`.
    fn busy_dots(side: f32, time: f64, clip: Option<Rect>) -> Vec<(Rect, Argb)> {
        let art = Art::empty();
        let mut list = DrawList::default();
        let mut p = Painter {
            list: &mut list,
            art: &art,
            scale: 1.0,
            screen: (800.0, 600.0),
            fade: 1.0,
        };
        if let Some(c) = clip {
            p.list.push_clip(c);
        }
        busy_mark(&mut p, Rect::new(100.0, 100.0, side, side), time);
        if clip.is_some() {
            p.list.pop_clip();
        }
        list.quads
            .iter()
            .filter(|q| q.colour & 0x00FF_FFFF == BUSY_GOLD & 0x00FF_FFFF)
            .map(|q| (q.dst, q.colour))
            .collect()
    }

    /// The busy mark's light goes round at a steady rate whatever the frame rate: the head is
    /// the brightest point, a quarter turn later it has moved two points on, and it is back where
    /// it began after a whole turn.
    #[test]
    fn the_busy_mark_s_light_goes_round_at_a_steady_rate() {
        let head = |t: f64| {
            let lit = busy_light(t);
            (0..BUSY_POINTS)
                .max_by(|a, b| lit[*a].total_cmp(&lit[*b]))
                .unwrap_or(0)
        };
        let turn = 1.0 / BUSY_TURNS;
        assert!((1.0..=2.0).contains(&turn), "a calm turn: {turn}");
        for t in [0.01, 0.4, 3.3, 1000.2] {
            assert_eq!(head(t + turn), head(t), "after a whole turn at {t}");
            assert_eq!(head(t + turn / 4.0), (head(t) + 2) % BUSY_POINTS);
            let lit = busy_light(t);
            assert!(lit.iter().all(|l| (0.2..=1.0).contains(l)), "{lit:?}");
        }
    }

    /// The mark is eight gold points that grow with the square they are drawn in, and the points
    /// a list's clip would cut are left out.
    #[test]
    fn the_busy_mark_scales_with_its_square_and_keeps_inside_the_clip() {
        let small = busy_dots(16.0, 0.3, None);
        let big = busy_dots(32.0, 0.3, None);
        assert_eq!(small.len(), BUSY_POINTS);
        assert_eq!(big.len(), BUSY_POINTS);
        for (s, b) in small.iter().zip(&big) {
            assert!((b.0.w - 2.0 * s.0.w).abs() < 1e-3, "{s:?} {b:?}");
        }
        for (r, _) in &big {
            assert!(r.x >= 100.0 && r.right() <= 132.0 && r.y >= 100.0 && r.bottom() <= 132.0);
        }
        let half = busy_dots(32.0, 0.3, Some(Rect::new(0.0, 0.0, 800.0, 116.0)));
        assert!(
            !half.is_empty() && half.len() < BUSY_POINTS,
            "{}",
            half.len()
        );
        assert!(half.iter().all(|(r, _)| r.bottom() <= 116.0));
        assert!(busy_dots(1.0, 0.3, None).is_empty());
    }

    /// A frame with no art of a window 300 by 200 at (100, 100) with a minimize pip, `rolled_up`
    /// or not, the pointer at `mouse`: where its pip takes a press, and the flat quads it drew
    /// there, with their colors.
    fn pip_frame(rolled_up: bool, mouse: (f32, f32)) -> (Rect, Vec<(Rect, Argb)>) {
        let art = Art::empty();
        let colours = crate::colours::Colours::default();
        let mut list = DrawList::default();
        let mut p = Painter {
            list: &mut list,
            art: &art,
            scale: 1.0,
            screen: (800.0, 600.0),
            fade: 1.0,
        };
        let mut input = InputFrame {
            mouse,
            ..InputFrame::default()
        };
        let mut ctx = Ctx {
            time: 1.0,
            dt: 1.0 / 60.0,
            input: &mut input,
            colours: &colours,
            hot: false,
        };
        let mut state = WindowState {
            open: true,
            minimize: true,
            minimized: rolled_up,
            ..WindowState::default()
        };
        window(
            &mut p,
            &mut ctx,
            &mut state,
            "Plugin",
            (300.0, 200.0),
            (100.0, 100.0),
        );
        // The art-less frame's close box stands a title bar's height in from its right edge; the
        // pip takes a press beside it, over as much and two units apart.
        let side = TITLE_BAR - 4.0;
        let slot = Rect::new(400.0 - (TITLE_BAR + 2.0) - 2.0 - side, 102.0, side, side);
        // What is drawn there, the window's ground under it aside: a pixel round it for the edge.
        let near = slot.inset(-1.0);
        let drawn = list
            .quads
            .iter()
            .filter(|q| {
                q.tex.is_none()
                    && q.dst.x >= near.x
                    && q.dst.y >= near.y
                    && q.dst.right() <= near.right()
                    && q.dst.bottom() <= near.bottom()
            })
            .map(|q| (q.dst, q.colour))
            .collect();
        (slot, drawn)
    }

    #[test]
    fn a_windows_minimize_pip_is_a_bare_triangle_pointing_down_while_whole_and_right_rolled_up() {
        let pal = crate::palette::Palette::default();
        let away = (10.0, 10.0);
        for rolled_up in [false, true] {
            let (slot, drawn) = pip_frame(rolled_up, away);
            // No face, rule, glow or edge: nothing is drawn across the place it takes a press
            // but the triangle's own lines, each a pixel across, in the pip's color.
            assert!(!drawn.is_empty(), "the pip is drawn");
            assert!(
                drawn
                    .iter()
                    .all(|(r, c)| r.w.min(r.h) == 1.0 && *c == pal.pip),
                "a pixel line at a time, in the pip's color: {drawn:?}"
            );
            let pip: Vec<Rect> = drawn.iter().map(|(r, _)| *r).collect();
            // Down: rows from its base along the top to its point. Right: columns from its base
            // down the left side to its point.
            let (along, across): (Vec<f32>, Vec<f32>) = pip
                .iter()
                .map(|r| if rolled_up { (r.h, r.y) } else { (r.w, r.x) })
                .unzip();
            let long = along[0];
            #[allow(clippy::cast_precision_loss)]
            let short = along.len() as f32;
            assert!(short >= 3.0, "{pip:?}");
            // Odd and centered on the point, each line as long as the one before or a pixel
            // shorter at both ends, coming to a single pixel.
            assert!(along.iter().all(|l| l % 2.0 == 1.0), "{along:?}");
            assert!(
                along.windows(2).all(|w| w[0] == w[1] || w[0] - w[1] == 2.0),
                "{along:?}"
            );
            assert_eq!(along.last(), Some(&1.0), "it comes to a point");
            for (l, at) in along.iter().zip(&across) {
                assert_eq!(at - across[0], (long - l) / 2.0, "{pip:?}");
            }
            for pair in pip.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                let step = if rolled_up { b.x - a.x } else { b.y - a.y };
                assert_eq!(step, 1.0, "a line a pixel on from the last: {pip:?}");
            }
            // Shaped as a font draws the glyph, not a long narrow wedge: about as deep from base
            // to point as it is long.
            let depth = short / long;
            assert!(
                (0.8..=0.95).contains(&depth),
                "{short} deep and {long} long"
            );
            // In the middle of where it takes a press, to the pixel.
            let (x0, y0, w, h) = if rolled_up {
                (pip[0].x, across[0], short, long)
            } else {
                (across[0], pip[0].y, long, short)
            };
            assert!((x0 + w / 2.0 - slot.x - slot.w / 2.0).abs() <= 0.5);
            assert!((y0 + h / 2.0 - slot.y - slot.h / 2.0).abs() <= 0.5);
            // Under the pointer it is lit, still bare: the same lines in the lit color.
            let center = (slot.x + slot.w / 2.0, slot.y + slot.h / 2.0);
            let (_, lit) = pip_frame(rolled_up, center);
            assert_ne!(pal.pip_lit, pal.pip);
            assert_eq!(
                lit,
                drawn
                    .iter()
                    .map(|(r, _)| (*r, pal.pip_lit))
                    .collect::<Vec<_>>()
            );
        }
    }

    /// A window of `art` rolled up, 200 across at (100, 100): its height, and how far down the
    /// screen each thing drawn reaches.
    fn rolled_window(art: &Art) -> (f32, Vec<f32>) {
        let colours = crate::colours::Colours::default();
        let mut list = DrawList::default();
        let mut p = Painter {
            list: &mut list,
            art,
            scale: 1.0,
            screen: (800.0, 600.0),
            fade: 1.0,
        };
        let mut input = InputFrame::default();
        let mut ctx = Ctx {
            time: 1.0,
            dt: 1.0 / 60.0,
            input: &mut input,
            colours: &colours,
            hot: false,
        };
        let mut state = WindowState {
            open: true,
            minimize: true,
            minimized: true,
            ..WindowState::default()
        };
        let high = window_rolled_height(&p);
        window(
            &mut p,
            &mut ctx,
            &mut state,
            "Plugin",
            (200.0, high),
            (100.0, 100.0),
        );
        let drawn = list.quads.iter().map(|q| q.dst.bottom()).collect();
        (high, drawn)
    }

    /// Rolled up, a window with no frame art of its own is its title bar.
    #[test]
    fn a_rolled_up_window_is_its_title_bar_with_no_room_under_it() {
        let plain = Art::empty();
        let (high, drawn) = rolled_window(&plain);
        assert_eq!(high, plain.palette().header);
        assert!(!drawn.is_empty());
        assert!(
            drawn.iter().all(|foot| *foot <= 100.0 + high),
            "nothing under it: {drawn:?}"
        );
    }

    #[test]
    fn a_line_break_inside_a_sentence_is_a_space_and_one_after_it_ends_the_paragraph() {
        let text = "How far away, in yards. Monsters inside it also\ncount as \"in combat\".\nOff by default.";
        assert_eq!(
            paragraphs(text),
            [
                "How far away, in yards. Monsters inside it also count as \"in combat\".",
                "Off by default.",
            ]
        );
        // A lowercase line goes on with the sentence, even after a colon; a capital after a comma too.
        assert_eq!(
            paragraphs("make it your heal:\nbetween the lines\nA, B,\nRoute, Loot."),
            ["make it your heal: between the lines A, B, Route, Loot."]
        );
        // A blank line or a list entry keeps its break; trailing spaces are dropped.
        assert_eq!(
            paragraphs("One \n\nTwo\n\u{2022} three\n- four\n"),
            ["One", "Two", "\u{2022} three", "- four"]
        );
        assert!(paragraphs("").is_empty());
    }

    #[test]
    fn paragraphs_are_spaced_apart_but_a_list_s_entries_are_not() {
        let lines = |l: &[&str]| l.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert_eq!(
            spaced(lines(&["One.", "Two:", "- a", "- b", "Three."])),
            lines(&[
                "One.",
                TOOLTIP_GAP,
                "Two:",
                TOOLTIP_GAP,
                "- a",
                "- b",
                TOOLTIP_GAP,
                "Three."
            ])
        );
        assert!(spaced(Vec::new()).is_empty());
    }

    #[test]
    fn a_row_the_next_word_would_fit_on_is_an_early_break() {
        let width = |s: &str| {
            #[allow(clippy::cast_precision_loss)]
            let n = s.chars().count() as f32;
            n
        };
        let rows = |r: &[&str]| r.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert_eq!(breaks_early(&rows(&["aaa bbb", "ccc"]), 10.0, width), None);
        assert_eq!(
            breaks_early(&rows(&["aaa", "bb ccc"]), 10.0, width),
            Some(0)
        );
        assert_eq!(breaks_early(&rows(&["one"]), 10.0, width), None);
    }
}
