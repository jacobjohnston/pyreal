//! Retail's acid drawn as ooze (`SurfaceKind::Ooze`, `gbuffer.wgsl`'s `ooze`) and its lava drawn
//! live (`SurfaceKind::Lava`, [`crate::lava`]): the rounded lip that closes their sheets' open edge.
//!
//! Retail lays its acid and lava as level sheets half a metre over the floor, with nothing under
//! their edge: where a flooded room meets a dry passage the sheet ends in mid-air. Sheets that
//! touch at one level are one body ([`bodies`]), and [`body_lip`] rounds the body's outer edge
//! alone down to the floor (its lowest model's zero), starting a little under the sheets so the
//! two never share a height; where a body meets a wall, the lip runs into it unseen. Each mesh's
//! sheets are noted as it is made ([`outline`], [`crate::scene::Scene::sheets`]), and [`update`]
//! makes the bodies' lips again whenever the sheets placed change. The lip is drawn only while the
//! acid and lava are drawn live ([`crate::asset::material::VIEWS_LIP`]); without it the sheets
//! look as retail draws them. Its material holds the lip's top (its record's `emissive.y`), so the
//! ooze or lava is laid down its side as far as it drops.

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
    let (rings, height) = outline(mesh, sub)?;
    lip_of(&rings, height)
}

/// The open edge of sub-mesh `sub` of `mesh` (a level sheet facing up over the model's zero):
/// its loops, each in order with the sheet on its left seen from above, and the sheet's height.
#[must_use]
pub fn outline(mesh: &MeshData, sub: usize) -> Option<(Vec<Vec<Vertex>>, f32)> {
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
    let mut rings = Vec::new();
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
        if ring.len() >= 3 {
            rings.push(ring);
        }
    }
    Some((rings, height))
}

