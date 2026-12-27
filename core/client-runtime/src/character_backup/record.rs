//! The record: everything the world holds of the character in it and of every item it carries,
//! as one JSON value. `docs/character-backup.md` describes it.

use std::collections::{BTreeMap, BTreeSet};

use pyreal_client_model::weenie::Weenie;
use pyreal_client_model::World;
use pyreal_primitives::ObjectId;
use pyreal_protocol::types::qualities::PropertyTables;
use pyreal_protocol::types::space::PositionWire;
use pyreal_protocol::types::PublicWeenieDesc;
use serde_json::{json, Map, Value};

use super::names;

/// The record's `format`.
pub const FORMAT: &str = "pyreal-character-backup";

/// The version of the record's layout this build writes. A reader keeps to the fields it knows.
pub const FORMAT_VERSION: u32 = 1;

/// Where a record came from: the world, the connection and the client.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct About {
    /// The world's name from `Login_WorldInfo`; empty when it sent none.
    pub world: String,
    pub host: String,
    pub port: u32,
    /// The era the world plays (`eor`, `infiltration`, `launch`...).
    pub era: String,
    /// `1999` for the November 1999 client's wire, else `later`.
    pub wire: String,
    pub account: String,
    pub client_version: String,
}

/// When a record is made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Occasion {
    /// A short while after the character came into the world.
    LogIn,
    /// Every minute while the character stays in the world.
    Periodic,
    /// As the character left it, before the world was cleared.
    LogOut(Left),
}

/// How the character left the world.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Left {
    /// The server answered Log Out.
    LoggedOff,
    /// The session went back to the character list.
    CharacterSelect,
    /// The connection was lost or closed.
    Disconnected,
    /// The next character's entry found this one still in the world.
    NextCharacter,
    /// The front end ended the session.
    SessionEnded,
    /// The client is closing.
    Exit,
}

impl Occasion {
    /// The word for it in the record and in the file name.
    #[must_use]
    pub fn word(self) -> &'static str {
        match self {
            Self::LogIn => "log-in",
            Self::Periodic => "periodic",
            Self::LogOut(_) => "log-out",
        }
    }
}

impl Left {
    #[must_use]
    pub fn word(self) -> &'static str {
        match self {
            Self::LoggedOff => "logged-off",
            Self::CharacterSelect => "character-select",
            Self::Disconnected => "disconnected",
            Self::NextCharacter => "next-character",
            Self::SessionEnded => "session-ended",
            Self::Exit => "exit",
        }
    }
}

/// The record of the character in `world`, made at `wall` (Unix seconds) and `now` (the local
/// clock enchantments are timed by); `None` with no character in the world. `rest` is called after
/// each item, for a thread that takes its time.
#[must_use]
pub fn record(
    world: &World,
    about: &About,
    occasion: Occasion,
    wall: u64,
    now: f64,
    rest: &mut dyn FnMut(),
) -> Option<Value> {
    let player = world.player?;
    let me = world.weenie(player)?;
    let items: Vec<Value> = carried(world, player)
        .into_iter()
        .filter_map(|c| {
            rest();
            item(world, &c)
        })
        .collect();
    let full = items
        .iter()
        .filter(|i| i["assessment"]["state"] == "full")
        .count();
    let counts = json!({
        "items": items.len(),
        "assessed": full,
        "name_only": items.len() - full,
    });
    let mut occasion_json = json!({ "kind": occasion.word() });
    if let Occasion::LogOut(left) = occasion {
        occasion_json["left_by"] = json!(left.word());
    }
    let offset = crate::platform::clock::local_utc_offset_secs(i64::try_from(wall).unwrap_or(0));
    Some(json!({
        "format": FORMAT,
        "format_version": FORMAT_VERSION,
        "written_at": utc_text(wall),
        "written_at_unix": wall,
        "utc_offset_seconds": offset,
        "occasion": occasion_json,
        "client": { "name": "Pyreal", "version": about.client_version },
        "world": {
            "name": about.world,
            "host": about.host,
            "port": about.port,
            "era": about.era,
            "wire": about.wire,
        },
        "account": about.account,
        "character": character(world, me, now),
        "counts": counts,
        "items": items,
    }))
}

