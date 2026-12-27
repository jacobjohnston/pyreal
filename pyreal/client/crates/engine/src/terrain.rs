//! The ground: exact retail land cells, with the terrain textures blended in the shader.
//!
//! Each block is the retail mesh at full detail ([`pyreal_terrain::land::mesh`]), with its split
//! direction and its cells' UV rotation. Each cell carries a record of the layers it lays, as the
//! client's texture merge would composite them ([`ground_plan`]): the ground of one terrain type,
//! then each other type and the road blended in through an alpha map at a rotation. The dats
//! before Throne of Destiny palette-shift their ground instead: one picture per cell, recoloured
//! from its corners' terrain palettes, which is a palette variant here.

use pyreal_assets::{CellLandblock, Region};
use pyreal_primitives::DataId;
use pyreal_terrain::consts::{CELL_SIZE, LAND_UVS};
use pyreal_terrain::land::drawn::BlockField;
use pyreal_terrain::land::merge::{cell_rotation_keys, cell_x, cell_y, ground_plan};
use pyreal_terrain::land::mesh::{
    generate_landblock_with_table, sw_to_ne_cut, Direction, LandblockMesh,
};
use pyreal_terrain::land::palshift;
use pyreal_terrain::land::water::WaterType;

use crate::asset::material::NO_TEXTURE;
use crate::asset::mesh::{MeshData, Sides, SubMesh, Vertex};
use crate::asset::texture::PaletteSwap;

/// Layers one cell can lay: the ground, three terrain overlays and two road overlays.
pub const MAX_LAYERS: usize = 6;
/// The bytes of one cell record.
pub const CELL_RECORD_SIZE: u64 = 16 + 16 * MAX_LAYERS as u64;

/// [`Layer::ground`] where the layer's terrain type is not known.
pub const NO_GROUND: u32 = 0xFF;

/// One layer of a cell's ground.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layer {
    /// The ground picture's texture slot.
    pub texture: u32,
    /// The alpha map's slot, [`NO_TEXTURE`] for the bottom layer.
    pub alpha: u32,
    /// The alpha map's rotation, 0 to 3 quarter turns.
    pub rotation: u32,
    /// The ground's [`crate::asset::material::SurfaceKind`] index.
    pub kind: u32,
    /// The terrain type it lays, [`NO_GROUND`] where none is known.
    pub ground: u32,
    /// Repeats of the picture across one cell.
    pub tiling: f32,
}

/// A cell's ground, bottom layer first.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CellRecord {
    pub layers: Vec<Layer>,
    pub water: bool,
    /// The cell volumes over this cell that cut the ground away: a range of the cut lists.
    pub cut_first: u32,
    pub cut_count: u32,
}

impl CellRecord {
    pub fn write(&self, out: &mut Vec<u8>) {
        let n = u32::try_from(self.layers.len().min(MAX_LAYERS)).unwrap_or(0);
        for v in [n, u32::from(self.water), self.cut_first, self.cut_count] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for k in 0..MAX_LAYERS {
            let l = self.layers.get(k).copied().unwrap_or(Layer {
                texture: 0,
                alpha: NO_TEXTURE,
                rotation: 0,
                kind: 0,
                ground: NO_GROUND,
                tiling: 1.0,
            });
            for v in [
                l.texture,
                l.alpha,
                l.rotation | (l.kind << 8) | (l.ground.min(NO_GROUND) << 16),
                l.tiling.to_bits(),
            ] {
                out.extend_from_slice(&v.to_le_bytes());
            }
        }
    }
}

/// Where the ground's pictures come from: texture slots for the terrain types, the alpha maps
/// and the palette-shifted pictures.
pub trait GroundTextures {
    /// A terrain type's picture: its slot, its repeats across a cell (negative: metres a
    /// repeat covers, laid on the world's axes) and its kind's index.
    fn ground(&mut self, terrain_type: u32) -> Option<(u32, f32, u32)>;
    /// An alpha map's slot.
    fn alpha(&mut self, id: DataId) -> Option<u32>;
    /// A palette-shifted picture's slot, and the kind of terrain type `kind_of` names.
    fn shifted(&mut self, texture: DataId, swap: PaletteSwap, kind_of: u32) -> Option<(u32, u32)>;
    /// The palette a picture names for itself.
    fn own_palette(&mut self, texture: DataId) -> Option<DataId>;
}

