//! The HUD layout: where the player has moved each HUD element and how large they have made it,
//! and the editor that changes it.
//!
//! Every element draws at its default place. The layout then moves and scales what it drew, about
//! the element's own top-left corner (the screen's middle at its top edge for one centred on the
//! screen, [`CENTRED`]), and hands the element the pointer in its own frame while it
//! draws, so its buttons still answer where they are shown. An element's outline in the editor is
//! the box around what it drew. In the editor that box is drawn blank with the element's name on
//! it, in place of what the element drew; one with nothing to show marks out its place with
//! [`stand_in`].
//!
//! A layout is kept per world and character in a small text file in the client's settings folder
//! ([`file_name`]): a `version` line, then one line per element, `name dx dy scale`. What the
//! editor changes shows at once and is kept only when the player saves it; closing the editor with
//! changes unsaved puts back the layout last kept.
//!
//! An element the player keeps always on top has a line of its own, `on-top name`, which a client
//! from before passes over. It is drawn over the windows and has the pointer there
//! ([`crate::ui::on_top`]), but not while the editor is open.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use crate::art::Family;
use crate::draw::{Rect, WHITE};
use crate::ui::kit::Ctx;
use crate::ui::paint::{Painter, TextStyle};

/// How far a span from `at`, `len` long, must move to lie within `0..screen`; a span longer than
/// the screen keeps its start on it.
fn on_screen(at: f32, len: f32, screen: f32) -> f32 {
    if at < 0.0 || len >= screen {
        -at
    } else if at + len > screen {
        screen - (at + len)
    } else {
        0.0
    }
}

/// The elements that stand centred across the screen: they are scaled about the screen's middle
/// at their top edge, so they stay centred whatever their size and however wide they draw.
pub const CENTRED: [&str; 5] = ["parameter", "target", "stance", "hotbars", "exp"];

/// Elements no longer drawn: a layout file's line for one is dropped as it is read.
pub const RETIRED: [&str; 1] = ["automation"];

/// What element `name`, drawn over `drawn` on a screen `sw` wide, is scaled about: its top-left
/// corner, or the screen's middle at its top edge when it is [`CENTRED`].
fn pivot(name: &str, drawn: Rect, sw: f32) -> (f32, f32) {
    if CENTRED.contains(&name) {
        (sw / 2.0, drawn.y)
    } else {
        (drawn.x, drawn.y)
    }
}

/// The layout file's version: 2 since the centred bars stood on the screen's middle and scaled
/// about it. A file without a version line is version 1.
pub const VERSION: u32 = 2;

/// How the elements moved in version 2, in layout units: how far right of the screen's middle
/// each one's top-left corner stood (as version 1 scaled it about), and how far right its default
/// place moved. The stance is as it stands in peace, a selected creature's bar as the target.
const MOVED_IN_2: [(&str, f32, f32); 5] = [
    ("parameter", -401.5, -11.0),
    ("target", -161.0, -60.0),
    ("stance", -63.0, -12.0),
    ("hotbars", -283.0, -11.0),
    ("exp", -265.0, -11.0),
];

/// Placement `p` of element `name` from a version 1 file, as version 2 puts it in the same place.
fn from_version_1(name: &str, p: Placement) -> Placement {
    match MOVED_IN_2.iter().find(|(n, _, _)| *n == name) {
        Some(&(_, corner, moved)) => Placement {
            dx: p.dx + corner * (1.0 - p.scale) - moved * p.scale,
            ..p
        },
        None => p,
    }
}

/// How far right of the screen's middle the hotbars, and what stands with them, are on a touch
/// screen, in layout units.
pub const TOUCH_FOOT: f32 = 85.0;

/// The smallest and largest an element may be made.
pub const SCALE_RANGE: (f32, f32) = (0.6, 2.0);

/// Where one element is: moved by `(dx, dy)` screen pixels at the reference height of 1080 lines,
/// and scaled about its top-left corner (the screen's middle for one [`CENTRED`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    pub dx: f32,
    pub dy: f32,
    pub scale: f32,
}

impl Default for Placement {
    fn default() -> Self {
        Self {
            dx: 0.0,
            dy: 0.0,
            scale: 1.0,
        }
    }
}

impl Placement {
    #[must_use]
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// An element being drawn: where its quads begin in the list, the pointer it was lent, and what
/// was over the HUD before its frame lent that too.
#[derive(Debug)]
pub struct Open {
    name: String,
    first_quad: usize,
    first_backdrop: usize,
    mouse: (f32, f32),
    occluders: Option<Vec<Rect>>,
    /// The surface drawn before it, and last frame's popups before the frame lent them.
    surface: crate::ui::input::Surface,
    popups_last: Option<Vec<crate::ui::input::Popup>>,
    first_popup: usize,
    first_drop: usize,
    /// Kept always on top: what is lifted out once it is drawn.
    raised: Option<crate::ui::on_top::Open>,
}

/// What the pointer does to an element moved and sized where it stands, outside the editor.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Touch {
    /// A press takes hold of it.
    pub take: bool,
    /// The wheel turned over it to size it.
    pub wheel: f32,
}

