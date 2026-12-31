//! Landscape Smoothing: retail's surface plus the visual offset of
//! [`pyreal_terrain::land::drawn`] (retail's facets rounded, within a cap of them and planes left
//! planes, kept at retail's height at buildings, statics and water and partly on roads), at a
//! strength of Low, Medium or High. Physics, picking and the server stay on retail's triangles.
//!
//! The planners work out each block's offset ([`block_field`]); the ground is meshed up to [`SUB`]
//! quads a cell, fewer where fewer keep within a few centimetres of it, and drawn at it
//! ([`crate::terrain::DrawnGround`]), the scenery is placed moved by
//! it ([`scenery_lift`]), and the land field carries it for the cover, the bodies and the camera
//! ([`crate::land::LandField::lift`]).

use std::cell::RefCell;
use std::collections::HashMap;

use glam::{Affine3A, Vec2, Vec3};
use pyreal_assets::{CellLandblock, Decode, GfxObj, LandblockInfo};
use pyreal_dat::{DbType, RetailDatStore};
use pyreal_primitives::{DataId, Frame};
use pyreal_terrain::land::drawn::{
    self, BlockField, GroundSource, Knob, Knobs, Pin, Vertex, BLOCK_METERS, SIDE,
};

use crate::asset::object::{object_affine, object_parts};

/// Quads along a land cell's side the drawn ground's full mesh has: 2 m apart.
pub const SUB: usize = 12;
/// Metres between the drawn ground's vertices.
#[allow(clippy::cast_precision_loss)]
pub const STEP: f32 = 24.0 / SUB as f32;
/// A block's drawn vertices along a side, both edges included.
pub const BLOCK_SIDE: usize = 8 * SUB + 1;
/// The height above a model's base its footprint is taken from: what meets the ground.
const FOOT: f32 = 2.5;
/// The longest side, metres, of a box a model's joins with the ground past its footprint are
/// gathered into ([`joins`]).
const JOIN_SPAN: f32 = 12.0;
/// The widest a static's footprint is, metres either way, for it to stand on the drawn ground
/// ([`small_static`]) rather than keep the ground under it at retail's height.
pub const SMALL_STATIC: f32 = 3.0;

/// The 3 by 3 records round a block as the offset's landscape, heights through `table`.
#[derive(Debug)]
pub struct Around<'a> {
    pub records: &'a [((i32, i32), Option<CellLandblock>)],
    pub table: &'a [f32; 256],
}

impl GroundSource for Around<'_> {
    fn vertex(&self, gx: i32, gy: i32) -> Option<Vertex> {
        let look = |b: (i32, i32), x: i32, y: i32| {
            let (_, r) = self.records.iter().find(|(k, _)| *k == b)?;
            let r = r.as_ref()?;
            let i = usize::try_from(x * 9 + y).ok()?;
            Some(Vertex {
                height: self.table[usize::from(r.height[i])],
                word: r.terrain[i],
            })
        };
        let (b, v) = (
            (gx.div_euclid(8), gy.div_euclid(8)),
            (gx.rem_euclid(8), gy.rem_euclid(8)),
        );
        look(b, v.0, v.1)
            .or_else(|| (v.0 == 0).then(|| look((b.0 - 1, b.1), 8, v.1)).flatten())
            .or_else(|| (v.1 == 0).then(|| look((b.0, b.1 - 1), v.0, 8)).flatten())
    }
}

fn decode<T: Decode>(store: &RetailDatStore, kind: DbType, id: DataId) -> Option<T> {
    let bytes = store.read_typed(kind, id).ok()?;
    T::decode_payload_in(store.era_of(id), id, &bytes).ok()
}

/// A model's vertices in its own frame.
fn model_vertices(store: &RetailDatStore, id: DataId) -> Vec<Vec3> {
    let mut out = Vec::new();
    for p in object_parts(store, id) {
        let Some(g) = decode::<GfxObj>(store, DbType::GfxObj, p.gfxobj) else {
            continue;
        };
        out.extend(g.vertex_array.vertices.iter().map(|v| {
            p.transform
                .transform_point3(Vec3::new(v.position.x, v.position.y, v.position.z))
        }));
    }
    out
}

