//! Lists spells whose names hold a word, with their caster and target effects and the scripts a
//! script table plays for each at the spell's intensity.
//!
//! Usage: `spell_fx_survey DAT_DIR SCRIPT_TABLE WORD...`

use std::collections::BTreeMap;

use pyreal_assets::motion::PhysicsScriptTable;
use pyreal_assets::{Decode, SpellTable};
use pyreal_dat::RetailDatStore;
use pyreal_primitives::DataId;

/// The scarab scale a server sends as the script's intensity.
fn intensity(comps: &[u32]) -> f32 {
    for c in comps {
        match c {
            1 => return 0.05,
            2 => return 0.2,
            3 => return 0.4,
            4 => return 0.5,
            5 => return 0.6,
            6 | 110 | 112 | 192 | 193 => return 1.0,
            _ => {}
        }
    }
    1.0
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let dir = std::path::Path::new(&args[1]);
    let store = if pyreal_dat::holds_modern_dats(dir) {
        RetailDatStore::open_dir(dir)
    } else {
        RetailDatStore::open_classic_dir(dir)
    }
    .expect("dats");
    let read = |id: DataId| store.read_portal(id).expect("reads");
    if args[2] == "desc" {
        // Every spell of the target effects named after it: whether its description says
        // bludgeoning, its name and description.
        let kinds: Vec<u32> = args[3..]
            .iter()
            .map(|k| u32::from_str_radix(k.trim_start_matches("0x"), 16).expect("hex"))
            .collect();
        let spells = SpellTable::decode_payload_in(
            store.era_of(DataId(0x0E00_000E)),
            DataId(0x0E00_000E),
            &read(DataId(0x0E00_000E)),
        )
        .expect("spell table");
        for (id, s) in &spells.spells {
            if kinds.contains(&s.target_effect) {
                let b = s.description.to_lowercase().contains("bludgeon");
                println!(
                    "{} {id:5} {:#04X} {} | {}",
                    u8::from(b),
                    s.target_effect,
                    s.name,
                    s.description
                );
            }
        }
        return;
    }
    if args[2] == "scripts" {
        // Each script named after it: every emitter it starts, its part, picture, type, counts,
        // scales and life.
        let store = std::sync::Arc::new(store);
        let a = pyreal_world_data::anim_assets::DatAnimAssets::new(std::sync::Arc::clone(&store));
        use pyreal_animation::data::AnimAssets;
        for k in &args[3..] {
            let id = DataId(u32::from_str_radix(k.trim_start_matches("0x"), 16).expect("hex"));
            let Some(s) = a.script(id) else {
                println!("{k}: none");
                continue;
            };
            println!("{k}:");
            for step in &s.steps {
                if let pyreal_animation::hooks::HookKind::CreateParticle(c) = &step.hook.kind {
                    let Some(e) = a.emitter_info(c.emitter_info_id) else {
                        continue;
                    };
                    let spr = pyreal_engine::particles::sprite_of(&e).0;
                    println!(
                        "  at {:.2} info {:#010X} part {} sprite {spr:#010X} {:?} total {} max {} scale {:.2}->{:.2} life {:.2}",
                        step.start_time,
                        c.emitter_info_id.0,
                        c.part_index,
                        e.particle_type,
                        e.total_particles,
                        e.max_particles,
                        e.start_scale,
                        e.final_scale,
                        e.lifespan,
                    );
                }
            }
        }
        return;
    }
    if args[2] == "sprites" {
        // Every script that starts an emitter drawing one of the pictures named after it.
        let ids: Vec<u32> = args[3..]
            .iter()
            .map(|k| u32::from_str_radix(k.trim_start_matches("0x"), 16).expect("hex"))
            .collect();
        let store = std::sync::Arc::new(store);
        let a = pyreal_world_data::anim_assets::DatAnimAssets::new(std::sync::Arc::clone(&store));
        use pyreal_animation::data::AnimAssets;
        for id in store.ids_of(pyreal_dat::DbType::PhysicsScript) {
            let Some(s) = a.script(id) else { continue };
            for step in &s.steps {
                if let pyreal_animation::hooks::HookKind::CreateParticle(c) = &step.hook.kind {
                    let Some(e) = a.emitter_info(c.emitter_info_id) else {
                        continue;
                    };
                    let spr = pyreal_engine::particles::sprite_of(&e).0;
                    if ids.contains(&spr) {
                        println!(
                            "script {:#010X} info {:#010X} sprite {spr:#010X} part {} {:?} scale {:.2}->{:.2} total {} life {:.2} rate {:.3}",
                            id.0,
                            c.emitter_info_id.0,
                            c.part_index,
                            e.particle_type,
                            e.start_scale,
                            e.final_scale,
                            e.total_particles,
                            e.lifespan,
                            e.birthrate
                        );
                    }
                }
            }
        }
        return;
    }
    if args[2] == "setups" {
        // Each setup's height, radius, selection sphere and script table; `wide` for every
        // animated setup wider than it is tall (four-legged creatures and the like).
        let all: Vec<String> = if args.get(3).map(String::as_str) == Some("wide") {
            store
                .ids_of(pyreal_dat::DbType::Setup)
                .into_iter()
                .filter(|&id| {
                    pyreal_assets::Setup::decode_payload_in(store.era_of(id), id, &read(id))
                        .is_ok_and(|t| {
                            t.parts.len() >= 8
                                && t.height > 0.4
                                && t.radius > 0.75 * t.height
                                && t.parts.len() <= 30
                        })
                })
                .map(|id| format!("{:#010X}", id.0))
                .collect()
        } else {
            args[3..].to_vec()
        };
        for s in &all {
            let id = DataId(u32::from_str_radix(s.trim_start_matches("0x"), 16).expect("hex"));
            let Ok(t) = pyreal_assets::Setup::decode_payload_in(store.era_of(id), id, &read(id))
            else {
                println!("{s}: will not read");
                continue;
            };
            println!(
                "{s}: height {:.2} radius {:.2} sphere {:?} phs {:?} parts {}",
                t.height,
                t.radius,
                t.selection_sphere,
                t.default_phstable_id,
                t.parts.len()
            );
        }
        return;
    }
    if args[2] == "tables" {
        // Every script table's rows for the script types named in hex after it.
        let kinds: Vec<u32> = args[3..]
            .iter()
            .map(|k| u32::from_str_radix(k.trim_start_matches("0x"), 16).expect("hex"))
            .collect();
        let mut users: BTreeMap<(u32, String), Vec<u32>> = BTreeMap::new();
        for id in store.ids_of(pyreal_dat::DbType::PhysicsScriptTable) {
            let Ok(t) = PhysicsScriptTable::decode_payload_in(store.era_of(id), id, &read(id))
            else {
                continue;
            };
            for k in &kinds {
                if let Some(rows) = t.script_table.get(k) {
                    let r = rows
                        .iter()
                        .map(|r| format!("{:.2}:{:#010X}", r.modifier, r.script_id.0))
                        .collect::<Vec<_>>()
                        .join(" ");
                    users.entry((*k, r)).or_default().push(id.0);
                }
            }
        }
        for ((k, rows), tables) in users {
            println!(
                "{k:#04X} {rows}  in {} tables, e.g. {:#010X}",
                tables.len(),
                tables[0]
            );
        }
        return;
    }
    let table_id = DataId(u32::from_str_radix(args[2].trim_start_matches("0x"), 16).expect("hex"));
    let words: Vec<String> = args[3..].iter().map(|w| w.to_lowercase()).collect();
    let spells = SpellTable::decode_payload_in(
        store.era_of(DataId(0x0E00_000E)),
        DataId(0x0E00_000E),
        &read(DataId(0x0E00_000E)),
    )
    .expect("spell table");
    let scripts =
        PhysicsScriptTable::decode_payload_in(store.era_of(table_id), table_id, &read(table_id))
            .expect("script table");
    let mut by_effect: BTreeMap<u32, Vec<String>> = BTreeMap::new();
    for (id, s) in &spells.spells {
        let name = s.name.to_lowercase();
        if !words.iter().any(|w| name.contains(w.as_str())) {
            continue;
        }
        let at = intensity(&s.comps);
        let script = |kind: u32| {
            scripts
                .script_table
                .get(&kind)
                .and_then(|l| l.iter().find(|r| at <= r.modifier))
                .map_or(0, |r| r.script_id.0)
        };
        println!(
            "{id:5} {:40} cat {:4} type {:2} caster {:#04X}->{:#010X} target {:#04X}->{:#010X} at {at:.2}",
            s.name,
            s.category,
            s.meta_spell_type,
            s.caster_effect,
            script(s.caster_effect),
            s.target_effect,
            script(s.target_effect),
        );
        by_effect
            .entry(s.target_effect)
            .or_default()
            .push(s.name.clone());
    }
    for (k, names) in &by_effect {
        let rows = scripts.script_table.get(k).map_or(String::new(), |l| {
            l.iter()
                .map(|r| format!("{:.2}:{:#010X}", r.modifier, r.script_id.0))
                .collect::<Vec<_>>()
                .join(" ")
        });
        println!("target {k:#04X} ({} spells) rows {rows}", names.len());
    }
}
