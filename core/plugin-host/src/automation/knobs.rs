//! The settings a settings window reads and changes by name: one table, a key with how it is read
//! from and written into the settings Pyreal keeps. [`Native::knobs`] says every one as it is now;
//! [`Native::set_knob`] changes one, in force at once and kept as Pyreal keeps that setting.
//!
//! A value is a word: `yes` or `no`, a number in the unit the key names, a choice's word, or the
//! text itself. A value out of range is brought into it.

use std::time::Duration;

use pyreal_automation::auto_vendor::{TRIES, TRIES_MS};
use pyreal_automation::LootFrom;
use pyreal_automation::{
    same_buff, BuffSettings, CombatSettings, Coverage, HealSettings, LootSettings, MonsterRule,
    MonsterRules, OffHand, Power, Ranking, RynthSettings, Shape, VendorSettings,
};
use pyreal_plugin_api::combat::Height;
use pyreal_plugin_api::BotFeature;

use super::autotrade::{name_pattern, TradeSettings};
use super::away::{AfterDeath, StaySafe};
use super::fellow::FellowSettings;
use super::hunt::WhereToHunt;
use super::recall::{RecallSettings, Way, PRIMARY_PORTAL_RECALL};
use super::{next_serial, Native};

/// One of the Rynth looter's settings: its name here, its key in the file and how it reads.
/// The looter itself reads what is written, so its limits are the only ones.
macro_rules! rynth_knob {
    ($key:literal, $own:literal, |$r:ident| $get:expr) => {
        knob(
            $key,
            Group::Rynth,
            |s| {
                let $r = &s.rynth;
                $get
            },
            |s, v| s.rynth.set($own, v),
        )
    };
}

/// A copy of each feature's settings, which the table reads from and writes into.
#[derive(Debug, Clone)]
pub struct Settings {
    pub combat: CombatSettings,
    pub heal: HealSettings,
    pub buff: BuffSettings,
    pub loot: LootSettings,
    /// The Rynth looter's, which it keeps beside Pyreal's.
    pub rynth: RynthSettings,
    pub safe: StaySafe,
    pub recall: RecallSettings,
    pub hunt: WhereToHunt,
    pub vendor: VendorSettings,
    pub trade: TradeSettings,
    pub fellow: FellowSettings,
    /// Route recording and the breadcrumb trail, kept in `[routes]`.
    pub routes: super::route_edit::RouteRecording,
}

/// Which feature's settings a key is of: how a change is put in force and kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Combat,
    Heal,
    Buff,
    Loot,
    /// One of the Rynth looter's, named `rynth.` here and `rynth_` in its file.
    Rynth,
    Safe,
    Recall,
    Hunt,
    Vendor,
    Trade,
    Fellow,
    /// Route recording and the breadcrumb trail.
    Routes,
}

impl Group {
    /// The feature whose gate a change of this group passes, where the world gates it.
    #[must_use]
    pub const fn gate(self) -> Option<BotFeature> {
        match self {
            Self::Heal => Some(BotFeature::Vitals),
            Self::Buff => Some(BotFeature::SelfBuff),
            Self::Loot | Self::Rynth => Some(BotFeature::Loot),
            Self::Vendor => Some(BotFeature::VendorTrip),
            Self::Fellow => Some(BotFeature::Macros),
            Self::Combat | Self::Safe | Self::Recall | Self::Hunt | Self::Trade | Self::Routes => {
                None
            }
        }
    }
}

/// One setting by name.
#[derive(Debug, Clone, Copy)]
pub struct Knob {
    pub key: &'static str,
    pub group: Group,
    get: fn(&Settings) -> String,
    set: fn(&mut Settings, &str) -> Result<(), String>,
}

impl Knob {
    /// The value `s` holds.
    #[must_use]
    pub fn read(&self, s: &Settings) -> String {
        (self.get)(s)
    }

    /// `value` put into `s`.
    ///
    /// # Errors
    /// The value is not one this setting takes.
    pub fn write(&self, s: &mut Settings, value: &str) -> Result<(), String> {
        (self.set)(s, value)
    }
}

const fn knob(
    key: &'static str,
    group: Group,
    get: fn(&Settings) -> String,
    set: fn(&mut Settings, &str) -> Result<(), String>,
) -> Knob {
    Knob {
        key,
        group,
        get,
        set,
    }
}

fn yes(b: bool) -> String {
    if b { "yes" } else { "no" }.to_owned()
}

fn flag(v: &str) -> Result<bool, String> {
    match v.trim() {
        "yes" | "true" => Ok(true),
        "no" | "false" => Ok(false),
        _ => Err(format!("{v:?} is not yes or no.")),
    }
}

fn number(v: &str) -> Result<f64, String> {
    v.trim()
        .parse::<f64>()
        .ok()
        .filter(|n| n.is_finite())
        .ok_or_else(|| format!("{v:?} is not a number."))
}

fn whole(v: &str, lo: u32, hi: u32) -> Result<u32, String> {
    let n = number(v)?.round().clamp(f64::from(lo), f64::from(hi));
    Ok(u32::try_from(pyreal_primitives::num::to_i64_f64(n)).unwrap_or(lo))
}

fn percent(v: &str) -> Result<u8, String> {
    Ok(u8::try_from(whole(v, 0, 100)?).unwrap_or(100))
}

fn real(v: &str, lo: f32, hi: f32) -> Result<f32, String> {
    #[allow(clippy::cast_possible_truncation)]
    // LINT-OK: a setting well within f32.
    let n = number(v)? as f32;
    Ok(n.clamp(lo, hi))
}

/// A number to two places, with no `.0` on a whole one.
fn shown(n: f32) -> String {
    format!("{}", (f64::from(n) * 100.0).round() / 100.0)
}

