//! RynthAi's per-character files, read into what they bring: a settings profile
//! (`SettingsProfiles/<server>/<character>/<profile>.json`, once `settings.json`), which holds the
//! monster rules too, and a monster list (`MonsterProfiles/<server>/<character>.json`, once
//! `monsters.json`), a bare list of rules. The shapes follow RynthSuite's MIT-licensed source; no
//! code of it is used.
//!
//! RynthAi ignores a monster whose rule's priority is 0 or less; Pyreal's rule for that is -1, as
//! VTank's.

use serde_json::Value as Json;

use super::bundle::{table, Bundle, Kind, WorldNames};

/// The deepest a file read here may nest.
pub const MAX_DEPTH: usize = 32;
/// The most monster rules and list entries read.
pub const MAX_ENTRIES: usize = 100_000;

/// Which RynthAi file it is, from its text: a list is a monster list, an object a settings
/// profile. Answers the parsed text.
///
/// # Errors
/// Not JSON, nested deeper than [`MAX_DEPTH`], or neither shape.
pub fn read(text: &str) -> Result<(Kind, Json), String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let depth = nesting(text);
    if depth > MAX_DEPTH {
        return Err(format!(
            "it nests {depth} deep; a RynthAi file nests at most {MAX_DEPTH}"
        ));
    }
    let v: Json = serde_json::from_str(text).map_err(|e| {
        format!(
            "it does not read as JSON at line {}, column {}: {e}",
            e.line(),
            e.column()
        )
    })?;
    match &v {
        Json::Array(_) => Ok((Kind::RynthMonsters, v)),
        Json::Object(_) => Ok((Kind::RynthSettings, v)),
        _ => Err("it is neither a RynthAi settings profile nor a monster list".into()),
    }
}

/// How deep brackets nest in `text`, outside strings.
fn nesting(text: &str) -> usize {
    let (mut depth, mut most, mut in_str, mut escaped) = (0usize, 0usize, false, false);
    for b in text.bytes() {
        if in_str {
            match (escaped, b) {
                (true, _) => escaped = false,
                (false, b'\\') => escaped = true,
                (false, b'"') => in_str = false,
                _ => {}
            }
            continue;
        }
        match b {
            b'"' => in_str = true,
            b'[' | b'{' => {
                depth += 1;
                most = most.max(depth);
            }
            b']' | b'}' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    most
}

/// A field of `o` by name without case.
fn field<'a>(o: &'a serde_json::Map<String, Json>, name: &str) -> Option<&'a Json> {
    o.iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v)
}

fn int(v: &Json) -> Option<i64> {
    v.as_i64()
        .or_else(|| {
            v.as_f64()
                .filter(|f| f.is_finite() && f.abs() < 9.0e15)
                .map(|f| pyreal_primitives::num::to_i64_f64(f.round()))
        })
        .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
}

fn num(v: &Json) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
}

fn boolean(v: &Json) -> Option<bool> {
    v.as_bool().or_else(|| v.as_i64().map(|i| i != 0))
}

/// The debuff fields of a rule, by the key a Pyreal rule uses.
const DEBUFFS: [(&str, &str); 11] = [
    ("Imperil", "imperil"),
    ("Vuln", "vulnerability"),
    ("Yield", "yield"),
    ("GravityWell", "gravity"),
    ("Broadside", "broadside"),
    ("Fester", "fester"),
    ("WeakeningCurse", "weaken"),
    ("FesteringCurse", "festering"),
    ("Corruption", "corruption"),
    ("DestructiveCurse", "destructive"),
    ("Corrosion", "corrosion"),
];

/// A rule's fields that bring nothing when left at RynthAi's defaults, with why each is left out
/// otherwise.
const RULE_EXTRAS: [(&str, &str, &str); 11] = [
    ("UseRing", "true", "Auto-Combat doesn't cast rings yet"),
    ("UseStreak", "true", "Auto-Combat doesn't cast streaks yet"),
    ("UseArc", "true", "Auto-Combat doesn't cast arcs yet"),
    ("UseBlast", "true", "Auto-Combat doesn't cast blasts yet"),
    ("UseWall", "true", "Auto-Combat doesn't cast walls yet"),
    (
        "ExVuln",
        "None",
        "Auto-Combat doesn't cast a second vulnerability yet",
    ),
    ("PetDamage", "PAuto", "Auto-Combat doesn't summon pets yet"),
    ("Kite", "Default", "Auto-Combat doesn't kite yet"),
    (
        "MatchExpression",
        "",
        "Pyreal's monster rules match by name only",
    ),
    (
        "CustomDebuffs",
        "",
        "Pyreal's monster rules cast only the debuffs it names",
    ),
    (
        "PreferredDamage",
        "Auto",
        "Auto-Combat chooses the attack kind itself",
    ),
];

