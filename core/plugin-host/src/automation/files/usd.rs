//! VTank settings profiles (`.usd`): read into the engine's settings, and written from them.
//!
//! A profile is typed tables, one value a line (read from the profiles players published, as the
//! Tank's profile module and RynthSuite's importer read them; no VTank code was consulted):
//!
//! ```text
//! 8                     tables (absent in some profiles, which start with a table's name)
//! MyMonsters            a table's name
//! 21                    its columns
//! MonsterName …         the column names
//! y n n …               a flag a column
//! 2                     rows
//! s / <DEFAULT> …       each cell: a type tag (i, s, d, b) and the value
//! ```
//!
//! A profile without the count may give its options after the tables as loose records (`s`, the
//! name, a tag, the value); they are read as the `Settings` table. Writing follows the Tank's
//! layout: the count, the eight tables in name order, line ends `\r\n`.

use super::bundle::{table, Bundle, Kind, WorldNames};

/// The most tables, columns, rows and cells a profile read here may hold.
pub const MAX_TABLES: usize = 64;
pub const MAX_COLUMNS: usize = 64;
pub const MAX_ROWS: usize = 100_000;
pub const MAX_CELLS: usize = 1_000_000;
/// The longest line read.
pub const MAX_LINE: usize = 64 * 1024;

/// One cell.
#[derive(Debug, Clone, PartialEq)]
pub enum Cell {
    Int(i64),
    Num(f64),
    Bool(bool),
    Str(String),
}

impl Cell {
    #[must_use]
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Int(i) => Some(*i),
            Self::Num(n) if n.fract() == 0.0 && n.abs() < 9.0e15 => {
                Some(pyreal_primitives::num::to_i64_f64(*n))
            }
            Self::Str(s) => s.trim().parse().ok(),
            _ => None,
        }
    }

    #[must_use]
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            #[allow(clippy::cast_precision_loss)]
            Self::Int(i) => Some(*i as f64),
            Self::Num(n) => Some(*n),
            Self::Str(s) => s.trim().parse().ok(),
            Self::Bool(_) => None,
        }
    }

    #[must_use]
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(*b),
            Self::Int(i) => Some(*i != 0),
            Self::Str(s) => match s.trim().to_ascii_lowercase().as_str() {
                "true" | "on" | "yes" | "1" => Some(true),
                "false" | "off" | "no" | "0" => Some(false),
                _ => None,
            },
            Self::Num(_) => None,
        }
    }

    #[must_use]
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Str(s) => Some(s),
            _ => None,
        }
    }

    /// The cell's text whatever its type.
    #[must_use]
    pub fn text(&self) -> String {
        match self {
            Self::Int(i) => i.to_string(),
            Self::Num(n) => n.to_string(),
            Self::Bool(b) => (if *b { "True" } else { "False" }).to_owned(),
            Self::Str(s) => s.clone(),
        }
    }
}

/// One table: its columns and rows.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Table {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Cell>>,
}

impl Table {
    /// The cell of `column` in `row`, by the column's name without case.
    #[must_use]
    pub fn get<'a>(&self, row: &'a [Cell], column: &str) -> Option<&'a Cell> {
        self.columns
            .iter()
            .position(|c| c.eq_ignore_ascii_case(column))
            .and_then(|i| row.get(i))
    }
}

/// A profile: its tables in the file's order.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Usd {
    pub tables: Vec<(String, Table)>,
}

impl Usd {
    #[must_use]
    pub fn table(&self, name: &str) -> Option<&Table> {
        self.tables
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, t)| t)
    }
}

struct Lines<'a> {
    text: &'a str,
    at: usize,
    line: usize,
}

