//! `--retail-sky`: the day group's own sky as retail drew it behind the land, laid in place of the
//! engine's. Every sky object of the pass before the landscape in the dats' order (the dome, the
//! night layer, the moons, the sun, the cloud deck; with `--retail-rain` the far curtain of rain),
//! each over the last with no depth and no fog, lit by its luminosity, the ambient light and the
//! sun, and blended in the pictures' own colours. Painted once for the view: a still's.

use glam::{Mat3, Quat, Vec2, Vec3};
use pyreal_assets::{Decode, GfxObj, Setup, Surface};
use pyreal_dat::{DbType, RetailDatStore};
use pyreal_engine::asset::mesh::{gfxobj_mesh, Sides};
use pyreal_engine::asset::texture::{PixelLayout, TexturePixels, TextureSource};
use pyreal_engine::camera::Camera;
use pyreal_engine::heavens::RETAIL_RAIN_FLOOR;
use pyreal_engine::sky::SkyLight;
use pyreal_engine::world::Region;
use pyreal_primitives::num::math::{logf, tanf};
use pyreal_primitives::{DataId, Frame};

/// The surface record's type bits read here.
const PICTURE: u32 = 0x2 | 0x4;
const CLIP_MAP: u32 = 0x4;
const TRANSLUCENT: u32 = 0x10;
const ALPHA: u32 = 0x100;
const ADDITIVE: u32 = 0x1_0000;

/// What the sky is painted for.
pub struct Sight<'a> {
    pub store: &'a RetailDatStore,
    pub region: &'a Region,
    pub light: &'a SkyLight,
    pub camera: &'a Camera,
    /// The eye from the south-west corner of its landblock, where the sky's objects stand.
    pub eye: Vec3,
    pub clock: f64,
    pub rain: bool,
    pub size: (u32, u32),
}

/// How a surface is laid over what is behind it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lay {
    /// In place of it.
    Opaque,
    /// Over it, by the picture's alpha and the surface's share.
    Over,
    /// Added to it, by the same.
    Add,
    /// Added to it whole.
    AddWhole,
}

/// How retail blends a surface of type `ty`, on an object part see-through when `clear`: a clip
/// map that is translucent too blends over what is behind it, though marked additive.
fn lay_of(ty: u32, clear: bool) -> Lay {
    let blended = ty & (ALPHA | ADDITIVE) != 0;
    if ty & CLIP_MAP != 0 || (ty & TRANSLUCENT != 0 && !blended) {
        return Lay::Over;
    }
    match (ty & ALPHA != 0, ty & ADDITIVE != 0) {
        (true, true) => Lay::Add,
        (true, false) => Lay::Over,
        (false, true) => Lay::AddWhole,
        (false, false) if clear => Lay::Over,
        (false, false) => Lay::Opaque,
    }
}

/// One surface's picture and how it is laid over what is behind it.
struct Paint {
    levels: Vec<(usize, usize, Vec<u8>)>,
    scroll: Vec2,
    /// Its picture repeats; one laid once is held at its edges.
    tiled: bool,
    lay: Lay,
    /// Its share after its surface's translucency and its object's, 0 to 1.
    share: f32,
    /// Drawn from its front alone.
    one_sided: bool,
}

/// One triangle from the eye: a corner, its edges and normal, its pictures' places and light.
struct Tri {
    paint: usize,
    a: Vec3,
    edges: [Vec3; 2],
    normal: Vec3,
    uv: [Vec2; 3],
    lit: [Vec3; 3],
}

fn decode<T: Decode>(store: &RetailDatStore, kind: DbType, id: DataId) -> Option<T> {
    let bytes = store.read_typed(kind, id).ok()?;
    T::decode_payload_in(store.era_of(id), id, &bytes).ok()
}

fn glam_of(f: &Frame) -> (Mat3, Vec3) {
    let q = Quat::from_xyzw(f.rotation.x, f.rotation.y, f.rotation.z, f.rotation.w);
    (
        Mat3::from_quat(q),
        Vec3::new(f.origin.x, f.origin.y, f.origin.z),
    )
}

