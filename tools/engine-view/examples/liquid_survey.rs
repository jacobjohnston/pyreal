//! Lists the setups whose default scripts make liquid ([`pyreal_engine::particles::blob_of`]) or an
//! acid cloud ([`pyreal_engine::puffs::ACID`]), with each emitter's particles, life and scale.
//!
//! Usage: `liquid_survey DAT_DIR`.

use std::collections::BTreeMap;

use pyreal_animation::data::AnimAssets;
use pyreal_assets::hook::HookData;
use pyreal_assets::{Decode, PhysicsScript, Setup};
use pyreal_dat::{divine_type, DbType, RetailDatStore};
use pyreal_primitives::DataId;

fn read<T: Decode>(store: &RetailDatStore, kind: DbType, id: DataId) -> Option<T> {
    let bytes = store.read_typed(kind, id).ok()?;
    T::decode_payload_in(store.era_of(id), id, &bytes).ok()
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let store =
        std::sync::Arc::new(RetailDatStore::open_dir(std::path::Path::new(&a[1])).expect("dats"));
    let assets = pyreal_world_data::anim_assets::DatAnimAssets::new(std::sync::Arc::clone(&store));
    let mut found: BTreeMap<u32, Vec<String>> = BTreeMap::new();
    for id in store.ids_of(DbType::Setup) {
        if divine_type(id) != Some(DbType::Setup) {
            continue;
        }
        let Some(s) = read::<Setup>(&store, DbType::Setup, id) else {
            continue;
        };
        let Some(script) =
            read::<PhysicsScript>(&store, DbType::PhysicsScript, s.default_script_id)
        else {
            continue;
        };
        for step in &script.script_data {
            let HookData::CreateParticle(cp) = &step.hook.data else {
                continue;
            };
            let Some(e) = assets.emitter_info(cp.emitter_info_id) else {
                continue;
            };
            let sprite = pyreal_engine::particles::sprite_of(&e).0;
            let what = match pyreal_engine::particles::blob_of(sprite) {
                Some(0) => "water",
                Some(1) => "blood",
                Some(_) => "liquid",
                None => {
                    let tone = pyreal_engine::lamps::tone(&store, DataId(sprite));
                    let acid = tone.green
                        && e.is_parent_local != 0
                        && e.total_particles <= 0
                        && e.total_seconds <= 0.0
                        && e.max_particles >= 3
                        && e.lifespan >= 1.0
                        && e.final_scale >= e.start_scale * 1.4;
                    if !acid {
                        continue;
                    }
                    "green cloud?"
                }
            };
            found.entry(id.0).or_default().push(format!(
                "{what} {:#010X} pic {sprite:#010X} max {} life {:.1} scale {:.2}->{:.2}",
                cp.emitter_info_id.0, e.max_particles, e.lifespan, e.start_scale, e.final_scale
            ));
        }
    }
    for (id, lines) in found {
        println!("{id:#010X} ({} emitters)", lines.len());
        for l in lines {
            println!("  {l}");
        }
    }
}
