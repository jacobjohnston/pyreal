//! Where a mesh's stone walls meet at an outside corner: the edges the object shader rounds
//! (`gbuffer.wgsl` `rounded`). No point or triangle moves; each triangle near such an edge names
//! a list of them, laid after the mesh's own vertices.

use std::collections::HashMap;

use glam::{Affine3A, Vec3, Vec4};
use pyreal_primitives::DataId;

use super::mesh::{oct_encode_snorm16, MeshData, Sides, Vertex, HOLD_U, HOLD_V};

/// The bits of a vertex's first word that hold how many edges its polygon rounds.
pub const COUNT_SHIFT: u32 = 2;
/// The most edges a triangle rounds.
pub const MOST: usize = 31;
/// The bits that hold how many vertices past it their first lies.
pub const AHEAD_SHIFT: u32 = 7;
/// The most vertices ahead those bits reach.
const MOST_AHEAD: u32 = (1 << 22) - 1;
/// The bit of a vertex's second word that marks a polygon with rounded edges.
pub const MARK: u32 = 1 << 21;

/// Faces that turn less than this (the cosine between them) are left as they are.
const TURN: f32 = 0.75;
/// How near two edges lie to be one, metres.
const NEAR: f32 = 0.004;
/// The shortest edge rounded, metres.
const SHORTEST: f32 = 0.05;
/// How far from an edge a polygon still knows of it, metres.
const REACH: f32 = 0.35;
/// The share of the narrower face its corner's radius may take.
pub const SHARE: f32 = 0.45;
/// Triangles past which a mesh is left alone: a model that fine has its own round corners.
const MOST_TRIANGLES: usize = 6000;

struct Tri {
    at: [Vec3; 3],
    n: Vec3,
    picture: Picture,
    /// The middle of its box, and how far it reaches.
    mid: Vec3,
    reach: f32,
    round: bool,
    first: usize,
}

/// How a face's surface is laid over it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Picture {
    pub surface: Option<DataId>,
    /// Its `u` and `v`: their change per metre each way, and at the mesh's origin.
    pub u: Vec4,
    pub v: Vec4,
    /// The axes it is held to its edge along ([`HOLD_U`], [`HOLD_V`]).
    pub hold: u32,
}

impl Picture {
    fn of(corners: [&Vertex; 3], at: [Vec3; 3], surface: Option<DataId>) -> Self {
        let (p, q) = (at[1] - at[0], at[2] - at[0]);
        let n = p.cross(q);
        let (across, down) = (q.cross(n), n.cross(p));
        let laid = |k: usize| {
            let [a, b, c] = corners.map(|v| v.uv[k]);
            let per = (across * (b - a) + down * (c - a)) / n.length_squared().max(1e-12);
            per.extend(a - per.dot(at[0]))
        };
        Self {
            surface,
            u: laid(0),
            v: laid(1),
            hold: corners[0].extra[0] & (HOLD_U | HOLD_V),
        }
    }

    fn uv(&self, p: Vec3) -> [f32; 2] {
        [self.u, self.v].map(|k| k.dot(p.extend(1.0)))
    }

    /// Whether `o` carries this picture on at `p`, whole repeats apart at most.
    fn runs_on(&self, o: &Self, p: Vec3) -> bool {
        let ([a, b], [c, d]) = (self.uv(p), o.uv(p));
        self.surface == o.surface
            && self.hold == o.hold
            && self.u.truncate().abs_diff_eq(o.u.truncate(), 0.01)
            && self.v.truncate().abs_diff_eq(o.v.truncate(), 0.01)
            && [a - c, b - d].iter().all(|k| {
                let whole = if self.hold == 0 { k.round() } else { 0.0 };
                (k - whole).abs() < 0.01
            })
    }
}

/// The stretch of an edge one picture of the other face runs along, metres from its start.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Piece {
    pub from: f32,
    pub to: f32,
    pub picture: Picture,
}

/// An outside corner's edge as one of its two faces sees it.
#[derive(Debug, Clone, PartialEq)]
pub struct Edge {
    pub a: Vec3,
    pub b: Vec3,
    /// The face's normal, and the other's.
    pub n: Vec3,
    pub other: Vec3,
    /// The most its radius may be, metres.
    pub most: f32,
    /// The other face's pictures along it, in order.
    pub pieces: Vec<Piece>,
}

