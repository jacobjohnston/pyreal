//! Small vector pictures: lines, polylines, filled polygons, discs, rings and rounded boxes, drawn
//! smooth into a picture of their own and that picture drawn as one quad.
//!
//! The draw list ([`crate::draw::DrawList`]) holds axis-aligned quads only, so a picture made of
//! thin strokes, arcs, concave fills and soft glows is drawn here first: a [`Canvas`] records the
//! shapes in the order they are drawn, with the calls and the conventions of Dear ImGui's draw list
//! (an `add_line` stands half a pixel in from the points it is given, a ring's stroke half a pixel
//! inside its radius, a box's outline half a pixel inside its corners, a disc is a polygon of the
//! sides it is asked for), so a picture written for that draw list is drawn here as it is drawn
//! there. [`rasterise`] covers each pixel by how much of it a shape covers at its centre, with the
//! one-pixel soft edge that draw list gives its shapes, and lays the shapes over one another in
//! order. [`Picture`] keeps the result as one of the art's pictures, made again only when the
//! shapes change.

use crate::art::{Image, TexId};
use crate::draw::{Argb, Rect, WHITE};
use crate::paint::Painter;

/// A point in pixels.
pub type Pt = (f32, f32);

/// One shape, as recorded.
#[derive(Debug, Clone, PartialEq)]
pub enum Op {
    /// A line between two points, drawn half a pixel right and down of them (ImGui's `AddLine`).
    Line {
        a: Pt,
        b: Pt,
        colour: Argb,
        width: f32,
    },
    /// A line through the points, joined back to the first when `closed`.
    Polyline {
        pts: Vec<Pt>,
        closed: bool,
        colour: Argb,
        width: f32,
    },
    /// A filled polygon, convex or not.
    Fill { pts: Vec<Pt>, colour: Argb },
    /// A filled circle, drawn as a polygon of `segments` sides.
    Disc {
        c: Pt,
        r: f32,
        segments: u32,
        colour: Argb,
    },
    /// A circle's outline of `segments` sides, its stroke centred half a pixel inside `r`.
    Ring {
        c: Pt,
        r: f32,
        segments: u32,
        colour: Argb,
        width: f32,
    },
    /// A box's outline, its stroke centred half a pixel inside its corners.
    Frame {
        min: Pt,
        max: Pt,
        rounding: f32,
        colour: Argb,
        width: f32,
    },
    /// A filled box.
    Box {
        min: Pt,
        max: Pt,
        rounding: f32,
        colour: Argb,
    },
}

impl Op {
    /// Its colour.
    #[must_use]
    pub const fn colour(&self) -> Argb {
        match self {
            Self::Line { colour, .. }
            | Self::Polyline { colour, .. }
            | Self::Fill { colour, .. }
            | Self::Disc { colour, .. }
            | Self::Ring { colour, .. }
            | Self::Frame { colour, .. }
            | Self::Box { colour, .. } => *colour,
        }
    }
}

/// A recorder of shapes, with the calls of Dear ImGui's draw list. A shape whose colour is clear
/// is not kept, as that draw list keeps none.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Canvas {
    pub ops: Vec<Op>,
    path: Vec<Pt>,
}

const fn seen(colour: Argb) -> bool {
    colour >> 24 != 0
}

impl Canvas {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Forget every shape.
    pub fn clear(&mut self) {
        self.ops.clear();
        self.path.clear();
    }

    pub fn add_line(&mut self, a: Pt, b: Pt, colour: Argb, width: f32) {
        if seen(colour) {
            self.ops.push(Op::Line {
                a,
                b,
                colour,
                width,
            });
        }
    }

    pub fn add_polyline(&mut self, pts: &[Pt], colour: Argb, closed: bool, width: f32) {
        if seen(colour) && pts.len() >= 2 {
            self.ops.push(Op::Polyline {
                pts: pts.to_vec(),
                closed,
                colour,
                width,
            });
        }
    }

    pub fn add_convex_poly_filled(&mut self, pts: &[Pt], colour: Argb) {
        self.add_concave_poly_filled(pts, colour);
    }

    pub fn add_concave_poly_filled(&mut self, pts: &[Pt], colour: Argb) {
        if seen(colour) && pts.len() >= 3 {
            self.ops.push(Op::Fill {
                pts: pts.to_vec(),
                colour,
            });
        }
    }

    pub fn add_triangle_filled(&mut self, a: Pt, b: Pt, c: Pt, colour: Argb) {
        self.add_concave_poly_filled(&[a, b, c], colour);
    }

    pub fn add_quad(&mut self, a: Pt, b: Pt, c: Pt, d: Pt, colour: Argb, width: f32) {
        self.add_polyline(&[a, b, c, d], colour, true, width);
    }

