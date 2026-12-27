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

use pyreal_plugin_api::BotFeature;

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
    /// A distance, as the looter's yards.
    Yards,
    /// LootFellowCorpses: the looter's Loot From, fellowship or my kills (LootAllCorpses is
    /// read beside it).
    Fellows,
    /// Seconds, as whole minutes.
    Minutes,
    Bool,
    /// 1 low, 2 medium, 3 high, as RynthAi's `/vt opt` takes it.
    Height,
    /// A distance, in metres within its bounds; 0 stays 0 where the least is.
    MetresIn(i64, i64),
    /// TargetSelectMethod: 1 by range, 2 by angle; 3, both, has no equal here.
    Targeting,
    /// UseArcs, a mode number: any but 0 is on.
    Mode,
    /// DebuffEachFirst: 1 debuffs one, 3 debuffs all; 2, by priority, has no equal here.
    DebuffAll,
    /// Stop Macro On Death: on is Staying Safe's "Stop".
    StopOnDeath,
}

/// VTank's options that set one of Pyreal's own: VTank's name, the table, the key, how.
const OPTIONS: [(&str, &str, &str, Conv); 54] = [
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
    (
        "LootFellowCorpses",
        "auto_loot",
        "rynth_loot_from",
        Conv::Fellows,
    ),
    (
        "CorpseApproachRange-Max",
        "auto_loot",
        "rynth_range_max_yards",
        Conv::Yards,
    ),
    (
        "CombineSalvage",
        "auto_loot",
        "rynth_combine_salvage",
        Conv::Bool,
    ),
    ("NavCloseStopRange", "follow", "range", Conv::Metres),
    ("ApproachDistance", "auto_combat", "approach", Conv::Metres),
    (
        "RingDistance",
        "auto_combat",
        "ring_range",
        Conv::MetresIn(1, 50),
    ),
    (
        "MinimumRingTargets",
        "auto_combat",
        "ring_targets",
        Conv::Int(1, 20),
    ),
    ("TargetLock", "auto_combat", "target_lock", Conv::Bool),
    (
        "TargetSelectMethod",
        "auto_combat",
        "ranking",
        Conv::Targeting,
    ),
    (
        "IdlePeaceMode",
        "auto_combat",
        "peace_when_idle",
        Conv::Bool,
    ),
    (
        "UseRecklessness",
        "auto_combat",
        "use_recklessness",
        Conv::Bool,
    ),
    (
        "DebuffEachFirst",
        "auto_combat",
        "debuff_all",
        Conv::DebuffAll,
    ),
    (
        "BlacklistMonsterAttemptCount",
        "auto_combat",
        "tries",
        Conv::Int(1, 20),
    ),
    (
        "BlacklistMonsterTimeoutSeconds",
        "auto_combat",
        "unreached_seconds",
        Conv::Int(5, 600),
    ),
    ("UseArcs", "auto_combat.sight", "missile_arcs", Conv::Mode),
    ("SummonPets", "auto_combat.summons", "summon", Conv::Bool),
    (
        "PetCustomRange",
        "auto_combat.summons",
        "range",
        Conv::MetresIn(1, 50),
    ),
    (
        "CastDispelSelf",
        "auto_heal",
        "cast_dispel_self",
        Conv::Bool,
    ),
    (
        "UseDispelItems",
        "auto_heal",
        "use_dispel_items",
        Conv::Bool,
    ),
    (
        "UseKitsInMagicMode",
        "auto_heal",
        "kits_in_magic",
        Conv::Bool,
    ),
    (
        "GoToPeaceModeToUseKits",
        "auto_heal",
        "peace_for_kits",
        Conv::Bool,
    ),
    ("DoHelp", "auto_heal", "heal_others", Conv::Bool),
    (
        "Recharge-Helper-HitP",
        "auto_heal",
        "health_others_below",
        Conv::Percent,
    ),
    (
        "Recharge-Helper-Stam",
        "auto_heal",
        "stamina_others_below",
        Conv::Percent,
    ),
    (
        "Recharge-Helper-Mana",
        "auto_heal",
        "mana_others_below",
        Conv::Percent,
    ),
    (
        "CorpseApproachRange-Min",
        "auto_loot",
        "rynth_range_min_yards",
        Conv::Yards,
    ),
    ("AutoCram", "auto_loot", "rynth_auto_cram", Conv::Bool),
    ("AutoStack", "auto_loot", "rynth_auto_stack", Conv::Bool),
    (
        "ReadUnknownScrolls",
        "auto_loot",
        "rynth_read_unknown_scrolls",
        Conv::Bool,
    ),
    (
        "LootOnlyRareCorpses",
        "auto_loot",
        "rynth_only_rare_corpses",
        Conv::Bool,
    ),
    ("LootPriorityBoost", "auto_loot", "rynth_boost", Conv::Bool),
    (
        "ManaStoneLootCount",
        "auto_loot",
        "rynth_mana_stones_keep",
        Conv::Int(0, 999),
    ),
    (
        "ManaTankMinimumMana",
        "auto_loot",
        "rynth_mana_tap_min",
        Conv::Int(0, 1_000_000),
    ),
    (
        "ManaChargesWhenOff",
        "auto_loot",
        "rynth_mana_tap_macro_off",
        Conv::Bool,
    ),
    ("AutoFellowManagement", "fellowship", "manage", Conv::Bool),
    ("OpenDoors", "hunt", "open_doors", Conv::Bool),
    ("DoorOpenRange", "hunt", "door_range", Conv::Metres),
    ("NavPriorityBoost", "hunt", "boost_nav", Conv::Bool),
];