// ---- the character ----------------------------------------------------------------------------

fn character(world: &World, me: &Weenie, now: f64) -> Value {
    let q = me.qualities.as_ref();
    let mut props = Props::default();
    props.add_description(&me.pwd);
    if let Some(q) = q {
        props.add_qualities(q);
    }
    let int = |id: u32| props.int.get(&id).copied();
    let int64 = |id: u32| props.int64.get(&id).copied();
    let system = &world.player_system;
    let mut out = Map::new();
    out.insert("id".into(), json!(me.id.0));
    out.insert("name".into(), json!(me.pwd.name));
    out.insert("weenie_class_id".into(), json!(me.pwd.wcid));
    out.insert("weenie_type".into(), json!(q.map(|q| q.weenie_type)));
    out.insert(
        "summary".into(),
        json!({
            "level": int(25),
            "total_experience": int64(1),
            "unassigned_experience": int64(2),
            "skill_credits": int(24),
            "heritage_group": int(188),
            "gender": int(113),
            "luminance": int64(6),
        }),
    );
    out.insert("attributes".into(), attributes(q));
    out.insert("vitals".into(), vitals(q));
    out.insert("skills".into(), skills(q));
    out.insert("properties".into(), props.to_json());
    out.insert("spell_book".into(), spell_book(world, q));
    out.insert(
        "enchantments".into(),
        q.map_or_else(|| json!([]), |q| enchantments(world, &q.enchantments, now)),
    );
    out.insert(
        "spell_bars".into(),
        json!(system
            .spell_tabs
            .iter()
            .map(|bar| bar.iter().map(|s| spell_ref(world, *s)).collect::<Vec<_>>())
            .collect::<Vec<_>>()),
    );
    out.insert(
        "shortcuts".into(),
        json!(system
            .shortcuts
            .iter()
            .flatten()
            .map(|s| json!({
                "index": s.index,
                "object_id": s.object_id.0,
                "spell_id": s.spell_id,
            }))
            .collect::<Vec<_>>()),
    );
    out.insert(
        "desired_components".into(),
        json!(system
            .desired_comps
            .iter()
            .map(|(wcid, n)| json!({ "weenie_class_id": wcid, "amount": n }))
            .collect::<Vec<_>>()),
    );
    out.insert("spell_filters".into(), json!(system.spell_filters));
    out.insert("options".into(), options(world));
    out.insert(
        "titles".into(),
        json!({
            "current": system.social.display_title,
            "known": system.social.titles,
        }),
    );
    out.insert(
        "friends".into(),
        json!(system
            .social
            .friends
            .iter()
            .map(|f| json!({ "id": f.id.0, "name": f.name }))
            .collect::<Vec<_>>()),
    );
    out.insert(
        "squelches".into(),
        json!({
            "accounts": system.social.squelched_accounts.keys().collect::<Vec<_>>(),
            "characters": system
                .social
                .squelched_characters
                .iter()
                .map(|(id, s)| json!({
                    "id": id.0,
                    "name": s.name,
                    "message_types": s.squelch_msgs,
                }))
                .collect::<Vec<_>>(),
        }),
    );
    out.insert("allegiance".into(), allegiance(world, me.id));
    out.insert("fellowship".into(), fellowship(world));
    out.insert("house".into(), house(world));
    out.insert(
        "contracts".into(),
        json!(world
            .contracts
            .trackers
            .values()
            .map(|c| json!({
                "contract_id": c.contract_id,
                "stage": c.contract_stage,
                "seconds_until_done": c.time_when_done,
                "seconds_until_repeats": c.time_when_repeats,
            }))
            .collect::<Vec<_>>()),
    );
    out.insert("quests".into(), Value::Null);
    Value::Object(out)
}

