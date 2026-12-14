//! Retail's acid drawn as ooze (`SurfaceKind::Ooze`, `gbuffer.wgsl`'s `ooze`): the rounded lip that
//! closes its sheet's open edge.
//!
//! Retail lays its acid as a level sheet half a metre over the floor, with nothing under its
//! edge: where a flooded room meets a dry passage the sheet ends in mid-air. [`lip`] rounds every
//! open edge of the sheet down to the floor (the model's own zero), starting a little under the
//! sheet so the two never share a height. Where a neighbouring sheet or a wall meets the edge,
//! the lip runs under or into it unseen. The lip is drawn only while the ooze is
//! ([`crate::asset::material::VIEWS_LIP`]); without it the sheet looks as retail draws it. Its
//! material holds the lip's top (its record's `emissive.y`), so the ooze is laid down its side as
//! far as it drops.

use std::collections::HashMap;

use glam::{Vec2, Vec3};
use pyreal_primitives::num::math;

use crate::asset::mesh::{MeshData, Vertex};

/// How far under the sheet the lip starts, and how far in from its edge, metres.
const UNDER: f32 = 0.005;
const INSET: f32 = 0.03;
/// How far past the edge the lip reaches at the floor, a share of the sheet's height, at most
/// [`REACH_MOST`] metres; how far under the model's zero it ends.
const REACH: f32 = 1.0;
const REACH_MOST: f32 = 0.5;
const SINK: f32 = 0.03;
/// Rows down the lip, and steps round a corner.
const ROWS: usize = 7;
const CORNER_STEPS: usize = 4;
/// The least height a sheet stands at for a lip, metres.
const LOWEST: f32 = 0.02;

/// A place, millimetres.
type Key = (i32, i32, i32);

/// Position key: millimetres.
fn key(p: [f32; 3]) -> Key {
    let k = |v: f32| pyreal_primitives::num::to_i32((v * 1000.0).round());
    (k(p[0]), k(p[1]), k(p[2]))
}

/// The height of the lip's top over the model's zero for a sheet at `height`, metres.
#[must_use]
pub fn top(height: f32) -> f32 {
    height - UNDER
}