/// VTank's switches, and the features they are here.
const SWITCHES: [(&str, BotFeature); 4] = [
    ("EnableCombat", BotFeature::Combat),
    ("EnableLooting", BotFeature::Loot),
    ("EnableNav", BotFeature::CombatRoute),
    ("EnableBuffing", BotFeature::SelfBuff),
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
        Conv::Yards => ((metres(v.as_f64()?) / 0.9144 * 100.0).round() / 100.0).into(),
        Conv::Fellows => if v.as_bool()? {
            "fellowship"
        } else {
            "my kills"
        }
        .into(),
        Conv::Minutes => {
            pyreal_primitives::num::to_i64_f64((v.as_f64()? / 60.0).round().clamp(0.0, 600.0))
                .into()
        }
        Conv::Bool => v.as_bool()?.into(),
        Conv::Height => match v.as_i64()? {
            n if n <= 1 => "low",
            2 => "medium",
            _ => "high",
        }
        .into(),
        Conv::MetresIn(lo, hi) => {
            let m = metres(v.as_f64()?);
            pyreal_primitives::num::to_i64_f64(m.round())
                .clamp(lo, hi)
                .into()
        }
        Conv::Targeting => match v.as_i64()? {
            1 => "nearest",
            2 => "least_turning",
            _ => return None,
        }
        .into(),
        Conv::Mode => match v {
            Cell::Bool(on) => *on,
            other => other.as_f64()? != 0.0,
        }
        .into(),
        Conv::DebuffAll => match v.as_i64()? {
            1 => false,
            3 => true,
            _ => return None,
        }
        .into(),
        Conv::StopOnDeath => if v.as_bool()? { "stop" } else { "leave_corpse" }.into(),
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

/// Why a spell or a kept-buffed item isn't carried.
const NO_SPELL: &str = "This spell ID is unavailable on this server";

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

/// VTank's pet element numbers, as RynthSuite reads them; any other is the pet's own.
pub const PET_TYPES: [(i64, &str); 8] = [
    (1, "slash"),
    (2, "pierce"),
    (3, "bludgeon"),
    (4, "fire"),
    (5, "cold"),
    (6, "lightning"),
    (7, "acid"),
    (8, "nether"),
];

/// What a row left at its defaults holds: auto damage, no extra vulnerability, the pet's own
/// element.
pub const DAMAGE_AUTO: i64 = 8;
pub const EXVULN_NONE: i64 = 98;
pub const PET_AUTO: i64 = 101;

/// The kinds of AssistItems, by VTank's number.
pub const ASSIST_KINDS: [(i64, &str); 6] = [
    (0, "kit"),
    (1, "health"),
    (2, "mana"),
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
    let mut offhands = 0;
    let mut weapons = 0;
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
        let text = |c: &str| {
            t.get(r, c)
                .and_then(Cell::as_str)
                .map(str::trim)
                .filter(|w| !w.is_empty())
        };
        // An item by its name, or by the id of one the character carries.
        let item = |own: &str, column: &str, lost: &mut usize| {
            text(own).map(str::to_owned).or_else(|| {
                let id = t.get(r, column).and_then(Cell::as_i64)?;
                if matches!(id, 0 | -1 | -5) {
                    return None;
                }
                let name = names.item_name(id);
                *lost += usize::from(name.is_none());
                name
            })
        };
        if let Some(w) = item("DerethWeapon", "WeaponToUse", &mut weapons) {
            row.insert("weapon".into(), w.into());
        }
        if let Some(o) = item("DerethOffhand", "SecondaryEquip", &mut offhands) {
            b.names.push(("item", o.clone()));
            row.insert("off_hand_item".into(), o.into());
        }
        let element = |own: &str, column: &str, from: &[(i64, &'static str)]| {
            text(own)
                .and_then(pyreal_plugin_api::combat::DamageType::from_key)
                .map(|d| d.key())
                .or_else(|| {
                    let n = t.get(r, column).and_then(Cell::as_i64)?;
                    from.iter().find(|(k, _)| *k == n).map(|(_, d)| *d)
                })
        };
        if let Some(d) = element("DerethPetDamage", "PetDamageType", &PET_TYPES) {
            row.insert("pet_damage".into(), d.into());
        }
        if let Some(d) = element("DerethExVuln", "SecondaryVuln", &DAMAGE_TYPES[1..]) {
            row.insert("second_vulnerability".into(), d.into());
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
        // RynthAi casts one shape at a monster, and a ring over it when enough are near.
        let mut shapes = vec![if on("Arc") {
            "arc"
        } else if on("Streak") {
            "streak"
        } else {
            "bolt"
        }];
        if on("Ring") {
            shapes.push("ring");
        }
        let shapes: Vec<toml::Value> = shapes.into_iter().map(toml::Value::from).collect();
        row.insert("shapes".into(), shapes.into());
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
    let why = "The profile contains only the item ID and the character is not carrying the item";
    note(weapons, "WeaponToUse", why);
    note(offhands, "SecondaryEquip", why);
}

fn settings(b: &mut Bundle, t: &Table) {
    let (mut idle, mut all) = (None, None);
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
                        Some((s, sub)) => b.set_in(s, sub, key, v),
                        None => b.set(section, key, v),
                    }
                    b.options.push((*n).to_owned());
                }
                None => b.leave_out(
                    name,
                    format!("{:?} is not a value it can take", value.text()),
                ),
            }
        } else if let Some(on) = value
            .as_bool()
            .filter(|_| name.eq_ignore_ascii_case("IdleBuffTopoff"))
        {
            idle = Some(on);
            b.options.push("IdleBuffTopoff".into());
        } else if let Some(on) = value
            .as_bool()
            .filter(|_| name.eq_ignore_ascii_case("LootAllCorpses"))
        {
            all = Some(on);
            b.options.push("LootAllCorpses".into());
        } else if let Some(on) = value
            .as_bool()
            .filter(|_| name.eq_ignore_ascii_case("AutoAttackPower"))
        {
            // Off keeps the powers set, as RynthAi does.
            if on {
                b.set("auto_combat", "power", "auto");
                b.set("auto_combat", "missile_power", "auto");
            }
            b.options.push("AutoAttackPower".into());
        } else if let Some(((n, f), on)) = SWITCHES
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(&name))
            .zip(value.as_bool())
        {
            b.switches.push((*f, on));
            b.options.push((*n).to_owned());
        } else if name.eq_ignore_ascii_case("EnableMeta") {
            if value.as_bool() == Some(true) {
                b.leave_out(name, "Importing a profile does not enable a meta");
            }
        } else if is_vtank_option(&name) {
            b.leave_out(name, "Pyreal does not support this Virindi Tank option");
        } else {
            b.leave_out(name, "This isn't a Virindi Tank option Pyreal knows");
        }
    }
    if idle == Some(false) {
        idle_off(b);
    }
    // The follow distance and the route points' reach are one, as with a meta's.
    if let Some(reach) = b.sections.get("follow").and_then(|t| t.get("range")) {
        let reach = reach.clone();
        b.set("hunt", "arrive", reach);
    }
    // LootAllCorpses goes before LootFellowCorpses, as with a meta's.
    let chosen = b
        .sections
        .get("auto_loot")
        .is_some_and(|t| t.contains_key("rynth_loot_from"));
    match all {
        Some(true) => b.set("auto_loot", "rynth_loot_from", "all corpses"),
        Some(false) if !chosen => b.set("auto_loot", "rynth_loot_from", "my kills"),
        _ => {}
    }
}