/// A model's footprint in its own frame: the box, east and north, of its vertices within
/// [`FOOT`] of its base; `None` for one with none there.
#[must_use]
pub fn footprint(store: &RetailDatStore, id: DataId) -> Option<[f32; 4]> {
    let mut boxed: Option<[f32; 4]> = None;
    for q in model_vertices(store, id) {
        if q.z > FOOT {
            continue;
        }
        let b = boxed.get_or_insert([q.x, q.y, q.x, q.y]);
        *b = [b[0].min(q.x), b[1].min(q.y), b[2].max(q.x), b[3].max(q.y)];
    }
    boxed
}

/// Where a model meets the ground past its footprint `fp`, boxes in its own frame: its `vertices`
/// that `at` (its placement, block-local) puts within [`FOOT`] over the `ground` (block-local
/// heights) outside `fp`, gathered into boxes that grow while their sides stay within
/// [`JOIN_SPAN`]. A bridge's ends on its banks, high over its piers' feet.
#[must_use]
pub fn joins(
    vertices: &[Vec3],
    fp: Option<[f32; 4]>,
    at: &Affine3A,
    ground: &dyn Fn(f32, f32) -> Option<f32>,
) -> Vec<[f32; 4]> {
    let grown = |b: [f32; 4], c: [f32; 4]| {
        let g = [
            b[0].min(c[0]),
            b[1].min(c[1]),
            b[2].max(c[2]),
            b[3].max(c[3]),
        ];
        (g[2] - g[0] <= JOIN_SPAN && g[3] - g[1] <= JOIN_SPAN).then_some(g)
    };
    let mut boxes: Vec<[f32; 4]> = Vec::new();
    for q in vertices {
        if fp.is_some_and(|f| q.x >= f[0] && q.x <= f[2] && q.y >= f[1] && q.y <= f[3]) {
            continue;
        }
        let w = at.transform_point3(*q);
        if !ground(w.x, w.y).is_some_and(|h| w.z <= h + FOOT) {
            continue;
        }
        let p = [q.x, q.y, q.x, q.y];
        match boxes.iter_mut().find_map(|b| grown(*b, p).map(|g| (b, g))) {
            Some((b, g)) => *b = g,
            None => boxes.push(p),
        }
    }
    // Boxes that grew to fit together become one.
    let mut i = 0;
    while i < boxes.len() {
        let merged = (i + 1..boxes.len()).find_map(|j| grown(boxes[i], boxes[j]).map(|g| (j, g)));
        if let Some((j, g)) = merged {
            boxes[i] = g;
            boxes.swap_remove(j);
        } else {
            i += 1;
        }
    }
    boxes
}

/// The landscape's records read from the dats a block at a time as they are asked for, heights
/// through `table`: retail's ground anywhere, for [`joins`].
struct StoreGround<'a> {
    store: &'a RetailDatStore,
    table: &'a [f32; 256],
    records: RefCell<HashMap<(i32, i32), Option<CellLandblock>>>,
}

impl GroundSource for StoreGround<'_> {
    fn vertex(&self, gx: i32, gy: i32) -> Option<Vertex> {
        let look = |b: (i32, i32), x: i32, y: i32| {
            if !(0..=0xFE).contains(&b.0) || !(0..=0xFE).contains(&b.1) {
                return None;
            }
            let mut records = self.records.borrow_mut();
            let r = records.entry(b).or_insert_with(|| {
                let (x, y) = (u32::try_from(b.0).ok()?, u32::try_from(b.1).ok()?);
                let id = DataId((x << 24) | (y << 16) | 0xFFFF);
                decode::<CellLandblock>(self.store, DbType::LandBlock, id)
            });
            let r = r.as_ref()?;
            let i = usize::try_from(x * 9 + y).ok()?;
            Some(Vertex {
                height: self.table[usize::from(r.height[i])],
                word: r.terrain[i],
            })
        };
        let (b, v) = (
            (gx.div_euclid(8), gy.div_euclid(8)),
            (gx.rem_euclid(8), gy.rem_euclid(8)),
        );
        look(b, v.0, v.1)
            .or_else(|| (v.0 == 0).then(|| look((b.0 - 1, b.1), 8, v.1)).flatten())
            .or_else(|| (v.1 == 0).then(|| look((b.0, b.1 - 1), v.0, 8)).flatten())
    }
}

