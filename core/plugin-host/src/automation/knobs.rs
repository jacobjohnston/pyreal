//! The settings a settings window reads and changes by name: one table, a key with how it is read
//! from and written into the settings Pyreal keeps. [`Native::knobs`] says every one as it is now;
//! [`Native::set_knob`] changes one, in force at once and kept as Pyreal keeps that setting.
//!
//! A value is a word: `yes` or `no`, a number in the unit the key names, a choice's word, or the
//! text itself. A value out of range is brought into it.

use std::time::Duration;

use pyreal_automation::auto_vendor::{TRIES, TRIES_MS};
use pyreal_automation::combat::Debuff;
use pyreal_automation::LootFrom;
use pyreal_automation::{
    same_buff, BuffSettings, CombatSettings, Coverage, HealSettings, MonsterRule, MonsterRules,
    OffHand, Power, Ranking, RynthSettings, Shape, VendorSettings,
};
use pyreal_plugin_api::combat::Height;
use pyreal_plugin_api::BotFeature;

use super::autotrade::{name_pattern, TradeSettings};
use super::away::{AfterDeath, StaySafe, DEATHS_MOST, HOURS_MOST};
use super::buff_bot::{split_names, BuffBotSettings, MAX_QUEUE, RANGE_METRES};
use super::end_rules::{Home, AMMO, BURDEN, KITS, VITAE};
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

/// The recall after one of the stops.
macro_rules! home {
    ($key:literal, $($f:ident).+) => {
        knob(
            $key,
            Group::Recall,
            |s| s.$($f).+.word(),
            |s, v| {
                s.$($f).+ = Home::from_word(v)
                    .ok_or_else(|| format!("{v:?} must be none, lifestone or a recall spell ID."))?;
                Ok(())
            },
        )
    };
}

/// A copy of each feature's settings, which the table reads from and writes into.
#[derive(Debug, Clone)]
pub struct Settings {
    pub combat: CombatSettings,
    pub heal: HealSettings,
    pub buff: BuffSettings,
    /// The looter's.
    pub rynth: RynthSettings,
    pub safe: StaySafe,
    pub recall: RecallSettings,
    pub hunt: WhereToHunt,
    pub follow: pyreal_automation::FollowSettings,
    pub vendor: VendorSettings,
    pub trade: TradeSettings,
    /// RynthSuite's buff bot, kept in `[buff_bot]`.
    pub buff_bot: BuffBotSettings,
    pub fellow: FellowSettings,
    /// Route recording and the breadcrumb trail, kept in `[routes]`.
    pub routes: super::route_edit::RouteRecording,
    pub diag: super::diag::DiagSettings,
}

/// Which feature's settings a key is of: how a change is put in force and kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Combat,
    Heal,
    Buff,
    /// One of the looter's, named `rynth.` here and `rynth_` in its file.
    Rynth,
    Safe,
    Recall,
    Hunt,
    Follow,
    Vendor,
    Trade,
    /// RynthSuite's buff bot, which the world gates by its own `[bots] buff_bot` key.
    BuffBot,
    Fellow,
    /// Route recording and the breadcrumb trail.
    Routes,
    /// RynthAi's Diagnostics: the trace levels and Debug to chat.
    Diag,
}