/// An edge's place and its other face's pictures, to tell rooms' corners apart.
pub type EdgeKey = ([i32; 13], Vec<(u32, [i32; 10])>);

impl Edge {
    /// Where and how it lies, in whole millimetres and thousandths, to tell rooms' corners apart.
    #[must_use]
    pub fn key(&self) -> EdgeKey {
        let k = |v: f32| pyreal_primitives::num::to_i32((v * 1000.0).round());
        let (a, b, n, o) = (self.a, self.b, self.n, self.other);
        let lies = [
            a.x, a.y, a.z, b.x, b.y, b.z, n.x, n.y, n.z, o.x, o.y, o.z, self.most,
        ];
        let laid = |p: &Piece| {
            let (u, v) = (p.picture.u, p.picture.v);
            let to = [u.x, u.y, u.z, u.w, v.x, v.y, v.z, v.w, p.from, p.to];
            (p.picture.surface.map_or(0, |s| s.0), to.map(k))
        };
        (lies.map(k), self.pieces.iter().map(laid).collect())
    }

    /// As a pool vertex: where it starts, the other face's normal, its length and greatest radius,
    /// and its own face's normal. It runs along `n × other`. Its pieces lie `ahead` vertices on.
    fn record(&self, ahead: usize) -> Vertex {
        let pieces = u32::try_from((self.pieces.len() << 24) | ahead).unwrap_or(0);
        Vertex {
            position: self.a.to_array(),
            normal: self.other.to_array(),
            uv: [self.a.distance(self.b), self.most],
            extra: [oct_encode_snorm16(self.n.to_array()), pieces],
        }
    }

    /// How a piece's picture lies from where the edge starts, as a pool vertex: its `u` and `v`
    /// there, then their change per metre along the edge and into the face. [`lay`] puts its
    /// material in the last word, under how far along the piece ends.
    fn laid(&self, piece: &Piece) -> Vertex {
        let p = &piece.picture;
        let end = (piece.to / self.a.distance(self.b)).clamp(0.0, 1.0) * LAID_END_WHOLE;
        let end = u32::try_from(pyreal_primitives::num::to_i32(end.round())).unwrap_or(0);
        let along = self.n.cross(self.other).normalize_or_zero();
        let into = (self.other * self.n.dot(self.other) - self.n).normalize_or_zero();
        let [u, v] = p
            .uv(self.a)
            .map(|k| if p.hold == 0 { k.fract() } else { k });
        let (gu, gv) = (p.u.truncate(), p.v.truncate());
        Vertex {
            position: [u, v, gu.dot(along)],
            uv: [gv.dot(along), gu.dot(into)],
            extra: [
                gv.dot(into).to_bits(),
                (p.hold << LAID_HOLD_SHIFT) | (end << LAID_END_SHIFT),
            ],
            ..Vertex::default()
        }
    }
}

/// The bits of a laid picture's last word that hold its axes held; under them, how far along the
/// edge it ends (`LAID_END_WHOLE` for all of it), then its material's index and one, or 0 for none.
const LAID_HOLD_SHIFT: u32 = 30;
const LAID_END_SHIFT: u32 = 17;
const LAID_END_WHOLE: f32 = 8191.0;
const _: () = assert!(crate::materials::MAX_MATERIALS < 1 << LAID_END_SHIFT);

/// The part of segment `p`-`q` along the line from `a` toward `along` (unit), when both its ends
/// lie on that line.
fn on_line(a: Vec3, along: Vec3, p: Vec3, q: Vec3) -> Option<(f32, f32)> {
    let off = |v: Vec3| {
        let d = v - a;
        let t = d.dot(along);
        ((d - along * t).length_squared() < NEAR * NEAR).then_some(t)
    };
    let (s, t) = (off(p)?, off(q)?);
    Some((s.min(t), s.max(t)))
}

/// `parts` less the stretch `lo` to `hi`.
fn take_off(parts: &mut Vec<(f32, f32)>, lo: f32, hi: f32) {
    *parts = parts
        .iter()
        .flat_map(|&(s, t)| [(s, t.min(lo)), (s.max(hi), t)])
        .filter(|(s, t)| t - s > SHORTEST)
        .collect();
}