fn height(v: &str) -> Result<Height, String> {
    Height::from_key(v).ok_or_else(|| format!("{v:?} is no attack height."))
}

fn seconds(d: Duration) -> String {
    d.as_secs().to_string()
}

fn millis(d: Duration) -> String {
    d.as_millis().to_string()
}

fn minutes(d: Duration) -> String {
    ((d.as_secs() + 30) / 60).to_string()
}

fn of_minutes(v: &str) -> Result<Duration, String> {
    Ok(Duration::from_secs(u64::from(whole(v, 0, 600)?) * 60))
}

/// Before a swing's power or height changes, a shot's is kept as it is: the two are set apart.
fn keep_missile_power(c: &mut CombatSettings) {
    if c.missile_power.is_none() {
        c.missile_power = Some(c.fight_power(true));
    }
}

fn keep_missile_height(c: &mut CombatSettings) {
    if c.missile_height.is_none() {
        c.missile_height = Some(c.height);
    }
}

/// A shot's accuracy in percent; the swing's where a shot's is automatic.
fn missile_percent(c: &CombatSettings) -> u8 {
    match c.fight_power(true) {
        Power::At(p) => p,
        Power::Auto => c.power,
    }
}

/// Whether the rule for anything else may cast `shape`: every one while it names none.
fn casts(c: &CombatSettings, shape: Shape) -> String {
    let d = c.rules.default_rule();
    yes(d.shapes.is_empty() || d.shapes.contains(&shape))
}

/// The rule for anything else may cast `shape`, or may not. Every shape is written as none named;
/// the last one turned off leaves bolts.
fn set_shape(c: &mut CombatSettings, shape: Shape, v: &str) -> Result<(), String> {
    let on = flag(v)?;
    let mut list = c.rules.rules.clone();
    let Some(d) = list.iter_mut().find(|r| MonsterRule::is_default(r)) else {
        return Ok(());
    };
    let was: Vec<Shape> = if d.shapes.is_empty() {
        Shape::ALL.to_vec()
    } else {
        d.shapes.clone()
    };
    let mut now: Vec<Shape> = Shape::ALL
        .into_iter()
        .filter(|s| if *s == shape { on } else { was.contains(s) })
        .collect();
    if now.is_empty() {
        now = vec![Shape::Bolt];
    }
    if now.len() == Shape::ALL.len() {
        now.clear();
    }
    d.shapes = now;
    c.rules = MonsterRules::for_play(list);
    Ok(())
}

/// Whether Auto-Buff casts `family`: it is not on the list of those never cast.
fn buffs(b: &BuffSettings, family: &str) -> String {
    yes(!b.skip.iter().any(|k| same_buff(k, family)))
}

fn set_buffs(b: &mut BuffSettings, family: &str, v: &str) -> Result<(), String> {
    if flag(v)? {
        b.skip.retain(|k| !same_buff(k, family));
    } else if !b.skip.iter().any(|k| same_buff(k, family)) {
        b.skip.push(family.to_owned());
    }
    Ok(())
}

/// How much earlier than Rebuff With a buff is cast while there is no fight.
fn idle_margin(b: &BuffSettings) -> Duration {
    b.idle_top_up.saturating_sub(b.rebuff_before)
}

macro_rules! flags {
    ($key:literal, $group:ident, $($field:ident).+) => {
        knob(
            $key,
            Group::$group,
            |s| yes(s.$($field).+),
            |s, v| {
                s.$($field).+ = flag(v)?;
                Ok(())
            },
        )
    };
}

macro_rules! wholes {
    ($key:literal, $group:ident, $($field:ident).+, $lo:expr, $hi:expr) => {
        knob(
            $key,
            Group::$group,
            |s| s.$($field).+.to_string(),
            |s, v| {
                s.$($field).+ = whole(v, $lo, $hi)?;
                Ok(())
            },
        )
    };
}

macro_rules! reals {
    ($key:literal, $group:ident, $($field:ident).+, $lo:expr, $hi:expr) => {
        knob(
            $key,
            Group::$group,
            |s| shown(s.$($field).+),
            |s, v| {
                s.$($field).+ = real(v, $lo, $hi)?;
                Ok(())
            },
        )
    };
}

macro_rules! times {
    ($key:literal, $group:ident, $($field:ident).+, $show:ident, $unit:ident, $lo:expr, $hi:expr) => {
        knob(
            $key,
            Group::$group,
            |s| $show(s.$($field).+),
            |s, v| {
                s.$($field).+ = Duration::$unit(u64::from(whole(v, $lo, $hi)?));
                Ok(())
            },
        )
    };
}

macro_rules! shapes {
    ($key:literal, $shape:ident) => {
        knob(
            $key,
            Group::Combat,
            |s| casts(&s.combat, Shape::$shape),
            |s, v| set_shape(&mut s.combat, Shape::$shape, v),
        )
    };
}

macro_rules! buff_ticks {
    ($key:literal, $family:literal) => {
        knob(
            $key,
            Group::Buff,
            |s| buffs(&s.buff, $family),
            |s, v| set_buffs(&mut s.buff, $family, v),
        )
    };
}

macro_rules! combat_level {
    ($key:literal, $at:literal) => {
        knob(
            $key,
            Group::Combat,
            |s| s.combat.levels.0[$at].to_string(),
            |s, v| {
                s.combat.levels.0[$at] = whole(v, 1, 500)?;
                Ok(())
            },
        )
    };
}

macro_rules! buff_level {
    ($key:literal, $at:literal) => {
        knob(
            $key,
            Group::Buff,
            |s| s.buff.levels.unwrap_or_default().0[$at].to_string(),
            |s, v| {
                let n = whole(v, 1, 500)?;
                s.buff.levels.get_or_insert_with(Default::default).0[$at] = n;
                Ok(())
            },
        )
    };
}