/// One block of ground, ready for the pools: block-local vertices and its cells' records, the
/// cell records numbered from `first_cell`.
#[derive(Debug, Clone, PartialEq)]
pub struct GroundBlock {
    pub mesh: MeshData,
    pub cells: Vec<CellRecord>,
    pub land: LandblockMesh,
    /// Each cell's vertices in the mesh.
    pub cell_vertices: Vec<std::ops::Range<usize>>,
}

/// Height at a world vertex `(gx, gy)` (block times eight plus vertex), for smooth normals that
/// cross block edges.
pub type Heights<'a> = &'a dyn Fn(i32, i32) -> Option<f32>;

/// Retail's smooth normal at vertex `(a, b)` of block `(bx, by)`'s `land`, from `heights` across
/// its edges.
fn retail_normal(
    land: &LandblockMesh,
    heights: Heights<'_>,
    (bx, by): (i32, i32),
    (a, b): (usize, usize),
) -> [f32; 3] {
    let svc = usize::from(land.side_vertex_count);
    // LINT-OK: vertex indices within one block's 9x9 grid.
    let last = i32::from(land.side_cell_count);
    // The dats' cells one of the block's covers a side.
    let step = 8 / last.max(1);
    let (gx, gy) = (
        bx * 8 + i32::try_from(a).unwrap_or(0) * step,
        by * 8 + i32::try_from(b).unwrap_or(0) * step,
    );
    let h = |dx: i32, dy: i32| {
        heights(gx + dx * step, gy + dy * step).unwrap_or_else(|| {
            let (x, y) = (
                usize::try_from((i32::try_from(a).unwrap_or(0) + dx).clamp(0, last)).unwrap_or(0),
                usize::try_from((i32::try_from(b).unwrap_or(0) + dy).clamp(0, last)).unwrap_or(0),
            );
            land.vertices[x * svc + y].z
        })
    };
    #[allow(clippy::cast_precision_loss)]
    let across = 2.0 * CELL_SIZE * step as f32;
    let nx = (h(-1, 0) - h(1, 0)) / across;
    let ny = (h(0, -1) - h(0, 1)) / across;
    let len = (nx * nx + ny * ny + 1.0).sqrt();
    [nx / len, ny / len, 1.0 / len]
}

/// One block's ground with Landscape Smoothing: its offset, the quads each cell and its edges are
/// drawn with, and the offset those triangles lay.
#[derive(Debug, Clone)]
pub struct DrawnGround {
    field: std::sync::Arc<BlockField>,
    block: (i32, i32),
    /// Each cell's quads a side and its edges' vertices (south, north, west, east), as
    /// [`build_block`] walks the cells.
    levels: Vec<(usize, [EdgeSet; 4])>,
    /// The offset the drawn triangles lay at the full mesh's vertices, [`crate::drawn::BLOCK_SIDE`]
    /// a side, row by row from the south ([`crate::land::BlockLand::drawn`]).
    pub offsets: Vec<f32>,
}

impl DrawnGround {
    /// Block `(bx, by)`'s drawn ground from its record `lb` and offset `field`, `heights` giving
    /// retail's across its edges.
    #[must_use]
    pub fn new(
        lb: &CellLandblock,
        region: &Region,
        table: &[f32; 256],
        (bx, by): (i32, i32),
        heights: Heights<'_>,
        field: std::sync::Arc<BlockField>,
    ) -> Self {
        use crate::drawn::{BLOCK_SIDE, SUB};
        let land =
            generate_landblock_with_table(lb, region, table, bx, by, 1, Direction::InViewerBlock);
        let side = usize::from(land.side_cell_count);
        let mut fines = Vec::with_capacity(side * side);
        for i in 0..side {
            for j in 0..side {
                let c = CellFrame::new(&land, heights, (bx, by), &field, (i, j));
                let fine = (0..=SUB)
                    .flat_map(|v| (0..=SUB).map(move |u| (u, v)))
                    .map(|uv| c.at(uv))
                    .collect();
                fines.push((fine, c.sw_to_ne));
            }
        }
        let levels = cell_levels(&fines, side);
        let mut offsets = vec![0.0; BLOCK_SIDE * BLOCK_SIDE];
        for (n, ((fine, sw_to_ne), &(level, edges))) in fines.iter().zip(&levels).enumerate() {
            // Each full vertex at the height the cell's triangles lay over it.
            let (i, j) = (n / side, n % side);
            lay(fine, (level, edges, *sw_to_ne), |k, z, _| {
                let (u, v) = (k % (SUB + 1), k / (SUB + 1));
                offsets[(j * SUB + v) * BLOCK_SIDE + i * SUB + u] = z - fine[k].base;
                true
            });
        }
        Self {
            field,
            block: (bx, by),
            levels,
            offsets,
        }
    }

