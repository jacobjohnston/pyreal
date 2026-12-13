//! Measures where the buildings and larger statics meet retail's ground and how far Landscape
//! Smoothing draws the ground away from them there: each model vertex at or just under retail's
//! ground that the drawn ground leaves above it is a gap a body can see under.
//!
//! Usage: `ground_join_survey DAT_DIR LEVEL BLOCK...` (BLOCK as 0xC98C) for every object of the
//! blocks, or `ground_join_survey DAT_DIR LEVEL --world [MIN_GAP]` for one line per object of the
//! whole world that meets the ground outside its footprint or whose worst gap passes MIN_GAP metres (default 0.15). `--world-wet` lists every object over water too. LEVEL is the
//! smoothing (1-3).
//! Each line: block, kind, index, model, origin, vertices meeting the ground outside the model's
//! footprint (joins), gap vertices, worst gap and where, over water.

use std::collections::HashMap;
use std::sync::Arc;

use glam::Vec3;
use pyreal_assets::{CellLandblock, Decode, GfxObj, LandblockInfo};
use pyreal_dat::{DbType, RetailDatStore};
use pyreal_engine::asset::object::{object_affine, object_parts};
use pyreal_engine::drawn::{footprint, small_static, Around};
use pyreal_engine::terrain::DrawnGround;
use pyreal_engine::world::Planner;
use pyreal_primitives::num::floor_to_i32;
use pyreal_primitives::DataId;
use pyreal_terrain::land::drawn::{is_water, retail_height, GroundSource};

/// How far under retail's ground a vertex may lie and still be where the model meets it, metres.
const SUNK: f32 = 1.0;
/// How far over retail's ground it may lie.
const ON: f32 = 0.1;

fn read<T: Decode>(store: &RetailDatStore, kind: DbType, id: DataId) -> Option<T> {
    let bytes = store.read_typed(kind, id).ok()?;
    T::decode_payload_in(store.era_of(id), id, &bytes).ok()
}

struct Block {
    around: Vec<((i32, i32), Option<CellLandblock>)>,
    ground: Option<Arc<DrawnGround>>,
    info: Option<LandblockInfo>,
}

struct Survey<'a> {
    store: &'a RetailDatStore,
    region: pyreal_engine::world::Region,
    table: [f32; 256],
    planner: Planner,
    blocks: HashMap<(i32, i32), Arc<Block>>,
    parts: HashMap<u32, Vec<Vec3>>,
}

