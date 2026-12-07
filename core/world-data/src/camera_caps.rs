//! Shapes only the camera meets, where an object's drawn top spreads far past its collision with
//! nothing solid in it: a giant mushroom's cap over its stem. The camera's sweep stops at them
//! ([`pyreal_physics::SetupGeometry::camera_cyl_spheres`]); bodies walk under and through as before.
//!
//! A cap is found by shape, not by id: solid drawn triangles over a character's head, centred on
//! the stem, that reach [`CAP_REACH`](crate::camera_caps::CAP_REACH) past the object's own
//! cylinders and spheres, roof the disc they span and are wider than they are tall. Open branches,
//! cut-out leaves, a tree's solid crown, flags and signs are not one. It is cut into short upright cylinders, each as wide as the cap in its band.

use std::collections::BTreeMap;
use std::sync::Arc;

use pyreal_assets::{Decode, GfxObj, Setup, Surface};
use pyreal_dat::{DbType, RetailDatStore};
use pyreal_physics::geom::CylSphere;
use pyreal_physics::SetupGeometry;
use pyreal_primitives::{DataId, Vec3};

/// The lowest a cap's underside may be (metres over the object's origin): over a character's head,
/// so the camera following one is never already in it.
pub const CAP_FLOOR: f32 = 2.0;
/// How far past the object's own collision a cap reaches, at least.
pub const CAP_REACH: f32 = 1.5;
/// How much of the disc a cap spans its flat-lying triangles cover, seen from above, at least.
pub const CAP_COVER: f32 = 0.6;
/// How far a cap's middle may be from the middle of the stem it stands on, past the stem's radius.
pub const CAP_OFF_CENTRE: f32 = 0.5;
/// How upright a triangle's normal may be (its up part, of one) for it to count as cover: a face
/// steeper than about 70 degrees is a side, a flag or a blade, not a roof.
pub const FLAT_ENOUGH: f32 = 0.35;
/// How tall a cap may be against how far it reaches: a cap is wider than it is tall, where a
/// tree's crown is about as tall as it is wide.
pub const CAP_TALL: f32 = 1.2;
/// The tallest band one cylinder of a cap stands for.
pub const BAND: f32 = 0.6;
/// The most cylinders one cap is cut into.
pub const MAX_BANDS: usize = 6;

/// A triangle in the object's own space.
pub type Triangle = [Vec3; 3];

/// An object's connected solid pieces, each its triangles.
pub type Pieces = Vec<Vec<Triangle>>;

/// The camera's cylinders for an object drawn as `pieces` (each a connected solid piece's
/// triangles, in the object's space) over collision `g`; empty when it has no cap. An object
/// whose parts carry a physics mesh collides as drawn and has none.
#[must_use]
pub fn caps(pieces: &[Vec<Triangle>], g: &SetupGeometry) -> Vec<CylSphere> {
    let Some(column) = column(g) else {
        return Vec::new();
    };
    let past = |v: &Vec3| {
        column
            .iter()
            .map(|&(x, y, r)| hypot(v.x - x, v.y - y) - r)
            .fold(f32::INFINITY, f32::min)
    };
    let mut out = Vec::new();
    for piece in pieces {
        let over: Vec<&Vec3> = piece
            .iter()
            .flatten()
            .filter(|v| v.z >= CAP_FLOOR && past(v) >= CAP_REACH)
            .collect();
        if over.is_empty() {
            continue;
        }
        let (lo_x, hi_x) = span(over.iter().map(|v| v.x));
        let (lo_y, hi_y) = span(over.iter().map(|v| v.y));
        let (cx, cy) = ((lo_x + hi_x) / 2.0, (lo_y + hi_y) / 2.0);
        // A cap stands on its stem; a flag, a sign or a leaf hangs to one side.
        if !column
            .iter()
            .any(|&(x, y, r)| hypot(cx - x, cy - y) <= r + CAP_OFF_CENTRE)
        {
            continue;
        }
        let bottom = over.iter().map(|v| v.z).fold(f32::INFINITY, f32::min);
        let cap: Vec<&Triangle> = piece
            .iter()
            .filter(|t| t.iter().any(|v| v.z >= bottom))
            .collect();
        let top = cap
            .iter()
            .flat_map(|t| t.iter().map(|v| v.z))
            .fold(bottom, f32::max);
        let reach = over
            .iter()
            .map(|v| hypot(v.x - cx, v.y - cy))
            .fold(0.0, f32::max);
        if top - bottom < 0.05
            || top - bottom > CAP_TALL * reach
            || cover(&cap, (cx, cy), reach) < CAP_COVER
        {
            continue;
        }
        out.extend(bands(&cap, (cx, cy), bottom, top));
    }
    out
}

