//! The land's areas: the parts of the outdoors a body can walk between, read off the terrain's own
//! triangles the way the region search reads them.
//!
//! A triangle is walked on when it is flat enough to stand on ([`FLOOR_Z`]) and not in a landblock
//! that is all water (with wading refused, not in a land cell that is all water either). Two
//! triangles sharing an edge are joined; a run of joined triangles is an area. Cliffs and the sea
//! part them: the top of a plateau closed by cliffs, or an island, is an area of its own.
//!
//! An area of fewer than [`LEAST_AREA`] triangles is a pocket, not an area: a ledge on a hillside or
//! a hollow among steep slopes. A place in a pocket, or on a triangle too steep or too wet to walk,
//! is taken to be in the nearest area round it, so pockets never part the land round them. A small
//! area (fewer than [`LEAST_WIDE`]) is as closed to a walk from outside as a large one, but a body
//! standing on one with no other way off may still go down its side ([`LandAreas::off_small`]).
//!
//! The terrain alone decides: buildings, walls, bridges and stairs are not counted. A town wall
//! parts nothing here, and a stair or ramp up a cliff joins nothing.
//!
//! A drop down a cliff is walked one way in the world (the body slides down); areas count no way
//! down, so a walk off a plateau is not planned either.

use std::sync::Arc;

use pyreal_physics::globals::FLOOR_Z;
use pyreal_physics::land::{split_hash, LandblockCollision, WaterType};
use pyreal_primitives::{LandblockId, Position};

/// The fewest triangles an area has; a run of fewer is a pocket. Two land cells a side. The small
/// plateau of Timaru has 51. Of the End of Retail land's runs of 8 to 127 with anything placed on
/// them (54), a route round the statics from the land outside reaches none.
pub const LEAST_AREA: u32 = 8;

/// The fewest triangles of an area that is not small. About 36 000 square metres, a square 190
/// metres a side: the top of the Crystalline Crag is many times this.
pub const LEAST_WIDE: u32 = 128;

/// How far round a place on no area's triangle its area is looked for, in land cells.
const NEAREST_CELLS: i32 = 6;

/// Landblocks on a side of the world.
const BLOCKS: usize = 255;

/// Land cells on a side of a landblock.
pub(crate) const CELLS: usize = 8;

/// Triangles in a landblock.
pub(crate) const TRIANGLES: usize = 2 * CELLS * CELLS;

/// A land cell's side, metres.
pub(crate) const CELL_LENGTH: f32 = 24.0;

/// A landblock's side, metres.
const BLOCK_LENGTH: f32 = 192.0;

/// No label, or no area.
const NONE: u32 = u32::MAX;

/// No label in a landblock's own labels.
const NO_LABEL: u8 = u8::MAX;

/// The areas of one landblock's triangles.
#[derive(Debug, Clone, PartialEq, Eq)]
enum BlockAreas {
    /// None: not in the data, all water, or all pockets and steep ground.
    Empty,
    /// Every triangle in one area.
    One(u32),
    /// Each triangle's area, by `2 * (8 * x + y) + which`, [`NONE`] for none.
    Many(Box<[u32; TRIANGLES]>),
}

/// The land's areas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LandAreas {
    blocks: Vec<BlockAreas>,
    /// Each area's triangles.
    sizes: Vec<u32>,
}