impl<'a> Lines<'a> {
    fn peek(&self) -> Option<&'a str> {
        let rest = self.text.get(self.at..)?;
        if rest.is_empty() {
            return None;
        }
        let end = rest.find('\n').unwrap_or(rest.len());
        Some(rest[..end].strip_suffix('\r').unwrap_or(&rest[..end]))
    }

    fn next(&mut self, what: &str) -> Result<&'a str, String> {
        let l = self
            .peek()
            .ok_or_else(|| format!("the file ends before {what} (line {})", self.line + 1))?;
        let rest = &self.text[self.at..];
        self.at += rest.find('\n').map_or(rest.len(), |i| i + 1);
        self.line += 1;
        if l.len() > MAX_LINE {
            return Err(format!(
                "line {} is longer than {MAX_LINE} bytes",
                self.line
            ));
        }
        Ok(l)
    }

    fn count(&mut self, what: &str, max: usize) -> Result<usize, String> {
        let l = self.next(what)?.trim();
        let n: i64 = l
            .parse()
            .map_err(|_| format!("line {}: {l:?} is not {what}", self.line))?;
        usize::try_from(n)
            .ok()
            .filter(|n| *n <= max)
            .ok_or_else(|| format!("line {}: {n} is not {what} (at most {max})", self.line))
    }

    fn cell(&mut self) -> Result<Cell, String> {
        let tag = self.next("a cell's type")?.trim().to_owned();
        let v = self.next("a cell's value")?;
        let at = self.line;
        Ok(match tag.as_str() {
            "i" => Cell::Int(
                v.trim()
                    .parse()
                    .map_err(|_| format!("line {at}: {v:?} is not a whole number"))?,
            ),
            "d" => Cell::Num(
                v.trim()
                    .replace(',', ".")
                    .parse()
                    .map_err(|_| format!("line {at}: {v:?} is not a number"))?,
            ),
            "b" => Cell::Bool(v.trim().eq_ignore_ascii_case("true")),
            "s" => Cell::Str(v.to_owned()),
            other => {
                return Err(format!(
                    "line {}: {other:?} is not a cell type this reader knows (i, s, d, b)",
                    at - 1
                ))
            }
        })
    }

    fn table(&mut self, cells: &mut usize) -> Result<Table, String> {
        let columns = self.count("a column count", MAX_COLUMNS)?;
        if columns == 0 {
            return Err(format!("line {}: a table with no columns", self.line));
        }
        let names: Vec<String> = (0..columns)
            .map(|_| self.next("a column's name").map(|s| s.trim().to_owned()))
            .collect::<Result<_, _>>()?;
        for _ in 0..columns {
            self.next("a column's flag")?;
        }
        let rows = self.count("a row count", MAX_ROWS)?;
        let mut out = Vec::new();
        for _ in 0..rows {
            *cells += columns;
            if *cells > MAX_CELLS {
                return Err(format!("more than {MAX_CELLS} cells"));
            }
            out.push(
                (0..columns)
                    .map(|_| self.cell())
                    .collect::<Result<_, _>>()?,
            );
        }
        Ok(Table {
            columns: names,
            rows: out,
        })
    }
}

/// Read a profile's text.
///
/// # Errors
/// Not a profile; the error says the line where it stopped making sense.
pub fn read(text: &str) -> Result<Usd, String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut l = Lines {
        text,
        at: 0,
        line: 0,
    };
    let mut usd = Usd::default();
    let mut cells = 0;
    let first = l.peek().map(str::trim).unwrap_or_default();
    if let Ok(count) = first.parse::<i64>() {
        l.next("the table count")?;
        let count = usize::try_from(count)
            .ok()
            .filter(|c| (1..=MAX_TABLES).contains(c))
            .ok_or_else(|| format!("{count} tables is not a settings profile"))?;
        for _ in 0..count {
            let name = l.next("a table's name")?.trim().to_owned();
            if name.is_empty() {
                return Err(format!("line {}: a table with no name", l.line));
            }
            let t = l.table(&mut cells).map_err(|e| format!("{name}: {e}"))?;
            usd.tables.push((name, t));
        }
        return Ok(usd);
    }
    // No count: tables by name, then loose option records.
    let mut options = Table {
        columns: vec!["Setting".into(), "Value".into()],
        rows: Vec::new(),
    };
    while let Some(line) = l.peek() {
        let line = line.trim();
        if line.is_empty() {
            l.next("a line")?;
            continue;
        }
        if line == "s" {
            l.next("an option")?;
            let name = l.next("an option's name")?.trim().to_owned();
            let value = l.cell().map_err(|e| format!("{name}: {e}"))?;
            cells += 2;
            if cells > MAX_CELLS || options.rows.len() >= MAX_ROWS {
                return Err("too many options".into());
            }
            options.rows.push(vec![Cell::Str(name), value]);
            continue;
        }
        if line.contains(char::is_whitespace) || usd.tables.len() >= MAX_TABLES {
            return Err(format!(
                "line {}: {line:?} is neither a table's name nor an option",
                l.line + 1
            ));
        }
        let name = l.next("a table's name")?.trim().to_owned();
        let t = l.table(&mut cells).map_err(|e| format!("{name}: {e}"))?;
        usd.tables.push((name, t));
    }
    if usd.tables.is_empty() && options.rows.is_empty() {
        return Err("it holds no tables".into());
    }
    if !options.rows.is_empty() {
        usd.tables.push(("Settings".into(), options));
    }
    Ok(usd)
}

/// A profile as text, in the Tank's layout.
#[must_use]
pub fn write(usd: &Usd) -> String {
    let mut out = vec![usd.tables.len().to_string()];
    for (name, t) in &usd.tables {
        out.push(name.clone());
        out.push(t.columns.len().to_string());
        out.extend(t.columns.iter().cloned());
        for i in 0..t.columns.len() {
            out.push((if i == 0 { "y" } else { "n" }).to_owned());
        }
        out.push(t.rows.len().to_string());
        for row in &t.rows {
            for c in row {
                let (tag, v) = match c {
                    Cell::Int(i) => ("i", i.to_string()),
                    Cell::Num(n) => ("d", format_num(*n)),
                    Cell::Bool(b) => ("b", (if *b { "True" } else { "False" }).to_owned()),
                    // A line end inside a value would end the cell early.
                    Cell::Str(s) => ("s", s.replace(['\r', '\n'], " ")),
                };
                out.push(tag.to_owned());
                out.push(v);
            }
        }
    }
    let mut s = out.join("\r\n");
    s.push_str("\r\n");
    s
}