/// ACE's attribute ids, in order.
const ATTRIBUTES: [(u32, &str); 6] = [
    (1, "Strength"),
    (2, "Endurance"),
    (3, "Quickness"),
    (4, "Coordination"),
    (5, "Focus"),
    (6, "Self"),
];

fn attributes(q: Option<&pyreal_client_model::qualities::Qualities>) -> Value {
    let Some(c) = q.and_then(|q| q.attributes.as_ref()) else {
        return json!([]);
    };
    let all = [
        c.strength,
        c.endurance,
        c.quickness,
        c.coordination,
        c.focus,
        c.self_,
    ];
    json!(ATTRIBUTES
        .iter()
        .zip(all)
        .filter_map(|((id, name), a)| a.map(|a| json!({
            "id": id,
            "name": name,
            "init_level": a.init_level,
            "level_from_cp": a.level_from_cp,
            "cp_spent": a.cp_spent,
            "base": a.init_level + a.level_from_cp,
        })))
        .collect::<Vec<_>>())
}

fn vitals(q: Option<&pyreal_client_model::qualities::Qualities>) -> Value {
    let Some(c) = q.and_then(|q| q.attributes.as_ref()) else {
        return json!([]);
    };
    // ACE's `PropertyAttribute2nd`: the maximum's id.
    let all = [
        (1, "MaxHealth", c.health),
        (3, "MaxStamina", c.stamina),
        (5, "MaxMana", c.mana),
    ];
    json!(all
        .iter()
        .filter_map(|(id, name, v)| v.map(|v| json!({
            "id": id,
            "name": name,
            "init_level": v.attribute.init_level,
            "level_from_cp": v.attribute.level_from_cp,
            "cp_spent": v.attribute.cp_spent,
            "current_level": v.current_level,
        })))
        .collect::<Vec<_>>())
}

/// ACE's `SkillAdvancementClass`.
fn training(sac: u32) -> &'static str {
    match sac {
        1 => "Untrained",
        2 => "Trained",
        3 => "Specialized",
        _ => "Inactive",
    }
}

fn skills(q: Option<&pyreal_client_model::qualities::Qualities>) -> Value {
    let Some(skills) = q.and_then(|q| q.skills.as_ref()) else {
        return json!([]);
    };
    json!(skills
        .iter()
        .map(|(id, s)| json!({
            "id": id,
            "name": names::name(names::SKILL, *id),
            "sac": s.sac,
            "training": training(s.sac),
            "init_level": s.init_level,
            "level_from_pp": s.level_from_pp,
            "pp": s.pp,
            "resistance_at_last_check": s.resistance_of_last_check,
        }))
        .collect::<Vec<_>>())
}

fn spell_name(world: &World, spell: u32) -> Option<String> {
    world
        .magic
        .spell_table
        .as_ref()
        .and_then(|t| t.spells.get(&spell))
        .map(|s| s.name.clone())
}

fn spell_ref(world: &World, spell: u32) -> Value {
    json!({ "id": spell, "name": spell_name(world, spell) })
}

fn spell_book(world: &World, q: Option<&pyreal_client_model::qualities::Qualities>) -> Value {
    let Some(book) = q.and_then(|q| q.spell_book.as_ref()) else {
        return json!([]);
    };
    json!(book
        .iter()
        .map(|(id, page)| json!({
            "id": id,
            "name": spell_name(world, *id),
            "probability": page.casting_likelihood,
        }))
        .collect::<Vec<_>>())
}