/// The lip round `rings` (loops in order with the sheet on their left, as [`outline`] gives them)
/// of a sheet `height` over its model's zero: its vertices, each taking its place's `uv` and
/// `extra`, and its triangles.
#[must_use]
pub fn lip_of(rings: &[Vec<Vertex>], height: f32) -> Option<(Vec<Vertex>, Vec<u32>)> {
    if height < LOWEST {
        return None;
    }
    let reach = (height * REACH).min(REACH_MOST);
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    for ring in rings {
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

/// One placed sheet of acid or lava, render space: its outline's loops with the sheet on their
/// left, its top and its model's zero (where its lip ends), the cell slot it is seen through and
/// the lip's material and pipeline.
#[derive(Debug, Clone)]
pub struct Placed {
    pub rings: Vec<Vec<Vec2>>,
    pub top: f32,
    pub lava: bool,
    pub floor: f32,
    pub cell: u32,
    pub material: u32,
    pub pipeline: crate::scene::PipelineKind,
}

/// How near in height two sheets' tops are to be one body, metres, and how near their outlines.
const SAME_TOP: f32 = 0.12;
const TOUCHING: f32 = 0.05;
/// The outline's grid, metres: a body's edge is traced through it.
const TRACE: f32 = 0.25;

/// How far outside sheet `p`'s outline `q` lies (inside, negative): the farthest of its edges'
/// lines, which is exact on the outline of a convex loop.
fn outside(p: &Placed, q: Vec2) -> f32 {
    let mut best = f32::MAX;
    for ring in &p.rings {
        let n = ring.len();
        let mut far = f32::MIN;
        for i in 0..n {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            let d = b - a;
            let len = d.length();
            if len < 1e-6 {
                continue;
            }
            // Out is on the right of a loop with the sheet on its left.
            far = far.max(Vec2::new(d.y, -d.x).dot(q - a) / len);
        }
        best = best.min(far);
    }
    best
}

/// The sheets of `placed` gathered into bodies: sheets whose tops are level and whose outlines
/// touch are one body. Each body's sheets, by index.
#[must_use]
pub fn bodies(placed: &[Placed]) -> Vec<Vec<usize>> {
    let n = placed.len();
    let mut root: Vec<usize> = (0..n).collect();
    fn find(root: &mut [usize], mut i: usize) -> usize {
        while root[i] != i {
            root[i] = root[root[i]];
            i = root[i];
        }
        i
    }
    let boxes: Vec<(Vec2, Vec2)> = placed
        .iter()
        .map(|p| {
            p.rings.iter().flatten().fold(
                (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)),
                |(lo, hi), q| (lo.min(*q), hi.max(*q)),
            )
        })
        .collect();
    for i in 0..n {
        for j in i + 1..n {
            if (placed[i].top - placed[j].top).abs() > SAME_TOP {
                continue;
            }
            let (a, b) = (boxes[i], boxes[j]);
            if a.0.x > b.1.x + TOUCHING
                || b.0.x > a.1.x + TOUCHING
                || a.0.y > b.1.y + TOUCHING
                || b.0.y > a.1.y + TOUCHING
            {
                continue;
            }
            // Some corner of one lies on or in the other.
            let touches = |p: &Placed, q: &Placed| {
                q.rings.iter().flatten().any(|c| outside(p, *c) < TOUCHING)
            };
            if touches(&placed[i], &placed[j]) || touches(&placed[j], &placed[i]) {
                let (ri, rj) = (find(&mut root, i), find(&mut root, j));
                root[ri] = rj;
            }
        }
    }
    let mut groups: HashMap<usize, Vec<usize>> = HashMap::new();
    for i in 0..n {
        let r = find(&mut root, i);
        groups.entry(r).or_default().push(i);
    }
    let mut out: Vec<Vec<usize>> = groups.into_values().collect();
    out.sort_unstable();
    out
}

/// A body's lip: its place (render space) and, for each cell slot it is seen through, its vertices
/// and triangles.
pub type BodyLip = (Vec3, Vec<(u32, Vec<Vertex>, Vec<u32>)>);

/// The lip of body `members` of `placed`, round its outer edge alone, placed on its lowest model's
/// zero. `None` when it takes none.
#[must_use]
pub fn body_lip(placed: &[Placed], members: &[usize]) -> Option<BodyLip> {
    let sheets: Vec<&Placed> = members.iter().filter_map(|&i| placed.get(i)).collect();
    let top = sheets.iter().map(|p| p.top).fold(f32::MIN, f32::max);
    let floor = sheets.iter().map(|p| p.floor).fold(f32::MAX, f32::min);
    let (lo, hi) = sheets.iter().flat_map(|p| p.rings.iter().flatten()).fold(
        (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)),
        |(lo, hi), q| (lo.min(*q), hi.max(*q)),
    );
    if top - floor < LOWEST || lo.x > hi.x {
        return None;
    }
    let field = |q: Vec2| {
        sheets
            .iter()
            .map(|p| outside(p, q))
            .fold(f32::MAX, f32::min)
    };
    let owner = |q: Vec2| {
        sheets
            .iter()
            .enumerate()
            .map(|(k, p)| (k, outside(p, q).abs()))
            .fold((0, f32::MAX), |a, b| if b.1 < a.1 { b } else { a })
            .0
    };
    let start = (lo - TRACE * 2.0) / TRACE;
    let start = Vec2::new(start.x.floor(), start.y.floor()) * TRACE;
    let span = ((hi + TRACE * 2.0 - start) / TRACE).ceil();
    let (w, h) = (
        pyreal_primitives::num::floor_to_i32(span.x).max(1),
        pyreal_primitives::num::floor_to_i32(span.y).max(1),
    );
    #[allow(clippy::cast_precision_loss)] // grid points
    let at = |i: i32, j: i32| start + Vec2::new(i as f32, j as f32) * TRACE;
    let mut values = vec![0.0f32; usize::try_from((w + 1) * (h + 1)).ok()?];
    let idx = |i: i32, j: i32| usize::try_from(j * (w + 1) + i).unwrap_or(0);
    for j in 0..=h {
        for i in 0..=w {
            let v = field(at(i, j));
            // Never exactly on the edge, so each crossing is between two grid points.
            values[idx(i, j)] = if v.abs() < 1e-5 { 1e-5 } else { v };
        }
    }
    // Marching squares: each crossing segment, the body on its left.
    let at_key = |q: Vec2| key([q.x, q.y, 0.0]);
    let cross = |a: Vec2, b: Vec2, va: f32, vb: f32| a + (b - a) * (va / (va - vb));
    let mut next: HashMap<Key, (Vec2, Key)> = HashMap::new();
    for j in 0..h {
        for i in 0..w {
            let c = [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)];
            let v = [
                values[idx(i, j)],
                values[idx(i + 1, j)],
                values[idx(i + 1, j + 1)],
                values[idx(i, j + 1)],
            ];
            let mut points = Vec::new();
            for e in 0..4 {
                let (a, b) = (e, (e + 1) % 4);
                if (v[a] < 0.0) != (v[b] < 0.0) {
                    points.push(cross(c[a], c[b], v[a], v[b]));
                }
            }
            // A saddle's two crossings pair by the middle's side; else the two there are.
            let pairs: Vec<(Vec2, Vec2)> = match points.len() {
                2 => vec![(points[0], points[1])],
                4 => {
                    let mid = field((c[0] + c[2]) * 0.5);
                    if (mid < 0.0) == (v[0] < 0.0) {
                        vec![(points[0], points[3]), (points[1], points[2])]
                    } else {
                        vec![(points[0], points[1]), (points[2], points[3])]
                    }
                }
                _ => Vec::new(),
            };
            for (a, b) in pairs {
                let d = b - a;
                if d.length() < 1e-5 {
                    continue;
                }
                // The body lies on the left: inward is where the field falls.
                let left = Vec2::new(-d.y, d.x).normalize() * 0.01;
                let mid = (a + b) * 0.5;
                let (a, b) = if field(mid + left) < field(mid - left) {
                    (a, b)
                } else {
                    (b, a)
                };
                next.insert(at_key(a), (a, at_key(b)));
            }
        }
    }
    // Chained into loops, the straight runs' middle points left out.
    let mut seen = std::collections::HashSet::new();
    let mut starts: Vec<_> = next.keys().copied().collect();
    starts.sort_unstable();
    let mut rings: Vec<Vec<Vertex>> = Vec::new();
    let mut cells: Vec<u32> = Vec::new();
    for s0 in starts {
        if seen.contains(&s0) {
            continue;
        }
        let mut loop_points = Vec::new();
        let mut k = s0;
        while seen.insert(k) {
            let Some(&(p, to)) = next.get(&k) else {
                break;
            };
            loop_points.push(p);
            k = to;
        }
        let n = loop_points.len();
        if n < 3 {
            continue;
        }
        let mut ring = Vec::new();
        for i in 0..n {
            let (a, b, c) = (
                loop_points[(i + n - 1) % n],
                loop_points[i],
                loop_points[(i + 1) % n],
            );
            if (b - a)
                .normalize_or_zero()
                .perp_dot((c - b).normalize_or_zero())
                .abs()
                < 0.01
            {
                continue;
            }
            let o = owner(b);
            let cell = sheets[o].cell;
            let slot = u32::try_from(cells.iter().position(|&c| c == cell).unwrap_or_else(|| {
                cells.push(cell);
                cells.len() - 1
            }))
            .unwrap_or(0);
            ring.push(Vertex {
                position: [b.x - lo.x, b.y - lo.y, top - floor],
                normal: [0.0, 0.0, 1.0],
                uv: [0.0, 0.0],
                extra: [slot, 0],
            });
        }
        if ring.len() >= 3 {
            rings.push(ring);
        }
    }
    let (vertices, indices) = lip_of(&rings, top - floor)?;
    // Split by the cell slot each triangle's first corner's edge is seen through.
    let mut out: Vec<(u32, Vec<Vertex>, Vec<u32>)> = Vec::new();
    for (slot, &cell) in cells.iter().enumerate() {
        let slot = u32::try_from(slot).unwrap_or(0);
        let mut map: HashMap<u32, u32> = HashMap::new();
        let mut vs = Vec::new();
        let mut is = Vec::new();
        for t in indices.as_chunks::<3>().0 {
            if vertices[t[0] as usize].extra[0] != slot {
                continue;
            }
            for &i in t {
                let j = *map.entry(i).or_insert_with(|| {
                    let mut v = vertices[i as usize];
                    v.extra = [0, 0];
                    vs.push(v);
                    u32::try_from(vs.len() - 1).unwrap_or(0)
                });
                is.push(j);
            }
        }
        if !is.is_empty() {
            out.push((cell, vs, is));
        }
    }
    (!out.is_empty()).then(|| (Vec3::new(lo.x, lo.y, floor), out))
}

