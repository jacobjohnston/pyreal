//! RynthAi's per-character files, read into what they bring: a settings profile
//! (`SettingsProfiles/<server>/<character>/<profile>.json`, once `settings.json`), which holds the
//! monster rules too, and a monster list (`MonsterProfiles/<server>/<character>.json`, once
//! `monsters.json`), a bare list of rules. The shapes follow RynthSuite's MIT-licensed source; no
//! code of it is used.
//!
//! RynthAi ignores a monster whose rule's priority is 0 or less; Pyreal's rule for that is -1, as
//! VTank's.

use std::collections::BTreeMap;

use serde_json::Value as Json;

use pyreal_plugin_api::BotFeature;

use super::bundle::{table, Bundle, Kind, Loaded, WorldNames};

/// The deepest a file read here may nest.
pub const MAX_DEPTH: usize = 32;
/// The most monster rules and list entries read.
pub const MAX_ENTRIES: usize = 100_000;
/// The most names read of a Monster Blacklist.
const MAX_BLACKLIST: usize = 1_000;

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
            "invalid JSON at line {}, column {}: {e}",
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

/// The debuff fields of a rule, by the key a Pyreal rule uses, in the order RynthAi casts them.
const DEBUFFS: [(&str, &str); 11] = [
    ("Imperil", "imperil"),
    ("Vuln", "vulnerability"),
    ("Fester", "fester"),
    ("Yield", "yield"),
    ("Broadside", "broadside"),
    ("GravityWell", "gravity"),
    ("Corrosion", "corrosion"),
    ("Corruption", "corruption"),
    ("DestructiveCurse", "destructive"),
    ("WeakeningCurse", "weaken"),
    ("FesteringCurse", "festering"),
];

/// A rule's Kite as Pyreal's `kite`, read as loosely as RynthAi reads it: `None` for Default.
fn kite(v: &str) -> Option<&'static str> {
    let squeezed: String = v
        .chars()
        .filter(|c| !matches!(c, ' ' | '-' | '_'))
        .map(|c| c.to_ascii_lowercase())
        .collect();
    match squeezed.as_str() {
        "pullaway" | "kite" | "pull" => Some("pull"),
        "off" | "none" | "disabled" => Some("off"),
        _ => None,
    }
}

/// A rule's PetDamage as Pyreal's `pet_damage`: `None` for RynthAi's PAuto or Auto, or a name it
/// does not know.
fn pet_damage(v: &str) -> Option<&'static str> {
    let v = v.trim();
    let v = if v.eq_ignore_ascii_case("Electric") {
        "lightning"
    } else {
        v
    };
    pyreal_plugin_api::combat::DamageType::from_key(v).map(|d| d.key())
}

/// A rule's Custom Debuffs, which RynthAi keeps as one line split by commas.
fn custom_debuffs(v: &str) -> Vec<toml::Value> {
    v.split([',', ';', '\n'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .take(32)
        .map(toml::Value::from)
        .collect()
}

/// How a rule is fought for RynthAi's name of a preferred damage ("War Magic"), read as loosely
/// as it reads it; `None` for Auto or a name it does not know.
fn preferred(name: &str) -> Option<&'static str> {
    let squeezed: String = name
        .chars()
        .filter(|c| c.is_ascii_alphabetic())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    match squeezed.as_str() {
        "melee" => Some("melee"),
        "missile" => Some("missile"),
        "war" | "warmagic" => Some("war"),
        "void" | "voidmagic" => Some("void"),
        _ => None,
    }
}

/// RynthAi's range settings that decide what a rule's shape flags mean. `None` where the file says
/// nothing of them: a monster list.
#[derive(Debug, Clone, Copy, Default)]
struct Reach {
    ring: Option<f64>,
    blast: Option<f64>,
    wall: Option<f64>,
}

impl Reach {
    /// A settings profile's, RynthAi's own default for each it leaves out.
    fn of(o: &serde_json::Map<String, Json>) -> Self {
        let get = |k: &str, d: f64| Some(field(o, k).and_then(num).unwrap_or(d));
        Self {
            ring: get("RingRange", 5.0),
            blast: get("BlastRange", 0.0),
            wall: get("WallRange", 0.0),
        }
    }

    fn rings(self) -> bool {
        self.ring.is_none_or(|r| r > 0.0)
    }

    /// A blast waits for a crowd; otherwise it is a shape like any other.
    fn blast_waits(self) -> bool {
        self.blast.is_some_and(|r| r > 0.0)
    }

    fn walls(self) -> bool {
        self.wall.is_none_or(|r| r > 0.0)
    }
}

/// What a rule may cast, as RynthAi picks it, in Pyreal's words: `None` when every shape is off,
/// which is no attack spell at all. RynthAi casts one base shape (arc, else streak, else blast,
/// else bolt), with ring and wall over it when enough monsters are near; with Blast Range on, blast
/// is such an extra too. A bolt goes with a blast, for a monster standing alone.
fn shapes(r: &serde_json::Map<String, Json>, reach: Reach) -> Option<Vec<toml::Value>> {
    let on = |k: &str, d: bool| field(r, k).and_then(boolean).unwrap_or(d);
    let (arc, streak, blast) = (
        on("UseArc", false),
        on("UseStreak", false),
        on("UseBlast", false),
    );
    let (ring, wall) = (on("UseRing", false), on("UseWall", false));
    if !(arc || streak || blast || ring || wall || on("UseBolt", true)) {
        return None;
    }
    let base = if arc {
        "arc"
    } else if streak {
        "streak"
    } else {
        "bolt"
    };
    let mut out = vec![base];
    if blast && (reach.blast_waits() || !(arc || streak)) {
        out.push("blast");
    }
    if ring && reach.rings() {
        out.push("ring");
    }
    if wall && reach.walls() {
        out.push("wall");
    }
    Some(out.into_iter().map(toml::Value::from).collect())
}

/// An off hand RynthAi names, as Auto-Combat's `off_hand`.
fn off_hand(v: &Json) -> Option<&'static str> {
    let t: String = v
        .as_str()?
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .collect::<String>()
        .to_ascii_lowercase();
    Some(match t.as_str() {
        "auto" | "0" => "auto",
        "shield" | "1" => "shield",
        "weapon" | "offhandweapon" | "offhand" | "dual" | "dualwield" | "2" => "weapon",
        "none" | "off" | "3" => "none",
        _ => return None,
    })
}

/// The names the profile's own item list gives its items, by object id.
fn listed_items(o: &serde_json::Map<String, Json>) -> BTreeMap<i64, String> {
    field(o, "ItemRules")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .filter_map(Json::as_object)
        .take(MAX_ENTRIES)
        .filter_map(|r| {
            let id = field(r, "Id").and_then(int).filter(|i| *i != 0)?;
            let name = field(r, "Name").and_then(Json::as_str)?.trim();
            (!name.is_empty()).then(|| (id, name.to_owned()))
        })
        .collect()
}

/// What the monster rules are read against.
struct Around<'a> {
    reach: Reach,
    /// The profile's own item names by object id.
    items: BTreeMap<i64, String>,
    names: &'a dyn WorldNames,
}