fn enchantments(world: &World, r: &pyreal_rules::enchant::EnchantmentRegistry, now: f64) -> Value {
    let lists = [
        ("multiplicative", &r.mult_list),
        ("additive", &r.add_list),
        ("cooldown", &r.cooldown_list),
    ];
    let mut out = Vec::new();
    let mut put = |list: &str, e: &pyreal_rules::enchant::Enchantment| {
        let spell = e.id & 0xFFFF;
        let remaining = (e.duration >= 0.0).then(|| (e.start_time + e.duration - now).max(0.0));
        out.push(json!({
            "list": list,
            "spell_id": spell,
            "name": spell_name(world, spell),
            "layer": e.id >> 16,
            "category": e.spell_category,
            "power_level": e.power_level,
            "duration": e.duration,
            "seconds_remaining": remaining,
            "caster": e.caster.0,
            "degrade_modifier": e.degrade_modifier,
            "degrade_limit": e.degrade_limit,
            "stat_mod_type": e.smod.kind,
            "stat_mod_key": e.smod.key,
            "stat_mod_value": e.smod.value,
            "spell_set_id": e.spell_set_id,
        }));
    };
    for (list, entries) in lists {
        for e in entries {
            put(list, e);
        }
    }
    if let Some(v) = &r.vitae {
        put("vitae", v);
    }
    json!(out)
}

fn options(world: &World) -> Value {
    use pyreal_client_model::player::{OptionWord, PLAYER_OPTIONS};
    let o = &world.player_system.options;
    let set: Map<String, Value> = PLAYER_OPTIONS
        .iter()
        .map(|(name, word, bit)| {
            let w = match word {
                OptionWord::One => o.options,
                OptionWord::Two => o.options2,
            };
            ((*name).to_owned(), json!(w & bit != 0))
        })
        .collect();
    let gameplay = world
        .player_system
        .module
        .as_ref()
        .and_then(|m| m.gameplay_options.as_ref())
        .and_then(|g| {
            let mut w = pyreal_protocol::archive::Writer::new();
            g.write(&mut w).ok()?;
            Some(hex(&w.into_inner()))
        });
    json!({
        "options1": o.options,
        "options2": o.options2,
        "named": set,
        "timestamp_format": world.player_system.timestamp_format,
        "gameplay_options_hex": gameplay,
    })
}

fn allegiance(world: &World, me: ObjectId) -> Value {
    let a = &world.allegiance;
    let Some(monarch) = a.monarch else {
        return Value::Null;
    };
    let member = |id: ObjectId| {
        a.data.get(&id).map_or_else(
            || json!({ "id": id.0 }),
            |d| {
                json!({
                    "id": d.id.0,
                    "name": d.name,
                    "rank": d.rank,
                    "level": d.level,
                    "heritage_group": d.hg,
                    "gender": d.gender,
                    "loyalty": d.loyalty,
                    "leadership": d.leadership,
                    "cp_tithed": d.cp_tithed,
                    "cp_cached": d.cp_cached,
                })
            },
        )
    };
    json!({
        "monarch": member(monarch),
        "patron": a.patrons.get(&me).map(|p| member(*p)),
        "self": member(me),
        "vassals": a.vassals.get(&me).map_or_else(Vec::new, |v| v.iter().map(|id| member(*id)).collect()),
        "total_members": a.total_members,
        "total_vassals": a.total_vassals,
    })
}

fn fellowship(world: &World) -> Value {
    let Some(f) = &world.fellowship else {
        return Value::Null;
    };
    json!({
        "name": f.name,
        "leader": f.leader.0,
        "share_xp": f.share_xp,
        "even_xp_split": f.even_xp_split,
        "open": f.open_fellow,
        "locked": f.locked,
        "members": f.members.iter().map(|(id, m)| json!({
            "id": id.0,
            "name": m.name,
            "level": m.level,
        })).collect::<Vec<_>>(),
    })
}

fn house(world: &World) -> Value {
    let Some(h) = &world.house else {
        return Value::Null;
    };
    json!({
        "house_type": h.house_type,
        "buy_time": h.buy_time,
        "rent_time": h.rent_time,
        "maintenance_free": h.maintenance_free,
        "position": position(&h.position),
    })
}