/// A number as the profile writes it, read back the same.
fn format_num(n: f64) -> String {
    let s = format!("{n}");
    if s.contains(['.', 'e', 'E']) || !n.is_finite() {
        s
    } else {
        format!("{s}.0")
    }
}

/// The meters in a map unit, the unit VTank's distances are in.
pub const UNIT: f64 = 240.0;

/// A VTank distance in metres: map units, or metres already when over one (as RynthAi reads
/// them).
#[must_use]
pub fn metres(v: f64) -> f64 {
    if v > 0.0 && v <= 1.0 {
        v * UNIT
    } else {
        v
    }
}

/// How a VTank option is carried into Pyreal's settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Conv {
    /// A whole number, clamped.
    Int(i64, i64),
    /// A percent; a fraction up to 1 counts as a share of 100.
    Percent,
    /// A distance, in metres.
    Metres,
    /// Seconds, as whole minutes.
    Minutes,
    Bool,
    /// 1 high, 2 medium, 3 low.
    Height,
    /// Stop Macro On Death: on is Staying Safe's "Stop".
    StopOnDeath,
}

/// VTank's options that set one of Pyreal's own: VTank's name, the table, the key, how.
const OPTIONS: [(&str, &str, &str, Conv); 20] = [
    (
        "StopMacroOnDeath",
        "keep_hunting",
        "after_death",
        Conv::StopOnDeath,
    ),
    ("AttackDistance", "auto_combat", "range", Conv::Metres),
    (
        "DefaultMeleeAttackHeight",
        "auto_combat",
        "height",
        Conv::Height,
    ),
    (
        "SpellDiffExcessThreshold-Hunt",
        "auto_combat",
        "spell_margin",
        Conv::Int(0, 200),
    ),
    (
        "SpellDiffExcessThreshold-Buff",
        "auto_buff",
        "skill_margin",
        Conv::Int(0, 200),
    ),
    (
        "RebuffTimeRemainingSeconds",
        "auto_buff",
        "rebuff_minutes",
        Conv::Minutes,
    ),
    (
        "IdleBuffTopoffTimeSeconds",
        "auto_buff",
        "idle_minutes",
        Conv::Minutes,
    ),
    ("RefillWornMana", "auto_buff.recharge", "on", Conv::Bool),
    (
        "RefillWornMana-Item-ManaPercent",
        "auto_buff.recharge",
        "below_percent",
        Conv::Percent,
    ),
    (
        "Recharge-Norm-HitP",
        "auto_heal",
        "health_below",
        Conv::Percent,
    ),
    (
        "Recharge-Norm-Stam",
        "auto_heal",
        "stamina_below",
        Conv::Percent,
    ),
    (
        "Recharge-Norm-Mana",
        "auto_heal",
        "mana_below",
        Conv::Percent,
    ),
    (
        "Recharge-NoTarg-HitP",
        "auto_heal",
        "health_idle_below",
        Conv::Percent,
    ),
    (
        "Recharge-NoTarg-Stam",
        "auto_heal",
        "stamina_idle_below",
        Conv::Percent,
    ),
    (
        "Recharge-NoTarg-Mana",
        "auto_heal",
        "mana_idle_below",
        Conv::Percent,
    ),
    (
        "MinimumHealKitSuccessChance",
        "auto_heal",
        "min_chance",
        Conv::Percent,
    ),
    ("LootFellowCorpses", "auto_loot", "fellows", Conv::Bool),
    (
        "CorpseApproachRange-Max",
        "auto_loot",
        "range",
        Conv::Metres,
    ),
    ("CombineSalvage", "auto_loot", "combine_bags", Conv::Bool),
    ("NavCloseStopRange", "follow", "range", Conv::Metres),
];

/// VTank's switches: which features are on stays with the player's character.
const SWITCHES: [&str; 5] = [
    "EnableCombat",
    "EnableLooting",
    "EnableNav",
    "EnableBuffing",
    "EnableMeta",
];