/// A mesh standing beside another, whether each of its sub-meshes rounds, and where it stands in
/// the other's frame: a room next door, whose walls carry on or turn away from the room's own.
#[derive(Debug, Clone, Copy)]
pub struct Beside<'a> {
    pub mesh: &'a MeshData,
    pub rounds: &'a [bool],
    pub at: Affine3A,
}

fn triangles(
    mesh: &MeshData,
    rounds: &dyn Fn(usize) -> bool,
    place: Option<&Affine3A>,
) -> Vec<Tri> {
    let mut out = Vec::new();
    for (sub, s) in mesh.submeshes.iter().enumerate() {
        let round = s.sides == Sides::One && rounds(sub);
        let range = s.first_index as usize..(s.first_index + s.index_count) as usize;
        for (k, t) in mesh.indices[range].as_chunks::<3>().0.iter().enumerate() {
            let at = t.map(|i| {
                let p = Vec3::from(mesh.vertices[i as usize].position);
                place.map_or(p, |m| m.transform_point3(p))
            });
            let Some(n) = (at[1] - at[0]).cross(at[2] - at[0]).try_normalize() else {
                continue;
            };
            let mid = (at[0].min(at[1]).min(at[2]) + at[0].max(at[1]).max(at[2])) * 0.5;
            out.push(Tri {
                at,
                n,
                picture: Picture::of(t.map(|i| &mesh.vertices[i as usize]), at, s.surface),
                mid,
                reach: at.iter().map(|p| p.distance(mid)).fold(0.0, f32::max),
                round,
                first: s.first_index as usize + 3 * k,
            });
        }
    }
    out
}

/// How far triangle `t`'s plane reaches in from the edge at `a` along `inward`, over the
/// triangles of that plane that stand beside the edge's stretch.
fn width(tris: &[Tri], t: &Tri, a: Vec3, along: Vec3, stretch: (f32, f32), inward: Vec3) -> f32 {
    tris.iter()
        .filter(|o| o.n.dot(t.n) > 0.999 && (o.at[0] - a).dot(t.n).abs() < NEAR)
        .filter(|o| {
            let s = o.at.map(|p| (p - a).dot(along));
            let (lo, hi) = (s[0].min(s[1]).min(s[2]), s[0].max(s[1]).max(s[2]));
            lo < stretch.1 - NEAR && hi > stretch.0 + NEAR
        })
        .flat_map(|o| o.at)
        .map(|p| (p - a).dot(inward))
        .fold(0.0, f32::max)
}

/// The outside corners that the one-sided triangles of `mesh` whose sub-mesh `rounds` lie near,
/// with the meshes `beside` it: each edge once for each of its two faces.
#[must_use]
pub fn edges(mesh: &MeshData, rounds: &dyn Fn(usize) -> bool, beside: &[Beside]) -> Vec<Edge> {
    let mut tris = triangles(mesh, rounds, None);
    let own = tris.len();
    let (lo, hi) = tris
        .iter()
        .flat_map(|t| t.at)
        .fold((Vec3::MAX, Vec3::MIN), |(lo, hi), p| (lo.min(p), hi.max(p)));
    for b in beside {
        let near = triangles(b.mesh, &|k| b.rounds[k], Some(&b.at));
        tris.extend(near.into_iter().filter(|t| {
            let (low, high) = (
                t.at[0].min(t.at[1]).min(t.at[2]) - REACH,
                t.at[0].max(t.at[1]).max(t.at[2]) + REACH,
            );
            low.cmple(hi).all() && high.cmpge(lo).all()
        }));
    }
    let mut out = find(&tris);
    out.retain(|e| tris[..own].iter().any(|t| t.round && t.near(e).is_some()));
    out
}

impl Tri {
    /// Whether `p` lies over or under this triangle.
    fn over(&self, p: Vec3) -> bool {
        (0..3).all(|k| {
            let (a, b) = (self.at[k], self.at[(k + 1) % 3]);
            (b - a).cross(p - a).dot(self.n) > -1e-4
        })
    }