/// A sheet of a mesh, model space: its outline's loops with the sheet on their left, its height
/// over the model's zero, and its material and pipeline, which its body's lip is drawn with.
#[derive(Debug, Clone)]
pub struct SheetPart {
    pub rings: Vec<Vec<Vec2>>,
    pub height: f32,
    /// Lava's ([`crate::asset::material::is_lava_sheet`]), not the acid's.
    pub lava: bool,
    pub material: u32,
    pub pipeline: crate::scene::PipelineKind,
}

/// The bodies' lips drawn now: made again whenever the sheets placed change.
#[derive(Debug, Default)]
pub struct Bodies {
    /// What the sheets placed were when the lips were made; the static sheets, the static epoch
    /// they were read at, and a key of them.
    key: u64,
    epoch: Option<u64>,
    statics: Vec<Placed>,
    static_key: u64,
    /// Each lip's mesh and instance.
    made: Vec<(crate::scene::MeshId, u32)>,
    /// The lip material for each sheet material at each height, millimetres.
    // ORDER-OK: looked up by key, never iterated.
    materials: HashMap<(u32, i32), u32>,
    pub lips: usize,
}

impl Bodies {
    /// Forgets the lips (the world was cleared, their instances with it): their meshes, to free.
    pub fn clear(&mut self) -> Vec<crate::scene::MeshId> {
        self.key = 0;
        self.epoch = None;
        self.statics.clear();
        std::mem::take(&mut self.made)
            .into_iter()
            .map(|(m, _)| m)
            .collect()
    }
}