/// The layout and its editor.
#[derive(Debug, Default)]
pub struct HudLayout {
    pub placements: BTreeMap<String, Placement>,
    /// The elements the player keeps always on top.
    pub on_top: BTreeSet<String>,
    /// Each element's outline this frame, after its placement.
    pub outlines: Vec<(String, Rect)>,
    /// The element the editor has selected, and where in it the drag took hold.
    pub selected: Option<String>,
    grab: Option<(f32, f32)>,
    /// The element carried outside the editor, and where in it the drag took hold.
    carried: Option<(String, (f32, f32))>,
    /// The box round what each element drew, before its placement.
    drawn: std::collections::HashMap<String, Rect>,
    /// How far each element was moved, after its placement, to keep it on the screen.
    nudges: std::collections::HashMap<String, (f32, f32)>,
    /// The screen's width the elements were last drawn on.
    screen_w: f32,
    /// The file the layout was loaded from and is saved to.
    pub file: Option<PathBuf>,
    /// The placements as last loaded or saved.
    saved: BTreeMap<String, Placement>,
    saved_on_top: BTreeSet<String>,
    /// Elements a plugin has put at a place of its own: their top-left corner on the screen, at
    /// their own size, whatever the player's placement says (which is kept for when the plugin
    /// lets go).
    pub pinned: std::collections::HashMap<String, (f32, f32)>,
    /// The editor is open: what the elements draw is hidden behind their boxes.
    pub editing: bool,
    /// The elements kept always on top, as drawn.
    pub top: crate::ui::on_top::OnTop,
    /// The editor's marks this frame, each on its element's box, and the element whose
    /// mark the pointer is over.
    pub marks: Vec<(String, Rect)>,
    pub mark_over: Option<String>,
}

/// Marks out where an element with nothing to show would stand, while the editor is open, so its
/// box can be taken hold of.
pub fn stand_in(p: &mut Painter<'_>, r: Rect) {
    p.list.fill(r, 0x0100_0000);
}

/// An element's box in the editor: blank, see-through, edged, with its name in the middle; gold
/// while it is selected. A name wider than its box is wrapped or made smaller to fit, and one that
/// cannot fit is kept on the screen. In a low box it stands left of the mark ([`mark_rect`]).
pub fn edit_box(p: &mut Painter<'_>, r: Rect, title: &str, selected: bool, over: bool) {
    let fill = if selected {
        0xB040_3418
    } else if over {
        0xB030_3840
    } else {
        0xA018_1C22
    };
    p.fill_as_is(r, fill);
    let edge = if selected { 0xFFFF_C040 } else { 0xC0FF_FFFF };
    p.outline(r, 1.5, edge);
    let mark = mark_rect(r, p);
    let low = r.h < 56.0 * p.scale && !too_small(r, p.scale);
    let r = if low {
        Rect::new(r.x, r.y, mark.x - r.x, r.h)
    } else {
        r
    };
    let (label, lines) = fitted_label(p, r, title);
    let lh = line_pitch(p, &label);
    #[allow(clippy::cast_precision_loss)] // LINT-OK: a few lines.
    let top = r.y + (r.h - lh * lines.len() as f32) / 2.0;
    for (i, line) in lines.iter().enumerate() {
        let w = p.measure(&label, line);
        let mut x = r.x + (r.w - w) / 2.0;
        if low {
            x = x.min(mark.x - 2.0 - w);
        }
        let x = x.clamp(2.0, (p.screen.0 - w - 2.0).max(2.0));
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a few lines.
        let y = p.text_top(&label, top + lh * i as f32, lh);
        p.text(&label, x.round(), y, line);
    }
}

/// Where the mark that keeps an element always on top stands for its box `r` in the editor:
/// in the upper right corner, clear of the middle, or outside a box too small to hold it.
#[must_use]
pub fn mark_rect(r: Rect, p: &Painter<'_>) -> Rect {
    let k = p.scale;
    let least = 11.0 * k;
    if too_small(r, k) {
        let side = 12.0 * k;
        let below = r.bottom() + 2.0 * k;
        let y = if below + side <= p.screen.1 {
            below
        } else {
            r.y - 2.0 * k - side
        };
        let x = r.x + (r.w - side) / 2.0;
        return Rect::new(x.clamp(0.0, (p.screen.0 - side).max(0.0)), y, side, side);
    }
    let inset = (3.0 * k).min(r.h * 0.1).min(r.w * 0.04);
    let side = (20.0 * k)
        .min(r.h - 2.0 * inset)
        .min(r.w * 0.5 - inset - 1.0)
        .max(least);
    Rect::new(r.right() - inset - side, r.y + inset, side, side)
}