    /// How far edge `e` of this triangle's plane lies from it, within [`REACH`].
    fn near(&self, e: &Edge) -> Option<f32> {
        if e.n.dot(self.n) < 0.999 || (e.a - self.at[0]).dot(self.n).abs() > NEAR {
            return None;
        }
        let d = (0..3)
            .map(|m| apart((self.at[m], self.at[(m + 1) % 3]), (e.a, e.b)))
            .fold(f32::MAX, f32::min);
        (d < REACH).then_some(d)
    }
}

/// `edges` without those of a face that a mesh `beside` stands against, no further off than `gap`:
/// where one length of a wall meets the next, the end between them is no corner.
#[must_use]
pub fn uncovered(mut edges: Vec<Edge>, beside: &[Beside], gap: f32) -> Vec<Edge> {
    let tris: Vec<Tri> = beside
        .iter()
        .flat_map(|b| triangles(b.mesh, &|_| false, Some(&b.at)))
        .collect();
    let covered = |p: Vec3, n: Vec3| {
        tris.iter()
            .any(|t| t.n.dot(n) < -0.99 && (t.at[0] - p).dot(n).abs() < gap && t.over(p))
    };
    edges.retain(|e| {
        let into = |n: Vec3, other: Vec3| (n * n.dot(other) - other).normalize_or_zero() * gap;
        ![0.1, 0.5, 0.9].iter().any(|&s| {
            let p = e.a.lerp(e.b, s);
            covered(p + into(e.n, e.other), e.n) || covered(p + into(e.other, e.n), e.other)
        })
    });
    edges
}

fn find(tris: &[Tri]) -> Vec<Edge> {
    let mut out: Vec<Edge> = Vec::new();
    if tris.len() > MOST_TRIANGLES {
        return out;
    }
    for (i, t) in tris.iter().enumerate().filter(|(_, t)| t.round) {
        for k in 0..3 {
            let (a, b, inner) = (t.at[k], t.at[(k + 1) % 3], t.at[(k + 2) % 3]);
            let len = a.distance(b);
            if len < SHORTEST {
                continue;
            }
            let along = (b - a) / len;
            let mid = (a + b) * 0.5;
            // What another triangle does along it: carries the wall on, stands in the corner, or
            // turns away from it.
            let mut open = vec![(0.0, len)];
            let mut turns: Vec<(f32, f32, usize)> = Vec::new();
            for (j, o) in tris.iter().enumerate() {
                let far = o.reach + len * 0.5 + NEAR;
                if i == j || o.mid.distance_squared(mid) > far * far {
                    continue;
                }
                for m in 0..3 {
                    let Some((lo, hi)) = on_line(a, along, o.at[m], o.at[(m + 1) % 3]) else {
                        continue;
                    };
                    let (lo, hi) = (lo.max(0.0), hi.min(len));
                    if hi - lo < NEAR {
                        continue;
                    }
                    let third = o.at[(m + 2) % 3];
                    let cos = t.n.dot(o.n);
                    let over = (third - a).dot(t.n);
                    let out = (third - a).dot(along.cross(t.n));
                    let runs_on = over.abs() <= NEAR && cos > 0.999 && out > NEAR;
                    if over > NEAR || runs_on {
                        take_off(&mut open, lo, hi);
                    } else if over < -NEAR
                        && (inner - a).dot(o.n) < -NEAR
                        && cos < TURN
                        && cos > -0.95
                    {
                        // Wood or plaster round the corner keeps it square.
                        if o.round {
                            turns.push((lo, hi, j));
                        } else {
                            take_off(&mut open, lo, hi);
                        }
                    }
                }
            }
            for (lo, hi, j) in turns {
                let o = &tris[j];
                for &(s, e) in &open {
                    let stretch = (s.max(lo), e.min(hi));
                    if stretch.1 - stretch.0 < SHORTEST {
                        continue;
                    }
                    // The way in from the edge along each face.
                    let into =
                        |n: Vec3, other: Vec3| (n * n.dot(other) - other).normalize_or_zero();
                    let narrow = width(tris, t, a, along, stretch, into(t.n, o.n)).min(width(
                        tris,
                        o,
                        a,
                        along,
                        stretch,
                        into(o.n, t.n),
                    ));
                    let (mut p, mut q) = (a + along * stretch.0, a + along * stretch.1);
                    if along.dot(t.n.cross(o.n)) < 0.0 {
                        std::mem::swap(&mut p, &mut q);
                    }
                    join(
                        &mut out,
                        Edge {
                            a: p,
                            b: q,
                            n: t.n,
                            other: o.n,
                            most: narrow * SHARE,
                            pieces: vec![Piece {
                                from: 0.0,
                                to: p.distance(q),
                                picture: o.picture,
                            }],
                        },
                    );
                }
            }
        }
    }
    out.iter().flat_map(|e| storeys(tris, e)).collect()
}