/// VTank's options, as its Options List names them (the Tank's copy of it).
pub const VTANK_OPTIONS: &str = "EnableLooting EnableNav EnableBuffing EnableCombat \
SpellDiffExcessThreshold-Hunt SpellDiffExcessThreshold-Buff ArrowheadFletchDiffExcessThreshold \
Recharge-Norm-HitP Recharge-Norm-Stam Recharge-Norm-Mana Recharge-NoTarg-HitP Recharge-NoTarg-Stam \
Recharge-NoTarg-Mana Recharge-Helper-HitP Recharge-Helper-Stam Recharge-Helper-Mana DoHelp \
AttackDistance AttackMinimumDistance ApproachDistance RingDistance CorpseApproachRange-Max \
CorpseApproachRange-Min NavCloseStopRange NavFarStopRange UsePortalDistance HelperDistanceHitP \
HelperDistanceStam HelperDistanceMana MinimumRingTargets DefaultMeleeAttackHeight CastDispelSelf \
UseDispelItems AutoCram AutoStack ReadUnknownScrolls UseDispelDrum SwitchWandsToDebuff \
AutoCraftItems UseHealersHeart JumpOutWandCasting LootAllCorpses LootFellowCorpses DoJiggle \
RandomHelperBuffs RandomHelperIntervalSeconds IdlePeaceMode TargetLock StopMacroOnDeath UseArcs \
ArcRange TargetSelectMethod TargetSelectAngleRange IdleBuffTopoff IdleBuffTopoffTimeSeconds \
RebuffTimeRemainingSeconds RefillWornMana RefillWornMana-Item-ManaPercent BuffProfile-Prots \
BuffProfile-Banes BuffProfile_Prots BuffProfile_Banes DebuffEachFirst AutoAttackPower \
LootPriorityBoost CorpseCacheTimeoutMinutes CorpseItemAppearanceTimeoutSeconds \
CorpseItemIDTimeoutSeconds DebuffSelectionMethod ManaStoneLootCount ManaTankMinimumMana SplitPeas \
SpellCompMin-Critical SpellCompMin-Normal SpellCompMin-Idle RechargeBoostTimeSeconds \
RechargeBoostAmount UseSpecialAmmo OpenDoors DoorIDRange DoorOpenRange \
DoorLockpickDiffExcessThreshold ManaChargesWhenOff AutoFellowManagement \
MinimumHealKitSuccessChance UseKitsInMagicMode StaminaToHealthMultiplier ManaToHealthMultiplier \
NavPriorityBoost DeleteGhostMonsters GhostMonsterSpellAttemptCount WhoYouGonnaCall \
BlacklistMonsterAttemptCount BlacklistMonsterTimeoutSeconds CombineSalvage LootOnlyRareCorpses \
DeleteGhostMonstersByHPTracker GhostDeleteHPTrackerSeconds GoToPeaceModeToUseKits \
UseRecklessness DebuffPrecastSeconds ClearLevelBoostFlagOnCast IdleCraftCount_HealthKits \
IdleCraftCount_StamKits IdleCraftCount_ManaKits IdleCraftCount_HealthFood \
IdleCraftCount_StamFood IdleCraftCount_ManaFood BuffCastRecast_Seconds \
BuffCastRecastReset_Seconds EnableMeta BlacklistedSpellComps DropToPeaceModeRetryCount \
FollowAroundCorners BlacklistCorpseOpenAttemptCount BlacklistCorpseOpenTimeoutSeconds SummonPets \
PetRangeMode PetCustomRange PetRefillCount-Idle PetRefillCount-Normal CorpseOpenTimeoutSeconds \
RechargeHandlerSet";

/// Whether `name` is one of VTank's options.
#[must_use]
pub fn is_vtank_option(name: &str) -> bool {
    VTANK_OPTIONS
        .split_whitespace()
        .any(|o| o.eq_ignore_ascii_case(name.trim()))
}

/// An option's value carried into Pyreal's unit, or why not.
fn convert(c: Conv, v: &Cell) -> Option<toml::Value> {
    Some(match c {
        Conv::Int(lo, hi) => v.as_i64()?.clamp(lo, hi).into(),
        Conv::Percent => {
            let p = v.as_f64()?;
            let p = if p > 0.0 && p <= 1.0 && !matches!(v, Cell::Int(_)) {
                p * 100.0
            } else {
                p
            };
            pyreal_primitives::num::to_i64_f64(p.round().clamp(0.0, 100.0)).into()
        }
        Conv::Metres => ((metres(v.as_f64()?) * 100.0).round() / 100.0).into(),
        Conv::Minutes => {
            pyreal_primitives::num::to_i64_f64((v.as_f64()? / 60.0).round().clamp(0.0, 600.0))
                .into()
        }
        Conv::Bool => v.as_bool()?.into(),
        Conv::Height => match v.as_i64()? {
            1 => "high",
            3 => "low",
            _ => "medium",
        }
        .into(),
        Conv::StopOnDeath => if v.as_bool()? { "stop" } else { "go_back" }.into(),
    })
}

/// The monster rules' debuff columns, by the key a Pyreal rule uses.
pub const DEBUFF_COLUMNS: [(&str, &str); 11] = [
    ("Imperil", "imperil"),
    ("Vuln", "vulnerability"),
    ("Yield", "yield"),
    ("GravityW", "gravity"),
    ("Broadside", "broadside"),
    ("Fester", "fester"),
    ("WeakeningCurse", "weaken"),
    ("FesteringCurse", "festering"),
    ("Corruption", "corruption"),
    ("DestructiveCurse", "destructive"),
    ("Corrosion", "corrosion"),
];