/// The graphics objects of sky object `id`, each with where it stands in it.
fn parts_of(store: &RetailDatStore, id: DataId) -> Vec<(DataId, Mat3, Vec3)> {
    if id.0 >> 24 == 0x01 {
        return vec![(id, Mat3::IDENTITY, Vec3::ZERO)];
    }
    let Some(setup) = decode::<Setup>(store, DbType::Setup, id) else {
        return Vec::new();
    };
    let rest = setup.placement_frames.values().next();
    let place = |k: usize| rest.and_then(|p| p.frames.get(k)).map(glam_of);
    let parts = setup.parts.iter().enumerate();
    parts
        .map(|(k, &p)| {
            let (turn, at) = place(k).unwrap_or((Mat3::IDENTITY, Vec3::ZERO));
            (p, turn, at)
        })
        .collect()
}

/// The surface's picture, its levels in the dats' own colours, or its solid colour.
fn picture(store: &RetailDatStore, s: &Surface) -> Option<Vec<(usize, usize, Vec<u8>)>> {
    let px = match s.orig_texture_id.filter(|_| s.surface_type & PICTURE != 0) {
        Some(id) => TextureSource::new(store)
            .decode_keyed_with(id, s.surface_type & CLIP_MAP != 0, |_, _, _| {})
            .ok()?,
        None => TexturePixels::solid(s.color_value?.to_le_bytes()),
    };
    if px.layout != PixelLayout::Bgra8 {
        return None;
    }
    let side = |n: u32, k: usize| (n as usize >> k).max(1);
    let levels = px.levels.into_iter().enumerate();
    Some(
        levels
            .map(|(k, l)| (side(px.width, k), side(px.height, k), l))
            .collect(),
    )
}

/// The picture `(w, h, texels)` at `uv`, repeating when `tiled`, red to alpha from 0 to 1.
#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
fn sample((w, h, px): &(usize, usize, Vec<u8>), uv: Vec2, tiled: bool) -> glam::Vec4 {
    let at = uv * Vec2::new(*w as f32, *h as f32) - 0.5;
    let (base, t) = (at.floor(), at - at.floor());
    #[allow(clippy::cast_sign_loss, clippy::cast_possible_wrap)]
    let texel = |dx: i64, dy: i64| {
        let held = |n: i64, side: usize| {
            let side = side as i64;
            if tiled {
                n.rem_euclid(side) as usize
            } else {
                n.clamp(0, side - 1) as usize
            }
        };
        let (x, y) = (held(base.x as i64 + dx, *w), held(base.y as i64 + dy, *h));
        let c = &px[(y * w + x) * 4..][..4];
        glam::Vec4::new(
            f32::from(c[2]),
            f32::from(c[1]),
            f32::from(c[0]),
            f32::from(c[3]),
        ) / 255.0
    };
    let top = texel(0, 0).lerp(texel(1, 0), t.x);
    top.lerp(texel(0, 1).lerp(texel(1, 1), t.x), t.y)
}