/// `e` parted at each floor and ceiling that meets it between its ends: the walls of the storey
/// below stand under the same corner, with the floor's sheet between.
fn storeys(tris: &[Tri], e: &Edge) -> Vec<Edge> {
    let len = e.a.distance(e.b);
    let along = (e.b - e.a) / len;
    let mut at: Vec<f32> = tris
        .iter()
        .filter_map(|t| {
            let slope = t.n.dot(along);
            let far = (t.at[0] - e.a).dot(t.n) / slope;
            let p = e.a + along * far;
            let meets = slope.abs() > 0.5
                && far > SHORTEST
                && far < len - SHORTEST
                && p.distance(t.mid) < t.reach + NEAR
                && (0..3).any(|m| off_segment(p, (t.at[m], t.at[(m + 1) % 3])) < NEAR);
            meets.then_some(far)
        })
        .collect();
    at.extend([0.0, len]);
    at.sort_by(f32::total_cmp);
    at.dedup_by(|x, y| *x - *y < NEAR);
    at.windows(2)
        .map(|w| Edge {
            a: e.a + along * w[0],
            b: e.a + along * w[1],
            pieces: e
                .pieces
                .iter()
                .filter(|p| p.to > w[0] + NEAR && p.from < w[1] - NEAR)
                .map(|p| Piece {
                    from: (p.from - w[0]).max(0.0),
                    to: p.to.min(w[1]) - w[0],
                    ..*p
                })
                .collect(),
            ..e.clone()
        })
        .collect()
}

/// Adds `e` to `out`, run on from one of the same corner that it meets.
fn join(out: &mut Vec<Edge>, mut e: Edge) {
    let along = (e.b - e.a).normalize_or_zero();
    while let Some(k) = out.iter().position(|o| {
        o.n.dot(e.n) > 0.999
            && o.other.dot(e.other) > 0.999
            && on_line(e.a, along, o.a, o.b)
                .is_some_and(|(s, t)| s < e.a.distance(e.b) + NEAR && t > -NEAR)
    }) {
        let o = out.swap_remove(k);
        let (s, t) = ((o.a - e.a).dot(along), (o.b - e.a).dot(along));
        let from = e.a;
        let len = e.a.distance(e.b);
        e.a = from + along * s.min(0.0);
        e.b = from + along * t.max(len);
        e.most = e.most.min(o.most);
        e.pieces = strung(&e, &o, s);
    }
    out.push(e);
}

/// The pieces of `e`, whose start has just moved, and of `o`, which starts at `s` from where it was.
fn strung(e: &Edge, o: &Edge, s: f32) -> Vec<Piece> {
    let on = |p: &Piece, by: f32| Piece {
        from: p.from + by,
        to: p.to + by,
        ..*p
    };
    let mut all: Vec<Piece> = e.pieces.iter().map(|p| on(p, -s.min(0.0))).collect();
    all.extend(o.pieces.iter().map(|p| on(p, s.max(0.0))));
    all.sort_by(|x, y| x.from.total_cmp(&y.from).then(y.to.total_cmp(&x.to)));
    let mut out: Vec<Piece> = Vec::new();
    for p in all {
        match out.last_mut() {
            Some(l) if p.to < l.to + NEAR => {}
            Some(l) if l.picture.runs_on(&p.picture, e.a) => l.to = p.to,
            _ => out.push(p),
        }
    }
    out
}

/// How far point `v` lies from segment `s`.
fn off_segment(v: Vec3, s: (Vec3, Vec3)) -> f32 {
    let d = s.1 - s.0;
    let t = ((v - s.0).dot(d) / d.length_squared().max(1e-12)).clamp(0.0, 1.0);
    v.distance(s.0 + d * t)
}

