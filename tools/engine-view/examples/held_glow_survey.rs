//! Lists the emitters that hold one picture of light still ([`pyreal_engine::particles::is_light_sprite`]
//! and [`pyreal_engine::glow::glow_of`]): how long each particle lives and how long passes between
//! two, its colour, the setups whose default script starts it with how many times the world's files
//! place each, and the script tables that play it.
//!
//! Usage: `held_glow_survey DAT_DIR [--setups]` (End of Retail's files, or an older portal.dat and
//! cell.dat; `--setups` lists the setups one to a line)

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use pyreal_animation::data::AnimAssets;
use pyreal_assets::hook::HookData;
use pyreal_assets::motion::PhysicsScriptTable;
use pyreal_assets::world::{EnvCell, LandblockInfo};
use pyreal_assets::{Decode, PhysicsScript, Setup};
use pyreal_dat::{DbType, RetailDatStore};
use pyreal_primitives::DataId;

fn read<T: Decode>(store: &RetailDatStore, kind: DbType, id: DataId) -> Option<T> {
    let bytes = store.read_typed(kind, id).ok()?;
    T::decode_payload_in(store.era_of(id), id, &bytes).ok()
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let dir = std::path::Path::new(&a[1]);
    let by_setup = a.iter().any(|s| s == "--setups");
    let store = Arc::new(
        if pyreal_dat::holds_modern_dats(dir) {
            RetailDatStore::open_dir(dir)
        } else {
            RetailDatStore::open_classic_dir(dir)
        }
        .expect("dats"),
    );
    let assets = pyreal_world_data::anim_assets::DatAnimAssets::new(Arc::clone(&store));
    let mut found = BTreeMap::new();
    for id in store.ids_of(DbType::ParticleEmitter) {
        let Some(e) = assets.emitter_info(id) else {
            continue;
        };
        if !pyreal_engine::particles::is_light_sprite(&e) {
            continue;
        }
        let pic = pyreal_engine::particles::sprite_of(&e);
        let fire = pyreal_engine::body_fire::fire_picture(&store, pic).is_some();
        let beam = pyreal_engine::beams::beam_of(&store, pic).is_some();
        if let Some(g) = pyreal_engine::glow::glow_of(&store, pic).filter(|_| !fire && !beam) {
            found.insert(id.0, (e, pic, g));
        }
    }
    let mut scripts: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for id in store.ids_of(DbType::PhysicsScript) {
        let Some(s) = read::<PhysicsScript>(&store, DbType::PhysicsScript, id) else {
            continue;
        };
        for step in &s.script_data {
            if let HookData::CreateParticle(c) = &step.hook.data {
                if found.contains_key(&c.emitter_info_id.0) {
                    scripts.entry(id.0).or_default().push(c.emitter_info_id.0);
                }
            }
        }
    }
    // How many times the world's files place each setup.
    // ORDER-OK: looked up by setup, never iterated.
    let mut placed: HashMap<u32, u32> = HashMap::new();
    for id in store.ids_of(DbType::Lbi) {
        for o in read::<LandblockInfo>(&store, DbType::Lbi, id)
            .iter()
            .flat_map(|l| &l.objects)
        {
            *placed.entry(o.id.0).or_default() += 1;
        }
    }
    for id in store.ids_of(DbType::Cell) {
        for o in read::<EnvCell>(&store, DbType::Cell, id)
            .iter()
            .flat_map(|c| &c.static_objects)
        {
            *placed.entry(o.id.0).or_default() += 1;
        }
    }
    let mut users: BTreeMap<u32, (BTreeSet<u32>, BTreeSet<u32>)> = BTreeMap::new();
    for id in store.ids_of(DbType::Setup) {
        let Some(s) = read::<Setup>(&store, DbType::Setup, id) else {
            continue;
        };
        for e in scripts.get(&s.default_script_id.0).into_iter().flatten() {
            users.entry(*e).or_default().0.insert(id.0);
        }
    }
    for id in store.ids_of(DbType::PhysicsScriptTable) {
        let Some(t) = read::<PhysicsScriptTable>(&store, DbType::PhysicsScriptTable, id) else {
            continue;
        };
        for m in t.script_table.values().flatten() {
            for e in scripts.get(&m.script_id.0).into_iter().flatten() {
                users.entry(*e).or_default().1.insert(id.0);
            }
        }
    }
    println!("{} held glows", found.len());
    for (id, (e, pic, g)) in &found {
        let (setups, tables) = users.get(id).cloned().unwrap_or_default();
        let shown: Vec<String> = setups
            .iter()
            .map(|s| format!("{s:#010X}x{}", placed.get(s).copied().unwrap_or(0)))
            .collect();
        println!(
            "{id:#010X} pic {:#010X} {:?} [{:.2} {:.2} {:.2}] strength {:.2}{}{} {:?} max {} every {:.2} life {:.2}+-{:.2} scale {:.2} trans {:.2} total {} secs {:.1} local {} setups {} tables {:X?}",
            pic.0, g.kind, g.colour.x, g.colour.y, g.colour.z, g.strength,
            if pyreal_engine::glow::halo(Some(g), e) { " HALO" } else { "" },
            if pyreal_engine::glow::steady(e) { "" } else { " BLINKS" },
            e.particle_type, e.max_particles, e.birthrate, e.lifespan, e.lifespan_rand,
            e.start_scale, e.start_trans, e.total_particles, e.total_seconds, e.is_parent_local,
            if by_setup { String::new() } else { shown.join(" ") },
            tables
        );
        if by_setup {
            for s in shown {
                println!("    {s}");
            }
        }
    }
}
