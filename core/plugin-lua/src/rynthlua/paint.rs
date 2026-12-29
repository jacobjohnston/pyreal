//! What a script's windows are drawn with: letters, rectangles and lines as the triangles
//! `ui.immediate.frame` takes, gathered here so that Lua writes no vertex itself.
//!
//! The letters are Noto Sans (`font/bake.py`), SIL Open Font License 1.1, `font/NotoSans-OFL.txt`.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::OnceLock;

use mlua::{Lua, Table, Value};

const FONT: &[u8] = include_bytes!("font/noto-sans.bin");
/// The letters' height, in the window's own pixels.
const PIXELS: f32 = 13.0;
/// The texture the letters and every plain shape are drawn from.
const PAGE: i64 = 1;
/// A vertex's bytes: where it is, where on its texture, and its color.
const VERTEX: usize = 20;
/// The most vertices of a frame; what is past them is not drawn.
const MAX_VERTICES: usize = 200_000;
/// The longest text drawn or measured, in bytes.
const MAX_TEXT: usize = 4096;

#[derive(Debug, Clone, Copy, Default)]
struct Glyph {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    advance: f32,
    down: f32,
}

#[derive(Debug)]
struct Size {
    pixels: f32,
    line: f32,
    /// By character: those below 256 at their own place, the few others after.
    low: Vec<Glyph>,
    high: Vec<(char, Glyph)>,
}

impl Size {
    fn glyph(&self, c: char) -> Glyph {
        let known = |c: char| match self.low.get(c as usize) {
            Some(g) => (g.advance > 0.0).then_some(*g),
            None => self.high.iter().find(|(h, _)| *h == c).map(|(_, g)| *g),
        };
        known(c).or_else(|| known('?')).unwrap_or_default()
    }
}

#[derive(Debug)]
struct Font {
    width: usize,
    height: usize,
    sizes: Vec<Size>,
    page: &'static [u8],
}

fn font() -> &'static Font {
    static READ: OnceLock<Font> = OnceLock::new();
    READ.get_or_init(|| {
        let mut at = 0;
        let mut u16_ = || {
            at += 2;
            u16::from_le_bytes([FONT[at - 2], FONT[at - 1]])
        };
        let (width, height, sizes) = (u16_(), u16_(), u16_());
        let mut out = Vec::new();
        for _ in 0..sizes {
            let (pixels, line, _ascent, count) = (u16_(), u16_(), u16_(), u16_());
            let mut size = Size {
                pixels: f32::from(pixels),
                line: f32::from(line),
                low: vec![Glyph::default(); 256],
                high: Vec::new(),
            };
            for _ in 0..count {
                let (code, x, y) = (u16_(), u16_(), u16_());
                let [w, h] = u16_().to_le_bytes();
                let [adjust, down] = u16_().to_le_bytes();
                let glyph = Glyph {
                    x: f32::from(x),
                    y: f32::from(y),
                    w: f32::from(w),
                    h: f32::from(h),
                    advance: f32::from(w) + f32::from(adjust.cast_signed()),
                    down: f32::from(down.cast_signed()),
                };
                match size.low.get_mut(usize::from(code)) {
                    Some(slot) => *slot = glyph,
                    None => size
                        .high
                        .extend(char::from_u32(code.into()).map(|c| (c, glyph))),
                }
            }
            out.push(size);
        }
        Font {
            width: width.into(),
            height: height.into(),
            sizes: out,
            page: &FONT[at..],
        }
    })
}

#[derive(Debug)]
struct Command {
    clip: [f32; 4],
    texture: i64,
    first: usize,
    count: usize,
}

/// A window's triangles, as ranges of the frame's.
#[derive(Debug, Default)]
struct List {
    vertices: usize,
    indices: usize,
    commands: Vec<Command>,
}

/// Triangles of one or more lists, and where the next are cut.
#[derive(Debug, Default)]
struct Shapes {
    clip: [f32; 4],
    vertices: Vec<u8>,
    indices: Vec<u32>,
    lists: Vec<List>,
}

impl Shapes {
    fn begin(&mut self) {
        self.lists.push(List {
            vertices: self.vertices.len() / VERTEX,
            indices: self.indices.len(),
            commands: Vec::new(),
        });
    }

    /// Room for `more` vertices in the last list.
    fn room(&self, more: usize) -> bool {
        !self.lists.is_empty() && self.vertices.len() / VERTEX + more <= MAX_VERTICES
    }