/// VTank's damage type numbers, as RynthSuite's importer reads them (8, auto, is the one the
/// published profiles show); any other number is auto.
pub const DAMAGE_TYPES: [(i64, &str); 8] = [
    (0, "nether"),
    (1, "slash"),
    (2, "pierce"),
    (3, "bludgeon"),
    (4, "acid"),
    (5, "fire"),
    (6, "cold"),
    (7, "lightning"),
];

/// What a row left at its defaults holds: auto damage, no extra vulnerability, the pet's own
/// element.
pub const DAMAGE_AUTO: i64 = 8;
pub const EXVULN_NONE: i64 = 98;
pub const PET_AUTO: i64 = 101;

/// The kinds of AssistItems, by VTank's number.
pub const ASSIST_KINDS: [(i64, &str); 5] = [
    (0, "kit"),
    (1, "health"),
    (3, "stamina"),
    (6, "charge"),
    (8, "stone"),
];

/// The monster rules' column order, VTank's then the Tank's own (`Dereth…`, which carry what
/// VTank's numbers do not).
pub const MONSTER_COLUMNS: [&str; 26] = [
    "MonsterName",
    "AttackPriority",
    "DamageType",
    "WeaponToUse",
    "Imperil",
    "Vuln",
    "Yield",
    "GravityW",
    "Attack",
    "Ring",
    "Broadside",
    "Fester",
    "WeakeningCurse",
    "FesteringCurse",
    "Corruption",
    "DestructiveCurse",
    "Corrosion",
    "Streak",
    "SecondaryVuln",
    "SecondaryEquip",
    "PetDamageType",
    "DerethDamage",
    "DerethWeapon",
    "DerethOffhand",
    "DerethExVuln",
    "DerethPetDamage",
];

/// The name a profile gives the rule for any other monster.
pub const DEFAULT_ROW: &str = "<DEFAULT>";

/// A profile read into what it brings. Items are named in a profile by their object ids, so
/// those of another character are kept by id; spells by their ids, turned into families where
/// the world knows them.
#[must_use]
pub fn bundle(usd: &Usd, names: &dyn WorldNames) -> Bundle {
    let mut b = Bundle::new(Kind::Usd);
    for (name, t) in &usd.tables {
        match name.to_ascii_lowercase().as_str() {
            "mymonsters" => monsters(&mut b, t, names),
            "settings" => settings(&mut b, t),
            "extrabuffspells" => families(&mut b, t, "extra", names),
            "antiextrabuffspells" => families(&mut b, t, "skip", names),
            "buffeditems" => buffed_items(&mut b, t, names),
            "gemfooditems" => {
                for r in &t.rows {
                    let name = t.get(r, "Name").map(Cell::text).unwrap_or_default();
                    if name.trim().is_empty() {
                        continue;
                    }
                    let mut row = table([("name", name.clone().into()), ("kind", "gem".into())]);
                    if let Some(s) = t.get(r, "Spell").and_then(Cell::as_i64) {
                        row.insert("spell".into(), s.into());
                    }
                    b.names.push(("item", name));
                    b.push("auto_heal", "item", row);
                }
            }
            "assistitems" => {
                for r in &t.rows {
                    let name = t.get(r, "Object").map(Cell::text).unwrap_or_default();
                    if name.trim().is_empty() {
                        continue;
                    }
                    let kind = t.get(r, "Type").and_then(Cell::as_i64).unwrap_or(-1);
                    let kind = ASSIST_KINDS
                        .iter()
                        .find(|(n, _)| *n == kind)
                        .map_or_else(|| format!("kind {kind}"), |(_, k)| (*k).to_owned());
                    b.names.push(("item", name.clone()));
                    b.push(
                        "items",
                        "assist",
                        table([("name", name.into()), ("kind", kind.into())]),
                    );
                }
            }
            "itemusespecifiers" => {
                for r in &t.rows {
                    let Some(object) = t.get(r, "Object") else {
                        continue;
                    };
                    let mut row = toml::Table::new();
                    match object
                        .as_i64()
                        .and_then(|id| names.item_name(id).map(|n| (id, n)))
                    {
                        Some((id, n)) => {
                            row.insert("name".into(), n.into());
                            row.insert("id".into(), id.into());
                        }
                        None => match object {
                            Cell::Str(s) => {
                                row.insert("name".into(), s.clone().into());
                            }
                            other => {
                                row.insert("id".into(), other.as_i64().unwrap_or(0).into());
                            }
                        },
                    }
                    if let Some(u) = t.get(r, "Uses").and_then(Cell::as_i64) {
                        row.insert("uses".into(), u.into());
                    }
                    b.push("items", "use", row);
                }
            }
            _ => b.leave_out(name.clone(), "Pyreal doesn't read this table"),
        }
    }
    b
}