// ---- the items --------------------------------------------------------------------------------

/// One carried item and where it is.
struct Carried {
    id: ObjectId,
    place: &'static str,
    container: Option<ObjectId>,
    placement: Option<usize>,
}

/// Everything the character carries: worn and wielded, the main pack in its order, then each
/// side pack followed by its contents. Anything else the world says the character holds comes
/// last.
fn carried(world: &World, player: ObjectId) -> Vec<Carried> {
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    let mut push = |out: &mut Vec<Carried>, c: Carried| {
        if c.id != player && seen.insert(c.id) {
            out.push(c);
        }
    };
    if let Some(inv) = world.inventory(player) {
        for p in &inv.placements {
            push(
                &mut out,
                Carried {
                    id: p.iid,
                    place: "equipped",
                    container: None,
                    placement: None,
                },
            );
        }
        for (i, id) in inv.items.iter().enumerate() {
            push(
                &mut out,
                Carried {
                    id: *id,
                    place: "main_pack",
                    container: Some(player),
                    placement: Some(i),
                },
            );
        }
        for (i, pack) in inv.containers.iter().enumerate() {
            push(
                &mut out,
                Carried {
                    id: *pack,
                    place: "side_pack",
                    container: Some(player),
                    placement: Some(i),
                },
            );
            for (j, id) in world
                .inventory(*pack)
                .into_iter()
                .flat_map(|p| p.items.iter())
                .enumerate()
            {
                push(
                    &mut out,
                    Carried {
                        id: *id,
                        place: "in_side_pack",
                        container: Some(*pack),
                        placement: Some(j),
                    },
                );
            }
        }
    }
    let rest: Vec<(ObjectId, Option<ObjectId>, Option<ObjectId>)> = world
        .tables
        .weenies
        .iter()
        .filter(|(id, _)| *id != player && world.top_owner(*id) == player)
        .map(|(id, w)| (id, w.pwd.container_id, w.pwd.wielder_id))
        .collect();
    for (id, container, wielder) in rest {
        let place = match (container, wielder) {
            (_, Some(w)) if w == player => "equipped",
            (Some(c), _) if c == player => "main_pack",
            _ => "in_side_pack",
        };
        push(
            &mut out,
            Carried {
                id,
                place,
                container: container.filter(|c| c.0 != 0),
                placement: None,
            },
        );
    }
    out
}

/// One carried item: with an assessment, kept or from this session, everything the client has of
/// it; without one, its name and where it is.
fn item(world: &World, c: &Carried) -> Option<Value> {
    let w = world.weenie(c.id)?;
    let mut out = Map::new();
    out.insert("id".into(), json!(c.id.0));
    out.insert("name".into(), json!(w.pwd.name));
    out.insert("place".into(), json!(c.place));
    out.insert("container".into(), json!(c.container.map(|c| c.0)));
    out.insert("placement".into(), json!(c.placement));
    details(world, c.id, Some(w), &mut out);
    Some(Value::Object(out))
}