    /// The offset its triangles lay at block-local `(x, y)` metres, from [`Self::offsets`] as
    /// the full mesh's triangles lay them.
    #[must_use]
    pub fn offset_at(&self, x: f32, y: f32) -> f32 {
        use crate::drawn::{BLOCK_SIDE, STEP, SUB};
        #[allow(clippy::cast_precision_loss)]
        let last = (BLOCK_SIDE - 2) as f32;
        let q = glam::Vec2::new(x, y) / STEP;
        let c = q.floor().clamp(glam::Vec2::ZERO, glam::Vec2::splat(last));
        // LINT-OK: clamped to the block's quads.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let (i, j) = (c.x as usize, c.y as usize);
        let cut = sw_to_ne_cut(
            self.block.0 * 8 + i32::try_from(i / SUB).unwrap_or(0),
            self.block.1 * 8 + i32::try_from(j / SUB).unwrap_or(0),
        );
        let d = |di: usize, dj: usize| self.offsets[(j + dj) * BLOCK_SIDE + i + di];
        let f = (q - c).clamp(glam::Vec2::ZERO, glam::Vec2::ONE);
        crate::land::on_triangles(cut, [d(0, 0), d(1, 0), d(0, 1), d(1, 1)], f)
    }
}

/// Builds one block's ground at full detail: retail's triangles, or with `drawn` (Landscape
/// Smoothing) its cells as [`DrawnGround`] lays them.
#[allow(clippy::too_many_arguments)]
pub fn build_block(
    lb: &CellLandblock,
    region: &Region,
    table: &[f32; 256],
    bx: i32,
    by: i32,
    heights: Heights<'_>,
    first_cell: u32,
    textures: &mut dyn GroundTextures,
    drawn: Option<&DrawnGround>,
) -> GroundBlock {
    build_ring_block(
        lb,
        region,
        table,
        bx,
        by,
        heights,
        first_cell,
        textures,
        drawn,
        FULL_DETAIL,
    )
}

/// How retail lays a block: its detail divisor and the side it is stitched to a coarser ring on.
pub type Ring = (u8, Direction);
/// The block at its full 8 by 8 cells.
pub const FULL_DETAIL: Ring = (1, Direction::InViewerBlock);

/// [`build_block`] as retail lays it on detail ring `ring`; `drawn` is a full block's alone.
#[allow(clippy::too_many_arguments)]
pub fn build_ring_block(
    lb: &CellLandblock,
    region: &Region,
    table: &[f32; 256],
    bx: i32,
    by: i32,
    heights: Heights<'_>,
    first_cell: u32,
    textures: &mut dyn GroundTextures,
    drawn: Option<&DrawnGround>,
    ring: Ring,
) -> GroundBlock {
    let land = generate_landblock_with_table(lb, region, table, bx, by, ring.0, ring.1);
    let side = usize::from(land.side_cell_count);
    let svc = usize::from(land.side_vertex_count);
    let mut mesh = MeshData::default();
    let mut cells = Vec::with_capacity(side * side);
    let mut cell_vertices = Vec::with_capacity(side * side);
    for i in 0..side {
        for j in 0..side {
            let n = i * side + j;
            let cell = first_cell + u32::try_from(n).unwrap_or(0);
            let first = mesh.vertices.len();
            if let Some((d, &(level, edges))) = drawn.and_then(|d| Some((d, d.levels.get(n)?))) {
                let frame = CellFrame::new(&land, heights, (bx, by), &d.field, (i, j));
                emit_cell(&mut mesh, &frame, level, edges, cell);
            } else {
                let (p0, p1) = land.cell_polygons(i, j);
                for p in [p0, p1] {
                    for k in 0..3 {
                        let vi = p.v[k] as usize;
                        let pos = land.vertices[vi];
                        let uv = LAND_UVS[usize::from(p.uv_indices[k])];
                        mesh.indices
                            .push(u32::try_from(mesh.vertices.len()).unwrap_or(0));
                        mesh.vertices.push(Vertex {
                            position: [pos.x, pos.y, pos.z],
                            normal: retail_normal(&land, heights, (bx, by), (vi / svc, vi % svc)),
                            uv,
                            extra: [cell, 0],
                        });
                    }
                }
            }
            cell_vertices.push(first..mesh.vertices.len());
            let mut record = cell_record(lb, region, &land, i, j, textures);
            record.water = land.cell_water.get(n) == Some(&WaterType::EntirelyWater);
            cells.push(record);
        }
    }
    mesh.submeshes.push(SubMesh {
        surface_index: 0,
        surface: None,
        sides: Sides::One,
        first_index: 0,
        index_count: u32::try_from(mesh.indices.len()).unwrap_or(0),
    });
    mesh.fit_bounds();
    GroundBlock {
        mesh,
        cells,
        land,
        cell_vertices,
    }
}