/// The triangle of a land cell that owns one of its edges: south and north are always the first
/// and second; west and east follow the diagonal.
pub(crate) const fn edge_owner(split: bool, edge: Edge) -> usize {
    match edge {
        Edge::South => 0,
        Edge::North => 1,
        Edge::West => {
            if split {
                1
            } else {
                0
            }
        }
        Edge::East => {
            if split {
                0
            } else {
                1
            }
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum Edge {
    South,
    North,
    West,
    East,
}

/// The index of triangle `which` of land cell `x, y` in its landblock.
pub(crate) const fn triangle(x: usize, y: usize, which: usize) -> usize {
    2 * (CELLS * x + y) + which
}

/// Which of a landblock's triangles are walked on, and its land cells' diagonals (`8 * x + y`);
/// `None` for a landblock not laid out in 8 by 8 cells.
pub(crate) fn walked(
    block: &LandblockCollision,
    wade: bool,
) -> Option<([bool; TRIANGLES], [bool; CELLS * CELLS])> {
    if block.side_polygon_count as usize != CELLS || block.polygons.len() != TRIANGLES {
        return None;
    }
    let all_water = block.water_type == WaterType::EntirelyWater;
    let mut walked = [false; TRIANGLES];
    for cx in 0..CELLS {
        for cy in 0..CELLS {
            let wet =
                !wade && block.cell_water.get(CELLS * cx + cy) == Some(&WaterType::EntirelyWater);
            for which in 0..2 {
                let t = triangle(cx, cy, which);
                walked[t] = !all_water && !wet && block.polygons[t].plane.normal.z >= FLOOR_Z;
            }
        }
    }
    let mut split = [false; CELLS * CELLS];
    for (k, s) in split.iter_mut().enumerate() {
        *s = block.split.get(k).copied().unwrap_or(false);
    }
    Some((walked, split))
}

/// Union-find over labels.
fn find(parent: &mut [u32], mut a: u32) -> u32 {
    while parent[a as usize] != a {
        let up = parent[parent[a as usize] as usize];
        parent[a as usize] = up;
        a = up;
    }
    a
}

fn union(parent: &mut [u32], a: u32, b: u32) {
    let (a, b) = (find(parent, a), find(parent, b));
    if a != b {
        let (lo, hi) = (a.min(b), a.max(b));
        parent[hi as usize] = lo;
    }
}

/// One landblock's triangles labelled: which triangles a walk joins within it, and its diagonals.
#[derive(Debug, Clone)]
struct Labelled {
    /// Each triangle's label within the block, [`NO_LABEL`] for one not walked on.
    labels: [u8; TRIANGLES],
    /// The block's first label among all blocks'.
    base: u32,
    /// Its land cells' diagonals, `8 * x + y`.
    split: [bool; CELLS * CELLS],
}

impl Labelled {
    fn global(&self, t: usize) -> u32 {
        match self.labels[t] {
            NO_LABEL => NONE,
            l => self.base + u32::from(l),
        }
    }
}

/// The land's areas worked out a landblock at a time, so the work can be spread out.
#[derive(Debug)]
pub struct LandAreaBuild {
    wade: bool,
    /// The next landblock to read, `x * 255 + y`.
    next: usize,
    /// Each landblock's labels, once read.
    blocks: Vec<Option<Box<Labelled>>>,
    /// The parent of each label; a root is its own.
    parent: Vec<u32>,
    /// Each label's triangles.
    counts: Vec<u32>,
}

impl LandAreaBuild {
    /// A build that reads every landblock of the world. With `wade` refused, a land cell that is
    /// all water is not walked on either.
    #[must_use]
    pub fn new(wade: bool) -> Self {
        Self {
            wade,
            next: 0,
            blocks: vec![None; BLOCKS * BLOCKS],
            parent: Vec::new(),
            counts: Vec::new(),
        }
    }

    /// How many landblocks are still to read.
    #[must_use]
    pub const fn left(&self) -> usize {
        BLOCKS * BLOCKS - self.next
    }

    /// Read up to `count` more landblocks from `land`; the areas once every one is read.
    pub fn advance(
        &mut self,
        land: &mut dyn FnMut(LandblockId) -> Option<Arc<LandblockCollision>>,
        count: usize,
    ) -> Option<LandAreas> {
        let end = self.next.saturating_add(count).min(BLOCKS * BLOCKS);
        while self.next < end {
            let (x, y) = (self.next / BLOCKS, self.next % BLOCKS);
            #[allow(clippy::cast_possible_truncation)]
            let id = LandblockId::new(x as u8, y as u8);
            if let Some(block) = land(id) {
                self.read(x, y, &block);
            }
            self.next += 1;
        }
        (self.next == BLOCKS * BLOCKS).then(|| self.finish())
    }

    /// Label one landblock's triangles and join them to its west and south neighbours'.
    fn read(&mut self, x: usize, y: usize, block: &LandblockCollision) {
        let Some((walked, split)) = walked(block, self.wade) else {
            return;
        };
        // Within the block: the two halves of a cell, and each cell with its east and north ones.
        #[allow(clippy::cast_possible_truncation)]
        let mut local: Vec<u32> = (0..TRIANGLES as u32).collect();
        for cx in 0..CELLS {
            for cy in 0..CELLS {
                let s = split[CELLS * cx + cy];
                let mut join = |a: usize, b: usize| {
                    if walked[a] && walked[b] {
                        #[allow(clippy::cast_possible_truncation)]
                        union(&mut local, a as u32, b as u32);
                    }
                };
                join(triangle(cx, cy, 0), triangle(cx, cy, 1));
                if cx + 1 < CELLS {
                    let east = split[CELLS * (cx + 1) + cy];
                    join(
                        triangle(cx, cy, edge_owner(s, Edge::East)),
                        triangle(cx + 1, cy, edge_owner(east, Edge::West)),
                    );
                }
                if cy + 1 < CELLS {
                    join(
                        triangle(cx, cy, edge_owner(s, Edge::North)),
                        triangle(cx, cy + 1, edge_owner(false, Edge::South)),
                    );
                }
            }
        }
        #[allow(clippy::cast_possible_truncation)]
        let base = self.parent.len() as u32;
        let mut labels = [NO_LABEL; TRIANGLES];
        let mut root_label = [NO_LABEL; TRIANGLES];
        let mut n: u8 = 0;
        for t in 0..TRIANGLES {
            if !walked[t] {
                continue;
            }
            #[allow(clippy::cast_possible_truncation)]
            let r = find(&mut local, t as u32) as usize;
            if root_label[r] == NO_LABEL {
                root_label[r] = n;
                self.parent.push(base + u32::from(n));
                self.counts.push(0);
                n += 1;
            }
            labels[t] = root_label[r];
            self.counts[(base + u32::from(labels[t])) as usize] += 1;
        }
        let here = Labelled {
            labels,
            base,
            split,
        };
        // Across the block's west and south edges, to blocks already read.
        if x > 0 {
            if let Some(west) = self.blocks[(x - 1) * BLOCKS + y].as_deref() {
                for cy in 0..CELLS {
                    let a = here.global(triangle(0, cy, edge_owner(here.split[cy], Edge::West)));
                    let b = west.global(triangle(
                        CELLS - 1,
                        cy,
                        edge_owner(west.split[CELLS * (CELLS - 1) + cy], Edge::East),
                    ));
                    if a != NONE && b != NONE {
                        union(&mut self.parent, a, b);
                    }
                }
            }
        }
        if y > 0 {
            if let Some(south) = self.blocks[x * BLOCKS + y - 1].as_deref() {
                for cx in 0..CELLS {
                    let a = here.global(triangle(cx, 0, edge_owner(false, Edge::South)));
                    let b = south.global(triangle(cx, CELLS - 1, edge_owner(false, Edge::North)));
                    if a != NONE && b != NONE {
                        union(&mut self.parent, a, b);
                    }
                }
            }
        }
        self.blocks[x * BLOCKS + y] = Some(Box::new(here));
    }

    /// The areas: each run of joined labels of at least [`LEAST_AREA`] triangles.
    fn finish(&mut self) -> LandAreas {
        let mut size = vec![0_u32; self.parent.len()];
        for l in 0..self.parent.len() {
            #[allow(clippy::cast_possible_truncation)]
            let r = find(&mut self.parent, l as u32) as usize;
            size[r] += self.counts[l];
        }
        let mut area_of = vec![NONE; self.parent.len()];
        let mut sizes = Vec::new();
        for (r, &s) in size.iter().enumerate() {
            if s >= LEAST_AREA {
                #[allow(clippy::cast_possible_truncation)]
                {
                    area_of[r] = sizes.len() as u32;
                }
                sizes.push(s);
            }
        }
        let blocks = self
            .blocks
            .iter()
            .map(|b| {
                let Some(b) = b.as_deref() else {
                    return BlockAreas::Empty;
                };
                let mut each = [NONE; TRIANGLES];
                for (t, a) in each.iter_mut().enumerate() {
                    let l = b.global(t);
                    if l != NONE {
                        *a = area_of[find(&mut self.parent, l) as usize];
                    }
                }
                if each.iter().all(|&a| a == NONE) {
                    BlockAreas::Empty
                } else if each.iter().all(|&a| a == each[0]) {
                    BlockAreas::One(each[0])
                } else {
                    BlockAreas::Many(Box::new(each))
                }
            })
            .collect();
        LandAreas { blocks, sizes }
    }
}

impl LandAreas {
    /// Every landblock of the world read from `land`, at once.
    pub fn build(
        land: &mut dyn FnMut(LandblockId) -> Option<Arc<LandblockCollision>>,
        wade: bool,
    ) -> Self {
        let mut build = LandAreaBuild::new(wade);
        loop {
            if let Some(done) = build.advance(land, usize::MAX) {
                return done;
            }
        }
    }

    /// How many areas there are.
    #[must_use]
    pub fn count(&self) -> usize {
        self.sizes.len()
    }

    /// How many triangles area `area` has.
    #[must_use]
    pub fn size(&self, area: u32) -> Option<u32> {
        self.sizes.get(area as usize).copied()
    }

    /// The area of triangle `which` of global land cell `gx, gy`, of at least `least` triangles.
    fn at_cell(&self, gx: i32, gy: i32, which: usize, least: u32) -> Option<u32> {
        #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
        let limit = (BLOCKS * CELLS) as i32;
        if !(0..limit).contains(&gx) || !(0..limit).contains(&gy) {
            return None;
        }
        #[allow(clippy::cast_sign_loss)]
        let (gx, gy) = (gx as usize, gy as usize);
        match &self.blocks[(gx / CELLS) * BLOCKS + gy / CELLS] {
            BlockAreas::Empty => None,
            BlockAreas::One(a) => Some(*a),
            BlockAreas::Many(each) => {
                Some(each[triangle(gx % CELLS, gy % CELLS, which)]).filter(|&a| a != NONE)
            }
        }
        .filter(|&a| self.size(a).is_some_and(|s| s >= least))
    }

    /// The area a body standing at `p` walks in: the land at its spot, or, where that is in no
    /// area (a pocket, too steep, too wet), the nearest area within a few land cells. `p` is on
    /// the land or in a building on it; `None` for a place no area is near.
    #[must_use]
    pub fn area_at(&self, p: &Position) -> Option<u32> {
        self.area_of(p, LEAST_AREA)
    }

    /// The small area `p` is in, and the nearest one that is not small, which going down its side
    /// leads to; `None` where `p` is in no small area.
    #[must_use]
    pub fn off_small(&self, p: &Position) -> Option<(u32, u32)> {
        let small = self
            .area_at(p)
            .filter(|&a| self.size(a).is_some_and(|s| s < LEAST_WIDE))?;
        Some((small, self.area_of(p, LEAST_WIDE)?))
    }

    /// [`Self::area_at`] among the areas of at least `least` triangles.
    fn area_of(&self, p: &Position, least: u32) -> Option<u32> {
        let block = p.cell.0 >> 16;
        #[allow(clippy::cast_precision_loss)]
        let (gx, gy) = (
            ((block >> 8) & 0xFF) as f32 * BLOCK_LENGTH + p.frame.origin.x,
            (block & 0xFF) as f32 * BLOCK_LENGTH + p.frame.origin.y,
        );
        let (cx, cy) = (
            pyreal_primitives::num::floor_to_i32(gx / CELL_LENGTH),
            pyreal_primitives::num::floor_to_i32(gy / CELL_LENGTH),
        );
        #[allow(clippy::cast_precision_loss)]
        let (fx, fy) = (gx / CELL_LENGTH - cx as f32, gy / CELL_LENGTH - cy as f32);
        #[allow(clippy::cast_sign_loss)]
        let split = cx >= 0 && cy >= 0 && split_hash(cx as u32, cy as u32);
        // The first triangle is the south-east half under a south-west to north-east diagonal,
        // else the south-west half.
        let which = usize::from(if split { fy > fx } else { fx + fy > 1.0 });
        if let Some(a) = self.at_cell(cx, cy, which, least) {
            return Some(a);
        }
        // The nearest triangle in an area, by its middle, ring by ring of cells outward.
        for ring in 0..=NEAREST_CELLS {
            let mut best: Option<(f32, u32)> = None;
            for dx in -ring..=ring {
                for dy in -ring..=ring {
                    if dx.abs() != ring && dy.abs() != ring {
                        continue;
                    }
                    let (x, y) = (cx + dx, cy + dy);
                    #[allow(clippy::cast_sign_loss)]
                    let s = x >= 0 && y >= 0 && split_hash(x as u32, y as u32);
                    for w in 0..2 {
                        let Some(a) = self.at_cell(x, y, w, least) else {
                            continue;
                        };
                        let (mx, my) = middle(s, w);
                        #[allow(clippy::cast_precision_loss)]
                        let (ex, ey) = (
                            (x as f32 + mx) * CELL_LENGTH - gx,
                            (y as f32 + my) * CELL_LENGTH - gy,
                        );
                        let d = ex * ex + ey * ey;
                        if best.is_none_or(|(b, _)| d < b) {
                            best = Some((d, a));
                        }
                    }
                }
            }
            if let Some((_, a)) = best {
                return Some(a);
            }
        }
        None
    }
}

/// The middle of triangle `which` of a land cell, as fractions of the cell from its south-west
/// corner.
const fn middle(split: bool, which: usize) -> (f32, f32) {
    const THIRD: f32 = 1.0 / 3.0;
    match (split, which) {
        (true, 0) => (2.0 * THIRD, THIRD),
        (true, _) => (THIRD, 2.0 * THIRD),
        (false, 0) => (THIRD, THIRD),
        (false, _) => (2.0 * THIRD, 2.0 * THIRD),
    }
}

#[cfg(test)]
#[path = "land_areas_tests.rs"]
mod tests;