/// What the client knows of the item `id` beyond its name, into `out`: with an assessment,
/// everything it has (the public description only while `w`, the item, is in the world).
fn details(world: &World, id: ObjectId, w: Option<&Weenie>, out: &mut Map<String, Value>) {
    // An item of the account's storage not in view has the answer kept for the account.
    let stored = world.appraisal.account.entries.get(&id);
    let profile = world
        .appraisal
        .get(id)
        .or_else(|| stored.map(|k| &k.profile));
    let origin = world.appraisal.origin(id).or_else(|| {
        stored.map(|k| pyreal_client_model::appraisal::Origin {
            remembered: true,
            assessed: k.assessed,
            ..Default::default()
        })
    });
    let Some(p) = profile.filter(|p| p.success_flag != 0) else {
        let state = if profile.is_some() { "failed" } else { "none" };
        out.insert("assessment".into(), json!({ "state": state }));
        return;
    };
    let mut props = Props::default();
    props.add_tables(&p.tables);
    if let Some(w) = w {
        props.add_description(&w.pwd);
        if let Some(q) = &w.qualities {
            props.add_qualities(q);
        }
        out.insert("weenie_class_id".into(), json!(w.pwd.wcid));
        out.insert("wielder".into(), json!(w.pwd.wielder_id.map(|x| x.0)));
        out.insert("equipped_location".into(), json!(w.pwd.location));
    }
    out.insert(
        "assessment".into(),
        json!({
            "state": "full",
            "assessed_at_unix": origin.map(|o| o.assessed).filter(|t| *t != 0),
            "from_earlier_visit": origin.map(|o| o.remembered),
            "changed_since": origin.map(|o| o.changed),
        }),
    );
    if let Some(w) = w {
        out.insert("description".into(), description(&w.pwd));
    }
    out.insert("properties".into(), props.to_json());
    if let Some(book) = &p.spell_book {
        out.insert(
            "spells".into(),
            json!(book
                .iter()
                .map(|s| spell_ref(world, s & 0xFFFF))
                .collect::<Vec<_>>()),
        );
    }
    if let Some(a) = &p.armor_profile {
        out.insert(
            "armor".into(),
            json!({
                "mod_vs_slash": a.mod_vs_slash,
                "mod_vs_pierce": a.mod_vs_pierce,
                "mod_vs_bludgeon": a.mod_vs_bludgeon,
                "mod_vs_cold": a.mod_vs_cold,
                "mod_vs_fire": a.mod_vs_fire,
                "mod_vs_acid": a.mod_vs_acid,
                "mod_vs_nether": a.mod_vs_nether,
                "mod_vs_electric": a.mod_vs_electric,
            }),
        );
    }
    if let Some(x) = &p.weapon_profile {
        out.insert(
            "weapon".into(),
            json!({
                "damage_type": x.damage_type,
                "weapon_time": x.weapon_time,
                "weapon_skill": x.weapon_skill,
                "weapon_skill_name": names::name(names::SKILL, x.weapon_skill),
                "damage": x.weapon_damage,
                "damage_variance": x.damage_variance,
                "damage_mod": x.damage_mod,
                "weapon_length": x.weapon_length,
                "max_velocity": x.max_velocity,
                "weapon_offense": x.weapon_offense,
            }),
        );
    }
    if let Some(h) = &p.hook_profile {
        out.insert(
            "hook".into(),
            json!({
                "bitfield": h.bitfield,
                "valid_locations": h.valid_locations,
                "ammo_type": h.ammo_type,
            }),
        );
    }
    if let Some(b) = &p.base_armor {
        out.insert("base_armor".into(), json!(b));
    }
    out.insert(
        "enchantment_bits".into(),
        json!({
            "armor": p.armor_enchantment,
            "weapon": p.weapon_enchantment,
            "resist": p.resist_enchantment,
        }),
    );
}

/// `parts` into `record` under `server_data`, each item a part lists by `id` (in its `items`)
/// with what the client knows of it, as a carried item is. `rest` as in [`record`].
pub fn add_parts(
    record: &mut Value,
    world: &World,
    parts: &super::gather::Parts,
    rest: &mut dyn FnMut(),
) {
    if parts.is_empty() {
        return;
    }
    let mut data = Map::new();
    for (name, part) in parts {
        let mut part = Value::clone(part);
        if let Some(items) = part.get_mut("items").and_then(Value::as_array_mut) {
            for i in items.iter_mut().filter_map(Value::as_object_mut) {
                let Some(id) = i.get("id").and_then(Value::as_u64) else {
                    continue;
                };
                let id = ObjectId(u32::try_from(id).unwrap_or(0));
                rest();
                details(world, id, world.weenie(id), i);
            }
        }
        data.insert(name.clone(), part);
    }
    record["server_data"] = Value::Object(data);
}