    /// `count` indices just added are of `texture` inside `clip`.
    fn command(&mut self, texture: i64, clip: [f32; 4], count: usize) {
        let Some(list) = self.lists.last_mut() else {
            return;
        };
        match list.commands.last_mut() {
            Some(c) if c.clip == clip && c.texture == texture => c.count += count,
            _ => list.commands.push(Command {
                clip,
                texture,
                first: self.indices.len() - count - list.indices,
                count,
            }),
        }
    }

    /// Draw `other`'s one list at `x, y`, cut to the clip.
    fn put(&mut self, other: &Self, x: f32, y: f32) {
        let Some(from) = other.lists.first() else {
            return;
        };
        if !self.room(other.vertices.len() / VERTEX) {
            return;
        }
        let base = index(self.vertices.len() / VERTEX)
            - self.lists.last().map_or(0, |l| index(l.vertices));
        for v in other.vertices.as_chunks::<VERTEX>().0 {
            for (at, by) in [(0, x), (4, y)] {
                let old = f32::from_le_bytes([v[at], v[at + 1], v[at + 2], v[at + 3]]);
                self.vertices.extend((old + by).to_le_bytes());
            }
            self.vertices.extend(&v[8..]);
        }
        let [l, t, r, b] = self.clip;
        for c in &from.commands {
            let clip = [
                (c.clip[0] + x).max(l),
                (c.clip[1] + y).max(t),
                (c.clip[2] + x).min(r),
                (c.clip[3] + y).min(b),
            ];
            if clip[2] > clip[0] && clip[3] > clip[1] {
                let run = &other.indices[c.first..c.first + c.count];
                self.indices.extend(run.iter().map(|i| i + base));
                self.command(c.texture, clip, c.count);
            }
        }
    }
}

#[derive(Debug)]
struct Painter {
    /// The screen's pixels to one of the window's.
    scale: f32,
    size: usize,
    /// The window's pixels to one of the letters' page.
    unit: f32,
    frame: Shapes,
    /// What one window's script is drawing now, and what each drew last.
    body: Shapes,
    on_body: bool,
    kept: BTreeMap<i64, Shapes>,
    sent: Option<(String, Vec<u8>)>,
}

impl Default for Painter {
    fn default() -> Self {
        Self {
            scale: 1.0,
            size: 0,
            unit: 1.0,
            frame: Shapes::default(),
            body: Shapes::default(),
            on_body: false,
            kept: BTreeMap::new(),
            sent: None,
        }
    }
}

impl Painter {
    fn on(&mut self) -> &mut Shapes {
        if self.on_body {
            &mut self.body
        } else {
            &mut self.frame
        }
    }

    /// Draw for a screen of `scale` pixels to one; answers a line's height.
    fn rescale(&mut self, scale: f32) -> f32 {
        self.scale = if scale.is_finite() {
            scale.clamp(0.25, 8.0)
        } else {
            1.0
        };
        let sizes = &font().sizes;
        self.size = sizes
            .iter()
            .position(|s| s.pixels >= PIXELS * self.scale - 0.5)
            .unwrap_or(sizes.len() - 1);
        let size = &sizes[self.size];
        self.unit = PIXELS / size.pixels;
        (size.line * self.unit * self.scale).round() / self.scale
    }

    /// `v` at the edge of a pixel of the screen's.
    fn snap(&self, v: f32) -> f32 {
        (v * self.scale).round() / self.scale
    }

    fn advance(&self, c: char) -> f32 {
        let size = &font().sizes[self.size];
        match c {
            '\t' => size.glyph(' ').advance * 4.0 * self.unit,
            c if c.is_control() => 0.0,
            c => size.glyph(c).advance * self.unit,
        }
    }

    /// A shape of `points`, each `x, y, u, v`, as a fan.
    fn fan(&mut self, texture: i64, points: &[[f32; 4]], color: u32) {
        let on = self.on();
        let clip = on.clip;
        if color >> 24 == 0
            || points.len() < 3
            || !on.room(points.len())
            || clip[2] <= clip[0]
            || clip[3] <= clip[1]
            || points.iter().flatten().any(|v| !v.is_finite())
        {
            return;
        }
        let of_list = on.lists.last().map_or(0, |l| l.vertices);
        let base = index(on.vertices.len() / VERTEX - of_list);
        for p in points {
            for v in p {
                on.vertices.extend(v.to_le_bytes());
            }
            on.vertices.extend(color.to_le_bytes());
        }
        for i in 2..index(points.len()) {
            on.indices.extend([base, base + i - 1, base + i]);
        }
        on.command(texture, clip, (points.len() - 2) * 3);
    }