/// How far apart segments `p` and `q` pass.
fn apart(p: (Vec3, Vec3), q: (Vec3, Vec3)) -> f32 {
    // In one plane two segments are nearest at an end of one, or cross.
    let ends = off_segment(p.0, q)
        .min(off_segment(p.1, q))
        .min(off_segment(q.0, p))
        .min(off_segment(q.1, p));
    let n = (p.1 - p.0).cross(q.0 - p.0);
    let m = (p.1 - p.0).cross(q.1 - p.0);
    let k = (q.1 - q.0).cross(p.0 - q.0);
    let l = (q.1 - q.0).cross(p.1 - q.0);
    if n.dot(m) < 0.0 && k.dot(l) < 0.0 {
        0.0
    } else {
        ends
    }
}

/// A vertex that says how a surface's picture lies past a corner, and that surface.
pub type Laid = (usize, DataId);

/// Names the material each of [`round`]'s `laid` pictures is drawn with; one without stays off.
pub fn lay(mesh: &mut MeshData, laid: &[Laid], mut material: impl FnMut(DataId) -> Option<u32>) {
    for &(at, surface) in laid {
        if let (Some(m), Some(v)) = (material(surface), mesh.vertices.get_mut(at)) {
            v.extra[1] |= m + 1;
        }
    }
}

/// Gives each triangle of `mesh` near one of `edges` ([`edges`]' own) the list of those it rounds,
/// in its own copies of its vertices. Call it once, last before the mesh goes to the pools: the
/// lists follow the vertices. Returns the vertices that say how the other faces' pictures lie, for
/// [`lay`].
#[must_use]
pub fn round(mesh: &mut MeshData, rounds: &dyn Fn(usize) -> bool, edges: &[Edge]) -> Vec<Laid> {
    let mut laid = Vec::new();
    if edges.is_empty() {
        return laid;
    }
    let tris = triangles(mesh, rounds, None);
    let mut lists: HashMap<Vec<usize>, usize> = HashMap::new();
    let mut order: Vec<Vec<usize>> = Vec::new();
    let mut copies: HashMap<(u32, usize), u32> = HashMap::new();
    let mut named: Vec<(u32, usize)> = Vec::new();
    for t in tris.iter().filter(|t| t.round) {
        let mut near: Vec<(f32, usize)> = edges
            .iter()
            .enumerate()
            .filter_map(|(k, e)| t.near(e).map(|d| (d, k)))
            .collect();
        if near.is_empty() {
            continue;
        }
        near.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.cmp(&y.1)));
        near.truncate(MOST);
        let mut list: Vec<usize> = near.into_iter().map(|n| n.1).collect();
        list.sort_unstable();
        let id = *lists.entry(list).or_insert_with_key(|list| {
            order.push(list.clone());
            order.len() - 1
        });
        for k in 0..3 {
            let was = mesh.indices[t.first + k];
            let now = *copies.entry((was, id)).or_insert_with(|| {
                let mut v = mesh.vertices[was as usize];
                v.extra[1] |= MARK;
                mesh.vertices.push(v);
                let at = u32::try_from(mesh.vertices.len() - 1).unwrap_or(0);
                named.push((at, id));
                at
            });
            mesh.indices[t.first + k] = now;
        }
    }
    let mut starts = Vec::with_capacity(order.len());
    for list in &order {
        starts.push(u32::try_from(mesh.vertices.len()).unwrap_or(0));
        mesh.vertices
            .extend(list.iter().scan(list.len(), |ahead, &k| {
                let v = edges[k].record(*ahead);
                *ahead = (*ahead + edges[k].pieces.len()).saturating_sub(1);
                Some(v)
            }));
        for (e, p) in list
            .iter()
            .flat_map(|&k| edges[k].pieces.iter().map(move |p| (&edges[k], p)))
        {
            if let Some(surface) = p.picture.surface {
                laid.push((mesh.vertices.len(), surface));
            }
            mesh.vertices.push(e.laid(p));
        }
    }
    for (at, id) in named {
        let ahead = starts[id] - at;
        let count = u32::try_from(order[id].len()).unwrap_or(0);
        let v = &mut mesh.vertices[at as usize];
        if ahead <= MOST_AHEAD {
            v.extra[0] |= (count << COUNT_SHIFT) | (ahead << AHEAD_SHIFT);
        } else {
            v.extra[1] &= !MARK;
        }
    }
    laid
}