/// One corner of a cell: retail's height, its smooth normal and its picture's coordinates.
type Corner = (f32, [f32; 3], [f32; 2]);

/// One vertex of a cell's full drawn mesh.
#[derive(Debug, Clone, Copy)]
struct Fine {
    /// Its height: retail's and the offset.
    z: f32,
    /// Retail's height under it.
    base: f32,
    /// How much of the offset the pins leave there.
    w: f32,
    n: glam::Vec3,
    uv: [f32; 2],
}

/// Quads a side a cell of the drawn ground can be meshed with, coarsest first; each divides
/// [`crate::drawn::SUB`].
pub const LEVELS: [usize; 6] = [1, 2, 3, 4, 6, 12];
/// How far a coarser cell's heights may stray from the full mesh's clear of the pins, metres.
pub const STRAY_HEIGHT: f32 = 0.04;
/// How far it may stray where a pin holds the ground at retail's, metres.
pub const STRAY_PINNED: f32 = 0.005;
/// The cosine of the most a coarser cell's normals may turn from the full mesh's: 1.5 degrees.
const STRAY_NORMAL: f32 = 0.999_657_3;

/// What one cell of a block's drawn ground is worked out from.
struct CellFrame<'a> {
    field: &'a BlockField,
    land: &'a LandblockMesh,
    block: (i32, i32),
    cell: (usize, usize),
    corners: [Corner; 4],
    sw_to_ne: bool,
}

impl<'a> CellFrame<'a> {
    fn new(
        land: &'a LandblockMesh,
        heights: Heights<'_>,
        block: (i32, i32),
        field: &'a BlockField,
        (i, j): (usize, usize),
    ) -> Self {
        let svc = usize::from(land.side_vertex_count);
        let (p0, p1) = land.cell_polygons(i, j);
        let corner = |di: usize, dj: usize| {
            let vi = (i + di) * svc + j + dj;
            let uv = [p0, p1]
                .iter()
                .flat_map(|p| (0..3).map(move |k| (p.v[k] as usize, p.uv_indices[k])))
                .find(|(v, _)| *v == vi)
                .map_or([0.0, 0.0], |(_, u)| LAND_UVS[usize::from(u)]);
            let n = retail_normal(land, heights, block, (i + di, j + dj));
            (land.vertices[vi].z, n, uv)
        };
        let has = |p: &pyreal_terrain::land::mesh::LandPolygon, vi: usize| {
            p.v.iter().any(|v| *v as usize == vi)
        };
        let (sw, ne) = (i * svc + j, (i + 1) * svc + j + 1);
        Self {
            field,
            land,
            block,
            cell: (i, j),
            corners: [corner(0, 0), corner(1, 0), corner(0, 1), corner(1, 1)],
            sw_to_ne: [p0, p1].iter().any(|p| has(p, sw) && has(p, ne)),
        }
    }