/// What `g` collides with seen from above, as discs `(x, y, radius)`; `None` for an object that
/// collides as drawn (a physics mesh) or with nothing (no stem under a cap).
fn column(g: &SetupGeometry) -> Option<Vec<(f32, f32, f32)>> {
    if g.caches_physics_bsp() {
        return None;
    }
    let discs: Vec<(f32, f32, f32)> = g
        .cyl_spheres
        .iter()
        .chain(&g.added_cyl_spheres)
        .map(|c| (c.low_pt.x, c.low_pt.y, c.radius))
        .chain(g.spheres.iter().map(|s| (s.center.x, s.center.y, s.radius)))
        .collect();
    (!discs.is_empty()).then_some(discs)
}

/// The cap between `bottom` and `top` as a stack of upright cylinders round `(cx, cy)`, each as
/// wide as the furthest any triangle edge reaches in its band.
fn bands(cap: &[&Triangle], (cx, cy): (f32, f32), bottom: f32, top: f32) -> Vec<CylSphere> {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // a few bands
    let n = (((top - bottom) / BAND).ceil() as usize).clamp(1, MAX_BANDS);
    #[allow(clippy::cast_precision_loss)]
    let step = (top - bottom) / n as f32;
    (0..n)
        .filter_map(|k| {
            #[allow(clippy::cast_precision_loss)]
            let z0 = bottom + step * k as f32;
            let z1 = z0 + step;
            let mut radius: f32 = 0.0;
            for t in cap {
                for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                    for p in clip(a, b, z0, z1) {
                        radius = radius.max(hypot(p.x - cx, p.y - cy));
                    }
                }
            }
            (radius > 0.0).then_some(CylSphere {
                low_pt: Vec3::new(cx, cy, z0),
                radius,
                height: z1 - z0,
            })
        })
        .collect()
}

/// The ends of edge `a`-`b` cut to heights `z0..=z1`; none when it misses the band. The furthest an
/// edge reaches from an upright line is at one of its ends, so these are all a band needs.
fn clip(a: Vec3, b: Vec3, z0: f32, z1: f32) -> Vec<Vec3> {
    let (a, b) = if a.z <= b.z { (a, b) } else { (b, a) };
    if b.z < z0 || a.z > z1 {
        return Vec::new();
    }
    let at = |z: f32| {
        if (b.z - a.z).abs() < 1e-6 {
            return a;
        }
        let f = (z - a.z) / (b.z - a.z);
        Vec3::new(a.x + (b.x - a.x) * f, a.y + (b.y - a.y) * f, z)
    };
    vec![at(a.z.max(z0)), at(b.z.min(z1))]
}

/// How much of the disc of `reach` round `(cx, cy)` the triangles lying flat enough
/// ([`FLAT_ENOUGH`]) cover seen from above, on a grid of quarter metres.
fn cover(cap: &[&Triangle], (cx, cy): (f32, f32), reach: f32) -> f32 {
    const CELL: f32 = 0.25;
    let cap: Vec<&Triangle> = cap.iter().copied().filter(|t| flat(t)).collect();
    let n = pyreal_primitives::num::to_i32((reach / CELL).ceil());
    let (mut inside, mut covered) = (0u32, 0u32);
    for i in -n..=n {
        for j in -n..=n {
            #[allow(clippy::cast_precision_loss)]
            let (x, y) = (cx + i as f32 * CELL, cy + j as f32 * CELL);
            if hypot(x - cx, y - cy) > reach {
                continue;
            }
            inside += 1;
            if cap.iter().any(|t| over_triangle(t, x, y)) {
                covered += 1;
            }
        }
    }
    #[allow(clippy::cast_precision_loss)]
    let f = if inside == 0 {
        0.0
    } else {
        covered as f32 / inside as f32
    };
    f
}

/// Whether triangle `t` lies flat enough to roof what is under it.
fn flat(t: &Triangle) -> bool {
    let d = |p: Vec3| Vec3::new(p.x - t[0].x, p.y - t[0].y, p.z - t[0].z);
    let (a, b) = (d(t[1]), d(t[2]));
    let n = Vec3::new(
        a.y * b.z - a.z * b.y,
        a.z * b.x - a.x * b.z,
        a.x * b.y - a.y * b.x,
    );
    let len = (n.x * n.x + n.y * n.y + n.z * n.z).sqrt();
    len > 1e-8 && n.z.abs() >= FLAT_ENOUGH * len
}

