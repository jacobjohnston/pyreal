//! Leaf cards drawn as one triangle each in place of two: most of a leaf picture is cut away, so
//! the smallest triangle round what it keeps does for the square. The triangle's corners lie off
//! the picture, and the shaders cut what they reach there (`LEAF_CARD` in `materials.wgsl`).

use std::collections::HashMap;

use crate::asset::mesh::{MeshData, Vertex, LEAF_CARD};
use crate::pack::PackLod;
use glam::{Vec2, Vec3};
use pyreal_art_pack::{Image, PackImages};

/// The widest level of a picture its triangle is read from, texels.
const READ_WIDTH: u32 = 256;
/// Texels round what a picture keeps that its triangle holds too, for its smaller levels' blur.
const SPARE: f32 = 2.0;
/// The most sides of a picture's outline every three of are tried.
const MOST_SIDES: usize = 48;

/// Each picture's triangle by its index and cutoff; none where the square is as good.
pub type Triangles = HashMap<(u32, u32), Option<[Vec2; 3]>>;

fn turn(o: Vec2, a: Vec2, b: Vec2) -> f32 {
    (a - o).perp_dot(b - o)
}

/// The outline of `points`, counter-clockwise.
fn outline(mut points: Vec<Vec2>) -> Vec<Vec2> {
    points.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    let mut out: Vec<Vec2> = Vec::new();
    for back in [false, true] {
        let from = out.len();
        let mut add = |p: Vec2| {
            while out.len() >= from + 2 && turn(out[out.len() - 2], out[out.len() - 1], p) <= 0.0 {
                out.pop();
            }
            out.push(p);
        };
        if back {
            points.iter().rev().for_each(|&p| add(p));
        } else {
            points.iter().for_each(|&p| add(p));
        }
        out.pop();
    }
    out
}