    /// Retail's height at block-local metre `(x, y)`, 0 to 192 each.
    fn retail(&self, x: usize, y: usize) -> f32 {
        let svc = usize::from(self.land.side_vertex_count);
        let own = |a: usize, b: usize| self.land.vertices[a * svc + b].z;
        let (ci, cj) = ((x / 24).min(7), (y / 24).min(7));
        #[allow(clippy::cast_precision_loss)]
        let f = glam::Vec2::new((x - ci * 24) as f32, (y - cj * 24) as f32) / CELL_SIZE;
        let (bx, by) = self.block;
        let (gx, gy) = (
            bx * 8 + i32::try_from(ci).unwrap_or(0),
            by * 8 + i32::try_from(cj).unwrap_or(0),
        );
        crate::land::on_triangles(
            sw_to_ne_cut(gx, gy),
            [
                own(ci, cj),
                own(ci + 1, cj),
                own(ci, cj + 1),
                own(ci + 1, cj + 1),
            ],
            f,
        )
    }

    /// The full mesh's vertex `(u, v)` of the cell, [`crate::drawn::SUB`] quads a side: its quads
    /// cut as retail cuts the cell, so a vertex at no offset lies on retail's triangle. Its normal
    /// is the drawn surface's where the offset is free and retail's smooth one where it is pinned.
    fn at(&self, (u, v): (usize, usize)) -> Fine {
        use crate::drawn::SUB;
        let [c00, c10, c01, c11] = self.corners;
        let tri = |a: f32, b: f32, c: f32, d: f32, f: glam::Vec2| {
            crate::land::on_triangles(self.sw_to_ne, [a, b, c, d], f)
        };
        let drawn =
            |x: usize, y: usize| self.retail(x, y) + crate::drawn::at_sample(self.field, x, y).0;
        let step = 24 / SUB;
        let (i, j) = self.cell;
        #[allow(clippy::cast_precision_loss)]
        let f = glam::Vec2::new(u as f32, v as f32) / SUB as f32;
        let (x, y) = (i * 24 + u * step, j * 24 + v * step);
        let (offset, weight) = crate::drawn::at_sample(self.field, x, y);
        let base = tri(c00.0, c10.0, c01.0, c11.0, f);
        let smooth = glam::Vec3::from_array(std::array::from_fn(|k| {
            tri(c00.1[k], c10.1[k], c01.1[k], c11.1[k], f)
        }))
        .normalize_or(glam::Vec3::Z);
        let (xa, xb, ya, yb) = (
            x.saturating_sub(1),
            (x + 1).min(192),
            y.saturating_sub(1),
            (y + 1).min(192),
        );
        #[allow(clippy::cast_precision_loss)]
        let slope = glam::Vec2::new(
            (drawn(xb, y) - drawn(xa, y)) / (xb - xa) as f32,
            (drawn(x, yb) - drawn(x, ya)) / (yb - ya) as f32,
        );
        let own_normal = slope.extend(-1.0).normalize() * -1.0;
        Fine {
            z: base + offset,
            base,
            w: weight,
            n: smooth.lerp(own_normal, weight).normalize_or(glam::Vec3::Z),
            uv: [
                tri(c00.2[0], c10.2[0], c01.2[0], c11.2[0], f),
                tri(c00.2[1], c10.2[1], c01.2[1], c11.2[1], f),
            ],
        }
    }
}

/// How far a coarser cell may stray from the full mesh where the pins leave `w` of the offset.
fn stray(w: f32) -> f32 {
    if w > 0.0 {
        STRAY_HEIGHT
    } else {
        STRAY_PINNED
    }
}

/// The full vertices kept along one edge of a cell, bit `t` for the one `t` full quads from its
/// south or west end; both ends always.
pub type EdgeSet = u16;

/// The vertices a cell drawn `n` quads a side has along each edge.
#[must_use]
pub fn grid_set(n: usize) -> EdgeSet {
    use crate::drawn::SUB;
    (0..=SUB)
        .step_by(SUB / n.max(1))
        .fold(1 | 1 << SUB, |m, t| m | 1 << t)
}