/// Whether footprint `fp` is a small static's: a crystal, a rock, a sign, drawn standing on the
/// drawn ground ([`scenery_lift`]) rather than pinning it.
#[must_use]
pub fn small_static(fp: [f32; 4]) -> bool {
    fp[2] - fp[0] <= SMALL_STATIC && fp[3] - fp[1] <= SMALL_STATIC
}

/// Footprint `fp` of an object at `frame` in block `block`, with `margin` round it, as global
/// ground kept at retail's height.
fn pin_of(fp: [f32; 4], frame: &Frame, block: (i32, i32), margin: f32) -> Pin {
    let at = object_affine(frame, 1.0);
    let middle = at.transform_point3(Vec3::new((fp[0] + fp[2]) * 0.5, (fp[1] + fp[3]) * 0.5, 0.0));
    let axis = Vec2::new(at.x_axis.x, at.x_axis.y).normalize_or(Vec2::X);
    #[allow(clippy::cast_precision_loss)]
    let corner = Vec2::new(block.0 as f32, block.1 as f32) * BLOCK_METERS;
    Pin {
        x: corner.x + middle.x,
        y: corner.y + middle.y,
        half: ((fp[2] - fp[0]) * 0.5, (fp[3] - fp[1]) * 0.5),
        axis: (axis.x, axis.y),
        margin,
    }
}

/// What [`pins`] keeps between blocks: each model's footprint, and each placement's [`joins`]
/// keyed by its block, whether it is a static and its index.
#[derive(Debug, Default)]
pub struct PinMemo {
    pub footprints: HashMap<u32, Option<[f32; 4]>>,
    joins: HashMap<(i32, i32, bool, usize), Vec<[f32; 4]>>,
}

/// The placements' joins [`PinMemo`] keeps at most before it starts again.
const JOINS_KEPT: usize = 1 << 16;

/// The pins of the buildings and the statics larger than [`SMALL_STATIC`] of `infos` (block `block`
/// and its neighbours) that reach it within a fade: each model's footprint, and where it meets
/// retail's ground (heights through `table`) past it ([`joins`]), kept in `memo`.
pub fn pins(
    store: &RetailDatStore,
    table: &[f32; 256],
    block: (i32, i32),
    infos: &[((i32, i32), Option<LandblockInfo>)],
    memo: &mut PinMemo,
    knobs: &Knobs,
) -> Vec<Pin> {
    let reach = knobs.get(Knob::PinFade) + 48.0;
    #[allow(clippy::cast_precision_loss)]
    let (lo, hi) = (
        Vec2::new(block.0 as f32, block.1 as f32) * BLOCK_METERS - reach,
        Vec2::new((block.0 + 1) as f32, (block.1 + 1) as f32) * BLOCK_METERS + reach,
    );
    let ground = StoreGround {
        store,
        table,
        records: RefCell::new(HashMap::new()),
    };
    if memo.joins.len() > JOINS_KEPT {
        memo.joins.clear();
    }
    let mut out = Vec::new();
    for (b, info) in infos {
        let Some(info) = info else {
            continue;
        };
        #[allow(clippy::cast_precision_loss)]
        let corner = Vec2::new(b.0 as f32, b.1 as f32) * BLOCK_METERS;
        let objects = info
            .buildings
            .iter()
            .enumerate()
            .map(|(i, o)| (i, o.id, &o.frame, knobs.get(Knob::PinBuildingMargin), false))
            .chain(
                info.objects
                    .iter()
                    .enumerate()
                    .map(|(i, o)| (i, o.id, &o.frame, knobs.get(Knob::PinStaticMargin), true)),
            );
        for (i, id, frame, margin, is_static) in objects {
            let fp = *memo
                .footprints
                .entry(id.0)
                .or_insert_with(|| footprint(store, id));
            if is_static && fp.is_none_or(small_static) {
                continue;
            }
            let joined = memo
                .joins
                .entry((b.0, b.1, is_static, i))
                .or_insert_with(|| {
                    let height = |x: f32, y: f32| {
                        Some(drawn::retail_height(&ground, corner.x + x, corner.y + y))
                    };
                    joins(
                        &model_vertices(store, id),
                        fp,
                        &object_affine(frame, 1.0),
                        &height,
                    )
                });
            for f in fp.iter().chain(joined.iter()) {
                let pin = pin_of(*f, frame, *b, margin);
                let r = pin.reach();
                if pin.x + r >= lo.x && pin.x - r <= hi.x && pin.y + r >= lo.y && pin.y - r <= hi.y
                {
                    out.push(pin);
                }
            }
        }
    }
    out
}

