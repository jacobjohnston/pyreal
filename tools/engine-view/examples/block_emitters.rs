//! Lists the endless emitters a dungeon block's cells place through their objects' default
//! scripts: each setup, how many times the block places it, an example cell and where, and each
//! of its emitters' picture, count, life, scale and fade.
//!
//! Usage: `block_emitters DAT_DIR BLOCK...` (each as 0x5E48); `block_emitters DAT_DIR --cells
//! BLOCK SETUP...` lists each cell of the block placing one of the setups and where; `--setups
//! SETUP...` lists the setups' own emitters.

use std::collections::BTreeMap;

use pyreal_assets::hook::HookData;
use pyreal_assets::world::{EnvCell, ParticleEmitterInfo};
use pyreal_assets::{Decode, GfxObj, PhysicsScript, Setup, Surface};
use pyreal_dat::{divine_type, DbType, RetailDatStore};
use pyreal_primitives::DataId;

fn read<T: Decode>(store: &RetailDatStore, kind: DbType, id: DataId) -> Option<T> {
    let bytes = store.read_typed(kind, id).ok()?;
    T::decode_payload_in(store.era_of(id), id, &bytes).ok()
}

fn additive(store: &RetailDatStore, gid: DataId) -> bool {
    read::<GfxObj>(store, DbType::GfxObj, gid).is_some_and(|g| {
        g.surfaces.iter().any(|s| {
            read::<Surface>(store, DbType::Surface, *s)
                .is_some_and(|s| s.surface_type & 0x1_0000 != 0)
        })
    })
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let store = RetailDatStore::open_dir(std::path::Path::new(&a[1])).expect("dats");
    let cells = store.ids_of(DbType::Cell);
    if a[2] == "--cells" {
        let block = u32::from_str_radix(a[3].trim_start_matches("0x"), 16).expect("block");
        let want: Vec<u32> = a[4..]
            .iter()
            .map(|c| u32::from_str_radix(c.trim_start_matches("0x"), 16).expect("setup"))
            .collect();
        for id in cells
            .iter()
            .filter(|id| id.0 >> 16 == block && id.0 & 0xFFFF >= 0x100)
        {
            let Some(cell) = read::<EnvCell>(&store, DbType::Cell, *id) else {
                continue;
            };
            for o in cell
                .static_objects
                .iter()
                .filter(|o| want.contains(&o.id.0))
            {
                let p = o.frame.origin;
                println!(
                    "{:#010X} {:#010X} {:.2} {:.2} {:.2} floor {:.2}",
                    id.0, o.id.0, p.x, p.y, p.z, cell.frame.origin.z
                );
            }
        }
        return;
    }
    if a[2] == "--setups" {
        for c in &a[3..] {
            let id = u32::from_str_radix(c.trim_start_matches("0x"), 16).expect("setup");
            let n = read::<Setup>(&store, DbType::Setup, DataId(id)).map_or(0, |s| s.parts.len());
            println!("setup {id:#010X}: {n} parts");
            for l in emitters(&store, id) {
                println!("{l}");
            }
        }
        return;
    }
    for b in &a[2..] {
        let block = u32::from_str_radix(b.trim_start_matches("0x"), 16).expect("block");
        // setup -> (count, example cell, where)
        let mut placed: BTreeMap<u32, (u32, u32, [f32; 3])> = BTreeMap::new();
        let mut n_cells = 0;
        for id in cells
            .iter()
            .filter(|id| id.0 >> 16 == block && id.0 & 0xFFFF >= 0x100)
        {
            let Some(cell) = read::<EnvCell>(&store, DbType::Cell, *id) else {
                continue;
            };
            n_cells += 1;
            for o in &cell.static_objects {
                let o2 = o.frame.origin;
                placed
                    .entry(o.id.0)
                    .or_insert((0, id.0, [o2.x, o2.y, o2.z]))
                    .0 += 1;
            }
        }
        println!(
            "block {block:#06X}: {n_cells} cells, {} kinds of object",
            placed.len()
        );
        for (&id, &(n, cell, at)) in &placed {
            if divine_type(DataId(id)) != Some(DbType::Setup) {
                continue;
            }
            let Some(s) = read::<Setup>(&store, DbType::Setup, DataId(id)) else {
                continue;
            };
            let lines = emitters(&store, id);
            if lines.is_empty() {
                continue;
            }
            println!(
                "  setup {id:#010X} placed {n} e.g. cell {cell:#010X} at [{:.2} {:.2} {:.2}] lights {}",
                at[0], at[1], at[2], s.lights.len()
            );
            for l in lines {
                println!("{l}");
            }
        }
    }
}

/// Each emitter setup `id`'s default script makes, a line each.
fn emitters(store: &RetailDatStore, id: u32) -> Vec<String> {
    let mut lines = Vec::new();
    let Some(s) = read::<Setup>(store, DbType::Setup, DataId(id)) else {
        return lines;
    };
    let Some(script) = read::<PhysicsScript>(store, DbType::PhysicsScript, s.default_script_id)
    else {
        return lines;
    };
    for step in &script.script_data {
        let HookData::CreateParticle(cp) = &step.hook.data else {
            continue;
        };
        let Some(e) =
            read::<ParticleEmitterInfo>(store, DbType::ParticleEmitter, cp.emitter_info_id)
        else {
            continue;
        };
        let gid = if e.hw_gfxobj_id.0 != 0 {
            e.hw_gfxobj_id
        } else {
            e.gfxobj_id
        };
        let tone = pyreal_engine::lamps::tone(store, gid);
        lines.push(format!(
            "    emitter {:#010X} part {} ptype {} pic {:#010X} {tone:?} add {} max {} life {:.1} scale {:.2}->{:.2} trans {:.2}->{:.2} local {} total {} secs {:.1}",
            e.id.0, cp.part_index, e.particle_type, gid.0, additive(store, gid),
            e.max_particles, e.lifespan, e.start_scale, e.final_scale, e.start_trans,
            e.final_trans, e.is_parent_local, e.total_particles, e.total_seconds
        ));
    }
    lines
}