/// Every triangle of the sky in the order it is drawn, and their paints.
fn gather(s: &Sight<'_>) -> (Vec<Tri>, Vec<Paint>) {
    let (mut tris, mut paints) = (Vec::new(), Vec::new());
    let groups = s.region.sky_info.as_ref().map(|i| &i.day_groups);
    let Some(group) = groups.and_then(|g| g.get(s.light.group)) else {
        return (tris, paints);
    };
    for p in pyreal_world_render::sky::get_sky(group, s.light.time.rem_euclid(1.0)) {
        let weather = p.properties & 4 != 0;
        if p.gfx_id.0 == 0
            || p.properties & 1 != 0
            || (weather && !s.rain)
            || p.transparent >= 100.0
        {
            continue;
        }
        let mut frame = Frame::default();
        pyreal_world_render::sky::calc_frame(&mut frame, p.heading, p.rotation);
        let (turn, _) = glam_of(&frame);
        let at = match (weather, p.properties & 8 != 0) {
            (false, _) => Vec3::ZERO,
            (true, false) => Vec3::new(s.eye.x, s.eye.y, RETAIL_RAIN_FLOOR),
            (true, true) => s.eye,
        };
        let or = |v: f32, none: f32| if v > 0.0 { v * 0.01 } else { none };
        let (own, takes) = (or(p.luminosity, 0.0), or(p.max_bright, 1.0));
        let shown = 1.0 - or(p.transparent, 0.0);
        #[allow(clippy::cast_possible_truncation)]
        let drift = |v: f32| (f64::from(v) * s.clock).rem_euclid(1.0) as f32;
        let scroll = Vec2::new(drift(p.tex_velocity.0), drift(p.tex_velocity.1));
        let before = tris.len();
        for (part, part_turn, part_at) in parts_of(s.store, p.gfx_id) {
            let Some(obj) = decode::<GfxObj>(s.store, DbType::GfxObj, part) else {
                continue;
            };
            let mesh = gfxobj_mesh(&obj);
            for sub in &mesh.submeshes {
                let surface = sub
                    .surface
                    .and_then(|id| decode::<Surface>(s.store, DbType::Surface, id));
                let Some((surface, levels)) =
                    surface.and_then(|f| picture(s.store, &f).map(|l| (f, l)))
                else {
                    continue;
                };
                let ty = surface.surface_type;
                let clear = if ty & TRANSLUCENT != 0 {
                    surface.translucency
                } else {
                    0.0
                };
                let emits = if surface.luminosity > 0.0 {
                    surface.luminosity
                } else {
                    own
                };
                let first = sub.first_index as usize;
                let run = &mesh.indices[first..first + sub.index_count as usize];
                for t in run.as_chunks::<3>().0 {
                    let v = t.map(|i| &mesh.vertices[i as usize]);
                    let place =
                        |q: [f32; 3]| turn * (part_turn * Vec3::from(q) + part_at) + at - s.eye;
                    let [a, b, c] = v.map(|v| place(v.position));
                    let edges = [b - a, c - a];
                    tris.push(Tri {
                        paint: paints.len(),
                        a,
                        edges,
                        normal: edges[0].cross(edges[1]),
                        uv: v.map(|v| Vec2::from(v.uv)),
                        lit: v.map(|v| {
                            let n = turn * (part_turn * Vec3::from(v.normal));
                            let sun = s.light.sun * n.dot(s.light.sun_dir).max(0.0) * takes;
                            (Vec3::splat(emits) + s.light.ambient + sun)
                                .clamp(Vec3::ZERO, Vec3::ONE)
                        }),
                    });
                }
                paints.push(Paint {
                    levels,
                    scroll,
                    tiled: p.tex_velocity != (0.0, 0.0)
                        || run.iter().any(|&i| {
                            let uv = Vec2::from(mesh.vertices[i as usize].uv);
                            uv.min_element() < -1e-3 || uv.max_element() > 1.0 + 1e-3
                        }),
                    lay: lay_of(ty, shown < 1.0),
                    share: shown * (1.0 - clear),
                    one_sided: sub.sides == Sides::One,
                });
            }
        }
        println!(
            "retail sky: 0x{:08X}, {} triangles, luminosity {own:.2}, shown {shown:.2}",
            p.gfx_id.0,
            tris.len() - before
        );
    }
    (tris, paints)
}