/// Whether box `r` has no room for a mark beside its name and a place to take hold of it.
fn too_small(r: Rect, k: f32) -> bool {
    r.w < 25.0 * k || r.h < 11.0 * k || (r.w < 70.0 * k && r.h < 20.0 * k)
}

/// Draw the mark over `r`: a square over the outline of another, gold while its element is kept
/// always on top, else empty.
fn on_top_mark(p: &mut Painter<'_>, r: Rect, on: bool, over: bool) {
    if over {
        p.fill_as_is(r, 0xE050_5A64);
        p.outline(r, 1.0, 0xFFFF_FFFF);
    }
    let side = (r.w * 0.42).round();
    let step = (r.w * 0.21).round();
    let x = (r.x + (r.w - side - step) / 2.0).round();
    let y = (r.y + (r.h - side - step) / 2.0).round();
    let front = Rect::new(x, y, side, side);
    p.outline(front.offset(step, step), 1.0, 0xC0FF_FFFF);
    if on {
        p.fill(front, 0xFFFF_C040);
    } else {
        p.fill_as_is(front, 0xFF18_1C22);
        p.outline(front, 1.0, 0xC0FF_FFFF);
    }
}

/// How far apart the lines of an editor's label stand: closer than a paragraph's, as a label's
/// lines are few and short.
fn line_pitch(p: &Painter<'_>, label: &TextStyle) -> f32 {
    p.line_height(label) * 0.8
}

/// The largest of the editor's label sizes at which `title` fits inside `r`, on one line or
/// wrapped, and its lines; the usual size on one line where none fits.
fn fitted_label(p: &Painter<'_>, r: Rect, title: &str) -> (TextStyle, Vec<String>) {
    let k = p.scale;
    let (w, h) = (r.w - 8.0 * k, r.h - 2.0 * k);
    let style = |points: f32| TextStyle::new(Family::Body, points, WHITE).edge(0xFF00_0000);
    for points in [12.0, 11.0, 10.0, 9.0] {
        let label = style(points);
        let lh = line_pitch(p, &label);
        if p.measure(&label, title) <= w && lh <= h {
            return (label, vec![title.to_owned()]);
        }
        let lines = p.wrap(&label, title, w);
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a few lines.
        let tall = lh * lines.len() as f32;
        if tall <= h && lines.iter().all(|l| p.measure(&label, l) <= w) {
            return (label, lines);
        }
    }
    (style(12.0), vec![title.to_owned()])
}

/// The file, in the settings folder, a character's layout is kept in: by its world's address
/// (`host:port`) and its name, as two worlds, even on one host, may each have a character of one
/// name. Anything a file name cannot hold is made an underscore.
#[must_use]
pub fn file_name(address: &str, name: &str) -> String {
    format!("horizon-hud-{}-{}.txt", safe(address), safe(name))
}

/// The file a character's layout was kept in before layouts were kept per world: by its name
/// alone.
#[must_use]
pub fn earlier_file_name(name: &str) -> String {
    format!("horizon-hud-{}.txt", safe(name))
}

/// `text` with every character but an ASCII letter or digit made an underscore.
fn safe(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect()
}

impl HudLayout {
    /// The layout in `file`, or the default layout when the file is absent or unreadable.
    #[must_use]
    pub fn load(file: PathBuf) -> Self {
        let mut layout = Self {
            file: Some(file.clone()),
            ..Self::default()
        };
        if let Ok(text) = std::fs::read_to_string(&file) {
            layout.placements = parse(&text);
            layout.on_top = parse_on_top(&text);
        }
        layout.saved = layout.placements.clone();
        layout.saved_on_top = layout.on_top.clone();
        layout
    }

    /// The layout in `file`; where there is no such file, the one in `earlier`, which is then
    /// kept in `file` too. `earlier` is left as it is, since another world's character of the
    /// same name may not have carried it over yet.
    #[must_use]
    pub fn load_carrying(file: PathBuf, earlier: &std::path::Path) -> Self {
        if file.exists() {
            return Self::load(file);
        }
        let Ok(text) = std::fs::read_to_string(earlier) else {
            return Self::load(file);
        };
        let mut layout = Self {
            file: Some(file),
            placements: parse(&text),
            on_top: parse_on_top(&text),
            ..Self::default()
        };
        if let Err(e) = layout.save() {
            tracing::warn!("the HUD layout carried over was not kept: {e}");
        }
        layout.saved = layout.placements.clone();
        layout.saved_on_top = layout.on_top.clone();
        layout
    }

    /// Whether the placements differ from those last loaded or saved: an element put back where
    /// it started is no change.
    #[must_use]
    pub fn unsaved(&self) -> bool {
        let moved = |m: &BTreeMap<String, Placement>| {
            m.iter()
                .filter(|(_, p)| !p.is_default())
                .map(|(n, p)| (n.clone(), *p))
                .collect::<Vec<_>>()
        };
        moved(&self.placements) != moved(&self.saved) || self.on_top != self.saved_on_top
    }

