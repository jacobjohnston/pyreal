//! Lists the surfaces whose pictures look like lava (hot red to yellow texels), the parts, setups
//! and dungeon cells that draw them, and where those are placed; writes each picture as a PPM.
//!
//! Usage: `lava_survey DAT_DIR OUT_DIR [MIN_HOT_SHARE]`; or with `--cells CELL...` (each cell's
//! surfaces and objects), `--terrain` (the volcano ground's blocks), `--heights BLOCK`, `--pics
//! PICTURE...`, `--prints PICTURE...` (fingerprints), `--scripts SETUP...` (default scripts) or
//! `--puff-users PICTURE...` (the setups whose emitters draw them, and where they are placed).

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;

use pyreal_assets::world::{EnvCell, LandblockInfo};
use pyreal_assets::{Decode, GfxObj, Setup, Surface};
use pyreal_dat::{divine_type, DbType, RetailDatStore};
use pyreal_engine::asset::texture::TextureSource;
use pyreal_primitives::DataId;

fn read<T: Decode>(store: &RetailDatStore, kind: DbType, id: DataId) -> Option<T> {
    let bytes = store.read_typed(kind, id).ok()?;
    T::decode_payload_in(store.era_of(id), id, &bytes).ok()
}

/// A picture's share of hot texels, its mean sRGB and its size.
type Hot = (f32, [u32; 3], (u32, u32));