fn monsters(b: &mut Bundle, t: &Table, names: &dyn WorldNames) {
    let mut rings = 0;
    let mut streaks = 0;
    let mut pets = 0;
    let mut offhands = 0;
    let mut exvulns = 0;
    for r in &t.rows {
        let name = t.get(r, "MonsterName").map(Cell::text).unwrap_or_default();
        let name = name.trim();
        let name = if name.eq_ignore_ascii_case(DEFAULT_ROW) {
            String::new()
        } else {
            name.trim_start_matches('<')
                .trim_end_matches('>')
                .to_owned()
        };
        let mut row = table([("name", name.clone().into())]);
        let priority = t
            .get(r, "AttackPriority")
            .and_then(Cell::as_i64)
            .unwrap_or(1);
        row.insert("priority".into(), priority.clamp(-1, 9).into());
        row.insert(
            "attack".into(),
            t.get(r, "Attack")
                .and_then(Cell::as_bool)
                .unwrap_or(true)
                .into(),
        );
        let damage = t
            .get(r, "DerethDamage")
            .and_then(Cell::as_str)
            .map(str::to_ascii_lowercase)
            .or_else(|| {
                let n = t.get(r, "DamageType").and_then(Cell::as_i64)?;
                DAMAGE_TYPES
                    .iter()
                    .find(|(k, _)| *k == n)
                    .map(|(_, d)| (*d).to_owned())
            })
            .unwrap_or_else(|| "auto".to_owned());
        row.insert("damage".into(), damage.into());
        let weapon = t
            .get(r, "DerethWeapon")
            .and_then(Cell::as_str)
            .filter(|w| !w.trim().is_empty())
            .map(str::to_owned)
            .or_else(|| {
                let id = t.get(r, "WeaponToUse").and_then(Cell::as_i64)?;
                (id != 0 && id != -1).then(|| names.item_name(id)).flatten()
            });
        if let Some(w) = weapon {
            row.insert("weapon".into(), w.into());
        }
        let debuffs: Vec<toml::Value> = DEBUFF_COLUMNS
            .iter()
            .filter(|(c, _)| t.get(r, c).and_then(Cell::as_bool) == Some(true))
            .map(|(_, k)| (*k).into())
            .collect();
        if !debuffs.is_empty() {
            row.insert("debuffs".into(), debuffs.into());
        }
        let on = |c: &str| t.get(r, c).and_then(Cell::as_bool) == Some(true);
        rings += usize::from(on("Ring"));
        streaks += usize::from(on("Streak"));
        let set = |c: &str, none: &[i64]| {
            t.get(r, c)
                .and_then(Cell::as_i64)
                .is_some_and(|v| !none.contains(&v))
        };
        pets += usize::from(set("PetDamageType", &[0, PET_AUTO]));
        offhands += usize::from(set("SecondaryEquip", &[0, -1]));
        exvulns += usize::from(set("SecondaryVuln", &[0, EXVULN_NONE]));
        if !name.is_empty() {
            b.names.push(("monster", name));
        }
        b.push("auto_combat", "monster", row);
    }
    let mut note = |n: usize, what: &str, why: &str| {
        if n > 0 {
            let rules = if n == 1 { "rule" } else { "rules" };
            b.leave_out(format!("{what} on {n} monster {rules}"), why);
        }
    };
    note(rings, "Ring", "Auto-Combat doesn't cast rings yet");
    note(streaks, "Streak", "Auto-Combat doesn't cast streaks yet");
    note(pets, "PetDamageType", "Auto-Combat doesn't summon pets yet");
    note(
        offhands,
        "SecondaryEquip",
        "Auto-Combat doesn't choose an offhand item yet",
    );
    note(
        exvulns,
        "SecondaryVuln",
        "Auto-Combat doesn't cast a second vulnerability yet",
    );
}

fn settings(b: &mut Bundle, t: &Table) {
    for r in &t.rows {
        let Some(name) = t.get(r, "Setting").map(Cell::text) else {
            continue;
        };
        let name = name.trim().to_owned();
        let Some(value) = t.get(r, "Value") else {
            continue;
        };
        if let Some((n, section, key, conv)) =
            OPTIONS.iter().find(|(n, ..)| n.eq_ignore_ascii_case(&name))
        {
            match convert(*conv, value) {
                Some(v) => {
                    match section.split_once('.') {
                        Some((s, sub)) => {
                            let t = b.sections.entry(s.to_owned()).or_default();
                            let sub = t
                                .entry(sub.to_owned())
                                .or_insert_with(|| toml::Table::new().into());
                            if let Some(sub) = sub.as_table_mut() {
                                sub.insert((*key).to_owned(), v);
                            }
                        }
                        None => b.set(section, key, v),
                    }
                    b.options.push((*n).to_owned());
                }
                None => b.leave_out(
                    name,
                    format!("{:?} is not a value it can take", value.text()),
                ),
            }
        } else if SWITCHES.iter().any(|s| s.eq_ignore_ascii_case(&name)) {
            b.leave_out(
                name,
                "Which features are switched on stays with your character",
            );
        } else if is_vtank_option(&name) {
            b.leave_out(name, "Pyreal has no setting for this yet");
        } else {
            b.leave_out(name, "This isn't a Virindi Tank option Pyreal knows");
        }
    }
}