fn monster_rules(b: &mut Bundle, list: &[Json]) {
    let mut extras: std::collections::BTreeMap<&str, (usize, &str)> =
        std::collections::BTreeMap::new();
    for r in list.iter().take(MAX_ENTRIES).filter_map(Json::as_object) {
        let name = field(r, "Name")
            .and_then(Json::as_str)
            .unwrap_or_default()
            .trim();
        let name = if name.eq_ignore_ascii_case("Default") {
            String::new()
        } else {
            name.to_owned()
        };
        // RynthAi leaves a monster alone at 0 or less; Pyreal at -1.
        let priority = field(r, "Priority").and_then(int).unwrap_or(1);
        let priority = if priority <= 0 { -1 } else { priority.min(9) };
        let mut row = table([
            ("name", name.clone().into()),
            ("priority", priority.into()),
            (
                "attack",
                field(r, "UseBolt").and_then(boolean).unwrap_or(true).into(),
            ),
        ]);
        let damage = field(r, "DamageType")
            .and_then(Json::as_str)
            .map(str::trim)
            .filter(|d| pyreal_plugin_api::combat::DamageType::from_key(d).is_some())
            .map_or_else(|| "auto".to_owned(), str::to_ascii_lowercase);
        row.insert("damage".into(), damage.into());
        let debuffs: Vec<toml::Value> = DEBUFFS
            .iter()
            .filter(|(f, _)| field(r, f).and_then(boolean) == Some(true))
            .map(|(_, k)| (*k).into())
            .collect();
        if !debuffs.is_empty() {
            row.insert("debuffs".into(), debuffs.into());
        }
        match field(r, "AttackPower").and_then(Json::as_str) {
            Some("High") => {
                row.insert("power".into(), 100.into());
            }
            Some("Default") | None => {}
            Some(_) => {
                let e = extras
                    .entry("AttackPower")
                    .or_insert((0, "Pyreal's monster rules set a power, not a style"));
                e.0 += 1;
            }
        }
        for (f, default, why) in RULE_EXTRAS {
            let set = match field(r, f) {
                Some(Json::Bool(v)) => v.to_string() == default,
                Some(Json::String(s)) => {
                    !s.trim().is_empty() && !s.trim().eq_ignore_ascii_case(default)
                }
                _ => false,
            };
            if set {
                extras.entry(f).or_insert((0, why)).0 += 1;
            }
        }
        if !name.is_empty() {
            b.names.push(("monster", name));
        }
        b.push("auto_combat", "monster", row);
    }
    for (f, (n, why)) in extras {
        let rules = if n == 1 { "rule" } else { "rules" };
        b.leave_out(format!("{f} on {n} monster {rules}"), why);
    }
}

/// How a RynthAi option is carried: Pyreal's table and key, and how.
#[derive(Clone, Copy)]
enum Conv {
    Percent,
    /// Yards, which are metres here.
    Metres,
    Minutes,
    Bool,
    /// Seconds, clamped; 0 is RynthAi's "off", which Pyreal has no way to say.
    SecondsOn(i64, i64),
    /// RynthAi's 0, 1, 2 for low, medium, high.
    Height,
    /// A whole number, clamped.
    Whole(i64, i64),
    /// A name, as written.
    Text,
    /// Stop Macro On Death: on is Staying Safe's "Stop".
    StopOnDeath,
    /// RynthAi's 0 off, 1 a spell, 2 an item.
    RecallMode,
    /// RynthAi's 0 my kills, 1 my fellowship's, 2 everyone's: `fellows` and `all_corpses`.
    Fellows,
}