    /// Put back the placements last loaded or saved.
    pub fn revert(&mut self) {
        self.placements = self.saved.clone();
        self.on_top = self.saved_on_top.clone();
    }

    /// Write the layout to its file.
    ///
    /// # Errors
    /// When the file cannot be written.
    pub fn save(&mut self) -> std::io::Result<()> {
        if let Some(file) = &self.file {
            if let Some(dir) = file.parent() {
                std::fs::create_dir_all(dir)?;
            }
            let mut text = render(&self.placements);
            for name in &self.on_top {
                text.push_str(&format!("{ON_TOP} {name}\n"));
            }
            std::fs::write(file, text)?;
        }
        self.saved = self.placements.clone();
        self.saved_on_top = self.on_top.clone();
        Ok(())
    }

    /// Put every element back where it started, under the windows.
    pub fn reset(&mut self) {
        self.placements.clear();
        self.on_top.clear();
    }

    fn placement(&self, name: &str) -> Placement {
        self.placements
            .get(name)
            .copied()
            .unwrap_or_else(|| Placement {
                // The map is read at arm's length, and tapped, on a touch screen.
                scale: if name == "minimap" && crate::scale::touch() {
                    1.25
                } else {
                    1.0
                },
                // The foot's middle makes room for the log at its left ([`TOUCH_FOOT`]).
                dx: if matches!(name, "hotbars" | "exp" | "stance") && crate::scale::touch() {
                    TOUCH_FOOT
                } else {
                    0.0
                },
                ..Placement::default()
            })
    }

    /// Whether element `name` stands somewhere other than its own place: the player or a plugin
    /// moved it.
    #[must_use]
    pub fn moved(&self, name: &str) -> bool {
        self.placements.get(name).is_some_and(|p| !p.is_default()) || self.pinned.contains_key(name)
    }

    /// Whether element `name` is drawn over the windows now.
    #[must_use]
    pub fn on_top(&self, name: &str) -> bool {
        !self.top.held && self.on_top.contains(name)
    }

    /// Keep element `name` always on top, or let it go back under the windows.
    pub fn set_on_top(&mut self, name: &str, on: bool) {
        if on {
            self.on_top.insert(name.to_owned());
        } else {
            self.on_top.remove(name);
        }
    }

    /// Where element `name`, drawn over `drawn`, goes at `k` screen pixels a layout unit: where a
    /// plugin put it, else the player's placement.
    fn placement_at(&self, name: &str, drawn: Rect, k: f32) -> Placement {
        match self.pinned.get(name) {
            Some(&(x, y)) => Placement {
                dx: (x - drawn.x) / k.max(f32::EPSILON),
                dy: (y - drawn.y) / k.max(f32::EPSILON),
                scale: 1.0,
            },
            None => self.placement(name),
        }
    }

    /// Start drawing element `name`: lend it the pointer and the windows over the HUD in its own
    /// frame. While `editing`, the element sees no pointer at all.
    pub fn begin(&self, name: &str, p: &Painter<'_>, ctx: &mut Ctx<'_>, editing: bool) -> Open {
        let raised = self.on_top(name).then(|| self.top.open(name, p, ctx));
        let mut open = Open {
            name: name.to_owned(),
            first_quad: p.list.quads.len(),
            first_backdrop: p.list.backdrops.len(),
            mouse: ctx.input.mouse,
            occluders: None,
            surface: ctx.input.surface,
            popups_last: None,
            first_popup: ctx.input.popups.len(),
            first_drop: ctx.drops.len(),
            raised,
        };
        if open.raised.is_none() {
            ctx.input.surface = crate::ui::surface::hud(name);
        }
        if editing {
            ctx.input.mouse = (-10_000.0, -10_000.0);
        } else if let Some(drawn) = self.drawn.get(name).copied() {
            let k = p.scale;
            let pivot = pivot(name, drawn, p.screen.0);
            let pl = self.placement_at(name, drawn, k);
            let (nx, ny) = self.nudge(name);
            let lent = |x: f32, y: f32| {
                (
                    pivot.0 + (x - nx - pivot.0 - pl.dx * k) / pl.scale,
                    pivot.1 + (y - ny - pivot.1 - pl.dy * k) / pl.scale,
                )
            };
            let (mx, my) = ctx.input.mouse;
            ctx.input.mouse = lent(mx, my);
            // The windows over the HUD, in the element's frame, so one over it keeps the pointer.
            let over: Vec<Rect> = ctx
                .input
                .occluders
                .iter()
                .map(|r| {
                    let (x, y) = lent(r.x, r.y);
                    Rect::new(x, y, r.w / pl.scale, r.h / pl.scale)
                })
                .collect();
            open.occluders = Some(std::mem::replace(&mut ctx.input.occluders, over));
            let popups = ctx
                .input
                .popups_last
                .iter()
                .map(|p| {
                    let (x, y) = lent(p.rect.x, p.rect.y);
                    let rect = Rect::new(x, y, p.rect.w / pl.scale, p.rect.h / pl.scale);
                    crate::ui::input::Popup { rect, ..*p }
                })
                .collect();
            open.popups_last = Some(std::mem::replace(&mut ctx.input.popups_last, popups));
        }
        open
    }