/// The monster rules into `b`. Answers the off hand the Default row chooses, if it chooses one:
/// RynthAi's Default row decides it over the global setting.
fn monster_rules(b: &mut Bundle, list: &[Json], around: &Around<'_>) -> Option<&'static str> {
    let mut extras: BTreeMap<&str, (usize, &str)> = BTreeMap::new();
    let count =
        |extras: &mut BTreeMap<&str, (usize, &str)>, what: &'static str, why: &'static str| {
            extras.entry(what).or_insert((0, why)).0 += 1;
        };
    let mut nameless = 0;
    let mut default_off = None;
    for r in list.iter().take(MAX_ENTRIES).filter_map(Json::as_object) {
        let name = field(r, "Name")
            .and_then(Json::as_str)
            .unwrap_or_default()
            .trim();
        let default = name.eq_ignore_ascii_case("Default");
        let expression = field(r, "MatchExpression")
            .and_then(Json::as_str)
            .map(str::trim)
            .unwrap_or_default();
        // 2026.12.22.1 saved a rule by expression alone under a label ("* species==Drudge").
        let name = if name.starts_with('*') && !expression.is_empty() {
            ""
        } else {
            name
        };
        // An empty name with no expression would be Pyreal's rule for anything else; RynthAi
        // never matches it.
        if name.is_empty() && expression.is_empty() {
            nameless += 1;
            continue;
        }
        let name = if default {
            String::new()
        } else {
            name.to_owned()
        };
        // RynthAi leaves a monster alone at 0 or less; Pyreal at -1.
        let priority = field(r, "Priority").and_then(int).unwrap_or(1);
        let priority = if priority <= 0 {
            -1
        } else {
            priority.min(i64::from(pyreal_automation::TOP_PRIORITY))
        };
        let shapes = shapes(r, around.reach);
        let mut row = table([
            ("name", name.clone().into()),
            ("priority", priority.into()),
            ("attack", true.into()),
        ]);
        if !default {
            row.insert("match".into(), "part".into());
            // RynthAi's Default row matches by name alone.
            if !expression.is_empty() {
                row.insert("expression".into(), expression.into());
            }
        }
        // With no shape box on RynthAi casts nothing at it, and a melee or missile weapon
        // still swings.
        match shapes {
            Some(s) => {
                row.insert("shapes".into(), s.into());
            }
            None => {
                row.insert("spells".into(), false.into());
            }
        }
        let on = |k: &str| field(r, k).and_then(boolean) == Some(true);
        if on("UseRing") && !around.reach.rings() {
            count(
                &mut extras,
                "UseRing",
                "Ring Range is 0, so RynthAi casts no ring",
            );
        }
        if on("UseWall") && !around.reach.walls() {
            count(
                &mut extras,
                "UseWall",
                "Wall Range is 0, so RynthAi casts no wall",
            );
        }
        if let Some(id) = field(r, "WeaponId").and_then(int).filter(|i| *i != 0) {
            let weapon = around
                .items
                .get(&id)
                .cloned()
                .or_else(|| around.names.item_name(id));
            match weapon {
                // RynthAi fights with the Default row's weapon whenever a rule names none.
                // The Default row names it too, as it has no "as the fight says" to fall back on.
                Some(w) if default => {
                    b.set("auto_combat", "weapon", w.clone());
                    row.insert("weapon".into(), w.into());
                    b.options.push("WeaponId on the Default row".into());
                }
                Some(w) => {
                    row.insert("weapon".into(), w.into());
                }
                None => count(
                    &mut extras,
                    "WeaponId",
                    "The file doesn't name the item, and the character isn't holding it",
                ),
            }
        }
        match field(r, "OffhandId").and_then(int).unwrap_or(0) {
            0 => {}
            n @ 1..=4 => {
                let which = match n {
                    1 => "auto",
                    2 => "shield",
                    3 => "weapon",
                    _ => "none",
                };
                if default {
                    default_off = Some(which);
                } else {
                    row.insert("off_hand".into(), which.into());
                }
            }
            // Any other number is a listed item to hold there.
            id => match around
                .items
                .get(&id)
                .cloned()
                .or_else(|| around.names.item_name(id))
            {
                Some(item) => {
                    b.names.push(("item", item.clone()));
                    row.insert("off_hand_item".into(), item.into());
                }
                None => count(
                    &mut extras,
                    "OffhandId",
                    "The file doesn't name the item, and the character isn't holding it",
                ),
            },
        }
        let text = |k: &str| {
            field(r, k)
                .and_then(Json::as_str)
                .map(str::trim)
                .unwrap_or_default()
        };
        if let Some(k) = kite(text("Kite")) {
            row.insert("kite".into(), k.into());
        }
        if let Some(p) = pet_damage(text("PetDamage")) {
            row.insert("pet_damage".into(), p.into());
        }
        let own = custom_debuffs(text("CustomDebuffs"));
        // A base name ("Corrosion Vulnerability Other") is no spell's whole name, so these are not
        // checked against the world's spells.
        if !own.is_empty() {
            row.insert("custom_debuffs".into(), own.into());
        }
        if let Some(v) = field(r, "ExVuln")
            .and_then(Json::as_str)
            .map(str::trim)
            .filter(|v| !v.is_empty() && !v.eq_ignore_ascii_case("None"))
        {
            match pyreal_plugin_api::combat::DamageType::from_key(v) {
                Some(d) => {
                    row.insert("second_vulnerability".into(), d.key().into());
                }
                None => count(
                    &mut extras,
                    "ExVuln",
                    "There is no vulnerability of that name",
                ),
            }
        }
        if field(r, "PreferredAmmoItemId").and_then(int).unwrap_or(0) != 0 {
            count(
                &mut extras,
                "PreferredAmmoItemId",
                "Auto-Combat chooses the ammunition itself",
            );
        }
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
        if let Some(s) = field(r, "PreferredDamage")
            .and_then(Json::as_str)
            .and_then(preferred)
        {
            row.insert("style".into(), s.into());
        }
        if let Some(m) = field(r, "AttackPower")
            .and_then(Json::as_str)
            .and_then(power_mode)
        {
            row.insert("power_mode".into(), m.into());
        }
        b.push("auto_combat", "monster", row);
    }
    let rules = |n: usize| if n == 1 { "rule" } else { "rules" };
    for (f, (n, why)) in extras {
        b.leave_out(format!("{f} on {n} monster {}", rules(n)), why);
    }
    if nameless > 0 {
        b.leave_out(
            format!("{nameless} monster {} with no name", rules(nameless)),
            "With no expression either, RynthAi never matches it; here it would be the rule for \
             anything else",
        );
    }
    default_off
}

/// How a RynthAi option is carried: Pyreal's table and key, and how.
#[derive(Clone, Copy)]
enum Conv {
    Percent,
    /// RynthAi's combat and navigation "yards", which are the game's metres.
    Metres,
    /// Real yards, as RynthAi's corpse ranges are, kept as yards for the looter's own range; a
    /// value up to 1 is in map units of 240 yards, and 0 or less is RynthAi's own.
    LootYards(u32),
    /// RynthAi's nav point reach, in metres, within its own bounds.
    NavReach,
    /// A number as written, clamped to the bounds in hundredths.
    Number(i32, i32),
    /// RynthAi's patrol coverage: 0 whole dungeon, 1 loops only, 2 everything, 3 sweep.
    Coverage,
    /// RynthAi's Targeting: 0 lowest health, 1 closest; 2 and 3 have no equal here.
    Ranking,
    /// An off hand by name.
    OffHand,
    Minutes,
    Bool,
    /// Seconds, clamped; 0 is off.
    SecondsOn(i64, i64),
    /// RynthAi's 0, 1, 2 for low, medium, high.
    Height,
    /// A height, or less than 0 for the attack height.
    HeightOrSet,
    /// An attack power in percent, less than 0 for RynthAi's Auto.
    Power,
    /// The letters of a Dirty Fighting order; what is none of them is RynthAi's "HML".
    Order,
    /// A whole number, clamped.
    Whole(i64, i64),
    /// A name, as written.
    Text,
    /// A whole number, clamped; 0 or less is the first number.
    WholeOr(i64, i64, i64),
    /// [`Conv::Number`]; 0 or less is the first number, in hundredths too.
    NumberOr(i32, i32, i32),
    /// A list of names.
    Names,
    /// Milliseconds between gives: RynthAi's old 150 is its 0 of now (`MigrateGiveQueueIntervalMs`).
    GiveInterval,
    /// RynthAi's 0 off, 1 a spell, 2 an item.
    RecallMode,
    /// RynthAi's 0 my kills, 1 my fellowship's, 2 everyone's: the looter's Loot From.
    Fellows,
    /// RynthAi's 0 the loot profile, 1 rares and needed mana stones; any other is the profile.
    LootMode,
    /// RynthAi's 0 nearest, 1 biggest pack, 2 most experience.
    HuntPick,
    /// RynthAi's 0 off, 1 move closer, 2 new target, 3 closer and then a new target.
    Environment,
}

const OPTIONS: [(&str, &str, &str, Conv); 189] = [
    (
        "PeaceModeWhenIdle",
        "auto_combat",
        "peace_when_idle",
        Conv::Bool,
    ),
    (
        "AttackSpellIntervalMs",
        "auto_combat",
        "spell_delay_ms",
        Conv::Whole(0, 5_000),
    ),
    (
        "RecastDispelledInFight",
        "auto_buff",
        "recast_dispelled",
        Conv::Bool,
    ),
    (
        "SkipUnusableBuffs",
        "auto_buff",
        "skip_unusable",
        Conv::Bool,
    ),
    (
        "SpellCastIntervalMs",
        "auto_buff",
        "cast_interval_ms",
        Conv::Whole(100, 1_500),
    ),
    (
        "StuckCastBreakMs",
        "auto_buff",
        "stuck_cast_break_ms",
        Conv::Whole(0, 20_000),
    ),
    (
        "UseFellowshipBuffs",
        "auto_buff",
        "fellowship_buffs",
        Conv::Bool,
    ),
    ("AutoFellowMgmt", "fellowship", "manage", Conv::Bool),
    (
        "OpenFellowOnCreate",
        "fellowship",
        "open_on_create",
        Conv::Bool,
    ),
    (
        "LootChestsMacroOff",
        "auto_loot",
        "rynth_pickup_chests",
        Conv::Bool,
    ),
    (
        "LootChestsMacroOffLeaveOpen",
        "auto_loot",
        "rynth_pickup_leave_open",
        Conv::Bool,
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
        Conv::WholeOr(48, 1, 100_000),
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
        Conv::Whole(0, 1_000),
    ),
    (
        "LowCompsScarabMin",
        "keep_hunting",
        "low_scarabs",
        Conv::Whole(0, 100),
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
    ("HealOthersOn", "auto_heal", "heal_others", Conv::Bool),
    (
        "HealOthersAt",
        "auto_heal",
        "health_others_below",
        Conv::Percent,
    ),
    (
        "RestamOthersAt",
        "auto_heal",
        "stamina_others_below",
        Conv::Percent,
    ),
    (
        "InfuseOthersAt",
        "auto_heal",
        "mana_others_below",
        Conv::Percent,
    ),
    (
        "HealOthersTo",
        "auto_heal",
        "health_others_to",
        Conv::Percent,
    ),
    (
        "RestamOthersTo",
        "auto_heal",
        "stamina_others_to",
        Conv::Percent,
    ),
    (
        "InfuseOthersTo",
        "auto_heal",
        "mana_others_to",
        Conv::Percent,
    ),
    (
        "InfuseOthersMinOwnMana",
        "auto_heal",
        "infuse_own_mana_above",
        Conv::Percent,
    ),
    (
        "HealOthersRange",
        "auto_heal",
        "others_range",
        Conv::Whole(1, 200),
    ),
    ("KitMinSuccessPct", "auto_heal", "min_chance", Conv::Percent),
    (
        "StaminaKitMinSuccessPct",
        "auto_heal",
        "stamina_kit_min_chance",
        Conv::Percent,
    ),
    (
        "UseKitsInMagicMode",
        "auto_heal",
        "kits_in_magic",
        Conv::Bool,
    ),
    ("RearmAfterVitals", "auto_heal", "weapons_back", Conv::Bool),
    (
        "CastDispelSelf",
        "auto_heal",
        "cast_dispel_self",
        Conv::Bool,
    ),
    (
        "PeaceModeForKits",
        "auto_heal",
        "peace_for_kits",
        Conv::Bool,
    ),
    (
        "MakeRationsBelow",
        "auto_buff",
        "make_rations_below",
        Conv::Whole(0, 100),
    ),
    ("UsePotions", "auto_heal", "use_potions", Conv::Bool),
    (
        "HpFailsafeRecallOptIn",
        "auto_heal",
        "failsafe_recall",
        Conv::Bool,
    ),
    // Pyreal casts at most once a second: RynthAi's 200 to 1000 are 1000 here.
    (
        "RecoveryRetryMs",
        "auto_heal",
        "recovery_retry_ms",
        Conv::Whole(1000, 5000),
    ),
    ("MonsterRange", "auto_combat", "range", Conv::Metres),
    (
        "MonsterDisengageRange",
        "auto_combat",
        "disengage",
        Conv::Metres,
    ),
    ("RingRange", "auto_combat", "ring_range", Conv::Metres),
    ("ApproachRange", "auto_combat", "approach", Conv::Metres),
    (
        "MinRingTargets",
        "auto_combat",
        "ring_targets",
        Conv::Whole(1, 50),
    ),
    ("BlastRange", "auto_combat", "blast_range", Conv::Metres),
    (
        "MinBlastTargets",
        "auto_combat",
        "blast_targets",
        Conv::Whole(1, 50),
    ),
    ("WallRange", "auto_combat", "wall_range", Conv::Metres),
    (
        "MinWallTargets",
        "auto_combat",
        "wall_targets",
        Conv::Whole(1, 50),
    ),
    (
        "FightSelectedTarget",
        "auto_combat",
        "selected_first",
        Conv::Bool,
    ),
    ("MeleeAttackHeight", "auto_combat", "height", Conv::Height),
    (
        "MissileAttackHeight",
        "auto_combat",
        "missile_height",
        Conv::Height,
    ),
    ("MeleeAttackPower", "auto_combat", "power", Conv::Power),
    (
        "MissileAttackPower",
        "auto_combat",
        "missile_power",
        Conv::Power,
    ),
    (
        "UseRecklessness",
        "auto_combat",
        "use_recklessness",
        Conv::Bool,
    ),
    (
        "VariablePowerMin",
        "auto_combat",
        "variable_power_min",
        Conv::Whole(0, 100),
    ),
    (
        "VariablePowerMax",
        "auto_combat",
        "variable_power_max",
        Conv::Whole(0, 100),
    ),
    (
        "DfHeightRotation",
        "auto_combat",
        "dirty_fighting",
        Conv::Bool,
    ),
    (
        "DfHeightOrder",
        "auto_combat",
        "dirty_fighting_order",
        Conv::Order,
    ),
    (
        "DfDefaultHeight",
        "auto_combat",
        "dirty_fighting_then",
        Conv::HeightOrSet,
    ),
    ("TargetLock", "auto_combat", "target_lock", Conv::Bool),
    ("TargetSelection", "auto_combat", "ranking", Conv::Ranking),
    ("OffhandDefault", "auto_combat", "off_hand", Conv::OffHand),
    (
        "WeaponSwapMinHealthPct",
        "auto_combat",
        "keep_weapon_under_percent",
        Conv::Whole(0, 100),
    ),
    (
        "TargetNoProgressTimeoutSec",
        "auto_combat",
        "give_up_seconds",
        Conv::SecondsOn(10, 600),
    ),
    (
        "DebuffAllBeforeAttacking",
        "auto_combat",
        "debuff_all",
        Conv::Bool,
    ),
    ("DebuffsOnly", "auto_combat", "debuffs_only", Conv::Bool),
    ("VulnedFirst", "auto_combat", "vulned_first", Conv::Bool),
    (
        "WeaponSwapMinGainPct",
        "auto_combat",
        "swap_gain_percent",
        Conv::Whole(0, 200),
    ),
    (
        "WeaponSwapSettleMs",
        "auto_combat",
        "switch_wait_ms",
        Conv::Whole(0, 3000),
    ),
    (
        "BlacklistAttempts",
        "auto_combat",
        "tries",
        Conv::Whole(1, 20),
    ),
    (
        "SlayerMatchesElement",
        "auto_combat",
        "slayer_element",
        Conv::Bool,
    ),
    // RynthAi saves Fast Weapon Swap under a new name; its old "FastWeaponSwap" no longer loads.
    ("FastWeaponSwapOn", "auto_combat", "fast_swap", Conv::Bool),
    (
        "WeaponSwapsPerMinute",
        "auto_combat",
        "swaps_per_minute",
        Conv::Whole(0, 30),
    ),
    (
        "DebuffWithWandInMelee",
        "auto_combat",
        "debuff_swap",
        Conv::Bool,
    ),
    (
        "DebuffWandSkipWhenHit",
        "auto_combat",
        "debuff_swap_unhit",
        Conv::Bool,
    ),
    (
        "WieldUnlistedWandWhenNoneListed",
        "auto_combat",
        "unlisted_casters",
        Conv::Bool,
    ),
    (
        "BlacklistCastSettleMs",
        "auto_combat",
        "attack_settle_ms",
        Conv::WholeOr(1500, 500, 5000),
    ),
    (
        "BlacklistTimeoutSec",
        "auto_combat",
        "unreached_seconds",
        Conv::Whole(5, 600),
    ),
    (
        "RebuffSecondsRemaining",
        "auto_buff",
        "rebuff_minutes",
        Conv::Minutes,
    ),
    (
        "RebuffTopOffSecondsRemaining",
        "auto_buff",
        "refresh_minutes",
        Conv::Minutes,
    ),
    (
        "CastBuffsOverItemBuffs",
        "auto_buff",
        "cast_over_item_buffs",
        Conv::Bool,
    ),
    (
        "LootOwnership",
        "auto_loot",
        "rynth_loot_from",
        Conv::Fellows,
    ),
    (
        "CorpseApproachRangeMax",
        "auto_loot",
        "rynth_range_max_yards",
        Conv::LootYards(10),
    ),
    (
        "CorpseApproachRangeMin",
        "auto_loot",
        "rynth_range_min_yards",
        Conv::LootYards(2),
    ),
    (
        "WalkToCorpseMin",
        "auto_loot",
        "rynth_walk_to_corpse_min",
        Conv::Bool,
    ),
    (
        "LootOnlyRareCorpses",
        "auto_loot",
        "rynth_only_rare_corpses",
        Conv::Bool,
    ),
    ("LootOwnCorpse", "auto_loot", "rynth_own_corpse", Conv::Bool),
    ("BoostLootPriority", "auto_loot", "rynth_boost", Conv::Bool),
    (
        "LootOpenRetryMs",
        "auto_loot",
        "rynth_open_retry_ms",
        Conv::Whole(500, 60_000),
    ),
    (
        "LootCorpseTimeoutMs",
        "auto_loot",
        "rynth_corpse_timeout_ms",
        Conv::Whole(2_000, 120_000),
    ),
    (
        "LootEmptyCorpseMs",
        "auto_loot",
        "rynth_empty_corpse_ms",
        Conv::Whole(200, 10_000),
    ),
    (
        "LootContentSettleMs",
        "auto_loot",
        "rynth_content_settle_ms",
        Conv::Whole(50, 5_000),
    ),
    (
        "LootAssessWindowMs",
        "auto_loot",
        "rynth_assess_window_ms",
        Conv::Whole(100, 10_000),
    ),
    (
        "LootRetryTimeoutMs",
        "auto_loot",
        "rynth_retry_timeout_ms",
        Conv::Whole(150, 10_000),
    ),
    (
        "StopLootingWhenPackFull",
        "auto_loot",
        "rynth_stop_when_pack_full",
        Conv::Bool,
    ),
    (
        "ReadUnknownScrolls",
        "auto_loot",
        "rynth_read_unknown_scrolls",
        Conv::Bool,
    ),
    (
        "CombineBagsDuringSalvage",
        "auto_loot",
        "rynth_combine_during_salvage",
        Conv::Bool,
    ),
    ("LootMode", "auto_loot", "rynth_loot_mode", Conv::LootMode),
    (
        "EnableGroundLoot",
        "auto_loot",
        "rynth_ground_loot",
        Conv::Bool,
    ),
    (
        "LootNearbyChests",
        "auto_loot",
        "rynth_nearby_chests",
        Conv::Bool,
    ),
    (
        "LootJumpEnabled",
        "auto_loot",
        "rynth_jump_loot",
        Conv::Bool,
    ),
    ("LootByNames", "auto_loot", "rynth_loot_names", Conv::Text),
    (
        "LootByNameRadius",
        "auto_loot",
        "rynth_loot_name_radius_yards",
        Conv::NumberOr(3_000, 300, 20_000),
    ),
    (
        "ChestRelockWaitSec",
        "auto_loot",
        "rynth_chest_relock_seconds",
        Conv::Whole(5, 600),
    ),
    ("EnableAutocram", "auto_loot", "rynth_auto_cram", Conv::Bool),
    (
        "EnableAutostack",
        "auto_loot",
        "rynth_auto_stack",
        Conv::Bool,
    ),
    (
        "EscapeHazards",
        "keep_hunting",
        "escape_hazards",
        Conv::Bool,
    ),
    (
        "StopMacroOnNoComponents",
        "keep_hunting",
        "components_stop",
        Conv::Bool,
    ),
    (
        "StopMacroWhenPackFull",
        "keep_hunting",
        "pack_full_stops",
        Conv::Bool,
    ),
    ("OutdoorHuntRange", "hunt", "range", Conv::Whole(10, 2_000)),
    ("OutdoorHuntRadius", "hunt", "radius", Conv::Whole(0, 2_000)),
    ("OutdoorHuntPick", "hunt", "pick", Conv::HuntPick),
    ("OutdoorHuntRoam", "hunt", "roam", Conv::Bool),
    (
        "EnableCombineSalvage",
        "auto_loot",
        "rynth_combine_salvage",
        Conv::Bool,
    ),
    (
        "SalvageWithoutPanel",
        "auto_loot",
        "rynth_salvage_without_panel",
        Conv::Bool,
    ),
    (
        "LootSalvageWithoutUst",
        "auto_loot",
        "rynth_loot_salvage_without_ust",
        Conv::Bool,
    ),
    (
        "BuffWandPrefersDefense",
        "auto_buff",
        "wand_defense",
        Conv::Bool,
    ),
    ("FollowNavMin", "follow", "range", Conv::NavReach),
    (
        "NavStopTurnAngle",
        "hunt",
        "stop_turn",
        Conv::Number(100, 9000),
    ),
    (
        "NavResumeTurnAngle",
        "hunt",
        "resume_turn",
        Conv::Number(100, 4500),
    ),
    ("NavDeadZone", "hunt", "dead_zone", Conv::Number(50, 2000)),
    ("NavSweepMult", "hunt", "sweep", Conv::Number(50, 1000)),
    (
        "NavLookaheadYards",
        "hunt",
        "lookahead",
        Conv::Number(0, 3000),
    ),
    (
        "NavTurnRateDegPerSec",
        "hunt",
        "turn_rate",
        Conv::Number(3000, 72000),
    ),
    (
        "PostPortalDelaySec",
        "hunt",
        "post_portal",
        Conv::Number(0, 3000),
    ),
    ("NavResumeNearest", "hunt", "closest_waypoint", Conv::Bool),
    ("BoostNavPriority", "hunt", "boost_nav", Conv::Bool),
    ("OpenDoors", "hunt", "open_doors", Conv::Bool),
    ("NavUseNames", "hunt", "use_names", Conv::Text),
    (
        "NavUseReachYards",
        "hunt",
        "use_reach",
        Conv::Number(100, 2000),
    ),
    (
        "OpenDoorRange",
        "hunt",
        "door_range",
        Conv::Number(10, 7000),
    ),
    ("OpenDoorsOnPathOnly", "hunt", "doors_on_path", Conv::Bool),
    (
        "AttackThroughDoors",
        "hunt",
        "attack_through_doors",
        Conv::Bool,
    ),
    ("AutoUnlockDoors", "hunt", "unlock_doors", Conv::Bool),
    ("DunPatrolCoverage", "hunt", "coverage", Conv::Coverage),
    (
        "DunPatrolSkipDeadEnds",
        "hunt",
        "dead_ends",
        Conv::Whole(0, 30),
    ),
    (
        "DunPatrolLookInSize",
        "hunt",
        "look_in",
        Conv::Number(300, 4000),
    ),
    ("DunPatrolSightYd", "hunt", "sight", Conv::Number(500, 6000)),
    ("DunPatrolAvoidFloors", "hunt", "avoid_floors", Conv::Bool),
    (
        "PatrolFollowsMonsters",
        "hunt",
        "follows_monsters",
        Conv::Bool,
    ),
    (
        "DunPatrolWallDistance",
        "hunt",
        "wall_distance",
        Conv::Number(50, 400),
    ),
    (
        "CampEmptyRadiusYd",
        "hunt",
        "camp_empty",
        Conv::Number(300, 6000),
    ),
    (
        "CampFightRadiusYd",
        "hunt",
        "camp_fight",
        Conv::Number(0, 6000),
    ),
    (
        "CampLootReachYd",
        "hunt",
        "camp_loot",
        Conv::Number(100, 3000),
    ),
    ("CampFellowsCount", "hunt", "camp_fellows", Conv::Bool),
    ("UseBuffItems", "auto_buff", "use_buff_items", Conv::Bool),
    (
        "UseDispelItems",
        "auto_heal",
        "use_dispel_items",
        Conv::Bool,
    ),
    (
        "UnboxAetheriaWhenIdle",
        "auto_loot",
        "rynth_unbox_aetheria",
        Conv::Bool,
    ),
    ("HuntOnLogin", "hunt", "on_login", Conv::Bool),
    ("PatrolOnLogin", "hunt", "patrol_on_login", Conv::Bool),
    (
        "StartMacroOnLogin",
        "keep_hunting",
        "start_on_login",
        Conv::Bool,
    ),
    (
        "EnableManaTapping",
        "auto_loot",
        "rynth_mana_tapping",
        Conv::Bool,
    ),
    (
        "ManaTapMinMana",
        "auto_loot",
        "rynth_mana_tap_min",
        Conv::Whole(0, 1_000_000),
    ),
    (
        "ManaStoneKeepCount",
        "auto_loot",
        "rynth_mana_stones_keep",
        Conv::Whole(0, 999),
    ),
    (
        "ManaTapMacroOff",
        "auto_loot",
        "rynth_mana_tap_macro_off",
        Conv::Bool,
    ),
    ("AutoConfirmCraft", "crafting", "auto_confirm", Conv::Bool),
    (
        "AutoConfirmCraftPercent",
        "crafting",
        "auto_confirm_percent",
        Conv::Whole(50, 100),
    ),
    ("MakeKitsWhenLow", "crafting", "kits_when_low", Conv::Bool),
    (
        "MakeKitsBelow",
        "crafting",
        "kits_below",
        Conv::Whole(1, 50),
    ),
    (
        "MakeKitsUpTo",
        "crafting",
        "kits_up_to",
        Conv::Whole(1, 100),
    ),
    (
        "ChatLootPickups",
        "diagnostics",
        "show_loot_pickups",
        Conv::Bool,
    ),
    ("ChatLootRule", "diagnostics", "show_loot_rule", Conv::Bool),
    (
        "ChatLootDetails",
        "diagnostics",
        "show_loot_details",
        Conv::Bool,
    ),
    ("ChatCasting", "diagnostics", "show_casting", Conv::Bool),
    ("ChatStatus", "diagnostics", "show_progress", Conv::Bool),
    (
        "ShowNoComponentsWarning",
        "diagnostics",
        "show_components_warning",
        Conv::Bool,
    ),
    ("AutoTradeEnabled", "auto_trade", "enabled", Conv::Bool),
    ("AutoTradeTestMode", "auto_trade", "test_mode", Conv::Bool),
    ("AutoTradeThink", "auto_trade", "think", Conv::Bool),
    (
        "AutoTradeOnlyFromMainPack",
        "auto_trade",
        "only_main_pack",
        Conv::Bool,
    ),
    (
        "AutoTradeAutoAccept",
        "auto_trade",
        "auto_accept",
        Conv::Bool,
    ),
    (
        "AutoTradeAutoAcceptChars",
        "auto_trade",
        "accept_from",
        Conv::Names,
    ),
    (
        "GiveQueueIntervalMs",
        "auto_trade",
        "give_interval_ms",
        Conv::GiveInterval,
    ),
    ("AutoVendorEnabled", "auto_vendor", "enabled", Conv::Bool),
    ("AutoVendorEnableBuying", "auto_vendor", "buy", Conv::Bool),
    ("AutoVendorEnableSelling", "auto_vendor", "sell", Conv::Bool),
    ("AutoVendorTestMode", "auto_vendor", "test_mode", Conv::Bool),
    ("AutoVendorThink", "auto_vendor", "think", Conv::Bool),
    (
        "AutoVendorShowMerchantInfo",
        "auto_vendor",
        "merchant_info",
        Conv::Bool,
    ),
    (
        "AutoVendorOnlyFromMainPack",
        "auto_vendor",
        "main_pack_only",
        Conv::Bool,
    ),
    (
        "AutoVendorTries",
        "auto_vendor",
        "tries",
        Conv::Whole(1, 20),
    ),
    (
        "AutoVendorTriesTime",
        "auto_vendor",
        "tries_ms",
        Conv::Whole(500, 30_000),
    ),
];

/// RynthAi's switches, and the features they are here.
const SWITCHES: [(&str, BotFeature); 5] = [
    ("EnableCombat", BotFeature::Combat),
    ("EnableLooting", BotFeature::Loot),
    ("EnableNavigation", BotFeature::CombatRoute),
    ("EnableBuffing", BotFeature::SelfBuff),
    ("KeepHuntingAfterDeath", BotFeature::CombatUnattended),
];

/// RynthAi's marks in the world, which Pyreal keeps for this computer, with their bounds.
const DISPLAY: [(&str, f64, f64); 5] = [
    ("NavRingThickness", 1.0, 16.0),
    ("NavLineThickness", 1.0, 16.0),
    ("NavLabelMode", 0.0, 2.0),
    ("NavGuideLine", 0.0, 1.0),
    ("ShowLosLine", 0.0, 1.0),
];

/// RynthAi's lists that come in, besides the monster rules, and the settings read with others.
const LISTS: [&str; 51] = [
    "StopMacroOnDeath",
    "LeaveGameOnDeath",
    "TravelToOwnCorpse",
    "MonsterNameBlacklist",
    "BlacklistedBuffFamilies",
    "ExtraBuffSpellIds",
    "NavOverlay",
    "TradeShop",
    "BuffBot",
    "CurrentNavPath",
    "CurrentLootPath",
    "CurrentMetaPath",
    "LosDebugLog",
    "EmergencyHealOn",
    "StaminaToHealthOn",
    "MissileEnvironmentResponse",
    "MagicEnvironmentResponse",
    "EnvironmentImpactLimit",
    "EnvironmentImpactWindowSec",
    "EnvironmentApproachMeters",
    "EnvironmentMinDistance",
    "EnvironmentSkipSec",
    "DunPatrolWallOneMetre",
    "EnableRaycasting",
    "UseArcs",
    "BowArcVelocity",
    "CrossbowArcVelocity",
    "AtlatlArcVelocity",
    "MagicArcVelocity",
    "MissileArcClearance",
    "MeleeThroughWalls",
    "MonsterRules",
    "SummonPets",
    "CustomPetRange",
    "PetMinMonsters",
    "PetAutoRefill",
    "PetRefillAtCharges",
    "KitePullMeters",
    "KiteTagFirst",
    "DisabledBuffs",
    "BlockedBuffItems",
    "ConsumableRules",
    "ItemRules",
    "RebuffWhenIdle",
    "RebuffIdleMarginMinutes",
    "PetElement",
    "EnableMissileCrafting",
    "MissileCraftTier",
    "MakeAmmoWhenLow",
    "MakeAmmoBelow",
    "MakeAmmoUpTo",
];

/// RynthAi's line of sight settings, as Auto-Combat's `[sight]` table: the name, the key, and
/// the least and most a speed or height may be.
const SIGHT: [(&str, &str, f64, f64); 9] = [
    ("EnableRaycasting", "check", 0.0, 0.0),
    ("UseArcs", "missile_arcs", 0.0, 0.0),
    ("MeleeThroughWalls", "melee_through_walls", 0.0, 0.0),
    ("LosDebugLog", "log", 0.0, 0.0),
    ("BowArcVelocity", "bow", 10.0, 80.0),
    ("CrossbowArcVelocity", "crossbow", 10.0, 80.0),
    ("AtlatlArcVelocity", "thrown", 10.0, 80.0),
    ("MagicArcVelocity", "arc_spell", 10.0, 80.0),
    ("MissileArcClearance", "arrow_height", 0.0, 3.0),
];

/// The `[sight]` table. A Magic Arc of 25, the default before RynthAi's arcs flew at ACE's own
/// speed, is that speed, 40, as RynthAi's MigrateMagicArcVelocity makes it.
fn sight(b: &mut Bundle, o: &serde_json::Map<String, Json>) {
    for (name, key, lo, hi) in SIGHT {
        let Some(v) = field(o, name) else {
            continue;
        };
        let value = if hi == 0.0 {
            boolean(v).map(toml::Value::from)
        } else {
            num(v).filter(|n| n.is_finite()).map(|n| {
                let n = if name == "MagicArcVelocity" && (n <= 0.0 || n == 25.0) {
                    40.0
                } else {
                    n
                };
                hundredths(n.clamp(lo, hi)).into()
            })
        };
        let Some(value) = value else {
            b.leave_out(name, "Its value isn't one Pyreal can use");
            continue;
        };
        let t = b.sections.entry("auto_combat".to_owned()).or_default();
        if let toml::Value::Table(inner) = t
            .entry("sight".to_owned())
            .or_insert_with(|| toml::Value::Table(toml::Table::new()))
        {
            inner.insert(key.to_owned(), value);
        }
        b.options.push(name.to_owned());
    }
}

/// RynthAi's Hitting the Environment settings, as Auto-Combat's `[environment]` table.
const ENVIRONMENT: [(&str, &str, Conv); 7] = [
    ("MissileEnvironmentResponse", "missile", Conv::Environment),
    ("MagicEnvironmentResponse", "magic", Conv::Environment),
    ("EnvironmentImpactLimit", "hits", Conv::Whole(1, 10)),
    (
        "EnvironmentImpactWindowSec",
        "window_seconds",
        Conv::Whole(5, 120),
    ),
    (
        "EnvironmentApproachMeters",
        "step_metres",
        Conv::Whole(1, 30),
    ),
    (
        "EnvironmentMinDistance",
        "closest_metres",
        Conv::Whole(1, 30),
    ),
    ("EnvironmentSkipSec", "skip_seconds", Conv::Whole(5, 300)),
];

/// The `[environment]` table.
fn environment(b: &mut Bundle, o: &serde_json::Map<String, Json>) {
    for (name, key, conv) in ENVIRONMENT {
        let Some(v) = field(o, name) else {
            continue;
        };
        let Some(value) = convert(conv, v) else {
            b.leave_out(name, "Its value isn't one Pyreal can use");
            continue;
        };
        let t = b.sections.entry("auto_combat".to_owned()).or_default();
        if let toml::Value::Table(inner) = t
            .entry("environment".to_owned())
            .or_insert_with(|| toml::Value::Table(toml::Table::new()))
        {
            inner.insert(key.to_owned(), value);
        }
        b.options.push(name.to_owned());
    }
}

/// RynthAi's switches of its emergency heal and Stamina To Health: a line switched off is 0.
fn lines_off(b: &mut Bundle, o: &serde_json::Map<String, Json>) {
    for (name, key) in [
        ("EmergencyHealOn", "health_emergency_below"),
        ("StaminaToHealthOn", "stamina_to_health_below"),
    ] {
        let Some(on) = field(o, name).and_then(boolean) else {
            continue;
        };
        if !on {
            b.set("auto_heal", key, toml::Value::Integer(0));
        }
        b.options.push(name.to_owned());
    }
}

/// RynthAi's Rebuff When Idle as Auto-Buff's idle line: off, none earlier than the rebuff line;
/// on, the rebuff line and the idle margin on it.
fn idle_rebuff(b: &mut Bundle, o: &serde_json::Map<String, Json>) {
    let Some(on) = field(o, "RebuffWhenIdle").and_then(boolean) else {
        return;
    };
    let or = |key: &str, d: f64| {
        field(o, key)
            .and_then(num)
            .filter(|v| v.is_finite())
            .unwrap_or(d)
    };
    let margin = or("RebuffIdleMarginMinutes", 2.0);
    let seconds = or("RebuffSecondsRemaining", 300.0) + margin * 60.0;
    let minutes = if on {
        pyreal_primitives::num::to_i64_f64((seconds / 60.0).round().clamp(0.0, 600.0))
    } else {
        0
    };
    b.set("auto_buff", "idle_minutes", toml::Value::Integer(minutes));
    if !on {
        // Kept for when it is turned on.
        let kept = pyreal_primitives::num::to_i64_f64(margin.round().clamp(0.0, 60.0));
        b.set(
            "auto_buff",
            "idle_margin_minutes",
            toml::Value::Integer(kept),
        );
    }
    b.options.push("RebuffWhenIdle".into());
}

/// A RynthAi Distance From Walls of 1.0 m, its old default (before 2026-12-14, when the patrol
/// hugged corners at ramps and steps), is taken as never set and comes in as the new default,
/// 2.5 m, unless `DunPatrolWallOneMetre` says 1.0 m was chosen in its window; nothing above 0 is
/// the default too (`MigrateDunPatrolWallDistance`).
fn old_wall_distance(b: &mut Bundle, o: &serde_json::Map<String, Json>) {
    let Some(walls) = field(o, "DunPatrolWallDistance")
        .and_then(num)
        .filter(|n| n.is_finite())
    else {
        return;
    };
    let chosen = field(o, "DunPatrolWallOneMetre").and_then(boolean) == Some(true);
    if walls <= 0.0 || ((walls - 1.0).abs() <= 0.001 && !chosen) {
        let new = pyreal_navigation::dungeon::options::DungeonPatrolOptions::WALL_CLEARANCE_DEFAULT;
        b.set("hunt", "wall_distance", toml::Value::Float(hundredths(new)));
    }
}

/// RynthAi's Spell Difficulty rows: its fighting numbers are Auto-Combat's `level_skills`, its
/// buffing numbers Auto-Buff's.
const SPELL_DIFFICULTY: [(&str, &str); 2] = [
    ("MinSkillLevelTier", "auto_combat"),
    ("BuffMinSkillLevelTier", "auto_buff"),
];

/// Whether `key` is a Spell Difficulty row, read by [`spell_difficulty`].
fn is_spell_difficulty(key: &str) -> bool {
    SPELL_DIFFICULTY.iter().any(|(prefix, _)| {
        (1..=8).any(|level| key.eq_ignore_ascii_case(&format!("{prefix}{level}")))
    })
}

/// The Spell Difficulty rows as `level_skills`. A row the file leaves out keeps RynthAi's number.
fn spell_difficulty(b: &mut Bundle, o: &serde_json::Map<String, Json>) {
    for (prefix, section) in SPELL_DIFFICULTY {
        let mut levels = pyreal_automation::SpellLevels::default();
        let mut found = false;
        for (level, skill) in (1..).zip(levels.0.iter_mut()) {
            let name = format!("{prefix}{level}");
            if let Some(n) = field(o, &name).and_then(int) {
                *skill = u32::try_from(n.clamp(1, 500)).unwrap_or(*skill);
                b.options.push(name);
                found = true;
            }
        }
        if found {
            let list: Vec<toml::Value> = levels.0.map(|n| i64::from(n).into()).to_vec();
            b.set(section, "level_skills", toml::Value::Array(list));
        }
    }
}

/// RynthAi's summoning and pull-away settings, as Auto-Combat's `[summons]` and `[kite]` tables.
fn pets_and_kite(b: &mut Bundle, o: &serde_json::Map<String, Json>) {
    let mut sub = |table: &str, key: &str, name: &str, v: Option<toml::Value>| {
        let Some(v) = v else {
            return;
        };
        let t = b.sections.entry("auto_combat".to_owned()).or_default();
        if let toml::Value::Table(inner) = t
            .entry(table.to_owned())
            .or_insert_with(|| toml::Value::Table(toml::Table::new()))
        {
            inner.insert(key.to_owned(), v);
        }
        b.options.push(name.to_owned());
    };
    let get = |k: &str| field(o, k);
    // Missile ammunition crafting and Make ammo when low, in RynthAi's own limits.
    sub(
        "ammo",
        "craft",
        "EnableMissileCrafting",
        get("EnableMissileCrafting")
            .and_then(boolean)
            .map(toml::Value::from),
    );
    sub(
        "ammo",
        "kind",
        "MissileCraftTier",
        get("MissileCraftTier")
            .and_then(Json::as_str)
            .map(|t| toml::Value::from(t.trim())),
    );
    sub(
        "ammo",
        "when_low",
        "MakeAmmoWhenLow",
        get("MakeAmmoWhenLow")
            .and_then(boolean)
            .map(toml::Value::from),
    );
    sub(
        "ammo",
        "below",
        "MakeAmmoBelow",
        get("MakeAmmoBelow")
            .and_then(int)
            .map(|n| n.clamp(1, 5000).into()),
    );
    sub(
        "ammo",
        "up_to",
        "MakeAmmoUpTo",
        get("MakeAmmoUpTo")
            .and_then(int)
            .map(|n| n.clamp(1, 10000).into()),
    );
    sub(
        "summons",
        "summon",
        "SummonPets",
        get("SummonPets").and_then(boolean).map(toml::Value::from),
    );
    sub(
        "summons",
        "range",
        "CustomPetRange",
        get("CustomPetRange")
            .and_then(num)
            .filter(|m| m.is_finite() && *m > 0.0)
            .map(|m| hundredths(m.clamp(1.0, 50.0)).into()),
    );
    sub(
        "summons",
        "monsters",
        "PetMinMonsters",
        get("PetMinMonsters")
            .and_then(int)
            .map(|n| n.clamp(1, 20).into()),
    );
    sub(
        "summons",
        "refill",
        "PetAutoRefill",
        get("PetAutoRefill")
            .and_then(boolean)
            .map(toml::Value::from),
    );
    sub(
        "summons",
        "refill_at",
        "PetRefillAtCharges",
        get("PetRefillAtCharges")
            .and_then(int)
            .map(|n| n.clamp(0, 999).into()),
    );
    sub(
        "kite",
        "metres",
        "KitePullMeters",
        get("KitePullMeters")
            .and_then(num)
            .filter(|m| m.is_finite())
            .map(|m| hundredths(m.clamp(3.0, 100.0)).into()),
    );
    sub(
        "kite",
        "tag_first",
        "KiteTagFirst",
        get("KiteTagFirst").and_then(boolean).map(toml::Value::from),
    );
    // Any ("") is the monster's own choice, which is Pyreal's too.
    let element = get("PetElement")
        .and_then(Json::as_str)
        .map(str::trim)
        .filter(|e| !e.is_empty());
    if let Some(e) = element {
        match pet_damage(e) {
            Some(d) => sub("summons", "element", "PetElement", Some(d.into())),
            None => b.leave_out("PetElement", "Its value isn't one Pyreal can use"),
        }
    }
}

/// Fields RynthAi saves and never reads: not carried, and not listed as left out.
const INERT: [&str; 34] = [
    "MacroSettingsIdx",
    "T11ItemAugsOverride",
    "FeatureServerNames",
    "ForceServerFeatures",
    "HandlerRingEvade",
    "AdvancedOptions",
    "ShowEditor",
    "MChargesWhenOff",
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
    "FastWeaponSwap",
    "HpFailsafeRecall",
    "EmbeddedNavs",
    "BuffRules",
    "MetaRules",
    "MetaRulesStructuralVersion",
];

/// The starts of the fields holding RynthAi's own windows: where they are, how they look and what
/// was picked in them.
const WINDOWS: [&str; 21] = [
    "Window",
    "Dash",
    "Map",
    "Radar",
    "ShowRadar",
    "ShowRynth",
    "SuppressRetail",
    "ChatOpacity",
    "ChatMaxLines",
    "ChatShowTimestamps",
    "ChatClickThrough",
    "BgOpacity",
    "ShowAdvancedWindow",
    "ShowSpellsWindow",
    "Selected",
    "ActiveNavIndex",
    "NavProfileIdx",
    "LootProfileIdx",
    "MetaProfileIdx",
    "BuffProfileIdx",
    "ProfileItemsChecked",
];

/// Settings Pyreal keeps elsewhere, or that say something about RynthAi's own setup, and why each
/// is left.
const ELSEWHERE: [(&str, &str); 9] = [
    ("FirstRunSetupDone", ""),
    ("MetaUnsaved", ""),
    ("YieldToVTank", ""),
    ("EnableFPSLimit", FRAME_RATE),
    ("TargetFPSFocused", FRAME_RATE),
    ("TargetFPSBackground", FRAME_RATE),
    (
        "TrackMobLocations",
        "One RynthSuite setting controls monster location tracking for all characters",
    ),
    ("EnableMeta", "Importing a profile does not enable a meta"),
    (
        "CurrentBuffProfilePath",
        "Create buff profiles in RynthSuite",
    ),
];
const FRAME_RATE: &str = "Set the frame rate in Pyreal's Settings window";

/// RynthAi's Heal Others lines, which a RynthAi without the switch kept but never acted on.
const HELPER_LINES: [&str; 3] = ["HealOthersAt", "RestamOthersAt", "InfuseOthersAt"];

/// The starts of fields that are another player's words, a key or a log: any not read by its own
/// name is neither read nor named.
const PRIVATE: [&str; 3] = ["TradeShop", "AutoTrade", "Chat"];

/// Whether `k` starts with one of `starts`.
fn starts(k: &str, starts: &[&str]) -> bool {
    starts.iter().any(|p| {
        k.get(..p.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(p))
    })
}

/// The names of a list, trimmed, without the empty ones.
fn names_of(v: &Json) -> Vec<String> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(Json::as_str)
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .take(MAX_ENTRIES)
        .map(str::to_owned)
        .collect()
}

/// The whole numbers over 0 of a list, each once.
fn ids_of(o: &serde_json::Map<String, Json>, name: &str) -> Vec<i64> {
    let mut seen = std::collections::BTreeSet::new();
    field(o, name)
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .take(MAX_ENTRIES)
        .filter_map(int)
        .filter(|n| *n > 0 && seen.insert(*n))
        .collect()
}

/// What is done after a death: Stop Macro On Death, which Leave Game goes with, then Travel To
/// Own Corpse.
fn after_death(b: &mut Bundle, o: &serde_json::Map<String, Json>) {
    let stop = field(o, "StopMacroOnDeath").and_then(boolean);
    let travel = field(o, "TravelToOwnCorpse").and_then(boolean);
    let leave = field(o, "LeaveGameOnDeath")
        .and_then(int)
        .map(|n| n.clamp(0, 2));
    for (name, there) in [
        ("StopMacroOnDeath", stop.is_some()),
        ("TravelToOwnCorpse", travel.is_some()),
        ("LeaveGameOnDeath", leave.is_some()),
    ] {
        if there {
            b.options.push(name.to_owned());
        }
    }
    if stop.is_none() && travel.is_none() && leave.is_none() {
        return;
    }
    let leaves = leave.unwrap_or(0) > 0;
    let after = if stop == Some(true) || leaves {
        "stop"
    } else if travel == Some(true) {
        "go_back"
    } else {
        "leave_corpse"
    };
    b.set("keep_hunting", "after_death", after);
    if let Some(n) = leave {
        b.set("keep_hunting", "log_out_minutes", i64::from(n > 0));
        b.set("keep_hunting", "close_game", n == 2);
    }
}

/// RynthAi's Extra Buff Spells and Blacklisted Buff Families, which are a spell's id and a spell
/// category here made into the families of this world's spells.
fn buff_lists(b: &mut Bundle, o: &serde_json::Map<String, Json>, names: &dyn WorldNames) {
    let mut skip: Vec<String> = Vec::new();
    for id in ids_of(o, "BlacklistedBuffFamilies") {
        let found = names.families_of_category(id);
        if found.is_empty() {
            b.leave_out(
                format!("Family {id} in BlacklistedBuffFamilies"),
                "This buff family is unavailable on this server",
            );
        }
        skip.extend(found);
    }
    // A blacklisted family stands over an extra spell of it.
    let mut extra: Vec<String> = Vec::new();
    for id in ids_of(o, "ExtraBuffSpellIds") {
        match names.family_of_spell(id) {
            Some(f) if skip.contains(&f) || extra.contains(&f) => {}
            Some(f) => extra.push(f),
            None => b.leave_out(
                format!("Spell {id} in ExtraBuffSpellIds"),
                "This buff ID is unavailable on this server",
            ),
        }
    }
    for (key, list) in [("skip", skip), ("extra", extra)] {
        for f in list {
            b.push("auto_buff", key, f);
        }
    }
}

/// RynthAi's Monster Blacklist as rules that leave a monster alone: any name holding one of its
/// words, whatever another rule says.
fn blacklist(b: &mut Bundle, o: &serde_json::Map<String, Json>) {
    let mut seen = std::collections::BTreeSet::new();
    let words: Vec<String> = field(o, "MonsterNameBlacklist")
        .map(names_of)
        .unwrap_or_default()
        .into_iter()
        .filter(|w| seen.insert(w.to_lowercase()))
        .collect();
    if words.is_empty() {
        return;
    }
    if words.len() > MAX_BLACKLIST {
        b.leave_out(
            "MonsterNameBlacklist",
            format!("The list exceeds the limit of {MAX_BLACKLIST} names"),
        );
        return;
    }
    b.options.push("MonsterNameBlacklist".to_owned());
    let mut rows: Vec<toml::Value> = words
        .iter()
        .map(|w| {
            table([
                ("name", w.as_str().into()),
                ("priority", (-1).into()),
                ("attack", true.into()),
                ("match", "part".into()),
            ])
            .into()
        })
        .collect();
    let low: Vec<String> = words.iter().map(|w| w.to_lowercase()).collect();
    let t = b.sections.entry("auto_combat".to_owned()).or_default();
    if let Some(toml::Value::Array(old)) = t.remove("monster") {
        // A rule for a longer name would stand over the blacklist's.
        rows.extend(old.into_iter().map(|mut r| {
            let name = r
                .get("name")
                .and_then(toml::Value::as_str)
                .unwrap_or_default()
                .to_lowercase();
            if low.iter().any(|w| name.contains(w)) {
                if let Some(t) = r.as_table_mut() {
                    t.insert("priority".into(), (-1).into());
                }
            }
            r
        }));
    }
    t.insert("monster".into(), rows.into());
}

/// RynthAi's Nav Overlay: the recording and the breadcrumb trail. Its colors are Pyreal's own.
fn nav_overlay(b: &mut Bundle, o: &serde_json::Map<String, Json>) {
    let Some(nav) = field(o, "NavOverlay").and_then(Json::as_object) else {
        return;
    };
    for (name, key, conv) in [
        (
            "RecordSpacingYards",
            "record_spacing",
            Conv::Number(100, 5_000),
        ),
        ("RecordPortals", "record_portals", Conv::Bool),
        (
            "RecordPauseAfterPortalMs",
            "portal_pause_ms",
            Conv::Whole(0, 30_000),
        ),
        ("TrackBreadcrumbs", "breadcrumbs", Conv::Bool),
        (
            "BreadcrumbSpacingYards",
            "breadcrumb_spacing",
            Conv::Number(50, 5_000),
        ),
        (
            "BreadcrumbMaxPoints",
            "breadcrumbs_most",
            Conv::Whole(20, 2_000),
        ),
    ] {
        if let Some(v) = field(nav, name).and_then(|v| convert(conv, v)) {
            b.set("routes", key, v);
            b.options.push(name.to_owned());
        }
    }
}

/// RynthAi's Trade Shop: its ways and its listings. Its ledger, which names buyers, is not read,
/// and the shop itself never comes in open.
fn trade_shop(b: &mut Bundle, o: &serde_json::Map<String, Json>) {
    const CHANNELS: [&str; 6] = ["trade", "general", "lfg", "roleplay", "society", "local"];
    let Some(shop) = field(o, "TradeShop").and_then(Json::as_object) else {
        return;
    };
    let whole =
        |o: &serde_json::Map<String, Json>, k: &str| field(o, k).and_then(int).filter(|n| *n >= 0);
    let mut set = |key: &str, v: Option<toml::Value>| {
        if let Some(v) = v {
            b.set("trade_shop", key, v);
        }
    };
    let on = |o: &serde_json::Map<String, Json>, k: &str| {
        field(o, k).and_then(boolean).map(toml::Value::from)
    };
    set(
        "mode",
        whole(shop, "Mode").map(|n| if n == 1 { "text" } else { "stock" }.into()),
    );
    set("confirm_each_sale", on(shop, "ConfirmEachSale"));
    if let Some(rates) = field(shop, "Rates").and_then(Json::as_object) {
        set("pyreals", on(rates, "AcceptPyreals"));
        set("notes", on(rates, "AcceptTradeNotes"));
        set("keys", on(rates, "AcceptLegendaryKeys"));
        set(
            "pyreals_per_key",
            field(rates, "PyrealsPerLegendaryKey")
                .and_then(int)
                .map(|n| n.max(0).into()),
        );
    }
    set("advertise", on(shop, "AdvertiseEnabled"));
    set(
        "channel",
        whole(shop, "AdvertiseChannel")
            .and_then(|n| CHANNELS.get(usize::try_from(n).ok()?))
            .map(|c| (*c).into()),
    );
    set(
        "advertise_seconds",
        whole(shop, "AdvertiseIntervalSec").map(|n| n.clamp(300, 3_600).into()),
    );
    set(
        "prefix",
        field(shop, "AdvertisePrefix")
            .and_then(Json::as_str)
            .map(toml::Value::from),
    );
    for l in field(shop, "Listings")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .filter_map(Json::as_object)
        .take(MAX_ENTRIES)
    {
        let words = |k: &str| field(l, k).and_then(Json::as_str).unwrap_or_default();
        let mut row = table([
            ("name", words("Name").into()),
            ("price", whole(l, "PricePyreals").unwrap_or(0).into()),
            (
                "enabled",
                field(l, "Enabled").and_then(boolean).unwrap_or(true).into(),
            ),
        ]);
        for (key, k) in [("description", "Description"), ("held_by", "HeldBy")] {
            if !words(k).is_empty() {
                row.insert(key.into(), words(k).into());
            }
        }
        for (key, k) in [
            ("object", "ObjectId"),
            ("class", "Wcid"),
            ("stack", "Stack"),
        ] {
            if let Some(n) = whole(l, k).filter(|n| *n > 0) {
                row.insert(key.into(), n.into());
            }
        }
        b.push("trade_shop", "listing", row);
    }
    b.options.push("TradeShop".to_owned());
}

/// RynthAi's Buff Bot.
fn buff_bot(b: &mut Bundle, o: &serde_json::Map<String, Json>) {
    let Some(bot) = field(o, "BuffBot").and_then(Json::as_object) else {
        return;
    };
    for (name, key, conv) in [
        ("Enabled", "enabled", Conv::Bool),
        ("Keyword", "keyword", Conv::Text),
        ("RangeMeters", "range", Conv::Number(200, 6_000)),
        ("AnyoneMayAsk", "anyone_may_ask", Conv::Bool),
        ("AllowList", "allow", Conv::Names),
        ("AllowFellowship", "allow_fellowship", Conv::Bool),
        ("AllowAllegiance", "allow_allegiance", Conv::Bool),
        ("Buffs", "buffs", Conv::Names),
        ("MaxQueue", "max_queue", Conv::Whole(1, 50)),
    ] {
        if let Some(v) = field(bot, name).and_then(|v| convert(conv, v)) {
            b.set("buff_bot", key, v);
        }
    }
    b.options.push("BuffBot".to_owned());
}

/// The route, loot profile and meta the profile had loaded, by file name alone.
fn loaded(b: &mut Bundle, o: &serde_json::Map<String, Json>) {
    for (name, of) in [
        ("CurrentNavPath", Loaded::Route as fn(String) -> Loaded),
        ("CurrentLootPath", Loaded::Loot),
        ("CurrentMetaPath", Loaded::Meta),
    ] {
        let file = field(o, name)
            .and_then(Json::as_str)
            .and_then(|p| p.rsplit(['/', '\\']).next())
            .map(str::trim)
            .filter(|f| !f.is_empty());
        if let Some(f) = file {
            b.loaded.push(of(f.to_owned()));
        } else if name == "CurrentMetaPath"
            && field(o, "MetaRules")
                .and_then(Json::as_array)
                .is_some_and(|r| !r.is_empty())
        {
            b.leave_out(
                "MetaRules",
                "Export the embedded meta from RynthAi and copy it to the Meta folder",
            );
        }
    }
}

/// A RynthAi consumable type as an `[items].assist` kind: kits are `kit`, its potions `health`,
/// `stamina` and `mana`, mana stones `stone`, and lockpicks and the rest kept by kind.
fn consumable_kind(t: &str) -> &'static str {
    match t.to_ascii_lowercase().as_str() {
        "healthkit" | "staminakit" | "manakit" | "kit" => "kit",
        "healthpotion" | "health" => "health",
        "staminapotion" | "stamina" => "stamina",
        "manapotion" | "mana" => "mana",
        "manastone" | "stone" => "stone",
        "manacharge" | "charge" => "charge",
        "lockpick" => "lockpick",
        _ => "general",
    }
}