/// Every setting by name.
pub static KNOBS: &[Knob] = &[
    // The skill each spell level asks for, in a fight and on the character's own buffs.
    combat_level!("combat.level_1", 0),
    combat_level!("combat.level_2", 1),
    combat_level!("combat.level_3", 2),
    combat_level!("combat.level_4", 3),
    combat_level!("combat.level_5", 4),
    combat_level!("combat.level_6", 5),
    combat_level!("combat.level_7", 6),
    combat_level!("combat.level_8", 7),
    buff_level!("buff.level_1", 0),
    buff_level!("buff.level_2", 1),
    buff_level!("buff.level_3", 2),
    buff_level!("buff.level_4", 3),
    buff_level!("buff.level_5", 4),
    buff_level!("buff.level_6", 5),
    buff_level!("buff.level_7", 6),
    buff_level!("buff.level_8", 7),
    // Auto-Combat: power and height.
    flags!("combat.recklessness", Combat, combat.use_recklessness),
    knob(
        "combat.melee_auto",
        Group::Combat,
        |s| yes(s.combat.power_auto),
        |s, v| {
            let on = flag(v)?;
            keep_missile_power(&mut s.combat);
            s.combat.power_auto = on;
            Ok(())
        },
    ),
    knob(
        "combat.melee_power",
        Group::Combat,
        |s| s.combat.power.to_string(),
        |s, v| {
            let p = percent(v)?;
            keep_missile_power(&mut s.combat);
            s.combat.power = p;
            Ok(())
        },
    ),
    knob(
        "combat.melee_height",
        Group::Combat,
        |s| s.combat.height.key().to_owned(),
        |s, v| {
            let h = height(v)?;
            keep_missile_height(&mut s.combat);
            s.combat.height = h;
            Ok(())
        },
    ),
    knob(
        "combat.missile_auto",
        Group::Combat,
        |s| yes(s.combat.fight_power(true) == Power::Auto),
        |s, v| {
            s.combat.missile_power = Some(if flag(v)? {
                Power::Auto
            } else {
                Power::At(missile_percent(&s.combat))
            });
            Ok(())
        },
    ),
    knob(
        "combat.missile_power",
        Group::Combat,
        |s| missile_percent(&s.combat).to_string(),
        |s, v| {
            s.combat.missile_power = Some(Power::At(percent(v)?));
            Ok(())
        },
    ),
    knob(
        "combat.missile_height",
        Group::Combat,
        |s| {
            s.combat
                .missile_height
                .unwrap_or(s.combat.height)
                .key()
                .to_owned()
        },
        |s, v| {
            s.combat.missile_height = Some(height(v)?);
            Ok(())
        },
    ),
    flags!("combat.dirty_fighting", Combat, combat.dirty_fighting),
    knob(
        "combat.dirty_order",
        Group::Combat,
        |s| {
            let words: Vec<&str> = s
                .combat
                .dirty_fighting_order
                .iter()
                .map(|h| h.key())
                .collect();
            words.join(",")
        },
        |s, v| {
            let order = v.split(',').map(height).collect::<Result<Vec<_>, _>>()?;
            s.combat.dirty_fighting_order = order;
            Ok(())
        },
    ),
    knob(
        "combat.dirty_then",
        Group::Combat,
        |s| {
            s.combat
                .dirty_fighting_then
                .map_or("setting", Height::key)
                .to_owned()
        },
        |s, v| {
            s.combat.dirty_fighting_then = match v {
                "setting" => None,
                h => Some(height(h)?),
            };
            Ok(())
        },
    ),
    knob(
        "combat.varied_min",
        Group::Combat,
        |s| s.combat.varied_power.0.to_string(),
        |s, v| {
            let p = percent(v)?;
            s.combat.varied_power = (p, s.combat.varied_power.1.max(p));
            Ok(())
        },
    ),
    knob(
        "combat.varied_max",
        Group::Combat,
        |s| s.combat.varied_power.1.to_string(),
        |s, v| {
            let p = percent(v)?;
            s.combat.varied_power = (s.combat.varied_power.0.min(p), p);
            Ok(())
        },
    ),
    // Targeting.
    knob(
        "combat.ranking",
        Group::Combat,
        |s| s.combat.ranking.key().to_owned(),
        |s, v| {
            s.combat.ranking =
                Ranking::from_key(v).ok_or_else(|| format!("{v:?} is no way of ranking."))?;
            Ok(())
        },
    ),
    flags!("combat.target_lock", Combat, combat.target_lock),
    flags!("combat.selected_first", Combat, combat.selected_first),
    flags!("combat.debuff_all", Combat, combat.debuff_all),
    flags!("combat.slayer_element", Combat, combat.slayer_element),
    flags!("combat.unlisted_casters", Combat, combat.unlisted_casters),
    flags!("combat.melee_off_hazards", Combat, combat.melee_off_hazards),
    flags!("combat.peace_when_idle", Combat, combat.peace_when_idle),
    times!(
        "combat.spell_delay_ms",
        Combat,
        combat.spell_delay,
        millis,
        from_millis,
        0,
        5000
    ),
    wholes!("combat.tries", Combat, combat.tries, 1, 20),
    times!(
        "combat.unreached_seconds",
        Combat,
        combat.leave_unreached,
        seconds,
        from_secs,
        5,
        600
    ),
    times!(
        "combat.attack_settle_ms",
        Combat,
        combat.attack_settle,
        millis,
        from_millis,
        500,
        5000
    ),
    knob(
        "combat.give_up_seconds",
        Group::Combat,
        |s| seconds(s.combat.give_up),
        |s, v| {
            let n = whole(v, 0, 600)?;
            let n = if n == 0 { 0 } else { n.max(10) };
            s.combat.give_up = Duration::from_secs(n.into());
            Ok(())
        },
    ),
    // Weapons.
    wholes!(
        "combat.swap_gain_percent",
        Combat,
        combat.swap_gain_percent,
        0,
        200
    ),
    times!(
        "combat.switch_wait_ms",
        Combat,
        combat.switch_wait,
        millis,
        from_millis,
        0,
        3000
    ),
    knob(
        "combat.keep_weapon_under_percent",
        Group::Combat,
        |s| shown((s.combat.keep_weapon_under * 100.0).round()),
        |s, v| {
            s.combat.keep_weapon_under = real(v, 0.0, 100.0)?.round() / 100.0;
            Ok(())
        },
    ),
    knob(
        "combat.off_hand",
        Group::Combat,
        |s| s.combat.off_hand.key().to_owned(),
        |s, v| {
            s.combat.off_hand =
                OffHand::from_key(v).ok_or_else(|| format!("{v:?} is no off hand."))?;
            Ok(())
        },
    ),
    // Line of sight.
    flags!("combat.sight", Combat, combat.sight.on),
    flags!("combat.missile_arcs", Combat, combat.sight.missile_arcs),
    flags!(
        "combat.melee_through_walls",
        Combat,
        combat.sight.melee_through_walls
    ),
    reals!("combat.bow_speed", Combat, combat.sight.bow, 10.0, 80.0),
    reals!(
        "combat.crossbow_speed",
        Combat,
        combat.sight.crossbow,
        10.0,
        80.0
    ),
    reals!(
        "combat.thrown_speed",
        Combat,
        combat.sight.thrown,
        10.0,
        80.0
    ),
    reals!(
        "combat.arc_speed",
        Combat,
        combat.sight.arc_spell,
        10.0,
        80.0
    ),
    reals!(
        "combat.arrow_arc_height",
        Combat,
        combat.sight.arrow_height,
        0.0,
        3.0
    ),
    reals!(
        "combat.arrow_arc_length",
        Combat,
        combat.sight.arrow_length,
        0.0,
        200.0
    ),
    reals!(
        "combat.spell_arc_height",
        Combat,
        combat.sight.spell_height,
        0.0,
        3.0
    ),
    reals!(
        "combat.spell_arc_length",
        Combat,
        combat.sight.spell_length,
        0.0,
        200.0
    ),
    // The pull and the pets.
    reals!(
        "combat.kite_metres",
        Combat,
        combat.kite_metres,
        pyreal_automation::combat::kite::LEAST_PULL,
        100.0
    ),
    flags!("combat.kite_tag_first", Combat, combat.kite_tag_first),
    flags!("combat.summon", Combat, combat.summon),
    wholes!("combat.pet_monsters", Combat, combat.pet_monsters, 1, 50),
    reals!("combat.pet_range", Combat, combat.pet_range, 1.0, 200.0),
    // Ranges and spell shapes.
    reals!("combat.disengage", Combat, combat.disengage, 0.0, 250.0),
    wholes!("combat.ring_targets", Combat, combat.ring_targets, 1, 20),
    wholes!("combat.blast_targets", Combat, combat.blast_targets, 1, 20),
    reals!("combat.wall_range", Combat, combat.wall_range, 0.0, 200.0),
    wholes!("combat.wall_targets", Combat, combat.wall_targets, 1, 20),
    shapes!("shape.bolt", Bolt),
    shapes!("shape.streak", Streak),
    shapes!("shape.arc", Arc),
    shapes!("shape.blast", Blast),
    shapes!("shape.ring", Ring),
    shapes!("shape.wall", Wall),
    // Auto-Heal: the keys after "heal." are its own.
    flags!("heal.use_potions", Heal, heal.use_potions),
    flags!("heal.kits_in_magic", Heal, heal.kits_in_magic),
    wholes!("heal.min_chance", Heal, heal.min_chance, 0, 100),
    wholes!(
        "heal.stamina_kit_min_chance",
        Heal,
        heal.stamina_kit_min_chance,
        0,
        100
    ),
    // Staying Safe.
    knob(
        "safe.leave_on_death",
        Group::Safe,
        |s| {
            let out = s.safe.after_death == AfterDeath::Stop && s.safe.log_out_minutes > 0;
            if out { "logout" } else { "off" }.to_owned()
        },
        |s, v| {
            match v {
                "logout" => {
                    s.safe.after_death = AfterDeath::Stop;
                    s.safe.log_out_minutes = s.safe.log_out_minutes.max(1);
                }
                "off" => s.safe.log_out_minutes = 0,
                _ => return Err(format!("{v:?} is off or logout.")),
            }
            Ok(())
        },
    ),
    knob(
        "safe.travel_back",
        Group::Safe,
        |s| yes(s.safe.after_death == AfterDeath::GoBack),
        |s, v| {
            if flag(v)? {
                s.safe.after_death = AfterDeath::GoBack;
            } else if s.safe.after_death == AfterDeath::GoBack {
                s.safe.after_death = AfterDeath::LeaveCorpse;
            }
            Ok(())
        },
    ),
    flags!("safe.escape_hazards", Safe, safe.escape_hazards),
    flags!("safe.components_stop", Safe, safe.components_stop),
    flags!("safe.pack_full_stops", Safe, safe.pack_full_stops),
    // The recalls.
    knob(
        "recall.after_death",
        Group::Recall,
        |s| {
            match s.recall.after_death {
                Way::Off => "off",
                Way::Spell(_) => "spell",
                Way::Item(_) => "item",
            }
            .to_owned()
        },
        |s, v| {
            s.recall.after_death = match (v, &s.recall.after_death) {
                ("off", _) => Way::Off,
                ("spell", Way::Spell(id)) => Way::Spell(*id),
                ("spell", _) => Way::Spell(PRIMARY_PORTAL_RECALL),
                ("item", Way::Item(name)) => Way::Item(name.clone()),
                ("item", _) => Way::Item(String::new()),
                _ => return Err(format!("{v:?} is off, spell or item.")),
            };
            Ok(())
        },
    ),
    knob(
        "recall.spell",
        Group::Recall,
        |s| match s.recall.after_death {
            Way::Spell(id) => id.to_string(),
            _ => PRIMARY_PORTAL_RECALL.to_string(),
        },
        |s, v| {
            s.recall.after_death = Way::Spell(whole(v, 1, u32::MAX)?);
            Ok(())
        },
    ),
    knob(
        "recall.item",
        Group::Recall,
        |s| match &s.recall.after_death {
            Way::Item(name) => name.clone(),
            _ => String::new(),
        },
        |s, v| {
            s.recall.after_death = Way::Item(v.trim().to_owned());
            Ok(())
        },
    ),
    flags!("recall.low_components", Recall, recall.low_components),
    wholes!("recall.low_tapers", Recall, recall.low_tapers, 0, 10_000),
    wholes!("recall.low_scarabs", Recall, recall.low_scarabs, 0, 10_000),
    // Where to Hunt.
    knob(
        "hunt.coverage",
        Group::Hunt,
        |s| s.hunt.coverage.word().to_owned(),
        |s, v| {
            s.hunt.coverage =
                Coverage::from_word(v).ok_or_else(|| format!("{v:?} is no coverage."))?;
            Ok(())
        },
    ),
    flags!("hunt.avoid_floors", Hunt, hunt.avoid_floors),
    reals!(
        "hunt.wall_metres",
        Hunt,
        hunt.wall_distance,
        super::hunt::WALL_DISTANCE.0,
        super::hunt::WALL_DISTANCE.1
    ),
    // Route recording and the breadcrumb trail (RynthAi's NavOverlaySettings).
    flags!("routes.record_portals", Routes, routes.record_portals),
    wholes!(
        "routes.portal_pause_ms",
        Routes,
        routes.portal_pause_ms,
        0,
        super::route_edit::PORTAL_PAUSE_MOST
    ),
    reals!(
        "routes.breadcrumb_spacing",
        Routes,
        routes.crumb_spacing,
        super::route_edit::CRUMB_SPACING.0,
        super::route_edit::CRUMB_SPACING.1
    ),
    wholes!(
        "routes.breadcrumbs_most",
        Routes,
        routes.crumbs_most,
        20,
        2000
    ),
    // Auto-Buff. Pyreal keeps whole minutes.
    knob(
        "buff.rebuff_minutes",
        Group::Buff,
        |s| minutes(s.buff.rebuff_before),
        |s, v| {
            let d = of_minutes(v)?;
            // The idle top up stays the same time ahead of it.
            if !s.buff.idle_top_up.is_zero() {
                s.buff.idle_top_up = d + idle_margin(&s.buff);
            }
            s.buff.rebuff_before = d;
            Ok(())
        },
    ),
    knob(
        "buff.refresh_minutes",
        Group::Buff,
        |s| minutes(s.buff.refresh_under),
        |s, v| {
            s.buff.refresh_under = of_minutes(v)?;
            Ok(())
        },
    ),
    knob(
        "buff.rebuff_when_idle",
        Group::Buff,
        |s| yes(!s.buff.idle_top_up.is_zero()),
        |s, v| {
            s.buff.idle_top_up = if !flag(v)? {
                Duration::ZERO
            } else if s.buff.idle_top_up.is_zero() {
                // RynthAi's margin to begin with.
                s.buff.rebuff_before + Duration::from_secs(2 * 60)
            } else {
                s.buff.idle_top_up
            };
            Ok(())
        },
    ),
    knob(
        "buff.idle_margin_minutes",
        Group::Buff,
        |s| minutes(idle_margin(&s.buff)),
        |s, v| {
            s.buff.idle_top_up = s.buff.rebuff_before + of_minutes(v)?;
            Ok(())
        },
    ),
    flags!("buff.cast_over_item_buffs", Buff, buff.cast_over_item_buffs),
    flags!("buff.recast_dispelled", Buff, buff.recast_dispelled),
    flags!("buff.skip_unusable", Buff, buff.skip_unusable),
    flags!("buff.use_items", Buff, buff.use_items),
    flags!("buff.fellowship", Buff, buff.fellowship),
    times!(
        "buff.cast_interval_ms",
        Buff,
        buff.cast_interval,
        millis,
        from_millis,
        100,
        1500
    ),
    flags!("fellow.manage", Fellow, fellow.manage),
    flags!("fellow.open_on_create", Fellow, fellow.open_on_create),
    buff_ticks!("buff.cast.armor", "Armor Self"),
    buff_ticks!("buff.cast.fire_protection", "Fire Protection Self"),
    buff_ticks!("buff.cast.cold_protection", "Cold Protection Self"),
    buff_ticks!("buff.cast.acid_protection", "Acid Protection Self"),
    buff_ticks!(
        "buff.cast.lightning_protection",
        "Lightning Protection Self"
    ),
    buff_ticks!("buff.cast.blade_protection", "Blade Protection Self"),
    buff_ticks!("buff.cast.piercing_protection", "Piercing Protection Self"),
    buff_ticks!(
        "buff.cast.bludgeoning_protection",
        "Bludgeoning Protection Self"
    ),
    buff_ticks!("buff.cast.impenetrability", "Impenetrability"),
    buff_ticks!("buff.cast.flame_bane", "Flame Bane"),
    buff_ticks!("buff.cast.frost_bane", "Frost Bane"),
    buff_ticks!("buff.cast.acid_bane", "Acid Bane"),
    buff_ticks!("buff.cast.lightning_bane", "Lightning Bane"),
    buff_ticks!("buff.cast.blade_bane", "Blade Bane"),
    buff_ticks!("buff.cast.piercing_bane", "Piercing Bane"),
    buff_ticks!("buff.cast.bludgeoning_bane", "Bludgeon Bane"),
    // Auto-Loot.
    knob(
        "loot.from",
        Group::Loot,
        |s| {
            if s.loot.all_corpses {
                "all"
            } else if s.loot.fellows {
                "fellows"
            } else {
                "mine"
            }
            .to_owned()
        },
        |s, v| {
            (s.loot.fellows, s.loot.all_corpses) = match v {
                "mine" => (false, false),
                "fellows" => (true, false),
                "all" => (true, true),
                _ => return Err(format!("{v:?} is mine, fellows or all.")),
            };
            Ok(())
        },
    ),
    flags!("loot.boost", Loot, loot.boost),
    knob(
        "loot.mode",
        Group::Loot,
        |s| {
            if s.loot.rares_only {
                "rares"
            } else {
                "profile"
            }
            .to_owned()
        },
        |s, v| {
            s.loot.rares_only = match v.trim() {
                "profile" => false,
                "rares" => true,
                _ => return Err(format!("{v:?} is no loot mode.")),
            };
            Ok(())
        },
    ),
    flags!("loot.learn_spells", Loot, loot.learn_spells),
    flags!("loot.own_corpse", Loot, loot.own_corpse),
    flags!("loot.tidy", Loot, loot.tidy),
    times!(
        "loot.chest_reset_seconds",
        Loot,
        loot.chest_reset,
        seconds,
        from_secs,
        5,
        600
    ),
    times!(
        "loot.empty_wait_ms",
        Loot,
        loot.open_wait,
        millis,
        from_millis,
        500,
        10_000
    ),
    times!(
        "loot.assess_wait_ms",
        Loot,
        loot.appraisal_wait,
        millis,
        from_millis,
        500,
        10_000
    ),
    times!(
        "loot.open_retry_ms",
        Loot,
        loot.open_retry,
        millis,
        from_millis,
        1000,
        60_000
    ),
    reals!("loot.walk_within", Loot, loot.walk_within, 0.5, 20.0),
    // The Rynth looter.
    rynth_knob!("rynth.loot_from", "rynth_loot_from", |r| {
        match r.loot_from {
            LootFrom::MyKills => "my kills",
            LootFrom::Fellowship => "fellowship",
            LootFrom::AllCorpses => "all corpses",
        }
        .to_owned()
    }),
    rynth_knob!("rynth.loot_mode", "rynth_loot_mode", |r| if r.rares_mode {
        "rares"
    } else {
        "profile"
    }
    .to_owned()),
    rynth_knob!("rynth.only_rare_corpses", "rynth_only_rare_corpses", |r| {
        yes(r.only_rare_corpses)
    }),
    rynth_knob!(
        "rynth.own_corpse",
        "rynth_own_corpse",
        |r| yes(r.own_corpse)
    ),
    rynth_knob!("rynth.boost", "rynth_boost", |r| yes(r.boost)),
    rynth_knob!("rynth.range_max_yards", "rynth_range_max_yards", |r| shown(
        r.range_max_yards
    )),
    rynth_knob!("rynth.range_min_yards", "rynth_range_min_yards", |r| shown(
        r.range_min_yards
    )),
    rynth_knob!("rynth.open_retry_ms", "rynth_open_retry_ms", |r| millis(
        r.open_retry
    )),
    rynth_knob!("rynth.corpse_timeout_ms", "rynth_corpse_timeout_ms", |r| {
        millis(r.corpse_timeout)
    }),
    rynth_knob!(
        "rynth.empty_corpse_ms",
        "rynth_empty_corpse_ms",
        |r| millis(r.empty_corpse)
    ),
    rynth_knob!("rynth.content_settle_ms", "rynth_content_settle_ms", |r| {
        millis(r.content_settle)
    }),
    rynth_knob!("rynth.assess_window_ms", "rynth_assess_window_ms", |r| {
        millis(r.assess_window)
    }),
    rynth_knob!("rynth.retry_timeout_ms", "rynth_retry_timeout_ms", |r| {
        millis(r.retry_timeout)
    }),
    rynth_knob!(
        "rynth.stop_when_pack_full",
        "rynth_stop_when_pack_full",
        |r| yes(r.stop_when_pack_full)
    ),
    rynth_knob!(
        "rynth.read_unknown_scrolls",
        "rynth_read_unknown_scrolls",
        |r| yes(r.read_unknown_scrolls)
    ),
    rynth_knob!("rynth.combine_salvage", "rynth_combine_salvage", |r| yes(
        r.combine_salvage
    )),
    rynth_knob!(
        "rynth.combine_during_salvage",
        "rynth_combine_during_salvage",
        |r| yes(r.combine_during_salvage)
    ),
    rynth_knob!("rynth.salvage_carried", "rynth_salvage_carried", |r| yes(
        r.salvage_carried
    )),
    rynth_knob!("rynth.salvage_main_only", "rynth_salvage_main_only", |r| {
        yes(r.salvage_main_only)
    }),
    rynth_knob!("rynth.peace_before_open", "rynth_peace_before_open", |r| {
        yes(r.peace_before_open)
    }),
    rynth_knob!("rynth.ground_loot", "rynth_ground_loot", |r| yes(
        r.ground_loot
    )),
    rynth_knob!("rynth.loot_names", "rynth_loot_names", |r| r
        .loot_names
        .clone()),
    rynth_knob!(
        "rynth.loot_name_radius_yards",
        "rynth_loot_name_radius_yards",
        |r| shown(r.loot_name_radius_yards)
    ),
    rynth_knob!(
        "rynth.chest_relock_seconds",
        "rynth_chest_relock_seconds",
        |r| r.chest_relock_seconds.to_string()
    ),
    rynth_knob!("rynth.mana_tapping", "rynth_mana_tapping", |r| yes(
        r.mana_tapping
    )),
    rynth_knob!("rynth.mana_tap_min", "rynth_mana_tap_min", |r| r
        .mana_tap_min
        .to_string()),
    rynth_knob!("rynth.mana_stones_keep", "rynth_mana_stones_keep", |r| r
        .mana_stones_keep
        .to_string()),
    rynth_knob!("rynth.unbox_aetheria", "rynth_unbox_aetheria", |r| yes(
        r.unbox_aetheria
    )),
    rynth_knob!("rynth.auto_cram", "rynth_auto_cram", |r| yes(r.auto_cram)),
    rynth_knob!(
        "rynth.auto_stack",
        "rynth_auto_stack",
        |r| yes(r.auto_stack)
    ),
    rynth_knob!("rynth.pickup_chests", "rynth_pickup_chests", |r| yes(
        r.pickup_chests
    )),
    rynth_knob!("rynth.pickup_leave_open", "rynth_pickup_leave_open", |r| {
        yes(r.pickup_leave_open)
    }),
    // AutoVendor.
    flags!("vendor.enabled", Vendor, vendor.enabled),
    flags!("vendor.test_mode", Vendor, vendor.test_mode),
    flags!("vendor.buy", Vendor, vendor.buying),
    flags!("vendor.sell", Vendor, vendor.selling),
    flags!("vendor.main_pack_only", Vendor, vendor.main_pack_only),
    flags!("vendor.merchant_info", Vendor, vendor.merchant_info),
    flags!("vendor.think", Vendor, vendor.think),
    wholes!("vendor.tries", Vendor, vendor.tries, TRIES.0, TRIES.1),
    wholes!(
        "vendor.tries_ms",
        Vendor,
        vendor.tries_ms,
        TRIES_MS.0,
        TRIES_MS.1
    ),
    // AutoTrade.
    flags!("trade.enabled", Trade, trade.enabled),
    flags!("trade.test_mode", Trade, trade.test_mode),
    flags!("trade.only_main_pack", Trade, trade.only_main_pack),
    flags!("trade.auto_accept", Trade, trade.auto_accept),
    flags!("trade.think", Trade, trade.think),
    knob(
        "trade.accept_from",
        Group::Trade,
        |s| s.trade.accept_from.join(";"),
        |s, v| {
            let names: Vec<String> = v
                .split(';')
                .map(|p| p.trim().to_owned())
                .filter(|p| !p.is_empty())
                .collect();
            if let Some(bad) = names.iter().find(|p| name_pattern(p).is_err()) {
                return Err(format!("{bad:?} is not a name pattern."));
            }
            s.trade.accept_from = names;
            Ok(())
        },
    ),
];

