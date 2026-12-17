//! Writes a world's known hazards: the harmful hot spots and walk-on spell traps its server
//! places in interior cells, from the server's world rows and the world's dats.
//!
//! Usage: `hazard_map ROWS_DIR DAT_DIR OUT.tsv WORLD [--gdle] [--talk TALK.tsv]`. `ROWS_DIR` is what Empyrean's
//! `empyrean-world-db rows <world.pack> <folder>` writes; `WORLD` names the world in the list's
//! header. A hot spot counts when its damage is above 0 (health, stamina and mana drains among
//! them) and it is hot. A pressure plate counts when walking on it casts a spell the world's spell
//! table doesn't mark beneficial: its own, or that of the switch, plate or door it is linked under
//! (the ActivationTarget chain). A caster casts through its activation emote or its Spell, each
//! where its ActivationResponse names it, as ACE does. `--gdle` reads the rows as GDLE does (the
//! AC1999 server): every damaging hot spot is hot, a plate casts only its Spell, and a switch casts
//! its Spell and its activation emote whatever its ActivationResponse says. Each row's radius is
//! the setup's own (its sorting sphere, cylinders or parts' boxes) times the weenie's default scale.
//! `--talk` also writes each harmful hot spot's hurt line (its ActivationTalk) and kind.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use pyreal_assets::{Decode, GfxObj, Setup, SpellTable};
use pyreal_dat::{DbType, RetailDatStore};
use pyreal_primitives::DataId;

fn read<T: Decode>(store: &RetailDatStore, kind: DbType, id: DataId) -> Option<T> {
    let bytes = store.read_typed(kind, id).ok()?;
    T::decode_payload_in(store.era_of(id), id, &bytes).ok()
}

/// A hazard's kind, from the server's damage type.
fn kind_of(damage_type: i64) -> &'static str {
    match damage_type {
        1 => "slash",
        2 => "pierce",
        4 => "bludgeon",
        8 => "cold",
        0x10 => "fire",
        0x20 => "acid",
        0x40 => "lightning",
        0x80 => "health",
        0x100 => "stamina",
        0x200 => "mana",
        0x400 => "nether",
        _ => "harm",
    }
}

/// How far a setup reaches level from its origin, metres.
fn reach(store: &RetailDatStore, setup: u32, cache: &mut BTreeMap<u32, f32>) -> f32 {
    if let Some(r) = cache.get(&setup) {
        return *r;
    }
    let r = read::<Setup>(store, DbType::Setup, DataId(setup)).map_or(0.0, |s| {
        let mut r = s.sorting_sphere.radius;
        for c in &s.cylspheres {
            r = r.max(c.radius);
        }
        if r <= 0.0 {
            for p in &s.parts {
                if let Some(g) = read::<GfxObj>(store, DbType::GfxObj, *p) {
                    let b = pyreal_world_data::setup::gfx_bound_box(&g);
                    let x = b.min.x.abs().max(b.max.x.abs());
                    let y = b.min.y.abs().max(b.max.y.abs());
                    r = r.max(pyreal_primitives::num::math::hypotf(x, y));
                }
            }
        }
        r
    });
    cache.insert(setup, r);
    r
}

fn int(t: &toml::Table, section: &str, key: &str) -> Option<i64> {
    t.get(section)?.get(key)?.as_integer()
}

/// What one weenie class does to someone who walks into it, or what it casts when activated.
struct Class {
    ty: String,
    /// The hot spot's damage kind, when it is a harmful hot spot.
    hot: Option<&'static str>,
    /// Whether activating it casts a harmful spell on the activator.
    casts: bool,
    name: String,
    setup: u32,
    scale: f32,
}

/// One placement: its class, cell, origin and the guid of what it is linked under.
struct Placed {
    class: i64,
    cell: i64,
    at: [f64; 3],
    parent: Option<i64>,
}