    pub fn add_quad_filled(&mut self, a: Pt, b: Pt, c: Pt, d: Pt, colour: Argb) {
        self.add_concave_poly_filled(&[a, b, c, d], colour);
    }

    pub fn add_circle_filled(&mut self, c: Pt, r: f32, colour: Argb, segments: u32) {
        if seen(colour) && r > 0.0 {
            self.ops.push(Op::Disc {
                c,
                r,
                segments,
                colour,
            });
        }
    }

    pub fn add_circle(&mut self, c: Pt, r: f32, colour: Argb, segments: u32, width: f32) {
        if seen(colour) && r > 0.0 {
            self.ops.push(Op::Ring {
                c,
                r,
                segments,
                colour,
                width,
            });
        }
    }

    pub fn add_rect(&mut self, min: Pt, max: Pt, colour: Argb, rounding: f32, width: f32) {
        if seen(colour) {
            self.ops.push(Op::Frame {
                min,
                max,
                rounding,
                colour,
                width,
            });
        }
    }

    pub fn add_rect_filled(&mut self, min: Pt, max: Pt, colour: Argb, rounding: f32) {
        if seen(colour) {
            self.ops.push(Op::Box {
                min,
                max,
                rounding,
                colour,
            });
        }
    }

    pub fn path_line_to(&mut self, p: Pt) {
        self.path.push(p);
    }

    /// The arc round `c` from angle `a0` to `a1` (radians, clockwise on screen), in `segments`
    /// steps, onto the path.
    pub fn path_arc_to(&mut self, c: Pt, r: f32, a0: f32, a1: f32, segments: u32) {
        let n = segments.max(1);
        for i in 0..=n {
            let a = a0 + (a1 - a0) * frac(i, n);
            self.path.push((c.0 + cos(a) * r, c.1 + sin(a) * r));
        }
    }

    /// A cubic curve from the path's last point through `p2` and `p3` to `p4`, in `segments`
    /// steps, onto the path.
    pub fn path_bezier_cubic_to(&mut self, p2: Pt, p3: Pt, p4: Pt, segments: u32) {
        let Some(&p1) = self.path.last() else {
            self.path.push(p4);
            return;
        };
        let n = segments.max(1);
        for i in 1..=n {
            let t = frac(i, n);
            let u = 1.0 - t;
            let (w1, w2, w3, w4) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
            self.path.push((
                w1 * p1.0 + w2 * p2.0 + w3 * p3.0 + w4 * p4.0,
                w1 * p1.1 + w2 * p2.1 + w3 * p3.1 + w4 * p4.1,
            ));
        }
    }

    /// The path stroked, and forgotten.
    pub fn path_stroke(&mut self, colour: Argb, closed: bool, width: f32) {
        let pts = std::mem::take(&mut self.path);
        self.add_polyline(&pts, colour, closed, width);
    }

    /// The path filled, and forgotten.
    pub fn path_fill_convex(&mut self, colour: Argb) {
        let pts = std::mem::take(&mut self.path);
        self.add_concave_poly_filled(&pts, colour);
    }
}

fn frac(i: u32, n: u32) -> f32 {
    #[allow(clippy::cast_precision_loss)]
    // LINT-OK: a step count of a few dozen at most.
    let f = i as f32 / n as f32;
    f
}

fn sin(a: f32) -> f32 {
    pyreal_primitives::num::math::sinf(a)
}

fn cos(a: f32) -> f32 {
    pyreal_primitives::num::math::cosf(a)
}

/// A shape as the rasteriser draws it: a stroke along points, or a filled polygon.
enum Shape {
    Stroke {
        pts: Vec<Pt>,
        closed: bool,
        width: f32,
    },
    Fill(Vec<Pt>),
}

/// The points of a regular polygon of `n` sides round `c`, the first at angle 0.
fn polygon(c: Pt, r: f32, n: u32) -> Vec<Pt> {
    let n = n.max(3);
    (0..n)
        .map(|i| {
            let a = std::f32::consts::TAU * frac(i, n);
            (c.0 + cos(a) * r, c.1 + sin(a) * r)
        })
        .collect()
}