/// The setting named `key`.
#[must_use]
pub fn knob_of(key: &str) -> Option<&'static Knob> {
    KNOBS.iter().find(|k| k.key == key)
}

impl Native {
    /// Every feature's settings as they are in force, or as the character's file holds them.
    #[must_use]
    pub fn knob_settings(&self) -> Settings {
        Settings {
            combat: self.combat.settings(),
            heal: self.in_force.heal.clone(),
            buff: self.in_force.buff.clone(),
            loot: self.loot_choice().0,
            rynth: self.rynth_loot_choice().0,
            safe: self.away_host.stay_safe,
            recall: self.recall_settings.clone(),
            hunt: self.where_to_hunt.clone(),
            vendor: self.vendor_settings(),
            trade: self.trade_settings(),
            fellow: self.fellow.settings,
            routes: self.route_edit.recording_settings(),
        }
    }

    /// Every setting of [`KNOBS`] by name, as it is now.
    #[must_use]
    pub fn knobs(&self) -> Vec<(&'static str, String)> {
        let s = self.knob_settings();
        KNOBS.iter().map(|k| (k.key, k.read(&s))).collect()
    }

    /// Change the setting `key` to `value`: in force at once, and kept as Pyreal keeps it.
    ///
    /// # Errors
    /// No such setting, a value it doesn't take, a world that does not allow its feature (its
    /// words), or settings that could not be written.
    pub fn set_knob(&mut self, key: &str, value: &str) -> Result<(), String> {
        let k = knob_of(key).ok_or_else(|| format!("There is no setting {key}."))?;
        if let Some(why) = k.group.gate().and_then(|f| self.refusal(f)) {
            return Err(why);
        }
        let was = self.knob_settings();
        let mut now = was.clone();
        k.write(&mut now, value)?;
        let done = match k.group {
            Group::Combat => {
                self.combat.set_settings(now.combat);
                self.keep_combat_settings();
                Ok(())
            }
            Group::Heal => {
                let own = key.strip_prefix("heal.").unwrap_or(key);
                self.set_heal(own, &k.read(&now))
            }
            Group::Buff => self.keep_buff(&was.buff, now.buff),
            Group::Loot => self.keep_loot(&was.loot, &now.loot),
            Group::Rynth => {
                // As the looter took it, in the file's own kind of value.
                let own = key.replacen("rynth.", "rynth_", 1);
                let word = k.read(&now);
                let value = match word.as_str() {
                    "yes" => toml::Value::Boolean(true),
                    "no" => toml::Value::Boolean(false),
                    w => w
                        .parse::<i64>()
                        .map(toml::Value::Integer)
                        .or_else(|_| w.parse::<f64>().map(toml::Value::Float))
                        .unwrap_or_else(|_| toml::Value::String(w.to_owned())),
                };
                // The names are text even when one reads as a number.
                let value = if own == "rynth_loot_names" {
                    toml::Value::String(word.clone())
                } else {
                    value
                };
                self.set_rynth_loot(&own, value)
            }
            Group::Safe => {
                self.set_stay_safe(now.safe);
                Ok(())
            }
            Group::Recall => {
                self.set_recall_settings(now.recall);
                Ok(())
            }
            Group::Hunt => {
                self.set_where_to_hunt(now.hunt);
                Ok(())
            }
            Group::Vendor => self.set_vendor_settings(now.vendor),
            Group::Trade => self.set_trade_settings(now.trade),
            Group::Fellow => self.set_fellow_settings(now.fellow),
            Group::Routes => {
                self.route_edit.set_recording_settings(now.routes);
                self.nav_settings_keep()
            }
        };
        self.settings_serial = next_serial();
        done
    }