/// The public description every item has, assessed or not.
fn description(d: &PublicWeenieDesc) -> Value {
    json!({
        "name": d.name,
        "plural_name": d.plural_name,
        "weenie_class_id": d.wcid,
        "icon": d.icon_id,
        "icon_overlay": d.icon_overlay_id,
        "icon_underlay": d.icon_underlay_id,
        "item_type": d.obj_type,
        "bitfield": d.bitfield,
        "value": d.value,
        "burden": d.burden,
        "stack_size": d.stack_size,
        "max_stack_size": d.max_stack_size,
        "structure": d.structure,
        "max_structure": d.max_structure,
        "items_capacity": d.items_capacity,
        "containers_capacity": d.containers_capacity,
        "valid_locations": d.valid_locations,
        "location": d.location,
        "priority": d.priority,
        "material_type": d.material_type,
        "workmanship": d.workmanship,
        "spell_id": d.spell_id,
        "useability": d.useability,
        "ammo_type": d.ammo_type,
        "container": d.container_id.map(|x| x.0),
        "wielder": d.wielder_id.map(|x| x.0),
    })
}

// ---- properties -------------------------------------------------------------------------------

/// One object's properties by table, later sources over earlier ones.
#[derive(Default)]
struct Props {
    int: BTreeMap<u32, i32>,
    int64: BTreeMap<u32, i64>,
    bool: BTreeMap<u32, bool>,
    float: BTreeMap<u32, f64>,
    string: BTreeMap<u32, String>,
    did: BTreeMap<u32, u32>,
    iid: BTreeMap<u32, u32>,
    position: BTreeMap<u32, PositionWire>,
}

impl Props {
    /// An assessment's tables.
    fn add_tables(&mut self, t: &PropertyTables) {
        for (k, v) in t.ints.iter().flat_map(|h| &h.entries) {
            self.int.insert(*k, *v);
        }
        for (k, v) in t.int64s.iter().flat_map(|h| &h.entries) {
            self.int64.insert(*k, *v);
        }
        for (k, v) in t.bools.iter().flat_map(|h| &h.entries) {
            self.bool.insert(*k, *v != 0);
        }
        for (k, v) in t.floats.iter().flat_map(|h| &h.entries) {
            self.float.insert(*k, *v);
        }
        for (k, v) in t.strings.iter().flat_map(|h| &h.entries) {
            self.string.insert(*k, v.clone());
        }
        for (k, v) in t.dids.iter().flat_map(|h| &h.entries) {
            self.did.insert(*k, *v);
        }
        for (k, v) in t.iids.iter().flat_map(|h| &h.entries) {
            self.iid.insert(*k, v.0);
        }
        for (k, v) in t.positions.iter().flat_map(|h| &h.entries) {
            self.position.insert(*k, *v);
        }
    }

    /// The tables the world keeps for an object, the player's from its description message.
    fn add_qualities(&mut self, q: &pyreal_client_model::qualities::Qualities) {
        self.int
            .extend(q.ints.iter().flatten().map(|(k, v)| (*k, *v)));
        self.int64
            .extend(q.int64s.iter().flatten().map(|(k, v)| (*k, *v)));
        self.bool
            .extend(q.bools.iter().flatten().map(|(k, v)| (*k, *v)));
        self.float
            .extend(q.floats.iter().flatten().map(|(k, v)| (*k, *v)));
        self.string
            .extend(q.strings.iter().flatten().map(|(k, v)| (*k, v.clone())));
        self.did
            .extend(q.dids.iter().flatten().map(|(k, v)| (*k, v.0)));
        self.iid
            .extend(q.iids.iter().flatten().map(|(k, v)| (*k, v.0)));
        self.position
            .extend(q.positions.iter().flatten().map(|(k, v)| (*k, *v)));
    }