/// The lip of sub-mesh `sub` of `mesh` (a level sheet facing up): its vertices and its triangles,
/// indexed from the first of them. `None` when the sub-mesh is not one level sheet over the
/// model's zero.
#[must_use]
pub fn lip(mesh: &MeshData, sub: usize) -> Option<(Vec<Vertex>, Vec<u32>)> {
    let s = mesh.submeshes.get(sub)?;
    let first = s.first_index as usize;
    let tris: Vec<[usize; 3]> = mesh
        .indices
        .get(first..first + s.index_count as usize)?
        .as_chunks::<3>()
        .0
        .iter()
        .map(|t| [t[0] as usize, t[1] as usize, t[2] as usize])
        .collect();
    let corners: Vec<&Vertex> = tris
        .iter()
        .flatten()
        .filter_map(|&i| mesh.vertices.get(i))
        .collect();
    let height = corners.first()?.position[2];
    let level = corners
        .iter()
        .all(|v| (v.position[2] - height).abs() < 0.01 && v.normal[2] > 0.99);
    if !level || height < LOWEST {
        return None;
    }
    // The open edges, each with the sheet on its left seen from above.
    let mut count: HashMap<(Key, Key), usize> = HashMap::new();
    for t in &tris {
        for k in 0..3 {
            let a = key(mesh.vertices[t[k]].position);
            let b = key(mesh.vertices[t[(k + 1) % 3]].position);
            *count.entry((a, b)).or_default() += 1;
        }
    }
    let mut next: HashMap<Key, Key> = HashMap::new();
    let mut at: HashMap<Key, Vertex> = HashMap::new();
    for t in &tris {
        for k in 0..3 {
            let (va, vb) = (&mesh.vertices[t[k]], &mesh.vertices[t[(k + 1) % 3]]);
            let (a, b) = (key(va.position), key(vb.position));
            if !count.contains_key(&(b, a)) {
                next.insert(a, b);
                at.insert(a, *va);
            }
        }
    }
    let reach = (height * REACH).min(REACH_MOST);
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut starts: Vec<_> = next.keys().copied().collect();
    starts.sort_unstable();
    for start in starts {
        if seen.contains(&start) {
            continue;
        }
        // One loop of the outline, in order.
        let mut ring = Vec::new();
        let mut k = start;
        while seen.insert(k) {
            ring.push(at[&k]);
            k = *next.get(&k)?;
        }
        if ring.len() < 3 {
            continue;
        }
        let p = |v: &Vertex| Vec2::new(v.position[0], v.position[1]);
        let n = ring.len();
        let out_of = |i: usize| {
            let d = p(&ring[(i + 1) % n]) - p(&ring[i]);
            Vec2::new(d.y, -d.x).normalize_or_zero()
        };
        // Each place round the outline with the way out from it: an edge's ends take its own, and
        // an outer corner sweeps from one edge's to the next's.
        let mut path: Vec<(Vertex, Vec2, Vec2)> = Vec::new();
        for (i, v) in ring.iter().enumerate() {
            let before = out_of((i + n - 1) % n);
            let after = out_of(i);
            // The lip starts under the sheet along the mitre, `INSET` in from each edge.
            let mitre = (before + after) / (1.0 + before.dot(after)).max(0.2);
            let turn = before.perp_dot(after);
            if turn > 1e-3 {
                let (a0, a1) = (before.to_angle(), after.to_angle());
                let mut sweep = a1 - a0;
                if sweep < 0.0 {
                    sweep += std::f32::consts::TAU;
                }
                for s in 0..=CORNER_STEPS {
                    #[allow(clippy::cast_precision_loss)]
                    let a = a0 + sweep * s as f32 / CORNER_STEPS as f32;
                    path.push((*v, Vec2::from_angle(a), mitre));
                }
            } else {
                // A straight run or an inner corner: one way out, between the two.
                path.push((*v, (before + after).normalize_or_zero(), mitre));
            }
        }
        let base = u32::try_from(vertices.len()).ok()?;
        for (v, out, mitre) in &path {
            for row in 0..=ROWS {
                #[allow(clippy::cast_precision_loss)]
                let t = std::f64::consts::FRAC_PI_2 * row as f64 / ROWS as f64;
                #[allow(clippy::cast_possible_truncation)]
                let (sin, cos) = (math::sin(t) as f32, math::cos(t) as f32);
                let up = (top(height) + SINK) * cos - SINK;
                let place = p(v) - *mitre * INSET * (1.0 - sin) + *out * reach * sin;
                let normal = (out.extend(0.0) * sin + Vec3::Z * cos).normalize();
                vertices.push(Vertex {
                    position: [place.x, place.y, up],
                    normal: normal.to_array(),
                    uv: v.uv,
                    extra: v.extra,
                });
            }
        }
        let rows = u32::try_from(ROWS + 1).ok()?;
        let m = u32::try_from(path.len()).ok()?;
        for j in 0..m {
            let j2 = (j + 1) % m;
            for r in 0..rows - 1 {
                let a = base + j * rows + r;
                let b = base + j2 * rows + r;
                // Faces out and up: the path runs with the sheet on its left.
                indices.extend_from_slice(&[a, a + 1, b, b, a + 1, b + 1]);
            }
        }
    }
    (!indices.is_empty()).then_some((vertices, indices))
}