    /// Finish drawing an element: move and scale what it drew, note its outline, and give the
    /// pointer back.
    pub fn end(&mut self, mut open: Open, p: &mut Painter<'_>, ctx: &mut Ctx<'_>) {
        let raised = open.raised.take();
        self.settle(open, p, ctx);
        if let Some(raised) = raised {
            self.top.close(raised, p, ctx);
        }
    }

    /// [`Self::end`], short of lifting out one kept always on top.
    fn settle(&mut self, open: Open, p: &mut Painter<'_>, ctx: &mut Ctx<'_>) {
        ctx.input.mouse = open.mouse;
        if let Some(over) = open.occluders {
            ctx.input.occluders = over;
        }
        ctx.input.surface = open.surface;
        if let Some(popups) = open.popups_last {
            ctx.input.popups_last = popups;
        }
        let quads = &mut p.list.quads[open.first_quad..];
        let Some(mut bounds) = quads.first().map(|q| q.dst) else {
            return;
        };
        let hidden = self.editing;
        for q in quads.iter() {
            let (x0, y0) = (bounds.x.min(q.dst.x), bounds.y.min(q.dst.y));
            let (x1, y1) = (
                bounds.right().max(q.dst.right()),
                bounds.bottom().max(q.dst.bottom()),
            );
            bounds = Rect::new(x0, y0, x1 - x0, y1 - y0);
        }
        let k = p.scale;
        self.screen_w = p.screen.0;
        let pivot = pivot(&open.name, bounds, p.screen.0);
        let pl = self.placement_at(&open.name, bounds, k);
        let map = |r: Rect| {
            Rect::new(
                pivot.0 + (r.x - pivot.0) * pl.scale + pl.dx * k,
                pivot.1 + (r.y - pivot.1) * pl.scale + pl.dy * k,
                r.w * pl.scale,
                r.h * pl.scale,
            )
        };
        // Whatever the placement and the scale, the element stays on the screen.
        let placed = map(bounds);
        let nudge = (
            on_screen(placed.x, placed.w, p.screen.0),
            on_screen(placed.y, placed.h, p.screen.1),
        );
        let moved = |r: Rect| map(r).offset(nudge.0, nudge.1);
        if !pl.is_default() || nudge != (0.0, 0.0) {
            for q in quads.iter_mut() {
                q.dst = moved(q.dst);
                q.clip = q.clip.map(moved);
            }
            // The world is blurred where the element's grounds went.
            for (r, _) in &mut p.list.backdrops[open.first_backdrop..] {
                *r = moved(*r);
            }
            for popup in ctx.input.popups.iter_mut().skip(open.first_popup) {
                popup.rect = moved(popup.rect);
            }
            for (r, _) in ctx.drops.iter_mut().skip(open.first_drop) {
                *r = moved(*r);
            }
        }
        if hidden {
            p.list.quads.truncate(open.first_quad);
            p.list.truncate_backdrops(open.first_backdrop);
            p.list.anchored.retain(|a| a.quads.start < open.first_quad);
            ctx.input.popups.truncate(open.first_popup);
        }
        self.drawn.insert(open.name.clone(), bounds);
        self.nudges.insert(open.name.clone(), nudge);
        self.outlines.push((open.name, moved(bounds)));
    }

    fn nudge(&self, name: &str) -> (f32, f32) {
        self.nudges.get(name).copied().unwrap_or((0.0, 0.0))
    }

    /// Where a rectangle element `name` drew is shown, after its placement.
    #[must_use]
    pub fn map_rect(&self, name: &str, r: Rect, k: f32) -> Rect {
        let Some(drawn) = self.drawn.get(name).copied() else {
            return r;
        };
        let pivot = pivot(name, drawn, self.screen_w);
        let pl = self.placement_at(name, drawn, k);
        let (nx, ny) = self.nudge(name);
        Rect::new(
            pivot.0 + (r.x - pivot.0) * pl.scale + pl.dx * k + nx,
            pivot.1 + (r.y - pivot.1) * pl.scale + pl.dy * k + ny,
            r.w * pl.scale,
            r.h * pl.scale,
        )
    }