impl Survey<'_> {
    fn block(&mut self, b: (i32, i32)) -> Arc<Block> {
        if let Some(k) = self.blocks.get(&b) {
            return Arc::clone(k);
        }
        let plan = self.planner.block_for(self.store, &self.region, b, false);
        let k = Arc::new(Block {
            around: plan.around,
            ground: plan.ground,
            info: plan.info,
        });
        if self.blocks.len() > 4000 {
            self.blocks.clear();
        }
        self.blocks.insert(b, Arc::clone(&k));
        k
    }

    /// A model's vertices in its own frame.
    fn vertices(&mut self, id: DataId) -> Vec<Vec3> {
        let store = self.store;
        self.parts
            .entry(id.0)
            .or_insert_with(|| {
                let mut out = Vec::new();
                for p in object_parts(store, id) {
                    if let Some(g) = read::<GfxObj>(store, DbType::GfxObj, p.gfxobj) {
                        for v in &g.vertex_array.vertices {
                            out.push(p.transform.transform_point3(Vec3::new(
                                v.position.x,
                                v.position.y,
                                v.position.z,
                            )));
                        }
                    }
                }
                out
            })
            .clone()
    }

    /// Retail's height and the drawn offset at global `(x, y)`, and whether the vertex there is water.
    fn ground(&mut self, x: f32, y: f32) -> Option<(f32, f32, bool)> {
        let b = (floor_to_i32(x / 192.0), floor_to_i32(y / 192.0));
        if !(0..=0xFE).contains(&b.0) || !(0..=0xFE).contains(&b.1) {
            return None;
        }
        let k = self.block(b);
        let src = Around {
            records: &k.around,
            table: &self.table,
        };
        let h = retail_height(&src, x, y);
        let (lx, ly) = (x - b.0 as f32 * 192.0, y - b.1 as f32 * 192.0);
        let off = k.ground.as_ref().map_or(0.0, |g| g.offset_at(lx, ly));
        let (gx, gy) = (floor_to_i32(x / 24.0 + 0.5), floor_to_i32(y / 24.0 + 0.5));
        let wet = src.vertex(gx, gy).is_some_and(|v| is_water(v.word));
        Some((h, off, wet))
    }

    fn survey(&mut self, b: (i32, i32), min_gap: f32, all: bool, wet: bool) {
        let k = self.block(b);
        let Some(info) = k.info.as_ref() else {
            return;
        };
        let objects: Vec<_> = info
            .buildings
            .iter()
            .enumerate()
            .map(|(i, o)| ("building", i, o.id, o.frame))
            .chain(
                info.objects
                    .iter()
                    .enumerate()
                    .map(|(i, o)| ("static", i, o.id, o.frame)),
            )
            .collect();
        for (kind, i, id, frame) in objects {
            let fp = footprint(self.store, id);
            if kind == "static" && fp.is_none_or(small_static) {
                continue;
            }
            let at = object_affine(&frame, 1.0);
            let corner = Vec3::new(b.0 as f32 * 192.0, b.1 as f32 * 192.0, 0.0);
            let (mut gaps, mut worst, mut wet_any) = (0, (0.0f32, Vec3::ZERO), false);
            let mut joins = 0;
            for v in self.vertices(id) {
                let w = at.transform_point3(v) + corner;
                let Some((h, off, wet)) = self.ground(w.x, w.y) else {
                    continue;
                };
                wet_any |= wet;
                if w.z > h + ON || w.z < h - SUNK {
                    continue;
                }
                let inside = fp.is_some_and(|f| {
                    (f[0] - 1.0..=f[2] + 1.0).contains(&v.x)
                        && (f[1] - 1.0..=f[3] + 1.0).contains(&v.y)
                });
                if !inside {
                    joins += 1;
                }
                let gap = w.z - (h + off);
                if gap > min_gap {
                    gaps += 1;
                    if gap > worst.0 {
                        worst = (gap, w - corner);
                    }
                }
            }
            if all || gaps > 0 || joins > 0 || (wet && wet_any) {
                println!(
                    "{:02X}{:02X} {kind} {i} {:#010X} at [{:.1} {:.1} {:.2}] joins {joins} gaps {gaps} worst {:.2} at [{:.1} {:.1} {:.2}]{}",
                    b.0,
                    b.1,
                    id.0,
                    frame.origin.x,
                    frame.origin.y,
                    frame.origin.z,
                    worst.0,
                    worst.1.x,
                    worst.1.y,
                    worst.1.z,
                    if wet_any { " water" } else { "" }
                );
            }
        }
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let store = RetailDatStore::open_dir(std::path::Path::new(&a[1])).expect("dats");
    let level: u8 = a[2].parse().expect("level");
    let region = pyreal_world_data::landblock::load_region(&store).expect("region");
    let mut s = Survey {
        table: pyreal_terrain::land::mesh::height_table(&region),
        planner: Planner::new(&region).smoothing(level),
        region,
        store: &store,
        blocks: HashMap::new(),
        parts: HashMap::new(),
    };
    if a[3] == "--world" || a[3] == "--world-wet" {
        let wet = a[3] == "--world-wet";
        let min_gap = a.get(4).map_or(0.15, |m| m.parse().expect("min gap"));
        for bx in 0..=0xFEu8 {
            for by in 0..=0xFEu8 {
                let id = DataId((u32::from(bx) << 24) | (u32::from(by) << 16) | 0xFFFE);
                let has = read::<LandblockInfo>(&store, DbType::Lbi, id)
                    .is_some_and(|i| !i.buildings.is_empty() || !i.objects.is_empty());
                if has {
                    s.survey((i32::from(bx), i32::from(by)), min_gap, false, wet);
                }
            }
        }
        return;
    }
    for b in &a[3..] {
        let id = u16::from_str_radix(b.trim_start_matches("0x"), 16).expect("block");
        s.survey((i32::from(id >> 8), i32::from(id & 0xFF)), 0.0, true, false);
    }
}