/// IdleBuffTopoff off: no idle line, and its margin over the rebuff line kept for when it is
/// turned on.
fn idle_off(b: &mut Bundle) {
    let minutes = |key: &str| {
        b.sections
            .get("auto_buff")
            .and_then(|t| t.get(key))
            .and_then(toml::Value::as_integer)
    };
    let margin = minutes("idle_minutes")
        .zip(minutes("rebuff_minutes"))
        .map(|(idle, rebuff)| (idle - rebuff).clamp(0, 60));
    if let Some(m) = margin {
        b.set("auto_buff", "idle_margin_minutes", m);
    }
    b.set("auto_buff", "idle_minutes", 0_i64);
}

fn families(b: &mut Bundle, t: &Table, key: &str, names: &dyn WorldNames) {
    for r in &t.rows {
        let Some(id) = t.get(r, "ExemplarId").and_then(Cell::as_i64) else {
            continue;
        };
        let Some(family) = names.family_of_spell(id) else {
            b.leave_out(format!("Spell {id}"), NO_SPELL);
            continue;
        };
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
            let mut fams: Vec<toml::Value> = Vec::new();
            for s in list.iter().filter(|s| **s != -1) {
                match names.family_of_spell(*s) {
                    Some(f) => {
                        b.names.push(("spell", f.clone()));
                        fams.push(f.into());
                    }
                    None => b.leave_out(format!("Spell {s}"), NO_SPELL),
                }
            }
            if fams.is_empty() {
                continue;
            }
            row.insert("families".into(), fams.into());
        }
        b.push("auto_buff", "item", row);
    }
}
