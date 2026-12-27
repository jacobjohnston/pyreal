//! Lists the emitters whose picture is a flame's ([`pyreal_engine::body_fire::fire_picture`]):
//! how their particles behave, whether each is one held sprite
//! ([`pyreal_engine::particles::is_light_sprite`]), and the setups whose default script starts it
//! or the script tables that play it.
//!
//! Usage: `fire_role_survey DAT_DIR [--held] [PICTURE...]` (End of Retail's files, or an older portal.dat and
//! cell.dat; `--held` lists only the held
//! sprites, pictures (as 0x01001925) those pictures' emitters instead, a flame's or not)

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use pyreal_animation::data::AnimAssets;
use pyreal_assets::hook::HookData;
use pyreal_assets::motion::PhysicsScriptTable;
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
    let pictures: Vec<u32> = a[2..]
        .iter()
        .filter_map(|s| u32::from_str_radix(s.strip_prefix("0x")?, 16).ok())
        .collect();
    let held_only = a.iter().any(|s| s == "--held");
    let store = Arc::new(
        if pyreal_dat::holds_modern_dats(dir) {
            RetailDatStore::open_dir(dir)
        } else {
            RetailDatStore::open_classic_dir(dir)
        }
        .expect("dats"),
    );
    let assets = pyreal_world_data::anim_assets::DatAnimAssets::new(Arc::clone(&store));
    // ORDER-OK: looked up by picture, never iterated.
    let mut fire: HashMap<u32, Option<glam::Vec3>> = HashMap::new();
    let mut found = BTreeMap::new();
    for id in store.ids_of(DbType::ParticleEmitter) {
        let Some(e) = assets.emitter_info(id) else {
            continue;
        };
        let pic = pyreal_engine::particles::sprite_of(&e);
        let c = *fire
            .entry(pic.0)
            .or_insert_with(|| pyreal_engine::body_fire::fire_picture(&store, pic));
        let c = if pictures.is_empty() {
            c
        } else {
            pictures.contains(&pic.0).then(|| c.unwrap_or_default())
        };
        let held = pyreal_engine::particles::is_light_sprite(&e);
        if let Some(c) = c.filter(|_| held || !held_only) {
            found.insert(id.0, (e, pic, c, held));
        }
    }
    // Each script's flame emitters, then who plays each script.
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
    println!(
        "{} flame emitters, {} held",
        found.len(),
        found.values().filter(|f| f.3).count()
    );
    for (id, (e, pic, c, held)) in &found {
        let (setups, tables) = users.get(id).cloned().unwrap_or_default();
        println!(
            "{id:#010X} pic {:#010X} colour [{:.2} {:.2} {:.2}] {:?} max {} life {:.1} scale {:.2}->{:.2} trans {:.2}->{:.2} total {} secs {:.1}{} setups {:X?} tables {:X?}",
            pic.0,
            c.x,
            c.y,
            c.z,
            e.particle_type,
            e.max_particles,
            e.lifespan,
            e.start_scale,
            e.final_scale,
            e.start_trans,
            e.final_trans,
            e.total_particles,
            e.total_seconds,
            if *held { " HELD" } else { "" },
            setups,
            tables
        );
    }
}