    fn quad(&mut self, texture: i64, at: [f32; 4], uv: [f32; 4], color: u32) {
        let [l, t, r, b] = at;
        let [c0, c1, c2, c3] = self.on().clip;
        if r <= c0 || l >= c2 || b <= c1 || t >= c3 {
            return;
        }
        let [u0, v0, u1, v1] = uv;
        self.fan(
            texture,
            &[
                [l, t, u0, v0],
                [r, t, u1, v0],
                [r, b, u1, v1],
                [l, b, u0, v1],
            ],
            color,
        );
    }

    /// The middle of the page's solid cell.
    fn solid() -> [f32; 2] {
        let f = font();
        [1.5 / width(f.width), 1.5 / width(f.height)]
    }

    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: u32) {
        let [u, v] = Self::solid();
        let at = [x, y, x + w, y + h].map(|v| self.snap(v));
        self.quad(PAGE, at, [u, v, u, v], color);
    }

    fn poly(&mut self, points: &[f32], color: u32) {
        let [u, v] = Self::solid();
        let points: Vec<_> = points
            .as_chunks::<2>()
            .0
            .iter()
            .take(64)
            .map(|p| [p[0], p[1], u, v])
            .collect();
        self.fan(PAGE, &points, color);
    }

    fn text(&mut self, x: f32, y: f32, text: &str, color: u32) {
        let f = font();
        let size = &f.sizes[self.size];
        let page = [width(f.width), width(f.height)];
        let right = self.on().clip[2];
        let (y, mut pen) = (self.snap(y), x);
        for c in text.chars() {
            if pen >= right {
                break;
            }
            let g = size.glyph(c);
            if !c.is_control() && g.w > 0.0 {
                let (l, t) = (self.snap(pen), y + g.down * self.unit);
                self.quad(
                    PAGE,
                    [l, t, l + g.w * self.unit, t + g.h * self.unit],
                    [
                        g.x / page[0],
                        g.y / page[1],
                        (g.x + g.w) / page[0],
                        (g.y + g.h) / page[1],
                    ],
                    color,
                );
            }
            pen += self.advance(c);
        }
    }

    /// The frame, unless it is the last one again; `key` is what else of it could have changed.
    fn finish(&mut self, lua: &Lua, key: &str) -> mlua::Result<(Value, Value)> {
        let frame = std::mem::take(&mut self.frame);
        let of_indices = frame.vertices.len();
        let mut bytes = frame.vertices;
        bytes.extend(frame.indices.iter().flat_map(|i| i.to_le_bytes()));
        let key = format!("{key}{:?}", frame.lists);
        if self
            .sent
            .as_ref()
            .is_some_and(|(k, b)| *k == key && *b == bytes)
        {
            return Ok((Value::Nil, Value::Nil));
        }
        let range = |at: usize, end: usize| {
            let t = lua.create_table()?;
            t.set("at", at)?;
            t.set("len", end - at)?;
            mlua::Result::Ok(t)
        };
        let out = lua.create_table()?;
        for (i, l) in frame.lists.iter().enumerate() {
            let next = frame.lists.get(i + 1);
            let list = lua.create_table()?;
            let last = next.map_or(of_indices, |n| n.vertices * VERTEX);
            list.set("vertices", range(l.vertices * VERTEX, last)?)?;
            let last = next.map_or(bytes.len(), |n| of_indices + n.indices * 4);
            list.set("indices", range(of_indices + l.indices * 4, last)?)?;
            let commands = lua.create_table()?;
            for c in &l.commands {
                let t = lua.create_table()?;
                t.set("clip", c.clip.to_vec())?;
                t.set("texture", c.texture)?;
                t.set("first", c.first)?;
                t.set("count", c.count)?;
                commands.push(t)?;
            }
            list.set("commands", commands)?;
            out.push(list)?;
        }
        let data = Value::Buffer(lua.create_buffer(&bytes)?);
        self.sent = Some((key, bytes));
        Ok((data, Value::Table(out)))
    }
}

#[allow(clippy::cast_possible_truncation)]
fn index(n: usize) -> u32 {
    n as u32
}

#[allow(clippy::cast_precision_loss)]
fn width(n: usize) -> f32 {
    n as f32
}

/// A color as the library gives it: `0xAABBGGRR`.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn color(v: f64) -> u32 {
    v as u32
}