    /// Auto-Buff's changed settings, in force and into `[auto_buff]`.
    fn keep_buff(&mut self, was: &BuffSettings, now: BuffSettings) -> Result<(), String> {
        let mut t = self.doc.section("auto_buff");
        let whole_minutes = |d: Duration| i64::try_from((d.as_secs() + 30) / 60).unwrap_or(0);
        for (key, old, new) in [
            ("rebuff_minutes", was.rebuff_before, now.rebuff_before),
            ("idle_minutes", was.idle_top_up, now.idle_top_up),
            ("refresh_minutes", was.refresh_under, now.refresh_under),
        ] {
            if old != new {
                let m = whole_minutes(new);
                self.engine
                    .set_option(BotFeature::SelfBuff, key, &m.to_string())?;
                t.insert(key.into(), m.into());
            }
        }
        if was.cast_over_item_buffs != now.cast_over_item_buffs {
            let on = now.cast_over_item_buffs;
            self.engine
                .set_option(BotFeature::SelfBuff, "cast_over_item_buffs", &yes(on))?;
            t.insert("cast_over_item_buffs".into(), on.into());
        }
        for (key, old, new) in [
            (
                "recast_dispelled",
                was.recast_dispelled,
                now.recast_dispelled,
            ),
            ("skip_unusable", was.skip_unusable, now.skip_unusable),
            ("use_buff_items", was.use_items, now.use_items),
            ("fellowship_buffs", was.fellowship, now.fellowship),
        ] {
            if old != new {
                self.engine
                    .set_option(BotFeature::SelfBuff, key, &yes(new))?;
                t.insert(key.into(), new.into());
            }
        }
        if was.cast_interval != now.cast_interval {
            let ms = i64::try_from(now.cast_interval.as_millis()).unwrap_or(400);
            self.engine
                .set_option(BotFeature::SelfBuff, "cast_interval_ms", &ms.to_string())?;
            t.insert("cast_interval_ms".into(), ms.into());
        }
        if was.levels != now.levels {
            let levels = now.levels.unwrap_or_default();
            let text = levels.text();
            self.engine
                .set_option(BotFeature::SelfBuff, "level_skills", &text)?;
            // The vital spells go by the same numbers.
            self.engine
                .set_option(BotFeature::Vitals, "level_skills", &text)?;
            self.in_force.heal.levels = levels;
            t.insert(
                "level_skills".into(),
                levels.0.map(i64::from).to_vec().into(),
            );
        }
        if was.skip != now.skip {
            self.engine
                .set_option(BotFeature::SelfBuff, "skip", &now.skip.join("\n"))?;
            t.insert("skip".into(), now.skip.clone().into());
        }
        self.in_force.buff = now;
        self.doc.set_section("auto_buff", t);
        self.keep_settings("Auto-Buff")
    }