/// Each vertex of a full cell `fine` with the height and normal its triangles ([`cell_triangles`]
/// of `drawn`) lay there, handed to `each` until it says stop; whether it never did.
fn lay(
    fine: &[Fine],
    (n, edges, sw_to_ne): (usize, [EdgeSet; 4], bool),
    mut each: impl FnMut(usize, f32, glam::Vec3) -> bool,
) -> bool {
    use crate::drawn::SUB;
    let at = |(u, v): (usize, usize)| {
        #[allow(clippy::cast_precision_loss)]
        glam::Vec2::new(u as f32, v as f32)
    };
    for [p, q, r] in cell_triangles(n, edges, sw_to_ne) {
        let (pq, pr) = (at(q) - at(p), at(r) - at(p));
        let twice = pq.perp_dot(pr);
        if twice <= 0.0 {
            continue;
        }
        let [fp, fq, fr] = [p, q, r].map(|(u, v)| fine[v * (SUB + 1) + u]);
        for v in p.1.min(q.1).min(r.1)..=p.1.max(q.1).max(r.1) {
            for u in p.0.min(q.0).min(r.0)..=p.0.max(q.0).max(r.0) {
                let x = at((u, v)) - at(p);
                let (wq, wr) = (x.perp_dot(pr) / twice, pq.perp_dot(x) / twice);
                if wq < -1e-4 || wr < -1e-4 || wq + wr > 1.0 + 1e-4 {
                    continue;
                }
                let z = fp.z + wq * (fq.z - fp.z) + wr * (fr.z - fp.z);
                let normal =
                    (fp.n + wq * (fq.n - fp.n) + wr * (fr.n - fp.n)).normalize_or(glam::Vec3::Z);
                if !each(v * (SUB + 1) + u, z, normal) {
                    return false;
                }
            }
        }
    }
    true
}

/// Whether a full cell `fine` drawn as `drawn` says ([`lay`]) keeps within the strays of it.
fn fits(fine: &[Fine], drawn: (usize, [EdgeSet; 4], bool)) -> bool {
    lay(fine, drawn, |k, z, normal| {
        let p = fine[k];
        (z - p.z).abs() <= stray(p.w) && normal.dot(p.n) >= STRAY_NORMAL
    })
}

/// The coarsest level a block-border edge's full vertices `line` keep within the strays at, by
/// their heights alone, which the next block works out alike.
fn border_level(line: &[Fine]) -> usize {
    use crate::drawn::SUB;
    let fits = |n: usize| {
        let s = SUB / n;
        (0..=SUB).filter(|t| t % s != 0).all(|t| {
            let q = (t / s).min(n - 1);
            #[allow(clippy::cast_precision_loss)]
            let f = (t - q * s) as f32 / s as f32;
            let (a, b, p) = (line[q * s], line[q * s + s], line[t]);
            (a.z + (b.z - a.z) * f - p.z).abs() <= stray(p.w)
        })
    };
    LEVELS.into_iter().find(|&n| fits(n)).unwrap_or(SUB)
}