fn families(b: &mut Bundle, t: &Table, key: &str, names: &dyn WorldNames) {
    for r in &t.rows {
        let Some(id) = t.get(r, "ExemplarId").and_then(Cell::as_i64) else {
            continue;
        };
        let family = names
            .family_of_spell(id)
            .unwrap_or_else(|| format!("spell {id}"));
        b.names.push(("spell", family.clone()));
        b.push("auto_buff", key, family);
    }
}

fn buffed_items(b: &mut Bundle, t: &Table, names: &dyn WorldNames) {
    let mut order: Vec<i64> = Vec::new();
    let mut spells: std::collections::BTreeMap<i64, Vec<i64>> = std::collections::BTreeMap::new();
    for r in &t.rows {
        let Some(id) = t.get(r, "Object").and_then(Cell::as_i64) else {
            continue;
        };
        if !spells.contains_key(&id) {
            order.push(id);
        }
        let entry = spells.entry(id).or_default();
        if let Some(s) = t.get(r, "Spell").and_then(Cell::as_i64) {
            entry.push(s);
        }
    }
    for id in order {
        let mut row = toml::Table::new();
        match names.item_name(id) {
            Some(n) => {
                row.insert("name".into(), n.into());
            }
            None => {
                row.insert("id".into(), id.into());
            }
        }
        let list = &spells[&id];
        if list.iter().all(|s| *s == -1) {
            row.insert("never".into(), true.into());
        } else {
            let fams: Vec<toml::Value> = list
                .iter()
                .filter(|s| **s != -1)
                .map(|s| {
                    let f = names
                        .family_of_spell(*s)
                        .unwrap_or_else(|| format!("spell {s}"));
                    b.names.push(("spell", f.clone()));
                    toml::Value::from(f)
                })
                .collect();
            row.insert("families".into(), fams.into());
        }
        b.push("auto_buff", "item", row);
    }
}