/// Activation response bits.
const EMOTE: i64 = 0x800;
const CAST_SPELL: i64 = 0x1000;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let rows = Path::new(&a[1]);
    let dir = Path::new(&a[2]);
    let out = Path::new(&a[3]);
    let world = &a[4];
    let gdle = a.iter().any(|f| f == "--gdle");
    let talk_out = a
        .iter()
        .position(|f| f == "--talk")
        .and_then(|i| a.get(i + 1));
    let mut talk = std::collections::BTreeSet::new();
    let store = if pyreal_dat::holds_modern_dats(dir) {
        RetailDatStore::open_dir(dir)
    } else {
        RetailDatStore::open_classic_dir(dir)
    }
    .expect("dats");
    let table =
        read::<SpellTable>(&store, DbType::SpellTable, DataId(0x0E00_000E)).expect("spells");
    let harmful = |id: i64| {
        u32::try_from(id)
            .ok()
            .and_then(|id| table.spells.get(&id))
            .is_some_and(|s| s.bitfield & 4 == 0)
    };

    let mut classes: BTreeMap<i64, Class> = BTreeMap::new();
    let mut files: Vec<_> = std::fs::read_dir(rows.join("weenie"))
        .expect("weenie rows")
        .flatten()
        .map(|e| e.path())
        .collect();
    files.sort();
    for f in files {
        let text = std::fs::read_to_string(&f).expect("weenie file");
        if !["HotSpot", "PressurePlate", "Switch", "Door", "Spell"]
            .iter()
            .any(|k| text.contains(k))
        {
            continue;
        }
        let doc: toml::Table = text.parse().expect("weenie toml");
        for w in doc
            .get("weenie")
            .and_then(|w| w.as_array())
            .into_iter()
            .flatten()
        {
            let Some(w) = w.as_table() else { continue };
            let class = w
                .get("class")
                .and_then(toml::Value::as_integer)
                .unwrap_or(0);
            let ty = w.get("type").and_then(toml::Value::as_str).unwrap_or("");
            if matches!(ty, "Creature" | "Vendor" | "Admin" | "Cow") {
                continue;
            }
            let is_hot = w
                .get("bool")
                .and_then(|b| b.get("IsHot"))
                .and_then(toml::Value::as_bool)
                .unwrap_or(false);
            let damage = int(w, "int", "Damage").unwrap_or(0);
            let hot = (ty == "HotSpot" && damage > 0 && (is_hot || gdle))
                .then(|| kind_of(int(w, "int", "DamageType").unwrap_or(0)));
            let response = int(w, "int", "ActivationResponse").unwrap_or(0);
            let emote_casts = w
                .get("emote")
                .and_then(|e| e.as_array())
                .into_iter()
                .flatten()
                .filter(|e| e.get("category").and_then(toml::Value::as_str) == Some("Activation"))
                .flat_map(|e| {
                    e.get("action")
                        .and_then(|x| x.as_array())
                        .into_iter()
                        .flatten()
                })
                .any(|act| {
                    act.get("type")
                        .and_then(toml::Value::as_str)
                        .is_some_and(|t| t.starts_with("CastSpell"))
                        && act
                            .get("spell_id")
                            .and_then(toml::Value::as_integer)
                            .is_some_and(harmful)
                });
            let spell_casts = int(w, "did", "Spell").is_some_and(harmful);
            let casts = if gdle {
                match ty {
                    "PressurePlate" => response & CAST_SPELL != 0 && spell_casts,
                    _ => spell_casts || emote_casts,
                }
            } else {
                (response & EMOTE != 0 && emote_casts)
                    || (response & CAST_SPELL != 0 && spell_casts)
            };
            if let (Some(kind), Some(line)) = (
                hot,
                w.get("string")
                    .and_then(|s| s.get("ActivationTalk"))
                    .and_then(toml::Value::as_str),
            ) {
                talk.insert(format!("{kind}\t{line}"));
            }
            if hot.is_none() && !casts && !matches!(ty, "PressurePlate" | "Switch" | "Door") {
                continue;
            }
            let name = w
                .get("string")
                .and_then(|s| s.get("Name"))
                .and_then(toml::Value::as_str)
                .unwrap_or("")
                .to_owned();
            let setup = int(w, "did", "Setup").unwrap_or(0);
            let scale = w
                .get("float")
                .and_then(|f| f.get("DefaultScale"))
                .and_then(toml::Value::as_float)
                .unwrap_or(1.0);
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            classes.insert(
                class,
                Class {
                    ty: ty.to_owned(),
                    hot,
                    casts,
                    name,
                    setup: setup as u32,
                    scale: scale as f32,
                },
            );
        }
    }

    let mut lines = BTreeMap::new();
    let mut cache = BTreeMap::new();
    let mut blocks: Vec<_> = std::fs::read_dir(rows.join("landblock"))
        .expect("landblock rows")
        .flatten()
        .map(|e| e.path())
        .collect();
    blocks.sort();
    for f in blocks {
        let doc: toml::Table = std::fs::read_to_string(&f)
            .expect("landblock file")
            .parse()
            .expect("landblock toml");
        let mut placed: BTreeMap<i64, Placed> = BTreeMap::new();
        let mut parents: BTreeMap<i64, i64> = BTreeMap::new();
        for p in doc
            .get("placement")
            .and_then(|p| p.as_array())
            .into_iter()
            .flatten()
        {
            let get = |k: &str| p.get(k).and_then(toml::Value::as_integer).unwrap_or(0);
            let at: Vec<f64> = p
                .get("at")
                .and_then(|a| a.as_array())
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_float().or_else(|| v.as_integer().map(|i| i as f64)))
                .collect();
            let [x, y, z] = at[..] else { continue };
            for l in p
                .get("links")
                .and_then(|l| l.as_array())
                .into_iter()
                .flatten()
            {
                if let Some(child) = l.get("child").and_then(toml::Value::as_integer) {
                    parents.insert(child, get("guid"));
                }
            }
            placed.insert(
                get("guid"),
                Placed {
                    class: get("class"),
                    cell: get("cell"),
                    at: [x, y, z],
                    parent: None,
                },
            );
        }
        for (child, parent) in parents {
            if let Some(p) = placed.get_mut(&child) {
                p.parent = Some(parent);
            }
        }
        // The caster a placement's activation reaches: itself, then up its links.
        let caster = |p: &Placed| -> Option<&Class> {
            let mut at = p;
            for _ in 0..4 {
                let c = classes.get(&at.class);
                if c.is_some_and(|c| c.casts) {
                    return c;
                }
                at = placed.get(&at.parent?)?;
                let ty = classes.get(&at.class).map(|c| c.ty.as_str());
                if !matches!(ty, Some("Switch" | "PressurePlate" | "Door")) {
                    return None;
                }
            }
            None
        };
        for p in placed.values() {
            if p.cell & 0xFFFF < 0x100 {
                continue;
            }
            let own = classes.get(&p.class);
            let (kind, name) = if let Some(c) = own.filter(|c| c.hot.is_some()) {
                (c.hot.unwrap_or("harm"), c.name.as_str())
            } else if own.is_some_and(|c| c.ty == "PressurePlate") {
                match caster(p) {
                    Some(c) => ("spell", c.name.as_str()),
                    None => continue,
                }
            } else {
                continue;
            };
            let Some(own) = own else { continue };
            let radius = reach(&store, own.setup, &mut cache) * own.scale;
            let [x, y, z] = p.at;
            let (cell, class) = (p.cell, p.class);
            lines.insert(
                (cell, class, format!("{x:.2} {y:.2}")),
                format!(
                    "0x{cell:08X}\t{x:.2}\t{y:.2}\t{z:.2}\t{radius:.2}\t{kind}\t{class}\t{name}"
                ),
            );
        }
    }
    let mut text = String::new();
    let _ = writeln!(text, "# {world}.");
    let _ = writeln!(
        text,
        "# The harmful hot spots and walk-on spell traps its server places in interior cells."
    );
    let _ = writeln!(
        text,
        "# Written by tools/engine-view/examples/hazard_map.rs; do not edit."
    );
    let _ = writeln!(text, "# cell\tx\ty\tz\tradius\tkind\twcid\tname");
    for l in lines.values() {
        let _ = writeln!(text, "{l}");
    }
    std::fs::write(out, text).expect("write");
    if let Some(path) = talk_out {
        let mut text = String::new();
        let _ = writeln!(
            text,
            "# {world}: each harmful hot spot's hurt line, %i its damage."
        );
        let _ = writeln!(text, "# kind\tline");
        for l in &talk {
            let _ = writeln!(text, "{l}");
        }
        std::fs::write(path, text).expect("write talk");
    }
    println!("{} hazards written to {}", lines.len(), out.display());
}