/// How far round a waterfall the ground is kept as retail has it, metres, and how far the land
/// drops between water and water beside it for a fall to lie there.
const FALL_KEPT: f32 = 40.0;
const FALL_DROP: f32 = 4.0;

/// The pins that keep the ground of the waterfalls on and about block `block` as retail has it:
/// a round of [`FALL_KEPT`] about each vertex painted as a fall's face, and about each water
/// vertex with water or painted water more than [`FALL_DROP`] under or over it beside it.
#[must_use]
pub fn fall_pins(src: &Around<'_>, block: (i32, i32)) -> Vec<Pin> {
    use pyreal_terrain::land::water::FAUX_WATER_RUNNING;
    let wet = |v: &Vertex| {
        let t = (v.word >> 2) & 0x1F;
        drawn::is_water(v.word) || t == FAUX_WATER_RUNNING
    };
    let mut out = Vec::new();
    for gx in block.0 * 8 - 8..=block.0 * 8 + 16 {
        for gy in block.1 * 8 - 8..=block.1 * 8 + 16 {
            let Some(v) = src.vertex(gx, gy).filter(wet) else {
                continue;
            };
            let face = (v.word >> 2) & 0x1F == FAUX_WATER_RUNNING;
            let stepped = [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|&(dx, dy)| {
                src.vertex(gx + dx, gy + dy)
                    .filter(wet)
                    .is_some_and(|n| (n.height - v.height).abs() > FALL_DROP)
            });
            if face || stepped {
                #[allow(clippy::cast_precision_loss)] // vertex counts
                out.push(Pin::round(gx as f32 * 24.0, gy as f32 * 24.0, FALL_KEPT));
            }
        }
    }
    out
}

/// Block `block`'s offset from the records round it, its `pins` and the `knobs`.
#[must_use]
pub fn block_field(src: &Around<'_>, block: (i32, i32), pins: &[Pin], knobs: &Knobs) -> BlockField {
    drawn::block_field(src, block, pins, knobs)
}

/// The offset at block-local metre sample `(x, y)` (0 to 192 each).
#[must_use]
pub fn at_sample(field: &BlockField, x: usize, y: usize) -> (f32, f32) {
    let k = y.min(SIDE - 1) * SIDE + x.min(SIDE - 1);
    (
        field.offset.get(k).copied().unwrap_or(0.0),
        field.weight.get(k).copied().unwrap_or(0.0),
    )
}

/// How much of the offset a thing `above` metres over retail's ground keeps: all of it on the
/// ground, none from the knobs' height up.
#[must_use]
pub fn keep(knobs: &Knobs, above: f32) -> f32 {
    let (lo, hi) = (knobs.get(Knob::ShiftFade), knobs.get(Knob::ShiftGone));
    let t = ((above - lo) / (hi - lo).max(1e-3)).clamp(0.0, 1.0);
    1.0 - t * t * (3.0 - 2.0 * t)
}

/// How far a piece of scenery of block `block` at block-local `at` is drawn above where it
/// stands: the drawn ground's `offset` (at block-local metres) averaged over its stance, faded as
/// it stands higher over retail's ground, never under the drawn ground there but by as much as
/// retail sinks or buries it.
#[must_use]
pub fn scenery_lift(
    offset: &dyn Fn(f32, f32) -> f32,
    src: &Around<'_>,
    block: (i32, i32),
    at: Vec3,
    knobs: &Knobs,
) -> f32 {
    #[allow(clippy::cast_precision_loss)]
    let corner = Vec2::new(block.0 as f32, block.1 as f32) * BLOCK_METERS;
    let retail = drawn::retail_height(src, corner.x + at.x, corner.y + at.y);
    let k = keep(knobs, at.z - retail);
    if k <= 0.0 {
        return 0.0;
    }
    let near = drawn::body_offset(offset, at.x, at.y, knobs);
    let ground = drawn::Drawn {
        offset: near,
        height: retail.min(at.z) + offset(at.x, at.y),
    };
    drawn::shift(at.z, ground, k)
}