/// The start of `text` that is drawn.
fn cut(text: &mlua::LuaString) -> String {
    let bytes = text.as_bytes();
    String::from_utf8_lossy(&bytes[..bytes.len().min(MAX_TEXT)]).into_owned()
}

/// The painter's calls, as `init.lua`'s library reads them. A script is never given them.
pub(super) fn natives(lua: &Lua) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    let painter = Rc::new(RefCell::new(Painter::default()));
    macro_rules! add {
        ($name:literal, |$lua:tt, $p:ident, $args:tt: $ty:ty| $body:expr) => {
            let p = Rc::clone(&painter);
            t.set(
                $name,
                lua.create_function(move |$lua, $args: $ty| {
                    #[allow(unused_mut)]
                    let mut $p = p.borrow_mut();
                    Ok($body)
                })?,
            )?;
        };
    }
    // The page of letters: its width, height and pixels.
    add!("page", |lua, _p, (): ()| {
        let f = font();
        let mut pixels = Vec::with_capacity(f.page.len() * 4);
        for a in f.page {
            pixels.extend([255, 255, 255, *a]);
        }
        (f.width, f.height, lua.create_buffer(pixels)?)
    });
    add!("scale", |_, p, scale: f32| p.rescale(scale));
    add!("width", |_, p, text: mlua::LuaString| cut(&text)
        .chars()
        .map(|c| p.advance(c))
        .sum::<f32>());
    // How many bytes of a text are no wider than `width`, and how wide they are.
    add!("fit", |_, p, (text, width): (mlua::LuaString, f32)| {
        let (mut bytes, mut w) = (0, 0.0);
        for c in cut(&text).chars() {
            let next = w + p.advance(c);
            if next > width {
                break;
            }
            (bytes, w) = (bytes + c.len_utf8(), next);
        }
        (bytes, w)
    });
    // A frame begins; then each of its windows does.
    add!("clear", |_, p, (): ()| {
        p.on_body = false;
        p.frame = Shapes::default();
    });
    add!("window", |_, p, (): ()| p.frame.begin());
    // One window's script begins to draw, at the window's own top left.
    add!("begin", |_, p, (): ()| {
        p.body = Shapes::default();
        p.body.begin();
    });
    add!("on_body", |_, p, on: bool| p.on_body = on);
    // What it drew is window `id`'s from now on; `nil` drops it.
    add!("keep", |_, p, id: Option<i64>| {
        let body = std::mem::take(&mut p.body);
        if let Some(id) = id {
            p.kept.insert(id, body);
        }
    });
    add!("forget", |_, p, id: i64| {
        p.kept.remove(&id);
    });
    add!("body", |_, p, (id, x, y): (i64, f32, f32)| {
        let (x, y) = (p.snap(x), p.snap(y));
        let Painter { kept, frame, .. } = &mut *p;
        if let Some(body) = kept.get(&id) {
            frame.put(body, x, y);
        }
    });
    add!("clip", |_, p, (l, t, r, b): (f32, f32, f32, f32)| {
        let clip = [l, t, r, b].map(|v| p.snap(v));
        p.on().clip = clip;
    });
    add!(
        "rect",
        |_, p, (x, y, w, h, c): (f32, f32, f32, f32, f64)| p.rect(x, y, w, h, color(c))
    );
    // The line around a rectangle, a pixel of the screen's wide.
    add!(
        "border",
        |_, p, (x, y, w, h, c): (f32, f32, f32, f32, f64)| {
            let (one, c) = (1.0 / p.scale, color(c));
            p.rect(x, y, w, one, c);
            p.rect(x, y + h - one, w, one, c);
            p.rect(x, y + one, one, h - 2.0 * one, c);
            p.rect(x + w - one, y + one, one, h - 2.0 * one, c);
        }
    );
    // A picture of the game's, `uv` of it.
    add!("image", |_,
                   p,
                   (texture, at, uv, c): (
        i64,
        [f32; 4],
        [f32; 4],
        f64
    )| {
        let [x, y, w, h] = at;
        let at = [x, y, x + w, y + h].map(|v| p.snap(v));
        p.quad(texture, at, uv, color(c));
    });
    add!("poly", |_, p, (points, c): (Vec<f32>, f64)| {
        p.poly(&points, color(c));
    });
    add!("text", |_,
                  p,
                  (x, y, text, c): (
        f32,
        f32,
        mlua::LuaString,
        f64
    )| {
        p.text(x, y, &cut(&text), color(c));
    });
    add!("finish", |lua, p, key: String| p.finish(lua, &key)?);
    Ok(t)
}