/// The colour toward `dir` over `back`, `beside` the line a pixel to the right.
fn toward(dir: Vec3, beside: Vec3, tris: &[Tri], paints: &[Paint], back: Vec3) -> Vec3 {
    let mut colour = back;
    for t in tris {
        let along = dir.dot(t.normal);
        let p = &paints[t.paint];
        if along.abs() < 1e-9 || (p.one_sided && along > 0.0) {
            continue;
        }
        // The line's crossing of the triangle's plane, as shares of its edges.
        let at = |d: Vec3| -> Option<(f32, f32)> {
            let k = t.a.dot(t.normal) / d.dot(t.normal);
            let q = d * k - t.a;
            let n = t.normal / t.normal.length_squared();
            (k > 0.0).then(|| (q.cross(t.edges[1]).dot(n), t.edges[0].cross(q).dot(n)))
        };
        let Some((u, v)) = at(dir).filter(|&(u, v)| u >= 0.0 && v >= 0.0 && u + v < 1.0) else {
            continue;
        };
        let lay = |(u, v): (f32, f32)| t.uv[0] * (1.0 - u - v) + t.uv[1] * u + t.uv[2] * v;
        let uv = lay((u, v));
        #[allow(clippy::cast_precision_loss)]
        let whole = Vec2::new(p.levels[0].0 as f32, p.levels[0].1 as f32);
        let step = at(beside).map_or(0.0, |b| ((lay(b) - uv) * whole).length());
        #[allow(clippy::cast_precision_loss)]
        let level = (logf(step.max(1.0)) / std::f32::consts::LN_2).min((p.levels.len() - 1) as f32);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let k = level as usize;
        let near = sample(&p.levels[k], uv + p.scroll, p.tiled);
        let texel = match p.levels.get(k + 1) {
            Some(far) => near.lerp(sample(far, uv + p.scroll, p.tiled), level.fract()),
            None => near,
        };
        let light = t.lit[0] * (1.0 - u - v) + t.lit[1] * u + t.lit[2] * v;
        let share = p.share * texel.w;
        let c = texel.truncate() * light;
        colour = match p.lay {
            Lay::Opaque => c,
            Lay::Over => colour.lerp(c, share),
            Lay::Add => (colour + c * share).min(Vec3::ONE),
            Lay::AddWhole => (colour + c).min(Vec3::ONE),
        };
    }
    colour
}

/// The sky behind the whole view, as a picture of `sight.size`.
#[allow(clippy::cast_precision_loss)]
pub fn paint(sight: &Sight<'_>) -> TexturePixels {
    let (tris, paints) = gather(sight);
    let (w, h) = (sight.size.0 as usize, sight.size.1 as usize);
    let forward = sight.camera.forward();
    let right = forward.cross(Vec3::Z).normalize();
    let up = right.cross(forward);
    let tall = tanf(sight.camera.fov_y * 0.5);
    let wide = tall * w as f32 / h as f32;
    let line = |x: f32, y: f32| {
        let (nx, ny) = (x / w as f32 * 2.0 - 1.0, 1.0 - y / h as f32 * 2.0);
        forward + right * (nx * wide) + up * (ny * tall)
    };
    let mut out = vec![0u8; w * h * 4];
    let hands = std::thread::available_parallelism().map_or(4, |n| n.get().div_ceil(2));
    let rows = h.div_ceil(hands);
    std::thread::scope(|s| {
        for (k, band) in out.chunks_mut(rows * w * 4).enumerate() {
            let (tris, paints, line) = (&tris, &paints, &line);
            s.spawn(move || {
                for (i, px) in band.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                    let (x, y) = ((i % w) as f32 + 0.5, (k * rows + i / w) as f32 + 0.5);
                    let c = toward(line(x, y), line(x + 1.0, y), tris, paints, Vec3::ZERO);
                    let byte = |v: f32| {
                        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                        let b = (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                        b
                    };
                    *px = [byte(c.z), byte(c.y), byte(c.x), 255];
                }
            });
        }
    });
    TexturePixels {
        width: sight.size.0,
        height: sight.size.1,
        layout: PixelLayout::Bgra8,
        levels: vec![out],
    }
}

#[cfg(test)]
mod tests {
    use super::{lay_of, Lay};

    #[test]
    fn surfaces_blend_as_retail_sets_them() {
        // The dome, the sun, the rainy day's cloud deck and its rain.
        assert_eq!(lay_of(0x2, false), Lay::Opaque);
        assert_eq!(lay_of(0x2, true), Lay::Over);
        assert_eq!(lay_of(0x1_0102, false), Lay::Add);
        assert_eq!(lay_of(0x1_0114, false), Lay::Over);
        assert_eq!(lay_of(0x1_0112, false), Lay::Add);
        assert_eq!(lay_of(0x1_0002, false), Lay::AddWhole);
    }
}