fn hundredths(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// RynthAi's number of an attack height.
fn height(n: i64) -> &'static str {
    match n {
        0 => "low",
        2 => "high",
        _ => "medium",
    }
}

/// Pyreal's power mode for RynthAi's name of one, as its rules save it; none for Default.
fn power_mode(name: &str) -> Option<&'static str> {
    let squeezed: String = name
        .chars()
        .filter(|c| c.is_ascii_alphabetic())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    match squeezed.as_str() {
        "high" => Some("high"),
        "reckless" => Some("reckless"),
        "variable" => Some("variable"),
        "recklessvariable" => Some("reckless-variable"),
        _ => None,
    }
}

fn convert(c: Conv, v: &Json) -> Option<toml::Value> {
    Some(match c {
        Conv::Percent => {
            pyreal_primitives::num::to_i64_f64(num(v)?.round().clamp(0.0, 100.0)).into()
        }
        Conv::Metres => hundredths(num(v)?).into(),
        Conv::LootYards(own) => {
            let y = Some(num(v)?).filter(|y| y.is_finite() && *y > 0.0);
            hundredths(y.map_or(f64::from(own), |y| if y <= 1.0 { y * 240.0 } else { y })).into()
        }
        Conv::NavReach => {
            hundredths(Some(num(v)?).filter(|m| m.is_finite())?.clamp(0.5, 20.0)).into()
        }
        Conv::Ranking => match int(v)? {
            0 => "weakest",
            1 => "nearest",
            2 => "farthest",
            3 => "least_turning",
            _ => return None,
        }
        .into(),
        Conv::OffHand => off_hand(v)?.into(),
        Conv::Minutes => {
            pyreal_primitives::num::to_i64_f64((num(v)? / 60.0).round().clamp(0.0, 600.0)).into()
        }
        Conv::Bool => boolean(v)?.into(),
        Conv::SecondsOn(lo, hi) => match int(v)? {
            n if n > 0 => n.clamp(lo, hi).into(),
            _ => 0.into(),
        },
        Conv::Height => height(int(v)?).into(),
        Conv::HeightOrSet => match int(v)? {
            n if n < 0 => "attack",
            n => height(n),
        }
        .into(),
        Conv::Power => match int(v)? {
            n if n < 0 => "auto".into(),
            n => n.min(100).into(),
        },
        Conv::Order => {
            let letters = v.as_str()?.trim().to_ascii_uppercase();
            pyreal_automation::power::height_order(&letters)
                .map_or_else(|| "HML".to_owned(), |_| letters)
                .into()
        }
        Conv::Fellows => match int(v)? {
            o if o >= 2 => "all corpses",
            1 => "fellowship",
            _ => "my kills",
        }
        .into(),
        Conv::LootMode => if int(v)? == 1 { "rares" } else { "profile" }.into(),
        Conv::HuntPick => match int(v)? {
            n if n >= 2 => "experience",
            1 => "pack",
            _ => "nearest",
        }
        .into(),
        Conv::Environment => match int(v)? {
            1 => "closer",
            2 => "new_target",
            3 => "closer_then_new",
            _ => "off",
        }
        .into(),
        Conv::Whole(lo, hi) => int(v)?.clamp(lo, hi).into(),
        Conv::Number(lo, hi) => {
            let n = v.as_f64().filter(|n| n.is_finite())?;
            let n = n.clamp(f64::from(lo) / 100.0, f64::from(hi) / 100.0);
            // Written as the file wrote it, without a float's long tail.
            ((n * 100.0).round() / 100.0).into()
        }
        Conv::Text => v.as_str()?.trim().to_owned().into(),
        Conv::Coverage => match int(v)? {
            1 => "loops",
            2 => "everything",
            3 => "sweep",
            _ => "patrol",
        }
        .into(),
        Conv::WholeOr(own, lo, hi) => match int(v)? {
            n if n > 0 => n.clamp(lo, hi).into(),
            _ => own.into(),
        },
        Conv::NumberOr(own, lo, hi) => {
            if num(v)? > 0.0 {
                return convert(Conv::Number(lo, hi), v);
            }
            (f64::from(own) / 100.0).into()
        }
        Conv::Names => names_of(v)
            .into_iter()
            .map(toml::Value::from)
            .collect::<Vec<_>>()
            .into(),
        Conv::GiveInterval => match int(v)? {
            n if n > 0 && n != 150 => n.min(2_000).into(),
            _ => 0.into(),
        },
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
        Json::Array(list) => {
            let around = Around {
                reach: Reach::default(),
                items: BTreeMap::new(),
                names,
            };
            if let Some(off) = monster_rules(&mut b, list, &around) {
                b.set("auto_combat", "off_hand", off);
                b.options.push("OffhandId on the Default row".into());
            }
        }
        Json::Object(o) => {
            let around = Around {
                reach: Reach::of(o),
                items: listed_items(o),
                names,
            };
            let mut default_off = None;
            let mut windows = false;
            for (key, value) in o {
                let k = key.as_str();
                if INERT.iter().any(|i| i.eq_ignore_ascii_case(k)) {
                    continue;
                }
                if starts(k, &WINDOWS) {
                    windows = true;
                    continue;
                }
                if HELPER_LINES.iter().any(|h| h.eq_ignore_ascii_case(k))
                    && !o.keys().any(|x| x.eq_ignore_ascii_case("HealOthersOn"))
                {
                    continue;
                }
                // RynthAi counts a blast's or a wall's monsters only with that range set.
                if (k.eq_ignore_ascii_case("MinBlastTargets") && !around.reach.blast_waits())
                    || (k.eq_ignore_ascii_case("MinWallTargets") && !around.reach.walls())
                {
                    continue;
                }
                if k.eq_ignore_ascii_case("MonsterRules") {
                    if let Json::Array(list) = value {
                        default_off = monster_rules(&mut b, list, &around);
                    }
                } else if k.eq_ignore_ascii_case("DisabledBuffs") {
                    for s in value
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Json::as_str)
                        .take(MAX_ENTRIES)
                    {
                        let s = pyreal_automation::buff_name(s);
                        b.names.push(("spell", s.to_owned()));
                        b.push("auto_buff", "skip", s);
                    }
                } else if k.eq_ignore_ascii_case("BlockedBuffItems") {
                    if value.as_array().is_some_and(|a| !a.is_empty()) {
                        b.leave_out(
                            k,
                            "Use Buff Items tries all its predefined items here, with no list to block them",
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
                        // A pet's essence is one Auto-Combat summons from.
                        if field(r, "Type")
                            .and_then(Json::as_str)
                            .is_some_and(|t| t.eq_ignore_ascii_case("Pet"))
                        {
                            b.names.push(("item", name.to_owned()));
                            let t = b.sections.entry("auto_combat".to_owned()).or_default();
                            if let toml::Value::Table(s) = t
                                .entry("summons".to_owned())
                                .or_insert_with(|| toml::Value::Table(toml::Table::new()))
                            {
                                if let toml::Value::Array(a) = s
                                    .entry("essences".to_owned())
                                    .or_insert_with(|| toml::Value::Array(Vec::new()))
                                {
                                    a.push(name.into());
                                }
                            }
                            continue;
                        }
                        let kind =
                            consumable_kind(field(r, "Type").and_then(Json::as_str).unwrap_or(""));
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
                        // Its weapons list, in order, is Auto-Combat's: what Auto picks from,
                        // the caster it debuffs with and the shield it puts on.
                        let listed = b
                            .sections
                            .get("auto_combat")
                            .and_then(|t| t.get("weapons"))
                            .and_then(toml::Value::as_array)
                            .is_some_and(|a| {
                                a.iter()
                                    .filter_map(toml::Value::as_str)
                                    .any(|w| w.eq_ignore_ascii_case(name.trim()))
                            });
                        if !name.trim().is_empty() && !listed {
                            b.names.push(("item", name.to_owned()));
                            b.push("auto_combat", "weapons", name.trim());
                            if !b.options.iter().any(|o| o == "ItemRules") {
                                b.options.push("ItemRules".to_owned());
                            }
                        }
                        // Kept buffed is every row's default: only a shield marked No buff
                        // says anything.
                        let shield = field(r, "Action")
                            .and_then(Json::as_str)
                            .is_some_and(|a| a.eq_ignore_ascii_case("Shield"));
                        if shield && field(r, "KeepBuffed").and_then(boolean) == Some(false) {
                            b.push(
                                "auto_buff",
                                "item",
                                table([("name", name.into()), ("never", true.into())]),
                            );
                        }
                    }
                } else if k.eq_ignore_ascii_case("CustomBuffItems") {
                    for name in value
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Json::as_object)
                        .take(MAX_ENTRIES)
                        .filter_map(|r| field(r, "Name").and_then(Json::as_str))
                        .map(str::trim)
                        .filter(|n| !n.is_empty())
                    {
                        b.leave_out(
                            format!("{name} in CustomBuffItems"),
                            "Use Buff Items supports only its predefined items",
                        );
                    }
                } else if let Some((n, f)) =
                    SWITCHES.iter().find(|(n, _)| n.eq_ignore_ascii_case(k))
                {
                    match boolean(value) {
                        Some(on) => {
                            b.switches.push((*f, on));
                            b.options.push((*n).to_owned());
                        }
                        None => b.leave_out(k, "Its value isn't one Pyreal can use"),
                    }
                } else if let Some((n, lo, hi)) =
                    DISPLAY.iter().find(|(n, ..)| n.eq_ignore_ascii_case(k))
                {
                    let v = boolean(value)
                        .filter(|_| *hi == 1.0)
                        .map(f64::from)
                        .or_else(|| num(value));
                    match v.filter(|v| v.is_finite()) {
                        // A Waypoint Labels RynthAi has no name for is off.
                        Some(v) if *n == "NavLabelMode" && !(*lo..=*hi).contains(&v) => {
                            b.display.push((n, 0.0));
                        }
                        Some(v) => b.display.push((n, v.clamp(*lo, *hi))),
                        None => {
                            b.leave_out(k, "Its value isn't one Pyreal can use");
                            continue;
                        }
                    }
                    b.options.push((*n).to_owned());
                } else if let Some((_, why)) =
                    ELSEWHERE.iter().find(|(n, _)| n.eq_ignore_ascii_case(k))
                {
                    let says = value.as_str().is_none_or(|t| !t.trim().is_empty())
                        && !(k.eq_ignore_ascii_case("EnableMeta") && boolean(value) != Some(true));
                    if !why.is_empty() && says {
                        b.leave_out(k, *why);
                    }
                } else if let Some((n, section, key, conv)) =
                    OPTIONS.iter().find(|(n, ..)| n.eq_ignore_ascii_case(k))
                {
                    match convert(*conv, value) {
                        Some(v) => {
                            b.set(section, key, v);
                            b.options.push((*n).to_owned());
                        }
                        None => b.leave_out(k, "Its value isn't one Pyreal can use"),
                    }
                } else if !is_spell_difficulty(k)
                    && !LISTS.iter().any(|l| l.eq_ignore_ascii_case(k))
                    && !starts(k, &PRIVATE)
                {
                    b.leave_out(k, "Pyreal does not support this RynthAi option");
                }
            }
            if windows {
                b.leave_out(
                    "RynthAi window, map, radar and chat settings",
                    "Pyreal manages window positions and appearance separately",
                );
            }
            idle_rebuff(&mut b, o);
            spell_difficulty(&mut b, o);
            pets_and_kite(&mut b, o);
            sight(&mut b, o);
            environment(&mut b, o);
            lines_off(&mut b, o);
            old_wall_distance(&mut b, o);
            after_death(&mut b, o);
            blacklist(&mut b, o);
            buff_lists(&mut b, o, names);
            nav_overlay(&mut b, o);
            trade_shop(&mut b, o);
            buff_bot(&mut b, o);
            loaded(&mut b, o);
            // RynthAi's one nav reach is its follow distance and its route points' both.
            if let Some(reach) = b.sections.get("follow").and_then(|t| t.get("range")) {
                let reach = reach.clone();
                b.set("hunt", "arrive", reach);
            }
            // The Default row's off hand stands over the global setting, whichever came first.
            if let Some(off) = default_off {
                b.set("auto_combat", "off_hand", off);
                if !b.options.iter().any(|o| o == "OffhandDefault") {
                    b.options.push("OffhandId on the Default row".into());
                }
            }
        }
        _ => {}
    }
    b
}