    /// A press on the mark `mark` of `name`'s box keeps that element always on top, or lets it
    /// go. Whether the pointer is over it.
    pub fn press_mark(&mut self, ctx: &mut Ctx<'_>, name: &str, mark: Rect) -> bool {
        let input = &mut *ctx.input;
        let plain = crate::ui::nav::Kind::Plain;
        input.nav.note(mark, plain, &input.occluders);
        if self.grab.is_some() || self.mark_over.is_some() || !input.hover(&mark) {
            return false;
        }
        self.mark_over = Some(name.to_owned());
        if input.pressed[0] && !input.captured {
            self.set_on_top(name, !self.on_top.contains(name));
            input.pressed[0] = false;
            input.captured = true;
        }
        true
    }

    /// Draw the mark `mark` on `name`'s box.
    pub fn draw_mark(&mut self, p: &mut Painter<'_>, name: &str, at: Rect) {
        let over = self.mark_over.as_deref() == Some(name);
        on_top_mark(p, at, self.on_top.contains(name), over);
        self.marks.push((name.to_owned(), at));
    }

    /// The editor, over the HUD: every element a blank box with its name, the selected one gold;
    /// drag to move, the wheel to resize, the mark to keep it always on top.
    pub fn edit(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>) {
        let k = p.scale;
        let outlines = std::mem::take(&mut self.outlines);
        // Drag the selected element while the button is held.
        if let (Some(name), Some((gx, gy))) = (self.selected.clone(), self.grab) {
            if ctx.input.down[0] {
                if let Some((_, r)) = outlines.iter().find(|(n, _)| *n == name) {
                    let from = self.placement(&name);
                    let pl = self.placements.entry(name).or_insert(from);
                    pl.dx += (ctx.input.mouse.0 - gx - r.x) / k;
                    pl.dy += (ctx.input.mouse.1 - gy - r.y) / k;
                }
                ctx.input.captured = true;
            } else {
                self.grab = None;
            }
        }
        // The marks are over every box, the last on top.
        self.mark_over = self.mark_over.take().filter(|_| self.grab.is_none());
        for (name, r) in outlines.iter().rev() {
            self.press_mark(ctx, name, mark_rect(*r, p));
        }
        let on_mark = self.mark_over.is_some();
        for (name, r) in &outlines {
            let selected = self.selected.as_deref() == Some(name.as_str());
            let over = ctx.input.hover(r) && !on_mark;
            edit_box(p, *r, &element_title(name), selected, over);
            if over && ctx.input.pressed[0] && !ctx.input.captured {
                self.selected = Some(name.clone());
                self.grab = Some((ctx.input.mouse.0 - r.x, ctx.input.mouse.1 - r.y));
                ctx.input.pressed[0] = false;
                ctx.input.captured = true;
            }
            if selected && over && ctx.input.wheel != 0.0 {
                let from = self.placement(name);
                let pl = self.placements.entry(name.clone()).or_insert(from);
                let step = if ctx.input.wheel > 0.0 { 0.1 } else { -0.1 };
                pl.scale = (pl.scale + step).clamp(SCALE_RANGE.0, SCALE_RANGE.1);
                ctx.input.wheel = 0.0;
            }
        }
        for (name, r) in &outlines {
            self.draw_mark(p, name, mark_rect(*r, p));
        }
        self.outlines = outlines;
    }

    /// Element `name`, drawn this frame, moved and sized as `touch` says; the layout is kept as it
    /// is let go. The editor has the elements while it is open.
    pub fn hold(&mut self, name: &str, touch: Touch, p: &Painter<'_>, ctx: &mut Ctx<'_>) {
        let mine = self.carried.as_ref().is_some_and(|(n, _)| n == name);
        let at = self.outlines.iter().rev().find(|(n, _)| n == name);
        let Some(r) = at.map(|(_, r)| *r).filter(|_| !self.editing) else {
            if mine {
                self.carried = None;
            }
            return;
        };
        let (mx, my) = ctx.input.mouse;
        if touch.take {
            self.carried = Some((name.to_owned(), (mx - r.x, my - r.y)));
            ctx.input.pressed[0] = false;
            ctx.input.captured = true;
        }
        let held = self.carried.clone().filter(|(n, _)| n == name);
        let mut keep = false;
        if let Some((_, (gx, gy))) = held {
            if ctx.input.down[0] {
                let k = p.scale.max(f32::EPSILON);
                let to = |at: f32, len: f32, screen: f32| at.clamp(0.0, (screen - len).max(0.0));
                let from = self.placement(name);
                let pl = self.placements.entry(name.to_owned()).or_insert(from);
                pl.dx += (to(mx - gx, r.w, p.screen.0) - r.x) / k;
                pl.dy += (to(my - gy, r.h, p.screen.1) - r.y) / k;
                ctx.input.captured = true;
            } else {
                self.carried = None;
                keep = true;
            }
        }
        if touch.wheel != 0.0 {
            let from = self.placement(name);
            let pl = self.placements.entry(name.to_owned()).or_insert(from);
            pl.scale =
                (pl.scale + 0.1_f32.copysign(touch.wheel)).clamp(SCALE_RANGE.0, SCALE_RANGE.1);
            keep = true;
        }
        if keep {
            if let Err(e) = self.save() {
                tracing::warn!("the HUD layout was not kept: {e}");
            }
        }
    }