/// Whether `(x, y)` is under or over triangle `t`; never for one standing on edge.
fn over_triangle(t: &Triangle, x: f32, y: f32) -> bool {
    let side = |a: Vec3, b: Vec3| (b.x - a.x) * (y - a.y) - (b.y - a.y) * (x - a.x);
    let area = (t[1].x - t[0].x) * (t[2].y - t[0].y) - (t[1].y - t[0].y) * (t[2].x - t[0].x);
    if area.abs() < 1e-4 {
        return false;
    }
    let (d0, d1, d2) = (side(t[0], t[1]), side(t[1], t[2]), side(t[2], t[0]));
    let neg = d0 < 0.0 || d1 < 0.0 || d2 < 0.0;
    let pos = d0 > 0.0 || d1 > 0.0 || d2 > 0.0;
    !(neg && pos)
}

fn span(it: impl Iterator<Item = f32>) -> (f32, f32) {
    it.fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), v| {
        (lo.min(v), hi.max(v))
    })
}

fn hypot(x: f32, y: f32) -> f32 {
    pyreal_primitives::num::math::hypotf(x, y)
}

/// Setup `id`'s solid drawn pieces in its own space, from the data files: each part's polygons
/// at its placement and default scale, those of a cut-out or see-through surface left out, one
/// piece a part.
#[must_use]
pub fn retail_pieces(store: &RetailDatStore, id: DataId) -> Pieces {
    let Some(setup) = read::<Setup>(store, DbType::Setup, id) else {
        return Vec::new();
    };
    // The placement collision poses the parts at: `0x65`, else `0`.
    let Some(placement) = setup
        .placement_frames
        .get(&crate::setup::PLACEMENT_FRAME_DEFAULT)
        .or_else(|| setup.placement_frames.get(&0))
    else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (i, part) in setup.parts.iter().enumerate() {
        let (Some(o), Some(frame)) = (
            read::<GfxObj>(store, DbType::GfxObj, *part),
            placement.frames.get(i),
        ) else {
            continue;
        };
        let scale = setup
            .default_scale
            .as_ref()
            .and_then(|s| s.get(i).copied())
            .unwrap_or(Vec3::new(1.0, 1.0, 1.0));
        let solid: Vec<bool> = o
            .surfaces
            .iter()
            .map(|s| read::<Surface>(store, DbType::Surface, *s).is_some_and(|s| is_solid(&s)))
            .collect();
        let at = |v: u16| {
            o.vertex_array.vertices.get(usize::from(v)).map(|v| {
                let p = Vec3::new(
                    v.position.x * scale.x,
                    v.position.y * scale.y,
                    v.position.z * scale.z,
                );
                pyreal_physics::math::localtoglobal(frame, p)
            })
        };
        let mut piece = Vec::new();
        for p in &o.polygons {
            if !solid
                .get(usize::from(p.pos_surface))
                .copied()
                .unwrap_or(false)
            {
                continue;
            }
            let pts: Vec<Vec3> = p.vertex_ids.iter().filter_map(|&v| at(v)).collect();
            for k in 1..pts.len().saturating_sub(1) {
                piece.push([pts[0], pts[k], pts[k + 1]]);
            }
        }
        if !piece.is_empty() {
            out.push(piece);
        }
    }
    out
}

/// A surface drawn whole: not cut out, not see-through.
fn is_solid(s: &Surface) -> bool {
    // Base1ClipMap (0x4), Translucent (0x10), Additive (0x10000), Alpha (0x100).
    s.surface_type & (0x4 | 0x10 | 0x100 | 0x1_0000) == 0 && s.translucency <= 0.0
}

fn read<T: Decode>(store: &RetailDatStore, kind: DbType, id: DataId) -> Option<T> {
    let bytes = store.read_typed(kind, id).ok()?;
    T::decode_payload_in(store.era_of(id), id, &bytes).ok()
}

/// Whether `pieces` may hold a cap whatever the object's collision: [`caps`] over a bare
/// upright line through the origin. A pack keeps only such models' pieces.
#[must_use]
pub fn may_have_cap(pieces: &[Vec<Triangle>]) -> bool {
    let line = SetupGeometry {
        spheres: vec![pyreal_physics::geom::Sphere::new(Vec3::ZERO, 0.0)],
        ..SetupGeometry::default()
    };
    !caps(pieces, &line).is_empty()
}