/// The outline of a box from `a` to `b`, its corners rounded `rounding` (ImGui's `PathRect`).
fn rounded(a: Pt, b: Pt, rounding: f32) -> Vec<Pt> {
    let r = rounding
        .min((b.0 - a.0).abs() * 0.5 - 1.0)
        .min((b.1 - a.1).abs() * 0.5 - 1.0);
    if r < 0.5 {
        return vec![a, (b.0, a.1), b, (a.0, b.1)];
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    // LINT-OK: a corner a few pixels round.
    let steps = ((r * 1.6).ceil() as u32).clamp(2, 12);
    let mut pts = Vec::new();
    let half = std::f32::consts::FRAC_PI_2;
    let corners = [
        ((a.0 + r, a.1 + r), 2.0 * half),
        ((b.0 - r, a.1 + r), 3.0 * half),
        ((b.0 - r, b.1 - r), 0.0),
        ((a.0 + r, b.1 - r), half),
    ];
    for (c, start) in corners {
        for i in 0..=steps {
            let t = start + half * frac(i, steps);
            pts.push((c.0 + cos(t) * r, c.1 + sin(t) * r));
        }
    }
    pts
}

/// `op` as the rasteriser draws it.
fn shape(op: &Op) -> Shape {
    match op {
        Op::Line { a, b, width, .. } => Shape::Stroke {
            pts: vec![(a.0 + 0.5, a.1 + 0.5), (b.0 + 0.5, b.1 + 0.5)],
            closed: false,
            width: *width,
        },
        Op::Polyline {
            pts, closed, width, ..
        } => Shape::Stroke {
            pts: pts.clone(),
            closed: *closed,
            width: *width,
        },
        Op::Fill { pts, .. } => Shape::Fill(pts.clone()),
        Op::Disc { c, r, segments, .. } => Shape::Fill(polygon(*c, *r, *segments)),
        Op::Ring {
            c,
            r,
            segments,
            width,
            ..
        } => Shape::Stroke {
            pts: polygon(*c, (*r - 0.5).max(0.0), *segments),
            closed: true,
            width: *width,
        },
        Op::Frame {
            min,
            max,
            rounding,
            width,
            ..
        } => Shape::Stroke {
            pts: rounded(
                (min.0 + 0.5, min.1 + 0.5),
                (max.0 - 0.5, max.1 - 0.5),
                *rounding,
            ),
            closed: true,
            width: *width,
        },
        Op::Box {
            min, max, rounding, ..
        } => Shape::Fill(rounded(*min, *max, *rounding)),
    }
}

/// The bounds of a shape's points, grown by `by`.
fn bounds(pts: &[Pt], by: f32) -> (f32, f32, f32, f32) {
    let mut b = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for p in pts {
        b = (b.0.min(p.0), b.1.min(p.1), b.2.max(p.0), b.3.max(p.1));
    }
    (b.0 - by, b.1 - by, b.2 + by, b.3 + by)
}

/// How much of segment `i` of a stroke reaching `reach` covers the pixel centred on `p`: full
/// within half a pixel less than `reach` of the segment, none past it. An open line's ends are cut
/// square at its first and last points.
fn seg_cover(p: Pt, pts: &[Pt], i: usize, closed: bool, reach: f32) -> f32 {
    let n = pts.len();
    let segs = if closed { n } else { n - 1 };
    let a = pts[i];
    let b = pts[(i + 1) % n];
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    let (px, py) = (p.0 - a.0, p.1 - a.1);
    let t = if len2 > 1e-12 {
        (px * dx + py * dy) / len2
    } else {
        0.0
    };
    let len = len2.sqrt();
    let first_open = !closed && i == 0;
    let last_open = !closed && i == segs - 1;
    let (dist, end) = if t < 0.0 {
        if first_open {
            // Past a square end: across the line, and faded over the half pixel beyond it.
            let along = -t * len;
            (perp(px, py, dx, dy, len), (0.5 - along).clamp(0.0, 1.0))
        } else {
            ((px * px + py * py).sqrt(), 1.0)
        }
    } else if t > 1.0 {
        let (qx, qy) = (p.0 - b.0, p.1 - b.1);
        if last_open {
            let along = (t - 1.0) * len;
            (perp(px, py, dx, dy, len), (0.5 - along).clamp(0.0, 1.0))
        } else {
            ((qx * qx + qy * qy).sqrt(), 1.0)
        }
    } else {
        // Inside the segment: an open end within half a pixel of the point is half covered.
        let mut end = 1.0f32;
        if first_open {
            end = end.min(0.5 + t * len);
        }
        if last_open {
            end = end.min(0.5 + (1.0 - t) * len);
        }
        (perp(px, py, dx, dy, len), end)
    };
    (reach - dist).clamp(0.0, 1.0) * end.clamp(0.0, 1.0)
}

fn perp(px: f32, py: f32, dx: f32, dy: f32, len: f32) -> f32 {
    if len <= 1e-6 {
        (px * px + py * py).sqrt()
    } else {
        (px * dy - py * dx).abs() / len
    }
}

/// The shapes `ops` drawn into a picture `w` by `h` pixels whose top-left pixel is at `origin` in
/// the shapes' coordinates: four bytes a pixel, blue first, its colour not multiplied by its alpha.
/// Each edge is measured only at the pixels within reach of it.
#[must_use]
pub fn rasterise(ops: &[Op], origin: Pt, w: u32, h: u32) -> Image {
    let (wu, hu) = (w as usize, h as usize);
    // Each pixel's colour times its alpha, and its alpha.
    let mut px = vec![[0.0f32; 4]; wu * hu];
    // The shape's cover over its box.
    let mut cov: Vec<f32> = Vec::new();
    let mut crossings: Vec<f32> = Vec::new();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let span = |lo: f32, hi: f32, o: f32, max: usize| {
        let lo = ((lo - o).floor().max(0.0) as usize).min(max);
        let hi = ((hi - o).ceil().max(0.0) as usize).min(max);
        lo..hi
    };
    for op in ops {
        let colour = op.colour();
        let channel = |s: u32| f32::from(u8::try_from((colour >> s) & 0xFF).unwrap_or(0)) / 255.0;
        let (r, g, b, a) = (channel(16), channel(8), channel(0), channel(24));
        let s = shape(op);
        let (pts, grow) = match &s {
            Shape::Stroke { pts, width, .. } => (pts, width * 0.5 + 1.0),
            Shape::Fill(pts) => (pts, 1.0),
        };
        if pts.is_empty() {
            continue;
        }
        let (x0, y0, x1, y1) = bounds(pts, grow);
        let (xs, ys) = (span(x0, x1, origin.0, wu), span(y0, y1, origin.1, hu));
        if xs.is_empty() || ys.is_empty() {
            continue;
        }
        let (bw, bh) = (xs.len(), ys.len());
        cov.clear();
        #[allow(clippy::cast_precision_loss)]
        let centre = |x: usize, y: usize| (origin.0 + x as f32 + 0.5, origin.1 + y as f32 + 0.5);
        // The pixels of the shape's box within `by` of the box `lo`..`hi`, a pixel to spare.
        let near = |lo: Pt, hi: Pt, by: f32| {
            let sx = span(lo.0 - by - 1.0, hi.0 + by + 1.0, origin.0, wu);
            let sy = span(lo.1 - by - 1.0, hi.1 + by + 1.0, origin.1, hu);
            (
                sx.start.max(xs.start)..sx.end.min(xs.end),
                sy.start.max(ys.start)..sy.end.min(ys.end),
            )
        };
        match &s {
            Shape::Stroke { pts, closed, width } => {
                cov.resize(bw * bh, 0.0);
                let n = pts.len();
                let segs = if *closed { n } else { n - 1 };
                let reach = width * 0.5 + 0.5;
                for i in 0..segs {
                    let (pa, pb) = (pts[i], pts[(i + 1) % n]);
                    let lo = (pa.0.min(pb.0), pa.1.min(pb.1));
                    let hi = (pa.0.max(pb.0), pa.1.max(pb.1));
                    let (sx, sy) = near(lo, hi, reach);
                    for y in sy {
                        for x in sx.clone() {
                            let c = seg_cover(centre(x, y), pts, i, *closed, reach);
                            let d = &mut cov[(y - ys.start) * bw + (x - xs.start)];
                            *d = d.max(c);
                        }
                    }
                }
            }
            Shape::Fill(pts) => {
                // The distance to the nearest edge, measured only near the edges.
                cov.resize(bw * bh, f32::MAX);
                let n = pts.len();
                for i in 0..n {
                    let (pa, pb) = (pts[i], pts[(i + 1) % n]);
                    let lo = (pa.0.min(pb.0), pa.1.min(pb.1));
                    let hi = (pa.0.max(pb.0), pa.1.max(pb.1));
                    let (sx, sy) = near(lo, hi, 0.5);
                    let (dx, dy) = (pb.0 - pa.0, pb.1 - pa.1);
                    let len2 = dx * dx + dy * dy;
                    for y in sy {
                        for x in sx.clone() {
                            let p = centre(x, y);
                            let (px, py) = (p.0 - pa.0, p.1 - pa.1);
                            let t = if len2 > 1e-12 {
                                ((px * dx + py * dy) / len2).clamp(0.0, 1.0)
                            } else {
                                0.0
                            };
                            let (ex, ey) = (px - t * dx, py - t * dy);
                            let d = &mut cov[(y - ys.start) * bw + (x - xs.start)];
                            *d = d.min((ex * ex + ey * ey).sqrt());
                        }
                    }
                }
                // Inside by the even-odd rule, row by row.
                for y in ys.clone() {
                    let py = centre(0, y).1;
                    crossings.clear();
                    for i in 0..n {
                        let (pa, pb) = (pts[i], pts[(i + 1) % n]);
                        if (pa.1 > py) != (pb.1 > py) {
                            crossings.push(pa.0 + (py - pa.1) / (pb.1 - pa.1) * (pb.0 - pa.0));
                        }
                    }
                    for x in xs.clone() {
                        let p = centre(x, y);
                        let inside = crossings.iter().filter(|&&cx| p.0 < cx).count() % 2 == 1;
                        let d = &mut cov[(y - ys.start) * bw + (x - xs.start)];
                        *d = if inside {
                            (0.5 + *d).min(1.0)
                        } else {
                            (0.5 - *d).max(0.0)
                        };
                    }
                }
            }
        }
        for y in ys.clone() {
            for x in xs.clone() {
                let cover = cov[(y - ys.start) * bw + (x - xs.start)];
                if cover <= 0.0 {
                    continue;
                }
                let sa = a * cover;
                let d = &mut px[y * wu + x];
                let keep = 1.0 - sa;
                *d = [
                    r * sa + d[0] * keep,
                    g * sa + d[1] * keep,
                    b * sa + d[2] * keep,
                    sa + d[3] * keep,
                ];
            }
        }
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let byte = |v: f32| (v * 255.0).round().clamp(0.0, 255.0) as u8;
    let mut bgra = Vec::with_capacity(wu * hu * 4);
    for p in px {
        if p[3] <= 0.0 {
            bgra.extend_from_slice(&[0, 0, 0, 0]);
        } else {
            let un = |c: f32| byte(c / p[3]);
            bgra.extend_from_slice(&[un(p[2]), un(p[1]), un(p[0]), byte(p[3])]);
        }
    }
    Image {
        width: w,
        height: h,
        bgra,
    }
}

/// A fingerprint of shapes and where they are drawn: the same shapes give the same one.
#[must_use]
pub fn fingerprint(ops: &[Op], at: Rect) -> u64 {
    // FNV-1a over every number's bits.
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut eat = |v: u32| {
        for b in v.to_le_bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
    };
    for v in [at.x, at.y, at.w, at.h] {
        eat(v.to_bits());
    }
    let pts = |eat: &mut dyn FnMut(u32), pts: &[Pt]| {
        for p in pts {
            eat(p.0.to_bits());
            eat(p.1.to_bits());
        }
    };
    for op in ops {
        match op {
            Op::Line {
                a,
                b,
                colour,
                width,
            } => {
                eat(1);
                pts(&mut eat, &[*a, *b]);
                eat(*colour);
                eat(width.to_bits());
            }
            Op::Polyline {
                pts: p,
                closed,
                colour,
                width,
            } => {
                eat(2);
                pts(&mut eat, p);
                eat(u32::from(*closed));
                eat(*colour);
                eat(width.to_bits());
            }
            Op::Fill { pts: p, colour } => {
                eat(3);
                pts(&mut eat, p);
                eat(*colour);
            }
            Op::Disc {
                c,
                r,
                segments,
                colour,
            } => {
                eat(4);
                pts(&mut eat, &[*c]);
                eat(r.to_bits());
                eat(*segments);
                eat(*colour);
            }
            Op::Ring {
                c,
                r,
                segments,
                colour,
                width,
            } => {
                eat(5);
                pts(&mut eat, &[*c]);
                eat(r.to_bits());
                eat(*segments);
                eat(*colour);
                eat(width.to_bits());
            }
            Op::Frame {
                min,
                max,
                rounding,
                colour,
                width,
            } => {
                eat(6);
                pts(&mut eat, &[*min, *max]);
                eat(rounding.to_bits());
                eat(*colour);
                eat(width.to_bits());
            }
            Op::Box {
                min,
                max,
                rounding,
                colour,
            } => {
                eat(7);
                pts(&mut eat, &[*min, *max]);
                eat(rounding.to_bits());
                eat(*colour);
            }
        }
    }
    h
}

impl Op {
    /// The shape's colour.
    fn colour_mut(&mut self) -> &mut Argb {
        match self {
            Self::Line { colour, .. }
            | Self::Polyline { colour, .. }
            | Self::Fill { colour, .. }
            | Self::Disc { colour, .. }
            | Self::Ring { colour, .. }
            | Self::Frame { colour, .. }
            | Self::Box { colour, .. } => colour,
        }
    }
}

/// How a picture's shapes take the art's scheme.
#[derive(Debug, Clone, Copy)]
pub enum Recolour<'k> {
    /// Each shape's colour recoloured, but for these (by their colour, any alpha), which are
    /// the scheme's own already.
    Keeping(&'k [Argb]),
    /// Drawn in the shapes' own colours.
    AsIs,
}

/// A vector picture kept as one of the art's pictures: drawn again only when its shapes or its
/// place change, into the same picture.
#[derive(Debug, Default)]
pub struct Picture {
    /// The picture, and the art it belongs to (by address: another art is a reading of the
    /// skin again, and its pictures are its own).
    tex: Option<(TexId, usize)>,
    drawn: u64,
}

impl Picture {
    /// The shapes `ops` (in screen pixels) drawn over the whole pixels of `at`, which they are cut
    /// to, in the art's scheme. Nothing is drawn where `at` is empty.
    pub fn draw(&mut self, p: &mut Painter<'_>, ops: &[Op], at: Rect) {
        let x0 = at.x.floor();
        let y0 = at.y.floor();
        let (w, h) = ((at.right().ceil() - x0), (at.bottom().ceil() - y0));
        if w < 1.0 || h < 1.0 || ops.is_empty() {
            return;
        }
        let at = Rect::new(x0, y0, w, h);
        self.keep(p, ops, (x0, y0), at, Recolour::Keeping(&[]));
    }

    /// The shapes `ops`, given from the top-left of the whole pixel `at` starts in, drawn there in
    /// the art's scheme: moved, the picture is drawn again only when its shapes or its size change.
    pub fn draw_local(&mut self, p: &mut Painter<'_>, ops: &[Op], at: Rect) {
        self.draw_local_as(p, ops, at, Recolour::Keeping(&[]));
    }

    /// [`Self::draw_local`], its shapes taking the scheme as `how` says.
    pub fn draw_local_as(&mut self, p: &mut Painter<'_>, ops: &[Op], at: Rect, how: Recolour<'_>) {
        let x0 = at.x.floor();
        let y0 = at.y.floor();
        let (w, h) = ((at.right().ceil() - x0), (at.bottom().ceil() - y0));
        if w < 1.0 || h < 1.0 || ops.is_empty() {
            return;
        }
        self.keep(p, ops, (0.0, 0.0), Rect::new(x0, y0, w, h), how);
    }

    /// The picture of `ops` from `origin` the size of `at`, made again only when they change, and
    /// shown over `at`.
    fn keep(&mut self, p: &mut Painter<'_>, ops: &[Op], origin: Pt, at: Rect, how: Recolour<'_>) {
        let size = Rect::new(origin.0, origin.1, at.w, at.h);
        let print = fingerprint(ops, size) ^ u64::from(matches!(how, Recolour::AsIs));
        let art_id = std::ptr::from_ref(p.art) as usize;
        let scheme = p.art.scheme().copied();
        let made = || match (how, scheme) {
            (Recolour::Keeping(kept), Some(s)) => {
                let mut ops = ops.to_vec();
                for op in &mut ops {
                    let c = op.colour_mut();
                    if !kept.iter().any(|k| (k ^ *c) & 0x00FF_FFFF == 0) {
                        *c = s.recolour(*c);
                    }
                }
                rasterise(&ops, origin, whole(at.w), whole(at.h))
            }
            _ => rasterise(ops, origin, whole(at.w), whole(at.h)),
        };
        let tex = match self.tex {
            Some((tex, art)) if art == art_id => {
                if print != self.drawn {
                    p.art.replace_image(tex, made());
                }
                tex
            }
            _ => {
                let tex = p.art.add_image(made());
                self.tex = Some((tex, art_id));
                tex
            }
        };
        self.drawn = print;
        Self::show(p, tex, at);
    }

    fn show(p: &mut Painter<'_>, tex: TexId, at: Rect) {
        let (w, h) = (at.w, at.h);
        let sprite = crate::art::Sprite::whole(&crate::art::TexRef {
            id: tex,
            scale: 1.0,
            width: whole(w),
            height: whole(h),
        });
        p.sprite(&sprite, at, WHITE);
    }
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn whole(v: f32) -> u32 {
    // LINT-OK: a picture a few hundred pixels across at most.
    v.max(0.0) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How much of a stroke `width` wide along the points covers the pixel centred on `p`.
    fn stroke_cover(p: Pt, pts: &[Pt], closed: bool, width: f32) -> f32 {
        let n = pts.len();
        let segs = if closed { n } else { n - 1 };
        let reach = width * 0.5 + 0.5;
        let mut best = 0.0f32;
        for i in 0..segs {
            best = best.max(seg_cover(p, pts, i, closed, reach));
            if best >= 1.0 {
                break;
            }
        }
        best
    }

    /// How much of a filled polygon covers the pixel centred on `p`, by the even-odd rule.
    fn fill_cover(p: Pt, pts: &[Pt]) -> f32 {
        let n = pts.len();
        let mut inside = false;
        let mut dist = f32::MAX;
        for i in 0..n {
            let a = pts[i];
            let b = pts[(i + 1) % n];
            if (a.1 > p.1) != (b.1 > p.1) {
                let x = a.0 + (p.1 - a.1) / (b.1 - a.1) * (b.0 - a.0);
                if p.0 < x {
                    inside = !inside;
                }
            }
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let len2 = dx * dx + dy * dy;
            let (px, py) = (p.0 - a.0, p.1 - a.1);
            let t = if len2 > 1e-12 {
                ((px * dx + py * dy) / len2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let (ex, ey) = (px - t * dx, py - t * dy);
            dist = dist.min((ex * ex + ey * ey).sqrt());
        }
        if inside {
            (0.5 + dist).min(1.0)
        } else {
            (0.5 - dist).max(0.0)
        }
    }

    /// The rasteriser as it was: every edge tested at every pixel of each shape's box. What
    /// [`rasterise`] must match.
    fn rasterise_reference(ops: &[Op], origin: Pt, w: u32, h: u32) -> Image {
        let (wu, hu) = (w as usize, h as usize);
        // Each pixel's colour times its alpha, and its alpha.
        let mut px = vec![[0.0f32; 4]; wu * hu];
        for op in ops {
            let colour = op.colour();
            let channel =
                |s: u32| f32::from(u8::try_from((colour >> s) & 0xFF).unwrap_or(0)) / 255.0;
            let (r, g, b, a) = (channel(16), channel(8), channel(0), channel(24));
            let s = shape(op);
            let (pts, grow) = match &s {
                Shape::Stroke { pts, width, .. } => (pts, width * 0.5 + 1.0),
                Shape::Fill(pts) => (pts, 1.0),
            };
            if pts.is_empty() {
                continue;
            }
            let (x0, y0, x1, y1) = bounds(pts, grow);
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let span = |lo: f32, hi: f32, o: f32, max: usize| {
                let lo = ((lo - o).floor().max(0.0) as usize).min(max);
                let hi = ((hi - o).ceil().max(0.0) as usize).min(max);
                lo..hi
            };
            for y in span(y0, y1, origin.1, hu) {
                for x in span(x0, x1, origin.0, wu) {
                    #[allow(clippy::cast_precision_loss)]
                    let at = (origin.0 + x as f32 + 0.5, origin.1 + y as f32 + 0.5);
                    let cover = match &s {
                        Shape::Stroke { pts, closed, width } => {
                            stroke_cover(at, pts, *closed, *width)
                        }
                        Shape::Fill(pts) => fill_cover(at, pts),
                    };
                    if cover <= 0.0 {
                        continue;
                    }
                    let sa = a * cover;
                    let d = &mut px[y * wu + x];
                    let keep = 1.0 - sa;
                    *d = [
                        r * sa + d[0] * keep,
                        g * sa + d[1] * keep,
                        b * sa + d[2] * keep,
                        sa + d[3] * keep,
                    ];
                }
            }
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let byte = |v: f32| (v * 255.0).round().clamp(0.0, 255.0) as u8;
        let mut bgra = Vec::with_capacity(wu * hu * 4);
        for p in px {
            if p[3] <= 0.0 {
                bgra.extend_from_slice(&[0, 0, 0, 0]);
            } else {
                let un = |c: f32| byte(c / p[3]);
                bgra.extend_from_slice(&[un(p[2]), un(p[1]), un(p[0]), byte(p[3])]);
            }
        }
        Image {
            width: w,
            height: h,
            bgra,
        }
    }

    fn alpha(img: &Image, x: u32, y: u32) -> u8 {
        img.pixel(x, y)[3]
    }

    /// A one-pixel line from a whole pixel's corner to another's is ImGui's: drawn half a pixel
    /// in, on the row of pixels below the points, solid along it and clear a row away.
    #[test]
    fn a_thin_line_lies_on_the_pixel_row_its_points_name() {
        let mut c = Canvas::new();
        c.add_line((2.0, 4.0), (14.0, 4.0), WHITE, 1.0);
        let img = rasterise(&c.ops, (0.0, 0.0), 16, 8);
        assert_eq!(alpha(&img, 8, 4), 255);
        assert_eq!(alpha(&img, 8, 3), 0);
        assert_eq!(alpha(&img, 8, 5), 0);
        // Cut square at its ends.
        assert_eq!(alpha(&img, 1, 4), 0);
        assert_eq!(alpha(&img, 15, 4), 0);
    }

    /// A thin ring is a ring: solid on it, clear inside and out.
    #[test]
    fn a_ring_is_hollow_and_a_disc_is_solid() {
        let mut c = Canvas::new();
        c.add_circle((16.0, 16.0), 10.0, WHITE, 48, 1.0);
        c.add_circle_filled((40.0, 16.0), 6.0, WHITE, 32);
        let img = rasterise(&c.ops, (0.0, 0.0), 56, 32);
        assert_eq!(alpha(&img, 15, 15), 0, "the ring's middle");
        assert!(
            alpha(&img, 6, 15) > 200 || alpha(&img, 7, 15) > 200,
            "on the ring"
        );
        assert_eq!(alpha(&img, 39, 15), 255, "the disc's middle");
        assert_eq!(alpha(&img, 48, 15), 0, "outside the disc");
    }

    /// A concave polygon is filled where it is, not across its notch.
    #[test]
    fn a_concave_fill_leaves_its_notch_clear() {
        let mut c = Canvas::new();
        // A V: two arms and a notch between them at the top.
        c.add_concave_poly_filled(
            &[
                (0.0, 0.0),
                (8.0, 0.0),
                (10.0, 10.0),
                (12.0, 0.0),
                (20.0, 0.0),
                (10.0, 20.0),
            ],
            WHITE,
        );
        let img = rasterise(&c.ops, (0.0, 0.0), 20, 20);
        assert_eq!(alpha(&img, 10, 1), 0, "the notch");
        assert_eq!(alpha(&img, 3, 1), 255, "an arm");
        assert_eq!(alpha(&img, 10, 14), 255, "the point");
    }

    /// Faint discs laid over one another build up as glows do, and a colour keeps its own
    /// channels where it is the only one drawn.
    #[test]
    fn faint_discs_build_a_soft_glow() {
        let mut c = Canvas::new();
        let g = 0x09E0_A046;
        for i in 0..4 {
            #[allow(clippy::cast_precision_loss)]
            let r = 8.0 * (1.0 - i as f32 * 0.2);
            c.add_circle_filled((10.0, 10.0), r, g, 24);
        }
        let img = rasterise(&c.ops, (0.0, 0.0), 20, 20);
        let centre = img.pixel(10, 10);
        let edge = img.pixel(17, 10);
        assert!(centre[3] > edge[3] && edge[3] > 0, "{centre:?} {edge:?}");
        assert_eq!([centre[2], centre[1], centre[0]], [0xE0, 0xA0, 0x46]);
    }

    /// An arc's steps and a curve's are the draw list's: the steps asked for, ends included.
    #[test]
    fn an_arc_and_a_curve_take_the_steps_asked_for() {
        let mut c = Canvas::new();
        c.path_arc_to((0.0, 0.0), 5.0, 0.0, 1.0, 3);
        c.path_bezier_cubic_to((1.0, 1.0), (2.0, 2.0), (3.0, 3.0), 12);
        c.path_stroke(WHITE, false, 1.0);
        let Op::Polyline { pts, .. } = &c.ops[0] else {
            panic!("a polyline");
        };
        assert_eq!(pts.len(), 4 + 12);
    }

    /// The fingerprint changes when a shape moves, and only then.
    #[test]
    fn the_fingerprint_follows_the_shapes() {
        let at = Rect::new(0.0, 0.0, 8.0, 8.0);
        let mut a = Canvas::new();
        a.add_circle_filled((4.0, 4.0), 2.0, WHITE, 12);
        let mut b = a.clone();
        assert_eq!(fingerprint(&a.ops, at), fingerprint(&b.ops, at));
        b.clear();
        b.add_circle_filled((4.5, 4.0), 2.0, WHITE, 12);
        assert_ne!(fingerprint(&a.ops, at), fingerprint(&b.ops, at));
    }

    /// The fast rasteriser draws every pixel as the reference one does.
    #[test]
    fn the_fast_rasteriser_matches_the_reference() {
        let mut c = Canvas::new();
        c.add_rect_filled((1.3, 2.0), (90.0, 61.5), 0xE012_2030, 8.0);
        c.add_rect((1.3, 2.0), (90.0, 61.5), 0xFF80_7060, 8.0, 1.0);
        c.add_line((3.0, 4.5), (80.0, 4.5), 0x0DFF_FFFF, 1.0);
        c.add_line((10.2, 50.0), (30.7, 12.1), WHITE, 2.4);
        c.add_circle((40.0, 30.0), 12.0, 0xFFD8_B860, 24, 1.5);
        for i in 0..4u8 {
            c.add_circle_filled(
                (60.0, 30.0),
                9.0 * (1.0 - f32::from(i) * 0.2),
                0x30E0_A046,
                24,
            );
        }
        c.add_concave_poly_filled(
            &[
                (20.0, 20.0),
                (28.0, 20.0),
                (30.5, 30.0),
                (32.0, 20.0),
                (40.0, 20.0),
                (30.0, 40.3),
            ],
            0xFFFF_D878,
        );
        c.add_polyline(
            &[(5.0, 55.0), (20.0, 40.0), (35.0, 58.0), (50.0, 41.0)],
            0xC0A8_C860,
            false,
            1.7,
        );
        c.add_polyline(
            &[(65.0, 45.0), (85.0, 45.0), (75.0, 58.0)],
            0xFFFF_FFFF,
            true,
            1.0,
        );
        for (origin, w, h) in [
            ((0.0, 0.0), 96, 64),
            ((-3.25, 1.5), 80, 70),
            ((20.0, 10.0), 30, 30),
        ] {
            let fast = rasterise(&c.ops, origin, w, h);
            let reference = rasterise_reference(&c.ops, origin, w, h);
            assert!(fast.bgra == reference.bgra, "{origin:?}");
        }
    }
}