/// Share of hot texels, mean sRGB, size.
fn hot(
    src: &TextureSource<'_>,
    pic: DataId,
    out: &std::path::Path,
) -> Option<(f32, [u32; 3], (u32, u32))> {
    let (w, h, px) = src.bgra(pic).ok()?;
    let mut n = 0u32;
    let mut hot = 0u32;
    let mut sum = [0u64; 3];
    let mut ppm = Vec::with_capacity(px.len());
    for p in px.as_chunks::<4>().0 {
        let (b, g, r) = (u32::from(p[0]), u32::from(p[1]), u32::from(p[2]));
        n += 1;
        sum[0] += u64::from(r);
        sum[1] += u64::from(g);
        sum[2] += u64::from(b);
        ppm.extend_from_slice(&[p[2], p[1], p[0]]);
        if r >= 150 && g * 100 <= r * 85 && b * 100 <= g * 75 + 10 {
            hot += 1;
        }
    }
    let path = out.join(format!("{:08X}.ppm", pic.0));
    if !path.exists() {
        if let Ok(mut f) = std::fs::File::create(&path) {
            let _ = write!(f, "P6\n{w} {h}\n255\n");
            let _ = f.write_all(&ppm);
        }
    }
    let n = n.max(1);
    Some((
        hot as f32 / n as f32,
        sum.map(|s| u32::try_from(s / u64::from(n)).unwrap_or(0)),
        (w, h),
    ))
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let dir = std::path::Path::new(&a[1]);
    let out = std::path::Path::new(&a[2]);
    let min: f32 = a.get(3).and_then(|s| s.parse().ok()).unwrap_or(0.12);
    std::fs::create_dir_all(out).expect("out");
    let store = if pyreal_dat::holds_modern_dats(dir) {
        RetailDatStore::open_dir(dir)
    } else {
        RetailDatStore::open_classic_dir(dir)
    }
    .expect("dats");
    let src = TextureSource::new(&store);
    if let Some(i) = a.iter().position(|s| s == "--puff-users") {
        // Setups whose default scripts make an emitter drawing one of the pictures, and where they are placed.
        let pics: Vec<u32> = a[i + 1..]
            .iter()
            .map(|s| u32::from_str_radix(s.trim_start_matches("0x"), 16).expect("picture"))
            .collect();
        let mut emitters: BTreeMap<u32, u32> = BTreeMap::new();
        for id in store.ids_of(DbType::ParticleEmitter) {
            if let Some(e) = read::<pyreal_assets::world::ParticleEmitterInfo>(
                &store,
                DbType::ParticleEmitter,
                id,
            ) {
                let g = if e.hw_gfxobj_id.0 != 0 {
                    e.hw_gfxobj_id
                } else {
                    e.gfxobj_id
                };
                if pics.contains(&g.0) {
                    emitters.insert(id.0, g.0);
                }
            }
        }
        let mut users: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
        for id in store.ids_of(DbType::Setup) {
            if divine_type(id) != Some(DbType::Setup) {
                continue;
            }
            let Some(s) = read::<Setup>(&store, DbType::Setup, id) else {
                continue;
            };
            let Some(script) = read::<pyreal_assets::PhysicsScript>(
                &store,
                DbType::PhysicsScript,
                s.default_script_id,
            ) else {
                continue;
            };
            for step in &script.script_data {
                if let pyreal_assets::hook::HookData::CreateParticle(cp) = &step.hook.data {
                    if emitters.contains_key(&cp.emitter_info_id.0) {
                        users.entry(id.0).or_default().push(cp.emitter_info_id.0);
                    }
                }
            }
        }
        let mut placed: BTreeMap<u32, BTreeMap<u32, u32>> = BTreeMap::new();
        for id in store.ids_of(DbType::Cell) {
            if id.0 & 0xFFFF < 0x100 {
                continue;
            }
            if let Some(cell) = read::<EnvCell>(&store, DbType::Cell, id) {
                for o in &cell.static_objects {
                    if users.contains_key(&o.id.0) {
                        *placed
                            .entry(o.id.0)
                            .or_default()
                            .entry(id.0 >> 16)
                            .or_default() += 1;
                    }
                }
            }
        }
        for id in store.ids_of(DbType::Lbi) {
            if let Some(info) = read::<LandblockInfo>(&store, DbType::Lbi, id) {
                for o in &info.objects {
                    if users.contains_key(&o.id.0) {
                        *placed
                            .entry(o.id.0)
                            .or_default()
                            .entry(id.0 >> 16)
                            .or_default() += 1;
                    }
                }
            }
        }
        for (e, g) in &emitters {
            println!("EMITTER {e:#010X} pic {g:#010X}");
        }
        for (s, es) in &users {
            println!(
                "USER {s:#010X} emitters {:?} placed {:?}",
                es.iter().map(|e| format!("{e:#010X}")).collect::<Vec<_>>(),
                placed.get(s).map(|m| m
                    .iter()
                    .map(|(b, n)| format!("{b:04X}x{n}"))
                    .collect::<Vec<_>>())
            );
        }
        return;
    }
    if let Some(i) = a.iter().position(|s| s == "--scripts") {
        for p in &a[i + 1..] {
            let id = DataId(u32::from_str_radix(p.trim_start_matches("0x"), 16).expect("setup"));
            let s = read::<Setup>(&store, DbType::Setup, id);
            println!(
                "{p} {:?}",
                s.map(|s| format!("{:#010X}", s.default_script_id.0))
            );
        }
        return;
    }
    if let Some(i) = a.iter().position(|s| s == "--prints") {
        for p in &a[i + 1..] {
            let id = DataId(u32::from_str_radix(p.trim_start_matches("0x"), 16).expect("picture"));
            let f = src
                .bgra(id)
                .ok()
                .map(|(w, h, px)| pyreal_assets::fingerprint::Fingerprint::of_picture(w, h, &px));
            println!("{p} {}", f.map_or("none".to_string(), |f| f.to_string()));
        }
        return;
    }
    if let Some(i) = a.iter().position(|s| s == "--pics") {
        for p in &a[i + 1..] {
            let id = DataId(u32::from_str_radix(p.trim_start_matches("0x"), 16).expect("picture"));
            println!("{p} {:?}", hot(&src, id, out));
        }
        return;
    }
    if let Some(i) = a.iter().position(|s| s == "--heights") {
        // Vertex heights and terrain types of a block: `--heights BLOCK`.
        let region = pyreal_world_data::landblock::load_region(&store).expect("region");
        let b = u32::from_str_radix(a[i + 1].trim_start_matches("0x"), 16).expect("block");
        let lb = read::<pyreal_assets::world::CellLandblock>(
            &store,
            DbType::LandBlock,
            DataId((b << 16) | 0xFFFF),
        )
        .expect("landblock");
        for y in (0..9).rev() {
            let row: Vec<String> = (0..9)
                .map(|x| {
                    let h = region.land_defs.land_height_table[lb.height[x * 9 + y] as usize];
                    format!("{h:6.1}/{:<2}", lb.terrain_type(x, y))
                })
                .collect();
            println!("y {:3} {}", y * 24, row.join(" "));
        }
        return;
    }
    if a.iter().any(|s| s == "--terrain") {
        let region = pyreal_world_data::landblock::load_region(&store).expect("region");
        let mut hot_types = Vec::new();
        for (i, t) in region.terrain_types.iter().enumerate() {
            let tex = region
                .land_surf
                .tex_merge
                .as_ref()
                .and_then(|m| m.terrain_desc.iter().find(|d| d.terrain_type as usize == i))
                .map(|d| d.tex_gid.0);
            println!(
                "TYPE {i} {} tex {:?}",
                t.terrain_name,
                tex.map(|t| format!("{t:#010X}"))
            );
            let n = t.terrain_name.to_lowercase();
            if n.contains("lava") || n.contains("volcano") || n.contains("magma") {
                hot_types.push(u16::try_from(i).unwrap_or(u16::MAX));
            }
        }
        for id in store.ids_of(DbType::LandBlock) {
            let Some(lb) =
                read::<pyreal_assets::world::CellLandblock>(&store, DbType::LandBlock, id)
            else {
                continue;
            };
            let mut n = BTreeMap::<u16, u32>::new();
            for x in 0..9 {
                for y in 0..9 {
                    let t = lb.terrain_type(x, y);
                    if hot_types.contains(&t) {
                        *n.entry(t).or_default() += 1;
                    }
                }
            }
            if !n.is_empty() {
                println!("LAND {:#06X} {:?}", id.0 >> 16, n);
            }
        }
        return;
    }
    if let Some(i) = a.iter().position(|s| s == "--cells") {
        for c in &a[i + 1..] {
            let id = DataId(u32::from_str_radix(c.trim_start_matches("0x"), 16).expect("cell"));
            let Some(cell) = read::<EnvCell>(&store, DbType::Cell, id) else {
                println!("{c}: no cell");
                continue;
            };
            let o = cell.frame.origin;
            println!(
                "CELL {c} env {:#010X} struct {} at [{:.1} {:.1} {:.1}]",
                cell.environment.0, cell.cell_struct, o.x, o.y, o.z
            );
            for s in &cell.surfaces {
                let Some(surf) = read::<Surface>(&store, DbType::Surface, *s) else {
                    continue;
                };
                let t = surf.orig_texture_id.unwrap_or(DataId(0));
                let h = hot(&src, t, out);
                println!(
                    "  surf {:#010X} pic {:#010X} lum {:.2} type {:#X} hot {:?}",
                    s.0,
                    t.0,
                    surf.luminosity,
                    surf.surface_type,
                    h.map(|h| (h.0, h.1))
                );
            }
            for ob in &cell.static_objects {
                let p = ob.frame.origin;
                println!("  obj {:#010X} [{:.1} {:.1} {:.1}]", ob.id.0, p.x, p.y, p.z);
            }
        }
        return;
    }
    // Lava surfaces.
    let mut lava: BTreeMap<u32, String> = BTreeMap::new();
    let mut seen_pic: BTreeMap<u32, Option<Hot>> = BTreeMap::new();
    for id in store.ids_of(DbType::Surface) {
        let Some(s) = read::<Surface>(&store, DbType::Surface, id) else {
            continue;
        };
        let Some(t) = s.orig_texture_id else {
            continue;
        };
        let r = *seen_pic.entry(t.0).or_insert_with(|| hot(&src, t, out));
        let Some((share, mean, size)) = r else {
            continue;
        };
        if share < min {
            continue;
        }
        let line = format!(
            "SURF {:#010X} pic {:#010X} {}x{} hot {:.2} mean {:?} lum {:.2} trans {:.2} type {:#X} palette {:?}",
            id.0, t.0, size.0, size.1, share, mean, s.luminosity, s.translucency, s.surface_type,
            s.orig_palette_id.map(|p| format!("{:#010X}", p.0))
        );
        println!("{line}");
        lava.insert(id.0, line);
    }
    // Parts drawing them.
    let mut parts: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for id in store.ids_of(DbType::GfxObj) {
        let Some(g) = read::<GfxObj>(&store, DbType::GfxObj, id) else {
            continue;
        };
        let used: Vec<u32> = g
            .surfaces
            .iter()
            .map(|s| s.0)
            .filter(|s| lava.contains_key(s))
            .collect();
        if !used.is_empty() {
            parts.insert(id.0, used);
        }
    }
    let mut setups: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for id in store.ids_of(DbType::Setup) {
        if divine_type(id) != Some(DbType::Setup) {
            continue;
        }
        let Some(s) = read::<Setup>(&store, DbType::Setup, id) else {
            continue;
        };
        let used: Vec<u32> = s
            .parts
            .iter()
            .map(|p| p.0)
            .filter(|p| parts.contains_key(p))
            .collect();
        if !used.is_empty() {
            setups.insert(id.0, used);
        }
    }
    // Placements of those parts and setups, and cells drawing lava.
    let mut placed: BTreeMap<u32, Vec<String>> = BTreeMap::new();
    let mut envs: BTreeMap<u32, BTreeSet<u32>> = BTreeMap::new();
    for id in store.ids_of(DbType::Cell) {
        if id.0 & 0xFFFF < 0x100 {
            continue;
        }
        let Some(cell) = read::<EnvCell>(&store, DbType::Cell, id) else {
            continue;
        };
        let used: Vec<u32> = cell
            .surfaces
            .iter()
            .map(|s| s.0)
            .filter(|s| lava.contains_key(s))
            .collect();
        if !used.is_empty() {
            let o = cell.frame.origin;
            println!(
                "CELL {:#010X} env {:#010X} struct {} at [{:.1} {:.1} {:.1}] lava {:?} all {:?}",
                id.0,
                cell.environment.0,
                cell.cell_struct,
                o.x,
                o.y,
                o.z,
                used.iter()
                    .map(|s| format!("{s:#010X}"))
                    .collect::<Vec<_>>(),
                cell.surfaces
                    .iter()
                    .map(|s| format!("{:#010X}", s.0))
                    .collect::<Vec<_>>()
            );
            envs.entry(cell.environment.0)
                .or_default()
                .insert(id.0 >> 16);
        }
        for o in &cell.static_objects {
            if parts.contains_key(&o.id.0) || setups.contains_key(&o.id.0) {
                let p = o.frame.origin;
                placed
                    .entry(o.id.0)
                    .or_default()
                    .push(format!("{:#010X} [{:.1} {:.1} {:.1}]", id.0, p.x, p.y, p.z));
            }
        }
    }
    for id in store.ids_of(DbType::Lbi) {
        let Some(info) = read::<LandblockInfo>(&store, DbType::Lbi, id) else {
            continue;
        };
        for o in &info.objects {
            if parts.contains_key(&o.id.0) || setups.contains_key(&o.id.0) {
                let p = o.frame.origin;
                placed.entry(o.id.0).or_default().push(format!(
                    "LB {:#06X} [{:.1} {:.1} {:.1}]",
                    id.0 >> 16,
                    p.x,
                    p.y,
                    p.z
                ));
            }
        }
        for b in &info.buildings {
            if parts.contains_key(&b.id.0) || setups.contains_key(&b.id.0) {
                placed
                    .entry(b.id.0)
                    .or_default()
                    .push(format!("BLDG LB {:#06X}", id.0 >> 16));
            }
        }
    }
    for (e, blocks) in &envs {
        println!(
            "ENV {e:#010X} blocks {:?}",
            blocks
                .iter()
                .map(|b| format!("{b:#06X}"))
                .collect::<Vec<_>>()
        );
    }
    for (p, s) in &parts {
        let g = read::<GfxObj>(&store, DbType::GfxObj, DataId(*p));
        let (lo, hi) = g.map_or(([0.0; 3], [0.0; 3]), |g| {
            g.vertex_array.vertices.iter().fold(
                ([f32::MAX; 3], [f32::MIN; 3]),
                |(mut lo, mut hi), v| {
                    for (i, c) in [v.position.x, v.position.y, v.position.z]
                        .into_iter()
                        .enumerate()
                    {
                        lo[i] = lo[i].min(c);
                        hi[i] = hi[i].max(c);
                    }
                    (lo, hi)
                },
            )
        });
        let pl = placed.get(p).map_or(0, Vec::len);
        println!(
            "PART {p:#010X} lava {:?} box [{:.1} {:.1} {:.1}]..[{:.1} {:.1} {:.1}] placed {pl} {:?}",
            s.iter().map(|s| format!("{s:#010X}")).collect::<Vec<_>>(),
            lo[0], lo[1], lo[2], hi[0], hi[1], hi[2],
            placed.get(p).map(|v| v.iter().collect::<Vec<_>>())
        );
    }
    for (s, p) in &setups {
        let pl = placed.get(s).map_or(0, Vec::len);
        println!(
            "SETUP {s:#010X} parts {:?} placed {pl} {:?}",
            p.iter().map(|s| format!("{s:#010X}")).collect::<Vec<_>>(),
            placed.get(s).map(|v| v.iter().collect::<Vec<_>>())
        );
    }
}