/// The sheets `instances` of `scene` place, render space, into `out`, each one's place fed to `h`.
fn sheets_in<'a>(
    scene: &crate::scene::Scene,
    instances: impl Iterator<Item = (u32, &'a crate::scene::Instance)>,
    out: &mut Vec<Placed>,
    h: &mut std::collections::hash_map::DefaultHasher,
) {
    use std::hash::Hash;
    for (slot, inst) in instances {
        let Some(parts) = scene.sheets.get(&inst.mesh.0) else {
            continue;
        };
        (slot, inst.mesh.0, inst.cell).hash(h);
        for v in inst.transform.to_cols_array() {
            v.to_bits().hash(h);
        }
        let t = inst.transform;
        let zero = t.transform_point3(Vec3::ZERO);
        for part in parts {
            let rings = part
                .rings
                .iter()
                .map(|r| {
                    r.iter()
                        .map(|q| t.transform_point3(q.extend(0.0)).truncate())
                        .collect()
                })
                .collect();
            let top = t.transform_point3(Vec3::new(0.0, 0.0, part.height)).z;
            out.push(Placed {
                rings,
                top,
                lava: part.lava,
                floor: zero.z,
                cell: inst.cell,
                material: part.material,
                pipeline: part.pipeline,
            });
        }
    }
}