    /// Auto-Loot's changed settings, in force and into `[auto_loot]`.
    fn keep_loot(&mut self, was: &LootSettings, now: &LootSettings) -> Result<(), String> {
        let mut changes: Vec<(&str, toml::Value)> = Vec::new();
        let mut flagged = |key: &'static str, old: bool, new: bool| {
            if old != new {
                changes.push((key, new.into()));
            }
        };
        flagged("fellows", was.fellows, now.fellows);
        flagged("all_corpses", was.all_corpses, now.all_corpses);
        flagged("boost", was.boost, now.boost);
        flagged("rares_only", was.rares_only, now.rares_only);
        flagged("learn_spells", was.learn_spells, now.learn_spells);
        flagged("own_corpse", was.own_corpse, now.own_corpse);
        flagged("tidy", was.tidy, now.tidy);
        let count = |n: u128| toml::Value::Integer(i64::try_from(n).unwrap_or(0));
        for (key, old, new) in [
            (
                "chest_reset_seconds",
                u128::from(was.chest_reset.as_secs()),
                u128::from(now.chest_reset.as_secs()),
            ),
            (
                "empty_wait_ms",
                was.open_wait.as_millis(),
                now.open_wait.as_millis(),
            ),
            (
                "assess_wait_ms",
                was.appraisal_wait.as_millis(),
                now.appraisal_wait.as_millis(),
            ),
            (
                "open_retry_ms",
                was.open_retry.as_millis(),
                now.open_retry.as_millis(),
            ),
        ] {
            if old != new {
                changes.push((key, count(new)));
            }
        }
        if (was.walk_within - now.walk_within).abs() > f32::EPSILON {
            changes.push(("walk_within", f64::from(now.walk_within).into()));
        }
        let mut t = self.doc.section("auto_loot");
        // Loot From by name would be read over the two switches.
        if was.fellows != now.fellows || was.all_corpses != now.all_corpses {
            t.remove("loot_from");
            t.insert("fellows".into(), now.fellows.into());
            t.insert("all_corpses".into(), now.all_corpses.into());
        }
        for (key, value) in changes {
            let word = match &value {
                toml::Value::Boolean(b) => yes(*b),
                v => v.to_string(),
            };
            self.engine.set_option(BotFeature::Loot, key, &word)?;
            t.insert(key.into(), value);
        }
        self.doc.set_section("auto_loot", t);
        self.keep_settings("Auto-Loot")
    }
}

#[cfg(test)]
mod tests;
