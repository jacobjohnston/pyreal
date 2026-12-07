//! The settings a settings window reads and changes by name: one table, a key with how it is read
//! from and written into the settings Pyreal keeps. [`Native::knobs`] says every one as it is now;
//! [`Native::set_knob`] changes one, in force at once and kept as Pyreal keeps that setting.
//!
//! A value is a word: `yes` or `no`, a number in the unit the key names, a choice's word, or the
//! text itself. A value out of range is brought into it.

use std::time::Duration;

use pyreal_automation::{
    same_buff, BuffSettings, CombatSettings, Coverage, HealSettings, LootSettings, MonsterRule,
    MonsterRules, OffHand, Power, Ranking, Shape,
};
use pyreal_plugin_api::combat::Height;
use pyreal_plugin_api::BotFeature;

use super::away::{AfterDeath, StaySafe};
use super::hunt::WhereToHunt;
use super::recall::{RecallSettings, Way, PRIMARY_PORTAL_RECALL};
use super::{next_serial, Native};

/// A copy of each feature's settings, which the table reads from and writes into.
#[derive(Debug, Clone)]
pub struct Settings {
    pub combat: CombatSettings,
    pub heal: HealSettings,
    pub buff: BuffSettings,
    pub loot: LootSettings,
    pub safe: StaySafe,
    pub recall: RecallSettings,
    pub hunt: WhereToHunt,
}

/// Which feature's settings a key is of: how a change is put in force and kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Combat,
    Heal,
    Buff,
    Loot,
    Safe,
    Recall,
    Hunt,
}

impl Group {
    /// The feature whose gate a change of this group passes, where the world gates it.
    #[must_use]
    pub const fn gate(self) -> Option<BotFeature> {
        match self {
            Self::Heal => Some(BotFeature::Vitals),
            Self::Buff => Some(BotFeature::SelfBuff),
            Self::Loot => Some(BotFeature::Loot),
            Self::Combat | Self::Safe | Self::Recall | Self::Hunt => None,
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

/// Every setting by name.
pub static KNOBS: &[Knob] = &[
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
    wholes!("heal.min_chance", Heal, heal.min_chance, 0, 100),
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
            safe: self.away_host.stay_safe,
            recall: self.recall_settings.clone(),
            hunt: self.where_to_hunt.clone(),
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