/// `mesh` with a lip appended as a sub-mesh of its own after each of `subs` that has one: the
/// new sub-meshes' indices.
pub fn add_lips(mesh: &mut MeshData, subs: &[usize]) -> Vec<usize> {
    let mut made = Vec::new();
    for &sub in subs {
        let Some((vertices, indices)) = lip(mesh, sub) else {
            continue;
        };
        let (Ok(base), Ok(first), Ok(count)) = (
            u32::try_from(mesh.vertices.len()),
            u32::try_from(mesh.indices.len()),
            u32::try_from(indices.len()),
        ) else {
            continue;
        };
        mesh.vertices.extend(vertices);
        mesh.indices.extend(indices.iter().map(|i| i + base));
        let mut s = mesh.submeshes[sub].clone();
        s.first_index = first;
        s.index_count = count;
        made.push(mesh.submeshes.len());
        mesh.submeshes.push(s);
    }
    if !made.is_empty() {
        mesh.fit_bounds();
    }
    made
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::asset::mesh::{Sides, SubMesh};

    /// Retail's acid sheet (0x01001A8E): ten metres square at half a metre, four triangles round
    /// its middle.
    fn sheet() -> MeshData {
        let v = |x: f32, y: f32| Vertex {
            position: [x, y, 0.5],
            normal: [0.0, 0.0, 1.0],
            uv: [0.0, 0.0],
            extra: [0, 0],
        };
        MeshData {
            vertices: vec![
                v(5.0, -5.0),
                v(0.0, 0.0),
                v(-5.0, -5.0),
                v(-5.0, 5.0),
                v(5.0, 5.0),
            ],
            indices: vec![0, 1, 2, 2, 1, 3, 3, 1, 4, 4, 1, 0],
            submeshes: vec![SubMesh {
                surface_index: 0,
                surface: None,
                sides: Sides::One,
                first_index: 0,
                index_count: 12,
            }],
            center: [0.0, 0.0, 0.5],
            radius: 7.1,
        }
    }

    #[test]
    fn the_acid_sheets_lip_runs_round_its_edge_down_to_the_floor() {
        let (vertices, indices) = lip(&sheet(), 0).expect("a lip");
        assert_eq!(indices.len() % 3, 0);
        // Starts under the sheet, inside its edge, and ends under the floor past it.
        let top = vertices
            .iter()
            .map(|v| v.position[2])
            .fold(f32::MIN, f32::max);
        assert!(top < 0.5 - 0.002 && top > 0.49, "{top}");
        let low = vertices
            .iter()
            .map(|v| v.position[2])
            .fold(f32::MAX, f32::min);
        assert!(low < 0.0, "{low}");
        let far = vertices
            .iter()
            .map(|v| v.position[0].abs().max(v.position[1].abs()))
            .fold(0.0f32, f32::max);
        assert!(far > 5.45 && far < 5.55, "{far}");
        // A corner rounds out as far as an edge.
        let corner = vertices
            .iter()
            .map(|v| Vec2::new(v.position[0] - 5.0, v.position[1] - 5.0).length())
            .filter(|d| *d < 1.0)
            .fold(0.0f32, f32::max);
        assert!((corner - (far - 5.0)).abs() < 0.01, "{corner}");
        // Every face looks out or up, away from the sheet's middle.
        for t in indices.as_chunks::<3>().0 {
            let p = |i: u32| Vec3::from_array(vertices[i as usize].position);
            let (a, b, c) = (p(t[0]), p(t[1]), p(t[2]));
            let n = (b - a).cross(c - a);
            if n.length() < 1e-9 {
                continue;
            }
            let mid = (a + b + c) / 3.0;
            assert!(
                n.dot(Vec3::new(mid.x, mid.y, 0.0)) > 0.0 || n.z > 0.0,
                "{t:?}"
            );
        }
    }

    #[test]
    fn a_sheet_on_the_floor_or_a_tilted_one_takes_no_lip() {
        let mut flat = sheet();
        for v in &mut flat.vertices {
            v.position[2] = 0.0;
        }
        assert!(lip(&flat, 0).is_none());
        let mut tilted = sheet();
        tilted.vertices[0].position[2] = 1.0;
        assert!(lip(&tilted, 0).is_none());
    }

    #[test]
    fn the_lip_is_a_sub_mesh_of_its_own_with_the_sheets_surface() {
        let mut m = sheet();
        let made = add_lips(&mut m, &[0]);
        assert_eq!(made, vec![1]);
        assert_eq!(m.submeshes[1].surface_index, 0);
        assert_eq!(m.submeshes[1].first_index, 12);
        assert!(m.radius > 7.3);
    }
}