    /// Element `name`'s size, 1 at 100%.
    #[must_use]
    pub fn scale(&self, name: &str) -> f32 {
        self.placement(name).scale
    }

    /// Put element `name` at `scale`, and keep that; the editor keeps it with the rest.
    pub fn size(&mut self, name: &str, scale: f32) {
        let from = self.placement(name);
        let pl = self.placements.entry(name.to_owned()).or_insert(from);
        pl.scale = scale.clamp(SCALE_RANGE.0, SCALE_RANGE.1);
        self.keep_change();
    }

    /// Put element `name` back where it starts, at the size it has, and keep that as
    /// [`Self::size`] does.
    pub fn send_home(&mut self, name: &str) {
        let scale = self.placement(name).scale;
        let home = Placement {
            scale,
            ..Placement::default()
        };
        self.placements.insert(name.to_owned(), home);
        self.keep_change();
    }

    fn keep_change(&mut self) {
        if self.editing {
            return;
        }
        if let Err(e) = self.save() {
            tracing::warn!("the HUD layout was not kept: {e}");
        }
    }

    /// The selected element's placement, for the layout window.
    #[must_use]
    pub fn selected_placement(&self) -> Option<(String, Placement)> {
        self.selected
            .as_ref()
            .map(|n| (n.clone(), self.placement(n)))
    }
}

/// The layout's name for HUD `window` of plugin `plugin`: one word, as the layout file keeps its
/// names, the window's spaces (any white space) and percent signs written as `%20` and `%25`.
#[must_use]
pub fn plugin_hud(plugin: &str, window: &str) -> String {
    let window: String = window
        .chars()
        .map(|c| match c {
            '%' => "%25".to_owned(),
            c if c.is_whitespace() => "%20".to_owned(),
            c => c.to_string(),
        })
        .collect();
    format!("{PLUGIN_HUD}{plugin}/{window}")
}

/// What a plugin HUD's layout name starts with.
const PLUGIN_HUD: &str = "plugin:";

/// The name chat window `window` is kept on top by: the docked one's is the log's element.
#[must_use]
pub fn log_window(window: u32) -> String {
    if window == 0 {
        "chat".to_owned()
    } else {
        format!("chat-{window}")
    }
}

/// Whether layout name `name` is a plugin's HUD's.
#[must_use]
pub fn is_plugin_hud(name: &str) -> bool {
    name.starts_with(PLUGIN_HUD)
}

/// An element's name as the editor labels it: a plugin's HUD by its plugin and its window.
#[must_use]
pub fn element_title(name: &str) -> String {
    if let Some(rest) = name.strip_prefix(PLUGIN_HUD) {
        return match rest.split_once('/') {
            Some((plugin, window)) => format!(
                "{plugin}: {}",
                window.replace("%20", " ").replace("%25", "%")
            ),
            None => rest.to_owned(),
        };
    }
    match name {
        "parameter" => "Parameter Bar",
        "stance" => "Stance Gauge",
        "hotbars" => "Hotbars",
        "exp" => "EXP Bar",
        "target" => "Target Info",
        "status" => "Status Info",
        "ending" => "Effects Ending Soon",
        "minimap" => "Minimap",
        "server" => "Server Info",
        "party" => "Party List",
        "duty" => "Duty List",
        "chat" => "Log Window",
        "gil" => "Currency",
        "menu" => "Main Menu",
        "tracker" => crate::ui::panels::tracker::TITLE,
        "ownbars" => "Player Vitality Bars",
        "xp-tracker" => crate::ui::panels::xp_tracker::TITLE,
        "counts" => crate::ui::panels::item_counts::TITLE,
        crate::ui::panels::day_night::ELEMENT => crate::ui::panels::day_night::TITLE,
        crate::ui::panels::rynth_bar::ELEMENT => crate::ui::panels::rynth_bar::TITLE,
        "waypoint" => crate::ui::hud::waypoint_card::TITLE,
        "activity" => crate::ui::activity::TITLE,
        "split" => "Split Stack",
        "jump" => "Jump Bar",
        "popouts" => "Popped-Out Windows",
        other => other,
    }
    .to_owned()
}

/// What the line naming an element kept always on top starts with.
const ON_TOP: &str = "on-top";

/// A layout file's text, short of the elements kept always on top.
#[must_use]
pub fn render(placements: &BTreeMap<String, Placement>) -> String {
    let mut out = format!("version {VERSION}\n");
    for (name, p) in placements.iter().filter(|(_, p)| !p.is_default()) {
        out.push_str(&format!("{name} {:.1} {:.1} {:.2}\n", p.dx, p.dy, p.scale));
    }
    out
}