const OPTIONS: [(&str, &str, &str, Conv); 27] = [
    (
        "StopMacroOnDeath",
        "keep_hunting",
        "after_death",
        Conv::StopOnDeath,
    ),
    (
        "DeathRecallMode",
        "keep_hunting",
        "recall_after_death",
        Conv::RecallMode,
    ),
    (
        "DeathRecallSpellId",
        "keep_hunting",
        "recall_spell",
        Conv::Whole(1, 100_000),
    ),
    ("DeathRecallItem", "keep_hunting", "recall_item", Conv::Text),
    (
        "LowCompsRecall",
        "keep_hunting",
        "recall_low_components",
        Conv::Bool,
    ),
    (
        "LowCompsTaperMin",
        "keep_hunting",
        "low_tapers",
        Conv::Whole(0, 10_000),
    ),
    (
        "LowCompsScarabMin",
        "keep_hunting",
        "low_scarabs",
        Conv::Whole(0, 10_000),
    ),
    ("HealAt", "auto_heal", "health_below", Conv::Percent),
    ("RestamAt", "auto_heal", "stamina_below", Conv::Percent),
    ("GetManaAt", "auto_heal", "mana_below", Conv::Percent),
    ("TopOffHP", "auto_heal", "health_idle_below", Conv::Percent),
    (
        "TopOffStam",
        "auto_heal",
        "stamina_idle_below",
        Conv::Percent,
    ),
    ("TopOffMana", "auto_heal", "mana_idle_below", Conv::Percent),
    (
        "EmergencyHealAt",
        "auto_heal",
        "health_emergency_below",
        Conv::Percent,
    ),
    (
        "StaminaToHealthAt",
        "auto_heal",
        "stamina_to_health_below",
        Conv::Percent,
    ),
    (
        "StaminaToHealthMinStamina",
        "auto_heal",
        "stamina_to_health_stamina",
        Conv::Percent,
    ),
    ("RestamTo", "auto_heal", "restam_to", Conv::Percent),
    ("KitMinSuccessPct", "auto_heal", "min_chance", Conv::Percent),
    ("MonsterRange", "auto_combat", "range", Conv::Metres),
    (
        "FightSelectedTarget",
        "auto_combat",
        "selected_first",
        Conv::Bool,
    ),
    ("MeleeAttackHeight", "auto_combat", "height", Conv::Height),
    (
        "TargetNoProgressTimeoutSec",
        "auto_combat",
        "give_up_seconds",
        Conv::SecondsOn(10, 600),
    ),
    (
        "RebuffSecondsRemaining",
        "auto_buff",
        "rebuff_minutes",
        Conv::Minutes,
    ),
    ("LootOwnership", "auto_loot", "fellows", Conv::Fellows),
    ("CorpseApproachRangeMax", "auto_loot", "range", Conv::Metres),
    (
        "EnableCombineSalvage",
        "auto_loot",
        "combine_bags",
        Conv::Bool,
    ),
    ("NavCloseStopRange", "follow", "range", Conv::Metres),
];

/// RynthAi's switches: which features are on stays with the player's character.
const SWITCHES: [&str; 5] = [
    "EnableCombat",
    "EnableLooting",
    "EnableNavigation",
    "EnableBuffing",
    "EnableMeta",
];

/// RynthAi's lists that come in, besides the monster rules.
const LISTS: [&str; 5] = [
    "MonsterRules",
    "DisabledBuffs",
    "BlockedBuffItems",
    "ConsumableRules",
    "ItemRules",
];

/// Fields RynthAi saves and never reads: not carried, and not listed as left out.
const INERT: [&str; 34] = [
    "MacroSettingsIdx",
    "T11ItemAugsOverride",
    "FeatureServerNames",
    "ForceServerFeatures",
    "HandlerRingEvade",
    "AdvancedOptions",
    "ShowEditor",
    "HealOthersAt",
    "RestamOthersAt",
    "InfuseOthersAt",
    "CastDispelSelf",
    "UseDispelItems",
    "MChargesWhenOff",
    "ApproachRange",
    "MaxMonRange",
    "ShowTerrainPassability",
    "NavShortcutYards",
    "MovementMode",
    "T2Speed",
    "T2DistanceTo",
    "T2ReissueMs",
    "T2MaxRangeYd",
    "T2MaxLandblocks",
    "T2WalkWithinYd",
    "MineOnly",
    "LootJumpHeight",
    "LootInterItemDelayMs",
    "LootClosingDelayMs",
    "MissileCraftAmmoThreshold",
    "AmmoRules",
    "PreferredAmmoItemId",
    "UsePyrealRefillPath",
    "AutoCaptureEnabled",
    "CaptureLensIndex",
];

/// Fields that are another player's words, a key or a log, never read.
const PRIVATE: [&str; 3] = ["TradeShop", "AutoTrade", "Chat"];

fn convert(c: Conv, v: &Json) -> Option<toml::Value> {
    Some(match c {
        Conv::Percent => {
            pyreal_primitives::num::to_i64_f64(num(v)?.round().clamp(0.0, 100.0)).into()
        }
        Conv::Metres => ((num(v)? * 100.0).round() / 100.0).into(),
        Conv::Minutes => {
            pyreal_primitives::num::to_i64_f64((num(v)? / 60.0).round().clamp(0.0, 600.0)).into()
        }
        Conv::Bool => boolean(v)?.into(),
        Conv::SecondsOn(lo, hi) => match int(v)? {
            n if n > 0 => n.clamp(lo, hi).into(),
            _ => return None,
        },
        Conv::Height => match int(v)? {
            0 => "low",
            2 => "high",
            _ => "medium",
        }
        .into(),
        Conv::Fellows => (int(v)? >= 1).into(),
        Conv::Whole(lo, hi) => int(v)?.clamp(lo, hi).into(),
        Conv::Text => v.as_str()?.trim().to_owned().into(),
        Conv::StopOnDeath => if boolean(v)? { "stop" } else { "go_back" }.into(),
        Conv::RecallMode => match int(v)? {
            1 => "spell",
            2 => "item",
            _ => "off",
        }
        .into(),
    })
}