/// Makes the acid's and lava's bodies' lips again where the sheets placed have changed since.
pub fn update(engine: &mut crate::Engine) {
    use std::hash::{Hash, Hasher};
    // The static sheets, read again only when a static instance has come, moved or gone.
    let epoch = engine.scene.static_epoch();
    if engine.bodies_of_sheets.epoch != Some(epoch) {
        let base = engine.scene.dynamic_base();
        let mut h = std::collections::hash_map::DefaultHasher::new();
        let mut statics = Vec::new();
        sheets_in(
            &engine.scene,
            engine.scene.instances().filter(|(slot, _)| *slot < base),
            &mut statics,
            &mut h,
        );
        engine.bodies_of_sheets.statics = statics;
        engine.bodies_of_sheets.static_key = h.finish();
        engine.bodies_of_sheets.epoch = Some(epoch);
    }
    // The bodies' (dynamic) sheets, every frame: few, and they come and go.
    let mut h = std::collections::hash_map::DefaultHasher::new();
    engine.bodies_of_sheets.static_key.hash(&mut h);
    let mut dynamic = Vec::new();
    sheets_in(
        &engine.scene,
        engine.scene.dynamic_instances(),
        &mut dynamic,
        &mut h,
    );
    let key = h.finish();
    if key == engine.bodies_of_sheets.key {
        return;
    }
    let mut placed = engine.bodies_of_sheets.statics.clone();
    placed.extend(dynamic);
    engine.bodies_of_sheets.key = key;
    // The lava's sheets, where sparks burst.
    engine.particles.lava_pools = placed
        .iter()
        .filter(|p| p.lava)
        .map(|p| {
            let (lo, hi) = p.rings.iter().flatten().fold(
                (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)),
                |(lo, hi), q| (lo.min(*q), hi.max(*q)),
            );
            crate::lava::Pool {
                lo,
                hi,
                top: p.top,
                rings: p.rings.clone(),
                cell: p.cell,
            }
        })
        .collect();
    for (mesh, instance) in std::mem::take(&mut engine.bodies_of_sheets.made) {
        engine.scene.remove_instance(instance);
        engine.scene.free_mesh(mesh);
    }
    for members in bodies(&placed) {
        let Some((origin, parts)) = body_lip(&placed, &members) else {
            continue;
        };
        let first = &placed[members[0]];
        let top = members
            .iter()
            .map(|&i| placed[i].top)
            .fold(f32::MIN, f32::max)
            - origin.z;
        let mm = pyreal_primitives::num::to_i32((top * 1000.0).round()); // millimetres of a lip's height
        let material = match engine.bodies_of_sheets.materials.get(&(first.material, mm)) {
            Some(&m) => m,
            None => {
                let Some(mut record) = engine.materials.material(first.material).copied() else {
                    continue;
                };
                record.pad |= crate::asset::material::VIEWS_LIP;
                record.emissive[1] = top;
                let Ok(m) = engine.materials.add_material(record) else {
                    continue;
                };
                engine
                    .bodies_of_sheets
                    .materials
                    .insert((first.material, mm), m);
                m
            }
        };
        for (cell, vertices, indices) in parts {
            let Ok(count) = u32::try_from(indices.len()) else {
                continue;
            };
            let mut mesh = MeshData {
                vertices,
                indices,
                submeshes: vec![crate::asset::mesh::SubMesh {
                    surface_index: 0,
                    surface: None,
                    sides: crate::asset::mesh::Sides::One,
                    first_index: 0,
                    index_count: count,
                }],
                center: [0.0; 3],
                radius: 0.0,
            };
            mesh.fit_bounds();
            let pipeline = first.pipeline;
            let Ok(id) = engine
                .scene
                .add_mesh(&engine.gpu, &mesh, |_| Some((material, pipeline)))
            else {
                continue;
            };
            let at = glam::Affine3A::from_translation(origin);
            match engine
                .scene
                .add_instance(crate::scene::Instance::at(id, at, u32::MAX, cell))
            {
                Ok(instance) => engine.bodies_of_sheets.made.push((id, instance)),
                Err(_) => engine.scene.free_mesh(id),
            }
        }
    }
    engine.bodies_of_sheets.lips = engine.bodies_of_sheets.made.len();
    // Its own instances moved the epoch; they are no sheets, so the static sheets stand.
    engine.bodies_of_sheets.epoch = Some(engine.scene.static_epoch());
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

    fn square(x: f32, y: f32, half: f32, top: f32, cell: u32) -> Placed {
        Placed {
            rings: vec![vec![
                Vec2::new(x - half, y - half),
                Vec2::new(x + half, y - half),
                Vec2::new(x + half, y + half),
                Vec2::new(x - half, y + half),
            ]],
            top,
            lava: false,
            floor: 0.0,
            cell,
            material: 0,
            pipeline: crate::scene::PipelineKind::Opaque,
        }
    }

    #[test]
    fn touching_level_sheets_are_one_body_and_others_their_own() {
        let placed = vec![
            square(0.0, 0.0, 5.0, 0.5, 1),
            square(10.0, 0.0, 5.0, 0.5, 1),
            // A little higher, overlapping: the same body.
            square(14.0, 0.0, 5.0, 0.556, 2),
            // A level up: its own.
            square(0.0, 10.0, 5.0, 6.5, 1),
            // Apart: its own.
            square(40.0, 0.0, 5.0, 0.5, 1),
        ];
        let b = bodies(&placed);
        assert_eq!(b.len(), 3, "{b:?}");
        assert!(b.contains(&vec![0, 1, 2]));
    }

    #[test]
    fn a_bodys_lip_runs_round_its_outer_edge_alone() {
        let placed = vec![
            square(0.0, 0.0, 5.0, 0.5, 1),
            square(10.0, 0.0, 5.0, 0.5, 2),
        ];
        let (origin, parts) = body_lip(&placed, &[0, 1]).expect("a lip");
        assert!((origin.z).abs() < 1e-6);
        // Seen through both sheets' cells.
        assert_eq!(parts.len(), 2);
        let all: Vec<Vec2> = parts
            .iter()
            .flat_map(|(_, v, _)| {
                v.iter()
                    .map(|v| Vec2::new(v.position[0], v.position[1]) + origin.truncate())
            })
            .collect();
        // Nothing where the two sheets meet (x = 5), well inside the body.
        assert!(
            all.iter()
                .all(|p| !((p.x - 5.0).abs() < 1.0 && p.y.abs() < 3.0)),
            "a lip between the sheets"
        );
        // Round the outside, out to the reach.
        let far = all
            .iter()
            .map(|p| (p.x - 5.0).abs().max(p.y.abs()) - 5.0)
            .fold(f32::MIN, f32::max);
        assert!(far > 5.4 && far < 5.6, "{far}");
    }
}