/// The character's settings (the feature tables of [`super::layout::Doc::section`]) as a
/// profile, with what of `parts` a profile has a place for, and the names of what it has none
/// for.
#[must_use]
pub fn from_sections(
    sections: &std::collections::BTreeMap<String, toml::Table>,
    names: &dyn WorldNames,
) -> Usd {
    let get = |s: &str, k: &str| sections.get(s).and_then(|t| t.get(k));
    let rows = |s: &str, k: &str| -> Vec<toml::Table> {
        get(s, k)
            .and_then(toml::Value::as_array)
            .map(|a| a.iter().filter_map(|v| v.as_table().cloned()).collect())
            .unwrap_or_default()
    };
    let strings = |s: &str, k: &str| -> Vec<String> {
        get(s, k)
            .and_then(toml::Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default()
    };
    let text = |t: &toml::Table, k: &str| t.get(k).and_then(toml::Value::as_str).map(str::to_owned);
    let exemplars = |list: Vec<String>| -> Vec<Vec<Cell>> {
        list.iter()
            .filter_map(|f| {
                names
                    .spell_of_family(f)
                    .or_else(|| f.strip_prefix("spell ").and_then(|n| n.trim().parse().ok()))
            })
            .map(|id| vec![Cell::Int(id)])
            .collect()
    };
    let mut usd = Usd::default();
    let one = |name: &str| vec![name.to_owned()];
    usd.tables.push((
        "AntiExtraBuffSpells".into(),
        Table {
            columns: one("ExemplarId"),
            rows: exemplars(strings("auto_buff", "skip")),
        },
    ));
    let assist: Vec<Vec<Cell>> = rows("items", "assist")
        .iter()
        .filter_map(|r| {
            let kind = text(r, "kind").unwrap_or_default();
            let n = ASSIST_KINDS.iter().find(|(_, k)| *k == kind)?.0;
            Some(vec![Cell::Str(text(r, "name")?), Cell::Int(n)])
        })
        .collect();
    usd.tables.push((
        "AssistItems".into(),
        Table {
            columns: vec!["Object".into(), "Type".into()],
            rows: assist,
        },
    ));
    let mut buffed = Vec::new();
    for r in rows("auto_buff", "item") {
        let id = r
            .get("id")
            .and_then(toml::Value::as_integer)
            .or_else(|| text(&r, "name").and_then(|n| names.item_id(&n)));
        let Some(id) = id else { continue };
        let never = r.get("never").and_then(toml::Value::as_bool) == Some(true);
        let fams: Vec<String> = r
            .get("families")
            .and_then(toml::Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        if never || fams.is_empty() {
            buffed.push(vec![Cell::Int(id), Cell::Int(-1)]);
        } else {
            for row in exemplars(fams) {
                buffed.push(vec![Cell::Int(id), row[0].clone()]);
            }
        }
    }
    usd.tables.push((
        "BuffedItems".into(),
        Table {
            columns: vec!["Object".into(), "Spell".into()],
            rows: buffed,
        },
    ));
    usd.tables.push((
        "ExtraBuffSpells".into(),
        Table {
            columns: one("ExemplarId"),
            rows: exemplars(strings("auto_buff", "extra")),
        },
    ));
    let gemfood: Vec<Vec<Cell>> = rows("auto_heal", "item")
        .iter()
        .filter_map(|r| {
            let spell = r.get("spell").and_then(toml::Value::as_integer)?;
            Some(vec![Cell::Str(text(r, "name")?), Cell::Int(spell)])
        })
        .collect();
    usd.tables.push((
        "GemFoodItems".into(),
        Table {
            columns: vec!["Name".into(), "Spell".into()],
            rows: gemfood,
        },
    ));
    let uses: Vec<Vec<Cell>> = rows("items", "use")
        .iter()
        .map(|r| {
            let object = r
                .get("id")
                .and_then(toml::Value::as_integer)
                .map_or_else(|| Cell::Str(text(r, "name").unwrap_or_default()), Cell::Int);
            let uses = r.get("uses").and_then(toml::Value::as_integer).unwrap_or(0);
            vec![object, Cell::Int(uses)]
        })
        .collect();
    usd.tables.push((
        "ItemUseSpecifiers".into(),
        Table {
            columns: vec!["Object".into(), "Uses".into()],
            rows: uses,
        },
    ));
    let mut monsters = Vec::new();
    for r in rows("auto_combat", "monster") {
        let name = text(&r, "name").unwrap_or_default();
        let damage = text(&r, "damage").unwrap_or_else(|| "auto".into());
        let number = DAMAGE_TYPES
            .iter()
            .find(|(_, d)| d.eq_ignore_ascii_case(&damage))
            .map_or(DAMAGE_AUTO, |(n, _)| *n);
        let debuffs: Vec<String> = r
            .get("debuffs")
            .and_then(toml::Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        let weapon = text(&r, "weapon").filter(|w| !w.eq_ignore_ascii_case("auto"));
        let weapon_id = weapon
            .as_deref()
            .and_then(|w| names.item_id(w))
            .unwrap_or(-1);
        let mut row = vec![
            Cell::Str(if name.is_empty() {
                DEFAULT_ROW.into()
            } else {
                name
            }),
            Cell::Int(
                r.get("priority")
                    .and_then(toml::Value::as_integer)
                    .unwrap_or(1),
            ),
            Cell::Int(number),
            Cell::Int(weapon_id),
        ];
        let has = |k: &str| {
            debuffs
                .iter()
                .any(|d| d.eq_ignore_ascii_case(k) || (k == "vulnerability" && d == "vuln"))
        };
        let col = |c: &str| {
            DEBUFF_COLUMNS
                .iter()
                .find(|(n, _)| *n == c)
                .map(|(_, k)| *k)
        };
        for c in &MONSTER_COLUMNS[4..18] {
            row.push(Cell::Bool(match *c {
                "Attack" => r
                    .get("attack")
                    .and_then(toml::Value::as_bool)
                    .unwrap_or(true),
                "Ring" | "Streak" => false,
                other => col(other).is_some_and(has),
            }));
        }
        row.push(Cell::Int(EXVULN_NONE));
        row.push(Cell::Int(0));
        row.push(Cell::Int(PET_AUTO));
        row.push(Cell::Str(damage));
        row.push(Cell::Str(weapon.unwrap_or_default()));
        row.push(Cell::Str(String::new()));
        row.push(Cell::Str("none".into()));
        row.push(Cell::Str("pauto".into()));
        monsters.push(row);
    }
    usd.tables.push((
        "MyMonsters".into(),
        Table {
            columns: MONSTER_COLUMNS.iter().map(|c| (*c).to_owned()).collect(),
            rows: monsters,
        },
    ));
    let mut options = Vec::new();
    for (name, section, key, conv) in OPTIONS {
        let v = match section.split_once('.') {
            Some((s, sub)) => get(s, sub).and_then(|t| t.get(key)),
            None => get(section, key),
        };
        let Some(v) = v else { continue };
        let cell = match (conv, v) {
            (Conv::Metres, v) => v
                .as_float()
                .or_else(|| v.as_integer().map(|i| i as f64))
                .map(|m| Cell::Num(m / UNIT)),
            (Conv::Minutes, v) => v.as_integer().map(|m| Cell::Int(m * 60)),
            (Conv::Height, v) => v.as_str().map(|h| {
                Cell::Int(match h {
                    "high" => 1,
                    "low" => 3,
                    _ => 2,
                })
            }),
            (Conv::Bool, v) => v.as_bool().map(Cell::Bool),
            (Conv::StopOnDeath, v) => v.as_str().map(|a| Cell::Bool(a == "stop")),
            (_, v) => v.as_integer().map(Cell::Int),
        };
        if let Some(c) = cell {
            options.push(vec![Cell::Str(name.to_owned()), c]);
        }
    }
    usd.tables.push((
        "Settings".into(),
        Table {
            columns: vec!["Setting".into(), "Value".into()],
            rows: options,
        },
    ));
    usd
}