impl Group {
    /// The feature whose gate a change of this group passes, where the world gates it.
    #[must_use]
    pub const fn gate(self) -> Option<BotFeature> {
        match self {
            Self::Heal => Some(BotFeature::Vitals),
            Self::Buff => Some(BotFeature::SelfBuff),
            Self::Rynth => Some(BotFeature::Loot),
            Self::Vendor => Some(BotFeature::VendorTrip),
            Self::Fellow => Some(BotFeature::Macros),
            Self::Combat
            | Self::Safe
            | Self::Recall
            | Self::Hunt
            | Self::Follow
            | Self::Trade
            | Self::BuffBot
            | Self::Routes
            | Self::Diag => None,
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

/// One of Hitting the Environment's responses by its word.
fn env_response(v: &str) -> Result<pyreal_automation::combat::EnvResponse, String> {
    pyreal_automation::combat::EnvResponse::parse(v)
        .ok_or_else(|| format!("{v:?} is off, closer, new_target or closer_then_new."))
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

/// Whether the rule for anything else casts `shape`, as Auto-Combat reads a rule that names none.
fn casts(c: &CombatSettings, shape: Shape) -> String {
    let d = c.rules.default_rule();
    yes(d.shapes_cast().contains(&shape))
}

/// The rule for anything else may cast `shape`, or may not. The shapes are always written by
/// name; the last one turned off leaves bolts.
fn set_shape(c: &mut CombatSettings, shape: Shape, v: &str) -> Result<(), String> {
    let on = flag(v)?;
    let mut list = c.rules.rules.clone();
    let Some(d) = list.iter_mut().find(|r| MonsterRule::is_default(r)) else {
        return Ok(());
    };
    let was = d.shapes_cast().to_vec();
    if was.contains(&shape) == on {
        return Ok(());
    }
    let mut now: Vec<Shape> = Shape::ALL
        .into_iter()
        .filter(|s| if *s == shape { on } else { was.contains(s) })
        .collect();
    if now.is_empty() {
        now = vec![Shape::Bolt];
    }
    d.shapes = now;
    c.rules = MonsterRules::for_play(list);
    Ok(())
}

/// Whether the rule for anything else casts `debuff`.
fn debuffs(c: &CombatSettings, debuff: Debuff) -> String {
    yes(c.rules.default_rule().debuffs.contains(&debuff))
}

/// The rule for anything else casts `debuff`, or does not.
fn set_debuff(c: &mut CombatSettings, debuff: Debuff, v: &str) -> Result<(), String> {
    let on = flag(v)?;
    let mut list = c.rules.rules.clone();
    if let Some(d) = list.iter_mut().find(|r| MonsterRule::is_default(r)) {
        d.set_debuff(debuff, on);
        c.rules = MonsterRules::for_play(list);
    }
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

macro_rules! debuff_ticks {
    ($key:literal, $debuff:ident) => {
        knob(
            $key,
            Group::Combat,
            |s| debuffs(&s.combat, Debuff::$debuff),
            |s, v| set_debuff(&mut s.combat, Debuff::$debuff, v),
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
    flags!("combat.debuffs_only", Combat, combat.debuffs_only),
    flags!("combat.vulned_first", Combat, combat.vulned_first),
    flags!("combat.slayer_element", Combat, combat.slayer_element),
    flags!("combat.fast_swap", Combat, combat.fast_swap),
    flags!("combat.debuff_swap", Combat, combat.debuff_swap),
    flags!("combat.debuff_swap_unhit", Combat, combat.debuff_swap_unhit),
    flags!("combat.unlisted_casters", Combat, combat.unlisted_casters),
    flags!("combat.melee_off_hazards", Combat, combat.melee_off_hazards),
    flags!("combat.los_log", Combat, combat.sight.log),
    // Hitting the Environment.
    knob(
        "combat.env_missile",
        Group::Combat,
        |s| s.combat.env.missile.key().to_owned(),
        |s, v| {
            s.combat.env.missile = env_response(v)?;
            Ok(())
        },
    ),
    knob(
        "combat.env_magic",
        Group::Combat,
        |s| s.combat.env.magic.key().to_owned(),
        |s, v| {
            s.combat.env.magic = env_response(v)?;
            Ok(())
        },
    ),
    wholes!("combat.env_hits", Combat, combat.env.hits, 1, 10),
    times!(
        "combat.env_window",
        Combat,
        combat.env.window,
        seconds,
        from_secs,
        5,
        120
    ),
    reals!("combat.env_step", Combat, combat.env.step, 1.0, 30.0),
    reals!("combat.env_closest", Combat, combat.env.closest, 1.0, 30.0),
    times!(
        "combat.env_skip",
        Combat,
        combat.env.skip,
        seconds,
        from_secs,
        5,
        300
    ),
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
    wholes!(
        "combat.swaps_per_minute",
        Combat,
        combat.swaps_per_minute,
        0,
        30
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
    wholes!("combat.pet_monsters", Combat, combat.pet_monsters, 1, 20),
    wholes!(
        "combat.pet_refill_at",
        Combat,
        combat.pet_refill_at,
        0,
        super::combat::PET_REFILL_AT_MOST
    ),
    reals!("combat.pet_range", Combat, combat.pet_range, 1.0, 50.0),
    // Missile ammunition crafting and Make ammo when low.
    flags!("combat.missile_crafting", Combat, combat.ammo.craft),
    knob(
        "combat.ammo_kind",
        Group::Combat,
        |s| {
            let t = s.combat.ammo.tier();
            if t.is_empty() {
                "highest".to_owned()
            } else {
                t
            }
        },
        |s, v| {
            s.combat.ammo.kind = pyreal_automation::combat::fletching::recipes::resolve_tier(v)
                .ok_or_else(|| format!("{v:?} is no kind of ammunition."))?;
            Ok(())
        },
    ),
    flags!("combat.make_ammo_when_low", Combat, combat.ammo.when_low),
    wholes!(
        "combat.make_ammo_below",
        Combat,
        combat.ammo.below,
        1,
        pyreal_automation::combat::fletching::MAX_BELOW
    ),
    wholes!(
        "combat.make_ammo_up_to",
        Combat,
        combat.ammo.up_to,
        1,
        pyreal_automation::combat::fletching::MAX_UP_TO
    ),
    // Ranges and spell shapes.
    reals!("combat.disengage", Combat, combat.disengage, 0.0, 250.0),
    wholes!("combat.ring_targets", Combat, combat.ring_targets, 1, 20),
    wholes!("combat.blast_targets", Combat, combat.blast_targets, 1, 20),
    reals!("combat.wall_range", Combat, combat.wall_range, 0.0, 200.0),
    reals!("combat.approach", Combat, combat.approach, 1.0, 50.0),
    wholes!("combat.wall_targets", Combat, combat.wall_targets, 1, 20),
    shapes!("shape.bolt", Bolt),
    shapes!("shape.streak", Streak),
    shapes!("shape.arc", Arc),
    shapes!("shape.blast", Blast),
    shapes!("shape.ring", Ring),
    shapes!("shape.wall", Wall),
    // The void debuffs of the rule for anything else.
    debuff_ticks!("debuff.corrosion", Corrosion),
    debuff_ticks!("debuff.corruption", Corruption),
    debuff_ticks!("debuff.destructive", Destructive),
    debuff_ticks!("debuff.weaken", Weaken),
    debuff_ticks!("debuff.festering", FesteringCurse),
    // Auto-Heal: the keys after "heal." are its own.
    flags!("heal.use_potions", Heal, heal.use_potions),
    flags!("heal.kits_in_magic", Heal, heal.kits_in_magic),
    flags!("heal.peace_for_kits", Heal, heal.peace_for_kits),
    flags!("heal.weapons_back", Heal, heal.weapons_back),
    flags!("heal.cast_dispel_self", Heal, heal.cast_dispel_self),
    flags!("heal.use_dispel_items", Heal, heal.use_dispel_items),
    flags!("heal.heal_others", Heal, heal.heal_others),
    wholes!(
        "heal.others_range",
        Heal,
        heal.others_range,
        *pyreal_automation::heal::OTHERS_RANGE_BOUNDS.start(),
        *pyreal_automation::heal::OTHERS_RANGE_BOUNDS.end()
    ),
    wholes!(
        "heal.infuse_own_mana_above",
        Heal,
        heal.infuse_own_mana_above,
        0,
        100
    ),
    wholes!("heal.health_others_to", Heal, heal.health_others_to, 0, 100),
    wholes!(
        "heal.stamina_others_to",
        Heal,
        heal.stamina_others_to,
        0,
        100
    ),
    wholes!("heal.mana_others_to", Heal, heal.mana_others_to, 0, 100),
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
            match (out, s.safe.close_game) {
                (false, _) => "off",
                (true, false) => "logout",
                (true, true) => "exit",
            }
            .to_owned()
        },
        |s, v| {
            match v {
                "logout" | "exit" => {
                    s.safe.after_death = AfterDeath::Stop;
                    s.safe.log_out_minutes = s.safe.log_out_minutes.max(1);
                    s.safe.close_game = v == "exit";
                }
                "off" => {
                    s.safe.log_out_minutes = 0;
                    s.safe.close_game = false;
                }
                _ => return Err(format!("{v:?} is off, logout or exit.")),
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
                s.safe = s.safe.after_death(AfterDeath::GoBack);
            } else if s.safe.after_death == AfterDeath::GoBack {
                s.safe.after_death = AfterDeath::LeaveCorpse;
            }
            Ok(())
        },
    ),
    flags!("safe.start_on_login", Safe, safe.start_on_login),
    flags!("safe.escape_hazards", Safe, safe.escape_hazards),
    flags!("safe.components_stop", Safe, safe.components_stop),
    flags!("safe.pack_full_stops", Safe, safe.pack_full_stops),
    wholes!(
        "safe.stop_after_deaths",
        Safe,
        safe.stop_after_deaths,
        0,
        DEATHS_MOST
    ),
    wholes!(
        "safe.stop_after_hours",
        Safe,
        safe.stop_after_hours,
        0,
        HOURS_MOST
    ),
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
    // The stops of Pyreal's own, and the recall after each stop.
    flags!("recall.stop_encumbered", Recall, recall.ends.burden.on),
    wholes!(
        "recall.encumbered_at",
        Recall,
        recall.ends.burden.at,
        BURDEN.0,
        BURDEN.1
    ),
    home!("recall.after_encumbered", recall.ends.burden.home),
    flags!("recall.stop_low_kits", Recall, recall.ends.kits.on),
    wholes!(
        "recall.low_kits",
        Recall,
        recall.ends.kits.at,
        KITS.0,
        KITS.1
    ),
    home!("recall.after_low_kits", recall.ends.kits.home),
    flags!("recall.stop_low_ammo", Recall, recall.ends.ammo.on),
    wholes!(
        "recall.low_ammo",
        Recall,
        recall.ends.ammo.at,
        AMMO.0,
        AMMO.1
    ),
    home!("recall.after_low_ammo", recall.ends.ammo.home),
    flags!("recall.stop_vitae", Recall, recall.ends.vitae.on),
    wholes!(
        "recall.vitae_at",
        Recall,
        recall.ends.vitae.at,
        VITAE.0,
        VITAE.1
    ),
    home!("recall.after_vitae", recall.ends.vitae.home),
    flags!("recall.stop_route_end", Recall, recall.ends.route.on),
    home!("recall.after_route_end", recall.ends.route.home),
    home!("recall.after_no_components", recall.ends.no_components),
    home!("recall.after_low_components", recall.ends.low_components),
    home!("recall.after_pack_full", recall.ends.pack_full),
    home!("recall.after_other_stops", recall.ends.other),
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
    flags!("hunt.traverse_traps", Hunt, hunt.traverse_traps),
    flags!("hunt.follows_monsters", Hunt, hunt.follows_monsters),
    flags!("hunt.follow_portals", Hunt, hunt.follow_portals),
    flags!("follow.assist", Follow, follow.assist),
    flags!("hunt.attack_through_doors", Hunt, hunt.attack_through_doors),
    reals!(
        "hunt.wall_metres",
        Hunt,
        hunt.wall_distance,
        super::hunt::WALL_DISTANCE.0,
        super::hunt::WALL_DISTANCE.1
    ),
    // Use When Passing: whole names separated by commas, and the reach in yards.
    knob(
        "hunt.use_names",
        Group::Hunt,
        |s| s.hunt.use_names.clone(),
        |s, v| {
            let names = pyreal_automation::hunt::use_passing::parse_names(v);
            if names.join(", ").chars().count() > 256 || v.chars().any(char::is_control) {
                return Err("Enter names on one line, up to 256 characters total.".to_owned());
            }
            s.hunt.use_names = names.join(", ");
            Ok(())
        },
    ),
    reals!(
        "hunt.use_reach",
        Hunt,
        hunt.use_reach,
        pyreal_automation::hunt::use_passing::REACH_YARDS_BOUNDS.0,
        pyreal_automation::hunt::use_passing::REACH_YARDS_BOUNDS.1
    ),
    // Camp.
    reals!(
        "hunt.camp_empty",
        Hunt,
        hunt.camp.empty,
        super::hunt::CAMP_EMPTY.0,
        super::hunt::CAMP_EMPTY.1
    ),
    reals!(
        "hunt.camp_fight",
        Hunt,
        hunt.camp.fight,
        super::hunt::CAMP_FIGHT.0,
        super::hunt::CAMP_FIGHT.1
    ),
    reals!(
        "hunt.camp_loot",
        Hunt,
        hunt.camp.loot,
        super::hunt::CAMP_LOOT.0,
        super::hunt::CAMP_LOOT.1
    ),
    flags!("hunt.camp_fellows", Hunt, hunt.camp.fellows),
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
                // `set_knob` puts the margin kept in the character's file in.
                s.buff.rebuff_before + idle_margin(&BuffSettings::default())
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
    flags!("buff.wand_defense", Buff, buff.wand_defense),
    wholes!(
        "buff.make_rations_below",
        Buff,
        buff.make_rations_below,
        0,
        100
    ),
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
    times!(
        "buff.stuck_cast_break_ms",
        Buff,
        buff.stuck_cast_break,
        millis,
        from_millis,
        0,
        20_000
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
    rynth_knob!(
        "rynth.salvage_without_panel",
        "rynth_salvage_without_panel",
        |r| yes(r.salvage_without_panel)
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
    rynth_knob!("rynth.nearby_chests", "rynth_nearby_chests", |r| yes(
        r.nearby_chests
    )),
    rynth_knob!("rynth.jump_loot", "rynth_jump_loot", |r| yes(r.jump_loot)),
    rynth_knob!(
        "rynth.walk_to_corpse_min",
        "rynth_walk_to_corpse_min",
        |r| yes(r.walk_to_corpse_min)
    ),
    rynth_knob!(
        "rynth.loot_salvage_without_ust",
        "rynth_loot_salvage_without_ust",
        |r| yes(r.salvage_without_ust)
    ),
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
    rynth_knob!(
        "rynth.mana_tap_macro_off",
        "rynth_mana_tap_macro_off",
        |r| yes(r.mana_tap_macro_off)
    ),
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
    rynth_knob!("rynth.loot_like_kept", "rynth_loot_like_kept", |r| yes(
        r.loot_like_kept
    )),
    rynth_knob!("rynth.mark_sell_junk", "rynth_mark_sell_junk", |r| yes(
        r.mark_sell_junk
    )),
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
    wholes!(
        "trade.give_interval_ms",
        Trade,
        trade.give_interval_ms,
        0,
        2000
    ),
    // The buff bot.
    flags!("buffbot.enabled", BuffBot, buff_bot.enabled),
    flags!("buffbot.anyone", BuffBot, buff_bot.anyone_may_ask),
    flags!("buffbot.fellowship", BuffBot, buff_bot.allow_fellowship),
    flags!("buffbot.allegiance", BuffBot, buff_bot.allow_allegiance),
    wholes!(
        "buffbot.max_queue",
        BuffBot,
        buff_bot.max_queue,
        1,
        MAX_QUEUE
    ),
    knob(
        "buffbot.range",
        Group::BuffBot,
        |s| s.buff_bot.range().to_string(),
        |s, v| {
            s.buff_bot.range = number(v)?.clamp(RANGE_METRES.0, RANGE_METRES.1);
            Ok(())
        },
    ),
    knob(
        "buffbot.keyword",
        Group::BuffBot,
        |s| s.buff_bot.keyword.clone(),
        |s, v| {
            let k = v.trim();
            if k.chars().count() > 32 || k.chars().any(char::is_control) {
                return Err("Enter a keyword on one line, up to 32 characters.".to_owned());
            }
            k.clone_into(&mut s.buff_bot.keyword);
            Ok(())
        },
    ),
    knob(
        "buffbot.allow",
        Group::BuffBot,
        |s| s.buff_bot.allow.join(", "),
        |s, v| {
            s.buff_bot.allow = split_names(v);
            Ok(())
        },
    ),
    knob(
        "buffbot.buffs",
        Group::BuffBot,
        |s| s.buff_bot.buffs.join(", "),
        |s, v| {
            s.buff_bot.buffs = split_names(v);
            Ok(())
        },
    ),
    // Diagnostics.
    flags!("diag.debug_to_chat", Diag, diag.debug_to_chat),
    flags!("chat.loot_pickups", Diag, diag.chat.loot_pickups),
    flags!("chat.loot_rule", Diag, diag.chat.loot_rule),
    flags!("chat.loot_details", Diag, diag.chat.loot_details),
    flags!("chat.casting", Diag, diag.chat.casting),
    flags!("chat.progress", Diag, diag.chat.progress),
    flags!("chat.components_warning", Diag, diag.components_warning),
    knob(
        "diag.trace",
        Group::Diag,
        |s| s.diag.trace.to_words(),
        |s, v| {
            s.diag.trace = pyreal_plugin_api::TraceLevels::parse(v);
            Ok(())
        },
    ),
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
            rynth: self.rynth_loot_choice(),
            safe: self.away_host.stay_safe,
            recall: self.recall_settings.clone(),
            hunt: self.where_to_hunt.clone(),
            follow: self.follow.clone(),
            vendor: self.vendor_settings(),
            trade: self.trade_settings(),
            buff_bot: self.buff_bot_settings(),
            fellow: self.fellow.settings,
            routes: self.route_edit.recording_settings(),
            diag: self.diag_settings(),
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
        if key == "buff.rebuff_when_idle"
            && was.buff.idle_top_up.is_zero()
            && !now.buff.idle_top_up.is_zero()
        {
            now.buff.idle_top_up = now.buff.rebuff_before + self.idle_margin_kept();
        }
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
            Group::Follow => self.set_assist(now.follow.assist),
            Group::Vendor => self.set_vendor_settings(now.vendor),
            Group::Trade => self.set_trade_settings(now.trade),
            Group::BuffBot => self.set_buff_bot_settings(now.buff_bot),
            Group::Fellow => self.set_fellow_settings(now.fellow),
            Group::Routes => {
                self.route_edit.set_recording_settings(now.routes);
                self.nav_settings_keep()
            }
            Group::Diag => self.set_diag_settings(now.diag),
        };
        self.settings_serial = next_serial();
        done
    }

    /// The Idle Margin kept while Rebuff When Idle is off.
    pub(super) fn idle_margin_kept(&self) -> Duration {
        self.doc
            .section("auto_buff")
            .get("idle_margin_minutes")
            .and_then(toml::Value::as_integer)
            .and_then(|m| u64::try_from(m.clamp(0, 60)).ok())
            .map_or_else(
                || idle_margin(&BuffSettings::default()),
                |m| Duration::from_secs(m * 60),
            )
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
        if !was.idle_top_up.is_zero() && now.idle_top_up.is_zero() {
            let m = whole_minutes(idle_margin(was));
            t.insert("idle_margin_minutes".into(), m.into());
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
            ("wand_defense", was.wand_defense, now.wand_defense),
            ("fellowship_buffs", was.fellowship, now.fellowship),
        ] {
            if old != new {
                self.engine
                    .set_option(BotFeature::SelfBuff, key, &yes(new))?;
                t.insert(key.into(), new.into());
            }
        }
        if was.make_rations_below != now.make_rations_below {
            let n = now.make_rations_below;
            self.engine
                .set_option(BotFeature::SelfBuff, "make_rations_below", &n.to_string())?;
            t.insert("make_rations_below".into(), i64::from(n).into());
        }
        if was.cast_interval != now.cast_interval {
            let ms = i64::try_from(now.cast_interval.as_millis()).unwrap_or(400);
            self.engine
                .set_option(BotFeature::SelfBuff, "cast_interval_ms", &ms.to_string())?;
            t.insert("cast_interval_ms".into(), ms.into());
        }
        // The controller's own, which reads it from what is in force.
        if was.stuck_cast_break != now.stuck_cast_break {
            let ms = i64::try_from(now.stuck_cast_break.as_millis()).unwrap_or(8000);
            t.insert("stuck_cast_break_ms".into(), ms.into());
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
}

#[cfg(test)]
mod tests;