/// Where the line through `a` and `b` meets the one through `c` and `d`.
fn meet(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> Option<Vec2> {
    let (r, s) = (b - a, d - c);
    let across = r.perp_dot(s);
    (across.abs() > 1e-7).then(|| a + r * ((c - a).perp_dot(s) / across))
}

/// `hull` with its shortest corners cut out, each by drawing the sides beside it on till they meet,
/// until [`MOST_SIDES`] are left; it only grows.
fn simplified(mut hull: Vec<Vec2>) -> Option<Vec<Vec2>> {
    while hull.len() > MOST_SIDES {
        let n = hull.len();
        let (i, p, _) = (0..n)
            .filter_map(|i| {
                let (b, c) = (hull[i], hull[(i + 1) % n]);
                let p = meet(hull[(i + n - 1) % n], b, hull[(i + 2) % n], c)?;
                let more = turn(b, p, c);
                (more > 0.0).then_some((i, p, more))
            })
            .min_by(|a, b| a.2.total_cmp(&b.2))?;
        hull[i] = p;
        hull.remove((i + 1) % n);
    }
    Some(hull)
}

/// The smallest triangle round `hull` whose sides each lie along one of its own.
fn smallest(hull: &[Vec2]) -> Option<[Vec2; 3]> {
    let n = hull.len();
    let side = |i: usize| (hull[i], hull[(i + 1) % n]);
    let mut best: Option<([Vec2; 3], f32)> = None;
    for i in 0..n {
        for j in i + 1..n {
            let ((a, b), (c, d)) = (side(i), side(j));
            let Some(p) = meet(a, b, c, d) else {
                continue;
            };
            for k in j + 1..n {
                let (e, f) = side(k);
                let (Some(q), Some(r)) = (meet(c, d, e, f), meet(e, f, a, b)) else {
                    continue;
                };
                let area = turn(p, q, r);
                if area <= 0.0 || best.is_some_and(|b| b.1 <= area) {
                    continue;
                }
                let holds = |x: Vec2| {
                    turn(p, q, x) >= -1e-5 && turn(q, r, x) >= -1e-5 && turn(r, p, x) >= -1e-5
                };
                if hull.iter().all(|&x| holds(x)) {
                    best = Some(([p, q, r], area));
                }
            }
        }
    }
    best.map(|b| b.0)
}

/// The triangle round what a picture `width` texels across keeps, `keeps` saying which of its
/// texels (row by row) it does, in the picture's coordinates.
#[must_use]
pub fn triangle_round(width: usize, keeps: &[bool]) -> Option<[Vec2; 3]> {
    #[allow(clippy::cast_precision_loss)]
    let size = Vec2::new(width as f32, (keeps.len() / width.max(1)) as f32);
    let mut points = Vec::new();
    for (y, row) in keeps.chunks(width.max(1)).enumerate() {
        let (Some(a), Some(b)) = (row.iter().position(|&k| k), row.iter().rposition(|&k| k)) else {
            continue;
        };
        #[allow(clippy::cast_precision_loss)]
        let (a, b, y) = (a as f32 - SPARE, b as f32 + 1.0 + SPARE, y as f32);
        for y in [y - SPARE, y + 1.0 + SPARE] {
            for x in [a, b] {
                points.push((Vec2::new(x, y) / size).clamp(Vec2::ZERO, Vec2::ONE));
            }
        }
    }
    smallest(&simplified(outline(points))?)
}

/// The triangle round what `image` keeps at `cutoff`.
fn of_picture(image: &Image, cutoff: f32) -> Option<[Vec2; 3]> {
    let k = (0..image.levels.len()).find(|&k| (image.width >> k) <= READ_WIDTH)?;
    let (w, _, rgba) = crate::pack::decoded(image, k)?;
    let least = cutoff * 255.0 * 0.5;
    let keeps: Vec<bool> = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .map(|t| f32::from(t[3]) >= least)
        .collect();
    triangle_round(w as usize, &keeps)
}

/// `mesh`, `lod`'s own, with its leaf cards as single triangles, their pictures read from `images`.
pub fn trim(mesh: &mut MeshData, lod: &PackLod, images: &PackImages, known: &mut Triangles) {
    if lod.views.is_some() {
        return;
    }
    let mut indices = Vec::with_capacity(mesh.indices.len());
    for (sub, p) in mesh.submeshes.iter_mut().zip(&lod.primitives) {
        let from = sub.first_index as usize;
        let old = &mesh.indices[from..from + sub.index_count as usize];
        let first = indices.len();
        let m = &p.material;
        let shape = match (m.alpha_cutoff, m.base_color_image) {
            (Some(cutoff), Some(i)) if !m.coverage => *known
                .entry((i, cutoff.to_bits()))
                .or_insert_with(|| images.get(i as usize).and_then(|m| of_picture(&m, cutoff))),
            _ => None,
        };
        let mut rest = old;
        while let Some(shape) = shape {
            let Some((two, after)) = rest.split_at_checked(6) else {
                break;
            };
            if let Some(corners) = one_triangle(&mesh.vertices, two, shape) {
                let base = u32::try_from(mesh.vertices.len()).unwrap_or(0);
                mesh.vertices.extend(corners);
                indices.extend([base, base + 1, base + 2]);
                rest = after;
            } else {
                indices.extend_from_slice(&rest[..3]);
                rest = &rest[3..];
            }
        }
        indices.extend_from_slice(rest);
        sub.first_index = u32::try_from(first).unwrap_or(0);
        sub.index_count = u32::try_from(indices.len() - first).unwrap_or(0);
    }
    mesh.indices = indices;
    drop_unused(mesh);
}

/// Leaves out the vertices no triangle of `mesh` names.
fn drop_unused(mesh: &mut MeshData) {
    let mut to = vec![u32::MAX; mesh.vertices.len()];
    let mut kept = Vec::with_capacity(mesh.vertices.len());
    for i in &mut mesh.indices {
        let t = &mut to[*i as usize];
        if *t == u32::MAX {
            *t = u32::try_from(kept.len()).unwrap_or(0);
            kept.push(mesh.vertices[*i as usize]);
        }
        *i = *t;
    }
    mesh.vertices = kept;
}

/// The card the triangles `two` make as the one triangle `shape` of its picture's square; none
/// where they are no flat card that shows the whole picture once.
fn one_triangle(vertices: &[Vertex], two: &[u32], shape: [Vec2; 3]) -> Option<[Vertex; 3]> {
    let mut four = two.to_vec();
    four.sort_unstable();
    four.dedup();
    if four.len() != 4 {
        return None;
    }
    let at = |uv: Vec2| {
        four.iter()
            .map(|&i| &vertices[i as usize])
            .find(|v| Vec2::from(v.uv).distance(uv) < 0.01)
    };
    let square = [at(Vec2::ZERO)?, at(Vec2::X)?, at(Vec2::Y)?, at(Vec2::ONE)?];
    let [o, x, y, xy] = square.map(|v| Vec3::from(v.position));
    let (du, dv) = (x - o, y - o);
    if (o + du + dv).distance(xy) > 0.02 * du.length().max(dv.length()) {
        return None;
    }
    let made = shape.map(|uv| {
        let [a, b, c, d] = square.map(|v| Vec3::from(v.normal));
        let normal = a.lerp(b, uv.x).lerp(c.lerp(d, uv.x), uv.y);
        Vertex {
            position: (o + du * uv.x + dv * uv.y).into(),
            normal: normal.normalize_or(a).into(),
            uv: uv.into(),
            extra: [square[0].extra[0] | LEAF_CARD, square[0].extra[1]],
        }
    });
    // Facing as the card's own triangles do.
    let facing = |v: [&Vertex; 3]| {
        let [a, b, c] = v.map(|v| Vec3::from(v.position));
        (b - a).cross(c - a)
    };
    let own = facing([two[0], two[1], two[2]].map(|i| &vertices[i as usize]));
    let [a, b, c] = made;
    Some(if facing([&a, &b, &c]).dot(own) < 0.0 {
        [a, c, b]
    } else {
        made
    })
}