/// Read a layout file's text, an older version's placements put where they were. A line that does
/// not read is skipped.
#[must_use]
pub fn parse(text: &str) -> BTreeMap<String, Placement> {
    let mut out = BTreeMap::new();
    let mut version = 1;
    for line in text.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if let ["version", v] = parts[..] {
            version = v.parse().unwrap_or(version);
        }
        if let [name, dx, dy, scale] = parts[..] {
            if RETIRED.contains(&name) {
                continue;
            }
            if let (Ok(dx), Ok(dy), Ok(scale)) = (dx.parse(), dy.parse(), scale.parse::<f32>()) {
                out.insert(
                    name.to_owned(),
                    Placement {
                        dx,
                        dy,
                        scale: scale.clamp(SCALE_RANGE.0, SCALE_RANGE.1),
                    },
                );
            }
        }
    }
    if version < 2 {
        for (name, p) in &mut out {
            *p = from_version_1(name, *p);
        }
    }
    out
}

/// The elements a layout file's text keeps always on top.
#[must_use]
pub fn parse_on_top(text: &str) -> BTreeSet<String> {
    text.lines()
        .filter_map(|line| line.strip_prefix(ON_TOP)?.strip_prefix(' '))
        .map(str::trim)
        .filter(|name| !name.is_empty() && !RETIRED.contains(name))
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_layout_reads_back_what_it_wrote_and_leaves_out_untouched_elements() {
        let mut placements = BTreeMap::new();
        placements.insert(
            "minimap".to_owned(),
            Placement {
                dx: -40.0,
                dy: 12.5,
                scale: 1.2,
            },
        );
        placements.insert("chat".to_owned(), Placement::default());
        let text = render(&placements);
        assert_eq!(text, "version 2\nminimap -40.0 12.5 1.20\n");
        let back = parse(&text);
        assert_eq!(back.len(), 1);
        assert_eq!(back["minimap"].scale, 1.2);
    }

    #[test]
    fn the_elements_on_top_have_lines_of_their_own_and_none_is_in_a_file_from_before() {
        assert!(parse_on_top("version 2\nminimap 5.0 0.0 1.20\n").is_empty());
        let text = "version 2\nminimap 5.0 0.0 1.20\non-top minimap\non-top hotbars\n\
                    on-top automation\non-top\n";
        let on_top: Vec<String> = parse_on_top(text).into_iter().collect();
        assert_eq!(on_top, ["hotbars", "minimap"], "the retired one is dropped");
        assert_eq!(parse(text).len(), 1, "passed over as places are read");
    }

    #[test]
    fn a_scale_out_of_range_is_brought_inside_it_and_a_bad_line_is_skipped() {
        let back = parse("hotbars 0 0 9\nnonsense\nexp 1 2\n");
        assert_eq!(back.len(), 1);
        assert_eq!(back["hotbars"].scale, SCALE_RANGE.1);
    }

    #[test]
    fn a_file_without_a_version_has_its_centred_bars_moved_to_where_they_stood() {
        let old = parse("parameter 25.0 15.0 1.00\nhotbars 0.0 0.0 1.50\nminimap 5.0 0.0 1.20\n");
        assert_eq!(old["parameter"].dx, 36.0, "its default moved 11 left");
        assert_eq!(old["parameter"].dy, 15.0);
        // Scaled about the middle, not its corner 283 left of it, and its default 11 further left.
        assert_eq!(old["hotbars"].dx, 141.5 + 16.5);
        assert_eq!(old["minimap"].dx, 5.0, "not centred, not moved");
        let new = parse("version 2\nparameter 25.0 15.0 1.00\n");
        assert_eq!(new["parameter"].dx, 25.0, "a version 2 file is as it reads");
    }

    #[test]
    fn a_retired_element_s_line_is_dropped_and_the_rest_read() {
        for text in [
            "version 2\nautomation 0.0 40.0 1.30\nminimap 5.0 0.0 1.20\n",
            "automation 12.0 0.0 0.80\nminimap 5.0 0.0 1.20\n",
        ] {
            let back = parse(text);
            assert!(!back.contains_key("automation"), "{text}");
            assert_eq!(back["minimap"].dx, 5.0);
            assert_eq!(render(&back), "version 2\nminimap 5.0 0.0 1.20\n");
        }
    }

    #[test]
    fn an_element_scaled_past_the_screen_s_edge_is_moved_back_onto_it() {
        assert_eq!(on_screen(10.0, 50.0, 100.0), 0.0);
        assert_eq!(on_screen(80.0, 50.0, 100.0), -30.0);
        assert_eq!(on_screen(-20.0, 50.0, 100.0), 20.0);
        assert_eq!(
            on_screen(30.0, 150.0, 100.0),
            -30.0,
            "too long: its start on the screen"
        );
    }
}