/// A RynthAi file read into what it brings.
#[must_use]
pub fn bundle(kind: Kind, v: &Json, names: &dyn WorldNames) -> Bundle {
    let mut b = Bundle::new(kind);
    match v {
        Json::Array(list) => monster_rules(&mut b, list),
        Json::Object(o) => {
            for (key, value) in o {
                let k = key.as_str();
                if PRIVATE.iter().any(|p| k.starts_with(p))
                    || INERT.iter().any(|i| i.eq_ignore_ascii_case(k))
                {
                    continue;
                }
                if k.eq_ignore_ascii_case("MonsterRules") {
                    if let Json::Array(list) = value {
                        monster_rules(&mut b, list);
                    }
                } else if k.eq_ignore_ascii_case("DisabledBuffs") {
                    for s in value
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Json::as_str)
                        .take(MAX_ENTRIES)
                    {
                        b.names.push(("spell", s.to_owned()));
                        b.push("auto_buff", "skip", s);
                    }
                } else if k.eq_ignore_ascii_case("BlockedBuffItems") {
                    for s in value
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Json::as_str)
                        .take(MAX_ENTRIES)
                    {
                        b.names.push(("item", s.to_owned()));
                        b.push(
                            "auto_buff",
                            "item",
                            table([("name", s.into()), ("never", true.into())]),
                        );
                    }
                } else if k.eq_ignore_ascii_case("ConsumableRules") {
                    for r in value
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Json::as_object)
                        .take(MAX_ENTRIES)
                    {
                        let Some(name) = field(r, "Name").and_then(Json::as_str) else {
                            continue;
                        };
                        let kind = match field(r, "Type").and_then(Json::as_str).unwrap_or("") {
                            "HealthKit" => "kit",
                            "Stamina" => "stamina",
                            "ManaStone" => "stone",
                            "Health" => "health",
                            other => other,
                        };
                        b.names.push(("item", name.to_owned()));
                        b.push(
                            "items",
                            "assist",
                            table([("name", name.into()), ("kind", kind.into())]),
                        );
                    }
                } else if k.eq_ignore_ascii_case("ItemRules") {
                    for r in value
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Json::as_object)
                        .take(MAX_ENTRIES)
                    {
                        let Some(name) = field(r, "Name").and_then(Json::as_str) else {
                            continue;
                        };
                        if field(r, "KeepBuffed").and_then(boolean) == Some(true) {
                            b.names.push(("item", name.to_owned()));
                            b.push(
                                "auto_buff",
                                "item",
                                table([
                                    ("name", name.into()),
                                    ("families", toml::Value::Array(Vec::new())),
                                ]),
                            );
                        }
                    }
                } else if let Some((n, section, key, conv)) =
                    OPTIONS.iter().find(|(n, ..)| n.eq_ignore_ascii_case(k))
                {
                    match convert(*conv, value) {
                        Some(v) => {
                            b.set(section, key, v);
                            // Everyone's corpses (2) is Auto-Loot's All Corpses.
                            if matches!(conv, Conv::Fellows) {
                                let all = int(value).is_some_and(|o| o >= 2);
                                b.set(section, "all_corpses", toml::Value::Boolean(all));
                            }
                            b.options.push((*n).to_owned());
                        }
                        None if matches!(conv, Conv::SecondsOn(..)) && int(value) == Some(0) => {
                            b.leave_out(
                                k,
                                "Auto-Combat always leaves a monster whose health stops changing",
                            );
                        }
                        None => b.leave_out(k, "Its value isn't one Pyreal can use"),
                    }
                } else if SWITCHES.iter().any(|s| s.eq_ignore_ascii_case(k)) {
                    b.leave_out(
                        k,
                        "Which features are switched on stays with your character",
                    );
                } else if !LISTS.iter().any(|l| l.eq_ignore_ascii_case(k)) {
                    b.leave_out(k, "Pyreal has no setting for this RynthAi option");
                }
            }
            let _ = names;
        }
        _ => {}
    }
    b
}