/// Each cell's level and its edges' vertices (south, north, west, east) from the full cells
/// `fines` (`side` a side, east then north within a column, as [`build_block`] walks them): the
/// coarsest that keeps within the strays. An edge inside the block keeps every vertex either cell
/// has there; one on the block's border keeps what its own heights need.
fn cell_levels(fines: &[(Vec<Fine>, bool)], side: usize) -> Vec<(usize, [EdgeSet; 4])> {
    use crate::drawn::SUB;
    if fines.len() != side * side {
        return Vec::new();
    }
    let line = |n: usize, along_x: bool, at: usize| -> Vec<Fine> {
        let f = &fines[n].0;
        (0..=SUB)
            .map(|t| {
                if along_x {
                    f[at * (SUB + 1) + t]
                } else {
                    f[t * (SUB + 1) + at]
                }
            })
            .collect()
    };
    let last = side - 1;
    let border = |n: usize, k: usize| match k {
        0 => grid_set(border_level(&line(n, true, 0))),
        1 => grid_set(border_level(&line(n, true, SUB))),
        2 => grid_set(border_level(&line(n, false, 0))),
        _ => grid_set(border_level(&line(n, false, SUB))),
    };
    let borders: Vec<[Option<EdgeSet>; 4]> = (0..side * side)
        .map(|n| {
            let (i, j) = (n / side, n % side);
            let on = [j == 0, j == last, i == 0, i == last];
            std::array::from_fn(|k| on[k].then(|| border(n, k)))
        })
        .collect();
    let edges_of = |levels: &[usize], n: usize| -> [EdgeSet; 4] {
        let (i, j) = (n / side, n % side);
        let own = grid_set(levels[n]);
        // The cell across each edge.
        let across = [
            j.checked_sub(1).map(|j| i * side + j),
            (j < last).then(|| i * side + j + 1),
            i.checked_sub(1).map(|i| i * side + j),
            (i < last).then(|| (i + 1) * side + j),
        ];
        std::array::from_fn(|k| {
            borders[n][k].unwrap_or_else(|| own | across[k].map_or(0, |m| grid_set(levels[m])))
        })
    };
    // Each cell's own need, then finer until its triangles with its neighbours' vertices fit.
    let mut levels: Vec<usize> = fines
        .iter()
        .map(|(f, cut)| {
            LEVELS
                .into_iter()
                .find(|&n| fits(f, (n, [grid_set(n); 4], *cut)))
                .unwrap_or(SUB)
        })
        .collect();
    loop {
        let mut changed = false;
        for n in 0..side * side {
            let (f, cut) = &fines[n];
            while levels[n] < SUB && !fits(f, (levels[n], edges_of(&levels, n), *cut)) {
                levels[n] = LEVELS.into_iter().find(|&l| l > levels[n]).unwrap_or(SUB);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    (0..side * side)
        .map(|n| (levels[n], edges_of(&levels, n)))
        .collect()
}

/// The triangles of a cell drawn `n` quads a side whose edges (south, north, west, east) keep the
/// vertices `edges`: its quads cut as `sw_to_ne` says, a quad corner on an edge that does not
/// keep it moved along the edge to the nearest one kept, and a triangle along an edge fanned to
/// the kept vertices between its corners. Corners in full quads from the cell's south-west,
/// counter-clockwise from above; none has two alike.
#[must_use]
pub fn cell_triangles(n: usize, edges: [EdgeSet; 4], sw_to_ne: bool) -> Vec<[(usize, usize); 3]> {
    use crate::drawn::SUB;
    let s = SUB / n.max(1);
    let snap = |t: usize, set: EdgeSet| {
        let kept = |d: usize| set & (1 << d) != 0;
        (0..=SUB)
            .flat_map(|d| [t.checked_sub(d), Some(t + d)])
            .flatten()
            .filter(|&c| c <= SUB && kept(c))
            // Ties go towards the nearer end of the edge.
            .min_by_key(|&c| (c.abs_diff(t), if 2 * t <= SUB { c } else { SUB - c }))
            .unwrap_or(t)
    };
    let [south, north, west, east] = edges;
    let keep = |a: usize, b: usize| {
        let (u, v) = (a * s, b * s);
        if v == 0 {
            (snap(u, south), 0)
        } else if v == SUB {
            (snap(u, north), SUB)
        } else if u == 0 {
            (0, snap(v, west))
        } else if u == SUB {
            (SUB, snap(v, east))
        } else {
            (u, v)
        }
    };
    // The edge a full vertex lies on, and how far along it.
    let side_of = |(u, v): (usize, usize)| -> [Option<usize>; 4] {
        [
            (v == 0).then_some(u),
            (v == SUB).then_some(u),
            (u == 0).then_some(v),
            (u == SUB).then_some(v),
        ]
    };
    let at = |k: usize, t: usize| match k {
        0 => (t, 0),
        1 => (t, SUB),
        2 => (0, t),
        _ => (SUB, t),
    };
    let mut out = Vec::with_capacity(2 * n * n);
    let mut todo = Vec::new();
    for b in 0..n {
        for a in 0..n {
            let (p, q, r, t) = (
                keep(a, b),
                keep(a + 1, b),
                keep(a, b + 1),
                keep(a + 1, b + 1),
            );
            if sw_to_ne {
                todo.extend([[p, q, t], [p, t, r]]);
            } else {
                todo.extend([[p, q, r], [t, r, q]]);
            }
        }
    }
    while let Some(tri) = todo.pop() {
        if tri[0] == tri[1] || tri[1] == tri[2] || tri[0] == tri[2] {
            continue;
        }
        // A kept vertex inside one of its sides along an edge splits it there.
        let split = (0..3).find_map(|e| {
            let (p, q) = (tri[e], tri[(e + 1) % 3]);
            let (sp, sq) = (side_of(p), side_of(q));
            (0..4).find_map(|k| {
                let (tp, tq) = (sp[k]?, sq[k]?);
                let (lo, hi) = (tp.min(tq), tp.max(tq));
                ((lo + 1)..hi)
                    .find(|&m| edges[k] & (1 << m) != 0)
                    .map(|m| (e, at(k, m)))
            })
        });
        match split {
            Some((e, m)) => {
                let (p, q, r) = (tri[e], tri[(e + 1) % 3], tri[(e + 2) % 3]);
                todo.push([p, m, r]);
                todo.push([m, q, r]);
            }
            None => out.push(tri),
        }
    }
    out
}

/// Cell `frame` drawn `level` quads a side with `edges` ([`cell_triangles`]).
fn emit_cell(
    mesh: &mut MeshData,
    frame: &CellFrame<'_>,
    level: usize,
    edges: [EdgeSet; 4],
    cell: u32,
) {
    use crate::drawn::{STEP, SUB};
    let (i, j) = frame.cell;
    let mut index = vec![u32::MAX; (SUB + 1) * (SUB + 1)];
    for t in cell_triangles(level, edges, frame.sw_to_ne) {
        for (u, v) in t {
            let k = v * (SUB + 1) + u;
            if index[k] == u32::MAX {
                index[k] = u32::try_from(mesh.vertices.len()).unwrap_or(0);
                let f = frame.at((u, v));
                #[allow(clippy::cast_precision_loss)]
                mesh.vertices.push(Vertex {
                    position: [
                        (i * 24) as f32 + u as f32 * STEP,
                        (j * 24) as f32 + v as f32 * STEP,
                        f.z,
                    ],
                    normal: f.n.to_array(),
                    uv: f.uv,
                    extra: [cell, 0],
                });
            }
            mesh.indices.push(index[k]);
        }
    }
}

/// The layers of cell `(i, j)`.
fn cell_record(
    lb: &CellLandblock,
    region: &Region,
    land: &LandblockMesh,
    i: usize,
    j: usize,
    textures: &mut dyn GroundTextures,
) -> CellRecord {
    let side = usize::from(land.side_cell_count);
    let mut record = CellRecord::default();
    if let Some(tm) = &region.land_surf.tex_merge {
        let (key, _) = land.cell_keys[i * side + j];
        let plan = ground_plan(tm, key);
        if let Some((ground, (texture, tiling, kind))) =
            plan.base.and_then(|t| textures.ground(t).map(|g| (t, g)))
        {
            record.layers.push(Layer {
                texture,
                alpha: NO_TEXTURE,
                rotation: 0,
                kind,
                ground,
                tiling,
            });
        }
        for o in &plan.overlays {
            let (Some((texture, tiling, kind)), Some(alpha)) = (
                o.ground.and_then(|t| textures.ground(t)),
                textures.alpha(o.alpha),
            ) else {
                continue;
            };
            record.layers.push(Layer {
                texture,
                alpha,
                rotation: u32::try_from(o.rotation.index()).unwrap_or(0),
                kind,
                ground: o.ground.unwrap_or(NO_GROUND),
                tiling,
            });
        }
    } else if let Some(ps) = &region.land_surf.pal_shift {
        let (keys, _) = cell_rotation_keys(lb, region, side, i, j);
        let choice = palshift::select(ps, &keys, cell_x(lb, i), cell_y(lb, j));
        if let Some(t) = ps.textures.get(choice.texture) {
            let ranges = palshift::sub_palettes(ps, &choice);
            if let Some(base) = textures.own_palette(t.tex_gid) {
                let corner = keys[0].corner_types()[0];
                let swap = PaletteSwap {
                    base,
                    ranges,
                    wire: false,
                };
                if let Some((texture, kind)) = textures.shifted(t.tex_gid, swap, corner) {
                    record.layers.push(Layer {
                        texture,
                        alpha: NO_TEXTURE,
                        rotation: 0,
                        kind,
                        ground: corner,
                        tiling: 1.0,
                    });
                }
            }
        }
    }
    record
}

/// The fewest repeats of a dat ground picture across a cell: the older eras' 128-texel 3D-card
/// pictures are drawn as densely as end of retail's, which all repeat twice.
pub const LEAST_GROUND_REPEATS: u32 = 2;

/// A dat picture's repeats across a cell as the layer records them.
#[must_use]
pub fn tiling_f32(t: u32) -> f32 {
    f32::from(u16::try_from(t.max(1)).unwrap_or(1))
}