/// The solid pieces of the objects an art pack draws, by object id, while a pack is in use: empty
/// for one that has no cap.
static DRAWN_PIECES: std::sync::RwLock<Option<Arc<BTreeMap<u32, Pieces>>>> =
    std::sync::RwLock::new(None);

/// Sets (or with `None` clears) the solid pieces a pack draws objects with, whose caps the camera
/// meets in place of those of the data files' parts: every object the pack draws, with no pieces
/// where [`may_have_cap`] says it has none. Read when an object's collision is first loaded, so it
/// is set before the world is built.
pub fn set_drawn_pieces(pieces: Option<Arc<BTreeMap<u32, Pieces>>>) {
    if let Ok(mut p) = DRAWN_PIECES.write() {
        *p = pieces;
    }
}

/// Object `id`'s pieces as a pack in use draws it, if one does.
fn drawn_pieces(id: u32) -> Option<Pieces> {
    DRAWN_PIECES.read().ok()?.as_ref()?.get(&id).cloned()
}

/// The camera's caps for object `id` with collision `g`: of the pack's model where a pack draws
/// it, else of its parts in the data files.
#[must_use]
pub fn camera_caps(store: &RetailDatStore, id: DataId, g: &SetupGeometry) -> Vec<CylSphere> {
    match drawn_pieces(id.0) {
        Some(pieces) => caps(&pieces, g),
        _ if id.0 >> 24 == 0x02 && column(g).is_some() => caps(&retail_pieces(store, id), g),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stem 0.5 m round standing at the origin.
    fn stem() -> SetupGeometry {
        SetupGeometry {
            cyl_spheres: vec![CylSphere {
                low_pt: Vec3::ZERO,
                radius: 0.5,
                height: 8.0,
            }],
            ..SetupGeometry::default()
        }
    }

    /// A six-sided roof round `(cx, cy)`: a rim `r` out at `z0`, rising to a point at `z1`.
    fn roof((cx, cy): (f32, f32), r: f32, z0: f32, z1: f32) -> Vec<Triangle> {
        let rim = |k: u8| {
            let a = f32::from(k) * std::f32::consts::FRAC_PI_3;
            Vec3::new(
                cx + r * pyreal_primitives::num::math::cosf(a),
                cy + r * pyreal_primitives::num::math::sinf(a),
                z0,
            )
        };
        (0..6)
            .map(|k| [rim(k), rim((k + 1) % 6), Vec3::new(cx, cy, z1)])
            .collect()
    }

    #[test]
    fn a_roof_over_the_stem_is_a_cap_cut_into_bands() {
        let caps = caps(&[roof((0.0, 0.0), 3.0, 4.0, 6.0)], &stem());
        assert_eq!(caps.len(), 4, "2 m in bands of at most {BAND} m: {caps:?}");
        assert!((caps[0].low_pt.z - 4.0).abs() < 1e-4);
        assert!((caps[3].low_pt.z + caps[3].height - 6.0).abs() < 1e-4);
        // Each band as wide as the roof at its foot, narrowing to the point.
        assert!((caps[0].radius - 3.0).abs() < 1e-3, "{caps:?}");
        assert!(caps.windows(2).all(|w| w[1].radius < w[0].radius));
    }

    #[test]
    fn a_roof_to_one_side_a_low_or_tall_one_or_a_standing_sheet_is_not() {
        // A sign hung off the stem.
        assert!(caps(&[roof((2.5, 0.0), 1.8, 4.0, 4.5)], &stem()).is_empty());
        // Under a character's head.
        assert!(caps(&[roof((0.0, 0.0), 3.0, 0.5, 1.5)], &stem()).is_empty());
        // A flag: an upright sheet reaching out from the stem.
        let flag = vec![
            [
                Vec3::new(0.5, 0.0, 3.0),
                Vec3::new(3.0, 0.0, 3.0),
                Vec3::new(0.5, 0.0, 4.0),
            ],
            [
                Vec3::new(3.0, 0.0, 3.0),
                Vec3::new(3.0, 0.0, 4.0),
                Vec3::new(0.5, 0.0, 4.0),
            ],
        ];
        assert!(caps(&[flag], &stem()).is_empty());
        // A tree's solid crown: as tall as it is wide.
        assert!(caps(&[roof((0.0, 0.0), 3.0, 4.0, 10.0)], &stem()).is_empty());
        // A roof on nothing.
        assert!(caps(
            &[roof((0.0, 0.0), 3.0, 4.0, 6.0)],
            &SetupGeometry::default()
        )
        .is_empty());
    }
}