    /// What the public description says, under the property it is.
    fn add_description(&mut self, d: &PublicWeenieDesc) {
        let ints = [
            (1, Some(d.obj_type)),
            (5, d.burden.map(u32::from)),
            (6, d.items_capacity.map(u32::from)),
            (7, d.containers_capacity.map(u32::from)),
            (9, d.valid_locations),
            (10, d.location),
            (4, d.priority),
            (11, d.max_stack_size.map(u32::from)),
            (12, d.stack_size.map(u32::from)),
            (16, d.useability),
            (18, d.effects),
            (19, d.value),
            (50, d.ammo_type.map(u32::from)),
            (51, d.combat_use.map(u32::from)),
            (91, d.max_structure.map(u32::from)),
            (92, d.structure.map(u32::from)),
            (94, d.target_type),
            (95, d.blip_color.map(u32::from)),
            (131, d.material_type),
            (133, d.radar_enum.map(u32::from)),
            (151, d.hook_type.map(u32::from)),
            (152, d.hook_item_types),
            (280, d.cooldown_id),
        ];
        for (k, v) in ints {
            if let Some(v) = v {
                self.int.insert(k, v.cast_signed());
            }
        }
        if let Some(w) = d.workmanship.filter(|w| w.fract() == 0.0 && *w > 0.0) {
            self.int.insert(105, pyreal_primitives::num::to_i32(w));
        }
        if let Some(r) = d.use_radius {
            self.float.insert(54, f64::from(r));
        }
        if let Some(c) = d.cooldown_duration {
            self.float.insert(167, c);
        }
        if !d.name.is_empty() {
            self.string.insert(1, d.name.clone());
        }
        if let Some(p) = &d.plural_name {
            self.string.insert(20, p.clone());
        }
        let dids = [
            (8, Some(d.icon_id)),
            (50, d.icon_overlay_id),
            (52, d.icon_underlay_id),
            (28, d.spell_id.map(u32::from)),
        ];
        for (k, v) in dids {
            if let Some(v) = v.filter(|v| *v != 0) {
                self.did.insert(k, v);
            }
        }
        let iids = [
            (2, d.container_id),
            (3, d.wielder_id),
            (26, d.monarch),
            (32, d.house_owner_iid),
            (44, d.pet_owner),
        ];
        for (k, v) in iids {
            if let Some(v) = v.filter(|v| v.0 != 0) {
                self.iid.insert(k, v.0);
            }
        }
    }

    fn to_json(&self) -> Value {
        fn table<V>(
            known: &[(u32, &'static str)],
            m: &BTreeMap<u32, V>,
            value: impl Fn(&V) -> Value,
        ) -> Value {
            json!(m
                .iter()
                .map(|(k, v)| json!({ "id": k, "name": names::name(known, *k), "value": value(v) }))
                .collect::<Vec<_>>())
        }
        json!({
            "int": table(names::INT, &self.int, |v| json!(v)),
            "int64": table(names::INT64, &self.int64, |v| json!(v)),
            "bool": table(names::BOOL, &self.bool, |v| json!(v)),
            "float": table(names::FLOAT, &self.float, |v| json!(v)),
            "string": table(names::STRING, &self.string, |v| json!(v)),
            "did": table(names::DID, &self.did, |v| json!(v)),
            "iid": table(names::IID, &self.iid, |v| json!(v)),
            "position": table(names::POSITION, &self.position, position),
        })
    }
}

fn position(p: &PositionWire) -> Value {
    let o = p.frame.origin;
    let r = p.frame.orientation;
    json!({
        "cell": p.objcell_id,
        "x": o.x, "y": o.y, "z": o.z,
        "qw": r.w, "qx": r.x, "qy": r.y, "qz": r.z,
    })
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(s, "{b:02x}");
    }
    s
}

/// `2026-12-11T18:22:33Z`.
#[must_use]
pub fn utc_text(wall: u64) -> String {
    let t = pyreal_client_contract::ctime::broken_down(i64::try_from(wall).unwrap_or(0), 0);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        t.year, t.month, t.day, t.hour, t.minute, t.second
    )
}
